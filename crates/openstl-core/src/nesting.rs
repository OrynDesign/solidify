// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Which shell is what: a solid, a cavity of a solid, or a solid that lies in a cavity.
//!
//! A mesh can hold several closed pieces (shells), and a piece can lie inside another one. The
//! file says what each is by the way it faces: a shell whose normals point away from what it
//! encloses (its signed volume is positive) is material, and one whose normals point into what
//! it encloses (a negative volume) is empty space, which is how a slicer or a CAD program
//! writes the cavity of a hollow part. That is the rule a slicer applies when it fills the
//! regions where the sum of the shells around a point is positive (the non-zero winding rule),
//! and it is the rule here:
//!
//! * a shell that faces outwards is a **solid**;
//! * a shell that faces inwards and whose innermost container faces outwards is a **void** of
//!   that container (a cavity of the solid);
//! * a shell that faces outwards inside a shell that faces inwards is a solid of its own, in
//!   the cavity;
//! * a shell that faces outwards inside another that faces outwards is one more solid: the two
//!   overlap, as they did before cavities were supported (nothing says which of them is
//!   wrong, and no boolean operation is made);
//! * a shell that faces inwards and is inside no shell, or inside another cavity, is neither a
//!   cavity nor a solid: it is a flipped part (the repair turns such a piece around).
//!
//! The shells of one solid (its outer shell and its cavities) must stay apart: a cavity that
//! touches the shell around it, or crosses it, or another cavity, cannot be a cavity of a
//! manifold solid without a boolean operation, and is refused with the reason.
//!
//! **How containment is decided.** The bounding boxes first (a container's box holds the
//! box of what it contains, and it encloses more volume), then the generalised winding number
//! of one vertex of the shell about the triangles of the candidate: the sum of the solid angles
//! the triangles subtend at the point, over 4 pi. For a closed surface it is exactly an integer
//! away from the surface (one inside an outward shell, minus one inside an inward one, zero
//! outside), whatever the triangles look like, so there is no ray to graze an edge, and a point
//! on the surface shows as a fraction. One test per candidate pair, never one per triangle.

use std::collections::HashSet;

use crate::Mesh;
use crate::topology::Topology;
use crate::validate::{cross, dot, norm, sub};

/// What a shell is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    /// Faces outwards: a solid (it may own cavities, the shells that name it in `Void::of`).
    Solid,
    /// Faces inwards inside the solid whose outer shell is `of`: a cavity.
    Void {
        /// The outer shell of the solid that owns the cavity.
        of: u32,
    },
}

/// Why the shells cannot be sorted into solids and cavities.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// Shells that face inwards and are no cavity of any solid, while others face outwards.
    Flipped {
        /// How many.
        inward: usize,
    },
    /// A cavity that touches or crosses the shell around it or another cavity of its solid.
    Together(String),
}

/// A winding number within this of a whole number is that number.
const WHOLE: f64 = 0.1;
/// A shell's box holds another's box when it does so to within this fraction of its size.
const BOX_SLACK: f64 = 1e-9;
/// The most triangle tests that the samples of one pair of shells may cost.
const PAIR_WORK: usize = 4_000_000;
/// The most triangle tests that a whole model may spend on samples before they are cut down to the
/// extremes of each shell (6 vertices), and twice that before they stop: a few hundred cavities in
/// one shell of a hundred thousand triangles must not take minutes. About 40 ns a test.
const TOTAL_WORK: usize = 300_000_000;
/// The most vertices of one shell that are tested against another, and the fewest.
const MOST_SAMPLES: usize = 64;
const FEWEST_SAMPLES: usize = 6;

/// How many triangle tests have been spent on samples.
#[derive(Default)]
struct Work {
    spent: usize,
}

impl Work {
    /// How many vertices of a shell may be tested against a shell of `against` triangles now.
    fn allowed(&self, against: usize) -> usize {
        if self.spent < TOTAL_WORK {
            (PAIR_WORK / against.max(1)).clamp(FEWEST_SAMPLES, MOST_SAMPLES)
        } else if self.spent < 2 * TOTAL_WORK {
            FEWEST_SAMPLES
        } else {
            0
        }
    }

