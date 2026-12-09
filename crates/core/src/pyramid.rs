//! Levels of detail. Level 0 is the original, every level halves the size. Tiles are 512 x 512.
//! Levels 0 and 1 are always made from the original on demand; 2 and smaller are kept in memory (and on disk for huge images).
use crate::turbo;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub const TILE: usize = 512;
/// Every tile handed to the graphics card carries a one pixel border, so smoothing never shows a seam.
pub const PAD: usize = 1;
pub const TEX: usize = TILE + 2 * PAD;
/// First level that is kept.
pub const KEEP: usize = 2;

/// Scratch memory that belongs to one worker thread.
#[derive(Default)]
pub struct Work { pub jpeg: crate::jpeg::Scratch, pub a: Vec<u8>, pub b: Vec<u8> }

pub trait Picture: Send + Sync {
    fn size(&self) -> (usize, usize);
    fn has_alpha(&self) -> bool { false }
    /// RGBA, 8 bit, not premultiplied, in the file's own colour space. Ok(false) when part of the area was damaged.
    fn read(&self, x: usize, y: usize, w: usize, h: usize, out: &mut [u8], stride: usize, work: &mut Work) -> Result<bool, String>;
    /// Files whose rows can only be reached as a whole are read in full-width bands.
    fn wants_bands(&self) -> Option<usize> { None }
    /// The slow half of opening. May hand out a rough picture on the way. Runs on a thread of its own.
    fn prepare(&self, doc: &Doc, _threads: usize, notify: &(dyn Fn() + Sync)) -> Result<(), String> { doc.set_ready(); notify(); Ok(()) }
    /// What `prepare` found out, to skip it next time.
    fn save_index(&self) -> Option<Vec<u8>> { None }
    fn load_index(&self, _: &[u8]) -> bool { false }
}

pub fn to_linear(v: u8) -> f32 { lut().to[v as usize] as f32 / 65535.0 }
pub fn from_linear(v: f32) -> u8 { lut().back[(v.clamp(0.0, 1.0) * 65535.0 + 0.5) as usize] }

struct Lut { to: [u16; 256], back: Vec<u8> }
fn lut() -> &'static Lut {
    static L: OnceLock<Lut> = OnceLock::new();
    L.get_or_init(|| {
        let mut to = [0u16; 256];
        for (i, t) in to.iter_mut().enumerate() {
            let c = i as f64 / 255.0;
            let l = if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
            *t = (l * 65535.0 + 0.5) as u16;
        }
        let back = (0..65536).map(|i| {
            let l = i as f64 / 65535.0;
            let c = if l <= 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
            (c * 255.0 + 0.5) as u8
        }).collect();
        Lut { to, back }
    })
}

/// Averages `f` x `f` blocks in linear light (f = 2 or 4). Blocks cut off by the edge average what is there.
#[allow(clippy::too_many_arguments)]
pub fn shrink(src: &[u8], sw: usize, sh: usize, ss: usize, dst: &mut [u8], ds: usize, f: usize, alpha: bool) {
    let l = lut();
    let (dw, dh) = (sw.div_ceil(f), sh.div_ceil(f));
    let mut sum = vec![[0u64; 4]; dw];
    for dy in 0..dh {
        sum.fill([0; 4]);
        let (y0, y1) = (dy * f, (dy * f + f).min(sh));
        for y in y0..y1 {
            let row = &src[y * ss..y * ss + sw * 4];
            if alpha {
                for (s, b) in sum.iter_mut().zip(row.chunks(f * 4)) {
                    for p in b.chunks_exact(4) {
                        let a = p[3] as u64;
                        for k in 0..3 { s[k] += l.to[p[k] as usize] as u64 * a; }
                        s[3] += a;
                    }
                }
            } else {
                for (s, b) in sum.iter_mut().zip(row.chunks(f * 4)) {
                    let (mut r, mut g, mut bl) = (0u32, 0u32, 0u32);
                    for p in b.chunks_exact(4) {
                        r += l.to[p[0] as usize] as u32;
                        g += l.to[p[1] as usize] as u32;
                        bl += l.to[p[2] as usize] as u32;
                    }
                    s[0] += r as u64;
                    s[1] += g as u64;
                    s[2] += bl as u64;
                }
            }
        }
        let out = &mut dst[dy * ds..dy * ds + dw * 4];
        for (dx, (o, s)) in out.chunks_exact_mut(4).zip(&sum).enumerate() {
            let n = ((y1 - y0) * (f.min(sw - dx * f))) as u64;
            if alpha {
                let a = s[3];
                for k in 0..3 { o[k] = if a == 0 { 0 } else { l.back[((s[k] + a / 2) / a) as usize] }; }
                o[3] = ((a + n / 2) / n) as u8;
            } else {
                for k in 0..3 { o[k] = l.back[((s[k] + n / 2) / n) as usize]; }
                o[3] = 255;
            }
        }
    }
}

