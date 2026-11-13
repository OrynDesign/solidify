//! Tests of the OBJ reader. Every file is written here, in code.

use super::*;
use crate::step::testkit::{StepFile, verify};
use crate::testutil::{TempFile, Tri, damaged_cubes};
use crate::{ExportOptions, OutputFormat, analyze, export, export_blockers, load, repair};

fn read(text: &str) -> Result<ParsedObj> {
    parse(text.as_bytes())
}

fn error(text: &str) -> String {
    read(text).unwrap_err().to_string()
}

/// A unit cube as eight vertices and six quads.
const CUBE: &str = "\
v 0 0 0
v 1 0 0
v 1 1 0
v 0 1 0
v 0 0 1
v 1 0 1
v 1 1 1
v 0 1 1
f 1 4 3 2
f 5 6 7 8
f 1 2 6 5
f 4 8 7 3
f 1 5 8 4
f 2 3 7 6
";

/// The cube with its edge as given (`1` stands for the edge in every vertex line).
fn scaled_cube(edge: &str) -> String {
    CUBE.lines()
        .map(|line| {
            if line.starts_with("v ") {
                line.split(' ')
                    .map(|word| if word == "1" { edge } else { word })
                    .collect::<Vec<_>>()
                    .join(" ")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

#[test]
fn a_cube_of_quads_is_a_closed_solid_of_twelve_triangles() {
    let parsed = read(CUBE).unwrap();
    assert!(parsed.warnings.is_empty());
    assert_eq!(parsed.mesh.vertex_count(), 8);
    assert_eq!(parsed.mesh.triangle_count(), 12);
    let report = analyze(&parsed.mesh);
    assert!(report.is_valid_solid(), "{report}");
    assert_eq!(report.signed_volume, 1.0);
}

#[test]
fn a_corner_is_a_vertex_with_or_without_texture_and_normal() {
    let plain = read(CUBE).unwrap().mesh;
    for corner in ["{}", "{}/1", "{}//1", "{}/1/1", "{}/2/3"] {
        let mut text = String::from(
            "vt 0 0\nvt 1 1\nvn 0 0 1\nvn 0 1 0\nvn 1 0 0\n\
             v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 0 1\nv 1 0 1\nv 1 1 1\nv 0 1 1\n",
        );
        for face in CUBE.lines().filter(|l| l.starts_with("f ")) {
            text += "f";
            for n in face[2..].split(' ') {
                text += &format!(" {}", corner.replace("{}", n));
            }
            text += "\n";
        }
        assert_eq!(read(&text).unwrap().mesh, plain, "{corner}");
    }
    // The forms may be mixed on one line.
    let mixed = CUBE.replace("f 1 4 3 2", "f 1/1 4//1 3/1/1 2");
    assert_eq!(read(&mixed).unwrap().mesh, plain);
}

#[test]
fn negative_indices_count_back_from_the_last_vertex_so_far() {
    // The same cube, every face written with negative indices once all the vertices
    // are defined: vertex k is -(9 - k).
    let mut text: String = CUBE
        .lines()
        .filter(|l| l.starts_with("v "))
        .collect::<Vec<_>>()
        .join("\n");
    text += "\n";
    for face in CUBE.lines().filter(|l| l.starts_with("f ")) {
        text += "f";
        for n in face[2..].split(' ') {
            text += &format!(" {}", n.parse::<i32>().unwrap() - 9);
        }
        text += "\n";
    }
    assert_eq!(read(&text).unwrap().mesh, read(CUBE).unwrap().mesh);

    // Relative to the vertices defined when the face is read, not to all of them.
    let two = read(
        "v 0 0 0\nv 1 0 0\nv 0 1 0\nf -3 -2 -1\n\
         v 0 0 1\nv 1 0 1\nv 0 1 1\nf -1 -2 -3\n",
    )
    .unwrap();
    assert_eq!(two.mesh.triangle_count(), 2);
    assert_eq!(two.mesh.vertex_count(), 6);
    // Positive and negative may be mixed.
    assert!(read("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 -2 3\n").is_ok());
}

#[test]
fn a_statement_may_go_on_over_several_lines_with_a_backslash() {
    let text = "v 0 0 0\nv 1 0 \\\n  0\nv 0 \\\n1 \\\n0\nf 1 2 \\\r\n 3\n";
    let parsed = read(text).unwrap();
    assert_eq!(parsed.mesh.triangle_count(), 1);
    assert_eq!(parsed.mesh.vertices[1], [1.0, 0.0, 0.0]);
    assert_eq!(parsed.mesh.vertices[2], [0.0, 1.0, 0.0]);
    // A backslash at the very end of the file ends nothing.
    assert!(read("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3 \\").is_ok());
}

#[test]
fn comments_blank_lines_and_what_does_not_matter_are_skipped() {
    let text = "\u{feff}# a header\r\n\r\nmtllib part.mtl\r\ng body\r\nusemtl steel\r\ns off\r\n\
                vp 0.5\r\nvt 0.5 0.5\r\nvn 0 0 1\r\n\
                v 0 0 0 # origin\r\nv 1 0 0\r\nv 0 1 0\r\nl 1 2\r\np 3\r\n\
                curv 0 1 1 2\r\nf 1 2 3 # the only face\r\n#no space after the hash\r\n";
    let parsed = read(text).unwrap();
    assert_eq!(parsed.mesh.triangle_count(), 1);
    assert_eq!(parsed.mesh.vertex_count(), 3);
}

#[test]
fn a_weight_or_a_colour_after_the_position_is_read_past() {
    let parsed = read("v 0 0 0 1\nv 1 0 0 0.25 0.5 0.75\nv 0 1 0 1 1 1 1\nf 1 2 3\n").unwrap();
    assert_eq!(
        parsed.mesh.vertices,
        [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
    );
}

#[test]
fn old_files_that_end_their_lines_with_a_bare_cr_are_read() {
    let text = CUBE.replace('\n', "\r");
    assert_eq!(read(&text).unwrap().mesh, read(CUBE).unwrap().mesh);
}

#[test]
fn vertices_at_the_same_place_become_one_vertex() {
    // Each triangle writes its own three vertices, as a file does that has a normal
    // or a texture coordinate for each corner.
    let text = "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3\nf 4 5 6\n";
    let parsed = read(text).unwrap();
    assert_eq!(parsed.mesh.triangle_count(), 2);
    assert_eq!(parsed.mesh.vertex_count(), 4);
    // And -0 is 0.
    assert_eq!(
        read("v -0 0 0\nv 0 -0 0\nv 1 1 1\nf 1 2 3\n")
            .unwrap()
            .mesh
            .vertex_count(),
        2
    );
}

#[test]
fn a_file_with_faces_in_several_objects_is_refused_with_their_number() {
    let text = "o first\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n\
                o second\nv 0 0 1\nv 1 0 1\nv 0 1 1\nf 4 5 6\n\
                o third\nf 1 3 2\n";
    let error = read(text).unwrap_err();
    assert!(
        matches!(
            error,
            Error::SeveralObjects {
                found: 3,
                format: InputFormat::Obj
            }
        ),
        "{error}"
    );
    assert!(error.to_string().contains("3 objects"), "{error}");
}

#[test]
fn groups_are_parts_of_an_object_and_are_not_counted() {
    let text = "o body\nv 0 0 0\nv 1 0 0\nv 0 1 0\nv 1 1 0\n\
                g top\nf 1 2 3\ng bottom\nf 2 4 3\ng\nusemtl x\n";
    assert_eq!(read(text).unwrap().mesh.triangle_count(), 2);
    // No object statement at all: groups only.
    assert_eq!(
        read(&format!("g a\n{CUBE}g b\n"))
            .unwrap()
            .mesh
            .triangle_count(),
        12
    );
}

#[test]
fn what_comes_before_the_first_object_is_an_object_and_an_empty_one_is_not() {
    // Faces before any `o`, then an object with faces: two.
    let two = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\no named\nf 1 3 2\n";
    assert!(matches!(
        read(two).unwrap_err(),
        Error::SeveralObjects { found: 2, .. }
    ));
    // An object with no face (a name before another name, or at the end) is nothing.
    let one = "o empty\no body\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\no also empty\n";
    assert_eq!(read(one).unwrap().mesh.triangle_count(), 1);
}

#[test]
fn free_form_surfaces_are_refused_by_name_but_curves_lines_and_points_are_not() {
    let error = read("v 0 0 0\ncstype bspline\nsurf 0 1 0 1 1 1\n").unwrap_err();
    assert!(
        matches!(error, Error::UnsupportedFeature { ref feature, .. } if feature.contains("free-form") && feature.contains("line 3")),
        "{error}"
    );
    assert!(read(&format!("{CUBE}curv 0 1 1 2\nl 1 2\np 1\n")).is_ok());
}

#[test]
fn mistakes_are_refused_with_the_line_they_are_on() {
    let cases = [
        (
            "v 0 0 0\nv 1 0\nf 1 1 1\n",
            "line 2: a vertex needs three coordinates",
        ),
        (
            "v 0 0 0\nv 1 abc 0\n",
            "line 2: `abc` is not a finite number",
        ),
        (
            "v 0 0 0\nv 1 nan 0\n",
            "line 2: `nan` is not a finite number",
        ),
        ("v 0 0 0\nv 1 inf 0\n", "`inf` is not a finite number"),
        ("v 0 0 0\nv 1 1e999 0\n", "not a finite number"),
        (
            "v 0 0 0\nv 1 0 0\nf 1 2\n",
            "line 3: a face needs at least three corners",
        ),
        ("v 0 0 0\nf\n", "at least three corners"),
        (
            "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 4\n",
            "line 4: the face refers to vertex 4, but 3 are defined",
        ),
        ("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 -4\n", "vertex -4"),
        (
            "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 0 1 2\n",
            "line 4: vertex 0 does not exist",
        ),
        (
            "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 x\n",
            "`x` is not a vertex index",
        ),
        (
            "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 1.5\n",
            "`1.5` is not a vertex index",
        ),
        (
            "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 99999999999999999999\n",
            "not a vertex index",
        ),
        (
            "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 /3\n",
            "`` is not a vertex index",
        ),
        ("", "contains no triangles"),
        (
            "# only a comment\nv 0 0 0\nv 1 0 0\nv 0 1 0\n",
            "contains no triangles",
        ),
    ];
    for (text, wanted) in cases {
        let message = error(text);
        assert!(message.contains(wanted), "{text:?}: {message}");
    }
}

#[test]
fn binary_data_with_the_name_of_an_obj_is_refused() {
    // The start of a COFF object file, which is what `.obj` means to a compiler.
    let mut data = vec![0x64, 0x86, 0x03, 0x00];
    data.extend([0u8; 40]);
    let error = parse(&data).unwrap_err().to_string();
    assert!(error.contains("binary data"), "{error}");
}

#[test]
fn a_face_with_too_many_corners_is_refused_and_a_big_convex_one_is_cut_quickly() {
    let ring = |n: usize| -> String {
        let mut text = String::new();
        for k in 0..n {
            let angle = std::f64::consts::TAU * k as f64 / n as f64;
            text += &format!("v {} {} 0\n", 10.0 * angle.cos(), 10.0 * angle.sin());
        }
        text += "f";
        for k in 1..=n {
            text += &format!(" {k}");
        }
        text + "\n"
    };
    let started = std::time::Instant::now();
    let parsed = read(&ring(MAX_CORNERS)).unwrap();
    assert_eq!(parsed.mesh.triangle_count(), MAX_CORNERS - 2);
    assert!(started.elapsed().as_secs() < 10);
    assert!(error(&ring(MAX_CORNERS + 1)).contains("more than 1000 corners"));
}

// --- Cutting polygons ---------------------------------------------------------

/// Twice the area of a triangle and the signed amount along `normal`.
fn along(normal: [f64; 3], t: [[f32; 3]; 3]) -> f64 {
    let [a, b, c] = t.map(|p| p.map(f64::from));
    let (u, v) = (
        [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
        [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
    );
    let cross = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    cross[0] * normal[0] + cross[1] * normal[1] + cross[2] * normal[2]
}

/// Cuts `polygon` (in the plane `z = 0`, with the signed `area` that says which way
/// it turns) and checks what must hold: every corner is a corner of a triangle, the
/// triangles are wound like the polygon, and their areas add up to its area.
fn check_cut(polygon: &[[f32; 3]], area: f64) -> Vec<[usize; 3]> {
    let mut out = Vec::new();
    Cutter::default().cut(polygon, &mut out);
    assert_eq!(out.len(), polygon.len() - 2, "{polygon:?}");
    for corner in 0..polygon.len() {
        assert!(
            out.iter().any(|t| t.contains(&corner)),
            "corner {corner} unused"
        );
    }
    let normal = [0.0, 0.0, area.signum()];
    let mut total = 0.0;
    for t in &out {
        let triangle = t.map(|i| polygon[i]);
        let twice = along(normal, triangle);
        assert!(
            twice > 0.0,
            "a triangle turns the wrong way: {t:?} in {polygon:?}"
        );
        total += twice / 2.0;
    }
    assert!(
        (total - area.abs()).abs() < 1e-6 * area.abs().max(1.0),
        "{total} against {area}"
    );
    out
}

fn flat(points: &[[f32; 2]]) -> Vec<[f32; 3]> {
    points.iter().map(|p| [p[0], p[1], 0.0]).collect()
}

#[test]
fn convex_quads_are_cut_into_two_triangles_whichever_way_they_turn() {
    let square = flat(&[[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]]);
    check_cut(&square, 4.0);
    let reversed: Vec<_> = square.iter().rev().copied().collect();
    check_cut(&reversed, -4.0);
}

#[test]
fn a_convex_quad_is_cut_along_its_shorter_diagonal_whichever_corner_it_starts_at() {
    // A kite: the diagonal 0-2 is 4 long, the diagonal 1-3 is 2 long.
    let kite = flat(&[[0.0, 0.0], [1.0, 1.0], [4.0, 0.0], [1.0, -1.0]]);
    for turn in 0..4 {
        let rotated: Vec<_> = (0..4).map(|k| kite[(k + turn) % 4]).collect();
        let mut out = Vec::new();
        Cutter::default().cut(&rotated, &mut out);
        // The two triangles share the edge between the corners that are 2 apart.
        let shared: Vec<usize> = (0..4)
            .filter(|c| out.iter().all(|t| t.contains(c)))
            .collect();
        assert_eq!(shared.len(), 2, "{turn}: {out:?}");
        let (a, b) = (rotated[shared[0]], rotated[shared[1]]);
        let length = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
        assert!((length - 2.0).abs() < 1e-6, "{turn}: cut along {length}");
        check_cut(&rotated, -4.0); // it turns clockwise
    }
    // A quad that is not flat folds along its shorter diagonal too.
    let bent = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.2],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.2],
    ];
    let mut out = Vec::new();
    Cutter::default().cut(&bent, &mut out);
    assert_eq!(out.len(), 2);
}

#[test]
fn concave_polygons_are_cut_without_leaving_their_outline() {
    // An arrowhead (a concave quad): the diagonal that would leave it is not used.
    let arrow = flat(&[[0.0, 0.0], [4.0, 2.0], [0.0, 4.0], [1.0, 2.0]]);
    check_cut(&arrow, 6.0); // a 4 by 4 triangle less a notch of 2
    // An L, and the same turned the other way.
    let l = flat(&[
        [0.0, 0.0],
        [2.0, 0.0],
        [2.0, 1.0],
        [1.0, 1.0],
        [1.0, 2.0],
        [0.0, 2.0],
    ]);
    check_cut(&l, 3.0);
    let l_back: Vec<_> = l.iter().rev().copied().collect();
    check_cut(&l_back, -3.0);
    // A comb with five teeth: many reflex corners (its area: 9 + 5 * 2).
    let comb = [
        [0.0, 0.0],
        [9.0, 0.0],
        [9.0, 3.0],
        [8.0, 3.0],
        [8.0, 1.0],
        [7.0, 1.0],
        [7.0, 3.0],
        [6.0, 3.0],
        [6.0, 1.0],
        [5.0, 1.0],
        [5.0, 3.0],
        [4.0, 3.0],
        [4.0, 1.0],
        [3.0, 1.0],
        [3.0, 3.0],
        [2.0, 3.0],
        [2.0, 1.0],
        [1.0, 1.0],
        [1.0, 3.0],
        [0.0, 3.0],
    ];
    check_cut(&flat(&comb), 19.0);
}

#[test]
fn a_corner_in_the_middle_of_an_edge_stays_a_corner() {
    // The rectangle has a point halfway along its bottom edge: it is a vertex of the
    // neighbour on that side, so the cut must use it.
    let rectangle = flat(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [2.0, 1.0], [0.0, 1.0]]);
    check_cut(&rectangle, 2.0);
    // Two such points, and the same in a polygon that is turned about the x axis,
    // so that the projection is on another plane.
    let more = flat(&[
        [0.0, 0.0],
        [1.0, 0.0],
        [2.0, 0.0],
        [3.0, 0.0],
        [3.0, 1.0],
        [2.0, 1.0],
        [0.0, 1.0],
    ]);
    check_cut(&more, 3.0);
}

#[test]
fn polygons_in_any_plane_are_cut() {
    // The L of above standing in the plane x = 5 and in the plane y = -2.
    let l = [
        [0.0f32, 0.0],
        [2.0, 0.0],
        [2.0, 1.0],
        [1.0, 1.0],
        [1.0, 2.0],
        [0.0, 2.0],
    ];
    let turns: [fn([f32; 2]) -> [f32; 3]; 2] = [|p| [5.0, p[0], p[1]], |p| [p[1], -2.0, p[0]]];
    for turn in turns {
        let polygon: Vec<[f32; 3]> = l.iter().map(|&p| turn(p)).collect();
        let mut out = Vec::new();
        Cutter::default().cut(&polygon, &mut out);
        assert_eq!(out.len(), 4);
        // The triangles hold together: their areas add up to the 3 of the L, whatever
        // the plane, and they all turn the way the polygon does.
        let mut normal = [0.0; 3];
        let n = polygon.len();
        for i in 0..n {
            let (a, b) = (
                polygon[i].map(f64::from),
                polygon[(i + 1) % n].map(f64::from),
            );
            normal[0] += (a[1] - b[1]) * (a[2] + b[2]);
            normal[1] += (a[2] - b[2]) * (a[0] + b[0]);
            normal[2] += (a[0] - b[0]) * (a[1] + b[1]);
        }
        let length = normal.iter().map(|c| c * c).sum::<f64>().sqrt();
        let unit = normal.map(|c| c / length);
        let total: f64 = out
            .iter()
            .map(|t| along(unit, t.map(|i| polygon[i])) / 2.0)
            .sum();
        assert!((total - 3.0).abs() < 1e-9, "{total}");
        assert!(out.iter().all(|t| along(unit, t.map(|i| polygon[i])) > 0.0));
    }
}

#[test]
fn a_degenerate_polygon_gets_a_fan_and_does_not_panic() {
    // All on a line, repeated corners, a corner folded back on itself.
    let line = flat(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [3.0, 0.0]]);
    let twice = flat(&[[0.0, 0.0], [1.0, 0.0], [1.0, 0.0], [0.0, 1.0]]);
    let folded = flat(&[[0.0, 0.0], [2.0, 0.0], [1.0, 0.0], [1.0, 1.0]]);
    let same = flat(&[[1.0, 1.0], [1.0, 1.0], [1.0, 1.0], [1.0, 1.0], [1.0, 1.0]]);
    for polygon in [line, twice, folded, same] {
        let mut out = Vec::new();
        Cutter::default().cut(&polygon, &mut out);
        assert_eq!(out.len(), polygon.len() - 2);
        assert!(out.iter().flatten().all(|&i| i < polygon.len()));
    }
}

#[test]
fn a_hexagonal_prism_with_concave_ends_is_a_closed_solid() {
    // An L-shaped prism of height 2: its ends are concave hexagons, its sides quads.
    let l = [
        [0.0, 0.0],
        [2.0, 0.0],
        [2.0, 1.0],
        [1.0, 1.0],
        [1.0, 2.0],
        [0.0, 2.0],
    ];
    let mut text = String::new();
    for z in [0, 2] {
        for [x, y] in l {
            text += &format!("v {x} {y} {z}\n");
        }
    }
    text += "f 6 5 4 3 2 1\nf 7 8 9 10 11 12\n"; // bottom turned down, top up
    for k in 0..6 {
        let next = (k + 1) % 6;
        text += &format!("f {} {} {} {}\n", k + 1, next + 1, next + 7, k + 7);
    }
    let parsed = read(&text).unwrap();
    assert_eq!(parsed.mesh.triangle_count(), 4 + 4 + 12);
    let report = analyze(&parsed.mesh);
    assert!(report.is_valid_solid(), "{report}");
    assert!(
        (report.signed_volume - 6.0).abs() < 1e-9,
        "{}",
        report.signed_volume
    );
}

// --- Through the library -----------------------------------------------------------

#[test]
fn load_reads_an_obj_file_that_declares_no_unit_and_it_converts() {
    let file = TempFile::new("part.OBJ", scaled_cube("25.4").as_bytes());
    let model = load(file.path()).unwrap();
    assert_eq!(model.format, InputFormat::Obj);
    assert_eq!((model.stl_kind, model.declared_unit), (None, None));
    assert!(model.report.is_valid_solid(), "{}", model.report);
    assert!(model.report.size().iter().all(|s| (s - 25.4).abs() < 1e-5));

    let output = file.path().with_extension("step");
    let report = export(
        &model,
        OutputFormat::Step,
        &output,
        &ExportOptions::default(),
    )
    .unwrap();
    assert_eq!((report.faces, report.solids), (6, 1));
    let step = std::fs::read_to_string(&output).unwrap();
    // The designed value comes out as written in the file, not as its f32 error.
    assert!(
        step.contains("CARTESIAN_POINT('',(25.4,25.4,25.4))"),
        "{step}"
    );
    verify(&StepFile::parse(&step));
}

#[test]
fn load_names_the_format_of_a_bad_obj_and_of_several_objects() {
    let file = TempFile::new("bad.obj", b"v 0 0 0\nf 1 2 3\n");
    let error = load(file.path()).unwrap_err();
    assert!(
        matches!(
            error,
            Error::InvalidFile {
                format: InputFormat::Obj,
                ..
            }
        ),
        "{error}"
    );
    assert!(
        error.to_string().starts_with("invalid OBJ file: line 2:"),
        "{error}"
    );
    let file = TempFile::new("two.obj", format!("o a\n{CUBE}o b\nf 1 2 3\n").as_bytes());
    assert!(matches!(
        load(file.path()).unwrap_err(),
        Error::SeveralObjects { found: 2, .. }
    ));
}

#[test]
fn a_damaged_file_never_panics() {
    let sample = format!(
        "\u{feff}# sample\r\nmtllib a.mtl\r\no body\r\n{CUBE}vn 0 0 1\r\nf 1/1/1 2//1 \\\r\n3 4\r\nf -1 -2 -3\r\n"
    );
    let bytes = sample.as_bytes();
    for len in 0..=bytes.len() {
        let _ = parse(&bytes[..len]);
    }
    for at in 0..bytes.len() {
        for flip in [0xFFu8, 0x20, b'-', b'/', b'\\'] {
            let mut bad = bytes.to_vec();
            bad[at] = flip;
            let _ = parse(&bad);
        }
    }
}

/// An OBJ of `triangles`, each corner a vertex of its own (as a file with a normal per
/// corner has it) so that the reader has to weld them.
fn obj_of(triangles: &[Tri]) -> String {
    let mut text = String::new();
    for triangle in triangles {
        for [x, y, z] in triangle {
            text += &format!("v {x} {y} {z}\n");
        }
    }
    for k in 0..triangles.len() {
        text += &format!("f {} {} {}\n", 3 * k + 1, 3 * k + 2, 3 * k + 3);
    }
    text
}

#[test]
fn a_damaged_obj_is_repaired_and_the_notices_say_what_was_done() {
    for (damage, triangles) in damaged_cubes() {
        let file = TempFile::new("damaged.obj", obj_of(&triangles).as_bytes());
        let model = load(file.path()).unwrap();
        assert!(!export_blockers(&model).is_empty(), "{damage}: not damaged");
        assert!(model.warnings.is_empty(), "{damage}");

        let done = repair(&model).unwrap_or_else(|| panic!("{damage}: nothing repaired"));
        assert!(export_blockers(&done.model).is_empty(), "{damage}");
        assert!(
            (done.model.report.signed_volume - 1.0).abs() < 1e-5,
            "{damage}"
        );
        assert_eq!(done.model.format, InputFormat::Obj, "{damage}");
        assert_eq!(done.model.declared_unit, None, "{damage}");
        assert_eq!(done.model.warnings, done.repairs.warnings(), "{damage}");
        assert!(
            !done.model.warnings.is_empty(),
            "{damage}: no notice of the repair"
        );

        let output = file.path().with_extension("step");
        let report = export(
            &done.model,
            OutputFormat::Step,
            &output,
            &ExportOptions::default(),
        )
        .unwrap();
        assert_eq!((report.faces, report.solids), (6, 1), "{damage}");
        verify(&StepFile::parse(&std::fs::read_to_string(&output).unwrap()));
    }
}

#[test]
fn quads_of_a_damaged_obj_are_repaired_too() {
    // The cube of quads without its top face: a hole of four corners.
    let text = CUBE.replace("f 5 6 7 8\n", "");
    let model = read(&text).map(|p| p.mesh).unwrap();
    assert_eq!(model.triangle_count(), 10);
    let file = TempFile::new("open.obj", text.as_bytes());
    let loaded = load(file.path()).unwrap();
    assert!(!export_blockers(&loaded).is_empty());
    let done = repair(&loaded).expect("a hole to close");
    assert_eq!(done.repairs.filled_holes, 1);
    assert!(export_blockers(&done.model).is_empty());
    assert!((done.model.report.signed_volume - 1.0).abs() < 1e-9);
}
