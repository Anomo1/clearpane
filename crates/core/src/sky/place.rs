//! Finding where a cut-out sits in the full picture, by matching it against a small full-frame copy in the same folder.
use super::avm::{self, Avm};
use super::wcs::{Place, Sky};
use crate::decode::Opened;
use crate::pyramid::{Key, Work, KEEP, PAD, TEX};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct Gray { pub w: usize, pub h: usize, pub px: Vec<f32> }

/// Box filter weights for shrinking `n` samples to `m` (each output sample averages the input it covers).
fn weights(n: usize, m: usize) -> Vec<(usize, Vec<f32>)> {
    let s = n as f64 / m as f64;
    (0..m).map(|i| {
        let (a, b) = (i as f64 * s, ((i + 1) as f64 * s).min(n as f64));
        let (i0, i1) = (a.floor() as usize, (b.ceil() as usize).min(n).max(a.floor() as usize + 1));
        let w: Vec<f32> = (i0..i1).map(|j| ((b.min(j as f64 + 1.0) - a.max(j as f64)).max(0.0) / (b - a).max(1e-9)) as f32).collect();
        (i0, w)
    }).collect()
}
impl Gray {
    pub fn from_rgba(px: &[u8], w: usize, h: usize) -> Gray { Gray { w, h, px: px.chunks_exact(4).map(|p| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32).collect() } }
    pub fn resize(&self, nw: usize, nh: usize) -> Gray {
        let (wx, wy) = (weights(self.w, nw), weights(self.h, nh));
        let mut mid = vec![0f32; nw * self.h];
        for y in 0..self.h { let row = &self.px[y * self.w..][..self.w]; for (x, (s, w)) in wx.iter().enumerate() { mid[y * nw + x] = w.iter().enumerate().map(|(k, v)| row[s + k] * v).sum(); } }
        let mut px = vec![0f32; nw * nh];
        for (y, (s, w)) in wy.iter().enumerate() { for (k, v) in w.iter().enumerate() { let r = &mid[(s + k) * nw..][..nw]; for x in 0..nw { px[y * nw + x] += r[x] * v; } } }
        Gray { w: nw, h: nh, px }
    }
    fn width(&self, nw: usize) -> Gray { self.resize(nw, ((self.h as f64 * nw as f64 / self.w as f64).round() as usize).max(1)) }
}

/// Sums over rectangles in constant time.
struct Integral { w: usize, s: Vec<f64>, q: Vec<f64> }
impl Integral {
    fn new(g: &Gray) -> Integral {
        let w = g.w + 1;
        let (mut s, mut q) = (vec![0f64; w * (g.h + 1)], vec![0f64; w * (g.h + 1)]);
        for y in 0..g.h { let (mut rs, mut rq) = (0f64, 0f64); for x in 0..g.w { let v = g.px[y * g.w + x] as f64; rs += v; rq += v * v; s[(y + 1) * w + x + 1] = s[y * w + x + 1] + rs; q[(y + 1) * w + x + 1] = q[y * w + x + 1] + rq; } }
        Integral { w, s, q }
    }
    fn rect(&self, v: &[f64], x: usize, y: usize, w: usize, h: usize) -> f64 { let r = self.w; v[(y + h) * r + x + w] - v[y * r + x + w] - v[(y + h) * r + x] + v[y * r + x] }
}
/// A template with its mean taken out.
struct Templ { w: usize, h: usize, z: Vec<f32>, norm: f64 }
impl Templ {
    fn new(g: Gray) -> Templ { let m = g.px.iter().map(|v| *v as f64).sum::<f64>() / g.px.len() as f64; let z: Vec<f32> = g.px.iter().map(|v| (*v as f64 - m) as f32).collect(); let norm = z.iter().map(|v| (*v as f64).powi(2)).sum::<f64>().sqrt(); Templ { w: g.w, h: g.h, z, norm } }
}
/// Normalised cross-correlation of the template at x, y.
fn ncc(img: &Gray, ii: &Integral, t: &Templ, x: usize, y: usize) -> f64 {
    let mut s = 0f64;
    for r in 0..t.h { let a = &img.px[(y + r) * img.w + x..][..t.w]; let b = &t.z[r * t.w..][..t.w]; s += a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>() as f64; }
    let n = (t.w * t.h) as f64;
    let (sum, sq) = (ii.rect(&ii.s, x, y, t.w, t.h), ii.rect(&ii.q, x, y, t.w, t.h));
    let var = (sq - sum * sum / n).max(0.0).sqrt();
    if var < 1e-6 || t.norm < 1e-6 { 0.0 } else { s / (t.norm * var) }
}

