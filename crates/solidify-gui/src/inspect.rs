// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Looking at the result before it is written: the state of the analysis of the loaded
//! model, and the data the 3D view and the panels draw from it. Nothing here touches
//! OpenGL or egui widgets, so all of it is tested on every platform; the OpenGL part is
//! `inspect_gl.rs`, the legend and the list of faces are `inspect_panel.rs`.
//!
//! **What there is.** A view selector (*Model*, *Deviation*, *Shapes*) colours the model
//! by how far each vertex is from the result, or by the kind of face each triangle became.
//! Both come from one [`Analysis`] of the model (`solidify_core::analyse`), the same faces
//! the conversion writes: when the analysis is there for the model,
//! *Convert* writes the file from it ([`Inspection::analysis_for`]), so what is on screen is
//! what is in the file.
//!
//! **When it runs.** Never until a map is chosen. Choosing one starts a worker thread that
//! recognises the faces and builds everything the drawing needs (the colours, the triangles
//! by face, the rows of the list); the window shows "Analysing..." and goes on. The result
//! stays until the model changes, then it is dropped and, if a map is
//! on, made again. A frame only draws: nothing is computed per frame.
//!
//! **Data for the GPU.** The welded vertex buffer of the plain preview cannot give a vertex
//! one colour per face, so the maps have buffers of their own: every triangle with its three
//! corners, in the order of the faces, so that a face is one contiguous range of triangles
//! (that is what makes drawing a selected face again, brighter, cost nothing). One buffer
//! has the positions, one the colour of each corner for the shapes, one the deviation of each
//! corner as a level 0..255 of the scale (the ramp is applied by the shader, from the same
//! stops as the legend, so the legend is the picture's key). 20 bytes per corner, 60 per
//! triangle, which is freed on the processor once it is on the graphics card.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

use solidify_core::inspect::Owner;
use solidify_core::{Analysis, Error, FaceKind, FaceMode, LoadedModel, analyse};

use crate::app::{Failure, spawn};

/// How the window makes faces, on screen and in the file: always the whole recognition (the shapes
/// aligned; the search by fitting is on in the library by default). The window has no choice of it.
pub(crate) const FACES: FaceMode = FaceMode::Aligned;

/// How many rows of a group of faces the list keeps, by each of its two orders.
pub const LIST_ROWS: usize = 200;
/// The scale of the deviation is never narrower than this fraction of the size of the model
/// (the diagonal of its bounding box): a part that is as exact as the numbers allow is blue
/// all over, and the legend says how small the scale is.
const NOISE_FLOOR: f64 = 1e-5;
/// Stops of the ramp of the deviation, from none (Ocean Blue, then Ocean Cyan: the two ends of
/// the gradient of the logo) to the end of the scale (red).
pub const RAMP: [[f32; 3]; 5] = [
    [0.23, 0.39, 1.00],
    [0.10, 0.75, 1.00],
    [0.31, 0.78, 0.31],
    [0.96, 0.84, 0.20],
    [0.88, 0.17, 0.16],
];

/// How the model is coloured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewMode {
    /// As it is: one colour, lit.
    #[default]
    Model,
    /// By the distance of each vertex from the result.
    Deviation,
    /// By the kind of face each triangle became.
    Shapes,
}

impl ViewMode {
    /// The choices, in the order of the selector.
    pub const ALL: [ViewMode; 3] = [ViewMode::Model, ViewMode::Deviation, ViewMode::Shapes];
}

/// Which colours the 3D view draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// The ramp of the deviation.
    Deviation,
    /// The colour of each kind of face.
    Shapes,
}

/// The colour of a kind of face (and of the legend's swatch for it). None is orange, the
/// colour of the surfaces seen from behind.
pub fn kind_colour(kind: FaceKind) -> [u8; 3] {
    match kind {
        FaceKind::Plane => [140, 160, 190],
        FaceKind::Cylinder => [70, 170, 100],
        FaceKind::Cone => [150, 100, 200],
        FaceKind::Torus => [235, 215, 60],
        FaceKind::Sphere => [60, 185, 200],
        FaceKind::FreeForm => [225, 110, 170],
        FaceKind::Leftover => [215, 40, 40],
    }
}

/// The colour of the ramp at `t`, from 0 (no deviation) to 1 (the end of the scale or
/// beyond): the shader does the same sum.
pub fn ramp(t: f32) -> [f32; 3] {
    let x = t.clamp(0.0, 1.0) * (RAMP.len() - 1) as f32;
    let i = (x.floor() as usize).min(RAMP.len() - 2);
    let f = x - i as f32;
    std::array::from_fn(|k| RAMP[i][k] + (RAMP[i + 1][k] - RAMP[i][k]) * f)
}

/// The level, 0 to 255, that a deviation of `distance` has on a ramp that ends at `scale`.
fn level(distance: f32, scale: f64) -> u8 {
    let t = f64::from(distance) / scale;
    // NaN (never produced, but a colour must not depend on it) is no deviation.
    if t.is_nan() {
        0
    } else {
        (t.clamp(0.0, 1.0) * 255.0).round() as u8
    }
}

/// Where the ramp of the deviation ends: the 99th percentile of the vertices, but not less
/// than a small fraction of the size of the model. Larger deviations are the end colour.
pub fn deviation_scale(analysis: &Analysis) -> f64 {
    let (mut low, mut high) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for v in &analysis.mesh().vertices {
        low = std::array::from_fn(|k| low[k].min(v[k]));
        high = std::array::from_fn(|k| high[k].max(v[k]));
    }
    let diagonal = (0..3)
        .map(|k| (f64::from(high[k]) - f64::from(low[k])).powi(2))
        .sum::<f64>()
        .sqrt();
    let diagonal = if diagonal.is_finite() { diagonal } else { 0.0 };
    // Never zero or not a number, so that dividing by it is safe.
    (analysis.deviation().p99.max(NOISE_FLOOR * diagonal)).max(f64::MIN_POSITIVE)
}

