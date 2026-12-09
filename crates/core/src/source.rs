//! Positioned, thread-safe reading of untrusted files.
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub trait Source: Send + Sync {
    fn len(&self) -> u64;
    /// Fills as much of `buf` as exists at `off`; returns the number of bytes read.
    fn read_at(&self, off: u64, buf: &mut [u8]) -> io::Result<usize>;
    fn is_empty(&self) -> bool { self.len() == 0 }
    fn read_vec(&self, off: u64, len: usize) -> io::Result<Vec<u8>> {
        let len = len.min(self.len().saturating_sub(off) as usize);
        let mut v = vec![0u8; len];
        let n = self.read_at(off, &mut v)?;
        v.truncate(n);
        Ok(v)
    }
}

/// How much was read of a file, for people who wait for it.
#[derive(Default)]
pub struct Reading { pub done: AtomicU64, pub total: AtomicU64 }
type Reads = Mutex<Vec<(PathBuf, Arc<Reading>)>>;
static READS: Reads = Mutex::new(vec![]);
thread_local! { static NOW: std::cell::RefCell<Option<Arc<Reading>>> = const { std::cell::RefCell::new(None) }; }
/// From here on everything this thread opens counts for `p`, also when other threads read it later.
pub fn begin(p: &Path) {
    let r = Arc::new(Reading::default());
    let mut v = READS.lock().unwrap_or_else(|e| e.into_inner());
    v.retain(|x| x.0 != p);
    if v.len() >= 24 { v.remove(0); }
    v.push((p.into(), r.clone()));
    NOW.with(|n| *n.borrow_mut() = Some(r));
}
pub fn end() { NOW.with(|n| *n.borrow_mut() = None); }
/// Bytes read and the length of the file. Parts that were read twice count twice.
pub fn state(p: &Path) -> Option<(u64, u64)> { READS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|x| x.0 == p).map(|x| (x.1.done.load(Ordering::Relaxed), x.1.total.load(Ordering::Relaxed))) }

pub struct FileSource { f: std::fs::File, len: u64, count: Option<Arc<Reading>> }

impl FileSource {
    pub fn open(p: &Path) -> io::Result<Self> {
        use std::os::windows::fs::OpenOptionsExt;
        // Share everything: viewing a file must never stop another app from renaming or deleting it.
        let f = std::fs::OpenOptions::new().read(true).share_mode(7).open(p)?;
        let len = f.metadata()?.len();
        let count = NOW.with(|n| n.borrow().clone());
        if let Some(c) = &count { c.total.store(len, Ordering::Relaxed); }
        Ok(Self { f, len, count })
    }
}

/// Tests can ask for a slow drive: so many megabytes a second for all reading together, and seconds for every jump.
fn brake(off: u64, n: usize) {
    static SLOW: std::sync::OnceLock<Option<(f64, f64)>> = std::sync::OnceLock::new();
    static FREE: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    static ENDS: Mutex<Vec<u64>> = Mutex::new(vec![]);
    let Some((v, jump)) = SLOW.get_or_init(|| { let s = std::env::var("CLEARPANE_BRAKE").ok()?; let (a, b) = s.split_once(',').unwrap_or((&s, "0")); Some((a.parse().ok()?, b.parse().ok()?)) }) else { return };
    // Reading on where someone stopped is no jump.
    let far = { let mut e = ENDS.lock().unwrap(); let k = e.iter().position(|x| off >= *x && off < *x + 100_000); if let Some(k) = k { e.remove(k); } e.push(off + n as u64); if e.len() > 32 { e.remove(0); } k.is_none() };
    let now = std::time::Instant::now();
    let t = { let mut f = FREE.lock().unwrap(); let t = f.map_or(now, |f| f.max(now)) + std::time::Duration::from_secs_f64(n as f64 / v / 1e6 + if far { *jump } else { 0.0 }); *f = Some(t); t };
    std::thread::sleep(t - now);
}

impl Source for FileSource {
    fn len(&self) -> u64 { self.len }
    fn read_at(&self, off: u64, buf: &mut [u8]) -> io::Result<usize> {
        use std::os::windows::fs::FileExt;
        let mut done = 0;
        while done < buf.len() {
            // In pieces, so that a slow drive can be watched at work.
            let end = (done + (2 << 20)).min(buf.len());
            match self.f.seek_read(&mut buf[done..end], off + done as u64) {
                Ok(0) => break,
                Ok(n) => { brake(off + done as u64, n); done += n; if let Some(c) = &self.count { c.done.fetch_add(n as u64, Ordering::Relaxed); } }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(done)
    }
}

pub struct MemSource(pub std::sync::Arc<Vec<u8>>);
impl Source for MemSource {
    fn len(&self) -> u64 { self.0.len() as u64 }
    fn read_at(&self, off: u64, buf: &mut [u8]) -> io::Result<usize> {
        if off >= self.len() { return Ok(0); }
        let s = &self.0[off as usize..];
        let n = s.len().min(buf.len());
        buf[..n].copy_from_slice(&s[..n]);
        Ok(n)
    }
}
