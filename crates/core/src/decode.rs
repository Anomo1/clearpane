//! Finds out what a file really is and opens it. The extension is only a hint.
use crate::pyramid::{Doc, MemPicture, HUGE};
use crate::source::{FileSource, MemSource, Source};
use crate::{exif, jpeg, turbo, wic};
use std::path::Path;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum OpenError {
    Gone,
    /// file type, name of the missing Windows extension when known
    Unsupported(String, Option<&'static str>),
    Damaged(String),
    Io(String),
    /// for the player, true = sound
    Media(bool),
    /// nothing to play the sound with
    NoSound,
    Cancelled,
}
impl std::fmt::Display for OpenError { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "{self:?}") } }
impl From<std::io::Error> for OpenError {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind::*;
        match e.kind() { NotFound | NotConnected | NetworkUnreachable | HostUnreachable => OpenError::Gone, _ => match e.raw_os_error() { Some(3 | 21 | 53 | 67 | 1167) => OpenError::Gone, _ => OpenError::Io(e.to_string()) } }
    }
}
impl From<String> for OpenError { fn from(e: String) -> Self { OpenError::Damaged(e) } }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Jpeg, Png, Webp, Gif, Bmp, Tiff, Ico, Svg, Heic, Avif, Jxl, Raw, Video, Audio, Other }
impl Kind {
    pub fn name(self) -> &'static str {
        match self { Kind::Jpeg => "JPEG", Kind::Png => "PNG", Kind::Webp => "WebP", Kind::Gif => "GIF", Kind::Bmp => "BMP", Kind::Tiff => "TIFF", Kind::Ico => "Icon", Kind::Svg => "SVG", Kind::Heic => "HEIC", Kind::Avif => "AVIF", Kind::Jxl => "JPEG XL", Kind::Raw => "Camera raw", Kind::Video => "Video", Kind::Audio => "Sound", Kind::Other => "Unknown" }
    }
}

pub const IMAGE_EXT: &[&str] = &["jpg", "jpeg", "jpe", "jfif", "jif", "png", "apng", "webp", "gif", "bmp", "dib", "rle", "tif", "tiff", "ico", "cur", "icns", "svg", "svgz", "heic", "heif", "hif", "avif", "avifs", "jxr", "wdp", "hdp", "psd", "psb", "jxl", "exr", "hdr", "rgbe", "dds", "tga", "icb", "vda", "vst", "jp2", "j2k", "j2c", "jpc", "jpf", "jpx", "jls", "pcx", "pbm", "pgm", "ppm", "pnm", "pam", "pfm", "qoi", "sgi", "rgba", "bw", "ras", "sun", "xbm", "xpm", "xwd", "fits", "fit", "fts", "dpx", "pcd", "pct", "pict", "wbmp", "ptx", "pgx", "iff", "lbm", "ilbm", "ham", "3fr", "arw", "cr2", "cr3", "crw", "dcr", "dng", "erf", "fff", "gpr", "iiq", "k25", "kdc", "mef", "mos", "mrw", "nef", "nrw", "orf", "pef", "raf", "rw2", "rwl", "sr2", "srf", "srw", "x3f"];
pub const VIDEO_EXT: &[&str] = &["mp4", "mov", "mkv", "webm", "avi", "m4v", "wmv", "mpg", "mpeg", "ts", "m2ts", "mts", "3gp", "flv", "ogv", "3g2", "3gp2", "3gpp", "264", "265", "amv", "asf", "avs", "avc", "av1", "bik", "cavs", "cdxl", "cine", "divx", "dv", "dif", "dvr-ms", "evo", "f4v", "flc", "fli", "flic", "gxf", "h261", "h263", "h264", "h265", "hevc", "hnm", "ifv", "ipu", "ismv", "ivf", "ivr", "kux", "lrv", "lxf", "m1v", "m2p", "m2t", "m2v", "mj2", "mjp", "mjpeg", "mjpg", "mk3d", "mks", "mlv", "moflex", "mp2v", "mp4v", "mpe", "mpv", "mpv2", "mqv", "mv", "mvi", "mxf", "nsv", "nut", "nuv", "obu", "ogm", "ogx", "paf", "pmp", "pva", "qt", "r3d", "rl2", "rm", "rmvb", "roq", "rpl", "rv", "ser", "smk", "swf", "thp", "tod", "tp", "trp", "ty", "usm", "vc1", "vid", "viv", "vivo", "vob", "vro", "vvc", "wm", "wtv", "xmv", "xvid", "y4m", "yop"];
pub fn ext_of(p: &Path) -> String { p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default() }
pub const AUDIO_EXT: &[&str] = &["mp3", "flac", "wav", "m4a", "aac", "ogg", "oga", "opus", "wma", "aiff", "aif", "m4b", "mka", "ape", "ac3", "8svx", "aa3", "aax", "ac4", "adts", "adx", "aea", "afc", "aifc", "amr", "apac", "apm", "ast", "au", "awb", "bfstm", "binka", "bonk", "brstm", "caf", "dff", "dfpwm", "dsf", "dss", "dts", "dtshd", "ec3", "eac3", "fsb", "g722", "gsm", "hca", "iamf", "it", "laf", "latm", "lc3", "loas", "m4r", "mlp", "mod", "mp1", "mp2", "mpa", "mpc", "mpp", "mtm", "oma", "omg", "osq", "ptm", "qcp", "qoa", "ra", "rf64", "rka", "rso", "s3m", "sbc", "shn", "sln", "snd", "sox", "spx", "stm", "tak", "thd", "truehd", "tta", "ult", "umx", "vag", "voc", "vqf", "w64", "wavarc", "weba", "wv", "xa", "xm", "xvag", "xwma"];
/// Cameras: the unprocessed data of the sensor, with a finished picture beside it.
pub const RAW_EXT: &[&str] = &["3fr", "arw", "cr2", "cr3", "crw", "dcr", "dng", "erf", "fff", "gpr", "iiq", "k25", "kdc", "mef", "mos", "mrw", "nef", "nrw", "orf", "pef", "raf", "rw2", "rwl", "sr2", "srf", "srw", "x3f"];
pub fn is_audio(p: &Path) -> bool { AUDIO_EXT.contains(&ext_of(p).as_str()) }
/// A song or a film, by its name.
pub fn is_played(p: &Path) -> bool { VIDEO_EXT.contains(&ext_of(p).as_str()) || is_audio(p) }
pub fn is_known(p: &Path) -> bool { let e = ext_of(p); IMAGE_EXT.contains(&e.as_str()) || VIDEO_EXT.contains(&e.as_str()) || is_audio(p) }