#[derive(Clone, Copy, Debug)]
struct Hit { score: f64, k: f64, x: f64, y: f64 }

/// Best position of the crop shrunk by `k` (crop pixels per full pixel) in `img`, which shows the full picture at `img.w / full.0`.
/// Searches top left corners `around` +/- `r` pixels of img, or everywhere.
fn best(img: &Gray, ii: &Integral, crop: &Gray, k: f64, full: (f64, f64), around: Option<(f64, f64)>, r: i64) -> Option<Hit> {
    let (sx, sy) = (img.w as f64 / full.0, img.h as f64 / full.1);
    let (tw, th) = ((crop.w as f64 / k * sx).round() as usize, (crop.h as f64 / k * sy).round() as usize);
    if tw < 6 || th < 6 || tw > img.w || th > img.h { return None; }
    let t = Templ::new(crop.resize(tw, th));
    let (mx, my) = ((img.w - tw) as i64, (img.h - th) as i64);
    let (xs, ys): (Vec<i64>, Vec<i64>) = match around { Some((x, y)) => (((x.round() as i64 - r).max(0)..=(x.round() as i64 + r).min(mx)).collect(), ((y.round() as i64 - r).max(0)..=(y.round() as i64 + r).min(my)).collect()), None => ((0..=mx).collect(), (0..=my).collect()) };
    let mut grid = vec![];
    let mut top: Option<Hit> = None;
    for &y in &ys { for &x in &xs { let s = ncc(img, ii, &t, x as usize, y as usize); grid.push(s); if top.is_none_or(|h| s > h.score) { top = Some(Hit { score: s, k, x: x as f64, y: y as f64 }); } } }
    let mut h = top?;
    // A parabola through the neighbours gives the position between pixels.
    let at = |x: i64, y: i64| { let (i, j) = (xs.iter().position(|v| *v == x)?, ys.iter().position(|v| *v == y)?); Some(grid[j * xs.len() + i]) };
    let (bx, by) = (h.x as i64, h.y as i64);
    if let (Some(l), Some(rr)) = (at(bx - 1, by), at(bx + 1, by)) { let d = l - 2.0 * h.score + rr; if d < 0.0 { h.x += (0.5 * (l - rr) / d).clamp(-0.5, 0.5); } }
    if let (Some(u), Some(dn)) = (at(bx, by - 1), at(bx, by + 1)) { let d = u - 2.0 * h.score + dn; if d < 0.0 { h.y += (0.5 * (u - dn) / d).clamp(-0.5, 0.5); } }
    Some(h)
}
fn in_parallel(ks: &[f64], f: &(dyn Fn(f64) -> Option<Hit> + Sync)) -> Vec<Hit> {
    let n = std::thread::available_parallelism().map_or(4, |n| n.get()).min(ks.len()).max(1);
    let out = std::sync::Mutex::new(vec![]);
    std::thread::scope(|s| for c in ks.chunks(ks.len().div_ceil(n)) { let out = &out; s.spawn(move || { let v: Vec<Hit> = c.iter().filter_map(|k| f(*k)).collect(); out.lock().unwrap().extend(v); }); });
    out.into_inner().unwrap()
}

