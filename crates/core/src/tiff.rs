//! TIFF and BigTIFF read in pieces: strips or tiles, plain, LZW, Deflate, PackBits or JPEG, 1 to 16 bits.
use crate::blocks::Blocks;
use crate::pyramid::{Doc, Picture, Work, TILE};
use crate::source::Source;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

pub struct Info { pub orientation: u8, pub icc: Option<Vec<u8>>, pub bits: u8 }

pub struct Tiff {
    src: Box<dyn Source>,
    be: bool,
    w: usize, h: usize,
    spp: usize, bits: usize,
    comp: u32, photo: u32, pred: u32,
    planar: bool,
    extra: u32,
    /// size of one strip or tile
    bw: usize, bh: usize,
    off: Vec<u64>, cnt: Vec<u64>,
    palette: Vec<u8>,
    tables: Vec<u8>,
    blocks: Blocks,
    /// pieces that end too early
    short: Mutex<HashSet<usize>>,
    /// Very large pieces are unpacked one after the other.
    heavy: Mutex<()>,
}

struct Rd<'a> { s: &'a dyn Source, be: bool, big: bool }
impl Rd<'_> {
    fn get(&self, o: u64, n: usize) -> Result<Vec<u8>, String> { let v = self.s.read_vec(o, n).map_err(|e| e.to_string())?; if v.len() < n { Err("TIFF is cut short".into()) } else { Ok(v) } }
    fn num(&self, b: &[u8]) -> u64 { if self.be { b.iter().fold(0, |a, &x| a << 8 | x as u64) } else { b.iter().rev().fold(0, |a, &x| a << 8 | x as u64) } }
    /// All numbers of one directory entry.
    fn values(&self, e: &[u8], max: usize) -> Result<Vec<u64>, String> {
        let size = match self.num(&e[2..4]) { 1 | 2 | 6 | 7 => 1, 3 | 8 => 2, 4 | 9 | 13 => 4, 16 | 18 | 5 | 10 => 8, _ => return Ok(vec![]) };
        let (n, v) = if self.big { (self.num(&e[4..12]), &e[12..20]) } else { (self.num(&e[4..8]), &e[8..12]) };
        if n as usize > max { return Err("TIFF directory is damaged".into()); }
        let len = n as usize * size;
        let d = if len <= v.len() { v[..len].to_vec() } else { self.get(self.num(v), len)? };
        Ok(d.chunks_exact(size).map(|c| self.num(c)).collect())
    }
}

/// Err(None) = a kind of TIFF this reader does not know; Windows may still read it.
pub fn open(src: Box<dyn Source>) -> Result<(Tiff, Info), (Box<dyn Source>, Option<String>)> {
    match parse(&*src) {
        Ok((mut t, i)) => { t.src = src; Ok((t, i)) }
        Err(e) => Err((src, e)),
    }
}

struct Nothing;
impl Source for Nothing { fn len(&self) -> u64 { 0 } fn read_at(&self, _: u64, _: &mut [u8]) -> std::io::Result<usize> { Ok(0) } }

