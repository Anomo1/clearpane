#![windows_subsystem = "windows"]
//! One file that installs Clearpane for the current user. The program files are packed behind this program's own code.
//! ClearpaneSetup.exe            asks once, installs, opens the app
//! ClearpaneSetup.exe --quiet    no questions, no window
#[path = "../../app/src/ipc.rs"]
#[allow(dead_code)]
mod ipc;
#[path = "../../app/src/lang.rs"]
#[allow(dead_code)]
mod lang;
use lang::tr;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use windows::core::{w, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::Compression::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const MAGIC: &[u8; 8] = b"CLRPANE1";
struct Part { name: String, size: usize, sum: u64, at: u64, packed: usize }

fn sum(d: &[u8]) -> u64 { d.chunks(8).fold(0xcbf29ce484222325, |h, c| { let mut b = [0; 8]; b[..c.len()].copy_from_slice(c); (h ^ u64::from_le_bytes(b)).wrapping_mul(0x100000001b3).rotate_left(5) }) }

/// The list of packed files, read from the end of this program.
fn parts(f: &mut std::fs::File) -> std::io::Result<Vec<Part>> {
    let bad = || std::io::Error::other("This setup file is not complete. Please download it again.");
    let len = f.metadata()?.len();
    let mut t = [0u8; 16];
    f.seek(SeekFrom::Start(len.checked_sub(16).ok_or_else(bad)?))?;
    f.read_exact(&mut t)?;
    let n = u64::from_le_bytes(t[..8].try_into().unwrap());
    if &t[8..] != MAGIC || n > len { return Err(bad()); }
    let mut at = len - 16 - n;
    f.seek(SeekFrom::Start(at))?;
    let mut u = |f: &mut std::fs::File, n: usize| -> std::io::Result<Vec<u8>> { let mut b = vec![0; n]; f.read_exact(&mut b)?; at += n as u64; Ok(b) };
    let num = |b: Vec<u8>| u64::from_le_bytes(b.try_into().unwrap());
    let count = num(u(f, 8)?);
    if count > 20 { return Err(bad()); }
    let mut v = vec![];
    for _ in 0..count {
        let l = num(u(f, 8)?) as usize;
        if l > 100 { return Err(bad()); }
        let name = String::from_utf8(u(f, l)?).map_err(|_| bad())?;
        if name.contains(['/', '\\', ':']) || name.contains("..") { return Err(bad()); }
        v.push(Part { name, size: num(u(f, 8)?) as usize, sum: num(u(f, 8)?), packed: num(u(f, 8)?) as usize, at: 0 });
    }
    for p in &mut v { p.at = at; at += p.packed as u64; }
    if at != len - 16 { return Err(bad()); }
    Ok(v)
}
fn unpack(f: &mut std::fs::File, p: &Part) -> Result<Vec<u8>, String> {
    let mut b = vec![0u8; p.packed];
    f.seek(SeekFrom::Start(p.at)).and_then(|_| f.read_exact(&mut b)).map_err(|e| e.to_string())?;
    let mut v = vec![0u8; p.size];
    unsafe {
        let mut h = DECOMPRESSOR_HANDLE::default();
        CreateDecompressor(COMPRESS_ALGORITHM_LZMS, None, &mut h).map_err(|e| e.message())?;
        let mut n = 0;
        let r = Decompress(h, Some(b.as_ptr() as _), b.len(), Some(v.as_mut_ptr() as _), v.len(), Some(&mut n));
        let _ = CloseDecompressor(h);
        r.map_err(|e| e.message())?;
        if n != p.size || sum(&v) != p.sum { return Err("This setup file is damaged. Please download it again.".into()); }
    }
    Ok(v)
}

fn target() -> Result<PathBuf, String> { Ok(match std::env::var_os("CLEARPANE_DIR") { Some(d) => d.into(), None => PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("no local folder")?).join(r"Programs\Clearpane") }) }
fn install(quiet: bool) -> Result<(), String> {
    let e = |e: std::io::Error| e.to_string();
    let mut me = std::fs::File::open(std::env::current_exe().map_err(e)?).map_err(e)?;
    let list = parts(&mut me).map_err(e)?;
    let dir = target()?;
    std::fs::create_dir_all(&dir).map_err(e)?;
    // Everything is unpacked and checked before the old version is touched.
    let new = |n: &str| dir.join(format!("{n}.new"));
    let r = (|| { for p in &list { let d = unpack(&mut me, p)?; let mut f = std::fs::File::create(new(&p.name)).map_err(e)?; f.write_all(&d).and_then(|_| f.sync_all()).map_err(e)?; } Ok::<(), String>(()) })();
    if let Err(x) = r { for p in &list { let _ = std::fs::remove_file(new(&p.name)); } return Err(x); }
    ipc::send("quit");
    for p in &list {
        // Several windows can be open, and each one finishes what it writes.
        let mut left = 300;
        // The old version needs a moment to close.
        while let Err(x) = std::fs::rename(new(&p.name), dir.join(&p.name)) {
            left -= 1;
            if left == 0 { for p in &list { let _ = std::fs::remove_file(new(&p.name)); } return Err(format!("{} could not be replaced. Close Clearpane and try again. {x}", p.name)); }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    let exe = dir.join("clearpane.exe");
    let ok = std::process::Command::new(&exe).arg("--register").status().map_err(e)?;
    if !ok.success() { return Err("Windows did not accept the file types.".into()); }
    start(&exe, quiet);
    Ok(())
}
fn start(exe: &Path, quiet: bool) { let mut c = std::process::Command::new(exe); if quiet { c.arg("--ready"); } let _ = c.spawn(); }

static DONE: Mutex<Option<Result<(), String>>> = Mutex::new(None);
const GO: i32 = 100;
extern "system" fn dialog(h: HWND, m: TASKDIALOG_NOTIFICATIONS, wp: WPARAM, _: LPARAM, _: isize) -> HRESULT {
    unsafe {
        let send = |m: TASKDIALOG_MESSAGES, w: usize, l: isize| { SendMessageW(h, m.0 as u32, Some(WPARAM(w)), Some(LPARAM(l))); };
        match m {
            TDN_BUTTON_CLICKED if wp.0 == GO as usize => {
                if DONE.lock().unwrap().is_some() { return S_OK; }
                send(TDM_ENABLE_BUTTON, GO as usize, 0);
                send(TDM_ENABLE_BUTTON, IDCANCEL.0 as usize, 0);
                send(TDM_SET_PROGRESS_BAR_MARQUEE, 1, 30);
                send(TDM_SET_ELEMENT_TEXT, TDE_CONTENT.0 as usize, HSTRING::from(&*tr("Installing")).as_ptr() as isize);
                std::thread::spawn(|| { let r = install(false); *DONE.lock().unwrap() = Some(r); });
                return S_FALSE;
            }
            TDN_TIMER => { let d = DONE.lock().unwrap().is_some(); if d { send(TDM_ENABLE_BUTTON, GO as usize, 1); send(TDM_CLICK_BUTTON, GO as usize, 0); } }
            _ => {}
        }
        S_OK
    }
}
fn say(head: &str, text: &str) { let (head, t) = (HSTRING::from(&*tr(head)), HSTRING::from(&*tr(text))); unsafe { let _ = TaskDialog(None, None, w!("Clearpane"), &head, &t, TDCBF_CLOSE_BUTTON, TD_WARNING_ICON, None); } }

fn main() {
    // People start this from their Downloads folder, where anything can lie beside it.
    unsafe { use windows::Win32::System::LibraryLoader::*; let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32); }
    if std::env::args().any(|a| a == "--quiet") { if let Err(e) = install(true) { eprintln!("{e}"); std::process::exit(1); } return; }
    unsafe {
        lang::choose("");
        let t = ["Install", "Install Clearpane", "Opens photos, videos and sound at once. Needs 120 MB and no administrator. You can remove it in Windows' list of apps."].map(|s| HSTRING::from(&*tr(s)));
        let b = [TASKDIALOG_BUTTON { nButtonID: GO, pszButtonText: PCWSTR(t[0].as_ptr()) }];
        let mut c = TASKDIALOGCONFIG { cbSize: size_of::<TASKDIALOGCONFIG>() as u32, dwFlags: TDF_SHOW_MARQUEE_PROGRESS_BAR | TDF_CALLBACK_TIMER | TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW, dwCommonButtons: TDCBF_CANCEL_BUTTON, pszWindowTitle: w!("Clearpane"), pszMainInstruction: PCWSTR(t[1].as_ptr()), pszContent: PCWSTR(t[2].as_ptr()), cButtons: 1, pButtons: b.as_ptr(), nDefaultButton: GO, pfCallback: Some(dialog), ..Default::default() };
        if let Ok(i) = windows::Win32::System::LibraryLoader::GetModuleHandleW(None) { c.hInstance = i.into(); c.Anonymous1.pszMainIcon = PCWSTR(1 as _); }
        let mut hit = 0;
        if let Err(e) = TaskDialogIndirect(&c, Some(&mut hit), None, None) { say("Setup could not start", &e.message()); return; }
        if let Some(Err(e)) = &*DONE.lock().unwrap() { say("Clearpane could not be installed", e); std::process::exit(1); }
    }
}
