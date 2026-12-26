use super::*;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use serde_json::json;
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    process::Stdio,
    sync::{Arc, Mutex},
};
use url::{form_urlencoded::Serializer, Url};
#[cfg(windows)]
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
type R<T> = Result<T, String>;
const TOKEN: &str = "https://oauth2.googleapis.com/token";
const API: &str = "https://www.googleapis.com/youtube/v3";
fn path() -> PathBuf { settings::location("google.dat") }
#[cfg(target_os="linux")]
pub use crate::linux::protect;
#[cfg(windows)]
pub fn protect(input: &[u8], encrypt: bool) -> R<Vec<u8>> {
    let mut src = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_ptr() as *mut _,
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    let null = std::ptr::null_mut();
    // DPAPI allocates the output for the current Windows user. Copy before LocalFree.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &mut src,
                std::ptr::null(),
                null,
                std::ptr::null(),
                std::ptr::null(),
                1,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &mut src,
                std::ptr::null_mut(),
                null,
                std::ptr::null(),
                std::ptr::null(),
                1,
                &mut out,
            )
        };
        if ok == 0 {
            return Err("Windows could not access the protected Google session".into());
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(bytes)
    }
}
pub(super) fn random() -> String {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut bytes = [0; 32];
    SystemRandom::new().fill(&mut bytes).unwrap();
    B64.encode(bytes)
}
fn form(pairs: &[(&str, &str)]) -> String {
    Serializer::new(String::new())
        .extend_pairs(pairs.iter().copied())
        .finish()
}
fn send(url: &str, bearer: &str, body: Option<String>) -> R<Value> {
    request(url, bearer, body, None)
}
fn request(url: &str, bearer: &str, body: Option<String>, method: Option<&str>) -> R<Value> {
    let mut c = cmd("curl.exe");
    if let Some(method) = method { c.args(["-X", method]); }
    c.args(["-q", "-sS", "--max-time", "25", "--config", "-", url]);
    let mut config = String::new();
    if !bearer.is_empty() {
        if bearer.contains(['\n', '\r', '"', '\\']) {
            return Err("Invalid access token".into());
        }
        config.push_str(&format!("header = \"Authorization: Bearer {bearer}\"\nheader = \"Content-Type: application/json\"\n"));
    }
    if let Some(data) = body {
        config.push_str(&format!("data-binary = {}\n", json!(data).to_string()))
    }
    let mut proc = c
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let written = proc.stdin.take().unwrap().write_all(config.as_bytes());
    let out = proc.wait_with_output().map_err(|e| e.to_string())?;
    if written.is_err() || !out.status.success() {
        return Err("Cannot reach Google. Check your connection.".into());
    }
    if out.stdout.is_empty() {
        return Ok(Value::Null);
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| "Invalid Google response")?;
    if let Some(code @ ("authorization_pending" | "slow_down")) = v["error"].as_str() {
        return Err(code.into());
    }
    if !v["error"].is_null() {
        return Err(v["error"]["message"]
            .as_str()
            .or(v["error_description"].as_str())
            .or(v["error"].as_str())
            .unwrap_or("Google request failed")
            .chars()
            .take(240)
            .collect());
    }
    Ok(v)
}
fn callback(line: &str, state: &str) -> Option<R<String>> {
    let path = line.strip_prefix("GET ")?.split_whitespace().next()?;
    if !path.starts_with("/?") {
        return None;
    }
    let url = Url::parse(&format!("http://127.0.0.1{path}")).ok()?;
    let param = |key: &str| {
        url.query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
    };
    if param("state")? != state {
        return None;
    }
    Some(param("code").ok_or("Google sign-in cancelled".into()))
}
#[derive(Clone)]
pub struct Session {
    pub(super) credentials: Value,
    access: Arc<Mutex<Option<(String, Instant)>>>,
}
impl Session {
    pub(super) fn new(credentials: Value) -> Self {
        Self {
            credentials,
            access: Default::default(),
        }
    }
    pub fn restore() -> R<Self> {
        let data = fs::read(path()).map_err(|_| "No saved Google session")?;
        let v: Value =
            serde_json::from_slice(&protect(&data, false)?).map_err(|_| "Invalid session")?;
        Ok(Self::new(v))
    }
    pub fn exists() -> bool {
        path().is_file()
    }
    pub fn forget() -> R<()> {
        if Self::exists() {
            fs::remove_file(path()).map_err(|e| e.to_string())?
        }
        Ok(())
    }
    pub fn login(browser: usize, file: String, ctx: Context, cancel: Receiver<()>) -> R<Self> {
        let raw = fs::read(file.trim().trim_matches('"'))
            .map_err(|_| "Select a Google Desktop OAuth client JSON first")?;
        let doc: Value = serde_json::from_slice(&raw).map_err(|_| "Invalid OAuth client file")?;
        let app = &doc["installed"];
        let client = app["client_id"]
            .as_str()
            .filter(|s| s.ends_with(".apps.googleusercontent.com"))
            .ok_or("Choose a Desktop app OAuth client")?;
        let secret = app["client_secret"]
            .as_str()
            .ok_or("Missing Desktop client secret")?;
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let redirect = format!("http://{}/", listener.local_addr().unwrap());
        let state = random();
        let verifier = random();
        let challenge = B64.encode(ring::digest::digest(
            &ring::digest::SHA256,
            verifier.as_bytes(),
        ));
        let params = form(&[
            ("client_id", client),
            ("redirect_uri", &redirect),
            ("response_type", "code"),
            ("scope", "https://www.googleapis.com/auth/youtube.force-ssl"),
            ("access_type", "offline"),
            ("prompt", "select_account consent"),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ]);
        let url=format!("https://accounts.google.com/o/oauth2/v2/auth?{params}");
        #[cfg(target_os="linux")]
        let opened={
            let _=(&ctx,browser);
            let mut child=Command::new("xdg-open").arg(&url)
                .stdout(Stdio::null()).stderr(Stdio::null()).spawn()
                .map_err(|_|"Install xdg-utils to open the sign-in page")?;
            let (tx,rx)=channel();
            std::thread::spawn(move || {let _=tx.send(child.wait().is_ok_and(|s|s.success()));});
            Some(rx)
        };
        #[cfg(windows)]
        let opened={launch(&ctx,browser,url)?;None};
        let code=Self::wait_for_browser(listener,&state,cancel,opened)?;
        let tokens = send(
            TOKEN,
            "",
            Some(form(&[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("client_id", client),
                ("client_secret", secret),
                ("redirect_uri", &redirect),
                ("code_verifier", &verifier),
            ])),
        )?;
        let refresh = tokens["refresh_token"]
            .as_str()
            .ok_or("Google did not provide offline access")?;
        let session =
            Self::new(json!({"client_id":client,"client_secret":secret,"refresh_token":refresh}));
        session.cache(&tokens)?;
        Ok(session)
    }
    fn wait_for_browser(listener:TcpListener,state:&str,cancel:Receiver<()>,opened:Option<Receiver<bool>>)->R<String>{
        let start = Instant::now();
        loop {
            if opened.as_ref().is_some_and(|rx|matches!(rx.try_recv(),Ok(false))) {
                return Err("Could not open your default browser. Check xdg-open.".into());
            }
            if !matches!(cancel.try_recv(), Err(TryRecvError::Empty)) {
                return Err("Sign-in cancelled".into());
            }
            if start.elapsed() > Duration::from_secs(300) {
                return Err("Sign-in timed out".into());
            }
            if let Ok((mut stream, _)) = listener.accept() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut bytes = [0; 8192];
                let mut len = 0;
                while len < bytes.len() {
                    let n = stream.read(&mut bytes[len..]).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    len += n;
                    if bytes[..len].contains(&10) {
                        break;
                    }
                }
                if let Some(result) = callback(&String::from_utf8_lossy(&bytes[..len]), &state) {
                    let _=stream.write_all(b"HTTP/1.1 200 OK\r\nCache-Control: no-store\r\nContent-Type: text/plain; charset=utf-8\r\nConnection: close\r\n\r\n888Player received the Google response. Return to the app to check sign-in.\n888Player ha recibido la respuesta de Google. Vuelve a la aplicacion para comprobar el resultado.");
                    return result;
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    fn cache(&self, tokens: &Value) -> R<String> {
        let token = tokens["access_token"]
            .as_str()
            .ok_or("Reconnect your Google account")?
            .to_owned();
        *self.access.lock().unwrap() = Some((
            token.clone(),
            Instant::now()
                + Duration::from_secs(
                    tokens["expires_in"]
                        .as_u64()
                        .unwrap_or(3600)
                        .saturating_sub(90),
                ),
        ));
        Ok(token)
    }
    fn token(&self) -> R<String> {
        if let Some((token, until)) = &*self.access.lock().unwrap() {
            if *until > Instant::now() {
                return Ok(token.clone());
            }
        }
        let get = |k: &str| self.credentials[k].as_str().unwrap_or_default();
        self.cache(&send(
            TOKEN,
            "",
            Some(form(&[
                ("grant_type", "refresh_token"),
                ("client_id", get("client_id")),
                ("client_secret", get("client_secret")),
                ("refresh_token", get("refresh_token")),
            ])),
        )?)
    }
    fn api(&self, endpoint: &str, body: Option<Value>) -> R<Value> {
        send(
            &format!("{API}/{endpoint}"),
            &self.token()?,
            body.map(|v| v.to_string()),
        )
    }
    pub fn name(&self) -> R<String> {
        let v = self.api("channels?part=snippet&mine=true", None)?;
        v["items"][0]["snippet"]["title"]
            .as_str()
            .map(String::from)
            .ok_or("No YouTube channel found for this account".into())
    }
    pub fn recent_likes(&self) -> R<music::Page> {
        let v = self.api("videos?part=snippet,contentDetails&myRating=like&maxResults=50", None)?;
        let mut page = music::Page::default();
        parse_items(&mut page, &v, "VLLM");
        Ok(page)
    }
    pub fn browse(&self, id: &str, publish: &dyn Fn(&music::Page) -> bool) -> R<music::Page> {
        let route = match id {
            "FEmusic_liked_playlists" => "playlists?part=snippet&mine=true".into(),
            "VLLM" => "videos?part=snippet,contentDetails&myRating=like".into(),
            _ => format!(
                "playlistItems?part=snippet,contentDetails&{}",
                form(&[("playlistId", id.strip_prefix("VL").unwrap_or(id))])
            ),
        };
        let mut page = music::Page::default();
        let mut next = String::new();
        loop {
            let v = self.api(&format!("{route}&maxResults=50{next}"), None)?;
            parse_items(&mut page, &v, id);
            if !publish(&page) {
                return Err("Cancelled".into());
            }
            let Some(token) = v["nextPageToken"].as_str() else {
                break;
            };
            next = format!("&{}", form(&[("pageToken", token)]));
        }
        // Durations are optional. Fetch them after publishing all rows, in bounded batches.
        if id.starts_with("VL") && id != "VLLM" {
            let ids: Vec<String> = page
                .tracks
                .iter()
                .filter_map(|t| t.url.strip_prefix(music::VIDEO).map(String::from))
                .collect();
            for batch in ids.chunks(150) {
                let details = std::thread::scope(|scope| {
                    let jobs: Vec<_> = batch
                        .chunks(50)
                        .map(|ids| {
                            scope.spawn(move || {
                                self.api(
                                    &format!(
                                        "videos?part=contentDetails&{}",
                                        form(&[("id", &ids.join(","))])
                                    ),
                                    None,
                                )
                            })
                        })
                        .collect();
                    jobs.into_iter()
                        .filter_map(|job| job.join().ok()?.ok())
                        .collect::<Vec<_>>()
                });
                let mut durations = std::collections::HashMap::new();
                for data in &details {
                    for item in data["items"].as_array().into_iter().flatten() {
                        if let Some(video) = item["id"].as_str() {
                            durations.insert(video, duration(&item["contentDetails"]["duration"]));
                        }
                    }
                }
                for t in &mut page.tracks {
                    if let Some(d) = t
                        .url
                        .strip_prefix(music::VIDEO)
                        .and_then(|key| durations.get(key))
                    {
                        t.len = *d
                    }
                }
                if !publish(&page) {
                    return Err("Cancelled".into());
                }
            }
        }
        Ok(page)
    }
    pub fn change(&self, action: &str, id: &str) -> R<String> {
        if let Some(rest) = action.strip_prefix("remove:VL") {
            let (_, key) = rest.split_once(':').ok_or("Missing playlist item")?;
            let item = key.strip_prefix("google-").filter(|s| !s.is_empty()).ok_or("Missing Google playlist item")?;
            request(&format!("{API}/playlistItems?{}", form(&[("id", item)])), &self.token()?, None, Some("DELETE"))?;
            return Ok("Removed from playlist".into());
        }
        let playlist = if let Some(title) = action.strip_prefix("new:") {
            let v = self.api(
                "playlists?part=snippet,status",
                Some(json!({"snippet":{"title":title},"status":{"privacyStatus":"private"}})),
            )?;
            if id.is_empty() {
                return Ok("Playlist created".into());
            }
            v["id"]
                .as_str()
                .ok_or("No playlist ID returned")?
                .to_string()
        } else if let Some(list) = action.strip_prefix("add:VL") {
            list.to_owned()
        } else {
            let rating = match action {
                "Like" => "like",
                "Dislike" => "dislike",
                "Remove rating" => "none",
                _ => return Err("Invalid rating".into()),
            };
            send(
                &format!(
                    "{API}/videos/rate?{}",
                    form(&[("id", id), ("rating", rating)])
                ),
                &self.token()?,
                Some(String::new()),
            )?;
            if rating=="like" {
                for delay in [350,900,1800] {
                    std::thread::sleep(std::time::Duration::from_millis(delay));
                    let result=self.api(&format!("videos/getRating?{}",form(&[("id",id)])),None)?;
                    if result["items"].as_array().is_some_and(|items|items.iter().any(|v|
                        v["videoId"]==id && v["rating"]=="like")){
                        return Ok("Rating updated".into());
                    }
                }
                return Err("Could not verify this song in Liked songs".into());
            }
            return Ok("Rating updated".into());
        };
        self.api("playlistItems?part=snippet",Some(json!({"snippet":{"playlistId":playlist,"resourceId":{"kind":"youtube#video","videoId":id}}})))?;
        Ok("Added to playlist".into())
    }
}
fn parse_items(p: &mut music::Page, v: &Value, id: &str) {
    for item in v["items"].as_array().into_iter().flatten() {
        let s = &item["snippet"];
        let title = s["title"].as_str().unwrap_or_default();
        if id == "FEmusic_liked_playlists" {
            if let Some(key) = item["id"].as_str() {
                for size in ["medium", "high", "default"] {
                    if let Some(url) = s["thumbnails"][size]["url"].as_str() {
                        p.artwork.insert(format!("VL{key}"), url.into());
                        break;
                    }
                }
                p.links.push((title.into(), format!("VL{key}")))
            }
            continue;
        }
        let Some(video) = (if id == "VLLM" {
            item["id"].as_str()
        } else {
            s["resourceId"]["videoId"]
                .as_str()
                .or(item["contentDetails"]["videoId"].as_str())
        }) else {
            continue;
        };
        if matches!(title, "Private video" | "Deleted video") && s["videoOwnerChannelId"].is_null()
        {
            continue;
        }
        let field = |a: &str, b: &str| s[a].as_str().or(s[b].as_str()).unwrap_or_default().into();
        p.tracks.push(Track {
            title: if title.is_empty() {
                format!("Video ID {video}")
            } else {
                title.into()
            },
            url: format!("{}{video}", music::VIDEO),
            set_video: if id == "VLLM" { String::new() } else {
                item["id"].as_str().map(|key| format!("google-{key}")).unwrap_or_default()
            },
            artist: field("videoOwnerChannelTitle", "channelTitle"),
            channel: field("videoOwnerChannelId", "channelId"),
            len: duration(&item["contentDetails"]["duration"]),
            ..Default::default()
        });
    }
}
fn duration(v: &Value) -> f32 {
    let mut n = 0.;
    let mut seconds = 0.;
    for c in v.as_str().unwrap_or_default().chars() {
        if let Some(d) = c.to_digit(10) {
            n = n * 10. + d as f32
        } else {
            seconds += n * match c {
                'H' => 3600.,
                'M' => 60.,
                'S' => 1.,
                _ => 0.,
            };
            n = 0.
        }
    }
    seconds
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_callback_returns_to_player() {
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr=listener.local_addr().unwrap();
        let (stop,cancel)=channel();
        let client=std::thread::spawn(move||{
            let mut socket=std::net::TcpStream::connect(addr).unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            socket.write_all(b"GET /?code=example&state=expected HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
            let mut response=String::new();
            socket.read_to_string(&mut response).unwrap();
            assert!(response.starts_with("HTTP/1.1 200"));
            drop(stop);
        });
        assert_eq!(Session::wait_for_browser(listener,"expected",cancel,None).unwrap(),"example");
        client.join().unwrap();
    }
    #[test]
    fn state_and_code() {
        assert!(callback("GET /?code=wrong&state=bad HTTP/1.1", "ok").is_none());
        assert!(
            callback("GET /?error=access_denied&state=ok HTTP/1.1", "ok")
                .unwrap()
                .is_err()
        );
        assert_eq!(
            callback("GET /?code=a%2Bb&state=ok HTTP/1.1", "ok")
                .unwrap()
                .unwrap(),
            "a+b"
        );
    }
    #[test]
    fn local_protection() {
        let input = b"offline-test-only";
        let encrypted = protect(input, true).unwrap();
        assert_ne!(encrypted, input);
        assert_eq!(protect(&encrypted, false).unwrap(), input);
    }
    #[test]
    fn playlists_and_likes() {
        let mut p = music::Page::default();
        parse_items(
            &mut p,
            &json!({"items":[{"id":"PL123","snippet":{"title":"List","thumbnails":{"medium":{"url":"https://i.ytimg.com/art.jpg"}}}}]}),
            "FEmusic_liked_playlists",
        );
        assert_eq!(p.links[0].1, "VLPL123");
        assert_eq!(p.artwork["VLPL123"], "https://i.ytimg.com/art.jpg");
        parse_items(
            &mut p,
            &json!({"items":[{"snippet":{"title":"Song","resourceId":{"videoId":"abc"},"videoOwnerChannelTitle":"Band"}}]}),
            "VLPL123",
        );
        assert_eq!(p.tracks[0].artist, "Band");
        parse_items(
            &mut p,
            &json!({"items":[{"id":"xyz","snippet":{"title":"Liked"},"contentDetails":{"duration":"PT1H2M3S"}}]}),
            "VLLM",
        );
        assert_eq!(p.tracks[1].len, 3723.);
    }
}
pub const BROWSERS: [&str; 8] = [
    "Default", "Chrome", "Edge", "Brave", "Vivaldi", "Opera", "Firefox", "Chromium",
];
pub fn launch(ctx: &Context, browser: usize, url: String) -> R<()> {
    if cfg!(target_os="linux") || browser == 0 {
        ctx.open_url(OpenUrl::new_tab(url));
        ctx.request_repaint();
        return Ok(());
    }
    let relative = match browser {
        1 => "Google/Chrome/Application/chrome.exe",
        2 => "Microsoft/Edge/Application/msedge.exe",
        3 => "BraveSoftware/Brave-Browser/Application/brave.exe",
        4 => "Vivaldi/Application/vivaldi.exe",
        5 => "Opera/launcher.exe",
        6 => "Mozilla Firefox/firefox.exe",
        7 => "Chromium/Application/chrome.exe",
        _ => return Err("Unknown browser".into()),
    };
    for root in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
        .iter()
        .filter_map(std::env::var_os)
    {
        let base = PathBuf::from(root);
        for folder in [base.clone(), base.join("Programs")] {
            let exe = folder.join(relative);
            if exe.is_file() {
                Command::new(exe)
                    .arg(&url)
                    .spawn()
                    .map_err(|e| e.to_string())?;
                return Ok(());
            }
        }
    }
    Err(format!("{} not found. Try Default.", BROWSERS[browser]))
}
impl Session {
    pub fn device(
        client: String,
        secret: String,
        notice: Sender<(String, String)>,
        cancel: Receiver<()>,
    ) -> R<Self> {
        let client = client.trim();
        let secret = secret.trim();
        if !client.ends_with(".apps.googleusercontent.com") || secret.is_empty() {
            return Err(
                "Enter the client ID and secret for your TV and limited-input OAuth client".into(),
            );
        }
        let v = send(
            "https://oauth2.googleapis.com/device/code",
            "",
            Some(form(&[
                ("client_id", client),
                ("scope", "https://www.googleapis.com/auth/youtube"),
            ])),
        )?;
        let code = v["device_code"]
            .as_str()
            .ok_or("Google returned no device code")?;
        let user = v["user_code"]
            .as_str()
            .ok_or("No authorization code returned")?;
        let link = v["verification_url"]
            .as_str()
            .or(v["verification_uri"].as_str())
            .unwrap_or("https://www.google.com/device");
        let url = Url::parse(link).map_err(|_| "Invalid Google verification link")?;
        if url.scheme() != "https"
            || !matches!(
                url.host_str(),
                Some(
                    "google.com"
                        | "www.google.com"
                        | "accounts.google.com"
                        | "www.youtube.com"
                        | "youtube.com"
                )
            )
        {
            return Err("Unexpected verification link".into());
        }
        notice
            .send((user.into(), link.into()))
            .map_err(|_| "Cancelled")?;
        let mut interval = v["interval"].as_u64().unwrap_or(5).clamp(5, 60);
        let timeout = Duration::from_secs(v["expires_in"].as_u64().unwrap_or(900).min(1800));
        let start = Instant::now();
        while start.elapsed() < timeout {
            if !matches!(
                cancel.recv_timeout(Duration::from_secs(interval)),
                Err(RecvTimeoutError::Timeout)
            ) {
                return Err("Cancelled".into());
            }
            let result = send(
                TOKEN,
                "",
                Some(form(&[
                    ("client_id", client),
                    ("client_secret", secret),
                    ("device_code", code),
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ])),
            );
            match result {
                Err(e) if e == "authorization_pending" => continue,
                Err(e) if e == "slow_down" => interval += 5,
                Err(e) => return Err(e),
                Ok(tokens) => {
                    let refresh = tokens["refresh_token"]
                        .as_str()
                        .ok_or("No offline access granted")?;
                    let session = Self::new(
                        json!({"client_id":client,"client_secret":secret,"refresh_token":refresh}),
                    );
                    session.cache(&tokens)?;
                    return Ok(session);
                }
            }
        }
        Err("Code expired. Request a new code.".into())
    }
    pub fn from_python() -> R<Self> {
        let read = |name: &str| -> R<Value> {
            let bytes = fs::read(theme::root().join("config").join(name))
                .map_err(|_| "Missing 888Player OAuth settings")?;
            serde_json::from_slice(&bytes).map_err(|_| "Invalid 888Player OAuth settings".into())
        };
        let mut app = read("oauth_client.json")?;
        let old = read("oauth.json")?;
        if !app["client_id"].is_string()
            || !app["client_secret"].is_string()
            || !old["refresh_token"].is_string()
        {
            return Err("Incomplete OAuth settings".into());
        }
        app["refresh_token"] = old["refresh_token"].clone();
        Ok(Self::new(app))
    }
}

/// Read YouTube Music cookies straight from a browser profile using yt-dlp.
/// No OAuth client, no manual JSON exports: just a signed-in browser session.
pub fn dump_browser_cookies(browser: usize) -> R<Value> {
    let names: &[&str] = match browser {
        0 => &["chrome", "edge", "firefox"],
        1 => &["chrome"],
        2 => &["edge"],
        3 => &["brave"],
        4 => &["vivaldi"],
        5 => &["opera"],
        6 => &["firefox"],
        _ => &["chromium"],
    };
    let tmp = std::env::temp_dir().join(format!("888player-cookies-{}.txt", std::process::id()));
    let mut last_err = String::new();
    for name in names {
        let out = cmd("yt-dlp")
            .args([
                "--ignore-config",
                "--no-warnings",
                "--cookies-from-browser",
                name,
                "--cookies",
                &tmp.to_string_lossy(),
                "--skip-download",
                "--",
                "https://music.youtube.com/",
            ])
            .output()
            .map_err(|e| format!("Cannot run yt-dlp: {e}"))?;
        let raw = fs::read_to_string(&tmp).unwrap_or_default();
        let _ = fs::remove_file(&tmp);
        if out.status.success() && !raw.is_empty() {
            let mut parts = Vec::new();
            for line in raw.lines() {
                if line.starts_with('#') || line.trim().is_empty() {
                    continue;
                }
                let cols: Vec<&str> = line.split('\t').collect();
                if cols.len() < 7 {
                    continue;
                }
                let domain = cols[0].trim_start_matches('.');
                if !matches!(domain, "youtube.com" | "music.youtube.com" | "www.youtube.com") {
                    continue;
                }
                let (k, v) = (cols[5], cols[6]);
                if !k.is_empty()
                    && !k.contains([';', '=', '\r', '\n'])
                    && !v.contains([';', '\r', '\n'])
                {
                    parts.push(format!("{k}={v}"));
                }
            }
            if parts.is_empty() {
                return Err(format!(
                    "No YouTube session found in {name}. Sign in to YouTube Music in that browser first."
                ));
            }
            return Ok(json!({"cookie":parts.join("; ")}));
        }
        last_err = String::from_utf8_lossy(&out.stderr).chars().take(180).collect();
    }
    if last_err.contains("cookie database") || last_err.contains("Could not copy") {
        return Err(
            "The browser has its cookie database locked. Close the browser completely (all windows) and click Connect again. You can reopen it afterwards."
                .into(),
        );
    }
    if last_err.contains("DPAPI") {
        return Err(
            "This browser uses newer encryption that yt-dlp cannot read. Easiest option: paste your YouTube Music cookie in the box below (no browser closing needed), or use Firefox."
                .into(),
        );
    }
    Err(if last_err.is_empty() {
        "Could not read browser cookies".into()
    } else {
        last_err
    })
}

/// Validate that a Google Desktop OAuth client JSON file exists and has the
/// expected fields, without actually signing in.
pub fn test_oauth_client(path: &str) -> R<()> {
    let raw = fs::read(path.trim().trim_matches('"'))
        .map_err(|_| "Cannot read the OAuth client JSON file")?;
    let doc: Value = serde_json::from_slice(&raw).map_err(|_| "Invalid JSON")?;
    let app = &doc["installed"];
    if !app.is_object() {
        return Err("Not a Desktop OAuth client (missing 'installed')".into());
    }
    let client = app["client_id"]
        .as_str()
        .filter(|s| s.ends_with(".apps.googleusercontent.com"))
        .ok_or("Missing or invalid client_id")?;
    let _ = client;
    if app["client_secret"].as_str().is_none() {
        return Err("Missing client_secret".into());
    }
    if app["auth_uri"].as_str().is_none() || app["token_uri"].as_str().is_none() {
        return Err("Missing auth_uri or token_uri".into());
    }
    if app["redirect_uris"].is_null() {
        return Err("Missing redirect_uris".into());
    }
    Ok(())
}

impl Session {
    pub fn edit_playlist(&self, edit: &editor::Editor) -> R<String> {
        let changes = edit.changes();
        let token = self.token()?;
        let id = &edit.id;
        if !id.starts_with("PL") || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'-'|b'_')) {
            return Err("Invalid playlist ID".into());
        }
        let metadata = changes != json!({});
        if metadata {
            let mut body = json!({"id":id});
            let mut parts = Vec::new();
            if changes["title"].is_string() || changes["description"].is_string() {
                let current = self.api(&format!("playlists?part=snippet&id={id}"), None)?;
                let snippet = &current["items"][0]["snippet"];
                if !snippet["title"].is_string() { return Err("Playlist not available".into()); }
                for key in ["title","description","defaultLanguage","tags"] {
                    if !changes[key].is_null() { body["snippet"][key] = changes[key].clone(); }
                    else if !snippet[key].is_null() { body["snippet"][key] = snippet[key].clone(); }
                }
                parts.push("snippet");
            }
            if let Some(level) = changes["privacyStatus"].as_str() {
                body["status"] = json!({"privacyStatus":level});
                parts.push("status");
            }
            let reply = request(&format!("{API}/playlists?part={}",parts.join(",")), &token, Some(body.to_string()), Some("PUT"))?;
            if reply["id"].as_str() != Some(id.as_str()) { return Err("YouTube did not confirm the update".into()); }
        }
        if !edit.cover.is_empty() {
            self.upload_cover(id, &edit.cover, &token).map_err(|e| if metadata {
                format!("Playlist details saved. Cover failed: {e}")
            } else { e })?;
        }
        Ok("YouTube playlist updated".into())
    }
    fn upload_cover(&self, id: &str, path: &str, token: &str) -> R<()> {
        let mut bytes = Vec::new();
        fs::File::open(path).map_err(|e| e.to_string())?.take(50*1024*1024+1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        if bytes.len() > 50*1024*1024 { return Err("Cover exceeds 50 MiB".into()); }
        let mime = match ::image::guess_format(&bytes) {
            Ok(::image::ImageFormat::Png) => "image/png",
            Ok(::image::ImageFormat::Jpeg) => "image/jpeg",
            _ => return Err("Choose a square JPEG or PNG".into()),
        };
        let (w,h) = ::image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format()
            .map_err(|e| e.to_string())?.into_dimensions().map_err(|e| e.to_string())?;
        if w != h { return Err("The cover must be square".into()); }
        let list = self.api(&format!("playlistImages?parent={id}&part=snippet"), None)?;
        let (method, query, meta) = match list["items"][0]["id"].as_str() {
            Some(key) => ("PUT", "", json!({"id":key})),
            None => ("POST","&part=snippet",json!({"snippet":{"playlistId":id,"type":"hero"}})),
        };
        let boundary = random();
        let tmp = std::env::temp_dir().join(format!("888-cover-{boundary}.tmp"));
        let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|e| e.to_string())?;
        let result = (|| -> R<()> {
            write!(f,"--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{boundary}\r\nContent-Type: {mime}\r\n\r\n").map_err(|e|e.to_string())?;
            f.write_all(&bytes).map_err(|e|e.to_string())?;
            write!(f,"\r\n--{boundary}--\r\n").map_err(|e|e.to_string())?;
            drop(f);
            if token.contains(['\n','\r','"','\\']) { return Err("Invalid access token".into()); }
            let mut child = cmd("curl.exe").args(["-q","-sS","--max-time","90","-X",method,"--config","-","-H",
                &format!("Content-Type: multipart/related; boundary={boundary}"),"--data-binary",
                &format!("@{}",tmp.display()),&format!("https://youtube.googleapis.com/upload/youtube/v3/playlistImages?uploadType=multipart{query}")])
                .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
            writeln!(child.stdin.take().unwrap(),"header = \"Authorization: Bearer {token}\"").map_err(|e|e.to_string())?;
            let out = child.wait_with_output().map_err(|e|e.to_string())?;
            let v: Value = serde_json::from_slice(&out.stdout).map_err(|_|"Cover upload failed")?;
            if !out.status.success() || !v["id"].is_string() { return Err(v["error"]["message"].as_str().unwrap_or("Cover upload rejected").into()); }
            Ok(())
        })();
        let _ = fs::remove_file(tmp);
        result
    }
}

impl Session {
    pub fn playlist_privacy(&self,id:&str)->R<String> {
        let v=self.api(&format!("playlists?part=status&id={id}"),None)?;
        v["items"][0]["status"]["privacyStatus"].as_str().map(String::from).ok_or_else(||"Privacy unavailable".into())
    }
    pub fn move_track(&self,id:&str,item:&str,video:&str,position:usize)->R<String> {
        let key=item.strip_prefix("google-").ok_or("Reload this playlist first")?;
        let body=json!({"id":key,"snippet":{"playlistId":id,"position":position,"resourceId":{"kind":"youtube#video","videoId":video}}});
        let v=request(&format!("{API}/playlistItems?part=snippet"),&self.token()?,Some(body.to_string()),Some("PUT"))?;
        if v["id"].as_str()==Some(key) {Ok("Playlist order saved".into())}
        else {Err("YouTube did not confirm the move".into())}
    }
}
