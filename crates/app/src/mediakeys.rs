//! The play keys of the keyboard and the small panel Windows shows with the volume.
use crate::act::Act;
use windows::core::{Result, HSTRING};
use windows::Foundation::TypedEventHandler;
use windows::Media::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;

pub struct Keys(SystemMediaTransportControls);
impl Keys {
    pub fn new(hwnd: HWND, on: impl Fn(Act) + Send + 'static) -> Result<Keys> {
        let f: ISystemMediaTransportControlsInterop = windows::core::factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        let s: SystemMediaTransportControls = unsafe { f.GetForWindow(hwnd)? };
        s.SetIsPlayEnabled(true)?;
        s.SetIsPauseEnabled(true)?;
        s.SetIsNextEnabled(true)?;
        s.SetIsPreviousEnabled(true)?;
        s.ButtonPressed(&TypedEventHandler::new(move |_, e: windows::core::Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
            if let Some(e) = e.as_ref() { match e.Button()? { SystemMediaTransportControlsButton::Play => on(Act::PlayIs(true)), SystemMediaTransportControlsButton::Pause | SystemMediaTransportControlsButton::Stop => on(Act::PlayIs(false)), SystemMediaTransportControlsButton::Next => on(Act::Next), SystemMediaTransportControlsButton::Previous => on(Act::Prev), _ => {} } }
            Ok(())
        }))?;
        Ok(Keys(s))
    }
    pub fn show(&self, title: &str, by: &str, sound: bool, playing: bool) {
        let _ = (|| -> Result<()> {
            let d = self.0.DisplayUpdater()?;
            d.SetType(if sound { MediaPlaybackType::Music } else { MediaPlaybackType::Video })?;
            if sound { let m = d.MusicProperties()?; m.SetTitle(&HSTRING::from(title))?; m.SetArtist(&HSTRING::from(by))?; } else { let m = d.VideoProperties()?; m.SetTitle(&HSTRING::from(title))?; }
            d.Update()?;
            self.0.SetPlaybackStatus(if playing { MediaPlaybackStatus::Playing } else { MediaPlaybackStatus::Paused })?;
            self.0.SetIsEnabled(true)
        })();
    }
    pub fn clear(&self) { let _ = self.0.SetPlaybackStatus(MediaPlaybackStatus::Closed); let _ = self.0.SetIsEnabled(false); }
}
