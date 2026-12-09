//! Helpers for sound and video that run beside the player: the shape of a sound, small pictures for the timeline, cover art.
use crate::mpv::{Ev, Mpv};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::*;

pub const RATE: usize = 44100;
/// samples behind one value of the finest level
pub const STEP: usize = 128;

/// Lowest and highest value per step, and every level four times coarser than the one before.
#[derive(Default)]
pub struct Wave { pub levels: Vec<Vec<[i16; 2]>>, pub samples: usize, pub done: bool }
impl Wave {
    fn add(&mut self, p: [i16; 2]) {
        if self.levels.is_empty() { self.levels.push(vec![]); }
        self.levels[0].push(p);
        let mut l = 0;
        while self.levels[l].len().is_multiple_of(4) {
            let n = self.levels[l].len();
            let m = self.levels[l][n - 4..].iter().fold([i16::MAX, i16::MIN], |a, b| [a[0].min(b[0]), a[1].max(b[1])]);
            if l + 1 == self.levels.len() { self.levels.push(vec![]); }
            self.levels[l + 1].push(m);
            l += 1;
        }
    }
    /// Lowest and highest value between two samples.
    pub fn range(&self, a: f64, b: f64) -> Option<[i16; 2]> {
        let mut l = 0;
        let mut k = STEP as f64;
        while l + 1 < self.levels.len() && k * 4.0 <= (b - a) { l += 1; k *= 4.0; }
        // The last values of a coarse level are only there when it is full, so ask the finer ones for the end.
        loop {
            let v = self.levels.get(l)?;
            let (i, j) = ((a.max(0.0) / k) as usize, (b / k).ceil().max(0.0) as usize);
            if j <= v.len() || l == 0 {
                let j = j.max(i + 1).min(v.len());
                if i >= j { return None; }
                return Some(v[i..j].iter().fold([i16::MAX, i16::MIN], |a, b| [a[0].min(b[0]), a[1].max(b[1])]));
            }
            l -= 1;
            k /= 4.0;
        }
    }
}

