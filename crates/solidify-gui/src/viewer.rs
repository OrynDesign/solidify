// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! 3D preview of the loaded model: OpenGL drawing inside an egui panel plus
//! mouse navigation.
//!
//! The GPU draws the triangles through an `egui_glow` paint callback. Vertices
//! and indices are uploaded once per model and each frame only the camera
//! matrices change, so even models with millions of triangles stay smooth.
//! Shading is flat and computed in the fragment shader from the screen-space
//! derivatives of the position, so no normals have to be stored or uploaded.
//!
//! Controls: drag to rotate, Shift+drag or right/middle drag to pan, mouse wheel
//! to zoom, double-click (or the *Fit* button of the toolbar) to frame the whole
//! model. The toolbar and the stage behind the model belong to the window
//! (`app.rs`); this module only draws the model and moves the camera. The colour
//! of the model comes from the palette of the theme in use, unless the person chose
//! another one (`model_colour.rs`); the colour maps of the inspection have colours
//! of their own that mean something and ignore it.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, CursorIcon, FontId, PointerButton, Rect};
use eframe::{egui_glow, glow};
use glow::HasContext as _;
use solidify_core::{LoadedModel, Mesh};
use solidify_view::{Camera, UpAxis};

use crate::i18n::{Lang, Msg};
use crate::inspect::MapDraw;
use crate::inspect_gl::{Look, MapGpu, MapMesh};
use crate::model_colour::PlainColours;
use crate::theme::Palette;

/// Colour of surfaces seen from behind: with a correctly oriented closed mesh
/// they are hidden, so seeing it flags holes or flipped triangles. It does not follow the
/// colour that the person chooses for the model (`model_colour.rs`).
pub(crate) const BACK_COLOR: [f32; 3] = [0.95, 0.55, 0.25];
/// Zoom per point of mouse wheel scrolling (about 10% per wheel notch).
const ZOOM_PER_POINT: f64 = 0.002;

// The `#version` line is added at run time to match the OpenGL context.
const VERTEX_SHADER: &str = r#"
uniform mat4 u_view;
uniform mat4 u_proj;
in vec3 a_pos;
out vec3 v_view;
void main() {
    vec4 p = u_view * vec4(a_pos, 1.0);
    v_view = p.xyz;
    gl_Position = u_proj * p;
}
"#;

const FRAGMENT_SHADER: &str = r#"
precision highp float;
uniform vec3 u_front;
uniform vec3 u_back;
in vec3 v_view;
out vec4 out_color;
void main() {
    // Flat normal from the screen-space derivatives: it always faces the viewer.
    vec3 n = normalize(cross(dFdx(v_view), dFdy(v_view)));
    float diffuse = max(dot(n, normalize(vec3(-0.35, 0.45, 0.82))), 0.0);
    vec3 base = gl_FrontFacing ? u_front : u_back;
    out_color = vec4(base * (0.30 + 0.70 * diffuse), 1.0);
}
"#;

/// Why the 3D preview cannot be shown. It is data, not a sentence, so it can be
/// worded in the language of the window each time it is drawn.
enum Problem {
    /// The graphics driver offers less than OpenGL 3.1.
    NeedsOpenGl,
    /// More triangles than OpenGL can index in one draw call.
    TooLarge,
    /// OpenGL refused something; the detail is the driver's own message.
    OpenGl(String),
}

impl Problem {
    /// The reason, as the end of "3D preview unavailable: ...".
    fn text(&self, lang: Lang) -> String {
        match self {
            Problem::NeedsOpenGl => lang.t(Msg::ProblemNeedsOpenGl).to_string(),
            Problem::TooLarge => lang.t(Msg::ProblemTooLarge).to_string(),
            Problem::OpenGl(detail) => lang.tf(Msg::ProblemOpenGl, &[detail]),
        }
    }
}

/// How much of what a driver says about a shader is shown. A log can be a page (the first
/// lines hold the error), and it is drawn in a small card or in the middle of the preview.
const LOG_CHARS: usize = 300;

/// `what` and what the driver said about it, cut to [`LOG_CHARS`] (the start and the end of a
/// long log, joined by dots) and without the line ends that logs finish with.
pub(crate) fn shader_problem(what: &str, log: &str) -> String {
    format!("{what}: {}", crate::app::shorten(log.trim(), LOG_CHARS))
}

