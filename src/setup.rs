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
    dirs.push(local().join("Microsoft/WinGet/Links"));
    dirs.insert(1, local().join("Programs/Python/Python312"));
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
    resolve(name).is_some()
        && cmd(name)
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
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
    if wry::webview_version().is_err() {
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
    if !works("python", &["-P", "-c", "import yt_dlp"]) {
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
            "WinGet could not install {id} ({}). Restart 888Player and recheck.",
            result.status
        ))
    }
}
fn install() -> Result<(), String> {
    let items = missing();
    let mut errors = Vec::new();
    for (name, id) in [
        ("WebView2", "Microsoft.EdgeWebView2Runtime"),
        ("FFmpeg + ffprobe", "Gyan.FFmpeg"),
        ("Deno", "DenoLand.Deno"),
        ("Python 3.12", "Python.Python.3.12"),
    ] {
        if items.contains(&name) {
            if let Err(e) = install_package(id) {
                errors.push(e);
            }
        }
    }
    if python() && !works("python", &["-P", "-c", "import yt_dlp"]) {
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
                    "yt-dlp[default]",
                ])
                .output()
                .is_ok_and(|o| o.status.success())
        {
            errors.push("Could not install the Python yt-dlp module from PyPI.".into());
        }
    }
    if !works("yt-dlp", &["--version"]) {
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
#[derive(Default)]
pub struct Setup {
    started: bool,
    open: bool,
    status: String,
    task: Option<Receiver<(Vec<&'static str>, String)>>,
    items: Vec<&'static str>,
}
impl Setup {
    fn run(&mut self, ctx: &Context, installing: bool) {
        if self.task.is_some() {
            return;
        }
        self.started = true;
        self.status = if installing {
            "Installing missing tools…"
        } else {
            "Checking playback tools…"
        }
        .into();
        let (tx, rx) = channel();
        self.task = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let error = if installing {
                install().err().unwrap_or_default()
            } else {
                String::new()
            };
            let items = missing();
            let _ = tx.send((items, error));
            ctx.request_repaint();
        });
    }
    pub fn show(&mut self, ctx: &Context) {
        if !self.started {
            self.run(ctx, false);
        }
        if let Some(rx) = &self.task {
            match rx.try_recv() {
                Ok((items, error)) => {
                    self.task = None;
                    self.items = items;
                    self.open |= !self.items.is_empty();
                    self.status = if self.items.is_empty() {
                        "Playback tools are ready.".into()
                    } else {
                        error
                    };
                }
                Err(TryRecvError::Disconnected) => {
                    self.task = None;
                    self.open = true;
                    self.status = "Check interrupted. Try again.".into();
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if !self.open {
            return;
        }
        let mut open = true;
        Window::new("Playback tools").open(&mut open).default_width(420.).show(ctx,|ui|{
            if !self.items.is_empty(){
                ui.label(format!("Missing or unavailable: {}", self.items.join(", ")));
                ui.label("FFmpeg plays audio. yt-dlp and Deno resolve streams. Python supports videos requiring sign-in.");
                ui.label("Install via WinGet and PyPI. Windows may ask for permission for WebView2. This accepts the listed packages’ licenses and WinGet source agreements. Internet required.");
            }
            ui.label(&self.status);
            if self.task.is_some(){ui.spinner();}else{
                ui.horizontal(|ui|{
                    if !self.items.is_empty() && ui.button("Install missing tools").clicked(){self.run(ctx,true);}
                    if ui.button("Check again").clicked(){self.run(ctx,false);}
                });
                ui.hyperlink_to("Get App Installer (WinGet)","https://apps.microsoft.com/detail/9nblggh4nns1");
            }
        });
        self.open = open;
    }
    pub fn button(&mut self, ui: &mut Ui) {
        if ui.button("Playback tools").clicked() {
            self.open = true;
            self.run(ui.ctx(), false);
        }
    }
}
