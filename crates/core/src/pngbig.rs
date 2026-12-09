//! Huge PNG files. They can only be unpacked from the top, so one pass saves the unpacker's state every 128 rows.
//! The same pass makes the overview. Afterwards any part is at most 128 rows away.
use crate::blocks::Blocks;
use crate::pyramid::{shrink, Doc, Picture, Work, KEEP, TILE};
use crate::source::Source;
use miniz_oxide::inflate::core::{decompress, inflate_flags as fl, DecompressorOxide};
use miniz_oxide::inflate::TINFLStatus;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const STEP: usize = 128;
const WIN: usize = 32768;

#[derive(Clone)]
struct State { dec: Box<DecompressorOxide>, win: Box<[u8]>, wpos: usize, seg: usize, at: usize, prev: Vec<u8> }

pub struct PngBig {
    src: Box<dyn Source>,
    pub w: usize, pub h: usize,
    ct: u8, wide: bool,
    /// position and length of every IDAT
    idat: Vec<(u64, u32)>,
    palette: Vec<u8>,
    trns: Vec<u8>,
    saved: Mutex<Vec<Arc<State>>>,
    rows: AtomicUsize,
    blocks: Blocks,
}
pub struct Meta { pub icc: Option<Vec<u8>>, pub orientation: u8, pub bits: u8 }

/// None when the file is small, interlaced or below 8 bits: the normal decoder does those.
pub fn open(src: &dyn Source, min_pixels: usize) -> Result<Option<(PngBig, Meta)>, String> {
    let head = src.read_vec(0, 33).map_err(|e| e.to_string())?;
    if head.len() < 33 || &head[12..16] != b"IHDR" { return Err("PNG header".into()); }
    let n = |b: &[u8]| u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
    let (w, h, bits, ct, lace) = (n(&head[16..]) as usize, n(&head[20..]) as usize, head[24], head[25], head[28]);
    if w == 0 || h == 0 || !crate::decode::sane(w, h) { return Err("PNG size".into()); }
    if w * h < min_pixels || lace != 0 || bits < 8 { return Ok(None); }
    let mut p = PngBig { src: Box::new(crate::source::MemSource(Arc::new(vec![]))), w, h, ct, wide: bits == 16, idat: vec![], palette: vec![], trns: vec![], saved: Mutex::default(), rows: AtomicUsize::new(0), blocks: Blocks::new(420 << 20) };
    if p.channels() == 0 { return Err("PNG colour type".into()); }
    // One band and the saved states must fit in memory.
    let row = w * p.bpp();
    if row * STEP > 512 << 20 || h.div_ceil(STEP) * (row + 65536) > 1 << 30 { return Err("PNG is too wide to read in pieces".into()); }
    let mut m = Meta { icc: None, orientation: 1, bits };
    let mut o = 33u64;
    while o + 12 <= src.len() {
        let c = src.read_vec(o, 8).map_err(|e| e.to_string())?;
        let len = n(&c);
        let small = |max: u32| if len <= max { src.read_vec(o + 8, len as usize).unwrap_or_default() } else { vec![] };
        match &c[4..8] {
            b"IDAT" => p.idat.push((o + 8, len)),
            b"PLTE" => p.palette = small(768),
            b"tRNS" => p.trns = small(256),
            b"eXIf" => m.orientation = crate::exif::parse(&small(1 << 20)).orientation,
            b"iCCP" => { let d = small(8 << 20); if let Some(z) = d.iter().position(|&b| b == 0) { m.icc = d.get(z + 2..).and_then(|z| miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(z, 16 << 20).ok()); } }
            b"IEND" => break,
            _ => {}
        }
        o += 12 + len as u64;
    }
    if p.idat.is_empty() { return Err("PNG has no picture data".into()); }
    if ct == 3 && p.palette.len() < 3 { return Err("PNG palette".into()); }
    Ok(Some((p, m)))
}

/// Feeds compressed bytes and hands out whole filtered rows.
struct Reader<'a> { p: &'a PngBig, s: State, buf: Vec<u8>, buf_at: (usize, usize), out: Vec<u8>, end: bool }
impl Reader<'_> {
    /// Unpacks until `want` bytes are ready.
    fn fill(&mut self, want: usize) -> Result<(), String> {
        while self.out.len() < want && !self.end {
            let Some(&(off, len)) = self.p.idat.get(self.s.seg) else { self.end = true; break };
            if self.s.at >= len as usize { self.s.seg += 1; self.s.at = 0; continue; }
            // keep a window of compressed data around
            let (seg, start) = self.buf_at;
            if seg != self.s.seg || self.s.at < start || self.s.at >= start + self.buf.len() {
                let n = (len as usize - self.s.at).min(1 << 20);
                self.buf = self.p.src.read_vec(off + self.s.at as u64, n).map_err(|e| e.to_string())?;
                self.buf_at = (self.s.seg, self.s.at);
                if self.buf.is_empty() { self.end = true; break; }
            }
            let input = &self.buf[self.s.at - self.buf_at.1..];
            let before = self.s.wpos;
            let (st, used, made) = decompress(&mut self.s.dec, input, &mut self.s.win, before, fl::TINFL_FLAG_PARSE_ZLIB_HEADER | fl::TINFL_FLAG_HAS_MORE_INPUT | fl::TINFL_FLAG_IGNORE_ADLER32);
            self.s.at += used;
            self.out.extend_from_slice(&self.s.win[before..before + made]);
            self.s.wpos = (before + made) & (WIN - 1);
            match st {
                TINFLStatus::Done => self.end = true,
                TINFLStatus::NeedsMoreInput | TINFLStatus::HasMoreOutput => {}
                _ => { self.end = true; return Err("damaged".into()); }
            }
        }
        Ok(())
    }
}

