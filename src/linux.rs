use super::*;
use ring::{
    aead,
    rand::{SecureRandom, SystemRandom},
};
use std::{
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
};

pub fn prepare_data_dir() -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let dir = settings::location("");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

// Protect local records with an authenticated cipher and a per-user key.
pub fn protect(input: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
    let error = |e: std::io::Error| e.to_string();
    let dir = settings::location("");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .map_err(error)?;
    let path = dir.join("session.key");
    let rng = SystemRandom::new();
    if encrypt && !path.exists() {
        let mut bytes = [0u8; 32];
        rng.fill(&mut bytes)
            .map_err(|_| "Random generator failed")?;
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(mut file) => file.write_all(&bytes).map_err(error)?,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.to_string()),
        }
    }
    let bytes = fs::read(path).map_err(error)?;
    let key = aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_256_GCM, &bytes).map_err(|_| "Invalid local key")?,
    );
    let aad = aead::Aad::from(b"888Player Linux v1");
    if encrypt {
        let mut nonce = [0u8; 12];
        rng.fill(&mut nonce)
            .map_err(|_| "Random generator failed")?;
        let mut body = input.to_vec();
        key.seal_in_place_append_tag(aead::Nonce::assume_unique_for_key(nonce), aad, &mut body)
            .map_err(|_| "Encryption failed")?;
        let mut out = nonce.to_vec();
        out.extend(body);
        Ok(out)
    } else {
        if input.len() < 28 {
            return Err("Truncated local record".into());
        }
        let mut body = input[12..].to_vec();
        let nonce =
            aead::Nonce::try_assume_unique_for_key(&input[..12]).map_err(|_| "Invalid nonce")?;
        key.open_in_place(nonce, aad, &mut body)
            .map(|p| p.to_vec())
            .map_err(|_| "Local record authentication failed".into())
    }
}
pub mod desktop {
    use super::*;
    pub fn origin(ctx: &Context) -> Pos2 {
        ctx.input(|i| i.viewport().inner_rect.map(|r| r.min))
            .unwrap_or(Pos2::ZERO)
    }
    pub fn font_fallbacks(fonts: &mut FontDefinitions) {
        if let Ok(bytes) = fs::read("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf") {
            fonts
                .font_data
                .insert("dejavu".into(), FontData::from_owned(bytes));
            for family in fonts.families.values_mut() {
                family.push("dejavu".into());
            }
        }
    }
}
pub mod sticker {
    use super::*;
    #[derive(Default)]
    pub struct Sticker {
        texture: Option<TextureHandle>,
    }
    impl Sticker {
        pub fn hide(&mut self) {}
        pub fn draw(
            &mut self,
            ctx: &Context,
            i: usize,
            rect: Rect,
            frame: Option<&ColorImage>,
        ) -> Option<Pos2> {
            if let Some(img) = frame {
                if let Some(t) = &mut self.texture {
                    t.set(img.clone(), TextureOptions::LINEAR);
                } else {
                    self.texture = Some(ctx.load_texture(
                        format!("sticker-{i}"),
                        img.clone(),
                        TextureOptions::LINEAR,
                    ));
                }
            }
            let tex = self.texture.as_ref()?;
            let response = Area::new(Id::new(("linux-sticker", i)))
                .order(Order::Foreground)
                .fixed_pos(rect.min)
                .show(ctx, |ui| {
                    ui.add(Image::new((tex.id(), rect.size())).sense(Sense::drag()))
                })
                .inner;
            response
                .dragged()
                .then(|| (rect.min + response.drag_delta()) * ctx.pixels_per_point())
        }
    }
}
const SIGNIN:&str=include_str!("../tools/linux_signin.py");
const WEBKIT_MISSING:&str="Install WebKitGTK and Python GObject to open the sign-in window.";

