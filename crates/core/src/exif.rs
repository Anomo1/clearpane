//! Small, bounds-checked EXIF reader (works on the TIFF block behind "Exif\0\0").

#[derive(Default, Debug, Clone)]
pub struct Exif {
    pub orientation: u8,
    /// offset and length of the embedded preview inside the block
    pub thumb: Option<(usize, usize)>,
    pub fields: Vec<(&'static str, String)>,
    /// byte offset of the orientation value, so it can be changed in place
    pub orientation_at: Option<(usize, bool)>,
}

struct T<'a> { d: &'a [u8], be: bool }
impl T<'_> {
    fn u16(&self, o: usize) -> Option<u32> {
        let b: [u8; 2] = self.d.get(o..o.checked_add(2)?)?.try_into().ok()?;
        Some(if self.be { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) } as u32)
    }
    fn u32(&self, o: usize) -> Option<u32> {
        let b: [u8; 4] = self.d.get(o..o.checked_add(4)?)?.try_into().ok()?;
        Some(if self.be { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) })
    }
    fn data(&self, e: usize) -> Option<(u32, usize, usize)> {
        let (ty, n) = (self.u16(e + 2)?, self.u32(e + 4)? as usize);
        let size = match ty { 1 | 2 | 6 | 7 => 1, 3 | 8 => 2, 4 | 9 | 11 => 4, 5 | 10 | 12 => 8, _ => return None };
        let len = n.checked_mul(size)?;
        Some((ty, n, if len <= 4 { e + 8 } else { self.u32(e + 8)? as usize }))
    }
    fn text(&self, e: usize) -> Option<String> {
        let (ty, n, o) = self.data(e)?;
        if ty != 2 { return None; }
        let s = String::from_utf8_lossy(self.d.get(o..o.checked_add(n.min(200))?)?).trim_end_matches(['\0', ' ']).to_string();
        let s: String = s.chars().filter(|c| !c.is_control()).collect();
        (!s.is_empty()).then_some(s)
    }
    fn num(&self, e: usize) -> Option<f64> {
        let (ty, _, o) = self.data(e)?;
        match ty {
            3 => self.u16(o).map(|v| v as f64),
            4 => self.u32(o).map(|v| v as f64),
            5 => { let (a, b) = (self.u32(o)? as f64, self.u32(o + 4)? as f64); (b != 0.0).then_some(a / b) }
            10 => { let (a, b) = (self.u32(o)? as i32 as f64, self.u32(o + 4)? as i32 as f64); (b != 0.0).then_some(a / b) }
            _ => None,
        }
    }
}

pub fn parse(d: &[u8]) -> Exif {
    let mut x = Exif { orientation: 1, ..Default::default() };
    let _ = walk(d, &mut x);
    x
}

fn walk(d: &[u8], x: &mut Exif) -> Option<()> {
    let t = T { d, be: match d.get(..2)? { b"MM" => true, b"II" => false, _ => return None } };
    let ifd0 = t.u32(4)? as usize;
    let n = t.u16(ifd0)? as usize;
    let (mut sub, mut gps) = (None, None);
    let mut make = None;
    for i in 0..n {
        let e = ifd0.checked_add(2 + i * 12)?;
        match t.u16(e)? {
            0x112 => if let Some(v) = t.num(e) { if (1.0..=8.0).contains(&v) { x.orientation = v as u8; x.orientation_at = Some((e + 8, t.be)); } },
            0x10F => make = t.text(e),
            0x110 => if let Some(m) = t.text(e) {
                let full = match &make { Some(k) if !m.starts_with(k.as_str()) => format!("{k} {m}"), _ => m };
                x.fields.push(("Camera", full));
            },
            0x8769 => sub = t.u32(e + 8),
            0x8825 => gps = t.u32(e + 8),
            _ => {}
        }
    }
    let next = t.u32(ifd0 + 2 + n * 12).unwrap_or(0) as usize;
    if let Some(s) = sub { let _ = sub_ifd(&t, s as usize, x); }
    if let Some((n, e)) = gps.and_then(|g| place(&t, g as usize)) { x.fields.push(("Place", format!("{n:.5}, {e:.5}"))); }
    if next > 0 {
        let m = t.u16(next)? as usize;
        let (mut off, mut len) = (None, None);
        for i in 0..m {
            let e = next + 2 + i * 12;
            match t.u16(e)? { 0x201 => off = t.u32(e + 8), 0x202 => len = t.u32(e + 8), _ => {} }
        }
        if let (Some(o), Some(l)) = (off, len) {
            let (o, l) = (o as usize, l as usize);
            if l > 100 && o.checked_add(l)? <= d.len() && d[o..].starts_with(&[0xFF, 0xD8]) { x.thumb = Some((o, l)); }
        }
    }
    Some(())
}

