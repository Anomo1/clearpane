//! Movement. Pure mathematics without a window, so every rule of section 3.4 can be tested.
//!
//! Screen position of an image point p: `off + p * zoom`. The wheel only moves a target; the view glides to it.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feel { pub step: f64, pub tau: f64, pub momentum: f64 }
impl Feel {
    pub const A: Feel = Feel { step: 1.25, tau: 0.045, momentum: 0.16 };
    pub const B: Feel = Feel { step: 1.20, tau: 0.028, momentum: 0.10 };
    pub const C: Feel = Feel { step: 1.35, tau: 0.075, momentum: 0.28 };
}

pub type P = (f64, f64);
pub const MAX_ZOOM: f64 = 32.0;
const EDGE_TAU: f64 = 0.055;

#[derive(Clone, Copy, Debug)]
struct Anchor { screen: P, img: P }

#[derive(Clone, Debug)]
pub struct View {
    pub vw: f64, pub vh: f64,
    pub iw: f64, pub ih: f64,
    pub zoom: f64,
    pub target: f64,
    pub off: P,
    anchor: Option<Anchor>,
    drag: Option<(P, P)>,
    /// pointer position of the last drag step
    held: P,
    trail: Vec<(f64, P)>,
    vel: P,
    /// Keeps showing the whole image when the window changes size.
    pub fitted: bool,
    /// Smaller than the window, because somebody wanted that.
    pub below: bool,
    pub feel: Feel,
    /// Extra room around the picture that may be scrolled into view (the editor panel and similar).
    pub inset: [f64; 4],
    pub animate: bool,
    /// Small things may fill the window (films do, photos do not).
    pub grow: bool,
    fly: Option<Fly>,
}

#[derive(Clone, Copy, Debug)]
struct Fly { t: f64, dur: f64, from: (f64, P), to: (f64, P) }

impl View {
    pub fn new() -> Self {
        View { vw: 1.0, vh: 1.0, iw: 1.0, ih: 1.0, zoom: 1.0, target: 1.0, off: (0.0, 0.0), anchor: None, drag: None, held: (0.0, 0.0), trail: vec![], vel: (0.0, 0.0), fitted: true, below: false, feel: Feel::A, inset: [0.0; 4], animate: true, grow: false, fly: None }
    }
    fn area(&self) -> (f64, f64, f64, f64) {
        let [l, t, r, b] = self.inset;
        (l, t, (self.vw - l - r).max(1.0), (self.vh - t - b).max(1.0))
    }
    pub fn fit_zoom(&self) -> f64 { let (_, _, w, h) = self.area(); (w / self.iw).min(h / self.ih).min(if self.grow { MAX_ZOOM } else { 1.0 }) }
    /// Normally the whole picture. With Ctrl it may become smaller, until it is only a stamp.
    pub fn min_zoom(&self) -> f64 { let f = self.fit_zoom(); if self.below { self.target.min(f) } else { f } }
    pub fn least(&self) -> f64 { (64.0 / self.iw.max(self.ih)).min(self.fit_zoom()) }
    pub fn to_img(&self, s: P) -> P { ((s.0 - self.off.0) / self.zoom, (s.1 - self.off.1) / self.zoom) }
    pub fn to_screen(&self, p: P) -> P { (self.off.0 + p.0 * self.zoom, self.off.1 + p.1 * self.zoom) }
    pub fn center(&self) -> P { let (x, y, w, h) = self.area(); (x + w / 2.0, y + h / 2.0) }

