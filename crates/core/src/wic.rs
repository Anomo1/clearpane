//! Windows Imaging Component: BMP, icons, simple TIFF, HEIC, AVIF, CMYK JPEG and whatever codecs Windows has.
use crate::decode::{mem, Kind, OpenError, Opened};
use crate::pyramid::HUGE;
use std::sync::Arc;
use windows::core::{w, Interface, GUID};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::SHCreateMemStream;

const NOT_FOUND: i32 = 0x88982F50u32 as i32;
const NOT_REGISTERED: i32 = 0x88982F8Bu32 as i32;

pub fn factory() -> windows::core::Result<IWICImagingFactory> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
    }
}

fn missing(kind: Kind) -> Option<&'static str> {
    match kind { Kind::Heic => Some("HEVC Video Extensions and HEIF Image Extensions"), Kind::Avif => Some("AV1 Video Extension"), Kind::Jxl => Some("JPEG XL Image Extension"), _ => None }
}

pub fn decode(data: &[u8], kind: Kind) -> Result<Opened, OpenError> {
    unsafe {
        let f = factory().map_err(|e| OpenError::Io(e.to_string()))?;
        let unsupported = || OpenError::Unsupported(kind.name().into(), missing(kind));
        let s = SHCreateMemStream(Some(data)).ok_or_else(|| OpenError::Io("out of memory".into()))?;
        let e = |e: windows::core::Error| match e.code().0 { NOT_FOUND | NOT_REGISTERED => unsupported(), _ if missing(kind).is_some() => unsupported(), _ => OpenError::Damaged(e.message()) };
        let d = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand).map_err(e)?;
        // Icons hold several sizes: take the biggest.
        let n = d.GetFrameCount().map_err(e)?.max(1);
        let mut best: Option<(u64, IWICBitmapFrameDecode)> = None;
        for i in 0..if kind == Kind::Ico { n.min(64) } else { 1 } {
            if let Ok(fr) = d.GetFrame(i) {
                let (mut w, mut h) = (0, 0);
                if fr.GetSize(&mut w, &mut h).is_ok() && best.as_ref().is_none_or(|b| w as u64 * h as u64 > b.0) { best = Some((w as u64 * h as u64, fr)); }
            }
        }
        let fr = match best { Some((_, fr)) => fr, None => d.GetFrame(0).map_err(e)? };
        let (mut w, mut h) = (0, 0);
        fr.GetSize(&mut w, &mut h).map_err(e)?;
        if w == 0 || h == 0 { return Err(OpenError::Damaged("The image has no size.".into())); }
        if w as u64 * h as u64 > 2 * HUGE as u64 { return Err(OpenError::Unsupported(format!("{} of this size", kind.name()), None)); }
        let pf: GUID = fr.GetPixelFormat().map_err(e)?;
        let alpha = f.CreateComponentInfo(&pf).and_then(|c| c.cast::<IWICPixelFormatInfo2>()).and_then(|i| i.SupportsTransparency()).is_ok_and(|b| b.as_bool());
        let c = f.CreateFormatConverter().map_err(e)?;
        c.Initialize(&fr, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).map_err(e)?;
        let (w, h) = (w as usize, h as usize);
        let mut px = vec![0u8; w * h * 4];
        // In bands, so that a damaged file still shows its readable part.
        let (mut y, mut damaged) = (0, false);
        while y < h {
            let n = 256.min(h - y);
            let r = WICRect { X: 0, Y: y as i32, Width: w as i32, Height: n as i32 };
            if let Err(x) = c.CopyPixels(&r, (w * 4) as u32, &mut px[y * w * 4..(y + n) * w * 4]) { if y == 0 { return Err(e(x)); } damaged = true; break; }
            y += n;
        }
        if matches!(kind, Kind::Heic | Kind::Avif) { fix_matrix(&mut px, w, data); }
        let mut o = mem(w, h, px, alpha || damaged, kind, data.len() as u64);
        o.doc.damaged.store(damaged, std::sync::atomic::Ordering::Relaxed);
        o.icc = icc(&f, &fr);
        // HEIC and AVIF pictures arrive already turned.
        if !matches!(kind, Kind::Heic | Kind::Avif) { o.orientation = orientation(&fr).unwrap_or(1); }
        Ok(o)
    }
}

unsafe fn icc(f: &IWICImagingFactory, fr: &IWICBitmapFrameDecode) -> Option<Arc<Vec<u8>>> {
    let mut n = 0;
    fr.GetColorContexts(&mut [], &mut n).ok()?;
    if n == 0 { return None; }
    let mut v: Vec<Option<IWICColorContext>> = (0..n.min(4)).map(|_| f.CreateColorContext().ok()).collect();
    fr.GetColorContexts(&mut v, &mut n).ok()?;
    v.into_iter().flatten().find_map(|c| {
        if c.GetType().ok()? != WICColorContextProfile { return None; }
        let mut n = 0;
        let _ = c.GetProfileBytes(&mut [], &mut n);
        let mut b = vec![0u8; n as usize];
        c.GetProfileBytes(&mut b, &mut n).ok()?;
        (b.len() > 128).then(|| Arc::new(b))
    })
}

unsafe fn orientation(fr: &IWICBitmapFrameDecode) -> Option<u8> {
    let q = fr.GetMetadataQueryReader().ok()?;
    for name in [w!("/ifd/{ushort=274}"), w!("/app1/ifd/{ushort=274}")] {
        let mut v = Default::default();
        if q.GetMetadataByName(name, &mut v).is_ok() { if let Ok(n) = u16::try_from(&v) { if (1..=8).contains(&n) { return Some(n as u8); } } }
    }
    None
}

/// Windows turns HEIC and AVIF into RGB with the BT.709 matrix even when the file says BT.601 (most phones do), which
/// shifts colours by up to 15 steps. Undo its matrix and apply the right one.
fn fix_matrix(px: &mut [u8], w: usize, data: &[u8]) {
    let head = &data[..data.len().min(1 << 20)];
    let nclx = head.windows(8).position(|b| b == b"colrnclx").and_then(|i| data.get(i + 8..i + 15));
    let matrix = nclx.map_or(6, |n| u16::from_be_bytes([n[4], n[5]]));
    if !matches!(matrix, 2 | 5 | 6) { return; }
    let (ar, ab, br, bb) = (0.2126f32, 0.0722f32, 0.299f32, 0.114f32);
    let bg = 1.0 - br - bb;
    crate::open::each_row(px, w * 4, &|_, row| for p in row.chunks_exact_mut(4) {
        let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
        let y = ar * r + (1.0 - ar - ab) * g + ab * b;
        let (u, v) = ((b - y) / (2.0 * (1.0 - ab)), (r - y) / (2.0 * (1.0 - ar)));
        p[0] = (y + 2.0 * (1.0 - br) * v + 0.5) as u8;
        p[1] = (y - 2.0 * (1.0 - bb) * bb / bg * u - 2.0 * (1.0 - br) * br / bg * v + 0.5) as u8;
        p[2] = (y + 2.0 * (1.0 - bb) * u + 0.5) as u8;
    });
}
