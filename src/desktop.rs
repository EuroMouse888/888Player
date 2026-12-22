use super::*;
pub fn dialog(
    ctx: &Context,
    title: &str,
    open: &mut bool,
    size: [f32; 2],
    content: impl FnOnce(&mut Ui),
) {
    if !*open {
        return;
    }
    let id = ViewportId::from_hash_of(("dialog", title));
    let builder = ViewportBuilder::default()
        .with_title(tr(title))
        .with_inner_size(size)
        .with_min_inner_size([300., 140.]);
    let font_size = ctx
        .data(|d| d.get_temp::<u32>(Id::new("settings_font_size")))
        .unwrap_or(14);
    let mut draw = Some(move |ui: &mut Ui| {
        if matches!(
            title,
            "Customize" | "Video settings" | "Google account" | "Last.fm scrobbling"
        ) {
            for (style, font) in &mut ui.style_mut().text_styles {
                font.size = font_size as f32
                    * match style {
                        TextStyle::Heading => 1.3,
                        TextStyle::Small => 0.85,
                        _ => 1.0,
                    };
            }
        }
        content(ui);
    });
    ctx.show_viewport_immediate(id, builder, |child, class| {
        let Some(render) = draw.take() else { return };
        if class == ViewportClass::Embedded {
            Window::new(tr(title))
                .id(Id::new(("dialog", title)))
                .open(open)
                .default_size(size)
                .vscroll(true)
                .show(child, render);
        } else {
            if child.input(|i| i.viewport().close_requested()) {
                *open = false;
                return;
            }
            CentralPanel::default()
                .frame(
                    Frame::central_panel(&child.style())
                        .fill(child.style().visuals.window_fill())
                        .inner_margin(14.),
                )
                .show(child, |ui| {
                    ScrollArea::vertical().show(ui, render);
                });
        }
    });
}
#[cfg(target_os="linux")]
pub use crate::linux::desktop::*;
#[cfg(windows)]
pub use native::*;
#[cfg(windows)]
mod native {
use super::*;
pub fn origin(ctx: &Context) -> Pos2 {
    if let Some(pt) = ANCHOR
        .get()
        .map(|(_, x, y)| pos2(x as f32, y as f32) / ctx.pixels_per_point())
    {
        return pt;
    }
    ctx.input(|i| i.viewport().inner_rect.map(|r| r.min))
        .unwrap_or(Pos2::ZERO)
}
pub fn font_fallbacks(fonts: &mut FontDefinitions) {
    let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:/Windows".into()))
        .join("Fonts");
    for name in [
        "segoeui.ttf",
        "seguisym.ttf",
        "seguiemj.ttf",
        "msgothic.ttc",
        "msyh.ttc",
        "malgun.ttf",
        "simsun.ttc",
        "Nirmala.ttf",
        "LeelawUI.ttf",
        "ebrima.ttf",
    ] {
        if let Ok(bytes) = std::fs::read(dir.join(name)) {
            fonts
                .font_data
                .insert(name.into(), FontData::from_owned(bytes));
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                fonts.families.entry(family).or_default().push(name.into());
            }
        }
    }
}
#[test]
fn multilingual_titles() {
    let ctx = Context::default();
    let mut fonts = FontDefinitions::default();
    font_fallbacks(&mut fonts);
    ctx.set_fonts(fonts);
    let _ = ctx.run(RawInput::default(), |ctx| {
        ctx.fonts(|f| {
            for ch in "サーチライト日本語中文한글Ж".chars() {
                assert!(f.has_glyph(&FontId::proportional(17.), ch), "Missing {ch}")
            }
        })
    });
}
#[test]
#[ignore = "Uses a native Windows desktop"]
fn native_windows() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    use winit::platform::windows::EventLoopBuilderExtWindows;
    struct Check {
        click: u8,
        clicked: Option<Instant>,
        window: isize,
        online: bool,
        phase: u8,
        player: Player,
        started: Instant,
        count: Arc<AtomicUsize>,
    }
    impl eframe::App for Check {
        fn raw_input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
            if self.click >= 3 || input.viewport_id != ViewportId::ROOT { return; }
            let row = match self.phase {3 => 1usize, 4 => 0, 5 => 2, _ => 0};
            let Some(rect) = ctx.data(|d| d.get_temp::<Rect>(Id::new(("test-cover",row)))) else {return};
            let pos = rect.center();
            input.events.push(Event::PointerMoved(pos));
            if self.click > 0 {
                input.events.push(Event::PointerButton { pos, button: PointerButton::Primary,
                    pressed: self.click == 1, modifiers: Modifiers::NONE });
            }
            self.click += 1;
            if self.click == 3 { self.clicked = Some(Instant::now()); }
        }
        fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
            if self.phase == 1 && VIDEO.get().0 == 0 {
                self.player.toggle_video();
                self.phase = 2;
            }
            self.player.update(ctx, frame);
            if self.player.pos() > 0. && self.player.index == match self.phase {3=>1,5=>2,_=>0} {
                if let Some(at) = self.clicked.take() {
                    println!("Single playlist cover click to first audio: {:?}", at.elapsed());
                }
            }
            let n = ctx.input(|i| i.raw.viewports.len());
            let video = VIDEO.get().0 as HWND;
            if self.phase >= 3 {
                assert_eq!(video as isize, self.window, "Video window disappeared during selection");
                assert!(self.player.loading() || self.player.start.is_some(), "{}", self.player.status);
            }
            if self.player.video.has_frame() && !video.is_null() && unsafe {
                let style = GetWindowLongPtrW(video, GWL_EXSTYLE) as u32;
                IsWindowVisible(video) != 0 && IsIconic(video) == 0
                    && GetWindow(video, GW_OWNER) == self.player.owner as HWND
                    && style & WS_EX_APPWINDOW == 0 && style & WS_EX_TOOLWINDOW != 0
            } {
                if self.phase == 0 {
                    self.player.toggle_video();
                    self.phase = 1;
                } else if self.phase < 5 && self.phase >= 2 && self.player.pos() > 0.4
                    && self.click == 3 && self.clicked.is_none() {
                    self.window = video as isize;
                    self.click = 0;
                    self.phase += 1;
                } else if self.phase == 5 && self.player.index == 2 && self.player.pos() > 1.
                    && self.click == 3 && self.clicked.is_none() {
                    if std::env::var_os("PLAYER888_TEST_GPU").is_some() {
                        assert!(gpu::both_rendered(), "Expected both GPU planes");
                    }
                    self.count.fetch_max(n, Ordering::Relaxed);
                }
            }
            if self.started.elapsed() > Duration::from_secs(if self.online { 90 } else { 15 })
                || self.count.load(Ordering::Relaxed) == 2 {
                ctx.send_viewport_cmd(ViewportCommand::Close)
            }
            if self.click < 3 { ctx.request_repaint(); }
        }
    }
    let file = std::env::temp_dir().join(format!("oyt-{}-windows.mp4", std::process::id()));
    let name = file.to_string_lossy().to_string();
    assert!(cmd("ffmpeg")
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=160x90:rate=10",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=stereo",
            "-t",
            "9",
            "-c:v",
            "mpeg4",
            "-c:a",
            "aac",
            &name
        ])
        .status()
        .unwrap()
        .success());
    let count = Arc::new(AtomicUsize::new(0));
    let observed = count.clone();
    let options = eframe::NativeOptions {
        event_loop_builder: Some(Box::new(|b| {
            b.with_any_thread(true);
        })),
        ..Default::default()
    };
    eframe::run_native(
        "888Player test",
        options,
        Box::new(move |_| {
            let mut p = Player::default();
            let online = std::env::var_os("PLAYER888_TEST_PUBLIC_VIDEO").is_some();
            p.volume = 0.;
            p.settings.data["windows_media"] = true.into();
            p.theme = theme::Theme::active();
            if std::env::var_os("PLAYER888_TEST_GPU").is_some() {
                p.theme.movie_path=Some(name.clone().into());
            }
            p.theme.data["video_panel"]["visible"] = true.into();
            p.queue.push(Track {
                title: "Local test".into(),
                url: if online {format!("{}jNQXAC9IVRw",music::VIDEO)} else {name},
                len: if online {19.} else {9.},
                ..Default::default()
            });
            p.results = p.queue.clone();
            let mut other = p.results[0].clone();
            other.title = "Second selection".into();
            if online {
                other.url = format!("{}aqz-KE-bpKQ",music::VIDEO);
                other.len = 596.;
            }
            p.results.push(other);
            let mut third = p.results[0].clone();
            third.title = "Third selection".into();
            if online {
                third.url = format!("{}YE7VzlLtp-4",music::VIDEO);
                third.len = 596.;
            }
            p.results.push(third);
            p.queue.clear();
            p.section = "VLPLtest".into();
            p.show_queue = false;
            Ok(Box::new(Check {
                click: 0,
                clicked: None,
                window: 0,
                online,
                phase: 0,
                player: p,
                started: Instant::now(),
                count,
            }))
        }),
    )
    .unwrap();
    let _ = std::fs::remove_file(file);
    let n = observed.load(Ordering::Relaxed);
    println!("Native viewports with decoded video: {n}");
    assert_eq!(n, 2);
}

