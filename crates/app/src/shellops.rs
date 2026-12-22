//! Recycle bin, clipboard and other things Windows does for us.
use crate::lang::tr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use windows::core::{implement, w, Ref, Result, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::Shell::*;

#[derive(Debug, PartialEq)]
pub enum Deleted {
    /// Where the file went inside the recycle bin, so it can come back.
    Recycled(PathBuf),
    /// This drive has no recycle bin. Nothing was deleted.
    NoBin,
    /// why, and whether the file is still there
    Failed(String, bool),
}

#[implement(IFileOperationProgressSink)]
struct Sink { to: Arc<Mutex<Option<PathBuf>>>, no_bin: Arc<Mutex<bool>> }
#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> Result<()> { Ok(()) }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> { Ok(()) }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> Result<()> {
        // Without this flag Windows would erase the file for good. Stop and let the app ask.
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 { *self.no_bin.lock().unwrap() = true; return Err(E_ABORT.into()); }
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, hr: HRESULT, new: Ref<IShellItem>) -> Result<()> {
        if hr.is_ok() { if let Some(n) = new.as_ref() { *self.to.lock().unwrap() = path_of(n); } }
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> { Ok(()) }
    fn ResetTimer(&self) -> Result<()> { Ok(()) }
    fn PauseTimer(&self) -> Result<()> { Ok(()) }
    fn ResumeTimer(&self) -> Result<()> { Ok(()) }
}
fn path_of(i: &IShellItem) -> Option<PathBuf> { unsafe { let s = i.GetDisplayName(SIGDN_FILESYSPATH).ok()?; let p = s.to_string().ok().map(PathBuf::from); CoTaskMemFree(Some(s.0 as _)); p } }
fn item(p: &Path) -> Result<IShellItem> { unsafe { SHCreateItemFromParsingName(&HSTRING::from(p), None) } }

/// Runs on a thread with COM set up for the shell.
pub fn on_shell_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> std::thread::JoinHandle<T> {
    std::thread::Builder::new().name("shell".into()).spawn(move || unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE); let r = f(); CoUninitialize(); r }).expect("thread")
}

pub fn recycle(p: &Path) -> Deleted {
    let r = (|| -> Result<Deleted> {
        unsafe {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            op.SetOperationFlags(FILEOPERATION_FLAGS(FOFX_RECYCLEONDELETE.0 | FOFX_EARLYFAILURE.0) | FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOF_WANTNUKEWARNING)?;
            let (to, no_bin) = (Arc::new(Mutex::new(None)), Arc::new(Mutex::new(false)));
            let s: IFileOperationProgressSink = Sink { to: to.clone(), no_bin: no_bin.clone() }.into();
            op.DeleteItem(&item(p)?, &s)?;
            let r = op.PerformOperations();
            if *no_bin.lock().unwrap() { return Ok(Deleted::NoBin); }
            r?;
            if p.exists() { return Ok(Deleted::Failed("Windows did not delete the file.".into(), true)); }
            let t = to.lock().unwrap().take();
            Ok(t.map_or_else(|| Deleted::Failed(String::new(), false), Deleted::Recycled))
        }
    })();
    r.unwrap_or_else(|e| Deleted::Failed(e.message(), p.exists()))
}

/// Brings a recycled file back to where it was. Fails when something else has its name now.
pub fn restore(from: &Path, to: &Path) -> std::result::Result<(), String> {
    if to.exists() { return Err("A file with this name exists again.".into()); }
    (|| -> Result<()> {
        unsafe {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            op.SetOperationFlags(FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI)?;
            op.MoveItem(&item(from)?, &item(to.parent().unwrap_or(to))?, &HSTRING::from(to.file_name().unwrap_or_default()), None)?;
            op.PerformOperations()
        }
    })().map_err(|e| e.message())?;
    if to.exists() { Ok(()) } else { Err("Windows did not restore the file.".into()) }
}

