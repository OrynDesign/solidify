// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Planar regions: neighbouring triangles that lie in one plane, found so they
//! can be written as one CAD face instead of many.
//!
//! A region grows over triangle adjacency from its largest triangle: a neighbour
//! joins when its three corners are within a tolerance of the plane fitted to the
//! region so far. The tolerance follows the precision of the `f32` coordinates,
//! because a flat face of a mesh exported from CAD is flat to floating-point
//! noise and nothing coarser should be called flat: a vertex is off its plane by
//! at most about `1e-7` times the largest coordinate, and the tolerance is four
//! units in the last place of that coordinate. Wider would swallow the first
//! facets of a fillet and move the model by more than the noise of its numbers.
//! The plane is refitted as the region grows (least squares over the area of
//! its triangles) and once more at the end, when every corner is checked again.
//!
//! A small triangle (a sliver of the neighbouring surface that lies along the edge of the
//! region) is held to a stricter distance than the tolerance, and that one follows the noise
//! of the numbers ([`precision::noise_bound`]) and not the tolerance: see [`SLIVER_NOISE`].
//!
//! The plane keeps the values the design most likely had: a coordinate that is
//! the `f32` rounding of a round decimal (`25.4`) is written back as that decimal.

use crate::Mesh;
use crate::curved::Curved;
use crate::precision::{self, RESOLUTION_MARGIN};
use crate::step::format::snap;
use crate::topology::Topology;
use crate::validate::{cross, dot, norm, sub};

/// Marks a triangle that belongs to no planar region.
pub(crate) const FREE: u32 = u32::MAX;
/// A triangle that started a region nobody joined (internal to the growth).
const LONELY: u32 = u32::MAX - 1;

/// The tolerance is this many units in the last place of the largest coordinate
/// (the rounding of an `f32` coordinate is at most half of one)...
const ULPS: f64 = 4.0;
/// ...but never more than this fraction of the size of the model (a part far
/// smaller than its distance from the origin has coordinates too coarse to
/// recognise any plane, and nothing is merged).
const MAX_FRACTION_OF_SIZE: f64 = 1e-3;
/// A triangle whose smallest height is above this many tolerances has a normal
/// that can be trusted.
const TRUSTED_HEIGHT: f64 = 64.0;
/// How many times a finished region is swept again with its final plane.
const SWEEPS: usize = 4;
/// A triangle whose area is below this fraction of its region's is a sliver as far as
/// the plane is concerned: it has hardly any say in where the plane lies.
const SLIVER_AREA: f64 = 0.05;
/// ...and it only stays in the region if its corners are within this fraction of the
/// tolerance of the plane. The corners of a face that is flat are off its plane by the
/// noise of the numbers, a fraction of the tolerance (4 units in the last place against
/// less than 1); the sliver of a fillet that runs off a face tangentially is off it by
/// the geometry, and with the tolerance growing with the distance of the model from the
/// origin it comes inside the full tolerance and takes the facet it touches with it: the
/// facet then has a corner on another surface and is no facet of a cylinder.
const SLIVER_DISTANCE: f64 = 0.5;
/// ...and no farther than this many times the noise of the numbers ([`Regions::noise`]), whatever
/// the tolerance. Half of the tolerance follows how far from the origin the part sits, because
/// the tolerance does, while the sliver of the next surface is off the plane by the geometry: the
/// same few hundredths of a millimetre wherever the part is. It was rejected at the origin,
/// taken in between 90 and 240 mm and rejected again beyond, and a part of fillets and spheres
/// came to 29 faces or to 8,700 according to where it sat. What tells a flat corner from a
/// sliver is the noise: the corner of a flat face is off its plane by the rounding of its
/// numbers, at most one bound, and the fitted plane by as much again, so twice the bound keeps
/// every flat corner. The noise is that of the whole mesh and not of the triangle: a program that
/// turns and moves a mesh in `f32` leaves every vertex off by the rounding at the size of the largest
/// numbers, also those that end near the origin. Not more than two: the position battery collapses again (a sliver of
/// 4e-5 beside a facet at 200 mm is taken into it). What is left is that this noise steps by a factor of two where the
/// largest coordinate of an axis passes a power of two: a turn takes corpus-48 over such a step (3,787 faces, 1,468
/// turned), and with six bounds it is 722 in every copy: a noise estimated without the steps is not built.
const SLIVER_NOISE: f64 = 2.0;
/// The noise of the numbers of a text file written with few digits, as a fraction of the step
/// the digits were rounded to: a corner is off by half a step along each axis and by up to
/// `sqrt(3) / 2` of it along the normal of a plane.
const RESOLUTION_NOISE: f64 = 0.87;

/// A plane `normal · x = offset` with a unit normal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Plane {
    pub normal: [f64; 3],
    pub offset: f64,
}

impl Plane {
    /// Signed distance of `point` from the plane.
    pub(crate) fn distance(&self, point: [f64; 3]) -> f64 {
        dot(self.normal, point) - self.offset
    }
}

