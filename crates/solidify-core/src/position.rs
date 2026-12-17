// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Where a model stands, for the readers that have its numbers as text.
//!
//! A mesh keeps its corners as `f32`, whose steps grow with the size of the number: 1.5e-5 at
//! 150 mm, 6e-5 at 600 mm, 7.6e-6 at 100. The recognition of the faces works with what the
//! corners say and its tolerance follows the largest coordinate of the model, so a part that sits
//! far from the origin in its file is recognised with a coarser tolerance than the same part at
//! the origin, from numbers that are rounded more coarsely: the same part gave 29 faces at the
//! origin and about 8,750 at x = 110..210 (2026-11-13), and recentring it in `f64` before the
//! rounding to `f32` took another from 17,627 faces to 191.
//!
//! The readers of the formats that write numbers as text (ASCII STL, PLY, 3MF) have them as
//! `f64` before they round: they can subtract a centre first and keep it, as an `f64`, in
//! [`Mesh::offset`](crate::Mesh): the recognition works on the small, finely rounded numbers
//! and the finished faces are moved back by the offset (`Brep::translate`, in `f64`).
//!
//! The centre is **round**: a multiple of a power of ten that is about the size of the part, so
//! that a number that was round in the file stays round (a plane at 140.5 is at 0.5 from a
//! centre of 140, and the file written back says 140.5) and a number with a few decimals has no
//! more of them. A model that is not far from its origin keeps it: nothing changes for it, not
//! even by one step of an `f32`.

/// A model is far from its origin, on an axis, when its largest coordinate there is more than
/// this many times its size. At the origin or with a corner on it the ratio is 1 or less; a part
/// twice its size from the origin has a tolerance that is 4 times what it could be.
pub(crate) const FAR: f64 = 2.0;

/// The centre to subtract from a model whose box runs from `low` to `high` (in the units of the
/// file): on each axis on which the model is far from its origin, the middle of the box rounded
/// to a step of the size of the part; on every other axis, and for a model that is not far at
/// all, nothing (those axes keep their numbers to the last bit).
pub(crate) fn round_centre(low: [f64; 3], high: [f64; 3]) -> [f64; 3] {
    let size = (0..3).map(|i| high[i] - low[i]).fold(0.0, f64::max);
    if !size.is_finite() || size <= 0.0 {
        return [0.0; 3];
    }
    // The power of ten that is at most the size of the part: 55 mm gives 10, 0.8 gives 0.1.
    let step = 10f64.powi(size.log10().floor() as i32);
    std::array::from_fn(|i| {
        let reach = low[i].abs().max(high[i].abs());
        if !reach.is_finite() || reach <= FAR * size {
            return 0.0;
        }
        let middle = (low[i] + high[i]) / 2.0;
        let centre = (middle / step).round() * step;
        // A step that is not exact in binary (0.1) leaves a hair: the nearest multiple of the
        // step with as many decimals as the step has.
        if step < 1.0 {
            let scale = 1.0 / step;
            (centre * scale).round() / scale
        } else {
            centre
        }
    })
}

