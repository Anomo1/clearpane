//! libmpv, loaded only when a video is opened. The 100 MB library never costs a photo anything.
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use windows::core::{s, HSTRING};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32};

#[repr(C)]
pub struct Event { pub id: c_int, pub error: c_int, pub userdata: u64, pub data: *mut c_void }
#[repr(C)]
pub struct Property { pub name: *const c_char, pub format: c_int, pub data: *mut c_void }

type H = *mut c_void;
#[repr(C)]
struct EndFile { reason: c_int, error: c_int, entry: i64 }
#[repr(C)]
struct Node { v: u64, format: c_int }
#[repr(C)]
struct NodeList { n: c_int, values: *const Node, keys: *const *const c_char }
/// What the player tells us, in our own words.
#[derive(Debug, PartialEq)]
pub enum Ev { /// number of the file in the player's list
    Start(i64), /// the file is over: its number, and code and text when it could not be played
    End(i64, Option<(i32, String)>), /// the file was a list of other files
    Redirect(i64), /// answer to `load`: which load, and the number the file got
    Entry(u64, i64), /// answer to `ask`
    Text(u64, Option<String>), Loaded, Reconfig, /// the first frame after opening or seeking is there
    Restart, Num(u64, f64), Gone(u64), Reply(u64, bool), Other }
#[repr(C)]
struct Param { kind: c_int, data: *mut c_void }
#[allow(non_snake_case)]
struct Api {
    create: unsafe extern "C" fn() -> H,
    initialize: unsafe extern "C" fn(H) -> c_int,
    terminate: unsafe extern "C" fn(H),
    set_option: unsafe extern "C" fn(H, *const c_char, *const c_char) -> c_int,
    set_prop: unsafe extern "C" fn(H, *const c_char, *const c_char) -> c_int,
    set_async: unsafe extern "C" fn(H, u64, *const c_char, c_int, *mut c_void) -> c_int,
    get_prop: unsafe extern "C" fn(H, *const c_char, c_int, *mut c_void) -> c_int,
    get_async: unsafe extern "C" fn(H, u64, *const c_char, c_int) -> c_int,
    observe: unsafe extern "C" fn(H, u64, *const c_char, c_int) -> c_int,
    command: unsafe extern "C" fn(H, u64, *const *const c_char) -> c_int,
    command_sync: unsafe extern "C" fn(H, *const *const c_char) -> c_int,
    wait: unsafe extern "C" fn(H, f64) -> *mut Event,
    wakeup: unsafe extern "C" fn(H, unsafe extern "C" fn(*mut c_void), *mut c_void),
    free: unsafe extern "C" fn(*mut c_void),
    error: unsafe extern "C" fn(c_int) -> *const c_char,
    r_create: unsafe extern "C" fn(*mut H, H, *const Param) -> c_int,
    r_render: unsafe extern "C" fn(H, *const Param) -> c_int,
    r_update: unsafe extern "C" fn(H) -> u64,
    r_swap: unsafe extern "C" fn(H),
    r_free: unsafe extern "C" fn(H),
}

pub struct Mpv { api: Api, h: H, render: H }
unsafe impl Send for Mpv {}

