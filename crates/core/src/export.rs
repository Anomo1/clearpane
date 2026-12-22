//! Writes the finished picture, in bands, so that a gigapixel image needs no more memory than a photo.
use crate::exif;
use crate::open::each;
use crate::recipe::Recipe;
use crate::render::{render, Frame, Src};
use crate::resize::{self, Filter};
use crate::tone::Tone;
use crate::turbo::{self, EncOpts, Sub};
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Format { Jpg(i32), Png, Tiff, Webp(i32) }
impl Format {
    pub fn by_ext(e: &str, quality: i32) -> Option<Format> { match e { "jpg" | "jpeg" | "jpe" | "jfif" => Some(Format::Jpg(quality)), "png" => Some(Format::Png), "tif" | "tiff" => Some(Format::Tiff), _ => None } }
}
pub struct Job<'a> {
    pub src: &'a Src,
    pub recipe: &'a Recipe,
    pub format: Format,
    /// The camera's notes: date, camera, place. None leaves everything out.
    pub notes: Option<Vec<u8>>,
    /// Leave the file's own colour profile out too: it can name the camera or the screen. The colours are converted.
    pub strip: bool,
    /// Gets the share that is done, says whether to go on.
    pub tell: &'a (dyn Fn(f32) -> bool + Sync),
}
const STOPPED: &str = "stopped";
const BAND: usize = 1024;

/// The whole finished picture in memory, in this size.
fn whole(j: &Job, w: usize, h: usize) -> Result<Vec<u8>, String> {
    let (s, r) = (j.src, j.recipe);
    let (cw, ch) = r.cropped(s.w as f64, s.h as f64);
    let down = (w as f64 / cw as f64).max(h as f64 / ch as f64);
    let mut k = if down > 0.5 { 1.0 } else { 0.5f64.powi((1.0 / down).log2().floor() as i32) };
    // Too much to hold in memory for a finer method: straight to the size.
    if cw as f64 * ch as f64 * k * k > 100e6 { k = w as f64 / cw as f64; }
    let (mw, mh) = if k == w as f64 / cw as f64 { (w, h) } else { (((cw as f64 * k).round() as usize).max(1), ((ch as f64 * k).round() as usize).max(1)) };
    let mut px = Vec::with_capacity(mw * mh * 4);
    let t = Tone::new(r);
    let mut y = 0;
    while y < mh { let n = BAND.min(mh - y); px.extend(band(j, &t, y, n, mw, k)?); y += n; if !(j.tell)(y as f32 / mh as f32 * 0.6) { return Err(STOPPED.into()); } }
    Ok(if (mw, mh) == (w, h) { px } else { resize::resize(&px, mw, mh, w, h, Filter::Lanczos) })
}
fn band(j: &Job, t: &Tone, y: usize, n: usize, w: usize, k: f64) -> Result<Vec<u8>, String> {
    let (s, r) = (j.src, j.recipe);
    Ok(if s.in_memory() || s.o.doc.pic.wants_bands().is_some() && r.turn % 2 == 0 && r.square() { render(s, r, t, &Frame::result(s, r, 0.0, y as f64, w, n, k))? } else {
        // Blocks instead of rows: a turned row would cross the whole original.
        let mut out = vec![0u8; w * n * 4];
        for x in (0..w).step_by(BAND) {
            let bw = BAND.min(w - x);
            let b = render(s, r, t, &Frame::result(s, r, x as f64, y as f64, bw, n, k))?;
            for (i, row) in b.chunks_exact(bw * 4).enumerate() { out[(i * w + x) * 4..][..bw * 4].copy_from_slice(row); }
        }
        out
    })
}

