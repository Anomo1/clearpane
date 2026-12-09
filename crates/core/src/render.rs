//! Works out pictures from the original and a recipe. The preview and the saved file come from the same code.
use crate::crop;
use crate::heal::Fix;
use crate::decode::Opened;
use crate::open::{each, each_row};
use crate::pyramid::{shrink, KEEP, TILE};
use crate::recipe::*;
use crate::tone::{Glow, Tone};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct Img { pub w: usize, pub h: usize, pub px: Vec<u8> }
/// Up to this many pixels the whole original stays in memory while it is edited.
const WHOLE: usize = 64_000_000;
fn cores() -> usize { std::thread::available_parallelism().map_or(8, |n| n.get()) }

const DAMAGED: &str = "The file is damaged.";
/// The original, ready to be edited. Colours stay in the file's own space.
pub struct Src {
    pub o: Arc<Opened>,
    pub ori: u8,
    /// size as shown
    pub w: usize, pub h: usize,
    pub alpha: bool,
    /// what would be gone if the result took the place of this file
    pub loses: Option<&'static str>,
    base: usize,
    levels: Vec<Img>,
    glow: Glow,
    /// brightness of the original, and how its greys lean
    pub hist: [u64; 256],
    pub cast: [f32; 3],
    /// repairs that were worked out already, in order
    fixed: Mutex<Vec<(Fix, Patch)>>,
    /// colours of marks in the colours of the file
    inks: Mutex<Vec<([u8; 3], [u8; 3])>>,
}
/// Pixels that replace a part of the original. Their alpha says how much.
#[derive(Clone, Debug)]
pub struct Patch { pub x: usize, pub y: usize, pub w: usize, pub h: usize, pub px: Arc<Vec<u8>> }

