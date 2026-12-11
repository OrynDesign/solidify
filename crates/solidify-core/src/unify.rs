// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Pieces of one surface that were found apart.
//!
//! A cylinder or a cone that the mesh cuts into several faces comes out of the recognition as several surfaces: every
//! piece is fitted on its own and they differ by the noise of the mesh, a few microns. A CAD program joins two
//! neighbouring faces into one only where their surfaces are the same surface to the last digit. Pieces that meet
//! tangent along their edges and lie within what the file declares of one another are therefore given one surface,
//! their mean weighted by their areas, written once. No face, edge, loop or vertex is added, taken away or moved. A
//! piece that the mean would take farther from its corners than the file declares is left out of the group, and so is
//! a group that would bend a joint with a face outside it or leave a vertex of the mesh farther from its surface than
//! the farthest vertex of the file is now by more than a tenth of the uncertainty that the file declares, or take a
//! point of its faces out of the box of the mesh by more than the numbers and the facets of the mesh account for.

use std::cell::OnceCell;
use std::collections::BTreeMap;

use crate::Mesh;
use crate::brep::{Brep, Surface, declared};
use crate::contact::SLACK;
use crate::curved::{Cone, Curved, Kind};
use crate::cylinder::{Cylinder, start_direction};
use crate::nurbs_faces::facet_sags;
use crate::precision::spacing;
use crate::step::{MIN_UNCERTAINTY, UNCERTAINTY_MARGIN};
use crate::topology::Topology;
use crate::validate::{cross, dot, norm, sub};

/// Two faces meet tangent where the cosine of the angle between their normals is at least this (three degrees) at every
/// point measured along every edge they share.
const JOINT_COSINE: f64 = 0.998_629_534_754_573_8;
/// Two pieces are one surface where the points of the edges of each, taken onto its surface, are within this many times
/// the uncertainty that the file declares of the surface of the other.
const REACH: f64 = 2.0;
/// An edge is measured at this many parts along it, and at its ends.
const EDGE_STEPS: usize = 6;
/// A group is left as it is where a joint of one of its faces with a face outside it grows by more than this many degrees.
const MOST_WORSE: f64 = 0.5;
/// ... or where a joint that was tangent (at most this many degrees) ends up above `BROKEN`.
const TANGENT: f64 = 0.3;
/// See `TANGENT`.
const BROKEN: f64 = 0.5;
/// A cone whose half angle is this close (radians) to nothing or to a right angle has no mean.
const FLAT_ANGLE: f64 = 1e-3;
/// A group is left as it is where a vertex of the mesh in its faces would end farther from its surface than the farthest
/// vertex of the file is now by more than this share of the uncertainty that the file declares.
const RISE_SHARE: f64 = 0.1;
/// A group is left as it is where its new surface takes a vertex of the mesh in its faces, onto the surface, out of the
/// box of the mesh by more than it was and by more than the noise of the numbers of the mesh at the largest coordinate of
/// the box ([`BOX_ULPS`] units in the last place of an `f32` there, and no less than [`BOX_SHARE`] of that coordinate)
/// and this many times the sag of the facets the vertex is a corner of (what `scripts/check_fidelity.py` allows a face
/// that passes beyond the box: `BOX_SAG`).
const BOX_SAG: f64 = 1.5;
/// See [`BOX_SAG`] (`NOISE_ULPS` of `scripts/verify_step.py`).
const BOX_ULPS: f64 = 2.0;
/// See [`BOX_SAG`].
const BOX_SHARE: f64 = 1.5e-7;
/// A turn of the mesh across an edge beyond this many radians is a crease of the model and no sag (as in
/// `scripts/check_fidelity.py`).
const CREASE: f64 = 1.0;

/// The pieces that make one surface, and that surface.
struct Group {
    /// The numbers in [`Brep::curved`] of the pieces, the first of which is the one the others are moved to.
    pieces: Vec<usize>,
    surface: Curved,
}

/// What the change makes of the B-rep.
struct Plan {
    groups: Vec<Group>,
    /// The face of every piece that moves, and the surface it moves to.
    moves: Vec<(usize, usize)>,
    /// The largest distance of a corner of a face from its new surface.
    deviation: f64,
    /// The vertices of the mesh that the new surfaces leave farther away than the old ones, and how far.
    farther: BTreeMap<usize, f32>,
    /// The `max_distance` and `mean_distance` of the B-rep with those vertices as they are now.
    max_distance: f64,
    mean_distance: f64,
}

impl Brep {
    /// Gives the pieces of one cylinder or cone that were found apart one surface (see the module). Pieces are the faces
    /// on one number of [`Brep::curved`]; two of them go together where
    /// * they are of one kind, a cylinder or a cone with no seam, turned the same way, and share an edge, along which
    ///   their normals are within three degrees of each other,
    /// * the edges of each lie within twice the uncertainty that the file will declare of the surface of the other,
    /// * their mean surface (their areas as weights) is, for every piece of the group, within what the file declares (the
    ///   piece that is farthest is taken out of the group until it is, and the surface of the largest piece stands
    ///   for the mean where that does it) of the corners and of the edges of the piece,
    /// * no vertex of the mesh in a face of the group ends farther from the mean than the largest distance of a vertex
    ///   of the mesh from the surfaces (`max_distance`) is now, plus a tenth (`RISE_SHARE`) of the uncertainty that the
    ///   file declares, and
    /// * no vertex of the mesh in a face of the group ends, on the mean, out of the box of the mesh by more than it
    ///   ends on the surface it has now and by more than the noise of the numbers of the mesh and `BOX_SAG` times the sag
    ///   of the facets it is a corner of, and
    /// * no joint of a face of the group with a face outside it grows by more than half a degree, nor leaves
    ///   tangency (the group that does the most is given up, one at a time).
    ///
    /// The declared deviation grows to the largest distance of a corner from the surface it is given, which is no more
    /// than a twentieth over what the file declared before; the distances of the vertices of the mesh to the surfaces
    /// (`max_distance`, which rises by that tenth at most, and `mean_distance`) are brought up to date, and are only
    /// reported. Returns the number of surfaces that took in more than one piece.
    pub(crate) fn unify_pieces(&mut self, mesh: &Mesh) -> usize {
        let declared = declared(self);
        if self.nurbs_faces > 0
            || self.cylindrical_faces + self.conical_faces < 2
            || self.triangle_face.len() != mesh.triangles.len()
            || self.vertex_distance.len() != mesh.vertices.len()
            || declared <= MIN_UNCERTAINTY / UNCERTAINTY_MARGIN
        {
            return 0;
        }
        let Some(plan) = Pieces::new(self, mesh, declared).and_then(|pieces| pieces.plan()) else {
            return 0;
        };
        for group in &plan.groups {
            self.curved[group.pieces[0]] = group.surface.clone();
        }
        for &(face, piece) in &plan.moves {
            self.faces[face].surface = Surface::Curved(piece as u32);
        }
        // (`exact_deviation` too: the digits of the corners follow it, and they were placed by what it says)
        self.deviation = self.deviation.max(plan.deviation);
        self.exact_deviation = self.exact_deviation.max(plan.deviation);
        for (&vertex, &distance) in &plan.farther {
            self.vertex_distance[vertex] = distance;
        }
        self.max_distance = plan.max_distance;
        self.mean_distance = plan.mean_distance;
        plan.groups.len()
    }
}