/// Writes into an empty file that only we know. Returns the size in pixels.
pub fn write(j: &Job, f: std::fs::File) -> Result<(usize, usize), String> {
    let (s, r) = (j.src, j.recipe);
    let (mut w, mut h) = r.out_size(s.w as f64, s.h as f64);
    let mut format = j.format;
    if matches!(j.format, Format::Jpg(_)) && w.max(h) > 65500 { return Err("A JPG can be at most 65,500 pixels wide or high. Save it as TIFF or PNG.".into()); }
    if matches!(j.format, Format::Webp(_)) && w.max(h) > 16383 { return Err("A WebP can be at most 16,383 pixels wide or high. Choose a smaller size or another kind.".into()); }
    let t = Tone::new(r);
    let own = s.o.icc.clone();
    let own = own.as_ref().map(|i| i.as_slice());
    // A grey profile does not fit a file with three colours either.
    let neutral = if own.is_some_and(|i| j.strip || crate::color::gray(i)) { Some(crate::color::srgb_icc()) } else { None };
    let icc = neutral.as_deref().or(own);
    // Where the rows come from: all at once when the size changes, otherwise band by band.
    let (cw, ch) = r.cropped(s.w as f64, s.h as f64);
    // A huge result never lies in memory as a whole.
    let scale = if (w, h) == (cw, ch) { Some(1.0) } else if w * h > 100_000_000 { Some(w as f64 / cw as f64) } else { None };
    let mut done = if r.under > 0.0 || scale.is_some() { None } else { Some(whole(j, w, h)?) };
    let thumb = |w: usize, h: usize| -> Result<Option<Vec<u8>>, String> { let (tw, th) = resize::fit(w, h, 160); let mut p = render(s, r, &t, &Frame::result(s, r, 0.0, 0.0, tw, th, tw as f64 / cw as f64))?; if neutral.is_some() { crate::color::convert(&mut p, own, None); } white(&mut p); Ok(turbo::encode(&p, tw, th, tw * 4, &EncOpts { quality: 70, sub: Sub::S420, optimize: true, restart_rows: 0, icc: None }).ok()) };
    let notes = |w: usize, h: usize| -> Result<Option<Vec<u8>>, String> { Ok(match &j.notes { Some(n) => { let t = thumb(w, h)?; Some(exif::rewrite(n, w, h, t.as_deref())).filter(|n| !n.is_empty()) } None => None }) };
    let mut ready: Option<Vec<u8>> = None;
    if r.under > 0.0 {
        let Format::Jpg(best) = j.format else { return Err("Only a JPG can be kept under a size.".into()) };
        // More pixels than this would not be worth their bytes.
        let k = (60e6 / (w as f64 * h as f64)).sqrt().min(1.0);
        (w, h) = (((w as f64 * k) as usize).max(1), ((h as f64 * k) as usize).max(1));
        let mut px = whole(j, w, h)?;
        if neutral.is_some() { crate::color::convert(&mut px, own, None); }
        let max = (r.under * 1e6) as usize;
        let extra = icc.map_or(0, |i| i.len() + 40) + notes(w, h)?.map_or(0, |n| n.len() + 20);
        let mut room = max.saturating_sub(extra + 400);
        let mut q = best;
        // Written to memory first: only the finished file tells its size.
        for _ in 0..8 {
            (q, px, w, h) = fit_under(px, w, h, room, q).ok_or("It does not fit under this size.")?;
            let mut b = vec![];
            jpeg(&mut b, w, h, q, notes(w, h)?.as_deref(), icc, &|y, n| Ok(px[y * w * 4..(y + n) * w * 4].to_vec()))?;
            if b.len() <= max { ready = Some(b); break; }
            room = room * 9 / 10;
        }
        if ready.is_none() { return Err("It does not fit under this size.".into()); }
        format = Format::Jpg(q);
    } else if let (Some(d), true) = (&mut done, neutral.is_some()) { crate::color::convert(d, own, None); }
    let (w, h) = (w, h);
    let from = if done.is_some() { 0.6 } else { 0.0 };
    let rows = |y: usize, n: usize| -> Result<Vec<u8>, String> { if !(j.tell)(from + (1.0 - from) * y as f32 / h as f32) { return Err(STOPPED.into()); } match &done { Some(d) => Ok(d[y * w * 4..(y + n) * w * 4].to_vec()), None => band(j, &t, y, n, w, scale.unwrap_or(1.0)).map(|mut b| { if neutral.is_some() { crate::color::convert(&mut b, own, None); } b }) } };
    let e = |e: std::io::Error| e.to_string();
    let mut f = BufWriter::with_capacity(1 << 20, f);
    match format {
        Format::Jpg(q) => match &ready { Some(b) => f.write_all(b).map_err(e)?, None => jpeg(&mut f, w, h, q, notes(w, h)?.as_deref(), icc, &rows)? },
        Format::Png => {
            let mut i = png::Info::with_size(w as u32, h as u32);
            let clear = s.alpha || r.fill.is_some_and(|c| c[3] < 255);
            i.color_type = if clear { png::ColorType::Rgba } else { png::ColorType::Rgb };
            i.bit_depth = png::BitDepth::Eight;
            i.icc_profile = icc.map(|i| std::borrow::Cow::Owned(i.to_vec()));
            i.exif_metadata = j.notes.as_ref().map(|n| exif::rewrite(n, w, h, None)).filter(|n| !n.is_empty()).map(std::borrow::Cow::Owned);
            let mut en = png::Encoder::with_info(&mut f, i).map_err(|e| e.to_string())?;
            en.set_compression(if w * h > 100_000_000 { png::Compression::Fastest } else { png::Compression::Balanced });
            let mut wr = en.write_header().map_err(|e| e.to_string())?;
            let mut st = wr.stream_writer_with_size(1 << 20).map_err(|e| e.to_string())?;
            for y in (0..h).step_by(BAND) { let b = rows(y, BAND.min(h - y))?; if clear { st.write_all(&b).map_err(e)?; } else { st.write_all(&rgb(&b)).map_err(e)?; } }
            st.finish().map_err(|e| e.to_string())?;
            wr.finish().map_err(|e| e.to_string())?;
        }
        Format::Webp(q) => {
            let mut px = Vec::with_capacity(w * h * 4);
            for y in (0..h).step_by(BAND) { px.extend(rows(y, BAND.min(h - y))?); }
            let clear = s.alpha || r.fill.is_some_and(|c| c[3] < 255);
            if !clear { white(&mut px); }
            f.write_all(&webp(&px, w, h, q, clear, icc, j.notes.as_ref().map(|n| exif::rewrite(n, w, h, None)).filter(|n| !n.is_empty()).as_deref())?).map_err(e)?;
        }
        Format::Tiff => tiff(&mut f, w, h, s.alpha || r.fill.is_some_and(|c| c[3] < 255), icc, j.notes.as_deref(), &rows)?,
    }
    f.flush().map_err(e)?;
    f.into_inner().map_err(|e| e.to_string())?.sync_all().map_err(e)?;
    (j.tell)(1.0);
    Ok((w, h))
}
fn rgb(p: &[u8]) -> Vec<u8> { p.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect() }
pub fn white(px: &mut [u8]) { for p in px.chunks_exact_mut(4) { let a = p[3] as u32; if a < 255 { for c in &mut p[..3] { *c = ((*c as u32 * a + 255 * (255 - a) + 127) / 255) as u8; } p[3] = 255; } } }
type Rows<'a> = &'a dyn Fn(usize, usize) -> Result<Vec<u8>, String>;

