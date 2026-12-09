//! Catalogue codes and numbers in plain words.

/// NED and SIMBAD object type codes. Unknown codes are shown as they are.
pub fn kind(code: &str) -> String {
    let s = match code.trim() {
        "G" => "Galaxy", "GPair" | "PaG" | "GiP" => "Galaxy in a pair", "GTrpl" => "Group of three galaxies", "GGroup" | "GrG" => "Group of galaxies", "CGG" => "Compact group of galaxies",
        "GClstr" | "ClG" => "Cluster of galaxies", "GiG" => "Galaxy in a group", "GiC" => "Galaxy in a cluster", "BiC" => "Brightest galaxy of a cluster", "IG" => "Interacting galaxies",
        "SBG" => "Galaxy with a burst of star birth", "H2G" | "HIIG" => "Galaxy full of glowing hydrogen", "EmG" => "Galaxy with bright gas", "LSB" => "Faint, spread-out galaxy", "bCG" => "Small blue galaxy",
        "AGN" => "Galaxy with an active black hole", "Sy1" => "Galaxy with an active black hole (Seyfert 1)", "Sy2" => "Galaxy with an active black hole (Seyfert 2)", "SyG" => "Galaxy with an active black hole (Seyfert)",
        "LIN" => "Galaxy with a mildly active centre (LINER)", "QSO" => "Quasar: a very bright, very distant black hole", "Bla" | "BLL" => "Blazar: a black hole jet pointing at us", "rG" => "Radio galaxy", "QGroup" => "Group of quasars",
        "G_Lens" | "LeG" | "gLe" => "Gravitational lens", "Q_Lens" | "LeQ" => "Lensed quasar", "Arc" | "LeI" => "Lensed image of a galaxy",
        "*" => "Star", "**" => "Double star", "*i*" | "*iC" => "Star in a cluster", "PM*" => "Star that moves fast across the sky", "HB*" => "Old star burning helium",
        "RG*" => "Red giant star", "AB*" => "Aging giant star (AGB)", "C*" => "Carbon star", "WD*" => "White dwarf", "V*" => "Variable star", "EB*" => "Eclipsing double star",
        "SB*" => "Double star (seen in its light)", "Em*" => "Star with bright gas around it", "Be*" => "Fast spinning hot star (Be)", "Y*O" | "YSO" => "Young star still forming", "MS*" => "Main-sequence star",
        "s*r" => "Red supergiant", "s*b" => "Blue supergiant", "LP*" => "Slowly pulsing giant star", "Mi*" => "Mira variable star", "Ce*" => "Cepheid: a pulsing yardstick star", "RR*" => "RR Lyrae: a pulsing old star",
        "Blue*" => "Blue star", "Psr" => "Pulsar", "Nova" | "No*" => "Nova", "SN" | "SN*" => "Supernova",
        "*Cl" | "Cl*" => "Star cluster", "GlC" | "GlCl" => "Globular cluster: an old ball of stars", "OpC" => "Open star cluster", "*Ass" | "As*" => "Loose group of young stars",
        "HII" => "Cloud of glowing hydrogen", "PN" => "Planetary nebula: gas shed by a dying star", "SNR" => "Remains of a supernova", "Neb" | "ISM" => "Cloud of gas and dust", "RfN" => "Dust cloud lit by a star",
        "DNe" | "DNeb" => "Dark dust cloud", "MCld" | "MoC" => "Cold gas cloud", "EmObj" | "EmO" => "Source of bright gas light",
        "IrS" | "IR" => "Infrared source", "UvS" | "UV" => "Ultraviolet source", "VisS" | "Opt" => "Visible light source", "RadioS" | "Rad" | "cm" | "mR" => "Radio source", "XrayS" | "X" => "X-ray source", "GammaS" | "gam" => "Gamma-ray source",
        "mm" | "smm" => "Source of millimetre waves", "ULX" => "Very bright X-ray source", "EmLS" => "Source with bright spectral lines", "AbLS" => "Gas cloud seen against a quasar",
        "" | "?" | "Other" | "err" => "Catalogued object, type unknown",
        c => return c.to_string(),
    };
    s.into()
}
/// The 88 constellations: IAU abbreviation and the Latin genitive used in star names.
pub const CONSTELLATIONS: [(&str, &str); 88] = [
    ("And", "Andromedae"), ("Ant", "Antliae"), ("Aps", "Apodis"), ("Aqr", "Aquarii"), ("Aql", "Aquilae"), ("Ara", "Arae"), ("Ari", "Arietis"), ("Aur", "Aurigae"),
    ("Boo", "Bootis"), ("Cae", "Caeli"), ("Cam", "Camelopardalis"), ("Cnc", "Cancri"), ("CVn", "Canum Venaticorum"), ("CMa", "Canis Majoris"), ("CMi", "Canis Minoris"), ("Cap", "Capricorni"),
    ("Car", "Carinae"), ("Cas", "Cassiopeiae"), ("Cen", "Centauri"), ("Cep", "Cephei"), ("Cet", "Ceti"), ("Cha", "Chamaeleontis"), ("Cir", "Circini"), ("Col", "Columbae"),
    ("Com", "Comae Berenices"), ("CrA", "Coronae Australis"), ("CrB", "Coronae Borealis"), ("Crv", "Corvi"), ("Crt", "Crateris"), ("Cru", "Crucis"), ("Cyg", "Cygni"), ("Del", "Delphini"),
    ("Dor", "Doradus"), ("Dra", "Draconis"), ("Equ", "Equulei"), ("Eri", "Eridani"), ("For", "Fornacis"), ("Gem", "Geminorum"), ("Gru", "Gruis"), ("Her", "Herculis"),
    ("Hor", "Horologii"), ("Hya", "Hydrae"), ("Hyi", "Hydri"), ("Ind", "Indi"), ("Lac", "Lacertae"), ("Leo", "Leonis"), ("LMi", "Leonis Minoris"), ("Lep", "Leporis"),
    ("Lib", "Librae"), ("Lup", "Lupi"), ("Lyn", "Lyncis"), ("Lyr", "Lyrae"), ("Men", "Mensae"), ("Mic", "Microscopii"), ("Mon", "Monocerotis"), ("Mus", "Muscae"),
    ("Nor", "Normae"), ("Oct", "Octantis"), ("Oph", "Ophiuchi"), ("Ori", "Orionis"), ("Pav", "Pavonis"), ("Peg", "Pegasi"), ("Per", "Persei"), ("Phe", "Phoenicis"),
    ("Pic", "Pictoris"), ("Psc", "Piscium"), ("PsA", "Piscis Austrini"), ("Pup", "Puppis"), ("Pyx", "Pyxidis"), ("Ret", "Reticuli"), ("Sge", "Sagittae"), ("Sgr", "Sagittarii"),
    ("Sco", "Scorpii"), ("Scl", "Sculptoris"), ("Sct", "Scuti"), ("Ser", "Serpentis"), ("Sex", "Sextantis"), ("Tau", "Tauri"), ("Tel", "Telescopii"), ("Tri", "Trianguli"),
    ("TrA", "Trianguli Australis"), ("Tuc", "Tucanae"), ("UMa", "Ursae Majoris"), ("UMi", "Ursae Minoris"), ("Vel", "Velorum"), ("Vir", "Virginis"), ("Vol", "Volantis"), ("Vul", "Vulpeculae"),
];
/// The Greek letters: SIMBAD's three-letter form, the full name some catalogues write, and the name people read.
const GREEK: [(&str, &str, &str); 24] = [
    ("alf", "alpha", "Alpha"), ("bet", "beta", "Beta"), ("gam", "gamma", "Gamma"), ("del", "delta", "Delta"), ("eps", "epsilon", "Epsilon"), ("zet", "zeta", "Zeta"),
    ("eta", "eta", "Eta"), ("tet", "theta", "Theta"), ("iot", "iota", "Iota"), ("kap", "kappa", "Kappa"), ("lam", "lambda", "Lambda"), ("mu.", "mu", "Mu"),
    ("nu.", "nu", "Nu"), ("ksi", "xi", "Xi"), ("omi", "omicron", "Omicron"), ("pi.", "pi", "Pi"), ("rho", "rho", "Rho"), ("sig", "sigma", "Sigma"),
    ("tau", "tau", "Tau"), ("ups", "upsilon", "Upsilon"), ("phi", "phi", "Phi"), ("chi", "chi", "Chi"), ("psi", "psi", "Psi"), ("ome", "omega", "Omega"),
];
fn superscript(d: &str) -> String { d.trim_start_matches('0').chars().map(|c| ['\u{2070}', '\u{b9}', '\u{b2}', '\u{b3}', '\u{2074}', '\u{2075}', '\u{2076}', '\u{2077}', '\u{2078}', '\u{2079}'][c.to_digit(10).unwrap_or(0) as usize]).collect() }
/// A Bayer, Flamsteed or variable star designation in words, or None.
fn star_words(s: &str) -> Option<(String, u8)> {
    let t: Vec<&str> = s.split_whitespace().collect();
    if t.len() < 2 || t.len() > 3 { return None; }
    let gen = CONSTELLATIONS.iter().find(|c| c.0.eq_ignore_ascii_case(t[1]))?.1;
    let part = match t.get(2) { Some(c) if c.len() <= 2 && c.chars().all(|c| c.is_ascii_alphabetic()) => format!(" {c}"), Some(_) => return None, None => String::new() };
    let d = t[0];
    let letters = d.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = &d[letters.len()..];
    let lower = letters.to_lowercase();
    if let Some(g) = GREEK.iter().find(|g| g.0 == lower || g.1 == lower || g.0.trim_end_matches('.') == lower) { return Some((format!("{}{} {gen}{part}", g.2, superscript(digits)), 0)); }
    if !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()) { return Some((format!("{d} {gen}{part}"), 1)); }
    // Variable stars: R to Z, RR to ZZ, AA to QZ, V335 and so on.
    let var = (d.len() <= 2 && d.chars().all(|c| c.is_ascii_uppercase())) || (d.starts_with('V') && d.len() > 1 && d[1..].chars().all(|c| c.is_ascii_digit()));
    var.then(|| (format!("{d} {gen}{part}"), 2))
}
/// A catalogue name the way people read it: "* iot Ori" -> "Iota Orionis", "V* V2451 Ori" -> "V2451 Orionis", "NAME Betelgeuse" -> "Betelgeuse".
/// Real catalogue names stay as they are, only SIMBAD's markers in front are left out.
pub fn readable(n: &str) -> String {
    let t = n.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some(p) = t.strip_prefix("NAME ") { return p.to_string(); }
    let bare = ["V* ", "** ", "* "].iter().find_map(|p| t.strip_prefix(p)).unwrap_or(&t);
    star_words(bare).map(|w| w.0).unwrap_or_else(|| bare.to_string())
}
/// 0 for a proper name, 1 to 3 for Bayer, Flamsteed and variable star names, None for anything else.
pub fn star_name_rank(n: &str) -> Option<u8> {
    let t = n.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.starts_with("NAME ") { return Some(0); }
    let bare = ["V* ", "** ", "* "].iter().find_map(|p| t.strip_prefix(p)).unwrap_or(&t);
    star_words(bare).map(|w| w.1 + 1)
}

