//! The overview: every file of the list as a small picture. Click opens, the round mark chooses, and what is chosen can be moved, copied, renamed, converted or deleted together.
use super::*;
use cp_core::resize::{self, Filter};
use std::collections::HashSet;
use std::sync::Condvar;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

/// Room above the pictures, between them, and for the name below each.
const TOP: f32 = 48.0;
const GAP: f32 = 10.0;
const NAME: f32 = 26.0;
/// How much the small pictures may take on the graphics card.
const ROOM: usize = 160 << 20;

type Pixels = (Vec<u8>, usize, usize);
/// Small pictures wanted now, the most urgent last. Replaced with every frame, so nobody waits for what was scrolled past.
#[derive(Default)]
struct Queue { want: Mutex<(Vec<PathBuf>, HashSet<PathBuf>, bool)>, cv: Condvar, size: std::sync::atomic::AtomicU32 }
struct Small { px: Option<Pixels>, bmp: Option<ID2D1Bitmap1>, /// longest side it was made for
    side: u32, seen: u64, bytes: usize }

pub struct Grid {
    /// where the keyboard is, and where a range began
    pub at: usize,
    from: usize,
    pub picked: HashSet<PathBuf>,
    scroll: f32,
    goal: f32,
    room: f32,
    cols: usize,
    /// height of one row as drawn last
    row: f32,
    /// The keyboard was used last, so its place is shown.
    keys: bool,
    /// Bring the place of the keyboard into sight.
    show: bool,
    small: HashMap<PathBuf, Small>,
    q: Arc<Queue>,
    frame: u64,
}
impl Drop for Grid { fn drop(&mut self) { self.q.want.lock().unwrap().2 = true; self.q.cv.notify_all(); } }
impl Grid {
    pub(super) fn renamed(&mut self, m: &HashMap<&PathBuf, &PathBuf>) { for (a, b) in m { if let Some(s) = self.small.remove(*a) { self.small.insert((*b).clone(), s); } if self.picked.remove(*a) { self.picked.insert((*b).clone()); } } }
    pub(super) fn forget(&mut self, p: &Path) { self.small.remove(p); }
    pub(super) fn forget_bitmaps(&mut self) { self.small.clear(); }
}

/// A small picture of any file: from Windows, which has most of them already, otherwise made here.
fn small(p: &Path, side: u32, slow: bool) -> Option<Pixels> {
    let max = side as usize;
    let fit = |(px, w, h): Pixels| -> Pixels {
        let turned = files::remembered(p, store::stamp(p)).map(|k| (0..k).fold(1, |o, _| store::turn_right(o)));
        let (px, w, h) = match turned { Some(o) => cp_core::orient::apply(&px, w, h, o), None => (px, w, h) };
        if w.max(h) <= max { return (px, w, h); }
        let (a, b) = resize::fit(w, h, max);
        (resize::resize(&px, w, h, a, b, Filter::Lanczos), a, b)
    };
    if let Some(t) = shellops::thumbnail(p, side.div_ceil(2) as i32, slow) { return Some(fit(t)); }
    // Kinds Windows does not know, as long as that is quick.
    if slow || std::fs::metadata(p).ok()?.len() > 80 << 20 { return None; }
    let o = std::panic::catch_unwind(|| cp_core::decode::open(p)).ok()?.ok()?;
    if o.doc.w * o.doc.h > 60_000_000 { return None; }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| o.prepare(4, &|| {}))).ok()?.ok()?;
    let ori = o.orientation;
    let (w, h) = cp_core::crop::size(&o, ori);
    let mut px = cp_core::crop::read(&o, ori, [0, 0, w, h]).ok()?;
    for p in px.chunks_exact_mut(4) { let a = p[3] as u32; for c in &mut p[..3] { *c = ((*c as u32 * a + 0x80 * (255 - a)) / 255) as u8; } p[3] = 255; }
    Some(fit((px, w, h)))
}

