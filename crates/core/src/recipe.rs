//! What the user did to a picture, as a list of settings. The original is never touched; everything is worked out again from it.
use crate::clip::Cut;
use crate::heal::Fix;
use crate::marks::Mark;
use serde::{Deserialize, Serialize};

/// Order of the sliders. -100 to 100, sharpness and noise from 0.
pub const ADJUST: [&str; 14] = ["Exposure", "Contrast", "Highlights", "Shadows", "Whites", "Blacks", "Warmth", "Tint", "Saturation", "Vibrance", "Sharpness", "Clarity", "Less noise", "Vignette"];
pub const EXPOSURE: usize = 0; pub const CONTRAST: usize = 1; pub const HIGHLIGHTS: usize = 2; pub const SHADOWS: usize = 3; pub const WHITES: usize = 4; pub const BLACKS: usize = 5; pub const WARMTH: usize = 6;
pub const TINT: usize = 7; pub const SATURATION: usize = 8; pub const VIBRANCE: usize = 9; pub const SHARPNESS: usize = 10; pub const CLARITY: usize = 11; pub const NOISE: usize = 12; pub const VIGNETTE: usize = 13;

/// Longest side of a resized picture.
pub const MOST: usize = 60_000;

/// A rectangle around its middle, in pixels of the original. (0, 0) is the middle of the picture.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Crop { pub x: f64, pub y: f64, pub w: f64, pub h: f64 }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recipe {
    /// mirrored, then quarter turns to the right, then the angle in degrees to the right
    pub flip: bool,
    pub turn: u8,
    pub angle: f64,
    /// Tilt, -100 to 100: left and right, top and bottom.
    pub tilt: (f64, f64),
    /// What the user asked for. `crop()` says what is possible without empty corners.
    pub crop: Option<Crop>,
    /// Keep everything and fill the corners with this colour (RGBA).
    pub fill: Option<[u8; 4]>,
    pub adjust: [f32; 14],
    /// all colours together, red, green, blue; points from 0 to 1
    pub curves: [Vec<(f32, f32)>; 4],
    pub filter: (u8, f32),
    /// The final size. The other side follows, so nothing is ever stretched.
    pub size: Option<Size>,
    /// The file may have at most so many million bytes. 0: no limit.
    pub under: f64,
    pub marks: Vec<Mark>,
    pub fixes: Vec<Fix>,
    /// only for films and sound
    pub cut: Cut,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Size { Width(u32), Height(u32), Percent(f64) }
impl Default for Recipe { fn default() -> Self { Recipe { flip: false, turn: 0, angle: 0.0, tilt: (0.0, 0.0), crop: None, fill: None, adjust: [0.0; 14], curves: Default::default(), filter: (0, 100.0), size: None, under: 0.0, marks: vec![], fixes: vec![], cut: Cut::default() } } }

