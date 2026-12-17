// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! (Tests only.) Faces on B-spline surfaces: the entity the writer makes of one, and what it declares
//! about it. The part is a unit cube whose top is a bicubic surface over the unit square.

use super::testkit::{StepFile, fields, numbers, refs, verify};
use super::writer::{StepOptions, StepStats, write_brep};
use crate::brep::{Brep, Surface};
use crate::nurbs::BSplineSurface;
use crate::solid::prepare;
use crate::testutil::{model_of, unit_cube};

/// A clamped knot vector over `[0, 1]` for `count` control points, the inner knots evenly spaced.
fn clamped(count: usize) -> Vec<f64> {
    let inner = count - 4;
    let mut knots = vec![0.0; 4];
    knots.extend((1..=inner).map(|k| k as f64 / (inner + 1) as f64));
    knots.extend([1.0; 4]);
    knots
}

/// A bicubic surface over the unit square, `nu` by `nv` control points at the heights `z(x, y)`, the
/// control points at the Greville abscissae of the knots: where `z` is a constant (or linear) the
/// surface is that plane, and the sides of the square are the straight lines through the corners.
fn top(nu: usize, nv: usize, z: impl Fn(f64, f64) -> f64) -> BSplineSurface {
    let (knots_u, knots_v) = (clamped(nu), clamped(nv));
    let greville = |k: &[f64], i: usize| (k[i + 1] + k[i + 2] + k[i + 3]) / 3.0;
    let mut points = Vec::new();
    for i in 0..nu {
        for j in 0..nv {
            let (x, y) = (greville(&knots_u, i), greville(&knots_v, j));
            points.push([x, y, z(x, y)]);
        }
    }
    BSplineSurface::new(knots_u, knots_v, nu, nv, points)
}

/// A hill that is `1` along the four sides of the square: the top of a cube that bulges by 0.05.
fn hill(x: f64, y: f64) -> f64 {
    let pi = std::f64::consts::PI;
    1.0 + 0.05 * (pi * x).sin() * (pi * y).sin()
}

/// The unit cube with its top face on `surface` (its normal, `u` cross `v`, points up as the face does).
fn cube_with_top(surface: &BSplineSurface) -> Brep {
    let solid = prepare(&model_of(&unit_cube())).expect("a cube");
    let mut brep = solid.brep(true, true, true).expect("a B-rep");
    let face = brep
        .faces
        .iter()
        .position(|f| f.normal[2] > 0.9)
        .expect("a top face");
    brep.nurbs.push(surface.clone());
    brep.faces[face].surface = Surface::Nurbs(0);
    brep.planar_faces -= 1;
    brep.nurbs_faces += 1;
    brep
}

fn options() -> StepOptions {
    StepOptions {
        created: Some(0),
        ..StepOptions::default()
    }
}

fn write(brep: &Brep) -> (String, StepStats) {
    let mut out = Vec::new();
    let stats = write_brep(brep, &options(), &mut out).expect("a file");
    (String::from_utf8(out).expect("ASCII"), stats)
}

/// The uncertainty the file declares.
fn declared(file: &StepFile) -> f64 {
    let id = file.ids_named("UNCERTAINTY_MEASURE_WITH_UNIT")[0];
    let args = &file.entities[&id].args;
    let from = args.find("LENGTH_MEASURE(").expect("a length") + "LENGTH_MEASURE(".len();
    args[from..from + args[from..].find(')').expect("its end")]
        .parse()
        .expect("a number")
}

