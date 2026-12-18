use super::*;
use std::collections::HashMap;
#[derive(Default)]
pub struct Covers {
    pub artwork: HashMap<String, String>,
    cache: HashMap<String, Option<TextureHandle>>,
    recent: std::collections::VecDeque<String>,
    pending: Vec<(String, Receiver<Option<ColorImage>>)>,
}
impl Covers {
    pub fn get(&mut self, ctx: &Context, url: &str) -> Option<TextureId> {
        self.pending.retain(|(key, rx)| match rx.try_recv() {
            Ok(img) => {
                while self.cache.len() >= 96 {
                    let Some(old) = self.recent.pop_front() else { break };
                    self.cache.remove(&old);
                }
                self.recent.push_back(key.clone());
                self.cache.insert(
                    key.clone(),
                    img.map(|img| ctx.load_texture(key, img, TextureOptions::LINEAR)),
                );
                false
            }
            Err(TryRecvError::Empty) => true,
            _ => false,
        });
        if let Some(t) = self.cache.get(url) {
            if let Some(i)=self.recent.iter().position(|k|k==url) {
                if let Some(k)=self.recent.remove(i) { self.recent.push_back(k); }
            }
            return t.as_ref().map(TextureHandle::id);
        }
        if self.pending.len() >= 4 || self.pending.iter().any(|(key, _)| key == url) {
            return None;
        }
        let src = if let Some(link) = self.artwork.get(url) {
            let parsed = url::Url::parse(link).ok()?;
            let host = parsed.host_str()?;
            if parsed.scheme() != "https"
                || ![
                    ".ytimg.com",
                    ".googleusercontent.com",
                    ".ggpht.com",
                    ".youtube.com",
                ]
                .iter()
                .any(|d| host.ends_with(d))
            {
                return None;
            }
            link.clone()
        } else {
            let id = url.strip_prefix("https://www.youtube.com/watch?v=")?;
            if !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                return None;
            }
            format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg")
        };
        let (tx, rx) = channel();
        self.pending.push((url.into(), rx));
        std::thread::spawn(move || {
            let img = cmd("curl.exe")
                .args(["-q", "-fsS", "--max-time", "8", &src])
                .output()
                .ok()
                .and_then(|o| ::image::load_from_memory(&o.stdout).ok())
                .map(|im| {
                    let im = im
                        .resize_to_fill(256, 256, ::image::imageops::FilterType::Triangle)
                        .into_rgba8();
                    ColorImage::from_rgba_unmultiplied([256, 256], im.as_raw())
                });
            let _ = tx.send(img);
        });
        None
    }
}

impl Covers {
    pub fn tile(&mut self, ui: &mut Ui, name: &str, id: &str) -> Response {
        let width = ui.max_rect().width();
        let w = ((width + ui.spacing().item_spacing.x)
            / ((width + ui.spacing().item_spacing.x) / 156.)
                .floor()
                .max(1.)
            - ui.spacing().item_spacing.x)
            .clamp(60., 220.);
        let font = TextStyle::Button.resolve(ui.style());
        let (r, response) = ui.allocate_exact_size(vec2(w, w + font.size + 12.), Sense::click());
        if ui.is_rect_visible(r) {
            let painter = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
            painter.rect_filled(r, 5., ui.style().interact(&response).weak_bg_fill);
            let cover = Rect::from_min_size(r.min, Vec2::splat(w)).shrink(4.);
            if let Some(tex) = self.get(ui.ctx(), id) {
                painter.image(
                    tex,
                    cover,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
            } else {
                painter.text(
                    cover.center(),
                    Align2::CENTER_CENTER,
                    name.chars().next().unwrap_or('?'),
                    FontId::proportional(44.),
                    ui.visuals().text_color(),
                );
            }
            painter.text(
                r.left_bottom() + vec2(5., -6.),
                Align2::LEFT_BOTTOM,
                name,
                font,
                ui.visuals().text_color(),
            );
        }
        response.on_hover_text(name)
    }
}