/// A tile that lies in the overview cache.
#[derive(Clone)]
pub struct InFile { pub src: Arc<crate::source::FileSource>, pub off: u64, pub len: u32, pub kind: u8 }
#[derive(Clone)]
pub enum Pixels { Raw(Arc<Vec<u8>>), Jpeg(Arc<Vec<u8>>), Png(Arc<Vec<u8>>), File(InFile) }
impl Pixels {
    /// As stored (compressed).
    pub fn bytes(&self) -> Result<Arc<Vec<u8>>, String> {
        match self {
            Pixels::Raw(v) | Pixels::Jpeg(v) | Pixels::Png(v) => Ok(v.clone()),
            Pixels::File(f) => { use crate::source::Source; let v = f.src.read_vec(f.off, f.len as usize).map_err(|e| e.to_string())?; if v.len() < f.len as usize { return Err("cache file is cut short".into()); } Ok(Arc::new(v)) }
        }
    }
    /// Plain RGBA of a `w` x `h` tile.
    pub fn rgba(&self, w: usize, h: usize) -> Option<Arc<Vec<u8>>> {
        let b = self.bytes().ok()?;
        let kind = match self { Pixels::Raw(_) => 0, Pixels::Jpeg(_) => 1, Pixels::Png(_) => 2, Pixels::File(f) => f.kind };
        match kind {
            0 => (b.len() == w * h * 4).then_some(b),
            1 => turbo::decode(&b, (TILE * TILE) as u64).ok().filter(|d| (d.w, d.h) == (w, h)).map(|d| Arc::new(d.rgba)),
            _ => crate::decode::png_pixels(&b).filter(|d| (d.1, d.2) == (w, h)).map(|d| Arc::new(d.0)),
        }
    }
}

/// One row, averaged in linear light over `f` pixels each.
pub fn shrink_row(row: &[u8], w: usize, f: usize, out: &mut [u8]) {
    let l = lut();
    for (o, b) in out.chunks_exact_mut(4).zip(row[..w * 4].chunks(f * 4)) {
        let n = (b.len() / 4) as u64;
        for k in 0..3 { let s: u64 = b.iter().skip(k).step_by(4).map(|&v| l.to[v as usize] as u64).sum(); o[k] = l.back[((s + n / 2) / n) as usize]; }
        o[3] = 255;
    }
}

#[derive(Default)]
struct Slot { px: Option<Pixels>, exact: bool }

pub struct Level { pub w: usize, pub h: usize, pub tx: usize, pub ty: usize, slots: Vec<Mutex<Slot>>, claimed: Vec<AtomicU8> }
impl Level {
    pub fn tile_size(&self, x: usize, y: usize) -> (usize, usize) { (TILE.min(self.w - x * TILE), TILE.min(self.h - y * TILE)) }
}

struct Acc { px: Vec<u8>, left: u8 }

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct Key { pub level: u8, pub x: u16, pub y: u16 }

pub struct Doc {
    pub id: u64,
    pub pic: Box<dyn Picture>,
    pub w: usize, pub h: usize,
    pub levels: Vec<Level>,
    pub huge: bool,
    pub alpha: bool,
    pub damaged: AtomicBool,
    /// Whether `pic.read` may be called yet (a JPEG first needs its index).
    pub ready: AtomicBool,
    pub cancel: AtomicBool,
    /// Grows whenever a kept tile appears or gets better.
    pub version: AtomicU64,
    pub kept_done: AtomicUsize,
    /// Reading is slow: show something early, read nothing twice.
    pub slow: AtomicBool,
    /// Rows times width that the overview has read so far.
    pub seen: AtomicU64,
    /// How much of the first pass is done, in thousandths.
    pub progress: std::sync::atomic::AtomicU32,
    /// Row of the first kept level that the user looks at.
    pub focus: AtomicUsize,
    next_build: AtomicUsize,
    /// tiles whose data could not be read, with the number of tries
    retry: Mutex<Vec<(usize, usize, u8)>>,
    /// The file stopped being readable while the overview was made.
    pub gave_up: AtomicBool,
    heavy: Mutex<()>,
    /// half-finished parents, keyed by (level, index)
    acc: Mutex<std::collections::HashMap<(u8, usize), Acc>>,
}

