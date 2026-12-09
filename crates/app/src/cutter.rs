//! Runs ffmpeg beside us. A broken film can crash only that process, and it never outlives ours.
use cp_core::clip::{self, Enc, Facts, Loud, Out, Plan};
use cp_core::recipe::Recipe;
use std::io::{BufRead, BufReader, Read};
use std::os::windows::{io::AsRawHandle, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::*;

type Result<T> = std::result::Result<T, String>;
pub const STOPPED: &str = "stopped";
/// No window, and everything else on the computer goes first.
const FLAGS: u32 = 0x0800_0000 | 0x0000_4000;

fn program() -> Result<PathBuf> { let p = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("ffmpeg.exe"); if p.exists() { Ok(p) } else { Err("ffmpeg.exe is missing. Please install Clearpane again.".into()) } }
/// When our process ends, however that happens, Windows ends everything in here.
fn tie(c: &Child) {
    struct J(HANDLE);
    unsafe impl Send for J {}
    unsafe impl Sync for J {}
    static JOB: OnceLock<Option<J>> = OnceLock::new();
    let j = JOB.get_or_init(|| unsafe {
        let j = CreateJobObjectW(None, None).ok()?;
        let mut i = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        i.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(j, JobObjectExtendedLimitInformation, &i as *const _ as _, size_of_val(&i) as u32).ok()?;
        Some(J(j))
    });
    if let Some(j) = j { unsafe { let _ = AssignProcessToJobObject(j.0, HANDLE(c.as_raw_handle())); } }
}
/// Runs it to the end. `tell` gets the seconds that are done. Returns what it wrote: normal output and the last words.
pub fn run(args: &[String], dir: &Path, stop: &AtomicBool, tell: &dyn Fn(f64)) -> Result<(String, String)> {
    let quiet = args.iter().any(|a| a == "framecrc");
    let mut c = Command::new(program()?);
    c.args(["-hide_banner", "-nostdin", "-y", "-nostats", "-loglevel"]).arg(if quiet { "error" } else { "info" });
    if !quiet { c.args(["-progress", "pipe:1", "-stats_period", "0.2"]); }
    c.args(args).current_dir(dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(FLAGS);
    let mut p = c.spawn().map_err(|e| format!("ffmpeg does not start: {e}"))?;
    tie(&p);
    let (o, e) = (p.stdout.take().unwrap(), p.stderr.take().unwrap());
    let last = Arc::new(Mutex::new(Vec::<u8>::new()));
    let l = last.clone();
    // Read all the time, otherwise it waits for us.
    let words = std::thread::spawn(move || { let mut e = e; let mut b = [0u8; 4096]; while let Ok(n @ 1..) = e.read(&mut b) { let mut l = l.lock().unwrap(); l.extend_from_slice(&b[..n]); let k = l.len().saturating_sub(60_000); l.drain(..k); } });
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let lines = std::thread::spawn(move || for x in BufReader::new(o).lines() { let Ok(x) = x else { break }; if tx.send(x).is_err() { break; } });
    let mut out = String::new();
    loop {
        if stop.load(Ordering::Relaxed) { let _ = p.kill(); let _ = p.wait(); let _ = (words.join(), lines.join()); return Err(STOPPED.into()); }
        match rx.recv_timeout(std::time::Duration::from_millis(50)) {
            Ok(x) => if let Some(t) = x.strip_prefix("out_time_us=") { if let Ok(t) = t.parse::<f64>() { tell(t / 1e6); } } else if quiet { out += &x; out.push('\n'); },
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => break,
        }
    }
    let s = p.wait().map_err(|e| e.to_string())?;
    let _ = (words.join(), lines.join());
    let w = String::from_utf8_lossy(&last.lock().unwrap()).into_owned();
    if s.success() { Ok((out, w)) } else { Err(why(&w)) }
}
/// The line that says what went wrong, without the program's own names in front.
fn why(w: &str) -> String {
    let l: Vec<&str> = w.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
    if w.contains("No space left") { return "There is not enough room on the drive.".into(); }
    let k = l.iter().rev().find(|l| ["rror", "nvalid", "ailed", "annot", "not "].iter().any(|k| l.contains(k))).or(l.last()).copied().unwrap_or("no reason given");
    let k = k.rsplit("] ").next().unwrap_or(k);
    k.chars().take(160).collect()
}
/// The encoders that really work here, best first. Found out once.
fn encoders(dir: &Path) -> Vec<Enc> {
    static E: OnceLock<Vec<Enc>> = OnceLock::new();
    E.get_or_init(|| clip::ENCODERS.into_iter().filter(|e| { let a: Vec<String> = ["-f", "lavfi", "-i", "color=black:s=640x360:r=30:d=0.2", "-pix_fmt", "yuv420p", "-c:v", e.name(), "-f", "null", "-"].map(|s| s.into()).to_vec(); run(&a, dir, &AtomicBool::new(false), &|_| {}).is_ok() }).collect()).clone()
}
/// Where a copy that should start at `t` would really start.
pub fn real_start(src: &Path, t: f64, video: i64) -> Option<f64> { let (o, _) = run(&clip::key_args(&src.to_string_lossy(), t, video), &std::env::temp_dir(), &AtomicBool::new(false), &|_| {}).ok()?; clip::key_answer(&o).map(|k| k.clamp(0.0, t.max(0.0) + 0.1)) }

pub struct Wish { pub src: PathBuf, pub dst: PathBuf, pub facts: Facts, pub recipe: Recipe, pub out: Out, pub fast: bool, pub at: f64, pub strip: bool,
    /// The original goes to the recycle bin afterwards, so nothing may be missing.
    pub replace: bool }

/// Does the whole export into `dst`. `tell` gets the share that is done.
pub fn export(w: &Wish, stop: &AtomicBool, tell: &dyn Fn(f32)) -> Result<()> {
    struct Dir(PathBuf);
    impl Drop for Dir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = Dir(crate::settings::dir().join(format!("export-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed))));
    std::fs::create_dir_all(&dir.0).map_err(|e| e.to_string())?;
    let (src, dst) = (w.src.to_string_lossy().into_owned(), w.dst.to_string_lossy().into_owned());
    let secs = w.recipe.cut.length(w.facts.dur).max(0.05);
    // How far the last run came. ffmpeg calls it a success when a file cannot be read to its end.
    let far = std::cell::Cell::new(0f64);
    let all = |words: &str| if (w.replace || words.contains("Error during demuxing")) && far.get() + 0.5 + secs * 0.01 < secs { Err(format!("The file could only be read up to {:.0} of {:.0} seconds.{}", far.get(), secs, if w.replace { " The original was not touched." } else { "" })) } else { Ok(()) };
    let go_on = |args: &[String], tell: &dyn Fn(f64)| -> Result<String> { far.set(0.0); run(args, &dir.0, stop, &|t| { far.set(far.get().max(t)); tell(t) }).map(|r| r.1) };
    if w.fast {
        let mut kept = w.recipe.cut.kept(w.facts.dur);
        if !w.out.sound() { if let Some(v) = w.facts.video { for k in &mut kept { if k.0 > 0.0 { k.0 = real_start(&w.src, k.0, v).ok_or("This film has no places where it can be cut without recompressing.")?; } } } }
        let mut words = Err(String::new());
        // A cover can be of a kind the new file cannot hold.
        for cover in [true, false] {
            let (a, list) = clip::copy_args(&src, &dst, &w.facts, &kept, w.out, w.strip, cover);
            if let Some(l) = list { run(&clip::check_args(&src), &dir.0, stop, &|_| {})?; std::fs::write(dir.0.join("parts.txt"), l).map_err(|e| e.to_string())?; }
            words = go_on(&a, &|t| tell((t / secs) as f32));
            if !w.facts.song || words.is_ok() || words.as_ref().is_err_and(|e| e == STOPPED) { break; }
        }
        all(&words?)?;
        return whole(&w.dst);
    }
    std::fs::write(dir.0.join(clip::CUBE), clip::cube(&w.recipe)).map_err(|e| e.to_string())?;
    let enc = if w.out == Out::Mp4 { encoders(&dir.0) } else { vec![Enc::Windows] };
    if stop.load(Ordering::Relaxed) { return Err(STOPPED.into()); }
    if enc.is_empty() { return Err("This computer has no way to write H.264 films.".into()); }
    let mut p = Plan { src: &src, dst: &dst, facts: &w.facts, recipe: &w.recipe, out: w.out, enc: enc[0], hardware: true, at: w.at, strip: w.strip, rate: None, sound_rate: match w.out { Out::Mp3 | Out::M4a => 224, Out::Opus => 160, _ => 192 }, shrink: 1.0, loud: None, cover: true };
    let sound = w.facts.sound.is_some() && !w.recipe.cut.mute;
    if w.out.sound() && !sound { return Err("There is no sound to save.".into()); }
    if w.out == Out::Png {
        // At the very end of a film the last picture is a little earlier.
        let mut last = Ok(());
        for back in [0.0, 0.05, 0.3, 1.0, 5.0] {
            p.at = (w.at - back).max(0.0);
            last = go_on(&p.args(), &|_| {}).and_then(|_| whole(&w.dst));
            if last.is_ok() || last.as_ref().is_err_and(|e| e == STOPPED) { break; }
        }
        return last;
    }
    let limit = w.recipe.under * 1e6;
    if limit > 0.0 {
        if w.out == Out::Mp4 { let (a, b) = p.size(); let (v, s, k) = clip::budget(w.recipe.under, secs, sound, a, b, p.fps()).ok_or("The limit is too small for a film of this length.")?; (p.rate, p.sound_rate, p.shrink) = (Some(v), s, k); }
        if matches!(w.out, Out::Mp3 | Out::M4a | Out::Opus) { let r = limit * 8.0 * 0.96 / secs / 1000.0; if r < 24.0 { return Err("The limit is too small for a sound of this length.".into()); } p.sound_rate = p.sound_rate.min(r as u32); }
    }
    // With a limit it can take more than one try.
    let mut grown = false;
    for go in 0..7 {
        let before = p.first();
        let half = if before.is_some() { 0.4 } else { 0.0 };
        if let Some(a) = before { let (_, words) = run(&a, &dir.0, stop, &|t| tell((t / secs) as f32 * half)).or_else(|e| if p.hardware && e != STOPPED { p.hardware = false; run(&p.first().unwrap(), &dir.0, stop, &|_| {}) } else { Err(e) })?; if w.recipe.cut.level { p.loud = loud(&words); } }
        let mut last = String::new();
        let mut done = None;
        // The graphics card reads and writes when it can. Whatever fails is tried the slower way.
        'ways: for e in &enc { for hw in if p.hardware && w.out == Out::Mp4 { &[true, false][..] } else { &[false][..] } {
            (p.enc, p.hardware) = (*e, *hw);
            for cover in if w.facts.song && p.cover { &[true, false][..] } else { &[false][..] } {
                p.cover = *cover;
                match go_on(&p.args(), &|t| tell(half + (t / secs) as f32 * (1.0 - half))) { Ok(x) => { done = Some(x); break 'ways; } Err(x) if x == STOPPED => return Err(x), Err(x) => last = x }
            }
        } }
        let Some(words) = done else { return Err(last) };
        all(&words)?;
        let n = std::fs::metadata(&w.dst).map_err(|e| e.to_string())?.len() as f64;
        // A calm film needs fewer bits than expected, so it can have more pixels.
        if limit > 0.0 && n < limit * 0.6 && p.shrink < 1.0 && !grown && w.out == Out::Mp4 { grown = true; p.shrink = (p.shrink * 1.45).min(1.0); continue; }
        if limit <= 0.0 || n <= limit { return whole(&w.dst); }
        if go == 6 || matches!(w.out, Out::Wav | Out::Flac) { break; }
        let k = limit / n * 0.94;
        p.rate = p.rate.map(|r| (r as f64 * k) as u64);
        if w.out == Out::Gif { p.shrink *= k.sqrt().min(0.92); }
        if w.out.sound() { p.sound_rate = (p.sound_rate as f64 * k) as u32; }
    }
    Err("It does not fit under this size.".into())
}
fn whole(p: &Path) -> Result<()> { if std::fs::metadata(p).is_ok_and(|m| m.len() > 60) { std::fs::OpenOptions::new().write(true).open(p).and_then(|f| f.sync_all()).map_err(|e| e.to_string()) } else { Err("Nothing was written.".into()) } }
fn loud(w: &str) -> Option<Loud> {
    let a = w.rfind('{')?;
    let j: serde_json::Value = serde_json::from_str(&w[a..=a + w[a..].find('}')?]).ok()?;
    let g = |k: &str| j[k].as_str()?.trim().parse::<f64>().ok().filter(|v| v.is_finite());
    Some(Loud { i: g("input_i")?, tp: g("input_tp")?, lra: g("input_lra")?, thresh: g("input_thresh")?, offset: g("target_offset")? })
}