/// Where `crop` (the cut-out, any size) sits in the full picture of size `full`, given `sib`, a full-frame copy.
/// `cw`, `ch` are the cut-out's real pixel size. Returns the place and how well it matched (1 is perfect).
pub fn find(crop: &Gray, cw: f64, ch: f64, sib: &Gray, full: (f64, f64)) -> Option<(Place, f64)> {
    // Crop pixels per full pixel: at least so much that the cut-out fits, at most ten times that.
    let k0 = (cw / full.0).max(ch / full.1);
    let mut ks = vec![];
    let mut k = k0;
    while k < k0 * 10.0 { ks.push(k); k *= 1.03; }
    let crop_px = |k: f64| k * crop.w as f64 / cw; // the same in pixels of the small crop image
    let levels: Vec<Gray> = [128usize, 512, 2048].iter().map(|w| if sib.w > *w { sib.width(*w) } else { sib.clone() }).collect();
    let ii: Vec<Integral> = levels.iter().map(Integral::new).collect();
    // 1. everywhere, at 128 pixels
    let mut hits = in_parallel(&ks, &|k| best(&levels[0], &ii[0], crop, crop_px(k), full, None, 0));
    hits.sort_by(|a, b| b.score.total_cmp(&a.score));
    hits.truncate(5);
    // 2. and 3. finer, near the best ones
    let mut found: Option<Hit> = None;
    for h in hits {
        let mut h = h;
        for (li, span, step, r) in [(1usize, 0.03, 0.005, 3i64), (2, 0.006, 0.0005, 3)] {
            let f = levels[li].w as f64 / levels[li - 1].w as f64;
            let at = (h.x * f, h.y * f);
            let k = h.k / crop.w as f64 * cw;
            let ks: Vec<f64> = (-((span / step) as i64)..=((span / step) as i64)).map(|i| k * (1.0 + i as f64 * step)).collect();
            let Some(b) = in_parallel(&ks, &|k| best(&levels[li], &ii[li], crop, crop_px(k), full, Some(at), r)).into_iter().max_by(|a, b| a.score.total_cmp(&b.score)) else { break };
            h = b;
        }
        if found.is_none_or(|f| h.score > f.score) && h.k > 0.0 { found = Some(h); }
    }
    let mut h = found?;
    let last = levels.len() - 1;
    // Releases are shrunk by halves: a scale within half a percent of one is taken as exact.
    let k = h.k / crop.w as f64 * cw;
    if let Some(nice) = [1.0, 0.5, 0.25, 0.125].into_iter().find(|n| (k / n - 1.0).abs() < 0.005) {
        if let Some(b) = best(&levels[last], &ii[last], crop, crop_px(nice), full, Some((h.x, h.y)), 3) { h = b; }
    }
    let k = h.k / crop.w as f64 * cw;
    let (sx, sy) = (levels[last].w as f64 / full.0, levels[last].h as f64 / full.1);
    Some((Place { k, ox: h.x / sx, oy: h.y / sy }, h.score))
}

/// Normalised cross-correlation of a patch without sums kept for the whole image (for big images).
fn ncc_direct(img: &Gray, t: &Templ, x: usize, y: usize) -> f64 {
    let (mut s, mut sum, mut sq) = (0f64, 0f64, 0f64);
    for r in 0..t.h {
        let a = &img.px[(y + r) * img.w + x..][..t.w];
        let b = &t.z[r * t.w..][..t.w];
        for (a, b) in a.iter().zip(b) { s += (*a * *b) as f64; sum += *a as f64; sq += (*a as f64) * (*a as f64); }
    }
    let n = (t.w * t.h) as f64;
    let var = (sq - sum * sum / n).max(0.0).sqrt();
    if var < 1e-6 || t.norm < 1e-6 { 0.0 } else { s / (t.norm * var) }
}
/// The last step, at the full detail of a larger copy: five patches of the cut-out are each found within a few pixels,
/// and the middle of their answers is taken. `sib` is the copy at its own size, `cg` the cut-out at any size of at least the copy's scale.
pub fn refine_patches(cg: &Gray, cw: f64, ch: f64, sib: &Gray, full: (f64, f64), p: Place) -> Option<(Place, f64)> {
    let (sx, sy) = (sib.w as f64 / full.0, sib.h as f64 / full.1);
    let c = cg.resize((cw / p.k * sx).round().max(1.0) as usize, (ch / p.k * sy).round().max(1.0) as usize);
    let n = 256usize;
    if c.w < n + 16 || c.h < n + 16 { return None; }
    let mut found: Vec<(f64, f64, f64)> = vec![];
    for (fx, fy) in [(0.5, 0.5), (0.2, 0.3), (0.8, 0.3), (0.2, 0.7), (0.8, 0.7)] {
        let (px, py) = (((c.w - n) as f64 * fx) as usize, ((c.h - n) as f64 * fy) as usize);
        let t = Templ::new(Gray { w: n, h: n, px: (0..n).flat_map(|r| c.px[(py + r) * c.w + px..][..n].to_vec()).collect() });
        let (ex, ey) = (p.ox * sx + px as f64, p.oy * sy + py as f64);
        let r = 6i64;
        let (mut grid, mut top) = (std::collections::HashMap::new(), (f64::MIN, 0i64, 0i64));
        for y in ey.round() as i64 - r..=ey.round() as i64 + r { for x in ex.round() as i64 - r..=ex.round() as i64 + r {
            if x < 0 || y < 0 || x as usize + n > sib.w || y as usize + n > sib.h { continue; }
            let s = ncc_direct(sib, &t, x as usize, y as usize);
            grid.insert((x, y), s);
            if s > top.0 { top = (s, x, y); }
        } }
        let (s, bx, by) = top;
        if s < 0.8 { continue; }
        let sub = |a: Option<&f64>, c: Option<&f64>| match (a, c) { (Some(a), Some(c)) if a - 2.0 * s + c < 0.0 => (0.5 * (a - c) / (a - 2.0 * s + c)).clamp(-0.5, 0.5), _ => 0.0 };
        let (x, y) = (bx as f64 + sub(grid.get(&(bx - 1, by)), grid.get(&(bx + 1, by))), by as f64 + sub(grid.get(&(bx, by - 1)), grid.get(&(bx, by + 1))));
        found.push(((x - px as f64) / sx, (y - py as f64) / sy, s));
    }
    if found.len() < 3 { return None; }
    let mid = |f: &dyn Fn(&(f64, f64, f64)) -> f64| { let mut v: Vec<f64> = found.iter().map(f).collect(); v.sort_by(f64::total_cmp); v[v.len() / 2] };
    Some((Place { k: p.k, ox: mid(&|v| v.0), oy: mid(&|v| v.1) }, mid(&|v| v.2)))
}