    pub fn set_image(&mut self, w: f64, h: f64) {
        self.iw = w.max(1.0);
        self.ih = h.max(1.0);
        self.fit_now();
    }
    pub fn fit_now(&mut self) {
        self.stop();
        self.drag = None;
        self.below = false;
        self.fitted = true;
        self.zoom = self.fit_zoom();
        self.target = self.zoom;
        self.off = self.clamped(self.off, self.zoom);
        self.off = (self.off.0.round(), self.off.1.round());
    }
    /// Zoom as a share of the fitted size, and which point is in the middle as a share of the picture. The same for pictures of any size.
    pub fn stand(&self) -> (f64, f64, f64) { let c = self.to_img(self.center()); (self.zoom / self.fit_zoom(), c.0 / self.iw, c.1 / self.ih) }
    /// Goes where another view stands. A movement of our own ends.
    pub fn stand_at(&mut self, s: (f64, f64, f64)) {
        self.stop();
        self.drag = None;
        let f = self.fit_zoom();
        let z = (f * s.0).clamp(self.least(), MAX_ZOOM);
        self.below = z < f * 0.9999;
        self.fitted = (z / f - 1.0).abs() < 1e-4;
        self.zoom = if self.fitted { f } else { z };
        self.target = self.zoom;
        let c = self.center();
        self.off = self.clamped((c.0 - s.1 * self.iw * self.zoom, c.1 - s.2 * self.ih * self.zoom), self.zoom);
    }
    pub fn set_viewport(&mut self, w: f64, h: f64) {
        if (w, h) == (self.vw, self.vh) { return; }
        let c = self.to_img(self.center());
        self.vw = w.max(1.0);
        self.vh = h.max(1.0);
        if self.fitted { self.fit_now(); return; }
        self.recentre(c);
    }
    pub fn set_inset(&mut self, i: [f64; 4]) {
        let c = self.to_img(self.center());
        self.inset = i;
        if self.fitted { self.fit_now() } else { self.recentre(c) }
    }
    fn recentre(&mut self, c: P) {
        self.target = self.target.max(self.min_zoom());
        self.zoom = self.zoom.max(self.min_zoom());
        let s = self.center();
        self.off = self.clamped((s.0 - c.0 * self.zoom, s.1 - c.1 * self.zoom), self.zoom);
        self.anchor = None;
    }
    pub fn stop(&mut self) {
        self.target = self.zoom;
        self.anchor = None;
        self.vel = (0.0, 0.0);
        self.fly = None;
        self.settle();
    }
    /// No half pixels once the view rests at a whole zoom.
    fn settle(&mut self) { if self.zoom.fract() == 0.0 { self.off = (self.off.0.round(), self.off.1.round()); } }
    /// Where the picture may be for a given zoom: centred when it is smaller than the window, else edge to edge.
    fn clamped(&self, o: P, z: f64) -> P {
        let (ax, ay, aw, ah) = self.area();
        // At whole zooms image pixels must lie exactly on screen pixels.
        let mid = |v: f64| if z.fract() == 0.0 { v.round() } else { v };
        let f = |o: f64, start: f64, room: f64, size: f64| if size <= room { mid(start + (room - size) / 2.0) } else { o.clamp(start + room - size, start) };
        (f(o.0, ax, aw, self.iw * z), f(o.1, ay, ah, self.ih * z))
    }

