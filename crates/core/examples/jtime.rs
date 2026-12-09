
use cp_core::{jpeg::*, source::*};
use std::sync::atomic::*;
use std::time::Instant;
fn main() {
    let p = std::env::args().nth(1).unwrap();
    let threads: usize = std::env::args().nth(2).map_or(16, |s| s.parse().unwrap());
    let t = Instant::now();
    let src = FileSource::open(p.as_ref()).unwrap();
    let mut meta = Meta::default();
    let hd = parse(&src, &mut meta).unwrap();
    println!("{}x{} samp {}x{} ri {} ycc {} icc {:?} thumb {:?} header {:?}", hd.w, hd.h, hd.hmax, hd.vmax, hd.ri, hd.is_ycc, meta.icc.map(|i| i.len()), meta.thumb, t.elapsed());
    for _ in 0..2 {
        let t = Instant::now();
        let c = AtomicBool::new(false);
        let mut dc = DcPlanes::new(&hd);
        let idx = build_index(&hd, &src, &mut IndexJob { threads, chunk: 1 << 20, cancel: &c, on_dc: &mut |f, d, a| dc.put(&hd, f, d, a) }).unwrap();
        println!("index {:?} {} KB damaged {}", t.elapsed(), idx.bytes() / 1024, idx.damaged);
        let t = Instant::now();
        let next = AtomicUsize::new(0);
        let rows = 256;
        std::thread::scope(|s| for _ in 0..threads { s.spawn(|| {
            let mut sc = Scratch::default();
            let mut out = vec![0u8; hd.w * rows * 4];
            loop {
                let y = next.fetch_add(rows, Ordering::Relaxed);
                if y >= hd.h { break }
                let h = rows.min(hd.h - y);
                assert!(decode_region(&hd, &idx, &src, 0, y, hd.w, h, &mut out, hd.w * 4, &mut sc).unwrap());
            }
        }); });
        let e = t.elapsed();
        println!("full decode {:?} = {:.0} MP/s", e, (hd.w * hd.h) as f64 / 1e6 / e.as_secs_f64());
        let mut sc = Scratch::default();
        let mut out = vec![0u8; 512 * 512 * 4];
        let (mut tot, mut mx) = (0.0, 0f64);
        for i in 0..200usize { let x = (i * 7919 * 512) % (hd.w - 512); let y = (i * 104729 * 31) % (hd.h - 512); let t = Instant::now(); decode_region(&hd, &idx, &src, x, y, 512, 512, &mut out, 2048, &mut sc).unwrap(); let e = t.elapsed().as_secs_f64() * 1e3; tot += e; mx = mx.max(e); }
        println!("random 512 tile avg {:.2} ms max {:.2} ms", tot / 200.0, mx);
    }
}
