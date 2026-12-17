// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Chords: where a curved face meets something that no exact edge is known for.
//!
//! An edge between two faces is written as the curve the two surfaces make when it is a circle,
//! a straight line, or a curve that [`crate::brep`] can find (a saddle, a conic). A fillet that
//! runs into a flat face that is not square to its axis, into loose triangles that no surface
//! took, or into a surface about another axis, ends along a curve of none of these kinds. The
//! mesh has that curve as a chain of straight edges between vertices that lie on both
//! surfaces, and so has the file: the miter where two chamfers meet is written that way since
//! M3.4. The face is the exact surface, its edges are the chords, and how far a chord (its
//! middle) and a corner are from the surfaces they bound is measured and counted in the
//! uncertainty the file declares.
//!
//! That is only so far a face may be trusted: the vertices of a mesh that lie on an edge are
//! put there by the exporter on its own approximation of the curve, and are off the surfaces
//! by more than the vertices inside a face (a part with fillets of 0.3 mm has vertices that are
//! nearly all on an edge, off by up to 1e-3). `Regions::boundary_tolerance` is how far, and a
//! chord ([`chord_limit`]) or a corner beyond it sends the face back to its triangles.

/// How far from its surfaces a chord may be, as a multiple of the boundary limit and never more than this,
/// however coarse the facets of the surfaces are: a fillet of a few facets is better left as triangles than
/// declared with an uncertainty that large. 2 is the ratio at which a small part with tori, the coarsest of the reference
/// models, keeps its fillets (the cap at 1 time the limit leaves it 8,332 faces instead of 1,834, at 1.5
/// times 5,018: its chords are off 2.1 times the limit), and it is the same ratio at every size, so that
/// the part in another unit gets the same faces (a cap in millimetres let a part of 6 mm have chords
/// ten times farther off in proportion than one of 60 mm).
pub(crate) const CHORD_CAP_OVER_BOUNDARY: f64 = 2.0;
/// A chord is a mesh edge between two corners that lie on the surfaces, and it lies inside them
/// by the sag of the facets beside it: the edge is as faithful as the facets of the same face
/// are, up to this many times their sag.
const CHORD_SAG_SHARE: f64 = 1.5;

/// How far from its surfaces the middle of a chord may be, given the `boundary` limit and the
/// `sag` of the facets of the faces it bounds (the farthest a facet is from its surface): the
/// larger of the two (a chord is not held tighter than the mesh is itself), but never beyond the
/// cap ([`CHORD_CAP_OVER_BOUNDARY`] times the boundary limit).
pub(crate) fn chord_limit(boundary: f64, sag: f64) -> f64 {
    chord_limit_over(boundary, boundary, sag)
}

/// A curved face narrower than this many deviations (twice its area over the length of its boundary) is too thin for
/// the uncertainty its file declares, which is four deviations (sixteen of them across): its two chains of chords, each
/// off its surface by at most one deviation, take 1/32 of the width of a face of 64 and all of a face of two. Thin
/// strips are what a smooth surface makes of its rows of facets (a dome of rings of cones a few deviations wide is no
/// valid solid, and a strip a few tens of deviations wide sticks out of the box of the mesh by more than a facet may):
/// when the wide cap of the chords ([`chord_limit_over`]) raises the deviation of a file until a curved face of it is
/// that thin, those faces go back to triangles, or the file is built with the cap that follows the boundary limit, as it
/// was: the first is kept when it leaves fewer faces and declares no more than the second or a share of the size of the
/// part. A face that is thin only for the deviation that other faces gave the file (its own corners and chords are off
/// the surfaces by far less, and never counted under the boundary limit, which is how well the numbers of the mesh tell
/// where an edge is) is judged by its own deviation in a second build of the file, with a corner that leaves the box
/// of the mesh by more than the rounding of its largest coordinate sending its faces back: that build is kept when it
/// has fewer faces and declares no more than the first (a hundredth over is rounding).
pub(crate) const THIN_DEVIATIONS: f64 = 64.0;