fn parse(s: &dyn Source) -> Result<(Tiff, Info), Option<String>> {
    let head = s.read_vec(0, 16).map_err(|e| Some(e.to_string()))?;
    if head.len() < 16 { return Err(Some("TIFF is cut short".into())); }
    let mut r = Rd { s, be: &head[..2] == b"MM", big: false };
    r.big = r.num(&head[2..4]) == 43;
    let ifd = if r.big { r.num(&head[8..16]) } else { r.num(&head[4..8]) };
    let n = if r.big { r.num(&r.get(ifd, 8)?) } else { r.num(&r.get(ifd, 2)?) } as usize;
    if n == 0 || n > 4096 { return Err(Some("TIFF directory is damaged".into())); }
    let sz = if r.big { 20 } else { 12 };
    let d = r.get(ifd + if r.big { 8 } else { 2 }, n * sz)?;
    let tag = |t: u64, max: usize| -> Result<Vec<u64>, String> { match d.chunks_exact(sz).find(|e| r.num(&e[..2]) == t) { Some(e) => r.values(e, max), None => Ok(vec![]) } };
    let one = |t: u64, def: u64| -> Result<u64, String> { Ok(tag(t, 1 << 16)?.first().copied().unwrap_or(def)) };
    let (w, h) = (one(256, 0)? as usize, one(257, 0)? as usize);
    if w == 0 || h == 0 || !crate::decode::sane(w, h) { return Err(Some("TIFF has no usable size".into())); }
    let bits = tag(258, 64)?;
    let spp = one(277, 1)? as usize;
    let (comp, photo, pred) = (one(259, 1)? as u32, one(262, 1)? as u32, one(317, 1)? as u32);
    let depth = bits.first().copied().unwrap_or(1) as usize;
    let planar = one(284, 1)? == 2 && spp > 1;
    let float = tag(339, 64)?.first().is_some_and(|&f| f != 1);
    // Anything unusual goes to Windows.
    if bits.iter().any(|&b| b as usize != depth) || !matches!(depth, 1 | 8 | 16) || float || spp == 0 || spp > 8 || pred > 2 { return Err(None); }
    if !matches!(comp, 1 | 5 | 7 | 8 | 32946 | 32773) || (planar && comp == 7) { return Err(None); }
    let colours = match photo { 0 | 1 => 1, 2 => 3, 3 if depth == 8 => 1, 6 if comp == 7 => 3, _ => return Err(None) };
    if spp < colours || (depth == 1 && spp != 1) || (comp == 7 && depth != 8) { return Err(None); }
    let tiled = !tag(322, 1)?.is_empty();
    let (bw, bh) = if tiled { (one(322, 0)? as usize, one(323, 0)? as usize) } else { (w, (one(278, h as u64)? as usize).clamp(1, h)) };
    if bw == 0 || bh == 0 || bw > 4_000_000 || bh > 4_000_000.max(h) { return Err(Some("TIFF tile size is damaged".into())); }
    let blocks = w.div_ceil(bw) * h.div_ceil(bh) * if planar { spp } else { 1 };
    if blocks > 60_000_000 { return Err(Some("TIFF has too many pieces".into())); }
    let off = tag(if tiled { 324 } else { 273 }, blocks + 16)?;
    let mut cnt = tag(if tiled { 325 } else { 279 }, blocks + 16)?;
    let raw = bw * if planar { 1 } else { spp } * depth;
    let full = raw.div_ceil(8) as u64 * bh as u64;
    // JPEG pieces are unpacked to four bytes a pixel.
    let open = if comp == 7 { bw as u64 * bh as u64 * 4 } else { full };
    if cnt.is_empty() && comp == 1 { cnt = vec![full; off.len()]; }
    if off.len() < blocks || cnt.len() < blocks { return Err(Some("TIFF directory is damaged".into())); }
    // Compressed pieces are unpacked as a whole, so their size has a limit. Plain ones are read row by row.
    if comp != 1 && open > 1 << 30 { return Err(Some("This TIFF is stored in one huge piece".into())); }
    let mut palette = vec![];
    if photo == 3 {
        let p = tag(320, 3 << 16)?;
        if p.len() < 768 { return Err(Some("TIFF palette is missing".into())); }
        let k = p.len() / 3;
        // Some old programs wrote 8 bit values here.
        let shift = if p.iter().all(|&v| v < 256) { 0 } else { 8 };
        for i in 0..256 { for c in 0..3 { palette.push((p[c * k + i] >> shift) as u8); } }
    }
    let tables: Vec<u8> = tag(347, 1 << 20)?.into_iter().map(|v| v as u8).collect();
    let icc: Vec<u8> = tag(34675, 8 << 20)?.into_iter().map(|v| v as u8).collect();
    let extra = one(338, 0)? as u32;
    let info = Info { orientation: one(274, 1)?.clamp(1, 8) as u8, icc: (icc.len() > 128).then_some(icc), bits: depth as u8 };
    let t = Tiff { src: Box::new(Nothing), be: r.be, w, h, spp, bits: depth, comp, photo, pred, planar, extra, bw, bh, off, cnt, palette, tables, blocks: Blocks::new(420 << 20), short: Mutex::default(), heavy: Mutex::default() };
    Ok((t, info))
}

