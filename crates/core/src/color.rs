//! Embedded colour profile to the monitor's profile, as a table for the graphics card and as a plain function for exports.
use moxcms::{ColorProfile, Layout, TransformOptions};

pub const N: usize = 33;

fn profile(b: Option<&[u8]>) -> Option<ColorProfile> {
    match b { None => Some(ColorProfile::new_srgb()), Some(b) => ColorProfile::new_from_slice(b).ok() }
}

/// Can the profile belong to the pixels we have? Anything else would only be dragged along.
pub fn usable(i: &[u8]) -> bool { (128..8 << 20).contains(&i.len()) && matches!(&i[16..20], b"RGB " | b"GRAY") }
pub fn gray(i: &[u8]) -> bool { i.get(16..20) == Some(b"GRAY") }
/// What each grey becomes. Colours that were added later go through it one by one.
fn grays(a: &ColorProfile, b: &ColorProfile, n: usize) -> Option<Vec<u16>> {
    let t = a.create_transform_16bit(Layout::Gray, b, Layout::Rgb, TransformOptions::default()).ok()?;
    let v: Vec<u16> = (0..n).map(|i| ((i * 65535 + (n - 1) / 2) / (n - 1)) as u16).collect();
    let mut o = vec![0u16; n * 3];
    t.transform(&v, &mut o).ok()?;
    Some(o)
}

/// 33 x 33 x 33 RGBA16 table, or None when nothing would change (or a profile is unusable).
pub fn table(src: Option<&[u8]>, dst: Option<&[u8]>) -> Option<Vec<u16>> {
    if src.is_none() && dst.is_none() { return None; }
    let (a, b) = (profile(src)?, profile(dst)?);
    if src.is_some_and(gray) {
        let g = grays(&a, &b, N)?;
        let mut o = Vec::with_capacity(N * N * N * 4);
        for z in 0..N { for y in 0..N { for x in 0..N { o.extend([g[x * 3], g[y * 3 + 1], g[z * 3 + 2], 65535]); } } }
        return Some(o);
    }
    let t = a.create_transform_16bit(Layout::Rgb, &b, Layout::Rgb, TransformOptions::default()).ok()?;
    let mut input = Vec::with_capacity(N * N * N * 3);
    let v = |i: usize| ((i * 65535 + (N - 1) / 2) / (N - 1)) as u16;
    for b in 0..N { for g in 0..N { for r in 0..N { input.extend([v(r), v(g), v(b)]); } } }
    let mut out = vec![0u16; input.len()];
    t.transform(&input, &mut out).ok()?;
    let worst = input.iter().zip(&out).map(|(a, b)| a.abs_diff(*b)).max()?;
    // Less than one step of an 8 bit screen: leave the pixels untouched, which is exact.
    if worst < 300 { return None; }
    Some(out.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 65535]).collect())
}

/// Converts RGBA pixels in place. False when the profile is unusable.
pub fn convert(px: &mut [u8], src: Option<&[u8]>, dst: Option<&[u8]>) -> bool {
    if src.is_none() && dst.is_none() { return true; }
    let (Some(a), Some(b)) = (profile(src), profile(dst)) else { return false };
    if src.is_some_and(gray) {
        let Some(g) = grays(&a, &b, 256) else { return false };
        for p in px.chunks_exact_mut(4) { for c in 0..3 { p[c] = ((g[p[c] as usize * 3 + c] as u32 * 255 + 32767) / 65535) as u8; } }
        return true;
    }
    let Ok(t) = a.create_transform_8bit(Layout::Rgba, &b, Layout::Rgba, TransformOptions::default()) else { return false };
    let mut row = vec![0u8; 4096 * 4];
    for c in px.chunks_mut(4096 * 4) {
        let o = &mut row[..c.len()];
        if t.transform(c, o).is_err() { return false; }
        for (p, q) in c.chunks_exact_mut(4).zip(o.chunks_exact(4)) { p[..3].copy_from_slice(&q[..3]); }
    }
    true
}

pub fn srgb_icc() -> Vec<u8> { ColorProfile::new_srgb().encode().unwrap_or_default() }
pub fn p3_icc() -> Vec<u8> { ColorProfile::new_display_p3().encode().unwrap_or_default() }
/// Readable name of a profile for the info panel.
pub fn name(icc: &[u8]) -> Option<String> {
    let p = ColorProfile::new_from_slice(icc).ok()?;
    match p.description? {
        moxcms::ProfileText::PlainString(s) => Some(s),
        moxcms::ProfileText::Localizable(v) => v.into_iter().next().map(|l| l.value),
        moxcms::ProfileText::Description(d) => Some(if d.ascii_string.is_empty() { d.unicode_string } else { d.ascii_string }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grey_profiles_work() {
        let g = ColorProfile::new_gray_with_gamma(1.0).encode().unwrap();
        assert!(gray(&g) && usable(&g));
        let mut p = [128, 128, 128, 255, 0, 0, 0, 255, 255, 255, 255, 9];
        assert!(convert(&mut p, Some(&g), None));
        assert!((186..=190).contains(&p[0]) && p[0].abs_diff(p[2]) < 2 && p[4] < 2 && p[8] > 253 && p[11] == 9, "{p:?}");
        let t = table(Some(&g), None).unwrap();
        assert!((47_500..49_000).contains(&t[(16 * N * N + 16 * N + 16) * 4]), "{}", t[(16 * N * N + 16 * N + 16) * 4]);
    }
    #[test]
    fn srgb_is_left_alone_and_p3_is_not() {
        let (s, p) = (srgb_icc(), p3_icc());
        assert!(s.len() > 128 && p.len() > 128);
        assert!(table(Some(&s), None).is_none());
        let t = table(Some(&p), None).unwrap();
        assert_eq!(t.len(), N * N * N * 4);
        // white and black stay where they are, P3 red is outside sRGB and gets clipped
        assert!(t[t.len() - 4] > 65400 && t[0] < 100);
        let mut px = [0u8, 255, 0, 77];
        assert!(convert(&mut px, Some(&p), None));
        assert_eq!((px[0], px[1], px[3]), (0, 255, 77));
        // a colour inside sRGB: P3 (200,100,100) is a stronger red in sRGB numbers
        let mut px = [200u8, 100, 100, 255];
        convert(&mut px, Some(&p), None);
        assert!(px[0] > 205 && px[0] < 225 && px[1] < 100, "{px:?}");
    }
}