/// Many small JPGs, sewn together. Each starts a new row of blocks, and between rows the format has markers for exactly that.
fn jpeg(f: &mut impl Write, w: usize, h: usize, q: i32, notes: Option<&[u8]>, icc: Option<&[u8]>, rows: Rows) -> Result<(), String> {
    let sub = if q >= 90 { Sub::S444 } else { Sub::S420 };
    let mcu = if sub == Sub::S444 { 8 } else { 16 };
    let e = |e: std::io::Error| e.to_string();
    let (mut marks, mut first) = (0usize, true);
    const PART: usize = 128;
    for y in (0..h).step_by(BAND) {
        let n = BAND.min(h - y);
        let mut px = rows(y, n)?;
        white(&mut px);
        let parts = n.div_ceil(PART);
        let out: Vec<Mutex<Result<Vec<u8>, String>>> = (0..parts).map(|_| Mutex::new(Err(String::new()))).collect();
        each(std::thread::available_parallelism().map_or(8, |n| n.get()), parts, &|i| *out[i].lock().unwrap() = turbo::encode(&px[i * PART * w * 4..], w, PART.min(n - i * PART), w * 4, &EncOpts { quality: q, sub, optimize: false, restart_rows: 1, icc: None }));
        for o in out {
            let d = o.into_inner().unwrap()?;
            let (head, data) = split(&d).ok_or("the encoder wrote something unknown")?;
            if first { f.write_all(&header(&d[..head], h, notes, icc)).map_err(e)?; first = false; } else { f.write_all(&[0xFF, 0xD0 + (marks % 8) as u8]).map_err(e)?; marks += 1; }
            // The markers inside count on from the part before.
            let b = &d[head..data];
            let (mut from, mut i) = (0, 0);
            while i + 1 < b.len() { if b[i] == 0xFF && (0xD0..=0xD7).contains(&b[i + 1]) { f.write_all(&b[from..i]).map_err(e)?; f.write_all(&[0xFF, 0xD0 + (marks % 8) as u8]).map_err(e)?; marks += 1; i += 2; from = i; } else { i += 1; } }
            f.write_all(&b[from..]).map_err(e)?;
        }
    }
    debug_assert_eq!(marks + 1, h.div_ceil(mcu));
    f.write_all(&[0xFF, 0xD9]).map_err(e)
}
/// Where the picture data starts and ends.
fn split(d: &[u8]) -> Option<(usize, usize)> {
    let mut p = 2;
    loop { let (m, n) = (d.get(p..p + 2)?, u16::from_be_bytes([*d.get(p + 2)?, *d.get(p + 3)?]) as usize); if m[0] != 0xFF { return None; } p += 2 + n; if m[1] == 0xDA { break; } }
    (d.len() > p + 2 && d.ends_with(&[0xFF, 0xD9])).then_some((p, d.len() - 2))
}
fn header(d: &[u8], h: usize, notes: Option<&[u8]>, icc: Option<&[u8]>) -> Vec<u8> {
    let mut o = vec![0xFF, 0xD8];
    let seg = |m: u8, b: &[&[u8]]| { let n: usize = b.iter().map(|b| b.len()).sum::<usize>() + 2; let mut v = vec![0xFF, m, (n >> 8) as u8, n as u8]; for b in b { v.extend_from_slice(b); } v };
    let mut p = 2;
    let mut extra = Some(());
    while p + 4 <= d.len() {
        let n = 2 + u16::from_be_bytes([d[p + 2], d[p + 3]]) as usize;
        // After the JFIF header come our own segments.
        if d[p + 1] != 0xE0 && extra.take().is_some() {
            if let Some(t) = notes.filter(|t| t.len() + 8 < 65536) { o.extend(seg(0xE1, &[b"Exif\0\0", t])); }
            if let Some(i) = icc { let c: Vec<&[u8]> = i.chunks(65000).collect(); if c.len() < 256 { for (k, b) in c.iter().enumerate() { o.extend(seg(0xE2, &[b"ICC_PROFILE\0", &[k as u8 + 1, c.len() as u8], b])); } } }
        }
        let at = o.len();
        o.extend_from_slice(&d[p..p + n]);
        if matches!(d[p + 1], 0xC0..=0xC2) { o[at + 5] = (h >> 8) as u8; o[at + 6] = h as u8; }
        p += n;
    }
    o
}

