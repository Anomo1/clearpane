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

/// Which files belong to the open one.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum From { #[default] Folder, /// everything below this folder
    Tree(PathBuf), /// exactly these
    Only(Vec<PathBuf>) }
/// More than this nobody looks through, and a wrong click on C: ends.
const MANY: usize = 200_000;

/// The files around the open one, in the wanted order.
pub fn list(file: &Path, from: &From, order: &str, seed: u64) -> Vec<PathBuf> {
    let plain = order == "explorer" || order == "name";
    let sound = is_audio(file);
    let mut v = match from {
        From::Folder if plain => return folder(file, order == "explorer"),
        From::Folder => folder(file, false),
        From::Only(l) => { let v: Vec<PathBuf> = l.iter().filter(|p| p.exists() || same(p, file)).cloned().collect(); if plain && order == "explorer" { return v; } v }
        From::Tree(root) => tree(root, |p| belongs(p, sound)),
    };
    // Reading size and date again for every step of a comparison would take for ever.
    match order {
        "newest" | "oldest" | "largest" => {
            let mut k: Vec<(u64, u128, PathBuf)> = v.into_iter().map(|p| { let m = std::fs::metadata(&p).ok(); (m.as_ref().map_or(0, |m| m.len()), m.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos()), p) }).collect();
            k.sort_by(|a, b| match order { "newest" => b.1.cmp(&a.1), "oldest" => a.1.cmp(&b.1), _ => b.0.cmp(&a.0) }.then_with(|| natural_path(&a.2, &b.2)));
            v = k.into_iter().map(|k| k.2).collect();
        }
        // The same mixture as long as the window lives, so going back finds the picture from before.
        "mixed" => v.sort_by_cached_key(|p| { use std::hash::{Hash, Hasher}; let mut h = std::collections::hash_map::DefaultHasher::new(); (seed, p.to_string_lossy().to_lowercase()).hash(&mut h); h.finish() }),
        _ => v.sort_by(|a, b| natural_path(a, b)),
    }
    if !v.iter().any(|p| same(p, file)) { v.insert(0, file.into()); }
    v
}
/// Folder after folder, inside each like Explorer.
fn natural_path(a: &Path, b: &Path) -> std::cmp::Ordering {
    let (x, y) = (a.parent().unwrap_or(a), b.parent().unwrap_or(b));
    if x == y { return natural(a, b); }
    for (i, j) in x.components().zip(y.components()) { if i != j { let o = natural(Path::new(i.as_os_str()), Path::new(j.as_os_str())); if o.is_ne() { return o; } } }
    x.components().count().cmp(&y.components().count()).then_with(|| natural(a, b))
}
fn belongs(p: &Path, sound: bool) -> bool { is_known(p) && is_audio(p) == sound && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(".clearpane-")) }
/// Everything below a folder. Hidden folders and links to other places are left out: a link can lead round in circles.
fn tree(root: &Path, want: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    use std::os::windows::fs::MetadataExt;
    let (mut todo, mut out) = (vec![root.to_path_buf()], vec![]);
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() { if m.file_attributes() & 0x406 == 0 { todo.push(e.path()); } } else { let p = e.path(); if want(&p) { out.push(p); } }
        }
        if out.len() > MANY { break; }
    }
    out
}
/// What can be shown in a folder that somebody opened, pictures and films before sounds.
pub fn inside(dir: &Path) -> Option<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().filter(|e| e.file_type().is_ok_and(|t| !t.is_dir())).map(|e| e.path()).filter(|p| belongs(p, is_audio(p))).collect();
    v.sort_by(|a, b| is_audio(a).cmp(&is_audio(b)).then_with(|| natural(a, b)));
    v.into_iter().next().or_else(|| { let mut v = tree(dir, |p| belongs(p, false)); v.sort_by(|a, b| natural_path(a, b)); v.into_iter().next() })
}
/// Same order as an open Explorer window of this folder, otherwise by name like Explorer does.
fn folder(file: &Path, ask: bool) -> Vec<PathBuf> {
    let Some(dir) = file.parent() else { return vec![file.into()] };
    // Songs and pictures are two different sequences, even in one folder.
    let sound = is_audio(file);
    // What we are still writing is no photo yet.
    let belongs = |p: &Path| belongs(p, sound);
    let mut v = if ask { explorer(dir).unwrap_or_default() } else { vec![] };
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
pub fn watch(dir: &Path, below: bool, changed: impl Fn() + Send + 'static) -> Option<Watch> {
    use windows::Win32::System::Threading::*;
    unsafe {
        let h = FindFirstChangeNotificationW(&HSTRING::from(dir), below, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE).ok()?;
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