/// OpenGL reports its failures as text (`glow` returns `Result<_, String>`).
impl From<String> for Problem {
    fn from(detail: String) -> Self {
        Problem::OpenGl(detail)
    }
}

/// The name of an up axis in `lang`.
pub fn axis_name(lang: Lang, axis: UpAxis) -> &'static str {
    lang.t(match axis {
        UpAxis::Z => Msg::UpZ,
        UpAxis::Y => Msg::UpY,
    })
}

/// A model living on the GPU.
struct GlMesh {
    program: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    ibo: glow::Buffer,
    index_count: i32,
    u_view: Option<glow::UniformLocation>,
    u_proj: Option<glow::UniformLocation>,
    u_front: Option<glow::UniformLocation>,
    u_back: Option<glow::UniformLocation>,
}

impl GlMesh {
    /// Compiles the shaders and uploads the vertices and indices of `mesh`.
    fn upload(gl: &glow::Context, mesh: &Mesh) -> Result<Self, Problem> {
        let version = egui_glow::ShaderVersion::get(gl);
        if !version.is_new_shader_interface() {
            return Err(Problem::NeedsOpenGl);
        }
        let index_count = i32::try_from(mesh.triangles.len() * 3).map_err(|_| Problem::TooLarge)?;
        let vertices: Vec<u8> = mesh
            .vertices
            .iter()
            .flatten()
            .flat_map(|c| c.to_ne_bytes())
            .collect();
        let indices: Vec<u8> = mesh
            .triangles
            .iter()
            .flatten()
            .flat_map(|i| i.to_ne_bytes())
            .collect();

        // SAFETY: plain OpenGL calls on the context eframe created, made on the
        // UI thread that owns it; the byte slices outlive the calls using them.
        unsafe {
            let program = build_program(gl, version)?;
            let vao = gl.create_vertex_array()?;
            let vbo = gl.create_buffer()?;
            let ibo = gl.create_buffer()?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &vertices, glow::STATIC_DRAW);
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, 12, 0);
            // The element buffer binding is stored in the vertex array object.
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ibo));
            gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, &indices, glow::STATIC_DRAW);
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            Ok(Self {
                program,
                vao,
                vbo,
                ibo,
                index_count,
                u_view: gl.get_uniform_location(program, "u_view"),
                u_proj: gl.get_uniform_location(program, "u_proj"),
                u_front: gl.get_uniform_location(program, "u_front"),
                u_back: gl.get_uniform_location(program, "u_back"),
            })
        }
    }

    /// Draws the model into the rectangle egui set up for the paint callback, in the colours of
    /// the plain program: `u_front` for the outer surfaces, `u_back` for those seen from behind.
    fn paint(&self, gl: &glow::Context, view: &[f32; 16], proj: &[f32; 16], colours: PlainColours) {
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
            let PlainColours { front, back } = colours;
            gl.uniform_3_f32(self.u_front.as_ref(), front[0], front[1], front[2]);
            gl.uniform_3_f32(self.u_back.as_ref(), back[0], back[1], back[2]);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_elements(glow::TRIANGLES, self.index_count, glow::UNSIGNED_INT, 0);
            gl.bind_vertex_array(None);
            gl.disable(glow::DEPTH_TEST);
        }
    }

    /// Frees the GPU objects.
    fn delete(self, gl: &glow::Context) {
        // SAFETY: as in `upload`; the objects were created by this context.
        unsafe {
            gl.delete_vertex_array(self.vao);
            gl.delete_buffer(self.vbo);
            gl.delete_buffer(self.ibo);
            gl.delete_program(self.program);
        }
    }
}

