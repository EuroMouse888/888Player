use super::*;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
#[derive(Default)]
struct Streams {
    audio: String,
    video: Vec<(u32, bool, String)>,
}
type Entry = Arc<OnceLock<Result<Streams, String>>>;
static CACHE: LazyLock<Mutex<HashMap<String, (Instant, Entry)>>> = LazyLock::new(Default::default);
fn parse_formats(doc: &Value) -> Result<Streams, String> {
    let mut list = Streams::default();
    let direct = |s: &str| s.starts_with("https://") || s.starts_with("http://");
    list.audio = doc["url"]
        .as_str()
        .filter(|s| direct(s))
        .unwrap_or_default()
        .into();
    for f in doc["formats"].as_array().into_iter().flatten() {
        let Some(url) = f["url"].as_str().filter(|s| direct(s)) else {
            continue;
        };
        if f["has_drm"] == true || f["vcodec"] == "none" {
            continue;
        }
        let Some(h) = f["height"].as_u64() else {
            continue;
        };
        let plain = matches!(f["protocol"].as_str(), Some("https" | "http"));
        list.video.push((h as u32, plain, url.to_owned()));
    }
    if list.audio.is_empty() {
        return Err("No audio URL in YouTube response".into());
    }
    Ok(list)
}
fn select(list: &Streams, height: u32) -> Option<String> {
    if height == 0 {
        return Some(list.audio.clone());
    }
    list.video
        .iter()
        .max_by_key(|(h, direct, _)| {
            (
                *h <= height,
                if *h <= height { *h } else { u32::MAX - *h },
                *direct,
            )
        })
        .map(|(_, _, url)| url.clone())
}
pub fn forget(link: &str) {
    CACHE.lock().unwrap().remove(link);
}
fn authenticated(link: &str) -> Result<String, String> {
    use std::{io::Write, process::Stdio};
    let id = link.strip_prefix(music::VIDEO).unwrap_or_default();
    if id.len() != 11 || !id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')) {
        return Err("Invalid video ID".into());
    }
    let cookie = music::playback_cookie().ok_or("Sign in to YouTube Music in 888Player with an age-verified account.")?;
    // Populate the extractor's domain-scoped jar in memory. Never log the session.
    let mut child = cmd("python")
        .args(["-P", "-c", include_str!("../tools/session_stream.py"), link])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(|_| "Python with yt-dlp is required for signed-in playback")?;
    let sent = child.stdin.take().unwrap().write_all(cookie.as_bytes());
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if sent.is_err() { return Err("Cannot pass session to yt-dlp".into()); }
    if !output.status.success() {
        return Err(match output.status.code() {
            Some(2) => "YouTube requires age verification. Check the account signed in to 888Player.",
            Some(3) => "No playable format. Check Deno and yt-dlp-ejs.",
            Some(4) => "Network error contacting YouTube.",
            Some(5) => "YouTube did not accept the saved session. Sign in again in 888Player.",
            Some(6) => "yt-dlp is missing from Python.",
            Some(7) => "YouTube returned HTTP 403.",
            _ => "yt-dlp could not extract this video.",
        }.into());
    }
    String::from_utf8(output.stdout).map_err(|_| "Invalid stream metadata".into())
}
pub fn lookup(link: &str, height: u32) -> Result<String, String> {
    if !link.starts_with(music::VIDEO) {
        return Ok(link.into());
    }
    let slot = {
        let mut cache = CACHE.lock().unwrap();
        cache.retain(|_, (time, _)| time.elapsed() < Duration::from_secs(600));
        if cache.len() > 24 {
            cache.retain(|_, (time, _)| time.elapsed() < Duration::from_secs(90))
        }
        cache
            .entry(link.to_string())
            .or_insert_with(|| (Instant::now(), Default::default()))
            .1
            .clone()
    };
    let result = slot.get_or_init(|| {
        let args = &[
                "--no-playlist",
                "--retries",
                "1",
                "--extractor-retries",
                "1",
                "--skip-download",
                "-f",
                "bestaudio/best",
                "-j",
            ];
        let text = match extract(args, link) {
            Err(e) if e.to_lowercase().contains("confirm your age") => {
                authenticated(link).map_err(|why| format!("YouTube session: {why}"))?
            }
            other => other?,
        };
        let doc = serde_json::from_str(&text).map_err(|_| "Invalid stream metadata".to_string())?;
        parse_formats(&doc)
    });
    match result {
        Ok(list) => select(list, height).ok_or("No video stream found".into()),
        Err(e) => { forget(link); Err(e.clone()) },
    }
}
pub(super) struct PendingAudio {
    rx: Receiver<Result<String, String>>,
    since: Instant,
}
impl PendingAudio {
    pub(super) fn new(url: String) -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(lookup(&url, 0));
        });
        Self { rx, since: Instant::now() }
    }
    pub(super) fn poll(&self) -> Option<Result<String, String>> {
        match self.rx.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Disconnected) => Some(Err("Audio lookup stopped".into())),
            Err(TryRecvError::Empty) if self.since.elapsed() >= Duration::from_secs(25) =>
                Some(Err("Audio lookup timed out".into())),
            Err(TryRecvError::Empty) => None,
        }
    }
}

