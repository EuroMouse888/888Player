#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(target_os="linux")]
mod linux;
#[cfg(target_os="linux")]
use linux::{chooser, setup, sticker};
mod account;
mod editor;
mod language;
use language::tr;
mod audio;
#[cfg(windows)]
mod chooser;
mod covers;
mod song_stats;
mod customize;
mod desktop;
mod deck;
mod backdrop;
mod download;
mod glass;
mod google;
mod explore;
mod lastfm;
mod layout;
mod lyrics;
mod music;
mod playlist;
mod presets;
mod settings;
#[cfg(windows)]
mod setup;
#[cfg(windows)]
mod sticker;
mod streams;
#[cfg(windows)]
mod system_media;
mod theme;
mod theme_picker;
mod video;
mod gpu;
#[cfg(all(windows,feature="distribution"))]
mod updates;
#[cfg(all(windows,feature="distribution"))]
mod weblogin;
const APP_NAME:&str="888Player";
use eframe::egui::*;
use serde_json::Value;
use std::{
    path::PathBuf,
    process::{Child, Command},
    sync::mpsc::*,
    time::{Duration, Instant},
};
fn cmd(s: &str) -> Command {
    #[cfg(target_os="linux")]
    let s = match s { "curl.exe" => "curl", "python" => "python3", "explorer.exe" => "xdg-open", other => other };
    #[cfg(windows)]
    let s = if s == "curl.exe" { "curl" } else { s };
    let mut c = if matches!(s, "ffmpeg" | "ffprobe" | "python" | "python3" | "yt-dlp" | "deno" | "curl") {
        let mut tool = Command::new(setup::resolve(s).unwrap_or_else(|| PathBuf::from(s)));
        if let Some(path) = setup::path() { tool.env("PATH", path); }
        tool
    } else { Command::new(s) };
    #[cfg(windows)]
    c.creation_flags(0x08000000);
    c
}
fn extract(args: &[&str], q: &str) -> Result<String, String> {
    let o = cmd("yt-dlp")
        .args([
            "--ignore-config",
            "--encoding",
            "utf-8",
            "--no-warnings",
            "--socket-timeout",
            "12",
        ])
        .args(args)
        .args(["--", q])
        .output()
        .map_err(|e| e.to_string())?;
    if o.stdout.is_empty() {
        Err(String::from_utf8_lossy(&o.stderr)
            .chars()
            .take(250)
            .collect())
    } else {
        Ok(String::from_utf8_lossy(&o.stdout).trim().into())
    }
}
#[derive(Clone, Default)]
struct Track {
    channel: String,
    title: String,
    artist: String,
    url: String,
    len: f32,
    /// YouTube Music playlist item id, needed to remove a song from a playlist.
    set_video: String,
}
fn parse(s: &str) -> Vec<Track> {
    s.lines()
        .filter_map(|line| {
            let v: Value = serde_json::from_str(line).ok()?;
            let id = v["id"].as_str().filter(|s|s.len()==11 && s.bytes().all(|b|b.is_ascii_alphanumeric() || matches!(b,b'-'|b'_')))?;
            Some(Track {
                title: v["title"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("Video ID {id}")),
                artist: v["channel"]
                    .as_str()
                    .or(v["uploader"].as_str())
                    .unwrap_or_default()
                    .into(),
                channel: v["channel_id"].as_str().unwrap_or_default().into(),
                url: format!("https://www.youtube.com/watch?v={id}"),
                len: v["duration"].as_f64().unwrap_or_default() as f32,
                ..Default::default()
            })
        })
        .collect()
}
fn clock(t: f32) -> String {
    let t = t as u32;
    format!("{}:{:02}", t / 60, t % 60)
}
#[derive(Default)]
struct Player {
    setup: setup::Setup,
#[cfg(all(windows,feature="distribution"))]
updates:updates::Updater,
    downloader: download::Downloader,
    recovery: streams::Recovery,
    video: video::Video,
    editor: customize::Editor,
    settings: settings::Settings,
    lastfm: lastfm::LastFm,
    account: account::Account,
    restore_account: bool,
    library: playlist::Library,
    page: Option<Receiver<(bool, Result<music::Page, String>)>>,

