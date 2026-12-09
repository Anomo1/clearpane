//! hugecheck <file> <reference jpg>: times the stages of opening a huge file, then compares random full-size regions with the reference.
use cp_core::{decode, loader::Loader, pyramid::Work};
use std::{sync::{atomic::Ordering, Arc}, time::Instant};
fn mem() -> usize { let o = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &format!("(Get-Process -Id {}).PeakWorkingSet64/1MB", std::process::id())]).output().unwrap(); String::from_utf8_lossy(&o.stdout).trim().split(['.', ',']).next().unwrap_or("0").parse().unwrap_or(0) }
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let t = Instant::now();
    let o = Arc::new(decode::open(a[1].as_ref()).unwrap_or_else(|e| { println!("{e}"); std::process::exit(1) }));
    print!("{}x{} {} open {:.0?}", o.doc.w, o.doc.h, o.kind.name(), t.elapsed());
    let (o2, t2) = (o.clone(), t);
    let h = std::thread::spawn(move || { o2.prepare(16, &|| {}).unwrap(); t2.elapsed() });
    while o.doc.kept(o.doc.top(), 0, 0).is_none() { std::thread::sleep(std::time::Duration::from_millis(2)); }
    print!(", first rough {:.2?}", t.elapsed());
    let l = Loader::new(13, Box::new(|| {}));
    if o.doc.ready.load(Ordering::Acquire) && a[1].ends_with("png") { h.join().unwrap(); } else { let p = h.join().unwrap(); print!(", prepared {p:.2?}"); l.build(vec![o.doc.clone()]); }
    while !o.doc.complete() { std::thread::sleep(std::time::Duration::from_millis(5)); }
    println!(", overview {:.2?}, damaged {}, peak {} MB", t.elapsed(), o.doc.damaged.load(Ordering::Relaxed), mem());
    if let Some(r) = a.get(2) {
        let r = decode::open(r.as_ref()).unwrap();
        r.prepare(16, &|| {}).unwrap();
        let (mut s, mut w, mut bad, mut worst) = (7u64, Work::default(), 0, 0.0f64);
        for _ in 0..60 {
            s ^= s << 13; s ^= s >> 7; s ^= s << 17;
            let (x, y) = (s as usize % (o.doc.w - 512), (s >> 32) as usize % (o.doc.h - 512));
            let (mut p, mut q) = (vec![0u8; 512 * 512 * 4], vec![0u8; 512 * 512 * 4]);
            let t = Instant::now();
            o.doc.pic.read(x, y, 512, 512, &mut p, 2048, &mut w).unwrap();
            worst = worst.max(t.elapsed().as_secs_f64());
            r.doc.pic.read(x, y, 512, 512, &mut q, 2048, &mut w).unwrap();
            if p != q { bad += 1; }
        }
        println!("  60 random tiles, {bad} differ, slowest {:.0} ms", worst * 1e3);
    }
}
