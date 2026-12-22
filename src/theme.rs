use super::*;
use glass::Surface;
use ::image::AnimationDecoder;
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::{fs, io::BufReader};
#[cfg(any(target_os="linux",feature="distribution"))]
pub fn root()->PathBuf {settings::location("")}
#[cfg(all(windows,not(feature="distribution")))]
pub fn root() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    exe.ancestors()
        .find(|p| p.join("config/active_theme.txt").is_file())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".."))
}
pub struct Art {
    target: Arc<AtomicU64>,
    measured: Option<(f64, u32, u32)>,
    frames: Receiver<(Arc<ColorImage>, Duration)>,
    next: Instant,
    texture: Option<TextureHandle>,
    rect: Option<Rect>,
    pending: bool,
    native: sticker::Sticker,
}
#[derive(Default)]
pub(super) struct Sampling {
    source: [usize; 2],
    size: [usize; 2],
    columns: Vec<usize>,
}
impl Sampling {
    pub(super) fn configure(&mut self, source: [usize; 2], target: u64) {
        let size = if target == 0 { source } else {
            [source[0].min((target >> 32) as usize).max(1),
             source[1].min(target as u32 as usize).max(1)]
        };
        if self.size == size && self.source == source { return; }
        self.size = size;
        self.source = source;
        self.columns = (0..size[0]).map(|x| (2*x+1)*source[0]/(2*size[0])).collect();
    }
    pub(super) fn image(&self, pixel: impl Fn(usize) -> Color32) -> ColorImage {
        let [w,h] = self.size;
        let mut pixels = Vec::with_capacity(w*h);
        for y in 0..h {
            let row = ((2*y+1)*self.source[1]/(2*h))*self.source[0];
            pixels.extend(self.columns.iter().map(|&x| pixel(row+x)));
        }
        ColorImage { size: self.size, pixels }
    }
}
#[test]
fn animated_texture_resizes_during_playback() {
    let path = std::env::temp_dir().join(format!("888-resize-{}.gif", std::process::id()));
    {
        let mut enc = gif::Encoder::new(fs::File::create(&path).unwrap(), 800, 450,
            &[0,0,0, 10,20,30]).unwrap();
        for i in [0,1] {
            enc.write_frame(&gif::Frame {width:800,height:450,delay:4,
                buffer:vec![i;800*450].into(),..Default::default()}).unwrap();
        }
    }
    let mut art = Art::load(path.clone(), None);
    let ctx = Context::default();
    for [w,h] in [[400,225],[800,450],[320,180]] {
        let rect = Rect::from_min_size(Pos2::ZERO,vec2(w as f32,h as f32));
        for _ in 0..30 {
            let _ = ctx.run(RawInput::default(), |ctx| art.fit(ctx,rect));
            let (im, _) = art.frames.recv_timeout(Duration::from_secs(3)).unwrap();
            if im.size == [w,h] { break; }
        }
        assert_eq!(art.frames.recv_timeout(Duration::from_secs(3)).unwrap().0.size,[w,h]);
    }
    drop(art);
    let _ = fs::remove_file(path);
}
#[test]
fn gif_sampling_follows_window() {
    let mut s = Sampling::default();
    s.configure([1920,1080], (747u64<<32)|420);
    let small = s.image(|i| {assert!(i < 1920*1080); Color32::WHITE});
    assert_eq!(small.size, [747,420]);
    assert_eq!(small.pixels.len(), 747*420);
    s.configure([1920,1080], (3840u64<<32)|2160);
    assert_eq!(s.size, [1920,1080]);
}
impl Art {
    fn load(path: PathBuf, rect: Option<Rect>) -> Self {
        let (tx, frames) = sync_channel(1);
        let target = Arc::new(AtomicU64::new(0));
        let display = target.clone();
        std::thread::spawn(move || {
            let send = |img: ::image::RgbaImage, delay| {
                tx.send((
                    Arc::new(ColorImage::from_rgba_unmultiplied(
                        [img.width() as usize, img.height() as usize],
                        img.as_raw(),
                    )),
                    delay,
                ))
                .is_ok()
            };
            if path.extension().is_some_and(|e| {
                matches!(
                    e.to_string_lossy().to_ascii_lowercase().as_str(),
                    "mp4" | "webm" | "mkv" | "mov" | "avi"
                )
            }) {
                use std::io::Read;
                let Ok(mut child) = cmd("ffmpeg")
                    .args([
                        "-nostdin",
                        "-loglevel",
                        "error",
                        "-hwaccel",
                        "auto",
                        "-threads",
                        "2",
                        "-stream_loop",
                        "-1",
                        "-i",
                    ])
                    .arg(path)
                    .args([
                        "-an",
                        "-vf",
                        "fps=24,scale=960:540",
                        "-pix_fmt",
                        "rgba",
                        "-f",
                        "rawvideo",
                        "pipe:1",
                    ])
                    .stdout(std::process::Stdio::piped())
                    .spawn()
                else {
                    return;
                };
                let mut out = child.stdout.take().unwrap();
                let mut buf = vec![0; 960 * 540 * 4];
                while out.read_exact(&mut buf).is_ok() {
                    if tx
                        .send((
                            Arc::new(ColorImage::from_rgba_unmultiplied([960, 540], &buf)),
                            Duration::from_secs_f32(1. / 24.),
                        ))
                        .is_err()
                    {
                        break;
                    }
                }
                let _ = child.kill();
                let _ = child.wait();
                return;
            }
            if path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("gif"))
            {
                if path.file_name().is_some_and(|n| n == "loop.gif") {
                    if let Ok(bytes) = fs::read(&path) {
                        if let Some(p) = presets::COLLECTION.iter().find(|p| !p.animation.is_empty() && p.animation == bytes) {
                            presets::play_loop(p.animation, &tx, &display);
                            return;
                        }
                    }
                }
                // Cache short loops, but keep large animations streaming.
                let limit = if rect.is_some() {
                    4 * 1024 * 1024
                } else {
                    16 * 1024 * 1024
                };
                let mut sampling = Sampling::default();
                loop {
                    let mut cache = Vec::new();
                    let mut budget = limit;
                    let initial = display.load(Relaxed);
                    let Ok(file) = fs::File::open(&path) else {
                        return;
                    };
                    let Ok(gif) = ::image::codecs::gif::GifDecoder::new(BufReader::new(file))
                    else {
                        return;
                    };
                    let mut count = 0;
                    for frame in gif.into_frames() {
                        let Ok(f) = frame else { return };
                        let (n, d) = f.delay().numer_denom_ms();
                        let rgba = f.into_buffer();
                        let source = [rgba.width() as usize, rgba.height() as usize];
                        sampling.configure(source, display.load(Relaxed));
                        let image = if sampling.size == source {
                            ColorImage::from_rgba_unmultiplied(source, rgba.as_raw())
                        } else {
                            let bytes = rgba.as_raw();
                            sampling.image(|i| {
                                let p = &bytes[i*4..i*4+4];
                                Color32::from_rgba_unmultiplied(p[0],p[1],p[2],p[3])
                            })
                        };
                        let bytes = image.pixels.len()*4;
                        let entry = (
                            Arc::new(image),
                            Duration::from_millis((n / d).max(20) as u64),
                        );
                        if budget >= bytes && initial == display.load(Relaxed) {
                            budget -= bytes;
                            cache.push(entry.clone())
                        } else if budget != 0 || !cache.is_empty() {
                            budget = 0;
                            cache = Vec::new();
                        }
                        if tx.send(entry).is_err() {
                            return;
                        }
                        count += 1;
                    }
                    if count >= 2 && cache.len() == count {
                        'cached: loop {
                            for entry in &cache {
                                if display.load(Relaxed) != initial { break 'cached; }
                                if tx.send(entry.clone()).is_err() {
                                    return;
                                }
                            }
                        }
                    }
                    if count < 2 {
                        return;
                    }
                }
            } else if let Ok(img) = ::image::open(path) {
                send(img.into_rgba8(), Duration::ZERO);
            }
        });
        Self {
            target,
            measured: None,
            frames,
            next: Instant::now(),
            texture: None,
            rect,
            pending: true,
            native: Default::default(),
        }
    }
    fn fit(&mut self, ctx: &Context, rect: Rect) {
        if rect.is_positive() && rect.is_finite() {
            let px = rect.size() * ctx.pixels_per_point();
            let w = px.x.ceil().max(1.) as u32;
            let h = px.y.ceil().max(1.) as u32;
            // Controls may share one GIF. Publish the largest use of the last frame.
            let now = ctx.input(|i| i.time);
            if let Some((time, width, height)) = self.measured {
                if time == now {
                    self.measured = Some((now, width.max(w), height.max(h)));
                    return;
                }
                self.target.store(((width as u64)<<32) | height as u64, Relaxed);
            } else {
                self.target.store(((w as u64)<<32) | h as u64, Relaxed);
            }
            self.measured = Some((now, w, h));
        }
    }
    fn draw(&mut self, ctx: &Context, region: Option<Rect>) {
        if let Some(rect) = region { self.fit(ctx, rect); }
        // Batch layers with nearly identical deadlines into one window repaint.
        if self.pending && Instant::now() + Duration::from_millis(3) >= self.next {
            match self.frames.try_recv() {
                Ok((img, delay)) => {
                    if let Some(t) = &mut self.texture {
                        t.set(ImageData::Color(img), TextureOptions::LINEAR)
                    } else {
                        self.texture = Some(ctx.load_texture(
                            "art",
                            ImageData::Color(img),
                            TextureOptions::LINEAR,
                        ))
                    }
                    let now = Instant::now();
                    let due = self.next + delay;
                    self.next = if due <= now { now + delay } else { due };
                    self.pending = !delay.is_zero();
                }
                Err(TryRecvError::Disconnected) => self.pending = false,
                Err(TryRecvError::Empty) => self.pending = true,
            }
        }
        if region != Some(Rect::NOTHING) {
            if let Some(t) = &self.texture {
                let layer = if self.rect.is_some() {
                    Order::Foreground
                } else {
                    Order::Background
                };
                ctx.layer_painter(if layer == Order::Background {
                    LayerId::background()
                } else {
                    LayerId::new(layer, Id::new("art"))
                })
                .image(
                    t.id(),
                    region.or(self.rect).unwrap_or(ctx.screen_rect()),
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
            }
        }
        if self.pending {
            animation_repaint(ctx,
                self.next
                    .saturating_duration_since(Instant::now())
                    .max(Duration::from_millis(10)),
            )
        }
    }
}
struct Movie {
    frames: Receiver<Vec<u8>>,
    recycle: SyncSender<Vec<u8>>,
    pixels: Option<Arc<Vec<u8>>>,
    next: Instant,
}
impl Movie {
    fn open(path: PathBuf) -> Self {
        let (tx,frames) = sync_channel(1);
        let (recycle,free) = sync_channel(1);
        std::thread::spawn(move || {
            use std::io::Read;
            let Ok(mut child) = cmd("ffmpeg")
                .args(["-nostdin","-loglevel","error","-hwaccel","auto","-threads","2",
                    "-filter_threads","2","-stream_loop","-1","-i"])
                .arg(path)
                .args(["-an","-sn","-vf","fps=24,scale=960:540:out_range=tv:out_color_matrix=bt601",
                    "-pix_fmt","nv12","-threads","1","-f","rawvideo","pipe:1"])
                .stdout(std::process::Stdio::piped()).spawn() else { return };
            let mut pipe = child.stdout.take().unwrap();
            loop {
                let mut buf = free.try_recv().unwrap_or_else(|_| vec![0;960*540*3/2]);
                if pipe.read_exact(&mut buf).is_err() || tx.send(buf).is_err() { break; }
            }
            let _ = child.kill();
            let _ = child.wait();
        });
        Self {frames,recycle,pixels:None,next:Instant::now()}
    }
    fn paint(&mut self,ctx:&Context,canvas:Rect)->bool {
        let now=Instant::now();
        let interval=Duration::from_secs_f32(1./24.);
        if now+Duration::from_millis(3)>=self.next {
            match self.frames.try_recv() {
                Ok(buf)=>{
                    if let Some(old)=self.pixels.replace(Arc::new(buf)).and_then(Arc::into_inner) {
                        let _=self.recycle.try_send(old);
                    }
                    self.next+=interval;
                    if self.next<=now {self.next=now+interval;}
                }
                Err(TryRecvError::Disconnected)=>return false,
                Err(TryRecvError::Empty)=>(),
            }
        }
        if let Some(frame)=&self.pixels {
            gpu::paint(&ctx.layer_painter(LayerId::background()),canvas,0,[960,540],frame.clone());
        }
        animation_repaint(ctx,self.next.saturating_duration_since(now).max(Duration::from_millis(10)));
        true
    }
}
#[derive(Default)]
pub struct Theme {
    pub(super) movie_path: Option<PathBuf>,
    movie: Option<Movie>,
    pub art_visible: bool,
    pub data: Value,
    pub name: String,
    art: Vec<Art>,
    layers: std::collections::HashMap<String, Art>,
    pub stickers: bool,
    pub opacity: u8,
    pub row: f32,
    pub icon: Option<std::sync::Arc<IconData>>,
    pub(crate) glass: std::cell::OnceCell<glass::Glass>,
    shape: std::cell::RefCell<Option<Art>>,
    icon_texture: std::cell::RefCell<Option<TextureHandle>>,
}
impl Theme {
    #[cfg(any(target_os="linux",feature="distribution"))]
    pub fn active()->Self{Self::load("DefaultTheme")}
    #[cfg(all(windows,not(feature="distribution")))]
    pub fn active() -> Self {
        Self::load(
            fs::read_to_string(root().join("config/active_theme.txt"))
                .unwrap_or_default()
                .trim(),
        )
    }
    pub fn load(name: &str) -> Self {
        let data=read_data(name);
        let mut theme=Self::from_data(name, data);
        theme.data["lista"]["vista_playlists"]="grid".into();
        theme
    }
    pub fn from_data(name: &str, mut data: Value) -> Self {
        if !data.is_object() {
            data = json!({})
        }
        for field in [
            "fondos_botones",
            "fondos_paneles",
            "fondos_secciones",
            "video_panel",
            "ventana",
            "lista",
            "texto",
            "botones",
            "fondo",
        ] {
            if !data[field].is_object() {
                data[field] = json!({})
            }
        }
        for (group, keys) in [
            (
                "fondos_paneles",
                &[
                    "barra_superior",
                    "reproductor",
                    "lateral",
                    "lateral_playlists",
                    "progreso",
                    "volumen",
                ][..],
            ),
            (
                "fondos_botones",
                &[
                    "inicio",
                    "explorar",
                    "cola",
                    "buscar",
                    "favoritas",
                    "playlists",
                ][..],
            ),
            (
                "fondos_secciones",
                &[
                    "inicio",
                    "explorar",
                    "cola",
                    "buscar",
                    "favoritas",
                    "playlists",
                    "playlist_tracks",
                ][..],
            ),
        ] {
            for k in keys {
                let obj = &mut data[group][*k];
                if !obj.is_object() {
                    *obj = json!({})
                }
                for (field, value) in [
                    ("modo", "heredar"),
                    ("imagen_path", ""),
                    ("video_path", ""),
                    ("color", "#222222"),
                    ("color2", "#eeeeee"),
                    ("degradado_direccion", "vertical"),
                ] {
                    if obj[field].is_null() {
                        obj[field] = value.into()
                    }
                }
            }
        }
        presets::match_bars(name,&mut data);
        let playing = data["texto"]["color_lista"]
            .as_str()
            .unwrap_or("#ffffff")
            .to_owned();
        // Fill missing title-bar fields without replacing saved overrides.
        for (key,section,color) in [
            ("bar_color","botones","color_fondo"),("title_color","texto","color_titulo"),
            ("minimize_color","texto","color_lista"),("maximize_color","texto","color_lista"),
            ("close_color","texto","color_acento"),("fullscreen_color","texto","color_lista")
        ] {
            if data["ventana"][key].is_null() && data[section][color].is_string() {
                data["ventana"][key]=data[section][color].clone();
            }
        }
        for (g, k, v) in [
            ("lista", "color_item_activo", json!("#245380")),
            ("lista", "playing_color", json!(playing)),
            ("lista", "playlist_button_size", json!(14)),
            ("lista", "playlist_button_height", json!(30)),
            ("lista", "playlist_button_padding", json!(10)),
            ("ventana", "minimize_color", json!("#ffffff")),
            ("ventana", "maximize_color", json!("#ffffff")),
            ("ventana", "fullscreen_color", json!("#ffffff")),
            ("ventana", "close_color", json!("#ffffff")),
            ("botones", "forma_custom_path", json!("")),
            ("botones", "forma", json!("redondo")),
            ("botones", "volume_step", json!(1)),
            ("botones", "text_only", json!(false)),
            ("ventana", "custom_bar", json!(true)),
            ("ventana", "icon_path", json!("")),
            ("ventana", "bar_color", json!("#342550")),
            ("ventana", "title_color", json!("#ffffff")),
            ("lista", "vista_playlists", json!("grid")),
            ("fondo", "animated_controls", json!(presets::animated(name))),
            ("fondo", "video_path", json!("")),
            ("fondo", "imagen_path", json!("")),
        ] {
            if data[g][k].is_null() {
                data[g][k] = v
            }
        }
        for k in ["left", "right", "top", "bottom"] {
            let k = format!("inset_{k}");
            if data["fondo"][&k].is_null() {
                data["fondo"][&k] = 0.into()
            }
        }
        for k in [
            "menu",
            "player",
            "search",
            "window",
            "video",
            "collections",
            "duration",
            "volume",
            "playlist_header",
            "library",
            "controls",
            "times",
        ] {
            let k = format!("font_{k}");
            if data["texto"][&k].is_null() {
                data["texto"][&k] = 14.into()
            }
        }

        let dir = root().join("themes").join(name);
        let mut art = vec![];
        let mut movie_path = None;
        if let Some(path) = data["fondo"][if data["fondo"]["modo"] == "video" {
            "video_path"
        } else {
            "imagen_path"
        }]
        .as_str()
        .filter(|s| {
            !s.is_empty() && (data["fondo"]["modo"] == "imagen" || data["fondo"]["modo"] == "video")
        }) {
            let file=dir.join(path);
            if file.extension().is_some_and(|s|s.eq_ignore_ascii_case("mp4")) {
                movie_path=Some(file);
            } else {
                art.push(Art::load(file, None))
            }
        }
        for s in data["stickers"].as_array().into_iter().flatten() {
            let v = |k: &str| s[k].as_f64().unwrap_or_default() as f32;
            if let Some(path) = s["path"].as_str() {
                art.push(Art::load(
                    dir.join(path),
                    Some(Rect::from_min_size(
                        pos2(v("dx"), v("dy")),
                        vec2(v("w"), v("h")),
                    )),
                ))
            }
        }
        Self {
            name: name.into(),
            glass: Default::default(),
            shape: Default::default(),
            icon_texture: Default::default(),
            icon: data["ventana"]["icon_path"]
                .as_str()
                .filter(|s| !s.is_empty())
                .and_then(|p| ::image::open(dir.join(p)).ok())
                .or_else(|| {
                    ::image::load_from_memory(include_bytes!("../assets/icons/app.png")).ok()
                })
                .map(|img| {
                    let img = img.thumbnail(256, 256).into_rgba8();
                    std::sync::Arc::new(IconData {
                        width: img.width(),
                        height: img.height(),
                        rgba: img.into_raw(),
                    })
                }),
            stickers: true,
            opacity: ((1. - data["lista"]["transparencia"].as_f64().unwrap_or(0.)) * 255.) as u8,
            row: data["lista"]["altura_fila"]
                .as_f64()
                .unwrap_or(56.)
                .clamp(40., 1100.) as f32,
            data,
            art,
            movie_path,
            movie:None,
            layers: Default::default(),
            art_visible: false,
        }
    }
    pub fn color(&self, a: &str, b: &str, default: Color32) -> Color32 {
        self.data[a][b]
            .as_str()
            .and_then(|s| Color32::from_hex(s).ok())
            .unwrap_or(default)
    }
    pub fn paint(&mut self, ctx: &Context) {
        self.paint_window(ctx, false);
    }
    pub fn paint_window(&mut self, ctx: &Context, covered: bool) {
        let c = self.color("fondo", "color", Color32::from_gray(24));
        if !covered {
            self.paint_background(ctx, c);
        }
        self.apply_style(ctx, c);
    }
    fn paint_background(&mut self, ctx: &Context, c: Color32) {
        ctx.layer_painter(LayerId::background())
            .rect_filled(ctx.screen_rect(), 0., c);
        let f = &self.data["fondo"];
        if f["modo"] == "degradado" {
            let end = self.color("fondo", "color2", c);
            let area = ctx.screen_rect();
            let horizontal = f["degradado_direccion"] == "horizontal";
            let mut mesh = Mesh::default();
            for (p, col) in [
                (area.left_top(), c),
                (area.right_top(), if horizontal { end } else { c }),
                (area.right_bottom(), end),
                (area.left_bottom(), if horizontal { c } else { end }),
            ] {
                mesh.colored_vertex(p, col)
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            ctx.layer_painter(LayerId::background()).add(mesh);
        }
        let area = ctx.screen_rect();

        let inset = |k| self.num("fondo", k, 0.).clamp(0., 49.) / 100.;
        let canvas = Rect::from_min_max(
            area.min + area.size() * vec2(inset("inset_left"), inset("inset_top")),
            area.max - area.size() * vec2(inset("inset_right"), inset("inset_bottom")),
        );
        if let Some(path)=&self.movie_path {
            if !gpu::available() || !self.movie.get_or_insert_with(||Movie::open(path.clone())).paint(ctx,canvas) {
                self.movie=None;
                self.art.push(Art::load(self.movie_path.take().unwrap(),None));
            }
        }
        for art in &mut self.art {
            if art.rect.is_none() {
                art.draw(ctx, Some(canvas))
            }
        }
    }
    fn apply_style(&self, ctx: &Context, c: Color32) {
        let text = self.color("texto", "color_lista", Color32::WHITE);
        let bg = self.color("botones", "color_fondo", c);
        let button_hover = self.color("botones", "color_hover", bg);
        let line = self.color("botones", "borde_color", bg);
        let radius = match self.data["botones"]["forma"].as_str() {
            Some("cuadrado") => 0.,
            Some("circulo") => 40.,
            _ => self.num("botones", "esquina_radio", 5.).min(40.),
        };
        let border = Stroke::new(self.num("botones", "borde_ancho", 1.).min(6.), line);
        let title = self.num("texto", "fuente_tam_titulo", 13.).clamp(8., 40.) * 1.35;
        let spacing = self.num("botones", "espaciado", 6.).min(24.);
        let width = self.data["widgets"]["scrollbar"]["ancho"]
            .as_str()
            .and_then(|s| s.parse::<f32>().ok())
            .unwrap_or(12.)
            .clamp(4., 40.);
        let active = self.color("lista", "color_item_activo", Color32::DARK_BLUE);
        let hover = self.color("lista", "color_item_hover", Color32::DARK_GRAY);
        ctx.style_mut(|s| {
            let v = &mut s.visuals;
            let dark = self.data["ventana"]["tema_base"] != "claro";
            if v.dark_mode != dark { *v = if dark {Visuals::dark()} else {Visuals::light()}; }
            v.panel_fill = c.gamma_multiply(self.opacity as f32 / 255.);
            v.override_text_color = Some(text);
            v.selection.bg_fill = active;
            v.widgets.hovered.weak_bg_fill = hover;
            v.widgets.inactive.weak_bg_fill = bg;
            v.widgets.hovered.weak_bg_fill = button_hover;
            for state in [
                &mut v.widgets.inactive,
                &mut v.widgets.hovered,
                &mut v.widgets.active,
            ] {
                state.rounding = Rounding::same(radius);
                state.bg_stroke = border;
                if self.data["botones"]["text_only"] == true
                    || self.data["botones"]["forma"] == "none"
                {
                    state.weak_bg_fill = Color32::TRANSPARENT;
                    state.bg_stroke = Stroke::NONE
                }
            }
            v.hyperlink_color = self.color("texto", "color_acento", text);
            s.spacing.item_spacing.x = spacing;
            s.spacing.scroll.bar_width = width;
            s.text_styles
                .insert(TextStyle::Heading, FontId::proportional(title));
            s.spacing.button_padding = vec2(9., 6.);
        });
    }
}
impl Theme {
    pub fn num(&self, a: &str, b: &str, default: f32) -> f32 {
        self.data[a][b].as_f64().unwrap_or(default as f64) as f32
    }
    pub fn window(&self, ctx: &Context, resize: bool) {
        let v = &self.data["ventana"];
        ctx.send_viewport_cmd(ViewportCommand::Decorations(v["custom_bar"] == false));
        ctx.send_viewport_cmd(ViewportCommand::Icon(self.icon.clone()));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(
            if v["siempre_encima"] == true {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            },
        ));
        if resize {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(
                self.num("ventana", "ancho", 1000.).clamp(480., 8192.),
                self.num("ventana", "alto", 650.).clamp(320., 8192.),
            )))
        }
        let mut fonts = FontDefinitions::default();
        if let Some(path) = self.data["texto"]["fuente_custom_path"]
            .as_str()
            .filter(|s| !s.is_empty())
        {
            let path = root().join("themes").join(&self.name).join(path);
            if let Ok(bytes) = fs::read(path) {
                if bytes.starts_with(&[0, 1, 0, 0]) || bytes.starts_with(b"OTTO") {
                    fonts
                        .font_data
                        .insert("user".into(), FontData::from_owned(bytes));
                    fonts
                        .families
                        .get_mut(&FontFamily::Proportional)
                        .unwrap()
                        .insert(0, "user".into());
                }
            }
        }
        #[cfg(windows)]
        if !fonts.font_data.contains_key("user") {
            let face = match self.name.as_str() {
                "Frutiger Aero" => "trebuc.ttf",
                "White" => "segoeui.ttf",
                "Mirage" => "georgia.ttf",
                "Fjord" => "calibri.ttf",
                "Orbit" => "bahnschrift.ttf",
                "Carbon" => "arialbd.ttf",
                "Merlot" => "pala.ttf",
                "Blueprint" => "consola.ttf",
                "Matcha" => "candara.ttf",
                "DefaultTheme" | "Obsidan" => "seguisb.ttf",
                _ => "",
            };
            let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(||r"C:\Windows".into())).join("Fonts");
            if let Ok(bytes) = fs::read(dir.join(face)) {
                fonts.font_data.insert("preset".into(),FontData::from_owned(bytes));
                fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0,"preset".into());
            }
        }
        desktop::font_fallbacks(&mut fonts);
        ctx.set_fonts(fonts)
    }
    pub fn control(&self, ui: &mut Ui, key: &str, label: &str) -> Response {
        let label = crate::tr(label);
        let icon = self.data["iconos"][key]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(label);
        let size = self.num("botones", "tamano", 36.).clamp(24., 90.);
        let loop_button = key.starts_with("loop_");
        let (rect, r) = ui.allocate_exact_size(
            vec2(size,size),
            Sense::click(),
        );
        let b = &self.data["botones"];
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        if b["text_only"] != true && b["forma"] != "none" {
            let drawn = self.custom_image(ui, rect, &r);
            if !drawn {
                let style = ui.style().interact(&r);
                painter.rect(
                    rect.shrink(1.),
                    style.rounding,
                    style.weak_bg_fill,
                    style.bg_stroke,
                );
            }
        }
        if matches!(key, "like_on" | "like_off" | "video_on" | "video_off" | "fade_on" | "fade_off") {
            let ink = self.color("botones", "color_texto", ui.visuals().text_color());
            let line = Stroke::new((size * 0.044).max(1.2), ink);
            let p = |x: f32, y: f32| rect.center() + vec2(x,y) * (size / 36.);
            if key.starts_with("like_") {
                let points: Vec<Pos2> = (0..=48).map(|i| {
                    let t = i as f32 * std::f32::consts::TAU / 48.;
                    p(10. * t.sin().powi(3), -1.5 - 0.62 * (13.*t.cos() - 5.*(2.*t).cos()
                        - 2.*(3.*t).cos() - (4.*t).cos()))
                }).collect();
                if key == "like_on" {
                    let red = Color32::from_rgb(240, 65, 92);
                    for pair in points.windows(2) {
                        painter.add(Shape::convex_polygon(vec![rect.center(), pair[0], pair[1]], red, Stroke::NONE));
                    }
                    painter.add(Shape::closed_line(points, Stroke::new(line.width, red)));
                } else {
                    painter.add(Shape::closed_line(points, line));
                }
            } else {
                if key.starts_with("video_") {
                    painter.rect_stroke(Rect::from_min_max(p(-10.,-7.),p(10.,7.)),2.,line);
                    painter.add(Shape::convex_polygon(vec![p(-2.,-4.),p(4.,0.),p(-2.,4.)],ink,Stroke::NONE));
                } else {
                    for side in [-1.,1.] {
                        painter.add(Shape::line(vec![p(-10.,6.*side),p(-6.,6.*side),
                            p(6.,-6.*side),p(10.,-6.*side)], line));
                        painter.add(Shape::line(vec![p(7.,-6.*side-3.),p(10.,-6.*side),p(7.,-6.*side+3.)],line));
                    }
                }
                if key.ends_with("_on") {
                    painter.line_segment([p(-5.,11.),p(5.,11.)],Stroke::new(2.5_f32,ink));
                }
            }
            return r.on_hover_text(label);
        }
        if matches!(key, "art_on" | "art_off") {
            let ink = self.color("botones", "color_texto", ui.visuals().text_color());
            let bounds = Rect::from_center_size(rect.center(), vec2(size * 0.53, size * 0.40));
            let point = |x: f32, y: f32| bounds.min + bounds.size() * vec2(x,y);
            let line = Stroke::new((size * 0.044).max(1.2), ink);
            painter.rect_stroke(bounds, 2., line);
            painter.circle_filled(point(0.73,0.28), size * 0.045, ink);
            painter.add(Shape::line(vec![point(0.04,0.82),point(0.36,0.36),point(0.6,0.70),
                point(0.74,0.55),point(0.96,0.82)],line));
            if key == "art_on" {
                painter.line_segment([point(0.25,1.30),point(0.75,1.30)],Stroke::new(2.5_f32,ink));
            }
            return r.on_hover_text(label);
        }
        let text = icon;
        let mut font = FontId::proportional(if loop_button {
            self.num("texto", "font_controls", 14.)
        } else {
            self.num("iconos", "tamano_fuente_icono", 15.)
                .clamp(8., size)
        });
        let w = painter
            .layout_no_wrap(text.into(), font.clone(), Color32::WHITE)
            .size()
            .x;
        font.size *= ((rect.width() - 4.) / w.max(1.)).min(1.);
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            font,
            self.color("botones", "color_texto", ui.visuals().text_color()),
        );
        r.on_hover_text(label)
    }
    pub fn widget(&self, k: &str, f: &str, default: Color32) -> Color32 {
        self.data["widgets"][k][f]
            .as_str()
            .and_then(|s| Color32::from_hex(s).ok())
            .unwrap_or(default)
    }
    pub fn panel_frame(&self, ctx: &Context, key: &str) -> Frame {

        let mut frame = Frame::none().fill(ctx.style().visuals.panel_fill);
        if self.data["fondos_paneles"][key]["modo"] != "heredar" {
            frame.fill = Color32::TRANSPARENT;
        } else if self.data["fondo"]["modo"] == "imagen" {
            let c = self.color("fondo", "color", Color32::BLACK);
            let alpha = (self.num("fondo", "overlay_opacidad", 0.55).clamp(0., 1.) * 255.) as u8;
            frame.fill = c.gamma_multiply(alpha as f32 / 255.);
        }
        frame
    }
    pub fn layer(&mut self, ui: &Ui, group: &str, k: &str, rect: Rect) {
        if self.art_visible && group == "fondos_secciones" { return; }
        let v = &self.data[group][k];
        let color = |key: &str| {
            v[key]
                .as_str()
                .and_then(|s| Color32::from_hex(s).ok())
                .unwrap_or_default()
        };
        match v["modo"].as_str() {
            Some("imagen" | "video") => {
                if let Some(path) = v[if v["modo"] == "video" {
                    "video_path"
                } else {
                    "imagen_path"
                }]
                .as_str()
                .filter(|s| !s.is_empty())
                {
                    let entry = self.layers.entry(path.to_owned()).or_insert_with(|| {
                        Art::load(root().join("themes").join(&self.name).join(path), None)
                    });
                    entry.fit(ui.ctx(), rect);
                    entry.draw(ui.ctx(), Some(Rect::NOTHING));
                    if let Some(t) = &entry.texture {
                        ui.painter().image(
                            t.id(),
                            rect,
                            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                            Color32::WHITE,
                        );
                    }
                }
            }
            Some("color") => {
                ui.painter().rect_filled(rect, 0., color("color"));
            }
            Some("degradado") => {
                let mut m = Mesh::default();
                for (p, k) in [
                    (rect.left_top(), "color"),
                    (
                        rect.right_top(),
                        if v["degradado_direccion"] == "horizontal" {
                            "color2"
                        } else {
                            "color"
                        },
                    ),
                    (rect.right_bottom(), "color2"),
                    (
                        rect.left_bottom(),
                        if v["degradado_direccion"] == "horizontal" {
                            "color"
                        } else {
                            "color2"
                        },
                    ),
                ] {
                    m.colored_vertex(p, color(k))
                }
                m.add_triangle(0, 1, 2);
                m.add_triangle(0, 2, 3);
                ui.painter().add(m);
            }
            _ => (),
        }
        let surface=match (group,k) {
            ("fondos_botones",_)=>Surface::Button,
            ("fondos_secciones",_)=>Surface::Section,
            (_, "lateral"|"lateral_playlists")=>Surface::Side,
            _=>Surface::Bar,
        };
        if !(group=="fondos_botones" && v["modo"]=="heredar") { self.shine(ui,rect,surface); }
    }
    pub fn slider_style(&self, ui: &mut Ui, key: &str) {
        let visuals = ui.visuals_mut();
        let track = self.widget(key, "pista", visuals.widgets.inactive.bg_fill);
        let thumb = self.widget(key, "pulgar", visuals.widgets.active.bg_fill);
        visuals.widgets.inactive.bg_fill = track;
        visuals.widgets.active.bg_fill = thumb;
        visuals.selection.bg_fill = thumb;
        visuals.slider_trailing_fill = true;
    }
    pub fn action_button(&self, ui: &mut Ui, label: &str) -> Response {
        let b = &self.data["botones"];
        if (b["forma"] != "custom" && !self.motion()) || b["text_only"] == true || b["forma"]=="none" || b["usar_formas"] == false {
            return ui.button(label);
        }
        let font = TextStyle::Button.resolve(ui.style());
        let color = self.color("botones", "color_texto", ui.visuals().text_color());
        let text = ui.painter().layout_no_wrap(label.into(), font, color);
        let size = (text.size() + vec2(20., 12.)).max(vec2(32., 28.));
        let (rect, r) = ui.allocate_exact_size(size, Sense::click());
        if !self.custom_image(ui, rect, &r) {
            let style = ui.style().interact(&r);
            ui.painter()
                .rect(rect, style.rounding, style.weak_bg_fill, style.bg_stroke);
        }
        ui.painter()
            .galley(rect.center() - text.size() * 0.5, text, color);
        r
    }
    pub fn header_button(&self, ui: &mut Ui, label: &str) -> Response {
        let label = crate::tr(label);
        let font = FontId::proportional(
            self.num("lista", "playlist_button_size", 14.)
                .clamp(7., 52.),
        );
        let color = self.color("botones", "color_texto", ui.visuals().text_color());
        let text = ui.painter().layout_no_wrap(label.into(), font, color);
        let w = text.size().x
            + 2. * self
                .num("lista", "playlist_button_padding", 10.)
                .clamp(0., 100.);
        let h = self
            .num("lista", "playlist_button_height", 30.)
            .clamp(12., 180.)
            .max(text.size().y);
        let (rect, r) = ui.allocate_exact_size(vec2(w, h), Sense::click());
        let b = &self.data["botones"];
        if b["text_only"] != true && b["forma"] != "none" && !self.custom_image(ui, rect, &r) {
            let style = ui.style().interact(&r);
            ui.painter()
                .rect(rect, style.rounding, style.weak_bg_fill, style.bg_stroke);
        }
        ui.painter()
            .galley(rect.center() - text.size() * 0.5, text, color);
        r
    }
    pub fn playlist_button(&self, ui: &mut Ui, label: &str, width: f32) -> Response {
        let font = TextStyle::Button.resolve(ui.style());
        let height = (font.size + 12.).max(30.);
        let (rect, r) = ui.allocate_exact_size(vec2(width, height), Sense::click());
        let b = &self.data["botones"];
        if b["text_only"] != true && b["forma"] != "none" && !self.custom_image(ui, rect, &r) {
            let style = ui.style().interact(&r);
            ui.painter()
                .rect(rect, style.rounding, style.weak_bg_fill, style.bg_stroke);
        }
        let color = self.color("botones", "color_texto", ui.visuals().text_color());
        let painter = ui
            .painter()
            .with_clip_rect(rect.shrink(3.).intersect(ui.clip_rect()));
        let text = painter.layout_no_wrap(label.into(), font, color);
        let pos = pos2(
            (rect.center().x - text.size().x / 2.).max(rect.left() + 5.),
            rect.center().y - text.size().y / 2.,
        );
        painter.galley(pos, text, color);
        r.on_hover_text(label)
    }
    fn custom_image(&self, ui: &Ui, rect: Rect, r: &Response) -> bool {
        let b = &self.data["botones"];
        let painter = ui.painter();
        if b["forma"] == "custom" && b["usar_formas"] != false {
            if let Some(path)=b["forma_custom_path"].as_str().filter(|s| !s.is_empty()) {
                let mut shape=self.shape.borrow_mut();
                let art=shape.get_or_insert_with(|| Art::load(root().join("themes").join(&self.name).join(path),None));
                art.fit(ui.ctx(),rect);
                art.draw(ui.ctx(),Some(Rect::NOTHING));
                if let Some(tex)=art.texture.as_ref() {
                    painter.image(tex.id(),rect,Rect::from_min_max(Pos2::ZERO,pos2(1.,1.)),
                        if r.hovered() {Color32::LIGHT_GRAY} else {Color32::WHITE});
                    return true;
                }
            }
        }
        if self.motion() {
            let style=ui.style().interact(r);
            painter.rect(rect,style.rounding,style.weak_bg_fill,style.bg_stroke);
            self.shine(ui,rect,Surface::Button);
            return true;
        }
        false
    }
    pub fn menu_button(&mut self, ui: &mut Ui, key: &str, label: &str, selected: bool) -> Response {
        let font = TextStyle::Button.resolve(ui.style());
        let (rect, r) = ui.allocate_exact_size(
            vec2(ui.available_width(), (font.size + 10.).max(36.)),
            Sense::click(),
        );
        let style = ui.style().interact(&r).clone();
        let text_only =
            self.data["botones"]["text_only"] == true || self.data["botones"]["forma"] == "none";
        if !text_only {
            if self.data["fondos_botones"][key]["modo"] == "heredar" {
                if !self.custom_image(ui, rect, &r) {
                    ui.painter()
                        .rect(rect, style.rounding, style.weak_bg_fill, style.bg_stroke);
                }
            } else {
                self.layer(ui, "fondos_botones", key, rect);
            }
            if r.hovered() {
                ui.painter()
                    .rect_filled(rect, style.rounding, Color32::from_white_alpha(30));
            }
        }
        if selected {
            ui.painter().rect_filled(
                Rect::from_min_size(rect.min, vec2(4., rect.height())),
                0.,
                self.color("texto", "color_acento", Color32::WHITE),
            );
        }
        ui.painter()
            .with_clip_rect(rect.intersect(ui.clip_rect()))
            .text(
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                font,
                self.color("botones", "color_texto", ui.visuals().text_color()),
            );
        r
    }
}
#[test]
fn gif_animates_after_first_frame() {
    let theme = Theme::active();
    let path = root().join("themes").join(&theme.name).join(
        theme.data["fondo"]["imagen_path"]
            .as_str()
            .unwrap_or_default(),
    );
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("gif"))
    {
        return;
    }
    let mut art = Art::load(path, None);
    let ctx = Context::default();
    let mut updates = 0;
    let mut first = None;
    let mut changed = false;
    for _ in 0..180 {
        let output = ctx.run(RawInput::default(), |ctx| art.draw(ctx, None));
        for (id, delta) in output.textures_delta.set {
            if Some(id) != art.texture.as_ref().map(TextureHandle::id) {
                continue;
            }
            updates += 1;
            if let ImageData::Color(img) = delta.image {
                if let Some(ref original) = first {
                    changed = original != img.as_ref()
                } else {
                    first = Some((*img).clone())
                }
            }
        }
        if updates >= 3 && changed {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        updates >= 3 && changed,
        "Expected multiple distinct GIF uploads, got {updates}"
    );
}
impl Theme {
    pub fn move_stickers(&mut self, ctx: &Context, owner: isize) -> bool {
        let hide = !self.stickers || ctx.input(|i| i.viewport().minimized == Some(true));
        let scale = ctx.pixels_per_point();
        let origin = desktop::origin(ctx);
        let mut changed = false;
        for (i, art) in self.art.iter_mut().filter(|a| a.rect.is_some()).enumerate() {
            if hide {
                art.native.hide();
                continue;
            }
            let rect = art.rect.unwrap();
            art.fit(ctx, rect);
            let frame = if Instant::now() >= art.next {
                match art.frames.try_recv() {
                    Ok((img, d)) => {
                        art.next = Instant::now() + d;
                        art.pending = !d.is_zero();
                        Some(img)
                    }
                    Err(TryRecvError::Disconnected) => {
                        art.pending = false;
                        None
                    }
                    _ => None,
                }
            } else {
                None
            };
            if art.pending {
                animation_repaint(ctx,
                    art.next
                        .saturating_duration_since(Instant::now())
                        .max(Duration::from_millis(6)),
                )
            }
            #[cfg(target_os="linux")]
            let moved = art.native.draw(ctx, i, rect, frame.as_deref());
            #[cfg(windows)]
            let moved = art.native.update(
                owner,
                (origin + rect.min.to_vec2()) * scale,
                rect.size() * scale,
                frame.as_deref(),
            );
            if let Some(p) = moved {
                let d = (p / scale - origin).round();
                art.rect = Some(Rect::from_min_size(d.to_pos2(), rect.size()));
                self.data["stickers"][i]["dx"] = (d.x as i64).into();
                self.data["stickers"][i]["dy"] = (d.y as i64).into();
                changed = true
            }
        }
        changed
    }
}

