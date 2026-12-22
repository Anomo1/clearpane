//! Videos and sound: playing, the timeline, the waveform.
use super::*;
use crate::mpv::{Ev, Mpv};
use crate::wave::{self, Ask, Small, Thumbs, Wave, RATE, STEP};
use std::sync::atomic::AtomicBool;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::System::Power::*;

pub struct Track { pub id: i64, /// its number in the file
    pub ff: i64, pub sub: bool, pub name: String, pub on: bool }
type Bmp = (u32, ID2D1Bitmap1);

pub struct Media {
    pub m: Mpv,
    pub file: Option<PathBuf>,
    pub audio: bool,
    pub loaded: bool,
    /// there is something to see or hear
    pub ready: bool,
    /// the player's picture lies under ours
    attached: bool,
    pub pos: f64,
    pub pos_at: f64,
    pub dur: f64,
    pub paused: bool,
    pub eof: bool,
    /// Counts what was opened, so that late news about the file before is never taken for news about this one.
    load: u64,
    entry: i64,
    live: bool,
    waving: bool,
    pub info: Vec<(String, String)>,
    /// the drive is too slow at the moment
    starving: bool,
    cached: f64,
    pub speed: f64,
    pub size: (f64, f64),
    pub tracks: Vec<Track>,
    /// While the user drags the timeline: where to, and whether the player still works on the last wish.
    pub drag: Option<f64>,
    pub seeking: bool,
    sent_seek: f64,
    /// pressed since, for playing twice as fast while held
    press: Option<(f64, (f64, f64))>,
    fast: bool,
    undo_click: bool,
    title: String,
    by: String,
    comp_size: (u32, u32),
    sent_view: (f64, f64, f64),
    // sound
    wave: Arc<Mutex<Wave>>,
    wave_stop: Arc<AtomicBool>,
    pub wview: View,
    detail: Option<(usize, Vec<i16>)>,
    detail_asked: Option<(usize, usize)>,
    cover: Option<(Vec<u8>, usize, usize)>,
    cover_bmp: Option<ID2D1Bitmap1>,
    // timeline pictures
    pub thumbs: Option<Thumbs>,
    pub pics: HashMap<u32, (Vec<u8>, usize, usize)>,
    pub asked: std::collections::HashSet<u32>,
    pic_bmp: Option<Bmp>,
    /// what the editor has to know about the file
    pub kind: cp_core::clip::Facts,
    /// A phone stored it lying on its side.
    pub lying: bool,
    /// Asked whether it is still there, when, and how long we have really waited since. A sleeping computer does not count.
    ping: Option<f64>,
    waited: f64,
    next_ping: f64,
    /// when the file was open
    opened: f64,
    /// There is a picture in it that nobody can decode.
    blind: bool,
    /// without the graphics card
    pub soft: bool,
    // for tests
    pub seek_ms: f64,
}
impl Media {
    pub fn now(&self, t: f64) -> f64 { let p = if self.paused || self.eof || !self.ready || self.seeking || self.starving { self.pos } else { self.pos + (t - self.pos_at).clamp(0.0, 0.5) * self.speed }; if self.dur > 0.0 { p.clamp(0.0, self.dur) } else { p.max(0.0) } }
    /// For the info panel.
    pub fn facts(&self) -> Vec<(String, String)> {
        let mut v = vec![];
        if !self.audio { v.push(("Size".to_string(), format!("{} x {} px", self.size.0, self.size.1))); }
        if self.audio && !self.title.is_empty() { v.push(("Title".into(), self.title.clone())); }
        if self.audio && !self.by.is_empty() { v.push(("By".into(), self.by.clone())); }
        if self.dur > 0.0 { v.push(("Length".into(), clock(self.dur))); }
        v.extend(self.info.iter().cloned());
        v
    }
    /// Quarter turns. The player takes only whole numbers here and says nothing about others.
    pub fn turn(&self, t: u32) { self.m.put("video-rotate", &(t % 4 * 90).to_string()); }
    pub fn over(&self) -> bool { self.eof }
    pub fn quiet(&self) { let _ = self.m.command(&["set", "pause", "yes"]); }
    pub fn forget_bitmaps(&mut self) { self.cover_bmp = None; self.pic_bmp = None; }
}
impl Drop for Media { fn drop(&mut self) { self.wave_stop.store(true, Ordering::Relaxed); } }

pub const PICS: u32 = 160;
/// Longer ones continue where they stopped.
const LONG: f64 = 300.0;

