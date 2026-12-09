//! Turns for files that have no simple place for them. Nothing is compressed again with a loss: PNG and BMP get their pixels in a new order, WebP a note, HEIC and AVIF another angle.
use crate::exif;

/// What a number from 1 to 8 becomes after a turn to the right.
pub fn right(o: u8) -> u8 { [1, 6, 7, 8, 5, 2, 3, 4, 1][o.min(8) as usize] }
/// How many turns to the right lead from one to the other.
pub fn quarters(from: u8, to: u8) -> Option<usize> { let mut o = from; for k in 0..4 { if o == to { return Some(k); } o = right(o); } None }

/// The whole file anew. None: this one cannot hold a turn.
pub fn turned(d: &[u8], from: u8, to: u8) -> Option<Vec<u8>> {
    let k = quarters(from, to)?;
    if d.starts_with(b"\x89PNG\r\n\x1a\n") { return png(d, k, to); }
    if d.starts_with(b"BM") { return bmp(d, k); }
    if d.starts_with(b"RIFF") && d.get(8..12)? == b"WEBP" { return webp(d, to); }
    if d.get(4..8)? == b"ftyp" { return heif(d, k); }
    None
}

/// Pixels of `n` bytes, `k` quarter turns to the right.
fn spin(px: &[u8], w: usize, h: usize, n: usize, k: usize) -> Vec<u8> {
    let (ow, oh) = if k % 2 == 1 { (h, w) } else { (w, h) };
    let mut out = vec![0u8; px.len()];
    crate::open::each_row(&mut out[..ow * oh * n], ow * n, &|y, row| for (x, o) in row.chunks_exact_mut(n).enumerate() {
        let (sx, sy) = match k { 1 => (y, h - 1 - x), 2 => (w - 1 - x, h - 1 - y), 3 => (w - 1 - y, x), _ => (x, y) };
        o.copy_from_slice(&px[(sy * w + sx) * n..][..n]);
    });
    out
}