/// What a survey name says about a source when no type is catalogued.
pub fn by_survey(name: &str) -> Option<String> {
    let s = [("SSTSL2", "Infrared source (seen by the Spitzer telescope)"), ("SSTGLMC", "Infrared source (seen by the Spitzer telescope)"), ("WISEA", "Infrared source (seen by WISE)"), ("WISE", "Infrared source (seen by WISE)"), ("2MASS", "Infrared source (seen by 2MASS)"), ("GALEX", "Ultraviolet source (seen by GALEX)"), ("SDSS", "Visible light source (seen by SDSS)"), ("XMM", "X-ray source (seen by XMM-Newton)"), ("CXO", "X-ray source (seen by Chandra)")];
    s.iter().find(|(p, _)| name.starts_with(p)).map(|(_, k)| k.to_string())
}
pub fn is_star(code: &str) -> bool { let c = code.trim(); c.ends_with('*') && c != "Cl*" && c != "As*" && c != "No*" && c != "SN*" }
pub fn is_galaxy(code: &str) -> bool {
    matches!(code.trim(), "G" | "GPair" | "PaG" | "GiP" | "GTrpl" | "GGroup" | "GrG" | "CGG" | "GClstr" | "ClG" | "GiG" | "GiC" | "BiC" | "IG" | "SBG" | "H2G" | "HIIG" | "EmG" | "LSB" | "bCG" | "AGN" | "Sy1" | "Sy2" | "SyG" | "LIN" | "QSO" | "Bla" | "BLL" | "rG" | "QGroup")
}

