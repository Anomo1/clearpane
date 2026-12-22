//! The photo editor: the panel, the crop frame, undo, saving. The pixels are made in cp_core.
use super::film::Film;
use super::marker::Hand;
use super::preview::{canvas, Preview, Shot, Want};
use super::*;
use crate::edit::{Did, TextEdit};
use cp_core::decode::ext_of;
use cp_core::export::{self, Format, Job};
use cp_core::recipe::{self, Crop, Recipe, Size, ADJUST, NOISE, SHARPNESS};
use cp_core::render::Src;
use cp_core::turnfile;
use std::sync::atomic::{AtomicBool, AtomicU32};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

pub const PANEL: f32 = 300.0;
pub const CROP: u8 = 0;
pub const LIGHT: u8 = 1;
pub const LOOK: u8 = 2;
pub const MARK: u8 = 3;
pub const RETOUCH: u8 = 4;
pub const SIZE: u8 = 5;
pub const TUNE: u8 = 6;
pub const KEEP: u8 = 7;
const FILM: [(u8, u16, &str); 4] = [(TUNE, 0xE767, "Speed, sound"), (CROP, 0xE7A8, "Crop"), (LIGHT, 0xE706, "Light"), (KEEP, 0xE74E, "Save as")];
const SOUND: [(u8, u16, &str); 2] = [(TUNE, 0xE767, "Speed, sound"), (KEEP, 0xE74E, "Save as")];
const TOOLS: [(u8, u16, &str); 6] = [(CROP, 0xE7A8, "Crop"), (LIGHT, 0xE706, "Light"), (LOOK, 0xE790, "Filters"), (MARK, 0xE76D, "Markup"), (RETOUCH, 0xE771, "Retouch"), (SIZE, 0xE740, "Resize")];
/// Name and shape. 0 = free, -1 = like the original.
const RATIOS: [(&str, f64); 7] = [("Free", 0.0), ("Original", -1.0), ("1:1", 1.0), ("4:5", 0.8), ("16:9", 16.0 / 9.0), ("9:16", 9.0 / 16.0), ("3:2", 1.5)];
const CUSTOM: u8 = 7;
// number fields
pub const F_W: u8 = 0;
pub const F_H: u8 = 1;
pub const F_ANGLE: u8 = 2;
pub const F_RW: u8 = 3;
pub const F_RH: u8 = 4;
pub const F_SW: u8 = 5;
pub const F_SH: u8 = 6;
pub const F_SP: u8 = 7;
pub const F_UNDER: u8 = 8;
pub const F_ADJUST: u8 = 20;

#[derive(Clone, Copy, PartialEq)]
enum Part { Corner(bool, bool), Side(bool, bool), Move }
struct Grab { part: Part, from: (f64, f64), crop: Crop }

pub struct Editor {
    pub path: PathBuf,
    pub src: Option<Arc<Src>>,
    stop: Arc<AtomicBool>,
    pub recipe: Recipe,
    pub past: Vec<Recipe>,
    pub future: Vec<Recipe>,
    /// the change that is going on, so that one drag is one step back
    pub doing: Option<(Act, f64)>,
    pub tool: u8,
    pub hand: Hand,
    /// A film or a sound is edited, not a photo. Then the player shows everything.
    pub film: Option<Film>,
    /// for which recipe, how large, pixels and what is drawn from them
    pub looks: Option<(Recipe, usize, Vec<(Vec<u8>, Option<ID2D1Bitmap1>)>)>,
    pub preview: Option<Preview>,
    shot: Option<(Shot, Option<ID2D1Bitmap1>)>,
    asked: Option<Want>,
    still_since: f64,
    pub compare: bool,
    ratio: u8,
    own_ratio: (f64, f64),
    grab: Option<Grab>,
    pub field: Option<TextEdit>,
    scroll: f32,
    room: f32,
    more: bool,
    channel: u8,
    point: Option<usize>,
    /// The panel slides in: 0 to 1.
    slide: f32,
    pub asking: bool,
    pub saving: Option<(Arc<AtomicU32>, Arc<AtomicBool>)>,
    /// Leave out date, place and camera.
    pub strip: bool,
    shown_size: (f64, f64, bool),
    /// The last quick preview took too long.
    behind: bool,
    /// for tests: how long the last preview took
    pub ms: f64,
}
impl Editor {
    pub fn new(path: PathBuf) -> Editor { Editor { path, src: None, stop: Arc::default(), recipe: Recipe::default(), past: vec![], future: vec![], doing: None, tool: CROP, hand: Hand::default(), film: None, looks: None, preview: None, shot: None, asked: None, still_since: 0.0, compare: false, ratio: 0, own_ratio: (5.0, 4.0), grab: None, field: None, scroll: 0.0, room: 0.0, more: false, channel: 0, point: None, slide: 0.0, asking: false, saving: None, strip: false, shown_size: (0.0, 0.0, false), behind: false, ms: 0.0 } }
    pub fn typing(&self) -> bool { self.hand.typing.is_some() }
}
impl Drop for Editor { fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); } }
fn show(v: f64, digits: usize) -> String { let s = format!("{v:.digits$}"); let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }; if s == "-0" { "0".into() } else { s } }

