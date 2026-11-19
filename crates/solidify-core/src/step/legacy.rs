// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The STEP writer of `sw-dev` 5672f20 (the merge of solids with cavities), kept as the oracle of
//! the tests.
//!
//! The writer of the program numbers its entities as it writes them, shares the geometry that
//! repeats and writes children before parents (see `sink.rs`). This module is the writer as it
//! was before that: every entity numbered from an index, parents first, nothing shared; solids
//! with cavities as `BREP_WITH_VOIDS`. It is compiled for the tests only. `same.rs` compares what
//! the two writers say about one B-rep, so that a change of layout or of digits is judged against
//! what the file meant. Do not improve it: its value is that it does not change. Kinds of
//! surface that came later are not written (they stop the test that meets them, and `faces` of
//! such a B-rep are not compared).

use std::io::{self, Write};

use super::format::{real, string, timestamp, write_derived, write_real};
use super::{StepOptions, StepStats};
use crate::brep::{Brep, Curve, Face, Surface};
use crate::curved::Curved;
use crate::nesting::Role;
use crate::spline::BSpline;
use crate::unit::LengthUnit;
use crate::validate::{cross, dot, norm, sub};

/// Smallest uncertainty written into the file, in the file's length unit.
const MIN_UNCERTAINTY: f64 = 1e-7;
/// The uncertainty is this many times the largest distance of a vertex from the
/// planes of its faces.
const UNCERTAINTY_MARGIN: f64 = 4.0;
/// Entities of the fixed part of the file that do not depend on the unit.
const FIXED_ENTITIES: u64 = 20;
/// Extra entities that define the inch or the foot in terms of the millimetre.
const CONVERSION_UNIT_ENTITIES: u64 = 3;
/// References per line in long lists.
const REFERENCES_PER_LINE: usize = 8;

/// First entity number of every group of entities.
struct Ids {
    point: u64,
    vertex: u64,
    /// Four entities per edge: `EDGE_CURVE`, `LINE`, `VECTOR`, `DIRECTION`.
    edge: u64,
    /// The faces, each as many entities as it needs (see [`face_entities`]).
    face: u64,
    /// The solids (see [`plan_solids`]): a `CLOSED_SHELL` and a `MANIFOLD_SOLID_BREP` for each
    /// solid without cavities, and for each cavity a `CLOSED_SHELL` and an `ORIENTED_CLOSED_SHELL`.
    shell: u64,
}

/// Entities of a face: the face itself, a bound and a loop for each of its loops
/// with one oriented edge for each edge, and its surface. A plane has a
/// placement and a normal; a face of several triangles has a direction of its own
/// for the reference of the placement (the direction of an edge only lies in the
/// plane up to the noise of the coordinates), while a triangle borrows the
/// direction of its first edge, which lies in its plane exactly. A cylinder, a
/// cone, a torus or a sphere has the surface, a placement, a point of the axis and
/// two directions.
fn face_entities(brep: &Brep, face: &Face) -> u64 {
    let loops: u64 = brep
        .loops_of(face)
        .iter()
        .map(|l| 2 + u64::from(l.len))
        .sum();
    match face.surface {
        Surface::Plane => 4 + u64::from(face.merged) + loops,
        Surface::Curved(i) => match &brep.curved[i as usize] {
            // The face, the surface, its curve with a point for each control point, a vector
            // and a direction.
            Curved::Extrusion(e) => 5 + e.profile.points.len() as u64 + loops,
            _ => 6 + loops,
        },
        Surface::Nurbs(_) => unreachable!("the oracle is the writer before B-spline faces"),
    }
}

/// Entities of an edge: the edge and its curve. A line has a vector and a
/// direction; a circle has a placement, a centre and two directions.
fn edge_entities(brep: &Brep, curve: &Curve) -> u64 {
    match curve {
        Curve::Line => 4,
        Curve::Circle { .. } => 6,
        // The edge, the curve and a point for each of its control points.
        Curve::Spline(i) => 2 + brep.splines[*i as usize].points.len() as u64,
    }
}