    fn charge(&mut self, samples: usize, against: usize) {
        self.spent = self.spent.saturating_add(samples.saturating_mul(against));
    }
}

/// One shell as the classification sees it.
struct Piece {
    triangles: Vec<u32>,
    low: [f64; 3],
    high: [f64; 3],
    /// Signed volume: positive when it faces outwards.
    volume: f64,
    /// A vertex of the shell that no other shell uses, to ask where the shell lies.
    probe: [f64; 3],
}

/// A triangle that belongs to no shell the classification looks at.
pub(crate) const NO_SHELL: u32 = u32::MAX;

/// The shells as pieces, and the pairs of them that share a vertex (sorted).
struct Pieces {
    list: Vec<Piece>,
    touching: Vec<(u32, u32)>,
}

/// The shells of `mesh` as pieces: `shell_of[t]` is the shell of triangle `t`, or [`NO_SHELL`]
/// for a triangle that is no part of any (it is not looked at); `volumes` holds the signed volume
/// of every shell.
fn pieces_of(mesh: &Mesh, shell_of: &[u32], volumes: &[f64]) -> Pieces {
    let shells = volumes.len();
    let point = |v: u32| mesh.vertices[v as usize].map(f64::from);

    // The vertices that belong to more than one shell: two shells that touch at a corner.
    let mut first_shell = vec![NO_SHELL; mesh.vertices.len()];
    let mut shared = vec![false; mesh.vertices.len()];
    let mut touching: Vec<(u32, u32)> = Vec::new();
    for (t, corners) in mesh.triangles.iter().enumerate() {
        let shell = shell_of[t];
        if shell == NO_SHELL {
            continue;
        }
        for &v in corners {
            let first = first_shell[v as usize];
            if first == NO_SHELL {
                first_shell[v as usize] = shell;
            } else if first != shell {
                shared[v as usize] = true;
                touching.push((first.min(shell), first.max(shell)));
            }
        }
    }
    touching.sort_unstable();
    touching.dedup();

    let mut list: Vec<Piece> = (0..shells)
        .map(|s| Piece {
            triangles: Vec::new(),
            low: [f64::INFINITY; 3],
            high: [f64::NEG_INFINITY; 3],
            volume: volumes[s],
            probe: [0.0; 3],
        })
        .collect();
    let mut probed = vec![false; shells];
    for (t, corners) in mesh.triangles.iter().enumerate() {
        if shell_of[t] == NO_SHELL {
            continue;
        }
        let shell = shell_of[t] as usize;
        let piece = &mut list[shell];
        piece.triangles.push(t as u32);
        for &v in corners {
            let p = point(v);
            piece.low = std::array::from_fn(|axis| piece.low[axis].min(p[axis]));
            piece.high = std::array::from_fn(|axis| piece.high[axis].max(p[axis]));
            if !probed[shell] && !shared[v as usize] {
                piece.probe = p;
                probed[shell] = true;
            }
        }
    }
    for (s, piece) in list.iter_mut().enumerate() {
        if !probed[s] && !piece.triangles.is_empty() {
            // Every vertex is shared: any will do.
            piece.probe = point(mesh.triangles[piece.triangles[0] as usize][0]);
        }
    }
    Pieces { list, touching }
}

/// The innermost container of every shell (of every shell that faces inwards when
/// `inward_only`): of the shells whose box holds its box and that enclose more, the one that
/// encloses the least and has the shell's probe inside it.
fn find_containers(mesh: &Mesh, pieces: &[Piece], inward_only: bool) -> Vec<Option<usize>> {
    let shells = pieces.len();
    let mut order: Vec<usize> = (0..shells).collect();
    order.sort_by(|&a, &b| {
        pieces[a]
            .volume
            .abs()
            .total_cmp(&pieces[b].volume.abs())
            .then(a.cmp(&b))
    });
    let mut container: Vec<Option<usize>> = vec![None; shells];
    for (rank, &inner) in order.iter().enumerate() {
        if inward_only && pieces[inner].volume > 0.0 {
            continue; // what lies round a solid does not change what it is
        }
        for &outer in &order[rank + 1..] {
            if pieces[outer].volume.abs() <= pieces[inner].volume.abs()
                || !box_holds(&pieces[outer], &pieces[inner])
            {
                continue;
            }
            let w = winding(mesh, &pieces[outer].triangles, pieces[inner].probe);
            if (w.abs() - 1.0).abs() < WHOLE {
                container[inner] = Some(outer);
                break;
            }
        }
    }
    container
}

