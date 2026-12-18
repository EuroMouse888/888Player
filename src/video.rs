use super::*;
use std::{io::Read, process::Stdio};
#[derive(Default)]
pub struct Video {
    height: u32,
    child: Option<Child>,
    url: String,
    source: String,
    resolve: Option<Receiver<Result<String, String>>>,
    frames: Option<Receiver<(f32, Vec<u8>)>>,
    next: Option<(f32, Vec<u8>)>,
    texture: Option<TextureHandle>,
    started: Option<Instant>,
    status: String,
    size: [usize; 2],
    waiting: Option<Instant>,
    fallback: bool,
}
impl Drop for Video {
    fn drop(&mut self) {
        self.stop()
    }
}
fn video_source(link: &str, fallback: bool, height: u32) -> Result<String, String> {
    if link.starts_with(music::VIDEO) {
        if !fallback {
            return streams::lookup(link, height);
        }
        let format = format!("best[height<={height}]/bestvideo[height<={height}]/worstvideo/worst");
        extract(
            &["--no-playlist", "--retries", "1", "-f", &format, "-g"],
            link,
        )
    } else if PathBuf::from(link).is_file() {
        Ok(link.into())
    } else {
        Err("Video file missing".into())
    }
}
impl Video {
    #[cfg(test)]
    pub fn prepare(&mut self, url: &str) {
        self.prepare_at(url, 360)
    }
    pub fn prepare_at(&mut self, url: &str, height: u32) {
        *self = Self::default();
        self.height = height;
        self.url = url.into();
        if !url.starts_with(music::VIDEO)
            && matches!(
                PathBuf::from(url)
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default()
                    .to_lowercase()
                    .as_str(),
                "mp3" | "aac" | "flac" | "wav" | "m4a" | "ogg" | "opus"
            )
        {
            return;
        }
        self.resolve_stream(false)
    }
    fn resolve_stream(&mut self, fallback: bool) {
        self.stop();
        self.status.clear();
        self.source.clear();
        self.fallback = fallback;
        let height = self.height;
        let url = self.url.clone();
        let (tx, rx) = channel();
        self.resolve = Some(rx);
        self.waiting = Some(Instant::now());
        std::thread::spawn(move || {
            let _ = tx.send(video_source(&url, fallback, height));
        });
    }
    pub fn stop(&mut self) {
        self.frames = None;
        self.next = None;
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        self.started = None;
        self.waiting = None;
    }
    fn decode(&mut self, start: Instant, at: f32, theme: &theme::Theme) {
        let w = theme.num("video_panel", "res_w", 640.).clamp(120., 3840.) as usize;
        let h = theme.num("video_panel", "res_h", 360.).clamp(90., 2160.) as usize;
        let fps = theme.num("video_panel", "fps", 60.).clamp(1., 60.) as u32;
        let filter = format!("fps={fps},scale={w}:{h}:flags=fast_bilinear,setsar=1");
        self.size = [w, h];
        self.started = Some(start);
        self.waiting = Some(Instant::now());
        self.status.clear();
        let mut command = cmd("ffmpeg");
        command.args([
            "-nostdin",
            "-loglevel",
            "error",
            "-hwaccel",
            "auto",
            "-threads",
            "2",
            "-filter_threads",
            "2",
        ]);
        if self.source.starts_with("http") {
            command.args([
                "-rw_timeout",
                "15000000",
                "-reconnect",
                "1",
                "-reconnect_delay_max",
                "3",
            ]);
        }
        if at > 0.05 {
            command.args(["-ss", &at.to_string()]);
        }
        let mut child = match command
            .args([
                "-i",
                &self.source,
                "-map",
                "0:v:0",
                "-an",
                "-sn",
                "-vf",
                &filter,
                "-pix_fmt",
                "rgb24",
                "-threads",
                "1",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                self.status = format!("FFmpeg: {e}");
                self.waiting = None;
                return;
            }
        };
        let mut pipe = child.stdout.take().unwrap();
        let (tx, rx) = sync_channel(3);
        self.frames = Some(rx);
        self.child = Some(child);
        std::thread::spawn(move || {
            for i in 0u64.. {
                let mut buf = vec![0u8; w * h * 3];
                if pipe.read_exact(&mut buf).is_err() {
                    break;
                }
                if tx.send((at + i as f32 / fps as f32, buf)).is_err() {
                    break;
                }
            }
        });
    }
    fn due(&mut self, position: f32) -> Option<Vec<u8>> {
        let rx = self.frames.as_ref()?;
        let mut latest = None;
        for _ in 0..12 {
            let Some((at, data)) = self.next.take().or_else(|| rx.try_recv().ok()) else {
                break;
            };
            if at > position + 0.005 {
                self.next = Some((at, data));
                break;
            }
            latest = Some(data);
        }
        latest
    }
    fn failed(&mut self, msg: String) {
        if !self.fallback && self.url.starts_with(music::VIDEO) {
            self.resolve_stream(true)
        } else {
            self.stop();
            self.resolve = None;
            self.source.clear();
            self.status = msg
        }
    }
    pub(super) fn update(
        &mut self,
        ctx: &Context,
        theme: &theme::Theme,
        start: Option<Instant>,
        position: f32,
    ) {
        if let Some(result) = self.resolve.as_ref().and_then(|r| r.try_recv().ok()) {
            self.resolve = None;
            self.waiting = None;
            match result {
                Ok(s) => self.source = s,
                Err(e) => self.failed(e),
            }
        }
        if self.started.is_none() && !self.source.is_empty() {
            if let Some(t) = start {
                self.decode(t, position, theme)
            }
        }
        if let Some(buf) = self.due(position) {
            self.waiting = None;
            let frame = ColorImage {
                size: self.size,
                pixels: buf
                    .chunks_exact(3)
                    .map(|p| Color32::from_rgb(p[0], p[1], p[2]))
                    .collect(),
            };
            if let Some(tex) = &mut self.texture {
                tex.set(frame, TextureOptions::LINEAR)
            } else {
                self.texture = Some(ctx.load_texture("video", frame, TextureOptions::LINEAR))
            }
        }
        if let Some(exit) = self
            .child
            .as_mut()
            .and_then(|c| c.try_wait().ok().flatten())
        {
            self.child = None;
            if !exit.success() || self.waiting.is_some() {
                self.failed("Video decoder failed. Retry or select a different track.".into())
            }
        }
        if self
            .waiting
            .is_some_and(|t| t.elapsed() > Duration::from_secs(30))
        {
            self.failed("Video loading timed out".into())
        }
        if start.is_some() && self.frames.is_some() {
            ctx.request_repaint_after(Duration::from_secs_f32(
                1. / theme.num("video_panel", "fps", 60.).clamp(1., 60.),
            ))
        }
    }
}
impl theme::Theme {
    pub fn height(&self) -> u32 {
        self.num("video_panel", "res_h", 360.).clamp(90., 2160.) as u32
    }
}
// Keep a stable reference instead of repeatedly scaling rounded window coordinates.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Placement {
    pub reference: Vec2,
    pub offset: Vec2,
    pub size: Vec2,
}
impl Placement {
    pub fn fit(self, parent: Vec2) -> Rect {
        let scale = (parent.x / self.reference.x).min(parent.y / self.reference.y)
            .max(180. / self.size.x).max(120. / self.size.y);
        let dims = (self.size * scale).round();
        // Preserve the fraction of travel on each axis, including edge anchoring.
        let axis = |pos:f32, old:f32, new:f32, ratio:f32| {
            if old > 0. && pos >= 0. && pos <= old {
                (pos / old * new.max(0.)).round()
            } else {
                (pos * ratio).round()
            }
        };
        let old=self.reference-self.size;
        let new=parent-dims;
        Rect::from_min_size(pos2(
            axis(self.offset.x,old.x,new.x,parent.x/self.reference.x),
            axis(self.offset.y,old.y,new.y,parent.y/self.reference.y)
        ),dims)
    }
}

