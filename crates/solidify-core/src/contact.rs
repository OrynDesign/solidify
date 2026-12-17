// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Surfaces that touch along a line or a ring, made to touch exactly.
//!
//! A chamfer ends in a cone that is tangent to the two chamfers, a rounded corner in a sphere that is tangent
//! to three fillets, a fillet round a boss in a torus that is tangent to the wall and to the top: in the design
//! each pair has one normal along the line or the ring where the two meet. Every surface was fitted on its own,
//! so they miss one another by a micron, and two surfaces that miss by `g` cross at an angle of `sqrt(2 g / r)`
//! (a micron on a radius of a millimetre: a tenth of a degree). A CAD kernel that works along the edge between
//! them takes that for a corner, and Press/Pull of a face beside it fails far oftener than for a pair that touches
//! to the rounding of the numbers. The flat faces and the cylinders are made tangent in `brep`; this does it for
//! the rest:
//!
//! * [`make_tangent`] moves the apex of a cone, the centre of a sphere or of a torus, by the least that puts it
//!   where the flat faces and the cylinders that it touches ask, and takes the angle of the cone from the flats
//!   and the radius from the cylinder; a cone that flat faces touch and cylinders end is also turned and slid so
//!   that its lines of contact go as near as they can to the corners where the cylinders meet the flat faces
//!   ([`fit_corners`]);
//! * [`ring`] is where two surfaces about one axis meet, from the surfaces and not from the corners that were found
//!   on it, so that the circle is on both to the rounding of the numbers and is tangent where they are;
//! * [`on_contact_line`] puts a corner where a straight line of contact meets the other surfaces of the corner, and
//!   [`across_the_band`] does so for a corner that the data cannot tell from one on the line;
//! * [`tangent_ring`] and [`on_contact_ring`] do the same for the circle along which a torus touches its cylinder or
//!   its flat face, or a sphere its cylinder.

use std::collections::{HashMap, HashSet};

use crate::Mesh;
use crate::brep::{Across, solve3};
use crate::curved::{Cone, Curved, Torus};
use crate::cylinder::{Cylinder, frame_of};
use crate::planar::{FREE, Plane, Regions};
use crate::step::format::snap;
use crate::topology::Topology;
use crate::validate::{cross, dot, norm, sub};

/// How far from touching, in tolerances, two surfaces may be and still be made to touch: each was fitted to corners
/// known to a tolerance, and a gap of that size is no feature of the part (the flat faces and the cylinders are made
/// tangent at the same distance in `brep`).
const CONTACT_TOLERANCES: f64 = 2.0;
/// How far, in radians, the direction of a surface may be from the one that makes it tangent to the next (the plane
/// of a cone's tangent at the angle of the cone, the axis of a fillet round the axis of its wall): the angle within
/// which every part of the converter takes two directions for one.
const CONTACT_ANGLE: f64 = 5e-3;
/// A surface that touches another to this share of the size of its numbers touches it exactly, as far as `f64` can
/// say (what [`make_tangent`] leaves is rounding, four orders of magnitude below).
const EXACT: f64 = 1e-11;
/// Lines of contact meet at a corner when a point is this near all of them, relative to the size of its numbers: a
/// hundred times what two surfaces made tangent leave.
const MEET: f64 = 1e2 * EXACT;
/// Surfaces are made to touch only where the noise of the numbers is at most this share of the tolerance: an `f32` coordinate
/// leaves a fifth of it or less, a number rounded to a lattice of a thousandth two fifths. A surface fitted to numbers that
/// coarse is no better known than the noise, and making two of them touch moves the corners found on them by as much, which
/// the result of such a mesh has no room for (a part rounded to two thousandths came to have corners 4.2 thousandths from it,
/// past the tolerance of 4 that rounded numbers are judged by).
const RESOLVED: f64 = 0.3;
/// A surface may end up this far from its corners, in tolerances, if it was no closer, and this much more than the
/// distance it was at: the rule by which `regular` turns a surface.
const BUDGET: f64 = 1.0;
pub(crate) const SLACK: f64 = 1.05;
/// The most rows (a flat face is one, a cylinder two) that one surface is made tangent to together: a corner of three
/// walls, or of two walls and a fillet, is four, the torus of a rounded corner (the top, the cylinder of the corner and the
/// two strips of the edge) is seven; more is a surface among the facets of something it is no tangent to.
const MOST_ROWS: usize = 8;

/// Do the numbers of the mesh that `regions` were found in say where surfaces touch (see [`RESOLVED`])?
pub(crate) fn resolved(regions: &Regions) -> bool {
    regions.noise <= RESOLVED * regions.tolerance
}

/// What `value` reads back as from twelve decimals, the precision the file gives the size of a surface (a radius, an
/// angle): a size is chosen to be what the file says, so that the surfaces that were made to touch still do in it.
fn written(value: f64) -> f64 {
    if value.abs() < 9e3 {
        (value * 1e12).round() / 1e12
    } else {
        value
    }
}

/// Gives every curved surface the sizes that twelve decimals can say (and the cone the ring, of the one that the file
/// describes it by, that makes its radius so): no change that a CAD kernel can see, and what the contact of two
/// surfaces made by [`make_tangent`] and by `brep::tangent_planes` is then not undone by the rounding of the file,
/// which would leave them a few picometres apart and so, by the square root, crossing at a ten-thousandth of a degree.
pub(crate) fn snap_sizes(regions: &mut Regions) {
    for surface in &mut regions.curved {
        match surface {
            Curved::Cylinder(c) => c.radius = written(c.radius),
            Curved::Sphere(s) => s.radius = written(s.radius),
            Curved::Torus(t) => {
                t.major = written(t.major);
                t.minor = written(t.minor);
            }
            Curved::Cone(c) => {
                c.half_angle = written(c.half_angle);
                let slope = c.half_angle.tan();
                c.base = written(c.base * slope) / slope;
            }
            Curved::Extrusion(_) => {}
        }
    }
}

/// A change that the contact asks of a surface besides moving it.
enum Change {
    /// The normal of a flat face that a cone is tangent to: the cone takes the axis and the angle that make it so.
    Flat([f64; 3]),
    /// The axis of the cylinder that a torus is coaxial with, or of the flat face a torus is square to.
    Axis([f64; 3]),
    /// The radius of a sphere, from the cylinder it touches.
    Radius(f64),
    /// The radius of the circle that a torus's tube follows, from the cylinder it touches.
    Major(f64),
    /// The radius of the tube of a torus, from the cylinder that goes on from it.
    Minor(f64),
}

/// The scale of the numbers of a point: what rounding is relative to.
fn scale(p: [f64; 3]) -> f64 {
    1.0 + norm(p)
}

/// Two rows (`direction`, `how far`) of what a surface asks of the place of its apex or centre.
type Rows = [([f64; 3], f64); 2];

/// The two ways a point may be off the axis of a cylinder as a row each (`direction`, `how far`): it is on the axis
/// when both are zero.
fn across_axis(cylinder: &Cylinder, p: [f64; 3]) -> Rows {
    let (u, v) = frame_of(cylinder.axis);
    let from = sub(p, cylinder.origin);
    [(u, dot(u, from)), (v, dot(v, from))]
}

/// The centre of the torus `t` from the axis of `cylinder`, across it: how far along the axis of the torus (`level`), and the
/// rest, in the plane of the circle that the tube follows.
fn off_cylinder(t: &Torus, cylinder: &Cylinder) -> (f64, [f64; 3]) {
    let from = sub(t.centre, cylinder.origin);
    let across: [f64; 3] =
        std::array::from_fn(|i| from[i] - dot(from, cylinder.axis) * cylinder.axis[i]);
    let level = dot(across, t.axis);
    (
        level,
        std::array::from_fn(|i| across[i] - level * t.axis[i]),
    )
}

/// What a flat face asks of the apex or the centre of `surface` for them to touch, as rows (the direction to move
/// along, how far the touch is missed by), and what else it asks.
fn flat_contact(
    surface: &Curved,
    plane: &Plane,
    limit: f64,
) -> Option<([f64; 3], f64, Option<Change>)> {
    let n = plane.normal;
    let missed = |anchor: [f64; 3], radius: f64| {
        let side = plane.distance(anchor);
        side - side.signum() * radius
    };
    let (gap, change) = match surface {
        Curved::Cone(c) => {
            // The planes tangent to a cone are the ones at the angle of its sides, through its apex.
            let along = dot(n, c.axis).abs();
            if (along - c.half_angle.sin()).abs() > CONTACT_ANGLE {
                return None;
            }
            (plane.distance(c.apex), Some(Change::Flat(n)))
        }
        Curved::Sphere(s) => (missed(s.centre, s.radius), None),
        Curved::Torus(t) => {
            // Only a plane square to the axis touches a torus along a ring.
            if norm(cross(n, t.axis)) > CONTACT_ANGLE {
                return None;
            }
            (missed(t.centre, t.minor), Some(Change::Axis(n)))
        }
        _ => return None,
    };
    (gap.abs() <= limit).then_some((n, gap, change))
}

/// What a cylinder that is coaxial with `surface` asks of its centre: to be on the axis (two rows), and the radius that
/// makes them touch along a ring.
fn round_contact(surface: &Curved, cylinder: &Cylinder, limit: f64) -> Option<(Rows, Vec<Change>)> {
    let (centre, changes) = match surface {
        Curved::Sphere(s) => {
            if (s.radius - cylinder.radius).abs() > limit {
                return None;
            }
            (s.centre, vec![Change::Radius(cylinder.radius)])
        }
        Curved::Torus(t) if dot(t.axis, cylinder.axis).abs() <= CONTACT_ANGLE => {
            // The tube goes on as the cylinder: the axis of the cylinder is tangent to the circle the tube follows, in its
            // plane (the centre is on the cylinder's axis along the axis of the torus: one row, and at the radius of
            // that circle from it across: another), and the tube is as wide as the cylinder.
            if (t.minor - cylinder.radius).abs() > limit {
                return None;
            }
            let (level, in_plane) = off_cylinder(t, cylinder);
            let distance = norm(in_plane);
            if distance == 0.0 || (distance - t.major).abs() > limit || level.abs() > limit {
                return None;
            }
            let towards = in_plane.map(|x| x / distance);
            let rows = [(t.axis, level), (towards, distance - t.major)];
            return Some((rows, vec![Change::Minor(cylinder.radius)]));
        }
        Curved::Torus(t) => {
            if norm(cross(t.axis, cylinder.axis)) > CONTACT_ANGLE {
                return None;
            }
            // The tube touches the cylinder at its outer or inner side: the radius of the circle it follows is
            // the cylinder's less or plus the tube, or the tube less the cylinder's.
            let major = [
                cylinder.radius - t.minor,
                cylinder.radius + t.minor,
                t.minor - cylinder.radius,
            ]
            .into_iter()
            .filter(|&m| m > 0.0)
            .min_by(|a, b| (a - t.major).abs().total_cmp(&(b - t.major).abs()))?;
            if (major - t.major).abs() > limit {
                return None;
            }
            (
                t.centre,
                vec![Change::Major(major), Change::Axis(cylinder.axis)],
            )
        }
        _ => return None,
    };
    let rows = across_axis(cylinder, centre);
    (norm([rows[0].1, rows[1].1, 0.0]) <= limit).then_some((rows, changes))
}

/// The axis nearest to `axis` that makes the same angle with all of the `flats` (their normals, either way round): the
/// planes that a cone is tangent to are each at the angle of its sides from its axis, and two chamfers a hair off
/// symmetric ask for an axis a hair off the fitted one. With one flat face, or more than three, the axis is where it was.
fn equal_angle_axis(axis: [f64; 3], flats: &[[f64; 3]]) -> [f64; 3] {
    let signed: Vec<[f64; 3]> = flats
        .iter()
        .map(|n| {
            if dot(*n, axis) < 0.0 {
                n.map(|x| -x)
            } else {
                *n
            }
        })
        .collect();
    // `m_j = n_0 - n_j`, and `m_j . axis = 0` for the others: the least turn is `axis - M'(M M')^-1 M axis`.
    let rows: Vec<[f64; 3]> = match &signed[..] {
        [first, rest @ ..] if (1..=2).contains(&rest.len()) => {
            rest.iter().map(|n| sub(*first, *n)).collect()
        }
        _ => return axis,
    };
    let along: Vec<f64> = rows.iter().map(|m| dot(*m, axis)).collect();
    let by = match rows[..] {
        [m] => {
            let weight = dot(m, m);
            if weight < 1e-24 {
                return axis;
            }
            m.map(|x| along[0] / weight * x)
        }
        [m, n] => {
            let (a, b, c) = (dot(m, m), dot(m, n), dot(n, n));
            let det = a * c - b * b;
            if det < 1e-24 {
                return axis;
            }
            let (x, y) = (
                (c * along[0] - b * along[1]) / det,
                (a * along[1] - b * along[0]) / det,
            );
            std::array::from_fn(|i| x * m[i] + y * n[i])
        }
        _ => return axis,
    };
    let turned: [f64; 3] = std::array::from_fn(|i| axis[i] - by[i]);
    let length = norm(turned);
    if length == 0.0 || norm(cross(turned.map(|x| x / length), axis)) > CONTACT_ANGLE {
        return axis;
    }
    turned.map(|x| x / length)
}

/// The regions of the triangles around every vertex of the triangles of a cone.
fn regions_around(
    mesh: &Mesh,
    regions: &Regions,
    triangles: &[Vec<u32>],
) -> HashMap<u32, Vec<u32>> {
    let mut wanted = vec![false; mesh.vertices.len()];
    for (k, list) in triangles.iter().enumerate() {
        if matches!(regions.curved[k], Curved::Cone(_)) {
            for &t in list {
                for v in mesh.triangles[t as usize] {
                    wanted[v as usize] = true;
                }
            }
        }
    }
    let mut around: HashMap<u32, Vec<u32>> = HashMap::new();
    for (t, &r) in regions.region_of.iter().enumerate() {
        if r != FREE {
            for v in mesh.triangles[t] {
                if wanted[v as usize] {
                    around.entry(v).or_default().push(r);
                }
            }
        }
    }
    for list in around.values_mut() {
        list.sort_unstable();
        list.dedup();
    }
    around
}

/// Where a cone ends against a cylinder at a flat face that it touches (a corner of the cone, the cylinder, that flat
/// face and another one that the cylinder touches): the point where the line along which the cylinder touches the other
/// flat face meets the flat face of the cone, as `(its number among the flats of the cone, the point)`.
fn corners_of_cone(
    mesh: &Mesh,
    regions: &Regions,
    around: &HashMap<u32, Vec<u32>>,
    cone_triangles: &[u32],
    flats: &[(u32, Plane)],
    limit: f64,
) -> Vec<(usize, [f64; 3])> {
    let mut found: Vec<(usize, [f64; 3])> = Vec::new();
    let mut seen = HashSet::new();
    for &t in cone_triangles {
        for v in mesh.triangles[t as usize] {
            let Some(regs) = around.get(&v).filter(|_| seen.insert(v)) else {
                continue;
            };
            let at = mesh.vertices[v as usize].map(f64::from);
            for &c in regs.iter().filter(|&&c| regions.is_curved(c)) {
                let Curved::Cylinder(cylinder) = regions.curved(c) else {
                    continue;
                };
                for (i, &(region, flat)) in flats.iter().enumerate() {
                    if !regs.contains(&region) {
                        continue;
                    }
                    for &j in regs
                        .iter()
                        .filter(|&&j| !regions.is_curved(j) && j != region)
                    {
                        let lines = contact_lines(
                            &[regions.planes[j as usize]],
                            &[Curved::Cylinder(*cylinder)],
                        );
                        let Some(line) = lines.first() else { continue };
                        let across = dot(flat.normal, line.direction);
                        if across.abs() < CONTACT_ANGLE {
                            continue;
                        }
                        let along = -flat.distance(line.point) / across;
                        let x: [f64; 3] =
                            std::array::from_fn(|k| line.point[k] + along * line.direction[k]);
                        let known = |&(n, p): &(usize, [f64; 3])| {
                            n == i && norm(sub(p, x)) < EXACT * scale(x)
                        };
                        if norm(sub(x, at)) <= limit && !found.iter().any(known) {
                            found.push((i, x));
                        }
                    }
                }
            }
        }
    }
    found
}

/// How far `x`, a point of `flat`, is from the line along which `cone` touches `flat`, in the flat face.
fn line_miss(cone: &Cone, flat: &Plane, x: [f64; 3]) -> f64 {
    let n = flat.normal;
    let in_flat: [f64; 3] = std::array::from_fn(|k| cone.axis[k] - dot(n, cone.axis) * n[k]);
    let length = norm(in_flat);
    let line = in_flat.map(|a| a / length);
    dot(sub(x, cone.apex), cross(n, line))
}

/// Does `flat` touch `cone`, whose corners are `size` from its apex at most and `before` from it at most? Its normal is at
/// the angle that the sides ask for within [`CONTACT_ANGLE`] and the angle that the corners leave open: sides known to
/// `before` over `size` cannot tell a `miss` that puts them no farther than that and the `limit` from the corners; and the
/// apex is no farther from it than that `miss` turned about the corners puts it, besides the `limit`.
fn touches(cone: &Cone, flat: &Plane, size: f64, limit: f64, before: f64) -> bool {
    let miss = (dot(flat.normal, cone.axis).abs() - cone.half_angle.sin()).abs();
    miss <= CONTACT_ANGLE
        && size * miss <= limit + before
        && flat.distance(cone.apex).abs() <= limit + size * miss
}

/// The cone tangent to every one of the `flats` (the apex on each, the angle of its sides to the axis the one that makes
/// the flat face touch it) and square to every one of the `caps` (the normals of the flat faces across its axis, which
/// end it in a ring), whose line of contact with each flat goes as near as it can to the `corners` on it (`(flat,
/// point)`), where the cylinders that end the cone meet the flat faces, and whose surface goes as near as it can to its
/// own `vertices`: the least move from `cone` that does it. The flat faces and the caps count a thousand times as much as
/// the corners and the vertices, and are then made exact. `size` is the reach of the cone, which turns a change of angle
/// into a length.
fn fit_corners(
    cone: &Cone,
    flats: &[Plane],
    caps: &[[f64; 3]],
    corners: &[(usize, [f64; 3])],
    vertices: &[[f64; 3]],
    size: f64,
) -> Option<Cone> {
    let (u, v) = frame_of(cone.axis);
    let signs: Vec<f64> = flats
        .iter()
        .map(|f| dot(f.normal, cone.axis).signum())
        .collect();
    // The unknowns, all lengths: the move of the apex, the turn of the axis towards `u` and `v` and the change of the
    // angle, each times `size`.
    let built = |q: &[f64; 6]| -> Cone {
        let turned: [f64; 3] =
            std::array::from_fn(|i| cone.axis[i] + (q[3] * u[i] + q[4] * v[i]) / size);
        let length = norm(turned);
        Cone {
            apex: std::array::from_fn(|i| cone.apex[i] + q[i]),
            axis: turned.map(|x| x / length),
            half_angle: cone.half_angle + q[5] / size,
            ..*cone
        }
    };
    // The rows of the flat faces (two each) and then those of the corners.
    let residual = |q: &[f64; 6]| -> Vec<f64> {
        let c = built(q);
        let mut r = Vec::new();
        for (flat, sign) in flats.iter().zip(&signs) {
            r.push(flat.distance(c.apex));
            r.push(size * (sign * dot(flat.normal, c.axis) - c.half_angle.sin()));
        }
        for n in caps {
            r.extend(cross(c.axis, *n).map(|x| size * x));
        }
        for &(i, x) in corners {
            r.push(line_miss(&c, &flats[i], x));
        }
        let surface = Curved::Cone(c);
        r.extend(vertices.iter().map(|&v| surface.distance(v)));
        r
    };
    let tight = 2 * flats.len() + 3 * caps.len();
    let q = least_change(&residual, tight, size, EXACT * 1e-2 * scale(cone.apex))?;
    Some(built(&q))
}

/// What a torus touches exactly, for [`fit_torus`].
enum Contact {
    /// A flat face square to the axis, on the side of the centre that `side` (the sign of the distance) says: the centre is
    /// the width of the tube from it.
    Flat { plane: Plane, side: f64 },
    /// A cylinder about the axis (the wall that the tube rounds), the circle that the tube follows being of the radius
    /// `a * radius + b * minor`.
    Wall { cylinder: Cylinder, a: f64, b: f64 },
    /// A cylinder that the tube goes on as: its axis is in the plane of the circle that the tube follows and tangent to it,
    /// and its radius is the width of the tube.
    Tube(Cylinder),
}

impl Contact {
    /// How far the point `p` is from the surface that the torus touches.
    fn distance(&self, p: [f64; 3]) -> f64 {
        match self {
            Contact::Flat { plane, .. } => plane.distance(p),
            Contact::Wall { cylinder, .. } | Contact::Tube(cylinder) => {
                Curved::Cylinder(*cylinder).distance(p)
            }
        }
    }
}

/// The torus that touches every one of the `contacts` exactly and goes as near as it can to its own `vertices`: the least
/// move from `torus` that does it (`None` where it touches them all already, or where they ask different things of it). As
/// for [`fit_corners`], the contacts count a thousand times as much as the vertices, and are then made exact; `size` is the
/// reach of the torus, which turns a turn of its axis into a length.
fn fit_torus(
    torus: &Torus,
    contacts: &[Contact],
    vertices: &[[f64; 3]],
    size: f64,
) -> Option<Torus> {
    let (u, v) = frame_of(torus.axis);
    // The unknowns, all lengths: the move of the centre, the turn of the axis towards `u` and `v` times `size`, and the
    // changes of the radius of the circle and of the tube.
    let built = |q: &[f64; 7]| -> Torus {
        let turned: [f64; 3] =
            std::array::from_fn(|i| torus.axis[i] + (q[3] * u[i] + q[4] * v[i]) / size);
        let length = norm(turned);
        Torus {
            centre: std::array::from_fn(|i| torus.centre[i] + q[i]),
            axis: turned.map(|x| x / length),
            major: torus.major + q[5],
            minor: torus.minor + q[6],
            ..*torus
        }
    };
    let residual = |q: &[f64; 7]| -> Vec<f64> {
        let t = built(q);
        let mut r = Vec::new();
        for contact in contacts {
            match contact {
                Contact::Flat { plane, side } => {
                    r.push(side * plane.distance(t.centre) - t.minor);
                    r.extend(cross(t.axis, plane.normal).map(|x| size * x));
                }
                Contact::Wall { cylinder, a, b } => {
                    r.extend(cross(t.axis, cylinder.axis).map(|x| size * x));
                    r.extend(across_axis(cylinder, t.centre).map(|row| row.1));
                    r.push(t.major - (a * cylinder.radius + b * t.minor));
                }
                Contact::Tube(cylinder) => {
                    r.push(size * dot(t.axis, cylinder.axis));
                    let (level, in_plane) = off_cylinder(&t, cylinder);
                    r.extend([level, norm(in_plane) - t.major, t.minor - cylinder.radius]);
                }
            }
        }
        let surface = Curved::Torus(t);
        r.extend(vertices.iter().map(|&v| surface.distance(v)));
        r
    };
    let tight: usize = contacts
        .iter()
        .map(|c| match c {
            Contact::Flat { .. } | Contact::Tube(_) => 4,
            Contact::Wall { .. } => 6,
        })
        .sum();
    let exact = EXACT * 1e-2 * scale(torus.centre);
    if residual(&[0.0; 7])[..tight]
        .iter()
        .all(|x| x.abs() <= exact)
    {
        return None;
    }
    Some(built(&least_change(&residual, tight, size, exact)?))
}