/// The bounding box of `points`: its lowest and highest corner; `None` when there are none or
/// one is not a number.
pub(crate) fn bounds(points: impl IntoIterator<Item = [f64; 3]>) -> Option<([f64; 3], [f64; 3])> {
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    let mut any = false;
    for p in points {
        any = true;
        for i in 0..3 {
            if !p[i].is_finite() {
                return None;
            }
            low[i] = low[i].min(p[i]);
            high[i] = high[i].max(p[i]);
        }
    }
    any.then_some((low, high))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_near_its_origin_keeps_it() {
        // Corner on the origin, centred on it, a little off it, and twice its size away.
        for (low, high) in [
            ([0.0; 3], [20.0, 10.0, 5.0]),
            ([-10.0, -5.0, -2.0], [10.0, 5.0, 2.0]),
            ([3.0, -2.0, 0.0], [23.0, 8.0, 5.0]),
            ([20.0, 20.0, 0.0], [40.0, 30.0, 5.0]),
        ] {
            assert_eq!(round_centre(low, high), [0.0; 3], "{low:?} {high:?}");
        }
    }

    #[test]
    fn a_degenerate_or_unreadable_box_has_no_centre() {
        assert_eq!(round_centre([5.0; 3], [5.0; 3]), [0.0; 3]);
        assert_eq!(round_centre([f64::NAN; 3], [1.0; 3]), [0.0; 3]);
        assert_eq!(round_centre([0.0; 3], [f64::INFINITY; 3]), [0.0; 3]);
        assert!(bounds([[0.0, 1.0, f64::NAN]]).is_none());
        assert!(bounds(std::iter::empty()).is_none());
    }

    #[test]
    fn a_model_far_from_its_origin_is_centred_on_a_round_number() {
        // A small part far from the origin: x 574..604, y -248..-239, z 12..23.
        let centre = round_centre([574.0, -248.0, 12.0], [604.0, -239.0, 23.0]);
        // A power of ten of the size of the part (30 gives 10): 589 rounds to 590 and -243.5
        // to -240; z, 12..23, is not far (23 is less than twice 30) and stays as it is.
        assert_eq!(centre, [590.0, -240.0, 0.0]);
        // A part under a millimetre far from its origin has steps of a tenth, which are written
        // without the hair of a binary 0.1 (57.800000000000004).
        let small = round_centre([57.4, -24.8, 1.2], [58.2, -24.4, 1.8]);
        assert_eq!(small, [57.8, -24.6, 1.5]);
        assert_eq!(small[0].to_string(), "57.8");
    }

    #[test]
    fn what_was_round_in_the_file_stays_round_after_the_centre_goes() {
        let low = [574.25, -248.5, 12.0];
        let high = [604.0, -239.0, 23.0];
        let centre = round_centre(low, high);
        // Whole numbers: a coordinate with two decimals has two decimals left.
        for value in [574.25_f64, 589.75, 604.0] {
            let local = value - centre[0];
            assert_eq!((local * 100.0).round() / 100.0, local, "{local}");
        }
    }

    use super::testing::{
        PART_FACES, ascii_ply_at, ascii_stl_at, faces, model_from, part, step_box, step_of,
    };
    use crate::testutil::{Tri, binary_stl, cube, damaged_cubes};
    use crate::{FaceMode, InputFormat, analyse, export_blockers, ply, repair, stl};

    /// Positions of the part: a little off the origin, a slicer's plate, a mill's table and a
    /// thousand millimetres out.
    const PLACES: [[f64; 3]; 3] = [[128.0, 128.0, 20.0], [600.0, -250.0, 15.0], [1000.0; 3]];

    #[test]
    fn an_ascii_stl_far_from_its_origin_has_the_faces_of_the_same_part_at_the_origin() {
        let part = part();
        let at_origin = stl::parse(ascii_stl_at(&part, [0.0; 3]).as_bytes()).unwrap();
        // A part that is not far from its origin is read as it always was: nothing is taken off.
        assert_eq!(at_origin.mesh.offset, [0.0; 3]);
        assert_eq!(
            faces(&model_from(at_origin.mesh, InputFormat::Stl)),
            PART_FACES
        );
        for shift in PLACES {
            let far = stl::parse(ascii_stl_at(&part, shift).as_bytes()).unwrap();
            assert_ne!(far.mesh.offset, [0.0; 3], "{shift:?} is far");
            // The mesh holds small numbers about the centre that was taken off.
            let largest = far
                .mesh
                .vertices
                .iter()
                .flatten()
                .fold(0.0_f32, |m, c| m.max(c.abs()));
            assert!(largest < 30.0, "{shift:?}: {largest}");
            assert_eq!(
                faces(&model_from(far.mesh, InputFormat::Stl)),
                PART_FACES,
                "{shift:?}"
            );
        }
    }

    #[test]
    fn a_ply_text_far_from_its_origin_has_the_faces_of_the_same_part_at_the_origin() {
        let part = part();
        let at_origin = ply::parse(ascii_ply_at(&part, [0.0; 3]).as_bytes()).unwrap();
        assert_eq!(at_origin.mesh.offset, [0.0; 3]);
        assert_eq!(
            faces(&model_from(at_origin.mesh, InputFormat::Ply)),
            PART_FACES
        );
        for shift in PLACES {
            let far = ply::parse(ascii_ply_at(&part, shift).as_bytes()).unwrap();
            assert_ne!(far.mesh.offset, [0.0; 3], "{shift:?} is far");
            assert_eq!(
                faces(&model_from(far.mesh, InputFormat::Ply)),
                PART_FACES,
                "{shift:?}"
            );
        }
    }

    #[test]
    fn a_binary_file_has_no_offset_its_numbers_are_final() {
        let far: Vec<Tri> = cube([600.0, -250.0, 15.0], 3.0, false);
        let parsed = stl::parse(&binary_stl("far", &far)).unwrap();
        assert_eq!(parsed.mesh.offset, [0.0; 3]);
        assert!(parsed.mesh.vertices.iter().any(|v| v[0] > 600.0));
    }

    /// A box with the corner `low` and the edges `size`, as an ASCII STL with nine decimals (the
    /// numbers of a program that writes them with all its digits).
    fn decimal_box(low: [f64; 3], size: [f64; 3]) -> String {
        let mut out = String::from("solid box\n");
        for t in cube([0.0; 3], 1.0, false) {
            out.push_str("facet normal 0 0 0\nouter loop\n");
            for p in t {
                let at: Vec<String> = (0..3)
                    .map(|i| format!("{:.9}", low[i] + f64::from(p[i]) * size[i]))
                    .collect();
                out.push_str(&format!("vertex {}\n", at.join(" ")));
            }
            out.push_str("endloop\nendfacet\n");
        }
        out + "endsolid box\n"
    }

    #[test]
    fn the_faces_are_written_where_the_file_puts_them_with_the_precision_of_the_part_not_of_the_place()
     {
        // An `f32` at x = 600 has steps of 6e-5: the numbers of this box rounded to it were off by
        // up to 3e-5. About a centre of 610 they are numbers of the size of the part (a few
        // millimetres), whose steps are 1e-6: the faces are where the file says to 2e-6.
        let (low, size) = ([600.123_456_789, -250.987_654_321, 15.5], [12.3, 8.7, 5.1]);
        let parsed = stl::parse(decimal_box(low, size).as_bytes()).unwrap();
        let model = model_from(parsed.mesh, InputFormat::Stl);
        assert_ne!(model.mesh.offset, [0.0; 3]);
        let step = step_of(&model);
        let (found_low, found_high) = step_box(&step);
        for i in 0..3 {
            assert!((found_low[i] - low[i]).abs() < 2e-6, "{i}: {found_low:?}");
            assert!(
                (found_high[i] - (low[i] + size[i])).abs() < 2e-6,
                "{i}: {found_high:?}"
            );
        }
        // The report of the analysis is in the same frame as the file.
        let analysis = analyse(&model, FaceMode::Aligned).unwrap();
        let mut reported = ([f64::MAX; 3], [f64::MIN; 3]);
        for face in analysis.faces() {
            for i in 0..3 {
                reported.0[i] = reported.0[i].min(face.bounds[0][i]);
                reported.1[i] = reported.1[i].max(face.bounds[1][i]);
            }
        }
        for i in 0..3 {
            assert!((reported.0[i] - low[i]).abs() < 1e-6, "{i}: {reported:?}");
            assert!(
                (reported.1[i] - (low[i] + size[i])).abs() < 1e-6,
                "{i}: {reported:?}"
            );
        }
    }

    #[test]
    fn a_corner_that_is_a_vertex_of_the_mesh_is_written_with_the_digits_of_the_file_not_of_the_sum()
    {
        // One face to a triangle: every vertex of the file is a vertex of the mesh (none is a
        // corner that was worked out). About a centre of 610 the sum of the `f32` of a corner
        // and the centre is not the nearest `f64` to the decimal in one case of thirty (it
        // would print 600.1234570000001): the corners are rounded to nine decimals.
        let (low, size) = ([600.123_456_789, -250.987_654_321, 15.5], [12.3, 8.7, 5.1]);
        let parsed = stl::parse(decimal_box(low, size).as_bytes()).unwrap();
        let mut model = model_from(parsed.mesh, InputFormat::Stl);
        // A part with many corners, so that the case of thirty is met.
        let many = stl::parse(ascii_stl_at(&part(), [600.0, -250.0, 15.0]).as_bytes()).unwrap();
        model.mesh = many.mesh;
        let dir = crate::testutil::TempFile::new("part.txt", b"x");
        let output = dir.path().with_extension("step");
        crate::export_with(
            &model,
            crate::OutputFormat::Step,
            &output,
            &crate::ExportOptions::default(),
            FaceMode::Triangles,
        )
        .unwrap();
        let text = std::fs::read_to_string(&output).unwrap();
        let mut points = 0;
        for line in text.lines().filter(|l| l.contains("=CARTESIAN_POINT('',(")) {
            for word in line
                .split("(('',(")
                .last()
                .unwrap_or("")
                .split(['(', ')', ','])
            {
                if let Some((_, decimals)) = word.split_once('.') {
                    assert!(decimals.len() <= 9, "{line}");
                    points += 1;
                }
            }
        }
        assert!(points > 1000, "{points} numbers were looked at");
    }

    #[test]
    fn the_offset_goes_through_the_repair_and_the_damaged_part_is_written_where_it_stands() {
        // The cubes of the repair tests (a hole, turned triangles, a repeated one, a crack), a
        // thousand millimetres from the origin: edge 1, so far from it.
        for (name, triangles) in damaged_cubes() {
            let far = ascii_stl_at(&triangles, [1000.0, 2000.0, 3000.0]);
            let parsed = stl::parse(far.as_bytes()).unwrap();
            let model = model_from(parsed.mesh, InputFormat::Stl);
            assert_ne!(
                model.mesh.offset, [0.0; 3],
                "{name}: a cube a thousand away is far"
            );
            let done = repair(&model).unwrap_or_else(|| panic!("{name}: nothing to repair?"));
            assert_eq!(done.model.mesh.offset, model.mesh.offset, "{name}");
            assert!(export_blockers(&done.model).is_empty(), "{name}");
            let (low, high) = step_box(&step_of(&done.model));
            for i in 0..3 {
                let at = 1000.0 * (i as f64 + 1.0);
                assert!((low[i] - at).abs() < 1e-5, "{name}: {low:?}");
                assert!((high[i] - (at + 1.0)).abs() < 1e-5, "{name}: {high:?}");
            }
        }
    }

    #[test]
    fn the_bounds_of_the_points() {
        let (low, high) = bounds([[1.0, 5.0, -2.0], [3.0, -4.0, 0.0], [2.0, 0.0, 9.0]]).unwrap();
        assert_eq!((low, high), ([1.0, -4.0, -2.0], [3.0, 5.0, 9.0]));
    }
}

