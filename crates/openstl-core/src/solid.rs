// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Turning a validated mesh into the solid the STEP writer needs.
//!
//! A STEP solid must be a closed, consistently oriented surface whose normals
//! point outwards. [`prepare`] checks that, fixes what can be fixed without
//! changing the model (triangles that collapsed to a line, a mesh that is
//! entirely inside out) and refuses the rest with the reasons. [`blockers`]
//! lists those reasons for a user interface.
//!
//! A mesh may hold several closed pieces (shells). A piece that faces outwards is a solid; one
//! that faces inwards inside a solid is a cavity of it, and what lies in a cavity is a solid of
//! its own: the rule is in `nesting.rs`.

use std::fmt;

use crate::brep::{self, Brep};
use crate::nesting::{self, Refusal, Role};
use crate::planar::{self, Regions};
use crate::precision;
use crate::step::edge_mismatch;
use crate::topology::Topology;
use crate::validate::{DEGENERATE_RATIO, cross, dot, norm, sub};
use crate::{Error, LoadedModel, Mesh, Result};
use crate::{regular, shapes};

/// A shell whose volume is below this fraction of the cube of the model's size
/// is treated as flat: it encloses nothing.
const FLAT_VOLUME: f64 = 1e-12;

/// A mesh whose numbers lie on a lattice (they were rounded before they were written, see
/// [`precision::lattice_step`]) and that has more triangles than this is not looked at a second time with
/// the coarser tolerance of that lattice. A free-form surface sampled with the noise of the rounding (the
/// model A: 225,000 triangles, a hull of 158,000) takes 3.6 s to search again at the coarse tolerance
/// against 0.3 s the first time, and what comes out is polygons that the check of the distances refuses; a
/// mesh below this size is looked at in a second, whatever comes out.
const LATTICE_PASS_LIMIT: usize = 60_000;

/// A mesh ready to be written as one or more STEP solids.
#[derive(Debug)]
pub struct Solid {
    /// Triangles over welded vertices, counter-clockwise seen from outside. A cavity is a shell
    /// whose triangles face into it, as in the file.
    pub mesh: Mesh,
    /// True when every normal of the input pointed inwards and was turned around.
    pub flipped: bool,
    /// Triangles that repeated a corner (so had no area) and were left out.
    pub dropped_triangles: usize,
    pub(crate) topology: Topology,
    /// What every shell is: a solid, or a cavity of one.
    pub(crate) roles: Vec<Role>,
    /// True when `mesh.resolution` is the step of the lattice that the numbers lie on and not the digits
    /// of a text file.
    pub(crate) lattice_only: bool,
}

impl Solid {
    /// Number of separate pieces (shells), solids and cavities together.
    pub fn shells(&self) -> usize {
        self.topology.shells
    }

    /// Number of solids: the shells that face outwards. A solid may have cavities, and a
    /// cavity may hold solids of their own.
    pub fn solids(&self) -> usize {
        self.roles.iter().filter(|r| **r == Role::Solid).count()
    }

    /// Number of cavities (voids): the shells that face inwards inside a solid.
    pub fn voids(&self) -> usize {
        self.shells() - self.solids()
    }

    /// Number of edges shared between neighbouring triangles.
    pub fn edges(&self) -> usize {
        self.topology.edges.len()
    }

    /// [`Solid::brep_chords`] with chords and the default for fitting.
    #[cfg(test)]
    pub(crate) fn brep(
        &self,
        merge_planes: bool,
        cylinders: bool,
        align: bool,
    ) -> std::result::Result<Brep, String> {
        self.brep_with(merge_planes, cylinders, align, true)
    }

    /// [`Solid::brep`], with the cavities left facing the way the file has them when
    /// `turn_cavities` is false: a B-rep that the STEP standard does not accept, which only
    /// the tests ask for, to see that its check fails.
    #[cfg(test)]
    pub(crate) fn brep_with(
        &self,
        merge_planes: bool,
        cylinders: bool,
        align: bool,
        turn_cavities: bool,
    ) -> std::result::Result<Brep, String> {
        self.brep_all(
            merge_planes,
            cylinders,
            align,
            turn_cavities,
            (true, crate::fit::BY_DEFAULT),
        )
    }

    /// The faces of the solid. With `merge_planes`, neighbouring triangles in
    /// one plane are one face (and with `cylinders` the facets of a cylinder
    /// are one face too, and the cones, tori and spheres next to it); otherwise
    /// every triangle is a face of its own. With `align` the planes and the
    /// surfaces that the numbers cannot tell apart are made parallel,
    /// perpendicular, coaxial and equal in radius (see [`crate::regular`]).
    ///
    /// With `chords` a curved face may end against what no exact edge is known for (a flat face
    /// that cuts it, loose triangles) along straight chords, which the result declares the
    /// deviation of; without it such a face is given up, as it was before chords existed (for
    /// diagnosis). With `fit` the cylinders, cones, spheres and tori that no circle leads to are
    /// looked for by fitting too (see [`crate::fit`]), and kept where they leave fewer faces and no
    /// more uncertainty than the search without it.
    ///
    /// The cavities are built turned the other way, as the shells round the empty space that
    /// the STEP file wants (see [`Solid::with_cavities_turned`]), so every shell is recognised
    /// like a solid.
    pub(crate) fn brep_chords(
        &self,
        merge_planes: bool,
        cylinders: bool,
        align: bool,
        chords: bool,
        fit: bool,
    ) -> std::result::Result<Brep, String> {
        self.brep_all(merge_planes, cylinders, align, true, (chords, fit))
    }

