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
pub mod setup {
    use super::*;
    pub fn path() -> Option<std::ffi::OsString> {
        std::env::var_os("PATH")
    }
    pub fn resolve(name: &str) -> Option<PathBuf> {
        std::env::split_paths(&path()?)
            .filter(|d| d.is_absolute())
            .map(|d| d.join(name))
            .find(|p| p.is_file())
    }
    #[derive(Default)]
    pub struct Setup {
        checked: bool,
        open: bool,
        missing: Vec<&'static str>,
    }
    impl Setup {
        pub fn button(&mut self, ui: &mut Ui) {
            if ui.button(crate::tr("Playback tools")).clicked() {
                self.checked = false;
                self.open = true;
            }
        }
        pub fn show(&mut self, ctx: &Context) {
            if !self.checked {
                self.checked = true;
                self.missing = [
                    "ffmpeg", "ffprobe", "yt-dlp", "curl", "python3", "deno", "zenity",
                ]
                .into_iter()
                .filter(|n| resolve(n).is_none())
                .collect();
                self.open |= !self.missing.is_empty();
            }
            Window::new("Playback tools").open(&mut self.open).show(ctx,|ui|{
                if self.missing.is_empty(){ui.label("Playback tools found.");}
                else{ui.label(format!("Missing: {}",self.missing.join(", ")));}
                ui.label("Use your distribution package manager. Authenticated streams also require the yt-dlp Python module.");
                if ui.button("Check again").clicked(){self.checked=false;}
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
