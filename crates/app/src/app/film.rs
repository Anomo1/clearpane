//! Editing films and sound: the strip with the parts that stay, speed, loudness, and saving in the background.
use super::editor::*;
use super::media::{clock, exact, PICS};
use super::*;
use crate::cutter::{self, Wish};
use crate::wave::{Ask, RATE};
use cp_core::clip::{self, Cut, Facts, Out};
use cp_core::decode::ext_of;
use cp_core::recipe::Recipe;
use cp_core::turnfile;
use std::sync::atomic::{AtomicBool, AtomicU32};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::System::Power::*;

pub struct Film {
    pub audio: bool,
    pub facts: Facts,
    pub out: Out,
    /// Copy without recompressing. None: whatever is better.
    pub fast: Option<bool>,
    /// The cut when an edge was grabbed, and which edge: its time, whether it is the start of a part, where the mouse went down.
    grab: Option<(Cut, f64, bool)>,
    /// where a copy would really start, by the thousandth of a second that was wished for
    reals: HashMap<i64, Option<f64>>,
    pics: HashMap<u32, ID2D1Bitmap1>,
    /// what the player knows already
    sent: Option<Recipe>,
    look: u64,
}
pub struct Saving { pub name: String, pub target: PathBuf, pub share: Arc<AtomicU32>, pub stop: Arc<AtomicBool>, pub since: f64, /// Usually over at once: only shown when it takes longer.
    pub quiet: bool }
/// Which kinds can be chosen, with a name for people.
const KINDS: [(Out, &str); 8] = [(Out::Mp4, "Film"), (Out::Gif, "GIF"), (Out::Png, "Picture"), (Out::M4a, "M4A"), (Out::Mp3, "MP3"), (Out::Wav, "WAV"), (Out::Flac, "FLAC"), (Out::Opus, "Opus")];
const SIZES: [u32; 4] = [0, 1080, 720, 480];
/// Room for the strip and the buttons below the film.
const STRIP: f32 = 132.0;

