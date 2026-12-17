// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The edges of a patch: where a flat neighbour cuts the fitted surface.
//!
//! The outline of a patch is a chain of mesh edges that are also edges of its neighbours, and a chord is
//! not on the fitted surface where the mesh is coarse (a facet of 3 mm on a rim that bends with a radius of
//! 1.5 mm: 0.12 mm). Where the face across is a plane that meets the surface at an angle, the edge is the
//! curve where the plane cuts the surface: points of the chords are moved along the plane by Newton's method
//! until they are on the surface, and a cubic B-spline passes through them. The two ends of a run keep the
//! position they have, because they are corners that other faces share. Where the surface is nearly tangent to
//! the plane the cut is ill conditioned (the position of a point along the plane is the distance divided by
//! the sine of the angle) and the chords stay, as they do against any face that is not a plane.

use super::fit::Banded;
use super::study::LocalPatch;
use super::surface::{BSplineSurface, DEGREE, basis_at};
use crate::validate::{cross, dot, norm, sub};

/// A surface that meets a plane at less than this many degrees is taken for tangent to it.
pub(crate) const TANGENT_DEGREES: f64 = 3.0;
/// Rounds of refinement of a curve at most.
const ROUNDS: usize = 8;
/// A run is not given more points than this.
const MAX_POINTS: usize = 20_000;

/// A plane: the points `p` with `normal . (p - point) = 0`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Plane {
    /// A point of the plane.
    pub point: [f64; 3],
    /// A vector of length one.
    pub normal: [f64; 3],
}

impl Plane {
    fn distance(&self, p: [f64; 3]) -> f64 {
        dot(self.normal, sub(p, self.point))
    }
}

/// What lies across the edge of an outline from the mesh vertex `from` to `to`: a flat face (its number,
/// which tells two faces apart, and its plane), or nothing a plane describes.
pub(crate) type Across<'a> = &'a dyn Fn(u32, u32) -> Option<(usize, Plane)>;

/// A clamped cubic B-spline curve on `[0, 1]`: all its knots (with their multiplicities, the ends four
/// times) and its control points.
#[derive(Debug, Clone, PartialEq)]
pub struct Curve {
    /// `points.len() + 4` knots.
    pub knots: Vec<f64>,
    /// The control points; the first and the last are the ends of the curve.
    pub points: Vec<[f64; 3]>,
}

impl Curve {
    /// The point of the curve at `t` (held inside `[0, 1]`).
    pub fn point(&self, t: f64) -> [f64; 3] {
        let (i, w) = basis_at(&self.knots, self.points.len(), t.clamp(0.0, 1.0));
        let mut p = [0.0; 3];
        for (a, &wa) in w.iter().enumerate() {
            for (k, slot) in p.iter_mut().enumerate() {
                *slot += wa * self.points[i + a][k];
            }
        }
        p
    }
}

/// Why the chords of a run stay.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kept {
    /// What lies across is not a plane (another patch, a curved face, loose triangles).
    NoPlane,
    /// They are within the tolerance of the surface already: a curve would not make the file more exact.
    Close,
    /// The surface meets the plane at less than [`TANGENT_DEGREES`] somewhere along the run: the smallest
    /// angle in degrees.
    Tangent(f64),
    /// The cut was not found near the chords, or a curve could not be built through it.
    NoCut,
}

/// What a run of the outline became.
#[derive(Debug, Clone, PartialEq)]
pub enum EdgeShape {
    /// The curve where the plane across cuts the surface.
    Curve {
        /// The curve, from the first vertex of the run to the last.
        curve: Curve,
        /// The largest distance of the curve from the surface (the ends are mesh vertices, which are within the
        /// tolerance of the fit; the rest of the curve is on it).
        to_surface: f64,
        /// The largest distance of the curve from the plane (the same remark for the ends).
        to_plane: f64,
        /// The smallest angle between the surface and the plane along the run, in degrees.
        degrees: f64,
    },
    /// The chords stay.
    Chords(Kept),
}

