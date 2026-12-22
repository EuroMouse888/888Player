//! GitHub release based updater (only compiled in the distributed build).
use super::*;
use serde_json::Value;

const REPO: &str = "EuroMouse888/888Player";
const VERSION: &str = env!("CARGO_PKG_VERSION");

type UpdateResult = Result<Option<(String, String)>, String>;

#[derive(Default)]
pub struct Updater {
    enabled: bool,
    auto: bool,
    busy: bool,
    last: Option<Instant>,
    found: Option<(String, String)>,
    task: Option<Receiver<UpdateResult>>,
    status: String,
    repo: String,
    pending: Option<PathBuf>,
}

fn numbers(v: &str) -> Vec<u64> {
    v.trim()
        .trim_start_matches(|c: char| !c.is_ascii_digit())
        .split('.')
        .map(|p| p.chars().take_while(|c| c.is_ascii_digit()).collect::<String>())
        .filter_map(|p| p.parse().ok())
        .collect()
}

fn newer(latest: &str, current: &str) -> bool {
    let (a, b) = (numbers(latest), numbers(current));
    let n = a.len().max(b.len());
    (0..n).any(|i| {
        let x = *a.get(i).unwrap_or(&0);
        let y = *b.get(i).unwrap_or(&0);
        x != y && (0..i).all(|j| a.get(j).unwrap_or(&0) == b.get(j).unwrap_or(&0)) && x > y
    })
}

