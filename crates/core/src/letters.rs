//! Outlines of words, so that text on a picture is sharp at every size.
use std::sync::{Arc, Mutex, OnceLock};
use windows::core::{implement, w, IUnknown, Ref, Result, BOOL};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows_numerics::Vector2;

/// The size of the letters in every layout. Outlines are given in parts of it.
pub const EM: f32 = 100.0;
pub type Outline = Vec<Vec<(f32, f32)>>;
pub struct Word { pub outline: Outline, /// in letter sizes
    pub w: f32, pub h: f32 }

fn factory() -> Option<&'static (IDWriteFactory, IDWriteTextFormat)> {
    static F: OnceLock<Option<(IDWriteFactory, IDWriteTextFormat)>> = OnceLock::new();
    F.get_or_init(|| unsafe {
        let f: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let t = f.CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, EM, w!("")).ok()?;
        Some((f, t))
    }).as_ref()
}
/// For the caret and the mouse.
pub fn layout(s: &str) -> Option<IDWriteTextLayout> {
    let (f, t) = factory()?;
    let v: Vec<u16> = s.encode_utf16().collect();
    let l = unsafe { f.CreateTextLayout(&v, t, 1e6, 1e6).ok()? };
    unsafe { l.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP).ok()?; }
    Some(l)
}
pub fn word(s: &str) -> Arc<Word> {
    static KEPT: Mutex<Vec<(String, Arc<Word>)>> = Mutex::new(vec![]);
    if let Some(k) = KEPT.lock().unwrap().iter().find(|k| k.0 == s) { return k.1.clone(); }
    let w = Arc::new(make(s).unwrap_or(Word { outline: vec![], w: 0.0, h: 1.0 }));
    let mut k = KEPT.lock().unwrap();
    if k.len() >= 64 { k.remove(0); }
    k.push((s.to_string(), w.clone()));
    w
}
fn make(s: &str) -> Option<Word> {
    let l = layout(s)?;
    let mut m = DWRITE_TEXT_METRICS::default();
    unsafe { l.GetMetrics(&mut m).ok()?; }
    let out: Arc<Mutex<Outline>> = Arc::default();
    let r: IDWriteTextRenderer = Runs(out.clone()).into();
    unsafe { l.Draw(None, &r, 0.0, 0.0).ok()?; }
    let o = std::mem::take(&mut *out.lock().unwrap());
    Some(Word { outline: o.into_iter().map(|c| c.into_iter().map(|p| (p.0 / EM, p.1 / EM)).collect()).collect(), w: m.widthIncludingTrailingWhitespace / EM, h: m.height / EM })
}