    fn brep_all(
        &self,
        merge_planes: bool,
        cylinders: bool,
        align: bool,
        turn_cavities: bool,
        (chords, fit): (bool, bool),
    ) -> std::result::Result<Brep, String> {
        let turned = if turn_cavities && self.voids() > 0 {
            Some(self.with_cavities_turned()?)
        } else {
            None
        };
        let (mesh, topology) = match &turned {
            Some((mesh, topology)) => (mesh, topology),
            None => (&self.mesh, &self.topology),
        };
        let again = second_look(self.lattice_only, self.mesh.triangles.len());
        let mut brep = build_faces(
            mesh,
            topology,
            merge_planes,
            cylinders,
            align,
            again,
            (chords, fit),
        )?;
        brep.roles.clone_from(&self.roles);
        Ok(brep)
    }

    /// [`Solid::brep_chords`] with the faces where the file puts them: a mesh that was read about a
    /// centre ([`Mesh::offset`]) has its faces moved back by it, in `f64`, once they are
    /// recognised (the cavities and the shells of the faces stay as they are). What is written,
    /// and what the analysis reports, comes from here.
    pub(crate) fn placed_brep_chords(
        &self,
        merge_planes: bool,
        cylinders: bool,
        align: bool,
        chords: bool,
        fit: bool,
    ) -> std::result::Result<Brep, String> {
        let mut brep = self.brep_chords(merge_planes, cylinders, align, chords, fit)?;
        brep.translate(self.mesh.offset);
        Ok(brep)
    }

    /// The mesh and its topology with the triangles of every cavity turned around. A cavity
    /// faces into the empty space it encloses, which is how the file has it and how the
    /// material sees it; STEP writes the same closed shell the way a solid is written, its
    /// normals pointing away from the space it encloses, and turns it with a flag
    /// (`ORIENTED_CLOSED_SHELL` with `.F.`).
    fn with_cavities_turned(&self) -> std::result::Result<(Mesh, Topology), String> {
        let mut mesh = self.mesh.clone();
        for (t, corners) in mesh.triangles.iter_mut().enumerate() {
            if matches!(
                self.roles[self.topology.shell_of[t] as usize],
                Role::Void { .. }
            ) {
                corners.swap(1, 2);
            }
        }
        let topology = Topology::build(&mesh)?;
        Ok((mesh, topology))
    }
}

/// What one search at one tolerance found: the regions of the search without fitting, and those of the
/// search with it when that found something (see [`crate::fit`]).
struct Looked {
    plain: Regions,
    fitted: Option<Regions>,
}