pub fn detect(h: &[u8], ext: &str) -> Kind {
    let at = |o: usize, s: &[u8]| h.get(o..o + s.len()) == Some(s);
    if at(0, &[0xFF, 0xD8, 0xFF, 0xF7]) { return Kind::Other; }
    // Many pictures one after the other are a film.
    if at(0, &[0xFF, 0xD8, 0xFF]) { return if matches!(ext, "mjpeg" | "mjpg" | "mjp") { Kind::Video } else { Kind::Jpeg }; }
    // Many of them look like a TIFF or a film from the outside.
    if RAW_EXT.contains(&ext) { return Kind::Raw; }
    if at(0, b"\x89PNG\r\n\x1a\n") { return Kind::Png; }
    if at(0, b"RIFF") && at(8, b"WEBP") { return Kind::Webp; }
    if at(0, b"RIFF") && at(8, b"AVI ") { return Kind::Video; }
    if at(0, &[0, 0, 1, 0xBA]) || at(0, &[0, 0, 1, 0xB3]) || at(0, b"FLV\x01") { return Kind::Video; }
    if crate::foreign::known(h, ext).is_some() { return Kind::Other; }
    if at(0, b"GIF8") { return Kind::Gif; }
    if at(0, b"BM") && h.len() > 26 { return Kind::Bmp; }
    if at(0, b"II*\0") || at(0, b"MM\0*") || at(0, b"II+\0") || at(0, b"MM\0+") { return Kind::Tiff; }
    if at(0, &[0, 0, 1, 0]) || (at(0, &[0, 0, 2, 0]) && ext == "cur") { return Kind::Ico; }
    if at(0, &[0xFF, 0x0A]) || at(4, b"JXL ") { return Kind::Jxl; }
    if at(4, b"ftyp") {
        let brands = &h[8..h.len().min(64)];
        let has = |b: &[u8]| brands.chunks_exact(4).any(|c| c == b);
        if has(b"avif") || has(b"avis") { return Kind::Avif; }
        if has(b"heic") || has(b"heix") || has(b"heim") || has(b"hevc") || has(b"mif1") || has(b"msf1") { return Kind::Heic; }
        return if has(b"M4A ") || has(b"M4B ") || AUDIO_EXT.contains(&ext) { Kind::Audio } else { Kind::Video };
    }
    if at(0, b"ID3") || at(0, b"fLaC") || at(0, b"RIFF") && at(8, b"WAVE") || at(0, b"FORM") && at(8, b"AIF") { return Kind::Audio; }
    if at(0, b"OggS") { return if matches!(ext, "ogv" | "ogm" | "ogx") { Kind::Video } else { Kind::Audio }; }
    if at(0, &[0x1A, 0x45, 0xDF, 0xA3]) && ext == "mka" { return Kind::Audio; }
    if at(0, &[0x1A, 0x45, 0xDF, 0xA3]) || at(4, b"moov") || at(4, b"mdat") || at(4, b"wide") || at(4, b"free") { return Kind::Video; }
    if h.windows(4).take(4096).any(|w| w == b"<svg") || (ext == "svgz" && at(0, &[0x1F, 0x8B])) { return Kind::Svg; }
    // Lists of other files (M3U, EDL, CUE) could lead anywhere. A film or a song is never plain text.
    if h.len() > 16 && h.iter().take(512).all(|b| *b >= 32 && *b < 127 || matches!(b, 9 | 10 | 13)) { return Kind::Other; }
    if VIDEO_EXT.contains(&ext) { return Kind::Video; }
    if AUDIO_EXT.contains(&ext) { return Kind::Audio; }
    Kind::Other
}