    /// `delta` in Windows units, 120 per notch. Only the target moves.
    pub fn wheel(&mut self, delta: f64, at: P) { self.zoom_by(self.feel.step.powf(delta / 120.0), at); }
    /// The same with Ctrl: zooming out does not stop when the whole picture is visible.
    pub fn wheel_free(&mut self, delta: f64, at: P) { self.zoom_from(self.least(), self.feel.step.powf(delta / 120.0), at); }
    pub fn zoom_by(&mut self, factor: f64, at: P) { self.zoom_from(self.min_zoom(), factor, at); }
    fn zoom_from(&mut self, least: f64, factor: f64, at: P) {
        self.vel = (0.0, 0.0);
        self.fly = None;
        self.target = (self.target * factor).clamp(least, MAX_ZOOM);
        self.below = self.target < self.fit_zoom() * 0.999999;
        self.anchor = Some(Anchor { screen: at, img: self.to_img(at) });
        self.fitted = !self.below && self.target <= self.fit_zoom() * 1.000001;
        if !self.animate { self.zoom = self.target; self.apply_anchor(); self.anchor = None; }
    }
    /// Glide to an exact zoom (buttons, keys, double click).
    pub fn zoom_to(&mut self, z: f64, at: P) {
        let least = self.min_zoom();
        self.zoom_by(z / self.target, at);
        self.target = z.clamp(least, MAX_ZOOM);
        // Whole pixels at whole zooms, so 100% is the untouched original.
        if self.target.fract() == 0.0 {
            if let Some(a) = &mut self.anchor {
                let o = (a.screen.0 - a.img.0 * self.target, a.screen.1 - a.img.1 * self.target);
                a.img = ((a.screen.0 - o.0.round()) / self.target, (a.screen.1 - o.1.round()) / self.target);
            }
            if !self.animate { self.zoom = self.target; self.off = (self.off.0.round(), self.off.1.round()); }
        }
    }
    pub fn fly_to(&mut self, img: P, zoom: f64) {
        let z = zoom.clamp(self.min_zoom(), MAX_ZOOM);
        let from = (self.zoom, self.to_img(self.center()));
        self.stop();
        self.fitted = false;
        let dist = ((img.0 - from.1 .0).hypot(img.1 - from.1 .1)) * self.zoom.min(z);
        let dur = if self.animate { (0.22 + 0.08 * (1.0 + dist / 800.0).ln() + 0.05 * (z / self.zoom).ln().abs()).min(0.7) } else { 0.0 };
        self.fly = Some(Fly { t: 0.0, dur, from, to: (z, img) });
        if dur == 0.0 { self.tick(0.001); }
    }

    pub fn drag_start(&mut self, at: P) {
        self.stop();
        self.drag = Some((at, self.off));
        self.held = at;
        self.trail.clear();
    }
    pub fn dragging(&self) -> bool { self.drag.is_some() }
    pub fn drag_move(&mut self, at: P, t: f64) {
        let Some((s, o)) = self.drag else { return };
        let raw = (o.0 + at.0 - s.0, o.1 + at.1 - s.1);
        let lim = self.clamped(raw, self.zoom);
        // Past an edge the picture follows with growing resistance.
        let soft = |r: f64, l: f64, room: f64| { let d = r - l; l + d.signum() * room * 0.18 * (1.0 - (-d.abs() / (room * 0.45)).exp()) };
        let size = (self.iw * self.zoom, self.ih * self.zoom);
        self.off = (
            if size.0 <= self.vw { lim.0 } else { soft(raw.0, lim.0, self.vw) },
            if size.1 <= self.vh { lim.1 } else { soft(raw.1, lim.1, self.vh) },
        );
        self.held = at;
        self.trail.push((t, at));
        if self.trail.len() > 12 { self.trail.remove(0); }
    }
    pub fn drag_end(&mut self, t: f64) {
        if self.drag.take().is_none() { return; }
        let recent: Vec<_> = self.trail.iter().filter(|p| t - p.0 < 0.08).copied().collect();
        if let (Some(a), Some(b)) = (recent.first(), recent.last()) {
            let dt = b.0 - a.0;
            if self.animate && dt > 0.004 && t - b.0 < 0.04 {
                self.vel = ((b.1 .0 - a.1 .0) / dt, (b.1 .1 - a.1 .1) / dt);
                if self.vel.0.hypot(self.vel.1) < 120.0 { self.vel = (0.0, 0.0); }
            }
        }
    }
    /// Touchpad slide: direct, the system already adds momentum.
    pub fn pan(&mut self, dx: f64, dy: f64) {
        self.fly = None;
        self.anchor = None;
        self.target = self.zoom;
        self.off = self.clamped((self.off.0 + dx, self.off.1 + dy), self.zoom);
        self.settle();
    }
    pub fn pointer_moved(&mut self, at: P) {
        if let Some(a) = &self.anchor {
            if a.screen != at { self.anchor = Some(Anchor { screen: at, img: self.to_img(at) }); }
        }
    }

