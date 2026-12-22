//! Every word on the screen in other languages. The program itself speaks English, and the painter looks each text up just before drawing it.
//! `lang/strings.txt` has one line for each text. `{}` stands for a part that changes, `{#}` for one that starts with a digit, `{*}` for a word that is translated too.
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::OnceLock;

/// The code, and the name people know their own language by.
pub const LANGS: [(&str, &str); 9] = [("en", "English"), ("es", "Español"), ("fr", "Français"), ("de", "Deutsch"), ("nl", "Nederlands"), ("pt", "Português"), ("zh", "简体中文"), ("ja", "日本語"), ("ru", "Русский")];

struct Pattern { parts: Vec<&'static str>, digit: Vec<bool>, word: Vec<bool>, row: usize }
struct Table { rows: Vec<Vec<&'static str>>, exact: HashMap<&'static str, usize>, patterns: Vec<Pattern> }
fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let rows: Vec<Vec<&str>> = include_str!("../lang/strings.txt").lines().filter(|l| !l.is_empty()).map(|l| l.split('¦').collect()).collect();
        let (mut exact, mut patterns) = (HashMap::new(), Vec::new());
        for (row, r) in rows.iter().enumerate().skip(1) {
            if !r[0].contains('{') { exact.insert(r[0], row); continue; }
            let (mut parts, mut digit, mut word, mut s) = (Vec::new(), Vec::new(), Vec::new(), r[0]);
            while let Some(i) = s.find('{') { let e = i + s[i..].find('}').unwrap_or(0); parts.push(&s[..i]); digit.push(&s[i..=e] == "{#}"); word.push(&s[i..=e] == "{*}"); s = &s[e + 1..]; }
            parts.push(s);
            patterns.push(Pattern { parts, digit, word, row });
        }
        // The one that says the most comes first: "{#} files are deleted" before "{} is deleted".
        patterns.sort_by_key(|p| std::cmp::Reverse((p.parts.iter().map(|s| s.len()).sum::<usize>(), p.digit.iter().filter(|d| **d).count())));
        Table { rows, exact, patterns }
    })
}
impl Pattern {
    fn read<'a>(&self, s: &'a str) -> Option<Vec<&'a str>> {
        let n = self.digit.len();
        let mut rest = s.strip_prefix(self.parts[0])?;
        let mut v = Vec::with_capacity(n);
        for i in 0..n {
            let next = self.parts[i + 1];
            let end = if i + 1 == n { if !rest.ends_with(next) { return None; } rest.len() - next.len() } else { rest.find(next)? };
            let got = &rest[..end];
            if got.is_empty() || self.digit[i] && (!got.starts_with(|c: char| c.is_ascii_digit()) || got.contains(|c: char| c.is_alphabetic())) { return None; }
            v.push(got);
            rest = &rest[end + next.len()..];
        }
        Some(v)
    }
}

/// `s` in language number `l`. None: nobody translated it.
fn look(s: &str, l: usize) -> Option<String> {
    let t = table();
    if let Some(r) = t.exact.get(s) { return Some(t.rows[*r][l].to_string()); }
    // "Look: Dark" is made of two of them.
    if let Some((a, b)) = s.split_once(": ") { if let Some(r) = t.exact.get(a) { return Some(format!("{}: {}", t.rows[*r][l], look(b, l).unwrap_or_else(|| b.into()))); } }
    let (p, v) = t.patterns.iter().find_map(|p| Some((p, p.read(s)?)))?;
    // A reason inside is a sentence of its own. Everything else is a name or a number and stays.
    let v: Vec<String> = v.iter().zip(&p.word).map(|(x, w)| (*w || x.ends_with('.')).then(|| look(x, l)).flatten().unwrap_or_else(|| x.to_string())).collect();
    let (mut out, mut rest, mut n) = (String::new(), t.rows[p.row][l], 0);
    while let Some(i) = rest.find('{') {
        let e = i + rest[i..].find('}')?;
        out.push_str(&rest[..i]);
        out.push_str(&v[rest[i + 1..e].parse::<usize>().map_or(n, |k| k - 1)]);
        n += 1;
        rest = &rest[e + 1..];
    }
    Some(out + rest)
}

static NOW: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    /// what was looked up already, in which language
    static MEMO: RefCell<(usize, HashMap<String, Option<String>>)> = RefCell::new((0, HashMap::new()));
    static CUT: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}