fn webkit_available()->bool {
    // GI bindings belong to the distribution's Python, outside the yt-dlp venv.
    Command::new("/usr/bin/python3").args(["-I","-c",SIGNIN,"--probe"])
        .output().is_ok_and(|o|o.status.success())
}
fn install_webkit()->Result<(),String> {
    let packages:&[&str]=if std::path::Path::new("/usr/bin/apt-get").is_file(){
        &["/usr/bin/apt-get","install","-y","python3-gi","gir1.2-gtk-3.0","gir1.2-webkit2-4.1"]
    }else if std::path::Path::new("/usr/bin/dnf").is_file(){
        &["/usr/bin/dnf","install","-y","python3-gobject","webkit2gtk4.1"]
    }else if std::path::Path::new("/usr/bin/pacman").is_file(){
        &["/usr/bin/pacman","-S","--needed","--noconfirm","python-gobject","webkit2gtk-4.1"]
    }else{return Err(WEBKIT_MISSING.into())};
    let installed=Command::new("/usr/bin/pkexec").args(packages)
        .stdin(std::process::Stdio::null()).status().is_ok_and(|s|s.success());
    if installed && webkit_available(){Ok(())}else{Err(WEBKIT_MISSING.into())}
}

pub fn verify_login(cancel:&Receiver<()>, mut verify:impl FnMut()->Result<String,String>)->Result<String,String>{
    for delay in [1,2] {
        match verify() {
            Ok(name)=>return Ok(name),
            Err(e) if matches!(e.as_str(),"Sign in again to YouTube Music"|"Invalid session headers")=>return Err(e),
            Err(_)=>()
        }
        if !matches!(cancel.recv_timeout(Duration::from_secs(delay)),Err(RecvTimeoutError::Timeout)){
            return Err("Sign-in cancelled".into())
        }
    }
    verify().map_err(|e|format!("{} {}",tr("YouTube Music could not confirm the browser session:"),tr(&e)))
}

#[test]
fn linux_login_validation(){
    let (tx,rx)=channel();
    let mut count=0;
    let name=verify_login(&rx,||{
        count+=1;
        if count==1 {Err("No active YouTube Music account".into())} else {Ok("Demo".into())}
    });
    assert_eq!(name.unwrap(),"Demo");
    tx.send(()).unwrap();
    assert_eq!(verify_login(&rx,||Err("offline".into())).unwrap_err(),"Sign-in cancelled");
}

