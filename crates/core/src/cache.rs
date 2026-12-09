//! Keeps the overview of huge images on disk, so the second opening is immediate. Never used for full-size pixels.
use crate::pyramid::{Doc, Pixels, KEEP};
use crate::source::Source;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MAGIC: &[u8; 8] = b"CPOVER02";

pub struct Limits { pub max: u64, pub min_free: u64 }
impl Default for Limits { fn default() -> Self { Limits { max: 3 << 30, min_free: 10 << 30 } } }

fn fnv(seed: u64, d: &[u8]) -> u64 { d.iter().fold(seed, |h, &b| (h ^ b as u64).wrapping_mul(0x100000001b3)) }

/// Path, size, time of change and the first and last 64 KB decide whether it is still the same picture.
pub fn key(p: &Path, src: &dyn Source) -> Option<String> {
    let m = std::fs::metadata(p).ok()?;
    let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    let a = src.read_vec(0, 65536).ok()?;
    let b = src.read_vec(src.len().saturating_sub(65536), 65536).ok()?;
    let name = p.to_string_lossy().to_lowercase();
    let h = |s| fnv(fnv(fnv(fnv(fnv(s, name.as_bytes()), &m.len().to_le_bytes()), &t.to_le_bytes()), &a), &b);
    Some(format!("{:016x}{:016x}", h(0xcbf29ce484222325), h(0x84222325cbf29ce4)))
}

pub fn free_space(dir: &Path) -> u64 {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let mut n = 0;
    unsafe { let _ = GetDiskFreeSpaceExW(&windows::core::HSTRING::from(dir), Some(&mut n), None, None); }
    n
}
fn files(dir: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "over" || x == "part")).filter_map(|e| { let m = e.metadata().ok()?; Some((e.path(), m.len(), m.modified().ok()?)) }).collect()
}
pub fn used(dir: &Path) -> u64 { files(dir).iter().map(|f| f.1).sum() }
pub fn clear(dir: &Path) { for f in files(dir) { let _ = std::fs::remove_file(f.0); } }

/// Makes room for `need` bytes by removing the longest unused. False when it cannot or must not fit.
pub fn make_room(dir: &Path, need: u64, l: &Limits) -> bool {
    let mut v = files(dir);
    // left over from a crash
    v.retain(|f| { let old = f.0.extension().is_some_and(|x| x == "part") && f.2.elapsed().is_ok_and(|e| e.as_secs() > 3600); if old { let _ = std::fs::remove_file(&f.0); } !old });
    v.sort_by_key(|f| f.2);
    let mut total: u64 = v.iter().map(|f| f.1).sum();
    // When even an empty cache would not make enough room, keep what is there.
    if need > l.max || free_space(dir) + total < l.min_free + need { return false; }
    let mut i = 0;
    while (total + need > l.max || free_space(dir) < l.min_free + need) && i < v.len() {
        if std::fs::remove_file(&v[i].0).is_ok() { total -= v[i].1; }
        i += 1;
    }
    total + need <= l.max && free_space(dir) >= l.min_free + need
}

