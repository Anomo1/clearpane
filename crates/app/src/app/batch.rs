//! Things done to one file or to many at once: delete, move, copy, rename, convert, and taking that back.
use super::*;
use crate::edit::{Did, TextEdit};
use crate::fileops::{self, STOPPED};
use crate::settings::Convert;
use cp_core::export::{self, Format};
use cp_core::recipe::{Recipe, Size};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU32};

#[derive(Clone, Debug, PartialEq)]
pub enum Job { Bin, /// for good, on a drive without a recycle bin
    Erase, Move(PathBuf), Copy(PathBuf), /// the new name without its ending; several files get numbers
    Name(String), Convert(Convert, i32) }
/// What came of it. `done` holds each file and what became of it.
pub struct Report { job: Job, done: Vec<(PathBuf, PathBuf)>, failed: Vec<(PathBuf, String)>, no_bin: Vec<PathBuf>, films: usize, stopped: bool, all: usize, /// the first one that was not touched any more
    rest: Option<PathBuf>, /// the folder to put them in is not there
    nowhere: bool }
pub enum Undo { /// where it is in the recycle bin, where it was
    Bin(Vec<(PathBuf, PathBuf)>), /// where it is now, where it was
    Moved(Vec<(PathBuf, PathBuf)>), Copied(Vec<PathBuf>) }
pub struct Naming { files: Vec<PathBuf>, pub e: TextEdit, wrong: Option<&'static str> }

const FILM: &str = "film";
const SIDES: [u32; 5] = [0, 3840, 1920, 1280, 800];
const KINDS: [(&str, &str); 3] = [("jpg", "JPG"), ("png", "PNG"), ("webp", "WebP")];

fn file_name(p: &Path) -> String { p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() }
fn stem(p: &Path) -> String { p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() }
/// The last part of a folder's path, or the drive.
pub(super) fn folder_name(d: &Path) -> String { d.file_name().map_or_else(|| d.display().to_string(), |n| n.to_string_lossy().into_owned()) }
fn dotted(p: &Path) -> String { p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default() }
/// "Holiday 01.jpg" of 12
fn counted(name: &str, n: usize, all: usize, ext: &str) -> String { format!("{name} {n:0w$}{ext}", w = all.to_string().len()) }

/// One photo in another kind of file. The original stays as it is.
fn convert(p: &Path, home: Option<&Path>, c: &Convert, q: i32, stop: &AtomicBool, tell: &(dyn Fn(f32) -> bool + Sync)) -> std::result::Result<PathBuf, String> {
    let o = Arc::new(cp_core::decode::open(p).map_err(|e| match e { OpenError::Unsupported(k, Some(x)) => format!("{k} needs {x} from the Microsoft Store."), OpenError::Unsupported(k, None) => format!("{k} files cannot be converted."), OpenError::Gone => "The file is gone.".into(), OpenError::Damaged(d) | OpenError::Io(d) => d, OpenError::Media(_) => FILM.into(), _ => "It could not be read.".to_string() })?);
    o.prepare(std::thread::available_parallelism().map_or(8, |n| n.get()).clamp(2, 16), &|| {})?;
    let mut ori = o.orientation;
    if let Some(k) = files::remembered(p, store::stamp(p)) { for _ in 0..k { ori = cp_core::turnkinds::right(ori); } }
    let src = cp_core::render::Src::open(o, ori, stop)?;
    let mut r = Recipe::default();
    // Small photos stay small: making them larger adds nothing.
    if c.side > 0 && src.w.max(src.h) > c.side as usize { r.size = Some(if src.w >= src.h { Size::Width(c.side) } else { Size::Height(c.side) }); }
    let format = match c.kind.as_str() { "png" => Format::Png, "webp" => Format::Webp(q), _ => Format::Jpg(q) };
    let mut dir = home.or(p.parent()).unwrap_or(p).to_path_buf();
    if c.sub { dir.push(&*tr("Converted")); }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let part = cp_core::turnfile::beside(&dir.join("x")).with_extension(&c.kind);
    let x = (|| {
        let f = std::fs::OpenOptions::new().write(true).read(true).create_new(true).open(&part).map_err(|e| e.to_string())?;
        let notes = if c.strip { None } else { cp_core::exif::find(p) };
        let (w, h) = export::write(&export::Job { src: &src, recipe: &r, format, notes, strip: c.strip, tell }, f)?;
        export::check(&part, w, h)?;
        let name = format!("{}.{}", stem(p), c.kind);
        for n in 1..100_000 {
            let to = fileops::numbered(&dir, &name, n);
            if to.exists() { continue; }
            match fileops::rename(&part, &to) { Ok(()) => return Ok(to), Err(_) if to.exists() => continue, Err(e) => return Err(e) }
        }
        Err("That folder has too many files with this name.".to_string())
    })();
    if x.is_err() { cp_core::turnfile::tidy(&part); }
    x
}

impl App {
    /// A window that wants an answer lies over everything.
    pub(super) fn asking(&self) -> bool { self.ask_delete.is_some() || self.naming.is_some() || self.converting.is_some() }
    pub(super) fn end_question(&mut self) -> bool { let any = self.asking(); self.ask_delete = None; self.naming = None; self.converting = None; any }