#[test]
#[ignore = "Interactive Debian VM only; no session saved"]
fn interactive_google_window(){
    let (_tx,rx)=channel();
    let result=login_window(&rx).and_then(|mut source|{
        verify_login(&rx,||music::account(&mut source,Some("YouTube Music")))
    });
    let message=match result {
        Ok(_)=>"YouTube Music confirmó la sesión. Prueba completada sin guardar la cuenta.".to_owned(),
        Err(e)=>format!("No se pudo confirmar la sesión: {}",e.chars().take(240).collect::<String>())
    };
    let mut dialog=Command::new("/usr/bin/python3").args(["-I","-c",r#"
import sys,gi
gi.require_version("Gtk","3.0")
from gi.repository import Gtk
d=Gtk.MessageDialog(text="888Player · Prueba de sesión", buttons=Gtk.ButtonsType.CLOSE)
d.format_secondary_text(sys.stdin.read())
d.run()
"#]).stdin(std::process::Stdio::piped()).spawn().unwrap();
    std::io::Write::write_all(&mut dialog.stdin.take().unwrap(),message.as_bytes()).unwrap();
    let _=dialog.wait();
}

pub fn login_window(cancel:&Receiver<()>)->Result<Value,String> {
    use std::{io::Read,process::Stdio};
    if !webkit_available(){install_webkit()?;}
    if !matches!(cancel.try_recv(),Err(TryRecvError::Empty)){return Err("Sign-in cancelled".into())}
    let mut child=Command::new("/usr/bin/python3")
        .args(["-I","-c",SIGNIN,"--player"])
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(|_|WEBKIT_MISSING)?;
    let pipe=child.stdout.take().unwrap();
    let reader=std::thread::spawn(move||{
        let mut bytes=Vec::new();
        pipe.take(128*1024).read_to_end(&mut bytes).map(|_|bytes)
    });
    let start=Instant::now();
    let status=loop {
        if let Some(status)=child.try_wait().map_err(|e|e.to_string())? {break status}
        if !matches!(cancel.recv_timeout(Duration::from_millis(100)),Err(RecvTimeoutError::Timeout))
            || start.elapsed()>Duration::from_secs(600) {
            let _=child.kill();
            let _=child.wait();
            return Err("Sign-in cancelled".into())
        }
    };
    match status.code() {
        Some(0)=>(),
        Some(10)=>return Err(WEBKIT_MISSING.into()),
        Some(12)=>return Err("Sign-in cancelled".into()),
        Some(13)=>{
            let detail=reader.join().ok().and_then(Result::ok)
                .and_then(|b|serde_json::from_slice::<Value>(&b).ok()).unwrap_or_default();
            let category=detail["category"].as_str().filter(|s|matches!(*s,
                "tls"|"resolver"|"policy"|"network"|"soup"|"io-error")).unwrap_or("webkit");
            let code=detail["code"].as_i64().unwrap_or_default();
            return Err(format!("{} ({category}: {code})",tr("Could not load the Google sign-in page.")))
        }
        _=>return Err("Could not open the sign-in window. Check WebKitGTK and your graphical desktop.".into())
    }
    let bytes=reader.join().ok().and_then(Result::ok).ok_or("Could not read the sign-in result")?;
    serde_json::from_slice(&bytes).map_err(|_|"Could not read the sign-in result".into())
}
pub mod setup {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    pub fn path() -> Option<std::ffi::OsString> {
        let home=PathBuf::from(std::env::var_os("HOME")?);
        let mut dirs=vec![PathBuf::from("/usr/lib/player888/bin"),settings::location("runtime/bin"),settings::location("runtime/node_modules/.bin"),
            home.join(".local/share/888Player-tools/bin"),home.join(".deno/bin"),home.join(".local/bin")];
        dirs.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).filter(|p|p.is_absolute()));
        std::env::join_paths(dirs).ok()
    }
    pub fn resolve(name: &str) -> Option<PathBuf> {
        if name=="python3" && std::path::Path::new("/usr/lib/player888/python/yt_dlp").is_dir(){
            return Some(PathBuf::from("/usr/bin/python3"));
        }
        std::env::split_paths(&path()?)
            .filter(|d| d.is_absolute())
            .map(|d| d.join(name))
            .find(|p| p.metadata().is_ok_and(|m|m.is_file() && m.permissions().mode()&0o111!=0))
    }
    fn module_ok()->bool {
        cmd("python3").args(["-I","-c","import sys; sys.path.insert(0,'/usr/lib/player888/python'); import yt_dlp, yt_dlp_ejs"]).output().is_ok_and(|o|o.status.success())
    }
    fn run(command:&mut Command,step:&str)->Result<(),String> {
        let status=command.stdin(std::process::Stdio::null()).status()
            .map_err(|e|format!("{step}: {e}"))?;
        if status.success(){Ok(())}else{Err(format!("{step}: {status}"))}
    }
    fn repair()->Result<(),String>{
        if !webkit_available(){install_webkit()?;}
        let dir=settings::location("runtime");
        let system=["ffmpeg","ffprobe","python3","curl","zenity","xdg-open"].iter().any(|n|resolve(n).is_none());
        let need_python=resolve("yt-dlp").is_none() || !module_ok();
        let need_deno=resolve("deno").is_none();
        let venv=dir.join("bin/python3");
        let create=||run(cmd("python3").args(["-I","-m","venv"]).arg(&dir),"python3 -m venv");
        let need_venv=need_python && create().is_err();
        if system || need_venv || (need_deno && resolve("npm").is_none()) {
            let (manager,args):(&str,&[&str])=if std::path::Path::new("/usr/bin/apt-get").is_file(){
                ("/usr/bin/apt-get",&["install","-y","ffmpeg","curl","python3","python3-venv","zenity","xdg-utils"])
            }else if std::path::Path::new("/usr/bin/dnf").is_file(){
                ("/usr/bin/dnf",&["install","-y","ffmpeg-free","curl","python3","python3-pip","zenity","xdg-utils"])
            }else if std::path::Path::new("/usr/bin/pacman").is_file(){
                ("/usr/bin/pacman",&["-S","--needed","--noconfirm","ffmpeg","curl","python","python-pip","zenity","xdg-utils"])
            }else{return Err("Install the missing system packages with your distribution's package manager.".into())};
            let mut install=Command::new("/usr/bin/pkexec");
            install.arg(manager).args(args);
            if need_deno && resolve("npm").is_none(){install.arg("npm");}
            run(&mut install,"pkexec: system packages")?;
        }
        if need_python {
            if need_venv {create()?;}
            run(Command::new(venv).args(["-I","-m","pip","--isolated","install","--upgrade","yt-dlp[default]","yt-dlp-ejs"]),"pip: yt-dlp")?;
            if !module_ok(){return Err("Python: yt_dlp, yt_dlp_ejs".into())}
        }
        if need_deno {
            run(Command::new(resolve("npm").ok_or("npm")?).arg("--prefix").arg(&dir)
                .args(["install","--no-audit","--no-fund","deno@2"]),"npm: deno")?;
        }
        Ok(())
    }
    #[derive(Default)]
    pub struct Setup {
        checked: bool,
        open: bool,
        missing: Vec<&'static str>,
        task:Option<Receiver<Result<(),String>>>,
        error:String,
    }
    impl Setup {
        pub fn button(&mut self, ui: &mut Ui) {
            if ui.button(crate::tr("Playback tools")).clicked() {
                self.checked = false;
                self.open = true;
            }
        }
        pub fn show(&mut self, ctx: &Context) {
            if let Some(task)=&self.task {
                if let Some(result)=match task.try_recv(){
                    Ok(r)=>Some(r),Err(TryRecvError::Disconnected)=>Some(Err("Setup interrupted".into())),_=>None
                } {
                    self.error=result.err().unwrap_or_default();
                    self.task=None;
                    self.checked=false;
                    self.open=true;
                }
            }
            if !self.checked {
                self.checked = true;
                self.missing = [
                    "ffmpeg", "ffprobe", "yt-dlp", "curl", "python3", "deno", "zenity", "xdg-open",
                ]
                .into_iter()
                .filter(|n| resolve(n).is_none())
                .collect();
                if !module_ok(){self.missing.push("Python: yt_dlp, yt_dlp_ejs");}
                if !webkit_available(){self.missing.push("WebKitGTK + Python GObject");}
                self.open |= !self.missing.is_empty();
            }
            Window::new(tr("Playback tools")).open(&mut self.open).show(ctx,|ui|{
                if self.missing.is_empty(){ui.label(tr("Playback tools found."));}
                else{ui.label(format!("{}: {}",tr("Missing"),self.missing.join(", ")));}
                if self.task.is_some(){ui.spinner();ui.label(tr("Installing playback tools…"));return;}
                if !self.error.is_empty(){ui.colored_label(Color32::LIGHT_RED,tr(&self.error));}
                if !self.missing.is_empty() {
                    ui.label(tr("Repairs use your system package manager, pip and npm. Linux may ask for permission."));
                    if ui.button(tr("Repair playback tools")).clicked() {
                        let (tx,rx)=channel();
                        self.task=Some(rx);
                        let ctx=ctx.clone();
                        std::thread::spawn(move||{let _=tx.send(repair());ctx.request_repaint();});
                    }
                }
                if ui.button(tr("Check again")).clicked(){self.checked=false;}
            });
        }
    }
}
pub mod chooser {
    use super::*;
    fn dialog(args: &[&str]) -> Option<String> {
        let out = Command::new("zenity")
            .arg("--file-selection")
            .args(args)
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let path = String::from_utf8(out.stdout)
            .ok()?
            .trim_end_matches('\n')
            .to_owned();
        (!path.is_empty()).then_some(path)
    }
    pub fn choose_json(target: &mut String) {
        if let Some(p) = dialog(&["--file-filter=*.json"]) {
            *target = p;
        }
    }
    pub fn choose_asset(target: &mut String) {
        if let Some(p) = dialog(&[]) {
            *target = p;
        }
    }
    pub fn choose_dir() -> Option<String> {
        dialog(&["--directory"])
    }
    fn choose(target: &mut String, _save: bool, _kind: &str) {
        if let Some(p) = dialog(&["--save", "--confirm-overwrite", "--filename=theme.json"]) {
            *target = p;
        }
    }
    pub fn save_json(v: &Value) -> String {
        let mut p = String::new();
        choose(&mut p, true, "JSON files\0*.json\0\0");
        if p.is_empty() {
            return String::new();
        }
        match std::fs::write(&p, serde_json::to_vec_pretty(v).unwrap()) {
            Ok(_) => format!("Saved {p}"),
            Err(e) => e.to_string(),
        }
    }
    pub fn load_json() -> Result<Option<(PathBuf, Value)>, String> {
        let mut p = String::new();
        choose_json(&mut p);
        if p.is_empty() {
            return Ok(None);
        }
        let buf = std::fs::read(&p).map_err(|e| e.to_string())?;
        let v = serde_json::from_slice(&buf).map_err(|e| e.to_string())?;
        Ok(Some((PathBuf::from(p), v)))
    }
}
