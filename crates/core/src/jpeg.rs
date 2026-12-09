//! Random-access baseline JPEG decoder.
//!
//! libjpeg can only read from the top. This one first walks the compressed data once, on all cores, and notes the
//! decoder state every few blocks (the "index"). After that any region can be decoded on its own.
//! The walk also yields every block average, which is a complete 1/8 size picture for free.
//! The pixel output is bit-exact with libjpeg-turbo's default decode (islow IDCT, fancy upsampling).
use crate::source::Source;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};

pub const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56,
    57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];
const LB: u32 = 12;

#[derive(Debug, Clone, PartialEq)]
pub enum JpegError { NotJpeg, Unsupported(&'static str), Damaged(&'static str), Io(String), Cancelled }
impl std::fmt::Display for JpegError { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "{self:?}") } }
impl From<std::io::Error> for JpegError { fn from(e: std::io::Error) -> Self { JpegError::Io(e.to_string()) } }
type R<T> = Result<T, JpegError>;

#[derive(Clone, Copy, Default, Debug)]
pub struct Comp { pub id: u8, pub h: usize, pub v: usize, pub tq: usize, pub td: usize, pub ta: usize }

pub struct Huff {
    /// symbol << 8 | code length, 0 when the code is longer than LB bits
    look: Vec<u16>,
    /// value << 16 | run << 8 | total bits, 0 when code plus value do not fit in LB bits (or for EOB and ZRL)
    fast: Vec<i32>,
    maxcode: [i32; 18],
    valoff: [i32; 17],
    vals: Vec<u8>,
}

impl Huff {
    fn new(counts: &[u8; 16], vals: &[u8]) -> R<Huff> {
        let mut h = Huff { look: vec![0; 1 << LB], fast: vec![0; 1 << LB], maxcode: [-1; 18], valoff: [0; 17], vals: vals.to_vec() };
        let (mut code, mut k) = (0i32, 0usize);
        for len in 1..=16usize {
            let n = counts[len - 1] as usize;
            h.valoff[len] = k as i32 - code;
            if code as usize + n > 1 << len || k + n > vals.len() { return Err(JpegError::Damaged("huffman table")); }
            for i in 0..n {
                if len as u32 <= LB {
                    let sym = vals[k + i];
                    let first = ((code as usize) + i) << (LB as usize - len);
                    for e in first..first + (1 << (LB as usize - len)) { h.look[e] = (sym as u16) << 8 | len as u16; }
                }
            }
            code += n as i32;
            k += n;
            h.maxcode[len] = if n > 0 { code - 1 } else { -1 };
            code <<= 1;
        }
        h.maxcode[17] = i32::MAX;
        for i in 0..1usize << LB {
            let (sym, len) = ((h.look[i] >> 8) as i32, (h.look[i] & 255) as u32);
            let (run, size) = (sym >> 4, (sym & 15) as u32);
            if len > 0 && size > 0 && len + size <= LB {
                let raw = (i as i32 >> (LB - len - size)) & ((1 << size) - 1);
                let v = if raw < 1 << (size - 1) { raw - (1 << size) + 1 } else { raw };
                h.fast[i] = v << 16 | run << 8 | (len + size) as i32;
            }
        }
        Ok(h)
    }
}

pub struct Header {
    pub w: usize, pub h: usize,
    pub comps: Vec<Comp>,
    pub hmax: usize, pub vmax: usize,
    pub mcu_w: usize, pub mcu_h: usize,
    pub mcus_x: usize, pub mcus_y: usize,
    pub ri: usize,
    q: [[i32; 64]; 4],
    dc: [Option<Huff>; 4],
    ac: [Option<Huff>; 4],
    pub scan_start: u64,
    pub scan_end: u64,
    pub is_ycc: bool,
    pub meta: Meta,
}

#[derive(Default, Clone)]
pub struct Meta {
    pub w: usize, pub h: usize, pub ncomp: usize, pub progressive: bool,
    pub orientation: u8,
    pub icc: Option<Vec<u8>>,
    pub exif: Option<Vec<u8>>,
    /// offset and length of the embedded preview JPEG inside `exif`
    pub thumb: Option<(usize, usize)>,
    pub adobe: Option<u8>,
    pub jfif: bool,
}

fn be16(b: &[u8]) -> usize { (b[0] as usize) << 8 | b[1] as usize }