impl Tiff {
    /// bytes per row of one block
    fn row(&self) -> usize { (self.bw * if self.planar { 1 } else { self.spp } * self.bits).div_ceil(8) }
    /// One unpacked strip or tile. JPEG blocks come back as RGBA.
    fn block(&self, i: usize) -> Result<Arc<Vec<u8>>, String> {
        self.blocks.get(i, || {
            let across = self.w.div_ceil(self.bw);
            let per = across * self.h.div_ceil(self.bh);
            let y = i % per / across;
            let is_strip = self.bw == self.w;
            let rows = if is_strip { self.bh.min(self.h - y * self.bh) } else { self.bh };
            let (row, len) = (self.row(), self.cnt[i]);
            let want = row * rows;
            if self.off[i] == 0 || len == 0 { return Ok(vec![0; want]); } // sparse files leave pieces out
            if len > (want as u64 * 2 + (1 << 20)) { return Err("TIFF piece has an impossible size".into()); }
            let _one = (want > 128 << 20).then(|| self.heavy.lock().unwrap_or_else(|e| e.into_inner()));
            let d = self.src.read_vec(self.off[i], len as usize).map_err(|e| e.to_string())?;
            if self.comp == 7 { return self.jpeg(&d, rows).map_err(|_| "TIFF piece is damaged".into()); }
            let mut o = match self.comp {
                1 => d,
                5 => lzw(&d, want),
                32773 => packbits(&d, want),
                _ => {
                    let mut o = vec![0u8; want];
                    let n = libdeflater::Decompressor::new().zlib_decompress(&d, &mut o);
                    match n { Ok(n) => o.truncate(n), Err(_) => { use std::io::Read; let mut v = vec![]; let _ = flate2::read::ZlibDecoder::new(&d[..]).take(want as u64).read_to_end(&mut v); o = v; } }
                    o
                }
            };
            let got = o.len();
            o.resize(want, 0);
            if self.pred == 2 { self.unpredict(&mut o, row); }
            if got == 0 { return Err("TIFF piece is damaged".into()); }
            if got < want { self.short.lock().unwrap().insert(i); }
            Ok(o)
        })
    }
    fn unpredict(&self, o: &mut [u8], row: usize) {
        let k = if self.planar { 1 } else { self.spp };
        for r in o.chunks_exact_mut(row) {
            match (self.bits, k) {
                (8, 3) => { let (mut a, mut b, mut c) = (0u8, 0u8, 0u8); for p in r.chunks_exact_mut(3) { a = a.wrapping_add(p[0]); b = b.wrapping_add(p[1]); c = c.wrapping_add(p[2]); p[0] = a; p[1] = b; p[2] = c; } }
                (8, _) => for i in k..r.len() { r[i] = r[i].wrapping_add(r[i - k]); },
                (16, _) => for i in k..r.len() / 2 {
                    let g = |r: &[u8], i: usize| { let b = [r[i * 2], r[i * 2 + 1]]; if self.be { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) } };
                    let v = g(r, i).wrapping_add(g(r, i - k));
                    let b = if self.be { v.to_be_bytes() } else { v.to_le_bytes() };
                    r[i * 2..i * 2 + 2].copy_from_slice(&b);
                },
                _ => {}
            }
        }
    }
    fn jpeg(&self, d: &[u8], rows: usize) -> Result<Vec<u8>, String> {
        if d.len() < 4 { return Err("TIFF piece is damaged".into()); }
        let mut v = vec![0xFF, 0xD8];
        // Without this note a decoder would take plain RGB for YCbCr.
        if self.photo == 2 { v.extend([0xFF, 0xEE, 0, 14]); v.extend(b"Adobe\0\x64\0\0\0\0\0"); }
        if self.tables.len() > 4 { v.extend(&self.tables[2..self.tables.len() - 2]); }
        v.extend(&d[2..]);
        let j = crate::turbo::decode(&v, (self.bw * self.bh) as u64 * 2)?;
        let mut o = vec![255u8; self.bw * rows * 4];
        for y in 0..rows.min(j.h) { let n = self.bw.min(j.w) * 4; o[y * self.bw * 4..][..n].copy_from_slice(&j.rgba[y * j.w * 4..][..n]); }
        Ok(o)
    }
    /// `n` pixels starting at pixel `x` of a row in the file's own layout, to RGBA. `s` is one channel apart in planar files.
    fn convert(&self, rows: &[&[u8]], x: usize, n: usize, out: &mut [u8]) {
        let two = |r: &[u8], i: usize| -> u8 {
            let b = [r[i * 2], r[i * 2 + 1]];
            let v = if self.be { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) } as u32;
            ((v * 255 + 32895) >> 16) as u8
        };
        let r = rows[0];
        if self.comp == 7 { out[..n * 4].copy_from_slice(&r[x * 4..(x + n) * 4]); return; }
        if self.bits == 8 && self.spp == 3 && !self.planar && self.photo == 2 {
            for (o, p) in out[..n * 4].chunks_exact_mut(4).zip(r[x * 3..].chunks_exact(3)) { o[0] = p[0]; o[1] = p[1]; o[2] = p[2]; o[3] = 255; }
            return;
        }
        let get = |px: usize, c: usize| -> u8 {
            let (row, i) = if self.planar { (rows[c.min(rows.len() - 1)], px) } else { (r, px * self.spp + c) };
            match self.bits { 1 => if row[i / 8] >> (7 - i % 8) & 1 == 1 { 255 } else { 0 }, 8 => row[i], _ => two(row, i) }
        };
        let colours = if self.photo == 2 { 3 } else { 1 };
        let alpha = self.spp > colours && self.extra != 0;
        for (k, o) in out[..n * 4].chunks_exact_mut(4).enumerate() {
            let px = x + k;
            let a = get(px, 0);
            match self.photo {
                0 => o[..3].fill(255 - a),
                1 => o[..3].fill(a),
                3 => o[..3].copy_from_slice(&self.palette[a as usize * 3..][..3]),
                _ => { o[0] = a; o[1] = get(px, 1); o[2] = get(px, 2); }
            }
            o[3] = if alpha { get(px, colours) } else { 255 };
            // 1 = colours already multiplied with alpha
            if alpha && self.extra == 1 && o[3] > 0 && o[3] < 255 { for c in 0..3 { o[c] = ((o[c] as u32 * 255 + o[3] as u32 / 2) / o[3] as u32).min(255) as u8; } }
        }
    }
}