impl Theme {
    pub fn fonts(&self, ui: &mut Ui, key: &str) {
        let font = FontId::proportional(self.num("texto", key, 14.).clamp(7., 80.));
        for style in [TextStyle::Button, TextStyle::Body] {
            ui.style_mut().text_styles.insert(style, font.clone());
        }
    }
    pub fn bar(
        &self,
        c: &Context,
        title: &str,
        bar: Color32,
        fg: Color32,
        video: bool,
    ) -> (bool, bool) {
        let info = c.input(|i| i.viewport().clone());
        let full = info.fullscreen.unwrap_or(false);
        let mut close = false;
        let settings = false;
        if full && c.input(|i| i.key_pressed(Key::Escape)) {
            c.send_viewport_cmd(ViewportCommand::Fullscreen(false))
        }
        if full && !c.input(|i| i.pointer.hover_pos().is_some_and(|p| p.y < 36.)) {
            return (false, false);
        }
        let font = self
            .num(
                "texto",
                if video { "font_video" } else { "font_window" },
                14.,
            )
            .clamp(8., 48.);
        TopBottomPanel::top("custom-title")
            .exact_height((font + 10.).max(32.))
            .frame(Frame::none().fill(bar))
            .show(c, |ui| {
                self.shine(ui,ui.max_rect(),Surface::Bar);
                let mut remaining = ui.max_rect();
                for name in if video {
                    &["X", "Full", "Max", "Min"][..]
                } else {
                    &["X", "Max", "Min"][..]
                } {
                    let rect = Rect::from_min_max(
                        pos2(remaining.right() - 33., remaining.top()),
                        remaining.max,
                    );
                    remaining.max.x -= 33.;
                    let r = ui.interact(rect, ui.id().with(name), Sense::click());
                    let close_hover = *name=="X" && r.hovered();
                    let bg = if close_hover { Color32::from_rgb(195,35,62) }
                        else if r.hovered() { self.color("botones","color_hover",bar) }
                        else { Color32::TRANSPARENT };
                    if self.data["botones"]["text_only"] != true
                        && self.data["botones"]["forma"] != "none"
                        && (close_hover || self.data["botones"]["forma"]!="custom" || !self.custom_image(ui, rect.shrink(1.), &r))
                    {
                        ui.painter().rect_filled(rect.shrink(1.), 3., bg);
                        if !close_hover {self.shine(ui,rect.shrink(1.),Surface::Button);}
                    }
                    let painter = ui.painter();
                    let mid = rect.center();
                    let key = match *name {
                        "X" => "close_color",
                        "Full" => "fullscreen_color",
                        "Max" => "maximize_color",
                        _ => "minimize_color",
                    };
                    let line = Stroke::new(1.7_f32, if close_hover {Color32::WHITE} else if video && !r.hovered() {fg} else {self.color("ventana", key, fg)});
                    let segment = |a: Vec2, b: Vec2| {
                        painter.line_segment([mid + a, mid + b], line);
                    };
                    match *name {
                        "X" => {
                            segment(vec2(-5., -5.), vec2(5., 5.));
                            segment(vec2(5., -5.), vec2(-5., 5.));
                        }
                        "Min" => segment(vec2(-6., 4.), vec2(6., 4.)),
                        "Max" => {
                            painter.rect_stroke(
                                Rect::from_center_size(mid, Vec2::splat(11.)),
                                1.,
                                line,
                            );
                        }
                        _ => {
                            for x in [-1., 1.] {
                                for y in [-1., 1.] {
                                    let a = vec2(x, y) * if full { 3. } else { 7. };
                                    let d = if full { 4. } else { -4. };
                                    segment(a, a + vec2(x * d, 0.));
                                    segment(a, a + vec2(0., y * d));
                                }
                            }
                        }
                    }
                    let r = r.on_hover_text(match *name {
                        "X" => "Close",
                        "Min" => "Minimize",
                        "Max" => "Maximize / restore",
                        _ => "Fullscreen / Esc",
                    });
                    if r.clicked() {
                        match *name {
                            "X" => close = true,
                            "Full" => c.send_viewport_cmd(ViewportCommand::Fullscreen(!full)),
                            "Min" => c.send_viewport_cmd(ViewportCommand::Minimized(true)),
                            "Max" => c.send_viewport_cmd(ViewportCommand::Maximized(
                                !info.maximized.unwrap_or(false),
                            )),
                            _ => (),
                        }
                    }
                }
                let title_start =
                    if let Some(icon) = self.icon.as_ref().filter(|_| remaining.width() > 68.) {
                        let mut handle = self.icon_texture.borrow_mut();
                        let tex = handle.get_or_insert_with(|| {
                            c.load_texture(
                                "window icon",
                                ColorImage::from_rgba_unmultiplied(
                                    [icon.width as usize, icon.height as usize],
                                    &icon.rgba,
                                ),
                                TextureOptions::LINEAR,
                            )
                        });
                        ui.painter().image(
                            tex.id(),
                            Rect::from_center_size(
                                remaining.left_center() + vec2(16., 0.),
                                Vec2::splat(22.),
                            ),
                            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                            Color32::WHITE,
                        );
                        34.
                    } else {
                        8.
                    };
                ui.painter().with_clip_rect(remaining).text(
                    remaining.left_center() + vec2(title_start, 0.),
                    Align2::LEFT_CENTER,
                    title,
                    FontId::proportional(font),
                    fg,
                );
                let drag = ui.interact(remaining, ui.id().with("drag"), Sense::click_and_drag());
                if drag.double_clicked() {
                    c.send_viewport_cmd(ViewportCommand::Maximized(
                        !info.maximized.unwrap_or(false),
                    ))
                } else if drag.drag_started() && !full {
                    c.send_viewport_cmd(ViewportCommand::StartDrag)
                }
            });
        (close, settings)
    }
}

