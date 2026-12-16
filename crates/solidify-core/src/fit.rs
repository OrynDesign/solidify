// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Surfaces found by fitting: the cylinders, cones, spheres and tori that no circle leads to.
//!
//! [`crate::bands`] marches from a circle that is known (the edge of a flat face, the end of a
//! cylinder) and finds a surface of revolution about the axis of that circle. A fillet that
//! runs round a tilted hole, a chamfer whose circle is cut by another surface, the rim of a
//! part that is not square to anything has no such circle, and stays a sheet of loose
//! triangles. This module looks at what is left in another way: the corners of a mesh made
//! by a CAD system lie on the true surface, so a few dozen facets of a fillet are enough to
//! tell what it is.
//!
//! * **Seeds.** A neighbourhood of the loose triangles and of the small flat regions (the
//!   two-triangle quads of a tessellated fillet) is fitted, by least squares on the *distances
//!   of its corners*, with a cylinder, a sphere, a cone and a torus in turn; the first that
//!   fits, in that order (the fewest numbers first), is a seed. A flat region of more than a few
//!   triangles is a flat face and is never taken.
//! * **Growth.** The surface takes the neighbouring units whose corners are on it and whose
//!   facets face the way it does, and is fitted again when it has grown by half.
//! * **What is judged where.** The vertices inside a face are put on its surface by the
//!   tessellator; those on an edge are put on the exporter's own approximation of the curve the
//!   two surfaces make, and are off both by more (a part with thin fillets: 1e-3 on a fillet of 0.3 mm). So
//!   the corners that are on the boundary of the group may be off by the limit of the boundary
//!   ([`crate::chords::boundary_limit`]), the ones inside it by the tolerance of the model.
//! * **Plausible only.** A thin strip of a wall is fitted by a torus of any radius, and a patch
//!   that is flat within the limit by anything. A surface is kept only if it could be one a
//!   designer drew: a radius of at least a twentieth of a millimetre, a fillet that turns by
//!   a few degrees at least, a patch that a plane does not fit.
//!
//! Every surface found stands alone: it has no rings and no sides (a ring is a circle about its
//! axis, which is what this finds the surface without), and `brep` ends it against whatever lies
//! across, along the exact curve where it knows one and along chords where it does not (see
//! [`crate::chords`]). A surface that goes all the way round its axis is left to the march, which
//! has its circles to give it exact edges.

use std::collections::VecDeque;
use std::sync::atomic::Ordering;

/// Whether the surfaces are looked for by fitting unless the options say otherwise.
pub(crate) const BY_DEFAULT: bool = true;

use crate::bands::Units;
use crate::chords::THIN_DEVIATIONS;
use crate::curved::{Cone, Curved, Sphere, Torus};
use crate::cylinder::{
    Context, Cylinder, Found, axis_of, design, fit_circle, frame_of, start_direction,
};
use crate::planar::{FREE, Regions, smallest_eigenvector};
use crate::validate::{cross, dot, norm, sub};

/// The most triangles a planar region may have and still be taken for a facet of a curved
/// surface (a quad, a few of them where a fan meets): bigger ones are flat faces.
pub(crate) const MAX_FACET_TRIANGLES: usize = 6;
/// Neighbourhoods tried round a seed, in triangles: a middle one first (a fillet strip is
/// narrow and long: a few dozen facets are all on it), a smaller one when it is across the end
/// of the surface. A unit is a seed if it turns from a neighbour at all: how much a neighbourhood
/// bends is for [`flat`] to say, by the tolerance of the model, because the angle between two
/// facets goes with the mesh (ten times finer, a tenth at each facet) and no angle sees a fillet
/// in both.
const SEED_SIZES: [usize; 2] = [24, 12];
/// A middle neighbourhood that is flat as far as the tolerance can tell, or that only a surface too short to turn
/// by [`MIN_TURN`] fits, is made this many times as big, up to [`MAX_SEED_SIZE`] triangles: a surface that curves so
/// little that a few dozen facets cannot tell what it is (a finer mesh of the same fillet has smaller facets, not
/// flatter ones) needs more of them, and the extent that tells is the same whatever the mesh.
const SEED_GROWTH: usize = 4;
/// ...and the most triangles of it (three times [`SEED_GROWTH`] over the middle one).
const MAX_SEED_SIZE: usize = 24 * SEED_GROWTH * SEED_GROWTH * SEED_GROWTH;
/// The first guess of a fit is dropped when its median distance from the corners is more than
/// this share of the size of the patch.
const PRESCREEN: f64 = 0.15;
/// A sphere or a torus is dropped as soon as it is fitted when the median corner of its patch is more than this many
/// limits off it, and the robust fits that follow are not made. A fit is kept when [`MIN_SHARE`] of the corners end
/// within one limit, and those fits (they leave out what is three medians off) bring a median down by a factor of five
/// at the most: 99.9% of the fits that took a neighbourhood in the reference CAD parts had it within five limits at first. The
/// neighbourhoods that no family takes are most of the work of a search, and the sphere and the torus are the last two
/// families that each of them pays for.
const FIRST_MEDIAN_LIMITS: f64 = 5.0;
/// The same for a cylinder, farther: a cylinder of a coarse mesh that the robust fits took had its median 5.4 limits off at
/// first, and in the small neighbourhood (taken across the end of a surface, with corners of the next one that pull the
/// first fit off for ten limits and more) a cylinder is not judged at all by its first fit. A cone is never judged so: its
/// first fit is the rough one that [`polish_cone`] finishes, and judged with the others the search went on to cones so small
/// that the faces round them failed the fidelity check of a reference model.
const FIRST_MEDIAN_LIMITS_CYLINDER: f64 = 8.0;
/// A surface must take at least this many triangles to be one.
pub(crate) const MIN_TRIANGLES: usize = 8;
/// A facet lies inside its surface by at most this fraction of the radius (the sag of a facet
/// that spans about sixty degrees; `bands.rs` takes a fourth for its cylinders). The volume of a
/// face is that of the true surface and not that of its facets: three tori of 24 facets each and
/// four cylinders of a part with slots put its volume and area 4.2e-3 off the STL's at a fourth of
/// the radius, and 2e-4 and 1e-4 at a twentieth (OpenCASCADE, `verify_step.py`: the limit is 1e-3).
const MAX_SAG: f64 = 0.05;
/// A seed surface has at least this share of the corners of its neighbourhood within the limit.
const MIN_SHARE: f64 = 0.6;
/// Facets of a neighbourhood do not cross a crease sharper than this (cosine of the angle): 37.5 degrees, half way
/// between the 30 that neighbouring facets of one round surface turn by at most (`MAX_FACET_COS`) and the 45 of a
/// chamfer, so that the edge of a chamfer is a crease whichever way the facets on its two sides lean (at 45 degrees
/// it was one or not by the noise, and a neighbourhood that crosses it is no surface for any family).
const CREASE: f64 = 0.793_353_340_291_235_2;
/// The normal of a facet is within this angle of the normal of the surface where it is (cosine):
/// a facet that spans a good part of a small fillet leans by half of what it turns.
const FACING: f64 = 0.94;
/// The smallest radius of anything, as a multiple of the boundary limit of the model
/// ([`crate::precision::boundary_limit`]: a share of its diagonal, so the radius follows the size of the part and
/// not a unit). Fifty of them is the twentieth of a millimetre that a designer draws, at the 33 mm of the
/// small part with tori where the limit is a thousandth; a radius of fewer limits is a ring of chords that the limit
/// cannot tell from the facets of a plane.
const MIN_RADIUS_LIMITS: f64 = 50.0;
/// Up to this many steps of the least squares fit.
const STEPS: usize = 14;
/// Steps of the fit at each scale of the cost, on the way down to the final one, and the factor
/// the scale comes down by.
const SCALE_STEPS: usize = 5;
const SCALE_FACTOR: f64 = 3.0;
/// The same for the fit of a neighbourhood that is no surface for the most part (nine in ten are not):
/// a rougher fit that costs a third, and is made again as it is above when something is found.
const QUICK_STEPS: usize = 8;
const QUICK_SCALE_STEPS: usize = 3;
const QUICK_SCALE_FACTOR: f64 = 6.0;
/// A seed is looked for first as far from the edge of the smooth stuff it is in as this many units
/// (a flat face, a crease, what is taken): a neighbourhood round it is all one surface.
const DEPTH: u32 = 4;
/// A surface is fitted again when it has grown by this factor since the last time.
const REFIT_GROWTH: f64 = 1.6;
/// The corners inside a face are within this many tolerances of it.
const INTERIOR: f64 = 3.0;
/// A group that fails the checks of its corners is cut and tried once more (see [`tighten`]) when no more than this
/// share of the corners inside it is off its surface, and when the cut takes no more than this share of its units: a
/// fringe of facets that `grow` took in beside a neighbour that is tangent to the surface is a ring round a group of
/// dozens of facets or more, a tenth of it at most, and a group that has to lose more is a mixture of surfaces.
const MAX_FRINGE: f64 = 0.1;
/// The corners inside the group alone are fitted again when there are this many of them for each number of the
/// surface (the numbers of a cone are not told apart by fewer: its apex goes where the border of the group
/// is not, and a fit that is exact inside is millimetres off the border).
const FIT_CORNERS_PER_NUMBER: usize = 4;
/// The steps of the least squares fit of [`tighten`], and the times it goes on from where it stopped (a fit with
/// a nearly flat valley stops once a step gains little, and the next step starts with a longer one).
const POLISH_STEPS: usize = 200;
const POLISH_ROUNDS: usize = 4;
/// The median corner of a face is within this many tolerances of its surface. The corners that an
/// exporter puts off it, on the edge it shares with another surface, are a few tolerances off (part A 1.5 to
/// 4, part B 1.7 to 3) and are a minority of a face. A strip one facet wide has nothing but corners on
/// its edges and none inside to judge, so the limit of the boundary alone lets it be a piece of anything
/// smooth: a row of the facets of a sphere is a cone to within a thousandth of a millimetre, a hundred
/// tolerances. The fits of the reference models have a median of 5.4 tolerances at most, those of the rows
/// of a sphere 24 at least.
const TYPICAL: f64 = 3.0 * INTERIOR;
/// A fillet turns by at least this angle about its axis, and a profile arc spans at least this
/// much: a surface that bends by less is a plane that the noise has bent.
const MIN_TURN: f64 = 0.15;
/// A cylinder or a cone that turns by less than [`MIN_TURN`] is a surface only if no plane within this many limits fits
/// it: corners that a plane is off by two orders of magnitude over the noise are not a plane that the noise has bent (a
/// fillet of radius 612 over 64 mm is off its plane by 750 limits; the specks of bigger fillets, 14 to 69).
const GENTLE_SAG_LIMITS: f64 = 100.0;
/// The most that a fitted surface may go round its axis, as a share of a turn: all the way round its edges would be circles,
/// which the march finds with the exact numbers a circle gives. A cylinder may go all the way round, the wall of a hole or a pin
/// that the march did not find; this still limits what [`merge_fragments`] joins.
const MAX_TURN: f64 = std::f64::consts::TAU * 0.92;
/// Two neighbouring flat facets of a round surface turn by at most thirty degrees (a cosine).
const MAX_FACET_COS: f64 = 0.866_025_403_784_438_6;

/// The most that the fits of one search may cost, in distance evaluations (counted and not timed, so
/// that the same input is searched as far on every run): about four seconds. It is the only limit of
/// the search, whatever the number of triangles: a part is searched seed after seed, the likeliest
/// first, until the work is spent, the seeds are, or [`STALL_WORK`] goes by with no face found; the
/// same part meshed finer is neither refused nor given less to look at than it needs (the work of a
/// search goes with the surfaces near what is not recognised: a mesh of 3.4 times the triangles asked
/// for twice the work, not 3.4 times).
const MAX_WORK: u64 = 30_000_000;
/// A search that has found nothing for this much work stops, keeping what it found. A seed that fails
/// costs some thirty thousand evaluations, so this is about three hundred of them; a search that goes on
/// finding (a hull of a hundred thousand triangles that gives eleven hundred faces) has gone at most a
/// third of it between two finds.
const STALL_WORK: u64 = 10_000_000;
/// What the fits of the strips of tube may cost in a search ([`crate::strip_tori`]), in distance evaluations: a tenth of
/// [`MAX_WORK`]. They are a few faces in a part (the fillets along short arcs), and the fits of the strips that are
/// none are what they cost; they are counted apart so that the search for the families goes as far as it did without them.
const MAX_STRIP_WORK: u64 = MAX_WORK / 10;
/// A search that is out of work before it has been through this share of its seeds (the units that a surface
/// took or that a failed look shut out of the seeds, not how far along the order it got) is dropped as a
/// whole: what it found is a sample of the surfaces, the likeliest ones, and a mesh a little finer
/// would be cut at another place and give another sample (a hull of a hundred thousand triangles, which
/// needs ten times the work, gave fragments of canal fillets and a shape that OpenCASCADE refused).
///
/// A search that has spent half its work and has been through less than half of this share is on course to be
/// dropped, and is `sparse`: for the rest of its work it makes one look per seed, the first neighbourhood, and
/// shuts all of it out when it fails, so that what is left of the work buys the ground that decides whether
/// the search is kept (a seed looked at twice, in both sizes and by the rescue of the cone, shuts out only the
/// twelve triangles of the second look, and the next seed over looks at nearly the same triangles again). The price is
/// the surfaces that only the second look takes (twelve units are inside one surface where twenty-four are not): they are
/// not found in the second half of the work. Not so where the faces are counted by patches (`--nurbs`: see `seed_round`).
const MIN_SEEDS_TRIED: f64 = 0.5;
/// A search that is out of work while it is `sparse` (on course to be dropped at half of its work, so that the second half
/// made one look per seed) and has nevertheless been through [`MIN_SEEDS_TRIED`] of its seeds is given `EXTENSION` times its
/// work, once, and goes on as it was: the seeds that it did not reach are what that work is for (the six such files of the
/// reference parts are through all of them in at most twice the work). The file that comes of it is kept only where it is clearly
/// better than the one without (`Solid::brep_all`). A search that was dropped is not given more: nothing tells the
/// part with thin fillets (through 0.31 of its seeds, 3.6 times the instructions for 26% fewer faces) from the fine parts that would gain.
/// Never in `--nurbs`, which is not `sparse`.
const EXTENSION: u64 = 4;
/// The extra work goes on only if the part of it that is judged, its first quarter or all of it where the round runs out of
/// seeds before that, takes into surfaces at least this share of the triangles per unit of work that the work before it took:
/// the seeds are ordered by how much the surface turns there, so what the extension finds is what the search ranks last, and
/// where that is already a fraction of what the search found its yield has run out. Of the seven files that were given the
/// work four did not pay and took 0.00 to 0.47 of it, two did not pay either (they are sent back for what they declare) and
/// took 1.45 and 1.84, and the one that pays took 4.09. What was found since the cut is then given back, and the search is
/// what it was there.
const EXTENSION_YIELD: f64 = 0.75;

/// The slices that the extra work is made of: the first is judged by [`EXTENSION_YIELD`].
const EXTENSION_SLICES: u64 = 4;

/// The search as it was where the extra work began: what it is given back to if that does not pay.
struct Extension {
    work: u64,
    absorbed: usize,
    found: usize,
    done: Vec<bool>,
    taken: Vec<bool>,
    budget: u64,
    /// The work at which the first slice is over.
    next: u64,
}

impl Extension {
    /// Did the first slice, over at `work` with `absorbed` triangles in surfaces, take less than [`EXTENSION_YIELD`] of what
    /// the work before the extension took per unit of work?
    fn dried_up(&self, work: u64, absorbed: usize) -> bool {
        let rate = |triangles: usize, work: u64| triangles as f64 / work as f64;
        rate(absorbed - self.absorbed, work - self.work)
            < EXTENSION_YIELD * rate(self.absorbed, self.work)
    }
}

/// The kinds of surface that are fitted, in the order they are tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Cylinder,
    Sphere,
    Cone,
    Torus,
}

const FAMILIES: [Family; 4] = [
    Family::Cylinder,
    Family::Sphere,
    Family::Cone,
    Family::Torus,
];

/// How many numbers describe a surface at most.
const MAX_PARAMETERS: usize = 8;
/// A surface is fitted to at most this many corners of a patch, drawn evenly from it: 512 for each of
/// the eight numbers, which is more than least squares needs, and what a fine mesh adds to a big face
/// tells it nothing more (a torus of fifty thousand triangles took thirty million evaluations to be fitted
/// again as it grew, the whole work of a search, where the same torus meshed ten times coarser took a
/// hundredth). Every corner of the patch is still judged against the result, which costs one pass. Half
/// of this was not enough for the noise of a real mesh: a torus of four and a half thousand triangles was
/// not found, and the faces that came of it were six thousand and not four.
const MAX_FIT_POINTS: usize = 4_096;

/// A surface as the numbers the fit moves.
///
/// * cylinder: the axis (3, any length), a point on it (3), the radius;
/// * sphere: the centre (3), the radius;
/// * cone: the axis (3), the apex (3), the half angle;
/// * torus: the axis (3), the centre (3), the major and the minor radius.
#[derive(Debug, Clone, Copy)]
struct Surface {
    family: Family,
    p: [f64; MAX_PARAMETERS],
}

/// A [`Surface`] with what the distance of a point from it needs that does not depend on the point (its axis, and
/// the sine and cosine of the half angle of a cone), taken once for all the points that are measured against it.
struct Ruler {
    family: Family,
    p: [f64; MAX_PARAMETERS],
    axis: [f64; 3],
    sin_cos: (f64, f64),
}

impl Ruler {
    /// [`Surface::distance`].
    fn distance(&self, x: [f64; 3]) -> f64 {
        let (p, a) = (&self.p, self.axis);
        match self.family {
            Family::Sphere => norm(sub(x, [p[0], p[1], p[2]])) - p[3],
            Family::Cylinder => {
                let d = sub(x, [p[3], p[4], p[5]]);
                let h = dot(d, a);
                norm([d[0] - h * a[0], d[1] - h * a[1], d[2] - h * a[2]]) - p[6]
            }
            Family::Cone => {
                let d = sub(x, [p[3], p[4], p[5]]);
                let h = dot(d, a);
                let rho = norm([d[0] - h * a[0], d[1] - h * a[1], d[2] - h * a[2]]);
                let (s, c) = self.sin_cos;
                rho * c - h * s
            }
            Family::Torus => {
                let d = sub(x, [p[3], p[4], p[5]]);
                let h = dot(d, a);
                let rho = norm([d[0] - h * a[0], d[1] - h * a[1], d[2] - h * a[2]]);
                // Not `hypot`: libm's is a hundred instructions where a square root is one, and a fifth of what a search spends
                // went to it; the sizes here are nowhere near the overflow that `hypot` is for.
                let e = rho - p[6];
                (e * e + h * h).sqrt() - p[7]
            }
        }
    }
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let length = norm(v);
    if length > 0.0 {
        v.map(|x| x / length)
    } else {
        [0.0, 0.0, 1.0]
    }
}

impl Surface {
    fn parameters(&self) -> usize {
        match self.family {
            Family::Cylinder | Family::Cone => 7,
            Family::Sphere => 4,
            Family::Torus => 8,
        }
    }

    fn axis(&self) -> [f64; 3] {
        unit([self.p[0], self.p[1], self.p[2]])
    }

    /// What the distance of a point from the surface needs of it that does not depend on the point.
    fn ruler(&self) -> Ruler {
        Ruler {
            family: self.family,
            p: self.p,
            axis: if self.family == Family::Sphere {
                [0.0; 3]
            } else {
                self.axis()
            },
            sin_cos: if self.family == Family::Cone {
                self.p[6].sin_cos()
            } else {
                (0.0, 0.0)
            },
        }
    }

    /// Signed distance of `x` from the surface, positive on the side the normal points to.
    fn distance(&self, x: [f64; 3]) -> f64 {
        self.ruler().distance(x)
    }

    /// The unit normal of the surface near `x` (the way [`Surface::distance`] grows), by
    /// differences.
    fn normal(&self, x: [f64; 3]) -> [f64; 3] {
        let eps = 1e-6 * (1.0 + norm(x));
        let g: [f64; 3] = std::array::from_fn(|i| {
            let (mut up, mut down) = (x, x);
            up[i] += eps;
            down[i] -= eps;
            self.distance(up) - self.distance(down)
        });
        unit(g)
    }
}

/// Solves `a x = b` for the first `n` unknowns by Gaussian elimination with pivoting.
fn solve(
    n: usize,
    mut a: [[f64; MAX_PARAMETERS]; MAX_PARAMETERS],
    mut b: [f64; MAX_PARAMETERS],
) -> Option<[f64; MAX_PARAMETERS]> {
    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-300 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        let row = a[col];
        for r in col + 1..n {
            let f = a[r][col] / row[col];
            for k in col..n {
                a[r][k] -= f * row[k];
            }
            b[r] -= f * b[col];
        }
    }
    let mut x = [0.0; MAX_PARAMETERS];
    for r in (0..n).rev() {
        let sum: f64 = (r + 1..n).map(|k| a[r][k] * x[k]).sum();
        x[r] = (b[r] - sum) / a[r][r];
    }
    Some(x)
}

/// What the distances of `points` from `surface` cost: `scale^2 ln(1 + (d / scale)^2)` for each, which
/// is the square of the distance while it is small and grows slowly once it is beyond `scale`. A
/// corner that belongs to the next surface (a neighbourhood is never all one) is far from this
/// one, and counts for little instead of pulling the fit off it.
fn cost(surface: &Surface, points: &[[f64; 3]], scale: f64) -> f64 {
    let ruler = surface.ruler();
    points
        .iter()
        .map(|&x| {
            let r = ruler.distance(x) / scale;
            scale * scale * (1.0 + r * r).ln()
        })
        .sum()
}

/// The fit of `points` from `start`, with the scale of the cost brought down from what the first
/// guess is off by to `floor` in steps of three: a corner that is far from the surface at first
/// is as likely to be on the next surface as to be a corner of this one, and a fit that counts
/// only what is within `floor` from the start would settle on a compromise that none of the
/// corners is within `floor` of.
fn refine(points: &[[f64; 3]], start: Surface, floor: f64, work: &mut u64) -> Option<Surface> {
    refine_with(points, start, floor, work, false)
}

/// [`refine`], with the rough schedule when `quick`.
fn refine_with(
    points: &[[f64; 3]],
    start: Surface,
    floor: f64,
    work: &mut u64,
    quick: bool,
) -> Option<Surface> {
    let (scale_steps, factor, steps) = if quick {
        (QUICK_SCALE_STEPS, QUICK_SCALE_FACTOR, QUICK_STEPS)
    } else {
        (SCALE_STEPS, SCALE_FACTOR, STEPS)
    };
    let drawn: Vec<[f64; 3]>;
    let fitted: &[[f64; 3]] = if points.len() > MAX_FIT_POINTS {
        drawn = (0..MAX_FIT_POINTS)
            .map(|k| points[k * points.len() / MAX_FIT_POINTS])
            .collect();
        &drawn
    } else {
        points
    };
    let ruler = start.ruler();
    let mut residuals: Vec<f64> = fitted.iter().map(|&x| ruler.distance(x).abs()).collect();
    residuals.sort_by(f64::total_cmp);
    let median = *residuals.get(residuals.len() / 2)?;
    let mut scale = (3.0 * median).max(floor);
    let mut fit = start;
    loop {
        fit = lm(fitted, fit, scale, scale_steps, work)?;
        if scale <= floor {
            break;
        }
        scale = (scale / factor).max(floor);
    }
    // Most neighbourhoods are no surface at all: not worth the last steps when fewer than half of
    // the corners are within ten times the limit by now.
    let ruler = fit.ruler();
    let near = points
        .iter()
        .filter(|&&x| ruler.distance(x).abs() <= 10.0 * floor)
        .count();
    if 2 * near < points.len() {
        return Some(fit);
    }
    let fit = lm(fitted, fit, floor, steps, work)?;
    if fit.family == Family::Cone && !quick {
        return Some(polish_cone(fitted, fit, floor, work));
    }
    Some(fit)
}

/// Least squares on the distances of `points` with that cost (Levenberg-Marquardt over weights
/// that are recomputed at every step, the derivatives by differences), from `start`. The axis
/// and the point on it are not unique (a cylinder slides along its axis); the damping keeps them
/// where they are.
fn lm(
    points: &[[f64; 3]],
    start: Surface,
    scale: f64,
    steps: usize,
    work: &mut u64,
) -> Option<Surface> {
    let n = start.parameters();
    let mut fit = start;
    let mut now = cost(&fit, points, scale);
    if !now.is_finite() {
        return None;
    }
    let mut lambda = 1e-3;
    'steps: for _ in 0..steps {
        *work += (points.len() * (n + 2)) as u64;
        let mut a = [[0.0; MAX_PARAMETERS]; MAX_PARAMETERS];
        let mut g = [0.0; MAX_PARAMETERS];
        // The surface and the surfaces a step of each number off it, which are the same for every point.
        let ruler = fit.ruler();
        let neighbours: Vec<(Ruler, f64)> = (0..n)
            .map(|k| {
                let h = 1e-6 * (1.0 + fit.p[k].abs());
                let mut up = fit;
                up.p[k] += h;
                (up.ruler(), h)
            })
            .collect();
        for &x in points {
            let r = ruler.distance(x);
            // The weight that makes a squared distance cost what the distance costs.
            let w = 1.0 / (1.0 + (r / scale).powi(2));
            let mut j = [0.0; MAX_PARAMETERS];
            for (slot, (up, h)) in j.iter_mut().zip(&neighbours) {
                *slot = (up.distance(x) - r) / h;
            }
            for r1 in 0..n {
                g[r1] += w * j[r1] * r;
                // Every column, the ones past `n` too (they hold nothing and are not read): a loop of a length that is
                // known is one the compiler can do two at a time.
                for c1 in 0..MAX_PARAMETERS {
                    a[r1][c1] += w * j[r1] * j[c1];
                }
            }
        }
        loop {
            let mut damped = a;
            for k in 0..n {
                damped[k][k] += lambda * a[k][k] + 1e-12;
            }
            let mut rhs = [0.0; MAX_PARAMETERS];
            for k in 0..n {
                rhs[k] = -g[k];
            }
            let Some(step) = solve(n, damped, rhs) else {
                lambda *= 10.0;
                if lambda > 1e10 {
                    break 'steps;
                }
                continue;
            };
            let mut trial = fit;
            for (value, change) in trial.p.iter_mut().zip(&step).take(n) {
                *value += change;
            }
            let after = cost(&trial, points, scale);
            if after.is_finite() && after < now {
                let moved = step.iter().take(n).fold(0.0f64, |m, s| m.max(s.abs()));
                let gain = now - after;
                fit = trial;
                now = after;
                lambda = (lambda * 0.3).max(1e-9);
                if moved < 1e-9 * (1.0 + fit.p[..n].iter().fold(0.0f64, |m, v| m.max(v.abs())))
                    || gain < 1e-5 * now
                {
                    break 'steps;
                }
                break;
            }
            lambda *= 4.0;
            if lambda > 1e10 {
                break 'steps;
            }
        }
    }
    Some(fit)
}

