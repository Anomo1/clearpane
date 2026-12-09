//! Pictures we have no reader of our own for. ffmpeg.exe beside us decodes them: it gets the bytes through a pipe, never a path, so a hostile file can crash only that process and reach nothing else.
use crate::decode::{mem, Kind, OpenError, Opened};
use crate::pyramid::{from_linear, HUGE};
use crate::{exif, wic};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::Arc;

/// ending, decoder, name for people
const KINDS: &[(&str, &str, &str)] = &[("psd", "psd", "Photoshop"), ("psb", "psd", "Photoshop"), ("jxl", "libjxl", "JPEG XL"), ("exr", "exr", "OpenEXR"), ("hdr", "hdr", "Radiance HDR"), ("rgbe", "hdr", "Radiance HDR"), ("dds", "dds", "DDS"), ("tga", "targa", "Targa"), ("icb", "targa", "Targa"), ("vda", "targa", "Targa"), ("vst", "targa", "Targa"), ("jp2", "jpeg2000", "JPEG 2000"), ("j2k", "jpeg2000", "JPEG 2000"), ("j2c", "jpeg2000", "JPEG 2000"), ("jpc", "jpeg2000", "JPEG 2000"), ("jpf", "jpeg2000", "JPEG 2000"), ("jpx", "jpeg2000", "JPEG 2000"), ("jls", "jpegls", "JPEG-LS"), ("pcx", "pcx", "PCX"), ("pbm", "pnm", "Netpbm"), ("pgm", "pnm", "Netpbm"), ("ppm", "pnm", "Netpbm"), ("pnm", "pnm", "Netpbm"), ("pam", "pam", "Netpbm"), ("pfm", "pfm", "Float map"), ("qoi", "qoi", "QOI"), ("sgi", "sgi", "SGI"), ("rgba", "sgi", "SGI"), ("bw", "sgi", "SGI"), ("ras", "sunrast", "Sun raster"), ("sun", "sunrast", "Sun raster"), ("xbm", "xbm", "XBM"), ("xpm", "xpm", "XPM"), ("xwd", "xwd", "XWD"), ("fits", "fits", "FITS"), ("fit", "fits", "FITS"), ("fts", "fits", "FITS"), ("dpx", "dpx", "DPX"), ("pcd", "photocd", "Photo CD"), ("pct", "qdraw", "PICT"), ("pict", "qdraw", "PICT"), ("wbmp", "wbmp", "WBMP"), ("ptx", "ptx", "PTX"), ("pgx", "pgx", "PGX"), ("iff", "iff", "IFF"), ("lbm", "iff", "IFF"), ("ilbm", "iff", "IFF"), ("ham", "iff", "IFF")];
/// What it is by its first bytes, then by its name.
pub fn known(h: &[u8], ext: &str) -> Option<(&'static str, &'static str)> {
    let at = |s: &[u8]| h.starts_with(s);
    let by = |c: &str| KINDS.iter().find(|k| k.1 == c).map(|k| (k.1, k.2));
    if at(&[0xFF, 0xD8, 0xFF, 0xF7]) { return by("jpegls"); }
    if at(b"8BPS") { return by("psd"); }
    if at(&[0x76, 0x2F, 0x31, 0x01]) { return by("exr"); }
    if at(b"DDS ") { return by("dds"); }
    if at(b"qoif") { return by("qoi"); }
    if at(b"#?RADIANCE") || at(b"#?RGBE") { return by("hdr"); }
    if at(b"\0\0\0\x0cjP  ") || at(&[0xFF, 0x4F, 0xFF, 0x51]) { return by("jpeg2000"); }
    if at(b"SIMPLE  =") { return by("fits"); }
    if at(b"icns") { return Some(("icns", "Apple icon")); }
    // Another kind under this name is recognised by others.
    if at(b"\x89PNG") || at(b"GIF8") || at(b"RIFF") || at(b"II*\0") || at(b"MM\0*") || at(b"BM") && ext != "tga" || h.get(4..8) == Some(b"ftyp") { return None; }
    KINDS.iter().find(|k| k.0 == ext).map(|k| (k.1, k.2))
}

