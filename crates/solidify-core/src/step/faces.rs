// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The faces of a solid: loops of edges on a surface.
//!
//! A face is written children first: the oriented edges of each loop, the loop and its bound, the
//! surface (a plane with its placement and normal, or a curved surface), and last the
//! `ADVANCED_FACE`. A surface that several faces lie on (a cylinder cut in two) is written once.
//!
//! **A new kind of surface is one function** `write_<kind>(sink, ..) -> io::Result<Id>` that writes
//! its entities children first and returns the number of the surface, and one arm in
//! [`write_curved`].

use std::io::{self, Write};

use super::edges::{line_direction, write_bspline};
use super::sink::{Digits, Id, Sink, invalid};
use super::writer::Style;
use crate::brep::{Brep, Face, Surface};
use crate::curved::Curved;
use crate::nurbs::{BSplineSurface, DEGREE};
use crate::validate::{cross, dot, norm, sub};

/// What writing the faces of one B-rep needs to remember.
pub(super) struct Faces<'a> {
    brep: &'a Brep,
    /// The `EDGE_CURVE` of every edge.
    edges: &'a [Id],
    /// The `CARTESIAN_POINT` of every vertex.
    points: &'a [Id],
    /// The surface entity of every curved surface already written (a number of [`Brep::curved`]).
    surfaces: Vec<Option<Id>>,
    oriented: Vec<Id>,
    bounds: Vec<Id>,
    style: Style,
    /// Is the face a flat face that a curved face is tangent to ([`Brep::tangent_to_curved`])? The faces are written in order.
    /// (A triangle has the plane of its corners, whatever lies beside it.)
    beside: Vec<bool>,
    written: usize,
}

impl<'a> Faces<'a> {
    pub(super) fn new(brep: &'a Brep, edges: &'a [Id], points: &'a [Id], style: Style) -> Self {
        Self {
            brep,
            edges,
            points,
            surfaces: vec![None; brep.curved.len()],
            oriented: Vec::new(),
            bounds: Vec::new(),
            style,
            beside: brep.tangent_to_curved(),
            written: 0,
        }
    }

    /// Writes the face with its loops and its surface and returns the number of the `ADVANCED_FACE`.
    pub(super) fn write<W: Write>(&mut self, sink: &mut Sink<W>, face: &Face) -> io::Result<Id> {
        let brep = self.brep;
        let beside = self.beside[self.written] && face.merged;
        self.written += 1;
        self.bounds.clear();
        for (i, l) in brep.loops_of(face).iter().enumerate() {
            self.oriented.clear();
            for o in brep.edges_of(l) {
                let edge = self.edges[o.edge as usize];
                let oriented = sink.entity("ORIENTED_EDGE", |a| {
                    a.label();
                    a.raw("*");
                    a.raw("*");
                    a.reference(edge);
                    a.flag(o.forward);
                })?;
                self.oriented.push(oriented);
            }
            let ring = sink.entity("EDGE_LOOP", |a| {
                a.label();
                a.references(self.oriented.iter().copied());
            })?;
            let kind = if i == 0 {
                "FACE_OUTER_BOUND"
            } else {
                "FACE_BOUND"
            };
            let bound = sink.entity(kind, |a| {
                a.label();
                a.reference(ring);
                a.flag(true);
            })?;
            self.bounds.push(bound);
        }
        let surface = match face.surface {
            Surface::Plane => self.plane(sink, face, beside)?,
            Surface::Curved(i) => match self.surfaces[i as usize] {
                Some(id) if sink.shares() => id,
                _ => {
                    let id = write_curved(sink, &brep.curved[i as usize], self.style.positions)?;
                    self.surfaces[i as usize] = Some(id);
                    id
                }
            },
            Surface::Nurbs(i) => write_nurbs(sink, &brep.nurbs[i as usize], self.style.positions)?,
        };
        sink.entity("ADVANCED_FACE", |a| {
            a.label();
            a.references(self.bounds.iter().copied());
            a.reference(surface);
            a.flag(face.same_sense);
        })
    }

    /// The plane of a face: its placement at a vertex of the face, the normal and a reference
    /// direction that lies in the plane. The reference direction of a triangle is the direction of
    /// its first edge, which lies in the plane exactly (the edge is already in the file, so the same
    /// entity is found); that of a face of several triangles is the direction of its first edge with
    /// the part along the normal taken out, since an edge only lies in a fitted plane up to the noise
    /// of the coordinates.
    fn plane<W: Write>(&self, sink: &mut Sink<W>, face: &Face, beside: bool) -> io::Result<Id> {
        let brep = self.brep;
        let first = brep.edges_of(&brep.loops_of(face)[0])[0];
        let normal = if beside {
            sink.exact_direction(face.normal)?
        } else {
            sink.direction(face.normal)?
        };
        let reference = if self.style.compact.omit_plane_reference {
            None
        } else {
            let reference = if face.merged {
                let [from, to] = brep.edges[first.edge as usize];
                let along = sub(brep.points[to as usize], brep.points[from as usize]);
                in_plane_direction(along, face.normal)
            } else {
                line_direction(brep, first.edge as usize)?
            };
            Some(sink.direction(reference)?)
        };
        // A face of several triangles that a curved face is tangent to is placed at its vertex taken onto the plane, with all
        // its digits: the plane is then the one the program made tangent to that face, and not the plane through a corner
        // that was placed a hair off it and rounded (see `contact`). The others keep the digits of their corners.
        let location = if beside {
            let at = brep.points[face.origin as usize];
            let off = dot(face.normal, at) - face.offset;
            sink.point(
                std::array::from_fn(|i| at[i] - off * face.normal[i]),
                Digits::Exact,
            )?
        } else {
            self.points[face.origin as usize]
        };
        let placement = sink.axis2(location, normal, reference)?;
        sink.entity("PLANE", |a| {
            a.label();
            a.reference(placement);
        })
    }
}

