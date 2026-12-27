use super::*;
use serde_json::json;
use std::{io::Write, process::Stdio, time::SystemTime};
type Result<T> = std::result::Result<T, String>;
const ORIGIN: &str = "https://music.youtube.com";
pub const VIDEO: &str = "https://www.youtube.com/watch?v=";
static CURRENT: std::sync::Mutex<Option<Value>> = std::sync::Mutex::new(None);
static ROTATED: std::sync::Mutex<Option<(Value,Value)>> = std::sync::Mutex::new(None);
pub fn use_session(session: Option<Value>) {
    let mut current=CURRENT.lock().unwrap();
    *current=session;
    streams::clear_account_cache();
    *ROTATED.lock().unwrap()=None;
}
pub fn signed_in_playback()->bool{
    CURRENT.lock().unwrap().as_ref().and_then(|v|v["cookie"].as_str())
        .is_some_and(|s|!s.is_empty() && !s.contains(['\n','\r','\0']))
}
pub fn take_rotation() -> Option<(Value,Value)> {
    ROTATED.lock().unwrap().take()
}
// Only retain authentication updates from successful HTTPS Music responses.
// Never write headers to a log or a temporary cookie jar.
fn rotated(source: &Value, response: &str) -> Value {
    let mut next=source.clone();
    let mut parts:Vec<String>=source["cookie"].as_str().unwrap_or_default()
        .split(';').map(|s|s.trim().to_owned()).collect();
    for line in response.lines() {
        let Some((key,header))=line.split_once(':') else {continue};
        if !key.eq_ignore_ascii_case("set-cookie") {continue}
        let mut fields=header.trim().split(';');
        let Some((name,value))=fields.next().and_then(|s|s.split_once('=')) else {continue};
        if !matches!(name,"__Secure-1PSIDTS"|"__Secure-3PSIDTS"|"__Secure-1PSIDCC"|
            "__Secure-3PSIDCC"|"SIDCC"|"__Secure-1PSID"|"__Secure-3PSID"|"SID"|
            "HSID"|"SSID"|"APISID"|"SAPISID"|"__Secure-1PAPISID"|"__Secure-3PAPISID")
            || value.is_empty() || value.eq_ignore_ascii_case("deleted")
            || value.bytes().any(|b|b.is_ascii_control())
            || fields.any(|f|f.trim().eq_ignore_ascii_case("max-age=0")) {continue}
        parts.retain(|p|p.split_once('=').is_none_or(|(k,_)|k!=name));
        parts.push(format!("{name}={value}"));
    }
    next["cookie"]=parts.join("; ").into();
    next
}
pub fn playback_cookie() -> Option<String> {
    let current = CURRENT.lock().ok()?;
    let cookie = current.as_ref()?["cookie"].as_str()?;
    (!cookie.is_empty() && !cookie.contains(['\n', '\r', '\0'])).then(|| cookie.to_owned())
}
pub fn read_session(path: &std::path::Path) -> Result<Value> {
    let bytes = std::fs::read(path).map_err(|_| "Cannot read the selected session JSON")?;
    let data: Value = serde_json::from_slice(&bytes).map_err(|_| "Invalid session JSON")?;
    if data["cookie"].is_string() {
        return Ok(data);
    }
    let rows = data
        .as_array()
        .or_else(|| data["cookies"].as_array())
        .ok_or("Choose a YouTube cookie export or browser.json")?;
    let mut parts = Vec::new();
    for row in rows {
        let domain = row["domain"].as_str().unwrap_or("").trim_start_matches('.');
        if !matches!(
            domain,
            "youtube.com" | "music.youtube.com" | "www.youtube.com"
        ) {
            continue;
        }
        if let (Some(k), Some(v)) = (row["name"].as_str(), row["value"].as_str()) {
            if !k.contains([';', '=', '\r', '\n']) && !v.contains([';', '\r', '\n']) {
                parts.push(format!("{k}={v}"))
            }
        }
    }
    if parts.is_empty() {
        return Err("No YouTube session in this file".into());
    }
    Ok(json!({"cookie":parts.join("; ")}))
}
fn headers(h: &Value) -> Result<String> {
    let cookie = h["cookie"].as_str().ok_or("Missing session cookies")?;
    let sid = cookie
        .split(';')
        .find_map(|s| s.trim().strip_prefix("__Secure-3PAPISID="))
        .ok_or("Sign in again to YouTube Music")?
        .trim_matches('"');
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let digest = ring::digest::digest(
        &ring::digest::SHA1_FOR_LEGACY_USE_ONLY,
        format!("{now} {sid} {ORIGIN}").as_bytes(),
    );
    let hash: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    let user = h["x-goog-authuser"].as_str().unwrap_or("0");
    let agent = h["user-agent"].as_str().unwrap_or("Mozilla/5.0");
    if [cookie, user, agent]
        .iter()
        .any(|s| s.contains(['\n', '\r']))
    {
        return Err("Invalid session headers".into());
    }
    Ok(format!("Cookie: {cookie}\nAuthorization: SAPISIDHASH {now}_{hash}\nX-Goog-AuthUser: {user}\nUser-Agent: {agent}\n"))
}
fn post(endpoint: &str, body: Value, required: bool) -> Result<Value> {
    let mut auth = CURRENT.lock().unwrap().clone();
    if required && auth.is_none() {
        return Err("Connect a Google account first".into());
    }
    let before=auth.clone();
    let result=post_as(endpoint, body, required, auth.as_mut())?;
    if let (Some(old),Some(new))=(before,auth) {
        if new!=old {
            let mut current=CURRENT.lock().unwrap();
            if current.as_ref()==Some(&old) {
                *current=Some(new.clone());
                let mut pending=ROTATED.lock().unwrap();
                let original=pending.take().map_or(old,|(first,_)|first);
                *pending=Some((original,new));
            }
        }
    }
    Ok(result)
}
fn post_as(endpoint: &str, mut body: Value, required: bool, session: Option<&mut Value>) -> Result<Value> {
    let auth=session.as_deref().map(headers).transpose()?.unwrap_or_default();
    #[cfg(test)]
    if auth.starts_with("Cookie: __Secure-3PAPISID=restart-test\n") {
        assert!(required && auth.contains("Authorization: SAPISIDHASH "));
        assert!(auth.contains("X-Goog-AuthUser: 2\n"));
        return match endpoint {
            "account/account_menu"=>Ok(json!({"responseContext":{"mainAppWebResponseContext":{"loggedOut":false}}})),
            "next" if body["videoId"]=="privateSong"=>Ok(json!({"likeButtonRenderer":{
                "target":{"videoId":"privateSong"},"likeStatus":"INDIFFERENT"}})),
            "like/like" | "like/removelike" if body["target"]["videoId"]=="privateSong" =>
                Ok(json!({"status":"STATUS_SUCCEEDED"})),
            "browse" if body["browseId"]=="VLprivate" || body["browseId"]=="FEmusic_liked_playlists" || body["browseId"]=="VLLM" =>
                Ok(json!({"musicPlaylistShelfRenderer":{"contents":[{"musicResponsiveListItemRenderer":{
                    "playlistItemData":{"videoId":"privateSong"},
                    "flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Private"}]}}}]
                }}]}})),
            _=>Err("Unexpected test request".into()),
        };
    }
    #[cfg(windows)]
    let version = {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemTime(time: *mut [u16; 8]);
    }
    let mut dt = [0u16; 8];
    // SYSTEMTIME consists of eight WORD fields.
    unsafe { GetSystemTime(&mut dt) }
    format!("1.{:04}{:02}{:02}.01.00", dt[0], dt[1], dt[3])
    };
    #[cfg(target_os="linux")]
    let version = {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)
            .map_err(|_| "Invalid system clock")?.as_secs() as libc::time_t;
        let mut dt = std::mem::MaybeUninit::uninit();
        // gmtime_r initializes the caller-owned tm on success.
        let dt = unsafe {
            if libc::gmtime_r(&now,dt.as_mut_ptr()).is_null() { return Err("Invalid system clock".into()); }
            dt.assume_init()
        };
        format!("1.{:04}{:02}{:02}.01.00",dt.tm_year+1900,dt.tm_mon+1,dt.tm_mday)
    };
    body["context"] =
        json!({"client":{"clientName":"WEB_REMIX","clientVersion":version,"hl":"en"},"user":{}});
    let rating=endpoint.starts_with("like/");
    let checking_likes=endpoint=="browse" && body["browseId"]=="VLLM" && body.get("continuation").is_none();
    let client=if rating {
        format!("X-YouTube-Client-Name: 67\nX-YouTube-Client-Version: {version}\nReferer: {ORIGIN}/\n")
    }else{String::new()};
    let mut child = cmd("curl.exe")
        .args([
            "-q",
            "-sS",
            "--include",
            "--suppress-connect-headers",
            "--max-time",
            if rating {"9"} else if required && endpoint=="next" {"4"} else if endpoint=="search" || checking_likes {"6"} else {"20"},
            "--header",
            "@-",
            "--data-binary",
            &body.to_string(),
            &format!("{ORIGIN}/youtubei/v1/{endpoint}?prettyPrint=false"),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let sent = child.stdin.take().unwrap().write_all(
        format!("Content-Type: application/json\nOrigin: {ORIGIN}\nX-Origin: {ORIGIN}\n{client}{auth}")
            .as_bytes(),
    );
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if sent.is_err() || !output.status.success() {
        return Err("Cannot reach YouTube Music".into());
    }
    let mut raw=std::str::from_utf8(&output.stdout).map_err(|_| "Invalid YouTube Music response")?;
    let (response,json)=loop {
        let (head,rest)=raw.split_once("\r\n\r\n").ok_or("Invalid YouTube Music headers")?;
        if rest.starts_with("HTTP/") {raw=rest;} else {break (head,rest)}
    };
    let v: Value=serde_json::from_str(json).map_err(|_| "Invalid YouTube Music response")?;
    if let Some(e) = v["error"]["message"].as_str() {
        return Err(e.chars().take(180).collect());
    }
    if rating && (!v["error"].is_null() || response.split_whitespace().nth(1)!=Some("200")){
        return Err("YouTube Music did not confirm the change".into());
    }
    let logged_out=&v["responseContext"]["mainAppWebResponseContext"]["loggedOut"];
    if required && *logged_out == true {
        return Err("YouTube Music session expired".into());
    }
    if let Some(source)=session.filter(|_| *logged_out==false && response.split_whitespace().nth(1)==Some("200")) {
        *source=rotated(source,response);
    }
    Ok(v)
}
#[derive(Default, Clone)]
pub struct Shelf {
    pub title: String,
    pub items: Vec<Track>,
    pub links: Vec<(String, String)>,
}
#[derive(Default, Clone)]
pub struct Page {
    pub artwork: std::collections::HashMap<String, String>,
    pub tracks: Vec<Track>,
    pub links: Vec<(String, String)>,
    /// Recommendations found in a playlist page. Kept out of `tracks` so they
    /// never look like part of the playlist itself.
    pub suggestions: Vec<Track>,
    /// Home / Explore are rendered as titled shelves instead of a flat list.
    pub shelves: Vec<Shelf>,
    pub lyrics: String,
    continuation: String,
    separate: bool,
    related: bool,
    grouped: bool,
    shelf: Option<usize>,
    /// Set once the playlist's own shelf has been read. Anything else in a
    /// playlist page is a recommendation and must not join the track list.
    main_shelf_seen: bool,
}
fn shelf_title(v: &Value) -> String {
    for path in [
        "/header/musicCarouselShelfBasicHeaderRenderer/title",
        "/header/musicCarouselShelfHeaderRenderer/title",
        "/header/musicCardShelfHeaderBasicRenderer/title",
        "/header/content/title",
        "/header/title",
        "/title",
    ] {
        if let Some(t) = v.pointer(path) {
            let s = text(t);
            if !s.is_empty() {
                return s;
            }
            if let Some(s) = t["simpleText"].as_str() {
                return s.into();
            }
        }
    }
    String::new()
}
fn recommendation_title(title: &str) -> bool {
    let t = title.to_ascii_lowercase();
    [
        "more like", "related", "similar", "you might", "recommended",
        "because you", "other listeners", "suggested", "for you",
    ]
    .iter()
    .any(|k| t.contains(k))
}
fn text(v: &Value) -> String {
    v["runs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r["text"].as_str())
        .collect()
}
fn duration(s: &str) -> Option<u32> {
    if !s.contains(':') {
        return None;
    }
    s.split(':')
        .try_fold(0u32, |a, n| a.checked_mul(60)?.checked_add(n.parse().ok()?))
}
fn col(v: &Value, i: usize) -> &Value {
    &v["flexColumns"][i]["musicResponsiveListItemFlexColumnRenderer"]["text"]
}
impl Page {
    fn item(&mut self, v: &Value) {
        let title = if v["title"].is_object() {
            &v["title"]
        } else {
            col(v, 0)
        };
        let mut name = text(title);
        if name.is_empty() {
            name = title["simpleText"].as_str().unwrap_or_default().into()
        }
        let endpoint = &title["runs"][0]["navigationEndpoint"];
        let browse = v["navigationEndpoint"]["browseEndpoint"]["browseId"]
            .as_str()
            .or(endpoint["browseEndpoint"]["browseId"].as_str());
        if let Some(id) =
            browse.filter(|_| v["playlistItemData"]["videoId"].is_null() && !name.is_empty())
        {
            let dup = match self.shelf {
                Some(i) => self.shelves[i].links.iter().any(|(_, b)| b == id),
                None => self.links.iter().any(|(_, b)| b == id),
            };
            if !dup {
                for field in ["thumbnailRenderer", "thumbnail"] {
                    if let Some(url) = v[field]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]
                        .as_array()
                        .and_then(|a| a.last())
                        .and_then(|x| x["url"].as_str())
                    {
                        self.artwork.insert(id.into(), url.into());
                        break;
                    }
                }
                match self.shelf {
                    Some(i) => self.shelves[i].links.push((name, id.into())),
                    None => self.links.push((name, id.into())),
                }
            }
            return;
        }
        let Some(id) = [
            &v["playlistItemData"]["videoId"],
            &v["overlay"]["musicItemThumbnailOverlayRenderer"]["content"]
                ["musicPlayButtonRenderer"]["playNavigationEndpoint"]["watchEndpoint"]["videoId"],
            &v["videoId"],
            &endpoint["watchEndpoint"]["videoId"],
            &v["navigationEndpoint"]["watchEndpoint"]["videoId"],
        ]
        .into_iter()
        .find_map(Value::as_str) else {
            return;
        };
        let mut artist = String::new();
        let mut channel = String::new();
        let mut len = 0;
        for field in [
            col(v, 1),
            col(v, 2),
            &v["subtitle"],
            &v["longBylineText"],
            &v["lengthText"],
            &v["fixedColumns"][0]["musicResponsiveListItemFixedColumnRenderer"]["text"],
        ] {
            for run in field["runs"].as_array().into_iter().flatten() {
                let s = run["text"].as_str().unwrap_or_default();
                if let Some(n) = duration(s) {
                    len = n;
                    continue;
                }
                if let Some(b) = run["navigationEndpoint"]["browseEndpoint"]["browseId"]
                    .as_str()
                    .filter(|b| b.starts_with("UC"))
                {
                    if channel.is_empty() {
                        channel = b.into();
                        artist = s.into()
                    } else {
                        artist.push_str(", ");
                        artist.push_str(s)
                    }
                } else if artist.is_empty() && !["Song", "Video", " • ", ""].contains(&s) {
                    artist = s.into()
                }
            }
        }
        let track = Track {
            title: if name.is_empty() {
                format!("Video ID {id}")
            } else {
                name
            },
            artist,
            channel,
            url: format!("{VIDEO}{id}"),
            len: len as f32,
            set_video: v["playlistItemData"]["playlistSetVideoId"]
                .as_str()
                .unwrap_or_default()
                .into(),
        };
        if let Some(url)=v["thumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]
            .as_array().and_then(|items|items.last()).and_then(|item|item["url"].as_str()) {
            self.artwork.insert(track.url.clone(),url.into());
        }
        match self.shelf {
            Some(i) => self.shelves[i].items.push(track),
            None if self.related => self.suggestions.push(track),
            None => self.tracks.push(track),
        }
    }
    fn visit(&mut self, v: &Value) {
        match v {
            Value::Array(a) => {
                for item in a {
                    self.visit(item)
                }
            }
            Value::Object(m) => {
                for (k, x) in m {
                    match k.as_str() {
                        "musicResponsiveListItemRenderer"
                        | "musicTwoRowItemRenderer"
                        | "playlistPanelVideoRenderer" => self.item(x),
                        "continuationItemRenderer" => {
                            if let Some(token) = x
                                .pointer("/continuationEndpoint/continuationCommand/token")
                                .and_then(Value::as_str)
                            {
                                self.continuation = token.into()
                            }
                        }
                        "nextContinuationData" => {
                            self.continuation =
                                x["continuation"].as_str().unwrap_or_default().into()
                        }
                        "musicDescriptionShelfRenderer" => self.lyrics = text(&x["description"]),
                        "musicPlaylistShelfRenderer" => {
                            // The first playlist shelf holds the real tracks.
                            // Any later shelf on a playlist page is a
                            // recommendation carousel, not part of it.
                            let related = self.separate
                                && self.shelf.is_none()
                                && (self.main_shelf_seen
                                    || recommendation_title(&shelf_title(x)));
                            if !related {
                                self.main_shelf_seen = true
                            }
                            let prev = self.related;
                            self.related |= related;
                            self.visit(x);
                            self.related = prev;
                        }
                        "musicShelfRenderer" if self.grouped && self.shelf.is_none() => {
                            let name=shelf_title(x);
                            self.shelf=Some(self.shelves.len());
                            self.shelves.push(Shelf {
                                title: if name.is_empty() {"Songs".into()} else {name},
                                ..Default::default()
                            });
                            self.visit(x);
                            self.shelf=None;
                        }
                        "musicShelfRenderer" | "musicShelfContinuation"
                        | "musicCarouselShelfContinuation" => {
                            // Shelves after the playlist's own shelf are
                            // recommendations ("More like this", "Related").
                            let related = self.separate
                                && self.shelf.is_none()
                                && (self.main_shelf_seen
                                    || recommendation_title(&shelf_title(x)));
                            let prev = self.related;
                            self.related |= related;
                            self.visit(x);
                            self.related = prev;
                        }
                        "musicCarouselShelfRenderer" | "musicCardShelfRenderer" => {
                            if self.grouped {
                                self.shelves.push(Shelf {
                                    title: shelf_title(x),
                                    ..Default::default()
                                });
                                let i = self.shelves.len() - 1;
                                let prev = self.shelf;
                                self.shelf = Some(i);
                                self.visit(x);
                                self.shelf = prev;
                            } else if self.separate {
                                // A "more like this" carousel on a playlist
                                // page: songs go to suggestions, never into
                                // the playlist track list.
                                let prev = self.related;
                                self.related = true;
                                self.visit(x);
                                self.related = prev;
                            } else {
                                self.visit(x)
                            }
                        }
                        "contents"
                        | "onResponseReceivedActions"
                        | "onResponseReceivedEndpoints"
                        | "appendContinuationItemsAction"
                        | "continuationItems"
                        | "content"
                        | "tabs"
                        | "tabRenderer"
                        | "singleColumnBrowseResultsRenderer"
                        | "twoColumnBrowseResultsRenderer"
                        | "secondaryContents"
                        | "sectionListRenderer"
                        | "itemSectionRenderer"
                        | "gridRenderer"
                        | "items"
                        | "continuations"
                        | "continuationContents"
                        | "musicPlaylistShelfContinuation"
                        | "sectionListContinuation"
                        | "gridContinuation"
                        | "singleColumnMusicWatchNextResultsRenderer"
                        | "tabbedRenderer"
                        | "watchNextTabbedResultsRenderer"
                        | "musicQueueRenderer"
                        | "playlistPanelRenderer"
                        | "tabbedSearchResultsRenderer" => self.visit(x),
                        _ => (),
                    }
                }
            }
            _ => (),
        }
    }
}
pub fn browse(id: &str) -> Result<Page> {
    browse_pages(id, &|_| true)
}
pub fn search_all(query:&str,publish:impl FnOnce(Page)->bool)->Result<Page>{
    let direct=query.starts_with("https://") || query.starts_with("http://");
    if !direct {
        // A single Music response contains songs, videos and artist links.
        // Avoid launching a Python interpreter for ordinary searches.
        if let Ok(v)=post("search",json!({"query":query}),false){
            let mut page=Page::default();
            page.visit(&v);
            let mut seen=std::collections::HashSet::new();
            page.tracks.retain(|t|t.url.starts_with(VIDEO) && seen.insert(t.url.clone()));
            page.links.retain(|(_,id)|id.starts_with("UC"));
            if !page.tracks.is_empty(){
                if page.tracks.len()<30 && publish(page.clone()){
                    if let Ok(more)=browse(&format!("songs:{query}")){
                        page.artwork.extend(more.artwork);
                        page.tracks.extend(more.tracks.into_iter().filter(|t|seen.insert(t.url.clone())).take(30-page.tracks.len()));
                    }
                }
                return Ok(page)
            }
        }
    }
    let term=if direct{query.to_owned()}else{format!("ytsearch30:{query}")};
    let s=extract(&["--flat-playlist","-j"],&term)?;
    let mut page=channel_results(&s);
    page.tracks=parse(&s);
    Ok(page)
}
// The lyrics tab is not always the second tab and its browseId is not always
// on the same path. Find it by the tab title (and by the MPLY* id), with the
// old fixed position as a last resort.
fn lyrics_browse_id(v: &Value) -> Option<&str> {
    let tabs = v
        .pointer(
            "/contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/\
             watchNextTabbedResultsRenderer/tabs",
        )
        .and_then(Value::as_array)?;
    let named = tabs.iter().find_map(|tab| {
        let r = &tab["tabRenderer"];
        let id = r["endpoint"]["browseEndpoint"]["browseId"].as_str()?;
        let title = r["title"].as_str().unwrap_or_default();
        (title.eq_ignore_ascii_case("Lyrics") || id.starts_with("MPLY")).then_some(id)
    });
    named.or_else(|| {
        tabs.get(1)
            .and_then(|t| t["tabRenderer"]["endpoint"]["browseEndpoint"]["browseId"].as_str())
    })
}
pub fn browse_pages(id: &str, publish: &dyn Fn(&Page) -> bool) -> Result<Page> {
    let required = matches!(id, "VLLM" | "FEmusic_liked_playlists" | "FEmusic_home")
        || (id.starts_with("VL") && signed_in_playback());
    if let Some(query)=id.strip_prefix("channels:") {
        let mut url=url::Url::parse("https://www.youtube.com/results").unwrap();
        url.query_pairs_mut().append_pair("search_query",query).append_pair("sp","EgIQAg==");
        let raw=extract(&["--flat-playlist","--playlist-end","30","-j"],url.as_str())?;
        let page=channel_results(&raw);
        if page.links.is_empty() {return Err("No matching channels".into());}
        return Ok(page);
    }
    let mut page = Page::default();
    page.separate = id.starts_with("VL");
    page.grouped = matches!(id, "FEmusic_home" | "FEmusic_explore");

    // Lyrics use a two-step lookup: watch-next points at a browseId which
    // holds the description shelf. Both responses must be read.
    if let Some(video) = id.strip_prefix("lyrics:") {
        let mut v = post("next", json!({"videoId":video}), false)?;
        page.visit(&v);
        if page.lyrics.is_empty() {
            let key = lyrics_browse_id(&v)
                .ok_or("Lyrics unavailable")?
                .to_owned();
            v = post("browse", json!({"browseId":key}), false)?;
            let mut second = Page::default();
            second.visit(&v);
            page.lyrics = second.lyrics;
        }
        if page.lyrics.is_empty() {
            page.lyrics = subtitle_lyrics(video).ok_or("Lyrics unavailable")?;
        }
        return Ok(page);
    }

    let v = if let Some(rest) = id.strip_prefix("radio:") {
        let mut parts = rest.splitn(2, "::");
        let video = parts.next().unwrap_or_default();
        let artist = parts.next().unwrap_or_default().trim();
        let mix = post(
            "next",
            json!({"videoId":video,"playlistId":format!("RDAMVM{video}"),"isAudioOnly":true}),
            false,
        )?;
        // YouTube's own radio is a small, fixed pool. Combining it with
        // several related searches (rotating a mood word) gives a different,
        // much wider set each time the radio is started.
        if artist.is_empty() {
            mix
        } else {
            const MOODS: [&str; 8] = ["chill", "live", "remix", "acoustic", "new", "classic", "energy", "mellow"];
            let pick = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|d| d.subsec_nanos() as usize)
                .unwrap_or(0)
                % MOODS.len();
            let mut rows = vec![mix];
            for query in [
                format!("{artist} songs"),
                format!("{artist} {}", MOODS[pick]),
                format!("similar to {artist}"),
            ] {
                if let Ok(more) = post(
                    "search",
                    json!({"query":query,"params":"EgWKAQIIAWoKEAkQChAFEAMQBA%3D%3D"}),
                    false,
                ) {
                    rows.push(more)
                }
            }
            json!(rows)
        }
    } else if let Some((kind,q))=id.split_once(':').filter(|(kind,_)|matches!(*kind,"albums"|"playlists")) {
        let params=if kind=="albums" {"EgWKAQIYAWoKEAkQChAFEAMQBA%3D%3D"} else {"EgWKAQIoAWoKEAkQChAFEAMQBA%3D%3D"};
        let response=post("search",json!({"query":q,"params":params}),false)?;
        page.visit(&response);
        let prefix=if kind=="albums" {"MPRE"} else {"VL"};
        page.links.retain(|(_,key)|key.starts_with(prefix));
        page.tracks.clear();
        if page.links.is_empty() {return Err(format!("No matching {kind}"));}
        return Ok(page);
    } else if let Some(q) = id.strip_prefix("songs:") {
        post(
            "search",
            json!({"query":q,"params":"EgWKAQIIAWoKEAkQChAFEAMQBA%3D%3D"}),
            false,
        )?
    } else {
        post("browse", json!({"browseId":id}), required)?
    };
    page.visit(&v);
    if id.starts_with("radio:") || id.starts_with("songs:") {
        // Search/mix responses have continuations meant for other endpoints.
        page.continuation.clear();
    }
    let mut seen = std::collections::HashSet::new();
    loop {
        if page.continuation.is_empty() || !seen.insert(page.continuation.clone()) {
            break;
        }
        if (id.starts_with("VL") || id == "FEmusic_liked_playlists") && !publish(&page) {
            return Err("Cancelled".into());
        }
        let token = std::mem::take(&mut page.continuation);
        let v = match post("browse", json!({"continuation":token}), required) {
            Ok(v)=>v,
            Err(error) if id=="VLLM"=>return Err(error),
            Err(_)=>break,
        };
        page.visit(&v);
    }
    if id=="VLLM" && page.main_shelf_seen && page.tracks.is_empty() {
        return Ok(page);
    }
    if page.tracks.is_empty()
        && page.links.is_empty()
        && page.suggestions.is_empty()
        && page.shelves.is_empty()
    {
        return Err("No items returned. Check your YouTube Music session.".into());
    }
    Ok(page)
}

/// Last resort when YouTube Music has no lyrics tab: clean the auto captions.
pub fn subtitle_lyrics(video: &str) -> Option<String> {
    let safe: String = video
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let dir = theme::root().join("cache").join("subs");
    let _ = std::fs::create_dir_all(&dir);
    let base = dir.join(format!("{safe}.%(ext)s"));
    let url = format!("{VIDEO}{video}");
    cmd("yt-dlp")
        .args([
            "--ignore-config", "--no-warnings", "--skip-download",
            "--write-auto-subs", "--write-subs", "--sub-langs", "es,en",
            "--sub-format", "vtt", "-o", &base.to_string_lossy(),
        ])
        .arg("--")
        .arg(&url)
        .output()
        .ok()?;
    let mut text = String::new();
    for entry in std::fs::read_dir(&dir).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(&safe) || !name.ends_with(".vtt") {
            continue;
        }
        let raw = String::from_utf8_lossy(&std::fs::read(entry.path()).ok()?).into_owned();
        let mut previous = String::new();
        let mut stamp=None;
        for line in raw.lines() {
            let line = line.trim();
            if let Some((start,_))=line.split_once(" --> "){stamp=Some(start.trim());continue}
            if stamp.is_none() || line.is_empty() || line.starts_with("WEBVTT") || line.contains("-->") {
                continue;
            }
            let mut clean = String::new();
            let mut tag = false;
            for c in line.chars() {
                if c == '<' {
                    tag = true
                } else if c == '>' {
                    tag = false
                } else if !tag {
                    clean.push(c)
                }
            }
            let clean = clean.trim();
            if clean.is_empty() || clean == previous {
                continue;
            }
            if !text.is_empty() {
                text.push('\n')
            }
            text.push_str(&format!("[{}]",stamp.unwrap_or_default()));
            text.push_str(clean);
            previous = clean.to_owned();
        }
        break;
    }
    (!text.is_empty()).then_some(text)
}
fn like_params<'a>(v:&'a Value,id:&str)->Option<&'a str>{
    let e=&v["likeEndpoint"];
    if e["status"]=="LIKE" && e["target"]["videoId"]==id {
        return e["likeParams"].as_str().or_else(||e["params"].as_str()).filter(|p|!p.is_empty());
    }
    match v {
        Value::Object(o)=>o.values().find_map(|x|like_params(x,id)),
        Value::Array(a)=>a.iter().find_map(|x|like_params(x,id)),
        _=>None,
    }
}
fn song_liked(v:&Value,id:&str)->Option<bool>{
    // The current player associates the rating with an entity key instead
    // of repeating videoId. Only trust the action bar of the requested video.
    if v["currentVideoEndpoint"]["watchEndpoint"]["videoId"]==id {
        let buttons=v.pointer("/playerOverlays/playerOverlayRenderer/videoActionBar/videoActionBarViewModel/buttons");
        for button in buttons.and_then(Value::as_array).into_iter().flatten(){
            let Some(model)=button.pointer("/buttonViewModel/segmentedLikeDislikeButtonViewModel/likeButtonViewModel/likeButtonViewModel") else {continue};
            let Some(key)=model["likeStatusEntityKey"].as_str().filter(|k|!k.is_empty()) else {continue};
            let mutations=v.pointer("/frameworkUpdates/entityBatchUpdate/mutations").and_then(Value::as_array);
            let entity=mutations.into_iter().flatten().rev().map(|m|&m["payload"]["likeStatusEntity"])
                .find(|e|e["key"]==key).unwrap_or(&model["likeStatusEntity"]);
            if entity["key"]==key {
                match entity["likeStatus"].as_str(){
                    Some("LIKE"|"LIKE_STATUS_LIKE")=>return Some(true),
                    Some("INDIFFERENT"|"LIKE_STATUS_INDIFFERENT")=>return Some(false),
                    _=>(),
                }
            }
        }
    }
    for key in ["likeStatusEntity","likeButtonRenderer","musicLikeButtonRenderer"] {
        let item=&v[key];
        if item["videoId"]==id || item["target"]["videoId"]==id {
            match item["likeStatus"].as_str() {
                Some("LIKE"|"LIKE_STATUS_LIKE")=>return Some(true),
                Some("DISLIKE"|"INDIFFERENT"|"LIKE_STATUS_DISLIKE"|"LIKE_STATUS_INDIFFERENT")=>return Some(false),
                _=>(),
            }
        }
    }
    match v {
        Value::Object(o)=>o.values().find_map(|x|song_liked(x,id)),
        Value::Array(a)=>a.iter().find_map(|x|song_liked(x,id)),
        _=>None,
    }
}
fn library_contains(id:&str,request:&mut impl FnMut(&str,Value)->Result<Value>)->Result<bool>{
    let first=request("browse",json!({"browseId":"VLLM"}))?;
    let unknown="Could not verify this song in Liked songs";
    if liked_row(&first,id).ok_or(unknown)? {return Ok(true)}
    let mut page=Page{separate:true,..Default::default()};
    page.visit(&first);
    let mut seen=std::collections::HashSet::new();
    while !page.continuation.is_empty(){
        let token=std::mem::take(&mut page.continuation);
        if !seen.insert(token.clone()){return Err(unknown.into())}
        let more=request("browse",json!({"continuation":token}))?;
        let before=page.tracks.len();
        page.visit(&more);
        if page.tracks.len()==before{return Err(unknown.into())}
        if page.tracks[before..].iter().any(|t|t.url.strip_prefix(VIDEO)==Some(id)){return Ok(true)}
    }
    Ok(page.tracks.iter().any(|t|t.url.strip_prefix(VIDEO)==Some(id)))
}
fn save_like(id:&str,mut request:impl FnMut(&str,Value)->Result<Value>)->Result<String>{
    let mut body=json!({"target":{"videoId":id}});
    // The button exposes its token as params, but the write field is likeParams.
    if let Ok(next)=request("next",json!({"videoId":id,"isAudioOnly":true})) {
        if let Some(params)=like_params(&next,id){body["likeParams"]=json!(params);}
        // A video can already be rated LIKE yet be absent from Liked Music.
        // Never reset an existing rating based on a partial or failed read.
        if song_liked(&next,id)==Some(true) {
            if library_contains(id,&mut request)? {return Ok("YouTube Music updated".into())}
            let removed=request("like/removelike",json!({"target":{"videoId":id}}));
            if removed.is_ok(){
                for delay in [0,500,1000,1500,2000,2500,3000] {
                    if delay>0{std::thread::sleep(Duration::from_millis(delay))}
                    if let Ok(state)=request("next",json!({"videoId":id,"isAudioOnly":true})){
                        if song_liked(&state,id)==Some(false){
                            if let Some(params)=like_params(&state,id){body["likeParams"]=json!(params)}
                            break
                        }
                    }
                }
            }
            // Always restore the requested rating, including on an ambiguous timeout.
        }
    }
    let response=request("like/like",body)?;
    let rejected="YouTube Music did not confirm the change";
    if !response["error"].is_null() || response["status"].as_str().is_some_and(|s|s!="STATUS_SUCCEEDED"){
        return Err(rejected.into());
    }
    if song_liked(&response,id)==Some(false){return Err(rejected.into())}
    // A successful rating response alone does not establish playlist membership.
    verify_rating(id,true,false,||{
        let list=request("browse",json!({"browseId":"VLLM"}))?;
        liked_row(&list,id).ok_or_else(||"Could not verify this song in Liked songs".to_owned())
    },||unreachable!(),std::thread::sleep)
}
fn liked_row(v:&Value,id:&str)->Option<bool>{
    if let Some(shelf)=v.get("musicPlaylistShelfRenderer"){
        if recommendation_title(&shelf_title(shelf)){return None}
        let rows=shelf["contents"].as_array()?;
        return Some(rows.iter().any(|row|
            row["musicResponsiveListItemRenderer"]["playlistItemData"]["videoId"]==id));
    }
    match v{
        Value::Array(a)=>a.iter().find_map(|x|liked_row(x,id)),
        Value::Object(o)=>o.values().find_map(|x|liked_row(x,id)),
        _=>None,
    }
}
fn verify_rating(id:&str,on:bool,previously_visible:bool,mut first_page:impl FnMut()->Result<bool>,
    next:impl Fn()->Result<Value>,pause:impl Fn(Duration))->Result<String>{
    let mut confirmed=false;
    for delay in [0,550,950,1300,1600,2000,2400,2800] {
        if delay!=0 {pause(Duration::from_millis(delay));}
        let present=first_page();
        if on {
            let found=present?;
            if found && confirmed{return Ok("YouTube Music updated".into())}
            confirmed=found;
            continue;
        }
        if matches!(present,Ok(false)) && previously_visible {return Ok("YouTube Music updated".into())}
        if let Ok(response)=next(){
            if song_liked(&response,id)==Some(on) || !on && neutral_button(&response,id){
                return Ok("YouTube Music updated".into())
            }
        }else if let Err(e)=present{
            return Err(e);
        }
    }
    Err("YouTube Music did not confirm the change".into())
}
fn neutral_button(v:&Value,id:&str)->bool{
    let bar=&v["likeButtonRenderer"];
    if bar["likeStatus"]=="INDIFFERENT" && bar["serviceEndpoints"].as_array().is_some_and(|a|
        a.iter().any(|e|e["likeEndpoint"]["target"]["videoId"]==id)){return true}
    match v{
        Value::Array(a)=>a.iter().any(|x|neutral_button(x,id)),
        Value::Object(o)=>o.values().any(|x|neutral_button(x,id)),
        _=>false,
    }
}
pub fn change(action: &str, id: &str) -> Result<String> {
    if action=="Remove rating" {
        let list=||liked_row(&post("browse",json!({"browseId":"VLLM"}),true)?,id)
            .ok_or_else(||"Could not verify this song in Liked songs".to_owned());
        let visible=list()?;
        let response=post("like/removelike",json!({"target":{"videoId":id}}),true)?;
        if response["status"].as_str().is_some_and(|s|s!="STATUS_SUCCEEDED"){
            return Err("YouTube Music did not confirm the change".into());
        }
        return verify_rating(id,false,visible,list,||post("next",json!({"videoId":id,"isAudioOnly":true}),true),std::thread::sleep);
    }
    if action=="Like" {
        // Keep a repair bound to the account that started it, even on sign-out.
        let mut session=CURRENT.lock().unwrap().clone().ok_or("Connect a Google account first")?;
        return save_like(id,|endpoint,body|post_as(endpoint,body,true,Some(&mut session)));
    }
    let v = if let Some(title) = action.strip_prefix("new:") {
        let mut body = json!({"title":title,"privacyStatus":"PRIVATE"});
        if !id.is_empty() {
            body["videoIds"] = json!([id])
        }
        let r = post("playlist/create", body, true)?;
        if r["playlistId"].is_string() {
            return Ok("Playlist created".into());
        }
        r
    } else if let Some(list) = action.strip_prefix("add:") {
        post(
            "browse/edit_playlist",
            json!({"playlistId":list.trim_start_matches("VL"),"actions":[{"action":"ACTION_ADD_VIDEO","addedVideoId":id}]}),
            true,
        )?
    } else if let Some(rest) = action.strip_prefix("remove:") {
        let mut parts = rest.splitn(2, ':');
        let list = parts.next().unwrap_or_default();
        let set_video = parts.next().unwrap_or_default();
        post(
            "browse/edit_playlist",
            json!({
                "playlistId":list.trim_start_matches("VL"),
                "actions":[{"action":"ACTION_REMOVE_VIDEO","setVideoId":set_video,"removedVideoId":id}]
            }),
            true,
        )?
    } else {
        let endpoint = match action {
            "Dislike" => "like/dislike",
            _ => return Err("Unknown rating".into()),
        };
        post(endpoint, json!({"target":{"videoId":id}}), true)?
    };
    if v["status"] == "STATUS_SUCCEEDED" || v["actions"].is_array() && v["status"].is_null() {
        Ok("YouTube Music updated".into())
    } else {
        Err("YouTube Music did not confirm the change".into())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repair_only_when_rating_is_missing_from_complete_list(){
        for scenario in ["missing","later","failed"]{
            let mut writes=vec![];
            let row=json!({"musicResponsiveListItemRenderer":{"playlistItemData":{"videoId":"song"},
                "flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Song"}]}}}]}});
            let result=save_like("song",|endpoint,body|Ok(match endpoint{
                "next"=>json!({"likeButtonRenderer":{"target":{"videoId":"song"},
                    "likeStatus":if writes.is_empty(){"LIKE"}else{"INDIFFERENT"}}}),
                "browse" if body["continuation"]=="more"=>{
                    if scenario=="failed"{return Err("Offline".into())}
                    json!({"continuationItems":[row]})
                }
                "browse" if !writes.is_empty()=>json!({"musicPlaylistShelfRenderer":{"contents":[row]}}),
                "browse" if scenario=="missing"=>json!({"musicPlaylistShelfRenderer":{"contents":[]}}),
                "browse"=>json!({"musicPlaylistShelfRenderer":{"contents":[],"continuations":[{"nextContinuationData":{"continuation":"more"}}]}}),
                "like/removelike"|"like/like"=>{writes.push(endpoint.to_owned());json!({})},
                _=>panic!()
            }));
            assert_eq!(result.is_err(),scenario=="failed");
            if scenario=="missing"{assert_eq!(writes,["like/removelike","like/like"])}
            else{assert!(writes.is_empty())}
        }
    }
    #[test]
    fn search_item_sections_include_tracks(){
        let row=json!({"musicResponsiveListItemRenderer":{
            "playlistItemData":{"videoId":"track"},
            "flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Result"}]}}}]}});
        let mut page=Page::default();
        page.visit(&json!({"contents":{"sectionListRenderer":{"contents":[
            {"itemSectionRenderer":{"contents":[row]}}
        ]}}}));
        assert_eq!(page.tracks[0].url,format!("{VIDEO}track"));
    }
    #[test]
    fn delayed_like_is_confirmed_after_four_stale_reads(){
        let mut rows=[false,false,false,false,true,true].into_iter();
        assert!(verify_rating("song",true,false,||Ok(rows.next().unwrap()),||unreachable!(),|_|{}).is_ok());
    }
    #[test]
    fn browser_heart_waits_for_real_membership_change(){
        for on in [true,false] {
            let mut rows=[!on,on,on].into_iter();
            assert!(verify_rating("song",on,!on,||Ok(rows.next().unwrap()),||Ok(json!({})),|_|{}).is_ok());
            assert!(verify_rating("song",on,!on,||Ok(!on),||Ok(json!({})),|_|{}).is_err());
        }
        assert!(verify_rating("song",false,false,||Ok(false),||Ok(json!({})),|_|{}).is_err());
    }
    #[test]
    fn rating_outside_first_page_matches_only_current_player_entity(){
        let model=json!({"likeStatusEntityKey":"own","likeStatusEntity":{"key":"own","likeStatus":"INDIFFERENT"}});
        let button=json!({"buttonViewModel":{"segmentedLikeDislikeButtonViewModel":{"likeButtonViewModel":{"likeButtonViewModel":model}}}});
        let v=json!({"currentVideoEndpoint":{"watchEndpoint":{"videoId":"song"}},
            "playerOverlays":{"playerOverlayRenderer":{"videoActionBar":{"videoActionBarViewModel":{"buttons":[button]}}}},
            "frameworkUpdates":{"entityBatchUpdate":{"mutations":[
                {"payload":{"likeStatusEntity":{"key":"other","likeStatus":"INDIFFERENT"}}},
                {"payload":{"likeStatusEntity":{"key":"own","likeStatus":"LIKE"}}}
            ]}}});
        assert_eq!(song_liked(&v,"other"),None);
        assert_eq!(song_liked(&v,"song"),Some(true));
        assert!(verify_rating("song",true,false,||Ok(false),||Ok(v.clone()),|_|{}).is_err());
        let mut rows=[true,false,false,false].into_iter().cycle();
        assert!(verify_rating("song",true,false,||Ok(rows.next().unwrap()),||panic!(),|_|{}).is_err());
        let shelf=|id:&str|json!({"musicPlaylistShelfRenderer":{"contents":[
            {"musicResponsiveListItemRenderer":{"playlistItemData":{"videoId":id}}}
        ]}});
        assert_eq!(liked_row(&json!([shelf("other"),shelf("song")]),"song"),Some(false));
        assert_eq!(liked_row(&shelf("song"),"song"),Some(true));
    }
    #[test]
    fn like_checks_library_even_after_write_confirmation(){
        let mut reads=0;
        let result=save_like("song",|endpoint,body|{
            if endpoint=="browse" {
                assert_eq!(body["browseId"],"VLLM");
                reads+=1;
                return Ok(json!({"musicPlaylistShelfRenderer":{"contents":[
                    {"musicResponsiveListItemRenderer":{"playlistItemData":{"videoId":"song"}}}
                ]}}));
            }
            if endpoint=="next" {return Ok(json!([
                {"likeEndpoint":{"status":"LIKE","target":{"videoId":"other"},"params":"wrong"}},
                {"likeEndpoint":{"status":"LIKE","target":{"videoId":"song"},"params":"right"}}]));}
            assert_eq!(endpoint,"like/like");
            assert_eq!(body["target"]["videoId"],"song");
            assert_eq!(body["likeParams"],"right");
            assert!(body.get("params").is_none());
            Ok(json!({"frameworkUpdates":{"entityBatchUpdate":{"mutations":[
                {"payload":{"likeStatusEntity":{"videoId":"song","likeStatus":"LIKE_STATUS_LIKE"}}}
            ]}}}))
        });
        assert!(result.is_ok());
        assert_eq!(reads,2);
        assert!(save_like("song",|_,_|Ok(json!({"status":"STATUS_SUCCEEDED"}))).is_err());
        assert!(save_like("song",|_,_|Ok(json!({"status":"STATUS_FAILED"}))).is_err());
        assert!(save_like("song",|_,_|Ok(json!({"likeButtonRenderer":{"target":{"videoId":"other"},"likeStatus":"LIKE"}}))).is_err());
    }
    #[test]
    fn ambiguous_like_checks_remote_song_without_repeating_write(){
        let mut writes=0;
        let result=save_like("song",|endpoint,_|Ok(match endpoint {
            "like/like"=>{
                writes+=1;
                json!({"actions":[]})
            }
            "browse"=>json!({"musicPlaylistShelfRenderer":{"contents":[
                {"musicResponsiveListItemRenderer":{"playlistItemData":{"videoId":"song"},
                "flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Song"}]}}}]}}
            ]}}),
            _=>json!({})
        }));
        assert!(result.is_ok());
        assert_eq!(writes,1);
        assert!(save_like("song",|_,_|Ok(json!({"actions":[]}))).is_err());
    }
    #[test]
    fn playlist_rows() {
        let mut page = Page::default();
        let row = json!({"musicResponsiveListItemRenderer":{
"playlistItemData":{"videoId":"demo"},
"flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Test"}]}}},{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Artist","navigationEndpoint":{"browseEndpoint":{"browseId":"UC123"}}}]}}}],
"fixedColumns":[{"musicResponsiveListItemFixedColumnRenderer":{"text":{"runs":[{"text":"1:05:06"}]}}}]}});
        page.visit(&json!({"contents":{"twoColumnBrowseResultsRenderer":{"secondaryContents":{"sectionListRenderer":{"contents":[{"musicPlaylistShelfRenderer":{"contents":[row.clone(),row]}}]}}}}}));
        assert_eq!(page.tracks.len(), 2);
        assert_eq!(page.tracks[0].channel, "UC123");
        assert_eq!(page.tracks[0].len, 3906.);
    }
    #[test]
    fn playlist_recommendations_stay_separate() {
        let mut p = Page::default();
        p.separate = true;
        let row = |id: &str| json!({"musicResponsiveListItemRenderer":{
            "playlistItemData":{"videoId":id},
            "flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":id}]}}}]}});
        let shelf = |items: Value| json!({"musicPlaylistShelfRenderer":{"contents":items}});
        p.visit(&json!({"contents":{ "twoColumnBrowseResultsRenderer":{
            "secondaryContents":{"sectionListRenderer":{"contents":[
                shelf(json!([row("real")])),
                shelf(json!([row("related")]))
            ]}}}}}));
        assert_eq!(p.tracks.len(), 1);
        assert_eq!(p.tracks[0].url, format!("{VIDEO}real"));
        assert_eq!(p.suggestions.len(), 1);
        assert_eq!(p.suggestions[0].url, format!("{VIDEO}related"));
    }
    #[test]
    fn music_shelf_recommendations_stay_separate() {
        let mut p = Page::default();
        p.separate = true;
        let row = |id: &str| json!({"musicResponsiveListItemRenderer":{
            "playlistItemData":{"videoId":id},
            "flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":id}]}}}]}});
        p.visit(&json!({"contents":{"twoColumnBrowseResultsRenderer":{
            "secondaryContents":{"sectionListRenderer":{"contents":[
                {"musicPlaylistShelfRenderer":{"contents":[row("real")]}},
                {"musicShelfRenderer":{"contents":[row("suggested")]}}
            ]}}}}}));
        assert_eq!(p.tracks.len(), 1);
        assert_eq!(p.suggestions.len(), 1);
        assert_eq!(p.suggestions[0].url, format!("{VIDEO}suggested"));
    }
    #[test]
    fn library() {
        let mut p = Page::default();
        let item = json!({"musicTwoRowItemRenderer":{"thumbnailRenderer":{"musicThumbnailRenderer":{"thumbnail":{"thumbnails":[{"url":"https://i.ytimg.com/test.jpg"}]}}},"title":{"runs":[{"text":"Mix"}]},"navigationEndpoint":{"browseEndpoint":{"browseId":"VLPLexample"}}}});
        p.visit(&json!({"gridRenderer":{"items":[item.clone(),item],"continuations":[{"nextContinuationData":{"continuation":"page2"}}]}}));
        assert_eq!(p.links.len(), 1);
        assert_eq!(p.links[0].1, "VLPLexample");
        assert_eq!(p.artwork["VLPLexample"], "https://i.ytimg.com/test.jpg");
        assert_eq!(p.continuation, "page2");
    }
    #[test]
    fn radio() {
        let mut p = Page::default();
        p.visit(&json!({"playlistPanelRenderer":{"contents":[{"playlistPanelVideoRenderer":{"videoId":"xyz","title":{"runs":[{"text":"Track"}]},"lengthText":{"runs":[{"text":"4:10"}]}}}]}}));
        assert_eq!(p.tracks[0].len, 250.);
    }
    #[test]
    fn lyrics() {
        let mut p = Page::default();
        p.visit(&json!({"musicDescriptionShelfRenderer":{"description":{"runs":[{"text":"one"},{"text":" two"}]}}}));
        assert_eq!(p.lyrics, "one two");
    }
}
pub fn account(session: &mut Value, saved_name: Option<&str>) -> Result<String> {
    let v = post_as("account/account_menu", json!({}), true, Some(session))?;
    account_name(&v,saved_name)
}
fn account_name(v:&Value,saved_name:Option<&str>)->Result<String>{
    let h=v["actions"].as_array().into_iter().flatten().find_map(|action|
        action.pointer("/openPopupAction/popup/multiPageMenuRenderer/header/activeAccountHeaderRenderer"))
        .unwrap_or(&Value::Null);
    let name = text(&h["accountName"]);
    if name.is_empty() {
        if v["responseContext"]["mainAppWebResponseContext"]["loggedOut"]==false {
            if let Some(saved)=saved_name.filter(|s|!s.is_empty()) {return Ok(saved.to_owned())}
        }
        return Err("No active YouTube Music account".into());
    }
    Ok(name)
}