/// Reads metadata and, for files this decoder can handle, the tables. `Err(Unsupported)` still leaves `meta` filled.
pub fn parse(src: &dyn Source, meta: &mut Meta) -> R<Header> {
    let mut win = src.read_vec(0, 256 * 1024)?;
    let mut base = 0u64;
    if win.len() < 4 || win[0] != 0xFF || win[1] != 0xD8 { return Err(JpegError::NotJpeg); }
    let mut pos = 2u64;
    let mut get = |off: u64, n: usize| -> R<Vec<u8>> {
        if off < base || off + n as u64 > base + win.len() as u64 {
            win = src.read_vec(off, n.max(256 * 1024))?;
            base = off;
        }
        let o = (off - base) as usize;
        if o + n > win.len() { return Err(JpegError::Damaged("header cut short")); }
        Ok(win[o..o + n].to_vec())
    };
    let mut q = [[0i32; 64]; 4];
    let mut dc: [Option<Huff>; 4] = Default::default();
    let mut ac: [Option<Huff>; 4] = Default::default();
    let (mut comps, mut ri, mut unsupported) = (Vec::<Comp>::new(), 0usize, None);
    let mut icc_parts: Vec<(u8, Vec<u8>)> = vec![];
    loop {
        let mut m = get(pos, 2)?;
        if m[0] != 0xFF { pos += 1; continue; }
        while m[1] == 0xFF { pos += 1; m = get(pos, 2)?; }
        let marker = m[1];
        pos += 2;
        if marker == 0 || marker == 1 || (0xD0..=0xD8).contains(&marker) { continue; }
        if marker == 0xD9 { return Err(JpegError::Damaged("no image data")); }
        let len = be16(&get(pos, 2)?);
        if len < 2 { return Err(JpegError::Damaged("segment length")); }
        let s = get(pos + 2, len - 2)?;
        pos += len as u64;
        match marker {
            0xDB => {
                let mut p = 0;
                while p < s.len() {
                    let (prec, t) = ((s[p] >> 4) as usize, (s[p] & 15) as usize);
                    let n = 64 * (prec + 1);
                    if t > 3 || prec > 1 || p + 1 + n > s.len() { return Err(JpegError::Damaged("quantisation table")); }
                    for i in 0..64 {
                        q[t][ZIGZAG[i] as usize] = if prec == 0 { s[p + 1 + i] as i32 } else { be16(&s[p + 1 + 2 * i..]) as i32 };
                    }
                    p += 1 + n;
                }
            }
            0xC4 => {
                let mut p = 0;
                while p + 17 <= s.len() {
                    let (class, t) = (s[p] >> 4, (s[p] & 15) as usize);
                    let counts: [u8; 16] = s[p + 1..p + 17].try_into().unwrap();
                    let n: usize = counts.iter().map(|&c| c as usize).sum();
                    if class > 1 || t > 3 || n > 256 || p + 17 + n > s.len() { return Err(JpegError::Damaged("huffman table")); }
                    let h = Huff::new(&counts, &s[p + 17..p + 17 + n])?;
                    if class == 0 { dc[t] = Some(h) } else { ac[t] = Some(h) }
                    p += 17 + n;
                }
            }
            0xDD if s.len() >= 2 => ri = be16(&s),
            0xE0 if s.starts_with(b"JFIF\0") => meta.jfif = true,
            0xE1 if s.starts_with(b"Exif\0\0") && meta.exif.is_none() => {
                let e = s[6..].to_vec();
                let x = crate::exif::parse(&e);
                meta.orientation = x.orientation;
                meta.thumb = x.thumb;
                meta.exif = Some(e);
            }
            0xE2 if s.len() > 14 && s.starts_with(b"ICC_PROFILE\0") => icc_parts.push((s[12], s[14..].to_vec())),
            0xEE if s.len() >= 12 && s.starts_with(b"Adobe") => meta.adobe = Some(s[11]),
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                if s.len() < 6 || !comps.is_empty() { return Err(JpegError::Damaged("frame header")); }
                let n = s[5] as usize;
                if s.len() < 6 + 3 * n || n == 0 || n > 4 { return Err(JpegError::Damaged("frame header")); }
                meta.h = be16(&s[1..]);
                meta.w = be16(&s[3..]);
                meta.ncomp = n;
                meta.progressive = marker == 0xC2;
                if marker > 0xC1 { unsupported = Some("not a baseline file"); }
                if s[0] != 8 { unsupported = Some("more than 8 bits"); }
                if n == 2 || n == 4 { unsupported = Some("colour channels"); }
                if meta.w == 0 || meta.h == 0 { unsupported = Some("size missing in header"); }
                for i in 0..n {
                    let c = &s[6 + 3 * i..];
                    comps.push(Comp { id: c[0], h: (c[1] >> 4) as usize, v: (c[1] & 15) as usize, tq: c[2] as usize & 3, td: 0, ta: 0 });
                }
                if comps.iter().any(|c| c.h == 0 || c.v == 0 || c.h > 4 || c.v > 4) { return Err(JpegError::Damaged("sampling")); }
            }
            0xDA => {
                if !icc_parts.is_empty() {
                    icc_parts.sort_by_key(|p| p.0);
                    meta.icc = Some(icc_parts.drain(..).flat_map(|p| p.1).collect());
                }
                if comps.is_empty() || s.is_empty() || s.len() < 1 + 2 * s[0] as usize { return Err(JpegError::Damaged("scan header")); }
                if let Some(u) = unsupported { return Err(JpegError::Unsupported(u)); }
                if s[0] as usize != comps.len() { return Err(JpegError::Unsupported("separate scans")); }
                for i in 0..comps.len() {
                    let (id, t) = (s[1 + 2 * i], s[2 + 2 * i]);
                    if comps[i].id != id { return Err(JpegError::Unsupported("component order")); }
                    comps[i].td = (t >> 4) as usize;
                    comps[i].ta = (t & 15) as usize;
                }
                break;
            }
            _ => {}
        }
    }
    if comps.len() == 1 { comps[0].h = 1; comps[0].v = 1; }
    let hmax = comps.iter().map(|c| c.h).max().unwrap();
    let vmax = comps.iter().map(|c| c.v).max().unwrap();
    if comps.len() == 3 {
        let c = &comps;
        let ok = c[0].h == hmax && c[0].v == vmax && c[1].h == 1 && c[2].h == 1 && c[1].v == 1 && c[2].v == 1 && hmax <= 2 && vmax <= 2;
        if !ok { return Err(JpegError::Unsupported("unusual sampling")); }
    }
    for c in &comps {
        if c.td > 3 || c.ta > 3 || dc[c.td].is_none() || ac[c.ta].is_none() { return Err(JpegError::Unsupported("missing huffman table")); }
    }
    // Same rule as libjpeg: JFIF means YCbCr, Adobe says which, otherwise component ids 'R','G','B' mean RGB.
    let is_ycc = match (meta.jfif, meta.adobe) {
        (true, _) => true,
        (_, Some(t)) => t != 0,
        _ => !(comps.len() == 3 && comps[0].id == b'R' && comps[1].id == b'G' && comps[2].id == b'B'),
    };
    let (w, h) = (meta.w, meta.h);
    let (mcu_w, mcu_h) = (8 * hmax, 8 * vmax);
    Ok(Header {
        w, h, comps, hmax, vmax, mcu_w, mcu_h, mcus_x: w.div_ceil(mcu_w), mcus_y: h.div_ceil(mcu_h), ri, q, dc, ac,
        scan_start: pos, scan_end: src.len(), is_ycc, meta: meta.clone(),
    })
}

// ---------------------------------------------------------------- bit reader

struct Bits<'a> { d: &'a [u8], pos: usize, acc: u64, n: u32, hit_marker: bool, starved: u32 }

#[inline(always)]
fn has_ff(w: u64) -> bool { let x = !w; x.wrapping_sub(0x0101010101010101) & !x & 0x8080808080808080 != 0 }

