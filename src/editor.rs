use super::*;
use serde_json::json;

pub struct Editor {
    pub id: String,
    original: String,
    pub title: String,
    description: String,
    replace_description: bool,
    privacy: &'static str,
    original_privacy: &'static str,
    lookup: Option<Receiver<Result<String,String>>>,
    lookup_failed: bool,
    pub cover: String,
}
impl Editor {
    pub fn new(name: &str, id: &str) -> Self {
        Self {
            id: id.trim_start_matches("VL").into(), original: name.into(),
            title: name.into(), description: String::new(), replace_description: false,
            privacy: "", original_privacy: "", lookup: None, lookup_failed:false, cover: String::new(),
        }
    }
    pub fn changes(&self) -> Value {
        let mut v = json!({});
        if self.title.trim() != self.original {
            v["title"] = json!(self.title.trim());
        }
        if self.replace_description {
            v["description"] = json!(self.description);
        }
        if !self.privacy.is_empty() && self.privacy != self.original_privacy {
            v["privacyStatus"] = json!(self.privacy);
        }
        v
    }
}
impl Player {
    pub fn playlist_editor(&mut self, ctx: &Context) {
        let Some(mut edit) = self.playlist_edit.take() else { return };
        if edit.lookup.is_none() && edit.original_privacy.is_empty() && !edit.lookup_failed {
            let session = self.account.google.clone();
            let id = edit.id.clone();
            let (tx,rx)=channel();
            edit.lookup=Some(rx);
            let repaint=ctx.clone();
            std::thread::spawn(move || {
                let _=tx.send(match session {
                    Some(g)=>g.playlist_privacy(&id),
                    None=>music::playlist_privacy(&id),
                });
                repaint.request_repaint();
            });
        }
        if let Some(result)=edit.lookup.as_ref().map(|r|r.try_recv()) {
            if !matches!(result,Err(std::sync::mpsc::TryRecvError::Empty)) {
                edit.lookup=None;
                let level = result.ok().and_then(|v|v.ok()).unwrap_or_default();
                edit.original_privacy = match level.to_ascii_lowercase().as_str() {
                    "private"=>"private","public"=>"public","unlisted"=>"unlisted",_=>""
                };
                edit.privacy=edit.original_privacy;
                edit.lookup_failed=edit.privacy.is_empty();
            }
        }
        let mut open = true;
        let mut save = false;
        let mut cover_window = false;
        desktop::dialog(ctx, "Edit YouTube playlist", &mut open, [460., 410.], |ui| {
            ui.label(crate::tr("Name"));
            ui.text_edit_singleline(&mut edit.title);
            ui.checkbox(&mut edit.replace_description, crate::tr("Replace description (empty clears it)"));
            if edit.replace_description { ui.text_edit_multiline(&mut edit.description); }
            ui.label(crate::tr("Privacy"));
            if edit.lookup.is_some() {ui.spinner();}
            if edit.lookup_failed {
                ui.label(crate::tr("Could not read the current privacy from YouTube."));
                if ui.button(crate::tr("Retry")).clicked() {edit.lookup_failed=false;}
            }
            ui.add_enabled_ui(!edit.original_privacy.is_empty(),|ui| ui.horizontal(|ui| {
                for (value, label) in [("private","Private"), ("unlisted","Unlisted"), ("public","Public")] {
                    ui.selectable_value(&mut edit.privacy, value, tr(label));
                }
            }));
            ui.separator();
            if self.account.google.is_some() {
                ui.horizontal(|ui| {
                    if ui.button(crate::tr("Choose square JPG or PNG")).clicked() { chooser::choose_asset(&mut edit.cover); }
                    if ui.button(crate::tr("Clear selection")).clicked() { edit.cover.clear(); }
                });
                ui.label(&edit.cover);
            } else {
                #[cfg(all(windows,feature="distribution"))]
                {
                    cover_window = ui.add_enabled(self.pending_change.is_none() && self.account.task.is_none(), Button::new(crate::tr("Change cover in 888Player"))).clicked();
                    ui.label(crate::tr("Use the pencil on the cover in the private YouTube window, then close it to refresh."));
                }
            }
            ui.hyperlink_to(tr("Open playlist on YouTube"), format!("https://www.youtube.com/playlist?list={}",edit.id));
            ui.label(crate::tr("Changes are saved directly to YouTube."));
            let enabled = self.pending_change.is_none() && self.account.task.is_none() && !self.account.name.is_empty()
                && !edit.title.trim().is_empty() && (edit.changes()!=json!({}) || !edit.cover.is_empty());
            save = ui.add_enabled(enabled, Button::new(crate::tr("Save to YouTube"))).clicked();
        });
        #[cfg(all(windows,feature="distribution"))]
        if cover_window && self.pending_change.is_none() {
            if let Some(cookie) = music::playback_cookie() {
                let (tx,rx) = channel();
                self.pending_change = Some(rx);
                let id = edit.id.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(open_cover(&id, &cookie));
                });
            } else { self.status = "Sign in to YouTube Music first".into(); }
        }
        if save {
            let session = self.account.google.clone();
            let (tx,rx) = channel();
            self.pending_change = Some(rx);
            self.status = "Updating YouTube playlist…".into();
            std::thread::spawn(move || {
                let _ = tx.send(match session {
                    Some(g) => g.edit_playlist(&edit),
                    None => music::edit_playlist(&edit.id, edit.changes()),
                });
            });
        } else if open { self.playlist_edit = Some(edit); }
    }
}
#[test]
fn edit_keeps_unspecified_fields() {
    let mut e = Editor::new("Original", "VLPL123");
    assert_eq!(e.id, "PL123");
    assert_eq!(e.changes(), json!({}));
    e.original_privacy="private";
    e.privacy="private";
    assert_eq!(e.changes(),json!({}));
    e.replace_description = true;
    e.privacy = "unlisted";
    assert_eq!(e.changes(), json!({"description":"","privacyStatus":"unlisted"}));
}

pub fn menu(row: &Response, name: &str, id: &str, draft: &mut Option<Editor>) {
    if !id.starts_with("VLPL") { return; }
    row.context_menu(|ui| {
        if ui.button(crate::tr("Edit YouTube playlist")).clicked() {
            *draft = Some(Editor::new(name, id));
            ui.close_menu();
        }
    });
}

#[cfg(all(windows,feature="distribution"))]
fn open_cover(id: &str, cookie: &str) -> Result<String,String> {
    use std::{io::Write,process::Stdio};
    let exe = std::env::current_exe().map_err(|e|e.to_string())?;
    let mut child = cmd(&exe.to_string_lossy()).args(["--playlist-cover",id])
        .stdin(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    child.stdin.take().unwrap().write_all(cookie.as_bytes()).map_err(|e| e.to_string())?;
    if !child.wait().map_err(|e|e.to_string())?.success() {
        return Err("Cannot open the private YouTube editor. Try signing in again.".into());
    }
    Ok("Cover window closed".into())
}
