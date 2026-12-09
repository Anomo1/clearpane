//! AVM (Astronomy Visualization Metadata) tags from a picture's XMP packet.
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The sky solution of a picture. `cd` is in degrees per pixel of the reference size, FITS order (1_1, 1_2, 2_1, 2_2).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Avm { pub cd: [f64; 4], pub crval: [f64; 2], pub crpix: Option<[f64; 2]>, pub dim: Option<[f64; 2]> }

impl Avm {
    /// Same sky solution, apart from where its reference pixel sits.
    pub fn same_sky(&self, o: &Avm) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() <= 1e-9_f64.max(a.abs().max(b.abs()) * 1e-7);
        (0..2).all(|i| near(self.crval[i], o.crval[i])) && (0..4).all(|i| near(self.cd[i], o.cd[i]))
    }
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> { h.windows(n.len()).position(|w| w == n) }
fn packet(b: &[u8]) -> Option<String> {
    let i = find(b, b"<x:xmpmeta")?;
    let j = find(&b[i..], b"</x:xmpmeta>")?;
    Some(String::from_utf8_lossy(&b[i..i + j + 12]).into_owned())
}
fn read_up_to(f: &mut std::fs::File, n: usize) -> std::io::Result<Vec<u8>> { let mut v = Vec::with_capacity(n); f.take(n as u64).read_to_end(&mut v)?; Ok(v) }

/// The XMP packet: in the first megabyte, or for TIFF where tag 700 of the first directory points.
pub fn xmp(p: &Path) -> std::io::Result<Option<String>> {
    let mut f = std::fs::File::open(p)?;
    let head = read_up_to(&mut f, 1 << 20)?;
    if let Some(s) = packet(&head) { return Ok(Some(s)); }
    if head.len() < 8 || !(head.starts_with(b"II*\0") || head.starts_with(b"MM\0*")) { return Ok(None); }
    let le = head[0] == b'I';
    let u16_ = |b: &[u8]| if le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) };
    let u32_ = |b: &[u8]| if le { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) };
    f.seek(SeekFrom::Start(u32_(&head[4..8]) as u64))?;
    let c = read_up_to(&mut f, 2)?;
    if c.len() < 2 { return Ok(None); }
    let n = u16_(&c) as usize;
    let d = read_up_to(&mut f, n.min(4096) * 12)?;
    for e in d.chunks_exact(12) {
        if u16_(&e[0..2]) != 700 { continue; }
        let (count, off) = (u32_(&e[4..8]) as usize, u32_(&e[8..12]) as u64);
        if count <= 4 || count > 8 << 20 { return Ok(None); }
        f.seek(SeekFrom::Start(off))?;
        return Ok(packet(&read_up_to(&mut f, count)?));
    }
    Ok(None)
}

fn strip_tags(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut inside = false;
    for c in s.chars() { match c { '<' => { inside = true; o.push(' '); } '>' => inside = false, c if !inside => o.push(c), _ => {} } }
    o.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'")
}

/// One field, written either as an attribute or as an element (which may hold an rdf list).
pub fn field(x: &str, name: &str) -> Option<String> {
    let tag = format!("avm:{name}");
    let mut from = 0;
    for _ in 0..256 {
        let Some(i) = x[from..].find(&tag) else { break };
        let at = from + i;
        let after = at + tag.len();
        from = after;
        if at > 0 && x.as_bytes()[at - 1] == b'/' { continue; }
        let rest = &x[after..];
        let c = rest.chars().next()?;
        if c == '=' {
            let r = rest[1..].trim_start();
            let Some(q) = r.chars().next().filter(|q| *q == '"' || *q == '\'') else { continue };
            let end = r[1..].find(q)?;
            return Some(strip_tags(&r[1..1 + end]));
        }
        if c == '>' || c.is_whitespace() || c == '/' {
            let open_end = rest.find('>')?;
            if rest[..open_end].ends_with('/') { from = after + open_end; continue; }
            let body = after + open_end + 1;
            let end = x[body..].find(&format!("</{tag}>"))?;
            return Some(strip_tags(&x[body..body + end]));
        }
    }
    None
}
fn nums(s: &str) -> Vec<f64> { s.split(|c: char| c.is_whitespace() || c == ',' || c == ';').filter(|t| !t.is_empty()).filter_map(|t| t.parse::<f64>().ok()).filter(|v| v.is_finite()).collect() }
fn pair(v: Vec<f64>) -> Option<[f64; 2]> { (v.len() == 2).then(|| [v[0], v[1]]) }