impl<'a> Bits<'a> {
    fn new(d: &'a [u8], pos: usize, skip: u32) -> Self {
        let mut b = Bits { d, pos, acc: 0, n: 0, hit_marker: false, starved: 0 };
        if skip > 0 { b.refill(); b.drop(skip); }
        b
    }
    /// At least 48 valid bits afterwards. Past the end or a marker, zero bits are delivered like libjpeg does.
    #[inline(always)]
    fn refill(&mut self) {
        if self.n >= 48 { return; }
        if self.pos + 8 <= self.d.len() {
            let w = u64::from_be_bytes(self.d[self.pos..self.pos + 8].try_into().unwrap());
            if !has_ff(w) {
                self.acc |= w >> self.n;
                self.pos += ((63 - self.n) >> 3) as usize;
                self.n |= 56;
                // Keep only whole valid bits so that OR-ing the next word is safe.
                self.acc &= !(u64::MAX >> self.n);
                return;
            }
        }
        self.refill_slow();
    }
    #[cold]
    #[inline(never)]
    fn refill_slow(&mut self) {
        while self.n <= 56 {
            let mut b = 0u8;
            if !self.hit_marker {
                match self.d.get(self.pos) {
                    Some(&0xFF) => match self.d.get(self.pos + 1) {
                        Some(0) => { b = 0xFF; self.pos += 2; }
                        _ => self.hit_marker = true,
                    },
                    Some(&x) => { b = x; self.pos += 1; }
                    None => self.hit_marker = true,
                }
            }
            if self.hit_marker { self.starved += 8; }
            self.acc |= (b as u64) << (56 - self.n);
            self.n += 8;
        }
    }
    #[inline(always)]
    fn drop(&mut self, k: u32) { self.acc <<= k; self.n -= k; }
    #[inline(always)]
    fn peek(&self, k: u32) -> usize { (self.acc >> (64 - k)) as usize }
    /// True once the decoder has consumed bits that were not in the data.
    fn overrun(&self) -> bool { self.starved > self.n }
    /// Raw byte position and number of bits already used in that byte, for the next unread bit.
    fn at(&self) -> (usize, u32) {
        let real = self.n.saturating_sub(self.starved);
        let mut p = self.pos;
        for _ in 0..real.div_ceil(8) {
            p -= if p >= 2 && self.d[p - 1] == 0 && self.d[p - 2] == 0xFF { 2 } else { 1 };
        }
        (p, (8 - real % 8) % 8)
    }
    /// Moves behind the next RST marker. False when there is none close by.
    fn restart(&mut self) -> bool {
        let (mut p, s) = self.at();
        if s > 0 { p += if self.d.get(p) == Some(&0xFF) { 2 } else { 1 }; }
        while p + 1 < self.d.len() {
            if self.d[p] == 0xFF {
                let m = self.d[p + 1];
                if (0xD0..=0xD7).contains(&m) { *self = Bits::new(self.d, p + 2, 0); return true; }
                if m != 0 && m != 0xFF { break; }
            }
            p += 1;
        }
        self.hit_marker = true;
        false
    }
    #[inline(always)]
    fn symbol(&mut self, h: &Huff) -> Option<u8> {
        let e = h.look[self.peek(LB)];
        if e != 0 { self.drop((e & 255) as u32); return Some((e >> 8) as u8); }
        self.symbol_slow(h)
    }
    #[cold]
    fn symbol_slow(&mut self, h: &Huff) -> Option<u8> {
        for len in LB + 1..=16 {
            let code = self.peek(len) as i32;
            if code <= h.maxcode[len as usize] {
                self.drop(len);
                return h.vals.get((code + h.valoff[len as usize]) as usize).copied();
            }
        }
        None
    }
    #[inline(always)]
    fn receive_extend(&mut self, s: u32) -> i32 {
        if s == 0 { return 0; }
        let v = self.peek(s) as i32;
        self.drop(s);
        if v < 1 << (s - 1) { v - (1 << s) + 1 } else { v }
    }
    #[inline(always)]
    fn dc_diff(&mut self, h: &Huff) -> Option<i32> {
        self.refill();
        let s = self.symbol(h)? as u32;
        if s > 15 { return None; }
        Some(self.receive_extend(s))
    }
    #[inline(always)]
    fn skip_ac(&mut self, h: &Huff) -> Option<()> {
        let mut k = 1u32;
        while k < 64 {
            self.refill();
            let f = h.fast[self.peek(LB)];
            if f != 0 {
                k += ((f >> 8) & 255) as u32 + 1;
                self.drop((f & 255) as u32);
                continue;
            }
            let sym = self.symbol(h)? as u32;
            let (r, s) = (sym >> 4, sym & 15);
            if s == 0 {
                if r != 15 { return Some(()); }
                k += 16;
            } else {
                k += r + 1;
                self.drop(s);
            }
        }
        if k > 64 { None } else { Some(()) }
    }
    /// Reads AC coefficients, dequantised, into natural order. Returns the highest zigzag index used.
    #[inline(always)]
    fn read_ac(&mut self, h: &Huff, q: &[i32; 64], out: &mut [i32; 64]) -> Option<usize> {
        let (mut k, mut last) = (1usize, 0usize);
        while k < 64 {
            self.refill();
            let f = h.fast[self.peek(LB)];
            let v;
            if f != 0 {
                k += ((f >> 8) & 255) as usize;
                self.drop((f & 255) as u32);
                v = f >> 16;
            } else {
                let sym = self.symbol(h)? as usize;
                let (r, s) = (sym >> 4, (sym & 15) as u32);
                if s == 0 {
                    if r != 15 { return Some(last); }
                    k += 16;
                    continue;
                }
                k += r;
                v = self.receive_extend(s);
            }
            if k > 63 { return None; }
            let z = ZIGZAG[k] as usize;
            out[z] = v * q[z];
            last = k;
            k += 1;
        }
        Some(last)
    }
}

// ---------------------------------------------------------------- index

#[derive(Clone, Copy, Debug)]
pub struct Check { byte: u64, bit: u8, dc: [i16; 3] }

struct Seg { first: usize, count: usize, stride: usize, lead: usize, ck: Vec<Check>, dc_add: [i16; 3] }

pub struct Index { segs: Vec<Seg>, pub total: usize, pub damaged: bool, end: u64 }

impl Index {
    /// Last saved state at or before MCU `m`, with its MCU number.
    fn find(&self, m: usize) -> Option<(usize, Check)> {
        let mut i = self.segs.partition_point(|s| s.first + s.lead <= m);
        while i > 0 {
            i -= 1;
            let s = &self.segs[i];
            if s.ck.is_empty() { continue; }
            let j = ((m - s.first - s.lead) / s.stride).min(s.ck.len() - 1);
            let mut c = s.ck[j];
            for k in 0..3 { c.dc[k] = c.dc[k].wrapping_add(s.dc_add[k]); }
            return Some((s.first + s.lead + j * s.stride, c));
        }
        None
    }
    /// A byte position that is certainly behind MCU `m`.
    fn byte_after(&self, m: usize) -> u64 {
        let i = self.segs.partition_point(|s| s.first + s.count <= m);
        for s in &self.segs[i.min(self.segs.len())..] {
            if s.ck.is_empty() { continue; }
            let j = if m < s.first + s.lead { 0 } else { (m - s.first - s.lead) / s.stride + 1 };
            if j < s.ck.len() { return s.ck[j].byte + 16; }
        }
        self.end
    }
    /// For the overview cache. 16 bytes per saved state.
    pub fn save(&self) -> Vec<u8> {
        let mut o = vec![];
        for v in [self.total as u64, self.end, self.segs.len() as u64] { o.extend(v.to_le_bytes()); }
        for s in &self.segs {
            for v in [s.first, s.count, s.stride, s.lead, s.ck.len()] { o.extend((v as u64).to_le_bytes()); }
            for d in s.dc_add { o.extend(d.to_le_bytes()); }
            for c in &s.ck { o.extend((c.byte << 3 | c.bit as u64).to_le_bytes()); for d in c.dc { o.extend(d.to_le_bytes()); } }
        }
        o
    }
    pub fn load(hd: &Header, d: &[u8]) -> Option<Index> {
        let mut p = 0;
        let mut n = || { let v = d.get(p..p + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap())); p += 8; v };
        let (total, end, segs) = (n()? as usize, n()?, n()? as usize);
        if total != hd.mcus_x * hd.mcus_y || end > hd.scan_end || segs > d.len() { return None; }
        let mut i = Index { segs: vec![], total, damaged: false, end };
        let i16s = |p: usize| -> Option<[i16; 3]> { let b = d.get(p..p + 6)?; Some([0, 2, 4].map(|k| i16::from_le_bytes([b[k], b[k + 1]]))) };
        for _ in 0..segs {
            let g = |k: usize| d.get(p + k * 8..p + k * 8 + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()) as usize);
            let (first, count, stride, lead, cks) = (g(0)?, g(1)?, g(2)?, g(3)?, g(4)?);
            let dc_add = i16s(p + 40)?;
            p += 46;
            if stride == 0 || cks == 0 || cks > d.len() / 14 || first > total || lead > total { return None; }
            let mut ck = Vec::with_capacity(cks);
            for _ in 0..cks {
                let v = u64::from_le_bytes(d.get(p..p + 8)?.try_into().unwrap());
                if v >> 3 < hd.scan_start || v >> 3 > hd.scan_end { return None; }
                ck.push(Check { byte: v >> 3, bit: (v & 7) as u8, dc: i16s(p + 8)? });
                p += 14;
            }
            i.segs.push(Seg { first, count, stride, lead, ck, dc_add });
        }
        Some(i)
    }
    pub fn bytes(&self) -> usize { self.segs.iter().map(|s| s.ck.len() * std::mem::size_of::<Check>()).sum() }
}

