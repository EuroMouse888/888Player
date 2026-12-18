use super::*;
mod history;
use serde_json::json;
use std::{collections::BTreeMap, fs, io::Write, process::Stdio, time::SystemTime};
type R<T> = Result<T, String>;
const API: &str = "https://ws.audioscrobbler.com/2.0/";
fn path() -> PathBuf {
    settings::location("lastfm.dat")
}
#[cfg(any(target_os="linux",feature = "distribution"))]
fn legacy_path() -> PathBuf {
    path()
}
#[cfg(all(windows,not(feature = "distribution")))]
fn legacy_path() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("888Player/lastfm.dat")
}
fn call(state: &Value, method: &str, fields: &Value) -> R<Value> {
    let mut args = BTreeMap::new();
    args.insert("method", method);
    args.insert("api_key", state["api_key"].as_str().unwrap_or_default());
    if method.starts_with("track.") && method != "track.getInfo" {
        args.insert(
            "sk",
            state["session_key"]
                .as_str()
                .ok_or("Connect Last.fm first")?,
        );
    }
    if let Some(obj) = fields.as_object() {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                args.insert(k.as_str(), s);
            }
        }
    }
    let mut sig = String::new();
    for (k, v) in &args {
        sig.push_str(k);
        sig.push_str(v)
    }
    sig.push_str(state["api_secret"].as_str().unwrap_or_default());
    let hash = format!("{:x}", md5::compute(sig));
    if !matches!(
        method,
        "auth.getToken" | "track.getInfo" | "user.getRecentTracks"
    ) {
        args.insert("api_sig", &hash);
    }
    args.insert("format", "json");
    let data = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(args)
        .finish();
    let mut c = cmd("curl.exe");
    c.args(["-q", "-sS", "--max-time", "15"]);
    if matches!(
        method,
        "auth.getToken" | "track.getInfo" | "user.getRecentTracks"
    ) {
        c.arg("-G");
    }
    let mut proc = c
        .args(["--data-binary", "@-", API])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let sent = proc.stdin.take().unwrap().write_all(data.as_bytes());
    let out = proc.wait_with_output().map_err(|e| e.to_string())?;
    if sent.is_err() || !out.status.success() {
        return Err("Last.fm unavailable".into());
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| "Invalid Last.fm response")?;
    if v["error"].is_number() {
        return Err(v["message"]
            .as_str()
            .unwrap_or("Last.fm request failed")
            .into());
    }
    if method == "track.scrobble"
        && v["scrobbles"]["@attr"]["accepted"] != "1"
        && v["scrobbles"]["@attr"]["accepted"] != 1
    {
        return Err("Last.fm did not accept the play".into());
    }
    Ok(v)
}
#[derive(Default)]
pub struct LastFm {
    history: history::History,
    songs: Value,
    counts: Value,
    count_job: Option<Receiver<(String, String, Option<u64>)>>,
    checked: String,
    cache_status: String,
    read_only: bool,
    pub open: bool,
    state: Value,
    key: String,
    secret: String,
    token: String,
    status: String,
    job: Option<Receiver<(&'static str, R<Value>)>>,
    pending: Vec<Value>,
    flush: bool,
    now: Option<Value>,
    started: u64,
    heard: f32,
    last: Option<f32>,
    submitted: bool,
}
impl LastFm {
    pub fn load() -> Self {
        let mut fm = Self::default();
        let source = if path().exists() {
            path()
        } else {
            legacy_path()
        };
        let v = if source.is_file() {
            match settings::read(&source) {
                Ok(data) => data,
                Err(e) => {
                    fm.status = e;
                    fm.read_only = true;
                    return fm;
                }
            }
        } else {
            json!({})
        };
        if source != path() && source.is_file() {
            if let Err(e) = settings::write(&path(), &v) {
                fm.status = e
            }
        }
        fm.pending = v["pending"].as_array().cloned().unwrap_or_default();
        fm.state = v;
        fm.fields();
        fm.reload_local();
        let cache = settings::read(&settings::location("songs.dat")).unwrap_or_default();
        fm.songs = json!({});
        fm.counts = json!({});
        if cache.is_object() {
            fm.songs = cache["songs"].clone();
            fm.counts = cache["users"].clone()
        } else if !cfg!(feature = "distribution") {
            for file in ["local-cache.json", "cache/lastfm_counts.json"] {
                if let Ok(bytes) = fs::read(theme::root().join(file)) {
                    if let Ok(v) = serde_json::from_slice(&bytes) {
                        fm.merge(&v);
                    }
                }
            }
        }
        fm
    }
    fn switch_queue(&mut self, user: &str) {
        let old = self.state["queue_owner"]
            .as_str()
            .or(self.state["username"].as_str())
            .unwrap_or_default()
            .to_owned();
        if old != user {
            let mut stored = self.state["other_queues"]
                .as_object()
                .cloned()
                .unwrap_or_default();
            if !old.is_empty() {
                stored.insert(old, json!(self.pending));
            }
            self.pending = stored
                .remove(user)
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default();
            self.state["other_queues"] = Value::Object(stored);
        }
        self.state["queue_owner"] = json!(user);
    }
    fn fields(&mut self) {
        self.key = self.state["api_key"].as_str().unwrap_or_default().into();
        self.secret = self.state["api_secret"].as_str().unwrap_or_default().into();
    }
    fn save(&mut self) {
        if self.read_only {
            return;
        }
        let mut v = self.state.clone();
        v["pending"] = json!(self.pending);
        if let Err(e) = settings::write(&path(), &v) {
            self.status = e
        }
    }
    pub fn save_fields(&mut self) {
        if self.read_only || self.linked() {
            return;
        }
        if self.key != self.state["api_key"].as_str().unwrap_or_default()
            || self.secret != self.state["api_secret"].as_str().unwrap_or_default()
        {
            self.state["api_key"] = json!(self.key.trim());
            self.state["api_secret"] = json!(self.secret.trim());
            self.save();
        }
    }
    fn linked(&self) -> bool {
        self.state["session_key"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    }
    fn active(&self) -> bool {
        self.linked() && self.state["scrobble_enabled"] != false
    }
    fn request(&mut self, method: &'static str, params: Value) {
        let (tx, rx) = channel();
        self.job = Some(rx);
        let state = self.state.clone();
        std::thread::spawn(move || {
            let _ = tx.send((method, call(&state, method, &params)));
        });
    }
    pub fn reset(&mut self) {
        self.history.logged = false;
        self.history.cached = false;
        self.started = 0;
        self.heard = 0.;
        self.last = None;
        self.submitted = false;
        self.now = None
    }
    pub fn pause(&mut self) {
        self.last = None
    }
    fn tick(&mut self, track: &Track, now: f32) {
        let remote = self.active() && !track.artist.is_empty();
        if track.title.is_empty()
            || (!remote
                && !self.local_log()
                && !self.local_meta()
                && !(self.fm_meta() && self.linked()))
        {
            return;
        }
        if !self.history.cached && (self.local_meta() || (self.fm_meta() && self.linked())) {
            self.history.cached = true;
            let album = self.album(track);
            if self.cache_track(track, &album, false) {
                self.store_cache();
            }
        }
        if !remote && (!self.local_log() || self.history.logged) {
            return;
        }
        if let Some(time) = self.last.replace(now) {
            self.heard += (now - time).max(0.)
        }
        let mut fields = json!({"artist":track.artist,"track":track.title});
        if let Some(album) = self.cached_song(track)["album"]
            .as_str()
            .filter(|s| !s.is_empty())
        {
            fields["album"] = json!(album)
        }
        if track.len > 0. {
            fields["duration"] = json!((track.len as u32).to_string())
        }
        if self.started == 0 {
            self.started = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            if remote && self.state["history"]["now_playing"] != false {
                self.now = Some(fields.clone());
            }
            self.flush = remote;
        }
        let qualified = eligible(track.len, self.heard);
        if self.local_log()
            && !self.history.logged
            && (qualified || self.state["history"]["on_start"] == true)
        {
            self.history.logged = true;
            self.log_play(track, fields.clone());
        }
        if remote && !self.submitted && qualified {
            self.submitted = true;
            fields["timestamp"] = json!(self.started.to_string());
            if self.pending.len() < 200 {
                self.pending.push(fields);
                self.save();
                self.flush = true
            } else {
                self.status = "Offline queue full".into()
            }
        }
    }
    pub fn update(&mut self, ctx: &Context, position: f32, playing: Option<&Track>) {
        self.poll_import();
        if let Some(t) = playing {
            self.tick(t, position)
        } else {
            self.pause()
        }
        if let Some((method, result)) = self.job.as_ref().and_then(|r| r.try_recv().ok()) {
            self.job = None;
            match result {
                Err(e) => {
                    self.status = e;
                    if method == "track.scrobble" {
                        self.flush = false
                    }
                }
                Ok(v) => match method {
                    "auth.getToken" => {
                        self.token = v["token"].as_str().unwrap_or_default().into();
                        if !self.token.is_empty() {
                            let query = url::form_urlencoded::Serializer::new(String::new())
                                .append_pair("api_key", &self.key)
                                .append_pair("token", &self.token)
                                .finish();
                            ctx.open_url(OpenUrl::new_tab(format!(
                                "https://www.last.fm/api/auth/?{query}"
                            )));
                            self.status =
                                "Allow access in the browser, then click I allowed it.".into()
                        } else {
                            self.status = "No token returned".into()
                        }
                    }
                    "auth.getSession" => {
                        if let Some(key) = v["session"]["key"].as_str() {
                            self.switch_queue(v["session"]["name"].as_str().unwrap_or_default());
                            self.state["session_key"] = json!(key);
                            self.state["username"] = v["session"]["name"].clone();
                            if self.state["scrobble_enabled"].is_null() {
                                self.state["scrobble_enabled"] = json!(true);
                            }
                            self.token.clear();
                            self.status = "Connected".into();
                            self.save();
                            self.flush = true
                        }
                    }
                    "track.scrobble" => {
                        if !self.pending.is_empty() {
                            self.pending.remove(0);
                        }
                        self.checked.clear();
                        self.status = "Scrobbled".into();
                        self.save()
                    }
                    _ => {}
                },
            }
        }
        if self.job.is_none() && self.active() {
            if let Some(fields) = self.now.take() {
                self.request("track.updateNowPlaying", fields)
            } else if self.flush && !self.pending.is_empty() {
                self.request("track.scrobble", self.pending[0].clone())
            }
        }
        let mut open = self.open;
        desktop::dialog(ctx, "Last.fm scrobbling", &mut open, [485., 370.], |ui| {
            ui.label(format!(
                "{}  ·  {} queued",
                self.state["username"].as_str().unwrap_or("Not linked"),
                self.pending.len()
            ));
            ui.label(&self.status);
            #[cfg(all(windows,feature="distribution"))]
            if ui.button("Open Last.fm · web sign-in").on_hover_text("Use Last.fm without API keys. Separate from scrobbling.").clicked(){
                if let Err(e)=std::env::current_exe().and_then(|exe|Command::new(exe).arg("--lastfm-web").spawn()){self.status=e.to_string();}
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.metadata(), Button::new("Load cache"))
                    .clicked()
                {
                    match chooser::load_json() {
                        Ok(Some((_, v))) => {
                            let n = self.merge(&v);
                            if n > 0 {
                                self.store_cache()
                            } else {
                                self.cache_status = "No recognized songs or counts".into()
                            }
                        }
                        Err(e) => self.cache_status = e,
                        _ => (),
                    }
                }
                if ui.button("Export cache").clicked() {
                    self.cache_status = if self.local_meta() && !self.fm_meta() {
                        chooser::save_json(&self.history.cache)
                    } else {
                        chooser::save_json(
                            &json!({"songs":self.songs,"counts":self.counts[self.user()]}),
                        )
                    }
                }
            });
            ui.label(&self.cache_status);
            if self.read_only {
                return;
            }
            if self.job.is_some() {
                ui.spinner();
                return;
            }
            if self.linked() {
                let mut enabled = self.active();
                if ui
                    .checkbox(&mut enabled, "Scrobble plays to Last.fm")
                    .changed()
                {
                    self.state["scrobble_enabled"] = json!(enabled);
                    self.now = None;
                    self.save()
                }
                if ui
                    .add_enabled(
                        enabled && !self.pending.is_empty(),
                        Button::new("Send queued now"),
                    )
                    .clicked()
                {
                    self.flush = true
                }
                ui.horizontal(|ui| {
                    if ui.button("Unlink").clicked() {
                        self.state["session_key"] = Value::Null;
                        self.state["username"] = Value::Null;
                        self.now = None;
                        self.flush = false;
                        self.status = "Unlinked".into();
                        self.save()
                    }
                });
                return;
            }
            if theme::root().join("config/lastfm.json").is_file()
                && ui
                    .button("Use existing 888Player Last.fm settings")
                    .clicked()
            {
                let v: Value = serde_json::from_slice(
                    &fs::read(theme::root().join("config/lastfm.json")).unwrap_or_default(),
                )
                .unwrap_or_default();
                if v["api_key"].is_string() {
                    self.switch_queue(v["username"].as_str().unwrap_or_default());
                    self.state = json!({"history":self.state["history"],"other_queues":self.state["other_queues"],"queue_owner":v["username"],"api_key":v["api_key"],"api_secret":v["api_secret"],"session_key":v["session_key"],"username":v["username"],"scrobble_enabled":v["scrobble_enabled"]});
                    self.fields();
                    self.token.clear();
                    self.status = "Settings imported".into();
                    self.save()
                } else {
                    self.status = "Could not read settings".into()
                }
            }
            ui.hyperlink_to("Sign in on Last.fm","https://www.last.fm/login");
            ui.weak("Website sign-in opens Last.fm. Scrobbling requires authorization for 888Player.");
            if self.state["api_secret"].as_str().is_none_or(str::is_empty) {
            ui.hyperlink_to(
                "Create Last.fm API account",
                "https://www.last.fm/api/account/create",
            );
            ui.label("API key");
            ui.add(TextEdit::singleline(&mut self.key).password(true));
            ui.label("Secret");
            ui.add(TextEdit::singleline(&mut self.secret).password(true));
            } else {
                ui.collapsing("Application credentials",|ui|{
                    ui.add(TextEdit::singleline(&mut self.key).password(true));
                    ui.add(TextEdit::singleline(&mut self.secret).password(true));
                });
            }
            if ui
                .add_enabled(
                    !self.key.is_empty() && !self.secret.is_empty(),
                    Button::new("1) Connect (opens browser)"),
                )
                .clicked()
            {
                self.state["api_key"] = json!(self.key.trim());
                self.state["api_secret"] = json!(self.secret.trim());
                self.token.clear();
                self.save();
                self.request("auth.getToken", Value::Null)
            }
            if ui
                .add_enabled(!self.token.is_empty(), Button::new("2) I allowed it"))
                .clicked()
            {
                self.request("auth.getSession", json!({"token":self.token}))
            }
        });
        if self.open && !open {
            self.save_fields()
        }
        self.open = open;
    }
}
fn eligible(length: f32, heard: f32) -> bool {
    (length > 30. && heard >= (length / 2.).min(240.)) || (length == 0. && heard >= 240.)
}
#[test]
fn scrobble_threshold() {
    assert!(!eligible(30., 30.));
    assert!(!eligible(180., 89.));
    assert!(eligible(180., 90.));
    assert!(eligible(900., 240.))
}

