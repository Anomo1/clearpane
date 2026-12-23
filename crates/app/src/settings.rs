//! One small file in the app's own folder.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    /// "dark", "light" or "system"
    pub theme: String,
    pub stay_ready: bool,
    /// The wheel changes the file instead of the zoom.
    pub wheel_next: bool,
    pub feel: u8,
    pub zoom_speed: f64,
    /// Overview cache for huge images, in GB. 0 switches it off.
    pub cache_gb: f64,
    pub cache_dir: Option<PathBuf>,
    pub volume: f64,
    pub autoplay: bool,
    /// long videos continue where they stopped
    pub resume: bool,
    pub loop_short: bool,
    /// "same", "jpg" or "png"
    pub save_as: String,
    pub save_quality: f64,
    pub info: bool,
    pub strip: bool,
    /// The line about the default viewer was shown once.
    pub asked_default: bool,
    /// The player is kept warm for people who watch videos, and only for them.
    pub seen_video: bool,
    /// Another file opens in the window that is there, instead of one of its own.
    pub one_window: bool,
    /// Songs and films take the place of the one that plays, like in other players.
    pub one_player: bool,
    /// Zoom and place stay when the next photo comes.
    pub keep_view: bool,
    /// "explorer", "name", "newest", "oldest", "largest" or "mixed"
    pub order: String,
    /// seconds a photo stays in a slideshow
    pub show_secs: f64,
    pub show_mixed: bool,
    /// Where photos were moved and copied to last.
    pub move_to: Option<PathBuf>,
    pub copy_to: Option<PathBuf>,
    /// How big the pictures of the overview are.
    pub grid: f32,
    /// what converting did last
    pub convert: Convert,
    /// "" is the language of Windows.
    pub language: String,
    /// left, top, width, height, maximised
    pub window: Option<(i32, i32, i32, i32, bool)>,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct Convert { /// "jpg", "png" or "webp"
    pub kind: String, /// longest side, 0 = as it is
    pub side: u32, /// leave the camera's notes out
    pub strip: bool, /// into a folder of their own
    pub sub: bool }
impl Default for Convert { fn default() -> Self { Convert { kind: "jpg".into(), side: 0, strip: false, sub: false } } }
impl Default for Settings { fn default() -> Self { Settings { theme: "dark".into(), stay_ready: true, wheel_next: false, feel: 0, zoom_speed: 1.0, cache_gb: 3.0, cache_dir: None, volume: 80.0, autoplay: true, resume: true, loop_short: true, save_as: "same".into(), save_quality: 92.0, info: false, strip: false, asked_default: false, seen_video: false, one_window: false, one_player: true, keep_view: false, order: "explorer".into(), show_secs: 5.0, show_mixed: false, move_to: None, copy_to: None, grid: 180.0, convert: Convert::default(), language: String::new(), window: None } } }

pub fn dir() -> PathBuf {
    let d = std::env::var_os("CLEARPANE_DATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Clearpane"));
    let _ = std::fs::create_dir_all(&d);
    d
}
/// Writes next to the target and swaps, so a crash never leaves half a file.
pub fn write(name: &str, data: &[u8]) -> std::io::Result<()> {
    let (p, t) = (dir().join(name), dir().join(format!("{name}.new")));
    std::fs::write(&t, data)?;
    std::fs::rename(&t, &p)
}
impl Settings {
    pub fn load() -> Settings { std::fs::read(dir().join("settings.json")).ok().map_or_else(Settings::default, |b| Settings::read(&b)) }
    /// One value that makes no sense costs that value, not all the others.
    fn read(b: &[u8]) -> Settings {
        if let Ok(s) = serde_json::from_slice(b) { return s; }
        let (Ok(serde_json::Value::Object(m)), Ok(mut good)) = (serde_json::from_slice(b), serde_json::to_value(Settings::default())) else { return Settings::default() };
        for (k, v) in m { let mut t = good.clone(); t[&k] = v; if serde_json::from_value::<Settings>(t.clone()).is_ok() { good = t; } }
        serde_json::from_value(good).unwrap_or_default()
    }
    pub fn overviews(&self) -> PathBuf { self.cache_dir.clone().unwrap_or_else(|| dir().join("overviews")) }
    pub fn limits(&self) -> cp_core::cache::Limits { cp_core::cache::Limits { max: (self.cache_gb.max(0.0) * 1073741824.0) as u64, ..Default::default() } }
    /// Writes what was changed here since `base`. What other windows changed meanwhile stays.
    pub fn save(&self, base: &mut Settings) {
        let _one = crate::win::lock();
        let (Ok(mut disk), Ok(old), Ok(new)) = (serde_json::to_value(Settings::load()), serde_json::to_value(&*base), serde_json::to_value(self)) else { return };
        for (k, v) in new.as_object().into_iter().flatten() { if old.get(k) != Some(v) { disk[k] = v.clone(); } }
        if let Ok(b) = serde_json::to_vec_pretty(&disk) { if write("settings.json", &b).is_ok() { *base = self.clone(); } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_bad_value() {
        let s = Settings::read(br#"{"volume": 33.0, "grid": "big", "theme": "light", "later": 1}"#);
        assert_eq!((s.volume, s.grid, s.theme.as_str()), (33.0, 180.0, "light"));
        assert_eq!(Settings::read(b"{ half"), Settings::default());
    }
}
