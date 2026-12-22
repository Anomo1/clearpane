//! Everything that writes a file or hands one on: keeping a turn, saving a copy, printing, wallpaper.
use super::*;
use cp_core::crop;
use cp_core::decode::{ext_of, Kind, Opened};
use cp_core::turnfile;
use std::time::Duration;

const SAVING: &str = "Saving the rotation";
/// A turn on its way into a file: the picture it was made for, what is wanted, what the file has now.
pub(super) struct Turning { id: u64, want: u8, file: u8, pub(super) busy: bool }
/// Larger pictures can only be copied as they are.
const WHOLE: usize = 200_000_000;

/// The whole picture as shown, in sRGB.
fn pixels(o: &Opened, ori: u8) -> std::result::Result<(Vec<u8>, usize, usize), String> {
    let (w, h) = crop::size(o, ori);
    if w * h > WHOLE { return Err("The image is too large for that.".into()); }
    crop::ready(o, Duration::from_secs(120))?;
    Ok((crop::read(o, ori, [0, 0, w, h])?, w, h))
}
fn on_white(px: &mut [u8]) { for p in px.chunks_exact_mut(4) { let a = p[3] as u32; if a < 255 { for c in &mut p[..3] { *c = ((*c as u32 * a + 255 * (255 - a) + 127) / 255) as u8; } p[3] = 255; } } }
fn jpg(px: &mut [u8], w: usize, h: usize, q: i32) -> std::result::Result<Vec<u8>, String> { on_white(px); cp_core::turbo::encode(px, w, h, w * 4, &cp_core::turbo::EncOpts { quality: q, sub: if q >= 90 { cp_core::turbo::Sub::S444 } else { cp_core::turbo::Sub::S420 }, optimize: true, restart_rows: 1, icc: None }) }
/// Written beside the target and swapped in when it is complete.
pub fn write_whole(p: &Path, d: &[u8]) -> std::result::Result<(), String> {
    use std::io::Write;
    let t = turnfile::beside(p);
    let r = (|| -> std::io::Result<()> { let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&t)?; f.write_all(d)?; f.sync_all() })();
    if let Err(e) = r { turnfile::tidy(&t); return Err(e.to_string()); }
    turnfile::swap(&t, p)
}

/// Puts the finished file in its place, the same way for photos, films and sound.
pub(super) fn place(part: &Path, t: &Path, replace: bool, ours: &Mutex<HashMap<PathBuf, store::Stamp>>, stop: &std::sync::atomic::AtomicBool) -> std::result::Result<(), String> {
    let halt = || if stop.load(Ordering::Relaxed) { Err("stopped".to_string()) } else { Ok(()) };
    halt()?;
    if !replace {
        return turnfile::swap(part, t);
    }
    let _one = ours.lock().unwrap_or_else(|e| e.into_inner());
    halt()?;
    // If the power goes now, the next start finishes this.
    note_replace(part, t).map_err(|e| e.to_string())?;
    // A player may still hold the film for a moment.
    let mut gone = shellops::recycle(t);
    for _ in 0..8 { if !matches!(gone, Deleted::Failed(_, true)) { break; } std::thread::sleep(std::time::Duration::from_millis(250)); gone = shellops::recycle(t); }
    let bin = match gone {
        Deleted::Recycled(b) => Some(b),
        // No recycle bin here, or it does not want the file: the new version just takes the place of the old one. It is complete and checked.
        Deleted::NoBin | Deleted::Failed(_, true) => return turnfile::swap_existing(part, t).map(|_| replaced(part)),
        Deleted::Failed(_, false) => None,
    };
    turnfile::name_it(part, t).map(|_| replaced(part)).map_err(|e| match bin.map(|b| shellops::restore(&b, t)) { Some(Ok(())) => format!("{e} The original is back in its place."), Some(Err(_)) => format!("{e} The original is in the recycle bin, the new version is {}.", part.display()), None => format!("{e} The new version is {}.", part.display()) })
}
/// Cleans up after a failure. While nothing stands under the name, the new version may be the only one.
pub(super) fn unplace(part: &Path, t: &Path, replace: bool) { if !replace || t.exists() { turnfile::tidy(part); if replace { replaced(part); } } }