impl Src {
    pub fn open(o: Arc<Opened>, ori: u8, stop: &AtomicBool) -> Result<Src, String> {
        crop::ready(&o, Duration::from_secs(600))?;
        let (w, h) = crop::size(&o, ori);
        let mut base = 0;
        while (w >> base) * (h >> base) > WHOLE { base += 1; }
        if base > 0 { base = base.max(KEEP).min(o.doc.top()); }
        let first = if base == 0 { Img { w, h, px: read(&o, ori, [0, 0, w, h])? } } else { overview(&o, ori, base, stop)? };
        // The damage may have been found only now.
        if o.doc.damaged.load(Ordering::Relaxed) { return Err(DAMAGED.into()); }
        let alpha = o.doc.alpha && first.px.chunks_exact(4).any(|p| p[3] < 255);
        let mut levels = vec![first];
        while levels.last().is_some_and(|l| l.w.max(l.h) > 512) { if stop.load(Ordering::Relaxed) { return Err("stopped".into()); } let n = half(levels.last().unwrap(), alpha); levels.push(n); }
        let s = levels.last().unwrap();
        let mut hist = [0u64; 256];
        let (mut cast, mut n) = ([0f64; 3], 0f64);
        for p in s.px.chunks_exact(4) {
            let y = (p[0] as u32 * 54 + p[1] as u32 * 183 + p[2] as u32 * 19) >> 8;
            hist[y as usize] += 1;
            let (hi, lo) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
            if hi - lo < 30 && (50..220).contains(&y) { for c in 0..3 { cast[c] += p[c] as f64 / 255.0; } n += 1.0; }
        }
        let glow = Glow::new(&s.px, s.w, s.h);
        Ok(Src { ori, w, h, alpha, loses: if o.animated { Some("the animation") } else if o.bits > 8 { Some("its fine colours") } else { None }, base, glow, hist, cast: cast.map(|c| if n > 0.0 { (c / n) as f32 } else { 0.5 }), levels, o, fixed: Default::default(), inks: Default::default() })
    }
    /// A smaller version, at most so many pixels on the longer side (never smaller than half of that, if there is more).
    pub fn small(&self, max: usize) -> &Img { self.levels.iter().find(|l| l.w.max(l.h) <= max).unwrap_or(self.levels.last().unwrap()) }
    /// Part of the original, shrunk `level` times by half. The rectangle counts in pixels of that level.
    pub(crate) fn piece(&self, level: usize, r: [usize; 4], patches: &[Patch]) -> Result<Img, String> {
        let [x, y, w, h] = r;
        let mut out = if level >= self.base {
            let l = &self.levels[(level - self.base).min(self.levels.len() - 1)];
            let mut px = vec![0u8; w * h * 4];
            each_row(&mut px, w * 4, &|i, row| row.copy_from_slice(&l.px[((y + i) * l.w + x) * 4..][..w * 4]));
            Img { w, h, px }
        } else {
            let f = 1 << level;
            let a = [x * f, y * f, (w * f).min(self.w - x * f), (h * f).min(self.h - y * f)];
            let px = read(&self.o, self.ori, a)?;
            if level == 0 { Img { w, h, px } } else { let mut o = vec![0u8; w * h * 4]; shrink(&px, a[2], a[3], a[2] * 4, &mut o, w * 4, f, self.o.doc.alpha); Img { w, h, px: o } }
        };
        for p in patches { p.put(&mut out, level, x, y); }
        Ok(out)
    }
    pub(crate) fn level_size(&self, level: usize) -> (usize, usize) { if level >= self.base { let l = &self.levels[(level - self.base).min(self.levels.len() - 1)]; (l.w, l.h) } else { (self.w.div_ceil(1 << level), self.h.div_ceil(1 << level)) } }
    pub(crate) fn last(&self) -> usize { self.base + self.levels.len() - 1 }
    pub fn in_memory(&self) -> bool { self.base == 0 }
    /// The repairs of a recipe. Each one builds on those before it, and only new ones are worked out.
    fn patches(&self, r: &Recipe) -> Result<Vec<Patch>, String> {
        if r.fixes.is_empty() { return Ok(vec![]); }
        let mut v = self.fixed.lock().unwrap_or_else(|e| e.into_inner());
        let same = v.iter().zip(&r.fixes).take_while(|(a, b)| a.0 == **b).count();
        if same < r.fixes.len() {
            v.truncate(same);
            let mut done: Vec<Patch> = v.iter().map(|f| f.1.clone()).collect();
            for f in &r.fixes[same..] { let p = crate::heal::patch(self, &done, f)?; done.push(p.clone()); v.push((f.clone(), p)); }
        }
        Ok(v[..r.fixes.len()].iter().map(|f| f.1.clone()).collect())
    }
    pub(crate) fn ink(&self, c: [u8; 3]) -> [u8; 3] {
        let Some(icc) = self.o.icc.as_ref().filter(|i| !crate::color::gray(i)) else { return c };
        let mut v = self.inks.lock().unwrap();
        if let Some(k) = v.iter().find(|k| k.0 == c) { return k.1; }
        let mut p = [c[0], c[1], c[2], 255];
        crate::color::convert(&mut p, None, Some(icc));
        v.push((c, [p[0], p[1], p[2]]));
        [p[0], p[1], p[2]]
    }
}
impl Patch {
    /// The part of a level it covers: left, top, right, bottom.
    fn on(&self, level: usize) -> [usize; 4] { [self.x >> level, self.y >> level, (self.x + self.w).div_ceil(1 << level), (self.y + self.h).div_ceil(1 << level)] }
    fn meets(&self, level: usize, r: [usize; 4]) -> bool { let a = self.on(level); self.w > 0 && a[0] < r[2] && r[0] < a[2] && a[1] < r[3] && r[1] < a[3] }
    fn put(&self, o: &mut Img, level: usize, x: usize, y: usize) {
        if !self.meets(level, [x, y, x + o.w, y + o.h]) { return; }
        let (f, a) = (1usize << level, self.on(level));
        // At a small size one pixel is the average of several.
        let step = (f / 4).max(1);
        let n = (f / step).pow(2) as u32;
        for j in a[1].max(y)..a[3].min(y + o.h) { for i in a[0].max(x)..a[2].min(x + o.w) {
            let (mut s, mut k) = ([0u32; 3], 0u32);
            for v in (j * f..(j + 1) * f).step_by(step) { for u in (i * f..(i + 1) * f).step_by(step) {
                if u < self.x || v < self.y || u >= self.x + self.w || v >= self.y + self.h { continue; }
                let q = &self.px[((v - self.y) * self.w + u - self.x) * 4..][..4];
                for c in 0..3 { s[c] += q[c] as u32 * q[3] as u32; }
                k += q[3] as u32;
            } }
            if k == 0 { continue; }
            let p = &mut o.px[((j - y) * o.w + i - x) * 4..][..3];
            for c in 0..3 { p[c] = ((p[c] as u32 * (255 * n - k) + s[c] + 127 * n) / (255 * n)) as u8; }
        } }
    }
}
/// Original pixels as shown, in the file's own colours.
fn read(o: &Opened, ori: u8, a: crop::Area) -> Result<Vec<u8>, String> {
    let [x, y, w, h] = crop::to_stored(ori, o.doc.w, o.doc.h, a);
    let mut px = vec![0u8; w * h * 4];
    let band = if o.doc.pic.wants_bands().is_some() { h } else { 128 };
    let err = Mutex::new(None);
    let parts: Vec<Mutex<&mut [u8]>> = px.chunks_mut(band * w * 4).map(Mutex::new).collect();
    each(cores(), parts.len(), &|i| { let mut p = parts[i].lock().unwrap(); let n = p.len() / (w * 4); match o.doc.pic.read(x, y + i * band, w, n, &mut p, w * 4, &mut Default::default()) { Ok(true) => {} Ok(false) => *err.lock().unwrap() = Some(DAMAGED.into()), Err(e) => *err.lock().unwrap() = Some(e) } });
    drop(parts);
    if let Some(e) = err.into_inner().unwrap() { return Err(e); }
    Ok(if ori <= 1 { px } else { crate::orient::apply(&px, w, h, ori).0 })
}
/// Puts the kept tiles of a huge picture together.
fn overview(o: &Opened, ori: u8, level: usize, stop: &AtomicBool) -> Result<Img, String> {
    while !o.doc.complete() { if stop.load(Ordering::Relaxed) || o.doc.cancel.load(Ordering::Relaxed) { return Err("stopped".into()); } std::thread::sleep(Duration::from_millis(20)); }
    let l = &o.doc.levels[level];
    let mut px = vec![0u8; l.w * l.h * 4];
    let rows: Vec<Mutex<&mut [u8]>> = px.chunks_mut(TILE * l.w * 4).map(Mutex::new).collect();
    each(cores(), rows.len(), &|y| {
        let mut row = rows[y].lock().unwrap();
        for x in 0..l.tx { let (tw, th) = l.tile_size(x, y); if let Some(d) = o.doc.kept(level, x, y).and_then(|k| k.0.rgba(tw, th)) { for r in 0..th { row[(r * l.w + x * TILE) * 4..][..tw * 4].copy_from_slice(&d[r * tw * 4..][..tw * 4]); } } }
    });
    drop(rows);
    let (px, w, h) = if ori <= 1 { (px, l.w, l.h) } else { crate::orient::apply(&px, l.w, l.h, ori) };
    Ok(Img { w, h, px })
}
fn half(s: &Img, alpha: bool) -> Img {
    let (w, h) = (s.w.div_ceil(2), s.h.div_ceil(2));
    let mut px = vec![0u8; w * h * 4];
    each_band(&mut px, w * 4, 32, &|y, out| { let n = out.len() / (w * 4); let sy = y * 2; let sh = (n * 2).min(s.h - sy); shrink(&s.px[sy * s.w * 4..], s.w, sh, s.w * 4, out, w * 4, 2, alpha); });
    Img { w, h, px }
}
fn each_band(px: &mut [u8], stride: usize, rows: usize, f: &(dyn Fn(usize, &mut [u8]) + Sync)) {
    let parts: Vec<Mutex<&mut [u8]>> = px.chunks_mut(stride * rows).map(Mutex::new).collect();
    each(cores(), parts.len(), &|i| f(i * rows, &mut parts[i].lock().unwrap()));
}

