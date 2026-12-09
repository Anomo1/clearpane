//! Things people put on a picture: lines, arrows, boxes, words, numbers, and blocks that hide something.
//! Every point counts in pixels of the original, so marks stay where they belong when the picture is turned or cropped.
use crate::letters;
use crate::recipe::{Recipe, M3};
use crate::render::{render_photo, Frame, Src};
use crate::tone::Tone;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind { Pen, Marker, Arrow, Line, Box, Oval, Text, Number, Solid, Blur }
impl Kind {
    /// Has four corners.
    pub fn boxed(self) -> bool { matches!(self, Kind::Box | Kind::Oval | Kind::Solid | Kind::Blur) }
    /// Has a place and a size of its own.
    pub fn lettered(self) -> bool { matches!(self, Kind::Text | Kind::Number) }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub kind: Kind,
    /// sRGB
    pub color: [u8; 3],
    /// thickness of lines
    pub width: f64,
    /// Boxes: four corners in a row. Lines: their points. Text and numbers: the place, then one letter size to the right and one down.
    pub pts: Vec<(f64, f64)>,
    pub text: String,
}
type P = (f64, f64);
type Poly = Vec<P>;
enum Ink { Own, Other, Marker }

/// A line as one shape: boxes between the points, round at every point. All parts turn the same way, so they melt together.
fn stroke(p: &[P], w: f64, closed: bool) -> Vec<Poly> {
    let r = w / 2.0;
    let round = |c: P| (0..20).map(|i| { let a = i as f64 * std::f64::consts::TAU / 20.0; (c.0 + r * a.cos(), c.1 + r * a.sin()) }).collect::<Poly>();
    let mut o: Vec<Poly> = p.iter().map(|c| round(*c)).collect();
    let n = p.len();
    for i in 0..if closed { n } else { n.saturating_sub(1) } {
        let (a, b) = (p[i], p[(i + 1) % n]);
        let l = (b.0 - a.0).hypot(b.1 - a.1);
        if l < 1e-9 { continue; }
        let (nx, ny) = (-(b.1 - a.1) / l * r, (b.0 - a.0) / l * r);
        o.push(vec![(a.0 - nx, a.1 - ny), (b.0 - nx, b.1 - ny), (b.0 + nx, b.1 + ny), (a.0 + nx, a.1 + ny)]);
    }
    o
}
fn oval(c: &[P]) -> Poly {
    let m = ((c[0].0 + c[2].0) / 2.0, (c[0].1 + c[2].1) / 2.0);
    let (u, v) = (((c[1].0 - c[0].0) / 2.0, (c[1].1 - c[0].1) / 2.0), ((c[3].0 - c[0].0) / 2.0, (c[3].1 - c[0].1) / 2.0));
    (0..96).map(|i| { let (s, k) = (i as f64 * std::f64::consts::TAU / 96.0).sin_cos(); (m.0 + u.0 * k + v.0 * s, m.1 + u.1 * k + v.1 * s) }).collect()
}
impl Mark {
    fn whole(&self) -> bool { self.pts.len() >= if self.kind.boxed() { 4 } else if self.kind.lettered() { 3 } else { 1 } }
    /// From letter sizes to the original.
    pub fn letter(&self, x: f64, y: f64) -> P { let p = &self.pts; (p[0].0 + (p[1].0 - p[0].0) * x + (p[2].0 - p[0].0) * y, p[0].1 + (p[1].1 - p[0].1) * x + (p[2].1 - p[0].1) * y) }
    fn letters(&self, s: &str, dx: f64, dy: f64, k: f64) -> Vec<Poly> { letters::word(s).outline.iter().map(|c| c.iter().map(|p| self.letter(p.0 as f64 * k + dx, p.1 as f64 * k + dy)).collect()).collect() }
    /// `n`: which number this is, from 1.
    fn shapes(&self, n: usize) -> Vec<(Vec<Poly>, Ink)> {
        if !self.whole() { return vec![]; }
        let p = &self.pts;
        match self.kind {
            Kind::Pen | Kind::Line => vec![(stroke(p, self.width, false), Ink::Own)],
            Kind::Marker => vec![(stroke(p, self.width * 4.0, false), Ink::Marker)],
            Kind::Box => vec![(stroke(&p[..4], self.width, true), Ink::Own)],
            Kind::Oval => vec![(stroke(&oval(p), self.width, true), Ink::Own)],
            Kind::Solid | Kind::Blur => vec![(vec![p[..4].to_vec()], Ink::Own)],
            Kind::Arrow => {
                let (a, b) = (p[0], *p.last().unwrap());
                let l = (b.0 - a.0).hypot(b.1 - a.1);
                if l < 1e-6 { return vec![]; }
                let (ux, uy) = ((b.0 - a.0) / l, (b.1 - a.1) / l);
                // A short arrow gets a smaller head, never a head without a line.
                let h = (self.width * 4.6).min(l * 0.6);
                let s = h * 0.52;
                let c = (b.0 - ux * h, b.1 - uy * h);
                let head = vec![b, (c.0 - uy * s, c.1 + ux * s), (c.0 - uy * -s, c.1 + ux * -s)];
                let mut v = stroke(&[a, (b.0 - ux * h * 0.9, b.1 - uy * h * 0.9)], self.width.min(h * 0.4), false);
                v.push(right(head));
                vec![(v, Ink::Own)]
            }
            Kind::Text => vec![(self.letters(&self.text, 0.0, 0.0, 1.0), Ink::Own)],
            Kind::Number => {
                let (s, r) = (n.to_string(), 0.95);
                let w = letters::word(&s);
                let k = if s.len() > 2 { 0.8 } else { 1.0 };
                let disc = (0..64).map(|i| { let (a, b) = (i as f64 * std::f64::consts::TAU / 64.0).sin_cos(); self.letter(b * r, a * r) }).collect();
                vec![(vec![disc], Ink::Own), (self.letters(&s, -w.w as f64 * k / 2.0, -w.h as f64 * k / 2.0, k), Ink::Other)]
            }
        }
    }
    /// The corners of everything it covers, for frames and handles.
    pub fn corners(&self) -> Option<[P; 4]> {
        if !self.whole() { return None; }
        if self.kind.boxed() { return Some([self.pts[0], self.pts[1], self.pts[2], self.pts[3]]); }
        if self.kind == Kind::Text { let w = letters::word(&self.text); let (w, h) = (w.w.max(0.3) as f64, w.h as f64); return Some([self.letter(0.0, 0.0), self.letter(w, 0.0), self.letter(w, h), self.letter(0.0, h)]); }
        if self.kind == Kind::Number { return Some([(-0.95, -0.95), (0.95, -0.95), (0.95, 0.95), (-0.95, 0.95)].map(|p| self.letter(p.0, p.1))); }
        let w = self.width / 2.0 * if self.kind == Kind::Marker { 4.0 } else { 1.0 };
        let b = self.pts.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p.0 - w), b[1].min(p.1 - w), b[2].max(p.0 + w), b[3].max(p.1 + w)]);
        Some([(b[0], b[1]), (b[2], b[1]), (b[2], b[3]), (b[0], b[3])])
    }
    /// Is the mark under `p`, or not further than `near` away? `m` leads from the original to where `p` is measured.
    pub fn hit(&self, m: &M3, p: P, near: f64) -> bool {
        if matches!(self.kind, Kind::Text | Kind::Number) { return self.corners().is_some_and(|c| inside(&[c.iter().map(|c| m.at(*c)).collect()], p)); }
        self.shapes(1).iter().any(|(s, _)| { let s: Vec<Poly> = s.iter().map(|c| c.iter().map(|q| m.at(*q)).collect()).collect(); inside(&s, p) || s.iter().any(|c| (0..c.len()).any(|i| away(p, c[i], c[(i + 1) % c.len()]) < near)) })
    }
}
/// Turns the same way as the parts of a line.
fn right(mut p: Poly) -> Poly { if area(&p) < 0.0 { p.reverse(); } p }
fn area(p: &[P]) -> f64 { (0..p.len()).map(|i| { let (a, b) = (p[i], p[(i + 1) % p.len()]); a.0 * b.1 - b.0 * a.1 }).sum() }
fn away(p: P, a: P, b: P) -> f64 { let (dx, dy) = (b.0 - a.0, b.1 - a.1); let l = dx * dx + dy * dy; let t = if l > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l).clamp(0.0, 1.0) } else { 0.0 }; (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy) }
fn inside(s: &[Poly], p: P) -> bool {
    let mut n = 0;
    for c in s { for i in 0..c.len() { let (a, b) = (c[i], c[(i + 1) % c.len()]); if (a.1 <= p.1) != (b.1 <= p.1) && a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0) > p.0 { n += if b.1 > a.1 { 1 } else { -1 }; } } }
    n != 0
}