/// 3 x 3 matrix, row by row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct M3(pub [f64; 9]);
impl M3 {
    pub const ONE: M3 = M3([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
    pub fn shift(x: f64, y: f64) -> M3 { M3([1.0, 0.0, x, 0.0, 1.0, y, 0.0, 0.0, 1.0]) }
    pub fn scale(x: f64, y: f64) -> M3 { M3([x, 0.0, 0.0, 0.0, y, 0.0, 0.0, 0.0, 1.0]) }
    /// First `o`, then this one.
    pub fn after(&self, o: &M3) -> M3 { let mut r = [0.0; 9]; for i in 0..3 { for j in 0..3 { r[i * 3 + j] = (0..3).map(|k| self.0[i * 3 + k] * o.0[k * 3 + j]).sum(); } } M3(r) }
    pub fn at(&self, p: (f64, f64)) -> (f64, f64) { let m = &self.0; let w = m[6] * p.0 + m[7] * p.1 + m[8]; ((m[0] * p.0 + m[1] * p.1 + m[2]) / w, (m[3] * p.0 + m[4] * p.1 + m[5]) / w) }
    pub fn inverse(&self) -> M3 {
        let [a, b, c, d, e, f, g, h, i] = self.0;
        let t = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
        M3([e * i - f * h, c * h - b * i, b * f - c * e, f * g - d * i, a * i - c * g, c * d - a * f, d * h - e * g, b * g - a * h, a * e - b * d].map(|v| v / t))
    }
}

impl Recipe {
    pub fn changed(&self) -> bool { *self != Recipe::default() }
    /// Only whole turns and crops: every pixel of the result is a pixel of the original.
    pub fn square(&self) -> bool { self.angle == 0.0 && self.tilt == (0.0, 0.0) }
    /// From pixels of the original (w x h, as shown) to the canvas with its middle at (0, 0).
    pub fn forward(&self, w: f64, h: f64) -> M3 {
        let mut m = M3::shift(-w / 2.0, -h / 2.0);
        if self.flip { m = M3::scale(-1.0, 1.0).after(&m); }
        let (s, c) = match self.turn % 4 { 0 => (0.0, 1.0), 1 => (1.0, 0.0), 2 => (0.0, -1.0), _ => (-1.0, 0.0) };
        m = M3([c, -s, 0.0, s, c, 0.0, 0.0, 0.0, 1.0]).after(&m);
        if self.angle != 0.0 { let (s, c) = self.angle.to_radians().sin_cos(); m = M3([c, -s, 0.0, s, c, 0.0, 0.0, 0.0, 1.0]).after(&m); }
        if self.tilt != (0.0, 0.0) { let r = w.max(h) / 2.0; m = M3([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, self.tilt.0.clamp(-100.0, 100.0) * 0.003 / r, self.tilt.1.clamp(-100.0, 100.0) * 0.003 / r, 1.0]).after(&m); }
        m
    }
    /// Width and height after the quarter turns.
    pub fn turned(&self, w: f64, h: f64) -> (f64, f64) { if self.turn % 2 == 1 { (h, w) } else { (w, h) } }
    /// Everything there is on the canvas: left, top, right, bottom.
    pub fn bounds(&self, w: f64, h: f64) -> [f64; 4] {
        let m = self.forward(w, h);
        [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)].iter().map(|p| m.at(*p)).fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)])
    }
    /// Is the whole rectangle covered by the picture?
    pub fn covered(&self, w: f64, h: f64, c: &Crop) -> bool { let m = self.forward(w, h).inverse(); covered(&m, w, h, c) }
    /// The crop that is really used: never with empty corners, and on whole pixels where that is possible.
    pub fn crop(&self, w: f64, h: f64) -> Crop {
        let (tw, th) = self.turned(w, h);
        if self.fill.is_some() && self.crop.is_none() { let b = self.bounds(w, h); return Crop { x: (b[0] + b[2]) / 2.0, y: (b[1] + b[3]) / 2.0, w: (b[2] - b[0]).round().max(1.0), h: (b[3] - b[1]).round().max(1.0) }; }
        let mut c = self.crop.unwrap_or(Crop { x: 0.0, y: 0.0, w: tw, h: th });
        (c.w, c.h) = (c.w.max(1.0), c.h.max(1.0));
        if self.fill.is_none() {
            let m = self.forward(w, h).inverse();
            if !covered(&m, w, h, &c) {
                // The middle first, then the size.
                let point = |k: f64| Crop { x: c.x * k, y: c.y * k, w: 0.0, h: 0.0 };
                if !covered(&m, w, h, &point(1.0)) { let k = largest(|k| covered(&m, w, h, &point(k))) * 0.999; (c.x, c.y) = (c.x * k, c.y * k); }
                let k = largest(|k| covered(&m, w, h, &Crop { w: c.w * k, h: c.h * k, ..c }));
                (c.w, c.h) = ((c.w * k).max(1.0), (c.h * k).max(1.0));
            }
        }
        if self.square() {
            let side = |m: f64, s: f64, all: f64| { let a = (m - s / 2.0 + all / 2.0).round(); let b = (m + s / 2.0 + all / 2.0).round().max(a + 1.0); let (a, b) = if self.fill.is_some() { (a, b) } else { let a = a.clamp(0.0, all - 1.0); (a, b.clamp(a + 1.0, all)) }; ((a + b) / 2.0 - all / 2.0, b - a) };
            (c.x, c.w) = side(c.x, c.w, tw);
            (c.y, c.h) = side(c.y, c.h, th);
        } else {
            (c.w, c.h) = (c.w.floor().max(1.0), c.h.floor().max(1.0));
            // At least one pixel can be too much right at the edge.
            if self.fill.is_none() { let k = largest(|k| self.covered(w, h, &Crop { x: c.x * k, y: c.y * k, ..c })); (c.x, c.y) = (c.x * k, c.y * k); }
        }
        c
    }
    /// Size of the cropped picture before it is resized.
    pub fn cropped(&self, w: f64, h: f64) -> (usize, usize) { let c = self.crop(w, h); (c.w as usize, c.h as usize) }
    pub fn out_size(&self, w: f64, h: f64) -> (usize, usize) { 
        let (cw, ch) = self.cropped(w, h);
        let k = match self.size { None => return (cw, ch), Some(Size::Width(v)) => v as f64 / cw as f64, Some(Size::Height(v)) => v as f64 / ch as f64, Some(Size::Percent(p)) => p / 100.0 };
        (((cw as f64 * k).round() as usize).clamp(1, MOST), ((ch as f64 * k).round() as usize).clamp(1, MOST))
    }
    /// From pixels of the cropped picture to the original.
    pub fn to_source(&self, w: f64, h: f64) -> M3 { let c = self.crop(w, h); self.forward(w, h).inverse().after(&M3::shift(c.x - c.w / 2.0, c.y - c.h / 2.0)) }

    pub fn turn_right(&mut self) {
        self.turn = (self.turn + 1) % 4;
        self.tilt = (-self.tilt.1, self.tilt.0);
        if let Some(c) = &mut self.crop { *c = Crop { x: -c.y, y: c.x, w: c.h, h: c.w }; }
        self.size = self.size.map(|s| match s { Size::Width(v) => Size::Height(v), Size::Height(v) => Size::Width(v), s => s });
    }
    pub fn turn_left(&mut self) { for _ in 0..3 { self.turn_right(); } }
    /// Mirrors what is on screen.
    pub fn flip_sideways(&mut self) {
        (self.flip, self.turn, self.angle, self.tilt.0) = (!self.flip, (4 - self.turn) % 4, -self.angle + 0.0, -self.tilt.0 + 0.0);
        if let Some(c) = &mut self.crop { c.x = -c.x; }
    }
    pub fn flip_over(&mut self) { self.flip_sideways(); self.turn_right(); self.turn_right(); }
    pub fn reset_shape(&mut self) { let d = Recipe::default(); (self.flip, self.turn, self.angle, self.tilt, self.crop, self.fill) = (d.flip, d.turn, d.angle, d.tilt, d.crop, d.fill); }
}
/// A frame of this size at the nearest place where it fits, if it fits anywhere.
pub fn pull_in(r: &Recipe, w: f64, h: f64, c: &Crop) -> Crop {
    if r.square() { let (tw, th) = r.turned(w, h); let (a, b) = (((tw - c.w) / 2.0).max(0.0), ((th - c.h) / 2.0).max(0.0)); return Crop { x: c.x.clamp(-a, a), y: c.y.clamp(-b, b), ..*c }; }
    let at = |k: f64| Crop { x: c.x * k, y: c.y * k, ..*c };
    if r.covered(w, h, &at(0.0)) { at(largest(|k| r.covered(w, h, &at(k)))) } else { at(0.0) }
}
fn covered(m: &M3, w: f64, h: f64, c: &Crop) -> bool {
    let e = 1e-6 * w.max(h);
    [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)].iter().all(|k| { let p = m.at((c.x + k.0 * c.w, c.y + k.1 * c.h)); p.0 >= -e && p.1 >= -e && p.0 <= w + e && p.1 <= h + e })
}
/// The largest value from 0 to 1 for which it holds. It holds for 0.
fn largest(f: impl Fn(f64) -> bool) -> f64 { if f(1.0) { return 1.0; } let (mut a, mut b) = (0.0, 1.0); for _ in 0..48 { let m = (a + b) / 2.0; if f(m) { a = m } else { b = m } } a }

