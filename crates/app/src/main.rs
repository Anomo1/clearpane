#![windows_subsystem = "windows"]
// Style lints the code breaks on purpose: one-line statements, short raw Windows calls, plain index loops over several arrays.
#![allow(clippy::possible_missing_else, clippy::needless_late_init, clippy::missing_transmute_annotations, clippy::manual_is_multiple_of, clippy::type_complexity, clippy::too_many_arguments, clippy::needless_range_loop, clippy::collapsible_if, clippy::field_reassign_with_default, clippy::precedence, clippy::manual_clamp, clippy::manual_checked_ops)]
//! Clearpane: photo and video viewer.
//!
//! clearpane.exe <file>      open a file (hands it to the running app if there is one)
//! clearpane.exe --ready     start hidden and wait
//! clearpane.exe --window    a window of its own, whatever else is open
//! clearpane.exe --spare     start hidden and take over from the window that has the pipe
//! clearpane.exe --compare   beside the other windows, moving together with them
//! clearpane.exe --feel      open with the movement test bar
//! clearpane.exe --register  tell Windows about this copy (the setup program does that)
//! clearpane.exe --uninstall take everything back
mod act;
mod app;
mod cutter;
mod edit;
mod fileops;
mod folder;
mod gfx;
mod install;
mod ipc;
mod lang;
mod mediakeys;
#[allow(dead_code)]
mod mpv;
mod settings;
mod shellops;
mod store;
mod ui;
mod uia;
mod wave;
mod win;

use app::{qpc, App, Msg, Wake};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use windows::core::{w, Result};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Performance::QueryPerformanceFrequency;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        // Asked for in the middle of other work too, so it must not depend on the app.
        if msg == WM_NCCALCSIZE && wp.0 != 0 && GetWindowLongW(h, GWL_STYLE) & WS_THICKFRAME.0 as i32 != 0 {
            // Our own frame: the picture goes to the edge. Maximised windows hang over the screen by the frame width.
            let p = &mut *(lp.0 as *mut NCCALCSIZE_PARAMS);
            let dpi = GetDpiForWindow(h);
            let pad = GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
            let (fx, fy) = (GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + pad, GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + pad);
            p.rgrc[0].left += fx;
            p.rgrc[0].right -= fx;
            p.rgrc[0].bottom -= fy;
            if IsZoomed(h).as_bool() { p.rgrc[0].top += fy; }
            return LRESULT(0);
        }
        let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut App;
        // Messages that arrive while another one is handled go to the default handler.
        thread_local!(static BUSY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
        if !p.is_null() && !BUSY.replace(true) {
            let r = (*p).message(msg, wp, lp);
            BUSY.set(false);
            if let Some(r) = r { return r; }
        }
        DefWindowProcW(h, msg, wp, lp)
    }
}

/// Last place and size, pulled back onto a screen that still exists.
unsafe fn placement(s: &settings::Settings) -> (i32, i32, i32, i32) {
    let work = |m| { let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() }; let _ = GetMonitorInfoW(m, &mut i); i.rcWork };
    match s.window {
        Some((x, y, w, h, _)) => {
            let r = RECT { left: x, top: y, right: x + w, bottom: y + h };
            let a = work(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST));
            let (w, h) = (w.clamp(480, (a.right - a.left).max(480)), h.clamp(320, (a.bottom - a.top).max(320)));
            (x.clamp(a.left, (a.right - w).max(a.left)), y.clamp(a.top, (a.bottom - h).max(a.top)), w, h)
        }
        None => {
            let a = work(MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY));
            let (w, h) = ((a.right - a.left) * 3 / 4, (a.bottom - a.top) * 5 / 6);
            (a.left + (a.right - a.left - w) / 2, a.top + (a.bottom - a.top - h) / 2, w, h)
        }
    }
}