pub fn show_in_folder(p: &Path) {
    let p = p.to_path_buf();
    on_shell_thread(move || unsafe {
        let pidl = ILCreateFromPathW(&HSTRING::from(&*p));
        if !pidl.is_null() { let _ = SHOpenFolderAndSelectItems(pidl, None, 0); ILFree(Some(pidl)); }
    });
}
/// Opens a web address in the default browser. Only https addresses that this program made.
pub fn open_url(u: &str) {
    if !u.starts_with("https://") { return; }
    let u = u.to_string();
    on_shell_thread(move || unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(u), PCWSTR::null(), PCWSTR::null(), windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL); });
}
pub fn open_with(p: &Path, hwnd: HWND) {
    let (p, h) = (p.to_path_buf(), hwnd.0 as usize);
    on_shell_thread(move || unsafe { let f = HSTRING::from(&*p); let i = OPENASINFO { pcszFile: PCWSTR(f.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_EXEC | OAIF_HIDE_REGISTRATION }; let _ = SHOpenWithDialog(Some(HWND(h as _)), &i); });
}

// ---- clipboard

fn put(format: u32, bytes: &[u8]) -> Result<()> {
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1))?;
        let p = GlobalLock(h) as *mut u8;
        if p.is_null() { return Err(windows::core::Error::from_thread()); }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        let _ = GlobalUnlock(h);
        // The clipboard owns the memory once this succeeds.
        if let Err(e) = SetClipboardData(format, Some(HANDLE(h.0))) { let _ = GlobalFree(Some(h)); return Err(e); }
        Ok(())
    }
}
/// Finished clipboard contents: format and bytes.
pub type Ready = Vec<(u32, Vec<u8>)>;
pub struct Clip<'a> { pub text: Option<&'a str>, pub files: &'a [PathBuf], pub image: Option<(&'a [u8], usize, usize)> }

/// Turns pictures and texts into clipboard formats. Can take a while for big pictures, so do it on a worker.
pub fn prepare(c: &Clip) -> Ready {
    let mut v: Ready = vec![];
    if let Some(t) = c.text { v.push((13, t.replace('\n', "\r\n").encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()).collect())); }
    if !c.files.is_empty() {
        let mut b = vec![0u8; 20];
        b[0] = 20;
        b[16] = 1;
        use std::os::windows::ffi::OsStrExt;
        for f in c.files { b.extend(f.as_os_str().encode_wide().chain([0]).flat_map(|c| c.to_le_bytes())); }
        b.extend([0, 0]);
        v.push((15, b));
    }
    if let Some((px, w, h)) = c.image {
        if let Ok(p) = cp_core::encode::png(px, w, h, None) { v.push((unsafe { RegisterClipboardFormatW(w!("PNG")) }, p)); }
        // Older programs want a bitmap: bottom row first, BGR.
        let stride = (w * 3).next_multiple_of(4);
        let mut b = Vec::with_capacity(40 + stride * h);
        b.extend(40u32.to_le_bytes());
        b.extend((w as i32).to_le_bytes());
        b.extend((h as i32).to_le_bytes());
        b.extend([1, 0, 24, 0]);
        b.extend([0u8; 24]);
        for y in (0..h).rev() {
            let at = b.len();
            for p in px[y * w * 4..][..w * 4].chunks_exact(4) { let a = p[3] as u32; let m = |v: u8| ((v as u32 * a + 255 * (255 - a) + 127) / 255) as u8; b.extend([m(p[2]), m(p[1]), m(p[0])]); }
            b.resize(at + stride, 0);
        }
        v.push((8, b));
    }
    v
}
/// Replaces the clipboard. Everything given is offered at once.
pub fn set_clipboard(hwnd: HWND, data: &Ready) -> Result<()> {
    // Tests must never touch the clipboard of the person at the PC.
    if std::env::var_os("CLEARPANE_TEST").is_some() {
        let d = crate::settings::dir();
        for n in ["clip.txt", "clip.files", "clip.png"] { let _ = std::fs::remove_file(d.join(n)); }
        for (f, b) in data {
            let text = |b: &[u8]| String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).trim_end_matches('\0').to_string();
            let _ = match f { 13 => std::fs::write(d.join("clip.txt"), text(b)), 15 => std::fs::write(d.join("clip.files"), text(&b[20..])), 8 => Ok(()), _ => std::fs::write(d.join("clip.png"), b) };
        }
        return Ok(());
    }
    unsafe {
        let mut tries = 0;
        while let Err(e) = OpenClipboard(Some(hwnd)) { tries += 1; if tries > 20 { return Err(e); } std::thread::sleep(std::time::Duration::from_millis(10)); }
        let r = (|| -> Result<()> { EmptyClipboard()?; for (f, b) in data { put(*f, b)?; } Ok(()) })();
        let _ = CloseClipboard();
        r
    }
}