pub fn clock(t: f64) -> String { let s = t.max(0.0) as u64; if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }
/// With thousandths, for copying.
pub fn exact(t: f64) -> String { let ms = (t.max(0.0) * 1000.0).round() as u64; format!("{}.{:03}", clock((ms / 1000) as f64), ms % 1000) }
fn places() -> Vec<(PathBuf, f64, u64)> { std::fs::read(crate::settings::dir().join("positions.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }

impl App {
    pub(super) fn playing(&self) -> Option<&Media> { self.media.as_ref().filter(|m| m.file.is_some() && m.file == self.shown) }
    pub(super) fn on_video(&self) -> bool { self.playing().is_some_and(|m| !m.audio) }
    pub(super) fn on_audio(&self) -> bool { self.playing().is_some_and(|m| m.audio) }
    /// Our own layer has to let the video below it through.
    pub(super) fn over_video(&self) -> bool { self.playing().is_some_and(|m| !m.audio && m.attached) }

    fn player(&mut self) -> std::result::Result<&mut Media, String> {
        if self.media.is_none() {
            let test = std::env::var_os("CLEARPANE_TEST").is_some();
            let (w, h) = (self.gfx.size.0.max(64), self.gfx.size.1.max(64));
            let cache = crate::settings::dir().join("shaders");
            let size = format!("{w}x{h}");
            let vol = format!("{}", self.set.volume);
            let mut o = vec![("vo", "gpu-next"), ("gpu-api", "d3d11"), ("gpu-context", "d3d11"), ("d3d11-output-mode", "composition"), ("d3d11-composition-size", size.as_str()), ("hwdec", "auto-safe"), ("keep-open", "yes"), ("keep-open-pause", "no"), ("volume", &vol), ("volume-max", "100"), ("gapless-audio", "weak"), ("audio-display", "no"), ("audio-client-name", "Clearpane"), ("background", "color"), ("sub-auto", "exact"), ("demuxer-max-bytes", "96MiB"), ("demuxer-max-back-bytes", "32MiB")];
            let cache = cache.to_string_lossy().into_owned();
            o.push(("gpu-shader-cache-dir", &cache));
            // Tests are silent.
            if test { o.push(("ao", "null")); }
            let m = Mpv::plain(&o)?;
            for (i, (n, f)) in [("time-pos", 5), ("duration", 5), ("pause", 3), ("eof-reached", 3), ("paused-for-cache", 3), ("demuxer-cache-time", 5), ("track-list/count", 4)].into_iter().enumerate() { m.observe(i as u64 + 1, n, f); }
            unsafe extern "C" fn wake(p: *mut std::ffi::c_void) { let _ = SetEvent(HANDLE(p)); }
            m.wakeup(wake, self.wake.0 as _);
            self.media = Some(Media { m, file: None, audio: false, loaded: false, ready: false, attached: false, pos: 0.0, pos_at: 0.0, dur: 0.0, paused: false, eof: false, load: 0, entry: -1, live: false, waving: false, info: vec![], starving: false, cached: 0.0, speed: 1.0, size: (0.0, 0.0), tracks: vec![], drag: None, seeking: false, sent_seek: 0.0, press: None, fast: false, undo_click: false, title: String::new(), by: String::new(), comp_size: (w, h), sent_view: (0.0, 0.0, 0.0), wave: Arc::default(), wave_stop: Arc::default(), wview: View::new(), detail: None, detail_asked: None, cover: None, cover_bmp: None, thumbs: None, pics: HashMap::new(), asked: Default::default(), pic_bmp: None, kind: Default::default(), lying: false, ping: None, waited: 0.0, next_ping: 0.0, opened: f64::MAX, blind: false, soft: false, seek_ms: 0.0 });
            self.mark("player");
        }
        Ok(self.media.as_mut().unwrap())
    }
    /// Gets everything ready for the first video while nobody waits for it.
    pub fn warm(&mut self) { if self.media.is_none() && self.player().is_ok() { let c = self.canvas_hex(); let m = self.media.as_ref().unwrap(); let _ = m.m.set("background-color", &c); let _ = m.m.set("force-window", "yes"); } }
    pub(super) fn media_theme(&self) { let c = self.canvas_hex(); if let Some(m) = &self.media { m.m.put("background-color", &c); } }
    /// Short clips start again by themselves.
    pub(super) fn loop_again(&self) { if let Some(m) = &self.media { let on = self.set.loop_short && !m.audio && m.dur > 0.0 && m.dur < 30.0 && self.panels.show_at.is_none(); m.m.put("loop-file", if on { "inf" } else { "no" }); } }
    fn canvas_hex(&self) -> String { let c = self.theme().canvas; format!("#{:02x}{:02x}{:02x}", (c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8, (c[2] * 255.0).round() as u8) }

    fn play(&mut self, path: PathBuf, audio: bool) {
        self.leave_media();
        let back = self.back_to.take().filter(|b| b.0 == path);
        let start = places().into_iter().find(|p| self.set.resume && folder::same(&p.0, &path)).map(|p| p.1).filter(|_| back.is_none());
        let auto = back.as_ref().map_or(self.set.autoplay || self.panels.show_at.is_some(), |b| !b.2);
        let (canvas, vol) = (self.canvas_hex(), self.set.volume);
        let soft = self.soft_film.as_ref() == Some(&path);
        let now = self.now();
        let turns = quarter(self.items.get(&path));
        if !audio && !self.set.seen_video { self.set.seen_video = true; self.keep_settings(); }
        let r = (|| {
            let m = self.player()?;
            (m.file, m.audio, m.loaded, m.ready, m.pos, m.dur, m.eof, m.starving, m.cached, m.speed, m.size) = (Some(path.clone()), audio, false, false, start.unwrap_or(0.0), 0.0, false, false, 0.0, 1.0, (0.0, 0.0));
            (m.drag, m.seeking, m.press, m.fast, m.undo_click, m.paused) = (None, false, None, false, false, !auto);
            m.load += 1;
            (m.entry, m.live, m.waving) = (-1, false, false);
            m.tracks.clear();
            m.info.clear();
            (m.kind, m.lying) = (Default::default(), false);
            (m.opened, m.blind, m.soft, m.next_ping) = (f64::MAX, false, soft, now + 0.5);
            m.m.put("hwdec", if soft { "no" } else { "auto-safe" });
            m.title.clear();
            m.by.clear();
            m.pics.clear();
            m.asked.clear();
            (m.cover, m.detail, m.detail_asked, m.sent_view) = (None, None, None, (0.0, 0.0, 0.0));
            m.forget_bitmaps();
            m.wave_stop.store(true, Ordering::Relaxed);
            m.wave = Arc::default();
            m.m.put("background-color", &canvas);
            m.m.set_soon("volume", vol);
            m.m.set_soon("speed", 1.0);
            m.turn(turns);
            m.m.put("loop-file", "no");
            for k in ["video-zoom", "video-pan-x", "video-pan-y"] { m.m.set_soon(k, 0.0); }
            if !audio { m.m.put("force-window", "yes"); }
            // Told to start at 0, the player jumps there, and films that know no exact jumps (TS) lose their first picture. So it is told nothing.
            let at = back.as_ref().map(|b| b.1).or(start).filter(|t| *t > 0.05).map_or("none".to_string(), |t| t.to_string());
            let o = format!("{}start={at},pause={},vid={}", crate::mpv::told(&path), if auto { "no" } else { "yes" }, if audio { "no" } else { "auto" });
            m.m.command_id(LOAD + m.load, &["loadfile", &path.to_string_lossy(), "replace", "-1", &o])
        })();
        if let Err(e) = r { self.media_failed(&path, says(&e)); return; }
        // Two songs at once are noise. Films side by side were asked for.
        if auto && !self.linked && !self.compare_soon { crate::win::post(&crate::win::others(self.hwnd), crate::win::Note::Pause); }
        if let Some(t) = start { self.say(&format!("Continues at {}", clock(t)), Some(("Start over", Act::StartOver)), 6.0); }
        if let Some(m) = &mut self.media { m.thumbs = None; }
        if audio { let s = self.px(320.0) as usize; self.small_player(path, s, s); }
        self.dirty = true;
    }
    /// A second, small player for cover art and the pictures of the timeline.
    pub(super) fn small_player(&mut self, path: PathBuf, w: usize, h: usize) {
        let (i, k) = (self.inbox.clone(), self.wake);
        let t = Thumbs::new(move |s| App::send(&i, k, Msg::Small(s)));
        t.ask(Ask::Open(path, w, h));
        if let Some(m) = &mut self.media { m.thumbs = Some(t); }
    }
    fn media_failed(&mut self, p: &Path, e: OpenError) {
        if let Some(it) = self.items.get_mut(p) { it.media = None; it.err = Some(e); }
        if let Some(m) = &mut self.media { (m.file, m.live, m.loaded) = (None, false, false); m.wave_stop.store(true, Ordering::Relaxed); let _ = m.m.command(&["stop"]); }
        self.awake(false, false);
        if let Some(s) = &self.keys { s.clear(); }
        self.dirty = true;
    }
    /// Remembers the place in long files before something else is opened.
    pub(super) fn leave_media(&mut self) {
        let now = self.now();
        let Some(m) = &mut self.media else { return };
        m.wave_stop.store(true, Ordering::Relaxed);
        let Some(f) = m.file.take() else { return };
        // If it is stuck, we want to know that also after the file is gone.
        m.next_ping = 0.0;
        if self.toast.as_ref().is_some_and(|t| t.text == BLIND) { self.toast = None; }
        let (p, d) = (m.now(now), m.dur);
        if m.loaded && d > LONG {
            std::thread::spawn(move || {
                static ONE: Mutex<()> = Mutex::new(());
                let _one = ONE.lock();
                let _all = crate::win::lock();
                let mut v = places();
                v.retain(|x| !folder::same(&x.0, &f));
                if p > 10.0 && p < d - 15.0 { v.push((f, p, 0)); }
                let n = v.len().saturating_sub(300);
                v.drain(..n);
                if let Ok(b) = serde_json::to_vec(&v) { let _ = crate::settings::write("positions.json", &b); }
            });
        }
        self.awake(false, false);
    }
    /// After a reset of the graphics driver the player needs a new device too. It goes on at the same place.
    pub(super) fn media_again(&mut self) {
        let now = self.now();
        let Some(m) = self.media.take() else { return };
        self.back_to = m.file.clone().map(|f| (f, m.drag.unwrap_or(m.now(now)), m.paused));
        if m.attached { let _ = self.comp.set_video(None); }
        // The next player knows nothing of what is being edited.
        self.ed_forget();
    }
    /// Stops the sound and takes the video away.
    pub(super) fn stop_media(&mut self) {
        self.leave_media();
        if let Some(m) = &mut self.media { let _ = m.m.command(&["stop"]); (m.ready, m.live, m.loaded) = (false, false, false); if std::mem::take(&mut m.attached) { let _ = self.comp.set_video(None); } m.thumbs = None; m.forget_bitmaps(); }
        if let Some(s) = &self.keys { s.clear(); }
    }
    fn awake(&self, on: bool, screen: bool) { unsafe { SetThreadExecutionState(if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED | if screen { ES_DISPLAY_REQUIRED } else { Default::default() } } else { ES_CONTINUOUS }); } }

    /// When to look after the player again. Only while it works for us: a paused film needs no attention.
    pub(super) fn player_due(&self) -> Option<f64> {
        let m = self.media.as_ref()?;
        if let Some(t) = m.ping { return Some(t + 0.5); }
        (m.next_ping == 0.0 || m.file.is_some() && (m.file != self.shown || !m.paused || m.seeking)).then_some(m.next_ping)
    }
    /// Damaged films can send the player round in circles for ever (hardware decoding of a broken HEVC header does). Then it hears nothing any more, not even that it should end.
    fn check_player(&mut self, now: f64) {
        const PATIENCE: f64 = 4.0;
        let due = self.player_due();
        let slow = self.slow;
        let Some(m) = &mut self.media else { return };
        match m.ping {
            None if due.is_some_and(|d| now >= d) => { (m.ping, m.waited, m.next_ping) = (Some(now), 0.0, f64::MAX); m.m.ask(PING, "pause"); }
            Some(t) if now >= t + 0.5 => { m.waited += (now - t).min(0.6); m.ping = Some(now); if m.waited >= PATIENCE { self.abandon_player(); return; } }
            _ => {}
        }
        // Open, but no picture comes.
        let Some(m) = &mut self.media else { return };
        if m.file.is_none() || m.audio || m.size.0 > 0.0 || !m.loaded || m.starving || slow { return; }
        let heard = m.tracks.iter().any(|t| !t.sub && t.on);
        if heard && m.ready && !m.blind && now - m.opened > 2.0 {
            m.blind = true;
            m.m.put("vid", "no");
            m.m.ask(m.load * 8 + 1, "track-list");
            self.say(BLIND, None, 8.0);
        } else if !heard && now - m.opened > 6.0 { if let Some(f) = m.file.clone() { self.media_failed(&f, says("there is no picture that can be shown")); } }
    }
    /// The stuck player is left behind, at the lowest priority, until the window closes. Ending it would wait for ever.
    fn abandon_player(&mut self) {
        let Some(mut m) = self.media.take() else { return };
        m.wave_stop.store(true, Ordering::Relaxed);
        m.thumbs = None;
        m.forget_bitmaps();
        if m.attached { let _ = self.comp.set_video(None); }
        let file = m.file.take();
        let again = !m.soft;
        std::mem::forget(m);
        calm_cores();
        self.stuck = true;
        self.ed_forget();
        self.awake(false, false);
        let Some(f) = file else { return };
        if self.cur.as_ref() != Some(&f) { return; }
        // The next turn of the loop opens it again, this time without the graphics card.
        if again { if self.shown.as_ref() == Some(&f) { self.shown = None; } self.soft_film = Some(f); } else { self.media_failed(&f, says("this film is too damaged")); }
        self.dirty = true;
    }
    /// Runs on every turn of the main loop, also while the window is minimised.
    pub(super) fn media_tick(&mut self) {
        self.media_events();
        let now = self.now();
        self.check_player(now);
        // Held long enough: twice as fast until the button comes up.
        if let Some(m) = &mut self.media { if !m.fast && !m.paused && m.press.is_some_and(|p| now - p.0 > 0.35) { m.fast = true; m.m.set_soon("speed", 2.0); self.dirty = true; } }
        let Some(cur) = self.cur.clone() else { if self.media.as_ref().is_some_and(|m| m.file.is_some()) { self.stop_media(); } return };
        let kind = self.items.get(&cur).and_then(|i| i.media);
        let Some(audio) = kind else {
            // A photo took its place.
            if self.shown.as_ref() == Some(&cur) && self.media.as_ref().is_some_and(|m| m.file.is_some() || m.attached) { self.stop_media(); self.dirty = true; }
            return;
        };
        if self.held_off.as_ref() == Some(&cur) { return; }
        if self.media.as_ref().is_none_or(|m| m.file.as_ref() != Some(&cur)) { self.play(cur, audio); return; }
        // The size comes a moment after the first frame.
        if self.shown.as_ref() != Some(&cur) && self.media.as_ref().is_some_and(|m| m.ready && (m.audio || m.size.0 > 0.0 && m.attached)) {
            self.shown = Some(cur);
            self.anim = None;
            self.gfx.drop_flat();
            self.fit_media();
            (self.waiting_first, self.waiting_sharp) = (false, false);
            self.mark("first drawn");
            self.mark("sharp drawn");
            self.last_move = now;
            self.prune();
            self.dirty = true;
        }
        self.film_tick();
        // The next song starts by itself.
        if self.on_audio() && !self.filming() && self.media.as_ref().is_some_and(|m| m.eof) && self.idx + 1 < self.list.len() { self.go(1); }
    }
    pub(super) fn turns(&self) -> u32 { quarter(self.shown_item()) }
    pub(super) fn fit_media(&mut self) {
        if self.filming() { return; }
        let t = self.turns();
        let Some(m) = &self.media else { return };
        let (w, h) = if t % 2 == 1 { (m.size.1, m.size.0) } else { m.size };
        self.view.grow = !m.audio;
        self.view.set_image(w.max(1.0), h.max(1.0));
    }
    pub(super) fn rotate_media(&mut self) { let t = self.turns(); if let Some(m) = &self.media { m.turn(t); } self.fit_media(); }

    fn media_events(&mut self) {
        let now = self.now();
        while let Some(e) = self.media.as_mut().and_then(|m| m.m.poll(0.0)) {
            let m = self.media.as_mut().unwrap();
            let load = m.load;
            match e {
                Ev::Entry(i, n) => if i == LOAD + load { m.entry = n; },
                Ev::Reply(i, false) if i == LOAD + load => if let Some(f) = m.file.clone() { self.media_failed(&f, says("it cannot be opened")) },
                Ev::Start(n) => m.live = n == m.entry && m.file.is_some(),
                Ev::End(n, Some((code, e))) => if n == m.entry { if let Some(f) = m.file.clone() { self.media_failed(&f, if code == NO_SOUND { OpenError::NoSound } else { says(&e) }) } },
                Ev::Redirect(n) => if n == m.entry { if let Some(f) = m.file.clone() { self.media_failed(&f, says("this is a list of other files")) } },
                Ev::Reply(FRAME, ok) => self.frame_saved(ok),
                Ev::Text(PING, _) => (m.ping, m.next_ping) = (None, now + 2.0),
                // From here on only news about the file we want now.
                _ if !m.live => continue,
                Ev::Num(1, v) => { if !m.seeking { (m.pos, m.pos_at) = (v, now); } }
                Ev::Num(2, v) => self.length(v),
                Ev::Num(3, v) => { m.pos = m.now(now); m.pos_at = now; m.paused = v != 0.0; self.media_state(); }
                Ev::Num(4, v) => { m.eof = v != 0.0; self.media_state(); }
                Ev::Num(5, v) => m.starving = v != 0.0,
                Ev::Num(6, v) => m.cached = v,
                Ev::Num(7, _) if m.loaded => m.m.ask(load * 8 + 1, "track-list"),
                Ev::Loaded => { (m.loaded, m.opened) = (true, now); for (i, k) in [(0, "metadata"), (1, "track-list"), (2, "duration")] { m.m.ask(load * 8 + i, k); } }
                Ev::Reconfig => for (i, k) in [(3, "video-dec-params"), (4, "display-swapchain")] { m.m.ask(load * 8 + i, k); },
                Ev::Text(i, Some(t)) if i / 8 == load => self.media_answer(i % 8, &t),
                Ev::Restart => {
                    if m.seeking { m.seek_ms = (now - m.sent_seek) * 1e3; }
                    m.seeking = false;
                    if m.loaded { m.ready = true; }
                    // The pointer went on while the last place was looked up.
                    if let Some(d) = m.drag { if (d - m.pos).abs() > 0.05 { self.seek(d, false); } }
                }
                _ => {}
            }
            // Redraw only what can be seen: hidden controls need no new frames while a film plays.
            if self.alpha > 0.0 || self.on_audio() || !matches!(e_kind(&self.media), Some(true)) { self.dirty = true; }
        }
    }
    fn length(&mut self, v: f64) { let Some(m) = &mut self.media else { return }; if m.dur == v { return; } m.dur = v; m.wview.iw = v.max(0.01) * RATE as f64; m.wview.ih = 1.0; m.wview.fit_now(); self.loop_again(); }
    /// Answers to questions about the open file. The window never waits for the player.
    fn media_answer(&mut self, what: u64, t: &str) {
        let j: serde_json::Value = serde_json::from_str(t).unwrap_or_default();
        let Some(m) = &mut self.media else { return };
        match what {
            0 => {
                let by = |k: &str| j.as_object().and_then(|o| o.iter().find(|x| x.0.eq_ignore_ascii_case(k))).and_then(|x| x.1.as_str()).map(|s| s.replace(['\n', '\r'], " ")).filter(|s| !s.trim().is_empty());
                m.title = by("title").unwrap_or_default();
                m.by = [by("artist"), by("album")].into_iter().flatten().collect::<Vec<_>>().join(", ");
                self.media_state();
            }
            1 => {
                let list = j.as_array().cloned().unwrap_or_default();
                let on = |t: &serde_json::Value, kind: &str| t["type"] == kind && t["selected"] == true;
                let mut mute = false;
                // A film container with nothing but sound in it is sound.
                if !m.audio && (m.blind || !list.iter().any(|t| on(t, "video"))) { m.audio = true; mute = !m.blind && list.iter().any(|t| t["type"] == "video" && t["albumart"] != true && t["image"] != true); }
                m.tracks = list.iter().take(200).filter_map(|t| {
                    let g = |k: &str| t[k].as_str().map(|s| s.to_string());
                    let sub = match t["type"].as_str()? { "sub" => true, "audio" => false, _ => return None };
                    let id = t["id"].as_i64()?;
                    let name = match (g("title"), g("lang").map(|l| language(&l))) { (Some(t), Some(l)) => format!("{t} ({l})"), (Some(t), None) => t, (None, Some(l)) => l, _ => format!("Track {id}") };
                    Some(Track { id, ff: t["ff-index"].as_i64().unwrap_or(0), sub, name: name.chars().take(60).collect(), on: t["selected"] == true })
                }).collect();
                m.info.clear();
                (m.kind.video, m.kind.fps) = (None, 0.0);
                for t in &list {
                    let name = t["codec"].as_str().unwrap_or("").to_string();
                    if on(t, "video") && t["albumart"] != true && t["image"] != true { (m.kind.video, m.kind.vcodec, m.kind.fps) = (t["ff-index"].as_i64(), name, t["demux-fps"].as_f64().unwrap_or(0.0)); }
                    else if on(t, "audio") { (m.kind.acodec, m.kind.rate) = (name, t["demux-samplerate"].as_f64().unwrap_or(0.0) as u32); }
                    let codec = readable(t["codec"].as_str().unwrap_or(""));
                    if on(t, "video") && !m.audio { let f = t["demux-fps"].as_f64().unwrap_or(0.0); m.info.push(("Video".into(), if f > 0.0 { format!("{codec}, {} fps", (f * 100.0).round() / 100.0) } else { codec })); }
                    else if on(t, "audio") {
                        let mut s = codec;
                        if let Some(r) = t["demux-samplerate"].as_f64() { s += &format!(", {} kHz", r / 1000.0); }
                        match t["demux-channel-count"].as_i64() { Some(1) => s += ", mono", Some(2) => s += ", stereo", Some(n) => s += &format!(", {n} channels"), None => {} }
                        m.info.push(("Sound".into(), s));
                    }
                }
                if m.audio && !m.waving {
                    (m.ready, m.waving) = (true, true);
                    let (i, w) = (self.inbox.clone(), self.wake);
                    m.wave_stop.store(true, Ordering::Relaxed);
                    m.wave_stop = Arc::default();
                    m.wave = wave::start(m.file.clone().unwrap_or_default(), m.wave_stop.clone(), move || App::send(&i, w, Msg::Redraw));
                }
                if mute { self.say(BLIND, None, 8.0); }
                self.media_state();
            }
            2 => if let Some(v) = t.parse().ok().filter(|v| *v > 0.0) { self.length(v); },
            3 => {
                let n = |k: &str| j[k].as_f64().unwrap_or(0.0);
                (m.kind.matrix, m.kind.hdr, m.lying) = (j["colormatrix"].as_str().unwrap_or("").into(), matches!(j["gamma"].as_str(), Some("pq" | "hlg")), n("rotate") as i64 % 180 == 90);
                // Phones store upright films lying down and say so.
                let s = if n("rotate") as i64 % 180 == 90 { (n("dh"), n("dw")) } else { (n("dw"), n("dh")) };
                if s.0 > 0.0 && s.1 > 0.0 && s != m.size { m.size = s; if self.shown == m.file { self.fit_media(); } }
            }
            4 => if let Some(p) = t.parse::<i64>().ok().filter(|p| *p != 0) { if self.comp.set_video(Some(p as _)).is_ok() { self.media.as_mut().unwrap().attached = true; } },
            _ => {}
        }
        self.dirty = true;
    }
    /// Windows should not sleep during a film, and its media keys should know what plays.
    fn media_state(&mut self) {
        let Some(m) = &self.media else { return };
        let on = m.file.is_some() && !m.paused && !m.eof;
        self.awake(on, !m.audio);
        if m.file.is_none() { return; }
        if std::env::var_os("CLEARPANE_TEST").is_some() || !m.loaded { return; }
        if self.keys.is_none() { let (i, w) = (self.inbox.clone(), self.wake); self.keys = crate::mediakeys::Keys::new(self.hwnd, move |a| App::send(&i, w, Msg::Do(a))).ok(); }
        let name = m.file.as_ref().and_then(|f| f.file_stem()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(k) = &self.keys { k.show(if m.title.is_empty() { &name } else { &m.title }, &m.by, m.audio, on); }
    }
    // ---------------------------------------------------------------- what the user does

    pub(super) fn seek(&mut self, t: f64, exact: bool) {
        let now = self.now();
        let Some(m) = &mut self.media else { return };
        let t = if m.dur > 0.0 { t.clamp(0.0, m.dur) } else { t.max(0.0) };
        // One wish at a time. The newest one follows when the player is done.
        if m.seeking && !exact && now - m.sent_seek < 1.0 { return; }
        (m.seeking, m.sent_seek, m.pos, m.pos_at, m.eof) = (true, now, t, now, false);
        let _ = m.m.command(&["seek", &format!("{t:.4}"), if exact { "absolute+exact" } else { "absolute+keyframes" }]);
        self.dirty = true;
    }
    pub(super) fn toggle_play(&mut self) {
        let Some(m) = &mut self.media else { return };
        // At the end, play means from the beginning.
        if m.eof { if m.paused { m.paused = false; m.m.put("pause", "no"); } self.seek(0.0, true); return; }
        m.paused = !m.paused;
        let _ = m.m.command(&["set", "pause", if m.paused { "yes" } else { "no" }]);
        if self.linked { crate::win::post(&crate::win::others(self.hwnd), crate::win::Note::Play(!m.paused)); }
        self.dirty = true;
    }
    pub(super) fn set_volume(&mut self, v: f64, say: bool) {
        // Fine wheels move it in small steps, so nothing is rounded here.
        self.set.volume = v.clamp(0.0, 100.0);
        self.muted = false;
        let v = self.set.volume;
        if let Some(m) = &self.media { m.m.set_soon("volume", v); let _ = m.m.command(&["set", "mute", "no"]); }
        if say && self.toast.as_ref().is_none_or(|t| t.action.is_none()) { self.say(&format!("Volume {v:.0}%"), None, 1.0); }
        self.save_settings_at = self.now() + 1.0;
        self.dirty = true;
    }
    pub(super) fn media_act(&mut self, a: Act) {
        let now = self.now();
        let Some(m) = &mut self.media else { return };
        match a {
            Act::Play => if self.filming() { self.film_play() } else { self.toggle_play() },
            Act::Skip(s) => { let t = m.now(now) + s as f64; let t = if m.dur > 0.0 { t.min(m.dur - 0.05) } else { t }; self.seek(t, true); }
            Act::Frame(fwd) => { m.paused = true; let _ = m.m.command(&[if fwd { "frame-step" } else { "frame-back-step" }]); }
            Act::Mute => { self.muted = !self.muted; let t = if self.muted { "yes" } else { "no" }; let _ = m.m.command(&["set", "mute", t]); }
            Act::Speed(i) => { m.pos = m.now(now); m.pos_at = now; m.speed = SPEEDS[i as usize % SPEEDS.len()]; let s = m.speed; m.m.set_soon("speed", s); }
            Act::SpeedMenu => { let s = m.speed; let v = SPEEDS.iter().enumerate().rev().map(|(i, x)| mi(&format!("{x}x"), "", Act::Speed(i as u8)).map(|mut i| { i.on = *x == s; i })).collect(); self.menu_above(Act::SpeedMenu, v); }
            Act::TrackMenu => {
                let mut v = vec![];
                let subs: Vec<&Track> = m.tracks.iter().filter(|t| t.sub).collect();
                let sound: Vec<&Track> = m.tracks.iter().filter(|t| !t.sub).collect();
                let item = |t: &Track| mi(&t.name, "", Act::Track(t.sub, t.id)).map(|mut i| { i.on = t.on; i });
                if !subs.is_empty() { v.push(mi("No subtitles", "", Act::Track(true, 0)).map(|mut i| { i.on = subs.iter().all(|t| !t.on); i })); v.extend(subs.iter().map(|t| item(t))); }
                if sound.len() > 1 { if !v.is_empty() { v.push(None); } v.extend(sound.iter().map(|t| item(t))); }
                self.menu_above(Act::TrackMenu, v);
            }
            Act::Track(sub, id) => { let _ = m.m.command(&["set", if sub { "sid" } else { "aid" }, &if id == 0 { "no".into() } else { id.to_string() }]); for t in m.tracks.iter_mut().filter(|t| t.sub == sub) { t.on = t.id == id; } }
            Act::StartOver => { self.toast = None; self.seek(0.0, true); }
            _ => {}
        }
        self.dirty = true;
    }
    fn menu_above(&mut self, a: Act, v: Vec<Option<MenuItem>>) { self.spot = None; self.ui_more = false; let r = self.ui.find(&a).map(|w| w.r).unwrap_or_default(); self.open_menu((r.x, r.y - self.px(8.0)), true, v); }

    /// A slider was touched: position 0 to 1. `done` when the button came up.
    pub(super) fn slide(&mut self, a: &Act, k: f64, done: bool) {
        match a {
            Act::Seek => {
                let Some(m) = &mut self.media else { return };
                let t = if m.audio { let x = self.ui.find(&Act::Seek).map_or(0.0, |w| w.r.x as f64 + k * w.r.w as f64); m.wview.to_img((x, 0.0)).0 / RATE as f64 } else { k * m.dur };
                let t = t.clamp(0.0, m.dur);
                m.drag = (!done).then_some(t);
                // The exact frame after letting go. Sound has no frames to wait for.
                let exact = done || m.audio;
                self.seek(t, exact);
            }
            Act::Volume => self.set_volume(k * 100.0, false),
            _ => {}
        }
    }
    /// The mouse on the picture itself: click, double click, hold.
    pub(super) fn media_down(&mut self, p: (f64, f64), double: bool) {
        let now = self.now();
        if double && self.on_video() {
            // The first click already paused. Take that back and go full screen.
            if self.media.as_mut().is_some_and(|m| std::mem::take(&mut m.undo_click)) { self.toggle_play(); }
            self.fullscreen();
            return;
        }
        if let Some(m) = &mut self.media { m.press = Some((now, p)); m.undo_click = false; }
        if self.on_video() && !self.view.fitted { self.view.drag_start(p); }
    }
    pub(super) fn media_moved(&mut self, p: (f64, f64)) { if let Some(m) = &mut self.media { if !m.fast && m.press.is_some_and(|q| (q.1 .0 - p.0).abs() > 4.0 || (q.1 .1 - p.1).abs() > 4.0) { m.press = None; } } }
    pub(super) fn media_up(&mut self) -> bool {
        let Some(m) = &mut self.media else { return false };
        let was = m.press.take().is_some();
        if std::mem::take(&mut m.fast) { let s = m.speed; m.m.set_soon("speed", s); self.dirty = true; return true; }
        // A double click takes the first click back, but not the start of a film that was over.
        if was { let over = self.media.as_ref().is_some_and(|m| m.eof); self.toggle_play(); if let Some(m) = &mut self.media { m.undo_click = !over; } }
        was
    }
    pub(super) fn media_key(&mut self, v: VIRTUAL_KEY, ctrl: bool) -> Option<Act> {
        self.playing()?;
        Some(match v {
            VK_SPACE | VK_K => Act::Play,
            VK_LEFT if !ctrl => Act::Skip(-5),
            VK_RIGHT if !ctrl => Act::Skip(5),
            VK_OEM_COMMA if self.on_video() => Act::Frame(false),
            VK_OEM_PERIOD if self.on_video() => Act::Frame(true),
            VK_M => Act::Mute,
            VK_UP | VK_DOWN => { let d = if v == VK_UP { 5.0 } else { -5.0 }; self.set_volume(self.set.volume + d, true); Act::Nothing }
            _ => return None,
        })
    }
    pub(super) fn media_wheel(&mut self, d: f64, p: (f64, f64), ctrl: bool, sideways: bool) -> bool {
        if self.playing().is_none() { return false; }
        if self.on_audio() && (ctrl || sideways) { let m = self.media.as_mut().unwrap(); if sideways { m.wview.pan(-d, 0.0) } else { m.wview.wheel(d, (p.0, 0.0)) } return true; }
        if ctrl || sideways { return false; }
        self.set_volume(self.set.volume + d / 120.0 * 5.0, true);
        true
    }
    pub(super) fn media_position(&self, p: (f64, f64)) -> Option<String> {
        let m = self.playing()?;
        let f = m.file.as_ref()?.display();
        if m.audio {
            let on = self.ui.find(&Act::Seek).is_some_and(|w| w.r.has(p));
            let t = if on { m.wview.to_img(p).0 / RATE as f64 } else { m.now(self.now()) };
            return Some(format!("\"{f}\" at {} (of {})", exact(t), exact(m.dur)));
        }
        let (x, y) = self.view.to_img(p);
        let at = if x >= 0.0 && y >= 0.0 && x < self.view.iw && y < self.view.ih { format!(", x={}, y={} (picture is {} x {} px, counted from the top left)", x as usize, y as usize, self.view.iw, self.view.ih) } else { String::new() };
        Some(format!("\"{f}\" at {} of {}{at}", exact(m.now(self.now())), exact(m.dur)))
    }
    /// The frame on screen, without subtitles, to the clipboard.
    pub(super) fn copy_frame(&mut self) {
        let Some(m) = &self.media else { return };
        let _ = m.m.command_id(FRAME, &["screenshot-to-file", &crate::settings::dir().join(format!("frame-{}.png", std::process::id())).to_string_lossy(), "video"]);
    }
    fn frame_saved(&mut self, ok: bool) {
        let (i, w) = (self.inbox.clone(), self.wake);
        std::thread::spawn(move || {
            let f = crate::settings::dir().join(format!("frame-{}.png", std::process::id()));
            let p = std::fs::read(&f).ok().filter(|_| ok).and_then(|b| cp_core::decode::png_pixels(&b));
            let _ = std::fs::remove_file(&f);
            App::send(&i, w, match p { Some((px, pw, ph)) => Msg::Clipboard(shellops::prepare(&shellops::Clip { text: None, files: &[], image: Some((&px, pw, ph)) }), "Frame copied"), None => Msg::Say("This frame could not be copied.".into()) });
        });
    }
    pub(super) fn got_small(&mut self, s: Small) {
        let Some(m) = &mut self.media else { return };
        if m.file.as_ref() != Some(&s.file) { return; }
        if s.n == u32::MAX { if m.audio { m.cover = Some((s.px, s.w, s.h)); m.cover_bmp = None; self.dirty = true; } return; }
        if m.pics.len() > 400 { m.pics.clear(); m.asked.clear(); }
        m.pics.insert(s.n, (s.px, s.w, s.h));
        m.pic_bmp = None;
        self.dirty = true;
    }

    // ---------------------------------------------------------------- drawing

    /// Before every frame: the player has to know the size of the window and the zoom.
    pub(super) fn media_frame(&mut self) {
        let (size, moving) = (self.gfx.size, self.on_video());
        // The player fits the film into the whole window, we into what the panels leave.
        let (z, f) = (self.view.zoom, (self.view.vw / self.view.iw).min(self.view.vh / self.view.ih));
        let (sw, sh) = (self.view.iw * z, self.view.ih * z);
        let v = ((z / f).log2(), (self.view.off.0 - (self.view.vw - sw) / 2.0) / sw.max(1.0), (self.view.off.1 - (self.view.vh - sh) / 2.0) / sh.max(1.0));
        let Some(m) = &mut self.media else { return };
        if m.comp_size != size && size.0 > 1 { m.comp_size = size; let _ = m.m.command(&["set", "d3d11-composition-size", &format!("{}x{}", size.0, size.1)]); }
        if moving && m.sent_view != v { m.sent_view = v; m.m.set_soon("video-zoom", v.0); m.m.set_soon("video-pan-x", v.1); m.m.set_soon("video-pan-y", v.2); }
    }
    pub(super) fn media_moving(&mut self, dt: f64) -> bool {
        let (w, n) = (self.free_w() as f64 - self.editor_w() as f64, self.now());
        let pad = self.px(48.0) as f64;
        let audio = self.on_audio();
        let Some(m) = self.media.as_mut().filter(|_| audio) else { return false };
        m.wview.set_viewport(w, 1.0);
        if m.wview.inset != [pad, 0.0, pad, 0.0] { m.wview.set_inset([pad, 0.0, pad, 0.0]); }
        let go = m.wview.tick(dt);
        // Looking closely while it plays: the place being played stays in view.
        if !m.wview.fitted && !m.paused && !go && m.drag.is_none() { let x = m.wview.to_screen((m.now(n) * RATE as f64, 0.0)).0; if x > w - 2.0 * pad { m.wview.pan(-(x - 2.0 * pad), 0.0); } }
        go
    }
    /// When the next frame of a moving playhead is worth drawing.
    pub(super) fn media_deadline(&self) -> f64 {
        let Some(m) = self.playing() else { return self.media.as_ref().and_then(|m| m.press).map_or(f64::MAX, |p| p.0 + 0.36) };
        let hold = m.press.filter(|_| !m.fast).map_or(f64::MAX, |p| p.0 + 0.36);
        if m.paused || m.eof || m.dur <= 0.0 || (!m.audio && self.alpha == 0.0) { return hold; }
        let per_px = if m.audio { 1.0 / (RATE as f64 * m.wview.zoom).max(1e-9) } else { m.dur / 600.0 };
        hold.min(self.last_frame + (per_px / m.speed).clamp(0.016, 0.25))
    }
    pub(super) fn media_bar_height(&self) -> f32 { if self.on_video() { self.px(28.0) } else { 0.0 } }

    /// The row of buttons for video and sound. Returns the upper edge.
    pub(super) fn media_bar(&mut self, p: &mut Painter, w: f32, h: f32) -> f32 {
        let now = p.now;
        let (muted, full, vol) = (self.muted, self.full.is_some(), self.set.volume);
        let Some(m) = self.playing() else { return h };
        let (audio, dur, pos, speed, stopped) = (m.audio, m.dur, m.drag.unwrap_or(m.now(now)), m.speed, m.paused || m.eof);
        let extra = m.tracks.iter().any(|t| t.sub) || m.tracks.iter().filter(|t| !t.sub).count() > 1;
        let (b, pad, sep) = (p.px(36.0), p.px(4.0), p.px(9.0));
        let total_w = (p.px(760.0)).min(w - p.px(32.0));
        let line = self.media_bar_height();
        let bh = b + 2.0 * pad + line;
        let r = Rect::new(((w - total_w) / 2.0).round(), h - p.px(16.0) - bh, total_w, bh);
        p.panel(r, 8.0);
        if !audio { self.timeline(p, Rect::new(r.x + p.px(12.0), r.y + p.px(6.0), r.w - p.px(24.0), p.px(24.0)), pos, dur); }
        let y = r.y + pad + line;
        let mut x = r.x + pad;
        p.icon_button(Rect::new(x, y, b, b), if stopped { icon::PLAY } else { icon::PAUSE }, Act::Play, if stopped { "Play" } else { "Pause" }, "Space", false, true);
        x += b + pad;
        let t = format!("{} / {}", clock(pos), if dur > 0.0 { clock(dur) } else { "live".into() });
        // Room for the widest digits, so nothing jumps while it counts.
        let tw = p.measure(&t.replace(|c: char| c.is_ascii_digit(), "0"), Font::Text) + p.px(8.0);
        let (c, q) = (p.t.text, p.t.quiet);
        p.text(Rect::new(x + p.px(4.0), y, tw, b), &t, Font::Text, c, Align::Left);
        x += tw + p.px(8.0);
        // from the right
        let mut e = r.right() - pad - b;
        p.icon_button(Rect::new(e, y, b, b), icon::MORE, Act::More, "More", "", self.menu.as_ref().is_some_and(|m| m.up) && self.ui_more, true);
        e -= b + pad;
        p.icon_button(Rect::new(e, y, b, b), if full { icon::UNFULL } else { icon::FULL }, Act::Fullscreen, if full { "Leave full screen" } else { "Full screen" }, "F", false, true);
        e -= sep;
        p.line_v(e + sep / 2.0 - pad / 2.0, y + p.px(8.0), b - p.px(16.0));
        e -= b;
        p.icon_button(Rect::new(e, y, b, b), icon::INFO, Act::Info, "Info", "I", self.info_on(), true);
        e -= b + pad;
        p.icon_button(Rect::new(e, y, b, b), icon::DELETE, Act::Delete, "Delete", "Del", false, true);
        if e - x > p.px(230.0) { e -= p.px(60.0) + pad; p.button(Rect::new(e, y + p.px(2.0), p.px(60.0), b - p.px(4.0)), "Edit", Act::Edit, "E", true, dur > 0.0); }
        if !audio && e - x > p.px(260.0) { e -= b + pad; p.icon_button(Rect::new(e, y, b, b), icon::ROTATE, Act::Rotate(true), "Rotate right", "R", false, true); }
        e -= sep;
        p.line_v(e + sep / 2.0 - pad / 2.0, y + p.px(8.0), b - p.px(16.0));
        if extra { e -= b; p.icon_button(Rect::new(e, y, b, b), icon::SUBS, Act::TrackMenu, "Subtitles and languages", "", false, true); e -= pad; }
        let sw = p.px(48.0);
        e -= sw;
        let sr = Rect::new(e, y, sw, b);
        let s = p.add(Widget { r: sr, act: Act::SpeedMenu, role: Role::Button, name: "Speed".into(), key: "", enabled: true, tip: true, on: false, value: 0.0 });
        p.state(sr, 4.0, s);
        p.text(sr, &format!("{speed}x"), Font::Text, if speed == 1.0 { q } else { c }, Align::Center);
        // volume takes what is left
        p.icon_button(Rect::new(x, y, b, b), if muted || vol == 0.0 { icon::MUTE } else { icon::VOLUME }, Act::Mute, if muted { "Sound on" } else { "Mute" }, "M", false, true);
        x += b + pad;
        let vw = (e - x - p.px(16.0)).min(p.px(96.0));
        if vw > p.px(40.0) { p.slider(Rect::new(x + p.px(4.0), y, vw, b), Act::Volume, "Volume", if muted { 0.0 } else { vol as f32 / 100.0 }); }
        r.y
    }

    fn timeline(&mut self, p: &mut Painter, r: Rect, pos: f64, dur: f64) {
        let k = if dur > 0.0 { (pos / dur) as f32 } else { 0.0 };
        let slow = self.slow;
        let (cached, hot) = (self.media.as_ref().map_or(0.0, |m| m.cached), p.ui.hot == Some(Act::Seek) || p.ui.down == Some(Act::Seek));
        // On slow drives a second reader would only be in the way.
        if !slow && dur > 0.0 && self.media.as_ref().is_some_and(|m| m.thumbs.is_none()) { if let Some(f) = self.shown.clone() { let (a, b) = (self.px(200.0) as usize, self.px(140.0) as usize); self.small_player(f, a, b); } }
        let s = p.slider_track(r, Act::Seek, "Position", k, if slow && dur > 0.0 { (cached / dur) as f32 } else { 0.0 });
        let _ = s;
        if !hot || dur <= 0.0 || self.menu.is_some() { return; }
        // Where the pointer is: the time and, when there is one, a picture.
        let at = ((self.mouse.0 as f32 - r.x) / r.w).clamp(0.0, 1.0);
        let t = at as f64 * dur;
        let n = (at * PICS as f32) as u32;
        let Some(m) = &mut self.media else { return };
        if m.asked.insert(n) { if let Some(x) = &m.thumbs { x.ask(Ask::At(n, (n as f64 + 0.5) / PICS as f64 * dur)); } }
        let near = m.pics.keys().copied().min_by_key(|x| x.abs_diff(n)).filter(|x| x.abs_diff(n) <= 12);
        let label = clock(t);
        let (tw, th) = (p.measure(&label, Font::Small) + p.px(16.0), p.px(24.0));
        let w = self.gfx.size.0 as f32;
        let (pw, ph) = near.map_or((0.0, 0.0), |i| { let x = &m.pics[&i]; (x.1 as f32, x.2 as f32) });
        let bw = tw.max(pw + p.px(8.0));
        let bh = th + if ph > 0.0 { ph + p.px(4.0) } else { 0.0 };
        let x = (r.x + at * r.w - bw / 2.0).clamp(p.px(8.0), (w - bw - p.px(8.0)).max(p.px(8.0))).round();
        let b = Rect::new(x, r.y - p.px(16.0) - bh, bw, bh);
        p.panel(b, 6.0);
        if let Some(i) = near {
            if m.pic_bmp.as_ref().is_none_or(|b| b.0 != i) { let x = &m.pics[&i]; m.pic_bmp = p.bitmap(&x.0, x.1, x.2).ok().map(|b| (i, b)); }
            if let Some((_, q)) = &m.pic_bmp { p.picture(Rect::new(b.x + ((bw - pw) / 2.0).round(), b.y + p.px(4.0), pw, ph), q); }
        }
        let c = p.t.text;
        p.text(Rect::new(b.x, b.bottom() - th, bw, th), &label, Font::Small, c, Align::Center);
    }

    /// The whole window for a sound: cover, names, and the sound itself.
    pub(super) fn paint_sound(&mut self, p: &mut Painter, w: f32, h: f32) {
        let now = p.now;
        let name = self.cur.as_ref().and_then(|f| f.file_stem()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (file, inbox, wake) = (self.shown.clone(), self.inbox.clone(), self.wake);
        let (mouse, hot) = (self.mouse, p.ui.hot == Some(Act::Seek) || p.ui.down == Some(Act::Seek));
        let Some(m) = &mut self.media else { return };
        let keep = std::mem::replace(&mut p.alpha, 1.0);
        let foot = p.px(84.0);
        let wh = p.px(160.0).min((h - foot) * 0.4).max(p.px(40.0));
        let wr = Rect::new(0.0, (h - foot - wh - p.px(24.0)).round(), w, wh.round());
        // ---- cover and names, as one group in the room above
        let room = wr.y - p.px(48.0);
        let side = p.px(320.0).min(room - p.px(88.0));
        let has = m.cover.is_some() && side >= p.px(72.0);
        let words = p.px(28.0) + if m.by.is_empty() { 0.0 } else { p.px(24.0) };
        let (cw, ch) = m.cover.as_ref().map_or((0.0, 0.0), |c| { let k = side / (c.1.max(c.2) as f32); ((c.1 as f32 * k).round(), (c.2 as f32 * k).round()) });
        let all = words + if has { ch + p.px(24.0) } else { 0.0 };
        let mut y = (p.px(48.0) + (room - all).max(0.0) / 2.0).round();
        if has {
            if m.cover_bmp.is_none() { let c = m.cover.as_ref().unwrap(); m.cover_bmp = p.bitmap(&c.0, c.1, c.2).ok(); }
            if let Some(b) = &m.cover_bmp { p.photo(Rect::new(((w - cw) / 2.0).round(), y, cw, ch), b); }
            y += ch + p.px(24.0);
        }
        let (t, q) = (p.t.text, p.t.quiet);
        let tr = Rect::new(p.px(48.0), y, w - p.px(96.0), p.px(28.0));
        if room > p.px(28.0) { p.plain(tr, if m.title.is_empty() { &name } else { &m.title }, Font::Title, t, Align::Center, false); }
        if !m.by.is_empty() && room > p.px(60.0) { p.plain(Rect::new(tr.x, y + p.px(30.0), tr.w, p.px(20.0)), &m.by, Font::Text, q, Align::Center, false); }
        // ---- the sound
        p.add(Widget { r: wr, act: Act::Seek, role: Role::Slider, name: "Position".into(), key: "", enabled: true, tip: false, on: false, value: if m.dur > 0.0 { (m.now(now) / m.dur) as f32 } else { 0.0 } });
        let (mid, half) = (wr.y + wr.h / 2.0, wr.h / 2.0 - 1.0);
        let v = &m.wview;
        let (x0, x1) = (v.to_screen((0.0, 0.0)).0.max(0.0).floor(), v.to_screen((m.dur * RATE as f64, 0.0)).0.min(w as f64).ceil());
        let head = v.to_screen((m.drag.unwrap_or(m.now(now)) * RATE as f64, 0.0)).0.round() as f32;
        let mut rest = q;
        rest[3] = 0.5;
        let per = 1.0 / v.zoom;
        let one = p.px(1.0).max(1.0);
        if per >= STEP as f64 / 2.0 {
            let wave = m.wave.lock().unwrap();
            let mut x = x0;
            while x < x1 {
                let a = v.to_img((x, 0.0)).0;
                let (lo, hi) = wave.range(a, a + per * one as f64).map_or((0.0, 0.0), |r| (r[0] as f32 / 32768.0, r[1] as f32 / 32768.0));
                let (a, b) = (mid - hi * half, mid - lo * half);
                p.fill(Rect::new(x as f32, a, one, (b - a).max(one)), 0.0, if (x as f32) < head { t } else { rest });
                x += one as f64;
            }
        } else {
            // So close that single samples count: fetch them exactly and join them with lines.
            let (a, b) = (v.to_img((0.0, 0.0)).0.max(0.0) as usize, (v.to_img((w as f64, 0.0)).0.max(0.0) as usize).min((m.dur * RATE as f64) as usize));
            let there = m.detail.as_ref().is_some_and(|d| d.0 <= a && d.0 + d.1.len() + 8 >= b);
            if !there {
                let from = a.saturating_sub(RATE) / RATE * RATE;
                let n = (b.saturating_sub(from) + RATE).max(RATE * 4).next_multiple_of(RATE);
                if m.detail_asked != Some((from, n)) { m.detail_asked = Some((from, n)); if let Some(f) = file { wave::detail(f, from, n, move |s| App::send(&inbox, wake, Msg::Samples(from, s))); } }
            }
            if let Some((from, s)) = &m.detail {
                let mut last: Option<(f32, f32)> = None;
                for i in a.max(*from)..(b + 2).min(from + s.len()) {
                    let q = (v.to_screen((i as f64 + 0.5, 0.0)).0 as f32, mid - s[i - from] as f32 / 32768.0 * half);
                    if let Some(l) = last { p.segment(l, q, p.px(1.5), if q.0 < head { t } else { rest }); }
                    if v.zoom > 8.0 { p.circle(q, p.px(2.0), if q.0 < head { t } else { rest }); }
                    last = Some(q);
                }
            }
        }
        p.fill(Rect::new(head - one, wr.y, 2.0 * one, wr.h), 0.0, p.t.accent);
        if hot && self.menu.is_none() && m.dur > 0.0 {
            let s = v.to_img((mouse.0, 0.0)).0 / RATE as f64;
            let label = if v.zoom * RATE as f64 > 100.0 { exact(s.clamp(0.0, m.dur)) } else { clock(s.clamp(0.0, m.dur)) };
            let tw = p.measure(&label, Font::Small) + p.px(16.0);
            p.fill(Rect::new(mouse.0 as f32, wr.y, one, wr.h), 0.0, q);
            let b = Rect::new((mouse.0 as f32 - tw / 2.0).clamp(p.px(8.0), (w - tw - p.px(8.0)).max(0.0)).round(), wr.y - p.px(32.0), tw, p.px(24.0));
            p.panel(b, 4.0);
            p.text(b, &label, Font::Small, t, Align::Center);
        }
        p.alpha = keep;
    }
    pub(super) fn got_samples(&mut self, from: usize, s: Vec<i16>) { if let Some(m) = &mut self.media { if m.detail_asked.is_some_and(|d| d.0 == from) { m.detail = Some((from, s)); self.dirty = true; } } }
    pub(super) fn media_json(&self) -> serde_json::Value {
        let Some(m) = &self.media else { return serde_json::Value::Null };
        let w = m.wave.lock().unwrap();
        serde_json::json!({ "rotate": m.m.i64("video-rotate"), "file": m.file, "audio": m.audio, "ready": m.ready, "pos": m.now(self.now()), "dur": m.dur, "paused": m.paused, "eof": m.eof, "speed": m.m.f64("speed"), "volume": m.m.f64("volume"), "size": [m.size.0, m.size.1], "title": m.title, "by": m.by, "pics": m.pics.len(), "cover": m.cover.as_ref().map(|c| (c.1, c.2)), "wave": w.samples, "wave_done": w.done, "seek_ms": m.seek_ms, "seeking": m.seeking, "real": m.m.f64("time-pos"), "frame": m.m.i64("estimated-frame-number"), "hwdec": m.m.str("hwdec-current"), "dropped": m.m.i64("frame-drop-count"), "tracks": m.tracks.iter().map(|t| (t.id, t.sub, t.name.clone(), t.on)).collect::<Vec<_>>(), "wzoom": m.wview.zoom, "detail": m.detail.as_ref().map(|d| d.1.len()), "attached": m.attached, "muted": self.muted })
    }
}
/// The threads of players that exist now only get time nobody else wants.
fn calm_cores() {
    use windows::Win32::System::{Diagnostics::ToolHelp::*, Threading::*};
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else { return };
        let mut t = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
        let mut more = Thread32First(s, &mut t).is_ok();
        while more {
            if t.th32OwnerProcessID == GetCurrentProcessId() {
                if let Ok(h) = OpenThread(THREAD_SET_INFORMATION | THREAD_QUERY_LIMITED_INFORMATION, false, t.th32ThreadID) {
                    if let Ok(d) = GetThreadDescription(h) { if d.to_string().is_ok_and(|n| n == "core") { let _ = SetThreadPriority(h, THREAD_PRIORITY_IDLE); } let _ = LocalFree(Some(HLOCAL(d.0 as _))); }
                    let _ = CloseHandle(h);
                }
            }
            more = Thread32Next(s, &mut t).is_ok();
        }
        let _ = CloseHandle(s);
    }
}
const BLIND: &str = "The picture of this film is damaged. Only its sound plays.";
const PING: u64 = 7002;
const FRAME: u64 = 7001;
const LOAD: u64 = 1 << 40;
/// The player's number for "no sound device".
const NO_SOUND: i32 = -14;
fn says(e: &str) -> OpenError { OpenError::Damaged(format!("The player says: {e}.")) }
/// Files say "nld" or "nl". People say Dutch.
/// What a language calls itself, for windows that do not speak English.
fn own_name(code: &str) -> Option<String> {
    const LONG: [(&str, &str); 26] = [("eng", "en"), ("nld", "nl"), ("dut", "nl"), ("fra", "fr"), ("fre", "fr"), ("deu", "de"), ("ger", "de"), ("spa", "es"), ("ita", "it"), ("por", "pt"), ("rus", "ru"), ("jpn", "ja"), ("kor", "ko"), ("zho", "zh"), ("chi", "zh"), ("pol", "pl"), ("lav", "lv"), ("lit", "lt"), ("est", "et"), ("swe", "sv"), ("ara", "ar"), ("hin", "hi"), ("tur", "tr"), ("ukr", "uk"), ("ces", "cs"), ("ell", "el")];
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SNATIVELANGUAGENAME};
    let c = LONG.iter().find(|l| l.0.eq_ignore_ascii_case(code)).map_or(code, |l| l.1);
    let mut b = [0u16; 80];
    let n = unsafe { GetLocaleInfoEx(&windows::core::HSTRING::from(c), LOCALE_SNATIVELANGUAGENAME, Some(&mut b)) };
    (n > 1).then(|| String::from_utf16_lossy(&b[..n as usize - 1])).filter(|s| !s.starts_with("Unknown"))
}
fn language(code: &str) -> String {
    if crate::lang::now() != "en" { if let Some(n) = own_name(code) { return n; } }
    const T: [(&str, &str); 44] = [("en", "English"), ("eng", "English"), ("nl", "Dutch"), ("nld", "Dutch"), ("dut", "Dutch"), ("fr", "French"), ("fra", "French"), ("fre", "French"), ("de", "German"), ("deu", "German"), ("ger", "German"), ("es", "Spanish"), ("spa", "Spanish"), ("it", "Italian"), ("ita", "Italian"), ("pt", "Portuguese"), ("por", "Portuguese"), ("ru", "Russian"), ("rus", "Russian"), ("ja", "Japanese"), ("jpn", "Japanese"), ("ko", "Korean"), ("kor", "Korean"), ("zh", "Chinese"), ("zho", "Chinese"), ("chi", "Chinese"), ("pl", "Polish"), ("pol", "Polish"), ("lv", "Latvian"), ("lav", "Latvian"), ("lt", "Lithuanian"), ("lit", "Lithuanian"), ("et", "Estonian"), ("est", "Estonian"), ("sv", "Swedish"), ("swe", "Swedish"), ("ar", "Arabic"), ("ara", "Arabic"), ("hi", "Hindi"), ("hin", "Hindi"), ("tr", "Turkish"), ("tur", "Turkish"), ("uk", "Ukrainian"), ("ukr", "Ukrainian")];
    let (main, rest) = code.split_once('-').map_or((code, ""), |x| x);
    T.iter().find(|t| t.0.eq_ignore_ascii_case(main)).map_or(code.to_string(), |t| if rest.is_empty() { t.1.into() } else { format!("{}, {rest}", t.1) })
}
pub const SPEEDS: [f64; 8] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 4.0];
fn e_kind(m: &Option<Media>) -> Option<bool> { m.as_ref().map(|m| m.ready) }
fn quarter(i: Option<&Item>) -> u32 { match i.map_or(1, |i| i.orientation) { 6 => 1, 3 => 2, 8 => 3, _ => 0 } }
/// "pcm_s16le" says nothing to people. "PCM 16-bit" does.
fn readable(c: &str) -> String {
    let Some(r) = c.strip_prefix("pcm_") else { return c.to_uppercase() };
    let bits: String = r.chars().skip(1).take_while(|c| c.is_ascii_digit()).collect();
    match r.chars().next() { Some('f') => format!("PCM {bits}-bit float"), Some(_) if !bits.is_empty() => format!("PCM {bits}-bit"), _ => r.to_uppercase() }
}
