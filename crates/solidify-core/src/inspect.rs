// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Looking at the result before it is written: which face every triangle became, how
//! far every vertex is from the result, and the numbers of every face.
//!
//! [`analyse`] runs the recognition of the exporter (the same code, with the same
//! [`FaceMode`]) and keeps what it found in an [`Analysis`]: the faces, in the order they
//! have in the STEP file, the face of every triangle, the distance of every vertex of the
//! mesh from the result and the statistics of those distances. The analysis owns the faces
//! that [`Analysis::export`] writes, so what an interface shows **is** what the file will
//! have, and converting from an analysis does not recognise a second time.
//!
//! **Faces and leftovers.** A flat face made of several triangles and a curved face are
//! *recognised* faces, each with its numbers ([`Geometry`]). A triangle that is part of no
//! such face stays a face of its own in the file (a flat triangle). They are not listed one
//! by one, there can be hundreds of thousands: the leftover triangles that touch along an
//! edge form a *patch*, and the patches are reported like faces with the kind
//! [`FaceKind::Leftover`].
//!
//! **Deviation.** The distance of a vertex is the one of M4 (see [`ExportReport`]): for a
//! vertex of a face, its distance from the surface of the face, for a vertex that became a
//! corner, the distance it was moved. It is not the gap between the flat facets of a
//! tessellated curve and the true surface, which belongs to the mesh. The deviation of a
//! face is taken over the corners of its triangles.
//!
//! **Report.** [`Analysis::report_json`] and [`Analysis::report_csv`] write the faces for a
//! machine, in a format that is versioned and does not change between versions of the
//! program except by raising [`REPORT_VERSION`]; the tests of this file pin it.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use crate::brep::{Brep, Curve, Surface};
use crate::convert::{
    ExportOptions, ExportReport, FaceMode, check_output, part_name, recognition, report_of,
    solid_warnings, step_options, write_atomically, write_together,
};
use crate::curved::{Curved, Kind};
use crate::nesting::Role;
use crate::nurbs::{StudyOptions, survey};
use crate::nurbs_faces::{NurbsReport, with_nurbs};
use crate::objects::{ObjectInfo, object_label, solid_names};
use crate::solid::{Solid, prepare};
use crate::step::write_brep;
use crate::unit::LengthUnit;
use crate::validate::{cross, dot, norm, sub};
use crate::{Error, LoadedModel, Mesh, Result, Warning};

/// The version of the face report. Raised when a key is removed, renamed or changes its
/// meaning; adding keys at the end of an object does not change it.
pub const REPORT_VERSION: u32 = 1;

/// Why `Analysis::new` has no B-spline face to describe: they come from `nurbs_faces.rs`, after the
/// analysis, into a copy of its B-rep.
const NO_NURBS: &str = "an analysis is made before any face lies on a B-spline surface";

/// What a face became.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FaceKind {
    /// A flat face of several triangles.
    Plane,
    /// A cylinder (a hole, a boss, a fillet along a line).
    Cylinder,
    /// A cone (a chamfer, a countersink).
    Cone,
    /// A torus (a fillet round a circular edge).
    Torus,
    /// A sphere (a dome, a rounded corner).
    Sphere,
    /// A free-form wall: a B-spline curve swept along a line.
    FreeForm,
    /// Triangles that no face took: each is a flat face of its own in the file.
    Leftover,
}

impl FaceKind {
    /// Every kind, in the order the reports list them.
    pub const ALL: [FaceKind; 7] = [
        FaceKind::Plane,
        FaceKind::Cylinder,
        FaceKind::Cone,
        FaceKind::Torus,
        FaceKind::Sphere,
        FaceKind::FreeForm,
        FaceKind::Leftover,
    ];

    /// The position of the kind in [`FaceKind::ALL`].
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|&k| k == self)
            .expect("every kind is listed")
    }

    /// The word the reports use: `plane`, `cylinder`, `cone`, `torus`, `sphere`,
    /// `free-form`, `leftover`.
    pub fn key(self) -> &'static str {
        match self {
            FaceKind::Plane => "plane",
            FaceKind::Cylinder => "cylinder",
            FaceKind::Cone => "cone",
            FaceKind::Torus => "torus",
            FaceKind::Sphere => "sphere",
            FaceKind::FreeForm => "free-form",
            FaceKind::Leftover => "leftover",
        }
    }
}

/// How many of each kind of edge a face is bounded by, counting every use of an edge in
/// its loops (a seam is used twice).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EdgeUses {
    /// Straight edges.
    pub lines: usize,
    /// Circles and arcs.
    pub circles: usize,
    /// Free-form curves (B-splines).
    pub b_splines: usize,
}

/// The numbers that describe a face, in the unit of the model.
#[derive(Debug, Clone, PartialEq)]
pub enum Geometry {
    /// A plane: points `p` with `normal . p = offset`; the normal points out of the solid.
    Plane {
        /// Unit normal.
        normal: [f64; 3],
        /// Distance of the plane from the origin, along the normal.
        offset: f64,
    },
    /// A cylinder.
    Cylinder {
        /// A point of the axis.
        point: [f64; 3],
        /// Unit direction of the axis.
        axis: [f64; 3],
        /// The radius.
        radius: f64,
        /// How far the face extends along the axis.
        length: f64,
        /// The material is outside the surface (a hole).
        concave: bool,
    },
    /// A cone.
    Cone {
        /// The apex.
        apex: [f64; 3],
        /// Unit direction of the axis, towards the side where the cone widens.
        axis: [f64; 3],
        /// The angle between the axis and the surface, in degrees.
        half_angle: f64,
        /// How far the face extends along the axis.
        length: f64,
        /// The material is outside the surface (a countersink).
        concave: bool,
    },
    /// A torus.
    Torus {
        /// The centre.
        centre: [f64; 3],
        /// Unit direction of the axis.
        axis: [f64; 3],
        /// The radius of the circle the tube follows.
        major: f64,
        /// The radius of the tube.
        minor: f64,
        /// The material is outside the surface.
        concave: bool,
    },
    /// A sphere.
    Sphere {
        /// The centre.
        centre: [f64; 3],
        /// The radius.
        radius: f64,
        /// The material is outside the surface.
        concave: bool,
    },
    /// A free-form wall.
    FreeForm {
        /// A point of the plane of the profile.
        origin: [f64; 3],
        /// Unit direction the profile is swept along.
        axis: [f64; 3],
        /// Control points of the B-spline profile.
        control_points: usize,
        /// How far the wall extends along the axis.
        length: f64,
        /// The material is outside the surface.
        concave: bool,
    },
    /// Leftover triangles: nothing to say.
    Leftover,
}

/// A recognised face, or a patch of leftover triangles.
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    /// The number of the face in the STEP file (counting from 0, in the order of the
    /// file) for a recognised face; the number of the patch for a patch.
    pub id: usize,
    /// What it became.
    pub kind: FaceKind,
    /// Triangles of the mesh it covers.
    pub triangles: usize,
    /// The area of those triangles.
    pub area: f64,
    /// The lowest and highest coordinates of their corners.
    pub bounds: [[f64; 3]; 2],
    /// The largest distance of a corner of its triangles from the result.
    pub max_deviation: f64,
    /// The mean of that distance over the corners of its triangles.
    pub mean_deviation: f64,
    /// Its numbers.
    pub geometry: Geometry,
    /// What bounds it; zero for a patch.
    pub edges: EdgeUses,
}

/// Whose triangle it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// A recognised face: its place in [`Analysis::faces`].
    Face(usize),
    /// A leftover patch: its place in [`Analysis::patches`].
    Patch(usize),
}

/// Statistics of the distance of the vertices of the mesh from the result.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Deviation {
    /// Vertices measured.
    pub vertices: usize,
    /// The largest distance (the `max_deviation` of the [`ExportReport`]).
    pub max: f64,
    /// The mean distance (the `mean_deviation` of the [`ExportReport`]).
    pub mean: f64,
    /// 95% of the vertices are not further than this (nearest rank).
    pub p95: f64,
    /// 99% of the vertices are not further than this (nearest rank).
    pub p99: f64,
}

/// What the faces of one kind add up to.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KindTotals {
    /// Faces of the file: for the leftover kind, the leftover triangles.
    pub faces: usize,
    /// Triangles they cover.
    pub triangles: usize,
    /// Their area.
    pub area: f64,
}

/// What all the faces add up to.
#[derive(Debug, Clone, PartialEq)]
pub struct Totals {
    /// Faces of the STEP file.
    pub faces: usize,
    /// Triangles of the mesh.
    pub triangles: usize,
    /// Their area.
    pub area: f64,
    /// Totals by kind, in the order of [`FaceKind::ALL`].
    pub kinds: [KindTotals; 7],
    /// Patches of leftover triangles.
    pub patches: usize,
    /// Edges of the STEP file by kind.
    pub edges: EdgeUses,
}

impl Totals {
    /// The totals of one kind.
    pub fn of(&self, kind: FaceKind) -> &KindTotals {
        &self.kinds[kind.index()]
    }
}

/// The recognised faces of a model, as the exporter will write them.
#[derive(Debug)]
pub struct Analysis {
    path: PathBuf,
    /// Which object of its file the model is, when the file holds several.
    object: Option<ObjectInfo>,
    mode: FaceMode,
    mesh: Mesh,
    flipped: bool,
    dropped_triangles: usize,
    brep: Brep,
    faces: Vec<Face>,
    patches: Vec<Face>,
    /// The owner of every triangle: below `faces.len()` a face, from there a patch.
    owner: Vec<u32>,
    totals: Totals,
    deviation: Deviation,
}

/// Recognises the faces of `model` the way [`export_with`](crate::export_with) does for
/// `faces`, and keeps them.
///
/// # Errors
/// The same as the export: [`Error::Unsuitable`] when the model cannot be a solid.
pub fn analyse(model: &LoadedModel, faces: FaceMode) -> Result<Analysis> {
    analyse_with_fit(model, faces, crate::fit::BY_DEFAULT)
}

/// [`analyse`] with the switch of fitting (see [`export_with_fit`](crate::export_with_fit)).
///
/// # Errors
/// The same as [`analyse`].
pub fn analyse_with_fit(model: &LoadedModel, faces: FaceMode, fit: bool) -> Result<Analysis> {
    analysed(model, faces, fit, crate::solid::FIT_BUDGET_SHARES, false)
}

/// [`analyse_with_fit`] for `--nurbs` (see [`Analysis::export_nurbs`]): the faces that fitting finds are judged with one
/// share of the budget, which is what fitting was let add before and what the patches of `--nurbs` were first made
/// beside, and with the normal budget where that leaves clearly fewer faces. The second search is made only where
/// triangles are left loose: a wider budget takes in what the first one leaves.
///
/// # Errors
/// The same as [`analyse`].
pub fn analyse_for_nurbs(model: &LoadedModel, faces: FaceMode, fit: bool) -> Result<Analysis> {
    let narrow = analysed(
        model,
        faces,
        fit,
        crate::solid::FIT_BUDGET_SHARES_NURBS,
        true,
    )?;
    if !fit || narrow.totals().patches == 0 {
        return Ok(narrow); // the budget is that of fitting, and a wider one takes in loose triangles: nothing to choose
    }
    let wide = analysed(model, faces, fit, crate::solid::FIT_BUDGET_SHARES, true)?;
    Ok(
        if wide_is_clearly_fewer(wide.totals().faces, narrow.totals().faces) {
            wide
        } else {
            narrow
        },
    )
}

/// Is the search with the normal budget clearly fewer faces than the one with one share? A wider budget takes in the
/// faces that fitting finds with more deviation and gives back whole the thin ones that this deviation passes (the
/// two builds differ in what is found, not by a few faces), so, as for the build with the coarser tolerance of a
/// rounded file (`planar::MIN_GAIN`), a build is taken where it is clearly fewer faces: a gain of a few in a hundred
/// is not worth the other faces that come with it.
fn wide_is_clearly_fewer(wide: usize, narrow: usize) -> bool {
    wide as f64 <= crate::planar::MIN_GAIN * narrow as f64
}

fn analysed(
    model: &LoadedModel,
    faces: FaceMode,
    fit: bool,
    shares: f64,
    patch_faces: bool,
) -> Result<Analysis> {
    let mut solid = prepare(model)?;
    solid.fit_shares = shares;
    solid.patch_faces = patch_faces;
    let (merge, cylinders, align) = recognition(faces);
    let brep = solid
        .placed_brep_chords(merge, cylinders, align, true, fit)
        .map_err(|reason| Error::Unsuitable(vec![crate::Blocker::Topology(reason)]))?;
    let Solid {
        mesh,
        flipped,
        dropped_triangles,
        topology,
        ..
    } = solid;
    let patch_of = leftover_patches(&brep, &topology);
    let mut analysis = Analysis::new(
        model.path.clone(),
        faces,
        mesh,
        flipped,
        dropped_triangles,
        brep,
        &patch_of,
    );
    analysis.object.clone_from(&model.object);
    Ok(analysis)
}

/// The patch of every triangle that no recognised face took (`u32::MAX` for the others):
/// the leftover triangles that share an edge are one patch, numbered in the order of their
/// first triangle.
fn leftover_patches(brep: &Brep, topology: &crate::topology::Topology) -> (Vec<u32>, usize) {
    let triangles = brep.triangle_face.len();
    let leftover = |t: usize| !brep.faces[brep.triangle_face[t] as usize].merged;
    let mut patch = vec![u32::MAX; triangles];
    let mut count = 0u32;
    let mut stack: Vec<u32> = Vec::new();
    for start in 0..triangles {
        if patch[start] != u32::MAX || !leftover(start) {
            continue;
        }
        patch[start] = count;
        stack.push(start as u32);
        while let Some(t) = stack.pop() {
            for (edge, _) in topology.sides[t as usize] {
                let [a, b] = topology.edge_triangles[edge as usize];
                let other = if a == t { b } else { a };
                if patch[other as usize] == u32::MAX && leftover(other as usize) {
                    patch[other as usize] = count;
                    stack.push(other);
                }
            }
        }
        count += 1;
    }
    (patch, count as usize)
}