#[derive(Default)]
pub struct Recovery {
    attempts: usize,
    progress: Option<(Instant, f32)>,

}
impl Player {
    // A successful decoder EOF is more reliable than an estimated YouTube duration.
    // A failed decoder must have played nearly the entire known track.
    pub(super) fn reached_end(&self, clean: bool) -> bool {
        self.queue.get(self.index).is_some_and(|t| {
            clean || (t.len > 0. && self.offset >= t.len - (t.len * 0.03).min(4.))
        })
    }
    pub fn monitor(&mut self) {
        if self.start.is_none() {
            self.recovery.progress = None;
            return;
        }
        let at = self.pos();
        let Some(track) = self.queue.get(self.index) else {
            return;
        };
        if !track.url.starts_with(music::VIDEO) {
            return;
        }
        let state = self.recovery.progress.get_or_insert((Instant::now(), at));
        if at > state.1 {
            *state = (Instant::now(), at)
        } else if state.0.elapsed() > Duration::from_secs(18) {
            self.stop();
            if self.repeat != 0 && self.reached_end(false) {
                self.advance(true)
            } else {
                self.recover("Audio stream stalled".into())
            }
        }
    }
    pub fn recover(&mut self, error: String) {
        let Some(t) = self.queue.get(self.index) else {
            self.status = error;
            return;
        };
        self.recovery.progress = None;
        if error.starts_with("YouTube session:") {
            self.fallback(error);
            return;
        }
        if t.url.starts_with(music::VIDEO) && self.recovery.attempts < 3 {
            self.recovery.attempts += 1;
            let link = t.url.clone();
            forget(&link);
            self.source.clear();
            self.video.stop();
            self.status = format!(
                "Reconnecting at {} ({}/3)",
                clock(self.offset),
                self.recovery.attempts
            );
            if self.theme.data["video_panel"]["visible"] == true {
                self.video.prepare_at(&link, self.theme.height())
            }
            self.resolve = Some(PendingAudio::new(link));
        } else {
            self.fallback(error)
        }
    }
}
#[test]
fn pending_audio_never_waits_forever() {
    let (tx, rx) = channel();
    let mut request = PendingAudio { rx, since: Instant::now() };
    assert!(request.poll().is_none());
    request.since -= Duration::from_secs(26);
    assert!(matches!(request.poll(), Some(Err(_))));
    drop(tx);
    request.since = Instant::now();
    assert!(matches!(request.poll(), Some(Err(_))));
}

#[test]
fn repeat_handles_duration_mismatch_and_late_errors() {
    let mut p = Player::default();
    p.queue.push(Track { len: 180., ..Default::default() });
    p.offset = 172.;
    assert!(p.reached_end(true));
    assert!(!p.reached_end(false));
    p.offset = 179.;
    assert!(p.reached_end(false));
    p.queue[0].len = 0.;
    assert!(!p.reached_end(false));
}
#[test]
fn formats_select_closest_resolution() {
    let doc = serde_json::json!({"url":"https://audio","formats":[{"height":360,"url":"https://small"},{"height":1080,"url":"https://full"},{"height":720,"url":"https://hd"}]});
    let list = parse_formats(&doc).unwrap();
    assert_eq!(select(&list, 0).unwrap(), "https://audio");
    assert_eq!(select(&list, 1080).unwrap(), "https://full");
    assert_eq!(select(&list, 900).unwrap(), "https://hd");
    assert_eq!(select(&list, 144).unwrap(), "https://small");
}