/// A picture of which only single rows are known yet. The rest is out of focus, the more the further the next known row is away, and gets sharper with every row.
pub struct Soft { w: usize, rows: Vec<Option<Arc<Vec<u8>>>> }
impl Soft {
    pub fn new(w: usize, h: usize) -> Soft { Soft { w, rows: vec![None; h] } }
    /// Row numbers in an order that always covers the whole height evenly.
    pub fn order(h: usize) -> Vec<usize> { let mut v: Vec<usize> = (0..h).collect(); let b = h.next_power_of_two().trailing_zeros().max(1); v.sort_by_key(|y| y.reverse_bits() >> (usize::BITS - b)); v }
    pub fn add(&mut self, y: usize, line: Vec<u8>) { self.rows[y] = Some(Arc::new(line)); }
    pub fn share(&self) -> Soft { Soft { w: self.w, rows: self.rows.clone() } }
    pub fn image(&self) -> Vec<u8> {
        let (w, h) = (self.w, self.rows.len());
        let mut out = vec![0u8; w * h * 4];
        let known: Vec<usize> = (0..h).filter(|y| self.rows[*y].is_some()).collect();
        if known.is_empty() { return out; }
        let lines: Vec<Vec<u8>> = known.iter().enumerate().map(|(i, y)| {
            let row = self.rows[*y].as_ref().unwrap();
            let up = if i > 0 { y - known[i - 1] } else { y + 1 };
            let down = if i + 1 < known.len() { known[i + 1] - y } else { h - y };
            let r = up.max(down) / 2;
            if r == 0 { row.to_vec() } else { blur(&blur(row, w, r), w, r) }
        }).collect();
        let mut i = 0;
        for (y, o) in out.chunks_exact_mut(w * 4).enumerate() {
            while i + 1 < known.len() && known[i + 1] <= y { i += 1; }
            let (a, b) = (&lines[i], &lines[(i + 1).min(lines.len() - 1)]);
            let n = known.get(i + 1).copied().unwrap_or(h);
            if y <= known[i] || n >= h || n == known[i] { o.copy_from_slice(a); continue; }
            let t = (y - known[i]) as f32 / (n - known[i]) as f32;
            let k = (t * t * (3.0 - 2.0 * t) * 256.0) as u32;
            for ((o, a), b) in o.iter_mut().zip(a).zip(b) { *o = ((*a as u32 * (256 - k) + *b as u32 * k) >> 8) as u8; }
        }
        out
    }
}
/// Average of the pixels up to `r` away in a row.
fn blur(row: &[u8], w: usize, r: usize) -> Vec<u8> {
    let mut out = vec![0u8; row.len()];
    let mut sum = [0u32; 4];
    let add = |s: &mut [u32; 4], x: usize, n: bool| for c in 0..4 { let v = row[x * 4 + c] as u32; if n { s[c] += v } else { s[c] -= v } };
    for x in 0..r.min(w) { add(&mut sum, x, true); }
    for x in 0..w {
        if x + r < w { add(&mut sum, x + r, true); }
        if x > r { add(&mut sum, x - r - 1, false); }
        let n = ((x + r).min(w - 1) + 1 - x.saturating_sub(r)) as u32;
        for c in 0..4 { out[x * 4 + c] = ((sum[c] + n / 2) / n) as u8; }
    }
    out
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);
pub const HUGE: usize = 100_000_000;

