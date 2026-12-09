//! Clearpane Redshift: "What is this?" for astronomy pictures with AVM tags. Design: DesignDocuments/SDD Clearpane Redshift.md.
use super::*;
use cp_core::sky::cat::{enc, Ask, ALL};
use cp_core::sky::ident::{decide, Answer, How};
use cp_core::sky::net::{self, Got};
use cp_core::sky::{avm::Avm, place, wcs, words, Sky};
use std::time::Duration;
use crate::ui::Color;
use super::panels::INFO_W;

#[derive(Default)]
pub enum Tags { #[default] Unknown, Reading, None, Bad(String), Found }
#[derive(Default)]
pub enum Placing { #[default] Waiting, Busy, Ready(Sky, Option<(f64, String)>), Failed(String) }

pub struct Question {
    pub x: usize, pub y: usize, pub off: usize, pub at: Option<(f64, f64)>, pub pixel: f64, pub got: Vec<(Ask, Got)>, pub answer: Option<Answer>,
    /// where the answer and each nearby object lie in the file's stored pixels (None: outside it); turned to the picture as shown only when used, so turning the picture keeps them right
    pub main_spot: Option<(f64, f64)>, pub spots: Vec<Option<(f64, f64)>>,
    /// the nearby object shown instead of the answer, and the view to go back to
    pub focus: Option<usize>, pub back: Option<(f64, (f64, f64))>,
    /// a ring that marks a spot for a moment: where (stored pixels), since when
    pub ring: Option<((f64, f64), f64)>,
}
impl Question { fn new(x: usize, y: usize, off: usize) -> Question { Question { x, y, off, at: None, pixel: 0.0, got: vec![], answer: None, main_spot: None, spots: vec![], focus: None, back: None, ring: None } } }
/// Catalogues the first answer does not wait for.
const LATE: [Ask; 2] = [Ask::Gaia, Ask::Simbad];
/// How long the ring stays, and when it starts to fade.
const RING: (f64, f64) = (2.6, 1.4);

#[derive(Default)]
pub struct Skies {
    /// the shown file everything here belongs to
    pub file: Option<PathBuf>,
    /// grows with every new file and every new question; late answers to old ones are dropped
    pub gen: u64,
    pub tags: Tags,
    pub placing: Placing,
    pub open: bool,
    pub q: Option<Question>,
    /// number of the placing run whose answer is wanted
    place_n: u64,
    scroll: f32,
    room: f32,
}

/// Places found before, by path, length and change time, so a cut-out is matched only once.
fn places_file() -> PathBuf { crate::settings::dir().join("sky").join("places.json") }
fn place_key(p: &Path) -> Option<String> { let m = std::fs::metadata(p).ok()?; let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs(); Some(format!("{}|{}|{t}", p.display(), m.len())) }
type Places = HashMap<String, (Sky, f64, String)>;
fn load_places() -> Places { std::fs::read(places_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
fn save_place(k: String, v: (Sky, f64, String)) {
    let mut all = load_places();
    if all.len() > 500 { all.clear(); }
    all.insert(k, v);
    if let Ok(b) = serde_json::to_vec(&all) { let _ = std::fs::create_dir_all(places_file().parent().unwrap()); let _ = crate::settings::write("sky/places.json", &b); }
}
fn sec(v: f64) -> String { if v < 1.0 { format!("{v:.2}\u{2033}") } else if v < 10.0 { format!("{v:.1}\u{2033}") } else if v < 120.0 { format!("{v:.0}\u{2033}") } else { format!("{:.1}\u{2032}", v / 60.0) } }

impl App {
    pub(super) fn sky_on(&self) -> bool { self.sky.open && !self.editing() && self.cur.is_some() && self.panels.show_at.is_none() }
    pub(super) fn has_sky(&self) -> bool { matches!(self.sky.tags, Tags::Found) && self.sky.file == self.shown }

    /// Reads the tags of each newly shown picture, in the background.
    pub(super) fn sky_tick(&mut self) {
        if self.sky.q.as_ref().and_then(|q| q.ring).is_some_and(|r| self.now() - r.1 < RING.0 + 0.1) { self.dirty = true; }
        if self.sky.file == self.shown { return; }
        self.sky.file = self.shown.clone();
        self.sky.gen += 1;
        (self.sky.tags, self.sky.placing, self.sky.q, self.sky.scroll) = (Tags::Unknown, Placing::Waiting, None, 0.0);
        self.dirty = true;
        let Some(p) = self.shown.clone() else { return };
        if self.shown_item().is_none_or(|i| i.opened.is_none()) { self.sky.tags = Tags::None; return; }
        self.sky.tags = Tags::Reading;
        let (i, w) = (self.inbox.clone(), self.wake);
        std::thread::Builder::new().name("sky tags".into()).spawn(move || { let r = cp_core::sky::avm::read(&p); App::send(&i, w, Msg::SkyTags(p, r)); }).ok();
    }
    pub(super) fn sky_tags(&mut self, p: PathBuf, r: std::result::Result<Option<Avm>, String>) {
        if self.sky.file.as_ref() != Some(&p) { return; }
        self.dirty = true;
        let a = match r { Ok(Some(a)) => a, Ok(None) => { self.sky.tags = Tags::None; return; } Err(e) => { self.sky.tags = Tags::Bad(e); return; } };
        self.sky.tags = Tags::Found;
        let Some(o) = self.shown_item().and_then(|i| i.opened.clone()) else { return };
        self.sky.place_n += 1;
        if let Some(s) = Sky::direct(&a, o.doc.w, o.doc.h) { self.sky_placed(p, self.sky.place_n, Ok((s, None))); return; }
        self.sky.placing = Placing::Busy;
        let (i, w, g) = (self.inbox.clone(), self.wake, self.sky.place_n);
        std::thread::Builder::new().name("sky place".into()).spawn(move || {
            if let Some((s, score, from)) = place_key(&p).and_then(|k| load_places().remove(&k)) { App::send(&i, w, Msg::SkyPlaced(p, g, Ok((s, Some((score, from)))))); return; }
            let r = place::locate(&p, &o, &a, Duration::from_secs(1800)).map(|(s, score, sib)| {
                let from = sib.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if let Some(k) = place_key(&p) { save_place(k, (s.clone(), score, from.clone())); }
                (s, Some((score, from)))
            });
            App::send(&i, w, Msg::SkyPlaced(p, g, r));
        }).ok();
    }
    pub(super) fn sky_placed(&mut self, p: PathBuf, gen: u64, r: std::result::Result<(Sky, Option<(f64, String)>), String>) {
        if self.sky.file.as_ref() != Some(&p) || gen != self.sky.place_n { return; }
        self.sky.placing = match r { Ok((s, how)) => Placing::Ready(s, how), Err(e) => Placing::Failed(e) };
        self.dirty = true;
        if self.sky.q.as_ref().is_some_and(|q| q.at.is_none()) { self.sky_ask(); }
    }

    /// "What is this?" at the spot of the last right click (or under the pointer for the W key).
    pub(super) fn what_is(&mut self) {
        let Some(s) = self.spot.as_ref().map(|s| (s.x, s.y, s.off)) else { self.say("Point at the picture first", None, 3.0); return };
        if self.shown != self.sky.file { self.sky_tick(); }
        self.sky.open = true;
        self.sky.scroll = 0.0;
        self.sky.q = Some(Question::new(s.0, s.1, s.2));
        self.sky_ask();
        self.dirty = true;
    }
    fn sky_ask(&mut self) {
        let Placing::Ready(sky, _) = &self.sky.placing else { return };
        let Some(it) = self.shown_item() else { return };
        let Some(o) = it.opened.clone() else { return };
        let ori = it.orientation;
        let Some(q) = self.sky.q.as_mut() else { return };
        let (dw, dh) = if ori >= 5 { (o.doc.h, o.doc.w) } else { (o.doc.w, o.doc.h) };
        let (sx, sy) = cp_core::orient::source(ori, o.doc.w, o.doc.h, q.x.min(dw - 1), q.y.min(dh - 1));
        let (ra, de) = sky.radec(sx as f64 + 0.5, sy as f64 + 0.5);
        (q.at, q.pixel, q.got, q.answer, q.focus, q.spots, q.main_spot) = (Some((ra, de)), sky.pixel(), vec![], None, None, vec![], None);
        self.sky.gen += 1;
        let cache = Arc::new(net::default_cache(&crate::settings::dir()));
        for a in ALL {
            let (i, w, g, c) = (self.inbox.clone(), self.wake, self.sky.gen, cache.clone());
            std::thread::Builder::new().name(format!("sky {}", a.key())).spawn(move || { let got = net::fetch(a, ra, de, Some(&c), Duration::from_secs(if a == Ask::Simbad { 45 } else { 25 })); App::send(&i, w, Msg::SkyRows(g, a, got)); }).ok();
        }
    }
    pub(super) fn sky_rows(&mut self, gen: u64, a: Ask, got: Got) {
        if gen != self.sky.gen { return; }
        let Some(q) = self.sky.q.as_mut() else { return };
        q.got.push((a, got));
        // The answer waits for NED and VizieR. Gaia (slow, only faint stars) and SIMBAD (its mirror can take half a minute) improve it when they come.
        if ALL.iter().filter(|a| !LATE.contains(a)).all(|a| q.got.iter().any(|g| g.0 == *a)) && q.got.iter().any(|g| g.1.rows.is_ok()) {
            let rows: Vec<_> = q.got.iter().filter_map(|g| g.1.rows.as_ref().ok()).flatten().cloned().collect();
            let (ra, de) = q.at.unwrap_or_default();
            // The shown nearby object is found again by its place: a late catalogue can add names and change its order.
            let focused = q.focus.and_then(|f| q.answer.as_ref()?.near.get(f)).map(|o| (o.ra, o.dec));
            q.answer = Some(decide(ra, de, &rows, q.pixel, q.off as f64));
            let a = q.answer.as_ref().unwrap();
            q.focus = focused.and_then(|(r, d)| a.near.iter().position(|o| wcs::sep(o.ra, o.dec, r, d) < 1.5));
            let (main, near): (Option<(f64, f64)>, Vec<(f64, f64)>) = (a.main.as_ref().map(|m| (m.0.ra, m.0.dec)), a.near.iter().map(|o| (o.ra, o.dec)).collect());
            let main_spot = main.and_then(|(r, d)| self.sky_spot(r, d));
            let spots = near.into_iter().map(|(r, d)| self.sky_spot(r, d)).collect();
            if let Some(q) = self.sky.q.as_mut() { (q.main_spot, q.spots) = (main_spot, spots); }
        }
        self.dirty = true;
    }
    /// Where a place in the sky lies in the file's stored pixels, or None when it is outside the picture.
    fn sky_spot(&self, ra: f64, de: f64) -> Option<(f64, f64)> {
        let Placing::Ready(sky, _) = &self.sky.placing else { return None };
        let o = self.shown_item()?.opened.as_ref()?;
        let (x, y) = sky.pixel_of(ra, de)?;
        (x >= 0.0 && y >= 0.0 && x < o.doc.w as f64 && y < o.doc.h as f64).then_some((x, y))
    }
    /// Stored pixels to the picture as it is shown now (turned), and back.
    fn sky_shown(&self, s: (f64, f64)) -> Option<(f64, f64)> {
        let it = self.shown_item()?;
        let o = it.opened.as_ref()?;
        let (x, y) = cp_core::orient::shown(it.orientation, o.doc.w, o.doc.h, (s.0 as usize).min(o.doc.w - 1), (s.1 as usize).min(o.doc.h - 1));
        Some((x as f64 + 0.5, y as f64 + 0.5))
    }
    fn sky_stored(&self, d: (usize, usize)) -> Option<(f64, f64)> {
        let it = self.shown_item()?;
        let o = it.opened.as_ref()?;
        let (dw, dh) = if it.orientation >= 5 { (o.doc.h, o.doc.w) } else { (o.doc.w, o.doc.h) };
        let (x, y) = cp_core::orient::source(it.orientation, o.doc.w, o.doc.h, d.0.min(dw - 1), d.1.min(dh - 1));
        Some((x as f64 + 0.5, y as f64 + 0.5))
    }
    /// Shows a nearby object on the picture: glides there, zooms in when it would be too small to see, rings it.
    fn sky_go(&mut self, i: usize) {
        let now = self.now();
        let Some(spot) = self.sky.q.as_ref().and_then(|q| q.spots.get(i).copied()) else { return };
        let Some(spot) = spot else { self.say("Outside this picture", None, 3.0); return };
        let Some(to) = self.sky_shown(spot) else { return };
        let here = (self.view.target, self.view.to_img(self.view.center()));
        let Some(q) = self.sky.q.as_mut() else { return };
        if q.back.is_none() { q.back = Some(here); }
        (q.focus, q.ring) = (Some(i), Some((spot, now)));
        self.sky.scroll = 0.0;
        // At less than a quarter, one screen pixel covers several stars.
        let z = self.view.target.max(0.5);
        self.view.fly_to(self.beside_panel(to, z), z);
    }
    /// In a narrow window the panel lies over the picture: the view centre that puts `at` in the middle of what is still visible.
    fn beside_panel(&self, at: (f64, f64), z: f64) -> (f64, f64) {
        let full = self.gfx.size.0 as f32;
        let cover = if self.sky_on() && self.free_w() >= full { self.px(INFO_W).min(full) as f64 } else { 0.0 };
        (at.0 + cover / 2.0 / z, at.1)
    }
    fn sky_back(&mut self) {
        let now = self.now();
        let Some((main, click)) = self.sky.q.as_ref().map(|q| (q.main_spot, (q.x, q.y))) else { return };
        let at = main.or_else(|| self.sky_stored(click));
        let Some(q) = self.sky.q.as_mut() else { return };
        q.focus = None;
        q.ring = at.map(|a| (a, now));
        if let Some((z, c)) = q.back.take() { self.view.fly_to(c, z); }
        self.sky.scroll = 0.0;
    }
    /// The ring after a jump, fading out, and a faint one under a nearby row the pointer rests on.
    pub(super) fn paint_sky_rings(&mut self, p: &mut Painter) {
        if !self.sky_on() || self.sky.file != self.shown { return; }
        let Some(q) = &self.sky.q else { return };
        let now = self.now();
        let ring = |p: &mut Painter, at: (f64, f64), a: f32, wide: f32| {
            let Some(at) = self.sky_shown(at) else { return };
            let (x, y) = self.view.to_screen(at);
            let r = p.px(18.0);
            let b = Rect::new(x as f32 - r, y as f32 - r, 2.0 * r, 2.0 * r);
            let dark = [0.0, 0.0, 0.0, 0.55 * a];
            p.stroke(b, r, p.px(wide + 2.0), dark);
            let mut c = p.t.accent;
            c[3] *= a;
            p.stroke(b, r, p.px(wide), c);
        };
        // The ring belongs to the picture, not to the controls that fade when the mouse rests.
        let keep = std::mem::replace(&mut p.alpha, 1.0);
        if let Some((at, t)) = q.ring { let age = now - t; if age < RING.0 { ring(p, at, (1.0 - ((age - RING.1) / (RING.0 - RING.1)).max(0.0)) as f32, 2.0); } }
        if let Some(Act::SkyGo(i)) = &self.ui.hot { if let Some(Some(at)) = q.spots.get(*i as usize) { ring(p, *at, 0.5, 1.5); } }
        p.alpha = keep;
    }
    /// Every catalogue that matters has answered, and all of them with an error.
    fn sky_failed(&self) -> bool { self.sky.q.as_ref().is_some_and(|q| ALL.iter().filter(|a| !LATE.contains(a)).all(|a| q.got.iter().any(|g| g.0 == *a)) && q.got.iter().all(|g| g.1.rows.is_err())) }
    pub(super) fn sky_act(&mut self, a: Act) {
        match a {
            Act::SkyClose => { self.sky.open = false; }
            Act::SkyGo(i) => self.sky_go(i as usize),
            Act::SkyBack => self.sky_back(),
            Act::SkyRetry => { if let Some(q) = self.sky.q.as_mut() { q.at = None; } self.sky_ask(); }
            Act::SkyLink(i) => {
                let Some(q) = &self.sky.q else { return };
                let Some((ra, de)) = q.at else { return };
                let shown = q.answer.as_ref().and_then(|a| match q.focus { Some(f) => a.near.get(f), None => a.main.as_ref().map(|m| &m.0) });
                let name = shown.map(|o| o.id().to_string());
                let (ra, de) = shown.map_or((ra, de), |o| (o.ra, o.dec));
                let url = match (i, name) {
                    (0, Some(_)) => format!("https://ned.ipac.caltech.edu/conesearch?search_type=Near%20Position%20Search&coordinates={}&radius=0.1", enc(&format!("{ra:.6}d {de:+.6}d"))),
                    (0, None) => format!("https://ned.ipac.caltech.edu/conesearch?search_type=Near%20Position%20Search&coordinates={}&radius=0.5", enc(&format!("{ra:.6}d {de:+.6}d"))),
                    (_, Some(n)) => format!("https://simbad.cfa.harvard.edu/simbad/sim-id?Ident={}", enc(&n)),
                    (_, None) => format!("https://simbad.cfa.harvard.edu/simbad/sim-coo?Coord={}&Radius=30&Radius.unit=arcsec", enc(&format!("{ra:.6} {de:+.6}"))),
                };
                shellops::open_url(&url);
            }
            _ => {}
        }
        self.dirty = true;
    }
    /// The words that go into the panel, also used by the screen reader and the tests.
    pub(super) fn sky_words(&self) -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = vec![];
        let Some(q) = &self.sky.q else { return v };
        let Some(a) = &q.answer else { return v };
        let plain = |v: &mut Vec<(String, String)>, o: &cp_core::sky::ident::Obj| {
            v.push(("What".into(), o.kind()));
            if let Some(d) = words::distance(o.z, o.plx, o.star()) { v.push(("Distance".into(), d)); }
            if let Some((m, b)) = &o.mag { v.push(("Brightness".into(), words::brightness(*m, b))); }
        };
        if let Some(o) = q.focus.and_then(|f| a.near.get(f)) {
            plain(&mut v, o);
            let from = a.main.as_ref().map(|m| (m.0.name().to_string(), wcs::sep(m.0.ra, m.0.dec, o.ra, o.dec))).unwrap_or(("where you clicked".into(), o.sep));
            v.push(("Where".into(), format!("{} from {}", sec(from.1), from.0)));
            return v;
        }
        match &a.main {
            Some((o, how)) => {
                plain(&mut v, o);
                v.push(("How sure".into(), match how {
                    How::Star | How::Point => format!("Its catalogued position is {} from where you clicked; one pixel here is {}.", sec(o.sep), sec(q.pixel)),
                    How::Inside => format!("You clicked inside its catalogued outline, {} from its centre. Nothing smaller is listed within {}.", sec(o.sep), sec(a.radius)),
                    How::Faint => format!("Only Gaia lists something here, {} away. What it is is not known.", sec(o.sep)),
                }));
            }
            None => {
                let mut asked: Vec<&str> = vec![];
                for g in q.got.iter().filter(|g| g.1.rows.is_ok()) { if !asked.contains(&g.0.name()) { asked.push(g.0.name()); } }
                let list = match asked.len() { 0 => String::new(), 1 => asked[0].to_string(), n => format!("{} or {}", asked[..n - 1].join(", "), asked[n - 1]) };
                v.push(("Answer".into(), format!("Nothing is catalogued within {} of this spot in {list}.", sec(a.radius))));
                if let Some(i) = &a.inside { v.push(("Guess".into(), format!("Probably part of {}: the spot lies within its reach. This is a guess, not a catalogue answer.", i.trim_start_matches("Inside ").trim_start_matches("In the outskirts of ")))); }
            }
        }
        if let (Some(i), Some(_)) = (&a.inside, &a.main) { v.push(("Where".into(), i.clone())); }
        v
    }
    pub(super) fn sky_json(&self) -> serde_json::Value {
        let tags = match &self.sky.tags { Tags::Unknown => "unknown".to_string(), Tags::Reading => "reading".into(), Tags::None => "none".into(), Tags::Bad(e) => format!("bad: {e}"), Tags::Found => "found".into() };
        let placing = match &self.sky.placing { Placing::Waiting => serde_json::json!("waiting"), Placing::Busy => serde_json::json!("busy"), Placing::Failed(e) => serde_json::json!({ "failed": e }), Placing::Ready(s, h) => serde_json::json!({ "k": s.place.k, "ox": s.place.ox, "oy": s.place.oy, "pixel": s.pixel(), "score": h.as_ref().map(|h| h.0), "from": h.as_ref().map(|h| h.1.clone()) }) };
        let q = self.sky.q.as_ref().map(|q| serde_json::json!({
            "x": q.x, "y": q.y, "at": q.at, "got": q.got.iter().map(|g| serde_json::json!({ "ask": g.0.key(), "cached": g.1.cached, "from": g.1.from, "rows": g.1.rows.as_ref().map(|r| r.len()).ok(), "error": g.1.rows.as_ref().err() })).collect::<Vec<_>>(),
            "answer": q.answer.as_ref().map(|a| serde_json::json!({ "main": a.main.as_ref().map(|m| serde_json::json!({ "names": m.0.names, "kind": m.0.kind(), "sep": m.0.sep, "how": format!("{:?}", m.1) })), "inside": a.inside, "near": a.near.iter().map(|o| o.name().to_string()).collect::<Vec<_>>() })),
            "words": self.sky_words(),
            "focus": q.focus.and_then(|f| q.answer.as_ref()?.near.get(f)).map(|o| o.name().to_string()),
            "spots": q.spots.iter().map(|s| s.and_then(|s| self.sky_shown(s))).collect::<Vec<_>>(), "main_spot": q.main_spot.and_then(|s| self.sky_shown(s)),
            "view": [self.view.target, self.view.to_img(self.view.center()).0, self.view.to_img(self.view.center()).1],
        }));
        serde_json::json!({ "open": self.sky_on(), "file": self.sky.file, "tags": tags, "placing": placing, "question": q })
    }
    pub(super) fn sky_scroll(&mut self, by: f32) { self.sky.scroll = (self.sky.scroll + by).clamp(0.0, self.sky.room); self.dirty = true; }

    // ---------------------------------------------------------------- the panel

    pub(super) fn paint_sky(&mut self, p: &mut Painter, w: f32, h: f32) {
        let iw = p.px(INFO_W).min(w);
        let r = Rect::new(w - iw, 0.0, iw, h);
        let keep = std::mem::replace(&mut p.alpha, 1.0);
        p.fill(r, 0.0, p.t.panel);
        p.line_v(r.x, 0.0, h);
        p.label(Rect::new(r.x, p.px(44.0), r.w, h), "What is this?");
        let pad = p.px(20.0);
        let (x, tw) = (r.x + pad, iw - 2.0 * pad);
        let (t, q_) = (p.t.text, p.t.quiet);
        let top = p.px(44.0);
        p.clip(Rect::new(r.x, top, r.w, h - top));
        let mut y = top + p.px(12.0) - self.sky.scroll;
        let y0 = y;
        let b = p.px(32.0);
        p.text(Rect::new(x, y, tw - b, p.px(20.0)), "What is this?", Font::Head, t, Align::Left);
        p.icon_button(Rect::new(x + tw - b + p.px(10.0), y - p.px(6.0), b, b), icon::CLOSE, Act::SkyClose, "Close", "", false, true);
        y += p.px(32.0);
        let para = |p: &mut Painter, y: &mut f32, s: &str, f: Font, c: Color| { let hh = p.measure_in(s, f, tw).1.max(p.px(16.0)); p.wrapped(Rect::new(x, *y, tw, hh), s, f, c, Align::Left); p.label(Rect::new(x, *y, tw, hh), s); *y += hh + p.px(8.0); };
        let skeleton = |p: &mut Painter, y: &mut f32, rows: &[f32]| { for k in rows { p.fill(Rect::new(x, *y, tw * k, p.px(14.0)), p.px(3.0), p.t.line); *y += p.px(24.0); } };
        let state = match (&self.sky.tags, &self.sky.placing) {
            (Tags::Unknown | Tags::Reading, _) => { skeleton(p, &mut y, &[0.7, 0.9, 0.5]); None }
            (Tags::None, _) => Some("This picture has no sky directions (AVM tags), so Clearpane cannot tell what is in it. Pictures from NASA, ESA and other observatories usually have them.".to_string()),
            (Tags::Bad(e), _) => Some(e.clone()),
            (Tags::Found, Placing::Busy | Placing::Waiting) => { para(p, &mut y, "This picture is cut from a larger one. Finding where it sits, from the full-size copy in the same folder. This waits until the picture has loaded.", Font::Text, q_); skeleton(p, &mut y, &[0.8, 0.6]); None }
            (Tags::Found, Placing::Failed(e)) => Some(e.clone()),
            (Tags::Found, Placing::Ready(..)) => None,
        };
        if let Some(s) = state { para(p, &mut y, &s, Font::Text, t); }
        if let Some(q) = self.sky.q.as_ref().filter(|_| matches!(self.sky.placing, Placing::Ready(..))) {
            if let Some((ra, de)) = q.at { para(p, &mut y, &format!("RA {}, Dec {}\npixel {}, {}", wcs::hms(ra), wcs::dms(de), spot::num(q.x), spot::num(q.y)), Font::Small, q_); }
            match &q.answer {
                None if self.sky_failed() => {
                    para(p, &mut y, "Could not reach the catalogues. Check the internet connection.", Font::Text, t);
                    p.button(Rect::new(x, y, tw, p.px(36.0)), "Try again", Act::SkyRetry, "", false, true);
                    y += p.px(48.0);
                }
                None => { skeleton(p, &mut y, &[0.75, 0.5, 0.9, 0.9, 0.6]); para(p, &mut y, &format!("Asking NED, SIMBAD and VizieR ({} of {} answered)", q.got.len(), ALL.len()), Font::Small, q_); }
                Some(a) => {
                    let shown = match q.focus { Some(f) => a.near.get(f), None => a.main.as_ref().map(|m| &m.0) };
                    if q.focus.is_some() || q.back.is_some() {
                        let to = a.main.as_ref().map_or("Back to where you clicked".to_string(), |m| format!("Back to {}", m.0.name()));
                        p.button(Rect::new(x, y, tw, p.px(32.0)), &to, Act::SkyBack, "", false, true);
                        y += p.px(44.0);
                    }
                    if let Some(o) = shown {
                        para(p, &mut y, o.name(), Font::Title, t);
                        // A galaxy's Gaia number belongs to its bright core only.
                        let also: Vec<&str> = o.names[1..].iter().map(|n| n.as_str()).filter(|n| !(o.galaxy() && n.starts_with("Gaia"))).take(3).collect();
                        if !also.is_empty() { para(p, &mut y, &format!("Also {}", also.join(", ")), Font::Small, q_); }
                    }
                    let lw = p.px(84.0);
                    for (k, v) in self.sky_words() {
                        let bh = p.measure_in(&v, Font::Text, tw - lw).1.max(p.px(20.0));
                        p.text(Rect::new(x, y, lw - p.px(8.0), p.px(20.0)), &k, Font::Text, q_, Align::Left);
                        p.wrapped(Rect::new(x + lw, y, tw - lw, bh), &v, Font::Text, t, Align::Left);
                        p.label(Rect::new(x, y, tw, bh), &format!("{k}: {v}"));
                        y += bh + p.px(8.0);
                    }
                    if !a.near.is_empty() {
                        y += p.px(8.0);
                        p.text(Rect::new(x, y, tw, p.px(20.0)), "Nearby", Font::Strong, t, Align::Left);
                        y += p.px(24.0);
                        for (i, o) in a.near.iter().enumerate() {
                            let d = sec(o.sep);
                            let dw = p.measure(&d, Font::Small) + p.px(8.0);
                            let nh = p.measure_in(o.name(), Font::Text, tw - dw).1.max(p.px(20.0));
                            let k = o.kind();
                            let kh = p.measure_in(&k, Font::Small, tw).1.max(p.px(16.0));
                            // A row is a button: it shows the object on the picture. Objects outside a cut-out are grey and say why.
                            let inside = q.spots.get(i).is_some_and(|s| s.is_some());
                            let row = Rect::new(x - p.px(8.0), y - p.px(4.0), tw + p.px(16.0), nh + kh + p.px(8.0));
                            p.label(row, &format!("{}, {}, {} away{}", o.name(), k, d, if inside { "" } else { ", outside this picture" }));
                            let on = q.focus == Some(i);
                            let s = p.add(Widget { r: row, act: Act::SkyGo(i as u8), role: Role::Button, name: if inside { format!("Show {} on the picture", o.name()) } else { "Outside this picture".into() }, key: "", enabled: true, tip: !inside, on, value: 0.0 });
                            if on { p.fill(row, p.px(4.0), p.t.hover); }
                            p.state(row, 4.0, s);
                            let (c1, c2) = if inside { (t, q_) } else { let mut g = q_; g[3] *= 0.6; (q_, g) };
                            p.wrapped(Rect::new(x, y, tw - dw, nh), o.name(), Font::Text, c1, Align::Left);
                            p.text(Rect::new(x + tw - dw, y, dw, p.px(20.0)), &d, Font::Small, c2, Align::Right);
                            y += nh;
                            p.wrapped(Rect::new(x, y, tw, kh), &k, Font::Small, c2, Align::Left);
                            y += kh + p.px(10.0);
                        }
                    }
                    y += p.px(8.0);
                    let bw = (tw - p.px(8.0)) / 2.0;
                    p.button(Rect::new(x, y, bw, p.px(36.0)), "NED", Act::SkyLink(0), "", false, true);
                    p.button(Rect::new(x + bw + p.px(8.0), y, bw, p.px(36.0)), "SIMBAD", Act::SkyLink(1), "", false, true);
                    y += p.px(48.0);
                    let missing: Vec<String> = q.got.iter().filter_map(|g| g.1.rows.as_ref().err().map(|e| format!("{}: {e}", g.0.name()))).collect();
                    let waiting: Vec<&str> = ALL.iter().filter(|a| !q.got.iter().any(|g| g.0 == **a)).map(|a| a.name()).collect();
                    if !missing.is_empty() {
                        para(p, &mut y, &format!("No answer from {}", missing.join("; ")), Font::Small, q_);
                        if waiting.is_empty() { p.button(Rect::new(x, y, tw, p.px(36.0)), "Ask again", Act::SkyRetry, "", false, true); y += p.px(48.0); }
                    }
                    if !waiting.is_empty() { para(p, &mut y, &format!("Still asking {}", waiting.join(", ")), Font::Small, q_); }
                }
            }
        } else if self.sky.q.is_none() && self.has_sky() && matches!(self.sky.placing, Placing::Ready(..)) {
            para(p, &mut y, "Right click a spot on the picture and choose What is this?, or point at it and press W.", Font::Text, t);
        }
        y += p.px(8.0);
        para(p, &mut y, "Clearpane Redshift. Answers from NED, SIMBAD and VizieR; distances from redshift assume a standard expanding universe.", Font::Small, q_);
        p.unclip();
        self.sky.room = (y - y0 - (h - top - p.px(12.0))).max(0.0);
        self.sky.scroll = self.sky.scroll.clamp(0.0, self.sky.room);
        p.alpha = keep;
    }
}
