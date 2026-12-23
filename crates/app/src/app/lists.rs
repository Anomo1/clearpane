//! What belongs to the open file, and how several windows live together.
use super::*;
use crate::folder::From;
use crate::win::{self, Note};

const ORDERS: [(&str, &str); 6] = [("explorer", "Like Explorer"), ("name", "By name"), ("newest", "Newest first"), ("oldest", "Oldest first"), ("largest", "Largest first"), ("mixed", "Mixed")];
/// Files that hold pictures: an ordinary zip, or a comic book, which is a zip with another name.
pub(super) fn archive(p: &Path) -> bool { matches!(cp_core::decode::ext_of(p).as_str(), "zip" | "cbz") }

impl App {
    // ---------------------------------------------------------------- windows

    /// A file from Explorer or from another program.
    pub(super) fn arrive(&mut self, p: PathBuf, t: Option<f64>) {
        let test = std::env::var_os("CLEARPANE_TEST").is_some() && std::env::var_os("CLEARPANE_WINDOWS").is_none();
        // Most tests are about one window.
        if test || self.visible && self.cur.as_ref().is_some_and(|c| folder::same(c, &p)) { return self.open(p, t); }
        let all = win::others(self.hwnd);
        let name = p.to_string_lossy().into_owned();
        // Open already: that window comes to the front.
        if all.iter().any(|h| win::ask(*h, win::HAS, &name)) { return; }
        let set = self.set_now();
        let played = cp_core::decode::is_played(&p);
        // A song or film goes to the player that is there, the front one first. Photos stay as they are.
        if played && set.one_player {
            for h in win::others(HWND::default()) {
                if h == self.hwnd { if self.is_player() { return self.open(p, t); } } else if win::ask(h, win::PLAY, &name) { return; }
            }
            // The player may still be starting: several songs opened at once belong in one window.
            if self.now() < self.player_by { self.song = Some((p, self.now() + 0.05)); return; }
        }
        if set.one_window && (!played || set.one_player) {
            let front = if self.visible { unsafe { GetForegroundWindow() } } else { HWND::default() };
            if self.visible && (front == self.hwnd || all.is_empty()) { return self.open(p, t); }
            if all.first().is_some_and(|h| win::ask(*h, win::OPEN, &name)) { return; }
            return self.open(p, t);
        }
        // An empty window is as good as a new one.
        if !self.visible || self.cur.is_none() { return self.open(p, t); }
        if !win::start(&["--window"], Some(&p)) { return self.open(p, t); }
        if played { self.player_by = self.now() + 3.0; }
    }
    /// Another window may have changed the settings since. A change of our own that is not in the file yet counts more.
    fn set_now(&self) -> Settings { if self.visible && self.save_settings_at < f64::MAX { self.set.clone() } else { Settings::load() } }
    /// Shows a song or film that may make place for the next one. Not while it is edited, compared or showing the overview.
    fn is_player(&self) -> bool { self.visible && !self.linked && !self.editing() && !self.grid_on() && !self.asking() && self.cur.as_ref().is_some_and(|c| cp_core::decode::is_played(c)) }
    /// Another window asks.
    pub(super) fn answer(&mut self, what: usize, p: PathBuf) -> bool {
        if !self.visible { return false; }
        match what {
            win::HAS if self.cur.as_ref().is_some_and(|c| folder::same(c, &p)) => { self.show(); true }
            win::OPEN => { self.open(p, None); true }
            win::PLAY if self.is_player() => { self.open(p, None); true }
            _ => false,
        }
    }
    pub(super) fn noted(&mut self, n: Note) {
        match n {
            Note::Pause => if self.playing().is_some_and(|m| !m.paused) { self.run(Act::Play); },
            // Everything that is being written is finished on the way out.
            Note::Quit => self.quit = true,
            Note::Link(on) => { if self.visible && self.linked != on { self.linked = on; let s = self.view.stand(); self.stood = (s.0 as f32, s.1 as f32, s.2 as f32); } }
            Note::View(z, x, y) => if self.linked && !self.editing() && self.shown.is_some() {
                self.view.stand_at((z as f64, x as f64, y as f64));
                let s = self.view.stand();
                // What we were told is not news for the others.
                self.stood = (s.0 as f32, s.1 as f32, s.2 as f32);
            },
            Note::Place(x, y, w, h) => { if self.full.is_some() { self.fullscreen(); } self.second = true; win::place(self.hwnd, x as i32, y as i32, w as i32, h as i32); }
            Note::Play(on) => if self.linked && self.playing().is_some_and(|m| m.paused == on) { self.toggle_play(); },
        }
        self.dirty = true;
    }
    /// Tells the linked windows where we stand, once something moved here.
    pub(super) fn tell_view(&mut self) {
        if !self.linked || self.editing() || self.cur != self.shown || self.shown.is_none() { return; }
        let s = self.view.stand();
        let s = (s.0 as f32, s.1 as f32, s.2 as f32);
        if (s.0 - self.stood.0).abs() < 1e-5 && (s.1 - self.stood.1).abs() < 1e-6 && (s.2 - self.stood.2).abs() < 1e-6 { return; }
        self.stood = s;
        win::post(&win::others(self.hwnd), Note::View(s.0, s.1, s.2));
    }
    pub(super) fn windows_tick(&mut self, now: f64) {
        if self.compare_soon && self.visible && !self.waiting_sharp { self.compare_soon = false; self.compare(); }
        if self.song.as_ref().is_some_and(|s| now >= s.1) { let p = self.song.take().unwrap().0; self.arrive(p, None); }
        if now < self.spare_at { return; }
        self.spare_at = f64::MAX;
        // While a file is being read, the PC has better things to do.
        if self.waiting_sharp && self.cur.is_some() { self.spare_at = now + 2.0; return; }
        let test = std::env::var_os("CLEARPANE_TEST").is_some() && std::env::var_os("CLEARPANE_WINDOWS").is_none();
        if self.visible && self.owner && self.set.stay_ready && !self.set.one_window && !test && win::start(&["--spare"], None) { self.spare_at = now + 60.0; }
    }
    /// All windows beside each other, zooming and moving as one. With only one window the next photo comes beside it.
    fn compare(&mut self) {
        let all = win::others(self.hwnd);
        if self.linked { self.linked = false; win::post(&all, Note::Link(false)); self.say("The windows move on their own again", None, 3.0); return; }
        if all.is_empty() {
            let n = if self.idx + 1 < self.list.len() { self.idx + 1 } else { self.idx.wrapping_sub(1) };
            let Some(p) = self.list.get(n).cloned() else { self.say("There is only one file in this folder. Open another one first.", None, 4.0); return };
            if !win::start(&["--window", "--compare"], Some(&p)) { self.say("The second window could not start", None, 4.0); }
            return;
        }
        self.linked = true;
        // The others follow the one where it was asked for.
        self.stood = (0.0, 0.0, 0.0);
        win::post(&all, Note::Link(true));
        win::arrange(self.hwnd, &all);
        self.say("The windows zoom and move together. Press C to end that.", None, 5.0);
    }