    pending_move: Option<(String, usize, usize, String)>,
    pending_change: Option<Receiver<Result<String, String>>>,
    pending_rating: Option<(String, bool)>,
    rating_notice: Option<(Instant,String)>,
    liked: std::collections::HashSet<String>,
    likes_sync: Option<(Receiver<Result<music::Page,String>>,Sender<()>)>,
    rating_updates: std::collections::HashMap<String,bool>,
    links: Vec<(String, String)>,
    playlist_edit: Option<editor::Editor>,
    playlists: Vec<(String, String)>,
    playlist_filter: Option<String>,
    search_kind: usize,
    window_caption: String,
    stats: song_stats::Stats,
    channel_filter: String,
    channel_tracks: Vec<Track>,
    saved_links: Vec<(String,String)>,
    suggestions: Vec<Track>,
    suggestion_job: Option<Receiver<Vec<Track>>>,
    suggestions_started: bool,
    explore_filter: usize,
    shelves: Vec<music::Shelf>,
    heading: String,
    section: String,
    lyrics: lyrics::Lyrics,
    new_title: String,
    new_video: Option<String>,
    prior: Vec<(String, String)>,
    saved_search: Vec<Track>,
    theme: theme::Theme,
    custom: bool,
    covers: covers::Covers,
    details: Option<Track>,
    album: String,
    q: String,
    results: Vec<Track>,
    queue: Vec<Track>,
    remove_on_finish: bool,
    index: usize,
    show_queue: bool,
    search: Option<Receiver<(bool,Result<music::Page, String>)>>,
    resolve: Option<streams::PendingAudio>,
    hover_track: Option<(String, Instant, bool)>,
    hovered_card: Option<String>,
    primed: Vec<String>,
    prefetch: Option<std::thread::JoinHandle<()>>,
    repaint: Option<Context>,
    retry_audio: Option<Instant>,
    last_selection: Option<Instant>,
    deferred_track: Option<(Instant,String)>,
    audio_attempts: u8,
    awaiting_first_audio: bool,
    manually_paused: bool,
    playback_error: String,
    source: String,
    audio: Option<audio::Audio>,
    seek_preview: Option<f32>,
    pending_seek: Option<(Instant,String,f32)>,
    probe: Option<Receiver<(String, f32)>>,
    start: Option<Instant>,
    offset: f32,
    owner: isize,
    video_initial: Option<Rect>,
    obstruction:Option<Rect>,
    deck:deck::Deck,
    backdrop:backdrop::Backdrop,
    #[cfg(windows)]
    system:Option<system_media::Session>,
    media_retry:Option<Instant>,
    volume: f32,
    repeat: usize,
    shuffle: bool,
    radio_unheard: bool,
    status: String,
    drag: Option<(usize, bool, String)>,
}
impl Drop for Player {
    fn drop(&mut self) {
        if !self.account.name.is_empty() { self.account.sync_session(); }
        self.persist(true);
        self.lastfm.finish_history();
        self.lastfm.save_fields();
        self.stop();
        #[cfg(all(windows,feature="distribution"))]
        if self.settings.error.is_empty() {
            self.updates.install_on_exit();
        }
    }
}
impl Player {
    fn browse(&mut self, name: String, id: String) {
        if id=="VLLM" {
            self.library.cache.remove(&id);
        }
        if self.settings.data["preload"] != false {
            streams::warm_extractor();
        }
        if id != "FEmusic_liked_playlists" {
            self.account.checking = false;
        }
        if id=="home-songs" && !self.library.cache.contains_key(&id) {
            self.browse("Home".into(),"FEmusic_home".into());
            return;
        }
        if matches!(id.as_str(), "VLLM" | "FEmusic_liked_playlists") && self.account.name.is_empty()
        {
            self.account.open = true;
            return;
        }
        if !self.section.is_empty() && self.section != id {
            self.prior
                .push((self.heading.clone(), self.section.clone()))
        }
        let mut seeds = Vec::new();
        let refreshing_explore=id=="FEmusic_explore" && self.section==id;
        let previous=if refreshing_explore{
            self.shelves.iter().flat_map(|s|s.links.iter().take(10).map(|(_,id)|id.clone())
                .chain(s.items.iter().take(10).map(|t|t.url.clone()))).collect()
        }else{std::collections::HashSet::new()};
        if id=="FEmusic_explore" {
            if !refreshing_explore {self.explore_filter=0;}
            seeds.extend(self.queue.iter().rev().take(30).cloned());
            if self.section.starts_with("VL") {
                let tracks = playlist::shuffled(self.results.iter().collect());
                seeds.extend(tracks.into_iter().take(20).cloned());
            }
            for (_,page) in self.library.cache.values().take(5) {
                seeds.extend(page.tracks.iter().take(5).cloned());
            }
        }
        self.search = None;
        self.show_queue = false;
        self.heading = name;
        if self.section!=id {self.channel_filter.clear();}
        self.channel_tracks.clear();
        self.section = id.clone();
        self.primed.clear();
        self.links.clear();
        self.results.clear();
        self.suggestions.clear();
        self.suggestion_job = None;
        self.suggestions_started = false;
        self.shelves.clear();
        self.status.clear();
        let (tx, rx) = channel();
        self.library.follow = false;
        // A radio must be rebuilt every time: its pool changes and the
        // discovery filter can be switched on or off.
        if id.starts_with("radio:") || refreshing_explore {
            self.library.cache.remove(&id);
        }
        if let Some((time, page)) = self.library.cache.get(&id) {
            if id=="home-songs" || time.elapsed() < Duration::from_secs(180) {
                self.results = page.tracks.clone();
                self.covers.artwork.extend(page.artwork.clone());
                self.links = page.links.clone();
                self.suggestions = page.suggestions.clone();
                self.shelves = page.shelves.clone();
                self.page = None;
                if playlist::channel_id(&id) {
                    self.channel_tracks=std::mem::take(&mut self.results);
                    self.filter_channel();
                }
                return;
            }
        }
        self.page = Some(rx);
        let session = self.account.google.clone();
        let repaint = self.repaint.clone();
        std::thread::spawn(move || {
            let publish = |page:&music::Page| {
                let sent = tx.send((false,Ok(page.clone()))).is_ok();
                if sent { if let Some(ctx) = &repaint { ctx.request_repaint(); } }
                sent
            };
            let result = if id=="FEmusic_explore" {
                explore::load(session,seeds,&previous,&publish)
            } else if id == "FEmusic_liked_playlists" {
                playlist::load_library(
                    || playlist::browse(&id, session.clone(), &publish),
                    std::thread::sleep,
                )
            } else {playlist::browse(&id,session,&publish)};
            if tx.send((true, result)).is_ok() {
                if let Some(ctx) = repaint { ctx.request_repaint(); }
            }
        });
    }
    fn sync_likes(&mut self) {
        let session=self.account.google.clone();
        let repaint=self.repaint.clone();
        let (tx,rx)=channel();
        let (stop,cancel)=channel();
        self.likes_sync=Some((rx,stop));
        self.rating_updates.clear();
        std::thread::spawn(move||{
            let active=||matches!(cancel.try_recv(),Err(TryRecvError::Empty));
            let result=playlist::load_library(||{
                if !active() {return Err("Cancelled".into())}
                playlist::browse("VLLM",session.clone(),&|_|active())
            },std::thread::sleep);
            if tx.send(result).is_ok() {
                if let Some(ctx)=repaint {ctx.request_repaint();}
            }
        });
    }
    fn apply_likes(&mut self, page:&music::Page) {
        self.liked=page.tracks.iter().filter_map(|t|t.url.strip_prefix(music::VIDEO))
            .filter_map(|s|s.split(['&','#']).next()).filter(|s|!s.is_empty())
            .map(str::to_owned).collect();
        // A slow library response can predate a confirmed rating change.
        for (id,liked) in self.rating_updates.drain() {
            if liked {self.liked.insert(id);} else {self.liked.remove(&id);}
        }
        self.likes_sync=None;
    }
    fn heart(&mut self,ui:&mut Ui,track:&Track)->Rect{
        let id=track.url.strip_prefix(music::VIDEO)
            .and_then(|s|s.split(['&','#']).next()).filter(|s|!s.is_empty());
        let liked=id.is_some_and(|id|self.liked.contains(id));
        let like=ui.add_enabled_ui(id.is_some() && self.pending_change.is_none(),|ui|{
            self.theme.control(ui,if liked{"like_on"}else{"like_off"},
                if liked{"Remove like"}else{"Like on YouTube"})
        }).inner;
        let rect=like.rect;
        if self.pending_rating.as_ref().is_some_and(|(pending,_)|Some(pending.as_str())==id){
            Spinner::new().size(rect.width()*0.8).paint_at(ui,rect);
        }
        if like.on_disabled_hover_text(crate::tr("Requires a YouTube track and no pending update")).clicked(){
            if let Some(id)=id{
                self.change(if liked{"Remove rating"}else{"Like"}.into(),id.into());
            }
        }
        rect
    }
    fn change(&mut self, action: String, id: String) {
        let id=if matches!(action.as_str(),"Like"|"Remove rating") {
            id.split(['&','#']).next().unwrap_or_default().to_owned()
        }else{id};
        if self.account.name.is_empty() {
            self.account.open = true;
            return;
        }
        if self.account.task.is_some() {
            self.status = "Finish sign-in first".into();
            return;
        }
        let session = self.account.google.clone();
        if self.pending_change.is_some() {
            self.status = "Wait for the current update to finish".into();
            return;
        }
        let (tx, rx) = channel();
        self.pending_change = Some(rx);
        if matches!(action.as_str(), "Like" | "Dislike" | "Remove rating") {
            self.rating_notice=None;
            self.pending_rating = Some((id.clone(), action == "Like"));
            self.status="Updating rating on YouTube Music...".into();
        }
        let repaint=self.repaint.clone();
        std::thread::spawn(move || {
            let _ = tx.send(match session {
                Some(g) => g.change(&action, &id),
                None => music::change(&action, &id),
            });
            if let Some(ctx)=repaint {ctx.request_repaint();}
        });
    }
    fn filter_channel(&mut self) {
        let q=self.channel_filter.trim().to_lowercase();
        self.results=self.channel_tracks.iter().filter(|t|q.is_empty() || t.title.to_lowercase().contains(&q)).cloned().collect();
    }
    fn search(&mut self) {
        let q = self.q.trim().to_owned();
        if let Some(id) = playlist::channel_url(&q) {
            self.browse("Channel".into(), id);
            return;
        }
        if let Some(id) = playlist::from_url(&q) {
            self.browse("Playlist".into(), id);
            return;
        }
        if q.is_empty() {
            return;
        }
        if self.search_kind>0 && !q.starts_with("https://") && !q.starts_with("http://") {
            let category=SEARCH_TYPES[self.search_kind];
            self.browse(format!("{category} · {q}"),format!("{}:{q}",category.to_ascii_lowercase()));
            return;
        }
        let (tx, rx) = channel();
        self.page = None;
        self.links.clear();
        self.suggestions.clear();
        self.suggestion_job = None;
        self.suggestions_started = false;
        self.shelves.clear();
        self.section.clear();
        self.heading = q.clone();
        self.primed.clear();
        self.prior.clear();
        self.search = Some(rx);
        self.library.follow=false;
        self.show_queue = false;
        self.results.clear();
        self.status.clear();
        let repaint=self.repaint.clone();
        std::thread::spawn(move || {
            let send=|done,result|{
                let sent=tx.send((done,result)).is_ok();
                if sent{if let Some(ctx)=&repaint{ctx.request_repaint();}}
                sent
            };
            let result=music::search_all(&q,|page|send(false,Ok(page)));
            send(true,result);
        });
    }
    fn pos(&self) -> f32 {
        self.offset + self.audio.as_ref().map_or(0., audio::Audio::position)
    }
    fn clear_queue(&mut self) {
        self.remove_on_finish = false;
        self.deck.clear();
        self.stop();
        self.resolve = None;
        self.probe = None;
        self.recovery = Default::default();
        self.library.follow = false;
        if self.section.starts_with("radio:") {
            self.page = None;
        }
        self.drag = None;
        self.queue.clear();
        self.source.clear();
        self.lastfm.reset();
        self.index = 0;
        self.offset = 0.;
        self.status.clear();
    }
    fn clear_upcoming(&mut self) {
        if self.index >= self.queue.len() || (self.audio.is_none() && !self.loading() && self.start.is_none() && !self.remove_on_finish) {
            self.clear_queue();
            return;
        }
        self.library.follow = false;
        if self.section.starts_with("radio:") { self.page = None; }
        self.drag = None;
        self.deck.clear();
        if let Some(audio) = &self.audio { audio.volume(self.volume); }
        self.queue.swap(0, self.index);
        self.queue.truncate(1);
        self.index = 0;
        self.remove_on_finish = true;
    }
    fn finish_retained(&mut self) {
        let i = self.index;
        self.remove_on_finish = false;
        self.queue.remove(i);
        if let Some((next, _, _, _)) = &mut self.deck.incoming {
            if *next > i { *next -= 1; }
        }
        if self.queue.is_empty() {
            self.clear_queue();
        } else if !self.promote() {
            self.play(i % self.queue.len());
        }
    }
    fn stop(&mut self) {
        self.deferred_track=None;
        self.manually_paused = false;
        self.awaiting_first_audio = false;
        self.resolve = None;
        self.retry_audio = None;
        self.audio_attempts = 0;
        self.deck.incoming=None;
        self.deck.shuffle_target=None;
        self.video.stop();
        self.lastfm.pause();
        self.offset = self.pos();
        self.start = None;
        self.audio = None;
        self.seek_preview = None;
        self.pending_seek = None;
    }
    fn loading(&self) -> bool {
        self.resolve.is_some() || self.retry_audio.is_some() || self.deferred_track.is_some()
    }
    fn starting(&self) -> bool {
        self.loading() || (self.start.is_some()
            && self.audio.as_ref().is_some_and(|a| a.position() == 0.))
    }
    fn select_track(&mut self, i: usize, follow: bool) {
        let list = if self.show_queue { &self.queue } else { &self.results };
        let Some(selected) = list.get(i) else { return };
        if self.starting() && self.index == i
            && self.queue.get(i).is_some_and(|t| t.url == selected.url) {
            return;
        }
        self.resolve = None;
        #[cfg(windows)]
        if let Some(session) = &self.system { session.discard_previous_commands(); }
        if !self.show_queue {
            self.remove_on_finish = false;
            self.library.follow = follow;
            self.queue.clone_from(&self.results);
        }
        self.play(i);
    }
    fn play(&mut self, i: usize) {
        if i >= self.queue.len() {
            return;
        }
        if i != self.index { self.remove_on_finish = false; }
        self.stop();
        streams::trace("select");
        self.awaiting_first_audio = true;
        self.playback_error.clear();
        self.lastfm.reset();
        self.recovery = Default::default();
        self.index = i;
        self.offset = 0.;
        self.source.clear();
        self.status.clear();
        let url = self.queue[i].url.clone();
        self.probe=None;
        let now=Instant::now();
        let burst=self.last_selection.replace(now).is_some_and(|last|now.duration_since(last)<Duration::from_millis(350));
        if burst && url.starts_with(music::VIDEO){
            // Change the selection immediately, but only open the final stream.
            let delay=Duration::from_millis(180);
            self.deferred_track=Some((now+delay,url));
            if let Some(ctx)=&self.repaint{ctx.request_repaint_after(delay);}
            return;
        }
        self.open_selected(url);
    }
    fn apply_selection(&mut self,now:Instant){
        let Some((deadline,url))=&self.deferred_track else{return};
        if now<*deadline{
            if let Some(ctx)=&self.repaint{ctx.request_repaint_after(*deadline-now);}
            return;
        }
        let valid=!self.manually_paused && self.queue.get(self.index).is_some_and(|t|t.url==*url);
        let (_,url)=self.deferred_track.take().unwrap();
        if valid {self.open_selected(url);}
    }
    fn open_selected(&mut self,url:String){
        let i=self.index;
        // The video panel starts its decoder after the first audio samples.
        // Do not race a second lookup against a cold audio request.
        if self.queue[i].len == 0. && PathBuf::from(&url).is_file() {
            let (tx, rx) = channel();
            self.probe = Some(rx);
            let path = url.clone();
            std::thread::spawn(move || {
                let len = cmd("ffprobe")
                    .args([
                        "-v",
                        "error",
                        "-show_entries",
                        "format=duration",
                        "-of",
                        "csv=p=0",
                        &path,
                    ])
                    .output()
                    .ok()
                    .and_then(|r| {
                        String::from_utf8_lossy(&r.stdout)
                            .trim()
                            .parse::<f32>()
                            .ok()
                    })
                    .unwrap_or_default();
                let _ = tx.send((path, len));
            });
        }

        if let Some(prepared)=self.deck.take(&url) {
            streams::trace("preloaded");
            self.source=prepared.source.clone();
            self.start_audio(Some(prepared));
        } else if let Some(source) = streams::ready_audio(&url) {
            streams::trace("cached");
            self.source = source;
            self.resume();
        } else {
            self.source.clear();
            streams::trace("lookup");
            self.resolve = Some(streams::PendingAudio::new(url, self));
        }
    }
    fn resume(&mut self) {
        self.manually_paused = false;
        self.playback_error.clear();
        self.start_audio(None);
    }
    fn start_audio(&mut self, prepared: Option<audio::Prepared>) {
        self.retry_audio = None;
        if self.source.is_empty() {
            return;
        }
        if let Some(audio) = &self.audio {
            audio.pause(false);
            if let Some((_,_,_,a))=&self.deck.incoming {a.pause(false)}
        } else {
            let warm = prepared.or_else(|| {
                let track = self.queue.get(self.index)?;
                if self.offset != 0. { return None; }
                self.deck.take(&track.url).filter(|p| p.source == self.source)
            });
            match audio::Audio::start(&self.source,self.offset,self.volume,warm) {
                Ok(audio) => self.audio = Some(audio),
                Err(e) => {
                    if self.audio_attempts < 3 {
                        self.audio_attempts += 1;
                        self.retry_audio = Some(Instant::now() +
                            Duration::from_millis(250 << (self.audio_attempts - 1)));
                        self.status = format!("Retrying audio ({}/3): {e}", self.audio_attempts);
                    } else {
                        self.audio_attempts = 0;
                        self.status = format!("Could not start audio: {e}");
                        self.playback_error = self.status.clone();
                        self.video.stop();
                    }
                    return;
                }
            }
        }
        self.start = Some(Instant::now());
        self.audio_attempts = 0;
        self.status.clear();
    }
    fn pause(&mut self) {
        self.last_selection=None;
        self.deferred_track=None;
        streams::trace("pause");
        self.awaiting_first_audio = false;
        self.manually_paused = true;
        self.retry_audio = None;
        self.audio_attempts = 0;
        self.resolve = None;
        if let Some(audio) = &self.audio {
            audio.pause(true)
        }
        if let Some((_,_,_,a))=&self.deck.incoming {a.pause(true)}
        self.start = None;
        self.lastfm.pause()
    }
    fn request_seek(&mut self, at:f32) {
        if let Some(track)=self.queue.get(self.index).filter(|t|t.url.starts_with(music::VIDEO)){
            self.pending_seek=Some((Instant::now()+Duration::from_millis(240),track.url.clone(),at));
        }else{
            self.seek(at);
        }
    }
    fn apply_seek(&mut self, now:Instant) {
        if let Some((deadline,url,_))=&self.pending_seek {
            if !self.queue.get(self.index).is_some_and(|t|&t.url==url){
                self.pending_seek=None;
            }else if now>=*deadline {
                let (_,_,at)=self.pending_seek.take().unwrap();
                self.seek(at);
            }else if let Some(ctx)=&self.repaint {
                ctx.request_repaint_after(*deadline-now);
            }
        }
    }
    fn seek(&mut self, at: f32) {
        let run = self.start.is_some() || self.loading();
        let paused = self.manually_paused;
        let pending = self.resolve.take().is_some() || self.deferred_track.is_some();
        self.stop();
        self.manually_paused = paused;
        self.offset = at.max(0.);
        if pending {
            self.resolve = Some(streams::PendingAudio::new(self.queue[self.index].url.clone(), self));
        } else if run {
            self.resume()
        }
    }
    fn advance(&mut self, auto: bool) {
        let n = self.queue.len();
        if n == 0 {
            return;
        }
        let i = if auto && self.repeat == 2 {
            self.index
        } else if self.shuffle && n > 1 {
            if let Some(i) = self.deck.shuffle_target.filter(|&i| i < n && i != self.index) {
                self.play(i);
                return;
            }
            let r = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .subsec_nanos() as usize;
            (self.index + 1 + r % (n - 1)) % n
        } else if self.index + 1 == n {
            if auto && self.repeat == 0 {
                self.offset = 0.;
                return;
            }
            0
        } else {
            self.index + 1
        };
        self.play(i)
    }
    fn fallback(&mut self, error: String) {
        streams::trace("fallback");
        if let Some(id) = self
            .queue
            .get(self.index)
            .and_then(|t| t.url.strip_prefix("https://www.youtube.com/watch?v="))
        {
            let safe: String = id
                .chars()
                .map(|c| if c.is_alphanumeric() { c } else { '_' })
                .collect();
            let path = theme::root().join("cache").join(format!("{safe}.mp3"));
            if path.is_file() && self.source != path.to_string_lossy() {
                self.source = path.to_string_lossy().into_owned();
                self.resume();
                return;
            }
        }
        streams::trace("stopped_after_error");
        self.playback_error = error.clone();
        self.status = error
    }
    fn move_playlist_track(&mut self, from:usize, to:usize) {
        let Some(id)=self.section.strip_prefix("VL").filter(|id|id.starts_with("PL")).map(String::from) else {return};
        if self.account.name.is_empty() { self.account.open=true; return; }
        if self.pending_change.is_some() || self.page.is_some() || self.account.task.is_some() {
            self.status="Wait for the playlist to finish loading".into(); return;
        }
        let Some(track)=self.results.get(from) else {return};
        if to>=self.results.len() {return;}
        let item=track.set_video.clone();
        let video=track.url.strip_prefix(music::VIDEO).unwrap_or_default().to_owned();
        let next=successor(from,to,self.results.len()).map(|i|self.results[i].set_video.clone());
        let session=self.account.google.clone();
        if item.is_empty() || next.as_deref()==Some("") || video.is_empty() ||
            (session.is_some() && self.results.iter().any(|t|!t.set_video.starts_with("google-"))) {
            self.status="Cannot reorder this playlist. Reload it and check edit access.".into();return;
        }
        let (tx,rx)=channel();
        let moved=self.results.remove(from);
        self.results.insert(to,moved);
        self.pending_move=Some((self.section.clone(),from,to,item.clone()));
        self.pending_change=Some(rx);
        self.status="Saving playlist order on YouTube…".into();
        std::thread::spawn(move || {
            let _=tx.send(match session {
                Some(g)=>g.move_track(&id,&item,&video,to),
                None=>music::move_track(&id,&item,next.as_deref()),
            });
        });
    }
    fn poll(&mut self) {
        self.apply_selection(Instant::now());
        self.apply_seek(Instant::now());
        self.ensure_autoplay();
        streams::release_idle_worker();
        if let Some(result)=self.likes_sync.as_ref().and_then(|(r,_)|r.try_recv().ok()) {
            self.likes_sync=None;
            match result {
                Ok(page)=>self.apply_likes(&page),
                Err(error) if error=="YouTube Music session expired"=>self.library_failed(error),
                Err(_)=>(),
            }
            self.rating_updates.clear();
        }
        if let Some(result) = self.pending_change.as_ref().and_then(|r| match r.try_recv(){
            Ok(result)=>Some(result),
            Err(TryRecvError::Disconnected) if self.pending_rating.is_some()=>Some(Err("YouTube Music did not confirm the change".into())),
            _=>None,
        }) {
            self.pending_change = None;
            let adding_like=matches!(self.pending_rating,Some((_,true)));
            if self.pending_rating.is_some() {
                let message=match &result {
                    Ok(_) if adding_like=>"Added to Liked songs",
                    Ok(_)=>"Rating updated",
                    Err(error)=>error.as_str(),
                };
                self.rating_notice=Some((Instant::now(),tr(message).to_string()));
            }
            if let Some((id, liked)) = self.pending_rating.take().filter(|_| result.is_ok()) {
                if self.likes_sync.is_some() || self.section=="VLLM" && self.page.is_some() {self.rating_updates.insert(id.clone(),liked);}
                if liked { self.liked.insert(id); } else { self.liked.remove(&id); }
            }
            if let Some((section,from,to,item))=self.pending_move.take() {
                self.library.cache.remove(&section);
                if result.is_err() && self.section==section && from<self.results.len()
                    && self.results.get(to).is_some_and(|t|t.set_video==item) {
                    let moved=self.results.remove(to);
                    self.results.insert(from,moved);
                }
                self.status=result.unwrap_or_else(|e|e);
            } else {
            if result.is_ok() {
                self.library.cache.clear()
            }
            let edited = matches!(result.as_deref(), Ok("YouTube playlist updated" | "Cover window closed"));
            if edited { self.covers = Default::default(); }
            if edited || !adding_like && result.is_ok() && self.section == "FEmusic_liked_playlists" {
                self.browse("Playlists".into(), "FEmusic_liked_playlists".into())
            }
            if (!adding_like || self.section=="VLLM") && result.is_ok() && self.section.starts_with("VL") {
                self.library.cache.remove(&self.section);
                self.browse(self.heading.clone(), self.section.clone());
            }
            match result {
                Err(e)=>self.library_failed(e),
                Ok(message)=>self.status=message,
            }
            }
        }
        if let Some((done, result)) = self.page.as_ref().and_then(|r| r.try_iter().last()) {
            if done {
                self.page = None
            }
            match result {
                Ok(p) => {
                    self.account.checking = false;
                    self.receive_page(p, done)
                }
                Err(e) if self.section == "FEmusic_liked_playlists" || self.section.starts_with("VL") => self.library_failed(e),
                Err(e) => self.status = e,
            }
        }
        if let Some((done,r)) = self.search.as_ref().and_then(|r|match r.try_recv(){
            Ok(first)=>Some(r.try_iter().last().unwrap_or(first)),
            Err(TryRecvError::Disconnected)=>Some((true,Err("Search interrupted".into()))),
            Err(TryRecvError::Empty)=>None,
        }) {
            if done { self.search = None; }
            match r {
                Ok(page) => {
                    self.links=page.links;
                    self.saved_links=self.links.clone();
                    self.covers.artwork.extend(page.artwork);
                    // A click on a partial search must keep its place when
                    // the songs response appends more rows. Respect queue edits.
                    if done && self.library.follow && !self.results.is_empty()
                        && self.queue.len()==self.results.len() && page.tracks.len()>self.queue.len()
                        && self.queue.iter().zip(&page.tracks).all(|(a,b)|a.url==b.url) {
                        self.queue.extend_from_slice(&page.tracks[self.queue.len()..]);
                    }
                    self.results = page.tracks;
                    self.saved_search = self.results.clone();
                    self.status = if self.results.is_empty() && self.links.is_empty() {
                        "No results".into()
                    } else {
                        String::new()
                    }
                }
                Err(e) => self.status = e,
            }
        }
        if self.retry_audio.is_some_and(|at| Instant::now() >= at) {
            streams::trace("auto_resume");
            self.resume();
        }
        if let Some(pending) = &self.resolve { pending.configure(self.volume,self.eq_values()); }
        let resolved = self.resolve.as_mut().and_then(streams::PendingAudio::poll);
        if let Some(r) = resolved {
            self.resolve = None;
            match r {
                Ok((s,stream)) => {
                    streams::trace("resolved");
                    self.source = s;
                    match stream {
                        Ok(audio) => {
                            self.audio = Some(audio);
                            self.playback_error.clear();
                            self.start = Some(Instant::now());
                            self.status.clear();
                        }
                        Err(_) => self.resume(),
                    }
                }
                Err(e) => self.recover(e),
            }
        } else if let (Some(job), Some(track)) = (&mut self.resolve, self.queue.get(self.index)) {
            if let Some(source) = job.cached_fallback(&track.url) {
                streams::trace("cached_takeover");
                self.resolve = None;
                self.source = source;
                self.resume();
            }
        }
        if let Some((path, len)) = self.probe.as_ref().and_then(|r| r.try_recv().ok()) {
            self.probe = None;
            for t in self.queue.iter_mut().filter(|t| t.url == path) {
                t.len = len
            }
        }
        if let Some(track)=self.queue.get_mut(self.index).filter(|t|t.len<=0. && t.url.starts_with(music::VIDEO)){
            if let Some(len)=streams::cached_duration(&track.url){track.len=len;}
        }
        self.transition();
        if let Some(ok) = self.audio.as_mut().filter(|_| !self.manually_paused).and_then(audio::Audio::finished) {
            let interrupted = self.queue.get(self.index).is_some_and(|t|
                t.url.starts_with(music::VIDEO) && t.len > self.pos() + 4.);
            let no_samples = self.audio.as_ref().is_some_and(|a| a.position() == 0.);
            if (no_samples || interrupted) && self.retry_current_source() { return; }
            let error = self.audio.as_ref().unwrap().interruption();
            if interrupted {
                self.stop();
                self.recover(error);
                return;
            }
            if self.remove_on_finish && ok {
                self.finish_retained();
                return;
            }
            if self.promote(){return}
            let next = self.deck.shuffle_target;
            self.stop();
            self.deck.shuffle_target = next;
            if self.remove_on_finish && !ok && self.reached_end(false) {
                self.finish_retained()
            } else if !self.remove_on_finish && self.repeat != 0 && self.reached_end(ok) {
                self.advance(true)
            } else if !ok {
                self.recover(error)
            } else {
                self.advance(true)
            }
        }
        self.monitor();
    }
    fn ensure_autoplay(&mut self) {
        if !self.awaiting_first_audio || self.manually_paused || self.loading() { return; }
        if let Some(audio) = &self.audio {
            if self.start.is_none() { self.resume(); }
            else if audio.position() > 0. {
                streams::trace("samples");
                self.awaiting_first_audio = false;
            }
            return;
        }
        // Repeat the user's Play action once if startup returned to idle.
        if !self.playback_error.is_empty() { return; }
        if !self.source.is_empty() {
            self.resume();
        } else if let Some(track) = self.queue.get(self.index) {
            self.resolve = Some(streams::PendingAudio::new(track.url.clone(),self));
        }
    }
}
// egui 0.29 subtracts predicted_dt from every timer. Media deadlines already
// refer to the next update, so don't wake up a display frame too early.
fn repaint_in(ctx: &Context, delay: Duration) {
    let lead = ctx.input(|i| Duration::try_from_secs_f32(i.predicted_dt).unwrap_or_default());
    ctx.request_repaint_after(delay.max(Duration::from_millis(1)) + lead);
}
fn animation_repaint(ctx: &Context, delay: Duration) {
    // Both viewports are painted together. Let the video timer drive decorative
    // layers instead of waking the GPU again between video frames.
    if ctx.data(|d| d.get_temp::<bool>(Id::new("video_clock"))) == Some(true) {
        return;
    }
    repaint_in(ctx, delay);
}
fn loading_indicator(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.), Sense::hover());
    if !ui.is_rect_visible(rect) { return; }
    let phase = (ui.input(|i| i.time) * 12.) as usize;
    for i in 0..12 {
        let p = rect.center() + Vec2::angled(i as f32 * std::f32::consts::TAU / 12.) * 7.;
        let intensity = 1. - ((phase + 12 - i) % 12) as f32 / 14.;
        ui.painter().circle_filled(p, 1.4, ui.visuals().text_color().gamma_multiply(intensity));
    }
    repaint_in(ui.ctx(), Duration::from_millis(83));
}

