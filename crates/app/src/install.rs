//! Tells Windows which files Clearpane can open, and takes all of that back again. Only for this user, never for the whole PC.
use crate::lang::tr;
use cp_core::decode::{AUDIO_EXT, IMAGE_EXT, VIDEO_EXT};
use std::path::{Path, PathBuf};
use windows::core::{w, Interface, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;

/// Tests write somewhere else.
fn root() -> String { std::env::var("CLEARPANE_REG").unwrap_or_else(|_| "Software".into()) }
fn set(key: &str, name: &str, v: &str) -> Result<()> {
    let b: Vec<u16> = v.encode_utf16().chain([0]).collect();
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(format!("{}\\{key}", root())), &HSTRING::from(name), REG_SZ.0, Some(b.as_ptr() as _), (b.len() * 2) as u32).ok() }
}
fn set_num(key: &str, name: &str, v: u32) -> Result<()> { unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(format!("{}\\{key}", root())), &HSTRING::from(name), REG_DWORD.0, Some(&v as *const u32 as _), 4).ok() } }
fn remove(key: &str) { unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(format!("{}\\{key}", root()))); } }
fn remove_value(key: &str, name: &str) { unsafe { let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(format!("{}\\{key}", root())), &HSTRING::from(name)); } }
pub fn read(key: &str, name: &str) -> Option<String> {
    let mut b = [0u16; 1024];
    let mut n = 2048;
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(format!("{}\\{key}", root())), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)).ok().ok()?; }
    Some(String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]))
}

const KINDS: [(&str, &str, &[&str]); 3] = [("Clearpane.Image", "Picture", IMAGE_EXT), ("Clearpane.Video", "Video", VIDEO_EXT), ("Clearpane.Audio", "Sound", AUDIO_EXT)];
const RUN: &str = r"Microsoft\Windows\CurrentVersion\Run";
const UNINSTALL: &str = r"Microsoft\Windows\CurrentVersion\Uninstall\Clearpane";

pub fn register(stay_ready: bool) -> Result<()> {
    let exe = std::env::current_exe().map_err(|_| Error())?;
    let (exe_s, open) = (exe.display().to_string(), exe.with_file_name("clearpane-open.exe").display().to_string());
    for (id, name, ext) in KINDS {
        let k = format!("Classes\\{id}");
        set(&k, "", name)?;
        set(&k, "FriendlyTypeName", name)?;
        set(&format!("{k}\\Application"), "ApplicationName", "Clearpane")?;
        set(&format!("{k}\\DefaultIcon"), "", &format!("{exe_s},0"))?;
        set(&format!("{k}\\shell\\open\\command"), "", &format!("\"{open}\" \"%1\""))?;
        for e in ext {
            set(&format!("Classes\\.{e}\\OpenWithProgids"), id, "")?;
            set(r"Clearpane\Capabilities\FileAssociations", &format!(".{e}"), id)?;
        }
    }
    set(r"Clearpane\Capabilities", "ApplicationName", "Clearpane")?;
    set(r"Clearpane\Capabilities", "ApplicationDescription", "Photos, videos and sound, opened at once.")?;
    set("RegisteredApplications", "Clearpane", &format!("{}\\Clearpane\\Capabilities", root()))?;
    set(r"Microsoft\Windows\CurrentVersion\App Paths\clearpane.exe", "", &exe_s)?;
    start_with_windows(stay_ready);
    set(UNINSTALL, "DisplayName", "Clearpane")?;
    set(UNINSTALL, "DisplayVersion", env!("CARGO_PKG_VERSION"))?;
    set(UNINSTALL, "DisplayIcon", &format!("{exe_s},0"))?;
    set(UNINSTALL, "InstallLocation", &exe.parent().map(|p| p.display().to_string()).unwrap_or_default())?;
    set(UNINSTALL, "UninstallString", &format!("\"{exe_s}\" --uninstall"))?;
    let size: u64 = exe.parent().and_then(|p| std::fs::read_dir(p).ok()).into_iter().flatten().flatten().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum();
    set_num(UNINSTALL, "EstimatedSize", (size >> 10) as u32)?;
    set_num(UNINSTALL, "NoModify", 1)?;
    set_num(UNINSTALL, "NoRepair", 1)?;
    if let Some(l) = shortcut() { let _ = link(&exe, &l); }
    changed();
    Ok(())
}
#[allow(non_snake_case)]
fn Error() -> windows::core::Error { E_FAIL.into() }
/// The hidden, ready process after signing in. Only for an installed copy.
pub fn start_with_windows(on: bool) {
    let Ok(exe) = std::env::current_exe() else { return };
    if on { let _ = set(RUN, "Clearpane", &format!("\"{}\" --ready", exe.display())); } else { remove_value(RUN, "Clearpane"); }
}
pub fn installed() -> bool { read(UNINSTALL, "InstallLocation").zip(std::env::current_exe().ok()).is_some_and(|(a, b)| b.parent().is_some_and(|p| crate::folder::same(p, Path::new(&a)))) }

