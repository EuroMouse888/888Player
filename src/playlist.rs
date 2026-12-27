use super::*;
pub fn from_url(input: &str) -> Option<String> {
    let u = url::Url::parse(input).ok()?;
    if !matches!(
        u.host_str()?,
        "youtube.com" | "music.youtube.com" | "www.youtube.com" | "m.youtube.com" | "youtu.be"
    ) {
        return None;
    }
    let (_, id) = u.query_pairs().find(|(k, _)| k == "list")?;
    if !id.starts_with("PL") || !valid(&id) {
        return None;
    }
    Some(format!("VL{id}"))
}
fn valid(id: &str) -> bool {
    id.bytes()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}
// Identify duplicate playlist entries by video ID and ordinal, not title.
fn merge(music: Vec<Track>, web: Vec<Track>) -> Vec<Track> {
    use std::collections::HashMap;
    fn index(rows: &[Track]) -> Vec<(String, usize)> {
        let mut counts = HashMap::new();
        rows.iter()
            .map(|t| {
                let n = counts.entry(&t.url).or_insert(0);
                *n += 1;
                (t.url.clone(), *n)
            })
            .collect()
    }
    let (base, extra) = if web.len() > music.len() {
        (web, music)
    } else {
        (music, web)
    };
    let keys = index(&base);
    let map: HashMap<_, _> = keys.iter().enumerate().map(|(i, k)| (k, i)).collect();
    let mut before: Vec<Vec<Track>> = (0..=base.len()).map(|_| vec![]).collect();
    let mut rows = base;
    let mut pending = Vec::new();
    for (key, t) in index(&extra).into_iter().zip(extra) {
        if let Some(&i) = map.get(&key) {
            before[i].append(&mut pending);
            let r = &mut rows[i];
            if r.set_video.is_empty() { r.set_video = t.set_video; }
            if r.title.is_empty()
                || r.title.starts_with("Video ID ")
                || matches!(r.title.as_str(), "[Private video]" | "[Deleted video]")
            {
                r.title = t.title
            }
            if r.artist.is_empty() {
                r.artist = t.artist
            }
            if r.channel.is_empty() {
                r.channel = t.channel
            }
            if r.len == 0. {
                r.len = t.len
            }
        } else {
            pending.push(t)
        }
    }
    let mut out = Vec::new();
    for (i, t) in rows.into_iter().enumerate() {
        out.append(&mut before[i]);
        out.push(t)
    }
    out.append(&mut pending);
    out
}
pub fn related(seeds: &[Track], seen: &mut std::collections::HashSet<String>) -> Vec<Track> {
    let artists: std::collections::HashSet<_> = seeds.iter().map(|t| t.artist.to_lowercase()).collect();
    let mut ids = std::collections::HashSet::new();
    let mut ranked = std::collections::HashMap::new();
    let jobs:Vec<_>=seeds.iter().filter_map(|t| t.url.strip_prefix(music::VIDEO))
        .filter_map(|s|s.split(['&','#']).next()).filter(|id| !id.is_empty() && ids.insert(*id)).take(4)
        .map(|id|{
            let radio=format!("radio:{id}");
            std::thread::spawn(move||music::browse(&radio))
        }).collect();
    for job in jobs {
        if let Ok(Ok(page)) = job.join() {
            let mut unique = std::collections::HashSet::new();
            for (pos,t) in page.tracks.into_iter().enumerate() {
                if seen.contains(&t.url) || !t.url.starts_with(music::VIDEO) || !unique.insert(t.url.clone()) { continue; }
                let bonus = if !t.artist.is_empty() && artists.contains(&t.artist.to_lowercase()) { 18 } else { 0 };
                ranked.entry(t.url.clone()).or_insert((0usize,t)).0 += 40 + bonus - pos.min(30);
            }
        }
    }
    let mut rows: Vec<_> = ranked.into_values().collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.0));
    let mut counts = std::collections::HashMap::new();
    rows.into_iter().map(|(_,t)| t).filter(|t| {
        let n = counts.entry(t.artist.clone()).or_insert(0);
        *n += 1;
        t.artist.is_empty() || *n <= 3
    }).take(12).collect()
}
pub(super) fn load_library(
    mut load: impl FnMut() -> Result<music::Page, String>,
    mut wait: impl FnMut(Duration),
) -> Result<music::Page, String> {
    let mut result = load();
    for delay in [2, 5, 15] {
        let Err(error) = &result else { break };
        if !["Cannot reach", "Invalid Google response", "Invalid YouTube Music response",
            "The service is currently unavailable", "Internal error encountered"]
            .iter().any(|prefix| error.starts_with(prefix))
        {
            break;
        }
        wait(Duration::from_secs(delay));
        result = load();
    }
    result
}

