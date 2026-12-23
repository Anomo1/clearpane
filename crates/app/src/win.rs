//! Several windows. Every window is a process of its own, so one that dies takes no other with it.
//! They find each other by the class of their windows. What must be answered goes as WM_COPYDATA, the rest is posted.
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use windows::core::{BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Tests have a class of their own, so they never talk to the app of the person at the PC.
pub fn class() -> &'static HSTRING { static C: OnceLock<HSTRING> = OnceLock::new(); C.get_or_init(|| HSTRING::from(format!("Clearpane{}", std::env::var("CLEARPANE_INSTANCE").unwrap_or_default()))) }
/// Number of the posted message. Windows gives the same one to every process.
pub fn note() -> u32 { static N: OnceLock<u32> = OnceLock::new(); *N.get_or_init(|| unsafe { RegisterWindowMessageW(&HSTRING::from(format!("{}-note", class()))) }) }

// Asked with WM_COPYDATA, the answer is 1 for yes.
/// Do you show this file? Then come to the front.
pub const HAS: usize = 1;
/// Open this file in your window.
pub const OPEN: usize = 2;
/// Are you the player? Then play this song or film.
pub const PLAY: usize = 3;

/// Posted. Four small numbers fit into one message.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Note { /// be quiet, somebody else plays now
    Pause, Quit, Link(bool), /// zoom as a share of the fitted size, middle as a share of the picture
    View(f32, f32, f32), Place(i16, i16, i16, i16), Play(bool) }
impl Note {
    fn pack(self) -> (usize, isize) {
        let two = |a: f32, b: f32| (a.to_bits() as u64) << 32 | b.to_bits() as u64;
        let (k, a, b) = match self {
            Note::Pause => (1, 0, 0), Note::Quit => (2, 0, 0), Note::Link(on) => (3, on as u64, 0),
            Note::View(z, x, y) => (4, two(x, y), (z.to_bits() as u64) << 8),
            Note::Place(x, y, w, h) => (5, [x, y, w, h].iter().fold(0u64, |s, v| s << 16 | *v as u16 as u64), 0), Note::Play(on) => (6, on as u64, 0),
        };
        ((b | k) as usize, a as isize)
    }
    pub fn read(w: usize, l: isize) -> Option<Note> {
        let (w, l) = (w as u64, l as u64);
        let f = |v: u64| f32::from_bits(v as u32);
        Some(match w & 255 {
            1 => Note::Pause, 2 => Note::Quit, 3 => Note::Link(l != 0),
            4 => { let v = (f(w >> 8), f(l >> 32), f(l)); if !(v.0.is_finite() && v.1.is_finite() && v.2.is_finite()) || v.0 <= 0.0 { return None; } Note::View(v.0, v.1, v.2) }
            5 => Note::Place((l >> 48) as i16, (l >> 32) as i16, (l >> 16) as i16, l as i16), 6 => Note::Play(l != 0),
            _ => return None,
        })
    }
}

/// The other visible Clearpane windows, the front one first.
pub fn others(me: HWND) -> Vec<HWND> {
    unsafe extern "system" fn each(h: HWND, p: LPARAM) -> BOOL {
        let mut b = [0u16; 128];
        let n = GetClassNameW(h, &mut b) as usize;
        if n > 0 && b[..n] == **class() && IsWindowVisible(h).as_bool() { (*(p.0 as *mut Vec<HWND>)).push(h); }
        true.into()
    }
    let mut v: Vec<HWND> = vec![];
    // The windows of this desktop only: a test on an invisible one sees nothing else.
    unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut v as *mut _ as isize)); }
    v.retain(|h| *h != me);
    v
}
pub fn post(to: &[HWND], n: Note) { let (w, l) = n.pack(); for h in to { unsafe { let _ = PostMessageW(Some(*h), note(), WPARAM(w), LPARAM(l)); } } }
/// Asks one window. A window that hangs, or has a dialog open, counts as no.
pub fn ask(h: HWND, what: usize, text: &str) -> bool {
    let b = text.as_bytes();
    let c = COPYDATASTRUCT { dwData: what, cbData: b.len() as u32, lpData: b.as_ptr() as _ };
    let mut r = 0usize;
    unsafe { SendMessageTimeoutW(h, WM_COPYDATA, WPARAM(0), LPARAM(&c as *const _ as isize), SMTO_ABORTIFHUNG, if what == PLAY { 1500 } else { 400 }, Some(&mut r)).0 != 0 && r == 1 }
}
/// What another window asks, as it arrives in the message.
/// # Safety
/// `l` has to come from a WM_COPYDATA message that is being handled.
pub unsafe fn asked(l: LPARAM) -> Option<(usize, String)> {
    let c = (l.0 as *const COPYDATASTRUCT).as_ref()?;
    if c.lpData.is_null() || c.cbData > 1 << 17 { return None; }
    Some((c.dwData, String::from_utf8(std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize).to_vec()).ok()?))
}