/// The most steps of [`polish_cone`].
const CONE_POLISH_STEPS: usize = 40;

/// A cone fitted through a strip a millimetre wide has its apex millimetres away from the corners,
/// and the numbers of a [`Surface`] (an axis vector, the apex, the angle) all do nearly the same
/// to them: [`lm`] gets a tenth of a degree nearer in a dozen steps and a hundredth in two hundred,
/// and stops where the axis of the chamfer of a bore is a half degree off the axis of the bore. The
/// same cone described about its corners, by the tilt of its axis, the point of the axis at the
/// middle height of the corners, the radius there and the angle, converges in a dozen steps. This
/// is that fit, from `fit`, with the same cost; `fit` is returned when the cost does not come down.
fn polish_cone(points: &[[f64; 3]], fit: Surface, scale: f64, work: &mut u64) -> Surface {
    const N: usize = 6;
    let axis = fit.axis();
    let (u, v) = frame_of(axis);
    let apex = [fit.p[3], fit.p[4], fit.p[5]];
    let angle = fit.p[6];
    let n = points.len() as f64;
    let mean: [f64; 3] = std::array::from_fn(|i| points.iter().map(|x| x[i]).sum::<f64>() / n);
    let height = dot(sub(mean, apex), axis);
    if !(height > 0.0 && (0.02..=1.48).contains(&angle)) {
        return fit;
    }
    let middle: [f64; 3] = std::array::from_fn(|i| apex[i] + height * axis[i]);
    let radius = height * angle.tan();
    // The cone for the changes `t`: the tilt of the axis along `u` and `v`, the shift of its point
    // at the middle along them, the change of the radius there and of the angle.
    let build = |t: &[f64; N]| -> Surface {
        let a = unit(std::array::from_fn(|i| axis[i] + t[0] * u[i] + t[1] * v[i]));
        let q: [f64; 3] = std::array::from_fn(|i| middle[i] + t[2] * u[i] + t[3] * v[i]);
        let angle = angle + t[5];
        let reach = (radius + t[4]) / angle.tan();
        let mut p = fit.p;
        p[..3].copy_from_slice(&a);
        for i in 0..3 {
            p[3 + i] = q[i] - reach * a[i];
        }
        p[6] = angle;
        Surface {
            family: Family::Cone,
            p,
        }
    };
    let mut t = [0.0; N];
    let mut best = fit;
    let mut now = cost(&fit, points, scale);
    let mut lambda = 1e-3;
    'steps: for _ in 0..CONE_POLISH_STEPS {
        *work += (points.len() * (N + 2)) as u64;
        // The cone and the cones a step of each number off it, which are the same for every point.
        let here = build(&t).ruler();
        let ups: Vec<Ruler> = (0..N)
            .map(|k| {
                let mut up = t;
                up[k] += 1e-7;
                build(&up).ruler()
            })
            .collect();
        let mut a = [[0.0; MAX_PARAMETERS]; MAX_PARAMETERS];
        let mut g = [0.0; MAX_PARAMETERS];
        for &x in points {
            let r = here.distance(x);
            let w = 1.0 / (1.0 + (r / scale).powi(2));
            let mut j = [0.0; MAX_PARAMETERS];
            for (slot, up) in j.iter_mut().zip(&ups) {
                *slot = (up.distance(x) - r) / 1e-7;
            }
            for r1 in 0..N {
                g[r1] += w * j[r1] * r;
                for c1 in 0..N {
                    a[r1][c1] += w * j[r1] * j[c1];
                }
            }
        }
        loop {
            let mut damped = a;
            for k in 0..N {
                damped[k][k] += lambda * a[k][k] + 1e-12;
            }
            let mut rhs = [0.0; MAX_PARAMETERS];
            for k in 0..N {
                rhs[k] = -g[k];
            }
            if let Some(step) = solve(N, damped, rhs) {
                let mut trial = t;
                for (value, change) in trial.iter_mut().zip(&step) {
                    *value += change;
                }
                let after = cost(&build(&trial), points, scale);
                if after.is_finite() && after < now {
                    let gain = now - after;
                    t = trial;
                    best = build(&t);
                    now = after;
                    lambda = (lambda * 0.3).max(1e-9);
                    if gain < 1e-12 * now {
                        break 'steps;
                    }
                    break;
                }
            }
            lambda *= 4.0;
            if lambda > 1e10 {
                break 'steps;
            }
        }
    }
    best
}

/// What a neighbourhood is made of, for the first guesses.
struct Patch {
    /// Distinct corners.
    points: Vec<[f64; 3]>,
    /// For every unit: the middle of its corners, its normal, the triangles it counts for, and
    /// its corners (numbers in `points`).
    middles: Vec<[f64; 3]>,
    normals: Vec<[f64; 3]>,
    weights: Vec<f64>,
    corners: Vec<Vec<usize>>,
}

impl Patch {
    fn mean(&self) -> [f64; 3] {
        let n = self.points.len() as f64;
        std::array::from_fn(|i| self.points.iter().map(|p| p[i]).sum::<f64>() / n)
    }

    /// The axis a cylinder or a cone of the patch would have: the direction that the normals
    /// turn about (their covariance about their mean has no spread along it), and the mean of
    /// the normals along it (a cone's normals all make one angle with its axis).
    fn axis_of_normals(&self, about_mean: bool) -> ([f64; 3], f64) {
        let total: f64 = self.weights.iter().sum();
        let mean: [f64; 3] = std::array::from_fn(|i| {
            self.normals
                .iter()
                .zip(&self.weights)
                .map(|(n, w)| n[i] * w)
                .sum::<f64>()
                / total
        });
        // The normals of a cylinder are all square to its axis: the direction along which they
        // have the least to say. Those of a cone all make one angle with it: the direction along
        // which they do not vary. A cylinder patch that turns by a few degrees has normals that
        // hardly vary, and about their mean the axis cannot be told from the radial direction.
        let centre = if about_mean { mean } else { [0.0; 3] };
        let mut cov = [[0.0; 3]; 3];
        for (n, w) in self.normals.iter().zip(&self.weights) {
            let d = sub(*n, centre);
            for i in 0..3 {
                for j in 0..3 {
                    cov[i][j] += w * d[i] * d[j] / total;
                }
            }
        }
        let axis = unit(smallest_eigenvector(cov));
        (axis, dot(mean, axis))
    }

    /// How much of the spread of the normals is across the axis they turn about: the smallest
    /// eigenvalue of their covariance over the trace. Near nothing for a cylinder or a cone (the
    /// normals turn about one axis), a fair share for a sphere or a torus (they spread two ways).
    fn thickness(&self) -> f64 {
        let total: f64 = self.weights.iter().sum();
        let mean: [f64; 3] = std::array::from_fn(|i| {
            self.normals
                .iter()
                .zip(&self.weights)
                .map(|(n, w)| n[i] * w)
                .sum::<f64>()
                / total
        });
        let mut cov = [[0.0; 3]; 3];
        for (n, w) in self.normals.iter().zip(&self.weights) {
            let d = sub(*n, mean);
            for i in 0..3 {
                for j in 0..3 {
                    cov[i][j] += w * d[i] * d[j] / total;
                }
            }
        }
        let axis = unit(smallest_eigenvector(cov));
        let along: f64 = (0..3)
            .map(|i| (0..3).map(|j| axis[i] * cov[i][j] * axis[j]).sum::<f64>())
            .sum();
        let trace = cov[0][0] + cov[1][1] + cov[2][2];
        if trace > 0.0 { along / trace } else { 0.0 }
    }

    /// The axis of a cylinder of the patch, and which facets are square to it. The normals of a
    /// cylinder are all square to its axis, but a neighbourhood is not all cylinder (a few
    /// facets of what lies beyond its end lean along the axis and pull the estimate off by a
    /// few degrees, which over the length of a strip is a fraction of a millimetre): the axis is
    /// found again from the facets that are square to it.
    fn cylinder_axis(&self) -> ([f64; 3], Vec<bool>) {
        let mut keep = vec![true; self.normals.len()];
        let mut axis = [0.0, 0.0, 1.0];
        for _ in 0..4 {
            let mut cov = [[0.0; 3]; 3];
            for ((n, w), k) in self.normals.iter().zip(&self.weights).zip(&keep) {
                if *k {
                    for i in 0..3 {
                        for j in 0..3 {
                            cov[i][j] += w * n[i] * n[j];
                        }
                    }
                }
            }
            axis = unit(smallest_eigenvector(cov));
            let square: Vec<bool> = self
                .normals
                .iter()
                .map(|n| dot(*n, axis).abs() < 0.06)
                .collect();
            if square.iter().filter(|&&k| k).count() < 3 {
                break;
            }
            keep = square;
        }
        (axis, keep)
    }

    /// A first guess for `family`, to be refined, and which units it is made from (a cylinder is
    /// made from the units that are square to its axis; the rest of a neighbourhood is beyond the
    /// end of it).
    fn start(&self, family: Family) -> Option<(Surface, Vec<bool>)> {
        let mean = self.mean();
        let mut p = [0.0; MAX_PARAMETERS];
        let mut kept = vec![true; self.normals.len()];
        match family {
            Family::Sphere => {
                // |x|^2 = 2 c.x + (r^2 - |c|^2), linear in the centre and one number.
                let mut a = [[0.0; MAX_PARAMETERS]; MAX_PARAMETERS];
                let mut b = [0.0; MAX_PARAMETERS];
                for &x in &self.points {
                    let d = sub(x, mean);
                    let row = [2.0 * d[0], 2.0 * d[1], 2.0 * d[2], 1.0];
                    let rhs = dot(d, d);
                    for i in 0..4 {
                        b[i] += row[i] * rhs;
                        for j in 0..4 {
                            a[i][j] += row[i] * row[j];
                        }
                    }
                }
                for (i, row) in a.iter_mut().enumerate().take(4) {
                    row[i] += 1e-12;
                }
                let s = solve(4, a, b)?;
                let radius_squared = s[3] + s[0] * s[0] + s[1] * s[1] + s[2] * s[2];
                if radius_squared <= 0.0 || !radius_squared.is_finite() {
                    return None;
                }
                p[..3].copy_from_slice(&[mean[0] + s[0], mean[1] + s[1], mean[2] + s[2]]);
                p[3] = radius_squared.sqrt();
            }
            Family::Cylinder => {
                let (axis, keep) = self.cylinder_axis();
                kept = keep.clone();
                let (u, v) = frame_of(axis);
                // The circle through the middles of the facets that are square to the axis (the
                // ones beyond the end of the surface are not on it).
                let flat: Vec<[f64; 2]> = self
                    .middles
                    .iter()
                    .zip(&keep)
                    .filter(|&(_, &k)| k)
                    .map(|(&x, _)| {
                        let d = sub(x, mean);
                        [dot(d, u), dot(d, v)]
                    })
                    .collect();
                if flat.len() < 3 {
                    return None;
                }
                let (cx, cy, radius) = fit_circle(&flat)?;
                p[..3].copy_from_slice(&axis);
                for i in 0..3 {
                    p[3 + i] = mean[i] + u[i] * cx + v[i] * cy;
                }
                p[6] = radius;
            }
            Family::Cone => {
                let (mut axis, k) = self.axis_of_normals(true);
                // The tangent planes of a cone all pass through its apex: n . (apex - m) = 0.
                let mut a = [[0.0; MAX_PARAMETERS]; MAX_PARAMETERS];
                let mut b = [0.0; MAX_PARAMETERS];
                for (n, m) in self.normals.iter().zip(&self.middles) {
                    let d = sub(*m, mean);
                    let rhs = dot(*n, d);
                    for i in 0..3 {
                        b[i] += n[i] * rhs;
                        for j in 0..3 {
                            a[i][j] += n[i] * n[j];
                        }
                    }
                }
                for (i, row) in a.iter_mut().enumerate().take(3) {
                    row[i] += 1e-9;
                }
                let s = solve(3, a, b)?;
                let apex = [mean[0] + s[0], mean[1] + s[1], mean[2] + s[2]];
                // The axis points to the side where the cone widens: where the corners are.
                let towards: f64 = self.points.iter().map(|&x| dot(sub(x, apex), axis)).sum();
                if towards < 0.0 {
                    axis = axis.map(|x| -x);
                }
                p[..3].copy_from_slice(&axis);
                p[3..6].copy_from_slice(&apex);
                p[6] = k.abs().clamp(0.02, 0.99).asin();
            }
            Family::Torus => {
                let axis = self.rotation_axis()?;
                // A point of the axis, and the corners in (distance from the axis, height about
                // it): they lie on a circle, the tube.
                let origin = self.axis_point(axis, mean);
                let mut flat: Vec<[f64; 2]> = Vec::with_capacity(self.points.len());
                for &x in &self.points {
                    let d = sub(x, origin);
                    let h = dot(d, axis);
                    let rho = norm([d[0] - h * axis[0], d[1] - h * axis[1], d[2] - h * axis[2]]);
                    flat.push([rho, h]);
                }
                let (cr, ch, radius) = fit_circle(&flat)?;
                p[..3].copy_from_slice(&axis);
                for i in 0..3 {
                    p[3 + i] = origin[i] + axis[i] * ch;
                }
                p[6] = cr.abs();
                p[7] = radius;
            }
        }
        Some((Surface { family, p }, kept))
    }

    /// The corners of the units that are `kept`.
    fn points_of(&self, kept: &[bool]) -> Vec<[f64; 3]> {
        let mut used = vec![false; self.points.len()];
        for (corners, &k) in self.corners.iter().zip(kept) {
            if k {
                for &c in corners {
                    used[c] = true;
                }
            }
        }
        self.points
            .iter()
            .zip(&used)
            .filter(|&(_, &u)| u)
            .map(|(&p, _)| p)
            .collect()
    }

    /// The axis a surface of revolution of the patch turns about, from the normals: they all
    /// meet it. With `x` a point of the surface and `n` its normal the line through them meets
    /// the axis `(o, a)`, which is `a . (x - o) x n = 0` and, written for the six numbers of the
    /// line `(a, o x a)`, a symmetric 6x6 system whose smallest eigenvector gives the axis.
    fn rotation_axis(&self) -> Option<[f64; 3]> {
        let mean = self.mean();
        let scale = self
            .middles
            .iter()
            .map(|m| norm(sub(*m, mean)))
            .fold(1e-9, f64::max);
        let mut m = [[0.0; 6]; 6];
        let total: f64 = self.weights.iter().sum();
        for ((x, n), w) in self.middles.iter().zip(&self.normals).zip(&self.weights) {
            let d = sub(*x, mean).map(|c| c / scale);
            let moment = cross(d, *n);
            let row = [moment[0], moment[1], moment[2], n[0], n[1], n[2]];
            for i in 0..6 {
                for j in 0..6 {
                    m[i][j] += w * row[i] * row[j] / total;
                }
            }
        }
        let vector = smallest_eigenvector_6(m);
        let axis = [vector[0], vector[1], vector[2]];
        (norm(axis) > 1e-3).then(|| unit(axis))
    }

    /// The point of the axis through the patch that rotates the normals about it, nearest to `x`:
    /// from the line `(a, o x a)` the normals leave about.
    fn axis_point(&self, axis: [f64; 3], x: [f64; 3]) -> [f64; 3] {
        // Least squares: every normal line meets the axis, so the point of the axis nearest to
        // the normal lines, in the sense of the component of `(m - o)` across the axis that is
        // along the normal.
        let mut a = [[0.0; MAX_PARAMETERS]; MAX_PARAMETERS];
        let mut b = [0.0; MAX_PARAMETERS];
        for ((m, n), w) in self.middles.iter().zip(&self.normals).zip(&self.weights) {
            // The part of the normal across the axis.
            let h = dot(*n, axis);
            let across = [n[0] - h * axis[0], n[1] - h * axis[1], n[2] - h * axis[2]];
            let length = norm(across);
            if length < 1e-6 {
                continue;
            }
            let t = across.map(|c| c / length);
            // The point o of the axis satisfies (m - o) x t . a = 0 with o in the plane across the
            // axis: o . (a x t) = m . (a x t), writing o = x + s (a x t) for the one unknown s.
            let side = cross(axis, t);
            let rhs = dot(sub(*m, x), side);
            for i in 0..3 {
                b[i] += w * side[i] * rhs;
                for j in 0..3 {
                    a[i][j] += w * side[i] * side[j];
                }
            }
        }
        for (i, row) in a.iter_mut().enumerate().take(3) {
            row[i] += 1e-9;
        }
        let Some(s) = solve(3, a, b) else {
            return x;
        };
        // Along the axis nothing is known: drop that part.
        let along = dot([s[0], s[1], s[2]], axis);
        std::array::from_fn(|i| x[i] + s[i] - along * axis[i])
    }
}

/// Eigenvector of the smallest eigenvalue of a symmetric 6x6 matrix (Jacobi rotations).
fn smallest_eigenvector_6(mut a: [[f64; 6]; 6]) -> [f64; 6] {
    let mut v = [[0.0; 6]; 6];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for _ in 0..64 {
        let (mut p, mut q, mut largest) = (0, 1, 0.0f64);
        for (i, row) in a.iter().enumerate() {
            for (j, value) in row.iter().enumerate().skip(i + 1) {
                if value.abs() > largest {
                    (p, q, largest) = (i, j, value.abs());
                }
            }
        }
        let scale: f64 = (0..6).map(|i| a[i][i].abs()).sum();
        if largest <= 1e-14 * scale || largest == 0.0 {
            break;
        }
        let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
        let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
        let c = 1.0 / (t * t + 1.0).sqrt();
        let s = t * c;
        for row in &mut a {
            let (kp, kq) = (row[p], row[q]);
            row[p] = c * kp - s * kq;
            row[q] = s * kp + c * kq;
        }
        let (rp, rq) = (a[p], a[q]);
        for k in 0..6 {
            a[p][k] = c * rp[k] - s * rq[k];
            a[q][k] = s * rp[k] + c * rq[k];
        }
        for row in &mut v {
            let (kp, kq) = (row[p], row[q]);
            row[p] = c * kp - s * kq;
            row[q] = s * kp + c * kq;
        }
    }
    let smallest = (0..6)
        .min_by(|&i, &j| a[i][i].total_cmp(&a[j][j]))
        .expect("six eigenvalues");
    std::array::from_fn(|k| v[k][smallest])
}

/// Is there something for fitting to look at? `regions` are those of the search without it: what it has
/// left is the triangles that are in no region and the small flat regions. How much of it there is
/// does not matter here: the work of the search is limited ([`MAX_WORK`]) and not the size of the mesh.
pub(crate) fn worth_trying(regions: &Regions) -> bool {
    let planar = regions.planes.len();
    let mut size = vec![0usize; planar];
    let mut units = 0;
    for &r in &regions.region_of {
        if r == FREE {
            units += 1;
        } else if (r as usize) < planar {
            size[r as usize] += 1;
        }
    }
    units += size
        .iter()
        .filter(|&&n| 0 < n && n <= MAX_FACET_TRIANGLES)
        .count();
    0 < units
}

/// The units that can be part of a fitted surface: loose triangles, and the small flat regions
/// that are facets of a curved surface.
fn eligible(units: &Units, taken: &[bool]) -> Vec<bool> {
    let cx = units.cx;
    let planar = units.planar as usize;
    let mut ok = vec![true; taken.len()];
    for (u, flag) in ok.iter_mut().enumerate() {
        *flag = !taken[u]
            && if u >= planar {
                // A loose triangle; the slot of a triangle that is in a region is no unit.
                units.of((u - planar) as u32) == u as u32
            } else {
                cx.tris_of(u as u32).len() <= MAX_FACET_TRIANGLES
            };
    }
    ok
}

/// The units that share an edge with `u`.
fn neighbours(units: &Units, u: u32, out: &mut Vec<u32>) {
    out.clear();
    let cx = units.cx;
    units.each_triangle(u, |t| {
        for side in 0..3 {
            let e = cx.topology.sides[t as usize][side].0 as usize;
            let [a, b] = cx.topology.edge_triangles[e];
            let other = units.of(if a == t { b } else { a });
            if other != u {
                out.push(other);
            }
        }
    });
    out.sort_unstable();
    out.dedup();
}

/// The middle of the corners of a unit.
fn middle_of(cx: &Context, corners: &[u32]) -> [f64; 3] {
    let n = corners.len() as f64;
    std::array::from_fn(|i| {
        corners
            .iter()
            .map(|&v| cx.positions[v as usize][i])
            .sum::<f64>()
            / n
    })
}

/// The number of triangles of a unit.
fn weight(units: &Units, u: u32) -> usize {
    let mut n = 0;
    units.each_triangle(u, |_| n += 1);
    n
}

/// The corners of a unit.
fn corners_of(units: &Units, u: u32, out: &mut Vec<u32>) {
    out.clear();
    units.corners(u, |v| out.push(v));
    out.sort_unstable();
    out.dedup();
}

/// A torus or a sphere that took a strip of a chamfer is told by how far its facets lie from it.
/// The corners of two rings of a cone are on a torus as much as on the cone (a groove whose flanks
/// slope alike is cyclic in its profile), but a flat facet across a flank is off the torus by the
/// sag of a chord of its tube, a tenth of a millimetre for a flank a millimetre wide, and off the
/// cone by the sag of a chord of its ring, a few microns. The cone is the surface when its facets
/// are off it by at most this share of what they are off the torus or the sphere...
const CONE_BEATS_ROUND: f64 = 0.25;
/// ...and by at most this share of the radius where they are (a chord of sixteen degrees of a
/// ring: a facet that sags more is no facet of a cone that was meshed with any care, and the torus
/// stays as it was before the cones were looked at).
const CONE_SAG: f64 = 0.01;
/// A torus or a sphere is given back when at least this share of its triangles is in pieces that
/// are cones by these two tests (a torus with a cone beside it is still a torus).
const CONE_SHARE: f64 = 0.6;

/// The most rounds of seeds that look again at what `trim_ends` or the choice of a family gave up.
const RETRIES: usize = 2;

impl Family {
    /// The bit that stands for the family in what a unit has been refused by.
    fn bit(self) -> u8 {
        1 << self as u8
    }

    fn of_kind(kind: crate::curved::Kind) -> Option<Family> {
        use crate::curved::Kind;
        match kind {
            Kind::Cylinder => Some(Family::Cylinder),
            Kind::Sphere => Some(Family::Sphere),
            Kind::Cone => Some(Family::Cone),
            Kind::Torus => Some(Family::Torus),
            Kind::Extrusion => None,
        }
    }
}

/// What the rounds of the search share.
struct Search<'a> {
    units: &'a Units<'a>,
    ok: &'a [bool],
    around: &'a Around,
    limit: f64,
    /// What the fits may cost altogether, all the rounds together: distance evaluations, counted
    /// and not timed, so that the same input is searched as far on every run. A mesh that has no
    /// surface to find (a free-form hull of a hundred thousand triangles) is given up after this
    /// much.
    budget: u64,
    /// The work that may go by with no face found, from the start of a round or the last face found: the round stops after it.
    stall: u64,
    work: u64,
    /// The work of the fits of the strips of tube (see [`MAX_STRIP_WORK`]).
    strip_work: u64,
    /// The units that a surface of this search has taken.
    done: Vec<bool>,
    found: Vec<Found>,
    /// For every unit, the families that gave it up (see [`find`]), as bits.
    refused: Vec<u8>,
    /// The work ran out in the first round before [`MIN_SEEDS_TRIED`] of the seeds had been gone through.
    cut_short: bool,
    /// Whether `budget` may still be multiplied by [`EXTENSION`] where the first round runs out of it sparse and kept.
    may_extend: bool,
    /// Whether it was.
    extended: bool,
}

/// The surfaces that the units not `taken` are made of, found by fitting, with `limit` the
/// most a corner on the boundary of a surface may be off it. Marks what they take in `taken`.
///
/// A surface that `trim_ends` takes apart (its edges against loose triangles were chords that were
/// too far from it) gives its units back, and they were looked at once: a strip of a chamfer that a
/// torus took first, a neighbourhood that only a torus fits, is a cone to the seeds that look at it
/// again. So the units that were given up are seeds in another round, to which the family that
/// gave them up is closed, a few rounds at most.
pub(crate) fn candidates(cx: &Context, limit: f64, taken: &mut [bool]) -> Vec<Found> {
    find(cx, limit, taken, 0)
}

/// [`candidates`] with the families that are bits of `closed` (see [`Family::bit`]) closed to every
/// seed from the start.
fn find(cx: &Context, limit: f64, taken: &mut [bool], closed: u8) -> Vec<Found> {
    find_with(cx, limit, taken, closed, MAX_WORK, STALL_WORK).0
}