impl App {
    pub(super) fn grid_on(&self) -> bool { self.grid.is_some() }
    /// The files that a move, a copy, a name or a deletion is about.
    pub(super) fn targets(&self) -> Vec<PathBuf> {
        match &self.grid {
            Some(g) if !g.picked.is_empty() => self.list.iter().filter(|p| g.picked.contains(*p)).cloned().collect(),
            Some(g) => self.list.get(g.at).cloned().into_iter().collect(),
            None => self.cur.clone().into_iter().collect(),
        }
    }
    pub(super) fn open_grid(&mut self) {
        if self.cur.is_none() || self.editing() { return; }
        if self.panels.show_at.take().is_some() { self.loop_again(); }
        if self.playing().is_some_and(|m| !m.paused) { self.toggle_play(); }
        let mut g = self.grid_back.take().unwrap_or_else(|| {
            let q = Arc::new(Queue::default());
            for _ in 0..6 {
                let (q, i, w) = (q.clone(), self.inbox.clone(), self.wake);
                shellops::on_shell_thread(move || loop {
                    let p = { let mut l = q.want.lock().unwrap(); loop { if l.2 { return; } if let Some(p) = l.0.pop() { l.1.insert(p.clone()); break p; } l = q.cv.wait(l).unwrap(); } };
                    let side = q.size.load(Ordering::Relaxed);
                    let slow = folder::slow_drive(&p);
                    let r = std::panic::catch_unwind(|| small(&p, side, slow)).unwrap_or(None);
                    App::send(&i, w, Msg::Cell(p.clone(), side, r));
                    q.want.lock().unwrap().1.remove(&p);
                });
            }
            Grid { at: 0, from: 0, picked: HashSet::new(), scroll: -1.0, goal: 0.0, room: 0.0, cols: 1, row: 1.0, keys: false, show: true, small: HashMap::new(), q, frame: 0 }
        });
        (g.at, g.from, g.show) = (self.idx, self.idx, true);
        self.grid = Some(g);
        self.alpha = 1.0;
        (self.ui.ring, self.ui.focus) = (false, None);
        self.sky.open = false;
        self.dirty = true;
    }
    /// Back to the one photo. The overview waits, so that Esc brings it back the way it was.
    pub(super) fn close_grid(&mut self, i: Option<usize>) {
        let Some(mut g) = self.grid.take() else { return };
        g.q.want.lock().unwrap().0.clear();
        g.picked.clear();
        self.grid_back = Some(g);
        if let Some(i) = i.filter(|i| *i < self.list.len() && *i != self.idx) { let d = i as isize - self.idx as isize; self.go(d); }
        self.last_move = self.now();
        self.dirty = true;
    }
    pub(super) fn got_cell(&mut self, p: PathBuf, side: u32, t: Option<Pixels>) {
        let Some(g) = &mut self.grid else { return };
        // Also remembered when there is none, otherwise it would be asked for again and again.
        let bytes = t.as_ref().map_or(0, |t| t.0.len());
        g.small.insert(p, Small { px: t, bmp: None, side, seen: g.frame, bytes });
        self.dirty = true;
    }
    pub(super) fn grid_act(&mut self, a: Act) {
        let (ctrl, shift) = self.held();
        match a {
            Act::Grid => if self.grid_on() { self.close_grid(None) } else { self.open_grid() },
            Act::Cell(i) => {
                let Some(g) = &self.grid else { return };
                if ctrl || shift || !g.picked.is_empty() { self.pick(i, shift) } else { self.close_grid(Some(i)) }
            }
            Act::Pick(i) => self.pick(i, shift),
            Act::PickAll => if let Some(g) = &mut self.grid { if g.picked.len() == self.list.len() { g.picked.clear() } else { g.picked = self.list.iter().cloned().collect(); } },
            Act::GridSize(up) => { self.set.grid = (self.set.grid * if up { 1.25 } else { 0.8 }).clamp(96.0, 480.0); self.save_settings_at = self.now() + 0.5; if let Some(g) = &mut self.grid { g.show = true; } }
            _ => {}
        }
        self.dirty = true;
    }
    fn pick(&mut self, i: usize, range: bool) {
        let Some(g) = &mut self.grid else { return };
        let Some(p) = self.list.get(i) else { return };
        if range { let (a, b) = (g.from.min(i), g.from.max(i).min(self.list.len() - 1)); g.picked.extend(self.list[a..=b].iter().cloned()); } else { if !g.picked.remove(p) { g.picked.insert(p.clone()); } g.from = i; }
        g.at = i;
    }
    /// True when the overview used the key.
    pub(super) fn grid_key(&mut self, v: VIRTUAL_KEY, ctrl: bool, shift: bool, repeat: bool) -> bool {
        let n = self.list.len();
        let Some(g) = &mut self.grid else { return false };
        if n == 0 { return false; }
        let page = (((self.gfx.size.1 as f32 - self.scale * TOP) / g.row.max(1.0)) as usize).max(1) * g.cols;
        let to = match v {
            VK_LEFT => Some(g.at.saturating_sub(1)), VK_RIGHT => Some(g.at + 1), VK_UP => Some(if g.at >= g.cols { g.at - g.cols } else { g.at }), VK_DOWN => Some(if g.at + g.cols < n { g.at + g.cols } else if g.at / g.cols < (n - 1) / g.cols { n - 1 } else { g.at }),
            VK_PRIOR => Some(if g.at >= page { g.at - page } else { g.at % g.cols }), VK_NEXT => Some(g.at + page), VK_HOME => Some(0), VK_END => Some(n - 1), _ => None,
        };
        if let Some(t) = to {
            let t = t.min(n - 1);
            // Shift takes everything from where it began, like in Explorer.
            // The list can have become shorter meanwhile.
            if shift { let from = g.from.min(n - 1); let (a, b) = (from.min(t), from.max(t)); g.picked = self.list[a..=b].iter().cloned().collect(); } else { g.from = t; }
            (g.at, g.keys, g.show) = (t, true, true);
            (self.ui.ring, self.ui.focus) = (false, None);
            return true;
        }
        let at = g.at;
        match (ctrl, v) {
            (_, VK_SPACE) => { g.keys = true; self.pick(at, false); }
            (_, VK_RETURN) => if !repeat { self.close_grid(Some(at)); },
            (_, VK_ESCAPE) => { if self.ui.ring { return false; } if g.picked.is_empty() { self.close_grid(None) } else { g.picked.clear(); } }
            (true, VK_A) => self.grid_act(Act::PickAll),
            (_, VK_OEM_PLUS | VK_ADD) => self.grid_act(Act::GridSize(true)),
            (_, VK_OEM_MINUS | VK_SUBTRACT) => self.grid_act(Act::GridSize(false)),
            (true, VK_C) => self.file_act(Act::CopyFiles),
            (false, VK_G) if !repeat => self.close_grid(None),
            // These mean the same here as everywhere.
            (true, VK_O | VK_N | VK_T | VK_V | VK_W | VK_Z | VK_OEM_COMMA) | (false, VK_F | VK_F11 | VK_F5 | VK_DELETE | VK_F2 | VK_F7 | VK_F8) => return false,
            _ => {}
        }
        true
    }
    pub(super) fn grid_wheel(&mut self, d: f64, ctrl: bool) -> bool {
        if self.grid.is_none() { return false; }
        if ctrl { self.grid_act(Act::GridSize(d > 0.0)); return true; }
        let by = (-d / 120.0) as f32 * self.px(120.0);
        let g = self.grid.as_mut().unwrap();
        g.goal = (g.goal + by).clamp(0.0, g.room);
        g.show = false;
        true
    }
    pub(super) fn grid_menu(&mut self, p: (f64, f64)) {
        let hit = self.ui.at(p).and_then(|w| match w.act { Act::Cell(i) | Act::Pick(i) => Some(i), _ => None });
        let Some(i) = hit else { return };
        let Some(g) = &mut self.grid else { return };
        // A click beside the chosen ones is about the one below the pointer.
        if !self.list.get(i).is_some_and(|f| g.picked.contains(f)) { g.picked.clear(); }
        (g.at, g.from) = (i, i);
        let one = g.picked.len() < 2;
        self.spot = None;
        let mut v = vec![];
        if one { v.extend([mi("Open", "Enter", Act::Cell(i)), mi("Open in a new window", "", Act::CellWindow(i)), None]); }
        v.extend(self.file_items());
        v.extend([None, mi(if one { "Copy file" } else { "Copy files" }, "Ctrl+C", Act::CopyFiles)]);
        if one { v.push(mi("Show in folder", "", Act::ShowInFolder)); }
        v.extend([None, mi("Delete", "Del", Act::Delete)]);
        self.open_menu((p.0 as f32, p.1 as f32), false, v);
    }
    /// The part of a menu that is the same for one photo and for many.
    pub(super) fn file_items(&self) -> Vec<Option<MenuItem>> {
        let mut v = vec![mi("Rename", "F2", Act::Rename)];
        for (copy, last) in [(false, &self.set.move_to), (true, &self.set.copy_to)] {
            let act = |ask| if copy { Act::CopyTo(ask) } else { Act::MoveTo(ask) };
            if let Some(d) = last { v.push(mi(&format!("{} {}", if copy { "Copy to" } else { "Move to" }, batch::folder_name(d)), if copy { "F8" } else { "F7" }, act(false))); }
            v.push(mi(match (copy, last.is_some()) { (false, false) => "Move to a folder", (true, false) => "Copy to a folder", (false, true) => "Move to another folder", _ => "Copy to another folder" }, match (copy, last.is_some()) { (false, false) => "F7", (true, false) => "F8", (false, true) => "Shift+F7", _ => "Shift+F8" }, act(true)));
        }
        v.push(mi("Convert or resize", "", Act::Convert));
        v
    }