#[test]
fn session_refresh_preserves_identity_and_ignores_unrelated_headers() {
    let s=json!({"cookie":"SID=old; __Secure-3PSIDTS=first; PREF=abc","x-goog-authuser":"2"});
    let updated=rotated(&s,"HTTP/2 200\r\nset-cookie: __Secure-3PSIDTS=next==; Secure; HttpOnly\r\nSet-Cookie: SID=deleted; Max-Age=0\r\nSet-Cookie: OTHER=other\r\n");
    assert_eq!(updated["cookie"],"SID=old; PREF=abc; __Secure-3PSIDTS=next==");
    assert_eq!(updated["x-goog-authuser"],"2");
}
#[test]
fn account_menu_changes_are_not_session_expiry() {
    let mut v=json!({"responseContext":{"mainAppWebResponseContext":{"loggedOut":false}}});
    assert_eq!(account_name(&v,Some("Saved")).unwrap(),"Saved");
    v["responseContext"]["mainAppWebResponseContext"]["loggedOut"]=true.into();
    assert!(account_name(&v,Some("Saved")).is_err());
    assert!(account_name(&Value::Null,Some("Saved")).is_err());
}
#[test]
fn unlisted_playlist_row() {
    let mut p = Page::default();
    p.visit(&json!({"onResponseReceivedActions":[{"appendContinuationItemsAction":{"continuationItems":[{"musicResponsiveListItemRenderer":{"playlistItemData":{"videoId":"unlisted"}}},{"continuationItemRenderer":{"continuationEndpoint":{"continuationCommand":{"token":"next"}}}}]}}]}));
    assert_eq!(p.tracks[0].url, format!("{VIDEO}unlisted"));
    assert_eq!(p.continuation, "next");
}

