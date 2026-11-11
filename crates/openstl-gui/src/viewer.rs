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
//! to zoom, double-click (or the *Fit* button) to frame the whole model.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, Align2, CursorIcon, FontId, PointerButton, RichText, Sense, Vec2};
use eframe::{egui_glow, glow};
use glow::HasContext as _;
use openstl_core::{LoadedModel, Mesh};
use openstl_view::{Camera, UpAxis};

use crate::i18n::{Lang, Msg};

/// Colour of surfaces seen from the outside.
const FRONT_COLOR: [f32; 3] = [0.69, 0.75, 0.86];
/// Colour of surfaces seen from behind: with a correctly oriented closed mesh
/// they are hidden, so seeing it flags holes or flipped triangles.
const BACK_COLOR: [f32; 3] = [0.95, 0.55, 0.25];
/// Zoom per point of mouse wheel scrolling (about 10% per wheel notch).
const ZOOM_PER_POINT: f64 = 0.002;
const MIN_VIEWPORT: f32 = 120.0;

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

/// OpenGL reports its failures as text (`glow` returns `Result<_, String>`).
impl From<String> for Problem {
    fn from(detail: String) -> Self {
        Problem::OpenGl(detail)
    }
}

/// The name of an up axis in `lang`.
fn axis_name(lang: Lang, axis: UpAxis) -> &'static str {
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

    /// Draws the model into the rectangle egui set up for the paint callback.
    fn paint(&self, gl: &glow::Context, view: &[f32; 16], proj: &[f32; 16]) {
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
                self.u_front.as_ref(),
                FRONT_COLOR[0],
                FRONT_COLOR[1],
                FRONT_COLOR[2],
            );
            gl.uniform_3_f32(
                self.u_back.as_ref(),
                BACK_COLOR[0],
                BACK_COLOR[1],
                BACK_COLOR[2],
            );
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
                return Err(Problem::OpenGl(format!("shader compilation failed: {log}")));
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
            return Err(Problem::OpenGl(format!("shader linking failed: {log}")));
        }
        Ok(program)
    }
}

/// The preview panel: camera, navigation and the GPU copy of the model.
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
}

impl Viewer {
    /// Shows `model` (or nothing) and frames it.
    pub fn set_model(&mut self, model: Option<Arc<LoadedModel>>) {
        self.camera = model
            .as_ref()
            .map(|m| Camera::fit(m.report.bounds_min, m.report.bounds_max, self.up_axis));
        self.model = model;
        self.problem = None;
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

    /// Draws the toolbar and the 3D view, filling the space that is left, with
    /// its texts in `lang`.
    pub fn show(&mut self, ui: &mut egui::Ui, gl: Option<&glow::Context>, lang: Lang) {
        if let Some(gl) = gl {
            self.sync_gpu(gl);
        }
        self.toolbar(ui, lang);

        let size = ui.available_size().max(Vec2::splat(MIN_VIEWPORT));
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        ui.painter()
            .rect_filled(rect, 6.0, ui.visuals().extreme_bg_color);

        let unavailable = |reason: &str| lang.tf(Msg::PreviewUnavailable, &[&reason]);
        let message = match (&self.model, &self.problem, gl) {
            (None, _, _) => Some(lang.t(Msg::PreviewPlaceholder).to_string()),
            (_, Some(problem), _) => Some(unavailable(&problem.text(lang))),
            (_, _, None) => Some(unavailable(lang.t(Msg::ProblemNoContext))),
            _ => None,
        };
        if let Some(text) = message {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(15.0),
                ui.visuals().weak_text_color(),
            );
            return;
        }

        self.navigate(ui, &response, rect);
        let Some(camera) = &self.camera else { return };
        let aspect = f64::from(rect.width() / rect.height());
        let (view, proj) = (camera.view_matrix(), camera.projection_matrix(aspect));
        let slot = Arc::clone(&self.gl_mesh);
        let callback = egui_glow::CallbackFn::new(move |_info, painter| {
            if let Ok(guard) = slot.lock()
                && let Some(mesh) = guard.as_ref()
            {
                mesh.paint(painter.gl(), &view, &proj);
            }
        });
        ui.painter().add(egui::PaintCallback {
            rect,
            callback: Arc::new(callback),
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, lang: Lang) {
        ui.horizontal(|ui| {
            let fit = ui
                .button(lang.t(Msg::Fit))
                .on_hover_text(lang.t(Msg::FitHint));
            if fit.clicked()
                && let Some(camera) = &mut self.camera
            {
                camera.reset();
            }

            let before = self.up_axis;
            egui::ComboBox::from_id_salt("up_axis")
                .selected_text(axis_name(lang, self.up_axis))
                .show_ui(ui, |ui| {
                    for axis in UpAxis::ALL {
                        ui.selectable_value(&mut self.up_axis, axis, axis_name(lang, axis));
                    }
                });
            if self.up_axis != before
                && let Some(camera) = &mut self.camera
            {
                camera.set_up_axis(self.up_axis);
            }

            ui.label(RichText::new(lang.t(Msg::ControlsHint)).weak());
        });
    }

    /// Turns mouse input over the view into camera movement.
    fn navigate(&mut self, ui: &egui::Ui, response: &egui::Response, rect: egui::Rect) {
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
        } else if response.dragged_by(PointerButton::Primary) {
            camera.orbit(dx, dy);
        }

        if response.hovered() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            if scroll != 0.0 {
                camera.zoom((f64::from(scroll) * ZOOM_PER_POINT).exp());
            }
            if pinch != 1.0 {
                camera.zoom(f64::from(pinch));
            }
        }
        if response.double_clicked() {
            camera.reset();
        }

        if response.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
    }
}
