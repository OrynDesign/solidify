// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The guard of `Brep::translate`: a part that stands far from the origin in its file is read
//! about a centre and moved back as a finished B-rep, so every number of the result that is a
//! position (a vertex, the centre of a circle, the origin of a surface, the axis point of a
//! cylinder, a pole of a B-spline) has to be moved by the offset, and nothing else. A field that
//! `translate` forgets does not show in the box of the part nor in the faces it has: the faces
//! are the same, one of them is somewhere else. There are two readers of the B-rep and the guard
//! judges both, because each one sees fields that the other does not (a free-form wall has an
//! origin that the face report says and the STEP file does not):
//!
//! * the STEP file of the part far away is judged by the independent reader (`step/testkit.rs`:
//!   every vertex on its surface and every end of an edge on its curve, within the uncertainty the
//!   file declares) and compared, position by position, with the file of the same part at the
//!   origin, which has to be it moved by the shift;
//! * the analysis (the face report: the point of an axis, the apex, the centre, the offset of a
//!   plane, the box of a face) of the two models says the same, the positions moved by the shift.
//!
//! The parts below make between them every kind of surface and curve that the writer can say.

use std::collections::{HashMap, HashSet};

use super::testing::{ascii_stl_at, model_from, step_of};
use crate::inspect::{Face, Geometry};
use crate::step::testkit::{StepFile, Verified, refs, verify};
use crate::testutil::{
    Tri, arc, counterbore_beside_countersink, ellipse, holed_prism, pin_with_cross_hole,
    revolution, rounded_box, slab_with_top_edge, square_with_round_hole, staggered_plate, turned,
};
use crate::{FaceMode, InputFormat, LoadedModel, analyse, stl};

/// Where the far files put the parts: far on every axis (the offset of the model has to have all
/// three components, or a coordinate that `translate` forgets would not show), and along none of
/// the axes of the parts.
pub(crate) const SHIFT: [f64; 3] = [600.0, -450.0, 300.0];

/// What the positions of two files may differ by when they are the same file: the writer rounds a
/// computed position to a thousandth of the uncertainty it declares, and the two readings of
/// the numbers differ by the last digit of the text (1e-6). A position that `translate` forgets is
/// off by the shift, 300 or more.
const SAME: f64 = 1e-4;

