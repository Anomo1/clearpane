//! skyfind <cut-out> <full-frame copy> <full w> <full h>: the crop matcher on two given files.
use cp_core::sky::place::{find, gray_of};
use std::time::Duration;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let open = |p: &str| { let o = cp_core::decode::open(std::path::Path::new(p)).unwrap(); o.prepare(8, &|| {}).unwrap(); o };
    let (c, s) = (open(&a[1]), open(&a[2]));
    let (cg, sg) = (gray_of(&c, 2048, true, Duration::from_secs(600)).unwrap(), gray_of(&s, a.get(5).map_or(2048, |v| v.parse().unwrap()), true, Duration::from_secs(600)).unwrap());
    println!("crop gray {}x{}, sib gray {}x{}", cg.w, cg.h, sg.w, sg.h);
    let r = find(&cg, c.doc.w as f64, c.doc.h as f64, &sg, (a[3].parse().unwrap(), a[4].parse().unwrap()));
    println!("{r:?}");
}