/// What the graphics card is given: three corners per triangle, in the order of the faces.
pub struct Buffers {
    /// x, y, z of every corner.
    pub positions: Vec<f32>,
    /// The colour of the kind of face of every corner (RGBA).
    pub shapes: Vec<[u8; 4]>,
    /// The level of the deviation of every corner, in the first byte.
    pub deviation: Vec<[u8; 4]>,
}

/// The triangles of the model by face, ready to draw. The buffers wait here until the
/// graphics card has them ([`MapData::take_buffers`]); the ranges stay.
pub struct MapData {
    id: u64,
    /// Recognised faces: patches come after them in [`MapData::starts`].
    faces: usize,
    /// The first triangle of every face and then of every patch (in the order they are
    /// drawn in), and the number of triangles.
    starts: Vec<u32>,
    pending: Mutex<Option<Buffers>>,
}

impl MapData {
    /// Sorts the triangles by owner and makes the colours.
    fn build(analysis: &Analysis, scale: f64, id: u64) -> Self {
        let mesh = analysis.mesh();
        let faces = analysis.faces().len();
        let owners = faces + analysis.patches().len();
        let slot = |owner: Owner| match owner {
            Owner::Face(i) => i,
            Owner::Patch(i) => faces + i,
        };
        let triangles = mesh.triangles.len();
        let mut starts = vec![0u32; owners + 1];
        for t in 0..triangles {
            starts[slot(analysis.owner(t)) + 1] += 1;
        }
        for s in 0..owners {
            starts[s + 1] += starts[s];
        }
        let mut next = starts.clone();
        let mut positions = vec![0f32; triangles * 9];
        let mut shapes = vec![[0u8; 4]; triangles * 3];
        let mut deviation = vec![[0u8; 4]; triangles * 3];
        let distances = analysis.vertex_deviations();
        for (t, corners) in mesh.triangles.iter().enumerate() {
            let owner = analysis.owner(t);
            let s = slot(owner);
            let at = next[s] as usize;
            next[s] += 1;
            let [r, g, b] = kind_colour(analysis.get(owner).kind);
            for (k, &v) in corners.iter().enumerate() {
                let corner = at * 3 + k;
                positions[corner * 3..corner * 3 + 3].copy_from_slice(&mesh.vertices[v as usize]);
                shapes[corner] = [r, g, b, 255];
                deviation[corner] = [level(distances[v as usize], scale), 0, 0, 255];
            }
        }
        MapData {
            id,
            faces,
            starts,
            pending: Mutex::new(Some(Buffers {
                positions,
                shapes,
                deviation,
            })),
        }
    }

    /// Which analysis these are of: the graphics card keeps its copy until this changes.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The first triangle and the number of triangles of a face or a patch, in the order
    /// they are drawn in.
    pub fn range(&self, owner: Owner) -> (u32, u32) {
        let slot = match owner {
            Owner::Face(i) => i,
            Owner::Patch(i) => self.faces + i,
        };
        (self.starts[slot], self.starts[slot + 1] - self.starts[slot])
    }

    /// The buffers, once: the first caller (the one that puts them on the graphics card)
    /// has them.
    pub fn take_buffers(&self) -> Option<Buffers> {
        self.pending.lock().ok()?.take()
    }
}

/// The faces of one kind, as the list shows them: the first rows by each order.
pub struct Group {
    /// The kind.
    pub kind: FaceKind,
    /// Faces of the file of this kind (for the leftover kind: the triangles, each of which
    /// is a face of the file).
    pub faces: usize,
    /// Triangles they cover.
    pub triangles: usize,
    /// Rows that exist: the faces of the kind, or the patches for the leftover kind.
    pub entries: usize,
    /// The first [`LIST_ROWS`] by area, the largest first.
    pub by_area: Vec<Owner>,
    /// The first [`LIST_ROWS`] by the largest deviation, the worst first.
    pub by_deviation: Vec<Owner>,
}

impl Group {
    /// The groups that have faces, the leftover triangles first.
    fn all(analysis: &Analysis) -> Vec<Group> {
        let order = [
            FaceKind::Leftover,
            FaceKind::Plane,
            FaceKind::Cylinder,
            FaceKind::Cone,
            FaceKind::Torus,
            FaceKind::Sphere,
            FaceKind::FreeForm,
        ];
        order
            .into_iter()
            .filter_map(|kind| {
                let totals = analysis.totals().of(kind);
                let owners: Vec<Owner> = if kind == FaceKind::Leftover {
                    (0..analysis.patches().len()).map(Owner::Patch).collect()
                } else {
                    (0..analysis.faces().len())
                        .filter(|&i| analysis.faces()[i].kind == kind)
                        .map(Owner::Face)
                        .collect()
                };
                if owners.is_empty() {
                    return None;
                }
                let best_by = |key: &dyn Fn(Owner) -> f64| {
                    let mut sorted = owners.clone();
                    sorted.sort_by(|&a, &b| key(b).total_cmp(&key(a)));
                    sorted.truncate(LIST_ROWS);
                    sorted
                };
                Some(Group {
                    kind,
                    faces: totals.faces,
                    triangles: totals.triangles,
                    entries: owners.len(),
                    by_area: best_by(&|o| analysis.get(o).area),
                    by_deviation: best_by(&|o| analysis.get(o).max_deviation),
                })
            })
            .collect()
    }
}

/// An analysis of a model, with everything made from it for the window.
pub struct Ready {
    /// The faces, as the conversion writes them.
    pub analysis: Arc<Analysis>,
    /// The triangles by face and their colours.
    pub data: Arc<MapData>,
    /// Where the ramp of the deviation ends (a distance in the unit of the model).
    pub scale: f64,
    /// The faces by kind for the list.
    pub groups: Vec<Group>,
    model: Arc<LoadedModel>,
    faces: FaceMode,
}

