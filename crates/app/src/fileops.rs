//! Moving, copying and naming files. Nothing in here ever writes over a file that is there.
use std::path::{Path, PathBuf};
use windows::core::{Error, HRESULT, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;

pub const STOPPED: &str = "stopped";
/// "photo.jpg", then "photo (2).jpg" and so on.
pub fn numbered(dir: &Path, name: &str, n: u32) -> PathBuf {
    if n < 2 { return dir.join(name); }
    let p = Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    dir.join(match p.extension() { Some(e) => format!("{stem} ({n}).{}", e.to_string_lossy()), None => format!("{stem} ({n})") })
}
fn is(e: &Error, w: WIN32_ERROR) -> bool { e.code() == HRESULT::from_win32(w.0) }
type Tell<'a> = &'a dyn Fn(f32) -> bool;
unsafe extern "system" fn step(total: i64, done: i64, _: i64, _: i64, _: u32, _: LPPROGRESS_ROUTINE_CALLBACK_REASON, _: HANDLE, _: HANDLE, data: *const core::ffi::c_void) -> COPYPROGRESSROUTINE_PROGRESS {
    let tell = &*(data as *const Tell);
    if tell(if total > 0 { done as f32 / total as f32 } else { 0.0 }) { PROGRESS_CONTINUE } else { PROGRESS_CANCEL }
}
/// Tries again for a moment when a virus scanner or a player still holds the file.
fn patient(mut f: impl FnMut() -> windows::core::Result<()>) -> windows::core::Result<()> {
    for _ in 0..10 { match f() { Err(e) if is(&e, ERROR_SHARING_VIOLATION) => std::thread::sleep(std::time::Duration::from_millis(100)), r => return r } }
    f()
}
/// Puts a file or a copy of it into another folder. A name that is taken gets a number. `tell` hears how far it is and says whether to go on.
pub fn carry(from: &Path, dir: &Path, copy: bool, tell: Tell) -> Result<PathBuf, String> {
    if !copy && from.parent().is_some_and(|d| crate::folder::same(d, dir)) { return Err("It is in that folder already.".into()); }
    let name = from.file_name().ok_or("It has no name.")?.to_string_lossy().into_owned();
    let data = &tell as *const Tell as *const core::ffi::c_void;
    for n in 1..100_000 {
        let to = numbered(dir, &name, n);
        if to.exists() { continue; }
        let (a, b) = (HSTRING::from(from), HSTRING::from(&*to));
        let r = patient(|| unsafe { if copy { CopyFileExW(&a, &b, Some(step), Some(data), None, COPY_FILE_FAIL_IF_EXISTS) } else { MoveFileWithProgressW(&a, &b, Some(step), Some(data), MOVEFILE_COPY_ALLOWED | MOVEFILE_WRITE_THROUGH) } });
        match r {
            Ok(()) => return Ok(to),
            Err(e) if is(&e, ERROR_FILE_EXISTS) || is(&e, ERROR_ALREADY_EXISTS) => continue,
            Err(e) if is(&e, ERROR_REQUEST_ABORTED) => return Err(STOPPED.into()),
            Err(e) => return Err(e.message()),
        }
    }
    Err("That folder has too many files with this name.".into())
}
/// Gives a file another name in its folder.
pub fn rename(from: &Path, to: &Path) -> Result<(), String> {
    // Only small and capital letters differ: then it is the file itself that stands there.
    if to.exists() && !crate::folder::same(from, to) { return Err("There is already a file with this name.".into()); }
    patient(|| unsafe { MoveFileExW(&HSTRING::from(from), &HSTRING::from(to), MOVEFILE_WRITE_THROUGH) }).map_err(|e| if is(&e, ERROR_ALREADY_EXISTS) || is(&e, ERROR_FILE_EXISTS) { "There is already a file with this name.".into() } else { e.message() })
}
/// Back to where it was, on another drive too. Never over a file that stands there now.
pub fn back(now: &Path, was: &Path) -> Result<(), String> {
    if now.parent() == was.parent() { return rename(now, was); }
    if was.exists() { return Err("There is already a file with this name.".into()); }
    patient(|| unsafe { MoveFileExW(&HSTRING::from(now), &HSTRING::from(was), MOVEFILE_COPY_ALLOWED | MOVEFILE_WRITE_THROUGH) }).map_err(|e| if is(&e, ERROR_ALREADY_EXISTS) || is(&e, ERROR_FILE_EXISTS) { "There is already a file with this name.".into() } else { e.message() })
}
/// Letters that Windows does not allow in a name.
pub fn forbidden(c: char) -> bool { c < ' ' || r#"\/:*?"<>|"#.contains(c) }
/// What is wrong with this name, if anything. Without its ending.
pub fn wrong(stem: &str) -> Option<&'static str> {
    let s = stem.trim();
    if s.is_empty() { return Some("Type a name."); }
    if s.chars().any(forbidden) { return Some("A name cannot contain \\ / : * ? \" < > |"); }
    let up = s.split('.').next().unwrap_or("").trim().to_uppercase();
    let device = matches!(up.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (up.len() == 4 && (up.starts_with("COM") || up.starts_with("LPT")) && up.as_bytes()[3].is_ascii_digit());
    if device { return Some("Windows keeps this name for itself."); }
    (s.encode_utf16().count() > 200).then_some("This name is too long.")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn room(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("cp-ops-{}-{n}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(d.join("to")).unwrap(); d }
    #[test]
    fn nothing_is_ever_written_over() {
        let d = room("a");
        let (f, to) = (d.join("a.b.jpg"), d.join("to"));
        for (i, want) in ["a.b.jpg", "a.b (2).jpg", "a.b (3).jpg"].iter().enumerate() { std::fs::write(&f, [i as u8]).unwrap(); assert_eq!(carry(&f, &to, i == 1, &|_| true).unwrap(), to.join(want)); assert_eq!(f.exists(), i == 1); assert_eq!(std::fs::read(to.join(want)).unwrap(), [i as u8]); }
        assert_eq!(std::fs::read(to.join("a.b.jpg")).unwrap(), [0]);
        assert!(carry(&to.join("a.b.jpg"), &to, false, &|_| true).is_err());
        assert_eq!(carry(&to.join("a.b.jpg"), &to, true, &|_| true).unwrap(), to.join("a.b (4).jpg"));
        std::fs::write(&f, [9]).unwrap();
        assert!(rename(&f, &d.join("to")).is_err() && f.exists());
        rename(&f, &d.join("A.B.jpg")).unwrap();
        assert!(std::fs::read_dir(&d).unwrap().flatten().any(|e| e.file_name() == "A.B.jpg"));
        std::fs::write(d.join("c.jpg"), [1]).unwrap();
        assert!(rename(&f, &d.join("c.jpg")).is_err());
        assert_eq!(std::fs::read(d.join("c.jpg")).unwrap(), [1]);
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn stopping_leaves_the_original_and_no_half_copy() {
        let d = room("b");
        let f = d.join("big.bin");
        std::fs::write(&f, vec![7u8; 30 << 20]).unwrap();
        assert_eq!(carry(&f, &d.join("to"), true, &|k| k < 0.3), Err(STOPPED.to_string()));
        assert!(f.exists() && std::fs::read_dir(d.join("to")).unwrap().next().is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn names_windows_refuses() {
        for n in ["", "  ", "a/b", "what?", "con", "NUL.old", "com1"] { assert!(wrong(n).is_some(), "{n}"); }
        for n in ["a", "Ferien in \u{41c}\u{43e}\u{441}\u{43a}\u{432}\u{430}", "\u{65e5}\u{672c} 2026.12", "console", "com10"] { assert!(wrong(n).is_none(), "{n}"); }
    }
}
