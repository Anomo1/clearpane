//! dump <file> <out>: full decode through the normal path, as raw RGBA after "w h orientation bits kind frames" on stdout. With many files: one line each, no output file.
use cp_core::{decode, pyramid::Work};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let files: Vec<(String, Option<String>)> = if a.len() == 2 { vec![(a[0].clone(), Some(a[1].clone()))] } else { a.into_iter().map(|f| (f, None)).collect() };
    for (f, out) in files {
        match decode::open(f.as_ref()) {
            Err(e) => println!("error {e:?}"),
            Ok(o) => {
                if let Err(e) = o.prepare(8, &|| {}) { println!("error {e}"); continue; }
                let d = &o.doc;
                let mut v = vec![0u8; d.w * d.h * 4];
                let r = d.pic.read(0, 0, d.w, d.h, &mut v, d.w * 4, &mut Work::default());
                let mut n = 0;
                if let Some(a) = o.anim.lock().unwrap().as_mut() { while a.next().is_some() && n < 10000 { n += 1; } }
                println!("{} {} {} {} {} {} {:?} icc {}", d.w, d.h, o.orientation, o.bits, o.kind.name(), n, r, o.icc.is_some());
                if let Some(p) = out { std::fs::write(p, v).unwrap(); }
            }
        }
    }
}