/// The faces of a B-rep gathered by the surface they lie on, with what it takes to judge them.
struct Pieces<'a> {
    brep: &'a Brep,
    mesh: &'a Mesh,
    /// What the file declares before its margin (`declared`).
    declared: f64,
    /// The faces on every edge.
    faces_of: Vec<Vec<usize>>,
    /// The faces on every surface that is a cylinder or a cone none of whose faces has a seam (the others have none here).
    faces: Vec<Vec<usize>>,
    /// The points of the edges of every piece, taken onto its surface.
    samples: Vec<Vec<[f64; 3]>>,
    /// The vertices of the faces of every piece.
    corners: Vec<Vec<usize>>,
    /// The area of the triangles of every piece, and the sum of those areas times their centres.
    area: Vec<f64>,
    moment: Vec<[f64; 3]>,
    /// The sag of every triangle of the mesh ([`facet_sags`]), found where a group first needs it.
    sags: OnceCell<Vec<f64>>,
}

impl<'a> Pieces<'a> {
    fn new(brep: &'a Brep, mesh: &'a Mesh, declared: f64) -> Option<Self> {
        let mut faces = vec![Vec::new(); brep.curved.len()];
        for (f, face) in brep.faces.iter().enumerate() {
            if let Surface::Curved(k) = face.surface
                && matches!(brep.curved[k as usize].kind(), Kind::Cylinder | Kind::Cone)
            {
                faces[k as usize].push(f);
            }
        }
        // (a pair takes two pieces)
        if faces.iter().filter(|on| !on.is_empty()).count() < 2 {
            return None;
        }
        let mut faces_of = vec![Vec::new(); brep.edges.len()];
        let mut seamed = vec![false; brep.faces.len()];
        for (f, face) in brep.faces.iter().enumerate() {
            for o in brep.loops_of(face).iter().flat_map(|l| brep.edges_of(l)) {
                let on: &mut Vec<usize> = &mut faces_of[o.edge as usize];
                // (a seam is an edge that a face goes along twice)
                seamed[f] |= on.last() == Some(&f);
                on.push(f);
            }
        }
        for on in &mut faces {
            if on.iter().any(|&f| seamed[f]) {
                on.clear();
            }
        }
        let n = brep.curved.len();
        let mut pieces = Self {
            brep,
            mesh,
            declared,
            faces_of,
            faces,
            samples: vec![Vec::new(); n],
            corners: vec![Vec::new(); n],
            area: vec![0.0; n],
            moment: vec![[0.0; 3]; n],
            sags: OnceCell::new(),
        };
        pieces.measure();
        Some(pieces)
    }

    /// The samples, corners, areas and centres of the pieces.
    fn measure(&mut self) {
        let brep = self.brep;
        for (k, on) in self.faces.iter().enumerate() {
            let surface = &brep.curved[k];
            for &f in on {
                let uses = brep.loops_of(&brep.faces[f]).iter();
                for o in uses.flat_map(|l| brep.edges_of(l)) {
                    let e = o.edge as usize;
                    self.corners[k].extend(brep.edges[e].map(|v| v as usize));
                    for p in brep.edge_points(e, EDGE_STEPS) {
                        if let Some((gradient, d)) = surface.gradient_and_distance(p) {
                            self.samples[k].push(std::array::from_fn(|i| p[i] - d * gradient[i]));
                        }
                    }
                }
            }
            self.corners[k].sort_unstable();
            self.corners[k].dedup();
        }
        for (t, corners) in self.mesh.triangles.iter().enumerate() {
            let Surface::Curved(k) = brep.faces[brep.triangle_face[t] as usize].surface else {
                continue;
            };
            let k = k as usize;
            if self.faces[k].is_empty() {
                continue;
            }
            let [a, b, c] = corners.map(|v| self.mesh.vertices[v as usize].map(f64::from));
            let area = 0.5 * norm(cross(sub(b, a), sub(c, a)));
            self.area[k] += area;
            let moment = self.moment[k];
            self.moment[k] = std::array::from_fn(|i| moment[i] + area * (a[i] + b[i] + c[i]) / 3.0);
        }
    }

    /// The groups, the faces that move, and what that makes of the numbers of the file; none where no group is left.
    fn plan(&self) -> Option<Plan> {
        let links = self.links();
        let mut nodes: Vec<usize> = links.iter().flat_map(|&(a, b)| [a, b]).collect();
        nodes.sort_unstable();
        nodes.dedup();
        let mut groups: Vec<Group> = components(&nodes, &links)
            .into_iter()
            .flat_map(|part| self.refine(part, &links))
            .collect();
        groups.sort_by_key(|g| g.pieces.iter().map(|&m| self.faces[m][0]).min());
        // (before the joints: they are measured with the groups that stay in place)
        let groups = self.within_rise(groups);
        let groups = self.within_box(groups);
        let groups = self.without_bent_joints(groups);
        if groups.is_empty() {
            return None;
        }
        let mut moves = Vec::new();
        for group in &groups {
            for &m in &group.pieces[1..] {
                moves.extend(self.faces[m].iter().map(|&f| (f, group.pieces[0])));
            }
        }
        Some(self.counted(groups, moves))
    }

    /// The pairs of pieces that are one surface: of one kind, turned the same way, tangent along every edge they share and
    /// within `REACH` times the uncertainty of one another.
    fn links(&self) -> Vec<(usize, usize)> {
        let brep = self.brep;
        let mut tangent: BTreeMap<(usize, usize), bool> = BTreeMap::new();
        for (e, on) in self.faces_of.iter().enumerate() {
            let [f, g] = on[..] else { continue };
            let (a, b) = (&brep.faces[f], &brep.faces[g]);
            let (Surface::Curved(ka), Surface::Curved(kb)) = (a.surface, b.surface) else {
                continue;
            };
            let (ka, kb) = (ka as usize, kb as usize);
            if f == g || ka == kb || self.faces[ka].is_empty() || self.faces[kb].is_empty() {
                continue;
            }
            let (sa, sb) = (&brep.curved[ka], &brep.curved[kb]);
            let alike = sa.kind() == sb.kind()
                && sa.concave() == sb.concave()
                && a.same_sense == b.same_sense;
            let meets = alike
                && brep.edge_points(e, EDGE_STEPS).into_iter().all(|p| {
                    matches!((sa.gradient(p), sb.gradient(p)),
                        (Some(x), Some(y)) if dot(x, y) >= JOINT_COSINE)
                });
            *tangent.entry((ka.min(kb), ka.max(kb))).or_insert(true) &= meets;
        }
        let reach = REACH * UNCERTAINTY_MARGIN * self.declared;
        tangent
            .into_iter()
            .filter(|&((a, b), meets)| {
                let apart = self.farthest(&brep.curved[b], a);
                meets && apart.max(self.farthest(&brep.curved[a], b)) <= reach
            })
            .map(|(pair, _)| pair)
            .collect()
    }

