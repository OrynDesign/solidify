//! The STEP writer.
//!
//! The faces of a solid (see [`crate::brep`]) are written the way CAD systems
//! write a part (AP214: product, shape representation, `MANIFOLD_SOLID_BREP` over
//! `ADVANCED_FACE`s on `PLANE`s and `CYLINDRICAL_SURFACE`s bounded by loops of
//! `EDGE_CURVE`s on `LINE`s and `CIRCLE`s), so other tools read the result as an
//! ordinary solid they can measure and edit. Coplanar triangles are merged into
//! one face, with holes where the face has them, the facets of a cylinder are one
//! cylindrical face, and every triangle that is not part of such a face is a face
//! of its own.
//!
//! Coordinates are written as the shortest decimal that identifies each `f32`
//! (see [`snap`](super::format::snap)) where a vertex is one of the mesh, and as
//! the exact corner of its planes where it was computed; directions and lengths
//! are derived from those values, so the file is consistent with itself and keeps
//! the model's dimensions.
//!
//! Entity numbers are computed from indices instead of being kept in a table:
//! the file is streamed in one pass, however large the model.

use std::io::{self, Write};

use super::format::{real, string, timestamp, write_derived, write_real};
use crate::brep::{Brep, Curve, Face, Surface};
use crate::curved::Curved;
use crate::nesting::Role;
use crate::solid::Solid;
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

/// What to say in the file besides the geometry.
#[derive(Debug, Clone)]
pub struct StepOptions {
    /// Unit the coordinates are expressed in.
    pub unit: LengthUnit,
    /// Name of the part.
    pub name: String,
    /// File name recorded in the header.
    pub file_name: String,
    /// Creation time recorded in the header, in Unix seconds; `None` for now.
    pub created: Option<u64>,
    /// Merge neighbouring triangles that lie in one plane into a single face.
    /// When false every triangle is a face of its own.
    pub merge_planes: bool,
    /// Recognise the facets of a cylinder and write them as one cylindrical
    /// face (it needs `merge_planes`).
    pub cylinders: bool,
    /// Make the faces that the numbers cannot tell apart parallel, perpendicular,
    /// coaxial and equal in radius (it needs `merge_planes`).
    pub align: bool,
}

impl Default for StepOptions {
    fn default() -> Self {
        Self {
            unit: LengthUnit::default(),
            name: "part".into(),
            file_name: "part.step".into(),
            created: None,
            merge_planes: true,
            cylinders: true,
            align: true,
        }
    }
}

/// What was written.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StepStats {
    /// Vertices.
    pub vertices: usize,
    /// Edges shared between faces.
    pub edges: usize,
    /// Faces.
    pub faces: usize,
    /// Flat faces made of several triangles.
    pub planar_faces: usize,
    /// Faces on a cylinder.
    pub cylindrical_faces: usize,
    /// Faces on a cone.
    pub conical_faces: usize,
    /// Faces on a torus.
    pub toroidal_faces: usize,
    /// Faces on a sphere.
    pub spherical_faces: usize,
    /// Faces on a free-form wall.
    pub extruded_faces: usize,
    /// Separate solids. A solid with cavities is one (a `BREP_WITH_VOIDS`).
    pub solids: usize,
    /// Cavities (voids) of those solids.
    pub voids: usize,
    /// Size of the file in bytes.
    pub bytes: u64,
    /// The largest distance between a vertex of the mesh and the result, in the
    /// unit of the coordinates.
    pub max_distance: f64,
    /// The mean of that distance over all the vertices of the mesh.
    pub mean_distance: f64,
}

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