/// Decodes the sound as fast as possible. `got` receives 44.1 kHz mono values and says whether to go on.
/// The player writes into a pipe of ours, so nothing ever touches the disk.
pub fn decode(file: &Path, from: f64, secs: Option<f64>, stop: &AtomicBool, mut got: impl FnMut(&[i16]) -> bool) -> Result<(), String> {
    static N: AtomicU64 = AtomicU64::new(0);
    let name = format!(r"\\.\pipe\clearpane-wave-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
    let h = unsafe { CreateNamedPipeW(&HSTRING::from(&name), PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_TYPE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 0, 1 << 20, 0, None) };
    if h == INVALID_HANDLE_VALUE { return Err("pipe".into()); }
    struct Close(HANDLE);
    impl Drop for Close { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.0); } } }
    let _h = Close(h);
    let (start, len) = (format!("{from:.6}"), secs.map(|s| format!("{s:.6}")));
    let mut o = vec![("vid", "no"), ("sid", "no"), ("vo", "null"), ("ao", "pcm"), ("ao-pcm-file", name.as_str()), ("ao-pcm-waveheader", "no"), ("audio-format", "s16"), ("audio-channels", "mono"), ("audio-samplerate", "44100"), ("gapless-audio", "no"), ("hr-seek", "yes"), ("cover-art-auto", "no"), ("sub-auto", "no")];
    if from > 0.0 { o.push(("start", &start)); }
    if let Some(l) = &len { o.push(("length", l)); }
    let mut m = Mpv::plain(&o)?;
    m.command(&["loadfile", &file.to_string_lossy()])?;
    let mut buf = vec![0u8; 1 << 18];
    let mut odd: Vec<u8> = vec![];
    let (mut any, mut over, mut quiet) = (false, false, Instant::now());
    loop {
        if stop.load(Ordering::Relaxed) { return Err("stopped".into()); }
        while let Some(e) = m.poll(0.0) { match e { Ev::End(_, Some(e)) => return Err(e.1), Ev::End(_, None) | Ev::Redirect(_) => over = true, _ => {} } }
        let mut n = 0;
        let r = unsafe { let _ = ConnectNamedPipe(h, None); ReadFile(h, Some(&mut buf), Some(&mut n), None) };
        if r.is_ok() && n > 0 {
            any = true;
            quiet = Instant::now();
            odd.extend_from_slice(&buf[..n as usize]);
            let k = odd.len() / 2 * 2;
            let v: Vec<i16> = odd[..k].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
            odd.drain(..k);
            if !got(&v) { return Ok(()); }
            continue;
        }
        // The writer is gone and the pipe is empty: that was everything.
        if any && unsafe { GetLastError() } == ERROR_BROKEN_PIPE || over && quiet.elapsed() > Duration::from_millis(300) { return if any { Ok(()) } else { Err("no sound".into()) }; }
        if quiet.elapsed() > Duration::from_secs(60) { return Err("the file does not answer".into()); }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Reads the whole sound in the background. `tell` is called now and then while it grows and once at the end.
pub fn start(file: PathBuf, stop: Arc<AtomicBool>, tell: impl Fn() + Send + 'static) -> Arc<Mutex<Wave>> {
    let w = Arc::new(Mutex::new(Wave::default()));
    let out = w.clone();
    std::thread::Builder::new().name("wave".into()).spawn(move || {
        let (mut part, mut n, mut last) = ([i16::MAX, i16::MIN], 0, Instant::now());
        let _ = decode(&file, 0.0, None, &stop, |v| {
            let mut w = out.lock().unwrap();
            for &s in v { part = [part[0].min(s), part[1].max(s)]; n += 1; if n == STEP { w.add(part); part = [i16::MAX, i16::MIN]; n = 0; } }
            w.samples += v.len();
            drop(w);
            if last.elapsed() > Duration::from_millis(60) { last = Instant::now(); tell(); }
            true
        });
        let mut w = out.lock().unwrap();
        if n > 0 { w.add(part); }
        w.done = true;
        drop(w);
        tell();
    }).expect("thread");
    w
}
/// Exact samples of a short part, for looking very closely.
pub fn detail(file: PathBuf, from: usize, n: usize, got: impl FnOnce(Vec<i16>) + Send + 'static) {
    std::thread::Builder::new().name("samples".into()).spawn(move || {
        let mut v = Vec::with_capacity(n);
        let _ = decode(&file, from as f64 / RATE as f64, Some(n as f64 / RATE as f64 + 0.05), &AtomicBool::new(false), |s| { v.extend_from_slice(s); v.len() < n });
        v.truncate(n);
        got(v);
    }).ok();
}

// ---------------------------------------------------------------- small pictures

pub enum Ask { /// file, box the pictures must fit in, slow drive
    Open(PathBuf, usize, usize), /// show the place in seconds, remembered under this number
    At(u32, f64) }
pub struct Small { pub file: PathBuf, /// u32::MAX = cover art
    pub n: u32, pub px: Vec<u8>, pub w: usize, pub h: usize }
pub struct Thumbs { tx: Sender<Ask>, pub quit: Arc<AtomicBool> }
impl Drop for Thumbs { fn drop(&mut self) { self.quit.store(true, Ordering::Relaxed); } }
impl Thumbs {
    pub fn new(got: impl Fn(Small) + Send + 'static) -> Thumbs {
        let (tx, rx) = channel();
        let quit = Arc::new(AtomicBool::new(false));
        let q = quit.clone();
        std::thread::Builder::new().name("thumbs".into()).spawn(move || { if let Err(e) = work(rx, &q, got) { eprintln!("small pictures: {e}"); } }).expect("thread");
        Thumbs { tx, quit }
    }
    pub fn ask(&self, a: Ask) { let _ = self.tx.send(a); }
}
fn work(rx: Receiver<Ask>, quit: &AtomicBool, got: impl Fn(Small)) -> Result<(), String> {
    let mut m = Mpv::plain(&[("vo", "libmpv"), ("aid", "no"), ("sid", "no"), ("hwdec", "no"), ("pause", "yes"), ("hr-seek", "no"), ("keep-open", "yes"), ("audio-display", "embedded-first"), ("vd-lavc-threads", "2"), ("video-timing-offset", "0"), ("vd-lavc-skiploopfilter", "nonref"), ("demuxer-readahead-secs", "0"), ("sub-auto", "no"), ("sws-scaler", "bilinear"), ("sws-fast", "yes")])?;
    m.start_render()?;
    let mut now: Option<(PathBuf, usize, usize)> = None;
    let mut todo: Vec<(u32, f64)> = vec![];
    // Waits for the frame of the last command.
    let frame = |m: &mut Mpv, rx_waits: &dyn Fn() -> bool| -> Result<bool, String> {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(8) && !quit.load(Ordering::Relaxed) && !rx_waits() {
            // Fetch a frame as soon as it is there: the player waits for that.
            if m.has_frame() { return Ok(true); }
            if let Some(Ev::End(_, Some(e))) = m.poll(0.002) { return Err(e.1); }
        }
        Ok(false)
    };
    // Asking the player anything before the frame is fetched takes a fifth of a second, so the size is asked once per file.
    let mut size = (0usize, 0usize, 1u8);
    let measure = |m: &Mpv, now: &(PathBuf, usize, usize)| {
        let (w, h) = (m.i64("dwidth").unwrap_or(0) as f64, m.i64("dheight").unwrap_or(0) as f64);
        if w < 1.0 || h < 1.0 { return (0, 0, 1); }
        // Phones store upright films lying down. This way of drawing does not turn them, so we do.
        let o = match m.i64("video-dec-params/rotate").unwrap_or(0) { 90 => 6, 180 => 3, 270 => 8, _ => 1u8 };
        let (bw, bh) = if o >= 5 { (now.2, now.1) } else { (now.1, now.2) };
        let k = (bw as f64 / w).min(bh as f64 / h);
        (((w * k) as usize).max(2), ((h * k) as usize).max(2), o)
    };
    let shot = |m: &Mpv, n: u32, file: &Path, (w, h, o): (usize, usize, u8)| if w > 0 { if let Ok(px) = m.draw(w, h) { let (px, w, h) = cp_core::orient::apply(&px, w, h, o); got(Small { file: file.into(), n, px, w, h }); } };
    loop {
        if quit.load(Ordering::Relaxed) { return Ok(()); }
        let next = if todo.is_empty() { match rx.recv_timeout(Duration::from_millis(200)) { Ok(a) => Some(a), Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None, Err(_) => return Ok(()) } } else { rx.try_recv().ok() };
        match next {
            Some(Ask::Open(p, w, h)) => {
                todo.clear();
                while m.poll(0.0).is_some() {}
                m.command(&["loadfile", &p.to_string_lossy(), "replace", "-1", &format!("{}pause=yes", crate::mpv::told(&p))])?;
                now = Some((p, w, h));
                match frame(&mut m, &|| false) { Ok(true) => { let c = now.as_ref().unwrap(); size = measure(&m, c); shot(&m, u32::MAX, &c.0, size); } _ => now = None }
                continue;
            }
            // The newest wish first: that is where the pointer is.
            Some(Ask::At(n, t)) => { todo.retain(|x| x.0 != n); todo.push((n, t)); continue; }
            None => {}
        }
        let (Some((n, t)), Some(cur)) = (todo.pop(), now.clone()) else { continue };
        while m.poll(0.0).is_some() {}
        let _ = m.command(&["seek", &format!("{t:.3}"), "absolute+keyframes"]);
        if let Ok(true) = frame(&mut m, &|| false) { shot(&m, n, &cur.0, size); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// With the real player and the files tools/test_media.py makes.
    #[test]
    fn small_pictures() {
        let f = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/video/d long.mp4");
        if !f.exists() { return; }
        let (tx, rx) = channel();
        let t = Thumbs::new(move |s| { let _ = tx.send((s.n, s.w, s.h, s.px.len(), s.px.chunks(4).filter(|p| p[0] > 200 && p[1] < 80).count())); });
        t.ask(Ask::Open(f, 200, 140));
        println!("{:?}", rx.recv_timeout(Duration::from_secs(5)));
        for i in 0..5 { let s = Instant::now(); t.ask(Ask::At(i, 60.0 * i as f64 + 3.0)); let r = rx.recv_timeout(Duration::from_secs(5)).unwrap(); println!("{r:?} {:?}", s.elapsed()); assert!(s.elapsed().as_millis() < 120, "{:?}", s.elapsed()); assert!(r.0 == i && (r.1, r.2) == (200, 112)); }
    }
    #[test]
    fn every_level_tells_the_same() {
        let mut w = Wave::default();
        let v: Vec<[i16; 2]> = (0..1001).map(|i| [-((i * 37 % 501) as i16), (i * 53 % 499) as i16]).collect();
        for p in &v { w.add(*p); }
        for (a, b) in [(0usize, 1001usize), (3, 4), (17, 900), (990, 1001), (500, 516)] {
            let r = w.range((a * STEP) as f64, (b * STEP) as f64).unwrap();
            let e = v[a..b].iter().fold([i16::MAX, i16::MIN], |x, y| [x[0].min(y[0]), x[1].max(y[1])]);
            assert!(r[0] <= e[0] && r[1] >= e[1], "{a}-{b}: {r:?} {e:?}");
            if a % 16 == 0 && b - a < 20 { assert_eq!(r, e); }
        }
        assert_eq!(w.range(1e9, 2e9), None);
    }
}