    // ---------------------------------------------------------------- drawing

    /// Returns the upper edge of the bar.
    pub(super) fn paint_grid(&mut self, p: &mut Painter, w: f32, h: f32) -> f32 {
        let Some(mut g) = self.grid.take() else { return h };
        p.alpha = 1.0;
        g.frame += 1;
        p.fill(Rect::new(0.0, 0.0, w, h), 0.0, p.t.canvas);
        let n = self.list.len();
        let (top, gap, name, pad) = (p.px(TOP), p.px(GAP), p.px(NAME), p.px(16.0));
        let want = p.px(self.set.grid);
        let cols = (((w - 2.0 * pad + gap) / (want + gap)) as usize).clamp(1, n.max(1).max(((w - 2.0 * pad + gap) / (want + gap)) as usize));
        let cw = (((w - 2.0 * pad + gap) / cols as f32) - gap).floor();
        let ih = (cw * 0.76).round();
        let row = ih + name + gap;
        let foot = p.px(76.0);
        let all = n.div_ceil(cols) as f32 * row + foot;
        if (cols, row) != (g.cols, g.row) { g.show = true; }
        (g.cols, g.row, g.room) = (cols, row, (all - (h - top)).max(0.0));
        if g.show {
            let y = (g.at / cols) as f32 * row;
            let see = h - top - foot;
            if g.scroll < 0.0 { g.goal = y - (see - row) / 2.0; } else if y < g.goal { g.goal = y; } else if y + row > g.goal + see { g.goal = y + row - see; }
            g.show = false;
        }
        g.goal = g.goal.clamp(0.0, g.room);
        let d = g.goal - g.scroll;
        if g.scroll < 0.0 || !p.animate || d.abs() < 0.5 || d.abs() > h * 4.0 { g.scroll = g.goal; } else { g.scroll += d * 0.3; p.again = true; }
        let scroll = g.scroll.round();
        p.label(Rect::new(0.0, 0.0, w, top), "Overview");
        p.clip(Rect::new(0.0, top, w, h - top));
        let side = cw.max(ih) as u32;
        g.q.size.store(side, Ordering::Relaxed);
        let (r0, r1) = ((scroll / row) as usize, ((scroll + h - top) / row).ceil() as usize);
        let (a, b) = ((r0 * cols).min(n), (r1 * cols).min(n));
        let choosing = !g.picked.is_empty();
        let mut ask: Vec<PathBuf> = vec![];
        let mut made = 0;
        for i in a..b {
            let f = &self.list[i];
            let c = Rect::new(pad + (i % cols) as f32 * (cw + gap), top + (i / cols) as f32 * row - scroll, cw, ih + name);
            let on = g.picked.contains(f);
            let label = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            // Only what is really in sight can be clicked, never something under the title.
            let seen = Rect::new(c.x, c.y.max(top), c.w, (c.bottom() - c.y.max(top)).max(0.0));
            let s = p.add(Widget { r: seen, act: Act::Cell(i), role: Role::Tab, name: if on { format!("{label}, selected") } else { label.clone() }, key: "", enabled: true, tip: false, on: i == g.at, value: 0.0 });
            let m = Rect::new(c.x + p.px(4.0), c.y + p.px(4.0), p.px(28.0), p.px(28.0));
            let near = s.hot || p.ui.hot == Some(Act::Pick(i));
            if on { let mut k = p.t.accent; k[3] = 0.24; p.fill(c, p.px(6.0), k); } else if near { p.fill(c, p.px(6.0), p.t.hover); }
            let inner = Rect::new(c.x + p.px(5.0), c.y + p.px(5.0), cw - p.px(10.0), ih - p.px(8.0));
            if g.small.get(f).is_none_or(|t| t.side.abs_diff(side) * 5 > side) { ask.push(f.clone()); }
            if let Some(t) = g.small.get_mut(f) {
                t.seen = g.frame;
                // A few new ones with each frame, so scrolling stays smooth.
                if t.bmp.is_none() && t.px.is_some() { if made < 12 { let x = t.px.take().unwrap(); t.bmp = p.bitmap(&x.0, x.1, x.2).ok(); made += 1; } else { p.again = true; } }
            }
            if let Some(b) = g.small.get(f).and_then(|t| t.bmp.as_ref()) {
                let z = unsafe { b.GetSize() };
                let k = (inner.w / z.width).min(inner.h / z.height).min(1.0f32.max(want / z.width.max(z.height)).min(1.6));
                let (iw, ih) = ((z.width * k).round(), (z.height * k).round());
                let r = Rect::new((inner.x + (inner.w - iw) / 2.0).round(), (inner.y + (inner.h - ih) / 2.0).round(), iw, ih);
                if d.abs() > 2.0 { p.photo_fast(r, b) } else { p.photo(r, b) }
                if cp_core::decode::VIDEO_EXT.contains(&cp_core::decode::ext_of(f).as_str()) { let o = (r.x + p.px(18.0), r.bottom() - p.px(18.0)); p.circle(o, p.px(11.0), [0.0, 0.0, 0.0, 0.6]); p.icon(Rect::new(o.0 - p.px(11.0), o.1 - p.px(11.0), p.px(23.0), p.px(22.0)), icon::PLAY, 10.0, [1.0; 4]); }
            } else {
                p.fill(inner, p.px(4.0), p.t.hover);
                if g.small.contains_key(f) { p.text(inner, &cp_core::decode::ext_of(f).to_uppercase(), Font::Strong, p.t.quiet, Align::Center); }
            }
            p.plain(Rect::new(c.x + p.px(6.0), c.bottom() - name, cw - p.px(12.0), name), &label, Font::Small, if on || near { p.t.text } else { p.t.quiet }, Align::Center, false);
            if on || near || choosing {
                if m.bottom() > top { let v = Rect::new(m.x, m.y.max(top), m.w, m.bottom() - m.y.max(top)); p.add(Widget { r: v, act: Act::Pick(i), role: Role::Toggle, name: format!("Select {label}"), key: "", enabled: true, tip: false, on, value: 0.0 }); }
                let o = m.center();
                if on { p.circle(o, p.px(10.0), p.t.accent); p.icon(m, icon::CHECK, 11.0, p.t.on); } else { p.circle(o, p.px(10.0), [0.0, 0.0, 0.0, 0.45]); p.ring(o, p.px(9.0), p.px(1.5).max(1.0), [1.0, 1.0, 1.0, 0.95]); }
            }
            if i == g.at && g.keys { p.stroke(c, p.px(6.0), p.px(2.0), p.t.accent); }
        }
        p.unclip();
        // One screen further in both directions is made ready too.
        let more = (b..(b + (b - a)).min(n)).chain(a.saturating_sub(b - a)..a);
        for i in more { let f = &self.list[i]; if g.small.get(f).is_none_or(|t| t.side.abs_diff(side) * 5 > side) { ask.push(f.clone()); } }
        { let mut l = g.q.want.lock().unwrap(); ask.retain(|f| !l.1.contains(f)); ask.reverse(); let any = !ask.is_empty(); l.0 = ask; drop(l); if any { g.q.cv.notify_all(); } }
        let used: usize = g.small.values().map(|t| t.bytes).sum();
        if used > ROOM || g.small.len() > 4000 { let old = g.frame.saturating_sub(120); let mut v: Vec<_> = g.small.iter().filter(|t| t.1.seen < old.max(1)).map(|t| (t.1.seen, t.1.bytes, t.0.clone())).collect(); v.sort_by_key(|v| v.0); let mut left = used; for (_, b, f) in v { if left < ROOM / 2 && g.small.len() < 3000 { break; } left -= b; g.small.remove(&f); } }
        if g.room > 1.0 {
            let (y, t) = (top + p.px(4.0), h - top - p.px(8.0));
            let k = ((h - top) / (g.room + h - top)).max(0.06);
            let mut c = p.t.quiet; c[3] = 0.55;
            p.fill(Rect::new(w - p.px(8.0), y + (t - t * k) * scroll / g.room, p.px(4.0), t * k), p.px(2.0), c);
        }
        // title
        let head = match &self.from { folder::From::Folder => self.cur.as_ref().and_then(|c| c.parent()).map(batch::folder_name), folder::From::Tree(_) if self.unpacked.is_some() => self.unpacked.as_ref().map(|u| batch::folder_name(&u.0)), folder::From::Tree(d) => Some(batch::folder_name(d)), _ => None }.unwrap_or_else(|| tr("Your files").into_owned());
        let count = if choosing { format!("{} of {n} selected", g.picked.len()) } else if n == 1 { "1 file".to_string() } else { format!("{n} files") };
        let room = w - p.px(170.0) - pad;
        let qw = p.measure(&count, Font::Text);
        let tw = p.measure(&head, Font::Head).min((room - qw - p.px(12.0)).max(p.px(40.0)));
        p.plain(Rect::new(pad + p.px(5.0), p.px(8.0), tw + 1.0, p.px(32.0)), &head, Font::Head, p.t.text, Align::Left, false);
        p.text(Rect::new(pad + p.px(17.0) + tw, p.px(8.0), qw + 1.0, p.px(32.0)), &count, Font::Text, p.t.quiet, Align::Left);
        p.label(Rect::new(pad, p.px(8.0), tw + qw + p.px(17.0), p.px(32.0)), &format!("{head}, {}", tr(&count)));
        // bar
        let (bs, bp, sep) = (p.px(36.0), p.px(4.0), p.px(9.0));
        let tall = g.picked.len() == n && n > 0;
        let v: Vec<Option<(u16, Act, &str, &'static str, bool)>> = vec![
            Some((icon::BACK, Act::Grid, "Back to the photo", "G", true)), None,
            Some((icon::ALL, Act::PickAll, if tall { "Select none" } else { "Select all" }, "Ctrl+A", true)), Some((icon::SORT, Act::OrderMenu, "Order", "", true)), Some((icon::MINUS, Act::GridSize(false), "Smaller", "-", self.set.grid > 97.0)), Some((icon::PLUS, Act::GridSize(true), "Larger", "+", self.set.grid < 479.0)), None,
            Some((icon::MOVE, Act::MoveTo(false), "Move to a folder", "F7", true)), Some((icon::COPY, Act::CopyTo(false), "Copy to a folder", "F8", true)), Some((icon::NAME, Act::Rename, "Rename", "F2", true)), Some((icon::KIND, Act::Convert, "Convert or resize", "", true)), Some((icon::DELETE, Act::Delete, "Delete", "Del", true)),
        ];
        let total = v.iter().map(|x| if x.is_some() { bs + bp } else { sep }).sum::<f32>() + bp;
        let r = Rect::new(((w - total) / 2.0).round(), h - p.px(16.0) - bs - 2.0 * bp, total, bs + 2.0 * bp);
        p.label(r, "");
        p.panel(r, 8.0);
        let mut x = r.x + bp;
        for i in v { match i { Some((code, act, name, key, en)) => { p.icon_button(Rect::new(x, r.y + bp, bs, bs), code, act, name, key, false, en); x += bs + bp; } None => { p.line_v(x + sep / 2.0 - bp / 2.0, r.y + bp + p.px(8.0), bs - p.px(16.0)); x += sep; } } }
        self.grid = Some(g);
        r.y
    }
    pub(super) fn grid_json(&self) -> serde_json::Value {
        let Some(g) = &self.grid else { return serde_json::Value::Null };
        let waiting = { let l = g.q.want.lock().unwrap(); l.0.len() + l.1.len() };
        serde_json::json!({ "at": g.at, "cols": g.cols, "scroll": g.scroll, "room": g.room, "picked": self.list.iter().filter(|p| g.picked.contains(*p)).collect::<Vec<_>>(), "made": g.small.values().filter(|s| s.bmp.is_some()).count(), "none": g.small.values().filter(|s| s.bmp.is_none() && s.px.is_none()).count(), "waiting": waiting })
    }
}
