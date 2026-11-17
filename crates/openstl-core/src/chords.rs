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
//! by more than the vertices inside a face (the model E has fillets of 0.3 mm whose vertices are
//! nearly all on an edge, off by up to 1e-3). `Regions::boundary_tolerance` is how far, and a
//! chord ([`chord_limit`]) or a corner beyond it sends the face back to its triangles.

/// How far from its surfaces a chord may be, in millimetres, never more than this however
/// coarse the facets of the surfaces are: a fillet of a tenth of a millimetre made of a few
/// facets is better left as triangles than declared with an uncertainty of that size.
const CHORD_CAP: f64 = 2e-3;
/// A chord is a mesh edge between two corners that lie on the surfaces, and it lies inside them
/// by the sag of the facets beside it: the edge is as faithful as the facets of the same face
/// are, up to this many times their sag.
const CHORD_SAG_SHARE: f64 = 1.5;

/// How far from its surfaces the middle of a chord may be, given the `boundary` limit and the
/// `sag` of the facets of the faces it bounds (the farthest a facet is from its surface): the
/// larger of the two (a chord is not held tighter than the mesh is itself), but never beyond the
/// cap.
pub(crate) fn chord_limit(boundary: f64, sag: f64) -> f64 {
    (CHORD_SAG_SHARE * sag)
        .max(boundary)
        .min(CHORD_CAP.max(boundary))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solid::prepare;
    use crate::step::testkit::{StepFile, verify};
    use crate::step::{StepOptions, write_step};
    use crate::testutil::{Tri, model_of, rounded_sector};
    use std::f64::consts::{FRAC_PI_2, PI};

    #[test]
    fn a_chord_is_as_faithful_as_the_facets_beside_it_up_to_a_cap() {
        // Facets that sag by a micron allow chords of a micron and a half...
        assert_eq!(chord_limit(6.7e-4, 1e-3), 1.5e-3);
        // ...no tighter than the boundary limit...
        assert_eq!(chord_limit(1e-3, 1e-5), 1e-3);
        // ...and never past the cap, whatever the facets do.
        assert_eq!(chord_limit(1e-3, 0.5), 2e-3);
        // A boundary limit above the cap (a file with a coarse lattice) rules.
        assert_eq!(chord_limit(5e-3, 0.5), 5e-3);
    }

    /// A sector of a disc 20 across the arc and 10 tall whose edge along the arc is rounded by 1:
    /// the wall along the arc, a quarter of a torus over it, and flat faces (two of them planes
    /// through the axis) where the torus ends along its profile.
    fn rounded() -> Vec<Tri> {
        rounded_sector((20.0, FRAC_PI_2, 10.0), 1.0, (36, 24))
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
}