#[implement(IDWriteTextRenderer)]
struct Runs(Arc<Mutex<Outline>>);
impl IDWritePixelSnapping_Impl for Runs_Impl {
    fn IsPixelSnappingDisabled(&self, _: *const core::ffi::c_void) -> Result<BOOL> { Ok(true.into()) }
    fn GetCurrentTransform(&self, _: *const core::ffi::c_void, t: *mut DWRITE_MATRIX) -> Result<()> { unsafe { *t = DWRITE_MATRIX { m11: 1.0, m22: 1.0, ..Default::default() }; } Ok(()) }
    fn GetPixelsPerDip(&self, _: *const core::ffi::c_void) -> Result<f32> { Ok(1.0) }
}
impl IDWriteTextRenderer_Impl for Runs_Impl {
    fn DrawGlyphRun(&self, _: *const core::ffi::c_void, x: f32, y: f32, _: DWRITE_MEASURING_MODE, g: *const DWRITE_GLYPH_RUN, _: *const DWRITE_GLYPH_RUN_DESCRIPTION, _: Ref<IUnknown>) -> Result<()> {
        unsafe {
            let g = &*g;
            let Some(f) = g.fontFace.as_ref() else { return Ok(()) };
            let s: ID2D1SimplifiedGeometrySink = Lines { out: self.0.clone(), at: (x, y), now: Default::default() }.into();
            f.GetGlyphRunOutline(g.fontEmSize, g.glyphIndices, (!g.glyphAdvances.is_null()).then_some(g.glyphAdvances), (!g.glyphOffsets.is_null()).then_some(g.glyphOffsets), g.glyphCount, g.isSideways.as_bool(), g.bidiLevel % 2 == 1, &s)
        }
    }
    fn DrawUnderline(&self, _: *const core::ffi::c_void, _: f32, _: f32, _: *const DWRITE_UNDERLINE, _: Ref<IUnknown>) -> Result<()> { Ok(()) }
    fn DrawStrikethrough(&self, _: *const core::ffi::c_void, _: f32, _: f32, _: *const DWRITE_STRIKETHROUGH, _: Ref<IUnknown>) -> Result<()> { Ok(()) }
    fn DrawInlineObject(&self, _: *const core::ffi::c_void, _: f32, _: f32, _: Ref<IDWriteInlineObject>, _: BOOL, _: BOOL, _: Ref<IUnknown>) -> Result<()> { Ok(()) }
}
/// Collects the outline, curves as short lines.
#[implement(ID2D1SimplifiedGeometrySink)]
struct Lines { out: Arc<Mutex<Outline>>, at: (f32, f32), now: Mutex<Vec<(f32, f32)>> }
impl Lines { fn p(&self, v: &Vector2) -> (f32, f32) { (v.X + self.at.0, v.Y + self.at.1) } }
impl ID2D1SimplifiedGeometrySink_Impl for Lines_Impl {
    fn SetFillMode(&self, _: D2D1_FILL_MODE) {}
    fn SetSegmentFlags(&self, _: D2D1_PATH_SEGMENT) {}
    fn BeginFigure(&self, s: &Vector2, _: D2D1_FIGURE_BEGIN) { *self.now.lock().unwrap() = vec![self.p(s)]; }
    fn AddLines(&self, p: *const Vector2, n: u32) { if n > 0 { self.now.lock().unwrap().extend(unsafe { std::slice::from_raw_parts(p, n as usize) }.iter().map(|v| self.p(v))); } }
    fn AddBeziers(&self, b: *const D2D1_BEZIER_SEGMENT, n: u32) {
        if n == 0 { return; }
        let mut v = self.now.lock().unwrap();
        for b in unsafe { std::slice::from_raw_parts(b, n as usize) } {
            let (a, b, c, d) = (*v.last().unwrap_or(&self.at), self.p(&b.point1), self.p(&b.point2), self.p(&b.point3));
            for i in 1..=12 { let t = i as f32 / 12.0; let u = 1.0 - t; let (k0, k1, k2, k3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t); v.push((a.0 * k0 + b.0 * k1 + c.0 * k2 + d.0 * k3, a.1 * k0 + b.1 * k1 + c.1 * k2 + d.1 * k3)); }
        }
    }
    fn EndFigure(&self, _: D2D1_FIGURE_END) { let v = std::mem::take(&mut *self.now.lock().unwrap()); if v.len() > 2 { self.out.lock().unwrap().push(v); } }
    fn Close(&self) -> Result<()> { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn words_have_outlines() {
        let (a, b, c) = (word("I"), word("II"), word("I\nI"));
        assert!(a.outline.len() == 1 && b.outline.len() == 2 && c.outline.len() == 2, "{} {}", a.outline.len(), c.outline.len());
        assert!((b.w - 2.0 * a.w).abs() < 0.02 && (c.h - 2.0 * a.h).abs() < 0.02 && a.w > 0.1 && a.h > 1.0);
        assert!(a.outline[0].iter().all(|p| p.0 >= -0.1 && p.0 <= a.w + 0.1 && p.1 > 0.0 && p.1 < a.h));
        assert!(word("").outline.is_empty() && !word("\u{4F60}\u{1F600}").outline.is_empty());
    }
}
