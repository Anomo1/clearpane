//! One named pipe per Windows user. The launcher, the AI helper and the tests talk to the running app through it.
//! One request line in, one answer line out.
use std::sync::mpsc::{channel, Sender};
use windows::core::{Result, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::*;

pub struct Request { pub line: String, pub reply: Sender<String> }

pub fn pipe_name() -> String {
    let inst = std::env::var("CLEARPANE_INSTANCE").unwrap_or_default();
    format!(r"\\.\pipe\clearpane-{}{}", user_sid().unwrap_or_default(), inst)
}

pub fn user_sid() -> Result<String> { sid_of(unsafe { GetCurrentProcess() }) }
fn sid_of(process: HANDLE) -> Result<String> {
    unsafe {
        let mut tok = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut tok)?;
        let mut n = 0;
        let _ = GetTokenInformation(tok, TokenUser, None, 0, &mut n);
        let mut buf = vec![0u64; (n as usize).div_ceil(8)];
        let r = GetTokenInformation(tok, TokenUser, Some(buf.as_mut_ptr() as _), n, &mut n);
        let _ = CloseHandle(tok);
        r?;
        let mut p = PWSTR::null();
        ConvertSidToStringSidW((*(buf.as_ptr() as *const TOKEN_USER)).User.Sid, &mut p)?;
        let s = p.to_string().unwrap_or_default();
        LocalFree(Some(HLOCAL(p.0 as _)));
        Ok(s)
    }
}

static GONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Leaves the pipe to another process. The one listening is woken by a visit from ourselves.
pub fn release() {
    GONE.store(true, std::sync::atomic::Ordering::SeqCst);
    let name = HSTRING::from(pipe_name());
    unsafe { if let Ok(h) = CreateFileW(PCWSTR(name.as_ptr()), GENERIC_READ.0, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) { let _ = CloseHandle(h); } }
}
/// Claims the pipe. Err when another instance already owns it.
pub fn serve(on: impl Fn(Request) + Send + Sync + Clone + 'static) -> Result<()> {
    // Full access for this user only: nobody else on the PC can hand files to the app.
    let sddl = HSTRING::from(format!("D:P(A;;GA;;;{})", user_sid()?));
    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut sd, None)? };
    let sd = sd.0 as usize;
    let name = HSTRING::from(pipe_name());
    let make = move |first: bool| unsafe {
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd as _, bInheritHandle: false.into() };
        let open = if first { PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE } else { PIPE_ACCESS_DUPLEX };
        let h = CreateNamedPipeW(&name, open, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 8, 65536, 65536, 0, Some(&sa));
        if h == INVALID_HANDLE_VALUE { Err(windows::core::Error::from_thread()) } else { Ok(h.0 as usize) }
    };
    let first = make(true)?;
    std::thread::Builder::new().name("pipe".into()).spawn(move || {
        let mut h = first;
        loop {
            unsafe {
                let p = HANDLE(h as _);
                let ok = ConnectNamedPipe(p, None).is_ok() || GetLastError() == ERROR_PIPE_CONNECTED;
                // Whoever knocked at this very moment is still served. Our own visit just hangs up.
                if GONE.load(std::sync::atomic::Ordering::SeqCst) { if ok { client(p, on); } else { let _ = CloseHandle(p); } return; }
                if ok {
                    let on = on.clone();
                    std::thread::spawn(move || client(HANDLE(h as _), on));
                } else { let _ = CloseHandle(p); }
                h = loop { match make(false) { Ok(h) => break h, Err(_) => std::thread::sleep(std::time::Duration::from_millis(20)) } };
            }
        }
    }).expect("thread");
    Ok(())
}

fn client(h: HANDLE, on: impl Fn(Request)) {
    let mut acc: Vec<u8> = vec![];
    let mut buf = [0u8; 8192];
    'all: loop {
        let mut n = 0;
        if unsafe { ReadFile(h, Some(&mut buf), Some(&mut n), None) }.is_err() || n == 0 { break; }
        acc.extend_from_slice(&buf[..n as usize]);
        if acc.len() > 1 << 20 { break; }
        while let Some(i) = acc.iter().position(|&b| b == b'\n') {
            let line = String::from_utf8_lossy(&acc[..i]).trim_end_matches('\r').to_string();
            acc.drain(..=i);
            let (tx, rx) = channel();
            on(Request { line, reply: tx });
            let ans = rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap_or_else(|_| "error timeout".into()) + "\n";
            let mut rest = ans.as_bytes();
            while !rest.is_empty() {
                let mut w = 0;
                if unsafe { WriteFile(h, Some(rest), Some(&mut w), None) }.is_err() || w == 0 { break 'all; }
                rest = &rest[w as usize..];
            }
        }
    }
    unsafe { let _ = DisconnectNamedPipe(h); let _ = CloseHandle(h); }
}

/// Another account could have made a pipe with our name first. And Windows can need ten seconds to clear away a process
/// that has ended: its pipe still takes visitors then, but nobody answers.
fn ours(h: HANDLE) -> bool {
    unsafe {
        let mut pid = 0;
        if GetNamedPipeServerProcessId(h, &mut pid).is_err() { return false; }
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut code = 0;
        let lives = GetExitCodeProcess(p, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
        let s = sid_of(p);
        let _ = CloseHandle(p);
        lives && matches!((s, user_sid()), (Ok(a), Ok(b)) if a == b)
    }
}

/// Sends one line to a running instance. None when there is none.
pub fn send(line: &str) -> Option<String> {
    unsafe {
        let name = HSTRING::from(pipe_name());
        let mut tries = 0;
        let h = loop {
            match CreateFileW(PCWSTR(name.as_ptr()), GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(SECURITY_SQOS_PRESENT.0 | SECURITY_IDENTIFICATION.0), None) {
                Ok(h) => break h,
                // Someone else is just being served (several files opened at once). A dead process stays busy, so not for long:
                // whoever gives up here still finds the open windows by himself (`win::hand_over`).
                Err(e) if e.code() == ERROR_PIPE_BUSY.to_hresult() && tries < 6 => { tries += 1; let _ = WaitNamedPipeW(PCWSTR(name.as_ptr()), 100); }
                Err(_) => return None,
            }
        };
        if !ours(h) { let _ = CloseHandle(h); return None; }
        let mut w = 0;
        WriteFile(h, Some(format!("{line}\n").as_bytes()), Some(&mut w), None).ok()?;
        let (mut out, mut buf) = (vec![], [0u8; 8192]);
        loop {
            let mut n = 0;
            if ReadFile(h, Some(&mut buf), Some(&mut n), None).is_err() || n == 0 { break; }
            out.extend_from_slice(&buf[..n as usize]);
            if out.ends_with(b"\n") { break; }
        }
        let _ = CloseHandle(h);
        // Hung up without a word: that one is on its way out, so nobody has the request.
        if out.is_empty() { return None; }
        Some(String::from_utf8_lossy(&out).trim_end().to_string())
    }
}