/// One average per 8x8 block for every channel: a 1/8 size picture.
pub struct DcPlanes { pub w: [usize; 3], pub h: [usize; 3], pub p: Vec<Vec<i16>> }

struct Walk {
    /// decoder state at every `stride`-th MCU, starting with MCU 0
    ck: Vec<Check>,
    /// bit position of the first MCUs, to meet the previous chunk
    starts: Vec<(u64, u8)>,
    dcs: Vec<i16>,
    mcus: usize,
    end: (u64, u8, [i16; 3]),
    /// whether the walk stopped because the image data is over
    finished: bool,
    /// last MCU that could not be read
    last_error: Option<usize>,
}

const SYNC_KEEP: usize = 60_000;

/// Walks MCUs from a bit position. Stops at the first MCU that begins at or after `stop`, at `max_mcus`, or at `meet`.
#[allow(clippy::too_many_arguments)]
fn walk(hd: &Header, d: &[u8], base: u64, at: (u64, u8, [i16; 3]), mcu0: Option<usize>, stop: u64, max_mcus: usize, stride: usize, keep_starts: bool, meet: Option<&[(u64, u8)]>) -> (Walk, Option<usize>) {
    let mut b = Bits::new(d, (at.0 - base) as usize, at.1 as u32);
    let mut dc = at.2;
    let nb: Vec<(usize, usize)> = hd.comps.iter().enumerate().flat_map(|(i, c)| std::iter::repeat_n((i, 0), c.h * c.v)).collect();
    let est = ((stop.saturating_sub(at.0)) as usize / 4).min(max_mcus).min(1 << 22);
    let mut w = Walk { ck: Vec::with_capacity(est / stride + 1), starts: vec![], dcs: Vec::with_capacity(est * nb.len()), mcus: 0, end: at, finished: false, last_error: None };
    let mut meet_i = 0usize;
    let mut met = None;
    loop {
        if hd.ri > 0 && w.mcus > 0 && (mcu0.unwrap_or(0) + w.mcus).is_multiple_of(hd.ri) && w.mcus < max_mcus {
            if !b.restart() { w.finished = true; break; }
            dc = [0; 3];
        }
        let past = b.pos as u64 + base >= stop;
        let want_pos = past || w.mcus.is_multiple_of(stride) || (keep_starts && w.starts.len() < SYNC_KEEP) || meet.is_some();
        if want_pos {
            let (p, s) = b.at();
            let p = p as u64 + base;
            if w.mcus.is_multiple_of(stride) { w.ck.push(Check { byte: p, bit: s as u8, dc }); }
            if keep_starts && w.starts.len() < SYNC_KEEP { w.starts.push((p, s as u8)); }
            w.end = (p, s as u8, dc);
            if let Some(m) = meet {
                while meet_i < m.len() && m[meet_i] < (p, s as u8) { meet_i += 1; }
                if meet_i < m.len() && m[meet_i] == (p, s as u8) { met = Some(meet_i); break; }
            }
            if p >= stop || meet.is_some_and(|m| meet_i >= m.len()) { break; }
        }
        if w.mcus >= max_mcus { break; }
        if b.overrun() {
            let into = if hd.ri > 0 { (mcu0.unwrap_or(0) + w.mcus) % hd.ri } else { 0 };
            if hd.ri == 0 || into == 0 { w.finished = true; break; }
            // Bytes are missing in this interval. Leave the rest of it empty and go on behind the next marker.
            w.last_error = Some(w.mcus);
            let (p, s) = b.at();
            for _ in into..hd.ri {
                if w.mcus >= max_mcus { break; }
                w.mcus += 1;
                if w.mcus.is_multiple_of(stride) { w.ck.push(Check { byte: p as u64 + base, bit: s as u8, dc: [0; 3] }); }
            }
            w.dcs.resize(w.mcus * nb.len(), 0);
            // the state for the next MCU is written after the marker
            if w.mcus.is_multiple_of(stride) { w.ck.pop(); }
            continue;
        }
        let mut ok = true;
        for &(c, _) in &nb {
            let comp = &hd.comps[c];
            match b.dc_diff(hd.dc[comp.td].as_ref().unwrap()) {
                Some(v) => {
                    dc[c] = dc[c].wrapping_add(v as i16);
                    w.dcs.push(dc[c]);
                    if b.skip_ac(hd.ac[comp.ta].as_ref().unwrap()).is_none() { ok = false; break; }
                }
                None => { ok = false; break; }
            }
        }
        if !ok {
            // Wrong guess or damaged data: go on one bit further, keep the MCU count honest by padding.
            w.last_error = Some(w.mcus);
            dc = [0; 3];
            // Nothing of this MCU counts: the next one starts from zero, and the stored averages must say the same.
            w.dcs.truncate(w.mcus * nb.len());
            w.dcs.resize((w.mcus + 1) * nb.len(), 0);
            b.refill();
            b.drop(1);
        }
        w.mcus += 1;
    }
    let (p, s) = b.at();
    if met.is_none() { w.end = (p as u64 + base, s as u8, dc); }
    (w, met)
}

/// Finds the next restart marker in `d` and returns the row of block averages behind it (RGBA, one pixel per block).
pub fn one_row(hd: &Header, d: &[u8]) -> Option<(Vec<u8>, usize)> {
    let p = (0..d.len().saturating_sub(1)).find(|&p| d[p] == 0xFF && (0xD0..=0xD7).contains(&d[p + 1]))? + 2;
    let (w, _) = walk(hd, d, 0, (p as u64, 0, [0; 3]), Some(0), u64::MAX, hd.mcus_x, 1 << 20, false, None);
    if w.mcus < hd.mcus_x || w.last_error.is_some() { return None; }
    let mut one = DcPlanes { w: [0; 3], h: [0; 3], p: vec![] };
    for (i, c) in hd.comps.iter().enumerate() { one.w[i] = hd.mcus_x * c.h; one.h[i] = c.v; one.p.push(vec![0; one.w[i] * c.v]); }
    one.put(hd, 0, &w.dcs, [0; 3]);
    let n = hd.w.div_ceil(8);
    Some((one.rgba(hd, 0, 0, n, 1), n))
}