/// The whole picture in grey, at least `want` pixels wide where the picture has them, from its overview levels.
/// `drive`: build missing overview tiles here (for a picture nobody else is loading).
pub fn gray_of(o: &Opened, want: usize, drive: bool, patience: Duration) -> Result<Gray, String> {
    let d = &o.doc;
    crate::crop::ready(o, patience)?;
    let li = (0..d.levels.len()).rev().find(|&l| d.levels[l].w >= want.min(d.w)).unwrap_or(0);
    let t = Instant::now();
    let mut work = Work::default();
    if li >= KEEP {
        while !d.complete() {
            if d.cancel.load(Ordering::Relaxed) { return Err("The picture was closed.".into()); }
            if t.elapsed() > patience { return Err("The picture is still loading.".into()); }
            if !(drive && d.build_step(&mut work)) { std::thread::sleep(Duration::from_millis(20)); }
        }
    }
    let l = &d.levels[li];
    let mut g = Gray { w: l.w, h: l.h, px: vec![0.0; l.w * l.h] };
    let mut buf = vec![];
    for ty in 0..l.ty { for tx in 0..l.tx {
        let (tw, th) = l.tile_size(tx, ty);
        let mut tries = 0;
        while d.tile(Key { level: li as u8, x: tx as u16, y: ty as u16 }, &mut buf, &mut work).is_none() {
            tries += 1;
            if tries > 200 || d.cancel.load(Ordering::Relaxed) { return Err("Part of the picture could not be read.".into()); }
            std::thread::sleep(Duration::from_millis(10));
        }
        for r in 0..th { for c in 0..tw { let p = &buf[((r + PAD) * TEX + c + PAD) * 4..][..3]; g.px[(ty * 512 + r) * l.w + tx * 512 + c] = 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32; } }
    } }
    Ok(g)
}

const PICTURES: [&str; 6] = ["jpg", "jpeg", "tif", "tiff", "png", "webp"];

/// Full-frame pictures of the same sky in the folder, smallest file first.
pub fn siblings(p: &Path, a: &Avm) -> Vec<(PathBuf, Avm)> {
    let Some(dir) = p.parent() else { return vec![] };
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut v: Vec<(u64, PathBuf)> = rd.flatten().filter(|e| e.path() != p && PICTURES.contains(&crate::decode::ext_of(&e.path()).as_str())).filter_map(|e| Some((e.metadata().ok()?.len(), e.path()))).collect();
    v.sort();
    v.into_iter().take(40).filter_map(|(_, f)| { let s = avm::read(&f).ok()??; (s.crpix.is_some() && s.dim.is_some() && s.same_sky(a)).then_some((f, s)) }).collect()
}

