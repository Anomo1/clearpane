//! Repairs: takes spots away, copies one place to another, makes red eyes dark.
use crate::render::{Img, Patch, Src};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Cure { Spot, Clone, Eye }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fix {
    pub cure: Cure,
    /// where the brush went, in pixels of the original
    pub pts: Vec<(f64, f64)>,
    pub r: f64,
    /// Clone: from here to the place that is copied
    pub from: (f64, f64),
}
/// More than this is no spot any more.
pub const MOST: usize = 40_000_000;

impl Fix {
    /// The part of the original that is touched: left, top, right, bottom. None when it lies outside.
    pub fn area(&self, w: usize, h: usize) -> Option<[usize; 4]> {
        let b = self.pts.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)]);
        let r = self.r + 1.0;
        let c = |v: f64, n: usize| v.clamp(0.0, n as f64) as usize;
        let a = [c((b[0] - r).floor(), w), c((b[1] - r).floor(), h), c((b[2] + r).ceil(), w), c((b[3] + r).ceil(), h)];
        (a[2] > a[0] && a[3] > a[1]).then_some(a)
    }
    /// How much the brush touched each pixel of a rectangle, soft at the edge.
    fn mask(&self, x0: usize, y0: usize, w: usize, h: usize, soft: f64) -> Vec<f32> {
        let mut m = vec![0f32; w * h];
        let (r, inner) = (self.r, self.r * (1.0 - soft));
        let n = self.pts.len();
        for i in 0..n.max(2) - 1 {
            let (a, b) = (self.pts[i], self.pts[(i + 1).min(n - 1)]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let l = dx * dx + dy * dy;
            let at = |v: f64, o: usize, n: usize| (v - o as f64).clamp(0.0, n as f64) as usize;
            let (ya, yb, xa, xb) = (at(a.1.min(b.1) - r - 1.0, y0, h), at(a.1.max(b.1) + r + 2.0, y0, h), at(a.0.min(b.0) - r - 1.0, x0, w), at(a.0.max(b.0) + r + 2.0, x0, w));
            for y in ya..yb { for x in xa..xb {
                let (px, py) = (x as f64 + x0 as f64 + 0.5, y as f64 + y0 as f64 + 0.5);
                let t = if l > 0.0 { (((px - a.0) * dx + (py - a.1) * dy) / l).clamp(0.0, 1.0) } else { 0.0 };
                let d = (px - a.0 - t * dx).hypot(py - a.1 - t * dy);
                let v = ((r - d) / (r - inner).max(1.0) + if r < 1.0 { 0.5 } else { 0.0 }).clamp(0.0, 1.0) as f32;
                let q = &mut m[y * w + x];
                *q = q.max(v * v * (3.0 - 2.0 * v));
            } }
        }
        m
    }
}

