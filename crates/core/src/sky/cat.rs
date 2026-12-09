//! The catalogue questions (NED, SIMBAD, VizieR) and their answers as rows.
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Ask { Ned, Simbad, Hip, Hip2, Gaia, LedaNear, LedaBig }
pub const ALL: [Ask; 7] = [Ask::Ned, Ask::Simbad, Ask::Hip, Ask::Hip2, Ask::Gaia, Ask::LedaNear, Ask::LedaBig];

impl Ask {
    pub fn key(self) -> &'static str { match self { Ask::Ned => "ned", Ask::Simbad => "simbad", Ask::Hip => "hip", Ask::Hip2 => "hip2", Ask::Gaia => "gaia", Ask::LedaNear => "leda", Ask::LedaBig => "ledabig" } }
    /// Name to show people.
    pub fn name(self) -> &'static str { match self { Ask::Ned => "NED", Ask::Simbad => "SIMBAD", Ask::Hip | Ask::Hip2 => "Hipparcos", Ask::Gaia => "Gaia", Ask::LedaNear | Ask::LedaBig => "HyperLEDA" } }
    /// Addresses to try in order, the first is the main service, the rest are mirrors.
    pub fn urls(self, ra: f64, de: f64) -> Vec<String> {
        match self {
            Ask::Ned => vec![format!("https://ned.ipac.caltech.edu/cgi-bin/objsearch?search_type=Near+Position+Search&in_csys=Equatorial&in_equinox=J2000.0&lon={ra:.6}d&lat={de:.6}d&radius=1.0&of=ascii_bar&out_csys=Equatorial&out_equinox=J2000.0&obj_sort=Distance+to+search+center&list_limit=40"), {
                // NED's table service: same objects, no type codes for most survey sources, but it stays up when the search page does not.
                let q = format!("SELECT TOP 40 prefname, prefphytype, ra, dec, z, DISTANCE(POINT('ICRS', ra, dec), POINT('ICRS', {ra:.6}, {de:.6})) AS d FROM NEDTAP.objdir WHERE CONTAINS(POINT('ICRS', ra, dec), CIRCLE('ICRS', {ra:.6}, {de:.6}, 0.016667)) = 1 ORDER BY d");
                format!("https://ned.ipac.caltech.edu/tap/sync?request=doQuery&lang=ADQL&format=tsv&query={}", enc(&q))
            }],
            Ask::Simbad => {
                let q = format!("SELECT TOP 40 b.main_id, b.otype, b.ra, b.dec, b.sp_type, b.plx_value, b.plx_err, b.rvz_redshift, f.V, DISTANCE(POINT('ICRS', b.ra, b.dec), POINT('ICRS', {ra:.6}, {de:.6})) AS d FROM basic AS b LEFT JOIN allfluxes AS f ON b.oid = f.oidref WHERE CONTAINS(POINT('ICRS', b.ra, b.dec), CIRCLE('ICRS', {ra:.6}, {de:.6}, 0.016667)) = 1 ORDER BY d");
                let tail = format!("/simbad/sim-tap/sync?request=doQuery&lang=adql&format=tsv&query={}", enc(&q));
                vec![format!("https://simbad.cds.unistra.fr{tail}"), format!("https://simbad.cfa.harvard.edu{tail}")]
            }
            _ => {
                let (src, r, out, more) = match self {
                    Ask::Hip => ("I/239/hip_main", "-c.rs=30", "HIP,HD,Vmag,SpType,_RA,_DE", ""),
                    // the new reduction of Hipparcos (van Leeuwen 2007): better parallaxes for bright stars that Gaia measures badly
                    Ask::Hip2 => ("I/311/hip2", "-c.rs=30", "HIP,Plx,e_Plx,_RA,_DE", ""),
                    Ask::Gaia => ("I/355/gaiadr3", "-c.rs=10", "Source,Gmag,Plx,e_Plx,_RA,_DE", ""),
                    Ask::LedaNear => ("VII/237/pgc", "-c.rs=60", "PGC,ANames,logD25,logR25,PA,_RA,_DE", ""),
                    _ => ("VII/237/pgc", "-c.rm=20", "PGC,ANames,logD25,logR25,PA,_RA,_DE", "&logD25=%3E1.0"),
                };
                let tail = format!("/viz-bin/asu-tsv?-source={}&-c={}&{r}&-out={}&-sort=_r&-out.max=40{more}", enc(src), enc(&format!("{ra:.6} {de:+.6}")), enc(out));
                vec![format!("https://vizier.cfa.harvard.edu{tail}"), format!("https://vizier.cds.unistra.fr{tail}")]
            }
        }
    }
    pub fn parse(self, t: &str) -> Result<Vec<Row>, String> {
        match self { Ask::Ned => ned(t), Ask::Simbad => simbad(t), _ => vizier(self, t) }
    }
}

/// Percent encoding for a query value.
pub fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() { if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { o.push(b as char) } else { let _ = write!(o, "%{b:02X}"); } }
    o
}