/// One rectangle of pixels to work out.
pub struct Frame {
    pub w: usize, pub h: usize,
    /// from its pixels to pixels of the original
    pub map: M3,
    /// from its pixels to the cropped result, corners at -1 and 1
    pub place: M3,
    /// faster and a little softer, while something moves
    pub quick: bool,
    /// outside the picture: this colour
    pub outside: [u8; 4],
    pub before: bool,
}
impl Frame {
    /// Part of the finished picture before resizing, `k` pixels for each pixel of the original.
    pub fn result(s: &Src, r: &Recipe, x: f64, y: f64, w: usize, h: usize, k: f64) -> Frame {
        let c = r.crop(s.w as f64, s.h as f64);
        let m = M3::shift(x, y);
        let m = M3::scale(1.0 / k, 1.0 / k).after(&m);
        Frame { w, h, map: r.to_source(s.w as f64, s.h as f64).after(&m), place: M3::scale(2.0 / c.w, 2.0 / c.h).after(&M3::shift(-c.w / 2.0, -c.h / 2.0)).after(&m), quick: false, outside: r.fill.unwrap_or([0; 4]), before: false }
    }
    /// How many pixels of the original one pixel covers, at its finest place.
    fn per_pixel(&self) -> f64 {
        let f = |x: f64, y: f64| { let (a, b, c) = (self.map.at((x, y)), self.map.at((x + 1.0, y)), self.map.at((x, y + 1.0))); ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)).abs().sqrt() };
        let (w, h) = (self.w as f64, self.h as f64);
        [f(w / 2.0, h / 2.0), f(0.0, 0.0), f(w, 0.0), f(0.0, h), f(w, h)].into_iter().filter(|v| v.is_finite()).fold(f64::MAX, f64::min).max(1e-3)
    }
}