/// The strips of tube taken for tori from `from` on (the earlier ones are another search's) that stay: those of which more than
/// half of the triangles are in `held`.
fn keep_held_strips(
    strips: &mut Vec<Vec<u32>>,
    from: usize,
    held: &std::collections::HashSet<u32>,
) {
    let mut here = strips.split_off(from.min(strips.len()));
    here.retain(|s| s.iter().filter(|t| held.contains(t)).count() * 2 > s.len());
    strips.append(&mut here);
}

/// [`find`] with `budget` distance evaluations to spend and not [`MAX_WORK`], and a stop after `stall` with
/// no face found and not [`STALL_WORK`]; the work it spent comes with what it found.
fn find_with(
    cx: &Context,
    limit: f64,
    taken: &mut [bool],
    closed: u8,
    budget: u64,
    stall: u64,
) -> (Vec<Found>, u64) {
    let before = taken.to_vec();
    let strips_before = cx
        .regions
        .thin_tori
        .as_ref()
        .map_or(0, |s| s.lock().unwrap_or_else(|e| e.into_inner()).len());
    let planar = cx.regions.planes.len() as u32;
    let units = Units { cx, planar };
    let count = taken.len();
    let ok = eligible(&units, taken);
    let around = Around::new(cx);
    let mut search = Search {
        units: &units,
        ok: &ok,
        around: &around,
        limit,
        budget,
        stall,
        work: 0,
        strip_work: 0,
        done: vec![false; count],
        found: Vec::new(),
        refused: vec![closed; count],
        cut_short: false,
        may_extend: cx.regions.extend,
        extended: false,
    };
    let mut seeds: Option<Vec<bool>> = None;
    for round in 0..=RETRIES {
        // A search that went through every seed of the plain round goes on to the thin round; one that stalled or
        // ran out of work has no more to spend on it.
        if seed_round(&mut search, taken, seeds.as_deref(), Pass::Plain) {
            seed_round(&mut search, taken, seeds.as_deref(), Pass::Thin);
        }
        // Where the strips of tube may be tori (`Regions::thin_tori`), what the rest left is looked at for them with work of
        // its own: the fits above took what they could, and the work they spent is no reason to leave a strip as it is.
        if cx.regions.thin_tori.is_some() && !search.cut_short {
            let spent = std::mem::take(&mut search.work);
            seed_round(&mut search, taken, seeds.as_deref(), Pass::Strips);
            search.work += spent;
        }
        let mut freed = trim_ends(
            &units,
            &ok,
            &mut search.done,
            &mut search.found,
            taken,
            limit,
        );
        freed.extend(take_apart_cones(
            &units,
            &mut search.found,
            (&mut search.done, taken),
            limit,
            &mut search.work,
        ));
        if freed.is_empty() || round == RETRIES {
            break;
        }
        let mut next = vec![false; count];
        for (u, family) in freed {
            next[u as usize] = true;
            search.refused[u as usize] |= family.bit();
        }
        seeds = Some(next);
    }
    // Of the strips that this search took for tori (`Regions::thin_tori`) only those that a face of what it found still holds
    // go on (`trim_ends` takes the ends off a face and a strip with no chord within the limit is gone), so that `brep_all`
    // builds again only for strips that were faces; a search cut short keeps all of them: they are what makes it build again.
    if !search.cut_short
        && let Some(strips) = &cx.regions.thin_tori
    {
        let held = (search.found.iter())
            .flat_map(|f| {
                (f.members.iter())
                    .flat_map(|&m| cx.tris_of(m).iter().copied())
                    .chain(f.triangles.iter().copied())
            })
            .collect();
        let mut strips = strips.lock().unwrap_or_else(|e| e.into_inner());
        keep_held_strips(&mut strips, strips_before, &held);
    }
    if search.cut_short {
        taken.copy_from_slice(&before);
        return (Vec::new(), search.work);
    }
    if search.extended && !search.found.is_empty() {
        cx.regions.extended.store(true, Ordering::Relaxed);
    }
    (search.found, search.work)
}

/// What a round of seeds looks for.
#[derive(Clone, Copy, PartialEq)]
enum Pass {
    /// The families, at every seed.
    Plain,
    /// The families at the seeds that are thin facets, with neighbourhoods that do not cross their short ends.
    Thin,
    /// Only the strips of tube that are tori ([`crate::strip_tori`]), at every seed.
    Strips,
}

/// One round of seeds: every unit that is not taken in the first, only the `seeds` after it. A `Thin` round (after the
/// plain one, which has the same seeds and so is never changed by it) is made of neighbourhoods that do not cross the short end
/// of a thin facet, only for the seeds that are thin facets. Says whether the round went through all its seeds.
fn seed_round(search: &mut Search, taken: &mut [bool], seeds: Option<&[bool]>, pass: Pass) -> bool {
    let thin = pass == Pass::Thin;
    let units = search.units;
    let cx = units.cx;
    let planar = units.planar;
    let (ok, around, limit, mut budget, stall) = (
        search.ok,
        search.around,
        search.limit,
        search.budget,
        search.stall,
    );
    let (done, found, work, strip_work, refused, cut_short) = (
        &mut search.done,
        &mut search.found,
        &mut search.work,
        &mut search.strip_work,
        &search.refused,
        &mut search.cut_short,
    );
    let count = ok.len();
    // What a seed has to look at is what no surface has taken.
    let live: Vec<bool> = (0..count).map(|u| ok[u] && !done[u]).collect();
    let mut tried = vec![false; count];
    let mut near: Vec<u32> = Vec::new();
    // Seeds: where the surface turns most first (a fillet turns by several degrees from one
    // facet to the next; a flat wall that is two triangles is not looked at before the fillets
    // beside it have taken what is theirs). A unit that turns by less than a degree from all its
    // neighbours is flat as far as a seed can tell.
    // How far every unit is from the edge of the smooth stuff it is in (a flat face, a unit that was
    // taken, a crease), up to `DEPTH`: a seed in the middle of a strip has a neighbourhood that is
    // all one surface, and one at its end has the next surface in it.
    let mut depth = vec![DEPTH; count];
    let mut queue = VecDeque::new();
    for u in 0..count as u32 {
        if !live[u as usize] {
            continue;
        }
        neighbours(units, u, &mut near);
        if near
            .iter()
            .any(|&o| !live[o as usize] || dot(units.normal(u), units.normal(o)) < CREASE)
        {
            depth[u as usize] = 0;
            queue.push_back(u);
        }
    }
    while let Some(u) = queue.pop_front() {
        if depth[u as usize] + 1 >= DEPTH {
            continue;
        }
        neighbours(units, u, &mut near);
        for &o in &near {
            if live[o as usize] && depth[o as usize] > depth[u as usize] + 1 {
                depth[o as usize] = depth[u as usize] + 1;
                queue.push_back(o);
            }
        }
    }
    let mut order: Vec<(f64, u32)> = Vec::new();
    for u in 0..count as u32 {
        if !live[u as usize] {
            continue;
        }
        neighbours(units, u, &mut near);
        let turn = near
            .iter()
            .filter(|&&o| live[o as usize])
            .map(|&o| 1.0 - dot(units.normal(u), units.normal(o)))
            .fold(0.0f64, f64::max);
        if turn > 0.0 && seeds.is_none_or(|s| s[u as usize]) {
            order.push((turn + 10.0 * f64::from(depth[u as usize]), u));
        }
    }
    order.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut last_find = *work;
    let mut through = true;
    // Only the first round, which has every seed, can tell how far the search got.
    let all_seeds = seeds.is_none() && pass == Pass::Plain;
    // Where the faces are counted by patches (`--nurbs`) what no surface took is a few faces and not one for every
    // triangle, and a search that took only part of it cuts the rest in pieces: it is judged there as it always was, by
    // how far along its seeds it got.
    let triage = !cx.regions.patch_faces;
    let covered = |done: &[bool], tried: &[bool]| {
        order
            .iter()
            .filter(|&&(_, u)| done[u as usize] || tried[u as usize])
            .count() as f64
            / order.len() as f64
    };
    let mut sparse = false;
    let mut half_way = !(all_seeds && triage);
    // The triangles that the surfaces found so far hold, and the search as it was where the extra work began.
    let mut absorbed = 0usize;
    let mut extension: Option<Extension> = None;
    let mut give_back: Option<Extension> = None;
    for (index, &(_, seed)) in order.iter().enumerate() {
        if done[seed as usize] || tried[seed as usize] {
            continue;
        }
        if thin && !is_thin(units, seed) {
            continue;
        }
        if *work - last_find > stall {
            through = false;
            break;
        }
        if pass == Pass::Strips && *strip_work > MAX_STRIP_WORK {
            through = false;
            break;
        }
        if let Some(start) = extension.take_if(|e| *work >= e.next)
            && start.dried_up(*work, absorbed)
        {
            give_back = Some(start);
            break;
        }
        if !half_way && *work * 2 >= budget {
            half_way = true;
            sparse = covered(done, &tried) < MIN_SEEDS_TRIED / 2.0;
        }
        if *work > budget {
            let mut cut = true;
            if all_seeds {
                let reached = if triage {
                    covered(done, &tried)
                } else {
                    index as f64 / order.len() as f64
                };
                if search.may_extend && sparse && reached >= MIN_SEEDS_TRIED {
                    (search.may_extend, search.extended) = (false, true);
                    let more = budget * (EXTENSION - 1) / EXTENSION_SLICES;
                    extension = Some(Extension {
                        work: *work,
                        absorbed,
                        found: found.len(),
                        done: done.clone(),
                        taken: taken.to_vec(),
                        budget,
                        next: *work + more,
                    });
                    budget *= EXTENSION;
                    search.budget = budget;
                    cut = false;
                } else {
                    *cut_short = reached < MIN_SEEDS_TRIED;
                }
            }
            if cut {
                through = false;
                break;
            }
        }
        let mut best: Option<(Surface, Vec<u32>)> = None;
        let mut gentle: Option<(Surface, Vec<u32>)> = None;
        let mut rescued = false;
        let mut strip = false;
        let mut last_group: Vec<u32> = Vec::new();
        'sizes: for (round, &first) in SEED_SIZES.iter().enumerate() {
            if round > 0 && sparse {
                break;
            }
            // The middle neighbourhood grows while it is flat, or while the surface that fits it is only too
            // short to turn by what a fillet does (and there is more of it to take).
            let mut size = first;
            // Set when only a strip of tube asked for the neighbourhood to grow: the families do not look at it again, and what
            // the search keeps of the seed (`last_group`) and the work it spent are what they were without the strips.
            let mut only_strips = false;
            loop {
                let group = neighbourhood(units, ok, done, seed, size, thin);
                if !only_strips {
                    last_group.clone_from(&group);
                }
                let triangles = group.iter().map(|&u| weight(units, u)).sum::<usize>();
                if triangles < MIN_TRIANGLES.min(size) {
                    continue 'sizes;
                }
                let patch = patch_of(units, &group);
                if only_strips {
                    *strip_work += patch.points.len() as u64;
                } else {
                    *work += patch.points.len() as u64;
                }
                let can_grow = round == 0 && size < MAX_SEED_SIZE && triangles >= size;
                if flat(&patch, limit) {
                    if !can_grow {
                        continue 'sizes;
                    }
                    size *= SEED_GROWTH;
                    continue;
                }
                // The normals of a cylinder or a cone turn about one axis; those of a sphere or a
                // torus spread two ways. What the spread says is not tried against the wrong kind.
                let thickness = patch.thickness();
                let mut short = false;
                let mut short_strip = false;
                // The rough fit of a cone through a strip a few facets wide stops at a tilted cone of another
                // angle (the axis, the apex and the angle of such a strip all do nearly the same to its corners; ten
                // degrees off is what it leaves for a chamfer of 45), which the full schedule brings to the true one.
                // So a neighbourhood that no family took, in both sizes, is fitted once more as a cone by the full
                // schedule, and is taken only if it is all one cone.
                let rescue = (round + 1 == SEED_SIZES.len()).then_some((Family::Cone, false));
                // Last, a strip of tube along a short arc: no family fits it (the line that meets its normals is the
                // direction of the tube, and the ring turns by less than [`MIN_TURN`]), and the torus is made from the bend of
                // the tube (`strip_tori`).
                let strips = cx
                    .regions
                    .thin_tori
                    .is_some()
                    .then_some((Family::Torus, true, true));
                let families = (pass != Pass::Strips).then(|| {
                    FAMILIES
                        .iter()
                        .map(|&f| (f, true, false))
                        .chain(rescue.map(|(f, quick)| (f, quick, false)))
                });
                for (family, quick, by_bend) in families.into_iter().flatten().chain(strips) {
                    if only_strips && !by_bend {
                        continue;
                    }
                    // A strip is the last resort: not while a family waits for the neighbourhood to grow (the face may be a
                    // bigger one that a family takes, and a strip of it would leave the rest in pieces).
                    if by_bend && short && can_grow {
                        continue;
                    }
                    let spread = match family {
                        Family::Cylinder | Family::Cone => thickness <= 0.1,
                        Family::Sphere => thickness >= 0.005,
                        // A strip of tube has the normals of a cylinder: they turn about one line.
                        Family::Torus => !by_bend || thickness <= 0.1,
                    };
                    if !spread
                        || refused[seed as usize] & family.bit() != 0
                        || (by_bend && *strip_work > MAX_STRIP_WORK)
                    {
                        continue;
                    }
                    // The work of that second look is not the search's: the budget is for the seeds, and nine in ten
                    // of them are looked at twice.
                    let mut spare = 0;
                    let fit_work = if quick { &mut *work } else { &mut spare };
                    let fitted = if by_bend {
                        crate::strip_tori::thin_torus(
                            &patch.points,
                            patch.cylinder_axis().0,
                            cx.regions.noise,
                            strip_work,
                        )
                        .map(|p| Surface { family, p })
                        .filter(|s| turn_about(s, &patch) < MIN_TURN)
                    } else {
                        fit_family(&patch, family, limit, fit_work, quick, round > 0)
                    };
                    let Some(surface) = fitted else {
                        continue;
                    };
                    // The units of the neighbourhood that are on it start the growth, the rest are
                    // across the end of it.
                    let mut own = Vec::new();
                    let inside: Vec<u32> = group
                        .iter()
                        .copied()
                        .filter(|&u| {
                            corners_of(units, u, &mut own);
                            own.iter()
                                .all(|&v| surface.distance(cx.positions[v as usize]).abs() <= limit)
                                && sag_ok(&surface, middle_of(cx, &own))
                        })
                        .collect();
                    if weights_of(units, &inside) < MIN_TRIANGLES.min(size)
                        || (!quick && inside.len() < group.len())
                    {
                        continue;
                    }
                    let on_it = patch_of(units, &inside);
                    if !plausible_with(&surface, &on_it, cx.tolerance, limit, false) {
                        continue;
                    }
                    // A cylinder or a cone that turns by less than a fillet does is too short: it is made bigger first.
                    let short_turn = matches!(surface.family, Family::Cylinder | Family::Cone)
                        && turn_about(&surface, &on_it) < MIN_TURN;
                    let drawn_plain = plausible(&surface, &on_it, cx.tolerance, limit);
                    let drawn_thin = !drawn_plain
                        && plausible_thin(&surface, &on_it, cx.tolerance, limit, cx.regions);
                    let drawn = drawn_plain || drawn_thin;
                    if short_turn || !drawn {
                        // Only a neighbourhood that is all on the surface is too small: one that is across the end
                        // of it would have the next surface in it, however big.
                        if by_bend {
                            short_strip |= inside.len() == group.len();
                            continue;
                        }
                        short |= inside.len() == group.len();
                        // ...and if no bigger one is on the surface (the whole face turns by little: a fillet of
                        // radius 612 over 64 mm), the first that is drawn is the face.
                        if short_turn && drawn && inside.len() == group.len() && gentle.is_none() {
                            gentle = Some((surface, inside));
                        }
                        continue;
                    }
                    rescued = !quick;
                    strip = drawn_thin;
                    best = Some((surface, inside));
                    break 'sizes;
                }
                if !((short || short_strip) && can_grow) {
                    break;
                }
                only_strips = !short;
                size *= SEED_GROWTH;
            }
        }
        let Some((surface, group)) = best.or(gentle) else {
            // Nothing fits here, and the neighbours that were looked at with it are in the same
            // place: they are not tried one by one (a tenth of the time, and the seeds that are
            // left are the ones that no failed neighbourhood took in).
            tried[seed as usize] = true;
            for &u in &last_group {
                tried[u as usize] = true;
            }
            continue;
        };
        let spent = if strip { &mut *strip_work } else { &mut *work };
        let members = grow(units, ok, done, group, surface, limit, spent);
        let grown = members.clone();
        match settle(
            units,
            around,
            members,
            surface,
            limit,
            cx.tolerance,
            (spent, strip),
        ) {
            Some(group) => {
                for &u in &group.members {
                    done[u as usize] = true;
                    taken[u as usize] = true;
                }
                for &t in &group.triangles {
                    done[(planar + t) as usize] = true;
                    taken[(planar + t) as usize] = true;
                }
                if strip && let Some(strips) = &cx.regions.thin_tori {
                    let triangles = (group.members.iter())
                        .flat_map(|&m| cx.tris_of(m).iter().copied())
                        .chain(group.triangles.iter().copied())
                        .collect();
                    strips
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(triangles);
                }
                absorbed += weights_of(units, &group.members);
                found.push(group);
                if !strip {
                    last_find = *work;
                }
            }
            None => {
                // A surface was there, and it is not one that can be a face: the units that took
                // part in it are not seeds of the same search again.
                tried[seed as usize] = true;
                // The second look at a neighbourhood no family took (`rescued`) shuts out of the seeds only that
                // neighbourhood: what it grew to is not a surface, and the seeds across it may still find one. A strip of
                // tube that is none leaves the seeds as they were.
                for &u in if rescued { &last_group } else { &grown } {
                    if !strip {
                        tried[u as usize] = true;
                    }
                }
            }
        }
    }
    // A round that is out of seeds, or stalled, before the first slice is over is judged by the work that it did.
    give_back = give_back.or_else(|| extension.take_if(|e| e.dried_up(*work, absorbed)));
    if let Some(start) = give_back {
        found.truncate(start.found);
        done.copy_from_slice(&start.done);
        taken.copy_from_slice(&start.taken);
        (search.budget, search.extended) = (start.budget, false);
        through = false;
    }
    through && !*cut_short
}

/// Whether the units `kept` of a face of `all` have more pieces, loops round the rim or pinched corners than the face
/// had (`brep` gives such a face back whole: see `brep::outline_count`).
fn breaks_outline(units: &Units, all: &[u32], kept: &[u32]) -> bool {
    let triangles_of = |list: &[u32]| {
        let mut set = std::collections::HashSet::new();
        for &u in list {
            units.each_triangle(u, |t| {
                set.insert(t);
            });
        }
        set
    };
    let (whole, part) = (triangles_of(all), triangles_of(kept));
    let list: Vec<u32> = whole.iter().copied().collect();
    let count = |set: &std::collections::HashSet<u32>| {
        crate::brep::outline_count(units.cx.topology, &list, |t| set.contains(&t))
    };
    count(&part) > count(&whole)
}

/// What the faces found have against loose triangles is a chain of chords, and `brep` gives a face
/// up as a whole when one of its chords is farther from its surface than a chord may be (see
/// [`crate::chords`]): the units that have such an edge are taken off, one round after another, in
/// every face, until none is left (what a face gives up is loose for the faces beside it). A face
/// that is too small afterwards is no face. The ends against flat faces and against other faces
/// found are the circles and lines that `brep` knows, and are not judged here.
fn trim_ends(
    units: &Units,
    ok: &[bool],
    done: &mut [bool],
    found: &mut Vec<Found>,
    taken: &mut [bool],
    limit: f64,
) -> Vec<(u32, Family)> {
    let planar = units.planar;
    // The units that faces gave up, and the family of the surface that did.
    let mut freed: Vec<(u32, Family)> = Vec::new();
    loop {
        let mut changed = false;
        let mut k = 0;
        while k < found.len() {
            let unit_list: Vec<u32> = found[k]
                .members
                .iter()
                .copied()
                .chain(found[k].triangles.iter().map(|&t| planar + t))
                .collect();
            let free = |u: u32| ok[u as usize] && !done[u as usize];
            let surface = found[k].surface.clone();
            let judge = |base: f64| {
                peel(
                    units,
                    &free,
                    unit_list.clone(),
                    &|x| surface.distance(x),
                    limit,
                    base,
                )
            };
            let mut kept = judge(limit);
            // Taking units off a face can leave it in more pieces or with holes, and `brep` gives such a face back
            // whole: the cap of the build, which `brep` accepts the chords by, is the one to judge it by then.
            if kept
                .as_ref()
                .is_some_and(|k| k.len() < unit_list.len() && breaks_outline(units, &unit_list, k))
            {
                kept = judge(units.cx.regions.chord_base);
            }
            let kept_set: std::collections::HashSet<u32> = kept.iter().flatten().copied().collect();
            if kept
                .as_ref()
                .is_some_and(|kept| kept.len() == unit_list.len())
            {
                k += 1;
                continue;
            }
            changed = true;
            let family = Family::of_kind(surface.kind());
            for &u in &unit_list {
                if !kept_set.contains(&u) {
                    done[u as usize] = false;
                    taken[u as usize] = false;
                    freed.extend(family.map(|f| (u, f)));
                }
            }
            if kept.is_none() {
                found.swap_remove(k);
            } else {
                found[k].members.retain(|m| kept_set.contains(m));
                found[k]
                    .triangles
                    .retain(|&t| kept_set.contains(&(planar + t)));
                k += 1;
            }
        }
        if !changed {
            return freed;
        }
    }
}

/// A neighbourhood that is `thin` does not cross the short end of a thin facet: it leaves a unit by an edge at least this
/// share of the longest edge of the two or not at all. A strip of a fine tessellated fillet is a hundred times as long as
/// it is wide, and across its end is the next surface, with another axis, that no one cylinder fits with it; a quarter
/// is an aspect of 4:1, past the 3:1 of the triangles of an even mesh (found flat from an eighth to a half).
const THIN_LINK: f64 = 0.25;

/// Whether a unit has a short end: a triangle with an edge under [`THIN_LINK`] of its longest.
fn is_thin(units: &Units, u: u32) -> bool {
    let cx = units.cx;
    let mut thin = false;
    units.each_triangle(u, |t| {
        let mut edges = [0.0f64; 3];
        for (side, edge) in edges.iter_mut().enumerate() {
            let [a, b] = cx.topology.edges[cx.topology.sides[t as usize][side].0 as usize];
            *edge = norm(sub(cx.positions[a as usize], cx.positions[b as usize]));
        }
        let longest = edges.iter().copied().fold(0.0, f64::max);
        thin |= edges.iter().any(|&e| e < THIN_LINK * longest);
    });
    thin
}

/// The longest edge of the triangles of a unit.
fn longest(units: &Units, u: u32) -> f64 {
    let cx = units.cx;
    let mut longest = 0.0f64;
    units.each_triangle(u, |t| {
        for side in 0..3 {
            let [a, b] = cx.topology.edges[cx.topology.sides[t as usize][side].0 as usize];
            longest = longest.max(norm(sub(
                cx.positions[a as usize],
                cx.positions[b as usize],
            )));
        }
    });
    longest
}

/// The longest edge that the units `u` and `o` share.
fn link(units: &Units, u: u32, o: u32) -> f64 {
    let cx = units.cx;
    let mut longest = 0.0f64;
    units.each_triangle(u, |t| {
        for side in 0..3 {
            let e = cx.topology.sides[t as usize][side].0 as usize;
            let [x, y] = cx.topology.edge_triangles[e];
            if units.of(x) == o || units.of(y) == o {
                let [a, b] = cx.topology.edges[e];
                longest = longest.max(norm(sub(
                    cx.positions[a as usize],
                    cx.positions[b as usize],
                )));
            }
        }
    });
    longest
}

/// The units within reach of `seed` through eligible units, about `size` triangles of them,
/// never across a crease (nor, if `thin`, across the short end of a thin facet).
fn neighbourhood(
    units: &Units,
    ok: &[bool],
    done: &[bool],
    seed: u32,
    size: usize,
    thin: bool,
) -> Vec<u32> {
    let mut group = vec![seed];
    let mut seen = std::collections::HashSet::new();
    seen.insert(seed);
    let mut triangles = weight(units, seed);
    let mut queue = VecDeque::from([seed]);
    let mut near = Vec::new();
    while let Some(u) = queue.pop_front() {
        if triangles >= size {
            break;
        }
        neighbours(units, u, &mut near);
        for &o in &near {
            if !ok[o as usize] || done[o as usize] || !seen.insert(o) {
                continue;
            }
            if dot(units.normal(u), units.normal(o)) < CREASE {
                continue;
            }
            if thin && link(units, u, o) < THIN_LINK * longest(units, u).max(longest(units, o)) {
                continue;
            }
            triangles += weight(units, o);
            group.push(o);
            queue.push_back(o);
        }
    }
    group
}

/// The corners, the middles, the normals and the weights of a group of units.
fn patch_of(units: &Units, group: &[u32]) -> Patch {
    let cx = units.cx;
    let mut vertices: Vec<u32> = Vec::new();
    let mut middles = Vec::with_capacity(group.len());
    let mut normals = Vec::with_capacity(group.len());
    let mut weights = Vec::with_capacity(group.len());
    let mut own = Vec::new();
    let mut per_unit: Vec<Vec<u32>> = Vec::with_capacity(group.len());
    for &u in group {
        corners_of(units, u, &mut own);
        let n = own.len() as f64;
        middles.push(std::array::from_fn(|i| {
            own.iter()
                .map(|&v| cx.positions[v as usize][i])
                .sum::<f64>()
                / n
        }));
        normals.push(units.normal(u));
        weights.push(weight(units, u) as f64);
        vertices.extend_from_slice(&own);
        per_unit.push(own.clone());
    }
    vertices.sort_unstable();
    vertices.dedup();
    let corners = per_unit
        .iter()
        .map(|list| {
            list.iter()
                .map(|v| vertices.binary_search(v).expect("a corner of the group"))
                .collect()
        })
        .collect();
    Patch {
        points: vertices.iter().map(|&v| cx.positions[v as usize]).collect(),
        middles,
        normals,
        weights,
        corners,
    }
}