/// How much of each pixel the shapes cover, 0 to 1: left, top, width, height, values.
struct Cover { x: usize, y: usize, w: usize, h: usize, v: Vec<f32> }
const SUB: usize = 8;
fn cover(s: &[Poly], m: &M3, w: usize, h: usize) -> Option<Cover> {
    let s: Vec<Poly> = s.iter().map(|c| c.iter().map(|p| m.at(*p)).collect()).collect();
    let b = s.iter().flatten().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)]);
    let cut = |v: f64, n: usize| v.clamp(0.0, n as f64) as usize;
    let (x0, y0, x1, y1) = (cut(b[0].floor(), w), cut(b[1].floor(), h), cut(b[2].ceil(), w), cut(b[3].ceil(), h));
    if x1 <= x0 || y1 <= y0 { return None; }
    let (cw, ch) = (x1 - x0, y1 - y0);
    // Where each fine row crosses an edge, and in which direction.
    let mut rows: Vec<Vec<(f32, i8)>> = vec![vec![]; ch * SUB];
    for c in &s { for i in 0..c.len() {
        let (a, b) = (c[i], c[(i + 1) % c.len()]);
        if a.1 == b.1 || !a.0.is_finite() || !b.0.is_finite() || !a.1.is_finite() || !b.1.is_finite() { continue; }
        let (t, l, d) = if a.1 < b.1 { (a, b, 1) } else { (b, a, -1) };
        let at = |y: f64| ((y - y0 as f64) * SUB as f64 - 0.5).ceil().clamp(0.0, (ch * SUB) as f64) as usize;
        let k = (l.0 - t.0) / (l.1 - t.1);
        for (j, row) in rows.iter_mut().enumerate().take(at(l.1)).skip(at(t.1)) { let y = y0 as f64 + (j as f64 + 0.5) / SUB as f64; row.push(((t.0 + (y - t.1) * k - x0 as f64) as f32, d)); }
    } }
    let mut v = vec![0f32; cw * ch];
    crate::open::each_row(unsafe { std::slice::from_raw_parts_mut(v.as_mut_ptr().cast::<u8>(), v.len() * 4) }, cw * 4, &|y, row| {
        let row = unsafe { std::slice::from_raw_parts_mut(row.as_mut_ptr().cast::<f32>(), cw) };
        // Single pixels at the ends of a span, steps for everything between them.
        let mut step = vec![0f32; cw + 1];
        for r in &rows[y * SUB..(y + 1) * SUB] {
            let mut r = r.clone();
            r.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (mut n, mut from) = (0i32, 0f32);
            for (x, d) in r {
                if n == 0 { from = x; }
                n += d as i32;
                if n != 0 { continue; }
                let (a, b) = (from.clamp(0.0, cw as f32), x.clamp(0.0, cw as f32));
                if b <= a { continue; }
                let (i, j) = (a as usize, b as usize);
                if i == j { row[i] += b - a; continue; }
                row[i] += i as f32 + 1.0 - a;
                if j < cw { row[j] += b - j as f32; }
                step[i + 1] += 1.0;
                step[j] -= 1.0;
            }
        }
        let mut n = 0.0;
        for (p, s) in row.iter_mut().zip(&step) { n += s; *p = ((*p + n) / SUB as f32).clamp(0.0, 1.0); }
    });
    Some(Cover { x: x0, y: y0, w: cw, h: ch, v })
}

