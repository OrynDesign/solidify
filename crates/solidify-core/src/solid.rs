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

/// What fitting may add to what the search without it declares, in boundary shares of the size of the
/// part (`precision::BOUNDARY_RELATIVE`: the most a corner on an edge may be off its surface), and never
/// less. A clean CAD mesh declares a few millionths of its size, and every face that fitting finds
/// there ends in chords that sag by a thousandth of a millimetre: refused, they leave the part in
/// triangles. The floor is what the search without fitting lets a chord be off, twice the boundary limit
/// (`chords::CHORD_CAP_OVER_BOUNDARY`), so that a face found by fitting is judged as any other and not
/// tighter; the base of the chords of those faces rises with it (`chord_base`: the wide build of them is
/// given up whole when it declares more than that). One share, the first value (the knee of 27 cylinders of
/// nine parts that a curved surface cuts), sent back whole the fillets that meet along chords that sag by
/// 1.7 to 2 shares. Of the 46 parts of the truth bench eleven change at the medium mesh, all by fewer
/// faces (0.9 to 47%: the part-33 2,036 against 1,322); of the 33 models of the dev corpus five, three
/// by 4.5 to 14% fewer and two by 2.7 and 7% more (thin faces that the larger declared deviation sends back);
/// of the seven real models the model E, by 0.25% more. It declares at most four times this, 2.6e-4 of the
/// size, where the rule of the project stops at 3e-4.
pub(crate) const FIT_BUDGET_SHARES: f64 = crate::chords::CHORD_CAP_OVER_BOUNDARY;

/// What fitting was let add before [`FIT_BUDGET_SHARES`] was the cap of a chord: one share. `--nurbs`, which is
/// opt-in and judged on files of its own, takes the faces found with it where the normal budget does not leave
/// clearly fewer faces (see [`crate::analyse_for_nurbs`]).
pub(crate) const FIT_BUDGET_SHARES_NURBS: f64 = 1.0;

/// How far fitting may put anything of a face from its surface: what the search without it has (`base`,
/// the largest of its deviations) or the tolerance, or the floor of `shares` ([`FIT_BUDGET_SHARES`]) for a part of this
/// `size`: the largest of them, never their sum.
fn fit_budget(base: f64, tolerance: f64, size: f64, shares: f64) -> f64 {
    let floor = shares * precision::BOUNDARY_RELATIVE * size;
    base.max(tolerance).max(floor)
}

/// How much more volume error the curved faces of a search with fitting may have than those of the search
/// without it, in shares of the volume of the part (see [`brep::Brep::chord_volumes`]). A recognised face
/// is the exact surface and the mesh is flat facets inscribed in it, so the file is not the volume of the
/// mesh by what lies between them, and the check of the project allows 1e-3 of it. Fitting frees the rim
/// that no wall could end against, and the walls it frees are as coarse as the mesh: a part whose search
/// without fitting is 3.3e-4 below its volume came out 1.1e-3 above it, with three free-form walls. Half
/// of the allowance: the faces that add the most go back to triangles until the rest are within it, and
/// a result that is not within it then is left to the search without fitting.
const FIT_CHORD_SHARE: f64 = 5e-4;

/// May a search with fitting, whose curved faces move the volume of the part by `found` (signed: a hole takes
/// from it), stay beside the search without it (`base`) and a share of the `volume`?
fn chords_allowed(found: f64, base: f64, volume: f64) -> bool {
    found.abs() <= base.abs() + FIT_CHORD_SHARE * volume.abs()
}

/// The volume of the part: what the signed volumes of the triangles add up to (a cavity counts against it).
fn mesh_volume(mesh: &Mesh) -> f64 {
    let at = |v: u32| mesh.vertices[v as usize].map(f64::from);
    mesh.triangles
        .iter()
        .map(|&[a, b, c]| dot(at(a), cross(at(b), at(c))) / 6.0)
        .sum()
}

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

/// A mesh with more triangles than this does not have the pieces of one surface that fitting found apart made one
/// (`exactly`, below): that is one more build of the faces and one made exact, each as long as the first, and it takes
/// few faces off a big file (the model E, 92,898 triangles: a fifth of its time for 50 faces of 72,180; of the four
/// files of the corpus above this size it helped one, by 2 faces of 954). It is the size of the second look at a
/// lattice, for the same reason: another pass over a mesh this big costs more than it brings back.
const MERGE_PASS_LIMIT: usize = LATTICE_PASS_LIMIT;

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
    /// What fitting may add, in boundary shares of the size of the part ([`FIT_BUDGET_SHARES`] or, for `--nurbs`, one share).
    pub(crate) fit_shares: f64,
    /// True when the faces are counted as `--nurbs` writes them (see [`Regions::patch_faces`]).
    pub(crate) patch_faces: bool,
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
        let mut brep = self.brep_all(
            merge_planes,
            cylinders,
            align,
            turn_cavities,
            (true, crate::fit::BY_DEFAULT),
        )?;
        brep.smooth_chords();
        Ok(brep)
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
        let mut brep = self.brep_all(merge_planes, cylinders, align, true, (chords, fit))?;
        if chords {
            brep.smooth_chords();
        }
        Ok(brep)
    }

    /// The faces before the runs of chords are smoothed ([`Brep::smooth_chords`]), which `brep_chords` does.
    pub(crate) fn brep_all(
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
        let build = |thin: Option<planar::Strips>, extend: bool| {
            build_faces(
                mesh,
                topology,
                merge_planes,
                cylinders,
                align,
                again,
                (chords, fit, self.fit_shares, self.patch_faces, thin, extend),
            )
        };
        // Fitting may take strips of tube along a short arc for tori (`strip_tori`). They are faces that fitting cannot
        // judge from the strip alone, and one that `brep` gives back leaves a chain of faces beside it given back too: where
        // one of them is no face in the result, the file is built again without them, and kept only where it has fewer faces
        // for them and declares no more. Where the faces are counted by patches (`--nurbs`) a patch of loose triangles is one
        // face as a torus is, and a strip that takes a few triangles off a patch leaves the rest of it in pieces: no strips.
        let with_strips = |extend: bool| {
            let strips = planar::Strips::default();
            let with = build((!self.patch_faces).then(|| strips.clone()), extend);
            let taken = std::mem::take(&mut *strips.lock().unwrap_or_else(|e| e.into_inner()));
            match with {
                Ok(with) if lost_strips(&with, &taken) == 0 => Ok(with),
                with if taken.is_empty() => with,
                with => match (with, build(None, extend)) {
                    (Ok(with), Ok(without)) => {
                        Ok(fewer_faces(with, without, mesh, self.fit_shares))
                    }
                    (Ok(only), Err(_)) | (Err(_), Ok(only)) => Ok(only),
                    (Err(error), Err(_)) => Err(error),
                },
            }
        };
        let mut brep = with_strips(true)?;
        // A search that was given more work finds the surfaces it ranks last: its file, with the strips it kept, is kept
        // where it is clearly better than the one without.
        if brep.extended
            && let Ok(plain) = with_strips(false)
            && !extension_pays(&brep, &plain, planar::size_of(mesh))
        {
            brep = plain;
        }
        brep.roles.clone_from(&self.roles);
        Ok(brep)
    }

    /// [`Solid::brep_chords`] with the pieces of one cylinder or cone that were found apart given one surface
    /// ([`Brep::unify_pieces`]) and the faces where the file puts them: a mesh that was read about a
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
        brep.unify_pieces(&self.mesh);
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