    /// The largest distance of the points of the edges of `piece`, on its own surface, from `surface`.
    fn farthest(&self, surface: &Curved, piece: usize) -> f64 {
        let samples = self.samples[piece].iter();
        samples
            .map(|&p| surface.distance(p).abs())
            .fold(0.0, f64::max)
    }

    /// The largest distance of the points of the edges of `piece`, on its own surface, and of its corners from `surface`.
    fn reach(&self, surface: &Curved, piece: usize) -> f64 {
        let corners = self.corners[piece]
            .iter()
            .map(|&v| surface.distance(self.brep.points[v]).abs());
        corners.fold(self.farthest(surface, piece), f64::max)
    }

    /// The piece with the largest area (the first of them).
    fn biggest(&self, pieces: &[usize]) -> usize {
        pieces
            .iter()
            .copied()
            .reduce(|a, b| if self.area[b] > self.area[a] { b } else { a })
            .expect("a group has pieces")
    }

    /// The groups that `part` makes: its mean surface where every piece is within what the file declares of it, and
    /// otherwise what is left of it once the piece that is farthest is taken out, in as many parts as it falls into.
    fn refine(&self, part: Vec<usize>, links: &[(usize, usize)]) -> Vec<Group> {
        let limit = SLACK * self.declared;
        let (mut work, mut done) = (vec![part], Vec::new());
        while let Some(pieces) = work.pop() {
            if pieces.len() < 2 {
                continue;
            }
            let Some(mean) = self.mean_surface(&pieces) else {
                continue;
            };
            let reaches =
                |s: &Curved| -> Vec<f64> { pieces.iter().map(|&m| self.reach(s, m)).collect() };
            let mut reach = reaches(&mean);
            let mut surface = mean;
            if reach.iter().any(|&r| r > limit) {
                let own = self.brep.curved[self.biggest(&pieces)].clone();
                let by_own = reaches(&own);
                if by_own.iter().all(|&r| r <= limit) {
                    (surface, reach) = (own, by_own);
                }
            }
            // (the first of equal ones: the order of the pieces decides)
            let (worst, most) = reach
                .iter()
                .copied()
                .enumerate()
                .reduce(|a, b| if b.1 > a.1 { b } else { a })
                .expect("a group has pieces");
            if most <= limit {
                done.push(Group { pieces, surface });
                continue;
            }
            let rest: Vec<usize> = pieces
                .iter()
                .enumerate()
                .filter(|&(i, _)| i != worst)
                .map(|(_, &m)| m)
                .collect();
            work.extend(components(&rest, links).into_iter().filter(|c| c.len() > 1));
        }
        done
    }

    /// The mean of the surfaces of `pieces` weighted by their areas: the axis is the mean of the axes (turned to the
    /// way the largest piece's runs), and a cylinder's radius and the point of its axis, a cone's half angle, radius and
    /// point of its axis in the plane through the centre of the pieces, are the means of theirs. None where a cone's
    /// axis runs the other way than the largest piece's or the mean is no cone.
    fn mean_surface(&self, pieces: &[usize]) -> Option<Curved> {
        let weight: f64 = pieces.iter().map(|&m| self.area[m]).sum();
        let big = &self.brep.curved[self.biggest(pieces)];
        let centre: [f64; 3] = std::array::from_fn(|i| {
            pieces.iter().map(|&m| self.moment[m][i]).sum::<f64>() / weight
        });
        let (mut direction, mut at, mut radius, mut half) = ([0.0; 3], [0.0; 3], 0.0, 0.0);
        for &m in pieces {
            let w = self.area[m] / weight;
            let surface = &self.brep.curved[m];
            let sign = if dot(surface.axis(), big.axis()) >= 0.0 {
                1.0
            } else {
                -1.0
            };
            let (origin, axis) = (surface.origin(), surface.axis());
            // the point of its axis in the plane through the centre, and its radius there
            let along = dot(sub(centre, origin), axis);
            match surface {
                Curved::Cylinder(c) => radius += w * c.radius,
                Curved::Cone(c) if sign > 0.0 => {
                    radius += w * along * c.half_angle.tan();
                    half += w * c.half_angle;
                }
                _ => return None,
            }
            direction = std::array::from_fn(|i| direction[i] + w * sign * axis[i]);
            at = std::array::from_fn(|i| at[i] + w * (origin[i] + along * axis[i]));
        }
        let axis = unit(direction)?;
        let r = big.ref_dir();
        let ref_dir = unit(std::array::from_fn(|i| r[i] - dot(r, axis) * axis[i]))
            .unwrap_or_else(|| start_direction(axis));
        match big {
            Curved::Cylinder(c) => Some(Curved::Cylinder(Cylinder {
                origin: at,
                axis,
                ref_dir,
                radius,
                concave: c.concave,
            })),
            Curved::Cone(c) => {
                let flat = !(FLAT_ANGLE..=std::f64::consts::FRAC_PI_2 - FLAT_ANGLE).contains(&half);
                let base = radius / half.tan();
                (!flat && base > 0.0).then(|| {
                    Curved::Cone(Cone {
                        apex: std::array::from_fn(|i| at[i] - base * axis[i]),
                        axis,
                        ref_dir,
                        half_angle: half,
                        base,
                        concave: c.concave,
                    })
                })
            }
            _ => None,
        }
    }

    /// The outward normal of face `f` at `p`, with the surfaces as `surfaces` has them.
    fn normal(&self, f: usize, surfaces: &[Curved], p: [f64; 3]) -> Option<[f64; 3]> {
        let face = &self.brep.faces[f];
        match face.surface {
            Surface::Plane => Some(face.normal),
            Surface::Curved(k) => {
                let up = surfaces[k as usize].gradient(p)?;
                Some(if face.same_sense { up } else { up.map(|x| -x) })
            }
            Surface::Nurbs(_) => None,
        }
    }

    /// The largest angle, in degrees, between the outward normals of faces `f` and `g` along edge `e`.
    fn joint(&self, e: usize, (f, g): (usize, usize), surfaces: &[Curved]) -> f64 {
        let points = self.brep.edge_points(e, EDGE_STEPS);
        points
            .into_iter()
            .filter_map(|p| {
                let cosine = dot(self.normal(f, surfaces, p)?, self.normal(g, surfaces, p)?);
                Some(cosine.clamp(-1.0, 1.0).acos().to_degrees())
            })
            .fold(0.0, f64::max)
    }