impl App {
    pub(super) fn editing(&self) -> bool { self.editor.is_some() }
    pub(super) fn start_edit(&mut self) {
        if self.editing() { return; }
        let Some(c) = self.cur.clone() else { return };
        if self.items.get(&c).is_some_and(|i| i.err.is_some()) { return; }
        if self.items.get(&c).is_some_and(|i| i.media.is_some()) { return self.start_film(c); }
        let (Some(p), Some(o), Some(it)) = (self.shown.clone().filter(|p| *p == c), self.shown_item().and_then(|i| i.opened.clone()), self.shown_item()) else { self.edit_soon = Some(c); return };
        if o.doc.damaged.load(Ordering::Relaxed) { self.say("This file is damaged, so it cannot be edited.", None, 5.0); return; }
        let ori = it.orientation;
        let stop = Arc::new(AtomicBool::new(false));
        let mut e = Editor::new(p.clone());
        e.stop = stop.clone();
        self.editor = Some(Box::new(e));
        (self.menu, self.toast, self.anim, self.anim_drawn) = (None, None, None, false);
        self.panels.show_at = None;
        self.ui.focus = None;
        let (i, w) = (self.inbox.clone(), self.wake);
        std::thread::Builder::new().name("edit".into()).spawn(move || { let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Src::open(o, ori, &stop).map(|mut s| { if s.loses.is_none() && cp_core::exif::pages(&p) { s.loses = Some("the other pages"); } s }))).unwrap_or_else(|_| Err("The image could not be read.".into())); App::send(&i, w, Msg::Editing(p, r.map(Arc::new))); }).expect("thread");
        self.fit_editor(true);
        self.dirty = true;
    }
    pub(super) fn edit_ready(&mut self, p: PathBuf, r: std::result::Result<Arc<Src>, String>) {
        let mon = self.opener.monitor.read().unwrap().clone();
        let (i, w) = (self.inbox.clone(), self.wake);
        let Some(e) = self.editor.as_mut().filter(|e| e.path == p) else { return };
        match r {
            Ok(s) => { e.preview = Some(Preview::new(s.clone(), mon, move || App::send(&i, w, Msg::Redraw))); e.src = Some(s); }
            Err(x) => { let own = e.stop.load(Ordering::Relaxed); self.end_edit(); if x == "stopped" && !own { self.edit_soon = Some(p); } else if x != "stopped" { self.say(&format!("This image cannot be edited. {x}"), None, 6.0); } }
        }
        self.dirty = true;
    }
    pub(super) fn end_edit(&mut self) {
        let Some(e) = self.editor.take() else { return };
        if e.film.is_some() { self.ui.focus = None; self.ui.ring = false; self.set_room(); self.end_film(); self.dirty = true; return; }
        self.ui.focus = None;
        self.ui.ring = false;
        if let Some((w, h)) = self.shown_item().and_then(|i| i.size()) { self.view.grow = false; self.set_room(); self.view.set_image(w, h); }
        self.dirty = true;
    }
    /// Leaving with changes asks once.
    pub(super) fn leave_edit(&mut self) {
        let Some(e) = &mut self.editor else { return };
        if e.hand.typing.is_some() { self.end_text(); }
        let Some(e) = &mut self.editor else { return };
        if e.saving.is_some() { self.say("Still saving. Cancel that first, or wait a moment.", None, 4.0); return; }
        if e.recipe.changed() { e.asking = true; e.field = None; self.ui.focus = None; self.dirty = true; } else { self.end_edit(); }
    }
    pub(super) fn editor_w(&self) -> f32 { self.editor.as_ref().map_or(0.0, |_| self.px(PANEL).min(self.gfx.size.0 as f32 * 0.6)) }
    /// The room for the picture: some air around it, so that the corners of the frame can be grabbed.
    pub(super) fn editor_room(&self) -> [f64; 4] { let a = self.px(36.0) as f64; [a, self.px(56.0) as f64, self.editor_w() as f64 + a, if self.filming() { self.film_room() } else { a }] }
    pub(super) fn source_size(&self) -> Option<(f64, f64)> { let e = self.editor.as_ref()?; if let Some(f) = &e.film { return Some((f.facts.w.max(1) as f64, f.facts.h.max(1) as f64)); } match &e.src { Some(s) => Some((s.w as f64, s.h as f64)), None => self.shown_item().and_then(|i| i.size()) } }
    /// Keeps the view in step with what is shown: the canvas while cropping, otherwise the result.
    pub(super) fn fit_editor(&mut self, anew: bool) {
        let Some((w, h)) = self.source_size() else { return };
        let Some(e) = &mut self.editor else { return };
        // The player always shows the whole film, we cover what is cut off.
        let crop = e.tool == CROP || e.film.is_some();
        let s = if crop { let c = canvas(&e.recipe, w, h); (c[2], c[3]) } else { let c = e.recipe.crop(w, h); (c.w, c.h) };
        if anew || e.shown_size != (s.0, s.1, crop) { e.shown_size = (s.0, s.1, crop); self.view.grow = false; self.view.set_image(s.0, s.1); }
    }
    fn result_size(&self) -> (usize, usize) { match (self.source_size(), &self.editor) { (Some((w, h)), Some(e)) => e.recipe.out_size(w, h), _ => (0, 0) } }

    // ---------------------------------------------------------------- changing the recipe

    /// Everything that changes the recipe goes through here, so everything can be taken back.
    pub(super) fn change(&mut self, by: &Act, f: impl FnOnce(&mut Recipe, f64, f64)) {
        let now = self.now();
        let Some((w, h)) = self.source_size() else { return };
        let Some(e) = &mut self.editor else { return };
        // What is being saved stays as it is until that is done.
        if e.src.is_none() && e.film.is_none() || e.saving.is_some() { return; }
        let before = e.recipe.clone();
        f(&mut e.recipe, w, h);
        if e.recipe == before { return; }
        // One drag, or a few quick taps on the same control, are one step.
        let same = e.doing.as_ref().is_some_and(|d| d.0 == *by && now - d.1 < 0.7) || self.ui.down.as_ref() == Some(by) && e.doing.as_ref().is_some_and(|d| d.0 == *by);
        if !same { e.past.push(before); if e.past.len() > 500 { e.past.remove(0); } }
        e.future.clear();
        e.doing = Some((by.clone(), now));
        self.fit_editor(false);
        self.dirty = true;
    }
    fn step_back(&mut self, back: bool) {
        let Some(e) = self.editor.as_mut().filter(|e| e.saving.is_none()) else { return };
        let (from, to) = if back { (&mut e.past, &mut e.future) } else { (&mut e.future, &mut e.past) };
        let Some(r) = from.pop() else { return };
        to.push(std::mem::replace(&mut e.recipe, r));
        (e.doing, e.field, e.hand.sel, e.hand.hold, e.hand.typing) = (None, None, None, None, None);
        e.hand.stroke.clear();
        self.fit_editor(false);
        self.dirty = true;
    }
    fn ratio_now(&self) -> Option<f64> {
        let (w, h) = self.source_size()?;
        let e = self.editor.as_ref()?;
        let (tw, th) = e.recipe.turned(w, h);
        match e.ratio { 0 => None, 1 => Some(tw / th), CUSTOM => Some(e.own_ratio.0 / e.own_ratio.1), i => Some(RATIOS[i as usize].1) }
    }
    /// The largest frame of this shape around the middle of the present one.
    fn set_ratio(&mut self, i: u8) {
        if let Some(e) = &mut self.editor { e.ratio = i; }
        let Some(q) = self.ratio_now() else { self.dirty = true; return };
        self.change(&Act::EdRatio(i), |r, w, h| {
            let c = r.crop(w, h);
            // As large as the old frame allows, never outside of it.
            let (nw, nh) = if c.w / c.h > q { (c.h * q, c.h) } else { (c.w, c.w / q) };
            r.crop = Some(Crop { w: nw, h: nh, ..c });
        });
        self.dirty = true;
    }
    pub(super) fn ed_act(&mut self, a: Act) {
        let now = self.now();
        match a {
            Act::EdTool(t) => { self.close_field(true); if let Some(e) = &mut self.editor { if e.tool != t { e.hand.rest(); } (e.tool, e.field, e.scroll) = (t, None, 0.0); } self.fit_editor(true); }
            Act::EdCancel => self.leave_edit(),
            Act::EdKeep => if let Some(e) = &mut self.editor { e.asking = false; },
            Act::EdDiscard => self.end_edit(),
            Act::EdSave => { if let Some(e) = &mut self.editor { e.asking = false; } self.ed_save(); }
            Act::EdSaveMenu => {
                if self.filming() { let (ok, strip) = (self.film_replaces() && self.editor.as_ref().is_some_and(|e| e.recipe.changed()), self.editor.as_ref().is_some_and(|e| e.strip)); let r = self.ui.find(&Act::EdSaveMenu).map(|w| w.r).unwrap_or_default(); let mut v = vec![mi("Save a copy", "Ctrl+S", Act::EdSave), mi("Replace original", "", Act::EdReplace), None, mi("Remove title, date and place", "", Act::EdStrip)]; if let Some(Some(i)) = v.get_mut(1) { i.enabled = ok; } if let Some(Some(i)) = v.get_mut(3) { i.on = strip; } (self.spot, self.ui_more) = (None, false); self.open_menu((r.right() - self.px(260.0), r.bottom() + self.px(4.0)), false, v); return; }
                let lost = self.editor.as_ref().and_then(|e| e.src.as_ref()).and_then(|s| s.loses);
                let jpg = self.editor.as_ref().is_some_and(|e| e.recipe.under > 0.0 && !matches!(Format::by_ext(&ext_of(&e.path), 90), Some(Format::Jpg(_))));
                let ok = self.editor.as_ref().is_some_and(|e| Format::by_ext(&ext_of(&e.path), 90).is_some() && e.recipe.changed() && lost.is_none_or(|l| l.contains("colours")) && !jpg);
                let r = self.ui.find(&Act::EdSaveMenu).map(|w| w.r).unwrap_or_default();
                let strip = self.editor.as_ref().is_some_and(|e| e.strip);
                let mut v = vec![mi("Save a copy", "Ctrl+S", Act::EdSave), mi("Replace original", "", Act::EdReplace), None, mi("Remove date, place and camera", "", Act::EdStrip)];
                if let Some(Some(i)) = v.get_mut(1) { i.enabled = ok; if let Some(l) = lost { i.label = if l.contains("colours") { "Replace original (8 bits per colour)".into() } else { format!("Cannot replace: would lose {l}") }; } }
                if let Some(Some(i)) = v.get_mut(3) { i.on = strip; }
                (self.spot, self.ui_more) = (None, false);
                self.open_menu((r.right() - self.px(260.0), r.bottom() + self.px(4.0)), false, v);
            }
            Act::EdStrip => if let Some(e) = &mut self.editor { e.strip ^= true; },
            Act::EdReplace => { let p = self.editor.as_ref().map(|e| e.path.clone()); if let Some(p) = p { self.ed_write(p, true); } }
            Act::EdStop => if let Some((_, s)) = self.editor.as_ref().and_then(|e| e.saving.as_ref()) { s.store(true, Ordering::Relaxed); },
            Act::EdUndo => self.step_back(true),
            Act::EdRedo => self.step_back(false),
            Act::EdReset => { if let Some(e) = &mut self.editor { e.ratio = 0; } let t = self.editor.as_ref().map_or(0, |e| e.tool); self.change(&a, |r, _, _| match t { CROP => r.reset_shape(), LIGHT => { r.adjust = [0.0; 14]; r.curves = Default::default(); } LOOK => r.filter = Recipe::default().filter, MARK => r.marks.clear(), RETOUCH => r.fixes.clear(), TUNE => { let p = std::mem::take(&mut r.cut.parts); r.cut = cp_core::clip::Cut { parts: p, ..Default::default() }; } _ => (r.size, r.under) = (None, 0.0) }); if let Some(e) = &mut self.editor { if e.tool >= MARK { e.hand.rest(); } } }
            Act::EdRatio(i) => self.set_ratio(i),
            Act::EdTurn(right) => { self.change(&a, |r, _, _| if right { r.turn_right() } else { r.turn_left() }); if let Some(e) = &mut self.editor { e.doing = None; if e.ratio > 1 { e.ratio = 0; } } }
            Act::EdFlip(over) => { self.change(&a, |r, _, _| if over { r.flip_over() } else { r.flip_sideways() }); if let Some(e) = &mut self.editor { e.doing = None; } }
            Act::EdFill(i) => self.change(&a, |r, _, _| { r.fill = [None, Some([255, 255, 255, 255]), Some([0, 0, 0, 255]), Some([0, 0, 0, 0])][i as usize % 4]; }),
            Act::EdAuto(0) => {
                let Some(s) = self.editor.as_ref().and_then(|e| e.src.clone()) else { return };
                let flip = self.editor.as_ref().is_some_and(|e| e.recipe.flip);
                match cp_core::straight::find(s.small(1024)) { Some(t) => { let t = if flip { -t } else { t }; self.change(&a, |r, _, _| r.angle = (t * 10.0).round() / 10.0); self.say(&format!("Turned by {} degrees", show(t, 1)), None, 3.0); } None => self.say("No clear lines found. Use the slider.", None, 4.0) }
            }
            Act::EdAuto(_) => { let Some(s) = self.editor.as_ref().and_then(|e| e.src.clone()) else { return }; let v = cp_core::tone::auto(&s.hist, s.cast); self.change(&a, |r, _, _| { for (i, x) in v.iter().enumerate() { if i != SHARPNESS && i != NOISE { r.adjust[i] = *x; } } }); }
            Act::EdMore => if let Some(e) = &mut self.editor { e.more ^= true; if e.more { e.scroll = 1e6; } },
            Act::EdChannel(c) => if let Some(e) = &mut self.editor { (e.channel, e.point) = (c, None); },
            Act::Field(i) => self.open_field(i, now),
            Act::EdLook(i) => self.change(&Act::EdLook(0), |r, _, _| r.filter = if i == 0 { Recipe::default().filter } else { (i, if r.filter.0 == 0 { 100.0 } else { r.filter.1 }) }),
            Act::EdKind(i) => self.pick_kind(i),
            Act::EdInk(i) => self.pick_ink(i),
            Act::EdErase => self.erase_mark(),
            Act::EdCure(i) => if let Some(e) = &mut self.editor { e.hand.rest(); e.hand.cure = [cp_core::heal::Cure::Spot, cp_core::heal::Cure::Clone, cp_core::heal::Cure::Eye][i as usize % 3]; },
            Act::EdSource => if let Some(e) = &mut self.editor { (e.hand.from, e.hand.way) = (None, None); },
            Act::EdPercent(i) => { let v = edpanels::PERCENT[i as usize % 4]; self.change(&a, |r, _, _| r.size = (v != 100).then_some(Size::Percent(v as f64))); }
            Act::EdUnder(i) => { let v = edpanels::UNDER[i as usize % 5]; self.change(&a, |r, _, _| r.under = v); }
            _ => {}
        }
        self.dirty = true;
    }
    /// Sliders of the editor, 0 to 1.
    pub(super) fn ed_slide(&mut self, a: &Act, k: f64) {
        match a {
            Act::CutSpeed | Act::CutVolume | Act::CutFadeIn | Act::CutFadeOut => self.film_slide(a, k),
            Act::EdAngle => { let v = ((k * 90.0 - 45.0) * 10.0).round() / 10.0; let v = if v.abs() < 0.35 { 0.0 } else { v }; self.change(a, |r, _, _| r.angle = v); }
            Act::EdTilt(up) => { let v = (k * 200.0 - 100.0).round(); let v = if v.abs() < 3.0 { 0.0 } else { v }; self.change(a, |r, _, _| if *up { r.tilt.1 = v } else { r.tilt.0 = v }); }
            Act::EdStrength => self.change(a, |r, _, _| r.filter.1 = (k * 100.0).round() as f32),
            Act::EdThick => self.set_thick(1.0 + k * 39.0),
            Act::EdBrush => if let Some(e) = &mut self.editor { e.hand.brush = (4.0 + k * 96.0).round(); self.dirty = true; },
            Act::EdSlide(i) => { let i = *i as usize; let one = i == SHARPNESS || i == NOISE; let v = if one { k * 100.0 } else { k * 200.0 - 100.0 }.round() as f32; let v = if v.abs() < 2.0 { 0.0 } else { v }; self.change(a, |r, _, _| r.adjust[i] = v); }
            _ => {}
        }
    }
    /// Arrow keys on a slider: whole steps, ten with Shift.
    pub(super) fn ed_nudge(&mut self, a: &Act, by: f64) {
        match a {
            Act::CutSpeed | Act::CutVolume | Act::CutFadeIn | Act::CutFadeOut => self.film_nudge(a, by),
            Act::EdAngle => self.change(a, |r, _, _| r.angle = ((r.angle + by * 0.1) * 10.0).round().clamp(-450.0, 450.0) / 10.0),
            Act::EdTilt(up) => self.change(a, |r, _, _| { let t = if *up { &mut r.tilt.1 } else { &mut r.tilt.0 }; *t = (*t + by).clamp(-100.0, 100.0); }),
            Act::EdStrength => self.change(a, |r, _, _| r.filter.1 = (r.filter.1 + by as f32).clamp(0.0, 100.0)),
            Act::EdThick => { let t = self.editor.as_ref().map_or(6.0, |e| e.hand.sel.and_then(|i| e.recipe.marks.get(i)).map_or(e.hand.thick, |k| self.thick_of(k))); self.set_thick(t + by); }
            Act::EdBrush => if let Some(e) = &mut self.editor { e.hand.brush = (e.hand.brush + by).clamp(4.0, 100.0); self.dirty = true; },
            Act::EdSlide(i) => { let i = *i as usize; let lo = if i == SHARPNESS || i == NOISE { 0.0 } else { -100.0 }; self.change(a, |r, _, _| r.adjust[i] = (r.adjust[i] + by as f32).clamp(lo, 100.0)); }
            _ => {}
        }
    }
    /// A double click puts a slider back.
    pub(super) fn ed_zero(&mut self, a: &Act) { match a { Act::CutSpeed | Act::CutVolume | Act::CutFadeIn | Act::CutFadeOut => self.film_zero(a), Act::EdTilt(up) => self.change(a, |r, _, _| if *up { r.tilt.1 = 0.0 } else { r.tilt.0 = 0.0 }), Act::EdStrength => self.change(a, |r, _, _| r.filter.1 = 100.0), Act::EdThick => self.set_thick(6.0), Act::EdBrush => if let Some(e) = &mut self.editor { e.hand.brush = 18.0; }, Act::EdAngle => self.change(a, |r, _, _| r.angle = 0.0), Act::EdSlide(i) => { let i = *i as usize; self.change(a, |r, _, _| r.adjust[i] = 0.0); } _ => {} } if let Some(e) = &mut self.editor { e.doing = None; } }

    // ---------------------------------------------------------------- typed numbers

    fn field_text(&self, i: u8) -> String {
        let (Some(e), Some((w, h))) = (&self.editor, self.source_size()) else { return String::new() };
        let c = || e.recipe.crop(w, h);
        match i { F_W => show(c().w, 0), F_H => show(c().h, 0), F_ANGLE => show(e.recipe.angle, 1), F_RW => show(e.own_ratio.0, 2), F_RH => show(e.own_ratio.1, 2), F_SW => show(e.recipe.out_size(w, h).0 as f64, 0), F_SH => show(e.recipe.out_size(w, h).1 as f64, 0), F_SP => show(match e.recipe.size { Some(Size::Percent(p)) => p, _ => 100.0 * e.recipe.out_size(w, h).0 as f64 / e.recipe.cropped(w, h).0 as f64 }, 1), F_UNDER => if e.recipe.under > 0.0 { show(e.recipe.under, 2) } else { String::new() }, i => show(e.recipe.adjust[(i - F_ADJUST) as usize % 14] as f64, 0) }
    }
    fn open_field(&mut self, i: u8, now: f64) {
        self.close_field(true);
        let t = self.field_text(i);
        let mut f = TextEdit::new(Act::Field(i), &t, 12, false);
        f.select_all();
        f.touched = now;
        self.ui.focus = Some(Act::Field(i));
        if let Some(e) = &mut self.editor { e.field = Some(f); }
    }
    /// Takes the number over, or leaves everything as it was when it is none.
    pub(super) fn close_field(&mut self, take: bool) {
        if self.editor.as_ref().is_some_and(|e| e.hand.typing.is_some()) { return self.end_text(); }
        let Some(f) = self.editor.as_mut().and_then(|e| e.field.take()) else { return };
        self.dirty = true;
        let Act::Field(i) = f.act else { return };
        if !take || f.text() == self.field_text(i) { return; }
        if i == F_UNDER && f.text().trim().is_empty() { self.change(&Act::Field(i), |r, _, _| r.under = 0.0); return; }
        let Some(v) = f.text().trim().trim_end_matches(['\u{b0}', '%']).replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite()) else { return };
        let q = self.ratio_now();
        match i {
            F_W | F_H => {
                let a = Act::Field(i);
                self.change(&a, |r, w, h| {
                    let mut c = r.crop(w, h);
                    let v = v.clamp(1.0, 1e6);
                    if i == F_W { c.w = v; if let Some(q) = q { c.h = v / q; } } else { c.h = v; if let Some(q) = q { c.w = v * q; } }
                    // The wished size matters more than the place.
                    if r.fill.is_none() && !r.covered(w, h, &c) { let m = cp_core::recipe::pull_in(r, w, h, &c); c = m; }
                    r.crop = Some(c);
                });
            }
            // Any angle can be typed: whole turns go into the turn.
            F_ANGLE => self.change(&Act::Field(i), |r, _, _| { let v = v.clamp(-360.0, 360.0); let q = (v / 90.0).round(); let rest = v - q * 90.0; if v.abs() <= 45.0 { r.angle = v } else { for _ in 0..(q as i32).rem_euclid(4) { r.turn_right(); } r.angle = (rest * 10.0).round() / 10.0; } }),
            F_RW | F_RH => { if v > 0.0 { if let Some(e) = &mut self.editor { if i == F_RW { e.own_ratio.0 = v.min(1e4) } else { e.own_ratio.1 = v.min(1e4) } } self.set_ratio(CUSTOM); } }
            F_SW | F_SH | F_SP | F_UNDER => if v > 0.0 { self.change(&Act::Field(i), |r, w, h| {
                let (cw, ch) = r.cropped(w, h);
                let most = recipe::MOST as f64 * 100.0 / cw.max(ch) as f64;
                match i { F_SW => r.size = Some(Size::Width(v.min(most / 100.0 * cw as f64).round().max(1.0) as u32)), F_SH => r.size = Some(Size::Height(v.min(most / 100.0 * ch as f64).round().max(1.0) as u32)), F_SP => r.size = Some(Size::Percent(v.clamp(0.1, 400.0).min(most))), _ => r.under = v.clamp(0.02, 4000.0) }
                if r.out_size(w, h) == (cw, ch) { r.size = None; }
            }) },
            i => { let n = (i - F_ADJUST) as usize % 14; let lo = if n == SHARPNESS || n == NOISE { 0.0 } else { -100.0 }; self.change(&Act::EdSlide(n as u8), |r, _, _| r.adjust[n] = (v.round() as f32).clamp(lo, 100.0)); }
        }
        if let Some(e) = &mut self.editor { e.doing = None; }
    }
    pub(super) fn ed_char(&mut self, c: u16) -> bool { if self.editor.as_ref().is_some_and(|e| e.hand.typing.is_some()) { self.text_char(c); return true; } let now = self.now(); let Some(f) = self.editor.as_mut().and_then(|e| e.field.as_mut()) else { return false }; f.touched = now; if matches!(char::from_u32(c as u32), Some('0'..='9' | '.' | ',' | '-' | '+' | '%' | '\u{b0}')) { f.char(c); } self.dirty = true; true }

    /// True when the editor used the key.
    pub(super) fn ed_key(&mut self, v: VIRTUAL_KEY, ctrl: bool, shift: bool, repeat: bool) -> bool {
        let now = self.now();
        if self.editor.is_none() { return false; }
        if self.editor.as_ref().is_some_and(|e| e.hand.typing.is_some()) { if ctrl && v == VK_S { self.end_text(); } else { self.text_key(v, ctrl, shift); return true; } }
        if let Some(f) = self.editor.as_mut().and_then(|e| e.field.as_mut()) {
            if v == VK_TAB { let a = f.act.clone(); self.close_field(true); self.ui.focus = Some(a); self.ui.step(shift); if let Some(Act::Field(i)) = self.ui.focus.clone() { self.open_field(i, now); } return true; }
            f.touched = now;
            let Act::Field(i) = f.act else { return true };
            if matches!(v, VK_UP | VK_DOWN) { if let Ok(n) = f.text().replace(',', ".").parse::<f64>() { let d = if i == F_ANGLE { 0.1 } else { 1.0 } * if shift { 10.0 } else { 1.0 } * if v == VK_UP { 1.0 } else { -1.0 }; *f = TextEdit::new(Act::Field(i), &show(n + d, 2), 12, false); f.select_all(); self.close_field(true); self.open_field(i, now); } return true; }
            match f.key(v, ctrl, shift) {
                Did::Enter => { self.close_field(true); self.ui.ring = false; }
                Did::Escape => self.close_field(false),
                Did::Copy(s) => self.copy_text(&s, "Copied"),
                Did::Cut(s) => self.copy_text(&s, "Copied"),
                Did::Paste => { let t = shellops::clipboard_text(self.hwnd).unwrap_or_default(); if let Some(f) = self.editor.as_mut().and_then(|e| e.field.as_mut()) { f.paste(t.trim()); } }
                _ => {}
            }
            self.dirty = true;
            return true;
        }
        let asking = self.editor.as_ref().is_some_and(|e| e.asking);
        if asking || self.menu.is_some() { return false; }
        if !ctrl && self.hand_key(v, shift) { return true; }
        if self.filming() { if let Some(a) = self.film_key(v, ctrl, shift) { self.run(a); return true; } }
        let a = match (ctrl, v) {
            (true, VK_Z) if shift => Act::EdRedo,
            (true, VK_Z) => Act::EdUndo,
            (true, VK_Y) => Act::EdRedo,
            (true, VK_S) if !repeat => Act::EdSave,
            (false, VK_R) if !repeat => Act::EdTurn(!shift),
            (false, VK_SPACE) if !self.ui.ring && !self.filming() => { if let Some(e) = &mut self.editor { if !e.compare { e.compare = true; self.dirty = true; } } return true; }
            (false, VK_ESCAPE) if !self.ui.ring => Act::EdCancel,
            // Everything else that belongs to the viewer stays quiet, except looking closer.
            (_, VK_OEM_PLUS | VK_ADD | VK_OEM_MINUS | VK_SUBTRACT | VK_0 | VK_NUMPAD0 | VK_1 | VK_NUMPAD1 | VK_F | VK_F11 | VK_TAB | VK_ESCAPE | VK_RETURN | VK_SPACE | VK_LEFT | VK_RIGHT) => return false,
            _ => return true,
        };
        self.run(a);
        true
    }
    pub(super) fn ed_key_up(&mut self, v: VIRTUAL_KEY) { if v == VK_SPACE { if let Some(e) = &mut self.editor { if std::mem::take(&mut e.compare) { self.dirty = true; } } } }

    // ---------------------------------------------------------------- the frame of the crop

    /// The frame on screen.
    fn frame_rect(&self) -> Option<Rect> {
        let (w, h) = self.source_size()?;
        let e = self.editor.as_ref().filter(|e| e.tool == CROP && !e.compare)?;
        let (c, k) = (e.recipe.crop(w, h), canvas(&e.recipe, w, h));
        let a = self.view.to_screen((c.x - c.w / 2.0 - k[0], c.y - c.h / 2.0 - k[1]));
        Some(Rect::new(a.0 as f32, a.1 as f32, (c.w * self.view.zoom) as f32, (c.h * self.view.zoom) as f32))
    }
    /// Where the crop lies on screen, whatever tool is open.
    fn crop_rect(&self) -> Option<Rect> {
        let (w, h) = self.source_size()?;
        let e = self.editor.as_ref()?;
        let (c, k) = (e.recipe.crop(w, h), canvas(&e.recipe, w, h));
        let a = self.view.to_screen((c.x - c.w / 2.0 - k[0], c.y - c.h / 2.0 - k[1]));
        Some(Rect::new(a.0 as f32, a.1 as f32, (c.w * self.view.zoom) as f32, (c.h * self.view.zoom) as f32))
    }
    fn part_at(&self, p: (f64, f64)) -> Option<Part> {
        let r = self.frame_rect()?;
        let (x, y, d) = (p.0 as f32, p.1 as f32, self.px(14.0));
        let near = |a: f32, b: f32| (a - b).abs() <= d;
        let (l, rr, t, b) = (near(x, r.x), near(x, r.right()), near(y, r.y), near(y, r.bottom()));
        let (inx, iny) = (x > r.x - d && x < r.right() + d, y > r.y - d && y < r.bottom() + d);
        // In a small frame the nearer side wins.
        let (right, low) = ((x - r.right()).abs() < (x - r.x).abs(), (y - r.bottom()).abs() < (y - r.y).abs());
        if (l || rr) && (t || b) { Some(Part::Corner(right, low)) } else if (l || rr) && iny { Some(Part::Side(true, right)) } else if (t || b) && inx { Some(Part::Side(false, low)) } else if r.has(p) { Some(Part::Move) } else { None }
    }
    pub(super) fn ed_down(&mut self, p: (f64, f64), double: bool) -> bool {
        if self.editor.is_none() { return false; }
        // A click beside the words only ends them.
        if self.editor.as_ref().is_some_and(|e| e.hand.typing.is_some()) { self.end_text(); return true; }
        self.close_field(true);
        let Some((w, h)) = self.source_size() else { return true };
        if self.editor.as_ref().is_some_and(|e| matches!(e.tool, MARK | RETOUCH)) { self.hand_down(p, double); return true; }
        let part = self.part_at(p);
        let Some(e) = &mut self.editor else { return true };
        // A click on the film plays it.
        if e.film.is_some() && part.is_none() { self.film_play(); return true; }
        if e.src.is_none() && e.film.is_none() { return true; }
        match part { Some(part) => { let crop = e.recipe.crop(w, h); e.grab = Some(Grab { part, from: p, crop }); e.doing = None; self.dirty = true; true } None => false }
    }
    pub(super) fn ed_move(&mut self, p: (f64, f64)) -> bool {
        if self.editor.as_ref().is_some_and(|e| matches!(e.tool, MARK | RETOUCH)) { return self.hand_move(p); }
        let z = self.view.zoom;
        let q = self.ratio_now();
        let Some(g) = self.editor.as_ref().and_then(|e| e.grab.as_ref()) else { return false };
        let (dx, dy, part, c0) = ((p.0 - g.from.0) / z, (p.1 - g.from.1) / z, g.part, g.crop);
        let small = (self.px(24.0) as f64 / z).max(1.0);
        let act = Act::EdFrame;
        // A whole drag is one step, however long it takes.
        if let Some(d) = self.editor.as_mut().and_then(|e| e.doing.as_mut()) { if d.0 == act { d.1 = f64::MAX / 4.0; } }
        self.change(&act, |r, w, h| r.crop = Some(drag(r, w, h, part, c0, dx, dy, q, small)));
        true
    }
    pub(super) fn ed_up(&mut self) -> bool { if self.hand_up() { return true; } let Some(e) = &mut self.editor else { return false }; e.doing = None; let g = e.grab.take().is_some(); if std::mem::take(&mut e.compare) { self.dirty = true; } if g { self.dirty = true; } g }
    pub(super) fn ed_cursor(&self) -> Option<windows::core::PCWSTR> {
        self.editor.as_ref()?;
        if self.ui.at(self.mouse).is_some() { return None; }
        if self.view.dragging() { return Some(IDC_SIZEALL); }
        if self.editor.as_ref().is_some_and(|e| matches!(e.tool, MARK | RETOUCH)) { return Some(self.hand_cursor()); }
        let part = self.editor.as_ref().and_then(|e| e.grab.as_ref()).map(|g| g.part).or_else(|| self.part_at(self.mouse))?;
        Some(match part { Part::Corner(a, b) => if a == b { IDC_SIZENWSE } else { IDC_SIZENESW }, Part::Side(true, _) => IDC_SIZEWE, Part::Side(false, _) => IDC_SIZENS, Part::Move => IDC_SIZEALL })
    }

    // ---------------------------------------------------------------- saving

    fn ed_save(&mut self) {
        self.close_field(true);
        if self.filming() {
            let kinds = self.film_kinds();
            let Some(p) = self.editor.as_ref().map(|e| e.path.clone()) else { return };
            let name = format!("{} edited.{}", p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), kinds[0]);
            let (i, w, h, dir) = (self.inbox.clone(), self.wake, self.hwnd.0 as usize, self.home(&p));
            let own = self.editor.as_ref().map(|e| e.path.clone());
        shellops::on_shell_thread(move || if let Some(t) = shellops::pick_save(HWND(h as _), dir.as_deref(), &name, &kinds) { App::send(&i, w, Msg::EditTo(true_name(t, own))); });
            return;
        }
        let Some(e) = &self.editor else { return };
        if e.src.is_none() || e.saving.is_some() { return; }
        let (p, ext) = (e.path.clone(), ext_of(&e.path));
        let mut kinds: Vec<String> = match self.set.save_as.as_str() { "jpg" => vec!["jpg".into()], "png" => vec!["png".into()], _ => match Format::by_ext(&ext, 90) { Some(_) => vec![ext], None => vec![] } };
        // Transparent corners and pictures need a kind that can hold them.
        if e.recipe.fill.is_some_and(|f| f[3] < 255) || kinds.is_empty() && e.src.as_ref().is_some_and(|s| s.alpha) { kinds.insert(0, "png".into()); }
        for k in ["jpg", "png", "tif"] { let same = |a: &str| matches!((a, k), ("jpeg" | "jpe" | "jfif", "jpg") | ("tiff", "tif")) || a == k; if !kinds.iter().any(|x| same(x)) { kinds.push(k.into()); } }
        kinds.dedup();
        if e.recipe.under > 0.0 { kinds = vec!["jpg".into()]; }
        let name = format!("{} edited.{}", p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), kinds[0]);
        let (i, w, h, dir) = (self.inbox.clone(), self.wake, self.hwnd.0 as usize, self.home(&p));
        let own = self.editor.as_ref().map(|e| e.path.clone());
        shellops::on_shell_thread(move || if let Some(t) = shellops::pick_save(HWND(h as _), dir.as_deref(), &name, &kinds) { App::send(&i, w, Msg::EditTo(true_name(t, own))); });
    }
    /// What the save window says once somebody chose a name.
    pub(super) fn edit_to(&mut self, t: PathBuf) {
        let (i, w, own) = (self.inbox.clone(), self.wake, self.editor.as_ref().map(|e| e.path.clone()));
        shellops::on_shell_thread(move || App::send(&i, w, Msg::EditTo(true_name(t, own))));
    }
    pub(super) fn ed_write(&mut self, t: PathBuf, replace: bool) {
        if self.filming() { return self.film_write(t, replace); }
        let q = self.set.save_quality as i32;
        self.close_field(true);
        let Some(e) = &mut self.editor else { return };
        e.hand.rest();
        let Some(s) = e.src.clone() else { return };
        if e.saving.is_some() { return; }
        // Saving over the open file means replacing it, also when another path leads to it.
        let replace = replace || folder::same(&t, &e.path);
        let t = if replace { e.path.clone() } else { t };
        if let (true, Some(l)) = (replace, s.loses.filter(|l| !l.contains("colours"))) { self.say(&format!("Replacing this file would lose {l}. Choose another name."), None, 6.0); return; }
        let Some(f) = Format::by_ext(&ext_of(&t), q) else { self.say("Please save as JPG, PNG or TIFF.", None, 5.0); return };
        let (share, stop) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
        e.saving = Some((share.clone(), stop.clone()));
        (e.field, e.compare) = (None, false);
        let (r, from, strip) = (e.recipe.clone(), e.path.clone(), e.strip);
        let (i, w, ours) = (self.inbox.clone(), self.wake, self.ours.clone());
        self.writing(move || {
            let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
            let part = turnfile::beside(&t).with_extension(ext_of(&t));
            let x = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> std::result::Result<(), String> {
                let file = std::fs::OpenOptions::new().write(true).read(true).create_new(true).open(&part).map_err(|e| e.to_string())?;
                let notes = if strip { None } else { cp_core::exif::find(&from) };
                let size = export::write(&Job { src: &s, recipe: &r, format: f, notes, strip, tell: &|k| { share.store((k * 1000.0) as u32, Ordering::Relaxed); w.set(); !stop.load(Ordering::Relaxed) } }, file)?;
                // Read back from the disk before anything is replaced.
                export::check(&part, size.0, size.1)?;
                files::place(&part, &t, replace, &ours, &stop)
            })).unwrap_or_else(|_| Err("Something went wrong while saving.".into()));
            if x.is_err() { files::unplace(&part, &t, replace); }
            App::send(&i, w, Msg::Edited(t, x));
        });
        self.dirty = true;
    }
    pub(super) fn edited(&mut self, t: PathBuf, r: std::result::Result<(), String>) {
        let Some(e) = &mut self.editor else { return };
        e.saving = None;
        match r {
            Ok(()) => {
                let n = t.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let fine = e.src.as_ref().is_some_and(|s| s.o.bits > 8);
                self.end_edit();
                self.items.remove(&t);
                if self.shown.as_ref() == Some(&t) { self.shown = None; }
                if self.visible { self.open(t, None); self.say(&format!("Saved as {n}{}", if fine { ", with 8 bits per colour" } else { "" }), None, 4.0); }
            }
            Err(x) if x == "stopped" => self.say("Saving stopped. Nothing was written.", None, 4.0),
            Err(x) => self.say(&format!("Could not save. {x}"), None, 10.0),
        }
        self.dirty = true;
    }

    // ---------------------------------------------------------------- drawing

    /// Asks for a new picture when something changed. Returns true while it waits for one.
    pub(super) fn ed_frame(&mut self, moving: bool) -> bool {
        if self.filming() { self.film_frame(); return false; }
        let now = self.now();
        let c = self.theme().canvas;
        let size = self.gfx.size;
        let a = self.theme().accent;
        let stroke = self.stroke_mark([0, 1, 2].map(|i| (a[i] * 255.0) as u8));
        let right = size.0 as f64 - self.editor_w() as f64;
        let (z, off, iw, ih) = (self.view.zoom, self.view.off, self.view.iw, self.view.ih);
        let Some(e) = &mut self.editor else { return false };
        if let Some(x) = e.preview.as_ref().and_then(|p| p.take()) { e.ms = x.ms; if x.want.quick && !x.want.half && x.ms > 33.0 { e.behind = true; } e.shot = Some((x, None)); }
        if let Some(x) = e.preview.as_ref().and_then(|p| p.error()) { self.say(&format!("The preview could not be made. {x}"), None, 6.0); return false; }
        let Some(p) = &e.preview else { return false };
        let canvas = e.tool == CROP;
        // A turned picture reaches beyond its frame, so there the whole window is needed.
        let (mut x0, mut y0, mut x1, mut y1) = (0.0f64, 0.0f64, right, size.1 as f64);
        if !canvas || e.recipe.square() { (x0, y0, x1, y1) = (off.0.floor().max(0.0), off.1.floor().max(0.0), (off.0 + iw * z).ceil().min(right), (off.1 + ih * z).ceil().min(size.1 as f64)); }
        if x1 - x0 < 1.0 || y1 - y0 < 1.0 { return false; }
        let busy = moving || e.doing.as_ref().is_some_and(|d| now - d.1 < 0.12 || d.1 > now) || e.grab.is_some();
        // Marks lie on a photo that does not change, so it can stay fine.
        let hand = e.hand.hold.is_some() || e.hand.typing.is_some() || matches!(e.doing, Some((Act::EdMark | Act::EdThick | Act::EdInk(_) | Act::EdErase | Act::EdFix, _)));
        let soft = busy && !(hand && !moving);
        if soft { e.still_since = now; } else { e.behind = false; }
        let mut w = Want { recipe: e.recipe.clone(), canvas, before: e.compare, zoom: z, off, area: [x0 as usize, y0 as usize, (x1 - x0) as usize, (y1 - y0) as usize], quick: soft, half: soft && e.behind, back: [0, 1, 2].map(|i| (c[i] * 255.0).round() as u8) };
        w.recipe.marks.extend(stroke);
        if e.asked.as_ref().is_some_and(|a| { let mut a = a.clone(); let q = a.quick; (a.quick, a.half) = (w.quick, w.half); a == w && (!q || w.quick) }) { return busy; }
        // The fine version follows as soon as the hand rests.
        if !w.quick && now - e.still_since < 0.05 && e.still_since > 0.0 { w.quick = true; w.half = false; e.asked = Some(w.clone()); p.want(w); return true; }
        e.asked = Some(w.clone());
        p.want(w);
        busy
    }
    pub(super) fn ed_forget(&mut self) { if let Some(f) = self.editor.as_mut().and_then(|e| e.film.as_mut()) { f.forget(); } if let Some(l) = self.editor.as_mut().and_then(|e| e.looks.as_mut()) { for l in &mut l.2 { l.1 = None; } } if let Some((_, b)) = self.editor.as_mut().and_then(|e| e.shot.as_mut()) { *b = None; } }
    pub(super) fn ed_drawn(&self) -> bool { self.editor.as_ref().is_some_and(|e| e.shot.is_some()) }

    pub(super) fn paint_editor(&mut self, p: &mut Painter, w: f32, h: f32) {
        p.alpha = 1.0;
        let (z, off) = (self.view.zoom, self.view.off);
        let iw = self.editor_w();
        let film = self.filming();
        let frame = self.frame_rect();
        let whole = frame.is_none() && film && !self.on_audio();
        let frame = if whole { self.crop_rect() } else { frame };
        let Some(e) = &mut self.editor else { return };
        e.slide = if p.animate { (e.slide + 0.12).min(1.0) } else { 1.0 };
        if e.slide < 1.0 { p.again = true; }
        let t = e.slide;
        let x0 = (w - iw * (1.0 - (1.0 - t).powi(3))).round();
        // ---- the picture, moved along until the next one is ready
        p.clip(Rect::new(0.0, 0.0, w - iw, h));
        if let Some((s, b)) = &mut e.shot {
            if b.is_none() { *b = p.bitmap_raw(&s.px, s.size.0, s.size.1).ok(); }
            if let Some(b) = b {
                let k = z / s.want.zoom;
                let (sx, sy) = ((s.want.area[0] as f64 - s.want.off.0) * k + off.0, (s.want.area[1] as f64 - s.want.off.1) * k + off.1);
                let r = Rect::new(sx as f32, sy as f32, (s.want.area[2] as f64 * k) as f32, (s.want.area[3] as f64 * k) as f32);
                if k == 1.0 && !s.want.half && r.x.fract() == 0.0 && r.y.fract() == 0.0 { p.picture(r, b) } else { p.photo_fast(r, b) }
            }
        }
        // ---- the frame
        if let Some(f) = frame {
            let held = e.grab.is_some();
            let mut c = [0.0, 0.0, 0.0, if held { 0.4 } else { 0.6 }];
            if !p.t.dark { c[3] -= 0.15; }
            // Outside of the crop tool the rest of the film is not there at all.
            if whole { c = p.t.canvas; }
            let (aw, full) = (w - iw, h);
            // On whole pixels, otherwise the four parts leave fine lines between them.
            let f = { let (x, y) = (f.x.round(), f.y.round()); Rect::new(x, y, f.right().round() - x, f.bottom().round() - y) };
            for r in [Rect::new(0.0, 0.0, aw, f.y), Rect::new(0.0, f.bottom(), aw, (full - f.bottom()).max(0.0)), Rect::new(0.0, f.y, f.x.max(0.0), f.h), Rect::new(f.right(), f.y, (aw - f.right()).max(0.0), f.h)] { p.fill(r, 0.0, c); }
            let line = if whole { [0.0; 4] } else { [1.0, 1.0, 1.0, 0.9] };
            if held || e.doing.as_ref().is_some_and(|d| d.0 == Act::EdAngle && p.now - d.1 < 0.8) {
                let g = [1.0, 1.0, 1.0, 0.35];
                for i in 1..3 { let k = i as f32 / 3.0; p.fill(Rect::new((f.x + f.w * k).round(), f.y, p.px(1.0).max(1.0), f.h), 0.0, g); p.fill(Rect::new(f.x, (f.y + f.h * k).round(), f.w, p.px(1.0).max(1.0)), 0.0, g); }
                if !held { p.again = true; }
            }
            p.stroke(f.inset(-p.px(1.0).max(1.0)), 0.0, p.px(1.0).max(1.0), line);
            let (l, b) = (p.px(20.0).min(f.w / 3.0).min(f.h / 3.0), p.px(3.0));
            for (x, y, sx, sy) in [(f.x, f.y, 1.0, 1.0), (f.right(), f.y, -1.0, 1.0), (f.x, f.bottom(), 1.0, -1.0), (f.right(), f.bottom(), -1.0, -1.0)] {
                let (ox, oy) = (if sx > 0.0 { x - b } else { x }, if sy > 0.0 { y - b } else { y });
                p.fill(Rect::new(if sx > 0.0 { ox } else { x - l + b }, oy, l, b), 0.0, line);
                p.fill(Rect::new(ox, if sy > 0.0 { oy } else { y - l + b }, b, l), 0.0, line);
            }
        }
        if matches!(e.tool, MARK | RETOUCH) { self.paint_hand(p); }
        p.unclip();
        if film { self.paint_film(p, w - iw, h); }
        // ---- the panel
        let r = Rect::new(x0, 0.0, iw, h);
        p.fill(r, 0.0, p.t.panel);
        p.line_v(r.x, 0.0, h);
        p.label(Rect::new(r.x, p.px(44.0), r.w, (h - p.px(44.0)).max(0.0)), "Editor");
        self.paint_panel(p, r, h);
        let Some(e) = &self.editor else { return };
        if e.compare { let s = "Original"; let tw = p.measure(s, Font::Strong) + p.px(24.0); let b = Rect::new((((w - iw) - tw) / 2.0).round(), p.px(12.0), tw, p.px(32.0)); p.panel(b, 6.0); p.text(b, s, Font::Strong, p.t.text, Align::Center); }
        if e.src.is_none() && !film { let s = "Getting the photo ready"; let tw = p.measure(s, Font::Text) + p.px(24.0); let b = Rect::new((((w - iw) - tw) / 2.0).round(), h - p.px(60.0), tw, p.px(32.0)); p.panel(b, 6.0); p.text(b, s, Font::Text, p.t.text, Align::Center); }
        if e.saving.is_some() { self.paint_saving(p, w - iw, h); }
    }
    fn paint_saving(&mut self, p: &mut Painter, w: f32, h: f32) {
        let k = self.editor.as_ref().and_then(|e| e.saving.as_ref()).map_or(0.0, |s| s.0.load(Ordering::Relaxed) as f32 / 1000.0);
        let (bw, bh) = (p.px(340.0).min(w - p.px(24.0)), p.px(64.0));
        let b = Rect::new(((w - bw) / 2.0).round(), h - bh - p.px(24.0), bw, bh);
        p.panel(b, 8.0);
        let s = if k >= 1.0 { "Checking the new file".to_string() } else { format!("Saving, {:.0}%", k * 100.0) };
        p.text(Rect::new(b.x + p.px(16.0), b.y + p.px(8.0), bw - p.px(120.0), p.px(28.0)), &s, Font::Text, p.t.text, Align::Left);
        p.button(Rect::new(b.right() - p.px(92.0), b.y + p.px(8.0), p.px(80.0), p.px(32.0)), "Cancel", Act::EdStop, "", false, true);
        let l = Rect::new(b.x + p.px(16.0), b.bottom() - p.px(14.0), bw - p.px(32.0), p.px(4.0));
        let mut c = p.t.quiet; c[3] = 0.35;
        p.fill(l, p.px(2.0), c);
        p.fill(Rect::new(l.x, l.y, (l.w * k.min(1.0)).max(l.h), l.h), p.px(2.0), p.t.accent);
    }
    fn paint_panel(&mut self, p: &mut Painter, r: Rect, h: f32) {
        let pad = p.px(16.0);
        let (x, w) = (r.x + pad, r.w - 2.0 * pad);
        let out = self.result_size();
        let Some(e) = &self.editor else { return };
        let film = e.film.is_some();
        let tools: &[(u8, u16, &str)] = match &e.film { None => &TOOLS, Some(f) if f.audio => &SOUND, Some(_) => &FILM };
        let (ready, tool) = ((e.src.is_some() || film) && e.saving.is_none(), e.tool);
        let changed = e.recipe.changed();
        // Cancel and Save
        let (bh, arrow) = (p.px(36.0), p.px(32.0));
        let half = ((w - p.px(8.0)) / 2.0).round();
        let y = p.px(52.0);
        p.button(Rect::new(x, y, half, bh), "Cancel", Act::EdCancel, "Esc", false, true);
        let s = Rect::new(x + half + p.px(8.0), y, w - half - p.px(8.0), bh);
        p.button(Rect::new(s.x, y, s.w - arrow - 1.0, bh), "Save a copy", Act::EdSave, "Ctrl+S", true, ready);
        let a = Rect::new(s.right() - arrow, y, arrow, bh);
        p.button(a, "", Act::EdSaveMenu, "", true, ready);
        if let Some(l) = p.ui.list.last_mut() { l.name = "More ways to save".into(); }
        p.icon(a, 0xE70D, 10.0, p.t.on);
        // tools
        let y = y + bh + p.px(12.0);
        let (tx, tw) = (r.x + p.px(4.0), (r.w - p.px(8.0)) / tools.len() as f32);
        let th = p.px(52.0);
        for (i, (t, code, name)) in tools.iter().enumerate() {
            let b = Rect::new((tx + i as f32 * tw).round(), y, tw.floor(), th);
            let on = *t == tool;
            // Tabs are narrow and need the shortest word. The theme is called light too, which is another word in most languages.
            let name = tr(&format!("tool {name}")).trim_start_matches("tool ").to_string();
            let s = p.add(Widget { r: b, act: Act::EdTool(*t), role: Role::Toggle, name: name.clone(), key: "", enabled: true, tip: false, on, value: 0.0 });
            p.state(b, 4.0, s);
            let c = if on { p.t.text } else { p.t.quiet };
            p.icon(Rect::new(b.x, b.y + p.px(4.0), b.w, p.px(24.0)), *code, 18.0, c);
            p.text(Rect::new(b.x - p.px(2.0), b.y + p.px(29.0), b.w + p.px(4.0), p.px(16.0)), &name, Font::Small, c, Align::Center);
            if on { p.fill(Rect::new(b.x + p.px(6.0), b.bottom(), b.w - p.px(12.0), p.px(2.0)), 0.0, p.t.accent); }
        }
        let top = y + th + p.px(8.0);
        p.line_h(r.x, top - p.px(4.0), r.w);
        let foot = p.px(52.0);
        let body = Rect::new(r.x, top, r.w, (h - foot - top).max(0.0));
        let first = p.ui.list.len();
        p.clip(body);
        let y0 = top + p.px(12.0) - self.editor.as_ref().map_or(0.0, |e| e.scroll);
        let y1 = match tool { CROP => self.paint_crop(p, x, w, y0), LIGHT => self.paint_light(p, x, w, y0), LOOK => self.paint_looks(p, x, w, y0), MARK => self.paint_marks(p, x, w, y0), RETOUCH => self.paint_retouch(p, x, w, y0), TUNE => self.paint_tune(p, x, w, y0), KEEP => self.paint_keep(p, x, w, y0), _ => self.paint_size(p, x, w, y0) };
        p.unclip();
        for i in first..p.ui.list.len() { let g = p.ui.list[i].r; let (a, b) = (g.y.max(body.y), g.bottom().min(body.bottom())); p.ui.list[i].r = Rect::new(g.x, a, g.w, (b - a).max(0.0)); }
        let focus = p.ui.focus.clone().filter(|_| p.ui.ring).and_then(|f| p.ui.find(&f)).map(|w| w.r.h);
        if let Some(e) = &mut self.editor {
            e.room = (y1 - y0 + p.px(16.0) - body.h).max(0.0);
            let s = e.scroll.clamp(0.0, e.room);
            if s != e.scroll { e.scroll = s; p.again = true; }
            if focus == Some(0.0) { e.scroll = if e.scroll + body.h < e.room + body.h * 0.5 { (e.scroll + body.h * 0.5).min(e.room) } else { 0.0 }; p.again = true; }
            if e.room > 1.0 { let k = body.h / (body.h + e.room); let mut c = p.t.quiet; c[3] = 0.5; p.fill(Rect::new(r.right() - p.px(6.0), body.y + (body.h - body.h * k) * e.scroll / e.room, p.px(3.0), body.h * k), p.px(1.5), c); }
        }
        // foot
        let Some(e) = &self.editor else { return };
        p.fill(Rect::new(r.x + 1.0, h - foot, r.w, foot), 0.0, p.t.panel);
        p.line_h(r.x, h - foot, r.w);
        let (b, fy) = (p.px(36.0), h - foot + p.px(8.0));
        p.icon_button(Rect::new(x, fy, b, b), 0xE7A7, Act::EdUndo, "Undo", "Ctrl+Z", false, !e.past.is_empty());
        p.icon_button(Rect::new(x + b + p.px(4.0), fy, b, b), 0xE7A6, Act::EdRedo, "Redo", "Ctrl+Y", false, !e.future.is_empty());
        let c = Rect::new(x + 2.0 * (b + p.px(4.0)), fy, p.px(84.0), b);
        if !film { p.button(c, "Compare", Act::EdCompare, "hold Space", false, ready && changed); }
        if e.film.as_ref().is_some_and(|f| f.audio) { return; }
        p.text(Rect::new(c.right() + p.px(8.0), fy, r.right() - pad - c.right() - p.px(8.0), b), &format!("{} x {}", spot::num(out.0), spot::num(out.1)), Font::Small, p.t.quiet, Align::Right);
    }
    pub(super) fn number(&mut self, p: &mut Painter, r: Rect, i: u8, name: &str) {
        let t = self.field_text(i);
        let Some(e) = &mut self.editor else { return };
        let mine = e.field.as_ref().is_some_and(|f| f.act == Act::Field(i));
        if mine { p.again = true; }
        p.edit(r, Act::Field(i), name, "", &t, e.field.as_mut().filter(|_| mine));
    }
    fn paint_crop(&mut self, p: &mut Painter, x: f32, w: f32, mut y: f32) -> f32 {
        let (t, q, g) = (p.t.text, p.t.quiet, p.px(8.0));
        let Some(e) = &self.editor else { return y };
        let (ratio, angle, fill) = (e.ratio, e.recipe.angle, e.recipe.fill);
        let touched = { let mut d = e.recipe.clone(); d.reset_shape(); d != e.recipe };
        let head = |p: &mut Painter, y: f32, s: &str| p.text(Rect::new(x, y, w, p.px(24.0)), s, Font::Strong, q, Align::Left);
        head(p, y, "Shape");
        y += p.px(28.0);
        let (cw, ch) = (((w - 3.0 * p.px(4.0)) / 4.0).floor(), p.px(32.0));
        for i in 0..8u8 {
            let b = Rect::new(x + (i % 4) as f32 * (cw + p.px(4.0)), y + (i / 4) as f32 * (ch + p.px(4.0)), cw, ch);
            let l = if i == CUSTOM { "Custom" } else { RATIOS[i as usize].0 };
            p.choice(b, l, Act::EdRatio(i), &format!("Shape {l}"), ratio == i);
        }
        y += 2.0 * ch + p.px(12.0);
        let (fw, fh) = (((w - p.px(24.0)) / 2.0).floor(), p.px(36.0));
        if ratio == CUSTOM {
            self.number(p, Rect::new(x, y, fw, fh), F_RW, "Shape, width");
            p.text(Rect::new(x + fw, y, p.px(24.0), fh), ":", Font::Text, q, Align::Center);
            self.number(p, Rect::new(x + fw + p.px(24.0), y, fw, fh), F_RH, "Shape, height");
            y += fh + g;
        }
        self.number(p, Rect::new(x, y, fw, fh), F_W, "Width in pixels");
        p.text(Rect::new(x + fw, y, p.px(24.0), fh), "x", Font::Text, q, Align::Center);
        self.number(p, Rect::new(x + fw + p.px(24.0), y, fw, fh), F_H, "Height in pixels");
        y += fh + p.px(20.0);
        let film = self.filming();
        if !film {
        head(p, y, "Straighten");
        let nw = p.px(64.0);
        self.number(p, Rect::new(x + w - nw, y - p.px(4.0), nw, fh), F_ANGLE, "Angle in degrees");
        y += p.px(36.0);
        p.slider_mid(Rect::new(x, y, w, p.px(28.0)), Act::EdAngle, "Angle", ((angle + 45.0) / 90.0) as f32);
        y += p.px(36.0);
        p.button(Rect::new(x, y, w, fh), "Straighten automatically", Act::EdAuto(0), "", false, true);
        y += fh + p.px(20.0);
        head(p, y, "Perspective");
        y += p.px(26.0);
        let tilt = self.editor.as_ref().map_or((0.0, 0.0), |e| e.recipe.tilt);
        for (up, l, v) in [(true, "Up and down", tilt.1), (false, "Sideways", tilt.0)] {
            p.text(Rect::new(x, y, p.px(88.0), p.px(28.0)), l, Font::Text, t, Align::Left);
            p.slider_mid(Rect::new(x + p.px(96.0), y, w - p.px(96.0) - p.px(6.0), p.px(28.0)), Act::EdTilt(up), &format!("Perspective, {}", l.to_lowercase()), ((v + 100.0) / 200.0) as f32);
            y += p.px(32.0);
        }
        y += p.px(12.0);
        }
        head(p, y, "Turn and mirror");
        y += p.px(28.0);
        let b = ((w - 3.0 * g) / 4.0).floor();
        for (i, (code, a, n, k)) in [(0xE7AD, Act::EdTurn(false), "Rotate left", "Shift+R"), (0xE7AD, Act::EdTurn(true), "Rotate right", "R"), (0xE8AB, Act::EdFlip(false), "Mirror sideways", ""), (0xE8CB, Act::EdFlip(true), "Mirror upside down", "")].into_iter().enumerate() {
            let r = Rect::new(x + i as f32 * (b + g), y, b, fh);
            p.stroke(r, p.px(4.0), p.px(1.0).max(1.0), p.t.line);
            if i == 0 { p.mirrored(r, |p| p.icon(r, code, 16.0, t)); let s = p.add(Widget { r, act: a, role: Role::Button, name: n.into(), key: k, enabled: true, tip: true, on: false, value: 0.0 }); p.state(r, 4.0, s); } else { p.icon_button(r, code, a, n, k, false, true); }
        }
        y += fh + p.px(20.0);
        if !film {
        head(p, y, "Empty corners");
        y += p.px(28.0);
        let now = match fill { None => 0, Some([.., 0]) => 3, Some([0, 0, 0, _]) => 2, _ => 1 };
        for (i, l) in ["Cut off", "White", "Black", "Clear"].iter().enumerate() { p.choice(Rect::new(x + i as f32 * (cw + p.px(4.0)), y, cw, ch), l, Act::EdFill(i as u8), &format!("Empty corners: {l}"), now == i); }
        y += ch + p.px(20.0);
        }
        p.button(Rect::new(x, y, w, fh), "Reset", Act::EdReset, "", false, touched);
        y + fh
    }
    fn paint_light(&mut self, p: &mut Painter, x: f32, w: f32, mut y: f32) -> f32 {
        let (t, q, g) = (p.t.text, p.t.quiet, p.px(8.0));
        let Some(e) = &self.editor else { return y };
        let (v, more) = (e.recipe.adjust, e.more);
        let touched = v != [0.0; 14] || e.recipe.curves.iter().any(|c| !c.is_empty());
        let half = ((w - g) / 2.0).floor();
        let film = self.filming();
        // The automatic needs a still picture.
        let half = if film { -g } else { p.button(Rect::new(x, y, half, p.px(36.0)), "Auto", Act::EdAuto(1), "", false, true); half };
        p.button(Rect::new(x + half + g, y, if film { w } else { half }, p.px(36.0)), "Reset", Act::EdReset, "", false, touched);
        y += p.px(48.0);
        for i in [0usize, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 10, 12, 13] {
            if film && i >= SHARPNESS { continue; }
            let one = i == SHARPNESS || i == NOISE;
            let nw = p.px(48.0);
            let mine = e_field(&self.editor, F_ADJUST + i as u8);
            p.text(Rect::new(x, y, w - nw, p.px(24.0)), ADJUST[i], Font::Text, t, Align::Left);
            if mine { self.number(p, Rect::new(x + w - nw - p.px(8.0), y - p.px(6.0), nw + p.px(8.0), p.px(36.0)), F_ADJUST + i as u8, ADJUST[i]); } else {
                let r = Rect::new(x + w - nw, y, nw, p.px(24.0));
                let s = p.add(Widget { r, act: Act::Field(F_ADJUST + i as u8), role: Role::Edit, name: format!("{}, number", ADJUST[i]), key: "", enabled: true, tip: false, on: false, value: 0.0 });
                p.state(r, 4.0, s);
                p.text(Rect::new(r.x, r.y, r.w - p.px(4.0), r.h), &show(v[i] as f64, 0), Font::Text, if v[i] == 0.0 { q } else { t }, Align::Right);
            }
            let r = Rect::new(x, y + p.px(22.0), w, p.px(24.0));
            if one { p.slider(r, Act::EdSlide(i as u8), ADJUST[i], v[i] / 100.0); } else { p.slider_mid(r, Act::EdSlide(i as u8), ADJUST[i], (v[i] + 100.0) / 200.0); }
            y += p.px(54.0);
        }
        p.button(Rect::new(x, y, w, p.px(36.0)), if more { "Hide curves" } else { "Curves and histogram" }, Act::EdMore, "", false, true);
        y += p.px(44.0);
        if more { y = self.paint_curves(p, x, w, y); }
        y
    }
    fn paint_curves(&mut self, p: &mut Painter, x: f32, w: f32, mut y: f32) -> f32 {
        let Some(e) = &self.editor else { return y };
        let ch = e.channel;
        let cw = (w / 4.0).floor();
        for (i, l) in ["All", "Red", "Green", "Blue"].iter().enumerate() { p.choice(Rect::new(x + i as f32 * cw, y, cw - p.px(4.0), p.px(32.0)), l, Act::EdChannel(i as u8), &format!("Curve: {l}"), ch as usize == i); }
        y += p.px(40.0);
        let r = Rect::new(x, y, w, (w * 0.75).round());
        p.add(Widget { r, act: Act::EdCurve, role: Role::Slider, name: "Curve".into(), key: "", enabled: true, tip: false, on: false, value: 0.5 });
        p.fill(r, p.px(4.0), p.t.canvas);
        for i in 1..4 { let k = i as f32 / 4.0; p.fill(Rect::new((r.x + r.w * k).round(), r.y, 1.0, r.h), 0.0, p.t.line); p.fill(Rect::new(r.x, (r.y + r.h * k).round(), r.w, 1.0), 0.0, p.t.line); }
        if let Some((s, _)) = &e.shot {
            let h = &s.hist[ch as usize];
            let top = h[1..255].iter().copied().max().unwrap_or(1).max(1) as f32;
            let mut c = match ch { 1 => [0.9, 0.35, 0.35, 0.0], 2 => [0.35, 0.8, 0.4, 0.0], 3 => [0.4, 0.55, 0.95, 0.0], _ => p.t.quiet };
            c[3] = 0.45;
            let n = (r.w as usize).min(256);
            for i in 0..n { let a = i * 256 / n; let b = ((i + 1) * 256 / n).max(a + 1); let v = h[a..b].iter().copied().max().unwrap_or(0) as f32 / top; let bh = (v.sqrt().min(1.0) * r.h).round(); p.fill(Rect::new(r.x + r.w * i as f32 / n as f32, r.bottom() - bh, r.w / n as f32 + 0.5, bh), 0.0, c); }
        }
        let pts = &e.recipe.curves[ch as usize];
        let at = |a: f32, b: f32| (r.x + a * r.w, r.bottom() - b * r.h);
        let mut last = at(0.0, recipe::curve(pts, 0.0));
        for i in 1..=64 { let a = i as f32 / 64.0; let q = at(a, recipe::curve(pts, a)); p.segment(last, q, p.px(1.5), p.t.text); last = q; }
        for (i, q) in pts.iter().enumerate() { let c = at(q.0, q.1); p.circle(c, p.px(if e.point == Some(i) { 6.0 } else { 4.5 }), p.t.accent); }
        y += r.h + p.px(6.0);
        p.wrapped(Rect::new(x, y, w, p.px(36.0)), "Click to add a point. Drag it out of the box to remove it.", Font::Small, p.t.quiet, Align::Left);
        y + p.px(36.0)
    }
    /// The mouse in the curve box.
    pub(super) fn ed_curve(&mut self, p: (f64, f64), down: bool, up: bool) {
        let Some(r) = self.ui.find(&Act::EdCurve).map(|w| w.r) else { return };
        let Some(e) = &mut self.editor else { return };
        let full = r.w * 0.75;
        // The box can be cut off by the edge of the panel, its width tells its real height.
        let (bottom, ch) = (if r.h < full - 1.0 && r.y <= p.1 as f32 { r.y + r.h.max(1.0) } else { r.bottom() }, e.channel as usize);
        let (x, y) = (((p.0 as f32 - r.x) / r.w).clamp(0.0, 1.0), (bottom - p.1 as f32) / full);
        if up { e.point = None; e.doing = None; return; }
        let mut v = e.recipe.curves[ch].clone();
        if v.is_empty() { v = vec![(0.0, 0.0), (1.0, 1.0)]; }
        if down {
            e.doing = None;
            let near = v.iter().position(|q| ((q.0 - x) * r.w).abs() < self.scale * 12.0 && ((q.1 - y) * full).abs() < self.scale * 16.0);
            e.point = Some(near.unwrap_or_else(|| { let i = v.partition_point(|q| q.0 < x); v.insert(i, (x, y.clamp(0.0, 1.0))); i }));
        }
        let Some(i) = e.point.filter(|i| *i < v.len()) else { return };
        let ends = i == 0 || i == v.len() - 1;
        if !ends && !(-0.15..=1.15).contains(&y) { v.remove(i); e.point = None; } else {
            let (a, b) = (if i == 0 { 0.0 } else { v[i - 1].0 + 0.01 }, if i + 1 == v.len() { 1.0 } else { v[i + 1].0 - 0.01 });
            v[i] = (x.clamp(a, b.max(a)), y.clamp(0.0, 1.0));
        }
        if v == [(0.0, 0.0), (1.0, 1.0)] && !down { v.clear(); }
        self.change(&Act::EdCurve, |r, _, _| r.curves[ch] = v);
    }
    pub(super) fn ed_wheel(&mut self, d: f64, p: (f64, f64)) -> bool {
        let w = self.gfx.size.0 as f32 - self.editor_w();
        let by = (-d / 120.0) as f32 * self.px(60.0);
        let Some(e) = &mut self.editor else { return false };
        if e.asking { return true; }
        if (p.0 as f32) < w && e.film.as_ref().is_some_and(|f| f.audio) { if let Some(m) = &mut self.media { m.wview.wheel(d, (p.0, 0.0)); } self.dirty = true; return true; }
        if (p.0 as f32) < w && e.film.is_some() { return true; }
        if (p.0 as f32) < w { return false; }
        e.scroll = (e.scroll + by).clamp(0.0, e.room);
        self.dirty = true;
        true
    }
    pub(super) fn ed_compare(&mut self) { if let Some(e) = &mut self.editor { e.compare = true; self.dirty = true; } }
    pub(super) fn paint_ed_question(&mut self, p: &mut Painter, w: f32, h: f32) {
        p.alpha = 1.0;
        p.fill(Rect::new(0.0, 0.0, w, h), 0.0, [0.0, 0.0, 0.0, 0.4]);
        p.ui.floor = p.ui.list.len();
        let bw = p.px(440.0).min(w - p.px(32.0));
        let r = Rect::new(((w - bw) / 2.0).round(), ((h - p.px(168.0)) / 2.0).round(), bw, p.px(168.0));
        p.panel(r, 8.0);
        p.label(r, "Save your changes?");
        let (x, iw) = (r.x + p.px(24.0), bw - p.px(48.0));
        p.text(Rect::new(x, r.y + p.px(24.0), iw, p.px(28.0)), "Save your changes?", Font::Title, p.t.text, Align::Left);
        p.text(Rect::new(x, r.y + p.px(58.0), iw, p.px(24.0)), "The original file is untouched.", Font::Text, p.t.quiet, Align::Left);
        let (g, y) = (p.px(8.0), r.bottom() - p.px(60.0));
        let b = ((iw - 2.0 * g) / 3.0).floor();
        p.button(Rect::new(x, y, b, p.px(36.0)), "Discard", Act::EdDiscard, "", false, true);
        p.button(Rect::new(x + b + g, y, b, p.px(36.0)), "Keep editing", Act::EdKeep, "", false, true);
        p.button(Rect::new(x + 2.0 * (b + g), y, b, p.px(36.0)), "Save a copy", Act::EdSave, "", true, true);
    }
    pub(super) fn ed_json(&self) -> serde_json::Value {
        let Some(e) = &self.editor else { return serde_json::Value::Null };
        let f = self.frame_rect().unwrap_or_default();
        serde_json::json!({ "ready": e.src.is_some() && e.shot.is_some() || e.film.is_some(), "film": self.film_json(), "recipe": e.recipe, "tool": e.tool, "frame": [f.x, f.y, f.w, f.h], "size": self.result_size(), "past": e.past.len(), "future": e.future.len(), "asking": e.asking, "saving": e.saving.is_some(), "ms": e.ms, "shot": e.shot.as_ref().map(|s| (s.0.want.quick, s.0.want.recipe == e.recipe && s.0.want.zoom == self.view.zoom && s.0.want.before == e.compare)), "field": e.field.as_ref().map(|f| f.text()), "ratio": e.ratio, "sel": e.hand.sel, "typing": e.hand.typing.is_some(), "from": e.hand.from, "looks": e.looks.as_ref().map_or(0, |l| l.2.len()), "handles": self.handles().iter().map(|h| h.0).collect::<Vec<_>>() })
    }
}
fn e_field(e: &Option<Box<Editor>>, i: u8) -> bool { e.as_ref().and_then(|e| e.field.as_ref()).is_some_and(|f| f.act == Act::Field(i)) }

