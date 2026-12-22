use super::*;
use serde_json::json;
const TABS: [(&str, &[&str]); 13+cfg!(all(windows,feature="distribution")) as usize] = [
    ("Background", &["fondo"]),
    ("Buttons", &["botones"]),
    ("Widgets", &["widgets"]),
    ("Icons", &["iconos"]),
    ("Text", &["texto"]),
    ("Window", &["ventana"]),
    ("Lists", &["lista", "fondos_secciones"]),
    ("Menu", &["sidebar_orden", "fondos_botones"]),
    ("Panels", &["fondos_paneles"]),
    ("Video", &["video_panel"]),
    ("Stickers", &["stickers", "stickers_blur"]),
    ("Themes", &[]),
    ("General", &["ajustes_generales"]),
    #[cfg(all(windows,feature="distribution"))]
    ("Updates",&[]),
];
#[derive(Default)]
pub struct Editor {
    confirm: bool,
    delete_theme: Option<String>,
    rows: Vec<theme_picker::Row>,
    name: String,
    message: String,
    tab: usize,
    draft: Value,
    stickers: bool,
}
fn label(k: &str) -> &str {
    tr(match k {
        "modo" => "Mode",
        "color" => "Color",
        "color2" => "Second color",
        "degradado_direccion" => "Gradient direction",
        "imagen_path" => "Image or GIF",
        "video_path" => "Video file",
        "overlay_opacidad" => "Background overlay",
        "tamano" => "Button size",
        "forma" => "Button shape",
        "forma_custom_path" => "Shape PNG",
        "usar_formas" => "Use shapes",
        "color_fondo" => "Background",
        "color_hover" => "Hover",
        "color_texto" => "Text and icons",
        "borde_ancho" => "Border width",
        "borde_color" => "Border color",
        "esquina_radio" => "Corner radius",
        "espaciado" => "Spacing",
        "color_fondo_barra" => "Player controls background",
        "titulo" => "Title",
        "song_in_title" => "Show current song before window title",
        "ancho" => "Width",
        "alto" => "Height",
        "transparencia" => "Transparency",
        "siempre_encima" => "Always on top",
        "tema_base" => "Base theme",
        "barra_personalizada" => "Custom title bar",
        "ocultar_consola" => "Hide console",
        "fuente_familia" => "Font family",
        "fuente_custom_path" => "Font file",
        "fuente_tam_titulo" => "Heading size",
        "fuente_tam_lista" => "List text size",
        "fuente_tam_pequena" => "Small text size",
        "color_titulo" => "Title color",
        "color_subtitulo" => "Subtitle color",
        "color_lista" => "List text",
        "color_acento" => "Accent",
        "tamano_fuente_icono" => "Icon font size",
        "color_item_hover" => "Row hover",
        "color_item_activo" => "Playing track background",
        "playing_color" => "Playing track title",
        "minimize_color" => "Minimize icon color",
        "maximize_color" => "Maximize icon color",
        "fullscreen_color" => "Fullscreen icon color",
        "close_color" => "Close icon color",
        "playlist_button_size" => "Playlist buttons and track count (pt)",
        "altura_fila" => "Row height",
        "mostrar_thumbnails" => "Show thumbnails",
        "tamano_thumbnail" => "Thumbnail size",
        "escala_canciones" => "Track scale",
        "subrayar_titulos" => "Underline titles",
        "fondo_texto_filas" => "Row text background",
        "lote_progresivo" => "Batch size",
        "recomendaciones_continuacion" => "Continue with recommendations",
        "recomendaciones_cantidad" => "Recommendations",
        "animated_controls" => "Animated controls and panels",
        "vista_playlists" => "Playlist view",
        "buscador" => "Search field",
        "slider_volumen" => "Volume slider",
        "slider_progreso" => "Progress slider",
        "fondo" => "Background",
        "texto" => "Text",
        "borde" => "Border",
        "pulgar" => "Thumb",
        "pista" => "Track",
        "seleccion" => "Selection",
        "activo" => "Active",
        "activo_fondo" => "Active background",
        "activo_texto" => "Active text",
        "inicio" => "Home",
        "buscar" => "Search",
        "favoritas" => "Liked",
        "explorar" => "Explore",
        "cola" => "Queue",
        "barra_superior" => "Top bar",
        "lateral" => "Sidebar",
        "lateral_playlists" => "Playlist sidebar",
        "reproductor" => "Player",
        "progreso" => "Progress",
        "volumen" => "Volume",
        "sidebar_orden" => "Sidebar order",
        "fondos_secciones" => "Section backgrounds",
        "fondos_botones" => "Menu buttons",
        "stickers_blur" => "Sticker blur",
        "path" => "Image file",
        "dx" => "Horizontal offset",
        "dy" => "Vertical offset",
        "w" => "Width",
        "h" => "Height",
        "visible" => "Show video",
        "top" => "Keep video on top",
        "background" => "Video background",
        "fps" => "Frame rate",
        "res_w" => "Video width",
        "res_h" => "Video height",
        "volume_step" => "Volume step (%)",
        "text_only" => "Text only (hide button backgrounds)",
        "custom_bar" => "Custom title bar",
        "icon_path" => "Application icon",
        "playlist_tracks" => "Open playlist",
        "bar_color" => "Title bar color",
        "title_color" => "Title text color",
        "inset_top" => "Top inset (%)",
        "inset_bottom" => "Bottom inset (%)",
        "inset_left" => "Left inset (%)",
        "inset_right" => "Right inset (%)",
        "font_window" => "Window title",
        "font_video" => "Video title",
        "font_collections" => "Collection links",
        "font_player" => "Playing track",
        "font_times" => "Progress times",
        "font_controls" => "Controls",
        "font_duration" => "Song duration",
        "font_volume" => "Volume",
        "font_library" => "Sidebar playlists",
        "font_playlist_header" => "Playlist heading",
        "font_search" => "Search",
        "font_menu" => "Menu",
        _ => k,
    })
}
fn edit(ui: &mut Ui, k: &str, v: &mut Value) {
    if k=="vista_playlists" {return}
    ui.push_id(k, |ui| match v {
        Value::Object(fields) => {
            if k=="ventana" { fields.entry("song_in_title").or_insert(json!(false)); }
            let old_mode = fields.get("forma").cloned();
            let shape = fields.get("forma_custom_path").cloned();
            let video = fields.get("video_path").cloned();
            let old = fields.get("imagen_path").cloned();
            for (key, value) in fields.iter_mut() {
                if k == "lista" && key.starts_with("playlist_button_") {
                    continue;
                }
                if k == "video_panel" && key == "top" {
                    continue;
                }
                if value.is_object() {
                    ui.collapsing(label(key), |ui| edit(ui, key, value));
                } else {
                    edit(ui, key, value)
                }
            }
            if (shape.as_ref() != fields.get("forma_custom_path")
                || (old_mode.as_ref() != fields.get("forma")
                    && fields.get("forma").is_some_and(|v| v == "custom")))
                && fields
                    .get("forma_custom_path")
                    .and_then(Value::as_str)
                    .is_some_and(|p| !p.is_empty())
            {
                fields.insert("forma".into(), json!("custom"));
                fields.insert("usar_formas".into(), json!(true));
                fields.insert("text_only".into(), json!(false));
            }
            if video.as_ref() != fields.get("video_path")
                && fields
                    .get("video_path")
                    .and_then(Value::as_str)
                    .is_some_and(|p| !p.is_empty())
            {
                fields.insert("modo".into(), json!("video"));
            }
            if old.as_ref() != fields.get("imagen_path")
                && fields
                    .get("imagen_path")
                    .and_then(Value::as_str)
                    .is_some_and(|p| !p.is_empty())
            {
                fields.insert("modo".into(), json!("imagen"));
            }
        }
        Value::Array(items) => {
            let mut action = None;
            for (i, item) in items.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        ui.strong(if let Some(s) = item.as_str() {
                            label(s).to_string()
                        } else {
                            format!("Sticker {}", i + 1)
                        });
                        if ui.small_button(crate::tr("Up")).clicked() {
                            action = Some((i, -1i32))
                        }
                        if ui.small_button(crate::tr("Down")).clicked() {
                            action = Some((i, 1))
                        }
                        if k == "stickers" && ui.small_button(crate::tr("Remove")).clicked() {
                            action = Some((i, 0))
                        }
                    });
                    if item.is_object() {
                        ui.indent("settings", |ui| edit(ui, "item", item));
                    }
                });
            }
            if let Some((i, d)) = action {
                if d == 0 {
                    items.remove(i);
                } else if let Some(j) = i
                    .checked_add_signed(d as isize)
                    .filter(|j| *j < items.len())
                {
                    items.swap(i, j)
                }
            }
            if k == "stickers" && ui.button(crate::tr("Add sticker...")).clicked() {
                let mut path = String::new();
                chooser::choose_asset(&mut path);
                if !path.is_empty() {
                    items.push(json!({"path":path,"dx":20,"dy":80,"w":150,"h":150}))
                }
            }
        }
        Value::Bool(b) => {
            ui.checkbox(b, label(k));
        }
        Value::Number(n) => {
            ui.horizontal(|ui| {
                ui.label(label(k));
                if k == "volume_step" {
                    let mut f = n.as_f64().unwrap_or(1.);
                    if ui
                        .add(
                            DragValue::new(&mut f)
                                .speed(0.01)
                                .max_decimals(5)
                                .range(0.00001..=100.),
                        )
                        .changed()
                    {
                        *n = serde_json::Number::from_f64(f).unwrap()
                    }
                } else if matches!(k, "transparencia" | "overlay_opacidad" | "escala_canciones") {
                    let mut f = n.as_f64().unwrap_or_default();
                    let range = if k == "escala_canciones" {
                        0.5..=3.0
                    } else {
                        0.0..=1.0
                    };
                    if ui.add(Slider::new(&mut f, range)).changed() {
                        *n = serde_json::Number::from_f64(f).unwrap()
                    }
                } else {
                    let mut i = n.as_i64().unwrap_or_default();
                    let range = match k {
                        "playlist_button_size" => 7..=52,
                        "altura_fila" => 40..=1100,
                        "tamano_thumbnail" => 1..=1024,

                        k if k.starts_with("inset_") => 0..=49,
                        k if k.starts_with("font_") => 7..=80,
                        "dx" | "dy" | "x" | "y" => -5000..=5000,
                        "fps" => 1..=60,
                        "w" | "h" | "ancho" | "alto" | "res_w" | "res_h" => 1..=8192,
                        _ => 0..=300,
                    };
                    if ui.add(DragValue::new(&mut i).range(range)).changed() {
                        *n = i.into()
                    }
                }
            });
        }
        Value::String(s) => {
            ui.horizontal_wrapped(|ui| {
                ui.label(label(k));
                let choices: &[&str] = match k {
                    "vista_playlists" => &["list", "grid", "custom"],
                    "modo" => &["heredar", "color", "degradado", "imagen", "video"],
                    "forma" => &["cuadrado", "redondo", "circulo", "custom", "none"],
                    "degradado_direccion" => &["vertical", "horizontal"],
                    "tema_base" => &["oscuro", "claro"],
                    _ => &[],
                };
                if !choices.is_empty() {
                    ComboBox::from_id_salt("choice")
                        .selected_text(option(s))
                        .show_ui(ui, |ui| {
                            for c in choices {
                                ui.selectable_value(s, c.to_string(), option(c));
                            }
                        });
                } else {
                    let color = s.starts_with('#')
                        || k.contains("color")
                        || matches!(
                            k,
                            "texto" | "borde" | "fondo" | "activo" | "pulgar" | "pista"
                        );
                    if color {
                        color_picker(ui, s);
                    }
                    ui.add(TextEdit::singleline(s).desired_width(if color { 96. } else { 210. }));
                    if k.ends_with("path") && ui.button(crate::tr("Browse...")).clicked() {
                        chooser::choose_asset(s)
                    }
                }
            });
        }
        _ => (),
    });
}
fn import_visuals(draft: &mut Value, incoming: &Value) {
    let panel = draft["video_panel"].clone();
    let window = draft["ventana"].clone();
    for (k,v) in incoming.as_object().unwrap() { draft[k] = v.clone(); }
    settings::apply_layout(draft, &panel);
    for k in ["ancho","alto"] {
        if window[k].is_number() { draft["ventana"][k] = window[k].clone(); }
    }
}