    /// `groups` without the ones that would leave a vertex of the mesh in one of their faces more than `RISE_SHARE` of
    /// the uncertainty that the file declares farther from their surface than the farthest vertex of the file is now.
    fn within_rise(&self, groups: Vec<Group>) -> Vec<Group> {
        let brep = self.brep;
        let mut owner = vec![usize::MAX; brep.curved.len()];
        for (i, group) in groups.iter().enumerate() {
            for &m in &group.pieces {
                owner[m] = i;
            }
        }
        let mut farthest = vec![0.0f64; groups.len()];
        for (t, corners) in self.mesh.triangles.iter().enumerate() {
            let Surface::Curved(k) = brep.faces[brep.triangle_face[t] as usize].surface else {
                continue;
            };
            let i = owner[k as usize];
            let Some(group) = groups.get(i) else {
                continue;
            };
            for &v in corners {
                let p = self.mesh.vertices[v as usize].map(f64::from);
                // (as `f32`, which is what `max_distance` becomes in `counted`)
                let distance = f64::from(group.surface.distance(p).abs() as f32);
                farthest[i] = farthest[i].max(distance);
            }
        }
        let allowed = brep.max_distance + RISE_SHARE * UNCERTAINTY_MARGIN * self.declared;
        groups
            .into_iter()
            .zip(farthest)
            .filter(|&(_, far)| far <= allowed)
            .map(|(group, _)| group)
            .collect()
    }

    /// `groups` without the ones whose surface takes a vertex of the mesh in one of their faces, onto the surface, out of
    /// the box of the mesh by more than the surface it is on now does and by more than the noise of the numbers of the
    /// mesh and `BOX_SAG` times the sag of the facet the vertex is a corner of (see `BOX_SAG`). A vertex that is farther
    /// from the box than it is from the surface is not looked at, and the sags are found only for one that is.
    fn within_box(&self, groups: Vec<Group>) -> Vec<Group> {
        let (brep, mesh) = (self.brep, self.mesh);
        let (low, high) = box_of(mesh);
        let noise = box_noise(low, high, mesh.offset);
        let mut owner = vec![usize::MAX; brep.curved.len()];
        for (i, group) in groups.iter().enumerate() {
            for &m in &group.pieces {
                owner[m] = i;
            }
        }
        let mut beyond = vec![false; groups.len()];
        for (t, corners) in mesh.triangles.iter().enumerate() {
            let Surface::Curved(k) = brep.faces[brep.triangle_face[t] as usize].surface else {
                continue;
            };
            let i = owner[k as usize];
            if i >= groups.len() || beyond[i] {
                continue;
            }
            for &v in corners {
                let p = mesh.vertices[v as usize].map(f64::from);
                let Some((gradient, d)) = groups[i].surface.gradient_and_distance(p) else {
                    continue;
                };
                // (the vertex is inside the box: it is `gap` from its nearest side, and the surface is `d` from it)
                let gap = (0..3)
                    .map(|a| (high[a] - p[a]).min(p[a] - low[a]))
                    .fold(f64::INFINITY, f64::min);
                if d.abs() - gap <= noise {
                    continue;
                }
                let new = over(p, gradient, d, low, high);
                let was = brep.curved[k as usize]
                    .gradient_and_distance(p)
                    .map_or(f64::NEG_INFINITY, |(gradient, d)| {
                        over(p, gradient, d, low, high)
                    });
                if new <= noise.max(was) {
                    continue;
                }
                let sag = self.sags.get_or_init(|| {
                    Topology::build(mesh).map_or_else(
                        |_| vec![0.0; mesh.triangles.len()],
                        |topology| facet_sags(mesh, &topology, CREASE),
                    )
                })[t];
                if new > noise + BOX_SAG * sag {
                    beyond[i] = true;
                    break;
                }
            }
        }
        groups
            .into_iter()
            .zip(beyond)
            .filter(|&(_, beyond)| !beyond)
            .map(|(group, _)| group)
            .collect()
    }

    /// `groups` without the ones that bend a joint of one of their faces with a face outside the group (the one that does
    /// it most first, and the joints are measured again with the others in place).
    fn without_bent_joints(&self, mut groups: Vec<Group>) -> Vec<Group> {
        loop {
            let mut after = self.brep.curved.clone();
            let mut owner = vec![usize::MAX; after.len()];
            for (i, group) in groups.iter().enumerate() {
                for &m in &group.pieces {
                    after[m] = group.surface.clone();
                    owner[m] = i;
                }
            }
            let mut bent: Vec<(usize, f64)> = Vec::new();
            for (i, group) in groups.iter().enumerate() {
                let mut joints: BTreeMap<(usize, usize), (f64, f64)> = BTreeMap::new();
                for &f in group.pieces.iter().flat_map(|&m| &self.faces[m]) {
                    let uses = self.brep.loops_of(&self.brep.faces[f]).iter();
                    for o in uses.flat_map(|l| self.brep.edges_of(l)) {
                        let e = o.edge as usize;
                        for &g in &self.faces_of[e] {
                            let inside = matches!(self.brep.faces[g].surface,
                                Surface::Curved(k) if owner[k as usize] == i);
                            if g == f || inside {
                                continue;
                            }
                            let (before, now) = (
                                self.joint(e, (f, g), &self.brep.curved),
                                self.joint(e, (f, g), &after),
                            );
                            let worst = joints.entry((f, g)).or_default();
                            *worst = (worst.0.max(before), worst.1.max(now));
                        }
                    }
                }
                let worse = joints
                    .values()
                    .filter(|&&(before, now)| {
                        (before <= TANGENT && now > BROKEN) || now - before > MOST_WORSE
                    })
                    .map(|&(before, now)| now - before)
                    .reduce(f64::max);
                if let Some(worse) = worse {
                    bent.push((i, worse));
                }
            }
            // (the first of equal ones, which two groups that share the joint are)
            let Some((worst, _)) = bent
                .into_iter()
                .reduce(|a, b| if b.1 > a.1 { b } else { a })
            else {
                return groups;
            };
            groups.remove(worst);
        }
    }