/// The regions of a mesh: planar ones, and the curved surfaces (cylinders, cones,
/// tori, spheres) made of several of them.
///
/// Region numbers `0..planes.len()` are planar and the curved surfaces follow, so
/// a region that is curved has a number from `planes.len()` on.
#[derive(Debug, Clone)]
pub(crate) struct Regions {
    /// Region of every triangle, or [`FREE`].
    pub region_of: Vec<u32>,
    /// Plane of every planar region (a region keeps its number when demoted).
    pub planes: Vec<Plane>,
    /// Curved surfaces, found among the planar regions.
    pub curved: Vec<Curved>,
    /// For a triangle in a curved surface, the planar region (or [`FREE`]) it
    /// belonged to before; empty when there are none.
    pub original: Vec<u32>,
    /// A curved face may end against anything (a flat face that cuts it, loose triangles, a
    /// surface about another axis) along a chain of straight chords when no exact edge is
    /// known (see `chords.rs`); the file declares how far the chords are from the surfaces.
    pub chords: bool,
    /// Look for the surfaces that no circle leads to by fitting (`fit.rs`); it needs `chords`, which
    /// its faces end along.
    pub fit: bool,
    /// The most that anything of these regions may be off the surfaces beside it (a corner, a circle,
    /// a chord) before its face goes back to triangles: what the result of the search without fitting
    /// declares, so that fitting adds faces and not uncertainty (see `Solid::brep`). Unbounded for that
    /// search itself.
    pub budget: f64,
    /// The same for the distance of a vertex of the mesh from the result (the `Deviation:` of the
    /// command line).
    pub reach: f64,
    /// The most that the curved faces of these regions may add to the volume of the part, or take from
    /// it, beyond the facets they were found on, in cubic units (see `Brep::chord_volumes`): the faces
    /// that add the most go back to triangles until they are under it. Unbounded for the search without
    /// fitting.
    pub chord_budget: f64,
    /// How far from its surface a corner of a region may lie when it is inside the surface: the
    /// tolerance of the interior, which every corner of a surface that is judged without being
    /// told where it is has to meet.
    pub tolerance: f64,
    /// How far from a surface a corner may lie when it is on the edge it shares with another surface or
    /// on the curve where two of them cross ([`precision::boundary_limit`]): wider than `tolerance`,
    /// and the same wherever the part sits. It is read where a corner on a boundary is judged: the
    /// march over the units of a cone, a torus or a sphere (`bands::march_pass`), and `brep` for the
    /// corners and the chords of the faces that end against anything.
    pub boundary_tolerance: f64,
    /// The base of the cap of a chord ([`precision::chord_base`]): the boundary limit, or the share of the size of
    /// the part that a corner on an edge may be off its surface if that is more, whatever the position of the part.
    pub chord_base: f64,
    /// Whether `brep` caps the chords of the faces it builds by [`chord_base`](Regions::chord_base) or by the
    /// boundary limit alone, as it did: `brep::build` makes a second build with it off when the wide cap leaves a
    /// curved face too thin for the uncertainty that the file would declare ([`chords::THIN_DEVIATIONS`]), and keeps
    /// the build with fewer faces unless that declares more than a share of the size of the part.
    pub wide_chords: bool,
    /// The least that the cap of a chord is, in a build without the wide cap: what the file declares anyway (`brep::settle`
    /// makes a second narrow build with it). Zero for the first.
    pub chord_floor: f64,
    /// The `chord_floor` that a second narrow build of an earlier build of these faces (a clone of this one: they share it)
    /// was kept with, as the bits of an `f64`, zero while there is none: the builds that follow begin with it instead of
    /// making the first narrow build to find it.
    pub floor_found: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Whether a chord beyond its cap takes back the units beside it (a flat region or a loose triangle: see
    /// [`Regions::demote_units`]) and the face keeps the rest, or takes back the whole face, as it did: `brep::build_with`
    /// judges the first against the second.
    pub chord_units: bool,
    /// Whether `brep::place_on` may put a corner that the data cannot tell from one on a line or a ring of contact onto it
    /// from across the band of the double root (`contact::across_the_band`, `contact::on_contact_ring`), and `brep` takes the
    /// corners of a chain in the band of a ring where two surfaces touch for the circle that they touch along
    /// (`contact::tangent_ring`): `brep::made_exact` builds again without it where the corners that moved to follow it raise
    /// what the file declares.
    pub bands: bool,
    /// Whether the faces are counted as `--nurbs` writes them, a patch of loose triangles that share edges being one face
    /// (see [`crate::analyse_for_nurbs`]): `brep::settle` leaves out the builds that look for fewer faces there, whose
    /// count of faces (a face for every loose triangle) is not the one that matters.
    pub patch_faces: bool,
    /// Whether the search with fitting may be given more work where it was cut off ([`crate::fit::EXTENSION`]); not for the
    /// faces of `--nurbs`, nor in a search that is not judged against one without the extension (`Solid::brep_chords`).
    pub extend: bool,
    /// Whether it was, and found surfaces that the faces kept (set by the search, shared by the clones of these regions as
    /// `floor_found` is): the file that came of it is judged against the one without (`Solid::brep_chords`).
    pub extended: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// The faces that have given units back for a chord that was off (`brep::build_with` keeps it between its rounds), and
    /// the most that a chord of such a face may be off its surface from then on: what the file declares without the chords
    /// of those faces, so that keeping part of a face does not raise it: the lowest of what it was at each round that gave
    /// units back, since the faces that go back whole in between take their chords out of it (`f64::INFINITY` until then).
    pub held: Vec<bool>,
    pub held_to: f64,
    /// The curved faces (regions, lowest first) that took free units in at a corner limit wider than the boundary one
    /// (`shapes::absorb_free_units`: the facets that a fitted face leaves loose beside it), and how far a corner of
    /// such a face may lie off it: `brep::attempt` judges its corners by that limit, not the boundary one.
    pub wide: Vec<u32>,
    pub wide_limit: f64,
    /// The triangles of those units: `solid::build_faces` builds the faces again without them (`demote_units`) and keeps
    /// the file that has fewer faces, as the faces of the search with fitting are judged against those of the search
    /// without it.
    pub wide_units: Vec<u32>,
    /// How far from its surface a corner can lie only because of the rounding of its numbers
    /// (see [`noise`]): what tells noise from geometry, which the tolerance, a multiple of
    /// it, does not.
    pub noise: f64,
    /// Whether fitting may take a strip of tube along a short arc for a torus ([`crate::strip_tori`]), and the triangles of
    /// every such torus it found: `None` where it may not. `Solid::brep_all` builds the file again without them where one of
    /// them is no face of the result.
    pub thin_tori: Option<Strips>,
}

/// The triangles of the strips of tube that fitting took for tori (see [`Regions::thin_tori`]).
pub type Strips = std::sync::Arc<std::sync::Mutex<Vec<Vec<u32>>>>;

impl Regions {
    /// No region at all: every triangle stays a face of its own.
    pub(crate) fn none(triangles: usize) -> Self {
        Regions {
            region_of: vec![FREE; triangles],
            planes: Vec::new(),
            curved: Vec::new(),
            original: Vec::new(),
            chords: true,
            fit: false,
            budget: f64::INFINITY,
            reach: f64::INFINITY,
            chord_budget: f64::INFINITY,
            tolerance: 0.0,
            boundary_tolerance: 0.0,
            chord_base: 0.0,
            wide_chords: false,
            chord_floor: 0.0,
            floor_found: Default::default(),
            chord_units: false,
            bands: true,
            patch_faces: false,
            extend: false,
            extended: Default::default(),
            held: Vec::new(),
            held_to: f64::INFINITY,
            wide: Vec::new(),
            wide_limit: 0.0,
            wide_units: Vec::new(),
            noise: 0.0,
            thin_tori: None,
        }
    }

    /// Number of regions of every kind.
    pub(crate) fn count(&self) -> usize {
        self.planes.len() + self.curved.len()
    }

    /// Is this region a curved surface?
    pub(crate) fn is_curved(&self, region: u32) -> bool {
        region != FREE && region as usize >= self.planes.len()
    }

    /// The surface of region `region`.
    pub(crate) fn curved(&self, region: u32) -> &Curved {
        &self.curved[region as usize - self.planes.len()]
    }

    /// How many faces the regions come to: one per region (planar or curved) that has
    /// triangles and one for each triangle that is in none.
    pub(crate) fn faces(&self) -> usize {
        let mut used = vec![false; self.planes.len() + self.curved.len() + 1];
        let mut free = 0;
        for &r in &self.region_of {
            if r == FREE {
                free += 1;
            } else if (r as usize) < used.len() {
                used[r as usize] = true;
            }
        }
        free + used.iter().filter(|&&u| u).count()
    }

    /// Number of triangles that belong to a region.
    #[cfg(test)]
    pub(crate) fn merged_triangles(&self) -> usize {
        self.region_of.iter().filter(|&&r| r != FREE).count()
    }