/// Composed frames of a moving picture, one after the other, forever.
pub trait Frames: Send {
    /// RGBA of the full canvas and how long to show it in seconds.
    fn next(&mut self) -> Option<(Vec<u8>, f64)>;
    fn rewind(&mut self);
}

pub struct Opened {
    pub doc: Arc<Doc>,
    pub kind: Kind,
    /// 1 to 8, as in EXIF
    pub orientation: u8,
    pub icc: Option<Arc<Vec<u8>>>,
    pub fields: Vec<(&'static str, String)>,
    pub file_len: u64,
    /// Size to report to people, when it differs from the pixels we drew (SVG).
    pub shown_size: (usize, usize),
    pub bits: u8,
    /// Name of the kind when we have none of our own for it.
    pub label: Option<&'static str>,
    pub anim: std::sync::Mutex<Option<Box<dyn Frames>>>,
    pub animated: bool,
    /// Name of the overview in the cache, for huge images.
    pub cache_key: Option<String>,
}

impl Opened {
    pub fn new(doc: Doc, kind: Kind, file_len: u64) -> Opened {
        let s = (doc.w, doc.h);
        Opened { doc: Arc::new(doc), kind, orientation: 1, icc: None, fields: vec![], file_len, shown_size: s, bits: 8, label: None, anim: Default::default(), animated: false, cache_key: None }
    }
    pub fn kind_name(&self) -> &'static str { self.label.unwrap_or(self.kind.name()) }
    pub fn prepare(&self, threads: usize, notify: &(dyn Fn() + Sync)) -> Result<(), String> { self.doc.pic.prepare(&self.doc, threads, notify) }
    /// Displayed size, orientation applied.
    pub fn display_size(&self) -> (usize, usize) { if self.orientation >= 5 { (self.doc.h, self.doc.w) } else { (self.doc.w, self.doc.h) } }
}

/// Small files are read once into memory; everything after that is free of disk access.
/// A TIFF can be read anywhere at once, so on a slow drive something of it is seen long before it is there.
const IN_MEMORY: u64 = 96 << 20;

pub fn kind_of(p: &Path) -> Result<Kind, OpenError> {
    let f = FileSource::open(p)?;
    Ok(detect(&f.read_vec(0, 8192)?, &ext_of(p)))
}

/// Roughly how much memory the opened file will need. Looks only at the beginning.
pub fn weight(p: &Path) -> Result<u64, OpenError> {
    let f = FileSource::open(p)?;
    let h = f.read_vec(0, 65536)?;
    let be = |o: usize| h.get(o..o + 4).map_or(0, |b| u32::from_be_bytes(b.try_into().unwrap()) as u64);
    let le = |o: usize| h.get(o..o + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as u64);
    Ok(match detect(&h, &ext_of(p)) {
        Kind::Png => be(16).saturating_mul(be(20)).saturating_mul(4),
        Kind::Gif => le(6) * le(8) * 12,
        Kind::Webp => unsafe { let mut w = std::mem::zeroed(); if libwebp_sys::WebPGetFeatures(h.as_ptr(), h.len(), &mut w) == libwebp_sys::VP8StatusCode::VP8_STATUS_OK { w.width as u64 * w.height as u64 * 4 } else { f.len() * 20 } },
        Kind::Jpeg => { let mut m = jpeg::Meta::default(); let b = jpeg::parse(&f, &mut m).is_ok(); if b { f.len().min(IN_MEMORY) } else { m.w as u64 * m.h as u64 * 4 } }
        Kind::Video | Kind::Audio => 0,
        Kind::Tiff => f.len().min(400 << 20),
        Kind::Raw => f.len() + (120 << 20),
        // A few bytes can stand for a picture of gigabytes.
        Kind::Other => crate::foreign::area(&h, &ext_of(p)).map_or(u64::MAX, |a| a.saturating_mul(4)).max(f.len()),
        _ => f.len() * 20,
    })
}

pub fn open(p: &Path) -> Result<Opened, OpenError> {
    let f = match FileSource::open(p) { Ok(f) => f, Err(_) if p.is_dir() => return Err(OpenError::Unsupported("Folder".into(), None)), Err(e) => return Err(e.into()) };
    let len = f.len();
    if len == 0 { return Err(OpenError::Damaged("The file is empty.".into())); }
    let head = f.read_vec(0, 8192)?;
    let kind = detect(&head, &ext_of(p));
    let src: Box<dyn Source> = if len <= if kind == Kind::Tiff { 16 << 20 } else { IN_MEMORY } && kind != Kind::Video { Box::new(MemSource(Arc::new(f.read_vec(0, len as usize)?))) } else { Box::new(f) };
    let key = |o: &mut Opened| if o.doc.huge { o.cache_key = FileSource::open(p).ok().and_then(|s| crate::cache::key(p, &s)); };
    let mut o = open_source(src, kind, &ext_of(p))?;
    o.icc = o.icc.take().filter(|i| crate::color::usable(i));
    key(&mut o);
    Ok(o)
}

pub fn open_source(src: Box<dyn Source>, kind: Kind, ext: &str) -> Result<Opened, OpenError> {
    let len = src.len();
    let whole = |src: &dyn Source| -> Result<Vec<u8>, OpenError> {
        if len > 2 << 30 { return Err(OpenError::Unsupported(format!("{} over 2 GB", kind.name()), None)); }
        Ok(src.read_vec(0, len as usize)?)
    };
    match kind {
        Kind::Jpeg => {
            let mut meta = jpeg::Meta::default();
            let parsed = jpeg::parse(&*src, &mut meta);
            let icc = meta.icc.take().map(Arc::new);
            let fields = meta.exif.as_ref().map(|e| exif::parse(e).fields).unwrap_or_default();
            let mut o = match parsed {
                Ok(hd) => {
                    Opened::new(Doc::new(Box::new(crate::jpegpic::JpegPicture { hd, src, idx: Default::default() })), kind, len)
                }
                Err(jpeg::JpegError::Unsupported(_)) => {
                    let data = whole(&*src)?;
                    if meta.ncomp != 4 && meta.w * meta.h > HUGE / 2 {
                        // Large progressive files: rearrange the same data so that it can be read in pieces. Nothing is lost.
                        let need = meta.w as u64 * meta.h as u64 * 2 * if meta.ncomp == 1 { 1 } else { 3 };
                        if need > 2_400_000_000 { return Err(OpenError::Unsupported("progressive JPEG of this size".into(), None)); }
                        let (b, bad) = turbo::to_baseline(&data).map_err(OpenError::Damaged)?;
                        drop(data);
                        let s: Box<dyn Source> = Box::new(MemSource(Arc::new(b)));
                        let hd = jpeg::parse(&*s, &mut jpeg::Meta::default()).map_err(|e| OpenError::Damaged(e.to_string()))?;
                        let o = Opened::new(Doc::new(Box::new(crate::jpegpic::JpegPicture { hd, src: s, idx: Default::default() })), kind, len);
                        if bad { o.doc.damaged.store(true, std::sync::atomic::Ordering::Relaxed); }
                        o
                    } else if meta.ncomp == 4 { wic::decode(&data, kind)? } else {
                        match turbo::decode(&data, HUGE as u64) {
                            Ok(d) => { let o = mem(d.w, d.h, d.rgba, false, kind, len); if d.damaged { o.doc.damaged.store(true, std::sync::atomic::Ordering::Relaxed); } o }
                            Err(_) => wic::decode(&data, kind)?,
                        }
                    }
                }
                Err(jpeg::JpegError::Io(e)) => return Err(OpenError::Io(e)),
                Err(e) => return Err(OpenError::Damaged(e.to_string())),
            };
            o.orientation = meta.orientation.clamp(1, 8);
            o.icc = if meta.ncomp == 4 { None } else { icc };
            o.fields = fields;
            o.file_len = len;
            Ok(o)
        }
        Kind::Png => {
            if let Some((p, m)) = crate::pngbig::open(&*src, HUGE)? {
                let mut o = Opened::new(Doc::new(Box::new(p.with_source(src))), kind, len);
                (o.icc, o.orientation, o.bits) = (m.icc.map(Arc::new), m.orientation, m.bits);
                return Ok(o);
            }
            png(&whole(&*src)?)
        }
        Kind::Tiff => match crate::tiff::open(src) {
            Ok((t, i)) => {
                let mut o = Opened::new(Doc::new(Box::new(t)), kind, len);
                (o.icc, o.orientation, o.bits) = (i.icc.map(Arc::new), i.orientation, i.bits);
                Ok(o)
            }
            Err((src, why)) => match wic::decode(&whole(&*src)?, kind) { Ok(o) => Ok(o), Err(e) => Err(why.map_or(e, OpenError::Damaged)) },
        },
        // Windows does not read every PNG that stands in an icon.
        Kind::Ico => {
            let d = whole(&*src)?;
            let n = d.get(4).copied().unwrap_or(0) as usize;
            let best = (0..n).filter_map(|i| { let e = d.get(6 + i * 16..22 + i * 16)?; let u = |a: usize| u32::from_le_bytes(e[a..a + 4].try_into().unwrap()) as usize; Some((if e[0] == 0 { 256 } else { e[0] as usize }, u(8), u(12))) }).max_by_key(|e| (e.0, e.1));
            let own = best.and_then(|(_, n, at)| d.get(at..at.checked_add(n)?)).filter(|p| p.starts_with(b"\x89PNG")).and_then(|p| png(p).ok());
            let mut o = match own { Some(o) => o, None => { let mut v = d.clone(); if v.get(2) == Some(&2) { v[2] = 1; } wic::decode(&v, kind)? } };
            (o.kind, o.file_len) = (kind, len);
            Ok(o)
        }
        Kind::Webp => webp(Arc::new(whole(&*src)?)),
        Kind::Gif => gif(Arc::new(whole(&*src)?)),
        Kind::Svg => svg(&whole(&*src)?),
        Kind::Video | Kind::Audio => Err(OpenError::Media(kind == Kind::Audio)),
        Kind::Raw => crate::foreign::camera(Arc::new(whole(&*src)?)),
        // Windows needs an extension for these, we do not.
        Kind::Jxl => { let d = whole(&*src)?; crate::foreign::open(&d, "jxl").unwrap_or_else(|| wic::decode(&d, kind)) }
        Kind::Other => {
            if len < 1 << 30 && crate::foreign::known(&src.read_vec(0, 64)?, ext).is_some() { let d = whole(&*src)?; if let Some(Ok(o)) = crate::foreign::open(&d, ext) { return Ok(o); } }
            // Camera raw and the like: Windows may know more formats than we do.
            if len < 400 << 20 { if let Ok(o) = wic::decode(&whole(&*src)?, kind) { return Ok(o); } }
            Err(OpenError::Unsupported(if ext.is_empty() { "this file".into() } else { ext.to_uppercase() }, None))
        }
        _ => {
            let mut o = wic::decode(&whole(&*src)?, kind)?;
            o.file_len = len;
            Ok(o)
        }
    }
}

pub(crate) fn mem(w: usize, h: usize, px: Vec<u8>, alpha: bool, kind: Kind, len: u64) -> Opened {
    let alpha = alpha && px.chunks_exact(4).any(|p| p[3] != 255);
    Opened::new(Doc::new(Box::new(MemPicture { w, h, px, alpha })), kind, len)
}
fn check(w: usize, h: usize) -> Result<(), OpenError> {
    if w == 0 || h == 0 { return Err(OpenError::Damaged("The image has no size.".into())); }
    if w.checked_mul(h).is_none_or(|n| n > HUGE * 2) { return Err(OpenError::Unsupported("image of this size in this format".into(), None)); }
    Ok(())
}

/// Sizes that real pictures can have. Everything beyond is a damaged or hostile header.
pub(crate) fn sane(w: usize, h: usize) -> bool { w <= 1_000_000 && h <= 1_000_000 && w * h <= 100_000_000_000 }

/// RGBA, width and height of a small PNG.
pub fn png_pixels(d: &[u8]) -> Option<(Vec<u8>, usize, usize)> {
    let o = png(d).ok()?;
    let (w, h) = (o.doc.w, o.doc.h);
    let mut v = vec![0u8; w * h * 4];
    o.doc.pic.read(0, 0, w, h, &mut v, w * 4, &mut Default::default()).ok()?;
    Some((v, w, h))
}

fn png(data: &[u8]) -> Result<Opened, OpenError> {
    let e = |e: png::DecodingError| OpenError::Damaged(e.to_string());
    let mut lim = png::Limits::default();
    lim.bytes = 1 << 30;
    let mut d = png::Decoder::new_with_limits(std::io::Cursor::new(data), lim);
    d.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut r = d.read_info().map_err(e)?;
    let (w, h) = (r.info().width as usize, r.info().height as usize);
    check(w, h)?;
    let icc = r.info().icc_profile.as_ref().map(|i| Arc::new(i.to_vec()));
    let orient = r.info().exif_metadata.as_ref().map_or(1, |x| exif::parse(x).orientation);
    let had_alpha = r.info().color_type.samples() % 2 == 0 || r.info().trns.is_some();
    let bits = if r.info().bit_depth == png::BitDepth::Sixteen { 16 } else { 8 };
    let (ct, bd) = r.output_color_type();
    let n = ct.samples();
    let mut px = vec![0u8; w * h * 4];
    let mut y = 0;
    let mut damaged = false;
    let wide = bd == png::BitDepth::Sixteen;
    let mut line = vec![0u8; w * n];
    if r.info().interlaced {
        let mut buf = vec![0u8; r.output_buffer_size().ok_or_else(|| OpenError::Damaged("size".into()))?];
        if r.next_frame(&mut buf).is_err() { damaged = true; }
        let stride = buf.len() / h;
        for (y, row) in buf.chunks_exact(stride).enumerate() { narrow(row, wide, &mut line); expand(&line, n, &mut px[y * w * 4..][..w * 4]); }
    } else {
        while y < h {
            match r.next_row() {
                Ok(Some(row)) => { narrow(row.data(), wide, &mut line); expand(&line, n, &mut px[y * w * 4..][..w * 4]); y += 1; }
                Ok(None) => break,
                Err(_) => { damaged = true; break; }
            }
        }
        if y < h { damaged = true; if y == 0 { return Err(OpenError::Damaged("No picture data could be read.".into())); } }
    }
    let mut o = mem(w, h, px, had_alpha || damaged, Kind::Png, data.len() as u64);
    o.doc.damaged.store(damaged, std::sync::atomic::Ordering::Relaxed);
    o.icc = icc;
    o.orientation = orient;
    o.bits = bits;
    Ok(o)
}
/// 16 bit to 8 bit with correct rounding.
fn narrow(row: &[u8], wide: bool, out: &mut [u8]) {
    if !wide { let n = out.len().min(row.len()); out[..n].copy_from_slice(&row[..n]); return; }
    for (o, b) in out.iter_mut().zip(row.chunks_exact(2)) { let v = u16::from_be_bytes([b[0], b[1]]) as u32; *o = ((v * 255 + 32895) >> 16) as u8; }
}
fn expand(row: &[u8], n: usize, out: &mut [u8]) {
    for (o, p) in out.chunks_exact_mut(4).zip(row.chunks_exact(n)) {
        match n { 1 => o.copy_from_slice(&[p[0], p[0], p[0], 255]), 2 => o.copy_from_slice(&[p[0], p[0], p[0], p[1]]), 3 => o.copy_from_slice(&[p[0], p[1], p[2], 255]), _ => o.copy_from_slice(&p[..4]) }
    }
}

// ---- WebP

struct WebpFrames { data: Arc<Vec<u8>>, dec: *mut libwebp_sys::WebPAnimDecoder, w: usize, h: usize, last: i32 }
unsafe impl Send for WebpFrames {}
impl Drop for WebpFrames { fn drop(&mut self) { unsafe { libwebp_sys::WebPAnimDecoderDelete(self.dec) } } }
impl WebpFrames {
    fn new(data: Arc<Vec<u8>>) -> Option<(Self, u32)> {
        use libwebp_sys::*;
        unsafe {
            let mut opt: WebPAnimDecoderOptions = std::mem::zeroed();
            if WebPAnimDecoderOptionsInit(&mut opt) == 0 { return None; }
            opt.color_mode = WEBP_CSP_MODE::MODE_RGBA;
            let d = WebPData { bytes: data.as_ptr(), size: data.len() };
            let dec = WebPAnimDecoderNew(&d, &opt);
            if dec.is_null() { return None; }
            let mut me = WebpFrames { data, dec, w: 0, h: 0, last: 0 };
            let mut i: WebPAnimInfo = std::mem::zeroed();
            if WebPAnimDecoderGetInfo(dec, &mut i) == 0 { return None; }
            (me.w, me.h) = (i.canvas_width as usize, i.canvas_height as usize);
            Some((me, i.frame_count))
        }
    }
}
impl Frames for WebpFrames {
    fn next(&mut self) -> Option<(Vec<u8>, f64)> {
        unsafe {
            if libwebp_sys::WebPAnimDecoderHasMoreFrames(self.dec) == 0 { return None; }
            let (mut p, mut t) = (std::ptr::null_mut(), 0);
            if libwebp_sys::WebPAnimDecoderGetNext(self.dec, &mut p, &mut t) == 0 { return None; }
            let _ = &self.data;
            let v = std::slice::from_raw_parts(p, self.w * self.h * 4).to_vec();
            let d = (t - self.last).max(0) as f64 / 1000.0;
            self.last = t;
            Some((v, if d < 0.011 { 0.1 } else { d }))
        }
    }
    fn rewind(&mut self) { unsafe { libwebp_sys::WebPAnimDecoderReset(self.dec) }; self.last = 0; }
}

pub(crate) fn chunk<'a>(d: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    let mut p = 12;
    while p + 8 <= d.len() {
        let n = u32::from_le_bytes(d[p + 4..p + 8].try_into().ok()?) as usize;
        if &d[p..p + 4] == name { return d.get(p + 8..(p + 8).checked_add(n)?); }
        p = p.checked_add(8 + n + (n & 1))?;
    }
    None
}

