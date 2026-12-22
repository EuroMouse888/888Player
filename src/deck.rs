use super::*;
use audio::{Audio, Prepared};
use std::collections::HashMap;

#[derive(Default)]
pub struct Deck {
    pending: HashMap<String, Receiver<Prepared>>,
    ready: HashMap<String, Prepared>,
    pub incoming: Option<(usize, String, String, Audio)>,
    pub equalizer: bool,
    pub shuffle_target: Option<usize>,
}
impl Deck {
    fn warm(&mut self, urls: &[&str], rate: u32) {
        self.pending.retain(|url, _| urls.contains(&url.as_str()));
        self.ready.retain(|url, _| urls.contains(&url.as_str()));
        for &url in urls {
            if self.ready.contains_key(url) {
                continue;
            }
            if let Some(rx) = self.pending.get(url) {
                if let Ok(p) = rx.try_recv() {
                    self.ready.insert(url.to_owned(), p);
                }
                continue;
            }
            let (tx, rx) = channel();
            self.pending.insert(url.to_owned(), rx);
            let url = url.to_owned();
            std::thread::spawn(move || {
                if let Ok(source) = streams::lookup(&url, 0) {
                    if let Ok(p) = Prepared::new(source, 0., rate) {
                        let _ = tx.send(p);
                    }
                }
            });
        }
    }
    pub fn clear(&mut self) {
        self.pending.clear();
        self.ready.clear();
        self.incoming = None;
        self.shuffle_target = None;
    }
    pub fn take(&mut self, url: &str) -> Option<Prepared> {
        self.ready
            .remove(url)
            .or_else(|| self.pending.remove(url)?.try_recv().ok())
    }
}
impl Player {
    pub fn eq_values(&self) -> [f32; 5] {
        std::array::from_fn(|i| {
            self.settings.data["equalizer"][i]
                .as_f64()
                .unwrap_or(0.)
                .clamp(-12., 12.) as f32
        })
    }
    pub fn equalizer_ui(&mut self, ctx: &Context) {
        let mut gains = self.eq_values();
        let before = gains;
        desktop::dialog(
            ctx,
            "Equalizer",
            &mut self.deck.equalizer,
            [380., 320.],
            |ui| {
                ui.heading(crate::tr("Equalizer"));
                ui.horizontal(|ui| {
                    for (label, v) in [
                        ("Flat", [0.; 5]),
                        ("Bass", [6., 3., 0., 0., 1.]),
                        ("Voice", [-3., 0., 3., 4., 1.]),
                        ("Bright", [0., -1., 0., 3., 5.]),
                    ] {
                        if ui.button(tr(label)).clicked() {
                            gains = v
                        }
                    }
                });
                for (g, f) in gains
                    .iter_mut()
                    .zip(["60 Hz", "250 Hz", "1 kHz", "4 kHz", "12 kHz"])
                {
                    ui.add(
                        Slider::new(g, -12.0..=12.0)
                            .step_by(0.5)
                            .suffix(" dB")
                            .text(f),
                    );
                }
            },
        );
        if gains != before {
            self.settings.data["equalizer"] = serde_json::json!(gains);
            self.settings.changed = Some(Instant::now());
        }
    }
    pub fn transition(&mut self) {
        let Some(audio) = self.audio.as_ref() else {
            return;
        };
        let gains = self.eq_values();
        audio.eq(gains);
        let n = self.queue.len();
        if self.index >= n {
            return;
        }
        let mut next = if self.index + 1 < n {
            Some(self.index + 1)
        } else if self.repeat == 1 {
            Some(0)
        } else {
            None
        };
        if self.shuffle && n > 1 {
            let i = *self.deck.shuffle_target.get_or_insert_with(|| {
                (self.index
                    + 1
                    + std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .subsec_nanos() as usize
                        % (n - 1))
                    % n
            });
            if i < n && i != self.index {
                next = Some(i)
            } else {
                self.deck.shuffle_target = None;
            }
        } else {
            self.deck.shuffle_target = None
        }
        let mut urls = [""; 3];
        let mut count = 0;
        for i in [next, self.index.checked_sub(1), Some(self.index + 1)]
            .into_iter()
            .flatten()
        {
            if let Some(t) = self.queue.get(i) {
                // Previous online tracks already have a cached URL. Only run
                // a speculative network decoder for the actual next track.
                if Some(i) != next && t.url.starts_with("http") { continue; }
                if t.url != self.queue[self.index].url && !urls.contains(&t.url.as_str()) {
                    urls[count] = t.url.as_str();
                    count += 1;
                }
            }
        }
        let seconds = self.settings.data["fade_seconds"]
            .as_f64()
            .unwrap_or(5.)
            .clamp(1., 15.) as f32;
        let left = self.queue[self.index].len - self.pos();
        let fade = self.settings.data["crossfade"] == true
            && self.repeat != 2
            && n > 1
            && self.queue[self.index].len > 0.;
        if !fade
            || self.deck.incoming.as_ref().is_some_and(|(i, url, _, _)| {
                Some(*i) != next || self.queue.get(*i).is_none_or(|t| t.url != *url)
            })
        {
            self.deck.incoming = None;
        }
        let mut kept = 0;
        for i in 0..count {
            let url = urls[i];
            if self.deck.incoming.as_ref().is_some_and(|(_, incoming, _, _)| incoming == url) {continue;}
            if self.settings.data["preload"] == false
                && !(fade && left < seconds + 6. && next.is_some_and(|i| self.queue[i].url == url)) {continue;}
            urls[kept] = url;
            kept += 1;
        }
        // Let the active network decoder start before launching more downloads.
        if !self.source.starts_with("http") || audio.position() >= 0.35
            || (self.queue[self.index].len > 0. && left <= seconds + 6.)
        {
            self.deck.warm(&urls[..kept], audio.rate());
        }
        if fade
            && self.deck.incoming.is_none()
            && self.start.is_some()
            && left > 0.
            && left <= seconds.min(self.queue[self.index].len * 0.5)
        {
            if let Some(i) = next {
                let t = &self.queue[i];
                if t.len <= 0. || left < t.len * 0.5 {
                    if let Some(p) = self.deck.take(&t.url) {
                        let source = p.source.clone();
                        if let Ok(a) = Audio::start(&source, 0., 0., Some(p)) {
                            self.deck.incoming = Some((i, t.url.clone(), source, a));
                        }
                    }
                }
            }
        }
        let mut gain = 1.;
        if let Some((_, _, _, a)) = &mut self.deck.incoming {
            a.eq(gains);
            if a.finished().is_some() {
                self.deck.incoming = None;
            } else {
                let x = a.position() / (a.position() + left.max(0.)).max(0.001);
                gain = (1. - x).max(0.).sqrt();
                a.volume(self.volume * x.sqrt());
            }
        }
        audio.volume(self.volume * gain);
    }
    pub fn promote(&mut self) -> bool {
        let Some((i, _, source, a)) = self.deck.incoming.take() else {
            return false;
        };
        self.stop();
        self.lastfm.reset();
        self.recovery = Default::default();
        self.index = i;
        self.source = source;
        self.offset = 0.;
        self.start = Some(Instant::now());
        a.volume(self.volume);
        self.audio = Some(a);
        self.video_initial = None;
        true
    }
}