/// A rectangle of the result with everything on it.
pub fn render(s: &Src, r: &Recipe, t: &Tone, f: &Frame) -> Result<Vec<u8>, String> { let mut p = render_photo(s, r, t, f)?; crate::marks::draw(s, r, t, f, &mut p)?; Ok(p) }
/// The same without the marks.
pub fn render_photo(s: &Src, r: &Recipe, t: &Tone, f: &Frame) -> Result<Vec<u8>, String> {
    let per = f.per_pixel();
    // Straight copies stay exact, every other size is read from the level just above it.
    let level = (per * 1.0001).log2().floor().max(0.0) as usize;
    let level = level.min(s.last());
    let (lw, lh) = s.level_size(level);
    let k = 1.0 / (1u64 << level) as f64;
    let corners = [(0.0, 0.0), (f.w as f64, 0.0), (0.0, f.h as f64), (f.w as f64, f.h as f64)].map(|p| f.map.at(p));
    let b = corners.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p.0 * k), b[1].min(p.1 * k), b[2].max(p.0 * k), b[3].max(p.1 * k)]);
    let m = 6.0;
    let cut = |v: f64, n: usize| v.clamp(0.0, n as f64) as usize;
    let (x0, y0, x1, y1) = (cut((b[0] - m).floor(), lw - 1), cut((b[1] - m).floor(), lh - 1), cut((b[2] + m).ceil(), lw), cut((b[3] + m).ceil(), lh));
    let mut out = vec![0u8; f.w * f.h * 4];
    if x1 <= x0 || y1 <= y0 { for p in out.chunks_exact_mut(4) { p.copy_from_slice(&f.outside); } return Ok(out); }
    let mut patches = if f.before { vec![] } else { s.patches(r)? };
    patches.retain(|p| p.meets(level, [x0, y0, x1, y1]));
    let own;
    let fine = !f.before && level < 2 && (r.adjust[NOISE] > 0.0 || r.adjust[SHARPNESS] > 0.0);
    // Straight from memory when nothing has to be done to it first.
    let g = if level >= s.base && !fine && patches.is_empty() { let l = &s.levels[(level - s.base).min(s.levels.len() - 1)]; Cut { w: x1 - x0, h: y1 - y0, stride: l.w, px: &l.px[(y0 * l.w + x0) * 4..] } } else {
        let mut i = s.piece(level, [x0, y0, x1 - x0, y1 - y0], &patches)?;
        if fine { detail(&mut i, r, level); }
        own = i;
        Cut { w: own.w, h: own.h, stride: own.w, px: &own.px }
    };
    let map = M3::shift(-(x0 as f64), -(y0 as f64)).after(&M3::scale(k, k)).after(&f.map);
    let (iw, ih) = ((s.w as f64 * k - x0 as f64) as f32, (s.h as f64 * k - y0 as f64) as f32);
    let (ix, iy) = (-(x0 as f32), -(y0 as f32));
    // Every pixel hits the middle of one original pixel, or so large that single pixels should be seen.
    let exact = (per - k.recip()).abs() < 1e-9 && r.square() && { let p = map.at((0.5, 0.5)); (p.0 - 0.5 - (p.0 - 0.5).round()).abs() < 1e-4 && (p.1 - 0.5 - (p.1 - 0.5).round()).abs() < 1e-4 };
    let nearest = exact || per < 0.2501;
    let inside = r.square() && r.fill.is_none() && f.outside == [0; 4] && corners.iter().all(|p| p.0 > -0.01 && p.1 > -0.01 && p.0 < s.w as f64 + 0.01 && p.1 < s.h as f64 + 0.01);
    let plain = t.plain || f.before;
    let (glowing, placed) = (!plain && t.needs_glow(), !plain && t.needs_place());
    each_row(&mut out, f.w * 4, &|y, row| {
        let a = &map.0;
        let (px, py, pw) = (a[1] * (y as f64 + 0.5) + a[2], a[4] * (y as f64 + 0.5) + a[5], a[7] * (y as f64 + 0.5) + a[8]);
        for (x, o) in row.chunks_exact_mut(4).enumerate() {
            let xx = x as f64 + 0.5;
            let w = a[6] * xx + pw;
            if w <= 0.0 { o.copy_from_slice(&f.outside); continue; }
            let (u, v) = (((a[0] * xx + px) / w) as f32, ((a[3] * xx + py) / w) as f32);
            // How far inside the picture, at most one pixel: makes turned edges smooth.
            let cover = if inside { 1.0 } else { let d = (u - ix).min(v - iy).min(iw - u).min(ih - v) * (k as f32).recip() / per as f32; (d + 0.5).clamp(0.0, 1.0) };
            if cover <= 0.0 { o.copy_from_slice(&f.outside); continue; }
            let c = if nearest { let i = (u.max(0.0) as usize).min(g.w - 1); let j = (v.max(0.0) as usize).min(g.h - 1); let p = &g.px[(j * g.stride + i) * 4..][..4]; [p[0] as f32, p[1] as f32, p[2] as f32, p[3] as f32] } else if f.quick { linear(&g, u, v, s.alpha) } else { cubic(&g, u, v, s.alpha) };
            let mut rgb = [c[0], c[1], c[2]];
            if !plain {
                let far = if placed { let q = f.place.at((xx, y as f64 + 0.5)); ((q.0 * q.0 + q.1 * q.1) / 2.0).sqrt() as f32 } else { 0.0 };
                let glow = if glowing { let (su, sv) = ((u + x0 as f32) / lw as f32, (v + y0 as f32) / lh as f32); s.glow.at(su, sv) } else { 0.0 };
                rgb = t.apply(rgb.map(|v| v / 255.0), glow, far).map(|v| v * 255.0);
            }
            for i in 0..3 { o[i] = (rgb[i] + 0.5).clamp(0.0, 255.0) as u8; }
            o[3] = (c[3] + 0.5).clamp(0.0, 255.0) as u8;
            if cover < 1.0 { over(o, f.outside, cover); }
        }
    });
    Ok(out)
}
/// `p` with so much coverage above `q`.
fn over(p: &mut [u8], q: [u8; 4], cover: f32) {
    let (a, b) = (p[3] as f32 / 255.0 * cover, q[3] as f32 / 255.0);
    let t = a + b * (1.0 - a);
    if t <= 0.0 { p.fill(0); return; }
    for i in 0..3 { p[i] = ((p[i] as f32 * a + q[i] as f32 * b * (1.0 - a)) / t + 0.5) as u8; }
    p[3] = (t * 255.0 + 0.5) as u8;
}
struct Cut<'a> { w: usize, h: usize, stride: usize, px: &'a [u8] }
#[inline]
fn cut<'a>(g: &Cut<'a>, x: isize, y: isize) -> &'a [u8] { let (x, y) = (x.clamp(0, g.w as isize - 1) as usize, y.clamp(0, g.h as isize - 1) as usize); &g.px[(y * g.stride + x) * 4..][..4] }
#[inline]
fn at(g: &Img, x: isize, y: isize) -> &[u8] { let (x, y) = (x.clamp(0, g.w as isize - 1) as usize, y.clamp(0, g.h as isize - 1) as usize); &g.px[(y * g.w + x) * 4..][..4] }
#[inline]
fn gather<const N: usize>(g: &Cut, x: isize, y: isize, wx: [f32; N], wy: [f32; N], alpha: bool) -> [f32; 4] {
    let mut s = [0f32; 4];
    // Almost everywhere: no edge near, nothing see-through.
    if !alpha && x >= 0 && y >= 0 && x as usize + N <= g.w && y as usize + N <= g.h {
        for j in 0..N {
            let row = &g.px[((y as usize + j) * g.stride + x as usize) * 4..][..N * 4];
            let mut t = [0f32; 3];
            for i in 0..N { for c in 0..3 { t[c] += row[i * 4 + c] as f32 * wx[i]; } }
            for c in 0..3 { s[c] += t[c] * wy[j]; }
        }
        s[3] = 255.0;
        return s;
    }
    for j in 0..N { for i in 0..N {
        let (p, w) = (cut(g, x + i as isize, y + j as isize), wx[i] * wy[j]);
        let k = if alpha { w * p[3] as f32 / 255.0 } else { w };
        s[0] += p[0] as f32 * k; s[1] += p[1] as f32 * k; s[2] += p[2] as f32 * k; s[3] += p[3] as f32 * w;
    } }
    if alpha { let a = s[3] / 255.0; if a <= 1e-3 { return [0.0; 4]; } for c in &mut s[..3] { *c /= a; } }
    s
}
#[inline]
fn linear(g: &Cut, u: f32, v: f32, alpha: bool) -> [f32; 4] { let (x, y) = ((u - 0.5).floor(), (v - 0.5).floor()); let (a, b) = (u - 0.5 - x, v - 0.5 - y); gather(g, x as isize, y as isize, [1.0 - a, a], [1.0 - b, b], alpha) }
#[inline]
fn cubic(g: &Cut, u: f32, v: f32, alpha: bool) -> [f32; 4] {
    let w = |t: f32| { let (t2, t3) = (t * t, t * t * t); [-0.5 * t + t2 - 0.5 * t3, 1.0 - 2.5 * t2 + 1.5 * t3, 0.5 * t + 2.0 * t2 - 1.5 * t3, -0.5 * t2 + 0.5 * t3] };
    let (x, y) = ((u - 0.5).floor(), (v - 0.5).floor());
    gather(g, x as isize - 1, y as isize - 1, w(u - 0.5 - x), w(v - 0.5 - y), alpha)
}

