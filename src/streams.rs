use super::*;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
#[derive(Clone, Default)]
struct Streams {
    duration: Option<f32>,
    audio: String,
    segmented: Option<String>,
    combined: Option<String>,
    video: Vec<(u32, bool, String, Option<f32>)>,
}
type Entry = Arc<OnceLock<Result<Streams, String>>>;
static CACHE: LazyLock<Mutex<HashMap<String, (Instant, Entry)>>> = LazyLock::new(Default::default);
const URL_TTL: Duration = Duration::from_secs(30 * 60);
// Only fixed event names and elapsed milliseconds. Never include a URL,
// command line, error body, account identifier or song metadata.
pub(super) fn trace(event: &'static str) {
    #[cfg(not(test))]
    {
        use std::io::Write;
        static LOG: OnceLock<Option<(Instant,Mutex<std::fs::File>)>> = OnceLock::new();
        if let Some((epoch,file)) = LOG.get_or_init(|| {
            let path = settings::location("playback.log");
            let file = std::fs::OpenOptions::new().create(true).append(true).open(path).ok()?;
            Some((Instant::now(),Mutex::new(file)))
        }) {
            if let Ok(mut f) = file.lock() {
                if f.metadata().is_ok_and(|m| m.len()>65536) { let _=f.set_len(0); }
                let _=writeln!(f,"{} {} {}",std::process::id(),epoch.elapsed().as_millis(),event);
            }
        }
    }
    #[cfg(test)]
    println!("{event}");
}
// One warm interpreter, with a second created on demand when a preload
// is already resolving another track. Neither blocks the UI.
struct Extractor {
    child: Child,
    replies: Receiver<String>,
    last: Instant,
}
impl Drop for Extractor {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Extractor {
    fn start(signed:bool) -> Option<Self> {
        use std::{io::{BufRead, BufReader}, process::Stdio};
        let script=if signed { include_str!("../tools/session_stream.py") }else{ include_str!("../tools/stream_worker.py") };
        let mut child = cmd("python")
            .args(["-I", "-u", "-c", script,"--worker"])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
            .spawn().ok()?;
        let output = child.stdout.take()?;
        let (tx, replies) = sync_channel(1);
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if tx.send(line).is_err() { break; }
            }
        });
        Some(Self { child, replies, last: Instant::now() })
    }
    fn request(&mut self, id: &str) -> Option<Value> {
        use std::io::Write;
        writeln!(self.child.stdin.as_mut()?, "{id}").ok()?;
        let line = self.replies.recv_timeout(Duration::from_secs(12)).ok()?;
        self.last = Instant::now();
        serde_json::from_str(&line).ok()
    }
}
static WORKER: Mutex<Option<Extractor>> = Mutex::new(None);
static OVERFLOW: Mutex<Option<Extractor>> = Mutex::new(None);
// The pool belongs to one login. A checked-out process can only return
// to its original pool, even when accounts change during a request.
type SignedPool=Arc<Mutex<Vec<Extractor>>>;
static SIGNED: LazyLock<Mutex<SignedPool>>=LazyLock::new(Default::default);
pub(super) fn warm_extractor() {
    if music::signed_in_playback(){
        let pool=SIGNED.lock().unwrap().clone();
        if pool.lock().unwrap().is_empty(){
            std::thread::spawn(move||{
                if let Some(worker)=Extractor::start(true){
                    let mut idle=pool.lock().unwrap();
                    if idle.is_empty(){idle.push(worker);}
                }
            });
        }
        return;
    }
    if WORKER.try_lock().is_ok_and(|slot| slot.is_none()) {
        std::thread::spawn(|| {
            if let Ok(mut slot) = WORKER.try_lock() {
                if slot.is_none() { *slot = Extractor::start(false); }
            }
        });
    }
}
fn quick_formats(link: &str) -> Option<Value> {
    let id = link.strip_prefix(music::VIDEO)?;
    if id.len()!=11 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'_'|b'-')) {
        return None;
    }
    let mut slot = WORKER.try_lock().or_else(|_| OVERFLOW.try_lock()).ok()?;
    if slot.is_none() { *slot = Some(Extractor::start(false)?); }
    let result = slot.as_mut()?.request(id);
    if result.is_none() { *slot = None; }
    result
}
pub fn release_idle_worker() {
    if let Ok(pool)=SIGNED.try_lock(){
        if let Ok(mut idle)=pool.try_lock(){
            if idle.first().is_some_and(|w|w.last.elapsed()>Duration::from_secs(120)){
                let old=idle.remove(0);
                std::thread::spawn(move||drop(old));
            }
        }
    }
    for (worker, seconds) in [(&WORKER, 120), (&OVERFLOW, 15)] {
        let Ok(mut slot) = worker.try_lock() else { continue };
        if !slot.as_ref().is_some_and(|w| w.last.elapsed() >= Duration::from_secs(seconds)) { continue; }
        if let Some(worker) = slot.take() {
            std::thread::spawn(move || drop(worker));
        }
    }
}
fn parse_formats(doc: &Value) -> Result<Streams, String> {
    let mut list = Streams::default();
    list.duration=doc["duration"].as_f64().map(|n|n as f32).filter(|n|n.is_finite() && *n>0.);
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
        if f["has_drm"] == true { continue; }
        if f["vcodec"] == "none" {
            // yt-dlp returns formats in ascending preference order. Keep
            // the best audio-only HLS alternative without opening it yet.
            if matches!(f["protocol"].as_str(), Some("m3u8" | "m3u8_native"))
                && f["acodec"] != "none" && url != list.audio {
                list.segmented = Some(url.to_owned());
            }
            continue;
        }
        let Some(h) = f["height"].as_u64() else {
            continue;
        };
        let plain = matches!(f["protocol"].as_str(), Some("https" | "http"));
        // A combined stream may still work when audio-only requests return 403.
        // FFmpeg discards the video; prefer a small direct stream.
        if plain && url != list.audio && f["acodec"].as_str().is_some_and(|c| !c.is_empty() && c != "none")
            && list.combined.is_none() {
            list.combined = Some(url.to_owned());
        }
        let fps = f["fps"].as_f64().filter(|v| (1.0..=240.0).contains(v)).map(|v| v as f32);
        list.video.push((h as u32, plain, url.to_owned(), fps));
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
        .max_by_key(|(h, direct, _, _)| {
            (
                *h <= height,
                if *h <= height { *h } else { u32::MAX - *h },
                *direct,
            )
        })
        .map(|(_, _, url, _)| url.clone())
}
pub(super) fn cached_duration(link:&str)->Option<f32>{
    let cache=CACHE.try_lock().ok()?;
    cache.get(link)?.1.get()?.as_ref().ok()?.duration
}
#[test]
fn playback_recovers_missing_duration(){
    let url=format!("{}testLength1",music::VIDEO);
    let formats=parse_formats(&serde_json::json!({"url":"https://example.org/a","duration":180.5})).unwrap();
    CACHE.lock().unwrap().insert(url.clone(),(Instant::now(),Arc::new(OnceLock::from(Ok(formats)))));
    let mut p=Player::default();
    p.queue.push(Track{url:url.clone(),..Default::default()});
    p.poll();
    assert_eq!(p.queue[0].len,180.5);
    forget(&url);
}
pub(super) fn source_fps(link: &str, source: &str) -> Option<f32> {
    let cache = CACHE.lock().ok()?;
    let formats = cache.get(link)?.1.get()?.as_ref().ok()?;
    formats.video.iter().find(|f| f.2 == source)?.3
}
pub fn forget(link: &str) {
    CACHE.lock().unwrap().remove(link);
}
pub(super) fn clear_account_cache(){
    CACHE.lock().unwrap().clear();
    let old=std::mem::take(&mut *SIGNED.lock().unwrap());
    std::thread::spawn(move||drop(old));
}
#[test]
#[ignore = "Run alone: changes the process-wide session using synthetic data"]
fn signed_playback_uses_account_and_clears_old_sources(){
    let url=format!("{}invalid",music::VIDEO);
    let slot=OnceLock::from(Ok(Streams{audio:"old".into(),..Default::default()}));
    CACHE.lock().unwrap().insert(url.clone(),(Instant::now(),Arc::new(slot)));
    music::use_session(Some(serde_json::json!({"cookie":"synthetic=test"})));
    assert!(music::signed_in_playback());
    assert!(ready_audio(&url).is_none());
    // Invalid IDs fail locally before a helper or network request can start.
    for height in [0,360] {
        assert_eq!(lookup(&url,height).err().as_deref(),Some("YouTube session: Invalid video ID"));
    }
    music::use_session(None);
    assert!(!music::signed_in_playback());
}
pub(super) fn cached_or_pending(link: &str) -> bool {
    CACHE.try_lock().map_or(true, |cache| {
        cache.get(link).is_some_and(|(time, _)| time.elapsed() < URL_TTL)
    })
}
pub(super) fn ready_audio(link: &str) -> Option<String> {
    if !link.starts_with(music::VIDEO) {
        return Some(link.to_owned());
    }
    let cache = CACHE.try_lock().ok()?;
    let (time, entry) = cache.get(link)?;
    if time.elapsed() >= URL_TTL { return None; }
    Some(entry.get()?.as_ref().ok()?.audio.clone())
}
fn authenticated(link: &str) -> Result<String, String> {
    use std::io::Write;
    let id = link.strip_prefix(music::VIDEO).unwrap_or_default();
    if id.len() != 11 || !id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')) {
        return Err("Invalid video ID".into());
    }
    let pool=SIGNED.lock().unwrap().clone();
    let cookie = music::playback_cookie().ok_or("Sign in to YouTube Music in 888Player with an age-verified account.")?;
    if !Arc::ptr_eq(&pool,&SIGNED.lock().unwrap()){return Err("Account changed".into())}
    let idle=pool.lock().unwrap().pop();
    trace(if idle.is_some(){"signed_warm"}else{"signed_cold"});
    let mut worker=idle.or_else(||Extractor::start(true)).ok_or("Python with yt-dlp is required for signed-in playback")?;
    let request=serde_json::to_string(&(link,cookie)).map_err(|_|"Invalid session")?;
    writeln!(worker.child.stdin.as_mut().unwrap(),"{request}").map_err(|_|"Cannot pass session to yt-dlp")?;
    drop(request);
    match worker.replies.recv_timeout(Duration::from_secs(22)){
        Ok(line)=>{
            if !Arc::ptr_eq(&pool,&SIGNED.lock().unwrap()){return Err("Account changed".into())}
            worker.last=Instant::now();
            let mut idle=pool.lock().unwrap();
            if idle.len()<2{idle.push(worker);}
            Ok(line)
        }
        Err(RecvTimeoutError::Timeout)=>Err("Network error contacting YouTube.".into()),
        Err(RecvTimeoutError::Disconnected)=>Err(match worker.child.wait().ok().and_then(|s|s.code()) {
            Some(2) => "YouTube requires age verification. Check the account signed in to 888Player.",
            Some(3) => "No playable format. Check Deno and yt-dlp-ejs.",
            Some(4) => "Network error contacting YouTube.",
            Some(5) => "YouTube did not accept the saved session. Sign in again in 888Player.",
            Some(6) => "yt-dlp is missing from Python.",
            Some(7) => "YouTube returned HTTP 403.",
            Some(8) => VERIFY,
            _ => "yt-dlp could not extract this video.",
        }.into())
    }
}
pub fn lookup(link: &str, height: u32) -> Result<String, String> {
    lookup_with(link, height, true)
}
fn lookup_with(link: &str, height: u32, reuse_worker: bool) -> Result<String, String> {
    if !link.starts_with(music::VIDEO) {
        return Ok(link.into());
    }
    let slot = {
        let mut cache = CACHE.lock().unwrap();
        cache.retain(|_, (time, _)| time.elapsed() < URL_TTL);
        if cache.len() >= 64 && !cache.contains_key(link) {
            let oldest = cache.iter().filter(|(_, (_, e))| e.get().is_some())
                .min_by_key(|(_, (time, _))| *time).map(|(key, _)| key.clone());
            if let Some(key) = oldest { cache.remove(&key); }
        }
        cache
            .entry(link.to_string())
            .or_insert_with(|| (Instant::now(), Default::default()))
            .1
            .clone()
    };
    let result = slot.get_or_init(|| resolve_formats(link,reuse_worker));
    match result {
        Ok(list) => select(list, height).ok_or("No video stream found".into()),
        Err(e) => {
            let mut cache = CACHE.lock().unwrap();
            if cache.get(link).is_some_and(|(_, current)| Arc::ptr_eq(current, &slot)) {
                cache.remove(link);
            }
            Err(e.clone())
        },
    }
}
pub(super) const VERIFY:&str="YouTube requires verification for playback. Check your account in 888Player and try again later.";
pub(super) fn verification_required(msg:&str)->bool{
    msg==VERIFY || msg.to_ascii_lowercase().contains("not a bot")
}
fn account_formats(link:&str)->Result<Streams,String>{
    let text=authenticated(link).map_err(|why|{
        if verification_required(&why){VERIFY.to_owned()}
        else{format!("YouTube session: {}",tr(&why))}
    })?;
    let doc=serde_json::from_str(&text).map_err(|_|"Invalid stream metadata".to_string())?;
    parse_formats(&doc)
}
pub(super) fn account_video(link:&str,height:u32)->Result<String,String>{
    let formats=account_formats(link)?;
    formats.combined.clone().or_else(||select(&formats,height)).ok_or("No video stream found".into())
}
fn resolve_formats(link: &str, reuse_worker: bool) -> Result<Streams,String> {
        // Request both audio and video in the active account context from the start.
        if music::signed_in_playback(){return account_formats(link);}
        if let Some(doc) = reuse_worker.then(|| quick_formats(link)).flatten() {
            if doc["verification"]==true {return Err(VERIFY.into())}
            if let Ok(list) = parse_formats(&doc) { return Ok(list); }
            if doc["age"] == true {
                return account_formats(link);
            }
        }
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
                return account_formats(link);
            }
            other => other?,
        };
        let doc = serde_json::from_str(&text).map_err(|_| "Invalid stream metadata".to_string())?;
        parse_formats(&doc)
}
type Started = Result<(String, Result<audio::Audio,String>),String>;
pub(super) struct PendingAudio {
    rescue_started: bool,
    cached_since: Option<Instant>,
    rx: Receiver<Started>,
    clock: Option<Arc<audio::Clock>>,
    since: Instant,
}
impl Drop for PendingAudio {
    fn drop(&mut self) {
        if let Some(clock) = &self.clock { clock.cancel(); }
    }
}
impl PendingAudio {
    pub(super) fn new(url: String, player: &Player) -> Self {
        let repaint = player.repaint.clone();
        let first = player.recovery.attempts == 0;
        let offset = player.offset;
        let clock = Arc::new(audio::Clock::default());
        clock.configure(player.volume,player.eq_values());
        let output = clock.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            if output.cancelled(){return}
            let result = lookup_with(&url, 0, first).map(|source| {
                let stream = if output.cancelled() { Err("Cancelled".into()) }
                    else { audio::Audio::start_with_clock(&source,offset,None,output) };
                (source,stream)
            });
            if tx.send(result).is_ok() {
                if let Some(ctx) = repaint { ctx.request_repaint_of(ViewportId::ROOT); }
            }
        });
        Self { rx, clock:Some(clock), since: Instant::now(), cached_since: None, rescue_started: !first }
    }
    // A preload may publish a usable URL while the original request is
    // still waiting on another cache entry or opening the output device.
    fn cached_source(&self, url: &str) -> Option<String> {
        if self.clock.as_ref()?.samples_started() { return None; }
        ready_audio(url)
    }
    pub(super) fn cached_fallback(&mut self, url: &str) -> Option<String> {
        let Some(source) = self.cached_source(url) else {
            // A speculative preload can hold the OnceLock. Do not discard
            // its eventual answer when starting a second independent lookup.
            if !self.rescue_started && self.since.elapsed() >= Duration::from_secs(7)
                && url.starts_with(music::VIDEO) && !music::signed_in_playback() {
                self.rescue_started = true;
                let slot = CACHE.lock().ok()?.get(url)?.1.clone();
                let clock = self.clock.clone()?;
                let link = url.to_owned();
                trace("lookup_slow");
                std::thread::spawn(move || {
                    if slot.get().is_some() || clock.cancelled() { return; }
                    let Ok(formats) = resolve_formats(&link,false) else { return };
                    let mut cache = CACHE.lock().unwrap();
                    if !clock.cancelled() && !clock.samples_started() && slot.get().is_none()
                        && cache.get(&link).is_some_and(|(_,s)| Arc::ptr_eq(s,&slot)) {
                        cache.insert(link,(Instant::now(),Arc::new(OnceLock::from(Ok(formats)))));
                        trace("lookup_rescued");
                    }
                });
            }
            return None;
        };
        let ready = self.cached_since.get_or_insert_with(Instant::now);
        (ready.elapsed() >= Duration::from_millis(300)).then_some(source)
    }
    pub(super) fn configure(&self, volume:f32, gains:[f32;5]) {
        if let Some(clock) = &self.clock { clock.configure(volume,gains); }
    }
    pub(super) fn poll(&mut self) -> Option<Started> {
        match self.rx.try_recv() {
            Ok(result) => { self.clock.take(); Some(result) },
            Err(TryRecvError::Disconnected) => Some(Err("Audio lookup stopped".into())),
            Err(TryRecvError::Empty) if self.since.elapsed() >= Duration::from_secs(24) =>
                Some(Err("Audio lookup timed out".into())),
            Err(TryRecvError::Empty) => None,
        }
    }
}

