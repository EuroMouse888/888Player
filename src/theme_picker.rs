use super::*;

pub struct Row {
    pub name: String,
    palette: [Color32; 5],
    animated: bool,
}

pub fn default_alias(s: &str) -> bool {
    ["Default", "DefaultTheme", "Obsidan"]
        .iter()
        .any(|k| s.eq_ignore_ascii_case(k))
}

pub fn display(name: &str) -> &str {
    if default_alias(name) {
        "Obsidan"
    } else {
        name
    }
}

fn preview(name: String, data: &Value, custom: &Value) -> Row {
    let get = |group: &str, key: &str| {
        custom[group][key]
            .as_str()
            .or_else(|| data[group][key].as_str())
            .unwrap_or_default()
            .to_owned()
    };
    let palette = [
        ("fondo", "color"),
        ("botones", "color_fondo"),
        ("botones", "color_hover"),
        ("texto", "color_acento"),
        ("video_panel", "bar_color"),
    ]
    .map(|(g, k)| {
        Color32::from_hex(&get(g, k))
            .or_else(|_| Color32::from_hex(&get("texto", "color_lista")))
            .unwrap_or(Color32::GRAY)
    });
    let animated = get("fondo", "modo") == "imagen"
        && get("fondo", "imagen_path")
            .to_ascii_lowercase()
            .ends_with(".gif");
    Row {
        name,
        palette,
        animated,
    }
}

pub fn hidden(name: &str) -> bool {
    ["yt","888","euromouse888","prueba","prueba1"].iter().any(|n|name.eq_ignore_ascii_case(n))
}

pub fn rows(settings: &Value) -> Vec<Row> {
    let mut names = vec!["DefaultTheme".to_string()];
    names.extend(presets::COLLECTION.iter().map(|p| p.name.to_owned()));
    if let Ok(entries) = std::fs::read_dir(theme::root().join("themes")) {
        let mut extra: Vec<_> = entries
            .flatten()
            .filter(|d| d.path().join("theme.json").is_file())
            .map(|d| d.file_name().to_string_lossy().into_owned())
            .filter(|s| !hidden(s) && !default_alias(s) && !names.iter().any(|n| n.eq_ignore_ascii_case(s)))
            .collect();
        extra.sort_by_key(|s| s.to_lowercase());
        names.extend(extra);
    }
    names
        .into_iter()
        .map(|name| {
            let data = theme::read_data(&name);
            let custom = &settings["custom"][&name];
            preview(name, &data, custom)
        })
        .collect()
}

pub fn selector(
    ui: &mut Ui,
    rows: &[Row],
    current: &str,
    settings: &mut settings::Settings,
    confirm: &mut Option<String>,
) -> Option<String> {
    let mut switch = None;
    let active: Vec<_> = rows
        .iter()
        .filter(|r| settings.data["deleted_themes"][&r.name] != true)
        .collect();
    for row in &active {
        let name = &row.name;
        ui.push_id(name, |ui| {
            ui.horizontal(|ui| {
                for c in row.palette {
                    let (r, _) = ui.allocate_exact_size(vec2(16., 20.), Sense::hover());
                    ui.painter().rect(
                        r,
                        4.,
                        c,
                        Stroke::new(0.6_f32, ui.visuals().weak_text_color()),
                    );
                }
                if ui
                    .selectable_label(
                        display(current) == display(name),
                        RichText::new(display(name)).size(15.).strong(),
                    )
                    .clicked()
                {
                    *confirm = None;
                    switch = Some(name.clone());
                }
                if row.animated {
                    ui.small("GIF");
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if confirm.as_ref() == Some(name) {
                        if ui.button(crate::tr("Cancel")).clicked() {
                            *confirm = None;
                        }
                        if ui.button(crate::tr("Confirm delete")).clicked() {
                            settings.data["deleted_themes"][name] = true.into();
                            settings.changed = Some(Instant::now());
                            if display(current) == display(name) {
                                switch = active
                                    .iter()
                                    .find(|r| r.name != *name)
                                    .map(|r| r.name.clone());
                            }
                            *confirm = None;
                        }
                    } else if ui
                        .add_enabled(active.len() > 1, Button::new(crate::tr("Delete")).small())
                        .clicked()
                    {
                        *confirm = Some(name.clone());
                    }
                });
            })
        });
    }
    switch
}

#[test]
fn palette_and_aliases() {
    assert!(hidden("yt") && hidden("YT"));
    let rows = rows(&Value::Null);
    assert_eq!(
        rows.iter()
            .filter(|r| display(&r.name) == "Obsidan")
            .count(),
        1
    );
    let custom = serde_json::json!({"texto":{"color_acento":"#ff0000"}});
    assert_eq!(
        preview("test".into(), &Value::Null, &custom).palette[3],
        Color32::RED
    );
}

pub fn create(name: &str, data: &Value, settings: &mut settings::Settings) -> Result<(), String> {
    let root = theme::root().join("themes");
    let dir = root.join(name);
    let old = settings.data["deleted_themes"]
        .as_object()
        .and_then(|m| {
            m.iter()
                .find(|(k, v)| k.eq_ignore_ascii_case(name) && **v == true)
        })
        .map(|(k, _)| k.clone());
    if let Some(old) = old {
        if dir.exists() {
            let canonical = dir.canonicalize().map_err(|e| e.to_string())?;
            if canonical.parent() != Some(root.canonicalize().map_err(|e| e.to_string())?.as_path())
            {
                return Err("Invalid theme directory".into());
            }
            let file = dir.join("theme.json");
            if file.exists() {
                std::fs::rename(
                    &file,
                    dir.join(format!(
                        "previous-{}.json",
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_nanos()
                    )),
                )
                .map_err(|e| e.to_string())?;
            }
        }
        for group in ["deleted_themes", "custom", "themes"] {
            if let Some(m) = settings.data[group].as_object_mut() {
                m.remove(&old);
            }
        }
    } else if dir.exists() {
        return Err("Choose a different theme name".into());
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(
        dir.join("theme.json"),
        serde_json::to_vec_pretty(data).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    settings.changed = Some(Instant::now());
    Ok(())
}
