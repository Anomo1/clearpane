//! Works out what the editor shows, on its own thread. Only the newest wish counts.
use super::*;
use cp_core::recipe::{Recipe, M3};
use cp_core::render::{render, render_photo, Frame, Src};
use cp_core::tone::Tone;
use std::sync::Condvar;

#[derive(Clone, PartialEq)]
pub struct Want {
    pub recipe: Recipe,
    /// the canvas around the crop, or the finished picture
    pub canvas: bool,
    pub before: bool,
    pub zoom: f64, pub off: (f64, f64),
    /// the part of the window that is needed: left, top, width, height
    pub area: [usize; 4],
    pub quick: bool,
    /// half as many pixels each way, when the processor cannot keep up with the hand
    pub half: bool,
    pub back: [u8; 3],
}
pub struct Shot { pub want: Want, /// BGRA
    pub px: Vec<u8>, pub size: (usize, usize), pub hist: Box<[[u32; 256]; 4]>, pub ms: f64 }
/// The photo with every filter, small and square, BGRA. The first one is without.
pub struct Looks { pub recipe: Recipe, pub side: usize, pub pics: Vec<Vec<u8>> }
#[derive(Default)]
struct State { want: Option<Want>, shot: Option<Shot>, look: Option<(Recipe, usize)>, looked: Option<(Recipe, usize)>, looks: Option<Looks>, quit: bool, error: Option<String> }
pub struct Preview { s: Arc<(Mutex<State>, Condvar)> }
impl Drop for Preview { fn drop(&mut self) { self.s.0.lock().unwrap().quit = true; self.s.1.notify_all(); } }

impl Preview {
    pub fn new(src: Arc<Src>, monitor: Option<Arc<Vec<u8>>>, tell: impl Fn() + Send + 'static) -> Preview {
        let s: Arc<(Mutex<State>, Condvar)> = Arc::default();
        let t = s.clone();
        std::thread::Builder::new().name("preview".into()).spawn(move || {
            // The photo without marks, so that drawing does not work it out again for every move.
            let mut bare = None;
            loop {
                let job = { let mut l = t.0.lock().unwrap(); loop { if l.quit { return; } if let Some(w) = l.want.take() { break Ok(w); } if let Some(k) = l.look.take() { break Err(k); } l = t.1.wait(l).unwrap(); } };
                let mon = monitor.as_ref().map(|m| m.as_slice());
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match job { Ok(w) => make(&src, w, mon, &mut bare).map(|s| (Some(s), None)), Err((r, n)) => looks(&src, r, n, mon).map(|l| (None, Some(l))) })).unwrap_or_else(|_| Err("Something went wrong.".into()));
                let mut l = t.0.lock().unwrap();
                match r { Ok((Some(x), _)) => l.shot = Some(x), Ok((_, x)) => l.looks = x, Err(e) => l.error = Some(e) }
                drop(l);
                tell();
            }
        }).expect("thread");
        Preview { s }
    }
    pub fn want(&self, w: Want) { self.s.0.lock().unwrap().want = Some(w); self.s.1.notify_all(); }
    pub fn take(&self) -> Option<Shot> { self.s.0.lock().unwrap().shot.take() }
    pub fn want_looks(&self, r: Recipe, side: usize) { let mut l = self.s.0.lock().unwrap(); let k = Some((r, side)); if l.looked != k { l.looked = k.clone(); l.look = k; drop(l); self.s.1.notify_all(); } }
    pub fn take_looks(&self) -> Option<Looks> { self.s.0.lock().unwrap().looks.take() }
    pub fn error(&self) -> Option<String> { self.s.0.lock().unwrap().error.take() }
}
/// From the canvas of the crop tool (its upper left corner is 0, 0) to the original.
pub fn canvas_map(s: &Src, r: &Recipe) -> M3 { let c = canvas(r, s.w as f64, s.h as f64); r.forward(s.w as f64, s.h as f64).inverse().after(&M3::shift(c[0], c[1])) }
/// What the crop tool shows: left, top, width, height around the middle.
pub fn canvas(r: &Recipe, w: f64, h: f64) -> [f64; 4] { if r.fill.is_some() { let b = r.bounds(w, h); return [b[0], b[1], b[2] - b[0], b[3] - b[1]]; } let (w, h) = r.turned(w, h); [-w / 2.0, -h / 2.0, w, h] }