// Artist overviews contain previews. Each full shelf has its own browse
// endpoint (sometimes the same browseId with different params) and cursor.
fn shelf_requests(v: &Value, out: &mut Vec<Value>) {
    match v {
        Value::Array(a) => {
            for item in a {
                shelf_requests(item, out)
            }
        }
        Value::Object(m) => {
            for (k, x) in m {
                if matches!(
                    k.as_str(),
                    "musicShelfRenderer" | "musicCarouselShelfRenderer"
                ) {
                    let header = &x["header"]["musicCarouselShelfBasicHeaderRenderer"];
                    let title = text(&x["title"]) + &text(&header["title"]);
                    if !matches!(
                        title.trim().to_ascii_lowercase().as_str(),
                        "songs"
                            | "top songs"
                            | "videos"
                            | "music videos"
                            | "playlists"
                            | "featured playlists"
                            | "community playlists"
                            | "albums"
                            | "singles"
                            | "singles and eps"
                    ) {
                        continue;
                    }
                    let endpoints = [
                        &x["bottomEndpoint"],
                        &x["title"]["runs"][0]["navigationEndpoint"],
                        &header["moreContentButton"]["buttonRenderer"]["navigationEndpoint"],
                        &header["title"]["runs"][0]["navigationEndpoint"],
                    ];
                    for ep in endpoints {
                        let b = &ep["browseEndpoint"];
                        if let Some(id) = b["browseId"].as_str() {
                            let mut body = json!({"browseId":id});
                            if let Some(params) = b["params"].as_str() {
                                body["params"] = json!(params)
                            }
                            if !out.contains(&body) {
                                out.push(body)
                            }
                            break;
                        }
                    }
                } else if matches!(
                    k.as_str(),
                    "tabs"
                        | "contents"
                        | "content"
                        | "tabRenderer"
                        | "singleColumnBrowseResultsRenderer"
                        | "twoColumnBrowseResultsRenderer"
                        | "sectionListRenderer"
                        | "secondaryContents"
                ) {
                    shelf_requests(x, out)
                }
            }
        }
        _ => (),
    }
}
pub fn artist_sections(id: &str, tx: &Sender<Page>) {
    let Ok(overview) = post("browse", json!({"browseId":id}), false) else {
        return;
    };
    let mut jobs = vec![];
    shelf_requests(&overview, &mut jobs);
    let mut seen = std::collections::HashSet::new();
    for request in std::iter::once(None).chain(jobs.into_iter().map(Some)) {
        let mut response = match request {
            None => overview.clone(),
            Some(body) => match post("browse", body, false) {
                Ok(v) => v,
                Err(_) => continue,
            },
        };
        loop {
            let mut part = Page::default();
            part.visit(&response);
            if let Some(url)=response.pointer("/header/musicImmersiveHeaderRenderer/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
                .or_else(||response.pointer("/header/musicVisualHeaderRenderer/foregroundThumbnail/musicThumbnailRenderer/thumbnail/thumbnails"))
                .and_then(Value::as_array).and_then(|v|v.last()).and_then(|v|v["url"].as_str()) {
                part.artwork.insert(id.into(),url.into());
            }
            part.links.retain(|(_,key)|key.starts_with("VL") || key.starts_with("MPRE"));
            let cursor = std::mem::take(&mut part.continuation);
            if tx.send(part).is_err() {
                return;
            }
            if cursor.is_empty() || !seen.insert(cursor.clone()) {
                break;
            }
            let Ok(next) = post("browse", json!({"continuation":cursor}), false) else {
                break;
            };
            response = next;
        }
    }
}
#[test]
fn independent_artist_shelves() {
    let mut requests = vec![];
    for label in ["Songs", "Videos", "Playlists", "Related artists"] {
        shelf_requests(
            &json!({"musicShelfRenderer":{"title":{"runs":[{"text":label}]},"bottomEndpoint":{"browseEndpoint":{"browseId":"artist","params":label}}}}),
            &mut requests,
        );
    }
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[1]["params"], "Videos");
}

