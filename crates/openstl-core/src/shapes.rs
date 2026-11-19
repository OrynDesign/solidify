// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Finding the curved surfaces of a model: cylinders, the cones, tori and
//! spheres that run round circles, and free-form walls.
//!
//! The regions that [`crate::planar`] found are the flat faces and the facets of
//! the curved ones. The free-form walls that start from the outline of a flat face
//! are looked for first ([`crate::extrusion`]: an ellipse has a few cylinders that fit
//! it where its curvature is stationary, and they would cut its wall into pieces),
//! then the cylinders ([`crate::cylinder`]), then the strips of facets of free-form
//! walls that are left, then the bands round the circles at the ends of the cylinders
//! and at the edges of flat faces ([`crate::bands`]). When the facets of some cylinder
//! have slivers of another surface merged into their regions, the slivers are taken out
//! and everything is looked for once more. Each of these is only a *candidate* until it
//! is known what lies across its circles: a circle is the edge of exactly two faces, so a
//! cylinder that ends against a ring of facets is a face only if that ring is a face too.
//! [`resolve`] keeps the candidates whose neighbours are flat or kept, and the rest go
//! back to being flat regions. The wall of a hole drilled across a cylinder has no ring
//! to start from: it is looked for beyond the rim of the cylinder it cuts
//! ([`crate::crossing`]).

use crate::Mesh;
use crate::bands;
use crate::crossing;
use crate::curved::Curved;
use crate::cylinder::{self, Cylinder, Found, ROUGH};
use crate::extrusion;
use crate::planar::{FREE, Regions};
use crate::topology::Topology;
use crate::validate::{cross, dot, norm, sub};

/// Marks the curved surfaces of `regions`, given its planar regions.
pub(crate) fn find(mesh: &Mesh, topology: &Topology, regions: &mut Regions) {
    let planar = regions.planes.len();
    let tolerance = regions.tolerance;
    // An extruded part has two flat faces at least, and its walls may be nothing but triangles.
    if planar < 2 || tolerance <= 0.0 {
        return;
    }
    let positions: Vec<[f64; 3]> = mesh.vertices.iter().map(|v| v.map(f64::from)).collect();

    // Where fitting follows (it needs chords), the candidates are confirmed together with what it
    // finds, so that a band that ends against a fillet has it; else they are confirmed at once.
    let fit = regions.chords && regions.fit;
    let mut pass = search(mesh, topology, regions, &positions, fit);
    // Facets of cylinders that have slivers of another surface merged into their regions: take
    // the slivers out and look again; if that finds more, it is what the model is (and if not,
    // the regions stay as they were).
    if !pass.trims.is_empty() {
        let mut trimmed = regions.clone();
        for trim in &pass.trims {
            for &t in &trim.triangles {
                trimmed.region_of[t as usize] = FREE;
            }
        }
        let again = search(mesh, topology, &trimmed, &positions, fit);
        if again.covered > pass.covered {
            pass = again;
            *regions = trimmed;
        }
    }
    let found = if fit {
        fit_and_confirm(mesh, topology, regions, &positions, pass)
    } else {
        pass.found
    };
    if found.is_empty() {
        return;
    }

    regions.original = regions.region_of.clone();
    let mut new_id = vec![u32::MAX; planar];
    for (k, group) in found.iter().enumerate() {
        let id = (planar + k) as u32;
        for &m in &group.members {
            new_id[m as usize] = id;
        }
        regions.curved.push(group.surface.clone());
    }
    for region in &mut regions.region_of {
        if (*region as usize) < planar && new_id[*region as usize] != u32::MAX {
            *region = new_id[*region as usize];
        }
    }
    for (k, group) in found.iter().enumerate() {
        for &t in &group.triangles {
            regions.region_of[t as usize] = (planar + k) as u32;
        }
    }
}