    pub(super) fn file_act(&mut self, a: Act) {
        match a {
            Act::MoveTo(ask) | Act::CopyTo(ask) => {
                let copy = matches!(a, Act::CopyTo(_));
                let v = self.targets();
                if v.is_empty() || !copy && self.locked() { return; }
                let last = if copy { &self.set.copy_to } else { &self.set.move_to };
                if let (Some(d), false) = (last.clone(), ask) { return self.carry(copy, v, d); }
                let (i, w, h) = (self.inbox.clone(), self.wake, self.hwnd.0 as usize);
                shellops::on_shell_thread(move || if let Some(d) = shellops::pick_folder(HWND(h as _), if copy { "Copy to" } else { "Move to" }) { App::send(&i, w, Msg::Carry(copy, v, d)); });
            }
            Act::Rename => {
                let v = self.targets();
                if v.is_empty() || self.locked() { return; }
                let mut e = TextEdit::new(Act::NameField, &if v.len() == 1 { stem(&v[0]) } else { v[0].parent().map(folder_name).unwrap_or_default() }, 200, false);
                e.select_all();
                e.touched = self.now();
                self.naming = Some(Naming { files: v, e, wrong: None });
                self.ui.focus = None;
            }
            Act::NameOk => {
                let Some(n) = &mut self.naming else { return };
                n.wrong = fileops::wrong(&n.e.text());
                if n.wrong.is_some() { return; }
                let n = self.naming.take().unwrap();
                let name = n.e.text().trim().trim_end_matches('.').to_string();
                if n.files.len() == 1 && stem(&n.files[0]) == name { return; }
                self.batch(Job::Name(name), n.files);
            }
            Act::Convert => { let v = self.targets(); if !v.is_empty() { self.converting = Some(v); self.ui.focus = None; } }
            Act::ConvKind(i) => { self.set.convert.kind = KINDS[i as usize % 3].0.into(); self.save_settings_at = self.now() + 0.3; }
            Act::ConvSide(i) => { self.set.convert.side = SIDES[i as usize % 5]; self.save_settings_at = self.now() + 0.3; }
            Act::ConvSub(on) => { self.set.convert.sub = on; self.save_settings_at = self.now() + 0.3; }
            Act::ConvStrip => { self.set.convert.strip ^= true; self.save_settings_at = self.now() + 0.3; }
            Act::ConvGo => if let Some(v) = self.converting.take() { self.batch(Job::Convert(self.set.convert.clone(), self.set.save_quality as i32), v); },
            Act::CopyFiles => { let v = self.targets(); if v.is_empty() { return; } let d = shellops::prepare(&shellops::Clip { text: None, files: &v, image: None }); App::send(&self.inbox, self.wake, Msg::Clipboard(d, if v.len() == 1 { "File copied" } else { "Files copied" })); }
            _ => {}
        }
        self.dirty = true;
    }
    pub(super) fn carry(&mut self, copy: bool, v: Vec<PathBuf>, d: PathBuf) {
        if copy { self.set.copy_to = Some(d.clone()) } else { self.set.move_to = Some(d.clone()) }
        self.save_settings_at = self.now() + 0.3;
        self.batch(if copy { Job::Copy(d) } else { Job::Move(d) }, v);
    }
    /// Where new files go that are made from this one: beside it, or beside the archive it comes from, whose unpacked copies do not stay.
    pub(super) fn home(&self, p: &Path) -> Option<PathBuf> { self.unpacked.as_ref().filter(|u| p.starts_with(&u.1)).map_or(p, |u| u.0.as_path()).parent().map(|d| d.to_path_buf()) }
    /// The unpacked copies of an archive are not the user's files.
    fn locked(&mut self) -> bool {
        let is = self.cur.as_ref().is_some_and(|c| self.in_archive(c));
        if is { self.say("These pictures are inside an archive. Copy them to a folder first.", None, 5.0); }
        is
    }
    pub(super) fn delete_these(&mut self, v: Vec<PathBuf>) { if !v.is_empty() && !self.locked() { self.batch(Job::Bin, v); } }

