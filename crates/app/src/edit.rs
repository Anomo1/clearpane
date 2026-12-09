//! A text field: typing, selecting, undo, clipboard. Drawing is in `ui.rs`, so it looks like every other control.
use crate::act::Act;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub struct TextEdit {
    /// which control this is
    pub act: Act,
    pub t: Vec<u16>,
    pub cur: usize,
    /// the other end of the selection
    pub anchor: usize,
    pub max: usize,
    /// Shift+Enter makes a new line.
    pub lines: bool,
    /// time of the last change, so that the caret stays visible while typing
    pub touched: f64,
    pub scroll: f32,
    /// the layout as last drawn, for the mouse
    pub layout: Option<IDWriteTextLayout>,
    /// upper left corner of the text as last drawn
    pub origin: (f32, f32),
    /// how much larger than the layout it is drawn
    pub scale: f32,
    past: Vec<(Vec<u16>, usize)>,
    future: Vec<(Vec<u16>, usize)>,
    typing: bool,
    half: Option<u16>,
}
#[derive(PartialEq, Debug)]
pub enum Did { Changed, Moved, Enter, Escape, Copy(String), Cut(String), Paste, Nothing }

fn low(c: u16) -> bool { (0xDC00..0xE000).contains(&c) }
/// Characters that belong to the one before them.
fn glued(c: u16) -> bool { low(c) || c == 0x200D || (0xFE00..=0xFE0F).contains(&c) || (0x300..0x370).contains(&c) }
fn word(c: u16) -> bool { c > 127 || (c as u8).is_ascii_alphanumeric() || c == b'_' as u16 }

impl TextEdit {
    pub fn new(act: Act, text: &str, max: usize, lines: bool) -> TextEdit {
        let t: Vec<u16> = text.encode_utf16().collect();
        TextEdit { act, cur: t.len(), anchor: t.len(), t, max, lines, touched: 0.0, scroll: 0.0, layout: None, origin: (0.0, 0.0), scale: 1.0, past: vec![], future: vec![], typing: false, half: None }
    }
    pub fn text(&self) -> String { String::from_utf16_lossy(&self.t) }
    pub fn sel(&self) -> (usize, usize) { (self.cur.min(self.anchor), self.cur.max(self.anchor)) }
    pub fn selected(&self) -> String { let (a, b) = self.sel(); String::from_utf16_lossy(&self.t[a..b]) }
    pub fn select_all(&mut self) { self.anchor = 0; self.cur = self.t.len(); }