#[test]
fn a_face_on_a_bspline_surface_is_the_entity_of_the_standard() {
    let (text, stats) = write(&cube_with_top(&top(7, 6, hill)));
    assert_eq!(
        (stats.faces, stats.planar_faces, stats.nurbs_faces),
        (6, 5, 1)
    );
    let file = StepFile::parse(&text);
    let surfaces = file.ids_named("B_SPLINE_SURFACE_WITH_KNOTS");
    assert_eq!(surfaces.len(), 1, "{text}");
    // B_SPLINE_SURFACE_WITH_KNOTS(name, u_degree, v_degree, control_points_list, surface_form,
    // u_closed, v_closed, self_intersect, u_multiplicities, v_multiplicities, u_knots, v_knots,
    // knot_spec)
    let parts = fields(&file.entities[&surfaces[0]].args);
    assert_eq!(parts.len(), 13, "{parts:?}");
    assert_eq!((parts[0], parts[1], parts[2]), ("''", "3", "3"));
    let rows = fields(parts[3]);
    assert_eq!(rows.len(), 7);
    for row in &rows {
        let points = refs(row);
        assert_eq!(points.len(), 6);
        assert!(
            points
                .iter()
                .all(|p| file.entities[p].name == "CARTESIAN_POINT")
        );
    }
    assert_eq!(
        parts[4..8],
        [".UNSPECIFIED.", ".F.", ".F.", ".F."],
        "{parts:?}"
    );
    // the multiplicities add up to the control points and the degree plus one: 7 + 4 and 6 + 4
    assert_eq!(numbers(parts[8]), [4.0, 1.0, 1.0, 1.0, 4.0]);
    assert_eq!(numbers(parts[9]), [4.0, 1.0, 1.0, 4.0]);
    assert_eq!(numbers(parts[10]), [0.0, 0.25, 0.5, 0.75, 1.0]);
    // (a computed number has twelve decimals)
    for (found, expected) in numbers(parts[11])
        .iter()
        .zip([0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0])
    {
        assert!((found - expected).abs() < 1e-12, "{found} {expected}");
    }
    assert_eq!(parts[12], ".UNSPECIFIED.");
    // the top face lies on it, and is the only one
    let on_it: Vec<u64> = file
        .ids_named("ADVANCED_FACE")
        .into_iter()
        .filter(|id| refs(&file.entities[id].args).contains(&surfaces[0]))
        .collect();
    assert_eq!(on_it.len(), 1);
    assert!(file.entities[&on_it[0]].args.ends_with(".T.)"));
    // the long lines of the entity are broken for the readers that have a buffer for a line
    let start = text
        .find("=B_SPLINE_SURFACE_WITH_KNOTS(")
        .expect("the entity");
    let entity = &text[start
        ..start
            + text[start..]
                .find(
                    ";
",
                )
                .expect("its end")];
    assert!(entity.lines().count() > 8, "{entity}");
    assert!(entity.lines().all(|l| l.len() < 80), "{entity}");
}

#[test]
fn the_knots_of_a_surface_are_written_over_zero_to_one_whatever_its_parameters_were() {
    let mut surface = top(5, 5, hill);
    surface.knots_u = surface.knots_u.iter().map(|k| 10.0 + 30.0 * k).collect();
    surface.knots_v = surface.knots_v.iter().map(|k| -2.0 + 4.0 * k).collect();
    let (text, _) = write(&cube_with_top(&surface));
    let file = StepFile::parse(&text);
    let parts = fields(&file.entities[&file.ids_named("B_SPLINE_SURFACE_WITH_KNOTS")[0]].args);
    assert_eq!(numbers(parts[10]), [0.0, 0.5, 1.0]);
    assert_eq!(numbers(parts[11]), [0.0, 0.5, 1.0]);
}

#[test]
fn the_same_input_gives_the_same_bytes() {
    let brep = cube_with_top(&top(9, 8, hill));
    assert_eq!(write(&brep).0, write(&brep).0);
}

#[test]
fn the_file_declares_four_times_how_far_a_corner_or_an_edge_is_from_the_surface() {
    // The sides of the hill are the four edges of the top: nothing is off.
    let (text, _) = write(&cube_with_top(&top(7, 6, hill)));
    assert!(declared(&StepFile::parse(&text)) <= 1e-7 * 1.001);
    // A flat top 3e-3 above the cube: every corner and every edge is that far from it.
    let (text, _) = write(&cube_with_top(&top(6, 6, |_, _| 1.003)));
    let found = declared(&StepFile::parse(&text));
    assert!((found - 4.0 * 3e-3).abs() < 1e-9, "{found}");
    // A deviation that the B-rep says is kept when it is larger.
    let mut brep = cube_with_top(&top(6, 6, |_, _| 1.003));
    brep.deviation = 0.01;
    let (text, _) = write(&brep);
    assert!((declared(&StepFile::parse(&text)) - 0.04).abs() < 1e-9);
}

#[test]
fn a_surface_with_no_extent_is_refused() {
    let mut surface = top(6, 6, hill);
    surface.knots_u = vec![0.5; 10];
    let brep = cube_with_top(&surface);
    let mut out = Vec::new();
    let error = write_brep(&brep, &options(), &mut out).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    assert!(error.to_string().contains("no extent"), "{error}");
}