/// Turns of files that have no place for them: path, length of the file, quarter turns to the right.
type Turns = std::collections::HashMap<PathBuf, (u64, usize)>;
/// The list, what this window changed in it and has not written yet, and how the file looked when it was read.
#[derive(Default)]
struct Known { list: Turns, mine: std::collections::HashMap<PathBuf, Option<(u64, usize)>>, at: store::Stamp, read: bool }
static TURNS: std::sync::Mutex<Option<Known>> = std::sync::Mutex::new(None);
fn turns_file() -> PathBuf { crate::settings::dir().join("turns.json") }
fn read_turns() -> Turns { std::fs::read(turns_file()).ok().and_then(|b| serde_json::from_slice::<Vec<(PathBuf, u64, usize)>>(&b).ok()).unwrap_or_default().into_iter().map(|x| (x.0, (x.1, x.2 % 4))).collect() }
fn with_turns<T>(f: impl FnOnce(&mut Known) -> T) -> T {
    let mut t = TURNS.lock().unwrap_or_else(|e| e.into_inner());
    let k = t.get_or_insert_with(Default::default);
    // Another window may have turned something.
    let at = store::stamp(&turns_file());
    if !k.read || at != k.at { (k.list, k.at, k.read) = (read_turns(), at, true); for (p, x) in &k.mine { match x { Some(x) => { k.list.insert(p.clone(), *x); } None => { k.list.remove(p); } } } }
    f(k)
}
/// Does not touch the drive: `s` is what the file was when it was read.
pub(super) fn remembered(p: &Path, s: store::Stamp) -> Option<usize> { let x = with_turns(|t| t.list.get(p).copied())?; (s?.0 == x.0).then_some(x.1) }
/// In force at once. `write_turns` puts the list on the disk.
pub(super) fn remember(p: &Path, s: store::Stamp, k: usize) { with_turns(|t| { let x = (k > 0).then(|| (s.map_or(0, |s| s.0), k)); match x { Some(x) => { t.list.insert(p.into(), x); } None => { t.list.remove(p); } } t.mine.insert(p.into(), x); }); }
pub(super) fn write_turns() {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    // One after the other, and each writes what counts now: the last one is always right.
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _all = crate::win::lock();
    let mine = with_turns(|t| t.mine.clone());
    let mut l = read_turns();
    if l.len() > 3000 { l.clear(); }
    for (p, x) in &mine { match x { Some(x) => { l.insert(p.clone(), *x); } None => { l.remove(p); } } }
    let v: Vec<(PathBuf, u64, usize)> = l.iter().map(|(p, x)| (p.clone(), x.0, x.1)).collect();
    let Ok(b) = serde_json::to_vec(&v) else { return };
    // What was turned again meanwhile is not written yet, so it stays on the list.
    if crate::settings::write("turns.json", &b).is_ok() { with_turns(|t| t.mine.retain(|p, x| mine.get(p) != Some(x))); }
}

fn journal() -> PathBuf { crate::settings::dir().join("replacing.txt") }
/// part, target, process that is at it
type Swaps = Vec<(PathBuf, PathBuf, u32)>;
/// New versions on the way to their place, also from earlier when a drive was missing: part and target.
fn journal_edit(f: impl FnOnce(&mut Swaps)) -> std::io::Result<()> {
    use std::io::Write;
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _all = crate::win::lock();
    let mut v = journal_read();
    f(&mut v);
    if v.is_empty() { let _ = std::fs::remove_file(journal()); return Ok(()); }
    let _ = std::fs::create_dir_all(crate::settings::dir());
    let t = journal().with_extension("new");
    let mut w = std::fs::File::create(&t)?;
    w.write_all(&serde_json::to_vec(&v)?)?;
    w.sync_all()?;
    drop(w);
    std::fs::rename(&t, journal())
}
/// Up to 0.4.0 there was only one entry without a list around it, up to 0.6.0 no number of the process.
fn journal_read() -> Swaps {
    let b = std::fs::read(journal()).unwrap_or_default();
    if let Ok(v) = serde_json::from_slice::<Swaps>(&b) { return v; }
    let old = serde_json::from_slice::<Vec<(PathBuf, PathBuf)>>(&b).ok().or_else(|| Some(vec![serde_json::from_slice(&b).ok()?]));
    old.unwrap_or_default().into_iter().map(|x| (x.0, x.1, 0)).collect()
}
/// Written before an original leaves its place.
pub(super) fn note_replace(part: &Path, t: &Path) -> std::io::Result<()> { journal_edit(|v| { v.retain(|x| x.0 != part); v.push((part.into(), t.into(), std::process::id())); }) }
pub(super) fn replaced(part: &Path) { let _ = journal_edit(|v| v.retain(|x| x.0 != part)); }
/// The power went out between taking the original away and giving the new version its name: finish that.
pub(super) fn finish_replace() {
    for (part, t, pid) in journal_read() {
        // Another window is saving this right now. Tidying up would take its work away.
        if pid == std::process::id() || crate::win::alive(pid) { continue; }
        // A drive that is not there now may be back next time.
        if !t.parent().is_some_and(|d| d.exists()) { continue; }
        if part.file_name().is_some_and(|n| n.to_string_lossy().starts_with(".clearpane-")) && part.parent() == t.parent() {
            let old = part.with_extension("old");
            if !t.exists() { if part.exists() { if turnfile::name_it(&part, &t).is_err() { continue; } } else if old.exists() && turnfile::name_it(&old, &t).is_err() { continue; } }
            for p in [&part, &old] { if p.exists() { turnfile::tidy(p); } }
        }
        replaced(&part);
    }
}

