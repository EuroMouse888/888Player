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
    retry_saved: bool,
    pub(super) startup_pending: bool,
    reconnecting: bool,
    pub(super) startup_library: Option<Receiver<(bool,Result<music::Page,String>)>>,
    #[cfg(all(windows,feature="distribution"))]
    recovery_attempted: bool,
}
impl Account {
    #[cfg(target_os="linux")]
    fn linux_login_ui(&mut self,ui:&mut Ui) {
        let response=ui.add_sized([ui.available_width(),42.],Button::new(
            RichText::new(tr("Sign in with Google in browser")).strong().size(17.)));
        #[cfg(test)]
        ui.ctx().data_mut(|d|d.insert_temp(Id::new("browser-login-button"),response.rect));
        if response.clicked() {
            self.connect("signin",ui.ctx());
        }
        ui.label(tr("A Google sign-in window opens. Log in and it closes by itself once connected."));
        ui.weak(tr("Linux may ask for permission to install WebKitGTK the first time."));
        ui.separator();
    }
    fn browser_login_ui(&mut self,ui:&mut Ui) {
        let response=ui.add_sized([ui.available_width(),42.],Button::new(
            RichText::new(tr("Connect with Desktop OAuth")).strong().size(17.)));
        #[cfg(all(test,windows))]
        ui.ctx().data_mut(|d|d.insert_temp(Id::new("browser-login-button"),response.rect));
        if response.clicked() {
            if std::path::Path::new(self.file.trim().trim_matches('"')).is_file() {
                self.connect("desktop",ui.ctx());
            } else {
                self.message="Select a Google Desktop OAuth client JSON first".into();
            }
        }
        ui.label(tr("Choose your Google Desktop OAuth client JSON. Approve access in your browser and return to 888Player."));
        ui.horizontal_wrapped(|ui|{
            if ui.button(tr("Choose Desktop OAuth JSON")).clicked() {
                choose_json(&mut self.file);
            }
            ui.hyperlink_to(tr("Create OAuth client"),"https://console.cloud.google.com/auth/clients");
        });
        ui.add(TextEdit::singleline(&mut self.file).desired_width(ui.available_width()));
        ui.separator();
    }
    fn recovery_attempted_reset(&mut self) {
        #[cfg(all(windows,feature="distribution"))]
        {self.recovery_attempted=false;}
    }
    pub(super) fn sync_session(&mut self) {
        if let Some((old,new))=music::take_rotation() {
            self.apply_rotation(&old,new);
        }
    }
    fn apply_rotation(&mut self,old:&Value,new:Value) {
        if let Some(entry)=self.active.and_then(|i|self.saved.get_mut(i)) {
            if entry["music"]==*old && self.google.is_none() {
                entry["music"]=new;
            }
        }
    }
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
    // Inspect the persisted selection without contacting Google in storage tests.
    #[cfg(test)]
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
        self.retry_saved=false;
        self.reconnecting=false;
        let (tx, rx) = channel();
        let (stop, cancel) = channel();
        let (notice, code) = channel();
        self.cancel = Some(stop);
        self.task = Some(rx);
        self.message.clear();
        self.code = None;
        self.device = Some(code);
        self.mode = mode.into();
        if !matches!(mode,"saved"|"renew") {
            self.selected = None
        }
        let stored = self.selected.and_then(|i| self.saved.get(i)).cloned();
        let startup=mode=="saved" && self.startup_pending;
        #[cfg(all(windows,feature="distribution"))]
        let profile=if mode=="renew" {
            stored.as_ref().and_then(|v|v["music"]["profile"].as_str()).map(str::to_owned)
        } else {self.save_login.then(google::random)};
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
                if let Some(v) = stored.as_ref().filter(|_|mode=="saved") {
                    if v["oauth"].is_object() {
                        let s = Session::new(v["oauth"].clone());
                        return Ok((s.name()?, Some(s), None));
                    }
                    let mut source = v["music"].clone();
                    let mut name=music::account(&mut source,v["name"].as_str());
                    if startup && name.as_ref().is_err_and(|e|e.contains("Cannot reach")) {
                        std::thread::sleep(Duration::from_secs(2));
                        name=music::account(&mut source,v["name"].as_str());
                    }
                    return Ok((name?, None, Some(source)));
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
                    let mut source = json!({"cookie":cookie});
                    return Ok((music::account(&mut source,None)?, None, Some(source)));
                }
                #[cfg(target_os="linux")]
                if mode=="signin" {
                    if cfg!(test) {return Err("Sign-in cancelled".into())}
                    let mut source=linux::login_window(&cancel)?;
                    let name=linux::verify_login(&cancel,||music::account(&mut source,Some("YouTube Music")))?;
                    return Ok((name,None,Some(source)));
                }
                #[cfg(windows)]
                if mode == "signin" || mode=="renew" {
                    #[cfg(all(windows,feature="distribution"))]
                    let mut source = {
                        let tmp = std::env::temp_dir().join(format!("888player-login-{}.dat",google::random()));
                        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                        let mut helper=cmd(&exe.to_string_lossy());
                        helper.arg("--login-helper").arg(&tmp);
                        if let Some(id)=&profile {helper.arg(id);}
                        if mode=="renew" {
                            if profile.is_none(){return Err("Missing profile".into())}
                            helper.arg("restore");
                        }
                        let status = helper.status()
                            .map_err(|e| format!("Cannot start the sign-in window: {e}"))?;
                        if !status.success() && !tmp.is_file() {
                            return Err("The sign-in window was closed".into());
                        }
                        let bytes = std::fs::read(&tmp).map_err(|_| {
                            "Sign-in cancelled. Log in to YouTube Music in the window and wait for it to close by itself."
                        })?;
                        let _ = std::fs::remove_file(&tmp);
                        let mut source=serde_json::from_slice::<Value>(&google::protect(&bytes, false)?)
                            .map_err(|_| "Could not read the sign-in result")?;
                        if let Some(id)=profile {source["profile"]=id.into();}
                        source
                    };
                    #[cfg(all(windows,not(feature="distribution")))]
                    let mut source: Value = { return Err("Use a distribution build for private sign-in or select a JSON file.".into()) };
                    let name=music::account(&mut source,stored.as_ref().and_then(|v|v["name"].as_str()))?;
                    return Ok((name, None, Some(source)));
                }
                if mode == "json" {
                    let path = PathBuf::from(cookies.trim().trim_matches('"'));
                    let mut source = music::read_session(&path)?;
                    if let Some(fields)=source.as_object_mut() {fields.remove("profile");}
                    return Ok((music::account(&mut source,None)?, None, Some(source)));
                }
                let session = match mode.as_str() {
                    "restore" => Session::restore()?,
                    "python" => Session::from_python()?,
                    "device" => Session::device(client, secret, notice, cancel)?,
                    _ => Session::login(browser, file, ctx.clone(), cancel)?,
                };
                // A failed channel lookup must not discard a new offline grant.
                let name=session.name().unwrap_or_else(|_|"Google (OAuth)".into());
                Ok((name, Some(session), None))
            };
            let _ = tx.send(run());
            ctx.request_repaint();
        });
    }
}
impl Player {
    #[cfg(all(windows,feature="distribution"))]
    fn renew_profile(&mut self,ctx:&Context,index:usize)->bool {
        if self.account.recovery_attempted || self.account.task.is_some() ||
            !self.account.saved.get(index).and_then(|v|v["music"]["profile"].as_str())
                .and_then(weblogin::profile_dir).is_some_and(|p|p.is_dir()) {return false}
        self.account.recovery_attempted=true;
        self.account.selected=Some(index);
        self.account.connect("renew",ctx);
        true
    }
    pub(super) fn library_failed(&mut self, error: String) {
        self.account.checking = false;
        self.status = error.clone();
        let lower = error.to_ascii_lowercase();
        if ["session expired", "invalid_grant", "expired or revoked",
            "invalid authentication credentials", "login required", "sign in to confirm",
            "sign in again to youtube music", "request is missing required authentication"]
            .iter().any(|text| lower.contains(text))
        {
            if self.account.task.is_some() {return}
            if self.account.retry_saved {
                if let (Some(ctx),Some(index))=(self.repaint.clone(),self.account.active) {
                    self.account.sync_session();
                    self.account.selected=Some(index);
                    self.account.connect("saved",&ctx);
                    self.account.reconnecting=true;
                    return;
                }
            }
            #[cfg(all(windows,feature="distribution"))]
            if let (Some(ctx),Some(index))=(self.repaint.clone(),self.account.active) {
                if self.renew_profile(&ctx,index){return}
            }
            self.account.message = format!("{error} Sign in again. Your saved profile is still on this PC.");
            self.account.open = true;
        }
    }