/// North and east in degrees.
fn place(t: &T, s: usize) -> Option<(f64, f64)> {
    let (mut v, mut minus) = ([None; 2], [false; 2]);
    for i in 0..t.u16(s)?.min(64) as usize {
        let e = s.checked_add(2 + i * 12)?;
        match t.u16(e)? {
            k @ (1 | 3) => minus[k as usize / 2] = matches!(t.d.get(e + 8)?, b'S' | b'W' | b's' | b'w'),
            k @ (2 | 4) => {
                let (ty, n, o) = t.data(e)?;
                if ty != 5 || n < 1 { continue; }
                let mut sum = 0.0;
                for (j, part) in [1.0, 60.0, 3600.0].iter().enumerate().take(n) { let (a, b) = (t.u32(o.checked_add(j * 8)?)? as f64, t.u32(o.checked_add(j * 8 + 4)?)? as f64); if b > 0.0 { sum += a / b / part; } }
                v[k as usize / 2 - 1] = Some(sum);
            }
            _ => {}
        }
    }
    let (n, e) = (v[0]? * if minus[0] { -1.0 } else { 1.0 }, v[1]? * if minus[1] { -1.0 } else { 1.0 });
    // Phones without a fix write zeros.
    (n.abs() <= 90.0 && e.abs() <= 180.0 && (n, e) != (0.0, 0.0)).then_some((n, e))
}
fn sub_ifd(t: &T, s: usize, x: &mut Exif) -> Option<()> {
    for i in 0..t.u16(s)? as usize {
        let e = s + 2 + i * 12;
        match t.u16(e)? {
            0x829A => if let Some(v) = t.num(e) { if v > 0.0 { x.fields.push(("Shutter", if v < 0.5 { format!("1/{:.0} s", 1.0 / v) } else { format!("{v:.1} s") })); } },
            0x829D => if let Some(v) = t.num(e) { x.fields.push(("Aperture", format!("f/{v:.1}"))); },
            0x8827 => if let Some(v) = t.num(e) { x.fields.push(("ISO", format!("{v:.0}"))); },
            0x9003 => if let Some(v) = t.text(e) {
                let v = if v.len() >= 16 && v.is_ascii() { format!("{}-{}-{} {}", &v[..4], &v[5..7], &v[8..10], &v[11..16]) } else { v };
                x.fields.push(("Taken", v));
            },
            0x920A => if let Some(v) = t.num(e) { x.fields.push(("Focal length", format!("{v:.0} mm"))); },
            0xA434 => if let Some(v) = t.text(e) { x.fields.push(("Lens", v)); },
            _ => {}
        }
    }
    Some(())
}

// ---------------------------------------------------------------- writing

