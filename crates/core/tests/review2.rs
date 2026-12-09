//! Every bug the second review found, as a file that used to trigger it.
use cp_core::decode::{open_source, Kind, Opened};
use cp_core::source::MemSource;
use cp_core::{cache, crop, turbo};
use std::sync::atomic::Ordering;
use std::sync::Arc;

fn open(b: Vec<u8>, k: Kind) -> Result<Opened, cp_core::decode::OpenError> { open_source(Box::new(MemSource(Arc::new(b))), k, "") }
/// Little-endian TIFF, one strip per `data` entry. None = left out.
fn tiff(w: u32, h: u32, rps: u32, comp: u32, data: &[Option<Vec<u8>>]) -> Vec<u8> {
    let mut b = b"II*\0\0\0\0\0\0\0\0\0\0\0\0\0".to_vec();
    let (mut off, mut cnt) = (vec![], vec![]);
    for d in data { match d { Some(d) => { off.push(b.len() as u32); cnt.push(d.len() as u32); b.extend(d); } None => { off.push(0); cnt.push(0); } } }
    let put = |b: &mut Vec<u8>, v: &[u32]| { let o = b.len() as u32; if v.len() == 1 { v[0] } else { for x in v { b.extend(x.to_le_bytes()); } o } };
    let (o, c) = (put(&mut b, &off), put(&mut b, &cnt));
    let at = b.len() as u32;
    b[4..8].copy_from_slice(&at.to_le_bytes());
    let n = data.len() as u32;
    let e = [(256, 1, w), (257, 1, h), (258, 1, 8), (259, 1, comp), (262, 1, 1), (273, n, o), (277, 1, 1), (278, 1, rps), (279, n, c)];
    b.extend((e.len() as u16).to_le_bytes());
    for (t, n, v) in e { b.extend((t as u16).to_le_bytes()); b.extend(4u16.to_le_bytes()); b.extend(n.to_le_bytes()); b.extend(v.to_le_bytes()); }
    b.extend([0; 4]);
    b
}
fn zlib(d: &[u8]) -> Vec<u8> { use std::io::Write; let mut e = flate2::write::ZlibEncoder::new(vec![], Default::default()); e.write_all(d).unwrap(); e.finish().unwrap() }
fn pixels(o: &Opened) -> Vec<u8> { o.prepare(4, &|| ()).unwrap(); let (w, h) = (o.doc.w, o.doc.h); let mut v = vec![0; w * h * 4]; let ok = o.doc.pic.read(0, 0, w, h, &mut v, w * 4, &mut Default::default()).unwrap(); if !ok { o.doc.damaged.store(true, Ordering::Relaxed); } v.chunks(4).map(|p| p[0]).collect() }

