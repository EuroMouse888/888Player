use super::*;
#[derive(Default)]
pub struct Backdrop {
    url: String,
    texture: Option<TextureHandle>,
    previous: Option<TextureHandle>,
    incoming: Option<Receiver<Option<ColorImage>>>,
    began: Option<Instant>,
}
fn load(url: &str) -> Option<ColorImage> {
    let bytes = if let Some(id) = url.strip_prefix(music::VIDEO) {
        if id.len() != 11
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        {
            return None;
        }
        ["maxresdefault", "mqdefault"]
            .into_iter()
            .find_map(|quality| {
                let o = cmd("curl.exe")
                    .args([
                        "-q",
                        "-fsS",
                        "--max-time",
                        "6",
                        &format!("https://i.ytimg.com/vi/{id}/{quality}.jpg"),
                    ])
                    .output()
                    .ok()?;
                o.status.success().then_some(o.stdout)
            })?
    } else if PathBuf::from(url).is_file() {
        cmd("ffmpeg")
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-i",
                url,
                "-frames:v",
                "1",
                "-vf",
                "scale=1000:-1",
                "-f",
                "image2pipe",
                "-vcodec",
                "mjpeg",
                "pipe:1",
            ])
            .output()
            .ok()?
            .stdout
    } else {
        return None;
    };
    let img = ::image::load_from_memory(&bytes).ok()?.into_rgba8();
    let img = trim_bars(img);
    Some(ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    ))
}
fn tint(data: &Value, theme: &theme::Theme) -> Color32 {
    Color32::from_hex(data["artwork_by_theme"][&theme.name]["art_color"].as_str().or_else(|| theme.data["fondo"]["color"].as_str()).unwrap_or("#101427")).unwrap_or(Color32::BLACK)
}
pub fn options(ui: &mut Ui, settings: &mut settings::Settings, theme: &theme::Theme) {
    let data = &mut settings.data;
    let mut enabled = data["art_background"] == true;
    let mut opacity = data["artwork_by_theme"][&theme.name]["art_opacity"].as_f64().unwrap_or(0.07);
    let mut rgb = tint(data, theme).to_array()[..3].try_into().unwrap();
    let mut changed = ui
        .checkbox(&mut enabled, "Use current artwork as background")
        .changed();
    if enabled {
        ui.horizontal(|ui| {
            ui.label("Tint");
            changed |= ui.color_edit_button_srgb(&mut rgb).changed();
            changed |= ui
                .add(Slider::new(&mut opacity, 0.0..=1.0).text("Opacity"))
                .changed();
        });
    }
    if changed {
        data["art_background"] = enabled.into();
        let data = &mut data["artwork_by_theme"][&theme.name];
        data["art_opacity"] = opacity.into();
        let [r, g, b] = rgb;
        data["art_color"] = format!("#{r:02x}{g:02x}{b:02x}").into();
        settings.changed = Some(Instant::now());
    }
}
impl Backdrop {
    pub fn visible(&self) -> bool {
        self.texture.is_some() || self.previous.is_some()
    }

    pub fn draw(&mut self, ctx: &Context, data: &Value, theme: &theme::Theme, current: Option<&Track>) {
        if data["art_background"] != true || current.is_none() {
            *self = Self::default();
            return;
        }
        let track = current.unwrap();
        if self.url != track.url {
            self.url = track.url.clone();
            let url = self.url.clone();
            let (tx, rx) = channel();
            self.incoming = Some(rx);
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(load(&url));
                repaint.request_repaint();
            });
        }
        if let Some(img) = self.incoming.as_ref().and_then(|r| r.try_recv().ok()) {
            self.incoming = None;
            self.previous = self.texture.take();
            self.texture = img.map(|img| ctx.load_texture("artwork", img, TextureOptions::LINEAR));
            self.began = Some(Instant::now());
        }
        let painter = ctx.layer_painter(LayerId::background());
        let rect = ctx.screen_rect();

        let t = self
            .began
            .map(|s| (s.elapsed().as_secs_f32() / 1.4).min(1.))
            .unwrap_or(1.);
        let f = t * t * (3. - 2. * t);
        if t < 1. {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else {
            self.previous = None;
        }
        let opacity = data["artwork_by_theme"][&theme.name]["art_opacity"].as_f64().unwrap_or(0.07) as f32;
        let draw = |tex: &TextureHandle, alpha: f32| {
            let uv = Rect::from_min_max(pos2(0.,0.),pos2(1.,1.));
            painter.image(
                tex.id(),
                rect,
                uv,
                Color32::from_white_alpha((255. * alpha) as u8),
            );
        };
        if let Some(tex) = &self.previous {
            draw(tex, if self.texture.is_some() { 1. } else { 1. - f });
        }
        if let Some(tex) = &self.texture {
            draw(tex, f);
        }
        let strength = match (self.previous.is_some(), self.texture.is_some()) {
            (true, true) => 1.,
            (true, false) => 1. - f,
            (false, true) => f,
            _ => 0.,
        };
        painter.rect_filled(rect, 0., tint(data, theme).linear_multiply(opacity * strength));
    }
}

// JPEG padding is rarely pure black. Ignore isolated compression specks.
fn trim_bars(img: ::image::RgbaImage) -> ::image::RgbaImage {
    let (w,h) = img.dimensions();
    let dark = |x,y| img.get_pixel(x,y).0[..3].iter().all(|&v|v<29);
    let col = |x| (0..h).filter(|&y| !dark(x,y)).take((h/50+1) as usize).count() as u32 <= h/50;
    let row = |y| (0..w).filter(|&x| !dark(x,y)).take((w/50+1) as usize).count() as u32 <= w/50;
    let dx=(0..w/3).take_while(|&x|col(x)&&col(w-1-x)).count() as u32;
    let dy=(0..h/3).take_while(|&y|row(y)&&row(h-1-y)).count() as u32;
    if dx<2 && dy<2 { return img; }
    ::image::imageops::crop_imm(&img,dx,dy,w-2*dx,h-2*dy).to_image()
}
#[test]
fn square_art_with_compressed_bars() {
    let img=::image::RgbaImage::from_fn(160,90,|x,y| {
        ::image::Rgba(if (35..125).contains(&x) || y==40 {[240;4]} else {[22;4]})
    });
    assert_eq!(trim_bars(img).dimensions(),(90,90));
}
