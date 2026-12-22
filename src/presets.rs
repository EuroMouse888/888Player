use super::*;
use serde_json::json;

pub struct Preset {
    pub name: &'static str,
    pub colors: [&'static str; 8],
    radius: u8,
    pub animation: &'static [u8],
}

pub static COLLECTION: &[Preset] = &[
    Preset {
        name: "Frutiger Aero",
        colors: [
            "#a8e8ff", "#f4ffff", "#d9f8ff", "#96e2f1", "#005d93", "#063859", "#22536b", "#217535",
        ],
        radius: 21,
        animation: include_bytes!("../assets/Aero.gif"),
    },
    Preset {
        name: "White",
        colors: [
            "#ffffff", "#f8f9fc", "#edf0f5", "#d9e3f5", "#214acf", "#151e2f", "#52617a", "#8034a2",
        ],
        radius: 9,
        animation: &[],
    },
    Preset {
        name: "Mirage",
        colors: [
            "#140d25", "#28162e", "#381c3c", "#682947", "#ff896f", "#fff2e9", "#e3b2cc", "#ff65a4",
        ],
        radius: 22,
        animation: include_bytes!("../assets/Mirage.gif"),
    },
    Preset {
        name: "Fjord",
        colors: [
            "#06121e", "#0c2130", "#123241", "#175262", "#62f5d2", "#edfffa", "#a0c9d3", "#78c4ff",
        ],
        radius: 10,
        animation: include_bytes!("../assets/Fjord.gif"),
    },
    Preset {
        name: "Orbit",
        colors: [
            "#0c0a1b", "#1d1935", "#2b2546", "#473875", "#c5a5ff", "#f8f6ff", "#beb7df", "#ffcc99",
        ],
        radius: 22,
        animation: include_bytes!("../assets/Orbit.gif"),
    },
    Preset {
        name: "Carbon",
        colors: [
            "#080a09", "#171b18", "#222721", "#38482d", "#c0fc43", "#f3f6eb", "#aebaa7", "#88d589",
        ],
        radius: 2,
        animation: &[],
    },
    Preset {
        name: "Merlot",
        colors: [
            "#170d13", "#401320", "#45212e", "#703047", "#ffbd87", "#fff2df", "#e4b7b0", "#ff7288",
        ],
        radius: 6,
        animation: &[],
    },
    Preset {
        name: "Blueprint",
        colors: [
            "#07112a", "#122e68", "#163471", "#244e9b", "#82dfff", "#f3faff", "#b0c9f1", "#ffdf6b",
        ],
        radius: 0,
        animation: &[],
    },
    Preset {
        name: "Matcha",
        colors: [
            "#101b19", "#253b2d", "#2b4035", "#405d46", "#d2e6a1", "#fff8e4", "#c0cdb7", "#ffb298",
        ],
        radius: 16,
        animation: &[],
    },
];

impl Preset {
    fn data(&self) -> Value {
        let [base, end, button, hover, accent, text, muted, highlight] = self.colors;
        let mut v: Value = serde_json::from_str(include_str!("default-theme.json")).unwrap();
        v["lista"]["vista_playlists"] = "grid".into();
        let animated = !self.animation.is_empty();
        v["fondo"]["color"] = base.into();
        v["fondo"]["color2"] = end.into();
        v["fondo"]["degradado_direccion"] = "horizontal".into();
        if matches!(self.name, "Frutiger Aero" | "White") {
            v["ventana"]["tema_base"] = "claro".into();
        }
        if self.name == "Frutiger Aero" {
            v["fondo"]["degradado_direccion"] = "vertical".into();
            v["botones"]["borde_ancho"] = 1.into();
        }
        if animated {
            v["fondo"]["modo"] = "imagen".into();
            v["fondo"]["imagen_path"] = "loop.gif".into();
        }
        for (k, c) in [
            ("color_lista", text),
            ("color_titulo", text),
            ("color_subtitulo", muted),
            ("color_acento", accent),
        ] {
            v["texto"][k] = c.into();
        }
        v["texto"]["fuente_tam_lista"] = json!(13);
        v["texto"]["fuente_tam_pequena"] = json!(10);
        v["botones"]["esquina_radio"] = self.radius.into();
        v["botones"]["borde_ancho"] = json!(if self.radius < 5 { 1 } else { 0 });
        for (k, c) in [
            ("color_fondo", button),
            ("color_texto", accent),
            ("borde_color", hover),
            ("color_hover", hover),
        ] {
            v["botones"][k] = c.into();
        }
        for (k, c) in [
            ("color_fondo", base),
            ("color_item_hover", button),
            ("color_item_activo", hover),
            ("playing_color", accent),
        ] {
            v["lista"][k] = c.into();
        }
        v["lista"]["altura_fila"] = json!(if self.radius < 5 { 50 } else { 58 });
        for (key, p) in v["fondos_paneles"].as_object_mut().unwrap() {
            p["color"] = if key == "lateral_playlists" {
                button
            } else {
                base
            }
            .into();
        }
        for p in v["fondos_botones"].as_object_mut().unwrap().values_mut() {
            p["color"] = button.into();
        }
        for widget in v["widgets"].as_object_mut().unwrap().values_mut() {
            for (key, value) in widget.as_object_mut().unwrap() {
                *value = match key.as_str() {
                    "fondo" => base,
                    "texto" | "activo_texto" => text,
                    "pulgar" | "cursor" => accent,
                    "pista" => button,
                    _ => hover,
                }
                .into();
            }
        }
        v["video_panel"]["bar_color"] = highlight.into();
        v["video_panel"]["title_color"] = base.into();
        v["video_panel"]["background"] = base.into();
        match self.name {
            "Orbit" => v["video_panel"]["bar_color"] = "#c5a5ff".into(),
            "Blueprint" => v["video_panel"]["bar_color"] = "#82dfff".into(),
            _ => (),
        }
        v
    }
}

pub fn install(root: &std::path::Path) -> std::io::Result<()> {
    for preset in COLLECTION {
        let dir = root.join(preset.name);
        if dir.join("theme.json").exists() {
            let path = dir.join("loop.gif");
            let previous = match preset.name {
                "Frutiger Aero" => Some((
                    12865795,
                    "8b76e88a459acfa12ec661454ac2a541840fea9e2d798e1be8b81f1876b452b8",
                )),
                "Mirage" => Some((
                    3095780,
                    "50b27cbd1875d33d3543ad974dc53932a53b744abdb6523a24939c45e10a99c5",
                )),
                "Orbit" => Some((
                    3029973,
                    "01125ec62caf7c76bff906e0659e2c5e614e08289724210ca538c55faaf23a07",
                )),
                _ => None,
            };
            if let Some((length, sha)) = previous {
                if path.metadata().is_ok_and(|m| m.len() == length) {
                    let bytes = std::fs::read(&path)?;
                    let hash = ring::digest::digest(&ring::digest::SHA256, &bytes);
                    if hash
                        .as_ref()
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect::<String>()
                        == sha
                    {
                        std::fs::write(&path, preset.animation)?;
                    }
                }
            }
            if preset.name == "Frutiger Aero" {
                let path = dir.join("theme.json");
                if let Ok(mut data) = serde_json::from_slice::<Value>(&std::fs::read(&path)?) {
                    if data["fondo"]["modo"] == "degradado" && data["fondo"]["color"] == "#a8e8ff" {
                        if !dir.join("loop.gif").exists() {
                            std::fs::write(dir.join("loop.gif"), preset.animation)?;
                        }
                        data["fondo"] = preset.data()["fondo"].clone();
                        std::fs::write(path, serde_json::to_vec_pretty(&data)?)?;
                    }
                }
                continue;
            }
            // Migrate only the original bundled animation, preserving user edits.
            let previous = match preset.name {
                "Fjord" => (
                    3254233,
                    "17aefdbe4a9b4d8c2caab8c08b0e57d763e8896807a5db1f8ee643f36000cd10",
                ),
                "Mirage"
                    if dir
                        .join("loop.gif")
                        .metadata()
                        .is_ok_and(|m| m.len() == 2703397) =>
                {
                    (
                        2703397,
                        "4400ef4fce7843fa9a8072ba1fd65b7186c0c348f74084fbe68e62d3dc7403a8",
                    )
                }
                "Mirage" => (
                    1245988,
                    "ee373b6676dcde817ca203957f49d0924fb392d730bb600591a8e7eabefb4667",
                ),
                "Orbit" => (
                    1443846,
                    "debb67c1b337ca493082005823eef1aa230995574c1acf95323f5f51fd662b9a",
                ),
                _ => continue,
            };
            let path = dir.join("loop.gif");
            if path.metadata().is_ok_and(|m| m.len() == previous.0) {
                let old = std::fs::read(&path)?;
                let digest = ring::digest::digest(&ring::digest::SHA256, &old);
                let hex: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
                if hex == previous.1 {
                    std::fs::write(path, preset.animation)?;
                }
            }
            continue;
        }
        std::fs::create_dir_all(&dir)?;
        if !preset.animation.is_empty() && !dir.join("loop.gif").exists() {
            std::fs::write(dir.join("loop.gif"), preset.animation)?;
        }
        std::fs::write(
            dir.join("theme.json"),
            serde_json::to_vec_pretty(&preset.data())?,
        )?;
    }
    Ok(())
}

#[test]
fn preset_installation() {
    let dir = std::env::temp_dir().join(format!("888-presets-{}", std::process::id()));
    install(&dir).unwrap();
    assert_eq!(
        COLLECTION
            .iter()
            .filter(|p| !p.animation.is_empty())
            .count(),
        4
    );
    for p in COLLECTION {
        let data = std::fs::read(dir.join(p.name).join("theme.json")).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&data).unwrap(), p.data());
        for c in p.colors {
            assert!(Color32::from_hex(c).is_ok());
        }
    }
}