/// What one search found, before the candidates are confirmed.
struct Pass {
    /// The candidates.
    found: Vec<Found>,
    /// The regions (unit `r`) and free triangles (unit `planar + t`) that the searches took.
    taken: Vec<bool>,
    /// The slivers to take out of the flat regions to find more.
    trims: Vec<cylinder::Trim>,
    /// How many triangles the candidates that are confirmed cover.
    covered: usize,
}

/// The candidates of a search that was not confirmed (`defer`), with what fitting finds in the
/// units that nothing took (the fillets round a tilted hole, a chamfer cut by another surface: they
/// have no circle to be marched from, and end against chords, see [`crate::fit`]), confirmed
/// together and merged.
fn fit_and_confirm(
    mesh: &Mesh,
    topology: &Topology,
    regions: &Regions,
    positions: &[[f64; 3]],
    mut pass: Pass,
) -> Vec<Found> {
    let tolerance = regions.tolerance;
    let cx = cylinder::build_context(mesh, topology, positions, regions, tolerance);
    let limit = regions.boundary_tolerance;
    pass.found
        .extend(crate::fit::candidates(&cx, limit, &mut pass.taken));
    resolve(&cx, mesh.triangles.len(), &mut pass.found);
    merge_cylinders(&cx, mesh.triangles.len(), &mut pass.found, tolerance);
    pass.found
}

/// The curved surfaces that `regions` have (see [`find`]), the slivers to take out of its flat
/// regions to find more, and how many triangles the surfaces cover. They are confirmed
/// ([`resolve`]) unless `defer`.
fn search(
    mesh: &Mesh,
    topology: &Topology,
    regions: &Regions,
    positions: &[[f64; 3]],
    defer: bool,
) -> Pass {
    let planar = regions.planes.len();
    let tolerance = regions.tolerance;
    let cx = cylinder::build_context(mesh, topology, positions, regions, tolerance);
    // Regions and free triangles that are taken: region `r` is unit `r`, the free
    // triangle `t` is unit `planar + t`.
    let mut taken = vec![false; planar + mesh.triangles.len()];
    // The walls of free-form outlines (not circles) that start from the outline of a flat face,
    // whatever the facets are like: before the cylinders, which an ellipse has a few of where
    // its curvature is stationary, and which would cut its wall into pieces.
    let (outlines, deferred) = extrusion::outline_walls(&cx, &mut taken);
    let (mut found, trims) =
        cylinder::candidates_and_trims(&cx, mesh.vertices.len(), &taken[..planar]);
    for group in &found {
        for &m in &group.members {
            taken[m as usize] = true;
        }
    }
    // The outlines that are arcs and flats were left to the cylinders; what they did not take.
    let late = extrusion::late_outline_walls(&cx, &mut taken, deferred);
    // Then the strips of facets that are left; then the bands.
    let walls = extrusion::candidates(&cx, &taken[..planar]);
    for group in &walls {
        for &m in &group.members {
            taken[m as usize] = true;
        }
    }
    let bands = bands::candidates(&cx, &found, &mut taken);
    found.extend(outlines);
    found.extend(late);
    found.extend(walls);
    found.extend(bands);
    // The surfaces that cut the ones found (the wall of a hole drilled across a cylinder).
    crossing::complete(&cx, &mut found, &mut taken);
    let alive = alive_of(&cx, mesh.triangles.len(), &found);
    let covered = found
        .iter()
        .zip(&alive)
        .filter(|&(_, &alive)| alive)
        .map(|(f, _)| {
            f.members
                .iter()
                .map(|&m| cx.tris_of(m).len())
                .sum::<usize>()
                + f.triangles.len()
        })
        .sum();
    if !defer {
        let mut keep = alive.into_iter();
        found.retain(|_| keep.next().unwrap_or(false));
        merge_cylinders(&cx, mesh.triangles.len(), &mut found, tolerance);
    }
    Pass {
        found,
        taken,
        trims,
        covered,
    }
}