// eframe creates the secondary HWND. Only attach the matching top-level
// window from our own UI thread. Windows then manages stacking and minimize.
pub fn own_video(owner: isize, title: &str) -> bool {
    use std::ptr::null_mut;
    use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
    if owner == 0 {
        return false;
    }
    let root = owner as HWND;
    let cached = VIDEO.get().0 as HWND;
    if !cached.is_null()
        && unsafe {
            GetWindow(cached, GW_OWNER) == root
                && GetWindowThreadProcessId(cached, null_mut())
                    == GetWindowThreadProcessId(root, null_mut())
        }
    {
        return true;
    }
    let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
    unsafe {
        let thread = GetWindowThreadProcessId(root, null_mut());
        if thread == 0 {
            return false;
        }
        let mut candidate = null_mut();
        loop {
            candidate = FindWindowExW(null_mut(), candidate, std::ptr::null(), title.as_ptr());
            if candidate.is_null() {
                return false;
            }
            if candidate == root || GetWindowThreadProcessId(candidate, null_mut()) != thread {
                continue;
            }
            if GetWindow(candidate, GW_OWNER) != root {
                SetWindowLongPtrW(candidate, GWLP_HWNDPARENT, owner);
            }
            if GetWindow(candidate, GW_OWNER) == root {
                // Keep a movable top-level video without a second taskbar button.
                let style = GetWindowLongPtrW(candidate, GWL_EXSTYLE) as u32;
                let tool = (style & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW;
                if style != tool {
                    SetWindowLongPtrW(candidate, GWL_EXSTYLE, tool as isize);
                    SetWindowPos(candidate, null_mut(), 0, 0, 0, 0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
                }
                if SetWindowSubclass(candidate, Some(video_move), 2, 0) == 0 {return false;}
                MANUAL.set(false);
                LAYOUT.set(None);
                VIDEO.set((candidate as isize, false));
                return true;
            }
            return false;
        }
    }
}

// The native move loop may run while rendering is suspended. Keep only HWNDs
// and physical pixel positions here, never a borrowed Player or egui context.
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::ClientToScreen,
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};
thread_local! {
static ANCHOR:std::cell::Cell<Option<(isize,i32,i32)>>=const{std::cell::Cell::new(None)};
static VIDEO:std::cell::Cell<(isize,bool)>=const{std::cell::Cell::new((0,false))};
}
thread_local! {
    static LAYOUT:std::cell::Cell<Option<(video::Placement,f32)>>=const{std::cell::Cell::new(None)};
    static MANUAL:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
}
unsafe extern "system" fn video_move(hwnd:HWND,msg:u32,w:WPARAM,l:LPARAM,id:usize,_:usize)->LRESULT {
    if msg==WM_EXITSIZEMOVE && IsZoomed(hwnd)==0 && IsIconic(hwnd)==0 && !VIDEO.get().1 {
        MANUAL.set(true);
    } else if msg==WM_NCDESTROY {
        RemoveWindowSubclass(hwnd,Some(video_move),id);
        if VIDEO.get().0==hwnd as isize {
            VIDEO.set((0,false));
            LAYOUT.set(None);
            MANUAL.set(false);
        }
    }
    DefSubclassProc(hwnd,msg,w,l)
}

fn parent_bounds(root:HWND,dpi:f32)->Option<(POINT,Vec2)> {
    let mut origin=POINT::default();
    let mut bounds=RECT::default();
    unsafe {
        if IsIconic(root)!=0 || ClientToScreen(root,&mut origin)==0 || GetClientRect(root,&mut bounds)==0
            || bounds.right<1 || bounds.bottom<1 {return None}
    }
    Some((origin,vec2(bounds.right as f32,bounds.bottom as f32)/dpi))
}

fn fit_video(root:HWND) {
    let (handle,detached)=VIDEO.get();
    let child=handle as HWND;
    let Some((placement,dpi))=LAYOUT.get() else {return};
    if detached || child.is_null() || MANUAL.get() {return}
    unsafe {
        if GetWindow(child,GW_OWNER)!=root || IsZoomed(child)!=0 || IsIconic(child)!=0 {return}
        let Some((origin,parent))=parent_bounds(root,dpi) else {return};
        let r=placement.fit(parent);
        let px=|n:f32|(n*dpi).round() as i32;
        let (mut x,mut y,w,h)=(origin.x+px(r.min.x),origin.y+px(r.min.y),px(r.width()),px(r.height()));
        use windows_sys::Win32::Graphics::Gdi::{MonitorFromRect,MONITOR_DEFAULTTONULL};
        let bar=RECT{left:x,top:y,right:x+w,bottom:y+px(28.)};
        let parent_rect=RECT{left:origin.x,top:origin.y,right:origin.x+px(parent.x),bottom:origin.y+px(parent.y)};
        if MonitorFromRect(&bar,MONITOR_DEFAULTTONULL).is_null()
            && !MonitorFromRect(&parent_rect,MONITOR_DEFAULTTONULL).is_null() {
            x=origin.x+((px(parent.x)-w)/2).max(0);
            y=origin.y+((px(parent.y)-h)/2).max(0);
        }
        let mut old=RECT::default();
        if GetWindowRect(child,&mut old)!=0 && (old.left,old.top,old.right-old.left,old.bottom-old.top)!=(x,y,w,h) {
            SetWindowPos(child,std::ptr::null_mut(),x,y,w,h,SWP_NOACTIVATE|SWP_NOZORDER|SWP_NOOWNERZORDER);
        }
    }
}

pub fn layout_video(owner:isize,placement:video::Placement,dpi:f32,detached:bool)->Option<(Vec2,Vec2,Vec2)> {
    let (handle,was_detached)=VIDEO.get();
    VIDEO.set((handle,detached));
    let root=owner as HWND;
    if detached {MANUAL.set(false);return None}
    if MANUAL.replace(false) {
        let (origin,parent)=parent_bounds(root,dpi)?;
        let mut r=RECT::default();
        if unsafe{GetWindowRect(handle as HWND,&mut r)}!=0 {
            let at=vec2((r.left-origin.x) as f32,(r.top-origin.y) as f32)/dpi;
            let size=vec2((r.right-r.left) as f32,(r.bottom-r.top) as f32)/dpi;
            LAYOUT.set(Some((video::Placement{reference:parent,offset:at,size},dpi)));
            return Some((at,size,parent));
        }
    }
    if LAYOUT.replace(Some((placement,dpi)))!=Some((placement,dpi)) || was_detached {
        fit_video(root);
    }
    None
}
pub fn follow(owner: isize) {
    if owner == 0 || ANCHOR.get().is_some_and(|(id, _, _)| id == owner) {
        return;
    }
    unsafe {
        let hwnd = owner as HWND;
        let mut pt = POINT::default();
        if ClientToScreen(hwnd, &mut pt) != 0 && SetWindowSubclass(hwnd, Some(on_move), 1, 0) != 0 {
            ANCHOR.set(Some((owner, pt.x, pt.y)));
        }
    }
}
unsafe extern "system" fn shift_owned(window: HWND, param: LPARAM) -> i32 {
    let (root, dx, dy) = *(param as *const (isize, i32, i32));
    if GetWindow(window, GW_OWNER) != root as HWND
        || IsIconic(window) != 0
        || IsZoomed(window) != 0
        || (VIDEO.get().0 == window as isize && (VIDEO.get().1 || LAYOUT.get().is_some()))
    {
        return 1;
    }
    let mut rect = RECT::default();
    if GetWindowRect(window, &mut rect) != 0 {
        SetWindowPos(
            window,
            std::ptr::null_mut(),
            rect.left.saturating_add(dx),
            rect.top.saturating_add(dy),
            0,
            0,
            SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER,
        );
    }
    1
}
unsafe extern "system" fn on_move(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        RemoveWindowSubclass(hwnd, Some(on_move), id);
        ANCHOR.set(None);
        VIDEO.set((0, false));
    } else if msg == WM_WINDOWPOSCHANGED && IsIconic(hwnd) == 0 {
        let mut pt = POINT::default();
        if ClientToScreen(hwnd, &mut pt) != 0 && pt.x > -30000 && pt.y > -30000 {
            if let Some((owner, x, y)) = ANCHOR.replace(Some((hwnd as isize, pt.x, pt.y))) {
                if owner == hwnd as isize && (x != pt.x || y != pt.y) {
                    let shift = (owner, pt.x.saturating_sub(x), pt.y.saturating_sub(y));
                    EnumThreadWindows(
                        GetWindowThreadProcessId(hwnd, std::ptr::null_mut()),
                        Some(shift_owned),
                        &shift as *const _ as isize,
                    );
                }
            }
        }
        fit_video(hwnd);
    }
    DefSubclassProc(hwnd, msg, w, l)
}

}