/// Recognises the surfaces of the closed shells of `mesh` and builds their faces; `again` says whether
/// a mesh whose numbers were rounded may be looked at a second time with the tolerance of that rounding
/// (see [`second_look`]).
fn build_faces(
    mesh: &Mesh,
    topology: &Topology,
    merge_planes: bool,
    cylinders: bool,
    align: bool,
    again: bool,
    (chords, fit): (bool, bool),
) -> std::result::Result<Brep, String> {
    let recognise = |tolerance: f64, fit: bool| {
        let mut regions = planar::grow_at(mesh, topology, tolerance);
        regions.chords = chords;
        regions.fit = fit;
        if cylinders {
            shapes::find(mesh, topology, &mut regions);
        }
        regions
    };
    // The search without fitting, and with it where there is something for it to look at.
    let look = |tolerance: f64| {
        let plain = recognise(tolerance, false);
        let fitted = (fit && chords && cylinders && crate::fit::worth_trying(&plain))
            .then(|| recognise(tolerance, true))
            .filter(|fitted| fitted.faces() < plain.faces());
        Looked { plain, fitted }
    };
    let build = |mut regions: Regions| {
        if merge_planes && align {
            regular::align(mesh, &mut regions);
        }
        brep::build(mesh, topology, regions)
    };
    // Fitting adds faces and no uncertainty: the faces it finds are kept where they leave fewer faces than
    // the search without it, and each of them where nothing about it is off the surfaces beside it by
    // more than what that result declares (`Regions::budget`: or a tolerance, which is noise).
    let finish = |looked: Looked| {
        let plain = build(looked.plain);
        let (Ok(base), Some(mut fitted)) = (&plain, looked.fitted) else {
            return plain;
        };
        let budget = base
            .deviation
            .max(edge_mismatch(base))
            .max(fitted.tolerance);
        let reach = base.max_distance.max(fitted.tolerance);
        (fitted.budget, fitted.reach) = (budget, reach);
        match build(fitted) {
            Ok(found)
                if found.faces.len() < base.faces.len()
                    && found.deviation.max(edge_mismatch(&found)) <= budget
                    && found.max_distance <= reach =>
            {
                Ok(found)
            }
            _ => plain,
        }
    };
    if !merge_planes {
        return build(Regions::none(mesh.triangles.len()));
    }
    let exact = look(planar::tolerance(mesh));
    // The numbers of a text file written with few digits are not flat to the precision of
    // an `f32`: the surfaces are looked for again with a tolerance that follows the
    // digits, if that finds clearly fewer regions.
    let rounded = planar::rounded_tolerance(mesh)
        .filter(|_| again)
        .and_then(|tolerance| {
            let coarse = look(tolerance);
            ((coarse.plain.faces() as f64) <= planar::MIN_GAIN * exact.plain.faces() as f64)
                .then_some((coarse, tolerance))
        });
    let Some((coarse, tolerance)) = rounded else {
        return finish(exact);
    };
    // ...and it is kept only if what is built from it is clearly fewer faces and none
    // of the vertices is farther from them than the tolerance allows: the regions of a
    // fine curved mesh, or of a file rounded more coarsely than the cap, count fewer
    // and still build into more faces, or into faces that are far from the mesh.
    match (finish(exact), finish(coarse)) {
        (Ok(exact), Ok(coarse))
            if (coarse.faces.len() as f64) <= planar::MIN_GAIN * exact.faces.len() as f64
                && coarse.max_distance <= tolerance =>
        {
            Ok(coarse)
        }
        (Ok(exact), _) => Ok(exact),
        (Err(_), Ok(coarse)) => Ok(coarse),
        (Err(error), Err(_)) => Err(error),
    }
}

/// Is it worth looking again at a mesh with the tolerance of its rounded numbers? Always when the digits
/// of a text file say so; for a mesh whose numbers lie on a lattice only up to [`LATTICE_PASS_LIMIT`]
/// triangles.
fn second_look(lattice_only: bool, triangles: usize) -> bool {
    !lattice_only || triangles <= LATTICE_PASS_LIMIT
}

/// Why a model cannot be exported as a solid.
///
/// It is data rather than a sentence so that a user interface can word it in
/// any language; [`Display`](fmt::Display) gives the English text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blocker {
    /// Edges used by a single triangle: the surface has holes.
    BoundaryEdges(usize),
    /// Edges shared by more than two triangles.
    NonManifoldEdges(usize),
    /// Edges where neighbouring triangles face opposite ways: flipped triangles.
    InconsistentEdges(usize),
    /// Triangles with (almost) no area, for which no plane can be defined.
    DegenerateTriangles(usize),
    /// Nothing is left to export.
    NoTriangles,
    /// Shells that face inwards although they are no cavity of any solid (they lie inside no
    /// shell, or inside another cavity) while others face outwards: flipped parts.
    InwardShells {
        /// Shells that face inwards and are no cavity.
        inward: usize,
        /// All shells.
        total: usize,
    },
    /// Shells that are flat and enclose no volume.
    FlatShells {
        /// Flat shells.
        flat: usize,
        /// All shells.
        total: usize,
    },
    /// The connectivity of the mesh could not be built.
    Topology(String),
}

impl fmt::Display for Blocker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Blocker::BoundaryEdges(n) => write!(
                f,
                "{n} boundary edges: the surface has holes and does not enclose a volume"
            ),
            Blocker::NonManifoldEdges(n) => {
                write!(
                    f,
                    "{n} non-manifold edges shared by more than two triangles"
                )
            }
            Blocker::InconsistentEdges(n) => write!(
                f,
                "{n} edges where neighbouring triangles face opposite ways (flipped triangles)"
            ),
            Blocker::DegenerateTriangles(n) => {
                write!(f, "{n} degenerate triangles with (almost) no area")
            }
            Blocker::NoTriangles => f.write_str("the model has no usable triangles"),
            Blocker::InwardShells { inward, total } => write!(
                f,
                "{inward} of {total} shells face inwards but are not a cavity of any solid (they lie \
                 inside no solid): flipped parts are not supported"
            ),
            Blocker::FlatShells { flat, total } => {
                write!(f, "{flat} of {total} shells are flat and enclose no volume")
            }
            Blocker::Topology(reason) => f.write_str(reason),
        }
    }
}

/// Everything that stands in the way of exporting `model` as a solid. Empty
/// when nothing does.
pub fn blockers(model: &LoadedModel) -> Vec<Blocker> {
    match prepare(model) {
        Ok(_) => Vec::new(),
        Err(Error::Unsuitable(reasons)) => reasons,
        Err(other) => vec![Blocker::Topology(other.to_string())],
    }
}