fn chunk(t: &[u8], d: &[u8]) -> Vec<u8> { let mut c = flate2::Crc::new(); c.update(t); c.update(d); [&(d.len() as u32).to_be_bytes()[..], t, d, &c.sum().to_be_bytes()].concat() }
fn chunks(d: &[u8]) -> Option<Vec<(&[u8], &[u8])>> {
    let (mut at, mut v) = (8, vec![]);
    loop {
        let n = u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize;
        let (t, b) = (d.get(at + 4..at + 8)?, d.get(at + 8..(at + 8).checked_add(n)?)?);
        v.push((t, b));
        if t == b"IEND" { return Some(v); }
        at = at + 12 + n;
    }
}
struct Raw { w: usize, h: usize, px: Vec<u8>, line: usize, color: png::ColorType, depth: png::BitDepth }
fn raw(d: &[u8]) -> Option<Raw> {
    let mut lim = png::Limits::default();
    lim.bytes = 2 << 30;
    let mut p = png::Decoder::new_with_limits(std::io::Cursor::new(d), lim);
    p.set_transformations(png::Transformations::IDENTITY);
    let mut r = p.read_info().ok()?;
    let (w, h) = (r.info().width as usize, r.info().height as usize);
    if w * h > 2 * crate::pyramid::HUGE { return None; }
    let mut px = vec![0u8; r.output_buffer_size()?];
    let i = r.next_frame(&mut px).ok()?;
    px.truncate(i.buffer_size());
    Some(Raw { w, h, px, line: i.line_size, color: i.color_type, depth: i.bit_depth })
}
fn png(d: &[u8], k: usize, to: u8) -> Option<Vec<u8>> {
    let all = chunks(d)?;
    if all.iter().any(|c| c.0 == b"acTL") { return None; }
    // A camera's note that says which side is up: then only that changes.
    // Behind the picture nobody looks for it, we neither.
    if let Some((_, x)) = all.iter().take_while(|c| c.0 != b"IDAT").find(|c| c.0 == b"eXIf") {
        let e = exif::parse(x);
        if let (Some((at, be)), true) = (e.orientation_at, e.orientation != 1) {
            let mut y = x.to_vec();
            y.get_mut(at..at + 2)?.copy_from_slice(&if be { [0, to] } else { [to, 0] });
            return Some(all.iter().fold(d[..8].to_vec(), |mut o, c| { o.extend(chunk(c.0, if c.0 == b"eXIf" { &y } else { c.1 })); o }));
        }
    }
    let r = raw(d)?;
    let bits = r.color.samples() * r.depth as usize;
    let (px, w, h) = if bits >= 8 { (spin(&r.px, r.w, r.h, bits / 8, k), 0, 0) } else {
        // Several pixels in one byte: apart, around, together again.
        let m = (1u8 << bits) - 1;
        let one: Vec<u8> = (0..r.h).flat_map(|y| { let l = &r.px[y * r.line..][..r.line]; (0..r.w).map(move |x| l[x * bits / 8] >> (8 - bits - x * bits % 8) & m) }).collect();
        let s = spin(&one, r.w, r.h, 1, k);
        let ow = if k % 2 == 1 { r.h } else { r.w };
        (s.chunks_exact(ow).flat_map(|l| { let mut o = vec![0u8; (ow * bits).div_ceil(8)]; for (x, v) in l.iter().enumerate() { o[x * bits / 8] |= v << (8 - bits - x * bits % 8); } o }).collect(), 0, 0)
    };
    let _: (usize, usize) = (w, h);
    let (ow, oh) = if k % 2 == 1 { (r.h, r.w) } else { (r.w, r.h) };
    let mut new = vec![];
    {
        let mut e = png::Encoder::new(&mut new, ow as u32, oh as u32);
        e.set_color(r.color);
        e.set_depth(r.depth);
        if let (png::ColorType::Indexed, Some(c)) = (r.color, all.iter().find(|c| c.0 == b"PLTE")) { e.set_palette(c.1.to_vec()); }
        let mut w = e.write_header().ok()?;
        w.write_image_data(&px).ok()?;
        w.finish().ok()?;
    }
    let fresh = chunks(&new)?;
    let mut out = d[..8].to_vec();
    let mut written = false;
    for (t, b) in &all {
        if *t == b"IHDR" { out.extend(chunk(t, fresh[0].1)); }
        else if *t == b"IDAT" { if !written { written = true; for c in fresh.iter().filter(|c| c.0 == b"IDAT") { out.extend(chunk(c.0, c.1)); } } }
        else if *t == b"pHYs" && b.len() == 9 && k % 2 == 1 { out.extend(chunk(t, &[&b[4..8], &b[..4], &b[8..]].concat())); }
        else { out.extend(chunk(t, b)); }
    }
    // Every single pixel has to be where it belongs before the original goes.
    (raw(&out)?.px == px).then_some(out)
}

fn bmp(d: &[u8], k: usize) -> Option<Vec<u8>> {
    let u = |a: usize| Some(u32::from_le_bytes(d.get(a..a + 4)?.try_into().ok()?));
    let (at, head, w, h) = (u(10)? as usize, u(14)?, u(18)? as i32, u(22)? as i32);
    let (bits, comp) = (u16::from_le_bytes([*d.get(28)?, *d.get(29)?]) as usize, u(30)?);
    if head < 40 || at < 14 + head as usize || !matches!(comp, 0 | 3 | 6) || !matches!(bits, 8 | 16 | 24 | 32) || w <= 0 || h == 0 || h == i32::MIN { return None; }
    let (n, w, down, h) = (bits / 8, w as usize, h < 0, h.unsigned_abs() as usize);
    if w.checked_mul(h)? > 2 * crate::pyramid::HUGE { return None; }
    let stride = (w * n).next_multiple_of(4);
    let px = d.get(at..at.checked_add(stride * h)?)?;
    let row = |y: usize| { let y = if down { y } else { h - 1 - y }; &px[y * stride..][..w * n] };
    let flat: Vec<u8> = (0..h).flat_map(|y| row(y).iter().copied()).collect();
    let s = spin(&flat, w, h, n, k);
    let (ow, oh) = if k % 2 == 1 { (h, w) } else { (w, h) };
    let os = (ow * n).next_multiple_of(4);
    let mut o = d[..at].to_vec();
    o.resize(at + os * oh, 0);
    for y in 0..oh { let t = if down { y } else { oh - 1 - y }; o[at + t * os..][..ow * n].copy_from_slice(&s[y * ow * n..][..ow * n]); }
    // A colour profile behind the pixels would have to move too.
    if d.len() > at + stride * h + 4 { return None; }
    let mut put = |a: usize, v: u32| o[a..a + 4].copy_from_slice(&v.to_le_bytes());
    put(2, (at + os * oh) as u32);
    put(18, ow as u32);
    put(22, if down { -(oh as i32) as u32 } else { oh as u32 });
    if u(34)? > 0 { put(34, (os * oh) as u32); }
    if k % 2 == 1 { let (a, b) = (u(38)?, u(42)?); put(38, b); put(42, a); }
    Some(o)
}