/// Writes `curve` as a `B_SPLINE_CURVE_WITH_KNOTS` with the number `id`, followed by its
/// control points (one `CARTESIAN_POINT` each, from the number `id + 1`).
fn write_bspline<W: Write>(w: &mut W, id: u64, curve: &BSpline) -> io::Result<()> {
    let n = curve.points.len() as u64;
    write!(
        w,
        "#{id}=B_SPLINE_CURVE_WITH_KNOTS('',{},(",
        crate::spline::DEGREE
    )?;
    write_references(w, (0..n).map(|k| id + 1 + k))?;
    let (multiplicities, knots) = curve.knot_list();
    write!(
        w,
        "),.UNSPECIFIED.,{},.F.,\n  (",
        if curve.is_closed() { ".T." } else { ".F." }
    )?;
    for (k, m) in multiplicities.iter().enumerate() {
        if k > 0 {
            w.write_all(b",")?;
        }
        write!(w, "{m}")?;
    }
    w.write_all(b"),\n  (")?;
    for (k, knot) in knots.iter().enumerate() {
        if k > 0 {
            w.write_all(b",")?;
            if k % 8 == 0 {
                w.write_all(b"\n   ")?;
            }
        }
        write_derived(w, *knot)?;
    }
    w.write_all(b"),.UNSPECIFIED.);\n")?;
    for (k, point) in curve.points.iter().enumerate() {
        write!(w, "#{}=CARTESIAN_POINT('',(", id + 1 + k as u64)?;
        write_triple(w, *point, write_derived)?;
        w.write_all(b"));\n")?;
    }
    Ok(())
}

struct Counting<W> {
    inner: W,
    bytes: u64,
}

impl<W: Write> Write for Counting<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(buf)?;
        self.bytes += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

