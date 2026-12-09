use cp_core::{jpeg::*, source::*, turbo};
use std::sync::{atomic::AtomicBool, Arc};

pub fn rng(s: &mut u64) -> u64 { *s ^= *s << 13; *s ^= *s >> 7; *s ^= *s << 17; *s }

fn picture(w: usize, h: usize, seed: u64) -> Vec<u8> {
    let mut s = seed * 7919 + 1;
    let mut v = vec![255u8; w * h * 4];
    for y in 0..h { for x in 0..w {
        let o = (y * w + x) * 4;
        // flat areas, gradients and noise, like a star field
        let flat = (x / 97 + y / 61) % 3 == 0;
        let n = if flat { 0 } else { (rng(&mut s) % 60) as i32 };
        v[o] = (x as i32 * 255 / w as i32 + n).clamp(0, 255) as u8;
        v[o + 1] = (y as i32 * 255 / h as i32 + n * 2).clamp(0, 255) as u8;
        v[o + 2] = if flat { 20 } else { ((x ^ y) & 255) as u8 };
    } }
    for _ in 0..w * h / 900 { let o = (rng(&mut s) as usize % (w * h)) * 4; v[o..o + 3].fill(255); }
    v
}

fn check(data: Vec<u8>, seed: u64, chunk: usize, what: &str) {
    let reference = turbo::decode(&data, 1 << 34).unwrap();
    let src = MemSource(Arc::new(data));
    let mut meta = Meta::default();
    let hd = parse(&src, &mut meta).unwrap();
    assert_eq!((hd.w, hd.h), (reference.w, reference.h));
    let mut seen = 0;
    let cancel = AtomicBool::new(false);
    let mut cb = |first: usize, d: &[i16], _a: [i16; 3]| { assert_eq!(first, seen, "{what}"); seen += d.len() / hd.comps.iter().map(|c| c.h * c.v).sum::<usize>(); };
    let idx = build_index(&hd, &src, &mut IndexJob { threads: 4, chunk, cancel: &cancel, on_dc: &mut cb }).unwrap();
    assert_eq!(seen, idx.total, "{what}");
    assert!(!idx.damaged, "{what}");
    let mut s = seed + 3;
    let mut sc = Scratch::default();
    for i in 0..40 {
        let (w, h) = if i == 0 { (hd.w, hd.h) } else { (1 + rng(&mut s) as usize % hd.w.min(700), 1 + rng(&mut s) as usize % hd.h.min(300)) };
        let (x, y) = match i { 0 => (0, 0), 1 => (hd.w - w, hd.h - h), _ => (rng(&mut s) as usize % (hd.w - w + 1), rng(&mut s) as usize % (hd.h - h + 1)) };
        let mut out = vec![0u8; w * h * 4];
        assert!(decode_region(&hd, &idx, &src, x, y, w, h, &mut out, w * 4, &mut sc).unwrap(), "{what}");
        for r in 0..h {
            let (a, b) = (&out[r * w * 4..][..w * 4], &reference.rgba[((y + r) * hd.w + x) * 4..][..w * 4]);
            if a != b { let c = a.iter().zip(b).position(|(p, q)| p != q).unwrap(); panic!("{what}: region {x},{y} {w}x{h} differs at px {},{} got {:?} want {:?}", x + c / 4, y + r, &a[c / 4 * 4..][..4], &b[c / 4 * 4..][..4]); }
        }
    }
}

#[test]
fn bit_exact_with_libjpeg_turbo() {
    for (i, sub) in [turbo::Sub::S444, turbo::Sub::S422, turbo::Sub::S420, turbo::Sub::Gray, turbo::Sub::S440].into_iter().enumerate() {
        for (j, (w, h)) in [(1500, 900), (1, 1), (2, 3), (5, 17), (33, 8), (1001, 777), (16, 1600), (4001, 31)].into_iter().enumerate() {
            for (rows, q) in [(0, 90), (1, 95), (3, 40), (0, 12)] {
                let d = turbo::encode(&picture(w, h, (i * 10 + j) as u64), w, h, w * 4, &turbo::EncOpts { quality: q, sub, optimize: q == 40, restart_rows: rows, icc: None }).unwrap();
                for chunk in [3_000, 70_000, 1 << 22] { check(d.clone(), i as u64, chunk, &format!("{sub:?} {w}x{h} rst {rows} q{q} chunk {chunk}")); }
            }
        }
    }
}

