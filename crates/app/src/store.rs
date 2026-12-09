//! Opening files ahead of time, off the window's thread. Only what is wanted right now is ever started.
use cp_core::decode::{self, Frames, OpenError, Opened};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::{Arc, Condvar, Mutex, RwLock};

pub type Stamp = Option<(u64, std::time::SystemTime)>;
pub struct Arrived { pub path: PathBuf, pub result: Result<Arc<Opened>, OpenError>, pub lut: Option<Vec<u16>>, pub stamp: Stamp, /// monitor profile the table was made for
    pub monitor: Option<Arc<Vec<u8>>> }
pub enum News { Opened(Box<Arrived>), /// too big to load in advance
    TooBig(PathBuf), /// 0 = only something new to see
    Prepared(PathBuf, u64) }
/// Neighbours that would need more than this are only loaded when the user gets there.
const NEIGHBOUR: u64 = 160 << 20;

#[derive(Default)]
struct Queue { want: Vec<(PathBuf, bool)>, busy: HashSet<PathBuf>, /// opened, but the window has not looked at it yet
    sent: HashSet<PathBuf>, quit: bool }
pub struct Opener { q: Mutex<Queue>, cv: Condvar, pub monitor: RwLock<Option<Arc<Vec<u8>>>>, pub overviews: RwLock<Option<PathBuf>> }

impl Opener {
    pub fn new(news: impl Fn(News) + Send + Sync + Clone + 'static) -> Arc<Opener> {
        let o = Arc::new(Opener { q: Mutex::default(), cv: Condvar::new(), monitor: RwLock::default(), overviews: RwLock::default() });
        for i in 0..3 {
            let (o, news) = (o.clone(), news.clone());
            std::thread::Builder::new().name(format!("open{i}")).spawn(move || o.work(news)).expect("thread");
        }
        o
    }
    /// Replaces the wish list, most urgent first; `true` marks files loaded in advance. Files that nobody wants any more are never started.
    pub fn want(&self, list: Vec<(PathBuf, bool)>) {
        let mut q = self.q.lock().unwrap();
        // What is already on its way is not read a second time: the second copy would push out the first.
        q.want = list.into_iter().rev().filter(|p| !q.sent.contains(&p.0)).collect();
        drop(q);
        self.cv.notify_all();
    }
    /// The window has taken the file over.
    pub fn got(&self, p: &Path) { self.q.lock().unwrap().sent.remove(p); }
    fn work(&self, news: impl Fn(News) + Sync) {
        loop {
            let (p, ahead) = {
                let mut q = self.q.lock().unwrap();
                loop {
                    if q.quit { return; }
                    // A file that is still being worked on waits until that is over.
                    if let Some(i) = q.want.iter().rposition(|p| !q.busy.contains(&p.0)) { let p = q.want.remove(i); q.busy.insert(p.0.clone()); break p; }
                    q = self.cv.wait(q).unwrap();
                }
            };
            if ahead && decode::weight(&p).is_ok_and(|w| w > NEIGHBOUR) { self.free(&p, |w| !w.1); news(News::TooBig(p)); continue; }
            let stamp = stamp(&p);
            cp_core::source::begin(&p);
            let r = std::panic::catch_unwind(|| decode::open(&p)).unwrap_or_else(|_| Err(OpenError::Damaged("The decoder stopped.".into()))).map(Arc::new);
            cp_core::source::end();
            let mon = self.monitor.read().unwrap().clone();
            let lut = r.as_ref().ok().and_then(|o| cp_core::color::table(o.icc.as_ref().map(|i| i.as_slice()), mon.as_ref().map(|m| m.as_slice())));
            let o = r.as_ref().ok().cloned();
            if let Some(o) = &o {
                if crate::folder::slow_drive(&p) { o.doc.slow.store(true, Ordering::Relaxed); }
                // Seen before: the whole overview is there at once.
                if let (Some(k), Some(d)) = (&o.cache_key, &*self.overviews.read().unwrap()) { cp_core::cache::restore(&o.doc, d, k); }
            }
            self.q.lock().unwrap().sent.insert(p.clone());
            news(News::Opened(Box::new(Arrived { path: p.clone(), result: r, lut, stamp, monitor: mon })));
            if let Some(o) = o {
                let threads = std::thread::available_parallelism().map_or(8, |n| n.get()).clamp(2, 16);
                let tell = || news(News::Prepared(PathBuf::new(), 0));
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| o.prepare(threads, &tell)));
                if !matches!(r, Ok(Ok(()))) && !o.doc.cancel.load(Ordering::Relaxed) { o.doc.damaged.store(true, Ordering::Relaxed); o.doc.gave_up.store(true, Ordering::Relaxed); }
                news(News::Prepared(p.clone(), o.doc.id));
                // Closed on the way and wanted again: start over.
                if o.doc.cancel.load(Ordering::Relaxed) { self.free(&p, |_| true); continue; }
            }
            self.free(&p, |_| false);
        }
    }
    /// Done with a file. `again` says which new wishes for it still count.
    fn free(&self, p: &Path, again: impl Fn(&(PathBuf, bool)) -> bool) {
        let mut q = self.q.lock().unwrap();
        q.busy.remove(p);
        q.want.retain(|w| w.0 != p || again(w));
        drop(q);
        self.cv.notify_all();
    }
}

