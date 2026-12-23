use super::*;
use std::ffi::OsString;

fn local() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
}
fn paths() -> Vec<PathBuf> {
    let mut dirs = vec![settings::location("runtime/Scripts")];
    dirs.extend(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .filter(|p| p.is_absolute()),
    );
    dirs.insert(1, local().join("Microsoft/WinGet/Links"));
    dirs.insert(1, local().join("Programs/Python/Python312"));
    // WinGet can update the user's PATH without updating this running process.
    // Discover the new package directories even when portable links are unavailable.
    for package in ["DenoLand.Deno", "Gyan.FFmpeg", "yt-dlp.yt-dlp"] {
        let dir = local().join("Microsoft/WinGet/Packages")
            .join(format!("{package}_Microsoft.Winget.Source_8wekyb3d8bbwe"));
        if package == "Gyan.FFmpeg" {
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let bin = entry.path().join("bin");
                    if bin.join("ffmpeg.exe").is_file() { dirs.push(bin); }
                }
            }
        } else {
            dirs.push(dir);
        }
    }
    dirs
}
pub fn path() -> Option<OsString> {
    std::env::join_paths(paths()).ok()
}
pub fn resolve(name: &str) -> Option<PathBuf> {
    paths()
        .into_iter()
        .filter(|dir| name != "python" || !dir.ends_with("WindowsApps"))
        .map(|dir| dir.join(format!("{name}.exe")))
        .find(|p| p.is_file())
}
fn works(name: &str, args: &[&str]) -> bool {
    if resolve(name).is_none() { return false; }
    let Ok(mut child) = cmd(name).args(args)
        .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
        .stdin(std::process::Stdio::null()).spawn() else { return false; };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if start.elapsed() < Duration::from_secs(15) =>
                std::thread::sleep(Duration::from_millis(40)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}
fn python() -> bool {
    works(
        "python",
        &["-I", "-c", "import sys; assert sys.version_info >= (3,11)"],
    )
}
fn missing() -> Vec<&'static str> {
    let mut items = vec![];
    #[cfg(feature = "distribution")]
    if !wry::webview_version().is_ok_and(|v| !v.trim().is_empty()) {
        items.push("WebView2");
    }
    if !works("ffmpeg", &["-version"]) || !works("ffprobe", &["-version"]) {
        items.push("FFmpeg + ffprobe");
    }
    if !works("deno", &["--version"]) {
        items.push("Deno");
    }
    if !works("yt-dlp", &["--version"]) {
        items.push("yt-dlp");
    }
    if !python() {
        items.push("Python 3.12");
    }
    if !works("curl", &["--version"]) {
        items.push("curl");
    }
    if !works("python", &["-I", "-c", "import yt_dlp, yt_dlp_ejs"]) {
        items.push("Python yt-dlp module");
    }
    items
}
fn install_package(id: &str) -> Result<(), String> {
    let winget = local().join("Microsoft/WindowsApps/winget.exe");
    if !winget.is_file() {
        return Err("Install or update App Installer from Microsoft Store, then retry.".into());
    }
    let result = Command::new(winget)
        .creation_flags(0x08000000)
        .args(["install"])
        .args(if id == "Microsoft.EdgeWebView2Runtime" {
            vec![]
        } else {
            vec!["--scope", "user"]
        })
        .args([
            "--id",
            id,
            "--exact",
            "--source",
            "winget",
            "--silent",
            "--disable-interactivity",
            "--accept-source-agreements",
            "--accept-package-agreements",
        ])
        .output()
        .map_err(|e| format!("WinGet: {e}"))?;
    if result.status.success() {
        Ok(())
    } else {
        Err(format!(
            "WinGet could not install {id} ({}).",
            result.status
        ))
    }
}
fn install(items: &[&str], progress: impl Fn(&str)) -> Result<(), String> {
    let mut errors = Vec::new();
    for (name, id) in [
        ("WebView2", "Microsoft.EdgeWebView2Runtime"),
        ("FFmpeg + ffprobe", "Gyan.FFmpeg"),
        ("Deno", "DenoLand.Deno"),
        ("curl", "cURL.cURL"),
        ("Python 3.12", "Python.Python.3.12"),
    ] {
        if items.contains(&name) {
            progress(name);
            if let Err(e) = install_package(id) {
                errors.push(e);
            }
        }
    }
    let runtime = settings::location("runtime");
    let private = runtime.join("Scripts/python.exe");
    if !python() && private.is_file() {
        // A venv can point to an interpreter removed by a Python upgrade.
        let base = local().join("Programs/Python/Python312/python.exe");
        if base.is_file() {
            progress("Python environment");
            let _ = Command::new(base).creation_flags(0x08000000)
                .args(["-I", "-m", "venv", "--upgrade"]).arg(&runtime).output();
        }
    }
    if python() && (items.contains(&"Python yt-dlp module") || items.contains(&"yt-dlp") || items.contains(&"Python 3.12")) {
        progress("Python yt-dlp module");
        let dir = settings::location("runtime");
        let exe = dir.join("Scripts/python.exe");
        if !exe.exists()
            && !cmd("python")
                .args(["-I", "-m", "venv"])
                .arg(&dir)
                .output()
                .is_ok_and(|o| o.status.success())
        {
            errors.push("Could not create the private Python environment.".into());
        }
        if exe.exists()
            && !Command::new(exe)
                .creation_flags(0x08000000)
                .args([
                    "-I",
                    "-m",
                    "pip",
                    "--isolated",
                    "install",
                    "--disable-pip-version-check",
                    "--no-input",
                    "--upgrade",
                    "--force-reinstall",
                    "yt-dlp[default]",
                    "yt-dlp-ejs",
                ])
                .output()
                .is_ok_and(|o| o.status.success())
        {
            errors.push("Could not install the Python yt-dlp module from PyPI.".into());
        }
    }
    if !works("yt-dlp", &["--version"]) {
        progress("yt-dlp");
        if let Err(e) = install_package("yt-dlp.yt-dlp") {
            errors.push(e);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}
enum State {
    Checking,
    Installing(String),
    Verifying,
    Restart,
    Failed(String),
    Ready,
}
#[derive(Default)]
pub struct Setup {
    state: Option<State>,
    task: Option<Receiver<State>>,
}
impl Setup {
    pub fn run(&mut self, ctx: &Context) {
        if self.task.is_some() {
            return;
        }
        let restarted = self.state.is_none() && std::env::var_os("PLAYER888_SETUP_RESTART").is_some();
        self.state = Some(State::Checking);
        let (tx, rx) = channel();
        self.task = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let send = |state| {
                let _ = tx.send(state);
                ctx.request_repaint();
            };
            let items = missing();
            if items.is_empty() {
                send(State::Ready);
                return;
            }
            if restarted {
                send(State::Failed(format!("Still unavailable after restart: {}", items.join(", "))));
                return;
            }
            let error = install(&items, |name| send(State::Installing(name.to_owned())))
                .err().unwrap_or_default();
            send(State::Verifying);
            send(verified(&missing(), error));
        });
    }
    pub fn blocked(&mut self, ctx: &Context) -> bool {
        if let Some(rx) = &self.task {
            match rx.try_recv() {
                Ok(state) => {
                    let title = match &state {
                        State::Checking => "Checking playback tools".into(),
                        State::Installing(name) => format!("Installing {name}"),
                        State::Verifying => "Verifying installation".into(),
                        State::Restart => "Restarting".into(),
                        State::Failed(error) => error.lines().next().unwrap_or("Setup failed").to_owned(),
                        State::Ready => String::new(),
                    };
                    ctx.send_viewport_cmd(ViewportCommand::Title(if title.is_empty() {
                        APP_NAME.into()
                    } else { format!("{APP_NAME} — {title}") }));
                    if matches!(state, State::Ready | State::Failed(_) | State::Restart) {
                        self.task = None;
                    }
                    self.state = Some(state);
                }
                Err(TryRecvError::Disconnected) => {
                    self.task = None;
                    self.state = Some(State::Failed("Setup interrupted.".into()));
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if matches!(self.state, None | Some(State::Ready)) { return false; }
        ctx.request_repaint_after(Duration::from_millis(100));
        CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.30).min(180.));
                ui.heading("888Player");
                ui.add_space(12.);
                if let Some(State::Failed(error)) = &self.state {
                    ui.colored_label(Color32::LIGHT_RED, error);
                    ui.hyperlink_to(tr("Get App Installer (WinGet)"), "https://apps.microsoft.com/detail/9nblggh4nns1");
                    if ui.button(crate::tr("Retry")).clicked() { self.run(ctx); }
                } else {
                    ui.spinner();
                    match &self.state {
                        Some(State::Installing(name)) => ui.label(format!("{} {name}…",tr("Installing"))),
                        Some(State::Verifying) => ui.label(crate::tr("Verifying installation…")),
                        Some(State::Restart) => ui.label(crate::tr("Restarting 888Player…")),
                        _ => ui.label(crate::tr("Checking playback tools…")),
                    };
                    ui.weak(crate::tr("Missing tools install automatically via WinGet and PyPI. Windows may request permission."));
                }
                if ui.button(crate::tr("Exit")).clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            });
        });
        if matches!(self.state, Some(State::Restart)) {
            match std::env::current_exe().and_then(|exe| Command::new(exe)
                .env("PLAYER888_SETUP_RESTART", "1").spawn()) {
                Ok(_) => {
                    self.state = Some(State::Checking);
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                Err(e) => self.state = Some(State::Failed(format!("Restart failed: {e}"))),
            }
        }
        true
    }
    pub fn button(&mut self, ui: &mut Ui) {
        if ui.button(crate::tr("Playback tools")).clicked() {
            self.run(ui.ctx());
        }
    }
}