    /// Gives up the marked regions: a planar region turns back into free
    /// triangles, a curved surface into the planar regions it was made of.
    /// Gives back the units of the curved faces that hold `triangles` (the flat region that a triangle was taken from,
    /// or the triangle alone if it was loose): the rest of each face stays, unless it is left with fewer triangles than
    /// a surface needs ([`crate::fit::MIN_TRIANGLES`]), when it goes back whole.
    pub(crate) fn demote_units(&mut self, triangles: &[u32]) {
        let planar = self.planes.len();
        let (mut back, mut touched) = (vec![false; planar], vec![false; self.count()]);
        for &t in triangles {
            let r = self.region_of[t as usize];
            if r == FREE || (r as usize) < planar {
                continue;
            }
            touched[r as usize] = true;
            match self.original[t as usize] {
                FREE => self.region_of[t as usize] = FREE,
                o => back[o as usize] = true,
            }
        }
        let mut left = vec![0usize; self.count()];
        for (t, region) in self.region_of.iter_mut().enumerate() {
            if *region != FREE && *region as usize >= planar {
                let o = self.original[t];
                if o != FREE && back[o as usize] {
                    *region = o;
                }
            }
            if *region != FREE {
                left[*region as usize] += 1;
            }
        }
        let gone: Vec<bool> = (0..self.count())
            .map(|r| touched[r] && left[r] < crate::fit::MIN_TRIANGLES)
            .collect();
        self.demote(&gone);
    }

    /// How many faces the curved faces that gave units back (`held`) have fewer than they would going back whole: each keeps
    /// its units as one face, so it saves all of them but one.
    pub(crate) fn units_saved(&self) -> usize {
        let planar = self.planes.len();
        let mut units: Vec<std::collections::HashSet<(bool, u32)>> =
            vec![Default::default(); self.count()];
        for (t, &r) in self.region_of.iter().enumerate() {
            if r != FREE
                && r as usize >= planar
                && self.held.get(r as usize).copied().unwrap_or(false)
            {
                // A loose triangle is a unit of its own, a flat region one for all its triangles.
                units[r as usize].insert(if self.original[t] == FREE {
                    (false, t as u32)
                } else {
                    (true, self.original[t])
                });
            }
        }
        units.iter().map(|u| u.len().saturating_sub(1)).sum()
    }