// ---- pictures, dialogs, printing

/// The small picture Windows shows for a file. On slow drives only when it already has one.
pub fn thumbnail(p: &Path, side: i32, slow: bool) -> Option<(Vec<u8>, usize, usize)> {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(p), None).ok()?;
        let h = f.GetImage(SIZE { cx: side * 2, cy: side * 2 }, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK | if slow { SIIGBF_INCACHEONLY } else { SIIGBF(0) }).ok()?;
        let mut b = BITMAP::default();
        GetObjectW(h.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as _));
        let (w, ht) = (b.bmWidth.max(0) as usize, b.bmHeight.unsigned_abs() as usize);
        let mut v = vec![0u8; w * ht * 4];
        let mut i = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: -(ht as i32), biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let dc = GetDC(None);
        let n = if w * ht > 0 && w * ht < 16_000_000 { GetDIBits(dc, h, 0, ht as u32, Some(v.as_mut_ptr() as _), &mut i, DIB_RGB_COLORS) } else { 0 };
        ReleaseDC(None, dc);
        let _ = DeleteObject(h.into());
        if n == 0 { return None; }
        // Some have a see-through background, most have no alpha at all. Put the first kind on grey.
        let has = v.chunks_exact(4).any(|p| p[3] != 0);
        for p in v.chunks_exact_mut(4) { let k = if has { (255 - p[3] as u32) * 0x80 / 255 } else { 0 }; let (b, r) = (p[0], p[2]); p[0] = (r as u32 + k).min(255) as u8; p[1] = (p[1] as u32 + k).min(255) as u8; p[2] = (b as u32 + k).min(255) as u8; p[3] = 255; }
        Some((v, w, ht))
    }
}
fn name_of(i: &IShellItem) -> Option<PathBuf> { path_of(i) }
pub fn pick_folder(hwnd: HWND, title: &str) -> Option<PathBuf> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        d.SetTitle(&HSTRING::from(&*tr(title))).ok()?;
        d.Show(Some(hwnd)).ok()?;
        name_of(&d.GetResult().ok()?)
    }
}
/// Where to save. `kinds` are the offered endings, the first one is chosen.
pub fn pick_save(hwnd: HWND, dir: Option<&Path>, name: &str, kinds: &[String]) -> Option<PathBuf> {
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    unsafe {
        let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_ALL).ok()?;
        let t: Vec<(HSTRING, HSTRING)> = kinds.iter().map(|k| (HSTRING::from(&*tr(&match k.as_str() { "jpg" => "JPG, small files".to_string(), "png" => "PNG, nothing lost".into(), "tif" => "TIFF, nothing lost, large".into(), k => format!("{}, like the original", k.to_uppercase()) })), HSTRING::from(format!("*.{k}")))).collect();
        let f: Vec<COMDLG_FILTERSPEC> = t.iter().map(|t| COMDLG_FILTERSPEC { pszName: PCWSTR(t.0.as_ptr()), pszSpec: PCWSTR(t.1.as_ptr()) }).collect();
        d.SetFileTypes(&f).ok()?;
        d.SetDefaultExtension(&HSTRING::from(kinds[0].as_str())).ok()?;
        d.SetFileName(&HSTRING::from(name)).ok()?;
        if let Some(i) = dir.and_then(|d| item(d).ok()) { let _ = d.SetFolder(&i); }
        d.SetOptions(d.GetOptions().ok()? | FOS_OVERWRITEPROMPT | FOS_FORCEFILESYSTEM).ok()?;
        d.Show(Some(hwnd)).ok()?;
        name_of(&d.GetResult().ok()?)
    }
}
pub fn open_text(p: &Path) { unsafe { ShellExecuteW(None, w!("open"), w!("notepad.exe"), &HSTRING::from(format!("\"{}\"", p.display())), PCWSTR::null(), windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL); } }
/// Windows' own window for printing photos, with paper, size and preview. Dropping a file on this object opens it.
pub fn print(p: &Path) -> Result<()> {
    use windows::Win32::System::Ole::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        OleInitialize(None)?;
        let t: IDropTarget = CoCreateInstance(&windows::core::GUID::from_u128(0x60fd46de_f830_4894_a628_6fa81bc0190d), None, CLSCTX_ALL)?;
        let d: IDataObject = item(p)?.BindToHandler(None, &BHID_DataObject)?;
        let mut e = DROPEFFECT_COPY;
        t.DragEnter(&d, Default::default(), Default::default(), &mut e)?;
        t.Drop(&d, Default::default(), Default::default(), &mut e)?;
        // The window belongs to this thread or to one that it started. Keep both alive while it is open.
        let (mut m, mut quiet) = (MSG::default(), std::time::Instant::now());
        while quiet.elapsed().as_secs() < 5 {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); quiet = std::time::Instant::now(); }
            unsafe extern "system" fn seen(h: HWND, p: LPARAM) -> windows::core::BOOL { if IsWindowVisible(h).as_bool() { *(p.0 as *mut bool) = true; } true.into() }
            let mut open = false;
            let _ = EnumThreadWindows(windows::Win32::System::Threading::GetCurrentThreadId(), Some(seen), LPARAM(&mut open as *mut bool as isize));
            if open { quiet = std::time::Instant::now(); }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        OleUninitialize();
        Ok(())
    }
}
pub fn set_wallpaper(p: &Path) -> Result<()> {
    unsafe {
        let d: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        d.SetPosition(DWPOS_FILL)?;
        d.SetWallpaper(PCWSTR::null(), &HSTRING::from(p))
    }
}

