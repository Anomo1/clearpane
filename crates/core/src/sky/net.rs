//! Asking the catalogues over HTTPS (WinHTTP: Windows' own certificates and proxy settings), with mirrors and a small disk cache.
use super::cat::{Ask, Row};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::*;

struct H(*mut core::ffi::c_void);
impl Drop for H { fn drop(&mut self) { if !self.0.is_null() { unsafe { let _ = WinHttpCloseHandle(self.0); } } } }
/// WinHTTP's own errors have no text in Windows' message table.
fn why(e: &windows::core::Error) -> String {
    match e.code().0 as u32 & 0xFFFF { 12002 => "timed out".into(), 12007 => "name not found".into(), 12029 | 12030 => "connection failed".into(), 12175 => "certificate problem".into(), c => { let m = e.message().trim().to_string(); if m.is_empty() { format!("WinHTTP error {c}") } else { m } } }
}
fn ok(p: *mut core::ffi::c_void, what: &str) -> Result<H, String> { if p.is_null() { Err(format!("{what} failed ({})", windows::core::Error::from_thread().message())) } else { Ok(H(p)) } }

const MAX: usize = 8 << 20;

/// GET an https address. Ok((status, body)).
pub fn get(url: &str, timeout: Duration) -> Result<(u32, String), String> {
    let rest = url.strip_prefix("https://").ok_or("only https addresses")?;
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let path = if path.is_empty() { "/" } else { path };
    let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
    unsafe {
        let s = ok(WinHttpOpen(&HSTRING::from(format!("Clearpane/{}", env!("CARGO_PKG_VERSION"))), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0), "Starting the connection")?;
        let _ = WinHttpSetTimeouts(s.0, ms, ms, ms, ms);
        let c = ok(WinHttpConnect(s.0, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0), host)?;
        let r = ok(WinHttpOpenRequest(c.0, &HSTRING::from("GET"), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE), host)?;
        WinHttpSendRequest(r.0, None, None, 0, 0, 0).map_err(|e| format!("{host} could not be reached ({})", why(&e)))?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).map_err(|e| format!("{host} did not answer ({})", why(&e)))?;
        let (mut status, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut status as *mut u32 as _), &mut n, std::ptr::null_mut()).map_err(|e| e.message())?;
        let mut body = vec![];
        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(r.0, &mut avail).map_err(|e| format!("{host} stopped answering ({})", why(&e)))?;
            if avail == 0 { break; }
            let at = body.len();
            body.resize(at + avail as usize, 0);
            let mut got = 0u32;
            WinHttpReadData(r.0, body[at..].as_mut_ptr() as _, avail, &mut got).map_err(|e| e.message())?;
            body.truncate(at + got as usize);
            if body.len() > MAX { return Err(format!("{host} sent too much")); }
            if got == 0 { break; }
        }
        // NED answers in Latin-1.
        let text = String::from_utf8(body).unwrap_or_else(|e| e.into_bytes().iter().map(|b| *b as char).collect());
        Ok((status, text))
    }
}

/// Where answers are kept, and for how long.
pub struct Cache { pub dir: PathBuf, pub days: u64, pub max: u64 }
impl Cache {
    fn file(&self, a: Ask, ra: f64, de: f64) -> PathBuf { self.dir.join(format!("{}_{ra:.5}_{de:+.5}.txt", a.key())) }
    fn get(&self, a: Ask, ra: f64, de: f64) -> Option<String> {
        let p = self.file(a, ra, de);
        let age = std::fs::metadata(&p).ok()?.modified().ok()?.elapsed().unwrap_or_default();
        (age < Duration::from_secs(self.days * 86400)).then(|| std::fs::read_to_string(p).ok()).flatten()
    }
    fn put(&self, a: Ask, ra: f64, de: f64, t: &str) {
        let _ = std::fs::create_dir_all(&self.dir);
        let (p, n) = (self.file(a, ra, de), self.file(a, ra, de).with_extension("new"));
        if std::fs::write(&n, t).is_ok() { let _ = std::fs::rename(&n, &p); }
        self.trim();
    }
    /// Oldest answers go first when the folder grows past its limit.
    fn trim(&self) {
        let Ok(rd) = std::fs::read_dir(&self.dir) else { return };
        let mut v: Vec<(SystemTime, u64, PathBuf)> = rd.flatten().filter_map(|e| { let m = e.metadata().ok()?; Some((m.modified().ok()?, m.len(), e.path())) }).collect();
        let mut total: u64 = v.iter().map(|x| x.1).sum();
        v.sort();
        for (_, len, p) in v { if total <= self.max { break; } if std::fs::remove_file(&p).is_ok() { total -= len; } }
    }
}

/// What one catalogue said, and whether it came from the cache.
pub struct Got { pub rows: Result<Vec<Row>, String>, pub cached: bool, pub from: String }

/// Asks one catalogue: the cache first, then each address in turn. NED gets a second try when it is busy.
pub fn fetch(a: Ask, ra: f64, de: f64, cache: Option<&Cache>, timeout: Duration) -> Got {
    if let Some(t) = cache.and_then(|c| c.get(a, ra, de)) { if let Ok(rows) = a.parse(&t) { return Got { rows: Ok(rows), cached: true, from: "cache".into() }; } }
    let mut last = String::new();
    // NED is often busy for a few seconds (503): after both of its addresses failed, try them once more.
    for round in 0..if a == Ask::Ned { 2 } else { 1 } {
        if round > 0 { std::thread::sleep(Duration::from_millis(1500)); }
        for url in a.urls(ra, de) {
            let host = url[8..].split('/').next().unwrap_or("").to_string();
            match get(&url, timeout) {
                Ok((200, t)) => match a.parse(&t) {
                    Ok(rows) => { if let Some(c) = cache { c.put(a, ra, de, &t); } return Got { rows: Ok(rows), cached: false, from: host }; }
                    Err(e) => last = e,
                },
                Ok((s, _)) => last = format!("{host} answered with error {s}"),
                Err(e) => last = e,
            }
        }
    }
    Got { rows: Err(last), cached: false, from: String::new() }
}

pub fn default_cache(data: &Path) -> Cache { Cache { dir: data.join("sky"), days: 30, max: 20 << 20 } }