/// The least change `q` of `N` unknowns (all lengths, from nothing) that closes the first `tight` rows of `residual` to within
/// `exact` and leaves the others as small as it can: `(J' W J + damping) d = -J' W r` (`W` the weights, `J` by central
/// differences, `size` the reach of what is changed), the first rows counting a thousand times as much as the others, and
/// then made exact with the least change from there.
fn least_change<const N: usize>(
    residual: &dyn Fn(&[f64; N]) -> Vec<f64>,
    tight: usize,
    size: f64,
    exact: f64,
) -> Option<[f64; N]> {
    // The step over the first `rows` rows.
    let step = |q: &[f64; N], rows: usize, weight: f64| -> Option<[f64; N]> {
        let r = residual(q);
        let h = 1e-6 * size;
        let mut jacobian = vec![[0.0; N]; r.len()];
        for k in 0..N {
            let (mut up, mut down) = (*q, *q);
            up[k] += h;
            down[k] -= h;
            let (above, below) = (residual(&up), residual(&down));
            for (row, (a, b)) in jacobian.iter_mut().zip(above.iter().zip(&below)) {
                row[k] = (a - b) / (2.0 * h);
            }
        }
        let (mut gram, mut asked) = ([[0.0; N]; N], [0.0; N]);
        for (n, (row, r)) in jacobian.iter().zip(&r).enumerate().take(rows) {
            let w = if n < tight { weight } else { 1.0 };
            for i in 0..N {
                asked[i] -= w * w * row[i] * r;
                for j in 0..N {
                    gram[i][j] += w * w * row[i] * row[j];
                }
            }
        }
        // A hair of damping, of the size of the weighted rows: a direction that only the vertices ask something of stays
        // nearly where it was fitted (the data cannot tell it, and a surface that moves far along it leaves the ones next to it
        // a hair off).
        let damping = 1e-10 * (0..N).map(|i| gram[i][i]).fold(0.0, f64::max);
        for (i, row) in gram.iter_mut().enumerate() {
            row[i] += damping;
        }
        solve(gram, asked)
    };
    let mut q = [0.0; N];
    for _ in 0..6 {
        let d = step(&q, usize::MAX, 1e3)?;
        for i in 0..N {
            q[i] += d[i];
        }
    }
    for _ in 0..4 {
        if residual(&q)[..tight].iter().all(|x| x.abs() <= exact) {
            return Some(q);
        }
        let d = step(&q, tight, 1.0)?;
        for i in 0..N {
            q[i] += d[i];
        }
    }
    residual(&q)[..tight]
        .iter()
        .all(|x| x.abs() <= exact)
        .then_some(q)
}

/// The solution of a system of `N` equations, or `None` where it has none.
fn solve<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> Option<[f64; N]> {
    for col in 0..N {
        let pivot = (col..N).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-300 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        let pivot_row = a[col];
        for row in col + 1..N {
            let factor = a[row][col] / pivot_row[col];
            for (x, p) in a[row][col..].iter_mut().zip(&pivot_row[col..]) {
                *x -= factor * p;
            }
            b[row] -= factor * b[col];
        }
    }
    let mut x = [0.0; N];
    for row in (0..N).rev() {
        let mut sum = b[row];
        for k in row + 1..N {
            sum -= a[row][k] * x[k];
        }
        x[row] = sum / a[row][row];
    }
    Some(x)
}