/// Plays a GIF or WebP. A thread stays a few frames ahead.
pub struct Anim { rx: Receiver<(Vec<u8>, f64)>, until: f64, pub w: u32, pub h: u32 }
impl Anim {
    pub fn start(mut f: Box<dyn Frames>, home: Arc<Opened>) -> Anim {
        let (w, h) = (home.doc.w as u32, home.doc.h as u32);
        let (tx, rx) = sync_channel(if w as usize * h as usize > 4_000_000 { 2 } else { 5 });
        std::thread::Builder::new().name("anim".into()).spawn(move || {
            let mut any = false;
            loop {
                match f.next() {
                    // Nobody is watching any more: put it back for the next visit.
                    Some(x) => { any = true; if tx.send(x).is_err() { f.rewind(); *home.anim.lock().unwrap() = Some(f); return; } }
                    None => { if !any { return; } any = false; f.rewind(); }
                }
            }
        }).expect("thread");
        Anim { rx, until: 0.0, w, h }
    }
    /// The next frame when its time has come.
    pub fn tick(&mut self, now: f64) -> Option<Vec<u8>> {
        if now < self.until { return None; }
        let (px, d) = self.rx.try_recv().ok()?;
        // After a hiccup go on from here instead of racing to catch up.
        self.until = if self.until > 0.0 && now - self.until < 0.1 { self.until + d } else { now + d };
        Some(px)
    }
    pub fn due(&self) -> f64 { self.until }
}

pub struct Item {
    pub opened: Option<Arc<Opened>>,
    pub err: Option<OpenError>,
    pub prepared: bool,
    pub lut: Option<Vec<u16>>,
    /// Orientation as shown: what the file says plus turns made here.
    pub orientation: u8,
    pub stamp: Stamp,
    pub too_big: bool,
    /// for the player, true = sound
    pub media: Option<bool>,
    /// the turn we wrote into the file since it was opened
    pub kept: Option<u8>,
    /// The turn is only in Clearpane's own list, the file does not have it.
    pub held: bool,
}
impl Item {
    pub fn new() -> Item { Item { opened: None, err: None, prepared: false, lut: None, orientation: 1, stamp: None, too_big: false, media: None, kept: None, held: false } }
    pub fn size(&self) -> Option<(f64, f64)> { self.opened.as_ref().map(|o| if self.orientation >= 5 { (o.doc.h as f64, o.doc.w as f64) } else { (o.doc.w as f64, o.doc.h as f64) }) }
}
impl Item {
    /// Which side is up in the file as it lies on the disk.
    pub fn stored(&self) -> u8 { let own = self.opened.as_ref().map(|o| o.orientation); if self.held { own.unwrap_or(1) } else { self.kept.or(own).unwrap_or(self.orientation) } }
}
impl Drop for Item { fn drop(&mut self) { if let Some(o) = &self.opened { o.doc.cancel.store(true, Ordering::Relaxed); } } }
pub fn stamp(p: &Path) -> Stamp { let m = std::fs::metadata(p).ok()?; Some((m.len(), m.modified().ok()?)) }

/// EXIF orientation after one more quarter turn to the right.
pub fn turn_right(o: u8) -> u8 { [1, 6, 7, 8, 5, 2, 3, 4, 1][o.clamp(1, 8) as usize] }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::Affine;
    #[test]
    fn turning_matches_the_mathematics() {
        // a point of a 40 x 30 image, turned right on screen, must land where the new orientation puts it
        for o in 1..=8u8 {
            let n = turn_right(o);
            let (a, b) = (Affine::oriented(o, 40.0, 30.0, 1.0, (0.0, 0.0)), Affine::oriented(n, 40.0, 30.0, 1.0, (0.0, 0.0)));
            let h = if o >= 5 { 40.0 } else { 30.0 };
            for p in [(0.0, 0.0), (7.0, 3.0), (40.0, 30.0)] {
                let s = a.at(p.0, p.1);
                assert_eq!((h - s.1, s.0), b.at(p.0, p.1), "orientation {o} -> {n}");
            }
        }
    }
}