// These loops share a fixed palette. Keep one byte per pixel in the cache
// and expand only the frame being queued for the renderer.
pub fn play_loop(
    bytes: &[u8],
    tx: &std::sync::mpsc::SyncSender<(std::sync::Arc<ColorImage>, Duration)>,
    target: &std::sync::atomic::AtomicU64,
) {
    let Ok(mut decoder) = gif::DecodeOptions::new().read_info(bytes) else {
        return;
    };
    let size = [decoder.width() as usize, decoder.height() as usize];
    let mut canvas = vec![0u8; size[0] * size[1]];
    let mut frames = Vec::new();
    let delay = Duration::from_nanos(1_000_000_000 / 30);
    let mut sampling = theme::Sampling::default();
    let mut send = |indices: &[u8], palette: &[Color32]| {
        sampling.configure(size, target.load(std::sync::atomic::Ordering::Relaxed));
        let image = sampling.image(|i| palette[indices[i] as usize]);
        tx.send((std::sync::Arc::new(image), delay))
            .is_ok()
    };
    let palette: Vec<_> = decoder
        .global_palette()
        .unwrap()
        .chunks_exact(3)
        .map(|p| Color32::from_rgb(p[0], p[1], p[2]))
        .collect();
    while let Ok(Some(frame)) = decoder.read_next_frame() {
        let w = frame.width as usize;
        for (y, row) in frame.buffer.chunks_exact(w).enumerate() {
            let start = (frame.top as usize + y) * size[0] + frame.left as usize;
            canvas[start..start + w].copy_from_slice(row);
        }
        if !send(&canvas, &palette) {
            return;
        }
        frames.push(canvas.clone());
    }
    while !frames.is_empty() {
        for frame in &frames {
            if !send(frame, &palette) {
                return;
            }
        }
    }
}