impl Picture for Tiff {
    fn size(&self) -> (usize, usize) { (self.w, self.h) }
    fn has_alpha(&self) -> bool { self.extra != 0 && self.spp > if self.photo == 2 { 3 } else { 1 } && self.comp != 7 }
    fn wants_bands(&self) -> Option<usize> { (self.bw == self.w && self.comp != 1).then_some(self.bh.clamp(16, 256).min((64 << 20) / (self.w * 4)).max(4)) }
    fn read(&self, x: usize, y: usize, w: usize, h: usize, out: &mut [u8], stride: usize, work: &mut Work) -> Result<bool, String> {
        let planes = if self.planar { self.spp.min(4) } else { 1 };
        let across = self.w.div_ceil(self.bw);
        let per = across * self.h.div_ceil(self.bh);
        let mut ok = true;
        if self.comp == 1 {
            // Plain data: fetch exactly the bytes that are needed.
            let px_bits = self.bits * if self.planar { 1 } else { self.spp };
            let row = self.row();
            for by in y / self.bh..=(y + h - 1) / self.bh { for bx in x / self.bw..=(x + w - 1) / self.bw {
                let (x0, x1) = (x.max(bx * self.bw), (x + w).min((bx + 1) * self.bw));
                let (y0, y1) = (y.max(by * self.bh), (y + h).min((by + 1) * self.bh));
                let (lx, n) = (x0 - bx * self.bw, x1 - x0);
                let (a, z) = (lx * px_bits / 8, ((lx + n) * px_bits).div_ceil(8));
                let whole = (z - a) * 3 >= row || row < 65536;
                let (ra, rl) = if whole { (0, row) } else { (a, z - a) };
                let base: Vec<u64> = (0..planes).map(|p| { let i = by * across + bx + p * per; if self.cnt[i] == 0 { 0 } else { self.off[i] } }).collect();
                let mut bufs: Vec<Vec<u8>> = vec![vec![]; planes];
                let mut yy = y0;
                while yy < y1 {
                    let m = if whole { ((8 << 20) / row).clamp(1, y1 - yy) } else { 1 };
                    for (p, b) in bufs.iter_mut().enumerate() {
                        let mut v = std::mem::take(if p == 0 { &mut work.b } else { b });
                        v.clear();
                        v.resize(if whole { row * m } else { rl }, 0);
                        // sparse files leave pieces out
                        if base[p] == 0 { *b = v; continue; }
                        let got = self.src.read_at(base[p] + ((yy - by * self.bh) * row + ra) as u64, &mut v).map_err(|e| e.to_string())?;
                        if got < v.len() { ok = false; }
                        *b = v;
                    }
                    for k in 0..m {
                        let rows: Vec<&[u8]> = bufs.iter().map(|b| if whole { &b[k * row..(k + 1) * row] } else { &b[..] }).collect();
                        let o = &mut out[(yy + k - y) * stride + (x0 - x) * 4..];
                        self.convert(&rows, if whole { lx } else { lx - a * 8 / px_bits }, n, o);
                    }
                    yy += m;
                }
                work.b = std::mem::take(&mut bufs[0]);
            } }
            return Ok(ok);
        }
        let row = if self.comp == 7 { self.bw * 4 } else { self.row() };
        for by in y / self.bh..=(y + h - 1) / self.bh { for bx in x / self.bw..=(x + w - 1) / self.bw {
            let mut bl = vec![];
            for p in 0..planes { match self.block(by * across + bx + p * per) { Ok(b) => { if self.short.lock().unwrap().contains(&(by * across + bx + p * per)) { ok = false; } bl.push(b) } Err(e) if e.contains("damaged") || e.contains("impossible") => { ok = false; break } Err(e) => return Err(e) } }
            if bl.len() < planes { continue; }
            let (x0, x1) = (x.max(bx * self.bw), (x + w).min((bx + 1) * self.bw));
            for yy in y.max(by * self.bh)..(y + h).min((by + 1) * self.bh) {
                let rows: Vec<&[u8]> = bl.iter().map(|b| &b[(yy - by * self.bh) * row..][..row]).collect();
                self.convert(&rows, x0 - bx * self.bw, x1 - x0, &mut out[(yy - y) * stride + (x0 - x) * 4..]);
            }
        } }
        Ok(ok)
    }
    /// A rough picture from the first row of every strip, which costs only the beginning of each piece.
    fn prepare(&self, doc: &Doc, threads: usize, notify: &(dyn Fn() + Sync)) -> Result<(), String> {
        doc.set_ready();
        notify();
        if !doc.huge || doc.complete() || self.planar || self.comp == 7 { return Ok(()); }
        let li = doc.levels.iter().position(|l| l.w.max(l.h) <= TILE).unwrap_or(doc.top());
        let (lw, lh) = (doc.levels[li].w, doc.levels[li].h);
        let f = 1usize << li;
        let soft = std::sync::Mutex::new((crate::pyramid::Soft::new(lw, lh), 0usize));
        let last = std::sync::Mutex::new(std::time::Instant::now());
        let show = |s: crate::pyramid::Soft| { doc.put(li, 0, 0, s.image(), false); for l in li + 1..doc.levels.len() { doc.rebuild_rough(l, 0, 0); } notify(); };
        // A few rows over the whole height first, then the gaps. So it comes into focus instead of growing from the top.
        let mut rows = crate::pyramid::Soft::order(lh);
        // Every jump on a cloud drive costs about as much as half a second of reading in one go. Enough to recognise the picture, then the time belongs to the real thing.
        if doc.slow.load(std::sync::atomic::Ordering::Relaxed) { rows.truncate(64); }
        crate::open::each(threads, rows.len(), &|k| {
            let ly = rows[k];
            if doc.cancel.load(std::sync::atomic::Ordering::Relaxed) || doc.complete() { return; }
            let Some(row) = self.first_row((ly * f + f / 2).min(self.h - 1)) else { return };
            let mut line = vec![0u8; lw * 4];
            crate::pyramid::shrink_row(&row, self.w, f, &mut line);
            let n = { let mut s = soft.lock().unwrap(); s.0.add(ly, line); s.1 += 1; s.1 };
            // Only one shows it at a time, so an older version never comes after a newer one.
            if let Ok(mut t) = last.try_lock() { if n >= 6 && t.elapsed().as_millis() > 60 { let s = soft.lock().unwrap().0.share(); show(s); *t = std::time::Instant::now(); } }
        });
        if !doc.cancel.load(std::sync::atomic::Ordering::Relaxed) && !doc.complete() { let s = soft.lock().unwrap().0.share(); show(s); }
        Ok(())
    }
}