#[test]
fn media_timers_do_not_spin() {
    let ctx = Context::default();
    // Drain egui's initial layout and font-atlas repaints.
    for _ in 0..4 { let _ = ctx.run(RawInput::default(), |_| {}); }
    for hz in [60., 120., 144.] {
        let out = ctx.run(RawInput { predicted_dt: 1. / hz, ..Default::default() }, |ctx| {
            repaint_in(ctx, Duration::from_millis(8));
        });
        assert_eq!(out.viewport_output[&ViewportId::ROOT].repaint_delay, Duration::from_millis(8));
    }
}

impl eframe::App for Player {
    fn clear_color(&self, _: &Visuals) -> [f32; 4] {
        [0.; 4]
    }
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        gpu::enable(frame.gl().is_some());
        language::activate(&self.settings.data);
        #[cfg(windows)]
        if self.setup.blocked(ctx) { return; }
        #[cfg(windows)]
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        #[cfg(windows)]
        if let Ok(handle) = frame.window_handle() {
            if let RawWindowHandle::Win32(win) = handle.as_raw() {
                self.owner = win.hwnd.get();
                desktop::follow(self.owner);
            }
        }
        let size = self.settings.data["settings_font_size"]
            .as_u64()
            .unwrap_or(14)
            .clamp(10, 32) as u32;
        ctx.data_mut(|d| d.insert_temp(Id::new("settings_font_size"), size));
        if self.repaint.is_none() { self.repaint = Some(ctx.clone()); }
        self.poll();
        #[cfg(windows)]
        self.system_media(ctx);
        self.equalizer_ui(ctx);
        // Space toggles play/pause when the main window is focused and no text
        // field is capturing the keyboard.
        if ctx.input(|i| i.focused && i.events.iter().any(|e| matches!(e,
            Event::Key { key: Key::Space, pressed: true, repeat: false, .. }))) && !ctx.wants_keyboard_input() {
            if self.start.is_some() || self.loading() {
                streams::trace("space_pause");
                self.pause();
            } else if self.source.is_empty() && !self.queue.is_empty() {
                self.play(self.index);
            } else {
                self.resume();
            }
        }
#[cfg(all(windows,feature="distribution"))]
self.updates.poll();
self.downloader.poll();
        let playhead = self.pos();
        let mut song_menu = SongMenu::default();
        let current = self.queue.get(self.index).map(|t| self.lastfm.edited(t));
        if let Some(t) = &current {
            self.lastfm.lookup(t)
        }
        self.lastfm.update(
            ctx,
            playhead,
            current
                .as_ref()
                .filter(|_| self.start.is_some() && playhead > self.offset),
        );
        if self.restore_account {
            self.theme.window(ctx, false)
        }
        self.account_ui(ctx);
        if let Some((at,message))=&self.rating_notice {
            if at.elapsed()<Duration::from_secs(6) {
                Area::new(Id::new("rating result")).order(Order::Foreground)
                    .anchor(Align2::CENTER_TOP,vec2(0.,75.)).interactable(false)
                    .show(ctx,|ui|{
                        Frame::popup(ui.style()).fill(Color32::from_gray(25)).show(ui,|ui|{
                            ui.set_max_width(420.);
                            ui.colored_label(Color32::WHITE,message);
                        });
                    });
                ctx.request_repaint_after(Duration::from_millis(250));
            } else {self.rating_notice=None;}
        }
        let vp = ctx.input(|i| {
            (
                i.viewport().inner_rect,
                i.viewport().maximized,
                i.viewport().minimized,
            )
        });
        if let (Some(rect), max, min) = vp {
            if max != Some(true) && min != Some(true) && rect.width() > 200. && rect.height() > 200.
            {
                self.settings.size = [rect.width().round(), rect.height().round()]
            }
        }
        let active = self.start.is_some() || self.loading();
        if vp.2 == Some(true) {
            self.video.stop();
            self.theme.move_stickers(ctx, self.owner);
            self.video_initial = None;
            self.persist(false);
            let urgent = self.starting() || self.deck.incoming.is_some()
                || current.as_ref().is_some_and(|t| t.len - playhead < 16.);
            repaint_in(ctx, Duration::from_millis(if !active { 500 } else if urgent { 30 } else { 180 }));
            return;
        }
        if !self.settings.error.is_empty() {
            TopBottomPanel::top("save_error").show(ctx, |ui| {
                ui.colored_label(Color32::LIGHT_RED, &self.settings.error);
            });
        }
        let video_clock = self.start.is_some() && self.video.drives_repaint()
            && self.theme.data["video_panel"]["visible"] == true;
        ctx.data_mut(|d| d.insert_temp(Id::new("video_clock"),video_clock));
        self.theme.paint_window(ctx, self.backdrop.covers_theme(&self.settings.data, current.as_ref()));
        self.backdrop.draw(ctx,&self.settings.data,&self.theme,current.as_ref(),&self.covers);
        let caption=window_caption(&self.theme.data["ventana"],current.as_ref().map(|t|t.title.as_str()));
        if self.window_caption!=caption {
            ctx.send_viewport_cmd(ViewportCommand::Title(caption.clone()));
            self.window_caption=caption;
        }
        self.theme.art_visible = self.backdrop.visible();
        if self.theme.data["ventana"]["custom_bar"] != false {
            if self
                .theme
                .bar(
                    ctx,
                    &self.window_caption,
                    self.theme.color("ventana", "bar_color", Color32::BLACK),
                    self.theme.color("ventana", "title_color", Color32::WHITE),
                    false,
                )
                .0
            {
                ctx.send_viewport_cmd(ViewportCommand::Close)
            }
        }
        if self.theme.move_stickers(ctx, self.owner) {
            self.settings.data["custom"][&self.theme.name]["stickers"] =
                self.theme.data["stickers"].clone();
            self.settings.changed = Some(Instant::now());
            self.editor.sync_stickers(&self.theme.data);
        }
        let urgent = self.loading()
            || self.deck.incoming.is_some()
            || self.queue.get(self.index).is_some_and(|t| {
                let margin = if self.settings.data["crossfade"] == true { 16. } else { 2. };
                t.len <= playhead + margin
            });
        repaint_in(ctx, Duration::from_millis(if !active { 180 } else if urgent { 25 } else { 80 }));
        ctx.input(|i| {
            for f in &i.raw.dropped_files {
                if let Some(p) = &f.path {
                    if p.extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
                    {
                        if self.account.json {
                            self.account.cookies = p.display().to_string()
                        } else {
                            self.account.file = p.display().to_string();
                        }
                        self.account.open = true;
                        continue;
                    }
                    self.library.follow = false;
                    self.queue.push(Track {
                        url: p.display().to_string(),
                        title: p
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        ..Default::default()
                    });
                    self.show_queue = true;
                }
            }
        });
        let search_size = self.settings.data["layout"]["search"]
            .as_f64()
            .unwrap_or(70.) as f32;
        let search_panel = TopBottomPanel::top("search")
            .resizable(false)
            .show_separator_line(false)
            .exact_height(search_size.clamp(45., (ctx.screen_rect().height() * 0.45).max(45.)))
            .frame(self.theme.panel_frame(ctx, "barra_superior"))
            .show(ctx, |ui| {
                self.theme
                    .layer(ui, "fondos_paneles", "barra_superior", ui.max_rect());
                let limit = ui.max_rect();
                ui.set_clip_rect(limit);
                ScrollArea::vertical()
                    .id_salt("search-content")
                    .auto_shrink([false, false])
                    .max_height(limit.height())
                    .show(ui, |ui| {
                        ui.set_width(limit.width());
                        ui.visuals_mut().extreme_bg_color =
                            self.theme
                                .widget("buscador", "fondo", ui.visuals().extreme_bg_color);
                        ui.add_space(10.);
                        ui.horizontal_wrapped(|ui| {
                            self.theme.fonts(ui, "font_search");
                            let r = ui.add(
                                TextEdit::singleline(&mut self.q)
                                    .text_color(self.theme.widget(
                                        "buscador",
                                        "texto",
                                        ui.visuals().text_color(),
                                    ))
                                    .desired_width(320.)
                                    .hint_text(crate::tr("Search or paste a YouTube URL")),
                            );
                            if self.theme.control(ui, "search", "Search").clicked()
                                || r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                            {
                                self.search()
                            }
                            let mut chosen=false;
                            ComboBox::from_id_salt("search-kind")
                                .selected_text(tr(SEARCH_TYPES[self.search_kind])).show_ui(ui,|ui|{
                                    for (index,label) in SEARCH_TYPES.iter().enumerate() {
                                        chosen |= ui.selectable_value(&mut self.search_kind,index,tr(label)).clicked();
                                    }
                                });
                            if chosen {
                                if !self.q.trim().is_empty() { self.search(); }
                                else if self.search_kind==1 { self.open_songs(); }
                            }
                            if self.theme.action_button(ui, crate::tr("Open URL")).clicked() {
                                ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
                                r.request_focus();
                            }
                            if self.lyrics.pending.is_some()
                                || self.page.is_some()
                                || self.pending_change.is_some()
                                || self.search.is_some()
                            {
                                loading_indicator(ui);
                            }
                            if self.starting() && ui.small_button(crate::tr("Cancel loading")).clicked() {
                                streams::trace("cancel_loading");
                                self.pause();
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if self
                                    .theme
                                    .action_button(
                                        ui,
                                        if self.account.startup_pending || self.account.checking && (self.page.is_some() || self.account.startup_library.is_some()) {
                                            tr("Connecting...")
                                        } else if cfg!(target_os="linux") && self.account.name.is_empty() {
                                            tr("Sign in with Google")
                                        } else if self.account.name.is_empty() || self.settings.data["hide_account_name"] == true {
                                            tr("Google account")
                                        } else {
                                            &self.account.name
                                        },
                                    )
                                    .clicked()
                                {
                                    self.account.open = true
                                }
                                if self.theme.action_button(ui, "Last.fm").clicked() {
                                    self.lastfm.open = true
                                }
                                if self.theme.action_button(ui, crate::tr("Customize")).clicked() {
                                    self.custom = true
                                }
                                if self.theme.action_button(ui, crate::tr("Song details")).clicked() {
                                    self.details = current.clone();
                                    if let Some(t) = &self.details {
                                        self.album = self.lastfm.album(t)
                                    }
                                }
                            });
                        });
                        ui.add_space(8.);
                        if self.resolve.is_some() && self.status.is_empty() {
                            ui.label(crate::tr("Loading audio… Playback starts automatically."));
                        } else if !self.status.is_empty() {
                            ui.colored_label(Color32::LIGHT_RED, tr(&self.status));
                        }
                    });
            });
        self.divider(ctx, "search", search_panel.response.rect, 45.);
        let player_size = self.settings.data["layout"]["player"]
            .as_f64()
            .unwrap_or(135.) as f32;
        let player_panel = TopBottomPanel::bottom("transport")
            .resizable(false)
            .show_separator_line(false)
            .exact_height(player_size.clamp(80., (ctx.screen_rect().height() * 0.45).max(80.)))
            .frame(self.theme.panel_frame(ctx, "reproductor"))
            .show(ctx, |ui| {
                self.theme
                    .layer(ui, "fondos_paneles", "reproductor", ui.max_rect());
                let limit = ui.max_rect();
                ui.set_clip_rect(limit);
                ScrollArea::vertical()
                    .id_salt("player-content")
                    .auto_shrink([false, false])
                    .max_height(limit.height())
                    .show(ui, |ui| {
                        ui.set_width(limit.width());
                        ui.add_space(10.);
                        let track = current.clone().unwrap_or_default();
                        ui.horizontal_top(|ui| {
                            if !track.url.is_empty() {
                                if let Some(id) = self.covers.get(ctx, &track.url) {
                                    let side = (limit.height() - 22.).clamp(
                                        36.,
                                        ui.available_width().mul_add(0.18, 0.).clamp(36., 192.),
                                    );
                                    ui.image((id, Vec2::splat(side)));
                                }
                            }
                            ui.vertical(|ui| {
                                ui.set_width(ui.available_width());
                                self.theme.fonts(ui, "font_times");
                                let title = ui.add(
                                    Label::new(
                                        RichText::new(self.lastfm.title(&track))
                                            .strong()
                                            .color(self.theme.color(
                                                "lista",
                                                "playing_color",
                                                ui.visuals().text_color(),
                                            ))
                                            .size(self.theme.num("texto", "font_player", 14.)),
                                    )
                                    .sense(Sense::click()),
                                );
                                if current.is_some() {
                                    song_menu.show(
                                        &title,
                                        &track,
                                        &self.theme,
                                        &self.playlists,
                                        self.radio_unheard,
                                        &self.section,
                                    );
                                }
                                if !ui.input(|i|i.pointer.primary_down() || i.pointer.primary_released()){
                                    self.seek_preview=None;
                                }
                                let display_pos = self.seek_preview.or_else(||self.pending_seek.as_ref().map(|p|p.2)).unwrap_or_else(|| self.pos());
                                // The slider max must be the track duration only.
                                // Including the playhead made it pin to the end.
                                let len = track.len.max(1.);
                                let mut pos = if track.len > 0. {
                                    display_pos.min(track.len)
                                } else {
                                    0.
                                };
                                ui.horizontal(|ui| {
                                    let h = self.theme.num("texto", "font_times", 14.) + 8.;
                                    self.theme.layer(
                                        ui,
                                        "fondos_paneles",
                                        "progreso",
                                        Rect::from_min_size(
                                            ui.cursor().min,
                                            vec2(ui.available_width(), h),
                                        ),
                                    );
                                    self.theme.slider_style(ui, "slider_progreso");
                                    let width = self.theme.num("texto", "font_times", 14.)
                                        * if len >= 3600. { 5. } else { 3.4 };
                                    ui.add_sized([width, h], Label::new(clock(display_pos)).truncate());
                                    ui.spacing_mut().slider_width = (ui.available_width()
                                        - width
                                        - ui.spacing().item_spacing.x * 2.)
                                        .max(30.);
                                    let r=layout::progress(ui,&mut pos,len,track.len>0. && self.resolve.is_none());
                                    if r.dragged() {
                                        self.pending_seek=None;
                                        self.seek_preview = Some(pos)
                                    } else if r.drag_stopped() || r.clicked() {
                                        self.seek_preview=None;
                                        self.request_seek(pos)
                                    }
                                    ui.add_sized(
                                        [width, h],
                                        Label::new(clock(track.len)).truncate(),
                                    );
                                });
                                let controls_height=self.theme.num("botones","tamano",44.).clamp(24.,90.)
                                    .max(self.theme.num("texto","font_volume",14.).clamp(7.,80.)+14.)
                                    .max(self.theme.num("texto","font_controls",14.).clamp(7.,80.)+14.);
                                ScrollArea::horizontal().id_salt("transport-controls").auto_shrink([false,true]).show(ui,|ui|{
                                ui.allocate_ui_with_layout(vec2(ui.available_width(),controls_height),Layout::left_to_right(Align::Center),|ui| {
                                    self.theme.fonts(ui, "font_controls");
                                    if self.theme.control(ui, "prev", "Previous").clicked() {
                                        self.play(self.index.saturating_sub(1))
                                    }
                                    let running = self.start.is_some() || self.loading();
                                    if self
                                        .theme
                                        .control(
                                            ui,
                                            if running { "pause" } else { "play" },
                                            if running { "Pause" } else { "Play" },
                                        )
                                        .clicked()
                                    {
                                        if running {
                                            streams::trace("button_pause");
                                            self.pause()
                                        } else if self.source.is_empty() {
                                            self.play(self.index)
                                        } else {
                                            self.resume()
                                        }
                                    }
                                    if self.theme.control(ui, "next", "Next").clicked() {
                                        self.advance(false)
                                    }
                                    if self
                                        .theme
                                        .control(
                                            ui,
                                            if self.shuffle {
                                                "shuffle_on"
                                            } else {
                                                "shuffle"
                                            },
                                            "Shuffle",
                                        )
                                        .clicked()
                                    {
                                        self.shuffle = !self.shuffle
                                    }
                                    if self
                                        .theme
                                        .control(
                                            ui,
                                            ["loop_off", "loop_all", "loop_one"][self.repeat],
                                            ["Repeat off", "Repeat all", "Repeat one"][self.repeat],
                                        )
                                        .clicked()
                                    {
                                        self.repeat = (self.repeat + 1) % 3
                                    }
                                    self.heart(ui,&track);
                                    let art = self.settings.data["art_background"] == true;
                                    if self.theme.control(ui, if art {"art_on"} else {"art_off"},
                                        if art {"Hide artwork background"} else {"Use current artwork as background"}).clicked() {
                                        self.settings.data["art_background"] = (!art).into();
                                        self.settings.changed = Some(Instant::now());
                                        ctx.request_repaint();
                                    }
                                    let visible = self.theme.data["video_panel"]["visible"] == true;
                                    if self.theme.control(ui, if visible {"video_on"} else {"video_off"},
                                        if visible {"Hide video"} else {"Show video"}).clicked()
                                    {
                                        self.toggle_video();
                                    }
                                    let fade=self.settings.data["crossfade"]==true;
                                    if self.theme.control(ui, if fade {"fade_on"} else {"fade_off"},
                                        if fade {"Disable crossfade"} else {"Enable crossfade"}).clicked(){
                                        self.settings.data["crossfade"]=(!fade).into();
                                        self.settings.changed=Some(Instant::now());
                                    }
                                    if self.theme.action_button(ui,"EQ").on_hover_text(crate::tr("Equalizer")).clicked(){self.deck.equalizer=true;}
                                    self.theme.slider_style(ui, "slider_volumen");
                                    {
                                        self.theme.layer(
                                            ui,
                                            "fondos_paneles",
                                            "volumen",
                                            Rect::from_min_size(
                                                ui.cursor().min,
                                                vec2((ui.max_rect().width()*0.10).clamp(58.,120.)+115.,controls_height),
                                            ),
                                        );
                                        let step = self
                                            .theme
                                            .num("botones", "volume_step", 1.)
                                            .clamp(0.00001, 100.);
                                        self.theme.fonts(ui, "font_volume");

                                        if self
                                            .theme
                                            .action_button(ui, "-")
                                            .on_hover_text(crate::tr("Volume down"))
                                            .clicked()
                                        {
                                            self.volume = (self.volume - step).max(0.)
                                        }
                                        ui.spacing_mut().slider_width = (ui.max_rect().width()*0.10).clamp(58.,120.);
                                        ui.add(
                                            Slider::new(&mut self.volume, 0.0..=100.0)
                                                .show_value(false),
                                        );
                                        if self
                                            .theme
                                            .action_button(ui, "+")
                                            .on_hover_text(crate::tr("Volume up"))
                                            .clicked()
                                        {
                                            self.volume = (self.volume + step).min(100.)
                                        }
                                        ui.label(format!(
                                            "{}%",
                                            format!("{:.5}", self.volume)
                                                .trim_end_matches('0')
                                                .trim_end_matches('.')
                                        ));
                                    }
                                    if let Some(t) = current.as_ref() {
                                        self.downloader
                                            .set_target(t.url.clone(), t.title.clone());
                                        ui.add_space(10.);
                                        self.theme.fonts(ui,"font_controls");
                                        self.downloader.ui(ui, ctx,&self.theme);
                                    }
                                });
                                });
                                ui.add_space(12.);
                            });
                        });
                    });
            });
        self.divider(ctx, "player", player_panel.response.rect, 80.);
        if let Some(t) = &mut self.details {
            let mut open = true;
            let mut saved = false;
            desktop::dialog(ctx, "Song details", &mut open, [510., 565.], |ui| {
                ScrollArea::vertical().id_salt("detail-scroll").show(ui,|ui| {
                saved = self.lastfm.edit(ui, t, &mut self.album);
                ui.label(clock(t.len));
                ui.label(&t.url);
                if self.theme.action_button(ui, crate::tr("Copy URL")).clicked() {
                    ctx.copy_text(t.url.clone())
                }
                self.stats.show(ui,&t.url);
                });
            });
            if !open || saved {
                self.details = None
            }
        }
        self.video_panel(ctx);
        self.customize(ctx);
        #[cfg(target_os="linux")]
        self.setup.show(ctx);
        let sidebar_size = self.settings.data["layout"]["sidebar"]
            .as_f64()
            .unwrap_or(190.) as f32;
        let sidebar_rect = sidebar_panel(ctx, sidebar_size, |ui| {
                ui.set_clip_rect(ui.max_rect());
                self.theme
                    .layer(ui, "fondos_paneles", "lateral", ui.max_rect());
                self.theme.fonts(ui, "font_menu");
                let mut order = self.theme.data["sidebar_orden"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                for k in [
                    "inicio",
                    "buscar",
                    "playlists",
                    "favoritas",
                    "cola",
                    "explorar",
                ] {
                    if !order.iter().any(|v| v == k) {
                        order.push(Value::from(k))
                    }
                }
                for k in order {
                    let (label, url) = match k.as_str().unwrap_or_default() {
                        "buscar" => ("Search", ""),
                        "cola" => ("Queue", ""),
                        "favoritas" => ("Liked", "VLLM"),
                        "playlists" => ("Playlists", "FEmusic_liked_playlists"),
                        "inicio" => ("Home", "FEmusic_home"),
                        "explorar" => ("Explore", "FEmusic_explore"),
                        _ => continue,
                    };
                    let label = if k == "cola" {
                        format!("{} ({})", tr("Queue"), self.queue.len())
                    } else {
                        label.to_owned()
                    };
                    let selected = if self.show_queue {
                        k == "cola"
                    } else if self.section.is_empty() {
                        k == "buscar"
                    } else {
                        self.section == url
                    };
                    if self
                        .theme
                        .menu_button(ui, k.as_str().unwrap_or_default(), tr(&label), selected)
                        .clicked()
                    {
                        if url.is_empty() {
                            self.show_queue = k == "cola";
                            if !self.show_queue {
                                self.page = None;
                                self.section.clear();
                                self.heading.clear();
                                self.links.clear();
                                self.suggestions.clear();
        self.suggestion_job = None;
        self.suggestions_started = false;
                                self.shelves.clear();
                                self.results = self.saved_search.clone();
                                self.links = self.saved_links.clone();
                                self.prior.clear();
                                self.status.clear()
                            }
                        } else {
                            self.browse(label, url.into());
                            self.prior.clear()
                        }
                    }
                }
                ui.separator();
                if self.theme.playlist_button(ui, crate::tr("+ New YT playlist"),ui.available_width()).clicked() {
                    self.new_video = Some(String::new())
                }
                let mut selected = None;
                let focus=self.theme.playlist_button(ui,crate::tr("Search Playlists"),ui.available_width()).clicked();
                if focus {
                    self.playlist_filter=if self.playlist_filter.is_some(){None}else{Some(String::new())};
                }
                if let Some(query)=&mut self.playlist_filter {
                    let field=ui.add(TextEdit::singleline(query).hint_text(crate::tr("Filter my playlists")).desired_width(ui.available_width()));
                    if focus { field.request_focus(); }
                    if field.changed() { ui.ctx().request_repaint(); }
                    if field.lost_focus() && ui.input(|i|i.key_pressed(Key::Escape)) {self.playlist_filter=None;}
                }
                let mut pins:Vec<String>=serde_json::from_value(self.settings.data["pinned_playlists"].clone()).unwrap_or_default();
                let rows=library_rows(&self.playlists,&pins,self.playlist_filter.as_deref().unwrap_or_default());
                let library_height = ui.available_height().max(25.);
                self.theme.layer(
                    ui,
                    "fondos_paneles",
                    "lateral_playlists",
                    Rect::from_min_size(
                        ui.cursor().min,
                        vec2(ui.available_width(), library_height),
                    ),
                );
                ScrollArea::vertical()
                    .id_salt("library")
                    .max_height(library_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.theme.fonts(ui, "font_library");
                        if rows.is_empty() && self.playlist_filter.is_some() {
                            ui.label(if self.playlists.is_empty() {tr("Open Playlists to load your library")} else {tr("No matching playlists")});
                        }
                        for (name,id) in rows {
                            let pinned=pins.contains(id);
                            let label=if pinned {format!("★ {name}")} else {name.clone()};
                            let row=ui.push_id(id,|ui|self.theme.playlist_button(ui,&label,ui.available_width())).inner;
                            row.context_menu(|ui|{
                                if ui.button(if pinned {tr("Unpin playlist")} else {tr("Pin playlist")}).clicked() {
                                    if pinned {pins.retain(|p|p!=id);} else {pins.push(id.clone());}
                                    self.settings.data["pinned_playlists"]=serde_json::json!(pins);
                                    self.settings.changed=Some(Instant::now());
                                    ui.close_menu();
                                }
                                if id.starts_with("VLPL") && ui.button(crate::tr("Edit YouTube playlist")).clicked() {
                                    self.playlist_edit=Some(editor::Editor::new(name,id));
                                    ui.close_menu();
                                }
                            });
                            if row.clicked()
                            {
                                selected = Some((name.clone(), id.clone()))
                            }
                        }
                    });
                if let Some((name, id)) = selected {
                    self.browse(name, id)
                }
            });

        let width=sidebar_rect.width().round() as i64;
        if width != sidebar_size.clamp(100.,sidebar_limit(ctx)).round() as i64 {
            self.settings.data["layout"]["sidebar"]=width.into();
            self.settings.changed=Some(Instant::now());
        }
        self.playlist_editor(ctx);
        if let Some(video) = self.new_video.clone() {
            let mut open = true;
            desktop::dialog(
                ctx,
                "New private YouTube playlist",
                &mut open,
                [410., 155.],
                |ui| {
                    ui.text_edit_singleline(&mut self.new_title);
                    if ui
                        .add_enabled(
                            !self.new_title.trim().is_empty() && self.pending_change.is_none(),
                            Button::new(crate::tr("Create")),
                        )
                        .clicked()
                    {
                        self.change(format!("new:{}", self.new_title.trim()), video);
                        self.new_title.clear();
                        self.new_video = None
                    }
                },
            );
            if !open {
                self.new_video = None
            }
        }
        if let Some(at)=self.lyrics.show(ctx,current.as_ref(),self.pos()){self.request_seek(at);}
        CentralPanel::default()
            .frame(Frame::none().inner_margin(8.))
            .show(ctx, |ui| {
                let section = if self.show_queue {
                    "cola"
                } else {
                    match self.section.as_str() {
                        "FEmusic_home" => "inicio",
                        "FEmusic_explore" => "explorar",
                        "VLLM" => "favoritas",
                        "FEmusic_liked_playlists" => "playlists",
                        v if v.starts_with("VL") => "playlist_tracks",
                        _ => "buscar",
                    }
                };
                self.theme
                    .layer(ui, "fondos_secciones", section, ui.max_rect());
                ScrollArea::horizontal()
                    .id_salt("header-actions")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let title = if self.show_queue {
                                "Queue"
                            } else if self.heading.is_empty() {
                                "Search songs or open a playlist"
                            } else {
                                &self.heading
                            };
                            let size = self
                                .theme
                                .num("lista", "playlist_button_size", 14.)
                                .clamp(7., 52.);
                            for style in [TextStyle::Button, TextStyle::Body] {
                                ui.style_mut()
                                    .text_styles
                                    .insert(style, FontId::proportional(size));
                            }
                            let title = tr(title);
                            let count = format!("{} {}", self.results.len(), tr("tracks"));
                            let reserve = if self.show_queue {
                                0.
                            } else {
                                [
                                    (!self.prior.is_empty(), "Back"),
                                    (!self.results.is_empty(), "Add all to queue"),
                                    (
                                        (self.section.starts_with("VL")
                                            || playlist::channel_id(&self.section)),
                                        "Refresh",
                                    ),
                                    (
                                        (self.section.starts_with("VL")
                                            || playlist::channel_id(&self.section)),
                                        count.as_str(),
                                    ),
                                ]
                                .into_iter()
                                .filter(|(show, _)| *show)
                                .map(|(_, label)| {
                                    ui.painter()
                                        .layout_no_wrap(
                                            tr(label).into(),
                                            FontId::proportional(size),
                                            Color32::WHITE,
                                        )
                                        .size()
                                        .x
                                        + 2. * self.theme.num(
                                            "lista",
                                            "playlist_button_padding",
                                            10.,
                                        )
                                        + 4.
                                        + ui.spacing().item_spacing.x
                                })
                                .sum::<f32>()
                            };
                            let max = (ui.available_width() - reserve).max(38.);
                            let header_font = FontId::proportional(self.theme.num(
                                "texto",
                                "font_playlist_header",
                                16.,
                            ));
                            let text = RichText::new(title).font(header_font.clone());
                            let galley = ui.painter().layout_no_wrap(
                                title.into(),
                                header_font,
                                Color32::WHITE,
                            );
                            ui.add_sized(
                                [max.min(galley.size().x + 2.), galley.size().y],
                                Label::new(text).truncate(),
                            );
                            if self.show_queue {
                                if !self.queue.is_empty() && self.theme.header_button(ui,"Clear queue")
                                    .on_hover_text(crate::tr("Keep the current song until it ends, then remove it too")).clicked() {
                                    self.clear_upcoming();
                                }
                            } else {
                                if !self.prior.is_empty()
                                    && self.theme.header_button(ui, "Back").clicked()
                                {
                                    let (title, id) = self.prior.pop().unwrap();
                                    self.section.clear();
                                    self.browse(title, id)
                                }

                                if !self.show_queue
                                    && !self.results.is_empty()
                                    && self.theme.header_button(ui, "Add all to queue").clicked()
                                {
                                    self.library.follow = false;
                                    self.queue.extend(self.results.iter().cloned())
                                }
                                if !self.show_queue
                                    && (self.section.starts_with("VL")
                                        || playlist::channel_id(&self.section))
                                {
                                    if self.page.is_some() {
                                        loading_indicator(ui);
                                    } else if self.theme.header_button(ui, "Refresh").clicked() {
                                        self.library.cache.remove(&self.section);
                                        self.browse(self.heading.clone(), self.section.clone())
                                    }
                                    ui.label(RichText::new(count).size(size));
                                }
                                if !self.show_queue && self.section.starts_with("radio:") {
                                    let mut discovery = self.radio_unheard;
                                    if ui
                                        .checkbox(&mut discovery, crate::tr("Discover unheard songs only"))
                                        .clicked()
                                    {
                                        self.radio_unheard = discovery;
                                        self.settings.data["radio_unheard"] = discovery.into();
                                        self.settings.changed = Some(Instant::now());
                                        self.library.cache.remove(&self.section);
                                        let name = self.heading.clone();
                                        let id = self.section.clone();
                                        self.browse(name, id)
                                    }
                                    ui.label(
                                        RichText::new(crate::tr("Skips songs you already played (Last.fm)"))
                                            .weak(),
                                    );
                                }
                            }
                        });
                    });
                let channel_view=!self.show_queue && playlist::channel_id(&self.section);
                if channel_view {
                    ui.horizontal_wrapped(|ui|{
                        if let Some(tex)=self.covers.get(ctx,&self.section) {
                            ui.image((tex,Vec2::splat(38.)));
                        }
                        let field=ui.add(TextEdit::singleline(&mut self.channel_filter).hint_text(crate::tr("Search this channel")).desired_width(205.));
                        let clear=!self.channel_filter.is_empty() && ui.small_button(crate::tr("Clear")).clicked();
                        if clear {self.channel_filter.clear();}
                        if clear || field.changed() {self.filter_channel();}
                    });
                    if self.results.is_empty() && !self.channel_filter.is_empty() {
                        ui.label(if self.page.is_some() {tr("Searching channel…")} else {tr("No matching songs or videos")});
                    }
                }
                // Playlist pages show only their own tracks. Channel pages keep
                // the collection row so you can still reach their playlists.
                if !self.show_queue
                    && !self.links.is_empty()
                    && !self.section.starts_with("VL")
                {
                    self.theme.fonts(ui, "font_collections");
                    let mut selected = None;
                    let mixed=!channel_view && !self.results.is_empty();
                    let available=ui.available_height().max(1.);
                    let gap=ui.spacing().item_spacing.y;
                    let usable=(available-12.-gap*2.).max(1.);
                    let share=self.settings.data["channel_split"].as_f64().unwrap_or(35.) as f32;
                    let caption=ui.text_style_height(&TextStyle::Button)+12.;
                    let height=if channel_view {
                        collection_height(usable,share)
                    } else if mixed {
                        (available*0.25).clamp(68.,100.)
                    } else {available};
                    layout::avoid(ui,self.obstruction,height,|ui,_|{
                        if channel_view {
                            // Scroll a virtual grid, painting only whole rows at fixed viewport positions.
                            ScrollArea::vertical().id_salt(("artist-grid",&self.section))
                                .auto_shrink([false,false]).max_height(height).show_viewport(ui,|ui,view|{
                                    let area=ui.max_rect();
                                    let spacing=ui.spacing().item_spacing;
                                    let (rows,cols,side)=album_grid(area.width(),view.height(),caption,spacing);
                                    let pitch=side+caption+spacing.y;
                                    let total=self.links.len().div_ceil(cols);
                                    let extra=total.saturating_sub(rows);
                                    ui.set_min_height(view.height()+extra as f32*pitch);
                                    let first=((view.min.y/pitch).round().max(0.) as usize).min(extra);
                                    let origin=area.min+view.min.to_vec2();
                                    let bounds=Rect::from_min_size(origin,view.size());
                                    for (slot,(name,id)) in self.links.iter().skip(first*cols).take(rows*cols).enumerate() {
                                        let pos=origin+vec2((slot%cols) as f32*(side+spacing.x),(slot/cols) as f32*pitch);
                                        let rect=Rect::from_min_size(pos,vec2(side,side+caption));
                                        if rect.bottom()>bounds.bottom()+0.01 {break;}
                                        ui.scope_builder(UiBuilder::new().id_salt(id).max_rect(rect).layout(Layout::top_down(Align::Min)),|ui|{
                                            ui.set_clip_rect(ui.clip_rect().intersect(bounds));
                                            let card=self.covers.fitted_tile(ui,name,id,side,false);
                                            editor::menu(&card,name,id,&mut self.playlist_edit);
                                            if card.clicked() {selected=Some((name.clone(),id.clone()));}
                                        });
                                    }
                                });
                            return;
                        }
                        let scroll=if mixed {ScrollArea::horizontal()} else {ScrollArea::vertical()};
                        scroll.id_salt(("collections",&self.section,mixed)).auto_shrink([false,false])
                            .max_height(height).show(ui,|ui|{
                                let mut cards=|ui:&mut Ui|{
                                    for (name,id) in &self.links {
                                        let row=if mixed {
                                            self.covers.fitted_tile(ui,name,id,height-6.,true)
                                        } else {self.covers.tile(ui,name,id)};
                                        editor::menu(&row,name,id,&mut self.playlist_edit);
                                        if row.clicked() {selected=Some((name.clone(),id.clone()));}
                                    }
                                };
                                if mixed {ui.horizontal(&mut cards);} else {ui.horizontal_wrapped(&mut cards);}
                            });
                    });
                    if channel_view {
                        let (rail,drag)=ui.allocate_exact_size(vec2(ui.available_width(),12.),Sense::drag());
                        let drag=drag.on_hover_cursor(CursorIcon::ResizeVertical);
                        let active=drag.hovered() || drag.dragged();
                        let color=if active {Color32::WHITE} else {
                            self.theme.color("texto","color_acento",Color32::LIGHT_GRAY)
                        };
                        ui.painter().line_segment([rail.left_center(),rail.right_center()],Stroke::new(1.,color.gamma_multiply(0.25)));
                        ui.painter().rect_filled(Rect::from_center_size(rail.center(),vec2(44.,4.)),2.,color);
                        if drag.dragged() {
                            let next=collection_height(usable,100.*(height+drag.drag_delta().y)/usable);
                            self.settings.data["channel_split"]=(100.*next/usable).into();
                            self.settings.changed=Some(Instant::now());
                            ctx.request_repaint();
                        }
                    }
                    if let Some((name, id)) = selected {
                        self.browse(name, id)
                    }
                }

                let mut action = None;
                let mut hovered_track = None;
                self.hovered_card = None;
                let mut visible_tracks = 0..0;

                let mut target = None;

                // Home and Explore use titled shelves of cards; the flat
                // track list below is only for playlists, search and queue.
                let grouped = !self.show_queue
                    && matches!(self.section.as_str(), "FEmusic_home" | "FEmusic_explore")
                    && self
                        .shelves
                        .iter()
                        .any(|s| !s.items.is_empty() || !s.links.is_empty());
                let row = self.theme.row.max(
                    if self.theme.data["lista"]["mostrar_thumbnails"] == false {
                        0.
                    } else {
                        self.theme
                            .num("lista", "tamano_thumbnail", 44.)
                            .clamp(1., 1024.)
                            + 6.
                    },
                );
                let playlist_view = !self.show_queue && self.section.starts_with("VL");
                if !grouped && (playlist_view || if self.show_queue { !self.queue.is_empty() } else { !self.results.is_empty() }) {
                ScrollArea::vertical().id_salt(("tracks", &self.section, self.show_queue)).show_viewport(ui, |ui, viewport| {
                    let list = if self.show_queue { &self.queue } else { &self.results };
                    if self.drag.is_some() && ui.input(|i|i.pointer.primary_down()) {
                        let clip=ui.clip_rect();
                        if let Some(pos)=ui.input(|i|i.pointer.hover_pos()).filter(|p|clip.contains(*p)) {
                            let speed=if pos.y<clip.top()+28. { 1. } else if pos.y>clip.bottom()-28. { -1. } else { 0. };
                            if speed!=0. {
                                ui.scroll_with_delta(vec2(0.,speed*ui.input(|i|i.stable_dt.min(0.05))*450.));
                                ctx.request_repaint();
                            }
                        }
                    }
                    let stride = row + ui.spacing().item_spacing.y;
                    let first = ((viewport.min.y / stride) as usize).min(list.len());
                    let end = ((viewport.max.y / stride).ceil() as usize + 1).min(list.len());
                    visible_tracks = first..end.min(first + 3);
                    let count = list.len();
                    ui.add_space(first as f32 * stride);
                    ui.skip_ahead_auto_ids(first);
                    let origin=ui.cursor().top()-first as f32*stride;
                    let pointer=ui.input(|i|i.pointer.interact_pos());
                    let source=self.drag.as_ref().filter(|(_,q,s)|*q==self.show_queue && s==&self.section).map(|d|d.0);
                    if let (Some(_),Some(pos))=(source,pointer.filter(|p|ui.clip_rect().contains(*p))) {
                        let slot=(pos.y-origin)/stride;
                        if slot>=0. && slot<count as f32 { target=Some(slot as usize); }
                        ctx.set_cursor_icon(CursorIcon::Grabbing);
                    }
                    let range = first..end;
                    for i in range {
                        let t = &self.lastfm.edited(&list[i]);
                        ui.horizontal(|ui| {
                            let (rect, r) = ui.allocate_exact_size(
                                vec2((ui.available_width() - if !self.show_queue && self.section.starts_with("VL") { 110. } else { 44. }).max(60.), row),
                                Sense::click_and_drag(),
                            );
                            let shift=match (source,target) {
                                (Some(a),Some(b)) if a<i && i<=b => -stride,
                                (Some(a),Some(b)) if b<=i && i<a => stride,
                                _=>0.,
                            };
                            let lifted=source==Some(i);
                            let anim=ui.id().with(("slide",&self.section,self.show_queue,i));
                            let dy=if source.is_some() {ctx.animate_value_with_time(anim,shift,0.14)} else {0.};
                            let rect=rect.translate(vec2(0.,if lifted {
                                pointer.map_or(0.,|p|p.y-rect.center().y)
                            } else {dy}));
                            let paint=if lifted {
                                let painter=ctx.layer_painter(LayerId::new(Order::Tooltip,anim)).with_clip_rect(ui.clip_rect().intersect(rect));
                                painter.rect_filled(rect,4.,ui.visuals().window_fill());
                                painter.rect_filled(rect,4.,ui.visuals().selection.bg_fill);
                                painter
                            } else { ui.painter().with_clip_rect(rect) };
                            if self.theme.data["lista"]["fondo_texto_filas"] == true {
                                paint.rect_filled(
                                    rect,
                                    2.,
                                    self.theme
                                        .color("lista", "color_fondo", Color32::TRANSPARENT),
                                );
                            }
                            let active = if self.show_queue {
                                self.index == i && current.is_some()
                            } else {
                                current.as_ref().is_some_and(|track| track.url == t.url)
                            };
                            if r.hovered() && !active && source.is_none() && t.url.starts_with(music::VIDEO) {
                                hovered_track = Some(t.url.clone());
                            }
                            if active || r.hovered() {
                                let fill = if active {
                                    self.theme.color(
                                        "lista",
                                        "color_item_activo",
                                        ui.visuals().selection.bg_fill,
                                    )
                                } else {
                                    self.theme.color(
                                        "lista",
                                        "color_item_hover",
                                        ui.visuals().widgets.hovered.weak_bg_fill,
                                    )
                                };
                                paint.rect_filled(rect, 3., fill);
                            }
                            let size = if self.theme.data["lista"]["mostrar_thumbnails"] == false {
                                0.
                            } else {
                                self.theme
                                    .num("lista", "tamano_thumbnail", 44.)
                                    .clamp(1., row - 6.)
                            };
                            let cover = Rect::from_min_size(
                                rect.left_top() + vec2(3., 3.),
                                vec2(size, size),
                            );
                            #[cfg(test)]
                            if i < 3 { ctx.data_mut(|d| d.insert_temp(Id::new(("test-cover",i)),cover)); }
                            if size == 0. {
                            } else if let Some(id) = self.covers.get(ctx, &t.url) {
                                paint.image(
                                    id,
                                    cover,
                                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                    Color32::WHITE,
                                );
                            } else {
                                paint.text(
                                    cover.center(),
                                    Align2::CENTER_CENTER,
                                    i + 1,
                                    FontId::proportional(14.),
                                    ui.visuals().text_color(),
                                );
                            }
                            let text = paint.with_clip_rect(Rect::from_min_max(
                                rect.min,
                                rect.max - vec2(54., 0.),
                            ));
                            let left = rect.left_center() + vec2(size + 12., 0.);
                            let title_rect = text.text(
                                left,
                                Align2::LEFT_BOTTOM,
                                self.lastfm.title(t),
                                FontId::proportional(
                                    self.theme
                                        .num("texto", "fuente_tam_lista", 12.)
                                        .clamp(7., 36.)
                                        * self
                                            .theme
                                            .num("lista", "escala_canciones", 1.)
                                            .clamp(0.5, 3.),
                                ),
                                if active {
                                    self.theme.color(
                                        "lista",
                                        "playing_color",
                                        ui.visuals().text_color(),
                                    )
                                } else {
                                    ui.visuals().text_color()
                                },
                            );
                            if self.theme.data["lista"]["subrayar_titulos"] == true {
                                text.line_segment(
                                    [title_rect.left_bottom(), title_rect.right_bottom()],
                                    Stroke::new(1.0_f32, ui.visuals().text_color()),
                                );
                            }
                            let artist_rect = text.text(
                                left,
                                Align2::LEFT_TOP,
                                &t.artist,
                                FontId::proportional(
                                    self.theme
                                        .num("texto", "fuente_tam_pequena", 10.)
                                        .clamp(6., 36.)
                                        * 1.3,
                                ),
                                self.theme.color(
                                    "texto",
                                    "color_subtitulo",
                                    ui.visuals().text_color(),
                                ),
                            );
                            paint.text(
                                rect.right_center(),
                                Align2::RIGHT_CENTER,
                                clock(t.len),
                                FontId::proportional(self.theme.num("texto", "font_duration", 14.)),
                                ui.visuals().text_color(),
                            );
                            if r.clicked() {
                                if !t.channel.is_empty()
                                    && r.interact_pointer_pos().is_some_and(|p| artist_rect.contains(p))
                                {
                                    song_menu.visit = Some((t.artist.clone(), t.channel.clone()))
                                } else {
                                    action = Some((i, false))
                                }
                            }
                            if r.drag_started() && (self.show_queue || (self.section.starts_with("VLPL") && self.page.is_none())) {
                                self.drag = Some((i,self.show_queue,self.section.clone()))
                            }
                            song_menu.show(
                                &r,
                                t,
                                &self.theme,
                                &self.playlists,
                                self.radio_unheard,
                                &self.section,
                            );
                            if !self.show_queue && self.section.starts_with("VL") {
                                if let Some(id) = t.url.strip_prefix(music::VIDEO) {
                                    let liked = self.section == "VLLM";
                                    if (liked || !t.set_video.is_empty()) && ui.small_button(crate::tr("Remove")).on_hover_text(crate::tr("Remove from this playlist")).clicked() {
                                        song_menu.change = Some((if liked { "Remove rating".into() } else {
                                            format!("remove:{}:{}", self.section, t.set_video)
                                        }, id.to_owned()));
                                    }
                                }
                            }
                            if self
                                .theme
                                .action_button(ui, if self.show_queue { "-" } else { "+" })
                                .clicked()
                            {
                                action = Some((i, true))
                            }
                        });
                    }
                    ui.add_space((count - end) as f32 * stride);
                    if playlist_view { self.suggestion_view(ui); }
                });
                }
                if grouped {
                    ScrollArea::vertical()
                        .id_salt("home-scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            self.shelf_view(ui);
                        });
                }
                if let Some(discovery) = song_menu.radio_discovery.take() {
                    self.radio_unheard = discovery;
                    self.settings.data["radio_unheard"] = discovery.into();
                    self.settings.changed = Some(Instant::now());
                }
                if let Some(t) = song_menu.details.take() {
                    self.album = self.lastfm.album(&t);
                    self.details = Some(t)
                }
                if let Some((t, kind)) = song_menu.download.take() {
                    let folder = if download::downloads_path().is_empty() {
                        download::Downloader::default_folder()
                    } else {
                        download::downloads_path()
                    };
                    self.downloader.start(&t.url, &t.title, &kind, &folder);
                }
                if let Some(id) = song_menu.new_video.take() {
                    self.new_video = Some(id)
                }
                if let Some(t) = song_menu.next.take() {
                    self.library.follow = false;
                    self.queue.insert((self.index + 1).min(self.queue.len()), t)
                }
                if let Some(t)=song_menu.lyrics.take(){
                    let same=current.as_ref().is_some_and(|c|c.url==t.url);
                    self.lyrics.open(t,same);
                }
                if let Some((name, id)) = song_menu.visit.take() {
                    self.browse(name, id);
                    return;
                }
                if let Some((action, id)) = song_menu.change.take() {
                    self.change(action, id)
                }
                if ctx.input(|i| i.pointer.any_released()) {
                    if let (Some((a,queue,section)), Some(b)) = (self.drag.take(), target) {
                        if !queue && !self.show_queue && self.section==section && a!=b {
                            self.move_playlist_track(a,b);
                        } else if queue && self.show_queue && a < self.queue.len() && b < self.queue.len() && a!=b {
                            self.library.follow = false;
                            let item = self.queue.remove(a);
                            self.queue.insert(b, item);
                            self.index = if self.index == a {
                                b
                            } else if a < self.index && self.index <= b {
                                self.index - 1
                            } else if b <= self.index && self.index < a {
                                self.index + 1
                            } else {
                                self.index
                            };
                        }
                    }
                }
                hovered_track = self.hovered_card.take().or(hovered_track);
                if action.is_none() && !self.starting() && self.settings.data["preload"] != false
                    && ctx.input(|i| i.focused) && !ctx.input(|i| i.pointer.any_down())
                {
                    if hovered_track.as_deref().is_some_and(streams::cached_or_pending) {
                        hovered_track = None;
                    }
                    let mut automatic = false;
                    if hovered_track.is_none() && !self.show_queue && self.primed.len() < 3
                        && self.audio.is_none() && !grouped
                        && self.prefetch.as_ref().is_none_or(|job| job.is_finished()) {
                        hovered_track = visible_tracks.filter_map(|i| self.results.get(i))
                            .find(|t| t.url.starts_with(music::VIDEO) && !self.primed.contains(&t.url)
                                && !streams::cached_or_pending(&t.url))
                            .map(|t| t.url.clone());
                        automatic = true;
                    }
                    let immediate = automatic && self.primed.is_empty()
                        && self.results.first().is_some_and(|t| hovered_track.as_ref() == Some(&t.url));
                    self.prefetch_candidate(hovered_track.as_deref(), immediate);
                    if automatic && self.hover_track.as_ref().is_some_and(|(_,_,sent)| *sent) {
                        if let Some(url) = hovered_track { self.primed.push(url); }
                    }
                } else {
                    self.hover_track = None;
                }
                if let Some((i, edit)) = action {
                    if !edit {
                        let follow = (self.page.is_some() || self.search.is_some()) && (!channel_view || self.channel_filter.trim().is_empty());
                        self.select_track(i, follow);
                        ctx.request_repaint();
                    } else if !self.show_queue {
                        self.library.follow = false;
                        self.queue.push(self.results[i].clone())
                    } else {
                        self.library.follow = false;
                        self.queue.remove(i);
                        if self.queue.is_empty(){self.deck.clear();}
                        if i == self.index {
                            self.remove_on_finish = false;
                            self.stop();
                            self.resolve = None;
                            self.source.clear();
                            self.offset = 0.;
                            self.index = i.min(self.queue.len().saturating_sub(1))
                        } else if i < self.index {
                            self.index -= 1
                        }
                    }
                }
            });
        if self.theme.data["ventana"]["custom_bar"] != false
            && !ctx.input(|i| i.viewport().maximized.unwrap_or(false))
        {
            Area::new(Id::new("main resize"))
                .order(Order::Foreground)
                .movable(false)
                .fixed_pos(ctx.screen_rect().max - vec2(17., 17.))
                .show(ctx, |ui| {
                    let (rect, r) = ui.allocate_exact_size(vec2(17., 17.), Sense::drag());
                    ui.painter().line_segment(
                        [rect.left_bottom(), rect.right_top()],
                        Stroke::new(2.0_f32, ui.visuals().text_color()),
                    );
                    if r.on_hover_cursor(CursorIcon::ResizeNwSe).drag_started() {
                        ctx.send_viewport_cmd(ViewportCommand::BeginResize(
                            ResizeDirection::SouthEast,
                        ))
                    }
                });
        }
        self.persist(false);
    }
}
fn main() -> eframe::Result {
    #[cfg(target_os="linux")]
    if std::env::args_os().nth(1).is_some_and(|arg|arg=="--version") {
        println!("888Player {}",env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    #[cfg(target_os="linux")]
    linux::prepare_data_dir().expect("Cannot secure 888Player data directory");
    // Run the Google sign-in as a separate process of this same exe. This keeps
    // its event loop on its own main thread and isolates any crash from the
    // player itself.
    #[cfg(all(windows,feature="distribution"))]
    {
        let args: Vec<String> = std::env::args().collect();
        if args.len()==4 && args[1]=="--music-rating" && matches!(args[3].as_str(),"on"|"off") {
            std::process::exit(match weblogin::web_action(&args[2],Some(args[3]=="on")){
                Ok(())=>0,
                Err(e) if e=="Missing heart control"=>2,
                Err(e) if e=="Web rating failed"=>3,
                Err(e) if e=="Saved browser session differs" || e=="Missing saved browser session"=>4,
                Err(_)=>1,
            });
        }
        if args.get(1).is_some_and(|a|a=="--lastfm-web") {
            if weblogin::lastfm_window().is_err(){let _=cmd("explorer.exe").arg("https://www.last.fm/login").spawn();}
            return Ok(());
        }
        if args.len() == 3 && args[1] == "--playlist-cover" {
            if weblogin::playlist_cover(&args[2]).is_err() { std::process::exit(1); }
            return Ok(());
        }
        if args.len() >= 3 && args[1] == "--login-helper" {
            if let Ok(v) = weblogin::login_window(args.get(3).map(String::as_str),args.get(4).is_some_and(|s|s=="restore")) {
                if let Ok(data) = google::protect(&v.to_string().into_bytes(), true) {
                    let _ = std::fs::write(&args[2], data);
                }
            }
            return Ok(());
        }
    }
#[cfg(any(target_os="linux",feature="distribution"))]
{
let _=std::fs::create_dir_all(theme::root().join("themes/DefaultTheme"));
let _=std::fs::create_dir_all(theme::root().join("config"));
}
    if let Err(e) = presets::install(&theme::root().join("themes")) {
        eprintln!("Cannot install themes: {e}");
    }
    let mut settings = settings::Settings::load(settings::location("preferences.dat"));
    settings.install_layout();
    let theme = settings.theme();
    let size = settings.dimensions(&theme);
    settings.size = size;
    eframe::run_native(
        APP_NAME,
        eframe::NativeOptions {
            centered: true,
            renderer: eframe::Renderer::Glow,
            viewport: {
                let mut b = ViewportBuilder::default()
                    .with_inner_size(size)
                    .with_decorations(theme.data["ventana"]["custom_bar"] == false);
                b.icon = theme.icon.clone();
                b
            },
            ..Default::default()
        },
        Box::new(|cc| {
            Ok(Box::new({
                let mut p = Player::default();
                let prefs = &theme.data["reproductor"];
                p.volume = prefs["volumen_defecto"]
                    .as_f64()
                    .unwrap_or(70.)
                    .clamp(0., 100.) as f32;
                p.shuffle = prefs["shuffle_defecto"].as_bool().unwrap_or(false);
                p.repeat = match prefs["loop_defecto"].as_str() {
                    Some("all") => 1,
                    Some("one") => 2,
                    _ => 0,
                };
                p.theme = theme;
                p.settings = settings;
                p.restore_preferences();
                if p.settings.data["preload"] != false { streams::warm_extractor(); }
                #[cfg(windows)]
                p.setup.run(&cc.egui_ctx);
#[cfg(all(windows,feature="distribution"))]
p.updates.start(&p.settings.data);
                p.restore_account = true;
                p.downloader = Default::default();
                p.lastfm = lastfm::LastFm::load();
                p
            }))
        }),
    )
}
#[test]
fn rapid_skips_keep_only_last_and_pause_cancels_it(){
    let mut p=Player::default();
    p.queue=(0..23).map(|i|Track{url:format!("{}{i:011}",music::VIDEO),..Default::default()}).collect();
    p.last_selection=Some(Instant::now());
    for _ in 0..100{
        p.advance(false);
        p.poll();
        assert!(p.resolve.is_none() && p.audio.is_none());
    }
    assert_eq!(p.index,100%23);
    assert_eq!(p.deferred_track.as_ref().unwrap().1,p.queue[p.index].url);
    p.pause();
    p.apply_selection(Instant::now()+Duration::from_secs(1));
    p.poll();
    assert!(!p.loading() && p.manually_paused);
}
#[test]
fn search_replaces_older_results_and_preserves_partial_rows(){
    let mut p=Player::default();
    let (old,rx)=channel();
    p.search=Some(rx);
    let (tx,rx)=channel();
    p.search=Some(rx);
    assert!(old.send((true,Err("stale".into()))).is_err());
    let mut page=music::Page::default();
    page.tracks.push(Track{title:"first".into(),..Default::default()});
    tx.send((false,Ok(page.clone()))).unwrap();
    p.poll();
    assert_eq!(p.results[0].title,"first");
    p.queue=p.results.clone();
    p.library.follow=true;
    page.tracks.push(Track{title:"next".into(),..Default::default()});
    tx.send((true,Ok(page))).unwrap();
    p.poll();
    assert!(p.search.is_none());
    assert_eq!(p.saved_search.len(),2);
    assert_eq!(p.queue.len(),2);
}
#[test]
#[ignore="Public metadata only"]
fn public_search_and_refresh(){
    let started=Instant::now();
    let page=music::search_all("classical piano",|rows|{
        println!("first {} results in {:?}",rows.tracks.len(),started.elapsed());
        true
    }).unwrap();
    println!("total {} results in {:?}",page.tracks.len(),started.elapsed());
    assert!(!page.tracks.is_empty());
    let mut p=Player::default();
    p.results=page.tracks;
    for _ in 0..2{
        let started=Instant::now();
        p.refresh_suggestions();
        let rows=p.suggestion_job.take().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        println!("{} suggestions in {:?}",rows.len(),started.elapsed());
        assert!(!rows.is_empty());
        assert!(rows.iter().all(|t|!p.suggestions.iter().chain(&p.results).any(|s|s.url==t.url)));
        p.suggestions=rows;
    }
}
#[test]
fn heart_click_waits_for_confirmation_then_updates(){
    let mut p=Player::default();
    p.theme=theme::Theme::active();
    p.account.name="active".into();
    p.settings.data=serde_json::json!({"preload":false});
    let ctx=Context::default();
    let track=Track{url:format!("{}privateSong&list=LM",music::VIDEO),..Default::default()};
    music::use_session(Some(serde_json::json!({"cookie":"__Secure-3PAPISID=restart-test","x-goog-authuser":"2"})));
    for on in [true,false]{
        let mut pos=Pos2::ZERO;
        for i in 0..4{
            let mut input=RawInput::default();
            input.events.push(Event::PointerMoved(pos));
            if i>=2 {input.events.push(Event::PointerButton{pos,button:PointerButton::Primary,pressed:i==2,modifiers:Modifiers::NONE});}
            let _=ctx.run(input,|ctx|{CentralPanel::default().show(ctx,|ui|{
                ui.horizontal(|ui|{pos=p.heart(ui,&track).center();});
            });});
        }
        assert_eq!(p.pending_rating,Some(("privateSong".into(),on)));
        assert_ne!(p.liked.contains("privateSong"),on);
        let start=Instant::now();
        while p.pending_change.is_some() && start.elapsed()<Duration::from_secs(3){
            std::thread::yield_now();
            p.poll();
        }
        assert_eq!(p.liked.contains("privateSong"),on);
    }
    music::use_session(None);
}
#[test]
fn liked_songs_refresh_respects_confirmed_changes() {
    let mut p=Player::default();
    p.liked.insert("stale".into());
    p.rating_updates.insert("removed".into(),false);
    p.rating_updates.insert("added".into(),true);
    let mut page=music::Page::default();
    for id in ["removed","saved&list=LM"] {
        page.tracks.push(Track{url:format!("{}{id}",music::VIDEO),..Default::default()});
    }
    p.apply_likes(&page);
    assert_eq!(p.liked,std::collections::HashSet::from(["added".into(),"saved".into()]));
    p.section="VLLM".into();
    p.receive_page(music::Page::default(),true);
    assert!(p.liked.is_empty());
}
#[test]
fn metadata() {
    let rows = parse(r#"{"id":"12345678abc","title":"Test","duration":125}"#);
    assert_eq!(clock(rows[0].len), "2:05");
    assert!(rows[0].url.ends_with("12345678abc"))
}

#[test]
fn queue_end_stops() {
    let mut p = Player::default();
    p.queue.push(Track::default());
    p.offset = 5.;
    p.advance(true);
    assert_eq!(p.offset, 0.);
    assert!(p.resolve.is_none())
}
#[test]
fn theme_data() {
    let t = theme::Theme::active();
    assert!(t.row > 0.);
    assert!(t.data["ventana"]["ancho"].as_u64().is_some());
}
#[test]
fn render_frame() {
    let mut p = Player::default();
    p.theme = theme::Theme::active();
    let ctx = Context::default();
    let output = ctx.run(RawInput::default(), |ctx| p.theme.paint(ctx));
    assert!(!output.shapes.is_empty());
}

impl Player {
    fn track_card(&mut self, ui: &mut Ui, t: &Track) -> bool {
        let w = 148.;
        let (rect, response) = ui.allocate_exact_size(vec2(w, w + 42.), Sense::click());
        if ui.is_rect_visible(rect) {
            let base = self.theme.color("botones", "color_fondo", Color32::from_gray(36));
            let hovered = self.theme.color("botones", "color_hover", Color32::from_gray(54));
            let paint = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
            paint.rect_filled(rect, 9., if response.hovered() { hovered } else { base });
            let cover = Rect::from_min_size(rect.min, Vec2::splat(w)).shrink(4.);
            if let Some(tex) = self.covers.get(ui.ctx(), &t.url) {
                paint.image(
                    tex,
                    cover,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
            } else {
                paint.rect_filled(cover, 6., Color32::from_gray(26));
                paint.text(
                    cover.center(),
                    Align2::CENTER_CENTER,
                    t.title.chars().next().unwrap_or('?').to_string(),
                    FontId::proportional(44.),
                    Color32::from_gray(180),
                );
            }
            if response.hovered() {
                if self.settings.data["preload"] != false && !self.starting()
                    && t.url.starts_with(music::VIDEO) {
                    self.hovered_card = Some(t.url.clone());
                }
                paint.rect_filled(cover, 6., Color32::from_black_alpha(105));
                paint.text(
                    cover.center(),
                    Align2::CENTER_CENTER,
                    "▶",
                    FontId::proportional(30.),
                    Color32::WHITE,
                );
            }
            let text = paint.with_clip_rect(Rect::from_min_max(
                rect.min + vec2(7., 0.),
                rect.max - vec2(7., 0.),
            ));
            let line = rect.left_bottom() + vec2(8., -29.);
            text.text(
                line,
                Align2::LEFT_TOP,
                &t.title,
                FontId::proportional(13.),
                ui.visuals().text_color(),
            );
            text.text(
                line + vec2(0., 17.),
                Align2::LEFT_TOP,
                &t.artist,
                FontId::proportional(11.),
                self.theme
                    .color("texto", "color_subtitulo", Color32::LIGHT_GRAY),
            );
        }
        response.on_hover_text(format!("{} — {}", t.title, t.artist)).clicked()
    }
    fn play_card(&mut self, t: &Track) {
        if self.starting() && self.queue.get(self.index).is_some_and(|cur| cur.url == t.url) {
            return;
        }
        self.library.follow = false;
        self.queue.push(t.clone());
        self.play(self.queue.len() - 1)
    }
    fn open_songs(&mut self) {
        if self.section=="home-songs" {
            self.browse("Home".into(),"FEmusic_home".into());
            return;
        }
        let mut seen=std::collections::HashSet::new();
        let tracks:Vec<_>=self.shelves.iter().flat_map(|s|s.items.iter())
            .chain(&self.results).filter(|t|!t.url.is_empty() && seen.insert(t.url.clone())).cloned().collect();
        if tracks.is_empty() || !matches!(self.section.as_str(),"FEmusic_home"|"FEmusic_explore") {
            self.browse("Liked songs".into(),"VLLM".into());
            return;
        }
        let mut page=music::Page::default();
        page.tracks=tracks;
        self.library.cache.insert("home-songs".into(),(Instant::now(),page));
        self.browse("Songs".into(),"home-songs".into());
    }
    fn shelf_view(&mut self, ui: &mut Ui) {
        self.theme.fonts(ui, "font_collections");
        let explore = self.section == "FEmusic_explore";
        if explore {
            ui.horizontal_wrapped(|ui| {
                for (i,label) in ["All", "For you", "Collections", "Songs"].iter().enumerate() {
                    let available = self.shelves.iter().any(|s| match i {
                        1=>s.title.starts_with("More like "),
                        2=>!s.links.is_empty(),
                        3=>!s.items.is_empty(),
                        _=>true,
                    });
                    if available && i==3 {
                        if ui.button(tr(label)).clicked() { self.open_songs(); }
                    } else if available { ui.selectable_value(&mut self.explore_filter,i,tr(label)); }
                }
                if self.page.is_some() {loading_indicator(ui);}
                else if ui.button(crate::tr("Refresh")).clicked() {
                    self.browse("Explore".into(),"FEmusic_explore".into());
                }
            });
            ui.add_space(6.);
            ui.separator();
        } else {
            ui.horizontal(|ui| {
                ui.heading(crate::tr("Your music"));
                if ui.button(crate::tr("Songs")).clicked() {self.open_songs();}
            });
        }
        let shelves = std::mem::take(&mut self.shelves);
        let collections_only = explore && self.explore_filter == 2;
        let mut open_songs = false;
        let mut selected = None;
        for (n, shelf) in shelves
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.title.is_empty() && (!s.items.is_empty() || !s.links.is_empty()))
        {
            if explore && self.explore_filter == 1 && !shelf.title.starts_with("More like ")
                && shelf.title != "Recommended playlists" { continue; }
            if collections_only && shelf.links.is_empty() { continue; }
            let items = if collections_only { &[][..] } else { shelf.items.as_slice() };
            ui.add_space(12.);
            ui.horizontal(|ui| {
                ui.add_space(2.);
                ui.painter().rect_filled(
                    Rect::from_center_size(
                        ui.cursor().min + vec2(2., 9.),
                        vec2(4., 16.),
                    ),
                    2.,
                    ui.visuals().text_color(),
                );
                ui.add_space(10.);
                let title=RichText::new(tr(&shelf.title)).strong().size(16.);
                if shelf.title.eq_ignore_ascii_case("songs") {
                    if ui.button(title).clicked() { open_songs = true; }
                } else { ui.label(title); }
                ui.label(RichText::new(format!("{} {}", items.len() + shelf.links.len(), tr("items")))
                    .weak()
                    .size(11.));
                if !items.is_empty() && ui.button(crate::tr("Play all")).clicked() {
                    self.library.follow=false;
                    let first=self.queue.len();
                    self.queue.extend_from_slice(items);
                    self.play(first);
                }
            });
            layout::avoid(ui,self.obstruction,258.,|ui,blocked|{
            if blocked {ui.spacing_mut().scroll.floating=false;}
            ScrollArea::horizontal()
                .scroll_bar_visibility(if blocked {scroll_area::ScrollBarVisibility::AlwaysVisible} else {scroll_area::ScrollBarVisibility::VisibleWhenNeeded})
                .id_salt(format!("shelf-{n}-{}", shelf.title))
                .show(ui, |ui| {
                    ui.add_space(2.);
                    ui.horizontal(|ui| {
                        for (name, id) in &shelf.links {
                            let row = self.covers.tile(ui, name, id);
                            editor::menu(&row, name, id, &mut self.playlist_edit);
                            if row.clicked() {
                                selected = Some((name.clone(),id.clone()));
                            }
                        }
                        for t in items {
                            if self.track_card(ui, t) {
                                self.play_card(t);
                                return;
                            }
                        }
                    });
                });
            });
        }
        self.shelves = shelves;
        if open_songs { self.open_songs(); return; }
        if let Some((title,id)) = selected {
            self.browse(title,id)
        }
    }
    fn refresh_suggestions(&mut self) {
        let seeds = playlist::shuffled(self.results.clone());
        let previous:Vec<_>=self.suggestions.iter().map(|t|t.url.clone()).collect();
        let repaint=self.repaint.clone();
        let (tx, rx) = channel();
        self.suggestion_job = Some(rx);
        self.suggestions_started = true;
        std::thread::spawn(move || {
            let mut seen: std::collections::HashSet<_> = seeds.iter().map(|t| t.url.clone()).collect();
            seen.extend(previous);
            let rows = playlist::related(&seeds, &mut seen);
            if tx.send(rows).is_ok(){
                if let Some(ctx)=repaint{ctx.request_repaint();}
            }
        });
    }
    fn suggestion_view(&mut self, ui: &mut Ui) {
        if !self.suggestions_started && self.suggestions.is_empty() && !self.results.is_empty() && self.page.is_none() {
            self.refresh_suggestions();
        }
        if let Some(rows) = self.suggestion_job.as_ref().and_then(|r| match r.try_recv(){
            Ok(rows)=>Some(rows),Err(TryRecvError::Disconnected)=>Some(Vec::new()),_=>None,
        }) {
            self.suggestion_job = None;
            if !rows.is_empty() {
                self.suggestions = rows.into_iter().take(10).collect();
            } else {
                self.status = "No new suggestions found".into();
            }
        }
        ui.add_space(12.);
        ui.separator();
        let per_row=((ui.available_width()+ui.spacing().item_spacing.x)/(148.+ui.spacing().item_spacing.x)).floor().max(1.);
        let height=44.+(self.suggestions.len() as f32/per_row).ceil()*200.;
        layout::avoid(ui,self.obstruction,height,|ui,blocked|{
        ui.horizontal(|ui| {
            ui.label(RichText::new(crate::tr("Suggestions")).strong().size(15.));
            if ui.add_enabled_ui(self.suggestion_job.is_none() && self.page.is_none() && !self.results.is_empty(),
                |ui|self.theme.action_button(ui, crate::tr("Refresh"))).inner.clicked() {
                    self.refresh_suggestions();
            }
            if self.suggestion_job.is_some() || self.page.is_some() { loading_indicator(ui); }
            else if self.results.is_empty() { ui.label(crate::tr("Add songs to get suggestions")); }
            if !self.suggestions.is_empty() && self.theme.action_button(ui, crate::tr("Add all to queue")).clicked() {
                self.queue.extend(self.suggestions.clone());
                self.status = format!("Added {} suggestions to the queue", self.suggestions.len())
            }
        });
        let rows = self.suggestions.clone();
        let cards=|ui:&mut Ui|{
            for t in &rows {if self.track_card(ui,t) {self.play_card(t)}}
        };
        if blocked {
            ui.spacing_mut().scroll.floating=false;
            ScrollArea::horizontal().scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysVisible).id_salt("suggestions-slide").auto_shrink([false,true]).show(ui,|ui|{ui.horizontal(cards);});
        } else {ui.horizontal_wrapped(cards);}
        });
    }
    fn divider(&mut self, ctx: &Context, key: &'static str, rect: Rect, min: f32) {
        let bottom = key == "player";
        let center = if bottom {
            rect.center_top()
        } else {
            rect.center_bottom()
        };
        let hit = Rect::from_center_size(
            center,
            vec2(rect.width(), 10.),
        );
        let id = Id::new(("divider", key));
        let (pos, press, down) = ctx.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
            )
        });
        let hover = pos.is_some_and(|p| hit.contains(p));
        let mut active = ctx.data(|d| d.get_temp::<bool>(id).unwrap_or(false));
        if press {
            active = hover
        }
        if !down {
            active = false
        }
        ctx.data_mut(|d| d.insert_temp(id, active));
        if hover || active {
            ctx.set_cursor_icon(CursorIcon::ResizeVertical);
        }
        if active {
            if let Some(p) = pos {
                let value = if bottom {
                    rect.bottom() - p.y
                } else {
                    p.y - rect.top()
                };
                let max = ctx.screen_rect().height();
                let n = value.clamp(min, (max * 0.45).max(min)).round() as i64;
                if self.settings.data["layout"][key] != n {
                    self.settings.data["layout"][key] = n.into();
                    self.settings.changed = Some(Instant::now());
                    ctx.request_repaint();
                }
            }
        }
        let bar = Rect::from_center_size(center, vec2(44., 4.));
        ctx.layer_painter(LayerId::new(Order::Foreground, id))
            .rect_filled(
                bar,
                2.,
                if hover || active {
                    Color32::WHITE
                } else {
                    self.theme
                        .color("texto", "color_acento", Color32::LIGHT_GRAY)
                },
            );
    }
}