#[cfg(test)]
pub(crate) mod guard;

/// What the tests of the readers share: a part that is recognised at the origin and is not far
/// from it (the 8,510 faces of the next one), the same part written as text at any position, and
/// what the exporter makes of it.
#[cfg(test)]
pub(crate) mod testing {
    use std::path::PathBuf;

    use crate::testutil::{TempFile, Tri, rounded_box};
    use crate::{
        ExportOptions, FaceMode, InputFormat, LoadedModel, MeshBuilder, OutputFormat, analyse,
        analyze, export_with,
    };

    /// A box of 40 x 30 x 10 with edges rounded to 3 mm, from 32 x 32 triangles on every corner:
    /// 26 faces when it is read from numbers that are fine enough. It is the part that went to
    /// 8,510 faces when its numbers were rounded to `f32` at x = 600 (see the module above).
    pub(crate) fn part() -> Vec<Tri> {
        rounded_box((40.0, 30.0, 10.0), 3.0, 32)
    }

    /// The faces that `part` has when it is read well.
    pub(crate) const PART_FACES: usize = 26;

    /// The corners of `part` moved by `shift`, as the decimal text a program writes (six
    /// decimals).
    pub(crate) fn words(part: &[Tri], shift: [f64; 3]) -> Vec<[String; 3]> {
        part.iter()
            .flatten()
            .map(|p| std::array::from_fn(|i| format!("{:.6}", f64::from(p[i]) + shift[i])))
            .collect()
    }