impl Ready {
    fn new(model: Arc<LoadedModel>, faces: FaceMode, analysis: Analysis, id: u64) -> Self {
        let analysis = Arc::new(analysis);
        let scale = deviation_scale(&analysis);
        let data = Arc::new(MapData::build(&analysis, scale, id));
        let groups = Group::all(&analysis);
        Ready {
            analysis,
            data,
            scale,
            groups,
            model,
            faces,
        }
    }
}

/// What the worker thread does: recognises the faces and makes what is drawn from them.
fn work(model: &Arc<LoadedModel>, faces: FaceMode, id: u64) -> Result<Ready, Error> {
    let analysis = analyse(model, faces)?;
    Ok(Ready::new(Arc::clone(model), faces, analysis, id))
}

enum State {
    /// Nothing is made, or what was made is for another model.
    Idle,
    Working {
        receiver: Receiver<Result<Ready, Error>>,
        model: Arc<LoadedModel>,
        faces: FaceMode,
    },
    Ready(Box<Ready>),
    Failed {
        failure: Failure,
        model: Arc<LoadedModel>,
        faces: FaceMode,
    },
}

impl State {
    /// Is this state about `model` and `faces`?
    fn is_for(&self, model: &Arc<LoadedModel>, faces: FaceMode) -> bool {
        match self {
            State::Idle => false,
            State::Working {
                model: m, faces: f, ..
            }
            | State::Failed {
                model: m, faces: f, ..
            } => Arc::ptr_eq(m, model) && *f == faces,
            State::Ready(ready) => Arc::ptr_eq(&ready.model, model) && ready.faces == faces,
        }
    }
}

/// What the window shows of an inspection, for the panels.
pub enum Status<'a> {
    /// The plain model is shown.
    Off,
    /// A map is chosen but the model cannot be exported, so there are no faces.
    Blocked,
    /// The worker is at it.
    Working,
    /// The worker did not succeed.
    Failed(&'a Failure),
    /// The map is there.
    Ready(&'a Ready),
}

/// The state of the inspection of the loaded model.
pub struct Inspection {
    mode: ViewMode,
    state: State,
    /// The model this inspection is of: when another one comes, everything starts again.
    model: Option<Arc<LoadedModel>>,
    /// The face or patch selected in the list, highlighted in the view.
    selected: Option<Owner>,
    /// Numbers the analyses, so that the graphics card can tell them apart.
    next_id: u64,
}

impl Default for Inspection {
    fn default() -> Self {
        Inspection {
            mode: ViewMode::Model,
            state: State::Idle,
            model: None,
            selected: None,
            next_id: 1,
        }
    }
}

impl Inspection {
    /// Which colours are chosen.
    pub fn mode(&self) -> ViewMode {
        self.mode
    }

    /// Chooses the colours. The analysis starts at the next [`Inspection::sync`].
    pub fn set_mode(&mut self, mode: ViewMode) {
        self.mode = mode;
    }

    /// The face or patch that is selected.
    pub fn selected(&self) -> Option<Owner> {
        self.selected
    }

    /// Selects `owner`, or clears the selection when it already is.
    pub fn toggle(&mut self, owner: Owner) {
        self.selected = if self.selected == Some(owner) {
            None
        } else {
            Some(owner)
        };
    }

    /// Once a frame, before anything is drawn: forgets what is not about the model and the
    /// faces asked for any more, starts the worker when a map is chosen and nothing is
    /// there for it, and takes in what the worker has finished. `exportable` says whether
    /// the model can be a solid at all (when it cannot, there are no faces to colour).
    pub fn sync(
        &mut self,
        ctx: &eframe::egui::Context,
        model: Option<&Arc<LoadedModel>>,
        faces: FaceMode,
        exportable: bool,
    ) {
        let same = match (&self.model, model) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            // Another model (or none): back to the plain view, with nothing kept.
            self.model = model.cloned();
            self.mode = ViewMode::Model;
            self.state = State::Idle;
            self.selected = None;
        }
        let Some(model) = model else { return };
        if !self.state.is_for(model, faces) {
            self.state = State::Idle;
            self.selected = None;
        }
        if self.mode != ViewMode::Model && exportable && matches!(self.state, State::Idle) {
            let (job_model, id) = (Arc::clone(model), self.next_id);
            self.next_id += 1;
            self.state = State::Working {
                receiver: spawn(ctx, move || work(&job_model, faces, id)),
                model: Arc::clone(model),
                faces,
            };
        }
        if let State::Working {
            receiver,
            model,
            faces,
        } = &self.state
        {
            let finished = match receiver.try_recv() {
                Ok(Ok(ready)) => Some(State::Ready(Box::new(ready))),
                Ok(Err(error)) => Some(State::Failed {
                    failure: Failure::Error(error),
                    model: Arc::clone(model),
                    faces: *faces,
                }),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(State::Failed {
                    failure: Failure::WorkerStopped,
                    model: Arc::clone(model),
                    faces: *faces,
                }),
            };
            if let Some(state) = finished {
                self.state = state;
            }
        }
    }

    /// What the panels show.
    pub fn status(&self, exportable: bool) -> Status<'_> {
        if self.mode == ViewMode::Model {
            return Status::Off;
        }
        match &self.state {
            State::Ready(ready) => Status::Ready(ready),
            State::Failed { failure, .. } => Status::Failed(failure),
            State::Working { .. } => Status::Working,
            State::Idle if !exportable => Status::Blocked,
            State::Idle => Status::Working,
        }
    }

    /// The analysis, if it is there for this model and these faces: the conversion
    /// writes the file from it instead of recognising the faces again.
    pub fn analysis_for(&self, model: &Arc<LoadedModel>, faces: FaceMode) -> Option<Arc<Analysis>> {
        match &self.state {
            State::Ready(ready) if ready.model_is(model) && ready.faces == faces => {
                Some(Arc::clone(&ready.analysis))
            }
            _ => None,
        }
    }

    /// What the 3D view draws from the analysis, if one is ready: the triangles (the graphics
    /// card keeps its copy while the analysis is kept, whichever view is shown) and, when a
    /// map is chosen, which colours to draw in place of the plain model.
    pub fn map_draw(&self) -> Option<MapDraw<'_>> {
        let State::Ready(ready) = &self.state else {
            return None;
        };
        let which = match self.mode {
            ViewMode::Model => None,
            ViewMode::Deviation => Some(Which::Deviation),
            ViewMode::Shapes => Some(Which::Shapes),
        };
        Some(MapDraw {
            data: &ready.data,
            which,
            highlight: self.selected.map(|owner| ready.data.range(owner)),
        })
    }

    /// An inspection that is done, for the tests of the panels (no thread).
    #[cfg(test)]
    pub fn computed(model: &Arc<LoadedModel>, faces: FaceMode, mode: ViewMode) -> Self {
        let ready = work(model, faces, 1).expect("a model that can be exported");
        Self::in_state(model, mode, State::Ready(Box::new(ready)))
    }

    /// An inspection whose worker has not answered, for the tests of the panels. The sender
    /// keeps the worker "running" for as long as it lives.
    #[cfg(test)]
    pub fn working(
        model: &Arc<LoadedModel>,
        faces: FaceMode,
        mode: ViewMode,
    ) -> (Self, std::sync::mpsc::Sender<Result<Ready, Error>>) {
        let (sender, receiver) = std::sync::mpsc::channel();
        let state = State::Working {
            receiver,
            model: Arc::clone(model),
            faces,
        };
        (Self::in_state(model, mode, state), sender)
    }

    /// An inspection whose worker has stopped without an answer, for the tests of the panels.
    #[cfg(test)]
    pub fn failed(model: &Arc<LoadedModel>, faces: FaceMode, mode: ViewMode) -> Self {
        let state = State::Failed {
            failure: Failure::WorkerStopped,
            model: Arc::clone(model),
            faces,
        };
        Self::in_state(model, mode, state)
    }

    #[cfg(test)]
    fn in_state(model: &Arc<LoadedModel>, mode: ViewMode, state: State) -> Self {
        Inspection {
            mode,
            state,
            model: Some(Arc::clone(model)),
            selected: None,
            next_id: 2,
        }
    }
}