/// A run of edges of the outline of a patch that lie against one face, and what it became.
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    /// The vertices of the mesh the run passes, as numbers of the patch, the first and the last included (they
    /// are the same vertex when the whole outline is one run).
    pub vertices: Vec<u32>,
    /// The flat face across it, by its number among the faces, when there is one.
    pub face: Option<usize>,
    /// What it became.
    pub shape: EdgeShape,
    /// The largest distance of the chords of the run from the surface: what the file has today.
    pub chords: f64,
}

fn along(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [a[0] + t * b[0], a[1] + t * b[1], a[2] + t * b[2]]
}

pub(super) fn lerp(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    along(a, sub(b, a), t)
}

pub(super) fn lerp2(a: [f64; 2], b: [f64; 2], t: f64) -> [f64; 2] {
    [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
}

/// The unit normal of the surface at `(u, v)`, or `None` where the two partial derivatives are parallel.
fn unit_normal(surface: &BSplineSurface, u: f64, v: f64) -> Option<[f64; 3]> {
    let (_, pu, pv) = surface.derivatives(u, v);
    let n = cross(pu, pv);
    let length = norm(n);
    (length > 1e-300).then(|| n.map(|c| c / length))
}

/// The largest distance from the surface of the points of the chords of a run (eight to an edge).
fn chord_distance(surface: &BSplineSurface, run: &[[f64; 3]], uv: &[[f64; 2]]) -> f64 {
    let mut worst: f64 = 0.0;
    let mut at =
        |x: [f64; 3], h: [f64; 2]| worst = worst.max(surface.nearest_beyond(x, h[0], h[1], worst));
    // Between the eighths that a fit to the chords is made at, not at them.
    for (p, h) in run.windows(2).zip(uv.windows(2)) {
        for j in 0..8 {
            let s = (f64::from(j) + 0.5) / 8.0;
            at(lerp(p[0], p[1], s), lerp2(h[0], h[1], s));
        }
    }
    at(run[run.len() - 1], uv[uv.len() - 1]);
    worst
}

/// The point of the plane that is also on the surface, found from `x` (a point of the plane) and the
/// parameters `uv` near it: Newton's method on the signed distance from the surface, along the plane. It
/// stays within `reach` of `x` and ends within `slack` of the surface (a point beyond the edge of the domain
/// is off the surface by how far). `None` when the surface is nearly tangent to the plane, when it strays, or
/// when twelve steps do not settle it. The point and its parameters.
fn cut_point(
    surface: &BSplineSurface,
    plane: &Plane,
    x: [f64; 3],
    uv: [f64; 2],
    reach: f64,
    slack: f64,
) -> Option<([f64; 3], [f64; 2])> {
    let sin_tangent = TANGENT_DEGREES.to_radians().sin();
    let (mut p, mut h) = (x, uv);
    for _ in 0..12 {
        let (u, v, d) = surface.nearest(p, h[0], h[1]);
        h = [u, v];
        let n = unit_normal(surface, u, v)?;
        let f = dot(n, sub(p, surface.point(u, v)));
        if f.abs() <= 1e-9 {
            return (d <= slack).then_some((p, h));
        }
        let w = along(n, plane.normal, -dot(n, plane.normal));
        let ww = dot(w, w);
        // Half the angle of a tangent contact: a step this long is a runaway.
        if ww < 0.25 * sin_tangent * sin_tangent {
            return None;
        }
        p = along(p, w, -f / ww);
        if norm(sub(p, x)) > reach {
            return None;
        }
    }
    None
}

/// The parameters of `points` along a curve through them: the lengths of the chords, from 0 to 1;
/// `None` when two points in a row are the same.
fn parameters(points: &[[f64; 3]]) -> Option<Vec<f64>> {
    let mut t = vec![0.0];
    for w in points.windows(2) {
        let last = t[t.len() - 1];
        t.push(last + norm(sub(w[1], w[0])));
    }
    let total = t[t.len() - 1];
    t.iter_mut().for_each(|x| *x /= total);
    (total > 0.0 && t.windows(2).all(|w| w[1] > w[0])).then_some(t)
}

/// The clamped cubic through `points` at the parameters `t` (increasing, from 0 to 1) with the average of
/// three parameters as every inner knot; `None` when the system cannot be solved. The collocation matrix is
/// square and banded; its normal equations are solved with the banded Cholesky factor of the fit, which is
/// accurate enough for a matrix this well conditioned (the origin is moved to the first point first).
fn through(points: &[[f64; 3]], t: &[f64]) -> Option<Curve> {
    let n = points.len();
    debug_assert!(n > DEGREE && t.len() == n);
    let mut knots = vec![0.0; DEGREE + 1];
    for j in 1..n - DEGREE {
        knots.push((t[j] + t[j + 1] + t[j + 2]) / 3.0);
    }
    knots.extend([1.0; DEGREE + 1]);
    let o = points[0];
    let mut matrix = Banded::new(n, DEGREE);
    let mut rhs = [vec![0.0; n], vec![0.0; n], vec![0.0; n]];
    for (q, &s) in points.iter().zip(t) {
        let (i, w) = basis_at(&knots, n, s);
        for a in 0..4 {
            for b in 0..=a {
                matrix.add(i + a, i + b, w[a] * w[b]);
            }
            for (k, column) in rhs.iter_mut().enumerate() {
                column[i + a] += w[a] * (q[k] - o[k]);
            }
        }
    }
    if !matrix.factor() {
        return None;
    }
    for column in &mut rhs {
        matrix.solve(column);
    }
    let points: Vec<[f64; 3]> = (0..n)
        .map(|i| [o[0] + rhs[0][i], o[1] + rhs[1][i], o[2] + rhs[2][i]])
        .collect();
    points
        .iter()
        .flatten()
        .all(|c| c.is_finite())
        .then_some(Curve { knots, points })
}

/// A point of the cut and the parameters of the surface under it.
#[derive(Clone, Copy)]
struct Sample {
    x: [f64; 3],
    uv: [f64; 2],
}

/// The curve where `plane` cuts `surface` along a run of chords, or why the chords stay: `run` are the vertices
/// of the run in order and `uv` their parameters on the surface (at least two of each). `tolerance` is the
/// largest distance of a chord from the surface that is left as a chord, and a tenth of it is how close the curve
/// is made to the surface between its points. The shape and the largest distance of the chords from the surface.
pub(crate) fn cut_run(
    surface: &BSplineSurface,
    plane: &Plane,
    run: &[[f64; 3]],
    uv: &[[f64; 2]],
    tolerance: f64,
) -> (EdgeShape, f64) {
    let chords = chord_distance(surface, run, uv);
    let kept = |why| (EdgeShape::Chords(why), chords);
    if chords <= tolerance {
        return kept(Kept::Close);
    }
    // The points of the chords, four at least.
    let edges = run.len() - 1;
    let split = 4usize.div_ceil(edges);
    let mut samples: Vec<Sample> = Vec::new();
    for e in 0..edges {
        for j in 0..split {
            let s = j as f64 / split as f64;
            samples.push(Sample {
                x: lerp(run[e], run[e + 1], s),
                uv: lerp2(uv[e], uv[e + 1], s),
            });
        }
    }
    samples.push(Sample {
        x: run[edges],
        uv: uv[edges],
    });
    // How near to tangent: the smallest angle at the points of the chords.
    let sine = samples
        .iter()
        .filter_map(|s| unit_normal(surface, s.uv[0], s.uv[1]))
        .map(|n| norm(cross(n, plane.normal)))
        .fold(f64::INFINITY, f64::min);
    let degrees = sine.min(1.0).asin().to_degrees();
    if degrees.is_nan() || degrees < TANGENT_DEGREES {
        return kept(Kept::Tangent(degrees));
    }
    // The points between the ends go along the plane onto the surface.
    let reach = 0.5
        * run
            .windows(2)
            .map(|w| norm(sub(w[1], w[0])))
            .fold(0.0, f64::max);
    let last = samples.len() - 1;
    for s in &mut samples[1..last] {
        let x = along(s.x, plane.normal, -plane.distance(s.x));
        match cut_point(surface, plane, x, s.uv, reach, tolerance) {
            Some((x, uv)) => *s = Sample { x, uv },
            None => return kept(Kept::NoCut),
        }
    }
    // A curve through them; where it is farther from the surface than it should be between two points, a point
    // of the cut is added there, and the curve is made again.
    let mut round = 0;
    let (curve, t) = loop {
        let points: Vec<[f64; 3]> = samples.iter().map(|s| s.x).collect();
        let Some(t) = parameters(&points) else {
            return kept(Kept::NoCut);
        };
        let Some(curve) = through(&points, &t) else {
            return kept(Kept::NoCut);
        };
        if round == ROUNDS || samples.len() >= MAX_POINTS {
            break (curve, t);
        }
        let mut more: Vec<(usize, Sample)> = Vec::new();
        for k in 0..samples.len() - 1 {
            let c = curve.point(0.5 * (t[k] + t[k + 1]));
            let h = lerp2(samples[k].uv, samples[k + 1].uv, 0.5);
            if surface.nearest_beyond(c, h[0], h[1], tolerance / 10.0) > tolerance / 10.0 {
                match cut_point(surface, plane, c, h, reach, tolerance) {
                    Some((x, uv)) => more.push((k + 1, Sample { x, uv })),
                    None => return kept(Kept::NoCut),
                }
            }
        }
        if more.is_empty() {
            break (curve, t);
        }
        for (shift, (at, sample)) in more.into_iter().enumerate() {
            samples.insert(at + shift, sample);
        }
        round += 1;
    };
    let (mut to_surface, mut to_plane): (f64, f64) = (0.0, 0.0);
    for k in 0..samples.len() - 1 {
        for j in 0..4 {
            let s = f64::from(j) / 4.0;
            let c = curve.point(t[k] + s * (t[k + 1] - t[k]));
            let h = lerp2(samples[k].uv, samples[k + 1].uv, s);
            to_surface = to_surface.max(surface.nearest_beyond(c, h[0], h[1], to_surface));
            to_plane = to_plane.max(plane.distance(c).abs());
        }
    }
    let end = samples[samples.len() - 1];
    to_surface = to_surface.max(surface.nearest_beyond(end.x, end.uv[0], end.uv[1], to_surface));
    to_plane = to_plane.max(plane.distance(end.x).abs());
    // The ends are the vertices: a curve that is not clearly better than the chords is not worth its points.
    if to_surface.max(to_plane) > 0.5 * chords {
        return kept(Kept::NoCut);
    }
    (
        EdgeShape::Curve {
            curve,
            to_surface,
            to_plane,
            degrees,
        },
        chords,
    )
}

/// The outline of a patch, run by run: every maximal chain of edges against the same flat face (or against
/// no plane) with what became of it. `uv` are the parameters of the vertices of the patch on `surface`.
pub(crate) fn outline_edges(
    patch: &LocalPatch,
    surface: &BSplineSurface,
    uv: &[[f64; 2]],
    across: Across,
    tolerance: f64,
) -> Vec<Edge> {
    let mut edges = Vec::new();
    for outline in &patch.outlines {
        let m = outline.len();
        let vertex = |i: usize| outline[i % m];
        let faces: Vec<Option<(usize, Plane)>> = (0..m)
            .map(|i| {
                across(
                    patch.vertex_ids[vertex(i) as usize],
                    patch.vertex_ids[vertex(i + 1) as usize],
                )
            })
            .collect();
        let face = |i: usize| faces[i % m].map(|(f, _)| f);
        // A run starts where the face changes (an outline against one face only is one closed run).
        let start = (0..m).find(|&i| face(i) != face(i + m - 1)).unwrap_or(0);
        let mut done = 0;
        while done < m {
            let first = start + done;
            let mut len = 1;
            while done + len < m && face(first + len) == face(first) {
                len += 1;
            }
            let vertices: Vec<u32> = (first..=first + len).map(vertex).collect();
            let points: Vec<[f64; 3]> = vertices
                .iter()
                .map(|&v| patch.positions[v as usize])
                .collect();
            let hints: Vec<[f64; 2]> = vertices.iter().map(|&v| uv[v as usize]).collect();
            let (shape, chords) = match faces[first % m] {
                Some((_, plane)) => cut_run(surface, &plane, &points, &hints, tolerance),
                None => (
                    EdgeShape::Chords(Kept::NoPlane),
                    chord_distance(surface, &points, &hints),
                ),
            };
            edges.push(Edge {
                vertices,
                face: face(first),
                shape,
                chords,
            });
            done += len;
        }
    }
    edges
}

/// What the outline of a patch comes to when the flat faces across it cut the surface (counts are of mesh
/// edges).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BoundaryStudy {
    /// Edges of the outline.
    pub edges: usize,
    /// Edges that are on a curve now.
    pub cut: usize,
    /// Edges against a flat face whose chords are within the tolerance of the surface already.
    pub close: usize,
    /// Edges against a flat face that the surface meets at less than [`TANGENT_DEGREES`].
    pub tangent: usize,
    /// Edges against a flat face where the cut was not found.
    pub failed: usize,
    /// Edges against anything else: another patch, a curved face, loose triangles.
    pub other: usize,
    /// Control points of the curves.
    pub curve_points: usize,
    /// Today: the largest distance from the surface of a chord of the outline that lies against a flat face.
    pub chords_max: f64,
    /// After: the largest distance of an edge against a flat face from the surface (a curve also from the
    /// plane; a chord that stays counts its distance from the surface).
    pub after_max: f64,
    /// The largest distance of a curve from the surface or from the plane.
    pub cut_max: f64,
    /// The largest distance from the surface of a chord against a flat face that stays.
    pub kept_max: f64,
    /// The largest distance from the surface of an edge against anything else (a chord that stays).
    pub other_max: f64,
}