/// Checks `model` and returns it as a solid, or [`Error::Unsuitable`] with the
/// reasons it cannot be one.
pub fn prepare(model: &LoadedModel) -> Result<Solid> {
    let report = &model.report;
    let mut problems = Vec::new();
    if report.boundary_edges > 0 {
        problems.push(Blocker::BoundaryEdges(report.boundary_edges));
    }
    if report.non_manifold_edges > 0 {
        problems.push(Blocker::NonManifoldEdges(report.non_manifold_edges));
    }
    if report.inconsistent_edges > 0 {
        problems.push(Blocker::InconsistentEdges(report.inconsistent_edges));
    }

    let Cleaned {
        mesh,
        dropped,
        slivers,
        lattice_only,
    } = clean(&model.mesh);
    if slivers > 0 {
        problems.push(Blocker::DegenerateTriangles(slivers));
    }
    if mesh.triangles.is_empty() {
        problems.push(Blocker::NoTriangles);
    }
    if !problems.is_empty() {
        return Err(Error::Unsuitable(problems));
    }

    let topology = Topology::build(&mesh)
        .map_err(|reason| Error::Unsuitable(vec![Blocker::Topology(reason)]))?;
    let volumes = shell_volumes(&mesh, &topology);
    let total = volumes.len();
    let flat = volumes.iter().filter(|v| v.is_flat).count();
    let inward = volumes
        .iter()
        .filter(|v| !v.is_flat && v.volume < 0.0)
        .count();
    let outward = total - flat - inward;

    if flat > 0 {
        return Err(Error::Unsuitable(vec![Blocker::FlatShells { flat, total }]));
    }
    if inward == 0 {
        // Every piece faces outwards: separate solids, which may touch or overlap (nothing
        // says which part of the overlap is wrong, and no boolean operation is made).
        return Ok(Solid {
            mesh,
            flipped: false,
            dropped_triangles: dropped,
            topology,
            roles: vec![Role::Solid; total],
            lattice_only,
        });
    }
    if outward > 0 {
        // Some pieces face inwards and others outwards: cavities of the solids, or flipped
        // parts. See `nesting` for how they are told apart.
        let signed: Vec<f64> = volumes.iter().map(|v| v.volume).collect();
        return match nesting::classify(&mesh, &topology, &signed) {
            Ok(roles) => Ok(Solid {
                mesh,
                flipped: false,
                dropped_triangles: dropped,
                topology,
                roles,
                lattice_only,
            }),
            Err(Refusal::Flipped { inward }) => {
                Err(Error::Unsuitable(vec![Blocker::InwardShells {
                    inward,
                    total,
                }]))
            }
            Err(Refusal::Together(reason)) => {
                Err(Error::Unsuitable(vec![Blocker::Topology(reason)]))
            }
        };
    }

    // Everything faces inwards: the whole model is inside out. Turn it around.
    let mut mesh = mesh;
    mesh.triangles.iter_mut().for_each(|t| t.swap(1, 2));
    let topology = Topology::build(&mesh)
        .map_err(|reason| Error::Unsuitable(vec![Blocker::Topology(reason)]))?;
    Ok(Solid {
        mesh,
        flipped: true,
        dropped_triangles: dropped,
        topology,
        roles: vec![Role::Solid; total],
        lattice_only,
    })
}

struct Cleaned {
    mesh: Mesh,
    dropped: usize,
    slivers: usize,
    lattice_only: bool,
}

/// Drops the triangles that repeat a corner, counts the ones with no usable
/// area, and keeps only the vertices that are still used.
fn clean(mesh: &Mesh) -> Cleaned {
    let mut triangles = Vec::with_capacity(mesh.triangles.len());
    let (mut dropped, mut slivers) = (0, 0);
    for &[a, b, c] in &mesh.triangles {
        if a == b || b == c || c == a {
            dropped += 1;
            continue;
        }
        let [pa, pb, pc] = [a, b, c].map(|i| mesh.vertices[i as usize].map(f64::from));
        let (u, v, w) = (sub(pb, pa), sub(pc, pa), sub(pc, pb));
        let longest2 = dot(u, u).max(dot(v, v)).max(dot(w, w));
        if norm(cross(u, v)) <= DEGENERATE_RATIO * longest2 {
            slivers += 1;
        }
        triangles.push([a, b, c]);
    }

    let mut new_index = vec![u32::MAX; mesh.vertices.len()];
    let mut vertices = Vec::new();
    for corner in triangles.iter_mut().flatten() {
        let slot = &mut new_index[*corner as usize];
        if *slot == u32::MAX {
            *slot = vertices.len() as u32;
            vertices.push(mesh.vertices[*corner as usize]);
        }
        *corner = *slot;
    }
    // A file that has no digits to say how its numbers were rounded may have rounded them before it wrote
    // them: that is told by the numbers themselves.
    let lattice = precision::lattice_step(&vertices);
    Cleaned {
        mesh: Mesh {
            vertices,
            triangles,
            resolution: mesh.resolution.max(lattice),
            offset: mesh.offset,
        },
        dropped,
        slivers,
        lattice_only: mesh.resolution == 0.0 && lattice > 0.0,
    }
}