/// "K5III" -> "Orange giant star"
pub fn star_kind(sp: &str) -> Option<String> {
    let s = sp.trim();
    if s.starts_with("D") && !s.starts_with("Del") { return Some("White dwarf".into()); }
    let s = s.trim_start_matches("sd").trim_start_matches('d').trim_start_matches('g');
    let colour = match s.chars().next()? { 'O' => "Blue", 'B' => "Blue-white", 'A' => "White", 'F' => "Yellow-white", 'G' => "Yellow", 'K' => "Orange", 'M' => "Red", 'C' | 'N' | 'R' => return Some("Carbon star".into()), 'L' | 'T' | 'Y' => return Some("Brown dwarf".into()), 'W' => return Some("Wolf-Rayet star: a hot star losing its outer layers".into()), _ => return None };
    // The luminosity class is the roman number after the digits.
    let rest: String = s[1..].chars().skip_while(|c| c.is_ascii_digit() || *c == '.' || *c == '/' || *c == '-' || *c == '+').collect();
    let stage = if rest.starts_with("III") { "giant star" } else if rest.starts_with("II") { "bright giant star" } else if rest.starts_with("IV") { "subgiant star" } else if rest.starts_with('V') { "main-sequence star" } else if rest.starts_with('I') || rest.starts_with("0") { "supergiant star" } else { "star" };
    let like_sun = colour == "Yellow" && stage == "main-sequence star";
    Some(format!("{colour} {stage}{}", if like_sun { ", like the Sun" } else { "" }))
}