pub(crate) fn write_brep<W: Write>(
    brep: &Brep,
    options: &StepOptions,
    out: W,
) -> io::Result<StepStats> {
    let vertices = brep.points.len() as u64;

    // Where the entities of every edge start, relative to the first edge.
    let mut edge_start = Vec::with_capacity(brep.edges.len());
    let mut edges_total = 0u64;
    for curve in &brep.curves {
        edge_start.push(edges_total);
        edges_total += edge_entities(brep, curve);
    }

    // Where the entities of every face start, relative to the first face.
    let mut face_start = Vec::with_capacity(brep.faces.len() + 1);
    let mut faces_total = 0u64;
    for face in &brep.faces {
        face_start.push(faces_total);
        faces_total += face_entities(brep, face);
    }

    let fixed = FIXED_ENTITIES
        + if options.unit.conversion_based().is_some() {
            CONVERSION_UNIT_ENTITIES
        } else {
            0
        };
    let point = fixed + 1;
    let vertex = point + vertices;
    let edge = vertex + vertices;
    let face = edge + edges_total;
    let ids = Ids {
        point,
        vertex,
        edge,
        face,
        shell: face + faces_total,
    };
    let solids = plan_solids(brep, ids.shell);
    let mut w = Counting {
        inner: out,
        bytes: 0,
    };

    let uncertainty = MIN_UNCERTAINTY.max(UNCERTAINTY_MARGIN * brep.deviation);
    write_header(&mut w, options)?;
    write_product(&mut w, options, &solids, uncertainty)?;

    // Points and vertices.
    for (v, (c, &moved)) in brep.points.iter().zip(&brep.moved).enumerate() {
        write!(w, "#{}=CARTESIAN_POINT('',(", ids.point + v as u64)?;
        write_triple(&mut w, *c, if moved { write_derived } else { write_real })?;
        w.write_all(b"));\n")?;
    }
    for v in 0..vertices {
        writeln!(
            w,
            "#{}=VERTEX_POINT('',#{});",
            ids.vertex + v,
            ids.point + v
        )?;
    }

    // Edges: a line or a circle from the first to the second vertex, shared by two faces.
    for (e, &[from, to]) in brep.edges.iter().enumerate() {
        let id = ids.edge + edge_start[e];
        writeln!(
            w,
            "#{id}=EDGE_CURVE('',#{},#{},#{},.T.);",
            ids.vertex + u64::from(from),
            ids.vertex + u64::from(to),
            id + 1
        )?;
        match brep.curves[e] {
            Curve::Line => {
                let delta = sub(brep.points[to as usize], brep.points[from as usize]);
                let length = norm(delta);
                if length <= 0.0 || !length.is_finite() {
                    return Err(invalid(format!("edge {e} has no length")));
                }
                writeln!(
                    w,
                    "#{}=LINE('',#{},#{});",
                    id + 1,
                    ids.point + u64::from(from),
                    id + 2
                )?;
                writeln!(w, "#{}=VECTOR('',#{},1.);", id + 2, id + 3)?;
                write!(w, "#{}=DIRECTION('',(", id + 3)?;
                write_triple(&mut w, delta.map(|x| x / length), write_derived)?;
                w.write_all(b"));\n")?;
            }
            Curve::Circle {
                centre,
                axis,
                ref_dir,
                radius,
            } => {
                writeln!(w, "#{}=CIRCLE('',#{},", id + 1, id + 2)?;
                write!(w, "  ")?;
                write_derived(&mut w, radius)?;
                w.write_all(b");\n")?;
                writeln!(
                    w,
                    "#{}=AXIS2_PLACEMENT_3D('',#{},#{},#{});",
                    id + 2,
                    id + 3,
                    id + 4,
                    id + 5
                )?;
                write!(w, "#{}=CARTESIAN_POINT('',(", id + 3)?;
                write_triple(&mut w, centre, write_derived)?;
                w.write_all(b"));\n")?;
                write!(w, "#{}=DIRECTION('',(", id + 4)?;
                write_triple(&mut w, axis, write_derived)?;
                w.write_all(b"));\n")?;
                write!(w, "#{}=DIRECTION('',(", id + 5)?;
                write_triple(&mut w, ref_dir, write_derived)?;
                w.write_all(b"));\n")?;
            }
            Curve::Spline(i) => write_bspline(&mut w, id + 1, &brep.splines[i as usize])?,
        }
    }

    // Faces: a plane each, its normal pointing out of the solid, bounded by an
    // outer loop and one loop for each hole.
    let mut bounds: Vec<u64> = Vec::new();
    for (f, face) in brep.faces.iter().enumerate() {
        let id = ids.face + face_start[f];
        let loops = brep.loops_of(face);
        bounds.clear();
        let mut at = id + 1;
        for l in loops {
            bounds.push(at);
            at += 2 + u64::from(l.len);
        }
        let plane = at;

        write!(w, "#{id}=ADVANCED_FACE('',(")?;
        write_references(&mut w, bounds.iter().copied())?;
        writeln!(
            w,
            "),#{plane},{});",
            if face.same_sense { ".T." } else { ".F." }
        )?;
        for (i, l) in loops.iter().enumerate() {
            let bound = bounds[i];
            let kind = if i == 0 {
                "FACE_OUTER_BOUND"
            } else {
                "FACE_BOUND"
            };
            writeln!(w, "#{bound}={kind}('',#{},.T.);", bound + 1)?;
            write!(w, "#{}=EDGE_LOOP('',(", bound + 1)?;
            write_references(&mut w, (0..u64::from(l.len)).map(|k| bound + 2 + k))?;
            writeln!(w, "));")?;
            for (k, o) in brep.edges_of(l).iter().enumerate() {
                writeln!(
                    w,
                    "#{}=ORIENTED_EDGE('',*,*,#{},{});",
                    bound + 2 + k as u64,
                    ids.edge + edge_start[o.edge as usize],
                    if o.forward { ".T." } else { ".F." }
                )?;
            }
        }
        if let Surface::Curved(index) = face.surface {
            let surface = &brep.curved[index as usize];
            if let Curved::Extrusion(e) = surface {
                // The curve that is swept, and the direction it is swept in.
                let after = plane + 2 + e.profile.points.len() as u64;
                writeln!(
                    w,
                    "#{plane}=SURFACE_OF_LINEAR_EXTRUSION('',#{},#{after});",
                    plane + 1
                )?;
                write_bspline(&mut w, plane + 1, &e.profile)?;
                writeln!(w, "#{after}=VECTOR('',#{},1.);", after + 1)?;
                write!(w, "#{}=DIRECTION('',(", after + 1)?;
                write_triple(&mut w, e.axis, write_derived)?;
                w.write_all(b"));\n")?;
                continue;
            }
            // The point the surface is placed at, and the numbers that go with it.
            let (location, sizes): ([f64; 3], Vec<f64>) = match surface {
                Curved::Cylinder(c) => {
                    write!(w, "#{plane}=CYLINDRICAL_SURFACE('',#{},", plane + 1)?;
                    (c.origin, vec![c.radius])
                }
                Curved::Cone(c) => {
                    write!(w, "#{plane}=CONICAL_SURFACE('',#{},", plane + 1)?;
                    let at = std::array::from_fn(|i| c.apex[i] + c.base * c.axis[i]);
                    (at, vec![c.base * c.half_angle.tan(), c.half_angle])
                }
                Curved::Torus(t) => {
                    write!(w, "#{plane}=TOROIDAL_SURFACE('',#{},", plane + 1)?;
                    (t.centre, vec![t.major, t.minor])
                }
                Curved::Sphere(s) => {
                    write!(w, "#{plane}=SPHERICAL_SURFACE('',#{},", plane + 1)?;
                    (s.centre, vec![s.radius])
                }
                Curved::Extrusion(_) => unreachable!("written above"),
            };
            for (k, size) in sizes.iter().enumerate() {
                if k > 0 {
                    w.write_all(b",")?;
                }
                write_derived(&mut w, *size)?;
            }
            w.write_all(b");\n")?;
            writeln!(
                w,
                "#{}=AXIS2_PLACEMENT_3D('',#{},#{},#{});",
                plane + 1,
                plane + 2,
                plane + 3,
                plane + 4
            )?;
            write!(w, "#{}=CARTESIAN_POINT('',(", plane + 2)?;
            write_triple(&mut w, location, write_derived)?;
            w.write_all(b"));\n")?;
            write!(w, "#{}=DIRECTION('',(", plane + 3)?;
            write_triple(&mut w, surface.axis(), write_derived)?;
            w.write_all(b"));\n")?;
            write!(w, "#{}=DIRECTION('',(", plane + 4)?;
            write_triple(&mut w, surface.ref_dir(), write_derived)?;
            w.write_all(b"));\n")?;
            continue;
        }
        writeln!(w, "#{plane}=PLANE('',#{});", plane + 1)?;
        // The plane's reference direction is the direction of the first edge,
        // which lies in the plane.
        let first = brep.edges_of(&loops[0])[0];
        let reference = if face.merged {
            plane + 3
        } else {
            ids.edge + edge_start[first.edge as usize] + 3
        };
        writeln!(
            w,
            "#{}=AXIS2_PLACEMENT_3D('',#{},#{},#{});",
            plane + 1,
            ids.point + u64::from(face.origin),
            plane + 2,
            reference
        )?;
        write!(w, "#{}=DIRECTION('',(", plane + 2)?;
        write_triple(&mut w, face.normal, write_derived)?;
        w.write_all(b"));\n")?;
        if face.merged {
            let [from, to] = brep.edges[first.edge as usize];
            let along = sub(brep.points[to as usize], brep.points[from as usize]);
            write!(w, "#{}=DIRECTION('',(", plane + 3)?;
            write_triple(
                &mut w,
                in_plane_direction(along, face.normal),
                write_derived,
            )?;
            w.write_all(b"));\n")?;
        }
    }

    // The solids: each is its outer shell and the shells of its cavities.
    let mut faces_of_shell: Vec<Vec<u64>> = vec![Vec::new(); brep.shells];
    for (f, face) in brep.faces.iter().enumerate() {
        faces_of_shell[face.shell as usize].push(ids.face + face_start[f]);
    }
    write_solids(&mut w, &options.name, &solids, &faces_of_shell)?;

    w.write_all(b"ENDSEC;\nEND-ISO-10303-21;\n")?;
    w.flush()?;
    Ok(StepStats {
        vertices: brep.points.len(),
        edges: brep.edges.len(),
        faces: brep.faces.len(),
        planar_faces: brep.planar_faces,
        cylindrical_faces: brep.cylindrical_faces,
        conical_faces: brep.conical_faces,
        toroidal_faces: brep.toroidal_faces,
        spherical_faces: brep.spherical_faces,
        extruded_faces: brep.extruded_faces,
        nurbs_faces: brep.nurbs_faces,
        solids: solids.len(),
        voids: brep.shells - solids.len(),
        bytes: w.bytes,
        max_distance: brep.max_distance,
        mean_distance: brep.mean_distance,
    })
}

