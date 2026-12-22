use super::*;
use chooser::choose_json;
use google::Session;
use serde_json::json;
type Connected = (String, Option<Session>, Option<Value>);
#[derive(Default)]
pub struct Account {
    pub cookies: String,
    pub json: bool,
    paste: String,
    browser: usize,
    pub open: bool,
    pub name: String,
    pub google: Option<Session>,
    pub file: String,
    pub(super) task: Option<Receiver<Result<Connected, String>>>,
    cancel: Option<Sender<()>>,
    pub message: String,
    client: String,
    secret: String,
    device: Option<Receiver<(String, String)>>,
    code: Option<(String, String)>,
    saved: Vec<Value>,
    active: Option<usize>,
    auto: bool,
    save_login: bool,
    mode: String,
    selected: Option<usize>,
    pub(super) checking: bool,
}
impl Account {
    // Compare borrowed fields without serializing saved sessions on each repaint.
    pub fn matches_preferences(&self, v: &Value) -> bool {
        v["cookies"] == self.cookies && v["file"] == self.file
            && v["json"] == self.json && v["browser"] == self.browser
            && v["client"] == self.client && v["secret"] == self.secret
            && v["auto"] == self.auto && v["save_login"] == self.save_login
            && v["active"].as_u64() == self.active.map(|i| i as u64)
            && v["saved"].as_array() == Some(&self.saved)
    }
    pub fn preferences(&self) -> Value {
        json!({"cookies":self.cookies,"file":self.file,"json":self.json,"browser":self.browser,
"client":self.client,"secret":self.secret,"saved":self.saved,"active":self.active,"auto":self.auto,"save_login":self.save_login,"login_defaults_v1":true})
    }
    pub fn restore_preferences(&mut self, v: &Value) {
        let field = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
        self.cookies = field("cookies");
        self.file = field("file");
        self.json = v["json"].as_bool().unwrap_or(false);
        self.browser =
            (v["browser"].as_u64().unwrap_or(0) as usize).min(google::BROWSERS.len() - 1);
        self.client = field("client");
        self.secret = field("secret");
        self.save_login = v["save_login"].as_bool().unwrap_or(true);
        self.auto = v["auto"].as_bool().unwrap_or(true);
        self.saved = v["saved"].as_array().cloned().unwrap_or_default();
        // Older empty profiles could persist both derived false defaults.
        // Apply the new defaults once, then honor any later opt-out.
        if v["login_defaults_v1"] != true && self.saved.is_empty()
            && !self.save_login && !self.auto
        {
            self.save_login = true;
            self.auto = true;
        }
        self.active = v["active"]
            .as_u64()
            .map(|n| n as usize)
            .filter(|i| *i < self.saved.len());
    }
    fn remember(&mut self, name: &str, session: Option<&Session>, source: Option<&Value>) {
        let kind = if session.is_some() {
            "Google OAuth"
        } else {
            "YouTube Music"
        };
        let entry =
            json!({"name":name,"kind":kind,"oauth":session.map(|s|&s.credentials),"music":source});
        let old = self
            .selected
            .take()
            .or_else(|| self.saved.iter().position(|v| v == &entry));
        self.active = Some(if let Some(i) = old {
            self.saved[i] = entry;
            i
        } else {
            self.saved.push(entry);
            self.saved.len() - 1
        });
    }
    // A temporary network failure at startup must not drop a remembered account.
    // The first library request checks the credentials with the service.
    fn startup_session(&self) -> Option<Connected> {
        if !self.auto {
            return None;
        }
        let entry = self.saved.get(self.active?)?;
        let name = entry["name"].as_str().filter(|s| !s.is_empty())?.to_owned();
        if entry["oauth"].is_object() {
            return Some((name, Some(Session::new(entry["oauth"].clone())), None));
        }
        let source = &entry["music"];
        source["cookie"].as_str().filter(|s| !s.is_empty())?;
        Some((name, None, Some(source.clone())))
    }
    fn connect(&mut self, mode: &str, ctx: &Context) {
        let (tx, rx) = channel();
        let (stop, cancel) = channel();
        let (notice, code) = channel();
        self.cancel = Some(stop);
        self.task = Some(rx);
        self.message.clear();
        self.code = None;
        self.device = Some(code);
        self.mode = mode.into();
        if mode != "saved" {
            self.selected = None
        }
        let stored = self.selected.and_then(|i| self.saved.get(i)).cloned();
        let mode = mode.to_owned();
        let browser = self.browser;
        let cookies = self.cookies.clone();
        let paste = self.paste.clone();
        let file = self.file.clone();
        let client = self.client.clone();
        let secret = self.secret.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let run = || -> Result<Connected, String> {
                if let Some(v) = stored {
                    if v["oauth"].is_object() {
                        let s = Session::new(v["oauth"].clone());
                        return Ok((s.name()?, Some(s), None));
                    }
                    let source = v["music"].clone();
                    return Ok((music::account(&source)?, None, Some(source)));
                }
                if mode == "paste" {
                    let cookie = paste
                        .trim()
                        .trim_matches('"')
                        .trim_start_matches("Cookie:")
                        .trim()
                        .to_owned();
                    if cookie.is_empty() || !cookie.contains('=') {
                        return Err(
                            "Paste the Cookie header from a YouTube Music request".into()
                        );
                    }
                    let source = json!({"cookie":cookie});
                    return Ok((music::account(&source)?, None, Some(source)));
                }
                #[cfg(windows)]
                if mode == "signin" {
                    #[cfg(all(windows,feature="distribution"))]
                    let source = {
                        let tmp = std::env::temp_dir()
                            .join(format!("888player-login-{}.json", std::process::id()));
                        let _ = std::fs::remove_file(&tmp);
                        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                        let status = cmd(&exe.to_string_lossy())
                            .args(["--login-helper", &tmp.to_string_lossy()])
                            .status()
                            .map_err(|e| format!("Cannot start the sign-in window: {e}"))?;
                        if !status.success() && !tmp.is_file() {
                            return Err("The sign-in window was closed".into());
                        }
                        let bytes = std::fs::read(&tmp).map_err(|_| {
                            "Sign-in cancelled. Log in to YouTube Music in the window and wait for it to close by itself."
                        })?;
                        let _ = std::fs::remove_file(&tmp);
                        serde_json::from_slice::<Value>(&google::protect(&bytes, false)?)
                            .map_err(|_| "Could not read the sign-in result")?
                    };
                    #[cfg(all(windows,not(feature="distribution")))]
                    let source: Value = { return Err("Use a distribution build for private sign-in or select a JSON file.".into()) };
                    return Ok((music::account(&source)?, None, Some(source)));
                }
                if mode == "json" {
                    let path = PathBuf::from(cookies.trim().trim_matches('"'));
                    let source = music::read_session(&path)?;
                    return Ok((music::account(&source)?, None, Some(source)));
                }
                let session = match mode.as_str() {
                    "restore" => Session::restore()?,
                    "python" => Session::from_python()?,
                    "device" => Session::device(client, secret, notice, cancel)?,
                    _ => Session::login(browser, file, ctx.clone(), cancel)?,
                };
                Ok((session.name()?, Some(session), None))
            };
            let _ = tx.send(run());
            ctx.request_repaint();
        });
    }
}
impl Player {
    pub(super) fn library_failed(&mut self, error: String) {
        self.account.checking = false;
        self.status = error.clone();
        let lower = error.to_ascii_lowercase();
        if ["session expired", "invalid_grant", "expired or revoked",
            "invalid authentication credentials", "login required", "sign in to confirm"]
            .iter().any(|text| lower.contains(text))
        {
            self.account.message = format!("{error} Sign in again. Your saved profile is still on this PC.");
            self.account.open = true;
        }
    }