    /// `part` moved by `shift` as an ASCII STL.
    pub(crate) fn ascii_stl_at(part: &[Tri], shift: [f64; 3]) -> String {
        let mut out = String::from("solid part\n");
        for corners in words(part, shift).chunks(3) {
            out.push_str("facet normal 0 0 0\nouter loop\n");
            for [x, y, z] in corners {
                out.push_str(&format!("vertex {x} {y} {z}\n"));
            }
            out.push_str("endloop\nendfacet\n");
        }
        out + "endsolid part\n"
    }

    /// `part` moved by `shift` as an ASCII PLY (indexed vertices, triangles).
    pub(crate) fn ascii_ply_at(part: &[Tri], shift: [f64; 3]) -> String {
        let mut builder = MeshBuilder::new();
        for t in part {
            builder.push_triangle(*t);
        }
        let mesh = builder.finish();
        let mut out = format!(
            "ply\nformat ascii 1.0\nelement vertex {}\nproperty float x\nproperty float y\nproperty float z\nelement face {}\nproperty list uchar int vertex_indices\nend_header\n",
            mesh.vertices.len(),
            mesh.triangles.len()
        );
        for v in &mesh.vertices {
            let at: Vec<String> = (0..3)
                .map(|i| format!("{:.6}", f64::from(v[i]) + shift[i]))
                .collect();
            out.push_str(&format!("{}\n", at.join(" ")));
        }
        for [a, b, c] in &mesh.triangles {
            out.push_str(&format!("3 {a} {b} {c}\n"));
        }
        out
    }