fn looks(s: &Src, r: Recipe, side: usize, monitor: Option<&[u8]>) -> std::result::Result<Looks, String> {
    let (cw, ch) = r.cropped(s.w as f64, s.h as f64);
    let k = side as f64 / cw.min(ch) as f64;
    let (x, y) = ((cw as f64 * k - side as f64) / 2.0, (ch as f64 * k - side as f64) / 2.0);
    let mut all = vec![];
    for i in 0..=cp_core::tone::LOOKS.len() { let q = Recipe { filter: (i as u8, 100.0), ..r.clone() }; all.extend(render(s, &q, &Tone::new(&q), &Frame::result(s, &q, x, y, side, side, k))?); }
    cp_core::color::convert(&mut all, s.o.icc.as_ref().map(|i| i.as_slice()), monitor);
    for p in all.chunks_exact_mut(4) { let a = p[3] as u32; for c in &mut p[..3] { *c = (*c as u32 * a / 255) as u8; } p.swap(0, 2); p[3] = 255; }
    Ok(Looks { recipe: r, side, pics: all.chunks_exact(side * side * 4).map(|c| c.to_vec()).collect() })
}
fn make(s: &Src, w: Want, monitor: Option<&[u8]>, bare: &mut Option<(Want, Vec<u8>)>) -> std::result::Result<Shot, String> {
    let t0 = std::time::Instant::now();
    let r = &w.recipe;
    let [x, y, fw, fh] = w.area;
    let screen = M3::scale(1.0 / w.zoom, 1.0 / w.zoom).after(&M3::shift(x as f64 - w.off.0, y as f64 - w.off.1));
    let (fw, fh, screen) = if w.half { let (a, b) = (fw.div_ceil(2), fh.div_ceil(2)); (a, b, screen.after(&M3::scale(fw as f64 / a as f64, fh as f64 / b as f64))) } else { (fw, fh, screen) };
    let mut f = if w.canvas {
        let (c, k) = (r.crop(s.w as f64, s.h as f64), canvas(r, s.w as f64, s.h as f64));
        // The corner darkening belongs to the crop, also while the rest is still visible.
        Frame { w: fw, h: fh, map: canvas_map(s, r).after(&screen), place: M3::scale(2.0 / c.w, 2.0 / c.h).after(&M3::shift(k[0] - c.x, k[1] - c.y)).after(&screen), quick: w.quick, outside: r.fill.unwrap_or([0; 4]), before: w.before }
    } else { let mut f = Frame::result(s, r, 0.0, 0.0, fw, fh, 1.0); f.map = r.to_source(s.w as f64, s.h as f64).after(&screen); let c = r.crop(s.w as f64, s.h as f64); f.place = M3::scale(2.0 / c.w, 2.0 / c.h).after(&M3::shift(-c.w / 2.0, -c.h / 2.0)).after(&screen); f.before = w.before; f };
    f.quick = w.quick;
    let t = Tone::new(r);
    let mut px = if r.marks.is_empty() { *bare = None; render_photo(s, r, &t, &f)? } else {
        let mut key = w.clone();
        key.recipe.marks.clear();
        if bare.as_ref().is_none_or(|b| b.0 != key) { *bare = Some((key, render_photo(s, r, &t, &f)?)); }
        bare.as_ref().unwrap().1.clone()
    };
    cp_core::marks::draw(s, r, &t, &f, &mut px)?;
    let mut hist = Box::new([[0u32; 256]; 4]);
    if !w.quick || fw * fh < 4_000_000 { for p in px.chunks_exact(4).step_by(3) { if p[3] > 0 { for c in 0..3 { hist[c + 1][p[c] as usize] += 1; } hist[0][((p[0] as u32 * 54 + p[1] as u32 * 183 + p[2] as u32 * 19) >> 8) as usize] += 1; } } }
    let icc = s.o.icc.as_ref().map(|i| i.as_slice());
    if icc.is_some() || monitor.is_some() {
        let rows = fw * 4 * 64;
        let parts: Vec<Mutex<&mut [u8]>> = px.chunks_mut(rows).map(Mutex::new).collect();
        cp_core::open::each(std::thread::available_parallelism().map_or(8, |n| n.get()), parts.len(), &|i| { cp_core::color::convert(&mut parts[i].lock().unwrap(), icc, monitor); });
    }
    let b = w.back.map(|v| v as u32);
    cp_core::open::each_row(&mut px, fw * 4, &|_, row| for p in row.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a < 255 { for c in 0..3 { p[c] = ((p[c] as u32 * a + b[c] * (255 - a) + 127) / 255) as u8; } p[3] = 255; }
        p.swap(0, 2);
    });
    Ok(Shot { want: w, px, size: (fw, fh), hist, ms: t0.elapsed().as_secs_f64() * 1e3 })
}