/// Ok(None): no sky tags. Err: tags that this program cannot use, with the reason.
pub fn parse(x: &str) -> Result<Option<Avm>, String> {
    let Some(crval) = field(x, "Spatial.ReferenceValue") else { return Ok(None) };
    let crval = pair(nums(&crval)).ok_or("The sky position in this picture's tags is damaged.")?;
    if let Some(p) = field(x, "Spatial.CoordsystemProjection").map(|s| s.trim().to_uppercase()).filter(|s| !s.is_empty()) {
        if p != "TAN" { return Err(format!("This picture uses the {p} sky projection. Only TAN is supported.")); }
    }
    if let Some(f) = field(x, "Spatial.CoordinateFrame").map(|s| s.trim().to_uppercase()).filter(|s| !s.is_empty()) {
        if f != "ICRS" && f != "FK5" { return Err(format!("This picture's sky directions are in the {f} frame. Only ICRS and FK5 are supported.")); }
    }
    let cd = match field(x, "Spatial.CDMatrix").map(|s| nums(&s)) {
        Some(v) if v.len() == 4 => [v[0], v[1], v[2], v[3]],
        _ => {
            let s = field(x, "Spatial.Scale").and_then(|s| pair(nums(&s))).ok_or("This picture's tags have a sky position but no scale.")?;
            let r = field(x, "Spatial.Rotation").map(|s| nums(&s)).and_then(|v| v.first().copied()).unwrap_or(0.0).to_radians();
            [s[0] * r.cos(), -s[1] * r.sin(), s[0] * r.sin(), s[1] * r.cos()]
        }
    };
    let det = cd[0] * cd[3] - cd[1] * cd[2];
    if det.is_nan() || det.abs() <= 1e-20 || det.abs() > 1.0 { return Err("This picture's sky scale is damaged.".into()); }
    let crpix = field(x, "Spatial.ReferencePixel").and_then(|s| pair(nums(&s)));
    let dim = field(x, "Spatial.ReferenceDimension").and_then(|s| pair(nums(&s))).filter(|d| d[0] >= 1.0 && d[1] >= 1.0 && d[0] < 1e7 && d[1] < 1e7);
    Ok(Some(Avm { cd, crval, crpix, dim }))
}

pub fn read(p: &Path) -> Result<Option<Avm>, String> {
    match xmp(p) { Ok(Some(x)) => parse(&x), Ok(None) => Ok(None), Err(e) => Err(format!("Could not read the file's tags: {e}")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SEQ: &str = r#"<x:xmpmeta><rdf:Description avm:Spatial.CoordsystemProjection="TAN"><avm:Spatial.CDMatrix><rdf:Seq><rdf:li>-1.663926593774e-05</rdf:li><rdf:li>-2.562765702053e-05</rdf:li><rdf:li>-2.562765702053e-05</rdf:li><rdf:li>1.663926593774e-05</rdf:li></rdf:Seq></avm:Spatial.CDMatrix><avm:Spatial.ReferenceValue><rdf:Seq><rdf:li>50.6476631048</rdf:li><rdf:li>-37.1624376742</rdf:li></rdf:Seq></avm:Spatial.ReferenceValue><avm:Spatial.ReferencePixel><rdf:Seq><rdf:li>13275.0000</rdf:li><rdf:li>12243.0000</rdf:li></rdf:Seq></avm:Spatial.ReferencePixel><avm:Spatial.ReferenceDimension><rdf:Seq><rdf:li>30237</rdf:li><rdf:li>19976</rdf:li></rdf:Seq></avm:Spatial.ReferenceDimension></rdf:Description></x:xmpmeta>"#;
    #[test]
    fn reads_lists_and_attributes() {
        let a = parse(SEQ).unwrap().unwrap();
        assert_eq!(a.crval, [50.6476631048, -37.1624376742]);
        assert_eq!(a.crpix, Some([13275.0, 12243.0]));
        assert_eq!(a.dim, Some([30237.0, 19976.0]));
        assert_eq!(a.cd[1], -2.562765702053e-05);
        let b = parse(r#"<x avm:Spatial.ReferenceValue="10 20" avm:Spatial.Scale="-3.055555555556e-05 3.055555555556e-05" avm:Spatial.Rotation="57.005550"/>"#).unwrap().unwrap();
        for i in 0..4 { assert!((b.cd[i] - a.cd[i]).abs() < 1e-9, "scale and rotation give the CD matrix"); }
        assert!(b.crpix.is_none());
        assert!(parse("<x avm:Spatial.ReferenceValue=\"1 2\" avm:Spatial.CoordsystemProjection=\"SIN\" avm:Spatial.Scale=\"1e-5 1e-5\"/>").is_err());
        assert_eq!(parse("<x avm:Spatial.Quality=\"Full\"/>").unwrap(), None);
    }
}