#[derive(Default)]
pub struct Recovery {
    final_retry: bool,
    tried_reader: bool,
    attempts: usize,
    progress: Option<(Instant, f32)>,
    restarted_decoder: bool,
    direct_retry: bool,
}
impl Player {
    fn stable_playback(&mut self, elapsed: f32) {
        if elapsed >= 5. && (self.recovery.final_retry || self.recovery.attempts > 0 || self.recovery.direct_retry
            || self.recovery.restarted_decoder || (self.recovery.tried_reader && !self.source.starts_with(music::VIDEO))) {
            self.recovery = Recovery::default();
            // A pipe that breaks mid-song needs fresh links, not a second
            // sequential download from the start of the same video.
            self.recovery.tried_reader = self.source.starts_with(music::VIDEO);
        }
    }
    // Keep the original URL for transient failures when no alternate exists.
    pub(super) fn retry_current_source(&mut self) -> bool {
        if self.manually_paused || self.start.is_none() || self.source.is_empty() { return false; }
        let mut switched = false;
        if let Some(track) = self.queue.get(self.index) {
            let mut cache = CACHE.lock().unwrap();
            if let Some((_, slot)) = cache.get_mut(&track.url) {
                if let Some(Ok(list)) = slot.get() {
                    if list.audio == self.source && (list.segmented.is_some() || list.combined.is_some()) {
                        let mut replacement = list.clone();
                        replacement.audio = if let Some(hls) = replacement.segmented.take() {
                            trace("segmented_audio");
                            hls
                        } else {
                            trace("combined_audio");
                            replacement.combined.take().unwrap()
                        };
                        self.source = replacement.audio.clone();
                        *slot = Arc::new(OnceLock::from(Ok(replacement)));
                        switched = true;
                    }
                }
            }
        }
        if !switched && self.recovery.direct_retry { return false; }
        self.recovery.direct_retry = true;
        trace("decoder_retry");
        self.recovery.progress = None;
        let next = self.deck.shuffle_target;
        self.stop();
        self.deck.shuffle_target = next;
        self.awaiting_first_audio = true;
        self.resume();
        true
    }
    // Prime a stable candidate once, without starting an extra decoder.
    pub(super) fn prefetch_candidate(&mut self, hovered: Option<&str>, immediate: bool) {
        let Some(url) = hovered else { self.hover_track = None; return };
        if self.hover_track.as_ref().is_none_or(|(last, _, _)| *last != url) {
            self.hover_track = Some((url.to_owned(), Instant::now(), false));
            if !immediate {
                if let Some(ctx) = &self.repaint { repaint_in(ctx, Duration::from_millis(85)); }
                return;
            }
        }
        let (_, since, requested) = self.hover_track.as_mut().unwrap();
        if *requested || (!immediate && since.elapsed() < Duration::from_millis(80))
            || self.prefetch.as_ref().is_some_and(|job| !job.is_finished()) { return; }
        *requested = true;
        if !cached_or_pending(url) {
            let link = url.to_owned();
            let repaint = self.repaint.clone();
            self.prefetch = Some(std::thread::spawn(move || {
                let _ = lookup(&link, 0);
                if let Some(ctx) = repaint { ctx.request_repaint(); }
            }));
        }
    }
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
        let online = track.url.starts_with(music::VIDEO);
        let piped = self.source.starts_with(music::VIDEO);
        if !online && at > self.offset {
            return;
        }
        if at > self.offset && self.recovery.progress.is_none_or(|(_,last)| at > last) {
            self.stable_playback(at - self.offset);
        }
        let state = self.recovery.progress.get_or_insert((Instant::now(), at));
        if at > state.1 {
            *state = (Instant::now(), at)
        } else if at == self.offset && !piped && !self.recovery.restarted_decoder
            && state.0.elapsed() >= Duration::from_millis(if self.recovery.direct_retry { 3500 } else { 1200 }) {
            // Retry the already resolved source without another network lookup.
            self.recovery.restarted_decoder = true;
            if !self.retry_current_source() {
                self.stop();
                self.recover("Audio stream stalled".into());
            }
        } else if state.0.elapsed() > Duration::from_secs(if at > self.offset { 6 } else if piped { 28 } else { 5 }) {
            self.stop();
            if self.remove_on_finish && self.reached_end(false) {
                self.finish_retained()
            } else if self.repeat != 0 && self.reached_end(false) {
                self.advance(true)
            } else {
                self.recover("Audio stream stalled".into())
            }
        }
    }
    pub fn recover(&mut self, error: String) {
        if self.manually_paused { return; }
        if verification_required(&error){
            self.retry_audio=None;
            self.awaiting_first_audio=false;
            self.status=tr(VERIFY).into();
            self.playback_error=self.status.clone();
            return;
        }
        trace("recover");
        let Some(t) = self.queue.get(self.index) else {
            self.status = error;
            return;
        };
        self.recovery.progress = None;
        if error.starts_with("YouTube session:") {
            self.fallback(error);
            return;
        }
        if t.url.starts_with(music::VIDEO) && !music::signed_in_playback() && self.recovery.direct_retry && !self.recovery.tried_reader
            && (self.offset < 5. || self.recovery.attempts > 0) {
            self.recovery.tried_reader = true;
            self.source = t.url.clone();
            self.awaiting_first_audio = true;
            trace("yt_dlp_reader");
            self.resume();
            return;
        }
        if t.url.starts_with(music::VIDEO) && self.recovery.attempts < 3 {
            self.recovery.attempts += 1;
            self.recovery.direct_retry = false;
            let link = t.url.clone();
            forget(&link);
            self.source.clear();
            self.video.stop();
            self.status = format!(
                "Reconnecting at {} ({}/3)",
                clock(self.offset),
                self.recovery.attempts
            );
            self.video = Default::default();
            self.awaiting_first_audio = true;
            self.resolve = Some(PendingAudio::new(link, self));
        } else if t.url.starts_with(music::VIDEO) && self.offset > 0.
            && !self.source.is_empty() && !self.recovery.final_retry {
            self.recovery.final_retry = true;
            self.retry_audio = Some(Instant::now() + Duration::from_secs(2));
            self.awaiting_first_audio = true;
            self.status = "Retrying playback…".into();
            trace("resume_scheduled");
        } else {
            self.fallback(error)
        }
    }
}
#[test]
#[ignore = "Public YouTube track and muted Windows audio output"]
fn cover_plays_when_both_direct_urls_fail() {
    let url = format!("{}dQw4w9WgXcQ", music::VIDEO);
    let list = Streams {
        audio: "http://127.0.0.1:1/audio".into(),
        combined: Some("http://127.0.0.1:1/combined".into()),
        ..Default::default()
    };
    CACHE.lock().unwrap().insert(url.clone(), (Instant::now(), Arc::new(OnceLock::from(Ok(list)))));
    let mut p = Player::default();
    p.volume = 0.;
    p.play_card(&Track { url: url.clone(), len: 210., ..Default::default() });
    let start = Instant::now();
    while p.pos() < 3. && start.elapsed() < Duration::from_secs(30) {
        p.poll();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(p.source == url && p.pos() >= 3. && p.start.is_some(), "{}", p.status);
    p.clear_queue();
    forget(&url);
}
#[test]
#[ignore = "Public YouTube track and muted Windows audio output"]
fn cover_switches_to_combined_audio_without_play() {
    let url = format!("{}dQw4w9WgXcQ", music::VIDEO);
    let mut list = resolve_formats(&url, false).unwrap();
    list.segmented = None;
    let alternate = list.combined.clone().expect("combined track");
    list.audio = "http://127.0.0.1:1/unavailable".into();
    CACHE.lock().unwrap().insert(url.clone(), (Instant::now(), Arc::new(OnceLock::from(Ok(list)))));
    let mut p = Player::default();
    p.volume = 0.;
    p.manually_paused = true;
    p.play_card(&Track { url: url.clone(), len: 210., ..Default::default() });
    let start = Instant::now();
    while p.pos() == 0. && start.elapsed() < Duration::from_secs(10) {
        p.poll();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(p.pos() > 0. && p.start.is_some(), "{}", p.status);
    assert!(p.source == alternate && ready_audio(&url).as_ref() == Some(&alternate));
    p.clear_queue();
    forget(&url);
}
#[test]
#[ignore = "Local HTTP server and muted Windows audio output"]
fn interrupted_first_request_retries_without_another_click() {
    use std::{io::{Read,Write},net::TcpListener};
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let source = format!("http://{}/audio.wav", server.local_addr().unwrap());
    let wave = cmd("ffmpeg").args(["-nostdin","-loglevel","error","-f","lavfi","-i",
        "anullsrc=r=48000:cl=stereo","-t","2","-f","wav","pipe:1"]).output().unwrap().stdout;
    assert!(wave.len()>100000);
    let http = std::thread::spawn(move || {
        for attempt in 0..2 {
            let (mut client,_) = server.accept().unwrap();
            let mut request = [0;4096];
            assert!(client.read(&mut request).unwrap() > 0);
            if attempt == 0 {
                client.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            } else {
                write!(client,"HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",wave.len()).unwrap();
                client.write_all(&wave).unwrap();
            }
        }
    });
    let url = format!("{}testretry01",music::VIDEO);
    let entry = Arc::new(OnceLock::new());
    CACHE.lock().unwrap().insert(url.clone(),(Instant::now(),entry.clone()));
    let mut p = Player::default();
    p.results.push(Track {url:url.clone(),len:2.,..Default::default()});
    p.volume = 0.;
    let (release,wait) = channel();
    let (ready,started) = channel();
    let lookup = std::thread::spawn(move || {
        entry.get_or_init(|| {
            ready.send(()).unwrap();
            wait.recv().unwrap();
            Ok(Streams {audio:source,..Default::default()})
        });
    });
    started.recv().unwrap();
    let start = Instant::now();
    p.select_track(0,false);
    assert!(p.loading());
    release.send(()).unwrap();
    lookup.join().unwrap();
    while p.pos() == 0. && start.elapsed() < Duration::from_secs(4) {
        p.poll();
        assert_eq!(p.recovery.attempts,0,"Should not repeat URL extraction");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(p.recovery.direct_retry && p.start.is_some() && p.pos()>0., "{}",p.status);
    println!("First audio after HTTP 503: {:?}",start.elapsed());
    http.join().unwrap();
    p.clear_queue();
    forget(&url);
}
#[test]
#[ignore = "Public YouTube network and Windows output device, muted"]
fn public_track_autoplay() {
    let mut p = Player::default();
    p.settings.data = serde_json::json!({"preload":false});
    p.volume = 0.;
    p.results.push(Track {url:format!("{}jNQXAC9IVRw", music::VIDEO),len:19.,..Default::default()});
    for pass in 0..4 {
        if pass == 0 || pass == 2 { forget(&p.results[0].url); }
        if pass == 3 {
            let link = p.results[0].url.clone();
            forget(&link);
            p.settings.data["preload"] = true.into();
            p.prefetch_candidate(Some(&link),false);
            std::thread::sleep(Duration::from_millis(150));
            p.prefetch_candidate(Some(&link),false);
            p.prefetch.take().unwrap().join().unwrap();
            assert!(ready_audio(&link).is_some());
        }
        let start = Instant::now();
        p.select_track(0, false);
        if pass == 0 || pass == 2 {
            let clock = p.resolve.as_ref().unwrap().clock.clone().unwrap();
            while !clock.samples_started() && start.elapsed() < Duration::from_secs(12) {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(clock.samples_started(), "No audio without UI updates");
            println!("First audio without polling: {:?}",start.elapsed());
        }
        let mut resolved = None;
        while p.pos() == 0. && start.elapsed() < Duration::from_secs(28) {
            p.poll();
            if p.start.is_some() && resolved.is_none() {resolved = Some(start.elapsed());}
            std::thread::sleep(Duration::from_millis(10));
        }
        println!("Pass {pass}: resolved {:?}, first audio {:?}, retries {}",resolved,start.elapsed(),p.recovery.attempts);
        assert!(p.start.is_some() && p.pos() > 0.);
        p.clear_queue();
    }
}
#[test]
#[ignore="Muted synthetic audio on a Windows audio device"]
fn rapid_skips_open_last_selection(){
    let path=std::env::temp_dir().join(format!("888-skip-{}.wav",std::process::id()));
    assert!(cmd("ffmpeg").args(["-nostdin","-loglevel","error","-f","lavfi","-i",
        "anullsrc=r=48000:cl=stereo","-t","4","-y"]).arg(&path).status().unwrap().success());
    let mut p=Player::default();
    p.volume=0.;
    p.settings.data=serde_json::json!({"preload":false});
    p.queue=(0..17).map(|i|Track{url:format!("{}skip{i:07}",music::VIDEO),len:4.,..Default::default()}).collect();
    let selected=p.queue[50%17].url.clone();
    let audio=path.to_string_lossy().to_string();
    CACHE.lock().unwrap().insert(selected.clone(),(Instant::now(),Arc::new(OnceLock::from(Ok(Streams{audio:audio.clone(),..Default::default()})))));
    p.last_selection=Some(Instant::now());
    for _ in 0..50{p.advance(false);p.poll();}
    let start=Instant::now();
    while p.pos()==0. && start.elapsed()<Duration::from_secs(5){
        p.poll();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(p.index,50%17);
    assert_eq!(p.source,audio);
    assert!(p.pos()>0.);
    println!("50 skips, final audio started in {:?}",start.elapsed());
    p.clear_queue();
    CACHE.lock().unwrap().remove(&selected);
    let _=std::fs::remove_file(path);
}
#[test]
#[ignore = "Uses a Windows audio device and an isolated delayed lookup"]
fn delayed_selection_autoplays() {
    let path = std::env::temp_dir().join(format!("888-delayed-{}.wav", std::process::id()));
    assert!(cmd("ffmpeg").args(["-nostdin","-loglevel","error","-f","lavfi","-i",
        "anullsrc=r=48000:cl=stereo","-t","2","-y"]).arg(&path).status().unwrap().success());
    let url = format!("{}testdelayed", music::VIDEO);
    let slot = Arc::new(OnceLock::new());
    CACHE.lock().unwrap().insert(url.clone(), (Instant::now(), slot.clone()));
    let (ready, wait) = channel();
    let (release, proceed) = channel();
    let audio = path.to_string_lossy().to_string();
    let worker = std::thread::spawn(move || {
        let _ = slot.get_or_init(|| {
            ready.send(()).unwrap();
            proceed.recv().unwrap();
            Ok(Streams {audio, ..Default::default()})
        });
    });
    wait.recv().unwrap();
    let mut p = Player::default();
    p.results.push(Track {url:url.clone(),len:2.,..Default::default()});
    p.select_track(0,false);
    p.poll();
    assert!(p.loading());
    #[cfg(windows)]
    p.media_pause();
    assert!(p.loading() && !p.manually_paused);
    p.resolve = None;
    p.poll();
    assert!(p.loading() && !p.manually_paused);
    let since = p.resolve.as_ref().unwrap().since;
    for _ in 0..5 { p.select_track(0,false); }
    assert_eq!(p.resolve.as_ref().unwrap().since, since);
    release.send(()).unwrap();
    worker.join().unwrap();
    // No Player::poll, GUI frames, or pointer input until the output device
    // has consumed samples from the selected song.
    let clock = p.resolve.as_ref().unwrap().clock.clone().unwrap();
    let start = Instant::now();
    while !clock.samples_started() && start.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(clock.samples_started());
    p.poll();
    let playing = p.start.is_some() && p.pos() > 0.;
    p.pause();
    p.poll();
    assert!(p.manually_paused && p.start.is_none());
    p.select_track(0,false);
    assert!(!p.manually_paused && p.start.is_some());
    p.audio = None;
    p.start = None;
    p.poll();
    assert!(p.start.is_some() && p.audio.is_some());
    p.clear_queue();
    forget(&url);
    let _ = std::fs::remove_file(path);
    assert!(playing);
}
#[test]
#[ignore = "Uses a muted Windows audio device"]
fn playlist_cached_while_first_request_stalls() {
    let path = std::env::temp_dir().join(format!("888-stall-{}.wav", std::process::id()));
    assert!(cmd("ffmpeg").args(["-nostdin","-loglevel","error","-f","lavfi","-i",
        "anullsrc=r=48000:cl=stereo","-t","2","-y"]).arg(&path).status().unwrap().success());
    let url = format!("{}cover_stall", music::VIDEO);
    let mut p = Player::default();
    p.volume = 0.;
    p.section = "VLPLtest".into();
    p.queue.push(Track {url:url.clone(),len:2.,..Default::default()});
    let (_tx,rx) = channel();
    let clock = Arc::new(audio::Clock::default());
    p.resolve = Some(PendingAudio {rx,clock:Some(clock.clone()),since:Instant::now(),cached_since:None,rescue_started:false});
    p.awaiting_first_audio = true;
    p.poll();
    assert!(p.loading());
    let slot = OnceLock::from(Ok(Streams {audio:path.to_string_lossy().into_owned(),..Default::default()}));
    CACHE.lock().unwrap().insert(url.clone(),(Instant::now(),Arc::new(slot)));
    let start = Instant::now();
    while p.pos() == 0. && start.elapsed() < Duration::from_secs(3) {
        p.poll();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(p.pos() > 0. && clock.cancelled() && !p.loading());
    println!("Stalled request to first audio: {:?}",start.elapsed());
    p.clear_queue();
    forget(&url);
    let _ = std::fs::remove_file(path);
}
#[test]
fn pending_audio_never_waits_forever() {
    let (tx, rx) = channel();
    let mut request = PendingAudio { rx, clock:None, since: Instant::now(), cached_since:None,rescue_started:false };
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
fn segmented_audio_is_kept_separate_from_video_and_drm() {
    let list = parse_formats(&serde_json::json!({"url":"https://direct","formats":[
        {"url":"https://low","vcodec":"none","protocol":"m3u8"},
        {"url":"https://high","vcodec":"none","protocol":"m3u8_native","acodec":null},
        {"url":"https://protected","vcodec":"none","protocol":"m3u8_native","has_drm":true},
        {"url":"https://both","height":360,"acodec":"aac","protocol":"https"}
    ]})).unwrap();
    assert_eq!(list.audio, "https://direct");
    assert_eq!(list.segmented.as_deref(), Some("https://high"));
    assert_eq!(list.combined.as_deref(), Some("https://both"));
    assert_eq!(list.video.len(), 1);
}
#[test]
fn manual_pause_cancels_last_resume() {
    let mut p=Player::default();
    p.queue.push(Track {url:format!("{}testretry01",music::VIDEO),..Default::default()});
    p.source="https://example.invalid/audio".into();
    p.offset=70.;
    p.recovery.attempts=3;
    p.recovery.tried_reader=true;
    p.recover("interrupted".into());
    assert!(p.loading());
    p.pause();
    p.poll();
    assert!(p.manually_paused && !p.loading() && p.start.is_none());
    assert_eq!(p.offset,70.);
    p.manually_paused=false;
    p.recover("interrupted".into());
    assert!(!p.loading() && !p.playback_error.is_empty());
}
#[test]
fn renewed_retries_after_stable_audio() {
    let mut p = Player::default();
    p.recovery.attempts = 3;
    p.recovery.direct_retry = true;
    p.stable_playback(0.5);
    assert_eq!(p.recovery.attempts, 3);
    p.stable_playback(6.);
    assert_eq!(p.recovery.attempts, 0);
    assert!(!p.recovery.direct_retry);
    p.pause();
    p.recover("late error".into());
    assert!(p.manually_paused && !p.loading() && p.start.is_none());
}
#[test]
#[ignore = "Muted Windows audio and synthetic interrupted stream"]
fn resumes_mid_song_without_play() {
    let url = format!("{}testbreak01",music::VIDEO);
    let file = |n:u32| {
        let path = std::env::temp_dir().join(format!("888-{}-{n}.wav",std::process::id()));
        assert!(cmd("ffmpeg").args(["-nostdin","-loglevel","error","-f","lavfi","-i",
            "anullsrc=r=48000:cl=stereo","-t",&n.to_string()]).arg(&path).status().unwrap().success());
        path.to_string_lossy().into_owned()
    };
    let short=file(6);
    let full=file(14);
    let list=Streams { audio:short.clone(),segmented:Some(full.clone()),..Default::default() };
    CACHE.lock().unwrap().insert(url.clone(),(Instant::now(),Arc::new(OnceLock::from(Ok(list)))));
    let mut p=Player::default();
    p.volume=0.;
    p.play_card(&Track {url:url.clone(),len:14.,..Default::default()});
    p.recovery.attempts=3;
    p.recovery.direct_retry=true;
    let start=Instant::now();
    while p.pos()<6.5 && start.elapsed()<Duration::from_secs(12) {
        p.poll();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!((p.offset-6.).abs()<0.05 && p.pos()>=6.5 && p.source==full && p.start.is_some());
    assert_eq!(p.recovery.attempts,0);
    println!("Resumed at {:.3}s; now {:.3}s",p.offset,p.pos());
    p.clear_queue();
    forget(&url);
    for path in [short,full] {let _=std::fs::remove_file(path);}
}
#[test]
#[ignore = "Public streaming benchmark, muted Windows audio"]
fn cold_tracks_start_without_preloading() {
    let mut p = Player::default();
    p.settings.data = serde_json::json!({"preload":false});
    p.volume = 0.;
    for id in ["9bZkp7q19f0", "dQw4w9WgXcQ", "kJQP7kiw5Fk"] {
        let url = format!("{}{id}", music::VIDEO);
        forget(&url);
        let start = Instant::now();
        p.play_card(&Track {url:url.clone(),len:200.,..Default::default()});
        while p.pos() == 0. && start.elapsed() < Duration::from_secs(25) {
            p.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(p.pos() > 0., "{}", p.status);
        println!("Cold selection to first samples: {:?}", start.elapsed());
        p.clear_queue();
        forget(&url);
    }
}
#[test]
fn frame_rate_matches_selected_stream() {
    let key = "test-video-fps";
    let formats = parse_formats(&serde_json::json!({"url":"https://audio","formats":[
        {"height":360,"url":"https://small","fps":29.97},
        {"height":720,"url":"https://large","fps":60},
        {"height":1080,"url":"https://unknown","fps":0}
    ]})).unwrap();
    CACHE.lock().unwrap().insert(key.into(), (Instant::now(), Arc::new(OnceLock::from(Ok(formats)))));
    assert_eq!(source_fps(key,"https://small"),Some(29.97));
    assert_eq!(source_fps(key,"https://large"),Some(60.));
    assert_eq!(source_fps(key,"https://unknown"),None);
    forget(key);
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
