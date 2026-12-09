//! skyradec <picture> <width> <height> <x> <y>: where a pixel points, from the tags only (no decoding). For files that carry their own reference pixel.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let n = |i: usize| a[i].parse::<f64>().unwrap();
    let tags = cp_core::sky::avm::read(std::path::Path::new(&a[1])).unwrap().expect("no sky tags");
    let s = cp_core::sky::Sky::direct(&tags, n(2) as usize, n(3) as usize).expect("a cut-out: use skyplace");
    let (r, d) = s.radec(n(4) + 0.5, n(5) + 0.5);
    println!("{r:.6} {d:.6} pixel {:.4}", s.pixel());
}