/// [`chord_limit`] with the cap taken from `base` ([`crate::precision::chord_base`]) and not from the boundary
/// limit: how far a chord may be off the faces that were found and are being built, whose position
/// does not matter to the sag of a chord. The units that a search takes in or leaves out are judged by
/// [`chord_limit`] (a wrong surface that fits a patch is told by chords that leave it at once: with
/// the wider cap it keeps the units of the right one).
pub(crate) fn chord_limit_over(boundary: f64, base: f64, sag: f64) -> f64 {
    (CHORD_SAG_SHARE * sag)
        .max(boundary)
        .min(CHORD_CAP_OVER_BOUNDARY * base.max(boundary))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brep::{Brep, Curve, Oriented, Surface};
    use crate::solid::prepare;
    use crate::step::testkit::{StepFile, verify};
    use crate::step::{StepOptions, write_step};
    use crate::testutil::{
        Tri, arc, cone_wedge_cut_by_a_tilted_plane, mitre_block, model_of, on_the_plate,
        pin_with_cross_hole, prism, revolution, rounded_box, rounded_sector, slab_with_top_edge,
        slanted_pin, turned,
    };
    use crate::validate::{cross, dot, norm, sub};
    use std::f64::consts::{FRAC_PI_2, PI};

    #[test]
    fn a_chord_is_as_faithful_as_the_facets_beside_it_up_to_a_cap() {
        // Facets that sag by a micron allow chords of a micron and a half, up to the cap of twice the limit...
        assert_eq!(chord_limit(1e-3, 1e-3), 1.5e-3);
        assert_eq!(chord_limit(6.7e-4, 1e-3), 1.34e-3);
        // ...no tighter than the boundary limit...
        assert_eq!(chord_limit(1e-3, 1e-5), 1e-3);
        // ...and never past the cap, whatever the facets do...
        assert_eq!(chord_limit(1e-3, 0.5), 2e-3);
        // ...which follows the limit, so the same part ten times as big has chords ten times as far.
        assert_eq!(chord_limit(1e-2, 0.5), 2e-2);
        assert_eq!(chord_limit(1e-4, 0.5), 2e-4);
        // The cap of the faces that are built follows the base: a part on the origin, whose boundary limit follows
        // its coordinates and is a tenth of that of the same part a hundred millimetres away, has the chords of its
        // size and not of its place, and a base under the limit changes nothing.
        assert_eq!(chord_limit_over(1e-4, 1e-3, 0.5), 2e-3);
        assert_eq!(chord_limit_over(1e-3, 1e-4, 0.5), 2e-3);
        assert_eq!(chord_limit_over(1e-4, 1e-3, 1e-5), 1e-4);
    }

    /// A sector of a disc 20 across the arc and 10 tall whose edge along the arc is rounded by 1:
    /// the wall along the arc, a quarter of a torus over it, and flat faces (two of them planes
    /// through the axis) where the torus ends along its profile, on the plate (see `on_the_plate`).
    fn rounded() -> Vec<Tri> {
        on_the_plate(&rounded_sector((20.0, FRAC_PI_2, 10.0), 1.0, (36, 24)))
    }

    #[test]
    fn a_torus_that_ends_against_flat_faces_is_one_face_with_chords() {
        let solid = prepare(&model_of(&rounded())).expect("a valid solid");
        // The floor, the top, the two straight sides, the wall along the arc and the torus.
        let with = solid.brep_chords(true, true, true, true, false).unwrap();
        assert_eq!(
            (
                with.faces.len(),
                with.planar_faces,
                with.cylindrical_faces,
                with.toroidal_faces
            ),
            (6, 4, 1, 1)
        );
        // The chords of the profile lie inside the torus by the sag of its facets, half a micron;
        // the file declares that.
        assert!(
            with.deviation > 0.0 && with.deviation < 1e-3,
            "{}",
            with.deviation
        );
        // Without chords the torus is no face: it ends against what it has no exact edge for,
        // and goes back to its triangles, as it did before chords were.
        let without = solid.brep_chords(true, true, true, false, false).unwrap();
        assert_eq!(without.toroidal_faces, 0);
        assert!(without.faces.len() > 800, "{}", without.faces.len());
    }

    #[test]
    fn a_part_on_the_origin_has_the_chords_of_its_size_as_on_the_plate() {
        // The rounded sector with its corner on the origin, where the numbers are so fine that the tolerance, and the
        // cap of 14 of them on the boundary limit, are a tenth of what they are a hundred millimetres away, but the
        // chords of the torus against the flat sides are as far off the surfaces as the mesh leaves them. A tenth
        // of the size, as it is and ten times it, on the origin and on the plate, turned about a skew axis or not,
        // meshed coarser and finer than `rounded`: one torus every time, whose uncertainty stays under a share of
        // the size of the part.
        for steps in [(24, 16), (36, 24), (54, 36)] {
            for scale in [0.1, 1.0, 10.0] {
                for (angles, shift) in [
                    ([0.0; 3], [0.0; 3]),
                    ([0.5, -0.9, 1.3], [0.0; 3]),
                    ([0.0; 3], [100.0 * scale; 3]),
                ] {
                    let sector =
                        rounded_sector((20.0 * scale, FRAC_PI_2, 10.0 * scale), scale, steps);
                    let solid = prepare(&model_of(&turned(&sector, angles, shift))).unwrap();
                    let brep = solid.brep_chords(true, true, true, true, false).unwrap();
                    assert_eq!(
                        (
                            brep.planar_faces,
                            brep.cylindrical_faces,
                            brep.toroidal_faces
                        ),
                        (4, 1, 1),
                        "{steps:?}, x{scale}, turned {angles:?}, moved {shift:?}: {} faces",
                        brep.faces.len()
                    );
                    let size = crate::precision::diameter(&solid.mesh.vertices);
                    assert!(brep.deviation < 2.0 * crate::precision::BOUNDARY_RELATIVE * size);
                }
            }
        }
    }

    #[test]
    fn a_curved_face_too_thin_for_the_uncertainty_keeps_the_file_to_the_narrow_cap() {
        // The rounded sector on the origin, whose torus the wide cap finds: with a wall of 0.01 under the rounded edge,
        // a strip of a cylinder that is a few deviations across, the file would declare an uncertainty that the strip
        // cannot tell from itself, and it is built with the cap it had (the torus stays triangles, as on the origin it
        // did). At every size, turned or not.
        for scale in [0.1, 1.0, 10.0] {
            for angles in [[0.0; 3], [0.5, -0.9, 1.3]] {
                let faces = |height: f64| {
                    let sector =
                        rounded_sector((20.0 * scale, FRAC_PI_2, height * scale), scale, (36, 24));
                    let solid = prepare(&model_of(&turned(&sector, angles, [0.0; 3]))).unwrap();
                    let brep = solid.brep_chords(true, true, true, true, false).unwrap();
                    (brep.toroidal_faces, brep.cylindrical_faces)
                };
                assert_eq!(
                    faces(10.0),
                    (1, 1),
                    "x{scale}, turned {angles:?}: a wall of 9"
                );
                assert_eq!(
                    faces(1.01).0,
                    0,
                    "x{scale}, turned {angles:?}: a wall of 0.01"
                );
            }
        }
    }

    /// Two rounded sectors side by side, the second with its corner on the origin, at `scale` times the size, `steps`
    /// facets and turned by `angles`. The first has a wall of `strip` under its rounded edge, a strip of a cylinder; the
    /// second has a wall and a torus that are as wide as can be.
    fn thin_strip_beside_wide_faces(
        strip: f64,
        scale: f64,
        steps: (usize, usize),
        angles: [f64; 3],
    ) -> (crate::brep::Brep, f64) {
        let sector = |height: f64, at: f64| {
            let sector = rounded_sector((20.0 * scale, FRAC_PI_2, height * scale), scale, steps);
            turned(&sector, [0.0; 3], [at * scale, 0.0, 0.0])
        };
        let both = [sector(1.0 + strip, -22.0), sector(10.0, 0.0)].concat();
        let solid = prepare(&model_of(&turned(&both, angles, [0.0; 3]))).unwrap();
        let brep = solid.brep_chords(true, true, true, true, false).unwrap();
        (
            brep,
            crate::precision::BOUNDARY_RELATIVE * crate::precision::diameter(&solid.mesh.vertices),
        )
    }

    #[test]
    fn a_thin_strip_beside_wide_faces_goes_back_to_triangles_and_does_not_cost_them() {
        // The torus of the second sector needs the wide cap on the origin: the file used to be built again with the
        // narrow cap, all of it, which lost that torus (and kept the strip). Now the strip, 0.003 across (a few
        // deviations: under 64 of them whatever it is judged by) goes back to triangles and the torus stays, in a file
        // that declares less than a share of the size. At every size, turned or not, and at three meshes.
        for steps in [(24, 16), (27, 18), (36, 24)] {
            for scale in [0.1, 1.0, 10.0] {
                for angles in [[0.0; 3], [0.5, -0.9, 1.3]] {
                    let (brep, share) = thin_strip_beside_wide_faces(0.003, scale, steps, angles);
                    assert_eq!(
                        brep.cylindrical_faces, 1,
                        "{steps:?}, x{scale}, turned {angles:?}: the wall of the second sector only"
                    );
                    assert!(
                        brep.toroidal_faces >= 1,
                        "{steps:?}, x{scale}, turned {angles:?}: the torus of the second sector"
                    );
                    assert!(
                        brep.deviation <= share,
                        "{steps:?}, x{scale}, turned {angles:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_thin_strip_back_to_triangles_does_not_raise_what_the_file_declares_over_a_share() {
        // The torus meshed so coarse that its chords are off by more than a share of the size: the wide cap finds it,
        // and with the strip back to triangles the file would declare more than a share, and more than the file with
        // the narrow cap, which fitting would take for its budget. It is built with the narrow cap, all of it (the
        // torus stays triangles), as it was. On the origin, where the narrow cap is not the wide one, at every size
        // and at two meshes.
        for steps in [(18, 12), (21, 14)] {
            for scale in [0.1, 1.0, 10.0] {
                let (brep, share) = thin_strip_beside_wide_faces(0.003, scale, steps, [0.0; 3]);
                assert_eq!(brep.toroidal_faces, 0, "{steps:?}, x{scale}: the torus");
                assert!(
                    brep.deviation <= share,
                    "{steps:?}, x{scale}: {}",
                    brep.deviation / share
                );
            }
        }
    }

    #[test]
    fn the_same_part_has_the_same_faces_at_any_size_turned_and_moved() {
        // The rounded sector at a tenth of its size, ten times it, and turned about a skew axis and moved (the
        // chords of the torus against the flat sides are as far off the surfaces in proportion at every size, and
        // the numbers of a part in a skew position carry the noise of the turn): six faces every time.
        let part = rounded();
        for (scale, angles, shift) in [
            (1.0, [0.0; 3], [0.0; 3]),
            (0.1, [0.0; 3], [0.0; 3]),
            (10.0, [0.0; 3], [0.0; 3]),
            (1.0, [0.5, -0.9, 1.3], [40.0, -25.0, 10.0]),
            (0.1, [0.5, -0.9, 1.3], [40.0, -25.0, 10.0]),
            (10.0, [0.5, -0.9, 1.3], [40.0, -25.0, 10.0]),
        ] {
            let scaled: Vec<Tri> = part
                .iter()
                .map(|t| t.map(|v| v.map(|c| (f64::from(c) * scale) as f32)))
                .collect();
            let moved = crate::testutil::turned(&scaled, angles, shift.map(|c: f64| c * scale));
            let solid = prepare(&model_of(&moved)).expect("a valid solid");
            let brep = solid.brep_chords(true, true, true, true, false).unwrap();
            assert_eq!(
                (
                    brep.faces.len(),
                    brep.planar_faces,
                    brep.cylindrical_faces,
                    brep.toroidal_faces
                ),
                (6, 4, 1, 1),
                "x{scale}, turned {angles:?}"
            );
        }
    }

    /// A pin of radius 5 and height 12 on the plate, in `sides` flat facets, whose rim is cut by a chamfer that
    /// wobbles (its upper ring is off any cone by a twentieth of its radius): the chamfer is no surface, and the
    /// wall ends against it along a ring of chords.
    fn pin_with_a_wobbling_chamfer(sides: usize) -> Vec<Tri> {
        let mut pin = revolution(
            &[
                (0.0, 0.0),
                (5.0, 0.0),
                (5.0, 11.0),
                (4.0, 12.0),
                (0.0, 12.0),
            ],
            sides,
        );
        for corner in pin.iter_mut().flatten() {
            if corner[2] == 12.0 && (corner[0] != 0.0 || corner[1] != 0.0) {
                let wobble =
                    1.0 + 0.05 * (5.0 * f64::from(corner[1]).atan2(f64::from(corner[0]))).sin();
                corner[0] = (f64::from(corner[0]) * wobble) as f32;
                corner[1] = (f64::from(corner[1]) * wobble) as f32;
            }
        }
        on_the_plate(&pin)
    }

    #[test]
    fn a_wall_that_ends_against_loose_triangles_is_a_face_where_its_chords_are_fine() {
        // The chords of a ring of `sides` facets lie inside the circle by a share of its radius that is the
        // same at every size, so the same pin has the same faces at a tenth of its size, ten times it, and
        // turned about a skew axis: one cylinder where the ring is fine (the chords are in the limit of the
        // boundary), none where it is coarse (they sag beyond it, and the face goes back to its triangles).
        for (scale, angles, shift) in [
            (1.0, [0.0; 3], [0.0; 3]),
            (0.1, [0.0; 3], [0.0; 3]),
            (10.0, [0.0; 3], [0.0; 3]),
            (1.0, [0.5, -0.9, 1.3], [40.0, -25.0, 10.0]),
            (0.1, [0.5, -0.9, 1.3], [40.0, -25.0, 10.0]),
            (10.0, [0.5, -0.9, 1.3], [40.0, -25.0, 10.0]),
        ] {
            for (sides, cylinders) in [(256, 1), (48, 0)] {
                let part: Vec<Tri> = pin_with_a_wobbling_chamfer(sides)
                    .iter()
                    .map(|t| t.map(|v| v.map(|c| (f64::from(c) * scale) as f32)))
                    .collect();
                let moved = turned(&part, angles, shift.map(|c: f64| c * scale));
                let solid = prepare(&model_of(&moved)).expect("a valid solid");
                let brep = solid.brep_chords(true, true, true, true, false).unwrap();
                assert_eq!(
                    brep.cylindrical_faces, cylinders,
                    "{sides} sides, x{scale}, turned {angles:?}"
                );
                assert_eq!(brep.conical_faces, 0, "the chamfer is no cone");
            }
        }
    }

    /// The pin of [`pin_with_a_wobbling_chamfer`] with its wall in `fine` facets over one half of the way round and `coarse`
    /// over the other, with its axis through `(x, 0)`: the ring of the wall has chords that are as near its surface as the
    /// facets are on the first half and farther on the second.
    fn pin_in_two_meshes(fine: usize, coarse: usize, x: f64) -> Vec<Tri> {
        let angles: Vec<f64> = (0..fine)
            .map(|k| PI * k as f64 / fine as f64)
            .chain((0..coarse).map(|k| PI * (1.0 + k as f64 / coarse as f64)))
            .collect();
        let n = angles.len();
        let ring = |radius: f64, z: f64, k: usize| {
            let a = angles[k % n];
            // The upper ring of the chamfer wobbles off any cone.
            let wobble = if z == 12.0 {
                1.0 + 0.05 * (5.0 * a).sin()
            } else {
                1.0
            };
            [x + radius * wobble * a.cos(), radius * wobble * a.sin(), z]
        };
        let mut triangles: Vec<Tri> = Vec::new();
        let mut push = |t: [[f64; 3]; 3]| {
            // Outward from a point on the axis: the pin is star-shaped about it.
            let normal = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let out = sub(t[0], [x, 0.0, 6.0]);
            let t = if dot(normal, out) < 0.0 {
                [t[0], t[2], t[1]]
            } else {
                t
            };
            triangles.push(t.map(|v| v.map(|c| c as f32)));
        };
        for k in 0..n {
            let (a, b) = (ring(5.0, 0.0, k), ring(5.0, 0.0, k + 1));
            let (c, d) = (ring(5.0, 11.0, k + 1), ring(5.0, 11.0, k));
            let (e, f) = (ring(4.0, 12.0, k), ring(4.0, 12.0, k + 1));
            push([a, b, c]);
            push([a, c, d]);
            push([d, c, f]);
            push([d, f, e]);
            push([[x, 0.0, 0.0], b, a]);
            push([[x, 0.0, 12.0], e, f]);
        }
        triangles
    }

    #[test]
    fn a_wall_with_chords_off_along_part_of_its_rim_keeps_the_rest_within_what_the_file_declares() {
        // Two pins whose walls end against a chamfer that is no surface, along chords: the first is meshed evenly, its
        // chords are within the limit, and the file declares what they sag by; the second has its wall in fine facets over
        // one half of the way round and coarse ones over the other, chords far off. The wall of the second used to go back
        // to triangles as a whole; it gives back the facets beside the chords that are off and keeps the half whose chords
        // sag by no more than the file declares anyway, so two cylinders. Where the half that is kept would sag by more
        // than the file declares without it (the pin on its own, the first pin coarser), nothing is left of it, as before.
        // At every size, turned about a skew axis and moved.
        for (scale, angles, shift) in [
            (1.0, [0.0; 3], [0.0; 3]),
            (0.1, [0.0; 3], [0.0; 3]),
            (10.0, [0.0; 3], [0.0; 3]),
            (1.0, [0.5, -0.9, 1.3], [40.0, -25.0, 10.0]),
            (0.1, [0.5, -0.9, 1.3], [40.0, -25.0, 10.0]),
            (10.0, [0.5, -0.9, 1.3], [40.0, -25.0, 10.0]),
        ] {
            // (facets of the first pin, fine and coarse facets of the second, cylinders expected, whether a wall keeps
            // only some of its units: it saves the faces that its units would have been had it gone back whole)
            for (first, fine, coarse, cylinders, partial) in [
                (128, 192, 24, 2, true),
                (128, 256, 16, 2, true),
                (0, 192, 24, 0, false),
                (128, 128, 128, 2, false),
            ] {
                let mut part = if first > 0 {
                    pin_in_two_meshes(first, first, 0.0)
                } else {
                    Vec::new()
                };
                part.extend(pin_in_two_meshes(fine, coarse, 20.0));
                let part: Vec<Tri> = on_the_plate(&part)
                    .iter()
                    .map(|t| t.map(|v| v.map(|c| (f64::from(c) * scale) as f32)))
                    .collect();
                let moved = turned(&part, angles, shift.map(|c: f64| c * scale));
                let solid = prepare(&model_of(&moved)).expect("a valid solid");
                let brep = solid.brep_chords(true, true, true, true, false).unwrap();
                assert_eq!(
                    brep.cylindrical_faces, cylinders,
                    "{first}, then {fine} and {coarse} facets, x{scale}, turned {angles:?}"
                );
                assert_eq!(
                    brep.units_saved > 0,
                    partial,
                    "{first}, then {fine} and {coarse} facets, x{scale}, turned {angles:?}"
                );
            }
        }
    }

    #[test]
    fn the_file_of_a_torus_with_chords_is_a_closed_solid_of_the_right_volume() {
        let solid = prepare(&model_of(&rounded())).expect("a valid solid");
        let mut out = Vec::new();
        let options = StepOptions {
            created: Some(0),
            ..StepOptions::default()
        };
        write_step(&solid, &options, &mut out).unwrap();
        let text = String::from_utf8(out).expect("STEP files are ASCII");
        // Every reference resolves, every edge is shared by two faces that run along it in
        // opposite directions, every loop closes, and the volume is rebuilt from the file.
        let found = verify(&StepFile::parse(&text));
        assert_eq!((found.faces, found.tori, found.cylinders), (6, 1, 1));
        // The volume of the part: the sector prism less what the rounding takes off along the
        // arc (the corner of the profile, a square less a quarter disc, turned about the axis).
        let (radius, angle, height, edge) = (20.0, FRAC_PI_2, 10.0, 1.0);
        let corner = edge * edge * (radius - edge / 2.0)
            - (radius - edge) * PI * edge * edge / 4.0
            - edge * edge * edge / 3.0;
        let volume = angle / 2.0 * radius * radius * height - angle * corner;
        assert!(
            (found.volume - volume).abs() < 1e-6 * volume,
            "{} against {}",
            found.volume,
            volume
        );
    }

    /// How many edges of the curved faces of `brep` are straight, B-splines and circles, and the largest distance
    /// from the surfaces of its two faces of a point of a B-spline edge (a tenth of the way along, and so on).
    fn edges_of_the_curved_faces(brep: &Brep) -> ([usize; 3], f64) {
        let mut counts = [0; 3];
        let mut worst = 0.0f64;
        let mut seen = vec![false; brep.edges.len()];
        for face in brep
            .faces
            .iter()
            .filter(|f| matches!(f.surface, Surface::Curved(_)))
        {
            for o in brep.loops_of(face).iter().flat_map(|l| brep.edges_of(l)) {
                let e = o.edge as usize;
                if std::mem::replace(&mut seen[e], true) {
                    continue;
                }
                match brep.curves[e] {
                    Curve::Line => counts[0] += 1,
                    Curve::Spline(_) => {
                        counts[1] += 1;
                        let faces: Vec<&crate::brep::Face> = brep
                            .faces
                            .iter()
                            .filter(|f| {
                                brep.loops_of(f)
                                    .iter()
                                    .flat_map(|l| brep.edges_of(l))
                                    .any(|o| o.edge as usize == e)
                            })
                            .collect();
                        for p in brep.edge_points(e, 40) {
                            for f in &faces {
                                worst = worst.max(match f.surface {
                                    Surface::Curved(k) => brep.curved[k as usize].distance(p).abs(),
                                    _ => (dot(f.normal, p) - f.offset).abs(),
                                });
                            }
                        }
                    }
                    Curve::Circle { .. } => counts[2] += 1,
                }
            }
        }
        (counts, worst)
    }

    /// What the file declares as its uncertainty, at least a tenth of a micron (the writer's floor).
    fn declared(brep: &Brep) -> f64 {
        crate::step::UNCERTAINTY_MARGIN * brep.deviation.max(1e-7 / crate::step::UNCERTAINTY_MARGIN)
    }

    #[test]
    fn a_run_of_chords_between_two_faces_is_one_spline_edge_within_what_the_file_declares() {
        // The torus of the rounded sector ends against the two flat sides along its profile, a run of chords that is
        // one edge of two: the faces of the sector have two splines (and not a run of chords each), the two straight
        // edges of the wall against the sides and three circles, at every size, turned or not, at three meshes, and
        // the splines lie as near the surfaces as the file says.
        for steps in [(24, 16), (36, 24), (54, 36)] {
            for scale in [0.1, 1.0, 10.0] {
                for (angles, shift) in [
                    ([0.0; 3], [0.0; 3]),
                    ([0.5, -0.9, 1.3], [0.0; 3]),
                    ([0.0; 3], [100.0 * scale; 3]),
                ] {
                    let sector =
                        rounded_sector((20.0 * scale, FRAC_PI_2, 10.0 * scale), scale, steps);
                    let solid = prepare(&model_of(&turned(&sector, angles, shift))).unwrap();
                    let brep = solid.brep_chords(true, true, true, true, false).unwrap();
                    let (counts, worst) = edges_of_the_curved_faces(&brep);
                    let at = format!("{steps:?}, x{scale}, turned {angles:?}, moved {shift:?}");
                    assert_eq!(brep.toroidal_faces, 1, "{at}");
                    assert_eq!(counts, [2, 2, 3], "{at}: lines, splines, circles");
                    assert!(worst <= declared(&brep), "{at}: {worst} off");
                }
            }
        }
    }

    #[test]
    fn a_plane_that_cuts_a_cone_leaves_one_spline_edge_not_a_curve_in_pieces() {
        // A wedge of a cone cut by a tilted plane: the cut is one arc of an ellipse, an edge of two faces, whatever
        // the mesh makes of it (a chain of conic pieces, or of chords where the conic is no farther than a
        // tolerance off its chord). One spline, two straight edges (the wall against the planes through its
        // axis) and a circle, at every size, turned or not, at three meshes.
        for steps in [12, 18, 24] {
            for scale in [0.1, 1.0, 10.0] {
                for angles in [[0.0; 3], [0.5, -0.9, 1.3]] {
                    let wedge = cone_wedge_cut_by_a_tilted_plane(
                        (20.0 * scale, FRAC_PI_2, 12.0 * scale),
                        0.25,
                        steps,
                    );
                    let part = turned(&on_the_plate(&wedge), angles, [0.0; 3]);
                    let solid = prepare(&model_of(&part)).unwrap();
                    let brep = solid.brep_chords(true, true, true, true, false).unwrap();
                    let (counts, worst) = edges_of_the_curved_faces(&brep);
                    let at = format!("{steps} facets, x{scale}, turned {angles:?}");
                    assert_eq!(brep.conical_faces, 1, "{at}");
                    assert_eq!(counts, [2, 1, 1], "{at}: lines, splines, circles");
                    assert!(worst <= declared(&brep), "{at}: {worst} off");
                }
            }
        }
    }

    /// What the B-rep must be after its runs of chords are smoothed, whatever the shape: every loop a chain of edges,
    /// every edge used twice and the two ways, no vertex or edge left over, every spline from vertex to vertex, the
    /// start of every face a vertex of its outer loop, and the vertex of every vertex of the mesh a vertex.
    fn assert_a_closed_brep(brep: &Brep, at: &str) {
        let n = brep.points.len() as u32;
        let mut uses = vec![[0u32; 2]; brep.edges.len()];
        let mut used_vertex = vec![false; brep.points.len()];
        assert_eq!(brep.curves.len(), brep.edges.len(), "{at}");
        for (e, ends) in brep.edges.iter().enumerate() {
            for &v in ends {
                assert!(v < n, "{at}: edge {e} has the vertex {v} of {n}");
                used_vertex[v as usize] = true;
            }
        }
        assert!(
            used_vertex.iter().all(|&u| u),
            "{at}: a vertex that no edge has"
        );
        let start = |o: &Oriented| brep.edges[o.edge as usize][usize::from(!o.forward)];
        let end = |o: &Oriented| brep.edges[o.edge as usize][usize::from(o.forward)];
        for (f, face) in brep.faces.iter().enumerate() {
            for (k, l) in brep.loops_of(face).iter().enumerate() {
                let edges = brep.edges_of(l);
                assert!(!edges.is_empty(), "{at}: an empty loop in face {f}");
                for (i, o) in edges.iter().enumerate() {
                    assert_eq!(
                        end(o),
                        start(&edges[(i + 1) % edges.len()]),
                        "{at}: face {f} is no chain at {i}"
                    );
                    uses[o.edge as usize][usize::from(o.forward)] += 1;
                }
                if k == 0 {
                    assert!(
                        edges.iter().any(|o| start(o) == face.origin),
                        "{at}: the start of face {f} is not in its outer loop"
                    );
                }
            }
        }
        for (e, u) in uses.iter().enumerate() {
            assert_eq!(
                *u,
                [1, 1],
                "{at}: edge {e} is used {u:?} (backward, forward)"
            );
            if let Curve::Spline(i) = brep.curves[e] {
                let curve = &brep.splines[i as usize];
                let [a, b] = brep.edges[e];
                let size = norm(brep.points[a as usize]).max(1.0);
                for (t, v) in [(0.0, a), (1.0, b)] {
                    assert!(
                        norm(sub(curve.point(t), brep.points[v as usize])) < 1e-6 * size,
                        "{at}: spline {e} is off its vertex"
                    );
                }
            }
        }
        assert!(
            brep.node_of.iter().all(|&x| x == u32::MAX || x < n),
            "{at}: a node of the mesh that is no vertex"
        );
    }

    /// The faces of every edge of `brep` (two, or one twice) and the faces with an edge along their seam.
    fn faces_of_the_edges(brep: &Brep) -> (Vec<Vec<usize>>, Vec<bool>) {
        let mut of = vec![Vec::new(); brep.edges.len()];
        let mut seam = vec![false; brep.faces.len()];
        for (f, face) in brep.faces.iter().enumerate() {
            for o in brep.loops_of(face).iter().flat_map(|l| brep.edges_of(l)) {
                if of[o.edge as usize].contains(&f) {
                    seam[f] = true;
                }
                of[o.edge as usize].push(f);
            }
        }
        (of, seam)
    }

    /// A stadium (two flat sides and two half circles of radius `6 s`) standing `20 s` high, whose cap is a plane a
    /// tenth of a degree off square: the cap meets each half circle along an arc of an ellipse, a B-spline that goes
    /// on straight into the line where the cap meets a flat side.
    fn stadium_with_a_cap_a_hair_off_square(s: f64, steps: usize) -> Vec<Tri> {
        let mut profile: Vec<[f32; 2]> = Vec::new();
        for (x, from, to) in [
            (10.0 * s, -FRAC_PI_2, FRAC_PI_2),
            (-10.0 * s, FRAC_PI_2, 3.0 * FRAC_PI_2),
        ] {
            profile.extend(
                arc((x, 0.0), 6.0 * s, from, to, steps)
                    .into_iter()
                    .map(|(x, y)| [x as f32, y as f32]),
            );
        }
        let top = (20.0 * s) as f32;
        let mut shape = prism(&profile, 0.0, top);
        for corner in shape.iter_mut().flatten().filter(|c| c[2] == top) {
            corner[2] += (0.002 * f64::from(corner[0])) as f32;
        }
        shape
    }

    /// For every end of a B-spline edge that a straight edge goes on from within 2 degrees (`TANGENT_COSINE`), how
    /// far the curve leaves it from leaving along it: one plus the cosine of the angle between the two.
    fn ends_off_a_straight_edge(brep: &Brep) -> Vec<f64> {
        let mut off = Vec::new();
        for (e, curve) in brep.curves.iter().enumerate() {
            let Curve::Spline(i) = curve else { continue };
            let spline = &brep.splines[*i as usize];
            let [a, b] = brep.edges[e];
            for (v, into) in [
                (a, spline.tangent(0.0)),
                (b, spline.tangent(1.0).map(|x| -x)),
            ] {
                for (n, ends) in brep.edges.iter().enumerate() {
                    if n == e || !matches!(brep.curves[n], Curve::Line) || !ends.contains(&v) {
                        continue;
                    }
                    let other =
                        brep.points[(if ends[0] == v { ends[1] } else { ends[0] }) as usize];
                    let away = sub(other, brep.points[v as usize]);
                    let cosine = dot(into, away) / (norm(into) * norm(away));
                    if cosine <= -0.9994 {
                        off.push(1.0 + cosine);
                    }
                }
            }
        }
        off
    }

    #[test]
    fn the_brep_with_its_runs_smoothed_is_a_closed_one_with_the_same_faces_and_only_corners_of_two_edges_gone()
     {
        let mut shapes: Vec<(String, Vec<Tri>)> = Vec::new();
        for s in [1.0, 10.0] {
            for steps in [(12, 8), (24, 16), (40, 30)] {
                shapes.push((
                    format!("sector {steps:?} x{s}"),
                    rounded_sector((20.0 * s, FRAC_PI_2, 10.0 * s), s, steps),
                ));
            }
            for steps in [6usize, 12, 30] {
                for slope in [0.25, 0.9] {
                    let wedge = cone_wedge_cut_by_a_tilted_plane(
                        (20.0 * s, FRAC_PI_2, 12.0 * s),
                        slope,
                        steps,
                    );
                    shapes.push((
                        format!("cone wedge {steps} slope {slope} x{s}"),
                        on_the_plate(&wedge),
                    ));
                }
            }
            for steps in [3usize, 8] {
                shapes.push((
                    format!("rounded box {steps} x{s}"),
                    rounded_box((40.0 * s, 30.0 * s, 20.0 * s), 4.0 * s, steps),
                ));
                shapes.push((
                    format!("mitre block {steps} x{s}"),
                    mitre_block((40.0 * s, 30.0 * s, 20.0 * s), 4.0 * s, steps),
                ));
            }
            for sides in [24usize, 96] {
                shapes.push((
                    format!("slanted pin {sides} x{s}"),
                    slanted_pin(6.0 * s, 20.0 * s, 0.4, sides),
                ));
            }
            shapes.push((
                format!("pin with a cap a hair off square x{s}"),
                slanted_pin(6.0 * s, 20.0 * s, 0.002, 192),
            ));
            shapes.push((
                format!("stadium with a cap a hair off square x{s}"),
                stadium_with_a_cap_a_hair_off_square(s, 48),
            ));
            for (columns, nodes) in [(48usize, 8usize), (96, 8)] {
                shapes.push((
                    format!("cross hole {columns},{nodes} x{s}"),
                    pin_with_cross_hole(6.0 * s, 30.0 * s, 2.5 * s, 15.0 * s, columns, nodes, true),
                ));
            }
            for round in [true, false] {
                shapes.push((
                    format!("slab top edge round={round} x{s}"),
                    slab_with_top_edge(
                        (60.0 * s, 40.0 * s, 10.0 * s),
                        6.0 * s,
                        2.0 * s,
                        round,
                        (8, 8),
                    ),
                ));
            }
        }
        let (mut cases, mut merged, mut removed_total) = (0, 0, 0);
        for (name, shape) in &shapes {
            for angles in [[0.0; 3], [0.5, -0.9, 1.3]] {
                for fit in [false, true] {
                    let Ok(solid) = prepare(&model_of(&turned(shape, angles, [0.0; 3]))) else {
                        continue;
                    };
                    let Ok(before) = solid.brep_all(true, true, true, true, (true, fit)) else {
                        continue;
                    };
                    let at = format!("{name} turned {angles:?} fit {fit}");
                    let mut after = before.clone();
                    after.smooth_chords();
                    assert_a_closed_brep(&after, &at);
                    // An end of a spline that a straight edge goes on from within 2 degrees leaves along that edge.
                    for off in ends_off_a_straight_edge(&after) {
                        assert!(off <= 1e-9, "{at}: a curve leaves a straight edge by {off}");
                    }
                    // The same faces on the same surfaces, no more declared, no more edges.
                    assert_eq!(before.faces.len(), after.faces.len(), "{at}");
                    for (a, b) in before.faces.iter().zip(&after.faces) {
                        assert_eq!(
                            (a.surface, a.same_sense, a.merged),
                            (b.surface, b.same_sense, b.merged),
                            "{at}"
                        );
                    }
                    assert!(after.deviation <= before.deviation, "{at}");
                    // ...and covers what is left of the chords: the middle of every straight edge beside a curved face.
                    let (faces_after, _) = faces_of_the_edges(&after);
                    for (e, faces) in faces_after.iter().enumerate() {
                        let curved =
                            |f: &usize| matches!(after.faces[*f].surface, Surface::Curved(_));
                        if !matches!(after.curves[e], Curve::Line) || !faces.iter().any(curved) {
                            continue;
                        }
                        let middle = after.edge_points(e, 2)[1];
                        for f in faces {
                            let off = match after.faces[*f].surface {
                                Surface::Curved(k) => {
                                    after.curved[k as usize].distance(middle).abs()
                                }
                                _ => (dot(after.faces[*f].normal, middle) - after.faces[*f].offset)
                                    .abs(),
                            };
                            assert!(
                                off <= after.deviation * (1.0 + 1e-9) + 1e-12,
                                "{at}: a chord is off by {off} of {}",
                                after.deviation
                            );
                        }
                    }
                    assert!(after.edges.len() <= before.edges.len(), "{at}");
                    // A vertex that is gone had two edges, of the same two faces, which are no facets: no seam of
                    // a face, and the two edges, if they were straight, turned by fifteen degrees or less.
                    let kept: std::collections::HashSet<[u64; 3]> =
                        after.points.iter().map(|p| p.map(f64::to_bits)).collect();
                    let (faces_of, seam) = faces_of_the_edges(&before);
                    let mut at_vertex = vec![Vec::new(); before.points.len()];
                    for (e, ends) in before.edges.iter().enumerate() {
                        for &v in ends {
                            at_vertex[v as usize].push(e);
                        }
                    }
                    for (v, p) in before.points.iter().enumerate() {
                        if kept.contains(&p.map(f64::to_bits)) {
                            continue;
                        }
                        removed_total += 1;
                        let [a, b] = at_vertex[v][..] else {
                            panic!("{at}: a vertex of {} edges is gone", at_vertex[v].len());
                        };
                        assert_eq!(
                            faces_of[a], faces_of[b],
                            "{at}: a vertex between edges of different faces is gone"
                        );
                        assert!(
                            faces_of[a].iter().all(|&f| !seam[f]),
                            "{at}: a vertex beside a seam is gone"
                        );
                        if let [Curve::Line, Curve::Line] = [before.curves[a], before.curves[b]] {
                            let away = |e: usize| {
                                let [x, y] = before.edges[e];
                                let other = if x as usize == v { y } else { x };
                                sub(before.points[other as usize], *p)
                            };
                            let (u, w) = (away(a), away(b));
                            assert!(
                                dot(u, w) <= -0.9659 * norm(u) * norm(w),
                                "{at}: a corner is gone"
                            );
                        }
                    }
                    cases += 1;
                    merged += before.edges.len() - after.edges.len();
                }
            }
        }
        assert!(
            cases > 60 && removed_total > 100 && merged > 100,
            "{cases} cases, {removed_total} vertices gone, {merged} edges"
        );
    }

    #[test]
    fn a_plane_across_a_cone_or_a_hair_off_square_to_a_pin_meets_it_along_one_edge() {
        // A cone cut by a tilted plane, along an arc of an ellipse, and a pin whose cap is a tenth of a degree off square
        // (`PLANE_ANGLE` takes it for square, and its corners are up to a thousandth of the radius off any circle): the
        // edge is the curve where the two surfaces cross, one B-spline, and the rest is straight or the circle of the
        // foot. The mesh has a chord for every column of facets, and the edge was as many as these until the runs of
        // chords were smoothed (a ring that goes all round, and a face with a seam, never are).
        for s in [0.1, 1.0, 10.0] {
            let wedge = cone_wedge_cut_by_a_tilted_plane((20.0 * s, FRAC_PI_2, 12.0 * s), 0.25, 24);
            let pin = slanted_pin(6.0 * s, 20.0 * s, 0.002, 192);
            for (name, shape, edges) in [("cone wedge", wedge, (7, 1, 1)), ("pin", pin, (1, 1, 1))]
            {
                for angles in [[0.0; 3], [0.5, -0.9, 1.3]] {
                    let part = on_the_plate(&turned(&shape, angles, [0.0; 3]));
                    let solid = prepare(&model_of(&part)).expect("a valid solid");
                    let brep = solid
                        .brep_all(true, true, true, true, (true, true))
                        .unwrap();
                    let count = |wanted: fn(&Curve) -> bool| {
                        brep.curves.iter().filter(|c| wanted(c)).count()
                    };
                    assert_eq!(
                        (
                            count(|c| matches!(c, Curve::Line)),
                            count(|c| matches!(c, Curve::Spline(_))),
                            count(|c| matches!(c, Curve::Circle { .. })),
                        ),
                        edges,
                        "{name} x{s} turned {angles:?}: lines, splines and circles"
                    );
                }
            }
        }
    }

    #[test]
    fn a_curve_of_two_surfaces_that_leaves_a_straight_edge_a_degree_off_is_turned_along_it() {
        // The ends of the two arcs of the stadium are turned a degree away, as the corners of a noisy mesh leave
        // them (the arcs are no run: each goes between two corners of the part), and smoothing turns them back.
        for s in [0.1, 1.0, 10.0] {
            for angles in [[0.0; 3], [0.5, -0.9, 1.3]] {
                let part = on_the_plate(&turned(
                    &stadium_with_a_cap_a_hair_off_square(s, 48),
                    angles,
                    [0.0; 3],
                ));
                let mut brep = prepare(&model_of(&part))
                    .expect("a valid solid")
                    .brep_all(true, true, true, true, (true, true))
                    .unwrap();
                let at = format!("x{s} turned {angles:?}");
                let (sin, cos) = 1.0f64.to_radians().sin_cos();
                for curve in &brep.curves {
                    let Curve::Spline(i) = curve else { continue };
                    let spline = &mut brep.splines[*i as usize];
                    let (first, last) = (spline.points[0], spline.points[spline.points.len() - 1]);
                    let turn = |t: [f64; 3]| {
                        let unit = t.map(|x| x / norm(t));
                        let helper = if unit[2].abs() < 0.9 {
                            [0.0, 0.0, 1.0]
                        } else {
                            [1.0, 0.0, 0.0]
                        };
                        let side = cross(unit, helper);
                        let side = side.map(|x| x / norm(side));
                        let across = cross(side, unit);
                        Some(std::array::from_fn(|k| unit[k] * cos + across[k] * sin))
                    };
                    let ends = [turn(spline.tangent(0.0)), turn(spline.tangent(1.0))];
                    spline.set_ends(first, last, ends);
                }
                // The arcs set the deviation that the file declares and smoothing never raises it: leave room, as the
                // other faces of a part do, for a curve turned back that is a hair farther off than it was.
                brep.deviation *= 2.0;
                let before = ends_off_a_straight_edge(&brep);
                assert_eq!(before.len(), 4, "{at}: the ends beside a straight edge");
                assert!(
                    before.iter().all(|&off| off > 1e-5),
                    "{at}: turned: {before:?}"
                );
                brep.smooth_chords();
                let after = ends_off_a_straight_edge(&brep);
                assert_eq!(after.len(), 4, "{at}");
                assert!(after.iter().all(|&off| off <= 1e-9), "{at}: {after:?}");
            }
        }
    }

    #[test]
    fn an_outline_too_long_to_judge_keeps_its_chords_and_a_shorter_limit_is_the_only_difference() {
        // The torus of the rounded sector has an outline of a few dozen points once its edges are cut in pieces: with
        // a limit under that the runs of chords stay as they are, with the limit of the program they are two splines.
        for scale in [0.1, 1.0, 10.0] {
            for angles in [[0.0; 3], [0.5, -0.9, 1.3]] {
                let sector =
                    rounded_sector((20.0 * scale, FRAC_PI_2, 10.0 * scale), scale, (36, 24));
                let solid = prepare(&model_of(&turned(&sector, angles, [0.0; 3]))).unwrap();
                let before = solid
                    .brep_all(true, true, true, true, (true, false))
                    .unwrap();
                let at = format!("x{scale}, turned {angles:?}");
                let mut short = before.clone();
                short.smooth_chords_within(20);
                assert_eq!(
                    edges_of_the_curved_faces(&short).0,
                    edges_of_the_curved_faces(&before).0,
                    "{at}"
                );
                assert_eq!(short.edges.len(), before.edges.len(), "{at}");
                let mut long = before.clone();
                long.smooth_chords();
                assert_eq!(edges_of_the_curved_faces(&long).0, [2, 2, 3], "{at}");
                assert!(
                    edges_of_the_curved_faces(&before).0[0] > 20,
                    "{at}: chords to begin with"
                );
            }
        }
    }

    #[test]
    fn a_face_that_starts_at_a_vertex_that_goes_starts_at_another_of_its_outer_loop() {
        // The start of the torus of the rounded sector is moved to a vertex in the middle of a run of chords (where a
        // loop may begin): smoothed, the vertex is gone and the face starts at one of its outer loop.
        for scale in [0.1, 1.0, 10.0] {
            for angles in [[0.0; 3], [0.5, -0.9, 1.3]] {
                let sector =
                    rounded_sector((20.0 * scale, FRAC_PI_2, 10.0 * scale), scale, (36, 24));
                let solid = prepare(&model_of(&turned(&sector, angles, [0.0; 3]))).unwrap();
                let before = solid
                    .brep_all(true, true, true, true, (true, false))
                    .unwrap();
                let at = format!("x{scale}, turned {angles:?}");
                let mut once = before.clone();
                once.smooth_chords();
                let kept: std::collections::HashSet<[u64; 3]> =
                    once.points.iter().map(|p| p.map(f64::to_bits)).collect();
                let torus = before
                    .faces
                    .iter()
                    .position(|f| matches!(f.surface, Surface::Curved(k) if before.curved[k as usize].kind() == crate::curved::Kind::Torus))
                    .expect("a torus");
                let outer = &before.loops_of(&before.faces[torus])[0];
                let gone = before
                    .edges_of(outer)
                    .iter()
                    .map(|o| before.edges[o.edge as usize][usize::from(!o.forward)])
                    .find(|&v| !kept.contains(&before.points[v as usize].map(f64::to_bits)))
                    .expect("a vertex of the torus that goes");
                let mut moved = before.clone();
                moved.faces[torus].origin = gone;
                moved.smooth_chords();
                assert_a_closed_brep(&moved, &at);
            }
        }
    }

    #[test]
    fn a_curve_farther_from_the_surfaces_than_the_file_declares_is_not_kept() {
        // The rounded sector with the uncertainty of its file taken down to nothing: the splines that would stand for
        // its runs of chords are a hair off the surfaces all the same, which that does not allow, so the chords stay.
        for scale in [1.0, 10.0] {
            let sector = rounded_sector((20.0 * scale, FRAC_PI_2, 10.0 * scale), scale, (36, 24));
            let solid = prepare(&model_of(&turned(&sector, [0.5, -0.9, 1.3], [0.0; 3]))).unwrap();
            let before = solid
                .brep_all(true, true, true, true, (true, false))
                .unwrap();
            let mut exact = before.clone();
            (exact.deviation, exact.exact_deviation) = (0.0, 0.0);
            exact.smooth_chords();
            assert_eq!(exact.edges.len(), before.edges.len(), "x{scale}");
            let mut declared = before.clone();
            declared.smooth_chords();
            assert!(declared.edges.len() < before.edges.len(), "x{scale}");
        }
    }

    /// A pin of radius 5 and height 10, 48 facets round, with its top edge rounded by 0.02 in 4 steps, or (with `hole`) a
    /// washer of that size with a hole of radius 2 whose top edge is rounded in the same way: a ring fillet 250 times as
    /// long as it is wide, a torus whose major radius is 250 times its minor one. At `scale` times that size, moved by
    /// `at` (times `scale`) along the first axis.
    fn part_with_a_thin_ring(hole: bool, scale: f64, at: f64) -> Vec<Tri> {
        let (round, height) = (0.02, 10.0);
        let profile = if hole {
            let mut profile = vec![(2.0, 0.0), (5.0, 0.0), (5.0, height)];
            profile.extend(arc((2.0 + round, height - round), round, FRAC_PI_2, PI, 4));
            profile
        } else {
            let mut profile = vec![(0.0, 0.0), (5.0, 0.0), (5.0, height - round)];
            profile.extend(
                arc((5.0 - round, height - round), round, 0.0, FRAC_PI_2, 4)
                    .into_iter()
                    .skip(1),
            );
            profile.push((0.0, height));
            profile
        };
        let profile: Vec<(f64, f64)> = profile
            .iter()
            .map(|&(r, z)| (r * scale, z * scale))
            .collect();
        turned(&revolution(&profile, 48), [0.0; 3], [at * scale, 0.0, 0.0])
    }

    #[test]
    fn a_thin_ring_beside_wide_faces_stays_a_face_when_only_the_wide_cap_made_it_thin() {
        // The torus of the rounded sector on the origin needs the wide cap, which raises what the file declares to where
        // the ring fillet, 0.03 across, is narrower than 64 deviations: it used to go back to triangles, a few hundred of
        // them. Its own corners and chords are off its surfaces by nothing, and it is a face again, the ring and the
        // torus of the sector, ten faces in all, in a file that declares what it did. A pin and a washer, at every size,
        // turned or not, moved or not, at three meshes of the sector.
        for hole in [false, true] {
            for steps in [(24, 16), (27, 18), (36, 24)] {
                for scale in [0.1, 1.0, 10.0] {
                    for (angles, shift) in [
                        ([0.0; 3], [0.0; 3]),
                        ([0.5, -0.9, 1.3], [0.0; 3]),
                        ([0.0; 3], [100.0 * scale; 3]),
                    ] {
                        let sector =
                            rounded_sector((20.0 * scale, FRAC_PI_2, 10.0 * scale), scale, steps);
                        let both = [part_with_a_thin_ring(hole, scale, -30.0), sector].concat();
                        let solid = prepare(&model_of(&turned(&both, angles, shift))).unwrap();
                        let brep = solid.brep_chords(true, true, true, true, false).unwrap();
                        let share = crate::precision::BOUNDARY_RELATIVE
                            * crate::precision::diameter(&solid.mesh.vertices);
                        let at = format!(
                            "hole {hole}, {steps:?}, x{scale}, turned {angles:?}, moved {shift:?}"
                        );
                        assert_eq!(brep.toroidal_faces, 2, "{at}: {} faces", brep.faces.len());
                        assert!(brep.faces.len() < 20, "{at}: {} faces", brep.faces.len());
                        assert!(brep.deviation <= share, "{at}");
                        assert_a_closed_brep(&brep, &at);
                    }
                }
            }
        }
    }

    #[test]
    fn where_the_faces_are_counted_by_patches_the_thin_ring_is_not_given_back() {
        // `--nurbs` counts a patch of loose triangles as one face, so the build that gives the thin ring back to the file
        // (see above) is left out there: the ring stays the triangles it was, at every size.
        for scale in [0.1, 1.0, 10.0] {
            let sector = rounded_sector((20.0 * scale, FRAC_PI_2, 10.0 * scale), scale, (36, 24));
            let both = [part_with_a_thin_ring(false, scale, -30.0), sector].concat();
            let mut solid = prepare(&model_of(&both)).unwrap();
            let with = solid.brep_chords(true, true, true, true, false).unwrap();
            solid.patch_faces = true;
            let without = solid.brep_chords(true, true, true, true, false).unwrap();
            assert_eq!(with.toroidal_faces, 2, "x{scale}");
            assert!(without.toroidal_faces < 2, "x{scale}");
            assert!(without.faces.len() > with.faces.len(), "x{scale}");
        }
    }
}