pub struct IndexJob<'a> {
    pub threads: usize,
    pub chunk: usize,
    pub cancel: &'a AtomicBool,
    /// called in order with (first MCU, averages of all blocks in MCU order, MCU count)
    pub on_dc: &'a mut (dyn FnMut(usize, &[i16], [i16; 3]) + Send),
}

/// Walks the whole file and returns the index. Uses all given threads; works with and without restart markers.
pub fn build_index(hd: &Header, src: &dyn Source, job: &mut IndexJob) -> R<Index> {
    let total = hd.mcus_x * hd.mcus_y;
    let per: usize = hd.comps.iter().map(|c| c.h * c.v).sum();
    let stride = (256 / hd.mcu_w).max(1);
    let len = hd.scan_end - hd.scan_start;
    let n = (len as usize).div_ceil(job.chunk).max(1);
    const OVER: usize = 256 * 1024;
    /// `lead`: number of the restart marker in front of the walk
    struct Slot { d: Vec<u8>, base: u64, w: Option<Walk>, marker: usize }
    let slots: Vec<Mutex<Option<R<Slot>>>> = (0..n).map(|_| Mutex::new(None)).collect();
    let (ready, next, taken) = (Condvar::new(), AtomicUsize::new(0), Mutex::new(0usize));
    let quit = AtomicBool::new(false);
    let ahead = job.threads * 2 + 2;
    let chunk = job.chunk as u64;
    let bound = |i: usize| (hd.scan_start + i as u64 * chunk).min(hd.scan_end);
    let cancel = job.cancel;
    let on_dc = &mut job.on_dc;

    std::thread::scope(|sc| -> R<Index> {
        for _ in 0..job.threads.min(n) {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n { return; }
                {
                    let mut t = taken.lock().unwrap();
                    while i >= *t + ahead && !quit.load(Ordering::Relaxed) { t = ready.wait(t).unwrap(); }
                }
                if quit.load(Ordering::Relaxed) { return; }
                let (b0, b1) = (bound(i), bound(i + 1));
                let lead = if i > 0 { 2 } else { 0 };
                let work = || src.read_vec(b0 - lead, (b1 - b0) as usize + lead as usize + OVER).map_err(JpegError::from).map(|d| {
                    let base = b0 - lead;
                    // find a place to start
                    let start = if i == 0 { Some(b0) } else if hd.ri > 0 {
                        (lead as usize - 1..((b1 - base) as usize).min(d.len().saturating_sub(1)))
                            .find(|&p| d[p] == 0xFF && (0xD0..=0xD7).contains(&d[p + 1])).map(|p| base + p as u64 + 2)
                    } else {
                        // not inside an FF 00 pair
                        Some(if d.len() > 2 && d[1] == 0xFF && d[2] == 0 { b0 + 1 } else { b0 })
                    };
                    let w = start.filter(|&s| s < b1 || i == 0).map(|s| walk(hd, &d, base, (s, 0, [0; 3]), Some(0), b1, total, stride, i > 0 && hd.ri == 0, None).0);
                    let marker = w.as_ref().filter(|_| i > 0 && hd.ri > 0).and(start).map_or(0, |s| (d[(s - base) as usize - 1] & 7) as usize);
                    Slot { d, base, w, marker }
                });
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or(Err(JpegError::Damaged("decoder failed")));
                *slots[i].lock().unwrap() = Some(r);
                let _g = taken.lock().unwrap();
                ready.notify_all();
            });
        }
        // Whatever happens below, waiting workers must be let go, or this function never returns.
        struct Release<'a>(&'a AtomicBool, &'a Mutex<usize>, &'a Condvar);
        impl Drop for Release<'_> { fn drop(&mut self) { self.0.store(true, Ordering::Relaxed); let _g = self.1.lock(); self.2.notify_all(); } }
        let _release = Release(&quit, &taken, &ready);
        let mut run = || -> R<Index> {
            let mut idx = Index { segs: vec![], total, damaged: false, end: hd.scan_end };
            let mut mcu = 0usize;
            let mut state: (u64, u8, [i16; 3]) = (hd.scan_start, 0, [0; 3]);
            for i in 0..n {
                let mut slot = {
                    let mut t = taken.lock().unwrap();
                    loop {
                        if cancel.load(Ordering::Relaxed) { return Err(JpegError::Cancelled); }
                        if let Some(s) = slots[i].lock().unwrap().take() { *t = i + 1; ready.notify_all(); break s?; }
                        t = ready.wait_timeout(t, std::time::Duration::from_millis(50)).unwrap().0;
                    }
                };
                if mcu >= total { continue; }
                let b1 = bound(i + 1);
                let mut add = |w: &Walk, skip: usize, dc_add: [i16; 3], mcu: &mut usize, idx: &mut Index| {
                    let cnt = (w.mcus - skip).min(total - *mcu);
                    if cnt == 0 { return; }
                    let first_ck = skip.div_ceil(stride);
                    on_dc(*mcu, &w.dcs[skip * per..(skip + cnt) * per], dc_add);
                    let ck = w.ck[first_ck.min(w.ck.len())..].to_vec();
                    // Short pieces without a saved state are reached from the piece before.
                    if !ck.is_empty() { idx.segs.push(Seg { first: *mcu, count: cnt, stride, lead: first_ck * stride - skip, ck, dc_add }); }
                    if w.last_error.is_some_and(|e| e >= skip && e < skip + cnt) { idx.damaged = true; }
                    *mcu += cnt;
                };
                let rel = |a: [i16; 3], b: [i16; 3]| [a[0].wrapping_sub(b[0]), a[1].wrapping_sub(b[1]), a[2].wrapping_sub(b[2])];
                if i == 0 {
                    let w = slot.w.take().unwrap();
                    add(&w, 0, [0; 3], &mut mcu, &mut idx);
                    state = w.end;
                    continue;
                }
                if state.0 >= b1 { continue; }
                if state.0 < slot.base {
                    // The walk before stopped early at a marker that does not belong there.
                    idx.damaged = true;
                    if hd.ri == 0 { break; }
                    state.0 = slot.base;
                    if slot.w.is_none() { continue; }
                    mcu = mcu.next_multiple_of(hd.ri).min(total);
                    state = slot.w.as_ref().unwrap().ck.first().map_or((b1, 0, [0; 3]), |c| (c.byte, c.bit, [0; 3]));
                }
                if hd.ri > 0 {
                    // The walk before ended at the first MCU past its border; go on until this chunk's first marker.
                    let Some(w) = slot.w.take() else {
                        let (w, _) = walk(hd, &slot.d, slot.base, state, Some(mcu), b1, total - mcu, stride, false, None);
                        add(&w, 0, [0; 3], &mut mcu, &mut idx);
                        state = w.end;
                        continue;
                    };
                    let begin = w.ck.first().map_or(b1, |c| c.byte);
                    if state.0 < begin {
                        let left = if mcu.is_multiple_of(hd.ri) && state.0 + 2 >= begin { 0 } else { hd.ri - mcu % hd.ri };
                        let (g, _) = walk(hd, &slot.d, slot.base, state, Some(mcu), u64::MAX, left.min(total - mcu), stride, false, None);
                        add(&g, 0, [0; 3], &mut mcu, &mut idx);
                    }
                    if !mcu.is_multiple_of(hd.ri) { idx.damaged = true; mcu = mcu.next_multiple_of(hd.ri).min(total); }
                    // Markers count 0 to 7. If some were lost with damaged data, this tells how many.
                    let lost = (slot.marker + 1 + 8 - (mcu / hd.ri) % 8) % 8;
                    if lost > 0 { idx.damaged = true; mcu = (mcu + lost * hd.ri).min(total); }
                    add(&w, 0, [0; 3], &mut mcu, &mut idx);
                    state = w.end;
                } else {
                    let w = slot.w.take().unwrap();
                    let (g, met) = walk(hd, &slot.d, slot.base, state, Some(mcu), b1, total - mcu, stride, false, Some(&w.starts));
                    add(&g, 0, [0; 3], &mut mcu, &mut idx);
                    match met {
                        Some(j) => {
                            let at_j = if j == 0 { [0; 3] } else { mcu_dc(hd, &w.dcs, j, per) };
                            let d = rel(g.end.2, at_j);
                            add(&w, j, d, &mut mcu, &mut idx);
                            state = w.end;
                            for k in 0..3 { state.2[k] = state.2[k].wrapping_add(d[k]); }
                        }
                        None => {
                            // Never met inside the remembered part: walk this chunk for real.
                            state = g.end;
                            if state.0 < b1 && mcu < total && !g.finished {
                                let (g2, _) = walk(hd, &slot.d, slot.base, state, Some(mcu), b1, total - mcu, stride, false, None);
                                add(&g2, 0, [0; 3], &mut mcu, &mut idx);
                                state = g2.end;
                            }
                        }
                    }
                }
            }
            if mcu < total { idx.damaged = true; }
            idx.end = (state.0 + 16).min(hd.scan_end);
            Ok(idx)
        };
        run()
    })
}