#[test]
#[ignore = "Uses a Windows audio device with a silent test track"]
fn failed_preload_autoplays_on_selection() {
    let path = std::env::temp_dir().join(format!("888-preload-{}.wav", std::process::id()));
    let url = path.to_string_lossy().to_string();
    let mut p = Player::default();
    p.volume = 0.;
    p.results.push(Track {url:url.clone(),len:2.,..Default::default()});
    // The file is unavailable during preload and becomes available before selection.
    use cpal::traits::{HostTrait, DeviceTrait};
    let rate = cpal::default_host().default_output_device().unwrap().default_output_config().unwrap().sample_rate();
    let failed = Prepared::new(url.clone(),0.,rate).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(cmd("ffmpeg").args(["-nostdin","-loglevel","error","-f","lavfi","-i",
        "anullsrc=r=48000:cl=stereo","-t","2","-y",&url]).status().unwrap().success());
    p.deck.ready.insert(url,failed);
    p.select_track(0,false);
    assert!(p.audio.is_some());
    let deadline = Instant::now()+Duration::from_secs(4);
    while p.pos() < 0.1 && Instant::now() < deadline {
        p.poll();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(p.pos() >= 0.1 && p.start.is_some());
    p.clear_queue();
    std::fs::remove_file(path).unwrap();
}
#[test]
#[ignore = "Uses a Windows audio device with silent test tracks"]
fn silent_transition() {
    let dir = std::env::temp_dir().join(format!("888-audio-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Player::default();
    p.settings.data = serde_json::json!({"crossfade":true,"fade_seconds":1.0,"preload":true});
    for i in 0..3 {
        let path = dir.join(format!("{i}.wav"));
        assert!(cmd("ffmpeg")
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=48000:cl=stereo",
                "-t",
                "4"
            ])
            .arg(&path)
            .status()
            .unwrap()
            .success());
        p.queue.push(Track {
            url: path.to_string_lossy().to_string(),
            len: 4.,
            ..Default::default()
        });
    }
    p.results = std::mem::take(&mut p.queue);
    let start = Instant::now();
    p.select_track(1, false);
    let mut first_audio = None;
    let mut warm = false;
    let mut overlap = false;
    while start.elapsed() < Duration::from_secs(10) && p.index == 1 {
        p.poll();
        if p.index == 1 && p.pos() > 0. && first_audio.is_none() {
            first_audio = Some(start.elapsed());
            println!("List selection to first audio: {:?}", first_audio.unwrap());
        }
        warm |= p.deck.ready.len() == 2;
        overlap |= p
            .deck
            .incoming
            .as_ref()
            .is_some_and(|(_, _, _, a)| a.position() > 0.2);
        std::thread::sleep(Duration::from_millis(12));
    }
    assert!(first_audio.is_some(), "Selection did not start playback: {}", p.status);
    assert!(warm, "Preload failed: {}", p.status);
    assert!(overlap, "No overlap: {}", p.status);
    assert_eq!(p.index, 2);
    assert!(p.pos() > 0.25);
    p.clear_queue();
    for i in 0..3 {
        let _ = std::fs::remove_file(dir.join(format!("{i}.wav")));
    }
    let _ = std::fs::remove_dir(dir);
}
