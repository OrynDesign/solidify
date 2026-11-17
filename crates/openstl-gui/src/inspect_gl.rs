// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The OpenGL side of the colour maps (see `inspect.rs` for what they are): a second shader
//! and buffers of their own, kept apart from the plain preview of `viewer.rs`, which is not
//! touched. If anything here fails (a driver that refuses the shader, say), the maps are
//! not drawn and the reason is shown; the *Model* view goes on as it was.
//!
//! The vertices are the corners of every triangle in the order of the faces, so a face is
//! one range of the buffers. Two vertex arrays share the positions and differ in the
//! colours: the kind of face of each corner, or its level on the ramp of the deviation (the
//! shader turns the level into a colour with the same stops as the legend). A selected face
//! is the plain picture, dimmed, with the face drawn again over it, a hair nearer.

use std::sync::{Arc, Mutex};

use eframe::{egui_glow, glow};
use glow::HasContext as _;

use crate::inspect::{Buffers, MapData, RAMP, Which};
use crate::viewer::shader_problem;

/// How far everything but the selected face is faded towards the colour of the stage.
const DIMMED: f32 = 0.72;

// The `#version` line is added at run time to match the OpenGL context, as for the
// plain preview.
const VERTEX_SHADER: &str = r#"
uniform mat4 u_view;
uniform mat4 u_proj;
in vec3 a_pos;
in vec4 a_color;
out vec3 v_view;
out vec4 v_color;
void main() {
    vec4 p = u_view * vec4(a_pos, 1.0);
    v_view = p.xyz;
    v_color = a_color;
    gl_Position = u_proj * p;
}
"#;

const FRAGMENT_SHADER: &str = r#"
precision highp float;
uniform vec3 u_back;
uniform vec3 u_fade_to;
uniform float u_fade;
uniform float u_ramp_on;
uniform vec3 u_ramp[5];
in vec3 v_view;
in vec4 v_color;
out vec4 out_color;
vec3 ramp(float t) {
    float x = clamp(t, 0.0, 1.0) * 4.0;
    int i = int(min(floor(x), 3.0));
    return mix(u_ramp[i], u_ramp[i + 1], x - float(i));
}
void main() {
    // Flat normal from the screen-space derivatives, as in the plain preview.
    vec3 n = normalize(cross(dFdx(v_view), dFdy(v_view)));
    float diffuse = max(dot(n, normalize(vec3(-0.35, 0.45, 0.82))), 0.0);
    vec3 own = u_ramp_on > 0.5 ? ramp(v_color.r) : v_color.rgb;
    vec3 base = gl_FrontFacing ? own : u_back;
    base = mix(base, u_fade_to, u_fade);
    out_color = vec4(base * (0.30 + 0.70 * diffuse), 1.0);
}
"#;

/// The model on the graphics card, with the colours of the maps.
pub struct MapMesh {
    program: glow::Program,
    positions: glow::Buffer,
    shapes: glow::Buffer,
    deviation: glow::Buffer,
    vao_shapes: glow::VertexArray,
    vao_deviation: glow::VertexArray,
    /// Number of corners (three per triangle).
    corners: i32,
    u_view: Option<glow::UniformLocation>,
    u_proj: Option<glow::UniformLocation>,
    u_back: Option<glow::UniformLocation>,
    u_fade_to: Option<glow::UniformLocation>,
    u_fade: Option<glow::UniformLocation>,
    u_ramp_on: Option<glow::UniformLocation>,
    u_ramp: Option<glow::UniformLocation>,
}

/// What a frame needs to draw a map.
pub struct Look {
    /// Colour of the surfaces seen from behind.
    pub back: [f32; 3],
    /// Colour the dimmed parts fade to (the middle of the stage).
    pub fade_to: [f32; 3],
}