/// Predictors in front of MCU `j` from the stored averages.
fn mcu_dc(hd: &Header, dcs: &[i16], j: usize, per: usize) -> [i16; 3] {
    let m = &dcs[(j - 1) * per..j * per];
    let (mut o, mut r) = (0, [0i16; 3]);
    for (i, c) in hd.comps.iter().enumerate() { o += c.h * c.v; r[i] = m[o - 1]; }
    r
}

impl DcPlanes {
    pub fn new(hd: &Header) -> Self {
        let (mut w, mut h, mut p) = ([0; 3], [0; 3], vec![]);
        for (i, c) in hd.comps.iter().enumerate() {
            w[i] = hd.mcus_x * c.h;
            h[i] = hd.mcus_y * c.v;
            p.push(vec![0i16; w[i] * h[i]]);
        }
        DcPlanes { w, h, p }
    }
    pub fn put(&mut self, hd: &Header, first: usize, dcs: &[i16], add: [i16; 3]) {
        let per: usize = hd.comps.iter().map(|c| c.h * c.v).sum();
        for (i, m) in dcs.chunks_exact(per).enumerate() {
            let (mx, my) = ((first + i) % hd.mcus_x, (first + i) / hd.mcus_x);
            let mut k = 0;
            for (c, co) in hd.comps.iter().enumerate() {
                for v in 0..co.v { for u in 0..co.h {
                    self.p[c][(my * co.v + v) * self.w[c] + mx * co.h + u] = m[k].wrapping_add(add[c]);
                    k += 1;
                } }
            }
        }
    }
    /// RGBA pixels of a rectangle of the 1/8 size picture.
    pub fn rgba(&self, hd: &Header, x0: usize, y0: usize, w: usize, h: usize) -> Vec<u8> {
        let mut out = vec![255u8; w * h * 4];
        let mut rows = [vec![0i32; w], vec![128i32; w], vec![128i32; w]];
        for y in 0..h {
            for (c, co) in hd.comps.iter().enumerate() {
                let q = hd.q[co.tq][0];
                let src = &self.p[c][((y0 + y) * co.v / hd.vmax) * self.w[c]..][..self.w[c]];
                for (x, o) in rows[c].iter_mut().enumerate() { *o = (((src[(x0 + x) * co.h / hd.hmax] as i32 * q + 4) >> 3) + 128).clamp(0, 255); }
            }
            for (x, px) in out[y * w * 4..][..w * 4].chunks_exact_mut(4).enumerate() {
                let a = rows[0][x];
                let rgb = if hd.comps.len() == 1 { [a as u8; 3] } else { color(hd.is_ycc, a, rows[1][x], rows[2][x]) };
                px[..3].copy_from_slice(&rgb);
            }
        }
        out
    }
}

#[inline(always)]
fn color(ycc: bool, y: i32, cb: i32, cr: i32) -> [u8; 3] {
    if !ycc { return [y as u8, cb as u8, cr as u8]; }
    let (b, r) = (cb - 128, cr - 128);
    [
        (y + ((91881 * r + 32768) >> 16)).clamp(0, 255) as u8,
        (y + ((-22554 * b - 46802 * r + 32768) >> 16)).clamp(0, 255) as u8,
        (y + ((116130 * b + 32768) >> 16)).clamp(0, 255) as u8,
    ]
}

// ---------------------------------------------------------------- IDCT (jidctint "islow")

type V = [i32; 8];
#[inline(always)] fn add(a: V, b: V) -> V { let mut r = [0; 8]; for i in 0..8 { r[i] = a[i].wrapping_add(b[i]); } r }
#[inline(always)] fn sub(a: V, b: V) -> V { let mut r = [0; 8]; for i in 0..8 { r[i] = a[i].wrapping_sub(b[i]); } r }
#[inline(always)] fn mul(a: V, k: i32) -> V { let mut r = [0; 8]; for i in 0..8 { r[i] = a[i].wrapping_mul(k); } r }
#[inline(always)] fn desc(a: V, n: i32) -> V { let mut r = [0; 8]; for i in 0..8 { r[i] = a[i].wrapping_add(1 << (n - 1)) >> n; } r }