/// What is added up for a face while the triangles are walked.
#[derive(Clone)]
struct Sum {
    triangles: usize,
    area: f64,
    min: [f64; 3],
    max: [f64; 3],
    corners: usize,
    deviation_sum: f64,
    deviation_max: f32,
    height_min: f64,
    height_max: f64,
}

impl Sum {
    fn new() -> Self {
        Sum {
            triangles: 0,
            area: 0.0,
            min: [f64::INFINITY; 3],
            max: [f64::NEG_INFINITY; 3],
            corners: 0,
            deviation_sum: 0.0,
            deviation_max: 0.0,
            height_min: f64::INFINITY,
            height_max: f64::NEG_INFINITY,
        }
    }
}

/// The axis (a point on it and a unit direction) along which a face's length is measured.
fn length_axis(surface: &Curved) -> Option<([f64; 3], [f64; 3])> {
    match surface.kind() {
        Kind::Cylinder | Kind::Cone | Kind::Extrusion => Some((surface.origin(), surface.axis())),
        Kind::Torus | Kind::Sphere => None,
    }
}

impl Analysis {
    #[allow(clippy::too_many_arguments)]
    fn new(
        path: PathBuf,
        mode: FaceMode,
        mesh: Mesh,
        flipped: bool,
        dropped_triangles: usize,
        brep: Brep,
        patches: &(Vec<u32>, usize),
    ) -> Self {
        let (patch_of, patch_count) = (&patches.0, patches.1);
        // The recognised faces: their place among the faces of the file, and their kind.
        let mut recognised = vec![u32::MAX; brep.faces.len()];
        let mut kinds: Vec<(usize, FaceKind)> = Vec::new();
        for (number, face) in brep.faces.iter().enumerate() {
            if !face.merged {
                continue;
            }
            let kind = match face.surface {
                Surface::Plane => FaceKind::Plane,
                Surface::Curved(i) => match brep.curved[i as usize].kind() {
                    Kind::Cylinder => FaceKind::Cylinder,
                    Kind::Cone => FaceKind::Cone,
                    Kind::Torus => FaceKind::Torus,
                    Kind::Sphere => FaceKind::Sphere,
                    Kind::Extrusion => FaceKind::FreeForm,
                },
                Surface::Nurbs(_) => unreachable!("{NO_NURBS}"),
            };
            recognised[number] = kinds.len() as u32;
            kinds.push((number, kind));
        }
        let face_count = kinds.len();
        let mut owner = vec![0u32; mesh.triangles.len()];
        let mut sums = vec![Sum::new(); face_count + patch_count];
        let axes: Vec<Option<([f64; 3], [f64; 3])>> = kinds
            .iter()
            .map(|&(number, _)| match brep.faces[number].surface {
                Surface::Curved(i) => length_axis(&brep.curved[i as usize]),
                Surface::Plane => None,
                Surface::Nurbs(_) => unreachable!("{NO_NURBS}"),
            })
            .collect();

        for (t, &[a, b, c]) in mesh.triangles.iter().enumerate() {
            let face = brep.triangle_face[t] as usize;
            let slot = if recognised[face] == u32::MAX {
                face_count + patch_of[t] as usize
            } else {
                recognised[face] as usize
            };
            owner[t] = slot as u32;
            let sum = &mut sums[slot];
            // In the frame of the file, like the faces of `brep` (see `Mesh::offset`).
            let corner = |v: u32| {
                let p = mesh.vertices[v as usize];
                std::array::from_fn(|k| f64::from(p[k]) + mesh.offset[k])
            };
            let [pa, pb, pc] = [a, b, c].map(corner);
            sum.triangles += 1;
            sum.area += 0.5 * norm(cross(sub(pb, pa), sub(pc, pa)));
            for (v, p) in [(a, pa), (b, pb), (c, pc)] {
                sum.min = std::array::from_fn(|k| sum.min[k].min(p[k]));
                sum.max = std::array::from_fn(|k| sum.max[k].max(p[k]));
                let d = brep.vertex_distance[v as usize];
                sum.corners += 1;
                sum.deviation_sum += f64::from(d);
                sum.deviation_max = sum.deviation_max.max(d);
                if let Some((origin, axis)) = axes.get(slot).copied().flatten() {
                    let h = dot(sub(p, origin), axis);
                    sum.height_min = sum.height_min.min(h);
                    sum.height_max = sum.height_max.max(h);
                }
            }
        }

        let make =
            |id: usize, kind: FaceKind, geometry: Geometry, sum: &Sum, edges: EdgeUses| Face {
                id,
                kind,
                triangles: sum.triangles,
                area: sum.area,
                bounds: [sum.min, sum.max],
                max_deviation: f64::from(sum.deviation_max),
                mean_deviation: if sum.corners == 0 {
                    0.0
                } else {
                    sum.deviation_sum / sum.corners as f64
                },
                geometry,
                edges,
            };
        let faces: Vec<Face> = kinds
            .iter()
            .enumerate()
            .map(|(slot, &(number, kind))| {
                let face = &brep.faces[number];
                let sum = &sums[slot];
                let length = (sum.height_max - sum.height_min).max(0.0);
                // The faces of a cavity are built from its shell turned round, the way STEP
                // writes it (see `Solid::brep`); the face report says what the material sees,
                // so a plane's normal points out of the material, into the cavity, and a
                // cylinder that bounds a cavity is concave, like a hole.
                let void = matches!(brep.roles[face.shell as usize], Role::Void { .. });
                let geometry = match face.surface {
                    Surface::Plane => {
                        let point = brep.points[face.origin as usize];
                        let offset = dot(face.normal, point);
                        if void {
                            Geometry::Plane {
                                normal: face.normal.map(|x| 0.0 - x),
                                offset: 0.0 - offset,
                            }
                        } else {
                            Geometry::Plane {
                                normal: face.normal,
                                offset,
                            }
                        }
                    }
                    Surface::Curved(i) => match &brep.curved[i as usize] {
                        Curved::Cylinder(c) => Geometry::Cylinder {
                            point: c.origin,
                            axis: c.axis,
                            radius: c.radius,
                            length,
                            concave: c.concave != void,
                        },
                        Curved::Cone(c) => Geometry::Cone {
                            apex: c.apex,
                            axis: c.axis,
                            half_angle: c.half_angle.to_degrees(),
                            length,
                            concave: c.concave != void,
                        },
                        Curved::Torus(t) => Geometry::Torus {
                            centre: t.centre,
                            axis: t.axis,
                            major: t.major,
                            minor: t.minor,
                            concave: t.concave != void,
                        },
                        Curved::Sphere(s) => Geometry::Sphere {
                            centre: s.centre,
                            radius: s.radius,
                            concave: s.concave != void,
                        },
                        Curved::Extrusion(e) => Geometry::FreeForm {
                            origin: e.origin,
                            axis: e.axis,
                            control_points: e.profile.points.len(),
                            length,
                            concave: e.material_outside() != void,
                        },
                    },
                    Surface::Nurbs(_) => unreachable!("{NO_NURBS}"),
                };
                make(number, kind, geometry, sum, edge_uses(&brep, face))
            })
            .collect();
        let patches: Vec<Face> = (0..patch_count)
            .map(|p| {
                make(
                    p,
                    FaceKind::Leftover,
                    Geometry::Leftover,
                    &sums[face_count + p],
                    EdgeUses::default(),
                )
            })
            .collect();

        let totals = totals_of(&brep, &faces, &patches, mesh.triangles.len());
        let deviation = deviation_of(&brep);
        Analysis {
            path,
            object: None,
            mode,
            mesh,
            flipped,
            dropped_triangles,
            brep,
            faces,
            patches,
            owner,
            totals,
            deviation,
        }
    }

    /// The mesh the faces are of: the model's, with the triangles that repeat a corner
    /// left out and turned round if it was inside out (see [`Warning`]).
    pub fn mesh(&self) -> &Mesh {
        &self.mesh
    }

    /// How triangles became faces.
    pub fn mode(&self) -> FaceMode {
        self.mode
    }

    /// The recognised faces, in the order they have in the STEP file.
    pub fn faces(&self) -> &[Face] {
        &self.faces
    }

    /// The patches of leftover triangles.
    pub fn patches(&self) -> &[Face] {
        &self.patches
    }

    /// Whose triangle `triangle` of [`Analysis::mesh`] is.
    ///
    /// # Panics
    /// Panics if `triangle` is out of range.
    pub fn owner(&self, triangle: usize) -> Owner {
        let slot = self.owner[triangle] as usize;
        if slot < self.faces.len() {
            Owner::Face(slot)
        } else {
            Owner::Patch(slot - self.faces.len())
        }
    }

    /// The kind of the face of triangle `triangle`.
    pub fn kind_of(&self, triangle: usize) -> FaceKind {
        match self.owner(triangle) {
            Owner::Face(i) => self.faces[i].kind,
            Owner::Patch(_) => FaceKind::Leftover,
        }
    }

    /// The face or patch an owner stands for.
    pub fn get(&self, owner: Owner) -> &Face {
        match owner {
            Owner::Face(i) => &self.faces[i],
            Owner::Patch(i) => &self.patches[i],
        }
    }

    /// The distance of every vertex of [`Analysis::mesh`] from the result, in the unit of
    /// the coordinates.
    pub fn vertex_deviations(&self) -> &[f32] {
        &self.brep.vertex_distance
    }

    /// The statistics of those distances.
    pub fn deviation(&self) -> &Deviation {
        &self.deviation
    }

    /// What the faces add up to.
    pub fn totals(&self) -> &Totals {
        &self.totals
    }

    /// Things the user should know about, as in [`ExportReport::warnings`].
    pub fn warnings(&self) -> Vec<Warning> {
        solid_warnings(self.flipped, self.dropped_triangles)
    }

    /// The file the model was read from.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Which object of its file the model is, when the file holds several.
    pub fn object(&self) -> Option<&ObjectInfo> {
        self.object.as_ref()
    }

    /// The name of the product of the STEP file of this model and of its solids: the file's name,
    /// or the object's own (see [`export_together`](crate::export_together)).
    fn product(&self) -> String {
        self.object.as_ref().map_or_else(
            || part_name(&self.path),
            |info| object_label(&self.path, info),
        )
    }

    /// The name of the model's file, as the reports give it.
    fn file_name(&self) -> String {
        self.path.file_name().map_or_else(
            || part_name(&self.path),
            |n| n.to_string_lossy().into_owned(),
        )
    }

    /// An estimate of the memory the analysis holds, in bytes: the vectors it keeps (the
    /// mesh, the faces of the file and what they are made of, the per-triangle and
    /// per-vertex tables).
    pub fn memory_bytes(&self) -> usize {
        use std::mem::size_of;
        let brep = &self.brep;
        self.mesh.vertices.capacity() * size_of::<[f32; 3]>()
            + self.mesh.triangles.capacity() * size_of::<[u32; 3]>()
            + brep.points.capacity() * size_of::<[f64; 3]>()
            + brep.moved.capacity()
            + brep.edges.capacity() * size_of::<[u32; 2]>()
            + brep.curves.capacity() * size_of::<Curve>()
            + brep.faces.capacity() * size_of::<crate::brep::Face>()
            + brep.loops.capacity() * size_of::<crate::brep::Loop>()
            + brep.oriented.capacity() * size_of::<crate::brep::Oriented>()
            + brep.triangle_face.capacity() * 4
            + brep.vertex_distance.capacity() * 4
            + self.owner.capacity() * 4
            + (self.faces.capacity() + self.patches.capacity()) * size_of::<Face>()
    }

    /// Writes the STEP file from these faces, like [`export_with`](crate::export_with) does
    /// from the model, but without recognising again: the result is the same file.
    ///
    /// # Errors
    /// As [`export`](crate::export): the output exists and must not be replaced, it is the
    /// model's own file, or it cannot be written.
    pub fn export(&self, output: &Path, options: &ExportOptions) -> Result<ExportReport> {
        check_output(&self.path, output, options)?;
        let step = step_options(&self.product(), output, options, self.mode);
        let stats = write_atomically(output, |writer| write_brep(&self.brep, &step, writer))?;
        Ok(report_of(&stats, output, self.warnings()))
    }

    /// Writes the STEP file of the objects of one file from their analyses, like
    /// [`export_together`](crate::export_together) does from the models, without recognising
    /// again: the same file. The analyses are those of the objects of one file, in its order.
    ///
    /// # Errors
    /// As [`Analysis::export`]. Panics if `analyses` is empty.
    pub fn export_together(
        analyses: &[Analysis],
        output: &Path,
        options: &ExportOptions,
    ) -> Result<ExportReport> {
        let first = &analyses[0];
        if let [only] = analyses {
            return only.export(output, options);
        }
        check_output(&first.path, output, options)?;
        let mut warnings = Vec::new();
        for warning in analyses.iter().flat_map(Analysis::warnings) {
            if !warnings.contains(&warning) {
                warnings.push(warning);
            }
        }
        let names = solid_names(
            analyses
                .iter()
                .map(|a| {
                    (
                        a.product(),
                        a.object.as_ref().is_some_and(|o| o.name.is_some()),
                    )
                })
                .collect(),
        );
        let parts: Vec<_> = analyses
            .iter()
            .zip(&names)
            .map(|(a, name)| (&a.brep, name.as_str()))
            .collect();
        write_together(&parts, &first.path, output, options, first.mode, warnings)
    }