impl App {
    /// Turns are kept without touching the pixels where the format has a place for them.
    pub(super) fn keep_turn(&mut self, p: &Path) {
        if !self.save_turns { return; }
        let Some(it) = self.items.get(p) else { return };
        let Some(o) = &it.opened else { return };
        if it.orientation == it.kept.unwrap_or(o.orientation) && !self.turning.lock().unwrap().contains_key(p) { self.turn_at = None; return; }
        self.turn_at = Some((p.to_path_buf(), self.now() + 0.8));
    }
    /// Writes the waiting turn. Called a moment after the last one, and before the file is left.
    pub(super) fn write_turn(&mut self) {
        let Some((p, _)) = self.turn_at.take() else { return };
        let Some((o, from, own, id)) = self.items.get(&p).and_then(|i| i.opened.as_ref().map(|d| (i.orientation, i.kept.unwrap_or(d.orientation), d.orientation, d.doc.id))) else { return };
        if self.slow { self.say(SAVING, None, 60.0); }
        // Every file has one writer at most. It goes on until the file is the way it was wanted last.
        // Until the window has heard of the last write, only this list knows what the file has.
        let from = {
            let list = self.turning.clone();
            let mut t = list.lock().unwrap();
            match t.get_mut(&p) {
                Some(x) if x.id != id => { self.turn_at = Some((p, self.now() + 0.3)); return; }
                Some(x) => { x.want = o; if x.busy { return; } x.busy = true; x.file }
                None => { t.insert(p.clone(), Turning { id, want: o, file: from, busy: true }); from }
            }
        };
        let (i, w, ours, turning) = (self.inbox.clone(), self.wake, self.ours.clone(), self.turning.clone());
        self.writing(move || {
            let mut from = from;
            let mut to = o;
            let (s, r) = loop {
                // While this is locked nobody asks whether the file changed.
                let mut l = ours.lock().unwrap_or_else(|e| e.into_inner());
                let s = store::stamp(&p);
                // What Clearpane only remembers is not in the file, so that does not count.
                let r = if remembered(&p, s).is_some() { Ok(false) } else if from == to { Ok(true) } else { std::panic::catch_unwind(|| turnfile::turn(&p, from, to)).unwrap_or_else(|_| Err("The file is damaged.".into())) };
                if r == Ok(false) { remember(&p, s, cp_core::turnkinds::quarters(own, to).unwrap_or(0)); write_turns(); }
                let s = store::stamp(&p);
                if r == Ok(true) { l.insert(p.clone(), s); }
                drop(l);
                let mut t = turning.lock().unwrap();
                let Some(x) = t.get_mut(&p) else { break (s, r) };
                if r.is_err() { to = from; }
                x.file = to;
                if r.is_err() || x.want == to { x.busy = false; break (s, r); }
                (from, to) = (to, x.want);
            };
            App::send(&i, w, Msg::Turned(p, id, to, s, r));
        });
    }
    /// The process does not end while one of these is at work.
    pub(super) fn writing(&mut self, f: impl FnOnce() + Send + 'static) {
        self.writers.retain(|w| !w.is_finished());
        if let Ok(t) = std::thread::Builder::new().name("write".into()).spawn(f) { self.writers.push(t); }
    }
    /// `o` is what the file has now, `id` the picture the turn was made for.
    pub(super) fn turned(&mut self, p: PathBuf, id: u64, o: u8, s: store::Stamp, r: std::result::Result<bool, String>) {
        let here = self.cur.as_ref() == Some(&p);
        // Another write may have begun since. Then its message counts.
        { let mut t = self.turning.lock().unwrap(); if t.get(&p).is_some_and(|x| x.id == id) { if t[&p].busy { return; } t.remove(&p); } }
        if r == Ok(true) { if self.wrote.len() > 500 { self.wrote.clear(); } self.wrote.insert(p.clone(), s); }
        match self.items.get_mut(&p) {
            Some(it) if it.opened.as_ref().is_some_and(|d| d.doc.id == id) => { it.kept = Some(o); it.held = r == Ok(false); if r.is_ok() { it.stamp = s; } }
            // Opened again meanwhile, nobody knows before or after the turn: read it once more.
            Some(it) if r.is_ok() && it.opened.is_some() => { self.again(&p); return; }
            _ => {}
        }
        match r {
            Ok(_) if here && self.items.get(&p).is_some_and(|i| i.opened.is_some() && i.orientation != o) => self.keep_turn(&p),
            Ok(true) => if here { self.say("Rotation saved", None, 1.5); },
            // GIF, SVG and the like have no place for it.
            Ok(false) => if here { self.say("Clearpane remembers this rotation. The file itself has no place for it.", None, 4.0); },
            // Deleted in the meantime: then there is nothing to save either.
            Err(_) if !self.list.contains(&p) => {}
            Err(e) => { let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(); self.say(&format!("The rotation of {n} could not be saved. {e}"), None, 8.0); }
        }
        if !here { if self.toast.as_ref().is_some_and(|t| t.text == SAVING) { self.say("Rotation saved", None, 1.5); } self.prune(); }
    }
    /// Forgets what was read and reads the file anew.
    pub(super) fn again(&mut self, p: &Path) {
        if self.editor.as_ref().is_some_and(|e| e.path == p) { return; }
        self.items.remove(p);
        if self.shown.as_deref() == Some(p) { self.shown = None; }
        self.prune();
        self.dirty = true;
    }

