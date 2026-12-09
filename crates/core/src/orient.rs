//! Turning pixels by EXIF orientation.

/// Returns the picture as it should be shown: new pixels, width, height.
pub fn apply(px: &[u8], w: usize, h: usize, o: u8) -> (Vec<u8>, usize, usize) {
    if o <= 1 || o > 8 { return (px[..w * h * 4].to_vec(), w, h); }
    let (dw, dh) = if o >= 5 { (h, w) } else { (w, h) };
    let mut out = vec![0u8; dw * dh * 4];
    crate::open::each_row(&mut out, dw * 4, &|y, row| for (x, d) in row.chunks_exact_mut(4).enumerate() {
        let (sx, sy) = source(o, w, h, x, y);
        d.copy_from_slice(&px[(sy * w + sx) * 4..][..4]);
    });
    (out, dw, dh)
}
/// The stored pixel behind a shown pixel.
pub fn source(o: u8, w: usize, h: usize, x: usize, y: usize) -> (usize, usize) {
    match o { 2 => (w - 1 - x, y), 3 => (w - 1 - x, h - 1 - y), 4 => (x, h - 1 - y), 5 => (y, x), 6 => (y, h - 1 - x), 7 => (w - 1 - y, h - 1 - x), 8 => (w - 1 - y, x), _ => (x, y) }
}
/// The shown position of a stored pixel.
pub fn shown(o: u8, w: usize, h: usize, x: usize, y: usize) -> (usize, usize) {
    match o { 2 => (w - 1 - x, y), 3 => (w - 1 - x, h - 1 - y), 4 => (x, h - 1 - y), 5 => (y, x), 6 => (h - 1 - y, x), 7 => (h - 1 - y, w - 1 - x), 8 => (y, w - 1 - x), _ => (x, y) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn there_and_back() {
        for o in 1..=8 { for (x, y) in [(0, 0), (4, 1), (6, 2)] {
            let s = super::shown(o, 7, 3, x, y);
            assert_eq!(super::source(o, 7, 3, s.0, s.1), (x, y), "{o}");
        } }
    }
}