/// The picture packed by libwebp, then put into the longer kind of file that also has room for colours and notes.
fn webp(px: &[u8], w: usize, h: usize, q: i32, clear: bool, icc: Option<&[u8]>, notes: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let d = unsafe {
        let mut p = std::ptr::null_mut();
        let n = if clear { libwebp_sys::WebPEncodeRGBA(px.as_ptr(), w as i32, h as i32, w as i32 * 4, q as f32, &mut p) } else { let b = rgb(px); libwebp_sys::WebPEncodeRGB(b.as_ptr(), w as i32, h as i32, w as i32 * 3, q as f32, &mut p) };
        if n == 0 || p.is_null() { return Err("The WebP could not be made.".into()); }
        let v = std::slice::from_raw_parts(p, n).to_vec();
        libwebp_sys::WebPFree(p as _);
        v
    };
    let mut o = b"RIFF\0\0\0\0WEBP".to_vec();
    let mut put = |tag: &[u8], b: &[u8]| { o.extend(tag); o.extend((b.len() as u32).to_le_bytes()); o.extend(b); if b.len() % 2 == 1 { o.push(0); } };
    let (mut at, mut parts) = (12, vec![]);
    while at + 8 <= d.len() { let n = u32::from_le_bytes([d[at + 4], d[at + 5], d[at + 6], d[at + 7]]) as usize; parts.push((&d[at..at + 4], d.get(at + 8..at + 8 + n).ok_or("The WebP could not be made.")?)); at += 8 + n + n % 2; }
    let alpha = parts.iter().any(|p| p.0 == b"ALPH");
    let flags = if icc.is_some() { 0x20 } else { 0 } | if alpha { 0x10 } else { 0 } | if notes.is_some() { 8 } else { 0 };
    put(b"VP8X", &[&[flags, 0, 0, 0][..], &(w as u32 - 1).to_le_bytes()[..3], &(h as u32 - 1).to_le_bytes()[..3]].concat());
    if let Some(i) = icc { put(b"ICCP", i); }
    for (t, b) in parts { if t != b"VP8X" { put(t, b); } }
    if let Some(n) = notes { put(b"EXIF", n); }
    let n = o.len() as u32 - 8;
    o[4..8].copy_from_slice(&n.to_le_bytes());
    Ok(o)
}

