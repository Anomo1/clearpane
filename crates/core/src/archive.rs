//! Takes the pictures out of a zip or a comic book (cbz). Only what this app can show, never anything that could be started.
use crate::decode::is_known;
use std::sync::atomic::{AtomicBool, Ordering};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// A small archive can claim to hold a mountain. This is where we stop.
const MOST: u64 = 6 << 30;
const FILES: usize = 20_000;

struct Entry { name: String, how: u16, packed: u64, size: u64, at: u64, crc: u32, locked: bool }
fn u16_(b: &[u8], i: usize) -> Option<u16> { Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?)) }
fn u32_(b: &[u8], i: usize) -> Option<u32> { Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?)) }
fn u64_(b: &[u8], i: usize) -> Option<u64> { Some(u64::from_le_bytes(b.get(i..i + 8)?.try_into().ok()?)) }
fn part(f: &mut File, at: u64, n: usize) -> Option<Vec<u8>> { let mut b = vec![0; n]; f.seek(SeekFrom::Start(at)).ok()?; f.read_exact(&mut b).ok()?; Some(b) }

/// The list at the end of the archive.
fn entries(f: &mut File) -> Option<Vec<Entry>> {
    let len = f.metadata().ok()?.len();
    let n = len.min(66_000) as usize;
    let tail = part(f, len - n as u64, n)?;
    let e = tail.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let (mut size, mut at) = (u32_(&tail, e + 12)? as u64, u32_(&tail, e + 16)? as u64);
    // Large archives keep the real numbers in a second place.
    if at == u32::MAX as u64 || size == u32::MAX as u64 || u16_(&tail, e + 10)? == u16::MAX {
        if let Some(l) = e.checked_sub(20).filter(|l| tail[*l..].starts_with(b"PK\x06\x07")) { let b = part(f, u64_(&tail, l + 8)?, 56)?; if b.starts_with(b"PK\x06\x06") { (size, at) = (u64_(&b, 40)?, u64_(&b, 48)?); } }
    }
    if size > 256 << 20 || at.checked_add(size)? > len { return None; }
    let d = part(f, at, size as usize)?;
    let (mut v, mut i) = (vec![], 0);
    while d.get(i..i + 4) == Some(b"PK\x01\x02") {
        let (nl, xl, cl) = (u16_(&d, i + 28)? as usize, u16_(&d, i + 30)? as usize, u16_(&d, i + 32)? as usize);
        let name = String::from_utf8_lossy(d.get(i + 46..i + 46 + nl)?).into_owned();
        let mut x = Entry { name, how: u16_(&d, i + 10)?, crc: u32_(&d, i + 16)?, packed: u32_(&d, i + 20)? as u64, size: u32_(&d, i + 24)? as u64, at: u32_(&d, i + 42)? as u64, locked: u16_(&d, i + 8)? & 1 != 0 };
        let extra = d.get(i + 46 + nl..i + 46 + nl + xl)?;
        let mut j = 0;
        while let (Some(id), Some(l)) = (u16_(extra, j), u16_(extra, j + 2)) {
            if id == 1 { let mut k = j + 4; for v in [&mut x.size, &mut x.packed, &mut x.at] { if *v == u32::MAX as u64 { *v = u64_(extra, k)?; k += 8; } } }
            j += 4 + l as usize;
        }
        v.push(x);
        i += 46 + nl + xl + cl;
    }
    Some(v)
}

/// A name that stays inside our folder, whatever the archive says, and keeps its folders apart.
fn safe(n: &str) -> Option<PathBuf> {
    let mut p = PathBuf::new();
    for c in n.split(['/', '\\']) {
        if c.is_empty() || c == "." { continue; }
        if c == ".." { return None; }
        let s: String = c.chars().map(|c| if c < ' ' || "<>:\"|?*".contains(c) { '_' } else { c }).take(120).collect();
        let s = s.trim_end_matches(['.', ' ']);
        let stem = s.split('.').next().unwrap_or("").to_uppercase();
        if s.is_empty() { return None; }
        // Names that Windows takes for devices.
        let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")));
        p.push(if device { format!("_{s}") } else { s.to_string() });
    }
    (!p.as_os_str().is_empty()).then_some(p)
}