impl MapMesh {
    /// Compiles the shader and puts the buffers on the card.
    fn upload(gl: &glow::Context, buffers: &Buffers) -> Result<Self, String> {
        let version = egui_glow::ShaderVersion::get(gl);
        if !version.is_new_shader_interface() {
            return Err("it needs OpenGL 3.1 or newer".into());
        }
        let corners = i32::try_from(buffers.shapes.len()).map_err(|_| "the model is too large")?;
        let positions: Vec<u8> = buffers
            .positions
            .iter()
            .flat_map(|c| c.to_ne_bytes())
            .collect();
        let colours =
            |colours: &[[u8; 4]]| -> Vec<u8> { colours.iter().flatten().copied().collect() };
        let (shapes, deviation) = (colours(&buffers.shapes), colours(&buffers.deviation));

        // SAFETY: plain OpenGL calls on the context eframe created, made on the UI thread
        // that owns it; the byte vectors outlive the calls using them.
        unsafe {
            let program = build_program(gl, version)?;
            let positions_buffer = gl.create_buffer()?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(positions_buffer));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &positions, glow::STATIC_DRAW);
            let mut arrays = Vec::new();
            for data in [&shapes, &deviation] {
                let colour_buffer = gl.create_buffer()?;
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(colour_buffer));
                gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, data, glow::STATIC_DRAW);
                let vao = gl.create_vertex_array()?;
                gl.bind_vertex_array(Some(vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(positions_buffer));
                gl.enable_vertex_attrib_array(0);
                gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, 12, 0);
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(colour_buffer));
                gl.enable_vertex_attrib_array(1);
                gl.vertex_attrib_pointer_f32(1, 4, glow::UNSIGNED_BYTE, true, 4, 0);
                arrays.push((vao, colour_buffer));
            }
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            let u_ramp = gl
                .get_uniform_location(program, "u_ramp[0]")
                .or_else(|| gl.get_uniform_location(program, "u_ramp"));
            Ok(Self {
                program,
                positions: positions_buffer,
                shapes: arrays[0].1,
                deviation: arrays[1].1,
                vao_shapes: arrays[0].0,
                vao_deviation: arrays[1].0,
                corners,
                u_view: gl.get_uniform_location(program, "u_view"),
                u_proj: gl.get_uniform_location(program, "u_proj"),
                u_back: gl.get_uniform_location(program, "u_back"),
                u_fade_to: gl.get_uniform_location(program, "u_fade_to"),
                u_fade: gl.get_uniform_location(program, "u_fade"),
                u_ramp_on: gl.get_uniform_location(program, "u_ramp_on"),
                u_ramp,
            })
        }
    }

    /// Draws the map into the rectangle egui set up for the paint callback, with the
    /// triangles of `highlight` (a first triangle and a count) brighter than the rest.
    fn paint(
        &self,
        gl: &glow::Context,
        (view, proj): (&[f32; 16], &[f32; 16]),
        which: Which,
        highlight: Option<(u32, u32)>,
        look: &Look,
    ) {
        let ramp: Vec<f32> = RAMP.iter().flatten().copied().collect();
        // SAFETY: as in `upload`; egui_glow restores its own state after the callback.
        unsafe {
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LESS);
            gl.depth_mask(true);
            gl.disable(glow::BLEND);
            gl.disable(glow::CULL_FACE);
            gl.front_face(glow::CCW);
            // egui draws without depth: start this region with a clean depth buffer.
            gl.clear(glow::DEPTH_BUFFER_BIT);

            gl.use_program(Some(self.program));
            gl.uniform_matrix_4_f32_slice(self.u_view.as_ref(), false, view);
            gl.uniform_matrix_4_f32_slice(self.u_proj.as_ref(), false, proj);
            gl.uniform_3_f32(
                self.u_back.as_ref(),
                look.back[0],
                look.back[1],
                look.back[2],
            );
            gl.uniform_3_f32(
                self.u_fade_to.as_ref(),
                look.fade_to[0],
                look.fade_to[1],
                look.fade_to[2],
            );
            gl.uniform_3_f32_slice(self.u_ramp.as_ref(), &ramp);
            gl.uniform_1_f32(
                self.u_ramp_on.as_ref(),
                if which == Which::Deviation { 1.0 } else { 0.0 },
            );
            gl.bind_vertex_array(Some(match which {
                Which::Deviation => self.vao_deviation,
                Which::Shapes => self.vao_shapes,
            }));
            let dimmed = if highlight.is_some() { DIMMED } else { 0.0 };
            gl.uniform_1_f32(self.u_fade.as_ref(), dimmed);
            gl.draw_arrays(glow::TRIANGLES, 0, self.corners);
            if let Some((first, count)) = highlight {
                // The selected faces again, a hair nearer so that they win the depth test
                // against their own dimmed copy, and not faded.
                gl.depth_func(glow::LEQUAL);
                gl.enable(glow::POLYGON_OFFSET_FILL);
                gl.polygon_offset(-1.0, -1.0);
                gl.uniform_1_f32(self.u_fade.as_ref(), 0.0);
                gl.draw_arrays(glow::TRIANGLES, first as i32 * 3, count as i32 * 3);
                gl.disable(glow::POLYGON_OFFSET_FILL);
                gl.depth_func(glow::LESS);
            }
            gl.bind_vertex_array(None);
            gl.disable(glow::DEPTH_TEST);
        }
    }

    /// Frees the GPU objects.
    fn delete(self, gl: &glow::Context) {
        // SAFETY: as in `upload`; the objects were created by this context.
        unsafe {
            gl.delete_vertex_array(self.vao_shapes);
            gl.delete_vertex_array(self.vao_deviation);
            gl.delete_buffer(self.positions);
            gl.delete_buffer(self.shapes);
            gl.delete_buffer(self.deviation);
            gl.delete_program(self.program);
        }
    }
}

