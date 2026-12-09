//! Writes a turn into the file itself without touching a single pixel: only the note that says which side is up.
use crate::exif;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Ok(false) when this kind of file has no safe place for the note.
pub fn save(p: &Path, o: u8) -> Result<bool, String> {
    if !(1..=8).contains(&o) { return Err("no such turn".into()); }
    let mut f = File::open(p).map_err(|e| e.to_string())?;
    let mut h = [0u8; 4];
    f.read_exact(&mut h).map_err(|e| e.to_string())?;
    // JPEG-LS begins almost the same, but nobody looks for a note in it.
    match h { [0xFF, 0xD8, 0xFF, x] if x != 0xF7 => jpeg(p, f, o), [b'I', b'I', 42, 0] => tiff(p, f, o, false), [b'M', b'M', 0, 42] => tiff(p, f, o, true), _ => Ok(false) }
}

/// Called with true before a turned file takes the place of the old one, and with false afterwards. If the power goes in between, the next start can finish it.
pub static JOURNAL: std::sync::OnceLock<fn(&Path, &Path, bool)> = std::sync::OnceLock::new();
type Seen = Option<(u64, std::time::SystemTime)>;
fn seen(p: &Path) -> Seen { let m = std::fs::metadata(p).ok()?; Some((m.len(), m.modified().ok()?)) }
/// Swaps the turned file in, unless someone else wrote the old one since we read it.
fn swap_turned(t: &Path, p: &Path, was: Seen) -> Result<bool, String> {
    if seen(p) != was { tidy(t); return Err("Another program changed the file meanwhile.".into()); }
    // Only real files: a copy that is still being made has no name to lose.
    let j = JOURNAL.get().filter(|_| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(".clearpane-")));
    if let Some(j) = j { j(t, p, true); }
    let r = swap_existing(t, p);
    if let Some(j) = j.filter(|_| p.exists()) { j(t, p, false); }
    r.map(|_| true)
}
/// The same for every kind that can hold it. `from` is how the file is shown now.
pub fn turn(p: &Path, from: u8, to: u8) -> Result<bool, String> {
    if save(p, to)? { return Ok(true); }
    let e = |e: std::io::Error| e.to_string();
    if std::fs::metadata(p).map_err(e)?.len() > 400 << 20 { return Ok(false); }
    let was = seen(p);
    let d = std::fs::read(p).map_err(e)?;
    let Some(new) = crate::turnkinds::turned(&d, from, to) else { return Ok(false) };
    let t = beside(p);
    let r = (|| -> Result<(), String> {
        let mut w = OpenOptions::new().write(true).create_new(true).open(&t).map_err(e)?;
        w.write_all(&new).and_then(|_| w.sync_all()).map_err(e)?;
        drop(w);
        if std::fs::read(&t).map_err(e)? != new { return Err("The new file could not be checked.".into()); }
        Ok(())
    })();
    if r.is_err() { tidy(&t); }
    r.and_then(|_| swap_turned(&t, p, was))
}

/// Two or four bytes inside the file. Nothing else moves, so there is no moment in which the file is half written.
fn patch(p: &Path, at: u64, b: &[u8]) -> Result<bool, String> {
    let mut f = OpenOptions::new().read(true).write(true).open(p).map_err(|e| e.to_string())?;
    f.seek(SeekFrom::Start(at)).and_then(|_| f.write_all(b)).and_then(|_| f.sync_data()).map_err(|e| e.to_string())?;
    Ok(true)
}
fn value(o: u8, be: bool, long: bool) -> Vec<u8> { match (be, long) { (true, false) => vec![0, o], (false, false) => vec![o, 0], (true, true) => vec![0, 0, 0, o], (false, true) => vec![o, 0, 0, 0] } }

