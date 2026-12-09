use cp_core::{decode, loader::Loader};
use std::time::Instant;
fn main() {
    let p = std::env::args().nth(1).unwrap();
    let n: usize = std::env::args().nth(2).map_or(13, |s| s.parse().unwrap());
    let t = Instant::now();
    let o = decode::open(p.as_ref()).unwrap();
    o.prepare(16, &|| {}).unwrap();
    println!("prepared {:?}", t.elapsed());
    let l = Loader::new(n, Box::new(|| {}));
    let t = Instant::now();
    l.build(vec![o.doc.clone()]);
    while !o.doc.complete() { std::thread::sleep(std::time::Duration::from_millis(5)); }
    let e = t.elapsed();
    println!("built {:?} {:.0} MP/s", e, (o.doc.w * o.doc.h) as f64 / 1e6 / e.as_secs_f64());
}