impl Doc {
    pub fn new(pic: Box<dyn Picture>) -> Doc {
        let (w, h) = pic.size();
        let mut levels = vec![];
        let (mut lw, mut lh) = (w, h);
        loop {
            let (tx, ty) = (lw.div_ceil(TILE), lh.div_ceil(TILE));
            let n = if levels.len() >= KEEP { tx * ty } else { 0 };
            levels.push(Level { w: lw, h: lh, tx, ty, slots: (0..n).map(|_| Mutex::default()).collect(), claimed: (0..n).map(|_| AtomicU8::new(0)).collect() });
            if lw.max(lh) <= TILE && levels.len() > KEEP { break; }
            lw = lw.div_ceil(2);
            lh = lh.div_ceil(2);
        }
        let alpha = pic.has_alpha();
        Doc { id: NEXT_ID.fetch_add(1, Ordering::Relaxed), pic, w, h, levels, huge: w * h > HUGE || w.max(h) > 16384, alpha, damaged: AtomicBool::new(false), ready: AtomicBool::new(false), cancel: AtomicBool::new(false), version: AtomicU64::new(1), seen: AtomicU64::new(0), kept_done: AtomicUsize::new(0), slow: AtomicBool::new(false), progress: std::sync::atomic::AtomicU32::new(0), focus: AtomicUsize::new(0), next_build: AtomicUsize::new(0), retry: Mutex::default(), gave_up: AtomicBool::new(false), heavy: Mutex::default(), acc: Mutex::default() }
    }
    pub fn top(&self) -> usize { self.levels.len() - 1 }
    /// Share of the overview that is done, 0 to 1.
    pub fn done(&self) -> f32 {
        if self.complete() { return 1.0; }
        let k = self.kept_done.load(Ordering::Relaxed) as f32 / self.kept_total().max(1) as f32;
        // A band of a huge file can take long, so what is read of it counts already.
        let k = k.max((self.seen.load(Ordering::Relaxed) as f64 / (self.w as f64 * self.h as f64)) as f32).min(0.995);
        let p = self.progress.load(Ordering::Relaxed) as f32 / 1000.0;
        if p > 0.0 { p * 0.5 + k * 0.5 } else { k }
    }
    pub fn bump(&self) { self.version.fetch_add(1, Ordering::Release); }
    pub fn set_ready(&self) { self.ready.store(true, Ordering::Release); self.bump(); }
    /// Reserves a tile of the first kept level for the caller.
    pub fn claim(&self, x: usize, y: usize) { let l = &self.levels[KEEP]; l.claimed[y * l.tx + x].store(1, Ordering::Relaxed); }
    fn pack(&self, raw: Vec<u8>, w: usize, h: usize) -> Pixels {
        if self.huge && self.alpha && w * h > 4096 { if let Ok(p) = crate::encode::png(&raw, w, h, None) { return Pixels::Png(Arc::new(p)); } }
        if self.huge && !self.alpha && w * h > 4096 {
            if let Ok(j) = turbo::encode(&raw, w, h, w * 4, &turbo::EncOpts { quality: 95, sub: turbo::Sub::S444, optimize: false, restart_rows: 0, icc: None }) { return Pixels::Jpeg(Arc::new(j)); }
        }
        Pixels::Raw(Arc::new(raw))
    }
    /// Stores a finished tile (tightly packed RGBA) and passes it up to the smaller levels.
    pub fn put(&self, level: usize, x: usize, y: usize, raw: Vec<u8>, exact: bool) {
        let l = &self.levels[level];
        let (w, h) = l.tile_size(x, y);
        debug_assert_eq!(raw.len(), w * h * 4);
        if exact && level < self.top() {
            let p = &self.levels[level + 1];
            let (px, py) = (x / 2, y / 2);
            let (pw, ph) = p.tile_size(px, py);
            let i = py * p.tx + px;
            let mut small = vec![0u8; w.div_ceil(2) * h.div_ceil(2) * 4];
            shrink(&raw, w, h, w * 4, &mut small, w.div_ceil(2) * 4, 2, self.alpha);
            let done = {
                let mut m = self.acc.lock().unwrap();
                let kids = (if px * 2 + 1 < l.tx { 2 } else { 1 }) * (if py * 2 + 1 < l.ty { 2 } else { 1 });
                let a = m.entry(((level + 1) as u8, i)).or_insert_with(|| Acc { px: vec![0; pw * ph * 4], left: kids });
                let (sw, sh) = (w.div_ceil(2), h.div_ceil(2));
                let (ox, oy) = ((x % 2) * TILE / 2, (y % 2) * TILE / 2);
                for r in 0..sh { a.px[((oy + r) * pw + ox) * 4..][..sw * 4].copy_from_slice(&small[r * sw * 4..][..sw * 4]); }
                a.left = a.left.saturating_sub(1);
                if a.left == 0 { m.remove(&((level + 1) as u8, i)).map(|a| a.px) } else { None }
            };
            if let Some(full) = done { self.put(level + 1, px, py, full, true); }
        }
        self.keep(level, x, y, raw, exact);
    }
    /// Makes a rough tile from whatever is there of the four below it. Missing parts stay transparent.
    pub fn rebuild_rough(&self, level: usize, x: usize, y: usize) {
        let (l, k) = (&self.levels[level], &self.levels[level - 1]);
        if matches!(self.kept(level, x, y), Some((_, true))) { return; }
        let (w, h) = l.tile_size(x, y);
        let mut out = vec![0u8; w * h * 4];
        for (cx, cy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let (tx, ty) = (x * 2 + cx, y * 2 + cy);
            if tx >= k.tx || ty >= k.ty { continue; }
            let Some((px, _)) = self.kept(level - 1, tx, ty) else { continue };
            let (tw, th) = k.tile_size(tx, ty);
            let Some(data) = px.rgba(tw, th) else { continue };
            shrink(&data, tw, th, tw * 4, &mut out[(cy * TILE / 2 * w + cx * TILE / 2) * 4..], w * 4, 2, true);
        }
        self.keep(level, x, y, out, false);
    }
    fn keep(&self, level: usize, x: usize, y: usize, raw: Vec<u8>, exact: bool) {
        let l = &self.levels[level];
        let (w, h) = l.tile_size(x, y);
        let i = y * l.tx + x;
        if !exact && l.slots[i].lock().unwrap().exact { return; }
        let px = if exact { self.pack(raw, w, h) } else { Pixels::Raw(Arc::new(raw)) };
        let mut s = l.slots[i].lock().unwrap();
        if s.exact && !exact { return; }
        if exact && !s.exact { self.kept_done.fetch_add(1, Ordering::Relaxed); }
        *s = Slot { px: Some(px), exact };
        drop(s);
        self.version.fetch_add(1, Ordering::Release);
    }
    /// Puts a tile back that was made earlier (overview cache).
    pub fn restore(&self, level: usize, x: usize, y: usize, px: Pixels) {
        let l = &self.levels[level];
        let i = y * l.tx + x;
        let old = std::mem::replace(&mut *l.slots[i].lock().unwrap(), Slot { px: Some(px), exact: true });
        l.claimed[i].store(1, Ordering::Relaxed);
        if old.exact { return; }
        self.kept_done.fetch_add(1, Ordering::Relaxed);
        self.version.fetch_add(1, Ordering::Release);
    }
    pub fn kept(&self, level: usize, x: usize, y: usize) -> Option<(Pixels, bool)> {
        let l = &self.levels[level];
        let s = l.slots.get(y * l.tx + x)?.lock().unwrap();
        s.px.clone().map(|p| (p, s.exact))
    }
    pub fn kept_total(&self) -> usize { self.levels[KEEP..].iter().map(|l| l.slots.len()).sum() }
    pub fn complete(&self) -> bool { self.gave_up.load(Ordering::Relaxed) || self.kept_done.load(Ordering::Relaxed) >= self.kept_total() }

