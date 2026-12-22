//! Smaller helpers: copying the text in a picture, the place on a map, dragging files out, looking for a newer version.
use super::*;

/// Letters of scripts that are written without spaces.
fn dense(c: char) -> bool { matches!(c as u32, 0x3000..=0x30FF | 0x3400..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF) }
/// Windows puts a space between all the signs of Chinese and Japanese. People do not.
fn close_up(s: &str) -> String {
    let v: Vec<char> = s.chars().collect();
    v.iter().enumerate().filter(|(i, c)| !(**c == ' ' && *i > 0 && v.get(i + 1).is_some_and(|n| dense(*n)) && dense(v[i - 1]))).map(|x| *x.1).collect()
}
/// What stands in a picture, line by line, read by Windows itself. Nothing leaves this PC.
fn letters(px: &[u8], w: usize, h: usize) -> std::result::Result<String, String> {
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;
    let e = |e: windows::core::Error| e.message();
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| "Windows cannot read text in your languages yet. Add a language with text recognition in the Windows settings.".to_string())?;
    let most = OcrEngine::MaxImageDimension().map_err(e)? as usize;
    // Tiny letters are read much better at twice the size.
    let (nw, nh) = if w.max(h) > most { cp_core::resize::fit(w, h, most) } else if w.max(h) < 1200 && w.max(h) * 2 <= most { (w * 2, h * 2) } else { (w, h) };
    let px = if (nw, nh) == (w, h) { px.to_vec() } else { cp_core::resize::resize(px, w, h, nw, nh, cp_core::resize::Filter::Lanczos) };
    let b: Vec<u8> = px.chunks_exact(4).flat_map(|p| { let a = p[3] as u32; let m = |v: u8| ((v as u32 * a + 255 * (255 - a)) / 255) as u8; [m(p[2]), m(p[1]), m(p[0]), 255] }).collect();
    let d = DataWriter::new().map_err(e)?;
    d.WriteBytes(&b).map_err(e)?;
    let pic = SoftwareBitmap::CreateCopyFromBuffer(&d.DetachBuffer().map_err(e)?, BitmapPixelFormat::Bgra8, nw as i32, nh as i32).map_err(e)?;
    let r = engine.RecognizeAsync(&pic).map_err(e)?.join().map_err(e)?;
    let mut o = vec![];
    for l in r.Lines().map_err(e)? { o.push(close_up(&l.Text().map_err(e)?.to_string())); }
    Ok(o.join("\n"))
}

/// Is version `a` newer than `b`? "0.10.0" is newer than "0.9.3".
fn newer(a: &str, b: &str) -> bool { let n = |s: &str| -> Vec<u32> { s.trim().trim_start_matches('v').split('.').map(|p| p.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0)).collect() }; n(a) > n(b) }