fn webp(d: &[u8], to: u8) -> Option<Vec<u8>> {
    let (mut at, mut v): (usize, Vec<(Vec<u8>, Vec<u8>)>) = (12, vec![]);
    while at + 8 <= d.len() { let n = u32::from_le_bytes(d[at + 4..at + 8].try_into().ok()?) as usize; v.push((d[at..at + 4].to_vec(), d.get(at + 8..at + 8 + n)?.to_vec())); at += 8 + n + n % 2; }
    if v.first()?.0 != b"VP8X" {
        let mut f: libwebp_sys::WebPBitstreamFeatures = unsafe { std::mem::zeroed() };
        if unsafe { libwebp_sys::WebPGetFeatures(d.as_ptr(), d.len(), &mut f) } != libwebp_sys::VP8StatusCode::VP8_STATUS_OK { return None; }
        let (w, h) = (f.width as u32 - 1, f.height as u32 - 1);
        v.insert(0, (b"VP8X".to_vec(), [&[if f.has_alpha != 0 { 0x10 } else { 0 }, 0, 0, 0][..], &w.to_le_bytes()[..3], &h.to_le_bytes()[..3]].concat()));
    }
    *v[0].1.get_mut(0)? |= 8;
    let note = |o: u8| [&b"II*\0\x08\0\0\0"[..], &[1, 0, 0x12, 1, 3, 0, 1, 0, 0, 0, o, 0, 0, 0, 0, 0, 0, 0]].concat();
    if let Some(c) = v.iter_mut().find(|c| c.0 == b"EXIF") {
        let skip = if c.1.starts_with(b"Exif\0\0") { 6 } else { 0 };
        match exif::parse(&c.1[skip..]).orientation_at {
            Some((a, be)) => c.1.get_mut(skip + a..skip + a + 2)?.copy_from_slice(&if be { [0, to] } else { [to, 0] }),
            None => c.1 = crate::turnfile::with_note(&c.1[skip..], to)?,
        }
    } else { let i = v.iter().position(|c| c.0 == b"XMP ").unwrap_or(v.len()); v.insert(i, (b"EXIF".to_vec(), note(to))); }
    let mut o = b"RIFF\0\0\0\0WEBP".to_vec();
    for (t, b) in &v { o.extend(t); o.extend((b.len() as u32).to_le_bytes()); o.extend(b); if b.len() % 2 == 1 { o.push(0); } }
    let n = (o.len() - 8) as u32;
    o[4..8].copy_from_slice(&n.to_le_bytes());
    Some(o)
}

