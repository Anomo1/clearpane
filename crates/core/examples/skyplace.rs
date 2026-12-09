//! skyplace <picture> [x y]: reads the sky tags, places a cut-out against its full-size sibling, prints where a pixel points.
use cp_core::sky::{avm, place, Sky};
use std::time::{Duration, Instant};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let p = std::path::PathBuf::from(&a[1]);
    let t = Instant::now();
    let tags = avm::read(&p).unwrap().expect("no sky tags");
    let o = cp_core::decode::open(&p).unwrap();
    o.prepare(8, &|| {}).unwrap();
    let sky = match Sky::direct(&tags, o.doc.w, o.doc.h) {
        Some(s) => s,
        None => {
            // Build the overview here, like the app's loader would.
            let mut w = cp_core::pyramid::Work::default();
            while !o.doc.complete() { if !o.doc.build_step(&mut w) { std::thread::sleep(Duration::from_millis(5)); } }
            println!("overview {:.1}s", t.elapsed().as_secs_f64());
            let (s, score, sib) = place::locate(&p, &o, &tags, Duration::from_secs(600)).unwrap();
            println!("placed from {} score {score:.4}: {:?}", sib.display(), s.place);
            s
        }
    };
    println!("{:.1}s, pixel {:.4} arcsec", t.elapsed().as_secs_f64(), sky.pixel());
    if a.len() > 3 { let (x, y): (f64, f64) = (a[2].parse().unwrap(), a[3].parse().unwrap()); let (r, d) = sky.radec(x + 0.5, y + 0.5); println!("{x},{y} -> {r:.6} {d:.6}"); }
}
