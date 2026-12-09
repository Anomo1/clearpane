//! Changing the size of a picture. Light is averaged, not numbers, so small bright things keep their brightness.
use crate::pyramid::{from_linear, to_linear};

#[derive(Clone, Copy, PartialEq)]
pub enum Filter {
    /// every source pixel counts by how much of it is covered
    Area,
    /// sharper, for exports and enlarging
    Lanczos,
}
fn weights(from: usize, to: usize, f: Filter) -> Vec<(usize, Vec<f32>)> {
    let s = from as f64 / to as f64;
    let wide = s.max(1.0);
    (0..to).map(|i| {
        let (c, r) = ((i as f64 + 0.5) * s, if f == Filter::Area { wide / 2.0 } else { 3.0 * wide });
        let (a, b) = ((c - r).floor().max(0.0) as usize, ((c + r).ceil() as usize).clamp(1, from));
        let a = a.min(b - 1);
        let mut v: Vec<f64> = (a..b).map(|j| match f {
            Filter::Area => ((j as f64 + 1.0).min(c + r) - (j as f64).max(c - r)).max(0.0),
            Filter::Lanczos => { let x = (j as f64 + 0.5 - c) / wide; if x.abs() < 1e-9 { 1.0 } else if x.abs() >= 3.0 { 0.0 } else { let p = std::f64::consts::PI * x; 3.0 * p.sin() * (p / 3.0).sin() / (p * p) } }
        }).collect();
        let t: f64 = v.iter().sum();
        for x in &mut v { *x /= t; }
        (a, v.into_iter().map(|x| x as f32).collect())
    }).collect()
}

/// RGBA in, RGBA out.
pub fn resize(px: &[u8], w: usize, h: usize, nw: usize, nh: usize, f: Filter) -> Vec<u8> {
    assert!(w > 0 && h > 0 && nw > 0 && nh > 0 && px.len() >= w * h * 4);
    if (w, h) == (nw, nh) { return px[..w * h * 4].to_vec(); }
    let (wx, wy) = (weights(w, nw, f), weights(h, nh, f));
    let mut mid = vec![0f32; nw * h * 4];
    rows(&mut mid, nw * 4, &|y, out| {
        let line: Vec<[f32; 4]> = px[y * w * 4..][..w * 4].chunks_exact(4).map(|p| { let a = p[3] as f32 / 255.0; [to_linear(p[0]) * a, to_linear(p[1]) * a, to_linear(p[2]) * a, a] }).collect();
        for (o, (a, k)) in out.chunks_exact_mut(4).zip(&wx) { let mut s = [0f32; 4]; for (p, k) in line[*a..].iter().zip(k) { for c in 0..4 { s[c] += p[c] * k; } } o.copy_from_slice(&s); }
    });
    let mut out = vec![0u8; nw * nh * 4];
    rows(&mut out, nw * 4, &|y, o| {
        let (a, k) = &wy[y];
        let mut s = vec![0f32; nw * 4];
        for (i, k) in k.iter().enumerate() { for (s, m) in s.iter_mut().zip(&mid[(a + i) * nw * 4..][..nw * 4]) { *s += m * k; } }
        for (o, s) in o.chunks_exact_mut(4).zip(s.chunks_exact(4)) {
            let a = s[3].clamp(0.0, 1.0);
            if a > 0.0 { for c in 0..3 { o[c] = from_linear(s[c] / a); } }
            o[3] = (a * 255.0 + 0.5) as u8;
        }
    });
    out
}
fn rows<T: Send>(v: &mut [T], stride: usize, f: &(dyn Fn(usize, &mut [T]) + Sync)) {
    let h = v.len() / stride;
    let n = std::thread::available_parallelism().map_or(4, |n| n.get()).min(h.div_ceil(32)).max(1);
    let per = h.div_ceil(n).max(1);
    std::thread::scope(|s| for (i, part) in v.chunks_mut(per * stride).enumerate() { s.spawn(move || for (r, row) in part.chunks_mut(stride).enumerate() { f(i * per + r, row) }); });
}
/// Every pixel becomes a block of k x k.
pub fn enlarge(px: &[u8], w: usize, h: usize, k: usize) -> Vec<u8> {
    let mut o = vec![0u8; w * h * k * k * 4];
    for (y, row) in o.chunks_exact_mut(w * k * 4).enumerate() { for (x, p) in row.chunks_exact_mut(4).enumerate() { p.copy_from_slice(&px[((y / k) * w + x / k) * 4..][..4]); } }
    o
}
/// The largest size with the same shape that fits, never larger than the original.
pub fn fit(w: usize, h: usize, max: usize) -> (usize, usize) {
    let k = (max as f64 / w.max(h) as f64).min(1.0);
    (((w as f64 * k).round() as usize).max(1), ((h as f64 * k).round() as usize).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flat_stays_flat_and_light_is_kept() {
        let flat: Vec<u8> = [90, 160, 33, 255].repeat(301 * 77);
        for f in [Filter::Area, Filter::Lanczos] { for (nw, nh) in [(100, 30), (7, 5), (640, 160), (1, 1)] { assert!(resize(&flat, 301, 77, nw, nh, f).chunks(4).all(|p| p == [90, 160, 33, 255]), "{nw}x{nh}"); } }
        // one white pixel in 4 x 4 black ones: 1/16 of the light is 71, not 16
        let mut a = [0, 0, 0, 255].repeat(16);
        a[20..23].fill(255);
        assert_eq!(resize(&a, 4, 4, 1, 1, Filter::Area), [71, 71, 71, 255]);
        // hidden colour of transparent pixels does not leak
        assert_eq!(resize(&[255, 0, 0, 255, 0, 255, 0, 0], 2, 1, 1, 1, Filter::Area), [255, 0, 0, 128]);
        assert_eq!(fit(55320, 57844, 1024), (979, 1024));
        assert_eq!(fit(100, 50, 1024), (100, 50));
    }
}