/// One solid of the file and where its entities are: the `CLOSED_SHELL` of its outer shell, then
/// for each cavity a `CLOSED_SHELL` and the `ORIENTED_CLOSED_SHELL` that turns it, then the solid
/// itself (`MANIFOLD_SOLID_BREP`, or `BREP_WITH_VOIDS` with cavities). A solid without cavities
/// takes two entities, the same two as ever.
struct SolidPlan {
    /// The outer shell (a number of [`Brep::roles`]).
    outer: u32,
    /// The cavities, as shell numbers.
    voids: Vec<u32>,
    /// The number of the first entity.
    first: u64,
}

impl SolidPlan {
    /// The entity of the solid.
    fn id(&self) -> u64 {
        self.first + 1 + 2 * self.voids.len() as u64
    }

    /// The `CLOSED_SHELL` of cavity `k`, and the `ORIENTED_CLOSED_SHELL` that uses it.
    fn cavity(&self, k: usize) -> (u64, u64) {
        let first = self.first + 1 + 2 * k as u64;
        (first, first + 1)
    }
}

/// The solids of `brep`, in the order of their outer shells, from the entity number `first`.
fn plan_solids(brep: &Brep, first: u64) -> Vec<SolidPlan> {
    let mut solids: Vec<SolidPlan> = Vec::new();
    let mut at = first;
    let mut place_of = vec![usize::MAX; brep.shells];
    for (shell, role) in brep.roles.iter().enumerate() {
        if *role == Role::Solid {
            place_of[shell] = solids.len();
            solids.push(SolidPlan {
                outer: shell as u32,
                voids: Vec::new(),
                first: 0,
            });
        }
    }
    for (shell, role) in brep.roles.iter().enumerate() {
        if let Role::Void { of } = role {
            solids[place_of[*of as usize]].voids.push(shell as u32);
        }
    }
    for solid in &mut solids {
        solid.first = at;
        at += 2 + 2 * solid.voids.len() as u64;
    }
    solids
}