/// The shell of a larger enclosed volume that the shell `s` is partly inside and partly outside
/// (its surface crosses it), if there is one: a cavity that pokes through the wall of a solid.
fn crosses_a_solid(mesh: &Mesh, pieces: &[Piece], s: usize, work: &mut Work) -> Option<usize> {
    let inside = |w: f64| (w.abs() - 1.0).abs() < WHOLE;
    (0..pieces.len()).find(|&c| {
        if c == s
            || pieces[c].volume <= pieces[s].volume.abs()
            || !boxes_meet(&pieces[c], &pieces[s])
            || !surface_in_box(mesh, &pieces[c], &pieces[s])
        {
            return false;
        }
        let found: Vec<bool> = samples(mesh, &pieces[s], work, pieces[c].triangles.len())
            .into_iter()
            .map(|p| inside(winding(mesh, &pieces[c].triangles, p)))
            .collect();
        found.contains(&true) && found.contains(&false)
    })
}

/// Where the shells lie, for the repair: the innermost container of every shell, and for every
/// shell that faces inwards and is inside none, whether it sticks out of a solid it is partly in.
pub(crate) struct Arrangement {
    /// The innermost container of every shell.
    pub container: Vec<Option<usize>>,
    /// Faces inwards, is in no shell, and crosses the surface of a solid.
    pub crossing: Vec<bool>,
}

/// Where the shells lie: `shell_of[t]` is the shell of triangle `t` (or [`NO_SHELL`]), `volumes`
/// the signed volumes of the shells, which must be closed and enclose a volume. The shells are
/// numbered as in `volumes`.
pub(crate) fn arrange(mesh: &Mesh, shell_of: &[u32], volumes: &[f64]) -> Arrangement {
    let pieces = pieces_of(mesh, shell_of, volumes);
    let container = find_containers(mesh, &pieces.list, false);
    let mut work = Work::default();
    let crossing = (0..volumes.len())
        .map(|s| {
            volumes[s] < 0.0
                && container[s].is_none()
                && crosses_a_solid(mesh, &pieces.list, s, &mut work).is_some()
        })
        .collect();
    Arrangement {
        container,
        crossing,
    }
}