    /// Writes the STEP file like [`Analysis::export`], but with the free-form patches that
    /// [`nurbs::survey`](crate::nurbs::survey) fits within `study.tolerance` as faces on bicubic B-spline
    /// surfaces instead of the triangles they are: an approximation, off by default (`solidify convert
    /// --nurbs`). The file declares how far the edges of the new faces are from their surfaces; the report
    /// says what became of the patches, and the face report of this analysis is not about this file.
    ///
    /// # Errors
    /// As [`Analysis::export`].
    pub fn export_nurbs(
        &self,
        output: &Path,
        options: &ExportOptions,
        study: &StudyOptions,
    ) -> Result<(ExportReport, NurbsReport)> {
        check_output(&self.path, output, options)?;
        let survey = survey(self, study)
            .map_err(|reason| Error::Unsuitable(vec![crate::Blocker::Topology(reason)]))?;
        let (brep, patches) = with_nurbs(&self.brep, self, &survey, study);
        let step = step_options(&self.product(), output, options, self.mode);
        let stats = write_atomically(output, |writer| write_brep(&brep, &step, writer))?;
        Ok((report_of(&stats, output, self.warnings()), patches))
    }

    /// Writes the face report to `path`: CSV if the name ends in `.csv` (see
    /// [`report_is_csv`]), JSON otherwise, with lengths in `options.unit`. The file is written
    /// to a temporary name and renamed, an existing file is only replaced when
    /// `options.overwrite` is set, and the model's own file is never replaced.
    ///
    /// # Errors
    /// [`Error::OutputExists`], [`Error::OutputIsInput`], or [`Error::Io`] when it cannot be
    /// written.
    pub fn write_report(&self, path: &Path, options: &ExportOptions) -> Result<()> {
        check_output(&self.path, path, options)?;
        let text = if report_is_csv(path) {
            self.report_csv()
        } else {
            self.report_json(options.unit)
        };
        write_atomically(path, |writer| writer.write_all(text.as_bytes()))
    }
}

/// The edge uses of the loops of a face of the brep.
fn edge_uses(brep: &Brep, face: &crate::brep::Face) -> EdgeUses {
    let mut uses = EdgeUses::default();
    for l in brep.loops_of(face) {
        for o in brep.edges_of(l) {
            match brep.curves[o.edge as usize] {
                Curve::Line => uses.lines += 1,
                Curve::Circle { .. } => uses.circles += 1,
                Curve::Spline(_) => uses.b_splines += 1,
            }
        }
    }
    uses
}

fn totals_of(brep: &Brep, faces: &[Face], patches: &[Face], triangles: usize) -> Totals {
    let mut kinds = [KindTotals::default(); 7];
    let mut area = 0.0;
    for face in faces {
        let k = &mut kinds[face.kind.index()];
        k.faces += 1;
        k.triangles += face.triangles;
        k.area += face.area;
        area += face.area;
    }
    let leftover = &mut kinds[FaceKind::Leftover.index()];
    for patch in patches {
        // Every leftover triangle is a face of the file.
        leftover.faces += patch.triangles;
        leftover.triangles += patch.triangles;
        leftover.area += patch.area;
        area += patch.area;
    }
    let mut edges = EdgeUses::default();
    for curve in &brep.curves {
        match curve {
            Curve::Line => edges.lines += 1,
            Curve::Circle { .. } => edges.circles += 1,
            Curve::Spline(_) => edges.b_splines += 1,
        }
    }
    Totals {
        faces: brep.faces.len(),
        triangles,
        area,
        kinds,
        patches: patches.len(),
        edges,
    }
}

fn deviation_of(brep: &Brep) -> Deviation {
    let mut values = brep.vertex_distance.clone();
    let max = brep.max_distance;
    // The distances are kept as `f32` and `max` is the `f64` they were rounded from: the
    // worst vertex can come out a hair above it. The report says p95 <= p99 <= max.
    let p95 = percentile(&mut values, 0.95).min(max);
    let p99 = percentile(&mut values, 0.99).min(max);
    Deviation {
        vertices: values.len(),
        max,
        mean: brep.mean_distance,
        p95,
        p99,
    }
}

/// The value that at least a fraction `p` of `values` do not exceed, by nearest rank (the
/// smallest such value); zero when there are none. The order of `values` is lost.
fn percentile(values: &mut [f32], p: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let rank = ((p * values.len() as f64).ceil() as usize).clamp(1, values.len());
    let (_, nth, _) = values.select_nth_unstable_by(rank - 1, f32::total_cmp);
    f64::from(*nth)
}

// ---------------------------------------------------------------------------------------
// The report

/// Writes a number the way the reports do: the shortest decimal that reads back as the
/// same `f64`, `0.0` for a zero of either sign, `null` for a number that is not finite.
fn number(x: f64) -> String {
    if !x.is_finite() {
        "null".into()
    } else if x == 0.0 {
        "0.0".into()
    } else {
        format!("{x:?}")
    }
}

fn triple(v: [f64; 3]) -> String {
    format!("[{}, {}, {}]", number(v[0]), number(v[1]), number(v[2]))
}

/// A JSON string with its escapes.
pub(crate) fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The name a [`FaceMode`] has in the reports.
pub fn mode_key(mode: FaceMode) -> &'static str {
    match mode {
        FaceMode::Aligned => "aligned",
        FaceMode::Analytic => "shapes",
        FaceMode::Planar => "planar",
        FaceMode::Triangles => "triangles",
    }
}

impl Analysis {
    /// The face report as JSON, with lengths in `unit` (the unit the coordinates of the
    /// model are in, as the user says it).
    ///
    /// Keys, in order: `format`, `version`, `model` (`file`, `unit`, `triangles`,
    /// `vertices`, `mode`, and for an object of a file that holds several `object` (its name,
    /// `null` if it has none), `object_number` and `objects`), `totals` (`faces`, `triangles`, `area`, `kinds`, `patches`,
    /// `edges`), `deviation` (`vertices`, `max`, `mean`, `p95`, `p99`), `faces`, `patches`.
    /// A face has `id`, `kind`, `triangles`, `area`, `bounds`, `deviation`, `edges` and
    /// `geometry` (the numbers of its kind; a patch has none).
    pub fn report_json(&self, unit: LengthUnit) -> String {
        let mut out = String::new();
        let t = &self.totals;
        let d = &self.deviation;
        out.push_str("{\n");
        out.push_str("  \"format\": \"solidify-face-report\",\n");
        let _ = writeln!(out, "  \"version\": {REPORT_VERSION},");
        out.push_str("  \"model\": {\n");
        let _ = writeln!(out, "    \"file\": {},", quoted(&self.file_name()));
        let _ = writeln!(out, "    \"unit\": {},", quoted(unit.symbol()));
        let _ = writeln!(out, "    \"triangles\": {},", t.triangles);
        let _ = writeln!(out, "    \"vertices\": {},", self.mesh.vertices.len());
        let _ = writeln!(
            out,
            "    \"mode\": {}{}",
            quoted(mode_key(self.mode)),
            if self.object.is_some() { "," } else { "" }
        );
        if let Some(info) = &self.object {
            let name = info.name.as_deref().map_or("null".into(), quoted);
            let _ = writeln!(out, "    \"object\": {name},");
            let _ = writeln!(out, "    \"object_number\": {},", info.number);
            let _ = writeln!(out, "    \"objects\": {}", info.count);
        }
        out.push_str("  },\n");
        out.push_str("  \"totals\": {\n");
        let _ = writeln!(out, "    \"faces\": {},", t.faces);
        let _ = writeln!(out, "    \"triangles\": {},", t.triangles);
        let _ = writeln!(out, "    \"area\": {},", number(t.area));
        out.push_str("    \"kinds\": {\n");
        for (i, kind) in FaceKind::ALL.iter().enumerate() {
            let k = t.of(*kind);
            let _ = writeln!(
                out,
                "      {}: {{\"faces\": {}, \"triangles\": {}, \"area\": {}}}{}",
                quoted(kind.key()),
                k.faces,
                k.triangles,
                number(k.area),
                if i + 1 < FaceKind::ALL.len() { "," } else { "" }
            );
        }
        out.push_str("    },\n");
        let _ = writeln!(out, "    \"patches\": {},", t.patches);
        let _ = writeln!(
            out,
            "    \"edges\": {{\"lines\": {}, \"circles\": {}, \"b_splines\": {}}}",
            t.edges.lines, t.edges.circles, t.edges.b_splines
        );
        out.push_str("  },\n");
        let _ = writeln!(
            out,
            "  \"deviation\": {{\"vertices\": {}, \"max\": {}, \"mean\": {}, \"p95\": {}, \"p99\": {}}},",
            d.vertices,
            number(d.max),
            number(d.mean),
            number(d.p95),
            number(d.p99)
        );
        for (name, list, last) in [
            ("faces", &self.faces, false),
            ("patches", &self.patches, true),
        ] {
            if list.is_empty() {
                let _ = writeln!(out, "  \"{name}\": []{}", if last { "" } else { "," });
                continue;
            }
            let _ = writeln!(out, "  \"{name}\": [");
            for (i, face) in list.iter().enumerate() {
                let _ = writeln!(
                    out,
                    "    {}{}",
                    face_json(face),
                    if i + 1 < list.len() { "," } else { "" }
                );
            }
            let _ = writeln!(out, "  ]{}", if last { "" } else { "," });
        }
        out.push_str("}\n");
        out
    }

    /// The face report as CSV: a header, then a row for every recognised face and then one
    /// for every patch of leftover triangles. Columns: `id`, `kind`, `triangles`, `area`,
    /// `min_x`, `min_y`, `min_z`, `max_x`, `max_y`, `max_z`, `max_deviation`,
    /// `mean_deviation`, `concave`, `radius`, `major`, `minor`, `half_angle`, `length`,
    /// `axis_x`, `axis_y`, `axis_z`, `point_x`, `point_y`, `point_z`, `offset`. A column
    /// that does not apply to the kind is empty. For a plane the axis columns are the
    /// normal and `offset` is its distance from the origin; the point is an apex or centre or
    /// a point of the axis.
    pub fn report_csv(&self) -> String {
        let mut out = String::from(CSV_HEADER);
        out.push('\n');
        for face in self.faces.iter().chain(&self.patches) {
            out.push_str(&csv_row(face));
            out.push('\n');
        }
        out
    }
}

const CSV_HEADER: &str = "id,kind,triangles,area,min_x,min_y,min_z,max_x,max_y,max_z,\
max_deviation,mean_deviation,concave,radius,major,minor,half_angle,length,\
axis_x,axis_y,axis_z,point_x,point_y,point_z,offset";

fn face_json(face: &Face) -> String {
    let mut s = String::new();
    let _ = write!(
        s,
        "{{\"id\": {}, \"kind\": {}, \"triangles\": {}, \"area\": {}, \
         \"bounds\": {{\"min\": {}, \"max\": {}}}, \
         \"deviation\": {{\"max\": {}, \"mean\": {}}}, \
         \"edges\": {{\"lines\": {}, \"circles\": {}, \"b_splines\": {}}}",
        face.id,
        quoted(face.kind.key()),
        face.triangles,
        number(face.area),
        triple(face.bounds[0]),
        triple(face.bounds[1]),
        number(face.max_deviation),
        number(face.mean_deviation),
        face.edges.lines,
        face.edges.circles,
        face.edges.b_splines
    );
    let geometry = match &face.geometry {
        Geometry::Plane { normal, offset } => {
            format!(
                "{{\"normal\": {}, \"offset\": {}}}",
                triple(*normal),
                number(*offset)
            )
        }
        Geometry::Cylinder {
            point,
            axis,
            radius,
            length,
            concave,
        } => format!(
            "{{\"radius\": {}, \"axis\": {}, \"point\": {}, \"length\": {}, \"concave\": {concave}}}",
            number(*radius),
            triple(*axis),
            triple(*point),
            number(*length)
        ),
        Geometry::Cone {
            apex,
            axis,
            half_angle,
            length,
            concave,
        } => format!(
            "{{\"half_angle\": {}, \"axis\": {}, \"apex\": {}, \"length\": {}, \"concave\": {concave}}}",
            number(*half_angle),
            triple(*axis),
            triple(*apex),
            number(*length)
        ),
        Geometry::Torus {
            centre,
            axis,
            major,
            minor,
            concave,
        } => format!(
            "{{\"major\": {}, \"minor\": {}, \"axis\": {}, \"centre\": {}, \"concave\": {concave}}}",
            number(*major),
            number(*minor),
            triple(*axis),
            triple(*centre)
        ),
        Geometry::Sphere {
            centre,
            radius,
            concave,
        } => format!(
            "{{\"radius\": {}, \"centre\": {}, \"concave\": {concave}}}",
            number(*radius),
            triple(*centre)
        ),
        Geometry::FreeForm {
            origin,
            axis,
            control_points,
            length,
            concave,
        } => format!(
            "{{\"control_points\": {control_points}, \"axis\": {}, \"origin\": {}, \"length\": {}, \"concave\": {concave}}}",
            triple(*axis),
            triple(*origin),
            number(*length)
        ),
        Geometry::Leftover => String::new(),
    };
    if !geometry.is_empty() {
        let _ = write!(s, ", \"geometry\": {geometry}");
    }
    s.push('}');
    s
}

