//! Cutting parts out of an opened picture as it is shown: turned the right way, in sRGB, from the original.
use crate::decode::Opened;
use crate::open::each;
use crate::{color, orient};
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// x, y, width, height in pixels of the picture as shown.
pub type Area = [usize; 4];

pub fn size(o: &Opened, ori: u8) -> (usize, usize) { if ori >= 5 { (o.doc.h, o.doc.w) } else { (o.doc.w, o.doc.h) } }
/// The same area in the pixels of the file. Works in both directions: `to_shown` undoes it.
pub fn to_stored(o: u8, w: usize, h: usize, a: Area) -> Area { corners(a, |x, y| orient::source(o, w, h, x, y)) }
pub fn to_shown(o: u8, w: usize, h: usize, a: Area) -> Area { corners(a, |x, y| orient::shown(o, w, h, x, y)) }
fn corners(a: Area, f: impl Fn(usize, usize) -> (usize, usize)) -> Area {
    let (p, q) = (f(a[0], a[1]), f(a[0] + a[2] - 1, a[1] + a[3] - 1));
    [p.0.min(q.0), p.1.min(q.1), p.0.abs_diff(q.0) + 1, p.1.abs_diff(q.1) + 1]
}

/// Waits until the original can be read.
pub fn ready(o: &Opened, patience: Duration) -> Result<(), String> {
    let t = Instant::now();
    while !o.doc.ready.load(Ordering::Acquire) {
        if o.doc.cancel.load(Ordering::Relaxed) { return Err("The image was closed before it was read.".into()); }
        if o.doc.gave_up.load(Ordering::Relaxed) { return Err("The image could not be read.".into()); }
        if t.elapsed() > patience { return Err("The image is still loading.".into()); }
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

/// Original pixels, RGBA, sRGB.
pub fn read(o: &Opened, ori: u8, a: Area) -> Result<Vec<u8>, String> {
    let (w, h) = size(o, ori);
    if a[2] == 0 || a[3] == 0 || a[0] + a[2] > w || a[1] + a[3] > h { return Err("The area is outside the image.".into()); }
    if a[2] * a[3] > 300_000_000 { return Err("The area is too large.".into()); }
    let [x, y, sw, sh] = to_stored(ori, o.doc.w, o.doc.h, a);
    let mut px = vec![0u8; sw * sh * 4];
    let band = if o.doc.pic.wants_bands().is_some() { sh } else { 128 };
    let err = Mutex::new(None);
    let parts: Vec<Mutex<&mut [u8]>> = px.chunks_mut(band * sw * 4).map(Mutex::new).collect();
    each(std::thread::available_parallelism().map_or(8, |n| n.get()), parts.len(), &|i| {
        let mut p = parts[i].lock().unwrap();
        let rows = p.len() / (sw * 4);
        if let Err(e) = o.doc.pic.read(x, y + i * band, sw, rows, &mut p, sw * 4, &mut Default::default()) { *err.lock().unwrap() = Some(e); }
    });
    drop(parts);
    if let Some(e) = err.into_inner().unwrap() { return Err(e); }
    color::convert(&mut px, o.icc.as_ref().map(|i| i.as_slice()), None);
    Ok(orient::apply(&px, sw, sh, ori).0)
}
