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
    last: Option<(String, String, MediaPlaybackStatus)>,
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.control.RemoveButtonPressed(self.token);
        let _ = self.control.SetIsEnabled(false);
    }
}
impl Session {
    pub(super) fn discard_previous_commands(&self) {
        while self.events.try_recv().is_ok() {}
    }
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
    fn sync(&mut self, t: &Track, status: MediaPlaybackStatus) -> windows::core::Result<()> {
        let key = (t.title.clone(), t.artist.clone(), status);
        if self.last.as_ref() == Some(&key) {
            return Ok(());
        }
        let d = self.control.DisplayUpdater()?;
        d.SetType(MediaPlaybackType::Music)?;
        d.MusicProperties()?.SetTitle(&HSTRING::from(&t.title))?;
        d.MusicProperties()?.SetArtist(&HSTRING::from(&t.artist))?;
        d.Update()?;
        self.control.SetPlaybackStatus(status)?;
        self.last = Some(key);
        Ok(())
    }
}
impl Player {
    pub(super) fn media_pause(&mut self) {
        if (!self.starting() && self.start.is_some()) || (self.offset > 0. && self.retry_audio.is_some()) {
            streams::trace("windows_pause");
            self.pause();
        }
    }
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
        let status = if self.starting() { MediaPlaybackStatus::Changing }
            else if self.start.is_some() { MediaPlaybackStatus::Playing }
            else if self.manually_paused { MediaPlaybackStatus::Paused }
            else { MediaPlaybackStatus::Stopped };
        if let Some(s) = self.system.as_mut() {
            if let Some(t) = self.queue.get(self.index) {
                let _ = s.sync(&self.lastfm.edited(t), status);
            }
            if let Ok(b) = s.events.try_recv() {
                match b {
                    B::Next => self.advance(false),
                    B::Previous => self.play(self.index.saturating_sub(1)),
                    B::Pause => self.media_pause(),
                    B::Stop => {
                        streams::trace("windows_stop");
                        self.stop();
                        self.resolve = None;
                        self.offset = 0.;
                    }
                    B::Play if self.start.is_none() && !self.loading() => {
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