/// Writes the finished overview. The document then reads its tiles from the file and frees the memory.
pub fn save(doc: &Doc, dir: &Path, key: &str, limits: &Limits) -> Result<u64, String> {
    if !doc.complete() || doc.gave_up.load(std::sync::atomic::Ordering::Relaxed) || doc.damaged.load(std::sync::atomic::Ordering::Relaxed) { return Err("not complete".into()); }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut list = vec![];
    for (li, l) in doc.levels.iter().enumerate().skip(KEEP) { for y in 0..l.ty { for x in 0..l.tx {
        let Some((px, true)) = doc.kept(li, x, y) else { return Err("not complete".into()) };
        list.push((li, x, y, px));
    } } }
    let index = doc.pic.save_index().unwrap_or_default();
    let size = |p: &Pixels| match p { Pixels::Raw(v) | Pixels::Jpeg(v) | Pixels::Png(v) => v.len() as u64, Pixels::File(f) => f.len as u64 };
    let need = list.iter().map(|t| size(&t.3)).sum::<u64>() + index.len() as u64 + list.len() as u64 * 18 + 64;
    if !make_room(dir, need, limits) { return Err("no room".into()); }
    let (tmp, dst) = (dir.join(format!("{key}.part")), dir.join(format!("{key}.over")));
    let r = (|| -> std::io::Result<()> {
        let mut w = BufWriter::with_capacity(1 << 20, std::fs::File::create(&tmp)?);
        w.write_all(MAGIC)?;
        for v in [doc.w as u64, doc.h as u64, list.len() as u64, index.len() as u64] { w.write_all(&v.to_le_bytes())?; }
        let mut off = 40 + list.len() as u64 * 18;
        for (li, x, y, px) in &list {
            let (kind, len) = match px { Pixels::Raw(_) => (0u8, size(px)), Pixels::Jpeg(_) => (1, size(px)), Pixels::Png(_) => (2, size(px)), Pixels::File(f) => (f.kind, size(px)) };
            w.write_all(&[*li as u8, kind])?;
            w.write_all(&(*x as u16).to_le_bytes())?;
            w.write_all(&(*y as u16).to_le_bytes())?;
            w.write_all(&off.to_le_bytes()[..6])?;
            w.write_all(&(len as u32).to_le_bytes())?;
            w.write_all(&[0; 2])?;
            off += len;
        }
        for (_, _, _, px) in &list { w.write_all(&px.bytes().map_err(std::io::Error::other)?)?; }
        w.write_all(&index)?;
        w.into_inner().map_err(|e| e.into_error())?.sync_all()
    })();
    if let Err(e) = r { let _ = std::fs::remove_file(&tmp); return Err(e.to_string()); }
    std::fs::rename(&tmp, &dst).map_err(|e| { let _ = std::fs::remove_file(&tmp); e.to_string() })?;
    restore(doc, dir, key);
    Ok(need)
}

/// True when the whole overview is there. The index (if any) is handed to the picture as well.
pub fn restore(doc: &Doc, dir: &Path, key: &str) -> bool {
    let p = dir.join(format!("{key}.over"));
    let ok = (|| -> Option<()> {
        let mut f = std::fs::File::open(&p).ok()?;
        let len = f.metadata().ok()?.len();
        let mut h = [0u8; 40];
        f.read_exact(&mut h).ok()?;
        let n = |i: usize| u64::from_le_bytes(h[i..i + 8].try_into().unwrap());
        let count = n(24) as usize;
        if &h[..8] != MAGIC || (n(8), n(16)) != (doc.w as u64, doc.h as u64) || count != doc.kept_total() { return None; }
        let mut t = vec![0u8; count * 18];
        f.read_exact(&mut t).ok()?;
        let src = Arc::new(crate::source::FileSource::open(&p).ok()?);
        let mut list = Vec::with_capacity(count);
        let mut end = 40 + t.len() as u64;
        for e in t.chunks_exact(18) {
            let (li, kind) = (e[0] as usize, e[1]);
            let (x, y) = (u16::from_le_bytes([e[2], e[3]]) as usize, u16::from_le_bytes([e[4], e[5]]) as usize);
            let mut o = [0u8; 8];
            o[..6].copy_from_slice(&e[6..12]);
            let (off, l) = (u64::from_le_bytes(o), u32::from_le_bytes(e[12..16].try_into().unwrap()));
            let lv = doc.levels.get(li)?;
            if li < KEEP || x >= lv.tx || y >= lv.ty || off != end || off + l as u64 > len { return None; }
            end = off + l as u64;
            list.push((li, x, y, crate::pyramid::InFile { src: src.clone(), off, len: l, kind }));
        }
        let il = n(32);
        if end + il != len { return None; }
        if il > 0 { doc.pic.load_index(&src.read_vec(end, il as usize).ok()?); }
        for (li, x, y, f) in list { doc.restore(li, x, y, Pixels::File(f)); }
        Some(())
    })().is_some();
    // Newest use counts when room is needed.
    if ok { if let Ok(f) = std::fs::File::options().write(true).open(&p) { let _ = f.set_modified(std::time::SystemTime::now()); } } else if p.exists() { let _ = std::fs::remove_file(&p); }
    ok
}