/// The new frame after dragging one of its parts by (dx, dy).
#[allow(clippy::too_many_arguments)]
fn drag(r: &Recipe, w: f64, h: f64, part: Part, c: Crop, dx: f64, dy: f64, q: Option<f64>, small: f64) -> Crop {
    let (mut x0, mut y0, mut x1, mut y1) = (c.x - c.w / 2.0, c.y - c.h / 2.0, c.x + c.w / 2.0, c.y + c.h / 2.0);
    let k = canvas(r, w, h);
    let wall = [k[0], k[1], k[0] + k[2], k[1] + k[3]];
    let straight = r.square() || r.fill.is_some();
    let small = small.min(c.w).min(c.h);
    match part {
        Part::Move => {
            let (mut dx, mut dy) = (dx, dy);
            if straight { dx = dx.clamp((wall[0] - x0).min(0.0), (wall[2] - x1).max(0.0)); dy = dy.clamp((wall[1] - y0).min(0.0), (wall[3] - y1).max(0.0)); }
            let to = |k: f64| Crop { x: c.x + dx * k, y: c.y + dy * k, ..c };
            return settle(r, w, h, straight, to);
        }
        Part::Corner(right, low) => { if right { x1 = (x1 + dx).max(x0 + small) } else { x0 = (x0 + dx).min(x1 - small) } if low { y1 = (y1 + dy).max(y0 + small) } else { y0 = (y0 + dy).min(y1 - small) } }
        Part::Side(true, right) => if right { x1 = (x1 + dx).max(x0 + small) } else { x0 = (x0 + dx).min(x1 - small) },
        Part::Side(false, low) => if low { y1 = (y1 + dy).max(y0 + small) } else { y0 = (y0 + dy).min(y1 - small) },
    }
    if straight { (x0, y0, x1, y1) = (x0.max(wall[0]), y0.max(wall[1]), x1.min(wall[2]), y1.min(wall[3])); }
    if let Some(q) = q {
        let (nw, nh) = (x1 - x0, y1 - y0);
        match part {
            Part::Corner(right, low) => {
                // The larger wish counts, inside the walls.
                let (mut a, mut b) = if nw / nh > q { (nw, nw / q) } else { (nh * q, nh) };
                if straight { let (mw, mh) = (if right { wall[2] - x0 } else { x1 - wall[0] }, if low { wall[3] - y0 } else { y1 - wall[1] }); let s = (mw / a).min(mh / b).min(1.0); (a, b) = (a * s, b * s); }
                if right { x1 = x0 + a } else { x0 = x1 - a }
                if low { y1 = y0 + b } else { y0 = y1 - b }
            }
            Part::Side(wide, _) => {
                let (mut a, mut b) = if wide { (nw, nw / q) } else { (nh * q, nh) };
                let (mx, my) = (c.x, c.y);
                if straight { let s = if wide { (2.0 * (my - wall[1]).min(wall[3] - my) / b).min(1.0) } else { (2.0 * (mx - wall[0]).min(wall[2] - mx) / a).min(1.0) }; (a, b) = (a * s, b * s); }
                match part { Part::Side(true, right) => { if right { x1 = x0 + a } else { x0 = x1 - a } (y0, y1) = (my - b / 2.0, my + b / 2.0); } Part::Side(false, low) => { if low { y1 = y0 + b } else { y0 = y1 - b } (x0, x1) = (mx - a / 2.0, mx + a / 2.0); } _ => {} }
            }
            Part::Move => {}
        }
    }
    let n = [x0, y0, x1, y1];
    let o = [c.x - c.w / 2.0, c.y - c.h / 2.0, c.x + c.w / 2.0, c.y + c.h / 2.0];
    settle(r, w, h, straight, |k| { let v = [0, 1, 2, 3].map(|i| o[i] + (n[i] - o[i]) * k); Crop { x: (v[0] + v[2]) / 2.0, y: (v[1] + v[3]) / 2.0, w: v[2] - v[0], h: v[3] - v[1] } })
}
/// As far as possible towards the wish without leaving a turned picture.
fn settle(r: &Recipe, w: f64, h: f64, straight: bool, to: impl Fn(f64) -> Crop) -> Crop {
    if straight || r.covered(w, h, &to(1.0)) { return to(1.0); }
    let (mut a, mut b) = (0.0, 1.0);
    for _ in 0..30 { let m = (a + b) / 2.0; if r.covered(w, h, &to(m)) { a = m } else { b = m } }
    to(a)
}

