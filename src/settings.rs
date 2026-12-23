use super::*;
use serde_json::json;
use std::{fs, io::Write, path::Path};
#[cfg(target_os="linux")]
pub fn location(file: &str) -> PathBuf {
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p|p.is_absolute())
        .unwrap_or_else(||PathBuf::from(std::env::var_os("HOME").expect("HOME")).join(".local/share"))
        .join("888Player").join(file)
}
#[cfg(windows)]
pub fn location(file: &str) -> PathBuf {
    let base = PathBuf::from(
        std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .expect("Windows app data directory"),
    )
    .join("888Player");
    if matches!(file, "preferences.dat" | "google.dat" | "lastfm.dat" | "LastFmWeb") {
        static PROFILE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        return PROFILE.get_or_init(|| stable_profile(&base.join("profiles"))).join(file);
    }
    base.join(file)
}
#[cfg(windows)]
fn stable_profile(root: &Path) -> PathBuf {
    // Keep using the selected encrypted directory even if the executable moves.
    let marker = root.join("active-profile");
    let valid = |key: &str| key == "default" || (key.len()==32 && key.bytes().all(|b|b.is_ascii_hexdigit()));
    if let Ok(key) = fs::read_to_string(&marker) {
        if valid(key.trim()) && root.join(key.trim()).is_dir() { return root.join(key.trim()); }
    }
    let exe = std::env::current_exe().expect("Windows executable path");
    let digest = ring::digest::digest(&ring::digest::SHA256, exe.as_os_str().as_encoded_bytes());
    let current: String = digest.as_ref()[..16].iter().map(|b| format!("{b:02x}")).collect();
    // Prefer the existing installation. Never merge credentials across profiles.
    let key = fs::read_dir(root).into_iter().flatten().flatten().filter_map(|entry| {
        let key=entry.file_name().into_string().ok()?;
        if !valid(&key) || !entry.file_type().ok()?.is_dir() { return None; }
        let dir=entry.path();
        let time=["preferences.dat","sessions.dat","google.dat","lastfm.dat"].into_iter()
            .filter_map(|name| dir.join(name).metadata().ok()?.modified().ok()).max()?;
        Some((key==current,dir.join("preferences.dat").is_file(),time,key))
    }).max().map(|(_,_,_,key)|key).unwrap_or_else(||"default".into());
    if fs::create_dir_all(root.join(&key)).is_ok() {
        let tmp=root.join(format!("active-profile-{}.tmp",std::process::id()));
        if fs::write(&tmp,&key).is_ok() { let _=fs::rename(tmp,marker); }
    }
    root.join(key)
}
pub fn read(path: &Path) -> Result<Value, String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let clear = google::protect(&bytes, false)?;
    serde_json::from_slice(&clear).map_err(|_| "Invalid saved settings".into())
}
pub fn write(path: &Path, value: &Value) -> Result<(), String> {
    let data = google::protect(&serde_json::to_vec(value).map_err(|e| e.to_string())?, true)?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = (|| -> std::io::Result<()> {
        fs::create_dir_all(path.parent().unwrap())?;
        let mut out = fs::File::create(&tmp)?;
        out.write_all(&data)?;
        out.sync_all()?;
        drop(out);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result.map_err(|e| e.to_string())
}
#[derive(Default)]
pub struct Settings {
    pub data: Value,
    pub size: [f32; 2],
    file: Option<PathBuf>,
    last: Value,
    saved_account: Value,
    pub(super) changed: Option<Instant>,
    pub error: String,
}
impl Settings {
    // Keep sessions independent of UI preferences and of the executable path.
    // The presence of an empty/signed-out account is intentional.
    fn sessions(file: &Path) -> PathBuf {
        if file.file_name().is_some_and(|s|s=="preferences.dat") {
            file.with_file_name("sessions.dat")
        } else { file.with_extension("sessions.dat") }
    }
    fn read_profile(file:&Path)->Result<Value,String> {
        let mut data=if file.try_exists().map_err(|e|e.to_string())? {
            read(file)?
        } else {json!({})};
        if !data.is_object() {return Err("Invalid preferences".into())}
        let sessions=Self::sessions(file);
        if sessions.try_exists().map_err(|e|e.to_string())? {
            let account=read(&sessions)?;
            if !account.is_object(){return Err("Invalid saved accounts".into())}
            data["account"]=account;
        }
        Ok(data)
    }
    pub fn load(file: PathBuf) -> Self {
        let mut result = Self::default();
            match Self::read_profile(&file) {
                Ok(v) if v.is_object() => result.data = v,
                _ => {
                    result.error =
                        "Cannot read local settings. Saving disabled to protect the original file."
                            .into();
                    return result;
                }
            }
        if result.data["account"].is_object() && !Self::sessions(&file).exists() {
            result.changed=Some(Instant::now());
        }
        result.saved_account = result.data["account"].clone();
        result.file = Some(file);
        result
    }
    fn save(&mut self) -> Result<(), String> {
        let file = self.file.as_ref().unwrap();
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let lock = fs::OpenOptions::new().create(true).truncate(false).read(true).write(true)
            .open(file.with_extension("lock")).map_err(|e| e.to_string())?;
        lock.try_lock().map_err(|e| e.to_string())?;
        let sessions=Self::sessions(file);
        if file.try_exists().map_err(|e| e.to_string())? || sessions.exists() {
            let disk = Self::read_profile(file)?;
            if !disk.is_object() { return Err("Invalid preferences; original file preserved.".into()); }
            if disk["account"] != self.saved_account && disk["account"] != self.data["account"] {
                if self.data["account"] != self.saved_account {
                    return Err("Account changed in another window. Reopen before editing accounts.".into());
                }
                // This instance has stale credentials. Keep its original baseline
                // so further volume/theme changes cannot revert a newer login.
                let mut merged = self.data.clone();
                merged["account"] = disk["account"].clone();
                if sessions.exists() {merged.as_object_mut().unwrap().remove("account");}
                return write(file, &merged);
            }
        }
        let mut prefs=self.data.clone();
        if self.data["account"].is_object() {
            if self.saved_account!=self.data["account"] || !sessions.exists() {
                write(&sessions,&self.data["account"])?;
            }
            prefs.as_object_mut().unwrap().remove("account");
        }
        self.saved_account = self.data["account"].clone();
        write(file, &prefs)?;
        Ok(())
    }
    pub fn theme(&self) -> theme::Theme {
        if let Some(name) = self.data["theme"].as_str() {
            if theme_picker::hidden(name) || theme_picker::default_alias(name) {return theme::Theme::load("DefaultTheme");}
            if !name.contains(['/', '\\', ':'])
                && name != ".."
                && theme::root()
                    .join("themes")
                    .join(name)
                    .join("theme.json")
                    .is_file()
            {
                return theme::Theme::load(name);
            }
        }
        theme::Theme::active()
    }
    pub fn install_layout(&mut self) {
        if self.data["layout_101"] == true { return; }
        self.data["layout_101"] = true.into();
        self.changed=Some(Instant::now());
        if !self.data["size"].is_array() { self.data["size"] = json!([1364,838]); }
        if self.data["shared_video_layout"].is_object() { return; }
        self.data["shared_video_layout"] = json!({
            "width":1364,"height":838,"dx":980,"dy":414,"w":384,"h":288
        });
        self.changed = Some(Instant::now());
    }
    pub fn dimensions(&self, t: &theme::Theme) -> [f32; 2] {
        let win = &t.data["ventana"];
        let dim = |i: usize, k: &str, fallback: f64| {
            self.data["size"][i]
                .as_f64()
                .or(win[k].as_f64())
                .unwrap_or(fallback) as f32
        };
        [
            dim(0, "ancho", 1000.).clamp(480., 10000.),
            dim(1, "alto", 650.).clamp(320., 10000.),
        ]
    }
}
impl Player {
    pub fn restore_preferences(&mut self) {
        if !self.settings.data["shared_video_layout"].is_object() {
            let aero=theme::read_data("Frutiger Aero");
            self.settings.data["shared_video_layout"]=aero_layout(&self.settings.data,&aero);
            self.settings.changed=Some(Instant::now());
        }
        if self.settings.data["motion_defaults_v2"] != true {
            if let Some(themes) = self.settings.data["custom"].as_object_mut() {
                for (name, custom) in themes {
                    if !presets::animated(name) && custom["fondo"]["animated_controls"] == true {
                        custom["fondo"]["animated_controls"] = false.into();
                    }
                }
            }
            self.settings.data["motion_defaults_v2"] = true.into();
            self.settings.changed = Some(Instant::now());
        }
        if self.settings.data["grid_default_v1"] != true {
            if let Some(themes)=self.settings.data["custom"].as_object_mut() {
                for (name,custom) in themes {
                    if custom["lista"].is_object() {
                        custom["lista"]["vista_playlists"]="grid".into();
                    }
                    if name=="Frutiger Aero" && custom["fondo"]["modo"]=="degradado" && custom["fondo"]["color"]=="#a8e8ff" {
                        custom["fondo"]["modo"]="imagen".into();
                        custom["fondo"]["imagen_path"]="loop.gif".into();
                    }
                }
            }
            self.settings.data["grid_default_v1"]=true.into();
            self.settings.changed=Some(Instant::now());
        }
        let v = &self.settings.data;
        self.volume = v["volume"]
            .as_f64()
            .unwrap_or(self.volume as f64)
            .clamp(0., 100.) as f32;
        self.repeat = v["repeat"].as_u64().unwrap_or(self.repeat as u64).min(2) as usize;
        self.shuffle = v["shuffle"].as_bool().unwrap_or(self.shuffle);
        self.radio_unheard = v["radio_unheard"].as_bool().unwrap_or(self.radio_unheard);
        self.account.restore_preferences(&v["account"]);
        if !self.settings.data["quality"].is_object(){
            let v=&self.settings.data["custom"][&self.theme.name]["video_panel"];
            self.settings.data["quality"]=json!({"fps":60,"res_h":v["res_h"].as_u64().unwrap_or(360),"res_w":v["res_w"].as_u64().unwrap_or(640)});
            self.settings.changed=Some(Instant::now());
        }
        self.apply_customization();
    }
    pub fn apply_customization(&mut self) {
        let v = &self.settings.data["themes"][&self.theme.name];
        if let Some(config) = self.settings.data["custom"][&self.theme.name].as_object() {
            let mut t = self.theme.data.clone();
            for (k, val) in config {
                t[k] = val.clone()
            }
            self.theme = theme::Theme::from_data(&self.theme.name, t)
        }
        apply_quality(&mut self.theme.data,&self.settings.data);
        apply_layout(&mut self.theme.data,&self.settings.data["shared_video_layout"]);
        self.theme.opacity = v["opacity"]
            .as_u64()
            .unwrap_or(self.theme.opacity as u64)
            .min(255) as u8;
        self.theme.stickers = v["stickers"].as_bool().unwrap_or(self.theme.stickers);
        self.theme.row = v["row"]
            .as_f64()
            .unwrap_or(self.theme.row as f64)
            .clamp(40., 1100.) as f32;
    }
    pub fn persist(&mut self, force: bool) {
        if self.settings.file.is_none() {
            return;
        }
        let s = &mut self.settings;
        let last = &s.last;
        let visual = &s.data["themes"][&self.theme.name];
        let account_changed = !self.account.matches_preferences(&last["account"]);
        if account_changed || last["volume"].as_f64() != Some(self.volume as f64)
            || last["repeat"] != self.repeat || last["shuffle"] != self.shuffle
            || last["radio_unheard"] != self.radio_unheard || last["theme"] != self.theme.name
            || last["size"][0].as_f64() != Some(s.size[0] as f64)
            || last["size"][1].as_f64() != Some(s.size[1] as f64)
            || visual["opacity"] != self.theme.opacity || visual["stickers"] != self.theme.stickers
            || visual["row"].as_f64() != Some(self.theme.row as f64)
        {
            let prefs = json!({"volume":self.volume,"repeat":self.repeat,"shuffle":self.shuffle,"radio_unheard":self.radio_unheard,"size":s.size,"theme":self.theme.name});
            for (k, v) in prefs.as_object().unwrap() {
                s.last[k] = v.clone();
                s.data[k] = v.clone();
            }
            if account_changed {
                s.last["account"] = self.account.preferences();
                s.data["account"] = s.last["account"].clone();
            }
            s.data["themes"][&self.theme.name] = json!({"opacity":self.theme.opacity,"row":self.theme.row,"stickers":self.theme.stickers});
            s.changed = Some(Instant::now())
        }
        if s.changed
            .is_some_and(|t| force || t.elapsed() >= Duration::from_millis(400))
        {
            match s.save() {
                Ok(()) => {
                    s.changed = None;
                    s.error.clear()
                }
                Err(e) => {
                    // Retry transient write failures, including on exit.
                    s.changed = Some(Instant::now());
                    s.error = format!("Could not save settings: {e}")
                }
            }
        }
    }
}
#[test]
fn stale_window_preserves_new_login_and_signout() {
    let path = std::env::temp_dir().join(format!("888-stale-{}.dat", std::process::id()));
    let mut a = Settings::load(path.clone());
    a.data = json!({"account":{"active":0}});
    a.save().unwrap();
    let mut b = Settings::load(path.clone());
    for active in [json!(1), Value::Null] {
        a.data["account"]["active"] = active.clone();
        a.save().unwrap();
        b.data["volume"] = json!(40);
        b.save().unwrap();
        assert_eq!(Settings::load(path.clone()).data["account"]["active"], active);
    }
    fs::remove_file(Settings::sessions(&path)).unwrap();
    fs::remove_file(path.with_extension("lock")).unwrap();
    fs::remove_file(path).unwrap();
}
#[test]
fn session_migration_respects_signout_after_reset() {
    let dir=std::env::temp_dir().join(format!("888-migrate-{}",std::process::id()));
    let path=dir.join("preferences.dat");
    let old=json!({"auto":true,"active":0,"saved":[{"name":"Offline","oauth":{"refresh_token":"synthetic"}}]});
    write(&path,&json!({"account":old,"volume":40})).unwrap();
    let mut prefs=Settings::load(path.clone());
    assert_eq!(prefs.data["account"],old);
    prefs.save().unwrap();
    assert!(read(&path).unwrap()["account"].is_null());
    fs::remove_file(&path).unwrap();
    let mut next=Settings::load(path.clone());
    assert_eq!(next.data["account"],old);
    next.data["account"]["active"]=Value::Null;
    next.save().unwrap();
    fs::remove_file(&path).unwrap();
    assert!(Settings::load(path).data["account"]["active"].is_null());
    fs::remove_dir_all(dir).unwrap();
}
#[test]
#[ignore = "manual benchmark, synthetic profile only"]
fn unchanged_preferences_benchmark() {
    let mut p = Player::default();
    p.settings.file = Some(std::env::temp_dir().join(format!("bench888-{}.dat",std::process::id())));
    p.account.restore_preferences(&json!({"saved":[{"music":{"cookie":"x".repeat(8192)}}]}));
    p.persist(false);
    let start = Instant::now();
    for _ in 0..10000 {
        std::hint::black_box(&mut p).persist(false);
    }
    p.settings.file = None;
    println!("10000 unchanged frames: {:?}", start.elapsed());
}

#[cfg(windows)]
#[test]
fn encrypted_restart() {
    let path = std::env::temp_dir().join(format!("oyt-{}-settings.dat", std::process::id()));
    let mut p = Player::default();
    p.settings = Settings::load(path.clone());
    p.settings.size = [1111., 622.];
    p.theme.name = "test".into();
    p.theme.row = 71.;
    p.theme.opacity = 89;
    p.volume = 42.;
    p.repeat = 2;
    p.shuffle = true;
    p.account.cookies = "test-session.json".into();
    p.account.json = true;
    p.persist(true);
    p.settings.data["settings_font_size"] = json!(22);
    p.settings.data["language"] = json!("es");
    p.settings.data["art_background"] = json!(true);
    p.settings.data["artwork_by_theme"]["test"]["art_color"] = json!("#785240");
    p.settings.data["artwork_by_theme"]["test"]["art_opacity"] = json!(0.39);
    p.theme.name = "another".into();
    p.settings.data["artwork_by_theme"]["another"] = json!({"art_color":"#abcdef","art_opacity":0.07});
    p.persist(true);
    p.theme.name = "test".into();
    p.volume = 43.1;
    p.persist(true);
    drop(p);
    let mut restored = Player::default();
    restored.theme.name = "test".into();
    restored.settings = Settings::load(path.clone());
    restored.restore_preferences();
    assert_eq!(restored.settings.data["settings_font_size"], 22);
    assert_eq!(restored.settings.data["language"], "es");
    assert_eq!(restored.settings.data["art_background"], true);
    assert_eq!(restored.settings.data["artwork_by_theme"]["test"]["art_color"], "#785240");
    assert_eq!(restored.settings.data["artwork_by_theme"]["test"]["art_opacity"], 0.39);
    assert_eq!(restored.settings.data["artwork_by_theme"]["another"]["art_opacity"], 0.07);
    assert_eq!(restored.volume, 43.1);
    assert_eq!(restored.repeat, 2);
    assert!(restored.shuffle);
    assert_eq!(restored.theme.row, 71.);
    assert_eq!(restored.theme.opacity, 89);
    assert_eq!(restored.account.cookies, "test-session.json");
    assert!(restored.account.json);
    assert!(!String::from_utf8_lossy(&fs::read(&path).unwrap()).contains("test-session"));
    restored.settings.file = None;
    fs::remove_file(path).unwrap();
}

pub const GEOMETRY: [&str;4]=["dx","dy","w","h"];

fn aero_layout(settings:&Value,aero:&Value)->Value {
    let custom=&settings["custom"]["Frutiger Aero"];
    let saved=&settings["video_reference"]["Frutiger Aero"];
    let defaults:Value=serde_json::from_str(include_str!("default-theme.json")).unwrap();
    let mut layout=json!({});
    for (field,key) in [("dx","dx"),("dy","dy"),("w","w"),("h","h"),("width","ancho"),("height","alto")] {
        let group=if field==key {"video_panel"} else {"ventana"};
        layout[field]=[custom,aero,&defaults].iter().map(|d|&d[group][key]).find(|v|v.is_number()).unwrap().clone();
    }
    if GEOMETRY.iter().all(|k|saved[*k]==layout[*k]) {
        for k in ["width","height"] {
            if saved[k].as_f64().unwrap_or_default()>0. {layout[k]=saved[k].clone();}
        }
    }
    layout
}

pub fn apply_layout(data:&mut Value,layout:&Value) {
    for k in GEOMETRY {
        if layout[k].is_number() {data["video_panel"][k]=layout[k].clone();}
    }
}

#[test]
fn shared_video_uses_aero_placement() {
    let prefs=json!({"custom":{"Frutiger Aero":{"video_panel":{"dx":57,"dy":123,"w":500,"h":400}}},"video_reference":{"Frutiger Aero":{"dx":57,"dy":123,"w":500,"h":400,"width":1500,"height":920}}});
    let layout=aero_layout(&prefs,&Value::Null);
    assert_eq!(layout["width"],1500);
    let mut other=json!({"video_panel":{"w":100,"visible":false,"fps":30}});
    apply_layout(&mut other,&layout);
    assert_eq!(other["video_panel"],json!({"dx":57,"dy":123,"w":500,"h":400,"visible":false,"fps":30}));
}

pub fn apply_quality(theme:&mut Value,prefs:&Value){
    for k in ["fps","res_w","res_h"] {
        if prefs["quality"][k].is_number(){theme["video_panel"][k]=prefs["quality"][k].clone();}
    }
}

#[test]
fn quality_is_independent_of_theme(){
    let prefs=serde_json::json!({"quality":{"fps":60,"res_w":1280,"res_h":720}});
    let mut data=serde_json::json!({"video_panel":{"fps":15,"res_w":640,"res_h":360,"visible":false}});
    apply_quality(&mut data,&prefs);
    assert_eq!(data["video_panel"]["fps"],60);
    assert_eq!(data["video_panel"]["res_h"],720);
    assert_eq!(data["video_panel"]["visible"],false);
}

#[test]
fn layout_101_applies_once() {
    let mut s=Settings::default();
    s.install_layout();
    assert_eq!(s.data["size"],json!([1364,838]));
    let v=&s.data["shared_video_layout"];
    assert_eq!(v["dx"].as_i64().unwrap()+v["w"].as_i64().unwrap(),1364);
    s.data["size"]=json!([900,600]);
    s.install_layout();
    assert_eq!(s.data["size"],json!([900,600]));
}

#[cfg(windows)]
#[test]
fn upgrade_keeps_selected_profile() {
    let root=std::env::temp_dir().join(format!("888-upgrade-test-{}",std::process::id()));
    let old=root.join("0123456789abcdef0123456789abcdef");
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("preferences.dat"),b"synthetic").unwrap();
    assert_eq!(stable_profile(&root),old);
    let other=root.join("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("preferences.dat"),b"synthetic").unwrap();
    assert_eq!(stable_profile(&root),old);
    for dir in [old,other] {
        fs::remove_file(dir.join("preferences.dat")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    fs::remove_file(root.join("active-profile")).unwrap();
    fs::remove_dir(root).unwrap();
}
#[test]
fn upgrade_keeps_window_layout() {
    let mut s=Settings::default();
    s.data=json!({"size":[940,580],"shared_video_layout":{"dx":5}});
    s.install_layout();
    assert_eq!(s.data["size"],json!([940,580]));
    assert_eq!(s.data["shared_video_layout"]["dx"],5);
}

#[cfg(windows)]
#[test]
fn recover_session_only_after_missing_profile() {
    let root=std::env::temp_dir().join(format!("888-session-{}",std::process::id()));
    let old=root.join("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    fs::create_dir_all(&old).unwrap();
    fs::write(root.join("active-profile"),"default").unwrap();
    fs::write(old.join("google.dat"),b"synthetic").unwrap();
    assert_eq!(stable_profile(&root),old);
    fs::remove_dir_all(root).unwrap();
}