/// Writes `solid` as a STEP file.
pub fn write_step<W: Write>(solid: &Solid, options: &StepOptions, out: W) -> io::Result<StepStats> {
    let brep = solid
        .brep(options.merge_planes, options.cylinders, options.align)
        .map_err(invalid)?;
    write_brep(&brep, options, out)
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
    let version = format!("openSTL {}", env!("CARGO_PKG_VERSION"));
    write!(
        w,
        "ISO-10303-21;\nHEADER;\n\
         FILE_DESCRIPTION(('Solid converted from a triangle mesh: planar faces and the',\n  \
         'cylinders, cones, tori, spheres and free-form walls found in it'),'2;1');\n\
         FILE_NAME({},{},\n  ('openSTL'),(''),{},{},'');\n\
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyze;
    use crate::solid::prepare;
    use crate::step::testkit::{StepFile, verify};
    use crate::testutil::{
        arc, cube, ellipse, holed_prism, model_of, polygon, prism, revolution, rounded_box,
        rounded_square, slab_with_top_edge, square_with_round_hole, turned, unit_cube, uv_sphere,
        voxels,
    };

    fn write(triangles: &[crate::testutil::Tri], options: &StepOptions) -> (String, StepStats) {
        let solid = prepare(&model_of(triangles)).expect("a valid solid");
        let mut out = Vec::new();
        let stats = write_step(&solid, options, &mut out).unwrap();
        assert_eq!(
            stats.bytes,
            out.len() as u64,
            "the byte count must match the output"
        );
        (String::from_utf8(out).expect("STEP files are ASCII"), stats)
    }

    fn fixed_time() -> StepOptions {
        StepOptions {
            created: Some(0),
            ..StepOptions::default()
        }
    }

    /// One face per triangle, as before neighbouring triangles were merged.
    fn faceted() -> StepOptions {
        StepOptions {
            merge_planes: false,
            ..fixed_time()
        }
    }

    #[test]
    fn a_faceted_cube_is_written_as_a_closed_solid() {
        let (text, stats) = write(&unit_cube(), &faceted());
        let found = verify(&StepFile::parse(&text));
        assert_eq!(
            (found.faces, found.edges, found.vertices, found.solids),
            (12, 18, 8, 1)
        );
        assert!((found.volume - 1.0).abs() < 1e-12, "{}", found.volume);
        assert_eq!(
            (stats.faces, stats.edges, stats.vertices, stats.solids),
            (12, 18, 8, 1)
        );
        // Euler's formula for a closed surface without handles.
        assert_eq!(
            found.vertices as i64 - found.edges as i64 + found.faces as i64,
            2
        );
    }

    #[test]
    fn the_header_names_the_schema_the_file_and_the_creator() {
        let options = StepOptions {
            file_name: "bracket.step".into(),
            ..fixed_time()
        };
        let (text, _) = write(&unit_cube(), &options);
        assert!(text.starts_with("ISO-10303-21;\nHEADER;\n"), "{text}");
        assert!(text.contains("FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));"));
        assert!(
            text.contains("FILE_NAME('bracket.step','1970-01-01T00:00:00',\n  ('openSTL'),(''),")
        );
        assert!(text.contains(&format!("'openSTL {}'", env!("CARGO_PKG_VERSION"))));
        assert!(text.ends_with("ENDSEC;\nEND-ISO-10303-21;\n"));
    }

    #[test]
    fn the_header_does_not_say_that_the_solid_is_made_of_planar_faces_only() {
        // The file may hold cylinders, cones, tori, spheres, free-form walls and B-spline edges.
        let (text, _) = write(&unit_cube(), &fixed_time());
        let header = text.split_once("DATA;").expect("a data section").0;
        assert!(
            header.contains("FILE_DESCRIPTION(('Solid converted from a triangle mesh"),
            "{header}"
        );
        assert!(
            header.contains("cylinders, cones, tori, spheres and free-form walls"),
            "{header}"
        );
        assert!(!header.contains("made of planar faces"), "{header}");
    }

    #[test]
    fn every_unit_is_declared_and_the_file_stays_consistent() {
        let expectations = [
            (LengthUnit::Micrometre, "SI_UNIT(.MICRO.,.METRE.)"),
            (LengthUnit::Millimetre, "SI_UNIT(.MILLI.,.METRE.)"),
            (LengthUnit::Centimetre, "SI_UNIT(.CENTI.,.METRE.)"),
            (LengthUnit::Metre, "SI_UNIT($,.METRE.)"),
            (LengthUnit::Inch, "CONVERSION_BASED_UNIT('INCH',#21)"),
            (LengthUnit::Foot, "CONVERSION_BASED_UNIT('FOOT',#21)"),
        ];
        for (unit, expected) in expectations {
            let options = StepOptions {
                unit,
                ..fixed_time()
            };
            let (text, _) = write(&unit_cube(), &options);
            assert!(text.contains(expected), "{unit}: {text}");
            verify(&StepFile::parse(&text)); // every reference still resolves
        }
        let (text, _) = write(
            &unit_cube(),
            &StepOptions {
                unit: LengthUnit::Inch,
                ..fixed_time()
            },
        );
        assert!(text.contains("LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4)"));
        assert!(text.contains("DIMENSIONAL_EXPONENTS(1.,0.,0.,0.,0.,0.,0.)"));
        let (text, _) = write(
            &unit_cube(),
            &StepOptions {
                unit: LengthUnit::Foot,
                ..fixed_time()
            },
        );
        assert!(text.contains("LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(304.8)"));
    }

    #[test]
    fn coordinates_are_the_round_numbers_of_the_design() {
        // 25.4 is not exact as an f32; the file must still say 25.4.
        let (text, _) = write(&cube([0.0; 3], 25.4, false), &fixed_time());
        assert!(
            text.contains("CARTESIAN_POINT('',(25.4,25.4,25.4))"),
            "{text}"
        );
        assert!(
            !text.contains("25.3999"),
            "binary rounding leaked into the file"
        );
        let found = verify(&StepFile::parse(&text));
        let exact = 25.4f64.powi(3);
        assert!(
            (found.volume - exact).abs() < 1e-9 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    #[test]
    fn a_faceted_sphere_keeps_its_volume_and_long_lists_wrap() {
        let triangles = uv_sphere(24, 36, 10.0);
        let expected = analyze(&model_of(&triangles).mesh).signed_volume;
        let (text, stats) = write(&triangles, &faceted());
        let found = verify(&StepFile::parse(&text));
        assert_eq!(found.faces, triangles.len());
        assert!(
            (found.volume - expected).abs() < 1e-6 * expected,
            "{} vs {expected}",
            found.volume
        );
        // The shell lists hundreds of faces: it must not sit on a single line.
        let shell = text
            .lines()
            .position(|l| l.contains("CLOSED_SHELL("))
            .unwrap();
        assert!(
            text.lines().nth(shell + 1).unwrap().starts_with("  #"),
            "list not wrapped"
        );
        assert!(
            text.lines().all(|l| l.len() < 120),
            "a line is far too long"
        );
        assert_eq!(stats.faces, triangles.len());
    }

    #[test]
    fn several_faceted_pieces_become_several_solids() {
        let mut triangles = cube([0.0; 3], 1.0, false);
        triangles.extend(cube([5.0, 0.0, 0.0], 2.0, false));
        let (text, stats) = write(&triangles, &faceted());
        let found = verify(&StepFile::parse(&text));
        assert_eq!((found.solids, found.faces, stats.solids), (2, 24, 2));
        assert!((found.volume - 9.0).abs() < 1e-12);
        assert_eq!(text.matches("MANIFOLD_SOLID_BREP(").count(), 2);
    }

    #[test]
    fn a_model_far_from_the_origin_is_still_consistent() {
        let triangles = cube([100_000.0, -250_000.0, 40_000.0], 8.0, false);
        let (text, _) = write(&triangles, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert!((found.volume - 512.0).abs() < 1e-6, "{}", found.volume);
    }

    #[test]
    fn the_output_is_identical_for_the_same_input_and_time() {
        let (first, _) = write(&uv_sphere(8, 12, 3.0), &fixed_time());
        let (second, _) = write(&uv_sphere(8, 12, 3.0), &fixed_time());
        assert_eq!(first, second);
    }

    #[test]
    fn names_are_escaped() {
        let options = StepOptions {
            name: "O'Brien part".into(),
            ..fixed_time()
        };
        let (text, _) = write(&unit_cube(), &options);
        assert!(text.contains("PRODUCT('O''Brien part','O''Brien part','',(#8));"));
        assert!(text.contains("MANIFOLD_SOLID_BREP('O''Brien part',"));
        verify(&StepFile::parse(&text));
    }

    #[test]
    fn a_model_turned_inside_out_is_written_facing_outwards() {
        let (text, _) = write(&cube([0.0; 3], 2.0, true), &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert!((found.volume - 8.0).abs() < 1e-12, "{}", found.volume);
    }

    #[test]
    fn a_cube_is_six_faces() {
        let (text, stats) = write(&unit_cube(), &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!(
            (found.faces, found.edges, found.vertices, found.solids),
            (6, 12, 8, 1)
        );
        assert_eq!((stats.faces, stats.planar_faces, stats.edges), (6, 6, 12));
        assert!((found.volume - 1.0).abs() < 1e-12, "{}", found.volume);
        assert_eq!(
            found.vertices as i64 - found.edges as i64 + found.faces as i64,
            2
        );
        assert_eq!(text.matches("EDGE_LOOP(").count(), 6);
    }

    #[test]
    fn a_plate_with_a_hole_has_a_face_with_an_inner_loop() {
        let cells: Vec<[i32; 3]> = (0..3)
            .flat_map(|x| (0..3).map(move |y| [x, y, 0]))
            .filter(|&c| c != [1, 1, 0])
            .collect();
        let triangles = voxels(&cells, 10.0);
        let (text, stats) = write(&triangles, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!((found.faces, found.holes, found.solids), (10, 2, 1));
        assert_eq!((found.vertices, found.edges), (16, 24));
        assert!((found.volume - 8000.0).abs() < 1e-9, "{}", found.volume);
        assert_eq!(text.matches("FACE_BOUND(").count(), 2);
        assert_eq!(text.matches("FACE_OUTER_BOUND(").count(), 10);
        assert_eq!(stats.faces, 10);
    }

    #[test]
    fn an_l_bracket_is_eight_faces() {
        let cells = [[0, 0, 0], [1, 0, 0], [0, 1, 0]];
        let (text, _) = write(&voxels(&cells, 10.0), &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!((found.faces, found.edges, found.vertices), (8, 18, 12));
        assert!((found.volume - 3000.0).abs() < 1e-9, "{}", found.volume);
    }

    #[test]
    fn a_sphere_merges_its_flat_quads_and_keeps_its_volume() {
        let triangles = uv_sphere(24, 36, 10.0);
        let expected = analyze(&model_of(&triangles).mesh).signed_volume;
        let (text, stats) = write(&triangles, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        // 22 bands of 36 quads, and 36 triangles at each pole
        assert_eq!(stats.planar_faces, 22 * 36);
        assert_eq!(found.faces, 22 * 36 + 2 * 36);
        assert!(
            (found.volume - expected).abs() < 1e-6 * expected,
            "{} vs {expected}",
            found.volume
        );
    }

    #[test]
    fn merging_makes_the_file_smaller() {
        let cells: Vec<[i32; 3]> = (0..10)
            .flat_map(|x| (0..10).flat_map(move |y| (0..3).map(move |z| [x, y, z])))
            .collect();
        let triangles = voxels(&cells, 1.0);
        let (_, merged) = write(&triangles, &fixed_time());
        let (_, faceted) = write(&triangles, &faceted());
        assert_eq!((merged.faces, faceted.faces), (6, 2 * (2 * 100 + 4 * 30)));
        assert!(merged.bytes * 20 < faceted.bytes, "{merged:?} {faceted:?}");
    }

    #[test]
    fn a_reference_direction_is_always_in_the_plane() {
        let normal = [0.0, 0.0, 1.0];
        // An edge that lies in the plane keeps its direction.
        assert_eq!(in_plane_direction([3.0, 0.0, 0.0], normal), [1.0, 0.0, 0.0]);
        // An edge with a little noise along the normal loses it.
        let d = in_plane_direction([0.0, 2.0, 1e-7], normal);
        assert_eq!((d[0], d[1], d[2]), (0.0, 1.0, 0.0));
        // An edge along the normal gives some direction of the plane instead of NaN.
        let d = in_plane_direction([0.0, 0.0, 1.0], normal);
        assert!(d[2].abs() < 1e-15 && (norm(d) - 1.0).abs() < 1e-12, "{d:?}");
    }

    #[test]
    fn faces_of_every_unit_stay_consistent() {
        let cells = [[0, 0, 0], [1, 0, 0], [0, 1, 0]];
        for unit in LengthUnit::ALL {
            let options = StepOptions {
                unit,
                ..fixed_time()
            };
            let (text, _) = write(&voxels(&cells, 25.4), &options);
            verify(&StepFile::parse(&text));
        }
    }

    fn planar_only() -> StepOptions {
        StepOptions {
            cylinders: false,
            ..fixed_time()
        }
    }

    #[test]
    fn a_round_pin_is_a_true_cylinder() {
        let triangles = prism(&polygon(48, 5.0, [10.0, 20.0], 0.3), 0.0, 12.0);
        let (text, stats) = write(&triangles, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!(
            (found.faces, found.cylinders, found.circles, found.solids),
            (3, 1, 2, 1)
        );
        assert_eq!(
            (stats.faces, stats.planar_faces, stats.cylindrical_faces),
            (3, 2, 1)
        );
        // The file holds the cylinder itself, not the 48-sided prism inscribed in it.
        let exact = std::f64::consts::PI * 25.0 * 12.0;
        assert!(
            (found.volume - exact).abs() < 1e-9 * exact,
            "{} vs {exact}",
            found.volume
        );
        // The radius and the centre come out as the round numbers of the design.
        assert!(text.contains("CYLINDRICAL_SURFACE('',#"), "{text}");
        assert!(text.contains(",\n  5.);"), "{text}");
        assert!(text.contains("CARTESIAN_POINT('',(10.,20.,0.))"), "{text}");
    }

    #[test]
    fn a_round_hole_takes_its_volume_out_of_the_plate() {
        let (outer, inner) = square_with_round_hole(20.0, 16, 6.0);
        let (text, stats) = write(&holed_prism(&outer, &inner, 0.0, 8.0), &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!((found.faces, found.cylinders, found.holes), (7, 1, 2));
        assert_eq!(stats.cylindrical_faces, 1);
        let exact = 40.0 * 40.0 * 8.0 - std::f64::consts::PI * 36.0 * 8.0;
        assert!(
            (found.volume - exact).abs() < 1e-9 * exact,
            "{} vs {exact}",
            found.volume
        );
        // The wall of the hole looks into it.
        assert!(text.contains(".F.);"), "{text}");
    }

    #[test]
    fn a_turned_plate_is_exact_once_aligned_and_moves_only_by_the_noise() {
        // A plate with a hole in any position, its numbers rounded to f32. Fitted face
        // by face, the axis of the hole is a hair off the normal of the plate (1e-7), so
        // the circle where it meets the plate is not quite in the plane of the plate;
        // aligned, the hole is square to the plate, and the reader that judges the file
        // by its own numbers (1e-9) has no complaint.
        let (outer, inner) = square_with_round_hole(20.0, 16, 6.0);
        let part = turned(
            &holed_prism(&outer, &inner, 0.0, 8.0),
            [0.3, -0.7, 1.1],
            [100.0, -50.0, 30.0],
        );
        let exact = 40.0 * 40.0 * 8.0 - std::f64::consts::PI * 36.0 * 8.0;
        let (text, stats) = write(&part, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!((found.faces, found.cylinders, found.holes), (7, 1, 2));
        assert!(
            (found.volume - exact).abs() < 5e-5 * exact,
            "{} vs {exact}",
            found.volume
        );
        // Within the noise of numbers that big (1e-5), and says so.
        assert!(
            stats.max_distance > 0.0 && stats.max_distance < 5e-5,
            "{}",
            stats.max_distance
        );

        let plain = StepOptions {
            align: false,
            ..fixed_time()
        };
        let (_, unaligned) = write(&part, &plain);
        assert_eq!(unaligned.cylindrical_faces, 1);
        assert!(unaligned.max_distance < 5e-5, "{}", unaligned.max_distance);
    }

    #[test]
    fn an_oval_plate_with_an_oval_hole_has_four_faces_and_free_form_walls() {
        let outer = ellipse(64, 12.0, 8.0, [0.0, 0.0], 0.0);
        let inner = ellipse(64, 5.0, 2.0, [0.0, 0.0], 0.0);
        let (text, stats) = write(&holed_prism(&outer, &inner, 0.0, 6.0), &fixed_time());
        assert_eq!(
            (stats.faces, stats.planar_faces, stats.extruded_faces),
            (4, 2, 2)
        );
        assert_eq!((stats.edges, stats.vertices), (6, 4));
        assert!(text.contains("SURFACE_OF_LINEAR_EXTRUSION('',#"), "{text}");
        assert!(text.contains("B_SPLINE_CURVE_WITH_KNOTS('',3,"), "{text}");
        // The independent reader follows the curves and the walls and finds the volume of two
        // ellipses cut through a plate 6 high: pi (12 * 8 - 5 * 2) * 6.
        let found = verify(&StepFile::parse(&text));
        assert_eq!(
            (found.faces, found.extrusions, found.splines, found.holes),
            (4, 2, 4, 2)
        );
        let exact = std::f64::consts::PI * (12.0 * 8.0 - 5.0 * 2.0) * 6.0;
        assert!(
            (found.volume - exact).abs() < 2e-4 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    #[test]
    fn a_rounded_corner_is_one_arc_of_a_cylinder() {
        let (text, stats) = write(
            &prism(&rounded_square(20.0, 5.0, 6), 0.0, 10.0),
            &fixed_time(),
        );
        let found = verify(&StepFile::parse(&text));
        assert_eq!((found.faces, found.cylinders, found.circles), (7, 1, 2));
        assert_eq!(stats.planar_faces, 6);
        let exact = (400.0 - 25.0 * (1.0 - std::f64::consts::FRAC_PI_4)) * 10.0;
        assert!(
            (found.volume - exact).abs() < 1e-9 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    #[test]
    fn a_pin_far_from_the_origin_is_still_consistent() {
        let triangles = prism(&polygon(64, 3.2, [1234.5, -987.25], 0.0), 4321.0, 4331.0);
        let (text, _) = write(&triangles, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!(found.cylinders, 1);
        let exact = std::f64::consts::PI * 3.2 * 3.2 * 10.0;
        assert!(
            (found.volume - exact).abs() < 1e-6 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    #[test]
    fn without_cylinders_a_pin_is_a_prism_of_flat_faces() {
        let triangles = prism(&polygon(48, 5.0, [0.0, 0.0], 0.0), 0.0, 12.0);
        let (text, stats) = write(&triangles, &planar_only());
        let found = verify(&StepFile::parse(&text));
        assert_eq!((found.cylinders, found.circles), (0, 0));
        assert_eq!((stats.faces, stats.cylindrical_faces), (2 + 48, 0));
        assert!(!text.contains("CYLINDRICAL_SURFACE"));
        // The prism is smaller than the cylinder it is inscribed in.
        let cylinder = std::f64::consts::PI * 25.0 * 12.0;
        assert!(found.volume < cylinder && found.volume > 0.99 * cylinder);
    }

    use std::f64::consts::{FRAC_PI_2, PI};

    #[test]
    fn a_chamfer_is_a_cone_with_the_volume_of_a_frustum() {
        let pin = revolution(
            &[
                (0.0, 0.0),
                (5.0, 0.0),
                (5.0, 11.0),
                (4.0, 12.0),
                (0.0, 12.0),
            ],
            48,
        );
        let (text, stats) = write(&pin, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!(
            (found.faces, found.cylinders, found.cones, found.circles),
            (4, 1, 1, 3)
        );
        assert_eq!((stats.cylindrical_faces, stats.conical_faces), (1, 1));
        assert!(text.contains("CONICAL_SURFACE('',#"), "{text}");
        // A cylinder of height 11 and the frustum of the chamfer on it.
        let exact = PI * 25.0 * 11.0 + PI / 3.0 * (25.0 + 20.0 + 16.0);
        assert!(
            (found.volume - exact).abs() < 1e-9 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    #[test]
    fn a_countersunk_hole_takes_its_cone_out_of_the_plate() {
        let plate = revolution(
            &[(3.0, 0.0), (10.0, 0.0), (10.0, 5.0), (4.5, 5.0), (3.0, 3.5)],
            48,
        );
        let (text, _) = write(&plate, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!(
            (found.faces, found.cylinders, found.cones, found.holes),
            (5, 2, 1, 2)
        );
        // The plate, minus the bore and the frustum of the countersink.
        let exact = PI * (100.0 * 5.0 - 9.0 * 3.5 - 1.5 / 3.0 * (9.0 + 13.5 + 20.25));
        assert!(
            (found.volume - exact).abs() < 1e-9 * exact,
            "{} vs {exact}",
            found.volume
        );
        // The wall of a countersink looks into the hole.
        assert!(text.contains(".F.);"), "{text}");
    }

    #[test]
    fn a_rounded_rim_is_a_torus_with_the_volume_of_the_round() {
        let mut profile = vec![(0.0, 0.0), (5.0, 0.0)];
        profile.extend(arc((3.5, 10.5), 1.5, 0.0, FRAC_PI_2, 24));
        profile.push((0.0, 12.0));
        let (text, stats) = write(&revolution(&profile, 48), &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!(
            (found.faces, found.cylinders, found.tori, found.circles),
            (4, 1, 1, 4)
        );
        assert_eq!(stats.toroidal_faces, 1);
        assert!(text.contains("TOROIDAL_SURFACE('',#"), "{text}");
        // The seam of the torus is an arc, the fourth circle.
        let (m, r) = (3.5, 1.5);
        let round = PI * (m * m * r + 2.0 * m * PI * r * r / 4.0 + 2.0 * r * r * r / 3.0);
        let exact = PI * 25.0 * 10.5 + round;
        assert!(
            (found.volume - exact).abs() < 1e-9 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    #[test]
    fn a_rounded_base_adds_the_fillet_to_the_boss() {
        // A boss of radius 4 on a plate of radius 10, filleted with radius 2.
        let mut profile = vec![(0.0, 0.0), (10.0, 0.0), (10.0, 4.0)];
        profile.extend(arc((6.0, 6.0), 2.0, -FRAC_PI_2, -PI, 24));
        profile.extend([(4.0, 12.0), (0.0, 12.0)]);
        let (text, _) = write(&revolution(&profile, 48), &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!((found.tori, found.cylinders), (1, 2));
        // Plate and boss, plus the fillet: the square 2 x 2 in the corner minus the
        // quarter disc of the tube, turned about the axis (Pappus: area times the way
        // its centre of area travels).
        let (square, quarter) = (4.0, PI);
        let disc_centroid = 6.0 - 4.0 * 2.0 / (3.0 * PI);
        let area = square - quarter;
        let corner_centroid = (square * 5.0 - quarter * disc_centroid) / area;
        let fillet = 2.0 * PI * corner_centroid * area;
        let exact = PI * 100.0 * 4.0 + PI * 16.0 * 8.0 + fillet;
        assert!(
            (found.volume - exact).abs() < 1e-9 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    #[test]
    fn a_dome_is_a_sphere_cap_with_the_volume_of_a_hemisphere() {
        let mut profile = vec![(0.0, 0.0), (6.0, 0.0)];
        profile.extend(arc((0.0, 14.0), 6.0, 0.0, FRAC_PI_2, 24));
        let (text, stats) = write(&revolution(&profile, 48), &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!(
            (found.faces, found.cylinders, found.spheres, found.circles),
            (3, 1, 1, 2)
        );
        assert_eq!(stats.spherical_faces, 1);
        assert!(text.contains("SPHERICAL_SURFACE('',#"), "{text}");
        let exact = PI * 36.0 * 14.0 + 2.0 / 3.0 * PI * 216.0;
        assert!(
            (found.volume - exact).abs() < 1e-9 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    #[test]
    fn a_dome_far_from_the_origin_is_still_consistent() {
        let mut profile = vec![(0.0, 0.0), (6.0, 0.0)];
        profile.extend(arc((0.0, 14.0), 6.0, 0.0, FRAC_PI_2, 24));
        let moved: Vec<_> = revolution(&profile, 48)
            .into_iter()
            .map(|t| t.map(|p| [p[0] + 1234.5, p[1] - 987.25, p[2] + 4321.0]))
            .collect();
        let (text, _) = write(&moved, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!((found.cylinders, found.spheres), (1, 1));
        let exact = PI * 36.0 * 14.0 + 2.0 / 3.0 * PI * 216.0;
        assert!(
            (found.volume - exact).abs() < 1e-5 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    /// The area of a slab `w` x `d` with corners of radius `c`, cut in by `t` all round.
    fn slab_area(w: f64, d: f64, c: f64, t: f64) -> f64 {
        (w - 2.0 * t) * (d - 2.0 * t) - (4.0 - PI) * (c - t).powi(2)
    }

    /// Simpson's rule, for the volume of the rounded or chamfered part of a slab.
    fn integral(a: f64, b: f64, f: impl Fn(f64) -> f64) -> f64 {
        let n = 2000;
        let h = (b - a) / n as f64;
        let mut sum = f(a) + f(b);
        for k in 1..n {
            sum += f(a + k as f64 * h) * if k % 2 == 1 { 4.0 } else { 2.0 };
        }
        sum * h / 3.0
    }

    #[test]
    fn a_rounded_top_edge_is_a_torus_at_each_corner_and_keeps_the_volume() {
        let slab = slab_with_top_edge((40.0, 30.0, 10.0), 6.0, 2.0, true, (12, 12));
        let (text, stats) = write(&slab, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!(
            (found.faces, found.cylinders, found.tori, found.solids),
            (18, 8, 4, 1)
        );
        assert_eq!((stats.cylindrical_faces, stats.toroidal_faces), (8, 4));
        // The part under the rounded edge: a cross-section that shrinks as the circle
        // of the profile rises, from height H - r to H.
        let (w, d, c, h, r) = (40.0, 30.0, 6.0, 10.0, 2.0);
        let round = integral(0.0, FRAC_PI_2, |phi| {
            slab_area(w, d, c, r * (1.0 - phi.cos())) * r * phi.cos()
        });
        let exact = slab_area(w, d, c, 0.0) * (h - r) + round;
        assert!(
            (found.volume - exact).abs() < 1e-9 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    #[test]
    fn a_chamfered_top_edge_is_a_cone_at_each_corner_and_keeps_the_volume() {
        let slab = slab_with_top_edge((40.0, 30.0, 10.0), 6.0, 1.5, false, (12, 12));
        let (text, _) = write(&slab, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        // six flat faces and the four chamfers along the sides
        assert_eq!((found.faces, found.cylinders, found.cones), (18, 4, 4));
        let (w, d, c, h, e) = (40.0, 30.0, 6.0, 10.0, 1.5);
        let exact = slab_area(w, d, c, 0.0) * (h - e) + integral(0.0, e, |t| slab_area(w, d, c, t));
        assert!(
            (found.volume - exact).abs() < 1e-9 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    #[test]
    fn a_box_with_every_edge_rounded_is_cylinders_and_spheres_with_the_volume_of_the_sum() {
        let block = rounded_box((40.0, 30.0, 20.0), 4.0, 12);
        let (text, stats) = write(&block, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!(
            (found.faces, found.cylinders, found.spheres, found.solids),
            (26, 12, 8, 1)
        );
        assert_eq!((stats.cylindrical_faces, stats.spherical_faces), (12, 8));
        // the inner box 32 x 22 x 12, its faces pushed out by r, its edges rounded
        // off by quarter cylinders, its corners by eighth spheres
        let (a, b, c, r) = (32.0, 22.0, 12.0, 4.0);
        let exact = a * b * c
            + 2.0 * (a * b + b * c + c * a) * r
            + (a + b + c) * PI * r * r
            + 4.0 / 3.0 * PI * r * r * r;
        assert!(
            (found.volume - exact).abs() < 1e-6 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    #[test]
    fn a_chamfer_along_an_arc_is_a_cone_with_curved_miters_and_the_volume_of_the_part() {
        use crate::testutil::sector;
        let (r, a, h, c) = (10.0, 2.0 * PI / 3.0, 6.0, 0.5);
        let (text, stats) = write(&sector((r, a, h), c, (24, 17), false), &fixed_time());
        let found = verify(&StepFile::parse(&text));
        // the floor, the top, two straight sides with their chamfers, the wall along the arc
        // and its chamfer
        assert_eq!(
            (found.faces, found.cylinders, found.cones, found.solids),
            (8, 1, 1, 1)
        );
        assert_eq!((stats.cylindrical_faces, stats.conical_faces), (1, 1));
        // The solid: the sector times its height, less the chamfer. The section of the part
        // under it shrinks as A(t) = A - P t + K t^2, K from the corners (the tangent of half
        // the angle each turns by: 45 degrees at the two ends of the arc, 60 at the apex)
        // and the arc (half its angle).
        let area = a * r * r / 2.0;
        let perimeter = 2.0 * r + a * r;
        let k = 2.0 + (30.0f64).to_radians().tan() + a / 2.0;
        let exact = area * h - perimeter * c * c / 2.0 + k * c.powi(3) / 3.0;
        // The reader of the tests integrates a cone from its two arcs, which is exact when
        // the ends of the cone are lines along its profile; here they are miters, and
        // the arcs span different angles, so it is off by two parts in a thousand
        // (OpenCASCADE, which has the faces as they are, gives 623.3343 against 623.3516).
        // What it does check is that every edge lies on its surfaces to within the uncertainty
        // the file declares (the miters are B-splines through points of the conic, so that is
        // the noise of the numbers and not the sag of a chord), and that the loops close.
        assert!(stats.max_distance < 1e-3, "{}", stats.max_distance);
        assert_eq!(
            found.splines, 2,
            "one miter at each end of the cone, shared with the chamfer plane"
        );
        assert!(
            (found.volume - exact).abs() < 5e-3 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    #[test]
    fn a_wall_of_zigzag_triangles_is_a_cylinder_with_the_volume_of_a_sector() {
        use crate::testutil::sector;
        let (r, a, h) = (10.0, 2.0 * PI / 3.0, 6.0);
        let (text, _) = write(&sector((r, a, h), 0.0, (24, 0), true), &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!((found.faces, found.cylinders, found.solids), (5, 1, 1));
        let exact = a * r * r / 2.0 * h;
        // the corners of the sector are rounded to f32 in the mesh
        assert!(
            (found.volume - exact).abs() < 1e-7 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    /// The volume of the part of a hole of radius `hole` along x that lies inside a pin of radius
    /// `radius` along z, through both walls: the chord of the hole at each height `y` across it
    /// is `2 sqrt(hole^2 - y^2)` and the length of the pin along x there is `2 sqrt(radius^2 - y^2)`.
    fn cross_hole_volume(radius: f64, hole: f64) -> f64 {
        integral(-hole, hole, |y| {
            4.0 * (radius * radius - y * y).sqrt() * (hole * hole - y * y).sqrt()
        })
    }

    #[test]
    fn a_hole_across_a_pin_is_two_cylinders_that_meet_along_saddle_curves() {
        use crate::testutil::pin_with_cross_hole;
        let (r, h, hole, at) = (6.0, 30.0, 2.5, 15.0);
        let (text, stats) = write(
            &pin_with_cross_hole(r, h, hole, at, 48, 64, true),
            &fixed_time(),
        );
        let found = verify(&StepFile::parse(&text));
        // the two caps, the pin and the wall of the hole: nothing is left as triangles
        assert_eq!(
            (found.faces, found.cylinders, found.solids, found.holes),
            (4, 2, 1, 2)
        );
        assert_eq!((stats.planar_faces, stats.cylindrical_faces), (2, 2));
        // the two rims are one B-spline each, shared by the pin and the wall of the hole
        assert_eq!(found.splines, 2);
        let exact = PI * r * r * h - cross_hole_volume(r, hole);
        assert!(
            (found.volume - exact).abs() < 1e-6 * exact,
            "{} vs {exact}",
            found.volume
        );
        assert!(stats.max_distance < 1e-4, "{}", stats.max_distance);
    }

    #[test]
    fn the_end_of_a_pin_cut_at_an_angle_is_an_ellipse() {
        use crate::testutil::slanted_pin;
        let (r, top, slope) = (5.0, 12.0, 0.5);
        let (text, stats) = write(&slanted_pin(r, top, slope, 48), &fixed_time());
        let found = verify(&StepFile::parse(&text));
        // the foot, the cut and the wall: the wall is one cylinder with a circle at one end and
        // the ellipse at the other
        assert_eq!((found.faces, found.cylinders, found.solids), (3, 1, 1));
        assert_eq!((found.splines, found.circles), (1, 1));
        // The reader follows the ellipse as a polygon of 400 points, which is the flat cap
        // 4e-5 short of its area, and the wall by what it is.
        let exact = PI * r * r * top;
        assert!(
            (found.volume - exact).abs() < 3e-5 * exact,
            "{} vs {exact}",
            found.volume
        );
        assert!(stats.max_distance < 1e-4, "{}", stats.max_distance);
    }

    #[test]
    fn a_hole_whose_wall_is_flat_quads_is_found_as_a_strip() {
        use crate::testutil::pin_with_cross_hole;
        // Both rims have their points at the same angles: the wall is a ring of flat quads along
        // the hole, which the search for strips of facets finds, with the pin round it.
        let (r, h, hole, at) = (6.0, 30.0, 2.5, 15.0);
        let (text, _) = write(
            &pin_with_cross_hole(r, h, hole, at, 48, 64, false),
            &fixed_time(),
        );
        let found = verify(&StepFile::parse(&text));
        assert_eq!(
            (found.faces, found.cylinders, found.splines, found.holes),
            (4, 2, 2, 2)
        );
        let exact = PI * r * r * h - cross_hole_volume(r, hole);
        assert!(
            (found.volume - exact).abs() < 1e-6 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    #[test]
    fn a_hole_across_the_seam_of_a_pin_moves_the_seam() {
        use crate::testutil::pin_with_cross_hole;
        // The openings are turned a quarter of a turn about the axis, so that one of them is
        // where every circle of a cylinder along z starts: the seam would run through it.
        let pin = pin_with_cross_hole(6.0, 30.0, 2.5, 15.0, 96, 64, true);
        let turned_pin = turned(&pin, [0.0, 0.0, PI / 2.0], [0.0; 3]);
        let (text, _) = write(&turned_pin, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!(
            (found.faces, found.cylinders, found.splines, found.holes),
            (4, 2, 2, 2)
        );
        let exact = PI * 36.0 * 30.0 - cross_hole_volume(6.0, 2.5);
        assert!(
            (found.volume - exact).abs() < 1e-6 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    #[test]
    fn a_pin_with_a_hole_across_it_in_any_position_is_the_same_two_cylinders() {
        use crate::testutil::pin_with_cross_hole;
        let pin = pin_with_cross_hole(6.0, 30.0, 2.5, 15.0, 96, 64, true);
        let (text, stats) = write(
            &turned(&pin, [0.3, -0.5, 0.9], [4.0, -3.0, 2.0]),
            &fixed_time(),
        );
        let found = verify(&StepFile::parse(&text));
        assert_eq!(
            (found.faces, found.cylinders, found.splines, found.holes),
            (4, 2, 2, 2)
        );
        let exact = PI * 36.0 * 30.0 - cross_hole_volume(6.0, 2.5);
        // the numbers are rounded to f32 far from the origin
        assert!(
            (found.volume - exact).abs() < 1e-5 * exact,
            "{} vs {exact}",
            found.volume
        );
        assert!(stats.max_distance < 1e-4, "{}", stats.max_distance);
    }

    #[test]
    fn a_hole_in_a_part_far_from_the_origin_is_still_found() {
        use crate::testutil::pin_with_cross_hole;
        // At 1,500 the tolerance of the mesh is 7e-4, and where the rim of a small hole in a big
        // pin crosses the axis of the hole (it is nearly flat there) a few chords of it lie
        // level: not a ring, since the rim goes on in both directions.
        let (r, h, hole, at) = (15.0, 40.0, 2.5, 20.0);
        let pin = pin_with_cross_hole(r, h, hole, at, 192, 64, true);
        let (text, stats) = write(
            &turned(&pin, [0.0; 3], [1500.0, -1200.0, 900.0]),
            &fixed_time(),
        );
        let found = verify(&StepFile::parse(&text));
        assert_eq!(
            (found.faces, found.cylinders, found.splines, found.holes),
            (4, 2, 2, 2)
        );
        let exact = PI * r * r * h - cross_hole_volume(r, hole);
        assert!(
            (found.volume - exact).abs() < 1e-5 * exact,
            "{} vs {exact}",
            found.volume
        );
        assert!(stats.max_distance < 1e-2, "{}", stats.max_distance);
    }

    #[test]
    fn a_hole_with_flat_sides_across_a_pin_is_not_a_cylinder() {
        use crate::testutil::pin_with_cross_hole;
        // Eight points go round each rim: the walls of an octagonal hole have all their corners
        // on a circle, but they are flat and each takes up 45 degrees of it.
        let (text, stats) = write(
            &pin_with_cross_hole(6.0, 30.0, 2.5, 15.0, 96, 8, true),
            &fixed_time(),
        );
        let found = verify(&StepFile::parse(&text));
        assert_eq!(found.cylinders, 0);
        assert_eq!(stats.cylindrical_faces, 0);
        assert_eq!(found.splines, 0);
        assert!(found.faces > 100, "everything stays flat: {}", found.faces);
    }

    /// The area a closed curve (a function of the angle in a turn) encloses, from its points.
    fn area_of(curve: &dyn Fn(f64) -> [f64; 2]) -> f64 {
        let n = 200_000;
        let point = |k: usize| curve(std::f64::consts::TAU * (k % n) as f64 / n as f64);
        (0..n)
            .map(|k| {
                let (p, q) = (point(k), point(k + 1));
                (p[0] * q[1] - p[1] * q[0]) / 2.0
            })
            .sum()
    }

    /// A squircle of half-axes `a` and `b`: `|x/a|^4 + |y/b|^4 = 1`, as a function of the angle.
    fn squircle(a: f64, b: f64) -> impl Fn(f64) -> [f64; 2] {
        move |t: f64| {
            let (c, s) = (t.cos(), t.sin());
            [
                a * c.signum() * c.abs().sqrt(),
                b * s.signum() * s.abs().sqrt(),
            ]
        }
    }

    #[test]
    fn a_wall_meshed_with_staggered_nodes_is_a_free_form_wall_whatever_the_triangles_lean() {
        use crate::testutil::staggered_ring;
        let outer = squircle(14.0, 10.0);
        let hole = squircle(6.0, 4.0);
        let heights = [0.0, 1.3, 2.9, 4.4, 6.0];
        let triangles = staggered_ring(&outer, Some(&hole), 56, &heights);
        let (text, stats) = write(&triangles, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        // the two caps and the two walls, each one B-spline face with one curve at either end:
        // nothing is left as triangles
        assert_eq!(
            (found.faces, found.extrusions, found.solids, found.holes),
            (4, 2, 1, 2)
        );
        assert_eq!((stats.planar_faces, stats.extruded_faces), (2, 2));
        assert_eq!(found.splines, 2 + 2);
        // The file declares nothing for the curves: the edges are the profiles of the walls.
        assert!(stats.max_distance < 1e-5, "{}", stats.max_distance);
        let exact = (area_of(&outer) - area_of(&hole)) * 6.0;
        // the reader follows the curves as polygons of 400 points; the mesh's corners are f32
        assert!(
            (found.volume - exact).abs() < 2e-4 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    #[test]
    fn a_curved_end_between_flat_sides_is_a_free_form_wall_and_the_sides_stay_flat() {
        use crate::testutil::{Tab, staggered_tab};
        for length in [20.0, 14.0] {
            let (half, reach, height) = (6.0, 8.0, 6.0);
            let triangles = staggered_tab(&Tab {
                length,
                half,
                reach,
                height,
                steps: 40,
                rows: 4,
                double: false,
                middle: 0,
            });
            // the rectangle and a half of a squircle of half-axes `reach` and `half`
            let exact = (length * 2.0 * half + area_of(&squircle(reach, half)) / 2.0) * height;
            for (triangles, label) in [
                (triangles.clone(), "along the axes"),
                (
                    turned(&triangles, [0.3, -0.5, 0.9], [4.0, -3.0, 2.0]),
                    "turned",
                ),
            ] {
                let (text, stats) = write(&triangles, &fixed_time());
                let found = verify(&StepFile::parse(&text));
                // the two caps, the three flat sides, the curved end
                assert_eq!(
                    (found.faces, found.extrusions, found.solids),
                    (6, 1, 1),
                    "{length} {label}"
                );
                assert_eq!((stats.planar_faces, stats.extruded_faces), (5, 1));
                // The end is an open curve: the edges where it meets the cap are B-splines, and
                // the two lines along the axis where it meets the sides are lines.
                assert_eq!(found.splines, 2);
                assert!(
                    (found.volume - exact).abs() < 2e-4 * exact,
                    "{length} {label}: {} vs {exact}",
                    found.volume
                );
                assert!(stats.max_distance < 1e-4, "{}", stats.max_distance);
            }
        }
    }

    #[test]
    fn a_straight_side_with_nodes_along_it_stays_flat_beside_a_free_form_end() {
        use crate::testutil::{Tab, staggered_tab};
        // The sides have a corner every little while, as many as the end has (which is how some
        // exporters leave a straight edge), and the end bends away from them without a turn:
        // three corners on a line are a straight wall, not a piece of the curve.
        let triangles = staggered_tab(&Tab {
            length: 14.0,
            half: 6.0,
            reach: 8.0,
            height: 6.0,
            steps: 40,
            rows: 4,
            double: false,
            middle: 20,
        });
        let (text, stats) = write(&triangles, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!((found.faces, found.extrusions, found.solids), (6, 1, 1));
        assert_eq!((stats.planar_faces, stats.extruded_faces), (5, 1));
        assert_eq!(found.splines, 2);
    }

    #[test]
    fn two_free_form_ends_joined_by_flat_sides_are_two_walls_and_the_sides_stay_flat() {
        use crate::testutil::{Tab, staggered_tab};
        // Two ends that are curves, tangent to the sides at both ends of each: the outline goes
        // on through the corners of the sides with no turn, and the sides are as long as the
        // ends, with an edge each on the caps that is many times longer than those of the ends.
        let (length, half, reach, height) = (14.0, 2.0, 8.0, 6.0);
        let triangles = staggered_tab(&Tab {
            length,
            half,
            reach,
            height,
            steps: 40,
            rows: 5,
            double: true,
            middle: 0,
        });
        let (text, stats) = write(&triangles, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        // two caps, two flat sides, two ends with a spline at the foot and one at the top
        assert_eq!((found.faces, found.extrusions, found.solids), (6, 2, 1));
        assert_eq!((stats.planar_faces, stats.extruded_faces), (4, 2));
        assert_eq!(found.splines, 4);
        // the rectangle and the two ends: each a half of a squircle of half-axes `reach` and
        // `half`, whose area is that of a quarter times two
        let exact = (length * 2.0 * half + area_of(&squircle(reach, half))) * height;
        assert!(
            (found.volume - exact).abs() < 2e-4 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    /// The area of the superellipse `|x/a|^p + |y/b|^p = 1`, summed over a fine polygon of it.
    fn superellipse_area(a: f64, b: f64, power: f64) -> f64 {
        let n = 200_000;
        let at = |k: usize| {
            let t = 2.0 * PI * k as f64 / n as f64;
            let (c, s) = (t.cos(), t.sin());
            (
                a * c.signum() * c.abs().powf(2.0 / power),
                b * s.signum() * s.abs().powf(2.0 / power),
            )
        };
        (0..n)
            .map(|k| {
                let (p, q) = (at(k), at((k + 1) % n));
                (p.0 * q.1 - q.0 * p.1) / 2.0
            })
            .sum()
    }

    #[test]
    fn a_wall_meshed_with_nodes_at_different_heights_is_one_free_form_wall() {
        use crate::testutil::staggered_plate;
        // An oval whose wall has five rows of nodes, each at angles of its own: no triangle is
        // at right angles to the plate and none has a neighbour with a parallel edge.
        let (a, b, h) = (12.0, 8.0, 6.0);
        let outline = |t: f64| [a * t.cos(), b * t.sin()];
        let plate = staggered_plate(&outline, &[0.0, 1.1, 2.3, 3.9, 4.7, h], 72);
        let (text, stats) = write(&plate, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        // the two flat faces and the wall, with its two edges (one B-spline each)
        assert_eq!(
            (found.faces, found.extrusions, found.splines, found.solids),
            (3, 1, 2, 1)
        );
        assert_eq!(stats.extruded_faces, 1);
        let exact = PI * a * b * h;
        // the curves are thinned within a quarter of the tolerance of the mesh's nodes
        assert!(
            (found.volume - exact).abs() < 5e-5 * exact,
            "{} vs {exact}",
            found.volume
        );
        assert!(stats.max_distance < 1e-4, "{}", stats.max_distance);
    }

    #[test]
    fn a_squircle_that_bends_unevenly_is_a_free_form_wall_in_any_position() {
        use crate::testutil::staggered_plate;
        // The outline is flat along the sides and bends hard at the corners: the nodes are far
        // apart where it is flat and the neighbours of a corner do not tell where it is.
        let (a, b, h, power) = (14.0, 10.0, 6.0, 4.0);
        let outline = |t: f64| {
            let (c, s) = (t.cos(), t.sin());
            [
                a * c.signum() * c.abs().powf(2.0 / power),
                b * s.signum() * s.abs().powf(2.0 / power),
            ]
        };
        let plate = staggered_plate(&outline, &[0.0, 0.9, 2.2, 3.1, 4.4, h], 56);
        let exact = superellipse_area(a, b, power) * h;
        for (plate, label) in [
            (plate.clone(), "along the axes"),
            (turned(&plate, [0.3, -0.5, 0.9], [4.0, -3.0, 2.0]), "turned"),
        ] {
            let (text, _) = write(&plate, &fixed_time());
            let found = verify(&StepFile::parse(&text));
            assert_eq!(
                (found.faces, found.extrusions, found.splines),
                (3, 1, 2),
                "{label}"
            );
            // the spline through the nodes of the mesh against the true outline
            assert!(
                (found.volume - exact).abs() < 2e-5 * exact,
                "{label}: {} vs {exact}",
                found.volume
            );
        }
    }

    #[test]
    fn a_part_with_a_flat_side_and_a_free_form_one_is_a_plane_and_a_wall() {
        use crate::testutil::staggered_d_plate;
        // Half an oval and the straight side between its ends, the wall of which stays a plane
        // although it has nodes at every height of the rows of the curved one.
        let (a, b, h) = (12.0, 7.0, 6.0);
        let plate = staggered_d_plate(a, b, &[0.0, 1.3, 2.9, 4.1, h], 40);
        let (text, _) = write(&plate, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        // the two flat faces, the straight wall and the free-form one: its two curves are splines
        assert_eq!((found.faces, found.extrusions, found.splines), (4, 1, 2));
        let exact = PI * a * b / 2.0 * h;
        assert!(
            (found.volume - exact).abs() < 1e-5 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    #[test]
    fn a_wall_of_a_polygon_with_turns_of_thirty_degrees_is_not_a_free_form_wall() {
        use crate::testutil::staggered_plate;
        // A dodecagon is a prism: the corners are on a circle and each facet turns by 30 degrees
        // from the next, more than a curve that is cut in short edges does.
        let sides = 12.0;
        let outline = |t: f64| {
            let k = (t / (2.0 * PI) * sides).floor();
            let (u, v) = ((k * 2.0 * PI / sides), ((k + 1.0) * 2.0 * PI / sides));
            let f = t / (2.0 * PI / sides) - k;
            [
                8.0 * ((1.0 - f) * u.cos() + f * v.cos()),
                5.0 * ((1.0 - f) * u.sin() + f * v.sin()),
            ]
        };
        let plate = staggered_plate(&outline, &[0.0, 1.5, 3.0, 4.5, 6.0], 48);
        let (text, _) = write(&plate, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!(found.extrusions, 0);
    }

    #[test]
    fn a_facet_with_a_sliver_of_the_dome_in_its_region_does_not_break_the_cylinder() {
        use crate::testutil::pin_with_staggered_dome;
        // Every seventh facet has the first triangle of the dome above it flat with it, so
        // that the two are one region whose corner is a sag away from the cylinder.
        for every in [7usize, 5] {
            let triangles = pin_with_staggered_dome(96, 5.0, 20.0, 12, &|k| k % every == 3);
            let (text, stats) = write(&triangles, &fixed_time());
            let found = verify(&StepFile::parse(&text));
            // the bottom, the pin and the dome
            assert_eq!(found.faces, 3, "every {every}");
            assert_eq!(
                (
                    stats.planar_faces,
                    stats.cylindrical_faces,
                    stats.spherical_faces
                ),
                (1, 1, 1),
                "every {every}"
            );
        }
    }

    #[test]
    fn a_sliver_beside_the_end_of_a_fillet_that_is_flat_with_its_facet_is_left_out_of_it() {
        use crate::testutil::rounded_box;
        // A box with every edge rounded, 26 faces, a thousand away from the origin (the
        // tolerance of a model grows with its coordinates). Across the ring where one fillet
        // ends against the sphere of a corner the triangle of the sphere is cut in three round
        // a new corner on the sphere, in the plane of the facet of the fillet a hair from the
        // end of the ring: the triangle that has the edge of the ring is flat with the facet, to
        // the noise of the numbers, and the corner is on the cylinder to within the tolerance.
        // It is in the region of the facet, and the edge of it that goes from the ring is
        // neither along the axis nor round it.
        let (radius, steps, far) = (4.0f32, 12, 1000.0f32);
        let mut triangles = rounded_box((40.0, 30.0, 20.0), f64::from(radius), steps);
        for t in &mut triangles {
            for p in t.iter_mut() {
                *p = p.map(|x| x + far);
            }
        }
        let centre = [16.0 + far, 11.0 + far, 6.0 + far];
        // the first edge of the ring at x = 16 on the side of the corner at (+, +, +)
        let on_ring = |p: [f32; 3]| {
            p[0] == centre[0]
                && p[1] > centre[1]
                && p[2] > centre[2]
                && ((p[1] - centre[1]).hypot(p[2] - centre[2]) - radius).abs() < 1e-3
        };
        let (index, a, b) = triangles
            .iter()
            .enumerate()
            .find_map(|(i, t)| {
                let ring: Vec<usize> = (0..3).filter(|&k| on_ring(t[k])).collect();
                let beyond = t.iter().any(|p| p[0] > centre[0] + 1e-2);
                (ring.len() == 2 && beyond && t.iter().all(|p| p[0] >= centre[0]))
                    .then(|| (i, t[ring[0]], t[ring[1]]))
            })
            .expect("a triangle of the corner on a ring");
        // the new corner: where the plane of the facet (the line of the ring, `edge`, and the
        // axis) meets the sphere, a little way `u` along the ring from `a` towards `b`: inside
        // the triangle
        let u = 0.01f32;
        let edge: [f32; 3] = std::array::from_fn(|i| b[i] - a[i]);
        let length = edge.iter().map(|x| x * x).sum::<f32>().sqrt();
        let edge: [f32; 3] = edge.map(|x| x / length);
        let from_centre: [f32; 3] = std::array::from_fn(|i| a[i] - centre[i]);
        let k: f32 = (0..3).map(|i| from_centre[i] * edge[i]).sum();
        let w = (-2.0 * u * k - u * u).sqrt();
        let c: [f32; 3] =
            std::array::from_fn(|i| a[i] + u * edge[i] + if i == 0 { w } else { 0.0 });
        // the triangle is cut in three round the new corner, each the way the triangle was
        let [p, q, r] = triangles.swap_remove(index);
        triangles.extend([[p, q, c], [q, r, c], [r, p, c]]);
        let (text, stats) = write(&triangles, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!(found.faces, 26);
        assert_eq!(
            (
                stats.planar_faces,
                stats.cylindrical_faces,
                stats.spherical_faces
            ),
            (6, 12, 8)
        );
    }

    #[test]
    fn an_oval_plate_and_the_hole_in_it_are_two_free_form_walls_not_pieces_of_cylinders() {
        use crate::testutil::{ellipse, holed_prism};
        // An ellipse meshed in flat quads has a few places, where its curvature is stationary,
        // that a cylinder fits to the noise of the numbers once the mesh is fine: they are not
        // faces of the part, which has one wall all round the outline and one all round the hole.
        for (nodes, outer, inner) in [
            (200, (12.0, 8.0), (5.0, 2.0)),
            (160, (30.0, 10.0), (12.0, 3.0)),
        ] {
            let outer = ellipse(nodes, outer.0, outer.1, [0.0, 0.0], 0.0);
            let inner = ellipse(nodes, inner.0, inner.1, [0.0, 0.0], 0.0);
            let (text, stats) = write(&holed_prism(&outer, &inner, 0.0, 6.0), &fixed_time());
            let found = verify(&StepFile::parse(&text));
            assert_eq!(
                (found.faces, found.extrusions, found.solids),
                (4, 2, 1),
                "{nodes}"
            );
            assert_eq!(
                (stats.planar_faces, stats.cylindrical_faces),
                (2, 0),
                "{nodes}"
            );
        }
    }

    #[test]
    fn a_wall_cut_in_triangles_that_lean_and_run_across_the_curve_is_still_one_wall() {
        use crate::testutil::{STAGGER, ragged_plate};
        let outline = |t: f64| [14.0 * t.cos(), 7.0 * t.sin()];
        let h = 6.0;
        let exact = superellipse_area(14.0, 7.0, 2.0) * h;
        // rows that are many and close, with nodes that are not at the same angles (so that the
        // corners of the wall are a thousand and more at no regular spacing), at heights of their
        // own (the normals of the triangles are up to twelve degrees off the level), and rows that are dense and
        // sparse by turns (a triangle between them runs across a twelfth of the curve)
        for (what, rows, jitter) in [
            (
                "leaning",
                (0..=12)
                    .map(|j| (h * j as f64 / 12.0, 101 + 3 * j))
                    .collect::<Vec<_>>(),
                0.45,
            ),
            (
                "long",
                vec![(0.0, 120), (1.5, 24), (3.0, 120), (4.5, 24), (h, 120)],
                0.0,
            ),
        ] {
            let plate = ragged_plate(&outline, &rows, jitter, &STAGGER);
            let (text, stats) = write(&plate, &fixed_time());
            let found = verify(&StepFile::parse(&text));
            assert_eq!(
                (found.faces, found.extrusions, found.solids),
                (3, 1, 1),
                "{what}"
            );
            assert_eq!((stats.planar_faces, stats.extruded_faces), (2, 1), "{what}");
            assert!(
                (found.volume - exact).abs() < 3e-3 * exact,
                "{what}: {} vs {exact}",
                found.volume
            );
        }
    }

    #[test]
    fn a_wall_of_facets_four_times_as_long_as_the_edges_of_its_outline_is_still_one_wall() {
        use crate::testutil::ragged_plate;
        // The flat faces have every node of the outline and the wall every fourth one: its
        // facets are coplanar pairs (regions) with a chord four times that of the edges of the
        // outline, which is bent by sixteen times as much, but by a few degrees only.
        let outline = |t: f64| [14.0 * t.cos(), 7.0 * t.sin()];
        let rows = [(0.0, 160), (1.5, 40), (3.0, 40), (4.5, 40), (6.0, 160)];
        let (text, stats) = write(&ragged_plate(&outline, &rows, 0.0, &[0.0]), &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!((found.faces, found.extrusions), (3, 1));
        assert_eq!((stats.planar_faces, stats.extruded_faces), (2, 1));
    }
}