fn main() -> Result<()> {
    unsafe {
        // Programs are only loaded from our own folder and from Windows, never from the folder of a photo.
        { use windows::Win32::System::LibraryLoader::*; let _ = SetDllDirectoryW(w!("")); let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS); }
        let mut f = 0;
        let _ = QueryPerformanceFrequency(&mut f);
        let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        let flag = |n: &str| args.iter().any(|a| a == n);
        let files: Vec<PathBuf> = args.iter().filter(|a| !a.to_string_lossy().starts_with("--")).map(|a| std::path::absolute(a).unwrap_or(PathBuf::from(a))).collect();
        let mut file = files.first().cloned();
        // Standing in the photo's folder would keep the user from renaming it.
        if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())) { let _ = std::env::set_current_dir(d); }
        if flag("--register") { return install::register(settings::Settings::load().stay_ready); }
        if flag("--uninstall") { install::uninstall(); return Ok(()); }
        let t0 = process_start(f as f64);
        let wake = Wake(CreateEventW(None, false, false, None)?.0 as usize);
        let inbox: app::Inbox = Arc::new(Mutex::new(vec![]));
        let (replaces, spare) = (flag("--replace"), flag("--spare"));
        // Several files belong together in one window, so they do not go to the running one.
        let mut own = flag("--window") || files.len() > 1;
        let mut tries = 0;
        while !own && ipc::serve({ let i = inbox.clone(); move |r| { i.lock().unwrap().push(Msg::Request(r)); wake.set(); } }).is_err() {
            // The process we replace needs a moment to leave.
            if replaces && tries < 500 { tries += 1; std::thread::sleep(std::time::Duration::from_millis(30)); continue; }
            // The window that has the pipe gives it away once we are here to take it, so nobody ever knocks in vain.
            if spare && tries < 60 { if tries % 10 == 0 && ipc::send("release").as_deref() == Some("no") { return Ok(()); } tries += 1; std::thread::sleep(std::time::Duration::from_millis(15)); continue; }
            if replaces || spare || flag("--ready") { return Ok(()); }
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            // Nobody of ours answers: another account took the name, or that window hangs. A window of its own is better than nothing.
            if ipc::send(&match &file { Some(p) => format!("open 0 {}", p.display()), None => "show".into() }).as_deref() != Some("ok") { own = true; break; }
            if flag("--feel") { ipc::send("feeltest"); }
            return Ok(());
        }
        // Reading the file and starting the graphics card take about equally long, so do both at once.
        let set = settings::Settings::load();
        lang::choose(&set.language);
        // The name still belongs to one that has died. A hidden one waits until Windows gives it free.
        if own && set.stay_ready && !flag("--window") && files.len() < 2 { win::start(&["--ready", "--replace"], None); }
        let mut handed = false;
        if let Some(p) = file.as_ref().filter(|_| !flag("--window") && files.len() == 1 && (std::env::var_os("CLEARPANE_TEST").is_none() || std::env::var_os("CLEARPANE_WINDOWS").is_some())) {
            if win::hand_over(p, set.one_player, set.one_window) {
                if own || !set.stay_ready { return Ok(()); }
                // This one has the pipe now, so it waits out of sight for the next file.
                (file, handed) = (None, true);
            }
        }
        let opener = store::Opener::new({ let i = inbox.clone(); move |n| { i.lock().unwrap().push(Msg::News(n)); wake.set(); } });
        *opener.overviews.write().unwrap() = (set.cache_gb > 0.0).then(|| set.overviews());
        if let Some(p) = &file { opener.want(vec![(p.clone(), false)]); }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let inst = GetModuleHandleW(None)?;
        let wc = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, style: CS_DBLCLKS, lpfnWndProc: Some(wndproc), hInstance: inst.into(), hCursor: LoadCursorW(None, IDC_ARROW)?, hIcon: LoadIconW(Some(inst.into()), windows::core::PCWSTR(1 as _)).unwrap_or_default(), lpszClassName: windows::core::PCWSTR(win::class().as_ptr()), ..Default::default() };
        RegisterClassExW(&wc);
        let (x, y, w, h) = placement(&set);
        let hwnd = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_ACCEPTFILES, win::class(), w!("Clearpane"), WS_OVERLAPPEDWINDOW, x, y, w, h, None, None, Some(inst.into()), None)?;
        let comp = gfx::Comp::new(hwnd)?;
        // With a file waiting, draw its first frame in software while the graphics card wakes up.
        let hurry = file.is_some();
        let dev = if hurry { gfx::Device::start(true) } else { gfx::Device::best() }?;
        if hurry {
            let i = inbox.clone();
            std::thread::Builder::new().name("gpu".into()).spawn(move || { let d = gfx::Device::start(false); i.lock().unwrap().push(Msg::Device(d)); wake.set(); }).expect("thread");
        }
        let mut app = Box::new(App::new(hwnd, comp, gfx::Gfx::new(dev)?, inbox, wake, f as f64, set, opener));
        app.owner = !own;
        app.compare_soon = flag("--compare");
        app.theme_changed();
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, &mut *app as *mut App as isize);
        // Now that the window procedure works, let Windows ask for the frame again.
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        if files.len() > 1 { app.from = folder::From::Only(files); }
        match file { Some(p) => { app.open(p, Some(t0)); app.mark("started"); } None if !handed && !flag("--ready") && !replaces && !spare && std::env::var_os("CLEARPANE_TEST").is_none() => app.show(), None => {} }
        if flag("--feel") { app.start_feel_test(); }
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
        let mut msg = MSG::default();
        loop {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT { return Ok(()); }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            app.take_messages();
            // Nobody may leave a file with one that goes: the name is free for the next one at once.
            if app.quit { if app.owner { ipc::release(); } SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0); app.leave(); end_for_sure(); return Ok(()); }
            if app.refresh_due() {
                if app.owner { ipc::release(); }
                if let Ok(e) = std::env::current_exe() { let _ = std::process::Command::new(e).args(["--ready", "--replace"]).spawn(); }
                end_for_sure();
                return Ok(());
            }
            app.tick();
            if app.visible && app.dirty && !IsIconic(hwnd).as_bool() {
                // Wait until the screen can take a new frame, then use the newest input for it.
                let wait = [app.gfx.waitable];
                if !wait[0].is_invalid() && MsgWaitForMultipleObjectsEx(Some(&wait), 100, QS_ALLINPUT, MWMO_INPUTAVAILABLE).0 == 1 { continue; }
                if app.frame().is_err() { std::thread::sleep(std::time::Duration::from_millis(100)); app.recover()?; }
            } else {
                let ms = if app.visible && IsIconic(hwnd).as_bool() { 1000 } else { (app.next_deadline() * 1000.0).ceil().min(3.6e6) as u32 };
                MsgWaitForMultipleObjectsEx(Some(&[HANDLE(wake.0 as _)]), ms.max(1), QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
    }
}

/// Everything is saved. A player that hangs must not keep the process alive, or the next start would talk to it.
fn end_for_sure() { std::thread::spawn(|| { std::thread::sleep(std::time::Duration::from_secs(2)); std::process::exit(0); }); }

/// When Windows started this process, on the same clock as everything else.
fn process_start(freq: f64) -> f64 {
    unsafe {
        let (mut c, mut a, mut b, mut d) = Default::default();
        let _ = GetProcessTimes(GetCurrentProcess(), &mut c, &mut a, &mut b, &mut d);
        let now = windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime();
        let t = |f: FILETIME| ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as f64 / 1e7;
        qpc() as f64 / freq - (t(now) - t(c))
    }
}
