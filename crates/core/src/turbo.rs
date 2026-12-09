//! Minimal binding to libjpeg-turbo 3 (TurboJPEG API), used for progressive files, encoding and lossless turns.
use std::ffi::{c_char, c_int, c_uchar, c_void, CStr};

#[repr(C)]
struct Region { x: c_int, y: c_int, w: c_int, h: c_int }
#[repr(C)]
struct Transform { r: Region, op: c_int, options: c_int, data: *mut c_void, filter: *mut c_void }

extern "C" {
    fn tj3Init(t: c_int) -> *mut c_void;
    fn tj3Destroy(h: *mut c_void);
    fn tj3Free(p: *mut c_void);
    fn tj3Set(h: *mut c_void, param: c_int, v: c_int) -> c_int;
    fn tj3Get(h: *mut c_void, param: c_int) -> c_int;
    fn tj3GetErrorStr(h: *mut c_void) -> *const c_char;
    fn tj3GetErrorCode(h: *mut c_void) -> c_int;
    fn tj3DecompressHeader(h: *mut c_void, b: *const c_uchar, n: usize) -> c_int;
    fn tj3Decompress8(h: *mut c_void, b: *const c_uchar, n: usize, d: *mut c_uchar, pitch: c_int, pf: c_int) -> c_int;
    fn tj3Compress8(h: *mut c_void, s: *const c_uchar, w: c_int, pitch: c_int, hh: c_int, pf: c_int, b: *mut *mut c_uchar, n: *mut usize) -> c_int;
    fn tj3Transform(h: *mut c_void, b: *const c_uchar, n: usize, cnt: c_int, d: *mut *mut c_uchar, dn: *mut usize, t: *const Transform) -> c_int;
    fn tj3SetICCProfile(h: *mut c_void, b: *const c_uchar, n: usize) -> c_int;
}
const COMPRESS: c_int = 0;
const DECOMPRESS: c_int = 1;
const TRANSFORM: c_int = 2;
const P_QUALITY: c_int = 3;
const P_SUBSAMP: c_int = 4;
const P_WIDTH: c_int = 5;
const P_HEIGHT: c_int = 6;
const P_OPTIMIZE: c_int = 11;
const P_RESTARTROWS: c_int = 19;
const P_SCANLIMIT: c_int = 13;
const RGBA: c_int = 7;

struct H(*mut c_void);
impl H {
    fn new(t: c_int) -> Result<H, String> { let h = unsafe { tj3Init(t) }; if h.is_null() { Err("turbojpeg init".into()) } else { Ok(H(h)) } }
    fn err(&self) -> String { unsafe { CStr::from_ptr(tj3GetErrorStr(self.0)).to_string_lossy().into_owned() } }
}
impl Drop for H { fn drop(&mut self) { unsafe { tj3Destroy(self.0) } } }

pub struct Decoded { pub w: usize, pub h: usize, pub rgba: Vec<u8>, pub damaged: bool }

pub fn decode(data: &[u8], max_pixels: u64) -> Result<Decoded, String> {
    let h = H::new(DECOMPRESS)?;
    unsafe {
        tj3Set(h.0, P_SCANLIMIT, 500);
        if tj3DecompressHeader(h.0, data.as_ptr(), data.len()) != 0 && tj3GetErrorCode(h.0) != 0 { return Err(h.err()); }
        let (w, hh) = (tj3Get(h.0, P_WIDTH), tj3Get(h.0, P_HEIGHT));
        if w <= 0 || hh <= 0 || w as u64 * hh as u64 > max_pixels { return Err("image too large for this decoder".into()); }
        let mut v = vec![0u8; w as usize * hh as usize * 4];
        let r = tj3Decompress8(h.0, data.as_ptr(), data.len(), v.as_mut_ptr(), 0, RGBA);
        if r != 0 && tj3GetErrorCode(h.0) != 0 { return Err(h.err()); }
        Ok(Decoded { w: w as usize, h: hh as usize, rgba: v, damaged: r != 0 })
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sub { S444 = 0, S422 = 1, S420 = 2, Gray = 3, S440 = 4 }

pub struct EncOpts<'a> { pub quality: i32, pub sub: Sub, pub optimize: bool, pub restart_rows: i32, pub icc: Option<&'a [u8]> }

pub fn encode(rgba: &[u8], w: usize, h: usize, stride: usize, o: &EncOpts) -> Result<Vec<u8>, String> {
    assert!(h > 0 && stride >= w * 4 && rgba.len() >= stride * (h - 1) + w * 4);
    let t = H::new(COMPRESS)?;
    unsafe {
        tj3Set(t.0, P_QUALITY, o.quality);
        tj3Set(t.0, P_SUBSAMP, o.sub as i32);
        tj3Set(t.0, P_OPTIMIZE, o.optimize as i32);
        if o.restart_rows > 0 { tj3Set(t.0, P_RESTARTROWS, o.restart_rows); }
        if let Some(i) = o.icc { tj3SetICCProfile(t.0, i.as_ptr(), i.len()); }
        let mut p: *mut u8 = std::ptr::null_mut();
        let mut n = 0usize;
        let r = tj3Compress8(t.0, rgba.as_ptr(), w as i32, stride as i32, h as i32, RGBA, &mut p, &mut n);
        let out = if r == 0 && !p.is_null() { Ok(std::slice::from_raw_parts(p, n).to_vec()) } else { Err(t.err()) };
        tj3Free(p as _);
        out
    }
}

/// The same picture data as a baseline file with a marker after every row of blocks. True when something in it was damaged.
pub fn to_baseline(data: &[u8]) -> Result<(Vec<u8>, bool), String> {
    let t = H::new(TRANSFORM)?;
    let tr = Transform { r: Region { x: 0, y: 0, w: 0, h: 0 }, op: 0, options: 64, data: std::ptr::null_mut(), filter: std::ptr::null_mut() };
    unsafe {
        tj3Set(t.0, P_SCANLIMIT, 500);
        tj3Set(t.0, P_RESTARTROWS, 1);
        let mut p: *mut u8 = std::ptr::null_mut();
        let mut n = 0usize;
        let r = tj3Transform(t.0, data.as_ptr(), data.len(), 1, &mut p, &mut n, &tr);
        let ok = !p.is_null() && n > 0 && (r == 0 || tj3GetErrorCode(t.0) == 0);
        let out = if ok { Ok((std::slice::from_raw_parts(p, n).to_vec(), r != 0)) } else { Err(t.err()) };
        tj3Free(p as _);
        out
    }
}

/// Lossless turn. `op`: 3 = transpose, 4 = transverse, 5 = 90 right, 6 = 180, 7 = 270, 1 = flip h, 2 = flip v.
/// Fails ("perfect") when the size is not a multiple of the block size.
pub fn transform_lossless(data: &[u8], op: i32) -> Result<Vec<u8>, String> {
    let t = H::new(TRANSFORM)?;
    let tr = Transform { r: Region { x: 0, y: 0, w: 0, h: 0 }, op, options: 1, data: std::ptr::null_mut(), filter: std::ptr::null_mut() };
    unsafe {
        let mut p: *mut u8 = std::ptr::null_mut();
        let mut n = 0usize;
        let r = tj3Transform(t.0, data.as_ptr(), data.len(), 1, &mut p, &mut n, &tr);
        let out = if r == 0 && !p.is_null() { Ok(std::slice::from_raw_parts(p, n).to_vec()) } else { Err(t.err()) };
        tj3Free(p as _);
        out
    }
}
