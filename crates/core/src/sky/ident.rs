//! The rule that picks one answer out of what the catalogues said (SDD Clearpane Redshift, section 5).
use super::cat::{Ask, Row};
use super::wcs::{offset, sep};
use super::words;

/// Several catalogue rows that are the same thing.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Obj {
    /// names the way people read them, the best first
    pub names: Vec<String>,
    /// the same names as the catalogues write them, for links
    pub ids: Vec<String>,
    pub code: String,
    pub ra: f64, pub dec: f64,
    /// arcseconds from the click
    pub sep: f64,
    pub z: Option<f64>,
    pub mag: Option<(f64, String)>,
    pub sp: Option<String>,
    pub plx: Option<(f64, f64)>,
    pub shape: Option<(f64, f64, Option<f64>)>,
    pub from: Vec<Ask>,
}
impl Obj {
    pub fn name(&self) -> &str { &self.names[0] }
    pub fn star(&self) -> bool { words::is_star(&self.code) || self.from.contains(&Ask::Hip) || self.plx.is_some_and(|(p, e)| p > 0.0 && p / e >= 5.0) && self.from.iter().all(|a| *a == Ask::Gaia) }
    pub fn galaxy(&self) -> bool { self.shape.is_some() || words::is_galaxy(&self.code) }
    /// Only Gaia knows it, without a parallax: could be anything faint.
    pub fn faint_only(&self) -> bool { self.from.iter().all(|a| *a == Ask::Gaia) && !self.star() }
    /// Plain words for what it is.
    pub fn kind(&self) -> String {
        if self.star() { if let Some(k) = self.sp.as_deref().and_then(words::star_kind) { return format!("{k} ({})", self.sp.as_deref().unwrap_or("").trim()); } }
        if self.code.is_empty() { return if self.star() { "Star".into() } else if self.faint_only() { "Faint source seen by Gaia, type unknown".into() } else { words::by_survey(self.name()).unwrap_or_else(|| words::kind("")) }; }
        words::kind(&self.code)
    }
    /// How far out the click lies, in units of the catalogued outline: 1 is on its edge.
    pub fn reach(&self, ra: f64, de: f64) -> Option<f64> {
        let (a, b, pa) = self.shape?;
        let (e, n) = offset(self.ra, self.dec, ra, de);
        let Some(t) = pa.map(f64::to_radians) else { return Some(e.hypot(n) / a) };
        let (along, across) = (e * t.sin() + n * t.cos(), e * t.cos() - n * t.sin());
        Some(((along / a).powi(2) + (across / b.max(0.1)).powi(2)).sqrt())
    }
    pub fn holds(&self, ra: f64, de: f64) -> bool { self.reach(ra, de).is_some_and(|r| r <= 1.0) }
    fn named(&self) -> bool { rank(&self.ids[0], self.star()) < 50 }
    /// The name a catalogue understands, for links.
    pub fn id(&self) -> &str { &self.ids[0] }
}

/// Well-known catalogues first, survey numbers last. A star is called by its own name (proper, Bayer, Flamsteed, variable) before any catalogue number.
fn rank(n: &str, star: bool) -> u8 {
    if star { if let Some(r) = words::star_name_rank(n) { return r; } }
    let n = n.trim_start_matches("V* ").trim_start_matches("** ").trim_start_matches("* ");
    const P: [&str; 14] = ["M ", "NGC ", "IC ", "HD ", "HIP ", "UGC ", "ESO", "PGC ", "MCG", "AM ", "Abell", "HR ", "BD", "CD"];
    if let Some(i) = P.iter().position(|p| n.starts_with(p)) { return i as u8 + 10; }
    if n.starts_with("Gaia") { 90 } else if n.starts_with("2MASS") || n.starts_with("WISE") || n.starts_with("SSTSL2") || n.starts_with("GALEX") || n.starts_with("[") { 60 } else { 50 }
}
fn order(a: Ask) -> u8 { match a { Ask::Simbad => 0, Ask::Ned => 1, Ask::Hip | Ask::Hip2 => 2, Ask::LedaNear | Ask::LedaBig => 3, Ask::Gaia => 4 } }

