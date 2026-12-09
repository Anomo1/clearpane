//! gen <huge.jpg> <out.tif|out.png> <rows>: rewrites a picture with the same structure as the Roman print files, in bands.
use cp_core::{decode, pyramid::Work};
use std::io::{Seek, SeekFrom, Write};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let o = decode::open(a[1].as_ref()).unwrap();
    o.prepare(16, &|| {}).unwrap();
    let (w, h) = (o.doc.w, o.doc.h.min(a[3].parse().unwrap()));
    let mut f = std::io::BufWriter::with_capacity(1 << 22, std::fs::File::create(&a[2]).unwrap());
    let rows = 128;
    let n = h.div_ceil(rows);
    let png = a[2].ends_with(".png");
    let strip = |i: usize| -> Vec<u8> {
        let k = rows.min(h - i * rows);
        let mut px = vec![0u8; w * k * 4];
        o.doc.pic.read(0, i * rows, w, k, &mut px, w * 4, &mut Work::default()).unwrap();
        let mut v = Vec::with_capacity((w * 3 + 1) * k);
        for r in px.chunks_exact(w * 4) {
            if png { v.push(1); }
            let (mut a, mut b, mut c) = (0u8, 0u8, 0u8);
            for p in r.chunks_exact(4) { v.extend([p[0].wrapping_sub(a), p[1].wrapping_sub(b), p[2].wrapping_sub(c)]); (a, b, c) = (p[0], p[1], p[2]); }
        }
        v
    };
    if png {
        let chunk = |f: &mut dyn Write, t: &[u8; 4], d: &[u8]| { let mut c = flate2::Crc::new(); c.update(t); c.update(d); f.write_all(&(d.len() as u32).to_be_bytes()).unwrap(); f.write_all(t).unwrap(); f.write_all(d).unwrap(); f.write_all(&c.sum().to_be_bytes()).unwrap(); };
        f.write_all(b"\x89PNG\r\n\x1a\n").unwrap();
        let mut hd = vec![]; hd.extend((w as u32).to_be_bytes()); hd.extend((h as u32).to_be_bytes()); hd.extend([8, 2, 0, 0, 0]);
        chunk(&mut f, b"IHDR", &hd);
        let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::new(1));
        for i in 0..n { z.write_all(&strip(i)).unwrap(); if z.get_ref().len() > 1 << 20 { let d = std::mem::take(z.get_mut()); chunk(&mut f, b"IDAT", &d); } }
        let d = z.finish().unwrap(); chunk(&mut f, b"IDAT", &d); chunk(&mut f, b"IEND", &[]);
        return;
    }
    f.write_all(b"II+\0\x08\0\0\0\0\0\0\0\0\0\0\0").unwrap();
    let (mut off, mut cnt, mut at) = (vec![], vec![], 16u64);
    for g in (0..n).collect::<Vec<_>>().chunks(12) {
        let parts: Vec<Vec<u8>> = std::thread::scope(|s| { let t: Vec<_> = g.iter().map(|&i| { let strip = &strip; s.spawn(move || { let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::new(1)); z.write_all(&strip(i)).unwrap(); z.finish().unwrap() }) }).collect(); t.into_iter().map(|t| t.join().unwrap()).collect() });
        for p in parts { f.write_all(&p).unwrap(); off.push(at); cnt.push(p.len() as u64); at += p.len() as u64; }
    }
    let (oo, co) = (at, at + 8 * n as u64);
    for v in off.iter().chain(&cnt) { f.write_all(&v.to_le_bytes()).unwrap(); }
    let ifd = co + 8 * n as u64;
    let e: Vec<(u16, u16, u64, [u8; 8])> = vec![(256, 4, 1, (w as u64).to_le_bytes()), (257, 4, 1, (h as u64).to_le_bytes()), (258, 3, 3, [8, 0, 8, 0, 8, 0, 0, 0]), (259, 3, 1, 8u64.to_le_bytes()), (262, 3, 1, 2u64.to_le_bytes()), (273, 16, n as u64, oo.to_le_bytes()), (277, 3, 1, 3u64.to_le_bytes()), (278, 4, 1, (rows as u64).to_le_bytes()), (279, 16, n as u64, co.to_le_bytes()), (284, 3, 1, 1u64.to_le_bytes()), (317, 3, 1, 2u64.to_le_bytes())];
    f.write_all(&(e.len() as u64).to_le_bytes()).unwrap();
    for (t, y, c, v) in e { f.write_all(&t.to_le_bytes()).unwrap(); f.write_all(&y.to_le_bytes()).unwrap(); f.write_all(&c.to_le_bytes()).unwrap(); f.write_all(&v).unwrap(); }
    f.write_all(&[0; 8]).unwrap();
    f.seek(SeekFrom::Start(8)).unwrap(); f.write_all(&ifd.to_le_bytes()).unwrap();
}
