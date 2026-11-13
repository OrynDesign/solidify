//! Finding the curved surfaces of a model: cylinders, and the cones, tori and
//! spheres that run round circles.
//!
//! The regions that [`crate::planar`] found are the flat faces and the facets of
//! the curved ones. The cylinders are looked for first ([`crate::cylinder`]), then
//! the bands round the circles at their ends and at the edges of flat faces
//! ([`crate::bands`]). Each of these is only a *candidate* until it is known what
//! lies across its circles: a circle is the edge of exactly two faces, so a
//! cylinder that ends against a ring of facets is a face only if that ring is a
//! face too. [`resolve`] keeps the candidates whose neighbours are flat or kept, and
//! the rest go back to being flat regions.

use crate::Mesh;
use crate::bands;
use crate::curved::Curved;
use crate::cylinder::{self, Cylinder, Found, ROUGH};
use crate::extrusion;
use crate::planar::Regions;
use crate::topology::Topology;
use crate::validate::{cross, dot, norm, sub};

/// Marks the curved surfaces of `regions`, given its planar regions.
pub(crate) fn find(mesh: &Mesh, topology: &Topology, regions: &mut Regions) {
    let planar = regions.planes.len();
    let tolerance = regions.tolerance;
    if planar < 3 || tolerance <= 0.0 {
        return;
    }
    let positions: Vec<[f64; 3]> = mesh.vertices.iter().map(|v| v.map(f64::from)).collect();

    let found = {
        let cx = cylinder::build_context(mesh, topology, &positions, regions, tolerance);
        let mut found = cylinder::candidates(&cx, mesh.vertices.len());
        // Regions and free triangles that are taken: region `r` is unit `r`, the free
        // triangle `t` is unit `planar + t`.
        let mut taken = vec![false; planar + mesh.triangles.len()];
        for group in &found {
            for &m in &group.members {
                taken[m as usize] = true;
            }
        }
        // The walls of free-form outlines (not circles: the cylinders are taken), then the bands.
        let walls = extrusion::candidates(&cx, &taken[..planar]);
        for group in &walls {
            for &m in &group.members {
                taken[m as usize] = true;
            }
        }
        let bands = bands::candidates(&cx, &found, &mut taken);
        found.extend(walls);
        found.extend(bands);
        resolve(&cx, mesh.triangles.len(), &mut found);
        merge_cylinders(&cx, mesh.triangles.len(), &mut found, tolerance);
        found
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

/// The cylinders that are on one surface and meet along a ring become one.
///
/// A bore of a tall part is meshed in strips: flat facets in one, zigzag triangles in the
/// next, and the searches take what each of them can (the strips of facets, the march over
/// the triangles). The ring between two such strips is no edge of the part, and a cylinder
/// that is three faces in the file is a bore that cannot be edited as one. Two cylinders
/// are one when they have the same axis and radius and one of the rings of the one has the
/// other across it; two bores on one axis that a groove separates stay two.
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
            for ring in &a.rings {
                for &t in &ring.neighbours {
                    let j = owner[t as usize];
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
fn resolve(cx: &cylinder::Context, triangles: usize, found: &mut Vec<Found>) {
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
            let supported = found[i]
                .rings
                .iter()
                .all(|ring| ring.neighbours.iter().all(kept))
                && found[i].sides.iter().all(kept);
            if !supported {
                alive[i] = false;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut keep = alive.into_iter();
    found.retain(|_| keep.next().unwrap_or(false));
}