/// The cylinders that are on one surface and touch become one.
///
/// A bore of a tall part is meshed in strips: flat facets in one, zigzag triangles in the
/// next, and the searches take what each of them can (the strips of facets, the march over
/// the triangles). The ring between two such strips is no edge of the part, and a cylinder
/// that is three faces in the file is a bore that cannot be edited as one. The same goes for
/// the wall of a pin round the openings of the holes across it: tall quads in places and
/// triangles round the rims, which meet along edges that run along the axis or slant. Two
/// cylinders are one when they have the same axis and radius and a triangle of the one has a
/// triangle of the other across an edge; two bores on one axis that a groove separates stay
/// two.
fn merge_cylinders(
    cx: &cylinder::Context,
    triangles: usize,
    found: &mut Vec<Found>,
    tolerance: f64,
) {
    let limit = ROUGH * tolerance;
    let same = |a: &Cylinder, b: &Cylinder| -> bool {
        let off_axis = norm(cross(sub(b.origin, a.origin), a.axis));
        a.concave == b.concave
            && dot(a.axis, b.axis) > 0.0
            && norm(cross(a.axis, b.axis)) <= 1e-4
            && (a.radius - b.radius).abs() <= limit
            && off_axis <= limit
    };
    loop {
        let mut owner = vec![u32::MAX; triangles];
        for (i, group) in found.iter().enumerate() {
            for &m in &group.members {
                for &t in cx.tris_of(m) {
                    owner[t as usize] = i as u32;
                }
            }
            for &t in &group.triangles {
                owner[t as usize] = i as u32;
            }
        }
        let mut pair = None;
        'search: for (i, a) in found.iter().enumerate() {
            let Curved::Cylinder(ca) = &a.surface else {
                continue;
            };
            // Across a ring, or across any other edge: two parts of one surface that touch
            // have no edge between them, whatever found each (a strip of flat facets, the march
            // over triangles).
            let triangles = a
                .members
                .iter()
                .flat_map(|&m| cx.tris_of(m).iter().copied())
                .chain(a.triangles.iter().copied());
            for t in triangles {
                for side in 0..3 {
                    let e = cx.topology.sides[t as usize][side].0 as usize;
                    let [x, y] = cx.topology.edge_triangles[e];
                    let j = owner[(if x == t { y } else { x }) as usize];
                    if j == u32::MAX || j as usize <= i {
                        continue;
                    }
                    if let Curved::Cylinder(cb) = &found[j as usize].surface
                        && same(ca, cb)
                    {
                        pair = Some((i, j as usize));
                        break 'search;
                    }
                }
            }
        }
        let Some((i, j)) = pair else {
            return;
        };
        let other = found.remove(j);
        found[i].members.extend(other.members);
        found[i].triangles.extend(other.triangles);
        // The rings and sides of what was merged are not looked at again.
    }
}

/// Keeps the candidates whose neighbours across every ring are flat faces
/// perpendicular to the axis or other candidates that are kept.
///
/// A circle is the edge of exactly two faces, so that is what a band that goes all round
/// needs. A band that is only a part of a ring (it ends along its profile, so it has `sides`)
/// has arcs for rings and may end against whatever is across them, and so may its sides:
/// where the faces are allowed chords ([`crate::chords`]) the edge is a chain of straight
/// edges between corners that lie on both surfaces, and `brep` judges how far the chords are
/// from them (a face that cannot be built goes back to its triangles there). A free-form wall
/// and a cylinder that another surface cuts keep to the rule: their edges are curves of
/// their own, which need what is across.
fn resolve(cx: &cylinder::Context, triangles: usize, found: &mut Vec<Found>) {
    let mut alive = alive_of(cx, triangles, found).into_iter();
    found.retain(|_| alive.next().unwrap_or(false));
}

