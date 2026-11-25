// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The edges of a solid: a straight line, a circle or a free-form curve between two vertices.
//!
//! Each function writes the curve and then the `EDGE_CURVE` that bounds the faces, children first
//! (see `sink.rs`), and returns the number of the `EDGE_CURVE`.

use std::io::{self, Write};

use super::sink::{Digits, Id, Sink, invalid};
use super::writer::Style;
use crate::brep::{Brep, Curve};
use crate::spline::BSpline;
use crate::validate::{norm, sub};

/// The unit direction of the straight edge `e`, from its first vertex to its second, as the file
/// says it (the faces that borrow it for the reference direction of their plane compute it again and
/// get the same entity).
pub(super) fn line_direction(brep: &Brep, e: usize) -> io::Result<[f64; 3]> {
    let [from, to] = brep.edges[e];
    let delta = sub(brep.points[to as usize], brep.points[from as usize]);
    let length = norm(delta);
    if length <= 0.0 || !length.is_finite() {
        return Err(invalid(format!("edge {e} has no length")));
    }
    Ok(delta.map(|x| x / length))
}

/// Writes the curve of the edge `e` and the `EDGE_CURVE`. `points` and `vertices` are the numbers
/// of the `CARTESIAN_POINT` and the `VERTEX_POINT` of every vertex of the B-rep.
pub(super) fn write_edge<W: Write>(
    sink: &mut Sink<W>,
    brep: &Brep,
    e: usize,
    points: &[Id],
    vertices: &[Id],
    style: Style,
) -> io::Result<Id> {
    let [from, to] = brep.edges[e];
    let curve = match brep.curves[e] {
        Curve::Line if style.compact.polyline_edges => {
            line_direction(brep, e)?; // an edge of no length is an error here too
            sink.entity("POLYLINE", |a| {
                a.label();
                a.references([points[from as usize], points[to as usize]]);
            })?
        }
        Curve::Line => {
            let vector = sink.vector(line_direction(brep, e)?)?;
            sink.entity("LINE", |a| {
                a.label();
                a.reference(points[from as usize]);
                a.reference(vector);
            })?
        }
        Curve::Circle {
            centre,
            axis,
            ref_dir,
            radius,
        } => {
            // With every digit: the plane of a circle that is a seam of a face on a surface of revolution (the meridian of a
            // torus) is where the face closes its boundary in the parameters of the surface, and a centre rounded to the digits
            // of the positions leaves it a few hundredths of a micron off the axis, which OpenCASCADE, where nothing else is
            // off by more than its own 1e-7, takes for a wire that does not close at the inner ring of a thick torus.
            let centre = sink.point(centre, Digits::Derived)?;
            let axis = sink.direction(axis)?;
            let reference = sink.direction(ref_dir)?;
            let placement = sink.axis2(centre, axis, Some(reference))?;
            sink.shared("CIRCLE", |a| {
                a.label();
                a.reference(placement);
                a.wrap();
                a.derived(radius);
            })?
        }
        Curve::Spline(i) => write_bspline(sink, &brep.splines[i as usize], style.positions)?,
    };
    sink.entity("EDGE_CURVE", |a| {
        a.label();
        a.reference(vertices[from as usize]);
        a.reference(vertices[to as usize]);
        a.reference(curve);
        a.flag(true);
    })
}

/// Writes `curve` as a `B_SPLINE_CURVE_WITH_KNOTS`, after its control points, and returns its number.
pub(super) fn write_bspline<W: Write>(
    sink: &mut Sink<W>,
    curve: &BSpline,
    positions: Digits,
) -> io::Result<Id> {
    let mut controls = Vec::with_capacity(curve.points.len());
    for p in &curve.points {
        controls.push(sink.point(*p, positions)?);
    }
    let (multiplicities, knots) = curve.knot_list();
    sink.entity("B_SPLINE_CURVE_WITH_KNOTS", |a| {
        a.label();
        a.int(crate::spline::DEGREE as i64);
        a.references(controls.iter().copied());
        a.raw(".UNSPECIFIED.");
        a.flag(curve.is_closed());
        a.raw(".F.");
        a.wrap();
        a.ints(multiplicities.iter().map(|&m| m as i64));
        a.wrap();
        a.reals(knots.iter().copied());
        a.raw(".UNSPECIFIED.");
    })
}