/// Plain strips, nothing packed. Files over 4 GB use the larger kind of TIFF.
fn tiff(f: &mut (impl Write + Seek), w: usize, h: usize, alpha: bool, icc: Option<&[u8]>, notes: Option<&[u8]>, rows: Rows) -> Result<(), String> {
    let e = |e: std::io::Error| e.to_string();
    let n = if alpha { 4 } else { 3 };
    let per = (BAND / 4).min(h);
    let big = w as u64 * h as u64 * n as u64 > 3_900_000_000;
    f.write_all(if big { b"II\x2b\0\x08\0\0\0\0\0\0\0\0\0\0\0" } else { b"II\x2a\0\0\0\0\0" }).map_err(e)?;
    let mut at = if big { 16u64 } else { 8 };
    let start = at;
    for y in (0..h).step_by(BAND) { let b = rows(y, BAND.min(h - y))?; if alpha { f.write_all(&b).map_err(e)?; } else { f.write_all(&rgb(&b)).map_err(e)?; } }
    at += (w * h * n) as u64;
    let strips = h.div_ceil(per);
    let row = (w * n) as u64;
    // tag, type, values
    let long = if big { 16u16 } else { 4 };
    let mut tags: Vec<(u16, u16, Vec<u64>)> = vec![(256, 4, vec![w as u64]), (257, 4, vec![h as u64]), (258, 3, vec![8; n]), (259, 3, vec![1]), (262, 3, vec![2]), (273, long, (0..strips).map(|i| start + (i * per) as u64 * row).collect()), (274, 3, vec![1]), (277, 3, vec![n as u64]), (278, 4, vec![per as u64]), (279, long, (0..strips).map(|i| per.min(h - i * per) as u64 * row).collect()), (284, 3, vec![1])];
    if alpha { tags.push((338, 3, vec![2])); }
    if icc.is_some() { tags.push((34675, 7, vec![])); }
    // Date and camera as plain words, the rest in lists of their own.
    if let Some(t) = notes { for (tag, s) in exif::words(t) { tags.push((tag, 2, s.bytes().chain([0]).map(|b| b as u64).collect())); } }
    if at % 2 == 1 { f.write_all(&[0]).map_err(e)?; at += 1; }
    if let Some((b, cam, gps)) = notes.and_then(|t| exif::lists(t, w, h, at, big)) {
        f.write_all(&b).map_err(e)?;
        at += b.len() as u64;
        for (tag, v) in [(0x8769, cam), (0x8825, gps)] { if let Some(v) = v { tags.push((tag, long, vec![v])); } }
    }
    tags.sort_by_key(|t| t.0);
    let size = |t: u16| match t { 3 => 2usize, 4 => 4, 16 => 8, _ => 1 };
    let (word, entry) = if big { (8usize, 20usize) } else { (4, 12) };
    if at % 2 == 1 { f.write_all(&[0]).map_err(e)?; at += 1; }
    let ifd = at;
    let mut data_at = ifd + if big { 8 } else { 2 } + (tags.len() * entry + word) as u64;
    let (mut list, mut data) = (if big { (tags.len() as u64).to_le_bytes().to_vec() } else { (tags.len() as u16).to_le_bytes().to_vec() }, vec![]);
    for (tag, ty, v) in &tags {
        list.extend(tag.to_le_bytes()); list.extend(ty.to_le_bytes());
        let raw = icc.filter(|_| *tag == 34675);
        list.extend(&(raw.map_or(v.len(), |r| r.len()) as u64).to_le_bytes()[..word]);
        let mut b: Vec<u8> = if let Some(r) = raw { r.to_vec() } else { v.iter().flat_map(|x| x.to_le_bytes()[..size(*ty)].to_vec()).collect() };
        if b.len() <= word { b.resize(word, 0); list.extend(b); } else { list.extend(&data_at.to_le_bytes()[..word]); if b.len() % 2 == 1 { b.push(0); } data_at += b.len() as u64; data.extend(b); }
    }
    list.extend(vec![0; word]);
    f.write_all(&list).and_then(|_| f.write_all(&data)).map_err(e)?;
    f.seek(SeekFrom::Start(if big { 8 } else { 4 })).map_err(e)?;
    f.write_all(&ifd.to_le_bytes()[..word]).map_err(e)
}

