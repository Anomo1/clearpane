//! The window: what is open, what is drawn, what a click does.
use crate::lang::tr;
use crate::act::Act;
use crate::folder;
use crate::gfx::{level_for, tiles_in, visible, Affine, Comp, Device, Gfx};
use crate::ipc;
use crate::settings::Settings;
use crate::shellops::{self, Deleted};
use crate::store::{self, turn_right, Anim, Item, News, Opener};
use crate::ui::{self, icon, Align, Font, Fonts, Painter, Rect, Role, Ui, Widget};
use cp_core::decode::OpenError;
use cp_core::loader::{Done, Loader};
use cp_core::pyramid::{Doc, Key, KEEP};
use cp_core::view::{Feel, View};
mod batch;
mod editor;
mod extras;
mod grid;
mod film;
mod edpanels;
mod marker;
mod files;
mod lists;
mod media;
mod panels;
mod preview;
mod sky;
mod spot;
use spot::Spot;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use windows::core::{Result, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Performance::QueryPerformanceCounter;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub enum Msg { News(News), Request(ipc::Request), Device(Result<Device>), /// for which file, the list, files that changed on disk, slow drive
    List(PathBuf, Vec<PathBuf>, Vec<PathBuf>, bool, u64), FolderChanged, /// a folder or an archive was opened: what belongs to it, the first file
    Into(PathBuf, std::result::Result<(folder::From, PathBuf), String>), Pasted(std::result::Result<Vec<PathBuf>, String>), Clipboard(shellops::Ready, &'static str), Say(String), /// colour of a spot
    Color(usize, usize, String), Redraw, Do(Act), /// copy, which files, where to
    Carry(bool, Vec<PathBuf>, PathBuf), Batch(u64, Box<batch::Report>), /// what was taken back, from where to where, what went wrong
    Back(batch::Undo, Vec<(PathBuf, PathBuf)>, Option<String>), /// a picture of the overview, the side it was made for
    Cell(PathBuf, u32, Option<(Vec<u8>, usize, usize)>), Update(std::result::Result<String, String>), Thumb(PathBuf, (Vec<u8>, usize, usize)), /// overviews: used, free on the drive
    Cache(u64, u64), CacheDir(PathBuf), SaveTo(PathBuf, PathBuf), Turned(PathBuf, u64, u8, store::Stamp, std::result::Result<bool, String>), Wish(crate::uia::Wish), Editing(PathBuf, std::result::Result<Arc<cp_core::render::Src>, String>), EditTo(PathBuf), /// number, file with the colours for the player
    Look(u64, String), LetGo(PathBuf), /// file, wished start, real start
    Real(PathBuf, i64, Option<f64>), Filmed(u64, PathBuf, Box<cp_core::recipe::Recipe>, PathBuf, std::result::Result<(), String>), Edited(PathBuf, std::result::Result<(), String>), Small(crate::wave::Small), Samples(usize, Vec<i16>), /// sky tags of a file
    SkyTags(PathBuf, std::result::Result<Option<cp_core::sky::Avm>, String>), /// file, question number, where a cut-out sits
    SkyPlaced(PathBuf, u64, std::result::Result<(cp_core::sky::Sky, Option<(f64, String)>), String>), SkyRows(u64, cp_core::sky::cat::Ask, cp_core::sky::net::Got) }

#[derive(Clone, Copy)]
pub struct Wake(pub usize);
impl Wake { pub fn set(&self) { unsafe { let _ = SetEvent(HANDLE(self.0 as _)); } } }
pub type Inbox = Arc<Mutex<Vec<Msg>>>;

pub fn qpc() -> i64 { let mut v = 0; unsafe { let _ = QueryPerformanceCounter(&mut v); } v }

struct FrameLog { t: f64, dt: f64, cpu: f64, zoom: f64, off: (f64, f64), missing: usize, part: [f64; 4] }

pub struct Toast { pub text: String, pub action: Option<(&'static str, Act)>, pub until: f64 }
pub struct MenuItem { pub label: String, pub key: &'static str, pub act: Act, pub enabled: bool, pub on: bool }
pub struct Menu { pub at: (f32, f32), pub up: bool, pub items: Vec<Option<MenuItem>>, /// The second column begins with this entry.
    pub split: usize }
pub fn mi(label: &str, key: &'static str, act: Act) -> Option<MenuItem> { Some(MenuItem { label: label.into(), key, act, enabled: true, on: false }) }

/// How fast a file comes in.
#[derive(Default)]
struct Pace { file: Option<PathBuf>, at: f64, done: u64, share: f64, whole: bool, /// bytes a second
    speed: f64, /// share of the whole a second
    rate: f64 }
impl Pace {
    fn words(&self) -> String {
        let mut v = vec![];
        if self.speed > 50_000.0 { v.push(format!("{:.*} MB/s", if self.speed < 1e7 { 1 } else { 0 }, self.speed / 1e6)); }
        let left = (1.0 - self.share) / self.rate.max(1e-9);
        if self.share > 0.02 && self.rate > 0.0 && left < 7200.0 { v.push(tr(&if left < 60.0 { format!("{:.0} s left", left.ceil().max(1.0)) } else { format!("{:.0} min left", (left / 60.0).ceil()) }).into_owned()); }
        v.join(", ")
    }
}

pub struct App {
    pub hwnd: HWND,
    pub gfx: Gfx,
    pub comp: Comp,
    pub view: View,
    pub loader: Arc<Loader>,
    opener: Arc<Opener>,
    inbox: Inbox,
    wake: Wake,
    pub set: Settings,
    /// The settings as they were read or written last.
    base: Settings,
    /// This process has the pipe: files that are opened anywhere arrive here.
    pub owner: bool,
    /// Start a hidden one for the next file at this time.
    spare_at: f64,
    /// A window for a song was started and will be there by this time. A song that arrives before that waits here.
    player_by: f64,
    song: Option<(PathBuf, f64)>,
    /// Another window was there before this one.
    second: bool,
    /// moves together with the other windows
    linked: bool,
    stood: (f32, f32, f32),
    pub compare_soon: bool,
    on_top: bool,
    pub from: folder::From,
    /// an archive and where its pictures were unpacked to
    unpacked: Option<(PathBuf, PathBuf)>,
    /// Undo was pressed while files were still on their way.
    undo_soon: bool,
    /// an archive that is being unpacked right now, and how to stop that
    unpacking: Option<(PathBuf, Arc<AtomicBool>)>,
    /// number of the last question for the list
    asked_list: u64,
    seed: u64,
    pub fonts: Option<Fonts>,
    pub ui: Ui,
    // files
    items: HashMap<PathBuf, Item>,
    list: Vec<PathBuf>,
    idx: usize,
    pub cur: Option<PathBuf>,
    /// What is really on screen. Stays the old picture until the new one can be shown.
    pub shown: Option<PathBuf>,
    forward: bool,
    slow: bool,
    watch: Option<folder::Watch>,
    building: u64,
    anim: Option<(PathBuf, Anim)>,
    anim_drawn: bool,
    // drawing
    tried: HashMap<(u64, Key), (u64, f64)>,
    soft_tiles: Vec<Done>,
    freq: f64,
    pub dirty: bool,
    last_frame: f64,
    period: f64,
    seen_version: u64,
    log: Vec<FrameLog>,
    marks: Vec<(&'static str, f64)>,
    t_open: f64,
    t_select: f64,
    waiting_first: bool,
    waiting_sharp: bool,
    pub visible: bool,
    pub scale: f32,
    // controls
    mouse: (f64, f64),
    inside: bool,
    last_move: f64,
    alpha: f32,
    pub toast: Option<Toast>,
    undo: Vec<batch::Undo>,
    grid: Option<grid::Grid>,
    /// The overview as it was, while a photo from it is open.
    grid_back: Option<grid::Grid>,
    /// A folder was opened: show all of it as soon as the list is there.
    grid_soon: bool,
    naming: Option<batch::Naming>,
    converting: Option<Vec<PathBuf>>,
    /// Files are being dragged out of this window, or were until this time.
    dragged: f64,
    /// Ask for missing tiles again at this time.
    retry_at: f64,
    saved: Vec<u64>,
    menu: Option<Menu>,
    ask_delete: Option<Vec<PathBuf>>,
    full: Option<(WINDOWPLACEMENT, i32)>,
    feel_test: bool,
    pressed_at: Option<(f64, f64)>,
    hidden_since: f64,
    pub quit: bool,
    /// Tests ask for the next frame as a file.
    capture: Option<PathBuf>,
    rough: usize,
    tip_shown: bool,
    media: Option<media::Media>,
    keys: Option<crate::mediakeys::Keys>,
    muted: bool,
    /// The open menu belongs to the More button.
    ui_more: bool,
    save_settings_at: f64,
    media_spot: Option<String>,
    /// where a film goes on after the graphics driver was reset: file, place, paused
    back_to: Option<(PathBuf, f64, bool)>,
    warm_at: f64,
    panels: panels::Panels,
    sky: sky::Skies,
    editor: Option<Box<editor::Editor>>,
    /// Edit was asked for while this picture was still being read.
    edit_soon: Option<PathBuf>,
    /// films that are being saved in the background
    savings: std::collections::BTreeMap<u64, film::Saving>,
    saves: u64,
    saved_at: Option<PathBuf>,
    /// what was done to a film that could not be saved
    unsaved: Vec<(PathBuf, cp_core::recipe::Recipe)>,
    quit_later: bool,
    pace: Pace,
    /// A player hangs in this process, so a fresh one takes over once the window is closed.
    stuck: bool,
    /// This film hung with the graphics card.
    soft_film: Option<PathBuf>,
    /// This film is being replaced, so it must not be opened now.
    held_off: Option<PathBuf>,
    thumb_queue: Option<std::sync::mpsc::Sender<(PathBuf, i32, bool)>>,
    uia: Option<crate::uia::Uia>,
    /// Contrast theme of Windows, when one is on.
    contrast: Option<ui::Theme>,
    /// How much larger the user wants text to be.
    larger: f32,
    dpi: f32,
    save_turns: bool,
    /// Threads that write files.
    writers: Vec<std::thread::JoinHandle<()>>,
    /// A turn that is written into the file at this time.
    turn_at: Option<(PathBuf, f64)>,
    /// Turns that are being written, with what is wanted last.
    turning: Arc<Mutex<HashMap<PathBuf, files::Turning>>>,
    /// What files were right after their turn was written.
    wrote: HashMap<PathBuf, store::Stamp>,
    /// Files we changed ourselves and how they look since then. Not news when the folder changes.
    ours: Arc<Mutex<HashMap<PathBuf, store::Stamp>>>,
    /// The question about the default viewer was looked into.
    default_seen: bool,
    /// what the open menu is about
    spot: Option<Spot>,
    /// Ctrl and Shift as a test wants them
    mods: Option<(bool, bool)>,
}

impl App {
    #[allow(clippy::too_many_arguments)]
    pub fn new(hwnd: HWND, comp: Comp, gfx: Gfx, inbox: Inbox, wake: Wake, freq: f64, set: Settings, opener: Arc<Opener>) -> App {
        let _ = cp_core::turnfile::JOURNAL.set(|t, p, begin| if begin { let _ = files::note_replace(t, p); } else { files::replaced(t); });
        std::thread::spawn(|| { files::finish_replace(); crate::win::sweep(&crate::settings::dir()); });
        let threads = std::thread::available_parallelism().map_or(8, |n| n.get());
        let loader = Loader::new(threads.saturating_sub(3).clamp(2, 13), Box::new(move || wake.set()));
        let mut a = App {
            hwnd, gfx, comp, view: View::new(), loader, opener, inbox, wake, base: set.clone(), set, owner: true, unpacking: None, undo_soon: false, spare_at: f64::MAX, player_by: 0.0, song: None, second: false, linked: false, stood: (0.0, 0.0, 0.0), compare_soon: false, on_top: false, from: Default::default(), unpacked: None, asked_list: 0, seed: qpc() as u64, fonts: None, ui: Ui::default(), items: HashMap::new(), list: vec![], idx: 0, cur: None, shown: None, forward: true, slow: false, watch: None, building: 0, anim: None, anim_drawn: false,
            tried: HashMap::new(), soft_tiles: vec![], freq, dirty: false, last_frame: 0.0, period: 1.0 / 60.0, seen_version: 0, log: vec![], marks: vec![], t_open: 0.0, t_select: 0.0, waiting_first: false, waiting_sharp: false, visible: false, scale: 1.0,
            mouse: (0.0, 0.0), inside: false, last_move: 0.0, alpha: 0.0, turning: Arc::default(), wrote: HashMap::new(), toast: None, undo: vec![], grid: None, grid_back: None, grid_soon: false, naming: None, converting: None, dragged: 0.0, retry_at: f64::MAX, saved: vec![], menu: None, ask_delete: None, full: None, feel_test: false, pressed_at: None, hidden_since: 0.0, quit: false, capture: None, rough: 0, tip_shown: false, media: None, edit_soon: None, savings: Default::default(), saves: 0, saved_at: None, unsaved: vec![], quit_later: false, pace: Pace::default(), stuck: false, soft_film: None, held_off: None, keys: None, muted: false, ui_more: false, save_settings_at: f64::MAX, media_spot: None, back_to: None, warm_at: 0.0, spot: None, mods: None, panels: Default::default(), sky: Default::default(), editor: None, thumb_queue: None, uia: None, contrast: None, larger: 1.0, dpi: 1.0, save_turns: std::env::var_os("CLEARPANE_TEST").is_none(), writers: vec![], turn_at: None, ours: Arc::default(), default_seen: false,
        };
        (a.panels.info, a.panels.strip) = (a.set.info, a.set.strip);
        a.apply_settings();
        a.screen_changed();
        a
    }
    pub fn keep_settings(&mut self) { self.set.save(&mut self.base); }
    pub fn now(&self) -> f64 { qpc() as f64 / self.freq }
    pub fn mark(&mut self, n: &'static str) { let t = (self.now() - self.t_open) * 1e3; self.marks.push((n, t)); }
    fn send(inbox: &Inbox, wake: Wake, m: Msg) { inbox.lock().unwrap().push(m); wake.set(); }
    pub fn start_feel_test(&mut self) { self.feel_test = true; self.show(); self.dirty = true; }
    /// The last thing before the process ends.
    pub fn leave(&mut self) { if let Some((p, _)) = self.song.take() { crate::win::start(&["--window"], Some(&p)); } self.stop_savings(); self.write_turn(); if self.save_settings_at < f64::MAX { self.keep_settings(); } self.stop_media(); if self.visible { self.remember_window(); self.hide(); } for w in self.writers.drain(..) { let _ = w.join(); } self.loader.shutdown(); }
    pub fn apply_settings(&mut self) {
        let mut f = [Feel::A, Feel::B, Feel::C][self.set.feel.min(2) as usize];
        f.step = f.step.powf(self.set.zoom_speed.clamp(0.25, 3.0));
        self.view.feel = f;
        let mut on = windows::core::BOOL(1);
        unsafe { let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as _), Default::default()); }
        self.view.animate = on.as_bool();
        use windows::Win32::UI::Accessibility::*;
        let mut hc = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
        unsafe { let _ = SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, Some(&mut hc as *mut _ as _), Default::default()); }
        self.contrast = (hc.dwFlags.0 & HCF_HIGHCONTRASTON.0 != 0 || self.set.theme == "contrast").then(ui::contrast);
        *self.opener.overviews.write().unwrap() = (self.set.cache_gb > 0.0).then(|| self.set.overviews());
    }
    pub fn theme_changed(&mut self) {
        crate::lang::choose(&self.set.language);
        self.apply_settings();
        let dark = windows::core::BOOL(self.theme().dark as i32);
        unsafe { let _ = windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(self.hwnd, windows::Win32::Graphics::Dwm::DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4); }
        self.media_theme();
        self.dirty = true;
    }
    pub fn theme(&self) -> ui::Theme { if let Some(c) = self.contrast { c } else if self.set.theme == "light" || (self.set.theme == "system" && system_light()) { ui::LIGHT } else { ui::DARK } }
    pub fn px(&self, v: f32) -> f32 { (v * self.scale).round() }
    fn screen_changed(&mut self) {
        unsafe {
            self.dpi = GetDpiForWindow(self.hwnd).max(96) as f32 / 96.0;
            self.larger = number(r"Software\Microsoft\Accessibility", "TextScaleFactor").unwrap_or(100).clamp(100, 225) as f32 / 100.0;
            self.scale = self.dpi * self.larger;
            let mut mi = MONITORINFOEXW::default();
            mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            let mut dm = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST), &mut mi as *mut _ as _);
            if EnumDisplaySettingsW(windows::core::PCWSTR(mi.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut dm).as_bool() && dm.dmDisplayFrequency > 1 { self.period = 1.0 / dm.dmDisplayFrequency as f64; }
        }
        let icc = shellops::monitor_icc(self.hwnd).map(Arc::new);
        let changed = { let mut m = self.opener.monitor.write().unwrap(); let c = *m != icc; *m = icc; c };
        if changed {
            // Other screen, other colours: make the tables again.
            let mon = self.opener.monitor.read().unwrap().clone();
            for it in self.items.values_mut() { if let Some(o) = &it.opened { it.lut = cp_core::color::table(o.icc.as_ref().map(|i| i.as_slice()), mon.as_ref().map(|m| m.as_slice())); } }
            self.gfx.drop_luts();
        }
        self.dirty = true;
    }

    // ---------------------------------------------------------------- files

    pub fn open(&mut self, path: PathBuf, t0: Option<f64>) {
        // Unsaved changes are never thrown away by a click in another window.
        if self.editor.as_ref().is_some_and(|e| e.recipe.changed() || e.saving.is_some()) { self.show(); self.leave_edit(); return; }
        self.end_edit();
        self.t_open = t0.unwrap_or_else(|| self.now());
        self.marks.clear();
        self.show();
        self.mark("window");
        (self.waiting_first, self.waiting_sharp) = (true, true);
        self.menu = None;
        self.end_question();
        (self.grid, self.grid_back, self.grid_soon) = (None, None, false);
        self.panels.settings = false;
        self.stay_in(&path);
        // Until we know the drive, nothing is read in advance. Nothing here may touch the disk: the window would wait for it.
        if self.cur.as_ref().is_none_or(|c| c.parent() != path.parent()) { self.slow = true; }
        if self.items.get(&path).is_some_and(|i| i.err.is_some()) { self.items.remove(&path); if self.shown.as_ref() == Some(&path) { self.shown = None; } }
        let same_folder = self.list.iter().position(|p| folder::same(p, &path));
        match same_folder { Some(i) => self.idx = i, None => { self.list = vec![path.clone()]; self.idx = 0; } }
        self.forward = true;
        self.select(path.clone());
        // The picture never waits for the folder.
        self.relist(path);
    }
    fn relist(&mut self, path: PathBuf) {
        let (i, w) = (self.inbox.clone(), self.wake);
        let ours = self.ours.clone();
        self.asked_list += 1;
        let (from, order, seed, n) = (self.from.clone(), self.set.order.clone(), self.seed, self.asked_list);
        let known: Vec<_> = self.items.iter().filter(|(_, i)| i.stamp.is_some()).map(|(p, i)| (p.clone(), i.stamp)).collect();
        shellops::on_shell_thread(move || {
            let slow = folder::slow_drive(&path);
            let changed = known.into_iter().filter(|(p, s)| { let o = ours.lock().unwrap_or_else(|e| e.into_inner()); let n = store::stamp(p); n != *s && o.get(p) != Some(&n) }).map(|k| k.0).collect();
            let l = folder::list(&path, &from, &order, seed);
            App::send(&i, w, Msg::List(path, l, changed, slow, n));
        });
    }
    pub fn go(&mut self, by: isize) {
        let n = self.idx as isize + by;
        if self.list.is_empty() || n < 0 || n >= self.list.len() as isize { return; }
        self.forward = by > 0;
        self.idx = n as usize;
        let p = self.list[self.idx].clone();
        self.select(p);
    }
    fn select(&mut self, path: PathBuf) {
        self.t_select = self.now();
        self.menu = None;
        self.write_turn();
        // Nothing goes on sounding behind the next picture.
        if let Some(m) = &self.media { if m.file.is_some() && m.file.as_ref() != Some(&path) { self.hush(); } }
        self.cur = Some(path);
        self.entitle();
        self.prune();
        self.dirty = true;
    }
    fn entitle(&self) { unsafe { let _ = SetWindowTextW(self.hwnd, &HSTRING::from(format!("{} - Clearpane", self.name()))); } }
    pub fn name(&self) -> String { self.cur.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() }

    /// Decides which files stay in memory and which are opened next.
    fn prune(&mut self) {
        let Some(cur) = self.cur.clone() else { return };
        let mut keep = vec![cur];
        if !self.slow {
            let order: [isize; 3] = if self.forward { [1, 2, -1] } else { [-1, -2, 1] };
            for d in order { let i = self.idx as isize + d; if i >= 0 && (i as usize) < self.list.len() { keep.push(self.list[i as usize].clone()); } }
        }
        let shown = self.shown.clone();
        let busy: Vec<PathBuf> = self.turning.lock().unwrap().keys().cloned().collect();
        self.items.retain(|p, _| keep.contains(p) || Some(p) == shown.as_ref() || busy.contains(p));
        let alive: Vec<u64> = self.items.values().filter_map(|i| i.opened.as_ref().map(|o| o.doc.id)).collect();
        self.gfx.forget(&|d| alive.contains(&d));
        self.tried.retain(|k, _| alive.contains(&k.0));
        let mut want = vec![];
        for (i, p) in keep.into_iter().enumerate() {
            let it = self.items.entry(p.clone()).or_insert_with(Item::new);
            if i == 0 { it.too_big = false; }
            if it.opened.is_none() && it.err.is_none() && it.media.is_none() && !it.too_big { want.push((p, i > 0)); }
        }
        self.opener.want(want);
    }
    fn shown_item(&self) -> Option<&Item> { self.shown.as_ref().and_then(|p| self.items.get(p)) }
    fn cur_item(&self) -> Option<&Item> { self.cur.as_ref().and_then(|p| self.items.get(p)) }
    pub fn shown_doc(&self) -> Option<Arc<Doc>> { self.shown_item().and_then(|i| i.opened.as_ref()).map(|o| o.doc.clone()) }

    /// Swaps in the wanted file once there is something to see.
    fn swap_in(&mut self, now: f64) {
        if self.cur.is_none() || self.cur == self.shown { return; }
        let Some(it) = self.cur_item() else { return };
        if it.media.is_some() { return; }
        let ready = if it.err.is_some() { true } else if let Some(o) = &it.opened {
            let d = &o.doc;
            let m = self.fit_affine(it);
            let l = level_for(d, m.scale());
            let sharp = all_tiles(d, l, &m, self.gfx.size).iter().all(|k| self.gfx.has(d.id, *k) == Some(true));
            let rough = (KEEP..=d.top()).any(|li| d.levels[li].tx * d.levels[li].ty <= 30 && all_tiles(d, li, &m, self.gfx.size).iter().all(|k| self.gfx.has(d.id, *k).is_some()));
            // A moment of patience avoids showing a soft picture that turns sharp right after.
            sharp || (rough && now - self.t_select > 0.09) || (self.shown.is_none() && d.levels[KEEP..].iter().enumerate().any(|(i, _)| self.gfx.has(d.id, Key { level: (KEEP + i) as u8, x: 0, y: 0 }).is_some()))
        } else { false };
        if !ready { return; }
        self.shown = self.cur.clone();
        self.anim = None;
        self.anim_drawn = false;
        self.gfx.drop_flat();
        let size = self.cur_item().and_then(|i| i.size()).unwrap_or((1.0, 1.0));
        self.view.grow = false;
        let stood = (self.set.keep_view && !self.view.fitted).then(|| self.view.stand());
        self.view.set_image(size.0, size.1);
        if let Some(s) = stood { self.view.stand_at(s); }
        if self.linked { let s = self.view.stand(); self.stood = (s.0 as f32, s.1 as f32, s.2 as f32); }
        if let Some(d) = self.shown_doc() { self.gfx.no_fade(d.id); }
        self.last_move = now;
        self.prune();
    }
    /// Starts a GIF or WebP. Coming back to one, its thread may need a moment to hand it over.
    fn start_anim(&mut self) {
        if self.anim.is_some() { return; }
        let (Some(p), Some(o)) = (self.shown.clone(), self.shown_item().and_then(|i| i.opened.clone())) else { return };
        // Larger ones than a texture can hold stay a still picture.
        if !o.animated || o.doc.w.max(o.doc.h) > 16384 { return; }
        let f = o.anim.lock().unwrap().take();
        if let Some(f) = f { self.anim = Some((p, Anim::start(f, o.clone()))); } else { self.retry_at = self.retry_at.min(self.now() + 0.05); }
    }
    fn fit_affine(&self, it: &Item) -> Affine {
        let (w, h) = it.size().unwrap_or((1.0, 1.0));
        let mut v = self.view.clone();
        v.set_image(w, h);
        let o = it.opened.as_ref().unwrap();
        Affine::oriented(it.orientation, o.doc.w as f64, o.doc.h as f64, v.zoom, v.off)
    }
    pub fn affine(&self) -> Option<Affine> {
        let it = self.shown_item()?;
        let d = &it.opened.as_ref()?.doc;
        Some(Affine::oriented(it.orientation, d.w as f64, d.h as f64, self.view.zoom, self.view.off))
    }

    pub fn take_messages(&mut self) {
        let list = std::mem::take(&mut *self.inbox.lock().unwrap());
        for m in list {
            match m {
                Msg::News(News::TooBig(p)) => if let Some(it) = self.items.get_mut(&p) { it.too_big = true; if Some(&p) == self.cur.as_ref() { self.prune(); } },
                Msg::News(News::Opened(a)) => {
                    let store::Arrived { path: p, result: r, mut lut, stamp, monitor } = *a;
                    self.opener.got(&p);
                    let Some(it) = self.items.get_mut(&p) else { if let Ok(o) = r { o.doc.cancel.store(true, Ordering::Relaxed); } continue };
                    // Read before our turn was in it. Asked once only: an older date can also come from a copy.
                    if let (Some(Some(w)), Some(s)) = (self.wrote.get(&p), stamp) { if s.1 < w.1 { self.wrote.remove(&p); if let Ok(o) = r { o.doc.cancel.store(true, Ordering::Relaxed); } self.again(&p); continue; } }
                    (it.stamp, it.kept, it.held) = (stamp, None, false);
                    match r {
                        Ok(o) => {
                            let now = self.opener.monitor.read().unwrap().clone();
                            // The first file can be faster than the question which screen we are on.
                            if now != monitor { lut = cp_core::color::table(o.icc.as_ref().map(|i| i.as_slice()), now.as_ref().map(|m| m.as_slice())); }
                            it.orientation = o.orientation;
                            if self.save_turns { if let Some(k) = files::remembered(&p, stamp) { for _ in 0..k { it.orientation = cp_core::turnkinds::right(it.orientation); } (it.kept, it.held) = (Some(it.orientation), true); } }
                            it.opened = Some(o);
                            it.lut = lut;
                        }
                        Err(OpenError::Media(a)) => { it.media = Some(a); if let Some(k) = files::remembered(&p, stamp).filter(|_| self.save_turns) { for _ in 0..k { it.orientation = cp_core::turnkinds::right(it.orientation); } } }
                        Err(e) => it.err = Some(e),
                    }
                    if Some(&p) == self.cur.as_ref() { self.mark("header"); self.look_inside(&p); }
                    self.dirty = true;
                }
                Msg::News(News::Prepared(p, id)) => {
                    if let Some(it) = self.items.get_mut(&p) { if it.opened.as_ref().is_some_and(|o| o.doc.id == id) { it.prepared = true; } }
                    if Some(&p) == self.cur.as_ref() { self.mark("prepared"); }
                    self.dirty = true;
                }
                Msg::Device(Ok(d)) => {
                    // The graphics card is ready: move everything over, then switch between two frames.
                    if let Ok(g) = Gfx::new(d) {
                        let old = std::mem::replace(&mut self.gfx, g);
                        let (w, h) = old.size;
                        let t = self.now();
                        if let Some(m) = &mut self.media { m.forget_bitmaps(); }
                        self.panels.forget_bitmaps();
                        for g in [&mut self.grid, &mut self.grid_back].into_iter().flatten() { g.forget_bitmaps(); }
                        self.ed_forget();
                        let over = self.over_video();
                        let _ = self.gfx.resize(w, h, over);
                        self.tried.clear();
                        for d in std::mem::take(&mut self.soft_tiles) { let _ = self.gfx.upload(d.doc, d.key, &d.px, d.exact, t - 1.0); }
                        self.dirty = true;
                        if self.frame().is_ok() { self.mark("graphics card"); }
                        drop(old);
                    }
                }
                Msg::Device(Err(_)) => self.soft_tiles.clear(),
                Msg::Into(p, r) => self.went_into(p, r),
                Msg::Pasted(r) => self.pasted(r),
                Msg::List(for_path, l, changed, slow, n) => {
                    for p in changed {
                        if self.editor.as_ref().is_some_and(|e| e.path == p) { continue; }
                        // Changed by another program: show the new version, keep the old one visible until then.
                        self.items.remove(&p);
                        for g in [&mut self.grid, &mut self.grid_back].into_iter().flatten() { g.forget(&p); }
                        if self.shown.as_ref() == Some(&p) { self.shown = None; }
                    }
                    if n == self.asked_list && self.cur.is_some() {
                        self.slow = slow;
                        let cur = self.cur.clone().unwrap();
                        match l.iter().position(|p| folder::same(p, &cur)) { Some(i) => self.idx = i, None => self.idx = self.idx.min(l.len().saturating_sub(1)) }
                        let at = self.grid.as_ref().and_then(|g| self.list.get(g.at).cloned());
                        self.list = l;
                        if let Some(g) = &mut self.grid { g.at = at.and_then(|a| self.list.iter().position(|p| *p == a)).unwrap_or(g.at).min(self.list.len().saturating_sub(1)); if !g.picked.is_empty() { let all: std::collections::HashSet<&PathBuf> = self.list.iter().collect(); g.picked.retain(|p| all.contains(p)); } }
                        if std::mem::take(&mut self.grid_soon) && self.list.len() > 1 { self.open_grid(); }
                        if let Some(p) = self.list.get_mut(self.idx) { if folder::same(p, &cur) { *p = cur; } }
                        if self.watch.is_none() || !self.slow {
                            let (i, w) = (self.inbox.clone(), self.wake);
                            let below = matches!(self.from, folder::From::Tree(_));
                            let dir = match &self.from { folder::From::Tree(d) => Some(d.as_path()), _ => for_path.parent() };
                            self.watch = dir.and_then(|d| folder::watch(d, below, move || App::send(&i, w, Msg::FolderChanged)));
                        }
                        self.prune();
                        self.dirty = true;
                    }
                }
                Msg::FolderChanged => if let Some(c) = self.cur.clone() { self.relist(c); },
                Msg::Clipboard(d, text) => match shellops::set_clipboard(self.hwnd, &d) { Ok(()) => self.say(text, None, 2.0), Err(e) => self.say(&format!("Could not copy. {}", e.message()), None, 5.0) },
                Msg::Say(t) => self.say(&t, None, 5.0),
                Msg::Redraw => self.dirty = true,
                Msg::Thumb(p, t) => self.got_thumb(p, t),
                Msg::Cache(u, f) => self.got_cache(u, f),
                Msg::CacheDir(d) => self.cache_dir(d),
                Msg::SaveTo(p, t) => self.save_to(p, t),
                Msg::Turned(p, id, o, s, r) => self.turned(p, id, o, s, r),
                Msg::Wish(w) => self.wish(w),
                Msg::Editing(p, r) => self.edit_ready(p, r),
                Msg::EditTo(t) => self.ed_write(t, false),
                Msg::Look(n, p) => self.got_look(n, p),
                Msg::LetGo(p) => self.let_go(p),
                Msg::Real(p, a, x) => self.got_real(p, a, x),
                Msg::Filmed(i, s, r, t, x) => self.filmed(i, s, *r, t, x),
                Msg::Edited(t, r) => self.edited(t, r),
                Msg::Do(Act::PlayIs(on)) => if self.playing().is_some_and(|m| m.paused == on) { self.toggle_play(); },
                Msg::Do(a) => if self.visible { self.run(a); },
                Msg::Small(s) => self.got_small(s),
                Msg::Samples(f, s) => self.got_samples(f, s),
                Msg::Color(x, y, c) => if let Some(s) = self.spot.as_mut().filter(|s| (s.x, s.y) == (x, y)) { s.color = Some(c); self.dirty = true; },
                Msg::Carry(copy, v, d) => self.carry(copy, v, d),
                Msg::Batch(i, r) => self.batch_done(i, *r),
                Msg::Back(u, v, e) => self.came_back(u, v, e),
                Msg::Cell(p, s, t) => self.got_cell(p, s, t),
                Msg::Update(r) => self.got_update(r),
                Msg::Request(r) => { let a = self.request(&r.line); let _ = r.reply.send(a); }
                Msg::SkyTags(p, r) => self.sky_tags(p, r),
                Msg::SkyPlaced(p, g, r) => self.sky_placed(p, g, r),
                Msg::SkyRows(g, a, r) => self.sky_rows(g, a, r),
            }
        }
    }
    pub fn say(&mut self, t: &str, action: Option<(&'static str, Act)>, secs: f64) { if let Some(u) = &self.uia { u.say(&tr(t)); } self.toast = Some(Toast { text: t.into(), action, until: self.now() + secs }); self.dirty = true; }

    // ---------------------------------------------------------------- window

    pub fn show(&mut self) {
        let test = std::env::var_os("CLEARPANE_TEST").is_some();
        // Used again, so it does not end with the export it was waiting for.
        self.quit_later = false;
        if self.visible {
            // Already open, but maybe minimised or behind other windows.
            unsafe {
                if IsIconic(self.hwnd).as_bool() { let _ = ShowWindow(self.hwnd, if test { SW_SHOWNOACTIVATE } else { SW_RESTORE }); }
                if !test { let _ = SetForegroundWindow(self.hwnd); }
            }
            self.dirty = true;
            return;
        }
        self.visible = true;
        self.last_move = self.now();
        // It may have waited for hours, and other windows changed something since.
        if self.owner { self.set = Settings::load(); self.base = self.set.clone(); (self.panels.info, self.panels.strip) = (self.set.info, self.set.strip); self.theme_changed(); }
        let others = crate::win::others(self.hwnd);
        self.second = !others.is_empty();
        if self.second { crate::win::cascade(self.hwnd, &others, self.px(32.0) as i32); }
        self.spare_at = self.now() + 2.0;
        unsafe {
            // A second one over the whole screen would look as if it had replaced the first.
            let max = self.set.window.is_some_and(|w| w.4) && !self.second;
            let _ = ShowWindow(self.hwnd, if test { SW_SHOWNOACTIVATE } else if max { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL });
            if !test { let _ = SetForegroundWindow(self.hwnd); }
        }
        self.dirty = true;
    }
    pub fn close(&mut self) {
        if self.editor.as_ref().is_some_and(|e| e.recipe.changed() || e.saving.is_some()) { self.leave_edit(); return; }
        if self.full.is_some() { self.fullscreen(); }
        self.remember_window();
        self.hide();
        // A film that is being saved is finished first. A hidden one waits already, so this one can go.
        if !self.set.stay_ready || !self.owner { if self.savings.is_empty() { self.quit = true; } else { self.quit_later = true; } }
    }
    fn remember_window(&mut self) {
        // The first window says where the next one opens. Its steps aside do not count, nor do windows side by side.
        if self.second || self.linked { return; }
        unsafe {
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            if GetWindowPlacement(self.hwnd, &mut p).is_ok() {
                let r = p.rcNormalPosition;
                self.set.window = Some((r.left, r.top, r.right - r.left, r.bottom - r.top, p.showCmd == SW_SHOWMAXIMIZED.0 as u32));
                self.keep_settings();
            }
        }
    }
    pub fn hide(&mut self) {
        self.write_turn();
        self.editor = None;
        self.stop_media();
        self.panels.reset();
        self.thumb_queue = None;
        self.visible = false;
        self.hidden_since = self.now();
        self.opener.want(vec![]);
        self.anim = None;
        self.items.clear();
        self.list.clear();
        (self.cur, self.shown, self.watch, self.toast, self.menu) = (None, None, None, None, None);
        (self.grid, self.grid_back, self.grid_soon) = (None, None, false);
        self.end_question();
        self.from = Default::default();
        if std::mem::take(&mut self.on_top) { crate::win::on_top(self.hwnd, false); }
        if std::mem::take(&mut self.linked) { crate::win::post(&crate::win::others(self.hwnd), crate::win::Note::Link(false)); }
        unsafe { let _ = ShowWindow(self.hwnd, SW_HIDE); }
        self.loader.trim();
        self.tried.clear();
        self.soft_tiles.clear();
        self.fonts = None;
        self.comp.clear();
        self.gfx.release_all();
        unsafe { let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX); }
    }
    /// After showing big files the process keeps memory it no longer needs. A fresh one starts small again.
    pub fn refresh_due(&self) -> bool {
        !self.visible && self.set.stay_ready && self.writers.iter().all(|w| w.is_finished()) && self.savings.is_empty() && (self.stuck || self.now() - self.hidden_since > 20.0) && (self.stuck || memory().0 > if self.media.is_some() { 190 } else { 110 })
    }
    pub fn fullscreen(&mut self) {
        unsafe {
            match self.full.take() {
                None => {
                    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                    let style = GetWindowLongW(self.hwnd, GWL_STYLE);
                    if GetWindowPlacement(self.hwnd, &mut p).is_err() || !GetMonitorInfoW(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() { return; }
                    self.full = Some((p, style));
                    SetWindowLongW(self.hwnd, GWL_STYLE, style & !(WS_OVERLAPPEDWINDOW.0 as i32));
                    let r = mi.rcMonitor;
                    let _ = SetWindowPos(self.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
                }
                Some((p, style)) => {
                    SetWindowLongW(self.hwnd, GWL_STYLE, style);
                    let _ = SetWindowPlacement(self.hwnd, &p);
                    let _ = SetWindowPos(self.hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
                }
            }
        }
        self.dirty = true;
    }

    // ---------------------------------------------------------------- tiles

    /// Tells the workers which tiles are needed, the most urgent first. Returns how many are missing and how many not sharp.
    fn wishes(&mut self, now: f64) -> (usize, usize) {
        for k in std::mem::take(&mut self.gfx.evicted) { self.tried.remove(&k); }
        let mut list: Vec<(Arc<Doc>, Key)> = vec![];
        let (mut missing, mut rough, mut later) = (0, 0, f64::MAX);
        // The editor makes its own picture.
        if self.ed_drawn() { self.retry_at = f64::MAX; return (0, 0); }
        let size = self.gfx.size;
        let mut add = |gfx: &Gfx, tried: &HashMap<(u64, Key), (u64, f64)>, doc: &Arc<Doc>, k: Key| -> Option<bool> {
            let has = gfx.has(doc.id, k);
            if has == Some(true) { return has; }
            match tried.get(&(doc.id, k)) {
                Some((0, t)) if now - t < 0.7 => later = later.min(t + 0.7),
                Some((v, _)) if *v >= doc.version.load(Ordering::Acquire) => {}
                Some((_, t)) if has.is_some() && now - t < 0.1 => later = later.min(t + 0.1),
                _ => list.push((doc.clone(), k)),
            }
            has
        };
        if let (Some(doc), Some(m)) = (self.shown_doc(), self.affine()) {
            let target = level_for(&doc, m.scale() * self.view.target / self.view.zoom);
            let level = level_for(&doc, m.scale()).max(target);
            // Small levels always stay ready: they are what you see when you move fast.
            for li in (KEEP..=doc.top()).rev() {
                let l = &doc.levels[li];
                if l.tx * l.ty > 30 { break; }
                for y in 0..l.ty { for x in 0..l.tx { add(&self.gfx, &self.tried, &doc, Key { level: li as u8, x: x as u16, y: y as u16 }); } }
            }
            let vis = visible(&doc, &m, size);
            doc.focus.store(((vis[1] + vis[3]) / 2.0) as usize / (512 << KEEP), Ordering::Relaxed);
            for (li, ring) in [(level, 0.0), (level + 1, 0.0), (level + 2, 0.5), (target, 0.0), (level, 1.0)] {
                if li > doc.top() { continue; }
                for k in near_first(&doc, li, vis, ring) {
                    let h = add(&self.gfx, &self.tried, &doc, k);
                    if ring == 0.0 && li == level { if h.is_none() { missing += 1; } if h != Some(true) { rough += 1; } }
                }
            }
        }
        // Then the file we are waiting for, then the neighbours, each as it will look when it appears.
        let mut others: Vec<&PathBuf> = self.cur.iter().filter(|c| Some(*c) != self.shown.as_ref()).collect();
        if self.cur == self.shown || others.is_empty() {
            let step: [isize; 3] = if self.forward { [1, 2, -1] } else { [-1, -2, 1] };
            for d in step { if let Some(p) = usize::try_from(self.idx as isize + d).ok().and_then(|i| self.list.get(i)) { others.push(p); } }
        }
        for p in others {
            let Some(it) = self.items.get(p) else { continue };
            let Some(o) = &it.opened else { continue };
            let m = self.fit_affine(it);
            let l = level_for(&o.doc, m.scale());
            let vis = visible(&o.doc, &m, size);
            if Some(p) == self.cur.as_ref() { for li in (KEEP..=o.doc.top()).rev() { if o.doc.levels[li].tx * o.doc.levels[li].ty > 30 { break; } for k in near_first(&o.doc, li, vis, 0.0) { add(&self.gfx, &self.tried, &o.doc, k); } } }
            for k in near_first(&o.doc, l, vis, 0.0) { add(&self.gfx, &self.tried, &o.doc, k); }
        }
        let mut seen = std::collections::HashSet::new();
        list.retain(|(d, k)| seen.insert((d.id, *k)));
        self.loader.want(list.into_iter());
        // The overview of the picture on screen is made in the background.
        // A picture that is only read in wide bands has nothing to show before that, so the one being opened comes first.
        let banded = self.cur_item().filter(|i| i.prepared && self.cur != self.shown).and_then(|i| i.opened.as_ref()).filter(|o| o.doc.pic.wants_bands().is_some());
        let b = banded.or_else(|| self.shown_item().filter(|i| i.prepared).and_then(|i| i.opened.as_ref())).map(|o| o.doc.clone());
        let id = b.as_ref().map_or(0, |d| d.id);
        if id != self.building { self.building = id; self.loader.build(b.into_iter().collect()); }
        self.retry_at = later;
        (missing, rough)
    }

    /// Something that has to happen at a certain time, in seconds from now.
    pub fn next_deadline(&self) -> f64 {
        let now = self.now();
        let mut t = f64::MAX;
        if self.visible {
            // A moment counts as handled once a frame was drawn after it.
            for d in [self.media_deadline(), self.panels.show_at.unwrap_or(f64::MAX), self.spare_at, self.turn_at.as_ref().map_or(f64::MAX, |t| t.1), self.save_settings_at, self.last_move + 2.0, self.ui.hot_since + 0.45, self.t_select + 0.41, self.retry_at, self.toast.as_ref().map_or(f64::MAX, |x| x.until)] { if d > self.last_frame { t = t.min(d + 0.001); } }
            if self.shown_doc().is_some_and(|d| d.huge && !d.complete()) || self.cur != self.shown { t = t.min(self.last_frame + 0.25); }
            if let Some((_, a)) = &self.anim { t = t.min(a.due().max(now + 0.002)); }
            if self.cur != self.shown && self.cur_item().is_some_and(|i| i.opened.is_some()) { t = t.min(now + 0.02); }
        } else if self.set.stay_ready { t = now + if self.set.seen_video && self.media.is_none() { 2.0 } else { 21.0 }; }
        if let Some((_, d)) = &self.song { t = t.min(d.max(now + 0.005)); }
        if let Some(d) = self.player_due() { t = t.min(d.max(now + 0.005)); }
        (t - now).clamp(0.0, 1e6)
    }
    fn controls_wanted(&self, now: f64) -> bool {
        if self.editing() { return true; }
        if self.grid_on() { return true; }
        if self.panels.show_at.is_some() && self.menu.is_none() && !self.asking() { return now - self.last_move < 2.0; }
        self.menu.is_some() || self.asking() || self.panels.settings || self.uia.as_ref().is_some_and(|u| u.watched()) || self.playing().is_some_and(|m| m.audio || m.paused || m.eof) || self.ui.ring || self.ui.hot.is_some() || self.ui.down.is_some() || now - self.last_move < 2.0
            || self.shown.is_none() && self.cur.is_none() || self.shown_item().is_some_and(|i| i.err.is_some())
    }

    pub fn tick(&mut self) {
        self.media_tick();
        self.sky_tick();
        let now = self.now();
        self.slideshow_tick();
        if self.turn_at.as_ref().is_some_and(|t| now >= t.1) { self.write_turn(); }
        if self.visible && !self.default_seen && !self.waiting_first && self.shown.is_some() && now - self.t_open > 1.5 {
            self.default_seen = true;
            if !self.set.asked_default && crate::install::installed() {
                self.set.asked_default = true;
                self.keep_settings();
                if !crate::install::is_default() { self.say("Open photos, videos and sound with Clearpane", Some(("Make this my default viewer", Act::MakeDefault)), 15.0); }
            }
        }
        if now >= self.save_settings_at { self.save_settings_at = f64::MAX; self.keep_settings(); }
        self.windows_tick(now);
        if !self.visible && self.set.stay_ready && self.set.seen_video && self.media.is_none() && now - self.hidden_since > 2.0 && now > self.warm_at {
            self.warm_at = now + 60.0;
            self.warm();
            unsafe { let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX); }
        }
        let v = self.shown_doc().map_or(0, |d| d.version.load(Ordering::Acquire));
        if self.loader.has_done() || v != self.seen_version { self.seen_version = v; self.dirty = true; }
        if let Some(d) = self.shown_doc() {
            if d.huge && !self.saved.contains(&d.id) && d.complete() && self.set.cache_gb > 0.0 {
                self.saved.push(d.id);
                if let Some(k) = self.shown_item().and_then(|i| i.opened.as_ref()).and_then(|o| o.cache_key.clone()) {
                    let (dir, lim) = (self.set.overviews(), self.set.limits());
                    if !dir.join(format!("{k}.over")).exists() { std::thread::Builder::new().name("cache".into()).spawn(move || { let _ = cp_core::cache::save(&d, &dir, &k, &lim); }).ok(); }
                }
            }
        }
        if self.next_deadline() <= 0.003 || (self.visible && self.alpha != if self.controls_wanted(self.now()) { 1.0 } else { 0.0 }) { self.dirty = true; }
    }

    pub fn frame(&mut self) -> Result<()> {
        let t = self.now();
        let raw = t - self.last_frame;
        // The screen shows frames at a fixed rhythm, so time moves in whole steps of it.
        let dt = if raw > 0.25 { self.period } else { (raw / self.period).round().max(1.0) * self.period };
        self.last_frame = t;
        let mut rc = RECT::default();
        unsafe { GetClientRect(self.hwnd, &mut rc)?; }
        if rc.right < 1 || rc.bottom < 1 { self.dirty = false; return Ok(()); }
        let over = self.over_video();
        self.gfx.resize(rc.right as u32, rc.bottom as u32, over)?;
        // Larger text makes everything larger, as long as the controls still fit.
        if self.larger > 1.0 { self.scale = (self.dpi * self.larger).min((rc.right as f32 / 460.0).max(self.dpi)); }
        self.view.set_viewport(rc.right as f64, rc.bottom as f64);
        self.set_room();
        let moving = self.view.tick(dt) | self.media_moving(dt);
        self.tell_view();
        self.media_frame();
        let mut again = moving || self.view.dragging();
        if let Some(p) = self.edit_soon.take() { if self.cur.as_ref() == Some(&p) { self.start_edit(); } }
        again |= self.ed_frame(again);
        // Hand finished tiles to the graphics card, but never long enough to miss a frame.
        while let Some(d) = self.loader.take(1).into_iter().next() {
            self.tried.insert((d.doc, d.key), (d.version, t));
            if !d.px.is_empty() && self.items.values().any(|i| i.opened.as_ref().is_some_and(|o| o.doc.id == d.doc)) {
                self.gfx.upload(d.doc, d.key, &d.px, d.exact, t)?;
                if self.gfx.soft && self.soft_tiles.len() < 120 { self.soft_tiles.retain(|s| (s.doc, s.key) != (d.doc, d.key)); self.soft_tiles.push(d); continue; }
            }
            self.loader.recycle(d.px);
            if self.now() - t > if moving || self.view.dragging() { 0.003 } else { 0.010 } { again = true; break; }
        }
        let t1 = self.now();
        self.swap_in(t);
        let theme = self.theme();
        self.gfx.clear(if over { [0.0; 4] } else { theme.canvas });
        if !self.editing() { self.start_anim(); }
        let (missing, rough) = self.wishes(t);
        self.rough = rough;
        let t2 = self.now();
        if let (Some(doc), Some(m), false) = (self.shown_doc(), self.affine(), self.ed_drawn()) {
            if !self.gfx.has_lut(doc.id) { if let Some(l) = self.shown_item().and_then(|i| i.lut.clone()) { self.gfx.set_lut(doc.id, &l)?; } }
            let back = [theme.canvas, if theme.dark { [0.1, 0.105, 0.11, 1.0] } else { [0.9, 0.905, 0.91, 1.0] }];
            if let Some((_, a)) = &mut self.anim { if let Some(px) = a.tick(t) { self.anim_drawn = self.gfx.set_flat(&px, a.w, a.h).is_ok(); } }
            // Get room on the graphics card ready while nothing moves.
            if !moving && doc.huge && !self.view.dragging() && self.gfx.spare() < 64 && self.gfx.grow()? { again = true; }
            // Nothing fades while the first picture appears.
            if self.waiting_sharp && !doc.huge { self.gfx.no_fade(doc.id); }
            let fade = self.view.animate;
            if !(self.anim_drawn && self.gfx.draw_flat(&doc, &m, back)?) && self.gfx.draw(&doc, &m, level_for(&doc, m.scale()), t, fade, back)? { again = true; }
            if self.cur == self.shown {
                if self.waiting_first { self.waiting_first = false; self.mark("first drawn"); }
                if self.waiting_sharp && rough == 0 { self.waiting_sharp = false; self.mark("sharp drawn"); }
            }
        }
        if self.cur == self.shown && self.shown_item().is_some_and(|i| i.err.is_some()) && self.waiting_sharp { self.waiting_sharp = false; self.waiting_first = false; self.mark("error drawn"); }
        let t3 = self.now();
        // Controls come after the first picture, never before it.
        if !self.waiting_first || t - self.t_open > 0.4 { again |= self.controls(t, dt)?; } else { again = true; }
        let cpu = self.now() - t;
        if let Some(p) = self.capture.take() { if let Ok(v) = self.gfx.read_back() { let _ = std::fs::write(p, v); } }
        self.gfx.present(&self.comp)?;
        if (moving || self.view.dragging()) && self.log.len() < 20_000 { self.log.push(FrameLog { t, dt: raw, cpu, zoom: self.view.zoom, off: self.view.off, missing, part: [t1 - t, t2 - t1, t3 - t2, t + cpu - t3] }); }
        self.dirty = again;
        Ok(())
    }
    /// The graphics driver was reset or the card disappeared: build everything again and go on at the same place.
    pub fn recover(&mut self) -> Result<()> {
        self.media_again();
        self.panels.forget_bitmaps();
        for g in [&mut self.grid, &mut self.grid_back].into_iter().flatten() { g.forget_bitmaps(); }
        self.ed_forget();
        self.gfx = Gfx::new(Device::best()?)?;
        self.tried.clear();
        self.soft_tiles.clear();
        self.fonts = None;
        self.dirty = true;
        Ok(())
    }

    // ---------------------------------------------------------------- controls

    fn controls(&mut self, now: f64, dt: f64) -> Result<bool> {
        if self.toast.as_ref().is_some_and(|t| now > t.until) { self.toast = None; }
        let want = if self.controls_wanted(now) { 1.0 } else { 0.0f32 };
        let step = if self.view.animate { (dt / 0.12) as f32 } else { 1.0 };
        // Once there it stays there. Going a step back and forth is what people see as flickering.
        self.alpha += (want - self.alpha).clamp(-step, step);
        let mut again = self.alpha != want;
        self.ui.hot = if self.inside { self.ui.at(self.mouse).filter(|w| w.role != Role::Text).map(|w| w.act.clone()) } else { None }.inspect(|h| { if self.ui.hot.as_ref() != Some(h) { self.ui.hot_since = now; } });
        self.ui.list.clear();
        self.ui.floor = 0;
        if self.alpha == 0.0 && self.full.is_some() && self.inside { unsafe { SetCursor(None); } }
        let nothing = !self.grid_on() && !self.info_on() && !self.sky_on() && !self.strip_on() && !self.on_audio() && self.alpha == 0.0 && self.toast.is_none() && !self.feel_test && self.loading(now).is_none();
        if self.fonts.is_none() { if nothing { return Ok(again); } self.fonts = Some(Fonts::new()?); }
        let d = self.gfx.d2d()?;
        let brush = unsafe { d.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }, None)? };
        let mut fonts = self.fonts.take().unwrap();
        let mut ui = std::mem::take(&mut self.ui);
        let mut p = Painter { d: d.clone(), brush, fonts: &mut fonts, ui: &mut ui, t: self.theme(), s: self.scale, alpha: self.alpha, now, animate: self.view.animate, again: false };
        unsafe { d.BeginDraw(); }
        self.paint(&mut p);
        again |= p.again;
        drop(p);
        let r = unsafe { d.EndDraw(None, None) };
        self.fonts = Some(fonts);
        self.ui = ui;
        r?;
        let name = if self.cur.is_some() { self.name() } else { "Clearpane".into() };
        if let Some(u) = &mut self.uia { u.update(&self.ui.list[self.ui.floor.min(self.ui.list.len())..], &self.ui.focus, &name, self.editor.as_ref().and_then(|e| e.field.as_ref()).map(|f| (f.act.clone(), f.text())).into_iter().collect()); }
        Ok(again)
    }

    fn paint(&mut self, p: &mut Painter) {
        let full = (self.gfx.size.0 as f32, self.gfx.size.1 as f32);
        // What is left for the picture and its controls.
        let (w, h) = (self.free_w(), self.free_h());
        let g = p.px(12.0);
        if self.grid_on() {
            let top = self.paint_grid(p, full.0, full.1);
            self.paint_toast(p, full.0, top);
            return self.paint_over(p, full.0, full.1);
        }
        if self.strip_on() { self.paint_strip(p, full.0, full.1); }
        if self.editing() { self.paint_editor(p, full.0, full.1); } else if self.on_audio() { self.paint_sound(p, w, h); }
        let w = if self.editing() { full.0 - self.editor_w() } else { w };
        self.messages(p, w, h);
        self.measure_pace(p.now);
        if let Some(k) = self.loading(p.now) {
            let a = std::mem::replace(&mut p.alpha, 1.0);
            if self.cur != self.shown && self.cur_item().is_some_and(|i| i.opened.is_none()) && !self.editing() { self.paint_waiting(p, w, h); } else { p.progress(Rect::new(0.0, 0.0, w, p.px(3.0)), (k > 0.0).then_some(k)); }
            p.alpha = a;
        }
        // title
        if self.cur.is_some() {
            let name = self.name();
            let count = if self.list.len() > 1 && !self.editing() { format!("{} of {}", self.idx + 1, self.list.len()) } else { String::new() };
            let extra = self.progress_text(p.now);
            let cw = if count.is_empty() { 0.0 } else { p.measure(&count, Font::Text) + g };
            let ew = if extra.is_empty() { 0.0 } else { p.measure(&extra, Font::Text) + g };
            let room = w - if w < full.0 { p.px(40.0) } else { p.px(170.0) } - cw - ew;
            let nw = p.measure(&name, Font::Strong).min(room.max(p.px(40.0)));
            // What the file is, as much of it as fits. The most asked for comes first.
            let mut brief = if self.cur == self.shown && !self.editing() { self.brief() } else { vec![] };
            let mut facts = brief.join(", ");
            while !brief.is_empty() && nw + p.measure(&facts, Font::Text) + g > room { brief.pop(); facts = brief.join(", "); }
            let fw = if facts.is_empty() { 0.0 } else { p.measure(&facts, Font::Text) + g };
            let cw = cw + fw;
            let r = Rect::new(g, g, nw + cw + ew + 2.0 * g, p.px(32.0));
            if r.right() < full.0 - p.px(140.0) || nw > p.px(60.0) {
                p.panel(r, 6.0);
                let (t, q) = (p.t.text, p.t.quiet);
                p.plain(Rect::new(r.x + g, r.y, nw + 1.0, r.h), &name, Font::Strong, t, Align::Left, false);
                p.text(Rect::new(r.x + g + nw + g, r.y, fw, r.h), &facts, Font::Text, q, Align::Left);
                p.text(Rect::new(r.x + g + nw + fw + g, r.y, cw - fw, r.h), &count, Font::Text, q, Align::Left);
                if !facts.is_empty() { p.label(r, &format!("{name}, {facts}")); }
                p.text(Rect::new(r.x + g + nw + cw + g, r.y, ew, r.h), &extra, Font::Text, q, Align::Left);
            }
        }
        // previous and next
        if self.list.len() > 1 && self.cur.is_some() && !self.editing() {
            let (bw, bh) = (p.px(40.0), p.px(48.0));
            for (x, code, act, name, key, on) in [(g, icon::LEFT, Act::Prev, "Previous file", "Page Up", self.idx > 0), (w - g - bw, icon::RIGHT, Act::Next, "Next file", "Page Down", self.idx + 1 < self.list.len())] {
                if !on { continue; }
                // For a sound they stand beside the names, not on the waveform.
                let mid = if self.on_audio() { (h - p.px(268.0)).max(p.px(120.0)) } else { h };
                let r = Rect::new(x, ((mid - bh) / 2.0).round(), bw, bh);
                p.panel(r, 6.0);
                p.icon_button(r, code, act, name, key, false, true);
            }
        }
        let top = if self.filming() { h - self.film_room() as f32 + p.px(4.0) } else if self.editing() { h - p.px(24.0) } else if self.playing().is_some() { self.media_bar(p, w, h) } else { self.bar(p, w, h) };
        self.paint_toast(p, w, top);
        self.paint_sky_rings(p);
        if self.info_on() { self.paint_info(p, full.0, full.1); } else if self.sky_on() { self.paint_sky(p, full.0, full.1); }
        self.paint_over(p, full.0, full.1);
    }
    fn paint_toast(&mut self, p: &mut Painter, w: f32, top: f32) {
        if let Some(t) = &self.toast {
            let keep = p.alpha;
            p.alpha = 1.0;
            let (tw, aw) = (p.measure(&t.text, Font::Text).min(w - p.px(160.0)), t.action.as_ref().map_or(0.0, |a| p.measure(a.0, Font::Strong) + p.px(24.0)));
            let r = Rect::new(((w - tw - aw - p.px(32.0)) / 2.0).round(), top - p.px(52.0), tw + aw + p.px(32.0), p.px(40.0));
            let (text, act) = (t.text.clone(), t.action.clone());
            p.panel(r, 6.0);
            let c = p.t.text;
            p.text(Rect::new(r.x + p.px(16.0), r.y, tw + 1.0, r.h), &text, Font::Text, c, Align::Left);
            if let Some((l, a)) = act {
                let b = Rect::new(r.right() - aw - p.px(4.0), r.y + p.px(4.0), aw, p.px(32.0));
                let undo = a == Act::Undo;
                let s = p.add(Widget { r: b, act: a, role: Role::Button, name: l.into(), key: if undo { "Ctrl+Z" } else { "" }, enabled: true, tip: undo, on: false, value: 0.0 });
                p.state(b, 4.0, s);
                let c = p.t.accent;
                p.text(b, l, Font::Strong, c, Align::Center);
            }
            p.alpha = keep;
        }
    }
    /// What lies over everything else, the topmost last.
    fn paint_over(&mut self, p: &mut Painter, w: f32, h: f32) {
        self.caption(p, w);
        if self.feel_test { self.paint_feel(p, w); }
        if !self.savings.is_empty() { self.paint_savings(p, w); }
        if self.panels.settings { self.paint_settings(p, w, h); }
        if self.editor.as_ref().is_some_and(|e| e.asking) { self.paint_ed_question(p, w, h); }
        if self.menu.is_some() { self.paint_menu(p, w, h); }
        if self.naming.is_some() { self.paint_naming(p, w, h); }
        if self.converting.is_some() { self.paint_convert(p, w, h); }
        if let Some(f) = self.ask_delete.clone() { self.paint_question(p, w, h, &f); }
        self.tip_shown = p.tooltip((w, h));
    }

    /// How far the overview is, while that takes long enough to mention it.
    fn loading(&self, now: f64) -> Option<f32> {
        if now - self.t_select < 0.4 { return None; }
        let it = self.cur_item()?;
        match &it.opened { Some(o) if o.doc.huge && !o.doc.complete() => Some(o.doc.done()), None if it.err.is_none() && (it.media.is_none() || self.shown != self.cur) => Some(0.0), _ => None }
    }
    fn progress_text(&self, now: f64) -> String {
        let Some(p) = self.loading(now) else { return String::new() };
        if self.cur != self.shown { return if self.cur_item().is_some_and(|i| i.opened.is_none()) { String::new() } else { "Loading".into() }; }
        [tr(&if p > 0.0 { format!("Getting sharper, {:.0}%", p * 100.0) } else { "Getting sharper".into() }).into_owned(), self.pace.words()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")
    }
    /// Looks three times a second how fast it goes.
    fn measure_pace(&mut self, now: f64) {
        let Some(share) = self.loading(now) else { self.pace.file = None; return };
        let Some(c) = self.cur.clone() else { return };
        let (done, total) = cp_core::source::state(&c).unwrap_or_default();
        let whole = self.cur_item().is_some_and(|i| i.opened.is_none());
        let share = if whole && total > 0 { (done as f64 / total as f64).min(1.0) } else { share as f64 };
        let q = &mut self.pace;
        if q.file.as_ref() != Some(&c) || q.whole != whole { *q = Pace { file: Some(c), at: now, done, share, whole, ..Default::default() }; return; }
        let dt = now - q.at;
        if dt < 0.33 { return; }
        let (v, r) = (done.saturating_sub(q.done) as f64 / dt, (share - q.share).max(0.0) / dt);
        let mix = |a: f64, b: f64| if a == 0.0 { b } else { a * 0.7 + b * 0.3 };
        (q.speed, q.rate) = (mix(q.speed, v), mix(q.rate, r));
        (q.at, q.done, q.share) = (now, done, share);
    }
    /// Nothing of the file can be shown yet. The last picture steps back, so nobody takes it for the new one.
    fn paint_waiting(&mut self, p: &mut Painter, w: f32, h: f32) {
        let c = p.t.canvas;
        p.fill(Rect::new(0.0, 0.0, w, h), 0.0, [c[0], c[1], c[2], 0.62]);
        let (done, total) = self.cur.as_ref().and_then(|c| cp_core::source::state(c)).unwrap_or_default();
        let film = self.cur_item().is_some_and(|i| i.media.is_some());
        let share = (!film && total > 0 && done > 0 && done < total).then(|| done as f32 / total as f32);
        let head = if film { "Opening" } else if done == 0 { "Waiting for the drive" } else if share.is_some() { "Loading" } else { "Making the picture" };
        let words = match share { Some(_) => [tr(&format!("{} of {}", panels::bytes(done), panels::bytes(total))).into_owned(), self.pace.words()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "), None => if self.slow { "This drive is slow.".into() } else { String::new() } };
        let (bw, bh) = (p.px(380.0).min(w - p.px(32.0)), p.px(if words.is_empty() { 88.0 } else { 112.0 }));
        let r = Rect::new(((w - bw) / 2.0).round(), ((h - bh) / 2.0).round(), bw, bh);
        let pad = p.px(20.0);
        p.panel(r, 8.0);
        let pct = share.map_or(String::new(), |s| format!("{:.0}%", s * 100.0));
        let pw = p.px(56.0);
        p.text(Rect::new(r.x + pad, r.y + p.px(16.0), bw - 2.0 * pad - pw, p.px(24.0)), &format!("{head} {}", self.name()), Font::Strong, p.t.text, Align::Left);
        p.text(Rect::new(r.right() - pad - pw, r.y + p.px(16.0), pw, p.px(24.0)), &pct, Font::Strong, p.t.text, Align::Right);
        p.progress(Rect::new(r.x + pad, r.y + p.px(54.0), bw - 2.0 * pad, p.px(6.0)), share);
        if !words.is_empty() { p.text(Rect::new(r.x + pad, r.y + p.px(74.0), bw - 2.0 * pad, p.px(20.0)), &words, Font::Text, p.t.quiet, Align::Left); }
        p.label(r, &format!("{head} {} {pct}", self.name()));
    }

    fn caption(&mut self, p: &mut Painter, w: f32) {
        let (bw, bh) = (p.px(46.0), p.px(32.0));
        let max = unsafe { IsZoomed(self.hwnd).as_bool() };
        let r = Rect::new(w - 3.0 * bw, 0.0, 3.0 * bw, bh);
        let rad = p.px(8.0);
        p.clip(Rect::new(r.x, 0.0, r.w, bh));
        p.fill(Rect::new(r.x, r.y - rad, r.w + rad, r.h + rad), rad, p.t.panel);
        for (i, (code, act, name)) in [(icon::MIN, Act::Minimize, "Minimise"), (if max { icon::RESTORE } else { icon::MAX }, Act::Maximize, if max { "Restore" } else { "Maximise" }), (icon::CLOSE, Act::Close, "Close")].into_iter().enumerate() {
            let b = Rect::new(r.x + i as f32 * bw, 0.0, bw, bh);
            let close = act == Act::Close;
            let s = p.add(Widget { r: b, act, role: Role::Button, name: name.into(), key: "", enabled: true, tip: false, on: false, value: 0.0 });
            let mut c = p.t.text;
            // Windows' own red for closing: people know it from every other window.
            if close && s.hot { p.fill(b, 0.0, [0.769, 0.169, 0.110, if s.down { 0.9 } else { 1.0 }]); c = [1.0; 4]; } else { p.state(b, 0.0, s); }
            p.icon(b, code, 10.0, c);
        }
        p.unclip();
    }

    /// The bar at the bottom. Returns its upper edge.
    fn bar(&mut self, p: &mut Painter, w: f32, h: f32) -> f32 {
        let (b, pad, sep) = (p.px(36.0), p.px(4.0), p.px(9.0));
        let y = h - p.px(16.0) - b - 2.0 * pad;
        if self.cur.is_none() { return h; }
        let ok = self.shown_item().is_some_and(|i| i.opened.is_some());
        let zw = p.px(56.0);
        // The overview has a button where there is room for one more.
        let all = self.list.len() > 1 && w > p.px(560.0);
        let n = if all { 8.0 } else { 7.0 };
        let ew = p.measure("Edit", Font::Strong) + p.px(28.0);
        let total = n * b + (n - 1.0) * pad + zw + pad + 2.0 * sep + 2.0 * pad + 2.0 * pad + ew + pad;
        let r = Rect::new(((w - total) / 2.0).round(), y, total, b + 2.0 * pad);
        p.panel(r, 8.0);
        let mut x = r.x + pad;
        let iy = r.y + pad;
        let mut put = |p: &mut Painter, code: u16, act: Act, name: &str, key: &'static str, en: bool| { p.icon_button(Rect::new(x, iy, b, b), code, act, name, key, false, en); x += b + pad; };
        if all { put(p, icon::GRID, Act::Grid, "Overview", "G", true); }
        put(p, icon::ROTATE, Act::Rotate(true), "Rotate right", "R", ok);
        put(p, icon::DELETE, Act::Delete, "Delete", "Del", true);
        let on = self.info_on();
        p.icon_button(Rect::new(x, iy, b, b), icon::INFO, Act::Info, "Info", "I", on, true);
        let nx = x + b + pad;
        p.line_v(nx + sep / 2.0 - pad / 2.0, iy + p.px(8.0), b - p.px(16.0));
        let mut x = nx + sep;
        p.icon_button(Rect::new(x, iy, b, b), icon::MINUS, Act::ZoomOut, "Zoom out", "-", false, ok);
        x += b + pad;
        let z = self.view.zoom * 100.0 * self.shown_item().and_then(|i| i.opened.as_ref()).map_or(1.0, |o| o.doc.w as f64 / o.shown_size.0.max(1) as f64);
        let label = if !ok { String::new() } else if z < 9.95 { format!("{z:.1}%") } else { format!("{z:.0}%") };
        let zr = Rect::new(x, iy, zw, b);
        let fit = self.view.fitted && self.view.fit_zoom() < 1.0;
        let s = p.add(Widget { r: zr, act: Act::ZoomToggle, role: Role::Button, name: if fit { "Show at 100%".into() } else { "Fit to window".into() }, key: if fit { "1" } else { "0" }, enabled: ok, tip: true, on: false, value: 0.0 });
        p.state(zr, 4.0, s);
        let c = p.t.text;
        p.text(zr, &label, Font::Text, c, Align::Center);
        x += zw + pad;
        p.icon_button(Rect::new(x, iy, b, b), icon::PLUS, Act::ZoomIn, "Zoom in", "+", false, ok);
        x += b + pad;
        p.line_v(x + sep / 2.0 - pad / 2.0, iy + p.px(8.0), b - p.px(16.0));
        x += sep;
        // The only button with a word and a colour, because it is the only door to another mode.
        p.button(Rect::new(x, iy + p.px(2.0), ew, b - p.px(4.0)), "Edit", Act::Edit, "E", true, ok);
        x += ew + pad;
        let full = self.full.is_some();
        p.icon_button(Rect::new(x, iy, b, b), if full { icon::UNFULL } else { icon::FULL }, Act::Fullscreen, if full { "Leave full screen" } else { "Full screen" }, "F", false, true);
        x += b + pad;
        p.icon_button(Rect::new(x, iy, b, b), icon::MORE, Act::More, "More", "", self.menu.as_ref().is_some_and(|m| m.up) && self.ui_more, true);
        r.y
    }

    /// Empty window, files that are gone, damaged or unknown.
    fn messages(&mut self, p: &mut Painter, w: f32, h: f32) {
        let (head, sub, act): (String, String, Option<(&str, Act)>) = if self.cur.is_none() {
            ("Open a photo, video or song".into(), "Press Ctrl+O, or drop a file here.".into(), Some(("Open", Act::Open)))
        } else if let Some(e) = self.shown_item().and_then(|i| i.err.clone()) {
            let more = self.idx + 1 < self.list.len();
            let next = || more.then_some(("Next file", Act::Next));
            match e {
                OpenError::Gone => ("This file is no longer available".into(), format!("{} was moved or deleted, or its drive is gone.", self.name()), next()),
                OpenError::Unsupported(_, None) if self.cur.as_ref().is_some_and(|p| cp_core::decode::is_known(p)) => ("This file is not what its name says".into(), format!("{} contains no photo or video that can be read.", self.name()), next()),
                OpenError::Unsupported(t, None) => (format!("Clearpane cannot show {t} files"), self.name(), Some(("Open with another app", Act::OpenWith))),
                OpenError::Unsupported(t, Some(c)) => (format!("{t} needs an extension from Windows"), format!("Install {c} from the Microsoft Store, then open the file again."), Some(("Open with another app", Act::OpenWith))),
                OpenError::Damaged(d) => ("This file is damaged".into(), format!("Nothing in it could be read. {d}"), next()),
                OpenError::Io(d) => ("This file could not be read".into(), d, next()),
                OpenError::NoSound => ("There is no sound device".into(), "Connect speakers or headphones, then open the file again.".into(), next()),
                OpenError::Cancelled | OpenError::Media(_) => return,
            }
        } else {
            if self.shown_item().and_then(|i| i.opened.as_ref()).is_some_and(|o| o.doc.damaged.load(Ordering::Relaxed)) && self.toast.is_none() {
                let t = "This file is damaged. Showing what could be read.";
                let tw = p.measure(t, Font::Text);
                let r = Rect::new(((w - tw - p.px(60.0)) / 2.0).round(), h - p.px(116.0), tw + p.px(60.0), p.px(40.0));
                p.panel(r, 6.0);
                let c = p.t.text;
                p.icon(Rect::new(r.x + p.px(12.0), r.y, p.px(24.0), r.h), icon::WARN, 16.0, c);
                p.text(Rect::new(r.x + p.px(44.0), r.y, tw + 1.0, r.h), t, Font::Text, c, Align::Left);
            }
            return;
        };
        let keep = p.alpha;
        p.alpha = 1.0;
        let tw = p.px(480.0).min(w - p.px(32.0));
        let x = ((w - tw) / 2.0).round();
        let sh = p.measure_in(&sub, Font::Text, tw).1;
        let mut y = ((h - p.px(28.0 + 8.0 + 24.0 + 36.0) - sh) / 2.0).round();
        let (t, q) = (p.t.text, p.t.quiet);
        p.text(Rect::new(x, y, tw, p.px(28.0)), &head, Font::Title, t, Align::Center);
        y += p.px(36.0);
        p.wrapped(Rect::new(x, y, tw, sh), &sub, Font::Text, q, Align::Center);
        p.label(Rect::new(x, y - p.px(36.0), tw, sh + p.px(36.0)), &format!("{}. {}", tr(&head), tr(&sub)));
        y += sh + p.px(24.0);
        if let Some((l, a)) = act {
            let bw = p.measure(l, Font::Strong) + p.px(40.0);
            p.button(Rect::new(((w - bw) / 2.0).round(), y, bw, p.px(36.0)), l, a, "", true, true);
        }
        p.alpha = keep;
    }

    pub fn open_menu(&mut self, at: (f32, f32), up: bool, items: Vec<Option<MenuItem>>) { if items.iter().flatten().next().is_none() { return; } self.menu = Some(Menu { at, up, items, split: usize::MAX }); self.ui.focus = None; self.dirty = true; }
    fn paint_menu(&mut self, p: &mut Painter, w: f32, h: f32) {
        let m = self.menu.as_ref().unwrap();
        let (row, pad, sep) = (p.px(32.0), p.px(4.0), p.px(9.0));
        let checks = m.items.iter().flatten().any(|i| i.on);
        let tick = if checks { p.px(20.0) } else { 0.0 };
        // A long menu stands in two columns.
        let n = m.items.len();
        let split = m.split.min(n);
        let cols = if split < n { 2.0 } else { 1.0 };
        let mut mw = p.px(if checks { 120.0 } else { 200.0 });
        for i in m.items.iter().flatten() { mw = mw.max(p.measure(&i.label, Font::Text) + if i.key.is_empty() { 0.0 } else { p.measure(i.key, Font::Small) + p.px(32.0) } + p.px(24.0) + tick); }
        let head = if self.spot.is_some() { row + sep } else { 0.0 };
        mw = mw.max(self.spot_head_width(p));
        mw = mw.min((w - p.px(16.0)) / cols).floor();
        let tall = |row: f32, a: usize, b: usize| m.items[a..b].iter().map(|i| if i.is_some() { row } else { sep }).sum::<f32>();
        let high = |row: f32| head + tall(row, 0, split).max(tall(row, split, n)) + 2.0 * pad;
        // In a low window the rows move closer together.
        let row = if high(row) > h - p.px(16.0) { (row * (h - p.px(16.0)) / high(row)).floor().max(p.px(18.0)) } else { row };
        let mh = high(row);
        let x = m.at.0.min(w - mw * cols - p.px(8.0)).max(p.px(8.0)).round();
        let y = (if m.up { m.at.1 - mh } else { m.at.1 }).min(h - mh - p.px(8.0)).max(p.px(8.0)).round();
        p.alpha = 1.0;
        p.ui.floor = p.ui.list.len();
        let r = Rect::new(x, y, mw * cols, mh);
        p.panel(r, 8.0);
        if cols > 1.0 { p.line_v(x + mw, y + pad * 2.0, mh - pad * 4.0); }
        if head > 0.0 { self.paint_spot_head(p, Rect::new(x, y + pad, mw, row)); p.line_h(x + pad, y + pad + row + sep / 2.0, mw - 2.0 * pad); }
        let (mut x, first) = (x, y + pad + head);
        let mut y = first;
        for (k, i) in self.menu.as_ref().unwrap().items.iter().enumerate() {
            if k == split { x += mw; y = first; if i.is_none() { continue; } }
            let Some(i) = i else { p.line_h(x + pad, y + sep / 2.0, mw - 2.0 * pad); y += sep; continue };
            let b = Rect::new(x + pad, y, mw - 2.0 * pad, row);
            let s = p.add(Widget { r: b, act: i.act.clone(), role: Role::Menu, name: i.label.clone(), key: i.key, enabled: i.enabled, tip: false, on: false, value: 0.0 });
            p.state(b, 4.0, s);
            let (mut c, q) = (p.t.text, p.t.quiet);
            if !i.enabled { c[3] = 0.36; }
            let t = Rect::new(b.x + p.px(8.0) + tick, b.y, b.w - p.px(16.0) - tick, b.h);
            if i.on { p.icon(Rect::new(b.x + p.px(4.0), b.y, p.px(20.0), b.h), icon::CHECK, 12.0, c); }
            let kw = if i.key.is_empty() { 0.0 } else { p.measure(i.key, Font::Small) + p.px(12.0) };
            p.text(Rect::new(t.x, t.y, t.w - kw, t.h), &i.label, Font::Text, c, Align::Left);
            p.text(t, i.key, Font::Small, q, Align::Right);
            y += row;
        }
    }
    fn paint_question(&mut self, p: &mut Painter, w: f32, h: f32, f: &[PathBuf]) {
        let name = f[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        p.alpha = 1.0;
        p.fill(Rect::new(0.0, 0.0, w, h), 0.0, [0.0, 0.0, 0.0, 0.4]);
        p.ui.floor = p.ui.list.len();
        let bw = p.px(400.0).min(w - p.px(32.0));
        let inner = bw - p.px(48.0);
        let sub = if f.len() == 1 { format!("This drive has no recycle bin. {name} cannot be brought back.") } else { format!("This drive has no recycle bin. {} files cannot be brought back.", f.len()) };
        let sh = p.measure_in(&sub, Font::Text, inner).1;
        let bh = p.px(24.0 + 28.0 + 8.0 + 24.0 + 36.0 + 24.0) + sh;
        let r = Rect::new(((w - bw) / 2.0).round(), ((h - bh) / 2.0).round(), bw, bh);
        p.panel(r, 8.0);
        let x = r.x + p.px(24.0);
        let (t, q) = (p.t.text, p.t.quiet);
        p.text(Rect::new(x, r.y + p.px(24.0), inner, p.px(28.0)), "Delete for good?", Font::Title, t, Align::Left);
        p.wrapped(Rect::new(x, r.y + p.px(60.0), inner, sh), &sub, Font::Text, q, Align::Left);
        let half = (inner - p.px(8.0)) / 2.0;
        let y = r.bottom() - p.px(60.0);
        p.button(Rect::new(x, y, half, p.px(36.0)), "Delete for good", Act::DeleteForever, "", false, true);
        p.button(Rect::new(x + half + p.px(8.0), y, half, p.px(36.0)), "Keep it", Act::CloseDialog, "", true, true);
    }
    /// Three movement feels side by side, without saying what they are.
    fn paint_feel(&mut self, p: &mut Painter, w: f32) {
        p.alpha = 1.0;
        let t = "Zoom and drag with each one. Which feels best?";
        let tw = p.measure(t, Font::Text);
        let (b, g) = (p.px(44.0), p.px(8.0));
        let kw = p.measure("Keep this one", Font::Strong) + p.px(32.0);
        let total = tw + 3.0 * b + 4.0 * g + kw + p.px(32.0);
        let r = Rect::new(((w - total) / 2.0).round(), p.px(56.0), total, p.px(52.0));
        p.panel(r, 8.0);
        let c = p.t.text;
        p.text(Rect::new(r.x + p.px(16.0), r.y, tw + 1.0, r.h), t, Font::Text, c, Align::Left);
        let mut x = r.x + p.px(16.0) + tw + 2.0 * g;
        for (i, l) in ["A", "B", "C"].into_iter().enumerate() {
            let q = Rect::new(x, r.y + p.px(8.0), b, p.px(36.0));
            let on = self.set.feel == i as u8;
            if on { p.fill(q, p.px(4.0), p.t.hover); p.fill(Rect::new(q.x, q.bottom() - p.px(2.0), q.w, p.px(2.0)), 0.0, p.t.accent); }
            p.button(q, l, Act::Feel(i as u8), "", false, true);
            x += b + g / 2.0;
        }
        p.button(Rect::new(r.right() - kw - p.px(8.0), r.y + p.px(8.0), kw, p.px(36.0)), "Keep this one", Act::FeelKeep, "", true, true);
    }

    // ---------------------------------------------------------------- what happens

    pub fn run(&mut self, a: Act) {
        let c = self.view.center();
        let step = self.view.feel.step.powi(2);
        self.dirty = true;
        match a {
            Act::Prev => self.go(-1),
            Act::Next => self.go(1),
            Act::ZoomIn => self.view.zoom_by(step, c),
            Act::ZoomOut => self.view.zoom_by(1.0 / step, c),
            Act::Fit => { let z = self.view.fit_zoom(); self.view.zoom_to(z, c); }
            Act::Full100 => self.view.zoom_to(1.0, c),
            Act::ZoomToggle => if self.view.fitted && self.view.fit_zoom() < 1.0 { self.view.zoom_to(1.0, c) } else { let z = self.view.fit_zoom(); self.view.zoom_to(z, c) },
            Act::Rotate(right) => self.rotate(right),
            Act::Delete => { let v = self.targets(); self.delete_these(v); }
            Act::Undo => self.take_back(),
            Act::DeleteForever => if let Some(v) = self.ask_delete.take() { self.batch(batch::Job::Erase, v); },
            Act::CloseDialog => { self.end_question(); }
            Act::Grid | Act::Cell(_) | Act::Pick(_) | Act::PickAll | Act::GridSize(_) => self.grid_act(a),
            Act::MoveTo(_) | Act::CopyTo(_) | Act::CopyFiles | Act::Rename | Act::NameOk | Act::Convert | Act::ConvKind(_) | Act::ConvSide(_) | Act::ConvSub(_) | Act::ConvStrip | Act::ConvGo => self.file_act(a),
            Act::ReadText => self.read_text(),
            Act::Map => self.show_map(),
            Act::CheckUpdate => self.check_update(),
            Act::GetUpdate => shellops::open_url("https://github.com/Anomo1/clearpane/releases/latest"),
            Act::Fullscreen => self.fullscreen(),
            Act::Minimize => unsafe { let _ = ShowWindow(self.hwnd, SW_MINIMIZE); },
            Act::Maximize => unsafe { let _ = ShowWindow(self.hwnd, if IsZoomed(self.hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); },
            Act::Close => self.close(),
            Act::More => {
                if self.menu.take().is_some() { return; }
                self.ui_more = true;
                self.spot = None;
                let r = self.ui.find(&Act::More).map(|w| w.r).unwrap_or_default();
                let mut items = vec![mi("Open", "Ctrl+O", Act::Open), mi("New window", "Ctrl+N", Act::NewWindow), mi("Save a copy", "Ctrl+S", Act::SaveCopy), None];
                items.extend(self.file_items());
                items.extend([None, mi("Copy image", "Ctrl+C", Act::CopyImage), mi("Copy path", "", Act::CopyPath), mi("Show in folder", "", Act::ShowInFolder)]);
                let whole = self.shown_doc().is_some_and(|d| d.w * d.h <= 200_000_000);
                if self.playing().is_none() { items.extend([None, mi("Print", "Ctrl+P", Act::Print), mi("Set as wallpaper", "", Act::Wallpaper)]); }
                let split = items.len();
                items.extend([mi("Overview", "G", Act::Grid), mi("Film strip", "T", Act::Strip), mi("Slideshow", "F5", Act::Slideshow), mi("Compare side by side", "C", Act::Compare), None, mi("Keep zoom for the next photo", "L", Act::KeepView), mi("Always on top", "Ctrl+T", Act::OnTop), mi("With subfolders", "", Act::Subfolders), mi("Order", "", Act::OrderMenu)]);
                items.extend([None, mi("Settings", "Ctrl+,", Act::Settings)]);
                for i in items.iter_mut().flatten() { match i.act { Act::Print | Act::Wallpaper => i.enabled = whole, Act::SaveCopy => i.enabled = self.shown == self.cur && self.shown_item().is_some_and(|i| i.err.is_none()), Act::Slideshow => i.enabled = self.list.len() > 1, Act::Compare => { i.on = self.linked; i.enabled = self.cur.is_some(); } Act::KeepView => i.on = self.set.keep_view, Act::OnTop => i.on = self.on_top, Act::Subfolders => { i.on = matches!(self.from, folder::From::Tree(_)); i.enabled = self.cur.is_some(); } Act::Strip => { i.on = self.panels.strip; i.enabled = self.list.len() > 1 } _ => {} } }
                if self.shown_item().is_none_or(|i| i.opened.is_none()) && !self.on_video() { for i in items.iter_mut().flatten() { if i.act == Act::CopyImage { i.enabled = false; } } }
                self.open_menu((r.x, r.y - self.px(8.0)), true, items);
                if let Some(m) = &mut self.menu { m.split = split; }
            }
            Act::Open => self.pick_file(),
            Act::NewWindow | Act::CellWindow(_) | Act::Compare | Act::KeepView | Act::OnTop | Act::Subfolders | Act::OrderMenu | Act::Order(_) | Act::SetOne(_) | Act::SetPlayer(_) | Act::Paste => self.list_act(a),
            Act::CopyPath => if let Some(p) = self.targets().first() { let s = p.to_string_lossy().into_owned(); self.copy_text(&s, "Path copied"); },
            Act::CopyPosition => self.copy_position(),
            Act::CopyColor => self.copy_color(),
            Act::WhatIs => self.what_is(),
            Act::SkyClose | Act::SkyRetry | Act::SkyLink(_) | Act::SkyGo(_) | Act::SkyBack => self.sky_act(a),
            Act::CopyImage => if self.on_video() { self.copy_frame() } else { self.copy_image() },
            Act::Play | Act::Skip(_) | Act::Frame(_) | Act::Mute | Act::Speed(_) | Act::SpeedMenu | Act::TrackMenu | Act::Track(..) | Act::StartOver => self.media_act(a),
            Act::Seek | Act::Volume | Act::PlayIs(_) => {}
            Act::ShowInFolder => if let Some(p) = self.targets().first() { shellops::show_in_folder(p); },
            Act::OpenWith => if let Some(p) = &self.cur { shellops::open_with(p, self.hwnd); },
            Act::Feel(i) => { self.set.feel = i; self.apply_settings(); }
            Act::FeelKeep => { self.feel_test = false; self.keep_settings(); self.say("Saved. You can change it in Settings.", None, 4.0); }
            Act::Info => { self.sky.open = false; self.panels.info ^= true; self.set.info = self.panels.info; self.save_settings_at = self.now() + 0.5; }
            Act::Strip => { self.panels.strip ^= true; self.set.strip = self.panels.strip; self.save_settings_at = self.now() + 0.5; }
            Act::Go(i) => { let d = i as isize - self.idx as isize; self.go(d); }
            Act::Slideshow => self.slideshow(),
            Act::SaveCopy => self.save_copy(),
            Act::Print => self.print(),
            Act::Wallpaper => self.wallpaper(),
            Act::Settings => self.open_settings(),
            Act::SlideSecs(_) | Act::SlideMixed | Act::CloseSettings | Act::SetLang(_) | Act::SetTheme(_) | Act::SetWheel(_) | Act::SetSave(_) | Act::Flip(_) | Act::ClearCache | Act::CachePlace | Act::MakeDefault | Act::Licences => self.set_act(a),
            Act::SetZoom | Act::SetCache | Act::SetQuality => {}
            Act::Edit => self.start_edit(),
            Act::CutStart | Act::CutEnd | Act::CutSplit | Act::CutDrop | Act::CutPitch | Act::CutMute | Act::CutLevel | Act::CutOut(_) | Act::CutFast(_) | Act::CutSize(_) => self.film_act(a),
            Act::StopSave(i) => self.stop_saving(i),
            Act::ShowSaved => { self.toast = None; if let Some(p) = self.saved_at.take() { self.open(p, None); } }
            Act::EditAgain => self.edit_again(),
            Act::CutEdge(_) | Act::CutSpeed | Act::CutVolume | Act::CutFadeIn | Act::CutFadeOut | Act::EdCompare | Act::EdAngle | Act::EdSlide(_) | Act::EdTilt(_) | Act::EdStrength | Act::EdThick | Act::EdBrush | Act::EdFrame | Act::EdCurve | Act::EdMark | Act::EdFix | Act::EdText | Act::NameField | Act::Nothing => {}
            Act::EdTool(_) | Act::EdCancel | Act::EdKeep | Act::EdDiscard | Act::EdSave | Act::EdSaveMenu | Act::EdStrip | Act::EdReplace | Act::EdStop | Act::EdUndo | Act::EdRedo | Act::EdReset | Act::EdRatio(_) | Act::EdTurn(_) | Act::EdFlip(_) | Act::EdFill(_) | Act::EdAuto(_) | Act::EdMore | Act::EdChannel(_) | Act::Field(_) | Act::EdLook(_) | Act::EdKind(_) | Act::EdInk(_) | Act::EdErase | Act::EdCure(_) | Act::EdSource | Act::EdPercent(_) | Act::EdUnder(_) => self.ed_act(a),
        }
    }
    fn rotate(&mut self, right: bool) {
        let Some(p) = self.shown.clone() else { return };
        let Some(it) = self.items.get_mut(&p) else { return };
        for _ in 0..if right { 1 } else { 3 } { it.orientation = turn_right(it.orientation); }
        // A film keeps its turn in our own list. Writing it anew would take long and cost quality.
        if it.media.is_some() { let (o, s) = (it.orientation, it.stamp); self.rotate_media(); if self.save_turns { if let Some(k) = cp_core::turnkinds::quarters(1, o) { files::remember(&p, s, k); self.writing(files::write_turns); } } return; }
        if let Some((w, h)) = it.size() { self.view.set_image(w, h); }
        self.keep_turn(&p);
    }
    /// What a screen reader asked for.
    fn wish(&mut self, w: crate::uia::Wish) {
        use crate::uia::Wish::*;
        match w { Do(a) => self.press(a), Focus(a) => { self.ui.focus = Some(a); self.ui.ring = true; } Slide(a, k) => self.slid(&a, k, true), Text(..) => {} }
        self.dirty = true;
    }
    fn slid(&mut self, a: &Act, k: f64, done: bool) { if matches!(a, Act::Seek | Act::Volume) { self.slide(a, k, done) } else if ed_slides(a) { self.ed_slide(a, k) } else { self.set_slide(a, k) } }
    /// Quiet at once, also when the next file takes a while.
    fn hush(&mut self) { if let Some(m) = &self.media { m.quiet(); } }
    fn pick_file(&mut self) {
        use windows::Win32::UI::Controls::Dialogs::*;
        let mut buf = [0u16; 2048];
        let ext = cp_core::decode::IMAGE_EXT.iter().chain(cp_core::decode::VIDEO_EXT).chain(cp_core::decode::AUDIO_EXT).map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";");
        let filter: Vec<u16> = format!("{}\0{ext}\0{}\0*.*\0\0", tr("Photos, videos and sound"), tr("All files")).encode_utf16().collect();
        let dir = self.cur.as_ref().and_then(|p| p.parent()).map(HSTRING::from).unwrap_or_default();
        let mut o = OPENFILENAMEW { lStructSize: size_of::<OPENFILENAMEW>() as u32, hwndOwner: self.hwnd, lpstrFilter: windows::core::PCWSTR(filter.as_ptr()), lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()), nMaxFile: 2048, lpstrInitialDir: windows::core::PCWSTR(dir.as_ptr()), Flags: OFN_FILEMUSTEXIST | OFN_EXPLORER | OFN_NOCHANGEDIR, ..Default::default() };
        if unsafe { GetOpenFileNameW(&mut o) }.as_bool() { let n = buf.iter().position(|c| *c == 0).unwrap_or(0); self.open(PathBuf::from(String::from_utf16_lossy(&buf[..n])), None); }
    }
    /// The picture as shown (turned), in sRGB, plus the file itself.
    fn copy_image(&mut self) {
        let (Some(it), Some(p)) = (self.shown_item(), self.shown.clone()) else { return };
        let Some(o) = it.opened.clone() else { return };
        let (ori, inbox, wake) = (it.orientation, self.inbox.clone(), self.wake);
        if o.doc.w * o.doc.h > 12_000_000 { self.say("Copying", None, 10.0); }
        std::thread::Builder::new().name("copy".into()).spawn(move || {
            let (w, h) = (o.doc.w, o.doc.h);
            if w * h > 60_000_000 {
                // Nobody can paste a gigapixel bitmap. The file itself always works.
                let d = shellops::prepare(&shellops::Clip { text: None, files: &[p], image: None });
                return App::send(&inbox, wake, Msg::Clipboard(d, "Copied as a file. The image is too large to copy as a picture."));
            }
            let mut px = vec![0u8; w * h * 4];
            if o.doc.pic.read(0, 0, w, h, &mut px, w * 4, &mut Default::default()).is_err() { return App::send(&inbox, wake, Msg::Say("The image could not be read.".into())); }
            cp_core::color::convert(&mut px, o.icc.as_ref().map(|i| i.as_slice()), None);
            let (px, w, h) = cp_core::orient::apply(&px, w, h, ori);
            let d = shellops::prepare(&shellops::Clip { text: None, files: &[p], image: Some((&px, w, h)) });
            App::send(&inbox, wake, Msg::Clipboard(d, "Image copied"));
        }).expect("thread");
    }

    // ---------------------------------------------------------------- input

    pub fn message(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let xy = || ((lp.0 & 0xffff) as i16 as f64, ((lp.0 >> 16) & 0xffff) as i16 as f64);
        let now = self.now();
        match msg {
            WM_NCHITTEST => unsafe {
                let r = DefWindowProcW(self.hwnd, msg, wp, lp);
                if r.0 != HTCLIENT as isize { return Some(r); }
                let mut p = POINT { x: xy().0 as i32, y: xy().1 as i32 };
                let _ = ScreenToClient(self.hwnd, &mut p);
                let q = (p.x as f64, p.y as f64);
                if let Some(w) = self.ui.at(q) { return Some(LRESULT(if w.act == Act::Maximize { HTMAXBUTTON } else { HTCLIENT } as isize)); }
                if self.full.is_none() && self.ui.floor == 0 {
                    if !IsZoomed(self.hwnd).as_bool() && p.y < self.px(6.0) as i32 { return Some(LRESULT(HTTOP as isize)); }
                    if p.y < self.px(44.0) as i32 { return Some(LRESULT(HTCAPTION as isize)); }
                }
                return Some(LRESULT(HTCLIENT as isize));
            },
            // The maximise button belongs to Windows so that its snap layouts appear. Its clicks arrive here.
            WM_NCMOUSEMOVE => unsafe { let mut p = POINT { x: xy().0 as i32, y: xy().1 as i32 }; let _ = ScreenToClient(self.hwnd, &mut p); self.pointer((p.x as f64, p.y as f64), now); let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: self.hwnd, dwHoverTime: 0 }); self.dirty = true; return None; },
            WM_NCLBUTTONDOWN if wp.0 == HTMAXBUTTON as usize => self.ui.down = Some(Act::Maximize),
            WM_NCLBUTTONUP if wp.0 == HTMAXBUTTON as usize => if self.ui.down.take() == Some(Act::Maximize) { self.run(Act::Maximize) },
            // On the invisible test desktop Windows says at once that the real pointer is elsewhere.
            WM_NCMOUSELEAVE | WM_MOUSELEAVE if std::env::var_os("CLEARPANE_TEST").is_none() => { self.inside = false; self.dirty = true; return None; }
            WM_MOUSEMOVE => {
                let p = xy();
                unsafe { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 }); }
                if let Some(a) = self.ui.down.clone().filter(slides) { self.mouse = p; self.last_move = now; if let Some(r) = self.ui.find(&a).map(|w| w.r) { self.slid(&a, ((p.0 - r.x as f64) / r.w as f64).clamp(0.0, 1.0), false); } return self.done(); }
                if self.ui.down == Some(Act::EdCurve) { self.mouse = p; self.ed_curve(p, false, false); return self.done(); }
                if self.ui.down == Some(Act::NameField) { self.mouse = p; if let Some(n) = &mut self.naming { n.e.mouse(p.0 as f32, p.1 as f32, false, false, false); n.e.touched = now; } return self.done(); }
                if let (Some(Act::Cell(i)), Some(q)) = (self.ui.down.clone(), self.pressed_at) { if (p.0 - q.0).hypot(p.1 - q.1) > self.px(6.0) as f64 { self.drag_out(i); return self.done(); } }
                if matches!(self.ui.down, Some(Act::CutEdge(_))) { self.mouse = p; self.edge_move(p); return self.done(); }
                if self.ed_move(p) { self.mouse = p; return self.done(); }
                self.media_moved(p);
                if self.view.dragging() { self.view.drag_move(p, now); self.mouse = p; self.dirty = true; } else { self.pointer(p, now); }
                return Some(LRESULT(0));
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let mut p = POINT { x: xy().0 as i32, y: xy().1 as i32 };
                unsafe { let _ = ScreenToClient(self.hwnd, &mut p); }
                let (d, at) = ((wp.0 >> 16) as i16 as f64, (p.x as f64, p.y as f64));
                let ctrl = wp.0 & 8 != 0;
                if self.menu.is_some() || self.asking() { return Some(LRESULT(0)); }
                if !self.panels.settings && self.grid_wheel(d, ctrl) { return self.done(); }
                if self.ed_wheel(d, at) || self.panel_wheel(d, at) { return self.done(); }
                if self.media_wheel(d, at, ctrl, msg == WM_MOUSEHWHEEL) { return self.done(); }
                if self.shown_doc().is_none() && !self.on_video() { return Some(LRESULT(0)); }
                if msg == WM_MOUSEHWHEEL { self.view.pan(-d, 0.0); }
                // Two fingers on a touchpad move the picture. Pinching arrives as Ctrl and wheel.
                else if !ctrl && touchpad() { self.view.pan(0.0, d); }
                else if self.set.wheel_next && !ctrl && !self.editing() { if d < 0.0 { self.go(1) } else { self.go(-1) } }
                else if ctrl && !self.editing() { self.view.wheel_free(d, at); }
                else { self.view.wheel(d, at); }
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let p = xy();
                self.pointer(p, now);
                self.ui.ring = false;
                self.ui.focus = None;
                unsafe { SetCapture(self.hwnd); }
                if let Some(w) = self.ui.at(p).cloned() {
                    let q = if w.act == Act::EdText { self.text_point(p) } else { p };
                    if let Some(f) = self.editor.as_mut().and_then(|e| e.field.as_mut()) { if f.act == w.act { f.mouse(q.0 as f32, q.1 as f32, true, msg == WM_LBUTTONDBLCLK, false); f.touched = now; return self.done(); } }
                    if !matches!(w.act, Act::EdInk(_) | Act::EdThick) || self.editor.as_ref().is_none_or(|e| !e.typing()) { self.close_field(true); }
                    if w.enabled { self.ui.down = Some(w.act.clone()); }
                    self.pressed_at = Some(p);
                    if w.act == Act::NameField { if let Some(n) = &mut self.naming { n.e.mouse(p.0 as f32, p.1 as f32, true, msg == WM_LBUTTONDBLCLK, false); n.e.touched = now; } return self.done(); }
                    if w.enabled && w.act == Act::EdCompare { self.ed_compare(); }
                    if w.act == Act::EdCurve { self.ed_curve(p, true, false); return self.done(); }
                    if let Act::CutEdge(i) = w.act { self.edge_down(i); return self.done(); }
                    if msg == WM_LBUTTONDBLCLK && ed_slides(&w.act) { self.ui.down = None; self.ed_zero(&w.act); return self.done(); }
                    if w.role == Role::Slider { self.slid(&w.act, ((p.0 - w.r.x as f64) / w.r.w as f64).clamp(0.0, 1.0), false); }
                    return self.done();
                }
                if self.menu.take().is_some() || self.asking() { return self.done(); }
                if std::mem::take(&mut self.panels.settings) || self.editor.as_ref().is_some_and(|e| e.asking) { return self.done(); }
                if self.grid_on() { return self.done(); }
                if self.ed_down(p, msg == WM_LBUTTONDBLCLK) { return self.done(); }
                if self.playing().is_some() { self.media_down(p, msg == WM_LBUTTONDBLCLK); return self.done(); }
                if msg == WM_LBUTTONDBLCLK && self.shown_doc().is_some() {
                    if self.view.fitted && self.view.fit_zoom() < 1.0 { self.view.zoom_to(1.0, p) } else { let z = self.view.fit_zoom(); self.view.zoom_to(z, p) }
                    return self.done();
                }
                self.pressed_at = Some(p);
                self.view.drag_start(p);
            }
            WM_LBUTTONUP => {
                let p = xy();
                unsafe { let _ = ReleaseCapture(); }
                if self.ui.down == Some(Act::EdCurve) { self.ui.down = None; self.ed_curve(p, false, true); return self.done(); }
                if matches!(self.ui.down, Some(Act::CutEdge(_))) { self.ui.down = None; self.edge_up(p); return self.done(); }
                if self.ed_up() { return self.done(); }
                if let Some(a) = self.ui.down.clone().filter(slides) { self.ui.down = None; if let Some(r) = self.ui.find(&a).map(|w| w.r) { self.slid(&a, ((p.0 - r.x as f64) / r.w as f64).clamp(0.0, 1.0), true); } return self.done(); }
                if self.media_up() { self.view.drag_end(now + 1.0); return self.done(); }
                if let Some(d) = self.ui.down.take() { if self.ui.at(p).is_some_and(|w| w.act == d) { self.press(d); } return self.done(); }
                self.pressed_at = None;
                self.view.drag_end(now);
            }
            // The top strip moves the window, but a right click there still means the picture.
            WM_NCRBUTTONDOWN if wp.0 == HTCAPTION as usize => self.menu = None,
            WM_NCRBUTTONUP if wp.0 == HTCAPTION as usize => unsafe { let mut p = POINT { x: xy().0 as i32, y: xy().1 as i32 }; let _ = ScreenToClient(self.hwnd, &mut p); self.spot_menu((p.x as f64, p.y as f64)); },
            // The middle button moves the picture, also where the left one draws.
            WM_MBUTTONDOWN => { let p = xy(); self.pointer(p, now); if self.ui.at(p).is_none() && self.shown_doc().is_some() { unsafe { SetCapture(self.hwnd); } self.view.drag_start(p); } }
            WM_MBUTTONUP => { if self.view.dragging() { unsafe { let _ = ReleaseCapture(); } self.view.drag_end(now); } }
            WM_RBUTTONDOWN => { let p = xy(); self.pointer(p, now); self.menu = None; }
            WM_RBUTTONUP => { let p = xy(); if self.ui.at(p).is_none_or(|w| w.act == Act::Seek && self.on_audio() || matches!(w.act, Act::Cell(_) | Act::Pick(_))) && !self.view.dragging() { self.spot_menu(p); } }
            // Shift+F10 and the menu key: the middle of the window.
            WM_CONTEXTMENU => if lp.0 == -1 { let c = self.view.center(); self.spot_menu(c); },
            WM_CAPTURECHANGED => { self.ed_up(); if self.view.dragging() { self.view.drag_end(now + 1.0); } self.ui.down = None; self.dirty = true; return None; }
            WM_CHAR => { if self.name_char(wp.0 as u16) { return self.done(); } if self.ed_char(wp.0 as u16) { return self.done(); } return None; }
            WM_KEYUP => { self.ed_key_up(VIRTUAL_KEY(wp.0 as u16)); return None; }
            WM_SETCURSOR if (lp.0 & 0xffff) as u32 == HTCLIENT => { if matches!(self.ui.hot, Some(Act::SkyGo(_))) { unsafe { if let Ok(c) = LoadCursorW(None, IDC_HAND) { SetCursor(Some(c)); return Some(LRESULT(1)); } } } if let Some(c) = self.ed_cursor() { unsafe { if let Ok(c) = LoadCursorW(None, c) { SetCursor(Some(c)); return Some(LRESULT(1)); } } } return None; }
            WM_KEYDOWN | WM_SYSKEYDOWN => return self.key(wp.0 as u16, lp),
            WM_CLOSE => self.close(),
            WM_SIZE => { if self.visible && wp.0 != SIZE_MINIMIZED as usize { if let Err(e) = self.frame() { eprintln!("{e}"); } } }
            WM_EXITSIZEMOVE => { self.remember_window(); self.screen_changed(); }
            WM_DPICHANGED => unsafe { let r = &*(lp.0 as *const RECT); let _ = SetWindowPos(self.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); self.screen_changed(); },
            WM_DISPLAYCHANGE => self.screen_changed(),
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED => { self.theme_changed(); if std::env::var_os("CLEARPANE_TEST").is_none() { self.screen_changed(); } return None; }
            WM_GETMINMAXINFO => unsafe { let m = &mut *(lp.0 as *mut MINMAXINFO); m.ptMinTrackSize = POINT { x: (480.0 * self.dpi) as i32, y: (360.0 * self.dpi) as i32 }; },
            WM_GETOBJECT if lp.0 as i32 == windows::Win32::UI::Accessibility::UiaRootObjectId => {
                if self.uia.is_none() { let (i, w) = (self.inbox.clone(), self.wake); self.uia = Some(crate::uia::Uia::new(self.hwnd, move |x| App::send(&i, w, Msg::Wish(x)))); }
                let name = if self.cur.is_some() { self.name() } else { "Clearpane".into() };
                let u = self.uia.as_mut().unwrap();
                let r = u.object(wp, lp);
                u.update(&self.ui.list[self.ui.floor.min(self.ui.list.len())..], &self.ui.focus, &name, vec![]);
                self.dirty = true;
                return Some(r);
            }
            WM_DROPFILES => unsafe {
                use windows::Win32::UI::Shell::*;
                let d = HDROP(wp.0 as _);
                let mut v = vec![];
                for i in 0..DragQueryFileW(d, u32::MAX, None) { let mut b = vec![0u16; DragQueryFileW(d, i, None) as usize + 1]; let n = DragQueryFileW(d, i, Some(&mut b)) as usize; if n > 0 { v.push(PathBuf::from(String::from_utf16_lossy(&b[..n]))); } }
                DragFinish(d);
                // What came from this very window is here already.
                if now - self.dragged > 0.6 { self.open_these(v); }
            },
            // The two thumb buttons of a mouse, like in a browser.
            WM_XBUTTONUP => { let back = (wp.0 >> 16) & 1 != 0; if !self.editing() && !self.grid_on() && self.menu.is_none() && !self.asking() && !self.panels.settings { self.run(if back { Act::Prev } else { Act::Next }); } return Some(LRESULT(1)); }
            WM_COPYDATA => { let r = unsafe { crate::win::asked(lp) }.is_some_and(|(k, t)| self.answer(k, PathBuf::from(t))); self.dirty = true; return Some(LRESULT(r as isize)); }
            m if m == crate::win::note() => { if let Some(n) = crate::win::Note::read(wp.0, lp.0) { self.noted(n); } }
            WM_PAINT => unsafe { let _ = ValidateRect(Some(self.hwnd), None); self.dirty = true; },
            WM_ERASEBKGND => return Some(LRESULT(1)),
            _ => return None,
        }
        self.done()
    }
    fn done(&mut self) -> Option<LRESULT> { self.dirty = true; Some(LRESULT(0)) }
    /// A control was used. Menus close first.
    fn press(&mut self, a: Act) { if a != Act::More { self.menu = None; } self.run(a); }

    fn pointer(&mut self, p: (f64, f64), now: f64) {
        self.inside = true;
        if p == self.mouse { return; }
        self.mouse = p;
        self.last_move = now;
        self.view.pointer_moved(p);
        self.dirty = true;
    }

    /// Ctrl and Shift
    fn held(&self) -> (bool, bool) { let held = |v: VIRTUAL_KEY| unsafe { GetKeyState(v.0 as i32) } < 0; self.mods.unwrap_or_else(|| (held(VK_CONTROL), held(VK_SHIFT))) }
    fn key(&mut self, k: u16, lp: LPARAM) -> Option<LRESULT> {
        let (ctrl, shift) = self.held();
        if unsafe { GetKeyState(VK_MENU.0 as i32) } < 0 { return None; }
        let repeat = lp.0 & (1 << 30) != 0;
        let v = VIRTUAL_KEY(k);
        let open = self.menu.is_some() || self.asking() || self.panels.settings || self.editor.as_ref().is_some_and(|e| e.asking);
        if self.menu.is_none() && self.name_key(v, ctrl, shift) { return self.done(); }
        if self.ed_key(v, ctrl, shift, repeat) { return self.done(); }
        // Menus and questions take the keyboard.
        if v == VK_TAB || (open && matches!(v, VK_DOWN | VK_UP)) { self.ui.step(if v == VK_TAB { shift } else { v == VK_UP }); return self.done(); }
        if matches!(v, VK_RETURN | VK_SPACE) && self.ui.ring { if let Some(f) = self.ui.focus.clone() { if !repeat { self.press(f); } return self.done(); } }
        if !open && self.grid_key(v, ctrl, shift, repeat) { return self.done(); }
        if v == VK_ESCAPE {
            if self.menu.take().is_some() || self.end_question() || std::mem::take(&mut self.panels.settings) || self.editor.as_mut().is_some_and(|e| std::mem::take(&mut e.asking)) { self.ui.ring = false; self.ui.focus = None; }
            else if self.panels.show_at.take().is_some() { self.loop_again(); if self.full.is_some() { self.fullscreen(); } }
            else if self.ui.ring { self.ui.ring = false; self.ui.focus = None; }
            else if self.grid_back.is_some() && !self.editing() && !repeat { self.open_grid(); }
            else if self.full.is_some() { self.fullscreen(); } else { self.close(); }
            return self.done();
        }
        // The focused slider moves with the arrow keys.
        if let Some(a) = self.ui.focus.clone().filter(|a| self.ui.ring && matches!(v, VK_LEFT | VK_RIGHT) && matches!(a, Act::SetZoom | Act::SetCache | Act::SetQuality)) { self.slider_by(&a, if v == VK_RIGHT { 1.0 } else { -1.0 }); return self.done(); }
        if let Some(a) = self.ui.focus.clone().filter(|a| self.ui.ring && matches!(v, VK_LEFT | VK_RIGHT) && ed_slides(a)) { self.ed_nudge(&a, if v == VK_RIGHT { 1.0 } else { -1.0 } * if shift { 10.0 } else { 1.0 }); return self.done(); }
        if open || self.editing() && matches!(v, VK_LEFT | VK_RIGHT | VK_SPACE | VK_RETURN) { return Some(LRESULT(0)); }
        if self.ui.ring && matches!(v, VK_LEFT | VK_RIGHT) && self.ui.focus == Some(Act::Volume) { let d = if v == VK_RIGHT { 5.0 } else { -5.0 }; self.set_volume(self.set.volume + d, false); return self.done(); }
        if !ctrl { if let Some(a) = self.media_key(v, ctrl) { if a != Act::Nothing && !(repeat && matches!(a, Act::Play | Act::Mute)) { self.run(a); } return self.done(); } }
        let a = match (ctrl, v) {
            (false, VK_LEFT | VK_PRIOR) => Act::Prev,
            (false, VK_RIGHT | VK_NEXT | VK_SPACE) => Act::Next,
            (false, VK_HOME) => { let n = self.idx as isize; self.go(-n); return self.done(); }
            (false, VK_END) => { let n = self.list.len() as isize - 1 - self.idx as isize; self.go(n); return self.done(); }
            (_, VK_OEM_PLUS | VK_ADD) => Act::ZoomIn,
            (_, VK_OEM_MINUS | VK_SUBTRACT) => Act::ZoomOut,
            (_, VK_0 | VK_NUMPAD0) => Act::Fit,
            (_, VK_1 | VK_NUMPAD1) => Act::Full100,
            (true, VK_O) => Act::Open,
            (true, VK_N) if !repeat => Act::NewWindow,
            (true, VK_T) if !repeat => Act::OnTop,
            (true, VK_V) if !repeat => Act::Paste,
            (true, VK_W) if !repeat => Act::Close,
            (true, VK_S) if !repeat => Act::SaveCopy,
            (true, VK_P) if !repeat => { if self.shown_doc().is_none_or(|d| d.w * d.h > 200_000_000) { return self.done(); } Act::Print }
            (true, VK_OEM_COMMA) => Act::Settings,
            (true, VK_C) if shift => { self.spot = self.spot_at(self.mouse); self.media_spot = self.media_position(self.mouse); Act::CopyPosition }
            (true, VK_C) => Act::CopyImage,
            (true, VK_Z) => Act::Undo,
            _ if repeat || ctrl => return None,
            (_, VK_R) => Act::Rotate(!shift),
            (_, VK_F | VK_F11) => Act::Fullscreen,
            (_, VK_DELETE) => Act::Delete,
            (_, VK_I) => Act::Info,
            (_, VK_W) if self.has_sky() => { self.spot = self.spot_at(self.mouse); Act::WhatIs }
            (_, VK_E) => Act::Edit,
            (_, VK_T) => Act::Strip,
            (_, VK_C) => Act::Compare,
            (_, VK_L) => Act::KeepView,
            (_, VK_F5) => Act::Slideshow,
            (_, VK_G) => Act::Grid,
            (_, VK_F2) => Act::Rename,
            (_, VK_F7) => Act::MoveTo(shift),
            (_, VK_F8) => Act::CopyTo(shift),
            _ => return None,
        };
        self.run(a);
        self.done()
    }

    // ---------------------------------------------------------------- requests through the pipe

    fn request(&mut self, line: &str) -> String {
        let (cmd, arg) = line.split_once(' ').unwrap_or((line, ""));
        let test = std::env::var_os("CLEARPANE_TEST").is_some();
        match cmd {
            "open" => {
                // open <start time in QPC units or 0> <path>
                let (t, p) = arg.split_once(' ').unwrap_or(("0", arg));
                let t = t.parse::<f64>().ok().filter(|t| *t > 0.0).map(|t| t / self.freq);
                self.arrive(PathBuf::from(p), t);
                "ok".into()
            }
            "show" => { self.show(); "ok".into() }
            "feeltest" => { self.start_feel_test(); "ok".into() }
            "quit" => { crate::win::post(&crate::win::others(self.hwnd), crate::win::Note::Quit); self.quit = true; "ok".into() }
            "release" => if self.visible && self.owner { self.owner = false; std::thread::spawn(ipc::release); "ok".into() } else { "no".into() },
            // The rest is only there for tests.
            _ if !test => "error unknown".into(),
            "hide" => { self.hide(); "ok".into() }
            "hwnd" => format!("{}", self.hwnd.0 as usize),
            "windows" => serde_json::json!({ "owner": self.owner, "linked": self.linked, "top": self.on_top, "second": self.second, "pid": std::process::id(), "others": crate::win::others(self.hwnd).iter().map(|h| h.0 as usize).collect::<Vec<_>>(), "list": self.list, "stand": self.view.stand() }).to_string(),
            "grid" => self.grid_json().to_string(),
            "cut" => { let v = crate::lang::cuts(); serde_json::json!(v).to_string() }
            "carry" => { let (k, d) = arg.split_once(' ').unwrap_or_default(); let v = self.targets(); self.carry(k == "copy", v, d.into()); "ok".into() }
            "drop" => { self.open_these(arg.split('|').map(PathBuf::from).collect()); "ok".into() }
            "feel" => { self.set.feel = match arg { "B" => 1, "C" => 2, _ => 0 }; self.apply_settings(); "ok".into() }
            "set" => { let (k, v) = arg.split_once(' ').unwrap_or((arg, "")); let mut j = serde_json::to_value(&self.set).unwrap(); j[k] = serde_json::from_str(v).unwrap_or(v.into()); match serde_json::from_value(j) { Ok(s) => { self.set = s; self.set.save(&mut self.base); self.theme_changed(); "ok".into() } Err(e) => format!("error {e}") } }
            "larger" => { self.larger = arg.parse().unwrap_or(1.0); self.scale = self.dpi * self.larger; self.fonts = None; self.dirty = true; "ok".into() }
            "focus" => self.ui.focus.as_ref().and_then(|f| self.ui.find(f)).map(|w| w.name.clone()).unwrap_or_default(),
            "edit" => self.ed_json().to_string(),
            "editto" => { self.edit_to(arg.into()); "ok".into() }
            "editreplace" => { self.run(Act::EdReplace); "ok".into() }
            "saveturns" => { self.save_turns = arg == "on"; "ok".into() }
            "saveto" => { if let Some(p) = self.shown.clone() { self.save_to(p, arg.into()); } "ok".into() }
            "slow" => { self.slow = arg == "on"; "ok".into() }
            "sky" => self.sky_json().to_string(),
            "skygo" => { self.run(Act::SkyGo(arg.trim().parse().unwrap_or(255))); "ok".into() }
            "skyback" => { self.run(Act::SkyBack); "ok".into() }
            "skyat" => { let v: Vec<usize> = arg.split_whitespace().filter_map(|s| s.parse().ok()).collect(); if v.len() < 2 { return "error x y".into(); } self.spot = Some(Spot { x: v[0], y: v[1], off: v.get(2).copied().unwrap_or(0), color: None }); self.run(Act::WhatIs); "ok".into() }
            "panels" => serde_json::json!({ "info": self.info_on(), "sky": self.sky_on(), "strip": self.strip_on(), "settings": self.panels.settings, "show": self.panels.show_at.is_some(), "full": self.full.is_some(), "theme": self.set.theme, "room": self.view.inset, "set": serde_json::to_value(&self.set).unwrap_or_default() }).to_string(),
            "scale" => { self.dpi = arg.parse().unwrap_or(1.0); self.scale = arg.parse().unwrap_or(1.0); self.fonts = None; self.dirty = true; "ok".into() }
            "do" => { if arg == "Maximize" { self.run(Act::Maximize); } "ok".into() }
            "mods" => { self.mods = Some((arg.contains("ctrl"), arg.contains("shift"))); "ok".into() }
            "media" => self.media_json().to_string(),
            "lose" => { let _ = self.recover(); "ok".into() }
            "clearlog" => { self.log.clear(); "ok".into() }
            "controls" => { let v: Vec<String> = self.ui.list[self.ui.floor.min(self.ui.list.len())..].iter().map(|w| format!("[{},{},{},{},{},{},{}]", json(&w.name), w.r.x, w.r.y, w.r.w, w.r.h, w.enabled, json(&format!("{:?}", w.role)))).collect(); format!("[{}]", v.join(",")) }
            "log" => { let v: Vec<String> = self.log.iter().map(|f| format!("[{:.5},{:.5},{:.5},{:.6},{:.3},{:.3},{},{:.4},{:.4},{:.4},{:.4}]", f.t, f.dt, f.cpu, f.zoom, f.off.0, f.off.1, f.missing, f.part[0], f.part[1], f.part[2], f.part[3])).collect(); format!("[{}]", v.join(",")) }
            "grab" => { self.capture = Some(arg.into()); match self.frame() { Ok(()) => format!("{} {}", self.gfx.size.0, self.gfx.size.1), Err(e) => format!("error {e}") } }
            "stats" => {
                let marks: Vec<String> = self.marks.iter().map(|(n, t)| format!("\"{n}\":{t:.1}")).collect();
                let d = self.shown_doc();
                let (private, working) = memory();
                format!("{{\"marks\":{{{}}},\"cur\":{},\"shown\":{},\"idx\":{},\"count\":{},\"zoom\":{},\"target\":{},\"off\":[{},{}],\"fitted\":{},\"private_mb\":{private},\"working_mb\":{working},\"tiles\":{},\"gpu_mb\":{},\"kept\":{},\"kept_total\":{},\"idle\":{},\"soft\":{},\"alpha\":{},\"toast\":{},\"err\":{},\"damaged\":{},\"items\":{},\"visible\":{},\"anim\":{},\"rough\":{},\"size\":[{},{}],\"tip\":{}}}",
                    marks.join(","), json(&self.name()), json(&self.shown.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()), self.idx, self.list.len(), self.view.zoom, self.view.target, self.view.off.0, self.view.off.1, self.view.fitted,
                    self.gfx.count(), self.gfx.bytes() >> 20, d.as_ref().map_or(0, |d| d.kept_done.load(Ordering::Relaxed)), d.as_ref().map_or(0, |d| d.kept_total()), self.loader.idle() && (!self.dirty || self.playing().is_some()) && self.cur == self.shown, self.gfx.soft, self.alpha,
                    json(self.toast.as_ref().map_or("", |t| &t.text)), json(&self.shown_item().and_then(|i| i.err.as_ref()).map(|e| format!("{e:?}")).unwrap_or_default()), d.is_some_and(|d| d.damaged.load(Ordering::Relaxed)), self.items.len(), self.visible, self.anim_drawn, self.rough, self.gfx.size.0, self.gfx.size.1, self.tip_shown)
            }
            _ => "error unknown".into(),
        }
    }
}

fn json(s: &str) -> String { serde_json::to_string(s).unwrap_or_default() }
/// Private bytes and working set in MB.
pub fn memory() -> (usize, usize) {
    let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
    unsafe { let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut m as *mut _ as _, size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32); }
    (m.PrivateUsage >> 20, m.WorkingSetSize >> 20)
}
fn number(key: &str, name: &str) -> Option<u32> {
    use windows::Win32::System::Registry::*;
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n)) }.is_ok().then_some(v)
}
fn system_light() -> bool { number(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme") != Some(0) }
fn ed_slides(a: &Act) -> bool { matches!(a, Act::EdAngle | Act::EdSlide(_) | Act::EdTilt(_) | Act::EdStrength | Act::EdThick | Act::EdBrush | Act::CutSpeed | Act::CutVolume | Act::CutFadeIn | Act::CutFadeOut) }
fn slides(a: &Act) -> bool { ed_slides(a) || matches!(a, Act::Seek | Act::Volume | Act::SetZoom | Act::SetCache | Act::SetQuality) }
/// Did the message that is being handled come from a touchpad?
fn touchpad() -> bool {
    use windows::Win32::UI::Input::*;
    let mut s = INPUT_MESSAGE_SOURCE::default();
    unsafe { GetCurrentInputMessageSource(&mut s).is_ok() && s.deviceType == IMDT_TOUCHPAD }
}
fn all_tiles(d: &Doc, li: usize, m: &Affine, size: (u32, u32)) -> Vec<Key> {
    let (x0, y0, x1, y1) = tiles_in(d, li, visible(d, m, size));
    (y0..y1).flat_map(|y| (x0..x1).map(move |x| Key { level: li as u8, x: x as u16, y: y as u16 })).collect()
}
/// Tiles that cover `vis` plus a margin of `ring` tiles, the centre first.
fn near_first(d: &Doc, li: usize, vis: [f64; 4], ring: f64) -> Vec<Key> {
    let s = 512.0 * (1u64 << li) as f64;
    let c = ((vis[0] + vis[2]) / 2.0, (vis[1] + vis[3]) / 2.0);
    let r = [(vis[0] - ring * s).max(0.0), (vis[1] - ring * s).max(0.0), (vis[2] + ring * s).min(d.w as f64), (vis[3] + ring * s).min(d.h as f64)];
    let (x0, y0, x1, y1) = tiles_in(d, li, r);
    let mut v: Vec<(f64, Key)> = (y0..y1).flat_map(|y| (x0..x1).map(move |x| (((x as f64 + 0.5) * s - c.0).hypot((y as f64 + 0.5) * s - c.1), Key { level: li as u8, x: x as u16, y: y as u16 }))).collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v.into_iter().map(|k| k.1).collect()
}