fn webp(data: Arc<Vec<u8>>) -> Result<Opened, OpenError> {
    use libwebp_sys::*;
    unsafe {
        let mut f: WebPBitstreamFeatures = std::mem::zeroed();
        if WebPGetFeatures(data.as_ptr(), data.len(), &mut f) != VP8StatusCode::VP8_STATUS_OK { return Err(OpenError::Damaged("WebP header".into())); }
        let (w, h) = (f.width as usize, f.height as usize);
        check(w, h)?;
        let mut o = if f.has_animation != 0 {
            let (mut a, _) = WebpFrames::new(data.clone()).ok_or_else(|| OpenError::Damaged("WebP animation".into()))?;
            let (px, _) = a.next().ok_or_else(|| OpenError::Damaged("WebP animation".into()))?;
            a.rewind();
            let mut o = mem(w, h, px, f.has_alpha != 0, Kind::Webp, data.len() as u64);
            o.animated = true;
            *o.anim.lock().unwrap() = Some(Box::new(a));
            o
        } else {
            let mut c: WebPDecoderConfig = std::mem::zeroed();
            if !WebPInitDecoderConfig(&mut c) { return Err(OpenError::Damaged("WebP version".into())); }
            let mut px = vec![0u8; w * h * 4];
            c.options.use_threads = 1;
            c.output.colorspace = WEBP_CSP_MODE::MODE_RGBA;
            c.output.is_external_memory = 1;
            c.output.u.RGBA = WebPRGBABuffer { rgba: px.as_mut_ptr(), stride: (w * 4) as i32, size: px.len() };
            let r = WebPDecode(data.as_ptr(), data.len(), &mut c);
            WebPFreeDecBuffer(&mut c.output);
            let damaged = r != VP8StatusCode::VP8_STATUS_OK;
            if damaged && px.iter().all(|&b| b == 0) { return Err(OpenError::Damaged("WebP data".into())); }
            let o = mem(w, h, px, f.has_alpha != 0 || damaged, Kind::Webp, data.len() as u64);
            o.doc.damaged.store(damaged, std::sync::atomic::Ordering::Relaxed);
            o
        };
        o.icc = chunk(&data, b"ICCP").map(|c| Arc::new(c.to_vec()));
        if let Some(x) = chunk(&data, b"EXIF") {
            let e = exif::parse(x.strip_prefix(b"Exif\0\0").unwrap_or(x));
            o.orientation = e.orientation;
            o.fields = e.fields;
        }
        Ok(o)
    }
}