/// None: not one of these.
pub fn open(d: &[u8], ext: &str) -> Option<Result<Opened, OpenError>> {
    let (codec, name) = if ext == "jxl" { ("libjxl", "JPEG XL") } else { known(d, ext)? };
    Some((|| {
        if codec == "icns" { let mut o = icns(d)?; (o.label, o.file_len) = (Some(name), d.len() as u64); return Ok(o); }
        let codec = if codec == "pnm" { match d.get(1) { Some(b'1' | b'4') => "pbm", Some(b'2' | b'5') => "pgm", Some(b'7') => "pam", Some(b'F' | b'f') => "pfm", _ => "ppm" } } else { codec };
        // These count light, not the brightness of a screen.
        let light = matches!(codec, "hdr" | "pfm" | "exr");
        let (w, h, px) = run(d, codec, light)?;
        let mut o = mem(w, h, px, true, Kind::Other, d.len() as u64);
        o.label = Some(name);
        if light { o.bits = 16; }
        Ok(o)
    })())
}

fn program() -> Option<std::path::PathBuf> { let e = std::env::current_exe().ok()?; [e.parent()?, e.parent()?.parent()?].iter().map(|d| d.join("ffmpeg.exe")).find(|p| p.exists()) }
fn run(d: &[u8], codec: &str, light: bool) -> Result<(usize, usize, Vec<u8>), OpenError> {
    let mut c = Command::new(program().ok_or_else(|| OpenError::Io("ffmpeg.exe is missing. Please install Clearpane again.".into()))?);
    c.args(["-hide_banner", "-loglevel", "error", "-protocol_whitelist", "pipe", "-max_alloc", "2000000000"]);
    if matches!(codec, "iff" | "fits") { c.args(["-max_pixels", &(HUGE * 2).to_string(), "-f", codec]); } else { c.args(["-f", "image2pipe", "-frame_size", &d.len().to_string(), "-c:v", codec, "-max_pixels", &(HUGE * 2).to_string()]); }
    c.args(["-i", "pipe:0", "-frames:v", "1"]);
    if light { c.args(["-pix_fmt", "gbrpf32le", "-c:v", "pfm"]); } else { c.args(["-pix_fmt", "rgba", "-c:v", "pam"]); }
    c.args(["-f", "image2pipe", "pipe:1"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(0x0800_0000);
    let mut p = c.spawn().map_err(|e| OpenError::Io(e.to_string()))?;
    let (mut i, o, mut e) = (p.stdin.take().unwrap(), p.stdout.take().unwrap(), p.stderr.take().unwrap());
    let p = std::sync::Mutex::new(p);
    let over = (std::sync::Mutex::new(false), std::sync::Condvar::new());
    let mut out = vec![];
    let mut words = String::new();
    std::thread::scope(|s| {
        s.spawn(move || { let _ = i.write_all(d); });
        s.spawn(|| { let mut v = vec![]; let _ = (&mut e).take(20_000).read_to_end(&mut v); let _ = std::io::copy(&mut e, &mut std::io::sink()); words = String::from_utf8_lossy(&v).into_owned(); });
        // A picture takes a second or two. What works for a minute is stuck.
        s.spawn(|| { let g = over.0.lock().unwrap(); let (g, _) = over.1.wait_timeout_while(g, std::time::Duration::from_secs(60), |o| !*o).unwrap(); if !*g { let _ = p.lock().unwrap().kill(); } });
        let _ = o.take((HUGE * 2 * if light { 12 } else { 4 }) as u64 + 1000).read_to_end(&mut out);
        *over.0.lock().unwrap() = true;
        over.1.notify_all();
        // More than that is no picture: it would wait for us for ever.
        let _ = p.lock().unwrap().kill();
    });
    let _ = p.into_inner().unwrap().wait();
    let bad = || OpenError::Damaged(words.lines().next().map_or("No picture in it.".into(), |l| l.rsplit("] ").next().unwrap_or(l).chars().take(120).collect()));
    if light { float(&out) } else { pam(out) }.ok_or_else(bad)
}
fn size(w: usize, h: usize, each: usize, d: &[u8]) -> Option<usize> { let n = w.checked_mul(h)?; (n > 0 && n <= HUGE * 2 && d.len() >= n * each).then_some(n) }
fn pam(mut d: Vec<u8>) -> Option<(usize, usize, Vec<u8>)> {
    let end = d.windows(7).take(400).position(|w| w == b"ENDHDR\n")? + 7;
    let t = std::str::from_utf8(&d[..end]).ok()?;
    let g = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)?.trim().parse::<usize>().ok());
    let (w, h) = (g("WIDTH ")?, g("HEIGHT ")?);
    let n = size(w, h, 4, &d[end..])?;
    d.drain(..end);
    d.truncate(n * 4);
    Some((w, h, d))
}
/// "PF", size, a negative number, then the rows from the bottom up.
fn float(d: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let mut at = 0;
    let mut word = || { let s = d[at..].iter().take(40).position(|b| b.is_ascii_whitespace())?; let r = std::str::from_utf8(&d[at..at + s]).ok()?; at += s + 1; Some(r) };
    if word()? != "PF" { return None; }
    let (w, h) = (word()?.parse().ok()?, word()?.parse().ok()?);
    word()?;
    let d = &d[at..];
    let n = size(w, h, 12, d)?;
    let mut px = vec![255u8; n * 4];
    crate::open::each_row(&mut px, w * 4, &|y, row| {
        let s = &d[(h - 1 - y) * w * 12..][..w * 12];
        for (o, p) in row.chunks_exact_mut(4).zip(s.chunks_exact(12)) { for c in 0..3 { let v = f32::from_le_bytes(p[c * 4..c * 4 + 4].try_into().unwrap()); o[c] = if v.is_finite() { from_linear(v) } else { 0 }; } }
    });
    Some((w, h, px))
}
/// The largest picture in an Apple icon. Only PNG and JPEG 2000 count, an icon in an icon does not.
fn icns(d: &[u8]) -> Result<Opened, OpenError> {
    let (mut at, mut parts): (usize, Vec<&[u8]>) = (8, vec![]);
    while let Some(n) = d.get(at + 4..at + 8).map(|b| u32::from_be_bytes(b.try_into().unwrap()) as usize) {
        if n < 8 || at + n > d.len() { break; }
        let p = &d[at + 8..at + n];
        if p.starts_with(b"\x89PNG") || known(p, "").is_some_and(|k| k.0 == "jpeg2000") { parts.push(p); }
        at += n;
    }
    // More bytes are more pixels, nearly always. A few are enough to be sure.
    parts.sort_by_key(|p| std::cmp::Reverse(p.len()));
    let o = parts.iter().take(3).filter_map(|p| if p[0] == 0x89 { crate::decode::open_source(Box::new(crate::source::MemSource(Arc::new(p.to_vec()))), Kind::Png, "png").ok() } else { open(p, "")?.ok() }).max_by_key(|o| o.doc.w);
    o.map(|mut o| { o.kind = Kind::Other; o }).ok_or(OpenError::Unsupported("old Apple icon".into(), None))
}