/// The sky of a cut-out: finds a full-frame sibling, matches, and says how good the match is.
pub fn locate(p: &Path, crop: &Opened, a: &Avm, patience: Duration) -> Result<(Sky, f64, PathBuf), String> {
    // A copy only counts when its shape is the full picture's: press folders also hold crops that kept their reference pixel.
    let mut sibs = siblings(p, a).into_iter().filter_map(|(f, s)| {
        let o = crate::decode::open(&f).ok()?;
        Sky::direct(&s, o.doc.w, o.doc.h)?;
        Some((f, s, o))
    });
    let (sp, sa, so) = sibs.next().ok_or("This picture is cut from a larger one, and the larger one is not in the same folder. Put the full-size file next to it to place it on the sky.")?;
    let full = sa.dim.map(|d| (d[0], d[1])).ok_or("The full-size copy does not say its size.")?;
    so.prepare(2, &|| {})?;
    let sib = gray_of(&so, 2048, true, patience);
    so.doc.cancel.store(true, Ordering::Relaxed);
    let sib = sib?;
    let g = gray_of(crop, 2048, false, patience)?;
    let (mut place, mut score) = find(&g, crop.doc.w as f64, crop.doc.h as f64, &sib, full).ok_or("The picture could not be matched with the full-size one.")?;
    let mut from = sp;
    // Small copies are often shifted by a fraction of their own pixel (several pixels of the original): check against a larger copy when there is one.
    if let Some((bp, _, bo)) = sibs.find(|(_, _, o)| o.doc.w >= 2 * so.doc.w && o.doc.w <= 12000) {
        if bo.prepare(2, &|| {}).is_ok() {
            let big = gray_of(&bo, bo.doc.w, true, patience).ok();
            // the cut-out with at least as much detail as the larger copy shows of it
            let want = (crop.doc.w as f64 / place.k * bo.doc.w as f64 / full.0).ceil() as usize;
            let fine = gray_of(crop, want, false, patience).ok();
            if let (Some(big), Some(fine)) = (big, fine) {
                if let Some((p2, s2)) = refine_patches(&fine, crop.doc.w as f64, crop.doc.h as f64, &big, full, place) {
                    if s2 >= 0.85 && (p2.ox - place.ox).abs() < 40.0 && (p2.oy - place.oy).abs() < 40.0 { (place, from) = (p2, bp); score = score.max(s2); }
                }
            }
        }
        bo.doc.cancel.store(true, Ordering::Relaxed);
    }
    if score < 0.85 { return Err(format!("The picture does not match the full-size one well enough ({:.0}%).", score * 100.0)); }
    Ok((Sky::placed(&sa, place).ok_or("The full-size copy has no reference pixel.")?, score, from))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_a_cut_out_again() {
        // A made-up sky with blobs; cut a piece at 1/2 scale and find it.
        let (w, h) = (3000usize, 2000usize);
        let mut px = vec![0f32; w * h];
        let mut s = 12345u64;
        for _ in 0..900 { s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); let (cx, cy, r) = ((s >> 20) % w as u64, (s >> 40) % h as u64, 3 + (s >> 8) % 25); for y in cy.saturating_sub(r)..(cy + r).min(h as u64) { for x in cx.saturating_sub(r)..(cx + r).min(w as u64) { px[y as usize * w + x as usize] += 60.0; } } }
        let big = Gray { w, h, px };
        let (ox, oy, cw, ch) = (410usize, 237usize, 2200usize, 1300usize);
        let cut = Gray { w: cw, h: ch, px: (0..ch).flat_map(|y| big.px[(y + oy) * w + ox..][..cw].to_vec()).collect() };
        let half = cut.resize(cw / 2, ch / 2);
        let sib = big.resize(600, 400);
        let (p, score) = find(&half, (cw / 2) as f64, (ch / 2) as f64, &sib, (w as f64, h as f64)).unwrap();
        assert!(score > 0.9, "{score}");
        assert!((p.k - 0.5).abs() < 1e-9, "{p:?}");
        assert!((p.ox - ox as f64).abs() < 4.0 && (p.oy - oy as f64).abs() < 4.0, "{p:?}");
    }
}
