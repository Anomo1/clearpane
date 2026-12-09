//! Light and colour. One function for the preview and for saving, so both always look the same.
use crate::recipe::*;

const N: usize = 1024;
fn encode(v: f32) -> f32 { if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 } }
/// Light to file values and back, worked out once: the real formula is far too slow for every pixel.
struct Curves { enc: Vec<f32>, lin: Vec<f32> }
const E: usize = 4096;
const TOP: f32 = 8.0;
fn curves() -> &'static Curves {
    static C: std::sync::OnceLock<Curves> = std::sync::OnceLock::new();
    // By the square root, because the eye and the files look closer at the dark end.
    C.get_or_init(|| Curves { enc: (0..=E + 1).map(|i| { let s = i as f32 / E as f32; encode(s * s * TOP) }).collect(), lin: (0..=N + 1).map(|i| { let v = i as f32 / N as f32; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }).collect() })
}
impl Curves {
    #[inline]
    fn encode(&self, v: f32) -> f32 { let x = (v.clamp(0.0, TOP) / TOP).sqrt() * E as f32; let i = x as usize; mix(self.enc[i], self.enc[i + 1], x - i as f32) }
    #[inline]
    fn linear(&self, v: f32) -> f32 { let x = v.clamp(0.0, 1.0) * N as f32; let i = x as usize; mix(self.lin[i], self.lin[i + 1], x - i as f32) }
}
#[inline]
fn luma(p: [f32; 3]) -> f32 { p[0] * 0.2126 + p[1] * 0.7152 + p[2] * 0.0722 }
fn mix(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }
fn smooth(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

/// How bright each part of the picture is, without its small details and without washing over edges. Small, read in between.
pub struct Glow { pub w: usize, pub h: usize, pub v: Vec<f32> }
impl Glow {
    /// From a small version of the picture (RGBA), the longer side at most about 512.
    pub fn new(px: &[u8], w: usize, h: usize) -> Glow {
        let y: Vec<f32> = px.chunks_exact(4).take(w * h).map(|p| { let a = p[3] as f32 / 255.0; luma([p[0] as f32, p[1] as f32, p[2] as f32]) / 255.0 * a + 0.5 * (1.0 - a) }).collect();
        let r = (w.max(h) / 32).max(1);
        // Guided filter with itself as the guide.
        let (m, mm) = (mean(&y, w, h, r), mean(&y.iter().map(|v| v * v).collect::<Vec<_>>(), w, h, r));
        let a: Vec<f32> = m.iter().zip(&mm).map(|(m, mm)| { let v = (mm - m * m).max(0.0); v / (v + 0.01) }).collect();
        let b: Vec<f32> = a.iter().zip(&m).map(|(a, m)| m * (1.0 - a)).collect();
        let (a, b) = (mean(&a, w, h, r), mean(&b, w, h, r));
        Glow { w, h, v: (0..w * h).map(|i| (a[i] * y[i] + b[i]).clamp(0.0, 1.0)).collect() }
    }
    /// At a place from 0 to 1.
    pub fn at(&self, x: f32, y: f32) -> f32 {
        let (x, y) = ((x * self.w as f32 - 0.5).clamp(0.0, self.w as f32 - 1.0), (y * self.h as f32 - 0.5).clamp(0.0, self.h as f32 - 1.0));
        let (i, j) = (x as usize, y as usize);
        let (fx, fy) = (x - i as f32, y - j as f32);
        let (i1, j1) = ((i + 1).min(self.w - 1), (j + 1).min(self.h - 1));
        mix(mix(self.v[j * self.w + i], self.v[j * self.w + i1], fx), mix(self.v[j1 * self.w + i], self.v[j1 * self.w + i1], fx), fy)
    }
}
/// Average of a square around each value.
fn mean(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let line = |get: &dyn Fn(usize) -> f32, n: usize, put: &mut dyn FnMut(usize, f32)| {
        let mut s: f64 = (0..=r.min(n - 1)).map(|i| get(i) as f64).sum();
        for i in 0..n { let (a, b) = (i.saturating_sub(r), (i + r).min(n - 1)); put(i, (s / (b - a + 1) as f64) as f32); if i >= r { s -= get(i - r) as f64; } if i + r + 1 < n { s += get(i + r + 1) as f64; } }
    };
    let mut t = vec![0.0; w * h];
    for y in 0..h { line(&|x| v[y * w + x], w, &mut |x, s| t[y * w + x] = s); }
    let mut o = vec![0.0; w * h];
    for x in 0..w { line(&|y| t[y * w + x], h, &mut |y, s| o[y * w + x] = s); }
    o
}

/// Ten looks. Each is a short list of settings plus a colour for the dark and the bright parts.
pub struct Look { pub name: &'static str, adjust: [f32; 14], curve: &'static [(f32, f32)], dark: [f32; 3], light: [f32; 3], gray: f32 }
const fn a(exposure: f32, contrast: f32, highlights: f32, shadows: f32, warmth: f32, tint: f32, saturation: f32, vibrance: f32) -> [f32; 14] { [exposure, contrast, highlights, shadows, 0.0, 0.0, warmth, tint, saturation, vibrance, 0.0, 0.0, 0.0, 0.0] }
const Z: [f32; 3] = [0.0; 3];
pub const LOOKS: [Look; 10] = [
    Look { name: "Clear", adjust: a(4.0, 18.0, -12.0, 14.0, 0.0, 0.0, 0.0, 22.0), curve: &[], dark: Z, light: Z, gray: 0.0 },
    Look { name: "Warm", adjust: a(2.0, 8.0, -10.0, 8.0, 22.0, 2.0, 4.0, 6.0), curve: &[], dark: Z, light: [0.015, 0.004, -0.02], gray: 0.0 },
    Look { name: "Cool", adjust: a(2.0, 10.0, -6.0, 6.0, -22.0, 0.0, -4.0, 6.0), curve: &[], dark: [-0.01, 0.0, 0.02], light: Z, gray: 0.0 },
    Look { name: "Soft", adjust: a(8.0, -22.0, -18.0, 22.0, 4.0, 0.0, -10.0, 4.0), curve: &[(0.0, 0.05), (0.5, 0.52), (1.0, 0.97)], dark: Z, light: Z, gray: 0.0 },
    Look { name: "Faded", adjust: a(4.0, -8.0, -10.0, 10.0, 6.0, 0.0, -24.0, 0.0), curve: &[(0.0, 0.11), (0.35, 0.37), (1.0, 0.93)], dark: [0.0, 0.01, 0.02], light: [0.015, 0.008, -0.015], gray: 0.0 },
    Look { name: "Film", adjust: a(2.0, 14.0, -20.0, 10.0, 8.0, 4.0, -6.0, 10.0), curve: &[(0.0, 0.03), (0.25, 0.22), (0.75, 0.79), (1.0, 0.98)], dark: [-0.015, 0.012, 0.018], light: [0.02, 0.008, -0.02], gray: 0.0 },
    Look { name: "Deep", adjust: a(-8.0, 30.0, -10.0, -10.0, 0.0, 0.0, 6.0, 14.0), curve: &[], dark: [0.0, 0.0, 0.01], light: Z, gray: 0.0 },
    Look { name: "Mono", adjust: a(0.0, 12.0, -8.0, 8.0, 0.0, 0.0, 0.0, 0.0), curve: &[], dark: Z, light: Z, gray: 1.0 },
    Look { name: "Ink", adjust: a(0.0, 48.0, 0.0, -12.0, 0.0, 0.0, 0.0, 0.0), curve: &[(0.0, 0.0), (0.2, 0.12), (0.8, 0.9), (1.0, 1.0)], dark: Z, light: Z, gray: 1.0 },
    Look { name: "Sepia", adjust: a(4.0, -4.0, -8.0, 10.0, 0.0, 0.0, 0.0, 0.0), curve: &[(0.0, 0.05), (1.0, 0.96)], dark: [0.035, 0.005, -0.035], light: [0.04, 0.012, -0.06], gray: 1.0 },
];

/// Everything worked out once, then used for every pixel.
pub struct Tone { c: &'static Curves, steps: Vec<Step>, vignette: f32, pub plain: bool }
struct Step { lin: Option<([f32; 3], f32)>, table: Option<[Vec<f32>; 3]>, shadows: f32, highlights: f32, clarity: f32, saturation: f32, vibrance: f32, tint: Option<([f32; 3], [f32; 3])>, gray: f32, amount: f32 }
fn tables(a: &[f32; 14], curves: [&[(f32, f32)]; 4]) -> Option<[Vec<f32>; 3]> {
    let (c, wh, bl) = (a[CONTRAST] / 100.0, a[WHITES] / 100.0, a[BLACKS] / 100.0);
    if c == 0.0 && wh == 0.0 && bl == 0.0 && curves.iter().all(|c| c.is_empty()) { return None; }
    let base: Vec<f32> = (0..=N).map(|i| {
        let mut x = i as f32 / N as f32;
        // Ends first: whites move the bright end, blacks the dark end, each with little effect on the other.
        x += wh * 0.18 * smooth(0.25, 1.0, x) * x + bl * 0.18 * (1.0 - smooth(0.0, 0.7, x)) * (1.0 - x);
        x = if c >= 0.0 { let t = x.clamp(0.0, 1.0); mix(x, t * t * (3.0 - 2.0 * t), c * 0.95) } else { mix(x, 0.5 + (x - 0.5) * 0.45, -c) };
        curve(curves[0], x.clamp(0.0, 1.0))
    }).collect();
    Some([1, 2, 3].map(|k| base.iter().map(|v| curve(curves[k], *v)).collect()))
}
fn step(a: &[f32; 14], curves: [&[(f32, f32)]; 4], look: Option<(&Look, f32)>) -> Option<Step> {
    let (e, w, t) = (a[EXPOSURE] / 50.0, a[WARMTH] / 100.0, a[TINT] / 100.0);
    let mut g = [2f32.powf(0.32 * w + 0.08 * t), 2f32.powf(-0.22 * t), 2f32.powf(-0.42 * w + 0.08 * t)];
    // White balance does not change how bright grey is.
    let k = luma(g);
    for v in &mut g { *v *= 2f32.powf(e) / k; }
    let lin = (e != 0.0 || w != 0.0 || t != 0.0).then_some((g, 1.0 - 0.18 * e.max(0.0).min(2.0)));
    let s = Step { lin, table: tables(a, curves), shadows: a[SHADOWS] / 100.0, highlights: a[HIGHLIGHTS] / 100.0, clarity: a[CLARITY] / 100.0, saturation: a[SATURATION] / 100.0, vibrance: a[VIBRANCE] / 100.0, tint: look.map(|l| (l.0.dark, l.0.light)).filter(|t| *t != (Z, Z)), gray: look.map_or(0.0, |l| l.0.gray), amount: look.map_or(1.0, |l| l.1) };
    let idle = s.lin.is_none() && s.table.is_none() && s.shadows == 0.0 && s.highlights == 0.0 && s.clarity == 0.0 && s.saturation == 0.0 && s.vibrance == 0.0 && s.tint.is_none() && s.gray == 0.0;
    (!idle && s.amount > 0.0).then_some(s)
}
impl Tone {
    pub fn new(r: &Recipe) -> Tone {
        let mut steps = vec![];
        steps.extend(step(&r.adjust, [&r.curves[0], &r.curves[1], &r.curves[2], &r.curves[3]], None));
        if let Some(l) = (r.filter.0 as usize).checked_sub(1).and_then(|i| LOOKS.get(i)) { steps.extend(step(&l.adjust, [l.curve, &[], &[], &[]], Some((l, (r.filter.1 / 100.0).clamp(0.0, 1.0))))); }
        let vignette = r.adjust[VIGNETTE] / 100.0;
        Tone { c: curves(), plain: steps.is_empty() && vignette == 0.0, steps, vignette }
    }
    pub fn needs_place(&self) -> bool { self.vignette != 0.0 }
    pub fn needs_glow(&self) -> bool { self.steps.iter().any(|s| s.shadows != 0.0 || s.highlights != 0.0 || s.clarity != 0.0) }
    /// Colours from 0 to 1. `glow`: brightness of the surroundings, `far`: distance from the middle of the result, 1 in the corners.
    #[inline]
    pub fn apply(&self, mut p: [f32; 3], mut glow: f32, far: f32) -> [f32; 3] {
        for s in &self.steps { let o = s.apply(p, &mut glow, self.c); p = if s.amount < 1.0 { [mix(p[0], o[0], s.amount), mix(p[1], o[1], s.amount), mix(p[2], o[2], s.amount)] } else { o }; }
        if self.vignette != 0.0 {
            let k = smooth(0.35, 1.15, far);
            if self.vignette < 0.0 { let g = 1.0 + self.vignette * 0.85 * k; for c in &mut p { *c *= g; } } else { for c in &mut p { *c = mix(*c, 1.0, self.vignette * 0.85 * k); } }
        }
        p
    }
}
fn look_up(t: &[f32], x: f32) -> f32 { let x = x.clamp(0.0, 1.0) * N as f32; let i = (x as usize).min(N - 1); mix(t[i], t[i + 1], x - i as f32) }
impl Step {
    #[inline]
    fn apply(&self, mut p: [f32; 3], glow: &mut f32, c: &Curves) -> [f32; 3] {
        if let Some((g, knee)) = self.lin {
            let f = |v: f32, g: f32| { let x = c.linear(v) * g; c.encode(if x > knee && knee < 1.0 { let r = 1.0 - knee; knee + r * (1.0 - (-(x - knee) / r).exp()) } else { x }) };
            p = [f(p[0], g[0]), f(p[1], g[1]), f(p[2], g[2])];
            *glow = f(*glow, luma(g)).min(1.0);
        }
        if self.shadows != 0.0 || self.highlights != 0.0 {
            // The surroundings decide, so details inside a shadow keep their own contrast.
            let b = glow.max(0.004);
            let up = self.shadows * 0.62 * (1.0 - smooth(0.0, 0.6, b)) * b.sqrt() * (1.0 - b);
            let down = self.highlights * 0.42 * smooth(0.35, 1.0, b) * b;
            let n = (b + up + down).clamp(0.0, 1.2);
            let k = n / b;
            for c in &mut p { *c *= k; }
            *glow = n;
        }
        if self.clarity != 0.0 {
            let y = luma(p);
            let mid = 1.0 - (2.0 * y.clamp(0.0, 1.0) - 1.0).powi(2);
            let d = (y - *glow).clamp(-0.35, 0.35) * self.clarity * 0.8 * mid;
            let k = ((y + d) / y.max(0.004)).clamp(0.2, 3.0);
            for c in &mut p { *c *= k; }
        }
        if let Some(t) = &self.table { p = [look_up(&t[0], p[0]), look_up(&t[1], p[1]), look_up(&t[2], p[2])]; }
        if self.gray > 0.0 { let y = luma(p); for c in &mut p { *c = mix(*c, y, self.gray); } }
        if self.saturation != 0.0 || self.vibrance != 0.0 {
            let y = luma(p);
            let (hi, lo) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
            let s = if hi > 0.004 { (hi - lo) / hi } else { 0.0 };
            // Pale colours gain most, skin gains little.
            let skin = if p[0] > p[1] && p[1] > p[2] { smooth(0.1, 0.45, s) * (1.0 - smooth(0.45, 0.85, s)) } else { 0.0 };
            let k = (1.0 + self.saturation) * (1.0 + self.vibrance * (1.0 - s) * (1.0 - 0.6 * skin));
            for c in &mut p { *c = y + (*c - y) * k; }
        }
        if let Some((d, l)) = self.tint { let y = luma(p).clamp(0.0, 1.0); for i in 0..3 { p[i] += d[i] * (1.0 - y) * 4.0 * y.min(0.25) + l[i] * y; } }
        p
    }
}

/// Settings that bring out a picture without overdoing it, from its histogram (256 values of brightness).
pub fn auto(hist: &[u64; 256], cast: [f32; 3]) -> [f32; 14] {
    let n: u64 = hist.iter().sum::<u64>().max(1);
    let at = |k: f64| { let mut s = 0; for (i, v) in hist.iter().enumerate() { s += v; if s as f64 >= n as f64 * k { return i as f32 / 255.0; } } 1.0 };
    let (lo, mid, hi) = (at(0.005), at(0.5), at(0.995));
    let mut a = [0.0; 14];
    a[BLACKS] = (-(lo - 0.02).max(0.0) * 420.0).clamp(-60.0, 0.0);
    a[WHITES] = ((0.97 - hi).max(0.0) * 220.0).clamp(0.0, 60.0);
    // The middle moves part of the way towards a normal one. Night stays night.
    let m = ((0.45f32 / mid.clamp(0.08, 0.9)).log2() * 22.0).clamp(-25.0, 35.0);
    a[EXPOSURE] = if mid < 0.1 { m * 0.4 } else { m };
    a[SHADOWS] = ((0.2 - at(0.15)).max(0.0) * 130.0).clamp(0.0, 25.0);
    a[HIGHLIGHTS] = (-(at(0.9) - 0.8).max(0.0) * 130.0).clamp(-25.0, 0.0);
    a[CONTRAST] = ((0.55 - (at(0.9) - at(0.1))).max(0.0) * 40.0).clamp(0.0, 15.0);
    a[VIBRANCE] = 12.0;
    // A slight cast in the greys is taken back by half.
    let k = cast[0] - cast[2];
    if k.abs() < 0.12 { a[WARMTH] = (-k * 170.0).clamp(-12.0, 12.0); }
    a.map(|v| v.round())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn one(f: impl Fn(&mut Recipe)) -> Tone { let mut r = Recipe::default(); f(&mut r); Tone::new(&r) }
    #[test]
    fn nothing_set_changes_nothing() {
        let t = one(|_| {});
        assert!(t.plain);
        for i in 0..=255 { let v = i as f32 / 255.0; assert_eq!(t.apply([v, 0.5, 1.0 - v], 0.5, 0.9), [v, 0.5, 1.0 - v]); }
    }
    #[test]
    fn sliders_do_what_they_say() {
        let g = |t: &Tone, v: f32| luma(t.apply([v; 3], v, 0.0));
        for i in [EXPOSURE, CONTRAST, HIGHLIGHTS, SHADOWS, WHITES, BLACKS] {
            for amount in [-100.0, -50.0, 50.0, 100.0] {
                let t = one(|r| r.adjust[i] = amount);
                let mut last = -1.0;
                // Never turns a brighter grey into a darker one, never leaves the range badly.
                for k in 0..=200 { let y = g(&t, k as f32 / 200.0); assert!(y >= last - 2e-3 && (-0.05..1.25).contains(&y), "{} {amount} at {k}: {y} after {last}", ADJUST[i]); last = y; }
            }
        }
        let t = |i: usize, v: f32| one(move |r| r.adjust[i] = v);
        assert!(g(&t(EXPOSURE, 50.0), 0.4) > 0.5 && g(&t(EXPOSURE, -50.0), 0.4) < 0.32);
        assert!(g(&t(SHADOWS, 100.0), 0.15) > 0.2 && (g(&t(SHADOWS, 100.0), 0.9) - 0.9).abs() < 0.01);
        assert!(g(&t(HIGHLIGHTS, -100.0), 0.9) < 0.75 && (g(&t(HIGHLIGHTS, -100.0), 0.2) - 0.2).abs() < 0.01);
        assert!(g(&t(WHITES, 60.0), 0.9) > 0.95 && (g(&t(WHITES, 60.0), 0.1) - 0.1).abs() < 0.01);
        assert!(g(&t(BLACKS, -60.0), 0.08) < 0.03 && (g(&t(BLACKS, -60.0), 0.9) - 0.9).abs() < 0.01);
        assert!(g(&t(CONTRAST, 60.0), 0.75) > 0.8 && g(&t(CONTRAST, 60.0), 0.25) < 0.2);
        let w = t(WARMTH, 60.0).apply([0.5; 3], 0.5, 0.0);
        assert!(w[0] > 0.52 && w[2] < 0.46 && (luma(w) - 0.5).abs() < 0.03, "{w:?}");
        let s = t(SATURATION, -100.0).apply([0.8, 0.3, 0.2], 0.5, 0.0);
        assert!((s[0] - s[1]).abs() < 1e-5 && (s[1] - s[2]).abs() < 1e-5);
        let v = t(VIGNETTE, -100.0);
        assert!(v.apply([0.5; 3], 0.5, 0.0)[0] == 0.5 && v.apply([0.5; 3], 0.5, 1.0)[0] < 0.25);
    }
    #[test]
    fn looks_are_restrained() {
        for (i, l) in LOOKS.iter().enumerate() {
            let t = one(|r| r.filter = (i as u8 + 1, 100.0));
            let none = one(|r| r.filter = (i as u8 + 1, 0.0));
            assert!(none.plain, "{}", l.name);
            for v in [0.0f32, 0.2, 0.5, 0.8, 1.0] { let o = t.apply([v; 3], v, 0.0); assert!(o.iter().all(|c| (-0.06..=1.08).contains(c) && (c - v).abs() < 0.2), "{} {v} {o:?}", l.name); }
        }
    }
    #[test]
    fn glow_follows_edges() {
        let (w, h) = (256, 100);
        let px: Vec<u8> = (0..w * h).flat_map(|i| { let v = if i % w < 128 { 40 } else { 220 }; [v, v, v, 255] }).collect();
        let g = Glow::new(&px, w, h);
        assert!((g.at(0.2, 0.5) - 40.0 / 255.0).abs() < 0.01 && (g.at(0.8, 0.5) - 220.0 / 255.0).abs() < 0.01);
        // Close to the edge it still belongs to its own side: that is what prevents halos.
        assert!(g.at(0.47, 0.5) < 0.24 && g.at(0.53, 0.5) > 0.78, "{} {}", g.at(0.47, 0.5), g.at(0.53, 0.5));
    }
}
