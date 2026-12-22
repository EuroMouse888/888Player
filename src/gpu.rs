//! Upload NV12 planes once per decoded frame. The GL context is current only
//! inside the paint callback; both viewports share it.
use super::*;
use eframe::{
    egui_glow::CallbackFn,
    glow::{self as gl, HasContext},
};
use std::{
    cell::{Cell, RefCell},
    sync::Arc,
};

thread_local! {
    static ENABLED: Cell<bool> = const { Cell::new(false) };
    static FAILED: Cell<bool> = const { Cell::new(false) };
    static PLANES: RefCell<[Option<Planes>;2]> = RefCell::new([None,None]);
}
pub fn enable(gl: bool) {
    ENABLED.set(gl);
}
pub fn available() -> bool {
    ENABLED.get() && !FAILED.get()
}
#[cfg(test)]
pub fn both_rendered() -> bool {
    available()
        && PLANES.with_borrow(|planes| {
            planes
                .iter()
                .all(|p| p.as_ref().is_some_and(|p| p.size[0] > 0))
        })
}

struct Planes {
    program: gl::Program,
    vao: gl::VertexArray,
    textures: [gl::Texture; 2],
    size: [usize; 2],
    last: std::sync::Weak<Vec<u8>>,
}
impl Planes {
    unsafe fn new(g: &gl::Context) -> Option<Self> {
        let program = g.create_program().ok()?;
        for (kind, src) in [
            (
                gl::VERTEX_SHADER,
                "#version 330 core
                out vec2 uv;
                void main(){
                    vec2 p=vec2((gl_VertexID<<1)&2,gl_VertexID&2);
                    gl_Position=vec4(p*2.-1.,0.,1.);
                    uv=vec2(p.x,1.-p.y);
                }",
            ),
            (
                gl::FRAGMENT_SHADER,
                "#version 330 core
                in vec2 uv; out vec4 color;
                uniform sampler2D luma, chroma;
                void main(){
                    float y=(texture(luma,uv).r-16./255.)*1.164384;
                    vec2 c=texture(chroma,uv).rg-vec2(128./255.);
                    color=vec4(y+1.596027*c.y,y-.391762*c.x-.812968*c.y,y+2.017232*c.x,1.);
                }",
            ),
        ] {
            let shader = g.create_shader(kind).ok()?;
            g.shader_source(shader, src);
            g.compile_shader(shader);
            g.attach_shader(program, shader);
            g.delete_shader(shader);
        }
        g.link_program(program);
        if !g.get_program_link_status(program) {
            g.delete_program(program);
            return None;
        }
        let vao = g.create_vertex_array().ok()?;
        let textures = [g.create_texture().ok()?, g.create_texture().ok()?];
        g.use_program(Some(program));
        g.uniform_1_i32(g.get_uniform_location(program, "chroma").as_ref(), 1);
        Some(Self {
            program,
            vao,
            textures,
            size: [0, 0],
            last: Default::default(),
        })
    }
    unsafe fn draw(&mut self, g: &gl::Context, data: &Arc<Vec<u8>>, size: [usize; 2]) {
        let [w, h] = size;
        if w % 2 != 0 || h % 2 != 0 || data.len() != w * h * 3 / 2 {
            return;
        }
        let upload = self.last.as_ptr() != Arc::as_ptr(data);
        let (y, uv) = data.split_at(w * h);
        g.use_program(Some(self.program));
        g.bind_vertex_array(Some(self.vao));
        g.pixel_store_i32(gl::UNPACK_ALIGNMENT, 1);
        for (i, (bytes, format, internal)) in [(y, gl::RED, gl::R8), (uv, gl::RG, gl::RG8)]
            .into_iter()
            .enumerate()
        {
            g.active_texture(gl::TEXTURE0 + i as u32);
            g.bind_texture(gl::TEXTURE_2D, Some(self.textures[i]));
            let (width, height) = ((w >> i) as i32, (h >> i) as i32);
            if self.size != size {
                for param in [gl::TEXTURE_MIN_FILTER, gl::TEXTURE_MAG_FILTER] {
                    g.tex_parameter_i32(gl::TEXTURE_2D, param, gl::LINEAR as i32);
                }
                for param in [gl::TEXTURE_WRAP_S, gl::TEXTURE_WRAP_T] {
                    g.tex_parameter_i32(gl::TEXTURE_2D, param, gl::CLAMP_TO_EDGE as i32);
                }
                g.tex_image_2d(
                    gl::TEXTURE_2D,
                    0,
                    internal as i32,
                    width,
                    height,
                    0,
                    format,
                    gl::UNSIGNED_BYTE,
                    Some(bytes),
                );
            } else if upload {
                g.tex_sub_image_2d(
                    gl::TEXTURE_2D,
                    0,
                    0,
                    0,
                    width,
                    height,
                    format,
                    gl::UNSIGNED_BYTE,
                    gl::PixelUnpackData::Slice(bytes),
                );
            }
        }
        self.size = size;
        self.last = Arc::downgrade(data);
        g.draw_arrays(gl::TRIANGLES, 0, 3);
        #[cfg(test)]
        assert_eq!(g.get_error(), gl::NO_ERROR);
        g.bind_texture(gl::TEXTURE_2D, None);
        g.active_texture(gl::TEXTURE0);
        g.pixel_store_i32(gl::UNPACK_ALIGNMENT, 4);
        g.bind_vertex_array(None);
    }
}
pub fn paint(p: &Painter, rect: Rect, slot: usize, size: [usize; 2], data: Arc<Vec<u8>>) {
    p.add(PaintCallback {
        rect,
        callback: Arc::new(CallbackFn::new(move |_, painter| {
            PLANES.with_borrow_mut(|planes| unsafe {
                let g = painter.gl();
                if planes[slot].is_none() {
                    planes[slot] = Planes::new(g);
                }
                if let Some(state) = &mut planes[slot] {
                    state.draw(g, &data, size);
                } else {
                    FAILED.set(true);
                }
            });
        })),
    });
}