/// Sorts the shells of a closed mesh into solids and the cavities of solids.
///
/// `volumes` are the signed volumes of the shells, in the order of the shells of `topology`; no
/// shell is flat.
pub(crate) fn classify(
    mesh: &Mesh,
    topology: &Topology,
    volumes: &[f64],
) -> Result<Vec<Role>, Refusal> {
    let shells = topology.shells;
    let Pieces {
        list: pieces,
        touching,
    } = pieces_of(mesh, &topology.shell_of, volumes);
    let touch = |a: usize, b: usize| {
        touching
            .binary_search(&(a.min(b) as u32, a.max(b) as u32))
            .is_ok()
    };
    // Only the shells that face inwards look for a container (what lies round a solid does not
    // change what it is).
    let container = find_containers(mesh, &pieces, true);

    // What each shell is.
    let inside = |w: f64| (w.abs() - 1.0).abs() < WHOLE;
    let outside = |w: f64| w.abs() < WHOLE;
    let mut work = Work::default();
    let mut roles = vec![Role::Solid; shells];
    let mut flipped = 0;
    for s in 0..shells {
        if pieces[s].volume > 0.0 {
            continue;
        }
        match container[s] {
            Some(c) if pieces[c].volume > 0.0 => roles[s] = Role::Void { of: c as u32 },
            Some(_) => flipped += 1,
            None => {
                // Inside nothing: a flipped part, unless it sticks out of a solid it is partly in
                // (a cavity that pokes through the wall).
                if let Some(c) = crosses_a_solid(mesh, &pieces, s, &mut work) {
                    return Err(Refusal::Together(format!(
                        "a cavity ({} triangles) crosses the surface of a solid ({} triangles): \
                         it is open to the outside, which needs a boolean operation, and that is \
                         not supported",
                        pieces[s].triangles.len(),
                        pieces[c].triangles.len()
                    )));
                }
                flipped += 1;
            }
        }
    }
    if flipped > 0 {
        return Err(Refusal::Flipped { inward: flipped });
    }

    // The shells of one solid stay apart.
    let owner = |s: usize| match roles[s] {
        Role::Void { of } => Some(of as usize),
        Role::Solid => None,
    };
    for v in 0..shells {
        let Some(solid) = owner(v) else { continue };
        let name = |s: usize| format!("{} triangles", pieces[s].triangles.len());
        if touch(v, solid) {
            return Err(Refusal::Together(format!(
                "a cavity ({}) touches the solid around it ({}) at a corner: the surface would not \
                 be a manifold",
                name(v),
                name(solid)
            )));
        }
        // The surface of the solid can only touch or cross the cavity where one of its triangles
        // has a box that meets the cavity's; elsewhere the cavity, which has its probe inside
        // the solid, lies wholly inside it.
        if surface_in_box(mesh, &pieces[solid], &pieces[v]) {
            // Every sampled vertex of the cavity lies inside the solid that owns it...
            for p in samples(mesh, &pieces[v], &mut work, pieces[solid].triangles.len()) {
                let w = winding(mesh, &pieces[solid].triangles, p);
                if !inside(w) {
                    let how = if outside(w) {
                        "crosses the surface of"
                    } else {
                        "touches the surface of"
                    };
                    return Err(Refusal::Together(format!(
                        "a cavity ({}) {how} the solid around it ({}): that needs a boolean \
                         operation, which is not supported",
                        name(v),
                        name(solid)
                    )));
                }
            }
            // ...and the surface of the solid does not reach into the cavity.
            let wall = vertices_in_box(mesh, &pieces[solid], &pieces[v]);
            for p in thin(wall, &mut work, pieces[v].triangles.len()) {
                if !outside(winding(mesh, &pieces[v].triangles, p)) {
                    return Err(Refusal::Together(format!(
                        "the surface of a solid ({}) reaches into a cavity ({}): that needs a \
                         boolean operation, which is not supported",
                        name(solid),
                        name(v)
                    )));
                }
            }
        }
        // Two cavities of one solid are apart.
        for other in v + 1..shells {
            if owner(other) != Some(solid) || !boxes_meet(&pieces[v], &pieces[other]) {
                continue;
            }
            if touch(v, other) {
                return Err(Refusal::Together(format!(
                    "two cavities ({} and {}) of one solid touch at a corner",
                    name(v),
                    name(other)
                )));
            }
            for (a, b) in [(v, other), (other, v)] {
                for p in samples(mesh, &pieces[a], &mut work, pieces[b].triangles.len()) {
                    if !outside(winding(mesh, &pieces[b].triangles, p)) {
                        return Err(Refusal::Together(format!(
                            "two cavities ({} and {}) of one solid overlap",
                            name(v),
                            name(other)
                        )));
                    }
                }
            }
        }
    }
    Ok(roles)
}

/// Does the box of `outer` hold the box of `inner`?
fn box_holds(outer: &Piece, inner: &Piece) -> bool {
    (0..3).all(|axis| {
        let slack = BOX_SLACK * (outer.high[axis] - outer.low[axis]).abs().max(1.0);
        outer.low[axis] - slack <= inner.low[axis] && inner.high[axis] <= outer.high[axis] + slack
    })
}

fn boxes_meet(a: &Piece, b: &Piece) -> bool {
    (0..3).all(|axis| a.low[axis] <= b.high[axis] && b.low[axis] <= a.high[axis])
}

/// The vertices of the triangles of `piece` that lie in the box of `other`.
fn vertices_in_box(mesh: &Mesh, piece: &Piece, other: &Piece) -> Vec<[f64; 3]> {
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for &t in &piece.triangles {
        for v in mesh.triangles[t as usize] {
            let p = mesh.vertices[v as usize].map(f64::from);
            if (0..3).all(|axis| other.low[axis] <= p[axis] && p[axis] <= other.high[axis])
                && seen.insert(v)
            {
                found.push(p);
            }
        }
    }
    found
}