/// Compiles and links the shader program (vertex input 0 is the position).
///
/// # Safety
/// Must be called with a current OpenGL context on its thread.
unsafe fn build_program(
    gl: &glow::Context,
    version: egui_glow::ShaderVersion,
) -> Result<glow::Program, Problem> {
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
                return Err(Problem::OpenGl(shader_problem(
                    "shader compilation failed",
                    &log,
                )));
            }
            gl.attach_shader(program, shader);
            shaders.push(shader);
        }
        gl.bind_attrib_location(program, 0, "a_pos");
        gl.link_program(program);
        let linked = gl.get_program_link_status(program);
        let log = gl.get_program_info_log(program);
        for shader in shaders {
            gl.detach_shader(program, shader);
            gl.delete_shader(shader);
        }
        if !linked {
            gl.delete_program(program);
            return Err(Problem::OpenGl(shader_problem(
                "shader linking failed",
                &log,
            )));
        }
        Ok(program)
    }
}

/// What OpenGL says about itself: the vendor, the renderer and the version, for a report of a
/// problem (a graphics driver is where many of them are). Read once, when the first frame has
/// a context.
pub(crate) fn gl_strings(gl: &glow::Context) -> [String; 3] {
    // SAFETY: plain OpenGL queries on the context eframe created, made on the UI thread
    // that owns it.
    unsafe {
        [
            gl.get_parameter_string(glow::VENDOR),
            gl.get_parameter_string(glow::RENDERER),
            gl.get_parameter_string(glow::VERSION),
        ]
    }
}

/// The preview: camera, navigation and the GPU copy of the model. The window
/// draws the stage behind it and the controls over it.
#[derive(Default)]
pub struct Viewer {
    up_axis: UpAxis,
    camera: Option<Camera>,
    model: Option<Arc<LoadedModel>>,
    /// GPU resources, shared with the paint callback.
    gl_mesh: Arc<Mutex<Option<GlMesh>>>,
    /// Bumped for every model change, and the value the GPU copy was made for.
    /// (Not the model's address: a new model could reuse a freed address.)
    generation: u64,
    uploaded_generation: Option<u64>,
    /// Why the preview cannot be shown.
    problem: Option<Problem>,
    /// Whether the user has moved the camera since this model was loaded.
    touched: bool,
    /// The colour maps on the GPU (`inspect_gl.rs`), apart from the plain preview.
    maps: MapGpu,
}

impl Viewer {
    /// Shows `model` (or nothing) and frames it.
    pub fn set_model(&mut self, model: Option<Arc<LoadedModel>>) {
        self.camera = model
            .as_ref()
            .map(|m| Camera::fit(m.report.bounds_min, m.report.bounds_max, self.up_axis));
        self.model = model;
        self.problem = None;
        self.touched = false;
        self.generation += 1;
    }

    /// Releases the GPU resources; call before the OpenGL context goes away.
    pub fn destroy(&mut self, gl: &glow::Context) {
        if let Ok(mut slot) = self.gl_mesh.lock()
            && let Some(mesh) = slot.take()
        {
            mesh.delete(gl);
        }
        self.uploaded_generation = None;
        self.maps.destroy(gl);
    }

    /// Whether the preview cannot be shown at all (and says so instead): there is nothing
    /// to colour then.
    pub fn has_problem(&self) -> bool {
        self.problem.is_some()
    }

    /// Why the colour maps cannot be drawn, if they cannot (the plain model is drawn
    /// then).
    pub fn map_problem(&self) -> Option<&str> {
        self.maps.problem()
    }

    /// Which model axis points up.
    pub fn up_axis(&self) -> UpAxis {
        self.up_axis
    }

    /// Chooses which model axis points up and turns the view to match.
    pub fn set_up_axis(&mut self, axis: UpAxis) {
        self.up_axis = axis;
        if let Some(camera) = &mut self.camera {
            camera.set_up_axis(axis);
        }
    }

    /// Frames the whole model again.
    pub fn fit(&mut self) {
        if let Some(camera) = &mut self.camera {
            camera.reset();
        }
    }

    /// Whether the user has already moved the camera of this model.
    pub fn touched(&self) -> bool {
        self.touched
    }

    /// Brings the GPU copy in line with the current model.
    fn sync_gpu(&mut self, gl: &glow::Context) {
        if self.uploaded_generation == Some(self.generation) {
            return;
        }
        self.destroy(gl);
        self.uploaded_generation = Some(self.generation);
        let Some(model) = &self.model else { return };
        match GlMesh::upload(gl, &model.mesh) {
            Ok(mesh) => {
                if let Ok(mut slot) = self.gl_mesh.lock() {
                    *slot = Some(mesh);
                }
            }
            Err(problem) => self.problem = Some(problem),
        }
    }