fn jpeg(p: &Path, mut f: File, o: u8) -> Result<bool, String> {
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    let mut at = 2u64;
    // Where a new note would go: after the JFIF header when there is one.
    let mut put = 2u64;
    let e = |e: std::io::Error| e.to_string();
    loop {
        let mut h = [0u8; 4];
        f.seek(SeekFrom::Start(at)).map_err(e)?;
        if f.read_exact(&mut h).is_err() || h[0] != 0xFF { return Ok(false); }
        if h[1] == 0xFF { at += 1; continue; }
        if h[1] == 0xDA || h[1] == 0xD9 { break; }
        let n = u16::from_be_bytes([h[2], h[3]]) as u64;
        if n < 2 || at + 2 + n > len { return Ok(false); }
        if h[1] == 0xE0 && at == 2 { put = at + 2 + n; }
        if h[1] == 0xE1 && n > 16 {
            let mut d = vec![0u8; n as usize - 2];
            f.read_exact(&mut d).map_err(e)?;
            if d.starts_with(b"Exif\0\0") {
                let t = &d[6..];
                let x = exif::parse(t);
                if let Some((v, be)) = x.orientation_at {
                    let long = t.get(v - 6..v - 4).is_some_and(|k| k == if be { [0, 4] } else { [4, 0] });
                    return patch(p, at + 4 + 6 + v as u64, &value(o, be, long));
                }
                let Some(new) = with_note(t, o) else { return Ok(false) };
                return rewrite(p, &mut f, at, at + 2 + n, &segment(&new), len, o);
            }
        }
        at += 2 + n;
    }
    let t = [&b"II*\0\x08\0\0\0"[..], &[1, 0, 0x12, 1, 3, 0, 1, 0, 0, 0, o, 0, 0, 0, 0, 0, 0, 0]].concat();
    rewrite(p, &mut f, put, put, &segment(&t), len, o)
}
fn segment(t: &[u8]) -> Vec<u8> { let n = (t.len() + 8) as u16; [&[0xFF, 0xE1, (n >> 8) as u8, n as u8][..], b"Exif\0\0", t].concat() }
/// The camera's own block with one more entry. All places in it count from its start, so a longer copy of the first list can go to the end.
pub(crate) fn with_note(t: &[u8], o: u8) -> Option<Vec<u8>> {
    let be = match t.get(..4)? { [b'M', b'M', 0, 42] => true, [b'I', b'I', 42, 0] => false, _ => return None };
    let r16 = |a: usize| t.get(a..a + 2).map(|b| if be { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) });
    let w16 = |v: u16| if be { v.to_be_bytes() } else { v.to_le_bytes() };
    let w32 = |v: u32| if be { v.to_be_bytes() } else { v.to_le_bytes() };
    let b = t.get(4..8)?;
    let ifd = if be { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } as usize;
    let n = r16(ifd)? as usize;
    let list = t.get(ifd + 2..ifd + 2 + n * 12 + 4)?;
    let mut v = t.to_vec();
    if v.len() % 2 == 1 { v.push(0); }
    let at = v.len() as u32;
    v[4..8].copy_from_slice(&w32(at));
    v.extend(w16(n as u16 + 1));
    let k = (0..n).take_while(|i| r16(ifd + 2 + i * 12).is_some_and(|x| x < 0x112)).count() * 12;
    v.extend(&list[..k]);
    v.extend([&w16(0x112)[..], &w16(3), &w32(1), &w16(o as u16), &[0, 0]].concat());
    v.extend(&list[k..]);
    (v.len() + 8 <= 65535).then_some(v)
}
/// The same file with bytes `a..b` replaced. Written beside the original, checked, and only then swapped in.
fn rewrite(p: &Path, f: &mut File, a: u64, b: u64, new: &[u8], len: u64, o: u8) -> Result<bool, String> {
    if len > 400 << 20 { return Ok(false); }
    let was = seen(p);
    let t = beside(p);
    let r = (|| -> Result<(), String> {
        let e = |e: std::io::Error| e.to_string();
        let mut w = OpenOptions::new().write(true).create_new(true).open(&t).map_err(e)?;
        f.seek(SeekFrom::Start(0)).map_err(e)?;
        std::io::copy(&mut (&mut *f).take(a), &mut w).map_err(e)?;
        w.write_all(new).map_err(e)?;
        f.seek(SeekFrom::Start(b)).map_err(e)?;
        std::io::copy(f, &mut w).map_err(e)?;
        w.sync_all().map_err(e)?;
        drop(w);
        // Read it back before the original goes.
        let mut c = File::open(&t).map_err(e)?;
        if c.metadata().map_err(e)?.len() != len - (b - a) + new.len() as u64 { return Err("The new file is not complete.".into()); }
        let mut back = vec![0; new.len()];
        c.seek(SeekFrom::Start(a)).and_then(|_| c.read_exact(&mut back)).map_err(e)?;
        if back != new || exif::parse(&back[10..]).orientation != o { return Err("The new file could not be checked.".into()); }
        Ok(())
    })();
    if r.is_err() { tidy(&t); }
    r.and_then(|_| swap_turned(&t, p, was))
}
/// A name next to `p` that nobody else uses or can guess.
pub fn beside(p: &Path) -> PathBuf {
    use std::hash::{BuildHasher, Hasher};
    p.with_file_name(format!(".clearpane-{:016x}.part", std::collections::hash_map::RandomState::new().build_hasher().finish()))
}
/// The same file on the disk, whatever the two paths look like: linked folders, mapped drives, short names.
pub fn one_file(a: &Path, b: &Path) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{Foundation::HANDLE, Storage::FileSystem::*};
    let id = |p: &Path| -> Option<(u32, u32, u32)> {
        let f = File::open(p).ok()?;
        let mut i = BY_HANDLE_FILE_INFORMATION::default();
        unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut i).ok()?; }
        Some((i.dwVolumeSerialNumber, i.nFileIndexHigh, i.nFileIndexLow))
    };
    id(a).is_some_and(|x| id(b) == Some(x))
}
/// Gives the finished file its name. Virus scanners and sync programs can hold a new file for a moment.
pub fn name_it(t: &Path, p: &Path) -> Result<(), String> {
    let mut e = String::new();
    for i in 0..12 { if i > 0 { std::thread::sleep(std::time::Duration::from_millis(50 * i)); } match std::fs::rename(t, p) { Ok(()) => return Ok(()), Err(x) => e = x.to_string() } }
    Err(e)
}
/// Takes a file of ours away, for the same reason with patience.
pub fn tidy(t: &Path) { for i in 0..12 { if i > 0 { std::thread::sleep(std::time::Duration::from_millis(50 * i)); } if std::fs::remove_file(t).is_ok() || !t.exists() { return; } } }
/// A copy under a name that must be free.
pub fn copy_new(from: &Path, to: &Path) -> Result<(), String> { unsafe { windows::Win32::Storage::FileSystem::CopyFileW(&windows::core::HSTRING::from(from), &windows::core::HSTRING::from(to), true) }.map_err(|e| e.message()) }
/// Puts the finished file `t` in the place of `p`. An existing file keeps its date of creation and its rights.
/// Whatever goes wrong, one complete version stands under the name `p` afterwards if there was one before.
pub fn swap(t: &Path, p: &Path) -> Result<(), String> {
    if p.exists() { return swap_existing(t, p); }
    std::fs::rename(t, p).map_err(|e| { tidy(t); e.to_string() })
}
/// Like `swap`, but a file that is gone stays gone.
pub fn swap_existing(t: &Path, p: &Path) -> Result<(), String> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::*;
    // Without a name for the old version Windows may delete it before the new one has its name.
    if !p.exists() { tidy(t); return Err("The file is gone.".into()); }
    let old = t.with_extension("old");
    let r = unsafe { ReplaceFileW(&HSTRING::from(p), &HSTRING::from(t), &HSTRING::from(&*old), REPLACEFILE_IGNORE_MERGE_ERRORS, None, None) };
    // Drives without Windows' own file system do not know this. There the new file simply takes the name, in one step.
    if r.is_err() && t.exists() && p.exists() && !old.exists() && name_it(t, p).is_ok() { return Ok(()); }
    put_right(t, p, &old);
    r.map_err(|e| e.message())
}
/// Cleans up after the swap. Nothing is deleted before the name `p` is taken.
fn put_right(t: &Path, p: &Path, old: &Path) {
    if !p.exists() && old.exists() { let _ = std::fs::rename(old, p); }
    // It was there a moment ago, so the new version may be the only one left.
    if !p.exists() { let _ = std::fs::rename(t, p); }
    if p.exists() { tidy(old); tidy(t); }
}