/// How far the corners of the patch are from the plane that fits it best, at the most.
fn plane_spread(patch: &Patch) -> f64 {
    let mean = patch.mean();
    let mut cov = [[0.0; 3]; 3];
    for &x in &patch.points {
        let d = sub(x, mean);
        for i in 0..3 {
            for j in 0..3 {
                cov[i][j] += d[i] * d[j];
            }
        }
    }
    let normal = unit(smallest_eigenvector(cov));
    patch
        .points
        .iter()
        .map(|&x| dot(sub(x, mean), normal).abs())
        .fold(0.0, f64::max)
}

/// Does a plane fit the patch within `limit`? Then it is flat as far as the file can tell, and
/// the planar recognition owns it.
fn flat(patch: &Patch, limit: f64) -> bool {
    plane_spread(patch) <= limit
}

/// `family` fitted to a patch, trimmed of what does not belong to it: a neighbourhood that is
/// across the end of a surface has corners of the next one, which pull the fit off. The surface
/// is fitted, the corners that are far from it (more than the limit and three times the median)
/// are left out, and it is fitted again to the rest; it is kept if most of the corners are within
/// `limit` of it. `quick` is the rough schedule of [`refine_with`], made for neighbourhoods that are no surface;
/// `across_end` says that the patch is the small neighbourhood, taken across the end of a surface.
fn fit_family(
    patch: &Patch,
    family: Family,
    limit: f64,
    work: &mut u64,
    quick: bool,
    across_end: bool,
) -> Option<Surface> {
    if patch.points.len() < 7 {
        return None;
    }
    let (start, kept) = patch.start(family)?;
    let mut points = patch.points_of(&kept);
    if points.len() < 7 {
        return None;
    }
    // A first guess that is nowhere near most of the corners is not worth fitting: the guess of
    // a surface that is there is off by a tenth of the size of the patch at the most.
    let extent = {
        let mean = patch.mean();
        points
            .iter()
            .map(|&x| norm(sub(x, mean)))
            .fold(0.0, f64::max)
    };
    let mut off: Vec<f64> = points.iter().map(|&x| start.distance(x).abs()).collect();
    off.sort_by(f64::total_cmp);
    if off[off.len() / 2] > PRESCREEN * extent {
        return None;
    }
    let mut fit = refine_with(&points, start, limit, work, quick)?;
    for round in 0..2 {
        let mut residuals: Vec<f64> = points.iter().map(|&x| fit.distance(x).abs()).collect();
        residuals.sort_by(f64::total_cmp);
        let median = residuals[residuals.len() / 2];
        let far = match family {
            Family::Cylinder if !across_end => Some(FIRST_MEDIAN_LIMITS_CYLINDER),
            Family::Sphere | Family::Torus => Some(FIRST_MEDIAN_LIMITS),
            Family::Cylinder | Family::Cone => None,
        };
        if round == 0 && far.is_some_and(|far| median > far * limit) {
            return None;
        }
        let cut = (3.0 * median).max(2.0 * limit);
        let kept: Vec<[f64; 3]> = points
            .iter()
            .copied()
            .filter(|&x| fit.distance(x).abs() <= cut)
            .collect();
        if kept.len() < 7 || kept.len() == points.len() {
            break;
        }
        points = kept;
        fit = refine_with(&points, fit, limit, work, quick)?;
    }
    let near = patch
        .points
        .iter()
        .filter(|&&x| fit.distance(x).abs() <= limit)
        .count();
    (near as f64 >= MIN_SHARE * patch.points.len() as f64 && near >= 7).then_some(fit)
}

/// Is the middle of a facet as near the surface as the middle of a facet of it can be? A
/// facet lies inside the surface by its sag, which for a facet that spans a quarter of a
/// turn is a twentieth of the radius: a fit that passes through the corners of long facets
/// and is a dozen radii away from their middles is not the surface they are the facets of.
fn sag_ok(surface: &Surface, middle: [f64; 3]) -> bool {
    surface.distance(middle).abs() <= MAX_SAG * sag_radius(surface, middle)
}

/// The radius that a facet's sag is judged against where `middle` is: the radius of a cylinder or
/// a sphere, the minor radius of a torus, the distance from the axis along the slant of a cone.
fn sag_radius(surface: &Surface, middle: [f64; 3]) -> f64 {
    let p = &surface.p;
    match surface.family {
        Family::Cylinder => p[6],
        Family::Sphere => p[3],
        Family::Torus => p[7],
        Family::Cone => {
            let a = surface.axis();
            let d = sub(middle, [p[3], p[4], p[5]]);
            let h = dot(d, a);
            let rho = norm([d[0] - h * a[0], d[1] - h * a[1], d[2] - h * a[2]]);
            rho / p[6].cos().max(0.05)
        }
    }
}

/// Could the surface be one a designer drew? Not a radius smaller than [`MIN_RADIUS_LIMITS`] boundary
/// limits (`limit`), nor a cone that is a cylinder or a plane, nor one that its own corners are
/// typically far from (see [`TYPICAL`]), nor one that the patch does not turn round by [`MIN_TURN`] (see [`turns`]).
fn plausible(surface: &Surface, patch: &Patch, tolerance: f64, limit: f64) -> bool {
    plausible_with(surface, patch, tolerance, limit, true)
}

/// [`plausible`], and without the turn of the patch when not `turned`: a neighbourhood that is too small to turn
/// by [`MIN_TURN`] (a finer mesh has smaller facets, and a few dozen of them are a speck of a big fillet) is
/// made bigger by the seed, and only what is left to judge is the rest.
fn plausible_with(
    surface: &Surface,
    patch: &Patch,
    tolerance: f64,
    limit: f64,
    turned: bool,
) -> bool {
    let mut off: Vec<f64> = patch
        .points
        .iter()
        .map(|&x| surface.distance(x).abs())
        .collect();
    off.sort_by(f64::total_cmp);
    if off[off.len() / 2] > TYPICAL * tolerance {
        return false;
    }
    let p = &surface.p;
    match surface.family {
        Family::Cylinder => {
            p[6] >= MIN_RADIUS_LIMITS * limit && (!turned || turns(surface, patch, limit))
        }
        Family::Sphere => p[3] >= MIN_RADIUS_LIMITS * limit,
        Family::Cone => {
            let half = p[6].abs();
            (0.026..=1.48).contains(&half) && (!turned || turns(surface, patch, limit))
        }
        Family::Torus => {
            p[7] >= MIN_RADIUS_LIMITS * limit
                && p[6] > 0.0
                && (!turned
                    || (turn_about(surface, patch) >= MIN_TURN
                        && profile_turn(surface, patch) >= MIN_TURN))
        }
    }
}

/// Where strips of tube may be tori (`Regions::thin_tori`): a torus that turns by less than [`MIN_TURN`] about its axis
/// is one a designer drew when it is a ring, its tube turns as much as a fillet does, and every corner of the patch is
/// on it to the rounding of the numbers (`Regions::noise`). A strip that short has too few turns to be told from a tube
/// that is not one by anything but that: the fits of the cases that do turn are off by tens of times that.
fn plausible_thin(
    surface: &Surface,
    patch: &Patch,
    tolerance: f64,
    limit: f64,
    regions: &Regions,
) -> bool {
    regions.thin_tori.is_some()
        && surface.family == Family::Torus
        && is_a_ring(surface)
        && plausible_with(surface, patch, tolerance, limit, false)
        && profile_turn(surface, patch) >= MIN_TURN
        && patch
            .points
            .iter()
            .all(|&x| surface.distance(x).abs() <= regions.noise)
}

/// Does the patch bend like a surface that was drawn: round its axis by [`MIN_TURN`], or by less when no plane within
/// [`GENTLE_SAG_LIMITS`] limits of its corners fits it (the whole face of a big fillet turns by little).
fn turns(surface: &Surface, patch: &Patch, limit: f64) -> bool {
    turn_about(surface, patch) >= MIN_TURN || !flat(patch, GENTLE_SAG_LIMITS * limit)
}

/// How far round its axis the corners of the patch go (radians).
fn turn_about(surface: &Surface, patch: &Patch) -> f64 {
    let axis = surface.axis();
    let (u, v) = frame_of(axis);
    let origin = match surface.family {
        Family::Sphere => [surface.p[0], surface.p[1], surface.p[2]],
        _ => [surface.p[3], surface.p[4], surface.p[5]],
    };
    angular_span(
        patch
            .points
            .iter()
            .map(|&x| {
                let d = sub(x, origin);
                dot(d, v).atan2(dot(d, u))
            })
            .collect(),
    )
}

/// How far round the tube of a torus the corners go (radians).
fn profile_turn(surface: &Surface, patch: &Patch) -> f64 {
    let p = &surface.p;
    let axis = surface.axis();
    let centre = [p[3], p[4], p[5]];
    angular_span(
        patch
            .points
            .iter()
            .map(|&x| {
                let d = sub(x, centre);
                let h = dot(d, axis);
                let rho = norm([d[0] - h * axis[0], d[1] - h * axis[1], d[2] - h * axis[2]]);
                h.atan2(rho - p[6])
            })
            .collect(),
    )
}

/// The smallest arc of the circle that holds all of the angles.
pub(crate) fn angular_span(mut angles: Vec<f64>) -> f64 {
    if angles.len() < 2 {
        return 0.0;
    }
    angles.sort_by(f64::total_cmp);
    let mut widest = angles[0] + std::f64::consts::TAU - angles[angles.len() - 1];
    for w in angles.windows(2) {
        widest = widest.max(w[1] - w[0]);
    }
    std::f64::consts::TAU - widest
}

/// The faces found that are a torus or a sphere over strips of cones are taken apart, and their
/// units are given back with the family of the face, to be seeds of the next round closed to it.
/// The connected pieces of a face are fitted by cones, and a piece is a cone when every corner of
/// it is on the cone to the limit, the cone could be drawn (see [`plausible`]) and its facets are
/// off it by far less than they are off the face (see [`CONE_BEATS_ROUND`], [`CONE_SAG`]); the face
/// goes when [`CONE_SHARE`] of its triangles are in such pieces.
fn take_apart_cones(
    units: &Units,
    found: &mut Vec<Found>,
    (done, taken): (&mut [bool], &mut [bool]),
    limit: f64,
    work: &mut u64,
) -> Vec<(u32, Family)> {
    let planar = units.planar;
    let mut given_back = Vec::new();
    let mut k = 0;
    while k < found.len() {
        let family = match found[k].surface.kind() {
            crate::curved::Kind::Torus => Family::Torus,
            crate::curved::Kind::Sphere => Family::Sphere,
            _ => {
                k += 1;
                continue;
            }
        };
        let members: Vec<u32> = found[k]
            .members
            .iter()
            .copied()
            .chain(found[k].triangles.iter().map(|&t| planar + t))
            .collect();
        let surface = found[k].surface.clone();
        if !is_cones(units, &members, &|x| surface.distance(x), limit, work) {
            k += 1;
            continue;
        }
        for &u in &members {
            done[u as usize] = false;
            taken[u as usize] = false;
            given_back.push((u, family));
        }
        found.swap_remove(k);
    }
    given_back
}

/// Are the units `members` mostly strips of cones, whose facets are off the surface that `round`
/// measures from by far more than they are off the cone?
fn is_cones(
    units: &Units,
    members: &[u32],
    round: &dyn Fn([f64; 3]) -> f64,
    limit: f64,
    work: &mut u64,
) -> bool {
    let cx = units.cx;
    let mut cones = 0;
    for piece in pieces_of(units, members) {
        let weight = weights_of(units, &piece);
        if weight < MIN_TRIANGLES {
            continue;
        }
        let patch = patch_of(units, &piece);
        let Some(cone) = fit_family(&patch, Family::Cone, limit, work, true, false) else {
            continue;
        };
        let mut own = Vec::new();
        let on_it = piece.iter().all(|&u| {
            corners_of(units, u, &mut own);
            own.iter()
                .all(|&v| cone.distance(cx.positions[v as usize]).abs() <= limit)
        });
        if !on_it || !plausible(&cone, &patch, cx.tolerance, limit) {
            continue;
        }
        let (mut off_cone, mut off_round, mut sag) = (0.0f64, 0.0f64, 0.0f64);
        for &u in &piece {
            corners_of(units, u, &mut own);
            let middle = middle_of(cx, &own);
            let off = cone.distance(middle).abs();
            off_cone = off_cone.max(off);
            off_round = off_round.max(round(middle).abs());
            sag = sag.max(off / sag_radius(&cone, middle));
        }
        if off_cone <= CONE_BEATS_ROUND * off_round && sag <= CONE_SAG {
            cones += weight;
        }
    }
    cones as f64 >= CONE_SHARE * weights_of(units, members) as f64
}

/// The connected pieces of `members`, units that share an edge being connected.
fn pieces_of(units: &Units, members: &[u32]) -> Vec<Vec<u32>> {
    let mut left: std::collections::HashSet<u32> = members.iter().copied().collect();
    let mut pieces = Vec::new();
    let mut near = Vec::new();
    for &first in members {
        if !left.remove(&first) {
            continue;
        }
        let mut piece = vec![first];
        let mut at = 0;
        while at < piece.len() {
            neighbours(units, piece[at], &mut near);
            at += 1;
            for &o in &near {
                if left.remove(&o) {
                    piece.push(o);
                }
            }
        }
        pieces.push(piece);
    }
    pieces
}

/// Takes the units round `group` whose corners are on `surface` and that face the way it does,
/// fitting it again as the group grows. Returns the units of the group.
fn grow(
    units: &Units,
    ok: &[bool],
    done: &[bool],
    group: Vec<u32>,
    mut surface: Surface,
    limit: f64,
    work: &mut u64,
) -> Vec<u32> {
    let cx = units.cx;
    let mut member = std::collections::HashSet::new();
    member.extend(group.iter().copied());
    let mut members = group;
    let mut frontier: VecDeque<u32> = members.iter().copied().collect();
    let mut last_fit = weights_of(units, &members);
    let mut near = Vec::new();
    let mut own = Vec::new();
    while let Some(u) = frontier.pop_front() {
        neighbours(units, u, &mut near);
        for &o in &near {
            if !ok[o as usize] || done[o as usize] || member.contains(&o) {
                continue;
            }
            corners_of(units, o, &mut own);
            if !own
                .iter()
                .all(|&v| surface.distance(cx.positions[v as usize]).abs() <= limit)
            {
                continue;
            }
            let middle = middle_of(cx, &own);
            if dot(units.normal(o), surface.normal(middle)).abs() < FACING
                || !sag_ok(&surface, middle)
            {
                continue;
            }
            member.insert(o);
            members.push(o);
            frontier.push_back(o);
        }
        let size = weights_of(units, &members);
        if size as f64 >= REFIT_GROWTH * last_fit as f64 {
            last_fit = size;
            let patch = patch_of(units, &members);
            if let Some(better) = refine(&patch.points, surface, limit, work) {
                let worst = patch
                    .points
                    .iter()
                    .map(|&x| better.distance(x).abs())
                    .fold(0.0, f64::max);
                if worst <= limit {
                    surface = better;
                }
            }
        }
    }
    members
}

fn weights_of(units: &Units, members: &[u32]) -> usize {
    members.iter().map(|&u| weight(units, u)).sum()
}

/// The last fit of the units found, and the checks that make them a surface: enough triangles,
/// every corner inside the surface within the tolerance and every corner on its boundary within
/// the limit, the facets all on one side of it, and a surface that does not go all the way round
/// its axis. `None` when it is not. A group that fails the checks of its corners only for a fringe is cut
/// and judged again (see [`tighten`]).
fn settle(
    units: &Units,
    around: &Around,
    members: Vec<u32>,
    first: Surface,
    limit: f64,
    tolerance: f64,
    (work, strip): (&mut u64, bool),
) -> Option<Found> {
    settle_with(
        units,
        around,
        members,
        first,
        limit,
        tolerance,
        (work, strip),
        true,
    )
}

/// The corners of the units of `members` that every triangle round is in a unit of it.
fn inside_corners(
    units: &Units,
    around: &Around,
    members: &[u32],
    inside_unit: &std::collections::HashSet<u32>,
) -> Vec<u32> {
    let mut interior: Vec<u32> = Vec::new();
    let mut own = Vec::new();
    for &u in members {
        corners_of(units, u, &mut own);
        for &v in &own {
            // Inside the group when every triangle round the corner is in it.
            if around
                .triangles(v)
                .iter()
                .all(|&t| inside_unit.contains(&units.of(t)))
            {
                interior.push(v);
            }
        }
    }
    interior.sort_unstable();
    interior.dedup();
    interior
}

/// A torus whose ring is wider than its tube. The surface of one that is not crosses itself, and a face on it has a wire
/// that crosses itself for OpenCASCADE; a polish that takes the ring down to a point (a ring of half a micron round a tube
/// of three millimetres) has found a sphere, which fits with four numbers instead of eight, not a torus.
fn is_a_ring(surface: &Surface) -> bool {
    surface.family != Family::Torus || surface.p[6] > surface.p[7]
}

/// The surface fitted again to the corners inside a group alone, which are on it when it is a face (a corner on the border
/// may be the next surface's), and the units of the border that have a corner farther than [`INTERIOR`] tolerances
/// from it taken off, round after round. The fit of all the corners is pulled by the fringe: a cone of a millimetre
/// is five tolerances off at its inside corners, and a torus of thousands of facets is refused for one corner of
/// the neighbour's. `None` when more than [`MAX_FRINGE`] of the corners inside are off the surface (before or after the
/// fit), when the fit is a torus that is no ring (see [`is_a_ring`]), or when the cut takes more than that of the units.
#[allow(clippy::too_many_arguments)]
fn tighten(
    units: &Units,
    around: &Around,
    members: &[u32],
    surface: Surface,
    interior: &[u32],
    limit: f64,
    tolerance: f64,
    work: &mut u64,
) -> Option<(Vec<u32>, Surface)> {
    let cx = units.cx;
    let reach = (INTERIOR * tolerance.max(1e-9)).min(limit);
    let inner: Vec<[f64; 3]> = interior.iter().map(|&v| cx.positions[v as usize]).collect();
    let few_off = |s: &Surface| {
        let off = inner
            .iter()
            .filter(|&&x| s.distance(x).abs() > reach)
            .count();
        off as f64 <= MAX_FRINGE * inner.len() as f64
    };
    if !few_off(&surface) {
        return None;
    }
    let mut fit = surface;
    let mut now = cost(&fit, &inner, limit);
    for _ in 0..POLISH_ROUNDS {
        let next = lm(&inner, fit, limit, POLISH_STEPS, work)?;
        let after = cost(&next, &inner, limit);
        if after >= now {
            break;
        }
        let gain = now - after;
        fit = next;
        now = after;
        if gain < 1e-3 * now {
            break;
        }
    }
    if !few_off(&fit) || !is_a_ring(&fit) {
        return None;
    }
    let mut kept: std::collections::HashSet<u32> = members.iter().copied().collect();
    let mut own = Vec::new();
    loop {
        let mut gone = Vec::new();
        for &u in &kept {
            corners_of(units, u, &mut own);
            let on_border = own.iter().any(|&v| {
                around
                    .triangles(v)
                    .iter()
                    .any(|&t| !kept.contains(&units.of(t)))
            });
            if on_border
                && own
                    .iter()
                    .any(|&v| fit.distance(cx.positions[v as usize]).abs() > reach)
            {
                gone.push(u);
            }
        }
        if gone.is_empty() {
            break;
        }
        for u in gone {
            kept.remove(&u);
        }
        *work += kept.len() as u64;
        if (kept.len() as f64) < (1.0 - MAX_FRINGE) * members.len() as f64 {
            return None;
        }
    }
    let mut kept: Vec<u32> = kept.into_iter().collect();
    kept.sort_unstable();
    Some((kept, fit))
}

#[allow(clippy::too_many_arguments)]
fn settle_with(
    units: &Units,
    around: &Around,
    members: Vec<u32>,
    first: Surface,
    limit: f64,
    tolerance: f64,
    (work, strip): (&mut u64, bool),
    may_tighten: bool,
) -> Option<Found> {
    let cx = units.cx;
    let planar = units.planar;
    if weights_of(units, &members) < MIN_TRIANGLES {
        return None;
    }
    let patch = patch_of(units, &members);
    let surface = refine(&patch.points, first, limit, work)?;
    let worst = |s: &Surface| {
        patch
            .points
            .iter()
            .map(|&x| s.distance(x).abs())
            .fold(0.0, f64::max)
    };
    let surface = if worst(&surface) <= worst(&first) {
        surface
    } else {
        first
    };
    // A strip of tube is fitted in the numbers of the tube: `refine` slides along the flat valley between the radius of the ring
    // and where its centre is, and leaves corners off that the strip is on to the noise.
    let surface = if strip
        && cx.regions.thin_tori.is_some()
        && surface.family == Family::Torus
        && turn_about(&surface, &patch) < MIN_TURN
    {
        match crate::strip_tori::refine(&patch.points, surface.p, work) {
            Some(p)
                if worst(&Surface {
                    family: surface.family,
                    p,
                }) < worst(&surface) =>
            {
                Surface {
                    family: surface.family,
                    p,
                }
            }
            _ => surface,
        }
    } else {
        surface
    };
    // The corners inside the group: every triangle round them is in it.
    let mut inside_unit = std::collections::HashSet::new();
    inside_unit.extend(members.iter().copied());
    let interior = inside_corners(units, around, &members, &inside_unit);
    let corners_off = interior.len() >= 10
        && interior.iter().any(|&v| {
            surface.distance(cx.positions[v as usize]).abs() > INTERIOR * tolerance.max(1e-9)
        });
    if may_tighten
        && (worst(&surface) > limit || corners_off)
        && interior.len() >= FIT_CORNERS_PER_NUMBER * MAX_PARAMETERS
        && let Some((kept, tight)) = tighten(
            units, around, &members, surface, &interior, limit, tolerance, work,
        )
    {
        return settle_with(
            units,
            around,
            kept,
            tight,
            limit,
            tolerance,
            (work, strip),
            false,
        );
    }
    let drawn = plausible(&surface, &patch, tolerance, limit)
        || (strip && plausible_thin(&surface, &patch, tolerance, limit, cx.regions));
    if worst(&surface) > limit || !drawn || corners_off {
        return None;
    }
    let mut own = Vec::new();
    // The surface must not go all the way round its axis (see [`MAX_TURN`]), except a cylinder that is a ring: the wall
    // of a hole or a pin that the march did not find, in one piece and with no corner where its rim touches itself (two
    // halves that only meet at the far side are no face for `brep`, and are found each by itself).
    if turn_about(&surface, &patch) > MAX_TURN
        && (surface.family != Family::Cylinder || {
            let (pieces, _, pinched) = outline_of(cx, &members, units);
            pieces != 1 || pinched != 0
        })
    {
        return None;
    }
    // A polygon is no round surface: two flat facets that touch turn by 30 degrees at most
    // (`cylinder.rs` takes the same, so that a ten-sided prism stays a prism).
    let mut near = Vec::new();
    for &u in &members {
        if u >= planar {
            continue;
        }
        neighbours(units, u, &mut near);
        if near.iter().any(|&o| {
            o < planar
                && inside_unit.contains(&o)
                && dot(units.normal(u), units.normal(o)) < MAX_FACET_COS
        }) {
            return None;
        }
    }
    // Which side of the surface the facets are on, all the same.
    let mut outward = 0;
    for &u in &members {
        corners_of(units, u, &mut own);
        let middle = middle_of(cx, &own);
        if !sag_ok(&surface, middle) {
            return None;
        }
        if dot(units.normal(u), surface.normal(middle)) > 0.0 {
            outward += 1;
        }
    }
    if outward != 0 && outward != members.len() {
        return None;
    }
    let concave = outward == 0;
    let mut regions: Vec<u32> = Vec::new();
    let mut triangles: Vec<u32> = Vec::new();
    for &u in &members {
        if u < planar {
            regions.push(u);
        } else {
            triangles.push(u - planar);
        }
    }
    regions.sort_unstable();
    triangles.sort_unstable();
    Some(Found {
        members: regions,
        triangles,
        surface: curved_of(&surface, &patch, concave, limit),
        rings: Vec::new(),
        sides: Vec::new(),
        crossed: Vec::new(),
    })
}

