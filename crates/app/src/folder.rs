//! The list of files around the open one, in the order the user sees in Explorer.
use cp_core::decode::{is_audio, is_known};
use std::path::{Path, PathBuf};
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::SystemServices::SFGAO_FILESYSTEM;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;

pub fn natural(a: &Path, b: &Path) -> std::cmp::Ordering {
    let f = |p: &Path| HSTRING::from(p.file_name().unwrap_or_default());
    unsafe { StrCmpLogicalW(&f(a), &f(b)) }.cmp(&0)
}

/// Same order as an open Explorer window of this folder, otherwise by name like Explorer does.
pub fn list(file: &Path) -> Vec<PathBuf> {
    let Some(dir) = file.parent() else { return vec![file.into()] };
    // Songs and pictures are two different sequences, even in one folder.
    let sound = is_audio(file);
    // What we are still writing is no photo yet.
    let belongs = |p: &Path| is_known(p) && is_audio(p) == sound && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(".clearpane-"));
    let mut v = explorer(dir).unwrap_or_default();
    v.retain(|p| belongs(p));
    if v.len() < 2 || !v.iter().any(|p| same(p, file)) {
        v = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| !t.is_dir())).map(|e| e.path()).filter(|p| belongs(p)).collect();
        v.sort_by(|a, b| natural(a, b));
    }
    // A file we opened by its content, not by its name, still belongs to the list.
    if !v.iter().any(|p| same(p, file)) { let i = v.partition_point(|p| natural(p, file).is_lt()); v.insert(i, file.into()); }
    v
}

pub fn same(a: &Path, b: &Path) -> bool { a == b || a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase() }

fn explorer(dir: &Path) -> Option<Vec<PathBuf>> {
    // Tests run on an invisible desktop and must not depend on the windows the user has open.
    if std::env::var_os("CLEARPANE_TEST").is_some() { return None; }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let ws: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        for i in 0..ws.Count().ok()? {
            let Ok(d) = ws.Item(&i.into()) else { continue };
            let Some(v) = view(&d) else { continue };
            let Ok(fv) = v.cast::<IFolderView2>() else { continue };
            let Ok(pf) = fv.GetFolder::<IPersistFolder2>() else { continue };
            let Ok(pidl) = pf.GetCurFolder() else { continue };
            let here = pidl_path(pidl);
            CoTaskMemFree(Some(pidl as _));
            if !here.is_some_and(|h| same(&h, dir)) { continue; }
            let items: IShellItemArray = fv.Items(SVGIO_FLAG_VIEWORDER | SVGIO_ALLVIEW).ok()?;
            let n = items.GetCount().ok()?;
            // Asking Explorer about every single file gets slow in very full folders.
            if n > 20_000 { return None; }
            let mut out = Vec::with_capacity(n as usize);
            for k in 0..n {
                let Ok(it) = items.GetItemAt(k) else { continue };
                if it.GetAttributes(windows::Win32::System::SystemServices::SFGAO_FLAGS(SFGAO_FILESYSTEM.0)).is_err() { continue; }
                if let Ok(s) = it.GetDisplayName(SIGDN_FILESYSPATH) { if let Ok(p) = s.to_string() { out.push(PathBuf::from(p)); } CoTaskMemFree(Some(s.0 as _)); }
            }
            return Some(out);
        }
        None
    }
}
unsafe fn view(d: &IDispatch) -> Option<IShellView> {
    let sp: IServiceProvider = d.cast().ok()?;
    let sb: IShellBrowser = sp.QueryService(&SID_STopLevelBrowser).ok()?;
    sb.QueryActiveShellView().ok()
}
unsafe fn pidl_path(p: *const ITEMIDLIST) -> Option<PathBuf> {
    let mut b = [0u16; 1024];
    SHGetPathFromIDListEx(p, &mut b, GPFIDL_DEFAULT).as_bool().then(|| PathBuf::from(PCWSTR(b.as_ptr()).to_string().unwrap_or_default()))
}

/// Drives where reading ahead would be rude: network, cloud mounts, discs.
pub fn slow_drive(p: &Path) -> bool {
    if std::env::var_os("CLEARPANE_BRAKE").is_some() { return true; }
    let s = p.to_string_lossy();
    if std::env::var("CLEARPANE_SLOW").is_ok_and(|m| s.contains(&m)) { return true; }
    if s.starts_with(r"\\") && !s.starts_with(r"\\?\") { return true; }
    let Some(root) = s.trim_start_matches(r"\\?\").get(..3).map(|r| HSTRING::from(r.to_string())) else { return false };
    unsafe {
        if matches!(GetDriveTypeW(&root), 4 | 5) { return true; }
        let mut fs = [0u16; 64];
        let _ = GetVolumeInformationW(&root, None, None, None, None, Some(&mut fs));
        String::from_utf16_lossy(&fs).to_uppercase().starts_with("FUSE")
    }
}

/// Calls `changed` whenever something in the folder changes, until the returned handle is dropped.
pub struct Watch(usize);
impl Drop for Watch { fn drop(&mut self) { unsafe { let _ = windows::Win32::System::Threading::SetEvent(HANDLE(self.0 as _)); } } }
pub fn watch(dir: &Path, changed: impl Fn() + Send + 'static) -> Option<Watch> {
    use windows::Win32::System::Threading::*;
    unsafe {
        let h = FindFirstChangeNotificationW(&HSTRING::from(dir), false, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE).ok()?;
        let stop = CreateEventW(None, true, false, None).ok()?;
        let (h, s) = (h.0 as usize, stop.0 as usize);
        std::thread::Builder::new().name("watch".into()).spawn(move || {
            let hs = [HANDLE(s as _), HANDLE(h as _)];
            while WaitForMultipleObjects(&hs, false, INFINITE).0 == 1 {
                // Copying a big file sends hundreds of these: wait until it is quiet for a moment.
                loop {
                    let _ = FindNextChangeNotification(hs[1]);
                    match WaitForMultipleObjects(&hs, false, 250).0 { 1 => continue, 0 => { let _ = FindCloseChangeNotification(hs[1]); let _ = CloseHandle(hs[0]); return; } _ => break }
                }
                changed();
            }
            let _ = FindCloseChangeNotification(hs[1]);
            let _ = CloseHandle(hs[0]);
        }).ok()?;
        Some(Watch(s))
    }
}