/// Does a triangle of `piece` have a box that meets the box of `other`, widened a hair? When none
/// does, the two surfaces cannot touch or cross.
fn surface_in_box(mesh: &Mesh, piece: &Piece, other: &Piece) -> bool {
    let size = (0..3)
        .map(|axis| piece.high[axis] - piece.low[axis])
        .fold(0.0, f64::max);
    let margin = 1e-6 * size;
    piece.triangles.iter().any(|&t| {
        let corners = mesh.triangles[t as usize].map(|v| mesh.vertices[v as usize].map(f64::from));
        (0..3).all(|axis| {
            let low = corners
                .iter()
                .map(|c| c[axis])
                .fold(f64::INFINITY, f64::min);
            let high = corners
                .iter()
                .map(|c| c[axis])
                .fold(f64::NEG_INFINITY, f64::max);
            low <= other.high[axis] + margin && other.low[axis] - margin <= high
        })
    })
}

/// At most as many of `points` as the work allows against a shell of `against` triangles, evenly
/// spread through the list.
fn thin(points: Vec<[f64; 3]>, work: &mut Work, against: usize) -> Vec<[f64; 3]> {
    let allowed = work.allowed(against);
    let n = points.len();
    let kept: Vec<[f64; 3]> = if n <= allowed {
        points
    } else {
        (0..allowed).map(|k| points[k * n / allowed]).collect()
    };
    work.charge(kept.len(), against);
    kept
}

/// Vertices of `piece` to test against a shell of `against` triangles: the extremes along each
/// axis (they decide whether the piece sticks out) and others spread through it, as many as the
/// work allows.
fn samples(mesh: &Mesh, piece: &Piece, work: &mut Work, against: usize) -> Vec<[f64; 3]> {
    let allowed = work.allowed(against);
    if allowed == 0 {
        return Vec::new();
    }
    let mut vertices: Vec<u32> = Vec::new();
    let mut seen = HashSet::new();
    for &t in &piece.triangles {
        for v in mesh.triangles[t as usize] {
            if seen.insert(v) {
                vertices.push(v);
            }
        }
    }
    let at = |v: u32| mesh.vertices[v as usize].map(f64::from);
    let mut chosen: Vec<u32> = Vec::new();
    for axis in 0..3 {
        let by = |a: &u32, b: &u32| at(*a)[axis].total_cmp(&at(*b)[axis]).then(a.cmp(b));
        chosen.extend(vertices.iter().copied().min_by(by));
        chosen.extend(vertices.iter().copied().max_by(by));
    }
    let spread = allowed.saturating_sub(chosen.len());
    let n = vertices.len();
    for k in 0..spread {
        chosen.push(vertices[k * n / spread]);
    }
    chosen.sort_unstable();
    chosen.dedup();
    work.charge(chosen.len(), against);
    chosen.into_iter().map(at).collect()
}

