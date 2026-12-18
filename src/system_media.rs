use super::*;
use windows::{
    core::{factory, HSTRING},
    Foundation::TypedEventHandler,
    Media::*,
    Win32::{Foundation::HWND, System::WinRT::ISystemMediaTransportControlsInterop},
};

pub struct Session {
    control: SystemMediaTransportControls,
    events: Receiver<SystemMediaTransportControlsButton>,
    token: i64,
    last: Option<(String, String, bool)>,
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.control.RemoveButtonPressed(self.token);
        let _ = self.control.SetIsEnabled(false);
    }
}
impl Session {
    fn new(owner: isize, ctx: Context) -> windows::core::Result<Self> {
        let interop =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        let c: SystemMediaTransportControls = unsafe { interop.GetForWindow(HWND(owner as _))? };
        c.SetIsPlayEnabled(true)?;
        c.SetIsPauseEnabled(true)?;
        c.SetIsNextEnabled(true)?;
        c.SetIsPreviousEnabled(true)?;
        c.SetIsStopEnabled(true)?;
        let (tx, rx) = channel();
        let token = c.ButtonPressed(&TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_, args| {
            if let Some(args) = args.as_ref() {
                let _ = tx.send(args.Button()?);
                ctx.request_repaint();
            }
            Ok(())
        }))?;
        c.SetIsEnabled(true)?;
        Ok(Self {
            control: c,
            events: rx,
            token,
            last: None,
        })
    }
    fn sync(&mut self, t: &Track, playing: bool) -> windows::core::Result<()> {
        let key = (t.title.clone(), t.artist.clone(), playing);
        if self.last.as_ref() == Some(&key) {
            return Ok(());
        }
        let d = self.control.DisplayUpdater()?;
        d.SetType(MediaPlaybackType::Music)?;
        d.MusicProperties()?.SetTitle(&HSTRING::from(&t.title))?;
        d.MusicProperties()?.SetArtist(&HSTRING::from(&t.artist))?;
        d.Update()?;
        self.control.SetPlaybackStatus(if playing {
            MediaPlaybackStatus::Playing
        } else {
            MediaPlaybackStatus::Paused
        })?;
        self.last = Some(key);
        Ok(())
    }
}
impl Player {
    pub fn system_media(&mut self, ctx: &Context) {
        use SystemMediaTransportControlsButton as B;
        if self.settings.data["windows_media"] != true || self.owner == 0 || self.queue.is_empty() {
            self.system = None;
            self.media_retry = None;
            return;
        }
        if self.system.is_none() && self.media_retry.is_none_or(|t| Instant::now() >= t) {
            match Session::new(self.owner, ctx.clone()) {
                Ok(s) => self.system = Some(s),
                Err(e) => {
                    self.media_retry = Some(Instant::now() + Duration::from_secs(30));
                    self.status = format!("Windows media: {e}");
                }
            }
        }
        if let Some(s) = self.system.as_mut() {
            if let Some(t) = self.queue.get(self.index) {
                let _ = s.sync(&self.lastfm.edited(t), self.start.is_some());
            }
            if let Ok(b) = s.events.try_recv() {
                match b {
                    B::Next => self.advance(false),
                    B::Previous => self.play(self.index.saturating_sub(1)),
                    B::Pause => self.pause(),
                    B::Stop => {
                        self.stop();
                        self.resolve = None;
                        self.offset = 0.;
                    }
                    B::Play if self.start.is_none() => {
                        if self.source.is_empty() {
                            self.play(self.index)
                        } else {
                            self.resume()
                        }
                    }
                    _ => (),
                }
            }
        }
    }
}
