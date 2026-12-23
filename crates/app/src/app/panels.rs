//! Info panel, film strip, settings page, slideshow.
use super::*;
use std::collections::HashSet;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

pub const INFO_W: f32 = 300.0;
pub const STRIP_H: f32 = 76.0;

#[derive(Default)]
pub struct Panels {
    pub info: bool,
    info_scroll: f32,
    info_room: f32,
    pub strip: bool,
    strip_x: f32,
    thumbs: HashMap<PathBuf, (Vec<u8>, usize, usize)>,
    bmps: HashMap<PathBuf, ID2D1Bitmap1>,
    asked: HashSet<PathBuf>,
    pub settings: bool,
    scroll: f32,
    room: f32,
    /// what the overview cache uses now, and how much room the drive has
    cache: Option<(u64, u64)>,
    is_default: bool,
    /// Next picture at this time.
    pub show_at: Option<f64>,
    /// what a mixed slideshow has not shown yet
    show_left: Vec<PathBuf>,
    /// what the search for a newer version said, and the version
    pub update: Option<(String, Option<String>)>,
    /// height of the settings as drawn last time
    tall: f32,
}
impl Panels {
    pub fn reset(&mut self) { *self = Panels { info: self.info, strip: self.strip, ..Default::default() }; }
    pub fn forget_bitmaps(&mut self) { self.bmps.clear(); }
    pub fn renamed(&mut self, m: &HashMap<&PathBuf, &PathBuf>) { for (a, b) in m { if let Some(t) = self.thumbs.remove(*a) { self.thumbs.insert((*b).clone(), t); self.asked.insert((*b).clone()); } if let Some(t) = self.bmps.remove(*a) { self.bmps.insert((*b).clone(), t); } } }
}

pub fn bytes(n: u64) -> String { match n { n if n >= 10 << 30 => format!("{:.0} GB", n as f64 / (1u64 << 30) as f64), n if n >= 1 << 30 => format!("{:.1} GB", n as f64 / (1u64 << 30) as f64), n if n >= 10 << 20 => format!("{:.0} MB", n as f64 / (1u64 << 20) as f64), n if n >= 1 << 20 => format!("{:.1} MB", n as f64 / (1u64 << 20) as f64), n => format!("{} KB", n.div_ceil(1024)) } }
/// How much data a second of film or sound takes.
fn rate(size: u64, dur: f64) -> Option<String> { if dur < 0.1 || size == 0 { return None; } let b = size as f64 * 8.0 / dur / 1000.0; Some(if b < 1000.0 { format!("{b:.0} kbit/s") } else { format!("{:.1} Mbit/s", b / 1000.0) }) }
/// Date and time the way this PC writes them.
fn when(t: std::time::SystemTime) -> String {
    use windows::Win32::Globalization::*;
    use windows::Win32::System::Time::*;
    let n = t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64 / 100) + 116_444_736_000_000_000;
    unsafe {
        let (mut u, mut l) = (SYSTEMTIME::default(), SYSTEMTIME::default());
        if FileTimeToSystemTime(&FILETIME { dwLowDateTime: n as u32, dwHighDateTime: (n >> 32) as u32 }, &mut u).is_err() || SystemTimeToTzSpecificLocalTime(None, &u, &mut l).is_err() { return String::new(); }
        let (mut d, mut h) = ([0u16; 80], [0u16; 80]);
        let place = crate::lang::dates();
        let place = place.as_ref().map_or(windows::core::PCWSTR::null(), |p| windows::core::PCWSTR(p.as_ptr()));
        let a = GetDateFormatEx(place, DATE_LONGDATE, Some(&l), None, Some(&mut d), None).max(1) as usize - 1;
        let b = GetTimeFormatEx(place, TIME_NOSECONDS, Some(&l), None, Some(&mut h)).max(1) as usize - 1;
        format!("{}, {}", String::from_utf16_lossy(&d[..a]), String::from_utf16_lossy(&h[..b]))
    }
}