/// Stars, galaxies and clouds or clusters are never one object, however close: a star cluster is often catalogued at its brightest star.
#[derive(PartialEq)]
enum Class { Star, Galaxy, Spread, Other }
fn class(code: &str, galaxy: bool) -> Class {
    if galaxy || words::is_galaxy(code) { Class::Galaxy }
    else if words::is_star(code) { Class::Star }
    else if matches!(code.trim(), "*Cl" | "Cl*" | "OpC" | "GlC" | "GlCl" | "*Ass" | "As*" | "Neb" | "ISM" | "HII" | "PN" | "SNR" | "RfN" | "DNe" | "DNeb" | "MCld" | "MoC" | "EmObj" | "EmO") { Class::Spread }
    else { Class::Other }
}
/// Rows of all catalogues to objects. Rows closer than 1.5 arcsec are one object, galaxies up to 5 arcsec (catalogues disagree about their centres).
pub fn merge(ra: f64, de: f64, rows: &[Row]) -> Vec<Obj> {
    let mut rows: Vec<&Row> = rows.iter().collect();
    rows.sort_by_key(|r| order(r.ask));
    let mut out: Vec<Obj> = vec![];
    for r in rows {
        let gal = r.shape.is_some() || words::is_galaxy(&r.code);
        let rc = class(&r.code, r.shape.is_some());
        let fits = |o: &Obj| { let oc = class(&o.code, o.shape.is_some()); oc == rc || oc == Class::Other || rc == Class::Other };
        let hit = out.iter_mut().filter_map(|o| { let d = sep(o.ra, o.dec, r.ra, r.dec); ((d < 1.5 && fits(o)) || (d < 5.0 && gal && o.galaxy())).then_some((d, o)) }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1);
        let o = match hit {
            Some(o) => o,
            None => { out.push(Obj { names: vec![], ids: vec![], code: String::new(), ra: r.ra, dec: r.dec, sep: sep(ra, de, r.ra, r.dec), z: None, mag: None, sp: None, plx: None, shape: None, from: vec![] }); out.last_mut().unwrap() }
        };
        for n in std::iter::once(&r.name).chain(&r.aka) { if !n.is_empty() && !o.ids.iter().any(|m| words::readable(m).eq_ignore_ascii_case(&words::readable(n))) { o.ids.push(n.clone()); } }
        if o.code.is_empty() { o.code = r.code.clone(); }
        o.z = o.z.or(r.z);
        // Gaia's brightness of a galaxy is only its core.
        if !(r.ask == Ask::Gaia && o.galaxy()) { o.mag = o.mag.clone().or(r.mag.clone()); }
        o.sp = o.sp.clone().or(r.sp.clone());
        // the parallax with the smallest share of error wins (Hipparcos 2 for bright stars, Gaia for faint ones)
        if let Some((p, e)) = r.plx.filter(|(p, _)| *p > 0.0) { if o.plx.is_none_or(|(q, f)| q <= 0.0 || e / p < f / q) { o.plx = Some((p, e)); } }
        o.shape = o.shape.or(r.shape);
        if !o.from.contains(&r.ask) { o.from.push(r.ask); }
    }
    for o in &mut out {
        let star = o.star();
        o.ids.sort_by_key(|n| rank(n, star));
        o.names = o.ids.iter().map(|n| words::readable(n)).collect();
    }
    out.sort_by(|a, b| a.sep.total_cmp(&b.sep));
    out
}

#[derive(Clone, Debug, serde::Serialize)]
pub enum How { Star, Point, Inside, Faint }

#[derive(Clone, Debug, serde::Serialize)]
pub struct Answer {
    pub main: Option<(Obj, How)>,
    /// "Inside NGC 1316" or "In the outskirts of NGC 1316": a larger galaxy around the click
    pub inside: Option<String>,
    pub near: Vec<Obj>,
    /// how far a match may be, arcseconds
    pub radius: f64,
}