    fn step(&self, mut i: usize, fwd: bool) -> usize {
        let n = self.t.len();
        if fwd { if i < n { i += 1; } while i < n && (glued(self.t[i]) || self.t[i - 1] == 0x200D) { i += 1; } }
        else { i = i.saturating_sub(1); while i > 0 && (glued(self.t[i]) || self.t[i - 1] == 0x200D) { i -= 1; } }
        i
    }
    fn step_word(&self, mut i: usize, fwd: bool) -> usize {
        let n = self.t.len();
        if fwd { while i < n && word(self.t[i]) { i += 1; } while i < n && !word(self.t[i]) { i += 1; } }
        else { while i > 0 && !word(self.t[i - 1]) { i -= 1; } while i > 0 && word(self.t[i - 1]) { i -= 1; } }
        i
    }
    fn remember(&mut self, typing: bool) {
        // A run of typed letters is one step back.
        if !(typing && self.typing) { self.past.push((self.t.clone(), self.cur)); if self.past.len() > 200 { self.past.remove(0); } }
        self.future.clear();
        self.typing = typing;
    }
    fn put(&mut self, s: &[u16]) {
        let (a, b) = self.sel();
        let mut room = self.max.saturating_sub(self.t.len() - (b - a)).min(s.len());
        if room < s.len() && room > 0 && low(s[room]) { room -= 1; }
        self.t.splice(a..b, s[..room].iter().copied());
        self.cur = a + room;
        self.anchor = self.cur;
    }
    pub fn paste(&mut self, s: &str) {
        let s = s.replace("\r\n", "\n").replace('\r', "\n");
        let v: Vec<u16> = s.encode_utf16().filter_map(|c| match c { 10 if self.lines => Some(10), 9 | 10 => Some(32), c if c < 32 || c == 127 => None, c => Some(c) }).collect();
        self.remember(false);
        self.put(&v);
    }
    /// WM_CHAR. Letters outside the basic plane arrive in two halves.
    pub fn char(&mut self, c: u16) -> Did {
        if (0xD800..0xDC00).contains(&c) { self.half = Some(c); return Did::Nothing; }
        if c < 32 || c == 127 { return Did::Nothing; }
        let h = self.half.take();
        if low(c) && h.is_none() { return Did::Nothing; }
        self.remember(true);
        match h { Some(h) if low(c) => self.put(&[h, c]), _ => self.put(&[c]) }
        Did::Changed
    }
    pub fn key(&mut self, v: VIRTUAL_KEY, ctrl: bool, shift: bool) -> Did {
        let (a, b) = self.sel();
        let to = match v {
            VK_LEFT => if a != b && !shift && !ctrl { a } else if ctrl { self.step_word(self.cur, false) } else { self.step(self.cur, false) },
            VK_RIGHT => if a != b && !shift && !ctrl { b } else if ctrl { self.step_word(self.cur, true) } else { self.step(self.cur, true) },
            VK_HOME if ctrl => 0,
            VK_END if ctrl => self.t.len(),
            VK_UP | VK_DOWN | VK_HOME | VK_END => self.line_move(v),
            VK_BACK | VK_DELETE => {
                if a == b {
                    let o = match (v == VK_BACK, ctrl) { (true, true) => self.step_word(self.cur, false), (f, true) => self.step_word(self.cur, !f),
                        // Backspace takes one code unit group, not the whole emoji family, like every other program.
                        (true, false) => { let mut i = self.cur.saturating_sub(1); if i > 0 && low(self.t[i]) { i -= 1; } i }
                        (false, false) => self.step(self.cur, true) };
                    if o == self.cur { return Did::Nothing; }
                    self.anchor = o;
                }
                self.remember(false);
                self.put(&[]);
                return Did::Changed;
            }
            VK_RETURN => { if shift && self.lines { self.remember(false); self.put(&[10]); return Did::Changed; } return Did::Enter; }
            VK_ESCAPE => return Did::Escape,
            VK_A if ctrl => { self.select_all(); return Did::Moved; }
            VK_C if ctrl => return if a == b { Did::Nothing } else { Did::Copy(self.selected()) },
            VK_X if ctrl => { if a == b { return Did::Nothing; } let s = self.selected(); self.remember(false); self.put(&[]); return Did::Cut(s); }
            VK_V if ctrl => return Did::Paste,
            VK_Z | VK_Y if ctrl => {
                let redo = v == VK_Y || shift;
                let Some((t, c)) = (if redo { self.future.pop() } else { self.past.pop() }) else { return Did::Nothing };
                let now = (std::mem::replace(&mut self.t, t), self.cur);
                if redo { self.past.push(now) } else { self.future.push(now) }
                (self.cur, self.anchor, self.typing) = (c.min(self.t.len()), c.min(self.t.len()), false);
                return Did::Changed;
            }
            _ => return Did::Nothing,
        };
        self.typing = false;
        self.cur = to;
        if !shift { self.anchor = to; }
        Did::Moved
    }
    fn line_move(&self, v: VIRTUAL_KEY) -> usize {
        let Some((x, y, h)) = self.caret().map(|c| (c.0 * self.scale, c.1 * self.scale, c.2 * self.scale)) else { return self.cur };
        match v {
            VK_HOME => self.hit(self.origin.0 - 1e4, self.origin.1 + y + h / 2.0),
            VK_END => self.hit(self.origin.0 + 1e5, self.origin.1 + y + h / 2.0),
            VK_UP => if y < h * 0.5 { 0 } else { self.hit(self.origin.0 + x, self.origin.1 + y - h / 2.0) },
            _ => { let n = self.hit(self.origin.0 + x, self.origin.1 + y + h * 1.5); if n == self.cur { self.t.len() } else { n } }
        }
    }
    /// Caret position inside the layout: x, y, height.
    pub fn caret(&self) -> Option<(f32, f32, f32)> {
        let l = self.layout.as_ref()?;
        let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
        unsafe { l.HitTestTextPosition(self.cur as u32, false, &mut x, &mut y, &mut m).ok()?; }
        Some((x, y, m.height))
    }
    /// Text position under a point of the window.
    pub fn hit(&self, x: f32, y: f32) -> usize {
        let Some(l) = &self.layout else { return self.cur };
        let (mut trail, mut inside, mut m) = (false.into(), false.into(), DWRITE_HIT_TEST_METRICS::default());
        unsafe { if l.HitTestPoint((x - self.origin.0) / self.scale, (y - self.origin.1) / self.scale, &mut trail, &mut inside, &mut m).is_err() { return self.cur; } }
        (m.textPosition as usize + if trail.as_bool() { m.length as usize } else { 0 }).min(self.t.len())
    }
    pub fn mouse(&mut self, x: f32, y: f32, down: bool, double: bool, shift: bool) {
        let i = self.hit(x, y);
        self.typing = false;
        self.cur = i;
        if double { self.anchor = if i > 0 && word(self.t[i - 1]) { self.step_word(i, false) } else { i }; while self.cur < self.t.len() && word(self.t[self.cur]) { self.cur += 1; } }
        else if down && !shift { self.anchor = i; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ty(e: &mut TextEdit, s: &str) { for c in s.encode_utf16() { e.char(c); } }
    #[test]
    fn typing_like_everywhere() {
        let mut e = TextEdit::new(Act::Nothing, "", 20, true);
        ty(&mut e, "What is\u{1F31F}");
        e.key(VK_LEFT, false, false);
        assert_eq!(e.cur, 7);
        e.key(VK_DELETE, false, false);
        assert_eq!(e.text(), "What is");
        e.key(VK_BACK, true, false);
        assert_eq!(e.text(), "What ");
        e.key(VK_Z, true, false); e.key(VK_Z, true, false);
        assert_eq!(e.text(), "What is\u{1F31F}");
        e.key(VK_Y, true, false);
        assert_eq!(e.text(), "What is");
        e.select_all(); ty(&mut e, "x"); assert_eq!(e.text(), "x");
        e.paste("a\r\nb\tc\u{7}"); assert_eq!(e.text(), "xa\nb c");
        e.paste("0123456789012345678"); assert_eq!(e.t.len(), 20);
        assert_eq!(e.key(VK_RETURN, false, false), Did::Enter);
        e.key(VK_A, true, false); assert!(matches!(e.key(VK_X, true, false), Did::Cut(_))); assert_eq!(e.text(), "");
        ty(&mut e, "\u{1F468}\u{200D}\u{1F469}"); e.key(VK_LEFT, false, false); assert_eq!(e.cur, 0);
    }
}