#[test]
fn theme_import_keeps_video_and_window_geometry() {
    let mut draft = json!({"video_panel":{"dx":-10,"dy":80,"w":640,"h":360},
        "ventana":{"ancho":1280,"alto":720}});
    let original = draft.clone();
    import_visuals(&mut draft, &json!({"video_panel":{"dx":999,"dy":0,"w":200,"h":100,"bar_color":"#FF0000"},
        "ventana":{"ancho":1920,"alto":1080}}));
    for k in settings::GEOMETRY { assert_eq!(draft["video_panel"][k], original["video_panel"][k]); }
    assert_eq!(draft["ventana"], original["ventana"]);
    assert_eq!(draft["video_panel"]["bar_color"], "#FF0000");
}
fn option(s: &str) -> &str {
    tr(match s {
        "heredar" => "Inherit",
        "color" => "Solid color",
        "degradado" => "Gradient",
        "imagen" => "Image / GIF",
        "redondo" => "Rounded",
        "cuadrado" => "Square",
        "circulo" => "Circle",
        "oscuro" => "Dark",
        "claro" => "Light",
        _ => s,
    })
}
impl Player {
    pub fn customize(&mut self, ctx: &Context) {
        if !self.custom {
            self.editor.draft = Value::Null;
            return;
        }
        if self.editor.draft.is_null() {
            self.editor.rows.clear();
            self.editor.delete_theme=None;
            self.editor.draft = self.theme.data.clone();
            self.editor.stickers = self.theme.stickers;
        }
        let mut open = true;
        let mut switch = None;
        let mut apply = false;
        let mut reset = false;
        desktop::dialog(ctx, "Customize", &mut open, [760., 620.], |ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, (title, _)) in TABS.iter().enumerate() {
                    ui.selectable_value(&mut self.editor.tab, i, tr(title));
                }
            });
            ui.separator();
            #[cfg(all(windows,feature="distribution"))]
            if TABS[self.editor.tab].0=="Updates"{self.updates.ui(ui,&mut self.settings);return}
            ui.horizontal_wrapped(|ui| {
                if ui.button(crate::tr("Apply and save")).clicked() {
                    apply = true
                }
                if ui.button(crate::tr("Reset to theme defaults")).clicked() {
                    self.editor.confirm = true
                }
                ui.label(theme_picker::display(&self.theme.name));
            });
            ui.separator();
            if self.editor.confirm {
                ui.horizontal(|ui| {
                    ui.label(crate::tr("Discard saved theme changes?"));
                    if ui.button(crate::tr("Confirm reset")).clicked() {
                        reset = true;
                        self.editor.confirm = false
                    }
                    if ui.button(crate::tr("Cancel")).clicked() {
                        self.editor.confirm = false
                    }
                });
            }
            if TABS[self.editor.tab].0 == "General" {
                self.setup.button(ui);
                Self::general_tab(ui, &mut self.settings, &mut self.lastfm, &self.theme, ctx);
                return;
            }
            let (title, keys) = TABS[self.editor.tab];
            ScrollArea::vertical()
                .id_salt(title)
                .max_height((ctx.screen_rect().height() - 230.).max(200.))
                .show(ui, |ui| {
                    ui.heading(tr(title));
if title=="Buttons"{
if ui.button(crate::tr("Choose custom button image...")).clicked(){
let mut path=String::new();chooser::choose_asset(&mut path);
if !path.is_empty(){match ::image::open(&path){
Ok(_)=>{let b=&mut self.editor.draft["botones"];b["forma_custom_path"]=json!(path);b["forma"]=json!("custom");b["usar_formas"]=json!(true);b["text_only"]=json!(false);self.editor.message.clear()},
Err(e)=>self.editor.message=format!("Cannot read image: {e}")
}}}
if self.editor.message.starts_with("Cannot read image"){ui.colored_label(Color32::LIGHT_RED,&self.editor.message);}
}
                    if title == "Background"{ui.label(crate::tr("Insets crop the available area by a percentage of the window. Media stretches to fill the rest."));}
if title == "Themes" {
ui.horizontal_wrapped(|ui|{
ui.add(TextEdit::singleline(&mut self.editor.name).hint_text(crate::tr("New theme name")).desired_width(140.));
if ui.button(crate::tr("New theme")).clicked(){
let n=self.editor.name.trim();
if theme_picker::default_alias(n){self.editor.message="That name is reserved for Obsidan".into()}else if n.is_empty()||!n.chars().all(|c|c.is_alphanumeric()||"-_ ".contains(c)){self.editor.message="Enter a name using letters, numbers, spaces or - _".into()}else{
let v=portable(&self.editor.draft,&theme::root().join("themes").join(&self.theme.name));
match theme_picker::create(n,&v,&mut self.settings){Ok(())=>{switch=Some(n.into());self.editor.message.clear()},Err(e)=>self.editor.message=e}
}}
if ui.button(crate::tr("Load theme")).clicked(){match chooser::load_json(){
Ok(Some((p,v))) if v["fondo"].is_object()&&v["botones"].is_object()&&["lista","texto","ventana","fondos_paneles","fondos_secciones","video_panel"].iter().all(|k|v[*k].is_null()||v[*k].is_object())=>{
let incoming=portable(&v,p.parent().unwrap());import_visuals(&mut self.editor.draft,&incoming);self.editor.message="Loaded draft. Apply to current theme or create a new theme.".into()},
Ok(Some(_))=>self.editor.message="Invalid theme".into(),Err(e)=>self.editor.message=e,_=>()}}
if ui.button(crate::tr("Export theme")).clicked(){self.editor.message=chooser::save_json(&portable(&self.editor.draft,&theme::root().join("themes").join(&self.theme.name)))}
});ui.label(&self.editor.message);
                        ui.separator();
                        ui.strong("888 Collection");
                        if self.editor.rows.is_empty() {
                            self.editor.rows=theme_picker::rows(&self.settings.data);
                        }
                        if let Some(name)=theme_picker::selector(ui,&self.editor.rows,&self.theme.name,&mut self.settings,&mut self.editor.delete_theme) {
                            switch=Some(name);
                        }
                    }
if title=="Lists"{
ui.strong(crate::tr("Back / Add all to queue / Refresh"));
let cfg=&mut self.editor.draft["lista"];
for(key,label,lo,hi)in [("playlist_button_size","Text and track count",7,52),("playlist_button_height","Button height",12,180),("playlist_button_padding","Side padding",0,100)]{
let mut n=cfg[key].as_i64().unwrap_or(14);
if ui.add(Slider::new(&mut n,lo..=hi).text(label)).changed(){cfg[key]=json!(n)}
}
ui.separator();
}
if title=="Video"{
ui.label(crate::tr("Video size and position are shared across all themes."));
let data=&mut self.editor.draft["video_panel"];
if !data.is_object(){*data=json!({})}
for(k,v)in [("visible",json!(false)),("fps",json!(60)),("bar_color",json!("#ee1199")),("title_color",json!("#000000")),("background",json!("#000000"))]{if data[k].is_null(){data[k]=v}}
ui.label(crate::tr("Resolution"));
ui.horizontal_wrapped(|ui|{for h in [144,240,360,480,720,1080,1440,2160]{if ui.selectable_label(data["res_h"]==h,format!("{h}p")).clicked(){data["res_h"]=json!(h);data["res_w"]=json!(((h*16/9)+1)& !1)}}});
if ui.button(crate::tr("Bring video back to main window")).clicked(){data["dx"]=json!(50);data["dy"]=json!(80);data["visible"]=json!(true)}
}
                    if title == "Stickers" {
                        ui.checkbox(&mut self.editor.stickers, crate::tr("Show stickers"));
                    }
                    for key in keys {
                        if keys.len() > 1 {
                            ui.strong(label(key));
                        }
                        edit(ui, key, &mut self.editor.draft[*key]);
                    }
                });
        });
        self.custom = open;
        if switch.is_some() || reset {
            self.editor.confirm = false;
            self.persist(true);
            let name = switch.unwrap_or_else(|| self.theme.name.clone());
            self.theme = theme::Theme::load(&name);
            if !reset {
                self.apply_customization()
            } else {
                settings::apply_quality(&mut self.theme.data,&self.settings.data);
                settings::apply_layout(&mut self.theme.data,&self.settings.data["shared_video_layout"]);
                self.settings.data["custom"][&name] = Value::Null;
                self.settings.data["artwork_by_theme"][&name] = Value::Null;
                self.settings.changed = Some(Instant::now())
            }
            self.editor.draft = Value::Null;
            self.persist(true);
            self.theme.window(ctx, false);
        } else if apply {
            let resize = self.editor.draft["ventana"]["ancho"]
                != self.theme.data["ventana"]["ancho"]
                || self.editor.draft["ventana"]["alto"] != self.theme.data["ventana"]["alto"];
            self.editor.rows.clear();
            let panel=&self.editor.draft["video_panel"];
            for k in ["fps","res_w","res_h"] {
                if panel[k].is_number(){self.settings.data["quality"][k]=panel[k].clone();}
            }
            let moved=settings::GEOMETRY.iter().any(|k|panel[*k]!=self.theme.data["video_panel"][*k]);
            if moved {
                let size=ctx.input(|i|i.viewport().inner_rect).map(|r|r.size()).unwrap_or_else(||ctx.screen_rect().size());
                self.settings.data["shared_video_layout"]=json!({"dx":panel["dx"],"dy":panel["dy"],"w":panel["w"],"h":panel["h"],"width":size.x,"height":size.y});
            }
            let decoder_changed = ["fps","res_w","res_h"].iter().any(|k|panel[*k]!=self.theme.data["video_panel"][*k]);
            self.theme = theme::Theme::from_data(&self.theme.name, self.editor.draft.clone());
            settings::apply_layout(&mut self.theme.data,&self.settings.data["shared_video_layout"]);
            self.theme.stickers = self.editor.stickers;
            let mut custom = json!({});
            for (_, sections) in TABS {
                for section in sections {
                    custom[*section] = self.theme.data[*section].clone()
                }
            }
            self.settings.data["custom"][&self.theme.name] = custom;
            self.settings.changed = Some(Instant::now());
            if moved { self.video_initial = None; }
            if decoder_changed { self.video.stop(); }
            self.theme.window(ctx, resize);
            self.persist(true);
        }
    }

    /// General application settings: download folder, font size, updater, etc.
    fn general_tab(ui: &mut Ui, settings: &mut settings::Settings, fm:&mut lastfm::LastFm, theme: &theme::Theme, _ctx: &Context) {
        ui.heading(crate::tr("General settings"));
        language::selector(ui, settings);
        fm.cache_settings(ui);

        ui.separator();
        ui.strong(crate::tr("Privacy"));
        let mut hidden=settings.data["hide_account_name"]==true;
        if ui.checkbox(&mut hidden,crate::tr("Hide account name on main screen")).changed() {
            settings.data["hide_account_name"]=hidden.into();
            settings.changed=Some(Instant::now());
        }

        #[cfg(windows)]
        let mut system=settings.data["windows_media"]==true;
        #[cfg(windows)]
        if ui.checkbox(&mut system,crate::tr("Windows media controls and Now Playing")).changed(){
            settings.data["windows_media"]=system.into();settings.changed=Some(Instant::now());
        }
        ui.separator();
        ui.strong(crate::tr("Playback"));
        let mut fade=settings.data["crossfade"]==true;
        let mut seconds=settings.data["fade_seconds"].as_f64().unwrap_or(5.);
        let mut preload=settings.data["preload"]!=false;
        let mut changed=ui.checkbox(&mut preload,crate::tr("Preload previous and next tracks")).changed();
        changed|=ui.checkbox(&mut fade,crate::tr("Crossfade audio")).changed();
        changed|=ui.add(Slider::new(&mut seconds,1.0..=15.0).step_by(0.5).suffix(" s").text(crate::tr("Crossfade duration"))).changed();
        if changed{
            settings.data["crossfade"]=fade.into();settings.data["fade_seconds"]=seconds.into();settings.data["preload"]=preload.into();
            settings.changed=Some(Instant::now());
        }
        backdrop::options(ui,settings,theme);
        fm.history_ui(ui);
        // Download folder
        ui.separator();
        ui.strong(crate::tr("Downloads"));
        let mut path = download::downloads_path();
        if path.is_empty() {
            path = download::Downloader::default_folder();
        }
        ui.horizontal(|ui| {
            ui.label(crate::tr("Download folder:"));
            let mut p = path.clone();
            let changed = ui.text_edit_singleline(&mut p).changed();
            if changed || path.is_empty() {
                let mut v = download::load_downloads();
                v["path"] = json!(p.clone());
                download::save_downloads(&v);
            }
        });
        if ui.button(crate::tr("Choose folder...")).clicked() {
            if let Some(p) = chooser::choose_dir() {
                let mut v = download::load_downloads();
                v["path"] = json!(p.clone());
                download::save_downloads(&v);
            }
        }
        ui.label(
            RichText::new(crate::tr("Requires yt-dlp.exe and ffmpeg.exe in PATH."))
                .weak()
                .size(11.),
        );

        // Settings font size
        ui.separator();
        ui.strong(crate::tr("Interface"));
        let mut size = settings.data["settings_font_size"]
            .as_u64()
            .unwrap_or(14)
            .clamp(10, 32);
        ui.horizontal(|ui| {
            ui.label(crate::tr("Settings text size"));
            let changed = ui.add(Slider::new(&mut size, 10..=32).suffix(" pt")).changed();
            let reset_size = ui.button(crate::tr("Default")).clicked();
            if changed || reset_size {
                settings.data["settings_font_size"] = json!(if reset_size { 14 } else { size });
                settings.changed = Some(Instant::now());
                _ctx.request_repaint();
            }
        });
    }
}
#[test]
fn editor_sections_render() {
    let mut p = Player::default();
    p.theme = theme::Theme::active();
    p.custom = true;
    let ctx = Context::default();
    for tab in 0..TABS.len() {
        p.editor.tab = tab;
        let _ = ctx.run(RawInput::default(), |ctx| p.customize(ctx));
    }
}

