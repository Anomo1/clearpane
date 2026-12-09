//! Drawing on the photo and repairing it with the mouse. Everything is kept in pixels of the original.
use super::editor::{MARK, RETOUCH};
use super::*;
use crate::edit::{Did, TextEdit};
use cp_core::heal::{Cure, Fix, MOST};
use cp_core::letters;
use cp_core::marks::{Kind, Mark};
use cp_core::recipe::M3;
use windows::Win32::Graphics::DirectWrite::DWRITE_HIT_TEST_METRICS;

type P = (f64, f64);
pub const KINDS: [(Kind, &str); 10] = [(Kind::Pen, "Pen"), (Kind::Marker, "Highlighter"), (Kind::Arrow, "Arrow"), (Kind::Line, "Line"), (Kind::Box, "Rectangle"), (Kind::Oval, "Ellipse"), (Kind::Text, "Text"), (Kind::Number, "Numbered steps"), (Kind::Solid, "Solid block"), (Kind::Blur, "Blur")];
pub const INKS: [([u8; 3], &str); 7] = [([0xE5, 0x32, 0x2D], "Red"), ([0xFF, 0xD4, 0x00], "Yellow"), ([0x2F, 0xB3, 0x44], "Green"), ([0x2F, 0x7B, 0xF6], "Blue"), ([0xE8, 0x3E, 0x9B], "Pink"), ([0xFF, 0xFF, 0xFF], "White"), ([0x14, 0x14, 0x16], "Black")];
/// Letters are this much larger than lines are thick.
const LETTER: f64 = 5.0;

pub enum Hold { New { from: P, made: bool }, Move { from: P, was: Mark }, Corner(usize, Mark), End(usize, Mark), Scale(Mark), Brush }
/// Everything the two tools remember.
pub struct Hand {
    pub kind: Kind,
    /// lines and letters, highlighter, blocks
    inks: [[u8; 3]; 3],
    /// 1 to 40
    pub thick: f64,
    pub sel: Option<usize>,
    pub hold: Option<Hold>,
    /// The text being typed belongs to this mark, and whether the mark is new.
    pub typing: Option<(usize, bool)>,
    pub cure: Cure,
    /// radius of the brush on screen, 4 to 100
    pub brush: f64,
    /// Clone: the place that is copied, and the way there once painting has begun
    pub from: Option<P>,
    pub way: Option<P>,
    pub stroke: Vec<P>,
}
impl Default for Hand { fn default() -> Self { Hand { kind: Kind::Arrow, inks: [INKS[0].0, INKS[1].0, INKS[6].0], thick: 6.0, sel: None, hold: None, typing: None, cure: Cure::Spot, brush: 18.0, from: None, way: None, stroke: vec![] } } }
impl Hand {
    fn group(&self) -> usize { match self.kind { Kind::Marker => 1, Kind::Solid => 2, _ => 0 } }
    pub fn ink(&self) -> [u8; 3] { self.inks[self.group()] }
    pub fn rest(&mut self) { (self.sel, self.hold, self.typing, self.from, self.way) = (None, None, None, None, None); self.stroke.clear(); }
}
fn add(a: P, b: P) -> P { (a.0 + b.0, a.1 + b.1) }
fn sub(a: P, b: P) -> P { (a.0 - b.0, a.1 - b.1) }
fn len(a: P) -> f64 { a.0.hypot(a.1) }