#[inline(always)]
fn butterfly(i: [V; 8], n: i32) -> [V; 8] {
    let z1 = mul(add(i[2], i[6]), 4433);
    let t2 = add(z1, mul(i[6], -15137));
    let t3 = add(z1, mul(i[2], 6270));
    let t0 = mul(add(i[0], i[4]), 8192);
    let t1 = mul(sub(i[0], i[4]), 8192);
    let (t10, t13, t11, t12) = (add(t0, t3), sub(t0, t3), add(t1, t2), sub(t1, t2));
    let (a0, a1, a2, a3) = (i[7], i[5], i[3], i[1]);
    let (z1, z2, z3, z4) = (add(a0, a3), add(a1, a2), add(a0, a2), add(a1, a3));
    let z5 = mul(add(z3, z4), 9633);
    let (z1, z2) = (mul(z1, -7373), mul(z2, -20995));
    let (z3, z4) = (add(mul(z3, -16069), z5), add(mul(z4, -3196), z5));
    let b0 = add(mul(a0, 2446), add(z1, z3));
    let b1 = add(mul(a1, 16819), add(z2, z4));
    let b2 = add(mul(a2, 25172), add(z2, z3));
    let b3 = add(mul(a3, 12299), add(z1, z4));
    [desc(add(t10, b3), n), desc(add(t11, b2), n), desc(add(t12, b1), n), desc(add(t13, b0), n),
     desc(sub(t13, b0), n), desc(sub(t12, b1), n), desc(sub(t11, b2), n), desc(sub(t10, b3), n)]
}

#[inline(always)]
fn transpose(a: [V; 8]) -> [V; 8] {
    let mut r = [[0; 8]; 8];
    for y in 0..8 { for x in 0..8 { r[x][y] = a[y][x]; } }
    r
}

#[inline(always)]
fn idct(c: &[i32; 64], out: &mut [u8], o: usize, stride: usize) {
    let mut rows = [[0i32; 8]; 8];
    for y in 0..8 { rows[y].copy_from_slice(&c[y * 8..y * 8 + 8]); }
    let r = transpose(butterfly(transpose(butterfly(rows, 11)), 18));
    for y in 0..8 {
        let d: &mut [u8] = &mut out[o + y * stride..o + y * stride + 8];
        for x in 0..8 { d[x] = (r[y][x] + 128).clamp(0, 255) as u8; }
    }
}

// ---------------------------------------------------------------- regions

/// Reusable buffers, one per worker.
#[derive(Default)]
pub struct Scratch { planes: [Vec<u8>; 3], bytes: Vec<u8>, up: [Vec<u8>; 2] }

/// Decodes the rectangle to RGBA (`stride` bytes per row). Returns false when part of it was damaged (left grey).
#[allow(clippy::too_many_arguments)]
pub fn decode_region(hd: &Header, idx: &Index, src: &dyn Source, x: usize, y: usize, w: usize, h: usize, out: &mut [u8], stride: usize, s: &mut Scratch) -> R<bool> {
    if w == 0 || h == 0 { return Ok(true); }
    assert!(x + w <= hd.w && y + h <= hd.h && stride >= w * 4 && out.len() >= stride * (h - 1) + w * 4);
    if std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("bmi2") {
        // SAFETY: the CPU features were checked on the line above.
        unsafe { region_avx2(hd, idx, src, x, y, w, h, out, stride, s) }
    } else {
        region(hd, idx, src, x, y, w, h, out, stride, s)
    }
}

