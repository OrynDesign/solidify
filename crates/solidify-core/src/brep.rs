// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The boundary representation of a solid: faces bounded by loops of edges,
//! ready to be written by a CAD format.
//!
//! It is built from the triangles of a closed mesh and its regions
//! ([`crate::planar`], [`crate::cylinder`]): the triangles of a planar region
//! become one flat face, the facets of a cylinder one cylindrical face, and every
//! other triangle stays a face of its own, so partial recognition never loses
//! geometry.
//!
//! * **Edges.** A mesh edge separates two faces when its triangles belong to
//!   different regions. The boundary edges between two vertices that are *nodes*
//!   (a vertex where three or more faces meet, or one touched by a triangle that
//!   is not part of a region) form chains; a chain that is straight within the
//!   tolerance becomes one straight edge, and the vertices in the middle of it
//!   disappear. A chain that bends is cut at the corners. Where a cylinder meets
//!   a plane across its axis the chain is a circle (a full one starts where
//!   every circle of the cylinder starts) or an arc of one.
//!   Where a cylinder meets another cylinder that is not parallel to it (a hole drilled
//!   across a shaft) or a plane that is neither perpendicular nor parallel to its axis, the
//!   chain is a closed curve of its own, a saddle or an ellipse: one B-spline through the
//!   corners of the chain taken onto both surfaces, starting where the surface that it goes
//!   round starts its circles.
//! * **Loops.** The boundary of a region chains into loops by walking the
//!   triangles that touch each vertex: one outer loop and any number of holes. A surface
//!   that goes all round has two loops that go round it, joined by a seam, and a loop for
//!   each hole in it; a seam that would run through a hole is moved (the circles of every
//!   surface about that axis start somewhere else), and so is the start of the circles of every
//!   surface about one axis when a loop of a face starts at a vertex of the mesh: all start at
//!   the azimuth of a vertex of it that leaves the most faces right (`seam_turns`).
//! * **Exact geometry.** The plane of a face comes from the fit of its region,
//!   and every node is moved onto the surfaces that meet there (a corner is the
//!   intersection of its planes and cylinders), so each face is exactly flat or
//!   exactly cylindrical and each edge exactly the intersection of the two
//!   surfaces beside it. A cylinder that goes all round is one face bounded by
//!   its two circles and a seam, which its loop runs once each way.
//!
//! A region whose loops are not a clean outer loop with holes, or whose geometry
//! collapses, goes back to being triangles and the construction is repeated, so
//! the result is always a valid solid; a curved region in several pieces gives back
//! all but the largest.

use crate::Mesh;
use crate::chords;
use crate::curved::{Curved, Extrusion, Kind};
use crate::cylinder::{Cylinder, axis_of, design};
use crate::nesting::Role;
use crate::nurbs::BSplineSurface;
use crate::planar::{FREE, Plane, Regions};
use crate::spline::{self, BSpline};
use crate::step::format::snap;
use crate::topology::Topology;
use crate::validate::{cross, dot, norm, sub};
use std::sync::atomic::Ordering;

const NONE: u32 = u32::MAX;
/// How many times regions are given up before all of them are.
const MAX_ROUNDS: usize = 16;
/// The most times that the start of the circles is turned to make seams exact in one build (each turn is a round of its own).
const MAX_EXACT: u32 = 4;

/// A flat region of at most this many triangles that a cylinder ends against is a facet of a fillet.
const MAX_FACET_TRIANGLES: u32 = 2;
/// Two surfaces whose normals along a chain make an angle with this sine (ten degrees) or less graze.
const GRAZING_SINE: f64 = 0.1736;
/// A node is not moved further than this many tolerances to reach its planes.
const MAX_MOVE: f64 = 8.0;
/// An edge shorter than this many tolerances is not an edge.
const MIN_EDGE: f64 = 0.01;
/// How far from perpendicular or parallel to a cylinder's axis a plane may be (radians).
const PLANE_ANGLE: f64 = 5e-3;
/// A flat face and a curved one are tangent along their edge where the cosine of the angle between their normals is above
/// this (two degrees: the surfaces that were fitted on their own are a tenth of a degree off tangent at worst).
const TANGENT_COSINE: f64 = 0.9994;

/// One use of an edge by a loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Oriented {
    /// Edge number.
    pub edge: u32,
    /// True when the loop runs along the edge from its first to its second vertex.
    pub forward: bool,
}

/// A closed chain of edges, a range of [`Brep::oriented`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct Loop {
    pub first: u32,
    pub len: u32,
}

/// The curve of an edge.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Curve {
    /// A straight line from the first vertex to the second.
    Line,
    /// A circle about `axis` through `centre`, run counter-clockwise from the
    /// first vertex to the second (the whole circle when they are one vertex).
    Circle {
        centre: [f64; 3],
        axis: [f64; 3],
        ref_dir: [f64; 3],
        radius: f64,
    },
    /// A free-form curve: its number in [`Brep::splines`], run from the first vertex to the
    /// second (the whole curve when they are one vertex).
    Spline(u32),
}

/// The surface of a face.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Surface {
    Plane,
    /// A curved surface: its number in [`Brep::curved`].
    Curved(u32),
    /// A bicubic B-spline surface: its number in [`Brep::nurbs`]. Only one face lies on it.
    Nurbs(u32),
}

/// A face: its loops are a range of [`Brep::loops`], the outer loop first, then
/// the holes (a cylinder has a single loop, with its seam).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Face {
    /// Unit normal of a plane, pointing out of the solid (unused by a cylinder).
    pub normal: [f64; 3],
    /// The plane is `normal . x = offset` (zero for a face on a curved surface): what the writer places a flat face by, as
    /// a vertex of the face is off its surfaces by what it was placed off them by.
    pub offset: f64,
    /// A vertex of the outer loop (a point on the plane).
    pub origin: u32,
    /// Shell the face belongs to.
    pub shell: u32,
    pub first_loop: u32,
    pub loop_count: u32,
    /// Made of several triangles (as opposed to a single triangle).
    pub merged: bool,
    pub surface: Surface,
    /// Does the normal of the face agree with the normal of its surface? It does
    /// not for a hole, whose wall faces the axis.
    pub same_sense: bool,
}

/// The faces, edges and vertices of a solid.
#[derive(Debug, Clone)]
pub(crate) struct Brep {
    /// Position of every vertex.
    pub points: Vec<[f64; 3]>,
    /// True for a position that was computed (written with 12 decimals), false
    /// for one that is a vertex of the mesh (written as its shortest decimal).
    pub moved: Vec<bool>,
    /// Edges as two vertex numbers: the curve runs from the first to the second.
    pub edges: Vec<[u32; 2]>,
    /// The curve of every edge.
    pub curves: Vec<Curve>,
    /// The curved surfaces the faces lie on.
    pub curved: Vec<Curved>,
    /// The B-spline surfaces the faces lie on (see `nurbs_faces.rs`).
    pub nurbs: Vec<BSplineSurface>,
    pub faces: Vec<Face>,
    pub loops: Vec<Loop>,
    pub oriented: Vec<Oriented>,
    /// Number of shells: the separate pieces, solids and cavities together.
    pub shells: usize,
    /// What every shell is: a solid, or a cavity of one. `build` makes every shell a solid;
    /// [`crate::Solid::brep`] says which are cavities. The faces of a cavity are those of a
    /// shell turned the other way, as STEP writes the shell of a void: their normals point away
    /// from the empty space the shell encloses (into the material).
    pub roles: Vec<Role>,
    /// Flat faces made of more than one triangle.
    pub planar_faces: usize,
    /// Faces on a cylinder.
    pub cylindrical_faces: usize,
    /// Faces on a cone.
    pub conical_faces: usize,
    /// Faces on a torus.
    pub toroidal_faces: usize,
    /// Faces on a sphere.
    pub spherical_faces: usize,
    /// Faces on a free-form wall (an extrusion of a B-spline curve).
    pub extruded_faces: usize,
    /// Faces on a B-spline surface.
    pub nurbs_faces: usize,
    /// The free-form curves of the edges.
    pub splines: Vec<BSpline>,
    /// The largest distance of a vertex from the surface of a face it bounds. It
    /// is zero when every face is a single triangle; otherwise it is about the
    /// noise of the coordinates, since a vertex shared by four or more faces
    /// cannot lie exactly on all their surfaces.
    pub deviation: f64,
    /// What [`Brep::deviation`] is without the chords (see `chords.rs`): how far the corners that
    /// were placed are from the surfaces they lie on, the part of it that says how exactly the
    /// positions are known. The digits of the coordinates follow this and not the chords, which
    /// widen the declared uncertainty but would round the corners of a thin face out of shape.
    pub exact_deviation: f64,
    /// The largest distance between a vertex of the mesh and the result (see
    /// [`vertex_distances`]).
    pub max_distance: f64,
    /// The mean of that distance over all the vertices of the mesh.
    pub mean_distance: f64,
    /// Were the surfaces found with fitting (`fit.rs`) on? The positions of such a file keep seven
    /// decimals at least (see the writer).
    pub fitted: bool,
    /// Were the surfaces found by a search that was given more work than the others (`Regions::extended`)?
    pub extended: bool,
    /// The face of every triangle of the mesh (a number in [`Brep::faces`]).
    pub triangle_face: Vec<u32>,
    /// The distance of every vertex of the mesh from the result (the numbers
    /// [`vertex_distances`] reduces to `max_distance` and `mean_distance`).
    pub vertex_distance: Vec<f32>,
    /// The tolerance that the faces were found with (`Regions::tolerance`): what curves made afterwards are judged by.
    pub tolerance: f64,
    /// The vertex of the B-rep that every vertex of the mesh became (`u32::MAX` for a vertex that is no corner):
    /// what a curve found on the mesh needs to find its ends here.
    pub node_of: Vec<u32>,
    /// How many faces the faces that gave units back save over going back whole (`Regions::units_saved`).
    pub units_saved: usize,
}

impl Brep {
    /// The loops of a face, outer loop first.
    pub(crate) fn loops_of(&self, face: &Face) -> &[Loop] {
        &self.loops[face.first_loop as usize..(face.first_loop + face.loop_count) as usize]
    }

    /// For every face, is it a flat face that a curved face is tangent to? It lies along an edge with a curved face and
    /// the normals of the two are within a few degrees of one another at the middle of the edge (a fillet that runs into a
    /// wall, a cone into a chamfer; a hole through a plate crosses it at a right angle). The flat faces that a curved
    /// face is tangent to need the exact numbers of a plane.
    pub(crate) fn tangent_to_curved(&self) -> Vec<bool> {
        let mut faces_of: Vec<Vec<usize>> = vec![Vec::new(); self.edges.len()];
        for (f, face) in self.faces.iter().enumerate() {
            for o in self.loops_of(face).iter().flat_map(|l| self.edges_of(l)) {
                faces_of[o.edge as usize].push(f);
            }
        }
        let mut tangent = vec![false; self.faces.len()];
        for (e, faces) in faces_of.iter().enumerate() {
            let (Some(&flat), Some(&round)) = (
                faces
                    .iter()
                    .find(|&&f| self.faces[f].surface == Surface::Plane),
                faces
                    .iter()
                    .find(|&&f| matches!(self.faces[f].surface, Surface::Curved(_))),
            ) else {
                continue;
            };
            let Surface::Curved(k) = self.faces[round].surface else {
                continue;
            };
            let middle = self.edge_points(e, 2)[1];
            if let Some(gradient) = self.curved[k as usize].gradient(middle) {
                // (a degree is 0.017 radian: the cosine is above 0.9995 within a degree and a half)
                tangent[flat] |= dot(self.faces[flat].normal, gradient).abs() > TANGENT_COSINE;
            }
        }
        tangent
    }

    /// The edges of a loop in order.
    pub(crate) fn edges_of(&self, l: &Loop) -> &[Oriented] {
        &self.oriented[l.first as usize..(l.first + l.len) as usize]
    }

    /// `n + 1` points of the curve of edge `e`, evenly spread from its first vertex to its second.
    pub(crate) fn edge_points(&self, e: usize, n: usize) -> Vec<[f64; 3]> {
        let [from, to] = self.edges[e];
        let ends = (self.points[from as usize], self.points[to as usize]);
        (0..=n)
            .map(|k| {
                point_along(
                    self.curves[e],
                    &self.splines,
                    ends,
                    from == to,
                    k as f64 / n as f64,
                )
            })
            .collect()
    }

    /// How far the corners and the edges of the faces that lie on B-spline surfaces are from them: the
    /// largest distance of a corner, or of a point along an edge (the straight chords that a patch ends
    /// in are not on the surface where the mesh is coarse), from the surface of the face they bound.
    /// The file declares four times it as its uncertainty.
    pub(crate) fn nurbs_mismatch(&self) -> f64 {
        let mut worst = 0.0f64;
        for face in &self.faces {
            if let Surface::Nurbs(i) = face.surface {
                let uses = self.loops_of(face).iter().flat_map(|l| self.edges_of(l));
                worst = worst.max(self.offset_from(&self.nurbs[i as usize], uses.copied()));
            }
        }
        worst
    }

    /// The largest distance from `surface` of the ends and of [`EDGE_SAMPLES`] points between them of the
    /// edges that `uses` runs along.
    pub(crate) fn offset_from(
        &self,
        surface: &BSplineSurface,
        uses: impl IntoIterator<Item = Oriented>,
    ) -> f64 {
        let mut worst = 0.0f64;
        for o in uses {
            for p in self.edge_points(o.edge as usize, EDGE_SAMPLES) {
                worst = worst.max(distance_to_surface(surface, p));
            }
        }
        worst
    }

    /// [`Brep::offset_from`] for a curve that is not in the B-rep yet: the same points of it, the same distances.
    pub(crate) fn offset_of_curve(surface: &BSplineSurface, curve: &BSpline) -> f64 {
        (0..=EDGE_SAMPLES)
            .map(|k| distance_to_surface(surface, curve.point(k as f64 / EDGE_SAMPLES as f64)))
            .fold(0.0, f64::max)
    }

    /// The vertex a loop reaches the use `o` from.
    #[cfg(test)]
    pub(crate) fn start_of(&self, o: Oriented) -> u32 {
        let [a, b] = self.edges[o.edge as usize];
        if o.forward { a } else { b }
    }

    /// Moves the whole solid by `by`, in `f64`: every vertex, the centre of every circle, the
    /// point each curved surface is described by and the control points of every free-form
    /// curve. Directions and sizes stay; a face keeps its vertex as its point, so its plane
    /// moves with it. A vertex that is a corner of the mesh (it holds the shortest decimal of
    /// its `f32`) is rounded to nine decimals after the sum, which keeps the digits of a
    /// decimal offset and of the file (a corner at 0.55 from an offset of 140 is 140.55, not
    /// 140.55000000000001); one that was computed (`moved`) is written with 12 decimals as it
    /// is. This is how a model that was read from small numbers about a centre
    /// ([`Mesh::offset`]) gets back to where its file puts it.
    pub(crate) fn translate(&mut self, by: [f64; 3]) {
        if by == [0.0; 3] {
            return;
        }
        let add = |p: [f64; 3]| -> [f64; 3] { std::array::from_fn(|i| p[i] + by[i]) };
        for (point, moved) in self.points.iter_mut().zip(&self.moved) {
            let sum = add(*point);
            *point = if *moved { sum } else { sum.map(nine_decimals) };
        }
        for curve in &mut self.curves {
            if let Curve::Circle { centre, .. } = curve {
                *centre = add(*centre);
            }
        }
        for face in self
            .faces
            .iter_mut()
            .filter(|f| f.surface == Surface::Plane)
        {
            face.offset += dot(face.normal, by);
        }
        for surface in &mut self.curved {
            match surface {
                Curved::Cylinder(c) => c.origin = add(c.origin),
                Curved::Cone(c) => c.apex = add(c.apex),
                Curved::Torus(t) => t.centre = add(t.centre),
                Curved::Sphere(s) => s.centre = add(s.centre),
                Curved::Extrusion(e) => {
                    e.origin = add(e.origin);
                    e.profile = std::sync::Arc::new(e.profile.translated(by));
                }
            }
        }
        for spline in &mut self.splines {
            *spline = spline.translated(by);
        }
        for surface in &mut self.nurbs {
            for p in &mut surface.points {
                *p = add(*p);
            }
        }
    }
}

/// The points of an edge that are measured against the surface of a face on a B-spline surface, besides
/// its ends: a chord can leave the surface between its ends.
const EDGE_SAMPLES: usize = 4;

/// The distance from `p` to the surface: Newton's method from the point of the surface that the control
/// point nearest to `p` belongs to (the control net follows the surface).
fn distance_to_surface(surface: &BSplineSurface, p: [f64; 3]) -> f64 {
    let squared = |c: [f64; 3]| (0..3).map(|k| (c[k] - p[k]).powi(2)).sum::<f64>();
    let nearest = (0..surface.points.len())
        .min_by(|&i, &j| squared(surface.points[i]).total_cmp(&squared(surface.points[j])))
        .expect("a surface has control points");
    let greville = |knots: &[f64], i: usize| (knots[i + 1] + knots[i + 2] + knots[i + 3]) / 3.0;
    let (i, j) = (nearest / surface.nv, nearest % surface.nv);
    surface
        .nearest(
            p,
            greville(&surface.knots_u, i),
            greville(&surface.knots_v, j),
        )
        .2
}

/// `value` rounded to nine decimals, as the nearest `f64` to that decimal (an integer divided by
/// a power of ten is the correctly rounded quotient, so the shortest text of the result is the
/// decimal itself). A value too large for that to be exact is left as it is.
fn nine_decimals(value: f64) -> f64 {
    const SCALE: f64 = 1e9;
    if value.abs() < 9e6 {
        (value * SCALE).round() / SCALE
    } else {
        value
    }
}

struct Context<'a> {
    mesh: &'a Mesh,
    topology: &'a Topology,
    positions: Vec<[f64; 3]>,
    /// Surfaces that touch are made to touch exactly, and the rings and corners follow (see `contact`).
    exact: bool,
    /// The box of the mesh, in the rounds of the faces that were too thin for the file only (see `settle`): a corner that
    /// a face takes out of it goes back with the face.
    bounds: Option<([f64; 3], [f64; 3])>,
    /// The times that the start of the circles has been turned to make a seam exact (`Attempt::Exact`).
    exacted: std::cell::Cell<u32>,
}

enum Attempt {
    /// The faces, how far each curved face (by its place in `Regions::curved`) is off the surfaces that meet it, and the
    /// flat faces whose loops have curves that cross (a region and its triangles): they are faces in this build, and
    /// `settle` gives them back when the rounds are over.
    Done(Box<Brep>, Vec<f64>, Vec<(u32, usize)>),
    /// Regions to give up before trying again, triangles whose units go back to their flat regions, the faces that lose
    /// them, and what the file declares without the chords of those (see `Regions::held`).
    Demote(Vec<bool>, Vec<u32>, Vec<u32>, f64),
    /// The seam of a surface that goes all round crosses a hole in it: the faces that do (a
    /// region and the direction of its axis), and the azimuth span of every hole of the faces
    /// that go all round (the direction of the axis and the angles it lies between, from the
    /// start of the circles), so that the start can be turned to where none is.
    Turn {
        crossing: Vec<(u32, [f64; 3])>,
        holes: Vec<([f64; 3], f64, f64)>,
    },
    /// A surface that goes all round has a loop that starts at a vertex of the mesh (a ring that is
    /// part circle, part curve of another surface, or a circle with a corner of the mesh on it) and
    /// no vertex of it is where the circles of the surface start: for each line with such a face, a
    /// region of it, the direction of its axis and the azimuth to which the start of the circles of
    /// every surface on that line is turned (`seam_turns`), so that the seam can run from the
    /// vertex of one loop to the vertex of the other.
    Align(Vec<(u32, [f64; 3], f64)>),
    /// Every surface that goes all round has its loops where the circles start, within a reach, and some seam leans: for
    /// each line, a region of it, the direction of its axis and the azimuth that every loop from a vertex has a vertex
    /// at, to which the start of the circles of every surface on the line is turned (`exact_turns`).
    Exact(Vec<(u32, [f64; 3], f64)>),
}

/// The loops of a face that goes all round that start at a vertex of the mesh (every loop but a closed curve that has a
/// vertex of its own): the azimuth of every vertex of each about the axis of its line, from where the circles of the
/// surface start, with its distance from the axis. `weight` is the triangles of the face.
struct Seam {
    region: u32,
    axis: [f64; 3],
    origin: [f64; 3],
    weight: usize,
    /// Is the surface a cone? (the one that a mesher gives no triangles where its seam leans, see `exact_turns`)
    cone: bool,
    loops: Vec<Vec<(f64, f64)>>,
    /// Is a hole of the face across where the circles start? (a seam made there would run through it)
    across: bool,
}

/// Does the loop have a vertex within `reach` of the half plane of the axis at `azimuth`? The seam that leaves it from
/// there is the straight line of the surface as far as the corners of the mesh are known (a corner is moved as far as
/// [`MAX_MOVE`] tolerances to reach its surfaces); the chord of that arc is off the surface by `reach^2 / 8 rho`, nothing.
fn on_seam(vertices: &[(f64, f64)], azimuth: f64, reach: f64) -> bool {
    vertices.iter().any(|&(at, rho)| {
        let apart = (at - azimuth).rem_euclid(std::f64::consts::TAU);
        apart.min(std::f64::consts::TAU - apart) * rho <= reach
    })
}

/// A vertex of a loop that goes round a surface: its azimuth, its distance from the axis and its place.
type Corner = (f64, f64, [f64; 3]);

/// Where the seam of a surface that goes all round leaves its two loops: a vertex of each on the line where the circles start
/// (the one nearest to it when none is on it), and of those the two nearest to one another. A loop may have two on the line,
/// a notch whose side lies along it, and a seam from the farther would run along that side, over an edge of its own face.
fn seam_ends(first: &[Corner], second: &[Corner], reach: f64) -> (usize, usize) {
    let on_line = |corners: &[Corner]| -> Vec<usize> {
        let mut order: Vec<usize> = (0..corners.len()).collect();
        order.sort_by(|&x, &y| corners[x].0.abs().total_cmp(&corners[y].0.abs()));
        let near: Vec<usize> = order
            .iter()
            .copied()
            .filter(|&k| on_seam(&[(corners[k].0, corners[k].1)], 0.0, reach))
            .collect();
        if near.is_empty() {
            order.truncate(1);
            order
        } else {
            near
        }
    };
    let apart = |&(x, y): &(usize, usize)| norm(sub(first[x].2, second[y].2));
    let to = on_line(second);
    on_line(first)
        .into_iter()
        .flat_map(|x| to.iter().map(move |&y| (x, y)))
        .min_by(|p, q| apart(p).total_cmp(&apart(q)))
        .unwrap_or((0, 0))
}

/// For every line with a face whose seam cannot leave its loops where the circles start, what `Attempt::Align` asks for:
/// the region of the first such face, the direction of the axis, and the azimuth to turn the start of the circles of
/// every surface on the line to. That is the azimuth of a vertex of any loop on the line, or none, that leaves the most
/// triangles in faces whose loops all have a vertex there; a tie goes to the start of the last loop of the first face,
/// which is what that face asks for by itself, then to none: the faces that are left out ask again after the turn, and
/// go back to triangles one at a time.
fn seam_turns(seams: &[Seam], reach: f64) -> Vec<(u32, [f64; 3], f64)> {
    let right = |s: &Seam, at: f64| s.loops.iter().all(|l| on_seam(l, at, reach));
    let mut done = vec![false; seams.len()];
    let mut turns = Vec::new();
    for (k, first) in seams.iter().enumerate() {
        if done[k] || right(first, 0.0) {
            continue;
        }
        let line: Vec<&Seam> = seams
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                parallel(s.axis, first.axis)
                    && norm(cross(sub(s.origin, first.origin), first.axis)) <= reach
            })
            .map(|(j, s)| {
                done[j] = true;
                s
            })
            .collect();
        let kept =
            |at: f64| -> usize { line.iter().filter(|s| right(s, at)).map(|s| s.weight).sum() };
        let own = first.loops[first.loops.len() - 1][0].0;
        let best = [own, 0.0]
            .into_iter()
            .chain(
                line.iter()
                    .flat_map(|s| s.loops.iter().flatten().map(|&(at, _)| at)),
            )
            .fold((own, 0), |best, at| {
                let share = kept(at);
                if share > best.1 { (at, share) } else { best }
            })
            .0;
        turns.push((first.region, first.axis, best));
    }
    turns
}

/// What a cylinder or a cone that goes all round needs for its seam when no turn of the start of the circles gives both its
/// loops a vertex on one line (`Attempt::Align` asked once and some loop still has none): a vertex on an arc of circle of each
/// loop that has none, where the line crosses it, and the arc cut in two there. The line is the one that a vertex of either
/// loop is on, within `reach` of where the circles start, or where they start, and the seam runs along it between the two
/// places where the loops meet it that are nearest to one another. Nothing else of either loop may cross the line between
/// them, an edge that runs along it included, or the seam would run over an edge of its own face. The cuts are, for each arc
/// that is cut, its segment and the point of its circle on the line (none for a face with a vertex of each loop there
/// already), and `None` for a face that cannot have a seam so: no loop of arcs that the line crosses, or something across it.
/// The seam of a torus or a sphere is an arc of its profile, whose places have no order along it, and they are left to `Align`.
fn seam_cuts(
    surface: &Curved,
    rings: [&[(u32, bool)]; 2],
    segments: &Segments,
    at: impl Fn(u32) -> [f64; 3],
    reach: f64,
) -> Option<Vec<(u32, [f64; 3])>> {
    use std::f64::consts::{PI, TAU};
    if !matches!(surface, Curved::Cylinder(_) | Curved::Cone(_)) {
        return None;
    }
    let (axis, origin) = (surface.axis(), surface.origin());
    let height = |p: [f64; 3]| surface.profile(p).0;
    // How far along its circle a point is from where the circles start.
    let off = |p: [f64; 3]| {
        let a = surface.angle(p).rem_euclid(TAU);
        a.min(TAU - a) * surface.profile(p).1
    };
    let on_line: Vec<Vec<[f64; 3]>> = rings
        .iter()
        .map(|ring| {
            let corners = ring.iter().map(|&(s, forward)| {
                let [x, y] = segments.ends[s as usize];
                at(if forward { x } else { y })
            });
            corners.filter(|&p| off(p) <= reach).collect()
        })
        .collect();
    let direction = match on_line.iter().flatten().next() {
        Some(&p) => surface.radial(p)?,
        None => surface.ref_dir(),
    };
    // Where each loop meets the line: at its vertices there, or on the arcs of circle about the axis that cross it.
    type Place = (Option<u32>, [f64; 3]);
    let places: Vec<Vec<Place>> = rings
        .iter()
        .zip(&on_line)
        .map(|(ring, vertices)| {
            if !vertices.is_empty() {
                return vertices.iter().map(|&p| (None, p)).collect();
            }
            ring.iter()
                .filter_map(|&(segment, _)| {
                    let Curve::Circle {
                        centre,
                        axis: about,
                        ref_dir,
                        radius,
                    } = segments.curve[segment as usize]
                    else {
                        return None;
                    };
                    if !parallel(about, axis) || norm(cross(sub(centre, origin), axis)) > reach {
                        return None;
                    }
                    let flat = sub(direction, about.map(|x| x * dot(direction, about)));
                    let length = norm(flat);
                    if length <= 0.0 {
                        return None;
                    }
                    let p: [f64; 3] =
                        std::array::from_fn(|i| centre[i] + radius * flat[i] / length);
                    let [x, y] = segments.ends[segment as usize];
                    let side = cross(about, ref_dir);
                    let angle = |q: [f64; 3]| {
                        let r = sub(q, centre);
                        dot(r, side).atan2(dot(r, ref_dir))
                    };
                    let from = angle(at(x));
                    let sweep = if x == y {
                        TAU
                    } else {
                        (angle(at(y)) - from).rem_euclid(TAU)
                    };
                    let along = (angle(p) - from).rem_euclid(TAU);
                    // Both pieces are longer than a corner may be moved: a vertex nearer would be on the line already.
                    (along * radius > reach && (sweep - along) * radius > reach)
                        .then_some((Some(segment), p))
                })
                .collect()
        })
        .collect();
    // Does nothing of either loop meet the line between two heights, apart from the two places that the seam leaves?
    let clear = |from: f64, to: f64| -> bool {
        let (low, high) = (from.min(to) + reach, from.max(to) - reach);
        let side = cross(axis, direction);
        let phi = |p: [f64; 3]| {
            let r = sub(p, origin);
            dot(r, side).atan2(dot(r, direction))
        };
        let on = |p: [f64; 3]| {
            (low..=high).contains(&height(p)) && phi(p).abs() * surface.profile(p).1 <= reach
        };
        rings.iter().all(|ring| {
            ring.iter().all(|&(segment, _)| {
                let [x, y] = segments.ends[segment as usize];
                let curve = segments.curve[segment as usize];
                let samples: Vec<[f64; 3]> = (0..=SAMPLES)
                    .map(|k| {
                        let t = k as f64 / SAMPLES as f64;
                        point_along(curve, &segments.splines, (at(x), at(y)), x == y, t)
                    })
                    .collect();
                samples.windows(2).all(|w| {
                    let (a, b) = (phi(w[0]), phi(w[1]));
                    let (ha, hb) = (height(w[0]), height(w[1]));
                    // across it between the two points, going the short way round
                    let across = a * b < 0.0
                        && (a - b).abs() < PI
                        && (low..=high).contains(&(ha + (hb - ha) * a / (a - b)));
                    !(across || on(w[0]) || on(w[1]))
                })
            })
        })
    };
    let mut pairs: Vec<_> = places[0]
        .iter()
        .flat_map(|a| places[1].iter().map(move |b| (a, b)))
        .collect();
    pairs.sort_by(|p, q| {
        let gap = |&(a, b): &(&Place, &Place)| (height(a.1) - height(b.1)).abs();
        gap(p).total_cmp(&gap(q))
    });
    let (a, b) = pairs
        .into_iter()
        .find(|&(a, b)| clear(height(a.1), height(b.1)))?;
    Some(
        [a, b]
            .into_iter()
            .filter_map(|&(segment, p)| Some((segment?, p)))
            .collect(),
    )
}

/// Cuts the arc of circle `segment` in two at the vertex `vertex`: the segment is the piece up to it and a new one the rest, and
/// every loop that runs along the arc (both faces beside it) runs along the two pieces, whichever way it goes.
fn cut_arc(
    segment: u32,
    vertex: u32,
    buffer: &mut Vec<(u32, bool)>,
    raw: &mut [RawLoop],
    segments: &mut Segments,
) {
    let [x, y] = segments.ends[segment as usize];
    segments.ends[segment as usize] = [x, vertex];
    let rest = segments.push([vertex, y], segments.curve[segment as usize]);
    let mut cut = Vec::with_capacity(buffer.len() + 2);
    for l in raw.iter_mut() {
        let from = cut.len();
        for &(s, forward) in &buffer[l.first..l.first + l.len] {
            match (s == segment, forward) {
                (false, _) => cut.push((s, forward)),
                (true, true) => cut.extend([(segment, true), (rest, true)]),
                (true, false) => cut.extend([(rest, false), (segment, false)]),
            }
        }
        (l.first, l.len) = (from, cut.len() - from);
    }
    *buffer = cut;
}

/// How near an azimuth a vertex is on the half plane where the circles start, for the meshers that are told no reach
/// (OpenCASCADE gives no triangles to a cone whose seam leans by 1.5e-7 radians, at the deflection of the fidelity check,
/// and gives them to one that leans by 3e-8): radians. Azimuths of vertices that were turned to are zero to the last digits.
const EXACT_AZIMUTH: f64 = 1e-9;

/// Does the loop have a vertex exactly on the half plane of the axis at `azimuth`?
fn exactly_on(vertices: &[(f64, f64)], azimuth: f64) -> bool {
    vertices.iter().any(|&(at, _)| {
        let apart = (at - azimuth).rem_euclid(std::f64::consts::TAU);
        apart.min(std::f64::consts::TAU - apart) <= EXACT_AZIMUTH
    })
}

/// For every line with a cone, whose faces have their loops from vertices within `reach` of where the circles start, but
/// not all of them on it (the seam of such a face leans by what the vertex is off, a hair that is a defect of the file for
/// a mesher that wants the two ends of a seam at one azimuth: a cylinder or a torus is meshed whatever it leans by, a cone is
/// not): the region of the first face, the direction of the axis and the azimuth that every loop of every face of the line
/// has a vertex at, the nearest to where the circles start, when there is one (the faces that cannot all have one are left
/// as they are: turning for one would lean the seam of another), and none for a line that a hole is cut across
/// (`Attempt::Turn` decides where its circles start).
fn exact_turns(
    seams: &[Seam],
    holes: &[([f64; 3], f64, f64)],
    reach: f64,
) -> Vec<(u32, [f64; 3], f64)> {
    use std::f64::consts::{PI, TAU};
    let exact = |s: &Seam, at: f64| s.loops.iter().all(|l| exactly_on(l, at));
    let mut done = vec![false; seams.len()];
    let mut turns = Vec::new();
    for (k, first) in seams.iter().enumerate() {
        if done[k] {
            continue;
        }
        let line: Vec<&Seam> = seams
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                parallel(s.axis, first.axis)
                    && norm(cross(sub(s.origin, first.origin), first.axis)) <= reach
            })
            .map(|(j, s)| {
                done[j] = true;
                s
            })
            .collect();
        if line.iter().all(|s| exact(s, 0.0))
            || !line.iter().any(|s| s.cone)
            || holes.iter().any(|h| parallel(h.0, first.axis))
        {
            continue;
        }
        let from_zero = |at: f64| ((at + PI).rem_euclid(TAU) - PI).abs();
        let mut candidates: Vec<f64> = line
            .iter()
            .flat_map(|s| s.loops.iter().flatten().map(|&(at, _)| at))
            .collect();
        candidates.sort_by(|&x, &y| from_zero(x).total_cmp(&from_zero(y)));
        if let Some(&at) = candidates
            .iter()
            .find(|&&at| line.iter().all(|s| exact(s, at)))
        {
            turns.push((first.region, first.axis, at));
        }
    }
    turns
}

/// Builds the faces of a closed mesh from its planar regions.
pub(crate) fn build(mesh: &Mesh, topology: &Topology, regions: Regions) -> Result<Brep, String> {
    build_with(mesh, topology, regions, false, (false, false))
}

/// `plain`, the faces that [`build`] made of `regions`, made again with the surfaces that touch made to touch exactly
/// where the numbers of the mesh say where they touch (see `contact`), and kept unless that has more faces or raises the
/// uncertainty that the file declares (the largest distance of a vertex from its surfaces or its curves): the corners that
/// could not be put on the surfaces that they lie off by more than a few tolerances stay where the mesh has them, and a
/// surface or a ring that was made exact leaves them farther off. It is made once the faces that it is made of are chosen:
/// what fitting may add is judged by what the search without it declares, and a result that is more exact declares less.
pub(crate) fn made_exact(mesh: &Mesh, topology: &Topology, regions: Regions, plain: Brep) -> Brep {
    if !crate::contact::resolved(&regions) {
        return plain;
    }
    let noise = regions.noise;
    // With the cones fitted to the corners of their lines of contact, and where that has more faces or declares more,
    // without: what makes the surfaces touch is kept where fitting the corners as well is not. All of it with the
    // cylinders that touch made tangent together (`contact::make_cylinders_tangent`) first, and then as it was without:
    // the corner where two cylinders that are exactly tangent meet a flat face is on their line of contact, off a
    // third surface there by what the data disagree about, which has raised what the file declares and lost all of it.
    // The first of them also puts the corners that the data cannot tell from one on a line of contact onto it from across
    // the band of its double root (`Regions::bands`): the edges that end at such a corner follow it, and where that raises
    // what the file declares the same build goes without.
    for (together, with_corners, bands) in [
        (true, true, true),
        (true, true, false),
        (true, false, false),
        (false, true, false),
        (false, false, false),
    ] {
        let mut again = regions.clone();
        again.bands = bands;
        match build_with(mesh, topology, again, true, (with_corners, together)) {
            // (A twentieth is rounding, as for a surface that ends up farther from its corners than it was
            // (`contact::SLACK`): the same surfaces found at another tolerance differ by a hundredth, and making them
            // touch moves them by as much as a tolerance, so that the worst chord of the file, a maximum over thousands,
            // moves with the one it lies on (one chord of a small cylinder at the corner of three surfaces made a part
            // declare 2.8% more and lost all of it). So is what is under the rounding of the numbers of the mesh: a part
            // whose faces are all exact declares a picometre, no more.)
            Ok(exact)
                if exact.faces.len() <= plain.faces.len()
                    && declared(&exact)
                        <= (crate::contact::SLACK * declared(&plain)).max(noise) =>
            {
                return exact;
            }
            _ => {}
        }
    }
    plain
}

/// What a file made of `brep` declares, before the margin of the writer: the largest distance of a vertex from the
/// surfaces of its faces and from the curves of its edges.
pub(crate) fn declared(brep: &Brep) -> f64 {
    brep.deviation.max(crate::step::edge_mismatch(brep))
}

/// [`build`], with the surfaces that touch made to touch exactly or not.
fn build_with(
    mesh: &Mesh,
    topology: &Topology,
    mut regions: Regions,
    exact: bool,
    (with_corners, together): (bool, bool),
) -> Result<Brep, String> {
    let input = regions.clone();
    // The flat faces first: `tangent_cylinders` keeps two circles a hairline apart whatever has moved them.
    if exact {
        crate::contact::snap_sizes(&mut regions);
    }
    tangent_planes(topology, &mut regions, exact.then_some(mesh));
    tangent_cylinders(topology, &mut regions);
    if exact {
        if together {
            crate::contact::make_cylinders_tangent(mesh, topology, &mut regions);
        }
        crate::contact::make_tangent(mesh, topology, &mut regions, with_corners);
        crate::contact::snap_sizes(&mut regions);
    }
    let cx = Context {
        mesh,
        topology,
        positions: mesh.vertices.iter().map(|v| v.map(f64::from)).collect(),
        exact,
        bounds: None,
        exacted: Default::default(),
    };
    let start = Rounds {
        regions,
        turned: Vec::new(),
        aligned: Vec::new(),
        rounds: 0,
        peels: 0,
        chords_checked: false,
    };
    settle(&cx, &input, start, (with_corners, together), false)
}

/// Whether `surface` is a torus whose tube crosses its own axis within the width that a file can tell apart
/// (`chords::THIN_DEVIATIONS` of `floor`, what it declares, with the cap of the chords raised to it): its two sheets touch,
/// a sphere for all that the file says.
fn deep_spindle(surface: &Curved, floor: f64) -> bool {
    floor > 0.0
        && matches!(surface, Curved::Torus(t) if t.major < t.minor
            && t.major < chords::THIN_DEVIATIONS * floor)
}

/// The box of the mesh, with the rounding of its largest coordinate round it.
fn box_of(mesh: &Mesh) -> ([f64; 3], [f64; 3]) {
    let mut bounds = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for v in &mesh.vertices {
        for (i, &c) in v.iter().enumerate() {
            bounds.0[i] = bounds.0[i].min(f64::from(c));
            bounds.1[i] = bounds.1[i].max(f64::from(c));
        }
    }
    let slack = f64::from(f32::EPSILON)
        * bounds
            .0
            .iter()
            .chain(&bounds.1)
            .fold(0.0, |m: f64, c| m.max(c.abs()));
    (bounds.0.map(|c| c - slack), bounds.1.map(|c| c + slack))
}

/// Where the rounds of [`settle`] stand.
#[derive(Clone)]
struct Rounds {
    regions: Regions,
    /// The directions whose circles have been started somewhere else already.
    turned: Vec<[f64; 3]>,
    /// The lines whose circles have been started at a vertex of a loop of several edges.
    aligned: Vec<Curved>,
    rounds: usize,
    peels: usize,
    chords_checked: bool,
}

/// The rounds of [`build_with`] from `start`: the faces are built, and what they ask to give up goes back to triangles,
/// until they ask for nothing. `input` is what the build began with. `spare` is the rest of a file whose wide cap left
/// curved faces too thin for what the file declares (see below): there a face is judged by its own deviation, and
/// nothing is built with the cap that it had.
fn settle(
    cx: &Context,
    input: &Regions,
    start: Rounds,
    (with_corners, together): (bool, bool),
    spare: bool,
) -> Result<Brep, String> {
    let (mesh, topology, exact) = (cx.mesh, cx.topology, cx.exact);
    let Rounds {
        mut regions,
        mut turned,
        mut aligned,
        mut rounds,
        mut peels,
        mut chords_checked,
    } = start;
    // The file built with the narrow cap of the chords, all of it, when its faces ask for that (see below).
    let mut narrow: Option<Brep> = None;
    // The rounds as they stood when curved faces went back for being thin that were wide for their own deviation.
    let mut fork: Option<Rounds> = None;
    // The lines whose faces may have a vertex made on an arc of circle for their seam (`seam_cuts`, after a turn that did not clear them).
    let mut split: Vec<Curved> = Vec::new();
    while rounds < MAX_ROUNDS {
        match attempt(cx, &regions, &split)? {
            Attempt::Done(brep, off_by, crossing) => {
                // The curved faces that move the volume of the part by more than they may go back to
                // triangles, those that move it the most first, and the faces are built again.
                let volumes = brep.chord_volumes(mesh);
                let too_much = chords_over_budget(&volumes, regions.chord_budget);
                if chords_checked || too_much.is_empty() {
                    // The wide cap of the chords raises the deviation of the file: where that leaves a curved face
                    // thinner than the file can tell, those faces go back to triangles (the others keep the wide
                    // cap) and the file is also built with the cap that it had, all of it. The first is kept when it
                    // has fewer faces (a few thin strips cost less than the fillets that the narrow cap gives up, and
                    // the other way round for a part of fragments) and does not declare more than the second does or
                    // a share of the size of the part, `chord_base`: what a file declares is the budget of fitting,
                    // and the faces that a larger budget lets through go back in their turn, at a cost in faces.
                    // Faces are counted as they would be without the units that faces kept part of (`Brep::units_saved`):
                    // a face that keeps part of its units is no whole face, and the cap is not to change for that.
                    // Going back takes regions away, so it ends.
                    let (widths, pinched) = if regions.wide_chords {
                        (
                            curved_widths(cx, &regions),
                            pinched(
                                cx,
                                &regions,
                                crate::step::UNCERTAINTY_MARGIN * brep.deviation,
                            ),
                        )
                    } else {
                        (Vec::new(), Vec::new())
                    };
                    // Thin is a matter of the deviation of the face: it is the deviation of the file that a curved face
                    // is too thin for, which a face that is off by less is not (what keeps the file at what it was is
                    // the second build of a file, which is held to what the first declares).
                    let file_thin = chords::THIN_DEVIATIONS * brep.deviation;
                    // The builds that look for fewer faces than the rounds leave (below) are made where the faces are made
                    // exact, which is where the faces of the file are built that are kept (the other builds of the file are
                    // what those are judged against), and where the faces are counted as they are (not by patches: `--nurbs`).
                    let searches = exact && !regions.patch_faces;
                    let thin_for = |limit: &dyn Fn(usize) -> f64| -> Vec<bool> {
                        widths
                            .iter()
                            .zip(&pinched)
                            .enumerate()
                            .map(|(k, (&w, &p))| p || w < limit(k))
                            .collect()
                    };
                    let thin_alone = thin_for(&|k| {
                        chords::THIN_DEVIATIONS
                            * off_by[k]
                                .max(regions.boundary_tolerance)
                                .min(brep.deviation)
                    });
                    let too_thin = if spare {
                        thin_alone.clone()
                    } else {
                        thin_for(&|_| file_thin)
                    };
                    if too_thin.contains(&true) {
                        if !spare {
                            // Those that are thin for the file only go back in the file kept as it stands (the rest of it
                            // is built with the regions as they are, and so is `fork`, with those kept).
                            if searches && fork.is_none() && thin_alone != too_thin {
                                let mut spared = regions.clone();
                                let mut bad = vec![false; regions.count()];
                                bad[regions.planes.len()..].copy_from_slice(&thin_alone);
                                spared.demote(&bad);
                                fork = Some(Rounds {
                                    regions: spared,
                                    turned: turned.clone(),
                                    aligned: aligned.clone(),
                                    rounds,
                                    peels,
                                    chords_checked: false,
                                });
                            }
                            if narrow.is_none() {
                                let mut again = input.clone();
                                again.wide_chords = false;
                                let flags = (with_corners, together);
                                // A build of these faces that went before kept a second narrow build (below): this one
                                // begins with the cap that it was built with, which is what the first narrow build declares
                                // as well, to within what the numbers of another build change.
                                let found =
                                    f64::from_bits(input.floor_found.load(Ordering::Relaxed));
                                if searches && found > 0.0 {
                                    let mut raised = again.clone();
                                    raised.chord_floor = found;
                                    narrow = build_with(mesh, topology, raised, exact, flags)
                                        .ok()
                                        .filter(|n| declared(n) <= 1.01 * found);
                                }
                                if narrow.is_none() {
                                    narrow =
                                        build_with(mesh, topology, again.clone(), exact, flags)
                                            .ok();
                                    // The file declares what the first narrow build is off by in its worst place, and that is
                                    // what every chord may be off by without raising it: a second narrow build with that cap
                                    // keeps what the narrow cap alone gave up, and is kept when it has fewer faces and
                                    // declares no more (a hundredth is rounding).
                                    let floor = narrow.as_ref().map_or(0.0, declared);
                                    if searches
                                        && floor
                                            > chords::CHORD_CAP_OVER_BOUNDARY
                                                * again.boundary_tolerance.min(again.budget)
                                    {
                                        again.chord_floor = floor;
                                        if let Ok(second) =
                                            build_with(mesh, topology, again, exact, flags)
                                            && let Some(first) = &narrow
                                            && second.faces.len() + second.units_saved
                                                < first.faces.len() + first.units_saved
                                            && declared(&second) <= 1.01 * floor
                                        {
                                            narrow = Some(second);
                                            input
                                                .floor_found
                                                .store(floor.to_bits(), Ordering::Relaxed);
                                        }
                                    }
                                }
                            }
                        }
                        let mut bad = vec![false; regions.count()];
                        bad[regions.planes.len()..].copy_from_slice(&too_thin);
                        regions.demote(&bad);
                        chords_checked = false;
                        continue;
                    }
                    if let Some(n) = narrow.filter(|n| {
                        n.faces.len() + n.units_saved <= brep.faces.len() + brep.units_saved
                            || declared(&brep) > declared(n).max(regions.chord_base)
                    }) {
                        return Ok(n);
                    }
                    if let Some(fork) = fork {
                        // The file keeps the wide cap, with faces sent back that were thin only for the deviation of the
                        // file: the rounds go on from where those went back, with every face judged by its own deviation,
                        // and it is kept when it has fewer faces and declares no more than the first (a hundredth is
                        // rounding, as in `made_exact`). It is only made with `searches`: where the faces are counted by
                        // patches (`--nurbs`) a patch of loose triangles is one face, and the faces that this gives back are not.
                        let guarded = Context {
                            positions: cx.positions.clone(),
                            bounds: Some(box_of(mesh)),
                            exacted: std::cell::Cell::new(cx.exacted.get()),
                            ..*cx
                        };
                        if let Ok(own) =
                            settle(&guarded, input, fork, (with_corners, together), true)
                            && own.faces.len() + own.units_saved
                                < brep.faces.len() + brep.units_saved
                            && declared(&own) <= (1.01 * declared(&brep)).max(regions.noise)
                        {
                            return Ok(own);
                        }
                    }
                    // A flat face whose loop has curves that cross is no outline (a curve that bows out across a line
                    // beside it): its triangles go back, now that the budget of the chords and the thin faces have turned
                    // curves into chords where they were to, and many a loop is clear. That build is kept only where the
                    // file declares no more than with the face (the chords that the curved faces beside it are left with
                    // can be off their surfaces by more than the arch, which is on them) and has no more faces than the
                    // triangles add (rounds that run out give all of them).
                    if !crossing.is_empty() {
                        let mut bad = vec![false; regions.count()];
                        let mut added = 0;
                        for &(r, triangles) in &crossing {
                            bad[r as usize] = true;
                            added += triangles - 1;
                        }
                        let mut again = regions.clone();
                        again.demote(&bad);
                        let start = Rounds {
                            regions: again,
                            turned: turned.clone(),
                            aligned: aligned.clone(),
                            rounds: rounds + 1,
                            peels,
                            chords_checked: false,
                        };
                        if let Ok(own) = settle(cx, input, start, (with_corners, together), spare)
                            && own.faces.len() + own.units_saved
                                <= brep.faces.len() + brep.units_saved + added
                            && declared(&own) <= (1.01 * declared(&brep)).max(regions.noise)
                        {
                            return Ok(own);
                        }
                    }
                    return Ok(*brep);
                }
                let mut bad = vec![false; regions.count()];
                for k in too_much {
                    bad[regions.planes.len() + k] = true;
                }
                regions.demote(&bad);
                chords_checked = true;
                rounds += 1;
            }
            Attempt::Demote(bad, units, touched, rest) => {
                regions.demote(&bad);
                regions.demote_units(&units);
                regions.held.resize(regions.count(), false);
                for r in touched {
                    regions.held[r as usize] = true;
                }
                if !units.is_empty() {
                    regions.held_to = regions.held_to.min(rest);
                }
                if bad.contains(&true) || units.is_empty() {
                    rounds += 1;
                }
                if !units.is_empty() {
                    peels += 1;
                    // The units that go back are followed to the end in one round (`cascade`), so what is left for the
                    // next ones is what the corners that were put on the surfaces moved: a face that still has chords
                    // off after as many rounds as the build allows goes back whole, as it did.
                    regions.chord_units &= peels < MAX_ROUNDS;
                }
            }
            Attempt::Align(requests) => {
                let mut bad = vec![false; regions.count()];
                for (region, axis, angle) in requests {
                    let own = regions.curved(region).clone();
                    let limit = 8.0 * regions.tolerance;
                    let on_line =
                        |a: &Curved| parallel(a.axis(), axis) && same_line(a, &own, limit);
                    if aligned.iter().any(on_line) {
                        // Turning did not clear it: in the next round the loops that have no vertex on the line get one
                        // (`seam_cuts`), and the face goes back where that is no help.
                        if !split.iter().any(on_line) {
                            split.push(own);
                            continue;
                        }
                        bad[region as usize] = true;
                        // The loops of the faces beside it change with it, and the line may be turned again.
                        aligned.retain(|a| !on_line(a));
                        continue;
                    }
                    for surface in &mut regions.curved {
                        if parallel(surface.axis(), axis) && same_line(surface, &own, limit) {
                            surface.turn_reference(axis, angle);
                        }
                    }
                    aligned.push(own);
                }
                if bad.iter().any(|&b| b) {
                    regions.demote(&bad);
                    rounds += 1;
                }
            }
            Attempt::Exact(requests) => {
                for (region, axis, angle) in requests {
                    let own = regions.curved(region).clone();
                    let limit = 8.0 * regions.tolerance;
                    for surface in &mut regions.curved {
                        if parallel(surface.axis(), axis) && same_line(surface, &own, limit) {
                            surface.turn_reference(axis, angle);
                        }
                    }
                }
                cx.exacted.set(cx.exacted.get() + 1);
            }
            Attempt::Turn { crossing, holes } => {
                let mut bad = vec![false; regions.count()];
                let mut axes: Vec<[f64; 3]> = Vec::new();
                for &(region, axis) in &crossing {
                    if turned.iter().any(|&t| parallel(t, axis)) {
                        bad[region as usize] = true; // turning did not clear it
                    } else if !axes.iter().any(|&a| parallel(a, axis)) {
                        axes.push(axis);
                    }
                }
                for axis in axes {
                    let spans: Vec<(f64, f64)> = holes
                        .iter()
                        .filter(|h| parallel(h.0, axis))
                        .map(|h| (h.1, h.2))
                        .collect();
                    if let Some(angle) = free_azimuth(&spans) {
                        for surface in &mut regions.curved {
                            if parallel(surface.axis(), axis) {
                                surface.turn_reference(axis, angle);
                            }
                        }
                        turned.push(axis);
                    } else {
                        for &(region, a) in &crossing {
                            bad[region as usize] |= parallel(a, axis);
                        }
                    }
                }
                if bad.iter().any(|&b| b) {
                    regions.demote(&bad);
                    rounds += 1;
                }
            }
        }
    }
    regions = Regions::none(mesh.triangles.len());
    match attempt(cx, &regions, &[])? {
        Attempt::Done(brep, ..) => Ok(*brep),
        _ => Err("the faces of the model could not be built".into()),
    }
}

/// A facet that is a chord of its surface lies inside it by a parabola across its width: its middle is
/// the most of it, and its mean is two thirds of that; the middle of a triangle of a strip of facets is
/// at a third of the width, eight ninths of the most. Of the cylinders, cones and tori of sixteen parts it
/// is the volume that OpenCASCADE finds to a few per cent; of three free-form walls, a fifth too much.
const CHORD_MEAN: f64 = 0.75;

impl Brep {
    /// The volume that every curved surface of the faces adds to the part (and takes away, where the
    /// material is outside it: a hole, an inside fillet) beyond the facets of `mesh` they were found
    /// on, by surface (as numbered in [`Brep::curved`]): a recognised face is the exact surface and the
    /// mesh is flat facets inscribed in it, so the file is not the volume of the mesh by what lies
    /// between them. Estimated from how far the middle of every triangle of a curved face is from its
    /// surface.
    pub(crate) fn chord_volumes(&self, mesh: &Mesh) -> Vec<f64> {
        let mut volumes = vec![0.0; self.curved.len()];
        for (t, corners) in mesh.triangles.iter().enumerate() {
            let Surface::Curved(k) = self.faces[self.triangle_face[t] as usize].surface else {
                continue;
            };
            let surface = &self.curved[k as usize];
            let [a, b, c] = corners.map(|v| mesh.vertices[v as usize].map(f64::from));
            let middle = std::array::from_fn(|i| (a[i] + b[i] + c[i]) / 3.0);
            let area = norm(cross(sub(b, a), sub(c, a))) / 2.0;
            let sign = if surface.concave() { -1.0 } else { 1.0 };
            volumes[k as usize] -= CHORD_MEAN * sign * surface.distance(middle) * area;
        }
        volumes
    }
}

/// Two edges of a run go on from one another where they turn by no more than this cosine (fifteen degrees). A mesh of
/// a smooth curve turns by what its angular deflection says between two edges (a tenth of a radian, six degrees, is
/// the usual setting, and an edge may turn by up to twice that); the chains of the truth bench turn by
/// 10 degrees at most where they are smooth, and by 15 or more where the part has a corner, so that a joint above it ends
/// the run.
const SMOOTH_COSINE: f64 = 0.9659;
/// A curve through the corners of a smooth run is no longer than its chords by more than this share: a cubic through
/// corners that turn by fifteen degrees is under half a per cent longer, and one that is ten times that has gone where
/// the mesh does not (two chords between two surfaces that nearly touch, and a curve six times as long).
const SMOOTH_LENGTH: f64 = 1.05;
/// How many pieces a curve is cut in to measure its length.
const SAMPLES: usize = 64;

/// Do two edges that leave a corner, in the unit directions `a` and `b`, go on from one another within [`SMOOTH_COSINE`]?
fn goes_on(a: [f64; 3], b: [f64; 3]) -> bool {
    dot(a, b) <= -SMOOTH_COSINE
}

/// Is `curve` no longer than the chords of `points` by more than [`SMOOTH_LENGTH`]?
fn is_no_longer(curve: &BSpline, points: &[[f64; 3]]) -> bool {
    let arc: f64 = (0..SAMPLES)
        .map(|k| {
            let (a, b) = (k as f64 / SAMPLES as f64, (k + 1) as f64 / SAMPLES as f64);
            norm(sub(curve.point(b), curve.point(a)))
        })
        .sum();
    let chords: f64 = points.windows(2).map(|w| norm(sub(w[1], w[0]))).sum();
    arc <= SMOOTH_LENGTH * chords
}

/// Does `curve` pass within `limit` of every one of `points`, in the order that they come?
fn passes_in_order(curve: &BSpline, points: &[[f64; 3]], limit: f64) -> bool {
    let mut at = 0.0f64;
    points.iter().all(|&p| {
        let (t, q) = curve.closest(p);
        let ok = t >= at && norm(sub(q, p)) <= limit;
        at = t;
        ok
    })
}

/// A run of chords that one spline takes the place of: its edges (each with whether the run goes along it from its first
/// vertex to its second), its vertices, the spline and how far it is from the two surfaces.
struct Smoothed {
    run: Vec<(usize, bool)>,
    vertices: Vec<u32>,
    faces: [u32; 2],
    curve: BSpline,
    worst: f64,
}

impl Brep {
    /// Every run of chords between the same two faces (or of the short conics that took their place where a plane cuts
    /// a cone) that is smooth (the joints between them turn by [`SMOOTH_COSINE`] or less and belong to no other edge)
    /// becomes one B-spline edge, if the spline lies no farther from both surfaces than the file declares already, goes
    /// where the chords go and leaves the outlines of the two faces (of at most [`MAX_TOUCH_NODES`] points) clear of
    /// themselves. The faces are the
    /// same; the run has fewer vertices and edges. A run that does not pass stays as it is. It is made once the faces
    /// are chosen, since the uncertainty that it lowers is what chooses them. A B-spline that no run takes (the curve
    /// where two surfaces cross, made through the corners at once) is kept, but its ends turn to the edges that go on
    /// from them, as those of the new ones do.
    pub(crate) fn smooth_chords(&mut self) {
        self.smooth_chords_within(MAX_TOUCH_NODES);
    }

    /// [`Brep::smooth_chords`] for outlines of at most `max_nodes` points (the longer ones cannot be judged: their
    /// chords stay).
    pub(crate) fn smooth_chords_within(&mut self, max_nodes: usize) {
        let tolerance = self.tolerance;
        let (vertices, count) = (self.points.len(), self.edges.len());
        // The two faces of every edge, the faces whose seam runs along an edge twice, and the faces too small to
        // be a surface (a facet of a fillet, a triangle): their chords are the edge.
        let mut faces_of = vec![[NONE; 2]; count];
        let mut seam = vec![false; self.faces.len()];
        for (f, face) in self.faces.iter().enumerate() {
            for o in self.loops_of(face).iter().flat_map(|l| self.edges_of(l)) {
                let slot = &mut faces_of[o.edge as usize];
                if slot[0] == NONE {
                    slot[0] = f as u32;
                } else if slot[0] == f as u32 || slot[1] != NONE {
                    seam[f] = true;
                } else {
                    slot[1] = f as u32;
                }
            }
        }
        let mut triangles = vec![0u32; self.faces.len()];
        for &f in &self.triangle_face {
            triangles[f as usize] += 1;
        }
        let plane = |f: u32| Plane {
            normal: self.faces[f as usize].normal,
            offset: self.faces[f as usize].offset,
        };
        let usable = |f: u32| {
            let face = &self.faces[f as usize];
            face.merged
                && !seam[f as usize]
                && match face.surface {
                    Surface::Plane => triangles[f as usize] > MAX_FACET_TRIANGLES,
                    Surface::Curved(k) => self.curved[k as usize].kind() != Kind::Extrusion,
                    Surface::Nurbs(_) => false,
                }
        };
        let curved_face = |f: u32| matches!(self.faces[f as usize].surface, Surface::Curved(_));
        let candidate = |e: usize| {
            let [a, b] = faces_of[e];
            matches!(self.curves[e], Curve::Line | Curve::Spline(_))
                && self.edges[e][0] != self.edges[e][1]
                && a != NONE
                && b != NONE
                && usable(a)
                && usable(b)
                && (curved_face(a) || curved_face(b))
        };
        let mut incident: Vec<Vec<u32>> = vec![Vec::new(); vertices];
        for (e, ends) in self.edges.iter().enumerate() {
            for &v in ends {
                incident[v as usize].push(e as u32);
            }
        }
        // The unit direction in which edge `e` leaves its end `v`.
        let leaving = |e: usize, v: u32| -> Option<[f64; 3]> {
            let [a, b] = self.edges[e];
            let unit = |d: [f64; 3]| (norm(d) > 0.0).then(|| d.map(|x| x / norm(d)));
            let forward = |d: [f64; 3]| if a == v { unit(d) } else { unit(d.map(|x| -x)) };
            match self.curves[e] {
                _ if a == b => None,
                Curve::Line => unit(sub(
                    self.points[(if a == v { b } else { a }) as usize],
                    self.points[v as usize],
                )),
                Curve::Spline(i) => {
                    let curve = &self.splines[i as usize];
                    forward(curve.tangent(if a == v { 0.0 } else { 1.0 }))
                }
                Curve::Circle { centre, axis, .. } => {
                    forward(cross(axis, sub(self.points[v as usize], centre)))
                }
            }
        };
        // The edge that goes on from `e` through its end `v`: the only other edge at `v`, between the same two faces,
        // turning smoothly.
        let beyond = |v: u32, e: usize| -> Option<usize> {
            let [x, y] = incident[v as usize][..] else {
                return None;
            };
            let n = if x as usize == e { y } else { x } as usize;
            (n != e
                && faces_of[n] == faces_of[e]
                && candidate(n)
                && goes_on(leaving(e, v)?, leaving(n, v)?))
            .then_some(n)
        };
        // How far the middle of an edge is from the surfaces of its two faces.
        let off = |e: usize| -> f64 {
            let middle = self.edge_points(e, 2)[1];
            faces_of[e]
                .iter()
                .filter(|&&f| f != NONE)
                .map(|&f| match self.faces[f as usize].surface {
                    Surface::Curved(k) => self.curved[k as usize].distance(middle).abs(),
                    _ => plane(f).distance(middle).abs(),
                })
                .fold(0.0, f64::max)
        };
        // The smallest deviation that the uncertainty a file declares can tell from none.
        let floor = crate::step::MIN_UNCERTAINTY / crate::step::UNCERTAINTY_MARGIN;
        // Where an edge goes on from an end of a curve within a couple of degrees (`TANGENT_COSINE`), the curve leaves
        // that end the way the edge arrives, as a CAD kernel takes the two for a chain of tangent edges: the direction
        // for each end of `curve`, given the vertex it starts at and the one it ends at, each with its own edge there.
        let aim_of = |curve: &BSpline, ends: [(u32, usize); 2]| -> [Option<[f64; 3]>; 2] {
            let into = [curve.tangent(0.0), curve.tangent(1.0).map(|x| -x)];
            [0, 1].map(|k| {
                let (v, own) = ends[k];
                let into = into[k].map(|x| x / norm(into[k]));
                incident[v as usize]
                    .iter()
                    .map(|&e| e as usize)
                    .filter(|&e| e != own)
                    .filter_map(|e| leaving(e, v))
                    .map(|d| (dot(d, into), d))
                    .filter(|&(c, _)| c <= -TANGENT_COSINE)
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, d)| d)
            })
        };
        let mut taken = vec![false; count];
        let mut smoothed: Vec<Smoothed> = Vec::new();
        for first in 0..count {
            if taken[first] || !candidate(first) {
                continue;
            }
            taken[first] = true;
            let [from, to] = self.edges[first];
            let mut run = vec![(first, true)];
            let (mut v, mut e) = (to, first);
            while let Some(n) = beyond(v, e).filter(|&n| !taken[n]) {
                taken[n] = true;
                let [a, b] = self.edges[n];
                run.push((n, a == v));
                (v, e) = (if a == v { b } else { a }, n);
            }
            let mut behind = Vec::new();
            let (mut v, mut e) = (from, first);
            while let Some(n) = beyond(v, e).filter(|&n| !taken[n]) {
                taken[n] = true;
                let [a, b] = self.edges[n];
                behind.push((n, b == v));
                (v, e) = (if a == v { b } else { a }, n);
            }
            behind.reverse();
            behind.extend(run);
            let run = behind;
            let mut ends: Vec<u32> = Vec::with_capacity(run.len() + 1);
            for &(e, along) in &run {
                let [a, b] = self.edges[e];
                if ends.is_empty() {
                    ends.push(if along { a } else { b });
                }
                ends.push(if along { b } else { a });
            }
            if run.len() < 2 || ends[0] == ends[ends.len() - 1] {
                continue;
            }
            let faces = faces_of[run[0].0];
            let planes: Vec<Plane> = faces
                .iter()
                .filter(|&&f| !curved_face(f))
                .map(|&f| plane(f))
                .collect();
            let surfaces: Vec<&Curved> = faces
                .iter()
                .filter_map(|&f| match self.faces[f as usize].surface {
                    Surface::Curved(k) => Some(&self.curved[k as usize]),
                    _ => None,
                })
                .collect();
            let (mut next_plane, mut next_surface) = (planes.iter(), surfaces.iter());
            let sides: [Side; 2] = faces.map(|f| {
                if curved_face(f) {
                    Side::Curved(next_surface.next().expect("a curved face has its surface"))
                } else {
                    Side::Plane(next_plane.next().expect("a flat face has its plane"))
                }
            });
            let points: Vec<[f64; 3]> = ends.iter().map(|&v| self.points[v as usize]).collect();
            // The curve is made as near the surfaces as the chords of the run and its corners are, or as the file can tell.
            let limit = run
                .iter()
                .map(|&(e, _)| off(e))
                .chain(
                    points
                        .iter()
                        .flat_map(|&p| sides.iter().map(move |s| s.distance(p).abs())),
                )
                .fold(floor, f64::max);
            let mut through = points.clone();
            for _ in 0..MIDPOINT_ROUNDS {
                if through.len() >= spline::MIN_POINTS {
                    break;
                }
                through = with_midpoints(&through, &planes, &surfaces, tolerance);
            }
            if through.len() < spline::MIN_POINTS {
                continue;
            }
            // (a curve is thinned to a quarter of the tolerance it is given, here four times the limit)
            let Some((mut curve, mut worst)) =
                crossing_curve(through, (&planes, &surfaces), &sides, (4.0 * limit, limit))
            else {
                continue;
            };
            let aim = aim_of(
                &curve,
                [
                    (ends[0], run[0].0),
                    (ends[ends.len() - 1], run[run.len() - 1].0),
                ],
            );
            if aim.iter().any(Option::is_some) {
                curve.set_ends(points[0], points[points.len() - 1], aim);
                worst = self.off_faces(&curve, faces);
            }
            // It raises no more than what the file declares, passes by every corner it replaces and goes through them
            // in order.
            let in_order = is_no_longer(&curve, &points) && passes_in_order(&curve, &points, limit);
            if worst <= self.deviation.max(floor) && in_order {
                smoothed.push(Smoothed {
                    run,
                    vertices: ends,
                    faces,
                    curve,
                    worst,
                });
            }
        }
        // A curve that is an edge already (where two surfaces cross, made through the corners of the mesh) and no run
        // takes is not made again, but it leaves its ends the way the edges that go on from them arrive.
        let mut in_run = vec![false; count];
        for s in &smoothed {
            for &(e, _) in &s.run {
                in_run[e] = true;
            }
        }
        for e in (0..count).filter(|&e| !in_run[e]) {
            let (Curve::Spline(i), [a, b], faces) = (self.curves[e], self.edges[e], faces_of[e])
            else {
                continue;
            };
            let free_form = |f: u32| matches!(self.faces[f as usize].surface, Surface::Nurbs(_));
            if a == b || faces.contains(&NONE) || faces.iter().any(|&f| free_form(f)) {
                continue;
            }
            let mut curve = self.splines[i as usize].clone();
            let aim = aim_of(&curve, [(a, e), (b, e)]);
            if aim.iter().all(Option::is_none) {
                continue;
            }
            let (first, last) = (curve.points[0], curve.points[curve.points.len() - 1]);
            curve.set_ends(first, last, aim);
            let worst = self.off_faces(&curve, faces);
            if worst <= self.deviation.max(floor) {
                smoothed.push(Smoothed {
                    run: vec![(e, true)],
                    vertices: vec![a, b],
                    faces,
                    curve,
                    worst,
                });
            }
        }
        // A face whose outline touches itself with the curves in place (a thin face, a curve that bows across the
        // edge beside it) keeps its chords: the wire would cross itself for OpenCASCADE.
        let mut run_of: Vec<Option<(usize, bool)>> = vec![None; count];
        loop {
            if smoothed.is_empty() {
                return;
            }
            run_of.fill(None);
            for (r, s) in smoothed.iter().enumerate() {
                for &(e, along) in &s.run {
                    run_of[e] = Some((r, along));
                }
            }
            let mut touching = vec![false; self.faces.len()];
            for s in &smoothed {
                for f in faces_of[s.run[0].0] {
                    if !touching[f as usize] {
                        touching[f as usize] = self.outline_touches_itself(
                            f as usize,
                            &run_of,
                            &smoothed,
                            (tolerance, max_nodes),
                        );
                    }
                }
            }
            let before = smoothed.len();
            smoothed.retain(|s| faces_of[s.run[0].0].iter().all(|&f| !touching[f as usize]));
            if smoothed.len() == before {
                break;
            }
        }
        // Two new curves that go on from one another at a corner within a couple of degrees go on exactly: both leave it
        // along the mean of the two directions, if that keeps them as near the surfaces as before.
        let mut at: Vec<(u32, usize, usize)> = Vec::new();
        for (r, s) in smoothed.iter().enumerate() {
            at.extend([
                (s.vertices[0], r, 0),
                (s.vertices[s.vertices.len() - 1], r, 1),
            ]);
        }
        at.sort_unstable();
        let into = |s: &Smoothed, k: usize| {
            let t = if k == 0 {
                s.curve.tangent(0.0)
            } else {
                s.curve.tangent(1.0).map(|x| -x)
            };
            t.map(|x| x / norm(t))
        };
        for (i, &(v, r0, k0)) in at.iter().enumerate() {
            let Some(&(w, r1, k1)) = at.get(i + 1) else {
                break;
            };
            let alone = i == 0 || at[i - 1].0 != v;
            let pair = alone && w == v && at.get(i + 2).is_none_or(|e| e.0 != v);
            if !pair || r0 == r1 {
                continue;
            }
            let (d0, d1) = (into(&smoothed[r0], k0), into(&smoothed[r1], k1));
            if dot(d0, d1) > -TANGENT_COSINE {
                continue;
            }
            let mean = sub(d0, d1);
            let mean = mean.map(|x| x / norm(mean));
            let aligned = [(r0, k0, mean), (r1, k1, mean.map(|x| -x))].map(|(r, k, d)| {
                let mut curve = smoothed[r].curve.clone();
                let (first, last) = (curve.points[0], curve.points[curve.points.len() - 1]);
                curve.set_ends(
                    first,
                    last,
                    if k == 0 {
                        [Some(d), None]
                    } else {
                        [None, Some(d)]
                    },
                );
                let worst = self.off_faces(&curve, smoothed[r].faces);
                (r, curve, worst)
            });
            if aligned.iter().all(|a| a.2 <= self.deviation.max(floor)) {
                for (r, curve, worst) in aligned {
                    (smoothed[r].curve, smoothed[r].worst) = (curve, worst);
                }
            }
        }
        // What is left of the chords sets what the file declares with the new curves and the corners.
        run_of.fill(None);
        let mut gone = vec![false; vertices];
        for (r, s) in smoothed.iter().enumerate() {
            for &(e, along) in &s.run {
                run_of[e] = Some((r, along));
            }
            for &v in &s.vertices[1..s.vertices.len() - 1] {
                gone[v as usize] = true;
            }
        }
        let chords_left = (0..count)
            .filter(|&e| {
                run_of[e].is_none()
                    && matches!(self.curves[e], Curve::Line)
                    && faces_of[e].iter().any(|&f| f != NONE && curved_face(f))
            })
            .map(off)
            .fold(0.0, f64::max);
        let deviation = smoothed
            .iter()
            .map(|s| s.worst)
            .fold(self.exact_deviation.max(chords_left), f64::max);
        // The vertices and edges that stay, then the new edges; the faces' loops go along the new ones.
        let mut vertex_map = vec![NONE; vertices];
        let mut kept = 0u32;
        for v in 0..vertices {
            if !gone[v] {
                vertex_map[v] = kept;
                kept += 1;
            }
        }
        let mut edge_map = vec![NONE; count];
        let mut edges: Vec<[u32; 2]> = Vec::new();
        let mut curves: Vec<Curve> = Vec::new();
        for e in 0..count {
            if run_of[e].is_none() {
                edge_map[e] = edges.len() as u32;
                edges.push(self.edges[e].map(|v| vertex_map[v as usize]));
                curves.push(self.curves[e]);
            }
        }
        let new_edge = |r: usize| (edges.len() + r) as u32;
        let mut loops: Vec<Loop> = Vec::with_capacity(self.loops.len());
        let mut oriented: Vec<Oriented> = Vec::with_capacity(self.oriented.len());
        let mut first_loop = Vec::with_capacity(self.faces.len());
        for face in &self.faces {
            first_loop.push(loops.len() as u32);
            for l in self.loops_of(face) {
                let start = oriented.len();
                let mut done: Vec<usize> = Vec::new();
                for o in self.edges_of(l) {
                    match run_of[o.edge as usize] {
                        None => oriented.push(Oriented {
                            edge: edge_map[o.edge as usize],
                            forward: o.forward,
                        }),
                        Some((r, along)) if !done.contains(&r) => {
                            done.push(r);
                            oriented.push(Oriented {
                                edge: new_edge(r),
                                forward: o.forward == along,
                            });
                        }
                        Some(_) => {}
                    }
                }
                loops.push(Loop {
                    first: start as u32,
                    len: (oriented.len() - start) as u32,
                });
            }
        }
        for s in &smoothed {
            let (from, to) = (s.vertices[0], s.vertices[s.vertices.len() - 1]);
            edges.push([from, to].map(|v| vertex_map[v as usize]));
            curves.push(Curve::Spline(self.splines.len() as u32));
            self.splines.push(s.curve.clone());
        }
        for (face, first) in self.faces.iter_mut().zip(first_loop) {
            face.first_loop = first;
            face.origin = match vertex_map[face.origin as usize] {
                NONE => {
                    let o = oriented[loops[first as usize].first as usize];
                    edges[o.edge as usize][usize::from(!o.forward)]
                }
                v => v,
            };
        }
        let mut flags = gone.iter();
        self.points.retain(|_| flags.next().is_some_and(|&g| !g));
        let mut flags = gone.iter();
        self.moved.retain(|_| flags.next().is_some_and(|&g| !g));
        for n in &mut self.node_of {
            if *n != NONE {
                *n = vertex_map[*n as usize];
            }
        }
        (self.edges, self.curves) = (edges, curves);
        (self.loops, self.oriented) = (loops, oriented);
        // A file that had chords keeps the digits of one that has (`step/writer.rs`), whatever is left of them.
        let kept = if self.deviation > self.exact_deviation {
            deviation.max(self.exact_deviation.next_up())
        } else {
            deviation
        };
        self.deviation = kept.min(self.deviation);
    }

    /// How far `curve` is from the surfaces of the two `faces` it runs between.
    fn off_faces(&self, curve: &BSpline, faces: [u32; 2]) -> f64 {
        let planes = faces.map(|f| Plane {
            normal: self.faces[f as usize].normal,
            offset: self.faces[f as usize].offset,
        });
        let sides: [Side; 2] =
            std::array::from_fn(|i| match self.faces[faces[i] as usize].surface {
                Surface::Curved(k) => Side::Curved(&self.curved[k as usize]),
                _ => Side::Plane(&planes[i]),
            });
        off_curve(curve, &sides)
    }

    /// Does the outline of face `f` touch itself with the runs of `smoothed` (as `run_of` says which edge is part of
    /// which) in the place of their chords? Every edge is taken as the polyline of a few points of it.
    fn outline_touches_itself(
        &self,
        f: usize,
        run_of: &[Option<(usize, bool)>],
        smoothed: &[Smoothed],
        (tolerance, max_nodes): (f64, usize),
    ) -> bool {
        let face = &self.faces[f];
        for l in self.loops_of(face) {
            let mut nodes: Vec<[f64; 3]> = Vec::new();
            let mut ids: Vec<Option<u32>> = Vec::new();
            let mut done: Vec<usize> = Vec::new();
            for o in self.edges_of(l) {
                let (id, mut points) = match run_of[o.edge as usize] {
                    Some((r, along)) => {
                        if done.contains(&r) {
                            continue;
                        }
                        done.push(r);
                        let curve = &smoothed[r].curve;
                        let n = 2 * curve.points.len();
                        let points: Vec<[f64; 3]> =
                            (0..=n).map(|k| curve.point(k as f64 / n as f64)).collect();
                        let forward = o.forward == along;
                        (
                            (self.edges.len() + r) as u32,
                            if forward {
                                points
                            } else {
                                points.into_iter().rev().collect()
                            },
                        )
                    }
                    None => {
                        let e = o.edge as usize;
                        let n = match self.curves[e] {
                            Curve::Line => 1,
                            Curve::Spline(i) => 2 * self.splines[i as usize].points.len(),
                            Curve::Circle { .. } => 16,
                        };
                        let points = self.edge_points(e, n);
                        (
                            o.edge,
                            if o.forward {
                                points
                            } else {
                                points.into_iter().rev().collect()
                            },
                        )
                    }
                };
                points.pop();
                ids.extend(points.iter().map(|_| Some(id)));
                nodes.extend(points);
            }
            // (a loop too long for `loop_touches_itself` to judge is not judged clear)
            if nodes.len() > max_nodes || loop_touches_itself(&nodes, &ids, tolerance) {
                return true;
            }
        }
        false
    }
}

/// The triangles of `of` that `member` keeps and that are not in the largest of the pieces (joined by edges) that they
/// make up: the first of the largest if several are.
fn minor_pieces(topology: &Topology, of: &[u32], member: impl Fn(u32) -> bool) -> Vec<u32> {
    let mut seen = std::collections::HashSet::new();
    let mut pieces: Vec<Vec<u32>> = Vec::new();
    for &t0 in of.iter().filter(|&&t| member(t)) {
        if !seen.insert(t0) {
            continue;
        }
        let (mut piece, mut stack) = (vec![t0], vec![t0]);
        while let Some(t) = stack.pop() {
            for (e, _) in topology.sides[t as usize] {
                let [a, b] = topology.edge_triangles[e as usize];
                let other = if a == t { b } else { a };
                if member(other) && seen.insert(other) {
                    piece.push(other);
                    stack.push(other);
                }
            }
        }
        pieces.push(piece);
    }
    let largest = pieces.iter().enumerate().fold(0, |best, (k, p)| {
        if p.len() > pieces[best].len() {
            k
        } else {
            best
        }
    });
    pieces
        .into_iter()
        .enumerate()
        .filter(|&(k, _)| k != largest)
        .flat_map(|(_, p)| p)
        .collect()
}

/// The Euler number of the surface that the triangles of `of` that `member` keeps make up: corners and edges taken once,
/// minus the triangles (a disc is 1, a ring round a tube 0).
fn euler_number(mesh: &Mesh, topology: &Topology, of: &[u32], member: impl Fn(u32) -> bool) -> i64 {
    let inside: Vec<u32> = of.iter().copied().filter(|&t| member(t)).collect();
    let corners: std::collections::HashSet<u32> = inside
        .iter()
        .flat_map(|&t| mesh.triangles[t as usize])
        .collect();
    let (mut sides, mut border) = (0i64, 0i64);
    for &t in &inside {
        for (e, _) in topology.sides[t as usize] {
            let [a, b] = topology.edge_triangles[e as usize];
            sides += 1;
            border += i64::from(!member(if a == t { b } else { a }));
        }
    }
    corners.len() as i64 - (sides + border) / 2 + inside.len() as i64
}

/// The fewest triangles of `of` that `member` keeps, joined by edges, from one with an edge among the vertices `ends[0]`
/// to one with an edge among `ends[1]` (two corners: a strip that reaches an end by a corner leaves the surface pinched
/// there), that keeps to the angle round the surface (`angle` of a corner) of the triangle it starts from, within the
/// widest triangle: the strip that cuts a surface closed round between its two ends along a line of that angle, as
/// straight as the mesh allows, so that what is left of the face is not sheared (a strip that drifts round the tube by
/// a turn's share leaves a face whose outline OpenCASCADE tessellates only in part). Of the strips that start from
/// each triangle at the first end, the one that drifts the least, then the shortest. None when none reaches the other end.
fn cut_between(
    mesh: &Mesh,
    topology: &Topology,
    of: &[u32],
    member: impl Fn(u32) -> bool,
    ends: [&std::collections::HashSet<u32>; 2],
    angle: impl Fn(u32) -> f64,
) -> Option<Vec<u32>> {
    use std::f64::consts::{PI, TAU};
    let touches = |t: u32, end: usize| {
        mesh.triangles[t as usize]
            .iter()
            .filter(|v| ends[end].contains(v))
            .count()
            >= 2
    };
    let wrap = |x: f64| {
        let x = x.rem_euclid(TAU);
        if x > PI { x - TAU } else { x }
    };
    // The angle of a triangle (the mean of its corners', from the first) and how far its corners are from each other.
    let corners = |t: u32| mesh.triangles[t as usize].map(&angle);
    let mid = |t: u32| {
        let [a, b, c] = corners(t);
        a + (wrap(b - a) + wrap(c - a)) / 3.0
    };
    let width = of
        .iter()
        .filter(|&&t| member(t))
        .map(|&t| {
            let [a, b, c] = corners(t);
            wrap(b - a)
                .abs()
                .max(wrap(c - a).abs())
                .max(wrap(c - b).abs())
        })
        .fold(0.0, f64::max);
    let mut best: Option<(f64, Vec<u32>)> = None;
    for &first in of.iter().filter(|&&t| member(t) && touches(t, 0)) {
        let at = mid(first);
        let mut parent: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
        let mut queue: std::collections::VecDeque<u32> = std::collections::VecDeque::new();
        parent.insert(first, first);
        queue.push_back(first);
        while let Some(t) = queue.pop_front() {
            if touches(t, 1) {
                let mut strip = vec![t];
                while parent[&strip[strip.len() - 1]] != strip[strip.len() - 1] {
                    strip.push(parent[&strip[strip.len() - 1]]);
                }
                let drift = wrap(mid(t) - at).abs();
                let better = best
                    .as_ref()
                    .is_none_or(|(d, s)| drift < *d || (drift == *d && strip.len() < s.len()));
                if better {
                    best = Some((drift, strip));
                }
                break;
            }
            for (e, _) in topology.sides[t as usize] {
                let [a, b] = topology.edge_triangles[e as usize];
                let other = if a == t { b } else { a };
                if member(other)
                    && !parent.contains_key(&other)
                    && wrap(mid(other) - at).abs() <= width
                {
                    parent.insert(other, t);
                    queue.push_back(other);
                }
            }
        }
    }
    best.map(|(_, strip)| strip)
}

/// The triangles whose units go back to their flat regions when those of `first` do (see [`Regions::chord_units`]): the
/// units of curved faces that then stand beside loose triangles by an edge whose middle is off the face by more than
/// `limit` of it (the check of the chords, on the edges of the mesh), and so on from them, to the end.
fn cascade(
    cx: &Context,
    regions: &Regions,
    limit: impl Fn(usize) -> f64,
    held: &mut [bool],
    held_to: f64,
    first: &[u32],
) -> Vec<u32> {
    let (topology, planar) = (cx.topology, regions.planes.len());
    let region = &regions.region_of;
    let mut flat: Vec<Vec<u32>> = vec![Vec::new(); planar];
    for (t, &r) in region.iter().enumerate() {
        if regions.is_curved(r) && regions.original[t] != FREE {
            flat[regions.original[t] as usize].push(t as u32);
        }
    }
    // The flat regions that go back and are no more than a facet (see `classify`).
    let mut facets = vec![false; planar];
    for (small, triangles) in facets.iter_mut().zip(&flat) {
        *small = triangles.len() <= MAX_FACET_TRIANGLES as usize;
    }
    let mut given = vec![false; region.len()];
    let mut stack: Vec<u32> = Vec::new();
    let give = |t: u32, given: &mut Vec<bool>, held: &mut [bool], stack: &mut Vec<u32>| {
        let unit = match regions.original[t as usize] {
            FREE => vec![t],
            o => flat[o as usize].clone(),
        };
        for x in unit {
            if !std::mem::replace(&mut given[x as usize], true) {
                held[region[x as usize] as usize] = true;
                stack.push(x);
            }
        }
    };
    for &t in first {
        give(t, &mut given, held, &mut stack);
    }
    while let Some(t) = stack.pop() {
        for side in 0..3 {
            let e = topology.sides[t as usize][side].0 as usize;
            let [a, b] = topology.edge_triangles[e];
            let other = if a == t { b } else { a };
            let r = region[other as usize];
            // Only an edge that a curved face ends along in chords is judged, as `attempt` does: against a flat face
            // that is square to its axis, or tangent to it, or a cone's, it is an exact circle or line.
            if given[other as usize]
                || !regions.is_curved(r)
                || !matches!(
                    classify(regions, &facets, r, regions.original[t as usize]),
                    Boundary::Chords
                )
            {
                continue;
            }
            let [low, high] = topology.edges[e];
            let (p, q) = (cx.positions[low as usize], cx.positions[high as usize]);
            let middle: [f64; 3] = std::array::from_fn(|i| (p[i] + q[i]) / 2.0);
            // How far the middle is off once the ends are put on the surface, as the corners of a face are.
            let surface = regions.curved(r);
            let off = (surface.distance(middle)
                - (surface.distance(p) + surface.distance(q)) / 2.0)
                .abs();
            let own = limit(r as usize - planar);
            if off
                > if held[r as usize] {
                    own.min(held_to)
                } else {
                    own
                }
            {
                give(other, &mut given, held, &mut stack);
            }
        }
    }
    (0..given.len() as u32)
        .filter(|&t| given[t as usize])
        .collect()
}

/// How many pieces, loops round the rim and corners where it touches itself the triangles `of` make up, `member` being
/// the ones that count (a patch with one outline is one piece and one loop, and touches itself nowhere: 2).
pub(crate) fn outline_count(
    topology: &Topology,
    of: &[u32],
    member: impl Fn(u32) -> bool,
) -> usize {
    let (pieces, rims, pinched) = outline_parts(topology, of, member);
    pieces + rims + pinched
}

/// The three counts that `outline_count` adds: pieces, rim loops and corners where the outline touches itself.
pub(crate) fn outline_parts(
    topology: &Topology,
    of: &[u32],
    member: impl Fn(u32) -> bool,
) -> (usize, usize, usize) {
    use std::collections::{HashMap, HashSet};
    let mut degree: HashMap<u32, usize> = HashMap::new();
    let mut rim: Vec<[u32; 2]> = Vec::new();
    let (mut seen, mut pieces): (HashSet<u32>, usize) = (HashSet::new(), 0);
    for &t0 in of.iter().filter(|&&t| member(t)) {
        if !seen.insert(t0) {
            continue;
        }
        pieces += 1;
        let mut stack = vec![t0];
        while let Some(t) = stack.pop() {
            for (e, _) in topology.sides[t as usize] {
                let [a, b] = topology.edge_triangles[e as usize];
                let other = if a == t { b } else { a };
                if member(other) {
                    if seen.insert(other) {
                        stack.push(other);
                    }
                } else {
                    let ends = topology.edges[e as usize];
                    rim.push(ends);
                    for v in ends {
                        *degree.entry(v).or_default() += 1;
                    }
                }
            }
        }
    }
    // The loops round the rim: its edges joined at their corners.
    let mut loops: HashMap<u32, u32> = degree.keys().map(|&v| (v, v)).collect();
    let root = |loops: &mut HashMap<u32, u32>, mut v: u32| {
        while loops[&v] != v {
            v = loops[&v];
        }
        v
    };
    for [a, b] in rim {
        let (a, b) = (root(&mut loops, a), root(&mut loops, b));
        loops.insert(a, b);
    }
    let rims: HashSet<u32> = degree.keys().map(|&v| root(&mut loops, v)).collect();
    (
        pieces,
        rims.len(),
        degree.values().filter(|&&d| d > 2).count(),
    )
}

/// The surfaces (their numbers in the list of the volumes) to give up so that the rest move the volume
/// by at most `budget` (their sum, a hole against a pin): those that move it the most the way it is
/// moved, one after the other.
fn chords_over_budget(volumes: &[f64], budget: f64) -> Vec<usize> {
    let mut total: f64 = volumes.iter().sum();
    if !total.is_finite() {
        return Vec::new(); // a surface that has no distance to speak of: nothing to judge
    }
    let mut order: Vec<usize> = (0..volumes.len()).collect();
    order.sort_by(|&a, &b| (volumes[b] * total).total_cmp(&(volumes[a] * total)));
    let mut give_up = Vec::new();
    for k in order {
        if total.abs() <= budget || volumes[k] * total <= 0.0 {
            break;
        }
        total -= volumes[k];
        give_up.push(k);
    }
    give_up
}

/// How far from tangent, in tolerances, the circles of two cylinders about parallel axes that touch may
/// be and still be made tangent: the corners that put each of them where it is are known to a tolerance,
/// and a gap of that size between the circles is no feature of the part.
const TANGENT_TOLERANCES: f64 = 1.0;
/// ...and left a hairline apart, in tolerances: circles that touch at a point are tangent to the
/// kernel, and circles that cross by a hair, as rounded numbers leave them half of the time, are not.
const TANGENT_GAP: f64 = 0.05;

/// Makes exactly tangent the cylinders that touch and are tangent to within [`TANGENT_TOLERANCES`]: two
/// circles whose centres are a micron nearer than the sum of their radii cross each other a few
/// microns on either side of the corner where they should meet, and OpenCASCADE finds the wire of the
/// face they bound crossing itself. The larger cylinder moves, along the line of the centres, by the
/// difference (a thousandth of what it is off its corners by at most).
fn tangent_cylinders(topology: &Topology, regions: &mut Regions) {
    let mut pairs: Vec<(u32, u32)> = Vec::new();
    for &[t, u] in &topology.edge_triangles {
        let (a, b) = (regions.region_of[t as usize], regions.region_of[u as usize]);
        if a != b && regions.is_curved(a) && regions.is_curved(b) {
            pairs.push((a.min(b), a.max(b)));
        }
    }
    pairs.sort_unstable();
    pairs.dedup();
    let limit = TANGENT_TOLERANCES * regions.tolerance;
    let margin = TANGENT_GAP * regions.tolerance;
    for (a, b) in pairs {
        let (Curved::Cylinder(ca), Curved::Cylinder(cb)) =
            (regions.curved(a).clone(), regions.curved(b).clone())
        else {
            continue;
        };
        if norm(cross(ca.axis, cb.axis)) > crate::cylinder::AXIS_ANGLE {
            continue;
        }
        // The centres in the plane across the axis, from the smaller circle to the larger.
        let (small, large, large_id) = if ca.radius < cb.radius {
            (ca, cb, b)
        } else {
            (cb, ca, a)
        };
        let apart = sub(large.origin, small.origin);
        let along = dot(apart, large.axis);
        let flat: [f64; 3] = std::array::from_fn(|i| apart[i] - along * large.axis[i]);
        let distance = norm(flat);
        if distance == 0.0 {
            continue;
        }
        // One of them a hole and the other not: their centres are on either side of the line where they
        // touch; else on the same side.
        let tangent = if small.concave == large.concave {
            large.radius - small.radius - margin
        } else {
            large.radius + small.radius + margin
        };
        let shift = tangent - distance;
        if shift.abs() > limit + margin {
            continue;
        }
        let mut moved = large;
        moved.origin = std::array::from_fn(|i| large.origin[i] + flat[i] / distance * shift);
        let index = large_id as usize - regions.planes.len();
        regions.curved[index] = Curved::Cylinder(moved);
    }
}

/// How far from tangent, in tolerances, a flat face and a cylinder that touch along a line may be and still be made
/// tangent: the plane and the cylinder are each known to a tolerance, and a gap that is the sum of both errors is no
/// feature of the part.
const TANGENT_PLANE_TOLERANCES: f64 = 2.0;
/// A flat face and a cylinder touch along a line when their normal and axis are square to one another
/// (the dot product of two directions that `regular::align` settled to be perpendicular is far below this).
const TANGENT_SQUARE: f64 = 1e-9;
/// A flat face is exactly tangent to a cylinder when its distance from the axis is the radius to this much of it
/// (what [`tangent_planes`] leaves is rounding of `f64` numbers, ten orders of magnitude below).
const TANGENT_EXACT: f64 = 1e-9;
/// The most flat faces that one cylinder is made tangent to together (a fillet has two, the end of a slot three).
const TANGENT_PLANES: usize = 3;

/// Makes every cylinder exactly tangent to the flat faces that touch it along a line (the fillet between two
/// walls, the end of a slot) and are tangent to within [`TANGENT_PLANE_TOLERANCES`]: the plane and the cylinder were
/// fitted on their own, so the axis is a few microns off the radius from the plane, and then the surfaces
/// either cross at an angle of the square root of that gap over the radius (about a tenth of a degree for a
/// micron on a 2 mm radius) or fall short of one another; a CAD kernel that works on the edge between them (a
/// fillet or a chamfer along the chain) takes that for a real corner or a gap. The cylinder moves, across its
/// axis, as little as the planes ask (the planes carry far more triangles); all the planes of one cylinder are
/// met together, so that a fillet between two walls is tangent to both and the end of a slot, whose walls are
/// parallel, ends halfway between them. In the exact build (`turn` is the mesh) a fillet between two walls that
/// are not parallel first has its axis turned to the line where they meet ([`squared_to_flats`]).
fn tangent_planes(topology: &Topology, regions: &mut Regions, turn: Option<&Mesh>) {
    let first = regions.planes.len();
    let mut touching: Vec<Vec<u32>> = vec![Vec::new(); regions.curved.len()];
    for &[t, u] in &topology.edge_triangles {
        let (a, b) = (regions.region_of[t as usize], regions.region_of[u as usize]);
        let flat = |r: u32| r != FREE && !regions.is_curved(r);
        match (flat(a), flat(b)) {
            (true, false) if regions.is_curved(b) => touching[b as usize - first].push(a),
            (false, true) if regions.is_curved(a) => touching[a as usize - first].push(b),
            _ => {}
        }
    }
    let limit = TANGENT_PLANE_TOLERANCES * regions.tolerance;
    // The corners of every curved region, where the axis may be turned.
    let mut corners: Vec<Vec<u32>> = vec![Vec::new(); regions.curved.len()];
    if let Some(mesh) = turn {
        for (t, &r) in regions.region_of.iter().enumerate() {
            if regions.is_curved(r) {
                corners[r as usize - first].extend(mesh.triangles[t]);
            }
        }
    }
    for (k, planes) in touching.iter_mut().enumerate() {
        planes.sort_unstable();
        planes.dedup();
        let Curved::Cylinder(cylinder) = regions.curved[k].clone() else {
            continue;
        };
        let flats: Vec<Plane> = planes.iter().map(|&p| regions.planes[p as usize]).collect();
        // A fillet between two walls: the axis the walls ask for first, kept where its corners fit it as well as they fit the
        // axis that was fitted and none is off by more than a corner of an edge may be.
        let turned = turn.filter(|_| flats.len() >= 2).and_then(|mesh| {
            corners[k].sort_unstable();
            corners[k].dedup();
            let corners: Vec<[f64; 3]> = corners[k]
                .iter()
                .map(|&v| mesh.vertices[v as usize].map(f64::from))
                .collect();
            let was = farthest(&cylinder, &corners);
            // (A gap that is under how far the corners of the cylinder are from it is no feature of the part.)
            let limit = limit.max(was);
            let moved = tangent_to_flats(
                &squared_to_flats(&cylinder, &corners, &flats, limit)?,
                &flats,
                limit,
            )?;
            let ceiling = regions.boundary_tolerance.min(regions.budget).max(was);
            (rms(&moved, &corners) <= crate::contact::SLACK * rms(&cylinder, &corners)
                && farthest(&moved, &corners) <= ceiling)
                .then_some(moved)
        });
        if let Some(moved) = turned.or_else(|| tangent_to_flats(&cylinder, &flats, limit)) {
            regions.curved[k] = Curved::Cylinder(moved);
        }
    }
}

/// `cylinder` moved across its axis, as little as `flats` ask, to be exactly tangent to those of them that its axis is square
/// to and that are within `limit` of a radius from it; `None` where there are none, or more than [`TANGENT_PLANES`], or
/// they do not fix a place.
fn tangent_to_flats(cylinder: &Cylinder, flats: &[Plane], limit: f64) -> Option<Cylinder> {
    // The normal of each plane the axis runs along and that is at a radius from it, and how far the
    // axis is from where it should be (positive: the plane is farther than the radius).
    let mut asked: Vec<([f64; 3], f64)> = Vec::new();
    for plane in flats {
        let side = plane.distance(cylinder.origin);
        if dot(plane.normal, cylinder.axis).abs() <= TANGENT_SQUARE
            && (side.abs() - cylinder.radius).abs() <= limit
        {
            asked.push((plane.normal, side.signum() * (side.abs() - cylinder.radius)));
        }
    }
    if asked.is_empty() || asked.len() > TANGENT_PLANES {
        return None;
    }
    // The least move `sum(y_i n_i)` that puts the axis at a radius from every plane: `(N'N) y = gaps`
    // (a hair of damping for planes that are parallel, which meet halfway).
    let mut gram = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let mut gaps = [0.0; 3];
    for (i, &(ni, gi)) in asked.iter().enumerate() {
        gaps[i] = -gi;
        for (j, &(nj, _)) in asked.iter().enumerate() {
            gram[i][j] = dot(ni, nj) + if i == j { 1e-9 } else { 0.0 };
        }
    }
    let y = solve3(gram, gaps)?;
    let mut moved = *cylinder;
    for (i, &(n, _)) in asked.iter().enumerate() {
        moved.origin = std::array::from_fn(|c| moved.origin[c] + y[i] * n[c]);
    }
    Some(moved)
}

/// How far from tangent, as an angle, a flat face may be from square to the axis of a cylinder and still be one of the
/// two that the axis is turned to: the angle within which every part of the converter takes two directions for one.
const TURN_ANGLE: f64 = 5e-3;
/// The sine of the angle between two walls under which the line where they meet is no better known than the walls are: the
/// error of that line is the error of their normals over this sine, so from a half up it is at most twice theirs.
const TURN_SINE: f64 = 0.5;

/// `cylinder` with its axis turned, about the middle of its `corners`, to the line where two of the `flats` that touch it meet:
/// a fillet is tangent to both of its walls, and they carry far more triangles than it does, so the line that they meet along
/// is better known than the axis fitted to the fillet (a few thousandths of a degree off, where the walls are a few
/// ten-thousandths). `None` where the cylinder is not within `limit` of a radius from two flats that are square to its axis
/// to [`TURN_ANGLE`] and not parallel (a sine of [`TURN_SINE`] or more between them).
fn squared_to_flats(
    cylinder: &Cylinder,
    corners: &[[f64; 3]],
    flats: &[Plane],
    limit: f64,
) -> Option<Cylinder> {
    let n = corners.len() as f64;
    let mean: [f64; 3] = std::array::from_fn(|i| corners.iter().map(|c| c[i]).sum::<f64>() / n);
    let pivot: [f64; 3] = std::array::from_fn(|i| {
        cylinder.origin[i] + dot(sub(mean, cylinder.origin), cylinder.axis) * cylinder.axis[i]
    });
    let near: Vec<&Plane> = flats
        .iter()
        .filter(|p| {
            dot(p.normal, cylinder.axis).abs() <= TURN_ANGLE
                && (p.distance(pivot).abs() - cylinder.radius).abs() <= limit
        })
        .collect();
    let mut best: Option<[f64; 3]> = None;
    for (i, a) in near.iter().enumerate() {
        for b in &near[i + 1..] {
            let line = cross(a.normal, b.normal);
            if norm(line) >= TURN_SINE && best.is_none_or(|l| norm(line) > norm(l)) {
                best = Some(line);
            }
        }
    }
    let line = best?;
    let sign = dot(line, cylinder.axis).signum() / norm(line);
    let axis = line.map(|x| x * sign);
    match Curved::Cylinder(*cylinder).with_axis(axis, pivot) {
        Curved::Cylinder(c) => Some(c),
        _ => None,
    }
}

/// The root of the mean square of the distances of `corners` from `cylinder`.
fn rms(cylinder: &Cylinder, corners: &[[f64; 3]]) -> f64 {
    let surface = Curved::Cylinder(*cylinder);
    (corners
        .iter()
        .map(|&c| surface.distance(c).powi(2))
        .sum::<f64>()
        / corners.len() as f64)
        .sqrt()
}

/// The largest distance of any of `corners` from `cylinder`.
fn farthest(cylinder: &Cylinder, corners: &[[f64; 3]]) -> f64 {
    let surface = Curved::Cylinder(*cylinder);
    corners
        .iter()
        .map(|&c| surface.distance(c).abs())
        .fold(0.0, f64::max)
}

/// Do two unit directions lie along one line?
fn parallel(a: [f64; 3], b: [f64; 3]) -> bool {
    norm(cross(a, b)) <= 1e-6
}

/// The angles (radians, from the start of the circles of a surface that goes all round, which is
/// where its seam is) that the holes in it lie between, and the angle farthest from all of them:
/// the middle of the widest stretch of the circle that none of them touches. `None` when there is
/// no room for a seam (less than a degree).
fn free_azimuth(holes: &[(f64, f64)]) -> Option<f64> {
    use std::f64::consts::TAU;
    let mut covered: Vec<(f64, f64)> = Vec::new();
    for &(low, high) in holes {
        let start = low.rem_euclid(TAU);
        let end = start + (high - low);
        if end > TAU {
            covered.push((start, TAU));
            covered.push((0.0, end - TAU));
        } else {
            covered.push((start, end));
        }
    }
    covered.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The gaps between them, round the circle.
    let (mut best, mut at) = (0.0f64, 0.0f64);
    let mut reached = 0.0f64;
    for &(low, high) in &covered {
        if low - reached > best {
            (best, at) = (low - reached, (low + reached) / 2.0);
        }
        reached = reached.max(high);
    }
    if covered.is_empty() {
        return Some(0.0);
    }
    if TAU - reached + covered.first().map_or(TAU, |c| c.0) > best {
        let wrap = TAU - reached + covered.first().map_or(TAU, |c| c.0);
        (best, at) = (wrap, reached + wrap / 2.0);
    }
    (best > 0.017_453_292_519_943_295).then_some(at.rem_euclid(TAU))
}

/// A loop as found on the mesh, before it is checked.
struct RawLoop {
    region: u32,
    first: usize,
    len: usize,
    /// Twice the vector area of the loop, from the corners of the mesh it runs along.
    area: [f64; 3],
}

/// What a boundary between a curved surface and its neighbour is.
enum Boundary {
    /// A circle, or an arc of one: a ring about the axis of the region given (the
    /// surface itself or its neighbour), against a plane perpendicular to it or
    /// another curved surface.
    Circle(u32),
    /// A straight line: the neighbour is a plane tangent to the surface along it (a
    /// cylinder, a cone), a plane that cuts a cone (the miter of two chamfers: a chain of
    /// straight edges that are chords of the conic where they meet), or a surface that
    /// touches it along a line parallel to its axis.
    Line,
    /// A free-form curve in a plane perpendicular to the axis of an extrusion: where a wall
    /// of a free-form outline ends against a plane.
    Profile,
    /// A closed curve of its own where a cylinder is cut by another surface: the saddle where
    /// two cylinders cross (a hole drilled across a shaft), the ellipse where a plane that is
    /// neither perpendicular nor parallel to the axis cuts it.
    Crossing,
    /// No exact edge is known (a flat face that is not square to the axis of a torus or a sphere,
    /// loose triangles, a surface about another axis), but the faces may end along the chain of
    /// straight chords the mesh has there, which [`chords`](crate::chords) judges by how far the
    /// chords are from the surfaces.
    Chords,
    /// Neither: the surface cannot be built exactly.
    Unsupported,
}

/// How the regions `surface` and `other` meet along an edge.
fn classify(regions: &Regions, facets: &[bool], surface: u32, other: u32) -> Boundary {
    // Where no exact edge is known: chords, if the faces are allowed them (a free-form wall
    // keeps to its own rules).
    let inexact = |own: &Curved| {
        if regions.chords && own.kind() != Kind::Extrusion {
            Boundary::Chords
        } else {
            Boundary::Unsupported
        }
    };
    if other == FREE {
        return inexact(regions.curved(surface));
    }
    let own = regions.curved(surface);
    let axis = own.axis();
    let (cos, sin) = (PLANE_ANGLE.cos(), PLANE_ANGLE.sin());
    if regions.is_curved(other) {
        let neighbour = regions.curved(other);
        // A free-form wall meets another surface along a straight line parallel to both
        // axes (a tangent wall, an arc that goes on from it); anything else it cannot build.
        if own.kind() == Kind::Extrusion || neighbour.kind() == Kind::Extrusion {
            return if dot(axis, neighbour.axis()).abs() >= cos {
                Boundary::Line
            } else {
                Boundary::Unsupported
            };
        }
        // The circle is a ring about the axis of the surface that has a meaningful
        // one: a cylinder before anything, a sphere (any line through its centre will
        // do) last.
        let rank = |s: &Curved| match s.kind() {
            Kind::Cylinder => 0,
            Kind::Cone | Kind::Torus => 1,
            Kind::Sphere => 2,
            Kind::Extrusion => 3,
        };
        let coaxial = dot(axis, neighbour.axis()).abs() >= cos;
        // Cylinders that are not parallel cross along a curve that is no circle or line.
        if own.kind() == Kind::Cylinder && neighbour.kind() == Kind::Cylinder && !coaxial {
            return Boundary::Crossing;
        }
        // So do a cylinder and a cone, or two cylinders, whose axes are parallel but not the same
        // line: a countersink beside a counterbore meets its wall along a curve of its own. Each surface was fitted on
        // its own to corners that an exporter puts on the curve where they meet a few thousandths of a millimetre off
        // both, so the axes of a pair that is coaxial in the design miss by as much as a chord of that curve may
        // (`chords::CHORD_CAP_OVER_BOUNDARY` times `chord_base`), and not only by the noise of the numbers.
        let same = (8.0 * regions.tolerance)
            .max(crate::chords::CHORD_CAP_OVER_BOUNDARY * regions.chord_base);
        if coaxial
            && [own.kind(), neighbour.kind()]
                .iter()
                .all(|k| matches!(k, Kind::Cylinder | Kind::Cone))
            && !same_line(own, neighbour, same)
        {
            return Boundary::Crossing;
        }
        return if coaxial {
            Boundary::Circle(if rank(neighbour) < rank(own) {
                other
            } else {
                surface
            })
        } else if rank(own) == 0 {
            Boundary::Circle(surface)
        } else if rank(neighbour) == 0 {
            Boundary::Circle(other)
        } else if neighbour.kind() == Kind::Extrusion {
            Boundary::Unsupported
        } else {
            inexact(own)
        };
    }
    let normal = regions.planes[other as usize].normal;
    let along = dot(normal, axis).abs();
    if own.kind() == Kind::Extrusion {
        return if along >= cos {
            Boundary::Profile
        } else if along <= sin {
            Boundary::Line // a plane tangent to the wall along a line parallel to the axis
        } else {
            Boundary::Unsupported
        };
    }
    if along >= cos {
        Boundary::Circle(surface)
    } else if (along <= sin && own.kind() == Kind::Cylinder) || own.kind() == Kind::Cone {
        // A plane tangent to the surface along a straight line of it, or that cuts a cone
        // along a chord of a conic (the miter of two chamfers): the mesh has it as a
        // short chain of straight edges, whose ends are placed on both surfaces.
        Boundary::Line
    } else if own.kind() == Kind::Cylinder && regions.chords && facets[other as usize] {
        // A flat region of two triangles that a cylinder ends against is a facet of a fillet, not a
        // plane that cuts it: the ellipse it would make is not the curve where they meet.
        inexact(own)
    } else if own.kind() == Kind::Cylinder {
        Boundary::Crossing // a tilted plane cuts a cylinder along an ellipse
    } else {
        inexact(own) // a tilted plane cuts a torus or a sphere along a curve of its own
    }
}

/// The cone and the flat face of a straight edge between them (`Boundary::Line`), whose ends are
/// put on both surfaces afterwards ([`cone_lines`]): where a plane cuts a cone the mesh has a chord of
/// a conic, where it is tangent a line of the cone. Across a curved face (a free-form wall that
/// runs along the cone's axis) there is no plane to cut it and the straight edge is what it is.
fn cone_plane_border(regions: &Regions, cone: u32, other: u32) -> Option<(u32, u32)> {
    (regions.curved(cone).kind() == Kind::Cone && !regions.is_curved(other))
        .then_some((cone, other))
}

/// Do the axes of two surfaces whose axes are parallel lie along one line (to within `limit`)?
fn same_line(a: &Curved, b: &Curved, limit: f64) -> bool {
    norm(cross(sub(b.origin(), a.origin()), a.axis())) <= limit
}

/// What lies across a ring.
pub(crate) enum Across<'a> {
    Plane(&'a Plane),
    Curved(&'a Curved),
}

/// The point at `t` (0 to 1) of a curve that runs from `a` to `b` (all round when `whole`, as when they are one vertex):
/// a straight line, a circle counter-clockwise from the first end to the second, or a free-form curve of `splines`.
fn point_along(
    curve: Curve,
    splines: &[BSpline],
    (a, b): ([f64; 3], [f64; 3]),
    whole: bool,
    t: f64,
) -> [f64; 3] {
    match curve {
        Curve::Line => std::array::from_fn(|k| a[k] + t * (b[k] - a[k])),
        Curve::Spline(i) => splines[i as usize].point(t),
        Curve::Circle {
            centre,
            axis,
            ref_dir,
            radius,
        } => {
            let side = cross(axis, ref_dir);
            let angle = |p: [f64; 3]| {
                let d = sub(p, centre);
                dot(d, side).atan2(dot(d, ref_dir))
            };
            let sweep = if whole {
                std::f64::consts::TAU
            } else {
                (angle(b) - angle(a)).rem_euclid(std::f64::consts::TAU)
            };
            let (sin, cos) = (angle(a) + t * sweep).sin_cos();
            std::array::from_fn(|k| centre[k] + radius * (cos * ref_dir[k] + sin * side[k]))
        }
    }
}

/// The segments being built: their ends (mesh vertices, or vertices past the end
/// of the mesh for the start of a full circle), their curves, and where every
/// boundary edge of the mesh goes.
struct Segments {
    ends: Vec<[u32; 2]>,
    curve: Vec<Curve>,
    /// Segment of every boundary edge.
    of: Vec<u32>,
    /// Does the segment run along the edge from its lower to its higher vertex?
    forward: Vec<bool>,
    /// Positions of the vertices past the end of the mesh.
    extras: Vec<[f64; 3]>,
    /// The free-form curves.
    splines: Vec<BSpline>,
    /// How far the circles are from the surfaces on either side of them.
    deviation: f64,
}

impl Segments {
    fn push(&mut self, ends: [u32; 2], curve: Curve) -> u32 {
        self.ends.push(ends);
        self.curve.push(curve);
        (self.ends.len() - 1) as u32
    }
}

/// Turns the chain that `chain` holds, which separates a curved surface from a plane
/// perpendicular to its axis or from another surface round the same axis, into a
/// circle or an arc of a circle.
///
/// The ring is where the two surfaces meet. Its height and radius are what the corners
/// of the chain say (they lie on both surfaces), made exact where a neighbour says
/// so: the height by a plane, the radius by a cylinder, and otherwise rounded to the
/// shortest decimal within the noise of the numbers.
fn circle_segment(
    cx: &Context,
    surface: &Curved,
    across: Across,
    (tolerance, limit, bands): (f64, f64, bool),
    chain: &mut Chain,
    is_node: &[bool],
    segments: &mut Segments,
) -> bool {
    let (axis, origin) = (surface.axis(), surface.origin());
    let eps = tolerance / 8.0;
    let count = chain.vertices.len() as f64;
    let (mut height, mut radius) = (0.0, 0.0);
    for &v in &chain.vertices {
        let (h, rho) = surface.profile(cx.positions[v as usize]);
        height += h / count;
        radius += rho / count;
    }
    // Every corner of the chain must be on one circle about the axis.
    let spread = (8.0 * tolerance).min(limit);
    let beside = |p: [f64; 3]| match &across {
        Across::Plane(plane) => plane.distance(p).abs(),
        Across::Curved(other) => other.distance(p).abs(),
    };
    // Where the two surfaces touch along the ring (a torus on its cylinder or its flat face) the ring is where they touch, from
    // the surfaces: the corners of the chain lie anywhere in the band of the double root (a lateral `x` from the ring is only
    // `x^2 / 2r` off the surface), so their heights and radii say nothing of it. They are on it where both surfaces put them
    // within `spread`.
    let tangent = (cx.exact && bands)
        .then(|| crate::contact::tangent_ring(surface, &across))
        .flatten()
        .filter(|_| {
            chain.vertices.iter().all(|&v| {
                let p = cx.positions[v as usize];
                surface.distance(p).abs() <= spread && beside(p) <= spread
            })
        });
    if tangent.is_none() {
        for &v in &chain.vertices {
            let (h, rho) = surface.profile(cx.positions[v as usize]);
            if (h - height).abs() > spread || (rho - radius).abs() > spread {
                return false;
            }
        }
    }
    let corners = (height, radius);
    match across {
        Across::Plane(plane) if dot(plane.normal, axis).abs() > 0.5 => {
            height = (plane.offset - dot(plane.normal, origin)) / dot(plane.normal, axis);
        }
        _ => {
            // A round number along an axis that runs along a coordinate axis.
            if axis.iter().filter(|x| x.abs() < 1e-9).count() == 2 {
                let base = dot(origin, axis);
                height = design(base + height, eps) - base;
            }
        }
    }
    radius = match (surface, &across) {
        (Curved::Cylinder(c), _) => c.radius,
        (_, Across::Curved(Curved::Cylinder(c))) => c.radius,
        _ => design(radius, eps),
    };
    // Where the ring is where two surfaces meet it is on both of them exactly: its height and radius follow from the
    // surfaces, and the corners only say which of two places it is.
    if let Some(ring) = tangent {
        (height, radius) = ring;
    } else if cx.exact
        && let Some(exact) = crate::contact::ring(surface, &across, corners, tolerance)
    {
        (height, radius) = exact;
    }
    let centre: [f64; 3] = std::array::from_fn(|i| origin[i] + axis[i] * height);

    // How far the circle is from the surfaces on its two sides: at the corners of the chain and
    // midway between them, where the circle is an edge. Not all round it when the chain is an
    // arc: past the axis of a torus whose minor radius is the larger (the corner of a part
    // whose top edge is rounded by more than what is left of the corner) the circle goes on
    // where the torus is folded over, and a distance from it there is nothing the face is off by.
    let corner_angles: Vec<f64> = chain
        .vertices
        .iter()
        .map(|&v| surface.angle(cx.positions[v as usize]))
        .collect();
    let mut sampled = corner_angles.clone();
    for pair in corner_angles.windows(2) {
        let mut step = pair[1] - pair[0];
        if step > std::f64::consts::PI {
            step -= std::f64::consts::TAU;
        } else if step <= -std::f64::consts::PI {
            step += std::f64::consts::TAU;
        }
        sampled.push(pair[0] + step / 2.0);
    }
    let mut worst = 0.0f64;
    for angle in sampled {
        let at = surface.ring_point(angle, height, radius);
        worst = worst.max(surface.distance(at).abs().max(beside(at)));
    }
    // The ring of a surface whose axis is tilted by a few thousandths of a radian against the plane
    // that cuts it (a surface that was fitted, and not found from its circle) is a circle about the
    // axis and not in the plane: it is no edge of the two faces, whose chords it is left to.
    if worst > limit {
        return false;
    }
    segments.deviation = segments.deviation.max(worst);

    // Run it counter-clockwise about the axis.
    let mut total = 0.0;
    let mut previous = surface.angle(cx.positions[chain.vertices[0] as usize]);
    for &v in &chain.vertices[1..] {
        let angle = surface.angle(cx.positions[v as usize]);
        let mut step = angle - previous;
        if step > std::f64::consts::PI {
            step -= std::f64::consts::TAU;
        } else if step <= -std::f64::consts::PI {
            step += std::f64::consts::TAU;
        }
        total += step;
        previous = angle;
    }
    if total < 0.0 {
        chain.vertices.reverse();
        chain.edges.reverse();
    }
    let curve = Curve::Circle {
        centre,
        axis,
        ref_dir: surface.ref_dir(),
        radius,
    };
    let closed = chain.vertices.first() == chain.vertices.last() && chain.vertices.len() > 2;
    let ends = if closed && is_node[chain.vertices[0] as usize] {
        [chain.vertices[0]; 2] // a corner of the mesh sits on the circle: it starts there
    } else if closed {
        // A full circle starts where every circle of the surface starts.
        let id = (cx.mesh.vertices.len() + segments.extras.len()) as u32;
        segments
            .extras
            .push(surface.ring_point(0.0, height, radius));
        [id, id]
    } else {
        [chain.vertices[0], chain.vertices[chain.vertices.len() - 1]]
    };
    let id = segments.push(ends, curve);
    for (index, &edge) in chain.edges.iter().enumerate() {
        segments.of[edge as usize] = id;
        segments.forward[edge as usize] =
            cx.topology.edges[edge as usize][0] == chain.vertices[index];
    }
    true
}

/// Turns the chain that `chain` holds, which separates a free-form wall from a plane
/// perpendicular to its axis, into a free-form curve: the profile of the wall, brought into the
/// plane. The corners of the chain lie on it (and the profile was made through them, or through
/// all the corners of the wall), so the edge is the very curve the wall is swept from and the two
/// agree to the last digit.
///
/// A chain that goes all round starts where the profile of the wall starts (at a new vertex,
/// as for a circle) and goes the way it goes, so that the rings at the two ends of the wall start
/// one above the other and the seam between them is a line along the axis. An open one goes from
/// one end of the profile to the other, and its ends are the corners the chain has there.
fn profile_segment(
    cx: &Context,
    wall: &Extrusion,
    plane: &Plane,
    tolerance: f64,
    chain: &mut Chain,
    segments: &mut Segments,
) -> bool {
    let onto = |p: [f64; 3]| -> [f64; 3] {
        let d = plane.distance(p);
        std::array::from_fn(|i| p[i] - d * plane.normal[i])
    };
    // The profile in this plane: taking the control points onto a plane is an affine map, so
    // it takes the curve onto it.
    let curve = BSpline::new(
        wall.profile.knots.clone(),
        wall.profile.points.iter().map(|&p| onto(p)).collect(),
    );
    let closed = chain.vertices.first() == chain.vertices.last() && chain.vertices.len() > 2;
    let t = |v: u32| wall.parameter(onto(cx.positions[v as usize]));
    if closed != curve.is_closed() {
        return false;
    }
    let distinct = chain.vertices.len() - usize::from(closed);
    let ends = if closed {
        // The way the profile goes: its parameter grows along the chain, which it does if the
        // steps of the parameter (the short way round) add up to a turn of one.
        let mut turned = 0.0;
        for k in 0..distinct {
            let step = t(chain.vertices[(k + 1) % distinct]) - t(chain.vertices[k]);
            turned += (step + 0.5).rem_euclid(1.0) - 0.5;
        }
        if turned < 0.0 {
            chain.vertices.reverse();
            chain.edges.reverse();
        }
        let id = (cx.mesh.vertices.len() + segments.extras.len()) as u32;
        segments.extras.push(curve.point(0.0));
        [id, id]
    } else {
        let (first, last) = (chain.vertices[0], chain.vertices[chain.vertices.len() - 1]);
        let (start, finish) = (curve.point(0.0), curve.point(1.0));
        let apart = |v: u32, to: [f64; 3]| norm(sub(onto(cx.positions[v as usize]), to));
        if apart(first, start) + apart(last, finish) > apart(first, finish) + apart(last, start) {
            chain.vertices.reverse();
            chain.edges.reverse();
        }
        let (first, last) = (chain.vertices[0], chain.vertices[chain.vertices.len() - 1]);
        if apart(first, start) > 8.0 * tolerance || apart(last, finish) > 8.0 * tolerance {
            return false;
        }
        [first, last]
    };
    // How far the curve is from the surfaces on its two sides, and how far the corners of the
    // chain are from it.
    let surface = Curved::Extrusion(wall.clone());
    for k in 0..=64 {
        let at = curve.point(k as f64 / 64.0);
        let off = surface.distance(at).abs().max(plane.distance(at).abs());
        segments.deviation = segments.deviation.max(off);
    }
    let id = segments.push(ends, Curve::Spline(segments.splines.len() as u32));
    segments.splines.push(curve);
    for (index, &edge) in chain.edges.iter().enumerate() {
        segments.of[edge as usize] = id;
        segments.forward[edge as usize] =
            cx.topology.edges[edge as usize][0] == chain.vertices[index];
    }
    true
}

/// One of the two surfaces that meet along a curve.
#[derive(Clone, Copy)]
enum Side<'a> {
    Plane(&'a Plane),
    Curved(&'a Curved),
}

impl Side<'_> {
    fn distance(&self, p: [f64; 3]) -> f64 {
        match self {
            Side::Plane(plane) => plane.distance(p),
            Side::Curved(surface) => surface.distance(p),
        }
    }

    /// The unit normal at `p`.
    fn normal(&self, p: [f64; 3]) -> Option<[f64; 3]> {
        match self {
            Side::Plane(plane) => Some(plane.normal),
            Side::Curved(surface) => surface.gradient(p),
        }
    }
}

/// Where two surfaces cross at less than this sine (ten degrees: they graze) the direction of the curve between them
/// is the cross of two normals that are almost parallel, and the normals of fitted surfaces are a twentieth of a degree
/// off at best, so the direction is no better known than the three points of the curve that give it. (At a hundredth
/// 194 of the 265 cylinders of a model of twelve thousand faces were taken back to triangles.)
const MEETING_SINE: f64 = GRAZING_SINE;

/// The directions in which the curve where `sides` meet leaves its first and its last point: the cross of the
/// two normals there. An edge that goes on from the end of the curve, tangent to it (the line and the arc of a
/// fillet's chain), has this direction, and the three points that a curve through corners is tied down by at
/// its end are a tenth of a degree off it. `None` at an end where the surfaces nearly touch: the other end
/// has its direction all the same.
fn meeting_ends(sides: &[Side; 2], through: &[[f64; 3]]) -> [Option<[f64; 3]>; 2] {
    let direction = |at: Option<&[f64; 3]>| {
        let at = *at?;
        let t = cross(sides[0].normal(at)?, sides[1].normal(at)?);
        let length = norm(t);
        (length >= MEETING_SINE).then(|| t.map(|x| x / length))
    };
    [direction(through.first()), direction(through.last())]
}

/// Do the two sides graze one another along the chain: the angle between their normals is under ten
/// degrees at half of its corners or more?
fn grazes(cx: &Context, chain: &Chain, sides: &[Side; 2]) -> bool {
    let mut sines: Vec<f64> = chain
        .vertices
        .iter()
        .filter_map(|&v| {
            let p = cx.positions[v as usize];
            let (a, b) = (sides[0].normal(p)?, sides[1].normal(p)?);
            Some(norm(cross(a, b)))
        })
        .collect();
    if sines.is_empty() {
        return false;
    }
    sines.sort_by(f64::total_cmp);
    sines[sines.len() / 2] < GRAZING_SINE
}

/// The point nearest to `guess` that lies on every one of `planes` and `surfaces`, found by
/// Gauss-Newton steps with no limit on how far it goes (as [`place_on`] has): the point of a
/// curve where two surfaces meet that a point near it belongs to. `None` when it does not reach
/// them to a thousandth of `tolerance`.
fn project_onto(
    guess: [f64; 3],
    planes: &[Plane],
    surfaces: &[&Curved],
    tolerance: f64,
) -> Option<[f64; 3]> {
    let mut p = guess;
    let scale = 1.0 + norm(guess);
    for _ in 0..60 {
        let mut a = [[0.0; 3]; 3];
        let mut b = [0.0; 3];
        let mut worst = 0.0f64;
        let mut add = |g: [f64; 3], d: f64| {
            worst = worst.max(d.abs());
            for i in 0..3 {
                b[i] -= g[i] * d;
                for j in 0..3 {
                    a[i][j] += g[i] * g[j];
                }
            }
        };
        for plane in planes {
            add(plane.normal, plane.distance(p));
        }
        for surface in surfaces {
            add(surface.gradient(p)?, surface.distance(p));
        }
        if worst <= 1e-13 * scale {
            return Some(p);
        }
        let trace = a[0][0] + a[1][1] + a[2][2];
        for (i, row) in a.iter_mut().enumerate() {
            row[i] += 1e-9 * trace;
        }
        let step = solve3(a, b)?;
        p = [p[0] + step[0], p[1] + step[1], p[2] + step[2]];
    }
    let worst = planes
        .iter()
        .map(|plane| plane.distance(p).abs())
        .chain(surfaces.iter().map(|s| s.distance(p).abs()))
        .fold(0.0, f64::max);
    (worst <= 1e-3 * tolerance).then_some(p)
}

/// The corner `p` of a chain that two `sides` meet along, taken onto both ([`project_onto`]). Where the sides graze
/// one another at it (the wall of a slot tangent to the hole that ends it and to the fillet it cuts: three surfaces
/// tangent at one vertex) the nearest point of the curve to a corner that is off them by the noise is far along
/// them (a ten thousandth of a sine and a ten thousandth of a millimetre off make a millimetre), and the curve
/// would end there, short of the vertex that the faces share. A corner already within `limit` of both stays where
/// it is; the search without fitting, whose `limit` is infinite, moves every corner as it always did.
fn corner_on(
    p: [f64; 3],
    sides: &[Side; 2],
    (planes, surfaces): (&[Plane], &[&Curved]),
    (tolerance, limit): (f64, f64),
) -> Option<[f64; 3]> {
    let stays = || {
        let normals = sides[0].normal(p).zip(sides[1].normal(p));
        limit.is_finite()
            && normals.is_some_and(|(a, b)| norm(cross(a, b)) < GRAZING_SINE)
            && sides.iter().all(|side| side.distance(p).abs() <= limit)
    };
    match project_onto(p, planes, surfaces, tolerance) {
        Some(q) if norm(sub(q, p)) <= limit || !stays() => Some(q),
        None if !stays() => None,
        _ => Some(p),
    }
}

/// How many times a closed curve goes round the axis of `surface`.
fn winding(surface: &Curved, ring: &[[f64; 3]]) -> i64 {
    let mut total = 0.0;
    for k in 0..ring.len() {
        let mut step = surface.angle(ring[(k + 1) % ring.len()]) - surface.angle(ring[k]);
        if step > std::f64::consts::PI {
            step -= std::f64::consts::TAU;
        } else if step <= -std::f64::consts::PI {
            step += std::f64::consts::TAU;
        }
        total += step;
    }
    (total / std::f64::consts::TAU).round() as i64
}

/// The area that a closed curve on `surface` encloses once the surface is unrolled into the plane of the angle about its axis
/// and the height along it (for a torus and a sphere, the angle round the tube and the latitude), signed by the way the
/// curve runs; none when it goes round in either.
fn unrolled_area(surface: &Curved, ring: &[[f64; 3]]) -> Option<f64> {
    let wrap = |d: f64| d - std::f64::consts::TAU * (d / std::f64::consts::TAU).round();
    let major = match surface {
        Curved::Torus(t) => Some(t.major),
        Curved::Sphere(_) => Some(0.0),
        _ => None,
    };
    let at = |p: [f64; 3]| {
        let (h, rho) = surface.profile(p);
        (surface.angle(p), major.map_or(h, |m| h.atan2(rho - m)))
    };
    let (mut u, mut v, mut twice) = (0.0, 0.0, 0.0);
    for k in 0..ring.len() {
        let (from, to) = (at(ring[k]), at(ring[(k + 1) % ring.len()]));
        let (du, dv) = (wrap(to.0 - from.0), to.1 - from.1);
        let dv = if major.is_some() { wrap(dv) } else { dv };
        twice += u * dv - v * du;
        (u, v) = (u + du, v + dv);
    }
    // (a height adds up to nothing round a closed curve, an angle to a whole number of turns)
    (u.abs() < std::f64::consts::PI && v.abs() < std::f64::consts::PI).then_some(twice / 2.0)
}

/// The order of the loops of a curved patch, the outline first, when they are an outline and its holes: no two loops that
/// enclose something run the same way (the pieces of a face that is in two have an outline each, the holes in one run
/// against it), and the outline is the one that encloses the most.
fn outline_and_holes(surface: &Curved, loops: &[Vec<[f64; 3]>]) -> Option<Vec<usize>> {
    let areas: Vec<f64> = loops
        .iter()
        .map(|l| unrolled_area(surface, l))
        .collect::<Option<_>>()?;
    let mut order: Vec<usize> = (0..areas.len()).collect();
    order.sort_by(|&a, &b| areas[b].abs().total_cmp(&areas[a].abs()));
    order[1..]
        .iter()
        .all(|&k| areas[k] * areas[order[0]] < 0.0)
        .then_some(order)
}

/// The angle of `p` round the tube of `surface`, a torus: at the centre of the tube, from the plane of its ring (0 for any
/// other surface).
pub(crate) fn tube_angle(surface: &Curved, p: [f64; 3]) -> f64 {
    let Curved::Torus(torus) = surface else {
        return 0.0;
    };
    let (h, rho) = surface.profile(p);
    h.atan2(rho - torus.major)
}

/// How many times a closed curve goes round the tube of `surface`, a torus: the turns of its angle at the centre of the tube
/// (none for any other surface).
fn tube_winding(surface: &Curved, ring: &[[f64; 3]]) -> i64 {
    if !matches!(surface, Curved::Torus(_)) {
        return 0;
    }
    let mut total = 0.0;
    for k in 0..ring.len() {
        let mut step =
            tube_angle(surface, ring[(k + 1) % ring.len()]) - tube_angle(surface, ring[k]);
        if step > std::f64::consts::PI {
            step -= std::f64::consts::TAU;
        } else if step <= -std::f64::consts::PI {
            step += std::f64::consts::TAU;
        }
        total += step;
    }
    (total / std::f64::consts::TAU).round() as i64
}

/// How far `p` is from the circle about `axis` through `centre`: its distance from the plane of the circle
/// and from the circle in that plane, together.
pub(crate) fn off_circle(p: [f64; 3], centre: [f64; 3], axis: [f64; 3], radius: f64) -> f64 {
    let from_centre = sub(p, centre);
    let along = dot(from_centre, axis);
    let round = norm(sub(from_centre, axis.map(|x| x * along)));
    along.hypot(round - radius)
}

/// How far a curve is from the surfaces on its two `sides`, at the points that it is sampled at.
fn off_curve(curve: &BSpline, sides: &[Side; 2]) -> f64 {
    let samples = 4 * curve.points.len();
    (0..=samples)
        .flat_map(|k| {
            let at = curve.point(k as f64 / samples as f64);
            sides.map(|side| side.distance(at).abs())
        })
        .fold(0.0, f64::max)
}

/// How many times points are put halfway between the corners of a crossing curve
/// ([`crossing_curve`]): each round halves the step, and a cubic through the points is off the
/// curve by a sixteenth.
const MIDPOINT_ROUNDS: usize = 3;

/// `through` with a point halfway between every two, taken onto every one of `planes` and
/// `surfaces` (a halfway point that does not converge is left out).
fn with_midpoints(
    through: &[[f64; 3]],
    planes: &[Plane],
    surfaces: &[&Curved],
    tolerance: f64,
) -> Vec<[f64; 3]> {
    let mut dense = Vec::with_capacity(2 * through.len());
    for pair in through.windows(2) {
        dense.push(pair[0]);
        let halfway = std::array::from_fn(|i| 0.5 * (pair[0][i] + pair[1][i]));
        dense.extend(project_onto(halfway, planes, surfaces, tolerance));
    }
    dense.extend(through.last());
    dense
}

/// The B-spline through `through` (corners that lie on both `sides`) and how far it is from them.
///
/// The corners of a coarse mesh are far apart (a fillet in facets of nine degrees: a cubic through
/// them is 4.6e-5 mm off the mitre it follows, more than the tolerance of the file, and the face
/// went back to triangles), and the curve between them is what the surfaces say it is. Where the
/// curve through the corners is farther than `limit`, points on the surfaces halfway between them
/// are added, up to [`MIDPOINT_ROUNDS`] times; a curve that is within `limit` at once is the one it
/// always was.
fn crossing_curve(
    mut through: Vec<[f64; 3]>,
    (planes, surfaces): (&[Plane], &[&Curved]),
    sides: &[Side; 2],
    (tolerance, limit): (f64, f64),
) -> Option<(BSpline, f64)> {
    let miss = |p: [f64; 3]| {
        sides
            .iter()
            .map(|s| s.distance(p).abs())
            .fold(0.0, f64::max)
    };
    let ends = if through.first() != through.last() {
        meeting_ends(sides, &through)
    } else {
        [None; 2]
    };
    for round in 0.. {
        // Thinned to a quarter of the tolerance: the file declares four times the largest distance
        // of anything from its surface, and the curves are most of what it has to say.
        let curve = BSpline::thinned(&through, &miss, tolerance / 4.0, ends)?;
        let worst = off_curve(&curve, sides);
        if worst <= limit || round == MIDPOINT_ROUNDS {
            return Some((curve, worst));
        }
        through = with_midpoints(&through, planes, surfaces, tolerance);
    }
    None
}

/// Turns the chain that `chain` holds, which is a closed curve where two surfaces meet and no
/// circle or line (the rim of a hole drilled across a cylinder, the ellipse where a plane cuts
/// it), into one edge: a B-spline through its corners taken onto both surfaces.
///
/// The corners lie on both, so the curve is as exact as the corners are. It starts where the
/// surface that it goes round starts its circles (at angle 0 about its axis), so that a face that
/// goes all round has a seam that is a line along the axis; with a start that is no corner of the
/// mesh, a new vertex (as for the circles).
fn crossing_segment(
    cx: &Context,
    sides: [Side; 2],
    (tolerance, limit): (f64, f64),
    chain: &mut Chain,
    segments: &mut Segments,
) -> bool {
    let count = chain.vertices.len();
    if chain.vertices.first() != chain.vertices.last() {
        return open_crossing_segment(cx, sides, (tolerance, limit), chain, segments);
    }
    if count < 2 * spline::MIN_POINTS {
        return false;
    }
    let planes: Vec<Plane> = sides
        .iter()
        .filter_map(|s| match s {
            Side::Plane(plane) => Some(**plane),
            Side::Curved(_) => None,
        })
        .collect();
    let surfaces: Vec<&Curved> = sides
        .iter()
        .filter_map(|s| match s {
            Side::Curved(surface) => Some(*surface),
            Side::Plane(_) => None,
        })
        .collect();
    // Every corner of the chain, on both surfaces.
    let mut ring: Vec<[f64; 3]> = Vec::with_capacity(count - 1);
    for &v in &chain.vertices[..count - 1] {
        let at = cx.positions[v as usize];
        let Some(p) = corner_on(at, &sides, (&planes, &surfaces), (tolerance, limit)) else {
            return false;
        };
        ring.push(p);
    }
    // The surface the curve goes round, if there is one; two that it goes round are no hole.
    let mut owner: Option<&Curved> = None;
    for &surface in &surfaces {
        if matches!(surface, Curved::Extrusion(_)) {
            return false;
        }
        match winding(surface, &ring) {
            0 => {}
            1 | -1 if owner.is_none() => owner = Some(surface),
            _ => return false,
        }
    }
    // Where it starts, and the points in order from there.
    let m = ring.len();
    let (start, mut through) = if let Some(surface) = owner {
        let angles: Vec<f64> = ring.iter().map(|&p| surface.angle(p)).collect();
        // The step from corner `j` to the next crosses angle 0 (not the one half way round).
        let Some(j) = (0..m).find(|&j| {
            let (a, b) = (angles[j], angles[(j + 1) % m]);
            (a <= 0.0) != (b <= 0.0) && (a - b).abs() < std::f64::consts::PI
        }) else {
            return false;
        };
        let (a, b) = (angles[j].abs(), angles[(j + 1) % m].abs());
        let t = if a + b > 0.0 { a / (a + b) } else { 0.5 };
        let (p, q) = (ring[j], ring[(j + 1) % m]);
        let guess: [f64; 3] = std::array::from_fn(|i| p[i] + t * (q[i] - p[i]));
        let side = cross(surface.axis(), surface.ref_dir());
        let half_plane = Plane {
            normal: side,
            offset: dot(side, surface.origin()),
        };
        let mut all_planes = planes.clone();
        all_planes.push(half_plane);
        let Some(start) = project_onto(guess, &all_planes, &surfaces, tolerance) else {
            return false;
        };
        // The corners from the one after the start round to the one before it, leaving out
        // one that is almost at the start.
        let gap = 0.02
            * (0..m)
                .map(|k| norm(sub(ring[(k + 1) % m], ring[k])))
                .sum::<f64>()
            / m as f64;
        let mut order: Vec<[f64; 3]> = vec![start];
        for k in 0..m {
            let c = ring[(j + 1 + k) % m];
            if norm(sub(c, start)) > gap {
                order.push(c);
            }
        }
        (start, order)
    } else {
        (ring[0], ring.clone())
    };
    through.push(start);
    let curved = crossing_curve(through, (&planes, &surfaces), &sides, (tolerance, limit));
    let Some((curve, worst)) = curved else {
        return false;
    };
    // How far the curve is from the surfaces on its two sides is `worst`.
    if worst > limit {
        return false;
    }
    segments.deviation = segments.deviation.max(worst);
    let id = (cx.mesh.vertices.len() + segments.extras.len()) as u32;
    segments.extras.push(start);
    let edge = segments.push([id, id], Curve::Spline(segments.splines.len() as u32));
    segments.splines.push(curve);
    for (index, &e) in chain.edges.iter().enumerate() {
        segments.of[e as usize] = edge;
        segments.forward[e as usize] = cx.topology.edges[e as usize][0] == chain.vertices[index];
    }
    true
}

/// As [`crossing_segment`] for a chain that is open: the curve where two surfaces meet from one
/// node to another (the arc of an ellipse where a tilted plane cuts part of a cylinder, which ends
/// against flat faces tangent to it): a B-spline through the corners of the chain taken onto both
/// surfaces, from the first to the last. Its ends are the vertices of the chain: where they are
/// placed the ends of the curve follow them (`BSpline::set_ends`).
fn open_crossing_segment(
    cx: &Context,
    sides: [Side; 2],
    (tolerance, limit): (f64, f64),
    chain: &mut Chain,
    segments: &mut Segments,
) -> bool {
    let count = chain.vertices.len();
    if count < spline::MIN_POINTS {
        return false;
    }
    let mut planes: Vec<Plane> = Vec::new();
    let mut surfaces: Vec<&Curved> = Vec::new();
    for side in &sides {
        match side {
            Side::Plane(plane) => planes.push(**plane),
            Side::Curved(Curved::Extrusion(_)) => return false,
            Side::Curved(surface) => surfaces.push(surface),
        }
    }
    let mut through: Vec<[f64; 3]> = Vec::with_capacity(count);
    for &v in &chain.vertices {
        let at = cx.positions[v as usize];
        let Some(p) = corner_on(at, &sides, (&planes, &surfaces), (tolerance, limit)) else {
            return false;
        };
        through.push(p);
    }
    let curved = crossing_curve(through, (&planes, &surfaces), &sides, (tolerance, limit));
    let Some((curve, worst)) = curved else {
        return false;
    };
    if worst > limit {
        return false;
    }
    segments.deviation = segments.deviation.max(worst);
    let ends = [chain.vertices[0], chain.vertices[count - 1]];
    let id = segments.push(ends, Curve::Spline(segments.splines.len() as u32));
    segments.splines.push(curve);
    for (index, &e) in chain.edges.iter().enumerate() {
        segments.of[e as usize] = id;
        segments.forward[e as usize] = cx.topology.edges[e as usize][0] == chain.vertices[index];
    }
    true
}

/// Is `curve` no farther than `limit` from the surfaces, as `off` measures it, at sixteen steps along it? A curve that
/// fitting adds is held to what fitting may add (`Regions::budget`, unbounded without fitting): a conic through two
/// corners a hundred millimetres apart came out 3.7e-2 mm off the cone in the middle, ten times its chord, and the
/// file declared that.
fn curve_within(curve: &BSpline, off: impl Fn([f64; 3]) -> f64, limit: f64) -> bool {
    (0..=16).all(|k| off(curve.point(f64::from(k) / 16.0)) <= limit)
}

/// The curve where `plane` cuts `surface` between two of its points `from` and `to`, as a
/// B-spline through the corners and points of the curve found along the way: each point
/// starts on the chord and is moved the least that puts it on both surfaces (Gauss-Newton on
/// the two distances), so it lands on the nearest point of the curve. `None` where that does
/// not converge, or the curve is not near its chord, or a point has slid along the chord by
/// more than a quarter of the way to the next: where the plane is all but tangent to the surface
/// the nearest point of the curve to a point that is off both by the noise is far along it, the
/// points change places and the spline through them doubles back on itself, a wire that
/// OpenCASCADE finds crossing itself. The chord stays what the edge is.
fn intersection_curve(
    surface: &Curved,
    plane: &Plane,
    from: [f64; 3],
    to: [f64; 3],
    tolerance: f64,
) -> Option<BSpline> {
    const STEPS: usize = 8;
    let reach = norm(sub(to, from));
    let along: [f64; 3] = std::array::from_fn(|i| (to[i] - from[i]) / reach);
    let mut points = vec![from];
    for k in 1..STEPS {
        let t = k as f64 / STEPS as f64;
        let on_chord: [f64; 3] = std::array::from_fn(|i| from[i] + t * (to[i] - from[i]));
        let mut q = on_chord;
        let mut converged = false;
        for _ in 0..40 {
            let (d1, d2) = (plane.distance(q), surface.distance(q));
            if d1.abs() <= 1e-3 * tolerance && d2.abs() <= 1e-3 * tolerance {
                converged = true;
                break;
            }
            let (g1, g2) = (plane.normal, surface.gradient(q)?);
            let (a, b, c) = (dot(g1, g1), dot(g1, g2), dot(g2, g2));
            let det = a * c - b * b;
            if det.abs() < 1e-9 {
                return None; // the two surfaces are tangent here
            }
            let (l1, l2) = ((c * d1 - b * d2) / det, (a * d2 - b * d1) / det);
            q = std::array::from_fn(|i| q[i] - l1 * g1[i] - l2 * g2[i]);
        }
        let moved = sub(q, on_chord);
        if !converged
            || norm(moved) > 0.25 * reach
            || dot(moved, along).abs() > 0.25 * reach / STEPS as f64
        {
            return None;
        }
        points.push(q);
    }
    points.push(to);
    let ends = meeting_ends(&[Side::Curved(surface), Side::Plane(plane)], &[from, to]);
    BSpline::interpolate_ending(&points, ends)
}

/// The seam of a surface that goes all round, between the points where two of its
/// circles start: a straight line on a cylinder or a cone, an arc of the circle of
/// the profile on a torus or a sphere. `inside` are points of the surface between
/// the two circles; the one farthest from both circles, along the profile, says
/// which of the two arcs it is.
fn seam_curve(
    surface: &Curved,
    p1: [f64; 3],
    p2: [f64; 3],
    inside: impl Iterator<Item = [f64; 3]>,
) -> Curve {
    let (centre, major, minor) = match surface {
        Curved::Cylinder(_) | Curved::Cone(_) | Curved::Extrusion(_) => return Curve::Line,
        Curved::Torus(t) => (t.centre, t.major, t.minor),
        Curved::Sphere(s) => (s.centre, 0.0, s.radius),
    };
    let (axis, ref_dir) = (surface.axis(), surface.ref_dir());
    // The circle of the profile at angle 0, in the plane of `ref_dir` and `axis`.
    let c: [f64; 3] = std::array::from_fn(|i| centre[i] + major * ref_dir[i]);
    let angle = |p: [f64; 3]| {
        let d = sub(p, c);
        dot(d, axis).atan2(dot(d, ref_dir))
    };
    let on_profile = |p: [f64; 3]| -> f64 {
        let (h, rho) = surface.profile(p);
        angle(std::array::from_fn(|i| {
            centre[i] + h * axis[i] + rho * ref_dir[i]
        }))
    };
    let (a1, a2) = (angle(p1), angle(p2));
    let apart = |x: f64, y: f64| {
        ((x - y + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI)
            .abs()
    };
    // The point farthest from both circles is in the middle of the face.
    let ah = inside
        .map(on_profile)
        .max_by(|&x, &y| {
            apart(x, a1)
                .min(apart(x, a2))
                .total_cmp(&apart(y, a1).min(apart(y, a2)))
        })
        .unwrap_or(a1);
    let sweep = (a2 - a1).rem_euclid(std::f64::consts::TAU);
    let toward = (ah - a1).rem_euclid(std::f64::consts::TAU);
    let normal = cross(ref_dir, axis);
    let normal = if toward <= sweep {
        normal
    } else {
        normal.map(|x| -x)
    };
    let d = sub(p1, c);
    let length = norm(d);
    Curve::Circle {
        centre: c,
        axis: normal,
        ref_dir: d.map(|x| x / length),
        radius: minor,
    }
}

/// The shortest distance between the segments `ab` and `cd`.
fn segment_gap(a: [f64; 3], b: [f64; 3], c: [f64; 3], d: [f64; 3]) -> f64 {
    let (u, v, w) = (sub(b, a), sub(d, c), sub(a, c));
    let (uu, uv, vv, uw, vw) = (dot(u, u), dot(u, v), dot(v, v), dot(u, w), dot(v, w));
    let (mut s, mut t) = (0.0, 0.0);
    if uu > 0.0 && vv > 0.0 {
        let denominator = uu * vv - uv * uv;
        if denominator > 1e-12 * uu * vv {
            s = ((uv * vw - vv * uw) / denominator).clamp(0.0, 1.0);
        }
        t = (uv * s + vw) / vv;
        if t < 0.0 {
            (t, s) = (0.0, (-uw / uu).clamp(0.0, 1.0));
        } else if t > 1.0 {
            (t, s) = (1.0, ((uv - uw) / uu).clamp(0.0, 1.0));
        }
    } else if uu > 0.0 {
        s = (-uw / uu).clamp(0.0, 1.0);
    } else if vv > 0.0 {
        t = (vw / vv).clamp(0.0, 1.0);
    }
    let p: [f64; 3] = std::array::from_fn(|i| a[i] + s * u[i]);
    let q: [f64; 3] = std::array::from_fn(|i| c[i] + t * v[i]);
    norm(sub(p, q))
}

/// The points of a loop along its edges (an arc, the intersection of a cone with a plane, a line): the corners (`at` gives
/// the place of a vertex of a segment) and between them the points along every curve, each chord named by its segment.
fn outline_points(
    ring: &[(u32, bool)],
    segments: &Segments,
    at: impl Fn(u32) -> [f64; 3],
) -> (Vec<[f64; 3]>, Vec<u32>) {
    let mut nodes = Vec::with_capacity(ring.len());
    let mut chords = Vec::with_capacity(ring.len());
    for &(segment, forward) in ring {
        let [a, b] = segments.ends[segment as usize];
        let curve = segments.curve[segment as usize];
        let samples = match curve {
            Curve::Line => 1,
            Curve::Spline(k) => 2 * segments.splines[k as usize].points.len(),
            Curve::Circle { .. } => 16,
        };
        let (p, q) = (at(a), at(b));
        // A circle runs counter-clockwise from the first end to the second (all round when they are one vertex): where it
        // starts and how far it goes, once for all its points.
        let (start, sweep, side) = match curve {
            Curve::Circle {
                centre,
                axis,
                ref_dir,
                ..
            } => {
                let side = cross(axis, ref_dir);
                let angle = |x: [f64; 3]| {
                    let d = sub(x, centre);
                    dot(d, side).atan2(dot(d, ref_dir))
                };
                let sweep = if a == b {
                    std::f64::consts::TAU
                } else {
                    (angle(q) - angle(p)).rem_euclid(std::f64::consts::TAU)
                };
                (angle(p), sweep, side)
            }
            _ => (0.0, 0.0, [0.0; 3]),
        };
        // The point at `t` (0 to 1) from `a` to `b`.
        let along = |t: f64| -> [f64; 3] {
            match curve {
                Curve::Line => std::array::from_fn(|k| p[k] + t * (q[k] - p[k])),
                Curve::Spline(i) => segments.splines[i as usize].point(t),
                Curve::Circle {
                    centre,
                    ref_dir,
                    radius,
                    ..
                } => {
                    let (sin, cos) = (start + t * sweep).sin_cos();
                    std::array::from_fn(|k| centre[k] + radius * (cos * ref_dir[k] + sin * side[k]))
                }
            }
        };
        nodes.push(at(if forward { a } else { b }));
        for j in 1..samples {
            let t = j as f64 / samples as f64;
            nodes.push(along(if forward { t } else { 1.0 - t }));
        }
        chords.extend(std::iter::repeat_n(segment, samples));
    }
    (nodes, chords)
}

/// Do two chords of a loop in the plane of `normal` that belong to different segments cross, each through the inside of the
/// other (more than `margin` from the line of the other at both ends)? Chords next to one another do not. Two curves of a
/// flat face that cross are a wire that crosses itself for OpenCASCADE (a thin neck between two parts of one cone), which
/// the chords between the corners of the face do not show.
fn chords_cross(nodes: &[[f64; 3]], segments: &[u32], normal: [f64; 3], margin: f64) -> bool {
    let n = nodes.len();
    // The distance of `p` from the line of the chord `a` to `b`, in the plane, with its side.
    let side = |a: [f64; 3], b: [f64; 3], p: [f64; 3]| {
        let along = sub(b, a);
        dot(normal, cross(along, sub(p, a))) / norm(along).max(f64::MIN_POSITIVE)
    };
    // Two chords that cross overlap along any axis: along the one the loop is longest in, with the chords sorted by where
    // they begin, each is compared with those that begin before it ends and not with all of them (the loops of a part
    // with many curves have thousands of chords).
    let length = |k: usize| {
        let (lo, hi) = nodes.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| {
            (lo.min(p[k]), hi.max(p[k]))
        });
        hi - lo
    };
    let axis = (0..3)
        .max_by(|&p, &q| length(p).total_cmp(&length(q)))
        .unwrap_or(0);
    let span = |i: usize| {
        let (a, b) = (nodes[i][axis], nodes[(i + 1) % n][axis]);
        (a.min(b), a.max(b))
    };
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&i, &j| span(i).0.total_cmp(&span(j).0));
    for (k, &x) in order.iter().enumerate() {
        let end = span(x).1;
        for &y in &order[k + 1..] {
            if span(y).0 > end {
                break;
            }
            let (i, j) = (x.min(y), x.max(y));
            if j < i + 2 || (i == 0 && j == n - 1) || segments[i] == segments[j] {
                continue;
            }
            let (a, b) = (nodes[i], nodes[(i + 1) % n]);
            let (c, d) = (nodes[j], nodes[(j + 1) % n]);
            let across =
                |s: f64, t: f64| s.abs() > margin && t.abs() > margin && (s < 0.0) != (t < 0.0);
            if across(side(a, b, c), side(a, b, d)) && across(side(c, d, a), side(c, d, b)) {
                return true;
            }
        }
    }
    false
}

/// The most nodes of a loop whose chords are compared two by two (the comparison is quadratic).
const MAX_TOUCH_NODES: usize = 1024;

/// Does a loop whose corners are `nodes` touch or cross itself, or turn back on itself at a corner: two
/// of its chords that are not neighbours within `tolerance` of one another, a chord that folds back onto
/// the one before it? Chords that only a few as short as the noise lie between are neighbours, the two
/// runs of a seam lie one on the other by design, and the chord of an arc or a curve is no edge (`segments`:
/// for every chord the segment it belongs to, or `None` where the edge is no line). Such a loop is no
/// outline of a face: OpenCASCADE finds the wire crossing itself.
fn loop_touches_itself(nodes: &[[f64; 3]], segments: &[Option<u32>], tolerance: f64) -> bool {
    let n = nodes.len();
    if !(3..=MAX_TOUCH_NODES).contains(&n) {
        return false;
    }
    let chord = |i: usize| (nodes[i % n], nodes[(i + 1) % n]);
    let length: Vec<f64> = (0..n)
        .map(|i| {
            let (a, b) = chord(i);
            norm(sub(b, a))
        })
        .collect();
    let total: f64 = length.iter().sum();
    // Where the chords are: two that are more than the tolerance apart along an axis (with room for the rounding of the
    // distance) are not measured against each other.
    let reach = tolerance + 1e-9 * nodes.iter().flatten().fold(0.0f64, |m, x| m.max(x.abs()));
    let boxes: Vec<[[f64; 2]; 3]> = (0..n)
        .map(|i| {
            let (a, b) = chord(i);
            std::array::from_fn(|k| [a[k].min(b[k]), a[k].max(b[k])])
        })
        .collect();
    let apart = |i: usize, j: usize| {
        (0..3).any(|k| {
            boxes[i][k][0] - boxes[j][k][1] > reach || boxes[j][k][0] - boxes[i][k][1] > reach
        })
    };
    for i in 0..n {
        let (a, b) = chord(i);
        let (_, c) = chord(i + 1);
        // The next chord runs back along this one, or this one along the next.
        if segments[i].is_some()
            && segments[(i + 1) % n].is_some()
            && segments[i] != segments[(i + 1) % n]
            && dot(sub(b, a), sub(c, b)) < 0.0
            && (segment_gap(a, b, c, c) <= tolerance || segment_gap(b, c, a, a) <= tolerance)
        {
            return true;
        }
        // The chords between chord `i` and chord `j`, and those the other way round.
        let mut between = 0.0;
        for j in i + 2..n {
            between += length[j - 1];
            if i == 0 && j == n - 1 {
                continue;
            }
            let around = total - between - length[i] - length[j];
            if segments[i].is_none()
                || segments[j].is_none()
                || segments[i] == segments[j]
                || between.min(around) <= 2.0 * tolerance
            {
                continue;
            }
            if apart(i, j) {
                continue;
            }
            let (c, d) = chord(j);
            if segment_gap(a, b, c, d) <= tolerance {
                return true;
            }
        }
    }
    false
}

/// How wide every curved region is (by its place in `Regions::curved`): twice its area over the length of its
/// boundary, so that a strip is as wide as it is across. A surface with no boundary has no width to speak of.
fn curved_widths(cx: &Context, regions: &Regions) -> Vec<f64> {
    let planes = regions.planes.len();
    let mut area = vec![0.0; regions.curved.len()];
    let mut boundary = vec![0.0; regions.curved.len()];
    for (t, corners) in cx.mesh.triangles.iter().enumerate() {
        let r = regions.region_of[t];
        if regions.is_curved(r) {
            let [a, b, c] = corners.map(|v| cx.positions[v as usize]);
            area[r as usize - planes] += norm(cross(sub(b, a), sub(c, a))) / 2.0;
        }
    }
    for (e, &[x, y]) in cx.topology.edge_triangles.iter().enumerate() {
        let (rx, ry) = (regions.region_of[x as usize], regions.region_of[y as usize]);
        if rx != ry {
            let [p, q] = cx.topology.edges[e];
            let length = norm(sub(cx.positions[p as usize], cx.positions[q as usize]));
            for r in [rx, ry] {
                if regions.is_curved(r) {
                    boundary[r as usize - planes] += length;
                }
            }
        }
    }
    area.iter()
        .zip(&boundary)
        .map(|(a, p)| if *p > 0.0 { 2.0 * a / p } else { f64::INFINITY })
        .collect()
}

/// How far the line through `centre` along `axis` is from a triangle: nothing where it goes through it.
fn axis_gap(triangle: [[f64; 3]; 3], centre: [f64; 3], axis: [f64; 3]) -> f64 {
    // Seen along the axis the line is the origin of a plane and the triangle a triangle of it.
    let flat = triangle.map(|p| {
        let q = sub(p, centre);
        let along = dot(q, axis);
        std::array::from_fn(|i| q[i] - along * axis[i])
    });
    let turn = |a: [f64; 3], b: [f64; 3]| dot(cross(sub(b, a), a.map(|x| -x)), axis);
    let sides = [
        turn(flat[0], flat[1]),
        turn(flat[1], flat[2]),
        turn(flat[2], flat[0]),
    ];
    if sides.iter().all(|&s| s >= 0.0) || sides.iter().all(|&s| s <= 0.0) {
        return 0.0;
    }
    (0..3)
        .map(|i| segment_gap([0.0; 3], [0.0; 3], flat[i], flat[(i + 1) % 3]))
        .fold(f64::INFINITY, f64::min)
}

/// Which curved regions are a torus whose axis goes through a triangle of it, or within `within` of one: its tube touches
/// the axis there, a pinch narrower than what the file declares, which OpenCASCADE finds degenerate once the face is
/// meshed (a corner blend that fitting finds with a major radius a few microns over the minor one, and a wide cap lets
/// through; one that is a dome round a point of its axis has no corner near it, only a triangle that the axis goes through).
fn pinched(cx: &Context, regions: &Regions, within: f64) -> Vec<bool> {
    let mut near = vec![false; regions.curved.len()];
    for (t, corners) in cx.mesh.triangles.iter().enumerate() {
        let r = regions.region_of[t];
        if !regions.is_curved(r) {
            continue;
        }
        let k = r as usize - regions.planes.len();
        if let Curved::Torus(torus) = &regions.curved[k] {
            near[k] |= axis_gap(
                corners.map(|v| cx.positions[v as usize]),
                torus.centre,
                torus.axis,
            ) < within;
        }
    }
    near
}

fn attempt(cx: &Context, regions: &Regions, split: &[Curved]) -> Result<Attempt, String> {
    let (mesh, topology) = (cx.mesh, cx.topology);
    let region = &regions.region_of;
    let tolerance = regions.tolerance;
    let reach = MAX_MOVE * tolerance;
    let exact = cx.exact;
    let triangles = mesh.triangles.len();
    let vertices = mesh.vertices.len();
    let edge_count = topology.edges.len();
    let region_count = regions.count();
    let mut bad = vec![false; region_count];
    let mut any_bad = false;

    // Which edges separate two faces, and what each vertex touches.
    let mut boundary = vec![false; edge_count];
    let mut degree = vec![0u32; vertices];
    let mut forced = vec![false; vertices];
    let mut held = vec![[NONE; 2]; vertices];
    for (e, &[low, high]) in topology.edges.iter().enumerate() {
        let [a, b] = topology.edge_triangles[e];
        let (ra, rb) = (region[a as usize], region[b as usize]);
        if ra == FREE || rb == FREE {
            forced[low as usize] = true;
            forced[high as usize] = true;
        }
        if ra != FREE && ra == rb {
            continue; // inside a region: the edge disappears
        }
        boundary[e] = true;
        for v in [low as usize, high as usize] {
            if degree[v] < 2 {
                held[v][degree[v] as usize] = e as u32;
            }
            degree[v] += 1;
        }
    }
    // A node is where faces meet in a corner or a triangle stands alone.
    let mut is_node: Vec<bool> = (0..vertices)
        .map(|v| degree[v] > 0 && (forced[v] || degree[v] != 2))
        .collect();

    // Chains of boundary edges between nodes become segments: straight lines,
    // or the circles and arcs where a cylinder meets a plane across its axis.
    let mut segments = Segments {
        ends: Vec::new(),
        curve: Vec::new(),
        of: vec![NONE; edge_count],
        forward: vec![true; edge_count],
        extras: Vec::new(),
        splines: Vec::new(),
        deviation: 0.0,
    };
    let mut chain = Chain::default();
    // The flat regions that are no more than two triangles: the quads of a tessellated fillet.
    let mut facets = vec![false; regions.planes.len()];
    let mut facet_triangles: Vec<Vec<u32>> = vec![Vec::new(); regions.planes.len()];
    if regions.chords {
        let mut count = vec![0u32; regions.planes.len()];
        for &r in region.iter() {
            if (r as usize) < count.len() {
                count[r as usize] += 1;
            }
        }
        for (flag, &n) in facets.iter_mut().zip(&count) {
            *flag = n <= MAX_FACET_TRIANGLES;
        }
        for (t, &r) in region.iter().enumerate() {
            if (r as usize) < facets.len() && facets[r as usize] {
                facet_triangles[r as usize].push(t as u32);
            }
        }
    }
    // The straight edges between a cone and a plane: (segment, cone, plane). They are
    // exact where the plane is tangent to the cone, and a chord of a conic where it cuts it.
    let mut cone_lines: Vec<(u32, u32, u32)> = Vec::new();
    // The straight edges where a curved face ends against what no exact edge is known for:
    // (segment, the curved region, what is across: a plane, a curved region or `FREE`).
    let mut chord_lines: Vec<(u32, u32, u32)> = Vec::new();
    // The circles and free-form curves that were found: (segment, the curved region, what is across).
    let mut curves: Vec<(u32, u32, u32)> = Vec::new();
    // The edge of `chain` as the curve where the curved region `c` and what is across it cross: says whether there is one.
    let crossing_of = |c: u32, other: u32, chain: &mut Chain, segments: &mut Segments| {
        let across = if regions.is_curved(other) {
            Side::Curved(regions.curved(other))
        } else {
            Side::Plane(&regions.planes[other as usize])
        };
        let sides = [Side::Curved(regions.curved(c)), across];
        // Two surfaces that graze one another along the chain (the neighbouring pieces
        // of one fillet that fitting found) have no curve of their own to speak of: the
        // corners put on both of them slide along them. Their edge is the chords.
        let grazing = regions.fit && grazes(cx, chain, &sides);
        !grazing && crossing_segment(cx, sides, (tolerance, regions.budget), chain, segments)
    };
    for (e, &on_boundary) in boundary.iter().enumerate() {
        if !on_boundary || segments.of[e] != NONE {
            continue;
        }
        let [low, high] = topology.edges[e];
        let [ta, tb] = topology.edge_triangles[e];
        let (ra, rb) = (region[ta as usize], region[tb as usize]);
        let mut cone_border = None;
        let mut chord_border = None;
        if let Some(c) = [ra, rb].into_iter().find(|&r| regions.is_curved(r)) {
            let other = if ra == c { rb } else { ra };
            match classify(regions, &facets, c, other) {
                Boundary::Circle(owner) => {
                    chain.collect(e as u32, topology, &held, &is_node);
                    let (own, across) = if owner == c {
                        let across = if regions.is_curved(other) {
                            Across::Curved(regions.curved(other))
                        } else {
                            Across::Plane(&regions.planes[other as usize])
                        };
                        (regions.curved(c), across)
                    } else {
                        (regions.curved(other), Across::Curved(regions.curved(c)))
                    };
                    if circle_segment(
                        cx,
                        own,
                        across,
                        (tolerance, regions.budget, regions.bands),
                        &mut chain,
                        &is_node,
                        &mut segments,
                    ) {
                        curves.push((segments.curve.len() as u32 - 1, c, other));
                        continue;
                    }
                    if regions.chords {
                        // Not a circle after all (the vertices of the exporter lie off it, or the plane is a few
                        // ten-thousandths of a radian off square to the axis, so that the faces meet along an ellipse
                        // that no circle is within the limit of): the curve where they cross, and the chords of the
                        // chain where they have none.
                        if crossing_of(c, other, &mut chain, &mut segments) {
                            curves.push((segments.curve.len() as u32 - 1, c, other));
                            continue;
                        }
                        chord_border = Some((c, other));
                    } else {
                        // Give both surfaces up, and mark the chain so that it is not looked at
                        // again.
                        bad[c as usize] = true;
                        if regions.is_curved(other) {
                            bad[other as usize] = true;
                        }
                        any_bad = true;
                        let id = segments.push([low, high], Curve::Line);
                        for &edge in &chain.edges {
                            segments.of[edge as usize] = id;
                        }
                        continue;
                    }
                }
                Boundary::Profile => {
                    chain.collect(e as u32, topology, &held, &is_node);
                    let Curved::Extrusion(wall) = regions.curved(c) else {
                        unreachable!("only a free-form wall has a profile");
                    };
                    let plane = &regions.planes[other as usize];
                    if !profile_segment(cx, wall, plane, tolerance, &mut chain, &mut segments) {
                        bad[c as usize] = true;
                        any_bad = true;
                        let id = segments.push([low, high], Curve::Line);
                        for &edge in &chain.edges {
                            segments.of[edge as usize] = id;
                        }
                    }
                    continue;
                }
                Boundary::Crossing => {
                    chain.collect(e as u32, topology, &held, &is_node);
                    if crossing_of(c, other, &mut chain, &mut segments) {
                        curves.push((segments.curve.len() as u32 - 1, c, other));
                        continue;
                    }
                    if regions.chords {
                        // An open chain (the miter of two fillets), or one that is no closed
                        // curve of its own: the chords of the chain.
                        chord_border = Some((c, other));
                    } else {
                        bad[c as usize] = true;
                        if regions.is_curved(other) {
                            bad[other as usize] = true;
                        }
                        any_bad = true;
                        let id = segments.push([low, high], Curve::Line);
                        for &edge in &chain.edges {
                            segments.of[edge as usize] = id;
                        }
                        continue;
                    }
                }
                Boundary::Line => {
                    cone_border = cone_plane_border(regions, c, other);
                    // A plane that cuts a cone along a curve (the rim of a chamfer in a flat face) is one edge, the curve
                    // where the two cross, and not a B-spline for every chord of the mesh that is left of it below.
                    if cone_border.is_some() && regions.chords && !facets[other as usize] {
                        chain.collect(e as u32, topology, &held, &is_node);
                        chain.points.clear();
                        chain
                            .points
                            .extend(chain.vertices.iter().map(|&v| cx.positions[v as usize]));
                        if straight_cuts(&chain.points, tolerance).len() > 2
                            && crossing_of(c, other, &mut chain, &mut segments)
                        {
                            curves.push((segments.curve.len() as u32 - 1, c, other));
                            continue;
                        }
                    }
                }
                Boundary::Chords => chord_border = Some((c, other)),
                Boundary::Unsupported => {
                    bad[c as usize] = true;
                    if regions.is_curved(other) {
                        bad[other as usize] = true;
                    }
                    any_bad = true;
                }
            }
        }
        if is_node[low as usize] && is_node[high as usize] {
            let id = segments.push([low, high], Curve::Line);
            segments.of[e] = id;
            if let Some((c, plane)) = cone_border {
                cone_lines.push((id, c, plane));
            }
            if let Some((c, across)) = chord_border {
                chord_lines.push((id, c, across));
            }
            continue;
        }
        chain.collect(e as u32, topology, &held, &is_node);
        if chain.vertices.first() == chain.vertices.last() {
            is_node[chain.vertices[0] as usize] = true; // a loop with no corner
        }
        chain.points.clear();
        chain
            .points
            .extend(chain.vertices.iter().map(|&v| cx.positions[v as usize]));
        for pair in straight_cuts(&chain.points, tolerance).windows(2) {
            let (from, to) = (pair[0], pair[1]);
            let ends = [chain.vertices[from], chain.vertices[to]];
            let id = segments.push(ends, Curve::Line);
            if let Some((c, plane)) = cone_border {
                cone_lines.push((id, c, plane));
            }
            if let Some((c, across)) = chord_border {
                chord_lines.push((id, c, across));
            }
            is_node[ends[0] as usize] = true;
            is_node[ends[1] as usize] = true;
            for index in from..to {
                let edge = chain.edges[index] as usize;
                segments.of[edge] = id;
                segments.forward[edge] = topology.edges[edge][0] == chain.vertices[index];
            }
        }
    }
    if any_bad {
        return Ok(Attempt::Demote(bad, Vec::new(), Vec::new(), f64::INFINITY));
    }

    // The loops that bound each region, found by walking round its triangles.
    let mut buffer: Vec<(u32, bool)> = Vec::new();
    let mut raw: Vec<RawLoop> = Vec::new();
    let mut visited = vec![false; 3 * triangles];
    let mut corners: Vec<[f64; 3]> = Vec::new();
    for t in 0..triangles {
        let r = region[t];
        if r == FREE {
            continue;
        }
        for k in 0..3 {
            if !boundary[topology.sides[t][k].0 as usize] || visited[3 * t + k] {
                continue;
            }
            let first = buffer.len();
            corners.clear();
            let mut current = (t, k);
            let mut steps = 0usize;
            loop {
                visited[3 * current.0 + current.1] = true;
                let (e, along) = topology.sides[current.0][current.1];
                let segment = segments.of[e as usize];
                if buffer.len() == first || buffer[buffer.len() - 1].0 != segment {
                    buffer.push((segment, along == segments.forward[e as usize]));
                }
                corners.push(cx.positions[mesh.triangles[current.0][current.1] as usize]);
                let Some(next) = next_half_edge(topology, &boundary, current, triangles) else {
                    return Err("the boundary of a face could not be followed".into());
                };
                current = next;
                if current == (t, k) {
                    break;
                }
                steps += 1;
                if steps > 3 * triangles {
                    return Err("the boundary of a face does not close".into());
                }
            }
            // A loop that started inside a segment ends inside it too.
            if buffer.len() - first > 1 && buffer[first].0 == buffer[buffer.len() - 1].0 {
                buffer.pop();
            }
            let mut area = [0.0; 3];
            for i in 1..corners.len().saturating_sub(1) {
                let c = cross(sub(corners[i], corners[0]), sub(corners[i + 1], corners[0]));
                area = [area[0] + c[0], area[1] + c[1], area[2] + c[2]];
            }
            raw.push(RawLoop {
                region: r,
                first,
                len: buffer.len() - first,
                area,
            });
        }
    }

    // Where the nodes go: onto the surfaces of the regions that meet there.
    let mut touch_start = vec![0u32; vertices + 1];
    let visit_regions = |action: &mut dyn FnMut(usize, u32)| {
        for (e, &[low, high]) in topology.edges.iter().enumerate() {
            if !boundary[e] {
                continue;
            }
            for t in topology.edge_triangles[e] {
                let r = region[t as usize];
                if r == FREE {
                    continue;
                }
                for v in [low as usize, high as usize] {
                    if is_node[v] {
                        action(v, r);
                    }
                }
            }
        }
    };
    visit_regions(&mut |v, _| touch_start[v + 1] += 1);
    for v in 0..vertices {
        touch_start[v + 1] += touch_start[v];
    }
    let mut cursor = touch_start.clone();
    let mut touch_list = vec![0u32; touch_start[vertices] as usize];
    visit_regions(&mut |v, r| {
        touch_list[cursor[v] as usize] = r;
        cursor[v] += 1;
    });

    // How far a corner on the boundary of a surface may lie from it (`Regions::boundary_tolerance`),
    // and never more than what fitting was allowed to add (`Regions::budget`).
    let ceiling = regions.boundary_tolerance.min(regions.budget);
    // A face that took units in wide (`Regions::wide`) has corners as far off its surface as the limit they were taken
    // at, wherever they are along its edge (it keeps the surface of one of the pieces that the units joined, and the
    // units themselves may go back): the budget caps them like any other corner.
    let wide_ceiling = regions.wide_limit.min(regions.budget).max(ceiling);
    let mut brep_id = vec![NONE; vertices];
    let mut deviation = 0.0f64;
    // The same for the planes alone, and for the corners of each curved face (what a face that keeps only some of its
    // units takes out of the declared uncertainty with the corners of the units it gives back).
    let mut plane_deviation = 0.0f64;
    let mut corner_deviation = vec![0.0f64; regions.curved.len()];
    // How far each curved face is off the surfaces that meet it: its corners from all of them, its chords from the two
    // they run between.
    let mut own_deviation = vec![0.0f64; regions.curved.len()];
    let mut points: Vec<[f64; 3]> = Vec::new();
    let mut moved: Vec<bool> = Vec::new();
    let mut touching: Vec<u32> = Vec::new();
    let mut planes: Vec<Plane> = Vec::new();
    let mut curved: Vec<Curved> = Vec::new();
    for v in 0..vertices {
        if !is_node[v] {
            continue;
        }
        brep_id[v] = points.len() as u32;
        touching.clear();
        touching
            .extend_from_slice(&touch_list[touch_start[v] as usize..touch_start[v + 1] as usize]);
        touching.sort_unstable();
        touching.dedup();
        if touching.is_empty() {
            points.push(*topology.snapped[v].get_or_init(|| mesh.vertices[v].map(snap)));
            moved.push(false);
        } else {
            planes.clear();
            curved.clear();
            for &r in &touching {
                if regions.is_curved(r) {
                    curved.push(regions.curved(r).clone());
                } else {
                    planes.push(regions.planes[r as usize]);
                }
            }
            // No corner moves farther than a vertex did in the search without fitting (`Regions::reach`).
            let mut at = place_on(
                cx.positions[v],
                &planes,
                &curved,
                tolerance.min(regions.reach / MAX_MOVE),
                exact,
                regions.bands,
            );
            // A curved surface may take its corner past the box of the mesh by a hair (it bulges between the last
            // triangles): the corner comes back to the box when that leaves it within what a corner may be off its
            // surfaces (below), and the faces go back only when it does not.
            if regions.chords
                && !curved.is_empty()
                && let Some((low, high)) = cx.bounds
            {
                let inside: [f64; 3] = std::array::from_fn(|i| at[i].clamp(low[i], high[i]));
                if inside != at
                    && curved.iter().all(|s| s.distance(inside).abs() <= ceiling)
                    && planes
                        .iter()
                        .all(|p| p.distance(inside).abs() <= regions.budget)
                {
                    at = inside;
                }
            }
            let mut worst = 0.0f64;
            for plane in &planes {
                deviation = deviation.max(plane.distance(at).abs());
                plane_deviation = plane_deviation.max(plane.distance(at).abs());
                worst = worst.max(plane.distance(at).abs());
            }
            for surface in &curved {
                deviation = deviation.max(surface.distance(at).abs());
                worst = worst.max(surface.distance(at).abs());
            }
            for &r in &touching {
                if regions.is_curved(r) {
                    let k = r as usize - regions.planes.len();
                    corner_deviation[k] =
                        corner_deviation[k].max(regions.curved(r).distance(at).abs());
                    own_deviation[k] = own_deviation[k].max(worst);
                }
            }
            // A corner that could not be put on a curved surface within the limit of the
            // boundary (see `chords::boundary_limit`) is not on it: the face goes back. So does a
            // curved face at a corner that a plane is off by more than fitting may add. (A corner on a line of
            // contact may have come that far across the band of its double root: `contact::across_the_band`.)
            if regions.chords {
                let too_far = (norm(sub(at, cx.positions[v])) > regions.reach
                    && !crate::contact::on_contact_lines(at, &planes, &curved)
                    && !crate::contact::on_contact_rings(at, &planes, &curved))
                    || planes
                        .iter()
                        .any(|plane| plane.distance(at).abs() > regions.budget)
                    || cx.bounds.is_some_and(|(low, high)| {
                        (0..3).any(|i| at[i] > high[i] || at[i] < low[i])
                    });
                for &r in &touching {
                    let limit = if regions.wide.binary_search(&r).is_ok() {
                        wide_ceiling
                    } else {
                        ceiling
                    };
                    if regions.is_curved(r)
                        && (too_far || regions.curved(r).distance(at).abs() > limit)
                    {
                        bad[r as usize] = true;
                        any_bad = true;
                    }
                }
            }
            points.push(at);
            moved.push(true);
        }
    }
    // A corner of a curved face that lies farther off its surface than the vertices of the search without
    // fitting did (`Regions::reach`) takes the face back to triangles.
    if regions.reach.is_finite() {
        for (t, &r) in region.iter().enumerate() {
            if regions.is_curved(r)
                && mesh.triangles[t].iter().any(|&v| {
                    regions.curved(r).distance(cx.positions[v as usize]).abs() > regions.reach
                })
            {
                bad[r as usize] = true;
                any_bad = true;
            }
        }
    }
    // The vertices that are not corners of the mesh: where a full circle starts.
    for &p in &segments.extras {
        brep_id.push(points.len() as u32);
        points.push(p);
        moved.push(true);
    }

    // A curve whose ends were placed off it by more than fitting may add (`Regions::budget`) is no edge
    // of the two faces beside it.
    let mut owners = vec![[NONE; 2]; segments.ends.len()];
    for &(segment, c, other) in &curves {
        owners[segment as usize] = [c, other];
    }
    let mut give_up = |segment: usize, off: f64| {
        if off > regions.budget && owners[segment][0] != NONE {
            for r in owners[segment] {
                if regions.is_curved(r) {
                    bad[r as usize] = true;
                }
            }
            any_bad = true;
        }
    };
    // An open free-form curve runs from one vertex to the other, where they were placed: the
    // curve was made through the corners of the mesh, which the placing moved by a hair.
    for (segment, &[c, o]) in owners.iter().enumerate() {
        let [a, b] = segments.ends[segment];
        let (start, end) = (
            points[brep_id[a as usize] as usize],
            points[brep_id[b as usize] as usize],
        );
        match segments.curve[segment] {
            Curve::Spline(k) if a != b => {
                let aim = (c != NONE && o != NONE).then(|| {
                    let other = if regions.is_curved(o) {
                        Side::Curved(regions.curved(o))
                    } else {
                        Side::Plane(&regions.planes[o as usize])
                    };
                    [Side::Curved(regions.curved(c)), other]
                });
                let aim = aim.map_or([None; 2], |sides| meeting_ends(&sides, &[start, end]));
                let moved = segments.splines[k as usize].set_ends(start, end, aim);
                give_up(segment, moved);
                deviation = deviation.max(moved);
            }
            Curve::Circle {
                centre,
                axis,
                radius,
                ..
            } => give_up(
                segment,
                off_circle(start, centre, axis, radius).max(off_circle(end, centre, axis, radius)),
            ),
            _ => {}
        }
    }

    // The straight edges between a cone and a plane. Where the plane is tangent to the cone the
    // edge is a line of it and exact. Where it cuts it (the miter of two chamfers) the mesh has a
    // chord of the conic that the two make, which bows away from both in the middle by what the
    // mesh left out: the curve is found where it really runs, between the same two corners, and
    // written as a B-spline. A conic too close to its chord to matter stays a line.
    let mut chord_deviation = 0.0f64;
    for &(segment, c, plane) in &cone_lines {
        let [a, b] = segments.ends[segment as usize];
        let (pa, pb) = (
            points[brep_id[a as usize] as usize],
            points[brep_id[b as usize] as usize],
        );
        let (surface, flat) = (regions.curved(c), &regions.planes[plane as usize]);
        let middle: [f64; 3] = std::array::from_fn(|i| (pa[i] + pb[i]) / 2.0);
        let off = surface
            .distance(middle)
            .abs()
            .max(flat.distance(middle).abs());
        // The curve where the plane cuts the cone, if it is worth it: a conic that bows away from its chord by
        // more than half the width of the facet that the plane is (a flat region of two triangles: the quad of a
        // tessellated fillet) when the two all but touch, comes out through the far side of that face, and the
        // wire of the face crosses itself. The edge stays the chord.
        let conic = (off > tolerance)
            .then(|| intersection_curve(surface, flat, pa, pb, tolerance))
            .flatten()
            .filter(|curve| {
                if !(regions.fit && facets[plane as usize]) {
                    return true;
                }
                let (line, length) = (sub(pb, pa), norm(sub(pb, pa)));
                let away = |q: [f64; 3]| norm(cross(sub(q, pa), line)) / length;
                let width = facet_triangles[plane as usize]
                    .iter()
                    .flat_map(|&t| mesh.triangles[t as usize])
                    .map(|v| away(cx.positions[v as usize]))
                    .fold(0.0, f64::max);
                let bow = (1..16)
                    .map(|k| away(curve.point(f64::from(k) / 16.0)))
                    .fold(0.0, f64::max);
                bow <= 0.5 * width
            })
            .filter(|curve| {
                curve_within(
                    curve,
                    |p| surface.distance(p).abs().max(flat.distance(p).abs()),
                    regions.budget,
                )
            });
        if let Some(curve) = conic {
            for k in 0..=16 {
                let at = curve.point(k as f64 / 16.0);
                segments.deviation = segments
                    .deviation
                    .max(surface.distance(at).abs())
                    .max(flat.distance(at).abs());
            }
            segments.curve[segment as usize] = Curve::Spline(segments.splines.len() as u32);
            segments.splines.push(curve);
        } else {
            chord_deviation = chord_deviation.max(off);
            let k = c as usize - regions.planes.len();
            own_deviation[k] = own_deviation[k].max(off);
            // A face that has given units back is held to what the file declares without them (`Regions::held`), and
            // goes back whole where it is not.
            let held = regions.held.get(c as usize).copied().unwrap_or(false);
            if off > regions.budget || (held && off > regions.held_to) {
                bad[c as usize] = true;
                any_bad = true;
            }
        }
    }

    // The chords where a curved face ends against what no exact edge is known for. The corners
    // are on the surfaces (they were put there), the middle of a chord is as far from them as the
    // mesh leaves it; the file declares that, up to the limit of the boundary.
    // The sag of the facets of every curved region: how far the mesh itself lies from the surface.
    let mut sag = vec![0.0f64; regions.curved.len()];
    if !chord_lines.is_empty() {
        for (t, &r) in region.iter().enumerate() {
            if regions.is_curved(r) {
                let [a, b, c] = mesh.triangles[t].map(|v| cx.positions[v as usize]);
                let middle: [f64; 3] = std::array::from_fn(|i| (a[i] + b[i] + c[i]) / 3.0);
                let k = r as usize - regions.planes.len();
                sag[k] = sag[k].max(regions.curved[k].distance(middle).abs());
            }
        }
    }
    // How far every chord is off, and its limit.
    let base = if regions.wide_chords {
        regions.chord_base
    } else {
        ceiling.max(regions.chord_floor / chords::CHORD_CAP_OVER_BOUNDARY)
    };
    let planar = regions.planes.len();
    let mut checked: Vec<(f64, f64)> = Vec::new();
    for &(segment, c, across) in &chord_lines {
        let [a, b] = segments.ends[segment as usize];
        let (pa, pb) = (
            points[brep_id[a as usize] as usize],
            points[brep_id[b as usize] as usize],
        );
        let middle: [f64; 3] = std::array::from_fn(|i| (pa[i] + pb[i]) / 2.0);
        let mut off = regions.curved(c).distance(middle).abs();
        if regions.is_curved(across) {
            off = off.max(regions.curved(across).distance(middle).abs());
        } else if across != FREE {
            off = off.max(regions.planes[across as usize].distance(middle).abs());
        }
        chord_deviation = chord_deviation.max(off);
        for r in [c, across] {
            if regions.is_curved(r) {
                own_deviation[r as usize - planar] = own_deviation[r as usize - planar].max(off);
            }
        }
        let mut facets = sag[c as usize - planar];
        if regions.is_curved(across) {
            facets = facets.max(sag[across as usize - planar]);
        }
        let limit = chords::chord_limit_over(ceiling, base, facets).min(regions.budget);
        checked.push((off, limit));
        if off > limit && !regions.chord_units {
            bad[c as usize] = true;
            if regions.is_curved(across) {
                bad[across as usize] = true;
            }
            any_bad = true;
        }
    }
    // With `chord_units` the faces that have a chord off give back the units beside it (and those that then stand
    // beside loose triangles by an edge that is off, to the end), and what they keep is held to what the file declares
    // without their chords, so that it does not declare more than it would without the units that stay.
    let mut peeled: Vec<u32> = Vec::new();
    let mut touched: Vec<u32> = Vec::new();
    let mut rest = f64::INFINITY;
    if regions.chord_units {
        let mut held: Vec<bool> = (0..regions.count())
            .map(|r| regions.held.get(r).copied().unwrap_or(false))
            .collect();
        for (&(_, c, across), &(off, limit)) in chord_lines.iter().zip(&checked) {
            if off > limit {
                held[c as usize] = true;
                if regions.is_curved(across) {
                    held[across as usize] = true;
                }
            }
        }
        let is_held = |c: u32, across: u32| {
            held[c as usize] || (regions.is_curved(across) && held[across as usize])
        };
        let mut declared_without = plane_deviation.max(segments.deviation);
        for (k, &d) in corner_deviation.iter().enumerate() {
            if !held[planar + k] {
                declared_without = declared_without.max(d);
            }
        }
        for (&(_, c, across), &(off, _)) in chord_lines.iter().zip(&checked) {
            if !is_held(c, across) {
                declared_without = declared_without.max(off);
            }
        }
        let held_to = if regions.held_to.is_finite() {
            regions.held_to
        } else {
            declared_without
        };
        let mut off_segments = std::collections::HashSet::new();
        for (k, &(segment, c, across)) in chord_lines.iter().enumerate() {
            let (off, limit) = checked[k];
            if off
                > if is_held(c, across) {
                    limit.min(held_to)
                } else {
                    limit
                }
            {
                off_segments.insert(segment);
            }
        }
        if !off_segments.is_empty() {
            for (e, &segment) in segments.of.iter().enumerate() {
                if off_segments.contains(&segment) {
                    peeled.extend(
                        topology.edge_triangles[e]
                            .into_iter()
                            .filter(|&t| regions.is_curved(region[t as usize])),
                    );
                }
            }
        }
        // The corners of the units that stay are held to it too.
        for (t, &r) in region.iter().enumerate() {
            if regions.is_curved(r)
                && held[r as usize]
                && mesh.triangles[t].iter().any(|&v| {
                    brep_id[v as usize] != NONE
                        && regions
                            .curved(r)
                            .distance(points[brep_id[v as usize] as usize])
                            .abs()
                            > held_to
                })
            {
                peeled.push(t as u32);
            }
        }
        if !peeled.is_empty() {
            let limit =
                |k: usize| chords::chord_limit_over(ceiling, base, sag[k]).min(regions.budget);
            peeled = cascade(cx, regions, limit, &mut held, held_to, &peeled);
            touched = peeled.iter().map(|&t| region[t as usize]).collect();
            touched.sort_unstable();
            touched.dedup();
            // A face whose units that stay have more pieces, loops or pinched corners than it had is no outline for the
            // loops of the next round (`loop_touches_itself`, a loop that is not one): its smaller pieces go back too
            // when the largest alone has no more than it had, and the face goes back whole when not.
            let mut gone = vec![false; region.len()];
            for &t in &peeled {
                gone[t as usize] = true;
            }
            let mut triangles: Vec<Vec<u32>> = vec![Vec::new(); regions.count()];
            for (t, &r) in region.iter().enumerate() {
                if touched.binary_search(&r).is_ok() {
                    triangles[r as usize].push(t as u32);
                }
            }
            for &r in &touched {
                let of = &triangles[r as usize];
                let own = |t: u32| region[t as usize] == r;
                let kept = |t: u32| own(t) && !gone[t as usize];
                let before = outline_count(topology, of, own);
                if outline_count(topology, of, kept) <= before {
                    continue;
                }
                let smaller = minor_pieces(topology, of, kept);
                let aside: std::collections::HashSet<u32> = smaller.iter().copied().collect();
                if !smaller.is_empty()
                    && outline_count(topology, of, |t| kept(t) && !aside.contains(&t)) <= before
                {
                    peeled.extend(smaller);
                } else {
                    bad[r as usize] = true;
                }
            }
            rest = declared_without;
            any_bad = true;
        }
    }

    // What has to go back to simpler faces.
    let mut collapsed = vec![false; segments.ends.len()];
    let mut any_collapsed = false;
    for (s, &[a, b]) in segments.ends.iter().enumerate() {
        if a == b && matches!(segments.curve[s], Curve::Circle { .. } | Curve::Spline(_)) {
            continue; // a full circle starts and ends at one vertex
        }
        let length = norm(sub(
            points[brep_id[b as usize] as usize],
            points[brep_id[a as usize] as usize],
        ));
        if length <= MIN_EDGE * tolerance || !length.is_finite() {
            collapsed[s] = true;
            any_collapsed = true;
        }
    }
    if any_collapsed {
        let mut free_only = true;
        for (e, &is_boundary) in boundary.iter().enumerate() {
            if is_boundary && collapsed[segments.of[e] as usize] {
                for t in topology.edge_triangles[e] {
                    let r = region[t as usize];
                    if r != FREE {
                        bad[r as usize] = true;
                        any_bad = true;
                        free_only = false;
                    }
                }
            }
        }
        if free_only {
            return Err("an edge of the model has no length".into());
        }
    }

    // Loops by region, and the checks that make a region a face.
    let mut loop_start = vec![0usize; region_count + 1];
    for l in &raw {
        loop_start[l.region as usize + 1] += 1;
    }
    for r in 0..region_count {
        loop_start[r + 1] += loop_start[r];
    }
    let mut cursor = loop_start.clone();
    let mut by_region = vec![0usize; raw.len()];
    for (i, l) in raw.iter().enumerate() {
        by_region[cursor[l.region as usize]] = i;
        cursor[l.region as usize] += 1;
    }

    let mut first_triangle = vec![NONE; region_count];
    for (t, &r) in region.iter().enumerate() {
        if r != FREE && first_triangle[r as usize] == NONE {
            first_triangle[r as usize] = t as u32;
        }
    }
    let from_of = |&(segment, forward): &(u32, bool)| -> usize {
        let [a, b] = segments.ends[segment as usize];
        brep_id[if forward { a } else { b } as usize] as usize
    };
    // A circle or a closed free-form curve: what a surface that goes all round has at its ends.
    let is_circle = |&(segment, _): &(u32, bool)| {
        matches!(
            segments.curve[segment as usize],
            Curve::Circle { .. } | Curve::Spline(_)
        )
    };
    // The segment of an edge that is a straight line, for the loops that must not touch themselves.
    let straight_of = |&(segment, _): &(u32, bool)| {
        matches!(segments.curve[segment as usize], Curve::Line).then_some(segment)
    };
    // Do two curves of the loop of a flat face (in the plane of `normal`) cross?
    let curves_cross = |ring: &[(u32, bool)], normal: [f64; 3]| {
        // (A ring of one segment, a hole that is one circle, has no two of them to cross.)
        ring.iter().any(|&(segment, _)| segment != ring[0].0)
            && ring
                .iter()
                .any(|&(segment, _)| !matches!(segments.curve[segment as usize], Curve::Line))
            && {
                let (nodes, chords) =
                    outline_points(ring, &segments, |v| points[brep_id[v as usize] as usize]);
                chords_cross(&nodes, &chords, normal, 1e-3 * tolerance)
            }
    };
    let mut nodes: Vec<usize> = Vec::new();
    // The flat faces whose loops have curves that cross.
    let mut crossing: Vec<(u32, usize)> = Vec::new();
    // Where the holes in faces that go all round are, and the faces whose seam is across one.
    let mut hole_spans: Vec<([f64; 3], f64, f64)> = Vec::new();
    let mut seam_across: Vec<(u32, [f64; 3])> = Vec::new();
    // The faces that go all round and have a loop to start at a vertex of the mesh (`Attempt::Align`).
    let mut seams: Vec<Seam> = Vec::new();
    // The curved faces that are a patch with holes: no loop goes round, the loops are all there is to the face.
    let mut patch = vec![false; region_count];
    let mut triangles_of = vec![0usize; region_count];
    for &r in region.iter().filter(|&&r| r != FREE) {
        triangles_of[r as usize] += 1;
    }
    // Per region: the loops, the outer one first.
    let mut ordered: Vec<usize> = Vec::with_capacity(raw.len());
    // The triangles of every region, listed when a curved one is no outline.
    let mut region_triangles: Option<Vec<Vec<u32>>> = None;
    for r in 0..region_count {
        if bad[r] || first_triangle[r] == NONE {
            continue; // given up, or a planar region that a cylinder took over
        }
        let ids = &by_region[loop_start[r]..loop_start[r + 1]];
        if regions.is_curved(r as u32) {
            // An arc is one loop, a cap one whole circle; a surface that goes all round is two
            // curves that go round it, each starting at the vertex where every circle of the
            // surface starts, joined by a seam, and it may have holes (closed curves where
            // another surface cuts it) that the seam does not touch.
            let surface = regions.curved(r as u32);
            let ring = |i: usize| &buffer[raw[i].first..raw[i].first + raw[i].len];
            // The segment of a loop that is one closed curve.
            let closed = |i: usize| -> Option<u32> {
                let ring = ring(i);
                let [from, to] = segments.ends[ring[0].0 as usize];
                (ring.len() == 1 && is_circle(&ring[0]) && from == to).then_some(ring[0].0)
            };
            let goes_round = |segment: u32| match segments.curve[segment as usize] {
                Curve::Spline(k) => {
                    matches!(surface, Curved::Extrusion(_)) || {
                        let curve = &segments.splines[k as usize];
                        let samples: Vec<[f64; 3]> =
                            (0..64).map(|j| curve.point(j as f64 / 64.0)).collect();
                        winding(surface, &samples) != 0
                    }
                }
                _ => true,
            };
            // Points along the edges of a loop (the arc of a circle, a free-form curve, the two ends of a
            // line), to see how it turns round the axis and what it encloses.
            let samples_of = |i: usize| -> Vec<[f64; 3]> {
                let mut samples: Vec<[f64; 3]> = Vec::new();
                for &(segment, forward) in ring(i) {
                    let [a, b] = segments.ends[segment as usize];
                    let at = |id: u32| points[brep_id[id as usize] as usize];
                    samples.push(at(if forward { a } else { b }));
                    match segments.curve[segment as usize] {
                        Curve::Spline(k) => {
                            let curve = &segments.splines[k as usize];
                            for j in 1..16 {
                                let t = f64::from(j) / 16.0;
                                samples.push(curve.point(if forward { t } else { 1.0 - t }));
                            }
                        }
                        Curve::Circle {
                            centre,
                            axis,
                            ref_dir,
                            radius,
                        } => {
                            let side = cross(axis, ref_dir);
                            let angle_of = |p: [f64; 3]| {
                                let r = sub(p, centre);
                                dot(r, side).atan2(dot(r, ref_dir))
                            };
                            let (start, end) = (angle_of(at(a)), angle_of(at(b)));
                            let sweep = if a == b {
                                std::f64::consts::TAU
                            } else {
                                (end - start).rem_euclid(std::f64::consts::TAU)
                            };
                            for j in 1..16 {
                                let t = f64::from(j) / 16.0;
                                let angle = if forward {
                                    start + sweep * t
                                } else {
                                    end - sweep * t
                                };
                                let (sin, cos) = angle.sin_cos();
                                samples.push(std::array::from_fn(|k| {
                                    centre[k] + radius * (cos * ref_dir[k] + sin * side[k])
                                }));
                            }
                        }
                        Curve::Line => {}
                    }
                }
                samples
            };
            // How many whole turns such a loop makes round the axis.
            let turns = |i: usize| -> i64 { winding(surface, &samples_of(i)) };
            let goes_once = |i: usize| match closed(i) {
                Some(segment) => goes_round(segment),
                None => ring(i).len() >= 2 && turns(i).abs() == 1,
            };
            let (round, mut other): (Vec<usize>, Vec<usize>) =
                ids.iter().copied().partition(|&i| goes_once(i));
            // A curved patch that is an outline with holes in it, the loops in that order: no loop goes round, so no seam.
            // Not where the faces are counted by patches (`--nurbs`): a patch of loose triangles is one face there already,
            // and the faces that this saves in the count of `settle` make it prefer a build that ends with more of them.
            let outline_first = (round.is_empty()
                && other.len() >= 2
                && !regions.patch_faces
                && !matches!(surface, Curved::Extrusion(_)))
            .then(|| {
                let samples: Vec<Vec<[f64; 3]>> = other.iter().map(|&i| samples_of(i)).collect();
                let order = outline_and_holes(surface, &samples)?;
                Some(order.into_iter().map(|k| other[k]).collect::<Vec<usize>>())
            })
            .flatten();
            let valid = match (&round[..], &other[..]) {
                ([], [only]) => {
                    let ring = ring(*only);
                    nodes.clear();
                    nodes.extend(ring.iter().map(from_of));
                    nodes.sort_unstable();
                    ring.len() >= 3 && nodes.windows(2).all(|w| w[0] != w[1])
                }
                // (the outline needs three edges as any other, a hole may be one closed curve)
                ([], loops) if outline_first.is_some() => {
                    nodes.clear();
                    for &i in loops {
                        nodes.extend(ring(i).iter().map(from_of));
                    }
                    nodes.sort_unstable();
                    nodes.windows(2).all(|w| w[0] != w[1])
                        && outline_first
                            .as_ref()
                            .is_some_and(|o| ring(o[0]).len() >= 3)
                }
                // a cap: one whole circle, the surface closes at a point (and so does a corner of a rounded box,
                // a patch of a sphere between three arcs). A loop of chords that goes round the axis of a cone
                // or a torus by itself is a polygon about a point of the surface that is no regular one (the
                // apex of a cone, the tip of a tube that crosses its own axis) and that no seam reaches (the
                // facets that meet at a vertex, fitted by one of them): the wire crosses itself for OpenCASCADE.
                ([a], []) => {
                    closed(*a).is_some() || !matches!(surface.kind(), Kind::Cone | Kind::Torus)
                }
                ([a, b], holes) => {
                    let canonical = axis_of(surface.axis()).unwrap_or(surface.axis());
                    let sign = dot(surface.axis(), canonical).signum();
                    // A loop that is one closed curve starting at a vertex of its own (a full circle, a curve made to start
                    // where the circles do, anything on a free-form wall, which cannot be turned) starts wherever the
                    // circles do. Any other starts at a vertex of the mesh, and the circles must start at one of the
                    // vertices of each: see `Attempt::Align`.
                    let loops: Vec<Vec<(f64, f64)>> = [*a, *b]
                        .iter()
                        .filter_map(|&i| {
                            let at = |v: u32| {
                                let p = points[brep_id[v as usize] as usize];
                                (sign * surface.angle(p), surface.profile(p).1)
                            };
                            match closed(i) {
                                Some(segment)
                                    if segments.ends[segment as usize][0] as usize >= vertices
                                        || matches!(surface, Curved::Extrusion(_)) =>
                                {
                                    None
                                }
                                Some(segment) => Some(vec![at(segments.ends[segment as usize][0])]),
                                None => Some(
                                    ring(i)
                                        .iter()
                                        .map(|&(segment, forward)| {
                                            let [x, y] = segments.ends[segment as usize];
                                            at(if forward { x } else { y })
                                        })
                                        .collect(),
                                ),
                            }
                        })
                        .collect();
                    let starts_right = loops.iter().all(|l| on_seam(l, 0.0, reach));
                    // A hole is a loop of its own: where it lies round the axis, from points all along its edges
                    // (a spline or an arc between two corners can reach farther round than they do).
                    let spans: Vec<(f64, f64)> = holes
                        .iter()
                        .map(|&i| {
                            let mut angles: Vec<f64> = Vec::new();
                            for &(segment, forward) in ring(i) {
                                let [x, y] = segments.ends[segment as usize];
                                let end = |v: u32| points[brep_id[v as usize] as usize];
                                for j in 0..64 {
                                    let t = j as f64 / 64.0;
                                    let p = point_along(
                                        segments.curve[segment as usize],
                                        &segments.splines,
                                        (end(x), end(y)),
                                        x == y,
                                        if forward { t } else { 1.0 - t },
                                    );
                                    angles.push(sign * surface.angle(p));
                                }
                            }
                            // Unwrapped from the first: a hole goes round nothing.
                            let (mut at, mut low, mut high) = (0.0f64, 0.0f64, 0.0f64);
                            for j in 0..angles.len() {
                                let mut step = angles[(j + 1) % angles.len()] - angles[j];
                                if step > std::f64::consts::PI {
                                    step -= std::f64::consts::TAU;
                                } else if step <= -std::f64::consts::PI {
                                    step += std::f64::consts::TAU;
                                }
                                at += step;
                                low = low.min(at);
                                high = high.max(at);
                            }
                            (angles[0] + low, angles[0] + high)
                        })
                        .collect();
                    let across = spans.iter().any(|&(low, high)| {
                        (high / std::f64::consts::TAU).floor()
                            >= (low / std::f64::consts::TAU).ceil()
                    });
                    hole_spans.extend(spans.iter().map(|&(l, h)| (canonical, l, h)));
                    if across && starts_right {
                        seam_across.push((r as u32, canonical));
                    }
                    if !loops.is_empty() {
                        seams.push(Seam {
                            region: r as u32,
                            axis: canonical,
                            origin: surface.origin(),
                            weight: triangles_of[r],
                            cone: surface.kind() == Kind::Cone,
                            loops,
                            across,
                        });
                    }
                    true
                }
                _ => false,
            };
            // With the cap raised to what the file declares, no face on a torus whose tube crosses its own axis within the
            // width that the file can tell apart (`chords::THIN_DEVIATIONS` of what it declares): its two sheets touch, a
            // sphere for all that the file says, and a patch of it has its outline on one sheet and the pole of the other
            // beside it, so that OpenCASCADE takes the other side of the outline.
            let valid = valid && !deep_spindle(surface, regions.chord_floor);
            // A loop that touches itself or turns back on itself is no outline, whatever it goes round.
            let valid = valid
                && !ids.iter().any(|&i| {
                    let corners: Vec<[f64; 3]> =
                        ring(i).iter().map(|e| points[from_of(e)]).collect();
                    let straight: Vec<Option<u32>> = ring(i).iter().map(&straight_of).collect();
                    loop_touches_itself(&corners, &straight, tolerance)
                });
            if valid {
                if let Some(sorted) = outline_first {
                    other = sorted;
                    patch[r] = true;
                }
                ordered.extend(round);
                ordered.extend(other);
            } else if !bad[..regions.planes.len()].contains(&true) {
                // (Where a flat face goes back to triangles in this round, the loops of the faces beside it change
                // with it: they are judged again in the next.)
                // A face in several pieces keeps the largest and gives the others back, as after a peel; the largest alone is
                // judged in the next round, and one piece that is no outline goes back whole.
                let triangles = region_triangles.get_or_insert_with(|| {
                    let mut lists = vec![Vec::new(); region_count];
                    for (t, &q) in region.iter().enumerate() {
                        if q != FREE {
                            lists[q as usize].push(t as u32);
                        }
                    }
                    lists
                });
                let aside =
                    minor_pieces(topology, &triangles[r], |t| region[t as usize] == r as u32);
                // A torus closed round its tube (a sector of a ring: its two loops each go once round the tube and not
                // round the axis) is no outline either, and its seam would run the length of the sector between two
                // vertices: a strip of triangles goes back along it, and what is left is a disc, which is one.
                let round_the_tube = |i: usize| {
                    let samples = samples_of(i);
                    tube_winding(surface, &samples).abs() == 1 && winding(surface, &samples) == 0
                };
                let cut = (aside.is_empty()
                    && ids.len() == 2
                    && ids.iter().all(|&i| round_the_tube(i)))
                .then(|| {
                    let ends: Vec<std::collections::HashSet<u32>> = ids
                        .iter()
                        .map(|&i| {
                            ring(i)
                                .iter()
                                .map(|&(s, forward)| {
                                    segments.ends[s as usize][usize::from(!forward)]
                                })
                                .collect()
                        })
                        .collect();
                    let member = |t: u32| region[t as usize] == r as u32;
                    // A ring (Euler number 0) between two ends that are corners of the mesh.
                    (ends
                        .iter()
                        .all(|e| e.iter().all(|&v| (v as usize) < vertices))
                        && euler_number(mesh, topology, &triangles[r], member) == 0)
                        .then(|| {
                            let angle = |v: u32| {
                                tube_angle(surface, mesh.vertices[v as usize].map(f64::from))
                            };
                            cut_between(
                                mesh,
                                topology,
                                &triangles[r],
                                member,
                                [&ends[0], &ends[1]],
                                angle,
                            )
                        })
                        .flatten()
                })
                .flatten();
                if let Some(cut) = cut {
                    peeled.extend(cut);
                } else if aside.is_empty() {
                    bad[r] = true;
                } else {
                    peeled.extend(aside);
                }
                any_bad = true;
            }
            continue;
        }
        let normal = regions.planes[r].normal;
        let mut outer = None;
        let mut valid = !ids.is_empty();
        let mut crosses = false;
        nodes.clear();
        for &i in ids {
            let l = &raw[i];
            let ring = &buffer[l.first..l.first + l.len];
            // A loop needs three edges, or is a circle (one edge, or arcs), or is two edges at
            // least one of which is a curve of its own: the flat end of a D (an arc of a circle
            // or a spline, and a line).
            if ring.len() < 3
                && !ring.iter().all(is_circle)
                && !(ring.len() == 2 && ring.iter().any(is_circle))
            {
                valid = false;
                break;
            }
            let signed = dot(normal, l.area) / 2.0;
            nodes.extend(ring.iter().map(from_of));
            let corners: Vec<[f64; 3]> = ring.iter().map(|e| points[from_of(e)]).collect();
            let straight: Vec<Option<u32>> = ring.iter().map(&straight_of).collect();
            if loop_touches_itself(&corners, &straight, tolerance) {
                valid = false;
                break;
            }
            crosses = crosses || curves_cross(ring, normal);
            if signed > tolerance * tolerance {
                if outer.is_some() {
                    valid = false; // two outer loops: not a disc with holes
                    break;
                }
                outer = Some(i);
            } else if signed >= 0.0 {
                valid = false; // a loop without area
                break;
            }
        }
        if valid {
            nodes.sort_unstable();
            valid = nodes.windows(2).all(|w| w[0] != w[1]); // no vertex used twice
        }
        match (valid, outer) {
            (true, Some(outer)) => {
                if crosses {
                    crossing.push((r as u32, triangles_of[r]));
                }
                ordered.push(outer);
                ordered.extend(ids.iter().copied().filter(|&i| i != outer));
            }
            _ => {
                bad[r] = true;
                any_bad = true;
            }
        }
    }
    if any_bad {
        return Ok(Attempt::Demote(bad, peeled, touched, rest));
    }
    // On a line that turning did not clear (`split`), a face whose loops have no vertex where the circles start gets the ones
    // it lacks on arcs of its circles, and the seam runs along the line of the surface between them (`seam_cuts`).
    for s in seams.iter_mut() {
        let surface = regions.curved(s.region);
        let limit = 8.0 * regions.tolerance;
        if s.across
            || s.loops.iter().all(|l| on_seam(l, 0.0, reach))
            || !split
                .iter()
                .any(|l| parallel(l.axis(), surface.axis()) && same_line(l, surface, limit))
        {
            continue;
        }
        let first = loop_start[s.region as usize];
        let rings = [ordered[first], ordered[first + 1]]
            .map(|i| &buffer[raw[i].first..raw[i].first + raw[i].len]);
        let at = |v: u32| points[brep_id[v as usize] as usize];
        let Some(cuts) = seam_cuts(surface, rings, &segments, at, reach) else {
            continue;
        };
        for (segment, place) in cuts {
            let vertex = brep_id.len() as u32;
            brep_id.push(points.len() as u32);
            points.push(place);
            moved.push(true);
            cut_arc(segment, vertex, &mut buffer, &mut raw, &mut segments);
        }
        s.loops.clear();
    }
    if seams
        .iter()
        .any(|s| !s.loops.iter().all(|l| on_seam(l, 0.0, reach)))
    {
        return Ok(Attempt::Align(seam_turns(&seams, reach)));
    }
    if !seam_across.is_empty() {
        return Ok(Attempt::Turn {
            crossing: seam_across,
            holes: hole_spans,
        });
    }
    // The seams that lean, where the vertices that they leave from can all be turned to.
    if cx.exacted.get() < MAX_EXACT {
        let turns = exact_turns(&seams, &hole_spans, reach);
        if !turns.is_empty() {
            return Ok(Attempt::Exact(turns));
        }
    }

    // The faces, in the order of their first triangle.
    let ordered_start = {
        // `ordered` lists the loops region by region in the same order as `by_region`.
        let mut starts = vec![0usize; region_count + 1];
        for r in 0..region_count {
            starts[r + 1] = starts[r] + (loop_start[r + 1] - loop_start[r]);
        }
        starts
    };

    let mut faces: Vec<Face> = Vec::new();
    let mut loops: Vec<Loop> = Vec::new();
    let mut oriented: Vec<Oriented> = Vec::new();
    let mut planar_faces = 0;
    let mut cylindrical_faces = 0;
    let (mut conical_faces, mut toroidal_faces, mut spherical_faces) = (0, 0, 0);
    let mut extruded_faces = 0;
    let push_loop = |oriented: &mut Vec<Oriented>, loops: &mut Vec<Loop>, ring: &[(u32, bool)]| {
        loops.push(Loop {
            first: oriented.len() as u32,
            len: ring.len() as u32,
        });
        oriented.extend(ring.iter().map(|&(segment, forward)| Oriented {
            edge: segment,
            forward,
        }));
    };
    let planar_count = regions.planes.len();
    // The triangles of every curved surface, to look at their corners.
    let mut curved_tris: Vec<Vec<u32>> = vec![Vec::new(); regions.curved.len()];
    for (t, &r) in region.iter().enumerate() {
        if regions.is_curved(r) {
            curved_tris[r as usize - planar_count].push(t as u32);
        }
    }
    for (t, &r) in region.iter().enumerate() {
        if r == FREE {
            let [a, b, c] = mesh.triangles[t];
            let [pa, pb, pc] = [a, b, c].map(|v| points[brep_id[v as usize] as usize]);
            let normal = cross(sub(pb, pa), sub(pc, pa));
            let length = norm(normal);
            if length <= 0.0 || !length.is_finite() {
                return Err(format!("triangle {t} has no area"));
            }
            let ring: [(u32, bool); 3] = std::array::from_fn(|k| {
                let (e, along) = topology.sides[t][k];
                (
                    segments.of[e as usize],
                    along == segments.forward[e as usize],
                )
            });
            let unit = normal.map(|x| x / length);
            faces.push(Face {
                normal: unit,
                offset: dot(unit, pa),
                origin: brep_id[a as usize],
                shell: topology.shell_of[t],
                first_loop: loops.len() as u32,
                loop_count: 1,
                merged: false,
                surface: Surface::Plane,
                same_sense: true,
            });
            push_loop(&mut oriented, &mut loops, &ring);
        } else if first_triangle[r as usize] == t as u32 {
            let ids = &ordered[ordered_start[r as usize]..ordered_start[r as usize + 1]];
            let first_loop = loops.len() as u32;
            let (segment, forward) = buffer[raw[ids[0]].first];
            let [a, b] = segments.ends[segment as usize];
            let origin = brep_id[(if forward { a } else { b }) as usize];
            if regions.is_curved(r) {
                let surface = regions.curved(r);
                let ring = |i: usize| &buffer[raw[i].first..raw[i].first + raw[i].len];
                if let [only] = ids {
                    push_loop(&mut oriented, &mut loops, ring(*only));
                } else if patch[r as usize] {
                    for &i in ids {
                        push_loop(&mut oriented, &mut loops, ring(i));
                    }
                } else {
                    // A surface that goes all round: the two curves that go round it joined by
                    // the seam, which is run once each way, and a loop for each hole. A loop of
                    // several edges is run from the vertex where the circles of the surface start.
                    let at = |id: u32| points[brep_id[id as usize] as usize];
                    let start_of = |&(segment, forward): &(u32, bool)| {
                        let [x, y] = segments.ends[segment as usize];
                        if forward { x } else { y }
                    };
                    let (first, second) = (ring(ids[0]), ring(ids[1]));
                    let corners = |edges: &[(u32, bool)]| -> Vec<Corner> {
                        edges
                            .iter()
                            .map(|e| {
                                let p = at(start_of(e));
                                (surface.angle(p), surface.profile(p).1, p)
                            })
                            .collect()
                    };
                    let (ka, kb) = seam_ends(&corners(first), &corners(second), reach);
                    let ends = [start_of(&first[ka]), start_of(&second[kb])];
                    let inside = curved_tris[r as usize - planar_count]
                        .iter()
                        .flat_map(|&t| mesh.triangles[t as usize])
                        .map(|v| cx.positions[v as usize]);
                    let curve = seam_curve(surface, at(ends[0]), at(ends[1]), inside);
                    let seam = segments.push(ends, curve);
                    let mut joined: Vec<(u32, bool)> =
                        first[ka..].iter().chain(&first[..ka]).copied().collect();
                    joined.push((seam, true));
                    joined.extend(second[kb..].iter().chain(&second[..kb]));
                    joined.push((seam, false));
                    push_loop(&mut oriented, &mut loops, &joined);
                    for &hole in &ids[2..] {
                        push_loop(&mut oriented, &mut loops, ring(hole));
                    }
                }
                faces.push(Face {
                    normal: [0.0; 3],
                    offset: 0.0,
                    origin,
                    shell: topology.shell_of[t],
                    first_loop,
                    loop_count: loops.len() as u32 - first_loop,
                    merged: true,
                    surface: Surface::Curved((r as usize - planar_count) as u32),
                    same_sense: !surface.concave(),
                });
                match surface.kind() {
                    Kind::Cylinder => cylindrical_faces += 1,
                    Kind::Cone => conical_faces += 1,
                    Kind::Torus => toroidal_faces += 1,
                    Kind::Sphere => spherical_faces += 1,
                    Kind::Extrusion => extruded_faces += 1,
                }
            } else {
                for &i in ids {
                    let l = &raw[i];
                    push_loop(&mut oriented, &mut loops, &buffer[l.first..l.first + l.len]);
                }
                faces.push(Face {
                    normal: regions.planes[r as usize].normal,
                    offset: regions.planes[r as usize].offset,
                    origin,
                    shell: topology.shell_of[t],
                    first_loop,
                    loop_count: ids.len() as u32,
                    merged: true,
                    surface: Surface::Plane,
                    same_sense: true,
                });
                planar_faces += 1;
            }
        }
    }

    let (max_distance, mean_distance, vertex_distance) =
        vertex_distances(cx, regions, &points, &brep_id[..vertices]);
    let triangle_face = faces_of_triangles(region, &first_triangle, faces.len());
    let brep = Box::new(Brep {
        points,
        moved,
        edges: segments
            .ends
            .iter()
            .map(|&[a, b]| [brep_id[a as usize], brep_id[b as usize]])
            .collect(),
        curves: segments.curve,
        curved: regions.curved.clone(),
        nurbs: Vec::new(),
        faces,
        loops,
        oriented,
        shells: topology.shells,
        roles: vec![Role::Solid; topology.shells],
        planar_faces,
        cylindrical_faces,
        conical_faces,
        toroidal_faces,
        spherical_faces,
        extruded_faces,
        nurbs_faces: 0,
        splines: segments.splines,
        deviation: deviation.max(segments.deviation).max(chord_deviation),
        exact_deviation: deviation.max(segments.deviation),
        max_distance,
        mean_distance,
        fitted: regions.fit,
        extended: regions.extended.load(std::sync::atomic::Ordering::Relaxed),
        tolerance,
        triangle_face,
        vertex_distance,
        node_of: brep_id[..vertices].to_vec(),
        units_saved: regions.units_saved(),
    });
    Ok(Attempt::Done(brep, own_deviation, crossing))
}

/// The number of the face every triangle ended up in: a free triangle is a face of its
/// own and a region is one face, and the faces are numbered in the order of their first
/// triangle (see where the faces are made, in `attempt`).
fn faces_of_triangles(region: &[u32], first_triangle: &[u32], faces: usize) -> Vec<u32> {
    let mut face_of_region = vec![NONE; first_triangle.len()];
    let mut face_of = vec![NONE; region.len()];
    let mut next = 0u32;
    for (t, &r) in region.iter().enumerate() {
        if r == FREE {
            face_of[t] = next;
            next += 1;
        } else if first_triangle[r as usize] == t as u32 {
            face_of_region[r as usize] = next;
            next += 1;
        }
    }
    debug_assert_eq!(
        next as usize, faces,
        "the faces are as many as the triangles say"
    );
    for (t, &r) in region.iter().enumerate() {
        if r != FREE {
            face_of[t] = face_of_region[r as usize];
        }
    }
    face_of
}

/// How far the result is from the mesh it was made of: for every vertex of the
/// mesh, the largest and the mean distance (the largest first) from it to what the
/// result has in its place.
///
/// A vertex that became a corner of the result is measured to that corner, which is
/// where it was moved to. Any other vertex lies in a face (or along an edge) and is
/// measured to the surfaces of the faces it is a corner of: it is the distance a
/// vertex of a flat face is from its plane, or one of a cylinder from the cylinder.
/// A vertex that only touches single triangles is exactly where it was, apart from
/// the rounding of its numbers to the shortest decimals that give the same `f32`.
///
/// The third value is the distance of every vertex, in the order of the mesh.
///
/// Only the vertices are measured. The flat triangles of a tessellated cylinder
/// cut inside the true surface between their corners, and that gap belongs to the
/// mesh, not to the result, which has the surface itself.
fn vertex_distances(
    cx: &Context,
    regions: &Regions,
    points: &[[f64; 3]],
    brep_id: &[u32],
) -> (f64, f64, Vec<f32>) {
    let vertices = cx.positions.len();
    if vertices == 0 {
        return (0.0, 0.0, Vec::new());
    }
    let mut distance = vec![0.0f64; vertices];
    for (t, &r) in regions.region_of.iter().enumerate() {
        if r == FREE {
            continue;
        }
        for &v in &cx.mesh.triangles[t] {
            let p = cx.positions[v as usize];
            let d = if regions.is_curved(r) {
                regions.curved(r).distance(p)
            } else {
                regions.planes[r as usize].distance(p)
            };
            distance[v as usize] = distance[v as usize].max(d.abs());
        }
    }
    for (v, &id) in brep_id.iter().enumerate() {
        if id != NONE {
            let moved = norm(sub(points[id as usize], cx.positions[v]));
            distance[v] = distance[v].max(moved);
        }
    }
    let largest = distance.iter().copied().fold(0.0, f64::max);
    let mean = distance.iter().sum::<f64>() / vertices as f64;
    let per_vertex = distance.iter().map(|&d| d as f32).collect();
    (largest, mean, per_vertex)
}

/// The next boundary half-edge of the same region after `(triangle, side)`,
/// found by turning round the vertex the half-edge ends at, through the
/// triangles of the region.
fn next_half_edge(
    topology: &Topology,
    boundary: &[bool],
    (triangle, side): (usize, usize),
    limit: usize,
) -> Option<(usize, usize)> {
    let (mut t, mut s) = (triangle, (side + 1) % 3);
    for _ in 0..=limit {
        let e = topology.sides[t][s].0;
        if boundary[e as usize] {
            return Some((t, s));
        }
        let [x, y] = topology.edge_triangles[e as usize];
        let other = if x as usize == t { y } else { x } as usize;
        let at = (0..3).find(|&i| topology.sides[other][i].0 == e)?;
        (t, s) = (other, (at + 1) % 3);
    }
    None
}

/// Scratch space for walking a chain of boundary edges.
#[derive(Default)]
struct Chain {
    vertices: Vec<u32>,
    edges: Vec<u32>,
    points: Vec<[f64; 3]>,
    behind: Vec<(u32, u32)>,
}

impl Chain {
    /// The chain through edge `start`: it extends over vertices that touch
    /// exactly two boundary edges and are not nodes, in both directions.
    fn collect(&mut self, start: u32, topology: &Topology, held: &[[u32; 2]], is_node: &[bool]) {
        self.vertices.clear();
        self.edges.clear();
        self.behind.clear();
        let [low, high] = topology.edges[start as usize];
        self.vertices.extend([low, high]);
        self.edges.push(start);
        let step = |v: u32, from: u32| -> (u32, u32) {
            let [x, y] = held[v as usize];
            let next = if x == from { y } else { x };
            let [l, h] = topology.edges[next as usize];
            (next, if l == v { h } else { l })
        };
        let (mut v, mut e) = (high, start);
        while !is_node[v as usize] {
            let (next_edge, next_vertex) = step(v, e);
            if next_edge == start {
                break; // all the way round: a closed loop
            }
            self.edges.push(next_edge);
            self.vertices.push(next_vertex);
            (v, e) = (next_vertex, next_edge);
        }
        if self.vertices.first() != self.vertices.last() && !is_node[low as usize] {
            let (mut v, mut e) = (low, start);
            while !is_node[v as usize] {
                let (next_edge, next_vertex) = step(v, e);
                self.behind.push((next_edge, next_vertex));
                (v, e) = (next_vertex, next_edge);
            }
            let mut vertices: Vec<u32> = self.behind.iter().rev().map(|&(_, v)| v).collect();
            vertices.extend_from_slice(&self.vertices);
            let mut edges: Vec<u32> = self.behind.iter().rev().map(|&(e, _)| e).collect();
            edges.extend_from_slice(&self.edges);
            self.vertices = vertices;
            self.edges = edges;
        }
    }
}

/// Indices into `points` where a polyline must be cut so that every piece is
/// straight within `tolerance`: the first and last, and the corners between.
fn straight_cuts(points: &[[f64; 3]], tolerance: f64) -> Vec<usize> {
    let last = points.len() - 1;
    let mut bounds = vec![0, last];
    if points[0] == points[last] && last >= 2 {
        // A closed loop: its farthest vertex is a corner.
        let far = (1..last)
            .max_by(|&a, &b| {
                let (da, db) = (sub(points[a], points[0]), sub(points[b], points[0]));
                dot(da, da).total_cmp(&dot(db, db))
            })
            .expect("a loop has vertices");
        bounds.insert(1, far);
    }
    let mut cuts = vec![0];
    let mut pending: Vec<(usize, usize)> = bounds.windows(2).map(|w| (w[0], w[1])).rev().collect();
    while let Some((from, to)) = pending.pop() {
        match worst_vertex(points, from, to, tolerance) {
            None => cuts.push(to),
            Some(k) => {
                pending.push((k, to));
                pending.push((from, k));
            }
        }
    }
    cuts
}

/// The vertex between `from` and `to` that most spoils a straight line from one
/// to the other (too far from it, outside it, or going back), if any is beyond
/// `tolerance`.
fn worst_vertex(points: &[[f64; 3]], from: usize, to: usize, tolerance: f64) -> Option<usize> {
    if to == from + 1 {
        return None;
    }
    let delta = sub(points[to], points[from]);
    let length = norm(delta);
    if length <= 0.0 {
        return (from + 1..to).max_by(|&a, &b| {
            let (da, db) = (sub(points[a], points[from]), sub(points[b], points[from]));
            dot(da, da).total_cmp(&dot(db, db))
        });
    }
    let direction = delta.map(|x| x / length);
    let (mut worst, mut at, mut reached) = (0.0f64, from + 1, 0.0f64);
    for (k, &point) in points.iter().enumerate().take(to).skip(from + 1) {
        let relative = sub(point, points[from]);
        let along = dot(relative, direction);
        let off = norm(sub(relative, direction.map(|x| x * along)));
        let outside = if along < 0.0 {
            -along
        } else {
            (along - length).max(0.0)
        };
        let score = off.max(outside).max(reached - along);
        if score > worst {
            (worst, at) = (score, k);
        }
        reached = reached.max(along);
    }
    (worst > tolerance).then_some(at)
}

/// The point nearest to `original` that lies on every plane (a corner is the
/// intersection of its planes). Planes that do not meet in a point leave the
/// movement along their common line to the original position. The point never
/// moves further than a few tolerances.
fn place(original: [f64; 3], planes: &[Plane], tolerance: f64) -> [f64; 3] {
    let limit = MAX_MOVE * tolerance;
    for damping in [1e-10, 1e-8, 1e-6, 1e-4, 1e-2, 1.0] {
        let mut a = [[0.0; 3]; 3];
        let mut b = [0.0; 3];
        for plane in planes {
            let n = plane.normal;
            let missing = -plane.distance(original);
            for i in 0..3 {
                b[i] += n[i] * missing;
                for j in 0..3 {
                    a[i][j] += n[i] * n[j];
                }
            }
        }
        for (i, row) in a.iter_mut().enumerate() {
            row[i] += damping;
        }
        if let Some(d) = solve3(a, b)
            && norm(d) <= limit
        {
            return [original[0] + d[0], original[1] + d[1], original[2] + d[2]];
        }
    }
    original
}

/// [`place`] for a corner that also touches curved surfaces: the point nearest to
/// `original` that lies on every plane and on every surface, found by
/// Gauss-Newton steps (a plane is linear, a curved surface nearly so close to the
/// point).
fn place_on(
    original: [f64; 3],
    planes: &[Plane],
    curved: &[Curved],
    tolerance: f64,
    exact: bool,
    bands: bool,
) -> [f64; 3] {
    if curved.is_empty() {
        return place(original, planes, tolerance);
    }
    let limit = MAX_MOVE * tolerance;
    // Where surfaces touch exactly along a line the corner is where that line meets the others: the steps below
    // end anywhere within the double root, or give up when the exact place is beyond the limit; a corner in that
    // band is then put on the line all the same (`across_the_band`).
    if exact {
        let on_line = crate::contact::on_contact_line(original, planes, curved);
        if on_line != original && norm(sub(on_line, original)) <= limit {
            return on_line;
        }
    }
    let found = place_by_steps(original, planes, curved, limit);
    if exact && bands {
        // The corner goes onto the line if no surface is farther from it than from the place the steps ended on, or
        // than the limit: the data cannot tell better.
        let worst = (planes.iter().map(|s| s.distance(found).abs()))
            .chain(curved.iter().map(|s| s.distance(found).abs()))
            .fold(limit, f64::max);
        if let Some(at) = crate::contact::across_the_band(original, planes, curved, limit, worst) {
            return at;
        }
        // Two surfaces that touch along a ring (a torus on its cylinder or its flat face) meet in a double root all round it
        // as along a line: the steps leave the corner a hair off both, and the circle that ends there misses it.
        if let Some(at) = crate::contact::on_contact_ring(original, planes, curved, limit, worst) {
            return at;
        }
    }
    found
}

/// The Gauss-Newton steps of [`place_on`]: `original` where they find no place within `limit` of it.
fn place_by_steps(original: [f64; 3], planes: &[Plane], curved: &[Curved], limit: f64) -> [f64; 3] {
    for damping in [1e-10, 1e-8, 1e-6, 1e-4, 1e-2, 1.0] {
        let mut p = original;
        for _ in 0..8 {
            let mut a = [[0.0; 3]; 3];
            let mut b = [0.0; 3];
            let mut add = |g: [f64; 3], missing: f64| {
                for i in 0..3 {
                    b[i] += g[i] * missing;
                    for j in 0..3 {
                        a[i][j] += g[i] * g[j];
                    }
                }
            };
            for plane in planes {
                add(plane.normal, -plane.distance(p));
            }
            for surface in curved {
                if let Some(normal) = surface.gradient(p) {
                    add(normal, -surface.distance(p));
                }
            }
            for (i, row) in a.iter_mut().enumerate() {
                row[i] += damping;
            }
            let Some(step) = solve3(a, b) else { break };
            p = [p[0] + step[0], p[1] + step[1], p[2] + step[2]];
            if norm(step) < 1e-14 * (1.0 + norm(p)) {
                break;
            }
        }
        if norm(sub(p, original)) <= limit {
            let snapped = on_tangent_line(p, planes, curved);
            return if norm(sub(snapped, original)) <= limit {
                snapped
            } else {
                p
            };
        }
    }
    original
}

/// A corner of a flat face that is exactly tangent to a cylinder (see [`tangent_planes`]) lies on the line where they
/// touch: the corner is the point of that line that the other flat faces of it ask for. The two surfaces meet in a
/// double root there (a point a micron to either side of the line is off the cylinder by a millionth of a micron),
/// so the Gauss-Newton steps of [`place_on`] stop anywhere along the plane within a few microns of it, and the arc
/// of the cylinder that ends there is then a hair away from the tangent of the straight edge it should continue.
/// Left as it is when the corner has not exactly one such pair or the flat faces do not fix a place along the line.
fn on_tangent_line(p: [f64; 3], planes: &[Plane], curved: &[Curved]) -> [f64; 3] {
    let mut found: Option<([f64; 3], [f64; 3], usize)> = None;
    for surface in curved {
        let Curved::Cylinder(cylinder) = surface else {
            continue;
        };
        for (i, plane) in planes.iter().enumerate() {
            let side = plane.distance(cylinder.origin);
            if dot(plane.normal, cylinder.axis).abs() <= TANGENT_SQUARE
                && (side.abs() - cylinder.radius).abs() <= TANGENT_EXACT * cylinder.radius
            {
                if found.is_some() {
                    return p; // two tangent pairs at one corner: no one line
                }
                let foot = std::array::from_fn(|c| cylinder.origin[c] - side * plane.normal[c]);
                found = Some((foot, cylinder.axis, i));
            }
        }
    }
    let Some((foot, axis, tangent)) = found else {
        return p;
    };
    // Along the line, where the other flat faces that cross it would have the corner.
    let (mut weight, mut along) = (0.0, 0.0);
    for (i, plane) in planes.iter().enumerate() {
        let slope = dot(plane.normal, axis);
        if i != tangent && slope.abs() > TANGENT_SQUARE.sqrt() {
            let at = -plane.distance(foot) / slope;
            weight += slope * slope;
            along += slope * slope * at;
        }
    }
    let at = if weight > 0.0 {
        along / weight
    } else {
        dot(sub(p, foot), axis)
    };
    std::array::from_fn(|c| foot[c] + at * axis[c])
}

/// Solves a 3x3 linear system by Gaussian elimination with pivoting.
pub(crate) fn solve3(mut a: [[f64; 3]; 3], mut b: [f64; 3]) -> Option<[f64; 3]> {
    for col in 0..3 {
        let pivot = (col..3).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-300 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        let pivot_row = a[col];
        for row in col + 1..3 {
            let factor = a[row][col] / pivot_row[col];
            for (x, p) in a[row][col..].iter_mut().zip(&pivot_row[col..]) {
                *x -= factor * p;
            }
            b[row] -= factor * b[col];
        }
    }
    let mut x = [0.0; 3];
    for row in (0..3).rev() {
        let mut sum = b[row];
        for k in row + 1..3 {
            sum -= a[row][k] * x[k];
        }
        x[row] = sum / a[row][row];
    }
    Some(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MeshBuilder;
    use crate::planar::grow;
    use crate::testutil::{
        arc, cube, holed_prism, model_of, polygon, prism, revolution, rounded_box, rounded_sector,
        rounded_square, slab_with_top_edge, square_with_round_hole, turn_by, turned, uv_sphere,
        voxels,
    };

    fn brep_of(triangles: &[[[f32; 3]; 3]], merge: bool) -> Brep {
        let mut builder = MeshBuilder::new();
        for t in triangles {
            builder.push_triangle(*t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let regions = if merge {
            grow(&mesh, &topology)
        } else {
            Regions::none(mesh.triangles.len())
        };
        build(&mesh, &topology, regions).unwrap()
    }

    /// As `brep_of`, with the planes and then the cylinders recognised.
    fn brep_with_cylinders(triangles: &[[[f32; 3]; 3]]) -> Brep {
        let mut builder = MeshBuilder::new();
        for t in triangles {
            builder.push_triangle(*t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let mut regions = grow(&mesh, &topology);
        crate::shapes::find(&mesh, &topology, &mut regions);
        build(&mesh, &topology, regions).unwrap()
    }

    fn holes(brep: &Brep) -> usize {
        brep.faces.iter().map(|f| f.loop_count as usize - 1).sum()
    }

    #[test]
    fn every_vertex_of_the_mesh_names_the_node_that_it_became() {
        // The corners of a cube are all nodes, and each is where its vertex is.
        let triangles = cube([1.0, 2.0, 3.0], 4.0, false);
        let mut builder = MeshBuilder::new();
        for t in &triangles {
            builder.push_triangle(*t);
        }
        let mesh = builder.finish();
        let brep = brep_of(&triangles, true);
        assert_eq!(brep.node_of.len(), mesh.vertices.len());
        for (v, &node) in brep.node_of.iter().enumerate() {
            assert_ne!(node, u32::MAX, "vertex {v}");
            let at = brep.points[node as usize];
            assert!((0..3).all(|k| (at[k] - f64::from(mesh.vertices[v][k])).abs() < 1e-9));
        }
    }

    #[test]
    fn a_torus_with_a_corner_near_its_axis_is_pinched() {
        use crate::curved::Torus;
        use crate::testutil::{arc, turn_by, turned};
        // The half tube of a torus of major radius 3 and minor radius 1 on a block, from the outer equator over the
        // top to the inner one, which is 2 from the axis: its tube comes within `within` of the axis only if `within`
        // is more than 2. The same at every size and turn.
        for scale in [0.1, 1.0, 10.0] {
            for angles in [[0.0; 3], [0.4, -0.7, 1.1]] {
                let mut profile = vec![(0.0, -1.0), (4.0, -1.0)];
                profile.extend(arc((3.0, 0.0), 1.0, 0.0, std::f64::consts::PI, 12));
                profile.push((0.0, 0.0));
                let profile: Vec<(f64, f64)> = profile
                    .iter()
                    .map(|&(r, z)| (r * scale, z * scale))
                    .collect();
                let mut builder = MeshBuilder::new();
                for t in turned(&revolution(&profile, 48), angles, [0.0; 3]) {
                    builder.push_triangle(t);
                }
                let mesh = builder.finish();
                let topology = Topology::build(&mesh).unwrap();
                let mut regions = Regions::none(mesh.triangles.len());
                regions.curved.push(Curved::Torus(Torus {
                    centre: [0.0; 3],
                    axis: turn_by(angles, [0.0, 0.0, 1.0]),
                    ref_dir: turn_by(angles, [1.0, 0.0, 0.0]),
                    major: 3.0 * scale,
                    minor: scale,
                    concave: false,
                }));
                let positions: Vec<[f64; 3]> =
                    mesh.vertices.iter().map(|v| v.map(f64::from)).collect();
                for (t, corners) in mesh.triangles.iter().enumerate() {
                    if corners.iter().all(|&v| {
                        regions.curved[0].distance(positions[v as usize]).abs() < 1e-5 * scale
                    }) {
                        regions.region_of[t] = 0;
                    }
                }
                let cx = Context {
                    mesh: &mesh,
                    topology: &topology,
                    positions,
                    exact: false,
                    bounds: None,
                    exacted: Default::default(),
                };
                assert_eq!(
                    pinched(&cx, &regions, 2.5 * scale),
                    [true],
                    "x{scale}, turned {angles:?}"
                );
                assert_eq!(
                    pinched(&cx, &regions, 1.5 * scale),
                    [false],
                    "x{scale}, turned {angles:?}"
                );
            }
        }
    }

    #[test]
    fn a_curved_region_is_as_wide_as_twice_its_area_over_its_boundary() {
        use crate::testutil::{polygon, prism};
        // A pin of radius 5, 12 tall: its wall is 12 across (the strip between its two circles), at every size.
        for scale in [0.1f64, 1.0, 10.0] {
            let pin = polygon(48, 5.0 * scale, [0.0, 0.0], 0.0);
            let mut builder = crate::MeshBuilder::new();
            for t in prism(&pin, 0.0, (12.0 * scale) as f32) {
                builder.push_triangle(t);
            }
            let mesh = builder.finish();
            let topology = Topology::build(&mesh).unwrap();
            let mut regions = crate::planar::grow(&mesh, &topology);
            crate::shapes::find(&mesh, &topology, &mut regions);
            let cx = Context {
                mesh: &mesh,
                topology: &topology,
                positions: mesh.vertices.iter().map(|v| v.map(f64::from)).collect(),
                exact: false,
                bounds: None,
                exacted: Default::default(),
            };
            let widths = curved_widths(&cx, &regions);
            assert_eq!(widths.len(), 1, "the wall is the one curved region");
            let expected = 12.0 * scale;
            assert!(
                (widths[0] - expected).abs() < 1e-3 * expected,
                "x{scale}: {}",
                widths[0]
            );
        }
    }

    #[test]
    fn a_torus_whose_axis_goes_through_a_triangle_of_it_is_pinched_with_no_corner_near() {
        use crate::curved::Torus;
        // The dome of a torus of major radius 0.5 and minor radius 1, whose tube crosses its axis, on a puck: the profile
        // stops 0.3 short of the axis, and a flat cap closes the dome as a fan from one of its corners (a mesh whose pole
        // is no vertex). No corner of the dome is nearer its axis than 0.3, and the axis goes through the cap. The same
        // at every size and turn.
        for scale in [0.1, 1.0, 10.0] {
            for angles in [[0.0; 3], [0.4, -0.7, 1.1]] {
                let theta = (-0.2f64).acos();
                let mut profile = vec![(0.0, -1.0), (1.5, -1.0)];
                profile.extend(arc((0.5, 0.0), 1.0, 0.0, theta, 12));
                profile.push((0.0, theta.sin()));
                let profile: Vec<(f64, f64)> = profile
                    .iter()
                    .map(|&(r, z)| (r * scale, z * scale))
                    .collect();
                // The triangles that end at the axis are taken out, and the cap goes in as a fan from a corner of its ring.
                let (mut triangles, mut ring) = (Vec::new(), Vec::new());
                for t in revolution(&profile, 47) {
                    match t
                        .iter()
                        .position(|p| p[0] == 0.0 && p[1] == 0.0 && p[2] > 0.0)
                    {
                        Some(k) => ring.push((t[(k + 1) % 3], t[(k + 2) % 3])),
                        None => triangles.push(t),
                    }
                }
                let first = ring[0].0;
                triangles.extend(
                    ring.iter()
                        .filter(|&&(p, q)| p != first && q != first)
                        .map(|&(p, q)| [first, p, q]),
                );
                let mut builder = MeshBuilder::new();
                for t in turned(&triangles, angles, [0.0; 3]) {
                    builder.push_triangle(t);
                }
                let mesh = builder.finish();
                let topology = Topology::build(&mesh).unwrap();
                let axis = turn_by(angles, [0.0, 0.0, 1.0]);
                let mut regions = Regions::none(mesh.triangles.len());
                regions.curved.push(Curved::Torus(Torus {
                    centre: [0.0; 3],
                    axis,
                    ref_dir: turn_by(angles, [1.0, 0.0, 0.0]),
                    major: 0.5 * scale,
                    minor: scale,
                    concave: false,
                }));
                let positions: Vec<[f64; 3]> =
                    mesh.vertices.iter().map(|v| v.map(f64::from)).collect();
                let mut nearest = f64::INFINITY;
                for (t, corners) in mesh.triangles.iter().enumerate() {
                    if corners.iter().all(|&v| {
                        regions.curved[0].distance(positions[v as usize]).abs() < 1e-5 * scale
                    }) {
                        regions.region_of[t] = 0;
                        for &v in corners {
                            nearest = nearest.min(norm(cross(positions[v as usize], axis)));
                        }
                    }
                }
                assert!(nearest > 0.29 * scale, "x{scale}: {nearest}");
                let cx = Context {
                    mesh: &mesh,
                    topology: &topology,
                    positions,
                    exact: false,
                    bounds: None,
                    exacted: Default::default(),
                };
                assert_eq!(
                    pinched(&cx, &regions, 0.2 * scale),
                    [true],
                    "x{scale}, turned {angles:?}"
                );
            }
        }
    }

    #[test]
    fn a_torus_whose_tube_crosses_its_axis_within_what_the_file_tells_apart_is_a_deep_spindle() {
        use crate::curved::Torus;
        use crate::testutil::turn_by;
        // A tube of minor radius 1 whose centre is 0.5 from the axis: its two sheets are 0.5 apart at the axis, which is a
        // sphere for a file that declares 0.01 (64 times that is wider than the ring) and a torus for one that declares
        // 0.005. A ring torus, a horn (the tube touches the axis) and every torus where the cap is not raised are not. At
        // every size and turn.
        for scale in [0.1f64, 1.0, 10.0] {
            for angles in [[0.0; 3], [0.4, -0.7, 1.1]] {
                let torus = |major: f64| {
                    Curved::Torus(Torus {
                        centre: [100.0 * scale; 3],
                        axis: turn_by(angles, [0.0, 0.0, 1.0]),
                        ref_dir: turn_by(angles, [1.0, 0.0, 0.0]),
                        major: major * scale,
                        minor: scale,
                        concave: false,
                    })
                };
                let at = format!("x{scale}, turned {angles:?}");
                assert!(deep_spindle(&torus(0.5), 0.01 * scale), "{at}");
                assert!(!deep_spindle(&torus(0.5), 0.005 * scale), "{at}");
                assert!(!deep_spindle(&torus(0.5), 0.0), "{at}: no raised cap");
                assert!(!deep_spindle(&torus(1.0), 0.01 * scale), "{at}: a horn");
                assert!(!deep_spindle(&torus(3.0), 0.01 * scale), "{at}: a ring");
            }
        }
    }

    #[test]
    fn the_cap_of_a_chord_without_the_wide_cap_rises_to_what_the_file_declares() {
        use crate::testutil::zigzag_corner_with_rough_foot;
        // A quarter of a cylinder of radius 6 written as a zigzag, whose foot is a chain of chords against loose triangles that
        // sag by 6e-4: with a boundary limit of 1e-5 the narrow cap (twice that) is far under it and the wall goes back; with
        // the cap raised to what a file declares (`Regions::chord_floor`, 1e-2) the chords of the foot are as faithful as the
        // facets beside them and it stays. At every size.
        for scale in [0.1f64, 1.0, 10.0] {
            // (The fixture has lengths of its own in the planes of the foot: it is scaled once built.)
            let part: Vec<[[f32; 3]; 3]> =
                zigzag_corner_with_rough_foot((12.0, 6.0, 8.0), (36, 36), 0.03)
                    .iter()
                    .map(|t| t.map(|c| c.map(|x| (f64::from(x) * scale) as f32)))
                    .collect();
            let part = crate::testutil::turned(&part, [0.0; 3], [100.0 * scale; 3]);
            let mut builder = MeshBuilder::new();
            for t in part {
                builder.push_triangle(t);
            }
            let mesh = builder.finish();
            let topology = Topology::build(&mesh).unwrap();
            let mut regions = grow(&mesh, &topology);
            crate::shapes::find(&mesh, &topology, &mut regions);
            assert_eq!(regions.curved.len(), 1, "x{scale}: the wall");
            (regions.chords, regions.reach, regions.wide_chords) = (true, f64::INFINITY, false);
            (regions.budget, regions.boundary_tolerance) = (1e-2 * scale, 1e-5 * scale);
            let wall = regions.planes.len();
            let cx = Context {
                mesh: &mesh,
                topology: &topology,
                positions: mesh.vertices.iter().map(|v| v.map(f64::from)).collect(),
                exact: false,
                bounds: None,
                exacted: Default::default(),
            };
            let mut goes_back = |floor: f64| {
                regions.chord_floor = floor * scale;
                match attempt(&cx, &regions, &[]).unwrap() {
                    // (With `chord_units` the wall gives back the triangles beside the chords that are off.)
                    Attempt::Demote(bad, units, ..) => bad[wall] || !units.is_empty(),
                    _ => false,
                }
            };
            assert!(goes_back(0.0), "x{scale}: under the narrow cap");
            assert!(!goes_back(1e-2), "x{scale}: under the raised cap");
        }
    }

    #[test]
    fn a_strip_cuts_the_ring_of_a_tube_between_its_ends_and_what_is_left_is_a_disc() {
        use crate::testutil::revolution;
        // A tube of radius 5 and five rows of quads, thirty-two round, closed with two discs: its wall is a ring, a strip from
        // one circle to the other is as long as the rows are many (two triangles to a row, less at the ends) and leaves a disc.
        let profile = [
            (0.0, 0.0),
            (5.0, 0.0),
            (5.0, 2.0),
            (5.0, 4.0),
            (5.0, 6.0),
            (5.0, 8.0),
            (5.0, 10.0),
            (0.0, 10.0),
        ];
        let mut builder = MeshBuilder::new();
        for t in revolution(&profile, 32) {
            builder.push_triangle(t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let radius = |v: u32| {
            let [x, y, _] = mesh.vertices[v as usize];
            f64::from(x).hypot(f64::from(y))
        };
        let at = |v: u32, z: f32| mesh.vertices[v as usize][2] == z && radius(v) > 4.0;
        let all: Vec<u32> = (0..mesh.triangles.len() as u32).collect();
        let wall = |t: u32| mesh.triangles[t as usize].iter().all(|&v| radius(v) > 4.0);
        let ends: Vec<std::collections::HashSet<u32>> = [0.0, 10.0]
            .map(|z| {
                (0..mesh.vertices.len() as u32)
                    .filter(|&v| at(v, z))
                    .collect()
            })
            .into();
        assert_eq!(
            euler_number(&mesh, &topology, &all, |_| true),
            2,
            "a closed tube is a sphere"
        );
        assert_eq!(
            euler_number(&mesh, &topology, &all, wall),
            0,
            "its wall is a ring"
        );
        let angle = |v: u32| {
            let [x, y, _] = mesh.vertices[v as usize];
            f64::from(y).atan2(f64::from(x))
        };
        let strip = cut_between(&mesh, &topology, &all, wall, [&ends[0], &ends[1]], angle).unwrap();
        assert!((5..=12).contains(&strip.len()), "{}", strip.len());
        // It runs along one line round the tube, within two of the thirty-two sides: a strip may drift by a side at every
        // row (five of them) and be as short, but a face cut along it is sheared by what it drifts.
        let corners: Vec<f64> = strip
            .iter()
            .flat_map(|&t| mesh.triangles[t as usize])
            .map(angle)
            .collect();
        let spread = corners
            .iter()
            .flat_map(|a| corners.iter().map(move |b| (a - b).abs()))
            .map(|d| d.min(std::f64::consts::TAU - d))
            .fold(0.0, f64::max);
        assert!(
            spread <= 2.0 * std::f64::consts::TAU / 32.0 + 1e-9,
            "{spread}"
        );
        let left = |t: u32| wall(t) && !strip.contains(&t);
        assert_eq!(
            euler_number(&mesh, &topology, &all, left),
            1,
            "a disc is left"
        );
        assert!(
            cut_between(
                &mesh,
                &topology,
                &all,
                |t| wall(t) && t % 2 == 0,
                [&ends[0], &ends[1]],
                angle
            )
            .is_none()
        );
    }

    #[test]
    fn a_curved_face_takes_a_corner_out_of_the_box_of_the_mesh_by_a_hair_or_by_more() {
        // A sector of a disc of radius 20 and height 10 whose wall is a cylinder: where it ends against the flat sides it
        // has corners at the extremes of the box of the mesh. Within that box the wall stays a face; with a box a twentieth
        // of the radius smaller on every side a corner is out of it by more than a corner may be off its surfaces, and the
        // wall goes back to triangles; with a box a fifth of that smaller only, the corners of the wall come back to the box
        // and the wall stays. At every size.
        for scale in [0.1f64, 1.0, 10.0] {
            let (radius, height) = (20.0 * scale, 10.0 * scale);
            let mut outline = vec![[0.0f32, 0.0]];
            outline.extend((0..=36).map(|k| {
                let angle = std::f64::consts::FRAC_PI_2 * f64::from(k) / 36.0;
                [(radius * angle.cos()) as f32, (radius * angle.sin()) as f32]
            }));
            let mut builder = MeshBuilder::new();
            for t in prism(&outline, 0.0, height as f32) {
                builder.push_triangle(t);
            }
            let mesh = builder.finish();
            let topology = Topology::build(&mesh).unwrap();
            let mut regions = grow(&mesh, &topology);
            crate::shapes::find(&mesh, &topology, &mut regions);
            assert_eq!(regions.curved.len(), 1, "x{scale}: the wall");
            (regions.chords, regions.reach) = (true, f64::INFINITY);
            (regions.budget, regions.boundary_tolerance) = (1e-3 * scale, 1e-3 * scale);
            let wall = regions.planes.len();
            let positions: Vec<[f64; 3]> = mesh.vertices.iter().map(|v| v.map(f64::from)).collect();
            let attempted = |inset: f64| {
                let cx = Context {
                    mesh: &mesh,
                    topology: &topology,
                    positions: positions.clone(),
                    exact: false,
                    bounds: Some((
                        [-inset, -inset, -inset],
                        [radius + inset, radius + inset, height + inset],
                    )),
                    exacted: Default::default(),
                };
                attempt(&cx, &regions, &[]).unwrap()
            };
            let goes_back =
                |inset: f64| matches!(attempted(inset), Attempt::Demote(bad, ..) if bad[wall]);
            assert!(!goes_back(1e-6 * scale), "x{scale}: within the box");
            assert!(goes_back(-0.05 * radius), "x{scale}: out of the box");
            let hair = 0.2e-3 * scale;
            let Attempt::Done(brep, ..) = attempted(-hair) else {
                panic!("x{scale}: a hair out of the box");
            };
            let wall = regions.curved(wall as u32);
            let corners: Vec<_> = brep
                .points
                .iter()
                .filter(|&&p| wall.distance(p).abs() <= 1e-3 * scale)
                .collect();
            assert_eq!(corners.len(), 4, "x{scale}: the corners of the wall");
            for p in corners {
                let (low, high) = ([hair; 3], [radius - hair, radius - hair, height - hair]);
                assert!(
                    (0..3).all(|i| p[i] >= low[i] && p[i] <= high[i]),
                    "x{scale}: {p:?} is out of the box"
                );
            }
        }
    }

    #[test]
    fn an_arc_that_ends_against_a_rough_foot_of_loose_triangles_is_one_cylinder() {
        use crate::testutil::{on_the_plate, zigzag_corner_with_rough_foot};
        // A quarter of a cylinder of radius 6 written as a zigzag of triangles, ending at the foot against
        // triangles that lie in no plane (a rough foot, 0.03 up and down): its ends are a ring against
        // the flat top and a chain of chords against loose triangles, each chord of 2.5 degrees sagging by
        // 6e-4, under what a chord may be off.
        let part = on_the_plate(&zigzag_corner_with_rough_foot(
            (12.0, 6.0, 8.0),
            (36, 36),
            0.03,
        ));
        let brep = brep_with_cylinders(&part);
        assert_eq!(brep.cylindrical_faces, 1, "{} faces", brep.faces.len());
        assert!(
            brep.deviation > 0.0 && brep.deviation < 2e-3,
            "{}",
            brep.deviation
        );
    }

    #[test]
    fn an_arc_that_ends_against_loose_triangles_and_the_quads_of_a_fillet_is_one_cylinder() {
        use crate::testutil::{on_the_plate, zigzag_wedge_on_a_skirt};
        // A quarter of a cylinder of radius 6, a zigzag wall, ending at the foot in a skirt of quads (two
        // coplanar triangles: a flat region of two) and loose triangles, the chain of chords sagging by 4e-4,
        // under twice the boundary limit of a part of 11.5 mm across (6.9e-4).
        let part = on_the_plate(&zigzag_wedge_on_a_skirt(6.0, 8.0, (80, 90), 0.03));
        let brep = brep_with_cylinders(&part);
        assert_eq!(brep.cylindrical_faces, 1, "{} faces", brep.faces.len());
        assert!(
            brep.deviation > 0.0 && brep.deviation < 2e-3,
            "{}",
            brep.deviation
        );
    }

    #[test]
    fn a_cylinder_ends_in_chords_against_the_quad_of_a_fillet_and_in_an_ellipse_against_a_plane() {
        // A flat region of two triangles across the end of a cylinder, not square to its axis, is a facet
        // of a fillet (a part with thin fillets has dozens along the foot of a bore): the
        // edge between them is a chain of chords, which the chord rule judges. A bigger flat region is
        // a plane that cuts the cylinder along an ellipse, as before.
        let mut builder = MeshBuilder::new();
        for t in cube([0.0; 3], 10.0, false) {
            builder.push_triangle(t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let mut regions = grow(&mesh, &topology);
        let planes = regions.planes.len();
        assert!(planes >= 1);
        regions
            .curved
            .push(Curved::Cylinder(crate::cylinder::Cylinder {
                origin: [0.0; 3],
                axis: [0.6, 0.0, 0.8],
                ref_dir: [0.0, 1.0, 0.0],
                radius: 1.0,
                concave: false,
            }));
        let cylinder = planes as u32;
        let mut facets = vec![false; planes];
        assert!(matches!(
            classify(&regions, &facets, cylinder, 0),
            Boundary::Crossing
        ));
        facets[0] = true;
        assert!(matches!(
            classify(&regions, &facets, cylinder, 0),
            Boundary::Chords
        ));
        // Without chords there is no such thing: the plane cuts.
        regions.chords = false;
        assert!(matches!(
            classify(&regions, &facets, cylinder, 0),
            Boundary::Crossing
        ));
    }

    #[test]
    fn two_surfaces_that_graze_one_another_have_no_crossing_curve() {
        // The neighbouring pieces of one fillet that fitting found meet at a few degrees: the corners
        // of the chain put on both of them slide along them, and the B-spline through them leaves the
        // surfaces by tens of microns (a small part with tori: an edge tolerance of 0.068 on a face 0.3 across).
        // Two surfaces that cross, as a hole across a cylinder does, make a large angle.
        let mut builder = MeshBuilder::new();
        for t in cube([0.0; 3], 10.0, false) {
            builder.push_triangle(t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let cx = Context {
            mesh: &mesh,
            topology: &topology,
            positions: mesh.vertices.iter().map(|v| v.map(f64::from)).collect(),
            exact: false,
            bounds: None,
            exacted: Default::default(),
        };
        let chain = Chain {
            vertices: (0..mesh.vertices.len() as u32).collect(),
            ..Chain::default()
        };
        let (a, b) = (
            Plane {
                normal: [0.0, 0.0, 1.0],
                offset: 0.0,
            },
            Plane {
                normal: [0.0, (0.1f64).sin(), (0.1f64).cos()],
                offset: 0.0,
            },
        );
        assert!(grazes(&cx, &chain, &[Side::Plane(&a), Side::Plane(&b)]));
        let c = Plane {
            normal: [0.0, 1.0, 0.0],
            offset: 0.0,
        };
        assert!(!grazes(&cx, &chain, &[Side::Plane(&a), Side::Plane(&c)]));
    }

    #[test]
    fn a_straight_edge_between_a_cone_and_a_curved_face_has_no_plane_to_correct_it() {
        // The conic of a cone and a plane is looked for where `other` is a flat face. With a curved
        // face across (a part with thin fillets, with fitting on: a cone beside a free-form wall along its axis)
        // `other` is no index of the planes, and reading it as one was an index out of bounds.
        let mut builder = MeshBuilder::new();
        for t in cube([0.0; 3], 10.0, false) {
            builder.push_triangle(t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let mut regions = grow(&mesh, &topology);
        let planes = regions.planes.len() as u32;
        assert!(planes >= 2);
        let cone = |apex_z: f64| {
            Curved::Cone(crate::curved::Cone {
                apex: [0.0, 0.0, apex_z],
                axis: [0.0, 0.0, 1.0],
                ref_dir: [1.0, 0.0, 0.0],
                half_angle: 0.5,
                base: 1.0,
                concave: false,
            })
        };
        regions.curved.push(cone(0.0));
        regions.curved.push(cone(5.0));
        // A cone and a plane: the pair is kept for the correction of the conic.
        assert_eq!(cone_plane_border(&regions, planes, 0), Some((planes, 0)));
        // A cone and another curved face: nothing to correct, and no panic.
        assert!(regions.is_curved(planes + 1));
        assert_eq!(cone_plane_border(&regions, planes, planes + 1), None);
        // A cylinder is no cone.
        regions
            .curved
            .push(Curved::Cylinder(crate::cylinder::Cylinder {
                origin: [0.0; 3],
                axis: [0.0, 0.0, 1.0],
                ref_dir: [1.0, 0.0, 0.0],
                radius: 1.0,
                concave: false,
            }));
        assert_eq!(cone_plane_border(&regions, planes + 2, 0), None);
    }

    #[test]
    fn a_plane_that_grazes_a_cone_leaves_its_edge_a_chord() {
        // A plane that is all but tangent to a cone (the normals meet at under a degree along this chord, at 7.5
        // degrees at its end: the pieces of one fillet that fitting found): the points of the chord that are
        // moved onto the curve slide along it by more than the distance between them and pile up (three of the
        // seven came to one place). The spline through them doubled back on itself, and OpenCASCADE found the
        // wire of the face crossing itself: the edge stays the chord. A plane across the cone cuts a circle,
        // whose points do not slide.
        let grazing = |scale: f64, angles: [f64; 3]| {
            let apex = [120.70014958373947, 7.537648190246706, 53.7155696166561];
            let axis = [0.6397600287901167, -0.02371609662628344, -0.768208729658341];
            let normal = [
                0.023308650851460812,
                0.24629713784858115,
                0.9689140450437707,
            ];
            let (from, to) = (
                [120.764919, 7.543831, 53.711644],
                [121.063884, 7.630089, 53.682414],
            );
            let side = cross(axis, [0.0, 0.0, 1.0]);
            let ref_dir = side.map(|x| x / norm(side));
            let at = |v: [f64; 3]| turn_by(angles, v.map(|x| x * scale));
            let cone = Curved::Cone(crate::curved::Cone {
                apex: at(apex),
                axis: turn_by(angles, axis),
                ref_dir: turn_by(angles, ref_dir),
                half_angle: 47.17732878427393f64.to_radians(),
                base: 0.3 * scale,
                concave: false,
            });
            // turned about the origin the plane keeps its offset, and it grows with the size
            let plane = Plane {
                normal: turn_by(angles, normal),
                offset: 56.71485712123702 * scale,
            };
            intersection_curve(&cone, &plane, at(from), at(to), 6.1e-5 * scale).is_none()
        };
        let across = |scale: f64, angles: [f64; 3]| {
            let (alpha, height) = (0.6f64, 2.0 * scale);
            let axis = turn_by(angles, [0.0, 0.0, 1.0]);
            let cone = Curved::Cone(crate::curved::Cone {
                apex: turn_by(angles, [0.0; 3]),
                axis,
                ref_dir: turn_by(angles, [1.0, 0.0, 0.0]),
                half_angle: alpha,
                base: height,
                concave: false,
            });
            let plane = Plane {
                normal: axis,
                offset: height,
            };
            let radius = height * alpha.tan();
            let on_circle =
                |phi: f64| turn_by(angles, [radius * phi.cos(), radius * phi.sin(), height]);
            intersection_curve(
                &cone,
                &plane,
                on_circle(0.0),
                on_circle(1.0),
                6.1e-5 * scale,
            )
            .is_some()
        };
        for (scale, angles) in [
            (1.0, [0.0; 3]),
            (0.1, [0.0; 3]),
            (10.0, [0.0; 3]),
            (1.0, [0.4, -0.7, 1.1]),
        ] {
            assert!(
                grazing(scale, angles),
                "grazing, x{scale}, turned {angles:?}"
            );
            assert!(across(scale, angles), "across, x{scale}, turned {angles:?}");
        }
    }

    /// A closed mesh of four triangles, two of which stand beside one another on a cone about the vertical axis
    /// (apex at the origin, half angle of `alpha`) and on a plane that is `tilt` away from its tangent plane:
    /// the cone has one triangle with a chord on it, `PQ` between the two azimuths `-delta` and `delta` at one
    /// height, the plane has the other triangle beyond that chord, `width` across (a rectangle of two triangles
    /// beyond it, a pyramid of six, where `quad`). Sized by `scale` and turned by `angles`.
    fn cone_beside_a_flat_facet(
        shape: (f64, f64, f64, f64),
        scale: f64,
        angles: [f64; 3],
        flags: (bool, bool),
    ) -> Brep {
        let (mesh, topology, regions) =
            cone_beside_a_flat_facet_regions(shape, scale, angles, flags);
        build(&mesh, &topology, regions).unwrap()
    }

    /// The mesh, its topology and the regions of [`cone_beside_a_flat_facet`].
    fn cone_beside_a_flat_facet_regions(
        (alpha, tilt, delta, width): (f64, f64, f64, f64),
        scale: f64,
        angles: [f64; 3],
        (fit, quad): (bool, bool),
    ) -> (Mesh, Topology, Regions) {
        let rho = alpha.tan();
        let on_cone = |height: f64, azimuth: f64| {
            [
                height * rho * azimuth.cos(),
                height * rho * azimuth.sin(),
                height,
            ]
        };
        let (p, q, s) = (on_cone(1.0, -delta), on_cone(1.0, delta), on_cone(2.0, 0.0));
        // The plane holds the chord and leans from the tangent plane of the cone at azimuth 0 by `tilt`.
        let beta = alpha + tilt;
        let normal = [beta.cos(), 0.0, -beta.sin()];
        let across = [beta.sin(), 0.0, beta.cos()];
        let middle: [f64; 3] = std::array::from_fn(|i| (p[i] + q[i]) / 2.0);
        let beyond =
            |v: [f64; 3]| -> [f64; 3] { std::array::from_fn(|i| v[i] - width * across[i]) };
        let at = |v: [f64; 3]| turn_by(angles, v.map(|x| x * scale));
        // the corners of the cone (`P`, `Q`, the apex `S`) and of the plane: `R` beyond the middle of the chord, or
        // `R2` and `R1` beyond its ends
        let (corners, faces): (Vec<[f64; 3]>, &[[usize; 3]]) = if quad {
            (
                [p, q, beyond(q), s, beyond(p)].map(at).to_vec(),
                &[
                    [0, 1, 3],
                    [0, 1, 2],
                    [0, 2, 4],
                    [1, 2, 3],
                    [2, 4, 3],
                    [4, 0, 3],
                ],
            )
        } else {
            (
                [p, q, beyond(middle), s].map(at).to_vec(),
                &[[0, 1, 3], [1, 0, 2], [0, 3, 2], [1, 2, 3]],
            )
        };
        let centre: [f64; 3] = std::array::from_fn(|i| {
            corners.iter().map(|c| c[i]).sum::<f64>() / corners.len() as f64
        });
        let mut builder = MeshBuilder::new();
        // facets 0 and 1 are the ones of the cone and the plane; the others close the mesh
        for &face in faces {
            let [a, b, c] = face.map(|k| corners[k]);
            let n = cross(sub(b, a), sub(c, a));
            let from: [f64; 3] = std::array::from_fn(|i| (a[i] + b[i] + c[i]) / 3.0 - centre[i]);
            let ordered = if dot(n, from) < 0.0 {
                [a, c, b]
            } else {
                [a, b, c]
            };
            builder.push_triangle(ordered.map(|v| v.map(|x| x as f32)));
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let mut regions = Regions::none(mesh.triangles.len());
        let plane_normal = turn_by(angles, normal);
        regions.planes.push(Plane {
            normal: plane_normal,
            offset: dot(plane_normal, corners[0]),
        });
        regions.curved.push(Curved::Cone(crate::curved::Cone {
            apex: at([0.0; 3]),
            axis: turn_by(angles, [0.0, 0.0, 1.0]),
            ref_dir: turn_by(angles, [1.0, 0.0, 0.0]),
            half_angle: alpha,
            base: scale,
            concave: false,
        }));
        regions.original = vec![FREE; mesh.triangles.len()];
        // which triangle of the mesh is which: the plane has those without the apex, the cone the one with `P` and `Q`
        for (t, tri) in mesh.triangles.iter().enumerate() {
            let has = |c: [f64; 3]| {
                tri.iter().any(|&v| {
                    mesh.vertices[v as usize]
                        .iter()
                        .zip(c)
                        .all(|(&x, y)| (f64::from(x) - y).abs() < 1e-5 * scale)
                })
            };
            if !has(corners[3]) {
                regions.region_of[t] = 0;
            } else if has(corners[0]) && has(corners[1]) {
                regions.region_of[t] = 1;
            }
        }
        regions.fit = fit;
        regions.tolerance = 1e-6 * scale;
        regions.boundary_tolerance = 0.03 * scale;
        (mesh, topology, regions)
    }

    #[test]
    fn a_curve_that_fitting_adds_stays_within_what_fitting_may_add() {
        // A curve through three points that bows 0.05 over a plane in the middle, at any size.
        for scale in [0.1, 1.0, 10.0] {
            let curve = BSpline::interpolate(&[
                [0.0, 0.0, 0.0],
                [scale, 0.0, 0.05 * scale],
                [2.0 * scale, 0.0, 0.0],
                [3.0 * scale, 0.0, 0.0],
            ])
            .expect("a spline through four points");
            let off = |p: [f64; 3]| p[2].abs();
            assert!(curve_within(&curve, off, 0.06 * scale), "{scale}");
            assert!(!curve_within(&curve, off, 0.04 * scale), "{scale}");
            assert!(curve_within(&curve, off, f64::INFINITY), "{scale}");
        }
    }

    #[test]
    fn a_conic_that_bows_out_of_the_facet_beside_the_cone_leaves_their_edge_a_chord_in_fitting() {
        // The edge between a cone and a flat facet is the conic where they meet, a curve that bows away from the
        // chord. Where the plane all but touches the cone (8 degrees here) the curve runs far from a chord that lies
        // on both within the limit: farther than the facet is wide, it comes out through its far side and the wire
        // of the face crosses itself, so the edge stays the chord. A facet that is wide enough, or a plane that
        // crosses the cone, keep the conic.
        for (scale, angles) in [
            (1.0, [0.0; 3]),
            (0.1, [0.0; 3]),
            (10.0, [0.0; 3]),
            (1.0, [0.4, -0.7, 1.1]),
        ] {
            let splines = |tilt_degrees: f64, width: f64| {
                let brep = cone_beside_a_flat_facet(
                    (60.0f64.to_radians(), tilt_degrees.to_radians(), 0.1, width),
                    scale,
                    angles,
                    (true, false),
                );
                assert_eq!(
                    brep.conical_faces, 1,
                    "tilt {tilt_degrees}, width {width}, x{scale}, turned {angles:?}"
                );
                assert_closed(&brep);
                brep.curves
                    .iter()
                    .filter(|c| matches!(c, Curve::Spline(_)))
                    .count()
            };
            assert_eq!(splines(8.0, 0.4), 1, "wide, x{scale}, turned {angles:?}");
            assert_eq!(
                splines(40.0, 0.02),
                1,
                "across, x{scale}, turned {angles:?}"
            );
            assert_eq!(splines(8.0, 0.02), 0, "narrow, x{scale}, turned {angles:?}");
        }
    }

    #[test]
    fn a_flat_face_whose_conic_crosses_its_far_side_is_kept_where_giving_it_back_costs_more() {
        // The plane all but touches the cone (8 degrees) and the face is a rectangle of two triangles beside the chord
        // of the conic. Where the conic bows into the rectangle (the width is negative: the other side of the chord)
        // it comes out through the far side and the loop of the face crosses itself: `attempt` builds the face and says
        // which it is, and the rounds keep it, because the chord of the cone that is left without it is off the cone by
        // more than the spline that the file has, which is on both surfaces. A rectangle on the other side of the chord
        // has a loop that does not cross.
        for (scale, angles) in [
            (1.0, [0.0; 3]),
            (0.1, [0.0; 3]),
            (10.0, [0.0; 3]),
            (1.0, [0.4, -0.7, 1.1]),
        ] {
            let shape = |width: f64| (60.0f64.to_radians(), 8.0f64.to_radians(), 0.1, width);
            let crossing = |width: f64| {
                let (mesh, topology, regions) =
                    cone_beside_a_flat_facet_regions(shape(width), scale, angles, (false, true));
                let cx = Context {
                    mesh: &mesh,
                    topology: &topology,
                    positions: mesh.vertices.iter().map(|v| v.map(f64::from)).collect(),
                    exact: false,
                    bounds: None,
                    exacted: Default::default(),
                };
                match attempt(&cx, &regions, &[]).unwrap() {
                    Attempt::Done(_, _, crossing) => crossing,
                    _ => panic!("the faces are built, x{scale}, turned {angles:?}"),
                }
            };
            assert_eq!(crossing(-0.01), [(0, 2)], "x{scale}, turned {angles:?}");
            assert!(crossing(0.01).is_empty(), "x{scale}, turned {angles:?}");
            let brep = cone_beside_a_flat_facet(shape(-0.01), scale, angles, (false, true));
            assert_eq!(brep.planar_faces, 1, "x{scale}, turned {angles:?}");
            assert_eq!(brep.conical_faces, 1, "x{scale}, turned {angles:?}");
            assert_closed(&brep);
        }
    }

    #[test]
    fn a_flat_face_whose_conic_crosses_its_far_side_goes_back_where_that_declares_no_more_than_the_noise()
     {
        // The same rectangle and cone, with the file as rough as the chord that the cone is left with: a mesh whose numbers
        // were rounded (`Regions::noise`) by more than the chord is off the cone. Giving the face back declares no more than
        // that noise and adds one face (two triangles for one flat face), so the rounds give it back where they kept it
        // before: the rectangle is two loose triangles and the cone is the one face that the file has on a surface.
        for (scale, angles) in [
            (1.0, [0.0; 3]),
            (0.1, [0.0; 3]),
            (10.0, [0.0; 3]),
            (1.0, [0.4, -0.7, 1.1]),
        ] {
            let built = |width: f64, noise: f64| {
                let (mesh, topology, mut regions) = cone_beside_a_flat_facet_regions(
                    (60.0f64.to_radians(), 8.0f64.to_radians(), 0.1, width),
                    scale,
                    angles,
                    (false, true),
                );
                regions.noise = noise * scale;
                (
                    build(&mesh, &topology, regions).unwrap(),
                    mesh.triangles.len(),
                )
            };
            // rough: the flat face goes back, the cone stays
            let (rough, triangles) = built(-0.01, 0.02);
            assert_eq!(rough.planar_faces, 0, "rough, x{scale}, turned {angles:?}");
            assert_eq!(rough.conical_faces, 1, "rough, x{scale}, turned {angles:?}");
            assert_eq!(
                rough.faces.len(),
                triangles,
                "rough, x{scale}, turned {angles:?}"
            );
            assert_closed(&rough);
            // exact: kept, as before
            let (exact, _) = built(-0.01, 0.0);
            assert_eq!(exact.planar_faces, 1, "exact, x{scale}, turned {angles:?}");
            assert_eq!(exact.conical_faces, 1, "exact, x{scale}, turned {angles:?}");
            // a rectangle beside the chord, on the other side: no crossing, nothing to give back, whatever the noise
            let (beside, _) = built(0.01, 0.02);
            assert_eq!(
                beside.planar_faces, 1,
                "beside, x{scale}, turned {angles:?}"
            );
        }
    }

    #[test]
    fn a_loop_that_touches_crosses_or_folds_back_on_itself_is_no_outline() {
        // A square with a needle cut into it from the top: the tip of the needle lies a tenth of a tolerance
        // from the bottom side (a loop that touches itself without sharing a vertex), a bow-tie (two sides that
        // cross), a corner that folds back along the side before it (a spur), and a clean square with the needle
        // short of the bottom side. The same at a tenth of the size, ten times the size and turned.
        let tolerance = 1e-5;
        let ids = |n: u32| (0..n).map(Some).collect::<Vec<Option<u32>>>();
        for (scale, angles) in [
            (1.0, [0.0; 3]),
            (0.1, [0.0; 3]),
            (10.0, [0.0; 3]),
            (1.0, [0.4, -0.7, 1.1]),
        ] {
            let loop_of = |points: &[[f64; 2]]| -> Vec<[f64; 3]> {
                points
                    .iter()
                    .map(|p| turn_by(angles, [p[0] * scale, p[1] * scale, 0.0]))
                    .collect()
            };
            let needle = |tip: f64| {
                loop_of(&[
                    [0.0, 0.0],
                    [10.0, 0.0],
                    [10.0, 10.0],
                    [5.5, 10.0],
                    [5.0, tip],
                    [4.5, 10.0],
                    [0.0, 10.0],
                ])
            };
            let (tol, tip) = (tolerance * scale, 0.1 * tolerance);
            assert!(
                loop_touches_itself(&needle(tip), &ids(7), tol),
                "touching, x{scale}"
            );
            assert!(
                !loop_touches_itself(&needle(1.0), &ids(7), tol),
                "clean, x{scale}"
            );
            let bow_tie = loop_of(&[[0.0, 0.0], [10.0, 10.0], [10.0, 0.0], [0.0, 10.0]]);
            assert!(
                loop_touches_itself(&bow_tie, &ids(4), tol),
                "bow-tie, x{scale}"
            );
            let spur = loop_of(&[
                [0.0, 0.0],
                [10.0, 0.0],
                [10.0, 10.0],
                [10.0, 5.0],
                [0.0, 10.0],
            ]);
            assert!(loop_touches_itself(&spur, &ids(5), tol), "spur, x{scale}");
            // The seam of a surface that goes all round: its loop runs up the seam and, after the circle at the top,
            // down it again (the same segment, the other way): by design, not a touch.
            let seam: Vec<[f64; 3]> = [
                [0.0, 0.0, 0.0],
                [0.0, 0.0, 10.0],
                [0.0, 0.0, 10.0],
                [0.0, 0.0, 0.0],
            ]
            .iter()
            .map(|p| turn_by(angles, p.map(|x| x * scale)))
            .collect();
            let run = |first: u32| [Some(first), Some(1), Some(first), Some(2)];
            assert!(!loop_touches_itself(&seam, &run(0), tol), "seam, x{scale}");
        }
    }

    #[test]
    fn two_curves_of_one_flat_loop_that_cross_make_it_no_outline_though_their_ends_do_not_touch() {
        for scale in [0.1, 1.0, 10.0] {
            let tol = 1e-4 * scale;
            let through = |line: &[[f64; 2]]| {
                let points: Vec<[f64; 3]> = line
                    .iter()
                    .map(|p| [p[0] * scale, p[1] * scale, 0.0])
                    .collect();
                BSpline::interpolate(&points).expect("a curve through the points")
            };
            // Two edges between the same two corners, each an S (up and then down, down and then up): they cross between the
            // points of either, as the two edges of a flat face do where it is a thin neck between two parts of a cone.
            let s = |k: f64| through(&[[0.0, 0.0], [3.0, k], [6.0, -k], [10.0, 0.0]]);
            let at = |v: u32| [10.0 * scale * f64::from(v), 0.0, 0.0];
            let judged = |splines: Vec<BSpline>| {
                let segments = Segments {
                    ends: vec![[0, 1], [0, 1]],
                    curve: vec![Curve::Spline(0), Curve::Spline(1)],
                    of: Vec::new(),
                    forward: Vec::new(),
                    extras: Vec::new(),
                    splines,
                    deviation: 0.0,
                };
                // Out along the first, back along the second.
                let (nodes, chords) = outline_points(&[(0, true), (1, false)], &segments, at);
                chords_cross(&nodes, &chords, [0.0, 0.0, 1.0], 1e-3 * tol)
            };
            assert!(judged(vec![s(1.0), s(-1.0)]), "crossing, x{scale}");
            // A curve that dips below the other and meets it only at the corners, or that runs a hair over it (a thin face,
            // not a crossing).
            let dip = through(&[[0.0, 0.0], [2.5, -2.0], [7.5, -2.0], [10.0, 0.0]]);
            assert!(!judged(vec![s(1.0), dip]), "apart, x{scale}");
            let near = |k: f64| through(&[[0.0, 0.0], [2.5, k], [7.5, k], [10.0, 0.0]]);
            assert!(
                !judged(vec![near(1.0), near(1.0 + 0.5e-4)]),
                "side by side, x{scale}"
            );
        }
    }

    /// `chords_cross` as it was before the chords that do not overlap were left out of the comparison.
    fn plain_chords_cross(
        nodes: &[[f64; 3]],
        segments: &[u32],
        normal: [f64; 3],
        margin: f64,
    ) -> bool {
        let n = nodes.len();
        let side = |a: [f64; 3], b: [f64; 3], p: [f64; 3]| {
            let along = sub(b, a);
            dot(normal, cross(along, sub(p, a))) / norm(along).max(f64::MIN_POSITIVE)
        };
        for i in 0..n {
            let (a, b) = (nodes[i], nodes[(i + 1) % n]);
            for j in i + 2..n {
                if (i == 0 && j == n - 1) || segments[i] == segments[j] {
                    continue;
                }
                let (c, d) = (nodes[j], nodes[(j + 1) % n]);
                let across =
                    |s: f64, t: f64| s.abs() > margin && t.abs() > margin && (s < 0.0) != (t < 0.0);
                if across(side(a, b, c), side(a, b, d)) && across(side(c, d, a), side(c, d, b)) {
                    return true;
                }
            }
        }
        false
    }

    #[test]
    fn the_chords_that_cross_are_found_as_by_comparing_every_pair_in_a_plane_of_any_direction() {
        // Loops of random points (they cross) and of points round a centre in order of angle (they never do), in planes of
        // every direction, the chords of three to a segment: only chords that overlap along the longest axis can cross, so
        // the answer is that of comparing every pair.
        let mut state = 0x2545_f491_4f6c_dd1du64;
        let mut next = move || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        let (mut crossed, mut clear) = (0, 0);
        for round in 0..600 {
            let normal = {
                let v = [next() - 0.5, next() - 0.5, next() - 0.5];
                let l = norm(v);
                v.map(|x| x / l)
            };
            let helper = if normal[0].abs() < 0.9 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            };
            let u = {
                let c = cross(normal, helper);
                let l = norm(c);
                c.map(|x| x / l)
            };
            let w = cross(normal, u);
            let n = 4 + round % 37;
            let mut spots: Vec<(f64, f64)> = if round % 2 == 0 {
                (0..n).map(|_| (10.0 * next(), 10.0 * next())).collect()
            } else {
                let mut angles: Vec<f64> = (0..n).map(|_| std::f64::consts::TAU * next()).collect();
                angles.sort_by(f64::total_cmp);
                angles
                    .iter()
                    .map(|a| {
                        let r = 3.0 + 4.0 * next();
                        (r * a.cos(), r * a.sin())
                    })
                    .collect()
            };
            // Some chords of zero length, as the samples of a curve end where its neighbour begins.
            if round % 5 == 0 {
                spots[1] = spots[0];
            }
            let nodes: Vec<[f64; 3]> = spots
                .iter()
                .map(|&(x, y)| std::array::from_fn(|k| x * u[k] + y * w[k]))
                .collect();
            let segments: Vec<u32> = (0..n).map(|i| (i / 3) as u32).collect();
            let sweep = chords_cross(&nodes, &segments, normal, 1e-6);
            assert_eq!(
                sweep,
                plain_chords_cross(&nodes, &segments, normal, 1e-6),
                "round {round}"
            );
            if sweep {
                crossed += 1;
            } else {
                clear += 1;
            }
        }
        assert!(
            crossed > 100 && clear > 100,
            "{crossed} cross, {clear} clear"
        );
    }

    /// `loop_touches_itself` as it was before the chords far apart were left out of the comparison.
    fn plain_loop_touches_itself(
        nodes: &[[f64; 3]],
        segments: &[Option<u32>],
        tolerance: f64,
    ) -> bool {
        let n = nodes.len();
        let chord = |i: usize| (nodes[i % n], nodes[(i + 1) % n]);
        let length: Vec<f64> = (0..n)
            .map(|i| {
                let (a, b) = chord(i);
                norm(sub(b, a))
            })
            .collect();
        let total: f64 = length.iter().sum();
        for i in 0..n {
            let (a, b) = chord(i);
            let (_, c) = chord(i + 1);
            if segments[i].is_some()
                && segments[(i + 1) % n].is_some()
                && segments[i] != segments[(i + 1) % n]
                && dot(sub(b, a), sub(c, b)) < 0.0
                && (segment_gap(a, b, c, c) <= tolerance || segment_gap(b, c, a, a) <= tolerance)
            {
                return true;
            }
            let mut between = 0.0;
            for j in i + 2..n {
                between += length[j - 1];
                if i == 0 && j == n - 1 {
                    continue;
                }
                let around = total - between - length[i] - length[j];
                if segments[i].is_none()
                    || segments[j].is_none()
                    || segments[i] == segments[j]
                    || between.min(around) <= 2.0 * tolerance
                {
                    continue;
                }
                let (c, d) = chord(j);
                if segment_gap(a, b, c, d) <= tolerance {
                    return true;
                }
            }
        }
        false
    }

    #[test]
    fn loops_are_judged_as_they_were_when_the_chords_far_apart_are_left_out() {
        // Loops of chords that wander about a few tolerances (so that some touch and some come near), of every size, at
        // a thousandth to a thousand times the scale, moved far from the origin and turned.
        let mut seed = 17u64;
        let mut random = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let (mut touching, mut clean) = (0, 0);
        for (scale, away) in [(0.001, 0.0), (1.0, 0.0), (1.0, 5000.0), (1000.0, 300.0)] {
            for case in 0..120 {
                let n = 3 + case % 40;
                let tolerance = 0.01 * scale;
                let step = (1 + case % 7) as f64 * 8.0 * tolerance;
                let (mut x, mut y, mut z) = (0.0, 0.0, 0.0);
                let mut flat: Vec<[f64; 3]> = (0..n)
                    .map(|_| {
                        x += step * (random() - 0.5) * 4.0;
                        y += step * (random() - 0.5) * 4.0;
                        z += step * (random() - 0.5) * 0.4;
                        [x + away, y, z]
                    })
                    .collect();
                if case % 2 == 1 && n > 3 {
                    // A corner that comes to within about the tolerance of a chord that is not its neighbour.
                    let k = case % (n - 2);
                    let near: [f64; 3] = std::array::from_fn(|i| {
                        0.5 * (flat[k][i] + flat[k + 1][i])
                            + tolerance * (0.6 + 0.8 * random()) * (random() - 0.5) * 2.0
                    });
                    flat.push(near);
                    flat.push([x + away + step, y - step, z]);
                }
                let nodes: Vec<[f64; 3]> =
                    flat.iter().map(|&p| turn_by([0.3, -0.5, 0.9], p)).collect();
                let n = nodes.len();
                let segments: Vec<Option<u32>> = (0..n)
                    .map(|i| {
                        if random() < 0.1 {
                            None
                        } else {
                            Some(i as u32 / 2)
                        }
                    })
                    .collect();
                let (fast, plain) = (
                    loop_touches_itself(&nodes, &segments, tolerance),
                    plain_loop_touches_itself(&nodes, &segments, tolerance),
                );
                assert_eq!(fast, plain, "scale {scale}, case {case}");
                if plain {
                    touching += 1;
                } else {
                    clean += 1;
                }
            }
        }
        assert!(
            touching > 50 && clean > 50,
            "{touching} touching, {clean} clean"
        );
    }

    #[test]
    fn two_chords_within_the_tolerance_are_found_on_whichever_axis_they_are_apart_and_far_from_the_origin()
     {
        // A ring that pinches: chord 0 and chord 4 run side by side `gap` tolerances apart, with a long way round on both
        // sides, so that nothing but the gap between them is in question. The boxes of the two chords are `gap`
        // tolerances apart along one axis and overlap along the others, and the loop is moved far from the origin.
        for (scale, away) in [(0.1, 0.0), (1.0, 0.0), (1.0, 3.0e4), (10.0, -2.0e3)] {
            let tolerance = 1e-3 * scale;
            for axis in 0..3 {
                for (gap, touching) in [
                    (0.5, true),
                    (0.8, true),
                    (0.999, true),
                    (1.5, false),
                    (3.0, false),
                ] {
                    let pinch = gap * tolerance;
                    // (along, apart) of the eight corners: chord 0 goes out along the axis and chord 4 comes back
                    // along it `pinch` away, after a way round (chords 1 to 3) that is wide everywhere; the other way
                    // round (chords 5 to 7) is as wide
                    let flat = [
                        (0.0, 0.0),
                        (10.0 * scale, 0.0),
                        (16.0 * scale, -3.0 * scale),
                        (16.0 * scale, 3.0 * scale),
                        (10.0 * scale, pinch),
                        (0.0, pinch),
                        (-6.0 * scale, 4.0 * scale),
                        (-6.0 * scale, -4.0 * scale),
                    ];
                    let nodes: Vec<[f64; 3]> = flat
                        .iter()
                        .map(|&(along, apart)| {
                            let mut at = [away; 3];
                            at[axis] += apart;
                            at[(axis + 1) % 3] += along;
                            at
                        })
                        .collect();
                    let ids: Vec<Option<u32>> = (0..8).map(Some).collect();
                    let found = loop_touches_itself(&nodes, &ids, tolerance);
                    assert_eq!(
                        found,
                        plain_loop_touches_itself(&nodes, &ids, tolerance),
                        "scale {scale}, axis {axis}, gap {gap}"
                    );
                    assert_eq!(found, touching, "scale {scale}, axis {axis}, gap {gap}");
                }
            }
        }
    }

    /// A double pyramid on a regular polygon of 16 sides (radius 1 times `scale`, turned by `angles`), whose top
    /// fan of 16 triangles is one region of the surface that `surface` makes from the turned centre of the
    /// polygon, its axis and its reference direction: the ring of the fan is a loop of chords round the axis.
    fn fan_of_a_double_pyramid(
        scale: f64,
        angles: [f64; 3],
        surface: impl Fn([f64; 3], [f64; 3], [f64; 3]) -> Curved,
    ) -> Brep {
        let sides = 16;
        let at = |p: [f64; 3]| turn_by(angles, p.map(|x| x * scale)).map(|x| x as f32);
        let (top, bottom) = (at([0.0, 0.0, 1.0]), at([0.0, 0.0, -1.0]));
        let ring: Vec<[f32; 3]> = (0..sides)
            .map(|k| {
                let phi = std::f64::consts::TAU * k as f64 / sides as f64;
                at([phi.cos(), phi.sin(), 0.0])
            })
            .collect();
        let mut builder = MeshBuilder::new();
        for k in 0..sides {
            builder.push_triangle([top, ring[k], ring[(k + 1) % sides]]);
        }
        for k in 0..sides {
            builder.push_triangle([bottom, ring[(k + 1) % sides], ring[k]]);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let mut regions = Regions::none(mesh.triangles.len());
        regions.curved.push(surface(
            turn_by(angles, [0.0; 3]),
            turn_by(angles, [0.0, 0.0, 1.0]),
            turn_by(angles, [1.0, 0.0, 0.0]),
        ));
        regions.original = vec![FREE; mesh.triangles.len()];
        for t in 0..sides {
            regions.region_of[t] = 0;
        }
        regions.tolerance = 1e-6 * scale;
        // the chords of the ring sag by a hundredth of the size, as the facets of the fan do
        regions.boundary_tolerance = 0.03 * scale;
        build(&mesh, &topology, regions).unwrap()
    }

    #[test]
    fn a_cone_or_a_torus_about_a_point_with_a_ring_of_chords_goes_back_to_triangles() {
        // The facets that meet at the top of a double pyramid lie on a cone of a half right angle about the
        // vertical axis (apex at the vertex), or on a tube that crosses its own axis (its major radius a ninth of
        // its minor one) whose tip is there. Their ring is a loop of chords round the axis, and no seam or second
        // loop reaches the point: OpenCASCADE finds the wire of such a face crossing itself, so the face goes back
        // to triangles. (A cap bounded by one circle is a face: the dome.)
        for (scale, angles) in [
            (1.0, [0.0; 3]),
            (0.1, [0.0; 3]),
            (10.0, [0.0; 3]),
            (1.0, [0.4, -0.7, 1.1]),
        ] {
            let top = |centre: [f64; 3], axis: [f64; 3]| {
                std::array::from_fn(|i| centre[i] + scale * axis[i])
            };
            let cone = fan_of_a_double_pyramid(scale, angles, |centre, axis, ref_dir| {
                Curved::Cone(crate::curved::Cone {
                    apex: top(centre, axis),
                    axis: axis.map(|x| -x),
                    ref_dir,
                    half_angle: std::f64::consts::FRAC_PI_4,
                    base: scale,
                    concave: false,
                })
            });
            assert_eq!(cone.conical_faces, 0, "cone, x{scale}, turned {angles:?}");
            assert_eq!(cone.faces.len(), 32, "cone, x{scale}, turned {angles:?}");
            assert_closed(&cone);
            let torus = fan_of_a_double_pyramid(scale, angles, |centre, axis, ref_dir| {
                Curved::Torus(crate::curved::Torus {
                    centre,
                    axis,
                    ref_dir,
                    major: 0.1 * scale,
                    minor: 0.9 * scale,
                    concave: false,
                })
            });
            assert_eq!(
                torus.toroidal_faces, 0,
                "torus, x{scale}, turned {angles:?}"
            );
            assert_eq!(torus.faces.len(), 32, "torus, x{scale}, turned {angles:?}");
            assert_closed(&torus);
            // A horn torus, whose tube touches its own axis (the radii are equal), is no better.
            let horn = fan_of_a_double_pyramid(scale, angles, |centre, axis, ref_dir| {
                Curved::Torus(crate::curved::Torus {
                    centre,
                    axis,
                    ref_dir,
                    major: 0.5 * scale,
                    minor: 0.5 * scale,
                    concave: false,
                })
            });
            assert_eq!(horn.toroidal_faces, 0, "horn, x{scale}, turned {angles:?}");
            assert_eq!(horn.faces.len(), 32, "horn, x{scale}, turned {angles:?}");
            assert_closed(&horn);
        }
    }

    /// Euler-Poincare: V - E + F - holes = 2 - 2 * genus, for one shell.
    fn genus(brep: &Brep) -> i64 {
        let characteristic = brep.points.len() as i64 - brep.edges.len() as i64
            + brep.faces.len() as i64
            - holes(brep) as i64;
        (2 - characteristic) / 2
    }

    /// Every edge is used by exactly two loops, running opposite ways.
    fn assert_closed(brep: &Brep) {
        let mut uses = vec![[0u32; 2]; brep.edges.len()];
        for face in &brep.faces {
            for l in brep.loops_of(face) {
                for o in brep.edges_of(l) {
                    uses[o.edge as usize][usize::from(o.forward)] += 1;
                }
            }
        }
        assert!(uses.iter().all(|&u| u == [1, 1]), "{uses:?}");
    }

    #[test]
    fn a_round_pin_is_two_caps_and_a_cylinder_with_a_seam() {
        let brep = brep_with_cylinders(&prism(&polygon(32, 5.0, [10.0, 20.0], 0.3), 0.0, 12.0));
        assert_eq!(
            (brep.faces.len(), brep.planar_faces, brep.cylindrical_faces),
            (3, 2, 1)
        );
        // Two circles and the seam, joining the two points that end them.
        assert_eq!((brep.edges.len(), brep.points.len()), (3, 2));
        assert_eq!(
            brep.curves
                .iter()
                .filter(|c| matches!(c, Curve::Circle { .. }))
                .count(),
            2
        );
        assert_eq!(genus(&brep), 0);
        assert_closed(&brep);

        // The wall is one loop that goes round, up the seam, back round, down the seam.
        let wall = brep
            .faces
            .iter()
            .find(|f| matches!(f.surface, Surface::Curved(_)))
            .expect("a cylindrical face");
        assert!(wall.same_sense);
        let loops = brep.loops_of(wall);
        assert_eq!(loops.len(), 1);
        let ring = brep.edges_of(&loops[0]);
        assert_eq!(ring.len(), 4);
        let seam: Vec<_> = ring
            .iter()
            .filter(|o| ring.iter().filter(|p| p.edge == o.edge).count() == 2)
            .collect();
        assert_eq!(seam.len(), 2);
        assert_ne!(seam[0].forward, seam[1].forward);
    }

    #[test]
    fn a_round_hole_is_a_cylinder_that_faces_the_axis() {
        let (outer, inner) = square_with_round_hole(20.0, 16, 6.0);
        let brep = brep_with_cylinders(&holed_prism(&outer, &inner, 0.0, 8.0));
        // top and bottom with a hole, four outer walls, the wall of the hole
        assert_eq!(
            (brep.faces.len(), brep.planar_faces, brep.cylindrical_faces),
            (7, 6, 1)
        );
        assert_eq!(holes(&brep), 2);
        assert_eq!(genus(&brep), 1);
        assert_closed(&brep);
        let wall = brep
            .faces
            .iter()
            .find(|f| matches!(f.surface, Surface::Curved(_)))
            .expect("a cylindrical face");
        assert!(!wall.same_sense, "its normal points into the hole");
        let Surface::Curved(index) = wall.surface else {
            unreachable!()
        };
        let Curved::Cylinder(cylinder) = brep.curved[index as usize] else {
            panic!("a cylinder");
        };
        assert!(cylinder.concave);
        assert_eq!(cylinder.radius, 6.0);
    }

    #[test]
    fn a_bore_stays_a_cylinder_where_the_flat_face_that_touches_itself_at_its_rim_goes_back() {
        use crate::testutil::turned;
        // A plate with a round bore whose top face has one triangle apart as a flat region of its own (the same
        // plane, another region), with one corner on the rim: the rest of the top face touches itself there, is
        // no disc with holes, and goes back to triangles; the corner of the mesh that was where three regions
        // met is then one of many on the rim, and the bore, which was given back in the same round for the start
        // of its circle, is judged again and stays one cylinder. At every size, turned or not, and at three meshes (192, 256
        // and 384 facets round the bore: the chords of its rim against loose triangles are fine).
        for per_side in [48, 64, 96] {
            for scale in [0.1, 1.0, 10.0] {
                for angles in [[0.0; 3], [0.4, -0.7, 1.1]] {
                    let (outer, inner) =
                        square_with_round_hole(20.0 * scale, per_side, 6.0 * scale);
                    let plate = holed_prism(&outer, &inner, 0.0, (8.0 * scale) as f32);
                    let mut builder = MeshBuilder::new();
                    for t in turned(&plate, angles, [0.0; 3]) {
                        builder.push_triangle(t);
                    }
                    let mesh = builder.finish();
                    let topology = Topology::build(&mesh).unwrap();
                    let mut regions = grow(&mesh, &topology);
                    crate::shapes::find(&mesh, &topology, &mut regions);
                    let planes = regions.planes.len();
                    let wall = (planes..regions.count())
                        .find(|&r| regions.curved(r as u32).kind() == Kind::Cylinder)
                        .expect("the bore") as u32;
                    let mut rim = vec![false; mesh.vertices.len()];
                    for (t, corners) in mesh.triangles.iter().enumerate() {
                        if regions.region_of[t] == wall {
                            corners.iter().for_each(|&v| rim[v as usize] = true);
                        }
                    }
                    // A triangle of a flat face with exactly one corner on a rim.
                    let apart = (0..mesh.triangles.len())
                        .find(|&t| {
                            let r = regions.region_of[t];
                            r != FREE
                                && !regions.is_curved(r)
                                && mesh.triangles[t]
                                    .iter()
                                    .filter(|&&v| rim[v as usize])
                                    .count()
                                    == 1
                        })
                        .expect("a triangle of a flat face with one corner on the rim");
                    let plane = regions.planes[regions.region_of[apart] as usize];
                    regions.planes.push(plane);
                    for r in regions.region_of.iter_mut() {
                        if *r != FREE && *r as usize >= planes {
                            *r += 1; // the curved regions come after the flat ones
                        }
                    }
                    regions.region_of[apart] = planes as u32;
                    let brep = build(&mesh, &topology, regions).unwrap();
                    assert_eq!(
                        brep.cylindrical_faces, 1,
                        "{per_side} per side, x{scale}, turned {angles:?}: the bore"
                    );
                    assert_closed(&brep);
                }
            }
        }
    }

    #[test]
    fn a_rounded_corner_is_an_arc_between_two_tangent_lines() {
        let brep = brep_with_cylinders(&prism(&rounded_square(20.0, 5.0, 6), 0.0, 10.0));
        // two caps, four walls, the rounded corner
        assert_eq!(
            (brep.faces.len(), brep.planar_faces, brep.cylindrical_faces),
            (7, 6, 1)
        );
        assert_eq!(genus(&brep), 0);
        assert_closed(&brep);
        let wall = brep
            .faces
            .iter()
            .find(|f| matches!(f.surface, Surface::Curved(_)))
            .expect("a cylindrical face");
        assert!(wall.same_sense);
        // an arc at the bottom, a line up, an arc back, a line down
        let ring = brep.edges_of(&brep.loops_of(wall)[0]);
        let arcs = ring
            .iter()
            .filter(|o| matches!(brep.curves[o.edge as usize], Curve::Circle { .. }))
            .count();
        assert_eq!((ring.len(), arcs), (4, 2));
        // Its corners are on the walls: round numbers.
        for p in &brep.points {
            for c in p {
                assert!(
                    [0.0, 5.0, 10.0, 15.0, 20.0]
                        .iter()
                        .any(|r| (c - r).abs() < 1e-9)
                        || (c - 15.0).abs() < 5.0 + 1e-9,
                    "{p:?}"
                );
            }
        }
    }

    #[test]
    fn a_pin_with_a_lifted_rim_corner_is_not_a_cylinder() {
        // One corner of the rim lifted: the cap is no longer flat and a facet beside
        // it is two triangles, so the wall is not a clean cylinder.
        let mut triangles = prism(&polygon(32, 5.0, [0.0, 0.0], 0.0), 0.0, 12.0);
        let tallest = triangles
            .iter()
            .flatten()
            .map(|p| p[2])
            .fold(f32::MIN, f32::max);
        for t in &mut triangles {
            for p in t.iter_mut() {
                if p[2] == tallest && (p[0] - 5.0).abs() < 1e-6 && p[1].abs() < 1e-6 {
                    p[2] += 0.5; // one corner of the rim lifted
                }
            }
        }
        let brep = brep_with_cylinders(&triangles);
        assert_eq!(brep.cylindrical_faces, 0);
        assert_closed(&brep);
        assert_eq!(genus(&brep), 0);
    }

    #[test]
    fn a_chamfered_pin_has_a_cone_joined_to_the_cylinder_by_a_circle() {
        let brep = brep_with_cylinders(&revolution(
            &[
                (0.0, 0.0),
                (5.0, 0.0),
                (5.0, 11.0),
                (4.0, 12.0),
                (0.0, 12.0),
            ],
            48,
        ));
        assert_eq!(
            (
                brep.faces.len(),
                brep.planar_faces,
                brep.cylindrical_faces,
                brep.conical_faces
            ),
            (4, 2, 1, 1)
        );
        // Three circles (the bottom, the join of the chamfer, the top) and two seams.
        let circles = brep
            .curves
            .iter()
            .filter(|c| matches!(c, Curve::Circle { .. }))
            .count();
        assert_eq!((brep.edges.len(), circles, brep.points.len()), (5, 3, 3));
        assert_eq!(genus(&brep), 0);
        assert_closed(&brep);
        // Both seams are straight lines, and the circles start where the seams do.
        let lines = brep
            .curves
            .iter()
            .filter(|c| matches!(c, Curve::Line))
            .count();
        assert_eq!(lines, 2);
    }

    #[test]
    fn a_cone_and_a_cylinder_whose_axes_miss_by_a_chord_of_their_ring_meet_in_a_circle() {
        use crate::curved::Cone;
        use crate::cylinder::Cylinder;
        // The surfaces are fitted on their own to corners that are a little off the curve where they meet: coaxial
        // in the design, their axes miss by a thousandth of a millimetre (2.5 times eight tolerances here) and they
        // still meet in a circle; a countersink beside a counterbore, a tenth of a millimetre off, in a curve of
        // its own. The same at a tenth of the size and ten times it.
        for scale in [0.1, 1.0, 10.0] {
            let mut regions = Regions::none(0);
            regions.tolerance = 5e-5 * scale;
            regions.chord_base = 3.3e-5 * 100.0 * scale; // a part of 100 mm
            let mut meet = |miss: f64| {
                regions.curved = vec![
                    Curved::Cylinder(Cylinder {
                        origin: [miss * scale, 0.0, 0.0],
                        axis: [0.0, 0.0, 1.0],
                        ref_dir: [1.0, 0.0, 0.0],
                        radius: 5.0 * scale,
                        concave: false,
                    }),
                    Curved::Cone(Cone {
                        apex: [0.0, 0.0, 6.0 * scale],
                        axis: [0.0, 0.0, -1.0],
                        ref_dir: [1.0, 0.0, 0.0],
                        half_angle: std::f64::consts::FRAC_PI_4,
                        base: 1.0 * scale,
                        concave: false,
                    }),
                ];
                classify(&regions, &[], 0, 1)
            };
            assert!(matches!(meet(1e-3), Boundary::Circle(_)), "x{scale}");
            assert!(matches!(meet(1e-1), Boundary::Crossing), "x{scale}");
        }
    }

    #[test]
    fn the_seam_of_a_torus_is_an_arc_of_its_profile() {
        let mut profile = vec![(0.0, 0.0), (5.0, 0.0)];
        profile.extend(arc((3.5, 10.5), 1.5, 0.0, std::f64::consts::FRAC_PI_2, 24));
        profile.push((0.0, 12.0));
        let brep = brep_with_cylinders(&revolution(&profile, 48));
        assert_eq!((brep.faces.len(), brep.toroidal_faces), (4, 1));
        assert_eq!(genus(&brep), 0);
        assert_closed(&brep);
        // The seam is an arc with the radius of the tube, in a plane through the axis.
        let seam = brep
            .curves
            .iter()
            .find_map(|c| match c {
                Curve::Circle { radius, axis, .. } if (radius - 1.5).abs() < 1e-9 => Some(*axis),
                _ => None,
            })
            .expect("an arc of radius 1.5");
        assert!(seam[2].abs() < 1e-9, "its axis is horizontal: {seam:?}");
    }

    #[test]
    fn a_cube_of_whole_numbers_is_exactly_where_it_was() {
        let brep = brep_of(&cube([0.0, 0.0, 0.0], 10.0, false), true);
        assert!(brep.max_distance < 1e-12, "{}", brep.max_distance);
        assert!(brep.mean_distance <= brep.max_distance);
    }

    #[test]
    fn rounding_to_decimals_is_part_of_the_distance() {
        // 25.4 is stored as 25.399999619: the file has 25.4, 3.8e-7 further out on
        // each axis, so a corner of the cube is 3.8e-7 * sqrt(3) from its vertex.
        let brep = brep_of(&cube([0.0, 0.0, 0.0], 25.4, false), true);
        assert!(
            (6.0e-7..7.2e-7).contains(&brep.max_distance),
            "{}",
            brep.max_distance
        );
        assert!(brep.mean_distance > 0.0 && brep.mean_distance <= brep.max_distance);
    }

    #[test]
    fn a_vertex_off_its_plane_is_measured_and_the_mean_stays_small() {
        // The centre of the top fan of a hexagonal prism, one step of the last digit
        // above its plane: inside the tolerance, so it is part of the face.
        let mut triangles = prism(&polygon(6, 5.0, [10.0, 10.0], 0.0), 10.0, 20.0);
        let lift = 1.907_348_6e-6_f32;
        let mut lifted = 0;
        for t in &mut triangles {
            for v in t.iter_mut() {
                if v[0] == 10.0 && v[1] == 10.0 && v[2] == 20.0 {
                    v[2] += lift;
                    lifted += 1;
                }
            }
        }
        assert_eq!(lifted, 6, "the six triangles of the fan share the vertex");
        let brep = brep_of(&triangles, true);
        assert_eq!(
            brep.planar_faces, 8,
            "the lifted vertex is still in the top"
        );
        assert!(
            (1.0e-6..2.0e-6).contains(&brep.max_distance),
            "{}",
            brep.max_distance
        );
        assert!(
            brep.mean_distance < brep.max_distance / 2.0,
            "{} of {}",
            brep.mean_distance,
            brep.max_distance
        );
    }

    #[test]
    fn the_vertices_of_a_cylinder_are_within_the_noise_of_its_surface() {
        let brep = brep_with_cylinders(&prism(&polygon(32, 5.0, [10.0, 20.0], 0.3), 0.0, 12.0));
        assert_eq!(brep.cylindrical_faces, 1);
        assert!(brep.max_distance < 5e-6, "{}", brep.max_distance);
        assert!(brep.mean_distance <= brep.max_distance);
    }

    #[test]
    fn a_dome_is_one_loop_with_a_single_circle() {
        let mut profile = vec![(0.0, 0.0), (6.0, 0.0)];
        profile.extend(arc((0.0, 14.0), 6.0, 0.0, std::f64::consts::FRAC_PI_2, 24));
        let brep = brep_with_cylinders(&revolution(&profile, 48));
        assert_eq!((brep.faces.len(), brep.spherical_faces), (3, 1));
        assert_eq!(genus(&brep), 0);
        assert_closed(&brep);
        let dome = brep
            .faces
            .iter()
            .find(|f| matches!(f.surface, Surface::Curved(i) if brep.curved[i as usize].kind() == Kind::Sphere))
            .expect("a spherical face");
        let ring = brep.edges_of(&brep.loops_of(dome)[0]);
        assert_eq!(ring.len(), 1, "one circle, no seam: it closes at the pole");
        assert!(dome.same_sense);
    }

    #[test]
    fn a_countersink_is_one_concave_cone_between_two_circles() {
        let brep = brep_with_cylinders(&revolution(
            &[(3.0, 0.0), (10.0, 0.0), (10.0, 5.0), (4.5, 5.0), (3.0, 3.5)],
            48,
        ));
        assert_eq!(
            (
                brep.faces.len(),
                brep.planar_faces,
                brep.cylindrical_faces,
                brep.conical_faces
            ),
            (5, 2, 2, 1)
        );
        assert_eq!(genus(&brep), 1);
        assert_closed(&brep);
        let cone = brep
            .faces
            .iter()
            .find(|f| matches!(f.surface, Surface::Curved(i) if brep.curved[i as usize].kind() == Kind::Cone))
            .expect("a conical face");
        assert!(!cone.same_sense, "its normal points into the hole");
    }

    #[test]
    fn a_box_with_every_edge_rounded_is_closed_with_corners_where_three_surfaces_meet() {
        let brep = brep_with_cylinders(&rounded_box((40.0, 30.0, 20.0), 4.0, 12));
        assert_eq!(
            (
                brep.faces.len(),
                brep.planar_faces,
                brep.cylindrical_faces,
                brep.spherical_faces
            ),
            (26, 6, 12, 8)
        );
        // Every strip ends in a circle against a sphere and runs along a flat face in
        // a straight line: 24 arcs and 24 lines, and the 24 corners where a sphere,
        // a strip and a flat face meet.
        let circles = brep
            .curves
            .iter()
            .filter(|c| matches!(c, Curve::Circle { .. }))
            .count();
        assert_eq!((brep.edges.len(), circles, brep.points.len()), (48, 24, 24));
        assert_eq!(genus(&brep), 0);
        assert_closed(&brep);
        // The corners are where the surfaces are: on the spheres and the cylinders to
        // the noise of the numbers.
        assert!(brep.deviation < 1e-4, "{}", brep.deviation);
    }

    #[test]
    fn a_rounded_top_edge_closes_with_a_torus_between_two_strips_and_the_corner() {
        let brep = brep_with_cylinders(&slab_with_top_edge(
            (40.0, 30.0, 10.0),
            6.0,
            2.0,
            true,
            (12, 12),
        ));
        assert_eq!(
            (
                brep.faces.len(),
                brep.planar_faces,
                brep.cylindrical_faces,
                brep.toroidal_faces
            ),
            (18, 6, 8, 4)
        );
        assert_eq!(genus(&brep), 0);
        assert_closed(&brep);
    }

    /// A pin of radius 5 and 6 high whose top edge is rounded by 1 (the tube of a torus of 4 about the axis), a flat face at the
    /// bottom and one on top, as a mesh and its regions: the last ring of the wall is `delta` below where the tube touches it,
    /// on the wall and `delta^2 / 2` off the tube. Sized by `scale` and turned by `angles`.
    fn pin_with_rounded_top(
        delta: f64,
        scale: f64,
        angles: [f64; 3],
        bands: bool,
    ) -> (Mesh, Topology, Regions) {
        use crate::curved::Torus;
        use crate::cylinder::Cylinder;
        let top = 3.0 * scale;
        let mut profile = vec![
            (0.0, -3.0 * scale),
            (5.0 * scale, -3.0 * scale),
            (5.0 * scale, top - delta * scale),
        ];
        let round = arc(
            (4.0 * scale, top),
            scale,
            0.0,
            std::f64::consts::FRAC_PI_2,
            8,
        );
        profile.extend(round.into_iter().skip(1));
        profile.push((0.0, top + scale));
        let mut builder = MeshBuilder::new();
        for t in turned(&revolution(&profile, 48), angles, [0.0; 3]) {
            builder.push_triangle(t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let (axis, ref_dir) = (
            turn_by(angles, [0.0, 0.0, 1.0]),
            turn_by(angles, [1.0, 0.0, 0.0]),
        );
        let below = axis.map(|x| -x);
        let mut regions = Regions::none(mesh.triangles.len());
        regions.planes = vec![
            Plane {
                normal: below,
                offset: dot(below, turn_by(angles, [0.0, 0.0, -3.0 * scale])),
            },
            Plane {
                normal: axis,
                offset: dot(axis, turn_by(angles, [0.0, 0.0, top + scale])),
            },
        ];
        regions.curved = vec![
            Curved::Cylinder(Cylinder {
                origin: [0.0; 3],
                axis,
                ref_dir,
                radius: 5.0 * scale,
                concave: false,
            }),
            Curved::Torus(Torus {
                centre: turn_by(angles, [0.0, 0.0, top]),
                axis,
                ref_dir,
                major: 4.0 * scale,
                minor: scale,
                concave: false,
            }),
        ];
        // The triangles whose corners are all on a surface to a hundredth of a thousandth of the size are its.
        let on = |t: &[u32; 3], distance: &dyn Fn([f64; 3]) -> f64| {
            t.iter()
                .all(|&v| distance(mesh.vertices[v as usize].map(f64::from)).abs() < 1e-4 * scale)
        };
        for (t, corners) in mesh.triangles.iter().enumerate() {
            let surfaces = regions.planes.len();
            regions.region_of[t] = if on(corners, &|p| regions.planes[0].distance(p)) {
                0
            } else if on(corners, &|p| regions.planes[1].distance(p)) {
                1
            } else if on(corners, &|p| regions.curved[0].distance(p)) {
                surfaces as u32
            } else if on(corners, &|p| regions.curved[1].distance(p)) {
                surfaces as u32 + 1
            } else {
                FREE
            };
        }
        regions.original = vec![FREE; mesh.triangles.len()];
        regions.tolerance = 5e-5 * scale;
        regions.boundary_tolerance = 14.0 * regions.tolerance;
        regions.noise = 1e-6 * scale;
        regions.bands = bands;
        (mesh, topology, regions)
    }

    #[test]
    fn a_torus_meets_its_wall_in_the_exact_circle_though_the_corners_of_the_chain_lie_across_its_band()
     {
        // The corners of the chain say nothing of where the ring is, within the band of the double root (a corner a lateral
        // `x` from a tangent ring is only `x^2 / 2r` off the surface): it is where the surfaces touch, at every size and turn.
        // Without the band the circle is where the corners are, `delta` below, and not tangent to the torus.
        for (scale, angles) in [
            (0.1, [0.0; 3]),
            (1.0, [0.0; 3]),
            (10.0, [0.0; 3]),
            (1.0, [0.4, -0.7, 1.1]),
        ] {
            let height_of_ring = |bands: bool| -> (f64, f64) {
                let (mesh, topology, regions) = pin_with_rounded_top(0.01, scale, angles, bands);
                let brep = build_with(&mesh, &topology, regions, true, (true, true)).unwrap();
                assert_eq!(
                    (brep.cylindrical_faces, brep.toroidal_faces),
                    (1, 1),
                    "x{scale}, turned {angles:?}, bands {bands}"
                );
                assert_closed(&brep);
                let torus = brep
                    .curved
                    .iter()
                    .find(|s| s.kind() == Kind::Torus)
                    .expect("the torus");
                // The circle of the radius of the wall: how far it is from the torus and from the plane of its equator.
                let (centre, axis) = brep
                    .curves
                    .iter()
                    .find_map(|c| match c {
                        Curve::Circle {
                            centre,
                            axis,
                            radius,
                            ..
                        } if (radius - 5.0 * scale).abs() < 1e-9 * scale
                            && dot(sub(*centre, torus.origin()), *axis).abs() < 0.5 * scale =>
                        {
                            Some((*centre, *axis))
                        }
                        _ => None,
                    })
                    .expect("the circle between the wall and the torus");
                let at = torus.ring_point(0.7, dot(sub(centre, torus.origin()), axis), 5.0 * scale);
                (
                    torus.distance(at).abs(),
                    dot(sub(centre, torus.origin()), axis).abs(),
                )
            };
            let (off, height) = height_of_ring(true);
            assert!(
                off < 1e-12 * scale && height < 1e-12 * scale,
                "x{scale}, turned {angles:?}: {off:e} off the torus, {height:e} off its equator"
            );
            let (off, height) = height_of_ring(false);
            assert!(
                off > 1e-6 * scale && height > 1e-3 * scale,
                "x{scale}, turned {angles:?}: {off:e} off the torus, {height:e} off its equator"
            );
        }
    }

    #[test]
    fn a_top_edge_rounded_by_more_than_what_is_left_of_the_corner_has_no_deviation_to_speak_of() {
        // The top edge rounded by 4 on a corner of 6: the torus at the corner has a major radius
        // of 2 and a minor radius of 4 (a spindle: it folds over its axis). The circle where a
        // strip meets it is the whole meridian of the torus, and the half of it past the axis is
        // no part of the face; the distance of those points from the torus is not what the face
        // is off by, and the file declares four times the deviation as its uncertainty.
        let brep = brep_with_cylinders(&slab_with_top_edge(
            (40.0, 30.0, 10.0),
            6.0,
            4.0,
            true,
            (12, 12),
        ));
        assert_eq!(
            (
                brep.faces.len(),
                brep.planar_faces,
                brep.cylindrical_faces,
                brep.toroidal_faces
            ),
            (18, 6, 8, 4)
        );
        assert_closed(&brep);
        assert!(brep.deviation < 1e-4, "{}", brep.deviation);
    }

    #[test]
    fn a_chamfered_top_edge_closes_with_a_cone_tangent_to_the_chamfer_planes() {
        let brep = brep_with_cylinders(&slab_with_top_edge(
            (40.0, 30.0, 10.0),
            6.0,
            1.5,
            false,
            (12, 12),
        ));
        assert_eq!(
            (
                brep.faces.len(),
                brep.planar_faces,
                brep.cylindrical_faces,
                brep.conical_faces
            ),
            (18, 10, 4, 4)
        );
        assert_eq!(genus(&brep), 0);
        assert_closed(&brep);
    }

    #[test]
    fn a_cube_is_six_faces_twelve_edges_eight_vertices() {
        let brep = brep_of(&cube([0.0; 3], 1.0, false), true);
        assert_eq!(
            (brep.faces.len(), brep.edges.len(), brep.points.len()),
            (6, 12, 8)
        );
        assert_eq!(brep.planar_faces, 6);
        assert_eq!(genus(&brep), 0);
        assert_closed(&brep);
        for face in &brep.faces {
            assert_eq!(brep.loops_of(face)[0].len, 4);
        }
    }

    #[test]
    fn without_regions_every_triangle_is_a_face() {
        let brep = brep_of(&cube([0.0; 3], 1.0, false), false);
        assert_eq!(
            (brep.faces.len(), brep.edges.len(), brep.points.len()),
            (12, 18, 8)
        );
        assert_eq!(brep.planar_faces, 0);
        assert!(brep.moved.iter().all(|&m| !m));
        assert_closed(&brep);
    }

    #[test]
    fn the_corners_of_a_cube_are_round_numbers() {
        let brep = brep_of(&cube([0.0; 3], 25.4, false), true);
        for p in &brep.points {
            for c in p {
                assert!(*c == 0.0 || (c - 25.4).abs() < 1e-12, "{p:?}");
            }
        }
    }

    #[test]
    fn an_l_bracket_has_eight_faces() {
        let cells = [[0, 0, 0], [1, 0, 0], [0, 1, 0]];
        let brep = brep_of(&voxels(&cells, 10.0), true);
        assert_eq!(brep.faces.len(), 8);
        assert_eq!(brep.points.len(), 12);
        assert_eq!(brep.edges.len(), 18);
        assert_eq!(genus(&brep), 0);
        assert_closed(&brep);
    }

    #[test]
    fn a_plate_with_a_hole_has_faces_with_an_inner_loop() {
        let cells: Vec<[i32; 3]> = (0..3)
            .flat_map(|x| (0..3).map(move |y| [x, y, 0]))
            .filter(|&c| c != [1, 1, 0])
            .collect();
        let brep = brep_of(&voxels(&cells, 10.0), true);
        // top and bottom with a hole, four outer walls, four walls of the hole
        assert_eq!(brep.faces.len(), 10);
        assert_eq!(holes(&brep), 2);
        assert_eq!((brep.points.len(), brep.edges.len()), (16, 24));
        assert_eq!(genus(&brep), 1);
        assert_closed(&brep);
        // The outer loop comes first and turns the other way from the hole.
        for face in brep.faces.iter().filter(|f| f.loop_count == 2) {
            let area = |l: &Loop| {
                let mut sum = [0.0; 3];
                let ring = brep.edges_of(l);
                let origin = brep.points[brep.start_of(ring[0]) as usize];
                for k in 1..ring.len() - 1 {
                    let c = cross(
                        sub(brep.points[brep.start_of(ring[k]) as usize], origin),
                        sub(brep.points[brep.start_of(ring[k + 1]) as usize], origin),
                    );
                    sum = [sum[0] + c[0], sum[1] + c[1], sum[2] + c[2]];
                }
                dot(face.normal, sum) / 2.0
            };
            let [outer, hole] = [area(&brep.loops_of(face)[0]), area(&brep.loops_of(face)[1])];
            assert!((outer - 900.0).abs() < 1e-9, "{outer}");
            assert!((hole + 100.0).abs() < 1e-9, "{hole}");
        }
    }

    #[test]
    fn a_big_flat_face_loses_its_interior_vertices() {
        let cells: Vec<[i32; 3]> = (0..8)
            .flat_map(|x| (0..8).flat_map(move |y| (0..2).map(move |z| [x, y, z])))
            .collect();
        let triangles = voxels(&cells, 1.0);
        let merged = brep_of(&triangles, true);
        let faceted = brep_of(&triangles, false);
        assert_eq!(merged.faces.len(), 6);
        assert_eq!((merged.points.len(), merged.edges.len()), (8, 12));
        assert!(faceted.faces.len() > 300);
        assert_closed(&merged);
    }

    #[test]
    fn a_curved_part_keeps_its_triangles_next_to_its_flat_faces() {
        // A coarse sphere: flat quads in the bands, triangles at the poles.
        let brep = brep_of(&uv_sphere(8, 12, 3.0), true);
        assert_eq!(brep.planar_faces, 12 * 6);
        assert!(brep.faces.len() > brep.planar_faces);
        assert_eq!(genus(&brep), 0);
        assert_closed(&brep);
    }

    #[test]
    fn a_region_that_is_not_one_disc_goes_back_to_triangles() {
        // Two triangles of opposite sides of a cube declared to be one region:
        // they are not neighbours, so the region has two outer loops.
        let mut builder = MeshBuilder::new();
        for t in cube([0.0; 3], 1.0, false) {
            builder.push_triangle(t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let mut regions = Regions::none(mesh.triangles.len());
        let first = regions.planes.len() as u32;
        regions.region_of[0] = first;
        regions.region_of[11] = first;
        let [a, b, c] = mesh.triangle_corners(0).map(|v| v.map(f64::from));
        let n = cross(sub(b, a), sub(c, a));
        let length = norm(n);
        regions.planes.push(Plane {
            normal: n.map(|x| x / length),
            offset: dot(n.map(|x| x / length), a),
        });
        regions.tolerance = 1e-6;
        let brep = build(&mesh, &topology, regions).unwrap();
        assert_eq!((brep.faces.len(), brep.planar_faces), (12, 0));
        assert_closed(&brep);
    }

    #[test]
    fn cubes_touching_at_a_corner_are_two_solids() {
        let mut triangles = cube([0.0; 3], 1.0, false);
        triangles.extend(cube([1.0, 1.0, 1.0], 1.0, false));
        let brep = brep_of(&triangles, true);
        // The corner (1, 1, 1) is a vertex of both cubes.
        assert_eq!(
            (brep.shells, brep.faces.len(), brep.points.len()),
            (2, 12, 15)
        );
        assert_eq!(brep.planar_faces, 12);
        assert_closed(&brep);
    }

    #[test]
    fn two_separate_pieces_are_two_shells() {
        let mut triangles = cube([0.0; 3], 1.0, false);
        triangles.extend(cube([5.0, 0.0, 0.0], 2.0, false));
        let brep = brep_of(&triangles, true);
        assert_eq!((brep.shells, brep.faces.len()), (2, 12));
        assert_closed(&brep);
    }

    #[test]
    fn a_chain_that_bends_is_cut_at_the_corner() {
        let line = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [3.0, 0.0, 0.0],
        ];
        assert_eq!(straight_cuts(&line, 1e-6), vec![0, 3]);
        let bent = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 1.0, 0.0],
        ];
        assert_eq!(straight_cuts(&bent, 1e-6), vec![0, 2, 3]);
        // Within the tolerance a vertex off the line is absorbed...
        let slight = [[0.0, 0.0, 0.0], [1.0, 1e-9, 0.0], [2.0, 0.0, 0.0]];
        assert_eq!(straight_cuts(&slight, 1e-6), vec![0, 2]);
        // ...and a line that doubles back is not straight.
        let back = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [3.0, 0.0, 0.0],
        ];
        assert!(straight_cuts(&back, 1e-6).len() > 2);
    }

    #[test]
    fn a_closed_loop_is_cut_in_two_at_least() {
        let square = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0],
        ];
        let cuts = straight_cuts(&square, 1e-6);
        assert!(cuts.len() >= 4, "{cuts:?}");
        assert_eq!((cuts[0], *cuts.last().unwrap()), (0, 4));
    }

    #[test]
    fn three_planes_meet_in_their_intersection() {
        let planes = [
            Plane {
                normal: [1.0, 0.0, 0.0],
                offset: 2.0,
            },
            Plane {
                normal: [0.0, 1.0, 0.0],
                offset: 3.0,
            },
            Plane {
                normal: [0.0, 0.0, 1.0],
                offset: 5.0,
            },
        ];
        let p = place([2.00001, 2.99999, 5.00002], &planes, 1e-5);
        for (got, want) in p.iter().zip([2.0, 3.0, 5.0]) {
            assert!((got - want).abs() < 1e-9, "{p:?}");
        }
        // Two planes leave the position along their line alone.
        let p = place([2.00001, 2.99999, 7.5], &planes[..2], 1e-5);
        assert!((p[0] - 2.0).abs() < 1e-9 && (p[1] - 3.0).abs() < 1e-9 && p[2] == 7.5);
    }

    #[test]
    fn parallel_planes_do_not_blow_the_position_up() {
        let planes = [
            Plane {
                normal: [0.0, 0.0, 1.0],
                offset: 1.0,
            },
            Plane {
                normal: [0.0, 0.0, 1.0],
                offset: 1.0 + 1e-7,
            },
        ];
        let p = place([1.0, 2.0, 1.0], &planes, 1e-5);
        assert!(
            (p[2] - 1.0).abs() < 1e-6 && p[0] == 1.0 && p[1] == 2.0,
            "{p:?}"
        );
    }

    #[test]
    fn a_chamfer_along_an_arc_closes_with_miters_that_are_curves_of_the_conic() {
        use crate::testutil::sector;
        let angle = 2.0 * std::f64::consts::FRAC_PI_3;
        let brep = brep_with_cylinders(&sector((10.0, angle, 6.0), 0.5, (24, 17), false));
        // the floor, the top, the two straight sides and their chamfers, the wall along the
        // arc and its chamfer
        assert_eq!(
            (
                brep.faces.len(),
                brep.planar_faces,
                brep.cylindrical_faces,
                brep.conical_faces
            ),
            (8, 6, 1, 1)
        );
        assert_eq!(genus(&brep), 0);
        assert_closed(&brep);
        // The miters where the cone meets the chamfer planes are where a plane cuts a cone, a
        // conic, which the mesh has as a chord: the edge is the curve itself, a B-spline through
        // points found on both surfaces, so what the mesh left out does not count as a deviation.
        assert!(brep.deviation < 1e-4, "{}", brep.deviation);
        // Every edge of the cone is a circle (its two arcs) or a free-form curve (the miters).
        let cone = brep
            .faces
            .iter()
            .find(|f| matches!(f.surface, Surface::Curved(k) if brep.curved[k as usize].kind() == Kind::Cone))
            .expect("a cone");
        let count = |wanted: fn(&Curve) -> bool| {
            brep.loops_of(cone)
                .iter()
                .flat_map(|l| brep.edges_of(l))
                .filter(|o| wanted(&brep.curves[o.edge as usize]))
                .count()
        };
        assert_eq!(count(|c| matches!(c, Curve::Spline(_))), 2);
        assert_eq!(count(|c| matches!(c, Curve::Line)), 0);
    }

    #[test]
    fn a_chamfered_bore_in_several_strips_is_two_cones_and_a_cylinder_in_a_closed_solid() {
        use crate::testutil::{chamfered_zigzag_holed_prism, square_with_round_hole};
        let (outer, inner) = square_with_round_hole(20.0, 12, 2.0);
        let brep = brep_with_cylinders(&chamfered_zigzag_holed_prism(
            &outer,
            &inner,
            (0.0, 16.0),
            0.2,
            3,
        ));
        // the top, the bottom, the four sides; the cylinder and a cone at each end
        assert_eq!(
            (
                brep.faces.len(),
                brep.planar_faces,
                brep.cylindrical_faces,
                brep.conical_faces
            ),
            (9, 6, 1, 2)
        );
        assert_eq!(genus(&brep), 1);
        assert_closed(&brep);
        assert!(brep.deviation < 1e-4, "{}", brep.deviation);
    }

    #[test]
    fn a_wall_of_zigzag_triangles_closes_as_one_cylinder_face() {
        use crate::testutil::sector;
        let angle = 2.0 * std::f64::consts::FRAC_PI_3;
        let brep = brep_with_cylinders(&sector((10.0, angle, 6.0), 0.0, (24, 0), true));
        assert_eq!(
            (brep.faces.len(), brep.planar_faces, brep.cylindrical_faces),
            (5, 4, 1)
        );
        assert_eq!(genus(&brep), 0);
        assert_closed(&brep);
        assert!(brep.deviation < 1e-4, "{}", brep.deviation);
    }

    #[test]
    fn the_seam_goes_where_no_hole_is() {
        use std::f64::consts::{PI, TAU};
        // No hole: anywhere will do.
        assert_eq!(free_azimuth(&[]), Some(0.0));
        // A hole across angle 0: the seam goes to the far side of the circle.
        let far = free_azimuth(&[(-0.4, 0.5)]).expect("room");
        assert!((far - (0.5 + (TAU - 0.9) / 2.0)).abs() < 1e-12, "{far}");
        // Two holes on opposite sides: the seam goes between them (the first of the two gaps).
        let between = free_azimuth(&[(-0.4, 0.4), (PI - 0.4, PI + 0.4)]).expect("room");
        assert!((between - PI / 2.0).abs() < 1e-12, "{between}");
        // A hole that wraps round angle 2 pi (as the unwrapping of its curve may give it).
        let wrapped = free_azimuth(&[(TAU - 0.3, TAU + 0.3)]).expect("room");
        assert!(
            (wrapped - (0.3 + (TAU - 0.6) / 2.0)).abs() < 1e-12,
            "{wrapped}"
        );
        // Holes that leave less than a degree free leave no room for a seam.
        assert_eq!(free_azimuth(&[(0.0, PI), (PI + 0.01, TAU)]), None);
    }

    #[test]
    fn a_point_near_two_crossing_cylinders_is_taken_onto_both() {
        use crate::cylinder::Cylinder;
        let pin = Curved::Cylinder(Cylinder {
            origin: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            ref_dir: [0.0, 1.0, 0.0],
            radius: 6.0,
            concave: false,
        });
        let hole = Curved::Cylinder(Cylinder {
            origin: [0.0, 0.0, 15.0],
            axis: [1.0, 0.0, 0.0],
            ref_dir: [0.0, 0.0, 1.0],
            radius: 2.5,
            concave: true,
        });
        // Near the saddle where the hole leaves the pin, a little to the side of it.
        let guess = [5.6, 1.5, 17.0];
        let tolerance = 1e-5;
        let on = project_onto(guess, &[], &[&pin, &hole], tolerance).expect("they meet there");
        assert!(pin.distance(on).abs() < 1e-12 && hole.distance(on).abs() < 1e-12);
        // It moved the least that puts it on both: nowhere near the other side of the pin.
        assert!(norm(sub(on, guess)) < 0.6, "{on:?}");
        // Where they do not meet (a point far off) it gives up rather than lie.
        let parallel = Curved::Cylinder(Cylinder {
            origin: [1.0, 0.0, 0.0],
            axis: [0.0, 0.0, 1.0],
            ref_dir: [0.0, 1.0, 0.0],
            radius: 2.0,
            concave: false,
        });
        assert!(project_onto([3.0, 0.0, 5.0], &[], &[&pin, &parallel], tolerance).is_none());
    }

    #[test]
    fn a_corner_where_two_surfaces_graze_stays_and_is_not_slid_along_them() {
        use crate::cylinder::Cylinder;
        use crate::testutil::turn_by;
        // A hole of radius 1 along z and a fillet of radius 11 along x, both touching the wall y = 0 (the first
        // along a line across z, the second along a line across x), 8 micrometres apart: their curve is a hyperbola
        // whose nearest point to the corner where the two touch is 0.4 mm away, and the corner is within the limit
        // of both, so it stays. The same at a tenth of the size and ten times it, and turned.
        for scale in [0.1, 1.0, 10.0] {
            for angles in [[0.0; 3], [0.4, -0.9, 1.3]] {
                let place = |v: [f64; 3]| turn_by(angles, v.map(|x| x * scale));
                let turn = |v: [f64; 3]| turn_by(angles, v);
                let hole = Curved::Cylinder(Cylinder {
                    origin: place([0.0, -1.0, 0.0]),
                    axis: turn([0.0, 0.0, 1.0]),
                    ref_dir: turn([0.0, 1.0, 0.0]),
                    radius: scale,
                    concave: true,
                });
                let fillet = Curved::Cylinder(Cylinder {
                    origin: place([0.0, -11.0 + 0.008, 0.0]),
                    axis: turn([1.0, 0.0, 0.0]),
                    ref_dir: turn([0.0, 0.0, 1.0]),
                    radius: 11.0 * scale,
                    concave: true,
                });
                let (tolerance, limit) = (1e-4 * scale, 1e-2 * scale);
                let corner = place([0.0; 3]);
                let sides = [Side::Curved(&hole), Side::Curved(&fillet)];
                let both = [&hole, &fillet];
                let slid = project_onto(corner, &[], &both, tolerance);
                assert!(
                    slid.is_none_or(|q| norm(sub(q, corner)) > limit),
                    "x{scale}, turned {angles:?}: the nearest point of the curve is {slid:?}"
                );
                let at = corner_on(corner, &sides, (&[], &both), (tolerance, limit));
                assert_eq!(at, Some(corner), "x{scale}, turned {angles:?}");
                // With no limit (the search without fitting) every corner is taken onto both, as it always was.
                let always = corner_on(corner, &sides, (&[], &both), (tolerance, f64::INFINITY));
                assert_eq!(always, slid, "x{scale}, turned {angles:?}");
            }
        }
    }

    #[test]
    fn a_curve_whose_surfaces_graze_at_one_end_has_its_direction_at_the_other() {
        use crate::cylinder::Cylinder;
        use crate::testutil::turn_by;
        // The plane z = 0 and a hole of radius 1 along y whose axis is 0.9 above it: where the wall is at x = 0.44
        // they cross at 26 degrees and the curve leaves along y; where it is at x = 0.05 they meet at three degrees
        // and no direction is known. At a tenth of the size and ten times it, and turned.
        for scale in [0.1, 1.0, 10.0] {
            for angles in [[0.0; 3], [0.4, -0.9, 1.3]] {
                let place = |v: [f64; 3]| turn_by(angles, v.map(|x| x * scale));
                let turn = |v: [f64; 3]| turn_by(angles, v);
                let plane = Plane {
                    normal: turn([0.0, 0.0, 1.0]),
                    offset: 0.0,
                };
                let hole = Curved::Cylinder(Cylinder {
                    origin: place([0.0, 0.0, 0.9]),
                    axis: turn([0.0, 1.0, 0.0]),
                    ref_dir: turn([1.0, 0.0, 0.0]),
                    radius: scale,
                    concave: true,
                });
                let sides = [Side::Plane(&plane), Side::Curved(&hole)];
                let (crossing, grazing) = ([0.44, 0.0, 0.0], [0.05, 5.0, 0.0]);
                let ends = meeting_ends(&sides, &[place(crossing), place(grazing)]);
                let first = ends[0].expect("they cross at the first end");
                assert!(
                    norm(cross(first, turn([0.0, 1.0, 0.0]))) < 1e-9,
                    "x{scale}, turned {angles:?}"
                );
                assert!(ends[1].is_none(), "x{scale}, turned {angles:?}");
                let ends = meeting_ends(&sides, &[place(grazing), place(crossing)]);
                assert!(
                    ends[0].is_none() && ends[1].is_some(),
                    "x{scale}, turned {angles:?}"
                );
            }
        }
    }

    /// The distance between the axes of two cylinders of regions that touch, less the sum of their radii (the
    /// difference if they are on one side), after `tangent_cylinders`; `None` if they were left alone. `off` is
    /// how far the second is from tangent before, `scale` the size of the part.
    fn tangent_gap(
        (r1, r2): (f64, f64),
        (concave1, concave2): (bool, bool),
        off: f64,
        axes: ([f64; 3], [f64; 3]),
        scale: f64,
        tolerance: f64,
    ) -> Option<f64> {
        use crate::cylinder::Cylinder;
        use crate::testutil::cube;
        let mut builder = MeshBuilder::new();
        for t in cube([0.0; 3], 1.0, false) {
            builder.push_triangle(t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let mut regions = Regions::none(mesh.triangles.len());
        regions.tolerance = tolerance;
        // The first two triangles of the cube are the two halves of one face: they touch along an edge.
        regions.region_of[0] = 0;
        regions.region_of[1] = 1;
        // Two circles about parallel axes (with their axial offset and rotation): the second centre is
        // `off` from the tangent place of the first, on the line of the centres.
        let (a, b) = axes;
        let tangent = if concave1 == concave2 {
            r1 - r2
        } else {
            r1 + r2
        };
        let first = [3.0 * scale, -2.0 * scale, 1.0 * scale];
        // A direction across the axis `a`.
        let across = {
            let seed = if a[0].abs() < 0.9 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            };
            let v = cross(a, seed);
            v.map(|x| x / norm(v))
        };
        let second: [f64; 3] = std::array::from_fn(|i| {
            first[i] + across[i] * (tangent * scale + off) + a[i] * 0.7 * scale
        });
        let cylinder = |origin: [f64; 3], axis: [f64; 3], radius: f64, concave: bool| {
            Curved::Cylinder(Cylinder {
                origin,
                axis,
                ref_dir: across,
                radius: radius * scale,
                concave,
            })
        };
        regions.curved = vec![
            cylinder(first, a, r1, concave1),
            cylinder(second, b, r2, concave2),
        ];
        tangent_cylinders(&topology, &mut regions);
        let (Curved::Cylinder(c1), Curved::Cylinder(c2)) = (&regions.curved[0], &regions.curved[1])
        else {
            unreachable!("two cylinders");
        };
        let apart = sub(c2.origin, c1.origin);
        let along = dot(apart, c1.axis);
        let flat: [f64; 3] = std::array::from_fn(|i| apart[i] - along * c1.axis[i]);
        let gap = norm(flat)
            - (c1.radius + c2.radius * if concave1 == concave2 { -1.0 } else { 1.0 }).abs();
        let moved = (c1.origin != first) || (c2.origin != second);
        moved.then_some(gap)
    }

    #[test]
    fn the_surfaces_that_move_the_volume_the_most_are_given_up_until_the_rest_are_within_budget() {
        for scale in [0.1f64, 1.0, 10.0] {
            let cube = scale.powi(3);
            let give_up = |volumes: &[f64], budget: f64| {
                let volumes: Vec<f64> = volumes.iter().map(|v| v * cube).collect();
                chords_over_budget(&volumes, budget * cube)
            };
            // Within the budget already: all stay, whichever way the volume is moved.
            assert!(give_up(&[1.0, 2.0, 0.5], 4.0).is_empty());
            assert!(give_up(&[-1.0, -2.0, -0.5], 4.0).is_empty());
            // Over it: the largest of those that add to it goes first, then the next.
            assert_eq!(give_up(&[1.0, 5.0, 2.0], 4.0), [1]);
            assert_eq!(give_up(&[1.0, 5.0, 2.0], 0.5), [1, 2, 0]);
            // The same for a part that is too small: the holes that take from it are the ones.
            assert_eq!(give_up(&[-1.0, -5.0, -2.0], 4.0), [1]);
            // A hole that takes away what a pin adds is not given up: the sum is what is judged.
            assert!(give_up(&[6.0, -5.0, 2.0], 4.0).is_empty());
            assert_eq!(give_up(&[6.0, -1.0, 2.0], 4.0), [0]);
            assert!(give_up(&[1.0, f64::NAN, 5.0], 0.0).is_empty());
            // Whatever the budget, the giving up stops where what is left would work the other way.
            assert_eq!(give_up(&[6.0, -5.0, 2.0], 0.0), [0]);
        }
    }

    #[test]
    fn cylinders_that_touch_and_are_tangent_to_a_micron_come_out_a_hairline_apart() {
        // A concave notch of radius 20 and a convex corner of radius 2, on either side of the line
        // where they touch: the circles of their edges cross by a micron or fall short of it, which
        // is the wire of the flat face that ends in both of them crossing itself in OpenCASCADE.
        let z = [0.0, 0.0, 1.0];
        let tilted = {
            let v = [0.3, -0.5, 0.8];
            let n = norm(v);
            v.map(|x| x / n)
        };
        for scale in [0.1, 1.0, 10.0] {
            let tolerance = 4e-5 * scale;
            for off in [-3e-6, -1e-7, 0.0, 1e-7, 1e-6, 3e-6] {
                for axis in [z, tilted] {
                    let gap = tangent_gap(
                        (20.0, 2.0),
                        (true, false),
                        off * scale,
                        (axis, axis),
                        scale,
                        tolerance,
                    );
                    let gap = gap.expect("moved");
                    assert!(
                        (gap - 0.05 * tolerance).abs() < 1e-9 * scale,
                        "scale {scale}, off {off:e}: gap {gap:e}"
                    );
                }
            }
            // Both of one kind, one inside the other (the centres a radius difference apart): the
            // smaller circle comes out a hairline inside, never crossing the larger.
            for concave in [false, true] {
                for off in [-3e-6, -1e-7, 1e-7, 3e-6] {
                    for axis in [z, tilted] {
                        let gap = tangent_gap(
                            (20.0, 18.0),
                            (concave, concave),
                            off * scale,
                            (axis, axis),
                            scale,
                            tolerance,
                        );
                        let gap = gap.expect("moved");
                        assert!(
                            (gap + 0.05 * tolerance).abs() < 1e-9 * scale,
                            "concave {concave}, scale {scale}, off {off:e}: gap {gap:e}"
                        );
                    }
                }
            }
            // Not tangent (ten tolerances off), or about axes that are not parallel: left alone.
            let far = tangent_gap(
                (20.0, 2.0),
                (true, false),
                10.0 * tolerance,
                (z, z),
                scale,
                tolerance,
            );
            assert!(far.is_none());
            let skew = tangent_gap(
                (20.0, 2.0),
                (true, false),
                0.0,
                (z, [0.0, 1.0, 0.0]),
                scale,
                tolerance,
            );
            assert!(skew.is_none());
        }
    }

    #[test]
    fn a_coarse_mitre_of_two_fillets_is_a_curve_within_the_tolerance() {
        use crate::cylinder::Cylinder;
        let round = |axis: [f64; 3], ref_dir: [f64; 3]| {
            Curved::Cylinder(Cylinder {
                origin: [0.0; 3],
                axis,
                ref_dir,
                radius: 3.0,
                concave: false,
            })
        };
        let a = round([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let b = round([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
        // Two fillets of one radius meet along the ellipse x = y; a mesh that cuts them in facets
        // of nine degrees has eleven corners on it, and a cubic through them is not within a
        // tolerance.
        let corners: Vec<[f64; 3]> = (0..=10)
            .map(|k| {
                let angle = k as f64 * std::f64::consts::FRAC_PI_2 / 10.0;
                let x = 3.0 * angle.cos();
                [x, x, 3.0 * angle.sin()]
            })
            .collect();
        let sides = [Side::Curved(&a), Side::Curved(&b)];
        let surfaces = [&a, &b];
        let tolerance = 2.86e-5;
        let miss = |p: [f64; 3]| {
            sides
                .iter()
                .map(|s| s.distance(p).abs())
                .fold(0.0, f64::max)
        };
        let thinned = BSpline::thinned(&corners, &miss, tolerance / 4.0, [None; 2]);
        let plain = thinned.expect("a curve");
        assert!(
            off_curve(&plain, &sides) > tolerance,
            "the corners alone are enough"
        );
        let limits = (tolerance, tolerance);
        let found = crossing_curve(corners.clone(), (&[], &surfaces), &sides, limits);
        let (curve, worst) = found.expect("a curve");
        assert!(worst <= tolerance, "{worst:e}");
        // Its ends are the corners at the ends.
        assert!(norm(sub(curve.point(0.0), corners[0])) < 1e-9);
        assert!(norm(sub(curve.point(1.0), corners[10])) < 1e-9);
        // A curve that is within the limit at once is the one through the corners alone.
        let at_once = crossing_curve(corners, (&[], &surfaces), &sides, (tolerance, 1.0));
        let (same, _) = at_once.expect("a curve");
        assert_eq!(same.points.len(), plain.points.len());
    }

    /// A chain of three triangles of a cube, the first and the last each touching the one in the middle, with
    /// regions that make the middle one a cylinder and the others the flat faces `planes` (as regions).
    fn fillet_regions(
        planes: [Plane; 2],
        cylinder: crate::cylinder::Cylinder,
        tolerance: f64,
    ) -> (Topology, Regions) {
        use crate::testutil::cube;
        let mut builder = MeshBuilder::new();
        for t in cube([0.0; 3], 1.0, false) {
            builder.push_triangle(t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let mut regions = Regions::none(mesh.triangles.len());
        regions.tolerance = tolerance;
        let next = |t: u32, not: u32| {
            topology
                .edge_triangles
                .iter()
                .find_map(|&[a, b]| {
                    (a == t && b != not)
                        .then_some(b)
                        .or((b == t && a != not).then_some(a))
                })
                .expect("a neighbour")
        };
        let middle = next(0, u32::MAX);
        let last = next(middle, 0);
        regions.planes = planes.to_vec();
        regions.curved = vec![Curved::Cylinder(cylinder)];
        regions.region_of[0] = 0;
        regions.region_of[last as usize] = 1;
        regions.region_of[middle as usize] = 2;
        (topology, regions)
    }

    /// How far from tangent, past the radius, the axis of the cylinder of `regions` is to a plane.
    fn tangent_off(regions: &Regions, plane: usize) -> f64 {
        let Curved::Cylinder(c) = &regions.curved[0] else {
            unreachable!("a cylinder");
        };
        regions.planes[plane].distance(c.origin).abs() - c.radius
    }

    #[test]
    fn the_outline_of_a_patch_counts_its_pieces_loops_and_pinched_corners() {
        // A sphere of eight stacks and twelve slices at any size and turned: its caps, belts and the corners where two
        // patches touch are the same patches whatever the numbers.
        for (scale, angles) in [
            (1.0, [0.0; 3]),
            (0.1, [0.5, -0.9, 1.3]),
            (10.0, [2.0, 0.3, -1.1]),
        ] {
            let sphere: Vec<_> = uv_sphere(8, 12, 1.0)
                .iter()
                .map(|t| t.map(|v| v.map(|c| c * scale)))
                .collect();
            let mut builder = MeshBuilder::new();
            for t in turned(&sphere, angles, [3.0, -4.0, 5.0]) {
                builder.push_triangle(t);
            }
            let mesh = builder.finish();
            let topology = Topology::build(&mesh).unwrap();
            let all: Vec<u32> = (0..mesh.triangles.len() as u32).collect();
            let height = |t: u32| {
                // The height along the axis of the sphere, from the middle of its triangle before it was moved.
                sphere[t as usize]
                    .iter()
                    .map(|v| f64::from(v[2]))
                    .sum::<f64>()
                    / 3.0
                    / f64::from(scale)
            };
            let count = |member: &dyn Fn(u32) -> bool| outline_count(&topology, &all, member);
            // Two flat caps of the sphere: a disc is one piece and one loop; so are the two together, twice.
            assert_eq!(count(&|t| height(t) > 0.3), 2);
            assert_eq!(count(&|t| height(t).abs() > 0.3), 4);
            // A belt round the middle: one piece and two loops.
            assert_eq!(count(&|t| height(t).abs() < 0.3), 3);
            // The cap with a triangle of its own taken out of the middle: a hole is a loop more.
            let near = |t: u32| {
                topology.sides[t as usize].iter().all(|&(e, _)| {
                    topology.edge_triangles[e as usize]
                        .iter()
                        .all(|&u| height(u) > 0.3)
                })
            };
            let inside = (0..all.len() as u32)
                .find(|&t| height(t) > 0.3 && near(t))
                .unwrap();
            assert_eq!(count(&|t| height(t) > 0.3 && t != inside), 3);
            // Two triangles that meet at one corner and share no edge: two pieces, a loop, a pinched corner.
            let first = all[all.len() / 2];
            let corner = mesh.triangles[first as usize][0];
            let apart = all
                .iter()
                .copied()
                .find(|&u| {
                    u != first
                        && mesh.triangles[u as usize].contains(&corner)
                        && topology.sides[first as usize]
                            .iter()
                            .all(|&(e, _)| !topology.edge_triangles[e as usize].contains(&u))
                })
                .unwrap();
            assert_eq!(count(&|t| t == first || t == apart), 4);
        }
    }

    #[test]
    fn the_loops_of_a_curved_patch_are_an_outline_and_its_holes_only_if_the_holes_run_against_it() {
        use crate::curved::{Cone, Sphere, Torus};
        use crate::cylinder::{Cylinder, frame_of};
        use std::f64::consts::TAU;
        let tilted = {
            let v = [0.3, -0.5, 0.8];
            v.map(|x| x / norm(v))
        };
        for (scale, axis, shift) in [
            (1.0, [0.0, 0.0, 1.0], [0.0; 3]),
            (0.1, [0.0, 0.0, 1.0], [0.0; 3]),
            (10.0, [0.0, 0.0, 1.0], [0.0; 3]),
            (1.0, tilted, [3.0, -7.0, 2.0]),
            (10.0, tilted, [-30.0, 20.0, 5.0]),
        ] {
            let ref_dir = frame_of(axis).0;
            let surfaces = [
                Curved::Cylinder(Cylinder {
                    origin: shift,
                    axis,
                    ref_dir,
                    radius: 5.0 * scale,
                    concave: false,
                }),
                Curved::Cone(Cone {
                    apex: shift,
                    axis,
                    ref_dir,
                    half_angle: 0.3,
                    base: 5.0 * scale,
                    concave: true,
                }),
                Curved::Torus(Torus {
                    centre: shift,
                    axis,
                    ref_dir,
                    major: 8.0 * scale,
                    minor: 3.0 * scale,
                    concave: false,
                }),
                Curved::Sphere(Sphere {
                    centre: shift,
                    axis,
                    ref_dir,
                    radius: 5.0 * scale,
                    concave: false,
                }),
            ];
            for surface in &surfaces {
                // The point at an azimuth and a height (the angle round the tube, the latitude, for a torus and a sphere).
                let at = |u: f64, v: f64| match surface {
                    Curved::Cylinder(c) => surface.ring_point(u, v * scale, c.radius),
                    Curved::Cone(c) => {
                        surface.ring_point(u, v * scale, v * scale * c.half_angle.tan())
                    }
                    Curved::Torus(t) => {
                        surface.ring_point(u, t.minor * v.sin(), t.major + t.minor * v.cos())
                    }
                    Curved::Sphere(s) => {
                        surface.ring_point(u, s.radius * v.sin(), s.radius * v.cos())
                    }
                    Curved::Extrusion(_) => unreachable!(),
                };
                let angular = matches!(surface, Curved::Torus(_) | Curved::Sphere(_));
                let (low, high) = if angular { (-1.0, 1.0) } else { (1.0, 11.0) };
                let v = |t: f64| low + (high - low) * t;
                // A rectangle between two azimuths (degrees) and two heights (or angles), eight points to a side, and the
                // same turned back to front.
                let rect =
                    |(u0, u1): (f64, f64), (v0, v1): (f64, f64), back: bool| -> Vec<[f64; 3]> {
                        let corners = [(u0, v0), (u1, v0), (u1, v1), (u0, v1)];
                        let mut ring = Vec::new();
                        for k in 0..4 {
                            let (a, b) = (corners[k], corners[(k + 1) % 4]);
                            for j in 0..8 {
                                let f = f64::from(j) / 8.0;
                                ring.push(at(
                                    (a.0 + (b.0 - a.0) * f).to_radians(),
                                    a.1 + (b.1 - a.1) * f,
                                ));
                            }
                        }
                        if back {
                            ring.reverse();
                        }
                        ring
                    };
                let outline = rect((20.0, 160.0), (v(0.0), v(1.0)), false);
                let small = rect((50.0, 70.0), (v(0.2), v(0.4)), true);
                let large = rect((100.0, 140.0), (v(0.5), v(0.9)), true);
                let kind = format!("{:?} at scale {scale}", surface.kind());
                // The outline first, then the holes by what they enclose, whatever the order they come in.
                let loops = [small.clone(), outline.clone(), large.clone()];
                assert_eq!(
                    outline_and_holes(surface, &loops),
                    Some(vec![1, 2, 0]),
                    "{kind}"
                );
                // Which way they all run does not matter, only that the holes run against the outline.
                let back = |l: &Vec<[f64; 3]>| l.iter().rev().copied().collect::<Vec<_>>();
                let loops = loops.each_ref().map(back);
                assert_eq!(
                    outline_and_holes(surface, &loops),
                    Some(vec![1, 2, 0]),
                    "{kind}"
                );
                // A piece of its own, an outline that runs the same way, is no hole: the face is in two.
                let piece = rect((200.0, 250.0), (v(0.0), v(1.0)), false);
                let loops = [outline.clone(), small.clone(), piece.clone()];
                assert_eq!(outline_and_holes(surface, &loops), None, "{kind}");
                // A loop that goes round the axis is no hole in a patch.
                let round: Vec<[f64; 3]> = (0..32)
                    .map(|k| at(TAU * f64::from(k) / 32.0, v(0.5)))
                    .collect();
                assert_eq!(
                    outline_and_holes(surface, &[outline.clone(), round]),
                    None,
                    "{kind}"
                );
                // An outline across the azimuth where the angle wraps (180 degrees), with a hole in it.
                let across = [
                    rect((150.0, 260.0), (v(0.0), v(1.0)), false),
                    rect((190.0, 220.0), (v(0.3), v(0.6)), true),
                ];
                assert_eq!(
                    outline_and_holes(surface, &across),
                    Some(vec![0, 1]),
                    "{kind}"
                );
                if matches!(surface, Curved::Torus(_)) {
                    // Across the inner side of the tube, where the angle round it wraps, with a hole in it.
                    let inner = [
                        rect((20.0, 160.0), (2.0, 4.3), false),
                        rect((60.0, 90.0), (2.8, 3.5), true),
                    ];
                    assert_eq!(
                        outline_and_holes(surface, &inner),
                        Some(vec![0, 1]),
                        "{kind}"
                    );
                    // A loop that goes round the tube is a band, not a hole.
                    let band: Vec<[f64; 3]> = (0..32)
                        .map(|k| at(1.0, TAU * f64::from(k) / 32.0))
                        .collect();
                    assert_eq!(
                        outline_and_holes(surface, &[outline.clone(), band]),
                        None,
                        "{kind}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_pieces_beside_the_largest_are_the_ones_that_a_broken_outline_gives_back() {
        // A sphere of eight stacks and twelve slices at any size and turned: the cap at the top and a smaller one at
        // the bottom are two pieces of the triangles that are kept, and the bottom one is what goes back.
        for (scale, angles) in [
            (1.0, [0.0; 3]),
            (0.1, [0.5, -0.9, 1.3]),
            (10.0, [2.0, 0.3, -1.1]),
        ] {
            let sphere: Vec<_> = uv_sphere(8, 12, 1.0)
                .iter()
                .map(|t| t.map(|v| v.map(|c| c * scale)))
                .collect();
            let mut builder = MeshBuilder::new();
            for t in turned(&sphere, angles, [3.0, -4.0, 5.0]) {
                builder.push_triangle(t);
            }
            let mesh = builder.finish();
            let topology = Topology::build(&mesh).unwrap();
            let all: Vec<u32> = (0..mesh.triangles.len() as u32).collect();
            let height = |t: u32| {
                sphere[t as usize]
                    .iter()
                    .map(|v| f64::from(v[2]))
                    .sum::<f64>()
                    / 3.0
                    / f64::from(scale)
            };
            let kept = |t: u32| height(t) > 0.3 || height(t) < -0.8;
            let bottom: Vec<u32> = all.iter().copied().filter(|&t| height(t) < -0.8).collect();
            assert!(!bottom.is_empty());
            let mut back = minor_pieces(&topology, &all, kept);
            back.sort_unstable();
            assert_eq!(back, bottom);
            // One piece has nothing beside it.
            assert!(minor_pieces(&topology, &all, |t| height(t) > 0.3).is_empty());
        }
    }

    #[test]
    fn a_curved_face_in_pieces_keeps_the_largest_and_gives_the_others_back_at_any_size_and_turn() {
        use crate::testutil::{Tri, sector};
        use std::f64::consts::{FRAC_PI_3, TAU};
        // The arc of a wall (24 columns) and the cone of a chamfer all round (192: with 48 the chords of the wall beside it
        // sag by more than the check of the chords allows and units of the wall go back too).
        let wall = sector((10.0, 2.0 * FRAC_PI_3, 6.0), 0.0, (24, 0), false);
        let pin = revolution(
            &[
                (0.0, 0.0),
                (5.0, 0.0),
                (5.0, 11.0),
                (4.0, 12.0),
                (0.0, 12.0),
            ],
            192,
        );
        let column_of = |triangles: &[Tri],
                         columns: f64,
                         step: f64,
                         on: &dyn Fn(&Tri) -> bool|
         -> Vec<Option<usize>> {
            triangles
                .iter()
                .map(|t| {
                    let c: [f64; 2] = std::array::from_fn(|k| {
                        t.iter().map(|v| f64::from(v[k])).sum::<f64>() / 3.0
                    });
                    on(t).then(|| {
                        ((c[1].atan2(c[0]).rem_euclid(TAU) / step) as usize)
                            .min(columns as usize - 1)
                    })
                })
                .collect()
        };
        let radius = |v: &[f32; 3]| f64::from(v[0]).hypot(f64::from(v[1]));
        let wall_columns = column_of(&wall, 24.0, 2.0 * FRAC_PI_3 / 24.0, &|t| {
            t.iter().all(|v| (radius(v) - 10.0).abs() < 1e-4)
        });
        let cone_columns = column_of(&pin, 192.0, TAU / 192.0, &|t| {
            let z = |f: fn(f32, f32) -> f32| t.iter().map(|v| v[2]).fold(t[0][2], f);
            (z(f32::min) - 11.0).abs() < 1e-4 && (z(f32::max) - 12.0).abs() < 1e-4
        });
        // (the shape, the column of each of its triangles, how many columns, and the faces beside the curved one: the ends,
        // top and bottom of the wall; the wall, top and bottom of the pin)
        let shapes = [
            (&wall, &wall_columns, 24usize, 4usize, "wall"),
            (&pin, &cone_columns, 192, 3, "cone"),
        ];
        for (triangles, columns, count, others, name) in shapes {
            // one, two and three gaps: the pieces between them are one to three of 1 to 11 triangles and the rest
            let gaps: [&[usize]; 3] = if count == 24 {
                [&[5], &[3, 8], &[1, 4, 7]]
            } else {
                [&[60, 64], &[60, 62, 66], &[60, 62, 65, 69]]
            };
            let runs = |gaps: &[usize]| -> Vec<usize> {
                // the columns that stay, between the gaps (round the cone, so the last run joins the first)
                let mut runs: Vec<usize> = Vec::new();
                let mut run = 0;
                for c in 0..count {
                    if gaps.contains(&c) {
                        runs.push(run);
                        run = 0;
                    } else {
                        run += 1;
                    }
                }
                if count > 24 {
                    run += runs.remove(0); // a ring: the end joins the beginning
                    runs.push(run);
                } else {
                    runs.push(run);
                }
                runs
            };
            for gaps in gaps {
                let largest = *runs(gaps).iter().max().unwrap();
                for (scale, angles) in [
                    (1.0, [0.0; 3]),
                    (0.1, [0.4, -0.7, 1.1]),
                    (10.0, [-1.2, 0.3, 2.0]),
                ] {
                    let scaled: Vec<Tri> = triangles
                        .iter()
                        .map(|t| t.map(|v| v.map(|x| (f64::from(x) * scale) as f32)))
                        .collect();
                    let mut builder = MeshBuilder::new();
                    for t in turned(&scaled, angles, [35.0 * scale, -20.0 * scale, 15.0 * scale]) {
                        builder.push_triangle(t);
                    }
                    let mesh = builder.finish();
                    let topology = Topology::build(&mesh).unwrap();
                    let mut regions = grow(&mesh, &topology);
                    crate::shapes::find(&mesh, &topology, &mut regions);
                    let first = regions.planes.len() as u32;
                    // the facets of the gaps go back to the flat faces they were made of, as after a peel
                    let back: Vec<u32> = (0..mesh.triangles.len() as u32)
                        .filter(|&t| columns[t as usize].is_some_and(|c| gaps.contains(&c)))
                        .collect();
                    assert!(
                        back.iter().all(|&t| regions.region_of[t as usize] >= first),
                        "{name} {gaps:?}: the curved face is there"
                    );
                    regions.demote_units(&back);
                    let brep = build(&mesh, &topology, regions).unwrap();
                    let at = format!("{name} {gaps:?} x{scale}");
                    // the faces beside the curved one, the curved one (its largest piece) and a flat face for every column that is not in it
                    let dump = || {
                        let mut sizes = vec![0usize; brep.faces.len()];
                        for &f in &brep.triangle_face {
                            sizes[f as usize] += 1;
                        }
                        brep.faces
                            .iter()
                            .zip(sizes)
                            .map(|(f, n)| format!("{:?}x{n}", f.surface))
                            .collect::<Vec<_>>()
                            .join(" ")
                    };
                    assert_eq!(
                        brep.faces.len(),
                        others + 1 + count - largest,
                        "{at}: {}",
                        dump()
                    );
                    assert_eq!(
                        brep.conical_faces + brep.cylindrical_faces,
                        1 + usize::from(name == "cone"),
                        "{at}"
                    );
                    assert_closed(&brep);
                    assert_eq!(genus(&brep), 0, "{at}");
                }
            }
        }
    }

    #[test]
    fn a_cylinder_is_made_exactly_tangent_to_the_flat_faces_that_touch_it_along_a_line() {
        use crate::cylinder::Cylinder;
        let axis = {
            let v = [0.3, -0.5, 0.8];
            let n = norm(v);
            v.map(|x| x / n)
        };
        // Two directions across the axis and square to each other.
        let e1 = {
            let v = cross(axis, [0.0, 0.0, 1.0]);
            v.map(|x| x / norm(v))
        };
        let e2 = cross(axis, e1);
        for scale in [0.1, 1.0, 10.0] {
            let (radius, tolerance) = (3.0 * scale, 4e-5 * scale);
            let origin = [2.0 * scale, -scale, 0.5 * scale];
            let cylinder = |origin| Cylinder {
                origin,
                axis,
                ref_dir: e1,
                radius,
                concave: false,
            };
            let plane = |normal: [f64; 3], through: f64| Plane {
                normal,
                offset: dot(normal, origin) + through,
            };
            // A fillet between two walls: the planes are a hair farther and a hair nearer than the radius.
            for (a, b) in [(3e-6, -2e-6), (-4e-6, 4e-6), (0.0, 1e-6)] {
                let (topology, mut regions) = fillet_regions(
                    [
                        plane(e1, radius + a * scale),
                        plane(e2, -radius + b * scale),
                    ],
                    cylinder(origin),
                    tolerance,
                );
                assert!(
                    tangent_off(&regions, 0)
                        .abs()
                        .max(tangent_off(&regions, 1).abs())
                        > 5e-7 * scale
                );
                tangent_planes(&topology, &mut regions, None);
                for i in 0..2 {
                    assert!(
                        tangent_off(&regions, i).abs() < 1e-12 * scale,
                        "scale {scale}, plane {i}: {:e}",
                        tangent_off(&regions, i)
                    );
                }
                let Curved::Cylinder(c) = &regions.curved[0] else {
                    unreachable!("a cylinder")
                };
                // It moved across the axis, by what the planes asked and no more.
                assert!(dot(sub(c.origin, origin), axis).abs() < 1e-12 * scale);
                assert!(
                    norm(sub(c.origin, origin))
                        <= 1.01 * (a.abs() + b.abs()) * scale + 1e-12 * scale
                );
            }
            // The end of a slot: two parallel walls, a hair off the diameter: halfway between them.
            let (topology, mut regions) = fillet_regions(
                [
                    plane(e1, radius + 3e-6 * scale),
                    plane(e1, -radius - 1e-6 * scale),
                ],
                cylinder(origin),
                tolerance,
            );
            tangent_planes(&topology, &mut regions, None);
            let (first, second) = (tangent_off(&regions, 0), tangent_off(&regions, 1));
            assert!(
                (first - second).abs() < 1e-9 * scale
                    && (first - 2e-6 * scale).abs() < 1e-9 * scale,
                "{first:e} {second:e}"
            );
            // A wall that cuts the cylinder, one that is not along the axis and one that is too far are left alone.
            let leaning = {
                let v = [
                    e1[0] + 1e-3 * axis[0],
                    e1[1] + 1e-3 * axis[1],
                    e1[2] + 1e-3 * axis[2],
                ];
                v.map(|x| x / norm(v))
            };
            for wall in [
                plane(e1, 0.5 * radius),
                plane(leaning, radius + 3e-6 * scale),
                plane(e1, radius + 3.0 * tolerance),
            ] {
                let (topology, mut regions) =
                    fillet_regions([wall, wall], cylinder(origin), tolerance);
                tangent_planes(&topology, &mut regions, None);
                let Curved::Cylinder(c) = &regions.curved[0] else {
                    unreachable!("a cylinder")
                };
                assert_eq!(c.origin, origin, "scale {scale}");
            }
        }
    }

    #[test]
    fn a_fillet_between_two_walls_is_turned_to_the_line_where_they_meet() {
        use crate::cylinder::Cylinder;
        let line = {
            let v = [0.3, -0.5, 0.8];
            v.map(|x| x / norm(v))
        };
        let e1 = {
            let v = cross(line, [0.0, 0.0, 1.0]);
            v.map(|x| x / norm(v))
        };
        let e2 = cross(line, e1);
        let unit = |v: [f64; 3]| v.map(|x| x / norm(v));
        for scale in [0.1, 1.0, 10.0] {
            let (radius, limit) = (3.0 * scale, 8e-5 * scale);
            let origin = [2.0 * scale, -scale, 0.5 * scale];
            // The corners of the fillet, along the line and a little way round it.
            let corners: Vec<[f64; 3]> = [-4.0, 4.0]
                .iter()
                .flat_map(|h| {
                    [0.0, 0.5].map(|a: f64| {
                        std::array::from_fn(|c| {
                            origin[c]
                                + h * scale * line[c]
                                + radius * (a.cos() * e1[c] + a.sin() * e2[c])
                        })
                    })
                })
                .collect();
            // Two walls that the cylinder (about the line) is tangent to, at 90 and at 60 degrees from one another.
            for angle in [std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_3] {
                let (n1, n2) = (
                    e1,
                    unit(std::array::from_fn(|c| {
                        angle.cos() * e1[c] + angle.sin() * e2[c]
                    })),
                );
                let wall = |n: [f64; 3], gap: f64| Plane {
                    normal: n,
                    offset: dot(n, origin) + radius + gap,
                };
                let fitted = |tilt: f64| Cylinder {
                    origin: std::array::from_fn(|c| origin[c] + 2e-5 * scale * e1[c]),
                    axis: unit(std::array::from_fn(|c| {
                        line[c] + tilt * e2[c] + 0.5 * tilt * e1[c]
                    })),
                    ref_dir: e1,
                    radius,
                    concave: false,
                };
                let walls = [wall(n1, 1e-5 * scale), wall(n2, -1e-5 * scale)];
                let turned = squared_to_flats(&fitted(1e-4), &corners, &walls, limit)
                    .expect("a fillet between two walls");
                assert!(
                    norm(cross(turned.axis, line)) < 1e-12,
                    "scale {scale}: {:e}",
                    norm(cross(turned.axis, line))
                );
                // It turns about the point of its old axis that is nearest the middle of its corners.
                let fit = fitted(1e-4);
                let mean: [f64; 3] = std::array::from_fn(|c| {
                    corners.iter().map(|p| p[c]).sum::<f64>() / corners.len() as f64
                });
                let pivot: [f64; 3] = std::array::from_fn(|c| {
                    fit.origin[c] + dot(sub(mean, fit.origin), fit.axis) * fit.axis[c]
                });
                let from = sub(pivot, turned.origin);
                let across: [f64; 3] =
                    std::array::from_fn(|c| from[c] - dot(from, turned.axis) * turned.axis[c]);
                assert!(norm(across) < 1e-12 * scale, "{:e}", norm(across));
                // And the planes then make it exactly tangent to both.
                let moved = tangent_to_flats(&turned, &walls, limit).expect("both walls");
                for w in &walls {
                    assert!((w.distance(moved.origin).abs() - radius).abs() < 1e-12 * scale);
                }
                // Not turned: walls that are parallel (the end of a slot) or meet at less than a half sine, a tilt of more
                // than the angle that two directions are one for, and a wall that is farther than it may be.
                let flat = |a: Plane, b: Plane, tilt: f64| {
                    squared_to_flats(&fitted(tilt), &corners, &[a, b], limit)
                };
                assert!(flat(walls[0], wall(n1.map(|x| -x), 0.0), 1e-4).is_none());
                assert!(
                    flat(
                        walls[0],
                        wall(
                            unit(std::array::from_fn(|c| 0.9 * e1[c] + 0.2 * e2[c])),
                            0.0
                        ),
                        1e-4
                    )
                    .is_none()
                );
                assert!(flat(walls[0], walls[1], 2e-2).is_none());
                assert!(flat(walls[0], wall(n2, 3.0 * limit), 1e-4).is_none());
            }
        }
    }

    #[test]
    fn a_corner_where_a_flat_face_touches_a_cylinder_is_put_on_the_line_between_them() {
        use crate::cylinder::Cylinder;
        let axis = {
            let v = [0.3, -0.5, 0.8];
            let n = norm(v);
            v.map(|x| x / n)
        };
        let e1 = {
            let v = cross(axis, [0.0, 0.0, 1.0]);
            v.map(|x| x / norm(v))
        };
        let e2 = cross(axis, e1);
        for scale in [0.1, 1.0, 10.0] {
            let radius = 3.0 * scale;
            // A cylinder about `axis` through `centre`, a wall tangent to it (touching along the line at `radius`
            // along `e1` from the axis) and a floor square to the axis, `height` above the centre.
            let centre = [2.0 * scale, -scale, 0.5 * scale];
            let height = 1.5 * scale;
            let cylinder = Curved::Cylinder(Cylinder {
                origin: centre,
                axis,
                ref_dir: e1,
                radius,
                concave: false,
            });
            let wall = Plane {
                normal: e1,
                offset: dot(e1, centre) + radius,
            };
            let floor = Plane {
                normal: axis,
                offset: dot(axis, centre) + height,
            };
            let corner: [f64; 3] =
                std::array::from_fn(|c| centre[c] + radius * e1[c] + height * axis[c]);
            // A guess a few microns along the wall and the floor: where Gauss-Newton stops on a double root.
            let guess: [f64; 3] = std::array::from_fn(|c| corner[c] + 4e-6 * scale * e2[c]);
            let at = on_tangent_line(guess, &[wall, floor], std::slice::from_ref(&cylinder));
            assert!(
                norm(sub(at, corner)) < 1e-12 * scale,
                "scale {scale}: {:e}",
                norm(sub(at, corner))
            );
            // A wall that does not touch the cylinder, or none: the guess stays.
            let apart = Plane {
                normal: e1,
                offset: dot(e1, centre) + 1.5 * radius,
            };
            assert_eq!(
                on_tangent_line(guess, &[apart, floor], std::slice::from_ref(&cylinder)),
                guess
            );
            assert_eq!(
                on_tangent_line(guess, &[floor], std::slice::from_ref(&cylinder)),
                guess
            );
        }
    }

    #[test]
    fn a_cylinder_tangent_to_a_flat_face_and_to_another_cylinder_keeps_both_and_the_hairline() {
        use crate::cylinder::Cylinder;
        use crate::testutil::cube;
        // Four triangles of a cube in a row, each touching the next: a floor, a convex cylinder, a concave cylinder
        // (the two make an S that steps up) and a second floor.
        let mut builder = MeshBuilder::new();
        for t in cube([0.0; 3], 1.0, false) {
            builder.push_triangle(t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let mut row = vec![0u32];
        while row.len() < 4 {
            let last = row[row.len() - 1];
            let before = row.len().checked_sub(2).map_or(u32::MAX, |i| row[i]);
            let next = topology
                .edge_triangles
                .iter()
                .find_map(|&[a, b]| {
                    (a == last && b != before && !row.contains(&b))
                        .then_some(b)
                        .or((b == last && a != before && !row.contains(&a)).then_some(a))
                })
                .expect("a neighbour");
            row.push(next);
        }
        let turn = |v: [f64; 3], axis: [f64; 3], angle: f64| {
            // Rodrigues' formula
            let (s, c) = angle.sin_cos();
            let k = cross(axis, v);
            let d = dot(axis, v);
            std::array::from_fn(|i| v[i] * c + k[i] * s + axis[i] * d * (1.0 - c))
        };
        let tilt = {
            let v = [0.3, -0.5, 0.8];
            let n = norm(v);
            v.map(|x| x / n)
        };
        for scale in [0.1, 1.0, 10.0] {
            for angle in [0.0, 0.7, 2.3] {
                for (off1, off2) in [(3e-6, -2e-6), (-4e-6, 1e-6), (0.0, 5e-6)] {
                    let (r1, r2) = (3.0 * scale, 2.0 * scale);
                    let frame = |v: [f64; 3]| turn(v, tilt, angle);
                    let (x, y, z) = (
                        frame([1.0, 0.0, 0.0]),
                        frame([0.0, 1.0, 0.0]),
                        frame([0.0, 0.0, 1.0]),
                    );
                    let at = |a: f64, b: f64| -> [f64; 3] {
                        std::array::from_fn(|i| {
                            a * scale * x[i] + b * scale * y[i] + 0.4 * scale * z[i]
                        })
                    };
                    // Floor y = 0; the convex cylinder touches it, the concave one touches the floor at y = r1 + r2.
                    let floor = |height: f64| Plane {
                        normal: y,
                        offset: dot(y, at(0.0, 0.0)) + height * scale,
                    };
                    let a = Cylinder {
                        origin: at(4.0, 3.0 + off1),
                        axis: z,
                        ref_dir: x,
                        radius: r1,
                        concave: false,
                    };
                    let b = Cylinder {
                        origin: at(4.0 + 5.0, 3.0 + off2),
                        axis: z,
                        ref_dir: x,
                        radius: r2,
                        concave: true,
                    };
                    let mut regions = Regions::none(mesh.triangles.len());
                    regions.tolerance = 4e-5 * scale;
                    regions.planes = vec![floor(0.0), floor(5.0)];
                    regions.curved = vec![Curved::Cylinder(a), Curved::Cylinder(b)];
                    for (t, region) in row.iter().zip([0u32, 2, 3, 1]) {
                        regions.region_of[*t as usize] = region;
                    }
                    // The order of `build`.
                    tangent_planes(&topology, &mut regions, None);
                    tangent_cylinders(&topology, &mut regions);
                    let (Curved::Cylinder(a), Curved::Cylinder(b)) =
                        (&regions.curved[0], &regions.curved[1])
                    else {
                        unreachable!("two cylinders");
                    };
                    let touch =
                        |c: &Cylinder, plane: &Plane| plane.distance(c.origin).abs() - c.radius;
                    let tag = format!("scale {scale}, turn {angle}, off ({off1:e}, {off2:e})");
                    assert!(
                        touch(a, &regions.planes[0]).abs() < 1e-9 * scale,
                        "{tag}: convex {:e}",
                        touch(a, &regions.planes[0])
                    );
                    assert!(
                        touch(b, &regions.planes[1]).abs() < 1e-9 * scale,
                        "{tag}: concave {:e}",
                        touch(b, &regions.planes[1])
                    );
                    // Never crossing: the circles are the hairline apart that `tangent_cylinders` leaves.
                    let apart = norm(sub(b.origin, a.origin));
                    let gap = apart - (r1 + r2);
                    assert!(
                        (gap - 0.05 * regions.tolerance).abs() < 1e-9 * scale,
                        "{tag}: gap {gap:e}"
                    );
                }
            }
        }
    }

    /// The angle between the tangent of `curve` at `t` (0 or 1) and the line `along`, in radians.
    fn off_direction(curve: &BSpline, t: f64, along: [f64; 3]) -> f64 {
        let d = curve.tangent(t);
        (norm(cross(d, along)) / (norm(d) * norm(along))).asin()
    }

    /// `v` turned by `angle` about the axis `about` (Rodrigues' formula).
    fn turn_about(v: [f64; 3], about: [f64; 3], angle: f64) -> [f64; 3] {
        let (s, c) = angle.sin_cos();
        let (k, d) = (cross(about, v), dot(about, v));
        std::array::from_fn(|i| v[i] * c + k[i] * s + about[i] * d * (1.0 - c))
    }

    #[test]
    fn a_curve_where_two_surfaces_cross_leaves_its_ends_along_the_crossing() {
        use crate::cylinder::Cylinder;
        let about = {
            let v = [0.3, -0.5, 0.8];
            let n = norm(v);
            v.map(|x| x / n)
        };
        // A pin of radius 3 along z and a bore of radius 2 along x across it, from above: the saddle where
        // they meet is no circle. The curve is taken through eleven points of it, from -0.5 to 0.5 radians.
        for scale in [0.1, 1.0, 10.0] {
            for angle in [0.0, 0.7, 2.3] {
                let at = |v: [f64; 3]| turn_about(v.map(|x| x * scale), about, angle);
                let pin = Curved::Cylinder(Cylinder {
                    origin: at([0.0, 0.0, 0.0]),
                    axis: at([0.0, 0.0, 1.0]).map(|x| x / scale),
                    ref_dir: at([1.0, 0.0, 0.0]).map(|x| x / scale),
                    radius: 3.0 * scale,
                    concave: false,
                });
                let bore = Curved::Cylinder(Cylinder {
                    origin: at([0.0, 0.0, 1.0]),
                    axis: at([1.0, 0.0, 0.0]).map(|x| x / scale),
                    ref_dir: at([0.0, 1.0, 0.0]).map(|x| x / scale),
                    radius: 2.0 * scale,
                    concave: true,
                });
                let through: Vec<[f64; 3]> = (0..=10)
                    .map(|k| {
                        let phi = -0.5 + 0.1 * f64::from(k);
                        let y = 3.0 * phi.sin();
                        at([3.0 * phi.cos(), y, 1.0 + (4.0 - y * y).sqrt()])
                    })
                    .collect();
                let sides = [Side::Curved(&pin), Side::Curved(&bore)];
                let (curve, _) = crossing_curve(
                    through.clone(),
                    (&[], &[&pin, &bore]),
                    &sides,
                    (1e-4 * scale, 1e-3 * scale),
                )
                .expect("a curve");
                // Where the two meet, the curve runs along the cross of their normals.
                for (t, p) in [(0.0, through[0]), (1.0, through[10])] {
                    let along = cross(sides[0].normal(p).unwrap(), sides[1].normal(p).unwrap());
                    let off = off_direction(&curve, t, along);
                    assert!(off < 1e-9, "scale {scale}, turn {angle}, end {t}: {off:e}");
                }
            }
        }
    }

    #[test]
    fn a_curve_where_a_plane_cuts_a_cone_leaves_its_ends_along_the_cut() {
        use crate::curved::Cone;
        let about = {
            let v = [-0.4, 0.2, 0.9];
            let n = norm(v);
            v.map(|x| x / n)
        };
        for scale in [0.1, 1.0, 10.0] {
            for angle in [0.0, 1.1, 2.9] {
                let at = |v: [f64; 3]| turn_about(v.map(|x| x * scale), about, angle);
                let cone = Curved::Cone(Cone {
                    apex: at([0.0, 0.0, 0.0]),
                    axis: at([0.0, 0.0, 1.0]).map(|x| x / scale),
                    ref_dir: at([1.0, 0.0, 0.0]).map(|x| x / scale),
                    half_angle: 0.5,
                    base: 4.0 * scale,
                    concave: false,
                });
                // A plane tilted across the cone: z = 5 + 0.3 x, cutting it in an ellipse.
                let n = {
                    let v = [-0.3, 0.0, 1.0];
                    let l = norm(v);
                    at(v.map(|x| x / l)).map(|x| x / scale)
                };
                let plane = Plane {
                    normal: n,
                    offset: dot(n, at([0.0, 0.0, 5.0])),
                };
                let (tolerance, from, to) = (
                    1e-4 * scale,
                    project_onto(at([2.2, 1.0, 5.6]), &[plane], &[&cone], 1e-4 * scale),
                    project_onto(at([2.0, 1.6, 5.6]), &[plane], &[&cone], 1e-4 * scale),
                );
                let (from, to) = (from.expect("on the cut"), to.expect("on the cut"));
                let curve =
                    intersection_curve(&cone, &plane, from, to, tolerance).expect("a curve");
                for (t, p) in [(0.0, from), (1.0, to)] {
                    let along = cross(cone.gradient(p).unwrap(), plane.normal);
                    let off = off_direction(&curve, t, along);
                    assert!(off < 1e-9, "scale {scale}, turn {angle}, end {t}: {off:e}");
                }
            }
        }
    }

    #[test]
    fn two_edges_go_on_from_one_another_within_fifteen_degrees() {
        // Two edges leave a corner in directions that are opposite where the curve goes straight on and turn by
        // the angle between them and that.
        let leave = |degrees: f64| {
            let t = degrees.to_radians();
            ([-1.0, 0.0, 0.0], [t.cos(), t.sin(), 0.0])
        };
        for degrees in [0.0, 0.01, 5.0, 10.0, 14.5] {
            let (a, b) = leave(degrees);
            assert!(goes_on(a, b), "{degrees} degrees");
        }
        for degrees in [15.5, 20.0, 45.0, 90.0, 180.0] {
            let (a, b) = leave(degrees);
            assert!(!goes_on(a, b), "{degrees} degrees");
        }
    }

    #[test]
    fn a_curve_that_wanders_off_its_chords_is_longer_than_they_are_and_is_not_kept() {
        // Five corners on an arc of a circle of any size, each 7 degrees from the next: the cubic through them is
        // the arc, a fraction of a per cent longer than the chords. Through the corners of a straight line it goes
        // out and back between them (here by six times the length) and is no curve of these chords.
        for scale in [0.1, 1.0, 10.0] {
            let arc: Vec<[f64; 3]> = (0..5)
                .map(|k| {
                    let t = (7.0 * k as f64).to_radians();
                    [scale * t.cos(), scale * t.sin(), 0.0]
                })
                .collect();
            assert!(
                is_no_longer(&BSpline::interpolate(&arc).unwrap(), &arc),
                "arc, x{scale}"
            );
            let line: Vec<[f64; 3]> = (0..5)
                .map(|k| [scale * 0.01 * k as f64, 0.0, 0.0])
                .collect();
            let wander: Vec<[f64; 3]> = (0..5)
                .map(|k| {
                    [
                        scale * 0.01 * k as f64,
                        scale * 0.04 * ((k % 2) as f64),
                        0.0,
                    ]
                })
                .collect();
            let curve = BSpline::interpolate(&wander).unwrap();
            assert!(!is_no_longer(&curve, &line), "wander, x{scale}");
            assert!(
                is_no_longer(&BSpline::interpolate(&line).unwrap(), &line),
                "line, x{scale}"
            );
        }
    }

    #[test]
    fn a_curve_passes_by_every_corner_in_order_or_it_is_not_kept() {
        for scale in [0.1, 1.0, 10.0] {
            let corners: Vec<[f64; 3]> = (0..6)
                .map(|k| [scale * k as f64, scale * (k * k) as f64 * 0.1, 0.0])
                .collect();
            let curve = BSpline::interpolate(&corners).unwrap();
            let limit = 1e-6 * scale;
            assert!(
                passes_in_order(&curve, &corners, limit),
                "in order, x{scale}"
            );
            let mut swapped = corners.clone();
            swapped.swap(2, 3);
            assert!(
                !passes_in_order(&curve, &swapped, limit),
                "swapped, x{scale}"
            );
            let mut off = corners.clone();
            off[3][2] += 1e-3 * scale;
            assert!(
                !passes_in_order(&curve, &off, limit),
                "off by a thousandth of the size, x{scale}"
            );
        }
    }

    #[test]
    fn an_outline_whose_curve_runs_through_another_edge_touches_itself_and_one_too_long_is_not_judged_clear()
     {
        use std::f64::consts::FRAC_PI_2;
        for scale in [0.1, 1.0, 10.0] {
            for angles in [[0.0; 3], [0.5, -0.9, 1.3]] {
                let sector =
                    rounded_sector((20.0 * scale, FRAC_PI_2, 10.0 * scale), scale, (36, 24));
                let solid =
                    crate::solid::prepare(&model_of(&turned(&sector, angles, [0.0; 3]))).unwrap();
                let mut brep = solid.brep_chords(true, true, true, true, false).unwrap();
                let at = format!("x{scale}, turned {angles:?}");
                let none = vec![None; brep.edges.len()];
                let spline = brep
                    .curves
                    .iter()
                    .position(|c| matches!(c, Curve::Spline(_)))
                    .expect("a spline edge");
                let Curve::Spline(curve) = brep.curves[spline] else {
                    unreachable!()
                };
                let faces: Vec<usize> = (0..brep.faces.len())
                    .filter(|&f| {
                        brep.loops_of(&brep.faces[f])
                            .iter()
                            .flat_map(|l| brep.edges_of(l))
                            .any(|o| o.edge as usize == spline)
                    })
                    .collect();
                assert_eq!(faces.len(), 2, "{at}");
                let judge = |brep: &Brep, f: usize, limit: usize| {
                    brep.outline_touches_itself(f, &none, &[], (brep.tolerance, limit))
                };
                for &f in &faces {
                    assert!(!judge(&brep, f, MAX_TOUCH_NODES), "{at}: face {f} as it is");
                    assert!(
                        judge(&brep, f, 3),
                        "{at}: face {f}, an outline over the limit"
                    );
                }
                // The curve bent through a corner of the edge across the outline from it.
                let ring = brep
                    .edges_of(&brep.loops_of(&brep.faces[faces[0]])[0])
                    .to_vec();
                let at_spline = ring.iter().position(|o| o.edge as usize == spline).unwrap();
                let across = ring[(at_spline + ring.len() / 2) % ring.len()];
                let corner = brep.points
                    [brep.edges[across.edge as usize][usize::from(!across.forward)] as usize];
                let points = &mut brep.splines[curve as usize].points;
                let last = points.len() - 2;
                points[2..last].fill(corner);
                assert!(
                    judge(&brep, faces[0], MAX_TOUCH_NODES),
                    "{at}: the curve runs through an edge"
                );
            }
        }
    }

    #[test]
    fn the_circles_of_the_surfaces_on_one_axis_start_at_the_azimuth_that_most_of_their_faces_have_a_vertex_at()
     {
        use std::f64::consts::TAU;
        // Everything in lengths of the part, so that the same decisions are made at any size: a loop is its vertices as
        // (azimuth, distance from the axis), `reach` is what a corner may be moved to its surfaces.
        for scale in [0.1, 1.0, 10.0] {
            let (rho, reach) = (5.0 * scale, 0.04 * scale);
            let (axis, here) = ([0.0, 0.0, 1.0], [0.0, 0.0, 0.0]);
            let seam = |region: u32, origin: [f64; 3], weight: usize, loops: &[&[f64]]| Seam {
                region,
                axis,
                origin,
                weight,
                cone: false,
                loops: loops
                    .iter()
                    .map(|l| l.iter().map(|&at| (at, rho)).collect())
                    .collect(),
                across: false,
            };
            // A vertex within a reach of the azimuth either side of the turn, and not beyond it.
            let near = 0.9 * reach / rho;
            assert!(on_seam(&[(1.0, rho), (TAU - near, rho)], 0.0, reach));
            assert!(on_seam(&[(1.0, rho), (near, rho)], 0.0, reach));
            assert!(!on_seam(
                &[(1.0, rho), (1.2 * reach / rho, rho)],
                0.0,
                reach
            ));
            // Faces whose loops all start where the circles do ask for nothing.
            assert!(seam_turns(&[seam(0, here, 10, &[&[0.0], &[near]])], reach).is_empty());
            // A face with a loop elsewhere asks for that azimuth, for every surface on the line.
            let turns = seam_turns(&[seam(7, here, 10, &[&[1.0], &[1.0, 2.0]])], reach);
            assert_eq!(turns, vec![(7, axis, 1.0)], "scale {scale}");
            // Two faces that cannot both have it: the azimuth is the one that leaves the most triangles in faces with
            // all their loops there, and the other face asks again after the turn.
            let faces = [
                seam(1, here, 30, &[&[2.0], &[2.0]]),
                seam(2, here, 100, &[&[1.0, 3.0], &[1.0]]),
            ];
            assert_eq!(
                seam_turns(&faces, reach),
                vec![(1, axis, 1.0)],
                "scale {scale}"
            );
            // A ring whose loop has vertices at two azimuths is right at either: the azimuth of the other loop decides.
            let ring = [seam(3, here, 10, &[&[1.0, 2.0], &[2.0, 4.0]])];
            assert_eq!(
                seam_turns(&ring, reach),
                vec![(3, axis, 2.0)],
                "scale {scale}"
            );
            // Equal weights: what the first face asks for by itself, the start of its last loop.
            let tie = [
                seam(4, here, 10, &[&[-0.5, 3.0]]),
                seam(5, here, 10, &[&[1.0]]),
            ];
            assert_eq!(
                seam_turns(&tie, reach),
                vec![(4, axis, -0.5)],
                "scale {scale}"
            );
            let alone = [seam(6, here, 10, &[&[2.0, 1.0]])];
            assert_eq!(
                seam_turns(&alone, reach),
                vec![(6, axis, 2.0)],
                "scale {scale}"
            );
            // Lines that are a reach apart are one line; a part's width apart, two.
            let one = [
                seam(1, here, 10, &[&[1.0]]),
                seam(2, [0.5 * reach, 0.0, 3.0], 10, &[&[1.0]]),
            ];
            assert_eq!(seam_turns(&one, reach).len(), 1, "scale {scale}");
            let two = [
                seam(1, here, 10, &[&[1.0]]),
                seam(2, [4.0 * rho, 0.0, 0.0], 10, &[&[2.0]]),
            ];
            assert_eq!(seam_turns(&two, reach).len(), 2, "scale {scale}");
        }
    }

    #[test]
    fn a_seam_that_leans_is_made_exact_by_turning_to_the_azimuth_that_every_face_of_its_line_has_a_vertex_at()
     {
        for scale in [0.1, 1.0, 10.0] {
            let (rho, reach) = (5.0 * scale, 0.04 * scale);
            let (axis, here) = ([0.0, 0.0, 1.0], [0.0, 0.0, 0.0]);
            let seam = |region: u32, origin: [f64; 3], loops: &[&[f64]]| Seam {
                region,
                axis,
                origin,
                weight: 10,
                cone: true,
                loops: loops
                    .iter()
                    .map(|l| l.iter().map(|&at| (at, rho)).collect())
                    .collect(),
                across: false,
            };
            // Within a reach of the start of the circles, so that the face is right, and not on it.
            let lean = 0.5 * reach / rho;
            let turns = |faces: &[Seam]| exact_turns(faces, &[], reach);
            // Loops with a vertex on the line, to the last digits: nothing to turn.
            assert!(turns(&[seam(0, here, &[&[1e-12], &[0.0, 2.0]])]).is_empty());
            // A loop with a vertex a hair off it: its azimuth, the nearest of the vertices that the face has all round.
            assert_eq!(
                turns(&[seam(1, here, &[&[2.0, lean, -0.2]])]),
                vec![(1, axis, lean)],
                "scale {scale}"
            );
            assert_eq!(
                turns(&[seam(2, here, &[&[lean], &[3.0, lean]])]),
                vec![(2, axis, lean)],
                "scale {scale}"
            );
            // Two loops that have no vertex at one azimuth, or two faces that have none: the seams stay as they are.
            assert!(turns(&[seam(3, here, &[&[lean], &[-lean]])]).is_empty());
            assert!(
                turns(&[seam(4, here, &[&[lean]]), seam(5, here, &[&[2.0 * lean]])]).is_empty()
            );
            // Two faces that share one: it is turned to.
            assert_eq!(
                turns(&[seam(6, here, &[&[lean, 1.0]]), seam(7, here, &[&[lean]])]),
                vec![(6, axis, lean)],
                "scale {scale}"
            );
            // A hole cut across the line: `Attempt::Turn` decides where its circles start.
            assert!(
                exact_turns(&[seam(8, here, &[&[lean]])], &[(axis, 1.0, 2.0)], reach).is_empty()
            );
            // Lines that are a part's width apart are two.
            let two = [
                seam(9, here, &[&[lean]]),
                seam(10, [4.0 * rho, 0.0, 0.0], &[&[2.0 * lean]]),
            ];
            assert_eq!(turns(&two).len(), 2, "scale {scale}");
            // A cylinder or a torus is meshed whatever its seam leans by: no turn for a line with no cone.
            let flat = Seam {
                cone: false,
                ..seam(11, here, &[&[lean]])
            };
            assert!(turns(&[flat]).is_empty(), "scale {scale}");
        }
    }

    #[test]
    fn the_seam_runs_between_the_nearest_vertices_on_its_line_whatever_the_noise_of_their_azimuths()
    {
        for scale in [0.1, 1.0, 10.0] {
            let (rho, reach) = (5.0 * scale, 1e-4 * scale);
            // a vertex at azimuth `az` (radians) and height `z`
            let at = |az: f64, z: f64| (az, rho, [rho, 0.0, z * scale]);
            // A notch with two vertices on the line, 3 apart, the one far from the circle above it nearer the line by a hair
            // (what the noise of the corners decides): the seam leaves the near one, whatever the order of the loop.
            let notch = [at(1e-9, 0.0), at(0.5, 0.0), at(0.5, 3.0), at(3e-6, 3.0)];
            let circle = [at(0.0, 10.0)];
            assert_eq!(seam_ends(&notch, &circle, reach), (3, 0), "scale {scale}");
            let reversed: Vec<_> = notch.iter().rev().copied().collect();
            assert_eq!(
                seam_ends(&reversed, &circle, reach),
                (0, 0),
                "scale {scale}"
            );
            // Two loops with two each: the pair that face one another.
            let below = [at(0.0, 0.0), at(0.0, 3.0)];
            let above = [at(1e-7, 4.0), at(0.0, 9.0)];
            assert_eq!(seam_ends(&below, &above, reach), (1, 0), "scale {scale}");
            // No vertex on the line: the one nearest to it, as before.
            let off = [at(0.5, 0.0), at(-0.2, 0.0), at(0.4, 3.0)];
            assert_eq!(
                seam_ends(&off, &[at(0.3, 9.0)], reach),
                (1, 0),
                "scale {scale}"
            );
        }
    }

    type Rings = Vec<Vec<(u32, bool)>>;

    /// The loops of a face on a cylinder or a cone as `seam_cuts` reads them, from their vertices as (azimuth, height from the
    /// origin of the surface): consecutive vertices (the last and the first too) are joined by an arc of the circle about the
    /// axis, counter-clockwise, where they are at one height, and by a line where not. The segments, the loops and the points.
    fn seam_loops(surface: &Curved, loops: &[&[(f64, f64)]]) -> (Segments, Rings, Vec<[f64; 3]>) {
        let mut segments = Segments {
            ends: Vec::new(),
            curve: Vec::new(),
            of: Vec::new(),
            forward: Vec::new(),
            extras: Vec::new(),
            splines: Vec::new(),
            deviation: 0.0,
        };
        let (axis, origin, ref_dir) = (surface.axis(), surface.origin(), surface.ref_dir());
        // The distance from the axis of the circle at a height: that of the surface there.
        let radius = |z: f64| match surface {
            Curved::Cylinder(c) => c.radius,
            Curved::Cone(c) => z * c.half_angle.tan(),
            _ => unreachable!("a cylinder or a cone"),
        };
        let (mut points, mut rings) = (Vec::new(), Vec::new());
        for l in loops {
            let first = points.len() as u32;
            points.extend(
                l.iter()
                    .map(|&(at, z)| surface.ring_point(at, z, radius(z))),
            );
            let ring = (0..l.len())
                .map(|k| {
                    let next = (k + 1) % l.len();
                    let curve = if l[k].1 == l[next].1 {
                        Curve::Circle {
                            centre: std::array::from_fn(|i| origin[i] + l[k].1 * axis[i]),
                            axis,
                            ref_dir,
                            radius: radius(l[k].1),
                        }
                    } else {
                        Curve::Line
                    };
                    (
                        segments.push([first + k as u32, first + next as u32], curve),
                        true,
                    )
                })
                .collect();
            rings.push(ring);
        }
        (segments, rings, points)
    }

    #[test]
    fn a_loop_with_no_vertex_on_the_line_of_the_seam_gets_one_on_an_arc_of_its_circle() {
        use crate::curved::Cone;
        use crate::cylinder::{Cylinder, frame_of};
        use std::f64::consts::TAU;
        let tilted = {
            let v = [0.3, -0.5, 0.8];
            v.map(|x| x / norm(v))
        };
        for (scale, axis, shift, cone) in [
            (1.0, [0.0, 0.0, 1.0], [0.0; 3], false),
            (0.1, [0.0, 0.0, 1.0], [0.0; 3], false),
            (10.0, [0.0, 0.0, 1.0], [0.0; 3], false),
            (1.0, tilted, [3.0, -7.0, 2.0], false),
            (10.0, tilted, [-30.0, 20.0, 5.0], false),
            (1.0, [0.0, 0.0, 1.0], [0.0; 3], true),
            (0.1, [0.0, 0.0, 1.0], [0.0; 3], true),
            (1.0, tilted, [3.0, -7.0, 2.0], true),
            (10.0, tilted, [-30.0, 20.0, 5.0], true),
        ] {
            let (radius, reach) = (5.0 * scale, 0.04 * scale);
            let ref_dir = frame_of(axis).0;
            // Heights run from 1 to 11 above the origin of the surface, which is the apex of the cone.
            let surface = if cone {
                Curved::Cone(Cone {
                    apex: shift,
                    axis,
                    ref_dir,
                    half_angle: 0.3,
                    base: 5.0 * scale,
                    concave: false,
                })
            } else {
                Curved::Cylinder(Cylinder {
                    origin: shift,
                    axis,
                    ref_dir,
                    radius,
                    concave: false,
                })
            };
            let (deg, z) = (f64::to_radians, |z: f64| (z + 1.0) * scale);
            let cuts = |loops: &[&[(f64, f64)]]| {
                let (segments, rings, points) = seam_loops(&surface, loops);
                seam_cuts(
                    &surface,
                    [&rings[0], &rings[1]],
                    &segments,
                    |v| points[v as usize],
                    reach,
                )
            };
            // Where a cut is: its azimuth from where the circles start, its height, and how far it is off the cylinder.
            let place = |p: [f64; 3]| {
                let at = surface.angle(p).rem_euclid(TAU);
                (
                    at.min(TAU - at),
                    surface.profile(p).0,
                    surface.distance(p).abs(),
                )
            };
            // Two circles with vertices elsewhere (a loop of two arcs, a circle with a corner on it): both are cut where the
            // circles start, the longer arc of the first (the one that goes through that azimuth) and the circle.
            let a = [(deg(30.0), z(0.0)), (deg(60.0), z(0.0))];
            let b = [(deg(200.0), z(10.0))];
            let cut = cuts(&[&a, &b]).expect("a seam");
            assert_eq!(cut.iter().map(|c| c.0).collect::<Vec<_>>(), [1, 2]);
            for (&(_, p), height) in cut.iter().zip([0.0, 10.0]) {
                let (at, h, off) = place(p);
                assert!(at < 1e-9 && off < 1e-9 * scale, "scale {scale}: {at} {off}");
                assert!((h - z(height)).abs() < 1e-9 * scale, "scale {scale}: {h}");
            }
            // A vertex within a reach of the start of the circles: the line is its own, and only the other loop is cut.
            let near = 0.3 * reach / radius;
            let a = [(near, z(0.0)), (deg(90.0), z(0.0))];
            let cut = cuts(&[&a, &b]).expect("a seam");
            assert_eq!(cut.iter().map(|c| c.0).collect::<Vec<_>>(), [2]);
            let (at, h, off) = place(cut[0].1);
            assert!(
                (at - near).abs() < 1e-9 && off < 1e-9 * scale,
                "scale {scale}"
            );
            assert!((h - z(10.0)).abs() < 1e-9 * scale, "scale {scale}");
            // Both have one: nothing to cut.
            let b = [(near, z(10.0)), (deg(200.0), z(10.0))];
            assert_eq!(cuts(&[&a, &b]), Some(Vec::new()), "scale {scale}");
            // A notch across the line, whose top is the arc that goes through it (the longer arc of the loop does not): the cut
            // is on that arc, at the height of the notch, and the circle above is cut at its own.
            let notch = [
                (deg(350.0), z(0.0)),
                (deg(350.0), z(5.0)),
                (deg(10.0), z(5.0)),
                (deg(10.0), z(0.0)),
            ];
            let b = [(deg(200.0), z(10.0))];
            let cut = cuts(&[&notch, &b]).expect("a seam");
            assert_eq!(cut.iter().map(|c| c.0).collect::<Vec<_>>(), [1, 4]);
            assert!(
                (place(cut[0].1).1 - z(5.0)).abs() < 1e-9 * scale,
                "scale {scale}"
            );
            // A loop of lines only has no arc to cut: the face is left to be given back.
            let chords = [(deg(-30.0), z(0.0)), (deg(30.0), z(5.0))];
            assert_eq!(cuts(&[&chords, &b]), None, "scale {scale}");
        }
    }

    #[test]
    fn cutting_an_arc_puts_the_new_vertex_between_the_pieces_in_every_loop_that_runs_along_it() {
        // Two loops, one of them running along segment 0 backwards: after the cut at vertex 9 each runs along the two pieces
        // in its own order, and the other segments are as they were.
        let mut segments = Segments {
            ends: vec![[0, 1], [1, 0], [2, 3]],
            curve: vec![Curve::Line; 3],
            of: Vec::new(),
            forward: Vec::new(),
            extras: Vec::new(),
            splines: Vec::new(),
            deviation: 0.0,
        };
        let mut buffer = vec![(0, true), (1, true), (2, false), (0, false), (2, true)];
        let mut raw = vec![
            RawLoop {
                region: 0,
                first: 0,
                len: 2,
                area: [0.0; 3],
            },
            RawLoop {
                region: 1,
                first: 2,
                len: 3,
                area: [0.0; 3],
            },
        ];
        cut_arc(0, 9, &mut buffer, &mut raw, &mut segments);
        assert_eq!(segments.ends, vec![[0, 9], [1, 0], [2, 3], [9, 1]]);
        assert_eq!(
            buffer,
            vec![
                (0, true),
                (3, true),
                (1, true),
                (2, false),
                (3, false),
                (0, false),
                (2, true)
            ]
        );
        assert_eq!(
            (raw[0].first, raw[0].len, raw[1].first, raw[1].len),
            (0, 3, 3, 4)
        );
    }
}