/// The pixels that repair the place. `done`: everything that was repaired before.
pub fn patch(s: &Src, done: &[Patch], f: &Fix) -> Result<Patch, String> {
    let none = Patch { x: 0, y: 0, w: 0, h: 0, px: Arc::new(vec![]) };
    if f.pts.is_empty() { return Ok(none); }
    let Some([x0, y0, x1, y1]) = f.area(s.w, s.h) else { return Ok(none) };
    if (x1 - x0) * (y1 - y0) > MOST { return Err("This place is too large to repair. Zoom in and use a smaller brush.".into()); }
    match f.cure { Cure::Eye => eye(s, done, f, [x0, y0, x1, y1]), Cure::Clone => copy(s, done, f, [x0, y0, x1, y1]), Cure::Spot => spot(s, done, f, [x0, y0, x1, y1]) }
}
fn eye(s: &Src, done: &[Patch], f: &Fix, [x0, y0, x1, y1]: [usize; 4]) -> Result<Patch, String> {
    let (w, h) = (x1 - x0, y1 - y0);
    let mut g = s.piece(0, [x0, y0, w, h], done)?;
    let m = f.mask(x0, y0, w, h, 0.25);
    for (p, m) in g.px.chunks_exact_mut(4).zip(&m) {
        let (r, o) = (p[0] as f32, (p[1] as f32 + p[2] as f32) / 2.0);
        // Skin is at most about half redder than the other colours, a red pupil more than twice.
        let k = ((r / o.max(8.0) - 1.6) / 0.5).clamp(0.0, 1.0) * ((r - 50.0) / 30.0).clamp(0.0, 1.0);
        let v = o * 0.85;
        // A little of the pupil's own drawing stays.
        (p[0], p[1], p[2]) = (v as u8, (v * 0.5 + p[1] as f32 * 0.425) as u8, (v * 0.5 + p[2] as f32 * 0.425) as u8);
        p[3] = (k * m * 255.0 + 0.5) as u8;
    }
    Ok(Patch { x: x0, y: y0, w, h, px: Arc::new(g.px) })
}
fn copy(s: &Src, done: &[Patch], f: &Fix, [x0, y0, x1, y1]: [usize; 4]) -> Result<Patch, String> {
    let (dx, dy) = (f.from.0.round() as i64, f.from.1.round() as i64);
    // Only where there is something to copy.
    let lo = |a: usize, d: i64| (a as i64).max(-d).max(0) as usize;
    let hi = |b: usize, d: i64, n: usize| (b as i64).min(n as i64 - d).max(0) as usize;
    let (x0, y0, x1, y1) = (lo(x0, dx), lo(y0, dy), hi(x1, dx, s.w), hi(y1, dy, s.h));
    if x1 <= x0 || y1 <= y0 { return Ok(Patch { x: 0, y: 0, w: 0, h: 0, px: Arc::new(vec![]) }); }
    let (w, h) = (x1 - x0, y1 - y0);
    let mut g = s.piece(0, [(x0 as i64 + dx) as usize, (y0 as i64 + dy) as usize, w, h], done)?;
    for (p, m) in g.px.chunks_exact_mut(4).zip(f.mask(x0, y0, w, h, 0.3)) { p[3] = (p[3] as f32 * m + 0.5) as u8; }
    Ok(Patch { x: x0, y: y0, w, h, px: Arc::new(g.px) })
}
/// Finds a similar place nearby, copies its texture and bends its brightness and colour so that it fits at the edge.
fn spot(s: &Src, done: &[Patch], f: &Fix, a: [usize; 4]) -> Result<Patch, String> {
    let m = (f.r * 0.35).clamp(4.0, 400.0) as usize;
    let (x0, y0, x1, y1) = (a[0].saturating_sub(m), a[1].saturating_sub(m), (a[2] + m).min(s.w), (a[3] + m).min(s.h));
    let (w, h) = (x1 - x0, y1 - y0);
    let to = s.piece(0, [x0, y0, w, h], done)?;
    let mask = f.mask(x0, y0, w, h, 0.2);
    let from = match look(s, done, f, [x0, y0, w, h])? { Some((dx, dy)) => Some(s.piece(0, [(x0 as i64 + dx) as usize, (y0 as i64 + dy) as usize, w, h], done)?), None => None };
    let bend = membrane(&to, from.as_ref(), &mask);
    let mut px = vec![0u8; w * h * 4];
    crate::open::each_row(&mut px, w * 4, &|y, row| for (x, p) in row.chunks_exact_mut(4).enumerate() {
        let i = y * w + x;
        if mask[i] <= 0.0 { continue; }
        let b = bend.at(x, y);
        for c in 0..3 { p[c] = (from.as_ref().map_or(0.0, |g| g.px[i * 4 + c] as f32) + b[c] + 0.5).clamp(0.0, 255.0) as u8; }
        p[3] = (mask[i] * 255.0 + 0.5) as u8;
    });
    Ok(Patch { x: x0, y: y0, w, h, px: Arc::new(px) })
}
/// The way to the place nearby whose surroundings look most alike. Compared at a small size, so a large spot takes no longer than a small one.
fn look(s: &Src, done: &[Patch], f: &Fix, [x0, y0, w, h]: [usize; 4]) -> Result<Option<(i64, i64)>, String> {
    let mut level = 0;
    while (w.max(h) >> level) > 72 && level < s.last() { level += 1; }
    let k = 1usize << level;
    let (lw, lh) = s.level_size(level);
    let (cw, ch) = ((w / k).max(1), (h / k).max(1));
    let (cx, cy) = (x0 / k, y0 / k);
    // Everything that could be copied from.
    let reach = cw.max(ch) * 3 + 8;
    let (ax, ay, bx, by) = (cx.saturating_sub(reach), cy.saturating_sub(reach), (cx + cw + reach).min(lw), (cy + ch + reach).min(lh));
    let g = s.piece(level, [ax, ay, bx - ax, by - ay], done)?;
    let small = Fix { pts: f.pts.iter().map(|p| (p.0 / k as f64, p.1 / k as f64)).collect(), r: f.r / k as f64 + 0.7, ..f.clone() };
    let mask = small.mask(cx, cy, cw, ch, 0.0);
    let at = |x: usize, y: usize| &g.px[((y - ay) * g.w + x - ax) * 4..][..3];
    let ring: Vec<(usize, usize)> = (0..cw * ch).filter(|i| mask[*i] == 0.0).map(|i| (i % cw, i / cw)).filter(|p| cx + p.0 < bx && cy + p.1 < by).collect();
    let core: Vec<(usize, usize)> = (0..cw * ch).filter(|i| mask[*i] > 0.0).map(|i| (i % cw, i / cw)).collect();
    if ring.len() < 8 { return Ok(None); }
    let mean = |v: &[(usize, usize)], ox: usize, oy: usize| { let mut m = [0f32; 3]; for p in v { let q = at(ox + p.0, oy + p.1); for c in 0..3 { m[c] += q[c] as f32; } } m.map(|x| x / v.len().max(1) as f32) };
    let rough = |v: &[(usize, usize)], ox: usize, oy: usize, m: [f32; 3]| v.iter().map(|p| { let q = at(ox + p.0, oy + p.1); (0..3).map(|c| (q[c] as f32 - m[c]).powi(2)).sum::<f32>() }).sum::<f32>() / v.len().max(1) as f32;
    let here = mean(&ring, cx, cy);
    let calm = rough(&ring, cx, cy, here);
    // The most striking thing: the mean of the few pixels that stand out most.
    let loud = |v: &[(usize, usize)], ox: usize, oy: usize, m: [f32; 3]| { let mut d: Vec<f32> = v.iter().map(|p| { let q = at(ox + p.0, oy + p.1); (0..3).map(|c| (q[c] as f32 - m[c]).powi(2)).sum() }).collect(); d.sort_by(|a, b| b.total_cmp(a)); let n = (d.len() / 50).clamp(1, 24); d[..n.min(d.len())].iter().sum::<f32>() / n as f32 };
    let most = loud(&ring, cx, cy, here);
    let mut best: Option<(f32, i64, i64)> = None;
    for i in 0..32 {
        let (sn, cs) = (i as f64 * std::f64::consts::TAU / 32.0).sin_cos();
        // As near as possible without touching the spot itself.
        let d = (cw as f64 / cs.abs().max(1e-6)).min(ch as f64 / sn.abs().max(1e-6)) + 1.0;
        for far in [1.0, 1.35, 1.8, 2.4] {
            let (dx, dy) = ((cs * d * far).round() as i64, (sn * d * far).round() as i64);
            let (ox, oy) = (cx as i64 + dx, cy as i64 + dy);
            if ox < ax as i64 || oy < ay as i64 || ox as usize + cw > bx || oy as usize + ch > by || (dx.unsigned_abs() as usize) < cw && (dy.unsigned_abs() as usize) < ch { continue; }
            let (ox, oy) = (ox as usize, oy as usize);
            let there = mean(&ring, ox, oy);
            let shift = [0, 1, 2].map(|c| there[c] - here[c]);
            // The edge has to continue, a different brightness can be bent, and nothing new may appear in the middle.
            let edge = ring.iter().map(|p| { let (a, b) = (at(cx + p.0, cy + p.1), at(ox + p.0, oy + p.1)); (0..3).map(|c| (b[c] as f32 - a[c] as f32 - shift[c]).powi(2)).sum::<f32>() }).sum::<f32>() / ring.len() as f32;
            let m = mean(&core, ox, oy);
            let busy = (rough(&core, ox, oy, m) - calm).max(0.0) + (loud(&core, ox, oy, m) - most * 0.6).max(0.0) * 0.5;
            let score = edge + busy * 0.7 + shift.iter().map(|v| v * v).sum::<f32>() * 0.08 + far as f32;
            if best.is_none_or(|b| score < b.0) { best = Some((score, dx * k as i64, dy * k as i64)); }
        }
    }
    // At a coarse size the last block can reach over the edge.
    Ok(best.map(|b| (b.1.clamp(-(x0 as i64), (s.w - x0 - w) as i64), b.2.clamp(-(y0 as i64), (s.h - y0 - h) as i64))))
}
/// A smooth sheet, held at the edge of the spot by the difference between both places.
struct Sheet { w: usize, h: usize, k: usize, v: Vec<[f32; 3]> }
impl Sheet {
    fn at(&self, x: usize, y: usize) -> [f32; 3] {
        let (fx, fy) = (((x as f32 + 0.5) / self.k as f32 - 0.5).clamp(0.0, self.w as f32 - 1.0), ((y as f32 + 0.5) / self.k as f32 - 0.5).clamp(0.0, self.h as f32 - 1.0));
        let (i, j) = (fx as usize, fy as usize);
        let (a, b) = (fx - i as f32, fy - j as f32);
        let g = |i: usize, j: usize| self.v[j.min(self.h - 1) * self.w + i.min(self.w - 1)];
        let (p, q, r, s) = (g(i, j), g(i + 1, j), g(i, j + 1), g(i + 1, j + 1));
        [0, 1, 2].map(|c| (p[c] * (1.0 - a) + q[c] * a) * (1.0 - b) + (r[c] * (1.0 - a) + s[c] * a) * b)
    }
}
fn membrane(to: &Img, from: Option<&Img>, mask: &[f32]) -> Sheet {
    let k = to.w.max(to.h).div_ceil(96).max(1);
    let (w, h) = (to.w.div_ceil(k), to.h.div_ceil(k));
    let (mut v, mut n) = (vec![[0f32; 3]; w * h], vec![0f32; w * h]);
    for y in 0..to.h { for x in 0..to.w {
        let i = y * to.w + x;
        if mask[i] > 0.0 { continue; }
        let j = y / k * w + x / k;
        for c in 0..3 { v[j][c] += to.px[i * 4 + c] as f32 - from.map_or(0.0, |g| g.px[i * 4 + c] as f32); }
        n[j] += 1.0;
    } }
    let mut mean = [0f32; 3];
    let all: f32 = n.iter().sum();
    if all > 0.0 { for c in 0..3 { mean[c] = v.iter().map(|v| v[c]).sum::<f32>() / all; } }
    let fixed: Vec<bool> = n.iter().map(|n| *n > 0.0).collect();
    for i in 0..w * h { if fixed[i] { for c in 0..3 { v[i][c] /= n[i]; } } else { v[i] = mean; } }
    // Single noisy pixels must not pull at the sheet.
    let raw = v.clone();
    for y in 0..h { for x in 0..w { if fixed[y * w + x] {
        let (mut s, mut n) = ([0f32; 3], 0f32);
        for j in y.saturating_sub(1)..(y + 2).min(h) { for i in x.saturating_sub(1)..(x + 2).min(w) { if fixed[j * w + i] { for c in 0..3 { s[c] += raw[j * w + i][c]; } n += 1.0; } } }
        v[y * w + x] = s.map(|s| s / n);
    } } }
    for _ in 0..260 { for y in 0..h { for x in 0..w {
        let i = y * w + x;
        if fixed[i] { continue; }
        let g = |i: usize| v[i];
        let (a, b, c, d) = (g(if x > 0 { i - 1 } else { i }), g(if x + 1 < w { i + 1 } else { i }), g(if y > 0 { i - w } else { i }), g(if y + 1 < h { i + w } else { i }));
        for q in 0..3 { let t = (a[q] + b[q] + c[q] + d[q]) / 4.0; v[i][q] += (t - v[i][q]) * 1.85; }
    } } }
    Sheet { w, h, k, v }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::Recipe;
    use crate::render::{render, Frame};
    use crate::tone::Tone;
    /// A soft slope with grain. `spoil` puts something on it.
    fn scene(w: usize, h: usize, spoil: impl Fn(usize, usize) -> Option<[u8; 3]>) -> Src {
        let px: Vec<u8> = (0..w * h).flat_map(|i| { let (x, y) = (i % w, i / w); let n = ((i * 7919) ^ (i / 7)) % 9; let b = (70 + x * 90 / w + y * 40 / h + n) as u8; let p = spoil(x, y).unwrap_or([b, b.saturating_add(10), b / 2 + 60]); [p[0], p[1], p[2], 255] }).collect();
        crate::render::tests_src(w, h, px)
    }
    fn all(s: &Src, r: &Recipe) -> Vec<u8> { render(s, r, &Tone::new(r), &Frame::result(s, r, 0.0, 0.0, s.w, s.h, 1.0)).unwrap() }
    fn worst(a: &[u8], b: &[u8]) -> u8 { a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap() }
    #[test]
    fn spots_go_away() {
        let clean = scene(400, 300, |_, _| None);
        let want = all(&clean, &Recipe::default());
        for (cx, cy, r) in [(200usize, 150usize, 9usize), (12, 10, 7), (390, 290, 9), (200, 150, 40)] {
            let s = scene(400, 300, |x, y| (x.abs_diff(cx).pow(2) + y.abs_diff(cy).pow(2) < r * r).then_some([240, 20, 20]));
            let x = Recipe { fixes: vec![Fix { cure: Cure::Spot, pts: vec![(cx as f64 + 0.5, cy as f64 + 0.5)], r: r as f64 * 1.35 + 1.5, from: (0.0, 0.0) }], ..Default::default() };
            let out = all(&s, &x);
            assert!(worst(&out, &want) < 24, "{cx} {cy} {r}: {}", worst(&out, &want));
            // Undo is simply the recipe without it.
            assert!(worst(&all(&s, &Recipe::default()), &want) > 60);
            // A smaller preview shows the same repair.
            let f = Frame::result(&s, &x, 0.0, 0.0, 100, 75, 0.25);
            let p = render(&s, &x, &Tone::new(&x), &f).unwrap();
            assert!(p.chunks_exact(4).all(|p| p[0] < 225), "small");
        }
    }
    #[test]
    fn never_copies_something_striking() {
        // Bright dots all around, one of them is taken away: none of the others may take its place.
        let dots: Vec<(usize, usize)> = (0..40usize).map(|i| (20 + (i * 97) % 360, 20 + (i * 61) % 260)).filter(|d| d.0.abs_diff(200) + d.1.abs_diff(150) > 45).collect();
        let s = scene(400, 300, |x, y| (dots.iter().chain(&[(200, 150)]).any(|d| x.abs_diff(d.0).pow(2) + y.abs_diff(d.1).pow(2) < 20)).then_some([255, 250, 240]));
        let x = Recipe { fixes: vec![Fix { cure: Cure::Spot, pts: vec![(200.5, 150.5)], r: 16.0, from: (0.0, 0.0) }], ..Default::default() };
        let v = all(&s, &x);
        for y in 134..167 { for x in 184..217 { assert!(v[(y * 400 + x) * 4] < 190, "{x} {y}: {}", v[(y * 400 + x) * 4]); } }
    }
    #[test]
    fn copies_and_eyes() {
        let s = scene(300, 200, |x, y| if x / 20 == 3 && y / 20 == 4 { Some([10, 200, 30]) } else if x.abs_diff(200).pow(2) + y.abs_diff(100).pow(2) < 64 { Some([190, 40, 45]) } else { None });
        let o = all(&s, &Recipe::default());
        let at = |p: &[u8], x: usize, y: usize| [p[(y * 300 + x) * 4], p[(y * 300 + x) * 4 + 1], p[(y * 300 + x) * 4 + 2]];
        let r = Recipe { fixes: vec![Fix { cure: Cure::Clone, pts: vec![(150.0, 90.0), (152.0, 90.0)], r: 6.0, from: (-80.0, 0.0) }, Fix { cure: Cure::Eye, pts: vec![(200.0, 100.0)], r: 14.0, from: (0.0, 0.0) }], ..Default::default() };
        let v = all(&s, &r);
        assert_eq!(at(&v, 150, 90), [10, 200, 30]);
        assert_eq!(at(&v, 130, 90), at(&o, 130, 90));
        let e = at(&v, 200, 100);
        assert!(e.iter().all(|c| *c < 60) && e[0].abs_diff(e[1]) < 12, "{e:?}");
        assert_eq!(at(&v, 211, 100), at(&o, 211, 100));
        // Copying from outside of the picture does nothing there.
        let r = Recipe { fixes: vec![Fix { cure: Cure::Clone, pts: vec![(5.0, 5.0)], r: 4.0, from: (-40.0, 0.0) }], ..Default::default() };
        assert_eq!(all(&s, &r), o);
    }
}