impl App {
    /// From the window to the original, while the finished picture is shown.
    pub(super) fn to_original(&self) -> Option<M3> {
        let (w, h) = self.source_size()?;
        let e = self.editor.as_ref()?;
        let z = 1.0 / self.view.zoom;
        Some(e.recipe.to_source(w, h).after(&M3::scale(z, z)).after(&M3::shift(-self.view.off.0, -self.view.off.1)))
    }
    /// Thickness in pixels of the original: the same share of every picture, however far it is zoomed in.
    fn line_width(&self, thick: f64) -> f64 { let Some((w, h)) = self.source_size() else { return 1.0 }; let (a, b) = self.editor.as_ref().map_or((1, 1), |e| e.recipe.cropped(w, h)); (thick * a.max(b) as f64 / 1600.0).max(0.5) }
    pub(super) fn thick_of(&self, m: &Mark) -> f64 { let w = if m.kind.lettered() { len(sub(m.pts[1], m.pts[0])) / LETTER } else { m.width }; (w / self.line_width(1.0)).clamp(1.0, 40.0) }
    /// One drag is one step back, however long it takes.
    fn drag_change(&mut self, a: Act, f: impl FnOnce(&mut cp_core::recipe::Recipe)) {
        if let Some(d) = self.editor.as_mut().and_then(|e| e.doing.as_mut()) { if d.0 == a { d.1 = f64::MAX / 4.0; } }
        self.change(&a, |r, _, _| f(r));
    }
    fn near(&self) -> f64 { self.px(10.0) as f64 }
    fn top_mark(&self, p: P) -> Option<usize> { let m = self.to_original()?.inverse(); let n = self.px(6.0) as f64; self.editor.as_ref()?.recipe.marks.iter().enumerate().rev().find(|(_, k)| k.hit(&m, p, n)).map(|x| x.0) }
    /// The round handles of the selected mark on screen, with what they do.
    pub(super) fn handles(&self) -> Vec<(P, Hold)> {
        let (Some(e), Some(m)) = (&self.editor, self.to_original()) else { return vec![] };
        if e.hand.typing.is_some() { return vec![]; }
        let (Some(k), m) = (e.hand.sel.and_then(|i| e.recipe.marks.get(i)), m.inverse()) else { return vec![] };
        if k.kind.boxed() { return (0..4).map(|i| (m.at(k.pts[i]), Hold::Corner(i, k.clone()))).collect(); }
        if matches!(k.kind, Kind::Line | Kind::Arrow) { let l = k.pts.len() - 1; return vec![(m.at(k.pts[0]), Hold::End(0, k.clone())), (m.at(k.pts[l]), Hold::End(l, k.clone()))]; }
        if k.kind.lettered() { if let Some(c) = k.corners() { return vec![(m.at(c[2]), Hold::Scale(k.clone()))]; } }
        vec![]
    }
    pub(super) fn hand_down(&mut self, p: P, double: bool) {
        let Some(m) = self.to_original() else { return };
        if self.editor.as_ref().is_none_or(|e| e.src.is_none() || e.saving.is_some()) { return; }
        if self.editor.as_ref().is_some_and(|e| e.tool == RETOUCH) { return self.brush_down(m.at(p), m); }
        let near = self.near();
        let grip = self.handles().into_iter().find(|h| len(sub(h.0, p)) <= near).map(|h| h.1);
        let back = m.inverse();
        let Some(e) = &mut self.editor else { return };
        e.doing = None;
        let sel = e.hand.sel.and_then(|i| e.recipe.marks.get(i).map(|k| (i, k.clone())));
        e.hand.hold = Some(if let Some(g) = grip { g } else if let Some((i, k)) = sel.filter(|s| s.1.hit(&back, p, near)) {
            if k.kind == Kind::Text && (double || e.hand.kind == Kind::Text) && double { return self.start_text(i, false); }
            Hold::Move { from: p, was: k }
        } else { e.hand.sel = None; Hold::New { from: p, made: false } });
        self.dirty = true;
    }
    pub(super) fn hand_move(&mut self, p: P) -> bool {
        let shift = self.mods.map_or_else(|| held(VK_SHIFT), |m| m.1);
        let Some(m) = self.to_original() else { return false };
        let back = m.inverse();
        let width = self.editor.as_ref().map_or(1.0, |e| self.line_width(e.hand.thick));
        let Some(e) = &mut self.editor else { return false };
        let Some(h) = e.hand.hold.take() else { if e.tool == RETOUCH { self.dirty = true; } return false };
        let (sel, kind, ink) = (e.hand.sel.unwrap_or(usize::MAX), e.hand.kind, e.hand.ink());
        let a = Act::EdMark;
        let mut h = h;
        match &mut h {
            Hold::Brush => self.brush_move(m.at(p)),
            Hold::New { from, made } => {
                let from = *from;
                if !*made && len(sub(p, from)) > if matches!(kind, Kind::Pen | Kind::Marker) { 2.0 } else { 5.0 } && !kind.lettered() {
                    *made = true;
                    let n = e.recipe.marks.len();
                    e.hand.sel = Some(n);
                    self.drag_change(a.clone(), |r| r.marks.push(Mark { kind, color: ink, width, pts: vec![m.at(from)], text: String::new() }));
                }
                if *made {
                    let i = self.editor.as_ref().and_then(|e| e.hand.sel).unwrap_or(usize::MAX);
                    self.drag_change(a, |r| if let Some(k) = r.marks.get_mut(i) {
                        match kind {
                            Kind::Pen | Kind::Marker => { let q = back.at(*k.pts.last().unwrap()); if shift { k.pts.truncate(1); k.pts.push(m.at(straight(from, p))); } else if len(sub(p, q)) >= 1.5 { k.pts.push(m.at(p)); } }
                            Kind::Line | Kind::Arrow => k.pts = vec![m.at(from), m.at(if shift { straight(from, p) } else { p })],
                            _ => { let b = if shift { let d = (p.0 - from.0).abs().max((p.1 - from.1).abs()); (from.0 + d.copysign(p.0 - from.0), from.1 + d.copysign(p.1 - from.1)) } else { p }; let (x0, y0, x1, y1) = (from.0.min(b.0), from.1.min(b.1), from.0.max(b.0), from.1.max(b.1)); k.pts = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|q| m.at(q)).to_vec(); }
                        }
                    });
                }
            }
            Hold::Move { from, was } => { let d = sub(p, *from); if len(d) > 2.0 || self.editor.as_ref().is_some_and(|e| e.recipe.marks.get(sel) != Some(was)) { let pts: Vec<P> = was.pts.iter().map(|q| m.at(add(back.at(*q), d))).collect(); self.drag_change(a, |r| if let Some(k) = r.marks.get_mut(sel) { k.pts = pts; }); } }
            Hold::End(i, was) => { let i = *i; let other = back.at(was.pts[if i == 0 { was.pts.len() - 1 } else { 0 }]); let q = m.at(if shift { straight(other, p) } else { p }); self.drag_change(a, |r| if let Some(k) = r.marks.get_mut(sel) { if i < k.pts.len() { k.pts[i] = q; } }); }
            Hold::Corner(i, was) => {
                let i = *i;
                let c: Vec<P> = was.pts.iter().map(|q| back.at(*q)).collect();
                let o = c[(i + 2) % 4];
                let (u, v, d) = (sub(c[(i + 1) % 4], o), sub(c[(i + 3) % 4], o), sub(p, o));
                let t = u.0 * v.1 - u.1 * v.0;
                if t.abs() > 1e-6 {
                    let (mut x, mut y) = ((d.0 * v.1 - d.1 * v.0) / t, (u.0 * d.1 - u.1 * d.0) / t);
                    if shift { let k = x.abs().max(y.abs()); (x, y) = (k.copysign(x), k.copysign(y)); }
                    // It never disappears.
                    let least = |x: f64, l: f64| if (x * l).abs() < 4.0 { (4.0 / l.max(1e-6)).copysign(x) } else { x };
                    let (x, y) = (least(x, len(u)), least(y, len(v)));
                    let mut n = was.pts.clone();
                    n[(i + 1) % 4] = m.at((o.0 + u.0 * x, o.1 + u.1 * x));
                    n[(i + 3) % 4] = m.at((o.0 + v.0 * y, o.1 + v.1 * y));
                    n[i] = m.at((o.0 + u.0 * x + v.0 * y, o.1 + u.1 * x + v.1 * y));
                    self.drag_change(a, |r| if let Some(k) = r.marks.get_mut(sel) { k.pts = n; });
                }
            }
            Hold::Scale(was) => if let Some(c) = was.corners() {
                let o = back.at(was.pts[0]);
                let k = (len(sub(p, o)) / len(sub(back.at(c[2]), o)).max(1.0)).clamp(0.05, 50.0);
                let k = k.max(self.line_width(1.0) * LETTER / len(sub(was.pts[1], was.pts[0])).max(1e-6));
                let n = resized(was, k);
                self.drag_change(a, |r| if let Some(q) = r.marks.get_mut(sel) { q.pts = n; });
            },
        }
        if let Some(e) = &mut self.editor { e.hand.hold = Some(h); }
        self.dirty = true;
        true
    }
    pub(super) fn hand_up(&mut self) -> bool {
        let Some(h) = self.editor.as_mut().and_then(|e| e.hand.hold.take()) else { return false };
        self.dirty = true;
        match h {
            Hold::Brush => self.brush_up(),
            // A click: choose what lies there, otherwise put something there.
            Hold::New { from, made: false } => {
                let hit = self.top_mark(from);
                let Some(e) = &mut self.editor else { return true };
                let kind = e.hand.kind;
                let same = hit.is_some_and(|i| e.recipe.marks[i].kind == kind);
                if let Some(i) = hit.filter(|_| !kind.lettered() || same) { e.hand.sel = Some(i); if same && kind == Kind::Text { self.start_text(i, false); } return true; }
                if kind.lettered() { self.put_letters(from, kind); }
            }
            Hold::New { .. } => if let Some(e) = &mut self.editor {
                // After drawing by hand the next line can start anywhere, also on this one.
                if matches!(e.hand.kind, Kind::Pen | Kind::Marker) { e.hand.sel = None; }
            },
            _ => {}
        }
        if let Some(e) = &mut self.editor { e.doing = None; }
        true
    }
    fn put_letters(&mut self, p: P, kind: Kind) {
        let Some(m) = self.to_original() else { return };
        let o = m.at(p);
        let Some(e) = &self.editor else { return };
        let (ink, em) = (e.hand.ink(), self.line_width(e.hand.thick) * LETTER);
        // Upright on screen, whatever was done to the picture before.
        let axis = |d: P| { let v = sub(m.at(add(p, d)), o); let l = len(v).max(1e-9); (o.0 + v.0 / l * em, o.1 + v.1 / l * em) };
        let mut k = Mark { kind, color: ink, width: 0.0, pts: vec![o, axis((1.0, 0.0)), axis((0.0, 1.0))], text: String::new() };
        // The first line starts in the middle of the pointer.
        if kind == Kind::Text { let d = sub(k.letter(0.0, -0.66), o); for q in &mut k.pts { *q = add(*q, d); } }
        let n = e.recipe.marks.len();
        if let Some(e) = &mut self.editor { e.doing = None; }
        if kind == Kind::Text { self.start_text_with(n, Some(k)); return; }
        self.change(&Act::EdMark, |r, _, _| r.marks.push(k));
        if let Some(e) = &mut self.editor { (e.hand.sel, e.doing) = (Some(n), None); }
    }

    // ---------------------------------------------------------------- typing on the picture

    fn start_text(&mut self, i: usize, _new: bool) { self.start_text_with(i, None); }
    fn start_text_with(&mut self, i: usize, new: Option<Mark>) {
        let now = self.now();
        let Some(e) = &mut self.editor else { return };
        // The whole typing is one step back.
        e.past.push(e.recipe.clone());
        e.future.clear();
        let fresh = new.is_some();
        if let Some(k) = new { e.recipe.marks.push(k); }
        let Some(t) = e.recipe.marks.get(i).map(|k| k.text.clone()) else { e.past.pop(); return };
        let mut f = TextEdit::new(Act::EdText, &t, 2000, true);
        f.touched = now;
        f.layout = letters::layout(&t);
        (e.field, e.hand.sel, e.hand.hold, e.hand.typing, e.doing) = (Some(f), Some(i), None, Some((i, fresh)), None);
        self.ui.focus = Some(Act::EdText);
        self.ui.ring = false;
        self.dirty = true;
    }
    /// The text field counts along its own lines. On a turned picture they go another way than the window.
    pub(super) fn text_point(&self, p: P) -> P {
        let (Some(e), Some(m)) = (&self.editor, self.to_original()) else { return p };
        let (Some(k), Some(f)) = (e.hand.typing.and_then(|t| e.recipe.marks.get(t.0)), &e.field) else { return p };
        let (q, o) = (m.at(p), k.pts[0]);
        let (u, v, d) = (sub(k.pts[1], o), sub(k.pts[2], o), sub(q, o));
        let t = u.0 * v.1 - u.1 * v.0;
        if t.abs() < 1e-12 { return p; }
        let em = letters::EM as f64 * f.scale as f64;
        (f.origin.0 as f64 + (d.0 * v.1 - d.1 * v.0) / t * em, f.origin.1 as f64 + (u.0 * d.1 - u.1 * d.0) / t * em)
    }
    fn typed_text(&mut self) {
        let now = self.now();
        let Some(e) = &mut self.editor else { return };
        let (Some(f), Some((i, _))) = (&mut e.field, e.hand.typing) else { return };
        let t = f.text();
        f.layout = letters::layout(&t);
        f.touched = now;
        if let Some(k) = e.recipe.marks.get_mut(i) { k.text = t; }
        self.dirty = true;
    }
    pub(super) fn end_text(&mut self) {
        let Some(e) = &mut self.editor else { return };
        e.field = None;
        self.dirty = true;
        let Some((i, new)) = e.hand.typing.take() else { return };
        let empty = e.recipe.marks.get(i).is_none_or(|k| k.text.trim().is_empty());
        if empty { e.hand.sel = None; if new { if let Some(r) = e.past.pop() { e.recipe = r; } return; } if i < e.recipe.marks.len() { e.recipe.marks.remove(i); } }
        if e.past.last() == Some(&e.recipe) { e.past.pop(); }
    }
    pub(super) fn text_char(&mut self, c: u16) { if let Some(f) = self.editor.as_mut().and_then(|e| e.field.as_mut()) { f.char(c); } self.typed_text(); }
    pub(super) fn text_key(&mut self, v: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        let Some(f) = self.editor.as_mut().and_then(|e| e.field.as_mut()) else { return };
        if matches!(v, VK_ESCAPE | VK_TAB) || v == VK_RETURN && ctrl { self.ui.focus = None; return self.end_text(); }
        if v == VK_RETURN { f.paste("\n"); return self.typed_text(); }
        match f.key(v, ctrl, shift) {
            Did::Copy(s) | Did::Cut(s) => self.copy_text(&s, "Copied"),
            Did::Paste => { let t = shellops::clipboard_text(self.hwnd).unwrap_or_default(); if let Some(f) = self.editor.as_mut().and_then(|e| e.field.as_mut()) { f.paste(&t); } }
            _ => {}
        }
        self.typed_text();
    }
    /// Keys for the selected mark.
    pub(super) fn hand_key(&mut self, v: VIRTUAL_KEY, shift: bool) -> bool {
        let Some(e) = &mut self.editor else { return false };
        if e.tool != MARK || self.ui.ring { return false; }
        let Some(i) = e.hand.sel.filter(|i| *i < e.recipe.marks.len()) else { return false };
        match v {
            VK_DELETE | VK_BACK => self.erase_mark(),
            VK_ESCAPE => { e.hand.sel = None; self.dirty = true; }
            VK_RETURN if e.recipe.marks[i].kind == Kind::Text => self.start_text(i, false),
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
                let d = if shift { 10.0 } else { 1.0 };
                let d = match v { VK_LEFT => (-d, 0.0), VK_RIGHT => (d, 0.0), VK_UP => (0.0, -d), _ => (0.0, d) };
                let Some(m) = self.to_original() else { return true };
                let b = m.inverse();
                self.change(&Act::EdMark, |r, _, _| for q in &mut r.marks[i].pts { *q = m.at(add(b.at(*q), d)); });
            }
            _ => return false,
        }
        true
    }
    pub(super) fn erase_mark(&mut self) {
        let Some(e) = &mut self.editor else { return };
        if e.hand.typing.is_some() { self.end_text(); }
        let Some(e) = &mut self.editor else { return };
        let Some(i) = e.hand.sel.take().filter(|i| *i < e.recipe.marks.len()) else { return };
        e.doing = None;
        self.change(&Act::EdErase, |r, _, _| { r.marks.remove(i); });
        if let Some(e) = &mut self.editor { e.doing = None; }
    }
    pub(super) fn pick_kind(&mut self, i: u8) { if let Some(e) = &mut self.editor { (e.hand.kind, e.hand.sel) = (KINDS[i as usize % 10].0, None); } }
    pub(super) fn pick_ink(&mut self, i: u8) {
        let c = INKS[i as usize % 7].0;
        let Some(e) = &mut self.editor else { return };
        let sel = e.hand.sel;
        let g = match sel.and_then(|i| e.recipe.marks.get(i)).map(|k| k.kind).unwrap_or(e.hand.kind) { Kind::Marker => 1, Kind::Solid => 2, _ => 0 };
        e.hand.inks[g] = c;
        if let Some(i) = sel { self.restyle(Act::EdInk(0), i, |k| k.color = c); }
    }
    pub(super) fn set_thick(&mut self, v: f64) {
        let v = v.round().clamp(1.0, 40.0);
        let w = self.line_width(v);
        let Some(e) = &mut self.editor else { return };
        e.hand.thick = v;
        if let Some(i) = e.hand.sel { self.restyle(Act::EdThick, i, |k| if k.kind.lettered() { let l = len(sub(k.pts[1], k.pts[0])).max(1e-9); k.pts = resized(k, w * LETTER / l); } else { k.width = w; }); }
        self.dirty = true;
    }
    fn restyle(&mut self, a: Act, i: usize, f: impl FnOnce(&mut Mark)) {
        // While a text is typed, everything belongs to that one step.
        if self.editor.as_ref().is_some_and(|e| e.hand.typing.is_some()) { if let Some(k) = self.editor.as_mut().and_then(|e| e.recipe.marks.get_mut(i)) { f(k); } self.dirty = true; return; }
        self.change(&a, |r, _, _| if let Some(k) = r.marks.get_mut(i) { f(k) });
    }

    // ---------------------------------------------------------------- repairing

    fn brush_down(&mut self, o: P, m: M3) {
        let z = self.view.zoom;
        let r = self.editor.as_ref().map_or(1.0, |e| e.hand.brush) * self.scale as f64 / z;
        let _ = m;
        let Some((w, h)) = self.source_size() else { return };
        let Some(e) = &mut self.editor else { return };
        e.doing = None;
        let mut f = Fix { cure: e.hand.cure, pts: vec![o], r, from: (0.0, 0.0) };
        if f.area(w as usize, h as usize).is_none() { return; }
        if (r * 2.0).powi(2) > MOST as f64 * 0.5 { self.say("The brush covers too much of this large image. Zoom in first.", None, 5.0); return; }
        match e.hand.cure {
            Cure::Spot => { e.hand.stroke = vec![o]; e.hand.hold = Some(Hold::Brush); }
            Cure::Eye => { self.change(&Act::EdFix, |r, _, _| r.fixes.push(f)); if let Some(e) = &mut self.editor { e.doing = None; } }
            Cure::Clone => {
                let Some(from) = e.hand.from else { e.hand.from = Some(o); self.dirty = true; return };
                let way = *e.hand.way.get_or_insert(sub(from, o));
                f.from = way;
                e.hand.hold = Some(Hold::Brush);
                self.drag_change(Act::EdFix, |r| r.fixes.push(f));
            }
        }
        self.dirty = true;
    }
    fn brush_move(&mut self, o: P) {
        let Some((w, h)) = self.source_size() else { return };
        let z = self.view.zoom;
        let Some(e) = &mut self.editor else { return };
        let far = |a: &P| len(sub(*a, o)) * z >= 2.0;
        let fits = |f: &Fix| { let mut f = f.clone(); f.pts.push(o); f.area(w as usize, h as usize).is_some_and(|a| (a[2] - a[0]) * (a[3] - a[1]) < MOST / 2) };
        if e.hand.cure == Cure::Spot {
            let r = e.hand.brush * self.scale as f64 / z;
            if e.hand.stroke.last().is_some_and(far) && fits(&Fix { cure: Cure::Spot, pts: e.hand.stroke.clone(), r, from: (0.0, 0.0) }) { e.hand.stroke.push(o); }
        } else if e.recipe.fixes.last().is_some_and(|f| f.pts.last().is_some_and(far) && fits(f)) { self.drag_change(Act::EdFix, |r| if let Some(f) = r.fixes.last_mut() { f.pts.push(o); }); }
    }
    fn brush_up(&mut self) {
        let z = self.view.zoom;
        let s = self.scale as f64;
        let Some(e) = &mut self.editor else { return };
        let pts = std::mem::take(&mut e.hand.stroke);
        if !pts.is_empty() { let f = Fix { cure: Cure::Spot, pts, r: e.hand.brush * s / z, from: (0.0, 0.0) }; self.change(&Act::EdFix, |r, _, _| r.fixes.push(f)); }
        if let Some(e) = &mut self.editor { e.doing = None; }
    }
    /// What the brush is covering right now, as something the preview can draw.
    pub(super) fn stroke_mark(&self, color: [u8; 3]) -> Option<Mark> {
        let e = self.editor.as_ref().filter(|e| !e.hand.stroke.is_empty())?;
        Some(Mark { kind: Kind::Marker, color, width: e.hand.brush * self.scale as f64 / self.view.zoom / 2.0, pts: e.hand.stroke.clone(), text: String::new() })
    }
    pub(super) fn hand_cursor(&self) -> windows::core::PCWSTR {
        let (Some(e), near) = (&self.editor, self.near()) else { return IDC_ARROW };
        if e.tool == RETOUCH { return IDC_CROSS; }
        if matches!(e.hand.hold, Some(Hold::Move { .. })) { return IDC_SIZEALL; }
        if e.hand.hold.is_none() {
            if let Some((i, _)) = self.handles().iter().enumerate().find(|h| len(sub(h.1.0, self.mouse)) <= near).map(|h| (h.0, 0)) { return if e.hand.sel.and_then(|s| e.recipe.marks.get(s)).is_some_and(|k| k.kind.boxed()) && i % 2 == 1 { IDC_SIZENESW } else { IDC_SIZENWSE }; }
            if let (Some(k), Some(m)) = (e.hand.sel.and_then(|i| e.recipe.marks.get(i)), self.to_original()) { if k.hit(&m.inverse(), self.mouse, near) { return IDC_SIZEALL; } }
        }
        if e.hand.kind == Kind::Text { IDC_IBEAM } else { IDC_CROSS }
    }

    // ---------------------------------------------------------------- drawing what belongs to the hand, not to the picture

    pub(super) fn paint_hand(&mut self, p: &mut Painter) {
        let handles = self.handles();
        let Some(m) = self.to_original() else { return };
        let over = self.ui.at(self.mouse).is_none() && self.inside;
        let (mouse, scale, zoom) = (self.mouse, self.scale as f64, self.view.zoom);
        let back = m.inverse();
        let Some(e) = &mut self.editor else { return };
        if e.compare { return; }
        let at = |q: P| { let q = back.at(q); (q.0 as f32, q.1 as f32) };
        let dark = [0.0, 0.0, 0.0, 0.55];
        let light = [1.0, 1.0, 1.0, 0.95];
        if e.tool == RETOUCH {
            let r = (e.hand.brush * scale) as f32;
            let round = |p: &Painter, c: (f32, f32)| { p.ring(c, r + p.px(1.0), p.px(1.0).max(1.0), dark); p.ring(c, r, p.px(1.0).max(1.0), light); };
            if over { round(p, (mouse.0 as f32, mouse.1 as f32)); }
            if e.hand.cure == Cure::Clone {
                // Where the copied pixels come from at this moment.
                let o = m.at(mouse);
                let from = match (e.hand.way, over) { (Some(w), true) => Some(add(o, w)), (Some(_), false) => None, (None, _) => e.hand.from };
                if let Some(f) = from { let c = at(f); round(p, c); let d = p.px(5.0); for (w, col) in [(p.px(3.0), dark), (p.px(1.0).max(1.0), light)] { p.segment((c.0 - d, c.1), (c.0 + d, c.1), w, col); p.segment((c.0, c.1 - d), (c.0, c.1 + d), w, col); } }
            }
            return;
        }
        let Some(k) = e.hand.sel.and_then(|i| e.recipe.marks.get(i)) else { return };
        let Some(c) = k.corners() else { return };
        let c = c.map(at);
        if !matches!(k.kind, Kind::Line | Kind::Arrow) { for (w, col) in [(p.px(3.0), [0.0, 0.0, 0.0, 0.35]), (p.px(1.0).max(1.0), light)] { for i in 0..4 { p.segment(c[i], c[(i + 1) % 4], w, col); } } }
        for (h, _) in &handles { let h = (h.0 as f32, h.1 as f32); p.circle(h, p.px(7.0), dark); p.circle(h, p.px(6.0), light); p.circle(h, p.px(4.0), p.t.accent); }
        // the caret and the selection of the text being typed
        if e.hand.typing.is_none() { return; }
        let Some(f) = &mut e.field else { return };
        let em = letters::EM as f64;
        let l = |x: f32, y: f32| at(k.letter(x as f64 / em, y as f64 / em));
        let one = len(sub(k.pts[1], k.pts[0])) * zoom;
        (f.origin, f.scale) = (c[0], (one / em) as f32);
        let b = c.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)]);
        let (a, z) = f.sel();
        if let (true, Some(t)) = (a != z, &f.layout) {
            let mut v = vec![DWRITE_HIT_TEST_METRICS::default(); 64];
            let mut n = 0;
            unsafe { let _ = t.HitTestTextRange(a as u32, (z - a) as u32, 0.0, 0.0, Some(&mut v), &mut n); }
            let mut col = p.t.accent;
            col[3] = 0.35;
            for v in &v[..(n as usize).min(64)] { let y = v.top + v.height / 2.0; p.segment(l(v.left, y), l(v.left + v.width.max(4.0), y), v.height * f.scale, col); }
        }
        let blink = unsafe { GetCaretBlinkTime() };
        if blink == 0 || blink == u32::MAX || ((p.now - f.touched) * 1000.0 / blink as f64) as i64 % 2 == 0 { if let Some((x, y, h)) = f.caret() { let (a, b) = (l(x, y + h * 0.1), l(x, y + h * 0.9)); p.segment(a, b, p.px(3.0), dark); p.segment(a, b, p.px(1.5).max(1.0), light); } }
        p.again = true;
        p.ui.list.push(Widget { r: Rect::new(b[0], b[1], (b[2] - b[0]).max(p.px(24.0)), b[3] - b[1]), act: Act::EdText, role: Role::Edit, name: "Text on the picture".into(), key: "", enabled: true, tip: false, on: false, value: 0.0 });
    }
}
/// Larger or smaller around its place.
fn resized(k: &Mark, by: f64) -> Vec<P> { let o = k.pts[0]; k.pts.iter().map(|q| add(o, ((q.0 - o.0) * by, (q.1 - o.1) * by))).collect() }
/// Level, upright or exactly between.
fn straight(a: P, b: P) -> P { let d = sub(b, a); let s = std::f64::consts::FRAC_PI_4; let t = (d.1.atan2(d.0) / s).round() * s; let l = d.0 * t.cos() + d.1 * t.sin(); (a.0 + l * t.cos(), a.1 + l * t.sin()) }
fn held(v: VIRTUAL_KEY) -> bool { unsafe { GetKeyState(v.0 as i32) < 0 } }