// ---- GIF

struct GifFrames { data: Arc<Vec<u8>>, dec: Option<gif::Decoder<std::io::Cursor<SharedBytes>>>, canvas: Vec<u8>, w: usize, h: usize, undo: Option<Undo> }
enum Undo { Clear(usize, usize, usize, usize), Back(Vec<u8>) }
#[derive(Clone)]
struct SharedBytes(Arc<Vec<u8>>);
impl AsRef<[u8]> for SharedBytes { fn as_ref(&self) -> &[u8] { &self.0 } }

impl GifFrames {
    fn new(data: Arc<Vec<u8>>) -> Result<Self, OpenError> {
        let mut g = GifFrames { data, dec: None, canvas: vec![], w: 0, h: 0, undo: None };
        g.start()?;
        Ok(g)
    }
    fn start(&mut self) -> Result<(), OpenError> {
        let mut o = gif::DecodeOptions::new();
        o.set_color_output(gif::ColorOutput::RGBA);
        o.set_memory_limit(gif::MemoryLimit::Bytes(std::num::NonZeroU64::new(1 << 29).unwrap()));
        let d = o.read_info(std::io::Cursor::new(SharedBytes(self.data.clone()))).map_err(|e| OpenError::Damaged(e.to_string()))?;
        (self.w, self.h) = (d.width() as usize, d.height() as usize);
        check(self.w, self.h)?;
        self.canvas = vec![0; self.w * self.h * 4];
        self.undo = None;
        self.dec = Some(d);
        Ok(())
    }
}
impl Frames for GifFrames {
    fn next(&mut self) -> Option<(Vec<u8>, f64)> {
        let (w, h) = (self.w, self.h);
        match self.undo.take() {
            Some(Undo::Back(v)) => self.canvas = v,
            Some(Undo::Clear(x, y, fw, fh)) => for r in y..(y + fh).min(h) { self.canvas[(r * w + x.min(w)) * 4..(r * w + (x + fw).min(w)) * 4].fill(0); },
            None => {}
        }
        let f = self.dec.as_mut()?.read_next_frame().ok()??;
        let (x, y, fw, fh) = (f.left as usize, f.top as usize, f.width as usize, f.height as usize);
        self.undo = match f.dispose { gif::DisposalMethod::Background => Some(Undo::Clear(x, y, fw, fh)), gif::DisposalMethod::Previous => Some(Undo::Back(self.canvas.clone())), _ => None };
        for r in 0..fh {
            if y + r >= h { break; }
            for c in 0..fw {
                if x + c >= w { break; }
                let s = &f.buffer[(r * fw + c) * 4..][..4];
                if s[3] != 0 { self.canvas[((y + r) * w + x + c) * 4..][..4].copy_from_slice(s); }
            }
        }
        // Browsers treat very short times as "not set".
        let d = if f.delay <= 1 { 0.1 } else { f.delay as f64 / 100.0 };
        Some((self.canvas.clone(), d))
    }
    fn rewind(&mut self) { let _ = self.start(); }
}