    /// Makes one kept tile of the first kept level from the original. False when someone else has it.
    fn build_one(&self, x: usize, y: usize, work: &mut Work) -> bool {
        let l = &self.levels[KEEP];
        if l.claimed[y * l.tx + x].swap(1, Ordering::Relaxed) == 1 { return false; }
        let f = 1 << KEEP;
        let (x0, y0) = (x * TILE * f, y * TILE * f);
        let (w, h) = ((TILE * f).min(self.w - x0), (TILE * f).min(self.h - y0));
        let mut a = std::mem::take(&mut work.a);
        a.clear();
        a.resize(w * h * 4, 0);
        let r = self.pic.read(x0, y0, w, h, &mut a, w * 4, work);
        if r.is_err() {
            // A drive can hiccup. Keep the rough tile and try again later instead of storing an empty one.
            work.a = a;
            l.claimed[y * l.tx + x].store(0, Ordering::Relaxed);
            let mut q = self.retry.lock().unwrap();
            let n = q.iter().find(|r| (r.0, r.1) == (x, y)).map_or(1, |r| r.2 + 1);
            q.retain(|r| (r.0, r.1) != (x, y));
            if n > 5 { self.gave_up.store(true, Ordering::Relaxed); self.damaged.store(true, Ordering::Relaxed); } else { q.push((x, y, n)); }
            return false;
        }
        if !matches!(r, Ok(true)) { self.damaged.store(true, Ordering::Relaxed); }
        let (dw, dh) = l.tile_size(x, y);
        let mut out = vec![0u8; dw * dh * 4];
        shrink(&a, w, h, w * 4, &mut out, dw * 4, f, self.alpha);
        work.a = a;
        self.retry.lock().unwrap().retain(|r| (r.0, r.1) != (x, y));
        self.seen.fetch_add((w * h) as u64, Ordering::Relaxed);
        self.put(KEEP, x, y, out, true);
        true
    }
    /// One step of background work. False when nothing is left to start.
    pub fn build_step(&self, work: &mut Work) -> bool {
        if self.cancel.load(Ordering::Relaxed) || !self.ready.load(Ordering::Acquire) { return false; }
        let l = &self.levels[KEEP];
        if let Some(rows) = self.pic.wants_bands() { return self.build_band(rows, work); }
        loop {
            let i = self.next_build.fetch_add(1, Ordering::Relaxed);
            if i >= l.slots.len() {
                if self.gave_up.load(Ordering::Relaxed) { return false; }
                let Some((x, y, n)) = self.retry.lock().unwrap().first().copied() else { return false };
                std::thread::sleep(std::time::Duration::from_millis(200 * n as u64));
                self.build_one(x, y, work);
                return true;
            }
            if self.build_one(i % l.tx, i / l.tx, work) { return true; }
        }
    }
    fn build_band(&self, rows: usize, work: &mut Work) -> bool {
        let l = &self.levels[KEEP];
        let f = 1 << KEEP;
        // The band nearest to what the user looks at comes first.
        let ty = loop {
            let at = self.focus.load(Ordering::Relaxed);
            let Some(ty) = (0..l.ty).filter(|ty| l.claimed[ty * l.tx].load(Ordering::Relaxed) == 0).min_by_key(|ty| ty.abs_diff(at)) else { return false };
            let mine = (0..l.tx).filter(|x| l.claimed[ty * l.tx + x].swap(1, Ordering::Relaxed) == 0).count();
            if mine == l.tx { break ty; }
        };
        let (y0, y1) = (ty * TILE * f, ((ty + 1) * TILE * f).min(self.h));
        let th = l.tile_size(0, ty).1;
        // Extremely wide pictures: one band at a time.
        let _one = (l.w * TILE * 4 > 128 << 20).then(|| self.heavy.lock().unwrap_or_else(|e| e.into_inner()));
        let mut tiles: Vec<Vec<u8>> = (0..l.tx).map(|x| vec![0u8; l.tile_size(x, ty).0 * th * 4]).collect();
        let step = rows.next_multiple_of(f).min(TILE);
        let mut a = std::mem::take(&mut work.a);
        let mut small = vec![0u8; l.w * 4 * step.div_ceil(f)];
        let mut tries = 0;
        let mut y = y0;
        let mut told = std::time::Instant::now();
        // One picture that fits into a single tile holds the rough version. It stays until everything else is there.
        let rough = self.levels.iter().position(|l| l.w.max(l.h) <= TILE).unwrap_or(self.top());
        while y < y1 && !self.cancel.load(Ordering::Relaxed) {
            let n = step.min(y1 - y);
            a.clear();
            a.resize(self.w * n * 4, 0);
            match self.pic.read(0, y, self.w, n, &mut a, self.w * 4, work) {
                Ok(ok) => {
                    if !ok { self.damaged.store(true, Ordering::Relaxed); }
                    shrink(&a, self.w, n, self.w * 4, &mut small, l.w * 4, f, self.alpha);
                    for (x, t) in tiles.iter_mut().enumerate() {
                        let tw = l.tile_size(x, ty).0;
                        for r in 0..n.div_ceil(f) { t[((y - y0) / f + r) * tw * 4..][..tw * 4].copy_from_slice(&small[r * l.w * 4 + x * TILE * 4..][..tw * 4]); }
                    }
                }
                Err(_) => {
                    // The same second chance as for single tiles.
                    tries += 1;
                    if tries <= 5 { std::thread::sleep(std::time::Duration::from_millis(200 * tries)); continue; }
                    self.damaged.store(true, Ordering::Relaxed);
                    self.gave_up.store(true, Ordering::Relaxed);
                    work.a = a;
                    return false;
                }
            }
            y += n;
            self.seen.fetch_add((self.w * n) as u64, Ordering::Relaxed);
            // On a slow drive the finished part of the band is shown while the rest is read.
            if y < y1 && !self.alpha && told.elapsed().as_millis() > 250 && l.w * TILE * 4 < 64 << 20 {
                for (x, t) in tiles.iter().enumerate() { self.keep(KEEP, x, ty, t.clone(), false); }
                for li in KEEP + 1..rough { for x in 0..self.levels[li].tx { self.rebuild_rough(li, x, ty >> (li - KEEP)); } }
                told = std::time::Instant::now();
            }
        }
        work.a = a;
        if self.cancel.load(Ordering::Relaxed) { return false; }
        for (x, t) in tiles.into_iter().enumerate() { self.put(KEEP, x, ty, t, true); }
        true
    }