    // ---------------------------------------------------------------- lists

    /// Several files at once: this window goes through exactly these.
    pub(super) fn open_these(&mut self, v: Vec<PathBuf>) {
        let Some(first) = v.first().cloned() else { return };
        if self.editor.as_ref().is_some_and(|e| e.recipe.changed() || e.saving.is_some()) { return self.open(first, None); }
        self.from = if v.len() > 1 { From::Only(v) } else { From::Folder };
        self.open(first, None);
    }
    /// A file from somewhere else ends the special list.
    pub(super) fn stay_in(&mut self, p: &Path) {
        let ok = match &self.from { From::Folder => true, From::Tree(d) => p.starts_with(d), From::Only(l) => l.iter().any(|x| folder::same(x, p)) };
        if !ok { self.from = From::Folder; }
        if self.unpacking.as_ref().is_some_and(|u| u.0 != p) { self.unpacking.take().unwrap().1.store(true, Ordering::Relaxed); }
        self.drop_archive(p);
    }
    /// The file that was opened turned out to be a folder or an archive.
    pub(super) fn look_inside(&mut self, p: &Path) {
        let Some(Some(OpenError::Unsupported(k, None))) = self.items.get(p).map(|i| i.err.clone()) else { return };
        let (dir, zip) = (k == "Folder", archive(p));
        if !dir && !zip { return; }
        if zip { self.say("Unpacking", None, 600.0); }
        let (i, w, p, order) = (self.inbox.clone(), self.wake, p.to_path_buf(), self.asked_list);
        let stop = Arc::new(AtomicBool::new(false));
        if zip { self.unpacking = Some((p.clone(), stop.clone())); }
        std::thread::spawn(move || {
            let r = if dir { folder::inside(&p).map(|f| (From::Folder, f)).ok_or("There is nothing in this folder that Clearpane can show.".to_string()) } else {
                let d = crate::settings::dir().join(format!("archive-{}-{order}", std::process::id()));
                cp_core::archive::unpack(&p, &d, &stop).and_then(|_| folder::inside(&d).ok_or("There are no pictures in this archive.".to_string())).map(|f| (From::Tree(d.clone()), f)).inspect_err(|_| { let _ = std::fs::remove_dir_all(&d); })
            };
            App::send(&i, w, Msg::Into(p, r));
        });
    }
    pub(super) fn went_into(&mut self, p: PathBuf, r: std::result::Result<(From, PathBuf), String>) {
        if self.unpacking.as_ref().is_some_and(|u| u.0 == p) { self.unpacking = None; }
        // Somebody went on meanwhile.
        if self.cur.as_ref() != Some(&p) { if let Ok((From::Tree(d), _)) = r { std::thread::spawn(move || std::fs::remove_dir_all(d)); } return; }
        match r {
            Ok((from, f)) => { self.toast = None; // A comic book begins with its first page, a folder or a zip with everything that is in it.
                let many = cp_core::decode::ext_of(&p) != "cbz"; self.items.remove(&p); if self.shown.as_ref() == Some(&p) { self.shown = None; } self.list.clear(); if let From::Tree(d) = &from { self.unpacked = Some((p, d.clone())); } self.from = from; self.open(f, None); self.grid_soon = many; }
            Err(e) => { self.toast = None; if let Some(i) = self.items.get_mut(&p) { i.err = Some(OpenError::Io(e)); } }
        }
        self.dirty = true;
    }
    pub(super) fn in_archive(&self, p: &Path) -> bool { self.unpacked.as_ref().is_some_and(|u| p.starts_with(&u.1)) }
    /// The unpacked copies go once something else is open.
    fn drop_archive(&mut self, next: &Path) {
        if self.unpacked.is_some() && !self.in_archive(next) { let d = self.unpacked.take().unwrap().1; std::thread::spawn(move || for _ in 0..20 { if std::fs::remove_dir_all(&d).is_ok() || !d.exists() { return; } std::thread::sleep(std::time::Duration::from_millis(300)); }); }
    }