    /// Does it to one file after the other, off the window's thread.
    pub(super) fn batch(&mut self, job: Job, files: Vec<PathBuf>) {
        let all = files.len();
        if all == 0 { return; }
        // A turn that waits goes with the file, so that bringing it back brings it back turned.
        self.write_turn();
        // Go on at once. What Windows refuses comes back below.
        if matches!(job, Job::Bin | Job::Move(_) | Job::Erase) { self.leave_files(&files); }
        let (share, stop) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
        self.saves += 1;
        let id = self.saves;
        let home = self.home(&files[0]);
        let many = |a: &str, b: &str| if all == 1 { format!("{a} {}", file_name(&files[0])) } else { format!("{a} {all} {b}") };
        let name = match &job { Job::Bin | Job::Erase => many("Deleting", "files"), Job::Move(_) => many("Moving", "files"), Job::Copy(_) => many("Copying", "files"), Job::Name(_) => many("Renaming", "files"), Job::Convert(..) => many("Converting", "photos") };
        self.savings.insert(id, film::Saving { name, target: PathBuf::new(), share: share.clone(), stop: stop.clone(), since: self.now(), quiet: true });
        let (i, w, ours, turning) = (self.inbox.clone(), self.wake, self.ours.clone(), self.turning.clone());
        self.writing(move || {
            unsafe { use windows::Win32::System::Com::*; let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE); let _ = windows::Win32::System::Power::SetThreadExecutionState(windows::Win32::System::Power::ES_CONTINUOUS | windows::Win32::System::Power::ES_SYSTEM_REQUIRED); }
            let mut r = Report { job, done: vec![], failed: vec![], no_bin: vec![], films: 0, stopped: false, all, rest: None, nowhere: false };
            if let Job::Move(d) | Job::Copy(d) = &r.job { r.nowhere = !d.is_dir(); }
            let mut turned = false;
            let mut next = 1;
            for (n, f) in files.into_iter().enumerate() {
                if r.nowhere || stop.load(Ordering::Relaxed) { (r.stopped, r.rest) = (true, Some(f)); break; }
                while turning.lock().unwrap().get(&f).is_some_and(|t| t.busy) { std::thread::sleep(std::time::Duration::from_millis(5)); }
                let tell = |k: f32| { share.store(((n as f32 + k.clamp(0.0, 1.0)) / all as f32 * 1000.0) as u32, Ordering::Relaxed); App::send(&i, w, Msg::Redraw); !stop.load(Ordering::Relaxed) };
                // What Clearpane remembers about a file goes with it.
                let turn = files::remembered(&f, store::stamp(&f));
                let x: std::result::Result<PathBuf, String> = match &r.job {
                    Job::Bin => { let _one = ours.lock().unwrap_or_else(|e| e.into_inner()); match shellops::recycle(&f) { Deleted::Recycled(b) => Ok(b), Deleted::NoBin => { r.no_bin.push(f); continue; } Deleted::Failed(_, false) => Ok(PathBuf::new()), Deleted::Failed(e, true) => Err(e) } }
                    Job::Erase => std::fs::remove_file(&f).map(|_| PathBuf::new()).map_err(|e| e.to_string()),
                    Job::Move(d) => fileops::carry(&f, d, false, &tell),
                    Job::Copy(d) => fileops::carry(&f, d, true, &tell),
                    Job::Name(s) => {
                        let (dir, ext) = (f.parent().unwrap_or(&f).to_path_buf(), dotted(&f));
                        if all == 1 { let to = dir.join(format!("{s}{ext}")); fileops::rename(&f, &to).map(|_| to) } else {
                            // Numbers that are taken are left out.
                            loop { let to = dir.join(counted(s, next, all, &ext)); next += 1; if folder::same(&to, &f) { break Ok(to); } if !to.exists() { break fileops::rename(&f, &to).map(|_| to); } if next > 1_000_000 { break Err("All numbers are taken.".into()); } }
                        }
                    }
                    Job::Convert(c, q) => match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| convert(&f, home.as_deref(), c, *q, &stop, &tell))).unwrap_or_else(|_| Err("The file is damaged.".into())) { Err(e) if e == FILM => { r.films += 1; continue } x => x },
                };
                match x {
                    Ok(to) => { if let (Some(k), true) = (turn, matches!(r.job, Job::Move(_) | Job::Copy(_) | Job::Name(_))) { files::remember(&to, store::stamp(&to), k); turned = true; } r.done.push((f, to)); }
                    Err(e) if e == STOPPED => { (r.stopped, r.rest) = (true, Some(f)); break; }
                    Err(e) => r.failed.push((f, e)),
                }
                tell(1.0);
            }
            if turned { files::write_turns(); }
            App::send(&i, w, Msg::Batch(id, Box::new(r)));
        });
        self.dirty = true;
    }
    pub(super) fn batch_done(&mut self, id: u64, r: Report) {
        self.savings.remove(&id);
        let n = r.done.len();
        let first = r.done.first().map(|d| file_name(&d.0)).unwrap_or_default();
        let one = r.all == 1;
        let (said, undo) = match &r.job {
            Job::Bin => { let b: Vec<_> = r.done.iter().filter(|d| !d.1.as_os_str().is_empty()).map(|d| (d.1.clone(), d.0.clone())).collect(); if b.is_empty() && n > 0 { (if one { format!("{first} is deleted") } else { format!("{n} files are deleted") }, None) } else { (if one { format!("{first} is in the recycle bin") } else { format!("{n} files are in the recycle bin") }, Some(Undo::Bin(b))) } }
            Job::Erase => (if one { format!("{first} is deleted") } else { format!("{n} files are deleted") }, None),
            Job::Move(d) => (if one { format!("{first} is in {} now", folder_name(d)) } else { format!("{n} files are in {} now", folder_name(d)) }, Some(Undo::Moved(r.done.iter().map(|d| (d.1.clone(), d.0.clone())).collect()))),
            Job::Copy(d) => (if one { format!("{first} is copied to {}", folder_name(d)) } else { format!("{n} files are copied to {}", folder_name(d)) }, Some(Undo::Copied(r.done.iter().map(|d| d.1.clone()).collect()))),
            Job::Name(_) => { self.renamed(&r.done); (if one { format!("Renamed to {}", r.done.first().map(|d| file_name(&d.1)).unwrap_or_default()) } else { format!("{n} files are renamed") }, Some(Undo::Moved(r.done.iter().map(|d| (d.1.clone(), d.0.clone())).collect()))) }
            Job::Convert(..) => { self.saved_at = r.done.first().map(|d| d.1.clone()); (if one { format!("Saved as {}", r.done.first().map(|d| file_name(&d.1)).unwrap_or_default()) } else { format!("{n} photos are converted") }, None) }
        };
        if n > 0 { if let Some(u) = undo { self.undo.push(u); if self.undo.len() > 100 { self.undo.remove(0); } } }
        let act = if n == 0 { None } else { match r.job { Job::Convert(..) => Some(("Show", Act::ShowSaved)), Job::Erase => None, _ if self.undo.is_empty() || r.done.iter().all(|d| d.1.as_os_str().is_empty()) => None, _ => Some(("Undo", Act::Undo)) } };
        let what = match r.job { Job::Bin | Job::Erase => "deleted", Job::Move(_) => "moved", Job::Copy(_) => "copied", Job::Name(_) => "renamed", Job::Convert(..) => "converted" };
        if let (true, Job::Move(d) | Job::Copy(d)) = (r.nowhere, &r.job) {
            self.say(&format!("{} is not there any more. Choose another folder.", d.display()), None, 5.0);
            if matches!(r.job, Job::Copy(_)) { self.set.copy_to = None } else { self.set.move_to = None }
            self.save_settings_at = self.now() + 0.3;
        } else if let Some((f, e)) = r.failed.first() {
            let t = if one { format!("Could not {} {}. {e}", match what { "deleted" => "delete", "moved" => "move", "copied" => "copy", "renamed" => "rename", _ => "convert" }, file_name(f)) } else { format!("{} of {} files could not be {what}. {}: {e}", r.failed.len(), r.all, file_name(f)) };
            self.say(&t, act, 10.0);
        } else if r.stopped { self.say(&if n == 0 { "Stopped. Nothing was changed.".to_string() } else { format!("Stopped after {n} of {}", r.all) }, act, 8.0); }
        else if r.films > 0 && n == 0 { self.say("Only photos can be converted here. A film or a sound is saved in another kind with Edit.", None, 6.0); }
        else if r.films > 0 { self.say(&format!("{}. {} films and sounds were left out.", tr(&said), r.films), act, 8.0); }
        else if n > 0 { self.say(&said, act, 8.0); }
        let lost = !r.no_bin.is_empty() || !r.failed.is_empty() || r.stopped;
        let back = r.no_bin.first().or(r.failed.first().map(|f| &f.0)).or(r.rest.as_ref()).cloned();
        if let Some(g) = &mut self.grid { g.picked.clear(); }
        if !r.no_bin.is_empty() { self.ask_delete = Some(r.no_bin); }
        // Files that stayed come back into the list.
        if let (true, Some(p), Job::Bin | Job::Move(_) | Job::Erase) = (lost, &back, &r.job) { if self.grid.is_none() && (one || self.cur.is_none()) { let a = self.ask_delete.take(); let t = self.toast.take(); self.open(p.clone(), None); (self.ask_delete, self.toast) = (a, t); } else if self.cur.is_none() { self.cur = Some(p.clone()); } }
        if let Some(c) = self.cur.clone() { self.relist(c); }
        if self.quit_later && self.savings.is_empty() { self.quit = true; }
        if std::mem::take(&mut self.undo_soon) { self.take_back(); }
        self.dirty = true;
    }
    /// The files are the same ones, only their names changed: nothing is read again and a film goes on playing.
    fn renamed(&mut self, v: &[(PathBuf, PathBuf)]) {
        let m: HashMap<&PathBuf, &PathBuf> = v.iter().map(|x| (&x.0, &x.1)).collect();
        let new = |p: &mut PathBuf| if let Some(n) = m.get(p) { *p = (*n).clone(); };
        self.list.iter_mut().for_each(new);
        if let folder::From::Only(l) = &mut self.from { l.iter_mut().for_each(new); }
        let had: Vec<_> = v.iter().filter_map(|x| self.items.remove(&x.0).map(|i| (x.1.clone(), i))).collect();
        self.items.extend(had);
        for p in [&mut self.cur, &mut self.shown].into_iter().flatten() { new(p); }
        if let Some(a) = &mut self.anim { new(&mut a.0); }
        if let Some(f) = self.media.as_mut().and_then(|m| m.file.as_mut()) { new(f); }
        if let Some(g) = &mut self.grid { g.renamed(&m); }
        self.panels.renamed(&m);
        self.entitle();
    }
    pub(super) fn leave_files(&mut self, gone: &[PathBuf]) {
        let g: HashSet<&PathBuf> = gone.iter().collect();
        let i = self.idx.min(self.list.len());
        let next = self.list[i..].iter().chain(self.list[..i].iter().rev()).find(|p| !g.contains(p)).cloned();
        let cur_goes = self.cur.as_ref().is_none_or(|c| g.contains(c));
        self.list.retain(|p| !g.contains(p));
        if let Some(l) = &mut self.grid { l.picked.retain(|p| !g.contains(p)); l.at = l.at.min(self.list.len().saturating_sub(1)); }
        let Some(n) = next else { self.hush(); (self.cur, self.shown, self.grid) = (None, None, None); self.items.clear(); self.dirty = true; return };
        let n = if cur_goes { n } else { self.cur.clone().unwrap() };
        self.idx = self.list.iter().position(|p| *p == n).unwrap_or(0);
        if !cur_goes { self.prune(); self.dirty = true; return; }
        if self.shown.as_ref().is_some_and(|s| g.contains(s)) && self.items.get(&n).is_none_or(|x| x.opened.is_none()) { self.shown = None; }
        self.select(n);
    }

    pub(super) fn take_back(&mut self) {
        // What is still going on is the last thing that was done, so it has to finish first.
        if self.savings.values().any(|s| s.target.as_os_str().is_empty()) { self.undo_soon = true; return; }
        let Some(u) = self.undo.pop() else { return };
        self.toast = None;
        // The name on the disk changes under an open file: let the list and the screen follow.
        let (i, w) = (self.inbox.clone(), self.wake);
        self.writing(move || {
            unsafe { use windows::Win32::System::Com::*; let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE); }
            let (mut back, mut err, mut turned) = (vec![], None, false);
            match &u {
                Undo::Bin(v) => for (from, to) in v { match shellops::restore(from, to) { Ok(()) => back.push((from.clone(), to.clone())), Err(e) => err = Some(e) } },
                Undo::Moved(v) => for (now, was) in v.iter().rev() { let k = files::remembered(now, store::stamp(now)); match fileops::back(now, was) { Ok(()) => { if let Some(k) = k { files::remember(was, store::stamp(was), k); turned = true; } back.push((now.clone(), was.clone())); } Err(e) => err = Some(e) } },
                Undo::Copied(v) => for p in v { match shellops::recycle(p) { Deleted::Failed(e, true) => err = Some(e), Deleted::NoBin => err = Some("The drive has no recycle bin, so the copies stay.".into()), _ => {} } },
            }
            if turned { files::write_turns(); }
            App::send(&i, w, Msg::Back(u, back, err));
        });
    }
    pub(super) fn came_back(&mut self, u: Undo, back: Vec<(PathBuf, PathBuf)>, err: Option<String>) {
        let copies = matches!(u, Undo::Copied(_));
        // A new name in the same folder: the file is open already.
        let named = matches!(&u, Undo::Moved(v) if v.iter().all(|x| x.0.parent() == x.1.parent()));
        if named { self.renamed(&back); }
        for (_, p) in &back { if !named { self.items.remove(p); } }
        match err {
            Some(e) => {
                self.say(&format!("Could not bring it back. {e}"), None, 6.0);
                // What did not come back can be tried again.
                let left = |v: Vec<(PathBuf, PathBuf)>| v.into_iter().filter(|x| !back.contains(x)).collect::<Vec<_>>();
                match u { Undo::Moved(v) => self.undo.push(Undo::Moved(left(v))), Undo::Bin(v) => self.undo.push(Undo::Bin(left(v))), Undo::Copied(_) => {} }
            }
            None if copies => self.say("The copies are in the recycle bin", None, 3.0),
            None if back.len() > 1 => self.say(&if named { "The old names are back".to_string() } else { format!("{} files are back", back.len()) }, None, 3.0),
            None => {}
        }
        if let Some(p) = back.first().map(|b| b.1.clone()).filter(|_| !named) { if self.grid.is_none() { let t = self.toast.take(); self.open(p, None); self.toast = t; } else if self.cur.is_none() { self.cur = Some(p); } }
        if let Some(c) = self.cur.clone() { self.relist(c); }
        self.dirty = true;
    }

    // ---------------------------------------------------------------- typing a name

    pub(super) fn name_key(&mut self, v: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        let now = self.now();
        let Some(n) = &mut self.naming else { return false };
        // With Tab the buttons can be reached, and then they take Enter.
        if v == VK_TAB || self.ui.ring && self.ui.focus.as_ref().is_some_and(|f| *f != Act::NameField) && matches!(v, VK_RETURN | VK_SPACE) { return false; }
        n.e.touched = now;
        n.wrong = None;
        match n.e.key(v, ctrl, shift) {
            Did::Enter => self.file_act(Act::NameOk),
            Did::Escape => self.naming = None,
            Did::Copy(s) | Did::Cut(s) => self.copy_text(&s, "Copied"),
            Did::Paste => { let t = shellops::clipboard_text(self.hwnd).unwrap_or_default(); if let Some(n) = &mut self.naming { n.e.paste(t.trim()); } }
            _ => {}
        }
        self.dirty = true;
        true
    }
    pub(super) fn name_char(&mut self, c: u16) -> bool {
        let now = self.now();
        let Some(n) = &mut self.naming else { return false };
        n.e.touched = now;
        // What was refused stays written there until something is taken away or Enter is pressed.
        if char::from_u32(c as u32).is_some_and(|c| c >= ' ' && fileops::forbidden(c)) { n.wrong = Some("A name cannot contain \\ / : * ? \" < > |"); } else { n.e.char(c); }
        self.dirty = true;
        true
    }

    // ---------------------------------------------------------------- drawing

    fn dialog(&self, p: &mut Painter, w: f32, h: f32, want: f32, tall: f32, title: &str) -> Rect {
        p.alpha = 1.0;
        p.fill(Rect::new(0.0, 0.0, w, h), 0.0, [0.0, 0.0, 0.0, 0.4]);
        p.ui.floor = p.ui.list.len();
        let bw = p.px(want).min(w - p.px(32.0));
        let r = Rect::new(((w - bw) / 2.0).round(), ((h - tall) / 2.0).max(p.px(8.0)).round(), bw, tall);
        p.panel(r, 8.0);
        p.label(r, title);
        p.text(Rect::new(r.x + p.px(24.0), r.y + p.px(20.0), bw - p.px(48.0), p.px(28.0)), title, Font::Title, p.t.text, Align::Left);
        Rect::new(r.x + p.px(24.0), r.y + p.px(60.0), bw - p.px(48.0), tall - p.px(84.0))
    }
    pub(super) fn paint_naming(&mut self, p: &mut Painter, w: f32, h: f32) {
        let Some(n) = &self.naming else { return };
        let all = n.files.len();
        let title = if all == 1 { "Rename".to_string() } else { format!("Rename {all} files") };
        let b = self.dialog(p, w, h, 440.0, p.px(60.0 + 36.0 + 8.0 + 20.0 + 20.0 + 36.0 + 24.0), &title);
        let n = self.naming.as_mut().unwrap();
        let text = n.e.text();
        let e = dotted(&n.files[0]);
        let ew = if all == 1 { p.measure(&e, Font::Text) + p.px(8.0) } else { 0.0 };
        let field = Rect::new(b.x, b.y, b.w - ew, p.px(36.0));
        p.edit(field, Act::NameField, "Name", "Name", "", Some(&mut n.e));
        if all == 1 { p.text(Rect::new(field.right() + p.px(8.0), b.y, ew, field.h), &e, Font::Text, p.t.quiet, Align::Left); }
        let name = text.trim();
        let line = if let Some(x) = n.wrong { x.to_string() } else if all > 1 && !name.is_empty() { format!("{} to {}", counted(name, 1, all, &e), counted(name, all, all, &dotted(n.files.last().unwrap()))) } else { String::new() };
        p.text(Rect::new(b.x, b.y + p.px(44.0), b.w, p.px(20.0)), &line, Font::Text, if n.wrong.is_some() { p.t.text } else { p.t.quiet }, Align::Left);
        if n.wrong.is_some() { p.label(Rect::new(b.x, b.y + p.px(44.0), b.w, p.px(20.0)), &line); }
        let (half, y) = ((b.w - p.px(8.0)) / 2.0, b.y + p.px(84.0));
        p.button(Rect::new(b.x, y, half, p.px(36.0)), "Cancel", Act::CloseDialog, "", false, true);
        p.button(Rect::new(b.x + half + p.px(8.0), y, half, p.px(36.0)), "Rename", Act::NameOk, "", true, !name.is_empty());
        p.again = true;
    }
    pub(super) fn paint_convert(&mut self, p: &mut Painter, w: f32, h: f32) {
        let Some(v) = &self.converting else { return };
        let title = if v.len() == 1 { format!("Convert {}", file_name(&v[0])) } else { format!("Convert {} photos", v.len()) };
        let c = self.set.convert.clone();
        let lossy = c.kind != "png";
        let row = p.px(44.0);
        let b = self.dialog(p, w, h, 520.0, p.px(60.0 + 20.0 + 36.0 + 24.0) + row * if lossy { 5.0 } else { 4.0 }, &title);
        let cw = (b.w * 0.66).round();
        let mut y = b.y;
        let mut line = |p: &mut Painter, name: &str| { p.text(Rect::new(b.x, y, b.w - cw - p.px(8.0), row), name, Font::Text, p.t.text, Align::Left); let r = Rect::new(b.right() - cw, y + p.px(6.0), cw, p.px(32.0)); y += row; r };
        let r = line(p, "Kind of file");
        p.segments(r, &KINDS.iter().enumerate().map(|(i, k)| (k.1, Act::ConvKind(i as u8), c.kind == k.0)).collect::<Vec<_>>(), "Kind of file");
        if lossy { let r = line(p, &format!("Quality {:.0}", self.set.save_quality)); p.slider(r, Act::SetQuality, "Quality", ((self.set.save_quality - 60.0) / 40.0) as f32); }
        let r = line(p, "Longest side");
        let names: Vec<String> = SIDES.iter().map(|s| if *s == 0 { "Same".to_string() } else { s.to_string() }).collect();
        p.segments(r, &SIDES.iter().enumerate().map(|(i, s)| (names[i].as_str(), Act::ConvSide(i as u8), c.side == *s)).collect::<Vec<_>>(), "Longest side");
        let r = line(p, "Save in");
        p.segments(r, &[("Same folder", Act::ConvSub(false), !c.sub), ("New folder", Act::ConvSub(true), c.sub)], "Save in");
        p.text(Rect::new(b.x, y, b.w - p.px(48.0), row), "Leave out place, date and camera", Font::Text, p.t.text, Align::Left);
        p.toggle(Rect::new(b.x, y + p.px(6.0), b.w, p.px(32.0)), Act::ConvStrip, "Leave out place, date and camera", c.strip);
        let (half, y) = ((b.w - p.px(8.0)) / 2.0, y + row + p.px(20.0));
        p.button(Rect::new(b.x, y, half, p.px(36.0)), "Cancel", Act::CloseDialog, "", false, true);
        p.button(Rect::new(b.x + half + p.px(8.0), y, half, p.px(36.0)), "Convert", Act::ConvGo, "", true, true);
    }
}