    /// Draws the model into `rect` (the whole stage) and reacts to the mouse over
    /// `response`. The model is framed as if the view were only `free`, the part
    /// of `rect` that no floating panel covers. When the preview cannot be drawn,
    /// says why in the middle of `free`, in `lang`.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        view: &View<'_>,
        gl: Option<&glow::Context>,
        lang: Lang,
    ) {
        if let Some(gl) = gl {
            self.sync_gpu(gl);
            self.maps.sync(gl, view.map.as_ref().map(|map| map.data));
        }

        let (rect, free) = (view.rect, view.free);
        let unavailable = match (&self.problem, gl) {
            (Some(problem), _) => Some(problem.text(lang)),
            (None, None) => Some(lang.t(Msg::ProblemNoContext).to_string()),
            _ => None,
        };
        if let Some(reason) = unavailable {
            let text = lang.tf(Msg::PreviewUnavailable, &[&reason]);
            let wrap = (free.width() - 48.0).clamp(120.0, 440.0);
            let painter = ui.painter();
            let galley = painter.layout(
                text,
                FontId::proportional(14.5),
                view.palette.text_soft,
                wrap,
            );
            let at = free.center() - galley.size() / 2.0;
            painter.galley(at, galley, view.palette.text_soft);
            return;
        }

        self.navigate(ui, view.response, rect);
        let Some(camera) = &self.camera else { return };
        let aspect = f64::from(free.width() / free.height().max(1.0));
        let view_matrix = camera.view_matrix();
        let mut proj = camera.projection_matrix(aspect);
        fit_into(&mut proj, rect, free);
        let colours = view.colours;
        let slot = Arc::clone(&self.gl_mesh);
        // A colour map, when one is chosen and the card has it: it is drawn in place of
        // the plain model.
        let map = view
            .map
            .as_ref()
            .and_then(|map| map.which.map(|which| (which, map.highlight)));
        let map_slot = self.maps.slot();
        let look = Look {
            back: BACK_COLOR,
            fade_to: mid_stage(view.palette),
        };
        let callback = egui_glow::CallbackFn::new(move |_info, painter| {
            if let Some(what) = map
                && MapMesh::draw(&map_slot, painter.gl(), (&view_matrix, &proj), what, &look)
            {
                return;
            }
            if let Ok(guard) = slot.lock()
                && let Some(mesh) = guard.as_ref()
            {
                mesh.paint(painter.gl(), &view_matrix, &proj, colours);
            }
        });
        ui.painter().add(egui::PaintCallback {
            rect,
            callback: Arc::new(callback),
        });
    }

    /// Turns mouse input over the view into camera movement.
    fn navigate(&mut self, ui: &egui::Ui, response: &egui::Response, rect: Rect) {
        let Some(camera) = self.camera.as_mut() else {
            return;
        };
        let drag = response.drag_delta();
        let (dx, dy) = (f64::from(drag.x), f64::from(drag.y));
        let panning = response.dragged_by(PointerButton::Secondary)
            || response.dragged_by(PointerButton::Middle)
            || (response.dragged_by(PointerButton::Primary) && ui.input(|i| i.modifiers.shift));
        if panning {
            camera.pan(dx, dy, f64::from(rect.height()));
            self.touched = true;
        } else if response.dragged_by(PointerButton::Primary) {
            camera.orbit(dx, dy);
            self.touched = true;
        }

        if response.hovered() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            if scroll != 0.0 {
                camera.zoom((f64::from(scroll) * ZOOM_PER_POINT).exp());
                self.touched = true;
            }
            if pinch != 1.0 {
                camera.zoom(f64::from(pinch));
                self.touched = true;
            }
        }
        if response.double_clicked() {
            camera.reset();
            self.touched = true;
        }

        if response.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
    }
}