impl Editor {
    pub fn sync_stickers(&mut self, theme: &Value) {
        if self.draft.is_object() {
            self.draft["stickers"] = theme["stickers"].clone()
        }
    }
}
impl Editor {
    pub fn sync_quality(&mut self,panel:&Value){
        if self.draft.is_object(){for k in ["res_w","res_h"]{self.draft["video_panel"][k]=panel[k].clone();}}
    }
    pub fn sync_video(&mut self, theme: &Value) {
        if self.draft.is_object() {
            for field in ["dx", "dy", "w", "h", "visible"] {
                self.draft["video_panel"][field] = theme["video_panel"][field].clone()
            }
        }
    }
}

pub fn color_picker(ui: &mut Ui, s: &mut String) -> bool {
    let mut rgba = Color32::from_hex(s)
        .unwrap_or(Color32::WHITE)
        .to_srgba_unmultiplied();
    if ui.color_edit_button_srgba_unmultiplied(&mut rgba).changed()
        || ui
            .add(DragValue::new(&mut rgba[3]).prefix("Alpha ").range(0..=255))
            .changed()
    {
        let [r, g, b, a] = rgba;
        *s = format!("#{r:02x}{g:02x}{b:02x}{a:02x}");
        true
    } else {
        false
    }
}
fn portable(data: &Value, base: &std::path::Path) -> Value {
    fn resolve(v: &mut Value, base: &std::path::Path) {
        match v {
            Value::Array(a) => {
                for item in a {
                    resolve(item, base)
                }
            }
            Value::Object(o) => {
                for (k, val) in o {
                    if k.ends_with("path") && val.as_str().is_some_and(|s| !s.is_empty()) {
                        *val = json!(base.join(val.as_str().unwrap()))
                    } else {
                        resolve(val, base)
                    }
                }
            }
            _ => (),
        }
    }
    let mut out = json!({});
    for (_, keys) in TABS {
        for k in keys {
            if !data[*k].is_null() {
                out[*k] = data[*k].clone()
            }
        }
    }
    resolve(&mut out, base);
    out
}

#[test]
fn export_excludes_login() {
    let out = portable(
        &json!({"cuenta":{"token":"skip"},"fondo":{"imagen_path":"picture.gif"},"botones":{}}),
        std::path::Path::new("base"),
    );
    assert!(!out.to_string().contains("skip"));
    assert_eq!(
        out["fondo"]["imagen_path"],
        json!(PathBuf::from("base").join("picture.gif"))
    );
}

impl Editor {
    #[cfg(test)]
    pub fn video_tab(&mut self) {
        self.tab = TABS.iter().position(|(t, _)| *t == "Video").unwrap();
    }
}