/// Lets go of files where the pointer drops them. Only copies can be made, so nothing ever leaves its folder.
pub fn drag(hwnd: HWND, files: &[PathBuf]) -> Result<()> {
    // Nobody holds the button on the invisible test desktop.
    if std::env::var_os("CLEARPANE_TEST").is_some() { let _ = std::fs::write(crate::settings::dir().join("drag.files"), files.iter().map(|f| f.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n")); return Ok(()); }
    use windows::Win32::System::Ole::*;
    unsafe {
        OleInitialize(None)?;
        let ids: Vec<_> = files.iter().map(|f| ILCreateFromPathW(&HSTRING::from(&**f))).filter(|p| !p.is_null()).collect();
        let r = (|| -> Result<()> {
            let a = SHCreateShellItemArrayFromIDLists(&ids.iter().map(|p| *p as *const _).collect::<Vec<_>>())?;
            let d: IDataObject = a.BindToHandler(None, &BHID_DataObject)?;
            SHDoDragDrop(Some(hwnd), &d, None, DROPEFFECT_COPY | DROPEFFECT_LINK).map(|_| ())
        })();
        for p in ids { ILFree(Some(p)); }
        OleUninitialize();
        r
    }
}

/// Text on the clipboard, if there is any.
pub fn clipboard_text(hwnd: HWND) -> Option<String> {
    if std::env::var_os("CLEARPANE_TEST").is_some() { return std::fs::read_to_string(crate::settings::dir().join("clip.txt")).ok(); }
    unsafe {
        OpenClipboard(Some(hwnd)).ok()?;
        let r = (|| { let h = GetClipboardData(13).ok()?; let g = HGLOBAL(h.0); let p = GlobalLock(g) as *const u16; if p.is_null() { return None; } let max = (GlobalSize(g) / 2).min(1 << 20); let v = std::slice::from_raw_parts(p, max); let n = v.iter().position(|c| *c == 0).unwrap_or(max); let s = String::from_utf16_lossy(&v[..n]); let _ = GlobalUnlock(g); Some(s) })();
        let _ = CloseClipboard();
        r
    }
}
/// Bytes of one clipboard format. The clipboard has to be open.
unsafe fn held(format: u32) -> Option<Vec<u8>> {
    let g = HGLOBAL(GetClipboardData(format).ok()?.0);
    let p = GlobalLock(g) as *const u8;
    if p.is_null() { return None; }
    let v = std::slice::from_raw_parts(p, GlobalSize(g).min(1 << 30)).to_vec();
    let _ = GlobalUnlock(g);
    Some(v)
}
/// A bitmap from the clipboard has no file header. This one says where its pixels begin.
fn bmp(d: &[u8]) -> Option<Vec<u8>> {
    let u = |i: usize| Some(u32::from_le_bytes(d.get(i..i + 4)?.try_into().ok()?));
    let (head, bits, how, used) = (u(0)?, u(12)? >> 16, u(16)?, u(32)?);
    let masks = if head == 40 { match how { 3 => 12, 6 => 16, _ => 0 } } else { 0 };
    let table = if bits <= 8 { 4 * if used > 0 { used.min(256) } else { 1 << bits } } else { 0 };
    let at = 14u32.checked_add(head)?.checked_add(masks + table)?;
    if at as usize > d.len() + 14 { return None; }
    let mut o = b"BM".to_vec();
    o.extend((d.len() as u32 + 14).to_le_bytes());
    o.extend([0; 4]);
    o.extend(at.to_le_bytes());
    o.extend(d);
    Some(o)
}
/// What somebody copied elsewhere: files as they are, a picture as a file of our own.
pub fn pasted(hwnd: HWND) -> std::result::Result<Vec<PathBuf>, String> {
    let nothing = || "There is no picture or file to paste".to_string();
    let dir = crate::settings::dir();
    let (files, pic) = if std::env::var_os("CLEARPANE_TEST").is_some() {
        (std::fs::read_to_string(dir.join("paste.files")).ok().map(|t| t.lines().map(PathBuf::from).collect::<Vec<_>>()).unwrap_or_default(), std::fs::read(dir.join("paste.dib")).ok().and_then(|d| bmp(&d)).map(|d| (d, "bmp")))
    } else { unsafe {
        OpenClipboard(Some(hwnd)).map_err(|_| "Another program is using the clipboard. Try again.".to_string())?;
        let mut files = vec![];
        if let Ok(h) = GetClipboardData(15) { let d = HDROP(h.0); for i in 0..DragQueryFileW(d, u32::MAX, None) { let mut b = vec![0u16; DragQueryFileW(d, i, None) as usize + 1]; let n = DragQueryFileW(d, i, Some(&mut b)) as usize; files.push(PathBuf::from(String::from_utf16_lossy(&b[..n]))); } }
        let pic = held(RegisterClipboardFormatW(w!("PNG"))).filter(|d| d.starts_with(b"\x89PNG")).map(|d| (d, "png")).or_else(|| held(8).and_then(|d| bmp(&d)).map(|d| (d, "bmp")));
        let _ = CloseClipboard();
        (files, pic)
    } };
    if !files.is_empty() { return Ok(files); }
    let (d, ext) = pic.ok_or_else(nothing)?;
    let to = dir.join("pasted");
    std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    // The last fifty stay, so that a pasted picture can be found again.
    let mut old: Vec<_> = std::fs::read_dir(&to).into_iter().flatten().flatten().map(|e| e.path()).collect();
    old.sort();
    for p in old.iter().rev().skip(49) { let _ = std::fs::remove_file(p); }
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let f = to.join(format!("Pasted {:04}-{:02}-{:02} {:02}.{:02}.{:02}.{:03}.{ext}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds));
    std::fs::write(&f, d).map_err(|e| e.to_string())?;
    Ok(vec![f])
}
/// The profile Windows uses for the monitor of this window. None means plain sRGB.
pub fn monitor_icc(hwnd: HWND) -> Option<Vec<u8>> {
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::ColorSystem::GetICMProfileW;
    unsafe {
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi as *mut _ as _).as_bool() { return None; }
        let dc = CreateDCW(w!("DISPLAY"), PCWSTR(mi.szDevice.as_ptr()), None, None);
        let (mut b, mut n) = ([0u16; 512], 512);
        let ok = GetICMProfileW(dc, &mut n, Some(windows::core::PWSTR(b.as_mut_ptr()))).as_bool();
        let _ = DeleteDC(dc);
        if !ok { return None; }
        let p = PCWSTR(b.as_ptr()).to_string().ok()?;
        if p.to_lowercase().contains("srgb color space profile") { return None; }
        std::fs::read(p).ok().filter(|d| d.len() > 128 && d.len() < 8 << 20)
    }
}