/// Where and how the viewer is drawn this frame.
pub struct View<'a> {
    /// The whole stage, the area the OpenGL surface is drawn into.
    pub rect: Rect,
    /// The part of the stage that nothing floats over: the model is centred and
    /// framed here.
    pub free: Rect,
    /// The mouse over the stage.
    pub response: &'a egui::Response,
    pub palette: &'a Palette,
    /// The two colours of the plain model (`model_colour::plain_colours`): its outer surfaces,
    /// in the colour of the look unless the person chose one, and the surfaces seen from behind.
    pub colours: PlainColours,
    /// The colours to draw instead of the plain model, if a map is chosen and ready.
    pub map: Option<MapDraw<'a>>,
}

/// The middle of the stage behind the model, as the colour that dimmed parts fade to.
fn mid_stage(palette: &Palette) -> [f32; 3] {
    let (top, bottom) = (palette.stage_top, palette.stage_bottom);
    std::array::from_fn(|k| {
        (f32::from(top.to_array()[k]) + f32::from(bottom.to_array()[k])) / 2.0 / 255.0
    })
}

/// Changes a column-major projection matrix that was made for a viewport the size
/// of `free` so that it draws into `free` while the OpenGL viewport is the larger
/// `rect`: the picture is scaled and shifted sideways in clip space (`x' = scale *
/// x + shift * w`).
fn fit_into(proj: &mut [f32; 16], rect: Rect, free: Rect) {
    let half = (rect.width() / 2.0).max(0.5);
    let scale = free.width() / (2.0 * half);
    let shift = (free.center().x - rect.center().x) / half;
    for column in proj.chunks_exact_mut(4) {
        column[0] = scale * column[0] + shift * column[3];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

    #[test]
    fn what_a_driver_says_about_a_shader_is_cut_to_a_few_lines() {
        // Mesa's way of writing an error, two hundred times.
        let page = "0:12(3): error: `x' undeclared\n".repeat(200);
        let text = shader_problem("shader compilation failed", &page);
        assert!(
            text.starts_with("shader compilation failed: 0:12(3): error: `x' undeclared"),
            "{text}"
        );
        assert!(text.contains("..."), "the middle is left out: {text}");
        assert!(
            text.chars().count() < 350,
            "{} characters",
            text.chars().count()
        );
        // A short log stays whole, without the line end it finishes with.
        assert_eq!(
            shader_problem("shader linking failed", "link error\n"),
            "shader linking failed: link error"
        );
        // And a log that says nothing says nothing after the colon.
        assert_eq!(
            shader_problem("shader linking failed", "\n"),
            "shader linking failed: "
        );
    }

    /// The x of a point in normalised device coordinates after `proj`.
    fn ndc_x(proj: &[f32; 16], point: [f32; 3]) -> f32 {
        let clip = |row: usize| {
            (0..4)
                .map(|c| proj[c * 4 + row] * if c < 3 { point[c] } else { 1.0 })
                .sum::<f32>()
        };
        clip(0) / clip(3)
    }

    #[test]
    fn the_model_is_framed_in_the_free_part_of_the_view() {
        // x' = x, w = -z: a plain perspective matrix with no field of view.
        let mut proj = [0.0; 16];
        proj[0] = 1.0;
        proj[5] = 1.0;
        proj[10] = -1.0;
        proj[11] = -1.0;
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 600.0));
        // The right 300 points are covered by a panel.
        let free = Rect::from_min_size(pos2(0.0, 0.0), vec2(700.0, 600.0));
        fit_into(&mut proj, rect, free);

        // Where the middle of the free part lies on screen, in points.
        let screen = |x: f32| rect.center().x + x * rect.width() / 2.0;
        assert!((screen(ndc_x(&proj, [0.0, 0.0, -1.0])) - free.center().x).abs() < 1e-3);
        // The edges of the free part are the edges of the picture.
        assert!((screen(ndc_x(&proj, [-1.0, 0.0, -1.0])) - free.left()).abs() < 1e-3);
        assert!((screen(ndc_x(&proj, [1.0, 0.0, -1.0])) - free.right()).abs() < 1e-3);
    }

    #[test]
    fn a_free_part_as_wide_as_the_view_changes_nothing() {
        let mut proj = [0.0; 16];
        proj[0] = 2.0;
        proj[5] = 2.0;
        proj[10] = -1.0;
        proj[11] = -1.0;
        let before = proj;
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(800.0, 500.0));
        fit_into(&mut proj, rect, rect);
        assert_eq!(proj, before);
    }
}