impl Tiff {
    /// The first row of the strip that contains row `y` (or row `y` itself in plain files), as RGBA.
    fn first_row(&self, y: usize) -> Option<Vec<u8>> {
        use std::io::Read;
        let mut out = vec![0u8; self.w * 4];
        if self.comp == 1 || self.bw != self.w { self.read(0, y, self.w, 1, &mut out, self.w * 4, &mut Work::default()).ok()?; return Some(out); }
        let i = y / self.bh;
        let row = self.row();
        if self.off[i] == 0 { return Some(out); }
        let mut raw = match self.comp {
            5 | 32773 => {
                let d = self.src.read_vec(self.off[i], (self.cnt[i] as usize).min(row * 2 + 4096)).ok()?;
                if self.comp == 5 { lzw(&d, row) } else { packbits(&d, row) }
            }
            _ => {
                let d = self.src.read_vec(self.off[i], (self.cnt[i] as usize).min(row * 2 + 4096)).ok()?;
                let mut v = vec![];
                let _ = flate2::read::ZlibDecoder::new(&d[..]).take(row as u64).read_to_end(&mut v);
                v
            }
        };
        if raw.len() < row / 2 { return None; }
        raw.resize(row, 0);
        if self.pred == 2 { self.unpredict(&mut raw, row); }
        self.convert(&[&raw], 0, self.w, &mut out);
        Some(out)
    }
}

