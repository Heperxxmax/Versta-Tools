use eframe::{
    egui::{self, Area, Color32, Modal},
    egui_glow::{CallbackFn, Painter},
    glow::{self, HasContext},
};
use std::sync::{Arc, Mutex};

const MAX_TAP_PAIRS: usize = 12;
const BLUR_SIGMA_POINTS: f32 = 2.2;

const VERTEX_SHADER: &str = "
    out vec2 uv;
    void main() {
        uv = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
        gl_Position = vec4(uv * 2.0 - 1.0, 0.0, 1.0);
    }
";

const FRAGMENT_SHADER: &str = "
    in vec2 uv;
    out vec4 color;
    uniform sampler2D scene;
    uniform vec2 texel_step;
    uniform vec2 taps[MAX_TAP_PAIRS];
    uniform int tap_count;
    uniform float center_weight;
    void main() {
        color = texture(scene, uv) * center_weight;
        for (int i = 0; i < tap_count; ++i) {
            vec2 offset = texel_step * taps[i].x;
            color += (texture(scene, uv - offset) + texture(scene, uv + offset)) * taps[i].y;
        }
    }
";

struct Kernel {
    center: f32,
    pairs: [[f32; 2]; MAX_TAP_PAIRS],
    count: usize,
}

impl Kernel {
    fn gaussian(sigma: f32) -> Self {
        let sigma = sigma.min((MAX_TAP_PAIRS * 2) as f32 / 3.0);
        let mut kernel = Self {
            center: 1.0,
            pairs: [[0.0; 2]; MAX_TAP_PAIRS],
            count: 0,
        };
        // A bilinear sample between two texels gives their weighted sum with one fetch.
        let pair_count = ((3.0 * sigma).ceil() as usize).div_ceil(2);
        let mut sum = 1.0;
        for (index, pair) in kernel.pairs.iter_mut().take(pair_count).enumerate() {
            let first = (2 * index + 1) as f32;
            let weight_a = (-0.5 * (first / sigma).powi(2)).exp();
            let weight_b = (-0.5 * ((first + 1.0) / sigma).powi(2)).exp();
            let weight = weight_a + weight_b;
            if weight == 0.0 {
                break;
            }
            *pair = [first + weight_b / weight, weight];
            sum += 2.0 * weight;
            kernel.count += 1;
        }
        kernel.center /= sum;
        for pair in &mut kernel.pairs[..kernel.count] {
            pair[1] /= sum;
        }
        kernel
    }
}

#[derive(Default)]
pub struct Backdrop(Option<Arc<Mutex<Blur>>>);

impl Backdrop {
    pub fn new(gl: &glow::Context) -> Self {
        match Blur::new(gl) {
            Ok(blur) => Self(Some(Arc::new(Mutex::new(blur)))),
            Err(error) => {
                eprintln!("Could not initialize dialog blur: {error}");
                Self::default()
            }
        }
    }

    pub fn modal(&self, ctx: &egui::Context, area: Area, opacity: f32) -> Modal {
        if let Some(blur) = &self.0 {
            if opacity > 0.0 {
                let blur = Arc::clone(blur);
                ctx.layer_painter(area.layer()).add(egui::PaintCallback {
                    rect: ctx.viewport_rect(),
                    callback: Arc::new(CallbackFn::new(move |info, painter| {
                        if let Ok(mut blur) = blur.lock() {
                            blur.paint(
                                painter,
                                info.screen_size_px,
                                info.pixels_per_point,
                                opacity,
                            );
                        }
                    })),
                });
            }
        }
        Modal::new(area.layer().id)
            .area(area.fade_in(false))
            .backdrop_color(Color32::from_black_alpha((42.0 * opacity) as u8))
    }

    pub fn destroy(&mut self, gl: &glow::Context) {
        if let Some(blur) = self.0.take() {
            if let Ok(blur) = blur.lock() {
                // eframe calls this before releasing the current context.
                unsafe {
                    blur.scene.destroy(gl);
                    blur.horizontal.destroy(gl);
                    gl.delete_vertex_array(blur.vertices);
                    gl.delete_program(blur.program);
                }
            }
        }
    }
}

struct Blur {
    program: glow::Program,
    vertices: glow::VertexArray,
    scene: Surface,
    horizontal: Surface,
    size: [u32; 2],
    texel_step: Option<glow::UniformLocation>,
    taps: Option<glow::UniformLocation>,
    tap_count: Option<glow::UniformLocation>,
    center_weight: Option<glow::UniformLocation>,
}

struct Surface {
    texture: glow::Texture,
    framebuffer: glow::Framebuffer,
}

impl Surface {
    unsafe fn new(gl: &glow::Context) -> Result<Self, String> {
        let texture = gl.create_texture()?;
        let framebuffer = gl
            .create_framebuffer()
            .inspect_err(|_| gl.delete_texture(texture))?;
        Ok(Self {
            texture,
            framebuffer,
        })
    }

    unsafe fn allocate(&self, gl: &glow::Context, width: i32, height: i32) -> bool {
        gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            width,
            height,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(None),
        );
        for (parameter, value) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, value as i32);
        }
        gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(self.framebuffer));
        gl.framebuffer_texture_2d(
            glow::DRAW_FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::TEXTURE_2D,
            Some(self.texture),
            0,
        );
        gl.check_framebuffer_status(glow::DRAW_FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE
    }

    unsafe fn destroy(&self, gl: &glow::Context) {
        gl.delete_framebuffer(self.framebuffer);
        gl.delete_texture(self.texture);
    }
}