/// Which of the candidates [`resolve`] keeps.
fn alive_of(cx: &cylinder::Context, triangles: usize, found: &[Found]) -> Vec<bool> {
    let mut owner = vec![u32::MAX; triangles];
    for (i, group) in found.iter().enumerate() {
        for &m in &group.members {
            for &t in cx.tris_of(m) {
                owner[t as usize] = i as u32;
            }
        }
        for &t in &group.triangles {
            owner[t as usize] = i as u32;
        }
    }
    let mut alive = vec![true; found.len()];
    loop {
        let mut changed = false;
        for i in 0..found.len() {
            if !alive[i] {
                continue;
            }
            let kept = |t: &u32| {
                let j = owner[*t as usize];
                j != u32::MAX && j as usize != i && alive[j as usize]
            };
            let group = &found[i];
            let rings_kept = group
                .rings
                .iter()
                .all(|ring| ring.neighbours.iter().all(kept));
            // The sides that are not where another surface cuts the group (those are curves
            // of their own and need the surface across).
            let profile_sides = group.sides.len() - group.crossed.len().min(group.sides.len());
            let supported = if cx.regions.chords && !matches!(group.surface, Curved::Extrusion(_)) {
                (rings_kept || profile_sides > 0) && group.crossed.iter().all(kept)
            } else {
                rings_kept && group.sides.iter().all(kept)
            };
            if !supported {
                alive[i] = false;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    alive
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MeshBuilder;
    use crate::planar::grow;
    use crate::testutil::{polygon, prism};

    #[test]
    fn cylinders_of_one_surface_that_touch_along_any_edge_are_one() {
        let mut builder = MeshBuilder::new();
        for t in prism(&polygon(32, 5.0, [0.0, 0.0], 0.0), 0.0, 10.0) {
            builder.push_triangle(t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let regions = grow(&mesh, &topology);
        let positions: Vec<[f64; 3]> = mesh.vertices.iter().map(|v| v.map(f64::from)).collect();
        let cx = cylinder::build_context(&mesh, &topology, &positions, &regions, regions.tolerance);
        let mut found = cylinder::candidates(&cx, mesh.vertices.len());
        assert_eq!(found.len(), 1, "the pin is one cylinder");
        // Two halves of it, as two searches may find them: they meet along two lines of the
        // cylinder, not along a ring.
        let whole = found.pop().expect("a cylinder");
        let (first, second) = whole.members.split_at(whole.members.len() / 2);
        let part = |members: &[u32]| Found {
            members: members.to_vec(),
            triangles: Vec::new(),
            surface: whole.surface.clone(),
            rings: Vec::new(),
            sides: Vec::new(),
            crossed: Vec::new(),
        };
        let mut parts = vec![part(first), part(second)];
        merge_cylinders(&cx, mesh.triangles.len(), &mut parts, regions.tolerance);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].members.len(), whole.members.len());
    }

    #[test]
    fn a_second_search_that_finds_no_more_leaves_the_regions_as_they_were() {
        use crate::testutil::pin_with_staggered_dome;
        // A pin with slivers of a dome in the regions of some of its facets, but a dome that is
        // no sphere beyond its first row (stretched): the cylinder is a cylinder without the
        // slivers, and still ends against nothing, so that nothing is found whatever is taken
        // out of the regions. The regions must be what `grow` made them, not those of the search
        // that freed the slivers.
        let mut triangles = pin_with_staggered_dome(96, 5.0, 20.0, 12, &|k| k % 7 == 3);
        for t in &mut triangles {
            for p in t.iter_mut() {
                if p[2] > 20.5 {
                    p[2] = 20.5 + (p[2] - 20.5) * 1.4;
                }
            }
        }
        let mut builder = MeshBuilder::new();
        for t in triangles {
            builder.push_triangle(t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let mut regions = grow(&mesh, &topology);
        let before = regions.region_of.clone();
        find(&mesh, &topology, &mut regions);
        assert!(regions.curved.is_empty(), "nothing is a surface here");
        assert_eq!(regions.region_of, before);
    }
}