/// The camera's notes inside a file, if it has any.
pub fn find(p: &std::path::Path) -> Option<Vec<u8>> {
    use crate::source::{FileSource, Source};
    let f = FileSource::open(p).ok()?;
    let h = f.read_vec(0, 16).ok()?;
    if h.starts_with(&[0xFF, 0xD8]) { let mut m = crate::jpeg::Meta::default(); let _ = crate::jpeg::parse(&f, &mut m); return m.exif; }
    if h.starts_with(b"\x89PNG") {
        let mut at = 8u64;
        loop { let c = f.read_vec(at, 8).ok().filter(|c| c.len() == 8)?; let n = u32::from_be_bytes(c[..4].try_into().ok()?) as u64; if &c[4..] == b"eXIf" && n < 1 << 20 { return f.read_vec(at + 8, n as usize).ok(); } if &c[4..] == b"IEND" { return None; } at += 12 + n; }
    }
    if h.starts_with(b"RIFF") && f.len() < 400 << 20 { let d = f.read_vec(0, f.len() as usize).ok()?; return crate::decode::chunk(&d, b"EXIF").map(|b| b.strip_prefix(b"Exif\0\0").unwrap_or(b).to_vec()); }
    // A TIFF has the same shape, but can be huge: only its lists are read.
    if matches!(h.get(..4), Some(b"II*\0" | b"MM\0*" | b"II+\0" | b"MM\0+")) { return build(Notes::read(&|at, n| f.read_vec(at, n).ok().filter(|v| v.len() == n))?, None, None); }
    // HEIC and AVIF keep the block somewhere in their first part.
    if h.get(4..8) == Some(b"ftyp") { let d = f.read_vec(0, 32 << 20).ok()?; let at = d.windows(10).position(|w| w.starts_with(b"Exif\0\0") && (&w[6..] == b"II*\0" || &w[6..] == b"MM\0*"))? + 6; return Some(d[at..(at + 200_000).min(d.len())].to_vec()); }
    None
}
struct Entry { tag: u32, ty: u32, n: usize, v: Vec<u8> }
type Get<'a> = &'a dyn Fn(u64, usize) -> Option<Vec<u8>>;
/// Reads lists of notes piece by piece, from a block in memory or from a file of any size.
struct Walk<'a> { get: Get<'a>, be: bool, big: bool }
impl Walk<'_> {
    fn num(&self, b: &[u8]) -> u64 { if self.be { b.iter().fold(0, |a, x| a << 8 | *x as u64) } else { b.iter().rev().fold(0, |a, x| a << 8 | *x as u64) } }
    /// Entry number i: tag, type, count, the bytes of its value or place.
    fn entry(&self, at: u64, i: u64) -> Option<(u32, u32, u64, Vec<u8>)> {
        let (head, one, word) = if self.big { (8, 20, 8) } else { (2, 12, 4) };
        let e = (self.get)(at.checked_add(head + i * one)?, one as usize)?;
        Some((self.num(&e[..2]) as u32, self.num(&e[2..4]) as u32, self.num(&e[4..4 + word]), e[4 + word..].to_vec()))
    }
    fn count(&self, at: u64) -> u64 { (self.get)(at, if self.big { 8 } else { 2 }).map_or(0, |b| self.num(&b)) }
    /// A single number, also the place of another list.
    fn value(&self, ty: u32, v: &[u8]) -> u64 { self.num(&v[..match ty { 3 => 2, 16 | 18 => v.len(), _ => 4 }]) }
    fn find(&self, at: u64, tag: u32) -> Option<u64> { (0..self.count(at).min(512)).filter_map(|i| self.entry(at, i)).find(|e| e.0 == tag).map(|e| self.value(e.1, &e.3)) }
    fn list(&self, at: u64, want: &dyn Fn(u32) -> bool) -> Vec<Entry> {
        (0..self.count(at).min(512)).filter_map(|i| {
            let (tag, ty, c, v) = self.entry(at, i)?;
            if !want(tag) { return None; }
            let (unit, size) = match ty { 1 | 2 | 6 | 7 => (1, 1), 3 | 8 => (2, 2), 4 | 9 | 11 => (4, 4), 5 | 10 => (4, 8), 12 => (8, 8), _ => return None };
            // Words may be long, everything else that belongs here is short.
            let len = usize::try_from(c.checked_mul(size)?).ok().filter(|l| *l <= if ty == 2 { 4000 } else { 256 })?;
            let mut v = if len <= v.len() { v[..len].to_vec() } else { (self.get)(self.num(&v), len)? };
            if self.be { for u in v.chunks_mut(unit) { u.reverse(); } }
            Some(Entry { tag, ty, n: c as usize, v })
        }).collect()
    }
}
/// What may stay: only notes that are known to be harmless. Layers, previews and the maker's own data can hold a copy of the original picture.
struct Notes { main: Vec<Entry>, cam: Vec<Entry>, gps: Vec<Entry> }
impl Notes {
    fn read(get: Get) -> Option<Notes> {
        let h = get(0, 8)?;
        let be = match &h[..2] { b"MM" => true, b"II" => false, _ => return None };
        let mut w = Walk { get, be, big: false };
        w.big = match w.num(&h[2..4]) { 42 => false, 43 => true, _ => return None };
        let at = if w.big { w.num(&get(8, 8)?) } else { w.num(&h[4..8]) };
        Some(Notes {
            main: w.list(at, &|t| matches!(t, 0x10E..=0x110 | 0x11A | 0x11B | 0x128 | 0x131 | 0x132 | 0x13B | 0x4746 | 0x4749 | 0x8298 | 0x9C9B..=0x9C9F)),
            cam: w.find(at, 0x8769).map_or(vec![], |s| w.list(s, &|t| matches!(t, 0x829A | 0x829D | 0x8822 | 0x8827 | 0x8830..=0x8835 | 0x9000 | 0x9003 | 0x9004 | 0x9010..=0x9012 | 0x9201..=0x920A | 0x9290..=0x9292 | 0xA20E..=0xA210 | 0xA217 | 0xA401..=0xA406 | 0xA408..=0xA40A | 0xA40C | 0xA430..=0xA435))),
            gps: w.find(at, 0x8825).map_or(vec![], |s| w.list(s, &|t| t <= 0x1F && t != 0x1B && t != 0x1C)),
        })
    }
    fn of(d: &[u8]) -> Option<Notes> { Notes::read(&|at, n| { let a = usize::try_from(at).ok()?; d.get(a..a.checked_add(n)?).map(|b| b.to_vec()) }) }
    fn empty(&self) -> bool { self.main.is_empty() && self.cam.is_empty() && self.gps.is_empty() }
}
/// Does this TIFF have more than one page? Small previews do not count.
pub fn pages(p: &std::path::Path) -> bool {
    use crate::source::{FileSource, Source};
    (|| -> Option<bool> {
        let f = FileSource::open(p).ok()?;
        let get = |at: u64, n: usize| f.read_vec(at, n).ok().filter(|v| v.len() == n);
        let h = get(0, 16)?;
        let be = match &h[..4] { b"II*\0" | b"II+\0" => false, b"MM\0*" | b"MM\0+" => true, _ => return None };
        let mut w = Walk { get: &get, be, big: false };
        w.big = w.num(&h[2..4]) == 43;
        let mut at = w.num(if w.big { &h[8..16] } else { &h[4..8] });
        for _ in 0..8 {
            let (head, one, word) = if w.big { (8, 20, 8usize) } else { (2, 12, 4) };
            at = w.num(&get(at + head + w.count(at) * one, word)?);
            if at == 0 { return Some(false); }
            if w.find(at, 254).unwrap_or(0) & 1 == 0 && w.find(at, 255) != Some(2) { return Some(true); }
        }
        Some(false)
    })().unwrap_or(false)
}
fn ifd(e: &mut [Entry], at: u64, big: bool) -> Vec<u8> {
    e.sort_by_key(|e| e.tag);
    let (head, one, word) = if big { (8, 20, 8usize) } else { (2, 12, 4) };
    let mut data_at = at + (head + e.len() * one + word) as u64;
    let (mut o, mut data) = ((e.len() as u64).to_le_bytes()[..head].to_vec(), vec![]);
    for e in e.iter() {
        o.extend((e.tag as u16).to_le_bytes()); o.extend((e.ty as u16).to_le_bytes()); o.extend(&(e.n as u64).to_le_bytes()[..word]);
        let mut v = e.v.clone();
        if v.len() <= word { v.resize(word, 0); o.extend(v); } else { if v.len() % 2 == 1 { v.push(0); } o.extend(&data_at.to_le_bytes()[..word]); data_at += v.len() as u64; data.extend(v); }
    }
    o.extend(&[0; 8][..word]);
    o.extend(data);
    o
}
fn long(v: u64) -> Vec<u8> { (v as u32).to_le_bytes().to_vec() }
/// A fresh block for a picture that was changed: upright, with the new size and a new small preview.
pub fn rewrite(d: &[u8], w: usize, h: usize, thumb: Option<&[u8]>) -> Vec<u8> { Notes::of(d).and_then(|n| build(n, Some((w, h)), thumb)).unwrap_or_default() }
fn build(n: Notes, size: Option<(usize, usize)>, thumb: Option<&[u8]>) -> Option<Vec<u8>> {
    if n.empty() { return None; }
    let Notes { mut main, mut cam, mut gps } = n;
    main.push(Entry { tag: 0x112, ty: 3, n: 1, v: vec![1, 0] });
    if let Some((w, h)) = size { cam.push(Entry { tag: 0xA002, ty: 4, n: 1, v: long(w as u64) }); cam.push(Entry { tag: 0xA003, ty: 4, n: 1, v: long(h as u64) }); }
    main.push(Entry { tag: 0x8769, ty: 4, n: 1, v: long(0) });
    if !gps.is_empty() { main.push(Entry { tag: 0x8825, ty: 4, n: 1, v: long(0) }); }
    let thumb = thumb.filter(|t| t.len() < 30_000);
    // Once to learn the lengths, once with the right places.
    let a = ifd(&mut main, 8, false).len() as u64 + 8;
    let b = a + ifd(&mut cam, a, false).len() as u64;
    let c = b + if gps.is_empty() { 0 } else { ifd(&mut gps, b, false).len() as u64 };
    for e in &mut main { if e.tag == 0x8769 { e.v = long(a); } if e.tag == 0x8825 { e.v = long(b); } }
    let mut o = b"II*\0\x08\0\0\0".to_vec();
    o.extend(ifd(&mut main, 8, false));
    if thumb.is_some() { let p = 8 + 2 + main.len() * 12; o[p..p + 4].copy_from_slice(&long(c)); }
    o.extend(ifd(&mut cam, a, false));
    if !gps.is_empty() { o.extend(ifd(&mut gps, b, false)); }
    if let Some(t) = thumb {
        let mut e = [Entry { tag: 0x103, ty: 3, n: 1, v: vec![6, 0] }, Entry { tag: 0x201, ty: 4, n: 1, v: long(c + 2 + 3 * 12 + 4) }, Entry { tag: 0x202, ty: 4, n: 1, v: long(t.len() as u64) }];
        o.extend(ifd(&mut e, c, false));
        o.extend_from_slice(t);
    }
    (o.len() <= 65_000).then_some(o)
}
/// The lists of the camera and of the place for a TIFF, to be written at `at`, and where each of them starts.
pub fn lists(d: &[u8], w: usize, h: usize, at: u64, big: bool) -> Option<(Vec<u8>, Option<u64>, Option<u64>)> {
    let Notes { mut cam, mut gps, .. } = Notes::of(d).filter(|n| !n.empty())?;
    cam.push(Entry { tag: 0xA002, ty: 4, n: 1, v: long(w as u64) });
    cam.push(Entry { tag: 0xA003, ty: 4, n: 1, v: long(h as u64) });
    let mut o = ifd(&mut cam, at, big);
    let b = at + o.len() as u64;
    if !gps.is_empty() { o.extend(ifd(&mut gps, b, big)); }
    Some((o, Some(at), (!gps.is_empty()).then_some(b)))
}
/// Maker, model, date and similar words, for formats that keep them as their own tags.
pub fn words(d: &[u8]) -> Vec<(u16, String)> {
    Notes::of(d).map_or(vec![], |n| n.main).into_iter().filter(|e| e.ty == 2 && matches!(e.tag, 0x10E | 0x10F | 0x110 | 0x132 | 0x13B | 0x8298)).map(|e| (e.tag as u16, String::from_utf8_lossy(&e.v).trim_end_matches('\0').to_string())).filter(|e| !e.1.is_empty()).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_place_on_the_map() {
        // Sydney, as a phone writes it: south is minus.
        let mut d = b"II*\0\x08\0\0\0".to_vec();
        let e = |t: u16, ty: u16, n: u32, v: [u8; 4]| { let mut x = t.to_le_bytes().to_vec(); x.extend(ty.to_le_bytes()); x.extend(n.to_le_bytes()); x.extend(v); x };
        d.extend(1u16.to_le_bytes()); d.extend(e(0x8825, 4, 1, 26u32.to_le_bytes())); d.extend([0; 4]);
        d.extend(4u16.to_le_bytes());
        for x in [e(1, 2, 2, *b"S\0\0\0"), e(2, 5, 3, 80u32.to_le_bytes()), e(3, 2, 2, *b"E\0\0\0"), e(4, 5, 3, 104u32.to_le_bytes())] { d.extend(x); }
        d.extend([0; 4]);
        assert_eq!(d.len(), 80);
        for v in [33u32, 1, 51, 1, 3132, 100, 151, 1, 12, 1, 5184, 100] { d.extend(v.to_le_bytes()); }
        assert_eq!(parse(&d).fields, vec![("Place", "-33.85870, 151.21440".to_string())]);
        for k in 0..d.len() { let _ = parse(&d[..k]); let mut b = d.clone(); b[k] ^= 0xFF; let _ = parse(&b); }
    }
    #[test]
    fn notes_survive_and_secrets_do_not() {
        // A block as a camera writes it, in both byte orders: maker data and an old preview inside.
        for be in [false, true] {
            let w = |v: u32, n: usize| -> Vec<u8> { if be { v.to_be_bytes()[4 - n..].to_vec() } else { v.to_le_bytes()[..n].to_vec() } };
            let e = |t: u32, ty: u32, n: u32, v: Vec<u8>| { let mut x = [w(t, 2), w(ty, 2), w(n, 4), v].concat(); x.resize(12, 0); x };
            let mut d = if be { b"MM\0*".to_vec() } else { b"II*\0".to_vec() };
            d.extend(w(8, 4));
            // 8: main list with 4 entries (2 + 48 + 4 = 54), then at 62 the words, at 80 the camera list, at 200 the place list
            d.extend([w(4, 2), e(0x10F, 2, 6, w(62, 4)), e(0x112, 3, 1, w(6, 2)), e(0x8769, 4, 1, w(80, 4)), e(0x8825, 4, 1, w(200, 4)), w(300, 4)].concat());
            d.extend(b"Canon\0"); d.resize(80, 0);
            d.extend([w(3, 2), e(0x829A, 5, 1, w(130, 4)), e(0x927C, 7, 12, w(140, 4)), e(0xA002, 4, 1, w(9999, 4)), w(0, 4)].concat());
            d.resize(130, 0); d.extend([w(1, 4), w(250, 4)].concat()); d.resize(140, 0); d.extend(b"SECRETSECRET"); d.resize(200, 0);
            d.extend([w(1, 2), e(2, 5, 3, w(230, 4)), w(0, 4)].concat()); d.resize(230, 0);
            for v in [50u32, 1, 30, 1, 10, 1] { d.extend(w(v, 4)); }
            d.resize(300, 0);
            d.extend([w(2, 2), e(0x201, 4, 1, w(340, 4)), e(0x202, 4, 1, w(200, 4)), w(0, 4)].concat()); d.resize(340, 0);
            d.extend([0xFF, 0xD8]); d.extend(b"OLDPREVIEW".repeat(20));
            let mut thumb = vec![0xFF, 0xD8]; thumb.extend([7; 150]);
            let n = rewrite(&d, 640, 480, Some(&thumb));
            let x = parse(&n);
            assert_eq!(x.orientation, 1);
            assert!(x.fields.contains(&("Shutter", "1/250 s".into())), "{:?}", x.fields);
            let has = |s: &[u8]| n.windows(s.len()).any(|w| w == s);
            assert!(has(b"Canon") && !has(b"SECRET") && !has(b"OLDPREVIEW"));
            let (a, l) = x.thumb.unwrap();
            assert_eq!(&n[a..a + l], &thumb[..]);
            let t = T { d: &n, be: false };
            let at = |tag: u32, l: usize| (0..t.u16(l).unwrap() as usize).map(|i| l + 2 + i * 12).find(|e| t.u16(*e) == Some(tag)).unwrap();
            let gps = t.u32(at(0x8825, 8) + 8).unwrap() as usize;
            let o = t.data(at(2, gps)).unwrap().2;
            assert_eq!((t.u32(o), t.u32(o + 8)), (Some(50), Some(30)));
            let cam = t.u32(at(0x8769, 8) + 8).unwrap() as usize;
            assert_eq!(t.u32(at(0xA002, cam) + 8), Some(640));
            assert_eq!(words(&d), vec![(0x10F, "Canon".to_string())]);
            // Cut off anywhere: no panic.
            for k in 0..d.len() { let _ = rewrite(&d[..k], 1, 1, None); let _ = words(&d[..k]); }
        }
    }
}