impl PngBig {
    pub fn with_source(mut self, s: Box<dyn Source>) -> Self { self.src = s; self }
    fn channels(&self) -> usize { match self.ct { 0 | 3 => 1, 2 => 3, 4 => 2, 6 => 4, _ => 0 } }
    fn bpp(&self) -> usize { self.channels() * if self.wide { 2 } else { 1 } }
    fn start(&self) -> State { State { dec: Box::default(), win: vec![0; WIN].into(), wpos: 0, seg: 0, at: 0, prev: vec![0; self.w * self.bpp()] } }
    fn reader(&self, s: State) -> Reader<'_> { Reader { p: self, s, buf: vec![], buf_at: (usize::MAX, 0), out: vec![], end: false } }

    /// Unpacks the next `n` rows into file layout. Returns how many were really there.
    fn rows_from(&self, r: &mut Reader, n: usize, out: &mut Vec<u8>) -> Result<usize, String> {
        let len = self.w * self.bpp();
        for i in 0..n {
            if r.out.len() < len + 1 { if let Err(e) = r.fill(len + 1) { if e != "damaged" { return Err(e); } } }
            if r.out.len() < len + 1 { return Ok(i); }
            let f = r.out[0];
            let at = out.len();
            out.extend_from_slice(&r.out[1..len + 1]);
            r.out.drain(..len + 1);
            unfilter(f, &mut out[at..], &r.s.prev, self.bpp());
            r.s.prev.copy_from_slice(&out[at..]);
        }
        Ok(n)
    }
    fn to_rgba(&self, row: &[u8], out: &mut [u8]) {
        let n = self.channels();
        let get = |i: usize| if self.wide { let v = u16::from_be_bytes([row[i * 2], row[i * 2 + 1]]) as u32; ((v * 255 + 32895) >> 16) as u8 } else { row[i] };
        for (x, o) in out.chunks_exact_mut(4).enumerate() {
            match self.ct {
                0 => { let v = get(x); o.copy_from_slice(&[v, v, v, 255]); }
                2 => o.copy_from_slice(&[get(x * n), get(x * n + 1), get(x * n + 2), 255]),
                3 => { let i = row[x] as usize; let c = self.palette.get(i * 3..i * 3 + 3).unwrap_or(&[0; 3]); o[..3].copy_from_slice(c); o[3] = self.trns.get(i).copied().unwrap_or(255); }
                4 => { let v = get(x * n); o.copy_from_slice(&[v, v, v, get(x * n + 1)]); }
                _ => o.copy_from_slice(&[get(x * n), get(x * n + 1), get(x * n + 2), get(x * n + 3)]),
            }
        }
    }
    fn block(&self, i: usize) -> Result<Arc<Vec<u8>>, String> {
        self.blocks.get(i, || {
            // Nothing was saved behind the end of a file that is cut short.
            let Some(s) = self.saved.lock().unwrap().get(i).cloned() else { return Ok(vec![]) };
            let mut r = self.reader(State::clone(&s));
            let mut v = Vec::with_capacity(STEP * self.w * self.bpp());
            // A saved state remembers where the row border was.
            r.out = s.prev[self.w * self.bpp()..].to_vec();
            r.s.prev.truncate(self.w * self.bpp());
            self.rows_from(&mut r, STEP.min(self.h - i * STEP), &mut v)?;
            Ok(v)
        })
    }
}