#[test]
fn damaged_files_never_panic() {
    let base = turbo::encode(&picture(700, 500, 5), 700, 500, 2800, &turbo::EncOpts { quality: 85, sub: turbo::Sub::S420, optimize: false, restart_rows: 0, icc: None }).unwrap();
    let rst = turbo::encode(&picture(700, 500, 5), 700, 500, 2800, &turbo::EncOpts { quality: 85, sub: turbo::Sub::S444, optimize: false, restart_rows: 1, icc: None }).unwrap();
    let mut s = 99;
    let mut sc = Scratch::default();
    for n in 0..1500 {
        let mut d = if n % 2 == 0 { base.clone() } else { rst.clone() };
        for _ in 0..1 + rng(&mut s) % 20 { let i = rng(&mut s) as usize % d.len(); d[i] = rng(&mut s) as u8; }
        if n % 5 == 0 { let l = rng(&mut s) as usize % d.len(); d.truncate(l); }
        let src = MemSource(Arc::new(d));
        let Ok(hd) = parse(&src, &mut Meta::default()) else { continue };
        if hd.w * hd.h > 4_000_000 { continue; }
        let cancel = AtomicBool::new(false);
        let Ok(idx) = build_index(&hd, &src, &mut IndexJob { threads: 2, chunk: 9000, cancel: &cancel, on_dc: &mut |_, _, _| {} }) else { continue };
        let mut out = vec![0; hd.w * hd.h * 4];
        let _ = decode_region(&hd, &idx, &src, 0, 0, hd.w, hd.h, &mut out, hd.w * 4, &mut sc);
    }
}

/// Every chunk border is a guess that has to be corrected, so test very many borders.
#[test]
fn many_chunk_borders_are_exact() {
    for (i, sub) in [turbo::Sub::S444, turbo::Sub::S420, turbo::Sub::S422].into_iter().enumerate() {
        for (q, opt) in [(90, true), (60, false), (97, true)] {
            let d = turbo::encode(&picture(2048, 1536, 40 + i as u64), 2048, 1536, 8192, &turbo::EncOpts { quality: q, sub, optimize: opt, restart_rows: 0, icc: None }).unwrap();
            for chunk in (3000..7000).step_by(331) { check(d.clone(), 1, chunk, &format!("{sub:?} q{q} {opt} chunk {chunk}")); }
        }
    }
}

fn run(d: Vec<u8>, chunk: usize, threads: usize) -> Option<(Vec<u8>, usize, usize, bool)> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let src = MemSource(Arc::new(d));
        let r = parse(&src, &mut Meta::default()).ok().and_then(|hd| {
            let c = AtomicBool::new(false);
            let idx = build_index(&hd, &src, &mut IndexJob { threads, chunk, cancel: &c, on_dc: &mut |_, _, _| {} }).ok()?;
            let mut out = vec![0; hd.w * hd.h * 4];
            let _ = decode_region(&hd, &idx, &src, 0, 0, hd.w, hd.h, &mut out, hd.w * 4, &mut Scratch::default());
            Some((out, hd.w, hd.h, idx.damaged))
        });
        let _ = tx.send(r);
    });
    rx.recv_timeout(std::time::Duration::from_secs(20)).expect("hangs")
}

#[test]
fn stray_markers_and_double_headers_neither_hang_nor_panic() {
    for rows in [0, 1] {
        let d = turbo::encode(&picture(1500, 900, 3), 1500, 900, 6000, &turbo::EncOpts { quality: 90, sub: turbo::Sub::S444, optimize: false, restart_rows: rows, icc: None }).unwrap();
        let start = parse(&MemSource(Arc::new(d.clone())), &mut Meta::default()).unwrap().scan_start as usize;
        for back in [1, 2, 5, 8, 40] { for threads in [2, 8] {
            let mut x = d.clone();
            let at = start + 5 * 20_000 - back;
            x[at] = 0xFF; x[at + 1] = 0xD9;
            assert!(run(x, 20_000, threads).unwrap().3);
        } }
        let sof = d.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
        let mut x = d[..sof + 19].to_vec();
        x.extend_from_slice(&d[sof..]);
        assert!(run(x, 20_000, 4).is_none());
    }
}

#[test]
fn one_damaged_interval_costs_only_itself() {
    let d = turbo::encode(&picture(1500, 1536, 3), 1500, 1536, 6000, &turbo::EncOpts { quality: 90, sub: turbo::Sub::S444, optimize: false, restart_rows: 1, icc: None }).unwrap();
    let good = run(d.clone(), 1 << 20, 4).unwrap().0;
    let mut s = 11;
    for chunk in [50_000, 1 << 20] { for _ in 0..20 {
        let mut x = d.clone();
        let (at, n) = (d.len() / 4 + rng(&mut s) as usize % (d.len() / 2), 40 + rng(&mut s) as usize % 400);
        x.drain(at..at + n);
        let (bad, w, h, _) = run(x, chunk, 4).unwrap();
        let wrong = (0..h).filter(|y| bad[y * w * 4..][..w * 4] != good[y * w * 4..][..w * 4]).count();
        assert!(wrong <= 24, "{wrong} rows wrong after losing {n} bytes at {at}, chunk {chunk}");
    } }
}