/// Puts all marks on a finished piece of the picture.
pub fn draw(s: &Src, r: &Recipe, t: &Tone, f: &Frame, px: &mut [u8]) -> Result<(), String> {
    if r.marks.is_empty() || f.before { return Ok(()); }
    let m = f.map.inverse();
    // Blurs are worked out from the photo with everything that was put on it before them.
    // Otherwise a blur would bring back what a block below it hides.
    let mut soft: Vec<Option<Soft>> = vec![];
    let seen = r.marks.iter().any(|k| k.kind == Kind::Blur && k.whole() && cover(&[k.pts[..4].to_vec()], &m, f.w, f.h).is_some());
    for (i, k) in r.marks.iter().enumerate() { let g = if seen && k.kind == Kind::Blur { soften(s, r, t, f, &m, i, &soft)? } else { None }; soft.push(g); }
    put(s, &r.marks, &soft, f, &m, px);
    Ok(())
}
fn put(s: &Src, marks: &[Mark], soft: &[Option<Soft>], f: &Frame, m: &M3, px: &mut [u8]) {
    let mut n = 0;
    for (k, g) in marks.iter().zip(soft) {
        if k.kind == Kind::Number { n += 1; }
        if k.kind == Kind::Blur { if let Some(g) = g { g.put(f, m, k, px, s.alpha); } continue; }
        let own = s.ink(k.color);
        // Dark figures on light discs, light ones on dark discs.
        let other = if k.color[0] as u32 * 54 + k.color[1] as u32 * 183 + k.color[2] as u32 * 19 > 150 * 256 { [20, 20, 22] } else { [255; 3] };
        for (shape, ink) in k.shapes(n) {
            let Some(c) = cover(&shape, m, f.w, f.h) else { continue };
            let (color, marker) = match ink { Ink::Own => (own, false), Ink::Other => (s.ink(other), false), Ink::Marker => (own, true) };
            lay(px, f.w, &c, &|p| if marker { let a = p[3] as f32 / 255.0; let mut o = [0f32; 3]; for i in 0..3 { let q = p[i] as f32 * a + 255.0 * (1.0 - a); o[i] = q * (0.15 + 0.85 * color[i] as f32 / 255.0); } o } else { color.map(|v| v as f32) });
        }
    }
}
/// Lays colours over pixels, as much as they are covered.
fn lay(px: &mut [u8], w: usize, c: &Cover, what: &(dyn Fn(&[u8]) -> [f32; 3] + Sync)) {
    crate::open::each_row(&mut px[c.y * w * 4..(c.y + c.h) * w * 4], w * 4, &|y, row| for x in 0..c.w {
        let a = c.v[y * c.w + x];
        if a <= 0.0 { continue; }
        let p = &mut row[(c.x + x) * 4..][..4];
        let o = what(p);
        let b = p[3] as f32 / 255.0 * (1.0 - a);
        let t = a + b;
        for i in 0..3 { p[i] = ((o[i] * a + p[i] as f32 * b) / t + 0.5).clamp(0.0, 255.0) as u8; }
        p[3] = (t * 255.0 + 0.5) as u8;
    });
}
/// A place with only a few colours left, which are drawn out soft. What was finer is not in the file any more.
struct Soft { w: usize, h: usize, v: Vec<[f32; 4]>, map: M3 }
/// Every patch is the average of a whole grid of places, not of one lucky pixel.
const FINE: usize = 8;
fn soften(s: &Src, r: &Recipe, t: &Tone, f: &Frame, m: &M3, i: usize, soft: &[Option<Soft>]) -> Result<Option<Soft>, String> {
    let k = &r.marks[i];
    if !k.whole() { return Ok(None); }
    let (o, u, v) = (k.pts[0], (k.pts[1].0 - k.pts[0].0, k.pts[1].1 - k.pts[0].1), (k.pts[3].0 - k.pts[0].0, k.pts[3].1 - k.pts[0].1));
    let (lw, lh) = (u.0.hypot(u.1), v.0.hypot(v.1));
    if lw < 0.5 || lh < 0.5 { return Ok(None); }
    // Three patches across the short side: no letter of a line of text survives that.
    let cell = lw.min(lh) / 3.0;
    let (w, h) = (((lw / cell).round() as usize).clamp(1, 64), ((lh / cell).round() as usize).clamp(1, 64));
    let (gw, gh) = (w * FINE, h * FINE);
    let map = M3([u.0 / gw as f64, v.0 / gh as f64, o.0, u.1 / gw as f64, v.1 / gh as f64, o.1, 0.0, 0.0, 1.0]);
    let g = Frame { w: gw, h: gh, map, place: f.place.after(m).after(&map), quick: true, outside: f.outside, before: false };
    let mut fine = render_photo(s, r, t, &g)?;
    put(s, &r.marks[..i], soft, &g, &map.inverse(), &mut fine);
    let mut a = vec![[0f32; 4]; w * h];
    for (i, p) in fine.chunks_exact(4).enumerate() { let q = &mut a[i / gw / FINE * w + i % gw / FINE]; let k = p[3] as f32 / 255.0; for c in 0..3 { q[c] += p[c] as f32 * k; } q[3] += k; }
    for q in &mut a { for c in q.iter_mut() { *c /= (FINE * FINE) as f32; } }
    Ok(Some(Soft { w, h, v: a, map }))
}
impl Soft {
    fn put(&self, f: &Frame, m: &M3, k: &Mark, px: &mut [u8], clear: bool) {
        let Some(c) = cover(&[k.pts[..4].to_vec()], m, f.w, f.h) else { return };
        let back = self.map.inverse().after(&f.map);
        let g = |i: usize, j: usize| self.v[j.min(self.h - 1) * self.w + i.min(self.w - 1)];
        crate::open::each_row(&mut px[c.y * f.w * 4..(c.y + c.h) * f.w * 4], f.w * 4, &|y, row| for x in 0..c.w {
            let a = c.v[y * c.w + x];
            if a <= 0.0 { continue; }
            let q = back.at(((c.x + x) as f64 + 0.5, (c.y + y) as f64 + 0.5));
            let (u, v) = ((q.0 / FINE as f64 - 0.5).clamp(0.0, self.w as f64 - 1.0), (q.1 / FINE as f64 - 0.5).clamp(0.0, self.h as f64 - 1.0));
            let (i, j) = (u as usize, v as usize);
            let (fx, fy) = ((u - i as f64) as f32, (v - j as f64) as f32);
            let (fx, fy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
            let (p00, p10, p01, p11) = (g(i, j), g(i + 1, j), g(i, j + 1), g(i + 1, j + 1));
            // Colours times how much there is of them, so places beside the photo count for nothing.
            let n = [0, 1, 2, 3].map(|c| (p00[c] * (1.0 - fx) + p10[c] * fx) * (1.0 - fy) + (p01[c] * (1.0 - fx) + p11[c] * fx) * fy);
            let p = &mut row[(c.x + x) * 4..][..4];
            if n[3] <= 1e-4 { if clear { for v in p.iter_mut() { *v = (*v as f32 * (1.0 - a)) as u8; } } continue; }
            let much = if clear { n[3] } else { 1.0 };
            // It takes the place of what was there. Nothing of that shines through a clear picture.
            let b = p[3] as f32 / 255.0 * (1.0 - a);
            let t = much * a + b;
            for c in 0..3 { p[c] = ((n[c] / n[3] * much * a + p[c] as f32 * b) / t + 0.5).clamp(0.0, 255.0) as u8; }
            p[3] = (t * 255.0 + 0.5).min(255.0) as u8;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shapes_cover_what_they_should() {
        let sum = |s: &[Poly]| cover(s, &M3::ONE, 400, 300).map_or(0.0, |c| c.v.iter().map(|v| *v as f64).sum::<f64>());
        assert!((sum(&[vec![(10.25, 10.5), (20.75, 10.5), (20.75, 30.0), (10.25, 30.0)]]) - 10.5 * 19.5).abs() < 0.7);
        // Cut off at the edges, and far outside.
        assert!((sum(&[vec![(-50.0, -50.0), (900.0, -50.0), (900.0, 900.0), (-50.0, 900.0)]]) - 120_000.0).abs() < 1.0);
        assert_eq!(sum(&[vec![(-50.0, -50.0), (-5.0, -50.0), (-5.0, -5.0)]]), 0.0);
        // A line is as long and wide as it says in every direction, however many points it has.
        for i in 0..24 {
            let (s, c) = (i as f64 * 0.3).sin_cos();
            let p: Vec<P> = (0..=10).map(|k| (200.0 + c * (k as f64 * 10.0 - 50.0), 150.0 + s * (k as f64 * 10.0 - 50.0))).collect();
            let a = sum(&stroke(&p, 12.0, false));
            assert!((a - (1200.0 + std::f64::consts::PI * 36.0)).abs() < 12.0, "{i} {a}");
            // Forwards or backwards or mirrored: nothing eats a hole into itself.
            let mut q = p.clone(); q.reverse(); q.extend(p.iter());
            assert!((sum(&stroke(&q, 12.0, false)) - a).abs() < 1.0);
        }
        for e in [(300.0, 150.0), (100.0, 150.0), (200.0, 40.0), (210.0, 260.0)] {
            let m = Mark { kind: Kind::Arrow, color: [0; 3], width: 8.0, pts: vec![(200.0, 150.0), e], text: String::new() };
            let s = m.shapes(1);
            let (a, l) = (sum(&s[0].0), (e.0 - 200.0f64).hypot(e.1 - 150.0));
            assert!(a > l * 8.0 && a < l * 8.0 + 900.0, "{e:?} {a}");
            assert!(m.hit(&M3::ONE, e, 2.0) && m.hit(&M3::ONE, (200.0, 150.0), 2.0) && !m.hit(&M3::ONE, (10.0, 10.0), 8.0));
        }
        let ring = Mark { kind: Kind::Oval, color: [0; 3], width: 4.0, pts: vec![(100.0, 100.0), (200.0, 100.0), (200.0, 160.0), (100.0, 160.0)], text: String::new() };
        assert!(!ring.hit(&M3::ONE, (150.0, 130.0), 6.0) && ring.hit(&M3::ONE, (200.0, 130.0), 3.0));
    }
    fn mark(kind: Kind, b: [f64; 4], color: [u8; 3]) -> Mark { Mark { kind, color, width: 4.0, pts: vec![(b[0], b[1]), (b[2], b[1]), (b[2], b[3]), (b[0], b[3])], text: String::new() } }
    #[test]
    fn a_blur_never_brings_anything_back() {
        let (w, h) = (400usize, 300usize);
        let px = (0..w * h).flat_map(|i| { let (x, y) = (i % w, i / w); if (150..250).contains(&x) && (100..200).contains(&y) { [255, 0, 0, 255] } else { [200, 200, 200, 255] } }).collect();
        let s = crate::render::tests_src(w, h, px);
        let all = |marks: Vec<Mark>| { let r = Recipe { marks, ..Default::default() }; crate::render::render(&s, &r, &Tone::new(&r), &Frame::result(&s, &r, 0.0, 0.0, w, h, 1.0)).unwrap() };
        let block = mark(Kind::Solid, [140.0, 90.0, 260.0, 210.0], [0, 0, 255]);
        // A block below one blur, below many, and below two that lie on each other.
        for n in [1, 2, 12] {
            let mut v = vec![block.clone()];
            v.extend((0..n).map(|i| mark(Kind::Blur, [100.0 - i as f64, 50.0, 300.0 + i as f64, 250.0], [0; 3])));
            let p = all(v);
            for (i, q) in p.chunks(4).enumerate() { assert!(q[0] as i32 <= 201 && q[1] as i32 + 4 >= q[0] as i32, "{n}: {} {}: {q:?}", i % w, i / w); }
        }
        // Over the edge of the photo: as light as the rest, not darker.
        let p = all(vec![mark(Kind::Blur, [340.0, 220.0, 520.0, 420.0], [0; 3])]);
        for y in 225..300 { for x in 345..400 { assert!(p[(y * w + x) * 4].abs_diff(200) <= 1, "{x} {y} {}", p[(y * w + x) * 4]); } }
    }
}