#[test]
fn photo_on_a_slow_drive() {
    let (w, h) = (4032, 3024);
    let px: Vec<u8> = (0..w * h).flat_map(|i| [(i % w / 16) as u8, (i / w / 12) as u8, 90, 255]).collect();
    let j = turbo::encode(&px, w, h, w * 4, &turbo::EncOpts { quality: 90, sub: turbo::Sub::S420, optimize: false, restart_rows: 1, icc: None }).unwrap();
    let o = open(j, Kind::Jpeg).unwrap();
    o.doc.slow.store(true, Ordering::Relaxed);
    o.prepare(8, &|| ()).unwrap();
    assert!(o.doc.ready.load(Ordering::Relaxed));
}
#[test]
fn short_strips_are_shown_and_reported() {
    let s: Vec<u8> = (0..6400).map(|i| (i / 64) as u8 | 128).collect();
    let z = zlib(&s);
    for part in [z.len() * 3 / 4, z.len() / 3] {
        let o = open(tiff(64, 200, 100, 8, &[Some(z.clone()), Some(z[..part].to_vec())]), Kind::Tiff).unwrap();
        let v = pixels(&o);
        assert!(o.doc.damaged.load(Ordering::Relaxed), "{part}");
        assert_eq!(&v[..6400], &s[..]);
        assert_eq!(&v[6400..6400 + 640], &s[..640], "the readable rows are kept");
    }
    let o = open(tiff(64, 200, 100, 8, &[Some(z.clone()), Some(z)]), Kind::Tiff).unwrap();
    pixels(&o);
    assert!(!o.doc.damaged.load(Ordering::Relaxed));
}
#[test]
fn left_out_strips_are_empty() {
    let o = open(tiff(64, 200, 100, 1, &[None, Some(vec![77; 6400])]), Kind::Tiff).unwrap();
    let v = pixels(&o);
    assert!(v[..6400].iter().all(|&b| b == 0) && v[6400..].iter().all(|&b| b == 77));
}
#[test]
fn impossible_sizes_are_refused() {
    assert!(open(tiff(4_000_000, 12_288, 256, 8, &vec![None; 48]), Kind::Tiff).is_err());
    let mut p = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    p.extend(900_000u32.to_be_bytes()); p.extend(900_000u32.to_be_bytes()); p.extend([16, 6, 0, 0, 0, 0, 0, 0, 0]);
    p.extend([0, 0, 0, 4]); p.extend(b"IDATabcd"); p.extend([0; 4]);
    assert!(open(p, Kind::Png).is_err());
}
#[test]
fn damaged_progressive_is_reported() {
    let (w, h) = (9000, 6000);
    let px: Vec<u8> = (0..w * h).flat_map(|i| [(i % 251) as u8, (i / w / 24) as u8, 90, 255]).collect();
    let j = turbo::encode(&px, w, h, w * 4, &turbo::EncOpts { quality: 60, sub: turbo::Sub::S420, optimize: true, restart_rows: 0, icc: None }).unwrap();
    let (b, bad) = turbo::to_baseline(&j).unwrap();
    assert!(!bad && b.len() > 1000);
    assert!(turbo::to_baseline(&j[..j.len() / 2]).unwrap().1);
}
#[test]
fn a_full_drive_does_not_empty_the_cache() {
    let d = std::env::temp_dir().join(format!("cp-cache-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("a.over"), [0; 1000]).unwrap();
    assert!(!cache::make_room(&d, 10, &cache::Limits { max: 1 << 30, min_free: u64::MAX / 2 }));
    assert!(!cache::make_room(&d, 2 << 30, &cache::Limits { max: 1 << 30, min_free: 0 }));
    assert!(d.join("a.over").exists());
    assert!(cache::make_room(&d, 500, &cache::Limits { max: 1200, min_free: 0 }) && !d.join("a.over").exists());
    let _ = std::fs::remove_dir_all(&d);
}
#[test]
fn crops_are_the_shown_pixels() {
    let (w, h) = (3001, 2003);
    let px: Vec<u8> = (0..w * h).flat_map(|i| [(i % w) as u8, (i / w) as u8, ((i % w) >> 8 | (i / w) >> 8 << 4) as u8, 255]).collect();
    let o = Opened::new(cp_core::pyramid::Doc::new(Box::new(cp_core::pyramid::MemPicture { w, h, px: px.clone(), alpha: false })), Kind::Png, 1);
    o.prepare(4, &|| ()).unwrap();
    for ori in 1..=8 {
        let (full, fw, fh) = cp_core::orient::apply(&px, w, h, ori);
        assert_eq!(crop::size(&o, ori), (fw, fh));
        for a in [[0, 0, 1, 1], [17, 900, 300, 301], [fw - 5, fh - 400, 5, 400]] {
            let c = crop::read(&o, ori, a).unwrap();
            for y in 0..a[3] { assert_eq!(&c[y * a[2] * 4..][..a[2] * 4], &full[((a[1] + y) * fw + a[0]) * 4..][..a[2] * 4], "{ori} {a:?}"); }
            assert_eq!(crop::to_shown(ori, w, h, crop::to_stored(ori, w, h, a)), a);
        }
    }
    assert!(crop::read(&o, 1, [3000, 0, 2, 1]).is_err());
}

/// A few bytes of SVG that ask for 160 GB.
#[test]
fn an_enormous_svg_stays_small() {
    let f = std::env::temp_dir().join(format!("cp-big-{}.svg", std::process::id()));
    for (w, h) in [("4000000", "4000000"), ("1e30", "1"), ("1", "3e8")] {
        std::fs::write(&f, format!("<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}'><rect width='9' height='9'/></svg>")).unwrap();
        if let Ok(o) = cp_core::decode::open(&f) { assert!(o.doc.w <= 4096 && o.doc.h <= 4096); }
    }
    let _ = std::fs::remove_file(&f);
}