/// The smallest loss that stays under so many bytes, as JPG: first the quality, then the size. None when nothing fits.
/// Quality, pixels, width and height.
pub fn fit_under(px: Vec<u8>, w: usize, h: usize, max: usize, best: i32) -> Option<(i32, Vec<u8>, usize, usize)> {
    let size = |p: &[u8], w: usize, h: usize, q: i32| turbo::encode(p, w, h, w * 4, &EncOpts { quality: q, sub: if q >= 90 { Sub::S444 } else { Sub::S420 }, optimize: false, restart_rows: 1, icc: None }).map_or(usize::MAX, |d| d.len());
    let (mut cw, mut ch, mut cur) = (w, h, px);
    white(&mut cur);
    for _ in 0..14 {
        if size(&cur, cw, ch, 62) <= max {
            let (mut a, mut b) = (62, best.clamp(62, 95));
            // A large picture is not squeezed again and again when it fits at once.
            if size(&cur, cw, ch, b) <= max { a = b; }
            while a < b { let m = (a + b + 1) / 2; if size(&cur, cw, ch, m) <= max { a = m } else { b = m - 1 } }
            return Some((a, cur, cw, ch));
        }
        let k = (max as f64 / size(&cur, cw, ch, 75) as f64).sqrt().clamp(0.4, 0.9);
        let (nw, nh) = (((cw as f64 * k) as usize).max(1), ((ch as f64 * k) as usize).max(1));
        if nw < 16 || nh < 16 { return None; }
        cur = resize::resize(&cur, cw, ch, nw, nh, Filter::Lanczos);
        (cw, ch) = (nw, nh);
    }
    None
}

