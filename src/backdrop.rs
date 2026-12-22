use super::*;
#[derive(Default)]
pub struct Backdrop {
    url: String,
    texture: Option<TextureHandle>,
    previous: Option<TextureHandle>,
    incoming: Option<Receiver<Option<ColorImage>>>,
    began: Option<Instant>,
    opaque: bool,
}
fn original_art(link:&str)->Option<String> {
    let mut url=url::Url::parse(link).ok()?;
    let host=url.host_str()?;
    if url.scheme()!="https" || !(host.ends_with(".googleusercontent.com") || host.ends_with(".ggpht.com")) {return None;}
    if let Some((path,_))=url.path().rsplit_once('=') {
        url.set_path(&format!("{path}=s0"));
    }
    Some(url.into())
}

fn download_image(url:&str)->Option<::image::DynamicImage> {
    let out=cmd("curl.exe").args(["-q","-fsS","--max-time","6","--max-filesize","33554432",url]).output().ok()?;
    if !out.status.success() {return None;}
    let img=::image::load_from_memory(&out.stdout).ok()?;
    (img.width()>120).then_some(img)
}

fn load(url:&str,art:Option<&str>,limit:u32)->Option<ColorImage> {
    let img=if let Some(id)=url.strip_prefix(music::VIDEO) {
        if id.len()!=11 || !id.bytes().all(|c|c.is_ascii_alphanumeric() || matches!(c,b'-'|b'_')) {return None;}
        let album=art.and_then(original_art).and_then(|link|download_image(&link));
        let video=["maxresdefault","sddefault","hqdefault","mqdefault"].into_iter()
            .find_map(|quality|download_image(&format!("https://i.ytimg.com/vi/{id}/{quality}.jpg")));
        album.into_iter().chain(video).max_by_key(|img|img.width() as u64*img.height() as u64)?
    } else if PathBuf::from(url).is_file() {
        let out=cmd("ffmpeg").args(["-nostdin","-loglevel","error","-i",url,"-frames:v","1",
            "-f","image2pipe","-vcodec","png","pipe:1"]).output().ok()?;
        ::image::load_from_memory(&out.stdout).ok()?
    } else {return None;};
    let img=if img.width().max(img.height())>limit {
        img.resize(limit,limit,::image::imageops::FilterType::Lanczos3)
    } else {img}.into_rgba8();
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
        .checkbox(&mut enabled, crate::tr("Use current artwork as background"))
        .changed();
    if enabled {
        ui.horizontal(|ui| {
            ui.label(crate::tr("Tint"));
            changed |= ui.color_edit_button_srgb(&mut rgb).changed();
            changed |= ui
                .add(Slider::new(&mut opacity, 0.0..=1.0).text(crate::tr("Opacity")))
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
    pub fn covers_theme(&self, data: &Value, current: Option<&Track>) -> bool {
        data["art_background"] == true && self.opaque && self.texture.is_some()
            && current.is_some_and(|t| t.url == self.url)
            && self.began.is_some_and(|t| t.elapsed() >= Duration::from_millis(1400))
    }
    pub fn visible(&self) -> bool {
        self.texture.is_some() || self.previous.is_some()
    }

    pub fn draw(&mut self, ctx: &Context, data: &Value, theme: &theme::Theme, current: Option<&Track>, covers:&covers::Covers) {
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
            let art=covers.artwork.get(&url).cloned();
            let limit=ctx.input(|i|i.max_texture_side) as u32;
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(load(&url,art.as_deref(),limit));
                repaint.request_repaint();
            });
        }
        if let Some(img) = self.incoming.as_ref().and_then(|r| r.try_recv().ok()) {
            self.incoming = None;
            self.previous = self.texture.take();
            self.opaque = img.as_ref().is_some_and(|im| im.pixels.iter().all(|p| p.a() == 255));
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
            repaint_in(ctx, Duration::from_millis(16));
        } else {
            self.previous = None;
        }
        let opacity = data["artwork_by_theme"][&theme.name]["art_opacity"].as_f64().unwrap_or(0.07) as f32;
        let draw = |tex: &TextureHandle, alpha: f32| {
            let uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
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
    if w<8 || h<8 { return img; }
    // YouTube pads square album covers with solid colors sampled from the art.
    // Compare each side to its own edge, independent of brightness.
    if w>h && (w-h)/2>=8 {
        let pad=(w-h)/2;
        let uniform=|right:bool| {
            let at=|x,y|img.get_pixel(if right {w-1-x} else {x},y).0;
            let base=at(2,h/2);
            let mut matching=0;
            for i in 1..=16 {
                for j in 1..=32 {
                    let px=at(i*(pad-3)/16,j*h/33);
                    if (0..3).all(|c|px[c].abs_diff(base[c])<=22) {matching+=1;}
                }
            }
            matching>=460
        };
        if img.get_pixel(2,h/2).0[..3].iter().any(|&v|v>40) && uniform(false) && uniform(true) {
            return ::image::imageops::crop_imm(&img,pad+2,2,h-4,h-4).to_image();
        }
    }
    // Scan each edge separately. Ignore JPEG noise and small overlays.
    let dark=|x,y|img.get_pixel(x,y).0[..3].iter().all(|&v|v<=40);
    let edges=|len:u32, span:u32, pixel:&dyn Fn(u32,u32)->bool| {
        let bar=|x| (0..span).filter(|&y|!pixel(x,y)).take((span/12+1) as usize).count() as u32<=span/12;
        let left=(0..len/2).take_while(|&x|bar(x)).count() as u32;
        let right=(0..len/2).take_while(|&x|bar(len-1-x)).count() as u32;
        if left+right>=len*3/4 || left.max(right)<2 {(0,0)} else {(left,right)}
    };
    let (l,r)=edges(w,h,&dark);
    let (t,b)=edges(h,w-l-r,&|y,x|dark(x+l,y));
    if l+r+t+b==0 {return img;}
    ::image::imageops::crop_imm(&img,l,t,w-l-r,h-t-b).to_image()
}
#[test]
fn square_art_with_compressed_bars() {
    let img=::image::RgbaImage::from_fn(160,90,|x,y| {
        ::image::Rgba(if (35..125).contains(&x) || y==40 {[240;4]} else {[22;4]})
    });
    assert_eq!(trim_bars(img).dimensions(),(90,90));
}

#[test]
fn uneven_thumbnail_edges() {
    let img=::image::RgbaImage::from_fn(160,90,|x,y| {
        ::image::Rgba(if (32..122).contains(&x) || y<5 {[240;4]} else {[35;4]})
    });
    assert_eq!(trim_bars(img).dimensions(),(90,90));
    assert_eq!(trim_bars(::image::RgbaImage::new(160,90)).dimensions(),(160,90));
}

#[test]
fn colored_youtube_padding() {
    let img=::image::RgbaImage::from_fn(160,90,|x,_|::image::Rgba(
        if x<35 {[42,44,74,255]} else if x>=125 {[50,52,80,255]} else {[220;4]}));
    let out=trim_bars(img);
    assert_eq!(out.width(),out.height());
    assert!(out.pixels().all(|p|p.0==[220;4]));
}

#[test]
fn native_artwork_size() {
    assert_eq!(original_art("https://lh3.googleusercontent.com/cover=w120-h120-l90-rj").as_deref(),Some("https://lh3.googleusercontent.com/cover=s0"));
    assert!(original_art("https://other.example/cover=w120").is_none());
}