/// What Windows speaks. English when it is a language we do not have.
fn windows() -> usize {
    let id = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
    // Taiwan, Hong Kong and Macau write other characters.
    if [0x0404, 0x0c04, 0x1404].contains(&id) { return 0; }
    match id & 0x3ff { 0x0a => 1, 0x0c => 2, 0x07 => 3, 0x13 => 4, 0x16 => 5, 0x04 => 6, 0x11 => 7, 0x19 => 8, _ => 0 }
}
/// "" is the language of Windows.
pub fn choose(code: &str) {
    let l = std::env::var("CLEARPANE_LANG").ok().filter(|_| code.is_empty()).unwrap_or_else(|| code.into());
    NOW.store(LANGS.iter().position(|x| x.0 == l).unwrap_or_else(windows), Relaxed);
}
pub fn now() -> &'static str { LANGS[NOW.load(Relaxed)].0 }
/// For the fonts: Chinese and Japanese draw the same character differently.
pub fn locale() -> &'static str { ["en-us", "es-es", "fr-fr", "de-de", "nl-nl", "pt-br", "zh-cn", "ja-jp", "ru-ru"][NOW.load(Relaxed)] }
/// Dates follow Windows, unless it writes them in another language than this window speaks.
pub fn dates() -> Option<windows::core::HSTRING> {
    let mut b = [0u16; 85];
    let n = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut b) }.max(1) as usize - 1;
    (now() != "en" && !String::from_utf16_lossy(&b[..n]).to_lowercase().starts_with(now())).then(|| locale().into())
}
/// Words that did not fit where they stand. Tests ask for them.
pub fn cut(s: &str) { CUT.with(|c| { let mut c = c.borrow_mut(); if c.len() < 500 && !c.iter().any(|x| x == s) { c.push(s.into()); } }) }
pub fn cuts() -> Vec<String> { CUT.with(|c| std::mem::take(&mut *c.borrow_mut())) }
/// The same text in the language of this window.
pub fn tr(s: &str) -> Cow<'_, str> {
    let l = NOW.load(Relaxed);
    if l == 0 { if log().is_some() { missing(s); } return Cow::Borrowed(s); }
    if !s.contains(|c: char| c.is_ascii_alphabetic()) { return Cow::Borrowed(s); }
    let t = MEMO.with(|m| {
        let mut m = m.borrow_mut();
        if m.0 != l || m.1.len() > 2000 { *m = (l, HashMap::new()); }
        if let Some(t) = m.1.get(s) { return t.clone(); }
        let t = look(s, l);
        m.1.insert(s.into(), t.clone());
        t
    });
    t.map_or(Cow::Borrowed(s), Cow::Owned)
}

/// Tests write down every text that has no translation yet.
fn log() -> Option<&'static str> { static L: OnceLock<Option<String>> = OnceLock::new(); L.get_or_init(|| std::env::var("CLEARPANE_LANGLOG").ok()).as_deref() }
fn missing(s: &str) {
    let Some(f) = log() else { return };
    if !s.contains(|c: char| c.is_ascii_alphabetic()) || MEMO.with(|m| m.borrow_mut().1.insert(s.into(), None).is_some()) || look(s, 1).is_some() { return; }
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(f) { let _ = f.write_all(format!("{}\n", s.replace('\n', " ")).as_bytes()); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_line_is_whole() {
        let t = table();
        let holes = |s: &str| s.matches('{').count();
        for r in &t.rows {
            assert_eq!(r.len(), LANGS.len(), "{r:?}");
            for x in r { assert!(!x.trim().is_empty() && holes(x) == holes(r[0]), "{r:?}: {x}"); }
        }
        assert_eq!(t.exact.len() + t.patterns.len() + 1, t.rows.len(), "a text stands there twice");
    }
    #[test]
    fn twice_is_the_same_as_once() {
        for r in &table().rows { for l in 1..LANGS.len() { let a = r[l]; if !a.contains('{') { if let Some(b) = look(a, l) { assert_eq!(a, b, "{}", LANGS[l].0); } } } }
    }
    #[test]
    fn changing_parts() {
        assert_eq!(look("3 of 12", 3).unwrap(), "3 von 12");
        assert_eq!(look("3 of 12", 6).unwrap(), "3 / 12");
        assert_eq!(look("a is in b.jpg is in Holiday now", 3).unwrap(), "a ist jetzt in b.jpg is in Holiday");
        assert_eq!(look("12 files are deleted", 4).unwrap(), "12 bestanden verwijderd");
        assert_eq!(look("Could not move x.jpg. There is already a file with this name.", 3).unwrap(), "x.jpg konnte nicht verschoben werden. Es gibt schon eine Datei mit diesem Namen.");
        assert_eq!(look("Look: Dark", 3).unwrap(), "Aussehen: Dunkel");
        assert_eq!(look("Save as Picture", 3).unwrap(), "Speichern als Bild");
        assert_eq!(look("cat.jpg", 3), None);
    }
}