/// HEIC and AVIF say in quarter turns to the left how the picture has to be shown.
fn heif(d: &[u8], k: usize) -> Option<Vec<u8>> {
    let mut at = 0;
    let (a, e) = loop { let n = u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize; if d.get(at + 4..at + 8)? == b"meta" { break (at, at.checked_add(n)?); } if n < 8 { return None; } at += n; };
    let m = d.get(a..e)?;
    let find = |t: &[u8; 8]| (0..m.len().saturating_sub(8)).filter(|i| &m[*i..*i + 8] == t).collect::<Vec<_>>();
    let v = find(b"\0\0\0\x09irot");
    if v.is_empty() || !find(b"\0\0\0\x09imir").is_empty() { return None; }
    let mut o = d.to_vec();
    for i in v { let b = o.get_mut(a + i + 8)?; *b = (*b & 0xFC) | (((*b & 3) + 4 - k as u8) % 4); }
    Some(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::{detect, open_source, Opened};
    fn look(d: &[u8]) -> (usize, usize, Vec<u8>) {
        let o: Opened = open_source(Box::new(crate::source::MemSource(std::sync::Arc::new(d.to_vec()))), detect(d, ""), "").unwrap();
        let (w, h) = (o.doc.w, o.doc.h);
        let mut v = vec![0u8; w * h * 4];
        o.doc.pic.read(0, 0, w, h, &mut v, w * 4, &mut Default::default()).unwrap();
        let (v, w, h) = crate::orient::apply(&v, w, h, o.orientation);
        (w, h, v)
    }
    #[test]
    fn numbers() { for o in 1..=8 { assert_eq!((0..4).fold(o, |o, _| right(o)), o); assert_eq!(quarters(o, right(right(right(o)))), Some(3)); } assert_eq!(quarters(1, 2), None); }
    #[test]
    fn every_kind_turns_without_loss() {
        use png::{BitDepth::*, ColorType::*};
        let (w, h) = (13usize, 7usize);
        let mut all = vec![];
        for (c, b) in [(Rgb, Eight), (Rgba, Eight), (Rgb, Sixteen), (Grayscale, One), (Grayscale, Four), (Indexed, Two), (Indexed, Eight), (GrayscaleAlpha, Sixteen)] {
            let line = (w * c.samples() * b as usize).div_ceil(8);
            let mut f = vec![];
            { let mut e = png::Encoder::new(&mut f, w as u32, h as u32); e.set_color(c); e.set_depth(b); if c == Indexed { e.set_palette((0..768).map(|i| (i * 7 % 256) as u8).take(if b == Two { 12 } else { 768 }).collect::<Vec<_>>()); } let mut q = e.write_header().unwrap(); q.write_image_data(&(0..line * h).map(|i| (i * 37 % 251) as u8).collect::<Vec<_>>()).unwrap(); q.finish().unwrap(); }
            all.push(f);
        }
        for n in [24usize, 32] { let s = (w * n / 8).next_multiple_of(4); let mut f = vec![0u8; 54 + s * h]; f[..2].copy_from_slice(b"BM"); f[10] = 54; f[14] = 40; f[18] = w as u8; f[22] = h as u8; f[26] = 1; f[28] = n as u8; for (i, b) in f[54..].iter_mut().enumerate() { *b = (i * 31 % 251) as u8; } all.push(f); }
        for f in ["lossy.webp", "ll.webp", "o6.heic", "o3.heic"] { if let Ok(d) = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/formats").join(f)) { all.push(d); } }
        for (i, f) in all.iter().enumerate() {
            let (w, h, px) = look(f);
            for k in 1..4 {
                let from = if f.starts_with(b"RIFF") { open_source(Box::new(crate::source::MemSource(std::sync::Arc::new(f.clone()))), detect(f, ""), "").unwrap().orientation } else { 1 };
                let t = turned(f, from, (0..k).fold(from, |o, _| right(o))).unwrap_or_else(|| panic!("file {i}"));
                let (a, b, got) = look(&t);
                assert_eq!((a, b), if k % 2 == 1 { (h, w) } else { (w, h) }, "file {i}, {k}");
                let want = spin(&px, w, h, 4, k);
                let d = got.iter().zip(&want).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                assert!(d == 0, "file {i}, {k}: {d}");
            }
        }
        // Damaged ones are left alone.
        assert!(turned(&all[0][..60], 1, 6).is_none() && turned(b"BM", 1, 6).is_none() && turned(b"RIFF\0\0\0\0WEBPVP8 ", 1, 6).is_none() && turned(b"\0\0\0\x08ftyp", 1, 6).is_none() && turned(b"GIF89a......", 1, 6).is_none());
    }
}
