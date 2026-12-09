//! From a pixel to a place in the sky: gnomonic (TAN) projection, FITS conventions.
use super::Avm;

/// Where a file sits in the picture its tags describe: shrunk by `k` and cut at `ox`, `oy` (pixels of the full picture, from the top left).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Place { pub k: f64, pub ox: f64, pub oy: f64 }

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Sky { pub avm: Avm, /// size of the full picture
    pub full: [f64; 2], pub crpix: [f64; 2], pub place: Place }

impl Sky {
    /// For a file that is the full picture or a shrunk copy of it. None when it was cut out of a larger one.
    pub fn direct(avm: &Avm, w: usize, h: usize) -> Option<Sky> {
        let crpix = avm.crpix?;
        let full = avm.dim.unwrap_or([w as f64, h as f64]);
        let (kx, ky) = (w as f64 / full[0], h as f64 / full[1]);
        // A copy keeps its shape (within rounding to whole pixels). Another shape means it was cut and the reference pixel is wrong.
        if (kx - ky).abs() > 0.01 * kx + 1.5 / full[1] { return None; }
        Some(Sky { avm: avm.clone(), full, crpix, place: Place { k: kx, ox: 0.0, oy: 0.0 } })
    }
    /// A file cut out of the picture that `full` (with reference pixel and size) describes.
    pub fn placed(full: &Avm, place: Place) -> Option<Sky> { Some(Sky { avm: full.clone(), full: full.dim?, crpix: full.crpix?, place }) }
    /// `x`, `y`: position in this file's stored pixels, 0 at the top left edge (the middle of the first pixel is 0.5).
    pub fn radec(&self, x: f64, y: f64) -> (f64, f64) {
        let (u, v) = (x / self.place.k + self.place.ox, y / self.place.k + self.place.oy);
        let (fx, fy) = (u + 0.5, self.full[1] - v + 0.5);
        tan_inverse(self.avm.crval, &self.avm.cd, fx - self.crpix[0], fy - self.crpix[1])
    }
    /// The other way: where a place in the sky lies in this file's stored pixels (0 at the top left edge). None when it is on the far side of the sky.
    /// The result can lie outside the file.
    pub fn pixel_of(&self, ra: f64, de: f64) -> Option<(f64, f64)> {
        let (a0, d0, a, d) = (self.avm.crval[0].to_radians(), self.avm.crval[1].to_radians(), ra.to_radians(), de.to_radians());
        let cosc = d0.sin() * d.sin() + d0.cos() * d.cos() * (a - a0).cos();
        if cosc <= 1e-6 { return None; }
        let xi = (d.cos() * (a - a0).sin() / cosc).to_degrees();
        let eta = ((d0.cos() * d.sin() - d0.sin() * d.cos() * (a - a0).cos()) / cosc).to_degrees();
        let c = &self.avm.cd;
        let det = c[0] * c[3] - c[1] * c[2];
        let (dx, dy) = ((c[3] * xi - c[1] * eta) / det, (-c[2] * xi + c[0] * eta) / det);
        let (fx, fy) = (self.crpix[0] + dx, self.crpix[1] + dy);
        let (u, v) = (fx - 0.5, self.full[1] - fy + 0.5);
        Some(((u - self.place.ox) * self.place.k, (v - self.place.oy) * self.place.k))
    }
    /// Size of one pixel of this file in arcseconds.
    pub fn pixel(&self) -> f64 { let c = &self.avm.cd; (c[0] * c[3] - c[1] * c[2]).abs().sqrt() * 3600.0 / self.place.k }
}

/// Pixel offsets from the reference pixel to right ascension and declination in degrees.
pub fn tan_inverse(crval: [f64; 2], cd: &[f64; 4], dx: f64, dy: f64) -> (f64, f64) {
    let xi = (cd[0] * dx + cd[1] * dy).to_radians();
    let eta = (cd[2] * dx + cd[3] * dy).to_radians();
    let (a0, d0) = (crval[0].to_radians(), crval[1].to_radians());
    let den = d0.cos() - eta * d0.sin();
    let a = a0 + xi.atan2(den);
    let d = (d0.sin() + eta * d0.cos()).atan2(xi.hypot(den));
    (a.to_degrees().rem_euclid(360.0), d.to_degrees())
}