    pub(crate) fn demote(&mut self, bad: &[bool]) {
        let planar = self.planes.len();
        for (t, region) in self.region_of.iter_mut().enumerate() {
            if *region == FREE || !bad[*region as usize] {
                continue;
            }
            *region = if *region as usize >= planar {
                self.original[t]
            } else {
                FREE
            };
        }
    }
}

/// How far from a plane a corner may lie in this mesh when its numbers are `f32`
/// numbers that were never rounded further.
pub(crate) fn tolerance(mesh: &Mesh) -> f64 {
    if mesh.vertices.is_empty() {
        return 0.0;
    }
    let largest = precision::largest_coordinate(&mesh.vertices);
    let size = precision::diameter(&mesh.vertices);
    (ULPS * f64::from(f32::EPSILON) * largest).min(MAX_FRACTION_OF_SIZE * size)
}

/// The most a corner of this mesh can lie off its surface only because of the rounding of its
/// numbers: that of the `f32` numbers as they are stored ([`precision::noise_bound`]), or of
/// the digits of the text they were read from when that was coarser ([`Mesh::resolution`]).
pub(crate) fn noise(mesh: &Mesh) -> f64 {
    precision::noise_bound(&mesh.vertices).max(RESOLUTION_NOISE * mesh.resolution)
}

/// The result of the coarser tolerance of a mesh whose numbers were rounded is kept when
/// it comes to at most this share of the faces that the finer one comes to: a mesh whose
/// numbers are only round (a design on a grid) comes to the same faces at both.
pub(crate) const MIN_GAIN: f64 = 0.8;

/// The coarser tolerance for a mesh read from a text file whose numbers have fewer digits
/// than an `f32`, which are therefore not flat to the precision of an `f32` any more, or
/// `None` when the numbers are as good as the finer tolerance assumes. It is only worth
/// keeping when the faces that come out of it are clearly fewer (see [`MIN_GAIN`]).
pub(crate) fn rounded_tolerance(mesh: &Mesh) -> Option<f64> {
    let rounded = (RESOLUTION_MARGIN * mesh.resolution).min(MAX_FRACTION_OF_SIZE * size_of(mesh));
    (rounded > 1.5 * tolerance(mesh)).then_some(rounded)
}

/// Finds the planar regions of a closed mesh with the tolerance of its `f32` numbers.
#[cfg(test)]
pub(crate) fn grow(mesh: &Mesh, topology: &Topology) -> Regions {
    grow_at(mesh, topology, tolerance(mesh))
}

/// The size of the mesh ([`precision::diameter`]: the same turned or moved, and in any unit).
pub(crate) fn size_of(mesh: &Mesh) -> f64 {
    precision::diameter(&mesh.vertices)
}

/// The planar regions of a mesh with a given tolerance.
pub(crate) fn grow_at(mesh: &Mesh, topology: &Topology, tolerance: f64) -> Regions {
    let count = mesh.triangles.len();
    let size = if tolerance > 0.0 { size_of(mesh) } else { 0.0 };
    let boundary = if tolerance > 0.0 {
        precision::boundary_limit(tolerance, size, mesh.resolution)
    } else {
        0.0
    };
    let mut regions = Regions {
        region_of: vec![FREE; count],
        planes: Vec::new(),
        curved: Vec::new(),
        original: Vec::new(),
        chords: true,
        fit: crate::fit::BY_DEFAULT,
        budget: f64::INFINITY,
        reach: f64::INFINITY,
        chord_budget: f64::INFINITY,
        tolerance,
        boundary_tolerance: boundary,
        chord_base: if tolerance > 0.0 {
            precision::chord_base(boundary, size)
        } else {
            0.0
        },
        wide_chords: true,
        chord_floor: 0.0,
        floor_found: Default::default(),
        chord_units: true,
        bands: true,
        patch_faces: false,
        extend: false,
        extended: Default::default(),
        held: Vec::new(),
        held_to: f64::INFINITY,
        wide: Vec::new(),
        wide_limit: 0.0,
        wide_units: Vec::new(),
        noise: noise(mesh),
        thin_tori: None,
    };
    if count == 0 || tolerance <= 0.0 {
        return regions;
    }
    // How far a small triangle may be from the plane of its region (see `SLIVER_NOISE`).
    let sliver_limit = (SLIVER_DISTANCE * tolerance).min(SLIVER_NOISE * regions.noise);

    let positions: Vec<[f64; 3]> = mesh.vertices.iter().map(|v| v.map(f64::from)).collect();
    let corners = |t: usize| mesh.triangles[t].map(|i| positions[i as usize]);

    // Seeds: the largest triangles first, whose normals are the most reliable.
    let areas: Vec<f64> = (0..count)
        .map(|t| {
            let [a, b, c] = corners(t);
            norm(cross(sub(b, a), sub(c, a)))
        })
        .collect();
    let mut order: Vec<u32> = (0..count as u32).collect();
    order.sort_unstable_by(|&a, &b| areas[b as usize].total_cmp(&areas[a as usize]));

    let neighbour = |t: u32, side: usize| {
        let [x, y] = topology.edge_triangles[topology.sides[t as usize][side].0 as usize];
        if x == t { y } else { x }
    };

    let state = &mut regions.region_of;
    let mut members: Vec<u32> = Vec::new();
    let mut stack: Vec<u32> = Vec::new();
    for &seed in &order {
        if state[seed as usize] != FREE {
            continue;
        }
        let id = regions.planes.len() as u32;
        let [a, b, c] = corners(seed as usize);
        let origin = a;
        let mut normal = cross(sub(b, a), sub(c, a));
        let length = norm(normal);
        if length <= 0.0 {
            state[seed as usize] = LONELY;
            continue;
        }
        normal = normal.map(|x| x / length);
        let mut plane = Plane {
            normal,
            offset: dot(normal, a),
        };
        let reference = normal;
        let mut moments = Moments::default();
        moments.add(origin, corners(seed as usize), length / 2.0);

        members.clear();
        members.push(seed);
        state[seed as usize] = id;
        stack.clear();
        stack.push(seed);
        let mut refit_at = 2usize;
        // How many members the moments held when the plane was last fitted to them (none: it is the plane of the seed).
        let mut fitted_with = 0usize;

        for sweep in 0..SWEEPS {
            let mut joined = false;
            while let Some(t) = stack.pop() {
                for side in 0..3 {
                    let n = neighbour(t, side);
                    let current = state[n as usize];
                    if current != FREE && current != LONELY {
                        continue;
                    }
                    if !fits(&corners(n as usize), &plane, tolerance) {
                        continue;
                    }
                    state[n as usize] = id;
                    members.push(n);
                    let [pa, pb, pc] = corners(n as usize);
                    moments.add(
                        origin,
                        [pa, pb, pc],
                        norm(cross(sub(pb, pa), sub(pc, pa))) / 2.0,
                    );
                    stack.push(n);
                    joined = true;
                    if members.len() >= refit_at {
                        plane = moments.fit(origin, reference);
                        fitted_with = members.len();
                        refit_at = members.len() + 1 + members.len() / 4;
                    }
                }
            }
            // A seed that nothing joined is no region whatever its plane is: it is fitted no more.
            if members.len() < 2 {
                break;
            }
            // Sweep again with the final plane: triangles turned down while the
            // plane was still rough may fit now. The moments that the plane was last fitted to are these ones when no
            // triangle has joined since, and the same moments give the same plane.
            if fitted_with != members.len() {
                plane = moments.fit(origin, reference);
                fitted_with = members.len();
            }
            if sweep + 1 == SWEEPS || (sweep > 0 && !joined) {
                break;
            }
            stack.extend(members.iter().copied());
        }

        // The final plane must hold for every corner: release what does not fit. A small
        // triangle is held to a stricter distance (see `SLIVER_AREA`).
        let region_area: f64 = members.iter().map(|&t| areas[t as usize]).sum();
        let mut kept = 0usize;
        for i in 0..members.len() {
            let t = members[i];
            let [pa, pb, pc] = corners(t as usize);
            let worst = [pa, pb, pc]
                .iter()
                .map(|&p| plane.distance(p).abs())
                .fold(0.0, f64::max);
            let small = areas[t as usize] < SLIVER_AREA * region_area;
            let close = worst <= tolerance && !(small && worst > sliver_limit);
            if close {
                members[kept] = t;
                kept += 1;
            } else {
                state[t as usize] = LONELY;
            }
        }
        members.truncate(kept);
        if members.len() < 2 {
            for &t in &members {
                state[t as usize] = LONELY;
            }
            continue;
        }
        regions.planes.push(plane);
    }
    for r in &mut regions.region_of {
        if *r == LONELY {
            *r = FREE;
        }
    }
    regions
}

/// Does a triangle with these corners belong to the plane?
fn fits(corners: &[[f64; 3]; 3], plane: &Plane, tolerance: f64) -> bool {
    if corners.iter().any(|&p| plane.distance(p).abs() > tolerance) {
        return false;
    }
    // A triangle folded back on the region (a fin) is not part of it. Only a
    // triangle with a trustworthy normal is judged by it: the normal of a thin
    // sliver is mostly noise.
    let [a, b, c] = *corners;
    let normal = cross(sub(b, a), sub(c, a));
    let doubled_area = norm(normal);
    let longest = norm(sub(b, a)).max(norm(sub(c, b))).max(norm(sub(a, c)));
    if longest > 0.0 && doubled_area / longest > TRUSTED_HEIGHT * tolerance {
        return dot(normal, plane.normal) > 0.0;
    }
    true
}

/// Area-weighted moments of the triangles of a region, relative to `origin`.
#[derive(Default)]
struct Moments {
    weight: f64,
    first: [f64; 3],
    second: [[f64; 3]; 3],
}

impl Moments {
    fn add(&mut self, origin: [f64; 3], corners: [[f64; 3]; 3], area: f64) {
        let p = corners.map(|c| sub(c, origin));
        let sum = [
            p[0][0] + p[1][0] + p[2][0],
            p[0][1] + p[1][1] + p[2][1],
            p[0][2] + p[1][2] + p[2][2],
        ];
        self.weight += area;
        for i in 0..3 {
            self.first[i] += area * sum[i] / 3.0;
            for j in 0..3 {
                let sq = p[0][i] * p[0][j] + p[1][i] * p[1][j] + p[2][i] * p[2][j];
                self.second[i][j] += area / 12.0 * (sq + sum[i] * sum[j]);
            }
        }
    }

    /// The least-squares plane, its normal turned to agree with `reference`.
    fn fit(&self, origin: [f64; 3], reference: [f64; 3]) -> Plane {
        let mean = self.first.map(|x| x / self.weight);
        let mut covariance = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                covariance[i][j] = self.second[i][j] / self.weight - mean[i] * mean[j];
            }
        }
        let mut normal = smallest_eigenvector(covariance);
        if dot(normal, reference) < 0.0 {
            normal = normal.map(|x| -x);
        }
        let centre = [
            origin[0] + mean[0],
            origin[1] + mean[1],
            origin[2] + mean[2],
        ];
        round_plane(normal, centre)
    }
}

/// The plane through `centre` with this normal, with values that are the `f32`
/// rounding of round decimals written back as those decimals.
fn round_plane(normal: [f64; 3], centre: [f64; 3]) -> Plane {
    let mut normal = normal.map(snap_value);
    let length = norm(normal);
    normal = normal.map(|x| x / length);
    Plane {
        normal,
        offset: snap_value(dot(normal, centre)),
    }
}

/// `value` as the shortest decimal of the `f32` it is, when it is one (up to
/// rounding in the last place of a `f64`); otherwise unchanged. Tiny values
/// become zero.
pub(crate) fn snap_value(value: f64) -> f64 {
    if value.abs() < 1e-12 {
        return 0.0;
    }
    let single = value as f32;
    if single.is_finite() && (value - f64::from(single)).abs() <= 1e-12 * value.abs().max(1.0) {
        snap(single)
    } else {
        value
    }
}