/// Noise and sharpness, in pixels of the original. Seen from further away there is nothing left to do.
fn detail(g: &mut Img, r: &Recipe, level: usize) {
    let far = match level { 0 => 1.0, 1 => 0.45, _ => return };
    let (noise, sharp) = (r.adjust[NOISE] / 100.0 * far, r.adjust[SHARPNESS] / 100.0 * far);
    if noise > 0.0 {
        let s = std::mem::take(&mut g.px);
        let src = Img { w: g.w, h: g.h, px: s };
        let mut o = src.px.clone();
        // Colour specks go first, brightness keeps its edges.
        let (ty, tc) = (2.0 + 16.0 * noise, 4.0 + 34.0 * noise);
        each_row(&mut o, g.w * 4, &|y, row| for (x, p) in row.chunks_exact_mut(4).enumerate() {
            let yc = |q: &[u8]| { let l = q[0] as f32 * 0.2126 + q[1] as f32 * 0.7152 + q[2] as f32 * 0.0722; (l, q[0] as f32 - l, q[2] as f32 - l) };
            let c = yc(p);
            let (mut a, mut wa, mut cr, mut cb, mut wc) = (0f32, 0f32, 0f32, 0f32, 0f32);
            for j in -2..=2isize { for i in -2..=2isize {
                let q = yc(at(&src, x as isize + i, y as isize + j));
                let near = 1.0 / (1.0 + 0.35 * (i * i + j * j) as f32);
                let (dy, dc) = ((q.0 - c.0) / ty, ((q.1 - c.1).abs() + (q.2 - c.2).abs()) / (2.0 * tc));
                let w = near / (1.0 + dy * dy * dy * dy);
                a += q.0 * w; wa += w;
                let dl = (q.0 - c.0) / (ty * 1.6);
                let w = near / ((1.0 + dc * dc * dc * dc) * (1.0 + dl * dl * dl * dl));
                cr += q.1 * w; cb += q.2 * w; wc += w;
            } }
            let (l, cr, cb) = (c.0 + (a / wa - c.0) * noise.min(1.0).sqrt(), cr / wc, cb / wc);
            let k = noise.min(1.0).sqrt();
            let (cr, cb) = (c.1 + (cr - c.1) * k, c.2 + (cb - c.2) * k);
            let (rr, bb) = (l + cr, l + cb);
            let gg = (l - rr * 0.2126 - bb * 0.0722) / 0.7152;
            for (d, v) in p.iter_mut().zip([rr, gg, bb]) { *d = (v + 0.5).clamp(0.0, 255.0) as u8; }
        });
        g.px = o;
    }
    if sharp > 0.0 {
        let y: Vec<f32> = g.px.chunks_exact(4).map(|p| p[0] as f32 * 0.2126 + p[1] as f32 * 0.7152 + p[2] as f32 * 0.0722).collect();
        let (w, h) = (g.w as isize, g.h as isize);
        let l = |x: isize, j: isize| y[(j.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize];
        each_row(&mut g.px, g.w * 4, &|j, row| for (i, p) in row.chunks_exact_mut(4).enumerate() {
            let (i, j) = (i as isize, j as isize);
            let c = l(i, j);
            let n = [l(i - 1, j), l(i + 1, j), l(i, j - 1), l(i, j + 1), l(i - 1, j - 1), l(i + 1, j - 1), l(i - 1, j + 1), l(i + 1, j + 1)];
            let soft = (c * 4.0 + (n[0] + n[1] + n[2] + n[3]) * 2.0 + n[4] + n[5] + n[6] + n[7]) / 16.0;
            let d = c - soft;
            // Flat areas hold only noise, so they are left alone. Edges never get a bright or dark line of their own.
            let d = d * (d.abs() / (d.abs() + 1.5)) * sharp * 2.6;
            let (lo, hi) = n.iter().fold((c, c), |m, v| (m.0.min(*v), m.1.max(*v)));
            let v = (c + d).clamp(lo - 6.0, hi + 6.0) - c;
            for q in &mut p[..3] { *q = (*q as f32 + v + 0.5).clamp(0.0, 255.0) as u8; }
        });
    }
}

#[cfg(test)]
pub(crate) fn tests_src(w: usize, h: usize, px: Vec<u8>) -> Src {
    let d = crate::pyramid::Doc::new(Box::new(crate::pyramid::MemPicture { w, h, px, alpha: false }));
    d.set_ready();
    Src::open(Arc::new(Opened::new(d, crate::decode::Kind::Png, 0)), 1, &AtomicBool::new(false)).unwrap()
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::Kind;
    use crate::pyramid::{Doc, MemPicture};
    fn picture(w: usize, h: usize, f: impl Fn(usize, usize) -> [u8; 4], ori: u8) -> Src {
        let px: Vec<u8> = (0..w * h).flat_map(|i| f(i % w, i / w)).collect();
        let alpha = px.chunks(4).any(|p| p[3] < 255);
        let d = Doc::new(Box::new(MemPicture { w, h, px, alpha }));
        d.set_ready();
        Src::open(Arc::new(Opened::new(d, Kind::Png, 0)), ori, &AtomicBool::new(false)).unwrap()
    }
    fn marked(x: usize, y: usize) -> [u8; 4] { [(x * 7 % 251) as u8, (y * 11 % 253) as u8, ((x * 3 + y * 5) % 255) as u8, 255] }
    fn all(s: &Src, r: &Recipe) -> (Vec<u8>, usize, usize) { let (w, h) = r.cropped(s.w as f64, s.h as f64); (render(s, r, &Tone::new(r), &Frame::result(s, r, 0.0, 0.0, w, h, 1.0)).unwrap(), w, h) }
    #[test]
    fn crops_turns_and_mirrors_are_exact() {
        for ori in [1u8, 6, 3, 8] {
            let s = picture(301, 200, marked, ori);
            let whole = |x: usize, y: usize| { let (a, b) = crate::orient::source(ori, 301, 200, x, y); marked(a, b) };
            let mut r = Recipe::default();
            let (px, w, h) = all(&s, &r);
            assert_eq!((w, h), (s.w, s.h));
            for (i, p) in px.chunks(4).enumerate() { assert_eq!(p, whole(i % w, i / w)); }
            r.crop = Some(Crop { x: -20.0, y: 13.0, w: 101.0, h: 57.0 });
            r.turn_right();
            r.flip_sideways();
            let (px, w, h) = all(&s, &r);
            assert_eq!((w, h), (57, 101));
            let m = r.to_source(s.w as f64, s.h as f64);
            for (i, p) in px.chunks(4).enumerate() { let q = m.at(((i % w) as f64 + 0.5, (i / w) as f64 + 0.5)); assert_eq!(p, whole(q.0 as usize, q.1 as usize), "{i}"); }
            // A part of the result is the same as that part of the whole result.
            let part = render(&s, &r, &Tone::new(&r), &Frame::result(&s, &r, 11.0, 30.0, 20, 25, 1.0)).unwrap();
            for y in 0..25 { assert_eq!(part[y * 80..][..80], px[((y + 30) * w + 11) * 4..][..80]); }
        }
    }
    #[test]
    fn an_angle_keeps_shapes_and_corners() {
        // A white dot far from the middle lands where the mathematics says.
        let s = picture(400, 300, |x, y| if (x as f64 - 300.0).hypot(y as f64 - 80.0) < 6.0 { [255; 4] } else { [20, 30, 40, 255] }, 1);
        let r = Recipe { angle: 12.5, ..Default::default() };
        let (px, w, h) = all(&s, &r);
        assert!(px.chunks(4).all(|p| p[3] == 255));
        let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
        for (i, p) in px.chunks(4).enumerate() { let v = (p[0] as f64 - 20.0).max(0.0); if v > 30.0 { sx += v * ((i % w) as f64 + 0.5); sy += v * ((i / w) as f64 + 0.5); n += v; } }
        let q = r.to_source(400.0, 300.0).inverse().at((300.5, 80.5));
        assert!((sx / n - q.0).abs() < 0.1 && (sy / n - q.1).abs() < 0.1, "{} {} {q:?} {w}x{h}", sx / n, sy / n);
        // Filled corners have the colour, and the picture inside is complete.
        let r = Recipe { fill: Some([255, 0, 0, 255]), ..r };
        let (px, w, _) = all(&s, &r);
        assert_eq!(&px[..4], [255, 0, 0, 255]);
        assert!(px[(w * 4 * 150)..][..w * 4].chunks(4).any(|p| p[0] < 30));
    }
    #[test]
    fn smaller_views_show_the_same_thing() {
        let s = picture(2000, 1500, |x, y| { let v = (128.0 + 100.0 * (x as f64 / 300.0).sin() * (y as f64 / 200.0).cos()) as u8; [v, 255 - v, 90, 255] }, 1);
        let mut r = Recipe { angle: 3.0, ..Default::default() };
        r.adjust[SHADOWS] = 60.0; r.adjust[CLARITY] = 40.0; r.adjust[VIGNETTE] = -50.0; r.adjust[EXPOSURE] = 20.0;
        let (full, w, h) = all(&s, &r);
        let t = Tone::new(&r);
        for (k, quick) in [(0.5, false), (0.23, false), (0.11, true)] {
            let (nw, nh) = ((w as f64 * k) as usize, (h as f64 * k) as usize);
            let mut f = Frame::result(&s, &r, 0.0, 0.0, nw, nh, k);
            f.quick = quick;
            let small = render(&s, &r, &t, &f).unwrap();
            let mut worst = 0;
            for y in (5..nh - 5).step_by(7) { for x in (5..nw - 5).step_by(7) { let i = (((y as f64 + 0.5) / k) as usize * w + ((x as f64 + 0.5) / k) as usize) * 4; for c in 0..3 { worst = worst.max(small[(y * nw + x) * 4 + c].abs_diff(full[i + c])); } } }
            assert!(worst <= 6, "at {k}: {worst}");
        }
    }
    #[test]
    fn see_through_edges_do_not_bleed() {
        let s = picture(64, 64, |x, _| if x < 32 { [200, 10, 10, 255] } else { [0, 255, 0, 0] }, 1);
        let r = Recipe { angle: 10.0, ..Default::default() };
        for p in all(&s, &r).0.chunks(4) { if p[3] > 8 { assert!(p[1] < 30 && p[0] > 180, "{p:?}"); } }
    }
    #[test]
    fn noise_goes_and_edges_stay() {
        let n = |x: usize, y: usize| ((x * 7919 + y * 104729) ^ (x * y * 31)) % 21;
        let s = picture(200, 120, |x, y| { let b = if x < 100 { 60 } else { 180 }; [(b + n(x, y)) as u8, (b + n(y, x)) as u8, (b + n(x + 9, y)) as u8, 255] }, 1);
        let spread = |px: &[u8], x0: usize| { let v: Vec<f64> = (20..100).flat_map(|y| (x0..x0 + 60).map(move |x| (y * 200 + x) * 4)).map(|i| px[i] as f64).collect(); let m = v.iter().sum::<f64>() / v.len() as f64; (v.iter().map(|a| (a - m).powi(2)).sum::<f64>() / v.len() as f64).sqrt() };
        let mut r = Recipe::default();
        let a = all(&s, &r).0;
        r.adjust[NOISE] = 80.0;
        let b = all(&s, &r).0;
        assert!(spread(&b, 20) < spread(&a, 20) * 0.55, "{} {}", spread(&b, 20), spread(&a, 20));
        let step = |px: &[u8]| px[(60 * 200 + 102) * 4] as i32 - px[(60 * 200 + 97) * 4] as i32;
        assert!(step(&b) > 95, "{}", step(&b));
        r.adjust[NOISE] = 0.0; r.adjust[SHARPNESS] = 100.0;
        let c = all(&picture(64, 64, |x, _| { let v = [50, 50, 80, 120, 150, 150][(x.saturating_sub(30)).min(5)]; [v, v, v, 255] }, 1), &r).0;
        let v: Vec<u8> = c[64 * 4 * 30..].chunks(4).take(64).map(|p| p[0]).collect();
        assert!(v[32] < 80 && v[33] > 120 && v.iter().all(|x| (43..=157).contains(x)), "{:?}", &v[28..38]);
    }
}