#[test]
fn queue_isolation() {
    let mut fm = LastFm::default();
    fm.state = json!({"username":"A"});
    fm.pending.push(json!({"track":"example"}));
    fm.switch_queue("B");
    assert!(fm.pending.is_empty());
    fm.switch_queue("A");
    assert_eq!(fm.pending.len(), 1);
}

fn id(t: &Track) -> &str {
    t.url
        .split_once("watch?v=")
        .map(|(_, x)| x.split('&').next().unwrap_or(x))
        .unwrap_or(&t.url)
}
fn key(t: &Track) -> String {
    format!("{}|{}", t.artist.trim(), t.title.trim()).to_lowercase()
}
impl LastFm {
    fn user(&self) -> &str {
        self.state["username"].as_str().unwrap_or("local")
    }
    fn merge(&mut self, v: &Value) -> usize {
        let mut n = 0;
        let user = self.user().to_owned();
        let songs = if v["songs"].is_object() {
            &v["songs"]
        } else {
            v
        };
        for (k, d) in songs.as_object().into_iter().flatten() {
            if ((k.len() == 11
                && k.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
                || k.starts_with("lastfm:"))
                && d["track"].is_string()
                && d["artist"].is_string()
            {
                let entry = json!({"track":d["track"],"artist":d["artist"],"album":d["album"].as_str().unwrap_or("")});
                if self.local_meta() {
                    self.history.cache["songs"][k] = entry.clone();
                }
                if self.fm_meta() {
                    self.songs[k] = entry;
                }
                n += 1
            }
        }
        let counts = if v["counts"].is_object() {
            &v["counts"]
        } else {
            v
        };
        for (k, d) in counts.as_object().into_iter().flatten() {
            if k.contains('|') {
                if let Some(value) = d["n"].as_u64().or(d.as_u64()) {
                    if self.local_meta() {
                        self.history.cache["counts"][k] = value.into();
                    }
                    if self.fm_meta() {
                        self.counts[&user][k] = value.into();
                    }
                    n += 1
                }
            }
        }
        n
    }
    fn store_cache(&mut self) {
        if !self.metadata() {
            self.cache_status = "Metadata saving is off".into();
            return;
        }
        let result = if self.fm_meta() {
            settings::write(
                &settings::location("songs.dat"),
                &json!({"users":self.counts,"songs":self.songs}),
            )
        } else {
            Ok(())
        };
        let local = self.save_local();
        self.cache_status = match result.and(local) {
            Ok(()) => "Song cache saved".into(),
            Err(e) => e,
        };
    }
    pub fn edit(&mut self, ui: &mut Ui, t: &mut Track, album: &mut String) -> bool {
        ui.label("Track");
        ui.text_edit_singleline(&mut t.title);
        ui.label("Artist");
        ui.text_edit_singleline(&mut t.artist);
        ui.label("Album");
        ui.text_edit_singleline(album);
        if ui
            .add_enabled(
                self.metadata() && !t.title.trim().is_empty(),
                Button::new("Save metadata"),
            )
            .clicked()
        {
            self.cache_track(t, album, true);
            self.store_cache();
            return self.cache_status == "Song cache saved";
        }
        ui.label(&self.cache_status);
        false
    }
    pub fn album(&self, t: &Track) -> String {
        self.cached_song(t)["album"].as_str().unwrap_or("").into()
    }
    pub fn edited(&self, t: &Track) -> Track {
        let mut result = t.clone();
        let v = self.cached_song(t);
        if let Some(s) = v["track"].as_str() {
            result.title = s.into();
            result.artist = v["artist"].as_str().unwrap_or("").into()
        }
        result
    }
    pub fn title(&self, t: &Track) -> String {
        if let Some(n) = self.display_count(t) {
            format!("{}   -   {n} plays", t.title)
        } else {
            t.title.clone()
        }
    }
    /// Your own play count for this song, used by radio discovery mode.
    pub fn play_count(&self, t: &Track) -> u64 {
        self.display_count(t).unwrap_or(0)
    }
    fn display_count(&self, t: &Track) -> Option<u64> {
        let local = self.local_count(t);
        if self.linked() && self.fm_meta() {
            self.counts[self.user()][key(t)].as_u64().or(local)
        } else {
            local.or_else(|| self.counts[self.user()][key(t)].as_u64())
        }
    }
    pub fn lookup(&mut self, t: &Track) {
        if !self.fm_meta() {
            return;
        }
        if let Some(rx) = &self.count_job {
            match rx.try_recv() {
                Ok((user, k, n)) => {
                    self.count_job = None;
                    if let Some(n) = n {
                        self.counts[user][k] = n.into();
                        self.store_cache()
                    }
                }
                Err(TryRecvError::Empty) => return,
                _ => self.count_job = None,
            }
        }
        let k = key(t);
        let user = self.user().to_owned();
        let check = format!("{user}/{k}");
        if !self.linked() || t.artist.is_empty() || t.title.is_empty() || self.checked == check {
            return;
        }
        self.checked = check;
        let state = self.state.clone();
        let fields = json!({"username":user,"artist":t.artist,"track":t.title});
        let (tx, rx) = channel();
        self.count_job = Some(rx);
        std::thread::spawn(move || {
            let n = call(&state, "track.getInfo", &fields).ok().and_then(|v| {
                let x = &v["track"]["userplaycount"];
                x.as_u64().or_else(|| x.as_str()?.parse().ok())
            });
            let _ = tx.send((user, k, n));
        });
    }
}
#[test]
fn filtered_metadata() {
    let mut f = LastFm::default();
    assert_eq!(f.merge(&json!({"credentials":{"token":"skip"},"abcdefghijk":{"track":"Song","artist":"Artist","token":"skip"},"artist|song":{"n":17}})),2);
    assert!(!f.songs.to_string().contains("skip"));
    let t = f.edited(&Track {
        url: "https://www.youtube.com/watch?v=abcdefghijk".into(),
        ..Default::default()
    });
    assert_eq!(f.title(&t), "Song   -   17 plays")
}
