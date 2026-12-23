#![windows_subsystem = "windows"]
//! Registered for the file types. Hands the path to the running app and is gone again.
#[path = "../../app/src/ipc.rs"]
#[allow(dead_code)]
mod ipc;

fn main() {
    let t = { let mut v = 0; unsafe { let _ = windows::Win32::System::Performance::QueryPerformanceCounter(&mut v); } v };
    let p = std::env::args_os().nth(1).map(|p| std::path::absolute(&p).unwrap_or(p.into()).to_string_lossy().into_owned());
    // We were started by the user's click, so we may pass the right to come to the front on to the app.
    unsafe { let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(windows::Win32::UI::WindowsAndMessaging::ASFW_ANY); }
    let line = match &p { Some(p) => format!("open {t} {p}"), None => "show".into() };
    // Anything else comes from one that is just leaving, and did not open the file.
    if ipc::send(&line).as_deref() == Some("ok") { return; }
    let Ok(exe) = std::env::current_exe() else { return };
    let mut c = std::process::Command::new(exe.with_file_name("clearpane.exe"));
    if let Some(p) = p { c.arg(p); }
    if let Some(d) = exe.parent() { c.current_dir(d); }
    let _ = c.spawn();
}