impl Blur {
    fn new(gl: &glow::Context) -> Result<Self, String> {
        if gl.version().major < 3 {
            return Err("OpenGL 3 or OpenGL ES 3 is required".into());
        }
        let program = link_program(gl)?;
        // The GL context is current during app creation.
        unsafe {
            let vertices = gl
                .create_vertex_array()
                .inspect_err(|_| gl.delete_program(program))?;
            let scene = Surface::new(gl).inspect_err(|_| {
                gl.delete_vertex_array(vertices);
                gl.delete_program(program);
            })?;
            let horizontal = Surface::new(gl).inspect_err(|_| {
                scene.destroy(gl);
                gl.delete_vertex_array(vertices);
                gl.delete_program(program);
            })?;
            Ok(Self {
                program,
                vertices,
                scene,
                horizontal,
                size: [0, 0],
                texel_step: gl.get_uniform_location(program, "texel_step"),
                taps: gl.get_uniform_location(program, "taps[0]"),
                tap_count: gl.get_uniform_location(program, "tap_count"),
                center_weight: gl.get_uniform_location(program, "center_weight"),
            })
        }
    }

    fn paint(&mut self, painter: &Painter, size: [u32; 2], pixels_per_point: f32, opacity: f32) {
        if size.contains(&0)
            || size
                .iter()
                .any(|&side| side as usize > painter.max_texture_side())
        {
            return;
        }
        let kernel = Kernel::gaussian(BLUR_SIGMA_POINTS * pixels_per_point * opacity);
        if kernel.count == 0 {
            return;
        }
        let gl = painter.gl();
        let target = painter.intermediate_fbo();
        let [width, height] = size.map(|side| side as i32);
        // The callback runs between egui paint commands with its GL context current.
        unsafe {
            if self.size != size {
                if !self.scene.allocate(gl, width, height)
                    || !self.horizontal.allocate(gl, width, height)
                {
                    gl.bind_framebuffer(glow::FRAMEBUFFER, target);
                    self.size = [0, 0];
                    return;
                }
                self.size = size;
            }
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, target);
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(self.scene.framebuffer));
            gl.disable(glow::SCISSOR_TEST);
            gl.blit_framebuffer(
                0,
                0,
                width,
                height,
                0,
                0,
                width,
                height,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
            // egui restores the blend state, program, and vertex array after this callback.
            gl.disable(glow::BLEND);
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.vertices));
            gl.uniform_1_f32(self.center_weight.as_ref(), kernel.center);
            gl.uniform_1_i32(self.tap_count.as_ref(), kernel.count as i32);
            gl.uniform_2_f32_slice(
                self.taps.as_ref(),
                kernel.pairs[..kernel.count].as_flattened(),
            );

            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(self.horizontal.framebuffer));
            gl.bind_texture(glow::TEXTURE_2D, Some(self.scene.texture));
            gl.uniform_2_f32(self.texel_step.as_ref(), 1.0 / width as f32, 0.0);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            gl.bind_framebuffer(glow::FRAMEBUFFER, target);
            gl.enable(glow::SCISSOR_TEST);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.horizontal.texture));
            gl.uniform_2_f32(self.texel_step.as_ref(), 0.0, 1.0 / height as f32);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
    }
}

fn link_program(gl: &glow::Context) -> Result<glow::Program, String> {
    let version = if gl.version().is_embedded {
        "#version 300 es\nprecision highp float;\n"
    } else if (gl.version().major, gl.version().minor) >= (3, 2) {
        "#version 150\n"
    } else {
        "#version 130\n"
    };
    unsafe {
        let program = gl.create_program()?;
        let result = (|| {
            for (kind, source) in [
                (glow::VERTEX_SHADER, VERTEX_SHADER),
                (glow::FRAGMENT_SHADER, FRAGMENT_SHADER),
            ] {
                let shader = gl.create_shader(kind)?;
                gl.shader_source(
                    shader,
                    &format!("{version}#define MAX_TAP_PAIRS {MAX_TAP_PAIRS}\n{source}"),
                );
                gl.compile_shader(shader);
                if !gl.get_shader_compile_status(shader) {
                    let error = gl.get_shader_info_log(shader);
                    gl.delete_shader(shader);
                    return Err(error);
                }
                gl.attach_shader(program, shader);
                gl.delete_shader(shader);
            }
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                return Err(gl.get_program_info_log(program));
            }
            Ok(program)
        })();
        if result.is_err() {
            gl.delete_program(program);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaussian_weights_are_normalized_and_fall_off_with_distance() {
        for sigma in [0.0, 0.1, BLUR_SIGMA_POINTS, BLUR_SIGMA_POINTS * 2.0, 10.0] {
            let kernel = Kernel::gaussian(sigma);
            let mut weights = vec![kernel.center];
            for (index, &[offset, weight]) in kernel.pairs[..kernel.count].iter().enumerate() {
                let fraction = offset - (2 * index + 1) as f32;
                assert!((0.0..=0.5).contains(&fraction));
                weights.extend([weight * (1.0 - fraction), weight * fraction]);
            }
            assert!(weights.windows(2).all(|pair| pair[0] >= pair[1]));
            let sum = 2.0 * weights.iter().sum::<f32>() - kernel.center;
            assert!((sum - 1.0).abs() < 1e-6);
        }
    }
}
