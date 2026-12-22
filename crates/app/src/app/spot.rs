//! Right click: where is this pixel, what colour has it, copy that.
use super::*;

pub struct Spot { pub x: usize, pub y: usize, /// how many pixels the click can be off, because one screen pixel covers several
    pub off: usize, pub color: Option<String> }

pub(super) fn num(v: usize) -> String { let s = v.to_string(); let mut o = String::new(); for (i, c) in s.chars().enumerate() { if i > 0 && (s.len() - i).is_multiple_of(3) { o.push(','); } o.push(c); } o }
fn parse_hex(s: &str) -> Option<[f32; 4]> { let v = u32::from_str_radix(s.strip_prefix('#')?, 16).ok()?; Some([((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0, 1.0]) }

impl App {
    pub(super) fn spot_at(&self, p: (f64, f64)) -> Option<Spot> {
        self.shown_doc()?;
        if self.cur != self.shown { return None; }
        let (x, y) = self.view.to_img(p);
        (x >= 0.0 && y >= 0.0 && x < self.view.iw && y < self.view.ih).then_some(Spot { x: x as usize, y: y as usize, off: if self.view.zoom >= 1.0 { 0 } else { (0.5 / self.view.zoom).ceil() as usize }, color: None })
    }
    /// Beside the picture there is only the general part.
    pub(super) fn spot_menu(&mut self, p: (f64, f64)) {
        if self.asking() || self.panels.settings || self.editing() { return; }
        if self.grid_on() { return self.grid_menu(p); }
        self.spot = self.spot_at(p);
        let mut items = vec![];
        self.media_spot = self.media_position(p);
        if self.media_spot.is_some() { items = vec![mi("Copy position", "Ctrl+Shift+C", Act::CopyPosition), None]; }
        else if let Some(s) = &self.spot {
            items = vec![mi("Copy position", "Ctrl+Shift+C", Act::CopyPosition), mi("Copy colour", "", Act::CopyColor), None];
            if self.has_sky() { items.splice(0..0, [mi("What is this?", "W", Act::WhatIs), None]); }
            // The colour comes from the original file, which may take a moment on slow drives.
            let (x, y) = (s.x, s.y);
            self.read_color(x, y, move |c| Msg::Color(x, y, c));
        } else { items.push(mi("Open", "Ctrl+O", Act::Open)); }
        if self.cur.is_some() {
            let mut c = mi(if self.on_video() { "Copy this frame" } else { "Copy image" }, "Ctrl+C", Act::CopyImage);
            if let Some(c) = &mut c { c.enabled = self.shown_doc().is_some() || self.on_video(); }
            if !self.on_audio() { items.push(c); }
            if self.shown_doc().is_some() { items.push(mi("Copy the text in it", "", Act::ReadText)); }
            items.push(mi("Show in folder", "", Act::ShowInFolder));
            items.push(None);
            items.extend(self.file_items());
        }
        self.open_menu((p.0 as f32, p.1 as f32), false, items);
    }
    fn read_color(&self, x: usize, y: usize, f: impl FnOnce(String) -> Msg + Send + 'static) {
        let Some(it) = self.shown_item() else { return };
        let Some(o) = it.opened.clone() else { return };
        let (ori, i, w) = (it.orientation, self.inbox.clone(), self.wake);
        std::thread::Builder::new().name("colour".into()).spawn(move || {
            let r = cp_core::crop::ready(&o, std::time::Duration::from_secs(60)).and_then(|_| cp_core::crop::read(&o, ori, [x, y, 1, 1]));
            if let Ok(p) = r { App::send(&i, w, f(if p[3] == 0 { "transparent".into() } else { format!("#{:02x}{:02x}{:02x}", p[0], p[1], p[2]) })); }
        }).ok();
    }
    pub(super) fn copy_text(&mut self, t: &str, said: &'static str) { let d = shellops::prepare(&shellops::Clip { text: Some(t), files: &[], image: None }); App::send(&self.inbox, self.wake, Msg::Clipboard(d, said)); }
    /// One line that a person or an AI understands without knowing this program.
    pub(super) fn copy_position(&mut self) {
        if let Some(t) = self.media_spot.take() { self.copy_text(&t, "Position copied"); return; }
        let (Some(s), Some(p)) = (&self.spot, &self.shown) else { self.say("Point at the picture first", None, 3.0); return };
        let off = if s.off > 1 { format!(", +/- {} px", s.off) } else { String::new() };
        let t = format!("\"{}\" at x={}, y={}{off} (image is {} x {} px, counted from the top left)", p.display(), s.x, s.y, self.view.iw, self.view.ih);
        self.copy_text(&t, "Position copied");
    }
    pub(super) fn copy_color(&mut self) {
        let Some(s) = &self.spot else { return };
        if let Some(c) = s.color.clone() { self.copy_text(&c, "Colour copied"); return; }
        let (x, y) = (s.x, s.y);
        self.read_color(x, y, |c| Msg::Clipboard(shellops::prepare(&shellops::Clip { text: Some(&c), files: &[], image: None }), "Colour copied"));
    }
    /// First line of the menu: where, how exact, which colour.
    pub(super) fn paint_spot_head(&self, p: &mut Painter, r: Rect) {
        let Some(s) = &self.spot else { return };
        let (t, q) = (p.t.text, p.t.quiet);
        let i = Rect::new(r.x + p.px(12.0), r.y, r.w - p.px(24.0), r.h);
        let left = format!("x {}  y {}", num(s.x), num(s.y));
        p.text(i, &left, Font::Text, t, Align::Left);
        let w = p.measure(&left, Font::Text);
        if s.off > 1 { p.text(Rect::new(i.x + w + p.px(8.0), i.y, i.w - w, i.h), &format!("\u{b1}{}", s.off), Font::Text, q, Align::Left); }
        let Some(c) = &s.color else { return };
        p.text(i, c, Font::Text, t, Align::Right);
        if let Some(v) = parse_hex(c) { let cw = p.measure(c, Font::Text); let b = Rect::new(i.right() - cw - p.px(22.0), i.y + (i.h - p.px(14.0)) / 2.0, p.px(14.0), p.px(14.0)); p.fill(b, p.px(3.0), v); p.stroke(b, p.px(3.0), p.px(1.0).max(1.0), p.t.line); }
    }
    pub(super) fn spot_head_width(&self, p: &mut Painter) -> f32 { let Some(s) = &self.spot else { return 0.0 }; p.measure(&format!("x {}  y {}  \u{b1}{} transparent", num(s.x), num(s.y), s.off), Font::Text) + p.px(48.0) }
}