#[target_feature(enable = "avx2,bmi1,bmi2,lzcnt,fma")]
#[allow(clippy::too_many_arguments)]
unsafe fn region_avx2(hd: &Header, idx: &Index, src: &dyn Source, x: usize, y: usize, w: usize, h: usize, out: &mut [u8], stride: usize, s: &mut Scratch) -> R<bool> {
    region(hd, idx, src, x, y, w, h, out, stride, s)
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn region(hd: &Header, idx: &Index, src: &dyn Source, x: usize, y: usize, w: usize, h: usize, out: &mut [u8], stride: usize, s: &mut Scratch) -> R<bool> {
    let (sx, sy) = (hd.hmax > 1, hd.vmax > 1);
    // Smooth chroma needs one neighbour sample on every side.
    let (px, py) = (if sx { 2 } else { 0 }, if sy { 2 } else { 0 });
    let (mx0, my0) = (x.saturating_sub(px) / hd.mcu_w, y.saturating_sub(py) / hd.mcu_h);
    let mx1 = ((x + w - 1 + px) / hd.mcu_w + 1).min(hd.mcus_x);
    let my1 = ((y + h - 1 + py) / hd.mcu_h + 1).min(hd.mcus_y);
    let (nmx, nmy) = (mx1 - mx0, my1 - my0);
    let mut ok = true;
    for (i, c) in hd.comps.iter().enumerate() {
        let n = nmx * c.h * 8 * nmy * c.v * 8;
        s.planes[i].clear();
        s.planes[i].resize(n, 128);
    }
    // One read when the rows are close together, otherwise one per row.
    let span = |my: usize| -> Option<(usize, Check, u64)> {
        let (m, c) = idx.find(my * hd.mcus_x + mx0)?;
        Some((m, c, idx.byte_after(my * hd.mcus_x + mx1).max(c.byte)))
    };
    let (mut b0, mut b1) = (0u64, 0u64);
    let whole = match (span(my0), span(my1 - 1)) {
        (Some(a), Some(z)) if z.2.max(a.2) - a.1.byte < 512 * 1024 || nmx * 4 > hd.mcus_x => Some((a.1.byte, z.2.max(a.2))),
        _ => None,
    };
    const MAX_READ: u64 = 256 << 20;
    if let Some((a, z)) = whole {
        if z - a <= MAX_READ { s.bytes = read_into(std::mem::take(&mut s.bytes), src, a, z)?; (b0, b1) = (a, z); }
    }
    let strides: Vec<usize> = hd.comps.iter().map(|c| nmx * c.h * 8).collect();
    for my in my0..my1 {
        let Some((m0, ck, end)) = span(my) else { ok = false; continue };
        if ck.byte < b0 || end > b1 {
            if end - ck.byte > MAX_READ { ok = false; continue; }
            s.bytes = read_into(std::mem::take(&mut s.bytes), src, ck.byte, end)?;
            (b0, b1) = (ck.byte, end);
        }
        let mut b = Bits::new(&s.bytes, (ck.byte - b0) as usize, ck.bit as u32);
        let mut dc = [ck.dc[0] as i32, ck.dc[1] as i32, ck.dc[2] as i32];
        let (from, to) = (my * hd.mcus_x + mx0, my * hd.mcus_x + mx1);
        let mut m = m0;
        while m < to {
            if hd.ri > 0 && m > m0 && m % hd.ri == 0 {
                if !b.restart() { ok = false; break; }
                dc = [0; 3];
            }
            let mut good = true;
            'mcu: for (c, co) in hd.comps.iter().enumerate() {
                let (hdc, hac) = (hd.dc[co.td].as_ref().unwrap(), hd.ac[co.ta].as_ref().unwrap());
                let q = &hd.q[co.tq];
                for v in 0..co.v { for u in 0..co.h {
                    let Some(d) = b.dc_diff(hdc) else { good = false; break 'mcu };
                    dc[c] = (dc[c] + d) as i16 as i32;
                    if m < from {
                        if b.skip_ac(hac).is_none() { good = false; break 'mcu; }
                        continue;
                    }
                    let st = strides[c];
                    let o = ((my - my0) * co.v + v) * 8 * st + ((m - from) * co.h + u) * 8;
                    let mut coef = [0i32; 64];
                    coef[0] = dc[c] * q[0];
                    let last = b.read_ac(hac, q, &mut coef);
                    if last == Some(0) {
                        let val = (((coef[0] + 4) >> 3) + 128).clamp(0, 255) as u8;
                        for r in 0..8 { s.planes[c][o + r * st..o + r * st + 8].fill(val); }
                    } else {
                        idct(&coef, &mut s.planes[c], o, st);
                        if last.is_none() { good = false; break 'mcu; }
                    }
                } }
            }
            if !good || b.overrun() { ok = false; if hd.ri == 0 { break; } m = (m / hd.ri + 1) * hd.ri; if m >= to { break; } if !b.restart() { break; } dc = [0; 3]; continue; }
            m += 1;
        }
    }
    // colour
    let (ox, oy) = (x - mx0 * hd.mcu_w, y - my0 * hd.mcu_h);
    let Scratch { planes, up, .. } = s;
    let ys = strides[0];
    for r in 0..h {
        let o = &mut out[r * stride..r * stride + w * 4];
        let yr = &planes[0][(oy + r) * ys + ox..][..w];
        if hd.comps.len() == 1 {
            for i in 0..w { let v = yr[i]; o[i * 4..i * 4 + 4].copy_from_slice(&[v, v, v, 255]); }
            continue;
        }
        let cs = strides[1];
        if !sx && !sy {
            let cb = &planes[1][(oy + r) * cs + ox..][..w];
            let cr = &planes[2][(oy + r) * cs + ox..][..w];
            convert(hd.is_ycc, yr, cb, cr, o);
            continue;
        }
        let dw = hd.w.div_ceil(hd.hmax) - mx0 * 8;
        let dh = hd.h.div_ceil(hd.vmax);
        for k in 0..2 {
            let p = &planes[k + 1];
            let abs = y + r;
            let (r0, r1) = if sy {
                let cy = abs / 2;
                let ny = if abs.is_multiple_of(2) { cy.saturating_sub(1) } else { (cy + 1).min(dh - 1) };
                (cy, ny)
            } else { (abs, abs) };
            let row = |cy: usize| &p[(cy - my0 * 8) * cs..][..cs];
            up[k].resize(w, 0);
            upsample(row(r0), row(r1), sx, sy, abs % 2, dw.min(cs), mx0 == 0, mx1 == hd.mcus_x, hd.w.div_ceil(hd.hmax) > 2, ox, &mut up[k]);
        }
        convert(hd.is_ycc, yr, &up[0], &up[1], o);
    }
    Ok(ok)
}

fn read_into(mut v: Vec<u8>, src: &dyn Source, a: u64, z: u64) -> R<Vec<u8>> {
    v.resize((z - a) as usize, 0);
    let n = src.read_at(a, &mut v)?;
    v.truncate(n);
    Ok(v)
}

#[inline(always)]
fn convert(ycc: bool, y: &[u8], cb: &[u8], cr: &[u8], o: &mut [u8]) {
    let n = y.len();
    let (cb, cr, o) = (&cb[..n], &cr[..n], &mut o[..n * 4]);
    for (i, px) in o.chunks_exact_mut(4).enumerate() {
        let c = color(ycc, y[i] as i32, cb[i] as i32, cr[i] as i32);
        px[0] = c[0]; px[1] = c[1]; px[2] = c[2]; px[3] = 255;
    }
}

/// libjpeg "fancy" upsampling of one output row. `n` = valid samples, `le`/`re` = the row touches the image edge.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn upsample(a: &[u8], b: &[u8], sx: bool, sy: bool, v: usize, n: usize, le: bool, re: bool, fancy: bool, ox: usize, out: &mut [u8]) {
    if !sx {
        // 4:4:0
        let bias = if v == 0 { 1 } else { 2 };
        for (i, o) in out.iter_mut().enumerate() { let x = ox + i; *o = ((a[x] as i32 * 3 + b[x] as i32 + bias) >> 2) as u8; }
        return;
    }
    if !fancy {
        for (i, o) in out.iter_mut().enumerate() { *o = a[(ox + i) / 2]; }
        return;
    }
    let sum = |x: usize| if sy { a[x] as i32 * 3 + b[x] as i32 } else { a[x] as i32 };
    let w = out.len();
    let one = |i: usize| -> u8 {
        let xx = ox + i;
        let (c, right) = (xx / 2, xx % 2 == 1);
        let first = le && c == 0;
        let last = re && c + 1 == n;
        let t = sum(c);
        (match (sy, right) {
            (true, false) => if first { (t * 4 + 8) >> 4 } else { (t * 3 + sum(c - 1) + 8) >> 4 },
            (true, true) => if last { (t * 4 + 7) >> 4 } else { (t * 3 + sum(c + 1) + 7) >> 4 },
            (false, false) => if first { t } else { (t * 3 + sum(c - 1) + 1) >> 2 },
            (false, true) => if last { t } else { (t * 3 + sum(c + 1) + 2) >> 2 },
        }) as u8
    };
    // Edges with the careful version, the middle in pairs so the compiler can use wide registers.
    let mut i = 0;
    while i < w && ((ox + i) % 2 == 1 || (ox + i) / 2 == 0) { out[i] = one(i); i += 1; }
    let c0 = (ox + i) / 2;
    let c1 = (n.saturating_sub(1)).min((ox + w) / 2);
    if c1 > c0 {
        let m = c1 - c0;
        let (al, am, ar) = (&a[c0 - 1..][..m], &a[c0..][..m], &a[c0 + 1..][..m]);
        let (bl, bm, br) = (&b[c0 - 1..][..m], &b[c0..][..m], &b[c0 + 1..][..m]);
        let o = &mut out[i..i + 2 * m];
        if sy {
            for j in 0..m {
                let t = am[j] as i32 * 3 + bm[j] as i32;
                let l = al[j] as i32 * 3 + bl[j] as i32;
                let r = ar[j] as i32 * 3 + br[j] as i32;
                o[2 * j] = ((t * 3 + l + 8) >> 4) as u8;
                o[2 * j + 1] = ((t * 3 + r + 7) >> 4) as u8;
            }
        } else {
            for j in 0..m {
                let t = am[j] as i32 * 3;
                o[2 * j] = ((t + al[j] as i32 + 1) >> 2) as u8;
                o[2 * j + 1] = ((t + ar[j] as i32 + 2) >> 2) as u8;
            }
        }
        i += 2 * m;
    }
    while i < w { out[i] = one(i); i += 1; }
}