    fn clear_account(&mut self) {
        self.liked.clear();
        self.pending_rating = None;
        self.account.checking = false;
        self.stop();
        self.resolve = None;
        self.source.clear();
        self.offset = 0.;
        self.index = 0;
        self.search = None;
        self.page = None;
        self.library = Default::default();
        self.deck.clear();
        self.queue.clear();
        self.remove_on_finish = false;
        self.results.clear();
        self.playlist_edit = None;
        self.playlists.clear();
        self.saved_search.clear();
        self.section.clear();
        self.prior.clear();
        self.details = None;
        self.new_video = None;
        self.new_title.clear();
        self.lyrics=Default::default();
        self.links.clear();
        self.heading.clear();
        self.status.clear();
        self.show_queue = false;
        self.account.name.clear();
        self.account.google = None;
        music::use_session(None);
        self.lastfm.reset();
    }
    pub fn account_ui(&mut self, ctx: &Context) {
        if self.restore_account {
            self.restore_account = false;
            let a = &mut self.account;
            if a.file.is_empty() {
                a.file = theme::root()
                    .join("config/google_client.json")
                    .display()
                    .to_string()
            }
            if a.cookies.is_empty() {
                a.cookies = theme::root().join("cookiesYT.json").display().to_string()
            }
            if let Some((name, session, source)) = a.startup_session() {
                music::use_session(source);
                a.google = session;
                a.name = name;
                a.checking = true;
                self.browse("Playlists".into(), "FEmusic_liked_playlists".into());
            } else if a.auto && a.active.is_some() {
                a.selected = a.active;
                a.connect("saved", ctx)
            } else if a.auto && a.saved.is_empty() && Session::exists() {
                a.connect("restore", ctx)
            }
        }
        if let Some(code) = self.account.device.as_ref().and_then(|r| r.try_recv().ok()) {
            self.account.code = Some(code)
        }
        if let Some(result) = self.account.task.as_ref().and_then(|r| r.try_recv().ok()) {
            self.account.task = None;
            self.account.cancel = None;
            self.account.code = None;
            match result {
                Ok((name, session, source)) => {
                    self.account.message.clear();
                    let restoring = self.account.mode == "restore";
                    self.clear_account();
                    if restoring || self.account.save_login || self.account.mode == "saved" {
                        self.account.remember(&name, session.as_ref(), source.as_ref());
                    } else {
                        self.account.active = None;
                    }
                    music::use_session(source);
                    self.account.google = session;
                    self.account.name = name;
                    self.account.open = false;
                    self.persist(true);
                    if restoring && self.settings.error.is_empty() && self.settings.data.is_object()
                    {
                        if let Err(e) = Session::forget() {
                            self.status = e
                        }
                    }
                    self.browse("Playlists".into(), "FEmusic_liked_playlists".into());
                }
                Err(e) => {
                    self.account.message = e;
                    self.account.open = true
                }
            }
        }
        let mut open = self.account.open;
        desktop::dialog(ctx, "Google account", &mut open, [535., 660.], |ui| {
            if self.account.task.is_none() {
                if ui.checkbox(&mut self.account.save_login, crate::tr("Remember new sign-ins on this PC")).changed() && self.account.save_login {
                    self.account.auto = true;
                }
            }
            if self.account.name.is_empty() && self.account.task.is_none() {
                if ui
                    .button(RichText::new(crate::tr("Sign in with Google")).strong().size(18.))
                    .clicked()
                {
                    self.account.connect("signin", ctx)
                }
                ui.label(
                    RichText::new(crate::tr("A Google sign-in window opens. Log in and it closes by itself once connected."))
                        .weak()
                        .size(12.),
                );
                ui.separator();
            }
            if !self.account.message.is_empty() {
                ui.colored_label(Color32::LIGHT_RED, tr(&self.account.message));
            }
            if self.account.task.is_some() {
                ui.spinner();
                if let Some((code, url)) = &self.account.code {
                    ui.label(crate::tr("Enter this code on Google's verification page."));
                    ui.heading(code);
                    ui.label(url);
                    ui.horizontal(|ui| {
                        if ui.button(crate::tr("Copy code")).clicked() {
                            ctx.copy_text(code.clone())
                        }
                        if ui.button(crate::tr("Open browser")).clicked() {
                            if let Err(e) = google::launch(ctx, self.account.browser, url.clone()) {
                                self.account.message = e
                            }
                        }
                    });
                    ui.label(crate::tr("Waiting for approval. Verification is automatic."));
                } else {
                    ui.label(crate::tr("Connecting to Google..."));
                }
                if ui.button(crate::tr("Cancel")).clicked() {
                    self.account.cancel = None;
                    self.account.task = None;
                    self.account.code = None
                }
                return;
            }
            if self.pending_change.is_some() {
                ui.label(crate::tr("Finishing your library update..."));
                return;
            }
            if !self.account.name.is_empty() {
                ui.heading(&self.account.name);
                ui.horizontal(|ui| {
                    if ui.button(crate::tr("Refresh playlists")).clicked() {
                        self.account.message.clear();
                        self.account.checking = true;
                        self.library.cache.clear();
                        self.browse("Playlists".into(), "FEmusic_liked_playlists".into());
                        self.account.open = false
                    }
                    if ui.button(crate::tr("Liked videos")).clicked() {
                        self.browse("Liked".into(), "VLLM".into());
                        self.account.open = false
                    }
                    if ui.button(crate::tr("Sign out")).clicked() {
                        self.clear_account();
                        self.account.active = None;
                        self.persist(true)
                    }
                });
                #[cfg(windows)]
                if self.account.google.is_none() && ui.button(crate::tr("Sign in again with Google")).clicked() {
                    self.account.connect("signin", ctx);
                }
            }
            ui.heading(crate::tr("Saved on this PC"));
            ui.checkbox(&mut self.account.auto, crate::tr("Reconnect last account on startup"));
            let mut forget = None;
            let mut pick = None;
            for (i, v) in self.account.saved.iter().enumerate() {
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        let label = format!(
                            "{}  ·  {}",
                            v["name"].as_str().unwrap_or("Account"),
                            v["kind"].as_str().unwrap_or("")
                        );
                        if ui
                            .selectable_label(
                                self.account.active == Some(i) && !self.account.name.is_empty(),
                                label,
                            )
                            .clicked()
                        {
                            pick = Some(i)
                        }
                        if ui.small_button(crate::tr("Forget")).clicked() {
                            forget = Some(i)
                        }
                    })
                });
            }
            if let Some(i) = forget {
                if self.account.active == Some(i) {
                    self.clear_account();
                    self.account.active = None
                } else if self.account.active.is_some_and(|n| n > i) {
                    self.account.active = self.account.active.map(|n| n - 1)
                }
                self.account.saved.remove(i);
                self.persist(true)
            }
            if let Some(i) = pick {
                self.account.selected = Some(i);
                self.account.connect("saved", ctx)
            }
            ui.hyperlink_to(
                tr("Manage access at Google"),
                "https://myaccount.google.com/connections",
            );
            ui.separator();
            ui.heading("YouTube Music");
            if theme::root().join("config/oauth.json").is_file()
                && ui.button(crate::tr("Import 888Player OAuth")).clicked()
            {
                self.account.connect("python", ctx)
            }
            #[cfg(target_os="linux")]
            { self.account.json = true; ui.label(crate::tr("Use a JSON file or the OAuth section below on Linux.")); }
            #[cfg(windows)]
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.account.json, true, tr("JSON file"));
                ui.radio_value(&mut self.account.json, false, tr("Browser"));
            });
            if self.account.json {
                if ui.button(crate::tr("Choose another cookies JSON...")).clicked() {
                    choose_json(&mut self.account.cookies)
                }
                ui.add(TextEdit::singleline(&mut self.account.cookies).desired_width(420.));
                if ui.button(crate::tr("Reload cookies")).clicked() {
                    self.account.connect("json", ctx)
                }
            } else {
                ComboBox::from_label("Browser").show_index(
                    ui,
                    &mut self.account.browser,
                    google::BROWSERS.len(),
                    |i| google::BROWSERS[i],
                );
                ui.label(crate::tr("Sign in to Google in a dedicated window. No OAuth setup needed."));
                if ui.button(crate::tr("Sign in with Google")).clicked() {
                    self.account.connect("signin", ctx)
                }
                ui.label(
                    RichText::new(crate::tr("A Google sign-in window will open. Log in to YouTube Music, then close that window to connect."))
                        .weak()
                        .size(12.),
                );
            }
            ui.separator();
            ui.heading(crate::tr("Or paste your YouTube Music cookie"));
            ui.label(
                RichText::new(crate::tr("No browser closing needed. In YouTube Music press F12, go to Network, reload, click any request and copy the Cookie header value."))
                    .weak()
                    .size(12.),
            );
            ui.add(
                TextEdit::multiline(&mut self.account.paste)
                    .desired_rows(2)
                    .desired_width(420.),
            );
            if ui.button(crate::tr("Connect with this cookie")).clicked() {
                self.account.connect("paste", ctx)
            }
            ui.separator();
            ui.heading(crate::tr("Permanent session (OAuth)"));
            ui.label(crate::tr("Use a TV and limited-input OAuth client for code sign-in."));
            ui.add(
                TextEdit::singleline(&mut self.account.client)
                    .hint_text(crate::tr("Client ID"))
                    .desired_width(420.),
            );
            ui.add(
                TextEdit::singleline(&mut self.account.secret)
                    .hint_text(crate::tr("Client secret"))
                    .password(true)
                    .desired_width(420.),
            );
            if ui.button(crate::tr("Get code")).clicked() {
                self.account.connect("device", ctx)
            }
            ui.horizontal(|ui| {
                ui.hyperlink_to(
                    tr("Enable YouTube API"),
                    "https://console.cloud.google.com/apis/library/youtube.googleapis.com",
                );
                ui.hyperlink_to(
                    tr("Create OAuth client"),
                    "https://console.cloud.google.com/auth/clients",
                );
            });
            ui.separator();
            if ui.button(crate::tr("Last.fm scrobbling...")).clicked() {
                self.lastfm.open = true;
                self.account.open = false
            }
        });
        if !open {
            self.account.open = false
        }
    }
}
#[test]
fn saved_accounts_roundtrip() {
    let mut a = Account::default();
    a.auto = true;
    a.save_login = true;
    a.browser = 3;
    a.client = "test-client".into();
    let session = Session::new(json!({"refresh_token":"synthetic"}));
    a.remember("A", Some(&session), None);
    a.remember("B", None, Some(&json!({"cookie":"synthetic"})));
    let mut b = Account::default();
    b.restore_preferences(&a.preferences());
    assert_eq!(b.active, Some(1));
    assert_eq!(b.browser, 3);
    assert!(b.auto && b.save_login);
    assert_eq!(b.saved[0]["oauth"]["refresh_token"], "synthetic");
    assert_eq!(b.saved[1]["music"]["cookie"], "synthetic");
    b.selected = Some(0);
    b.remember("Renamed", Some(&session), None);
    assert_eq!(b.saved.len(), 2);
    assert_eq!(b.active, Some(0));
}