impl App {
    pub(super) fn filming(&self) -> bool { self.editor.as_ref().is_some_and(|e| e.film.is_some()) }
    /// The film is there and everything about it is known.
    pub(super) fn start_film(&mut self, p: PathBuf) {
        let turn = self.turns() as u8;
        // Its times would mean something else in the new file.
        if self.savings.values().any(|s| folder::same(&s.target, &p)) { self.say("This is being saved right now. It can be edited when that is done.", None, 5.0); return; }
        let Some(m) = self.playing().filter(|m| m.ready && m.loaded && m.dur > 0.0 && (m.audio || m.size.0 > 0.0)) else { if self.media.as_ref().is_some_and(|m| m.loaded && m.ready) && self.playing().is_some_and(|m| m.dur <= 0.0) { self.say("This has no length, so it cannot be edited.", None, 5.0); } else { self.edit_soon = Some(p); } return };
        let f = &m.kind;
        let facts = Facts { dur: m.dur, w: m.size.0 as usize, h: m.size.1 as usize, sound: m.tracks.iter().find(|t| !t.sub && t.on).map(|t| t.ff), song: m.audio, ..f.clone() };
        let audio = m.audio;
        let out = if audio { Out::by_ext(&ext_of(&p)).filter(|o| o.sound()).unwrap_or(match facts.acodec.as_str() { "aac" => Out::M4a, "opus" => Out::Opus, _ => Out::Mp3 }) } else { Out::Mp4 };
        // What was not saved the last time is still there.
        let old = self.unsaved.iter().position(|u| u.0 == p).map(|i| self.unsaved.remove(i).1);
        let mut e = Editor::new(p);
        e.tool = TUNE;
        e.film = Some(Film { audio, facts, out, fast: None, grab: None, reals: HashMap::new(), pics: HashMap::new(), sent: None, look: 0 });
        if let Some(r) = old { e.past.push(Recipe::default()); e.recipe = r; } else if turn > 0 { e.past.push(Recipe::default()); e.recipe.turn = turn; }
        self.editor = Some(Box::new(e));
        (self.menu, self.toast, self.ui.focus) = (None, None, None);
        self.panels.show_at = None;
        if let Some(m) = &self.media { m.m.put("loop-file", "no"); }
        self.fit_editor(true);
        self.dirty = true;
    }
    /// Gives the player back as it was.
    pub(super) fn end_film(&mut self) {
        let t = self.turns();
        let Some(m) = &mut self.media else { return };
        m.speed = 1.0;
        for (k, v) in [("af", ""), ("vf", ""), ("lut", ""), ("hwdec", if m.soft { "no" } else { "auto-safe" }), ("audio-pitch-correction", "yes")] { m.m.put(k, v); }
        m.m.set_soon("speed", 1.0);
        m.turn(t);
        self.loop_again();
        self.fit_media();
    }
    /// Shows and plays what the recipe says. The picture is never worked out here, the player does that.
    pub(super) fn film_frame(&mut self) {
        let moving = self.ui.down.is_some();
        let now = self.now();
        let (inbox, wake) = (self.inbox.clone(), self.wake);
        let Some(e) = &mut self.editor else { return };
        let Some(f) = &mut e.film else { return };
        let Some(m) = &mut self.media else { return };
        let r = &e.recipe;
        if f.sent.as_ref() == Some(r) { return; }
        let old = f.sent.clone().unwrap_or_default();
        if old.turn != r.turn || f.sent.is_none() { m.turn(r.turn as u32); m.m.put("loop-file", "no"); }
        if old.flip != r.flip {
            // The player turns films from phones after this, so there it has to be the other direction.
            m.m.put("hwdec", if m.soft { "no" } else if r.flip { "auto-copy-safe" } else { "auto-safe" });
            m.m.put("vf", if !r.flip { "" } else if m.lying { "vflip" } else { "hflip" });
        }
        if old.cut.speed != r.cut.speed { m.pos = m.now(now); m.pos_at = now; m.speed = r.cut.speed; m.m.set_soon("speed", r.cut.speed); }
        if old.cut.same_pitch != r.cut.same_pitch { m.m.put("audio-pitch-correction", if r.cut.same_pitch { "yes" } else { "no" }); }
        if (old.adjust, &old.curves) != (r.adjust, &r.curves) {
            f.look += 1;
            let (n, q) = (f.look, r.clone());
            std::thread::spawn(move || {
                if cp_core::tone::Tone::new(&q).plain { App::send(&inbox, wake, Msg::Look(n, String::new())); return; }
                let p = crate::settings::dir().join(format!("look-{}-{}.cube", std::process::id(), n % 4));
                if std::fs::write(&p, clip::cube(&q)).is_ok() { App::send(&inbox, wake, Msg::Look(n, p.to_string_lossy().into_owned())); }
            });
        }
        // Every change of these makes a tiny gap in the sound, so it waits until the hand rests.
        let (a, b) = (hearing(&old.cut, f.facts.dur), hearing(&r.cut, f.facts.dur));
        if a != b { if moving { let mut k = r.clone(); (k.cut.volume, k.cut.mute, k.cut.fade, k.cut.level, k.cut.parts) = (old.cut.volume, old.cut.mute, old.cut.fade, old.cut.level, old.cut.parts.clone()); f.sent = Some(k); return; } m.m.put("af", &b); }
        f.sent = Some(r.clone());
    }
    pub(super) fn got_look(&mut self, n: u64, p: String) { if self.editor.as_ref().and_then(|e| e.film.as_ref()).is_some_and(|f| f.look == n) { if let Some(m) = &self.media { m.m.put("lut-type", "native"); m.m.put("lut", &p); } self.dirty = true; } }
    /// While it plays, what was taken out is jumped over.
    pub(super) fn film_tick(&mut self) {
        let now = self.now();
        let (Some(e), Some(m)) = (&self.editor, &self.media) else { return };
        let Some(f) = &e.film else { return };
        if m.paused || m.seeking || m.drag.is_some() || f.grab.is_some() || e.recipe.cut.parts.is_empty() { return; }
        let t = m.now(now);
        match e.recipe.cut.onward(t, f.facts.dur) {
            Some(n) if n > t + 0.01 => self.seek(n, true),
            Some(_) => {}
            None => { let end = e.recipe.cut.kept(f.facts.dur).last().map_or(f.facts.dur, |k| k.1); if let Some(m) = &mut self.media { m.paused = true; m.m.put("pause", "yes"); } if end < self.media.as_ref().map_or(0.0, |m| m.dur) - 0.1 { self.seek((end - 0.02).max(0.0), true); } }
        }
    }
    /// Play from where something is left to play.
    pub(super) fn film_play(&mut self) {
        let now = self.now();
        let (Some(e), Some(m)) = (&self.editor, &self.media) else { return };
        let Some(f) = &e.film else { return };
        if m.paused || m.eof { let kept = e.recipe.cut.kept(f.facts.dur); let t = m.now(now); let end = kept.last().map_or(0.0, |k| k.1); let n = if t >= end - 0.1 { kept.first().map(|k| k.0) } else { e.recipe.cut.onward(t, f.facts.dur).filter(|n| *n > t + 0.01) }; if let Some(n) = n { if let Some(m) = &mut self.media { m.paused = false; m.m.put("pause", "no"); } self.seek(n, true); return; } }
        self.toggle_play();
    }
    fn here(&self) -> f64 { let n = self.now(); self.media.as_ref().map_or(0.0, |m| m.drag.unwrap_or(m.now(n))) }
    pub(super) fn film_act(&mut self, a: Act) {
        let t = self.here();
        let Some(f) = self.editor.as_ref().and_then(|e| e.film.as_ref()) else { return };
        let d = f.facts.dur;
        match a {
            Act::CutStart => self.change(&a, |r, _, _| r.cut.trim(t, true, d)),
            Act::CutEnd => self.change(&a, |r, _, _| r.cut.trim(t, false, d)),
            Act::CutSplit => self.change(&a, |r, _, _| { r.cut.split(t, d); }),
            Act::CutDrop => {
                let i = self.editor.as_ref().map_or(0, |e| e.recipe.cut.part_at(t, d));
                let alone = self.editor.as_ref().is_some_and(|e| { let v = e.recipe.cut.all(d); v[i].2 && v.iter().filter(|p| p.2).count() == 1 });
                if alone { self.say("This is all there is. Split it first, then take a part out.", None, 4.0); return; }
                self.change(&a, |r, _, _| { r.cut.toggle(i, d); });
            }
            Act::CutPitch => self.change(&a, |r, _, _| r.cut.same_pitch ^= true),
            Act::CutMute => self.change(&a, |r, _, _| r.cut.mute ^= true),
            Act::CutLevel => self.change(&a, |r, _, _| r.cut.level ^= true),
            Act::CutOut(i) => if let Some(f) = self.editor.as_mut().and_then(|e| e.film.as_mut()) { f.out = KINDS[i as usize % 8].0; },
            Act::CutFast(v) => if let Some(f) = self.editor.as_mut().and_then(|e| e.film.as_mut()) { f.fast = Some(v); },
            Act::CutSize(i) => { let s = SIZES[i as usize % 4]; self.change(&a, |r, w, h| r.size = if s == 0 { None } else { clip::shorter(r, w, h, s) }); }
            _ => {}
        }
        if let Some(e) = &mut self.editor { e.doing = None; }
        self.dirty = true;
    }
    pub(super) fn film_slide(&mut self, a: &Act, k: f64) {
        self.change(a, |r, _, _| match a {
            // The middle is the normal speed, the ends a quarter and four times.
            Act::CutSpeed => { let v = 4f64.powf(k * 2.0 - 1.0); let v = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0].into_iter().find(|s| (v / s).ln().abs() < 0.035).unwrap_or(v); r.cut.speed = (v * 100.0).round() / 100.0; }
            Act::CutVolume => r.cut.volume = { let v = (k * 200.0).round(); if (v - 100.0).abs() < 4.0 { 100.0 } else { v } },
            Act::CutFadeIn => r.cut.fade.0 = (k * 50.0).round() / 10.0,
            Act::CutFadeOut => r.cut.fade.1 = (k * 50.0).round() / 10.0,
            _ => {}
        });
    }
    pub(super) fn film_nudge(&mut self, a: &Act, by: f64) {
        self.change(a, |r, _, _| match a {
            Act::CutSpeed => r.cut.speed = ((r.cut.speed + by * 0.05) * 100.0).round().clamp(25.0, 400.0) / 100.0,
            Act::CutVolume => r.cut.volume = (r.cut.volume + by).clamp(0.0, 200.0),
            Act::CutFadeIn => r.cut.fade.0 = ((r.cut.fade.0 + by * 0.1) * 10.0).round().clamp(0.0, 50.0) / 10.0,
            Act::CutFadeOut => r.cut.fade.1 = ((r.cut.fade.1 + by * 0.1) * 10.0).round().clamp(0.0, 50.0) / 10.0,
            _ => {}
        });
    }
    pub(super) fn film_zero(&mut self, a: &Act) { self.change(a, |r, _, _| match a { Act::CutSpeed => r.cut.speed = 1.0, Act::CutVolume => r.cut.volume = 100.0, Act::CutFadeIn => r.cut.fade.0 = 0.0, Act::CutFadeOut => r.cut.fade.1 = 0.0, _ => {} }); if let Some(e) = &mut self.editor { e.doing = None; } }
    pub(super) fn film_key(&mut self, v: VIRTUAL_KEY, ctrl: bool, shift: bool) -> Option<Act> {
        if ctrl || self.ui.ring && matches!(v, VK_SPACE | VK_LEFT | VK_RIGHT | VK_RETURN) { return None; }
        let audio = self.on_audio();
        Some(match v {
            VK_SPACE | VK_K => Act::Play,
            VK_LEFT => Act::Skip(if shift { -1 } else { -5 }),
            VK_RIGHT => Act::Skip(if shift { 1 } else { 5 }),
            VK_OEM_COMMA if !audio => Act::Frame(false),
            VK_OEM_PERIOD if !audio => Act::Frame(true),
            VK_I => Act::CutStart,
            VK_O => Act::CutEnd,
            VK_S => Act::CutSplit,
            VK_DELETE | VK_BACK => Act::CutDrop,
            _ => return None,
        })
    }

    // ---------------------------------------------------------------- the edges of the parts

    fn time_at(&self, x: f64) -> f64 {
        let Some(m) = &self.media else { return 0.0 };
        if m.audio { return (m.wview.to_img((x, 0.0)).0 / RATE as f64).clamp(0.0, m.dur); }
        self.ui.find(&Act::Seek).map_or(0.0, |w| ((x - w.r.x as f64) / w.r.w as f64).clamp(0.0, 1.0) * m.dur)
    }
    /// All edges that can be moved: time, whether a part starts there. In this order they are numbered.
    fn edges(&self) -> Vec<(f64, bool)> {
        let Some(e) = &self.editor else { return vec![] };
        let Some(f) = &e.film else { return vec![] };
        let v = e.recipe.cut.all(f.facts.dur);
        let mut o = vec![];
        for (i, p) in v.iter().enumerate() { if !p.2 { continue; } o.push((p.0, true)); if !v.get(i + 1).is_some_and(|n| n.2) { o.push((p.1, false)); } }
        o
    }
    pub(super) fn edge_down(&mut self, i: u16) { let Some(x) = self.edges().get(i as usize).copied() else { return }; if let Some(e) = &mut self.editor { e.doing = None; let c = e.recipe.cut.clone(); if let Some(f) = &mut e.film { f.grab = Some((c, x.0, x.1)); } } }
    pub(super) fn edge_move(&mut self, p: (f64, f64)) {
        let mut t = self.time_at(p.0);
        let near = (self.time_at(p.0 + self.px(6.0) as f64) - t).abs();
        let here = self.here();
        let Some((c, from, start)) = self.editor.as_ref().and_then(|e| e.film.as_ref()).and_then(|f| f.grab.clone()) else { return };
        let d = self.editor.as_ref().and_then(|e| e.film.as_ref()).map_or(0.0, |f| f.facts.dur);
        // It likes to stop at the playhead when that stands still.
        if self.media.as_ref().is_some_and(|m| m.audio && m.paused) && (t - here).abs() < near { t = here; }
        if let Some(k) = self.editor.as_mut().and_then(|e| e.doing.as_mut()) { if matches!(k.0, Act::CutEdge(_)) { k.1 = f64::MAX / 4.0; } }
        self.change(&Act::CutEdge(0), |r, _, _| { r.cut = c.clone(); r.cut.pull(from, start, t, d); });
        // The film shows the place of the cut while it moves.
        if !self.on_audio() { if let Some(m) = &mut self.media { if !m.paused { m.paused = true; m.m.put("pause", "yes"); } } self.seek(t, false); }
    }
    pub(super) fn edge_up(&mut self, p: (f64, f64)) {
        let t = self.time_at(p.0);
        let Some(e) = &mut self.editor else { return };
        e.doing = None;
        let moved = e.film.as_mut().and_then(|f| f.grab.take()).is_some_and(|g| g.0 != e.recipe.cut);
        if moved && !self.on_audio() { self.seek(t, true); }
        self.dirty = true;
    }

    // ---------------------------------------------------------------- saving in the background

    fn copying(&self) -> Option<(bool, f64)> {
        let e = self.editor.as_ref()?;
        let f = e.film.as_ref()?;
        if !clip::can_copy(&e.recipe, &f.facts, f.out, &ext_of(&e.path), e.strip) { return None; }
        if f.out.sound() || f.facts.video.is_none() { return Some((true, 0.0)); }
        let mut off = 0f64;
        for (a, _) in e.recipe.cut.kept(f.facts.dur) { if a > 0.0 { off = off.max(match f.reals.get(&ms(a)) { Some(Some(r)) => (a - r).abs(), Some(None) => return None, None => f64::INFINITY }); } }
        Some((f.fast.unwrap_or(off <= 0.1), off))
    }
    /// The part of a copy that starts furthest from where it should: wished, real, whether it is the first one.
    fn worst(&self) -> Option<(f64, f64, bool)> {
        let e = self.editor.as_ref()?;
        let f = e.film.as_ref()?;
        e.recipe.cut.kept(f.facts.dur).iter().enumerate().filter_map(|(i, k)| Some((k.0, (*f.reals.get(&ms(k.0))?)?, i == 0))).max_by(|a, b| (a.0 - a.1).abs().total_cmp(&(b.0 - b.1).abs()))
    }
    /// Asks where a copy would really start, once for every new cut.
    fn ask_reals(&mut self) {
        let (i, w) = (self.inbox.clone(), self.wake);
        let Some(e) = &mut self.editor else { return };
        let (p, r, strip) = (e.path.clone(), e.recipe.clone(), e.strip);
        let Some(f) = &mut e.film else { return };
        if f.grab.is_some() || f.out.sound() || !clip::can_copy(&r, &f.facts, f.out, &ext_of(&p), strip) { return; }
        let Some(v) = f.facts.video else { return };
        let new: Vec<f64> = r.cut.kept(f.facts.dur).iter().map(|k| k.0).filter(|a| *a > 0.0 && !f.asked(ms(*a))).collect();
        if new.is_empty() { return; }
        for a in &new { f.reals.insert(-ms(*a), None); }
        std::thread::spawn(move || for a in new { let x = cutter::real_start(&p, a, v); App::send(&i, w, Msg::Real(p.clone(), ms(a), x)); });
    }
    pub(super) fn got_real(&mut self, p: PathBuf, at: i64, x: Option<f64>) { if let Some(f) = self.editor.as_mut().filter(|e| e.path == p).and_then(|e| e.film.as_mut()) { f.reals.insert(at, x); self.dirty = true; } }
    /// Endings for the file window, best first.
    pub(super) fn film_kinds(&self) -> Vec<String> {
        let Some(e) = &self.editor else { return vec![] };
        let Some(f) = &e.film else { return vec![] };
        let own = ext_of(&e.path);
        // A copy stays in the same kind of file.
        let like = match self.copying() { Some((true, _)) if f.out == Out::Mp4 => !matches!(own.as_str(), "mp4"), _ => false };
        vec![if like { own } else { f.out.ext().to_string() }]
    }
    pub(super) fn film_replaces(&self) -> bool { self.editor.as_ref().is_some_and(|e| e.film.as_ref().is_some_and(|f| { let o = ext_of(&e.path); o == f.out.ext() || f.out == Out::Mp4 && matches!(self.copying(), Some((true, _))) && Out::by_ext(&o).is_none_or(|x| x == Out::Mp4) })) }
    pub(super) fn film_write(&mut self, t: PathBuf, replace: bool) {
        self.close_field(true);
        let now = self.now();
        let fast = matches!(self.copying(), Some((true, _)));
        let at = self.here();
        let Some(e) = &self.editor else { return };
        let Some(f) = &e.film else { return };
        // Saving over the open film means replacing it, also when another path leads to it.
        let replace = replace || folder::same(&t, &e.path);
        let t = if replace { e.path.clone() } else { t };
        let ext = ext_of(&t);
        let fits = if fast && f.out == Out::Mp4 { ext == ext_of(&e.path) || ext == "mp4" } else { Out::by_ext(&ext) == Some(f.out) && (ext != "ogg" && ext != "aac") };
        if !fits { self.say(&format!("Please save it as .{}.", self.film_kinds()[0]), None, 5.0); return; }
        let part = turnfile::beside(&t).with_extension(&ext);
        let w = Wish { src: e.path.clone(), dst: part.clone(), facts: f.facts.clone(), recipe: e.recipe.clone(), out: f.out, fast, at, strip: e.strip, replace };
        let (share, stop) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
        self.saves += 1;
        let id = self.saves;
        let name = t.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.savings.insert(id, Saving { name, target: t.clone(), share: share.clone(), stop: stop.clone(), since: now, quiet: false });
        let (i, wake, ours) = (self.inbox.clone(), self.wake, self.ours.clone());
        self.writing(move || {
            unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED); SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED); }
            let x = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> std::result::Result<(), String> {
                std::fs::OpenOptions::new().write(true).create_new(true).open(&part).map_err(|e| e.to_string())?;
                cutter::export(&w, &stop, &|k| { share.store((k.clamp(0.0, 1.0) * 1000.0) as u32, Ordering::Relaxed); App::send(&i, wake, Msg::Redraw); })?;
                // The player holds the film. It lets go only now, so it could be watched until here.
                if replace { App::send(&i, wake, Msg::LetGo(t.clone())); }
                files::place(&part, &t, replace, &ours, &stop)
            })).unwrap_or_else(|_| Err("Something went wrong while saving.".into()));
            if x.is_err() { files::unplace(&part, &t, replace); }
            App::send(&i, wake, Msg::Filmed(id, w.src, Box::new(w.recipe), t, x));
        });
        // It goes on without us. The film can be watched, or the next one opened.
        self.end_edit();
        self.dirty = true;
    }
    pub(super) fn filmed(&mut self, id: u64, src: PathBuf, r: Recipe, t: PathBuf, x: std::result::Result<(), String>) {
        self.savings.remove(&id);
        let held = std::mem::take(&mut self.held_off) == Some(t.clone());
        let n = t.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match x {
            Ok(()) => {
                self.items.remove(&t);
                if self.cur.as_ref() == Some(&t) { self.stop_media(); self.shown = None; if self.visible { self.open(t.clone(), None); } } else if let Some(c) = self.cur.clone() { if c.parent() == t.parent() { self.relist(c); } }
                self.saved_at = Some(t);
                self.say(&format!("Saved as {n}"), Some(("Show", Act::ShowSaved)), 8.0);
            }
            Err(x) => {
                // Nothing is lost: the next time this film is edited, everything is as it was.
                let again = self.cur.as_ref() == Some(&src) || self.visible;
                if held && self.cur.as_ref() == Some(&src) { self.open(src.clone(), None); }
                self.unsaved.retain(|u| u.0 != src);
                self.unsaved.push((src, r));
                let a = again.then_some(("Edit again", Act::EditAgain));
                if x == cutter::STOPPED { self.say("Saving stopped. Nothing was written.", a, 6.0) } else { self.say(&format!("Could not save {n}. {x}"), a, 12.0) }
            }
        }
        if self.quit_later && self.savings.is_empty() { self.quit = true; }
        self.dirty = true;
    }
    pub(super) fn let_go(&mut self, p: PathBuf) { if self.cur.as_ref() == Some(&p) { if self.filming() { self.end_edit(); } self.stop_media(); self.shown = None; self.held_off = Some(p); self.dirty = true; } }
    pub(super) fn edit_again(&mut self) { let Some(p) = self.unsaved.last().map(|u| u.0.clone()) else { return }; self.toast = None; if self.cur.as_ref() != Some(&p) { self.open(p.clone(), None); } self.edit_soon = Some(p); self.dirty = true; }
    pub(super) fn stop_saving(&mut self, id: u64) { if let Some(s) = self.savings.get(&id) { s.stop.store(true, Ordering::Relaxed); } }
    pub(super) fn stop_savings(&self) { for s in self.savings.values() { s.stop.store(true, Ordering::Relaxed); } }
    pub(super) fn paint_savings(&mut self, p: &mut Painter, w: f32) {
        let keep = std::mem::replace(&mut p.alpha, 1.0);
        let mut y = p.px(52.0);
        for (id, s) in &self.savings {
            let k = s.share.load(Ordering::Relaxed) as f64 / 1000.0;
            let went = p.now - s.since;
            if s.quiet && went < 0.6 { p.again = true; continue; }
            let left = if k > 0.02 && went > 1.5 { let l = went / k * (1.0 - k); if l < 60.0 { format!(", {}", tr(&format!("{:.0} s left", l.max(1.0)))) } else { format!(", {}", tr(&format!("{:.0} min left", (l / 60.0).ceil()))) } } else { String::new() };
            let (bw, bh) = (p.px(320.0).min(w - p.px(24.0)), p.px(60.0));
            let b = Rect::new(p.px(12.0), y, bw, bh);
            p.panel(b, 8.0);
            p.label(b, &if s.quiet { s.name.clone() } else { format!("Saving {}", s.name) });
            p.plain(Rect::new(b.x + p.px(12.0), b.y + p.px(6.0), bw - p.px(104.0), p.px(20.0)), &s.name, Font::Strong, p.t.text, Align::Left, false);
            p.text(Rect::new(b.x + p.px(12.0), b.y + p.px(25.0), bw - p.px(104.0), p.px(18.0)), &format!("{:.0}%{left}", k * 100.0), Font::Small, p.t.quiet, Align::Left);
            p.button(Rect::new(b.right() - p.px(84.0), b.y + p.px(8.0), p.px(72.0), p.px(32.0)), "Cancel", Act::StopSave(*id), "", false, true);
            let l = Rect::new(b.x + p.px(12.0), b.bottom() - p.px(10.0), bw - p.px(24.0), p.px(4.0));
            let mut c = p.t.quiet; c[3] = 0.35;
            p.fill(l, p.px(2.0), c);
            p.fill(Rect::new(l.x, l.y, (l.w * k as f32).max(l.h), l.h), p.px(2.0), p.t.accent);
            y += bh + p.px(8.0);
        }
        p.alpha = keep;
    }

    // ---------------------------------------------------------------- drawing

    pub(super) fn film_room(&self) -> f64 { self.px(STRIP) as f64 }
    /// The strip with its edges and the buttons below. `w` is the width beside the panel.
    pub(super) fn paint_film(&mut self, p: &mut Painter, w: f32, h: f32) {
        let pos = self.here();
        let audio = self.on_audio();
        if audio { self.paint_sound(p, w, h); }
        let pad = p.px(16.0);
        let row = p.px(36.0);
        let y1 = h - p.px(12.0) - row;
        if !audio { p.fill(Rect::new(0.0, h - p.px(STRIP) + p.px(12.0), w, p.px(STRIP)), 0.0, p.t.panel); p.line_h(0.0, h - p.px(STRIP) + p.px(12.0), w); self.paint_pictures(p, Rect::new(pad, h - p.px(STRIP) + p.px(24.0), w - 2.0 * pad, p.px(48.0))); }
        let Some(r) = p.ui.find(&Act::Seek).map(|x| x.r) else { return };
        let edges = self.edges();
        let Some(m) = &self.media else { return };
        let dur = m.dur.max(0.001);
        let x = |t: f64| if audio { m.wview.to_screen((t * RATE as f64, 0.0)).0 as f32 } else { r.x + (t / dur) as f32 * r.w };
        let Some(e) = &self.editor else { return };
        let all = e.recipe.cut.all(dur);
        p.clip(Rect::new(0.0, r.y - p.px(8.0), w, r.h + p.px(16.0)));
        let mut gone = p.t.canvas;
        gone[3] = 0.78;
        let now = e.recipe.cut.part_at(pos, dur);
        for (i, (a, b, k)) in all.iter().enumerate() {
            let q = Rect::new(x(*a), r.y, x(*b) - x(*a), r.h);
            if !k { p.fill(q, 0.0, gone); continue; }
            if all.len() > 1 && i == now { let mut c = p.t.accent; c[3] = 0.14; p.fill(q, 0.0, c); }
        }
        let th = p.px(3.0);
        for (a, b) in e.recipe.cut.kept(dur) { p.fill(Rect::new(x(a), r.y - th, x(b) - x(a), th), 0.0, p.t.accent); p.fill(Rect::new(x(a), r.bottom(), x(b) - x(a), th), 0.0, p.t.accent); }
        p.unclip();
        // the edges
        let ew = p.px(10.0);
        for (i, (t, start)) in edges.iter().enumerate() {
            let cx = x(*t);
            if cx < -ew || cx > w + ew { continue; }
            let inner = *start && edges.iter().enumerate().any(|(j, e)| j != i && e.0 == *t) || *start && all.iter().any(|a| a.1 == *t && a.2);
            let b = if inner { Rect::new(cx - ew / 2.0, r.y - th, ew, r.h + 2.0 * th) } else if *start { Rect::new(cx - ew, r.y - th, ew, r.h + 2.0 * th) } else { Rect::new(cx, r.y - th, ew, r.h + 2.0 * th) };
            let s = p.add(Widget { r: Rect::new(b.x - p.px(3.0), b.y, b.w + p.px(6.0), b.h), act: Act::CutEdge(i as u16), role: Role::Slider, name: format!("{} at {}", if inner { "Split" } else if *start { "Start" } else { "End" }, exact(*t)), key: "", enabled: true, tip: false, on: false, value: (*t / dur) as f32 });
            if inner { p.fill(Rect::new((cx - p.px(1.0)).round(), b.y, p.px(2.0), b.h), 0.0, if s.hot || s.down { p.t.text } else { p.t.accent }); continue; }
            p.fill(b, p.px(3.0), p.t.accent);
            let g = p.px(if s.hot || s.down { 20.0 } else { 14.0 });
            p.fill(Rect::new((b.x + b.w / 2.0 - p.px(1.0)).round(), b.y + (b.h - g) / 2.0, p.px(2.0), g), p.px(1.0), p.t.on);
        }
        // the playhead
        if !audio { let c = x(pos).round(); p.fill(Rect::new(c - p.px(2.0), r.y - p.px(7.0), p.px(4.0), r.h + p.px(14.0)), p.px(2.0), [0.0, 0.0, 0.0, 0.55]); p.fill(Rect::new(c - p.px(1.0), r.y - p.px(6.0), p.px(2.0), r.h + p.px(12.0)), 0.0, [1.0, 1.0, 1.0, 1.0]); }
        // ---- the buttons
        let stopped = self.media.as_ref().is_none_or(|m| m.paused || m.eof);
        let cut = e.recipe.cut.clone();
        let mut bx = pad;
        p.icon_button(Rect::new(bx, y1, row, row), if stopped { icon::PLAY } else { icon::PAUSE }, Act::Play, if stopped { "Play" } else { "Pause" }, "Space", false, true);
        bx += row + p.px(6.0);
        let t = exact(pos);
        let tw = p.measure(&t.replace(|c: char| c.is_ascii_digit(), "0"), Font::Text) + p.px(16.0);
        p.text(Rect::new(bx, y1, tw, row), &t, Font::Text, p.t.text, Align::Left);
        bx += tw;
        let out = !all[now.min(all.len() - 1)].2;
        let v = [("Start here", Act::CutStart, "I"), ("End here", Act::CutEnd, "O"), ("Split", Act::CutSplit, "S"), (if out { "Put back" } else { "Take out" }, Act::CutDrop, "Del")];
        let gap = p.px(6.0);
        let need: f32 = v.iter().map(|b| p.measure(b.0, Font::Text) + p.px(24.0) + gap).sum();
        let end = format!("Result {}", clock(cut.length(dur)));
        let rw = p.measure(&end, Font::Text) + p.px(8.0);
        if w - pad - bx >= need { for (l, a, k) in v { let bw = (p.measure(l, Font::Text) + p.px(24.0)).round(); let can = a != Act::CutDrop || all.len() > 1; p.button(Rect::new(bx, y1, bw, row), l, a, k, false, can); bx += bw + gap; } }
        if w - pad - bx > rw { p.text(Rect::new(bx, y1, w - pad - bx, row), &end, Font::Text, p.t.quiet, Align::Right); }
    }
    /// Pictures of the film in a row.
    fn paint_pictures(&mut self, p: &mut Painter, r: Rect) {
        let pos = self.here();
        if !self.slow && self.media.as_ref().is_some_and(|m| m.thumbs.is_none()) { if let Some(f) = self.shown.clone() { let (a, b) = (self.px(200.0) as usize, self.px(140.0) as usize); self.small_player(f, a, b); } }
        let Some(m) = &mut self.media else { return };
        let dur = m.dur.max(0.001);
        p.add(Widget { r, act: Act::Seek, role: Role::Slider, name: "Position".into(), key: "", enabled: true, tip: false, on: false, value: (pos / dur) as f32 });
        p.fill(r, 0.0, p.t.canvas);
        let Some(f) = self.editor.as_mut().and_then(|e| e.film.as_mut()) else { return };
        let one = (r.h * m.size.0 as f32 / m.size.1.max(1.0) as f32).clamp(r.h * 0.4, r.h * 3.0);
        p.clip(r);
        for i in 0..(r.w / one).ceil() as usize {
            let c = Rect::new((r.x + i as f32 * one).floor(), r.y, one.ceil(), r.h);
            let n = (((i as f32 + 0.5) * one / r.w) * PICS as f32).min(PICS as f32 - 1.0) as u32;
            if m.asked.insert(n) { if let Some(t) = &m.thumbs { t.ask(Ask::At(n, (n as f64 + 0.5) / PICS as f64 * dur)); } }
            let Some(near) = m.pics.keys().copied().min_by_key(|x| x.abs_diff(n)).filter(|x| x.abs_diff(n) <= 6) else { continue };
            if let std::collections::hash_map::Entry::Vacant(e) = f.pics.entry(near) { let x = &m.pics[&near]; if let Ok(b) = p.bitmap(&x.0, x.1, x.2) { e.insert(b); } }
            if let Some(b) = f.pics.get(&near) { p.photo_fast(c, b); }
        }
        p.unclip();
    }
    pub(super) fn paint_tune(&mut self, p: &mut Painter, x: f32, w: f32, mut y: f32) -> f32 {
        let Some(e) = &self.editor else { return y };
        let Some(f) = &e.film else { return y };
        let (c, has) = (e.recipe.cut.clone(), f.facts.sound.is_some());
        let line = |p: &mut Painter, y: f32, n: &str, v: &str, a: Act, k: f32| { p.text(Rect::new(x, y, w - p.px(70.0), p.px(24.0)), n, Font::Text, p.t.text, Align::Left); p.text(Rect::new(x + w - p.px(70.0), y, p.px(70.0), p.px(24.0)), v, Font::Text, p.t.quiet, Align::Right); p.slider(Rect::new(x, y + p.px(22.0), w, p.px(24.0)), a, n, k); y + p.px(54.0) };
        let sw = |p: &mut Painter, y: f32, n: &str, a: Act, on: bool| { p.toggle(Rect::new(x, y, w, p.px(32.0)), a, n, on); p.text(Rect::new(x, y, w - p.px(48.0), p.px(32.0)), n, Font::Text, p.t.text, Align::Left); y + p.px(36.0) };
        y = line(p, y, "Speed", &format!("{}x", c.speed), Act::CutSpeed, ((c.speed.log(4.0) + 1.0) / 2.0) as f32);
        if !has { p.wrapped(Rect::new(x, y, w, p.px(40.0)), "This film has no sound.", Font::Small, p.t.quiet, Align::Left); return y + p.px(40.0); }
        if c.speed != 1.0 { y = sw(p, y, "Voices keep their height", Act::CutPitch, c.same_pitch) + p.px(4.0); }
        y += p.px(8.0);
        y = line(p, y, "Volume", &format!("{:.0}%", c.volume), Act::CutVolume, (c.volume / 200.0) as f32);
        y = line(p, y, "Fade in", &format!("{} s", c.fade.0), Act::CutFadeIn, (c.fade.0 / 5.0) as f32);
        y = line(p, y, "Fade out", &format!("{} s", c.fade.1), Act::CutFadeOut, (c.fade.1 / 5.0) as f32);
        y = sw(p, y, "Even out the loudness", Act::CutLevel, c.level);
        if !f.audio { y = sw(p, y, "No sound", Act::CutMute, c.mute); }
        y += p.px(12.0);
        p.button(Rect::new(x, y, w, p.px(36.0)), "Reset", Act::EdReset, "", false, c != Cut { parts: c.parts.clone(), ..Cut::default() });
        y + p.px(36.0)
    }
    pub(super) fn paint_keep(&mut self, p: &mut Painter, x: f32, w: f32, mut y: f32) -> f32 {
        self.ask_reals();
        let (copy, worst) = (self.copying(), self.worst());
        let Some((sw, sh)) = self.source_size() else { return y };
        let Some(e) = &self.editor else { return y };
        let Some(f) = &e.film else { return y };
        let (out, audio, size, under, strip) = (f.out, f.audio, e.recipe.size, e.recipe.under, e.strip);
        let has = f.facts.sound.is_some();
        let short = { let (a, b) = e.recipe.cropped(sw, sh); a.min(b) as u32 };
        let on = |r: &Recipe, s: u32| if s == 0 { r.size.is_none() } else { clip::shorter(r, sw, sh, s).is_some_and(|z| r.size == Some(z)) };
        let picked: Vec<bool> = SIZES.iter().map(|s| on(&e.recipe, *s)).collect();
        let g = p.px(4.0);
        let head = |p: &mut Painter, y: f32, s: &str| p.text(Rect::new(x, y, w, p.px(24.0)), s, Font::Strong, p.t.quiet, Align::Left);
        let note = |p: &mut Painter, y: f32, s: &str| { let h = p.measure_in(s, Font::Small, w).1; p.wrapped(Rect::new(x, y, w, h + p.px(4.0)), s, Font::Small, p.t.quiet, Align::Left); y + h + p.px(4.0) };
        if !audio { head(p, y, "Save as"); y += p.px(28.0); let b = ((w - 2.0 * g) / 3.0).floor(); for (i, (o, l)) in KINDS[..3].iter().enumerate() { p.choice(Rect::new(x + i as f32 * (b + g), y, b, p.px(32.0)), l, Act::CutOut(i as u8), &format!("Save as {l}"), out == *o); } y += p.px(44.0); }
        if has { head(p, y, if audio { "Save as" } else { "Only the sound" }); y += p.px(28.0); let b = ((w - 4.0 * g) / 5.0).floor(); for (i, (o, l)) in KINDS[3..].iter().enumerate() { p.choice(Rect::new(x + i as f32 * (b + g), y, b, p.px(32.0)), l, Act::CutOut(i as u8 + 3), &format!("Save as {l}"), out == *o); } y += p.px(44.0); }
        y = note(p, y, match out { Out::Mp4 => "Plays everywhere: browsers, phones, chats.", Out::Gif => "A moving picture without sound, at most 640 pixels wide. Best for a few seconds.", Out::Png => "The single picture at the playhead.", Out::M4a => "Small and good. Plays everywhere.", Out::Mp3 => "The best known kind. Plays everywhere.", Out::Wav => "Nothing is lost. Large files, for music programs.", Out::Flac => "Nothing is lost and about half as large as WAV.", Out::Opus => "The smallest for the same quality. Not every old player knows it." });
        if audio && matches!(out, Out::Wav | Out::Opus) { y = note(p, y, "A cover is not kept in this kind of file."); }
        y += p.px(12.0);
        if let (Some((fast, off)), false) = (copy, out == Out::Png) {
            if out.sound() { y = note(p, y, "The sound is copied as it is, without any loss.") + p.px(12.0); } else {
                head(p, y, "How");
                y += p.px(28.0);
                p.segments(Rect::new(x, y, w, p.px(36.0)), &[("Fast", Act::CutFast(true), fast), ("Exact", Act::CutFast(false), !fast)], "How");
                y += p.px(42.0);
                let s = if off.is_infinite() { "Looking for the nearest place to cut.".to_string() } else if fast { match worst { Some((w, r, true)) if off > 0.02 => format!("No loss, done in seconds. It starts at {} instead of {}.", exact(r), exact(w)), Some((w, r, false)) if off > 0.02 => format!("No loss, done in seconds. The part from {} starts at {}, so a little of what you took out comes back.", exact(w), exact(r)), _ => "No loss, done in seconds. It starts exactly where you want.".into() } } else if off > 0.02 { "Starts exactly where you want. The film is compressed again.".into() } else { "The film is compressed again. Fast would give the same cut without loss.".into() };
                y = note(p, y, &s) + p.px(12.0);
            }
        }
        if matches!(out, Out::Mp4 | Out::Gif) && !audio {
            head(p, y, "Size");
            y += p.px(28.0);
            let b = ((w - 3.0 * g) / 4.0).floor();
            let mut n = 0.0;
            for (i, s) in SIZES.iter().enumerate() { if *s > 0 && *s >= short { continue; } let l = if *s == 0 { "Full".to_string() } else { format!("{s}p") }; p.choice(Rect::new(x + n * (b + g), y, b, p.px(32.0)), &l, Act::CutSize(i as u8), &format!("Size {l}"), picked[i] || *s == 0 && size.is_some() && !picked.iter().any(|x| *x)); n += 1.0; }
            y += p.px(48.0);
        }
        if !matches!(out, Out::Wav | Out::Flac | Out::Png) {
            head(p, y, "Largest file");
            y += p.px(28.0);
            let b = ((w - 4.0 * g) / 5.0).floor();
            for (i, v) in edpanels::UNDER.iter().enumerate() { let l = if *v == 0.0 { "Any".into() } else { format!("{v:.0} MB") }; p.choice(Rect::new(x + i as f32 * (b + g), y, b, p.px(32.0)), &l, Act::EdUnder(i as u8), &if *v == 0.0 { "Any file size".to_string() } else { format!("At most {v:.0} MB") }, under == *v); }
            y += p.px(40.0);
            p.text(Rect::new(x, y, w - p.px(96.0), p.px(36.0)), "Own limit in MB", Font::Text, p.t.text, Align::Left);
            self.number(p, Rect::new(x + w - p.px(88.0), y, p.px(88.0), p.px(36.0)), F_UNDER, "Own limit in MB");
            y += p.px(48.0);
        }
        p.toggle(Rect::new(x, y, w, p.px(32.0)), Act::EdStrip, "Remove title, date and place", strip);
        p.text(Rect::new(x, y, w - p.px(48.0), p.px(32.0)), "Remove title, date and place", Font::Text, p.t.text, Align::Left);
        y += p.px(32.0);
        if strip && out == Out::Mp4 && matches!(copy, Some((true, _))) { y = note(p, y, "Subtitles are left out too. They can hold the place."); }
        y
    }
    pub(super) fn film_json(&self) -> serde_json::Value {
        let Some(f) = self.editor.as_ref().and_then(|e| e.film.as_ref()) else { return serde_json::Value::Null };
        let e = self.editor.as_ref().unwrap();
        serde_json::json!({ "audio": f.audio, "out": f.out.ext(), "kept": e.recipe.cut.kept(f.facts.dur), "parts": e.recipe.cut.all(f.facts.dur), "length": e.recipe.cut.length(f.facts.dur), "copy": self.copying(), "facts": format!("{:?}", f.facts), "kinds": self.film_kinds() })
    }
}
impl Film {
    fn asked(&self, t: i64) -> bool { self.reals.contains_key(&t) || self.reals.contains_key(&-t) }
    pub fn forget(&mut self) { self.pics.clear(); self.sent = None; }
}
fn ms(t: f64) -> i64 { (t * 1000.0).round() as i64 }
/// The same for the player: it counts in the time of the file, not of the result.
fn hearing(c: &Cut, dur: f64) -> String {
    if c.mute { return "lavfi=[volume=0]".into(); }
    let mut v = vec![];
    if c.volume != 100.0 { v.push(format!("volume={:.3}", c.volume / 100.0)); }
    if c.level { v.push("loudnorm=I=-16:TP=-1.5:LRA=11".into()); }
    let k = c.kept(dur);
    if let (Some(a), Some(b)) = (k.first(), k.last()) {
        let (i, o) = (c.fade.0 * c.speed, c.fade.1 * c.speed);
        if i > 0.0 { v.push(format!("afade=t=in:st={:.3}:d={i:.3}", a.0)); }
        if o > 0.0 { v.push(format!("afade=t=out:st={:.3}:d={o:.3}", (b.1 - o).max(0.0))); }
    }
    if v.is_empty() { String::new() } else { format!("lavfi=[{}]", v.join(",")) }
}