impl App {
    pub(super) fn info_on(&self) -> bool { self.panels.info && !self.sky.open && !self.editing() && self.cur.is_some() && self.panels.show_at.is_none() }
    pub(super) fn strip_on(&self) -> bool { self.panels.strip && !self.editing() && self.list.len() > 1 && self.panels.show_at.is_none() && self.gfx.size.1 as f32 > self.px(320.0) }
    /// The room that panels take from the picture.
    pub(super) fn set_room(&mut self) {
        let i = if self.editing() { self.editor_room() } else { [0.0, 0.0, (self.gfx.size.0 as f32 - self.free_w()) as f64, (self.gfx.size.1 as f32 - self.free_h()) as f64] };
        if self.view.inset != i { self.view.set_inset(i); }
    }
    /// In a narrow window the panel lies over the picture instead of beside it.
    pub(super) fn free_w(&self) -> f32 { let w = self.gfx.size.0 as f32; if (self.info_on() || self.sky_on()) && w >= self.px(INFO_W + 440.0) { w - self.px(INFO_W) } else { w } }
    pub(super) fn free_h(&self) -> f32 { self.gfx.size.1 as f32 - if self.strip_on() { self.px(STRIP_H) } else { 0.0 } }

    // ---------------------------------------------------------------- info

    fn facts(&self) -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = vec![];
        let mut add = |a: &str, b: String| if !b.trim().is_empty() { v.push((a.into(), b)); };
        let Some(it) = self.shown_item() else { return v };
        if let Some(o) = &it.opened {
            let (w, h) = it.size().unwrap_or((0.0, 0.0));
            let k = if o.doc.w == o.shown_size.0 { 1.0 } else { o.shown_size.0 as f64 / o.doc.w as f64 };
            let mp = w * h / 1e6;
            add("Size", format!("{} x {} px{}", spot::num((w * k).round() as usize), spot::num((h * k).round() as usize), if mp >= 1000.0 { format!(", {:.1} gigapixels", mp / 1000.0) } else if mp >= 1.0 && k == 1.0 { format!(", {mp:.1} megapixels") } else { String::new() }));
            add("File", format!("{}, {}{}", bytes(it.stamp.map_or(o.file_len, |s| s.0)), o.kind_name(), if o.bits > 8 { format!(", {} bit", o.bits) } else { String::new() }));
            add("Colours", o.icc.as_ref().and_then(|i| cp_core::color::name(i)).unwrap_or_default());
            if self.has_sky() { add("Sky", "Has sky coordinates (AVM). Right click a spot and choose What is this?".into()); }
            for (n, t) in &o.fields { add(n, t.clone()); }
        } else if let Some(m) = self.playing() {
            for (a, b) in m.facts() { add(&a, b); }
            add("Bit rate", it.stamp.and_then(|s| rate(s.0, m.dur)).unwrap_or_default());
            add("File", it.stamp.map(|s| format!("{}, {}", bytes(s.0), cp_core::decode::ext_of(m.file.as_ref().unwrap()).to_uppercase())).unwrap_or_default());
        }
        if let Some(s) = it.stamp { add("Changed", when(s.1)); }
        v
    }
    /// The same in a few words, for the line at the top. Most important first.
    pub(super) fn brief(&self) -> Vec<String> {
        let Some(it) = self.shown_item() else { return vec![] };
        let size = it.stamp.map(|s| s.0).or(it.opened.as_ref().map(|o| o.file_len)).unwrap_or(0);
        let mut v = vec![];
        if let Some(o) = &it.opened {
            let (w, h) = it.size().unwrap_or((0.0, 0.0));
            let k = o.shown_size.0 as f64 / o.doc.w.max(1) as f64;
            v.push(format!("{} x {} px", (w * k).round(), (h * k).round()));
            v.push(bytes(size));
            v.push(o.kind_name().into());
            if o.bits > 8 { v.push(format!("{} bit", o.bits)); }
            if self.has_sky() { v.push("Sky coordinates".into()); }
        } else if let Some(m) = self.playing() {
            if !m.audio && m.size.0 > 0.0 { v.push(format!("{} x {} px", m.size.0, m.size.1)); if m.kind.fps > 0.0 { v.push(format!("{} fps", (m.kind.fps * 100.0).round() / 100.0)); } }
            v.push(bytes(size));
            let name = if m.audio { "Sound" } else { "Video" };
            if let Some((_, t)) = m.info.iter().find(|x| x.0 == name) { v.extend(t.split(", ").filter(|t| !t.ends_with(" fps")).map(|t| t.to_string())); }
            if let Some(b) = rate(size, m.dur) { v.push(b); }
        }
        v
    }
    pub(super) fn paint_info(&mut self, p: &mut Painter, w: f32, h: f32) {
        let iw = p.px(INFO_W);
        let r = Rect::new(w - iw, 0.0, iw, h);
        let keep = std::mem::replace(&mut p.alpha, 1.0);
        p.fill(r, 0.0, p.t.panel);
        p.line_v(r.x, 0.0, h);
        p.label(Rect::new(r.x, p.px(44.0), r.w, h), "Info");
        let pad = p.px(20.0);
        let (x, tw) = (r.x + pad, iw - 2.0 * pad);
        let (t, q) = (p.t.text, p.t.quiet);
        let top = p.px(44.0);
        p.clip(Rect::new(r.x, top, r.w, h - top));
        let mut y = top + p.px(12.0) - self.panels.info_scroll;
        let y0 = y;
        let name = self.name();
        let b = p.px(32.0);
        let nh = p.measure_in(&name, Font::Head, tw - b).1;
        p.plain(Rect::new(x, y, tw - b, nh), &name, Font::Head, t, Align::Left, true);
        p.icon_button(Rect::new(x + tw - b + p.px(10.0), y - p.px(6.0), b, b), icon::CLOSE, Act::Info, "Close", "I", false, true);
        y += nh.max(p.px(20.0)) + p.px(16.0);
        let lw = p.px(84.0);
        for (a, b) in self.facts() {
            let bh = p.measure_in(&b, Font::Text, tw - lw).1.max(p.px(20.0));
            p.text(Rect::new(x, y, lw - p.px(8.0), p.px(20.0)), &a, Font::Text, q, Align::Left);
            if ["Size", "Sky"].contains(&a.as_str()) { p.wrapped(Rect::new(x + lw, y, tw - lw, bh), &b, Font::Text, t, Align::Left); } else { p.plain(Rect::new(x + lw, y, tw - lw, bh), &b, Font::Text, t, Align::Left, true); }
            p.label(Rect::new(x, y, tw, bh), &format!("{a}: {b}"));
            y += bh + p.px(8.0);
        }
        if let Some(d) = self.cur.as_ref().and_then(|c| c.parent()).map(|d| d.display().to_string()) {
            let bh = p.measure_in(&d, Font::Text, tw - lw).1;
            p.text(Rect::new(x, y, lw, p.px(20.0)), "Folder", Font::Text, q, Align::Left);
            p.plain(Rect::new(x + lw, y, tw - lw, bh), &d, Font::Text, t, Align::Left, true);
            y += bh + p.px(16.0);
            p.button(Rect::new(x, y, tw, p.px(36.0)), "Show in folder", Act::ShowInFolder, "", false, true);
            y += p.px(36.0 + 8.0);
            if self.place().is_some() { p.button(Rect::new(x, y, tw, p.px(36.0)), "Show the place on a map", Act::Map, "", false, true); y += p.px(36.0 + 8.0); }
            y += p.px(12.0);
        }
        p.unclip();
        self.panels.info_room = (y - y0 - (h - top - p.px(12.0))).max(0.0);
        self.panels.info_scroll = self.panels.info_scroll.clamp(0.0, self.panels.info_room);
        p.alpha = keep;
    }

    // ---------------------------------------------------------------- film strip

    pub(super) fn paint_strip(&mut self, p: &mut Painter, w: f32, h: f32) {
        let (sh, gap) = (p.px(STRIP_H), p.px(4.0));
        let side = sh - p.px(16.0);
        let r = Rect::new(0.0, h - sh, w, sh);
        let keep = std::mem::replace(&mut p.alpha, 1.0);
        p.fill(r, 0.0, p.t.panel);
        p.line_h(0.0, r.y, w);
        p.label(r, "Film strip");
        let step = side + gap;
        // The open file stands in the middle, except near the ends: no empty room beside the first and last.
        let (w, n) = (self.free_w(), self.list.len() as f32);
        let (edge, all) = (p.px(8.0), n * step - gap);
        let want = if all + 2.0 * edge <= w { all / 2.0 } else { (self.idx as f32 * step + side / 2.0).clamp(w / 2.0 - edge, all - w / 2.0 + edge) };
        // Glides to the open file. A long jump does not travel through a thousand pictures.
        let d = want - self.panels.strip_x;
        if !p.animate || d.abs() > w * 2.0 || d.abs() < 0.5 { self.panels.strip_x = want; } else { self.panels.strip_x += d * 0.28; p.again = true; }
        let x0 = (w / 2.0 - self.panels.strip_x).round();
        let a = ((-x0 / step).floor().max(0.0) as usize).min(self.list.len());
        let b = (((w - x0) / step).ceil().max(0.0) as usize).min(self.list.len());
        let mut want = vec![];
        for i in a..b {
            let f = &self.list[i];
            let c = Rect::new(x0 + i as f32 * step, r.y + p.px(8.0), side, side);
            let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let s = p.add(Widget { r: c, act: Act::Go(i), role: Role::Tab, name: name.clone(), key: "", enabled: true, tip: true, on: i == self.idx, value: 0.0 });
            p.fill(c, p.px(3.0), p.t.hover);
            if !self.panels.bmps.contains_key(f) { if let Some(t) = self.panels.thumbs.get(f) { if t.1 > 0 { if let Ok(b) = p.bitmap(&t.0, t.1, t.2) { if self.panels.bmps.len() > 300 { self.panels.bmps.clear(); } self.panels.bmps.insert(f.clone(), b); } } } else { want.push((i.abs_diff(self.idx), f.clone())); } }
            if let Some(b) = self.panels.bmps.get(f) {
                let z = unsafe { b.GetSize() };
                let k = (side / z.width).max(side / z.height);
                p.clip(c);
                p.photo(Rect::new(c.x + (side - z.width * k) / 2.0, c.y + (side - z.height * k) / 2.0, z.width * k, z.height * k), b);
                p.unclip();
            } else { p.text(c, &cp_core::decode::ext_of(f).to_uppercase(), Font::Small, p.t.quiet, Align::Center); }
            if i == self.idx { p.stroke(c.inset(-p.px(2.0)), p.px(3.0), p.px(2.0), p.t.accent); } else if s.hot { p.stroke(c, 0.0, p.px(1.0).max(1.0), p.t.text); }
            p.focus_ring(c, 3.0, s);
        }
        want.sort();
        if self.panels.thumbs.len() > 1500 { self.panels.thumbs.clear(); self.panels.asked.clear(); }
        for (_, f) in want { if self.panels.asked.len() < 4000 && self.panels.asked.insert(f.clone()) { self.ask_thumb(f, side as i32); } }
        p.alpha = keep;
    }
    /// Windows already has small pictures of nearly everything. On slow drives only those.
    fn ask_thumb(&mut self, f: PathBuf, side: i32) {
        let (i, w, slow) = (self.inbox.clone(), self.wake, self.slow);
        let q = self.thumb_queue.get_or_insert_with(|| {
            let (tx, rx) = std::sync::mpsc::channel::<(PathBuf, i32, bool)>();
            let rx = Arc::new(Mutex::new(rx));
            for _ in 0..3 { let (rx, i) = (rx.clone(), i.clone()); shellops::on_shell_thread(move || loop { let n = rx.lock().unwrap().recv(); let Ok((f, s, slow)) = n else { return }; let t = shellops::thumbnail(&f, s, slow).unwrap_or_default(); App::send(&i, w, Msg::Thumb(f, t)); }); }
            tx
        });
        let _ = q.send((f, side, slow));
    }
    /// Space and place of a control that is dragged, for the sliders of the settings.
    pub(super) fn slider_by(&mut self, a: &Act, by: f64) {
        let Some(v) = self.ui.find(a).map(|w| w.value as f64) else { return };
        // Whole steps, so that the arrow keys never get stuck on rounding.
        let d = match a { Act::SetCache => 1.0 / 20.0, Act::SetQuality => 1.0 / 40.0, _ => 0.05 };
        self.set_slide(a, (v + d * by).clamp(0.0, 1.0));
    }
    pub(super) fn got_thumb(&mut self, f: PathBuf, t: (Vec<u8>, usize, usize)) { if self.panels.strip { self.panels.thumbs.insert(f, t); self.dirty = true; } }

    // ---------------------------------------------------------------- settings

    pub(super) fn open_settings(&mut self) {
        self.panels.settings = true;
        self.panels.scroll = 0.0;
        self.panels.is_default = crate::install::is_default();
        self.ui.focus = None;
        self.measure_cache();
        self.dirty = true;
    }
    fn measure_cache(&mut self) {
        let (i, w, d) = (self.inbox.clone(), self.wake, self.set.overviews());
        std::thread::spawn(move || { let _ = std::fs::create_dir_all(&d); App::send(&i, w, Msg::Cache(cp_core::cache::used(&d), cp_core::cache::free_space(&d))); });
    }
    pub(super) fn got_cache(&mut self, used: u64, free: u64) { self.panels.cache = Some((used, free)); self.dirty = true; }
    pub(super) fn set_act(&mut self, a: Act) {
        match a {
            Act::SetTheme(i) => { self.set.theme = ["dark", "light", "system"][i as usize % 3].into(); self.theme_changed(); }
            Act::SetLang(i) => { self.set.language = if i == 0 { String::new() } else { crate::lang::LANGS[(i as usize - 1) % 9].0.into() }; self.theme_changed(); }
            Act::SetWheel(n) => self.set.wheel_next = n,
            Act::SetPlayer(n) => self.set.one_player = n,
            Act::SetOne(n) => { self.set.one_window = n; self.spare_at = self.now() + 1.0; }
            Act::SetSave(i) => self.set.save_as = ["same", "jpg", "png"][i as usize % 3].into(),
            Act::Flip(i) => match i {
                0 => self.set.autoplay ^= true, 1 => self.set.resume ^= true, 2 => { self.set.loop_short ^= true; self.loop_again(); }
                _ => { self.set.stay_ready ^= true; if crate::install::installed() { crate::install::start_with_windows(self.set.stay_ready); } }
            },
            Act::ClearCache => { let (i, w, d) = (self.inbox.clone(), self.wake, self.set.overviews()); std::thread::spawn(move || { cp_core::cache::clear(&d); App::send(&i, w, Msg::Cache(cp_core::cache::used(&d), cp_core::cache::free_space(&d))); }); }
            Act::CachePlace => { let (i, w, h) = (self.inbox.clone(), self.wake, self.hwnd.0 as usize); shellops::on_shell_thread(move || { if let Some(d) = shellops::pick_folder(HWND(h as _), "Keep overviews in") { App::send(&i, w, Msg::CacheDir(d)); } }); }
            Act::MakeDefault => crate::install::choose_defaults(),
            Act::Licences => if let Some(p) = std::env::current_exe().ok().map(|e| e.with_file_name("licences.txt")) { shellops::open_text(&p); },
            Act::CloseSettings => self.panels.settings = false,
            Act::SlideSecs(i) => self.set.show_secs = [3.0, 5.0, 10.0, 30.0][i as usize % 4],
            Act::SlideMixed => self.set.show_mixed ^= true,
            _ => {}
        }
        self.apply_settings();
        self.save_settings_at = self.now() + 0.3;
        self.dirty = true;
    }
    pub(super) fn cache_dir(&mut self, d: PathBuf) { self.set.cache_dir = Some(d.join("Clearpane overviews")); self.apply_settings(); self.save_settings_at = self.now(); self.measure_cache(); }
    /// Sliders of the settings page, 0 to 1.
    pub(super) fn set_slide(&mut self, a: &Act, k: f64) {
        match a {
            // The middle is normal, the ends are half and double.
            Act::SetZoom => { let k = if (k - 0.5).abs() < 0.03 { 0.5 } else { k }; self.set.zoom_speed = 2f64.powf(k * 2.0 - 1.0); }
            Act::SetCache => self.set.cache_gb = (k * 20.0).round(),
            Act::SetQuality => self.set.save_quality = (60.0 + k * 40.0).round(),
            _ => return,
        }
        self.apply_settings();
        self.save_settings_at = self.now() + 0.5;
        self.dirty = true;
    }
    pub(super) fn panel_wheel(&mut self, d: f64, p: (f64, f64)) -> bool {
        let by = (-d / 120.0) as f32 * self.px(60.0);
        if self.panels.settings { self.panels.scroll = (self.panels.scroll + by).clamp(0.0, self.panels.room); return true; }
        if self.info_on() && p.0 as f32 > self.gfx.size.0 as f32 - self.px(INFO_W) { self.panels.info_scroll = (self.panels.info_scroll + by).clamp(0.0, self.panels.info_room); return true; }
        if self.sky_on() && p.0 as f32 > self.gfx.size.0 as f32 - self.px(INFO_W) { self.sky_scroll(by); return true; }
        if self.strip_on() && p.1 as f32 > self.free_h() { self.go(if d < 0.0 { 1 } else { -1 }); return true; }
        false
    }
    pub(super) fn paint_settings(&mut self, p: &mut Painter, w: f32, h: f32) {
        p.alpha = 1.0;
        p.fill(Rect::new(0.0, 0.0, w, h), 0.0, [0.0, 0.0, 0.0, 0.4]);
        p.ui.floor = p.ui.list.len();
        let pw = p.px(560.0).min(w - p.px(32.0));
        // The first time the height is a guess, and is right one frame later.
        let full = p.px(68.0) + if self.panels.tall > 0.0 { self.panels.tall } else { p.again = true; p.px(720.0) };
        let ph = full.min(h - p.px(32.0));
        let r = Rect::new(((w - pw) / 2.0).round(), ((h - ph) / 2.0).round(), pw, ph);
        p.panel(r, 8.0);
        p.label(r, "Settings");
        let pad = p.px(24.0);
        let (t, q) = (p.t.text, p.t.quiet);
        p.text(Rect::new(r.x + pad, r.y + p.px(16.0), pw - 2.0 * pad, p.px(32.0)), "Settings", Font::Title, t, Align::Left);
        let b = p.px(32.0);
        p.icon_button(Rect::new(r.right() - b - p.px(12.0), r.y + p.px(16.0), b, b), icon::CLOSE, Act::CloseSettings, "Close", "Esc", false, true);
        let body = Rect::new(r.x, r.y + p.px(60.0), pw, ph - p.px(68.0));
        p.clip(body);
        let first = p.ui.list.len();
        let (x, iw) = (r.x + pad, pw - 2.0 * pad);
        let mut y = body.y - self.panels.scroll;
        let y0 = y;
        let row = p.px(44.0);
        let cw = p.px(248.0).min(iw * 0.55);
        let head = |p: &mut Painter, y: &mut f32, s: &str| { *y += p.px(8.0); p.text(Rect::new(x, *y, iw, p.px(32.0)), s, Font::Strong, p.t.quiet, Align::Left); *y += p.px(32.0); };
        macro_rules! line { ($name:expr, $draw:expr) => { line!(false, $name, $draw) }; ($wide:expr, $name:expr, $draw:expr) => {{ p.text(Rect::new(x, y, iw - p.px(8.0) - if $wide { p.px(48.0) } else { cw }, row), $name, Font::Text, t, Align::Left); let cw = if $wide { iw } else { cw }; let c = Rect::new(x + iw - cw, y + p.px(6.0), cw, p.px(32.0)); $draw(p, c); y += row; }}; }
        let s = self.set.clone();
        line!("Look", |p: &mut Painter, c| p.segments(c, &[("Dark", Act::SetTheme(0), s.theme == "dark"), ("Light", Act::SetTheme(1), s.theme == "light"), ("System", Act::SetTheme(2), s.theme == "system")], "Look"));
        // Each language calls itself by its own name, so everybody finds theirs.
        p.text(Rect::new(x, y, iw, row), "Language", Font::Text, t, Align::Left);
        y += p.px(40.0);
        let (gap, cols) = (p.px(6.0), 5);
        let bw = ((iw - gap * (cols - 1) as f32) / cols as f32).floor();
        for (i, (code, name)) in std::iter::once(&("", "Like Windows")).chain(&crate::lang::LANGS).enumerate() {
            let c = Rect::new(x + (i % cols) as f32 * (bw + gap), y + (i / cols) as f32 * p.px(38.0), bw, p.px(32.0));
            p.choice(c, name, Act::SetLang(i as u8), &format!("Language: {name}"), s.language == *code);
        }
        y += p.px(80.0);
        line!("Mouse wheel on photos", |p: &mut Painter, c| p.segments(c, &[("Zooms", Act::SetWheel(false), !s.wheel_next), ("Next photo", Act::SetWheel(true), s.wheel_next)], "Mouse wheel on photos"));
        line!("Zoom speed", |p: &mut Painter, c: Rect| { p.slider(c, Act::SetZoom, "Zoom speed", ((s.zoom_speed.log2() + 1.0) / 2.0) as f32); });
        head(p, &mut y, "Videos and sound");
        line!(true, "Play as soon as they open", |p: &mut Painter, c| p.toggle(c, Act::Flip(0), "Play as soon as they open", s.autoplay));
        line!(true, "Continue long ones where I stopped", |p: &mut Painter, c| p.toggle(c, Act::Flip(1), "Continue long ones where I stopped", s.resume));
        line!(true, "Repeat videos under 30 seconds", |p: &mut Painter, c| p.toggle(c, Act::Flip(2), "Repeat videos under 30 seconds", s.loop_short));
        head(p, &mut y, "Slideshow");
        line!("Seconds for each photo", |p: &mut Painter, c| p.segments(c, &[3.0, 5.0, 10.0, 30.0].iter().enumerate().map(|(i, v)| (["3", "5", "10", "30"][i], Act::SlideSecs(i as u8), s.show_secs == *v)).collect::<Vec<_>>(), "Seconds for each photo"));
        line!(true, "Mixed order", |p: &mut Painter, c| p.toggle(c, Act::SlideMixed, "Mixed order", s.show_mixed));
        head(p, &mut y, "Saving a copy");
        line!("Kind of file", |p: &mut Painter, c| p.segments(c, &[("Original", Act::SetSave(0), s.save_as == "same"), ("JPG", Act::SetSave(1), s.save_as == "jpg"), ("PNG", Act::SetSave(2), s.save_as == "png")], "Kind of file"));
        line!(&format!("JPG quality {:.0}", s.save_quality), |p: &mut Painter, c: Rect| { p.slider(c, Act::SetQuality, "JPG quality", ((s.save_quality - 60.0) / 40.0) as f32); });
        head(p, &mut y, "Opening files");
        line!("Another photo opens", |p: &mut Painter, c| p.segments(c, &[("In a new window", Act::SetOne(false), !s.one_window), ("Here", Act::SetOne(true), s.one_window)], "Another photo opens"));
        line!("Another video or song opens", |p: &mut Painter, c| p.segments(c, &[("In a new window", Act::SetPlayer(false), !s.one_player), ("Here", Act::SetPlayer(true), s.one_player)], "Another video or song opens"));
        line!(true, "Stay ready in the background", |p: &mut Painter, c| p.toggle(c, Act::Flip(3), "Stay ready in the background", s.stay_ready));
        let def = self.panels.is_default;
        line!(if def { "Clearpane opens your photos" } else { "Default app for photos, videos and sound" }, |p: &mut Painter, c: Rect| { let bw = p.px(160.0).min(c.w); p.button(Rect::new(c.right() - bw, c.y, bw, c.h), "Choose in Windows", Act::MakeDefault, "", false, true) });
        head(p, &mut y, "Overviews of huge images");
        line!(&if s.cache_gb > 0.0 { format!("Use up to {:.0} GB", s.cache_gb) } else { "Do not keep them".to_string() }, |p: &mut Painter, c: Rect| { p.slider(c, Act::SetCache, "Room for overviews", (s.cache_gb / 20.0) as f32); });
        let (used, free) = self.panels.cache.unwrap_or((0, u64::MAX));
        line!(&format!("{} used", bytes(used)), |p: &mut Painter, c: Rect| { let g = p.px(8.0); let bw = ((c.w - g) / 2.0).floor(); p.button(Rect::new(c.x, c.y, bw, c.h), "Other folder", Act::CachePlace, "", false, true); p.button(Rect::new(c.x + bw + g, c.y, c.w - bw - g, c.h), "Clear", Act::ClearCache, "", false, used > 0); });
        // One line here, never a popup.
        let note = if s.cache_gb > 0.0 && free < 10 << 30 { format!("The drive has only {} free, so no new ones are kept. Huge images still open, the overview is just made again each time.", bytes(free)) } else { format!("In {}", s.overviews().display()) };
        let nh = p.measure_in(&note, Font::Small, iw).1;
        p.wrapped(Rect::new(x, y, iw, nh), &note, Font::Small, q, Align::Left);
        y += nh + p.px(16.0);
        p.line_h(x, y, iw);
        y += p.px(8.0);
        p.text(Rect::new(x, y, iw, p.px(32.0)), &format!("Clearpane Redshift {}", env!("CARGO_PKG_VERSION")), Font::Small, q, Align::Left);
        let lw = p.px(96.0);
        p.button(Rect::new(x + iw - lw, y, lw, p.px(32.0)), "Licences", Act::Licences, "", false, true);
        // Only when somebody asks. This program never goes to the internet on its own.
        let (say, get) = match &self.panels.update { None => (String::new(), false), Some((t, v)) => (t.clone(), v.is_some()) };
        let label = if get { "Get it" } else { "Look for updates" };
        let uw = p.measure(label, Font::Strong) + p.px(28.0);
        p.button(Rect::new(x + iw - lw - uw - p.px(8.0), y, uw, p.px(32.0)), label, if get { Act::GetUpdate } else { Act::CheckUpdate }, "", get, true);
        y += p.px(40.0);
        if !say.is_empty() { let nh = p.measure_in(&say, Font::Small, iw).1; p.wrapped(Rect::new(x, y, iw, nh), &say, Font::Small, t, Align::Left); p.label(Rect::new(x, y, iw, nh), &say); y += nh; }
        y += p.px(8.0);
        p.unclip();
        if self.panels.tall != y - y0 { self.panels.tall = y - y0; p.again = true; }
        self.panels.room = (y - y0 - body.h).max(0.0);
        self.panels.scroll = self.panels.scroll.clamp(0.0, self.panels.room);
        if self.panels.room > 1.0 { let k = body.h / (body.h + self.panels.room); let mut c = q; c[3] = 0.5; p.fill(Rect::new(r.right() - p.px(8.0), body.y + (body.h - body.h * k) * self.panels.scroll / self.panels.room, p.px(3.0), body.h * k), p.px(1.5), c); }
        // What is scrolled away cannot be clicked, but the keyboard brings it back.
        let focus = p.ui.focus.clone().filter(|_| p.ui.ring);
        for i in first..p.ui.list.len() {
            let g = p.ui.list[i].r;
            if focus.as_ref() == Some(&p.ui.list[i].act) { let m = p.px(8.0); let d = if g.y - m < body.y { g.y - m - body.y } else if g.bottom() + m > body.bottom() { g.bottom() + m - body.bottom() } else { 0.0 }; if d.abs() > 1.0 { self.panels.scroll = (self.panels.scroll + d).clamp(0.0, self.panels.room); p.again = true; } }
            let (a, b) = (g.y.max(body.y), g.bottom().min(body.bottom()));
            p.ui.list[i].r = Rect::new(g.x, a, g.w, (b - a).max(0.0));
        }
    }

    // ---------------------------------------------------------------- slideshow

    pub(super) fn slideshow(&mut self) {
        if self.panels.show_at.take().is_some() { self.loop_again(); self.say("Slideshow stopped", None, 2.0); return; }
        if self.list.len() < 2 { self.say("There is only one file in this folder", None, 3.0); return; }
        if self.grid_on() { let i = self.grid.as_ref().map(|g| g.at); self.close_grid(i); }
        if self.full.is_none() { self.fullscreen(); }
        self.panels.show_left.clear();
        self.panels.show_at = Some(self.now() + self.show_secs());
        self.last_move = 0.0;
        self.loop_again();
        self.dirty = true;
    }
    pub(super) fn slideshow_tick(&mut self) {
        let Some(t) = self.panels.show_at else { return };
        let now = self.now();
        // Wait for pictures that are still loading and for films until they are over.
        if now < t || self.cur != self.shown { return; }
        if self.playing().is_some_and(|m| !m.over()) { self.panels.show_at = Some(now + 0.5); return; }
        if self.set.show_mixed {
            // Every file once before one comes again.
            while let Some(p) = self.panels.show_left.pop() { if let Some(i) = self.list.iter().position(|x| *x == p) { if i != self.idx { let d = i as isize - self.idx as isize; self.go(d); break; } } }
            if self.panels.show_left.is_empty() { self.panels.show_left = self.list.clone(); let mut s = qpc() as u64 | 1; for i in (1..self.panels.show_left.len()).rev() { s ^= s << 13; s ^= s >> 7; s ^= s << 17; self.panels.show_left.swap(i, (s % (i as u64 + 1)) as usize); } }
        } else if self.idx + 1 < self.list.len() { self.go(1); } else { let n = self.idx as isize; self.go(-n); }
        self.panels.show_at = Some(now + self.show_secs());
    }
    fn show_secs(&self) -> f64 { self.set.show_secs.clamp(1.0, 600.0) }
}
