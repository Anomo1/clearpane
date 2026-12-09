//! quick <files>: opens each, waits for the first rough picture and reads a few full-size tiles, without reading the rest.
use cp_core::{decode, pyramid::Work};
use std::{sync::{atomic::Ordering, Arc}, time::Instant};
fn main() {
    for f in std::env::args().skip(1) {
        let t = Instant::now();
        let name = std::path::Path::new(&f).file_name().unwrap().to_string_lossy().into_owned();
        let o = match decode::open(f.as_ref()) { Ok(o) => Arc::new(o), Err(e) => { println!("FAIL {name}: {e}"); continue } };
        o.doc.slow.store(true, Ordering::Relaxed);
        let head = t.elapsed().as_secs_f64();
        let o2 = o.clone();
        let h = std::thread::spawn(move || o2.prepare(16, &|| {}));
        let mut rough = None;
        while !(o.doc.ready.load(Ordering::Acquire) && (rough.is_some() || !o.doc.huge)) && !h.is_finished() { if rough.is_none() && o.doc.kept(o.doc.top(), 0, 0).is_some() { rough = Some(t.elapsed().as_secs_f64()); } std::thread::sleep(std::time::Duration::from_millis(3)); }
        let ready = t.elapsed().as_secs_f64();
        let mut ok = 0;
        let mut px = vec![0u8; 512 * 512 * 4];
        let (w, hh) = (o.doc.w.min(512), o.doc.h.min(512));
        for (a, b) in [(1, 2), (2, 3), (3, 1)] { let (x, y) = ((o.doc.w - w) * a / 4, (o.doc.h - hh) * b / 4); if matches!(o.doc.pic.read(x, y, w, hh, &mut px, 2048, &mut Work::default()), Ok(true)) { ok += 1; } }
        o.doc.cancel.store(true, Ordering::Relaxed);
        let r = h.join().unwrap();
        println!("{} {name}: {}x{} header {head:.2} s, rough {:.1} s, readable {ready:.1} s, tiles {ok}/3 at {:.1} s {}", if ok == 3 { "ok  " } else { "FAIL" }, o.doc.w, o.doc.h, rough.unwrap_or(-1.0), t.elapsed().as_secs_f64(), if o.doc.damaged.load(Ordering::Relaxed) { "DAMAGED" } else { "" });
        let _ = r;
    }
}