struct ShellVolume {
    volume: f64,
    is_flat: bool,
}

/// Signed volume of every shell, positive when its normals point outwards.
fn shell_volumes(mesh: &Mesh, topology: &Topology) -> Vec<ShellVolume> {
    // Measure from the centre of the model: the formula sums terms the size of
    // the cubed distance from the origin, which would cancel badly far away.
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for vertex in &mesh.vertices {
        for axis in 0..3 {
            let c = f64::from(vertex[axis]);
            min[axis] = min[axis].min(c);
            max[axis] = max[axis].max(c);
        }
    }
    let origin: [f64; 3] = std::array::from_fn(|i| (min[i] + max[i]) * 0.5);
    let size = norm(sub(max, min));

    let mut sums = vec![0.0; topology.shells];
    for (index, &[a, b, c]) in mesh.triangles.iter().enumerate() {
        let corner = |i: u32| sub(mesh.vertices[i as usize].map(f64::from), origin);
        sums[topology.shell_of[index] as usize] += dot(corner(a), cross(corner(b), corner(c)));
    }
    sums.into_iter()
        .map(|six_volumes| {
            let volume = six_volumes / 6.0;
            ShellVolume {
                volume,
                is_flat: volume.abs() <= FLAT_VOLUME * size.powi(3),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {

    /// The faces and the largest deviation that a text file with `digits` significant digits
    /// comes to, and what the same numbers come to when nobody has counted the digits (that is
    /// what a binary file of them gets).
    fn faces_with_and_without_the_digits(
        triangles: &[crate::testutil::Tri],
        digits: usize,
    ) -> ((usize, f64), (usize, f64)) {
        use crate::convert::load_as;
        use crate::testutil::{TempFile, rounded_ascii_stl};
        let text = rounded_ascii_stl(triangles, digits);
        let file = TempFile::new("part.stl", text.as_bytes());
        let mut model = load_as(file.path(), crate::InputFormat::Stl).unwrap();
        assert!(model.mesh.resolution > 0.0, "the digits were counted");
        let with = prepare(&model).unwrap().brep(true, true, true).unwrap();
        model.mesh.resolution = 0.0;
        let without = prepare(&model).unwrap().brep(true, true, true).unwrap();
        (
            (with.faces.len(), with.max_distance),
            (without.faces.len(), without.max_distance),
        )
    }

    #[test]
    fn the_digits_of_a_text_file_never_make_the_result_worse() {
        use crate::testutil::{polygon, prism, uv_sphere};
        // A round prism of 360 sides written with three significant digits: the coarser
        // tolerance finds fewer regions, but what is built from them is more faces than
        // the exact tolerance gives (402 against 270) and moves the vertices by 0.14.
        let round = prism(&polygon(360, 5.0, [0.0, 0.0], 0.0), 0.0, 10.0);
        let (with, without) = faces_with_and_without_the_digits(&round, 3);
        assert!(with.0 <= without.0, "{with:?} against {without:?}");
        // A fine sphere has no flat face to find: merging the facets of 3 degrees into
        // polygons halves the faces and moves the vertices by 40 times the exact
        // tolerance, far more than the rounding of the numbers: nothing is gained.
        let sphere = uv_sphere(40, 60, 10.0);
        let (with, without) = faces_with_and_without_the_digits(&sphere, 5);
        assert!(
            with.1 <= 3.0 * without.1.max(1.0e-4),
            "{with:?} against {without:?}"
        );
    }

    #[test]
    fn a_text_file_written_with_few_digits_still_comes_to_its_six_faces() {
        use crate::convert::load_as;
        use crate::testutil::{TempFile, rounded_ascii_stl, tilted_cube};
        // Five significant digits split every face of a tilted cube in two, to the
        // precision of an f32; the tolerance that follows the digits puts them together.
        let text = rounded_ascii_stl(&tilted_cube(), 5);
        let file = TempFile::new("cube.stl", text.as_bytes());
        let model = load_as(file.path(), crate::InputFormat::Stl).unwrap();
        assert!(model.mesh.resolution > 0.0);
        let solid = prepare(&model).unwrap();
        assert_eq!(solid.brep(true, true, true).unwrap().faces.len(), 6);
    }
    #[test]
    fn fitting_leaves_fewer_faces_and_declares_no_more_than_the_search_without_it() {
        use crate::testutil::{
            Tri, counterbore_beside_countersink, pin_with_cross_hole, rounded_box, rounded_sector,
            turned, uv_sphere,
        };
        let skew = |t: Vec<Tri>| turned(&t, [0.4, -0.7, 1.1], [35.0, -20.0, 15.0]);
        let sector = || rounded_sector((20.0, std::f64::consts::FRAC_PI_2, 10.0), 1.0, (36, 24));
        let sink = |noise: f64| {
            turned(
                &counterbore_beside_countersink(noise),
                [0.0; 3],
                [150.0, -150.0, 5.0],
            )
        };
        let parts: Vec<(&str, Vec<Tri>)> = vec![
            ("rounded box", rounded_box((40.0, 30.0, 20.0), 4.0, 8)),
            (
                "rounded box, turned",
                skew(rounded_box((40.0, 30.0, 20.0), 4.0, 8)),
            ),
            ("sector", sector()),
            ("sector, turned", skew(sector())),
            ("countersink", sink(4e-4)),
            ("countersink off its surfaces", sink(2e-3)),
            (
                "octagonal hole",
                pin_with_cross_hole(6.0, 30.0, 2.5, 15.0, 96, 8, true),
            ),
            ("sphere", uv_sphere(40, 60, 10.0)),
        ];
        let declared = |b: &Brep| b.deviation.max(crate::step::edge_mismatch(b));
        let mut found = Vec::new();
        for (name, part) in parts {
            let solid = prepare(&model_of(&part)).unwrap();
            let plain = solid.brep_chords(true, true, true, true, false).unwrap();
            let fitted = solid.brep_chords(true, true, true, true, true).unwrap();
            assert!(
                fitted.faces.len() <= plain.faces.len(),
                "{name}: {} faces against {}",
                fitted.faces.len(),
                plain.faces.len()
            );
            let noise = planar::tolerance(&solid.mesh);
            assert!(
                declared(&fitted) <= declared(&plain).max(noise),
                "{name}: {:e} against {:e}",
                declared(&fitted),
                declared(&plain)
            );
            assert!(
                fitted.max_distance <= plain.max_distance.max(noise),
                "{name}: a vertex {:e} from the result against {:e}",
                fitted.max_distance,
                plain.max_distance
            );
            if fitted.fitted {
                found.push((name, plain.faces.len(), fitted.faces.len()));
            }
        }
        // It is not always the search without fitting that is kept: the flat walls of the octagonal
        // hole leave the round pin round them with no circle to be found from.
        assert!(
            matches!(found[..], [("octagonal hole", plain, fitted)] if fitted < plain),
            "{found:?}"
        );
    }

    use super::*;
    use crate::analyze;
    use crate::testutil::{Tri, cube, model_of, unit_cube};

    /// A pin with a hemisphere on it, turned about a skew axis and moved along x (and a little
    /// along y) to `x`, as an exporter far from the origin writes it: the rows of the dome next
    /// to the cylinder leave a thin triangle above every other facet, flat with the facet to
    /// within 4e-5 and no closer, which is the geometry of the mesh and not noise.
    fn turned_pin_with_slivers_at(x: f64) -> Vec<Tri> {
        use crate::testutil::{pin_with_sliver_dome, turned};
        let pin = pin_with_sliver_dome(96, 5.0, 20.0, 12, 4e-5, &|k| k % 2 == 0);
        turned(&pin, [0.3, -0.5, 0.9], [x, 0.1 * x, 2.0])
    }

    #[test]
    fn a_part_with_slivers_at_its_fillets_comes_to_the_same_faces_wherever_it_sits() {
        // The sliver was held to half of the tolerance, which grows with the distance from the
        // origin: at 200 mm that is 4.9e-5, the sliver was taken into the facet beside it and a
        // pin of three faces (the base, the cylinder and the dome) came to 2,258 flat ones.
        for x in [0.0, 100.0, 200.0] {
            let model = model_of(&turned_pin_with_slivers_at(x));
            let brep = prepare(&model).unwrap().brep(true, true, true).unwrap();
            assert_eq!(
                (
                    brep.faces.len(),
                    brep.planar_faces,
                    brep.cylindrical_faces,
                    brep.spherical_faces
                ),
                (3, 1, 1, 1),
                "at x = {x}"
            );
        }
    }

    /// The faces, cylinders and spheres of a part, and the step its numbers were taken to lie on.
    fn faces_of(triangles: &[Tri]) -> ((usize, usize, usize), f64, bool) {
        let solid = prepare(&model_of(triangles)).unwrap();
        let brep = solid.brep(true, true, true).unwrap();
        (
            (
                brep.faces.len(),
                brep.cylindrical_faces,
                brep.spherical_faces,
            ),
            solid.mesh.resolution,
            solid.lattice_only,
        )
    }

    #[test]
    fn a_part_whose_numbers_were_rounded_to_a_micrometre_comes_to_its_faces() {
        use crate::testutil::{quantised, rounded_box};
        // A box 40 by 30 by 20 with every edge rounded, written by a program that rounded its numbers to a
        // micrometre first: every vertex is off the surface it came from by up to 5e-4 on each axis and
        // none of the 12 cylinders and 8 spheres is found with a tolerance of 2e-5 (1,302 flat faces).
        let part = rounded_box((40.0, 30.0, 20.0), 4.0, 12);
        assert_eq!(faces_of(&part), ((26, 12, 8), 0.0, false));
        // The numbers say so themselves: all of them lie on a lattice of a thousandth.
        let ((faces, cylinders, spheres), step, lattice) = faces_of(&quantised(&part, 1e-3));
        assert_eq!((step, lattice), (1e-3, true));
        assert_eq!((faces, cylinders, spheres), (26, 12, 8));
        // The same at half a micrometre and at two.
        assert_eq!(faces_of(&quantised(&part, 5e-4)).0, (26, 12, 8));
        assert_eq!(faces_of(&quantised(&part, 2e-3)).0, (26, 12, 8));
    }

    #[test]
    fn a_mesh_that_is_not_on_a_lattice_is_left_as_it_is() {
        use crate::testutil::{rounded_box, turned};
        // Not rounded: no lattice, no step, whatever the position.
        let part = turned(
            &rounded_box((40.0, 30.0, 20.0), 4.0, 12),
            [0.3, -0.5, 0.9],
            [100.0, -50.0, 30.0],
        );
        assert_eq!(faces_of(&part), ((26, 12, 8), 0.0, false));
        // The digits of a text file are not mistaken for a lattice: its step is the file's.
        let text = crate::testutil::rounded_ascii_stl(&rounded_box((40.0, 30.0, 20.0), 4.0, 12), 5);
        let file = crate::testutil::TempFile::new("box.stl", text.as_bytes());
        let model = crate::convert::load_as(file.path(), crate::InputFormat::Stl).unwrap();
        let solid = prepare(&model).unwrap();
        assert!(!solid.lattice_only, "{}", solid.mesh.resolution);
    }

    #[test]
    fn a_big_mesh_on_a_lattice_is_not_searched_twice_but_a_text_file_always_is() {
        assert!(second_look(false, 10_000_000));
        assert!(second_look(true, 60_000));
        assert!(!second_look(true, 225_154)); // the model A
    }

    fn reasons(model: &LoadedModel) -> String {
        match prepare(model) {
            Err(Error::Unsuitable(r)) => r
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" | "),
            other => panic!("expected the model to be refused, got {other:?}"),
        }
    }

    #[test]
    fn a_valid_cube_is_accepted_as_it_is() {
        let model = model_of(&unit_cube());
        let solid = prepare(&model).unwrap();
        assert_eq!((solid.shells(), solid.edges()), (1, 18));
        assert!(!solid.flipped);
        assert_eq!(solid.dropped_triangles, 0);
        assert!(blockers(&model).is_empty());
    }

    #[test]
    fn a_model_that_is_entirely_inside_out_is_turned_around() {
        let solid = prepare(&model_of(&cube([0.0; 3], 2.0, true))).unwrap();
        assert!(solid.flipped);
        let report = analyze(&solid.mesh);
        assert!(report.is_valid_solid());
        assert!((report.signed_volume - 8.0).abs() < 1e-9);
    }

    #[test]
    fn several_outward_pieces_are_several_shells() {
        let mut triangles = cube([0.0; 3], 1.0, false);
        triangles.extend(cube([5.0, 0.0, 0.0], 1.0, false));
        let solid = prepare(&model_of(&triangles)).unwrap();
        assert_eq!((solid.shells(), solid.flipped), (2, false));
    }

    #[test]
    fn several_pieces_that_are_all_inside_out_are_all_turned() {
        let mut triangles = cube([0.0; 3], 1.0, true);
        triangles.extend(cube([5.0, 0.0, 0.0], 1.0, true));
        let solid = prepare(&model_of(&triangles)).unwrap();
        assert!(solid.flipped);
        assert!(analyze(&solid.mesh).signed_volume > 1.9);
    }

    #[test]
    fn a_cavity_is_a_void_of_the_solid_around_it() {
        let mut triangles = cube([0.0; 3], 10.0, false);
        triangles.extend(cube([3.0, 3.0, 3.0], 3.0, true)); // hollow inside
        let model = model_of(&triangles);
        assert!(blockers(&model).is_empty());
        let solid = prepare(&model).unwrap();
        assert_eq!((solid.shells(), solid.solids(), solid.voids()), (2, 1, 1));
        assert!(!solid.flipped);
        assert_eq!(solid.roles, [Role::Solid, Role::Void { of: 0 }]);
    }

    #[test]
    fn a_piece_that_faces_inwards_and_is_in_no_solid_is_still_refused() {
        let mut triangles = cube([0.0; 3], 10.0, false);
        triangles.extend(cube([30.0, 0.0, 0.0], 3.0, true)); // a flipped part beside it
        let message = reasons(&model_of(&triangles));
        assert!(message.contains("not a cavity of any solid"), "{message}");
        assert!(!message.contains("cavities"), "{message}");
    }

    #[test]
    fn a_cavity_that_crosses_the_wall_is_refused_with_the_reason() {
        let mut triangles = cube([0.0; 3], 10.0, false);
        triangles.extend(cube([6.0, 3.0, 3.0], 8.0, true)); // half in, half out
        let message = reasons(&model_of(&triangles));
        assert!(message.contains("boolean"), "{message}");
    }

    #[test]
    fn solids_and_cavities_are_counted_apart() {
        // a hollow part with a ball in the cavity, and a separate piece beside it
        let mut triangles = cube([0.0; 3], 40.0, false);
        triangles.extend(cube([5.0; 3], 30.0, true));
        triangles.extend(cube([12.0; 3], 10.0, false));
        triangles.extend(cube([60.0, 0.0, 0.0], 5.0, false));
        let solid = prepare(&model_of(&triangles)).unwrap();
        assert_eq!((solid.shells(), solid.solids(), solid.voids()), (4, 3, 1));
    }

    #[test]
    fn a_surface_with_holes_is_refused_with_the_reason() {
        let mut triangles = unit_cube();
        triangles.truncate(10);
        let message = reasons(&model_of(&triangles));
        assert!(message.contains("holes"), "{message}");
    }

    #[test]
    fn flipped_triangles_are_refused() {
        let mut triangles = unit_cube();
        triangles[0] = [triangles[0][0], triangles[0][2], triangles[0][1]];
        assert!(reasons(&model_of(&triangles)).contains("flipped"));
    }

    #[test]
    fn non_manifold_edges_are_refused() {
        let triangles: [Tri; 3] = [
            [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            [[0., 0., 0.], [1., 0., 0.], [0., -1., 0.]],
            [[0., 0., 0.], [1., 0., 0.], [0., 0., 1.]],
        ];
        assert!(reasons(&model_of(&triangles)).contains("non-manifold"));
    }

    #[test]
    fn triangles_with_no_area_are_refused() {
        let mut triangles = unit_cube();
        triangles.push([[20., 0., 0.], [21., 0., 0.], [22., 0., 0.]]);
        assert!(reasons(&model_of(&triangles)).contains("degenerate"));
    }

    #[test]
    fn triangles_that_collapsed_to_a_line_are_simply_left_out() {
        let mut triangles = unit_cube();
        triangles.push([[9., 9., 9.], [9., 9., 9.], [10., 9., 9.]]);
        let model = model_of(&triangles);
        assert_eq!(model.mesh.vertex_count(), 10); // two vertices only the collapsed triangle uses
        let solid = prepare(&model).unwrap();
        assert_eq!(solid.dropped_triangles, 1);
        assert_eq!(
            solid.mesh.vertex_count(),
            8,
            "unused vertices must not be exported"
        );
        assert_eq!(solid.mesh.triangle_count(), 12);
    }

    #[test]
    fn an_empty_model_is_refused() {
        let model = model_of(&[]);
        assert!(reasons(&model).contains("no usable triangles"));
    }

    #[test]
    fn the_reasons_are_listed_in_the_error_message() {
        let mut triangles = unit_cube();
        triangles.truncate(10);
        let error = prepare(&model_of(&triangles)).unwrap_err();
        let text = error.to_string();
        assert!(
            text.starts_with("this model cannot be exported as a solid yet:\n  - "),
            "{text}"
        );
    }

    #[test]
    fn the_reasons_are_data_a_user_interface_can_word_itself() {
        let mut open = unit_cube();
        open.truncate(10);
        assert_eq!(blockers(&model_of(&open)), [Blocker::BoundaryEdges(4)]);

        let mut flipped = cube([0.0; 3], 10.0, false);
        flipped.extend(cube([30.0, 0.0, 0.0], 3.0, true));
        assert_eq!(
            blockers(&model_of(&flipped)),
            [Blocker::InwardShells {
                inward: 1,
                total: 2
            }]
        );
        assert_eq!(blockers(&model_of(&[])), [Blocker::NoTriangles]);
        assert!(blockers(&model_of(&unit_cube())).is_empty());
    }

    #[test]
    fn each_reason_reads_as_the_english_sentence_the_command_line_prints() {
        assert!(
            Blocker::BoundaryEdges(4)
                .to_string()
                .starts_with("4 boundary edges")
        );
        assert!(
            Blocker::InwardShells {
                inward: 1,
                total: 2
            }
            .to_string()
            .starts_with("1 of 2 shells face inwards")
        );
        assert!(
            Blocker::FlatShells { flat: 1, total: 3 }
                .to_string()
                .starts_with("1 of 3 shells are flat")
        );
        assert_eq!(
            Blocker::NoTriangles.to_string(),
            "the model has no usable triangles"
        );
        assert_eq!(Blocker::Topology("x".into()).to_string(), "x");
    }
}
