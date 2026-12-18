use super::*;
use serde_json::json;

#[derive(Clone)]
pub struct Editor {
    pub id: String,
    original: String,
    pub title: String,
    description: String,
    replace_description: bool,
    privacy: &'static str,
    pub cover: String,
}
impl Editor {
    pub fn new(name: &str, id: &str) -> Self {
        Self {
            id: id.trim_start_matches("VL").into(), original: name.into(),
            title: name.into(), description: String::new(), replace_description: false,
            privacy: "", cover: String::new(),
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
        if !self.privacy.is_empty() {
            v["privacyStatus"] = json!(self.privacy);
        }
        v
    }
}
impl Player {
    pub fn playlist_editor(&mut self, ctx: &Context) {
        let Some(mut edit) = self.playlist_edit.take() else { return };
        let mut open = true;
        let mut save = false;
        desktop::dialog(ctx, "Edit YouTube playlist", &mut open, [460., 410.], |ui| {
            ui.label("Name");
            ui.text_edit_singleline(&mut edit.title);
            ui.checkbox(&mut edit.replace_description, "Replace description (empty clears it)");
            if edit.replace_description { ui.text_edit_multiline(&mut edit.description); }
            ui.label("Privacy");
            ui.horizontal(|ui| {
                for (value, label) in [("", "Unchanged"), ("private","Private"), ("unlisted","Unlisted"), ("public","Public")] {
                    ui.selectable_value(&mut edit.privacy, value, label);
                }
            });
            ui.separator();
            if self.account.google.is_some() {
                ui.horizontal(|ui| {
                    if ui.button("Choose square JPG or PNG").clicked() { chooser::choose_asset(&mut edit.cover); }
                    if ui.button("Clear selection").clicked() { edit.cover.clear(); }
                });
                ui.label(&edit.cover);
            } else {
                ui.label("For cover uploads, connect with Google OAuth or edit on YouTube.");
            }
            ui.hyperlink_to("Open playlist on YouTube", format!("https://www.youtube.com/playlist?list={}",edit.id));
            ui.label("Changes are saved directly to YouTube.");
            let enabled = self.pending_change.is_none() && self.account.task.is_none() && !self.account.name.is_empty()
                && !edit.title.trim().is_empty() && (edit.changes()!=json!({}) || !edit.cover.is_empty());
            save = ui.add_enabled(enabled, Button::new("Save to YouTube")).clicked();
        });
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
    e.replace_description = true;
    e.privacy = "unlisted";
    assert_eq!(e.changes(), json!({"description":"","privacyStatus":"unlisted"}));
}