/// The units of `members` whose edges on the boundary are all within what a chord may be off
/// `surface` (the middle of the edge, as far as [`crate::chords::chord_limit_over`] allows for the
/// sag of the facets, with the cap that goes with `base`), after the ones that are not are taken off in rounds: each
/// round leaves a new boundary. `None` when too little is left.
fn peel(
    units: &Units,
    free: &dyn Fn(u32) -> bool,
    mut members: Vec<u32>,
    distance: &dyn Fn([f64; 3]) -> f64,
    limit: f64,
    base: f64,
) -> Option<Vec<u32>> {
    let cx = units.cx;
    // What was taken off in an earlier round is loose for the rounds after it.
    let mut taken_off = std::collections::HashSet::new();
    loop {
        if weights_of(units, &members) < MIN_TRIANGLES {
            return None;
        }
        let mut inside = std::collections::HashSet::new();
        for &u in &members {
            units.each_triangle(u, |t| {
                inside.insert(t);
            });
        }
        let sag = inside
            .iter()
            .map(|&t| {
                let c = cx.triangles[t as usize].map(|v| cx.positions[v as usize]);
                let m: [f64; 3] = std::array::from_fn(|i| (c[0][i] + c[1][i] + c[2][i]) / 3.0);
                distance(m).abs()
            })
            .fold(0.0f64, f64::max);
        let allowed = crate::chords::chord_limit_over(limit, base, sag);
        let mut bad = std::collections::HashSet::new();
        for &u in &members {
            let mut off = false;
            units.each_triangle(u, |t| {
                let c = cx.triangles[t as usize];
                for side in 0..3 {
                    let e = cx.topology.sides[t as usize][side].0 as usize;
                    let [x, y] = cx.topology.edge_triangles[e];
                    let other = if x == t { y } else { x };
                    // Only the edges that end against loose triangles are chords for sure: against a
                    // flat face or another surface found, `brep` has the circle or the line.
                    let beside = units.of(other);
                    if inside.contains(&other) || !(free(beside) || taken_off.contains(&beside)) {
                        continue;
                    }
                    let (a, b) = (
                        cx.positions[c[side] as usize],
                        cx.positions[c[(side + 1) % 3] as usize],
                    );
                    let middle: [f64; 3] = std::array::from_fn(|i| (a[i] + b[i]) / 2.0);
                    off |= distance(middle).abs() > allowed;
                }
            });
            if off {
                bad.insert(u);
            }
        }
        if bad.is_empty() {
            return Some(members);
        }
        members.retain(|u| !bad.contains(u));
        taken_off.extend(bad);
    }
}

/// The most rounds of giving back a corner or a piece that [`mended`] makes of one face.
const MENDS: usize = 8;

/// A face found by fitting whose single rim loop touches itself at a corner, or that is in more than one piece, is no
/// outline for `brep` (one piece, one loop, no pinched corner: `brep::outline_count`) and goes back to triangles whole:
/// a torus of eight hundred facets was lost to one corner where two of its tips meet. What hangs on by a corner or off
/// the main piece is given back instead (see [`mended`]); a face with a hole or two loops is not touched (`brep` takes
/// some of them as they are), nor one whose outline cannot be made clean.
pub(crate) fn mend_outlines(cx: &Context, found: &mut [Found], taken: &mut [bool]) {
    let planar = cx.regions.planes.len() as u32;
    let units = Units { cx, planar };
    let around = Around::new(cx);
    for g in found
        .iter_mut()
        .filter(|g| g.rings.is_empty() && g.sides.is_empty())
    {
        let all: Vec<u32> = g
            .members
            .iter()
            .copied()
            .chain(g.triangles.iter().map(|&t| planar + t))
            .collect();
        let Some(kept) = mended(&units, &around, &all) else {
            continue;
        };
        for &u in all.iter().filter(|u| !kept.contains(u)) {
            taken[u as usize] = false;
        }
        g.members = kept.iter().copied().filter(|&u| u < planar).collect();
        g.triangles = kept
            .iter()
            .filter(|&&u| u >= planar)
            .map(|&u| u - planar)
            .collect();
    }
}

/// The units of a face that are left when what makes its outline unclean is given back, or `None` when the outline is
/// clean already, cannot be made clean, or less than [`MIN_TRIANGLES`] is left. Round after round (at most [`MENDS`]):
/// of several pieces only the biggest stays, and at a corner where the rim touches itself only the biggest of the fans
/// of triangles that meet there (ties to the lowest triangle).
fn mended(units: &Units, around: &Around, all: &[u32]) -> Option<Vec<u32>> {
    let cx = units.cx;
    // One loop round the rim as it is: with two (a hole, or the two rings of a pin or a hole that goes all the way
    // round, which `brep` takes as they are, and which thin to nothing if they are cut) it is left alone.
    if outline_of(cx, all, units).1 != 1 {
        return None;
    }
    let mut kept = all.to_vec();
    for _ in 0..MENDS {
        let pieces = pieces_of(units, &kept);
        if pieces.len() > 1 {
            kept = pieces
                .into_iter()
                .max_by_key(|p| (weights_of(units, p), std::cmp::Reverse(p[0])))
                .expect("a piece");
            continue;
        }
        let triangles: std::collections::HashSet<u32> = kept
            .iter()
            .flat_map(|&u| {
                let mut own = Vec::new();
                units.each_triangle(u, |t| own.push(t));
                own
            })
            .collect();
        let mut corners: Vec<u32> = triangles
            .iter()
            .flat_map(|&t| cx.triangles[t as usize])
            .collect();
        corners.sort_unstable();
        corners.dedup();
        let mut give: Vec<u32> = Vec::new();
        for v in corners {
            // The fans of the face at the corner: its triangles joined through the edges that run from it.
            let mut left: Vec<u32> = around
                .triangles(v)
                .iter()
                .copied()
                .filter(|t| triangles.contains(t))
                .collect();
            left.sort_unstable();
            let mut fans: Vec<Vec<u32>> = Vec::new();
            while let Some(first) = left.pop() {
                let mut fan = vec![first];
                let mut at = 0;
                while at < fan.len() {
                    let t = fan[at];
                    at += 1;
                    let (joined, rest): (Vec<u32>, Vec<u32>) = left.iter().partition(|&&o| {
                        cx.triangles[t as usize]
                            .iter()
                            .any(|&w| w != v && cx.triangles[o as usize].contains(&w))
                    });
                    fan.extend(joined);
                    left = rest;
                }
                fans.push(fan);
            }
            fans.sort_by_key(|f| (std::cmp::Reverse(f.len()), f.iter().copied().min()));
            for fan in fans.iter().skip(1) {
                give.extend(fan.iter().map(|&t| units.of(t)));
            }
        }
        if give.is_empty() {
            let clean = outline_of(cx, &kept, units) == (1, 1, 0);
            let enough = weights_of(units, &kept) >= MIN_TRIANGLES;
            // A strip a few tens of deviations wide is no face the file can hold (`chords::THIN_DEVIATIONS`).
            let wide =
                width_of(cx, &kept, units) >= THIN_DEVIATIONS * cx.regions.boundary_tolerance;
            return (clean && enough && wide && kept.len() < all.len()).then_some(kept);
        }
        kept.retain(|u| !give.contains(u));
    }
    None
}

/// The triangles of the units, as a list and as a set.
fn triangle_set(units: &Units, list: &[u32]) -> (Vec<u32>, std::collections::HashSet<u32>) {
    let mut set = std::collections::HashSet::new();
    let mut triangles = Vec::new();
    for &u in list {
        units.each_triangle(u, |t| {
            set.insert(t);
            triangles.push(t);
        });
    }
    (triangles, set)
}

/// The pieces, rim loops and pinched corners of the units (`brep::outline_parts`).
fn outline_of(cx: &Context, list: &[u32], units: &Units) -> (usize, usize, usize) {
    let (triangles, set) = triangle_set(units, list);
    crate::brep::outline_parts(cx.topology, &triangles, |t| set.contains(&t))
}

/// How wide the units are: twice their area over the length of their rim, as `brep` judges a curved face thin.
fn width_of(cx: &Context, list: &[u32], units: &Units) -> f64 {
    let (triangles, set) = triangle_set(units, list);
    let (mut area, mut rim) = (0.0, 0.0);
    for &t in &triangles {
        let [a, b, c] = cx.triangles[t as usize].map(|v| cx.positions[v as usize]);
        area += norm(cross(sub(b, a), sub(c, a))) / 2.0;
        for (side, _) in cx.triangles[t as usize].iter().enumerate() {
            let e = cx.topology.sides[t as usize][side].0 as usize;
            let [x, y] = cx.topology.edge_triangles[e];
            if !set.contains(if x == t { &y } else { &x }) {
                let [p, q] = cx.topology.edges[e];
                rim += norm(sub(cx.positions[p as usize], cx.positions[q as usize]));
            }
        }
    }
    if rim > 0.0 {
        2.0 * area / rim
    } else {
        f64::INFINITY
    }
}

/// The triangles that have each corner: `list[start[v]..start[v + 1]]`.
struct Around {
    start: Vec<usize>,
    list: Vec<u32>,
}

impl Around {
    fn new(cx: &Context) -> Self {
        let vertices = cx.positions.len();
        let mut start = vec![0usize; vertices + 1];
        for corners in cx.triangles {
            for &v in corners {
                start[v as usize + 1] += 1;
            }
        }
        for v in 0..vertices {
            start[v + 1] += start[v];
        }
        let mut cursor = start.clone();
        let mut list = vec![0u32; start[vertices]];
        for (t, corners) in cx.triangles.iter().enumerate() {
            for &v in corners {
                list[cursor[v as usize]] = t as u32;
                cursor[v as usize] += 1;
            }
        }
        Around { start, list }
    }

    fn triangles(&self, v: u32) -> &[u32] {
        &self.list[self.start[v as usize]..self.start[v as usize + 1]]
    }
}

/// How far from the surface of a bigger piece the corners of a smaller one may be, in boundary limits, for the two to be
/// tried as one surface. The pieces of one fillet that were found strip by strip are fits of a few facets each, whose
/// numbers are only as good as a short arc lets them be: across 3,004 neighbouring pairs of the reference CAD parts (medium
/// mesh) the corners of the smaller of two pieces of one true face are 5 limits from the other's surface at the median and
/// 10 at three in four, and those of two different faces 300 at the tenth part. The fit of the two together is what judges.
const MERGE_SCREEN: f64 = 50.0;

/// What merging pieces may cost in distance evaluations (counted, not timed): a third of what the search had.
const MERGE_WORK: u64 = MAX_WORK / 3;

/// The numbers of a cylinder or a torus as the fit has them, to start the fit of two pieces from.
fn surface_of(curved: &Curved) -> Option<Surface> {
    let mut p = [0.0; MAX_PARAMETERS];
    let family = match curved {
        Curved::Cylinder(c) => {
            p[..3].copy_from_slice(&c.axis);
            p[3..6].copy_from_slice(&c.origin);
            p[6] = c.radius;
            Family::Cylinder
        }
        Curved::Torus(t) => {
            p[..3].copy_from_slice(&t.axis);
            p[3..6].copy_from_slice(&t.centre);
            p[6] = t.major;
            p[7] = t.minor;
            Family::Torus
        }
        _ => return None,
    };
    Some(Surface { family, p })
}

/// Makes one surface of the neighbouring pieces of a cylinder or a torus that were found apart (a long fillet is fitted
/// strip by strip, each strip with numbers of its own, and `merge_cylinders` only joins pieces whose numbers agree to a few
/// tolerances): two neighbours of one kind (or a smaller cone, torus or sphere beside the bigger piece) are one face when a single surface fits the corners of both within the limit of
/// the boundary, and the facets, their sides and the way round are as for any surface found by fitting (see [`settle`]).
/// The surface of the bigger piece starts the fit; its triangles take the smaller one's. Returns how many were joined.
pub(crate) fn merge_fragments(
    mesh: &crate::Mesh,
    topology: &crate::topology::Topology,
    regions: &mut Regions,
) -> usize {
    let planar = regions.planes.len();
    let (limit, tolerance) = (regions.boundary_tolerance, regions.tolerance);
    if regions.curved.len() < 2 || limit <= 0.0 {
        return 0;
    }
    let positions: Vec<[f64; 3]> = mesh.vertices.iter().map(|v| v.map(f64::from)).collect();
    // How many triangles meet at each corner: a corner is inside a surface when all of them are in it.
    let mut meeting = vec![0u32; positions.len()];
    for corners in &mesh.triangles {
        for &v in corners {
            meeting[v as usize] += 1;
        }
    }
    let (mut work, mut joined) = (0u64, 0usize);
    let mut refused: std::collections::HashSet<(usize, usize, usize, usize)> = Default::default();
    'rounds: loop {
        let mut tris: Vec<Vec<u32>> = vec![Vec::new(); regions.curved.len()];
        for (t, &r) in regions.region_of.iter().enumerate() {
            if r != FREE && r as usize >= planar {
                tris[r as usize - planar].push(t as u32);
            }
        }
        let mut pairs = std::collections::BTreeSet::new();
        for (i, own) in tris.iter().enumerate() {
            for &t in own {
                for side in 0..3 {
                    let e = topology.sides[t as usize][side].0 as usize;
                    let [x, y] = topology.edge_triangles[e];
                    let r = regions.region_of[(if x == t { y } else { x }) as usize];
                    if r != FREE && r as usize >= planar && r as usize - planar != i {
                        let j = r as usize - planar;
                        pairs.insert((i.min(j), i.max(j)));
                    }
                }
            }
        }
        for (a, b) in pairs {
            let (big, small) = if tris[a].len() >= tris[b].len() {
                (a, b)
            } else {
                (b, a)
            };
            let key = (big, small, tris[big].len(), tris[small].len());
            let (c_big, c_small) = (&regions.curved[big], &regions.curved[small]);
            // A smaller piece of a fitted family that is not the bigger one's (a torus of a dozen facets of a
            // cylinder's rim: few facets fit every family) goes to the bigger surface as it is, when every corner
            // of it is on that surface and the facets lie as for any surface found by fitting: the numbers of
            // the bigger piece (the radius that a tangent fillet was made exact to) are not moved by a few facets.
            let mixed = c_big.kind() != c_small.kind();
            if refused.contains(&key)
                || mixed
                    && !matches!(
                        c_small,
                        Curved::Cone(_) | Curved::Torus(_) | Curved::Sphere(_)
                    )
                || c_big.concave() != c_small.concave()
            {
                continue;
            }
            let concave = c_big.concave();
            let Some(start) = surface_of(c_big) else {
                continue;
            };
            let corners_of_tris = |ts: &[u32]| -> Vec<u32> {
                let mut c: Vec<u32> = ts
                    .iter()
                    .flat_map(|&t| mesh.triangles[t as usize])
                    .collect();
                c.sort_unstable();
                c.dedup();
                c
            };
            let near = corners_of_tris(&tris[small])
                .iter()
                .all(|&v| start.distance(positions[v as usize]).abs() <= MERGE_SCREEN * limit);
            let union: Vec<u32> = tris[big].iter().chain(&tris[small]).copied().collect();
            let corners = corners_of_tris(&union);
            let fitted = near
                .then(|| {
                    let points: Vec<[f64; 3]> =
                        corners.iter().map(|&v| positions[v as usize]).collect();
                    let fit = if mixed {
                        start
                    } else {
                        refine(&points, start, limit, &mut work)?
                    };
                    let patch = Patch {
                        points,
                        middles: Vec::new(),
                        normals: Vec::new(),
                        weights: Vec::new(),
                        corners: Vec::new(),
                    };
                    let worst = patch
                        .points
                        .iter()
                        .map(|&x| fit.distance(x).abs())
                        .fold(0.0, f64::max);
                    (worst <= limit
                        && plausible(&fit, &patch, tolerance, limit)
                        && turn_about(&fit, &patch) <= MAX_TURN)
                        .then_some((fit, patch))
                })
                .flatten();
            let merged = fitted.filter(|(fit, _)| {
                // The corners inside the group are within the tolerance of the interior, and every facet is where a
                // facet of the surface is and on the side the pieces were.
                let mut inside = std::collections::HashMap::<u32, u32>::new();
                for &t in &union {
                    for &v in &mesh.triangles[t as usize] {
                        *inside.entry(v).or_insert(0) += 1;
                    }
                }
                let interior: Vec<u32> = inside
                    .iter()
                    .filter(|&(&v, &n)| n == meeting[v as usize])
                    .map(|(&v, _)| v)
                    .collect();
                (interior.len() < 10
                    || interior.iter().all(|&v| {
                        fit.distance(positions[v as usize]).abs() <= INTERIOR * tolerance.max(1e-9)
                    }))
                    && union.iter().all(|&t| {
                        let [p, q, r] = mesh.triangles[t as usize].map(|v| positions[v as usize]);
                        let middle: [f64; 3] = std::array::from_fn(|i| (p[i] + q[i] + r[i]) / 3.0);
                        let n = cross(sub(q, p), sub(r, p));
                        let side = dot(n, fit.normal(middle));
                        sag_ok(fit, middle) && (side < 0.0) == concave
                    })
            });
            match merged {
                Some((fit, patch)) => {
                    for &t in &tris[small] {
                        regions.region_of[t as usize] = (planar + big) as u32;
                    }
                    if !mixed {
                        regions.curved[big] = curved_of(&fit, &patch, concave, limit);
                    }
                    joined += 1;
                    continue 'rounds;
                }
                None => {
                    refused.insert(key);
                }
            }
            if work > MERGE_WORK {
                break 'rounds;
            }
        }
        break;
    }
    joined
}