/// Smooth curve through points that never turns back between them.
pub fn curve(p: &[(f32, f32)], x: f32) -> f32 {
    let n = p.len();
    if n == 0 { return x; }
    if n == 1 { return p[0].1; }
    if x <= p[0].0 { return p[0].1; }
    if x >= p[n - 1].0 { return p[n - 1].1; }
    let i = p.windows(2).position(|w| x < w[1].0).unwrap_or(n - 2);
    let d = |i: usize| (p[i + 1].1 - p[i].1) / (p[i + 1].0 - p[i].0).max(1e-6);
    let m = |i: usize| if i == 0 { d(0) } else if i == n - 1 { d(n - 2) } else { let (a, b) = (d(i - 1), d(i)); if a * b <= 0.0 { 0.0 } else { let (h0, h1) = (p[i].0 - p[i - 1].0, p[i + 1].0 - p[i].0); let (w1, w2) = (2.0 * h1 + h0, h1 + 2.0 * h0); (w1 + w2) / (w1 / a + w2 / b) } };
    let h = (p[i + 1].0 - p[i].0).max(1e-6);
    let t = (x - p[i].0) / h;
    let (t2, t3) = (t * t, t * t * t);
    ((2.0 * t3 - 3.0 * t2 + 1.0) * p[i].1 + (t3 - 2.0 * t2 + t) * h * m(i) + (-2.0 * t3 + 3.0 * t2) * p[i + 1].1 + (t3 - t2) * h * m(i + 1)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    const W: f64 = 4000.0;
    const H: f64 = 3000.0;
    fn near(a: (f64, f64), b: (f64, f64)) -> bool { (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6 }
    #[test]
    fn nothing_done_is_the_whole_picture() {
        let r = Recipe::default();
        assert_eq!(r.out_size(W, H), (4000, 3000));
        assert!(near(r.to_source(W, H).at((12.5, 7.5)), (12.5, 7.5)));
        for (w, h) in [(4001.0, 3000.0), (1.0, 1.0), (7.0, 5.0)] { assert_eq!(r.out_size(w, h), (w as usize, h as usize)); assert!(near(r.to_source(w, h).at((0.5, 0.5)), (0.5, 0.5))); }
    }
    #[test]
    fn turns_and_mirrors_do_what_they_show() {
        // A point of the result before and after each button.
        for (angle, tilt) in [(0.0, (0.0, 0.0)), (7.0, (20.0, -35.0))] {
            for start in 0..8 {
                let mut a = Recipe { angle, tilt, crop: Some(Crop { x: 100.0, y: -40.0, w: 900.0, h: 500.0 }), ..Default::default() };
                for _ in 0..start % 4 { a.turn_right(); }
                if start >= 4 { a.flip_sideways(); }
                let p = (130.0, 40.0);
                let at = |r: &Recipe, p| r.forward(W, H).inverse().at(p);
                let c = a.crop.unwrap();
                let mut b = a.clone(); b.turn_right();
                assert!(near(at(&a, p), at(&b, (-p.1, p.0))), "turn {start}");
                assert!(near((b.crop.unwrap().x, b.crop.unwrap().y), (-c.y, c.x)));
                let mut b = a.clone(); b.flip_sideways();
                assert!(near(at(&a, p), at(&b, (-p.0, p.1))), "flip {start}");
                let mut b = a.clone(); b.flip_over();
                assert!(near(at(&a, p), at(&b, (p.0, -p.1))), "over {start}");
                let mut b = a.clone(); b.turn_left(); b.turn_right(); assert_eq!(a, b);
            }
        }
    }
    #[test]
    fn never_empty_corners() {
        for i in -450..=450 {
            for (tilt, crop) in [((0.0, 0.0), None), ((100.0, -100.0), None), ((0.0, 0.0), Some(Crop { x: 1900.0, y: 1400.0, w: 800.0, h: 900.0 })), ((-60.0, 40.0), Some(Crop { x: -9000.0, y: 0.0, w: 100.0, h: 4000.0 }))] {
                let r = Recipe { angle: i as f64 / 10.0, tilt, crop, ..Default::default() };
                let c = r.crop(W, H);
                assert!(r.covered(W, H, &c), "{i} {tilt:?} {c:?}");
                assert!(c.w >= 1.0 && c.h >= 1.0);
                if crop.is_none() && tilt == (0.0, 0.0) { assert!((c.w / c.h - W / H).abs() < 0.002 && c.w > 2000.0, "{i} {c:?}"); }
            }
        }
        // Filled corners keep everything.
        let r = Recipe { angle: 30.0, fill: Some([255; 4]), ..Default::default() };
        let (w, h) = r.out_size(W, H);
        assert!((w as f64 - (W * 0.8660254 + H * 0.5)).abs() < 1.0 && (h as f64 - (W * 0.5 + H * 0.8660254)).abs() < 1.0);
    }
    #[test]
    fn crops_lie_on_whole_pixels() {
        for (w, h) in [(4000.0, 3000.0), (4001.0, 2999.0)] {
            for turn in 0..4 {
                let r = Recipe { turn, crop: Some(Crop { x: 10.3, y: -77.7, w: 1000.4, h: 333.3 }), ..Default::default() };
                let p = r.to_source(w, h).at((0.0, 0.0));
                assert!((p.0 - p.0.round()).abs() < 1e-6 && (p.1 - p.1.round()).abs() < 1e-6, "{w} {turn} {p:?}");
            }
        }
    }
    #[test]
    fn curves_are_smooth_and_never_turn_back() {
        assert_eq!(curve(&[], 0.3), 0.3);
        let p = [(0.0, 0.0), (0.25, 0.1), (0.3, 0.6), (1.0, 1.0)];
        for (x, y) in p { assert!((curve(&p, x) - y).abs() < 1e-5); }
        let mut last = -1.0;
        for i in 0..=1000 { let y = curve(&p, i as f32 / 1000.0); assert!(y >= last - 1e-6); last = y; }
    }
}