fn verified(items: &[&str], error: String) -> State {
    if items.is_empty() { State::Restart }
    else { State::Failed(format!("Unavailable: {}\n{error}", items.join(", "))) }
}

#[test]
#[ignore = "Checks installed playback tools without changing them"]
fn installed_tools_check() {
    let items=missing();
    assert!(items.is_empty(),"Missing: {items:?}");
}
#[test]
fn setup_requires_verified_tools() {
    assert!(matches!(verified(&["WebView2"], String::new()), State::Failed(_)));
    assert!(matches!(verified(&[], String::new()), State::Restart));
}

#[test]
fn setup_blocks_until_ready() {
    let ctx = Context::default();
    let (tx, rx) = channel();
    let mut setup = Setup { state: Some(State::Checking), task: Some(rx) };
    for state in [State::Checking, State::Installing("FFmpeg".into()), State::Verifying,
                  State::Failed("Network unavailable".into())] {
        tx.send(state).unwrap();
        let _ = ctx.run(RawInput::default(), |ctx| assert!(setup.blocked(ctx)));
    }
    let (tx, rx) = channel();
    setup.task = Some(rx);
    tx.send(State::Ready).unwrap();
    let _ = ctx.run(RawInput::default(), |ctx| assert!(!setup.blocked(ctx)));
}