/// `pixel`: arcseconds per pixel of the file; `off`: how many pixels the click can be off at the current zoom.
pub fn decide(ra: f64, de: f64, rows: &[Row], pixel: f64, off: f64) -> Answer {
    let objs = merge(ra, de, rows);
    let point = (3.0 * pixel).clamp(2.0, 30.0);
    let wide = (off * pixel).max(point).min(15.0).max(point);
    let nearest = |f: &dyn Fn(&Obj) -> bool, r: f64| objs.iter().filter(|o| f(o) && o.sep <= r).min_by(|a, b| (a.sep - if a.named() { 1.0 } else { 0.0 }).total_cmp(&(b.sep - if b.named() { 1.0 } else { 0.0 })));
    let holding: Vec<&Obj> = { let mut v: Vec<&Obj> = objs.iter().filter(|o| o.holds(ra, de)).collect(); v.sort_by(|a, b| a.shape.unwrap().0.total_cmp(&b.shape.unwrap().0)); v };
    let main = nearest(&|o| o.star(), wide).map(|o| (o, How::Star))
        .or_else(|| nearest(&|o| !o.faint_only(), point).map(|o| (o, How::Point)))
        .or_else(|| holding.first().map(|o| (*o, How::Inside)))
        .or_else(|| nearest(&|o| o.faint_only(), point).map(|o| (o, How::Faint)));
    let main_name = main.as_ref().map(|m| m.0.name().to_string());
    // Galaxies reach further than their catalogued outline: up to twice as far counts as their outskirts, for big ones.
    let inside = holding.iter().rev().find(|o| Some(o.name()) != main_name.as_deref()).map(|o| format!("Inside {}", o.name()))
        .or_else(|| objs.iter().filter(|o| Some(o.name()) != main_name.as_deref() && o.shape.is_some_and(|s| s.0 >= 60.0) && o.reach(ra, de).is_some_and(|r| r <= 2.0)).max_by(|a, b| a.shape.unwrap().0.total_cmp(&b.shape.unwrap().0)).map(|o| format!("In the outskirts of {}", o.name())));
    // A star inside a catalogued cluster or cloud: say so.
    let inside = inside.or_else(|| main.as_ref().filter(|m| m.0.star()).and_then(|m| objs.iter().find(|o| class(&o.code, false) == Class::Spread && sep(o.ra, o.dec, m.0.ra, m.0.dec) < 5.0)).map(|o| format!("In {} ({})", o.name(), words::kind(&o.code).to_lowercase())));
    let near = objs.iter().filter(|o| Some(o.name()) != main_name.as_deref() && !o.faint_only() && o.sep <= 60.0).take(6).cloned().collect();
    Answer { main: main.map(|(o, h)| (o.clone(), h)), inside, near, radius: point }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sky::cat::ALL;
    /// Real answers saved on 2026-12-09 by tools/sky_fixtures.py.
    fn rows(case: usize) -> Vec<Row> { rows_with(case, "ned") }
    /// `ned`: which saved NED answer to use (the search page, or "nedtap" for the table service).
    fn rows_with(case: usize, ned: &str) -> Vec<Row> {
        let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sky");
        ALL.iter().flat_map(|a| std::fs::read_to_string(d.join(format!("case{case}_{}.txt", if *a == Ask::Ned { ned } else { a.key() }))).ok().map(|t| a.parse(&t).unwrap_or_else(|e| panic!("case {case} {a:?}: {e}"))).unwrap_or_default()).collect()
    }
    const AT: [(f64, f64); 3] = [(50.909769, -36.902342), (50.244890, -37.450003), (50.793505, -37.266159)];
    #[test]
    fn the_three_known_pixels() {
        let a = decide(AT[0].0, AT[0].1, &rows(1), 0.11, 0.0);
        let (m, h) = a.main.as_ref().expect("case 1 answer");
        assert_eq!(m.name(), "NGC 1316A", "{a:#?}");
        assert!(matches!(h, How::Inside), "inside the galaxy outline");
        assert!(m.z.is_some() && m.galaxy());
        let near: Vec<&str> = a.near.iter().map(|o| o.name()).collect();
        assert!(near.contains(&"NGC 1316B") && near.iter().any(|n| n.starts_with("AM 0321-370")), "{near:?}");
        let a = decide(AT[1].0, AT[1].1, &rows(2), 0.11, 0.0);
        let (m, h) = a.main.as_ref().expect("case 2 answer");
        assert!(matches!(h, How::Star));
        assert_eq!(m.name(), "HD 20914", "{m:?}");
        assert!(m.names.iter().any(|n| n == "HIP 15607"));
        assert_eq!(m.kind(), "Orange giant star (K5III)");
        assert!((m.mag.as_ref().unwrap().0 - 7.7).abs() < 0.1);
        let a = decide(AT[2].0, AT[2].1, &rows(3), 0.11, 0.0);
        let (m, _) = a.main.as_ref().expect("case 3 answer");
        assert!(m.names.iter().any(|n| n == "SSTSL2 J032310.41-371558.0"), "{m:?}");
        assert_eq!(a.inside.as_deref(), Some("In the outskirts of NGC 1316"));
        // Zoomed far out the click can be off by many pixels: still the galaxy, not the infrared blip next to it.
        assert_eq!(decide(AT[0].0, AT[0].1, &rows(1), 0.11, 60.0).main.unwrap().0.name(), "NGC 1316A");
        // Iota Orionis in the Orion Nebula (83.858110, -5.909923), with either of NED's answers: NED's table service also lists the nebula NGC 1980 half an arcsecond away.
        for ned in ["ned", "nedtap"] {
            let a = decide(83.858110, -5.909923, &rows_with(4, ned), 0.22, 0.0);
            let (m, h) = a.main.as_ref().expect("case 4 answer");
            assert!(matches!(h, How::Star), "{ned}");
            assert_eq!(m.name(), "Iota Orionis", "{ned}: {m:?}");
            assert!(m.names.iter().any(|n| n == "HD 37043") && m.names.iter().any(|n| n == "HIP 26241") && !m.names.iter().any(|n| n.contains("NGC") || n.starts_with('*')), "{ned}: {:?}", m.names);
            assert_eq!(m.id(), "* iot Ori");
            assert_eq!(crate::sky::words::distance(m.z, m.plx, m.star()).as_deref(), Some("roughly 2,300 light-years, from a parallax that is uncertain by 16%"));
            let near: Vec<&str> = a.near.iter().map(|o| o.name()).collect();
            assert!(near.contains(&"Iota Orionis B") && !near.iter().any(|n| n.starts_with('*')), "{ned}: {near:?}");
            if ned == "nedtap" { assert_eq!(a.inside.as_deref(), Some("In NGC 1980 (cloud of gas and dust)")); }
        }
        // Nothing catalogued: no answer, no guess.
        assert!(decide(AT[0].0 + 1.0, AT[0].1, &rows(1), 0.11, 0.0).main.is_none());
    }
}