/// Reads the written file again from the disk before anyone relies on it.
pub fn check(p: &Path, w: usize, h: usize) -> Result<(), String> {
    let o = crate::decode::open(p).map_err(|e| format!("The new file cannot be read: {e}"))?;
    if (o.doc.w, o.doc.h) != (w, h) { return Err("The new file has the wrong size.".into()); }
    o.prepare(8, &|| {})?;
    let mut row = vec![0u8; w * 4];
    let last = o.doc.pic.read(0, h - 1, w, 1, &mut row, w * 4, &mut Default::default())?;
    if !last || o.doc.damaged.load(std::sync::atomic::Ordering::Relaxed) { return Err("The new file is not complete.".into()); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::{Kind, Opened};
    use crate::pyramid::{Doc, MemPicture};
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
    fn src(w: usize, h: usize, alpha: bool) -> Src {
        let px: Vec<u8> = (0..w * h).flat_map(|i| { let (x, y) = (i % w, i / w); [(128.0 + 90.0 * (x as f64 / 37.0).sin()) as u8, (128.0 + 90.0 * (y as f64 / 23.0).cos()) as u8, ((x + y) / 9 % 200) as u8, if alpha { (x * 255 / w) as u8 } else { 255 }] }).collect();
        let d = Doc::new(Box::new(MemPicture { w, h, px, alpha }));
        d.set_ready();
        let mut o = Opened::new(d, Kind::Png, 0);
        o.icc = Some(Arc::new(crate::color::p3_icc()));
        Src::open(Arc::new(o), 1, &AtomicBool::new(false)).unwrap()
    }
    fn save(s: &Src, r: &Recipe, f: Format, notes: Option<Vec<u8>>, name: &str) -> (std::path::PathBuf, Vec<u8>, usize, usize, Opened) {
        let p = std::env::temp_dir().join(format!("cp-ex-{}-{name}", std::process::id()));
        let (w, h) = write(&Job { src: s, recipe: r, format: f, notes, strip: false, tell: &|_| true }, std::fs::File::create(&p).unwrap()).unwrap();
        check(&p, w, h).unwrap();
        let o = crate::decode::open(&p).unwrap();
        o.prepare(4, &|| {}).unwrap();
        let mut px = vec![0; w * h * 4];
        assert!(o.doc.pic.read(0, 0, w, h, &mut px, w * 4, &mut Default::default()).unwrap());
        (p, px, w, h, o)
    }
    #[test]
    fn every_format_gives_the_picture_back() {
        for (w, h) in [(1203, 2301), (333, 1024), (64, 9)] {
            for alpha in [false, true] {
                let s = src(w, h, alpha);
                let r = Recipe::default();
                let want = render(&s, &r, &Tone::new(&r), &Frame::result(&s, &r, 0.0, 0.0, w, h, 1.0)).unwrap();
                for (f, name) in [(Format::Png, "a.png"), (Format::Tiff, "a.tif"), (Format::Jpg(95), "a.jpg"), (Format::Jpg(80), "b.jpg")] {
                    let (p, px, _, _, o) = save(&s, &r, f, None, &format!("{w}{alpha}{name}"));
                    assert!(o.icc.as_ref().is_some_and(|i| ***i == ***s.o.icc.as_ref().unwrap()), "{name}: profile");
                    if let Format::Jpg(q) = f {
                        let mut b = want.clone(); white(&mut b);
                        let d: f64 = b.iter().zip(&px).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / b.len() as f64;
                        assert!(d < if q > 90 { 1.5 } else { 4.0 }, "{name} {w}: {d}");
                        // Other decoders have to like the seams too.
                        let t = turbo::decode(&std::fs::read(&p).unwrap(), 1 << 30).unwrap();
                        assert!(!t.damaged && t.rgba.iter().zip(&px).all(|(a, b)| a.abs_diff(*b) < 3), "{name}: seams");
                    } else { for (i, (a, b)) in want.chunks(4).zip(px.chunks(4)).enumerate() { assert!(a == b || a[3] == 0 && b[3] == 0, "{name} pixel {i}: {a:?} {b:?}"); } }
                    let _ = std::fs::remove_file(p);
                }
            }
        }
    }
    #[test]
    fn resized_and_under_a_limit() {
        let s = src(1600, 1200, false);
        let r = Recipe { size: Some(crate::recipe::Size::Width(400)), ..Default::default() };
        let (p, px, w, h, _) = save(&s, &r, Format::Png, None, "small.png");
        assert_eq!((w, h), (400, 300));
        let full = { let r = Recipe::default(); render(&s, &r, &Tone::new(&r), &Frame::result(&s, &r, 0.0, 0.0, 1600, 1200, 1.0)).unwrap() };
        let want = resize::resize(&full, 1600, 1200, 400, 300, Filter::Lanczos);
        let d = want.iter().zip(&px).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / want.len() as f64;
        assert!(d < 1.0, "{d}");
        let _ = std::fs::remove_file(p);
        for max in [0.5, 0.2, 0.06, 0.012] { let (p, _, w, h, _) = save(&s, &Recipe { under: max, ..Default::default() }, Format::Jpg(92), None, "under.jpg"); let n = std::fs::metadata(&p).unwrap().len() as f64; assert!(n <= max * 1e6 && (n > max * 4e5 || max > 0.3), "{max}: {n}"); assert!((w as f64 / h as f64 - 4.0 / 3.0).abs() < 0.03, "{w} {h}"); let _ = std::fs::remove_file(p); }
    }
    #[test]
    fn stopping_stops() {
        let s = src(600, 3000, false);
        let p = std::env::temp_dir().join(format!("cp-ex-stop-{}", std::process::id()));
        assert_eq!(write(&Job { src: &s, recipe: &Recipe::default(), format: Format::Png, notes: None, strip: false, tell: &|k| k < 0.3 }, std::fs::File::create(&p).unwrap()), Err(STOPPED.into()));
        let _ = std::fs::remove_file(p);
    }
    /// Notes as a camera writes them, with many words.
    fn camera(words: usize) -> Vec<u8> { let n = words as u32; let mut d = b"II*\0\x08\0\0\0".to_vec(); d.extend([1, 0, 0x0E, 1, 2, 0]); d.extend(n.to_le_bytes()); d.extend(26u32.to_le_bytes()); d.extend([0; 4]); d.extend(vec![b'x'; words - 1]); d.push(0); d }
    #[test]
    fn small_limits_hold_with_notes_too() {
        let s = src(1600, 1200, false);
        for max in [0.02, 0.03, 0.05, 0.3] { for strip in [false, true] {
            let p = std::env::temp_dir().join(format!("cp-ex-lim-{}-{max}{strip}.jpg", std::process::id()));
            let (w, h) = write(&Job { src: &s, recipe: &Recipe { under: max, ..Default::default() }, format: Format::Jpg(92), notes: Some(camera(3000)), strip, tell: &|_| true }, std::fs::File::create(&p).unwrap()).unwrap();
            check(&p, w, h).unwrap();
            let n = std::fs::metadata(&p).unwrap().len() as f64;
            assert!(n <= max * 1e6 && n > max * 3e5, "{max} {n}");
            let _ = std::fs::remove_file(p);
        } }
    }
    #[test]
    fn the_preview_ends_where_the_crop_ends() {
        // Green inside the crop, red around it.
        let (w, h) = (400usize, 300usize);
        let px = (0..w * h).flat_map(|i| if (100..180).contains(&(i % w)) && (100..160).contains(&(i / w)) { [0, 200, 0, 255] } else { [255, 0, 0, 255] }).collect();
        let s = crate::render::tests_src(w, h, px);
        let r = Recipe { crop: Some(crate::recipe::Crop { x: 140.0 - 200.0, y: 130.0 - 150.0, w: 80.0, h: 60.0 }), size: Some(crate::recipe::Size::Width(400)), ..Default::default() };
        let (p, px, ..) = save(&s, &r, Format::Jpg(95), Some(camera(20)), "thumb.jpg");
        assert!(px.chunks(4).all(|p| p[0] < 40));
        let d = std::fs::read(&p).unwrap();
        let n = exif::find(&p).unwrap();
        let (a, l) = exif::parse(&n).thumb.unwrap();
        let t = turbo::decode(&n[a..a + l], 1 << 20).unwrap();
        assert!(t.rgba.chunks(4).all(|p| p[0] < 60), "{}", d.len());
        let _ = std::fs::remove_file(p);
    }
}