/// A part of the guard: its name and its triangles.
pub(crate) type Part = (&'static str, Vec<Tri>);

/// The parts: planes and cylinders (a plate with a round hole), a cone (a chamfer), a torus (a
/// rounded rim), spheres (a dome, the corners of a rounded box), free-form walls swept by a
/// B-spline (an oval, and a plate whose nodes stand at different heights), circles, and B-spline
/// edges where surfaces cross (a pin with a hole across it, a countersink that reaches the wall
/// of a pocket). Each one stands as it is and turned about a skew axis, so that no axis lies
/// along the shift and none of the directions is round.
pub(crate) fn every_kind() -> Vec<Part> {
    use std::f64::consts::FRAC_PI_2;
    let (outer, inner) = square_with_round_hole(20.0, 16, 6.0);
    let plate = holed_prism(&outer, &inner, 0.0, 8.0);
    let mut rim = vec![(0.0, 0.0), (5.0, 0.0)];
    rim.extend(arc((3.5, 10.5), 1.5, 0.0, FRAC_PI_2, 24));
    rim.push((0.0, 12.0));
    let mut dome = vec![(0.0, 0.0), (6.0, 0.0)];
    dome.extend(arc((0.0, 14.0), 6.0, 0.0, FRAC_PI_2, 24));
    let oval = holed_prism(
        &ellipse(64, 12.0, 8.0, [0.0, 0.0], 0.0),
        &ellipse(64, 5.0, 2.0, [0.0, 0.0], 0.0),
        0.0,
        6.0,
    );
    let base: Vec<Part> = vec![
        ("a plate with a round hole", plate),
        (
            "a chamfered pin",
            revolution(
                &[
                    (0.0, 0.0),
                    (5.0, 0.0),
                    (5.0, 11.0),
                    (4.0, 12.0),
                    (0.0, 12.0),
                ],
                48,
            ),
        ),
        ("a rounded rim", revolution(&rim, 48)),
        ("a dome", revolution(&dome, 48)),
        (
            "a box with every edge rounded",
            rounded_box((40.0, 30.0, 20.0), 4.0, 12),
        ),
        (
            "a slab with a rounded top edge",
            slab_with_top_edge((40.0, 30.0, 10.0), 6.0, 2.0, true, (12, 12)),
        ),
        ("an oval plate with an oval hole", oval),
        (
            "a pin with a hole across it",
            pin_with_cross_hole(6.0, 30.0, 2.5, 15.0, 48, 64, true),
        ),
        (
            "a plate whose nodes are at different heights",
            staggered_plate(
                &|t: f64| [12.0 * t.cos(), 8.0 * t.sin()],
                &[0.0, 1.1, 2.3, 3.9, 4.7, 6.0],
                72,
            ),
        ),
        (
            "a countersink that reaches the wall of a pocket",
            counterbore_beside_countersink(0.0),
        ),
    ];
    let mut parts = Vec::new();
    for (name, triangles) in base {
        let moved = turned(&triangles, [0.3, -0.5, 0.9], [4.0, -3.0, 2.0]);
        parts.push((name, triangles));
        parts.push((name, moved));
    }
    parts
}

/// The numbers of a `CARTESIAN_POINT` or a `DIRECTION`.
fn triple(args: &str) -> [f64; 3] {
    let inner = &args[args.rfind('(').expect("a tuple") + 1..];
    let inner = &inner[..inner.find(')').expect("the end of the tuple")];
    let numbers: Vec<f64> = inner
        .split(',')
        .map(|n| n.trim().parse().expect("a number"))
        .collect();
    numbers.try_into().expect("a triple")
}

/// The positions and the directions that the solids of the file are made of, found from the solids
/// down through every reference (so the placement that stands at the origin of the file, which
/// no solid uses, is not one of them).
fn what_the_solids_say(file: &StepFile) -> (Vec<[f64; 3]>, Vec<[f64; 3]>) {
    let mut todo: Vec<u64> = ["MANIFOLD_SOLID_BREP", "BREP_WITH_VOIDS"]
        .iter()
        .flat_map(|name| file.ids_named(name))
        .collect();
    assert!(!todo.is_empty(), "the file has no solid");
    let mut seen: HashSet<u64> = todo.iter().copied().collect();
    let (mut points, mut directions) = (Vec::new(), Vec::new());
    while let Some(id) = todo.pop() {
        let entity = &file.entities[&id];
        match entity.name.as_str() {
            "CARTESIAN_POINT" => points.push(triple(&entity.args)),
            "DIRECTION" => directions.push(triple(&entity.args)),
            _ => {}
        }
        for target in refs(&entity.args) {
            if seen.insert(target) {
                todo.push(target);
            }
        }
    }
    (points, directions)
}

/// Whether `a` and `b` have the same members to within `tolerance`, each lying near one of the
/// other, whatever the order and however many times a member is written (the writer shares what
/// repeats, and the two files may share differently two numbers that differ by a hair).
fn same_members(name: &str, what: &str, a: &[[f64; 3]], b: &[[f64; 3]], tolerance: f64) {
    const CELL: f64 = 1e-3;
    let cell = |p: &[f64; 3]| -> [i64; 3] { std::array::from_fn(|i| (p[i] / CELL).floor() as i64) };
    let index = |points: &[[f64; 3]]| {
        let mut cells: HashMap<[i64; 3], Vec<[f64; 3]>> = HashMap::new();
        for p in points {
            cells.entry(cell(p)).or_default().push(*p);
        }
        cells
    };
    let near = |cells: &HashMap<[i64; 3], Vec<[f64; 3]>>, p: &[f64; 3]| -> bool {
        let at = cell(p);
        (-1..=1).any(|dx| {
            (-1..=1).any(|dy| {
                (-1..=1).any(|dz| {
                    cells
                        .get(&[at[0] + dx, at[1] + dy, at[2] + dz])
                        .is_some_and(|members| {
                            members.iter().any(|q| {
                                (0..3).map(|i| (p[i] - q[i]).powi(2)).sum::<f64>().sqrt()
                                    <= tolerance
                            })
                        })
                })
            })
        })
    };
    let (of_a, of_b) = (index(a), index(b));
    for p in a {
        assert!(
            near(&of_b, p),
            "{name}: {what} {p:?} of the first file is not in the second"
        );
    }
    for p in b {
        assert!(
            near(&of_a, p),
            "{name}: {what} {p:?} of the second file is not in the first"
        );
    }
}

/// What the face report says of a face, as a row of numbers: its kind, the numbers that do not
/// depend on where the part stands, and the positions that do, moved by `shift` (for a plane the
/// offset, which moves by the normal `.` shift; for the face its box).
fn signature(face: &Face, shift: [f64; 3]) -> Vec<f64> {
    let moved = |p: &[f64; 3]| -> [f64; 3] { std::array::from_fn(|i| p[i] + shift[i]) };
    let mut row: Vec<f64> = Vec::new();
    match &face.geometry {
        Geometry::Plane { normal, offset } => {
            row.push(0.0);
            row.extend(normal);
            row.push(offset + (0..3).map(|i| normal[i] * shift[i]).sum::<f64>());
        }
        Geometry::Cylinder {
            point,
            axis,
            radius,
            length,
            concave,
        } => {
            row.push(1.0);
            row.extend(moved(point));
            row.extend(axis);
            row.extend([*radius, *length, f64::from(*concave)]);
        }
        Geometry::Cone {
            apex,
            axis,
            half_angle,
            length,
            concave,
        } => {
            row.push(2.0);
            row.extend(moved(apex));
            row.extend(axis);
            row.extend([*half_angle, *length, f64::from(*concave)]);
        }
        Geometry::Torus {
            centre,
            axis,
            major,
            minor,
            concave,
        } => {
            row.push(3.0);
            row.extend(moved(centre));
            row.extend(axis);
            row.extend([*major, *minor, f64::from(*concave)]);
        }
        Geometry::Sphere {
            centre,
            radius,
            concave,
        } => {
            row.push(4.0);
            row.extend(moved(centre));
            row.extend([*radius, f64::from(*concave)]);
        }
        Geometry::FreeForm {
            origin,
            axis,
            control_points,
            length,
            concave,
        } => {
            row.push(5.0);
            row.extend(moved(origin));
            row.extend(axis);
            row.extend([*control_points as f64, *length, f64::from(*concave)]);
        }
        Geometry::Leftover => row.push(6.0),
    }
    row.extend(moved(&face.bounds[0]));
    row.extend(moved(&face.bounds[1]));
    row
}

/// The faces of the analysis of `model`, as rows (see [`signature`]).
fn what_the_report_says(model: &LoadedModel, shift: [f64; 3]) -> Vec<Vec<f64>> {
    let analysis = analyse(model, FaceMode::Aligned).expect("the part is a solid");
    analysis
        .faces()
        .iter()
        .map(|face| signature(face, shift))
        .collect()
}

/// Judges the STEP file of a part that stood far from the origin (`far`) with the independent
/// reader and against the file of the same part at the origin (`near`): they say the same about
/// the solid, every position of the first is one of the second moved by `shift` and every
/// direction is the same; the face reports of the two say the same, with the positions moved.
/// It returns what the reader found in the far file.
pub(crate) fn agree_after_the_shift(
    name: &str,
    near: &LoadedModel,
    far: &LoadedModel,
    shift: [f64; 3],
) -> Verified {
    println!("{name}");
    let (near_step, far_step) = (
        StepFile::parse(&step_of(near)),
        StepFile::parse(&step_of(far)),
    );
    let (judged_near, judged_far) = (verify(&near_step), verify(&far_step));
    let counts = |v: &Verified| {
        [
            v.faces,
            v.edges,
            v.vertices,
            v.solids,
            v.voids,
            v.holes,
            v.cylinders,
            v.cones,
            v.tori,
            v.spheres,
            v.extrusions,
            v.circles,
            v.splines,
            v.polylines,
        ]
    };
    assert_eq!(
        counts(&judged_near),
        counts(&judged_far),
        "{name}: faces, edges, vertices, solids, voids, holes, cylinders, cones, tori, spheres, \
         extrusions, circles, splines, polylines"
    );
    assert!(
        (judged_near.volume - judged_far.volume).abs() <= 1e-5 * judged_near.volume.abs(),
        "{name}: the volumes are {} and {}",
        judged_near.volume,
        judged_far.volume
    );
    let (near_points, near_directions) = what_the_solids_say(&near_step);
    let (far_points, far_directions) = what_the_solids_say(&far_step);
    let moved: Vec<[f64; 3]> = near_points
        .iter()
        .map(|p| std::array::from_fn(|i| p[i] + shift[i]))
        .collect();
    same_members(name, "position", &moved, &far_points, SAME);
    same_members(name, "direction", &near_directions, &far_directions, SAME);
    // The face report: the rows of the far model are those of the near one with the positions
    // moved (a row of one is a row of the other, whatever the order of the faces).
    let (near_rows, far_rows) = (
        what_the_report_says(near, shift),
        what_the_report_says(far, [0.0; 3]),
    );
    let has_a_twin = |row: &[f64], rows: &[Vec<f64>]| {
        rows.iter().any(|other| {
            other.len() == row.len() && other.iter().zip(row).all(|(a, b)| (a - b).abs() <= 1e-3)
        })
    };
    for row in &near_rows {
        assert!(
            has_a_twin(row, &far_rows),
            "{name}: the face report of the part at the origin says {row:?} (moved) and the report of the far part has no such face"
        );
    }
    for row in &far_rows {
        assert!(
            has_a_twin(row, &near_rows),
            "{name}: the face report of the far part says {row:?} and the report of the part at the origin has no such face (moved)"
        );
    }
    judged_far
}

/// `part` written as an ASCII STL at `shift` and read: the model, with the offset the reader kept.
pub(crate) fn model_of_ascii(part: &[Tri], shift: [f64; 3]) -> LoadedModel {
    let parsed = stl::parse(ascii_stl_at(part, shift).as_bytes()).expect("a valid file");
    model_from(parsed.mesh, InputFormat::Stl)
}

/// What the parts have said between them (the kinds that the reader found in the far files).
#[derive(Default)]
pub(crate) struct Kinds {
    cylinders: usize,
    cones: usize,
    tori: usize,
    spheres: usize,
    extrusions: usize,
    circles: usize,
    splines: usize,
}

impl Kinds {
    pub(crate) fn add(&mut self, v: &Verified) {
        self.cylinders += v.cylinders;
        self.cones += v.cones;
        self.tori += v.tori;
        self.spheres += v.spheres;
        self.extrusions += v.extrusions;
        self.circles += v.circles;
        self.splines += v.splines;
    }

    /// Fails if a kind of surface or of curve that the writer can say was never in a far file:
    /// a guard that stopped looking at one of them would hold nothing.
    pub(crate) fn assert_all_there(&self) {
        let missing: Vec<&str> = [
            ("cylinders", self.cylinders),
            ("cones", self.cones),
            ("tori", self.tori),
            ("spheres", self.spheres),
            ("extrusions", self.extrusions),
            ("circles", self.circles),
            ("splines", self.splines),
        ]
        .iter()
        .filter(|(_, n)| *n == 0)
        .map(|(kind, _)| *kind)
        .collect();
        assert!(missing.is_empty(), "no far file has any of: {missing:?}");
    }
}

#[test]
fn every_position_of_the_step_file_and_of_the_report_of_a_far_ascii_part_is_that_of_the_part_at_the_origin_plus_the_shift()
 {
    let mut kinds = Kinds::default();
    for (name, part) in every_kind() {
        let near = model_of_ascii(&part, [0.0; 3]);
        assert_eq!(
            near.mesh.offset, [0.0; 3],
            "{name}: a part about its origin is read as it is"
        );
        let far = model_of_ascii(&part, SHIFT);
        assert!(
            far.mesh.offset.iter().all(|&c| c != 0.0),
            "{name}: far on every axis, the offset has three components: {:?}",
            far.mesh.offset
        );
        kinds.add(&agree_after_the_shift(name, &near, &far, SHIFT));
    }
    kinds.assert_all_there();
}