impl Ready {
    fn model_is(&self, model: &Arc<LoadedModel>) -> bool {
        Arc::ptr_eq(&self.model, model)
    }
}

/// What the 3D view draws in place of the plain model.
pub struct MapDraw<'a> {
    /// The triangles and their colours.
    pub data: &'a Arc<MapData>,
    /// Which colours, or none for the plain model.
    pub which: Option<Which>,
    /// The first triangle and the number of triangles to show brighter, with the rest
    /// dimmed.
    pub highlight: Option<(u32, u32)>,
}

/// The analysis of a model, made on the spot, for the tests of the panels.
#[cfg(test)]
pub(crate) fn computed_ready(model: &Arc<LoadedModel>, faces: FaceMode) -> Ready {
    work(model, faces, 1).expect("a model that can be exported")
}

/// Models for the tests of this module and of the panels.
#[cfg(test)]
pub(crate) mod samples {
    use super::*;

    /// Writes `triangles` as an ASCII STL and reads it as the window does.
    pub(crate) fn model_of(name: &str, triangles: &[[[f32; 3]; 3]]) -> Arc<LoadedModel> {
        let mut text = String::from("solid t\n");
        for t in triangles {
            text.push_str("facet normal 0 0 0\nouter loop\n");
            for v in t {
                text.push_str(&format!("vertex {} {} {}\n", v[0], v[1], v[2]));
            }
            text.push_str("endloop\nendfacet\n");
        }
        text.push_str("endsolid t\n");
        let path = std::env::temp_dir().join(format!(
            "solidify_gui_inspect_{}_{name}.stl",
            std::process::id()
        ));
        std::fs::write(&path, text).unwrap();
        let model = solidify_core::load(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        Arc::new(model)
    }

    /// The cube `[0, size]^3` with a face of two triangles on each side.
    pub(crate) fn cube(name: &str, size: f32) -> Arc<LoadedModel> {
        model_of(name, &cube_triangles(size, 0.0))
    }

    /// `count` cubes of side 1, two apart along x: six flat faces each, in as many solids.
    pub(crate) fn cubes(name: &str, count: usize) -> Arc<LoadedModel> {
        let triangles: Vec<_> = (0..count)
            .flat_map(|k| cube_triangles(1.0, 2.0 * k as f32))
            .collect();
        model_of(name, &triangles)
    }

    /// The triangles of the cube `[0, size]^3`, moved by `shift` along x.
    fn cube_triangles(size: f32, shift: f32) -> Vec<[[f32; 3]; 3]> {
        let c = |x: f32, y: f32, z: f32| [shift + x * size, y * size, z * size];
        let quads = [
            [c(0., 0., 0.), c(0., 1., 0.), c(1., 1., 0.), c(1., 0., 0.)],
            [c(0., 0., 1.), c(1., 0., 1.), c(1., 1., 1.), c(0., 1., 1.)],
            [c(0., 0., 0.), c(1., 0., 0.), c(1., 0., 1.), c(0., 0., 1.)],
            [c(0., 1., 0.), c(0., 1., 1.), c(1., 1., 1.), c(1., 1., 0.)],
            [c(0., 0., 0.), c(0., 0., 1.), c(0., 1., 1.), c(0., 1., 0.)],
            [c(1., 0., 0.), c(1., 1., 0.), c(1., 1., 1.), c(1., 0., 1.)],
        ];
        quads
            .iter()
            .flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]])
            .collect()
    }

    /// A closed solid of revolution about the z axis (see the profile in `revolution` of the
    /// library's tests): `profile` lists points (distance from the axis, height) counter-
    /// clockwise, and `sides` flat facets go round it.
    pub(crate) fn revolved(name: &str, profile: &[(f64, f64)], sides: usize) -> Arc<LoadedModel> {
        let point = |p: (f64, f64), i: usize| -> [f32; 3] {
            let a = std::f64::consts::TAU * i as f64 / sides as f64;
            [(p.0 * a.cos()) as f32, (p.0 * a.sin()) as f32, p.1 as f32]
        };
        let mut triangles = Vec::new();
        for k in 0..profile.len() {
            let (p, q) = (profile[k], profile[(k + 1) % profile.len()]);
            if p.0 == 0.0 && q.0 == 0.0 {
                continue;
            }
            for i in 0..sides {
                let j = (i + 1) % sides;
                let (a, b, c, d) = (point(p, i), point(p, j), point(q, j), point(q, i));
                if p.0 == 0.0 {
                    triangles.push([a, c, d]);
                } else if q.0 == 0.0 {
                    triangles.push([a, b, c]);
                } else {
                    triangles.push([a, b, c]);
                    triangles.push([a, c, d]);
                }
            }
        }
        model_of(name, &triangles)
    }

    /// A round pin (radius 5, height 12, 48 facets) with a 45 degree chamfer: two flat
    /// faces, a cylinder and a cone.
    pub(crate) fn chamfered_pin(name: &str) -> Arc<LoadedModel> {
        revolved(
            name,
            &[
                (0.0, 0.0),
                (5.0, 0.0),
                (5.0, 11.0),
                (4.0, 12.0),
                (0.0, 12.0),
            ],
            48,
        )
    }

    /// A plate with a countersunk hole: a cylinder and a cone that are holes.
    pub(crate) fn countersunk_plate(name: &str) -> Arc<LoadedModel> {
        revolved(
            name,
            &[(3.0, 0.0), (10.0, 0.0), (10.0, 5.0), (4.5, 5.0), (3.0, 3.5)],
            48,
        )
    }

    /// The triangles of a round pin (radius 5, height 12, `sides` flat facets, the caps fanned
    /// from their centres), which a CAD exporter would write for a cylinder.
    pub(crate) fn pin_triangles(sides: usize) -> Vec<[[f32; 3]; 3]> {
        let ring = |z: f32| -> Vec<[f32; 3]> {
            (0..sides)
                .map(|k| {
                    let a = std::f64::consts::TAU * k as f64 / sides as f64;
                    [(5.0 * a.cos()) as f32, (5.0 * a.sin()) as f32, z]
                })
                .collect()
        };
        let (bottom, top) = (ring(0.0), ring(12.0));
        let mut triangles = Vec::new();
        for k in 0..sides {
            let j = (k + 1) % sides;
            triangles.push([[0., 0., 12.], top[k], top[j]]);
            triangles.push([[0., 0., 0.], bottom[j], bottom[k]]);
            triangles.push([bottom[k], bottom[j], top[j]]);
            triangles.push([bottom[k], top[j], top[k]]);
        }
        triangles
    }

    /// The triangles of a sphere of radius 10 in `stacks` x `slices` quads (two triangles each,
    /// one at the poles).
    pub(crate) fn sphere_triangles(stacks: usize, slices: usize) -> Vec<[[f32; 3]; 3]> {
        use std::f64::consts::{PI, TAU};
        let vertex = |i: usize, j: usize| -> [f32; 3] {
            if i == 0 {
                return [0.0, 0.0, 10.0];
            }
            if i == stacks {
                return [0.0, 0.0, -10.0];
            }
            let (theta, phi) = (
                PI * i as f64 / stacks as f64,
                TAU * (j % slices) as f64 / slices as f64,
            );
            [
                (10.0 * theta.sin() * phi.cos()) as f32,
                (10.0 * theta.sin() * phi.sin()) as f32,
                (10.0 * theta.cos()) as f32,
            ]
        };
        let mut triangles = Vec::new();
        for i in 0..stacks {
            for j in 0..slices {
                let (a, b, c, d) = (
                    vertex(i, j),
                    vertex(i + 1, j),
                    vertex(i + 1, j + 1),
                    vertex(i, j + 1),
                );
                if i > 0 {
                    triangles.push([a, d, c]);
                }
                if i + 1 < stacks {
                    triangles.push([a, c, b]);
                }
            }
        }
        triangles
    }

    /// A tetrahedron: four faces of one triangle each, which no face takes.
    pub(crate) fn tetrahedron(name: &str) -> Arc<LoadedModel> {
        let (o, x, y, z) = ([0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]);
        model_of(name, &[[o, y, x], [o, z, y], [o, x, z], [x, y, z]])
    }
}

