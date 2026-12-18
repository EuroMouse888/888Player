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
        .with_title(title)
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
            Window::new(title)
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
        player: Player,
        started: Instant,
        count: Arc<AtomicUsize>,
    }
    impl eframe::App for Check {
        fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
            self.player.update(ctx, frame);
            let n = ctx.input(|i| i.raw.viewports.len());
            if self.player.video.has_frame() && {
                let name = format!("Local test   [{}p]", self.player.theme.height());
                let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
                unsafe {
                    use windows_sys::Win32::UI::WindowsAndMessaging::*;
                    let window = FindWindowW(std::ptr::null(), wide.as_ptr());
                    !window.is_null()
                        && self.player.owner != 0
                        && GetWindow(window, GW_OWNER) as isize == self.player.owner
                }
            } {
                self.count.fetch_max(n, Ordering::Relaxed);
            }
            if self.started.elapsed() > Duration::from_secs(5) {
                ctx.send_viewport_cmd(ViewportCommand::Close)
            }
            ctx.request_repaint_after(Duration::from_millis(40));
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
            p.theme = theme::Theme::active();
            p.theme.data["video_panel"]["visible"] = true.into();
            p.custom = true;
            p.editor.video_tab();
            p.queue.push(Track {
                title: "Local test".into(),
                url: name,
                len: 9.,
                ..Default::default()
            });
            p.details = p.queue.first().cloned();
            p.play(0);
            Ok(Box::new(Check {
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
    assert!(n >= 4);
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
        let (x,y,w,h)=(origin.x+px(r.min.x),origin.y+px(r.min.y),px(r.width()),px(r.height()));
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