pub fn edit_playlist(id: &str, changes: Value) -> Result<String> {
    let mut actions = Vec::new();
    if let Some(name) = changes["title"].as_str() {
        actions.push(json!({"action":"ACTION_SET_PLAYLIST_NAME","playlistName":name}));
    }
    if let Some(text) = changes["description"].as_str() {
        actions.push(json!({"action":"ACTION_SET_PLAYLIST_DESCRIPTION","playlistDescription":text}));
    }
    if let Some(level) = changes["privacyStatus"].as_str() {
        actions.push(json!({"action":"ACTION_SET_PLAYLIST_PRIVACY","playlistPrivacy":level.to_uppercase()}));
    }
    let v = post("browse/edit_playlist", json!({"playlistId":id,"actions":actions}), true)?;
    if v["status"] == "STATUS_SUCCEEDED" {
        Ok("YouTube playlist updated".into())
    } else {
        Err("YouTube did not confirm the edit. Check playlist ownership.".into())
    }
}

fn privacy_from_header(v:&Value) -> Option<String> {
    if let Some(p) = v["musicPlaylistEditHeaderRenderer"]["privacy"].as_str() {
        return Some(p.to_owned());
    }
    match v {
        Value::Object(m)=>m.values().find_map(privacy_from_header),
        Value::Array(a)=>a.iter().find_map(privacy_from_header),
        _=>None,
    }
}
pub fn playlist_privacy(id:&str) -> Result<String> {
    let v=post("browse",json!({"browseId":format!("VL{id}")}),true)?;
    privacy_from_header(&v).ok_or_else(||"Privacy unavailable".into())
}
pub fn move_track(id:&str,item:&str,before:Option<&str>) -> Result<String> {
    let mut action=json!({"action":"ACTION_MOVE_VIDEO_BEFORE","setVideoId":item});
    if let Some(next)=before { action["movedSetVideoIdSuccessor"]=json!(next); }
    let v=post("browse/edit_playlist",json!({"playlistId":id,"actions":[action]}),true)?;
    if v["status"]=="STATUS_SUCCEEDED" {Ok("Playlist order saved".into())}
    else {Err("YouTube rejected the move. Check playlist ownership.".into())}
}
#[test]
fn reads_playlist_privacy() {
    assert_eq!(privacy_from_header(&json!({"header":{"editHeader":{"musicPlaylistEditHeaderRenderer":{"privacy":"UNLISTED"}}}})).as_deref(),Some("UNLISTED"));
    assert!(privacy_from_header(&json!({})).is_none());
}

pub fn channel_results(raw:&str)->Page {
    let mut page=Page::default();
    for row in raw.lines().filter_map(|s|serde_json::from_str::<Value>(s).ok()) {
        let Some(id)=row["id"].as_str().filter(|s|playlist::channel_id(s)) else {continue};
        let Some(name)=row["title"].as_str().or(row["channel"].as_str()) else {continue};
        if page.links.iter().any(|(_,key)|key==id) {continue;}
        page.links.push((name.into(),id.into()));
        if let Some(url)=row["thumbnails"].as_array().and_then(|a|a.last()).and_then(|v|v["url"].as_str()) {
            page.artwork.insert(id.into(),url.into());
        }
    }
    page
}
#[test]
fn channel_search_filters_videos() {
    let channel=json!({"id":"UC1234567890123456789012","title":"Channel"});
    let video=json!({"id":"12345678901","title":"Video"});
    assert_eq!(channel_results(&format!("{channel}\n{video}\n{channel}")).links.len(),1);
}
