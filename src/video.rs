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
    recycle: Option<SyncSender<Vec<u8>>>,
    next: Option<(f32, Vec<u8>)>,
    texture: Option<TextureHandle>,
    nv12: bool,
    pixels: Option<std::sync::Arc<Vec<u8>>>,
    started: Option<Instant>,
    status: String,
    size: [usize; 2],
    fps: f32,
    display: Option<[usize; 2]>,
    resize_since: Option<Instant>,
    sampling: theme::Sampling,
    waiting: Option<Instant>,
    fallback: bool,
    refreshed: bool,
}
impl Drop for Video {
    fn drop(&mut self) {
        self.stop()
    }
}
#[test]
fn recycle_skipped_frames_without_losing_future_frames() {
    let mut video = Video::default();
    let (tx, rx) = sync_channel(3);
    let (recycle, free) = sync_channel(1);
    video.frames = Some(rx);
    video.recycle = Some(recycle);
    for i in 0..3 {
        tx.send((i as f32, vec![i; 3])).unwrap();
    }
    assert_eq!(video.due(1.), Some(vec![1; 3]));
    assert_eq!(free.try_recv().unwrap(), vec![0; 3]);
    assert_eq!(video.due(1.5), None);
    assert_eq!(video.due(2.), Some(vec![2; 3]));
    video.stop();
    assert!(matches!(free.try_recv(), Err(TryRecvError::Disconnected)));
}
fn video_source(link: &str, fallback: bool, height: u32) -> Result<String, String> {
    if link.starts_with(music::VIDEO) {
        if !fallback {
            return streams::lookup(link, height);
        }
        if music::signed_in_playback(){
            return streams::account_video(link,height);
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
    pub fn drives_repaint(&self) -> bool {
        self.frames.is_some() && self.fps >= 24. && self.next.is_some()
    }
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
        self.recycle = None;
        self.next = None;
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        self.started = None;
        self.waiting = None;
    }
    fn output_size(&self, theme:&theme::Theme)->[usize;2] {
        let w = theme.num("video_panel", "res_w", 640.).clamp(120., 3840.) as usize;
        let h = theme.num("video_panel", "res_h", 360.).clamp(90., 2160.) as usize;
        let [dw,dh]=self.display.unwrap_or([w,h]);
        // The viewport stretches the frame to its actual physical pixel size.
        // Keep the selected source quality and avoid transferring invisible pixels.
        [w.min((dw.max(120)+1)&!1),h.min((dh.max(90)+1)&!1)]
    }
    fn decode(&mut self, start: Instant, at: f32, theme: &theme::Theme) {
        let [w,h]=self.output_size(theme);
        self.resize_since=None;
        if self.size!=[w,h] {self.pixels=None;}
        let limit = theme.num("video_panel", "fps", 60.).clamp(1., 60.);
        let fps = streams::source_fps(&self.url, &self.source).unwrap_or(limit).min(limit);
        self.fps = fps;
        self.nv12 = gpu::available() && w%2==0 && h%2==0;
        let (fmt,bytes,colors) = if self.nv12 {
            ("nv12",w*h*3/2,":out_range=tv:out_color_matrix=bt601")
        } else { ("rgb24",w*h*3,"") };
        let filter = format!("fps={fps},scale={w}:{h}:flags=fast_bilinear{colors},setsar=1");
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
                fmt,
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
        let (tx, rx) = sync_channel(if w*h>1920*1080 {1} else {2});
        // A fresh return channel per decoder keeps buffers tied to its resolution.
        let (recycle, free) = sync_channel(1);
        self.recycle = Some(recycle);
        self.frames = Some(rx);
        self.child = Some(child);
        std::thread::spawn(move || {
            for i in 0u64.. {
                let mut buf = free.try_recv().unwrap_or_else(|_| vec![0u8; bytes]);
                if pipe.read_exact(&mut buf).is_err() {
                    break;
                }
                if tx.send((at + i as f32 / fps, buf)).is_err() {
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
            if let Some(skipped) = latest.replace(data) {
                self.recycle_frame(skipped);
            }
        }
        latest
    }
    fn recycle_frame(&self, buf: Vec<u8>) {
        if let Some(tx) = &self.recycle {
            let _ = tx.try_send(buf);
        }
    }
    fn failed(&mut self, msg: String) {
        if streams::verification_required(&msg) || msg.starts_with("YouTube session:") {
            self.stop();
            self.resolve=None;
            self.source.clear();
            self.status=if streams::verification_required(&msg){streams::VERIFY.into()}else{msg};
        } else if self.url.starts_with(music::VIDEO) && !self.refreshed && self.fallback {
            self.refreshed=true;
            streams::forget(&self.url);
            streams::trace("video_refresh");
            self.resolve_stream(false)
        } else if !self.fallback && self.url.starts_with(music::VIDEO) {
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
        if let Some(result) = self.resolve.as_ref().and_then(|r| match r.try_recv(){
            Ok(result)=>Some(result),
            Err(TryRecvError::Disconnected)=>Some(Err("Video lookup interrupted".into())),
            Err(TryRecvError::Empty)=>None
        }) {
            self.resolve = None;
            self.waiting = None;
            match result {
                Ok(s) => self.source = s,
                Err(e) => self.failed(e),
            }
        }
        if self.nv12 && !gpu::available() {
            self.stop();
            self.pixels = None;
            self.nv12 = false;
        }
        if self.started.is_some() && start.is_some() && self.waiting.is_none()
            && self.child.is_some() && self.output_size(theme)!=self.size {
            if self.resize_since.get_or_insert_with(Instant::now).elapsed()>=Duration::from_millis(750){
                self.stop();
            }
        }else{self.resize_since=None;}
        if self.started.is_none() && !self.source.is_empty() {
            if let Some(t) = start {
                self.decode(t, position, theme)
            }
        }
        if let Some(buf) = self.due(position) {
            self.waiting = None;
            if self.nv12 {
                self.texture = None;
                if let Some(old) = self.pixels.replace(std::sync::Arc::new(buf))
                    .and_then(std::sync::Arc::into_inner) { self.recycle_frame(old); }
            } else {
            self.pixels = None;
            let [w,h] = self.display.unwrap_or(self.size);
            self.sampling.configure(self.size, ((w as u64) << 32) | h as u64);
            let frame = self.sampling.image(|i| {
                let p = &buf[3*i..3*i+3];
                Color32::from_rgb(p[0],p[1],p[2])
            });
            self.recycle_frame(buf);
            if let Some(tex) = &mut self.texture {
                tex.set(frame, TextureOptions::LINEAR)
            } else {
                self.texture = Some(ctx.load_texture("video", frame, TextureOptions::LINEAR))
            }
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
        if start.is_some() && self
            .waiting
            .is_some_and(|t| t.elapsed() > Duration::from_secs(if self.fallback || self.refreshed {18} else {8}))
        {
            self.failed("Video loading timed out".into())
        }
        if start.is_some() && self.frames.is_some() {
            let interval = 1. / self.fps.max(1.);
            let delay = self.next.as_ref().map_or(interval, |(at, _)| {
                (at - position).clamp(0.005, interval)
            });
            repaint_in(ctx, Duration::from_secs_f32(delay))
        } else if self.resolve.is_some(){
            repaint_in(ctx,Duration::from_millis(80))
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
    fn from_settings(layout: &Value, parent: Vec2) -> Self {
        let value = |key: &str, fallback: f32| layout[key].as_f64().map_or(fallback, |v| v as f32);
        let reference = vec2(value("width", parent.x), value("height", parent.y));
        Self {
            reference: if reference.x > 0. && reference.y > 0. { reference } else { parent.max(Vec2::splat(1.)) },
            offset: vec2(value("dx", 180.), value("dy", 100.)),
            size: vec2(value("w", 480.).clamp(180.,3840.), value("h",300.).clamp(120.,2160.)),
        }
    }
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
fn video_output_matches_visible_pixels(){
    let mut v=Video::default();
    let mut theme=theme::Theme::default();
    theme.data=serde_json::json!({"video_panel":{"res_w":640,"res_h":360}});
    for (display,expected) in [([384,261],[384,262]),([1920,1080],[640,360]),([640,240],[640,240])]{
        v.display=Some(display);
        assert_eq!(v.output_size(&theme),expected);
    }
}
#[test]
fn verification_stops_video_retries(){
    let mut v=Video::default();
    v.url=format!("{}testvideo01",music::VIDEO);
    for fallback in [false,true] {
        v.fallback=fallback;
        v.failed("Sign in to confirm you’re not a bot. Use --cookies".into());
        assert!(v.resolve.is_none() && !v.refreshed && v.waiting.is_none());
        assert_eq!(v.status,streams::VERIFY);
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
    pub(super) fn toggle_video(&mut self) {
        let show = self.theme.data["video_panel"]["visible"] != true;
        self.video_initial = None;
        self.video = Video::default();
        self.theme.data["video_panel"]["visible"] = show.into();
        self.save_video();
    }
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
        let pending = self.starting();
        let idle = self.audio.is_none() && !pending;
        let v = &mut self.video;
        let height = self.theme.height();
        if pending || idle {
            if v.url != track.url && !v.url.is_empty() { *v = Video::default(); }
            if idle && self.video_initial.is_none() { return; }
        } else {
            if v.url != track.url || v.height != height {
                v.prepare_at(&track.url, height)
            }
            if self.pending_seek.is_none() && self.seek_preview.is_none() {
                v.update(ctx, &self.theme, self.start, pos);
            }
            if v.source.is_empty() && v.resolve.is_none() && v.status.is_empty() {
                if self.video_initial.is_none() { return; }
                v.status = "Audio only".into();
            }
        }

        let origin = desktop::origin(ctx);
        let parent=ctx.input(|i|i.viewport().inner_rect).unwrap_or_else(||ctx.screen_rect()).size();
        let placement=Placement::from_settings(&self.settings.data["shared_video_layout"], parent);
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
            .with_taskbar(false)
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
                    let px = rect.size() * c.pixels_per_point();
                    if px.x >= 120. && px.y >= 90. {
                        let display=[px.x.ceil() as usize,px.y.ceil() as usize];
                        if v.display!=Some(display) {
                            v.resize_since=None;
                            v.display=Some(display);
                        }
                    }
                    if let Some(data) = &v.pixels {
                        gpu::paint(ui.painter(),rect,1,v.size,data.clone());
                    } else if let Some(tex) = &v.texture {
                        ui.painter().image(
                            tex.id(),
                            rect,
                            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                            Color32::WHITE,
                        );
                    } else if v.status.is_empty() {
                        ui.centered_and_justified(|ui| {
                            ui.label(if self.manually_paused {
                                "Paused"
                            } else if idle && !self.playback_error.is_empty() {
                                self.playback_error.as_str()
                            } else if idle {
                                "Stopped"
                            } else if pending {
                                "Loading audio..."
                            } else {
                                "Loading video..."
                            })
                        });
                    }
                    if !v.status.is_empty() {
                        ui.label(crate::tr(&v.status));
                        if v.status != "Audio only" && self.theme.action_button(ui, crate::tr("Retry video")).clicked() {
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
        self.texture.is_some() || self.pixels.is_some()
    }
}
