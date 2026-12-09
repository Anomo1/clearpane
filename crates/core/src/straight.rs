//! Finds out how crooked a photo is, from the long lines in it: horizons, walls, door frames.
use crate::render::Img;

/// The angle that makes it straight, up to 10 degrees. None when there are no clear lines.
pub fn find(g: &Img) -> Option<f64> {
    let (w, h) = (g.w, g.h);
    if w < 32 || h < 32 { return None; }
    let y: Vec<f32> = g.px.chunks_exact(4).map(|p| p[0] as f32 * 0.2126 + p[1] as f32 * 0.7152 + p[2] as f32 * 0.0722).collect();
    // Edges whose direction is close to level or upright. (x, y, strength)
    let (mut flat, mut tall) = (vec![], vec![]);
    let lim = 12f32.to_radians().tan();
    for j in 1..h - 1 { for i in 1..w - 1 {
        let a = |dx: isize, dy: isize| y[((j as isize + dy) as usize) * w + (i as isize + dx) as usize];
        let gx = (a(1, -1) + 2.0 * a(1, 0) + a(1, 1) - a(-1, -1) - 2.0 * a(-1, 0) - a(-1, 1)) / 8.0;
        let gy = (a(-1, 1) + 2.0 * a(0, 1) + a(1, 1) - a(-1, -1) - 2.0 * a(0, -1) - a(1, -1)) / 8.0;
        let m = gx.hypot(gy);
        if m < 4.0 { continue; }
        // Very strong edges count no more than strong ones, so one thing cannot decide alone.
        let s = m.min(24.0);
        if gx.abs() < gy.abs() * lim { flat.push((i as f32, j as f32, s)); } else if gy.abs() < gx.abs() * lim { tall.push((i as f32, j as f32, s)); }
    } }
    let thin = |v: Vec<(f32, f32, f32)>| { let n = v.len().div_ceil(40_000).max(1); v.into_iter().step_by(n).collect::<Vec<_>>() };
    let (flat, tall) = (thin(flat), thin(tall));
    if flat.len() + tall.len() < 300 { return None; }
    let size = (w as f64).hypot(h as f64) as usize + 4;
    // Along the right direction many edges fall into the same few lines.
    let score = |deg: f64| -> f64 {
        let (s, c) = (deg.to_radians().sin() as f32, deg.to_radians().cos() as f32);
        let one = |v: &[(f32, f32, f32)], f: &dyn Fn(f32, f32) -> f32| { let mut b = vec![0f32; size * 2]; for p in v { let r = f(p.0, p.1) + size as f32 * 0.5; let i = (r as usize).min(b.len() - 2); let k = r - i as f32; b[i] += p.2 * (1.0 - k); b[i + 1] += p.2 * k; } b.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() };
        one(&flat, &|x, y| y * c - x * s) + one(&tall, &|x, y| x * c + y * s)
    };
    let coarse: Vec<(f64, f64)> = (-40..=40).map(|i| i as f64 * 0.25).map(|a| (a, score(a))).collect();
    let best = *coarse.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let mut all: Vec<f64> = coarse.iter().map(|c| c.1).collect();
    all.sort_by(f64::total_cmp);
    if best.1 < all[all.len() / 2] * 1.12 || best.0.abs() > 9.8 { return None; }
    let fine = (-6..=6).map(|i| best.0 + i as f64 * 0.05).map(|a| (a, score(a))).max_by(|a, b| a.1.total_cmp(&b.1))?;
    Some(-fine.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_the_tilt() {
        let (w, h) = (900usize, 600usize);
        for tilt in [-7.3f64, -2.0, 0.0, 0.6, 4.4, 9.0] {
            let (s, c) = tilt.to_radians().sin_cos();
            // A wall with windows, seen crooked, with some noise.
            let px: Vec<u8> = (0..w * h).flat_map(|i| {
                let (x, y) = ((i % w) as f64 - 450.0, (i / w) as f64 - 300.0);
                let (u, v) = (x * c + y * s + 1000.0, -x * s + y * c + 1000.0);
                let win = (u % 160.0) > 60.0 && (v % 130.0) > 50.0;
                let n = ((i * 7919) ^ (i / 13)) % 17;
                let b = if win { 60 } else { 170 } + n as i32;
                [b as u8, b as u8, (b - 10) as u8, 255]
            }).collect();
            let a = find(&Img { w, h, px }).unwrap();
            assert!((a + tilt).abs() < 0.12, "{tilt}: {a}");
        }
        // Nothing to hold on to.
        let px: Vec<u8> = (0..w * h).flat_map(|i| { let n = ((i * 7919) ^ (i * i / 31) ^ (i / 900 * 271)) % 60; [100 + n as u8, 100, 90, 255] }).collect();
        assert_eq!(find(&Img { w, h, px }), None);
    }
}