fn gif(data: Arc<Vec<u8>>) -> Result<Opened, OpenError> {
    let len = data.len() as u64;
    let mut g = GifFrames::new(data)?;
    let (px, _) = g.next().ok_or_else(|| OpenError::Damaged("GIF has no picture".into()))?;
    let more = g.next().is_some();
    let mut o = mem(g.w, g.h, px, true, Kind::Gif, len);
    if more { o.animated = true; g.rewind(); *o.anim.lock().unwrap() = Some(Box::new(g)); }
    Ok(o)
}

// ---- SVG

fn svg(data: &[u8]) -> Result<Opened, OpenError> {
    use resvg::{tiny_skia, usvg};
    static FONTS: std::sync::OnceLock<Arc<usvg::fontdb::Database>> = std::sync::OnceLock::new();
    let mut opt = usvg::Options::default();
    // Links to other files or the network are never followed; pictures inside the file are fine.
    opt.image_href_resolver.resolve_string = Box::new(|_, _| None);
    if data.windows(5).any(|w| w == b"<text") {
        opt.fontdb = FONTS.get_or_init(|| { let mut f = usvg::fontdb::Database::new(); f.load_system_fonts(); Arc::new(f) }).clone();
    }
    let t = usvg::Tree::from_data(data, &opt).map_err(|e| OpenError::Damaged(e.to_string()))?;
    let (sw, sh) = (t.size().width(), t.size().height());
    // Drawn large once, so that zooming in stays clean.
    let k = (4096.0 / sw.max(sh)).min(64.0);
    let (w, h) = (((sw * k).round() as u32).max(1), ((sh * k).round() as u32).max(1));
    let mut pm = tiny_skia::Pixmap::new(w, h).ok_or_else(|| OpenError::Damaged("SVG size".into()))?;
    resvg::render(&t, tiny_skia::Transform::from_scale(w as f32 / sw, h as f32 / sh), &mut pm.as_mut());
    let px: Vec<u8> = pm.pixels().iter().flat_map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect();
    let mut o = mem(w as usize, h as usize, px, true, Kind::Svg, data.len() as u64);
    o.shown_size = (sw.round().max(1.0) as usize, sh.round().max(1.0) as usize);
    Ok(o)
}