/// Writes a curved surface (everything but a plane) and returns its number.
fn write_curved<W: Write>(
    sink: &mut Sink<W>,
    surface: &Curved,
    positions: Digits,
) -> io::Result<Id> {
    if let Curved::Extrusion(e) = surface {
        // The curve that is swept, and the direction it is swept in.
        let curve = write_bspline(sink, &e.profile, positions)?;
        let vector = sink.vector(e.axis)?;
        return sink.entity("SURFACE_OF_LINEAR_EXTRUSION", |a| {
            a.label();
            a.reference(curve);
            a.reference(vector);
        });
    }
    // The point the surface is placed at, and the numbers that go with it.
    let (name, location, sizes): (&str, [f64; 3], Vec<f64>) = match surface {
        Curved::Cylinder(c) => ("CYLINDRICAL_SURFACE", c.origin, vec![c.radius]),
        Curved::Cone(c) => {
            let at = std::array::from_fn(|i| c.apex[i] + c.base * c.axis[i]);
            (
                "CONICAL_SURFACE",
                at,
                vec![c.base * c.half_angle.tan(), c.half_angle],
            )
        }
        Curved::Torus(t) => ("TOROIDAL_SURFACE", t.centre, vec![t.major, t.minor]),
        Curved::Sphere(s) => ("SPHERICAL_SURFACE", s.centre, vec![s.radius]),
        Curved::Extrusion(_) => unreachable!("written above"),
    };
    // Written with every digit: a surface is judged by how exactly it touches the next (see `Sink::exact_direction`), and
    // the sizes are chosen to be what twelve decimals say (`contact::snap_sizes`).
    let location = sink.point(location, Digits::Exact)?;
    let axis = sink.exact_direction(surface.axis())?;
    let reference = sink.direction(surface.ref_dir())?;
    let placement = sink.axis2(location, axis, Some(reference))?;
    sink.shared(name, |a| {
        a.label();
        a.reference(placement);
        for size in &sizes {
            a.derived(*size);
        }
    })
}

/// Writes a bicubic B-spline surface as a `B_SPLINE_SURFACE_WITH_KNOTS`, after its control points, and
/// returns its number. The knots are written over `[0, 1]` in both directions, the way CAD systems write
/// them: the surface is the same, only the parameters are scaled.
fn write_nurbs<W: Write>(
    sink: &mut Sink<W>,
    surface: &BSplineSurface,
    positions: Digits,
) -> io::Result<Id> {
    let mut controls = Vec::with_capacity(surface.points.len());
    for p in &surface.points {
        controls.push(sink.point(*p, positions)?);
    }
    // the distinct knots with their multiplicities, the knots scaled to [0, 1]
    let unit = |(multiplicities, knots): (Vec<usize>, Vec<f64>)| {
        let (low, high) = (knots[0], knots[knots.len() - 1]);
        if high.partial_cmp(&low) != Some(std::cmp::Ordering::Greater) {
            return Err(invalid("a B-spline surface has no extent".into()));
        }
        let scaled: Vec<f64> = knots.iter().map(|k| (k - low) / (high - low)).collect();
        Ok((multiplicities, scaled))
    };
    let (rows_u, knots_u) = unit(surface.knot_list_u())?;
    let (rows_v, knots_v) = unit(surface.knot_list_v())?;
    sink.entity("B_SPLINE_SURFACE_WITH_KNOTS", |a| {
        a.label();
        a.int(DEGREE as i64);
        a.int(DEGREE as i64);
        a.wrap();
        // the control points as a list of rows, along `u`, each of them along `v`
        a.list(|rows| {
            for row in controls.chunks(surface.nv) {
                rows.wrap();
                rows.references(row.iter().copied());
            }
        });
        a.wrap();
        a.raw(".UNSPECIFIED.");
        a.flag(false);
        a.flag(false);
        a.flag(false);
        a.wrap();
        a.ints(rows_u.iter().map(|&m| m as i64));
        a.ints(rows_v.iter().map(|&m| m as i64));
        a.wrap();
        a.reals(knots_u.iter().copied());
        a.reals(knots_v.iter().copied());
        a.raw(".UNSPECIFIED.");
    })
}

/// A unit vector in the plane with this normal, along `along` as far as that
/// lies in the plane: its component along the normal is taken out, so the
/// result is exactly perpendicular to the normal. When `along` is (nearly)
/// parallel to the normal, any direction of the plane will do.
pub(super) fn in_plane_direction(along: [f64; 3], normal: [f64; 3]) -> [f64; 3] {
    let lift = dot(along, normal);
    let flat = [
        along[0] - lift * normal[0],
        along[1] - lift * normal[1],
        along[2] - lift * normal[2],
    ];
    let length = norm(flat);
    if length > 1e-3 * norm(along) && length > 0.0 {
        return flat.map(|x| x / length);
    }
    // Cross the normal with the axis it is least aligned with.
    let axis = (0..3)
        .min_by(|&i, &j| normal[i].abs().total_cmp(&normal[j].abs()))
        .expect("three axes");
    let mut unit = [0.0; 3];
    unit[axis] = 1.0;
    let perpendicular = cross(normal, unit);
    let length = norm(perpendicular);
    perpendicular.map(|x| x / length)
}