/// The volume under the top, which has a closed form because `x = u` and `y = v` (the control points
/// are at the Greville abscissae): `sum z[i][j] w[i] w[j]` with `w[i] = (t[i + 4] - t[i]) / 4`, the
/// integral of the `i`-th basis function. It does not use the evaluator, nor an integral.
fn volume_under(surface: &BSplineSurface) -> f64 {
    let weight = |knots: &[f64], i: usize| (knots[i + 4] - knots[i]) / 4.0;
    let mut volume = 0.0;
    for i in 0..surface.nu {
        for j in 0..surface.nv {
            volume += surface.points[i * surface.nv + j][2]
                * weight(&surface.knots_u, i)
                * weight(&surface.knots_v, j);
        }
    }
    volume
}

/// The area of the surface by the midpoint rule over `n` by `n` cells of the parameter square, with the
/// derivatives of the library that fits surfaces (another evaluator than the one of the test kit).
fn area_by_cells(surface: &BSplineSurface, n: usize) -> f64 {
    let mut area = 0.0;
    for i in 0..n {
        for j in 0..n {
            let (u, v) = ((i as f64 + 0.5) / n as f64, (j as f64 + 0.5) / n as f64);
            let (_, su, sv) = surface.derivatives(u, v);
            let c = [
                su[1] * sv[2] - su[2] * sv[1],
                su[2] * sv[0] - su[0] * sv[2],
                su[0] * sv[1] - su[1] * sv[0],
            ];
            area += (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
        }
    }
    area / (n * n) as f64
}

/// The surface with `u` and `v` exchanged: its normal points the other way.
fn transposed(s: &BSplineSurface) -> BSplineSurface {
    let mut points = Vec::new();
    for i in 0..s.nv {
        for j in 0..s.nu {
            points.push(s.points[j * s.nv + i]);
        }
    }
    BSplineSurface::new(s.knots_v.clone(), s.knots_u.clone(), s.nv, s.nu, points)
}

/// The text of the file with the line that holds `needle` replaced by what `change` makes of it.
fn change_line(text: &str, needle: &str, change: impl Fn(&str) -> String) -> String {
    let mut found = 0;
    let lines: Vec<String> = text
        .lines()
        .map(|line| {
            if line.contains(needle) {
                found += 1;
                change(line)
            } else {
                line.to_string()
            }
        })
        .collect();
    assert_eq!(found, 1, "{needle}");
    lines.join("\n") + "\n"
}

/// The cube with the hill on top, written; and the number of the entity of the surface.
fn hill_file() -> (String, u64) {
    let (text, _) = write(&cube_with_top(&top(9, 8, hill)));
    let id = StepFile::parse(&text).ids_named("B_SPLINE_SURFACE_WITH_KNOTS")[0];
    (text, id)
}

#[test]
fn the_cube_with_a_spline_top_has_the_volume_and_the_area_of_calculus() {
    let surface = top(9, 8, hill);
    let (text, _) = write(&cube_with_top(&surface));
    let found = verify(&StepFile::parse(&text));
    assert_eq!((found.faces, found.nurbs, found.edges), (6, 1, 12));
    // the volume: the closed form of the integral of a spline, to rounding (the points are written to
    // seven decimals)
    let expected = volume_under(&surface);
    assert!(
        (found.volume - expected).abs() < 1e-6,
        "{} against {expected}",
        found.volume
    );
    // and the hill is the 1.0182 that OpenCASCADE says it is
    assert!(
        (found.volume - 1.018_227_92).abs() < 1e-6,
        "{}",
        found.volume
    );
    // the area of the top: another evaluator, a grid of cells
    let by_cells = area_by_cells(&surface, 200);
    assert!(
        (found.nurbs_area - by_cells).abs() < 1e-5 * by_cells,
        "{} against {by_cells}",
        found.nurbs_area
    );
    // nothing is off: the file declares the least uncertainty
    assert!(found.uncertainty <= 1e-7 * 1.001, "{}", found.uncertainty);
}

#[test]
fn a_surface_that_faces_the_other_way_gives_the_same_volume() {
    // `u` and `v` exchanged: the normal of the surface points down, the face up, and its loops turn
    // clockwise in the parameters.
    let surface = transposed(&top(9, 8, hill));
    let mut brep = cube_with_top(&surface);
    brep.faces
        .iter_mut()
        .filter(|f| matches!(f.surface, Surface::Nurbs(_)))
        .for_each(|f| f.same_sense = false);
    let (text, _) = write(&brep);
    let found = verify(&StepFile::parse(&text));
    let expected = volume_under(&top(9, 8, hill));
    assert!(
        (found.volume - expected).abs() < 1e-6,
        "{} against {expected}",
        found.volume
    );
}

#[test]
#[should_panic(expected = "off its surface")]
fn a_declaration_that_the_edges_do_not_keep_fails_the_reader() {
    // A flat top 3e-3 above the cube: the edges are that far from it, and the file says 1.2e-2.
    let (text, _) = write(&cube_with_top(&top(6, 6, |_, _| 1.003)));
    verify(&StepFile::parse(&text)); // it is fine as written
    let wrong = change_line(&text, "UNCERTAINTY_MEASURE_WITH_UNIT", |line| {
        let from = line.find("LENGTH_MEASURE(").unwrap() + "LENGTH_MEASURE(".len();
        let to = from + line[from..].find(')').unwrap();
        format!("{}1.E-7{}", &line[..from], &line[to..])
    });
    verify(&StepFile::parse(&wrong));
}

#[test]
#[should_panic(expected = "off its surface")]
fn a_control_point_moved_off_its_edges_fails_the_reader() {
    // The second control point of the first row lies on the edge `y = 0`: lifting it by 0.1 puts the
    // surface 0.05 above that edge, and the file declares 1e-7.
    let (text, id) = hill_file();
    let file = StepFile::parse(&text);
    let parts = fields(&file.entities[&id].args);
    let point = refs(fields(parts[3])[0])[1];
    let wrong = change_line(&text, &format!("#{point}=CARTESIAN_POINT("), |line| {
        let at = line.rfind(',').unwrap();
        let z: f64 = line[at + 1..line.len() - 3].parse().unwrap();
        format!("{},{}));", &line[..at], z + 0.1)
    });
    verify(&StepFile::parse(&wrong));
}

#[test]
#[should_panic(expected = "but it says it agrees (false)")]
fn a_sense_that_the_loops_do_not_follow_fails_the_reader() {
    let (text, id) = hill_file();
    let wrong = change_line(&text, &format!(",#{id},.T.);"), |line| {
        line.replace(",.T.);", ",.F.);")
    });
    verify(&StepFile::parse(&wrong));
}

#[test]
#[should_panic(expected = "knots and control points do not fit")]
fn knots_that_do_not_fit_the_control_points_fail_the_reader() {
    let (text, _) = hill_file();
    let wrong = change_line(&text, "(4,1,1,1,1,1,4),(4,1,1,1,1,4)", |line| {
        line.replace("(4,1,1,1,1,1,4)", "(4,1,1,1,1,2,4)")
    });
    verify(&StepFile::parse(&wrong));
}

#[test]
#[should_panic(expected = "knots and control points do not fit")]
fn a_degree_that_the_knots_do_not_follow_fails_the_reader() {
    let (text, _) = hill_file();
    let wrong = change_line(&text, "=B_SPLINE_SURFACE_WITH_KNOTS(", |line| {
        line.replacen("'',3,3,", "'',2,3,", 1)
    });
    verify(&StepFile::parse(&wrong));
}

#[test]
#[should_panic(expected = "a surface with no extent")]
fn a_surface_whose_knots_do_not_span_anything_fails_the_reader() {
    // the knots along `u` all equal: the multiplicities still fit the control points
    let (text, _) = hill_file();
    let wrong = change_line(&text, "),.UNSPECIFIED.);", |line| {
        let first = line.find('(').unwrap();
        let end = first + line[first..].find(')').unwrap();
        format!("{}(1.,1.,1.,1.,1.,1.,1.{}", &line[..first], &line[end..])
    });
    verify(&StepFile::parse(&wrong));
}

/// Writes the cube with a B-spline top to the file named by `SOLIDIFY_NURBS_OUT`, for the checks that need
/// another program: OpenCASCADE (`scripts/verify_step.py`) and a strict Part 21 reader.
#[test]
#[ignore = "writes a file; run with SOLIDIFY_NURBS_OUT set"]
fn write_the_part_for_the_checks_outside_cargo() {
    let Some(path) = std::env::var_os("SOLIDIFY_NURBS_OUT") else {
        println!("skipped: SOLIDIFY_NURBS_OUT not set");
        return;
    };
    std::fs::write(path, write(&cube_with_top(&top(9, 8, hill))).0).expect("the file");
}