/// Width times height as the first bytes say. None when they do not say it, then nobody should open it just in case.
pub fn area(h: &[u8], ext: &str) -> Option<u64> {
    let b = |at: usize, n: usize| h.get(at..at + n).map(|s| s.iter().fold(0u64, |a, &x| a << 8 | x as u64));
    let l = |at: usize, n: usize| h.get(at..at + n).map(|s| s.iter().rev().fold(0u64, |a, &x| a << 8 | x as u64));
    let find = |w: &[u8]| h.windows(w.len()).position(|x| x == w).map(|p| p + w.len());
    let codec = if ext == "jxl" { "libjxl" } else { known(h, ext)?.0 };
    let (w, y) = match codec {
        "qoi" => (b(4, 4)?, b(8, 4)?),
        "psd" => (b(18, 4)?, b(14, 4)?),
        "dds" => (l(16, 4)?, l(12, 4)?),
        "targa" => (l(12, 2)?, l(14, 2)?),
        "pcx" => ((l(8, 2)? + 1).checked_sub(l(4, 2)?)?, (l(10, 2)? + 1).checked_sub(l(6, 2)?)?),
        "sgi" => (b(6, 2)?, b(8, 2)?),
        "sunrast" => (b(4, 4)?, b(8, 4)?),
        "jpeg2000" => if let Some(p) = find(b"ihdr") { (b(p + 4, 4)?, b(p, 4)?) } else { let p = find(&[0xFF, 0x4F, 0xFF, 0x51])?; (b(p + 4, 4)?, b(p + 8, 4)?) },
        "exr" => { let p = find(b"dataWindow\0box2i\0")? + 4; let g = |i: usize| Some(l(p + i * 4, 4)? as u32 as i32 as i64); (u64::try_from(g(2)? - g(0)? + 1).ok()?, u64::try_from(g(3)? - g(1)? + 1).ok()?) }
        "hdr" => { let t = String::from_utf8_lossy(&h[find(b"\n\n")?..]).lines().next()?.to_string(); let n: Vec<u64> = t.split_whitespace().filter_map(|w| w.parse().ok()).filter(|n| *n > 0).collect(); (*n.first()?, *n.get(1)?) }
        "pnm" if matches!(h.get(1), Some(b'1'..=b'6' | b'F' | b'f')) => { let t = String::from_utf8_lossy(&h[2..h.len().min(4000)]).into_owned(); let n: Vec<u64> = t.lines().filter(|l| !l.starts_with('#')).flat_map(|l| l.split_whitespace()).take(2).filter_map(|w| w.parse().ok()).collect(); (*n.first()?, *n.get(1)?) }
        "libjxl" => {
            let p = if h.starts_with(&[0xFF, 0x0A]) { 2 } else { find(b"jxlc\xFF\x0A").or_else(|| find(b"jxlp").and_then(|p| (h.get(p + 4..p + 6)? == [0xFF, 0x0A]).then_some(p + 6)))? };
            let v = h.get(p..p + 10)?.iter().rev().fold(0u128, |a, &x| a << 8 | x as u128);
            let mut at = 0;
            let mut take = |n: u32| { let r = (v >> at) as u64 & ((1 << n) - 1); at += n; r };
            let small = take(1) == 1;
            let one = |take: &mut dyn FnMut(u32) -> u64| if small { (take(5) + 1) * 8 } else { let n = [9, 13, 18, 30][take(2) as usize]; take(n) + 1 };
            let y = one(&mut take);
            let w = match take(3) { 0 => one(&mut take), 1 => y, 2 => y * 12 / 10, 3 => y * 4 / 3, 4 => y * 3 / 2, 5 => y * 16 / 9, 6 => y * 5 / 4, _ => y * 2 };
            (w, y)
        }
        _ => return None,
    };
    w.checked_mul(y)
}