#[test]
fn library_retries_network_errors_only() {
    let mut attempts = 0;
    let result = load_library(|| {
        attempts += 1;
        if attempts < 3 { Err("Cannot reach YouTube Music".into()) }
        else { Ok(music::Page::default()) }
    }, |_| {});
    assert!(result.is_ok());
    assert_eq!(attempts, 3);
    assert!(load_library(|| Err("YouTube Music session expired".into()),
        |_| panic!("Do not retry expired credentials")).is_err());
}

pub fn browse(
    id: &str,
    session: Option<google::Session>,
    publish: &dyn Fn(&music::Page) -> bool,
) -> Result<music::Page, String> {
    if id == "FEmusic_home" {
        let mut home = music::Page::default();
        if let Some(g) = session.as_ref() {
            let mut likes = Vec::new();
            if let Ok(data) = g.recent_likes() { likes = data.tracks; }
            if !likes.is_empty() {
                home.shelves.push(music::Shelf { title:"Recently liked".into(), items:likes.iter().take(12).cloned().collect(), ..Default::default() });
                if !publish(&home) { return Err("Cancelled".into()); }
                let mut seen = likes.iter().map(|t| t.url.clone()).collect();
                let items = related(&shuffled(likes), &mut seen);
                home.shelves.push(music::Shelf { title:"Based on your likes".into(), items, ..Default::default() });
                return Ok(home);
            }
            return Err("No liked songs available. Sign in with YouTube Music for your Home feed.".into());
        }
    }
    if channel_id(id) {
        return browse_channel(id, publish);
    }
    let Some(pl) = id.strip_prefix("VLPL").filter(|s| valid(s)) else {
        return match session.filter(|_| id == "FEmusic_liked_playlists" || id.starts_with("VL")) {
            Some(g) => g.browse(id, publish),
            None => music::browse_pages(id, publish),
        };
    };
    let url = format!("https://www.youtube.com/playlist?list=PL{pl}");
    let worker = std::thread::spawn(move || {
        extract(&["--flat-playlist", "--ignore-errors", "-j"], &url)
            .map(|s| parse(&s))
            .unwrap_or_default()
    });
    let page = match session {
        Some(g) => g.browse(id, publish),
        None => music::browse_pages(id, publish),
    };
    if let Ok(ref p) = page {
        if !publish(p) {
            return Err("Cancelled".into());
        }
    }
    let web = worker.join().unwrap_or_default();
    if web.is_empty() {
        return page;
    }
    let mut p = page.unwrap_or_default();
    p.tracks = merge(p.tracks, web);
    Ok(p)
}
#[test]
fn keep_unlisted_and_duplicates() {
    let rows = |s: &str| {
        s.chars()
            .map(|c| Track {
                url: c.to_string(),
                ..Default::default()
            })
            .collect()
    };
    let result = merge(rows("aabc"), rows("aaxbc"));
    assert_eq!(
        result.iter().map(|t| t.url.as_str()).collect::<String>(),
        "aaxbc"
    );
    assert_eq!(
        from_url("https://music.youtube.com/playlist?list=PLabc").as_deref(),
        Some("VLPLabc")
    );
}