/// Light travel distance for a redshift, flat Lambda-CDM with H0 = 70 km/s/Mpc and Omega matter 0.3, in light-years.
pub fn travel_ly(z: f64) -> f64 {
    let n = 400;
    let f = |x: f64| 1.0 / ((1.0 + x) * (0.3 * (1.0 + x).powi(3) + 0.7).sqrt());
    let h = z / n as f64;
    let s: f64 = (0..=n).map(|i| { let w = if i == 0 || i == n { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 }; w * f(i as f64 * h) }).sum::<f64>() * h / 3.0;
    // c / H0 in light-years: 299792.458 / 70 Mpc
    s * 299_792.458 / 70.0 * 3.261_563_777e6
}
/// "about 560 million light-years"
pub fn ly(v: f64) -> String {
    let two = |x: f64| { let p = 10f64.powf(x.log10().floor() - 1.0); (x / p).round() * p };
    if v >= 1e9 { format!("about {:.1} billion light-years", v / 1e9) }
    else if v >= 1e6 { format!("about {} million light-years", two(v / 1e6).round() as u64) }
    else { let r = two(v).round() as u64; let s = r.to_string(); let mut o = String::new(); for (i, c) in s.chars().enumerate() { if i > 0 && (s.len() - i) % 3 == 0 { o.push(','); } o.push(c); } format!("about {o} light-years") }
}
/// Distance in words from redshift or parallax, with how it was found.
pub fn distance(z: Option<f64>, plx: Option<(f64, f64)>, star: bool) -> Option<String> {
    // A parallax tells the distance only when it is measured well: within 10 % it is given plainly, up to 30 % as rough, beyond that not at all.
    if let Some((p, e)) = plx.filter(|(p, e)| *p > 0.0 && e / p <= 0.3) {
        let d = ly(1000.0 / p * 3.261_563_777);
        return Some(if e / p <= 0.1 { format!("{d}, from its parallax") } else { format!("roughly {}, from a parallax that is uncertain by {:.0}%", d.trim_start_matches("about "), e / p * 100.0) });
    }
    if plx.is_some() && star { return None; }
    let z = z.filter(|_| !star)?;
    if z < 0.003 { return (z > -0.01).then(|| format!("Too near for its redshift (z = {z:.4}) to give a distance")); }
    Some(format!("{}, light travel time from its redshift (z = {})", ly(travel_ly(z)), trim(z)))
}
fn trim(z: f64) -> String { let s = format!("{z:.4}"); if z >= 0.1 { format!("{z:.3}") } else { s } }
/// "magnitude 7.7 (V), binoculars"
pub fn brightness(m: f64, band: &str) -> String {
    let eye = if m <= 6.0 { "visible to the eye under a dark sky" } else if m <= 9.5 { "binoculars show it" } else if m <= 13.0 { "a small telescope shows it" } else if m <= 18.0 { "a large telescope shows it" } else { "only big observatories see it" };
    if band.trim().is_empty() { format!("magnitude {m:.1}, {eye}") } else { format!("magnitude {m:.1} ({}), {eye}", band.trim()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plain_words() {
        assert_eq!(star_kind("K5III").unwrap(), "Orange giant star");
        assert_eq!(star_kind("G2V").unwrap(), "Yellow main-sequence star, like the Sun");
        assert_eq!(kind("GTrpl"), "Group of three galaxies");
        assert_eq!(kind("Zz9"), "Zz9");
        assert!(is_star("PM*") && is_star("*") && !is_star("*Cl") && !is_star("Cl*"));
        // z = 0.0408: about 555 million light-years of light travel.
        let d = travel_ly(0.040798);
        assert!((5.4e8..5.7e8).contains(&d), "{d}");
        assert_eq!(ly(d), "about 550 million light-years");
        assert_eq!(ly(1632.0), "about 1,600 light-years");
        assert!(distance(None, Some((1.9971, 0.03)), true).unwrap().starts_with("about 1,600 light-years"));
        assert_eq!(distance(None, Some((1.40, 0.22)), true).unwrap(), "roughly 2,300 light-years, from a parallax that is uncertain by 16%");
        assert_eq!(distance(None, Some((1.9969, 0.7299)), true), None, "37 % uncertain: no distance");
        assert_eq!(distance(None, Some((-0.5, 0.2)), true), None, "negative parallax: no distance");
        assert_eq!(CONSTELLATIONS.iter().map(|c| c.0).collect::<std::collections::HashSet<_>>().len(), 88);
        for (raw, want) in [("* iot Ori", "Iota Orionis"), ("* iot Ori B", "Iota Orionis B"), ("iota Ori", "Iota Orionis"), ("* alf01 Cap", "Alpha\u{b9} Capricorni"), ("* tet01 Ori C", "Theta\u{b9} Orionis C"),
            ("* mu. Cep", "Mu Cephei"), ("* 23 Ori", "23 Orionis"), ("V* V2451 Ori", "V2451 Orionis"), ("V* BM Ori", "BM Orionis"), ("** STF 747", "STF 747"), ("NAME Betelgeuse", "Betelgeuse"),
            ("* alf CMa", "Alpha Canis Majoris"), ("NGC 1980", "NGC 1980"), ("HD 37043", "HD 37043"), ("2MASS J05352641-0555266", "2MASS J05352641-0555266"), ("[SKN2015] AzTEC-Ori 313", "[SKN2015] AzTEC-Ori 313")] {
            assert_eq!(readable(raw), want, "{raw}");
        }
    }
}