/// How many of the strips of tube that fitting took for tori (`Regions::thin_tori`, the triangles of each) are no face on a
/// torus in `brep`: half or more of their triangles are loose, or on another surface.
fn lost_strips(brep: &Brep, strips: &[Vec<u32>]) -> usize {
    let on_torus = |t: u32| {
        let face = &brep.faces[brep.triangle_face[t as usize] as usize];
        face.merged
            && matches!(face.surface, brep::Surface::Curved(k)
                if brep.curved[k as usize].kind() == crate::curved::Kind::Torus)
    };
    let lost =
        |strip: &&Vec<u32>| strip.iter().filter(|&&t| on_torus(t)).count() * 2 <= strip.len();
    strips.iter().filter(lost).count()
}

/// The file `with` something that `without` has none of (see [`Solid::brep_all`]), where it has fewer faces and keeps within
/// what fitting may add to what the file without it declares and to how far a vertex is from the result, as the faces that
/// fitting finds do (`fit_budget` in `build_faces`); `without` otherwise.
fn fewer_faces(with: Brep, without: Brep, mesh: &Mesh, shares: f64) -> Brep {
    let (tolerance, size) = (planar::tolerance(mesh), planar::size_of(mesh));
    let declared = |b: &Brep| b.deviation.max(edge_mismatch(b));
    if with.faces.len() < without.faces.len()
        && declared(&with) <= fit_budget(declared(&without), tolerance, size, shares)
        && with.max_distance <= fit_budget(without.max_distance, tolerance, size, shares)
    {
        with
    } else {
        without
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
    (chords, fit, fit_shares, patch_faces, thin, extend): (
        bool,
        bool,
        f64,
        bool,
        Option<planar::Strips>,
        bool,
    ),
) -> std::result::Result<Brep, String> {
    let recognise = |grown: &Regions, fit: bool, seen: &shapes::Seen| {
        let mut regions = grown.clone();
        // What the clones of regions share is what builds of them find: a search has its own.
        (regions.floor_found, regions.extended) = Default::default();
        regions.chords = chords;
        regions.fit = fit;
        regions.patch_faces = patch_faces;
        regions.thin_tori.clone_from(&thin);
        regions.extend = extend && !patch_faces;
        if cylinders {
            shapes::find_with(mesh, topology, &mut regions, seen);
        }
        regions
    };
    // The search without fitting, and with it where there is something for it to look at: from the same flat regions, and
    // what it finds in them is not looked for twice.
    let look = |tolerance: f64| {
        let grown = planar::grow_at(mesh, topology, tolerance);
        let seen = shapes::Seen::default();
        let plain = recognise(&grown, false, &seen);
        let fitted = (fit && chords && cylinders && crate::fit::worth_trying(&plain))
            .then(|| recognise(&grown, true, &seen))
            .filter(|fitted| fitted.faces() < plain.faces());
        Looked { plain, fitted }
    };
    let aligned = |mut regions: Regions| {
        if merge_planes && align {
            regular::align(mesh, &mut regions);
        }
        regions
    };
    // Fitting adds faces and no uncertainty: the faces it finds are kept where they leave fewer faces than
    // the search without it, and each of them where nothing about it is off the surfaces beside it by
    // more than what that result declares (`Regions::budget`: or a tolerance, which is noise). The regions
    // that made the faces go with them, to make the faces again, exact, once they are chosen.
    let finish = |looked: Looked| {
        let kept = aligned(looked.plain);
        let plain = brep::build(mesh, topology, kept.clone());
        let (Ok(base), Some(fitted)) = (&plain, looked.fitted) else {
            return (plain, kept);
        };
        let mut fitted = aligned(fitted);
        let size = planar::size_of(mesh);
        let budget = fit_budget(
            base.deviation.max(edge_mismatch(base)),
            fitted.tolerance,
            size,
            fit_shares,
        );
        let reach = fit_budget(base.max_distance, fitted.tolerance, size, fit_shares);
        (fitted.budget, fitted.reach) = (budget, reach);
        // The wide build of these faces is kept while it declares no more than the base of its chords: what fitting
        // may add, or it is given up whole for one chord that the budget lets through.
        fitted.chord_base *= fit_shares;
        let base_chords: f64 = base.chord_volumes(mesh).iter().sum();
        fitted.chord_budget = base_chords.abs() + FIT_CHORD_SHARE * mesh_volume(mesh).abs();
        let fewer = |regions: Regions| match brep::build(mesh, topology, regions.clone()) {
            Ok(found)
                if found.faces.len() < base.faces.len()
                    && found.deviation.max(edge_mismatch(&found)) <= budget
                    && found.max_distance <= reach
                    && chords_allowed(
                        found.chord_volumes(mesh).iter().sum(),
                        base_chords,
                        mesh_volume(mesh),
                    ) =>
            {
                Some((found, regions))
            }
            _ => None,
        };
        // The units that the search took into a face wide (`Regions::wide_units`) stay where the file has fewer faces
        // with them than without: they put the corners and the chords of the face off its surface by more, which the
        // thin faces of the file may pay for.
        let narrow = (!fitted.wide_units.is_empty())
            .then(|| {
                let mut narrow = fitted.clone();
                let units = std::mem::take(&mut narrow.wide_units);
                narrow.demote_units(&units);
                narrow.wide.clear();
                narrow
            })
            .and_then(fewer);
        match (narrow, fewer(fitted)) {
            (Some((found, _)), Some((wide, regions))) if wide.faces.len() < found.faces.len() => {
                (Ok(wide), regions)
            }
            (Some((found, regions)), _) | (None, Some((found, regions))) => (Ok(found), regions),
            (None, None) => (plain, kept),
        }
    };
    let exactly = |(made, regions): (std::result::Result<Brep, String>, Regions)| {
        made.map(|plain| {
            let exact = brep::made_exact(mesh, topology, regions.clone(), plain);
            if !regions.fit || !merge_pass(mesh.triangles.len()) {
                return exact;
            }
            // The same with the neighbouring pieces of one surface that fitting found apart made one
            // ([`crate::fit::merge_fragments`]), built and made exact like the rest: kept where that leaves fewer
            // faces and declares no more uncertainty, nor takes any vertex farther from the result, than the file
            // without it (a hundredth is rounding, as in `brep::made_exact`).
            let mut merged = regions;
            if crate::fit::merge_fragments(mesh, topology, &mut merged) == 0 {
                return exact;
            }
            let merged = aligned(merged);
            let Ok(built) = brep::build(mesh, topology, merged.clone()) else {
                return exact;
            };
            let joined = brep::made_exact(mesh, topology, merged.clone(), built);
            let chords: f64 = joined.chord_volumes(mesh).iter().sum();
            let declared = |b: &Brep| b.deviation.max(edge_mismatch(b));
            if joined.faces.len() < exact.faces.len()
                && declared(&joined) <= (1.01 * declared(&exact)).max(merged.noise)
                && joined.max_distance <= (1.01 * exact.max_distance).max(merged.noise)
                && chords.abs() <= merged.chord_budget
            {
                joined
            } else {
                exact
            }
        })
    };
    if !merge_planes {
        return brep::build(mesh, topology, Regions::none(mesh.triangles.len()));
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
        return exactly(finish(exact));
    };
    // ...and it is kept only if what is built from it is clearly fewer faces and none
    // of the vertices is farther from them than the tolerance allows: the regions of a
    // fine curved mesh, or of a file rounded more coarsely than the cap, count fewer
    // and still build into more faces, or into faces that are far from the mesh.
    exactly(match (finish(exact), finish(coarse)) {
        ((Ok(exact), _), (Ok(coarse), rounded))
            if (coarse.faces.len() as f64) <= planar::MIN_GAIN * exact.faces.len() as f64
                && coarse.max_distance <= tolerance =>
        {
            (Ok(coarse), rounded)
        }
        ((Ok(exact), regions), _) => (Ok(exact), regions),
        (_, (Ok(coarse), rounded)) => (Ok(coarse), rounded),
        ((Err(error), regions), (Err(_), _)) => (Err(error), regions),
    })
}

/// Is it worth looking again at a mesh with the tolerance of its rounded numbers? Always when the digits
/// of a text file say so; for a mesh whose numbers lie on a lattice only up to [`LATTICE_PASS_LIMIT`]
/// triangles.
fn second_look(lattice_only: bool, triangles: usize) -> bool {
    !lattice_only || triangles <= LATTICE_PASS_LIMIT
}

/// The most faces that a file from a search given more work ([`crate::fit::EXTENSION`]) may have, as a share of those of the
/// file without it, to be kept: the surfaces of the extra work are the ones that the search ranks last (the tiny cones of
/// a fillet that a few facets make, of which one is off the mesh between its corners by more than the file declares), and
/// a gain of 1.3%, 3.5% and 4.1% in three files was no pay for them (a gain of 2.4% in another left a plane out of the box
/// of the mesh by 7.7e-5 mm); the least that was worth it, 19%.
const EXTENSION_GAIN: f64 = 0.95;

/// The most that a vertex of the mesh may be from the result, as a share of the size of the part: the rule of the project.
const DEVIATION_RULE: f64 = 3e-4;

/// Is the file of a search given more work (`extended`) to be kept against the one without (`plain`)? When it has clearly
/// fewer faces ([`EXTENSION_GAIN`]), no vertex of the mesh is farther from it than the rule of the project allows (making
/// the faces exact moved one by 5.5e-2 mm in a file whose faces were within 7e-4 before: `brep::made_exact` is judged by
/// what the file declares, and not by that distance), and it declares no more than the other, with the rounding that
/// `made_exact` allows ([`crate::contact::SLACK`]): fitting is kept only where it leaves no more uncertainty than the search
/// without it, and the surfaces of the extra work through corners that no mesh holds raised it (a cone that the kernel
/// could not mesh, in a file that declared 1.2 and 1.8 times what the other did).
fn extension_pays(extended: &Brep, plain: &Brep, size: f64) -> bool {
    extended.faces.len() as f64 <= EXTENSION_GAIN * plain.faces.len() as f64
        && extended.max_distance <= DEVIATION_RULE * size
        && brep::declared(extended) <= crate::contact::SLACK * brep::declared(plain)
}

/// Is it worth making one the pieces of a surface that fitting found apart in a mesh of this many triangles?
fn merge_pass(triangles: usize) -> bool {
    triangles <= MERGE_PASS_LIMIT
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
            fit_shares: FIT_BUDGET_SHARES,
            patch_faces: false,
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
                fit_shares: FIT_BUDGET_SHARES,
                patch_faces: false,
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
        fit_shares: FIT_BUDGET_SHARES,
        patch_faces: false,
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
    fn the_file_of_a_search_given_more_work_is_kept_only_where_it_is_clearly_better() {
        use crate::testutil::{model_of, uv_sphere};
        // A part with many faces, and the same file with fewer faces made up, and a vertex that moved.
        let solid = prepare(&model_of(&uv_sphere(8, 12, 10.0))).unwrap();
        let plain = solid.brep(true, true, true).unwrap();
        let faces = plain.faces.len();
        assert!(faces > 40, "{faces} faces");
        let size = planar::size_of(&solid.mesh);
        let with = |keep: usize, distance: f64| {
            let mut file = plain.clone();
            file.faces.truncate(keep);
            file.max_distance = distance;
            file
        };
        let pays = |file: &Brep| extension_pays(file, &plain, size);
        let near = DEVIATION_RULE * size / 2.0;
        // Clearly fewer faces within the rule of the project: kept.
        assert!(pays(&with(faces * 9 / 10, near)));
        // The same number of faces, or two in a hundred fewer: not worth the surfaces it adds.
        assert!(!pays(&with(faces, near)));
        assert!(!pays(&with(faces * 98 / 100, near)));
        // Many fewer faces, and a vertex of the mesh farther from them than the rule of the project allows: not kept.
        assert!(!pays(&with(faces / 2, 2.0 * DEVIATION_RULE * size)));
        // Many fewer faces that declare a twentieth more than the other (rounding): kept; a fifth more: not kept.
        let mut file = with(faces * 9 / 10, near);
        file.deviation = 1.04 * plain.deviation;
        assert!(pays(&file));
        file.deviation = 1.2 * brep::declared(&plain) + 1e-3;
        assert!(!pays(&file));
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
    fn a_finer_mesh_of_a_part_that_only_fitting_finds_comes_to_the_same_faces() {
        use crate::testutil::{rounded_sector, turned};
        // A sector with a rounded edge: the torus has no circle to be found from, only fitting finds it.
        // The same part at several tessellations, a tenth of the size and ten times the size, and turned about a
        // skew axis and moved: the same faces, planes, cylinders and tori.
        let faces = |refine: usize, scale: f64, placed: bool| {
            let flat = rounded_sector(
                (20.0 * scale, std::f64::consts::FRAC_PI_2, 10.0 * scale),
                scale,
                (9 * refine, 6 * refine),
            );
            let part = if placed {
                turned(
                    &flat,
                    [0.4, -0.7, 1.1],
                    [35.0 * scale, -20.0 * scale, 15.0 * scale],
                )
            } else {
                flat
            };
            let brep = prepare(&model_of(&part))
                .unwrap()
                .brep(true, true, true)
                .unwrap();
            (
                brep.faces.len(),
                brep.planar_faces,
                brep.cylindrical_faces,
                brep.toroidal_faces,
            )
        };
        // 108 by 72 facets, a tenth of the size, ten times the size, turned and moved; and 144 by 96 (27,000
        // triangles), turned or not. (Ten times the size at fewer facets than these is not found, with or
        // without the fitting: the limits that are in millimetres and not in the data say it.)
        let first = faces(12, 1.0, false);
        assert_eq!(first.3, 1, "the torus: {first:?}");
        let cases = [
            (12, 0.1, false),
            (12, 10.0, false),
            (12, 1.0, true),
            (16, 1.0, false),
            (16, 1.0, true),
        ];
        for (refine, scale, placed) in cases {
            assert_eq!(
                faces(refine, scale, placed),
                first,
                "{refine}x, scale {scale}, placed {placed}"
            );
        }
    }

    #[test]
    fn what_fitting_may_add_is_the_largest_of_three_and_follows_the_size_of_the_part() {
        let share = FIT_BUDGET_SHARES * precision::BOUNDARY_RELATIVE;
        // A clean part declares almost nothing: the floor of its size is the budget.
        assert_eq!(
            fit_budget(1e-6, 1e-6, 40.0, FIT_BUDGET_SHARES),
            share * 40.0
        );
        // Ten times the part, ten times the floor (what is absolute here would make a small part
        // and a large one different parts).
        assert!(
            (fit_budget(1e-6, 1e-6, 400.0, FIT_BUDGET_SHARES)
                / fit_budget(1e-6, 1e-6, 40.0, FIT_BUDGET_SHARES)
                - 10.0)
                .abs()
                < 1e-12
        );
        // A result that declares more than the floor keeps what it declares: never a sum.
        assert_eq!(fit_budget(5e-3, 1e-6, 40.0, FIT_BUDGET_SHARES), 5e-3);
        assert_eq!(fit_budget(0.0, 5e-3, 40.0, FIT_BUDGET_SHARES), 5e-3);
    }

    #[test]
    fn a_noisy_part_comes_to_the_same_faces_at_any_size_and_one_beyond_the_limit_is_left_alone() {
        use crate::testutil::{Tri, counterbore_beside_countersink, turned};
        // The same counterbore and countersink with the corners of the cone off its surface by
        // `noise` (more than the planar tolerance), made `scale` times as large and moved far from
        // the origin: its size is 22 mm and 215 mm, and what its boundary may be off by (and so the
        // floor of the budget of fitting) is 7.1e-4 mm and 7.1e-3 mm.
        let part = |noise: f64, scale: f64| -> Vec<Tri> {
            let part: Vec<Tri> = counterbore_beside_countersink(noise)
                .iter()
                .map(|t| t.map(|p| p.map(|x| (f64::from(x) * scale) as f32)))
                .collect();
            turned(
                &part,
                [0.0; 3],
                [150.0 * scale, -150.0 * scale, 5.0 * scale],
            )
        };
        for scale in [1.0, 10.0] {
            let faces = |noise: f64| {
                let solid = prepare(&model_of(&part(noise, scale))).unwrap();
                let floor = planar::grow(&solid.mesh, &solid.topology).boundary_tolerance;
                let plain = solid.brep_chords(true, true, true, true, false).unwrap();
                let fitted = solid.brep_chords(true, true, true, true, true).unwrap();
                // Fitting never leaves more faces, and where it adds to what the search without
                // it declares it is within the floor.
                assert!(fitted.faces.len() <= plain.faces.len());
                let declared = |b: &Brep| b.deviation.max(edge_mismatch(b));
                assert!(declared(&fitted) <= declared(&plain).max(floor));
                fitted.faces.len()
            };
            // The same share of the size of the part either side of what the boundary may be off by:
            // within it the cone is found (seven faces), beyond it the corners are no corners of a
            // cone and every triangle is a face of its own, in the search with fitting as well.
            assert_eq!(faces(5.5e-4), 7, "scale {scale}");
            assert_eq!(faces(6.5e-4), 295, "scale {scale}");
        }
    }

    #[test]
    fn what_the_facets_leave_of_a_round_part_is_its_chord_volume_at_any_size_and_turn() {
        use crate::testutil::{holed_prism, polygon, prism, square_with_round_hole, turned};
        use std::f64::consts::PI;
        let area = |p: &[[f32; 2]]| {
            let n = p.len();
            (0..n)
                .map(|i| {
                    let (a, b) = (p[i].map(f64::from), p[(i + 1) % n].map(f64::from));
                    (a[0] * b[1] - a[1] * b[0]) / 2.0
                })
                .sum::<f64>()
        };
        for (scale, turn) in [(1.0, false), (0.1, false), (10.0, true), (0.1, true)] {
            let (radius, height) = (8.0 * scale, 15.0 * scale);
            let (outer, inner) = square_with_round_hole(20.0 * scale, 5, 6.0 * scale);
            // A pin of 20 facets, which the true cylinder is larger than, and a hole of 20, which it is
            // larger than as well: the part has more volume and less.
            let pin = polygon(20, radius, [0.0, 0.0], 0.3);
            let parts = [
                (
                    prism(&pin, 0.0, height as f32),
                    PI * radius * radius - area(&pin),
                ),
                (
                    holed_prism(&outer, &inner, 0.0, height as f32),
                    area(&inner) - PI * (6.0 * scale).powi(2),
                ),
            ];
            for (part, exact) in parts {
                let part = if turn {
                    turned(
                        &part,
                        [0.4, -0.7, 1.1],
                        [35.0 * scale, -20.0 * scale, 9.0 * scale],
                    )
                } else {
                    part
                };
                let solid = prepare(&model_of(&part)).unwrap();
                let brep = solid.brep_chords(true, true, true, true, false).unwrap();
                assert_eq!(brep.cylindrical_faces, 1, "scale {scale}, turned {turn}");
                let found: f64 = brep.chord_volumes(&solid.mesh).iter().sum();
                let exact = exact * height;
                assert!(
                    (found - exact).abs() <= 0.03 * exact.abs(),
                    "scale {scale}, turned {turn}: {found} against {exact}"
                );
                assert!(mesh_volume(&solid.mesh) > 0.0);
            }
        }
    }

    #[test]
    fn fitting_may_add_half_the_allowance_of_the_check_to_the_chords_at_any_size() {
        for scale in [0.1f64, 1.0, 10.0] {
            let cube = scale.powi(3);
            let allowed =
                |found: f64, base: f64| chords_allowed(found * cube, base * cube, 1000.0 * cube);
            // Nothing added, or less than 5e-4 of the volume (0.5 of 1000): allowed, a hole or not.
            assert!(allowed(-3.0, -3.0) && allowed(-3.4, -3.0) && allowed(3.4, -3.0));
            assert!(allowed(0.0, 2.0) && allowed(0.4, 0.0) && allowed(-0.4, 0.0));
            // More than that: refused, from the other side as well.
            assert!(!allowed(3.6, -3.0) && !allowed(-3.6, 3.0) && !allowed(-3.6, 0.0));
            assert!(!allowed(10.0, -2.4));
        }
    }

    #[test]
    fn two_cylinders_that_cross_are_the_same_faces_at_any_size_turn_and_mesh() {
        use crate::testutil::{Tri, pin_with_cross_hole, turned};
        // A pin and a hole across it: the wall of the hole is zigzag triangles between two saddle curves.
        let part = |scale: f64, turn: bool, nodes: usize| -> Vec<Tri> {
            let part: Vec<Tri> = pin_with_cross_hole(
                6.0 * scale,
                30.0 * scale,
                2.5 * scale,
                15.0 * scale,
                96,
                nodes,
                true,
            );
            if turn {
                turned(
                    &part,
                    [0.4, -0.7, 1.1],
                    [35.0 * scale, -20.0 * scale, 15.0 * scale],
                )
            } else {
                part
            }
        };
        for (scale, turn, nodes) in [
            (1.0, false, 48),
            (0.1, false, 48),
            (10.0, false, 48),
            (1.0, true, 48),
            (10.0, true, 96),
            (0.1, true, 24),
        ] {
            let solid = prepare(&model_of(&part(scale, turn, nodes))).unwrap();
            let fitted = solid.brep_chords(true, true, true, true, true).unwrap();
            assert_eq!(
                (fitted.faces.len(), fitted.cylindrical_faces),
                (4, 2),
                "scale {scale}, turned {turn}, {nodes} nodes"
            );
            let size = planar::size_of(&solid.mesh);
            assert!(fitted.deviation.max(edge_mismatch(&fitted)) <= 3e-4 * size);
        }
    }

    #[test]
    fn a_patch_of_a_cylinder_with_a_hole_in_it_is_one_face_with_an_inner_loop_at_any_size_turn_and_mesh()
     {
        use crate::brep::Surface;
        use crate::testutil::{Tri, pin_slab_with_window, turned};
        // The two patches of a pin that a slab of it has left, the one with a window in it: no loop of a patch goes round the
        // pin, so neither has a seam, and the rim of the window is a loop inside the outline. Both were given back to
        // triangles (the faces by the hundred); now each is one face of the cylinder, the window a hole in it: eleven faces
        // with the flat ones, two cylinders and one hole in a face, at every size and turn and at three meshes.
        for (columns, half, cut) in [(72, 3, 10), (96, 4, 14), (192, 8, 28)] {
            for (scale, angles, shift) in [
                (1.0, [0.0; 3], [0.0; 3]),
                (0.1, [0.0; 3], [0.0; 3]),
                (10.0, [0.0; 3], [0.0; 3]),
                (1.0, [0.4, -0.7, 1.1], [35.0, -20.0, 15.0]),
                (0.1, [-1.2, 0.3, 2.0], [-5.0, 60.0, 15.0]),
                (10.0, [1.3, 0.2, -2.1], [-5.0, 60.0, 15.0]),
            ] {
                let part = pin_slab_with_window(
                    (6.0 * scale, 30.0 * scale),
                    (columns, half, cut),
                    (10.0 * scale, 20.0 * scale),
                    4.0 * scale,
                );
                let part: Vec<Tri> = turned(&part, angles, shift.map(|x| x * scale));
                let solid = prepare(&model_of(&part)).unwrap();
                let brep = solid.brep(true, true, true).unwrap();
                let at = format!("{columns} columns, scale {scale}, turned {angles:?}");
                assert_eq!((brep.faces.len(), brep.cylindrical_faces), (11, 2), "{at}");
                let loops: Vec<u32> = brep
                    .faces
                    .iter()
                    .filter(|f| matches!(f.surface, Surface::Curved(_)))
                    .map(|f| f.loop_count)
                    .collect();
                assert!(loops == [1, 2] || loops == [2, 1], "{at}: {loops:?}");
                let size = planar::size_of(&solid.mesh);
                assert!(
                    brep.deviation.max(edge_mismatch(&brep)) <= 3e-4 * size,
                    "{at}"
                );
                // Where the faces are counted by patches (`--nurbs`) the patch with the window is left as it was: loose
                // triangles, and no face with a hole.
                let mut by_patches = prepare(&model_of(&part)).unwrap();
                by_patches.patch_faces = true;
                let brep = by_patches.brep(true, true, true).unwrap();
                assert!(
                    brep.faces.len() > 11 && brep.cylindrical_faces == 1,
                    "{at}: by patches"
                );
                assert!(
                    brep.faces
                        .iter()
                        .all(|f| !matches!(f.surface, Surface::Curved(_)) || f.loop_count == 1),
                    "{at}: by patches"
                );
            }
        }
    }

    #[test]
    fn a_pin_or_a_bore_with_a_cone_or_a_torus_or_another_pin_on_its_axis_comes_to_the_same_faces_at_any_size_turn_and_mesh()
     {
        use crate::testutil::{Tri, arc, revolution, turned};
        use std::f64::consts::{FRAC_PI_2, PI};
        let on_axis = |mut p: Vec<(f64, f64)>| {
            p.extend([(0.0, p[p.len() - 1].1), (0.0, p[0].1)]);
            p.dedup();
            p
        };
        let pin = || on_axis(vec![(5.0, 0.0), (5.0, 10.0)]);
        let chamfered = || on_axis(vec![(5.0, 0.0), (5.0, 9.0), (4.0, 10.0)]);
        let rounded = || {
            let mut p = vec![(5.0, 0.0)];
            p.extend(arc((3.5, 8.5), 1.5, 0.0, FRAC_PI_2, 6));
            on_axis(p)
        };
        // A disc with a bore through it: a cone at its mouth, or the mouth rounded.
        let countersunk = vec![
            (2.5, 0.0),
            (20.0, 0.0),
            (20.0, 10.0),
            (4.0, 10.0),
            (2.5, 8.5),
        ];
        let mut mouth_rounded = vec![(2.5, 0.0), (20.0, 0.0), (20.0, 10.0)];
        mouth_rounded.extend(arc((4.0, 8.5), 1.5, FRAC_PI_2, PI, 6));
        // (what it is, its profile, the faces of the whole file, its cylinders, cones, tori)
        let shapes = vec![
            ("a pin", vec![pin()], 3, (1, 0, 0)),
            ("a pin with a chamfer", vec![chamfered()], 4, (1, 1, 0)),
            ("a pin with a rounded edge", vec![rounded()], 4, (1, 0, 1)),
            ("a countersunk bore", vec![countersunk], 5, (2, 1, 0)),
            (
                "a bore with a rounded mouth",
                vec![mouth_rounded],
                5,
                (2, 0, 1),
            ),
            ("two pins on one axis", vec![pin(), pin()], 6, (2, 0, 0)),
        ];
        for (name, profiles, faces, (cylinders, cones, tori)) in shapes {
            for sides in [24, 48, 96] {
                for (scale, angles, shift) in [
                    (1.0, [0.0; 3], [0.0; 3]),
                    (0.1, [0.0; 3], [0.0; 3]),
                    (10.0, [0.0; 3], [0.0; 3]),
                    (1.0, [0.4, -0.7, 1.1], [35.0, -20.0, 15.0]),
                    (10.0, [1.3, 0.2, -2.1], [-5.0, 60.0, 15.0]),
                ] {
                    // The second pin is 14 above the first, the whole as large as `scale` says.
                    let part: Vec<Tri> = profiles
                        .iter()
                        .enumerate()
                        .flat_map(|(k, profile)| {
                            let lifted: Vec<(f64, f64)> = profile
                                .iter()
                                .map(|&(r, z)| (r, z + 14.0 * k as f64))
                                .collect();
                            revolution(&lifted, sides)
                        })
                        .map(|t| t.map(|p| p.map(|x| (f64::from(x) * scale) as f32)))
                        .collect();
                    let part = turned(&part, angles, shift.map(|x| x * scale));
                    let solid = prepare(&model_of(&part)).unwrap();
                    let brep = solid.brep(true, true, true).unwrap();
                    let at = format!("{name}, {sides} sides, scale {scale}, turned {angles:?}");
                    assert_eq!(brep.faces.len(), faces, "{at}");
                    assert_eq!(
                        (
                            brep.cylindrical_faces,
                            brep.conical_faces,
                            brep.toroidal_faces
                        ),
                        (cylinders, cones, tori),
                        "{at}"
                    );
                    let size = planar::size_of(&solid.mesh);
                    assert!(
                        brep.deviation.max(edge_mismatch(&brep)) <= 3e-4 * size,
                        "{at}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_pin_with_a_window_cut_in_its_wall_is_a_cylinder_with_a_hole_at_any_size_turn_and_mesh() {
        use crate::testutil::{Tri, pin_with_window, turned};
        // The wall goes all round the axis with a hole of four edges in it (two arcs and two lines): the loop of the hole is
        // no closed curve, and a face that goes all round with a hole like that was given up whole (231 and 455 flat faces).
        // One cylinder, the two ends, and the top, bottom, two sides and floor of the pocket.
        for (columns, half) in [(192, 16), (384, 32)] {
            for (scale, angles, shift) in [
                (1.0, [0.0; 3], [0.0; 3]),
                (0.1, [0.0; 3], [0.0; 3]),
                (10.0, [0.0; 3], [0.0; 3]),
                (1.0, [0.4, -0.7, 1.1], [35.0, -20.0, 15.0]),
                (10.0, [1.3, 0.2, -2.1], [-5.0, 60.0, 15.0]),
            ] {
                let part = pin_with_window(
                    (5.0 * scale, 10.0 * scale),
                    (columns, half),
                    (3.0 * scale, 7.0 * scale),
                    1.5 * scale,
                );
                let part: Vec<Tri> = turned(&part, angles, shift.map(|x| x * scale));
                let solid = prepare(&model_of(&part)).unwrap();
                let brep = solid.brep(true, true, true).unwrap();
                let at = format!("{columns} columns, scale {scale}, turned {angles:?}");
                assert_eq!((brep.faces.len(), brep.cylindrical_faces), (8, 1), "{at}");
                let size = planar::size_of(&solid.mesh);
                assert!(
                    brep.deviation.max(edge_mismatch(&brep)) <= 3e-4 * size,
                    "{at}"
                );
            }
        }
    }

    #[test]
    fn the_seam_of_a_cylinder_never_runs_along_an_edge_of_its_own_face_at_any_size_turn_and_mesh() {
        use crate::brep::{Oriented, Surface};
        use crate::testutil::{Tri, pin_with_bite, turned};
        // A pin with a wedge bitten out of its foot: the wall goes all round and its lower edge runs up round the bite, so the
        // circles start at a side of it, where that edge has two vertices on the line (the foot and the roof of the bite). A
        // seam from the one at the foot runs along the side over an edge of the face, a wire that crosses itself for
        // OpenCASCADE; from the one at the roof it goes up to the top circle and no further.
        for (columns, half) in [(96, 8), (192, 16)] {
            for (scale, angles, shift) in [
                (1.0, [0.0; 3], [0.0; 3]),
                (0.1, [0.0; 3], [0.0; 3]),
                (10.0, [0.0; 3], [0.0; 3]),
                (1.0, [0.4, -0.7, 1.1], [35.0, -20.0, 15.0]),
                (0.1, [-1.2, 0.3, 2.0], [-5.0, 60.0, 15.0]),
                (10.0, [1.3, 0.2, -2.1], [-5.0, 60.0, 15.0]),
                (1.0, [2.5, 1.0, 0.6], [3.0, 4.0, -7.0]),
                (10.0, [0.9, -2.2, 0.1], [35.0, -20.0, 15.0]),
            ] {
                let part = pin_with_bite((5.0 * scale, 10.0 * scale), (columns, half), 3.0 * scale);
                let part: Vec<Tri> = turned(&part, angles, shift.map(|x| x * scale));
                let solid = prepare(&model_of(&part)).unwrap();
                let brep = solid.brep(true, true, true).unwrap();
                let at = format!("{columns} columns, scale {scale}, turned {angles:?}");
                assert_eq!((brep.faces.len(), brep.cylindrical_faces), (6, 1), "{at}");
                let margin = 1e-3 * planar::size_of(&solid.mesh);
                for face in &brep.faces {
                    if !matches!(face.surface, Surface::Curved(_)) {
                        continue;
                    }
                    // The seam is the edge that the loops of the face run both ways.
                    let used: Vec<Oriented> = brep
                        .loops_of(face)
                        .iter()
                        .flat_map(|l| brep.edges_of(l))
                        .copied()
                        .collect();
                    let seam = used
                        .iter()
                        .find(|o| {
                            used.contains(&Oriented {
                                edge: o.edge,
                                forward: !o.forward,
                            })
                        })
                        .expect("the cylinder has a seam");
                    let [a, b] = brep.edges[seam.edge as usize].map(|v| brep.points[v as usize]);
                    let (line, length) = (sub(b, a), norm(sub(b, a)));
                    for v in used.iter().flat_map(|o| brep.edges[o.edge as usize]) {
                        let p = sub(brep.points[v as usize], a);
                        let along = dot(p, line) / length;
                        let off = norm(sub(p, line.map(|x| x * along / length)));
                        assert!(
                            off > margin || !(margin..length - margin).contains(&along),
                            "{at}: a vertex of the face is on its seam"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_seam_of_a_cylinder_leaves_two_vertices_at_one_azimuth_when_the_mesh_is_a_hair_off_the_start_of_its_circles()
     {
        use crate::brep::{Oriented, Surface};
        use crate::testutil::{Tri, pin_with_bite, turned};
        // The pin with a bite, turned about its axis by a few ten thousandths of a radian: the corners of the bite, where the
        // seam leaves the lower loop, are within a reach of where the circles start and not on it. A seam from there to the
        // circle at the top leans, and OpenCASCADE gives no triangles to a cone with a seam like that; the circles start where
        // the corners are, and the seam is the straight line of the surface (two ends at one azimuth to the last digits).
        for lean in [3e-5, 1e-4, 3e-4] {
            for scale in [0.1, 1.0, 10.0] {
                let part = pin_with_bite((5.0 * scale, 10.0 * scale), (96, 8), 3.0 * scale);
                let part: Vec<Tri> = turned(&part, [0.0, 0.0, lean], [0.0; 3]);
                let solid = prepare(&model_of(&part)).unwrap();
                let brep = solid.brep(true, true, true).unwrap();
                let at = format!("lean {lean}, scale {scale}");
                assert_eq!((brep.faces.len(), brep.cylindrical_faces), (6, 1), "{at}");
                for face in &brep.faces {
                    let Surface::Curved(k) = face.surface else {
                        continue;
                    };
                    let used: Vec<Oriented> = brep
                        .loops_of(face)
                        .iter()
                        .flat_map(|l| brep.edges_of(l))
                        .copied()
                        .collect();
                    let seam = used
                        .iter()
                        .find(|o| {
                            used.contains(&Oriented {
                                edge: o.edge,
                                forward: !o.forward,
                            })
                        })
                        .expect("the cylinder has a seam");
                    let surface = &brep.curved[k as usize];
                    let [a, b] = brep.edges[seam.edge as usize]
                        .map(|v| surface.angle(brep.points[v as usize]));
                    let apart = (a - b).rem_euclid(std::f64::consts::TAU);
                    assert!(
                        apart.min(std::f64::consts::TAU - apart) < 1e-9,
                        "{at}: the seam leans by {apart}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_wall_whose_loops_have_no_vertex_at_one_azimuth_is_one_face_with_its_seam_along_the_line_at_any_size_turn_and_mesh()
     {
        use crate::brep::{Oriented, Surface};
        use crate::testutil::{Tri, pin_with_two_bites, turned};
        // A pin with a wedge bitten out of its foot and another out of its head, a quarter turn apart or more: the wall goes all
        // round and its two loops run round the bites, with vertices at the sides of each and none at the same azimuth, so
        // that no turn of the start of the circles puts a vertex of both on the line, and a seam from one to the other would be a
        // chord. It was given back whole (the triangles of the wall by the hundred); now each loop that has none gets a vertex on
        // an arc where the line crosses it, and the seam is the straight line of the surface: nine faces, the wall one cylinder,
        // at every size and turn and at three meshes, with its seam at one azimuth.
        for (columns, half, apart) in [(96, 8, 24), (192, 16, 48), (96, 8, 40)] {
            for (scale, angles, shift) in [
                (1.0, [0.0; 3], [0.0; 3]),
                (0.1, [0.0; 3], [0.0; 3]),
                (10.0, [0.0; 3], [0.0; 3]),
                (1.0, [0.4, -0.7, 1.1], [35.0, -20.0, 15.0]),
                (0.1, [-1.2, 0.3, 2.0], [-5.0, 60.0, 15.0]),
                (10.0, [1.3, 0.2, -2.1], [-5.0, 60.0, 15.0]),
            ] {
                let part = pin_with_two_bites(
                    ((5.0 * scale, 5.0 * scale), 10.0 * scale),
                    (columns, half, apart),
                    3.0 * scale,
                );
                let part: Vec<Tri> = turned(&part, angles, shift.map(|x| x * scale));
                let solid = prepare(&model_of(&part)).unwrap();
                let brep = solid.brep(true, true, true).unwrap();
                let at = format!(
                    "{columns} columns, bites {apart} apart, scale {scale}, turned {angles:?}"
                );
                assert_eq!((brep.faces.len(), brep.cylindrical_faces), (9, 1), "{at}");
                let size = planar::size_of(&solid.mesh);
                assert!(
                    brep.deviation.max(edge_mismatch(&brep)) <= 3e-4 * size,
                    "{at}"
                );
                for face in &brep.faces {
                    let Surface::Curved(k) = face.surface else {
                        continue;
                    };
                    let used: Vec<Oriented> = brep
                        .loops_of(face)
                        .iter()
                        .flat_map(|l| brep.edges_of(l))
                        .copied()
                        .collect();
                    let seam = used
                        .iter()
                        .find(|o| {
                            used.contains(&Oriented {
                                edge: o.edge,
                                forward: !o.forward,
                            })
                        })
                        .expect("the wall has a seam");
                    let surface = &brep.curved[k as usize];
                    let [a, b] = brep.edges[seam.edge as usize]
                        .map(|v| surface.angle(brep.points[v as usize]));
                    let off = (a - b).rem_euclid(std::f64::consts::TAU);
                    assert!(
                        off.min(std::f64::consts::TAU - off) < 1e-9,
                        "{at}: the seam leans by {off}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_chord_across_the_inflection_of_an_s_of_two_cylinders_is_no_face() {
        use crate::testutil::{Tri, s_slab, turned};
        // The wall of a slab that is an S: a cylinder of radius 2 that turns it by 45 degrees and one of radius 4 that turns it
        // back, cut in facets of one angle, so that the two facets either side of the node where they touch are one plane. That
        // plane is no face of the part: the cylinders touch along a line, and a flat face between them at 2.8 degrees to both
        // cuts the chain of tangent faces. The same nine faces (two cylinders, seven flat) at every size, turn and mesh.
        let part = |scale: f64, steps: usize, turn: bool| -> Vec<Tri> {
            let part: Vec<Tri> = s_slab(
                2.0 * scale,
                4.0 * scale,
                std::f64::consts::FRAC_PI_4,
                steps,
                3.0 * scale,
                5.0 * scale,
            );
            if turn {
                turned(
                    &part,
                    [0.4, -0.7, 1.1],
                    [35.0 * scale, -20.0 * scale, 15.0 * scale],
                )
            } else {
                part
            }
        };
        for (scale, steps, turn) in [
            (1.0, 8, false),
            (0.1, 8, false),
            (10.0, 8, false),
            (1.0, 8, true),
            (1.0, 16, false),
            (10.0, 5, true),
        ] {
            let solid = prepare(&model_of(&part(scale, steps, turn))).unwrap();
            let fitted = solid.brep_chords(true, true, true, true, true).unwrap();
            assert_eq!(
                (fitted.faces.len(), fitted.cylindrical_faces),
                (9, 2),
                "scale {scale}, {steps} facets, turned {turn}"
            );
        }
    }

    #[test]
    fn fitting_may_be_off_by_what_a_chord_of_the_search_without_it_may_be() {
        use crate::testutil::{Tri, counterbore_beside_countersink, turned};
        // A countersink beside a counterbore whose corners are 2.5 shares off their surfaces (1e-3 of a part of
        // twelve: the faces end in chords that sag by more than one share and by less than two). The search
        // without fitting accepts such chords (`chords::CHORD_CAP_OVER_BOUNDARY`); a floor of one share refused
        // them and left 131 to 151 faces of the nine of the part, turned about two skew axes.
        let scaled = |part: &[Tri], by: f32| -> Vec<Tri> {
            part.iter().map(|t| t.map(|p| p.map(|c| c * by))).collect()
        };
        for (scale, angles, shift) in [
            (1.0, [0.4, -0.7, 1.1], [35.0, -20.0, 15.0]),
            (10.0, [0.4, -0.7, 1.1], [35.0, -20.0, 15.0]),
            (0.1, [0.4, -0.7, 1.1], [35.0, -20.0, 15.0]),
            (1.0, [1.3, 0.2, -2.1], [-5.0, 60.0, 15.0]),
        ] {
            let part = scaled(&counterbore_beside_countersink(1e-3), scale as f32);
            let part = turned(&part, angles, shift.map(|x| x * scale));
            let solid = prepare(&model_of(&part)).unwrap();
            let fitted = solid.brep_chords(true, true, true, true, true).unwrap();
            let size = planar::size_of(&solid.mesh);
            assert!(fitted.fitted, "scale {scale}, turned {angles:?}");
            assert_eq!(fitted.faces.len(), 9, "scale {scale}, turned {angles:?}");
            assert!(fitted.deviation.max(edge_mismatch(&fitted)) <= 3e-4 * size);
        }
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
            let noise = fit_budget(
                0.0,
                planar::tolerance(&solid.mesh),
                planar::size_of(&solid.mesh),
                FIT_BUDGET_SHARES,
            );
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
        // hole leave the round pin round them with no circle to be found from, and the countersink whose
        // faces are off their surfaces keeps the units of them that a chord does not take back (it kept
        // none when a chord took back the whole face).
        assert!(
            matches!(
                found[..],
                [("countersink off its surfaces", c, countersink), ("octagonal hole", plain, fitted)]
                    if countersink < c && fitted < plain
            ),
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
        for x in [0.0, 100.0, 200.0, 300.0, 400.0] {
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

    #[test]
    fn a_box_with_every_edge_rounded_comes_to_the_same_faces_at_every_size_turn_and_place() {
        use crate::testutil::{rounded_box, turned};
        // Six flat faces, twelve strips of cylinder and eight patches of sphere, whatever the radius of the rounds, how the
        // part is scaled and turned, and how far from the origin it sits (a few diagonals of it).
        for (size, radius, steps) in [
            ((30.0, 20.0, 10.0), 2.0, 6),
            ((12.0, 12.0, 12.0), 3.0, 8),
            ((24.0, 18.0, 12.0), 2.5, 12),
        ] {
            let part = rounded_box(size, radius, steps);
            let diagonal = (size.0 * size.0 + size.1 * size.1 + size.2 * size.2).sqrt();
            for (scale, angles, shift) in [
                (1.0, [0.0; 3], [0.0; 3]),
                (0.1, [0.0; 3], [0.0; 3]),
                (10.0, [0.0; 3], [0.0; 3]),
                (1.0, [0.5, 1.1, -0.8], [0.0; 3]),
                (1.0, [0.0; 3], [3.0 * diagonal, -2.0 * diagonal, diagonal]),
                (
                    1.0,
                    [0.3, -0.2, 0.9],
                    [8.0 * diagonal, 0.0, -5.0 * diagonal],
                ),
            ] {
                let scaled: Vec<Tri> = part
                    .iter()
                    .map(|t| t.map(|v| v.map(|x| (f64::from(x) * scale) as f32)))
                    .collect();
                let model = model_of(&turned(&scaled, angles, shift));
                let brep = prepare(&model).unwrap().brep(true, true, true).unwrap();
                assert_eq!(
                    (
                        brep.planar_faces,
                        brep.cylindrical_faces,
                        brep.spherical_faces
                    ),
                    (6, 12, 8),
                    "{size:?} rounded by {radius} at x{scale}, turned {angles:?}, moved {shift:?}"
                );
            }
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
    fn a_pipe_bend_is_one_torus_between_two_cylinders_wherever_it_sits() {
        use crate::brep::Surface;
        use crate::curved::Curved;
        use crate::testutil::{pipe_bend, turned};
        // A quarter of a ring with a tube of 3 round it and a straight leg of 60 at each end, closed with flat discs: one face
        // for the cylinder of each leg, one for each disc and one for the bend, which closes round its tube, so a strip of
        // triangles from one end to the other goes back along it (a row of two to a quad) and what is left is an outline.
        // The legs make the part long and the chords of the strip's sides are within what the file may declare of it.
        // At every size, turned, and far from the origin.
        for (rows, sides) in [(30, 48), (36, 56)] {
            let bend = pipe_bend(12.0, 3.0, std::f64::consts::FRAC_PI_2, 60.0, rows, sides);
            for (scale, angles, shift) in [
                (1.0, [0.0; 3], [0.0; 3]),
                (0.1, [0.0; 3], [0.0; 3]),
                (10.0, [0.0; 3], [0.0; 3]),
                (1.0, [0.4, -0.7, 1.1], [30.0, -20.0, 15.0]),
                (1.0, [0.0; 3], [200.0, 0.0, 0.0]),
                (1.0, [0.2, 0.9, -0.5], [300.0, 100.0, -250.0]),
            ] {
                let part: Vec<Tri> = bend
                    .iter()
                    .map(|t| t.map(|v| v.map(|x| (f64::from(x) * scale) as f32)))
                    .collect();
                let model = model_of(&turned(&part, angles, shift));
                let brep = prepare(&model).unwrap().brep(true, true, true).unwrap();
                let at = format!("{rows} x {sides}, x{scale}, turned {angles:?}, moved {shift:?}");
                assert_eq!(brep.toroidal_faces, 1, "{at}");
                assert!(
                    brep.faces.len() <= 5 + 2 * rows,
                    "{at}: {} faces",
                    brep.faces.len()
                );
                // The strip is one line round the tube, to within two sides: a strip that drifts shears the face it cuts, and
                // OpenCASCADE tessellates only the part of that within one turn.
                let torus = brep
                    .curved
                    .iter()
                    .find(|c| matches!(c, Curved::Torus(_)))
                    .unwrap();
                let Curved::Torus(t) = torus else {
                    unreachable!()
                };
                let angles: Vec<f64> = brep
                    .faces
                    .iter()
                    .filter(|f| f.surface == Surface::Plane)
                    .map(|f| brep.points[f.origin as usize])
                    .filter(|&p| {
                        let (h, rho) = torus.profile(p);
                        (h.hypot(rho - t.major) - t.minor).abs() < 1e-3 * t.minor
                    })
                    .map(|p| crate::brep::tube_angle(torus, p))
                    .collect();
                let spread = angles
                    .iter()
                    .flat_map(|a| angles.iter().map(move |b| (a - b).abs()))
                    .map(|d| d.min(std::f64::consts::TAU - d))
                    .fold(0.0, f64::max);
                assert!(!angles.is_empty(), "{at}: no flat face on the tube");
                assert!(
                    spread <= 2.0 * std::f64::consts::TAU / sides as f64,
                    "{at}: the strip drifts by {spread}"
                );
            }
        }
    }

    #[test]
    fn a_big_mesh_on_a_lattice_is_not_searched_twice_but_a_text_file_always_is() {
        assert!(second_look(false, 10_000_000));
        assert!(second_look(true, LATTICE_PASS_LIMIT));
        assert!(!second_look(true, LATTICE_PASS_LIMIT + 1));
    }

    #[test]
    fn the_pieces_of_a_surface_are_not_made_one_in_a_big_mesh() {
        assert!(merge_pass(MERGE_PASS_LIMIT));
        assert!(!merge_pass(MERGE_PASS_LIMIT + 1));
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

    #[test]
    fn a_fillet_along_a_short_arc_is_one_torus_and_the_file_with_it_is_kept_only_where_it_has_fewer_faces()
     {
        use crate::testutil::{model_of, rounded_sector, turned};
        // The rounded edge of a sector of 4.6 degrees: the strip of tube is no surface for the families (the ring turns by
        // less than the least turn of a fillet), and without the torus its 576 triangles are faces of their own.
        // Powers of two: the numbers of the mesh are `f32` and scale exactly with them, so the strip is judged by the same
        // rounding at every size, which a tenth and ten do not give.
        for scale in [0.125, 1.0, 8.0] {
            for angles in [[0.0; 3], [0.4, -0.7, 1.1]] {
                let sector = turned(
                    &rounded_sector((7.0 * scale, 0.08, 10.0 * scale), 0.25 * scale, (24, 12)),
                    angles,
                    [0.0; 3],
                );
                let solid = prepare(&model_of(&sector)).unwrap();
                let with = solid.brep(true, true, true).unwrap();
                let at = format!("x{scale}, turned {angles:?}");
                assert_eq!(with.toroidal_faces, 1, "{at}");
                // The same file with no curved faces at all keeps the strip as triangles (the ends of the strip, against the
                // flat sides, stay triangles with the torus too).
                let without = solid.brep_chords(true, false, false, true, false).unwrap();
                assert!(
                    without.faces.len() > 3 * with.faces.len(),
                    "{at}: {} faces with, {} without",
                    with.faces.len(),
                    without.faces.len()
                );
                let keep = |a: &Brep, b: &Brep| {
                    fewer_faces(a.clone(), b.clone(), &solid.mesh, FIT_BUDGET_SHARES)
                        .faces
                        .len()
                };
                assert_eq!(keep(&with, &without), with.faces.len(), "{at}");
                // Never the file with more faces over the one with fewer...
                assert_eq!(keep(&without, &with), with.faces.len(), "{at}");
                // ...nor one that takes a vertex farther from the result than what fitting may add.
                let mut far = with.clone();
                far.max_distance =
                    precision::BOUNDARY_RELATIVE * planar::size_of(&solid.mesh) * 100.0;
                assert_eq!(keep(&far, &without), without.faces.len(), "{at}");
                // The strips are told from the faces by their triangles: the torus is a face in the file with it and the strip
                // none in the file without it.
                let strip: Vec<u32> = (0..with.triangle_face.len() as u32)
                    .filter(|&t| {
                        matches!(with.faces[with.triangle_face[t as usize] as usize].surface,
                            brep::Surface::Curved(k) if with.curved[k as usize].kind() == crate::curved::Kind::Torus)
                    })
                    .collect();
                assert!(strip.len() > 300, "{at}: {} triangles", strip.len());
                assert_eq!(lost_strips(&with, std::slice::from_ref(&strip)), 0, "{at}");
                assert_eq!(
                    lost_strips(&without, std::slice::from_ref(&strip)),
                    1,
                    "{at}"
                );
            }
        }
    }
}
