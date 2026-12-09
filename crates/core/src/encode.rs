//! Writing pictures.
use std::borrow::Cow;

pub fn opaque(px: &[u8]) -> bool { px.chunks_exact(4).all(|p| p[3] == 255) }

/// RGBA in, PNG out. Without transparency the alpha channel is left out.
pub fn png(px: &[u8], w: usize, h: usize, icc: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let solid = opaque(&px[..w * h * 4]);
    let mut out = vec![];
    let mut i = png::Info::with_size(w as u32, h as u32);
    i.color_type = if solid { png::ColorType::Rgb } else { png::ColorType::Rgba };
    i.bit_depth = png::BitDepth::Eight;
    i.icc_profile = icc.map(|i| Cow::Owned(i.to_vec()));
    let mut e = png::Encoder::with_info(&mut out, i).map_err(|e| e.to_string())?;
    e.set_compression(png::Compression::Fast);
    let mut wr = e.write_header().map_err(|e| e.to_string())?;
    if solid { let v: Vec<u8> = px[..w * h * 4].chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect(); wr.write_image_data(&v) } else { wr.write_image_data(&px[..w * h * 4]) }.map_err(|e| e.to_string())?;
    wr.finish().map_err(|e| e.to_string())?;
    Ok(out)
}