    /// A model as the readers would hand it over.
    pub(crate) fn model_from(mesh: crate::Mesh, format: InputFormat) -> LoadedModel {
        let report = analyze(&mesh);
        LoadedModel {
            path: PathBuf::from("part.txt"),
            format,
            stl_kind: None,
            declared_unit: None,
            mesh,
            report,
            warnings: Vec::new(),
            object: None,
        }
    }

    /// The faces of the model, recognised and aligned as the export does.
    pub(crate) fn faces(model: &LoadedModel) -> usize {
        analyse(model, FaceMode::Aligned)
            .expect("the part is a solid")
            .totals()
            .faces
    }

    /// The STEP file that the export writes for `model`, as text.
    pub(crate) fn step_of(model: &LoadedModel) -> String {
        let dir = TempFile::new("part.txt", b"x");
        let output = dir.path().with_extension("step");
        export_with(
            model,
            OutputFormat::Step,
            &output,
            &ExportOptions::default(),
            FaceMode::Aligned,
        )
        .expect("the export works");
        std::fs::read_to_string(&output).expect("the STEP file is there")
    }

    /// The box of the vertices of a STEP file (the points of its `VERTEX_POINT`s, not the origin
    /// that the placements stand on): the lowest and the highest corner.
    pub(crate) fn step_box(text: &str) -> ([f64; 3], [f64; 3]) {
        let id_of = |line: &str| -> u64 {
            line.trim_start_matches('#')
                .split('=')
                .next()
                .and_then(|id| id.parse().ok())
                .expect("an entity number")
        };
        let mut points = std::collections::HashMap::new();
        for line in text.lines().filter(|l| l.contains("=CARTESIAN_POINT('',(")) {
            let inner = line.split("CARTESIAN_POINT('',(").nth(1).expect("a point");
            let numbers: Vec<f64> = inner
                .split("))")
                .next()
                .expect("the numbers")
                .split(',')
                .map(|n| n.trim().parse().expect("a number"))
                .collect();
            points.insert(id_of(line), [numbers[0], numbers[1], numbers[2]]);
        }
        let mut low = [f64::MAX; 3];
        let mut high = [f64::MIN; 3];
        for line in text.lines().filter(|l| l.contains("=VERTEX_POINT(")) {
            let target: u64 = line
                .split('#')
                .nth(2)
                .and_then(|t| t.split(')').next())
                .and_then(|t| t.parse().ok())
                .expect("the point of a vertex");
            let at = points[&target];
            for i in 0..3 {
                low[i] = low[i].min(at[i]);
                high[i] = high[i].max(at[i]);
            }
        }
        (low, high)
    }
}