impl App {
    /// The part of the picture that is in sight.
    pub(super) fn read_text(&mut self) {
        let Some(it) = self.shown_item() else { return };
        let Some(o) = it.opened.clone() else { return };
        let (ori, i, w) = (it.orientation, self.inbox.clone(), self.wake);
        let (pw, ph) = cp_core::crop::size(&o, ori);
        let (a, b) = (self.view.to_img((0.0, 0.0)), self.view.to_img((self.free_w() as f64, self.free_h() as f64)));
        let (x0, y0) = (a.0.clamp(0.0, pw as f64 - 1.0) as usize, a.1.clamp(0.0, ph as f64 - 1.0) as usize);
        let (x1, y1) = ((b.0.ceil().clamp(1.0, pw as f64) as usize).max(x0 + 1), (b.1.ceil().clamp(1.0, ph as f64) as usize).max(y0 + 1));
        if (x1 - x0) * (y1 - y0) > 120_000_000 { return self.say("Zoom in on the text first. The picture is too large to read all at once.", None, 5.0); }
        self.say("Reading the text", None, 60.0);
        std::thread::Builder::new().name("letters".into()).spawn(move || {
            unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cp_core::crop::ready(&o, std::time::Duration::from_secs(60)).and_then(|_| cp_core::crop::read(&o, ori, [x0, y0, x1 - x0, y1 - y0])).and_then(|px| letters(&px, x1 - x0, y1 - y0)))).unwrap_or_else(|_| Err("The picture could not be read.".into()));
            App::send(&i, w, match r {
                Ok(t) if t.trim().is_empty() => Msg::Say("There is no text that can be read here".into()),
                Ok(t) => Msg::Clipboard(shellops::prepare(&shellops::Clip { text: Some(&t), files: &[], image: None }), "Text copied"),
                Err(e) => Msg::Say(e),
            });
        }).ok();
    }
    /// Where the photo was taken: north and east in degrees.
    pub(super) fn place(&self) -> Option<(f64, f64)> { let o = self.shown_item()?.opened.as_ref()?; let t = &o.fields.iter().find(|f| f.0 == "Place")?.1; let (a, b) = t.split_once(", ")?; Some((a.parse().ok()?, b.parse().ok()?)) }
    pub(super) fn show_map(&mut self) { if let Some((n, e)) = self.place() { shellops::open_url(&format!("https://www.openstreetmap.org/?mlat={n}&mlon={e}#map=15/{n}/{e}")); } }

    /// The pointer pulls a file out of the overview, or everything that is chosen: into a mail, a chat, a folder.
    pub(super) fn drag_out(&mut self, i: usize) {
        let Some(p) = self.list.get(i).cloned() else { return };
        let v = match &self.grid { Some(g) if g.picked.contains(&p) => self.targets(), _ => vec![p] };
        self.ui.down = None;
        self.pressed_at = None;
        unsafe { let _ = ReleaseCapture(); }
        if let Err(e) = shellops::drag(self.hwnd, &v) { self.say(&format!("Could not drag this. {}", e.message()), None, 4.0); }
        self.dragged = self.now();
    }

    pub(super) fn check_update(&mut self) {
        let (i, w) = (self.inbox.clone(), self.wake);
        self.panels.update = Some(("Looking".into(), None));
        std::thread::spawn(move || {
            let r = cp_core::sky::net::get("https://api.github.com/repos/Anomo1/clearpane/releases/latest", std::time::Duration::from_secs(12)).and_then(|(s, b)| {
                if s != 200 { return Err(format!("GitHub answered with {s}. Try again later.")); }
                serde_json::from_str::<serde_json::Value>(&b).ok().and_then(|v| v["tag_name"].as_str().map(|t| t.trim_start_matches('v').chars().filter(|c| c.is_ascii_alphanumeric() || ".-".contains(*c)).take(20).collect::<String>())).filter(|t| !t.is_empty()).ok_or("GitHub's answer could not be understood.".into())
            });
            App::send(&i, w, Msg::Update(r));
        });
    }
    pub(super) fn got_update(&mut self, r: std::result::Result<String, String>) {
        self.panels.update = Some(match r {
            Ok(v) if newer(&v, env!("CARGO_PKG_VERSION")) => (format!("Version {v} is out."), Some(v)),
            Ok(_) => ("This is the newest version.".into(), None),
            Err(e) => (format!("Could not look for updates. {e}"), None),
        });
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions_and_spaces() {
        assert!(newer("0.10.0", "0.9.3") && newer("v1.0.0", "0.9.9") && !newer("0.7.0", "0.7.0") && !newer("0.6.9", "0.7.0") && !newer("", "0.7.0"));
        assert_eq!(close_up("\u{65e5} \u{672c} \u{8a9e} is fun \u{65e5}"), "\u{65e5}\u{672c}\u{8a9e} is fun \u{65e5}");
    }
    #[test]
    fn windows_reads_letters() {
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
        // An empty picture has no text, and that is no error where Windows can read at all.
        match letters(&vec![255u8; 400 * 200 * 4], 400, 200) { Ok(t) => assert_eq!(t, ""), Err(e) => assert!(e.contains("languages"), "{e}") }
    }
}