/// Makes every cone, sphere and torus exactly tangent to the flat faces and the cylinders that touch it, where they
/// touch to within [`CONTACT_TOLERANCES`] of one another: the apex of the cone, or the centre of the sphere or the
/// torus, moves by the least that puts it where all of them ask (the planes and the cylinders carry far more
/// triangles, so they stay), the half angle of a cone is the angle of the flats, and the radius of a sphere or of a
/// torus is what the cylinder it touches asks. The move is kept only where the corners of the surface are still as
/// near it as they were (see [`BUDGET`]): what the data cannot tell from tangent is made so. `with_corners` says whether
/// a cone is also fitted to the corners where the cylinders that end it meet its flat faces ([`fit_corners`]).
///
/// A cone or a torus that this leaves as it was, because the flat face or the cylinder is farther than the limit from
/// its apex or its centre but touches it to within what its own corners can tell, is then refitted ([`fit_corners`],
/// [`fit_torus`]) to the least change that makes it touch them all exactly and leaves it as near its corners as it was.
/// The corners within the limit of what it touches say nothing of it that they do not already say of that surface (a
/// corner of the cone a lateral `x` from its line of contact is `x^2 / 2r` off the cone), so they are left out.
pub(crate) fn make_tangent(
    mesh: &Mesh,
    topology: &Topology,
    regions: &mut Regions,
    with_corners: bool,
) {
    let planes = regions.planes.len();
    // No surface moves farther than a vertex may from the result of the search without fitting (`Regions::reach`), and
    // no corner of it may end up farther off it than a corner on an edge may be (`Regions::budget` and the boundary
    // tolerance), or the face goes back to triangles: the same limits that the corners are placed within.
    let limit = (CONTACT_TOLERANCES * regions.tolerance).min(regions.reach);
    let ceiling = regions.boundary_tolerance.min(regions.budget);
    if limit <= 0.0 || !resolved(regions) {
        return;
    }
    let mut touching: Vec<Vec<u32>> = vec![Vec::new(); regions.curved.len()];
    let mut triangles: Vec<Vec<u32>> = vec![Vec::new(); regions.curved.len()];
    for (t, &r) in regions.region_of.iter().enumerate() {
        if regions.is_curved(r) {
            triangles[r as usize - planes].push(t as u32);
        }
    }
    for &[t, u] in &topology.edge_triangles {
        let (a, b) = (regions.region_of[t as usize], regions.region_of[u as usize]);
        if a != b && a != FREE && b != FREE {
            for (own, other) in [(a, b), (b, a)] {
                if regions.is_curved(own) {
                    touching[own as usize - planes].push(other);
                }
            }
        }
    }
    let corner = |v: u32| mesh.vertices[v as usize].map(f64::from);
    // The farthest that a corner of the surface `k` is from `s`.
    let off = |k: usize, s: &Curved| {
        triangles[k]
            .iter()
            .flat_map(|&t| mesh.triangles[t as usize])
            .map(|v| s.distance(corner(v)).abs())
            .fold(0.0, f64::max)
    };
    // The corners of the triangles of the surface `k`, each once.
    let vertices_of = |k: usize| -> Vec<[f64; 3]> {
        let mut vertices: Vec<u32> = triangles[k]
            .iter()
            .flat_map(|&t| mesh.triangles[t as usize])
            .collect();
        vertices.sort_unstable();
        vertices.dedup();
        vertices.into_iter().map(corner).collect()
    };
    // The root of the mean square of the distances of `vertices` from `s`.
    let rms = |vertices: &[[f64; 3]], s: &Curved| -> f64 {
        (vertices.iter().map(|&v| s.distance(v).powi(2)).sum::<f64>()
            / vertices.len().max(1) as f64)
            .sqrt()
    };
    let around = regions_around(mesh, regions, &triangles);
    let originals = regions.curved.clone();
    for k in 0..regions.curved.len() {
        let surface = regions.curved[k].clone();
        if !matches!(
            surface,
            Curved::Cone(_) | Curved::Sphere(_) | Curved::Torus(_)
        ) {
            continue;
        }
        touching[k].sort_unstable();
        touching[k].dedup();
        let mut rows: Vec<([f64; 3], f64)> = Vec::new();
        let mut changes: Vec<Change> = Vec::new();
        // The cylinders first: they may change the radius, which the flat faces are then touched with.
        for &r in touching[k].iter().filter(|&&r| regions.is_curved(r)) {
            if let Curved::Cylinder(cylinder) = regions.curved(r)
                && let Some((across, wanted)) = round_contact(&surface, cylinder, limit)
            {
                rows.extend(across);
                changes.extend(wanted);
            }
        }
        let sized = match (
            &surface,
            changes.iter().find_map(|c| {
                if let Change::Radius(r) = c {
                    Some(*r)
                } else {
                    None
                }
            }),
        ) {
            (Curved::Sphere(s), Some(radius)) => {
                Curved::Sphere(crate::curved::Sphere { radius, ..*s })
            }
            _ => surface.clone(),
        };
        let mut flat_planes: Vec<(u32, Plane)> = Vec::new();
        for &r in touching[k].iter().filter(|&&r| !regions.is_curved(r)) {
            if let Some((n, gap, change)) = flat_contact(&sized, &regions.planes[r as usize], limit)
            {
                rows.push((n, gap));
                if change.is_some() && matches!(surface, Curved::Cone(_)) {
                    flat_planes.push((r, regions.planes[r as usize]));
                }
                changes.extend(change);
            }
        }
        if rows.is_empty() || rows.len() > MOST_ROWS {
            continue;
        }
        // The least move that closes every gap, `n_i . y = -gap_i` for every row: `(sum n n') y = -sum gap n`, with a hair
        // of damping for the directions that no row asks anything of, which stay put (and for rows that are parallel,
        // which meet halfway).
        let mut gram = [[0.0; 3]; 3];
        let mut asked = [0.0; 3];
        for &(n, gap) in &rows {
            for i in 0..3 {
                asked[i] -= gap * n[i];
                for j in 0..3 {
                    gram[i][j] += n[i] * n[j];
                }
            }
        }
        for (i, row) in gram.iter_mut().enumerate() {
            row[i] += 1e-9;
        }
        let Some(by) = solve3(gram, asked) else {
            continue;
        };
        let moved = match surface.clone() {
            Curved::Cone(mut c) => {
                let fitted = c;
                c.apex = std::array::from_fn(|i| c.apex[i] + by[i]);
                let flats: Vec<[f64; 3]> = changes
                    .iter()
                    .filter_map(|c| {
                        if let Change::Flat(n) = c {
                            Some(*n)
                        } else {
                            None
                        }
                    })
                    .collect();
                let axis = equal_angle_axis(c.axis, &flats);
                if let Some(first) = flats.first() {
                    c.half_angle = dot(*first, axis).abs().asin();
                }
                let mut tangent = Cone { axis, ..c };
                // Where the cylinders that end the cone meet its flat faces, its lines of contact with them go as near as the
                // data allow: turning the cone about its apex to touch them leaves the line the better part of a hundredth
                // of a millimetre from where the line of the cylinder meets the flat face.
                let corners = if with_corners {
                    corners_of_cone(mesh, regions, &around, &triangles[k], &flat_planes, limit)
                } else {
                    Vec::new()
                };
                if !corners.is_empty() {
                    let size = triangles[k]
                        .iter()
                        .flat_map(|&t| mesh.triangles[t as usize])
                        .map(|v| norm(sub(corner(v), fitted.apex)))
                        .fold(limit, f64::max);
                    let flat_faces: Vec<Plane> = flat_planes.iter().map(|f| f.1).collect();
                    let miss = |cone: &Cone| {
                        let miss =
                            |&(i, x): &(usize, [f64; 3])| line_miss(cone, &flat_faces[i], x).abs();
                        corners.iter().map(miss).fold(0.0, f64::max)
                    };
                    // (Not where the corners are on the lines to the rounding of the numbers: there is nothing to
                    // put right, and the cone would be fitted to the noise.)
                    if miss(&tangent) > regions.noise
                        && let Some(near) =
                            fit_corners(&fitted, &flat_faces, &[], &corners, &[], size)
                        && miss(&near) < miss(&tangent)
                    {
                        tangent = near;
                    }
                }
                // (`placed` starts the circles of the surface where those of every surface about this axis start.)
                let (axis, apex) = (tangent.axis, tangent.apex);
                let cone = Curved::Cone(tangent);
                if axis == fitted.axis {
                    cone
                } else {
                    cone.placed(axis, apex)
                }
            }
            Curved::Sphere(mut s) => {
                s.centre = std::array::from_fn(|i| s.centre[i] + by[i]);
                for change in &changes {
                    if let Change::Radius(r) = change {
                        s.radius = *r;
                    }
                }
                Curved::Sphere(s)
            }
            Curved::Torus(mut t) => {
                t.centre = std::array::from_fn(|i| t.centre[i] + by[i]);
                for change in &changes {
                    match change {
                        Change::Major(m) => t.major = *m,
                        Change::Minor(m) => t.minor = *m,
                        _ => {}
                    }
                }
                // Coaxial with the cylinder it touches or square to the flat face it touches; the cylinder (first
                // in the list) before the flat face.
                let wanted = changes.iter().find_map(|c| {
                    if let Change::Axis(a) = c {
                        Some(*a)
                    } else {
                        None
                    }
                });
                let moved = Curved::Torus(t);
                match wanted.map(|a| a.map(|x| dot(a, t.axis).signum() * x)) {
                    Some(axis) if axis != t.axis => moved.placed(axis, t.centre),
                    _ => moved,
                }
            }
            other => other,
        };
        let before = off(k, &surface);
        let allowed = (BUDGET * regions.tolerance).max(SLACK * before);
        if off(k, &moved) <= allowed.min(ceiling.max(before)) {
            regions.curved[k] = moved;
        }
    }
    // A flat face that touches a cone at the angle of its sides, and is not touched above because its distance from the apex
    // is past the limit, is still touched if the cone that touches it and is nearest to its own corners (the move above
    // takes the apex and the angle from the flat faces alone) is as near them as the rule above asks. The apex is where the
    // sides turn about, and sides a hair `miss` off the angle of the flat face put it `miss` times its distance from the
    // corners off the flat face; sides are known to no better than the corners are from them, over that distance.
    for k in 0..regions.curved.len() {
        let Curved::Cone(cone) = regions.curved[k].clone() else {
            continue;
        };
        let corners_of_k = vertices_of(k);
        let size = corners_of_k
            .iter()
            .map(|&v| norm(sub(v, cone.apex)))
            .fold(limit, f64::max);
        let before = off(k, &originals[k]);
        let exact = EXACT * 1e-2 * scale(cone.apex);
        let mut flat_planes: Vec<(u32, Plane)> = Vec::new();
        let mut touched = true;
        for &r in touching[k].iter().filter(|&&r| !regions.is_curved(r)) {
            let flat = regions.planes[r as usize];
            if touches(&cone, &flat, size, limit, before) {
                flat_planes.push((r, flat));
                let miss = (dot(flat.normal, cone.axis).abs() - cone.half_angle.sin()).abs();
                touched &= flat.distance(cone.apex).abs() <= exact && size * miss <= exact;
            }
        }
        if flat_planes.is_empty() || touched {
            continue;
        }
        let flats: Vec<Plane> = flat_planes.iter().map(|f| f.1).collect();
        // The corners that no flat face that touches the cone is within `limit` of: a corner that is lies on that flat face
        // as far as the data tell, and the flat face is not the cone (a corner of it a lateral `x` from the line of contact is
        // `x^2 / 2 rho` off the cone, whatever `rho` the cone has there, and the triangles of the two share such corners),
        // so it says nothing of the cone that it does not already say of the flat face.
        let vertices: Vec<[f64; 3]> = corners_of_k
            .into_iter()
            .filter(|&v| flats.iter().all(|f| f.distance(v).abs() > limit))
            .collect();
        // The directions that the axis is parallel to: the flat faces across it, where the sides end in a ring (it is a circle
        // in them only if the axis is square to them).
        let caps: Vec<[f64; 3]> = touching[k]
            .iter()
            .filter(|&&r| !regions.is_curved(r))
            .map(|&r| regions.planes[r as usize].normal)
            .filter(|&n| norm(cross(n, cone.axis)) <= CONTACT_ANGLE)
            .collect();
        let corners = if with_corners {
            corners_of_cone(mesh, regions, &around, &triangles[k], &flat_planes, limit)
        } else {
            Vec::new()
        };
        let was = rms(&vertices, &originals[k]);
        let attempts: &[&[(usize, [f64; 3])]] = if corners.is_empty() {
            &[&[]]
        } else {
            &[&corners, &[]]
        };
        for &rows in attempts {
            let Some(near) = fit_corners(&cone, &flats, &caps, rows, &vertices, size) else {
                continue;
            };
            let moved = Curved::Cone(near).placed(near.axis, near.apex);
            // (The farthest corner is no measure of a cone beside a flat face that touches it: a vertex of the flat face a hair
            // from the line is as near the cone as the corners of the cone are, and the corners of the triangles of the cone
            // are mixed with such vertices; the root of the mean square is.)
            let kept = rms(&vertices, &moved) <= SLACK * was.max(regions.tolerance)
                && off(k, &moved) <= ceiling.max(before);
            if kept {
                regions.curved[k] = moved;
                break;
            }
        }
    }
    // A torus that flat faces and cylinders touch within what its corners cannot tell (the radius of its tube, that of the
    // circle it follows and the place of its centre trade against each other along a short arc, `before` of one for another)
    // and that is not exactly tangent to them above: the torus that touches them all and is nearest to its own corners, if
    // it is as near them as the rule above asks. A flat face or a cylinder is touched if the torus is turned to it by an
    // angle that puts its corners no farther off than `reach`, and its gaps are no more than that.
    for k in 0..regions.curved.len() {
        let Curved::Torus(torus) = regions.curved[k].clone() else {
            continue;
        };
        let corners_of_k = vertices_of(k);
        let size = corners_of_k
            .iter()
            .map(|&v| norm(sub(v, torus.centre)))
            .fold(limit, f64::max);
        let before = off(k, &originals[k]);
        let reach = limit + before;
        let mut contacts: Vec<Contact> = Vec::new();
        for &r in &touching[k] {
            if !regions.is_curved(r) {
                let plane = regions.planes[r as usize];
                let (turn, side) = (
                    norm(cross(plane.normal, torus.axis)),
                    plane.distance(torus.centre),
                );
                if turn <= CONTACT_ANGLE
                    && size * turn <= reach
                    && (side.abs() - torus.minor).abs() <= reach
                {
                    contacts.push(Contact::Flat {
                        plane,
                        side: side.signum(),
                    });
                }
            } else if let Curved::Cylinder(cylinder) = *regions.curved(r) {
                let (turn, square) = (
                    norm(cross(cylinder.axis, torus.axis)),
                    dot(cylinder.axis, torus.axis).abs(),
                );
                if turn <= CONTACT_ANGLE && size * turn <= reach {
                    let across = across_axis(&cylinder, torus.centre);
                    let wall = |(a, b): (f64, f64)| a * cylinder.radius + b * torus.minor;
                    let nearest = [(1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                        .into_iter()
                        .filter(|&ab| wall(ab) > 0.0)
                        .min_by(|&x, &y| {
                            (torus.major - wall(x))
                                .abs()
                                .total_cmp(&(torus.major - wall(y)).abs())
                        });
                    if let Some((a, b)) = nearest
                        && norm([across[0].1, across[1].1, 0.0]) <= reach
                        && (torus.major - wall((a, b))).abs() <= reach
                    {
                        contacts.push(Contact::Wall { cylinder, a, b });
                    }
                } else if square <= CONTACT_ANGLE && size * square <= reach {
                    let (level, in_plane) = off_cylinder(&torus, &cylinder);
                    if level.abs() <= reach
                        && (norm(in_plane) - torus.major).abs() <= reach
                        && (torus.minor - cylinder.radius).abs() <= reach
                    {
                        contacts.push(Contact::Tube(cylinder));
                    }
                }
            }
        }
        if contacts.is_empty() || contacts.len() > MOST_ROWS {
            continue;
        }
        // The corners that none of the surfaces it touches is within `limit` of, as for a cone above.
        let vertices: Vec<[f64; 3]> = corners_of_k
            .into_iter()
            .filter(|&v| contacts.iter().all(|c| c.distance(v).abs() > limit))
            .collect();
        let Some(near) = fit_torus(&torus, &contacts, &vertices, size) else {
            continue;
        };
        let moved = Curved::Torus(near).placed(near.axis, near.centre);
        let was = rms(&vertices, &originals[k]);
        let kept = rms(&vertices, &moved) <= SLACK * was.max(regions.tolerance)
            && off(k, &moved) <= ceiling.max(before);
        if kept {
            regions.curved[k] = moved;
        }
    }
    // In every exact build, the ones that leave out the corners of the cones too: a file that `made_exact` keeps without
    // them is one whose corners are as far off as these gaps make them.
    meet_lines(mesh, topology, regions, limit, ceiling);
}

/// What a surface is to [`meet_lines`].
#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Flat,
    Cylinder,
    Cone,
    /// A torus, a sphere or a free-form wall: slid by no one.
    Other,
}

/// How a row of [`meet_lines`] is to be closed.
#[derive(Clone, Copy, PartialEq)]
enum Need {
    /// A contact that holds already, to the rounding of the numbers, and is to go on holding.
    Hold,
    /// The gap between two lines of contact at a corner, which is to close if the contacts and the other gaps allow it.
    Meet,
    /// A gap that is closed already, to the rounding of the numbers: it is to stay closed, or is given up like a `Meet`
    /// where the others leave no room, and is no reason in itself to slide anything.
    Keep,
}

/// An unknown of [`meet_lines`]: a region and which of its numbers (the offset of a flat face; the two ways across the
/// axis of a cylinder; the three coordinates of the apex of a cone).
type Slide = (usize, usize);

/// The most rows of a group that [`slide_group`] solves together (the largest in the reference CAD parts has 133), and the most gaps it gives
/// up for the rest to close (the worst first).
const MOST_SLIDE_ROWS: usize = 400;
const MOST_GIVEN_UP: usize = 16;

/// A linear row of [`meet_lines`]: `sum coefficient * unknown = wanted`.
struct Tie {
    terms: Vec<(Slide, f64)>,
    wanted: f64,
    need: Need,
    /// How near zero the row must come for it to count as closed.
    tolerance: f64,
}

/// The least slide that closes the rows `chosen` of `ties` together, with the rows that must go on holding counting a
/// thousand times as much as the gaps; the gap that the others leave no room for is given up, the worst first, until the
/// rest closes. `None` where no gap is left to close or a row that must hold cannot.
fn slide_group(ties: &[Tie], mut chosen: Vec<usize>) -> Option<HashMap<Slide, f64>> {
    // shortcut: a group of more than `MOST_SLIDE_ROWS` rows, or one that gives up more than `MOST_GIVEN_UP` gaps, is left as
    // it is: the work is the cube of the rows for each try, and a part with thousands of fillets on a few big faces (not
    // designed, so that they slide) would be one group; a sparse solve is for when a real part has one.
    if chosen.len() > MOST_SLIDE_ROWS {
        return None;
    }
    for _ in 0..=MOST_GIVEN_UP {
        if !chosen.iter().any(|&k| ties[k].need == Need::Meet) {
            return None;
        }
        let mut unknowns: Vec<Slide> = chosen
            .iter()
            .flat_map(|&k| ties[k].terms.iter().map(|t| t.0))
            .collect();
        unknowns.sort_unstable();
        unknowns.dedup();
        let n = chosen.len();
        let weight: Vec<f64> = chosen
            .iter()
            .map(|&k| if ties[k].need == Need::Hold { 1e3 } else { 1.0 })
            .collect();
        // The rows have a few terms each: they are kept as the (unknown, coefficient) pairs of those that are there, the
        // unknowns in order.
        let matrix: Vec<Vec<(usize, f64)>> = chosen
            .iter()
            .zip(&weight)
            .map(|(&k, &w)| {
                let mut row: Vec<(usize, f64)> = Vec::new();
                for &(u, c) in &ties[k].terms {
                    let at = unknowns.binary_search(&u).expect("an unknown");
                    match row.iter_mut().find(|entry| entry.0 == at) {
                        Some(entry) => entry.1 += w * c,
                        None => row.push((at, w * c)),
                    }
                }
                row.sort_unstable_by_key(|entry| entry.0);
                row
            })
            .collect();
        // The least slide is `A^t (A A^t)^-1 b`, with a hair of damping for the rows that repeat one another.
        let mut gram = vec![vec![0.0; n]; n];
        for i in 0..n {
            for j in i..n {
                let (mut x, mut y) = (0, 0);
                let mut sum = 0.0;
                while x < matrix[i].len() && y < matrix[j].len() {
                    match matrix[i][x].0.cmp(&matrix[j][y].0) {
                        std::cmp::Ordering::Less => x += 1,
                        std::cmp::Ordering::Greater => y += 1,
                        std::cmp::Ordering::Equal => {
                            sum += matrix[i][x].1 * matrix[j][y].1;
                            x += 1;
                            y += 1;
                        }
                    }
                }
                gram[i][j] = sum;
                gram[j][i] = sum;
            }
        }
        let trace: f64 = (0..n).map(|i| gram[i][i]).sum();
        for (i, row) in gram.iter_mut().enumerate() {
            row[i] += 1e-12 * trace / n as f64;
        }
        let wanted: Vec<f64> = chosen
            .iter()
            .zip(&weight)
            .map(|(&k, &w)| w * ties[k].wanted)
            .collect();
        let lambda = solve_dense(gram, wanted)?;
        let mut slide = vec![0.0; unknowns.len()];
        for (row, l) in matrix.iter().zip(&lambda) {
            for &(c, a) in row {
                slide[c] += a * l;
            }
        }
        // How far each row is from closed, in its own tolerances.
        let misses: Vec<f64> = chosen
            .iter()
            .map(|&k| {
                let sum: f64 = ties[k]
                    .terms
                    .iter()
                    .map(|&(u, c)| c * slide[unknowns.binary_search(&u).expect("an unknown")])
                    .sum();
                (sum - ties[k].wanted).abs() / ties[k].tolerance
            })
            .collect();
        let worst = |holds: bool| {
            chosen
                .iter()
                .zip(&misses)
                .enumerate()
                .filter(|(_, (k, _))| (ties[**k].need == Need::Hold) == holds)
                .fold(
                    (0.0, usize::MAX),
                    |m, (i, (_, &x))| {
                        if x > m.0 { (x, i) } else { m }
                    },
                )
        };
        let (hold, meet) = (worst(true), worst(false));
        if hold.0 <= 1.0 && meet.0 <= 1.0 {
            // Rows that are not numbers leave `misses` without a worst row: a slide that is not finite is no answer.
            return slide
                .iter()
                .all(|x| x.is_finite())
                .then(|| unknowns.into_iter().zip(slide).collect());
        }
        if meet.1 == usize::MAX || hold.0 > 1.0 && meet.0 <= 1.0 {
            return None;
        }
        chosen.remove(meet.1);
    }
    None
}

/// The corners of four faces where two surfaces touch a flat face along a line each (a cone and a cylinder that end
/// against one another, between two flat faces): in the design the two lines of contact meet at the corner, and in the
/// file they miss one another by what the two fits leave (a micron or less, far under the noise), so the corner is put on
/// one and a hair across the other, and the edge along that one is not tangent at that end (a thousandth of a degree to
/// a tenth of one: Press/Pull of a face beside it begins to fail at a hundred-thousandth). This slides the surfaces
/// against one another, without turning any of them (the directions and the angles stay, and with them everything that
/// is exactly parallel, square or tangent by them): a flat face along its normal, a cylinder across its axis, a cone by
/// its apex, by the least slide that keeps every contact exact (the flat face and the cylinder it touches, the apex of the
/// cone on its flat face, two cylinders that touch) and every line of surfaces about one axis on it, and closes the gaps
/// between the lines of contact that can be closed together (and keeps closed the ones that were, as the same surfaces
/// slide for the others: a gap a tenth of a micron wide is no corner for `where_they_meet`). All of it is linear. What
/// stays where it is: a surface that a torus, a sphere or a free-form wall touches (what they touch is no line, and
/// `make_tangent` has made it exact), a flat face or a cylinder whose numbers are a short decimal (designed as they
/// are), the radii (equal radii stay equal), and every surface that would have to go farther than `limit` or leave its
/// corners farther than `ceiling` (or than they were) for the gap to close.
fn meet_lines(mesh: &Mesh, topology: &Topology, regions: &mut Regions, limit: f64, ceiling: f64) {
    let planes = regions.planes.len();
    let count = planes + regions.curved.len();
    let sorts: Vec<Sort> = (0..count as u32)
        .map(|r| {
            if !regions.is_curved(r) {
                Sort::Flat
            } else {
                match regions.curved(r) {
                    Curved::Cylinder(_) => Sort::Cylinder,
                    Curved::Cone(_) => Sort::Cone,
                    _ => Sort::Other,
                }
            }
        })
        .collect();
    let mut adjacent: Vec<(u32, u32)> = Vec::new();
    for &[t, u] in &topology.edge_triangles {
        let (a, b) = (regions.region_of[t as usize], regions.region_of[u as usize]);
        if a != b && a != FREE && b != FREE {
            adjacent.push((a.min(b), a.max(b)));
        }
    }
    adjacent.sort_unstable();
    adjacent.dedup();
    // A short decimal is a number that the design had, as a coordinate of the part on a plane or on the axis of a hole.
    let designed = |v: f64| (v - snap(v as f32)).abs() <= 1e-12 * v.abs().max(1.0);
    let mut fixed = vec![false; count];
    for &(a, b) in &adjacent {
        if sorts[a as usize] == Sort::Other || sorts[b as usize] == Sort::Other {
            fixed[a as usize] = true;
            fixed[b as usize] = true;
        }
    }
    for r in 0..count {
        match sorts[r] {
            Sort::Flat => fixed[r] |= designed(regions.planes[r].offset),
            Sort::Cylinder => {
                if let Curved::Cylinder(c) = regions.curved(r as u32) {
                    let along = (0..3).filter(|&i| c.axis[i].abs() > 1.0 - 1e-9).count() == 1;
                    fixed[r] |= along
                        && (0..3)
                            .filter(|&i| c.axis[i].abs() < 1e-9)
                            .all(|i| designed(c.origin[i]));
                }
            }
            _ => {}
        }
    }
    let flat_of = |r: u32| regions.planes[r as usize];
    let cylinder_of = |r: u32| match regions.curved(r) {
        Curved::Cylinder(c) => *c,
        _ => unreachable!("a cylinder"),
    };
    // A term of a row for the unknown `k` of region `r`, unless it stays where it is.
    let term = |r: u32, k: usize, coefficient: f64| -> Vec<(Slide, f64)> {
        if fixed[r as usize] || coefficient == 0.0 {
            Vec::new()
        } else {
            vec![((r as usize, k), coefficient)]
        }
    };
    // The terms of the displacement `f . shift` of the axis of a cylinder or the apex of a cone (a flat face has none).
    let shift = |r: u32, f: [f64; 3]| -> Vec<(Slide, f64)> {
        match sorts[r as usize] {
            Sort::Cylinder => {
                let (e1, e2) = frame_of(cylinder_of(r).axis);
                [term(r, 0, dot(f, e1)), term(r, 1, dot(f, e2))].concat()
            }
            Sort::Cone => (0..3).flat_map(|k| term(r, k, f[k])).collect(),
            _ => Vec::new(),
        }
    };
    /// A line where a flat face is touched by a cylinder or a cone.
    struct Touch {
        regions: [u32; 2],
        line: Line,
        /// The round surface is a cone: its line goes through the apex.
        cone: bool,
    }
    let mut ties: Vec<Tie> = Vec::new();
    let mut touches: Vec<Touch> = Vec::new();
    let mut involved: HashSet<u32> = HashSet::new();
    for &(a, b) in &adjacent {
        let (sa, sb) = (sorts[a as usize], sorts[b as usize]);
        if sa == Sort::Other || sb == Sort::Other || (sa == Sort::Flat && sb == Sort::Flat) {
            continue;
        }
        if sa == Sort::Flat || sb == Sort::Flat {
            let (f, r) = if sa == Sort::Flat { (a, b) } else { (b, a) };
            let plane = flat_of(f);
            let round = regions.curved(r).clone();
            let Some(line) = contact_lines(&[plane], std::slice::from_ref(&round))
                .into_iter()
                .next()
            else {
                continue;
            };
            let n = plane.normal;
            let mut terms: Vec<(Slide, f64)> = Vec::new();
            let wanted = match &round {
                Curved::Cylinder(c) => {
                    let side = plane.distance(c.origin);
                    let sigma = side.signum();
                    let (e1, e2) = frame_of(c.axis);
                    terms.extend(term(f, 0, -sigma));
                    terms.extend(term(r, 0, sigma * dot(n, e1)));
                    terms.extend(term(r, 1, sigma * dot(n, e2)));
                    -(side.abs() - c.radius)
                }
                Curved::Cone(c) => {
                    terms.extend(term(f, 0, -1.0));
                    for (k, along) in n.iter().enumerate() {
                        terms.extend(term(r, k, *along));
                    }
                    -plane.distance(c.apex)
                }
                _ => continue,
            };
            ties.push(Tie {
                terms,
                wanted,
                need: Need::Hold,
                tolerance: 1e-9 * scale(line.point),
            });
            involved.extend([f, r]);
            touches.push(Touch {
                regions: [f, r],
                line,
                cone: matches!(round, Curved::Cone(_)),
            });
        } else if let (Curved::Cylinder(x), Curved::Cylinder(y)) =
            (regions.curved(a), regions.curved(b))
            && !contact_lines(&[], &[regions.curved(a).clone(), regions.curved(b).clone()])
                .is_empty()
        {
            // Two cylinders that touch along a line keep the distance between their axes.
            let apart = sub(y.origin, x.origin);
            let across: [f64; 3] =
                std::array::from_fn(|k| apart[k] - dot(apart, x.axis) * x.axis[k]);
            let distance = norm(across);
            if distance <= EXACT * scale(x.origin) {
                continue;
            }
            let toward = across.map(|v| v / distance);
            let mode = [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0)]
                .into_iter()
                .min_by(|p, q| {
                    (distance - p.0 * x.radius - p.1 * y.radius)
                        .abs()
                        .total_cmp(&(distance - q.0 * x.radius - q.1 * y.radius).abs())
                })
                .expect("a mode");
            let (xe1, xe2) = frame_of(x.axis);
            let (ye1, ye2) = frame_of(y.axis);
            let mut terms: Vec<(Slide, f64)> = Vec::new();
            terms.extend(term(a, 0, -dot(toward, xe1)));
            terms.extend(term(a, 1, -dot(toward, xe2)));
            terms.extend(term(b, 0, dot(toward, ye1)));
            terms.extend(term(b, 1, dot(toward, ye2)));
            ties.push(Tie {
                terms,
                wanted: -(distance - mode.0 * x.radius - mode.1 * y.radius),
                need: Need::Hold,
                tolerance: 1e-9 * scale(x.origin),
            });
            involved.extend([a, b]);
        }
    }
    if touches.len() < 2 {
        return;
    }
    // Surfaces about one axis go on being so, touching or not: each is tied to the first before it on the same line.
    let round: Vec<u32> = (planes..count)
        .filter(|&r| matches!(sorts[r], Sort::Cylinder | Sort::Cone))
        .map(|r| r as u32)
        .collect();
    let on_axis = |r: u32| match regions.curved(r) {
        Curved::Cylinder(c) => (c.origin, c.axis),
        Curved::Cone(c) => (c.apex, c.axis),
        _ => unreachable!("a surface about an axis"),
    };
    let mut before: HashMap<u32, u32> = HashMap::new();
    for (i, &b) in round.iter().enumerate() {
        let (pb, ab) = on_axis(b);
        for &a in &round[..i] {
            let (pa, aa) = on_axis(a);
            let from = sub(pb, pa);
            let off_axis: [f64; 3] = std::array::from_fn(|k| from[k] - dot(from, aa) * aa[k]);
            if norm(cross(aa, ab)) <= 1e-9 && norm(off_axis) <= 1e-9 * scale(pa) {
                before.insert(b, a);
                break;
            }
        }
    }
    let line_of = |mut r: u32| {
        while let Some(&a) = before.get(&r) {
            r = a;
        }
        r
    };
    let lines_in_use: HashSet<u32> = involved.iter().map(|&r| line_of(r)).collect();
    for &b in &round {
        let Some(&a) = before.get(&b) else {
            continue;
        };
        if !lines_in_use.contains(&line_of(b)) {
            continue;
        }
        let (pa, aa) = on_axis(a);
        let (pb, _) = on_axis(b);
        let from = sub(pb, pa);
        let (f1, f2) = frame_of(aa);
        for f in [f1, f2] {
            let mut terms: Vec<(Slide, f64)> = Vec::new();
            terms.extend(shift(b, f));
            terms.extend(shift(a, f.map(|v| -v)));
            ties.push(Tie {
                terms,
                wanted: -dot(f, from),
                need: Need::Hold,
                tolerance: 1e-9 * scale(pa),
            });
        }
    }
    // The regions of the triangles around every vertex that has four or more.
    let mut around: HashMap<u32, Vec<u32>> = HashMap::new();
    for (t, &r) in regions.region_of.iter().enumerate() {
        if r != FREE {
            for v in mesh.triangles[t] {
                around.entry(v).or_default().push(r);
            }
        }
    }
    let mut corners: Vec<(u32, Vec<u32>)> = around
        .into_iter()
        .map(|(v, mut list)| {
            list.sort_unstable();
            list.dedup();
            (v, list)
        })
        .filter(|(_, list)| list.len() >= 4)
        .collect();
    corners.sort_unstable_by_key(|c| c.0);
    let touch_of: HashMap<(u32, u32), usize> = touches
        .iter()
        .enumerate()
        .map(|(i, c)| {
            (
                (
                    c.regions[0].min(c.regions[1]),
                    c.regions[0].max(c.regions[1]),
                ),
                i,
            )
        })
        .collect();
    // How the line of a contact moves with the unknowns: `(unknown, direction)` for each.
    let motion = |c: &Touch| -> Vec<(Slide, [f64; 3])> {
        let [f, r] = c.regions;
        let n = flat_of(f).normal;
        let mut moves = Vec::new();
        if !fixed[f as usize] && !c.cone {
            moves.push(((f as usize, 0), n));
        }
        if !fixed[r as usize] {
            if c.cone {
                for k in 0..3 {
                    let mut e = [0.0; 3];
                    e[k] = 1.0;
                    moves.push(((r as usize, k), e));
                }
            } else {
                let (e1, e2) = frame_of(cylinder_of(r).axis);
                for (k, e) in [e1, e2].into_iter().enumerate() {
                    let across: [f64; 3] = std::array::from_fn(|i| e[i] - dot(e, n) * n[i]);
                    moves.push(((r as usize, k), across));
                }
            }
        }
        moves
    };
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    for (v, list) in &corners {
        let at = mesh.vertices[*v as usize].map(f64::from);
        let mut here: Vec<usize> = Vec::new();
        for (i, &x) in list.iter().enumerate() {
            for &y in &list[i + 1..] {
                if let Some(&l) = touch_of.get(&(x, y)) {
                    here.push(l);
                }
            }
        }
        for (i, &li) in here.iter().enumerate() {
            for &lj in &here[i + 1..] {
                let (first, second) = (&touches[li], &touches[lj]);
                if first.regions.iter().any(|r| second.regions.contains(r))
                    || !seen.insert((li, lj))
                {
                    continue;
                }
                let (p, q) = (first.line.direction, second.line.direction);
                let across = cross(p, q);
                let sine = norm(across);
                if sine < CONTACT_ANGLE {
                    continue;
                }
                let normal = across.map(|x| x / sine);
                let apart = sub(second.line.point, first.line.point);
                let gap = dot(apart, normal);
                // The points of the two lines nearest to one another: the corner is where they should meet.
                let (b_pq, d_p, e_q) = (dot(p, q), -dot(p, apart), -dot(q, apart));
                let denominator = 1.0 - b_pq * b_pq;
                let (s, t) = (
                    (b_pq * e_q - d_p) / denominator,
                    (e_q - b_pq * d_p) / denominator,
                );
                let meet: [f64; 3] = std::array::from_fn(|k| {
                    0.5 * (first.line.point[k] + s * p[k] + second.line.point[k] + t * q[k])
                });
                let tolerance = 0.5 * MEET * scale(meet);
                if gap.abs() > limit || norm(sub(meet, at)) > limit {
                    continue;
                }
                let mut terms: Vec<(Slide, f64)> = Vec::new();
                for (unknown, direction) in motion(second) {
                    terms.push((unknown, dot(normal, direction)));
                }
                for (unknown, direction) in motion(first) {
                    terms.push((unknown, -dot(normal, direction)));
                }
                if terms.is_empty() {
                    continue;
                }
                ties.push(Tie {
                    terms,
                    wanted: -gap,
                    need: if gap.abs() <= tolerance {
                        Need::Keep
                    } else {
                        Need::Meet
                    },
                    tolerance,
                });
            }
        }
    }
    // The rows that share an unknown are closed together, each group on its own.
    let mut column: HashMap<Slide, usize> = HashMap::new();
    for tie in &ties {
        for &(u, _) in &tie.terms {
            let next = column.len();
            column.entry(u).or_insert(next);
        }
    }
    let mut group: Vec<usize> = (0..column.len()).collect();
    fn root(group: &mut [usize], mut r: usize) -> usize {
        while group[r] != r {
            group[r] = group[group[r]];
            r = group[r];
        }
        r
    }
    for tie in &ties {
        let Some(&(head, _)) = tie.terms.first() else {
            continue;
        };
        let first = column[&head];
        for &(u, _) in &tie.terms {
            let (x, y) = (root(&mut group, first), root(&mut group, column[&u]));
            group[x] = y;
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for (k, tie) in ties.iter().enumerate() {
        if let Some(&(u, _)) = tie.terms.first() {
            groups
                .entry(root(&mut group, column[&u]))
                .or_default()
                .push(k);
        }
    }
    let mut groups: Vec<Vec<usize>> = groups.into_values().collect();
    groups.sort_unstable();
    let mut answers: Vec<HashMap<Slide, f64>> = Vec::new();
    for chosen in groups {
        if chosen.iter().any(|&k| ties[k].need == Need::Meet)
            && let Some(answer) = slide_group(&ties, chosen)
        {
            answers.push(answer);
        }
    }
    if answers.is_empty() {
        return;
    }
    let mut triangles_of: Vec<Vec<u32>> = vec![Vec::new(); count];
    for (t, &r) in regions.region_of.iter().enumerate() {
        if r != FREE {
            triangles_of[r as usize].push(t as u32);
        }
    }
    // The farthest that a corner of the triangles of region `r` is from a surface.
    let off = |r: usize, distance: &dyn Fn([f64; 3]) -> f64| -> f64 {
        triangles_of[r]
            .iter()
            .flat_map(|&t| mesh.triangles[t as usize])
            .map(|v| distance(mesh.vertices[v as usize].map(f64::from)).abs())
            .fold(0.0, f64::max)
    };
    for answer in answers {
        let mut flats: HashMap<usize, Plane> = HashMap::new();
        let mut rounds: HashMap<usize, Curved> = HashMap::new();
        let mut far = 0.0f64;
        let mut by_unknown: Vec<(&Slide, &f64)> = answer.iter().collect();
        by_unknown.sort_unstable_by_key(|(unknown, _)| **unknown);
        for (&(r, k), &x) in by_unknown {
            far = far.max(x.abs());
            match sorts[r] {
                Sort::Flat => flats.entry(r).or_insert(regions.planes[r]).offset += x,
                Sort::Cylinder => {
                    let surface = rounds
                        .entry(r)
                        .or_insert_with(|| regions.curved[r - planes].clone());
                    if let Curved::Cylinder(c) = surface {
                        let (e1, e2) = frame_of(c.axis);
                        let e = if k == 0 { e1 } else { e2 };
                        c.origin = std::array::from_fn(|i| c.origin[i] + x * e[i]);
                    }
                }
                Sort::Cone => {
                    let surface = rounds
                        .entry(r)
                        .or_insert_with(|| regions.curved[r - planes].clone());
                    if let Curved::Cone(c) = surface {
                        c.apex[k] += x;
                    }
                }
                Sort::Other => {}
            }
        }
        // No surface goes farther than a vertex may, and none leaves its corners farther off than they were or than a corner
        // on an edge may be (the limits of `make_tangent`).
        let kept = far <= limit
            && flats.iter().all(|(&r, plane)| {
                off(r, &|p| plane.distance(p))
                    <= ceiling.max(off(r, &|p| regions.planes[r].distance(p)))
            })
            && rounds.iter().all(|(&r, surface)| {
                off(r, &|p| surface.distance(p))
                    <= ceiling.max(off(r, &|p| regions.curved[r - planes].distance(p)))
            });
        if kept {
            for (r, plane) in flats {
                regions.planes[r] = plane;
            }
            for (r, surface) in rounds {
                regions.curved[r - planes] = surface;
            }
        }
    }
}

/// The solution of a system of equations given as rows, or `None` where it has none.
fn solve_dense(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-300 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        let pivot_row = a[col].clone();
        for row in col + 1..n {
            if a[row][col] == 0.0 {
                continue; // nothing to take out of this one
            }
            let factor = a[row][col] / pivot_row[col];
            for k in col..n {
                a[row][k] -= factor * pivot_row[k];
            }
            b[row] -= factor * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let mut sum = b[row];
        for k in row + 1..n {
            sum -= a[row][k] * x[k];
        }
        x[row] = sum / a[row][row];
    }
    Some(x)
}

/// A flat face is square to the axis of a cylinder that touches it along a line when its normal makes a dot product
/// of at most this with the axis (the `align` of `regular` makes them so to the last digit where the numbers allow).
const SQUARE: f64 = 1e-9;
/// The most flat faces that one cylinder is made tangent to together (a fillet has two, the end of a slot three).
const MOST_FLATS: usize = 3;
/// How many times the distances between the axes of a group of cylinders are made exact: they are the only part of the
/// problem that is not linear, and one step leaves the square of what it moved, a few parts in 1e8 of it.
const STEPS: usize = 4;
/// What the steps add to the diagonal of the system, so that two contacts that ask the same of a cylinder meet halfway.
const DAMPING: f64 = 1e-9;

/// A contact that [`make_cylinders_tangent`] makes exact.
enum Touch {
    /// A cylinder (its number in the group) against a flat face, on the side of it that `side` (the sign of the distance of
    /// its axis from the plane) says.
    Flat {
        cylinder: usize,
        plane: Plane,
        side: f64,
    },
    /// Two cylinders about parallel axes: the distance between the axes is the sum of the radii where one is a hole and
    /// the other a pin (`sum`: the axes are on either side of the line where they touch), the difference where both are of
    /// a kind.
    Round {
        first: usize,
        second: usize,
        sum: bool,
    },
}

/// How far a contact is from exact (a distance), and how that grows with the place of each axis it asks about.
type Row = (f64, Vec<(usize, [f64; 3])>);

fn gap_of(touch: &Touch, group: &[Cylinder]) -> Option<Row> {
    match *touch {
        Touch::Flat {
            cylinder,
            plane,
            side,
        } => {
            let c = &group[cylinder];
            let slope = plane.normal.map(|x| side * x);
            Some((
                side * plane.distance(c.origin) - c.radius,
                vec![(cylinder, slope)],
            ))
        }
        Touch::Round { first, second, sum } => {
            let (a, b) = (&group[first], &group[second]);
            let apart = sub(b.origin, a.origin);
            let across: [f64; 3] =
                std::array::from_fn(|i| apart[i] - dot(apart, a.axis) * a.axis[i]);
            let distance = norm(across);
            if distance == 0.0 {
                return None;
            }
            let wanted = if sum {
                a.radius + b.radius
            } else {
                (a.radius - b.radius).abs()
            };
            let towards = across.map(|x| x / distance);
            Some((
                distance - wanted,
                vec![(first, towards.map(|x| -x)), (second, towards)],
            ))
        }
    }
}

/// Moves the axes of `group` by the least that makes every contact of `touches` exact (the solution of smallest move of the
/// equations of the distances, linearised at each of [`STEPS`] steps); false, with the group moved to somewhere, where they
/// have no such solution (two that ask different things of one cylinder) or a distance is not at the rounding of the numbers.
fn tangent_group(group: &mut [Cylinder], touches: &[Touch]) -> bool {
    for _ in 0..STEPS {
        let rows: Option<Vec<_>> = touches.iter().map(|t| gap_of(t, group)).collect();
        let Some(rows) = rows else { return false };
        // `J J'` of the rows `J`, one for each contact, and the gaps they close.
        let mut gram = vec![vec![0.0; rows.len()]; rows.len()];
        for (i, a) in rows.iter().enumerate() {
            for (j, b) in rows.iter().enumerate() {
                gram[i][j] =
                    a.1.iter()
                        .flat_map(|(x, p)| {
                            b.1.iter()
                                .filter(move |(y, _)| y == x)
                                .map(move |(_, q)| dot(*p, *q))
                        })
                        .sum();
            }
            gram[i][i] += DAMPING;
        }
        let missing = rows.iter().map(|r| vec![-r.0]).collect();
        let Some(solved) = crate::blend_surface::solve(gram, missing) else {
            return false;
        };
        for (row, weight) in rows.iter().zip(&solved) {
            for &(c, slope) in &row.1 {
                for (o, s) in group[c].origin.iter_mut().zip(slope) {
                    *o += weight[0] * s;
                }
            }
        }
    }
    touches.iter().all(|t| {
        gap_of(t, group).is_some_and(|(gap, rows)| {
            let size = rows.first().map_or(1.0, |&(c, _)| scale(group[c].origin));
            gap.abs() <= EXACT * size
        })
    })
}

/// Makes the cylinders exactly tangent to the flat faces that touch them along a line and to the cylinders that touch them
/// along a line, all of them together. Fitted on its own a cylinder is a few microns off tangent, and two surfaces that miss
/// one another by `g` cross at an angle of `sqrt(2 g / r)`, so a hundredth of a degree is a gap of 1e-8 on a millimetre of
/// radius. `brep::tangent_planes` makes a cylinder tangent to its flat faces, but the cylinder next to it is then moved to
/// touch this one and loses them again, and `brep::tangent_cylinders` leaves a hairline between the two (circles that cross by
/// a micron are a wire that crosses itself in OpenCASCADE); here the axes of the cylinders of a group (a chain of cylinders
/// that touch, with the flat faces beside them) move by the least that closes every gap at once. Only the pairs that
/// continue one another are made tangent (a pin against a hole, or two of a kind one inside the other: an S, a compound
/// curve), not the cusp where two arcs touch and the outline turns back, and the corner where two cylinders that are
/// exactly tangent meet a flat face is put on their line of contact ([`on_contact_line`]), so that the circles do not cross.
/// A cylinder between two parallel flat faces (the end of a slot) has the radius that they ask for, halfway between them.
/// A group is kept only if every contact in it is exact to the rounding of the numbers and no cylinder of it is farther from
/// its corners than [`make_tangent`] lets a surface be.
pub(crate) fn make_cylinders_tangent(mesh: &Mesh, topology: &Topology, regions: &mut Regions) {
    let first = regions.planes.len();
    let limit = (CONTACT_TOLERANCES * regions.tolerance).min(regions.reach);
    let ceiling = regions.boundary_tolerance.min(regions.budget);
    if limit <= 0.0 || !resolved(regions) {
        return;
    }
    let cylinders: Vec<Option<Cylinder>> = regions
        .curved
        .iter()
        .map(|c| match c {
            Curved::Cylinder(c) => Some(*c),
            _ => None,
        })
        .collect();
    let mut flats: Vec<Vec<u32>> = vec![Vec::new(); cylinders.len()];
    let mut next_to: Vec<(usize, usize)> = Vec::new();
    let mut triangles: Vec<Vec<u32>> = vec![Vec::new(); cylinders.len()];
    for (t, &r) in regions.region_of.iter().enumerate() {
        if regions.is_curved(r) {
            triangles[r as usize - first].push(t as u32);
        }
    }
    for &[t, u] in &topology.edge_triangles {
        let (a, b) = (regions.region_of[t as usize], regions.region_of[u as usize]);
        if a == b || a == FREE || b == FREE {
            continue;
        }
        match (regions.is_curved(a), regions.is_curved(b)) {
            (true, true) => {
                let (i, j) = (a as usize - first, b as usize - first);
                next_to.push((i.min(j), i.max(j)));
            }
            (true, false) => flats[a as usize - first].push(b),
            (false, true) => flats[b as usize - first].push(a),
            _ => {}
        }
    }
    next_to.sort_unstable();
    next_to.dedup();
    for list in &mut flats {
        list.sort_unstable();
        list.dedup();
    }
    // The cylinders that are made tangent together are those that touch one another along a line.
    fn find(group_of: &mut [usize], k: usize) -> usize {
        if group_of[k] != k {
            let root = find(group_of, group_of[k]);
            group_of[k] = root;
        }
        group_of[k]
    }
    let mut group_of: Vec<usize> = (0..cylinders.len()).collect();
    let mut rounds: Vec<(usize, usize, bool)> = Vec::new();
    for &(i, j) in &next_to {
        let (Some(a), Some(b)) = (cylinders[i], cylinders[j]) else {
            continue;
        };
        let apart = sub(b.origin, a.origin);
        let across: [f64; 3] = std::array::from_fn(|k| apart[k] - dot(apart, a.axis) * a.axis[k]);
        let sum = a.concave != b.concave;
        let wanted = if sum {
            a.radius + b.radius
        } else {
            (a.radius - b.radius).abs()
        };
        // Parallel to the last digit, as `align` leaves axes that agree: the circles of two that are not cross at an angle.
        if norm(cross(a.axis, b.axis)) <= SQUARE && (norm(across) - wanted).abs() <= limit / 2.0 {
            rounds.push((i, j, sum));
            let (ri, rj) = (find(&mut group_of, i), find(&mut group_of, j));
            group_of[ri] = rj;
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for k in (0..cylinders.len()).filter(|&k| cylinders[k].is_some()) {
        groups.entry(find(&mut group_of, k)).or_default().push(k);
    }
    let mut round_of: HashMap<usize, Vec<(usize, usize, bool)>> = HashMap::new();
    for &(i, j, sum) in &rounds {
        round_of
            .entry(find(&mut group_of, i))
            .or_default()
            .push((i, j, sum));
    }
    let corner = |v: u32| mesh.vertices[v as usize].map(f64::from);
    let off = |k: usize, c: &Cylinder| {
        let surface = Curved::Cylinder(*c);
        triangles[k]
            .iter()
            .flat_map(|&t| mesh.triangles[t as usize])
            .map(|v| surface.distance(corner(v)).abs())
            .fold(0.0, f64::max)
    };
    let mut ordered: Vec<(usize, Vec<usize>)> = groups.into_iter().collect();
    ordered.sort_unstable();
    for (root, ids) in ordered {
        let before: Vec<Cylinder> = ids.iter().filter_map(|&k| cylinders[k]).collect();
        let mut group = before.clone();
        let mut touches: Vec<Touch> = Vec::new();
        let mut slot = false;
        for (n, &k) in ids.iter().enumerate() {
            // The flat faces that it touches along a line, on the side of its axis that each is on.
            let c = group[n];
            let asked: Vec<(Plane, f64)> = flats[k]
                .iter()
                .map(|&p| regions.planes[p as usize])
                .filter(|plane| {
                    dot(plane.normal, c.axis).abs() <= SQUARE
                        && (plane.distance(c.origin).abs() - c.radius).abs() <= limit
                })
                .map(|plane| (plane, plane.distance(c.origin).signum()))
                .collect();
            if asked.len() > MOST_FLATS {
                continue;
            }
            // Between two flat faces that are on either side of its axis (the end of a slot) it is as wide as they are apart.
            let towards = |(plane, side): &(Plane, f64)| plane.normal.map(|x| -side * x);
            let opposite = asked
                .iter()
                .enumerate()
                .flat_map(|(i, a)| asked[i + 1..].iter().map(move |b| (a, b)))
                .find(|(a, b)| dot(towards(a), towards(b)) <= -0.5);
            if let Some((a, b)) = opposite {
                let radius = (a.0.distance(c.origin).abs() + b.0.distance(c.origin).abs()) / 2.0;
                if (radius - c.radius).abs() <= limit {
                    group[n].radius = radius;
                    slot = true;
                }
            }
            touches.extend(asked.into_iter().map(|(plane, side)| Touch::Flat {
                cylinder: n,
                plane,
                side,
            }));
        }
        let place = |k: usize| ids.iter().position(|&i| i == k);
        for &(i, j, sum) in round_of.get(&root).into_iter().flatten() {
            if let (Some(first), Some(second)) = (place(i), place(j)) {
                touches.push(Touch::Round { first, second, sum });
            }
        }
        // (One cylinder against flat faces, and no slot, is `brep::tangent_planes`' and exact already.)
        if touches.is_empty() || (ids.len() == 1 && !slot) || !tangent_group(&mut group, &touches) {
            continue;
        }
        let kept = ids.iter().enumerate().all(|(n, &k)| {
            let was = off(k, &before[n]);
            let allowed = (BUDGET * regions.tolerance).max(SLACK * was);
            off(k, &group[n]) <= allowed.min(ceiling.max(was))
        });
        if kept {
            for (n, &k) in ids.iter().enumerate() {
                regions.curved[k] = Curved::Cylinder(group[n]);
            }
        }
    }
}

/// The square root of `squared`, a difference of two squares of lengths of about `size`: surfaces that touch (a tube of
/// a torus on a cylinder or on a flat face) leave rounding of either sign where the root is zero, which is no reason to
/// say they do not meet, nor that they meet along two rings a few microns apart (the root of a rounding of `EXACT` is
/// `sqrt(EXACT)` of the size: 3e-6 of it, a thousandth of a degree of the joint of a tube of a millimetre).
fn root(squared: f64, size: f64) -> Option<f64> {
    let rounding = EXACT * size * size;
    (squared >= -rounding).then(|| {
        if squared <= rounding {
            0.0
        } else {
            squared.sqrt()
        }
    })
}

/// A length of the surface: its radius.
fn own_size(surface: &Curved) -> f64 {
    match surface {
        Curved::Cylinder(c) => c.radius,
        Curved::Sphere(s) => s.radius,
        Curved::Torus(t) => t.major + t.minor,
        Curved::Cone(c) => c.base * c.half_angle.tan(),
        Curved::Extrusion(_) => 1.0,
    }
}

/// The distance of a ring of the surface `own` from its axis, at `height` along the axis from its origin: the
/// radius of the circle where a plane square to the axis cuts it. `near` picks the one of the two where there are
/// two (the inside and the outside of a torus). `None` where the plane does not cut the surface.
fn radius_at(own: &Curved, height: f64, near: f64) -> Option<f64> {
    let round = |squared: f64| root(squared, own_size(own));
    match own {
        Curved::Cylinder(c) => Some(c.radius),
        Curved::Cone(c) => (height > 0.0).then(|| height * c.half_angle.tan()),
        Curved::Sphere(s) => round(s.radius * s.radius - height * height),
        Curved::Torus(t) => {
            let tube = round(t.minor * t.minor - height * height)?;
            [t.major - tube, t.major + tube]
                .into_iter()
                .filter(|&r| r >= 0.0)
                .min_by(|a, b| (a - near).abs().total_cmp(&(b - near).abs()))
        }
        Curved::Extrusion(_) => None,
    }
}

/// The height along the axis of a cylinder, from its origin, of the ring where it meets a sphere or a torus about the same
/// axis (a cone crosses it at its angle, and no ring of it is tangent to anything), and `near` picks the one of two.
/// `None` where they do not meet.
fn height_at(cylinder: &Cylinder, other: &Curved, near: f64) -> Option<f64> {
    let radius = cylinder.radius;
    let centre = dot(sub(other.origin(), cylinder.origin), cylinder.axis);
    let round = |squared: f64| root(squared, radius.max(own_size(other)));
    let offsets: Vec<f64> = match other {
        Curved::Sphere(s) => {
            let half = round(s.radius * s.radius - radius * radius)?;
            vec![-half, half]
        }
        // A tube that goes on as the cylinder meets it where the axis of the cylinder is nearest to the centre.
        Curved::Torus(t) if dot(t.axis, cylinder.axis).abs() <= CONTACT_ANGLE => vec![0.0],
        Curved::Torus(t) => {
            let half = round(t.minor * t.minor - (radius - t.major).powi(2))?;
            vec![-half, half]
        }
        _ => return None,
    };
    offsets
        .into_iter()
        .map(|o| centre + o)
        .min_by(|a, b| (a - near).abs().total_cmp(&(b - near).abs()))
}

/// The height (along its axis, from its origin) and the radius of the ring about the axis of `own` where it meets
/// `across`, from the two surfaces and not from the corners found on it: the circle that lies on both to the
/// rounding of the numbers, and that is tangent where they are. `near` is the height and the radius the corners say,
/// and the ring is `None` where the surfaces disagree with them by more than `spread`, a tolerance: the surfaces are not
/// what the corners lie on, they meet at the other of two places, or they are so nearly tangent that the place where they
/// meet is only as good as the square root of how well they were fitted.
pub(crate) fn ring(
    own: &Curved,
    across: &Across,
    near: (f64, f64),
    spread: f64,
) -> Option<(f64, f64)> {
    let (axis, origin) = (own.axis(), own.origin());
    let height = match across {
        Across::Plane(plane) => {
            let along = dot(plane.normal, axis);
            if along.abs() < 0.5 {
                return None;
            }
            (plane.offset - dot(plane.normal, origin)) / along
        }
        Across::Curved(other) => match own {
            Curved::Cylinder(c) => height_at(c, other, near.0)?,
            _ => return None,
        },
    };
    let radius = radius_at(own, height, near.1)?;
    ((height - near.0).abs() <= spread && (radius - near.1).abs() <= spread)
        .then_some((height, radius))
}

/// A straight line along which a surface touches a flat face exactly.
struct Line {
    point: [f64; 3],
    direction: [f64; 3],
    /// The flat face and the surface it touches, as numbers of the lists of the corner.
    flat: usize,
    round: usize,
}

/// The straight lines along which the surfaces touch the flat faces exactly. A cylinder touches a plane along its axis
/// moved a radius towards it; a cone along the line through its apex that lies in the plane and makes the angle of the
/// cone with the axis.
fn contact_lines(planes: &[Plane], curved: &[Curved]) -> Vec<Line> {
    let mut lines = Vec::new();
    for (round, surface) in curved.iter().enumerate() {
        for (flat, plane) in planes.iter().enumerate() {
            let n = plane.normal;
            match surface {
                Curved::Cylinder(c) => {
                    let side = plane.distance(c.origin);
                    if dot(n, c.axis).abs() <= EXACT
                        && (side.abs() - c.radius).abs() <= EXACT * scale(c.origin)
                    {
                        let point = std::array::from_fn(|k| c.origin[k] - side * n[k]);
                        lines.push(Line {
                            point,
                            direction: c.axis,
                            flat,
                            round,
                        });
                    }
                }
                Curved::Cone(c) => {
                    let along = dot(n, c.axis);
                    let on_plane = plane.distance(c.apex).abs() <= EXACT * scale(c.apex);
                    let flat_axis: [f64; 3] = std::array::from_fn(|k| c.axis[k] - along * n[k]);
                    let length = norm(flat_axis);
                    if on_plane && length > 0.0 && (along.abs() - c.half_angle.sin()).abs() <= EXACT
                    {
                        let direction = flat_axis.map(|x| x / length);
                        lines.push(Line {
                            point: c.apex,
                            direction,
                            flat,
                            round,
                        });
                    }
                }
                _ => {}
            }
        }
    }
    // Two cylinders about one direction touch along the line through their point of contact: on the line of the centres,
    // a radius from the centre of the one that the other is not inside of (`sum`: both outside one another).
    for (round, first) in curved.iter().enumerate() {
        for second in &curved[round + 1..] {
            let (Curved::Cylinder(a), Curved::Cylinder(b)) = (first, second) else {
                continue;
            };
            let apart = sub(b.origin, a.origin);
            let across: [f64; 3] =
                std::array::from_fn(|k| apart[k] - dot(apart, a.axis) * a.axis[k]);
            let distance = norm(across);
            let exact = EXACT * scale(a.origin);
            let (sum, difference) = (a.radius + b.radius, (a.radius - b.radius).abs());
            if norm(cross(a.axis, b.axis)) > EXACT
                || distance == 0.0
                || ((distance - sum).abs() > exact && (distance - difference).abs() > exact)
            {
                continue;
            }
            // From `a` towards `b`, unless `b` is the larger and holds `a`: then the contact is on the far side of `a`.
            let reach = if (distance - difference).abs() <= exact && b.radius > a.radius {
                -a.radius
            } else {
                a.radius
            };
            lines.push(Line {
                point: std::array::from_fn(|k| a.origin[k] + reach * across[k] / distance),
                direction: a.axis,
                flat: usize::MAX,
                round,
            });
        }
    }
    lines
}

/// The point nearest to all the `lines` (where they meet, as lines through one corner do): `None` where they do not
/// leave it a place, which is when they are all one way.
fn where_they_meet(lines: &[Line]) -> Option<[f64; 3]> {
    let mut gram = [[0.0; 3]; 3];
    let mut asked = [0.0; 3];
    for line in lines {
        let d = line.direction;
        for i in 0..3 {
            for j in 0..3 {
                let across = if i == j { 1.0 } else { 0.0 } - d[i] * d[j];
                gram[i][j] += across;
                asked[i] += across * line.point[j];
            }
        }
    }
    let apart = lines.iter().any(|a| {
        lines
            .iter()
            .any(|b| norm(cross(a.direction, b.direction)) > CONTACT_ANGLE)
    });
    if !apart {
        return None;
    }
    let at = solve3(gram, asked)?;
    // Lines that meet at the corner do so to the rounding of the numbers. Fitted on their own the surfaces miss one
    // another by a micron (the cone's apex a hair off the axis of the cylinder it shares a ring with) and no point is
    // on both; the corner is then left to the steps of `brep::place_on`, which keep it on the line of the surfaces that
    // are the most exact.
    let off = |line: &Line| {
        let w = sub(at, line.point);
        let along = dot(w, line.direction);
        (dot(w, w) - along * along).max(0.0).sqrt()
    };
    lines
        .iter()
        .all(|line| off(line) <= MEET * scale(at))
        .then_some(at)
}

/// Whether `p` lies on one of the exact lines of contact of the surfaces of a corner (see [`on_contact_line`]).
pub(crate) fn on_contact_lines(p: [f64; 3], planes: &[Plane], curved: &[Curved]) -> bool {
    contact_lines(planes, curved)
        .iter()
        .any(|line| norm(cross(sub(p, line.point), line.direction)) <= MEET * scale(p))
}

/// A corner where a surface touches a flat face along a straight line (see [`contact_lines`]) lies on that line, at the
/// place along it that the other surfaces of the corner ask for; one where two such lines meet is where they meet. The
/// two surfaces meet in a double root there (a point a micron to either side of the line is off the cylinder by a
/// millionth of a micron), so the corner that the steps of `brep::place_on` end on is anywhere along the plane within a
/// few microns of it, and the arc of a ring that ends there is a hair away from the tangent of the line it should
/// continue. Left as it is when the corner has no such line, or the other surfaces do not fix a place along it.
pub(crate) fn on_contact_line(p: [f64; 3], planes: &[Plane], curved: &[Curved]) -> [f64; 3] {
    let lines = contact_lines(planes, curved);
    match &lines[..] {
        [] => p,
        [line] => along_line(line, p, planes, curved),
        several => where_they_meet(several).unwrap_or(p),
    }
}

/// The place on `line` that the other surfaces of the corner ask for, starting from where `p` is along it.
fn along_line(line: &Line, p: [f64; 3], planes: &[Plane], curved: &[Curved]) -> [f64; 3] {
    let at =
        |t: f64| -> [f64; 3] { std::array::from_fn(|i| line.point[i] + t * line.direction[i]) };
    let mut t = dot(sub(p, line.point), line.direction);
    for _ in 0..8 {
        let here = at(t);
        let (mut asked, mut weight) = (0.0, 0.0);
        let mut add = |gradient: [f64; 3], distance: f64| {
            let slope = dot(gradient, line.direction);
            asked += slope * distance;
            weight += slope * slope;
        };
        for (i, plane) in planes.iter().enumerate() {
            if i != line.flat {
                add(plane.normal, plane.distance(here));
            }
        }
        for (j, surface) in curved.iter().enumerate() {
            if let (true, Some(gradient)) = (j != line.round, surface.gradient(here)) {
                add(gradient, surface.distance(here));
            }
        }
        if weight < 1e-12 {
            break; // the other surfaces do not fix a place along the line
        }
        let step = asked / weight;
        t -= step;
        if step.abs() < 1e-15 * scale(here) {
            break;
        }
    }
    at(t)
}

/// [`on_contact_line`] for the corner of a mesh vertex `p` that lies farther than `limit` from the line, as the data of
/// a surface that touches a flat face cannot tell where across the line it is: a point `x` to the side of the line is
/// only `x^2 / 2r` off the surface (`r` its radius there), so the vertex is as good a sample of the surface where it is
/// as on the line, and the corner of the design is on the line, where the faces are tangent. It goes there when the
/// flat face puts the vertex within `limit` of the surface (the vertex is in that band), when it slides no more than
/// `limit` along the line (the place along it is what the data do tell), and when no other surface is farther from
/// that place than `allowed` (or than the rounding of the numbers): a corner that the others miss by more is left to
/// the steps of `brep::place_on`, which would be trading one inexact corner for another.
pub(crate) fn across_the_band(
    p: [f64; 3],
    planes: &[Plane],
    curved: &[Curved],
    limit: f64,
    allowed: f64,
) -> Option<[f64; 3]> {
    let lines = contact_lines(planes, curved);
    let [line] = &lines[..] else { return None };
    let flat = planes.get(line.flat)?;
    if curved
        .iter()
        .any(|s| matches!(s, Curved::Torus(_) | Curved::Sphere(_)))
    {
        return None; // what they touch is no line, and the steps place the corner by all of its surfaces at once
    }
    let at = along_line(line, p, planes, curved);
    let beside: [f64; 3] = std::array::from_fn(|k| p[k] - flat.distance(p) * flat.normal[k]);
    let exact = allowed.max(MEET * scale(at));
    let meets = planes
        .iter()
        .enumerate()
        .all(|(i, plane)| i == line.flat || plane.distance(at).abs() <= exact)
        && curved
            .iter()
            .enumerate()
            .all(|(j, surface)| j == line.round || surface.distance(at).abs() <= exact);
    (curved[line.round].distance(beside).abs() <= limit
        && dot(sub(at, p), line.direction).abs() <= limit
        && meets)
        .then_some(at)
}

/// A circle along which two surfaces about one axis touch exactly: the tube of a torus on a cylinder (the wall touches it at
/// its outer or inner equator, whichever the radius of the circle it follows says) or on a flat face square to its axis, or
/// a sphere on a cylinder of its own radius.
struct Hoop {
    centre: [f64; 3],
    axis: [f64; 3],
    radius: f64,
    /// The flat face (its number in the list of the corner) and the curved surfaces (theirs; a torus on a flat face twice)
    /// that touch there.
    flat: Option<usize>,
    round: [usize; 2],
}

/// The circles along which the surfaces of a corner touch exactly (see [`Hoop`]), to the rounding of the numbers.
fn contact_hoops(planes: &[Plane], curved: &[Curved]) -> Vec<Hoop> {
    let mut hoops = Vec::new();
    for (round, surface) in curved.iter().enumerate() {
        let (centre, axis) = match surface {
            Curved::Torus(t) => (t.centre, t.axis),
            Curved::Sphere(s) => (s.centre, s.axis),
            _ => continue,
        };
        let exact = EXACT * scale(centre);
        if let Curved::Torus(t) = surface {
            for (flat, plane) in planes.iter().enumerate() {
                let side = plane.distance(centre);
                if norm(cross(plane.normal, axis)) <= EXACT && (side.abs() - t.minor).abs() <= exact
                {
                    hoops.push(Hoop {
                        centre: std::array::from_fn(|k| centre[k] - side * plane.normal[k]),
                        axis,
                        radius: t.major,
                        flat: Some(flat),
                        round: [round; 2],
                    });
                }
            }
        }
        for (wall, other) in curved.iter().enumerate() {
            let Curved::Cylinder(c) = other else { continue };
            let on_axis = norm(cross(sub(centre, c.origin), c.axis)) <= exact;
            let touches = match surface {
                Curved::Torus(t) => {
                    norm(cross(axis, c.axis)) <= EXACT
                        && [(1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                            .iter()
                            .any(|&(a, b)| (t.major - (a * c.radius + b * t.minor)).abs() <= exact)
                }
                Curved::Sphere(s) => (s.radius - c.radius).abs() <= exact,
                _ => false,
            };
            if on_axis && touches {
                hoops.push(Hoop {
                    centre,
                    axis: c.axis,
                    radius: c.radius,
                    flat: None,
                    round: [wall, round],
                });
            }
        }
    }
    hoops
}

/// How far `p` is from the circle of `hoop`.
fn off_hoop(hoop: &Hoop, p: [f64; 3]) -> f64 {
    let from = sub(p, hoop.centre);
    let height = dot(from, hoop.axis);
    let across = norm(std::array::from_fn::<f64, 3, _>(|k| {
        from[k] - height * hoop.axis[k]
    }));
    ((across - hoop.radius).powi(2) + height * height).sqrt()
}

/// The height (along the axis of `own`, from its origin) and the radius of the ring about that axis where `own` and `across`
/// touch exactly (see [`Hoop`]), from the surfaces and not from the corners found on it: `None` where they do not touch
/// along a ring. Two surfaces tangent along it meet in a double root (a corner a lateral `x` to the side is `x^2 / 2r` off the
/// surface), so what the corners say of where the ring is, within the band, is only as good as the square root of how well
/// they were fitted, and [`ring`] cannot take them for it.
pub(crate) fn tangent_ring(own: &Curved, across: &Across) -> Option<(f64, f64)> {
    let (planes, curved) = match across {
        Across::Plane(plane) => (vec![**plane], vec![own.clone()]),
        Across::Curved(other) => (Vec::new(), vec![own.clone(), (*other).clone()]),
    };
    let hoops = contact_hoops(&planes, &curved);
    let [hoop] = &hoops[..] else { return None };
    (norm(cross(hoop.axis, own.axis())) <= EXACT)
        .then(|| (dot(sub(hoop.centre, own.origin()), own.axis()), hoop.radius))
}

/// Whether `p` lies on one of the exact circles of contact of the surfaces of a corner (see [`on_contact_ring`]).
pub(crate) fn on_contact_rings(p: [f64; 3], planes: &[Plane], curved: &[Curved]) -> bool {
    contact_hoops(planes, curved)
        .iter()
        .any(|hoop| off_hoop(hoop, p) <= MEET * scale(p))
}

/// The corner of a mesh vertex `p` that touches two surfaces along a ring, as [`across_the_band`] does for a line: they meet
/// in a double root there, so a vertex a lateral `x` to the side of the ring is only `x^2 / 2r` off either (`r` the radius
/// of the tube), the vertex is as good a sample of the surfaces where it is as on the ring, and the corner of the design is
/// on the ring, where the faces are tangent. It goes to the place of the ring that the other surfaces of the corner ask for
/// (where there is none, the nearest) when both surfaces put the vertex within `limit` of them (the vertex is in the band),
/// when it slides no more than `limit` along the ring, and when no other surface is farther from that place than `allowed`
/// (or than the rounding of the numbers).
pub(crate) fn on_contact_ring(
    p: [f64; 3],
    planes: &[Plane],
    curved: &[Curved],
    limit: f64,
    allowed: f64,
) -> Option<[f64; 3]> {
    let hoops = contact_hoops(planes, curved);
    let [hoop] = &hoops[..] else { return None };
    let in_band = hoop
        .flat
        .map(|i| planes[i].distance(p))
        .into_iter()
        .chain(hoop.round.iter().map(|&j| curved[j].distance(p)))
        .all(|d| d.abs() <= limit);
    if !in_band {
        return None;
    }
    let (u, v) = frame_of(hoop.axis);
    let from = sub(p, hoop.centre);
    let start = dot(from, v).atan2(dot(from, u));
    let at = |theta: f64| -> [f64; 3] {
        let (s, c) = theta.sin_cos();
        std::array::from_fn(|k| hoop.centre[k] + hoop.radius * (c * u[k] + s * v[k]))
    };
    // Along the ring, where the other surfaces would have the corner (as `along_line`, with the arc for the length).
    let mut theta = start;
    for _ in 0..8 {
        let (s, c) = theta.sin_cos();
        let here = at(theta);
        let tangent: [f64; 3] = std::array::from_fn(|k| c * v[k] - s * u[k]);
        let (mut asked, mut weight) = (0.0, 0.0);
        let mut add = |gradient: [f64; 3], distance: f64| {
            let slope = dot(gradient, tangent);
            asked += slope * distance;
            weight += slope * slope;
        };
        for (i, plane) in planes.iter().enumerate() {
            if hoop.flat != Some(i) {
                add(plane.normal, plane.distance(here));
            }
        }
        for (j, surface) in curved.iter().enumerate() {
            if let (false, Some(gradient)) = (hoop.round.contains(&j), surface.gradient(here)) {
                add(gradient, surface.distance(here));
            }
        }
        if weight < 1e-12 {
            break; // the other surfaces do not fix a place along the ring
        }
        let step = asked / weight;
        theta -= step / hoop.radius;
        if step.abs() < 1e-15 * scale(here) {
            break;
        }
    }
    let found = at(theta);
    let slid = hoop.radius
        * ((theta - start + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
            - std::f64::consts::PI);
    let exact = allowed.max(MEET * scale(found));
    let meets = planes
        .iter()
        .enumerate()
        .all(|(i, plane)| hoop.flat == Some(i) || plane.distance(found).abs() <= exact)
        && curved
            .iter()
            .enumerate()
            .all(|(j, s)| hoop.round.contains(&j) || s.distance(found).abs() <= exact);
    (slid.abs() <= limit && meets).then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MeshBuilder;
    use crate::brep::{Brep, Surface};
    use crate::curved::{Cone, Kind, Sphere, Torus};
    use crate::solid::prepare;
    use crate::testutil::{
        arc, cube, model_of, prism, revolution, rounded_box, slab_with_top_edge, turn_by, turned,
    };

    /// How far from tangent, in degrees, the faces that are tangent in the design may be along their edge: with the
    /// numbers of the surfaces at ten or a hundred millimetres from the origin and a radius of a millimetre, rounding alone
    /// leaves them a few hundred-thousandths of a degree apart.
    const TANGENT_DEGREES: f64 = 2e-4;

    /// What a surface is given to touch.
    enum Given {
        Plane(Plane),
        Cylinder(Cylinder),
    }

    /// A cube of twelve triangles whose first triangle is the region of `surface` and whose three neighbours are the
    /// regions of `given`: what `make_tangent` needs to find what touches a surface (the corners it judges the surface
    /// by are far from it: the move is not what is tested here).
    fn around(given: &[Given], surface: Curved, tolerance: f64) -> (Mesh, Topology, Regions) {
        let mut builder = MeshBuilder::new();
        for t in cube([0.0; 3], 1.0, false) {
            builder.push_triangle(t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let mut regions = Regions::none(mesh.triangles.len());
        regions.tolerance = tolerance;
        regions.boundary_tolerance = f64::INFINITY;
        let neighbours: Vec<u32> = topology
            .edge_triangles
            .iter()
            .filter_map(|&[a, b]| match (a, b) {
                (0, b) => Some(b),
                (a, 0) => Some(a),
                _ => None,
            })
            .collect();
        for g in given {
            if let Given::Plane(plane) = g {
                regions.planes.push(*plane);
            }
        }
        let mut next = 0;
        for (g, &t) in given.iter().zip(&neighbours) {
            regions.region_of[t as usize] = match g {
                Given::Plane(_) => {
                    next += 1;
                    next - 1
                }
                Given::Cylinder(c) => {
                    regions.curved.push(Curved::Cylinder(*c));
                    (regions.planes.len() + regions.curved.len() - 1) as u32
                }
            };
        }
        regions.curved.push(surface);
        regions.region_of[0] = (regions.planes.len() + regions.curved.len() - 1) as u32;
        (mesh, topology, regions)
    }

    fn unit(v: [f64; 3]) -> [f64; 3] {
        let n = norm(v);
        v.map(|x| x / n)
    }

    /// The surface the unit tests move: the last of the curved ones.
    fn last(regions: &Regions) -> &Curved {
        regions.curved.last().unwrap()
    }

    #[test]
    fn a_size_is_made_what_twelve_decimals_say_and_the_cone_keeps_its_surface() {
        use crate::step::format::derived;
        for value in [
            3.0,
            2.0000000000004,
            0.1 + 0.2,
            7.123456789012345,
            1234.567890123456,
            4.9e-13,
        ] {
            let snapped = written(value);
            assert!(
                (snapped - value).abs() <= 5e-13 + 1e-15 * value.abs(),
                "{value}"
            );
            // what the file says reads back as the number itself, whatever the digits of the text
            assert_eq!(derived(snapped).parse::<f64>().unwrap(), snapped, "{value}");
            assert_eq!(written(snapped), snapped);
        }
        // A cone keeps its apex, its axis and its angle (to the twelfth decimal) and describes itself by a ring whose
        // radius is one of those numbers.
        let apex = [1.0, -2.0, 0.5];
        let mut regions = Regions::none(0);
        regions.curved.push(Curved::Cone(Cone {
            apex,
            axis: [0.0, 0.0, 1.0],
            ref_dir: [1.0, 0.0, 0.0],
            half_angle: 0.700_000_000_000_4,
            base: 3.123_456_789_012_35,
            concave: false,
        }));
        snap_sizes(&mut regions);
        let Curved::Cone(c) = &regions.curved[0] else {
            unreachable!("a cone")
        };
        assert_eq!(c.apex, apex);
        assert!((c.half_angle - 0.7).abs() < 1e-12);
        let ring = c.base * c.half_angle.tan();
        assert_eq!(derived(ring).parse::<f64>().unwrap(), written(ring));
        assert!((ring - 3.123_456_789_012_35 * 0.7f64.tan()).abs() < 1e-11);
    }

    #[test]
    fn a_cone_is_made_exactly_tangent_to_the_flat_faces_that_touch_it() {
        let axis = unit([0.3, -0.5, 0.8]);
        let (u, v) = frame_of(axis);
        for scale in [0.1, 1.0, 10.0] {
            let half = 0.6f64;
            let apex = [2.0 * scale, -scale, 0.5 * scale];
            // The plane tangent to the cone along the line at `azimuth`, `through` farther from the apex than it should
            // be, and at an angle that is `tilt` off the one of the cone's sides.
            let tangent = |azimuth: f64, through: f64, tilt: f64| {
                let radial: [f64; 3] =
                    std::array::from_fn(|i| azimuth.cos() * u[i] + azimuth.sin() * v[i]);
                let angle = half + tilt;
                let normal: [f64; 3] =
                    std::array::from_fn(|i| angle.cos() * radial[i] - angle.sin() * axis[i]);
                Plane {
                    normal,
                    offset: dot(normal, apex) + through,
                }
            };
            let cone = |half_angle: f64| {
                Curved::Cone(Cone {
                    apex,
                    axis,
                    ref_dir: u,
                    half_angle,
                    base: 3.0 * scale,
                    concave: false,
                })
            };
            // Two chamfers a hair off the same angle ask for an axis a hair off: both are tangent in the end.
            for (a, b, wrong, tilts) in [
                (3e-6, -2e-6, 4e-6, (0.0, 0.0)),
                (-4e-6, 4e-6, -3e-6, (2e-8, -3e-8)),
                (0.0, 1e-6, 0.0, (-5e-8, 4e-8)),
            ] {
                let planes = [
                    tangent(0.3, a * scale, tilts.0),
                    tangent(2.1, b * scale, tilts.1),
                ];
                let (mesh, topology, mut regions) =
                    around(&planes.map(Given::Plane), cone(half + wrong), 4e-5 * scale);
                make_tangent(&mesh, &topology, &mut regions, true);
                let Curved::Cone(c) = last(&regions) else {
                    unreachable!("a cone")
                };
                for plane in &regions.planes {
                    assert!(
                        plane.distance(c.apex).abs() < 1e-12 * scale,
                        "scale {scale}: {:e}",
                        plane.distance(c.apex)
                    );
                    assert!(
                        (dot(plane.normal, c.axis).abs() - c.half_angle.sin()).abs() < 1e-12,
                        "{:e}",
                        dot(plane.normal, c.axis).abs() - c.half_angle.sin()
                    );
                }
                // It moved by what the planes asked and no more, and its axis turned by what they differ by.
                assert!(
                    norm(sub(c.apex, apex)) <= 1.1 * (a.abs() + b.abs()) * scale + 1e-12 * scale
                );
                assert!(
                    norm(cross(c.axis, axis)) <= 1e-7,
                    "{:e}",
                    norm(cross(c.axis, axis))
                );
            }
            // A plane that is not at the angle of the cone's sides, or that is too far, is left alone.
            for plane in [
                tangent(0.3, 3e-3 * scale, 0.0),
                Plane {
                    normal: axis,
                    offset: dot(axis, apex),
                },
            ] {
                let (mesh, topology, mut regions) =
                    around(&[Given::Plane(plane)], cone(half), 4e-5 * scale);
                make_tangent(&mesh, &topology, &mut regions, true);
                let Curved::Cone(c) = last(&regions) else {
                    unreachable!("a cone")
                };
                assert_eq!(c.apex, apex);
            }
        }
    }

    #[test]
    fn a_sphere_in_a_corner_of_flat_faces_and_a_fillet_is_made_exactly_tangent_to_all_of_them() {
        // A corner rounded by a sphere of radius 3: two walls and a floor (or a wall, a floor and a vertical fillet of the
        // same radius, whose axis runs through the centre).
        let turn = |v| turn_by([0.4, -0.9, 1.3], v);
        let (x, y, z) = (
            turn([1.0, 0.0, 0.0]),
            turn([0.0, 1.0, 0.0]),
            turn([0.0, 0.0, 1.0]),
        );
        for scale in [0.1, 1.0, 10.0] {
            let radius = 3.0 * scale;
            let centre = [scale, 2.0 * scale, -scale];
            let plane = |n: [f64; 3], miss: f64| Plane {
                normal: n,
                offset: dot(n, centre) + radius + miss * scale,
            };
            let sphere = |centre: [f64; 3], radius: f64| {
                Curved::Sphere(Sphere {
                    centre,
                    axis: z,
                    ref_dir: x,
                    radius,
                    concave: false,
                })
            };
            let tolerance = 4e-5 * scale;
            // three walls, each a hair off
            let given = [
                Given::Plane(plane(x, 3e-6)),
                Given::Plane(plane(y.map(|c| -c), -2e-6)),
                Given::Plane(plane(z, 1e-6)),
            ];
            let (mesh, topology, mut regions) = around(&given, sphere(centre, radius), tolerance);
            make_tangent(&mesh, &topology, &mut regions, true);
            let Curved::Sphere(s) = last(&regions) else {
                unreachable!("a sphere")
            };
            for p in &regions.planes {
                assert!(
                    (p.distance(s.centre).abs() - s.radius).abs() < 1e-12 * scale,
                    "{:e}",
                    p.distance(s.centre).abs() - s.radius
                );
            }
            // two walls and a fillet round the vertical axis through the centre, a micron off it and a hair off in radius
            let fillet = Cylinder {
                origin: [
                    centre[0] + 2e-6 * scale * x[0],
                    centre[1] + 2e-6 * scale * x[1],
                    centre[2] + 2e-6 * scale * x[2],
                ],
                axis: z,
                ref_dir: x,
                radius,
                concave: false,
            };
            let given = [
                Given::Plane(plane(x, 2e-6)),
                Given::Plane(plane(y, 0.0)),
                Given::Cylinder(fillet),
            ];
            let (mesh, topology, mut regions) =
                around(&given, sphere(centre, radius + 3e-6 * scale), tolerance);
            make_tangent(&mesh, &topology, &mut regions, true);
            let Curved::Sphere(s) = last(&regions) else {
                unreachable!("a sphere")
            };
            assert!(
                (s.radius - radius).abs() < 1e-12 * scale,
                "the radius of the fillet: {:e}",
                s.radius - radius
            );
            let across = across_axis(&fillet, s.centre);
            assert!(
                across[0].1.abs().max(across[1].1.abs()) < 1e-12 * scale,
                "on the axis: {across:?}"
            );
            // a sphere of another radius than the fillet's is not tangent to it
            let given = [Given::Plane(plane(x, 0.0)), Given::Cylinder(fillet)];
            let (mesh, topology, mut regions) =
                around(&given, sphere(centre, 1.5 * radius), tolerance);
            make_tangent(&mesh, &topology, &mut regions, true);
            let Curved::Sphere(s) = last(&regions) else {
                unreachable!("a sphere")
            };
            assert_eq!(s.radius, 1.5 * radius);
        }
    }

    #[test]
    fn a_torus_is_made_tangent_to_the_top_and_to_the_wall_that_it_rounds() {
        let turn = |v| turn_by([-0.7, 0.2, 2.2], v);
        let (x, z) = (turn([1.0, 0.0, 0.0]), turn([0.0, 0.0, 1.0]));
        for scale in [0.1, 1.0, 10.0] {
            let (major, minor) = (4.0 * scale, 1.0 * scale);
            // a boss of radius major + minor... rounded at the top: the wall (radius 5) and the top (at height minor)
            let centre = [3.0 * scale, -2.0 * scale, scale];
            let wall = Cylinder {
                origin: centre,
                axis: z,
                ref_dir: x,
                radius: major + minor,
                concave: false,
            };
            let top = Plane {
                normal: z,
                offset: dot(z, centre) + minor + 4e-6 * scale,
            };
            let leaning = unit([z[0] + 2e-8, z[1] - 1e-8, z[2]]);
            let torus = |centre: [f64; 3], major: f64| {
                Curved::Torus(Torus {
                    centre,
                    axis: leaning,
                    ref_dir: x,
                    major,
                    minor,
                    concave: false,
                })
            };
            let off = centre.map(|c| c + 3e-6 * scale);
            let (mesh, topology, mut regions) = around(
                &[Given::Plane(top), Given::Cylinder(wall)],
                torus(off, major + 2e-6 * scale),
                4e-5 * scale,
            );
            make_tangent(&mesh, &topology, &mut regions, true);
            let Curved::Torus(t) = last(&regions) else {
                unreachable!("a torus")
            };
            assert!((regions.planes[0].distance(t.centre).abs() - t.minor).abs() < 1e-12 * scale);
            let across = across_axis(&wall, t.centre);
            assert!(across[0].1.abs().max(across[1].1.abs()) < 1e-12 * scale);
            assert!(
                (t.major + t.minor - wall.radius).abs() < 1e-12 * scale,
                "{:e}",
                t.major + t.minor - wall.radius
            );
            // Coaxial with the wall, to the last digit, though it was fitted a hair off.
            assert_eq!(t.axis, wall.axis);
            assert!(
                norm(cross(t.axis, regions.planes[0].normal)) < 1e-15,
                "square to the top"
            );
        }
    }

    #[test]
    fn a_ring_is_where_two_surfaces_meet_to_the_rounding_of_the_numbers() {
        let turn = |v| turn_by([0.9, 1.4, -0.3], v);
        let (x, z) = (turn([1.0, 0.0, 0.0]), turn([0.0, 0.0, 1.0]));
        for scale in [0.1, 1.0, 10.0] {
            let origin = [scale, -scale, 2.0 * scale];
            // The point at `h` along the axis, in units of the scale.
            let at = |h: f64| -> [f64; 3] { std::array::from_fn(|i| origin[i] + h * scale * z[i]) };
            let cylinder = Cylinder {
                origin,
                axis: z,
                ref_dir: x,
                radius: 2.0 * scale,
                concave: false,
            };
            let cone = Curved::Cone(Cone {
                apex: at(0.0),
                axis: z,
                ref_dir: x,
                half_angle: 0.5,
                base: scale,
                concave: false,
            });
            let sphere = |h: f64, radius: f64| {
                Curved::Sphere(Sphere {
                    centre: at(h),
                    axis: z,
                    ref_dir: x,
                    radius: radius * scale,
                    concave: false,
                })
            };
            let torus = |h: f64, major: f64, minor: f64| {
                Curved::Torus(Torus {
                    centre: at(h),
                    axis: z,
                    ref_dir: x,
                    major: major * scale,
                    minor: minor * scale,
                    concave: false,
                })
            };
            let plane = |h: f64| Plane {
                normal: z,
                offset: dot(z, at(h)),
            };
            let spread = 1e-3 * scale;
            // The ring `(height, radius)` lies on both surfaces, at every angle.
            let on_both =
                |own: &Curved, other: &dyn Fn(&[f64; 3]) -> f64, (height, radius): (f64, f64)| {
                    for angle in [0.0, 1.0, 2.5, 4.0] {
                        let p = own.ring_point(angle, height, radius);
                        assert!(
                            own.distance(p).abs() < 1e-12 * scale,
                            "own {:e}",
                            own.distance(p)
                        );
                        assert!(other(&p).abs() < 1e-12 * scale, "other {:e}", other(&p));
                    }
                };
            let own = Curved::Cylinder(cylinder);
            let near = |h: f64, r: f64| ((h + 1e-6) * scale, (r - 1e-6) * scale);
            // A cylinder meets a sphere of its own radius at its equator, and one that cuts it above or below.
            let tangent = sphere(1.0, 2.0);
            let found =
                ring(&own, &Across::Curved(&tangent), near(1.0, 2.0), spread).expect("a ring");
            assert!(
                (found.0 - scale).abs() < 1e-12 * scale
                    && (found.1 - 2.0 * scale).abs() < 1e-12 * scale
            );
            on_both(&own, &|p| tangent.distance(*p), found);
            let cutting = sphere(1.0, 2.5);
            let up = 1.0 + 1.5;
            let found =
                ring(&own, &Across::Curved(&cutting), near(up, 2.0), spread).expect("a ring");
            assert!((found.0 - up * scale).abs() < 1e-12 * scale);
            on_both(&own, &|p| cutting.distance(*p), found);
            // The corners say which of the two: a ring that is neither is none.
            assert!(ring(&own, &Across::Curved(&cutting), near(3.0, 2.0), spread).is_none());
            // The tube of a torus that touches the cylinder from outside. A cone crosses it at its angle, no ring of it is
            // tangent to anything, and its ring is left to the corners found on it.
            let tube = torus(2.0, 3.0, 1.0);
            let found = ring(&own, &Across::Curved(&tube), near(2.0, 2.0), spread).expect("a ring");
            assert!((found.0 - 2.0 * scale).abs() < 1e-12 * scale);
            on_both(&own, &|p| tube.distance(*p), found);
            let crossing = near(2.0 / 0.5f64.tan(), 2.0);
            assert!(ring(&own, &Across::Curved(&cone), crossing, spread).is_none());
            // A plane square to the axis cuts a cone, a torus and a sphere at the radius they have there.
            let (round, ball) = (torus(0.0, 4.0, 1.0), sphere(0.0, 3.0));
            let wide = 4.0 + 0.75f64.sqrt();
            let cases = [
                (&cone, plane(2.0), near(2.0, 2.0 * 0.5f64.tan())),
                (&round, plane(1.0), near(1.0, 4.0)),
                (&round, plane(0.5), near(0.5, wide)),
                (&ball, plane(2.0), near(2.0, 5f64.sqrt())),
            ];
            for (own, flat, near) in cases {
                let found = ring(own, &Across::Plane(&flat), near, spread).expect("a ring");
                on_both(own, &|p| flat.distance(*p), found);
            }
            // Where the surfaces touch to the rounding of the numbers the ring is the circle of contact, and not the root of
            // that rounding (a plane on a tube by two parts in 1e12, a torus on a cylinder by one).
            let flat = plane(1.0 - 2e-12);
            let grazing =
                ring(&round, &Across::Plane(&flat), near(1.0, 4.0), spread).expect("a ring");
            assert!(
                (grazing.1 - 4.0 * scale).abs() < 1e-12 * scale,
                "{:e}",
                grazing.1 - 4.0 * scale
            );
            let thick = torus(2.0, 3.0, 1.0 + 1e-12);
            let grazing =
                ring(&own, &Across::Curved(&thick), near(2.0, 2.0), spread).expect("a ring");
            assert!(
                (grazing.0 - 2.0 * scale).abs() < 1e-12 * scale,
                "{:e}",
                grazing.0 - 2.0 * scale
            );
            // Not where the plane misses the surface.
            assert!(ring(&ball, &Across::Plane(&plane(4.0)), near(4.0, 1.0), spread).is_none());
        }
    }

    /// Surfaces about one axis, turned and moved, as the tests of rings need them: the wall of radius 2 (at the origin),
    /// and the torus, sphere and flat face at `h` along the axis, all in units of the scale.
    struct Rings {
        scale: f64,
        axis: [f64; 3],
        ref_dir: [f64; 3],
        origin: [f64; 3],
    }

    impl Rings {
        fn new(scale: f64) -> Rings {
            let turn = |v| turn_by([0.9, 1.4, -0.3], v);
            Rings {
                scale,
                axis: turn([0.0, 0.0, 1.0]),
                ref_dir: turn([1.0, 0.0, 0.0]),
                origin: [scale, -scale, 2.0 * scale],
            }
        }

        fn at(&self, h: f64) -> [f64; 3] {
            std::array::from_fn(|i| self.origin[i] + h * self.scale * self.axis[i])
        }

        fn wall(&self) -> Curved {
            Curved::Cylinder(Cylinder {
                origin: self.origin,
                axis: self.axis,
                ref_dir: self.ref_dir,
                radius: 2.0 * self.scale,
                concave: false,
            })
        }

        fn torus(&self, h: f64, major: f64, minor: f64) -> Curved {
            Curved::Torus(Torus {
                centre: self.at(h),
                axis: self.axis,
                ref_dir: self.ref_dir,
                major: major * self.scale,
                minor: minor * self.scale,
                concave: false,
            })
        }

        fn sphere(&self, h: f64, radius: f64) -> Curved {
            Curved::Sphere(Sphere {
                centre: self.at(h),
                axis: self.axis,
                ref_dir: self.ref_dir,
                radius: radius * self.scale,
                concave: false,
            })
        }

        fn plane(&self, h: f64) -> Plane {
            Plane {
                normal: self.axis,
                offset: dot(self.axis, self.at(h)),
            }
        }
    }

    #[test]
    fn the_ring_where_two_surfaces_touch_is_known_from_them_and_not_from_the_corners_found_on_it() {
        for scale in [0.1, 1.0, 10.0] {
            let rings = Rings::new(scale);
            let (wall, spread) = (rings.wall(), 1e-3 * scale);
            // A torus whose tube touches the wall of radius 2 at its outer equator (1 + 1), at 3 along the axis: the ring is
            // there, whichever surface is asked and whatever the corners are (they are not asked).
            let tube = rings.torus(3.0, 1.0, 1.0);
            let exact = |found: Option<(f64, f64)>, height: f64, radius: f64| {
                let (h, r) = found.expect("a ring where they touch");
                assert!(
                    (h - height * scale).abs() < 1e-12 * scale
                        && (r - radius * scale).abs() < 1e-12 * scale,
                    "{h:e} {r:e}"
                );
            };
            exact(tangent_ring(&wall, &Across::Curved(&tube)), 3.0, 2.0);
            // From the side of the torus, the height is measured from the centre of the torus.
            exact(tangent_ring(&tube, &Across::Curved(&wall)), 0.0, 2.0);
            // The inner equator of a torus round the wall (3 - 1) and the ring of a sphere of the radius of the wall.
            exact(
                tangent_ring(&wall, &Across::Curved(&rings.torus(3.0, 3.0, 1.0))),
                3.0,
                2.0,
            );
            exact(
                tangent_ring(&wall, &Across::Curved(&rings.sphere(1.0, 2.0))),
                1.0,
                2.0,
            );
            // A torus on a flat face square to the axis: the ring is in the flat face, of the radius of the circle the tube
            // follows.
            let round = rings.torus(0.0, 4.0, 1.0);
            exact(
                tangent_ring(&round, &Across::Plane(&rings.plane(1.0))),
                1.0,
                4.0,
            );
            exact(
                tangent_ring(&round, &Across::Plane(&rings.plane(-1.0))),
                -1.0,
                4.0,
            );
            // Not where they cut one another, miss a hair, or have no ring to touch along: a plane through the tube, a torus
            // a millionth off the wall, a sphere that cuts it, a torus a millionth off its axis, a tilted flat face, a flat
            // face across a cylinder.
            assert!(tangent_ring(&round, &Across::Plane(&rings.plane(0.5))).is_none());
            assert!(
                tangent_ring(&wall, &Across::Curved(&rings.torus(3.0, 1.0, 1.0 + 1e-6))).is_none()
            );
            assert!(tangent_ring(&wall, &Across::Curved(&rings.sphere(1.0, 2.5))).is_none());
            let shifted = Curved::Torus(Torus {
                centre: std::array::from_fn(|i| rings.at(3.0)[i] + 1e-6 * scale * rings.ref_dir[i]),
                axis: rings.axis,
                ref_dir: rings.ref_dir,
                major: scale,
                minor: scale,
                concave: false,
            });
            assert!(tangent_ring(&wall, &Across::Curved(&shifted)).is_none());
            let tilted = Plane {
                normal: unit(std::array::from_fn(|i| {
                    rings.axis[i] + 1e-6 * rings.ref_dir[i]
                })),
                offset: dot(rings.axis, rings.at(1.0)),
            };
            assert!(tangent_ring(&round, &Across::Plane(&tilted)).is_none());
            assert!(tangent_ring(&wall, &Across::Plane(&rings.plane(1.0))).is_none());
            // The ring of `ring` is the same where the corners are near it.
            let near = (3.0 * scale + 1e-6 * scale, 2.0 * scale);
            assert_eq!(
                ring(&wall, &Across::Curved(&tube), near, spread),
                tangent_ring(&wall, &Across::Curved(&tube))
            );
        }
    }

    #[test]
    fn a_corner_in_the_band_of_a_ring_goes_onto_it_where_the_data_cannot_tell_and_the_rest_meets_it()
     {
        for scale in [0.1, 1.0, 10.0] {
            let rings = Rings::new(scale);
            let (wall, tube) = (rings.wall(), rings.torus(3.0, 1.0, 1.0));
            let curved = [wall.clone(), tube.clone()];
            let limit = 2e-4 * scale;
            // A vertex of the mesh on the tube, up it by the angle `phi` from the equator: `phi^2 / 2` of the radius off the
            // wall, which is `0.8 * limit` for the angle that this gives.
            let phi = (2.0 * 0.8 * limit / scale).sqrt();
            let vertex = |phi: f64, azimuth: f64| {
                tube.ring_point(azimuth, scale * phi.sin(), scale * (1.0 + phi.cos()))
            };
            let truth = |azimuth: f64| tube.ring_point(azimuth, 0.0, 2.0 * scale);
            let found =
                on_contact_ring(vertex(phi, 1.1), &[], &curved, limit, 0.0).expect("on the ring");
            assert!(
                norm(sub(found, truth(1.1))) < 1e-12 * scale,
                "{:e}",
                norm(sub(found, truth(1.1)))
            );
            assert!(on_contact_rings(found, &[], &curved));
            assert!(
                wall.distance(found).abs() < 1e-12 * scale
                    && tube.distance(found).abs() < 1e-12 * scale
            );
            // Not where the vertex is out of the band of either surface, or where the surfaces miss one another by a hair.
            assert!(on_contact_ring(vertex(2.0 * phi, 1.1), &[], &curved, limit, 0.0).is_none());
            let apart = [wall.clone(), rings.torus(3.0, 1.0, 1.0 + 1e-6)];
            assert!(on_contact_ring(vertex(phi, 1.1), &[], &apart, limit, 0.0).is_none());
            assert!(!on_contact_rings(found, &[], &apart));
            // A flat face through the axis that cuts the ring fixes the place along it, and the corner slides there if that is
            // no more than `limit` (a vertex `0.5 * limit` along the ring of it), and not otherwise.
            let side = cross(rings.axis, rings.ref_dir);
            let direction = |azimuth: f64| -> [f64; 3] {
                std::array::from_fn(|i| azimuth.cos() * rings.ref_dir[i] + azimuth.sin() * side[i])
            };
            let flat = {
                let normal = cross(rings.axis, direction(1.3));
                Plane {
                    normal,
                    offset: dot(normal, rings.at(0.0)),
                }
            };
            let slide = |along: f64| vertex(phi, 1.3 + along / (2.0 * scale));
            let found = on_contact_ring(slide(0.5 * limit), &[flat], &curved, limit, 0.0)
                .expect("where the flat face cuts the ring");
            assert!(norm(sub(found, truth(1.3))) < 1e-12 * scale);
            assert!(flat.distance(found).abs() < 1e-12 * scale);
            assert!(on_contact_ring(slide(3.0 * limit), &[flat], &curved, limit, 0.0).is_none());
            // ... unless the flat faces disagree on the place along the ring, none of them fixes a better place than the
            // others, and no surface is farther from where it ends than `allowed`.
            let other = {
                let normal = cross(rings.axis, direction(1.3 + 0.4 * limit / (2.0 * scale)));
                Plane {
                    normal,
                    offset: dot(normal, rings.at(0.0)),
                }
            };
            assert!(
                on_contact_ring(vertex(phi, 1.3), &[flat, other], &curved, limit, 0.0).is_none()
            );
            assert!(
                on_contact_ring(
                    vertex(phi, 1.3),
                    &[flat, other],
                    &curved,
                    limit,
                    0.3 * limit
                )
                .is_some()
            );
        }
    }

    #[test]
    fn a_corner_on_the_line_where_a_cone_touches_a_flat_face_is_on_it_and_on_the_other_faces() {
        let axis = unit([-0.2, 0.7, 0.4]);
        let (u, v) = frame_of(axis);
        for scale in [0.1, 1.0, 10.0] {
            let half = 0.7f64;
            let apex = [scale, 2.0 * scale, -scale];
            let radial: [f64; 3] =
                std::array::from_fn(|i| 0.4f64.cos() * u[i] + 0.4f64.sin() * v[i]);
            let normal: [f64; 3] =
                std::array::from_fn(|i| half.cos() * radial[i] - half.sin() * axis[i]);
            let tangent = Plane {
                normal,
                offset: dot(normal, apex),
            };
            // The face across the cone, square to its axis, at 2 along it.
            let cap = Plane {
                normal: axis,
                offset: dot(axis, apex) + 2.0 * scale,
            };
            let cone = Curved::Cone(Cone {
                apex,
                axis,
                ref_dir: u,
                half_angle: half,
                base: scale,
                concave: false,
            });
            // The corner is on the line at a distance of 2 / cos(half) along it from the apex.
            let along: [f64; 3] = {
                let flat: [f64; 3] =
                    std::array::from_fn(|i| axis[i] - dot(normal, axis) * normal[i]);
                unit(flat)
            };
            let truth: [f64; 3] =
                std::array::from_fn(|i| apex[i] + 2.0 * scale / half.cos() * along[i]);
            // A guess that is a few microns off along the plane and off the line.
            let guess: [f64; 3] = std::array::from_fn(|i| {
                truth[i] + 4e-6 * scale * radial[i] - 3e-6 * scale * axis[i]
            });
            let found = on_contact_line(guess, &[tangent, cap], std::slice::from_ref(&cone));
            assert!(
                norm(sub(found, truth)) < 1e-12 * scale,
                "{:e}",
                norm(sub(found, truth))
            );
            assert!(
                tangent.distance(found).abs() < 1e-12 * scale
                    && cap.distance(found).abs() < 1e-12 * scale
            );
            assert!(cone.distance(found).abs() < 1e-12 * scale);
            // Not on a line where the plane is not tangent to the cone.
            let other = Plane {
                normal: unit([0.0, 0.0, 1.0]),
                offset: 0.0,
            };
            assert_eq!(
                on_contact_line(guess, &[other, cap], std::slice::from_ref(&cone)),
                guess
            );
        }
    }

    #[test]
    fn a_corner_beside_a_line_of_contact_goes_onto_it_only_where_the_data_cannot_tell_and_the_rest_meets_it()
     {
        // A cylinder lying on a flat face, with a flat face across it: put anywhere, any size.
        let axis = unit([-0.2, 0.7, 0.4]);
        let (u, v) = frame_of(axis);
        let at = |q: [f64; 3], origin: [f64; 3]| -> [f64; 3] {
            std::array::from_fn(|k| origin[k] + q[0] * u[k] + q[1] * axis[k] + q[2] * v[k])
        };
        for scale in [0.1, 1.0, 10.0] {
            let origin = [3.0 * scale, -2.0 * scale, scale];
            let radius = 2.0 * scale;
            let flat = Plane {
                normal: v,
                offset: dot(v, origin),
            };
            let cap = |along: f64| Plane {
                normal: axis,
                offset: dot(axis, origin) + along * scale,
            };
            let cylinder = Curved::Cylinder(Cylinder {
                origin: at([0.0, 0.0, radius], origin),
                axis,
                ref_dir: u,
                radius,
                concave: false,
            });
            let limit = 2e-4 * scale;
            let truth = at([0.0, 5.0 * scale, 0.0], origin);
            // A vertex of the mesh `x` to the side of the line that the cylinder is `0.8 * limit` off at, a hair off the flat
            // faces and on the near side of the cap.
            let x = (2.0 * radius * 0.8 * limit).sqrt();
            let vertex = |x: f64, y: f64| at([x, y, 0.2 * limit], origin);
            let curved = std::slice::from_ref(&cylinder);
            let found = across_the_band(
                vertex(x, 5.0 * scale + 0.3 * limit),
                &[flat, cap(5.0)],
                curved,
                limit,
                0.0,
            )
            .expect("on the line");
            assert!(
                norm(sub(found, truth)) < 1e-12 * scale,
                "{:e}",
                norm(sub(found, truth))
            );
            assert!(on_contact_lines(found, &[flat, cap(5.0)], curved));
            // Not where the vertex is out of the band, slides more than `limit` along the line, or two faces across the
            // line disagree on the place along it.
            let nothing = |x: f64, y: f64, planes: &[Plane]| {
                across_the_band(vertex(x, y), planes, curved, limit, 0.0)
            };
            assert!(nothing(2.0 * x, 5.0 * scale, &[flat, cap(5.0)]).is_none());
            assert!(nothing(x, 5.0 * scale + 3.0 * limit, &[flat, cap(5.0)]).is_none());
            let apart = [flat, cap(5.0), cap(5.0 + 0.5 * limit / scale)];
            assert!(nothing(x, 5.0 * scale, &apart).is_none());
            // ... unless the corner is no farther from either than from where the steps would leave it.
            assert!(
                across_the_band(vertex(x, 5.0 * scale), &apart, curved, limit, 0.3 * limit)
                    .is_some()
            );
        }
    }

    /// The corners on the lines of contact of a cone with its flats, `(flat, point)`.
    type Corners = Vec<(usize, [f64; 3])>;

    /// A cone about `axis` from `apex`, the planes tangent to it through its apex at the azimuths `round` (radians) and
    /// the points of the lines of contact at `along` from the apex.
    fn cone_with_flats(
        apex: [f64; 3],
        axis: [f64; 3],
        half: f64,
        round: [f64; 2],
        along: [f64; 2],
    ) -> (Cone, Vec<Plane>, Corners) {
        let (u, v) = frame_of(axis);
        let mut flats = Vec::new();
        let mut corners = Vec::new();
        for (i, (angle, at)) in round.into_iter().zip(along).enumerate() {
            let radial: [f64; 3] = std::array::from_fn(|k| angle.cos() * u[k] + angle.sin() * v[k]);
            let normal: [f64; 3] =
                std::array::from_fn(|k| half.cos() * radial[k] - half.sin() * axis[k]);
            flats.push(Plane {
                normal,
                offset: dot(normal, apex),
            });
            let line: [f64; 3] = unit(std::array::from_fn(|k| {
                axis[k] - dot(normal, axis) * normal[k]
            }));
            corners.push((i, std::array::from_fn(|k| apex[k] + at * line[k])));
        }
        let cone = Cone {
            apex,
            axis,
            ref_dir: u,
            half_angle: half,
            base: 1.0,
            concave: false,
        };
        (cone, flats, corners)
    }

    #[test]
    fn a_cone_is_fitted_to_its_flats_and_to_the_corners_of_its_lines_of_contact() {
        let axis = unit([-0.2, 0.7, 0.4]);
        let (u, v) = frame_of(axis);
        for scale in [0.1, 1.0, 10.0] {
            let apex = [scale, 2.0 * scale, -scale];
            let size = 5.0 * scale;
            // One that has flats and corners of its own and is fitted a hair off them: nothing is symmetric.
            let (truth, flats, corners) =
                cone_with_flats(apex, axis, 0.7, [0.4, 2.7], [3.0 * scale, 4.0 * scale]);
            let off = Cone {
                apex: std::array::from_fn(|k| apex[k] + 3e-5 * scale * [0.3, -0.5, 0.8][k]),
                axis: unit(std::array::from_fn(|k| {
                    axis[k] + 5e-6 * (0.6 * u[k] + 0.8 * v[k])
                })),
                half_angle: 0.7 + 3e-6,
                ..truth
            };
            let fitted = fit_corners(&off, &flats, &[], &corners, &[], size).expect("a cone");
            for (flat, &(_, x)) in flats.iter().zip(&corners) {
                assert!(flat.distance(fitted.apex).abs() < 1e-12 * scale);
                assert!(
                    (dot(flat.normal, fitted.axis).abs() - fitted.half_angle.sin()).abs() < 1e-12
                );
                assert!(line_miss(&fitted, flat, x).abs() < 1e-10 * scale);
            }
            assert!(norm(sub(fitted.apex, truth.apex)) < 1e-9 * scale);
            // Two flats at mirror azimuths and mirror corners: the cone cannot be where both corners say when one of
            // them is a hair off, and goes between them (with the flats exact), where the cone that only touches the
            // flats is off by what the move of its apex and axis made.
            let (truth, flats, mut corners) =
                cone_with_flats(apex, axis, 0.7, [0.4, -0.4], [3.0 * scale, 3.0 * scale]);
            let aside = cross(flats[1].normal, unit(sub(corners[1].1, apex)));
            for (x, a) in corners[1].1.iter_mut().zip(aside) {
                *x += 4e-6 * scale * a;
            }
            let off = Cone {
                apex: std::array::from_fn(|k| apex[k] + 3e-5 * scale * [0.3, -0.5, 0.8][k]),
                half_angle: 0.7 + 3e-6,
                ..truth
            };
            let fitted = fit_corners(&off, &flats, &[], &corners, &[], size).expect("a cone");
            let tangent = fit_corners(&off, &flats, &[], &[], &[], size).expect("a cone");
            let miss = |c: &Cone| {
                corners
                    .iter()
                    .map(|&(i, x)| line_miss(c, &flats[i], x).abs())
                    .fold(0.0, f64::max)
            };
            for flat in &flats {
                assert!(flat.distance(fitted.apex).abs() < 1e-12 * scale);
                assert!(
                    (dot(flat.normal, fitted.axis).abs() - fitted.half_angle.sin()).abs() < 1e-12
                );
            }
            assert!(
                miss(&fitted) <= 2.2e-6 * scale && miss(&fitted) < 0.5 * miss(&tangent),
                "{:e} against {:e}",
                miss(&fitted),
                miss(&tangent)
            );
        }
    }

    #[test]
    fn a_cone_far_from_its_flat_face_is_tangent_to_it_and_square_to_its_cap_among_its_own_corners()
    {
        let axis = unit([-0.2, 0.7, 0.4]);
        let (u, v) = frame_of(axis);
        let half = 0.7f64;
        for scale in [0.1, 1.0, 10.0] {
            for steps in [2usize, 8] {
                let apex = [scale, 2.0 * scale, -scale];
                let (truth, flats, _) =
                    cone_with_flats(apex, axis, half, [0.4, 2.7], [3.0 * scale, 4.0 * scale]);
                let flat = flats[0];
                // Corners on the sides of the true cone, 20 and 21 along its axis from the apex, either side of the line where
                // the flat face touches it.
                let corners: Vec<[f64; 3]> = (0..=steps)
                    .flat_map(|i| {
                        let azimuth = 0.4 + 0.03 * (i as f64 / steps as f64 - 0.5);
                        [20.0, 21.0].map(|z| {
                            std::array::from_fn(|k| {
                                apex[k]
                                    + z * scale * axis[k]
                                    + z * scale
                                        * half.tan()
                                        * (azimuth.cos() * u[k] + azimuth.sin() * v[k])
                            })
                        })
                    })
                    .collect();
                let farthest = |c: &Cone| {
                    let surface = Curved::Cone(*c);
                    corners
                        .iter()
                        .map(|&x| surface.distance(x).abs())
                        .fold(0.0, f64::max)
                };
                let (size, limit) = (21.0 * scale / half.cos(), 9e-5 * scale);
                // A fit a few parts per million off in its angle, slid along the axis to pass through the middle of the
                // corners: its apex is a hair more than the limit from the flat face, and its corners are where they were.
                let wrong = half + 4e-6;
                let slide = 20.5 * scale * (1.0 - half.tan() / wrong.tan());
                let off = Cone {
                    apex: std::array::from_fn(|k| apex[k] + slide * axis[k]),
                    half_angle: wrong,
                    ..truth
                };
                assert!(flat.distance(off.apex).abs() > limit);
                assert!(touches(&off, &flat, size, limit, farthest(&off)));
                // Sides a tenth of a degree off the angle of the flat face that fit their corners to the rounding, or a flat
                // face a few limits off the line, are not touched.
                let crease = Cone {
                    half_angle: half + 2e-3,
                    ..truth
                };
                assert!(!touches(&crease, &flat, size, limit, 0.0));
                let beside = Plane {
                    offset: flat.offset + 5.0 * limit,
                    ..flat
                };
                assert!(!touches(&truth, &beside, size, limit, farthest(&truth)));
                // Fitted to the flat face and the cap across its axis, from an axis that is turned by a few thousandths, it is
                // the true cone: tangent and square to the last digits, and no corner farther from it than the rounding.
                let tilt: [f64; 3] = unit(std::array::from_fn(|k| axis[k] + 3e-3 * u[k]));
                let turned = Cone { axis: tilt, ..off };
                let fitted =
                    fit_corners(&turned, &[flat], &[axis], &[], &corners, size).expect("a cone");
                assert!(flat.distance(fitted.apex).abs() < 1e-12 * scale);
                assert!(
                    (dot(flat.normal, fitted.axis).abs() - fitted.half_angle.sin()).abs() < 1e-12
                );
                assert!(norm(cross(fitted.axis, axis)) < 1e-12);
                // (The corners are as near the true cone as the fit goes: a hair of damping holds back what only they ask for.)
                assert!(
                    farthest(&fitted) < 1e-4 * farthest(&turned),
                    "{:e} against {:e}",
                    farthest(&fitted),
                    farthest(&turned)
                );
            }
        }
    }

    #[test]
    fn a_torus_off_its_wall_and_its_top_or_off_the_cylinder_it_goes_on_as_is_tangent_among_its_own_corners()
     {
        let axis = unit([-0.2, 0.7, 0.4]);
        let (u, v) = frame_of(axis);
        for scale in [0.1, 1.0, 10.0] {
            let centre = [scale, 2.0 * scale, -scale];
            let (major, minor) = (3.0 * scale, scale);
            let truth = Torus {
                centre,
                axis,
                ref_dir: u,
                major,
                minor,
                concave: false,
            };
            // Corners on the true torus: `rings` along the circle from `from` for `ring` radians, and the tube from `tube.0`
            // to `tube.1` radians about it.
            let corners = |from: f64, ring: f64, tube: (f64, f64)| -> Vec<[f64; 3]> {
                (0..=6)
                    .flat_map(|i| (0..=6).map(move |j| (i as f64 / 6.0, j as f64 / 6.0)))
                    .map(|(i, j)| {
                        let (theta, phi) = (from + ring * i, tube.0 + (tube.1 - tube.0) * j);
                        let radial: [f64; 3] =
                            std::array::from_fn(|k| theta.cos() * u[k] + theta.sin() * v[k]);
                        std::array::from_fn(|k| {
                            centre[k]
                                + (major + minor * phi.cos()) * radial[k]
                                + minor * phi.sin() * axis[k]
                        })
                    })
                    .collect()
            };
            let off = |by: [f64; 3]| Torus {
                centre: std::array::from_fn(|k| centre[k] + 1e-3 * scale * by[k]),
                axis: unit(std::array::from_fn(|k| {
                    axis[k] + 3e-3 * (0.6 * u[k] + 0.8 * v[k])
                })),
                major: major + 2e-3 * scale,
                minor: minor - 1e-3 * scale,
                ..truth
            };
            let size = 4.0 * scale;
            let farthest = |t: &Torus, points: &[[f64; 3]]| {
                let surface = Curved::Torus(*t);
                points
                    .iter()
                    .map(|&x| surface.distance(x).abs())
                    .fold(0.0, f64::max)
            };
            // A quarter of the tube from the wall to the top: the top is the width of the tube from the centre along the
            // axis, the wall a cylinder about it of the radius of the circle and the tube, and the torus is square to both
            // with them, which it was not.
            let top = Plane {
                normal: axis,
                offset: dot(axis, centre) + minor,
            };
            let wall = Cylinder {
                origin: centre,
                axis,
                ref_dir: u,
                radius: major + minor,
                concave: false,
            };
            let points = corners(0.2, 0.9, (0.0, std::f64::consts::FRAC_PI_2));
            let contacts = [
                Contact::Flat {
                    plane: top,
                    side: -1.0,
                },
                Contact::Wall {
                    cylinder: wall,
                    a: 1.0,
                    b: -1.0,
                },
            ];
            let wrong = off([0.3, -0.5, 0.8]);
            assert!(fit_torus(&truth, &contacts, &points, size).is_none());
            let fitted = fit_torus(&wrong, &contacts, &points, size).expect("a torus");
            assert!((top.distance(fitted.centre) + fitted.minor).abs() < 1e-11 * scale);
            assert!(norm(cross(fitted.axis, axis)) < 1e-11);
            assert!(norm(sub(fitted.centre, centre)) < 1e-5 * scale);
            assert!((fitted.major - (wall.radius - fitted.minor)).abs() < 1e-11 * scale);
            assert!(farthest(&fitted, &points) < 1e-6 * scale);
            // The tube all the way round from the end of a cylinder of its width that goes on from it along the tangent of
            // the circle: no turn of the axis but the one square to the cylinder's, and the centre level with it.
            let tube = Cylinder {
                origin: std::array::from_fn(|k| centre[k] + major * u[k]),
                axis: v,
                ref_dir: u,
                radius: minor,
                concave: false,
            };
            let points = corners(0.0, 0.9, (0.0, 2.0 * std::f64::consts::PI));
            let wrong = off([-0.6, 0.2, 0.5]);
            let fitted = fit_torus(&wrong, &[Contact::Tube(tube)], &points, size).expect("a torus");
            assert!(dot(fitted.axis, v).abs() < 1e-11);
            let (level, in_plane) = off_cylinder(&fitted, &tube);
            assert!(level.abs() < 1e-11 * scale);
            assert!((norm(in_plane) - fitted.major).abs() < 1e-11 * scale);
            assert!((fitted.minor - minor).abs() < 1e-11 * scale);
            assert!(farthest(&fitted, &points) < 1e-6 * scale);
        }
    }

    /// The angle, in degrees, between the normals of the two faces along every edge between two faces that are tangent in
    /// the design (their normals are within a degree of one another and one of them is curved), the worst of three
    /// points along the edge, with the kinds of their surfaces.
    fn tangent_angles(brep: &Brep) -> Vec<(String, f64)> {
        let mut faces_of: Vec<Vec<usize>> = vec![Vec::new(); brep.edges.len()];
        for (f, face) in brep.faces.iter().enumerate() {
            for l in brep.loops_of(face) {
                for o in brep.edges_of(l) {
                    if !faces_of[o.edge as usize].contains(&f) {
                        faces_of[o.edge as usize].push(f);
                    }
                }
            }
        }
        let normal = |f: usize, p: [f64; 3]| -> Option<[f64; 3]> {
            let face = &brep.faces[f];
            match face.surface {
                Surface::Plane => Some(face.normal),
                Surface::Curved(k) => brep.curved[k as usize]
                    .gradient(p)
                    .map(|g| if face.same_sense { g } else { g.map(|x| -x) }),
                Surface::Nurbs(_) => None,
            }
        };
        let kind = |f: usize| match brep.faces[f].surface {
            Surface::Plane => "pln",
            Surface::Curved(k) => match brep.curved[k as usize].kind() {
                Kind::Cylinder => "cyl",
                Kind::Cone => "con",
                Kind::Torus => "tor",
                Kind::Sphere => "sph",
                Kind::Extrusion => "ext",
            },
            Surface::Nurbs(_) => "nurbs",
        };
        let mut found = Vec::new();
        for (e, faces) in faces_of.iter().enumerate() {
            let [a, b] = faces[..] else { continue };
            if kind(a) == "pln" && kind(b) == "pln" {
                continue;
            }
            let points = brep.edge_points(e, 20);
            let mut worst = 0.0f64;
            for &at in &[3usize, 10, 17] {
                let (Some(n), Some(m)) = (normal(a, points[at]), normal(b, points[at])) else {
                    continue;
                };
                worst = worst.max(dot(n, m).clamp(-1.0, 1.0).acos().to_degrees());
            }
            if worst < 1.0 {
                let mut kinds = [kind(a), kind(b)];
                kinds.sort_unstable();
                found.push((kinds.join("-"), worst));
            }
        }
        found
    }

    /// The faces of `triangles` turned and moved, recognised as a solid, and how far from tangent the faces that are tangent
    /// in the design are: the number of such edges, and the worst angle for each pair of kinds of surface.
    fn tangent_exactness(
        triangles: &[crate::testutil::Tri],
        angles: [f64; 3],
        shift: [f64; 3],
        worst: &mut std::collections::BTreeMap<String, f64>,
    ) -> usize {
        let solid = prepare(&model_of(&turned(triangles, angles, shift))).expect("a valid solid");
        let brep = solid
            .brep_chords(true, true, true, true, false)
            .expect("a B-rep");
        let found = tangent_angles(&brep);
        for (kinds, angle) in &found {
            let at = worst.entry(kinds.clone()).or_insert(0.0);
            *at = at.max(*angle);
        }
        found.len()
    }

    #[test]
    fn the_faces_of_a_rounded_box_that_are_tangent_in_the_design_are_tangent_to_the_last_digit_at_any_size_turn_and_mesh()
     {
        // Twelve strips of a cylinder along the edges, eight patches of a sphere in the corners: a cylinder is tangent to the
        // flat face beside it along a line and to a sphere along a ring.
        let mut worst = std::collections::BTreeMap::new();
        for (scale, steps) in [(0.1, 6), (1.0, 12), (10.0, 24), (1.0, 6), (10.0, 12)] {
            let part = rounded_box(
                (40.0 * scale, 30.0 * scale, 20.0 * scale),
                4.0 * scale,
                steps,
            );
            for (angles, shift) in [
                ([0.0; 3], [0.0; 3]),
                (
                    [0.3, -0.7, 1.1],
                    [100.0 * scale, -50.0 * scale, 30.0 * scale],
                ),
                ([2.1, 0.4, -2.6], [-7.0 * scale, 3.0 * scale, 90.0 * scale]),
            ] {
                let count = tangent_exactness(&part, angles, shift, &mut worst);
                assert!(
                    count >= 48,
                    "scale {scale}, {steps} steps: {count} tangent edges"
                );
            }
        }
        eprintln!("rounded box: worst angle by kinds of surface, degrees: {worst:?}");
        assert!(worst.values().all(|&w| w < TANGENT_DEGREES), "{worst:?}");
    }

    #[test]
    fn the_faces_of_a_slab_with_a_rounded_or_chamfered_top_edge_that_are_tangent_in_the_design_are_tangent_too()
     {
        // The vertical corners are cylinders; the top edge is a torus where it is rounded and a cone, tangent to the two
        // chamfers, at the corners where it is chamfered.
        let mut worst = std::collections::BTreeMap::new();
        for (round, edge) in [(true, 2.0), (false, 1.5)] {
            for (scale, steps) in [(0.1, 8), (1.0, 12), (10.0, 24)] {
                let part = slab_with_top_edge(
                    (40.0 * scale, 30.0 * scale, 10.0 * scale),
                    6.0 * scale,
                    edge * scale,
                    round,
                    (steps, steps),
                );
                for (angles, shift) in [
                    ([0.0; 3], [0.0; 3]),
                    (
                        [0.8, 0.2, -1.4],
                        [50.0 * scale, 20.0 * scale, -30.0 * scale],
                    ),
                ] {
                    let count = tangent_exactness(&part, angles, shift, &mut worst);
                    assert!(
                        count >= 16,
                        "round {round}, scale {scale}: {count} tangent edges"
                    );
                }
            }
        }
        eprintln!("slab: worst angle by kinds of surface, degrees: {worst:?}");
        // (A cylinder and the flat face beside it that is not a corner of the part are `brep::tangent_planes`' and not
        // judged here.)
        assert!(
            worst
                .iter()
                .filter(|(kinds, _)| kinds.as_str() != "cyl-pln")
                .all(|(_, &w)| w < TANGENT_DEGREES),
            "{worst:?}"
        );
    }

    #[test]
    fn the_rounded_mouth_of_a_hole_is_tangent_to_the_wall_and_the_top_to_the_last_digit_at_any_size_turn_and_mesh()
     {
        use std::f64::consts::FRAC_PI_2 as quarter;
        // A washer whose hole has its mouth rounded: the wall of the hole is a cylinder, the round a torus that is tangent to
        // it along a ring and to the top along another; the hole, the round and the mesh at three sizes.
        let mut worst = std::collections::BTreeMap::new();
        for (scale, sides, steps, hole, round) in [
            (0.1, 72, 6, 1.5, 0.5),
            (1.0, 96, 12, 4.0, 1.5),
            (10.0, 144, 24, 0.8, 2.0),
        ] {
            let (hole, round, height) = (hole * scale, round * scale, 6.0 * scale);
            let mut profile = vec![(hole, 0.0), (12.0 * scale, 0.0), (12.0 * scale, height)];
            profile.extend(arc(
                (hole + round, height - round),
                round,
                quarter,
                2.0 * quarter,
                steps,
            ));
            let part = revolution(&profile, sides);
            for (angles, shift) in [
                ([0.0; 3], [0.0; 3]),
                (
                    [-0.6, 1.3, 0.4],
                    [30.0 * scale, -60.0 * scale, 90.0 * scale],
                ),
            ] {
                let count = tangent_exactness(&part, angles, shift, &mut worst);
                assert!(count >= 2, "scale {scale}: {count} tangent edges");
            }
        }
        eprintln!("hole mouth: worst angle by kinds of surface, degrees: {worst:?}");
        assert!(worst.values().all(|&w| w < TANGENT_DEGREES), "{worst:?}");
    }

    #[test]
    fn the_chamfered_and_rounded_corners_of_a_slab_on_a_coarse_mesh_are_tangent_to_the_last_digit_at_any_size_and_turn()
     {
        // The same slab as above, with the arcs of the corners and of the edge cut in a few parts only: each cone and each
        // torus is a short strip, whose axis and angle (or radii) the corners of the strip cannot tell from those of the flat
        // faces and the cylinders that it is tangent to.
        let mut worst = std::collections::BTreeMap::new();
        // (Coarser than this the arcs are no cylinder or torus, and a chamfer's cone is found from six parts.)
        for (round, edge, meshes) in [
            (true, 2.0, [(0.1, 4), (1.0, 5), (10.0, 6)]),
            (false, 1.5, [(0.1, 6), (1.0, 6), (10.0, 7)]),
        ] {
            for (scale, steps) in meshes {
                let part = slab_with_top_edge(
                    (40.0 * scale, 30.0 * scale, 10.0 * scale),
                    6.0 * scale,
                    edge * scale,
                    round,
                    (steps, steps),
                );
                for (angles, shift) in [
                    ([0.0; 3], [0.0; 3]),
                    (
                        [0.5, -0.9, 1.7],
                        [-40.0 * scale, 25.0 * scale, 60.0 * scale],
                    ),
                ] {
                    let count = tangent_exactness(&part, angles, shift, &mut worst);
                    assert!(
                        count >= 8,
                        "round {round}, scale {scale}: {count} tangent edges"
                    );
                }
            }
        }
        eprintln!("coarse slab: worst angle by kinds of surface, degrees: {worst:?}");
        assert!(
            worst
                .iter()
                .filter(|(kinds, _)| kinds.as_str() != "cyl-pln")
                .all(|(_, &w)| w < TANGENT_DEGREES),
            "{worst:?}"
        );
    }

    /// A pin of height 6 shaped like a slot: two semicircles of radius `width / 2` at the ends of two flat sides, each
    /// semicircle a cylinder between the flat faces (they are as far apart as the diameter, to the numbers of the mesh).
    fn slot_pin(length: f64, width: f64, scale: f64, steps: usize) -> Vec<crate::testutil::Tri> {
        use std::f64::consts::FRAC_PI_2 as quarter;
        let radius = width / 2.0;
        let mut outline = arc((length / 2.0, 0.0), radius, -quarter, quarter, steps);
        outline.extend(arc(
            (-length / 2.0, 0.0),
            radius,
            quarter,
            3.0 * quarter,
            steps,
        ));
        let outline: Vec<[f32; 2]> = outline
            .iter()
            .map(|&(x, y)| [(x * scale) as f32, (y * scale) as f32])
            .collect();
        prism(&outline, 0.0, (6.0 * scale) as f32)
    }

    #[test]
    fn the_end_of_a_slot_is_tangent_to_both_flat_faces_to_the_last_digit_at_any_size_turn_and_mesh()
    {
        // A cylinder between two parallel flat faces: the faces are as far apart as the diameter to the numbers of the
        // mesh, a hair more or less, and the cylinder was left halfway between them, a hair from each: the corners of the
        // flat faces, in the double root where they meet, were off the line of contact by the square root of the hair.
        let mut worst = std::collections::BTreeMap::new();
        for scale in [0.1, 1.0, 10.0] {
            for steps in [18, 36, 54] {
                let part = slot_pin(16.0, 6.0, scale, steps);
                for (angles, shift) in [
                    ([0.0; 3], [0.0; 3]),
                    (
                        [0.4, -1.2, 0.9],
                        [60.0 * scale, -20.0 * scale, 10.0 * scale],
                    ),
                ] {
                    let count = tangent_exactness(&part, angles, shift, &mut worst);
                    assert_eq!(count, 4, "scale {scale}, {steps} steps");
                }
            }
        }
        eprintln!("slot: worst angle by kinds of surface, degrees: {worst:?}");
        assert!(worst.values().all(|&w| w < TANGENT_DEGREES), "{worst:?}");
    }

    #[test]
    fn cylinders_that_touch_each_other_and_the_flat_faces_beside_them_are_made_tangent_together() {
        let turn = |v| turn_by([0.9, 1.4, -0.3], v);
        let (x, y, z) = (
            turn([1.0, 0.0, 0.0]),
            turn([0.0, 1.0, 0.0]),
            turn([0.0, 0.0, 1.0]),
        );
        for scale in [0.1, 1.0, 10.0] {
            // A point of the section across the axis (in units of the scale), on the axis at a height of its own.
            let at = |p: (f64, f64)| -> [f64; 3] {
                std::array::from_fn(|i| scale * (7.0 + p.0 * x[i] + p.1 * y[i] + 2.0 * z[i]))
            };
            let cylinder = |centre: (f64, f64), radius: f64, concave: bool| Cylinder {
                origin: at(centre),
                axis: z,
                ref_dir: x,
                radius: radius * scale,
                concave,
            };
            // The flat face along the line `y = 0`, with its normal pointing to either side.
            let wall = |level: f64, up: bool| Plane {
                normal: y.map(|v| if up { v } else { -v }),
                offset: dot(y.map(|v| if up { v } else { -v }), at((0.0, level))),
            };
            // How far the first (`surface`: the last of the curved ones) is from touching the flat faces and the other.
            let gaps = |regions: &Regions| -> Vec<f64> {
                let (Curved::Cylinder(a), Curved::Cylinder(b)) =
                    (last(regions), &regions.curved[0])
                else {
                    unreachable!("two cylinders")
                };
                let mut gaps: Vec<f64> = regions
                    .planes
                    .iter()
                    .map(|plane| plane.distance(a.origin).abs() - a.radius)
                    .collect();
                if regions.curved.len() > 1 {
                    let apart = sub(b.origin, a.origin);
                    let flat: [f64; 3] =
                        std::array::from_fn(|i| apart[i] - dot(apart, a.axis) * a.axis[i]);
                    let wanted = if a.concave == b.concave {
                        (a.radius - b.radius).abs()
                    } else {
                        a.radius + b.radius
                    };
                    gaps.push(norm(flat) - wanted);
                }
                gaps
            };
            let hair = 3e-6 * scale;
            // An S: a pin against a hole, the pin on a flat face (it touches the hole at 60 degrees from the vertical).
            let (pin, hole) = (
                cylinder((0.0, 2.0), 2.0, false),
                (3.5 * 3.0f64.sqrt() / 2.0, 2.0 + 1.75),
            );
            let hole = cylinder(hole, 1.5, true);
            // A compound curve: a larger cylinder with a smaller one inside it where they touch, the larger on the flat face.
            let big = cylinder((0.0, 4.0), 4.0, false);
            let small = cylinder((3.0 * 0.8, 4.0 + 3.0 * 0.6), 1.0, false);
            for (first, second, flat, kind) in [
                (pin, hole, wall(0.0, true), "S"),
                (big, small, wall(0.0, true), "compound"),
            ] {
                let mut off = first;
                off.origin =
                    std::array::from_fn(|i| first.origin[i] + hair * (0.6 * y[i] - 0.3 * x[i]));
                let mut aside = second;
                aside.origin =
                    std::array::from_fn(|i| second.origin[i] + hair * (0.5 * x[i] + 0.7 * y[i]));
                let (mesh, topology, mut regions) = around(
                    &[Given::Plane(flat), Given::Cylinder(aside)],
                    Curved::Cylinder(off),
                    4e-5 * scale,
                );
                assert!(
                    gaps(&regions).iter().any(|g| g.abs() > 1e-7 * scale),
                    "{kind}: it is a hair off"
                );
                make_cylinders_tangent(&mesh, &topology, &mut regions);
                for gap in gaps(&regions) {
                    assert!(gap.abs() < 1e-12 * scale, "scale {scale}, {kind}: {gap:e}");
                }
                // A corner of the cap across the axis where they touch is on both, to the rounding of the numbers.
                let cap = Plane {
                    normal: z,
                    offset: dot(z, at((0.0, 0.0))) + 3.0 * scale,
                };
                let guess = at((1.0, 1.0)).map(|v| v + 4e-6 * scale);
                let corner = on_contact_line(guess, &[cap], &regions.curved);
                for surface in &regions.curved {
                    assert!(
                        surface.distance(corner).abs() < 1e-12 * scale,
                        "{kind}: {:e}",
                        surface.distance(corner)
                    );
                }
                assert!(cap.distance(corner).abs() < 1e-12 * scale);
                // By the least that does it: the hair, and not more.
                for c in regions.curved.iter().filter_map(|c| {
                    if let Curved::Cylinder(c) = c {
                        Some(c)
                    } else {
                        None
                    }
                }) {
                    let (was, now) = if c.radius == off.radius {
                        (off.origin, c.origin)
                    } else {
                        (aside.origin, c.origin)
                    };
                    assert!(norm(sub(now, was)) < 1.5 * hair, "scale {scale}, {kind}");
                }
            }
            // The end of a slot: two flat faces a hair more than a diameter apart, and the cylinder between them: its
            // radius is what they ask for and it is halfway.
            let (below, above) = (wall(-1.5 * scale / scale, true), wall(1.5, false));
            let mut slot = cylinder((0.0, 0.0), 1.5, false);
            slot.origin = std::array::from_fn(|i| slot.origin[i] + 0.4 * hair * y[i]);
            let spread = Plane {
                offset: above.offset - 0.5 * hair,
                ..above
            };
            let (mesh, topology, mut regions) = around(
                &[Given::Plane(below), Given::Plane(spread)],
                Curved::Cylinder(slot),
                4e-5 * scale,
            );
            make_cylinders_tangent(&mesh, &topology, &mut regions);
            for gap in gaps(&regions) {
                assert!(gap.abs() < 1e-12 * scale, "scale {scale}, slot: {gap:e}");
            }
            let Curved::Cylinder(c) = last(&regions) else {
                unreachable!("a cylinder")
            };
            assert!(
                (c.radius - (1.5 * scale + 0.25 * hair)).abs() < 1e-12 * scale,
                "{:e}",
                c.radius
            );
        }
    }
    /// The corner of four faces of the tests of `meet_lines`, in the numbers of a part of size `size`, turned by `angles` and
    /// moved by `shift` (in sizes): the flat face `x = z` that a cone with its apex at the origin touches along the line
    /// `(t, 0, t)`, the cone, the cylinder of radius 1 about the z axis that ends it at the circle `z = 1`, and the flat face
    /// `x = 1` that the cylinder touches along `(1, 0, t)`: the two lines meet at `(1, 0, 1)`. The apex is `miss` (in sizes)
    /// along y from where it was, which the flat face does not mind, so that the line of the cone passes `miss` from the other.
    /// The mesh is a pyramid on the corner whose four sides are the four faces in the order round it, and half of whose base is
    /// the region of a torus when `torus` says so (it touches the first flat face and the cone).
    fn four_faces(
        size: f64,
        angles: [f64; 3],
        shift: [f64; 3],
        miss: f64,
        torus: bool,
    ) -> (Mesh, Topology, Regions) {
        let place = |v: [f64; 3]| -> [f64; 3] {
            let p = turn_by(angles, v.map(|x| x * size));
            std::array::from_fn(|i| p[i] + shift[i] * size)
        };
        let direction = |v: [f64; 3]| turn_by(angles, v);
        let root = std::f64::consts::FRAC_1_SQRT_2;
        // `x = z` goes through the origin, `x = 1` through (1, 0, 0).
        let flat = |normal: [f64; 3], through: [f64; 3]| {
            let normal = direction(normal);
            Plane {
                normal,
                offset: dot(normal, place(through)),
            }
        };
        let first = flat([root, 0.0, -root], [0.0, 0.0, 0.0]);
        let second = flat([1.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
        let cone = Cone {
            apex: place([0.0, miss, 0.0]),
            axis: direction([0.0, 0.0, 1.0]),
            ref_dir: direction([1.0, 0.0, 0.0]),
            half_angle: std::f64::consts::FRAC_PI_4,
            base: size,
            concave: false,
        };
        let cylinder = Cylinder {
            origin: place([0.0, 0.0, 0.0]),
            axis: direction([0.0, 0.0, 1.0]),
            ref_dir: direction([1.0, 0.0, 0.0]),
            radius: size,
            concave: false,
        };
        let apex = [1.0, miss / 2.0, 1.0];
        let base = [
            [1.5, -0.5, 0.5],
            [1.5, 0.5, 0.5],
            [0.5, 0.5, 0.5],
            [0.5, -0.5, 0.5],
        ];
        let point = |v: [f64; 3]| place(v).map(|x| x as f32);
        let mut builder = MeshBuilder::new();
        for i in 0..4 {
            builder.push_triangle([point(apex), point(base[i]), point(base[(i + 1) % 4])]);
        }
        builder.push_triangle([point(base[0]), point(base[2]), point(base[1])]);
        builder.push_triangle([point(base[0]), point(base[3]), point(base[2])]);
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let mut regions = Regions::none(mesh.triangles.len());
        regions.planes = vec![first, second];
        regions.curved = vec![Curved::Cone(cone), Curved::Cylinder(cylinder)];
        // The sides in order round the apex: the first flat face, the cone, the cylinder, the second flat face.
        let sides = [0, 2, 3, 1];
        let order: Vec<usize> = (0..mesh.triangles.len())
            .filter(|&t| {
                mesh.triangles[t].iter().any(|&v| {
                    point(apex).map(f64::from) == mesh.vertices[v as usize].map(f64::from)
                })
            })
            .collect();
        for (&t, &r) in order.iter().zip(&sides) {
            regions.region_of[t] = r;
        }
        if torus {
            regions.curved.push(Curved::Torus(Torus {
                centre: place([1.0, 0.0, 0.5]),
                axis: direction([0.0, 0.0, 1.0]),
                ref_dir: direction([1.0, 0.0, 0.0]),
                major: size,
                minor: 0.5 * size,
                concave: false,
            }));
            // The first of the two triangles of the base has the first flat face and the cone beside it.
            let beside = (0..mesh.triangles.len())
                .find(|t| !order.contains(t))
                .expect("a base");
            regions.region_of[beside] = 4;
        }
        (mesh, topology, regions)
    }

    /// How far the two lines of contact of the four faces are from meeting: the distance of the point nearest to both from
    /// the one that is farther, `None` where there is no line of contact to either.
    fn lines_miss(regions: &Regions) -> Option<f64> {
        let first = contact_lines(&[regions.planes[0]], &[regions.curved[0].clone()]);
        let second = contact_lines(&[regions.planes[1]], &[regions.curved[1].clone()]);
        let (a, b) = (first.first()?, second.first()?);
        let normal = cross(a.direction, b.direction);
        Some(dot(sub(b.point, a.point), normal.map(|x| x / norm(normal))).abs())
    }

    /// How far the numbers of the surfaces of two lists are from one another (all of them: the places of the flat faces,
    /// the axes, the radii and the apexes).
    fn moved(a: &Regions, b: &Regions) -> f64 {
        let mut most = 0.0f64;
        for (p, q) in a.planes.iter().zip(&b.planes) {
            most = most.max((p.offset - q.offset).abs());
            most = most.max(norm(sub(p.normal, q.normal)));
        }
        for (p, q) in a.curved.iter().zip(&b.curved) {
            match (p, q) {
                (Curved::Cylinder(p), Curved::Cylinder(q)) => {
                    most = most.max(norm(sub(p.origin, q.origin)));
                    most = most.max(norm(sub(p.axis, q.axis)));
                    most = most.max((p.radius - q.radius).abs());
                }
                (Curved::Cone(p), Curved::Cone(q)) => {
                    most = most.max(norm(sub(p.apex, q.apex)));
                    most = most.max(norm(sub(p.axis, q.axis)));
                    most = most.max((p.half_angle - q.half_angle).abs());
                }
                _ => {}
            }
        }
        most
    }

    #[test]
    fn two_lines_of_contact_that_miss_one_another_at_a_corner_meet_at_any_size_turn_and_place() {
        for size in [0.1, 1.0, 10.0, 100.0] {
            for (angles, shift) in [
                ([0.3, -0.7, 1.1], [0.123_456, -0.234_567, 0.345_678]),
                ([2.0, 0.4, -0.9], [-1.5, 0.75, 2.25]),
                ([0.0, 0.0, 0.0], [0.123_456, -0.234_567, 0.345_678]),
            ] {
                let miss = 2e-5;
                let (mesh, topology, mut regions) = four_faces(size, angles, shift, miss, false);
                let before = regions.clone();
                let at = lines_miss(&regions).expect("lines");
                assert!(
                    (at - miss * size).abs() <= 1e-9 * size,
                    "size {size}: the lines miss by {at}"
                );
                meet_lines(&mesh, &topology, &mut regions, 1e-3 * size, f64::INFINITY);
                let after = lines_miss(&regions).expect("lines are still lines of contact");
                assert!(
                    after <= MEET * 10.0 * scale(place_of(&regions)),
                    "size {size} angles {angles:?}: the lines still miss by {after:e}"
                );
                // Nothing turns or changes its size; nothing goes farther than the gap asks.
                let (Curved::Cone(a), Curved::Cone(b)) = (&before.curved[0], &regions.curved[0])
                else {
                    panic!("a cone");
                };
                assert_eq!(a.axis, b.axis);
                assert_eq!(a.half_angle, b.half_angle);
                let (Curved::Cylinder(a), Curved::Cylinder(b)) =
                    (&before.curved[1], &regions.curved[1])
                else {
                    panic!("a cylinder");
                };
                assert_eq!(a.axis, b.axis);
                assert_eq!(a.radius, b.radius);
                assert_eq!(before.planes[0].normal, regions.planes[0].normal);
                assert_eq!(before.planes[1].normal, regions.planes[1].normal);
                let slide = moved(&before, &regions);
                assert!(
                    slide > 0.0 && slide <= 2.0 * miss * size,
                    "size {size}: slid {slide:e}"
                );
            }
        }
    }

    /// A point of the corner of `four_faces`: where the apex of its cone is.
    fn place_of(regions: &Regions) -> [f64; 3] {
        match &regions.curved[0] {
            Curved::Cone(c) => c.apex,
            _ => unreachable!("a cone"),
        }
    }

    #[test]
    fn the_flat_faces_and_the_cylinder_of_a_corner_that_are_designed_as_they_are_stay_and_the_cone_goes_to_them()
     {
        for size in [0.5, 1.0, 10.0, 100.0] {
            let (mesh, topology, mut regions) = four_faces(size, [0.0; 3], [0.0; 3], 2e-5, false);
            let before = regions.clone();
            meet_lines(&mesh, &topology, &mut regions, 1e-3 * size, f64::INFINITY);
            assert_eq!(before.planes[0].offset, regions.planes[0].offset);
            assert_eq!(before.planes[1].offset, regions.planes[1].offset);
            let (Curved::Cylinder(a), Curved::Cylinder(b)) =
                (&before.curved[1], &regions.curved[1])
            else {
                panic!("a cylinder");
            };
            assert_eq!(a.origin, b.origin);
            let (Curved::Cone(a), Curved::Cone(b)) = (&before.curved[0], &regions.curved[0]) else {
                panic!("a cone");
            };
            assert!(
                a.apex[1].abs() > 1e-6 * size && b.apex[1].abs() <= 1e-9 * size,
                "size {size}: apex {:?} to {:?}",
                a.apex,
                b.apex
            );
            assert!(lines_miss(&regions).expect("lines") <= 1e-9 * size);
        }
    }

    #[test]
    fn a_surface_that_a_torus_touches_stays_where_it_is_and_the_gap_closes_by_the_others() {
        let size = 3.0;
        let (mesh, topology, mut regions) =
            four_faces(size, [0.4, 1.2, -0.3], [0.5, -1.0, 0.25], 2e-5, true);
        let before = regions.clone();
        meet_lines(&mesh, &topology, &mut regions, 1e-3 * size, f64::INFINITY);
        // The first flat face and the cone have the torus beside them: they stay, the cylinder and the other flat face slide.
        assert_eq!(before.planes[0].offset, regions.planes[0].offset);
        let (Curved::Cone(a), Curved::Cone(b)) = (&before.curved[0], &regions.curved[0]) else {
            panic!("a cone");
        };
        assert_eq!(a.apex, b.apex);
        let (Curved::Cylinder(a), Curved::Cylinder(b)) = (&before.curved[1], &regions.curved[1])
        else {
            panic!("a cylinder");
        };
        assert!(
            norm(sub(a.origin, b.origin)) > 1e-6,
            "the cylinder did not slide"
        );
        assert!(lines_miss(&regions).expect("lines") <= MEET * 10.0 * scale(place_of(&regions)));
    }

    #[test]
    fn a_gap_that_is_more_than_the_limit_is_left_as_it_is() {
        let size = 2.0;
        let (mesh, topology, mut regions) =
            four_faces(size, [0.4, 1.2, -0.3], [0.5, -1.0, 0.25], 2e-5, false);
        let before = regions.clone();
        meet_lines(&mesh, &topology, &mut regions, 1e-5 * size, f64::INFINITY);
        assert_eq!(moved(&before, &regions), 0.0);
    }

    #[test]
    fn the_slide_closes_the_gaps_it_can_and_gives_up_the_one_that_the_others_leave_no_room_for() {
        // Two surfaces that must go on holding one distance (x0 - x1 = 0) and three gaps, two of which ask for the same.
        let hold = |terms: Vec<(Slide, f64)>| Tie {
            terms,
            wanted: 0.0,
            need: Need::Hold,
            tolerance: 1e-9,
        };
        let meet = |terms: Vec<(Slide, f64)>, wanted: f64| Tie {
            terms,
            wanted,
            need: Need::Meet,
            tolerance: 1e-9,
        };
        let ties = vec![
            hold(vec![((0, 0), 1.0), ((1, 0), -1.0)]),
            meet(vec![((0, 0), 1.0)], 3e-5),
            meet(vec![((1, 0), 1.0)], 3e-5),
            meet(vec![((1, 0), 1.0)], -4e-5),
        ];
        let answer = slide_group(&ties, vec![0, 1, 2, 3]).expect("a slide");
        assert!((answer[&(0, 0)] - 3e-5).abs() <= 1e-9, "{answer:?}");
        assert!((answer[&(1, 0)] - 3e-5).abs() <= 1e-9, "{answer:?}");
        // Nothing to close: no slide.
        assert!(slide_group(&ties, vec![0]).is_none());
        // A hold that no slide can keep with the gap: none.
        let stuck = vec![hold(vec![((0, 0), 1.0)]), meet(vec![((0, 0), 1.0)], 3e-5)];
        assert!(slide_group(&stuck, vec![0, 1]).is_none());
        // A gap that is not a number gives no slide to write into a surface.
        let broken = vec![meet(vec![((0, 0), 1.0)], f64::NAN)];
        assert!(slide_group(&broken, vec![0]).is_none());
    }

    #[test]
    fn a_group_that_is_too_big_or_gives_up_too_many_gaps_is_left_as_it_is() {
        let meet = |unknown: usize, wanted: f64| Tie {
            terms: vec![((unknown, 0), 1.0)],
            wanted,
            need: Need::Meet,
            tolerance: 1e-9,
        };
        // A gap on each of 399 surfaces closes, on each of 401 the group is too big.
        let small: Vec<Tie> = (0..MOST_SLIDE_ROWS - 1).map(|k| meet(k, 3e-5)).collect();
        assert!(slide_group(&small, (0..small.len()).collect()).is_some());
        let big: Vec<Tie> = (0..MOST_SLIDE_ROWS + 1).map(|k| meet(k, 3e-5)).collect();
        assert!(slide_group(&big, (0..big.len()).collect()).is_none());
        // Gaps on one surface that ask for different slides: the worst are given up until one is left, if that is not too many.
        let few: Vec<Tie> = (1..=3).map(|k| meet(0, k as f64 * 1e-5)).collect();
        assert!(slide_group(&few, vec![0, 1, 2]).is_some());
        let many: Vec<Tie> = (1..=MOST_GIVEN_UP + 4)
            .map(|k| meet(0, k as f64 * 1e-5))
            .collect();
        assert!(slide_group(&many, (0..many.len()).collect()).is_none());
    }

    #[test]
    fn a_gap_that_is_closed_already_stays_closed_and_is_no_reason_to_slide() {
        let keep = |terms: Vec<(Slide, f64)>| Tie {
            terms,
            wanted: 0.0,
            need: Need::Keep,
            tolerance: 1e-9,
        };
        let meet = |terms: Vec<(Slide, f64)>, wanted: f64| Tie {
            terms,
            wanted,
            need: Need::Meet,
            tolerance: 1e-9,
        };
        // The gap `x0 + x1 = 4e-5` is closed by the least slide, half and half; the corner that is met already (`x1 = 0`) is
        // not given the half: all of it goes to the other surface.
        let ties = vec![
            meet(vec![((0, 0), 1.0), ((1, 0), 1.0)], 4e-5),
            keep(vec![((1, 0), 1.0)]),
        ];
        let answer = slide_group(&ties, vec![0, 1]).expect("a slide");
        assert!((answer[&(0, 0)] - 4e-5).abs() <= 1e-9, "{answer:?}");
        assert!(answer[&(1, 0)].abs() <= 1e-9, "{answer:?}");
        // Without a gap to close it asks for nothing.
        assert!(slide_group(&ties, vec![1]).is_none());
    }
}
