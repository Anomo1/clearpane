//! Drawing and bookkeeping for our controls. Every control is drawn by these few functions, so they cannot disagree.
//! While drawing, each control is also written into a list. Mouse, keyboard and screen readers all work from that list.
use crate::act::Act;
use crate::lang::{self, tr};
use std::collections::HashMap;
use windows::core::{w, Result, HSTRING};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows_numerics::{Matrix3x2, Vector2};

pub type Color = [f32; 4];
const fn rgb(v: u32) -> Color { [((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0, 1.0] }

#[derive(Clone, Copy, PartialEq)]
pub struct Theme { pub canvas: Color, pub panel: Color, pub line: Color, pub text: Color, pub quiet: Color, pub accent: Color, pub on: Color, pub hover: Color, pub press: Color, pub shade: f32, pub dark: bool }
pub const DARK: Theme = Theme { canvas: rgb(0x101112), panel: rgb(0x1a1b1d), line: rgb(0x2c2e31), text: rgb(0xf2f3f4), quiet: rgb(0xa6a9ae), accent: rgb(0xb5d6f2), on: rgb(0x101112), hover: [1.0, 1.0, 1.0, 0.08], press: [1.0, 1.0, 1.0, 0.04], shade: 0.34, dark: true };
pub const LIGHT: Theme = Theme { canvas: rgb(0xf4f5f6), panel: rgb(0xffffff), line: rgb(0xdfe1e4), text: rgb(0x17181a), quiet: rgb(0x5c6066), accent: rgb(0x2b5f8a), on: rgb(0xffffff), hover: [0.0, 0.0, 0.0, 0.055], press: [0.0, 0.0, 0.0, 0.03], shade: 0.16, dark: false };
/// For people who chose a contrast theme: Windows' own colours, no shades in between.
pub fn contrast() -> Theme {
    use windows::Win32::Graphics::Gdi::*;
    let c = |i| { let v = unsafe { GetSysColor(i) }; [(v & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, ((v >> 16) & 255) as f32 / 255.0, 1.0] };
    let (back, text, hi) = (c(COLOR_WINDOW), c(COLOR_WINDOWTEXT), c(COLOR_HIGHLIGHT));
    Theme { canvas: back, panel: back, line: text, text, quiet: text, accent: hi, on: c(COLOR_HIGHLIGHTTEXT), hover: [hi[0], hi[1], hi[2], 0.45], press: [hi[0], hi[1], hi[2], 0.7], shade: 0.0, dark: back[0] + back[1] + back[2] < 1.5 }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Rect { Rect { x, y, w, h } }
    pub fn has(&self, p: (f64, f64)) -> bool { let (x, y) = (p.0 as f32, p.1 as f32); x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h }
    pub fn inset(&self, d: f32) -> Rect { Rect::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d) }
    pub fn center(&self) -> (f32, f32) { (self.x + self.w / 2.0, self.y + self.h / 2.0) }
    pub fn right(&self) -> f32 { self.x + self.w }
    pub fn bottom(&self) -> f32 { self.y + self.h }
    fn d(&self) -> D2D_RECT_F { D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h } }
}

/// Segoe Fluent Icons, the outlined set that comes with Windows 11.
pub mod icon {
    pub const ROTATE: u16 = 0xE7AD; pub const DELETE: u16 = 0xE74D; pub const INFO: u16 = 0xE946; pub const MINUS: u16 = 0xE738; pub const PLUS: u16 = 0xE710;
    pub const FULL: u16 = 0xE740; pub const UNFULL: u16 = 0xE73F; pub const MORE: u16 = 0xE712; pub const LEFT: u16 = 0xE76B; pub const RIGHT: u16 = 0xE76C;
    pub const MIN: u16 = 0xE921; pub const MAX: u16 = 0xE922; pub const RESTORE: u16 = 0xE923; pub const CLOSE: u16 = 0xE8BB; pub const WARN: u16 = 0xE7BA;
    pub const PLAY: u16 = 0xE768; pub const PAUSE: u16 = 0xE769; pub const VOLUME: u16 = 0xE767; pub const MUTE: u16 = 0xE74F; pub const SUBS: u16 = 0xE7F0; pub const CHECK: u16 = 0xE73E;
    pub const BACK: u16 = 0xE72B; pub const GRID: u16 = 0xE80A; pub const ALL: u16 = 0xE8B3; pub const SORT: u16 = 0xE8CB; pub const MOVE: u16 = 0xE8DE; pub const COPY: u16 = 0xE8C8; pub const NAME: u16 = 0xE8AC; pub const KIND: u16 = 0xE8AB;
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Font { Small, Text, Strong, Head, Title }
impl Font { fn spec(self) -> (f32, f32, DWRITE_FONT_WEIGHT) { match self { Font::Small => (12.0, 16.0, DWRITE_FONT_WEIGHT_NORMAL), Font::Text => (13.0, 20.0, DWRITE_FONT_WEIGHT_NORMAL), Font::Strong => (13.0, 20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), Font::Head => (15.0, 20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), Font::Title => (20.0, 28.0, DWRITE_FONT_WEIGHT_SEMI_BOLD) } } }
#[derive(Clone, Copy, PartialEq)]
pub enum Align { Left, Center, Right }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub enum Role { Button, Toggle, Menu, Slider, Edit, Text, Tab }

#[derive(Clone)]
pub struct Widget {
    pub r: Rect, pub act: Act, pub role: Role, pub name: String, pub key: &'static str, pub enabled: bool, pub tip: bool, pub on: bool,
    /// position of a slider, 0 to 1
    pub value: f32,
}

#[derive(Default)]
pub struct Ui {
    pub list: Vec<Widget>,
    pub hot: Option<Act>,
    pub down: Option<Act>,
    pub focus: Option<Act>,
    /// The ring is only shown to people who use the keyboard.
    pub ring: bool,
    pub hot_since: f64,
    /// Set while drawing something that lies above everything else: the list before it is out of reach.
    pub floor: usize,
}
impl Ui {
    pub fn at(&self, p: (f64, f64)) -> Option<&Widget> { self.list[self.floor.min(self.list.len())..].iter().rev().find(|w| w.r.has(p)) }
    pub fn find(&self, a: &Act) -> Option<&Widget> { self.list.iter().rev().find(|w| w.act == *a) }
    /// Moves the keyboard focus by one control.
    pub fn step(&mut self, back: bool) {
        let mut v: Vec<Act> = self.list[self.floor.min(self.list.len())..].iter().filter(|w| w.enabled && w.role != Role::Text && (w.role != Role::Tab || w.on)).map(|w| w.act.clone()).collect();
        // Two buttons that do the same count once, otherwise the focus would run in a circle.
        let mut i = 0;
        while i < v.len() { if v[..i].contains(&v[i]) { v.remove(i); } else { i += 1; } }
        if v.is_empty() { self.focus = None; return; }
        let i = self.focus.as_ref().and_then(|f| v.iter().position(|a| a == f));
        let n = v.len();
        self.focus = Some(v[match (i, back) { (None, false) => 0, (None, true) => n - 1, (Some(i), false) => (i + 1) % n, (Some(i), true) => (i + n - 1) % n }].clone());
        self.ring = true;
    }
}

pub struct Fonts { dw: IDWriteFactory, cache: HashMap<(Font, u32, &'static str), IDWriteTextFormat>, icons: HashMap<u32, IDWriteTextFormat>, text: HSTRING, icon: HSTRING }
impl Fonts {
    pub fn new() -> Result<Fonts> {
        unsafe {
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut c = None;
            dw.GetSystemFontCollection(&mut c, false)?;
            let has = |n: &HSTRING| { let (mut i, mut e) = (0, false.into()); c.as_ref().is_some_and(|c| c.FindFamilyName(n, &mut i, &mut e).is_ok()) && bool::from(e) };
            let pick = |a: &str, b: &str| { let a = HSTRING::from(a); if has(&a) { a } else { HSTRING::from(b) } };
            let (text, icon) = (pick("Segoe UI Variable Text", "Segoe UI"), pick("Segoe Fluent Icons", "Segoe MDL2 Assets"));
            Ok(Fonts { dw, cache: HashMap::new(), icons: HashMap::new(), text, icon })
        }
    }
    fn get(&mut self, f: Font, scale: f32) -> Result<IDWriteTextFormat> {
        let k = (f, (scale * 100.0) as u32, lang::locale());
        if let Some(t) = self.cache.get(&k) { return Ok(t.clone()); }
        let (size, line, weight) = f.spec();
        unsafe {
            let t = self.dw.CreateTextFormat(&self.text, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size * scale, &HSTRING::from(k.2))?;
            t.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, (line * scale).round(), ((line * 0.5 + size * 0.36) * scale).round())?;
            t.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            self.cache.insert(k, t.clone());
            Ok(t)
        }
    }
    fn icon_font(&mut self, px: f32) -> Result<IDWriteTextFormat> {
        let k = (px * 10.0) as u32;
        if let Some(t) = self.icons.get(&k) { return Ok(t.clone()); }
        unsafe {
            let t = self.dw.CreateTextFormat(&self.icon, None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, px, w!("en-us"))?;
            t.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            t.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            self.icons.insert(k, t.clone());
            Ok(t)
        }
    }
    pub fn layout(&mut self, s: &str, f: Font, scale: f32, w: f32, h: f32, wrap: bool) -> Result<IDWriteTextLayout> {
        let t = self.get(f, scale)?;
        unsafe {
            let u: Vec<u16> = s.encode_utf16().collect();
            let l = self.dw.CreateTextLayout(&u, &t, w.max(0.0), h.max(0.0))?;
            l.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
            if wrap { l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?; } else {
                let sign = self.dw.CreateEllipsisTrimmingSign(&t)?;
                l.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sign)?;
            }
            Ok(l)
        }
    }
}

pub struct Painter<'a> {
    pub d: ID2D1DeviceContext,
    pub brush: ID2D1SolidColorBrush,
    pub fonts: &'a mut Fonts,
    pub ui: &'a mut Ui,
    pub t: Theme,
    /// physical pixels per design pixel
    pub s: f32,
    pub alpha: f32,
    pub now: f64,
    pub animate: bool,
    pub again: bool,
}

fn trimmed(l: &IDWriteTextLayout) -> bool { let (mut m, mut n) = ([DWRITE_LINE_METRICS::default()], 0); unsafe { l.GetLineMetrics(Some(&mut m), &mut n).is_ok() && m[0].isTrimmed.as_bool() } }

impl Painter<'_> {
    pub fn px(&self, v: f32) -> f32 { (v * self.s).round() }
    fn set(&self, c: Color) -> &ID2D1SolidColorBrush { unsafe { self.brush.SetColor(&D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a: c[3] * self.alpha }) }; &self.brush }
    pub fn fill(&self, r: Rect, radius: f32, c: Color) {
        unsafe { if radius > 0.0 { self.d.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d(), radiusX: radius, radiusY: radius }, self.set(c)) } else { self.d.FillRectangle(&r.d(), self.set(c)) } }
    }
    pub fn stroke(&self, r: Rect, radius: f32, width: f32, c: Color) {
        let h = r.inset(width / 2.0);
        unsafe { if radius > 0.0 { self.d.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: h.d(), radiusX: radius - width / 2.0, radiusY: radius - width / 2.0 }, self.set(c), width, None) } else { self.d.DrawRectangle(&h.d(), self.set(c), width, None) } }
    }
    pub fn circle(&self, c: (f32, f32), r: f32, col: Color) { unsafe { self.d.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: c.0, Y: c.1 }, radiusX: r, radiusY: r }, self.set(col)) } }
    pub fn ring(&self, c: (f32, f32), r: f32, width: f32, col: Color) { unsafe { self.d.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: c.0, Y: c.1 }, radiusX: r, radiusY: r }, self.set(col), width, None) } }
    pub fn segment(&self, a: (f32, f32), b: (f32, f32), width: f32, col: Color) { unsafe { self.d.DrawLine(Vector2 { X: a.0, Y: a.1 }, Vector2 { X: b.0, Y: b.1 }, self.set(col), width, None) } }

    /// A floating surface: panel colour, one hairline, two soft layers of shadow.
    pub fn panel(&self, r: Rect, radius: f32) {
        let rad = self.px(radius);
        let n = 8;
        for i in (1..=n).rev() {
            let k = i as f32 / n as f32;
            let g = self.px(12.0) * k;
            let o = Rect::new(r.x - g, r.y - g + self.px(4.0), r.w + 2.0 * g, r.h + 2.0 * g);
            self.fill(o, rad + g, [0.0, 0.0, 0.0, self.t.shade / n as f32 * (1.15 - k)]);
        }
        self.fill(r, rad, self.t.panel);
        self.stroke(r, rad, self.px(1.0).max(1.0), self.t.line);
    }
    /// A bar that shows how far something is. Light runs along it while work goes on. None: nobody knows how far.
    pub fn progress(&mut self, r: Rect, k: Option<f32>) {
        let rad = (r.h / 2.0).min(self.px(3.0));
        let mut back = self.t.quiet;
        back[3] = 0.22;
        self.fill(r, rad, back);
        let t = if self.animate { self.again = true; (self.now * 0.75).fract() as f32 } else { 0.5 };
        let Some(k) = k else { let w = r.w * 0.28; let x = r.x - w + t * (r.w + w); self.clip(r); self.fill(Rect::new(x, r.y, w, r.h), rad, self.t.accent); self.unclip(); return };
        let f = Rect::new(r.x, r.y, (r.w * k.clamp(0.0, 1.0)).max(r.h), r.h);
        self.fill(f, rad, self.t.accent);
        if !self.animate { return; }
        self.clip(f);
        let w = self.px(90.0);
        let x = f.x - w + t * (f.w + 2.0 * w);
        for i in 0..9 { let d = (i as f32 - 4.0) / 4.5; self.fill(Rect::new(x + i as f32 * w / 9.0, f.y, w / 9.0 + 0.5, f.h), 0.0, [1.0, 1.0, 1.0, 0.55 * (1.0 - d * d)]); }
        self.unclip();
    }
    pub fn measure(&mut self, s: &str, f: Font) -> f32 { self.measure_in(s, f, 1e5).0 }
    /// Width and height of text wrapped at `w`.
    pub fn measure_in(&mut self, s: &str, f: Font, w: f32) -> (f32, f32) {
        let mut m = DWRITE_TEXT_METRICS::default();
        if let Ok(l) = self.fonts.layout(&tr(s), f, self.s, w, 1e5, w < 9e4) { unsafe { let _ = l.GetMetrics(&mut m); } }
        (m.widthIncludingTrailingWhitespace.ceil(), m.height.ceil())
    }
    pub fn text(&mut self, r: Rect, s: &str, f: Font, c: Color, a: Align) { self.text_in(r, &tr(s), f, c, a, false, true) }
    /// Names of files and what people wrote themselves: never translated.
    pub fn plain(&mut self, r: Rect, s: &str, f: Font, c: Color, a: Align, wrap: bool) { self.text_in(r, s, f, c, a, wrap, false) }
    pub fn wrapped(&mut self, r: Rect, s: &str, f: Font, c: Color, a: Align) { self.text_in(r, &tr(s), f, c, a, true, true) }
    fn text_in(&mut self, r: Rect, s: &str, f: Font, c: Color, a: Align, wrap: bool, ours: bool) {
        if s.is_empty() || r.w < 1.0 { return; }
        let Ok(l) = self.fonts.layout(s, f, self.s, r.w, r.h, wrap) else { return };
        // Some languages need more room than there is. Smaller letters come before letters that are missing.
        if ours && !wrap && trimmed(&l) {
            if matches!(f, Font::Text | Font::Strong) && lang::now() != "en" { return self.text_in(r, s, Font::Small, c, a, false, true); }
            lang::cut(s);
        }
        unsafe {
            let _ = l.SetTextAlignment(match a { Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING, Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER, Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING });
            self.d.DrawTextLayout(Vector2 { X: r.x.round(), Y: r.y.round() }, &l, self.set(c), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
    }
    pub fn icon(&mut self, r: Rect, code: u16, size: f32, c: Color) {
        let Ok(f) = self.fonts.icon_font(self.px(size)) else { return };
        unsafe { self.d.DrawText(&[code], &f, &r.d(), self.set(c), D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL) }
    }
    pub fn clip(&self, r: Rect) { unsafe { self.d.PushAxisAlignedClip(&r.d(), D2D1_ANTIALIAS_MODE_ALIASED) } }
    pub fn unclip(&self) { unsafe { self.d.PopAxisAlignedClip() } }

    // ---- controls

    pub fn add(&mut self, mut w: Widget) -> State {
        if let std::borrow::Cow::Owned(t) = tr(&w.name) { w.name = t; }
        let s = State { hot: w.enabled && self.ui.hot.as_ref() == Some(&w.act) && self.ui.down.as_ref().is_none_or(|d| *d == w.act), down: w.enabled && self.ui.down.as_ref() == Some(&w.act), focus: self.ui.ring && self.ui.focus.as_ref() == Some(&w.act) };
        self.ui.list.push(w);
        s
    }
    /// Background of a control in its current state.
    pub fn state(&self, r: Rect, radius: f32, s: State) {
        if s.down && s.hot { self.fill(r, self.px(radius), self.t.press) } else if s.hot { self.fill(r, self.px(radius), self.t.hover) }
        self.focus_ring(r, radius, s);
    }
    pub fn focus_ring(&self, r: Rect, radius: f32, s: State) {
        if s.focus { self.stroke(r.inset(self.px(-1.0)), self.px(radius + 1.0), self.px(2.0), self.t.accent); }
    }
    pub fn icon_button(&mut self, r: Rect, code: u16, act: Act, name: &str, key: &'static str, on: bool, enabled: bool) {
        let role = if on { Role::Toggle } else { Role::Button };
        let s = self.add(Widget { r, act, role, name: name.into(), key, enabled, tip: true, on, value: 0.0 });
        if on { self.fill(r, self.px(4.0), self.t.hover); }
        self.state(r, 4.0, s);
        let mut c = self.t.text;
        if !enabled { c[3] = 0.36; }
        // This glyph fills its whole box, the others do not.
        self.icon(r, code, if code == icon::CLOSE { 11.0 } else { 16.0 }, c);
    }
    pub fn button(&mut self, r: Rect, label: &str, act: Act, key: &'static str, primary: bool, enabled: bool) {
        let s = self.add(Widget { r, act, role: Role::Button, name: label.into(), key, enabled, tip: !key.is_empty(), on: false, value: 0.0 });
        let rad = self.px(4.0);
        let mut c = if primary { self.t.on } else { self.t.text };
        if primary {
            let mut a = self.t.accent;
            if s.hot { for k in 0..3 { a[k] += (self.t.panel[k] - a[k]) * if s.down { 0.22 } else { 0.1 }; } }
            if !enabled { a[3] = 0.4; }
            self.fill(r, rad, a);
            self.focus_ring(r.inset(-self.px(2.0)), 6.0, s);
        } else {
            self.stroke(r, rad, self.px(1.0).max(1.0), self.t.line);
            self.state(r, 4.0, s);
            if !enabled { c[3] = 0.36; }
        }
        self.text(r, label, if primary { Font::Strong } else { Font::Text }, c, Align::Center);
    }
    /// Words that only screen readers need to know about as a thing of its own. Also keeps clicks from what lies behind.
    pub fn label(&mut self, r: Rect, s: &str) { self.ui.list.push(Widget { r, act: Act::Nothing, role: Role::Text, name: tr(s).into_owned(), key: "", enabled: false, tip: false, on: false, value: 0.0 }); }
    /// One of a few choices.
    pub fn segments(&mut self, r: Rect, v: &[(&str, Act, bool)], name: &str) {
        let (rad, n) = (self.px(4.0), v.len() as f32);
        self.stroke(r, rad, self.px(1.0).max(1.0), self.t.line);
        for (i, (l, a, on)) in v.iter().enumerate() {
            let x = (r.w * i as f32 / n).round();
            let b = Rect::new(r.x + x, r.y, (r.w * (i + 1) as f32 / n).round() - x, r.h);
            let s = self.add(Widget { r: b, act: a.clone(), role: Role::Toggle, name: format!("{name}: {l}"), key: "", enabled: true, tip: false, on: *on, value: 0.0 });
            if *on { self.fill(b, rad, self.t.accent); self.focus_ring(b, 4.0, s); } else { self.state(b, 4.0, s); }
            self.text(b, l, if *on { Font::Strong } else { Font::Text }, if *on { self.t.on } else { self.t.text }, Align::Center);
        }
    }
    /// One of several, each with its own frame.
    pub fn choice(&mut self, r: Rect, label: &str, act: Act, name: &str, on: bool) {
        let s = self.add(Widget { r, act, role: Role::Toggle, name: name.into(), key: "", enabled: true, tip: false, on, value: 0.0 });
        let rad = self.px(4.0);
        if on { self.fill(r, rad, self.t.accent); self.focus_ring(r.inset(-self.px(1.0)), 5.0, s); } else { self.stroke(r, rad, self.px(1.0).max(1.0), self.t.line); self.state(r, 4.0, s); }
        self.text(r, label, if on { Font::Strong } else { Font::Text }, if on { self.t.on } else { self.t.text }, Align::Center);
    }
    /// Draws something the other way round.
    pub fn mirrored(&mut self, r: Rect, f: impl FnOnce(&mut Self)) {
        unsafe { self.d.SetTransform(&Matrix3x2 { M11: -1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 2.0 * r.x + r.w, M32: 0.0 }); }
        f(self);
        unsafe { self.d.SetTransform(&Matrix3x2::identity()); }
    }
    /// On or off. The whole width can be clicked, the switch stands on the right.
    pub fn toggle(&mut self, r: Rect, act: Act, name: &str, on: bool) {
        let s = self.add(Widget { r, act, role: Role::Toggle, name: name.into(), key: "", enabled: true, tip: false, on, value: 0.0 });
        let (w, h) = (self.px(40.0), self.px(20.0));
        let b = Rect::new(r.right() - w, (r.y + (r.h - h) / 2.0).round(), w, h);
        if on { self.fill(b, h / 2.0, self.t.accent); } else { if s.hot { self.fill(b, h / 2.0, self.t.hover); } self.stroke(b, h / 2.0, self.px(1.0).max(1.0), self.t.quiet); }
        self.circle((if on { b.right() - h / 2.0 } else { b.x + h / 2.0 }, b.y + h / 2.0), self.px(if s.hot { 7.0 } else { 6.0 }), if on { self.t.on } else { self.t.quiet });
        self.focus_ring(b.inset(-self.px(1.0)), 11.0, s);
    }
    /// A text field. `e` is its state while someone types in it, `text` what it holds otherwise.
    pub fn edit(&mut self, r: Rect, act: Act, name: &str, hint: &str, text: &str, e: Option<&mut crate::edit::TextEdit>) {
        let s = self.add(Widget { r, act, role: Role::Edit, name: name.into(), key: "", enabled: true, tip: false, on: false, value: 0.0 });
        let rad = self.px(4.0);
        self.fill(r, rad, self.t.canvas);
        let mut line = self.t.line;
        if e.is_some() { line = self.t.accent; } else if s.hot { line = self.t.quiet; }
        self.stroke(r, rad, if e.is_some() { self.px(1.5).max(1.0) } else { self.px(1.0).max(1.0) }, line);
        let (px, py) = (self.px(10.0), self.px(8.0));
        let i = Rect::new(r.x + px, r.y + py, r.w - 2.0 * px, r.h - 2.0 * py);
        let shown = e.as_ref().map_or_else(|| text.to_string(), |e| e.text());
        if shown.is_empty() { self.text(Rect::new(i.x, i.y, i.w, i.h.min(self.px(20.0))), hint, Font::Text, self.t.quiet, Align::Left); }
        let Ok(l) = self.fonts.layout(&shown, Font::Text, self.s, i.w, 1e5, true) else { return };
        self.clip(Rect::new(i.x - 1.0, i.y - 1.0, i.w + 2.0, i.h + 2.0));
        let mut top = 0.0;
        if let Some(e) = e {
            e.layout = Some(l.clone());
            let c = e.caret().unwrap_or_default();
            if c.1 < e.scroll { e.scroll = c.1; }
            if c.1 + c.2 > e.scroll + i.h { e.scroll = c.1 + c.2 - i.h; }
            top = e.scroll.max(0.0);
            e.origin = (i.x, i.y - top);
            let (a, b) = e.sel();
            if a != b {
                let mut m = vec![DWRITE_HIT_TEST_METRICS::default(); 64];
                let mut n = 0;
                unsafe { let _ = l.HitTestTextRange(a as u32, (b - a) as u32, i.x, i.y - top, Some(&mut m), &mut n); }
                let mut c = self.t.accent;
                c[3] = 0.35;
                for m in &m[..(n as usize).min(64)] { self.fill(Rect::new(m.left, m.top, m.width.max(self.px(3.0)), m.height), 0.0, c); }
            }
            let blink = unsafe { windows::Win32::UI::WindowsAndMessaging::GetCaretBlinkTime() };
            let on = blink == 0 || blink == u32::MAX || ((self.now - e.touched) * 1000.0 / blink as f64) as i64 % 2 == 0;
            if on { self.fill(Rect::new((i.x + c.0).min(i.right() - 1.0).round(), i.y - top + c.1 + self.px(2.0), self.px(1.0).max(1.0), c.2 - self.px(4.0)), 0.0, self.t.text); }
        }
        unsafe { self.d.DrawTextLayout(Vector2 { X: i.x, Y: i.y - top }, &l, self.set(self.t.text), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT); }
        self.unclip();
    }
    /// A line with a handle. The whole height of `r` can be grabbed.
    pub fn slider_track(&mut self, r: Rect, act: Act, name: &str, k: f32, ahead: f32) -> State {
        let k = k.clamp(0.0, 1.0);
        let s = self.add(Widget { r, act, role: Role::Slider, name: name.into(), key: "", enabled: true, tip: false, on: false, value: k });
        let th = self.px(if s.hot || s.down { 6.0 } else { 4.0 });
        let l = Rect::new(r.x, (r.y + (r.h - th) / 2.0).round(), r.w, th);
        let mut back = self.t.quiet;
        back[3] = 0.35;
        self.fill(l, th / 2.0, back);
        if ahead > k { self.fill(Rect::new(l.x, l.y, l.w * ahead.min(1.0), th), th / 2.0, back); }
        self.fill(Rect::new(l.x, l.y, (l.w * k).max(th), th), th / 2.0, self.t.accent);
        if s.hot || s.down || s.focus { self.circle((l.x + l.w * k, l.y + th / 2.0), self.px(7.0), self.t.accent); }
        if s.focus { self.ring((l.x + l.w * k, l.y + th / 2.0), self.px(10.0), self.px(2.0), self.t.accent); }
        s
    }
    pub fn slider(&mut self, r: Rect, act: Act, name: &str, k: f32) -> State {
        let s = self.slider_track(r, act, name, k, 0.0);
        if !(s.hot || s.down || s.focus) { let th = self.px(4.0); self.circle((r.x + r.w * k.clamp(0.0, 1.0), (r.y + (r.h - th) / 2.0).round() + th / 2.0), self.px(5.5), self.t.accent); }
        s
    }
    /// A slider whose middle is zero.
    pub fn slider_mid(&mut self, r: Rect, act: Act, name: &str, k: f32) -> State {
        let k = k.clamp(0.0, 1.0);
        let s = self.add(Widget { r, act, role: Role::Slider, name: name.into(), key: "", enabled: true, tip: false, on: false, value: k });
        let th = self.px(if s.hot || s.down { 6.0 } else { 4.0 });
        let l = Rect::new(r.x, (r.y + (r.h - th) / 2.0).round(), r.w, th);
        let mut back = self.t.quiet;
        back[3] = 0.35;
        self.fill(l, th / 2.0, back);
        let (m, x) = (l.x + l.w / 2.0, l.x + l.w * k);
        self.fill(Rect::new(m.min(x), l.y, (x - m).abs(), th), 0.0, self.t.accent);
        self.fill(Rect::new(m.round() - 1.0, l.y - self.px(3.0), self.px(2.0), th + self.px(6.0)), 0.0, back);
        let c = (x, l.y + th / 2.0);
        self.circle(c, self.px(if s.hot || s.down || s.focus { 7.0 } else { 5.5 }), self.t.accent);
        if s.focus { self.ring(c, self.px(10.0), self.px(2.0), self.t.accent); }
        s
    }
    /// Moving pictures: quick and good enough.
    pub fn photo_fast(&self, r: Rect, b: &ID2D1Bitmap1) { unsafe { self.d.DrawBitmap(b, Some(&r.d()), self.alpha, D2D1_INTERPOLATION_MODE_LINEAR, None, None) } }
    /// Blue, green, red, anything.
    pub fn bitmap_raw(&self, px: &[u8], w: usize, h: usize) -> Result<ID2D1Bitmap1> {
        let d = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        unsafe { self.d.CreateBitmap(D2D_SIZE_U { width: w as u32, height: h as u32 }, Some(px.as_ptr() as _), w as u32 * 4, &d) }
    }
    /// A picture in any size, smoothed.
    pub fn photo(&self, r: Rect, b: &ID2D1Bitmap1) { unsafe { self.d.DrawBitmap(b, Some(&r.d()), self.alpha, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None) } }
    /// Pixels exactly as they are.
    pub fn picture(&self, r: Rect, b: &ID2D1Bitmap1) { unsafe { self.d.DrawBitmap(b, Some(&r.d()), self.alpha, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None) } }
    pub fn bitmap(&self, px: &[u8], w: usize, h: usize) -> Result<ID2D1Bitmap1> {
        let bgra: Vec<u8> = px.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
        let d = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        unsafe { self.d.CreateBitmap(D2D_SIZE_U { width: w as u32, height: h as u32 }, Some(bgra.as_ptr() as _), w as u32 * 4, &d) }
    }
    pub fn line_h(&self, x: f32, y: f32, w: f32) { self.fill(Rect::new(x, y.round(), w, self.px(1.0).max(1.0)), 0.0, self.t.line) }
    pub fn line_v(&self, x: f32, y: f32, h: f32) { self.fill(Rect::new(x.round(), y, self.px(1.0).max(1.0), h), 0.0, self.t.line) }

    /// The small label that names an icon after the pointer rests on it for a moment.
    pub fn tooltip(&mut self, window: (f32, f32)) -> bool {
        let Some(h) = self.ui.hot.clone().or_else(|| if self.ui.ring { self.ui.focus.clone() } else { None }) else { return false };
        let Some(w) = self.ui.find(&h).filter(|w| w.tip && self.ui.down.is_none()).cloned() else { return false };
        let keyboard = self.ui.hot.is_none();
        if !keyboard && self.now - self.ui.hot_since < 0.45 { return false; }
        let (tw, kw) = (self.measure(&w.name, Font::Small), if w.key.is_empty() { 0.0 } else { self.measure(w.key, Font::Small) + self.px(8.0) });
        let (bw, bh) = (tw + kw + self.px(20.0), self.px(28.0));
        let c = w.r.center();
        let x = (c.0 - bw / 2.0).clamp(self.px(8.0), (window.0 - bw - self.px(8.0)).max(0.0)).round();
        let above = w.r.y - bh - self.px(10.0);
        let y = if above > self.px(8.0) { above } else { w.r.bottom() + self.px(10.0) };
        let r = Rect::new(x, y, bw, bh);
        self.panel(r, 4.0);
        let i = Rect::new(r.x + self.px(10.0), r.y, tw + 2.0, bh);
        self.text(i, &w.name, Font::Small, self.t.text, Align::Left);
        if !w.key.is_empty() { self.text(Rect::new(i.x + tw + self.px(8.0), r.y, kw, bh), w.key, Font::Small, self.t.quiet, Align::Left); }
        true
    }
}

#[derive(Clone, Copy, Default)]
pub struct State { pub hot: bool, pub down: bool, pub focus: bool }