/// One catalogue entry.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Row {
    pub ask: Ask,
    pub name: String,
    pub aka: Vec<String>,
    /// object type code of the catalogue (NED or SIMBAD), empty when unknown
    pub code: String,
    pub ra: f64, pub dec: f64,
    pub z: Option<f64>,
    /// magnitude and band
    pub mag: Option<(f64, String)>,
    pub sp: Option<String>,
    /// parallax and its error, milliarcseconds
    pub plx: Option<(f64, f64)>,
    /// galaxy outline: semi-major and semi-minor axis in arcseconds, position angle in degrees
    pub shape: Option<(f64, f64, Option<f64>)>,
}
impl Row {
    fn new(ask: Ask, name: String, ra: f64, dec: f64) -> Row { Row { ask, name: tidy(&name), aka: vec![], code: String::new(), ra, dec, z: None, mag: None, sp: None, plx: None, shape: None } }
}

/// "NGC  1316A" -> "NGC 1316A", "NGC1317" -> "NGC 1317"
pub fn tidy(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    for p in ["NGC", "IC", "UGC", "PGC", "HD", "HIP"] {
        if let Some(r) = s.strip_prefix(p) { if r.starts_with(|c: char| c.is_ascii_digit()) { return format!("{p} {r}"); } }
    }
    s
}

/// Most rows taken from one answer.
const ROWS: usize = 200;
fn num(s: &str) -> Option<f64> { s.trim().trim_matches('"').parse::<f64>().ok().filter(|v| v.is_finite()) }
fn text(s: &str) -> String { s.trim().trim_matches('"').trim().to_string() }

fn ned(t: &str) -> Result<Vec<Row>, String> {
    if t.starts_with("prefname\t") {
        let (h, rows) = table(t).ok_or("NED's answer was empty")?;
        let at = |n: &str| h.iter().position(|c| c == n);
        let get = |r: &Vec<String>, n: &str| at(n).and_then(|i| r.get(i)).map(|s| text(s)).unwrap_or_default();
        return Ok(rows.iter().filter_map(|r| {
            let mut o = Row::new(Ask::Ned, get(r, "prefname"), num(&get(r, "ra"))?, num(&get(r, "dec"))?);
            o.code = get(r, "prefphytype").trim_start_matches('!').to_string();
            o.z = num(&get(r, "z"));
            (!o.name.is_empty()).then_some(o)
        }).collect());
    }
    let mut cols: Option<Vec<String>> = None;
    let mut out = vec![];
    for l in t.lines() {
        let f: Vec<&str> = l.split('|').map(|s| s.trim()).collect();
        let Some(c) = &cols else { if f.len() > 5 && f[0] == "No." { cols = Some(f.iter().map(|s| s.to_string()).collect()); } continue };
        if f.len() < 5 { continue; }
        let get = |n: &str| c.iter().position(|x| x == n).and_then(|i| f.get(i)).copied().unwrap_or("");
        let (Some(ra), Some(de)) = (num(get("RA")), num(get("DEC"))) else { continue };
        let mut r = Row::new(Ask::Ned, get("Object Name").to_string(), ra, de);
        r.code = get("Type").trim_start_matches('!').to_string();
        r.z = num(get("Redshift"));
        let m = get("Magnitude and Filter");
        let digits: String = m.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect();
        r.mag = num(&digits).map(|v| (v, m[digits.len()..].trim().to_string()));
        if !r.name.is_empty() { out.push(r); }
        if out.len() >= ROWS { break; }
    }
    if cols.is_none() { return Err(if t.to_lowercase().contains("<html") { "NED sent a web page instead of a table".into() } else { "NED's answer had no table".into() }); }
    Ok(out)
}

/// Tab separated tables with a header line. VizieR adds a units line and a dash line after it and comments with #.
fn table(t: &str) -> Option<(Vec<String>, Vec<Vec<String>>)> {
    let mut lines = t.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#'));
    let head: Vec<String> = lines.next()?.split('\t').map(text).collect();
    let rows = lines.filter(|l| !l.starts_with('-')).take(ROWS).map(|l| l.split('\t').map(|s| s.to_string()).collect::<Vec<_>>()).filter(|r| r.len() == head.len()).collect();
    Some((head, rows))
}

fn simbad(t: &str) -> Result<Vec<Row>, String> {
    if t.trim_start().starts_with('<') { return Err("SIMBAD sent a web page instead of a table".into()); }
    let (h, rows) = table(t).ok_or("SIMBAD's answer was empty")?;
    if !h.iter().any(|c| c == "main_id") { return Err("SIMBAD's answer had no table".into()); }
    let at = |n: &str| h.iter().position(|c| c == n);
    fn pick(r: &[String], i: Option<usize>) -> &str { i.and_then(|i| r.get(i)).map(|s| s.trim()).unwrap_or("") }
    let get = |r: &Vec<String>, n: &str| -> String { pick(r, at(n)).to_string() };
    Ok(rows.iter().filter_map(|r| {
        let mut o = Row::new(Ask::Simbad, text(&get(r, "main_id")), num(&get(r, "ra"))?, num(&get(r, "dec"))?);
        o.code = text(&get(r, "otype"));
        o.sp = Some(text(&get(r, "sp_type"))).filter(|s| !s.is_empty());
        o.z = num(&get(r, "rvz_redshift"));
        o.mag = num(&get(r, "V")).map(|v| (v, "V".into()));
        o.plx = num(&get(r, "plx_value")).map(|p| (p, num(&get(r, "plx_err")).unwrap_or(f64::INFINITY)));
        (!o.name.is_empty()).then_some(o)
    }).collect())
}