impl Mpv {
    /// A player without any of mpv's own controls, files or habits. Opened files are untrusted: no scripts, no network, no lists.
    pub fn plain(extra: &[(&str, &str)]) -> Result<Mpv, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut dll = exe.with_file_name("libmpv-2.dll");
        // Tests run one folder deeper.
        if cfg!(test) && !dll.exists() { dll = exe.parent().and_then(|p| p.parent()).map(|p| p.join("libmpv-2.dll")).unwrap_or_default(); }
        let m = Mpv::load(&dll)?;
        // Only real films and songs: a list in disguise could open anything on this computer.
        let kinds = format!("protocol_whitelist=[file],format_whitelist=[{}]", cp_core::clip::FORMATS);
        for (k, v) in [("config", "no"), ("load-scripts", "no"), ("ytdl", "no"), ("input-default-bindings", "no"), ("input-vo-keyboard", "no"), ("osc", "no"), ("osd-level", "0"), ("idle", "yes"), ("terminal", "no"), ("access-references", "no"), ("autocreate-playlist", "no"), ("load-unsafe-playlists", "no"), ("ordered-chapters", "no"), ("demuxer-lavf-o", &kinds), ("media-controls", "no"), ("stop-screensaver", "no")].iter().chain(extra) {
            // Unknown options of a newer or older library are no reason to show nothing.
            if let Err(e) = m.option(k, v) { eprintln!("{e}"); }
        }
        m.init()?;
        Ok(m)
    }
    pub fn load(dll: &std::path::Path) -> Result<Mpv, String> {
        unsafe {
            let m = LoadLibraryExW(&HSTRING::from(dll), None, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|e| format!("libmpv: {e}"))?;
            macro_rules! f { ($n:literal) => { std::mem::transmute(GetProcAddress(m, s!($n)).ok_or(concat!("libmpv lacks ", $n))?) } }
            let api = Api {
                create: f!("mpv_create"), initialize: f!("mpv_initialize"), terminate: f!("mpv_terminate_destroy"), set_option: f!("mpv_set_option_string"),
                set_prop: f!("mpv_set_property_string"), set_async: f!("mpv_set_property_async"), get_prop: f!("mpv_get_property"), get_async: f!("mpv_get_property_async"), observe: f!("mpv_observe_property"),
                command: f!("mpv_command_async"), command_sync: f!("mpv_command"), wait: f!("mpv_wait_event"), wakeup: f!("mpv_set_wakeup_callback"), free: f!("mpv_free"), error: f!("mpv_error_string"),
                r_create: f!("mpv_render_context_create"), r_render: f!("mpv_render_context_render"), r_update: f!("mpv_render_context_update"), r_swap: f!("mpv_render_context_report_swap"), r_free: f!("mpv_render_context_free"),
            };
            let h = (api.create)();
            if h.is_null() { return Err("mpv_create failed".into()); }
            Ok(Mpv { api, h, render: std::ptr::null_mut() })
        }
    }
    fn check(&self, r: c_int, what: &str) -> Result<(), String> {
        if r >= 0 { Ok(()) } else { Err(format!("{what}: {}", unsafe { CStr::from_ptr((self.api.error)(r)) }.to_string_lossy())) }
    }
    pub fn option(&self, k: &str, v: &str) -> Result<(), String> {
        let (a, b) = (CString::new(k).unwrap(), CString::new(v).map_err(|e| e.to_string())?);
        self.check(unsafe { (self.api.set_option)(self.h, a.as_ptr(), b.as_ptr()) }, k)
    }
    pub fn init(&self) -> Result<(), String> { self.check(unsafe { (self.api.initialize)(self.h) }, "initialize") }
    pub fn set(&self, k: &str, v: &str) -> Result<(), String> {
        let (a, b) = (CString::new(k).unwrap(), CString::new(v).map_err(|e| e.to_string())?);
        self.check(unsafe { (self.api.set_prop)(self.h, a.as_ptr(), b.as_ptr()) }, k)
    }
    /// Does not wait for the player.
    pub fn set_soon(&self, k: &str, v: f64) {
        let a = CString::new(k).unwrap();
        let mut v = v;
        unsafe { (self.api.set_async)(self.h, 0, a.as_ptr(), 5, &mut v as *mut f64 as _) };
    }
    pub fn f64(&self, k: &str) -> Option<f64> { let a = CString::new(k).unwrap(); let mut v = 0f64; (unsafe { (self.api.get_prop)(self.h, a.as_ptr(), 5, &mut v as *mut f64 as _) } >= 0).then_some(v) }
    pub fn i64(&self, k: &str) -> Option<i64> { let a = CString::new(k).unwrap(); let mut v = 0i64; (unsafe { (self.api.get_prop)(self.h, a.as_ptr(), 4, &mut v as *mut i64 as _) } >= 0).then_some(v) }
    pub fn str(&self, k: &str) -> Option<String> {
        let a = CString::new(k).unwrap();
        let mut p: *mut c_char = std::ptr::null_mut();
        unsafe {
            if (self.api.get_prop)(self.h, a.as_ptr(), 1, &mut p as *mut _ as _) < 0 || p.is_null() { return None; }
            let s = CStr::from_ptr(p).to_string_lossy().into_owned();
            (self.api.free)(p as _);
            Some(s)
        }
    }
    /// Does not wait. Answers with `Ev::Text(id)`; lists come as JSON.
    pub fn ask(&self, id: u64, k: &str) { let a = CString::new(k).unwrap(); unsafe { (self.api.get_async)(self.h, id, a.as_ptr(), 1) }; }
    /// Does not wait either.
    pub fn put(&self, k: &str, v: &str) { let _ = self.command(&["set", k, v]); }
    /// format: 1 string, 3 flag, 4 int64, 5 double
    pub fn observe(&self, id: u64, k: &str, format: c_int) { let a = CString::new(k).unwrap(); unsafe { (self.api.observe)(self.h, id, a.as_ptr(), format) }; }
    fn args(a: &[&str]) -> Result<Vec<CString>, String> { a.iter().map(|s| CString::new(*s).map_err(|e| e.to_string())).collect() }
    pub fn command(&self, a: &[&str]) -> Result<(), String> {
        let c = Self::args(a)?;
        let mut p: Vec<*const c_char> = c.iter().map(|s| s.as_ptr()).collect();
        p.push(std::ptr::null());
        self.check(unsafe { (self.api.command)(self.h, 0, p.as_ptr()) }, a[0])
    }
    /// Answers with `Ev::Reply(id)`.
    pub fn command_id(&self, id: u64, a: &[&str]) -> Result<(), String> {
        let c = Self::args(a)?;
        let mut p: Vec<*const c_char> = c.iter().map(|s| s.as_ptr()).collect();
        p.push(std::ptr::null());
        self.check(unsafe { (self.api.command)(self.h, id, p.as_ptr()) }, a[0])
    }
    pub fn command_wait(&self, a: &[&str]) -> Result<(), String> {
        let c = Self::args(a)?;
        let mut p: Vec<*const c_char> = c.iter().map(|s| s.as_ptr()).collect();
        p.push(std::ptr::null());
        self.check(unsafe { (self.api.command_sync)(self.h, p.as_ptr()) }, a[0])
    }
    pub fn wakeup(&self, f: unsafe extern "C" fn(*mut c_void), d: *mut c_void) { unsafe { (self.api.wakeup)(self.h, f, d) } }
    /// Next event, waiting at most so many seconds.
    pub fn poll(&mut self, wait: f64) -> Option<Ev> {
        unsafe {
            let e = &*(self.api.wait)(self.h, wait);
            Some(match e.id {
                0 => return None,
                3 => Ev::Text(e.userdata, (e.error >= 0 && !e.data.is_null()).then(|| &*(e.data as *const Property)).filter(|p| p.format == 1 && !p.data.is_null()).map(|p| CStr::from_ptr(*(p.data as *const *const c_char)).to_string_lossy().into_owned())),
                5 => match (e.error >= 0 && !e.data.is_null()).then(|| entry(&*(e.data as *const Node))).flatten() { Some(i) => Ev::Entry(e.userdata, i), None => Ev::Reply(e.userdata, e.error >= 0) },
                6 => Ev::Start(if e.data.is_null() { 0 } else { *(e.data as *const i64) }),
                7 if !e.data.is_null() => { let f = &*(e.data as *const EndFile); match f.reason { 4 => Ev::End(f.entry, Some((f.error, CStr::from_ptr((self.api.error)(f.error)).to_string_lossy().into_owned()))), 5 => Ev::Redirect(f.entry), _ => Ev::End(f.entry, None) } }
                8 => Ev::Loaded,
                17 => Ev::Reconfig,
                21 => Ev::Restart,
                22 if !e.data.is_null() => {
                    let p = &*(e.data as *const Property);
                    match p.format { 3 => Ev::Num(e.userdata, *(p.data as *const c_int) as f64), 4 => Ev::Num(e.userdata, *(p.data as *const i64) as f64), 5 => Ev::Num(e.userdata, *(p.data as *const f64)), _ => Ev::Gone(e.userdata) }
                }
                _ => Ev::Other,
            })
        }
    }
    /// For players made with vo=libmpv: draw into memory instead of a window.
    pub fn start_render(&mut self) -> Result<(), String> {
        let api = CString::new("sw").unwrap();
        let mut adv = 1 as c_int;
        let p = [Param { kind: 1, data: api.as_ptr() as _ }, Param { kind: 10, data: &mut adv as *mut c_int as _ }, Param { kind: 0, data: std::ptr::null_mut() }];
        let mut r = std::ptr::null_mut();
        self.check(unsafe { (self.api.r_create)(&mut r, self.h, p.as_ptr()) }, "render")?;
        self.render = r;
        Ok(())
    }
    pub fn has_frame(&self) -> bool { !self.render.is_null() && unsafe { (self.api.r_update)(self.render) } & 1 != 0 }
    /// The current frame, RGBA, scaled to fit.
    pub fn draw(&self, w: usize, h: usize) -> Result<Vec<u8>, String> {
        // The library wants rows that start at multiples of 64 bytes.
        let stride = (w * 4).next_multiple_of(64);
        let mut v = vec![0u8; stride * h + 64];
        let at = v.as_ptr().align_offset(64);
        let (mut size, f, mut st, mut block) = ([w as c_int, h as c_int], CString::new("rgb0").unwrap(), stride, 0 as c_int);
        let p = [Param { kind: 17, data: size.as_mut_ptr() as _ }, Param { kind: 18, data: f.as_ptr() as _ }, Param { kind: 19, data: &mut st as *mut usize as _ }, Param { kind: 20, data: unsafe { v.as_mut_ptr().add(at) } as _ }, Param { kind: 12, data: &mut block as *mut c_int as _ }, Param { kind: 0, data: std::ptr::null_mut() }];
        self.check(unsafe { (self.api.r_render)(self.render, p.as_ptr()) }, "render")?;
        // Otherwise the player waits a fifth of a second for it.
        unsafe { (self.api.r_swap)(self.render) };
        let mut o = Vec::with_capacity(w * h * 4);
        for y in 0..h { for p in v[at + y * stride..][..w * 4].chunks_exact(4) { o.extend([p[0], p[1], p[2], 255]); } }
        Ok(o)
    }
}
/// The answer to a load is a small map with the number of the new file in it.
unsafe fn entry(n: &Node) -> Option<i64> {
    if n.format != 8 || n.v == 0 { return None; }
    let l = &*(n.v as *const NodeList);
    (0..l.n.max(0) as usize).find(|i| CStr::from_ptr(*l.keys.add(*i)).to_bytes() == b"playlist_entry_id").map(|i| &*l.values.add(i)).filter(|v| v.format == 4).map(|v| v.v as i64)
}
impl Drop for Mpv { fn drop(&mut self) { unsafe { if !self.render.is_null() { (self.api.r_free)(self.render) } (self.api.terminate)(self.h) } } }
/// A row of JPEGs without a container looks like a single photo. Its name says that it is a film.
pub fn told(p: &std::path::Path) -> &'static str { if matches!(cp_core::decode::ext_of(p).as_str(), "mjpeg" | "mjpg" | "mjp") { "demuxer-lavf-format=mjpeg," } else { "" } }