fn csv_row(face: &Face) -> String {
    let n = |x: f64| number(x).replace("null", "");
    let mut cells: Vec<String> = vec![
        face.id.to_string(),
        face.kind.key().to_string(),
        face.triangles.to_string(),
        n(face.area),
    ];
    cells.extend(face.bounds[0].map(n));
    cells.extend(face.bounds[1].map(n));
    cells.push(n(face.max_deviation));
    cells.push(n(face.mean_deviation));
    // concave, radius, major, minor, half_angle, length, axis(3), point(3), offset
    let mut rest: Vec<String> = vec![String::new(); 13];
    let put = |rest: &mut Vec<String>, at: usize, text: String| rest[at] = text;
    let vector = |rest: &mut Vec<String>, at: usize, v: [f64; 3]| {
        for (k, x) in v.iter().enumerate() {
            rest[at + k] = n(*x);
        }
    };
    match &face.geometry {
        Geometry::Plane { normal, offset } => {
            vector(&mut rest, 6, *normal);
            put(&mut rest, 12, n(*offset));
        }
        Geometry::Cylinder {
            point,
            axis,
            radius,
            length,
            concave,
        } => {
            put(&mut rest, 0, concave.to_string());
            put(&mut rest, 1, n(*radius));
            put(&mut rest, 5, n(*length));
            vector(&mut rest, 6, *axis);
            vector(&mut rest, 9, *point);
        }
        Geometry::Cone {
            apex,
            axis,
            half_angle,
            length,
            concave,
        } => {
            put(&mut rest, 0, concave.to_string());
            put(&mut rest, 4, n(*half_angle));
            put(&mut rest, 5, n(*length));
            vector(&mut rest, 6, *axis);
            vector(&mut rest, 9, *apex);
        }
        Geometry::Torus {
            centre,
            axis,
            major,
            minor,
            concave,
        } => {
            put(&mut rest, 0, concave.to_string());
            put(&mut rest, 2, n(*major));
            put(&mut rest, 3, n(*minor));
            vector(&mut rest, 6, *axis);
            vector(&mut rest, 9, *centre);
        }
        Geometry::Sphere {
            centre,
            radius,
            concave,
        } => {
            put(&mut rest, 0, concave.to_string());
            put(&mut rest, 1, n(*radius));
            vector(&mut rest, 9, *centre);
        }
        Geometry::FreeForm {
            origin,
            axis,
            length,
            concave,
            ..
        } => {
            put(&mut rest, 0, concave.to_string());
            put(&mut rest, 5, n(*length));
            vector(&mut rest, 6, *axis);
            vector(&mut rest, 9, *origin);
        }
        Geometry::Leftover => {}
    }
    cells.extend(rest);
    cells.join(",")
}