#[test]
fn proportional_video_placement() {
    let v=Placement{reference:vec2(1000.,600.),offset:vec2(600.,100.),size:vec2(400.,240.)};
    let doubled=v.fit(vec2(2000.,1200.));
    assert_eq!(doubled.min,pos2(1200.,200.));
    assert_eq!(doubled.size(),vec2(800.,480.));
    let wide=v.fit(vec2(1500.,600.));
    assert_eq!(wide.right(),1500.);
    assert_eq!(wide.size(),v.size);
    assert_eq!(v.fit(v.reference).min,v.offset.to_pos2());
    assert_eq!(v.fit(vec2(400.,200.)).size(),vec2(200.,120.));
}

impl Player {
    fn save_video(&mut self) {
        self.settings.data["custom"][&self.theme.name]["video_panel"] =
            self.theme.data["video_panel"].clone();
        self.settings.changed = Some(Instant::now());
        self.editor.sync_video(&self.theme.data);
    }
    pub fn video_panel(&mut self, ctx: &Context) {
        self.obstruction=None;
        if self.theme.data["video_panel"]["visible"] != true
            || self.queue.get(self.index).is_none()
            || (self.source.is_empty() && self.resolve.is_none())
        {
            self.video.stop();
            return;
        }
        if ctx.input(|i| i.viewport().minimized == Some(true)) {
            self.video_initial = None;
            return;
        }
        let pos = self.pos();
        let track = &self.queue[self.index];
        let v = &mut self.video;
        let height = self.theme.height();
        if v.url != track.url || v.height != height {
            v.prepare_at(&track.url, height)
        }
        v.update(ctx, &self.theme, self.start, pos);
        if v.source.is_empty() && v.resolve.is_none() && v.status.is_empty() {
            return;
        }

        let origin = desktop::origin(ctx);
        let size = vec2(
            self.theme.num("video_panel", "w", 480.).clamp(180., 3840.),
            self.theme.num("video_panel", "h", 300.).clamp(120., 2160.),
        );
        let offset = vec2(
            self.theme.num("video_panel", "dx", 180.),
            self.theme.num("video_panel", "dy", 100.),
        );
        let panel=&self.theme.data["video_panel"];
        let reference=vec2(
            self.theme.num("ventana","ancho",1100.).max(1.),
            self.theme.num("ventana","alto",700.).max(1.),
        );
        let saved=&self.settings.data["shared_video_layout"];
        let reference=if ["w","h","dx","dy"].iter().all(|k|saved[*k]==panel[*k])
            && saved["width"].as_f64().unwrap_or_default()>0. && saved["height"].as_f64().unwrap_or_default()>0. {
            vec2(saved["width"].as_f64().unwrap() as f32,saved["height"].as_f64().unwrap() as f32)
        } else {reference};
        let placement=Placement{reference,offset,size};
        let parent=ctx.input(|i|i.viewport().inner_rect).unwrap_or_else(||ctx.screen_rect()).size();
        let target=placement.fit(parent).translate(origin.to_vec2());
        let dpi=ctx.pixels_per_point();
        let title = format!(
            "{}   [{}p]",
            self.lastfm.title(&self.lastfm.edited(track)),
            height
        );
        let bar = self.theme.color(
            "video_panel",
            "bar_color",
            self.theme
                .color("botones", "color_fondo", Color32::DARK_GRAY),
        );
        let fg = self
            .theme
            .color("video_panel", "title_color", Color32::BLACK);
        let bg = self
            .theme
            .color("video_panel", "background", Color32::BLACK);
        let mut visible = true;
        let mut quality=None;
        let mut geometry = None;
        let initial = *self
            .video_initial
            .get_or_insert(target);
        let mut builder = ViewportBuilder::default()
            .with_title(&title)
            .with_decorations(false)
            .with_active(false)
            .with_inner_size(initial.size())
            .with_min_inner_size([180., 120.])
            .with_position(initial.min)
            .with_window_level(WindowLevel::Normal);
        builder.icon = self.theme.icon.clone();
        ctx.show_viewport_immediate(ViewportId::from_hash_of("video-window"), builder, |c, _| {
            #[cfg(windows)]
            let owned=desktop::own_video(self.owner, &title);
            let info = c.input(|i| i.viewport().clone());
            let detached=info.fullscreen==Some(true) || info.maximized==Some(true) || info.minimized==Some(true);
            if !detached {
                self.obstruction=Some(info.outer_rect.unwrap_or(target).translate(-origin.to_vec2()));
            }
            if info.close_requested() {
                visible = false;
                return;
            }
            #[cfg(target_os="linux")]
            if !detached {
                if let Some(rect) = info.inner_rect {
                    let pos = rect.min - origin;
                    if rect.size() != target.size() || pos != target.min - origin {
                        geometry = Some((pos, rect.size(), parent));
                    }
                }
            }
            #[cfg(windows)]
            if owned {
                geometry=desktop::layout_video(self.owner,placement,dpi,detached);
            }
            let (close, _) = self.theme.bar(c, &title, bar, fg, true);
            visible = !close;

            CentralPanel::default()
                .frame(Frame::none().fill(bg))
                .show(c, |ui| {
                    let rect = ui.max_rect();
                    if let Some(tex) = &v.texture {
                        ui.painter().image(
                            tex.id(),
                            rect,
                            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                            Color32::WHITE,
                        );
                    } else if v.status.is_empty() {
                        ui.centered_and_justified(|ui| {
                            ui.label(if self.start.is_none() && self.resolve.is_none() {
                                "Paused"
                            } else {
                                "Loading video..."
                            })
                        });
                    }
                    if !v.status.is_empty() {
                        ui.label(&v.status);
                        if self.theme.action_button(ui, "Retry video").clicked() {
                            streams::forget(&track.url);
                            v.prepare_at(&track.url, height)
                        }
                    }
                    if ui.rect_contains_pointer(rect) || ui.input(|i|i.pointer.primary_down()) {
                        let levels=[144u32,240,360,480,720,1080,1440,2160];
                        let mut step=levels.iter().position(|h|*h==height).unwrap_or(2);
                        let strip=Rect::from_min_size(rect.left_bottom()-vec2(0.,32.),vec2((rect.width()-22.).min(232.),32.));
                        ui.painter().rect_filled(strip,5.,bar);
                        ui.scope_builder(UiBuilder::new().max_rect(strip.shrink(4.)).layout(Layout::left_to_right(Align::Center)),|ui|{
                            ui.spacing_mut().slider_width=(strip.width()-74.).max(40.);
                            let response=ui.add(Slider::new(&mut step,0..=7).show_value(false));
                            ui.colored_label(fg,format!("{}p",levels[step]));
                            if response.changed(){quality=Some(levels[step]);}
                        });
                    }
                    let grip = Rect::from_min_size(rect.max - vec2(18., 18.), vec2(18., 18.));
                    let resize = ui
                        .interact(grip, Id::new("resize-video"), Sense::drag())
                        .on_hover_cursor(CursorIcon::ResizeNwSe);
                    if resize.drag_started() {
                        c.send_viewport_cmd(ViewportCommand::BeginResize(
                            ResizeDirection::SouthEast,
                        ))
                    }
                    ui.painter().line_segment(
                        [grip.left_bottom(), grip.right_top()],
                        Stroke::new(2.0_f32, bar),
                    );
                });
        });
        let data = &mut self.theme.data["video_panel"];
        if let Some(h)=quality {
            let w=((h*16/9)+1)&!1;
            data["res_h"]=h.into(); data["res_w"]=w.into();
            self.settings.data["quality"]["res_h"]=h.into();
            self.settings.data["quality"]["res_w"]=w.into();
            self.settings.changed=Some(Instant::now());
            self.editor.sync_quality(data);
        }
        let mut changed = false;
        if let Some((at, dims, reference)) = geometry {
            for (k, value) in [("dx", at.x), ("dy", at.y), ("w", dims.x), ("h", dims.y)] {
                let n = value.round() as i64;
                data[k] = n.into();
            }
            self.settings.data["shared_video_layout"]=serde_json::json!({
                "width":reference.x, "height":reference.y,
                "dx":data["dx"],"dy":data["dy"],"w":data["w"],"h":data["h"]
            });
            changed=true;
        }
        if !visible {
            self.video_initial = None;
            data["visible"] = false.into();
            v.stop();
            changed = true
        }
        if changed {
            self.save_video()
        }
    }
}
#[cfg(test)]
impl Video {
    pub fn has_frame(&self) -> bool {
        self.texture.is_some()
    }
}