    /// Fills a bordered texture tile (TEX x TEX, RGBA). None when the data is not there yet. Some(false) = rough version.
    pub fn tile(&self, k: Key, out: &mut Vec<u8>, work: &mut Work) -> Option<bool> {
        let (level, x, y) = (k.level as usize, k.x as usize, k.y as usize);
        let l = &self.levels[level];
        let (tw, th) = l.tile_size(x, y);
        out.clear();
        out.resize(TEX * TEX * 4, 0);
        if level >= KEEP {
            if level == KEEP && !matches!(self.kept(level, x, y), Some((_, true))) && self.ready.load(Ordering::Acquire) && self.pic.wants_bands().is_none() { self.build_one(x, y, work); }
            let (px, exact) = self.kept(level, x, y)?;
            let data = px.rgba(tw, th)?;
            for r in 0..th { out[((r + PAD) * TEX + PAD) * 4..][..tw * 4].copy_from_slice(&data[r * tw * 4..][..tw * 4]); }
            border(out, PAD, PAD, tw, th);
            return Some(exact);
        }
        if !self.ready.load(Ordering::Acquire) { return None; }
        let f = 1 << level;
        // Tile plus border, cut at the image edge.
        let (lx0, ly0) = ((x * TILE).saturating_sub(PAD), (y * TILE).saturating_sub(PAD));
        let (lx1, ly1) = ((x * TILE + tw + PAD).min(l.w), (y * TILE + th + PAD).min(l.h));
        let (x0, y0, x1, y1) = (lx0 * f, ly0 * f, (lx1 * f).min(self.w), (ly1 * f).min(self.h));
        let (w, h) = (x1 - x0, y1 - y0);
        let (ox, oy) = (PAD - (x * TILE - lx0), PAD - (y * TILE - ly0));
        let at = (oy * TEX + ox) * 4;
        let r = if level == 0 {
            self.pic.read(x0, y0, w, h, &mut out[at..], TEX * 4, work)
        } else {
            let mut a = std::mem::take(&mut work.a);
            a.clear();
            a.resize(w * h * 4, 0);
            let r = self.pic.read(x0, y0, w, h, &mut a, w * 4, work);
            shrink(&a, w, h, w * 4, &mut out[at..], TEX * 4, f, self.alpha);
            work.a = a;
            r
        };
        if r.is_err() { return None; }
        if !matches!(r, Ok(true)) { self.damaged.store(true, Ordering::Relaxed); }
        border(out, ox, oy, lx1 - lx0, ly1 - ly0);
        Some(true)
    }
}