fn sidebar_limit(ctx:&Context)->f32 {
    (ctx.screen_rect().width()*0.45).max(100.)
}

fn sidebar_panel(ctx:&Context, initial:f32, draw:impl FnOnce(&mut Ui))->Rect {
    let panel=SidePanel::left("sidebar")
        .resizable(true)
        .width_range(100.0..=sidebar_limit(ctx))
        .default_width(initial.clamp(100.,sidebar_limit(ctx)))
        .show_separator_line(true)
        .frame(Frame::none())
        .show(ctx,|ui|{
            // The panel owns its width. Long labels and the playlist scroll
            // area must not expand it or take the pointer from the divider.
            let rect=ui.max_rect();
            ui.set_min_size(rect.size());
            let mut inside=rect;
            inside.max.x-=6.;
            let mut content=ui.new_child(UiBuilder::new().max_rect(inside));
            content.set_clip_rect(inside);
            draw(&mut content);
            ui.painter().rect_filled(Rect::from_center_size(rect.right_center()-vec2(2.,0.),
                vec2(4.,44.)),2.,ui.visuals().widgets.active.fg_stroke.color);
        });
    panel.response.rect
}

#[test]
fn rapid_online_seeks_apply_only_last_target(){
    let mut p=Player::default();
    p.queue.push(Track{url:format!("{}seekexample",music::VIDEO),..Default::default()});
    p.manually_paused=true;
    for at in [20.,45.,12.,94.] {
        p.request_seek(at);
        p.apply_seek(Instant::now());
        assert_eq!(p.offset,0.);
    }
    p.apply_seek(Instant::now()+Duration::from_secs(1));
    assert_eq!(p.offset,94.);
    assert!(p.manually_paused && p.pending_seek.is_none());
    p.request_seek(42.);
    p.queue[0].url.push('x');
    p.apply_seek(Instant::now()+Duration::from_secs(1));
    assert_eq!(p.offset,94.);
}
#[test]
fn sidebar_drag_with_scrolling_playlists() {
    let ctx=Context::default();
    let mut p=Player::default();
    let mut frame=|events| {
        let mut width=0.;
        let _=ctx.run(RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(1200.,760.))),
            events,..Default::default()},|ctx|{
            width=sidebar_panel(ctx,190.,|ui|{
                p.theme.menu_button(ui,"inicio","Inicio",true);
                p.theme.menu_button(ui,"buscar","Buscar",false);
                ScrollArea::vertical().auto_shrink([false,false]).show(ui,|ui|{
                    for _ in 0..50 {
                        p.theme.playlist_button(ui,"A very long playlist name that exceeds the width of the panel",ui.available_width());
                    }
                });
            }).width();
            CentralPanel::default().show(ctx,|ui|{ui.label("Library");});
        });
        width
    };
    let mut width=frame(vec![]);
    for (x,y) in [(365.,320.),(125.,35.),(310.,550.)] {
        let start=pos2(width-2.,y);
        let end=pos2(x,y);
        let button=|pos,pressed|Event::PointerButton{pos,button:PointerButton::Primary,pressed,modifiers:Modifiers::NONE};
        frame(vec![Event::PointerMoved(start)]);
        frame(vec![button(start,true)]);
        frame(vec![Event::PointerMoved(end)]);
        frame(vec![button(end,false)]);
        width=frame(vec![]);
        assert!((width-x).abs()<1.,"requested {x}, got {width}");
    }
}