    /// `Plan` of `groups` and `moves`: the deviation of the corners from the new surfaces, and the distance of every vertex of
    /// the mesh that lies in a face that moves from them, where that is more than it was.
    fn counted(&self, groups: Vec<Group>, moves: Vec<(usize, usize)>) -> Plan {
        let brep = self.brep;
        let mut owner = vec![usize::MAX; brep.curved.len()];
        let mut deviation = 0.0f64;
        for (i, group) in groups.iter().enumerate() {
            for &m in &group.pieces {
                owner[m] = i;
                let corners = self.corners[m].iter();
                for &v in corners {
                    deviation = deviation.max(group.surface.distance(brep.points[v]).abs());
                }
            }
        }
        let mut farther: BTreeMap<usize, f32> = BTreeMap::new();
        for (t, corners) in self.mesh.triangles.iter().enumerate() {
            let Surface::Curved(k) = brep.faces[brep.triangle_face[t] as usize].surface else {
                continue;
            };
            let Some(group) = groups.get(owner[k as usize]) else {
                continue;
            };
            for &v in corners {
                let p = self.mesh.vertices[v as usize].map(f64::from);
                let distance = group.surface.distance(p).abs() as f32;
                let was = *farther
                    .get(&(v as usize))
                    .unwrap_or(&brep.vertex_distance[v as usize]);
                if distance > was {
                    farther.insert(v as usize, distance);
                }
            }
        }
        let (mut max_distance, mut sum) = (brep.max_distance, 0.0f64);
        for (&v, &distance) in &farther {
            max_distance = max_distance.max(f64::from(distance));
            sum += f64::from(distance) - f64::from(brep.vertex_distance[v]);
        }
        let vertices = brep.vertex_distance.len() as f64;
        Plan {
            groups,
            moves,
            deviation,
            farther,
            max_distance,
            mean_distance: brep.mean_distance + sum / vertices,
        }
    }
}

/// The box of the vertices of `mesh`: its lowest and highest coordinates.
fn box_of(mesh: &Mesh) -> ([f64; 3], [f64; 3]) {
    let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for v in &mesh.vertices {
        for a in 0..3 {
            low[a] = low[a].min(f64::from(v[a]));
            high[a] = high[a].max(f64::from(v[a]));
        }
    }
    (low, high)
}

/// The noise of the numbers of a mesh with this box, where its file has them (`offset` from the mesh): [`BOX_ULPS`] units
/// in the last place of an `f32` at the largest coordinate of the box, and no less than [`BOX_SHARE`] of it.
fn box_noise(low: [f64; 3], high: [f64; 3], offset: [f64; 3]) -> f64 {
    let largest = (0..3)
        .flat_map(|a| [low[a] + offset[a], high[a] + offset[a]])
        .fold(0.0f64, |m, x| m.max(x.abs()));
    (BOX_ULPS * spacing(largest as f32)).max(BOX_SHARE * largest)
}

/// How far the point of a surface that is nearest to `p`, `d` away from it along `gradient`, is beyond the box (negative
/// inside it).
fn over(p: [f64; 3], gradient: [f64; 3], d: f64, low: [f64; 3], high: [f64; 3]) -> f64 {
    (0..3)
        .map(|a| {
            let x = p[a] - d * gradient[a];
            (x - high[a]).max(low[a] - x)
        })
        .fold(f64::NEG_INFINITY, f64::max)
}

/// `v` as a unit vector; none where it has no length.
fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let length = norm(v);
    (length > 0.0 && length.is_finite()).then(|| v.map(|x| x / length))
}