#[test]
fn alpha_and_large_rows() {
    let t = Theme::from_data(
        "test",
        json!({"lista":{"altura_fila":640},"botones":{"color_fondo":"#ff000080"}}),
    );
    assert_eq!(t.row, 640.);
    assert_eq!(
        t.color("botones", "color_fondo", Color32::WHITE)
            .to_srgba_unmultiplied(),
        [255, 0, 0, 128]
    );
    assert_eq!(
        t.data["fondos_secciones"]["playlist_tracks"]["modo"],
        "heredar"
    );
}

#[test]
fn playlist_actions_resize_in_both_directions() {
    let ctx = Context::default();
    let mut t = Theme::from_data("test", json!({}));
    let mut sizes = Vec::new();
    let _ = ctx.run(RawInput::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            for label in ["Back", "Add all to queue", "Refresh"] {
                for (size, height, padding) in [(10, 20, 2), (22, 60, 30)] {
                    t.data["lista"]["playlist_button_size"] = json!(size);
                    t.data["lista"]["playlist_button_height"] = json!(height);
                    t.data["lista"]["playlist_button_padding"] = json!(padding);
                    sizes.push(t.header_button(ui, label).rect.size());
                }
            }
        });
    });
    assert!(sizes.len() >= 6);
    for pair in sizes.chunks_exact(2) {
        assert!(pair[1].x > pair[0].x + 50.);
        assert_eq!((pair[0].y, pair[1].y), (20., 60.));
    }
}

pub fn read_data(name:&str)->Value {
    if name=="DefaultTheme" {
        return serde_json::from_str(include_str!("default-theme.json")).expect("built-in theme");
    }
    let file=root().join("themes").join(name).join("theme.json");
    let mut data=serde_json::from_slice(&fs::read(file).unwrap_or_default()).unwrap_or_default();
    presets::match_bars(name,&mut data);
    data
}
