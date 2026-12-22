use super::*;
use std::cell::Cell;

// Only UI strings are translated. Keep action IDs, theme keys and network data stable.
thread_local! { static SPANISH: Cell<bool> = const { Cell::new(false) }; }

pub fn activate(data: &Value) {
    SPANISH.set(data["language"] == "es");
}

pub fn selector(ui: &mut Ui, settings: &mut settings::Settings) {
    let mut spanish = settings.data["language"] == "es";
    let previous = spanish;
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Interface language"));
        for (value, label) in [(true, "Español"), (false, "English")] {
            let response = ui.selectable_value(&mut spanish, value, label);
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(Id::new(("language", value)), response.rect));
            if response.changed() { ui.ctx().request_repaint(); }
        }
    });
    if spanish != previous {
        settings.data["language"] = Value::from(if spanish { "es" } else { "en" });
        settings.changed = Some(Instant::now());
        activate(&settings.data);
        ui.ctx().request_repaint_of(ViewportId::ROOT);
        ui.ctx().request_repaint();
    }
}

#[test]
fn language_selector_switches_both_ways() {
    let ctx = Context::default();
    let mut prefs = settings::Settings::default();
    let mut draw = |events| {
        let _ = ctx.run(RawInput { events, ..Default::default() }, |ctx| {
            CentralPanel::default().show(ctx, |ui| selector(ui, &mut prefs));
        });
        (prefs.data["language"].clone(), prefs.changed.is_some())
    };
    draw(vec![]);
    for (value, code, play) in [(true, "es", "Reproducir"), (false, "en", "Play")] {
        let pos = ctx.data(|d| d.get_temp::<Rect>(Id::new(("language", value))).unwrap().center());
        draw(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            let result = draw(vec![Event::PointerButton {
                pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
            }]);
            if !pressed {
                assert_eq!(result, (Value::from(code), true));
                assert_eq!(tr("Play"), play);
            }
        }
        draw(vec![]);
    }
}

pub fn tr(text: &str) -> &str {
    if !SPANISH.get() { return text; }
    static ES: std::sync::LazyLock<std::collections::HashMap<&str, &str>> =
        std::sync::LazyLock::new(|| include_str!("es.txt").lines()
            .filter_map(|s| s.split_once('|')).collect());
    ES.get(text).copied().unwrap_or(text)
}

#[test]
fn language_follows_saved_preferences() {
    let mut keys = std::collections::HashSet::new();
    for line in include_str!("es.txt").lines().filter(|s| !s.is_empty()) {
        let (en, es) = line.split_once('|').unwrap();
        assert!(keys.insert(en) && !es.is_empty(), "{en}");
    }
    activate(&serde_json::json!({"language":"es"}));
    assert_eq!(tr("Customize"), "Personalizar");
    assert_eq!(tr("Home"), "Inicio");
    assert_eq!(tr("FEmusic_home"), "FEmusic_home");
    activate(&Value::Null);
    assert_eq!(tr("Home"), "Home");
}