/// Another path can lead to the open file. Asks the drive, so never on the window thread.
fn true_name(t: PathBuf, own: Option<PathBuf>) -> PathBuf { match own { Some(o) if t.file_name() == o.file_name() && turnfile::one_file(&t, &o) => o, _ => t } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frames_stay_inside_and_keep_their_shape() {
        let parts = [Part::Move, Part::Corner(true, true), Part::Corner(false, false), Part::Corner(true, false), Part::Side(true, true), Part::Side(true, false), Part::Side(false, true), Part::Side(false, false)];
        for angle in [0.0, 8.0, -30.0] {
            for q in [None, Some(1.0), Some(16.0 / 9.0), Some(0.5)] {
                let mut r = Recipe { angle, ..Default::default() };
                let s = r.crop(4000.0, 3000.0);
                if let Some(q) = q { r.crop = Some(Crop { w: 900.0 * q, h: 900.0, x: 50.0, y: -20.0 }); } else { r.crop = Some(Crop { w: s.w * 0.6, h: s.h * 0.5, x: 30.0, y: 40.0 }); }
                let c = r.crop(4000.0, 3000.0);
                for part in parts { for dx in [-9000.0, -333.0, 0.0, 250.0, 9000.0] { for dy in [-9000.0, -100.0, 0.0, 777.0, 9000.0] {
                    let n = drag(&r, 4000.0, 3000.0, part, c, dx, dy, q, 20.0);
                    assert!(n.w >= 5.0 && n.h >= 5.0, "{n:?}");
                    assert!(r.covered(4000.0, 3000.0, &n), "{angle} {q:?} {dx} {dy} {n:?}");
                    if part == Part::Move { assert!((n.w - c.w).abs() < 1e-6 && (n.h - c.h).abs() < 1e-6); }
                    else if let Some(q) = q { assert!((n.w / n.h - q).abs() < 0.02, "{q} {n:?}"); }
                } } }
            }
        }
    }
}
