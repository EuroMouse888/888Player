//! Download songs as MP3 or MP4 using yt-dlp + ffmpeg, with a user-chosen
//! download folder.
use super::*;
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    sync::mpsc::*,
};

pub const APP_NAME: &str = "888Player";

fn app_dir() -> PathBuf {
    settings::location("")
}
fn downloads_file() -> PathBuf {
    let _ = fs::create_dir_all(&app_dir());
    app_dir().join("downloads.json")
}

pub fn load_downloads() -> Value {
    let bytes = match fs::read(downloads_file()) {
        Ok(b) => b,
        Err(_) => return json!({"path":"","history":[]}),
    };
    serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({"path":"","history":[]}))
}
pub fn save_downloads(v: &Value) {
    let _ = fs::create_dir_all(&app_dir());
    let _ = fs::write(downloads_file(), serde_json::to_vec_pretty(v).unwrap_or_default());
}
pub fn downloads_path() -> String {
    load_downloads()["path"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or_default()
        .to_owned()
}

type DownloadResult = Result<(String, String), String>; // (title, saved path)

#[derive(Default)]
pub struct Downloader {
    busy: bool,
    status: String,
    task: Option<Receiver<DownloadResult>>,
    target: Option<(String, String)>,
}

impl Downloader {
    pub fn default_folder() -> String {
        let base = std::env::var_os(if cfg!(windows) {"USERPROFILE"} else {"HOME"})
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let p = base.join("Downloads").join(APP_NAME);
        let _ = fs::create_dir_all(&p);
        p.to_string_lossy().into_owned()
    }
    #[cfg(target_os="linux")]
    fn find_exe(_: &str) -> Option<PathBuf> { None }
    #[cfg(windows)]
    fn find_exe(name: &str) -> Option<PathBuf> {
        // First try PATH.
        if let Ok(p) = std::env::var("PATH") {
            for dir in p.split(';') {
                let candidate = Path::new(dir).join(format!("{name}.exe"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        // Then common Windows install locations.
        let localappdata = std::env::var_os("LOCALAPPDATA")
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let programfiles = std::env::var_os("ProgramFiles")
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let programfiles_x86 = std::env::var_os("ProgramFiles(x86)")
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let common = [
            format!("{localappdata}\\Programs\\Python"),
            format!("{localappdata}\\Microsoft\\WindowsApps"),
            format!("{programfiles}\\ffmpeg\\bin"),
            format!("{programfiles_x86}\\ffmpeg\\bin"),
            format!("{localappdata}\\ffmpeg\\bin"),
        ];
        for dir in &common {
            if let Ok(entries) = fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    // Check if the dir itself contains the exe (e.g. WindowsApps)
                    let candidate = path.join(format!("{name}.exe"));
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                    // If it's a Python version dir, check its Scripts subdir
                    if path.is_dir() {
                        if let Ok(scripts) = fs::read_dir(path.join("Scripts")) {
                            for script in scripts.flatten() {
                                let sp = script.path();
                                if sp
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .map_or(false, |n| n == format!("{name}.exe"))
                                {
                                    return Some(sp);
                                }
                            }
                        }
                    }
                }
            }
        }
        None
    }
    pub fn poll(&mut self) {
        if let Some(r) = self.task.as_ref().and_then(|t| t.try_recv().ok()) {
            self.task = None;
            self.busy = false;
            match r {
                Ok((title, saved)) => {
                    self.status = format!("Downloaded: {title}  ->  {saved}");
                    let mut v = load_downloads();
                    if !v["history"].is_array() {
                        v["history"] = json!([]);
                    }
                    let h = v["history"].as_array_mut().unwrap();
                    h.push(json!({"title":title,"path":saved}));
                    if h.len() > 50 { h.drain(..h.len()-50); }
                    save_downloads(&v);
                }
                Err(e) => self.status = format!("Download failed: {e}"),
            }
        }
    }
    pub fn start(&mut self, url: &str, title: &str, kind: &str, folder: &str) {
        if self.busy || self.task.is_some() {
            return;
        }
        let yt_dlp = setup::resolve("yt-dlp").or_else(|| Self::find_exe("yt-dlp")).unwrap_or_else(|| PathBuf::from("yt-dlp"));
        let _ = fs::create_dir_all(Path::new(folder));
        let safe = sanitize(title);
        let (tx, rx) = channel();
        self.task = Some(rx);
        self.busy = true;
        self.status = format!("Downloading {}...", kind.to_uppercase());
        let url = url.to_owned();
        let title = title.to_owned();
        let folder = folder.to_owned();
        let is_mp3 = kind == "mp3";
        let yt_dlp_path = yt_dlp;
        std::thread::spawn(move || {
            let result = (|| -> DownloadResult {
                let ext = if is_mp3 { "mp3" } else { "mp4" };
                let mut out = Path::new(&folder).join(format!("{safe}.{ext}"));
                let mut n = 1u32;
                while out.is_file() {
                    out = Path::new(&folder).join(format!("{safe} ({n}).{ext}"));
                    n += 1;
                }
                let out_str = out.to_string_lossy().into_owned();

                let mut base = vec![
                    "--ignore-config", "--no-warnings", "--socket-timeout", "20",
                    "--retries", "3",
                    "-o", &out_str,
                ];
                if is_mp3 {
                    base.extend_from_slice(&[
                        "-x", "--audio-format", "mp3", "--audio-quality", "0",
                    ]);
                } else {
                    base.extend_from_slice(&["--merge-output-format", "mp4"]);
                }
                // No -f filter: yt-dlp picks the best available format. If the
                // default client is rejected (403 / format not available), retry
                // with mobile clients.
                let attempts: [Option<&str>; 2] =
                    [None, Some("youtube:player_client=ios,android")];
                let mut last = String::new();
                for client in attempts {
                    let mut args = base.clone();
                    if let Some(c) = client {
                        args.extend_from_slice(&["--extractor-args", c]);
                    }
                    args.extend_from_slice(&["--", url.as_str()]);
                    let mut command = std::process::Command::new(&yt_dlp_path);
                    #[cfg(windows)]
                    command.creation_flags(0x08000000);
                    let output = command
                        .env("PATH", setup::path().unwrap_or_else(|| std::env::var_os("PATH").unwrap_or_default()))
                        .args(&args)
                        .stdout(Stdio::piped())
                        .stderr(Stdio::piped())
                        .output()
                        .map_err(|e| format!("Cannot start yt-dlp: {e}"))?;
                    if output.status.success() && Path::new(&out).is_file() {
                        return Ok((title, out_str));
                    }
                    let err = String::from_utf8_lossy(&output.stderr);
                    last = err
                        .lines()
                        .filter(|l| !l.trim().is_empty())
                        .last()
                        .unwrap_or("yt-dlp failed to download")
                        .chars()
                        .take(220)
                        .collect();
                    let _ = fs::remove_file(&out);
                }
                Err(last)
            })();
            let _ = tx.send(result);
        });
    }
    /// Set the song to download. Does not consume the target - it stays until
    /// a download succeeds or the user picks a different song.
    pub fn set_target(&mut self, url: String, title: String) {
        self.target = Some((url, title));
    }
    /// Clear the target after a successful download.
    pub fn clear_target(&mut self) {
        self.target = None;
        self.status.clear();
    }
    pub fn ui(&mut self, ui: &mut Ui, _ctx: &Context,theme:&theme::Theme) {
        let folder = if downloads_path().is_empty() {
            Downloader::default_folder()
        } else {
            downloads_path()
        };
        let ready = !self.busy && self.target.is_some();

        for format in ["MP3","MP4"] {
            if theme.action_button(ui,format).clicked() && ready {
                if let Some((url,title))=self.target.clone(){
                    self.start(&url,&title,&format.to_ascii_lowercase(),&folder);
                }
            }
        }
        if self.busy {
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    self.task = None;
                    self.busy = false;
                    self.status = "Cancelled".into();
                }
                ui.label(&self.status);
            });
        } else if !self.status.is_empty() {
            ui.label(&self.status);
        }

    }
}

fn sanitize(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '.' | '-' | '_' | '(' | ')') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sanitize_name() {
        assert_eq!(sanitize("a/b:c*d"), "a_b_c_d");
        assert_eq!(sanitize("Normal Name"), "Normal Name");
    }
}