fn tiff(p: &Path, mut f: File, o: u8, be: bool) -> Result<bool, String> {
    let e = |e: std::io::Error| e.to_string();
    let mut rd = |at: u64, n: usize| -> Result<Vec<u8>, String> { let mut b = vec![0; n]; f.seek(SeekFrom::Start(at)).and_then(|_| f.read_exact(&mut b)).map_err(e)?; Ok(b) };
    let num = |b: &[u8]| if be { b.iter().fold(0u64, |a, x| a << 8 | *x as u64) } else { b.iter().rev().fold(0u64, |a, x| a << 8 | *x as u64) };
    let ifd = num(&rd(4, 4)?);
    let n = num(&rd(ifd, 2)?) as usize;
    let list = rd(ifd + 2, n * 12)?;
    for (i, t) in list.chunks_exact(12).enumerate() {
        if num(&t[..2]) == 274 && num(&t[4..8]) == 1 { let long = match num(&t[2..4]) { 3 => false, 4 => true, _ => return Ok(false) }; return patch(p, ifd + 2 + i as u64 * 12 + 8, &value(o, be, long)); }
    }
    // No note yet: the list gets a longer copy at the end of the file, and only then the beginning points there. At every moment the file is whole.
    let len = std::fs::metadata(p).map_err(e)?.len();
    let at = len.next_multiple_of(2);
    if n == 0 || n > 4000 || at > u32::MAX as u64 - 60_000 { return Ok(false); }
    let next = rd(ifd + 2 + n as u64 * 12, 4).unwrap_or(vec![0; 4]);
    let w = |v: u64, n: usize| -> Vec<u8> { if be { v.to_be_bytes()[8 - n..].to_vec() } else { v.to_le_bytes()[..n].to_vec() } };
    let k = list.chunks_exact(12).take_while(|t| num(&t[..2]) < 274).count() * 12;
    let new = [vec![0; (at - len) as usize], w(n as u64 + 1, 2), list[..k].to_vec(), w(274, 2), w(3, 2), w(1, 4), w(o as u64, 2), vec![0, 0], list[k..].to_vec(), next].concat();
    drop(f);
    let mut a = OpenOptions::new().append(true).open(p).map_err(e)?;
    a.write_all(&new).and_then(|_| a.sync_data()).map_err(e)?;
    drop(a);
    patch(p, 4, &w(at, 4))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn read(p: &Path) -> (u8, Vec<(&'static str, String)>, Vec<u8>) {
        let o = crate::decode::open(p).unwrap();
        o.prepare(2, &|| {}).unwrap();
        let mut px = vec![0; o.doc.w * o.doc.h * 4];
        o.doc.pic.read(0, 0, o.doc.w, o.doc.h, &mut px, o.doc.w * 4, &mut Default::default()).unwrap();
        (o.orientation, o.fields.clone(), px)
    }
    #[test]
    fn a_change_by_others_wins() {
        let p = std::env::temp_dir().join(format!("cp-others-{}.png", std::process::id()));
        let t = beside(&p);
        std::fs::write(&p, b"first").unwrap();
        let was = seen(&p);
        std::fs::write(&p, b"by another program").unwrap();
        std::fs::write(&t, b"turned").unwrap();
        assert!(swap_turned(&t, &p, was).is_err() && !t.exists() && std::fs::read(&p).unwrap() == b"by another program");
        std::fs::write(&t, b"turned").unwrap();
        assert!(swap_turned(&t, &p, seen(&p)) == Ok(true) && std::fs::read(&p).unwrap() == b"turned");
        std::fs::remove_file(&p).unwrap();
    }
    #[test]
    fn only_the_note_changes() {
        let dir = std::env::temp_dir().join(format!("cp-turn-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let px: Vec<u8> = (0..64 * 48).flat_map(|i| [(i % 64 * 4) as u8, (i / 64 * 5) as u8, 90, 255]).collect();
        let plain = crate::turbo::encode(&px, 64, 48, 256, &crate::turbo::EncOpts { quality: 90, sub: crate::turbo::Sub::S420, optimize: true, restart_rows: 0, icc: None }).unwrap();
        // A camera block without a turn in it, in both byte orders.
        let block = |be: bool| -> Vec<u8> {
            let w = |v: u32, n: usize| -> Vec<u8> { if be { v.to_be_bytes()[4 - n..].to_vec() } else { v.to_le_bytes()[..n].to_vec() } };
            let mut t = if be { b"MM\0*".to_vec() } else { b"II*\0".to_vec() };
            t.extend([w(8, 4), w(2, 2), w(0x10F, 2), w(2, 2), w(6, 4), w(38, 4), w(0x131, 2), w(2, 2), w(6, 4), w(44, 4), w(0, 4)].concat());
            t.extend(b"Canon\0Model\0");
            t
        };
        for (name, seg) in [("none", vec![]), ("little", segment(&block(false))), ("big", segment(&block(true)))] {
            let p = dir.join(format!("{name}.jpg"));
            std::fs::write(&p, [&plain[..2], &seg, &plain[2..]].concat()).unwrap();
            let a = read(&p);
            for o in [6u8, 3, 8, 1] {
                assert!(save(&p, o).unwrap(), "{name} {o}");
                let b = read(&p);
                assert_eq!((b.0, &b.1), (o, &a.1), "{name}");
                assert!(a.2 == b.2, "{name}: pixels changed");
            }
            let left = std::fs::read_dir(&dir).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().ends_with(".part")).count();
            assert_eq!(left, 0);
        }
        // What Windows can leave behind when a swap fails half way.
        let (t, p, old) = (dir.join("t"), dir.join("p"), dir.join("o"));
        let there = || [&t, &p, &old].map(|f| std::fs::read_to_string(f).unwrap_or_default());
        std::fs::write(&t, "new").unwrap(); std::fs::write(&old, "old").unwrap();
        put_right(&t, &p, &old);
        assert_eq!(there(), ["", "old", ""]);
        std::fs::write(&t, "new").unwrap();
        put_right(&t, &p, &old);
        assert_eq!(there(), ["", "old", ""]);
        std::fs::remove_file(&p).unwrap(); std::fs::write(&t, "only").unwrap();
        put_right(&t, &p, &old);
        assert_eq!(there(), ["", "only", ""]);
        std::fs::write(&t, "new").unwrap();
        swap(&t, &p).unwrap();
        assert_eq!(there(), ["", "new", ""]);
        // Held open by another program: nothing is replaced, nothing is lost.
        std::fs::write(&t, "newer").unwrap();
        let hold = { use std::os::windows::fs::OpenOptionsExt; OpenOptions::new().read(true).share_mode(1).open(&p).unwrap() };
        assert!(swap(&t, &p).is_err());
        drop(hold);
        assert_eq!(there(), ["", "new", ""]);
        std::fs::remove_file(&p).unwrap();
        std::fs::write(&t, "new").unwrap();
        assert!(swap_existing(&t, &p).is_err());
        assert_eq!(there(), ["", "", ""]);
        let p = dir.join("x.png");
        std::fs::write(&p, b"\x89PNG\r\n\x1a\n1234").unwrap();
        assert_eq!(save(&p, 6), Ok(false));
        // Read-only files stay as they are.
        let p = dir.join("none.jpg");
        let mut r = std::fs::metadata(&p).unwrap().permissions();
        r.set_readonly(true);
        std::fs::set_permissions(&p, r.clone()).unwrap();
        assert!(save(&p, 6).is_err() && read(&p).0 == 1);
        #[allow(clippy::permissions_set_readonly_false)]
        r.set_readonly(false);
        std::fs::set_permissions(&p, r).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