    fn apply_anchor(&mut self) {
        if let Some(a) = self.anchor {
            self.off = self.clamped((a.screen.0 - a.img.0 * self.zoom, a.screen.1 - a.img.1 * self.zoom), self.zoom);
        }
    }
    /// Advances by `dt` seconds. Returns true while something still moves.
    pub fn tick(&mut self, dt: f64) -> bool {
        if let Some(mut f) = self.fly {
            f.t += dt;
            let k = if f.dur <= 0.0 { 1.0 } else { (f.t / f.dur).min(1.0) };
            let e = if k < 0.5 { 4.0 * k * k * k } else { 1.0 - (-2.0 * k + 2.0f64).powi(3) / 2.0 };
            let z = (f.from.0.ln() + (f.to.0.ln() - f.from.0.ln()) * e).exp();
            let c = (f.from.1 .0 + (f.to.1 .0 - f.from.1 .0) * e, f.from.1 .1 + (f.to.1 .1 - f.from.1 .1) * e);
            let s = self.center();
            self.zoom = if k >= 1.0 { f.to.0 } else { z };
            self.target = self.zoom;
            self.off = self.clamped((s.0 - c.0 * self.zoom, s.1 - c.1 * self.zoom), self.zoom);
            self.fly = if k < 1.0 { Some(f) } else { None };
            return self.fly.is_some();
        }
        let mut moving = false;
        if self.zoom != self.target {
            let (l, t) = (self.zoom.ln(), self.target.ln());
            let n = l + (t - l) * (1.0 - (-dt / self.feel.tau).exp());
            // Done when the farthest visible point would move by less than a tenth of a pixel.
            self.zoom = if (t - n).abs() * self.vw.max(self.vh) < 0.1 { self.target } else { n.exp() };
            self.apply_anchor();
            moving = true;
            if self.zoom == self.target { self.anchor = None; }
            // Zooming with the button held: go on dragging from here.
            if self.drag.is_some() { self.drag = Some((self.held, self.off)); self.trail.clear(); }
        }
        if self.drag.is_none() {
            let lim = self.clamped(self.off, self.zoom);
            let (ox, oy) = (self.off.0 - lim.0, self.off.1 - lim.1);
            if self.vel != (0.0, 0.0) {
                let k = (-dt / self.feel.momentum).exp();
                // exact integral, so the distance does not depend on the frame rate
                let s = self.feel.momentum * (1.0 - k);
                self.off = (self.off.0 + self.vel.0 * s, self.off.1 + self.vel.1 * s);
                self.vel = (self.vel.0 * k, self.vel.1 * k);
                let l2 = self.clamped(self.off, self.zoom);
                if l2.0 != self.off.0 { self.vel.0 = 0.0; if ox == 0.0 { self.off.0 = l2.0; } }
                if l2.1 != self.off.1 { self.vel.1 = 0.0; if oy == 0.0 { self.off.1 = l2.1; } }
                if self.vel.0.hypot(self.vel.1) < 6.0 {
                    self.vel = (0.0, 0.0);
                    if self.zoom.fract() == 0.0 { self.off = (self.off.0.round(), self.off.1.round()); }
                }
                moving = true;
            }
            let lim = self.clamped(self.off, self.zoom);
            let (ox, oy) = (self.off.0 - lim.0, self.off.1 - lim.1);
            if ox.abs() > 0.3 || oy.abs() > 0.3 {
                let k = (-dt / EDGE_TAU).exp();
                self.off = (lim.0 + ox * k, lim.1 + oy * k);
                moving = true;
            } else { self.off = lim; }
            if !moving { self.settle(); }
        }
        moving
    }
    pub fn moving(&self) -> bool {
        let l = self.clamped(self.off, self.zoom);
        self.fly.is_some() || self.zoom != self.target || self.vel != (0.0, 0.0) || (self.drag.is_none() && l != self.off)
    }
    /// How many image pixels one screen pixel covers: the honest accuracy of a click.
    pub fn accuracy(&self) -> f64 { (0.5 / self.zoom).max(0.5) }
}
impl Default for View { fn default() -> Self { Self::new() } }

#[cfg(test)]
mod tests {
    use super::*;
    fn orion() -> View {
        let mut v = View::new();
        v.set_viewport(1920.0, 1080.0);
        v.set_image(55320.0, 57844.0);
        v
    }
    fn settle(v: &mut View, dt: f64) -> usize { let mut n = 0; while v.tick(dt) { n += 1; assert!(n < 2000); } n }