#[test]
fn dragging_panel_edges_changes_layout() {
    for (name, point, delta, expected) in [
        ("search", pos2(300., 200.), vec2(0., 35.), 235),
        ("player", pos2(300., 0.), vec2(0., 40.), 160),
    ] {
        let mut p = Player::default();
        let ctx = Context::default();
        for (i, pos) in [point, point + delta].into_iter().enumerate() {
            let mut input = RawInput::default();
            input.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1400., 900.)));
            input.events.push(Event::PointerMoved(pos));
            if i == 0 {
                input.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::default(),
                })
            }
            let _ = ctx.run(input, |ctx| {
                p.divider(
                    ctx,
                    name,
                    Rect::from_min_size(Pos2::ZERO, vec2(600., 200.)),
                    40.,
                )
            });
        }
        assert_eq!(p.settings.data["layout"][name], expected);
    }
}

#[derive(Default)]
struct SongMenu {
    lyrics:Option<Track>,
    next: Option<Track>,
    visit: Option<(String, String)>,
    change: Option<(String, String)>,
    details: Option<Track>,
    new_video: Option<String>,
    radio_discovery: Option<bool>,
    download: Option<(Track, String)>,
}
impl SongMenu {
    fn show(
        &mut self,
        response: &Response,
        t: &Track,
        theme: &theme::Theme,
        playlists: &[(String, String)],
        discovery: bool,
        section: &str,
    ) {
        response.context_menu(|ui| {
            if theme.action_button(ui, crate::tr("Play next")).clicked() {
                self.next = Some(t.clone());
                ui.close_menu()
            }
            if theme.action_button(ui,crate::tr("View lyrics")).clicked(){self.lyrics=Some(t.clone());ui.close_menu()}
            if theme.action_button(ui, crate::tr("Song details")).clicked() {
                self.details = Some(t.clone());
                ui.close_menu()
            }
            if t.url.starts_with("https://www.youtube.com/watch?v=") {
                if theme.action_button(ui, crate::tr("Download MP3")).clicked() {
                    self.download = Some((t.clone(), "mp3".into()));
                    ui.close_menu()
                }
                if theme.action_button(ui, crate::tr("Download MP4")).clicked() {
                    self.download = Some((t.clone(), "mp4".into()));
                    ui.close_menu()
                }
            }
            if let Some(id) = t.url.strip_prefix("https://www.youtube.com/watch?v=") {
                let mut discovery = discovery;
                ui.checkbox(&mut discovery, crate::tr("Discovery: only unheard songs"));
                if theme.action_button(ui, crate::tr("Start radio")).clicked() {
                    // The artist widens the mix with related songs so two
                    // radios started from the same song are not identical.
                    self.radio_discovery = Some(discovery);
                    self.visit = Some((
                        format!("Start radio ? {}", t.title),
                        format!("radio:{id}::{}", t.artist),
                    ));
                    ui.close_menu()
                }
                if !t.channel.is_empty() && theme.action_button(ui, crate::tr("Open channel")).clicked() {
                    self.visit = Some((t.artist.clone(), t.channel.clone()));
                    ui.close_menu()
                }
                for action in ["Like", "Dislike", "Remove rating"] {
                    if theme.action_button(ui, tr(action)).clicked() {
                        self.change = Some((action.to_string(), id.to_string()));
                        ui.close_menu()
                    }
                }
                if section.starts_with("VL") && !t.set_video.is_empty() {
                    if theme.action_button(ui, crate::tr("Remove from this playlist")).clicked() {
                        self.change = Some((
                            format!("remove:{section}:{}", t.set_video),
                            id.to_string(),
                        ));
                        ui.close_menu()
                    }
                }
                ui.menu_button(crate::tr("Save to playlist"), |ui| {
                    if theme.action_button(ui, crate::tr("+ New private playlist")).clicked() {
                        self.new_video = Some(id.into());
                        ui.close_menu()
                    }
                    if playlists.is_empty() {
                        ui.label(crate::tr("Open Playlists to load your library"));
                    }
                    for (name, list) in playlists {
                        if list.starts_with("VLPL") && theme.action_button(ui, name).clicked() {
                            self.change = Some((format!("add:{list}"), id.into()));
                            ui.close_menu()
                        }
                    }
                });
            }
            if theme.action_button(ui, crate::tr("Copy URL")).clicked() {
                ui.ctx().copy_text(t.url.clone());
                ui.close_menu()
            }
            if t.url.starts_with("https://") && theme.action_button(ui, crate::tr("Open in YouTube")).clicked()
            {
                ui.ctx().open_url(OpenUrl::new_tab(&t.url));
                ui.close_menu()
            }
        });
    }
}