/// Unpacks everything that can be shown into `dir`. Returns how many files that were. `stop` ends it early.
pub fn unpack(zip: &Path, dir: &Path, stop: &AtomicBool) -> Result<usize, String> {
    let bad = || "This archive is damaged or not a zip.".to_string();
    let mut f = File::open(zip).map_err(|e| e.to_string())?;
    let all = entries(&mut f).ok_or_else(bad)?;
    let v: Vec<(Entry, PathBuf)> = all.into_iter().filter(|e| !e.name.ends_with('/') && !e.name.starts_with("__MACOSX")).filter_map(|e| { let p = safe(&e.name)?; is_known(&p).then_some((e, p)) }).collect();
    if v.is_empty() { return Err("There are no pictures in this archive.".into()); }
    if v.iter().any(|e| e.0.locked) { return Err("This archive has a password. Unpack it first.".into()); }
    if v.len() > FILES || v.iter().try_fold(0u64, |s, e| s.checked_add(e.0.size)).is_none_or(|s| s > MOST) { return Err("This archive is too large to look into. Unpack it first.".into()); }
    let (mut n, mut why) = (0, bad());
    for (e, p) in &v {
        if stop.load(Ordering::Relaxed) { return Err("stopped".into()); }
        let t = dir.join(p);
        let r = (|| -> Result<(), String> {
            let h = part(&mut f, e.at, 30).filter(|h| h.starts_with(b"PK\x03\x04")).ok_or_else(bad)?;
            f.seek(SeekFrom::Start(e.at + 30 + u16_(&h, 26).unwrap_or(0) as u64 + u16_(&h, 28).unwrap_or(0) as u64)).map_err(|e| e.to_string())?;
            let r = BufReader::with_capacity(1 << 18, (&mut f).take(e.packed));
            if let Some(d) = t.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
            let out = std::fs::OpenOptions::new().write(true).create_new(true).open(&t).map_err(|e| e.to_string())?;
            // One byte more than promised is enough to know that something lies.
            let got = match e.how { 0 => copy(r.take(e.size.saturating_add(1)), out, stop), 8 => copy(flate2::bufread::DeflateDecoder::new(r).take(e.size.saturating_add(1)), out, stop), _ => return Err("This archive is packed in a way that Clearpane does not know. Unpack it first.".into()) };
            let (len, crc) = got.map_err(|e| e.to_string())?;
            if len == e.size && crc == e.crc { Ok(()) } else { Err(bad()) }
        })();
        // One damaged picture does not take the others with it.
        match r { Ok(()) => n += 1, Err(x) => { let _ = std::fs::remove_file(&t); why = x; } }
    }
    if n == 0 { Err(why) } else { Ok(n) }
}
fn copy(mut r: impl Read, mut w: impl std::io::Write, stop: &AtomicBool) -> std::io::Result<(u64, u32)> {
    let (mut c, mut b) = (flate2::Crc::new(), vec![0u8; 1 << 18]);
    let mut len = 0;
    loop { let n = r.read(&mut b)?; if n == 0 { return Ok((len, c.sum())); } if stop.load(Ordering::Relaxed) { return Err(std::io::Error::other("stopped")); } c.update(&b[..n]); w.write_all(&b[..n])?; len += n as u64; }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn unpack(z: &Path, d: &Path) -> Result<usize, String> { super::unpack(z, d, &AtomicBool::new(false)) }
    fn zip(files: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let (mut o, mut d) = (vec![], vec![]);
        for (n, b, press) in files {
            let mut c = flate2::Crc::new(); c.update(b);
            let p = if *press { let mut e = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default()); e.write_all(b).unwrap(); e.finish().unwrap() } else { b.to_vec() };
            let how = if *press { 8u16 } else { 0 };
            let at = o.len() as u32;
            o.extend(b"PK\x03\x04"); o.extend([20, 0, 0, 0]); o.extend(how.to_le_bytes()); o.extend([0; 4]); o.extend(c.sum().to_le_bytes()); o.extend((p.len() as u32).to_le_bytes()); o.extend((b.len() as u32).to_le_bytes()); o.extend((n.len() as u16).to_le_bytes()); o.extend([0, 0]); o.extend(n.as_bytes()); o.extend(&p);
            d.extend(b"PK\x01\x02"); d.extend([20, 0, 20, 0, 0, 0]); d.extend(how.to_le_bytes()); d.extend([0; 4]); d.extend(c.sum().to_le_bytes()); d.extend((p.len() as u32).to_le_bytes()); d.extend((b.len() as u32).to_le_bytes()); d.extend((n.len() as u16).to_le_bytes()); d.extend([0; 12]); d.extend(at.to_le_bytes()); d.extend(n.as_bytes());
        }
        let at = o.len() as u32;
        o.extend(&d); o.extend(b"PK\x05\x06"); o.extend([0; 4]); o.extend((files.len() as u16).to_le_bytes()); o.extend((files.len() as u16).to_le_bytes()); o.extend((d.len() as u32).to_le_bytes()); o.extend(at.to_le_bytes()); o.extend([0, 0]);
        o
    }
    #[test]
    fn unpacks_pictures_and_nothing_else() {
        let base = std::env::temp_dir().join(format!("cp-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let f = base.join("a.zip");
        let long = vec![7u8; 700_000];
        std::fs::write(&f, zip(&[("one/p1.jpg", b"abc", false), ("one/p2.png", &long, true), ("run.exe", b"MZ", false), ("../out.jpg", b"no", false), ("C:\\abs.jpg", b"yes", false), ("nul.jpg", b"dev", false)])).unwrap();
        let d = base.join("d");
        assert_eq!(unpack(&f, &d), Ok(4));
        assert_eq!(std::fs::read(d.join("one/p2.png")).unwrap(), long);
        assert_eq!(std::fs::read(d.join("C_/abs.jpg")).unwrap(), b"yes");
        assert!(d.join("_nul.jpg").exists() && !d.join("run.exe").exists() && !base.join("out.jpg").exists());
        // one byte wrong in the first picture
        let mut z = zip(&[("a.jpg", b"abcdef", false), ("b.jpg", b"ok", false)]);
        z[37] ^= 1;
        std::fs::write(&f, &z).unwrap();
        assert_eq!(unpack(&f, &base.join("e")), Ok(1));
        // sizes that add up to nothing when the numbers run over
        let mut big = zip(&[("a.jpg", b"abc", false), ("b.jpg", b"abc", false)]);
        let (at, n) = (big.len() - 22, 51 + 12);
        let mut dir = vec![];
        for i in 0..2 { let mut e = big[at - (2 - i) * 51..at - (1 - i) * 51].to_vec(); e[24..28].fill(0xFF); e[30..32].copy_from_slice(&12u16.to_le_bytes()); e.extend([1, 0, 8, 0]); e.extend((1u64 << 63).to_le_bytes()); dir.extend(e); }
        let mut end = big.split_off(at);
        big.truncate(at - 102);
        end[12..16].copy_from_slice(&(2 * n as u32).to_le_bytes());
        big.extend(dir);
        big.extend(end);
        std::fs::write(&f, &big).unwrap();
        assert!(unpack(&f, &base.join("x")).unwrap_err().contains("too large"));
        assert!(super::unpack(&f, &base.join("x"), &AtomicBool::new(true)).is_err());
        // cut off, empty and rubbish
        for b in [&z[..z.len() / 2], &[][..], &[0x50; 300][..]] { std::fs::write(&f, b).unwrap(); assert!(unpack(&f, &base.join("x")).is_err()); }
        for i in 0..z.len() { let mut y = z.clone(); y[i] ^= 0xFF; std::fs::write(&f, &y).unwrap(); let _ = std::fs::remove_dir_all(base.join("y")); let _ = unpack(&f, &base.join("y")); }
        let _ = std::fs::remove_dir_all(&base);
    }
}
