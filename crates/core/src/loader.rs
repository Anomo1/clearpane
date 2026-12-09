//! Worker threads for tiles. The window hands over a fresh wish list every frame, so work that left the screen
//! simply disappears. Background building only uses workers that have nothing visible to do.
use crate::pyramid::{Doc, Key, Work};
use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

/// `px` is empty when the data was not there yet; `version` is the state of the document that was tried.
pub struct Done { pub doc: u64, pub key: Key, pub px: Vec<u8>, pub exact: bool, pub version: u64 }

#[derive(Default)]
struct State {
    /// sorted, the most urgent one last
    want: Vec<(Arc<Doc>, Key)>,
    busy: HashSet<(u64, Key)>,
    build: Vec<Arc<Doc>>,
    building: usize,
    done: Vec<Done>,
    pool: Vec<Vec<u8>>,
    quit: bool,
}

pub struct Loader { s: Mutex<State>, cv: Condvar, wake: Box<dyn Fn() + Send + Sync>, pub threads: usize, pub made: AtomicUsize }

impl Loader {
    /// `wake` is called from workers whenever there is something new to show.
    pub fn new(threads: usize, wake: Box<dyn Fn() + Send + Sync>) -> Arc<Loader> {
        let l = Arc::new(Loader { s: Mutex::default(), cv: Condvar::new(), wake, threads, made: AtomicUsize::new(0) });
        for i in 0..threads {
            let l = l.clone();
            std::thread::Builder::new().name(format!("tiles{i}")).spawn(move || l.work()).expect("thread");
        }
        l
    }
    /// Replaces the wish list. `list` is sorted with the most urgent tile first.
    pub fn want(&self, list: impl DoubleEndedIterator<Item = (Arc<Doc>, Key)>) {
        let mut s = self.s.lock().unwrap();
        s.want = list.rev().collect();
        let n = s.want.len();
        drop(s);
        if n > 0 { self.cv.notify_all(); }
    }
    pub fn pending(&self, doc: u64, k: Key) -> bool { self.s.lock().unwrap().busy.contains(&(doc, k)) }
    pub fn build(&self, docs: Vec<Arc<Doc>>) {
        self.s.lock().unwrap().build = docs;
        self.cv.notify_all();
    }
    pub fn poke(&self) { self.cv.notify_all(); (self.wake)(); }
    /// Takes at most `max` finished tiles.
    pub fn take(&self, max: usize) -> Vec<Done> {
        let mut s = self.s.lock().unwrap();
        let n = s.done.len().min(max);
        s.done.drain(..n).collect()
    }
    pub fn has_done(&self) -> bool { !self.s.lock().unwrap().done.is_empty() }
    pub fn recycle(&self, v: Vec<u8>) { let mut s = self.s.lock().unwrap(); if s.pool.len() < 32 { s.pool.push(v); } }
    pub fn idle(&self) -> bool { let s = self.s.lock().unwrap(); s.want.is_empty() && s.busy.is_empty() && s.building == 0 && s.done.is_empty() }
    pub fn trim(&self) { let mut s = self.s.lock().unwrap(); s.pool.clear(); s.done.clear(); s.want.clear(); s.build.clear(); }
    pub fn shutdown(&self) { self.s.lock().unwrap().quit = true; self.cv.notify_all(); }

    fn work(self: Arc<Self>) {
        // The window always goes first.
        unsafe { use windows::Win32::System::Threading::*; let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL); }
        let mut work = Work::default();
        loop {
            enum Job { Tile(Arc<Doc>, Key, Vec<u8>), Build(Arc<Doc>) }
            let job = {
                let mut s = self.s.lock().unwrap();
                loop {
                    if s.quit { return; }
                    let mut job = None;
                    while let Some((d, k)) = s.want.pop() {
                        if s.busy.contains(&(d.id, k)) { continue; }
                        s.busy.insert((d.id, k));
                        let v = s.pool.pop().unwrap_or_default();
                        job = Some(Job::Tile(d, k, v));
                        break;
                    }
                    if job.is_none() && s.building + 2 < self.threads.max(3) {
                        // Files that are read in wide bands need a lot of memory per worker.
                        if let Some(d) = s.build.first().cloned() { if d.pic.wants_bands().is_none() || s.building < 6 { s.building += 1; job = Some(Job::Build(d)); } }
                    }
                    if let Some(j) = job { break j; }
                    let (g, t) = self.cv.wait_timeout(s, std::time::Duration::from_secs(3)).unwrap();
                    s = g;
                    if t.timed_out() && s.want.is_empty() && s.build.is_empty() && work_is_big(&work) { work = Work::default(); }
                }
            };
            match job {
                Job::Tile(d, k, mut v) => {
                    // 0 = reading failed, worth another try in a moment
                    let mut version = d.version.load(Ordering::Acquire);
                    // A bug in one file must not take the program down.
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| d.tile(k, &mut v, &mut work)));
                    let mut s = self.s.lock().unwrap();
                    s.busy.remove(&(d.id, k));
                    let exact = match r {
                        Ok(Some(exact)) => { self.made.fetch_add(1, Ordering::Relaxed); exact }
                        Ok(None) => { v.clear(); if (k.level as usize) < crate::pyramid::KEEP && d.ready.load(Ordering::Acquire) { version = 0; } false }
                        Err(_) => { d.damaged.store(true, Ordering::Relaxed); v.clear(); false }
                    };
                    s.done.push(Done { doc: d.id, key: k, px: v, exact, version });
                    drop(s);
                    (self.wake)();
                }
                Job::Build(d) => {
                    let more = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| d.build_step(&mut work))).unwrap_or(true);
                    let mut s = self.s.lock().unwrap();
                    s.building -= 1;
                    if !more { s.build.retain(|x| x.id != d.id); }
                    drop(s);
                    (self.wake)();
                }
            }
        }
    }
}
fn work_is_big(w: &Work) -> bool { w.a.capacity() + w.b.capacity() > 1 << 20 }
