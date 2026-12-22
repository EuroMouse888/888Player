use super::*;
use ::image::AnimationDecoder;
use std::time::{Duration, Instant};

pub struct Glass {
    texture: TextureHandle,
    start: Instant,
}

#[derive(Clone, Copy)]
pub enum Surface {
    Button,
    Bar,
    Side,
    Section,
}

fn atlas() -> ColorImage {
    let source = std::io::Cursor::new(include_bytes!("../assets/Glass.gif").as_slice());
    let gif = ::image::codecs::gif::GifDecoder::new(source).expect("bundled glass");
    let mut image = ColorImage::new([1920, 1536], Color32::TRANSPARENT);
    for (n, frame) in gif.into_frames().enumerate() {
        let frame = frame.expect("glass frame").into_buffer();
        for (y, row) in frame.rows().enumerate() {
            let at = (n / 8 * 192 + y) * 1920 + n % 8 * 240;
            for (dst, src) in image.pixels[at..at + 240].iter_mut().zip(row) {
                *dst = Color32::from_white_alpha(src[0]);
            }
        }
    }
    image
}

impl Glass {
    fn new(ctx: &Context) -> Self {
        Self {
            texture: ctx.load_texture("glass", atlas(), TextureOptions::LINEAR),
            start: Instant::now(),
        }
    }
}

impl theme::Theme {
    pub fn motion(&self) -> bool {
        self.data["fondo"]["animated_controls"] == true
    }
    pub fn shine(&self, ui: &Ui, rect: Rect, kind: Surface) {
        if !self.motion() || !rect.is_positive() || !ui.is_rect_visible(rect) {
            return;
        }
        let ctx = ui.ctx();
        let art = self.glass.get_or_init(|| Glass::new(ctx));
        let elapsed = art.start.elapsed().as_nanos() as u64;
        let tick = elapsed * 30 / 1_000_000_000;
        let (x, y, w, h, alpha, offset) = match kind {
            Surface::Button => (0., 0., 96., 48., 66, 0),
            Surface::Bar => (0., 48., 240., 40., 55, 11),
            Surface::Side => (0., 90., 64., 102., 40, 27),
            Surface::Section => (
                66.,
                90.,
                174.,
                102.,
                if self.data["fondo"]["modo"] == "imagen" {
                    22
                } else {
                    40
                },
                42,
            ),
        };
        let index = (tick + offset) % 60;
        let start = vec2((index % 8) as f32 * 240. + x, (index / 8) as f32 * 192. + y);
        let dim = vec2(1920., 1536.);
        let uv = Rect::from_min_max(
            ((start + Vec2::splat(0.5)) / dim).to_pos2(),
            ((start + vec2(w, h) - Vec2::splat(0.5)) / dim).to_pos2(),
        );
        let c = self.color("texto", "color_acento", Color32::WHITE);
        ui.painter().image(
            art.texture.id(),
            rect,
            uv,
            Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha),
        );
        animation_repaint(ctx, Duration::from_nanos(
            (tick + 1) * 1_000_000_000 / 30 - elapsed,
        ).max(Duration::from_millis(5)));
    }
}

#[test]
fn glass_animation_regions() {
    let a = atlas();
    for (x, y, w, h) in [
        (0, 0, 96, 48),
        (0, 48, 240, 40),
        (0, 90, 64, 102),
        (66, 90, 174, 102),
    ] {
        for n in 0..60 {
            let origin = |i: usize| (i / 8 * 192 + y) * 1920 + i % 8 * 240 + x;
            let l = origin(n);
            let r = origin((n + 1) % 60);
            assert!((0..h).any(|j| a.pixels[l + j * 1920..l + j * 1920 + w]
                != a.pixels[r + j * 1920..r + j * 1920 + w]));
        }
    }
}
