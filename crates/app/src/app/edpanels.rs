//! The panels of the editor for looks, marks, repairs and the size.
use super::editor::*;
use super::marker::{INKS, KINDS};
use super::*;
use cp_core::heal::Cure;
use cp_core::marks::Kind;
use cp_core::recipe::Size;
use cp_core::tone::LOOKS;

pub const PERCENT: [u32; 4] = [100, 75, 50, 25];
pub const UNDER: [f64; 5] = [0.0, 1.0, 5.0, 10.0, 25.0];

fn head(p: &mut Painter, x: f32, y: f32, w: f32, s: &str) { p.text(Rect::new(x, y, w, p.px(24.0)), s, Font::Strong, p.t.quiet, Align::Left) }
fn note(p: &mut Painter, x: f32, y: f32, w: f32, s: &str) -> f32 { let h = p.measure_in(s, Font::Small, w).1.max(p.px(16.0)); p.wrapped(Rect::new(x, y, w, h + p.px(4.0)), s, Font::Small, p.t.quiet, Align::Left); y + h + p.px(4.0) }
/// A name on the left, a number on the right, the slider below.
fn named(p: &mut Painter, x: f32, y: f32, w: f32, name: &str, value: &str, act: Act, k: f32) -> f32 {
    p.text(Rect::new(x, y, w - p.px(60.0), p.px(24.0)), name, Font::Text, p.t.text, Align::Left);
    p.text(Rect::new(x + w - p.px(60.0), y, p.px(60.0), p.px(24.0)), value, Font::Text, p.t.quiet, Align::Right);
    p.slider(Rect::new(x, y + p.px(22.0), w, p.px(24.0)), act, name, k);
    y + p.px(54.0)
}