#[cfg(windows)]
#[test]
fn encrypted_account_survives_restart_and_upgrade() {
    let path = std::env::temp_dir().join(format!("888-account-{}.dat", std::process::id()));
    let mut p = Player::default();
    p.settings = settings::Settings::load(path.clone());
    p.restore_preferences();
    assert!(p.account.save_login && p.account.auto);
    let source = json!({"cookie":"synthetic-restart-cookie"});
    p.account.remember("Test", None, Some(&source));
    // Close immediately, before the debounced settings write runs.
    drop(p);
    let bytes = std::fs::read(&path).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("synthetic-restart-cookie"));

    for _ in 0..2 {
        let mut next = Player::default();
        next.settings = settings::Settings::load(path.clone());
        next.restore_preferences();
        let (name, oauth, music) = next.account.startup_session().unwrap();
        assert_eq!(name, "Test");
        assert!(oauth.is_none());
        assert_eq!(music.as_ref(), Some(&source));
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn failed_library_load_preserves_remembered_account() {
    let mut p = Player::default();
    p.account.restore_preferences(&Value::Null);
    p.account.remember("Test", None, Some(&json!({"cookie":"synthetic"})));
    let before = p.account.preferences();
    p.account.checking = true;
    p.library_failed("Cannot reach YouTube Music".into());
    assert!(!p.account.checking && !p.account.open);
    p.library_failed("YouTube Music session expired".into());
    assert!(p.account.open);
    assert_eq!(p.account.preferences(), before);
    assert!(p.account.startup_session().is_some());
}

#[test]
fn startup_respects_signout_and_reconnect_choice() {
    let mut a = Account::default();
    a.restore_preferences(&Value::Null);
    a.remember("Test", Some(&Session::new(json!({"refresh_token":"synthetic"}))), None);
    assert!(a.startup_session().unwrap().1.is_some());
    a.auto = false;
    assert!(a.startup_session().is_none());
    a.auto = true;
    a.active = None;
    let mut next = Account::default();
    next.restore_preferences(&a.preferences());
    assert!(next.startup_session().is_none());
}

#[test]
fn migrate_empty_profile_login_defaults_once() {
    let mut a = Account::default();
    a.restore_preferences(&json!({"saved":[],"active":null,"auto":false,"save_login":false}));
    assert!(a.auto && a.save_login);
    a.auto = false;
    a.save_login = false;
    let mut next = Account::default();
    next.restore_preferences(&a.preferences());
    assert!(!next.auto && !next.save_login);
    next.restore_preferences(&json!({"saved":[{"name":"Test"}],"auto":false,"save_login":false}));
    assert!(!next.auto && !next.save_login);
}