    #[test]
    fn eighteen_notches_to_full_size() {
        let mut v = orion();
        let mut n = 0;
        while v.target < 1.0 { v.wheel(120.0, (900.0, 500.0)); n += 1; }
        assert_eq!(n, 18);
    }
    #[test]
    fn proportional_for_every_delta() {
        for d in [120.0, 30.0, 1.0] {
            let (mut a, mut b) = (orion(), orion());
            for _ in 0..(1200.0 / d) as usize { a.wheel(d, (960.0, 540.0)); }
            b.wheel(1200.0, (960.0, 540.0));
            assert!((a.target / b.target - 1.0).abs() < 1e-9);
            assert!((b.target / b.zoom - 1.25f64.powi(10)).abs() < 1e-6);
        }
    }
    #[test]
    fn same_at_every_refresh_rate() {
        let mut z = vec![];
        for hz in [60.0, 144.0, 240.0] {
            let mut v = orion();
            v.wheel(600.0, (960.0, 540.0));
            for _ in 0..(hz / 12.0) as usize { v.tick(1.0 / hz); }
            z.push(v.zoom);
        }
        assert!((z[0] / z[2] - 1.0).abs() < 0.003 && (z[1] / z[2] - 1.0).abs() < 0.01, "{z:?}");
    }
    #[test]
    fn anchor_stays_under_the_pointer() {
        let mut v = orion();
        v.wheel(120.0 * 12.0, (960.0, 540.0));
        settle(&mut v, 1.0 / 60.0);
        for (i, at) in [(300.0, 200.0), (1700.0, 900.0), (960.5, 33.0)].into_iter().enumerate() {
            let p = v.to_img(at);
            v.wheel(if i == 2 { -360.0 } else { 480.0 }, at);
            while v.tick(1.0 / 60.0) {
                let s = v.to_screen(p);
                assert!((s.0 - at.0).abs() < 0.5 && (s.1 - at.1).abs() < 0.5, "drift {s:?} {at:?}");
            }
        }
    }
    #[test]
    fn glide_is_95_percent_done_in_135_ms() {
        let mut v = orion();
        let z0 = v.zoom;
        v.wheel(120.0, (960.0, 540.0));
        for _ in 0..135 { v.tick(0.001); }
        let k = (v.zoom / z0).ln() / 1.25f64.ln();
        assert!((0.945..0.96).contains(&k), "{k}");
    }
    #[test]
    fn drag_sticks_and_momentum_is_stopped_by_a_click() {
        let mut v = orion();
        v.zoom_to(1.0, (960.0, 540.0));
        settle(&mut v, 1.0 / 60.0);
        assert_eq!((v.zoom, v.off.0.fract(), v.off.1.fract()), (1.0, 0.0, 0.0));
        let g = v.to_img((500.0, 500.0));
        v.drag_start((500.0, 500.0));
        for i in 1..20 {
            let at = (500.0 + i as f64 * 9.0, 500.0 - i as f64 * 5.0);
            v.drag_move(at, i as f64 / 60.0);
            let s = v.to_screen(g);
            assert!((s.0 - at.0).abs() < 1e-6 && (s.1 - at.1).abs() < 1e-6);
            assert!(!v.tick(1.0 / 60.0));
        }
        v.drag_end(19.0 / 60.0);
        let o = v.off;
        assert!(v.tick(1.0 / 60.0) && v.off.0 > o.0);
        v.drag_start((0.0, 0.0));
        let o = v.off;
        v.tick(0.1);
        assert_eq!(o, v.off);
    }
    #[test]
    fn rests_on_whole_pixels_at_full_size() {
        let mut v = View::new();
        v.set_viewport(1920.0, 1080.0);
        v.set_image(801.0, 601.0);
        for _ in 0..50 { v.tick(1.0 / 60.0); }
        assert_eq!((v.zoom, v.off.0.fract(), v.off.1.fract()), (1.0, 0.0, 0.0));
        let mut v = orion();
        v.zoom_to(1.0, (960.0, 540.0));
        settle(&mut v, 1.0 / 60.0);
        v.drag_start((500.0, 500.0));
        for i in 1..9 { v.drag_move((500.0 + i as f64 * 37.0, 500.0), i as f64 / 60.0); }
        v.drag_end(8.0 / 60.0);
        for _ in 0..4 { v.tick(1.0 / 60.0); }
        v.drag_start((0.0, 0.0));
        assert_eq!(v.off.0.fract(), 0.0);
    }
    #[test]
    fn ctrl_goes_below_the_whole_picture() {
        let mut v = View::new();
        v.set_viewport(1000.0, 800.0); v.set_image(4000.0, 3000.0); v.animate = false;
        let fit = v.fit_zoom();
        v.wheel(-600.0, (300.0, 200.0)); assert!(v.zoom == fit && v.fitted);
        v.wheel_free(-240.0, (300.0, 200.0));
        let z = v.zoom; assert!(z < fit && v.below && !v.fitted);
        // centred, with room on all sides
        assert!((v.off.0 * 2.0 + 4000.0 * z - 1000.0).abs() < 1e-6 && (v.off.1 * 2.0 + 3000.0 * z - 800.0).abs() < 1e-6);
        // the plain wheel does not go further down, but up again
        v.wheel(-240.0, (300.0, 200.0)); assert_eq!(v.zoom, z);
        v.set_viewport(900.0, 700.0); assert_eq!(v.zoom, z);
        v.wheel(120.0, (300.0, 200.0)); assert!(v.zoom > z);
        for _ in 0..200 { v.wheel_free(-120.0, (0.0, 0.0)); } assert!(v.zoom * 4000.0 >= 63.9 && v.zoom * 4000.0 < 64.1);
        let f = v.fit_zoom(); v.zoom_to(f, (0.0, 0.0)); assert!(v.fitted && !v.below && v.zoom == f);
    }
    #[test]
    fn wheel_while_dragging_does_not_jump() {
        let mut v = orion();
        v.zoom_to(1.0, (960.0, 540.0));
        settle(&mut v, 1.0 / 60.0);
        v.drag_start((500.0, 400.0));
        v.drag_move((520.0, 410.0), 0.01);
        v.wheel(360.0, (520.0, 410.0));
        let p = v.to_img((520.0, 410.0));
        settle(&mut v, 1.0 / 60.0);
        v.drag_move((521.0, 410.0), 0.5);
        let s = v.to_screen(p);
        assert!((s.0 - 521.0).abs() < 0.6 && (s.1 - 410.0).abs() < 0.6, "{s:?}");
    }
    #[test]
    fn never_shows_outside_at_rest() {
        let mut v = orion();
        v.zoom_to(0.5, (0.0, 0.0));
        settle(&mut v, 1.0 / 60.0);
        v.drag_start((0.0, 0.0));
        v.drag_move((4000.0, 4000.0), 0.1);
        assert!(v.off.0 > 0.0 && v.off.0 < 400.0);
        v.drag_end(1.0);
        settle(&mut v, 1.0 / 60.0);
        assert!(v.off.0.abs() < 0.31 && v.off.1.abs() < 0.31 && !v.moving());
        v.zoom_by(1e-9, (5.0, 5.0));
        settle(&mut v, 1.0 / 60.0);
        assert!(v.fitted && v.zoom == v.fit_zoom());
        v.zoom_by(1e9, (5.0, 5.0));
        settle(&mut v, 1.0 / 60.0);
        assert_eq!(v.zoom, MAX_ZOOM);
    }
    #[test]
    fn fly_arrives() {
        let mut v = orion();
        v.fly_to((31204.5, 18877.5), 1.0);
        settle(&mut v, 1.0 / 60.0);
        let s = v.to_screen((31204.5, 18877.5));
        assert!((s.0 - 960.0).abs() < 0.01 && (s.1 - 540.0).abs() < 0.01 && !v.moving());
    }
}