/// Compiles and links the shader program (vertex input 0 is the position, 1 the colour).
///
/// # Safety
/// Must be called with a current OpenGL context on its thread.
unsafe fn build_program(
    gl: &glow::Context,
    version: egui_glow::ShaderVersion,
) -> Result<glow::Program, String> {
    // SAFETY: forwarded to the caller.
    unsafe {
        let program = gl.create_program()?;
        let mut shaders = Vec::new();
        let sources = [
            (glow::VERTEX_SHADER, VERTEX_SHADER),
            (glow::FRAGMENT_SHADER, FRAGMENT_SHADER),
        ];
        for (kind, source) in sources {
            let shader = gl.create_shader(kind)?;
            gl.shader_source(
                shader,
                &format!("{}{source}", version.version_declaration()),
            );
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                let log = gl.get_shader_info_log(shader);
                gl.delete_shader(shader);
                shaders.iter().for_each(|s| gl.delete_shader(*s));
                gl.delete_program(program);
                return Err(shader_problem("shader compilation failed", &log));
            }
            gl.attach_shader(program, shader);
            shaders.push(shader);
        }
        gl.bind_attrib_location(program, 0, "a_pos");
        gl.bind_attrib_location(program, 1, "a_color");
        gl.link_program(program);
        let linked = gl.get_program_link_status(program);
        let log = gl.get_program_info_log(program);
        for shader in shaders {
            gl.detach_shader(program, shader);
            gl.delete_shader(shader);
        }
        if !linked {
            gl.delete_program(program);
            return Err(shader_problem("shader linking failed", &log));
        }
        Ok(program)
    }
}

/// The maps on the graphics card, shared with the paint callback of the viewer.
#[derive(Default)]
pub struct MapGpu {
    slot: Arc<Mutex<Option<MapMesh>>>,
    /// The analysis the card has, or has failed to take.
    tried: Option<u64>,
    /// Why the maps cannot be drawn.
    problem: Option<String>,
}

impl MapGpu {
    /// Brings the card in line with the analysis that is wanted (`None`: none is, so the
    /// card keeps nothing). The buffers go from the processor to the card the first time an
    /// analysis is wanted, and are not made again while it stays.
    pub fn sync(&mut self, gl: &glow::Context, wanted: Option<&Arc<MapData>>) {
        let id = wanted.map(|data| data.id());
        if id == self.tried {
            return;
        }
        self.destroy(gl);
        self.tried = id;
        let Some(data) = wanted else { return };
        let Some(buffers) = data.take_buffers() else {
            self.problem = Some("the colours were not kept".into());
            return;
        };
        match MapMesh::upload(gl, &buffers) {
            Ok(mesh) => {
                if let Ok(mut slot) = self.slot.lock() {
                    *slot = Some(mesh);
                }
            }
            Err(problem) => self.problem = Some(problem),
        }
    }

    /// Frees the card's copy; call before the OpenGL context goes away.
    pub fn destroy(&mut self, gl: &glow::Context) {
        if let Ok(mut slot) = self.slot.lock()
            && let Some(mesh) = slot.take()
        {
            mesh.delete(gl);
        }
        self.tried = None;
        self.problem = None;
    }

    /// Why the maps cannot be drawn, if they cannot.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// What the paint callback draws from.
    pub fn slot(&self) -> Arc<Mutex<Option<MapMesh>>> {
        Arc::clone(&self.slot)
    }
}

impl MapMesh {
    /// Draws the map if the card has one; says whether it did (the plain preview is drawn
    /// when it did not).
    pub fn draw(
        slot: &Mutex<Option<MapMesh>>,
        gl: &glow::Context,
        matrices: (&[f32; 16], &[f32; 16]),
        what: (Which, Option<(u32, u32)>),
        look: &Look,
    ) -> bool {
        let Ok(guard) = slot.lock() else { return false };
        let Some(mesh) = guard.as_ref() else {
            return false;
        };
        mesh.paint(gl, matrices, what.0, what.1, look);
        true
    }
}