#[test]
fn home_songs_opens_unique_tracks() {
    let mut p=Player::default();
    p.section="FEmusic_home".into();
    let t=Track{url:format!("{}abc",music::VIDEO),..Default::default()};
    p.shelves.push(music::Shelf{title:"Songs".into(),items:vec![t.clone(),t],..Default::default()});
    p.open_songs();
    assert_eq!(p.section,"home-songs");
    assert_eq!(p.results.len(),1);
    assert_eq!(p.prior.last().unwrap().1,"FEmusic_home");
}

#[test]
fn clear_queue_keeps_only_current_until_end() {
    let mut p = Player::default();
    p.queue = ["first","playing","next"].map(|s|Track{title:s.into(),..Default::default()}).to_vec();
    p.index = 1;
    p.start = Some(Instant::now());
    p.offset = 9.;
    p.repeat = 2;
    p.library.follow = true;
    p.clear_upcoming();
    assert_eq!(p.queue.len(),1);
    assert_eq!(p.queue[0].title,"playing");
    assert!(p.start.is_some() && p.remove_on_finish && !p.library.follow);
    assert_eq!(p.pos(),9.);
    p.finish_retained();
    assert!(p.queue.is_empty() && p.start.is_none() && !p.remove_on_finish);
}
#[test]
#[ignore = "Uses a Windows audio device with silent test tracks"]
fn clear_queue_during_playback_and_rapid_switches() {
    let path=std::env::temp_dir().join(format!("888-retain-{}.wav",std::process::id()));
    assert!(cmd("ffmpeg").args(["-nostdin","-loglevel","error","-f","lavfi","-i",
        "anullsrc=r=48000:cl=stereo","-t","1","-y"]).arg(&path).status().unwrap().success());
    let mut p=Player::default();
    p.results=(0..3).map(|i| Track{title:i.to_string(),url:path.to_string_lossy().into(),len:1.,..Default::default()}).collect();
    p.repeat=2;
    for append in [false,true] {
        for i in [0,2,1] { p.select_track(i,false); }
        let start=Instant::now();
        while p.pos()<0.1 && start.elapsed()<Duration::from_secs(3) {
            p.poll();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(p.pos()>=0.1);
        let before=p.pos();
        p.clear_upcoming();
        assert!(p.pos()>=before && p.start.is_some());
        assert_eq!(p.queue[0].title,"1");
        if append { p.queue.push(p.results[2].clone()); }
        while p.remove_on_finish && start.elapsed()<Duration::from_secs(4) {
            p.poll();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!p.remove_on_finish);
        if append {
            assert_eq!(p.queue.len(),1);
            assert_eq!(p.queue[0].title,"2");
            assert!(p.start.is_some());
        } else {
            assert!(p.queue.is_empty() && p.audio.is_none());
        }
        p.clear_queue();
    }
    let _=std::fs::remove_file(path);
}
#[test]
fn empty_queue_stops_playback_without_editing_playlist() {
    let mut p=Player::default();
    p.results.push(Track::default());
    p.queue=vec![Track::default();3];
    p.index=2;
    p.offset=22.;
    p.source="stream".into();
    p.library.follow=true;
    p.clear_queue();
    assert!(p.queue.is_empty() && p.source.is_empty() && !p.library.follow);
    assert_eq!((p.index,p.offset,p.results.len()),(0,0.,1));
}

// YouTube Music moves an item immediately before its new successor.
fn successor(from:usize,to:usize,len:usize)->Option<usize> {
    let index=if from<to {to+1} else {to};
    (index<len).then_some(index)
}
#[test]
fn move_successor_matches_requested_position() {
    for from in 0..6 {
        for to in 0..6 {
            if from==to {continue;}
            let mut rows:Vec<_>=(0..6).collect();
            let moved=rows.remove(from);
            let dest=successor(from,to,6).map(|id|rows.iter().position(|v|*v==id).unwrap()).unwrap_or(rows.len());
            rows.insert(dest,moved);
            assert_eq!(rows[to],from);
        }
    }
}

#[test]
fn move_completion_keeps_page_and_rolls_back_on_error() {
    for success in [true,false] {
        let mut p=Player::default();
        p.section="VLPLtest".into();
        p.results=["b","a"].map(|id|Track{set_video:id.into(),..Default::default()}).to_vec();
        let (tx,rx)=channel();
        p.pending_change=Some(rx);
        p.pending_move=Some((p.section.clone(),0,1,"a".into()));
        tx.send(if success {Ok("saved".into())} else {Err("offline".into())}).unwrap();
        p.poll();
        assert!(p.page.is_none() && p.pending_move.is_none());
        assert_eq!(p.results[0].set_video,if success {"b"} else {"a"});
    }
}

const SEARCH_TYPES:[&str;5]=["All","Songs","Channels","Playlists","Albums"];

fn library_rows<'a>(lists:&'a [(String,String)],pins:&[String],query:&str)->Vec<&'a (String,String)> {
    let query=query.trim().to_lowercase();
    let mut rows:Vec<_>=lists.iter().filter(|(name,_)|name.to_lowercase().contains(&query)).collect();
    rows.sort_by_key(|(_,id)|!pins.contains(id));
    rows
}