impl BoundaryStudy {
    /// The sums over the runs of an outline.
    pub(crate) fn of(edges: &[Edge]) -> BoundaryStudy {
        let mut s = BoundaryStudy::default();
        for e in edges {
            let n = e.vertices.len() - 1;
            s.edges += n;
            match &e.shape {
                EdgeShape::Curve {
                    curve,
                    to_surface,
                    to_plane,
                    ..
                } => {
                    let worst = to_surface.max(*to_plane);
                    s.cut += n;
                    s.curve_points += curve.points.len();
                    s.cut_max = s.cut_max.max(worst);
                    s.after_max = s.after_max.max(worst);
                    s.chords_max = s.chords_max.max(e.chords);
                }
                EdgeShape::Chords(Kept::NoPlane) => {
                    s.other += n;
                    s.other_max = s.other_max.max(e.chords);
                }
                EdgeShape::Chords(why) => {
                    match why {
                        Kept::Close => s.close += n,
                        Kept::Tangent(_) => s.tangent += n,
                        _ => s.failed += n,
                    }
                    s.kept_max = s.kept_max.max(e.chords);
                    s.after_max = s.after_max.max(e.chords);
                    s.chords_max = s.chords_max.max(e.chords);
                }
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nurbs::fit::{Data, fit_knots};
    use crate::nurbs::study::{StudyOptions, fit_local};
    use crate::nurbs::surface::clamped_uniform;
    use crate::nurbs::testing::{bump, plate_top};

    /// The graph of `g` over `[0, 4] x [0, 4]` as a bicubic surface, exactly: `g` is a polynomial of degree at
    /// most three in each variable, so the least-squares fit to its values on a grid reproduces it.
    fn graph(g: impl Fn(f64, f64) -> f64) -> BSplineSurface {
        let (mut uv, mut xyz) = (Vec::new(), Vec::new());
        for i in 0..=11 {
            for j in 0..=11 {
                let (u, v) = (f64::from(i) / 11.0, f64::from(j) / 11.0);
                uv.push([u, v]);
                xyz.push([4.0 * u, 4.0 * v, g(4.0 * u, 4.0 * v)]);
            }
        }
        let data = Data {
            uv: &uv,
            xyz: &xyz,
            weight: None,
        };
        let knots = clamped_uniform(6, 0.0, 1.0);
        fit_knots(&data, &knots, &knots, 0.0).expect("solvable")
    }

    /// A surface with some curvature in both directions.
    fn bowl(x: f64, y: f64) -> f64 {
        0.12 * x * x - 0.04 * y * y * y + 0.05 * x * y
    }

    fn on_surface(x: f64, y: f64) -> ([f64; 3], [f64; 2]) {
        ([x, y, bowl(x, y)], [x / 4.0, y / 4.0])
    }

    /// The run of the points of the surface over `ys` on the plane `x = x0`.
    fn wall_run(x0: f64, ys: &[f64]) -> (Vec<[f64; 3]>, Vec<[f64; 2]>) {
        ys.iter().map(|&y| on_surface(x0, y)).unzip()
    }

    fn curved(shape: &EdgeShape) -> (&Curve, f64, f64, f64) {
        match shape {
            EdgeShape::Curve {
                curve,
                to_surface,
                to_plane,
                degrees,
            } => (curve, *to_surface, *to_plane, *degrees),
            other => panic!("not cut: {other:?}"),
        }
    }

    #[test]
    fn a_plane_across_the_surface_makes_a_curve_that_is_on_both() {
        let surface = graph(bowl);
        let plane = Plane {
            point: [2.1, 0.0, 0.0],
            normal: [1.0, 0.0, 0.0],
        };
        let (run, uv) = wall_run(2.1, &[0.4, 1.4, 2.4, 3.4]);
        let (shape, chords) = cut_run(&surface, &plane, &run, &uv, 1e-3);
        // The chords leave the surface by the sag of the facets: more than the tolerance.
        assert!(chords > 4e-3, "{chords}");
        let (curve, to_surface, to_plane, degrees) = curved(&shape);
        assert!(degrees > 30.0, "{degrees}");
        assert!(
            to_surface < 1e-4 && to_plane < 1e-9,
            "{to_surface} {to_plane}"
        );
        // Independently of the surface type: a point is on the graph when z = bowl(x, y); on the plane
        // when x = 2.1.
        for k in 0..=200 {
            let p = curve.point(f64::from(k) / 200.0);
            assert!((p[0] - 2.1).abs() < 1e-9, "{p:?}");
            assert!((p[2] - bowl(p[0], p[1])).abs() < 2e-4, "{p:?}");
        }
        // The ends are the vertices of the run, and the curve is cubic with clamped ends.
        for (end, vertex) in [(0.0, run[0]), (1.0, run[3])] {
            let p = curve.point(end);
            assert!(
                (0..3).all(|k| (p[k] - vertex[k]).abs() < 1e-8),
                "{p:?} {vertex:?}"
            );
        }
        assert_eq!(curve.knots.len(), curve.points.len() + 4);
        assert!(curve.points.len() >= 5);
    }

    #[test]
    fn a_tilted_plane_is_cut_the_same_way() {
        let surface = graph(bowl);
        // The plane x + 0.25 y + 0.1 z = c, by its point nearest to the origin.
        let (n, c) = ([1.0, 0.25, 0.1], 2.6);
        let normal = n.map(|k| k / norm(n));
        let plane = Plane {
            point: normal.map(|k| k * c / norm(n)),
            normal,
        };
        // The vertices: the points of the surface on the plane for a few values of y (x by bisection).
        let (run, uv): (Vec<_>, Vec<_>) = [0.3, 1.3, 2.3, 3.3]
            .iter()
            .map(|&y| {
                let h = |x: f64| x + 0.25 * y + 0.1 * bowl(x, y) - c;
                let (mut low, mut high) = (0.0, 4.0);
                for _ in 0..80 {
                    let mid = 0.5 * (low + high);
                    if h(mid) < 0.0 {
                        low = mid;
                    } else {
                        high = mid;
                    }
                }
                on_surface(0.5 * (low + high), y)
            })
            .unzip();
        assert!(run.iter().all(|&p| plane.distance(p).abs() < 1e-9));
        let (shape, chords) = cut_run(&surface, &plane, &run, &uv, 1e-3);
        assert!(chords > 4e-3, "{chords}");
        let (curve, to_surface, to_plane, _) = curved(&shape);
        assert!(
            to_surface < 1e-4 && to_plane < 1e-9,
            "{to_surface} {to_plane}"
        );
        for k in 0..=100 {
            let p = curve.point(f64::from(k) / 100.0);
            assert!(plane.distance(p).abs() < 1e-9);
            assert!((p[2] - bowl(p[0], p[1])).abs() < 2e-4, "{p:?}");
        }
    }

    #[test]
    fn a_surface_nearly_tangent_to_the_plane_keeps_the_chords() {
        // z = 0.03 (x - 2) + 0.04 (y - 1)(y - 2)(y - 3): it passes through (2, 1..3, 0) and leans by 1.7
        // degrees to the plane z = 0 where it is flattest.
        let g = |x: f64, y: f64| 0.03 * (x - 2.0) + 0.04 * (y - 1.0) * (y - 2.0) * (y - 3.0);
        let surface = graph(g);
        let plane = Plane {
            point: [0.0; 3],
            normal: [0.0, 0.0, 1.0],
        };
        let run: Vec<[f64; 3]> = [1.0, 2.0, 3.0].iter().map(|&y| [2.0, y, 0.0]).collect();
        let uv: Vec<[f64; 2]> = [1.0, 2.0, 3.0].iter().map(|&y| [0.5, y / 4.0]).collect();
        let (shape, chords) = cut_run(&surface, &plane, &run, &uv, 1e-3);
        assert!(chords > 5e-3, "{chords}");
        match shape {
            EdgeShape::Chords(Kept::Tangent(degrees)) => {
                assert!((1.0..TANGENT_DEGREES).contains(&degrees), "{degrees}");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn chords_that_are_within_the_tolerance_stay() {
        let surface = graph(bowl);
        let plane = Plane {
            point: [2.1, 0.0, 0.0],
            normal: [1.0, 0.0, 0.0],
        };
        // Vertices a tenth apart: the sag is 1e-4.
        let ys: Vec<f64> = (0..8).map(|k| 1.0 + 0.1 * f64::from(k)).collect();
        let (run, uv) = wall_run(2.1, &ys);
        let (shape, chords) = cut_run(&surface, &plane, &run, &uv, 1e-3);
        assert!(chords < 1e-3, "{chords}");
        assert_eq!(shape, EdgeShape::Chords(Kept::Close));
    }

    #[test]
    fn a_cut_that_cannot_be_found_near_the_chords_keeps_them() {
        let surface = graph(bowl);
        let plane = Plane {
            point: [2.1, 0.0, 0.0],
            normal: [1.0, 0.0, 0.0],
        };
        // The vertices are 0.7 above the surface, farther than half an edge: no cut within reach.
        let (mut run, uv) = wall_run(2.1, &[0.4, 1.4, 2.4, 3.4]);
        for p in &mut run {
            p[2] += 0.7;
        }
        let (shape, chords) = cut_run(&surface, &plane, &run, &uv, 1e-3);
        assert!(chords > 0.5, "{chords}");
        assert_eq!(shape, EdgeShape::Chords(Kept::NoCut));
    }

    #[test]
    fn a_curve_that_is_no_better_than_the_chords_is_not_made() {
        // A flat surface and vertices 4e-3 above it: the points between the ends go down onto the surface, but
        // the ends stay where they are, so the curve is as far off as the chords.
        let surface = graph(|_, _| 0.0);
        let plane = Plane {
            point: [2.1, 0.0, 0.0],
            normal: [1.0, 0.0, 0.0],
        };
        let uv: Vec<[f64; 2]> = [0.4, 1.4, 2.4, 3.4]
            .iter()
            .map(|&y| [2.1 / 4.0, y / 4.0])
            .collect();
        let run: Vec<[f64; 3]> = [0.4, 1.4, 2.4, 3.4]
            .iter()
            .map(|&y| [2.1, y, 4e-3])
            .collect();
        let (shape, chords) = cut_run(&surface, &plane, &run, &uv, 1e-3);
        assert!((chords - 4e-3).abs() < 1e-9, "{chords}");
        assert_eq!(shape, EdgeShape::Chords(Kept::NoCut));
    }

    #[test]
    fn the_same_run_gives_the_same_curve_to_the_last_bit() {
        let surface = graph(bowl);
        let plane = Plane {
            point: [2.1, 0.0, 0.0],
            normal: [1.0, 0.0, 0.0],
        };
        let (run, uv) = wall_run(2.1, &[0.4, 1.9, 3.4]);
        let a = cut_run(&surface, &plane, &run, &uv, 1e-3);
        let b = cut_run(&surface, &plane, &run, &uv, 1e-3);
        assert_eq!(a, b);
        // Two edges only: the run is given points between the vertices to make a cubic.
        let (curve, ..) = curved(&a.0);
        assert!(curve.points.len() >= 5);
    }

    #[test]
    fn an_interpolating_cubic_passes_through_its_points() {
        let points: Vec<[f64; 3]> = (0..9)
            .map(|k| {
                let x = f64::from(k) * 0.37;
                [x, (1.3 * x).sin(), 0.2 * x * x]
            })
            .collect();
        let t = parameters(&points).expect("parameters");
        let curve = through(&points, &t).expect("a curve");
        for (p, &s) in points.iter().zip(&t) {
            let c = curve.point(s);
            assert!((0..3).all(|k| (c[k] - p[k]).abs() < 1e-9), "{c:?} {p:?}");
        }
        // Two points that are the same make no parameters.
        assert!(parameters(&[[0.0; 3], [0.0; 3], [1.0, 0.0, 0.0]]).is_none());
    }

    #[test]
    fn the_rim_of_a_plate_follows_the_true_surface_where_the_chords_do_not() {
        // The top of the plate meets the wall y = 0 along the vertices (i, 0) of the grid, and the true rim is
        // the curve (x, 0, bump(x, 0)).
        let (mesh, count) = plate_top(36, 27);
        let patch = LocalPatch::new(&mesh, &(0..count as u32).collect::<Vec<_>>());
        let fit = fit_local(&patch, &StudyOptions::default()).expect("fits");
        let ids: Vec<usize> = (0..=36).map(|i| i * 28).collect();
        let run: Vec<[f64; 3]> = ids.iter().map(|&i| patch.positions[i]).collect();
        let uv: Vec<[f64; 2]> = ids.iter().map(|&i| fit.uv[i]).collect();
        let plane = Plane {
            point: [0.0; 3],
            normal: [0.0, 1.0, 0.0],
        };
        let (shape, chords) = cut_run(&fit.surface, &plane, &run, &uv, 1e-3);
        let (curve, to_surface, to_plane, degrees) = curved(&shape);
        let off = |p: [f64; 3]| (p[2] - bump(p[0], p[1], 40.0, 30.0)).abs();
        let chord_off = run
            .windows(2)
            .flat_map(|w| (0..8).map(move |k| lerp(w[0], w[1], f64::from(k) / 8.0)))
            .map(off)
            .fold(0.0, f64::max);
        let curve_off = (0..=1000)
            .map(|k| off(curve.point(f64::from(k) / 1000.0)))
            .fold(0.0, f64::max);
        // The chords are off the true surface by the sag of the facets; the curve by the error of the fit.
        assert!(
            chord_off > 3e-3 && (chords - chord_off).abs() < 1e-3,
            "{chords} {chord_off}"
        );
        assert!(
            curve_off < 1e-3 && 5.0 * curve_off < chord_off,
            "{curve_off}"
        );
        assert!(
            to_surface < 2e-4 && to_plane < 1e-9,
            "{to_surface} {to_plane}"
        );
        assert!(degrees > 80.0 && curve.points.len() >= 37, "{degrees}");
    }
}