/// The surface in the form the rest of the converter has.
fn curved_of(surface: &Surface, patch: &Patch, concave: bool, limit: f64) -> Curved {
    let p = &surface.p;
    let eps = limit / 4.0;
    let canonical = |a: [f64; 3]| axis_of(a).unwrap_or(a);
    let mean = patch.mean();
    match surface.family {
        Family::Cylinder => {
            let a = canonical(surface.axis());
            // The point of the axis nearest to the middle of the patch.
            let d = sub(mean, [p[3], p[4], p[5]]);
            let h = dot(d, a);
            let origin: [f64; 3] = std::array::from_fn(|i| p[3 + i] + h * a[i]);
            Curved::Cylinder(Cylinder {
                origin,
                axis: a,
                ref_dir: start_direction(a),
                radius: design(p[6], eps),
                concave,
            })
        }
        Family::Sphere => {
            let a = canonical([0.0, 0.0, 1.0]);
            Curved::Sphere(Sphere {
                centre: [p[0], p[1], p[2]],
                axis: a,
                ref_dir: start_direction(a),
                radius: design(p[3], eps),
                concave,
            })
        }
        Family::Cone => {
            let axis = surface.axis();
            let apex = [p[3], p[4], p[5]];
            // The height of the middle of the patch: the ring the file describes the cone by.
            let base = dot(sub(mean, apex), axis).max(0.0);
            Curved::Cone(Cone {
                apex,
                axis,
                ref_dir: start_direction(axis),
                half_angle: p[6].abs(),
                base,
                concave,
            })
        }
        Family::Torus => {
            let a = canonical(surface.axis());
            Curved::Torus(Torus {
                centre: [p[3], p[4], p[5]],
                axis: a,
                ref_dir: start_direction(a),
                major: design(p[6], eps),
                minor: design(p[7], eps),
                concave,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MeshBuilder;
    use crate::cylinder::build_context;
    use crate::planar::grow;
    use crate::testutil::{Tri, rounded_sector, turned};
    use crate::topology::Topology;
    use std::f64::consts::FRAC_PI_2;

    /// A small deterministic noise in `[-1, 1]`.
    fn noise(state: &mut u64) -> f64 {
        *state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((*state >> 33) as f64 / (1u64 << 31) as f64) * 2.0 - 1.0
    }

    /// Points of the surface at the parameters given, turned about `axis`.
    fn cloud(surface: &Surface, count: usize, seed: u64) -> Vec<[f64; 3]> {
        let mut state = seed;
        let axis = surface.axis();
        let (u, v) = frame_of(axis);
        let p = &surface.p;
        (0..count)
            .map(|_| {
                let angle = 0.9 * noise(&mut state);
                let along = 3.0 * noise(&mut state);
                let (s, c) = angle.sin_cos();
                let radial: [f64; 3] = std::array::from_fn(|i| c * u[i] + s * v[i]);
                match surface.family {
                    Family::Cylinder => {
                        std::array::from_fn(|i| p[3 + i] + radial[i] * p[6] + axis[i] * along)
                    }
                    Family::Sphere => {
                        let tilt = 0.5 * noise(&mut state);
                        let (st, ct) = tilt.sin_cos();
                        std::array::from_fn(|i| p[i] + p[3] * (ct * radial[i] + st * axis[i]))
                    }
                    Family::Cone => {
                        let (s0, c0) = p[6].sin_cos();
                        let h = 6.0 + along;
                        std::array::from_fn(|i| p[3 + i] + axis[i] * h + radial[i] * h * s0 / c0)
                    }
                    Family::Torus => {
                        let tube = FRAC_PI_2 * (1.0 + noise(&mut state)) / 2.0 + 0.2;
                        let (st, ct) = tube.sin_cos();
                        std::array::from_fn(|i| {
                            p[3 + i] + radial[i] * (p[6] + p[7] * ct) + axis[i] * p[7] * st
                        })
                    }
                }
            })
            .collect()
    }

    fn surface(family: Family, numbers: &[f64]) -> Surface {
        let mut p = [0.0; MAX_PARAMETERS];
        p[..numbers.len()].copy_from_slice(numbers);
        Surface { family, p }
    }

    /// The distance as it was written before the axis and the trigonometry of a surface were taken once for all the points
    /// measured against it: [`Ruler`] must give the same bits, not nearly the same.
    fn plain_distance(s: &Surface, x: [f64; 3]) -> f64 {
        let p = &s.p;
        let (a, d) = (s.axis(), sub(x, [p[3], p[4], p[5]]));
        let h = dot(d, a);
        let radial = norm([d[0] - h * a[0], d[1] - h * a[1], d[2] - h * a[2]]);
        match s.family {
            Family::Sphere => norm(sub(x, [p[0], p[1], p[2]])) - p[3],
            Family::Cylinder => radial - p[6],
            Family::Cone => {
                let (sin, cos) = p[6].sin_cos();
                radial * cos - h * sin
            }
            Family::Torus => {
                let e = radial - p[6];
                (e * e + h * h).sqrt() - p[7]
            }
        }
    }

    #[test]
    fn a_distance_from_a_ruler_has_the_same_bits_as_the_formula_for_every_surface_and_its_neighbours()
     {
        for size in [0.1, 1.0, 10.0] {
            let at = |x: [f64; 3]| x.map(|v| v * size);
            let truth = [
                surface(
                    Family::Cylinder,
                    &[0.3, -0.5, 0.8, 5.0, 2.0, 1.0, 1.7].map(|v| v * size),
                ),
                surface(Family::Sphere, &[2.0, -1.0, 3.0, 2.5].map(|v| v * size)),
                surface(Family::Cone, &[0.1, 0.2, 1.0, 1.0, 2.0, 3.0, 0.6]),
                surface(
                    Family::Torus,
                    &[-0.4, 0.2, 0.9, 1.0, 2.0, 3.0, 4.0, 0.5].map(|v| v * size),
                ),
            ];
            let mut state = 99;
            for s in truth {
                // the cone has the angle as it is, and its point and axis as the others have them
                let mut s = s;
                if s.family == Family::Cone {
                    s.p[..6].iter_mut().for_each(|v| *v *= size);
                }
                // on the surface, and off it by noise and by a good deal
                let points: Vec<[f64; 3]> = cloud(&s, 40, 5)
                    .into_iter()
                    .map(|x| {
                        std::array::from_fn(|i| x[i] + at([0.3, 0.3, 0.3])[i] * noise(&mut state))
                    })
                    .collect();
                let mut surfaces = vec![s];
                for k in 0..s.parameters() {
                    let mut up = s;
                    up.p[k] += 1e-6 * (1.0 + s.p[k].abs());
                    surfaces.push(up);
                }
                for surface in surfaces {
                    let ruler = surface.ruler();
                    for &x in &points {
                        let plain = plain_distance(&surface, x).to_bits();
                        assert_eq!(surface.distance(x).to_bits(), plain, "{:?}", surface.family);
                        assert_eq!(ruler.distance(x).to_bits(), plain, "{:?}", surface.family);
                    }
                }
            }
        }
    }

    #[test]
    fn the_least_squares_fit_finds_each_surface_from_a_guess_that_is_off() {
        let truth = [
            surface(Family::Cylinder, &[0.3, -0.5, 0.8, 5.0, 2.0, 1.0, 1.7]),
            surface(Family::Sphere, &[2.0, -1.0, 3.0, 2.5]),
            surface(Family::Cone, &[0.1, 0.2, 1.0, 1.0, 2.0, 3.0, 0.6]),
            surface(Family::Torus, &[-0.4, 0.2, 0.9, 1.0, 2.0, 3.0, 4.0, 0.5]),
        ];
        for (k, truth) in truth.iter().enumerate() {
            let points = cloud(truth, 200, 7 + k as u64);
            // The cloud is on the surface to rounding.
            for &x in &points {
                assert!(truth.distance(x).abs() < 1e-9, "{:?}", truth.family);
            }
            let mut start = *truth;
            for (i, slot) in start.p.iter_mut().enumerate().take(truth.parameters()) {
                *slot += 0.03 * (i as f64 + 1.0).sin() * (1.0 + slot.abs());
            }
            let fit = refine(&points, start, 1e-3, &mut 0).expect("a fit");
            let worst = points
                .iter()
                .map(|&x| fit.distance(x).abs())
                .fold(0.0, f64::max);
            assert!(worst < 1e-7, "{:?}: {worst:e}", truth.family);
        }
    }

    #[test]
    fn the_fit_is_not_thrown_by_noise_of_a_micron() {
        let truth = surface(Family::Cylinder, &[0.0, 0.0, 1.0, 3.0, 4.0, 0.0, 0.5]);
        let mut state = 99;
        let points: Vec<[f64; 3]> = cloud(&truth, 300, 3)
            .into_iter()
            .map(|x| std::array::from_fn(|i| x[i] + 1e-3 * noise(&mut state)))
            .collect();
        let mut start = truth;
        start.p[6] = 0.45;
        start.p[3] += 0.05;
        let fit = refine(&points, start, 1e-3, &mut 0).expect("a fit");
        assert!((fit.p[6] - 0.5).abs() < 5e-4, "{}", fit.p[6]);
    }

    /// The mesh of a part, its regions and what a search over it has.
    struct Part {
        mesh: crate::Mesh,
        topology: Topology,
        positions: Vec<[f64; 3]>,
    }

    fn part(triangles: &[Tri]) -> Part {
        let mut builder = MeshBuilder::new();
        for &t in triangles {
            builder.push_triangle(t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).expect("a closed mesh");
        let positions = mesh.vertices.iter().map(|v| v.map(f64::from)).collect();
        Part {
            mesh,
            topology,
            positions,
        }
    }

    /// The surfaces that fitting alone finds in the mesh of a rounded sector (a wall along an
    /// arc and a quarter of a torus over it), whichever way the part lies.
    fn found_in(triangles: &[Tri]) -> Vec<(crate::curved::Kind, usize, Curved)> {
        found_closed_to(triangles, 0)
    }

    /// As [`found_in`] with the families that are bits of `closed` closed to the seeds.
    fn found_closed_to(triangles: &[Tri], closed: u8) -> Vec<(crate::curved::Kind, usize, Curved)> {
        found_by(triangles, closed, false).0
    }

    /// As [`found_closed_to`], with strips of tube allowed to be tori when `thin` (see `Regions::thin_tori`), and how many
    /// of the surfaces found are such strips.
    fn found_by(
        triangles: &[Tri],
        closed: u8,
        thin: bool,
    ) -> (Vec<(crate::curved::Kind, usize, Curved)>, usize) {
        let part = part(triangles);
        let mut regions = grow(&part.mesh, &part.topology);
        let strips = crate::planar::Strips::default();
        regions.thin_tori = thin.then(|| strips.clone());
        let cx = build_context(
            &part.mesh,
            &part.topology,
            &part.positions,
            &regions,
            regions.tolerance,
        );
        let mut taken = vec![false; regions.planes.len() + part.mesh.triangles.len()];
        let limit = regions.boundary_tolerance;
        let found = find(&cx, limit, &mut taken, closed)
            .into_iter()
            .map(|f| {
                let count = f
                    .members
                    .iter()
                    .map(|&m| cx.tris_of(m).len())
                    .sum::<usize>()
                    + f.triangles.len();
                (f.surface.kind(), count, f.surface)
            })
            .collect();
        (found, strips.lock().unwrap().len())
    }

    #[test]
    fn the_strips_of_a_search_stay_only_where_more_than_half_of_their_triangles_are_held() {
        let held: std::collections::HashSet<u32> = [4, 5, 7].into();
        let mut strips = vec![vec![1, 2, 3], vec![4, 5, 6], vec![7, 8, 9]];
        // The first strip is another search's; of the others one has two triangles of three held and one has one.
        keep_held_strips(&mut strips, 1, &held);
        assert_eq!(strips, vec![vec![1, 2, 3], vec![4, 5, 6]]);
        // Nothing of a search that begins after the end of the list.
        keep_held_strips(&mut strips, 5, &held);
        assert_eq!(strips.len(), 2);
    }

    #[test]
    fn where_no_strip_is_found_the_search_is_what_it_is_without_strips() {
        use crate::testutil::{polygon, prism, rounded_box};
        // The families are looked at as they were: a ring that turns by a quarter (the plain torus finds it), a rounded box
        // (cylinders, spheres), a cylinder, each turned and moved, and what a search with strips allowed takes is what a
        // search without them takes, with no strip in it.
        let sector = rounded_sector((20.0, FRAC_PI_2, 10.0), 1.0, (36, 24));
        let shapes = [
            sector.clone(),
            turned(&sector, [0.4, -0.7, 1.1], [35.0, -20.0, 15.0]),
            rounded_box((40.0, 30.0, 20.0), 4.0, 8),
            prism(&polygon(48, 5.0, [0.0, 0.0], 0.0), 0.0, 10.0),
        ];
        for (n, shape) in shapes.iter().enumerate() {
            let (without, _) = found_by(shape, 0, false);
            let (with, strips) = found_by(shape, 0, true);
            assert_eq!(strips, 0, "shape {n}");
            let sizes = |f: &[(crate::curved::Kind, usize, Curved)]| {
                f.iter().map(|f| (f.0, f.1)).collect::<Vec<_>>()
            };
            assert_eq!(sizes(&with), sizes(&without), "shape {n}");
            assert!(!without.is_empty(), "shape {n}");
        }
    }

    #[test]
    fn a_strip_of_tube_along_a_short_arc_is_a_torus_only_where_strips_may_be() {
        use crate::curved::Kind;
        // The rounded edge of a sector of 4.6 degrees: a fillet of 0.25 along a ring of 6.75, at every size, turned and moved.
        // Powers of two: the numbers of the mesh are `f32` and scale exactly with them, so the strip is judged by the same
        // rounding at every size, which a tenth and ten do not give.
        for scale in [0.125, 1.0, 8.0] {
            for angles in [[0.0; 3], [0.4, -0.7, 1.1]] {
                let sector = turned(
                    &rounded_sector((7.0 * scale, 0.08, 10.0 * scale), 0.25 * scale, (24, 12)),
                    angles,
                    [35.0 * scale, -20.0 * scale, 15.0 * scale],
                );
                let at = format!("x{scale}, turned {angles:?}");
                let (without, none) = found_by(&sector, 0, false);
                assert!(
                    !without.iter().any(|f| f.0 == Kind::Torus),
                    "{at}: {without:?}"
                );
                assert_eq!(none, 0, "{at}");
                let (with, strips) = found_by(&sector, 0, true);
                let tori: Vec<_> = with.iter().filter(|f| f.0 == Kind::Torus).collect();
                assert_eq!((tori.len(), strips), (1, 1), "{at}: {with:?}");
                // Most of the 24 columns of 12 quads: the ends of the strip, against the flat sides, are left to other pieces.
                assert!(
                    tori[0].1 >= 24 * 12 * 2 * 2 / 3,
                    "{at}: {} triangles",
                    tori[0].1
                );
                let Curved::Torus(t) = &tori[0].2 else {
                    unreachable!()
                };
                assert!(
                    (t.major / scale - 6.75).abs() < 2e-2 && (t.minor / scale - 0.25).abs() < 1e-3,
                    "{at}: {t:?}"
                );
            }
        }
    }

    #[test]
    fn the_rounded_edge_of_a_sector_is_found_by_fitting_alone() {
        let triangles = rounded_sector((20.0, FRAC_PI_2, 10.0), 1.0, (36, 24));
        let found = found_in(&triangles);
        let tori: Vec<_> = found
            .iter()
            .filter(|f| f.0 == crate::curved::Kind::Torus)
            .collect();
        assert_eq!(tori.len(), 1, "{found:?}");
        // 36 columns of 24 quads.
        assert_eq!(tori[0].1, 36 * 24 * 2);
        let Curved::Torus(t) = &tori[0].2 else {
            unreachable!()
        };
        assert!((t.major - 19.0).abs() < 1e-6 && (t.minor - 1.0).abs() < 1e-6);
        assert!(!t.concave);
        assert!(t.axis[2].abs() > 1.0 - 1e-9);
    }

    #[test]
    fn the_edges_and_corners_of_a_rounded_box_are_found_by_fitting_alone() {
        use crate::curved::Kind;
        use crate::testutil::rounded_box;
        // Twelve strips of a cylinder and eight patches of a sphere, all of radius 4.
        let found = found_in(&rounded_box((40.0, 30.0, 20.0), 4.0, 8));
        let count = |kind: Kind| found.iter().filter(|f| f.0 == kind).count();
        assert_eq!(
            (count(Kind::Cylinder), count(Kind::Sphere)),
            (12, 8),
            "{found:?}"
        );
        for (kind, _, surface) in &found {
            match surface {
                Curved::Cylinder(c) => assert!((c.radius - 4.0).abs() < 1e-5, "{kind:?} {c:?}"),
                Curved::Sphere(s) => assert!((s.radius - 4.0).abs() < 1e-5, "{kind:?} {s:?}"),
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn the_least_plausible_radius_follows_the_size_of_the_part() {
        use crate::curved::Kind;
        use crate::testutil::rounded_box;
        // The rounded box of the test above at a hundredth, a tenth, one and ten times its size: its fillets
        // are 0.04, 0.4, 4 and 40 across, the first under what a millimetre-sized least radius (0.05) allowed.
        let counts = |scale: f64| {
            let found = found_in(&rounded_box(
                (40.0 * scale, 30.0 * scale, 20.0 * scale),
                4.0 * scale,
                8,
            ));
            let count = |kind: Kind| found.iter().filter(|f| f.0 == kind).count();
            (count(Kind::Cylinder), count(Kind::Sphere))
        };
        for scale in [0.01, 0.1, 1.0, 10.0] {
            assert_eq!(counts(scale), (12, 8), "at {scale} times the size");
        }
    }

    #[test]
    fn the_surfaces_are_found_in_a_part_that_lies_any_way() {
        // Turned about a skew axis and moved: nothing is square to anything.
        let triangles = turned(
            &rounded_sector((20.0, FRAC_PI_2, 10.0), 1.0, (36, 24)),
            [0.4, -0.7, 1.1],
            [35.0, -20.0, 15.0],
        );
        let found = found_in(&triangles);
        let torus = found
            .iter()
            .find(|f| f.0 == crate::curved::Kind::Torus)
            .expect("a torus");
        let Curved::Torus(t) = &torus.2 else {
            unreachable!()
        };
        assert!(
            (t.major - 19.0).abs() < 2e-3 && (t.minor - 1.0).abs() < 2e-3,
            "{t:?}"
        );
    }

    /// The units on the torus of a rounded sector of `columns` columns (major radius 19, minor 1, its
    /// centre on the axis at height 9) with everything beside the torus loose triangles (the wall found
    /// by no other search): the ring where the two meet is then a chain of chords. `f` gets the units,
    /// the torus, the units on it and the limit of the boundary.
    fn with_the_torus_units<R>(
        columns: usize,
        f: impl FnOnce(&Units, &dyn Fn([f64; 3]) -> f64, Vec<u32>, f64) -> R,
    ) -> R {
        let triangles = crate::testutil::on_the_plate(&rounded_sector(
            (20.0, FRAC_PI_2, 10.0),
            1.0,
            (columns, 24),
        ));
        let part = part(&triangles);
        let regions = grow(&part.mesh, &part.topology);
        let cx = build_context(
            &part.mesh,
            &part.topology,
            &part.positions,
            &regions,
            regions.tolerance,
        );
        let planar = regions.planes.len() as u32;
        let units = Units { cx: &cx, planar };
        let torus =
            |x: [f64; 3]| ((x[0] - 100.0).hypot(x[1] - 100.0) - 19.0).hypot(x[2] - 109.0) - 1.0;
        let mut group: Vec<u32> = Vec::new();
        for (t, corners) in cx.triangles.iter().enumerate() {
            if corners
                .iter()
                .all(|&v| torus(cx.positions[v as usize]).abs() < 1e-5)
            {
                group.push(units.of(t as u32));
            }
        }
        group.sort_unstable();
        group.dedup();
        f(&units, &torus, group, regions.boundary_tolerance)
    }

    /// How many of the units on the torus stay when everything beside it is loose triangles.
    fn units_left_with_a_loose_wall(columns: usize) -> (usize, Option<usize>) {
        with_the_torus_units(columns, |units, torus, group, limit| {
            let inside: std::collections::HashSet<u32> = group.iter().copied().collect();
            let free = |u: u32| !inside.contains(&u);
            let kept = peel(units, &free, group.clone(), torus, limit, limit);
            (group.len(), kept.map(|k| k.len()))
        })
    }

    #[test]
    fn units_taken_off_the_middle_of_a_face_break_its_outline_and_those_off_its_end_do_not() {
        // The torus of 36 columns in three bands of units across the tube: without the band in the middle the face is
        // two pieces (`brep` would give it back), without the first or the last it is one, as it was.
        with_the_torus_units(36, |units, _, group, _| {
            let height = |u: u32| {
                let mut z = 0.0;
                let mut n = 0.0;
                units.each_triangle(u, |t| {
                    let c = units.cx.triangles[t as usize];
                    z += c
                        .iter()
                        .map(|&v| units.cx.positions[v as usize][2])
                        .sum::<f64>();
                    n += 3.0;
                });
                z / n
            };
            let mut by_height = group.clone();
            by_height.sort_by(|&a, &b| height(a).total_cmp(&height(b)));
            let third = by_height.len() / 3;
            let without = |band: std::ops::Range<usize>| -> Vec<u32> {
                by_height
                    .iter()
                    .enumerate()
                    .filter(|(k, _)| !band.contains(k))
                    .map(|(_, &u)| u)
                    .collect()
            };
            assert!(!breaks_outline(units, &group, &group));
            assert!(!breaks_outline(units, &group, &without(0..third)));
            assert!(!breaks_outline(
                units,
                &group,
                &without(2 * third..by_height.len())
            ));
            assert!(breaks_outline(units, &group, &without(third..2 * third)));
        });
    }

    #[test]
    fn a_face_that_ends_in_chords_farther_off_than_a_chord_may_be_is_taken_off() {
        // Where the torus meets the loose wall the edge is a chain of chords of a circle of radius 19:
        // 36 columns of 2.5 degrees sag by 4.6e-3, which is 4.6e-3 off the torus where its tube
        // faces the axis and nothing off it where the tube turns the same way as the chord (the top):
        // the rows that are more than 2e-3 off, 64 degrees round the tube from the wall and below,
        // are taken off and the three rows at the top stay. 90 columns sag by 7e-4, under the 9e-4 of the limit of the boundary: all of it stays.
        let (all, left) = units_left_with_a_loose_wall(36);
        let left = left.expect("the top of the torus stays");
        assert!(left > 0 && left < all / 2, "{left} of {all} units");
        let (all, left) = units_left_with_a_loose_wall(90);
        assert_eq!(left, Some(all), "{all} units");
    }

    /// How many units the neighbourhood of one wall of a prism of `sides` sides takes in: the walls turn by 360 / `sides` degrees.
    fn units_round_a_wall(sides: usize, scale: f64) -> usize {
        use crate::testutil::{polygon, prism, turned};
        let outline = polygon(sides, 5.0 * scale, [0.0, 0.0], 0.0);
        let triangles = turned(
            &prism(&outline, 0.0, (4.0 * scale) as f32),
            [0.4, -0.7, 1.1],
            [3.0, -2.0, 1.0],
        );
        let part = part(&triangles);
        let regions = grow(&part.mesh, &part.topology);
        let cx = build_context(
            &part.mesh,
            &part.topology,
            &part.positions,
            &regions,
            regions.tolerance,
        );
        let planar = regions.planes.len() as u32;
        let units = Units { cx: &cx, planar };
        let count = planar as usize + part.mesh.triangles.len();
        let wall = (0..planar)
            .find(|&r| cx.tris_of(r).len() == 2)
            .expect("a wall");
        neighbourhood(
            &units,
            &vec![true; count],
            &vec![false; count],
            wall,
            10_000,
            false,
        )
        .len()
    }

    #[test]
    fn a_neighbourhood_crosses_the_edge_of_a_prism_of_eleven_sides_and_not_one_of_nine() {
        // 32.7 degrees between walls is the turn of a facet of a round surface, 40 is the edge of a chamfer.
        for scale in [0.1, 1.0, 10.0] {
            assert_eq!(
                units_round_a_wall(11, scale),
                11,
                "at {scale} times the size"
            );
            assert_eq!(units_round_a_wall(9, scale), 1, "at {scale} times the size");
        }
    }

    #[test]
    fn a_polygon_is_no_round_surface_for_fitting_either() {
        use crate::testutil::{polygon, prism};
        // Ten flat walls that turn by 36 degrees have all their corners on a circle; a designer drew a
        // prism, as `cylinder.rs` takes it (a facet of a round surface turns by 30 degrees at most).
        let prism10 = prism(&polygon(10, 5.0, [0.0, 0.0], 0.0), 0.0, 4.0);
        let found = found_in(&prism10);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn a_surface_that_its_own_corners_are_typically_far_from_is_not_plausible() {
        // Sixteen corners about a cylinder of radius 5, a radian of it round.
        let cylinder = surface(Family::Cylinder, &[0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 5.0]);
        let patch = |off: f64| Patch {
            points: (0..16)
                .map(|k| {
                    let angle = 0.07 * f64::from(k);
                    let radius = 5.0 + off;
                    [radius * angle.cos(), radius * angle.sin(), f64::from(k % 4)]
                })
                .collect(),
            middles: Vec::new(),
            normals: Vec::new(),
            weights: Vec::new(),
            corners: Vec::new(),
        };
        let tolerance = 1e-5;
        assert!(plausible(
            &cylinder,
            &patch(0.0),
            tolerance,
            3.0 * tolerance
        ));
        // The corners on an edge of a face are a few tolerances off its surface...
        assert!(plausible(
            &cylinder,
            &patch(5.0 * tolerance),
            tolerance,
            3.0 * tolerance
        ));
        // ...a hundred is a row of the facets of a sphere that a cone takes in.
        assert!(!plausible(
            &cylinder,
            &patch(100.0 * tolerance),
            tolerance,
            3.0 * tolerance
        ));
    }

    #[test]
    fn a_big_fillet_that_turns_by_little_is_plausible_where_no_plane_near_fits() {
        // Sixteen corners about a cylinder of radius 600 that go 0.1 radian round (under MIN_TURN), in two rows.
        let patch = |scale: f64| Patch {
            points: (0..16)
                .map(|k| {
                    let angle = 0.1 * f64::from(k / 2) / 7.0;
                    let at = |r: f64| {
                        [
                            r * angle.cos(),
                            r * angle.sin(),
                            f64::from(k % 2) * 4.0 * scale,
                        ]
                    };
                    at(600.0 * scale)
                })
                .collect(),
            middles: Vec::new(),
            normals: Vec::new(),
            weights: Vec::new(),
            corners: Vec::new(),
        };
        for scale in [0.1, 1.0, 10.0] {
            let cylinder = surface(
                Family::Cylinder,
                &[0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 600.0 * scale],
            );
            let drawn = |limit: f64| plausible(&cylinder, &patch(scale), limit / 3.0, limit);
            // The best plane is off by about 0.4 times the size: that is hundreds of a limit of a thousandth of it...
            assert!(drawn(1e-3 * scale), "at {scale} times the size");
            // ...a few dozen of a hundredth of it, and a plane that the noise has bent is not told from the surface.
            assert!(!drawn(1e-2 * scale), "at {scale} times the size");
        }
    }

    /// A slab 60 long and 12 high whose top is an arc of 24 sides that sags `sag_limits` limits of the mesh over its
    /// chord (the limit is found on a first try with the sag of the size), the whole turned and moved: the cylinders found.
    fn slab_with_a_gentle_arc(
        scale: f64,
        sag_limits: f64,
        angles: [f64; 3],
    ) -> Vec<(crate::curved::Kind, usize, Curved)> {
        let (width, facets) = (60.0 * scale, 24);
        let mesh = |sag: f64| {
            let radius = width * width / (8.0 * sag);
            let half = (width / (2.0 * radius)).asin();
            let mut outline = vec![[0.0, 0.0], [width, 0.0]];
            for k in 0..=facets {
                let a = -half + 2.0 * half * f64::from(k) / f64::from(facets);
                outline.push([
                    width / 2.0 - radius * a.sin(),
                    radius * (a.cos() - half.cos()) + 12.0 * scale,
                ]);
            }
            let profile: Vec<[f32; 2]> =
                outline.iter().map(|p| [p[0] as f32, p[1] as f32]).collect();
            turned(
                &crate::testutil::prism(&profile, 0.0, (12.0 * scale) as f32),
                angles,
                [35.0, -20.0, 15.0],
            )
        };
        let first = part(&mesh(1.0 * scale));
        let limit = grow(&first.mesh, &first.topology).boundary_tolerance;
        let found = found_in(&mesh(sag_limits * limit));
        found
            .into_iter()
            .filter(|f| f.0 == crate::curved::Kind::Cylinder)
            .collect()
    }

    #[test]
    fn a_cylinder_that_turns_by_little_is_found_when_no_plane_near_fits_it_and_is_left_flat_when_one_does()
     {
        for (scale, angles) in [
            (1.0, [0.0; 3]),
            (0.1, [0.0; 3]),
            (10.0, [0.0; 3]),
            (1.0, [0.4, -0.7, 1.1]),
        ] {
            // A turn of a tenth of a radian over the chord, under MIN_TURN: hundreds of limits of sag.
            let found = slab_with_a_gentle_arc(scale, 400.0, angles);
            assert_eq!(found.len(), 1, "scale {scale}: {found:?}");
            // And a sag of ten limits is a plane that the noise has bent.
            assert!(
                slab_with_a_gentle_arc(scale, 10.0, angles).is_empty(),
                "scale {scale}"
            );
        }
    }

    /// `count` pins of `sides` sides and radius 5 (times `scale`) on one axis, 10 high and 4 apart, the whole turned and
    /// moved: the cylinders found.
    fn pins(
        scale: f64,
        sides: u32,
        count: usize,
        angles: [f64; 3],
    ) -> Vec<(crate::curved::Kind, usize, Curved)> {
        let profile: Vec<[f32; 2]> = (0..sides)
            .map(|k| {
                let a = std::f64::consts::TAU * f64::from(k) / f64::from(sides);
                [
                    (5.0 * scale * a.cos()) as f32,
                    (5.0 * scale * a.sin()) as f32,
                ]
            })
            .collect();
        let mut triangles = Vec::new();
        for i in 0..count {
            let z = 14.0 * scale * i as f64;
            triangles.extend(crate::testutil::prism(
                &profile,
                z as f32,
                (z + 10.0 * scale) as f32,
            ));
        }
        found_in(&turned(&triangles, angles, [35.0, -20.0, 15.0]))
            .into_iter()
            .filter(|f| f.0 == crate::curved::Kind::Cylinder)
            .collect()
    }

    #[test]
    fn a_cylinder_that_goes_all_round_is_found_whether_it_is_alone_on_its_axis_or_not() {
        for (scale, angles) in [
            (1.0, [0.0; 3]),
            (0.1, [0.0; 3]),
            (10.0, [0.0; 3]),
            (1.0, [0.4, -0.7, 1.1]),
        ] {
            for sides in [24, 48, 96] {
                for count in [1, 2] {
                    let found = pins(scale, sides, count, angles);
                    assert_eq!(
                        found.len(),
                        count,
                        "scale {scale}, {sides} sides, {count} pins: {found:?}"
                    );
                }
            }
        }
    }

    /// The cylinders found in a [`crate::testutil::notched_pin`] of radius 5 (times `scale`), turned and moved.
    fn notched_pin(
        scale: f64,
        sides: u32,
        (notches, mouth): (&[f64], f64),
        angles: [f64; 3],
    ) -> Vec<(crate::curved::Kind, usize, Curved)> {
        let triangles =
            crate::testutil::notched_pin(5.0 * scale, 10.0 * scale, sides, (notches, mouth));
        found_in(&turned(&triangles, angles, [35.0, -20.0, 15.0]))
            .into_iter()
            .filter(|f| f.0 == crate::curved::Kind::Cylinder)
            .collect()
    }

    #[test]
    fn a_cylinder_in_two_pieces_is_found_as_two_and_one_in_a_piece_that_goes_all_round_as_one() {
        for (scale, angles) in [
            (1.0, [0.0; 3]),
            (0.1, [0.0; 3]),
            (10.0, [0.0; 3]),
            (1.0, [0.4, -0.7, 1.1]),
        ] {
            for sides in [48, 96] {
                // Two notches of a thirty-sixth of a turn each: the wall goes over MAX_TURN, in two halves that meet at no
                // edge. `brep` has no face of two pieces: a cylinder each.
                let two = notched_pin(scale, sides, (&[90.0, 270.0], 5.0), angles);
                assert_eq!(two.len(), 2, "scale {scale}, {sides} sides: {two:?}");
                // One notch leaves one piece, that goes all round but for the notch: a face with a single outline.
                let one = notched_pin(scale, sides, (&[90.0], 5.0), angles);
                assert_eq!(one.len(), 1, "scale {scale}, {sides} sides: {one:?}");
            }
        }
    }

    /// The patch of a grid of `cols` by `rows` facets (two triangles each) over the surface `at(s, t)`, `s` and `t` in `[0, 1]`,
    /// every point put where `place` puts it.
    fn grid_patch(
        at: &dyn Fn(f64, f64) -> [f64; 3],
        (cols, rows): (usize, usize),
        place: &dyn Fn([f64; 3]) -> [f64; 3],
    ) -> Patch {
        let corner = |i: usize, j: usize| place(at(i as f64 / cols as f64, j as f64 / rows as f64));
        let mut patch = Patch {
            points: (0..=rows)
                .flat_map(|j| (0..=cols).map(move |i| (i, j)))
                .map(|(i, j)| corner(i, j))
                .collect(),
            middles: Vec::new(),
            normals: Vec::new(),
            weights: Vec::new(),
            corners: Vec::new(),
        };
        for j in 0..rows {
            for i in 0..cols {
                for facet in [
                    [(i, j), (i + 1, j), (i + 1, j + 1)],
                    [(i, j), (i + 1, j + 1), (i, j + 1)],
                ] {
                    let c = facet.map(|(a, b)| corner(a, b));
                    patch
                        .normals
                        .push(unit(cross(sub(c[1], c[0]), sub(c[2], c[0]))));
                    patch
                        .middles
                        .push(std::array::from_fn(|k| (c[0][k] + c[1][k] + c[2][k]) / 3.0));
                    patch.weights.push(1.0);
                    patch
                        .corners
                        .push(facet.map(|(a, b)| b * (cols + 1) + a).to_vec());
                }
            }
        }
        patch
    }

    #[test]
    fn a_fit_whose_median_corner_is_far_off_is_dropped_without_the_fits_that_follow() {
        let axis = unit([0.4, -0.7, 1.1]);
        let (u, v) = frame_of(axis);
        for scale in [0.1, 1.0, 10.0] {
            let limit = 1e-3 * scale;
            for placed in [false, true] {
                let place = |x: [f64; 3]| -> [f64; 3] {
                    let x = x.map(|c| c * scale);
                    if placed {
                        std::array::from_fn(|i| u[i] * x[0] + v[i] * x[1] + axis[i] * x[2])
                    } else {
                        x
                    }
                };
                // Most of a quarter turn of a cylinder of radius 5: fitted, whatever the size and the way it lies.
                let round = grid_patch(
                    &|s, t| [5.0 * (1.5 * s).cos(), 5.0 * (1.5 * s).sin(), 6.0 * t],
                    (8, 6),
                    &place,
                );
                assert!(
                    fit_family(&round, Family::Cylinder, limit, &mut 0, true, false).is_some(),
                    "scale {scale}, placed {placed}"
                );
                // A wavy sheet that no family fits (its waves are thirty limits high), three corners of it a hundred off:
                // after the first fit, which leaves the median corner far off, nothing more is fitted.
                let mut wavy = grid_patch(
                    &|s, t| [6.0 * s, 6.0 * t, 0.03 * (9.0 * s).sin() * (7.0 * t).cos()],
                    (8, 6),
                    &place,
                );
                let up = unit(sub(place([0.0, 0.0, 1.0]), place([0.0, 0.0, 0.0])));
                for k in [3, 17, 30] {
                    for (c, d) in wavy.points[k].iter_mut().zip(up) {
                        *c += 100.0 * limit * d;
                    }
                }
                for family in FAMILIES {
                    let Some((start, kept)) = wavy.start(family) else {
                        continue;
                    };
                    let (mut first, mut all, mut small) = (0, 0, 0);
                    refine_with(&wavy.points_of(&kept), start, limit, &mut first, true);
                    assert!(fit_family(&wavy, family, limit, &mut all, true, false).is_none());
                    assert!(fit_family(&wavy, family, limit, &mut small, true, true).is_none());
                    // A cone is never judged by its first fit, and a cylinder not in the small neighbourhood: the robust
                    // fits are made (three corners of the sheet are a hundred limits off, which they leave out). The others
                    // stop after the first fit, or before it when the first guess is dropped before it is fitted.
                    let judged = |across_end: bool| match family {
                        Family::Cone => false,
                        Family::Cylinder => !across_end,
                        _ => true,
                    };
                    for (across_end, work) in [(false, all), (true, small)] {
                        assert!(
                            if judged(across_end) {
                                work == first || work == 0
                            } else {
                                work > first || work == 0
                            },
                            "{family:?}, across the end {across_end}, scale {scale}, placed {placed}: {work} of work, {first} for the first fit"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn fitting_looks_at_what_is_left_whatever_the_number_of_triangles() {
        assert!(!worth_trying(&Regions::none(0)), "nothing is left");
        assert!(worth_trying(&Regions::none(100)));
        // The same part meshed ten times finer is searched like the first: only the work counts.
        assert!(worth_trying(&Regions::none(1_000_000)));
    }

    /// The torus of a rounded sector (major radius 19, minor 1 times `scale`) at `refine` times the
    /// tessellation of 12 columns by 8 rows, turned and moved when `placed`: its radii and the number
    /// of triangles it takes.
    fn torus_of_a_sector(refine: usize, scale: f64, placed: bool) -> (f64, f64, usize) {
        let flat = rounded_sector(
            (20.0 * scale, FRAC_PI_2, 10.0 * scale),
            scale,
            (12 * refine, 8 * refine),
        );
        let triangles = if placed {
            turned(
                &flat,
                [0.4, -0.7, 1.1],
                [35.0 * scale, -20.0 * scale, 15.0 * scale],
            )
        } else {
            flat
        };
        let found = found_in(&triangles);
        let torus = found
            .iter()
            .find(|f| f.0 == crate::curved::Kind::Torus)
            .unwrap_or_else(|| panic!("a torus at {refine}x, scale {scale}: {found:?}"));
        let Curved::Torus(t) = &torus.2 else {
            unreachable!()
        };
        (t.major / scale, t.minor / scale, torus.1)
    }

    /// What a search of `triangles` turned by `angles` finds, and what it spends of a `budget` of work with a `stall`.
    fn searched(
        triangles: &[crate::testutil::Tri],
        angles: [f64; 3],
        (budget, stall): (u64, u64),
    ) -> (usize, u64) {
        let part = part(&crate::testutil::turned(triangles, angles, [0.0; 3]));
        let regions = grow(&part.mesh, &part.topology);
        let cx = build_context(
            &part.mesh,
            &part.topology,
            &part.positions,
            &regions,
            regions.tolerance,
        );
        let units = regions.planes.len() + part.mesh.triangles.len();
        let mut taken = vec![false; units];
        let (found, work) = find_with(
            &cx,
            regions.boundary_tolerance,
            &mut taken,
            0,
            budget,
            stall,
        );
        (found.len(), work)
    }

    #[test]
    fn a_search_stops_when_it_has_found_nothing_for_a_stretch_of_work_and_goes_on_while_it_finds() {
        use crate::testutil::{ellipse, prism, rounded_box};
        let scaled = |t: &[crate::testutil::Tri], scale: f64| -> Vec<crate::testutil::Tri> {
            t.iter()
                .map(|tri| tri.map(|v| v.map(|x| (f64::from(x) * scale) as f32)))
                .collect()
        };
        // Work and stall that nothing reaches, to see what a search costs when nothing stops it.
        let free = (1 << 40, 1 << 40);
        for scale in [0.1, 1.0, 10.0] {
            for angles in [[0.0; 3], [0.4, -0.7, 1.1], [2.1, 0.4, -2.6]] {
                // A wall that is an oval, no surface that fitting knows: every seed on it fails.
                for facets in [60, 120] {
                    let wall = scaled(
                        &prism(&ellipse(facets, 30.0, 15.0, [0.0, 0.0], 0.0), 0.0, 12.0),
                        scale,
                    );
                    let (found, all) = searched(&wall, angles, free);
                    assert_eq!(found, 0, "scale {scale}, {facets} facets");
                    // A tenth of the work of all the seeds is a stretch that stops it, the whole of it is not.
                    let (_, stopped) = searched(&wall, angles, (free.0, all / 10));
                    assert!(
                        stopped < all / 2,
                        "scale {scale}, {facets} facets: {stopped} of {all}"
                    );
                    let (_, whole) = searched(&wall, angles, (free.0, all));
                    assert_eq!(whole, all, "scale {scale}, {facets} facets");
                }
                // Twenty surfaces that it finds one after another: a stretch of the fifth of its work is never gone
                // by without one, and it is not stopped.
                let part = scaled(&rounded_box((40.0, 30.0, 20.0), 4.0, 8), scale);
                let (found, all) = searched(&part, angles, free);
                assert_eq!(found, 20, "scale {scale}");
                let (found, spent) = searched(&part, angles, (free.0, all / 5));
                assert_eq!((found, spent), (20, all), "scale {scale}");
            }
        }
    }

    #[test]
    fn a_search_that_is_out_of_work_before_half_its_seeds_is_dropped_whole() {
        // Twelve strips of a cylinder and eight patches of a sphere: twenty surfaces to start from.
        let part = part(&crate::testutil::rounded_box((40.0, 30.0, 20.0), 4.0, 8));
        let regions = grow(&part.mesh, &part.topology);
        let cx = build_context(
            &part.mesh,
            &part.topology,
            &part.positions,
            &regions,
            regions.tolerance,
        );
        let units = regions.planes.len() + part.mesh.triangles.len();
        let limit = regions.boundary_tolerance;
        // Enough work: all of them are found and taken.
        let mut taken = vec![false; units];
        let found = find_with(&cx, limit, &mut taken, 0, MAX_WORK, STALL_WORK).0;
        assert_eq!(found.len(), 20);
        assert!(taken.iter().any(|&t| t));
        // A little work, which the first seed spends: nothing is kept and nothing is left taken.
        let mut taken = vec![false; units];
        let found = find_with(&cx, limit, &mut taken, 0, 1_000, STALL_WORK).0;
        assert!(found.is_empty(), "{} surfaces", found.len());
        assert!(taken.iter().all(|&t| !t), "units left taken");
    }

    /// An oval wall of 960 facets of unequal width, which no surface fits for more than a few of them and whose seeds that
    /// turn alike are not next to one another (as on an irregular mesh), and a rounded box, `scale` times the size.
    fn oval_wall_and_box(scale: f32) -> Vec<Tri> {
        let profile: Vec<[f32; 2]> = (0..960)
            .map(|k| {
                let t = std::f64::consts::TAU
                    * (f64::from(k) + 0.45 * f64::from((k * 7919) % 13) / 13.0)
                    / 960.0;
                [
                    scale * (30.0 * t.cos()) as f32,
                    scale * (15.0 * t.sin()) as f32,
                ]
            })
            .collect();
        let mut triangles = crate::testutil::prism(&profile, 0.0, 12.0 * scale);
        let boxed = crate::testutil::rounded_box((40.0, 30.0, 20.0), 4.0, 2);
        triangles.extend(
            turned(&boxed, [0.0; 3], [100.0, 0.0, 0.0])
                .iter()
                .map(|t| t.map(|v| v.map(|x| x * scale))),
        );
        triangles
    }

    #[test]
    fn a_search_that_is_on_course_to_be_dropped_spends_the_rest_of_its_work_on_new_ground() {
        // A failed look shuts out its neighbourhood, so a search with many failures has been through more of its seeds
        // than the place of the seed it has got to says: with a tenth of the work that the whole search takes the test by
        // place leaves it under half of them (it is the test where the faces are counted by patches, `--nurbs`), the one
        // by ground over half.
        for scale in [0.1f32, 1.0, 10.0] {
            let part = part(&oval_wall_and_box(scale));
            let mut regions = grow(&part.mesh, &part.topology);
            let units = regions.planes.len() + part.mesh.triangles.len();
            for (by_patches, kept) in [(false, true), (true, false)] {
                regions.patch_faces = by_patches;
                let cx = build_context(
                    &part.mesh,
                    &part.topology,
                    &part.positions,
                    &regions,
                    regions.tolerance,
                );
                let mut taken = vec![false; units];
                let limit = regions.boundary_tolerance;
                let found = find_with(&cx, limit, &mut taken, 0, 3_000_000, STALL_WORK).0;
                assert_eq!(
                    !found.is_empty(),
                    kept,
                    "x{scale}, by patches {by_patches}: {} surfaces",
                    found.len()
                );
                assert_eq!(
                    taken.iter().any(|&t| t),
                    kept,
                    "x{scale}, by patches {by_patches}: units taken"
                );
            }
        }
    }

    #[test]
    fn a_search_kept_with_one_look_per_seed_is_given_more_work() {
        for scale in [0.1f32, 1.0, 10.0] {
            let part = part(&oval_wall_and_box(scale));
            // What a search with `budget` finds and spends, with the extension of the work or without it, and whether the
            // regions say that it was given.
            let run = |extend: bool, budget: u64| {
                let mut regions = grow(&part.mesh, &part.topology);
                regions.extend = extend;
                let cx = build_context(
                    &part.mesh,
                    &part.topology,
                    &part.positions,
                    &regions,
                    regions.tolerance,
                );
                let mut taken = vec![false; regions.planes.len() + part.mesh.triangles.len()];
                let limit = regions.boundary_tolerance;
                let (found, work) = find_with(&cx, limit, &mut taken, 0, budget, STALL_WORK);
                (found.len(), work, regions.extended.load(Ordering::Relaxed))
            };
            // A tenth of its work: kept (see the test above), and it has been through the half of its seeds in one look
            // each. Given more work it spends more, finds no fewer, and says so.
            let (without, spent, said) = run(false, 3_000_000);
            assert!(without > 0 && !said, "x{scale}: {without} surfaces, {said}");
            let (with, spent_more, said) = run(true, 3_000_000);
            assert!(said, "x{scale}: not given more");
            assert!(
                with >= without && spent_more > spent,
                "x{scale}: {with} surfaces in {spent_more} against {without} in {spent}"
            );
            // Work for all of it, or too little to be kept: nothing is given.
            for budget in [1_000, 1 << 40] {
                let (without, spent, _) = run(false, budget);
                assert_eq!(
                    run(true, budget),
                    (without, spent, false),
                    "x{scale}, {budget}"
                );
            }
        }
    }

    #[test]
    fn the_extra_work_goes_on_only_where_its_first_slice_takes_three_quarters_of_what_the_work_before_it_did()
     {
        let start = |absorbed| Extension {
            work: 30_000_000,
            absorbed,
            found: 0,
            done: Vec::new(),
            taken: Vec::new(),
            budget: 30_000_000,
            next: 52_500_000,
        };
        // 3,000 triangles in the first 30,000,000: 2,250 in the 22,500,000 after it is the same rate, 1,688 three quarters.
        assert!(!start(3_000).dried_up(52_500_000, 3_000 + 2_250));
        assert!(!start(3_000).dried_up(52_500_000, 3_000 + 1_688));
        assert!(start(3_000).dried_up(52_500_000, 3_000 + 1_687));
        assert!(start(3_000).dried_up(52_500_000, 3_000));
        // A round that ran out of seeds in less than the slice is judged by its own work: 1,000,000 of it, 75 triangles.
        assert!(!start(3_000).dried_up(31_000_000, 3_000 + 100));
        assert!(start(3_000).dried_up(31_000_000, 3_000 + 74));
        // Nothing before it to compare with: it goes on.
        assert!(!start(0).dried_up(52_500_000, 0));
        // A part at the fine mesh (762 triangles before, 2,221 in 21,400,000) goes on; another part at the
        // medium mesh (4,554 before, 138 in 19,800,000) does not.
        assert!(!start(762).dried_up(51_400_000, 762 + 2_221));
        assert!(start(4_554).dried_up(49_800_000, 4_554 + 138));
    }

    #[test]
    fn a_finer_mesh_of_the_same_fillet_finds_the_same_torus() {
        // 1x to 8x the tessellation, a tenth of the size, ten times the size, and turned about a skew axis;
        // and 16x, fifty thousand triangles, more than the search once refused (the extent of a patch
        // that tells a fillet from a plane, and the turn that a surface must have, do not go with the mesh).
        let cases = [1, 2, 4, 8]
            .into_iter()
            .flat_map(|refine| {
                [(1.0, false), (0.1, false), (10.0, false), (1.0, true)].map(|c| (refine, c))
            })
            .chain([(16, (1.0, false))]);
        for (refine, (scale, placed)) in cases {
            let (major, minor, triangles) = torus_of_a_sector(refine, scale, placed);
            let all = 12 * refine * 8 * refine * 2;
            assert!(
                (major - 19.0).abs() < 2e-3 && (minor - 1.0).abs() < 2e-3,
                "{refine}x, scale {scale}, placed {placed}: {major} {minor}"
            );
            // Every unit of the torus but a few at its ends, where the chords against the loose wall are
            // judged by the limit of the boundary.
            assert!(
                triangles <= all && triangles * 100 >= all * 99,
                "{refine}x, scale {scale}, placed {placed}: {triangles} of {all}"
            );
        }
    }

    /// What [`settle`] says of the torus of a rounded sector taken together with every unit beside it that a search may use
    /// (the wall under it, whose foot is eight radii off the torus): whether it takes the group as it is, what it makes of it
    /// once it may cut a fringe (the surface and its triangles), and how many triangles the group has and the torus found by
    /// itself.
    fn settled_with_the_wall(
        refine: usize,
        scale: f64,
        placed: bool,
    ) -> (bool, Option<(Curved, usize)>, (usize, usize)) {
        let flat = rounded_sector(
            (20.0 * scale, FRAC_PI_2, 10.0 * scale),
            scale,
            (12 * refine, 8 * refine),
        );
        let triangles = if placed {
            turned(
                &flat,
                [0.4, -0.7, 1.1],
                [35.0 * scale, -20.0 * scale, 15.0 * scale],
            )
        } else {
            flat
        };
        let part = part(&triangles);
        let regions = grow(&part.mesh, &part.topology);
        let cx = build_context(
            &part.mesh,
            &part.topology,
            &part.positions,
            &regions,
            regions.tolerance,
        );
        let planar = regions.planes.len() as u32;
        let (limit, tolerance) = (regions.boundary_tolerance, regions.tolerance);
        let mut taken = vec![false; regions.planes.len() + part.mesh.triangles.len()];
        let torus = find(&cx, limit, &mut taken, 0)
            .into_iter()
            .find(|f| f.surface.kind() == crate::curved::Kind::Torus)
            .expect("a torus");
        let first = surface_of(&torus.surface).expect("its numbers");
        let units = Units { cx: &cx, planar };
        let around = Around::new(&cx);
        let ok = eligible(&units, &vec![false; taken.len()]);
        let group: Vec<u32> = (0..ok.len() as u32).filter(|&u| ok[u as usize]).collect();
        let count = |list: &[u32]| {
            let mut n = 0;
            list.iter()
                .for_each(|&u| units.each_triangle(u, |_| n += 1));
            n
        };
        let on_torus: Vec<u32> = (torus.members.iter().copied())
            .chain(torus.triangles.iter().map(|&t| planar + t))
            .collect();
        let sizes = (count(&group), count(&on_torus));
        let settle = |may_tighten| {
            settle_with(
                &units,
                &around,
                group.clone(),
                first,
                limit,
                tolerance,
                (&mut 0, false),
                may_tighten,
            )
        };
        let cut = settle(true).map(|f| {
            let own: Vec<u32> = (f.members.iter().copied())
                .chain(f.triangles.iter().map(|&t| planar + t))
                .collect();
            (f.surface, count(&own))
        });
        (settle(false).is_some(), cut, sizes)
    }

    #[test]
    fn a_torus_whose_ring_has_shrunk_to_a_point_is_a_sphere_and_no_ring() {
        // The tube of three millimetres round a ring of half a micron: the polish of a patch of a sphere (the corner
        // where three fillets meet) takes a torus there, and a face on it is invalid in OpenCASCADE.
        for scale in [0.1, 1.0, 10.0] {
            let ring = |major: f64, minor: f64| {
                surface(
                    Family::Torus,
                    &[0.0, 0.0, 1.0, 1.0, 2.0, 3.0, major * scale, minor * scale],
                )
            };
            assert!(is_a_ring(&ring(5.0, 3.0)), "x{scale}");
            assert!(is_a_ring(&ring(3.1, 3.0)), "x{scale}");
            assert!(!is_a_ring(&ring(3.0, 3.0)), "x{scale}: a horn");
            assert!(!is_a_ring(&ring(0.0005, 3.0)), "x{scale}: a point");
            assert!(!is_a_ring(&ring(2.0, 3.0)), "x{scale}: a spindle");
        }
        let cylinder = surface(Family::Cylinder, &[0.0, 0.0, 1.0, 1.0, 2.0, 3.0, 0.5]);
        assert!(is_a_ring(&cylinder), "only a torus is judged");
    }

    #[test]
    fn a_fringe_of_the_wall_beside_a_torus_is_cut_and_the_torus_is_what_is_left() {
        // The wall is 6% of the group at 2x the tessellation and 3% at 4x, whatever the size or the way it lies.
        for (refine, scale, placed) in [(2, 1.0, false), (3, 0.1, true), (4, 10.0, true)] {
            let (as_it_is, cut, (group, torus)) = settled_with_the_wall(refine, scale, placed);
            let all = 12 * refine * 8 * refine * 2;
            let case = format!("{refine}x, scale {scale}, placed {placed}");
            assert!(
                group > torus && torus * 99 >= all * 98 && group * 10 <= torus * 11,
                "{case}: {group} in the group, {torus} on the torus of {all}"
            );
            assert!(!as_it_is, "{case}: the foot of the wall is off the torus");
            let (surface, triangles) =
                cut.unwrap_or_else(|| panic!("{case}: the torus once the wall is cut"));
            let Curved::Torus(t) = &surface else {
                panic!("{case}: {surface:?}");
            };
            assert!(
                (t.major / scale - 19.0).abs() < 2e-3 && (t.minor / scale - 1.0).abs() < 2e-3,
                "{case}: {t:?}"
            );
            // Every triangle of the torus but a few at its ends, and none of the wall's.
            assert!(
                triangles <= all && triangles * 100 >= all * 99,
                "{case}: {triangles} of {all}"
            );
        }
        // At the tessellation of 1x the wall is more than a tenth of what is judged: not a fringe.
        let (as_it_is, cut, (group, torus)) = settled_with_the_wall(1, 1.0, false);
        assert!(group * 10 > torus * 11, "{group} {torus}");
        assert!(!as_it_is && cut.is_none());
    }

    #[test]
    fn a_flat_face_is_never_taken() {
        // A box: six flat faces, nothing curved.
        let found = found_in(&crate::testutil::cube([0.0; 3], 10.0, false));
        assert!(found.is_empty(), "{found:?}");
    }

    /// A row of points on an arc about the z axis: its radius, its height and how many parts of
    /// the angle there are between its points.
    type Row = (f64, f64, usize);

    /// The `i`th point of a row along `angle` radians.
    fn row_point(angle: f64, (radius, z, parts): Row, i: usize) -> [f32; 3] {
        let theta = if i == parts {
            angle
        } else {
            angle * i as f64 / parts as f64
        };
        [
            (radius * theta.cos()) as f32,
            (radius * theta.sin()) as f32,
            z as f32,
        ]
    }

    /// The triangle turned to face the way `towards` says from its middle.
    fn facing(tri: Tri, towards: &dyn Fn([f64; 3]) -> [f64; 3]) -> Tri {
        let [p, q, r] = tri.map(|v| v.map(f64::from));
        let middle: [f64; 3] = std::array::from_fn(|k| (p[k] + q[k] + r[k]) / 3.0);
        if dot(cross(sub(q, p), sub(r, p)), towards(middle)) < 0.0 {
            [tri[0], tri[2], tri[1]]
        } else {
            tri
        }
    }

    /// The triangles between two rows of points that have their own number of parts: they zigzag
    /// from one row to the other, and no two of them are coplanar.
    fn zigzag_strip(
        angle: f64,
        (a, b): (Row, Row),
        towards: &dyn Fn([f64; 3]) -> [f64; 3],
    ) -> Vec<Tri> {
        let point = |row: Row, i: usize| row_point(angle, row, i);
        let mut triangles = Vec::new();
        let (mut i, mut j) = (0, 0);
        while i < a.2 || j < b.2 {
            let next_a = j == b.2 || (i < a.2 && (i + 1) * b.2 <= (j + 1) * a.2);
            let tri = if next_a {
                i += 1;
                [point(a, i - 1), point(a, i), point(b, j)]
            } else {
                j += 1;
                [point(a, i), point(b, j), point(b, j - 1)]
            };
            triangles.push(facing(tri, towards));
        }
        triangles
    }

    /// A sector of an annulus (inner radius 6.1, outer 10, 10 tall, `angle` radians) with a groove
    /// in its inner wall (to radius 7.1, 3.6 mm wide at the floor, flanks that rise `flank` mm
    /// over the 1 mm they go in), the way an exporter writes it: every row of the inner wall has
    /// its own number of points along the arc, so the facets are triangles that zigzag between
    /// rows, and nothing but the two rows of corners on the edges of a flank says what surface it
    /// is.
    fn groove_sector(angle: f64, columns: usize, flank: f64, shift: f64) -> Vec<Tri> {
        let rows: [Row; 6] = [
            (6.1, 0.0, columns),
            (6.1, 3.0, columns + 1),
            (7.1, 3.0 + flank, columns),
            (7.1, 6.6, columns + 1),
            (6.1, 6.6 + flank, columns),
            (6.1, 10.0, columns + 1),
        ];
        // The outer wall has a row at the height of every row of the inner one, which is what the
        // ends have corners at.
        let outer: Vec<Row> = rows.iter().map(|r| (10.0, r.1, columns)).collect();
        let inward = |m: [f64; 3]| [-m[0], -m[1], 0.0];
        let outward = |m: [f64; 3]| [m[0], m[1], 0.0];
        let mut triangles = Vec::new();
        for pair in rows.windows(2) {
            triangles.extend(zigzag_strip(angle, (pair[0], pair[1]), &inward));
        }
        for pair in outer.windows(2) {
            triangles.extend(zigzag_strip(angle, (pair[0], pair[1]), &outward));
        }
        let floor = zigzag_strip(angle, (rows[0], outer[0]), &|_| [0.0, 0.0, -1.0]);
        let top = zigzag_strip(angle, (rows[5], outer[5]), &|_| [0.0, 0.0, 1.0]);
        triangles.extend(floor);
        triangles.extend(top);
        // The two ends, in the planes through the axis: the rows of the inner wall joined to the
        // outer wall by straight lines.
        for (theta, sign) in [(0.0, -1.0), (angle, 1.0)] {
            let aside = [-sign * f64::sin(theta), sign * f64::cos(theta), 0.0];
            let at = |radius: f64, z: f64| row_point(theta, (radius, z, 1), 1);
            for pair in rows.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let (lower, upper) = ((a.0, a.1), (b.0, b.1));
                let quad = [
                    at(lower.0, lower.1),
                    at(upper.0, upper.1),
                    at(10.0, upper.1),
                    at(10.0, lower.1),
                ];
                triangles.push(facing([quad[0], quad[1], quad[2]], &|_| aside));
                triangles.push(facing([quad[0], quad[2], quad[3]], &|_| aside));
            }
        }
        // Where a part of a few centimetres is in a model of a few hundred: the tolerance of a
        // model is eight units of the last place of its largest coordinate, and a fit is as near.
        turned(&triangles, [0.0; 3], [shift, -shift / 2.0, 20.0])
    }

    #[test]
    fn the_flanks_of_a_groove_are_cones_and_not_a_torus() {
        use crate::curved::Kind;
        // A groove with flanks at 45 degrees has its four rows of corners on one torus, and that
        // torus took both flanks, with what it grew over, and kept them: a facet across a flank
        // is off it by a tenth of a millimetre, and off a cone by a few microns.
        let found = found_in(&groove_sector(2.0, 40, 1.0, 100.0));
        let kinds: Vec<_> = found.iter().map(|f| f.0).collect();
        assert!(!kinds.contains(&Kind::Torus), "{kinds:?}");
        let cones: usize = found
            .iter()
            .filter(|f| f.0 == Kind::Cone)
            .map(|f| f.1)
            .sum();
        // The chords at the ends of the flanks are held to twice the boundary limit of a part of 21 mm across (1.3e-3), and
        // the fit leaves the facets next to them to the searches that follow: the cones have 57 triangles here, and had more
        // than 100 when the cap was 2e-3 whatever the size.
        assert!(cones >= 50, "{cones}: {kinds:?}");
    }

    #[test]
    fn a_fillet_of_a_few_facets_across_stays_a_torus() {
        use crate::curved::Kind;
        // Six facets across a quarter of a circle: no cone has all seven rows of corners.
        let found = found_in(&rounded_sector((20.0, FRAC_PI_2, 10.0), 1.0, (36, 6)));
        let tori = found.iter().filter(|f| f.0 == Kind::Torus).count();
        assert_eq!(tori, 1, "{found:?}");
    }

    #[test]
    fn the_fillets_of_a_chain_of_long_thin_strips_are_a_cylinder_each() {
        use crate::curved::Kind;
        // The top edge of a twelve-sided prism, rounded in 9 to 36 facets: every side is a strip many times as long as it is
        // wide that ends against the next at a mitre with an axis 30 degrees off, so a neighbourhood that crosses the short end
        // of a facet has two cylinders in it and no one cylinder fits it.
        for scale in [0.1, 1.0, 10.0] {
            for steps in [9, 18, 36] {
                for angles in [[0.0; 3], [0.4, -0.7, 1.1]] {
                    let prism = crate::testutil::polygon_with_rounded_top(
                        12,
                        30.0 * scale,
                        10.0 * scale,
                        0.8 * scale,
                        steps,
                    );
                    let shift = [3.0 * scale, -2.0 * scale, 7.0 * scale];
                    let found = found_in(&turned(&prism, angles, shift));
                    let cylinders = found.iter().filter(|f| f.0 == Kind::Cylinder).count();
                    assert_eq!(
                        cylinders, 12,
                        "x{scale} {steps} facets turned {angles:?}: {found:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_cone_fitted_through_a_strip_comes_to_its_axis_and_its_angle() {
        // The two rows of corners of a flank a millimetre wide, 500 mm from the origin (the
        // numbers of an f32), from a cone that is nine tenths of a degree off its axis.
        let flank = 0.9657f64;
        let half = 1.0f64.atan2(flank);
        let centre = [500.0, -250.0, 20.0];
        let mut points: Vec<[f64; 3]> = Vec::new();
        for (radius, z, count) in [(6.1, 3.0, 15usize), (7.1, 3.0 + flank, 16)] {
            for i in 0..count {
                let theta = 0.7 * i as f64 / (count - 1) as f64;
                let x = [
                    centre[0] + radius * theta.cos(),
                    centre[1] + radius * theta.sin(),
                    centre[2] + z,
                ];
                points.push(x.map(|c| f64::from(c as f32)));
            }
        }
        let tilt = 0.9f64.to_radians();
        let apex_z = centre[2] + 3.0 - 6.1 / half.tan() - 0.2;
        let start = surface(
            Family::Cone,
            &[
                tilt.sin(),
                0.0,
                tilt.cos(),
                centre[0],
                centre[1],
                apex_z,
                half - 0.4f64.to_radians(),
            ],
        );
        let fit = refine(&points, start, 5e-4, &mut 0).expect("a fit");
        let off = fit.axis()[2].abs().acos().to_degrees();
        assert!(off < 0.05, "the axis is {off} degrees off");
        let angle = (fit.p[6] - half).to_degrees();
        assert!(angle.abs() < 0.05, "the angle is {angle} degrees off");
    }

    #[test]
    fn a_flank_that_only_a_torus_fits_is_a_cone_when_the_torus_is_closed() {
        use crate::curved::Kind;
        // The corners of the two rows on the edges of a flank (a 46 degree cone between two bores)
        // are on a torus as much as on the cone. `candidates` gives the units of a face that it
        // takes apart to a round of seeds that the family of the face is closed to: this is that
        // round, on the units of the flank.
        let triangles = groove_sector(0.7, 14, 0.9657, 500.0);
        let closed = found_closed_to(&triangles, Family::Torus.bit());
        let cones: Vec<_> = closed.iter().filter(|f| f.0 == Kind::Cone).collect();
        assert!(!cones.is_empty(), "{closed:?}");
        for (_, _, surface) in &cones {
            let Curved::Cone(c) = surface else {
                unreachable!()
            };
            assert!((c.half_angle.to_degrees() - 46.0).abs() < 0.05, "{c:?}");
            assert!(c.axis[2].abs() > 0.999_999_6, "{c:?}");
        }
        assert!(closed.iter().all(|f| f.0 != Kind::Torus), "{closed:?}");
    }

    /// A plate with one corner rounded by a cylinder that goes through `arcs` (centre, radius, from angle, to angle,
    /// facets) one after the other, turned and scaled: the regions that `grow` finds, the corner's facets as one list
    /// of triangles per arc, and the part.
    fn plate_with_rounded_corner(
        arcs: &[([f64; 2], f64, f64, f64, usize)],
        side: f64,
        scale: f64,
        angles: [f64; 3],
    ) -> (Part, Regions, Vec<Vec<u32>>) {
        let mut outline: Vec<[f64; 2]> = vec![[0.0, 0.0], [side, 0.0]];
        let mut first = Vec::new();
        for (n, &(c, r, from, to, facets)) in arcs.iter().enumerate() {
            // An arc starts where the one before it ended.
            first.push(outline.len() - n.min(1));
            for k in usize::from(n > 0)..=facets {
                let a = from + (to - from) * k as f64 / facets as f64;
                outline.push([c[0] + r * a.cos(), c[1] + r * a.sin()]);
            }
        }
        outline.push([0.0, side]);
        let profile: Vec<[f32; 2]> = outline
            .iter()
            .map(|p| [(p[0] * scale) as f32, (p[1] * scale) as f32])
            .collect();
        let triangles = turned(
            &crate::testutil::prism(&profile, 0.0, (12.0 * scale) as f32),
            angles,
            [0.0; 3],
        );
        let part = part(&triangles);
        let regions = grow(&part.mesh, &part.topology);
        // The wall triangles of the arcs: the last two of the four that `prism` makes for a side of the outline.
        let mut found = vec![Vec::new(); arcs.len()];
        let mut side_index = first[0];
        for (k, &(_, _, _, _, facets)) in arcs.iter().enumerate() {
            for _ in 0..facets {
                found[k].extend([4 * side_index as u32 + 2, 4 * side_index as u32 + 3]);
                side_index += 1;
            }
        }
        (part, regions, found)
    }

    fn cylinder_about(
        centre: [f64; 2],
        radius: f64,
        scale: f64,
        angles: [f64; 3],
        tilt: f64,
        shift: f64,
    ) -> Curved {
        use crate::testutil::turn_by;
        let at = |x: f64, y: f64, z: f64| turn_by(angles, [x * scale, y * scale, z * scale]);
        let axis = at(tilt.sin(), 0.0, tilt.cos());
        let axis = {
            let o = turn_by(angles, [0.0; 3]);
            std::array::from_fn(|i| axis[i] - o[i])
        };
        Curved::Cylinder(Cylinder {
            origin: at(centre[0] + shift, centre[1], 0.0),
            axis,
            ref_dir: start_direction(axis),
            radius: radius * scale,
            concave: false,
        })
    }

    #[test]
    fn neighbouring_pieces_of_one_cylinder_with_numbers_of_their_own_are_one_surface() {
        // The corner of a plate, a quarter cylinder of radius 8 meshed in `facets`, found as two pieces whose
        // numbers are those of a fit of a few facets (a radius a few thousandths off, an axis a few hundredths of a
        // degree off): one surface fits both, and joined they are one face. The same at a tenth and ten times the
        // size, turned about a skew axis, and with a coarser and a finer mesh.
        use std::f64::consts::FRAC_PI_2;
        let side = 30.0;
        for (scale, angles, facets) in [
            (1.0, [0.0; 3], 24usize),
            (0.1, [0.0; 3], 24),
            (10.0, [0.0; 3], 24),
            (1.0, [0.4, -0.7, 1.1], 24),
            (1.0, [0.0; 3], 12),
            (1.0, [0.0; 3], 48),
        ] {
            let c = [side - 8.0, side - 8.0];
            let arcs = [(c, 8.0, 0.0, FRAC_PI_2, facets)];
            let (part, mut regions, found) = plate_with_rounded_corner(&arcs, side, scale, angles);
            let planar = regions.planes.len();
            let triangles = &found[0];
            let (low, high) = triangles.split_at(triangles.len() / 2);
            regions.original = regions.region_of.clone();
            regions.curved = vec![
                cylinder_about(c, 8.0 * 1.0004, scale, angles, 3e-4, 0.0),
                cylinder_about(c, 8.0 * 0.9996, scale, angles, -3e-4, 0.0),
            ];
            for &t in low {
                regions.region_of[t as usize] = planar as u32;
            }
            for &t in high {
                regions.region_of[t as usize] = planar as u32 + 1;
            }
            let before = regions.faces();
            assert_eq!(
                merge_fragments(&part.mesh, &part.topology, &mut regions),
                1,
                "x{scale} {angles:?} {facets}"
            );
            assert_eq!(regions.faces(), before - 1, "x{scale} {angles:?} {facets}");
            let owner = regions.region_of[triangles[0] as usize];
            assert!(
                triangles
                    .iter()
                    .all(|&t| regions.region_of[t as usize] == owner)
            );
            let Curved::Cylinder(joined) = regions.curved(owner) else {
                panic!("a cylinder");
            };
            assert!(
                (joined.radius - 8.0 * scale).abs() < 2e-4 * scale,
                "x{scale} {angles:?} {facets}: radius {}",
                joined.radius
            );
        }
    }

    /// A cone, a torus or a sphere that stands where a few facets of `cylinder` are (any family fits a few facets: the
    /// numbers are of no consequence, a piece is judged by the fit of the two together), whichever `family` is.
    fn small_piece_like(cylinder: &Curved, family: usize) -> Curved {
        let Curved::Cylinder(c) = cylinder else {
            panic!("a cylinder");
        };
        match family {
            0 => Curved::Cone(Cone {
                apex: std::array::from_fn(|i| c.origin[i] - 1e3 * c.radius * c.axis[i]),
                axis: c.axis,
                ref_dir: c.ref_dir,
                half_angle: 1e-3,
                base: 1e3 * c.radius,
                concave: false,
            }),
            1 => Curved::Torus(Torus {
                centre: std::array::from_fn(|i| c.origin[i] + 1e3 * c.radius * c.ref_dir[i]),
                axis: cross(c.axis, c.ref_dir),
                ref_dir: c.ref_dir,
                major: 1e3 * c.radius,
                minor: c.radius,
                concave: false,
            }),
            _ => Curved::Sphere(Sphere {
                centre: c.origin,
                axis: c.axis,
                ref_dir: c.ref_dir,
                radius: c.radius,
                concave: false,
            }),
        }
    }

    #[test]
    fn a_smaller_piece_of_another_family_is_one_face_with_the_cylinder_that_fits_both() {
        // The corner of a plate, a quarter cylinder of radius 8 found as a cylinder and, beside it, the last quarter of
        // its facets found as a cone, a torus or a sphere (a handful of facets fit every family): the corners of the
        // piece are on the cylinder, and joined they are one face of it. The same at a tenth and ten times the size and
        // turned about a skew axis. A second cylinder of radius 14 beside a cone is no part of the first.
        use std::f64::consts::FRAC_PI_2;
        let side = 30.0;
        for (scale, angles) in [
            (1.0, [0.0; 3]),
            (0.1, [0.0; 3]),
            (10.0, [0.0; 3]),
            (1.0, [0.4, -0.7, 1.1]),
        ] {
            for family in 0..3 {
                let c = [side - 8.0, side - 8.0];
                let arcs = [(c, 8.0, 0.0, FRAC_PI_2, 24usize)];
                let (part, mut regions, found) =
                    plate_with_rounded_corner(&arcs, side, scale, angles);
                let planar = regions.planes.len();
                let triangles = &found[0];
                let (most, few) = triangles.split_at(3 * triangles.len() / 4);
                regions.original = regions.region_of.clone();
                let cylinder = cylinder_about(c, 8.0, scale, angles, 0.0, 0.0);
                let small = small_piece_like(&cylinder, family);
                regions.curved = vec![cylinder, small];
                for &t in most {
                    regions.region_of[t as usize] = planar as u32;
                }
                for &t in few {
                    regions.region_of[t as usize] = planar as u32 + 1;
                }
                let before = regions.faces();
                assert_eq!(
                    merge_fragments(&part.mesh, &part.topology, &mut regions),
                    1,
                    "x{scale} {angles:?} family {family}"
                );
                assert_eq!(
                    regions.faces(),
                    before - 1,
                    "x{scale} {angles:?} family {family}"
                );
                let owner = regions.region_of[triangles[0] as usize];
                assert!(
                    triangles
                        .iter()
                        .all(|&t| regions.region_of[t as usize] == owner)
                );
                let Curved::Cylinder(joined) = regions.curved(owner) else {
                    panic!("a cylinder: x{scale} {angles:?} family {family}");
                };
                // The bigger piece keeps its numbers: a few facets do not move them.
                assert_eq!(
                    joined.radius,
                    8.0 * scale,
                    "x{scale} {angles:?} family {family}"
                );
            }
            // Beside a cylinder of radius 6, a quarter of the facets of one of radius 14 that it is tangent to, found as a
            // cone: no surface fits both.
            let quarter = std::f64::consts::FRAC_PI_4;
            let (r1, r2) = (6.0f64, 14.0f64);
            let c2y = side - r2;
            let c1 = [side - r1, c2y + (r2 - r1) * quarter.sin()];
            let p1 = [c1[0] + r1 * quarter.cos(), c1[1] + r1 * quarter.sin()];
            let c2 = [p1[0] - r2 * quarter.cos(), p1[1] - r2 * quarter.sin()];
            let arcs = [
                (c1, r1, 0.0, quarter, 16usize),
                (c2, r2, quarter, 2.0 * quarter, 16usize),
            ];
            let (part, mut regions, found) = plate_with_rounded_corner(&arcs, side, scale, angles);
            let planar = regions.planes.len();
            regions.original = regions.region_of.clone();
            let small = small_piece_like(&cylinder_about(c2, r2, scale, angles, 0.0, 0.0), 0);
            regions.curved = vec![cylinder_about(c1, r1, scale, angles, 0.0, 0.0), small];
            for (k, triangles) in found.iter().enumerate() {
                for &t in triangles {
                    regions.region_of[t as usize] = (planar + k) as u32;
                }
            }
            assert_eq!(
                merge_fragments(&part.mesh, &part.topology, &mut regions),
                0,
                "x{scale} {angles:?}"
            );
        }
    }

    #[test]
    fn neighbouring_cylinders_of_two_radii_are_not_joined() {
        // A corner rounded by a cylinder of radius 6 for the first half and one of radius 14 for the second, tangent
        // to it: the corners of the one are millimetres off the other and no surface fits both.
        let side: f64 = 30.0;
        let (r1, r2) = (6.0f64, 14.0f64);
        let quarter = std::f64::consts::FRAC_PI_4;
        // the second circle is tangent to the first at 45 degrees and ends on the top side
        let c2y = side - r2;
        let c1y = c2y + (r2 - r1) * quarter.sin();
        let c1 = [side - r1, c1y];
        let p1 = [c1[0] + r1 * quarter.cos(), c1[1] + r1 * quarter.sin()];
        let c2 = [p1[0] - r2 * quarter.cos(), p1[1] - r2 * quarter.sin()];
        assert!((c2[1] - c2y).abs() < 1e-9);
        for (scale, angles) in [(1.0, [0.0; 3]), (1.0, [0.4, -0.7, 1.1]), (0.1, [0.0; 3])] {
            let arcs = [
                (c1, r1, 0.0, quarter, 16usize),
                (c2, r2, quarter, 2.0 * quarter, 16usize),
            ];
            let (part, mut regions, found) = plate_with_rounded_corner(&arcs, side, scale, angles);
            let planar = regions.planes.len();
            regions.original = regions.region_of.clone();
            regions.curved = vec![
                cylinder_about(c1, r1, scale, angles, 0.0, 0.0),
                cylinder_about(c2, r2, scale, angles, 0.0, 0.0),
            ];
            for (k, triangles) in found.iter().enumerate() {
                for &t in triangles {
                    regions.region_of[t as usize] = (planar + k) as u32;
                }
            }
            let before = regions.faces();
            assert_eq!(
                merge_fragments(&part.mesh, &part.topology, &mut regions),
                0,
                "x{scale} {angles:?}"
            );
            assert_eq!(regions.faces(), before);
        }
    }

    #[test]
    fn a_countersink_that_the_rough_fit_misses_is_a_cone_by_the_full_fit() {
        use crate::curved::Kind;
        use crate::testutil::turn_by;
        // A 45 degree cone of two millimetres between a bore and a flat top, over 86 degrees, written by zigzags between rows
        // of corners: the rough fit of a seed leaves it a cone of another angle (60 degrees, its axis ten degrees off) that
        // most of the corners are not within the limit of, and the full one finds it. At a tenth, one and ten times the
        // size, turned by angles of no kind, a long way from the origin, and with the rows of corners of three meshes.
        let angles = [0.3, -0.5, 0.8];
        let axis = turn_by(angles, [0.0, 0.0, 1.0]);
        for scale in [0.1, 1.0, 10.0] {
            for columns in [9usize, 10, 11, 12] {
                let small: Vec<Tri> = countersink_sector(1.5, columns, 0.0)
                    .iter()
                    .map(|t| t.map(|v| v.map(|c| (f64::from(c) * scale) as f32)))
                    .collect();
                let found = found_in(&turned(
                    &small,
                    angles,
                    [100.0 * scale, -50.0 * scale, 20.0],
                ));
                let cones: Vec<_> = found.iter().filter(|f| f.0 == Kind::Cone).collect();
                assert_eq!(cones.len(), 1, "{scale} {columns}: {found:?}");
                let Curved::Cone(c) = &cones[0].2 else {
                    unreachable!()
                };
                assert!(
                    (c.half_angle.to_degrees() - 45.0).abs() < 0.05,
                    "{scale} {columns}: {c:?}"
                );
                let off = dot(unit(c.axis), axis).abs().acos().to_degrees();
                assert!(
                    off < 0.05,
                    "{scale} {columns}: the axis is {off} degrees off"
                );
                // Four strips of 2 * columns + 1 triangles.
                assert_eq!(
                    cones[0].1,
                    4 * (2 * columns + 1),
                    "{scale} {columns}: {found:?}"
                );
            }
        }
    }

    /// A sector of an annulus (outer radius 10, `angle` radians) with a bore that has a countersink (a 45 degree cone of two
    /// millimetres, from radius 2.75 to 4.75), written the way an exporter does: every row of the wall has its own number of
    /// points along the arc, so the facets zigzag between the rows and nothing but the rows of corners says what the cone is.
    fn countersink_sector(angle: f64, columns: usize, shift: f64) -> Vec<Tri> {
        let rows: [Row; 6] = [
            (2.75, -3.0, columns),
            (2.75, 0.0, columns + 1),
            (3.25, 0.5, columns),
            (3.75, 1.0, columns + 1),
            (4.25, 1.5, columns),
            (4.75, 2.0, columns + 1),
        ];
        let outer: Vec<Row> = rows.iter().map(|r| (10.0, r.1, columns)).collect();
        let inward = |m: [f64; 3]| [-m[0], -m[1], 0.0];
        let outward = |m: [f64; 3]| [m[0], m[1], 0.0];
        let mut triangles = Vec::new();
        for pair in rows.windows(2) {
            triangles.extend(zigzag_strip(angle, (pair[0], pair[1]), &inward));
        }
        for pair in outer.windows(2) {
            triangles.extend(zigzag_strip(angle, (pair[0], pair[1]), &outward));
        }
        triangles.extend(zigzag_strip(angle, (rows[0], outer[0]), &|_| {
            [0.0, 0.0, -1.0]
        }));
        triangles.extend(zigzag_strip(angle, (rows[5], outer[5]), &|_| {
            [0.0, 0.0, 1.0]
        }));
        for (theta, sign) in [(0.0, -1.0), (angle, 1.0)] {
            let aside = [-sign * f64::sin(theta), sign * f64::cos(theta), 0.0];
            let at = |radius: f64, z: f64| row_point(theta, (radius, z, 1), 1);
            for pair in rows.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let quad = [at(a.0, a.1), at(b.0, b.1), at(10.0, b.1), at(10.0, a.1)];
                triangles.push(facing([quad[0], quad[1], quad[2]], &|_| aside));
                triangles.push(facing([quad[0], quad[2], quad[3]], &|_| aside));
            }
        }
        turned(&triangles, [0.0; 3], [shift, -shift / 2.0, 20.0])
    }

    /// What `brep::outline_parts` counts: pieces, rim loops and corners where the outline touches itself.
    type Counts = (usize, usize, usize);

    /// The units of a block of `size.0` by `size.1` quads of the torus of a rounded sector (columns about the axis, rows
    /// across the tube, two triangles each), with the quads `cut` (counted from the corner of the block) left out, at
    /// `columns` columns, at `scale`, turned and moved when `placed`: the units, and the outline of them that
    /// `brep::outline_parts` counts, and what [`mended`] makes of them (the triangles that are left, their outline).
    fn a_torus_block(
        (columns, scale, placed): (usize, f64, bool),
        size: (usize, usize),
        cut: &[(usize, usize)],
    ) -> (Counts, Option<(usize, Counts)>) {
        let rows = 24;
        let flat = rounded_sector(
            (20.0 * scale, FRAC_PI_2, 10.0 * scale),
            scale,
            (columns, rows),
        );
        let triangles = if placed {
            turned(
                &flat,
                [0.4, -0.7, 1.1],
                [35.0 * scale, -20.0 * scale, 15.0 * scale],
            )
        } else {
            flat
        };
        let part = part(&triangles);
        assert_eq!(part.mesh.triangles.len(), triangles.len());
        let regions = grow(&part.mesh, &part.topology);
        let cx = build_context(
            &part.mesh,
            &part.topology,
            &part.positions,
            &regions,
            regions.tolerance,
        );
        let units = Units {
            cx: &cx,
            planar: regions.planes.len() as u32,
        };
        let around = Around::new(&cx);
        // `rounded_sector` writes 4 triangles (floor, top, two of the wall) and then 2 for each row of every column.
        let (c0, r0) = (columns / 2 - size.0 / 2, rows / 2 - size.1 / 2);
        let mut group: Vec<u32> = Vec::new();
        for i in 0..size.0 {
            for j in 0..size.1 {
                if !cut.contains(&(i, j)) {
                    let first = (c0 + i) * (4 + 2 * rows) + 4 + 2 * (r0 + j);
                    group.extend([first, first + 1].map(|t| units.of(t as u32)));
                }
            }
        }
        group.sort_unstable();
        group.dedup();
        let outline = |list: &[u32]| {
            let mut set = std::collections::HashSet::new();
            let mut tris = Vec::new();
            for &u in list {
                units.each_triangle(u, |t| {
                    set.insert(t);
                    tris.push(t);
                });
            }
            crate::brep::outline_parts(cx.topology, &tris, |t| set.contains(&t))
        };
        let before = outline(&group);
        let after =
            mended(&units, &around, &group).map(|kept| (weights_of(&units, &kept), outline(&kept)));
        (before, after)
    }

    #[test]
    fn a_face_whose_rim_touches_itself_is_mended_and_a_hole_or_a_ring_is_not() {
        // The same blocks of a torus at three tessellations, three sizes, turned and moved: no threshold goes with the mesh.
        for columns in [18, 36, 90] {
            for scale in [0.1, 1.0, 10.0] {
                for placed in [false, true] {
                    let at = (columns, scale, placed);
                    // A clean block stays as it is.
                    assert_eq!(a_torus_block(at, (4, 3), &[]), ((1, 1, 0), None), "{at:?}");
                    // A notch at a corner and a hole that touch at a vertex: one piece, one loop, one pinched corner.
                    let (before, after) = a_torus_block(at, (4, 3), &[(0, 0), (1, 1)]);
                    assert_eq!(before, (1, 1, 1), "{at:?}");
                    let (units, outline) = after.unwrap_or_else(|| panic!("mended {at:?}"));
                    assert_eq!(outline, (1, 1, 0), "{at:?}");
                    assert!((MIN_TRIANGLES..2 * 12).contains(&units), "{units} {at:?}");
                    // Two pieces that touch at one corner: the one that is kept is clean.
                    let touching: Vec<(usize, usize)> = (0..4)
                        .flat_map(|i| (0..4).map(move |j| (i, j)))
                        .filter(|&(i, j)| (i < 2) != (j < 2))
                        .collect();
                    let (before, after) = a_torus_block(at, (4, 4), &touching);
                    assert_eq!(before, (2, 1, 1), "{at:?}");
                    assert_eq!(after, Some((8, (1, 1, 0))), "{at:?}");
                    // Two pieces apart have a loop each: left as they are (a ring of a pin has two).
                    let (before, after) = a_torus_block(at, (5, 3), &[(2, 0), (2, 1), (2, 2)]);
                    assert_eq!(before, (2, 2, 0), "{at:?}");
                    assert_eq!(after, None, "{at:?}");
                    // A hole is not mended: `brep` takes no curved face with one.
                    let (before, after) = a_torus_block(at, (3, 3), &[(1, 1)]);
                    assert_eq!(before, (1, 2, 0), "{at:?}");
                    assert_eq!(after, None, "{at:?}");
                }
            }
        }
    }
}