#[derive(Default)]
pub struct Library {
    pub cache: std::collections::HashMap<String, (Instant, music::Page)>,
    pub follow: bool,
}
// Deterministic-per-run shuffle without pulling in another dependency.
pub(crate) fn shuffled<T>(mut rows: Vec<T>) -> Vec<T> {
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15);
    if seed == 0 {
        seed = 0x9E37_79B9_7F4A_7C15;
    }
    for i in (1..rows.len()).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        rows.swap(i, (seed as usize) % (i + 1));
    }
    rows
}
impl Player {
    fn radio_seed(&self) -> Option<Track> {
        let rest = self.section.strip_prefix("radio:")?;
        let id = rest.split("::").next().unwrap_or_default();
        if id.is_empty()
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        {
            return None;
        }
        Some(Track {
            title: self
                .heading
                .split(" ? ")
                .nth(1)
                .unwrap_or("Radio")
                .to_owned(),
            url: format!("{}{}", music::VIDEO, id),
            ..Default::default()
        })
    }
    pub fn receive_page(&mut self, p: music::Page, done: bool) {
        if done && self.section=="VLLM" {
            self.apply_likes(&p);
        }
        self.covers.artwork.extend(p.artwork.clone());
        if self.section == "FEmusic_liked_playlists" {
            self.playlists = p.links.clone()
        }
        let is_radio = self.section.starts_with("radio:");
        let mut tracks = p.tracks.clone();
        if is_radio {
            let mut seen = std::collections::HashSet::new();
            tracks.retain(|t| seen.insert(t.url.clone()));
            if self.radio_unheard {
                tracks.retain(|t| self.lastfm.play_count(t) == 0)
            }
            tracks = shuffled(tracks);
            if let Some(seed) = self.radio_seed() {
                tracks.retain(|t| t.url != seed.url);
                tracks.insert(0, seed)
            }
            if self.radio_unheard && done {
                self.status = format!(
                    "Discovery: {} unheard song(s) in this radio",
                    tracks.len().saturating_sub(1)
                )
            }
            if done && !tracks.is_empty() {
                self.queue = tracks.clone();
                self.play(0)
            }
        }
        if self.library.follow && !self.queue.is_empty() && !p.tracks.is_empty() {
            let current = &self.queue[self.index];
            let nth = self.queue[..self.index]
                .iter()
                .filter(|t| t.url == current.url)
                .count();
            if let Some((index, _)) = p
                .tracks
                .iter()
                .enumerate()
                .filter(|(_, t)| t.url == current.url)
                .nth(nth)
            {
                self.index = index;
                self.queue = p.tracks.clone();
            }
        }
        if done
            && (channel_id(&self.section)
                || self.section.starts_with("VL")
                || self.section == "FEmusic_liked_playlists")
        {
            if self.library.cache.len() >= 8 {
                if let Some(key) = self
                    .library
                    .cache
                    .iter()
                    .min_by_key(|(_, v)| v.0)
                    .map(|(k, _)| k.clone())
                {
                    self.library.cache.remove(&key);
                }
            }
            self.library
                .cache
                .insert(self.section.clone(), (Instant::now(), p.clone()));
        }
        if channel_id(&self.section) {
            self.channel_tracks=p.tracks;
            self.filter_channel();
        } else {
            self.results = if is_radio { tracks } else { p.tracks };
        }
        self.links = p.links;
        self.suggestions = if self.section.starts_with("VL") {
            p.suggestions.clone()
        } else {
            Vec::new()
        };
        self.shelves = if matches!(self.section.as_str(), "FEmusic_home" | "FEmusic_explore") {
            p.shelves
        } else {
            Vec::new()
        };
    }
}
#[test]
fn progressive_rows_preserve_playing_duplicate() {
    let mut p = Player::default();
    let make = |s: &str| {
        s.chars()
            .map(|c| Track {
                url: c.to_string(),
                ..Default::default()
            })
            .collect::<Vec<_>>()
    };
    p.queue = make("aab");
    p.index = 1;
    p.library.follow = true;
    p.section = "VLPLexample".into();
    let mut page = music::Page::default();
    page.tracks = make("xaabc");
    p.receive_page(page, true);
    assert_eq!(p.index, 2);
    assert_eq!(p.queue.len(), 5);
    assert!(p.library.cache.contains_key("VLPLexample"));
}

pub fn channel_id(id: &str) -> bool {
    id.starts_with("UC") && id.len() == 24 && valid(id)
}
pub fn channel_url(input: &str) -> Option<String> {
    let u = url::Url::parse(input).ok()?;
    if !matches!(
        u.host_str()?,
        "youtube.com" | "www.youtube.com" | "music.youtube.com" | "m.youtube.com"
    ) {
        return None;
    }
    let mut parts = u.path_segments()?;
    if parts.next()? != "channel" {
        return None;
    }
    let id = parts.next()?;
    channel_id(id).then(|| id.into())
}