/// The path a report goes to decides its format: `.csv` is CSV, anything else JSON.
pub fn report_is_csv(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("csv"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OutputFormat;
    use crate::convert::export_with;
    use crate::testutil::{
        Tab, TempFile, Tri, arc, binary_stl, cube, ellipse, holed_prism, model_of,
        pin_with_cross_hole, revolution, rounded_box, square_with_round_hole, staggered_ring,
        staggered_tab, turned, unit_cube, uv_sphere,
    };
    use std::collections::HashMap;
    use std::f64::consts::{FRAC_PI_2, PI};
    use std::fs;

    type Res<T> = std::result::Result<T, String>;

    /// A squircle of half-axes `a` and `b`, `|x/a|^4 + |y/b|^4 = 1`, as a function of the angle.
    fn squircle(a: f64, b: f64) -> impl Fn(f64) -> [f64; 2] {
        move |t: f64| {
            let (c, s) = (t.cos(), t.sin());
            [
                a * c.signum() * c.abs().sqrt(),
                b * s.signum() * s.abs().sqrt(),
            ]
        }
    }

    /// A plate whose outline and hole are squircles and a tab with a curved end, with the walls
    /// meshed the way a CAD exporter meshes a B-spline surface (nodes at heights of their own
    /// on neighbouring facets, so that the triangles lean): free-form walls.
    fn free_form_parts() -> Vec<(&'static str, Vec<Tri>)> {
        let (outer, hole) = (squircle(14.0, 10.0), squircle(6.0, 4.0));
        let tab = Tab {
            length: 20.0,
            half: 6.0,
            reach: 8.0,
            height: 6.0,
            steps: 40,
            rows: 4,
            double: false,
            middle: 0,
        };
        vec![
            (
                "plate with a squircle outline and hole",
                staggered_ring(&outer, Some(&hole), 56, &[0.0, 1.3, 2.9, 4.4, 6.0]),
            ),
            ("tab with a curved end", staggered_tab(&tab)),
            (
                "tab with a curved end, turned",
                turned(&staggered_tab(&tab), [0.3, -0.5, 0.9], [4.0, -3.0, 2.0]),
            ),
        ]
    }

    /// Parts that between them have every kind of face, and some that stay leftovers.
    fn parts() -> Vec<(&'static str, Vec<Tri>)> {
        let (outer, inner) = square_with_round_hole(10.0, 8, 4.0);
        let oval_outer = ellipse(64, 12.0, 8.0, [0.0, 0.0], 0.0);
        let oval_inner = ellipse(64, 5.0, 2.0, [0.0, 0.0], 0.0);
        let mut rim = vec![(0.0, 0.0), (5.0, 0.0)];
        rim.extend(arc((3.5, 10.5), 1.5, 0.0, FRAC_PI_2, 24));
        rim.push((0.0, 12.0));
        let mut dome = vec![(0.0, 0.0), (6.0, 0.0)];
        dome.extend(arc((0.0, 14.0), 6.0, 0.0, FRAC_PI_2, 24));
        vec![
            ("cube", unit_cube()),
            (
                "plate with a round hole",
                holed_prism(&outer, &inner, 0.0, 5.0),
            ),
            (
                "chamfered pin",
                revolution(
                    &[
                        (0.0, 0.0),
                        (5.0, 0.0),
                        (5.0, 11.0),
                        (4.0, 12.0),
                        (0.0, 12.0),
                    ],
                    48,
                ),
            ),
            ("rounded rim", revolution(&rim, 48)),
            ("dome", revolution(&dome, 48)),
            (
                "oval plate with an oval hole",
                holed_prism(&oval_outer, &oval_inner, 0.0, 6.0),
            ),
            ("rounded box", rounded_box((40.0, 30.0, 20.0), 4.0, 12)),
            (
                "pin with a hole across it",
                pin_with_cross_hole(6.0, 30.0, 2.5, 15.0, 96, 64, true),
            ),
            (
                "pin with an octagonal hole across it",
                pin_with_cross_hole(6.0, 30.0, 2.5, 15.0, 96, 8, true),
            ),
            (
                "pin with a hole across it, turned",
                turned(
                    &pin_with_cross_hole(6.0, 30.0, 2.5, 15.0, 96, 64, true),
                    [0.3, -0.5, 0.9],
                    [4.0, -3.0, 2.0],
                ),
            ),
            ("sphere", uv_sphere(24, 48, 10.0)),
            ("a hollow cube with a ball in its cavity", {
                let mut part = cube([0.0; 3], 20.0, false);
                part.extend(cube([5.0; 3], 10.0, true));
                part.extend(cube([8.0; 3], 4.0, false));
                part
            }),
        ]
        .into_iter()
        .chain(free_form_parts())
        .collect()
    }

    const MODES: [FaceMode; 4] = [
        FaceMode::Aligned,
        FaceMode::Analytic,
        FaceMode::Planar,
        FaceMode::Triangles,
    ];

    /// The STEP text after its header, which has the time of the export in it.
    fn data_of(path: &Path) -> String {
        let text = fs::read_to_string(path).unwrap();
        text.split_once("DATA;")
            .expect("a data section")
            .1
            .to_string()
    }

    fn output_of(file: &TempFile, name: &str) -> std::path::PathBuf {
        file.path().with_file_name(name)
    }

    #[test]
    fn nurbs_takes_the_normal_budget_only_where_it_leaves_clearly_fewer_faces() {
        use crate::testutil::{counterbore_beside_countersink, turned};
        // The countersink whose corners are off by 2.5 shares, turned about a skew axis: nine faces where fitting may add
        // what a chord of the search without it may be off, 41 where it may add one share: clearly fewer, so `--nurbs`
        // takes the nine; and a few faces fewer in a hundred are not a gain.
        let part = turned(
            &counterbore_beside_countersink(1e-3),
            [0.4, -0.7, 1.1],
            [35.0, -20.0, 15.0],
        );
        let model = model_of(&part);
        let wide = analyse_with_fit(&model, FaceMode::Aligned, true).unwrap();
        let nurbs = analyse_for_nurbs(&model, FaceMode::Aligned, true).unwrap();
        assert_eq!((wide.faces().len(), nurbs.faces().len()), (9, 9));
        assert!(wide_is_clearly_fewer(79, 100));
        assert!(!wide_is_clearly_fewer(81, 100));
        assert!(!wide_is_clearly_fewer(100, 100));
    }

    #[test]
    fn the_analysis_counts_what_the_export_writes() {
        let folder = TempFile::new("model.stl", b"");
        for (name, triangles) in parts() {
            let model = model_of(&triangles);
            for mode in MODES {
                let analysis = analyse(&model, mode).unwrap();
                let output = output_of(&folder, "out_a.step");
                let options = ExportOptions {
                    overwrite: true,
                    ..ExportOptions::default()
                };
                let report =
                    export_with(&model, OutputFormat::Step, &output, &options, mode).unwrap();
                let t = analysis.totals();
                let what = format!("{name}, {mode:?}");
                assert_eq!(t.faces, report.faces, "{what}");
                assert_eq!(t.of(FaceKind::Plane).faces, report.planar_faces, "{what}");
                assert_eq!(
                    t.of(FaceKind::Cylinder).faces,
                    report.cylindrical_faces,
                    "{what}"
                );
                assert_eq!(t.of(FaceKind::Cone).faces, report.conical_faces, "{what}");
                assert_eq!(t.of(FaceKind::Torus).faces, report.toroidal_faces, "{what}");
                assert_eq!(
                    t.of(FaceKind::Sphere).faces,
                    report.spherical_faces,
                    "{what}"
                );
                assert_eq!(
                    t.of(FaceKind::FreeForm).faces,
                    report.extruded_faces,
                    "{what}"
                );
                let recognised = report.planar_faces + report.curved_faces();
                assert_eq!(
                    t.of(FaceKind::Leftover).faces,
                    report.faces - recognised,
                    "{what}"
                );
                assert_eq!(
                    t.edges.lines + t.edges.circles + t.edges.b_splines,
                    report.edges
                );
                // The same code on the same input: the same numbers, to the last bit.
                assert_eq!(analysis.deviation().max, report.max_deviation, "{what}");
                assert_eq!(analysis.deviation().mean, report.mean_deviation, "{what}");
                assert_eq!(analysis.warnings(), report.warnings, "{what}");
                assert_eq!(t.triangles, analysis.mesh().triangles.len(), "{what}");

                // Exporting from the analysis writes the file the export writes.
                let again = output_of(&folder, "out_b.step");
                let written = analysis
                    .export(&again, &options)
                    .unwrap_or_else(|e| panic!("{what}: {e}"));
                assert_eq!(
                    written,
                    ExportReport {
                        output: again.clone(),
                        ..report
                    },
                    "{what}"
                );
                assert_eq!(data_of(&again), data_of(&output), "{what}");
            }
        }
    }

    #[test]
    fn a_text_file_with_few_digits_is_analysed_the_way_it_is_written() {
        use crate::convert::load_as;
        use crate::testutil::{rounded_ascii_stl, tilted_cube};
        // Five significant digits split every face of a tilted cube in two to the precision
        // of an f32; the surfaces are recognised again with a tolerance that follows the
        // digits (`Solid::brep`), and the analysis must go through exactly that: six faces.
        let text = rounded_ascii_stl(&tilted_cube(), 5);
        let folder = TempFile::new("tilted.stl", text.as_bytes());
        let model = load_as(folder.path(), crate::InputFormat::Stl).unwrap();
        assert!(model.mesh.resolution > 0.0, "the digits were counted");
        let options = ExportOptions {
            overwrite: true,
            ..ExportOptions::default()
        };
        for mode in [FaceMode::Aligned, FaceMode::Analytic, FaceMode::Planar] {
            let analysis = analyse(&model, mode).unwrap();
            let output = output_of(&folder, "out_a.step");
            let report = export_with(&model, OutputFormat::Step, &output, &options, mode).unwrap();
            assert_eq!(analysis.faces().len(), 6, "{mode:?}");
            assert_eq!(analysis.totals().faces, report.faces, "{mode:?}");
            assert_eq!(analysis.totals().of(FaceKind::Plane).faces, 6, "{mode:?}");
            assert!(analysis.patches().is_empty(), "{mode:?}");
            assert_eq!(analysis.deviation().max, report.max_deviation, "{mode:?}");
            assert_eq!(analysis.deviation().mean, report.mean_deviation, "{mode:?}");
            // Shown is written: the file made from the analysis is the file made without it.
            let again = output_of(&folder, "out_b.step");
            analysis.export(&again, &options).unwrap();
            assert_eq!(data_of(&again), data_of(&output), "{mode:?}");
            // The report says the same.
            let json = parse(&analysis.report_json(LengthUnit::Millimetre));
            assert_eq!(json.get("totals").get("faces").number(), 6.0, "{mode:?}");
            assert_eq!(json.get("faces").list().len(), 6, "{mode:?}");
        }
        // Many digits: the same six faces without needing the second look.
        let exact = TempFile::new("exact.stl", rounded_ascii_stl(&tilted_cube(), 9).as_bytes());
        let model = load_as(exact.path(), crate::InputFormat::Stl).unwrap();
        assert_eq!(analyse(&model, FaceMode::Aligned).unwrap().faces().len(), 6);
    }

    #[test]
    fn the_analysis_follows_the_switch_of_fitting_and_its_default_as_the_export_does() {
        // The walls of an octagonal hole across a pin are flat: only fitting finds the pin round it.
        let model = model_of(&pin_with_cross_hole(6.0, 30.0, 2.5, 15.0, 96, 8, true));
        let faces_of = |analysis: Analysis| {
            let file = TempFile::new("fit.step", b"");
            let options = crate::ExportOptions {
                overwrite: true,
                ..crate::ExportOptions::default()
            };
            analysis.export(file.path(), &options).unwrap().faces
        };
        let faces = |fit| faces_of(analyse_with_fit(&model, FaceMode::Aligned, fit).unwrap());
        let (with, without) = (faces(true), faces(false));
        assert!(
            with < without,
            "{with} faces with fitting, {without} without"
        );
        let default = faces_of(analyse(&model, FaceMode::Aligned).unwrap());
        assert_eq!(
            default,
            if crate::fit::BY_DEFAULT {
                with
            } else {
                without
            }
        );
    }

    #[test]
    fn exporting_an_analysis_keeps_the_rules_of_the_export() {
        let file = TempFile::new("model.stl", &binary_stl("", &unit_cube()));
        let model = crate::load(file.path()).unwrap();
        let analysis = analyse(&model, FaceMode::Aligned).unwrap();
        assert_eq!(analysis.path(), file.path());
        let output = output_of(&file, "out.step");
        let keep = ExportOptions::default();
        let replace = ExportOptions {
            overwrite: true,
            ..keep
        };
        analysis.export(&output, &keep).unwrap();
        let before = fs::read(&output).unwrap();
        // It exists now: not replaced unless asked.
        let err = analysis.export(&output, &keep).unwrap_err();
        assert!(matches!(err, Error::OutputExists(_)), "{err}");
        assert_eq!(fs::read(&output).unwrap(), before);
        // The model's own file is never the output, whatever is asked.
        let model_bytes = fs::read(file.path()).unwrap();
        let err = analysis.export(file.path(), &replace).unwrap_err();
        assert!(matches!(err, Error::OutputIsInput(_)), "{err}");
        assert_eq!(fs::read(file.path()).unwrap(), model_bytes);
    }

    #[test]
    fn the_report_is_written_in_the_format_the_name_asks_for_and_replaces_nothing_by_accident() {
        let file = TempFile::new("model.stl", &binary_stl("", &unit_cube()));
        let model = crate::load(file.path()).unwrap();
        let analysis = analyse(&model, FaceMode::Aligned).unwrap();
        let keep = ExportOptions {
            unit: LengthUnit::Inch,
            overwrite: false,
            ..ExportOptions::default()
        };
        let json = output_of(&file, "faces.json");
        analysis.write_report(&json, &keep).unwrap();
        let written = fs::read_to_string(&json).unwrap();
        assert_eq!(written, analysis.report_json(LengthUnit::Inch));
        assert_eq!(parse(&written).get("model").get("unit").text(), "in");
        assert_eq!(parse(&written).get("model").get("file").text(), "model.stl");
        let csv = output_of(&file, "faces.csv");
        analysis.write_report(&csv, &keep).unwrap();
        assert_eq!(fs::read_to_string(&csv).unwrap(), analysis.report_csv());
        // Not replaced unless asked, never the model, and no temporary file is left.
        let err = analysis.write_report(&json, &keep).unwrap_err();
        assert!(matches!(err, Error::OutputExists(_)), "{err}");
        let replace = ExportOptions {
            overwrite: true,
            ..keep
        };
        analysis.write_report(&json, &replace).unwrap();
        let err = analysis.write_report(file.path(), &replace).unwrap_err();
        assert!(matches!(err, Error::OutputIsInput(_)), "{err}");
        let mut names: Vec<String> = fs::read_dir(file.path().parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["faces.csv", "faces.json", "model.stl"]);
    }

    /// The distance of `p` from the surface a face of this geometry lies on, if the test knows
    /// how to measure it.
    fn distance_from(geometry: &Geometry, p: [f64; 3]) -> Option<f64> {
        let radial = |axis: [f64; 3], from: [f64; 3]| {
            let q = sub(p, from);
            let h = dot(q, axis);
            let flat = [q[0] - h * axis[0], q[1] - h * axis[1], q[2] - h * axis[2]];
            (h, norm(flat))
        };
        match geometry {
            Geometry::Plane { normal, offset } => Some((dot(*normal, p) - offset).abs()),
            Geometry::Cylinder {
                point,
                axis,
                radius,
                ..
            } => Some((radial(*axis, *point).1 - radius).abs()),
            Geometry::Cone {
                apex,
                axis,
                half_angle,
                ..
            } => {
                let (h, rho) = radial(*axis, *apex);
                let a = half_angle.to_radians();
                Some((rho * a.cos() - h * a.sin()).abs())
            }
            Geometry::Torus {
                centre,
                axis,
                major,
                minor,
                ..
            } => {
                let (h, rho) = radial(*axis, *centre);
                Some((((rho - major).powi(2) + h * h).sqrt() - minor).abs())
            }
            Geometry::Sphere { centre, radius, .. } => Some((norm(sub(p, *centre)) - radius).abs()),
            Geometry::FreeForm { .. } | Geometry::Leftover => None,
        }
    }

    #[test]
    fn every_triangle_has_a_face_and_the_face_describes_it() {
        let mut seen = [false; 7];
        for (name, triangles) in parts() {
            let model = model_of(&triangles);
            let analysis = analyse(&model, FaceMode::Aligned).unwrap();
            let mesh = analysis.mesh();
            let mut covered = vec![0usize; analysis.faces().len()];
            let mut left = vec![0usize; analysis.patches().len()];
            for (t, corners) in mesh.triangles.iter().enumerate() {
                let (owner, deviation) = match analysis.owner(t) {
                    Owner::Face(i) => {
                        covered[i] += 1;
                        (
                            analysis.get(Owner::Face(i)),
                            analysis.faces()[i].max_deviation,
                        )
                    }
                    Owner::Patch(i) => {
                        left[i] += 1;
                        (analysis.get(Owner::Patch(i)), 0.0)
                    }
                };
                assert_eq!(analysis.kind_of(t), owner.kind, "{name}");
                for &v in corners {
                    let p = mesh.vertices[v as usize].map(f64::from);
                    assert!(
                        owner.bounds[0].iter().zip(&p).all(|(lo, x)| lo <= x)
                            && owner.bounds[1].iter().zip(&p).all(|(hi, x)| x <= hi),
                        "{name}: a corner is outside the bounds of its face"
                    );
                    // The face's own surface is where its corners are, to what the map says.
                    if let Some(d) = distance_from(&owner.geometry, p) {
                        assert!(
                            d <= deviation + 1e-4,
                            "{name}: {:?} is {d} from a corner (deviation {deviation})",
                            owner.kind
                        );
                    }
                }
            }
            for (i, face) in analysis.faces().iter().enumerate() {
                assert_eq!(covered[i], face.triangles, "{name}: face {i}");
                assert!(face.triangles >= 1 && face.area > 0.0, "{name}: face {i}");
                assert_ne!(face.kind, FaceKind::Leftover, "{name}");
                assert!(face.mean_deviation <= face.max_deviation + 1e-12, "{name}");
            }
            for (i, patch) in analysis.patches().iter().enumerate() {
                assert_eq!(left[i], patch.triangles, "{name}: patch {i}");
                assert_eq!(patch.kind, FaceKind::Leftover, "{name}");
                assert_eq!(patch.geometry, Geometry::Leftover, "{name}");
            }
            for face in analysis.faces().iter().chain(analysis.patches()) {
                seen[face.kind.index()] = true;
            }
            let all: usize = covered.iter().chain(&left).sum();
            assert_eq!(all, mesh.triangles.len(), "{name}");
            let area: f64 = analysis
                .faces()
                .iter()
                .chain(analysis.patches())
                .map(|f| f.area)
                .sum();
            assert!(
                (area - analysis.totals().area).abs() <= 1e-9 * area,
                "{name}"
            );
        }
    }

    #[test]
    fn the_faces_of_a_chamfered_pin_have_the_numbers_of_the_part() {
        let pin = revolution(
            &[
                (0.0, 0.0),
                (5.0, 0.0),
                (5.0, 11.0),
                (4.0, 12.0),
                (0.0, 12.0),
            ],
            48,
        );
        let analysis = analyse(&model_of(&pin), FaceMode::Aligned).unwrap();
        let kinds: Vec<FaceKind> = analysis.faces().iter().map(|f| f.kind).collect();
        assert_eq!(kinds.len(), 4, "{kinds:?}");
        for kind in [FaceKind::Cylinder, FaceKind::Cone] {
            assert_eq!(kinds.iter().filter(|&&k| k == kind).count(), 1, "{kinds:?}");
        }
        for face in analysis.faces() {
            match &face.geometry {
                Geometry::Cylinder {
                    radius,
                    length,
                    concave,
                    ..
                } => {
                    assert!((radius - 5.0).abs() < 1e-4, "{radius}");
                    assert!((length - 11.0).abs() < 1e-4, "{length}");
                    assert!(!concave);
                }
                Geometry::Cone {
                    half_angle,
                    length,
                    concave,
                    axis,
                    ..
                } => {
                    // 1 across for 1 along: 45 degrees; the chamfer is 1 high.
                    assert!((half_angle - 45.0).abs() < 1e-3, "{half_angle}");
                    assert!((length - 1.0).abs() < 1e-4, "{length}");
                    assert!(!concave);
                    assert!((norm(*axis) - 1.0).abs() < 1e-9);
                }
                Geometry::Plane { normal, offset } => {
                    assert!((normal[2].abs() - 1.0).abs() < 1e-6, "{normal:?}");
                    assert!(
                        offset.abs() < 1e-6 || (offset.abs() - 12.0).abs() < 1e-6,
                        "{offset}"
                    );
                }
                other => panic!("{other:?}"),
            }
        }
        // The cylinder of the pin has a circle at each end and a seam; the cone one
        // circle at each end and a seam.
        let cylinder = analysis
            .faces()
            .iter()
            .find(|f| f.kind == FaceKind::Cylinder)
            .unwrap();
        assert_eq!(cylinder.edges.circles, 2);
        assert_eq!(cylinder.edges.lines, 2, "the seam is used twice");
    }

    #[test]
    fn free_form_walls_found_from_the_outline_are_described_as_they_are_written() {
        use crate::convert::export_with;
        let folder = TempFile::new("model.stl", b"");
        let options = ExportOptions {
            overwrite: true,
            ..ExportOptions::default()
        };
        // (part, planes, walls that are a hole in the material)
        for ((name, triangles), (planes, holes)) in
            free_form_parts().into_iter().zip([(2, 1), (5, 0), (5, 0)])
        {
            let model = model_of(&triangles);
            for mode in [FaceMode::Aligned, FaceMode::Analytic] {
                let what = format!("{name}, {mode:?}");
                let analysis = analyse(&model, mode).unwrap();
                let t = analysis.totals();
                assert_eq!(t.of(FaceKind::Plane).faces, planes, "{what}");
                assert_eq!(t.faces, planes + if planes == 2 { 2 } else { 1 }, "{what}");
                assert_eq!(t.of(FaceKind::FreeForm).faces, t.faces - planes, "{what}");
                assert!(
                    analysis.patches().is_empty(),
                    "{what}: nothing is left over"
                );
                assert_eq!(t.of(FaceKind::Leftover).faces, 0, "{what}");
                // The wall has a spline at each end, and the lines along its axis.
                let walls: Vec<&Face> = analysis
                    .faces()
                    .iter()
                    .filter(|f| f.kind == FaceKind::FreeForm)
                    .collect();
                assert_eq!(t.edges.b_splines, 2 * walls.len(), "{what}");
                let mut holes_seen = 0;
                for face in &walls {
                    let Geometry::FreeForm {
                        control_points,
                        length,
                        axis,
                        concave,
                        ..
                    } = face.geometry
                    else {
                        panic!("{what}: {:?}", face.geometry);
                    };
                    assert!(control_points > 20, "{what}: {control_points}");
                    assert!((length - 6.0).abs() < 1e-4, "{what}: {length}");
                    assert!((norm(axis) - 1.0).abs() < 1e-9, "{what}");
                    assert!(face.triangles > 100 && face.area > 0.0, "{what}");
                    // The edges of the wall are the profile it is swept from: the deviation of
                    // the face is the noise of the numbers and nothing more.
                    assert!(face.max_deviation < 1e-4, "{what}: {}", face.max_deviation);
                    holes_seen += usize::from(concave);
                }
                // The outline is not a hole, the hole in the plate is, and so on the face
                // list and the report as well as in the file.
                assert_eq!(holes_seen, holes, "{what}");
                // Shown is written.
                let output = output_of(&folder, "out_a.step");
                let report =
                    export_with(&model, OutputFormat::Step, &output, &options, mode).unwrap();
                assert_eq!(t.faces, report.faces, "{what}");
                assert_eq!(
                    t.of(FaceKind::FreeForm).faces,
                    report.extruded_faces,
                    "{what}"
                );
                assert_eq!(analysis.deviation().max, report.max_deviation, "{what}");
                let again = output_of(&folder, "out_b.step");
                analysis.export(&again, &options).unwrap();
                assert_eq!(data_of(&again), data_of(&output), "{what}");
                // The report is JSON with the free-form faces and their numbers.
                let json = parse(&analysis.report_json(LengthUnit::Millimetre));
                let faces = json.get("faces").list();
                assert_eq!(faces.len(), t.faces, "{what}");
                let kinds: Vec<&str> = faces.iter().map(|f| f.get("kind").text()).collect();
                assert_eq!(
                    kinds.iter().filter(|&&k| k == "free-form").count(),
                    walls.len(),
                    "{kinds:?}"
                );
                for face in faces.iter().filter(|f| f.get("kind").text() == "free-form") {
                    let geometry = face.get("geometry");
                    assert!(geometry.get("control_points").number() > 20.0, "{what}");
                    assert!(
                        (geometry.get("length").number() - 6.0).abs() < 1e-4,
                        "{what}"
                    );
                    assert_eq!(geometry.get("axis").list().len(), 3, "{what}");
                }
                assert_eq!(json.get("patches").list().len(), 0, "{what}");
            }
        }
    }

    #[test]
    fn a_hole_is_concave() {
        let (outer, inner) = square_with_round_hole(10.0, 8, 4.0);
        let analysis = analyse(
            &model_of(&holed_prism(&outer, &inner, 0.0, 5.0)),
            FaceMode::Aligned,
        )
        .unwrap();
        let hole = analysis
            .faces()
            .iter()
            .find(|f| f.kind == FaceKind::Cylinder)
            .expect("the hole");
        let Geometry::Cylinder {
            radius,
            concave,
            length,
            ..
        } = hole.geometry
        else {
            unreachable!()
        };
        assert!(concave);
        assert!((radius - 4.0).abs() < 1e-4 && (length - 5.0).abs() < 1e-4);
        assert_eq!(analysis.totals().of(FaceKind::Plane).faces, 6);
    }

    #[test]
    fn the_faces_of_a_cavity_are_reported_as_the_material_sees_them() {
        use crate::testutil::{cube, polygon, prism};
        // A block with a drum-shaped cavity (32 sides, radius 3, from z = 3 to z = 7).
        let mut part = cube([0.0; 3], 10.0, false);
        let drum = prism(&polygon(32, 3.0, [5.0, 5.0], 0.0), 3.0, 7.0);
        part.extend(drum.iter().map(|t| [t[0], t[2], t[1]]));
        let analysis = analyse(&model_of(&part), FaceMode::Aligned).unwrap();
        assert_eq!(analysis.faces().len(), 9);
        // The wall of the drum is a hole as far as the material is concerned.
        let wall = analysis
            .faces()
            .iter()
            .find(|f| f.kind == FaceKind::Cylinder)
            .expect("the drum");
        let Geometry::Cylinder {
            radius, concave, ..
        } = wall.geometry
        else {
            unreachable!()
        };
        assert!(
            concave,
            "a cavity is bounded by a surface the material lies outside of"
        );
        assert!((radius - 3.0).abs() < 1e-4);
        // The floor and the ceiling of the cavity face into it; the faces of the block, out.
        for face in analysis
            .faces()
            .iter()
            .filter(|f| f.kind == FaceKind::Plane)
        {
            let Geometry::Plane { normal, offset } = face.geometry else {
                unreachable!()
            };
            let z = face.bounds[0][2];
            let flat = face.bounds[0][2] == face.bounds[1][2];
            let inside = flat && ((z - 3.0).abs() < 1e-6 || (z - 7.0).abs() < 1e-6);
            if inside {
                let into_the_cavity = if (z - 3.0).abs() < 1e-6 { 1.0 } else { -1.0 };
                assert_eq!(normal, [0.0, 0.0, into_the_cavity], "z = {z}");
                assert!((offset - into_the_cavity * z).abs() < 1e-6);
            } else {
                // a face of the block: the normal points away from the middle of the block
                let middle = [5.0, 5.0, 5.0];
                let at = [
                    (face.bounds[0][0] + face.bounds[1][0]) / 2.0,
                    (face.bounds[0][1] + face.bounds[1][1]) / 2.0,
                    (face.bounds[0][2] + face.bounds[1][2]) / 2.0,
                ];
                let away: f64 = (0..3).map(|i| normal[i] * (at[i] - middle[i])).sum();
                assert!(away > 0.0, "{normal:?} at {at:?}");
            }
        }
    }

    #[test]
    fn a_free_form_wall_reports_its_curve_and_length() {
        let outer = ellipse(64, 12.0, 8.0, [0.0, 0.0], 0.0);
        let inner = ellipse(64, 5.0, 2.0, [0.0, 0.0], 0.0);
        let analysis = analyse(
            &model_of(&holed_prism(&outer, &inner, 0.0, 6.0)),
            FaceMode::Aligned,
        )
        .unwrap();
        let walls: Vec<&Face> = analysis
            .faces()
            .iter()
            .filter(|f| f.kind == FaceKind::FreeForm)
            .collect();
        assert_eq!(walls.len(), 2);
        for wall in walls {
            let Geometry::FreeForm {
                control_points,
                length,
                axis,
                ..
            } = wall.geometry
            else {
                unreachable!()
            };
            assert!(control_points >= 4, "{control_points}");
            assert!((length - 6.0).abs() < 1e-4, "{length}");
            assert!((axis[2].abs() - 1.0).abs() < 1e-9, "{axis:?}");
            assert!(wall.edges.b_splines >= 2, "{:?}", wall.edges);
        }
        assert_eq!(analysis.totals().edges.b_splines, 4);
    }

    #[test]
    fn leftover_triangles_are_grouped_by_the_edges_they_share() {
        // Two cubes apart: with every triangle a face of its own, each cube is one patch.
        let mut two = cube([0.0, 0.0, 0.0], 1.0, false);
        two.extend(cube([3.0, 0.0, 0.0], 1.0, false));
        let model = model_of(&two);
        let analysis = analyse(&model, FaceMode::Triangles).unwrap();
        assert!(analysis.faces().is_empty());
        assert_eq!(analysis.patches().len(), 2);
        assert!(
            analysis
                .patches()
                .iter()
                .all(|p| p.triangles == 12 && p.area > 5.99)
        );
        let t = analysis.totals();
        assert_eq!((t.faces, t.patches, t.triangles), (24, 2, 24));
        assert_eq!(t.of(FaceKind::Leftover).faces, 24);
        assert_eq!(t.of(FaceKind::Plane).faces, 0);
        // Recognised, there is nothing left over.
        let aligned = analyse(&model, FaceMode::Aligned).unwrap();
        assert!(aligned.patches().is_empty());
        assert_eq!(aligned.faces().len(), 12);
        assert_eq!(aligned.totals().of(FaceKind::Plane).faces, 12);
    }

    /// The groups of triangles that touch along an edge, found the plain way.
    fn components(analysis: &Analysis, only: impl Fn(usize) -> bool) -> usize {
        let mesh = analysis.mesh();
        let mut parent: Vec<usize> = (0..mesh.triangles.len()).collect();
        fn find(parent: &mut [usize], mut x: usize) -> usize {
            while parent[x] != x {
                parent[x] = parent[parent[x]];
                x = parent[x];
            }
            x
        }
        let mut seen: HashMap<(u32, u32), usize> = HashMap::new();
        for (t, &[a, b, c]) in mesh.triangles.iter().enumerate() {
            if !only(t) {
                continue;
            }
            for (u, v) in [(a, b), (b, c), (c, a)] {
                let key = (u.min(v), u.max(v));
                if let Some(&other) = seen.get(&key) {
                    let (x, y) = (find(&mut parent, t), find(&mut parent, other));
                    parent[x] = y;
                } else {
                    seen.insert(key, t);
                }
            }
        }
        let mut roots: Vec<usize> = (0..mesh.triangles.len())
            .filter(|&t| only(t))
            .map(|t| find(&mut parent, t))
            .collect();
        roots.sort_unstable();
        roots.dedup();
        roots.len()
    }

    #[test]
    fn patches_are_the_connected_groups_of_leftover_triangles() {
        let mut found_one = false;
        for (name, triangles) in parts() {
            let model = model_of(&triangles);
            for mode in MODES {
                let analysis = analyse(&model, mode).unwrap();
                let leftover = |t: usize| analysis.kind_of(t) == FaceKind::Leftover;
                assert_eq!(
                    components(&analysis, leftover),
                    analysis.patches().len(),
                    "{name}, {mode:?}"
                );
                let triangles: usize = analysis.patches().iter().map(|p| p.triangles).sum();
                assert_eq!(
                    triangles,
                    analysis.totals().of(FaceKind::Leftover).triangles
                );
                found_one |= mode == FaceMode::Aligned && !analysis.patches().is_empty();
            }
        }
        assert!(found_one, "some part keeps triangles that no face took");
    }

    #[test]
    fn a_model_that_was_inside_out_is_analysed_the_way_it_is_written() {
        let model = model_of(&cube([1.0, 2.0, 3.0], 2.0, true));
        let analysis = analyse(&model, FaceMode::Aligned).unwrap();
        assert_eq!(analysis.warnings(), vec![Warning::TurnedInsideOut]);
        assert_eq!(analysis.faces().len(), 6);
        // The planes point out of the solid, which is the cube [1, 3] x [2, 4] x [3, 5].
        for face in analysis.faces() {
            let Geometry::Plane { normal, offset } = face.geometry else {
                unreachable!()
            };
            let at = if normal.iter().sum::<f64>() > 0.0 {
                1.0
            } else {
                -1.0
            };
            let axis = (0..3).find(|&k| normal[k].abs() > 0.5).unwrap();
            let centre = [2.0, 3.0, 4.0][axis];
            assert!(
                (offset - at * (centre + at)).abs() < 1e-6,
                "{normal:?} {offset}"
            );
        }
        let (a, b, c) = analysis.mesh().triangles[0]
            .map(|v| analysis.mesh().vertices[v as usize])
            .into();
        let normal = cross(
            sub(b.map(f64::from), a.map(f64::from)),
            sub(c.map(f64::from), a.map(f64::from)),
        );
        let Geometry::Plane {
            normal: face_normal,
            ..
        } = analysis.get(analysis.owner(0)).geometry
        else {
            unreachable!()
        };
        assert!(
            dot(normal, face_normal) > 0.0,
            "the mesh of the analysis faces outwards"
        );
    }

    #[test]
    fn deviations_are_per_vertex_and_summed_up_by_face_and_by_model() {
        for (name, triangles) in parts() {
            let analysis = analyse(&model_of(&triangles), FaceMode::Aligned).unwrap();
            let values = analysis.vertex_deviations();
            let d = analysis.deviation();
            assert_eq!(values.len(), analysis.mesh().vertices.len(), "{name}");
            assert_eq!(d.vertices, values.len(), "{name}");
            let largest = values.iter().copied().fold(0.0f32, f32::max);
            assert!(
                (d.max - f64::from(largest)).abs() <= 1e-6 * d.max + 1e-12,
                "{name}"
            );
            let mean = values.iter().map(|&v| f64::from(v)).sum::<f64>() / values.len() as f64;
            assert!((d.mean - mean).abs() <= 1e-6 * d.mean + 1e-12, "{name}");
            assert!(
                d.mean <= d.p95 + 1e-12 || d.p95 == 0.0 || d.mean <= d.max,
                "{name}"
            );
            assert!(d.p95 <= d.p99 && d.p99 <= f64::from(largest), "{name}");
            // The format says p95 <= p99 <= max, to the last digit: a reader may rely on it.
            assert!(d.p99 <= d.max, "{name}: p99 {} above max {}", d.p99, d.max);
            // Every vertex is a corner of some face, so the worst face has the worst vertex.
            let worst = analysis
                .faces()
                .iter()
                .chain(analysis.patches())
                .map(|f| f.max_deviation)
                .fold(0.0, f64::max);
            assert_eq!(worst, f64::from(largest), "{name}");
            // Nearest rank: at least 95% are not above p95, and fewer than that are below it.
            let n = values.len();
            let rank = (0.95 * n as f64).ceil() as usize;
            // The percentiles are the vertices' distances kept to `max`, as they are written.
            let kept = |v: f32| f64::from(v).min(d.max);
            let (le, lt) = (
                values.iter().filter(|&&v| kept(v) <= d.p95).count(),
                values.iter().filter(|&&v| kept(v) < d.p95).count(),
            );
            assert!(le >= rank && lt < rank, "{name}: {le} {lt} {rank}");
        }
    }

    #[test]
    fn a_part_that_is_not_in_the_numbers_it_was_made_in_still_shows_its_noise() {
        // Turned and moved, the numbers are rounded to f32: the faces are the exact ones and
        // the vertices are a hair away. A cube has none.
        let straight = analyse(&model_of(&unit_cube()), FaceMode::Aligned).unwrap();
        assert_eq!(straight.deviation().max, 0.0);
        let pin = pin_with_cross_hole(6.0, 30.0, 2.5, 15.0, 96, 64, true);
        let turned_pin = turned(&pin, [0.3, -0.5, 0.9], [4.0, -3.0, 2.0]);
        let analysis = analyse(&model_of(&turned_pin), FaceMode::Aligned).unwrap();
        let d = analysis.deviation();
        assert!(d.max > 0.0 && d.max < 1e-4, "{}", d.max);
        assert!(d.mean > 0.0 && d.mean <= d.max);
    }

    #[test]
    fn percentiles_use_the_nearest_rank() {
        let mut values: Vec<f32> = (1..=100).rev().map(|v| v as f32).collect();
        assert_eq!(percentile(&mut values, 0.95), 95.0);
        assert_eq!(percentile(&mut values, 0.99), 99.0);
        assert_eq!(percentile(&mut values, 1.0), 100.0);
        assert_eq!(percentile(&mut values, 0.0), 1.0);
        assert_eq!(percentile(&mut [7.0], 0.95), 7.0);
        assert_eq!(percentile(&mut [], 0.95), 0.0);
        // 21 values: ceil(0.95 * 21) = 20, the 20th.
        let mut twenty_one: Vec<f32> = (1..=21).map(|v| v as f32).collect();
        assert_eq!(percentile(&mut twenty_one, 0.95), 20.0);
    }

    // ----- the report -----

    /// A JSON value, read by the strictest reader that is short enough for a test.
    #[derive(Debug, Clone, PartialEq)]
    enum Json {
        Null,
        Bool(bool),
        Number(f64),
        Text(String),
        List(Vec<Json>),
        Object(Vec<(String, Json)>),
    }

    impl Json {
        fn get(&self, key: &str) -> &Json {
            match self {
                Json::Object(fields) => fields
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v)
                    .unwrap_or_else(|| panic!("no key {key}")),
                other => panic!("{other:?} has no keys"),
            }
        }
        fn keys(&self) -> Vec<&str> {
            match self {
                Json::Object(fields) => fields.iter().map(|(k, _)| k.as_str()).collect(),
                other => panic!("{other:?} has no keys"),
            }
        }
        fn number(&self) -> f64 {
            match self {
                Json::Number(x) => *x,
                other => panic!("{other:?} is no number"),
            }
        }
        fn text(&self) -> &str {
            match self {
                Json::Text(s) => s,
                other => panic!("{other:?} is no text"),
            }
        }
        fn list(&self) -> &[Json] {
            match self {
                Json::List(items) => items,
                other => panic!("{other:?} is no list"),
            }
        }
    }

    struct Reader<'a> {
        text: &'a [u8],
        at: usize,
    }

    impl Reader<'_> {
        fn space(&mut self) {
            while self.at < self.text.len() && b" \n\r\t".contains(&self.text[self.at]) {
                self.at += 1;
            }
        }
        fn eat(&mut self, byte: u8) -> Res<()> {
            self.space();
            if self.text.get(self.at) == Some(&byte) {
                self.at += 1;
                Ok(())
            } else {
                Err(format!("expected `{}` at {}", byte as char, self.at))
            }
        }
        fn word(&mut self, word: &str, value: Json) -> Res<Json> {
            if self.text[self.at..].starts_with(word.as_bytes()) {
                self.at += word.len();
                Ok(value)
            } else {
                Err(format!("bad word at {}", self.at))
            }
        }
        fn value(&mut self) -> Res<Json> {
            self.space();
            match self.text.get(self.at).copied() {
                Some(b'{') => {
                    self.at += 1;
                    let mut fields = Vec::new();
                    self.space();
                    if self.text.get(self.at) == Some(&b'}') {
                        self.at += 1;
                        return Ok(Json::Object(fields));
                    }
                    loop {
                        self.space();
                        let Json::Text(key) = self.string()? else {
                            unreachable!()
                        };
                        self.eat(b':')?;
                        fields.push((key, self.value()?));
                        self.space();
                        match self.text.get(self.at) {
                            Some(b',') => self.at += 1,
                            Some(b'}') => {
                                self.at += 1;
                                return Ok(Json::Object(fields));
                            }
                            _ => return Err(format!("bad object at {}", self.at)),
                        }
                    }
                }
                Some(b'[') => {
                    self.at += 1;
                    let mut items = Vec::new();
                    self.space();
                    if self.text.get(self.at) == Some(&b']') {
                        self.at += 1;
                        return Ok(Json::List(items));
                    }
                    loop {
                        items.push(self.value()?);
                        self.space();
                        match self.text.get(self.at) {
                            Some(b',') => self.at += 1,
                            Some(b']') => {
                                self.at += 1;
                                return Ok(Json::List(items));
                            }
                            _ => return Err(format!("bad list at {}", self.at)),
                        }
                    }
                }
                Some(b'"') => self.string(),
                Some(b't') => self.word("true", Json::Bool(true)),
                Some(b'f') => self.word("false", Json::Bool(false)),
                Some(b'n') => self.word("null", Json::Null),
                Some(b'-' | b'0'..=b'9') => self.number(),
                other => Err(format!("unexpected {other:?} at {}", self.at)),
            }
        }
        fn string(&mut self) -> Res<Json> {
            if self.text.get(self.at) != Some(&b'"') {
                return Err(format!("expected a string at {}", self.at));
            }
            self.at += 1;
            let mut out: Vec<u8> = Vec::new();
            loop {
                let byte = *self.text.get(self.at).ok_or("unterminated string")?;
                self.at += 1;
                match byte {
                    b'"' => break,
                    b'\\' => {
                        let escape = *self.text.get(self.at).ok_or("unterminated escape")?;
                        self.at += 1;
                        match escape {
                            b'"' | b'\\' | b'/' => out.push(escape),
                            b'n' => out.push(b'\n'),
                            b'r' => out.push(b'\r'),
                            b't' => out.push(b'\t'),
                            b'b' => out.push(8),
                            b'f' => out.push(12),
                            b'u' => {
                                let hex = std::str::from_utf8(&self.text[self.at..self.at + 4])
                                    .map_err(|e| e.to_string())?;
                                let c = u32::from_str_radix(hex, 16).map_err(|e| e.to_string())?;
                                let c = char::from_u32(c).ok_or("bad escape")?;
                                out.extend(c.to_string().as_bytes());
                                self.at += 4;
                            }
                            _ => return Err(format!("bad escape at {}", self.at)),
                        }
                    }
                    0..=0x1f => return Err(format!("raw control character at {}", self.at)),
                    _ => out.push(byte),
                }
            }
            String::from_utf8(out)
                .map(Json::Text)
                .map_err(|e| e.to_string())
        }
        fn number(&mut self) -> Res<Json> {
            let start = self.at;
            let digits = |r: &mut Self| {
                let from = r.at;
                while r.text.get(r.at).is_some_and(u8::is_ascii_digit) {
                    r.at += 1;
                }
                r.at - from
            };
            if self.text.get(self.at) == Some(&b'-') {
                self.at += 1;
            }
            let first = self.text.get(self.at).copied();
            let integer = digits(self);
            if integer == 0 || (first == Some(b'0') && integer > 1) {
                return Err(format!("bad number at {start}"));
            }
            if self.text.get(self.at) == Some(&b'.') {
                self.at += 1;
                if digits(self) == 0 {
                    return Err(format!("bad fraction at {start}"));
                }
            }
            if matches!(self.text.get(self.at), Some(b'e' | b'E')) {
                self.at += 1;
                if matches!(self.text.get(self.at), Some(b'+' | b'-')) {
                    self.at += 1;
                }
                if digits(self) == 0 {
                    return Err(format!("bad exponent at {start}"));
                }
            }
            let text = std::str::from_utf8(&self.text[start..self.at]).unwrap();
            text.parse()
                .map(Json::Number)
                .map_err(|e| format!("{text}: {e}"))
        }
    }

    fn parse(text: &str) -> Json {
        let mut reader = Reader {
            text: text.as_bytes(),
            at: 0,
        };
        let value = reader.value().unwrap_or_else(|e| panic!("{e}\n{text}"));
        reader.space();
        assert_eq!(reader.at, text.len(), "text after the value");
        value
    }

    #[test]
    fn the_reader_of_the_tests_is_strict() {
        for good in [
            "0",
            "-1.5e-7",
            "[1, 2.0]",
            "{\"a\": [true, null, \"x\\n\\u00e9\"]}",
            " {} ",
        ] {
            let mut reader = Reader {
                text: good.as_bytes(),
                at: 0,
            };
            assert!(reader.value().is_ok(), "{good}");
        }
        for bad in [
            "01",
            "1.",
            "-",
            "[1,]",
            "{\"a\" 1}",
            "\"a\nb\"",
            "nul",
            "1e",
            "+1",
            "NaN",
            "[1 2]",
        ] {
            let mut reader = Reader {
                text: bad.as_bytes(),
                at: 0,
            };
            let done = reader.value().is_ok() && {
                reader.space();
                reader.at == bad.len()
            };
            assert!(!done, "{bad}");
        }
    }

    #[test]
    fn numbers_and_strings_are_written_as_json() {
        assert_eq!(number(0.0), "0.0");
        assert_eq!(number(-0.0), "0.0");
        assert_eq!(number(12.0), "12.0");
        assert_eq!(number(0.1), "0.1");
        assert_eq!(number(-2.5), "-2.5");
        assert_eq!(number(f64::NAN), "null");
        assert_eq!(number(f64::INFINITY), "null");
        for x in [
            1e-7,
            1.5e-300,
            1e21,
            123_456_789.123_456_79,
            PI,
            -1e-9,
            f64::MAX,
            f64::MIN_POSITIVE,
        ] {
            let text = number(x);
            assert_eq!(parse(&text), Json::Number(x), "{text}");
            assert_eq!(text.parse::<f64>().unwrap(), x, "{text}");
        }
        let nasty = "a \"quoted\" back\\slash\nnew line\ttab \u{1} é 日本";
        assert_eq!(parse(&quoted(nasty)), Json::Text(nasty.into()));
    }

    fn report_of_part(triangles: &[Tri], mode: FaceMode) -> (Analysis, String) {
        let analysis = analyse(&model_of(triangles), mode).unwrap();
        let json = analysis.report_json(LengthUnit::Millimetre);
        (analysis, json)
    }

    #[test]
    fn the_report_of_a_cube_is_this_and_nothing_else() {
        // The format is a promise to the people who read it: this text changes only with
        // `REPORT_VERSION`.
        let (_, json) = report_of_part(&unit_cube(), FaceMode::Aligned);
        let expected = r#"{
  "format": "solidify-face-report",
  "version": 1,
  "model": {
    "file": "test.stl",
    "unit": "mm",
    "triangles": 12,
    "vertices": 8,
    "mode": "aligned"
  },
  "totals": {
    "faces": 6,
    "triangles": 12,
    "area": 6.0,
    "kinds": {
      "plane": {"faces": 6, "triangles": 12, "area": 6.0},
      "cylinder": {"faces": 0, "triangles": 0, "area": 0.0},
      "cone": {"faces": 0, "triangles": 0, "area": 0.0},
      "torus": {"faces": 0, "triangles": 0, "area": 0.0},
      "sphere": {"faces": 0, "triangles": 0, "area": 0.0},
      "free-form": {"faces": 0, "triangles": 0, "area": 0.0},
      "leftover": {"faces": 0, "triangles": 0, "area": 0.0}
    },
    "patches": 0,
    "edges": {"lines": 12, "circles": 0, "b_splines": 0}
  },
  "deviation": {"vertices": 8, "max": 0.0, "mean": 0.0, "p95": 0.0, "p99": 0.0},
  "faces": [
    {"id": 0, "kind": "plane", "triangles": 2, "area": 1.0, "bounds": {"min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, 0.0]}, "deviation": {"max": 0.0, "mean": 0.0}, "edges": {"lines": 4, "circles": 0, "b_splines": 0}, "geometry": {"normal": [0.0, 0.0, -1.0], "offset": 0.0}},
    {"id": 1, "kind": "plane", "triangles": 2, "area": 1.0, "bounds": {"min": [0.0, 0.0, 1.0], "max": [1.0, 1.0, 1.0]}, "deviation": {"max": 0.0, "mean": 0.0}, "edges": {"lines": 4, "circles": 0, "b_splines": 0}, "geometry": {"normal": [0.0, 0.0, 1.0], "offset": 1.0}},
    {"id": 2, "kind": "plane", "triangles": 2, "area": 1.0, "bounds": {"min": [0.0, 0.0, 0.0], "max": [1.0, 0.0, 1.0]}, "deviation": {"max": 0.0, "mean": 0.0}, "edges": {"lines": 4, "circles": 0, "b_splines": 0}, "geometry": {"normal": [0.0, -1.0, 0.0], "offset": 0.0}},
    {"id": 3, "kind": "plane", "triangles": 2, "area": 1.0, "bounds": {"min": [0.0, 1.0, 0.0], "max": [1.0, 1.0, 1.0]}, "deviation": {"max": 0.0, "mean": 0.0}, "edges": {"lines": 4, "circles": 0, "b_splines": 0}, "geometry": {"normal": [0.0, 1.0, 0.0], "offset": 1.0}},
    {"id": 4, "kind": "plane", "triangles": 2, "area": 1.0, "bounds": {"min": [0.0, 0.0, 0.0], "max": [0.0, 1.0, 1.0]}, "deviation": {"max": 0.0, "mean": 0.0}, "edges": {"lines": 4, "circles": 0, "b_splines": 0}, "geometry": {"normal": [-1.0, 0.0, 0.0], "offset": 0.0}},
    {"id": 5, "kind": "plane", "triangles": 2, "area": 1.0, "bounds": {"min": [1.0, 0.0, 0.0], "max": [1.0, 1.0, 1.0]}, "deviation": {"max": 0.0, "mean": 0.0}, "edges": {"lines": 4, "circles": 0, "b_splines": 0}, "geometry": {"normal": [1.0, 0.0, 0.0], "offset": 1.0}}
  ],
  "patches": []
}
"#;
        assert_eq!(json, expected, "{json}");
    }

    #[test]
    fn the_report_has_its_keys_in_their_order() {
        for (name, triangles) in parts() {
            let (analysis, text) = report_of_part(&triangles, FaceMode::Aligned);
            let json = parse(&text);
            assert_eq!(
                json.keys(),
                [
                    "format",
                    "version",
                    "model",
                    "totals",
                    "deviation",
                    "faces",
                    "patches"
                ],
                "{name}"
            );
            assert_eq!(json.get("format").text(), "solidify-face-report");
            assert_eq!(json.get("version").number(), f64::from(REPORT_VERSION));
            assert_eq!(
                json.get("model").keys(),
                ["file", "unit", "triangles", "vertices", "mode"]
            );
            assert_eq!(json.get("model").get("unit").text(), "mm");
            assert_eq!(json.get("model").get("mode").text(), "aligned");
            assert_eq!(json.get("model").get("file").text(), "test.stl");
            let totals = json.get("totals");
            assert_eq!(
                totals.keys(),
                ["faces", "triangles", "area", "kinds", "patches", "edges"]
            );
            let kinds = totals.get("kinds");
            assert_eq!(
                kinds.keys(),
                [
                    "plane",
                    "cylinder",
                    "cone",
                    "torus",
                    "sphere",
                    "free-form",
                    "leftover"
                ]
            );
            assert_eq!(kinds.get("plane").keys(), ["faces", "triangles", "area"]);
            assert_eq!(
                json.get("deviation").keys(),
                ["vertices", "max", "mean", "p95", "p99"]
            );
            // The numbers are the analysis's.
            assert_eq!(
                totals.get("faces").number() as usize,
                analysis.totals().faces
            );
            assert_eq!(
                totals.get("patches").number() as usize,
                analysis.patches().len()
            );
            let mut faces_by_kind = 0.0;
            for kind in FaceKind::ALL {
                let k = kinds.get(kind.key());
                assert_eq!(
                    k.get("faces").number() as usize,
                    analysis.totals().of(kind).faces
                );
                faces_by_kind += k.get("faces").number();
            }
            assert_eq!(faces_by_kind as usize, analysis.totals().faces, "{name}");
            assert_eq!(
                json.get("faces").list().len(),
                analysis.faces().len(),
                "{name}"
            );
            assert_eq!(
                json.get("patches").list().len(),
                analysis.patches().len(),
                "{name}"
            );
            let listed: f64 = json
                .get("faces")
                .list()
                .iter()
                .chain(json.get("patches").list())
                .map(|f| f.get("triangles").number())
                .sum();
            assert_eq!(listed as usize, analysis.totals().triangles, "{name}");
            for face in json
                .get("faces")
                .list()
                .iter()
                .chain(json.get("patches").list())
            {
                let kind = face.get("kind").text();
                let mut keys = vec![
                    "id",
                    "kind",
                    "triangles",
                    "area",
                    "bounds",
                    "deviation",
                    "edges",
                ];
                if kind != "leftover" {
                    keys.push("geometry");
                }
                assert_eq!(face.keys(), keys, "{name}");
                assert_eq!(face.get("bounds").keys(), ["min", "max"]);
                assert_eq!(face.get("deviation").keys(), ["max", "mean"]);
                let geometry_keys: &[&str] = match kind {
                    "plane" => &["normal", "offset"],
                    "cylinder" => &["radius", "axis", "point", "length", "concave"],
                    "cone" => &["half_angle", "axis", "apex", "length", "concave"],
                    "torus" => &["major", "minor", "axis", "centre", "concave"],
                    "sphere" => &["radius", "centre", "concave"],
                    "free-form" => &["control_points", "axis", "origin", "length", "concave"],
                    "leftover" => &[],
                    other => panic!("{other}"),
                };
                if kind != "leftover" {
                    assert_eq!(face.get("geometry").keys(), geometry_keys, "{name}: {kind}");
                }
            }
        }
    }

    #[test]
    fn the_report_of_a_model_with_every_kind_of_face_lists_them_all() {
        let (_, json) =
            report_of_part(&rounded_box((40.0, 30.0, 20.0), 4.0, 12), FaceMode::Aligned);
        let json = parse(&json);
        let kinds = json.get("totals").get("kinds");
        assert_eq!(kinds.get("plane").get("faces").number(), 6.0);
        assert_eq!(kinds.get("cylinder").get("faces").number(), 12.0);
        assert_eq!(kinds.get("sphere").get("faces").number(), 8.0);
        assert_eq!(kinds.get("leftover").get("faces").number(), 0.0);
        assert_eq!(json.get("patches").list().len(), 0);
        let sphere = json
            .get("faces")
            .list()
            .iter()
            .find(|f| f.get("kind").text() == "sphere")
            .unwrap();
        assert!((sphere.get("geometry").get("radius").number() - 4.0).abs() < 1e-4);
    }

    #[test]
    fn a_report_of_leftovers_lists_patches_and_no_geometry() {
        let (analysis, text) = report_of_part(&unit_cube(), FaceMode::Triangles);
        let json = parse(&text);
        assert_eq!(json.get("faces").list().len(), 0);
        let patches = json.get("patches").list();
        assert_eq!(patches.len(), 1);
        assert_eq!(patches[0].get("kind").text(), "leftover");
        assert_eq!(patches[0].get("triangles").number(), 12.0);
        assert!(!patches[0].keys().contains(&"geometry"));
        assert_eq!(json.get("totals").get("faces").number(), 12.0);
        assert_eq!(analysis.totals().patches, 1);
        assert!(text.contains("\"faces\": [],"), "{text}");
    }

    #[test]
    fn the_csv_has_a_row_for_every_face_and_every_patch() {
        let part = pin_with_cross_hole(6.0, 30.0, 2.5, 15.0, 96, 8, true);
        let analysis = analyse(&model_of(&part), FaceMode::Aligned).unwrap();
        assert!(!analysis.patches().is_empty());
        let csv = analysis.report_csv();
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines[0], CSV_HEADER);
        assert!(lines[0].starts_with("id,kind,triangles,area,"));
        assert_eq!(
            lines.len(),
            1 + analysis.faces().len() + analysis.patches().len()
        );
        let width = lines[0].split(',').count();
        assert_eq!(width, 25);
        for line in &lines[1..] {
            assert_eq!(line.split(',').count(), width, "{line}");
        }
        assert!(csv.ends_with('\n'));
        // The patches come last and say what they are.
        let last: Vec<&str> = lines.last().unwrap().split(',').collect();
        assert_eq!(last[1], "leftover");
        assert!(last[12..].iter().all(|c| c.is_empty()), "{last:?}");
        // A plane has its normal and offset; a cylinder its radius.
        let columns: Vec<&str> = lines[0].split(',').collect();
        let column = |name: &str| columns.iter().position(|c| *c == name).unwrap();
        let rows: Vec<Vec<&str>> = lines[1..].iter().map(|l| l.split(',').collect()).collect();
        let plane = rows.iter().find(|r| r[1] == "plane").unwrap();
        assert!(
            plane[column("axis_z")].parse::<f64>().is_ok() && !plane[column("offset")].is_empty()
        );
        assert!(plane[column("radius")].is_empty());
        let (analysis2, _) = report_of_part(
            &pin_with_cross_hole(6.0, 30.0, 2.5, 15.0, 96, 64, true),
            FaceMode::Aligned,
        );
        let csv2 = analysis2.report_csv();
        let cylinder = csv2
            .lines()
            .find(|l| l.split(',').nth(1) == Some("cylinder"))
            .unwrap();
        let cells: Vec<&str> = cylinder.split(',').collect();
        assert!(
            (cells[column("radius")].parse::<f64>().unwrap() - 6.0).abs() < 1e-3
                || (cells[column("radius")].parse::<f64>().unwrap() - 2.5).abs() < 1e-3
        );
        assert!(cells[column("concave")] == "true" || cells[column("concave")] == "false");
    }

    #[test]
    fn the_name_of_the_report_decides_its_format() {
        assert!(report_is_csv(Path::new("faces.csv")));
        assert!(report_is_csv(Path::new("dir/FACES.CSV")));
        assert!(!report_is_csv(Path::new("faces.json")));
        assert!(!report_is_csv(Path::new("faces")));
        assert!(!report_is_csv(Path::new("faces.csv.txt")));
    }

    #[test]
    fn every_mode_has_a_name_that_is_the_command_lines() {
        let names: Vec<&str> = MODES.iter().map(|&m| mode_key(m)).collect();
        assert_eq!(names, ["aligned", "shapes", "planar", "triangles"]);
    }

    #[test]
    fn a_model_that_cannot_be_a_solid_cannot_be_analysed() {
        // A cube without a face has a boundary.
        let mut open = unit_cube();
        open.pop();
        let err = analyse(&model_of(&open), FaceMode::Aligned).unwrap_err();
        assert!(matches!(err, Error::Unsuitable(_)), "{err}");
    }

    /// Resident memory of this process, from the kernel, in kilobytes: (now, highest so far).
    #[cfg(target_os = "linux")]
    fn memory_kb() -> (u64, u64) {
        let status = fs::read_to_string("/proc/self/status").unwrap();
        let field = |name: &str| {
            status
                .lines()
                .find_map(|l| l.strip_prefix(name))
                .and_then(|l| l.trim().trim_end_matches("kB").trim().parse().ok())
                .unwrap()
        };
        (field("VmRSS:"), field("VmHWM:"))
    }

    /// `cargo test --release -- --ignored --nocapture memory_of_an_analysis` measures what an
    /// analysis holds for a model of about 200,000 triangles. Run it alone: the highest
    /// resident size is the one of the whole process.
    fn objects_of(file: &TempFile) -> Vec<LoadedModel> {
        crate::load_objects(file.path()).unwrap().objects
    }

    #[test]
    fn the_report_of_an_object_says_which_it_is_and_that_of_a_file_of_one_object_is_as_it_was() {
        use crate::testutil::boxes;
        let several = TempFile::new(
            "plate.obj",
            boxes(&[
                (Some("base"), [0.0; 3], [1.0; 3]),
                (Some(""), [4.0, 0.0, 0.0], [1.0, 2.0, 3.0]),
            ])
            .as_bytes(),
        );
        let models = objects_of(&several);
        let named = analyse(&models[0], FaceMode::Aligned).unwrap();
        let unnamed = analyse(&models[1], FaceMode::Aligned).unwrap();
        let (named, unnamed) = (
            named.report_json(LengthUnit::Millimetre),
            unnamed.report_json(LengthUnit::Millimetre),
        );
        // The new keys end the `model` object: after `mode`, and nothing else moved.
        assert!(
            named.contains("\"mode\": \"aligned\",\n    \"object\": \"base\",\n    \"object_number\": 1,\n    \"objects\": 2\n  },"),
            "{named}"
        );
        assert!(
            unnamed.contains("\"object\": null,\n    \"object_number\": 2,"),
            "{unnamed}"
        );

        let alone = TempFile::new(
            "one.obj",
            boxes(&[(Some("base"), [0.0; 3], [1.0; 3])]).as_bytes(),
        );
        let model = objects_of(&alone).remove(0);
        let json = analyse(&model, FaceMode::Aligned)
            .unwrap()
            .report_json(LengthUnit::Millimetre);
        assert!(json.contains("\"mode\": \"aligned\"\n  },"), "{json}");
        assert!(!json.contains("object"), "{json}");
    }

    #[test]
    fn the_objects_written_from_their_analyses_are_the_file_that_the_models_give() {
        use crate::testutil::boxes;
        let file = TempFile::new(
            "plate.obj",
            boxes(&[
                (Some("base"), [0.0; 3], [1.0; 3]),
                (Some("lid"), [4.0, 0.0, 0.0], [1.0, 2.0, 3.0]),
            ])
            .as_bytes(),
        );
        let models = objects_of(&file);
        let options = ExportOptions::default();
        let (from_models, from_analyses) = (
            file.path().with_extension("a.step"),
            file.path().with_extension("b.step"),
        );
        let made = crate::export_together(
            &models,
            OutputFormat::Step,
            &from_models,
            &options,
            FaceMode::Aligned,
            true,
        )
        .unwrap();
        let analyses: Vec<Analysis> = models
            .iter()
            .map(|m| analyse_with_fit(m, FaceMode::Aligned, true).unwrap())
            .collect();
        let joined = Analysis::export_together(&analyses, &from_analyses, &options).unwrap();
        assert_eq!((made.solids, made.faces), (joined.solids, joined.faces));
        assert_eq!(made.warnings, joined.warnings);
        // The same bytes but for the file name and the time that the header holds.
        let without_header = |path: &Path| {
            let text = fs::read_to_string(path).unwrap();
            text.split_once("FILE_SCHEMA").unwrap().1.to_string()
        };
        assert_eq!(without_header(&from_models), without_header(&from_analyses));
    }

    #[test]
    #[ignore = "a measurement, not a check"]
    #[cfg(target_os = "linux")]
    fn memory_of_an_analysis() {
        let sphere = uv_sphere(300, 333, 10.0);
        let model = model_of(&sphere);
        drop(sphere);
        let triangles = model.mesh.triangles.len();
        for mode in [FaceMode::Aligned, FaceMode::Triangles] {
            let (before, _) = memory_kb();
            let started = std::time::Instant::now();
            let analysis = analyse(&model, mode).unwrap();
            let took = started.elapsed();
            let (after, high) = memory_kb();
            println!(
                "{mode:?}: {triangles} triangles, {} vertices: {} faces, {} patches; {:.1} s; \
                 analysis holds {:.1} MB ({:.0} bytes per triangle), process grew {:.1} MB, \
                 peak {:.1} MB",
                analysis.mesh().vertices.len(),
                analysis.totals().faces,
                analysis.patches().len(),
                took.as_secs_f64(),
                analysis.memory_bytes() as f64 / 1e6,
                analysis.memory_bytes() as f64 / triangles as f64,
                (after as f64 - before as f64) / 1e3,
                high as f64 / 1e3,
            );
            drop(analysis);
        }
    }
}