impl Picture for PngBig {
    fn size(&self) -> (usize, usize) { (self.w, self.h) }
    fn has_alpha(&self) -> bool { self.ct >= 4 || !self.trns.is_empty() }
    fn read(&self, x: usize, y: usize, w: usize, h: usize, out: &mut [u8], stride: usize, _: &mut Work) -> Result<bool, String> {
        let bpp = self.bpp();
        let len = self.w * bpp;
        let mut ok = true;
        for b in y / STEP..=(y + h - 1) / STEP {
            if b * STEP >= self.rows.load(Ordering::Acquire) { return Err("not read yet".into()); }
            let d = self.block(b)?;
            for yy in y.max(b * STEP)..(y + h).min((b + 1) * STEP) {
                let r = (yy - b * STEP) * len;
                if r + len > d.len() { ok = false; continue; }
                self.to_rgba(&d[r + x * bpp..r + (x + w) * bpp], &mut out[(yy - y) * stride..][..w * 4]);
            }
        }
        Ok(ok)
    }
    fn wants_bands(&self) -> Option<usize> { Some(STEP) }
    /// The one pass from top to bottom: saves states and makes the overview on the way.
    fn prepare(&self, doc: &Doc, _: usize, notify: &(dyn Fn() + Sync)) -> Result<(), String> {
        doc.set_ready();
        let mut r = self.reader(self.start());
        let f = 1 << KEEP;
        let l = &doc.levels[KEEP];
        let mut raw = vec![];
        let mut rgba = vec![0u8; self.w * STEP * 4];
        let mut tiles: Vec<Vec<u8>> = vec![];
        let len = self.w * self.bpp();
        let known = doc.complete();
        for (b, y) in (0..self.h).step_by(STEP).enumerate() {
            if doc.cancel.load(Ordering::Relaxed) { return Ok(()); }
            // state = the unpacker, the row above, and bytes already unpacked but not used
            if !(r.end && r.out.len() <= len) {
                let mut s = r.s.clone();
                s.prev.extend_from_slice(&r.out);
                self.saved.lock().unwrap().push(Arc::new(s));
            }
            let n = STEP.min(self.h - y);
            raw.clear();
            let got = self.rows_from(&mut r, n, &mut raw)?;
            if got < n { doc.damaged.store(true, Ordering::Relaxed); raw.resize(n * len, 0); }
            self.rows.store(y + n, Ordering::Release);
            doc.progress.store(((y + n) * 1000 / self.h) as u32, Ordering::Relaxed);
            if known { continue; }
            let (raw_ref, me) = (&raw, self);
            crate::open::each_row(&mut rgba[..n * self.w * 4], self.w * 4, &|i, row| me.to_rgba(&raw_ref[i * len..(i + 1) * len], row));
            if got < n { rgba[got * self.w * 4..n * self.w * 4].fill(0); }
            let ty = y / (TILE * f);
            let th = l.tile_size(0, ty).1;
            if tiles.is_empty() { tiles = (0..l.tx).map(|x| vec![0u8; l.tile_size(x, ty).0 * th * 4]).collect(); }
            let mut small = vec![0u8; l.w * 4 * n.div_ceil(f)];
            shrink(&rgba, self.w, n, self.w * 4, &mut small, l.w * 4, f, doc.alpha);
            for (x, t) in tiles.iter_mut().enumerate() {
                let tw = l.tile_size(x, ty).0;
                for q in 0..n.div_ceil(f) { t[((y - ty * TILE * f) / f + q) * tw * 4..][..tw * 4].copy_from_slice(&small[q * l.w * 4 + x * TILE * 4..][..tw * 4]); }
            }
            let end = (y + n).is_multiple_of(TILE * f) || y + n == self.h;
            // Show the beginning of a band early, then the finished one.
            if end || b % 4 == 3 {
                let parts = if end { std::mem::take(&mut tiles) } else { tiles.clone() };
                let parts = Mutex::new(parts.into_iter().map(Some).collect::<Vec<_>>());
                crate::open::each(8, l.tx, &|x| { let t = parts.lock().unwrap()[x].take(); if let Some(t) = t { doc.claim(x, ty); doc.put(KEEP, x, ty, t, end); } });
                if !end { for li in KEEP + 1..doc.levels.len() { crate::open::each(8, doc.levels[li].tx, &|x| doc.rebuild_rough(li, x, ty >> (li - KEEP))); } }
                notify();
            }
        }
        doc.bump();
        notify();
        Ok(())
    }
}

fn unfilter(f: u8, row: &mut [u8], prev: &[u8], bpp: usize) {
    match f {
        1 => for i in bpp..row.len() { row[i] = row[i].wrapping_add(row[i - bpp]); },
        2 => for (a, b) in row.iter_mut().zip(prev) { *a = a.wrapping_add(*b); },
        3 => for i in 0..row.len() { let l = if i >= bpp { row[i - bpp] as u16 } else { 0 }; row[i] = row[i].wrapping_add(((l + prev[i] as u16) / 2) as u8); },
        4 => for i in 0..row.len() {
            let (a, b, c) = if i >= bpp { (row[i - bpp] as i32, prev[i] as i32, prev[i - bpp] as i32) } else { (0, prev[i] as i32, 0) };
            let (pa, pb, pc) = ((b - c).abs(), (a - c).abs(), (a + b - 2 * c).abs());
            row[i] = row[i].wrapping_add(if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c } as u8);
        },
        _ => {}
    }
}