/// Repeats the outermost pixels around a filled rectangle.
fn border(t: &mut [u8], x: usize, y: usize, w: usize, h: usize) {
    for r in y..y + h {
        let o = r * TEX * 4;
        if x > 0 { t.copy_within(o + x * 4..o + x * 4 + 4, o + (x - 1) * 4); }
        if x + w < TEX { t.copy_within(o + (x + w - 1) * 4..o + (x + w) * 4, o + (x + w) * 4); }
    }
    if y > 0 { t.copy_within(y * TEX * 4..(y + 1) * TEX * 4, (y - 1) * TEX * 4); }
    if y + h < TEX { t.copy_within((y + h - 1) * TEX * 4..(y + h) * TEX * 4, (y + h) * TEX * 4); }
}

/// A picture that is completely in memory.
pub struct MemPicture { pub w: usize, pub h: usize, pub px: Vec<u8>, pub alpha: bool }
impl Picture for MemPicture {
    fn size(&self) -> (usize, usize) { (self.w, self.h) }
    fn has_alpha(&self) -> bool { self.alpha }
    fn read(&self, x: usize, y: usize, w: usize, h: usize, out: &mut [u8], stride: usize, _: &mut Work) -> Result<bool, String> {
        for r in 0..h { out[r * stride..r * stride + w * 4].copy_from_slice(&self.px[((y + r) * self.w + x) * 4..][..w * 4]); }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shrinking_averages_light_and_keeps_stars() {
        // one white pixel in a 4x4 black block: 1/16 of the light, which is 71 in sRGB, not 16
        let mut a = vec![0u8; 64];
        for p in a.chunks_exact_mut(4) { p[3] = 255; }
        a[20..23].fill(255);
        let mut o = [0u8; 4];
        shrink(&a, 4, 4, 16, &mut o, 4, 4, false);
        assert_eq!(o, [71, 71, 71, 255]);
        // transparent colour does not bleed
        let b = [255, 0, 0, 255, 0, 255, 0, 0];
        shrink(&b, 2, 1, 8, &mut o, 4, 2, true);
        assert_eq!(o, [255, 0, 0, 128]);
    }
    #[test]
    fn every_tile_matches_the_plain_way() {
        for (w, h) in [(5000, 3001), (513, 1025), (1, 1), (2049, 10)] {
            let mut s = 5u32;
            let px: Vec<u8> = (0..w * h * 4).map(|i| { s = s.wrapping_mul(1664525).wrapping_add(1013904223); if i % 4 == 3 { 255 } else { (s >> 24) as u8 } }).collect();
            let d = Doc::new(Box::new(MemPicture { w, h, px: px.clone(), alpha: false }));
            d.ready.store(true, Ordering::Release);
            let mut work = Work::default();
            while d.build_step(&mut work) {}
            assert!(d.complete());
            let (mut cur, mut cw, mut ch) = (px, w, h);
            for (li, l) in d.levels.iter().enumerate() {
                if li == 2 {
                    let mut n = vec![0; l.w * l.h * 4];
                    let o = d.levels[0].w;
                    shrink(&{ let MemPicture { px, .. } = MemPicture { w, h, px: cur.clone(), alpha: false }; px }, o, h, o * 4, &mut n, l.w * 4, 4, false);
                    (cur, cw, ch) = (n, l.w, l.h);
                } else if li > 2 {
                    let mut n = vec![0; l.w * l.h * 4];
                    shrink(&cur, cw, ch, cw * 4, &mut n, l.w * 4, 2, false);
                    (cur, cw, ch) = (n, l.w, l.h);
                }
                let base: Vec<u8> = if li == 1 { let mut n = vec![0; l.w * l.h * 4]; shrink(&cur, w, h, w * 4, &mut n, l.w * 4, 2, false); n } else { cur.clone() };
                let mut t = vec![];
                for ty in 0..l.ty { for tx in 0..l.tx {
                    assert_eq!(d.tile(Key { level: li as u8, x: tx as u16, y: ty as u16 }, &mut t, &mut work), Some(true));
                    let (tw, th) = l.tile_size(tx, ty);
                    for r in 0..th { assert_eq!(&t[((r + 1) * TEX + 1) * 4..][..tw * 4], &base[((ty * TILE + r) * l.w + tx * TILE) * 4..][..tw * 4], "{w}x{h} level {li} tile {tx},{ty} row {r}"); }
                    if li < 2 && tx > 0 { assert_eq!(&t[(5.min(th) * TEX) * 4..][..4], &base[((ty * TILE + 5.min(th) - 1) * l.w + tx * TILE - 1) * 4..][..4]); }
                } }
            }
        }
    }
}