    pub(super) fn list_act(&mut self, a: Act) {
        match a {
            Act::NewWindow => { let p = self.cur.clone(); if !win::start(&["--window"], p.as_deref()) { self.say("The new window could not start", None, 4.0); } }
            Act::Compare => self.compare(),
            Act::CellWindow(i) => { let p = self.list.get(i).cloned(); if !win::start(&["--window"], p.as_deref()) { self.say("The new window could not start", None, 4.0); } }
            Act::KeepView => { self.set.keep_view ^= true; self.save_settings_at = self.now() + 0.3; self.say(if self.set.keep_view { "Zoom and place stay for the next photo" } else { "Every photo starts fitted to the window" }, None, 3.0); }
            Act::OnTop => { self.on_top ^= true; win::on_top(self.hwnd, self.on_top); self.say(if self.on_top { "This window stays on top" } else { "This window no longer stays on top" }, None, 2.5); }
            Act::Subfolders => {
                let Some(c) = self.cur.clone() else { return };
                self.from = match &self.from { From::Tree(d) if self.in_archive(d) => return, From::Tree(_) => From::Folder, _ => c.parent().map_or(From::Folder, |d| From::Tree(d.into())) };
                if self.from != From::Folder { self.say("Showing the subfolders too", None, 3.0); }
                self.relist(c);
            }
            Act::OrderMenu => {
                let r = self.ui.find(&Act::More).or(self.ui.find(&Act::OrderMenu)).map(|w| w.r).unwrap_or_default();
                let mut v: Vec<_> = ORDERS.iter().enumerate().map(|(i, o)| mi(o.1, "", Act::Order(i as u8))).collect();
                for (i, m) in v.iter_mut().flatten().enumerate() { m.on = self.set.order == ORDERS[i].0; }
                self.spot = None;
                self.open_menu((r.x, r.y - self.px(8.0)), true, v);
            }
            Act::Order(i) => { let o = ORDERS[i as usize % ORDERS.len()]; self.set.order = o.0.into(); self.save_settings_at = self.now() + 0.3; if let Some(c) = self.cur.clone() { self.relist(c); } }
            Act::SetOne(_) | Act::SetPlayer(_) => self.set_act(a),
            Act::Paste => {
                let (i, w, h) = (self.inbox.clone(), self.wake, self.hwnd.0 as usize);
                shellops::on_shell_thread(move || { let r = shellops::pasted(HWND(h as _)); App::send(&i, w, Msg::Pasted(r)); });
            }
            _ => {}
        }
        self.dirty = true;
    }
    pub(super) fn pasted(&mut self, r: std::result::Result<Vec<PathBuf>, String>) { match r { Ok(v) => self.open_these(v), Err(e) => self.say(&e, None, 4.0) } }
}