/// The parts of `nodes` that `links` join, each sorted.
fn components(nodes: &[usize], links: &[(usize, usize)]) -> Vec<Vec<usize>> {
    let mut next: BTreeMap<usize, Vec<usize>> = nodes.iter().map(|&n| (n, Vec::new())).collect();
    for &(a, b) in links {
        if next.contains_key(&a) && next.contains_key(&b) {
            next.entry(a).or_default().push(b);
            next.entry(b).or_default().push(a);
        }
    }
    let mut parts = Vec::new();
    while let Some((&start, _)) = next.first_key_value() {
        let (mut part, mut stack) = (Vec::new(), vec![start]);
        while let Some(node) = stack.pop() {
            if let Some(joined) = next.remove(&node) {
                part.push(node);
                stack.extend(joined);
            }
        }
        part.sort_unstable();
        parts.push(part);
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brep::{Curve, Face, Loop, Oriented};
    use crate::curved::{Cone, Sphere, Torus};
    use crate::nesting::Role;
    use crate::step::{StepOptions, write_brep};

    const Z: [f64; 3] = [0.0, 0.0, 1.0];
    /// How far round the axis a piece of a strip reaches, in radians.
    const SPAN: f64 = 0.2;

    fn cylinder(radius: f64, axis: [f64; 3]) -> Curved {
        let axis = unit(axis).expect("an axis");
        Curved::Cylinder(Cylinder {
            origin: [0.0; 3],
            axis,
            ref_dir: start_direction(axis),
            radius,
            concave: false,
        })
    }

    fn cone(degrees: f64, axis: [f64; 3]) -> Curved {
        let axis = unit(axis).expect("an axis");
        Curved::Cone(Cone {
            apex: [0.0; 3],
            axis,
            ref_dir: start_direction(axis),
            half_angle: degrees.to_radians(),
            base: 8.0,
            concave: false,
        })
    }

    /// An axis turned by `degrees` from `Z`, about the y axis.
    fn tilted(degrees: f64) -> [f64; 3] {
        let t = degrees.to_radians();
        [t.sin(), 0.0, t.cos()]
    }

    /// The point of `surface` at azimuth `angle` about the z axis and height `z`.
    fn at(surface: &Curved, angle: f64, z: f64) -> [f64; 3] {
        let rho = match surface {
            Curved::Cylinder(c) => c.radius,
            Curved::Cone(c) => z * c.half_angle.tan(),
            _ => panic!("a cylinder or a cone"),
        };
        let p = [rho * angle.cos(), rho * angle.sin(), z];
        let (gradient, d) = surface.gradient_and_distance(p).expect("a normal");
        std::array::from_fn(|i| p[i] - d * gradient[i])
    }

    /// A strip of faces side by side round the z axis, each of them `SPAN` wide and between the heights `heights`:
    /// face `i` lies on `surfaces[owner[i]]`, its corners (where two faces meet, in the middle of their two surfaces) are
    /// the points of the vertex columns, its edges are straight, and the file declares `deviation`. The mesh has two
    /// triangles for each face.
    fn strip(
        surfaces: &[Curved],
        owner: &[usize],
        heights: (f64, f64),
        deviation: f64,
    ) -> (Brep, Mesh) {
        let n = owner.len();
        let corner = |j: usize, z: f64| -> [f64; 3] {
            let on = |face: usize| at(&surfaces[owner[face]], j as f64 * SPAN, z);
            match (j.checked_sub(1), j < n) {
                (Some(left), true) => {
                    let (a, b) = (on(left), on(j));
                    std::array::from_fn(|i| (a[i] + b[i]) / 2.0)
                }
                (Some(left), false) => on(left),
                (None, _) => on(0),
            }
        };
        let points: Vec<[f64; 3]> = (0..=n)
            .flat_map(|j| [heights.0, heights.1].map(|z| corner(j, z)))
            .collect();
        // the edges: the line up every column of corners, then the bottom and the top of every face
        let mut edges: Vec<[u32; 2]> = (0..=n as u32).map(|j| [2 * j, 2 * j + 1]).collect();
        edges.extend((0..n as u32).map(|i| [2 * i, 2 * i + 2]));
        edges.extend((0..n as u32).map(|i| [2 * i + 1, 2 * i + 3]));
        let (mut loops, mut oriented, mut faces) = (Vec::new(), Vec::new(), Vec::new());
        for (i, &piece) in owner.iter().enumerate().take(n) {
            let use_of = |edge: usize, forward: bool| Oriented {
                edge: edge as u32,
                forward,
            };
            loops.push(Loop {
                first: oriented.len() as u32,
                len: 4,
            });
            oriented.extend([
                use_of(n + 1 + i, true),
                use_of(i + 1, true),
                use_of(2 * n + 1 + i, false),
                use_of(i, false),
            ]);
            faces.push(Face {
                normal: [0.0; 3],
                offset: 0.0,
                origin: 2 * i as u32,
                shell: 0,
                first_loop: i as u32,
                loop_count: 1,
                merged: true,
                surface: Surface::Curved(piece as u32),
                same_sense: true,
            });
        }
        let triangles: Vec<[u32; 3]> = (0..n as u32)
            .flat_map(|i| [[2 * i, 2 * i + 2, 2 * i + 3], [2 * i, 2 * i + 3, 2 * i + 1]])
            .collect();
        // (two vertices that no triangle uses, far from the strip, so that the box of the mesh is not the strip itself: see
        // `tight`)
        let mesh = Mesh {
            vertices: (points.iter().map(|p| p.map(|x| x as f32)))
                .chain([[-100.0; 3], [100.0; 3]])
                .collect(),
            triangles,
            ..Mesh::default()
        };
        let kind = |k: Kind| owner.iter().filter(|&&s| surfaces[s].kind() == k).count();
        let brep = Brep {
            moved: vec![true; points.len()],
            node_of: (0..points.len() as u32).collect(),
            vertex_distance: vec![0.0; points.len() + 2],
            points,
            curves: vec![Curve::Line; edges.len()],
            edges,
            curved: surfaces.to_vec(),
            nurbs: Vec::new(),
            faces,
            loops,
            oriented,
            shells: 1,
            roles: vec![Role::Solid],
            planar_faces: 0,
            cylindrical_faces: kind(Kind::Cylinder),
            conical_faces: kind(Kind::Cone),
            toroidal_faces: 0,
            spherical_faces: 0,
            extruded_faces: 0,
            nurbs_faces: 0,
            splines: Vec::new(),
            deviation,
            exact_deviation: deviation,
            max_distance: 1e-2,
            mean_distance: 1e-3,
            fitted: false,
            extended: false,
            triangle_face: (0..n as u32).flat_map(|i| [i, i]).collect(),
            tolerance: 1e-3,
            units_saved: 0,
        };
        (brep, mesh)
    }

    /// A flat face along the first column of corners of the strip, with the normal that the first face has there.
    fn with_wall(brep: &mut Brep) {
        let normal = brep.curved[0].gradient(brep.points[0]).expect("a normal");
        brep.loops.push(Loop {
            first: brep.oriented.len() as u32,
            len: 1,
        });
        brep.oriented.push(Oriented {
            edge: 0,
            forward: true,
        });
        brep.faces.push(Face {
            normal,
            offset: dot(normal, brep.points[0]),
            origin: 0,
            shell: 0,
            first_loop: brep.loops.len() as u32 - 1,
            loop_count: 1,
            merged: true,
            surface: Surface::Plane,
            same_sense: true,
        });
        brep.planar_faces += 1;
    }

    /// The surface that face `f` lies on.
    fn surface_of(brep: &Brep, f: usize) -> &Curved {
        let Surface::Curved(k) = brep.faces[f].surface else {
            panic!("a curved face")
        };
        &brep.curved[k as usize]
    }

    /// The strip of `strip` with the box of the mesh closed round it: its farthest vertices are where the box ends.
    fn tight(brep: &mut Brep, mesh: &mut Mesh) {
        mesh.vertices.truncate(brep.points.len());
        brep.vertex_distance.truncate(brep.points.len());
    }

    /// That `brep` is left alone by `unify_pieces`.
    fn assert_left_alone(brep: &mut Brep, mesh: &Mesh) {
        let before = format!("{brep:?}");
        assert_eq!(brep.unify_pieces(mesh), 0);
        assert_eq!(format!("{brep:?}"), before);
    }

    #[test]
    fn two_pieces_of_a_cylinder_three_microns_apart_become_one_surface() {
        let surfaces = [cylinder(5.0, Z), cylinder(5.003, Z)];
        let (mut brep, mesh) = strip(&surfaces, &[0, 1], (0.0, 0.1), 2e-3);
        let (points, edges, faces) = (brep.points.clone(), brep.edges.clone(), brep.faces.len());
        let declared_before = declared(&brep);
        assert_eq!(brep.unify_pieces(&mesh), 1);
        assert_eq!(brep.faces[0].surface, brep.faces[1].surface);
        let Curved::Cylinder(mean) = surface_of(&brep, 0) else {
            panic!("a cylinder")
        };
        assert!((mean.radius - 5.0015).abs() < 1e-6, "{}", mean.radius);
        assert!(norm(sub(mean.axis, Z)) < 1e-9);
        // nothing else moves, and the file declares what it did
        assert_eq!(
            (brep.points.clone(), brep.edges.clone(), brep.faces.len()),
            (points, edges, faces)
        );
        assert_eq!(declared(&brep), declared_before);
        assert_eq!((brep.cylindrical_faces, brep.conical_faces), (2, 0));
    }

    #[test]
    fn the_file_has_one_cylindrical_surface_for_the_pieces_that_were_joined() {
        let surfaces = [cylinder(5.0, Z), cylinder(5.003, Z)];
        let (mut brep, mesh) = strip(&surfaces, &[0, 1], (0.0, 0.1), 2e-3);
        let surfaces_in_file = |brep: &Brep| {
            let options = StepOptions {
                created: Some(0),
                ..StepOptions::default()
            };
            let mut out = Vec::new();
            write_brep(brep, &options, &mut out).expect("a file");
            let text = String::from_utf8(out).expect("text");
            text.matches("=CYLINDRICAL_SURFACE(").count()
        };
        assert_eq!(surfaces_in_file(&brep), 2);
        assert_eq!(brep.unify_pieces(&mesh), 1);
        assert_eq!(surfaces_in_file(&brep), 1);
    }

    #[test]
    fn what_the_file_declares_grows_to_the_distance_of_the_corners_from_the_new_surface_and_by_a_twentieth_at_most()
     {
        // (the corners are 1.5 microns from the mean of the two surfaces, the file declares 1.45)
        let surfaces = [cylinder(5.0, Z), cylinder(5.003, Z)];
        let (mut brep, mesh) = strip(&surfaces, &[0, 1], (0.0, 0.1), 1.45e-3);
        assert_eq!(brep.unify_pieces(&mesh), 1);
        assert!((brep.deviation - 1.5e-3).abs() < 1e-6, "{}", brep.deviation);
        assert!((brep.exact_deviation - 1.5e-3).abs() < 1e-6);
        assert!(declared(&brep) <= SLACK * 1.45e-3);
        // and the vertices that the mean leaves farther from the mesh are what the file says they are
        assert!((brep.vertex_distance[0] - 1.5e-3).abs() < 1e-6);
        assert!(brep.max_distance >= 1e-2);
        // a file that declares less than the corners are off gives them up
        let (mut brep, mesh) = strip(&surfaces, &[0, 1], (0.0, 0.1), 1.4e-3);
        assert_left_alone(&mut brep, &mesh);
    }

    #[test]
    fn three_cones_a_hair_apart_become_one_cone_with_the_mean_half_angle() {
        let degrees = [30.0, 30.01, 29.995];
        let surfaces = degrees.map(|d| cone(d, Z));
        let (mut brep, mesh) = strip(&surfaces, &[0, 1, 2], (8.0, 8.1), 2e-3);
        assert_eq!(brep.unify_pieces(&mesh), 1);
        let Curved::Cone(mean) = surface_of(&brep, 0) else {
            panic!("a cone")
        };
        assert!((0..3).all(|f| brep.faces[f].surface == brep.faces[0].surface));
        let wanted = (degrees.iter().sum::<f64>() / 3.0).to_radians();
        assert!(
            (mean.half_angle - wanted).abs() < 1e-6,
            "{}",
            mean.half_angle
        );
        assert!(norm(sub(mean.axis, Z)) < 1e-9);
        assert!(mean.base > 0.0 && norm(mean.apex) < 1e-6, "{:?}", mean.apex);
    }

    #[test]
    fn a_second_pass_changes_nothing() {
        let surfaces = [cylinder(5.0, Z), cylinder(5.003, Z), cylinder(5.001, Z)];
        let (mut brep, mesh) = strip(&surfaces, &[0, 1, 2], (0.0, 0.1), 3e-3);
        assert_eq!(brep.unify_pieces(&mesh), 1);
        assert_left_alone(&mut brep, &mesh);
    }

    #[test]
    fn pieces_that_are_not_close_to_one_surface_stay_apart() {
        // ten times what the file declares four times over
        let (mut brep, mesh) = strip(
            &[cylinder(5.0, Z), cylinder(5.08, Z)],
            &[0, 1],
            (0.0, 0.1),
            2e-3,
        );
        assert_left_alone(&mut brep, &mesh);
        // close enough to pair, but their mean is more than the file declares from both
        let (mut brep, mesh) = strip(
            &[cylinder(5.0, Z), cylinder(5.012, Z)],
            &[0, 1],
            (0.0, 0.1),
            2e-3,
        );
        assert_left_alone(&mut brep, &mesh);
    }

    #[test]
    fn a_piece_that_the_mean_takes_too_far_is_left_out_and_the_others_are_joined() {
        // the last is nine microns off the one before it: paired with it, but past what the file declares of the mean
        let radii = [5.0, 5.001, 5.0, 5.009];
        let surfaces = radii.map(|r| cylinder(r, Z));
        let (mut brep, mesh) = strip(&surfaces, &[0, 1, 2, 3], (0.0, 0.1), 5e-3);
        assert_eq!(brep.unify_pieces(&mesh), 1);
        assert!((0..3).all(|f| brep.faces[f].surface == brep.faces[0].surface));
        assert_eq!(brep.faces[3].surface, Surface::Curved(3));
        let Curved::Cylinder(mean) = surface_of(&brep, 0) else {
            panic!("a cylinder")
        };
        assert!((mean.radius - (5.0 + 5.001 + 5.0) / 3.0).abs() < 1e-6);
    }

    #[test]
    fn a_group_whose_vertices_end_beyond_the_rise_that_the_file_may_take_is_left_alone() {
        // the end vertices of the mesh end 15 microns from the mean of the two surfaces, give or take a few nanometres
        let surfaces = [cylinder(5.0, Z), cylinder(5.03, Z)];
        let (mut brep, mesh) = strip(&surfaces, &[0, 1], (0.0, 0.1), 20e-3);
        let rise = RISE_SHARE * UNCERTAINTY_MARGIN * declared(&brep);
        // under that rise over the largest distance of the file it is joined, and the largest distance becomes what the
        // vertices come to
        let mut under = brep.clone();
        under.max_distance = 15e-3 - rise / 2.0;
        assert_eq!(under.unify_pieces(&mesh), 1);
        assert!(
            (under.max_distance - 15e-3).abs() < 1e-4,
            "{}",
            under.max_distance
        );
        // over it, nothing changes
        brep.max_distance = 15e-3 - 1.5 * rise;
        assert_left_alone(&mut brep, &mesh);
    }

    #[test]
    fn a_group_that_takes_a_vertex_out_of_the_box_of_the_mesh_is_left_alone() {
        let surfaces = [cylinder(5.0, Z), cylinder(5.003, Z)];
        let (brep, mesh) = strip(&surfaces, &[0, 1], (0.0, 0.1), 2e-3);
        // with room round the strip the two pieces are one surface
        assert_eq!(brep.clone().unify_pieces(&mesh), 1);
        // with the box of the mesh closed round it, the vertex at the end of the first face (x = 5, as far as the mesh goes)
        // ends 1.5 microns beyond it on the mean, where it ends on the surface it has now, and the numbers of the mesh
        // account for about one micron
        let (mut brep, mut mesh) = (brep, mesh);
        tight(&mut brep, &mut mesh);
        assert_left_alone(&mut brep, &mesh);
    }

    #[test]
    fn what_the_facets_round_a_vertex_allow_is_a_sag_and_a_half_out_of_the_box() {
        let surfaces = [cylinder(5.0, Z), cylinder(5.003, Z)];
        let (mut brep, mut mesh) = strip(&surfaces, &[0, 1], (0.0, 0.1), 2e-3);
        tight(&mut brep, &mut mesh);
        let declared = declared(&brep);
        let groups_with = |sag: f64| {
            let pieces = Pieces::new(&brep, &mesh, declared).expect("two pieces");
            pieces
                .sags
                .set(vec![sag; mesh.triangles.len()])
                .expect("not set before");
            pieces.plan().map_or(0, |plan| plan.groups.len())
        };
        // (1.5 microns out: it takes a sag of a micron to make room for it)
        assert_eq!(groups_with(0.9e-3), 0);
        assert_eq!(groups_with(1.1e-3), 1);
    }

    #[test]
    fn a_vertex_that_its_own_surface_takes_as_far_out_of_the_box_does_not_stop_a_group() {
        // the box of the mesh ends at the first vertex, and the surface of its face is 4 microns beyond it: the mean of the
        // two surfaces (3 microns beyond it) takes it less far out than that
        let surfaces = [cylinder(5.0, Z), cylinder(5.003, Z)];
        let (mut brep, mut mesh) = strip(&surfaces, &[0, 1], (0.0, 0.1), 5e-3);
        tight(&mut brep, &mut mesh);
        brep.curved = vec![cylinder(5.004, Z), cylinder(5.002, Z)];
        assert_eq!(brep.unify_pieces(&mesh), 1);
    }

    #[test]
    fn the_noise_of_the_box_is_two_units_in_the_last_place_where_the_largest_coordinate_of_the_file_lies()
     {
        // (a box from 100 to 130 mm: the units in the last place of an `f32` there are 1.5e-5)
        let noise = box_noise([100.0; 3], [130.0, 124.0, 118.0], [0.0; 3]);
        assert!((noise - 3.0517578125e-5).abs() < 1e-15, "{noise}");
        // and where the file puts a mesh that was read about a centre, 600 mm away: the units there are 6.1e-5
        let far = box_noise([-5.0; 3], [5.0; 3], [600.0, 0.0, 0.0]);
        assert!((far - 2.0 * 2.0f64.powi(-14)).abs() < 1e-15, "{far}");
    }

    #[test]
    fn pieces_that_meet_at_ten_degrees_stay_apart() {
        let (mut brep, mesh) = strip(
            &[cylinder(5.0, Z), cylinder(5.0, tilted(10.0))],
            &[0, 1],
            (0.0, 0.01),
            2e-3,
        );
        assert_left_alone(&mut brep, &mesh);
    }

    #[test]
    fn the_faces_of_a_piece_that_two_faces_share_count_as_one_piece() {
        // faces 0 and 1 lie on one surface, which weighs twice what face 2's does
        let surfaces = [cylinder(5.0, Z), cylinder(5.003, Z)];
        let (mut brep, mesh) = strip(&surfaces, &[0, 0, 1], (0.0, 0.1), 3e-3);
        assert_eq!(brep.unify_pieces(&mesh), 1);
        assert!((0..3).all(|f| brep.faces[f].surface == brep.faces[0].surface));
        let Curved::Cylinder(mean) = surface_of(&brep, 2) else {
            panic!("a cylinder")
        };
        assert!((mean.radius - 5.001).abs() < 1e-6, "{}", mean.radius);
    }

    #[test]
    fn a_group_that_bends_a_joint_with_a_face_outside_it_is_left_alone() {
        // the second piece leans a degree and a half off the first: the mean leans three quarters of a degree, which the
        // flat face that is tangent to the first one along its edge would feel
        let surfaces = [cylinder(5.0, Z), cylinder(5.0, tilted(1.5))];
        let (mut brep, mesh) = strip(&surfaces, &[0, 1], (0.0, 0.1), 4e-3);
        let mut free = brep.clone();
        assert_eq!(free.unify_pieces(&mesh), 1, "alone they are one surface");
        with_wall(&mut brep);
        assert_left_alone(&mut brep, &mesh);
    }

    #[test]
    fn a_wall_that_stays_tangent_does_not_stop_a_group() {
        let surfaces = [cylinder(5.0, Z), cylinder(5.003, Z)];
        let (mut brep, mesh) = strip(&surfaces, &[0, 1], (0.0, 0.1), 2e-3);
        with_wall(&mut brep);
        assert_eq!(brep.unify_pieces(&mesh), 1);
    }

    #[test]
    fn tori_spheres_and_faces_with_a_seam_are_left_alone() {
        let surfaces = [cylinder(5.0, Z), cylinder(5.003, Z)];
        let strip_of = || strip(&surfaces, &[0, 1], (0.0, 0.1), 2e-3);
        let (brep, mesh) = strip_of();
        assert_eq!(brep.clone().unify_pieces(&mesh), 1);
        let (ring, ball) = (
            Curved::Torus(Torus {
                centre: [0.0; 3],
                axis: Z,
                ref_dir: [1.0, 0.0, 0.0],
                major: 5.0,
                minor: 1.0,
                concave: false,
            }),
            Curved::Sphere(Sphere {
                centre: [0.0; 3],
                axis: Z,
                ref_dir: [1.0, 0.0, 0.0],
                radius: 5.0,
                concave: false,
            }),
        );
        let (mut brep, mesh) = strip_of();
        brep.curved = vec![ring.clone(), ring];
        assert_left_alone(&mut brep, &mesh);
        brep.curved = vec![ball.clone(), ball];
        assert_left_alone(&mut brep, &mesh);
        // a face that goes along one edge twice is one with a seam
        let (mut brep, mesh) = strip_of();
        brep.oriented.insert(
            4,
            Oriented {
                edge: 0,
                forward: true,
            },
        );
        brep.loops[0].len = 5;
        brep.loops[1].first = 5;
        assert_left_alone(&mut brep, &mesh);
    }

    #[test]
    fn faces_turned_different_ways_and_files_with_free_form_faces_are_left_alone() {
        let surfaces = [cylinder(5.0, Z), cylinder(5.003, Z)];
        let (mut brep, mesh) = strip(&surfaces, &[0, 1], (0.0, 0.1), 2e-3);
        brep.faces[1].same_sense = false;
        assert_left_alone(&mut brep, &mesh);
        let (mut brep, mesh) = strip(&surfaces, &[0, 1], (0.0, 0.1), 2e-3);
        brep.curved[1].set_concave(true);
        assert_left_alone(&mut brep, &mesh);
        let (mut brep, mesh) = strip(&surfaces, &[0, 1], (0.0, 0.1), 2e-3);
        brep.nurbs_faces = 1;
        assert_left_alone(&mut brep, &mesh);
        // and a file that declares no more than the floor, which no two pieces are one surface by
        let (mut brep, mesh) = strip(&surfaces, &[0, 1], (0.0, 0.1), 1e-9);
        assert_left_alone(&mut brep, &mesh);
    }

    #[test]
    fn a_cone_whose_axis_runs_the_other_way_has_no_mean_with_the_others() {
        let surfaces = [cone(30.0, Z), cone(30.0, [0.0, 0.0, -1.0])];
        let (brep, mesh) = strip(&surfaces, &[0, 1], (8.0, 8.1), 2e-3);
        let pieces = Pieces::new(&brep, &mesh, 2e-3).expect("two pieces");
        assert!(pieces.mean_surface(&[0, 1]).is_none());
        // and of cylinders the axis is turned the way the largest piece has it (whichever that is)
        let surfaces = [cylinder(5.0, Z), cylinder(5.002, [0.0, 0.0, -1.0])];
        let (brep, mesh) = strip(&surfaces, &[0, 1], (0.0, 0.1), 2e-3);
        let pieces = Pieces::new(&brep, &mesh, 2e-3).expect("two pieces");
        let Some(Curved::Cylinder(mean)) = pieces.mean_surface(&[0, 1]) else {
            panic!("a cylinder")
        };
        assert!(norm(cross(mean.axis, Z)) < 1e-9, "the axis stays along z");
        assert!((mean.radius - 5.001).abs() < 1e-6);
    }
}