#[test]
fn filter_and_pin_by_id() {
    let lists=[("Rock".into(),"a".into()),("Jazz".into(),"b".into()),("Rock".into(),"c".into())];
    let pins=["c".into()];
    assert_eq!(library_rows(&lists,&pins," ROCK "),vec![&lists[2],&lists[0]]);
    assert_eq!(library_rows(&lists,&[],"").len(),3);
    assert!(library_rows(&lists,&pins,"unknown").is_empty());
}

fn window_caption(window:&Value,song:Option<&str>)->String {
    let name=window["titulo"].as_str().map(str::trim).filter(|s|!s.is_empty()).unwrap_or(APP_NAME);
    if window["song_in_title"]==true {
        if let Some(title)=song.map(str::trim).filter(|s|!s.is_empty()) {
            return format!("{title} - {name}");
        }
    }
    name.into()
}

#[test]
fn dynamic_window_caption() {
    let mut w=serde_json::json!({"song_in_title":true});
    assert_eq!(window_caption(&w,Some("Timber")),"Timber - 888Player");
    w["titulo"]="Mi música".into();
    assert_eq!(window_caption(&w,Some("Timber")),"Timber - Mi música");
    assert_eq!(window_caption(&w,None),"Mi música");
    w["song_in_title"]=false.into();
    assert_eq!(window_caption(&w,Some("Timber")),"Mi música");
}