/// A process that was just started looks for a window that wants its file, like `arrive` does for one that runs already.
/// That happens when the one with the pipe is gone and other windows are still there.
pub fn hand_over(p: &Path, one_player: bool, one_window: bool) -> bool {
    let (all, name) = (others(HWND::default()), p.to_string_lossy().into_owned());
    let played = cp_core::decode::is_played(p);
    all.iter().any(|h| ask(*h, HAS, &name)) || played && one_player && all.iter().any(|h| ask(*h, PLAY, &name)) || one_window && (!played || one_player) && all.first().is_some_and(|h| ask(*h, OPEN, &name))
}

/// Starts another window for a file.
pub fn start(args: &[&str], file: Option<&Path>) -> bool {
    let Ok(e) = std::env::current_exe() else { return false };
    let mut c = std::process::Command::new(&e);
    c.args(args);
    if let Some(f) = file { c.arg(f); }
    if let Some(d) = e.parent() { c.current_dir(d); }
    unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); }
    c.spawn().is_ok()
}
/// Is this process still one of ours?
pub fn alive(pid: u32) -> bool {
    if pid == 0 { return false; }
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let (mut b, mut n, mut code) = ([0u16; 1024], 1024, 0);
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(b.as_mut_ptr()), &mut n).is_ok() && GetExitCodeProcess(h, &mut code).is_ok();
        let _ = CloseHandle(h);
        r && code == STILL_ACTIVE.0 as u32 && String::from_utf16_lossy(&b[..n as usize]).to_lowercase().ends_with("clearpane.exe")
    }
}