/// The generalised winding number of the closed surface made of `triangles` about `p`: the sum of
/// the solid angles they subtend, over four pi (Van Oosterom and Strackee). One about a point
/// inside a surface that faces outwards, minus one inside one that faces inwards, zero outside,
/// and a fraction on the surface itself.
pub(crate) fn winding(mesh: &Mesh, triangles: &[u32], p: [f64; 3]) -> f64 {
    let mut half_angles = 0.0;
    for &t in triangles {
        let [a, b, c] =
            mesh.triangles[t as usize].map(|v| sub(mesh.vertices[v as usize].map(f64::from), p));
        let (la, lb, lc) = (norm(a), norm(b), norm(c));
        let numerator = dot(a, cross(b, c));
        let denominator = la * lb * lc + dot(a, b) * lc + dot(b, c) * la + dot(c, a) * lb;
        half_angles += numerator.atan2(denominator);
    }
    half_angles / std::f64::consts::TAU
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MeshBuilder;
    use crate::testutil::{Tri, cube};

    /// The mesh, its topology and the signed volume of every shell.
    fn shells_of(triangles: &[Tri]) -> (Mesh, Topology, Vec<f64>) {
        let mut builder = MeshBuilder::new();
        for t in triangles {
            builder.push_triangle(*t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).expect("closed shells");
        let mut sums = vec![0.0; topology.shells];
        for (t, &[a, b, c]) in mesh.triangles.iter().enumerate() {
            let p = |i: u32| mesh.vertices[i as usize].map(f64::from);
            sums[topology.shell_of[t] as usize] += dot(p(a), cross(p(b), p(c))) / 6.0;
        }
        (mesh, topology, sums)
    }

    fn roles(triangles: &[Tri]) -> Result<Vec<Role>, Refusal> {
        let (mesh, topology, volumes) = shells_of(triangles);
        classify(&mesh, &topology, &volumes)
    }

    #[test]
    fn the_winding_number_is_one_inside_a_shell_and_zero_outside() {
        let (mesh, topology, _) = shells_of(&cube([0.0; 3], 10.0, false));
        let all: Vec<u32> = (0..topology.shell_of.len() as u32).collect();
        assert!((winding(&mesh, &all, [5.0, 5.0, 5.0]) - 1.0).abs() < 1e-12);
        assert!(winding(&mesh, &all, [15.0, 5.0, 5.0]).abs() < 1e-12);
        // On a face: half way.
        assert!((winding(&mesh, &all, [10.0, 5.0, 5.0]).abs() - 0.5).abs() < 1e-9);
        // Turned inside out it is minus one.
        let (mesh, topology, _) = shells_of(&cube([0.0; 3], 10.0, true));
        let all: Vec<u32> = (0..topology.shell_of.len() as u32).collect();
        assert!((winding(&mesh, &all, [5.0, 5.0, 5.0]) + 1.0).abs() < 1e-12);
    }

    #[test]
    fn a_cavity_is_a_void_of_the_solid_around_it() {
        let mut part = cube([0.0; 3], 10.0, false);
        part.extend(cube([3.0; 3], 4.0, true));
        assert_eq!(roles(&part).unwrap(), [Role::Solid, Role::Void { of: 0 }]);
    }

    #[test]
    fn pieces_that_face_outwards_are_all_solids_wherever_they_lie() {
        let mut part = cube([0.0; 3], 10.0, false);
        part.extend(cube([20.0, 0.0, 0.0], 2.0, false)); // apart
        part.extend(cube([3.0; 3], 4.0, false)); // inside the first: they overlap
        assert_eq!(roles(&part).unwrap(), [Role::Solid; 3]);
    }

    #[test]
    fn a_solid_in_a_cavity_and_a_cavity_in_that_solid() {
        // wall, cavity, ball in the cavity, cavity in the ball: depth 0, 1, 2, 3
        let mut part = cube([0.0; 3], 40.0, false);
        part.extend(cube([5.0; 3], 30.0, true));
        part.extend(cube([10.0; 3], 20.0, false));
        part.extend(cube([15.0; 3], 10.0, true));
        assert_eq!(
            roles(&part).unwrap(),
            [
                Role::Solid,
                Role::Void { of: 0 },
                Role::Solid,
                Role::Void { of: 2 }
            ]
        );
    }

    #[test]
    fn two_cavities_of_one_solid_are_both_its_voids() {
        let mut part = cube([0.0; 3], 30.0, false);
        part.extend(cube([3.0; 3], 5.0, true));
        part.extend(cube([15.0; 3], 5.0, true));
        assert_eq!(
            roles(&part).unwrap(),
            [Role::Solid, Role::Void { of: 0 }, Role::Void { of: 0 }]
        );
    }

    #[test]
    fn a_piece_that_faces_inwards_and_is_in_nothing_is_a_flipped_part() {
        let mut part = cube([0.0; 3], 10.0, false);
        part.extend(cube([30.0, 0.0, 0.0], 5.0, true));
        assert_eq!(roles(&part), Err(Refusal::Flipped { inward: 1 }));
    }

    #[test]
    fn a_piece_that_faces_inwards_inside_a_cavity_is_a_flipped_part() {
        // a ball in the cavity that was turned the wrong way: it is no cavity of the cavity
        let mut part = cube([0.0; 3], 20.0, false);
        part.extend(cube([3.0; 3], 14.0, true));
        part.extend(cube([8.0; 3], 4.0, true));
        assert_eq!(roles(&part), Err(Refusal::Flipped { inward: 1 }));
    }

    #[test]
    fn a_cavity_that_pokes_through_the_wall_is_refused_with_the_reason() {
        // half in, half out: its box is not held by the solid's, but part of it is inside
        let mut part = cube([0.0; 3], 10.0, false);
        part.extend(cube([6.0, 3.0, 3.0], 8.0, true));
        match roles(&part) {
            Err(Refusal::Together(why)) => assert!(why.contains("crosses"), "{why}"),
            other => panic!("expected a crossing, got {other:?}"),
        }
        // wholly inside by its box, but one end pushed beyond the wall
        let mut part = cube([0.0; 3], 10.0, false);
        let mut cavity = cube([3.0, 3.0, 3.0], 4.0, true);
        for t in &mut cavity {
            for c in t.iter_mut() {
                if c[0] > 5.0 {
                    c[0] = 12.0;
                }
            }
        }
        part.extend(cavity);
        match roles(&part) {
            Err(Refusal::Together(why)) => assert!(why.contains("crosses"), "{why}"),
            other => panic!("expected a crossing, got {other:?}"),
        }
    }

    /// A tetrahedron whose faces face outwards, or inwards when `inside_out`.
    fn tetrahedron(corners: [[f32; 3]; 4], inside_out: bool) -> Vec<Tri> {
        let centre: [f32; 3] =
            std::array::from_fn(|i| corners.iter().map(|c| c[i]).sum::<f32>() / 4.0);
        [[0, 1, 2], [0, 1, 3], [0, 2, 3], [1, 2, 3]]
            .iter()
            .map(|face| {
                let [a, b, c] = face.map(|i| corners[i]);
                let (u, v) = (sub32(b, a), sub32(c, a));
                let n = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                let out: f32 = (0..3).map(|i| n[i] * (a[i] - centre[i])).sum();
                if (out > 0.0) != inside_out {
                    [a, b, c]
                } else {
                    [a, c, b]
                }
            })
            .collect()
    }

    fn sub32(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }

    #[test]
    fn a_cavity_that_touches_the_solid_at_a_corner_is_refused() {
        // A cavity that reaches the corner of the cube with its tip, and is inside it
        // everywhere else.
        let mut part = cube([0.0; 3], 10.0, false);
        part.extend(tetrahedron(
            [[0.0; 3], [4.0, 1.0, 1.0], [1.0, 4.0, 1.0], [1.0, 1.0, 4.0]],
            true,
        ));
        match roles(&part) {
            Err(Refusal::Together(why)) => assert!(why.contains("touches"), "{why}"),
            other => panic!("expected a touch, got {other:?}"),
        }
        // The same tetrahedron a little way in is a cavity like any other.
        let mut part = cube([0.0; 3], 10.0, false);
        part.extend(tetrahedron(
            [[1.0; 3], [5.0, 2.0, 2.0], [2.0, 5.0, 2.0], [2.0, 2.0, 5.0]],
            true,
        ));
        assert_eq!(roles(&part).unwrap(), [Role::Solid, Role::Void { of: 0 }]);
    }

    #[test]
    fn two_solids_that_touch_at_a_corner_stay_two_solids() {
        let mut part = cube([0.0; 3], 1.0, false);
        part.extend(cube([1.0; 3], 1.0, false));
        assert_eq!(roles(&part).unwrap(), [Role::Solid; 2]);
        // ...and so does a ball resting in a cavity at one corner of it: the solid in the cavity
        // may touch the wall, since it is another solid.
        let mut part = cube([0.0; 3], 20.0, false);
        part.extend(cube([2.0; 3], 10.0, true));
        part.extend(cube([7.0; 3], 5.0, false)); // its far corner at (12,12,12) is the cavity's
        assert_eq!(
            roles(&part).unwrap(),
            [Role::Solid, Role::Void { of: 0 }, Role::Solid]
        );
    }

    #[test]
    fn two_cavities_that_overlap_are_refused() {
        let mut part = cube([0.0; 3], 30.0, false);
        part.extend(cube([5.0; 3], 10.0, true));
        part.extend(cube([10.0; 3], 10.0, true)); // overlaps the first
        match roles(&part) {
            Err(Refusal::Together(why)) => assert!(why.contains("overlap"), "{why}"),
            other => panic!("expected an overlap, got {other:?}"),
        }
    }
}