#[test]
fn smooth_loops() {
    for preset in COLLECTION.iter().filter(|p| !p.animation.is_empty()) {
        let (tx, rx) = std::sync::mpsc::sync_channel(2);
        let bytes = preset.animation;
        let worker = std::thread::spawn(move || play_loop(bytes, &tx, &Default::default()));
        let first = rx.recv().unwrap().0;
        assert_eq!(
            first.size,
            if preset.name == "Frutiger Aero" {
                [800, 500]
            } else {
                [512, 320]
            }
        );
        use ::image::AnimationDecoder;
        let reference = ::image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).unwrap();
        let mut count = 0;
        for (i, img) in reference.into_frames().enumerate() {
            let frame = if i == 0 {
                first.clone()
            } else {
                rx.recv().unwrap().0
            };
            let rgba = img.unwrap().into_buffer();
            assert!(frame
                .pixels
                .iter()
                .zip(rgba.pixels())
                .all(|(a, b)| a.to_array() == b.0));
            count += 1;
        }
        assert_eq!(count, 144);
        assert_eq!(rx.recv().unwrap().0, first);
        drop(rx);
        worker.join().unwrap();
    }
}

pub fn animated(name: &str) -> bool {
    COLLECTION
        .iter()
        .any(|p| p.name == name && !p.animation.is_empty())
}

#[test]
fn controls_follow_original_theme_type() {
    for p in COLLECTION {
        let theme = theme::Theme::from_data(p.name, p.data());
        assert_eq!(
            theme.motion(),
            matches!(p.name, "Mirage" | "Fjord" | "Orbit" | "Frutiger Aero")
        );
    }
    assert!(!theme::Theme::load("DefaultTheme").motion());
}

pub fn match_bars(name: &str, data: &mut Value) {
    let (old, accent, base, button) = match name {
        "Orbit" => ("#ffcc99", "#c5a5ff", "#0c0a1b", "#2b2546"),
        "Blueprint" => ("#ffdf6b", "#82dfff", "#07112a", "#163471"),
        _ => return,
    };
    if data["video_panel"]["bar_color"] == old {
        data["video_panel"]["bar_color"] = accent.into();
        data["video_panel"]["title_color"] = base.into();
    }
    if data["ventana"]["bar_color"] == "#342550" {
        data["ventana"]["bar_color"] = button.into();
    }
}