fn rect(h: HWND) -> RECT { let mut r = RECT::default(); unsafe { let _ = GetWindowRect(h, &mut r); } r }
fn work(h: HWND) -> RECT { let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() }; unsafe { let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut i); } i.rcWork }
/// A place where this window does not lie exactly on another one: a step down and to the right, from the top again when there is no room.
pub fn cascade(me: HWND, all: &[HWND], step: i32) {
    let taken: Vec<RECT> = all.iter().filter(|h| unsafe { !IsIconic(**h).as_bool() }).map(|h| rect(*h)).collect();
    let (r, a) = (rect(me), work(me));
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    // A window that fills the screen has no room to step aside, so the new one is a little smaller.
    let (w, h) = (w.min(a.right - a.left - 4 * step), h.min(a.bottom - a.top - 4 * step));
    if let Some((x, y)) = free(&taken.iter().map(|t| (t.left, t.top)).collect::<Vec<_>>(), (r.left, r.top), (w, h), (a.left, a.top, a.right, a.bottom), step) { unsafe { let _ = SetWindowPos(me, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE); } }
}
fn free(taken: &[(i32, i32)], from: (i32, i32), size: (i32, i32), a: (i32, i32, i32, i32), step: i32) -> Option<(i32, i32)> {
    let near = |p: (i32, i32)| taken.iter().any(|t| (t.0 - p.0).abs() < step / 2 && (t.1 - p.1).abs() < step / 2);
    let mut p = from;
    if !near(p) { return None; }
    for i in 0..60 {
        p = (p.0 + step, p.1 + step);
        if p.0 + size.0 > a.2 || p.1 + size.1 > a.3 { p = (a.0 + (i % 7) * step / 2, a.1); }
        if !near(p) { return Some(p); }
    }
    Some(p)
}
/// Where `n` windows go on one screen: beside each other, from four on in rows.
fn tiles(n: usize, a: (i32, i32, i32, i32)) -> Vec<(i32, i32, i32, i32)> {
    let (w, h) = (a.2 - a.0, a.3 - a.1);
    let wide = w >= h;
    let mut cols = if n <= 3 { if wide { n } else { 1 } } else { (n as f64).sqrt().ceil() as usize };
    cols = cols.max(1);
    let rows = n.div_ceil(cols).max(1);
    (0..n).map(|i| {
        let (r, c) = (i / cols, i % cols);
        // The last row shares its whole width.
        let k = if r + 1 == rows { n - r * cols } else { cols } as i32;
        let (c, r, m) = (c as i32, r as i32, rows as i32);
        let (x, y) = (a.0 + w * c / k, a.1 + h * r / m);
        (x, y, a.0 + w * (c + 1) / k - x, a.1 + h * (r + 1) / m - y)
    }).collect()
}
/// Puts all of them beside each other on the screen of `me`, in the order they stand now from left to right.
pub fn arrange(me: HWND, all: &[HWND]) {
    let a = work(me);
    let mut v: Vec<HWND> = all.to_vec();
    v.push(me);
    v.sort_by_key(|h| { let r = rect(*h); (r.left, r.top) });
    for (h, (x, y, w, hh)) in v.iter().zip(tiles(v.len(), (a.left, a.top, a.right, a.bottom))) { post(&[*h], Note::Place(x as i16, y as i16, w as i16, hh as i16)); }
}
/// The frame that is seen lies inside the real one: Windows keeps a few invisible pixels to grab.
pub fn place(me: HWND, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        if IsIconic(me).as_bool() || IsZoomed(me).as_bool() { let _ = ShowWindow(me, SW_SHOWNOACTIVATE); let _ = ShowWindow(me, SW_RESTORE); }
        let (r, mut v) = (rect(me), RECT::default());
        let (l, t, rr, b) = if DwmGetWindowAttribute(me, DWMWA_EXTENDED_FRAME_BOUNDS, &mut v as *mut _ as _, size_of::<RECT>() as u32).is_ok() && v.right > v.left { (v.left - r.left, v.top - r.top, r.right - v.right, r.bottom - v.bottom) } else { (0, 0, 0, 0) };
        let _ = SetWindowPos(me, None, x - l, y - t, w + l + rr, h + t + b, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}
pub fn on_top(me: HWND, on: bool) { unsafe { let _ = SetWindowPos(me, Some(if on { HWND_TOPMOST } else { HWND_NOTOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } }

/// One process at a time changes the small files that all windows share.
pub struct Lock(HANDLE);
impl Drop for Lock { fn drop(&mut self) { unsafe { let _ = ReleaseMutex(self.0); let _ = CloseHandle(self.0); } } }
pub fn lock() -> Option<Lock> {
    unsafe {
        let h = CreateMutexW(None, false, PCWSTR(HSTRING::from(format!("Local\\{}-files", class())).as_ptr())).ok()?;
        // A window that hangs must not stop the others for ever. A process that died with it leaves it to us.
        if matches!(WaitForSingleObject(h, 3000), WAIT_OBJECT_0 | WAIT_ABANDONED) { Some(Lock(h)) } else { let _ = CloseHandle(h); None }
    }
}

/// Temporary files of windows that are gone. All of them carry the number of their process.
pub fn sweep(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let Some(rest) = ["look-", "frame-", "print-", "export-", "archive-"].iter().find_map(|p| n.strip_prefix(p)) else { continue };
        let Some(pid) = rest.split(['-', '.']).next().and_then(|p| p.parse::<u32>().ok()) else { continue };
        if pid == std::process::id() || alive(pid) { continue; }
        // A printer may still read its picture.
        if n.starts_with("print-") && e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_none_or(|a| a.as_secs() < 3600) { continue; }
        let p: PathBuf = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) { let _ = std::fs::remove_dir_all(p); } else { let _ = std::fs::remove_file(p); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notes_survive_the_trip() {
        for n in [Note::Pause, Note::Quit, Note::Link(true), Note::Link(false), Note::View(1.0, 0.5, 0.25), Note::View(37.25, -0.125, 1.5), Note::Place(-1920, 0, 960, 1040), Note::Place(0, -1080, 3840, 2160), Note::Play(true)] { let (w, l) = n.pack(); assert_eq!(Note::read(w, l), Some(n)); }
        assert_eq!(Note::read(99, 0), None);
        let (w, l) = Note::View(f32::NAN, 0.0, 0.0).pack();
        assert_eq!(Note::read(w, l), None);
    }
    #[test]
    fn tiles_cover_the_screen_without_overlap() {
        for a in [(0, 0, 1920, 1040), (-1080, 0, 0, 1880), (1920, 40, 4480, 1440)] { for n in 1..=15 {
            let v = tiles(n, a);
            assert_eq!(v.iter().map(|t| t.2 as i64 * t.3 as i64).sum::<i64>(), (a.2 - a.0) as i64 * (a.3 - a.1) as i64, "{n} {a:?}");
            for (i, x) in v.iter().enumerate() { assert!(x.0 >= a.0 && x.1 >= a.1 && x.0 + x.2 <= a.2 && x.1 + x.3 <= a.3); for y in &v[..i] { assert!(x.0 >= y.0 + y.2 || y.0 >= x.0 + x.2 || x.1 >= y.1 + y.3 || y.1 >= x.1 + x.3); } }
        } }
    }
    #[test]
    fn new_windows_never_hide_old_ones() {
        let (a, size) = ((0, 0, 1920, 1040), (1440, 860));
        let mut taken = vec![];
        let mut at = (240, 90);
        for i in 0..20 { if let Some(p) = free(&taken, (240, 90), size, a, 32) { at = p; } assert!(!taken.contains(&at), "window {i}"); taken.push(at); }
    }
}