/// Size of a JPEG that people can look at, and where it ends. None for the sensor data that some cameras pack the same way.
fn jpeg(d: &[u8]) -> Option<(usize, usize, usize)> {
    let mut at = 2;
    let mut found = None;
    // No camera writes that many notes.
    for _ in 0..1000 {
        if *d.get(at)? != 0xFF { return None; }
        let m = *d.get(at + 1)?;
        if m == 0xFF { at += 1; continue; }
        let n = u16::from_be_bytes([*d.get(at + 2)?, *d.get(at + 3)?]) as usize;
        match m {
            0xC0..=0xC2 => { let s = d.get(at + 4..at + 10)?; if s[0] != 8 || s[5] != 3 && s[5] != 1 { return None; } found = Some((u16::from_be_bytes([s[3], s[4]]) as usize, u16::from_be_bytes([s[1], s[2]]) as usize)); }
            0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF | 0xD9 | 0x01 | 0xD0..=0xD8 => return None,
            0xDA => { let (w, h) = found?; let a = at + 2 + n; let e = d.get(a..)?.windows(2).position(|w| w == [0xFF, 0xD9])?; return Some((w, h, a + e + 2)); }
            _ => {}
        }
        at += 2 + n;
    }
    None
}
/// Every camera puts a finished JPEG into its raw files, mostly in full size. That is what its owner saw on the display.
pub fn camera(d: Arc<Vec<u8>>) -> Result<Opened, OpenError> {
    let mut best: Option<(usize, usize, usize)> = None;
    let mut at = 0;
    // Behind the last end there is no whole picture, and nobody packs in thousands.
    let last = d.windows(2).rposition(|w| w == [0xFF, 0xD9]).unwrap_or(0);
    let mut tries = 0;
    while let Some(i) = d.get(at..).and_then(|r| r.windows(3).position(|w| w == [0xFF, 0xD8, 0xFF])) {
        let i = at + i;
        at = i + 3;
        tries += 1;
        if i > last || tries > 20_000 { break; }
        if let Some((w, h, n)) = jpeg(&d[i..]) { if best.is_none_or(|b| w * h > b.0) { best = Some((w * h, i, i + n)); } at = i + n; }
    }
    let own = |b: (usize, usize, usize)| -> Result<Opened, OpenError> {
        let mut o = crate::decode::open_source(Box::new(crate::source::MemSource(Arc::new(d[b.1..b.2].to_vec()))), Kind::Jpeg, "jpg")?;
        let x = exif::parse(&d);
        // The note of the raw file counts: that is where a turn is saved.
        if o.orientation == 1 || x.orientation_at.is_some() { o.orientation = x.orientation.clamp(1, 8); }
        if o.fields.is_empty() { o.fields = x.fields; }
        o.fields.push(("Shown", "The picture the camera made".into()));
        Ok(o)
    };
    let mut o = match best {
        Some(b) if b.0 > 1_500_000 => own(b)?,
        _ => match (wic::decode(&d, Kind::Raw), best) { (Ok(o), _) => o, (Err(_), Some(b)) if b.0 > 10_000 => own(b)?, (Err(e), _) => return Err(match e { OpenError::Unsupported(..) => OpenError::Unsupported("Camera raw".into(), Some("Raw Image Extension")), e => e }) },
    };
    (o.kind, o.file_len) = (Kind::Raw, d.len() as u64);
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_the_picture_of_the_camera() {
        let px = |w: usize, h: usize| (0..w * h).flat_map(|i| [(i % 251) as u8, (i / w % 251) as u8, 90, 255]).collect::<Vec<u8>>();
        let enc = |w, h| crate::turbo::encode(&px(w, h), w, h, w * 4, &crate::turbo::EncOpts { quality: 90, sub: crate::turbo::Sub::S420, optimize: false, restart_rows: 0, icc: None }).unwrap();
        let mut d = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
        d.extend(enc(160, 120)); d.extend([7u8; 999]); d.extend(enc(1800, 1200)); d.extend([0xFF, 0xD8, 0xFF, 0xC3, 0, 4]); d.extend([9u8; 500]);
        assert_eq!(crate::decode::detect(&d, "nef"), Kind::Raw);
        let o = camera(Arc::new(d)).unwrap();
        assert_eq!((o.doc.w, o.doc.h, o.kind, o.orientation), (1800, 1200, Kind::Raw, 6));
        assert!(camera(Arc::new(vec![1; 5000])).is_err());
    }
    #[test]
    fn hostile_files_end_soon() {
        let t = std::time::Instant::now();
        let mut v = vec![];
        for _ in 0..60_000 { let n = v.len() as u32 + 8; let mut o = b"icns".to_vec(); o.extend((n + 8).to_be_bytes()); o.extend(b"ic07"); o.extend(n.to_be_bytes()); v = if v.len() > 20_000 { break } else { o.extend(v); o }; }
        assert!(icns(&v).is_err());
        let mut many = b"icns\0\0\0\0".to_vec();
        for _ in 0..200_000 { many.extend(b"ic07\0\0\0\x0c8BPS"); }
        assert!(icns(&many).is_err());
        let one = [0xFF, 0xD8, 0xFF, 0xC0, 0, 11, 8, 4, 0, 4, 0, 3, 0, 0xFF, 0xDA, 0, 2];
        let raw: Vec<u8> = one.iter().copied().cycle().take(40_000_000).collect();
        assert!(camera(Arc::new(raw.clone())).is_err());
        let mut end = raw; end.extend([0xFF, 0xD9]);
        let _ = camera(Arc::new(end));
        assert!(t.elapsed().as_secs() < 20, "{:?}", t.elapsed());
    }
    /// Needs the samples of tools/test_types.py (make), all 320 x 180: `cargo test --release -- --ignored sizes`
    #[test]
    #[ignore]
    fn sizes() {
        let mut n = 0;
        for f in std::fs::read_dir(std::env::var("CLEARPANE_SAMPLES").unwrap()).unwrap().flatten() {
            let (p, d) = (f.path(), std::fs::read(f.path()).unwrap());
            let e = crate::decode::ext_of(&p);
            if p.file_stem().unwrap() != "i" || crate::decode::detect(&d, &e) != Kind::Other { continue; }
            match area(&d, &e) { Some(a) => { n += 1; assert_eq!(a, 57600, "{e}") } None => println!("no size: {e}") }
        }
        assert!(n > 20, "{n}");
    }
    #[test]
    fn broken_answers() {
        assert!(pam(b"P7\nWIDTH 9999999\nHEIGHT 9999999\nENDHDR\n".to_vec()).is_none() && pam(vec![]).is_none() && float(b"PF\n10 10\n-1\nxx").is_none() && float(b"PF").is_none());
        let mut f = b"PF\n1 2\n-1.0\n".to_vec();
        for v in [1.0f32, 0.0, 0.2158605, 9.0, -1.0, f32::NAN] { f.extend(v.to_le_bytes()); }
        assert_eq!(float(&f), Some((1, 2, vec![255, 0, 0, 255, 255, 0, 128, 255])));
    }
}