/// Eigenvector of the smallest eigenvalue of a symmetric 3x3 matrix (Jacobi).
pub(crate) fn smallest_eigenvector(mut a: [[f64; 3]; 3]) -> [f64; 3] {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..32 {
        let (mut p, mut q, mut largest) = (0, 1, a[0][1].abs());
        for (i, j) in [(0, 2), (1, 2)] {
            if a[i][j].abs() > largest {
                (p, q, largest) = (i, j, a[i][j].abs());
            }
        }
        let scale = a[0][0].abs() + a[1][1].abs() + a[2][2].abs();
        if largest <= 1e-15 * scale || largest == 0.0 {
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
        let rows = [a[p], a[q]];
        a[p] = std::array::from_fn(|k| c * rows[0][k] - s * rows[1][k]);
        a[q] = std::array::from_fn(|k| s * rows[0][k] + c * rows[1][k]);
        for row in &mut v {
            let (kp, kq) = (row[p], row[q]);
            row[p] = c * kp - s * kq;
            row[q] = s * kp + c * kq;
        }
    }
    let smallest = (0..3)
        .min_by(|&i, &j| a[i][i].total_cmp(&a[j][j]))
        .expect("three eigenvalues");
    [v[0][smallest], v[1][smallest], v[2][smallest]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MeshBuilder;
    use crate::testutil::{Tri, cube, rounded_ascii_stl, tilted_cube, turn_by, turned, voxels};

    fn mesh_of(triangles: &[[[f32; 3]; 3]]) -> Mesh {
        let mut builder = MeshBuilder::new();
        for t in triangles {
            builder.push_triangle(*t);
        }
        builder.finish()
    }

    fn regions_of(triangles: &[[[f32; 3]; 3]]) -> (Mesh, Regions) {
        let mesh = mesh_of(triangles);
        let topology = Topology::build(&mesh).unwrap();
        let regions = grow(&mesh, &topology);
        (mesh, regions)
    }

    fn sizes(regions: &Regions) -> Vec<usize> {
        let mut sizes = vec![0; regions.planes.len()];
        for &r in &regions.region_of {
            if r != FREE {
                sizes[r as usize] += 1;
            }
        }
        sizes.sort_unstable();
        sizes
    }

    /// A closed slab under a top made of `top` (counter-clockwise seen from above): the walls drop from its edge to a flat bottom.
    fn slab_under(top: &[Tri], bottom: f32) -> Vec<Tri> {
        let down = |p: [f32; 3]| [p[0], p[1], bottom];
        let mut slab: Vec<Tri> = top.to_vec();
        // the bottom, the top turned over
        slab.extend(top.iter().map(|&[a, b, c]| [down(a), down(c), down(b)]));
        // the walls, along the edges that only one triangle of the top has, the way round that the top does not go
        let edges: Vec<([f32; 3], [f32; 3])> = top
            .iter()
            .flat_map(|&[a, b, c]| [(a, b), (b, c), (c, a)])
            .collect();
        for &(a, b) in &edges {
            if !edges.contains(&(b, a)) {
                slab.push([b, a, down(a)]);
                slab.push([b, down(a), down(b)]);
            }
        }
        slab
    }

    /// The top of a fan of `n` triangles round a middle corner, whose rim is off the plane by `rim` (a different amount
    /// at every corner): a region that is flat to the tolerance and that no triangle of is in the plane of another.
    fn fan_top(n: usize, rim: &[f32]) -> Vec<Tri> {
        let middle = [0.0f32, 0.0, 0.0];
        let corner = |k: usize| {
            let angle = std::f32::consts::TAU * k as f32 / n as f32;
            [4.0 * angle.cos(), 4.0 * angle.sin(), rim[k % rim.len()]]
        };
        (0..n).map(|k| [middle, corner(k), corner(k + 1)]).collect()
    }

    #[test]
    fn the_plane_of_a_region_is_the_fit_of_all_its_triangles_however_many_joined_after_the_last_fit_on_the_way()
     {
        // The plane is fitted again when a quarter more triangles have joined, and again at the end: a region of five or
        // of seven has triangles that joined after the last fit on the way, and the plane has to be fitted to them too.
        // Whatever the size of the part, the way it lies and where it is.
        let rim = [0.03f32, -0.02, 0.04, -0.035, 0.01, -0.04, 0.025];
        for n in [3usize, 4, 5, 6, 7, 8, 9, 11] {
            for scale in [0.1f32, 1.0, 10.0] {
                for (angles, shift) in [
                    ([0.0; 3], [0.0; 3]),
                    ([0.4, -0.7, 1.1], [3.0, -2.0, 5.0]),
                    ([2.1, 0.3, -0.5], [-20.0, 7.0, 1.0]),
                ] {
                    let flat: Vec<Tri> = fan_top(n, &rim.map(|z| z * scale))
                        .iter()
                        .map(|t| t.map(|p| [p[0] * scale, p[1] * scale, p[2]]))
                        .collect();
                    let moved = shift.map(|x| x * f64::from(scale));
                    let top = turned(&flat, angles, moved);
                    let mesh = mesh_of(&turned(&slab_under(&flat, -scale), angles, moved));
                    let topology = Topology::build(&mesh).expect("a closed slab");
                    let regions = grow_at(&mesh, &topology, 0.1 * f64::from(scale));
                    let region = regions.region_of[0];
                    let which = format!("{n} triangles, x{scale}, turned {angles:?}");
                    assert_ne!(region, FREE, "{which}");
                    assert!(
                        regions.region_of[..n].iter().all(|&r| r == region),
                        "{which}: one region"
                    );
                    // The fit of the moments of all of them, from the first corner of the first.
                    let origin = top[0][0].map(f64::from);
                    let mut moments = Moments::default();
                    for t in &top {
                        let [a, b, c] = t.map(|p| p.map(f64::from));
                        moments.add(origin, [a, b, c], norm(cross(sub(b, a), sub(c, a))) / 2.0);
                    }
                    let expected = moments.fit(origin, turn_by(angles, [0.0, 0.0, 1.0]));
                    let plane = regions.planes[region as usize];
                    for k in 0..3 {
                        assert!(
                            (plane.normal[k] - expected.normal[k]).abs() < 1e-9,
                            "{which}: {:?} against {:?}",
                            plane.normal,
                            expected.normal
                        );
                    }
                    assert!(
                        (plane.offset - expected.offset).abs() < 1e-9 * f64::from(scale),
                        "{which}: {} against {}",
                        plane.offset,
                        expected.offset
                    );
                }
            }
        }
    }

    #[test]
    fn the_eigenvector_of_a_diagonal_matrix_is_its_smallest_axis() {
        let n = smallest_eigenvector([[3.0, 0.0, 0.0], [0.0, 0.5, 0.0], [0.0, 0.0, 2.0]]);
        assert!((n[1].abs() - 1.0).abs() < 1e-12 && n[0].abs() < 1e-12 && n[2].abs() < 1e-12);
    }

    #[test]
    fn the_eigenvector_of_a_full_matrix_is_found() {
        // Covariance of points spread in the plane x + y + z = 0.
        let n = smallest_eigenvector([[2.0, -1.0, -1.0], [-1.0, 2.0, -1.0], [-1.0, -1.0, 2.0]]);
        let third = 1.0 / 3.0f64.sqrt();
        for x in n {
            assert!((x.abs() - third).abs() < 1e-9, "{n:?}");
        }
    }

    #[test]
    fn a_cube_has_six_regions_of_two_triangles() {
        let (_, regions) = regions_of(&cube([0.0; 3], 1.0, false));
        assert_eq!(sizes(&regions), vec![2; 6]);
        assert_eq!(regions.merged_triangles(), 12);
    }

    #[test]
    fn the_planes_of_a_cube_keep_round_numbers_and_point_outwards() {
        let (_, regions) = regions_of(&cube([0.0; 3], 25.4, false));
        let mut offsets: Vec<(usize, f64, f64)> = regions
            .planes
            .iter()
            .map(|p| {
                let axis = (0..3).find(|&i| p.normal[i] != 0.0).unwrap();
                assert_eq!(p.normal[axis].abs(), 1.0, "{p:?}");
                (axis, p.normal[axis], p.offset)
            })
            .collect();
        offsets.sort_by(|a, b| a.partial_cmp(b).unwrap());
        // Faces at 0 point towards -axis (offset 0), faces at 25.4 towards +axis.
        for (axis, sign, offset) in &offsets {
            let expected = if *sign > 0.0 { 25.4 } else { 0.0 };
            assert_eq!(*offset, expected, "axis {axis}");
        }
    }

    #[test]
    fn a_subdivided_face_is_still_one_region() {
        // A 6x6x2 slab: each big face is made of many quads.
        let cells: Vec<[i32; 3]> = (0..6)
            .flat_map(|x| (0..6).flat_map(move |y| (0..2).map(move |z| [x, y, z])))
            .collect();
        let (_, regions) = regions_of(&voxels(&cells, 1.0));
        assert_eq!(sizes(&regions), vec![24, 24, 24, 24, 72, 72]);
    }

    #[test]
    fn noise_below_the_tolerance_does_not_split_a_face() {
        let mut triangles = voxels(
            &(0..5)
                .flat_map(|x| (0..5).map(move |y| [x, y, 0]))
                .collect::<Vec<_>>(),
            10.0,
        );
        // Move every vertex by a deterministic offset of a few millionths.
        let jitter = |v: [f32; 3]| -> [f32; 3] {
            let h = (v[0] * 12.9898 + v[1] * 78.233 + v[2] * 37.719).sin() * 43758.545;
            let n = |k: f32| ((h * k).fract() - 0.5) * 4e-6;
            [v[0] + n(1.0), v[1] + n(7.0), v[2] + n(13.0)]
        };
        for t in &mut triangles {
            *t = t.map(jitter);
        }
        let (mesh, regions) = regions_of(&triangles);
        assert!(regions.tolerance > 4e-6, "{}", regions.tolerance);
        assert_eq!(regions.merged_triangles(), mesh.triangle_count());
        // top, bottom, four walls
        assert_eq!(regions.planes.len(), 6, "{:?}", sizes(&regions));
    }

    /// A slab 10 by 10 by 10 at (100, 100, 0) whose top face stops 0.05 short of the front
    /// edge, where a narrow strip runs down to `drop` below the top, then the front wall:
    /// the way a tessellated fillet leaves a flat face, tangentially and with a sliver.
    fn slab_with_a_strip(drop: f32) -> Vec<[[f32; 3]; 3]> {
        let (x0, x1, y0, y1, z1) = (100.0f32, 110.0f32, 100.0f32, 110.0f32, 10.0f32);
        let centre = [105.0f32, 105.0, 5.0];
        let mut triangles = Vec::new();
        // A convex polygon in one plane, as a fan, turned to face away from the centre.
        let mut polygon = |corners: &[[f32; 3]]| {
            let normal = cross(
                sub(corners[1].map(f64::from), corners[0].map(f64::from)),
                sub(corners[2].map(f64::from), corners[0].map(f64::from)),
            );
            let out = sub(corners[0].map(f64::from), centre.map(f64::from));
            let flip = dot(normal, out) < 0.0;
            for k in 1..corners.len() - 1 {
                let t = [corners[0], corners[k], corners[k + 1]];
                triangles.push(if flip { [t[0], t[2], t[1]] } else { t });
            }
        };
        let down = z1 - drop;
        polygon(&[[x0, y0, 0.0], [x1, y0, 0.0], [x1, y1, 0.0], [x0, y1, 0.0]]); // bottom
        polygon(&[[x0, y0, 0.0], [x1, y0, 0.0], [x1, y0, down], [x0, y0, down]]); // front
        polygon(&[
            [x0, y0, down],
            [x1, y0, down],
            [x1, y0 + 0.05, z1],
            [x0, y0 + 0.05, z1],
        ]); // the strip
        polygon(&[
            [x0, y0 + 0.05, z1],
            [x1, y0 + 0.05, z1],
            [x1, y1, z1],
            [x0, y1, z1],
        ]); // top
        polygon(&[[x0, y1, 0.0], [x1, y1, 0.0], [x1, y1, z1], [x0, y1, z1]]); // back
        polygon(&[
            [x1, y0, 0.0],
            [x1, y1, 0.0],
            [x1, y1, z1],
            [x1, y0 + 0.05, z1],
            [x1, y0, down],
        ]); // right
        polygon(&[
            [x0, y0, 0.0],
            [x0, y1, 0.0],
            [x0, y1, z1],
            [x0, y0 + 0.05, z1],
            [x0, y0, down],
        ]); // left
        triangles
    }

    #[test]
    fn a_sliver_off_the_plane_by_nearly_the_tolerance_is_not_part_of_the_face() {
        let tolerance = 4.0 * f64::from(f32::EPSILON) * 110.0;
        let top = |regions: &Regions| {
            let r = regions
                .planes
                .iter()
                .position(|p| p.normal[2] > 0.99999)
                .expect("a top face") as u32;
            regions.region_of.iter().filter(|&&x| x == r).count()
        };
        // The strip falls 0.9 tolerances below the top over 0.05: the triangles of
        // the strip are off by the geometry, not by noise: the top is its two triangles.
        let (_, regions) = regions_of(&slab_with_a_strip((0.9 * tolerance) as f32));
        assert!((regions.tolerance - tolerance).abs() < 1e-9);
        assert_eq!(top(&regions), 2, "{:?}", sizes(&regions));
        // The same strip falling 0.15 tolerances is as flat as the noise: the face keeps it.
        let (_, regions) = regions_of(&slab_with_a_strip((0.15 * tolerance) as f32));
        assert_eq!(top(&regions), 4, "{:?}", sizes(&regions));
    }

    #[test]
    fn a_sliver_is_held_to_twice_the_noise_of_the_numbers_not_to_half_the_tolerance() {
        let tolerance = 4.0 * f64::from(f32::EPSILON) * 110.0;
        let top = |regions: &Regions| {
            let r = regions
                .planes
                .iter()
                .position(|p| p.normal[2] > 0.99999)
                .expect("a top face") as u32;
            regions.region_of.iter().filter(|&&x| x == r).count()
        };
        // The numbers at 110 mm are rounded to 7.6e-6, so a corner is off its plane by 5.4e-6 at the
        // most (`noise`) and the limit of a sliver is twice that, 1.1e-5; the tolerance is 5.2e-5 and
        // half of it was the limit. A strip that falls 0.4 tolerances (2.1e-5) is off by four times what
        // rounding does: it is geometry, and it was taken into the face.
        let (mesh, regions) = regions_of(&slab_with_a_strip((0.4 * tolerance) as f32));
        assert!((noise(&mesh) - 5.4e-6).abs() < 2e-7, "{}", noise(&mesh));
        assert!((regions.noise - noise(&mesh)).abs() < 1e-18);
        assert_eq!(top(&regions), 2, "{:?}", sizes(&regions));
        // One that falls 0.15 tolerances (7.9e-6) is within what rounding explains: the face keeps it.
        let (_, regions) = regions_of(&slab_with_a_strip((0.15 * tolerance) as f32));
        assert_eq!(top(&regions), 4, "{:?}", sizes(&regions));
    }

    #[test]
    fn the_sliver_of_a_dome_is_left_out_of_the_facet_beside_it_wherever_the_part_sits() {
        use crate::testutil::{pin_with_sliver_dome, turned};
        // 96 facets of two triangles, and a thin triangle of the dome flat with every other one to
        // within 4e-5: the facets must stay what they are at the origin and at 200 mm.
        let pin = pin_with_sliver_dome(96, 5.0, 20.0, 12, 4e-5, &|k| k % 2 == 0);
        for x in [0.0, 100.0, 200.0] {
            let part = turned(&pin, [0.3, -0.5, 0.9], [x, 0.1 * x, 2.0]);
            let (_, regions) = regions_of(&part);
            let sizes = sizes(&regions);
            assert!(!sizes.contains(&3), "at x = {x}: {sizes:?}");
            assert_eq!(sizes.iter().filter(|&&n| n == 2).count(), 96, "at x = {x}");
        }
    }

    #[test]
    fn a_sliver_that_is_flat_with_the_facet_to_the_noise_of_the_numbers_stays_in_it() {
        use crate::testutil::{pin_with_sliver_dome, turned};
        // The same pin whose slivers lie in the plane of the facet to the last digit: the 48 facets
        // that have one are three triangles at every position, with the noise of the numbers there.
        let pin = pin_with_sliver_dome(96, 5.0, 20.0, 12, 0.0, &|k| k % 2 == 0);
        for x in [0.0, 100.0, 200.0, 600.0] {
            let part = turned(&pin, [0.3, -0.5, 0.9], [x, 0.1 * x, 2.0]);
            let (_, regions) = regions_of(&part);
            let sizes = sizes(&regions);
            assert_eq!(sizes.iter().filter(|&&n| n == 3).count(), 48, "at x = {x}");
        }
    }

    /// A prism over a polygon whose wall facets are columns of `quads` coplanar quads (two triangles each), as an
    /// exporter that cuts finely writes a round pin: every corner of the wall is on the cylinder.
    fn prism_of_columns(outline: &[[f64; 2]], height: f64, quads: usize) -> Vec<[[f64; 3]; 3]> {
        let n = outline.len();
        let mid = [
            outline.iter().map(|p| p[0]).sum::<f64>() / n as f64,
            outline.iter().map(|p| p[1]).sum::<f64>() / n as f64,
        ];
        let at = |k: usize, z: f64| [outline[k % n][0], outline[k % n][1], z];
        let mut triangles = Vec::new();
        for k in 0..n {
            triangles.push([[mid[0], mid[1], height], at(k, height), at(k + 1, height)]);
            triangles.push([[mid[0], mid[1], 0.0], at(k + 1, 0.0), at(k, 0.0)]);
            for layer in 0..quads {
                let (low, high) = (
                    height * layer as f64 / quads as f64,
                    height * (layer + 1) as f64 / quads as f64,
                );
                let (a, b, c, d) = (at(k, high), at(k, low), at(k + 1, low), at(k + 1, high));
                triangles.push([a, b, c]);
                triangles.push([a, c, d]);
            }
        }
        // every triangle faces away from the middle of the solid
        let inside = [mid[0], mid[1], height / 2.0];
        for t in &mut triangles {
            let (u, v) = (sub(t[1], t[0]), sub(t[2], t[0]));
            let from = [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0 - inside[i]);
            if dot(cross(u, v), from) < 0.0 {
                t.swap(1, 2);
            }
        }
        triangles
    }

    #[test]
    fn a_pin_has_a_region_to_a_facet_of_its_wall_at_any_size_and_turned() {
        // A regular 48-gon of radius 5 (a pin), 12 tall, every facet of the wall a column of 16 or 50 coplanar quads,
        // at a tenth of the size, as it is and ten times as big, plain and turned about a skew axis and moved (the
        // numbers of a part in a skew position are rounded to `f32` after the turn): the wall is 48 flat regions and
        // the two ends 2 more, whatever the noise of the numbers.
        let pin: Vec<[f64; 2]> = (0..48)
            .map(|k| {
                let a = std::f64::consts::TAU * f64::from(k) / 48.0;
                [5.0 * a.cos(), 5.0 * a.sin()]
            })
            .collect();
        for quads in [16, 50] {
            for scale in [0.1, 1.0, 10.0] {
                for (angles, shift) in [
                    ([0.0; 3], [0.0; 3]),
                    ([0.4, -0.7, 1.1], [35.0, -20.0, 15.0]),
                ] {
                    let part: Vec<Tri> = prism_of_columns(&pin, 12.0, quads)
                        .iter()
                        .map(|t| t.map(|v| v.map(|c| (c * scale) as f32)))
                        .collect();
                    let part = crate::testutil::turned(&part, angles, shift.map(|c| c * scale));
                    let (_, regions) = regions_of(&part);
                    assert_eq!(
                        regions.planes.len(),
                        50,
                        "{quads} quads, x{scale}, turned {angles:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_regions_carry_the_limit_of_the_interior_and_the_wider_one_of_the_boundary() {
        // A cube of 100 at 100 mm from the origin: a tolerance of 5e-5, a diagonal of 173 mm. The share of its size
        // (5.7e-3) is far over 14 tolerances, which are the limit.
        let diagonal = 100.0 * 3.0f64.sqrt();
        let (mesh, regions) = regions_of(&cube([100.0, 100.0, 100.0], 100.0, false));
        assert_eq!(regions.tolerance, tolerance(&mesh));
        assert!((regions.boundary_tolerance - 14.0 * regions.tolerance).abs() < 1e-12);
        // Moved a hundred times further the interior tolerance is two orders larger, 14 of them are more than the share
        // of the size, and that is the limit (or the tolerance itself, when that is the larger).
        let far = cube([10_000.0, 100.0, 100.0], 100.0, false);
        let (_, away) = regions_of(&far);
        assert!(
            away.tolerance > 50.0 * regions.tolerance,
            "{}",
            away.tolerance
        );
        assert_eq!(
            away.boundary_tolerance,
            away.tolerance.max(3.3e-5 * diagonal)
        );
        // A part of 5 mm: 14 of its tolerances, and none of the numbers is wider than the tolerance.
        let (small, tiny) = regions_of(&cube([1.0, 1.0, 1.0], 5.0, false));
        assert!((tiny.boundary_tolerance - 14.0 * tiny.tolerance).abs() < 1e-12);
        assert!(tiny.boundary_tolerance >= tiny.tolerance && tiny.tolerance == tolerance(&small));
        // A region set that nothing was grown for has neither.
        let none = Regions::none(3);
        assert_eq!((none.tolerance, none.boundary_tolerance), (0.0, 0.0));
    }

    #[test]
    fn a_part_on_the_origin_has_a_tighter_boundary_limit_than_the_same_part_on_the_plate() {
        // The limit is at most 14 tolerances, and the tolerance is four units in the last place of the largest coordinate:
        // the cube of 20 centred on the origin has numbers up to 10, so its limit is 14 tolerances of 4.8e-6, and the same
        // cube 100 mm away has numbers up to 110 and a limit 11 times as wide. That is the behaviour that is meant for a
        // corner on an edge (the limit follows the noise of the numbers, which the share of the size alone does not: see
        // `precision.rs`); the cap of the chords of a face that is built is not, because the sag of a chord is the
        // deflection of the mesh.
        let (_, origin) = regions_of(&cube([-10.0, -10.0, -10.0], 20.0, false));
        let (_, plate) = regions_of(&cube([90.0, 90.0, 90.0], 20.0, false));
        assert!((origin.boundary_tolerance - 14.0 * origin.tolerance).abs() < 1e-12);
        assert!((plate.boundary_tolerance - 14.0 * plate.tolerance).abs() < 1e-12);
        let ratio = plate.boundary_tolerance / origin.boundary_tolerance;
        assert!((10.0..12.0).contains(&ratio), "{ratio}");
        // ...and both are under the share of the size, 3.3e-5 of 34.6 mm: it is the cap that is the limit.
        assert!(plate.boundary_tolerance < 3.3e-5 * 20.0 * 3.0f64.sqrt());
        // The base of the cap of a chord is that share on the origin and on the plate alike.
        let share = 3.3e-5 * 20.0 * 3.0f64.sqrt();
        assert!(
            (origin.chord_base - share).abs() < 1e-12,
            "{}",
            origin.chord_base
        );
        assert!(
            (plate.chord_base - share).abs() < 1e-12,
            "{}",
            plate.chord_base
        );
    }

    #[test]
    fn the_noise_is_that_of_the_f32_grid_or_of_the_digits_of_a_text_file_whichever_is_coarser() {
        // 100 to 110 mm along x (spacing 7.6e-6), 0 to 10 along y and z (9.5e-7).
        let mut mesh = mesh_of(&cube([100.0, 0.0, 0.0], 10.0, false));
        let grid = 0.5 * (7.63e-6f64.powi(2) + 2.0 * 9.54e-7f64.powi(2)).sqrt();
        assert!((noise(&mesh) - grid).abs() < 1e-8, "{}", noise(&mesh));
        // A step finer than the grid does not make the noise smaller...
        mesh.resolution = 1e-7;
        assert_eq!(
            noise(&mesh),
            noise(&mesh_of(&cube([100.0, 0.0, 0.0], 10.0, false)))
        );
        // ...and one coarser makes it a corner off by up to 0.87 of a step.
        mesh.resolution = 1e-3;
        assert!((noise(&mesh) - 0.87e-3).abs() < 1e-12, "{}", noise(&mesh));
        // What was never put in the right place has no noise to speak of.
        assert_eq!(noise(&Mesh::default()), 0.0);
    }

    #[test]
    fn faces_split_by_the_rounding_of_a_text_file_come_together_with_the_coarser_tolerance() {
        let cube = tilted_cube();
        // With every digit of an f32 the faces are flat to the noise of the numbers.
        let (_, exact) = regions_of(&cube);
        assert_eq!(exact.planes.len(), 6);
        assert!(
            rounded_tolerance(&mesh_of(&cube)).is_none(),
            "no digits were counted"
        );
        // Written with five significant digits the four corners of a face are no longer
        // in one plane, to the precision of an f32: the faces are split.
        let mesh = crate::stl::parse(rounded_ascii_stl(&cube, 5).as_bytes())
            .expect("a valid file")
            .mesh;
        assert!(mesh.resolution > 0.0, "the digits were counted");
        let topology = Topology::build(&mesh).unwrap();
        assert!(grow(&mesh, &topology).faces() > 6);
        // ...and with the tolerance that follows the digits they come together again.
        let rounded = rounded_tolerance(&mesh).expect("a coarser tolerance");
        let regions = grow_at(&mesh, &topology, rounded);
        assert_eq!(regions.planes.len(), 6);
        assert_eq!(regions.faces(), 6);
        assert!(regions.tolerance > 10.0 * tolerance(&mesh));
    }

    #[test]
    fn numbers_that_are_only_round_come_to_the_same_faces_at_either_tolerance() {
        // A cube on a grid of whole units, as if the design had been drawn that way: the
        // planes are the same at both tolerances, which is how the finer one is kept.
        let mut mesh = mesh_of(&crate::testutil::cube([0.0; 3], 20.0, false));
        mesh.resolution = 1.0;
        let topology = Topology::build(&mesh).unwrap();
        let rounded = rounded_tolerance(&mesh).expect("a coarser tolerance to try");
        assert_eq!(
            grow(&mesh, &topology).faces(),
            grow_at(&mesh, &topology, rounded).faces()
        );
    }

    #[test]
    fn a_curved_surface_is_not_flattened() {
        // A coarse sphere: neighbouring quads differ by 15 degrees.
        let triangles = crate::testutil::uv_sphere(12, 24, 10.0);
        let (mesh, regions) = regions_of(&triangles);
        // Each quad of the middle bands is planar (an isosceles trapezoid), but
        // no two quads share a plane.
        let big = sizes(&regions).into_iter().filter(|&s| s > 2).count();
        assert_eq!(big, 0);
        assert!(regions.merged_triangles() < mesh.triangle_count());
    }

    #[test]
    fn a_fold_is_not_one_plane() {
        // Two slabs touching along an edge at a right angle: an L profile.
        let cells = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [1, 2, 0]];
        let (_, regions) = regions_of(&voxels(&cells, 1.0));
        // top and bottom, and the walls: more than one plane around the corner.
        let normals: std::collections::HashSet<[i64; 3]> = regions
            .planes
            .iter()
            .map(|p| p.normal.map(|x| (x * 1000.0).round() as i64))
            .collect();
        assert_eq!(normals.len(), 6);
    }

    #[test]
    fn a_mesh_without_triangles_has_no_regions() {
        let regions = grow(
            &Mesh::default(),
            &Topology::build(&Mesh::default()).unwrap(),
        );
        assert!(regions.planes.is_empty());
    }

    #[test]
    fn the_tolerance_follows_the_size_of_the_numbers() {
        let small = tolerance(&mesh_of(&cube([0.0; 3], 1.0, false)));
        let large = tolerance(&mesh_of(&cube([0.0; 3], 100.0, false)));
        assert!(small > 0.0 && large > 50.0 * small, "{small} {large}");
        // Far from the origin the numbers are coarse, but the tolerance never
        // reaches the size of the model.
        let far = mesh_of(&cube([100_000.0, 0.0, 0.0], 1.0, false));
        assert!(tolerance(&far) <= 1.8e-3 + 1e-12, "{}", tolerance(&far));
    }
}