/// Writes the shells and the solids. The shell of a cavity is written like the shell of any
/// solid, its faces facing away from the space it encloses (into the material: the B-rep has
/// them so), and the oriented shell turns it the other way with `.F.`, which is what the
/// standard asks of a void (ISO 10303-42: every `orientation` of `brep_with_voids.voids` is
/// false) and what OpenCASCADE's own writer does.
fn write_solids<W: Write>(
    w: &mut W,
    name: &str,
    solids: &[SolidPlan],
    faces_of_shell: &[Vec<u64>],
) -> io::Result<()> {
    for solid in solids {
        write!(w, "#{}=CLOSED_SHELL('',(", solid.first)?;
        write_references(w, faces_of_shell[solid.outer as usize].iter().copied())?;
        w.write_all(b"));\n")?;
        for (k, &shell) in solid.voids.iter().enumerate() {
            let (closed, oriented) = solid.cavity(k);
            write!(w, "#{closed}=CLOSED_SHELL('',(")?;
            write_references(w, faces_of_shell[shell as usize].iter().copied())?;
            w.write_all(b"));\n")?;
            writeln!(w, "#{oriented}=ORIENTED_CLOSED_SHELL('',*,#{closed},.F.);")?;
        }
        if solid.voids.is_empty() {
            writeln!(
                w,
                "#{}=MANIFOLD_SOLID_BREP({},#{});",
                solid.id(),
                string(name),
                solid.first
            )?;
        } else {
            write!(
                w,
                "#{}=BREP_WITH_VOIDS({},#{},(",
                solid.id(),
                string(name),
                solid.first
            )?;
            write_references(w, (0..solid.voids.len()).map(|k| solid.cavity(k).1))?;
            w.write_all(b"));\n")?;
        }
    }
    Ok(())
}

/// A unit vector in the plane with this normal, along `along` as far as that
/// lies in the plane: its component along the normal is taken out, so the
/// result is exactly perpendicular to the normal. When `along` is (nearly)
/// parallel to the normal, any direction of the plane will do.
fn in_plane_direction(along: [f64; 3], normal: [f64; 3]) -> [f64; 3] {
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

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn write_triple<W: Write>(
    w: &mut W,
    values: [f64; 3],
    write_value: fn(&mut W, f64) -> io::Result<()>,
) -> io::Result<()> {
    for (i, value) in values.into_iter().enumerate() {
        if i > 0 {
            w.write_all(b",")?;
        }
        write_value(w, value)?;
    }
    Ok(())
}

/// Writes `#1,#2,#3...`, starting a new line every few references so no line
/// gets enormous.
fn write_references<W: Write>(w: &mut W, ids: impl Iterator<Item = u64>) -> io::Result<()> {
    for (i, id) in ids.enumerate() {
        if i > 0 {
            w.write_all(b",")?;
            if i % REFERENCES_PER_LINE == 0 {
                w.write_all(b"\n  ")?;
            }
        }
        write!(w, "#{id}")?;
    }
    Ok(())
}

fn write_header<W: Write>(w: &mut W, options: &StepOptions) -> io::Result<()> {
    let created = options.created.unwrap_or_else(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    });
    let version = format!("Solidify {}", env!("CARGO_PKG_VERSION"));
    write!(
        w,
        "ISO-10303-21;\nHEADER;\n\
         FILE_DESCRIPTION(('Solid converted from a triangle mesh: planar faces and the',\n  \
         'cylinders, cones, tori, spheres and free-form walls found in it'),'2;1');\n\
         FILE_NAME({},{},\n  ('Solidify'),(''),{},{},'');\n\
         FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));\n\
         ENDSEC;\nDATA;\n",
        string(&options.file_name),
        string(&timestamp(created)),
        string(&version),
        string(&version),
    )
}

