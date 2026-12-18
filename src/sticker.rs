use super::*;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => HTCAPTION as isize,
        WM_CLOSE => 0,
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}
#[derive(Default)]
pub struct Sticker {
    handle: usize,
    location: Option<Pos2>,
    size: [usize; 2],
    visible: bool,
}
impl Drop for Sticker {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe {
                DestroyWindow(self.handle as HWND);
            }
        }
    }
}
fn bgra(c: Color32) -> u32 {
    u32::from_le_bytes([c.b(), c.g(), c.r(), c.a()])
}
impl Sticker {
    pub fn hide(&mut self) {
        if self.visible {
            unsafe {
                ShowWindow(self.handle as HWND, SW_HIDE);
            }
            self.visible = false
        }
    }
    // All HWND and DC operations run on the GUI thread. UpdateLayeredWindow expects premultiplied BGRA.
    pub fn update(
        &mut self,
        owner: isize,
        expected: Pos2,
        size: Vec2,
        frame: Option<&ColorImage>,
    ) -> Option<Pos2> {
        let w = (size.x.round() as usize).clamp(1, 4096);
        let h = (size.y.round() as usize).clamp(1, 4096);
        unsafe {
            if self.handle == 0 {
                frame?;
                let name: Vec<u16> = "888PlayerStickerLayer\0".encode_utf16().collect();
                let instance = GetModuleHandleW(null());
                let class = WNDCLASSW {
                    lpfnWndProc: Some(procedure),
                    hInstance: instance,
                    lpszClassName: name.as_ptr(),
                    hCursor: LoadCursorW(null_mut(), IDC_SIZEALL),
                    ..Default::default()
                };
                RegisterClassW(&class);
                self.handle = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    name.as_ptr(),
                    null(),
                    WS_POPUP,
                    expected.x as i32,
                    expected.y as i32,
                    w as i32,
                    h as i32,
                    owner as HWND,
                    null_mut(),
                    instance,
                    null(),
                ) as usize;
                if self.handle == 0 {
                    return None;
                }
            }
            let hwnd = self.handle as HWND;
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r) == 0 {
                return None;
            }
            let actual = pos2(r.left as f32, r.top as f32);
            let moved = actual.distance(expected) > 1.5
                && self.location.is_some_and(|p| p.distance(actual) > 1.5);
            let dest = if moved { actual } else { expected.round() };
            let pt = POINT {
                x: dest.x as i32,
                y: dest.y as i32,
            };
            if let Some(img) = frame {
                let dc = CreateCompatibleDC(null_mut());
                if dc.is_null() {
                    return None;
                }
                let mut info = BITMAPINFO::default();
                info.bmiHeader = BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                };
                let mut bits = null_mut();
                let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
                if bmp.is_null() || bits.is_null() {
                    DeleteDC(dc);
                    return None;
                }
                let dst = std::slice::from_raw_parts_mut(bits.cast::<u32>(), w * h);
                for y in 0..h {
                    let line = y * img.size[1] / h * img.size[0];
                    for x in 0..w {
                        dst[y * w + x] = bgra(img.pixels[line + x * img.size[0] / w]);
                    }
                }
                let old = SelectObject(dc, bmp);
                let blend = BLENDFUNCTION {
                    BlendOp: 0,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let ok = UpdateLayeredWindow(
                    hwnd,
                    null_mut(),
                    &pt,
                    &SIZE {
                        cx: w as i32,
                        cy: h as i32,
                    },
                    dc,
                    &POINT::default(),
                    0,
                    &blend,
                    ULW_ALPHA,
                );
                SelectObject(dc, old);
                DeleteObject(bmp);
                DeleteDC(dc);
                if ok == 0 {
                    return None;
                }
                self.size = [w, h];
            } else if actual != dest {
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    pt.x,
                    pt.y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            if !self.visible && self.size[0] > 0 {
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                self.visible = true
            }
            self.location = Some(dest);
            moved.then_some(dest)
        }
    }
}
#[test]
fn alpha() {
    assert_eq!(bgra(Color32::TRANSPARENT), 0);
    assert_eq!(
        bgra(Color32::from_rgba_premultiplied(80, 40, 20, 128)).to_le_bytes(),
        [20, 40, 80, 128]
    );
}

#[test]
fn owned_popups_follow_minimize() {
    unsafe {
        let class: Vec<u16> = "STATIC".encode_utf16().chain([0]).collect();
        let title = format!("888Player-ownership-{}", std::process::id());
        let name: Vec<u16> = title.encode_utf16().chain([0]).collect();
        let make = |text| {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class.as_ptr(),
                text,
                WS_POPUP,
                -2000,
                -2000,
                48,
                48,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        let owner = make(null());
        let video = make(name.as_ptr());
        assert!(!owner.is_null() && !video.is_null());
        ShowWindow(owner, SW_SHOWNOACTIVATE);
        ShowWindow(video, SW_SHOWNOACTIVATE);
        desktop::follow(owner as isize);
        assert!(desktop::own_video(owner as isize, &title));
        let mut sticker = Sticker::default();
        sticker.update(
            owner as isize,
            pos2(-2000., -2000.),
            Vec2::splat(12.),
            Some(&ColorImage::new([2, 2], Color32::WHITE)),
        );
        let popups = [sticker.handle as HWND, video];
        for h in popups {
            assert_eq!(GetWindow(h, GW_OWNER), owner);
            assert_eq!(GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
            assert_ne!(IsWindowVisible(h), 0);
        }
        SetWindowPos(
            owner,
            null_mut(),
            -1935,
            -1960,
            0,
            0,
            SWP_NOZORDER | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        for h in popups {
            let mut rect = RECT::default();
            GetWindowRect(h, &mut rect);
            assert_eq!((rect.left, rect.top), (-1935, -1960));
        }
        ShowWindow(owner, SW_MINIMIZE);
        for h in popups {
            assert_eq!(IsWindowVisible(h), 0);
        }
        ShowWindow(owner, SW_RESTORE);
        for h in popups {
            assert_ne!(IsWindowVisible(h), 0);
        }
        let layout = video::Placement {
            reference: vec2(1000., 600.),
            offset: vec2(600., 100.),
            size: vec2(400., 240.),
        };
        desktop::layout_video(owner as isize, layout, 1., false);
        for (w,h,dx,dy,vw,vh) in [(1000,600,600,100,400,240),(1500,900,900,150,600,360),(1000,600,600,100,400,240)] {
            SetWindowPos(owner,null_mut(),-3000,-2000,w,h,SWP_NOZORDER|SWP_NOACTIVATE);
            let mut r = RECT::default();
            GetWindowRect(video,&mut r);
            assert_eq!((r.left,r.top,r.right-r.left,r.bottom-r.top),(-3000+dx,-2000+dy,vw,vh));
        }
        drop(sticker);
        DestroyWindow(video);
        DestroyWindow(owner);
    }
}