/// Angle between two places, in arcseconds.
pub fn sep(ra1: f64, de1: f64, ra2: f64, de2: f64) -> f64 {
    let (a1, d1, a2, d2) = (ra1.to_radians(), de1.to_radians(), ra2.to_radians(), de2.to_radians());
    let h = ((d2 - d1) / 2.0).sin().powi(2) + d1.cos() * d2.cos() * ((a2 - a1) / 2.0).sin().powi(2);
    2.0 * h.sqrt().min(1.0).asin().to_degrees() * 3600.0
}
/// East and north offset of `b` from `a`, in arcseconds (fine for the few arcminutes this is used for).
pub fn offset(ra_a: f64, de_a: f64, ra_b: f64, de_b: f64) -> (f64, f64) {
    let mut d = ra_b - ra_a;
    if d > 180.0 { d -= 360.0 } else if d < -180.0 { d += 360.0 }
    (d * de_a.to_radians().cos() * 3600.0, (de_b - de_a) * 3600.0)
}
/// 03h 23m 38.3s
pub fn hms(ra: f64) -> String { let s = ra.rem_euclid(360.0) / 15.0 * 3600.0; let s = (s * 10.0).round() / 10.0; let (h, m) = ((s / 3600.0).floor(), ((s % 3600.0) / 60.0).floor()); format!("{:02}h {:02}m {:04.1}s", h as u32 % 24, m as u32, s % 60.0) }
/// -36° 54′ 08″
pub fn dms(de: f64) -> String { let s = (de.abs() * 3600.0).round(); format!("{}{:02}\u{b0} {:02}\u{2032} {:02}\u{2033}", if de < 0.0 { '-' } else { '+' }, (s / 3600.0).floor() as u32, ((s % 3600.0) / 60.0).floor() as u32, (s % 60.0) as u32) }

#[cfg(test)]
mod tests {
    use super::*;
    fn fornax() -> Avm { Avm { cd: [-1.663926593774e-05, -2.562765702053e-05, -2.562765702053e-05, 1.663926593774e-05], crval: [50.6476631048, -37.1624376742], crpix: Some([13275.0, 12243.0]), dim: Some([30237.0, 19976.0]) } }
    #[test]
    fn known_pixels_of_the_fornax_crop() {
        let s = Sky::placed(&fornax(), Place { k: 1.0, ox: 188.0, oy: 3296.0 }).unwrap();
        for (x, y, ra, de) in [(2219.0, 5560.0, 50.909769, -36.902342), (26697.0, 797.0, 50.244890, -37.450003), (13867.0, 9473.0, 50.793505, -37.266159)] {
            let (a, d) = s.radec(x + 0.5, y + 0.5);
            assert!(sep(a, d, ra, de) < 0.01, "{x},{y}: {a} {d}");
        }
        assert!((s.pixel() - 0.11).abs() < 0.001);
        // The reference pixel lands on the reference value.
        let f = Sky::direct(&fornax(), 30237, 19976).unwrap();
        let (a, d) = f.radec(13274.5, 19976.0 - 12243.0 + 0.5);
        assert!(sep(a, d, 50.6476631048, -37.1624376742) < 1e-6);
        // A shrunk copy points at the same sky.
        let small = Sky::direct(&fornax(), 2000, 1321).unwrap();
        let (a2, d2) = small.radec(13274.5 * 2000.0 / 30237.0, (19976.0 - 12243.0 + 0.5) * 1321.0 / 19976.0);
        assert!(sep(a2, d2, a, d) < 0.5);
        assert!(Sky::direct(&fornax(), 28634, 13289).is_none(), "a crop is not taken for the full picture");
        // And back again, to a hundredth of a pixel, for the crop and the shrunk copy.
        for (sky, x, y) in [(&s, 2219.5, 5560.5), (&s, 26697.5, 797.5), (&small, 155.5, 980.5)] {
            let (a, d) = sky.radec(x, y);
            let (u, v) = sky.pixel_of(a, d).unwrap();
            assert!((u - x).abs() < 0.01 && (v - y).abs() < 0.01, "{x},{y} -> {u},{v}");
        }
        assert!(s.pixel_of(50.6476631048 + 180.0, 37.0).is_none(), "the far side of the sky");
        assert_eq!(hms(50.909769), "03h 23m 38.3s");
        assert_eq!(dms(-36.902342), "-36\u{b0} 54\u{2032} 08\u{2033}");
    }
}