    // ---------------------------------------------------------------- save a copy

    pub(super) fn save_copy(&mut self) {
        let Some(p) = self.shown.clone().filter(|_| self.shown == self.cur) else { return };
        let Some(it) = self.items.get(&p) else { return };
        let ext = ext_of(&p);
        let picture = it.opened.is_some();
        // Only a JPG can be turned without being written anew.
        let turned = it.opened.as_ref().is_some_and(|o| it.orientation != it.stored() && o.kind != Kind::Jpeg) && ext != "png";
        let like = self.set.save_as == "same" && !turned;
        let mut kinds = vec![];
        if picture { if like || !turned && !matches!(ext.as_str(), "jpg" | "jpeg" | "png") { kinds.push(ext.clone()); } for k in if self.set.save_as == "png" { ["png", "jpg"] } else { ["jpg", "png"] } { if !kinds.iter().any(|x| x == k) { kinds.push(k.into()); } } } else { kinds.push(ext.clone()); }
        if picture && !like { let k = kinds.iter().position(|k| *k == self.set.save_as).unwrap_or(0); let k = kinds.remove(k); kinds.insert(0, k); }
        let name = format!("{} copy.{}", p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), kinds[0]);
        let (i, w, h, dir) = (self.inbox.clone(), self.wake, self.hwnd.0 as usize, self.home(&p));
        shellops::on_shell_thread(move || if let Some(t) = shellops::pick_save(HWND(h as _), dir.as_deref(), &name, &kinds) { App::send(&i, w, Msg::SaveTo(p, t)); });
    }
    pub(super) fn save_to(&mut self, p: PathBuf, t: PathBuf) {
        // Over itself: everything in it is there already, and a waiting turn is written now.
        if folder::same(&p, &t) { let turning = self.turn_at.is_some(); self.write_turn(); if !turning { self.say("Saved", None, 2.0); } return; }
        let Some(it) = self.items.get(&p) else { self.say("The file was closed before it could be copied.", None, 6.0); return };
        let (o, ori, q) = (it.opened.clone(), it.orientation, self.set.save_quality as i32);
        let (stored, held) = (it.stored(), if it.media.is_some() { remembered(&p, it.stamp) } else { None });
        let (i, w) = (self.inbox.clone(), self.wake);
        self.say("Saving", None, 600.0);
        self.writing(move || {
            let family = |e: String| match e.as_str() { "jpeg" | "jpe" | "jfif" => "jpg".to_string(), "tiff" => "tif".into(), _ => e };
            let r = (|| -> std::result::Result<(), String> {
                if turnfile::one_file(&p, &t) { return Ok(()); }
                // The same kind of file: an exact copy loses nothing.
                let same = family(ext_of(&p)) == family(ext_of(&t));
                if o.is_none() || same && (ori == stored || matches!(o.as_ref().unwrap().kind, Kind::Jpeg | Kind::Tiff)) {
                    let b = turnfile::beside(&t);
                    let r = turnfile::copy_new(&p, &b).and_then(|_| if o.is_some() && ori != stored { turnfile::turn(&b, stored, ori) } else { Ok(true) });
                    match r { Ok(true) => return turnfile::swap(&b, &t), e => { turnfile::tidy(&b); e?; } }
                }
                let (mut px, pw, ph) = pixels(o.as_ref().ok_or("nothing to save")?, ori)?;
                let d = match ext_of(&t).as_str() { "jpg" | "jpeg" => jpg(&mut px, pw, ph, q)?, "png" => cp_core::encode::png(&px, pw, ph, None)?, e => return Err(format!("A turned copy can be saved as JPG or PNG, not as {}.", e.to_uppercase())) };
                write_whole(&t, &d)
            })();
            // The copy of a turned film is turned the same way.
            if let (Ok(()), Some(k)) = (&r, held) { remember(&t, store::stamp(&t), k); write_turns(); }
            let n = t.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            App::send(&i, w, Msg::Say(match r { Ok(()) => format!("Saved as {n}"), Err(e) => format!("Could not save {n}. {e}") }));
        });
    }

    // ---------------------------------------------------------------- print, wallpaper

    pub(super) fn print(&mut self) {
        let (Some(p), Some(it)) = (self.shown.clone(), self.shown_item()) else { return };
        let Some(o) = it.opened.clone() else { return };
        let (ori, turned) = (it.orientation, it.orientation != it.stored());
        let (i, w) = (self.inbox.clone(), self.wake);
        shellops::on_shell_thread(move || {
            // Windows' print window knows the common kinds. It gets everything else as a PNG.
            let r = if turned || !matches!(o.kind, Kind::Jpeg | Kind::Png | Kind::Bmp) {
                let f = crate::settings::dir().join(format!("print-{}.png", std::process::id()));
                pixels(&o, ori).and_then(|(px, pw, ph)| cp_core::encode::png(&px, pw, ph, None)).and_then(|d| write_whole(&f, &d)).map(|_| f)
            } else { Ok(p) };
            if let Err(e) = r.and_then(|f| shellops::print(&f).map_err(|e| e.message())) { App::send(&i, w, Msg::Say(format!("Could not print. {e}"))); }
        });
    }
    pub(super) fn wallpaper(&mut self) {
        let Some(it) = self.shown_item() else { return };
        let Some(o) = it.opened.clone() else { return };
        let (ori, i, w) = (it.orientation, self.inbox.clone(), self.wake);
        self.say("Setting the wallpaper", None, 30.0);
        shellops::on_shell_thread(move || {
            // Our own copy, so the desktop stays when the photo is moved, and works for every kind of file.
            let f = crate::settings::dir().join("wallpaper.jpg");
            let r = pixels(&o, ori).and_then(|(mut px, pw, ph)| jpg(&mut px, pw, ph, 95)).and_then(|d| write_whole(&f, &d)).and_then(|_| if std::env::var_os("CLEARPANE_TEST").is_some() { Ok(()) } else { shellops::set_wallpaper(&f).map_err(|e| e.message()) });
            App::send(&i, w, Msg::Say(match r { Ok(()) => "This is your wallpaper now".into(), Err(e) => format!("Could not set the wallpaper. {e}") }));
        });
    }
}