fn fetch(repo: &str) -> UpdateResult {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let out = cmd("curl.exe")
        .args([
            "-q", "-sS", "-L", "--max-time", "20",
            "-H", "Accept: application/vnd.github+json",
            "-H", "User-Agent: 888Player",
            &url,
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("Could not reach GitHub".into());
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| String::from("Invalid GitHub response"))?;
    if let Some(e) = v["message"].as_str() {
        if v["tag_name"].is_null() {
            return Err(e.chars().take(140).collect());
        }
    }
    let tag = v["tag_name"].as_str().unwrap_or_default().trim().to_owned();
    if tag.is_empty() {
        return Ok(None);
    }
    let asset = v["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["browser_download_url"].as_str())
        .find(|u| u.to_ascii_lowercase().ends_with(".exe"))
        .unwrap_or_default()
        .to_owned();
    if !newer(&tag, VERSION) || asset.is_empty() {
        return Ok(None);
    }
    Ok(Some((tag, asset)))
}

fn download(url: &str, target: &std::path::Path) -> Result<(), String> {
    let out = cmd("curl.exe")
        .args(["-q", "-sS", "-L", "--fail", "--max-time", "180", "-o",
              &target.to_string_lossy(), url])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() && target.is_file() && std::fs::metadata(target).map_or(false, |m| m.len() > 1024) {
        Ok(())
    } else {
        let _ = std::fs::remove_file(target);
        Err("Download failed".into())
    }
}

impl Updater {
    pub fn start(&mut self, data: &Value) {
        let u = &data["updates"];
        self.enabled = u["enabled"].as_bool().unwrap_or(true);
        self.auto = u["auto"].as_bool().unwrap_or(true);
        self.repo = u["repo"].as_str().filter(|s| s.contains('/')).unwrap_or(REPO).into();
        // Check shortly after launch, then roughly every six hours.
        self.last = Some(Instant::now() - Duration::from_secs(6 * 3600 - 20));
    }
    fn check(&mut self) {
        if self.busy || self.task.is_some() {
            return;
        }
        self.busy = true;
        self.last = Some(Instant::now());
        self.status = "Checking for updates...".into();
        let (tx, rx) = channel();
        let repo = self.repo.clone();
        self.task = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(fetch(&repo));
        });
    }
    pub fn poll(&mut self) {
        if let Some(r) = self.task.as_ref().and_then(|r| r.try_recv().ok()) {
            self.task = None;
            self.busy = false;
            self.found = None;
            match r {
                Ok(Some((tag, url))) => {
                    self.status = format!("Version {tag} is available");
                    self.found = Some((tag, url));
                }
                Ok(None) => self.status = format!("You are up to date ({VERSION})"),
                Err(e) => self.status = format!("Update check failed: {e}"),
            }
        }
        if self.enabled
            && !self.busy
            && self.task.is_none()
            && self.last.map_or(true, |last| last.elapsed() >= Duration::from_secs(6 * 3600))
        {
            self.check();
        }
        if self.enabled && self.auto && self.found.is_some() && !self.busy && self.task.is_none() {
            self.install();
        }
    }
    fn install(&mut self) {
        let Some((tag, url)) = self.found.take() else {
            return;
        };
        let dir = theme::root().join("updates");
        let target = dir.join(format!("888Player-{tag}.exe"));
        self.status = "Downloading update...".into();
        if let Err(e) = std::fs::create_dir_all(&dir).map_err(|e| e.to_string())
            .and_then(|_| download(&url, &target))
        {
            self.status = format!("Update failed: {e}");
            return;
        }
        self.pending = Some(target);
        self.status = format!("{tag} will install when you close 888Player.");
    }

    pub fn install_on_exit(&mut self) {
        let Some(target) = self.pending.take() else { return };
        let Ok(current) = std::env::current_exe() else { return };
        // Pass paths as data and wait for Windows to release the executable.
        let _ = cmd("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command",
                "Wait-Process -Id $env:PLAYER_PID -ErrorAction SilentlyContinue; Copy-Item -LiteralPath $env:PLAYER_UPDATE -Destination $env:PLAYER_EXE -Force"])
            .env("PLAYER_PID", std::process::id().to_string())
            .env("PLAYER_UPDATE", target)
            .env("PLAYER_EXE", current)
            .spawn();
    }
    pub fn ui(&mut self, ui: &mut Ui, settings: &mut settings::Settings) {
        let mut enabled = settings.data["updates"]["enabled"].as_bool().unwrap_or(true);
        let mut auto = settings.data["updates"]["auto"].as_bool().unwrap_or(true);
        let mut repo = settings.data["updates"]["repo"]
            .as_str()
            .unwrap_or(REPO)
            .to_owned();
        ui.strong(crate::tr("Automatic updates"));
        ui.label(tr("888Player checks GitHub releases shortly after launch and every six hours."));
        if ui.checkbox(&mut enabled, crate::tr("Check for updates on startup and every six hours")).clicked() {
            settings.data["updates"]["enabled"] = enabled.into();
            settings.changed = Some(Instant::now());
            self.enabled = enabled;
        }
        if ui.checkbox(&mut auto, crate::tr("Download and install on exit updates automatically")).clicked() {
            settings.data["updates"]["auto"] = auto.into();
            settings.changed = Some(Instant::now());
            self.auto = auto;
            self.last = None;
        }
        ui.horizontal(|ui| {
            ui.label(crate::tr("Repository"));
            if ui.text_edit_singleline(&mut repo).changed() {
                settings.data["updates"]["repo"] = repo.clone().into();
                settings.changed = Some(Instant::now());
                self.repo = repo;
            }
        });
            ui.label(RichText::new(format!("{}: {VERSION}", tr("Current version"))).weak());
        if !self.status.is_empty() {
            ui.label(tr(&self.status));
        }
        ui.horizontal(|ui| {
            if ui.button(crate::tr("Check now")).clicked() {
                self.check()
            }
            if self.found.is_some() && ui.button(crate::tr("Download and install on exit")).clicked() {
                self.install()
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_order() {
        assert!(newer("v1.2.0", "1.1.9"));
        assert!(newer("2.0", "v1.99.99"));
        assert!(!newer("1.0.0", "v1.0.0"));
        assert!(!newer("0.9", "1.0"));
    }
}