fn lzw(d: &[u8], want: usize) -> Vec<u8> {
    // Very old files wrote the bits the other way round.
    let old = d.len() > 1 && d[0] == 0 && d[1] & 1 == 1;
    let mut dec = if old { weezl::decode::Decoder::new(weezl::BitOrder::Lsb, 8) } else { weezl::decode::Decoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8) };
    let mut o = vec![0u8; want];
    let (mut i, mut n) = (0, 0);
    while n < want {
        let r = dec.decode_bytes(&d[i..], &mut o[n..]);
        i += r.consumed_in;
        n += r.consumed_out;
        match r.status { Ok(weezl::LzwStatus::Ok) if r.consumed_in + r.consumed_out > 0 => {} _ => break }
    }
    o.truncate(n);
    o
}
fn packbits(d: &[u8], want: usize) -> Vec<u8> {
    let mut o = Vec::with_capacity(want);
    let mut i = 0;
    while i < d.len() && o.len() < want {
        let n = d[i] as i8;
        i += 1;
        if n >= 0 { let e = (i + n as usize + 1).min(d.len()); o.extend_from_slice(&d[i..e]); i = e; }
        else if n != -128 { let Some(&b) = d.get(i) else { break }; o.resize(o.len() + (1 - n as isize) as usize, b); i += 1; }
    }
    o.truncate(want);
    o
}