#[cfg(test)]
mod tests {
    use super::samples::*;
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn the_ramp_runs_through_its_stops_and_stays_inside_them() {
        for (i, stop) in RAMP.iter().enumerate() {
            let at = ramp(i as f32 / (RAMP.len() - 1) as f32);
            for k in 0..3 {
                assert!((at[k] - stop[k]).abs() < 1e-6, "stop {i}");
            }
        }
        // Halfway between two stops, the mean of them.
        let middle = ramp(0.125);
        for k in 0..3 {
            assert!((middle[k] - (RAMP[0][k] + RAMP[1][k]) / 2.0).abs() < 1e-6);
        }
        assert_eq!(ramp(-3.0), ramp(0.0));
        assert_eq!(ramp(7.0), ramp(1.0));
        assert_eq!(ramp(f32::NAN).len(), 3);
    }

    #[test]
    fn the_kinds_have_colours_that_can_be_told_apart_and_none_is_the_back_orange() {
        let all: Vec<[u8; 3]> = FaceKind::ALL.iter().map(|&k| kind_colour(k)).collect();
        let distance = |a: [u8; 3], b: [u8; 3]| {
            (0..3)
                .map(|k| (f64::from(a[k]) - f64::from(b[k])).powi(2))
                .sum::<f64>()
                .sqrt()
        };
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert!(distance(*a, *b) > 60.0, "{a:?} and {b:?} are too alike");
            }
            // The orange of surfaces seen from behind (see `viewer.rs`).
            assert!(distance(*a, [242, 140, 64]) > 60.0, "{a:?} looks like it");
        }
    }

    #[test]
    fn levels_scale_clamp_and_never_depend_on_a_nan() {
        assert_eq!(level(0.0, 2.0), 0);
        assert_eq!(level(1.0, 2.0), 128);
        assert_eq!(level(2.0, 2.0), 255);
        assert_eq!(level(5.0, 2.0), 255);
        assert_eq!(level(-1.0, 2.0), 0);
        assert_eq!(level(f32::NAN, 2.0), 0);
        assert_eq!(level(f32::INFINITY, 2.0), 255);
    }

    #[test]
    fn a_perfect_model_gets_the_noise_floor_as_its_scale() {
        let cube = cube("floor", 10.0);
        let analysis = analyse(&cube, FaceMode::Aligned).unwrap();
        let scale = deviation_scale(&analysis);
        let diagonal = 10.0 * 3f64.sqrt();
        assert!((scale - NOISE_FLOOR * diagonal).abs() < 1e-12, "{scale}");
        // Everything is blue.
        let data = MapData::build(&analysis, scale, 1);
        let buffers = data.take_buffers().unwrap();
        assert!(buffers.deviation.iter().all(|c| c[0] == 0));
        assert!(data.take_buffers().is_none(), "the buffers are given once");
    }

    #[test]
    fn the_triangles_of_a_face_are_one_range_and_have_its_colour() {
        let pin = chamfered_pin("ranges");
        let analysis = analyse(&pin, FaceMode::Aligned).unwrap();
        let scale = deviation_scale(&analysis);
        let data = MapData::build(&analysis, scale, 7);
        assert_eq!(data.id(), 7);

        let buffers = data.take_buffers().unwrap();
        let triangles = analysis.mesh().triangles.len();
        assert_eq!(buffers.positions.len(), triangles * 9);
        assert_eq!(buffers.shapes.len(), triangles * 3);
        // The ranges tile the buffer, in the order of the faces, with no gap.
        let mut next = 0;
        let owners: Vec<Owner> = (0..analysis.faces().len())
            .map(Owner::Face)
            .chain((0..analysis.patches().len()).map(Owner::Patch))
            .collect();
        for &owner in &owners {
            let (first, count) = data.range(owner);
            assert_eq!(first, next);
            assert_eq!(count as usize, analysis.get(owner).triangles);
            next += count;
            // Every triangle of the range has the colour of the kind of the face.
            let [r, g, b] = kind_colour(analysis.get(owner).kind);
            for corner in first as usize * 3..(first + count) as usize * 3 {
                assert_eq!(buffers.shapes[corner], [r, g, b, 255]);
            }
        }
        assert_eq!(next as usize, triangles);
        // And the corners are those of the triangles of that face: every triangle of the mesh
        // is somewhere in its owner's range.
        let mut seen = vec![0usize; owners.len()];
        for (t, corners) in analysis.mesh().triangles.iter().enumerate() {
            let owner = analysis.owner(t);
            let index = match owner {
                Owner::Face(i) => i,
                Owner::Patch(i) => analysis.faces().len() + i,
            };
            let (first, count) = data.range(owner);
            let corner_positions: Vec<[f32; 3]> = corners
                .iter()
                .map(|&v| analysis.mesh().vertices[v as usize])
                .collect();
            let found = (first..first + count).any(|at| {
                (0..3).all(|k| {
                    let p = at as usize * 9 + k * 3;
                    buffers.positions[p..p + 3] == corner_positions[k]
                })
            });
            assert!(found, "triangle {t} is not in the range of its face");
            seen[index] += 1;
        }
        assert!(seen.iter().all(|&n| n > 0));
    }

    #[test]
    fn a_vertex_that_is_off_shows_as_a_level_in_the_deviation_buffer() {
        let pin = chamfered_pin("levels");
        let analysis = analyse(&pin, FaceMode::Aligned).unwrap();
        // A scale of twice the largest deviation: the worst vertex is halfway.
        let largest = analysis.deviation().max;
        assert!(largest > 0.0, "a turned pin has noise to show");
        let data = MapData::build(&analysis, 2.0 * largest, 1);
        let buffers = data.take_buffers().unwrap();
        let top = buffers.deviation.iter().map(|c| c[0]).max().unwrap();
        assert!((126..=129).contains(&top), "{top}");
        assert!(buffers.deviation.iter().all(|c| c[1] == 0 && c[3] == 255));
    }

    #[test]
    fn groups_list_the_leftover_triangles_first_and_each_kind_by_its_orders() {
        let pin = chamfered_pin("groups");
        let ready = work(&pin, FaceMode::Aligned, 1).unwrap();
        let kinds: Vec<FaceKind> = ready.groups.iter().map(|g| g.kind).collect();
        assert_eq!(
            kinds,
            [FaceKind::Plane, FaceKind::Cylinder, FaceKind::Cone],
            "no leftovers here, and empty groups are not listed"
        );
        let planes = &ready.groups[0];
        assert_eq!(
            (planes.faces, planes.entries, planes.by_area.len()),
            (2, 2, 2)
        );
        let area = |o: Owner| ready.analysis.get(o).area;
        assert!(area(planes.by_area[0]) >= area(planes.by_area[1]));
        let deviation = |o: Owner| ready.analysis.get(o).max_deviation;
        assert!(deviation(planes.by_deviation[0]) >= deviation(planes.by_deviation[1]));

        // A tetrahedron has nothing but leftovers: one patch, with its four triangles.
        let tetra = work(&tetrahedron("groups"), FaceMode::Aligned, 2).unwrap();
        assert_eq!(tetra.groups.len(), 1);
        let left = &tetra.groups[0];
        assert_eq!(left.kind, FaceKind::Leftover);
        assert_eq!((left.faces, left.triangles, left.entries), (4, 4, 1));
        assert_eq!(left.by_area, [Owner::Patch(0)]);
    }

    #[test]
    fn a_group_keeps_only_the_rows_the_list_shows() {
        // A pin cut in as many flat faces as there are sides: more faces than rows.
        let sides = LIST_ROWS + 40;
        let model = model_of("many", &pin_triangles(sides));
        // Planar: every side is a flat face of its own.
        let ready = work(&model, FaceMode::Planar, 1).unwrap();
        let planes = ready
            .groups
            .iter()
            .find(|g| g.kind == FaceKind::Plane)
            .unwrap();
        assert_eq!(planes.entries, sides + 2);
        assert_eq!(planes.by_area.len(), LIST_ROWS);
        assert_eq!(planes.by_deviation.len(), LIST_ROWS);
        // Largest first: the two caps, then the sides.
        let areas: Vec<f64> = planes
            .by_area
            .iter()
            .map(|&o| ready.analysis.get(o).area)
            .collect();
        assert!(areas.windows(2).all(|w| w[0] >= w[1]));
    }

    /// An inspection of `model` with `mode` chosen: the window shows the model first and the
    /// user chooses afterwards, and choosing before would be undone by the model arriving.
    fn chosen(model: &Arc<LoadedModel>, mode: ViewMode) -> Inspection {
        let mut inspection = Inspection::default();
        let ctx = eframe::egui::Context::default();
        inspection.sync(&ctx, Some(model), FaceMode::Aligned, true);
        inspection.set_mode(mode);
        inspection
    }

    /// Runs `sync` until the worker has answered.
    fn settle(inspection: &mut Inspection, model: &Arc<LoadedModel>, faces: FaceMode) {
        let ctx = eframe::egui::Context::default();
        let started = Instant::now();
        loop {
            inspection.sync(&ctx, Some(model), faces, true);
            if !matches!(inspection.status(true), Status::Working) {
                return;
            }
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "the worker is lost"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn nothing_is_made_until_a_map_is_chosen() {
        let model = cube("idle", 1.0);
        let ctx = eframe::egui::Context::default();
        let mut inspection = Inspection::default();
        inspection.sync(&ctx, Some(&model), FaceMode::Aligned, true);
        assert!(matches!(inspection.status(true), Status::Off));
        assert!(inspection.map_draw().is_none());
        assert!(inspection.analysis_for(&model, FaceMode::Aligned).is_none());
        assert!(matches!(inspection.state, State::Idle));
    }

    #[test]
    fn choosing_a_map_makes_the_analysis_in_the_background_and_keeps_it() {
        let model = chamfered_pin("background");
        let mut inspection = chosen(&model, ViewMode::Deviation);
        let ctx = eframe::egui::Context::default();
        inspection.sync(&ctx, Some(&model), FaceMode::Aligned, true);
        assert!(
            matches!(inspection.status(true), Status::Working | Status::Ready(_)),
            "the first frame starts the worker and does not wait for it"
        );
        settle(&mut inspection, &model, FaceMode::Aligned);
        let Status::Ready(ready) = inspection.status(true) else {
            panic!("not ready");
        };
        assert_eq!(ready.analysis.faces().len(), 4);
        let first_id = ready.data.id();
        let draw = inspection.map_draw().unwrap();
        assert_eq!(draw.which, Some(Which::Deviation));
        assert!(draw.highlight.is_none());
        // Going from one map to the other changes nothing that was made.
        inspection.set_mode(ViewMode::Shapes);
        inspection.sync(&ctx, Some(&model), FaceMode::Aligned, true);
        assert_eq!(inspection.map_draw().unwrap().which, Some(Which::Shapes));
        assert_eq!(inspection.map_draw().unwrap().data.id(), first_id);
        // Back to the model and to a map again: still the same analysis.
        inspection.set_mode(ViewMode::Model);
        inspection.sync(&ctx, Some(&model), FaceMode::Aligned, true);
        // (the triangles stay, for the graphics card to keep its copy, but no colours are asked)
        let plain = inspection.map_draw().unwrap();
        assert_eq!((plain.which, plain.data.id()), (None, first_id));
        inspection.set_mode(ViewMode::Shapes);
        inspection.sync(&ctx, Some(&model), FaceMode::Aligned, true);
        assert_eq!(inspection.map_draw().unwrap().data.id(), first_id);
    }

    #[test]
    fn what_is_made_is_what_the_conversion_would_write() {
        let model = chamfered_pin("reuse");
        let mut inspection = chosen(&model, ViewMode::Shapes);
        settle(&mut inspection, &model, FaceMode::Aligned);
        let analysis = inspection
            .analysis_for(&model, FaceMode::Aligned)
            .expect("the analysis is there for this model and these faces");
        // Not for other faces, nor for another model.
        assert!(inspection.analysis_for(&model, FaceMode::Planar).is_none());
        let other = chamfered_pin("reuse_other");
        assert!(inspection.analysis_for(&other, FaceMode::Aligned).is_none());
        // And the counts are those of the conversion.
        let out =
            std::env::temp_dir().join(format!("solidify_gui_inspect_{}.step", std::process::id()));
        let _ = std::fs::remove_file(&out);
        let options = solidify_core::ExportOptions::default();
        let written = analysis.export(&out, &options).unwrap();
        let direct = solidify_core::export_with(
            &model,
            solidify_core::OutputFormat::Step,
            &out,
            &solidify_core::ExportOptions {
                overwrite: true,
                ..options
            },
            FaceMode::Aligned,
        )
        .unwrap();
        let _ = std::fs::remove_file(&out);
        assert_eq!(written.faces, direct.faces);
        assert_eq!(written.bytes, direct.bytes);
        assert_eq!(written.max_deviation, direct.max_deviation);
    }

    #[test]
    fn another_face_mode_makes_the_analysis_again() {
        let model = chamfered_pin("surfaces");
        let mut inspection = chosen(&model, ViewMode::Shapes);
        settle(&mut inspection, &model, FaceMode::Aligned);
        let Status::Ready(aligned) = inspection.status(true) else {
            panic!()
        };
        let aligned_id = aligned.data.id();
        assert_eq!(aligned.analysis.faces().len(), 4);
        // Faces that are merged flat only: the cylinder and the cone are rings of flat faces.
        settle(&mut inspection, &model, FaceMode::Planar);
        let Status::Ready(planar) = inspection.status(true) else {
            panic!()
        };
        assert_ne!(planar.data.id(), aligned_id);
        assert!(planar.analysis.faces().len() > 4);
        assert!(inspection.analysis_for(&model, FaceMode::Aligned).is_none());
        assert!(inspection.analysis_for(&model, FaceMode::Planar).is_some());
    }

    #[test]
    fn another_model_goes_back_to_the_plain_view_and_forgets_the_selection() {
        let one = chamfered_pin("one");
        let two = cube("two", 3.0);
        let mut inspection = chosen(&one, ViewMode::Deviation);
        settle(&mut inspection, &one, FaceMode::Aligned);
        inspection.toggle(Owner::Face(1));
        assert_eq!(inspection.selected(), Some(Owner::Face(1)));
        assert!(inspection.map_draw().unwrap().highlight.is_some());
        let ctx = eframe::egui::Context::default();
        inspection.sync(&ctx, Some(&two), FaceMode::Aligned, true);
        assert_eq!(inspection.mode(), ViewMode::Model);
        assert!(inspection.selected().is_none());
        assert!(matches!(inspection.status(true), Status::Off));
        assert!(inspection.analysis_for(&one, FaceMode::Aligned).is_none());
        // No model at all: the same.
        inspection.set_mode(ViewMode::Shapes);
        inspection.sync(&ctx, None, FaceMode::Aligned, true);
        assert_eq!(inspection.mode(), ViewMode::Model);
    }

    #[test]
    fn selecting_a_face_twice_clears_the_selection_and_the_highlight_is_its_range() {
        let pin = chamfered_pin("select");
        let mut inspection = Inspection::computed(&pin, FaceMode::Aligned, ViewMode::Shapes);
        inspection.toggle(Owner::Face(2));
        let draw = inspection.map_draw().unwrap();
        let expected = draw.data.range(Owner::Face(2));
        assert_eq!(draw.highlight, Some(expected));
        inspection.toggle(Owner::Face(3));
        assert_eq!(inspection.selected(), Some(Owner::Face(3)));
        inspection.toggle(Owner::Face(3));
        assert_eq!(inspection.selected(), None);
        assert_eq!(inspection.map_draw().unwrap().highlight, None);
    }

    #[test]
    fn a_model_that_cannot_be_exported_is_blocked_and_nothing_is_started() {
        let model = cube("blocked", 1.0);
        let ctx = eframe::egui::Context::default();
        let mut inspection = chosen(&model, ViewMode::Shapes);
        inspection.sync(&ctx, Some(&model), FaceMode::Aligned, false);
        assert!(matches!(inspection.status(false), Status::Blocked));
        assert!(matches!(inspection.state, State::Idle));
        // When it can be exported after all (the repair came later), the worker starts.
        settle(&mut inspection, &model, FaceMode::Aligned);
        assert!(matches!(inspection.status(true), Status::Ready(_)));
    }

    #[test]
    fn a_model_the_library_refuses_is_a_failure_that_says_why() {
        // Three faces of a tetrahedron: an open surface.
        let (o, x, y, z) = ([0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]);
        let open = model_of("open", &[[o, y, x], [o, z, y], [o, x, z]]);
        let mut inspection = chosen(&open, ViewMode::Deviation);
        settle(&mut inspection, &open, FaceMode::Aligned);
        let Status::Failed(failure) = inspection.status(true) else {
            panic!("an open surface has no faces to colour");
        };
        let text = failure.text(crate::i18n::Lang::English);
        assert!(text.contains("solid"), "{text}");
        assert!(inspection.map_draw().is_none());
    }

    /// `cargo test --release -p solidify-gui -- --ignored --nocapture the_work_of_the_worker`
    /// times what the worker does for a model of about 200,000 triangles, and counts what it
    /// makes (see `doc/design/inspect-design.md`).
    #[test]
    #[ignore = "a measurement, not a check"]
    fn the_work_of_the_worker() {
        let model = model_of("measure", &sphere_triangles(300, 333));
        let t = Instant::now();
        let analysis = analyse(&model, FaceMode::Aligned).unwrap();
        let analysed = t.elapsed();
        let t = Instant::now();
        let scale = deviation_scale(&analysis);
        let scaled = t.elapsed();
        let t = Instant::now();
        let data = MapData::build(&analysis, scale, 1);
        let built = t.elapsed();
        let t = Instant::now();
        let groups = Group::all(&analysis);
        let grouped = t.elapsed();
        let buffers = data.take_buffers().unwrap();
        let bytes =
            buffers.positions.len() * 4 + (buffers.shapes.len() + buffers.deviation.len()) * 4;
        println!(
            "{} triangles, {} faces: analyse {:.2} s, scale {:.3} s, buffers {:.3} s ({:.1} MB), groups {:.3} s ({} groups)",
            analysis.mesh().triangles.len(),
            analysis.faces().len(),
            analysed.as_secs_f64(),
            scaled.as_secs_f64(),
            built.as_secs_f64(),
            bytes as f64 / 1e6,
            grouped.as_secs_f64(),
            groups.len()
        );
    }
}