/// The fixed part: product, shape representation, units and uncertainty.
fn write_product<W: Write>(
    w: &mut W,
    options: &StepOptions,
    solids: &[SolidPlan],
    uncertainty: f64,
) -> io::Result<()> {
    let name = string(&options.name);
    writeln!(
        w,
        "#1=APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#2);"
    )?;
    writeln!(
        w,
        "#2=APPLICATION_CONTEXT('core data for automotive mechanical design processes');"
    )?;
    writeln!(w, "#3=SHAPE_DEFINITION_REPRESENTATION(#4,#10);")?;
    writeln!(w, "#4=PRODUCT_DEFINITION_SHAPE('','',#5);")?;
    writeln!(w, "#5=PRODUCT_DEFINITION('design','',#6,#9);")?;
    writeln!(w, "#6=PRODUCT_DEFINITION_FORMATION('','',#7);")?;
    writeln!(w, "#7=PRODUCT({name},{name},'',(#8));")?;
    writeln!(w, "#8=PRODUCT_CONTEXT('',#2,'mechanical');")?;
    writeln!(
        w,
        "#9=PRODUCT_DEFINITION_CONTEXT('part definition',#2,'design');"
    )?;
    write!(w, "#10=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#11")?;
    for solid in solids {
        write!(w, ",#{}", solid.id())?;
    }
    writeln!(w, "),#16);")?;
    writeln!(w, "#11=AXIS2_PLACEMENT_3D('',#12,#13,#14);")?;
    writeln!(w, "#12=CARTESIAN_POINT('',(0.,0.,0.));")?;
    writeln!(w, "#13=DIRECTION('',(0.,0.,1.));")?;
    writeln!(w, "#14=DIRECTION('',(1.,0.,0.));")?;
    writeln!(w, "#15=PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,(#7));")?;
    // Long entities are broken over several lines, as other writers do, for the
    // sake of readers with fixed-size line buffers.
    writeln!(w, "#16=(GEOMETRIC_REPRESENTATION_CONTEXT(3)")?;
    writeln!(w, "  GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#20))")?;
    writeln!(w, "  GLOBAL_UNIT_ASSIGNED_CONTEXT((#17,#18,#19))")?;
    writeln!(
        w,
        "  REPRESENTATION_CONTEXT('Context #1','3D Context with UNIT and UNCERTAINTY'));"
    )?;
    match options.unit {
        LengthUnit::Micrometre => writeln!(
            w,
            "#17=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MICRO.,.METRE.));"
        )?,
        LengthUnit::Millimetre => writeln!(
            w,
            "#17=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.));"
        )?,
        LengthUnit::Centimetre => writeln!(
            w,
            "#17=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.CENTI.,.METRE.));"
        )?,
        LengthUnit::Metre => writeln!(w, "#17=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT($,.METRE.));")?,
        LengthUnit::Inch | LengthUnit::Foot => {
            // The inch is defined as 25.4 millimetres and the foot as 304.8.
            let (name, _) = options.unit.conversion_based().expect("inches and feet");
            writeln!(
                w,
                "#17=(CONVERSION_BASED_UNIT('{name}',#21) LENGTH_UNIT() NAMED_UNIT(#22));"
            )?;
        }
    }
    writeln!(
        w,
        "#18=(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.));"
    )?;
    writeln!(
        w,
        "#19=(NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT());"
    )?;
    writeln!(
        w,
        "#20=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE({}),#17,",
        real(uncertainty)
    )?;
    writeln!(w, "  'distance_accuracy_value','confusion accuracy');")?;
    if let Some((_, factor)) = options.unit.conversion_based() {
        writeln!(
            w,
            "#21=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE({}),#23);",
            real(factor)
        )?;
        writeln!(w, "#22=DIMENSIONAL_EXPONENTS(1.,0.,0.,0.,0.,0.,0.);")?;
        writeln!(
            w,
            "#23=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.));"
        )?;
    }
    Ok(())
}