#[test]
fn channel_search_results_are_not_playable() {
    let rows=r#"{"id":"UCiMhD4jzUqG-IgPzUmmytRQ","title":"Queen","thumbnails":[{"url":"https://yt3.ggpht.com/avatar"}]}
{"id":"12345678901","title":"Song"}"#;
    assert_eq!(parse(rows).len(),1);
    let channels=music::channel_results(rows);
    assert_eq!(channels.links.len(),1);
    assert_eq!(channels.artwork[&channels.links[0].1],"https://yt3.ggpht.com/avatar");
}
#[test]
fn artist_filter_preserves_source_tracks() {
    let mut p=Player::default();
    p.channel_tracks=["One","Two"].map(|title|Track{title:title.into(),..Default::default()}).to_vec();
    p.channel_filter=" TWO ".into();
    p.filter_channel();
    assert_eq!(p.results[0].title,"Two");
    assert_eq!(p.results.len(),1);
    p.channel_filter.clear();
    p.filter_channel();
    assert_eq!(p.results.len(),2);
}

// Leave room for both the cover caption and at least one track.
fn collection_height(usable:f32,share:f32)->f32 {
    let min=96_f32.min(usable*0.5);
    (usable*share/100.).clamp(min,usable-min)
}

#[test]
fn channel_split_preserves_both_sections() {
    assert_eq!(collection_height(500.,35.),175.);
    assert_eq!(collection_height(500.,95.),404.);
    assert_eq!(collection_height(500.,0.),96.);
    assert_eq!(collection_height(120.,10.),60.);
}

fn album_grid(width:f32,height:f32,caption:f32,gap:Vec2)->(usize,usize,f32) {
    let rows=(((height+gap.y)/(156.+caption+gap.y)).round() as usize).max(1);
    let side=((height+gap.y)/rows as f32-gap.y-caption).min(width).floor().max(1.);
    let cols=(((width+gap.x)/(side+gap.x)).floor() as usize).max(1);
    (rows,cols,side)
}

#[test]
fn artist_grid_only_draws_complete_rows() {
    let gap=vec2(8.,3.);
    for height in 60..1000 {
        for width in [140.,441.,1200.] {
            let (rows,cols,side)=album_grid(width,height as f32,27.,gap);
            assert!(rows as f32*(side+27.+gap.y)-gap.y<=height as f32);
            assert!(cols as f32*(side+gap.x)-gap.x<=width);
        }
    }
}