fn vizier(a: Ask, t: &str) -> Result<Vec<Row>, String> {
    if t.trim_start().starts_with('<') { return Err("VizieR sent a web page instead of a table".into()); }
    if t.contains("QUERY_STATUS=ERROR") || t.lines().any(|l| l.starts_with("#INFO\tError=")) {
        let why = t.lines().filter_map(|l| l.strip_prefix("#INFO\tError=")).map(str::trim).find(|s| !s.is_empty()).unwrap_or("unknown error");
        return Err(format!("VizieR could not answer ({why})"));
    }
    // No match at all gives comments only.
    let Some((h, rows)) = table(t) else { return if t.contains("#") { Ok(vec![]) } else { Err("VizieR's answer was empty".into()) } };
    let at = |p: &str| h.iter().position(|c| c == p || (p.starts_with('_') && c.starts_with(p)));
    fn pick(r: &[String], i: Option<usize>) -> &str { i.and_then(|i| r.get(i)).map(|s| s.trim()).unwrap_or("") }
    let get = |r: &Vec<String>, n: &str| -> String { pick(r, at(n)).to_string() };
    Ok(rows.iter().filter_map(|r| {
        let (ra, de) = (num(&get(r, "_RA"))?, num(&get(r, "_DE"))?);
        Some(match a {
            Ask::Hip => {
                let mut o = Row::new(a, format!("HIP {}", get(r, "HIP")), ra, de);
                if !get(r, "HD").is_empty() { o.aka.push(format!("HD {}", get(r, "HD"))); }
                o.code = "*".into();
                o.mag = num(&get(r, "Vmag")).map(|v| (v, "V".into()));
                o.sp = Some(get(r, "SpType")).filter(|s| !s.is_empty());
                o
            }
            Ask::Hip2 => {
                let mut o = Row::new(a, format!("HIP {}", get(r, "HIP")), ra, de);
                o.code = "*".into();
                o.plx = num(&get(r, "Plx")).map(|p| (p, num(&get(r, "e_Plx")).unwrap_or(f64::INFINITY)));
                o
            }
            Ask::Gaia => {
                let mut o = Row::new(a, format!("Gaia DR3 {}", get(r, "Source")), ra, de);
                o.mag = num(&get(r, "Gmag")).map(|v| (v, "G".into()));
                o.plx = num(&get(r, "Plx")).map(|p| (p, num(&get(r, "e_Plx")).unwrap_or(f64::INFINITY)));
                o
            }
            _ => {
                let mut o = Row::new(a, format!("PGC {}", get(r, "PGC")), ra, de);
                o.aka = get(r, "ANames").split_whitespace().map(tidy).collect();
                o.code = "G".into();
                if let Some(d) = num(&get(r, "logD25")) {
                    let major = 3.0 * 10f64.powf(d);
                    o.shape = Some((major, major / 10f64.powf(num(&get(r, "logR25")).unwrap_or(0.0).max(0.0)), num(&get(r, "PA"))));
                }
                o
            }
        })
    }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn outages_are_errors_not_empty_answers() {
        // What vizier.cfa.harvard.edu sent on 2026-12-09 at 11:13 while its database was down.
        let t = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sky/vizier_outage.txt")).unwrap();
        assert!(Ask::LedaNear.parse(&t).unwrap_err().contains("not currently reachable"));
        assert!(Ask::Simbad.parse("<html><body>404</body></html>").is_err());
        assert!(Ask::Ned.parse("Service Unavailable").is_err());
        // NED's table service (saved 2026-12-09 while its search page answered 503).
        let r = Ask::Ned.parse("prefname	prefphytype	ra	dec	z	d
\"SSTSL2 J032310.41-371558.0\"		50.793400626	-37.266136301		8.6e-5
\"NGC 1316:[SFF2016] 12039\"	\"*Cl\"	50.7922916666667	-37.2672222222222		0.0014
").unwrap();
        assert_eq!((r.len(), r[0].name.as_str(), r[1].code.as_str()), (2, "SSTSL2 J032310.41-371558.0", "*Cl"));
        assert_eq!(crate::sky::words::by_survey(&r[0].name).unwrap(), "Infrared source (seen by the Spitzer telescope)");
        // A real empty answer is fine.
        assert_eq!(Ask::Ned.parse("Message:No object found\n\nNo.|Object Name|RA|DEC|Type|Velocity|Redshift|Redshift Flag|Magnitude and Filter|Distance (arcmin)\n").unwrap().len(), 0);
    }
}