    fn clear_account(&mut self) {
        self.account.retry_saved=false;
        self.account.startup_library=None;
        self.account.sync_session();
        self.liked.clear();
        self.likes_sync=None;
        self.rating_updates.clear();
        self.pending_rating = None;
        self.rating_notice = None;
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
        self.video=Default::default();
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
        self.account.sync_session();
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
            if a.auto && a.active.is_some() {
                streams::trace("startup_reconnect");
                a.selected = a.active;
                // Refresh the saved credentials exactly as a manual selection
                // does, before issuing concurrent library and rating requests.
                a.startup_pending=true;
                a.connect("saved",ctx);
            } else if a.auto && a.saved.is_empty() && Session::exists() {
                a.connect("restore", ctx)
            }
        }
        if let Some((done,result))=self.account.startup_library.as_ref().and_then(|r|r.try_iter().last()){
            if done && result.as_ref().is_ok_and(|p|!p.links.is_empty()){
                streams::trace("startup_playlists_ready");
            }
            if done { self.account.startup_library=None; self.account.checking=false; }
            match result {
                Ok(page) if self.section=="FEmusic_liked_playlists"=>self.receive_page(page,done),
                Ok(page)=>self.playlists=page.links,
                Err(error)=>self.library_failed(error),
            }
        }
        if let Some(code) = self.account.device.as_ref().and_then(|r| r.try_recv().ok()) {
            self.account.code = Some(code)
        }
        if let Some(result) = self.account.task.as_ref().and_then(|r| match r.try_recv() {
            Ok(result)=>Some(result),
            Err(TryRecvError::Disconnected)=>Some(Err("Sign-in interrupted. Please try again.".into())),
            Err(TryRecvError::Empty)=>None
        }) {
            let automatic=std::mem::take(&mut self.account.startup_pending);
            self.account.task = None;
            let reconnecting=std::mem::take(&mut self.account.reconnecting);
            self.account.cancel = None;
            self.account.code = None;
            match result {
                Ok((name, session, source)) => {
                    self.account.message.clear();
                    let restoring = self.account.mode == "restore";
                    if reconnecting {
                        self.library.cache.clear();
                        self.account.startup_library=None;
                    } else if automatic {
                        self.library.cache.clear();
                        self.account.retry_saved=true;
                    } else { self.clear_account(); }
                    if self.account.mode!="renew" { self.account.recovery_attempted_reset(); }
                    if restoring || self.account.save_login || matches!(self.account.mode.as_str(),"saved"|"renew") {
                        self.account.remember(&name, session.as_ref(), source.as_ref());
                    } else {
                        self.account.active = None;
                    }
                    music::use_session(source);
                    self.account.google = session;
                    self.account.name = name;
                    self.sync_likes();
                    if automatic {streams::trace("startup_connected");}
                    self.account.open = false;
                    self.persist(true);
                    if restoring && self.settings.error.is_empty() && self.settings.data.is_object()
                    {
                        if let Err(e) = Session::forget() {
                            self.status = e
                        }
                    }
                    if reconnecting && self.section.starts_with("VL") {
                        self.browse(self.heading.clone(),self.section.clone());
                    }
                    if (automatic || reconnecting) && (!self.section.is_empty() || self.search.is_some() || !self.queue.is_empty() || !self.results.is_empty()){
                        let session=self.account.google.clone();
                        let (tx,rx)=channel();
                        self.account.startup_library=Some(rx);
                        let ctx=ctx.clone();
                        std::thread::spawn(move||{
                            let result=playlist::load_library(
                                ||playlist::browse("FEmusic_liked_playlists",session.clone(),&|_|true),std::thread::sleep);
                            let _=tx.send((true,result));
                            ctx.request_repaint();
                        });
                    }else{
                        self.browse("Playlists".into(), "FEmusic_liked_playlists".into());
                        if automatic {
                            self.account.checking=true;
                            self.account.startup_library=self.page.take();
                        }
                    }
                }
                Err(e) => {
                    #[cfg(all(windows,feature="distribution"))]
                    if self.account.mode=="saved" && !e.contains("Cannot reach") {
                        if let Some(i)=self.account.selected {
                            if self.renew_profile(ctx,i){return}
                        }
                    }
                    self.account.message = if self.account.mode=="renew" {
                        "Could not renew this session. Sign in again with Google.".into()
                    } else {e};
                    self.account.open = true
                }
            }
        }
        let mut open = self.account.open;
        desktop::dialog(ctx, "Google account", &mut open, [535., 660.], |ui| {
            #[cfg(target_os="linux")]
            if self.account.task.is_none() {
                ui.add_enabled_ui(self.pending_change.is_none(),|ui|self.account.linux_login_ui(ui));
            }
            if self.account.task.is_none() {
                if ui.checkbox(&mut self.account.save_login, crate::tr("Remember new sign-ins on this PC")).changed() && self.account.save_login {
                    self.account.auto = true;
                }
            }
            #[cfg(windows)]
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
                    self.account.startup_pending=false;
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
                        self.account.startup_library=None;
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
                let _removed=self.account.saved.remove(i);
                self.persist(true);
                #[cfg(all(windows,feature="distribution"))]
                if self.settings.error.is_empty() {
                    if let Some(path)=_removed["music"]["profile"].as_str().and_then(weblogin::profile_dir) {
                        if path.exists() && std::fs::remove_dir_all(path).is_err(){
                            self.account.message="Could not remove local WebView profile".into();
                        }
                    }
                }
            }
            if let Some(i) = pick {
                self.account.recovery_attempted_reset();
                self.account.selected = Some(i);
                self.account.connect("saved", ctx)
            }
            if !self.account.saved.is_empty() || !self.account.name.is_empty() {
                ui.hyperlink_to(tr("Manage permissions only (does not sign in)"),
                    "https://myaccount.google.com/connections");
            }
            ui.separator();
            ui.collapsing(tr("Advanced: OAuth and JSON"), |ui| {
                ui.heading(tr("Google sign-in (Desktop OAuth)"));
                self.account.browser_login_ui(ui);
            ui.heading("YouTube Music");
            if theme::root().join("config/oauth.json").is_file()
                && ui.button(crate::tr("Import 888Player OAuth")).clicked()
            {
                self.account.connect("python", ctx)
            }
            #[cfg(target_os="linux")]
            { self.account.json = true; ui.label(tr("Existing YouTube Music session JSON (optional)")); }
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

#[cfg(target_os="linux")]
#[test]
#[ignore = "Manual verification inside a disposable Debian VM only"]
fn vm_library_restart(){
    assert_eq!(std::env::var("XDG_DATA_HOME").as_deref(),Ok("/tmp/user/verification"));
    let path=settings::location("preferences.dat");
    let vault=settings::location("sessions.dat");
    let restore=std::env::var("VERIFY_PHASE").unwrap()=="restore";
    assert_eq!(vault.exists(),restore);
    linux::prepare_data_dir().unwrap();
    let mut p=Player::default();
    p.settings=settings::Settings::load(path);
    p.restore_preferences();
    let (_tx,rx)=channel();
    let mut source=if restore {
        p.account.startup_session().expect("restore").2.unwrap()
    }else{
        linux::login_window(&rx).expect("login")
    };
    let name=linux::verify_login(&rx,||music::account(&mut source,Some("YouTube Music"))).unwrap();
    if !restore {
        p.account.remember(&name,None,Some(&source));
        p.persist(true);
        assert!(vault.is_file());
    }
    music::use_session(Some(source));
    let page=music::browse("FEmusic_liked_playlists").unwrap();
    let count=page.links.iter().filter(|(_,id)|id.starts_with("VL")).count();
    assert!(count>0);
    std::fs::write(settings::location("verified-count"),count.to_string()).unwrap();
}

#[test]
fn encrypted_account_survives_restart_and_upgrade() {
    let path = std::env::temp_dir().join(format!("888-account-{}.dat", std::process::id()));
    let mut p = Player::default();
    p.settings = settings::Settings::load(path.clone());
    p.restore_preferences();
    assert!(p.account.save_login && p.account.auto);
    let source = json!({"cookie":"__Secure-3PAPISID=restart-test","x-goog-authuser":"2"});
    p.account.remember("Test", None, Some(&source));
    // Close immediately, before the debounced settings write runs.
    drop(p);
    let bytes = std::fs::read(&path).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("restart-test"));
    let vault=path.with_extension("sessions.dat");
    let bytes=std::fs::read(&vault).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("restart-test"));
    std::fs::remove_file(&path).unwrap();

    for _ in 0..2 {
        let mut next = Player::default();
        next.settings = settings::Settings::load(path.clone());
        next.restore_preferences();
        let (name, oauth, music) = next.account.startup_session().unwrap();
        assert_eq!(name, "Test");
        assert!(oauth.is_none());
        assert_eq!(music.as_ref(), Some(&source));
        next.restore_account=true;
        next.account_ui(&Context::default());
        wait_for_startup(&mut next);
        assert!(next.account.task.is_none());
        assert_eq!(next.account.name,"Test");
        let likes=next.likes_sync.as_ref().unwrap().0.recv_timeout(Duration::from_secs(3)).unwrap().unwrap();
        next.apply_likes(&likes);
        assert!(next.liked.contains("privateSong"));
        music::change("Remove rating","privateSong").unwrap();
        music::change("Like","privateSong").unwrap();
        let page=music::browse("VLprivate").unwrap();
        assert_eq!(page.tracks[0].title,"Private");
        if let Some(rx)=next.account.startup_library.take() {
            assert!(rx.recv_timeout(Duration::from_secs(3)).unwrap().1.is_ok());
        }
        music::use_session(None);
    }
    std::fs::remove_file(vault).unwrap();
    std::fs::remove_file(path).unwrap();
}

#[test]
fn browser_login_button_visible_and_clickable() {
    let ctx=Context::default();
    let mut account=Account::default();
    // A real file with no OAuth credentials exercises the click without
    // launching a browser or contacting Google.
    let path=std::env::temp_dir().join(format!("888-login-test-{}.json",google::random()));
    std::fs::write(&path,b"{}").unwrap();
    account.file=path.to_string_lossy().into_owned();
    let mut frame=|events|{
        let _=ctx.run(RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(385.,340.))),
            events,..Default::default()},|ctx|{
            CentralPanel::default().show(ctx,|ui|{
                #[cfg(target_os="linux")]
                account.linux_login_ui(ui);
                #[cfg(windows)]
                account.browser_login_ui(ui);
            });
        });
    };
    frame(vec![]);
    let rect=ctx.data(|d|d.get_temp::<Rect>(Id::new("browser-login-button")).unwrap());
    assert!(rect.top()<30. && rect.width()>300.);
    let pos=rect.center();
    frame(vec![Event::PointerMoved(pos)]);
    for pressed in [true,false] {
        frame(vec![Event::PointerButton{pos,pressed,button:PointerButton::Primary,modifiers:Modifiers::NONE}]);
    }
    #[cfg(windows)]
    assert_eq!(account.mode,"desktop");
    #[cfg(target_os="linux")]
    assert_eq!(account.mode,"signin");
    assert!(account.task.take().unwrap().recv_timeout(Duration::from_secs(3)).unwrap().is_err());
    std::fs::remove_file(path).unwrap();
}
#[test]
fn refreshed_login_survives_upgrade_and_ignores_stale_responses() {
    let mut account=Account::default();
    account.restore_preferences(&Value::Null);
    let old=json!({"cookie":"SID=old"});
    let new=json!({"cookie":"SID=new"});
    account.remember("A",None,Some(&old));
    account.apply_rotation(&old,new.clone());
    account.apply_rotation(&old,json!({"cookie":"SID=late"}));
    let mut next=Account::default();
    next.restore_preferences(&account.preferences());
    assert_eq!(next.startup_session().unwrap().2,Some(new.clone()));
    next.remember("B",None,Some(&old));
    next.apply_rotation(&new,Value::Null);
    assert_eq!(next.startup_session().unwrap().2,Some(old));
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
fn startup_selects_saved_account_without_a_click(){
    let mut p=Player::default();
    p.account.restore_preferences(&Value::Null);
    p.account.remember("A",None,Some(&json!({"cookie":"synthetic"})));
    p.account.remember("B",None,Some(&json!({"cookie":"__Secure-3PAPISID=restart-test","x-goog-authuser":"2"})));
    p.restore_account=true;
    p.account_ui(&Context::default());
    wait_for_startup(&mut p);
    assert_eq!(p.account.mode,"saved");
    assert_eq!(p.account.active,Some(1));
    assert_eq!(p.account.name,"B");
    assert!(p.account.task.is_none());
    assert_eq!(music::playback_cookie().as_deref(),Some("__Secure-3PAPISID=restart-test"));
    if let Some(rx)=p.account.startup_library.take(){let _=rx.recv_timeout(Duration::from_secs(3));}
    if let Some((rx,_stop))=p.likes_sync.take(){let _=rx.recv_timeout(Duration::from_secs(3));}
    music::use_session(None);
    assert!(!p.restore_account);
}
#[cfg(test)]
fn wait_for_startup(p:&mut Player){
    let start=std::time::Instant::now();
    while p.account.task.is_some() {
        assert!(start.elapsed()<Duration::from_secs(3));
        std::thread::yield_now();
        p.account_ui(&Context::default());
    }
}
#[test]
fn startup_library_does_not_replace_an_open_search(){
    let mut p=Player::default();
    let (tx,rx)=channel();
    p.account.startup_library=Some(rx);
    p.results.push(Track{title:"Search".into(),..Default::default()});
    let mut page=music::Page::default();
    page.links.push(("Test".into(),"VLexample".into()));
    tx.send((true,Ok(page))).unwrap();
    p.account_ui(&Context::default());
    assert_eq!(p.playlists.len(),1);
    assert_eq!(p.results[0].title,"Search");
    assert!(p.account.startup_library.is_none());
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