pub fn unregister() {
    for (id, _, ext) in KINDS { for e in ext { remove_value(&format!("Classes\\.{e}\\OpenWithProgids"), id); } remove(&format!("Classes\\{id}")); }
    remove("Clearpane");
    remove_value("RegisteredApplications", "Clearpane");
    remove(r"Microsoft\Windows\CurrentVersion\App Paths\clearpane.exe");
    remove_value(RUN, "Clearpane");
    remove(UNINSTALL);
    if let Some(l) = shortcut() { let _ = std::fs::remove_file(l); }
    changed();
}
fn changed() { unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) } }
fn shortcut() -> Option<PathBuf> {
    if std::env::var_os("CLEARPANE_REG").is_some() { return None; }
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Start Menu\Programs\Clearpane.lnk"))
}
fn link(exe: &Path, to: &Path) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.SetPath(&HSTRING::from(exe))?;
        l.SetDescription(w!("Photos, videos and sound"))?;
        l.cast::<IPersistFile>()?.Save(&HSTRING::from(to), true)
    }
}
/// Windows does not let a program make itself the default. This opens the page where the user can.
pub fn choose_defaults() { open_uri("ms-settings:defaultapps?registeredAppUser=Clearpane") }
fn open_uri(u: &str) { unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(u), PCWSTR::null(), PCWSTR::null(), windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL); } }
/// Is Clearpane what opens photos now?
pub fn is_default() -> bool {
    let mut b = [0u16; 260];
    let mut n = 260;
    let r = unsafe { AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_PROGID, w!(".jpg"), None, Some(windows::core::PWSTR(b.as_mut_ptr())), &mut n) };
    r.is_ok() && String::from_utf16_lossy(&b[..(n as usize).saturating_sub(1).min(260)]) == "Clearpane.Image"
}

/// Asked from Windows' list of apps.
pub fn uninstall() {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let quiet = std::env::var_os("CLEARPANE_REG").is_some();
    crate::lang::choose(&crate::settings::Settings::load().language);
    if !quiet && unsafe { MessageBoxW(None, &windows::core::HSTRING::from(format!("{}\n\n{}", tr("Remove Clearpane from this PC?"), tr("Your photos, videos and music stay where they are."))), w!("Clearpane"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) } != IDYES { return; }
    crate::ipc::send("quit");
    unregister();
    if quiet { return; }
    cp_core::cache::clear(&crate::settings::Settings::load().overviews());
    let _ = std::fs::remove_dir_all(crate::settings::dir());
    // A running program cannot delete itself, so a hidden helper does it a moment later. Only our own files, by name.
    let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())).filter(|_| installed_files_only()) else { return };
    let files = FILES.map(|f| format!("del /q \"{}\"", d.join(f).display())).join(" & ");
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("cmd").raw_arg(format!("/c ping -n 3 127.0.0.1 >nul & {files} & rmdir \"{}\"", d.display())).creation_flags(0x0800_0000).current_dir(std::env::temp_dir()).spawn();
}
pub const FILES: [&str; 5] = ["clearpane.exe", "clearpane-open.exe", "libmpv-2.dll", "ffmpeg.exe", "licences.txt"];
fn installed_files_only() -> bool { std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.ends_with(r"Programs\Clearpane"))).unwrap_or(false) }
