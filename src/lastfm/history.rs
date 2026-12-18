use super::*;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::mpsc::{sync_channel, SyncSender};

const LOG: &str = "plays.jsonl";
const CACHE: &str = "lastfm-cache.json";

#[derive(Default)]
pub(super) struct History {
    pub(super) cache: Value,
    error: String,
    message: String,
    import: Option<Receiver<Result<Batch, String>>>,
    imported: usize,
    totals: HashMap<String, u64>,
    recent: HashSet<(u64, String)>,
    pub(super) logged: bool,
    pub(super) cached: bool,
}
struct Batch {
    baseline: Option<HashMap<String, u64>>,
    page: u64,
    pages: u64,
    rows: Vec<Value>,
}

fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
fn fingerprint(v: &Value) -> Option<(u64, String)> {
    let artist = v["artist"].as_str()?.trim();
    let track = v["track"].as_str()?.trim();
    Some((
        number(&v["timestamp"])?,
        format!("{artist}|{track}").to_lowercase(),
    ))
}
fn convert(row: &Value) -> Option<Value> {
    let time = number(&row["date"]["uts"])?;
    let artist = row["artist"]["#text"]
        .as_str()
        .or(row["artist"]["name"].as_str())?;
    let title = row["name"].as_str()?;
    if title.is_empty() || time == 0 || row["@attr"]["nowplaying"] == "true" {
        return None;
    }
    Some(
        json!({"timestamp":time.to_string(),"artist":artist,"track":title,"album":row["album"]["#text"].as_str().unwrap_or(""),"source":"last.fm"}),
    )
}
fn existing(dir: &Path) -> R<HashSet<(u64, String)>> {
    let mut keys = HashSet::new();
    let path = dir.join(LOG);
    if !path.try_exists().map_err(|e| e.to_string())? {
        return Ok(keys);
    }
    let input = BufReader::new(fs::File::open(path).map_err(|e| e.to_string())?);
    for (i, line) in input.lines().enumerate() {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        let key = serde_json::from_str(&line)
            .ok()
            .and_then(|v| fingerprint(&v))
            .ok_or_else(|| format!("Invalid {LOG} line {}. Import stopped.", i + 1))?;
        keys.insert(key);
    }
    Ok(keys)
}
fn append(dir: &Path, rows: &[Value]) -> R<()> {
    if rows.is_empty() {
        return Ok(());
    }
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    for row in rows {
        serde_json::to_writer(&mut buf, row).map_err(|e| e.to_string())?;
        buf.push(b'\n');
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(LOG))
        .map_err(|e| e.to_string())?;
    file.write_all(&buf).map_err(|e| e.to_string())
}
fn download(state: Value, dir: PathBuf, tx: &SyncSender<R<Batch>>) -> R<()> {
    let to = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .saturating_sub(1);
    let mut seen = existing(&dir)?;
    let mut totals = HashMap::new();
    for (_, k) in &seen {
        *totals.entry(k.clone()).or_insert(0u64) += 1;
    }
    let mut baseline = Some(totals);
    for page in 1u64.. {
        let data = call(
            &state,
            "user.getRecentTracks",
            &json!({"user":state["username"],"limit":"200","page":page.to_string(),"to":to.to_string()}),
        )?;
        let recent = &data["recenttracks"];
        let pages = number(&recent["@attr"]["totalPages"])
            .ok_or("Missing Last.fm page count")?
            .max(1);
        let rows = recent["track"]
            .as_array()
            .ok_or("Missing Last.fm history")?
            .iter()
            .filter_map(convert)
            .filter(|v| fingerprint(v).is_some_and(|k| seen.insert(k)))
            .collect();
        if tx
            .send(Ok(Batch {
                baseline: baseline.take(),
                page,
                pages,
                rows,
            }))
            .is_err()
            || page >= pages
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    Ok(())
}

impl LastFm {
    fn folder(&self) -> PathBuf {
        self.state["history"]["folder"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| settings::location("History"))
    }
    pub(super) fn local_log(&self) -> bool {
        self.state["history"]["local_log"] == true
    }
    pub(super) fn local_meta(&self) -> bool {
        self.state["history"]["local_meta"] == true
    }
    pub(super) fn fm_meta(&self) -> bool {
        self.state["history"]["fm_meta"] != false
    }
    pub(super) fn metadata(&self) -> bool {
        self.local_meta() || self.fm_meta()
    }
    pub(super) fn reload_local(&mut self) {
        self.history.error.clear();
        self.history.cache = json!({"songs":{},"counts":{}});
        if !self.local_meta() {
            return;
        }
        let path = self.folder().join(CACHE);
        match fs::read(&path) {
            Ok(raw) => match serde_json::from_slice::<Value>(&raw) {
                Ok(v) if v["songs"].is_object() && v["counts"].is_object() => {
                    self.history.cache = v
                }
                _ => self.history.error = format!("Invalid {CACHE}. File left untouched."),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => self.history.error = e.to_string(),
        }
    }
    pub(super) fn save_local(&mut self) -> R<()> {
        if !self.local_meta() {
            return Ok(());
        }
        if !self.history.error.is_empty() {
            return Err(self.history.error.clone());
        }
        let dir = self.folder();
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let tmp = dir.join(format!(".888-cache-{}.tmp", std::process::id()));
        let mut f = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)
            .map_err(|e| e.to_string())?;
        let res = (|| -> R<()> {
            serde_json::to_writer(&mut f, &self.history.cache).map_err(|e| e.to_string())?;
            f.flush().map_err(|e| e.to_string())?;
            drop(f);
            fs::rename(&tmp, dir.join(CACHE)).map_err(|e| e.to_string())
        })();
        if res.is_err() {
            let _ = fs::remove_file(tmp);
        }
        res
    }
    pub(super) fn cached_song(&self, t: &Track) -> &Value {
        let local = &self.history.cache["songs"][id(t)];
        if self.local_meta() && local.is_object() {
            local
        } else {
            &self.songs[id(t)]
        }
    }
    pub(super) fn local_count(&self, t: &Track) -> Option<u64> {
        if !self.local_meta() {
            return None;
        }
        self.history.cache["counts"][key(t)].as_u64()
    }
    pub(super) fn cache_track(&mut self, t: &Track, album: &str, replace: bool) -> bool {
        let mut changed = false;
        let meta = json!({"track":t.title,"artist":t.artist,"album":album});
        let k = id(t);
        if k.is_empty() {
            return false;
        }
        if self.local_meta() && (replace || !self.history.cache["songs"][k].is_object()) {
            self.history.cache["songs"][k] = meta.clone();
            changed = true;
        }
        if self.fm_meta() && (replace || !self.songs[k].is_object()) {
            self.songs[k] = meta;
            changed = true;
        }
        changed
    }
    fn count_local(&mut self, row: &Value) {
        if !self.local_meta() {
            return;
        }
        if let Some((_, k)) = fingerprint(row) {
            let n = &mut self.history.cache["counts"][&k];
            let previous = n.as_u64().or_else(|| n["n"].as_u64()).unwrap_or(0);
            let count = if self.history.import.is_some() {
                let total = self.history.totals.entry(k.clone()).or_default();
                *total += 1;
                if row["source"] == "last.fm" {
                    previous.max(*total)
                } else {
                    previous + 1
                }
            } else {
                previous + 1
            };
            *n = json!(count);
            if row["source"] == "last.fm" {
                let id = format!("lastfm:{:x}", md5::compute(k));
                if !self.history.cache["songs"][&id].is_object() {
                    self.history.cache["songs"][&id] =
                        json!({"track":row["track"],"artist":row["artist"],"album":row["album"]});
                }
            }
        }
    }
    pub(super) fn log_play(&mut self, t: &Track, mut fields: Value) {
        fields["timestamp"] = json!(self.started.to_string());
        fields["source"] = json!("888Player");
        if self.local_meta() {
            fields["album"] = json!(self.album(t));
        } else if let Some(obj) = fields.as_object_mut() {
            obj.remove("duration");
            obj.remove("album");
        }
        if self.state["history"]["include_id"] == true {
            fields["id"] = json!(id(t));
        }
        if let Err(e) = append(&self.folder(), std::slice::from_ref(&fields)) {
            self.history.message = format!("Cannot save play: {e}");
            return;
        }
        if self.history.import.is_some() {
            if let Some(k) = fingerprint(&fields) {
                self.history.recent.insert(k);
            }
        }
        self.count_local(&fields);
        if let Err(e) = self.save_local() {
            self.history.message = e
        }
    }
    pub fn finish_history(&mut self) {
        if self.history.import.take().is_some() && self.local_meta() {
            let _ = self.save_local();
        }
    }
    pub(super) fn poll_import(&mut self) {
        let Some(rx) = &self.history.import else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(v) => v,
            Err(TryRecvError::Empty) => return,
            Err(_) => Err("Import interrupted".into()),
        };
        let res = result.and_then(|mut batch| {
            if let Some(totals) = batch.baseline.take() {
                for (key, n) in totals {
                    *self.history.totals.entry(key).or_default() += n;
                }
            }
            batch
                .rows
                .retain(|v| fingerprint(v).is_some_and(|k| !self.history.recent.contains(&k)));
            append(&self.folder(), &batch.rows)?;
            self.history.imported += batch.rows.len();
            if self.local_meta() {
                for row in &batch.rows {
                    self.count_local(row)
                }
                if batch.page % 25 == 0 || batch.page == batch.pages {
                    self.save_local()?;
                }
            }
            self.history.message = format!(
                "Page {}/{} · {} new plays",
                batch.page, batch.pages, self.history.imported
            );
            Ok(batch.page >= batch.pages)
        });
        if res != Ok(false) {
            self.history.import = None;
            self.history.recent.clear();
            self.history.totals.clear();
            if let Err(e) = res {
                self.history.message = format!("Import stopped: {e}");
                let _ = self.save_local();
            }
        }
    }
    pub fn history_ui(&mut self, ui: &mut Ui) {
        ui.separator();
        ui.strong("Listening history & metadata");
        if self.read_only {
            ui.label(&self.status);
            return;
        }
        let linked = self.linked();
        let busy = self.history.import.is_some();
        let mut opt = self.state["history"].clone();
        let mut remote = self.state["scrobble_enabled"] != false;
        let mut local = self.local_log();
        let mut lm = self.local_meta();
        let mut fm = self.fm_meta();
        let mut now = opt["now_playing"] != false;
        let mut include = opt["include_id"] == true;
        let mut instant = opt["on_start"] == true;
        ui.add_enabled_ui(!busy, |ui| {
            Grid::new("log_destinations")
                .spacing([18., 6.])
                .show(ui, |ui| {
                    ui.label("Save");
                    ui.strong("Local folder");
                    ui.strong("Last.fm");
                    ui.end_row();
                    ui.label("Play history");
                    ui.checkbox(&mut local, "Log plays");
                    ui.checkbox(&mut remote, "Scrobble");
                    ui.end_row();
                    ui.label("Metadata");
                    ui.checkbox(&mut lm, "JSON cache");
                    ui.checkbox(&mut fm, "888Player Last.fm cache");
                    ui.end_row();
                });
            ui.weak("Uncheck both boxes in a row to stop saving it. Existing files are kept.");
            if !linked {
                ui.weak("Last.fm network features wait until you connect an account.");
            }
            ui.add_enabled(
                remote,
                Checkbox::new(&mut now, "Show Now Playing on Last.fm"),
            );
            ui.add_enabled(
                local,
                Checkbox::new(&mut instant, "Log locally as soon as playback starts"),
            );
            ui.add_enabled(
                local,
                Checkbox::new(
                    &mut include,
                    "Include video ID or local file path in play log",
                ),
            );
            ui.weak("By default, plays count after half the song or 4 minutes, whichever comes first. Tracks of 30 seconds or less are skipped.");
            ui.horizontal_wrapped(|ui|{
                if ui.button("Local only").clicked(){local=true;lm=true;remote=false;fm=false}
                if ui.button("Last.fm only").clicked(){local=false;lm=false;remote=true;fm=true}
                if ui.button("Both").clicked(){local=true;lm=true;remote=true;fm=true}
                if ui.button("Disable all").clicked(){local=false;lm=false;remote=false;fm=false}
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("Choose folder…").clicked() {
                    if let Some(path) = chooser::choose_dir() {
                        opt["folder"] = json!(path)
                    }
                }
                if ui.button("Default folder").clicked() {
                    opt["folder"] = Value::Null;
                }
                if ui.button("Open folder").clicked() {
                    let dir = self.folder();
                    if let Err(e) =
                        fs::create_dir_all(&dir).and_then(|_| cmd("explorer.exe").arg(dir).spawn())
                    {
                        self.history.message = e.to_string()
                    }
                }
            });
        });
        if local != self.local_log()
            || lm != self.local_meta()
            || fm != self.fm_meta()
            || remote != (self.state["scrobble_enabled"] != false)
            || now != (opt["now_playing"] != false)
            || include != (opt["include_id"] == true)
            || instant != (opt["on_start"] == true)
            || opt != self.state["history"]
        {
            let reload =
                lm != self.local_meta() || opt["folder"] != self.state["history"]["folder"];
            opt["local_log"] = json!(local);
            opt["local_meta"] = json!(lm);
            opt["fm_meta"] = json!(fm);
            opt["now_playing"] = json!(now);
            opt["include_id"] = json!(include);
            opt["on_start"] = json!(instant);
            self.state["history"] = opt;
            self.state["scrobble_enabled"] = json!(remote);
            if !remote || !now {
                self.now = None
            }
            if !fm {
                self.count_job = None
            }
            self.checked.clear();
            self.history.message.clear();
            self.history.cached = false;
            self.last = None;
            if reload {
                self.reload_local();
            }
            self.save();
        }
        ui.label(self.folder().display().to_string());
        ui.weak(
            "plays.jsonl · lastfm-cache.json · Plain text. Use a separate folder per listener.",
        );
        ui.weak("Scrobbles require artist and title. The Last.fm cache is stored by 888Player, not uploaded as a file.");
        if !busy
            && lm
            && ui
                .button("Copy missing Last.fm cache entries to local folder")
                .clicked()
        {
            let mut n = 0;
            for (field, source) in [
                ("songs", &self.songs),
                ("counts", &self.counts[self.user()]),
            ] {
                for (key, value) in source.as_object().into_iter().flatten() {
                    if self.history.cache[field][key].is_null() {
                        self.history.cache[field][key] = value.clone();
                        n += 1;
                    }
                }
            }
            self.history.message = match self.save_local() {
                Ok(()) => format!("{n} entries copied"),
                Err(e) => e,
            };
        }
        if busy {
            if ui.button("Cancel import").clicked() {
                self.history.import = None;
                self.history.recent.clear();
                self.history.totals.clear();
                self.history.message = format!("Stopped · {} plays saved", self.history.imported);
                if let Err(e) = self.save_local() {
                    self.history.message = e
                }
            }
        } else if ui
            .add_enabled(
                linked && local,
                Button::new("Import Last.fm history into local log"),
            )
            .on_disabled_hover_text("Connect Last.fm and enable Log plays first")
            .clicked()
        {
            let (tx, rx) = sync_channel(2);
            let dir = self.folder();
            let state = json!({"api_key":self.state["api_key"],"username":self.state["username"]});
            self.history.import = Some(rx);
            self.history.imported = 0;
            self.history.message = "Reading history…".into();
            std::thread::spawn(move || {
                if let Err(e) = download(state, dir, &tx) {
                    let _ = tx.send(Err(e));
                }
            });
        }
        ui.label(&self.history.message);
        if !self.cache_status.is_empty() && self.cache_status != "Song cache saved" {
            ui.label(&self.cache_status);
        }
        if !self.history.error.is_empty() {
            ui.colored_label(Color32::LIGHT_RED, &self.history.error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup(name: &str, log: bool, meta: bool) -> (LastFm, PathBuf, Track) {
        let dir = std::env::temp_dir().join(format!(
            "888-history-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut f = LastFm::default();
        f.state = json!({"scrobble_enabled":false,"history":{"folder":dir,"local_log":log,"local_meta":meta,"fm_meta":false}});
        f.reload_local();
        let t = Track {
            url: format!("{}abcdefghijk", music::VIDEO),
            title: "Test".into(),
            artist: "Artist".into(),
            len: 180.,
            ..Default::default()
        };
        (f, dir, t)
    }
    #[test]
    fn separate_destinations() {
        for (log, meta) in [(true, true), (false, true), (true, false), (false, false)] {
            let (mut f, dir, t) = setup("local", log, meta);
            f.tick(&t, 1.);
            assert!(!dir.join(LOG).exists());
            f.tick(&t, 92.);
            f.tick(&t, 121.);
            assert!(f.pending.is_empty() && f.now.is_none());
            assert_eq!(dir.join(LOG).exists(), log);
            assert_eq!(dir.join(CACHE).exists(), meta);
            if log {
                let raw = fs::read_to_string(dir.join(LOG)).unwrap();
                assert_eq!(raw.lines().count(), 1);
                assert!(!raw.contains("abcdefghijk"));
            }
            if meta {
                let data: Value =
                    serde_json::from_slice(&fs::read(dir.join(CACHE)).unwrap()).unwrap();
                let mut other = LastFm::default();
                other.merge(&data);
                assert_eq!(other.songs["abcdefghijk"]["track"], "Test");
                assert_eq!(other.play_count(&t), if log { 1 } else { 0 });
            }
        }
    }
    #[test]
    fn import_history_without_duplicates() {
        let (mut f, dir, _) = setup("import", true, true);
        let sample = json!({"date":{"uts":"1700000000"},"artist":{"#text":"A"},"name":"Song","album":{"#text":"Album"}});
        assert!(convert(&json!({"@attr":{"nowplaying":"true"}})).is_none());
        let row = convert(&sample).unwrap();
        for _ in 0..2 {
            let mut seen = existing(&dir).unwrap();
            let rows = vec![row.clone(), row.clone()]
                .into_iter()
                .filter(|v| seen.insert(fingerprint(v).unwrap()))
                .collect();
            let (tx, rx) = sync_channel(1);
            f.history.import = Some(rx);
            tx.send(Ok(Batch {
                baseline: None,
                page: 1,
                pages: 1,
                rows,
            }))
            .ok()
            .unwrap();
            f.poll_import();
        }
        assert_eq!(f.history.cache["counts"]["a|song"], 1);
        assert_eq!(
            fs::read_to_string(dir.join(LOG)).unwrap().lines().count(),
            1
        );
        assert_eq!(f.history.imported, 1);
    }
    #[test]
    fn copied_counts_are_not_added_twice() {
        let (mut f, _, _) = setup("counts", true, true);
        f.history.cache["counts"]["a|song"] = json!(7);
        let (_tx, rx) = sync_channel(1);
        f.history.import = Some(rx);
        let row = json!({"source":"last.fm","timestamp":"123","artist":"A","track":"Song"});
        for _ in 0..7 {
            f.count_local(&row);
        }
        assert_eq!(f.history.cache["counts"]["a|song"], 7);
        f.count_local(&row);
        assert_eq!(f.history.cache["counts"]["a|song"], 8);
    }
    #[test]
    fn damaged_cache_is_preserved() {
        let (mut f, dir, _) = setup("corrupt", true, true);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(CACHE), "broken").unwrap();
        f.reload_local();
        assert!(f.save_local().is_err());
        assert_eq!(fs::read_to_string(dir.join(CACHE)).unwrap(), "broken");
    }
}