#[derive(Default)]
struct Channel {
    page: music::Page,
    videos: std::collections::HashSet<String>,
    collections: std::collections::HashSet<String>,
}
impl Channel {
    fn append(&mut self, mut part: music::Page) {
        self.page.artwork.extend(part.artwork.drain());
        self.page.tracks.extend(
            part.tracks
                .drain(..)
                .filter(|t| self.videos.insert(t.url.clone())),
        );
        self.page.links.extend(
            part.links
                .drain(..)
                .filter(|(_, key)| self.collections.insert(key.clone())),
        );
    }
}
fn tab_item(row: &Value, id: &str, lists: bool, p: &mut music::Page) {
    let Some(key) = row["id"].as_str().filter(|s| !s.is_empty() && valid(s)) else {
        return;
    };
    let Some(title) = row["title"].as_str() else {
        return;
    };
    if lists {
        let list = format!("VL{key}");
        if let Some(url) = row["thumbnails"]
            .as_array()
            .and_then(|a| a.iter().rev().find_map(|x| x["url"].as_str()))
        {
            p.artwork.insert(list.clone(), url.into());
        }
        p.links.push((title.into(), list))
    } else if key.len() == 11 {
        p.tracks.push(Track {
            url: format!("{}{key}", music::VIDEO),
            title: title.into(),
            artist: row["channel"]
                .as_str()
                .or(row["uploader"].as_str())
                .or(row["playlist_channel"].as_str())
                .unwrap_or_default()
                .into(),
            channel: row["channel_id"].as_str().unwrap_or(id).into(),
            len: row["duration"].as_f64().unwrap_or_default() as f32,
            ..Default::default()
        })
    }
}
// Stream flat metadata in batches. Dropping the receiver cancels a stale browse.
fn tab(id: &str, url: &str, lists: bool, tx: &Sender<music::Page>) -> bool {
    use std::{
        io::{BufRead, BufReader},
        process::Stdio,
    };
    let Ok(mut child) = cmd("yt-dlp")
        .args([
            "--ignore-config",
            "--flat-playlist",
            "--lazy-playlist",
            "--ignore-errors",
            "--encoding",
            "utf-8",
            "--no-warnings",
            "--socket-timeout",
            "12",
            "--retries",
            "2",
            "-j",
            "--",
            url,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let mut batch = music::Page::default();
    let mut any = false;
    for line in BufReader::new(child.stdout.take().unwrap())
        .lines()
        .map_while(Result::ok)
    {
        let Ok(row) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        tab_item(&row, id, lists, &mut batch);
        if batch.links.len() + batch.tracks.len() >= if any { 200 } else { 30 } {
            any = true;
            if tx.send(std::mem::take(&mut batch)).is_err() {
                let _ = child.kill();
                break;
            }
        }
    }
    let _ = child.wait();
    if !batch.links.is_empty() || !batch.tracks.is_empty() {
        let _ = tx.send(batch);
        any = true
    }
    any
}
fn browse_channel(id: &str, publish: &dyn Fn(&music::Page) -> bool) -> Result<music::Page, String> {
    let (tx, rx) = std::sync::mpsc::channel::<music::Page>();
    for kind in 0..3 {
        let tx = tx.clone();
        let id = id.to_owned();
        std::thread::spawn(move || {
            let base = format!("https://www.youtube.com/channel/{id}");
            match kind {
                0 => {
                    let uploads = format!("https://www.youtube.com/playlist?list=UU{}", &id[2..]);
                    if !tab(&id, &uploads, false, &tx) {
                        tab(&id, &format!("{base}/videos"), false, &tx);
                    }
                }
                1 => {
                    tab(&id, &format!("{base}/playlists"), true, &tx);
                }
                _ => music::artist_sections(&id, &tx),
            }
        });
    }
    drop(tx);
    let mut all = Channel::default();
    for page in rx {
        all.append(page);
        if !publish(&all.page) {
            return Err("Cancelled".into());
        }
    }
    if all.page.tracks.is_empty() && all.page.links.is_empty() {
        return Err("No accessible channel uploads or playlists found".into());
    }
    Ok(all.page)
}

#[test]
fn channel_combines_unique_items() {
    let id = "UC_x5XG1OV2P6uZZ5FSM9Ttw";
    assert_eq!(
        channel_url(&format!("https://www.youtube.com/channel/{id}/videos")).as_deref(),
        Some(id)
    );
    let mut p = music::Page::default();
    tab_item(
        &serde_json::json!({"title":"Video","id":"abcdefghijk"}),
        id,
        false,
        &mut p,
    );
    tab_item(
        &serde_json::json!({"title":"Collection","id":"PL123"}),
        id,
        true,
        &mut p,
    );
    let mut all = Channel::default();
    all.append(p.clone());
    all.append(p);
    assert_eq!(all.page.tracks.len(), 1);
    assert_eq!(all.page.links.len(), 1);
    assert_eq!(all.page.links[0].1, "VLPL123");
}
#[test]
fn public_channel_smoke() {
    let Ok(id) = std::env::var("888PLAYER_TEST_CHANNEL") else {
        return;
    };
    assert!(channel_id(&id));
    let p = browse_channel(&id, &|_| true).unwrap();
    println!("{} tracks, {} collections", p.tracks.len(), p.links.len());
    assert!(p.tracks.len() > 30 && p.links.iter().any(|(_, key)| key.starts_with("VLPL")));
}