impl App {
    pub(super) fn paint_looks(&mut self, p: &mut Painter, x: f32, w: f32, mut y: f32) -> f32 {
        let gap = p.px(8.0);
        let side = ((w - 2.0 * gap) / 3.0).floor();
        let Some(e) = &mut self.editor else { return y };
        // Small versions of this photo, made anew when something else about it changes.
        let mut r = e.recipe.clone();
        r.filter = Default::default();
        r.marks.clear();
        if let Some(v) = &e.preview {
            if let Some(n) = v.take_looks() { e.looks = Some((n.recipe, n.side, n.pics.into_iter().map(|b| (b, None)).collect())); }
            let stale = e.looks.as_ref().is_none_or(|l| l.0 != r || l.1 != side as usize);
            if stale && e.hand.hold.is_none() { v.want_looks(r, side as usize); }
        }
        let (now, strength) = e.recipe.filter;
        for i in 0..=LOOKS.len() {
            let c = Rect::new(x + (i % 3) as f32 * (side + gap), y + (i / 3) as f32 * (side + p.px(28.0)), side, side);
            let name = if i == 0 { "None" } else { LOOKS[i - 1].name };
            // "Clear" and "Film" mean something else elsewhere.
            let shown = tr(&format!("look {name}")).trim_start_matches("look ").to_string();
            let on = now as usize == i;
            let s = p.add(Widget { r: Rect::new(c.x, c.y, side, side + p.px(22.0)), act: Act::EdLook(i as u8), role: Role::Toggle, name: format!("Filter {shown}"), key: "", enabled: true, tip: false, on, value: 0.0 });
            p.fill(c, p.px(4.0), p.t.canvas);
            if let Some((b, t)) = e.looks.as_mut().and_then(|l| l.2.get_mut(i)) { let n = (b.len() / 4).isqrt(); if t.is_none() { *t = p.bitmap_raw(b, n, n).ok(); } if let Some(t) = t { p.photo_fast(c, t); } }
            let b = p.px(2.0);
            if on { p.stroke(c.inset(-b), p.px(4.0), b, p.t.accent); } else if s.hot { p.stroke(c.inset(-b / 2.0), p.px(4.0), p.px(1.0).max(1.0), p.t.quiet); }
            p.focus_ring(c.inset(-p.px(3.0)), 6.0, s);
            p.plain(Rect::new(c.x, c.bottom() + p.px(3.0), side, p.px(18.0)), &shown, Font::Small, if on { p.t.text } else { p.t.quiet }, Align::Center, false);
        }
        y += (LOOKS.len() / 3 + 1) as f32 * (side + p.px(28.0)) + p.px(4.0);
        if now > 0 { y = named(p, x, y, w, "Strength", &format!("{strength:.0}"), Act::EdStrength, strength / 100.0); }
        y
    }
    pub(super) fn paint_marks(&mut self, p: &mut Painter, x: f32, w: f32, mut y: f32) -> f32 {
        let Some(e) = &self.editor else { return y };
        let sel = e.hand.sel.and_then(|i| e.recipe.marks.get(i));
        let (kind, ink) = (e.hand.kind, sel.map_or(e.hand.ink(), |k| k.color));
        let shown = sel.map_or(kind, |k| k.kind);
        let thick = sel.map_or(e.hand.thick, |k| self.thick_of(k));
        let typing = e.typing();
        let (has, any) = (sel.is_some(), !e.recipe.marks.is_empty());
        let g = p.px(4.0);
        let (b, bh) = (((w - 4.0 * g) / 5.0).floor(), p.px(44.0));
        for (i, (k, name)) in KINDS.iter().enumerate() {
            let r = Rect::new(x + (i % 5) as f32 * (b + g), y + (i / 5) as f32 * (bh + g), b, bh);
            let on = kind == *k;
            let s = p.add(Widget { r, act: Act::EdKind(i as u8), role: Role::Toggle, name: (*name).into(), key: "", enabled: true, tip: true, on, value: 0.0 });
            if on { p.fill(r, p.px(4.0), p.t.accent); p.focus_ring(r.inset(-p.px(1.0)), 5.0, s); } else { p.stroke(r, p.px(4.0), p.px(1.0).max(1.0), p.t.line); p.state(r, 4.0, s); }
            let c = if on { p.t.on } else { p.t.text };
            sign(p, r, *k, c);
        }
        y += 2.0 * (bh + g) + p.px(16.0);
        if shown != Kind::Blur {
            head(p, x, y, w, "Colour");
            y += p.px(30.0);
            let d = p.px(28.0);
            let step = (w - d) / 6.0;
            for (i, (c, name)) in INKS.iter().enumerate() {
                let r = Rect::new((x + i as f32 * step).round(), y, d, d);
                let on = *c == ink;
                let s = p.add(Widget { r, act: Act::EdInk(i as u8), role: Role::Toggle, name: (*name).into(), key: "", enabled: true, tip: true, on, value: 0.0 });
                let m = r.center();
                let f = [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0];
                p.circle(m, p.px(if on { 9.0 } else if s.hot { 12.0 } else { 11.0 }), f);
                // A thin edge, so that black shows on dark and white on light.
                p.ring(m, p.px(if on { 9.0 } else if s.hot { 12.0 } else { 11.0 }), p.px(1.0).max(1.0), [0.5, 0.5, 0.5, 0.5]);
                if on { p.ring(m, p.px(13.0), p.px(2.0), p.t.accent); }
                p.focus_ring(r.inset(-p.px(2.0)), 16.0, s);
            }
            y += d + p.px(16.0);
        }
        if !matches!(shown, Kind::Solid | Kind::Blur) { y = named(p, x, y, w, if shown.lettered() { "Size" } else { "Thickness" }, &format!("{thick:.0}"), Act::EdThick, ((thick - 1.0) / 39.0) as f32); }
        let t = if typing { "Type your words. Click beside them or press Esc when you are done." } else if has { match shown { Kind::Text => "Double click to change the words. Delete removes it.", _ => "Drag to move it. Delete removes it." } } else { match kind {
            Kind::Text => "Click where the words should start.",
            Kind::Number => "Click to place the next number.",
            Kind::Solid => "Drag over what nobody should see. What lies below is not in the saved file.",
            Kind::Blur => "Drag over a face or a place. For passwords and addresses the solid block is safer.",
            Kind::Pen | Kind::Marker => "Draw with the mouse. Shift makes a straight line.",
            _ => "Drag to draw. Shift keeps it straight or even.",
        } };
        y = note(p, x, y, w, t) + p.px(12.0);
        let half = ((w - p.px(8.0)) / 2.0).floor();
        p.button(Rect::new(x, y, half, p.px(36.0)), "Delete", Act::EdErase, "Del", false, has);
        p.button(Rect::new(x + half + p.px(8.0), y, half, p.px(36.0)), "Remove all", Act::EdReset, "", false, any);
        y + p.px(36.0)
    }
    pub(super) fn paint_retouch(&mut self, p: &mut Painter, x: f32, w: f32, mut y: f32) -> f32 {
        let Some(e) = &self.editor else { return y };
        let (cure, brush, any, from) = (e.hand.cure, e.hand.brush, !e.recipe.fixes.is_empty(), e.hand.from.is_some());
        p.segments(Rect::new(x, y, w, p.px(36.0)), &[("Remove spot", Act::EdCure(0), cure == Cure::Spot), ("Copy", Act::EdCure(1), cure == Cure::Clone), ("Red eye", Act::EdCure(2), cure == Cure::Eye)], "Repair");
        y += p.px(52.0);
        y = named(p, x, y, w, "Brush", &format!("{brush:.0}"), Act::EdBrush, ((brush - 4.0) / 96.0) as f32);
        y = note(p, x, y, w, match (cure, from) {
            (Cure::Spot, _) => "Paint over a spot, a wire or a scratch. It is filled from what lies around it.",
            (Cure::Eye, _) => "Make the brush a little larger than the pupil and click on it.",
            (Cure::Clone, false) => "First click on the place to copy from.",
            (Cure::Clone, true) => "Now paint where it should appear.",
        }) + p.px(12.0);
        if cure == Cure::Clone { p.button(Rect::new(x, y, w, p.px(36.0)), "Copy from another place", Act::EdSource, "", false, from); y += p.px(44.0); }
        p.button(Rect::new(x, y, w, p.px(36.0)), "Remove all repairs", Act::EdReset, "", false, any);
        y + p.px(36.0)
    }
    pub(super) fn paint_size(&mut self, p: &mut Painter, x: f32, w: f32, mut y: f32) -> f32 {
        let Some((sw, sh)) = self.source_size() else { return y };
        let Some(e) = &self.editor else { return y };
        let (size, under, strip) = (e.recipe.size, e.recipe.under, e.strip);
        let full = e.recipe.cropped(sw, sh);
        let (fw, fh, g) = (((w - p.px(24.0)) / 2.0).floor(), p.px(36.0), p.px(4.0));
        head(p, x, y, w, "Size in pixels");
        y += p.px(28.0);
        self.number(p, Rect::new(x, y, fw, fh), F_SW, "New width");
        p.text(Rect::new(x + fw, y, p.px(24.0), fh), "x", Font::Text, p.t.quiet, Align::Center);
        self.number(p, Rect::new(x + fw + p.px(24.0), y, fw, fh), F_SH, "New height");
        y += fh + p.px(8.0);
        let b = ((w - 4.0 * g) / 5.0).floor();
        for (i, v) in PERCENT.iter().enumerate() { let on = match size { None => *v == 100, Some(Size::Percent(q)) => q == *v as f64, _ => false }; p.choice(Rect::new(x + i as f32 * (b + g), y, b, p.px(32.0)), &format!("{v}%"), Act::EdPercent(i as u8), &format!("{v} percent"), on); }
        self.number(p, Rect::new(x + 4.0 * (b + g), y, w - 4.0 * (b + g), p.px(32.0)), F_SP, "Percent");
        y += p.px(40.0);
        y = note(p, x, y, w, &format!("Now {} x {}. The shape always stays the same.", spot::num(full.0), spot::num(full.1))) + p.px(16.0);
        head(p, x, y, w, "Largest file");
        y += p.px(28.0);
        for (i, v) in UNDER.iter().enumerate() { let l = if *v == 0.0 { "Any".into() } else { format!("{v:.0} MB") }; p.choice(Rect::new(x + i as f32 * (b + g), y, b, p.px(32.0)), &l, Act::EdUnder(i as u8), &if *v == 0.0 { "Any file size".to_string() } else { format!("At most {v:.0} MB") }, under == *v); }
        y += p.px(40.0);
        p.text(Rect::new(x, y, w - p.px(96.0), fh), "Own limit in MB", Font::Text, p.t.text, Align::Left);
        self.number(p, Rect::new(x + w - p.px(88.0), y, p.px(88.0), fh), F_UNDER, "Own limit in MB");
        y += fh + p.px(8.0);
        y = note(p, x, y, w, "Saves as JPG. The quality goes down first, then the number of pixels.") + p.px(12.0);
        p.toggle(Rect::new(x, y, w, p.px(32.0)), Act::EdStrip, "Remove date, place and camera", strip);
        p.text(Rect::new(x, y, w - p.px(48.0), p.px(32.0)), "Remove date, place and camera", Font::Text, p.t.text, Align::Left);
        y += p.px(44.0);
        p.button(Rect::new(x, y, w, fh), "Reset", Act::EdReset, "", false, size.is_some() || under > 0.0);
        y + fh
    }
}
/// What each tool draws, drawn small.
fn sign(p: &mut Painter, r: Rect, k: Kind, c: ui::Color) {
    let (m, s) = (r.center(), p.px(8.0));
    let w = p.px(2.0).max(1.0);
    let b = Rect::new(m.0 - s - p.px(1.0), m.1 - s + p.px(2.0), 2.0 * s + p.px(2.0), 2.0 * s - p.px(4.0));
    match k {
        Kind::Pen => p.icon(r, 0xE76D, 18.0, c),
        Kind::Marker => p.icon(r, 0xE7E6, 18.0, c),
        Kind::Line => p.segment((m.0 - s, m.1 + s), (m.0 + s, m.1 - s), w, c),
        Kind::Arrow => { p.segment((m.0 - s, m.1 + s), (m.0 + s, m.1 - s), w, c); p.segment((m.0 + s + w / 2.0, m.1 - s), (m.0 - s * 0.1, m.1 - s), w, c); p.segment((m.0 + s, m.1 - s - w / 2.0), (m.0 + s, m.1 + s * 0.1), w, c); }
        Kind::Box => p.stroke(b, p.px(1.0), w, c),
        Kind::Oval => p.ring(m, s, w, c),
        Kind::Text => { p.segment((m.0 - s, m.1 - s), (m.0 + s, m.1 - s), w, c); p.segment((m.0, m.1 - s), (m.0, m.1 + s), w, c); p.segment((m.0 - p.px(3.0), m.1 + s), (m.0 + p.px(3.0), m.1 + s), w, c); p.segment((m.0 - s, m.1 - s - w / 2.0), (m.0 - s, m.1 - s * 0.5), w, c); p.segment((m.0 + s, m.1 - s - w / 2.0), (m.0 + s, m.1 - s * 0.5), w, c); }
        Kind::Number => { p.ring(m, p.px(9.0), w, c); p.text(Rect::new(m.0 - p.px(10.0), m.1 - p.px(10.0), p.px(20.0), p.px(20.0)), "1", Font::Strong, c, Align::Center); }
        Kind::Solid => p.fill(b, p.px(1.0), c),
        Kind::Blur => for i in 0..4 { for j in 0..3 { let mut q = c; q[3] *= [0.9, 0.35, 0.6, 0.2, 0.75, 0.45][(i * 2 + j * 3) % 6]; let d = p.px(4.0); p.fill(Rect::new(m.0 - 2.0 * (d + 1.0) + i as f32 * (d + 1.0), m.1 - 1.5 * (d + 1.0) + j as f32 * (d + 1.0), d, d), 0.0, q); } },
    }
}
