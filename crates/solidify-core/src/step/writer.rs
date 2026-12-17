// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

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
//! The file is streamed in one pass, however large the model, through a
//! [`Sink`](super::sink::Sink): it numbers the entities as they are written (children before
//! parents, so every reference points back, except in the product part) and writes the geometry that
//! repeats once. The order of the file is: the header, the product part (`#1` to `#20`, with the
//! representation `#10` left for the end, since it names the solids), the vertices, the edges, the
//! faces, the shells and solids and `#10`. `edges.rs`, `faces.rs` and `shells.rs` write each of
//! them; how to add an entity is in section 6 of `doc/design/step-size-design.md`.

use std::io::{self, Write};

use super::edges::write_edge;
use super::faces::Faces;
use super::format::{DERIVED_DECIMALS, real, string, timestamp};
use super::shells::{write_representation, write_solids};
use super::sink::{Digits, Id, Sink, invalid};
use crate::brep::{Brep, Curve, off_circle};
use crate::solid::Solid;
use crate::unit::LengthUnit;
use crate::validate::{norm, sub};

/// Smallest uncertainty written into the file, in the file's length unit. It is the one quantity here that is
/// absolute on purpose: 1e-7 is the confusion distance of the CAD kernels that read the file (OpenCASCADE's
/// `Precision::Confusion`), a property of the reader and not of the part, and below it a reader merges points
/// whatever the file says. A part whose corners are exact (the declared uncertainty is four times their distance
/// from the surfaces, zero) is the only one that gets it.
pub(crate) const MIN_UNCERTAINTY: f64 = 1e-7;
/// The uncertainty is this many times the largest distance of a vertex from what it should lie on:
/// the surfaces of its faces ([`Brep::deviation`]) and the curves of its edges ([`edge_mismatch`]).
pub(crate) const UNCERTAINTY_MARGIN: f64 = 4.0;
/// A computed position is rounded by at most this share of the uncertainty the file declares.
const POSITION_ROUNDING: f64 = 1e-3;
/// Entities of the fixed part of the file that do not depend on the unit.
const FIXED_ENTITIES: u64 = 20;
/// Extra entities that define the inch or the foot in terms of the millimetre.
const CONVERSION_UNIT_ENTITIES: u64 = 3;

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
    /// Let a curved face end against what no exact edge is known for (a flat face that cuts
    /// it, loose triangles) along straight chords, the way the miters of two chamfers are
    /// written; the file declares how far the chords are from the surfaces. Off, such a face
    /// goes back to its triangles (for diagnosis; it needs `cylinders`).
    pub chords: bool,
    /// Look for cylinders, cones, spheres and tori that no circle leads to (the fillet round a tilted
    /// hole, a chamfer cut by another surface) by fitting them to the loose triangles; their faces end
    /// along chords, so it needs `chords`. Off by default: see `doc/design/rounds-design.md`.
    pub fit: bool,
    /// Variants of the entities that make the file smaller (on by default: the maintainer opened
    /// such files in Fusion on 2026-11-17).
    pub compact: Compact,
}

/// Ways of writing the same solid in fewer bytes that change the entities a CAD system reads,
/// not what they say: **on by default** since the maintainer opened files written with them in
/// Fusion (one solid, the right volume, chamfer and fillet work); [`Compact::OFF`] writes the
/// usual entities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Compact {
    /// A straight edge is a `POLYLINE` through its two end points instead of a `LINE` with a
    /// `VECTOR` and a `DIRECTION` of its own (about 18% of the bytes of the models of
    /// the reference set). OpenCASCADE reads such an edge as a B-spline of degree 1.
    pub polyline_edges: bool,
    /// The placement of a plane has no reference direction (`$`: the standard makes it optional
    /// and the reader chooses one, which a plane does not care about). It saves a `DIRECTION` per
    /// face of several triangles and, with `polyline_edges`, one per triangle (a triangle borrows
    /// the direction of its first edge, which a polyline does not have: without this switch the
    /// polylines save little).
    pub omit_plane_reference: bool,
}

impl Compact {
    /// The usual entities: a `LINE` for every straight edge, a reference direction for every plane.
    pub const OFF: Compact = Compact {
        polyline_edges: false,
        omit_plane_reference: false,
    };
}

impl Default for Compact {
    fn default() -> Self {
        Compact {
            polyline_edges: true,
            omit_plane_reference: true,
        }
    }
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
            chords: true,
            fit: crate::fit::BY_DEFAULT,
            compact: Compact::default(),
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
    /// Faces on a B-spline surface.
    pub nurbs_faces: usize,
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

/// The uncertainty that the digits of a file with chords are chosen for at most, as a fraction of the diagonal of
/// the part: a thin triangle rounded too coarsely is no longer a valid face (three of a part with thin fillets, 3.3 mm long
/// and 0.04 wide, are not), and what is thin is thin in proportion to the part. 3e-6 gives seven decimals to the
/// parts of 29 to 290 mm (every reference model with chords), eight to a smaller one and six to a larger one.
const CHORD_POSITION_UNCERTAINTY: f64 = 3e-6;

/// How the writer says things: the variants asked for and the digits of the positions it computed.
#[derive(Debug, Clone, Copy)]
pub(super) struct Style {
    pub compact: Compact,
    pub positions: Digits,
}

/// The decimals that a computed position keeps: the fewest that round it by at most
/// [`POSITION_ROUNDING`] of the uncertainty. Rounding to `d` decimals moves a coordinate by half a
/// unit of the last one at most, and a point by the square root of three times that.
fn position_digits(uncertainty: f64) -> Digits {
    let decimals = (0.5 * 3f64.sqrt() / (POSITION_ROUNDING * uncertainty))
        .log10()
        .ceil();
    Digits::Fixed(decimals.clamp(3.0, f64::from(DERIVED_DECIMALS)) as u8)
}

/// The length of the diagonal of the box of some points.
fn diagonal(points: &[[f64; 3]]) -> f64 {
    let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in points {
        for axis in 0..3 {
            low[axis] = low[axis].min(p[axis]);
            high[axis] = high[axis].max(p[axis]);
        }
    }
    if points.is_empty() {
        return 0.0;
    }
    norm(sub(high, low))
}

/// The largest distance of an end vertex of a circle or a free-form curve from its curve. A line is
/// written from vertex to vertex and has none; [`Brep::deviation`] is the distance of a vertex from
/// the surfaces of its faces and does not say how well the circle of a ring passes through the
/// corners that the surfaces put on it (a part with tori has one 2.9e-4 mm off
/// against the 2.7e-4 that four times the deviation declared).
pub(crate) fn edge_mismatch(brep: &Brep) -> f64 {
    let mut worst = 0.0f64;
    for (e, &[from, to]) in brep.edges.iter().enumerate() {
        let (a, b) = (brep.points[from as usize], brep.points[to as usize]);
        match brep.curves[e] {
            Curve::Line => {}
            Curve::Circle {
                centre,
                axis,
                radius,
                ..
            } => {
                for p in [a, b] {
                    worst = worst.max(off_circle(p, centre, axis, radius));
                }
            }
            Curve::Spline(i) => {
                let curve = &brep.splines[i as usize];
                worst = worst
                    .max(norm(sub(curve.point(0.0), a)))
                    .max(norm(sub(curve.point(1.0), b)));
            }
        }
    }
    worst
}

/// Writes `solid` as a STEP file.
pub fn write_step<W: Write>(solid: &Solid, options: &StepOptions, out: W) -> io::Result<StepStats> {
    let brep = solid
        .placed_brep_chords(
            options.merge_planes,
            options.cylinders,
            options.align,
            options.chords,
            options.fit,
        )
        .map_err(invalid)?;
    write_brep(&brep, options, out)
}

pub(crate) fn write_brep<W: Write>(
    brep: &Brep,
    options: &StepOptions,
    out: W,
) -> io::Result<StepStats> {
    write_brep_with(brep, options, out, true)
}

/// [`write_brep`], with the choice of sharing what repeats (the tests compare the two).
pub(crate) fn write_brep_with<W: Write>(
    brep: &Brep,
    options: &StepOptions,
    out: W,
    share: bool,
) -> io::Result<StepStats> {
    write_breps_with(&[(brep, &options.name)], options, out, share)
}

/// Writes the B-reps of several objects as one file: one product (`options.name`) whose
/// representation lists the solids of every B-rep, in the order of `parts`, each solid under the
/// name that goes with its B-rep. Each B-rep keeps its faces, edges and vertices (nothing is
/// merged across two of them); the file declares the uncertainty that its worst part needs and
/// writes the computed positions with the digits that its most exact part asks for. With one
/// part it is [`write_brep`], byte for byte.
pub(crate) fn write_breps<W: Write>(
    parts: &[(&Brep, &str)],
    options: &StepOptions,
    out: W,
) -> io::Result<StepStats> {
    write_breps_with(parts, options, out, true)
}

fn write_breps_with<W: Write>(
    parts: &[(&Brep, &str)],
    options: &StepOptions,
    out: W,
    share: bool,
) -> io::Result<StepStats> {
    let mut sink = Sink::new(out, share);
    let (mut uncertainty, mut exact) = (MIN_UNCERTAINTY, f64::INFINITY);
    for (brep, _) in parts {
        let mismatch = edge_mismatch(brep).max(brep.nurbs_mismatch());
        let declared = MIN_UNCERTAINTY.max(UNCERTAINTY_MARGIN * brep.deviation.max(mismatch));
        // The digits of the coordinates follow what the placed corners are known to, not the chords
        // that widen the declared uncertainty, and a file with chords keeps seven decimals at
        // least: a thin triangle rounded to a micron is no longer a valid face (three of a part
        // with thin fillets, 3.3 mm long and 0.04 wide, are not).
        let mut known = MIN_UNCERTAINTY
            .max(UNCERTAINTY_MARGIN * brep.exact_deviation.max(edge_mismatch(brep)))
            .min(declared);
        if brep.deviation > brep.exact_deviation || brep.fitted || brep.nurbs_faces > 0 {
            known = known
                .min(CHORD_POSITION_UNCERTAINTY * diagonal(&brep.points))
                .max(MIN_UNCERTAINTY);
        }
        uncertainty = uncertainty.max(declared);
        exact = exact.min(known);
    }
    let style = Style {
        compact: options.compact,
        positions: position_digits(exact),
    };
    write_header(&mut sink, options)?;
    write_product(&mut sink, options, uncertainty)?;
    let fixed = FIXED_ENTITIES
        + if options.unit.conversion_based().is_some() {
            CONVERSION_UNIT_ENTITIES
        } else {
            0
        };
    sink.reserve_to(fixed as Id);

    let mut solids = Vec::new();
    for (brep, name) in parts {
        // at most: a corner for each vertex, a direction for each edge and each face (and a few for the
        // curved surfaces), a placement for each face
        sink.reserve(
            brep.points.len(),
            brep.edges.len() + brep.faces.len() + 2 * brep.curved.len(),
            brep.faces.len(),
        );

        // Points and vertices.
        let mut points: Vec<Id> = Vec::with_capacity(brep.points.len());
        let mut vertices: Vec<Id> = Vec::with_capacity(brep.points.len());
        for (c, &moved) in brep.points.iter().zip(&brep.moved) {
            let point = sink.point(
                *c,
                if moved {
                    style.positions
                } else {
                    Digits::Exact
                },
            )?;
            points.push(point);
            vertices.push(sink.entity("VERTEX_POINT", |a| {
                a.label();
                a.reference(point);
            })?);
        }

        // Edges: a line or a circle from the first to the second vertex, shared by two faces.
        let mut edges: Vec<Id> = Vec::with_capacity(brep.edges.len());
        for e in 0..brep.edges.len() {
            edges.push(write_edge(&mut sink, brep, e, &points, &vertices, style)?);
        }

        // Faces: a plane each, its normal pointing out of the solid, bounded by an
        // outer loop and one loop for each hole.
        let mut faces = Faces::new(brep, &edges, &points, style);
        let mut faces_of_shell: Vec<Vec<Id>> = vec![Vec::new(); brep.shells];
        for face in &brep.faces {
            let id = faces.write(&mut sink, face)?;
            faces_of_shell[face.shell as usize].push(id);
        }

        // The solids: each is its outer shell and the shells of its cavities.
        solids.extend(write_solids(&mut sink, brep, name, &faces_of_shell)?);
    }
    write_representation(&mut sink, &solids)?;

    sink.write_all(b"ENDSEC;\nEND-ISO-10303-21;\n")?;
    sink.flush()?;
    let sum = |count: fn(&Brep) -> usize| parts.iter().map(|(brep, _)| count(brep)).sum();
    let vertices_of_mesh: usize = sum(|brep| brep.vertex_distance.len());
    Ok(StepStats {
        vertices: sum(|brep| brep.points.len()),
        edges: sum(|brep| brep.edges.len()),
        faces: sum(|brep| brep.faces.len()),
        planar_faces: sum(|brep| brep.planar_faces),
        cylindrical_faces: sum(|brep| brep.cylindrical_faces),
        conical_faces: sum(|brep| brep.conical_faces),
        toroidal_faces: sum(|brep| brep.toroidal_faces),
        spherical_faces: sum(|brep| brep.spherical_faces),
        extruded_faces: sum(|brep| brep.extruded_faces),
        nurbs_faces: sum(|brep| brep.nurbs_faces),
        solids: solids.len(),
        voids: sum(|brep| brep.shells) - solids.len(),
        bytes: sink.bytes(),
        max_distance: parts
            .iter()
            .map(|(brep, _)| brep.max_distance)
            .reduce(f64::max)
            .unwrap_or(0.0),
        // The mean over all the vertices of the meshes: each part weighs by its vertices.
        mean_distance: match parts {
            [(brep, _)] => brep.mean_distance,
            _ if vertices_of_mesh == 0 => 0.0,
            _ => {
                parts
                    .iter()
                    .map(|(brep, _)| brep.mean_distance * brep.vertex_distance.len() as f64)
                    .sum::<f64>()
                    / vertices_of_mesh as f64
            }
        },
    })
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

/// The fixed part: product, shape representation, units and uncertainty (but for `#10`).
fn write_product<W: Write>(w: &mut W, options: &StepOptions, uncertainty: f64) -> io::Result<()> {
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
    // `#10`, the representation that names the solids, is written last (`shells.rs`).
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
    use crate::step::faces::in_plane_direction;
    use crate::step::testkit::{StepFile, verify};
    use crate::testutil::{
        arc, cube, ellipse, holed_prism, model_of, polygon, prism, revolution, rounded_box,
        rounded_square, slab_with_top_edge, square_with_round_hole, turned, unit_cube, uv_sphere,
        voxels,
    };
    use crate::validate::norm;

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

    /// The usual entities: a `LINE` for every straight edge, a reference direction for every plane.
    fn usual() -> StepOptions {
        StepOptions {
            compact: Compact::OFF,
            ..fixed_time()
        }
    }

    /// The surfaces that no circle leads to are looked for by fitting, whatever the default is.
    fn fitting() -> StepOptions {
        StepOptions {
            fit: true,
            ..fixed_time()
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
            text.contains("FILE_NAME('bracket.step','1970-01-01T00:00:00',\n  ('Solidify'),(''),")
        );
        assert!(text.contains(&format!("'Solidify {}'", env!("CARGO_PKG_VERSION"))));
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
    fn a_block_with_four_rounded_top_edges_is_four_cylinders_with_curved_mitres() {
        use crate::testutil::mitre_block;
        // Fillets cut in facets of 7.5 degrees: the mitre at a corner has thirteen corners, and a
        // curve through them alone is farther from the cylinders than a tolerance (54 flat faces).
        let (w, d, h, r) = (50.0, 60.0, 10.0, 3.0);
        let (text, stats) = write(&mitre_block((w, d, h), r, 12), &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!((found.faces, found.cylinders, found.solids), (10, 4, 1));
        assert_eq!(stats.cylindrical_faces, 4);
        assert_eq!(found.splines, 4, "one mitre at each corner");
        // The block less what the fillets take: a strip along each side that is a quarter of a
        // square of side r less a quarter disc, where the strips overlap at the corners.
        let removed =
            2.0 * (w + d) * (1.0 - PI / 4.0) * r * r - 8.0 * r.powi(3) * (5.0 / 6.0 - PI / 4.0);
        let exact = w * d * h - removed;
        assert!(
            (found.volume - exact).abs() < 1e-3 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    #[test]
    fn a_block_with_coarse_mitred_fillets_is_four_cylinders_and_the_volume_of_the_true_round() {
        use crate::testutil::mitre_block;
        use crate::validate::{cross, dot};
        // Fillets of radius 8 in four facets of 22.5 degrees: ten faces, and the volume of the
        // true rounds. The mesh holds less, by the chord error of its facets (a fillet bulges
        // beyond its chords): the block less the section that the polygon takes off, `g(u)` the
        // depth taken at the inset `u` from the walls, over the lines of length 2 (w + d) - 8 u.
        let (w, d, h, r, steps) = (50.0, 60.0, 10.0, 8.0, 4);
        let triangles = mitre_block((w, d, h), r, steps);
        let (text, _) = write(&triangles, &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!((found.faces, found.cylinders, found.solids), (10, 4, 1));
        let rows: Vec<(f64, f64)> = (0..=steps)
            .map(|k| {
                let angle = FRAC_PI_2 * k as f64 / steps as f64;
                (r * (1.0 - angle.sin()), r * (1.0 - angle.cos()))
            })
            .collect();
        let length = |u: f64| 2.0 * (w + d) - 8.0 * u;
        let mut polygon = 0.0;
        for pair in rows.windows(2) {
            let ((u1, g1), (u0, g0)) = (pair[0], pair[1]);
            let (b0, da, db) = (length(u0), g1 - g0, length(u1) - length(u0));
            polygon += (u1 - u0) * (g0 * b0 + (g0 * db + b0 * da) / 2.0 + da * db / 3.0);
        }
        let mesh: f64 = triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|p| p.map(f64::from));
                dot(a, cross(b, c)) / 6.0
            })
            .sum();
        assert!((mesh - (w * d * h - polygon)).abs() < 1e-6 * mesh, "{mesh}");
        let removed =
            2.0 * (w + d) * (1.0 - PI / 4.0) * r * r - 8.0 * r.powi(3) * (5.0 / 6.0 - PI / 4.0);
        let exact = w * d * h - removed;
        assert!(
            (found.volume - exact).abs() < 1e-3 * exact,
            "{} vs {exact}",
            found.volume
        );
        // The chord error is 0.94% of the mesh's volume: what `verify_step.py` says of the file.
        assert!((exact - mesh) / mesh > 9e-3, "{}", (exact - mesh) / mesh);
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

    /// A plate 20 by 20 whose upper right corner is a quarter circle of radius 5 in 12 facets, with
    /// its top cut by the plane `z = 10 + 0.3 x` and its bottom by `z = -0.2 x`: the walls stay
    /// vertical, and the arc ends in an arc of an ellipse at each end.
    fn plate_with_a_corner_cut_by_tilted_planes() -> Vec<crate::testutil::Tri> {
        prism(&rounded_square(20.0, 5.0, 12), 0.0, 10.0)
            .into_iter()
            .map(|t| {
                t.map(|p| {
                    let z = if p[2] == 0.0 {
                        -0.2 * f64::from(p[0])
                    } else {
                        10.0 + 0.3 * f64::from(p[0])
                    };
                    [p[0], p[1], z as f32]
                })
            })
            .collect()
    }

    #[test]
    fn an_arc_that_ends_against_tilted_planes_is_a_cylinder_with_two_arcs_of_ellipses() {
        let (text, stats) = write(&plate_with_a_corner_cut_by_tilted_planes(), &fixed_time());
        let found = verify(&StepFile::parse(&text));
        // the two caps, four walls and the arc: nothing is left as triangles
        assert_eq!((found.faces, found.cylinders, found.solids), (7, 1, 1));
        assert_eq!((stats.planar_faces, stats.cylindrical_faces), (6, 1));
        // each end of the arc is one B-spline, shared with the cap
        assert_eq!((found.splines, found.circles), (2, 0));
        // The volume is that of the true profile (a quarter circle, not its 12 chords) between the
        // planes: the integral of 10 + 0.5 x over it.
        let corner = 25.0 - PI * 25.0 / 4.0;
        let area = 400.0 - corner;
        let moment = 400.0 * 10.0 - (25.0 * 17.5 - PI * 25.0 / 4.0 * (15.0 + 20.0 / (3.0 * PI)));
        let exact = 10.0 * area + 0.5 * moment;
        assert!(
            (found.volume - exact).abs() < 1e-4 * exact,
            "{} vs {exact}",
            found.volume
        );
        assert!(stats.max_distance < 1e-4, "{}", stats.max_distance);
    }

    /// The volume of `zigzag_corner_with_creased_foot((10, 8, 10), _)`: the true quarter circle
    /// of the corner, between the top and the foot `z = 1 + max(x, y) / 2`.
    fn creased_corner_volume() -> f64 {
        let (side, r, height) = (10.0f64, 8.0f64, 10.0f64);
        let area = (side + r) * (side + r) - r * r * (1.0 - PI / 4.0);
        // The integral of max(x, y) over the footprint, twice what lies below the line x = y.
        let a = r / 2.0f64.sqrt();
        let below = -side.powi(3) / 6.0
            + (a.powi(3) / 3.0 + side * a * a / 2.0)
            + ((r * r - a * a).powf(1.5) / 3.0 + side * (r * r - a * a) / 2.0);
        (height - 1.0) * area - 0.5 * 2.0 * below
    }

    #[test]
    fn a_zigzag_arc_that_ends_against_two_planes_is_one_cylinder_with_two_ellipse_arcs() {
        use crate::testutil::zigzag_corner_with_creased_foot;
        // The wall of the rounded corner is a strip of triangles that zigzag between a row of 24
        // points at the top and one of 20 at the foot, so that no two are coplanar and `cylinder.rs`
        // has no flat facet to start from: the march over the loose triangles finds the cylinder,
        // and its foot is an open chain of cut edges, from one line along the axis to the other,
        // against two planes that meet in a crease. Also 150 mm from the origin, where the real
        // parts are.
        for shift in [[0.0; 3], [150.0, -150.0, 5.0]] {
            let part = turned(
                &zigzag_corner_with_creased_foot((10.0, 8.0, 10.0), (24, 20)),
                [0.0; 3],
                shift,
            );
            let (text, stats) = write(&part, &fixed_time());
            let found = verify(&StepFile::parse(&text));
            // the top, the two planes of the foot, the four sides, and the arc
            assert_eq!(
                (found.faces, found.cylinders, found.solids),
                (8, 1, 1),
                "shift {shift:?}"
            );
            assert_eq!(
                (stats.planar_faces, stats.cylindrical_faces),
                (7, 1),
                "shift {shift:?}"
            );
            let exact = creased_corner_volume();
            assert!(
                (found.volume - exact).abs() < 1e-4 * exact,
                "shift {shift:?}: {} vs {exact}",
                found.volume
            );
            assert!(stats.max_distance < 2e-4, "{}", stats.max_distance);
        }
    }

    /// The volume of `zigzag_corner_with_stepped_foot((10, 8, 10), _)`: the true quarter circle of
    /// the corner, between the top and the foot, which is `z = 3` for `x < 4` and `z = 1 + x / 2` after.
    fn stepped_corner_volume() -> f64 {
        let (side, r, height) = (10.0f64, 8.0f64, 10.0f64);
        // The integral of the root of r^2 - x^2, and of x times it.
        let f = |x: f64| 0.5 * (x * (r * r - x * x).sqrt() + r * r * (x / r).asin());
        let g = |x: f64| -(r * r - x * x).powf(1.5) / 3.0;
        let left = (height - 3.0) * (r + side) * side;
        let middle = (height - 3.0) * (f(4.0) - f(0.0) + 4.0 * side);
        let right = (height - 1.0) * (f(r) - f(4.0) + side * (r - 4.0))
            - 0.5 * (g(r) - g(4.0))
            - 0.5 * side * (r * r - 16.0) / 2.0;
        left + middle + right
    }

    #[test]
    fn a_zigzag_arc_that_ends_against_a_tilted_and_a_level_plane_is_one_cylinder() {
        use crate::testutil::zigzag_corner_with_stepped_foot;
        // One chain of cut edges, from the line along the axis at one end to the one at the other,
        // across a plane that is tilted (an arc of an ellipse) and a plane that is perpendicular to
        // the axis (an arc of a circle).
        for shift in [[0.0; 3], [150.0, -150.0, 5.0]] {
            let part = turned(
                &zigzag_corner_with_stepped_foot((10.0, 8.0, 10.0), (24, 18)),
                [0.0; 3],
                shift,
            );
            let (text, stats) = write(&part, &fixed_time());
            let found = verify(&StepFile::parse(&text));
            assert_eq!(
                (found.faces, found.cylinders, found.solids),
                (8, 1, 1),
                "shift {shift:?}"
            );
            assert_eq!(
                (stats.planar_faces, stats.cylindrical_faces),
                (7, 1),
                "shift {shift:?}"
            );
            let exact = stepped_corner_volume();
            assert!(
                (found.volume - exact).abs() < 1e-4 * exact,
                "shift {shift:?}: {} vs {exact}",
                found.volume
            );
            assert!(stats.max_distance < 2e-4, "{}", stats.max_distance);
        }
    }

    #[test]
    fn a_zigzag_arc_cut_off_lengthwise_is_one_cylinder_bounded_by_one_loop() {
        use crate::testutil::zigzag_corner_cut_lengthwise;
        // The arc is bounded by a line along its axis, a ring at each end and a tilted plane that
        // cuts it off lengthwise (an arc of an ellipse over 4 edges): the rings go on into the cut,
        // so the boundary is one closed loop of edges and not two ends. Every edge of it lies
        // against a flat face.
        let (side, r, height) = (10.0f64, 8.0f64, 10.0f64);
        let (d, t) = (0.75 * r, 0.015 * r);
        // The area of the footprint below the line y = c, and the volume between the planes.
        let area = |c: f64| {
            let root = |y: f64| 0.5 * (y * (r * r - y * y).sqrt() + r * r * (y / r).asin());
            (r + side) * side + side * c + root(c)
        };
        let exact = integral(0.0, height, |z| area(d + t * z));
        for shift in [[0.0; 3], [150.0, -150.0, 5.0]] {
            let part = turned(
                &zigzag_corner_cut_lengthwise((side, r, height)),
                [0.0; 3],
                shift,
            );
            let (text, stats) = write(&part, &fixed_time());
            let found = verify(&StepFile::parse(&text));
            // the top, the foot, three sides, the cut, and the arc
            assert_eq!(
                (found.faces, found.cylinders, found.solids),
                (7, 1, 1),
                "shift {shift:?}"
            );
            assert_eq!(
                (stats.planar_faces, stats.cylindrical_faces),
                (6, 1),
                "shift {shift:?}"
            );
            assert!(
                (found.volume - exact).abs() < 1e-4 * exact,
                "shift {shift:?}: {} vs {exact}",
                found.volume
            );
            assert!(stats.max_distance < 2e-4, "{}", stats.max_distance);
        }
    }

    /// The volume of a pin of radius `r` and height `h` with a flat along a chord that subtends
    /// `degrees`: the disc less the segment.
    fn pin_with_flats_volume(r: f64, h: f64, flats: &[f64]) -> f64 {
        let segment = |degrees: f64| {
            let a = degrees.to_radians();
            0.5 * r * r * (a - a.sin())
        };
        h * (PI * r * r - flats.iter().map(|&d| segment(d)).sum::<f64>())
    }

    #[test]
    fn a_pin_with_a_flat_is_a_cylinder_a_flat_and_two_caps() {
        // A D-shaft: the cap is a D, one arc of a circle and one line, a loop of two edges.
        let (r, h) = (8.0f64, 10.0f64);
        let mut profile: Vec<[f32; 2]> = Vec::new();
        for k in 0..=60 {
            let a = (30.0 + 300.0 * k as f64 / 60.0).to_radians();
            profile.push([(r * a.cos()) as f32, (r * a.sin()) as f32]);
        }
        let (text, stats) = write(&prism(&profile, 0.0, h as f32), &fixed_time());
        let found = verify(&StepFile::parse(&text));
        assert_eq!(
            (found.faces, found.cylinders, found.solids),
            (4, 1, 1),
            "{text}"
        );
        assert_eq!((stats.planar_faces, stats.cylindrical_faces), (3, 1));
        let exact = pin_with_flats_volume(r, h, &[60.0]);
        assert!(
            (found.volume - exact).abs() < 1e-4 * exact,
            "{} vs {exact}",
            found.volume
        );
    }

    #[test]
    fn a_zigzag_wall_that_ends_against_a_flat_is_one_cylinder() {
        use crate::testutil::zigzag_pin_with_flats;
        // The flat is a chord of 60 degrees whose four corners lie on the cylinder as well: the march
        // over the triangles of the wall takes it for a facet and goes through it, and a flat that takes
        // up that much of the circle is no facet: it is where the wall ends.
        let (r, h) = (8.0f64, 10.0f64);
        let exact = pin_with_flats_volume(r, h, &[60.0]);
        for shift in [[0.0; 3], [150.0, -150.0, 5.0]] {
            let part = turned(
                &zigzag_pin_with_flats(r, h, &[(30.0, 330.0, 100, 99)]),
                [0.0; 3],
                shift,
            );
            let (text, stats) = write(&part, &fixed_time());
            let found = verify(&StepFile::parse(&text));
            assert_eq!(
                (found.faces, found.cylinders, found.solids),
                (4, 1, 1),
                "shift {shift:?}"
            );
            assert_eq!(
                (stats.planar_faces, stats.cylindrical_faces),
                (3, 1),
                "shift {shift:?}"
            );
            assert!(
                (found.volume - exact).abs() < 1e-4 * exact,
                "shift {shift:?}: {} vs {exact}",
                found.volume
            );
            assert!(stats.max_distance < 2e-4, "{}", stats.max_distance);
        }
    }

    #[test]
    fn another_patch_of_a_found_cylinder_is_found_from_the_cylinder() {
        use crate::testutil::zigzag_pin_with_flats;
        // Two arcs of one cylinder between two flats of 60 and 40 degrees. The long arc is found by the
        // march from the arc in the outline of the top. The short one has four corners there, too few to
        // start a march from, but its triangles lie on the cylinder that the long one is: the march starts
        // from that cylinder.
        let (r, h) = (8.0f64, 10.0f64);
        let exact = pin_with_flats_volume(r, h, &[60.0, 40.0]);
        for shift in [[0.0; 3], [150.0, -150.0, 5.0]] {
            let part = turned(
                &zigzag_pin_with_flats(r, h, &[(10.0, 28.0, 3, 4), (88.0, 330.0, 100, 99)]),
                [0.0; 3],
                shift,
            );
            let (text, stats) = write(&part, &fixed_time());
            let found = verify(&StepFile::parse(&text));
            // the top, the foot, the two flats, and the two arcs
            assert_eq!(
                (found.faces, found.cylinders, found.solids),
                (6, 2, 1),
                "shift {shift:?}"
            );
            assert_eq!(
                (stats.planar_faces, stats.cylindrical_faces),
                (4, 2),
                "shift {shift:?}"
            );
            assert!(
                (found.volume - exact).abs() < 1e-4 * exact,
                "shift {shift:?}: {} vs {exact}",
                found.volume
            );
            assert!(stats.max_distance < 2e-4, "{}", stats.max_distance);
        }
    }

    /// The volume of the plate of `counterbore_beside_countersink`: a cylinder of radius 10 and
    /// height 8, less the pocket, the hole, the countersink and plus what the last two share (the
    /// part of the cone that is inside the pocket).
    fn counterbore_beside_countersink_volume() -> f64 {
        let (d, big) = (4.77f64, 3.0f64);
        let lens = |small: f64| -> f64 {
            if big + small <= d {
                return 0.0;
            }
            let a1 = ((d * d + big * big - small * small) / (2.0 * d * big)).acos();
            let a2 = ((d * d + small * small - big * big) / (2.0 * d * small)).acos();
            let t = (-d + big + small) * (d + big - small) * (d - big + small) * (d + big + small);
            big * big * a1 + small * small * a2 - 0.5 * t.sqrt()
        };
        let shared = integral(0.0, 0.4, |z| lens(2.1 - z));
        let frustum = PI * 0.4 / 3.0 * (2.1 * 2.1 + 2.1 * 1.7 + 1.7 * 1.7);
        PI * 100.0 * 8.0 - PI * 9.0 * 3.0 - PI * 1.7 * 1.7 * 7.6 - frustum + shared
    }

    #[test]
    fn a_countersink_that_cuts_the_wall_of_a_counterbore_is_two_faces_that_meet_along_a_curve() {
        use crate::testutil::counterbore_beside_countersink;
        // The part sits 150 mm from the origin, as the real ones do: its tolerance is then a few
        // times the noise of an exporter's curve, which is what the reference models have.
        let part = |noise: f64| {
            turned(
                &counterbore_beside_countersink(noise),
                [0.0; 3],
                [150.0, -150.0, 5.0],
            )
        };
        for noise in [0.0, 4e-4] {
            let (text, stats) = write(&part(noise), &fixed_time());
            let found = verify(&StepFile::parse(&text));
            // the bottom, the roof of the pocket and the top; the wall of the plate, the pocket, the
            // hole and the countersink
            assert_eq!(
                (found.faces, found.cylinders, found.cones, found.solids),
                (7, 3, 1, 1),
                "noise {noise}"
            );
            assert_eq!(
                (stats.planar_faces, stats.conical_faces),
                (3, 1),
                "noise {noise}"
            );
            // where the cone meets the wall of the pocket the edge is one B-spline, shared by both
            assert_eq!(found.splines, 1, "noise {noise}");
            let exact = counterbore_beside_countersink_volume();
            assert!(
                (found.volume - exact).abs() < 5e-5 * exact,
                "noise {noise}: {} vs {exact}",
                found.volume
            );
            // the corners of the curve that were off both surfaces were put on them
            assert!(
                stats.max_distance < 6e-4,
                "noise {noise}: {}",
                stats.max_distance
            );
        }
    }

    #[test]
    fn corners_beyond_the_limit_of_a_boundary_are_not_the_curve_of_a_countersink() {
        use crate::testutil::counterbore_beside_countersink;
        // 2e-3 off both surfaces is more than the limit of the boundary of a part this size (6e-4):
        // the corners that far off are no corners of the cone or of the pocket and nothing is made up. The units of the
        // cone that no such corner touches keep it (its other faces go back to triangles: 44 faces of the nine, where a
        // floor of one share for the chords of fitting left over a hundred), and the file stays within the limit of the
        // vertices that it was found on.
        let part = turned(
            &counterbore_beside_countersink(2e-3),
            [0.0; 3],
            [150.0, -150.0, 5.0],
        );
        let (text, stats) = write(&part, &fitting());
        let found = verify(&StepFile::parse(&text));
        assert_eq!(found.cones, 1);
        assert!(found.faces > 30, "{}", found.faces);
        assert!(stats.max_distance < 6e-4, "{}", stats.max_distance);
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

    /// The radii of the cylinders a file has.
    fn cylinder_radii(file: &StepFile) -> Vec<f64> {
        file.ids_named("CYLINDRICAL_SURFACE")
            .into_iter()
            .map(|id| {
                let args = &file.entities[&id].args;
                args[args.rfind(',').unwrap() + 1..]
                    .trim_end_matches(')')
                    .trim()
                    .parse()
                    .expect("a radius")
            })
            .collect()
    }

    #[test]
    fn a_hole_with_flat_sides_across_a_pin_is_not_a_cylinder() {
        use crate::testutil::pin_with_cross_hole;
        // Eight points go round each rim: the walls of an octagonal hole have all their corners
        // on a circle, but they are flat and each takes up 45 degrees of it. The pin round it has 96
        // facets of under four degrees, a cylinder for the finder of surfaces from loose triangles as
        // for `cylinder.rs`: the only one there is.
        let part = pin_with_cross_hole(6.0, 30.0, 2.5, 15.0, 96, 8, true);
        let (text, stats) = write(&part, &fitting());
        let file = StepFile::parse(&text);
        let found = verify(&file);
        let radii = cylinder_radii(&file);
        assert!(
            radii.len() == 1 && (radii[0] - 6.0).abs() < 1e-3,
            "the pin and nothing else: {radii:?}"
        );
        assert!(stats.cylindrical_faces > 0);
        assert_eq!(found.splines, 0);
        assert!(found.faces > 100, "the hole stays flat: {}", found.faces);
        // The same part as without fitting, to what the round pin is rounder than its facets by.
        let plain = StepOptions {
            fit: false,
            ..fixed_time()
        };
        let (text, stats) = write(&part, &plain);
        let before = verify(&StepFile::parse(&text));
        assert_eq!(stats.cylindrical_faces, 0);
        assert!(
            (found.volume - before.volume).abs() < 2e-3 * before.volume,
            "{} against {}",
            found.volume,
            before.volume
        );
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

    /// The numbers of the entities of a file, and the numbers each refers to.
    fn numbers(text: &str) -> Vec<(u64, Vec<u64>)> {
        let file = StepFile::parse(text);
        let mut all: Vec<(u64, Vec<u64>)> = file
            .entities
            .iter()
            .map(|(&id, e)| (id, crate::step::testkit::refs(&e.args)))
            .collect();
        all.sort_unstable();
        all
    }

    #[test]
    fn entities_are_numbered_from_one_without_gaps_and_refer_to_what_was_written_before() {
        let (outer, inner) = square_with_round_hole(20.0, 16, 6.0);
        for (what, triangles) in [
            (
                "a plate with a round hole",
                holed_prism(&outer, &inner, 0.0, 8.0),
            ),
            ("a sphere of quads", uv_sphere(12, 18, 5.0)),
            ("a cube", unit_cube()),
        ] {
            let (text, stats) = write(&triangles, &fixed_time());
            let all = numbers(&text);
            let ids: Vec<u64> = all.iter().map(|e| e.0).collect();
            assert_eq!(
                ids,
                (1..=ids.len() as u64).collect::<Vec<_>>(),
                "{what}: dense numbers"
            );
            // Past the product part, every entity refers to smaller numbers: nothing is forward.
            let product = FIXED_ENTITIES;
            for (id, refs) in all.iter().filter(|e| e.0 > product) {
                assert!(
                    refs.iter().all(|r| r < id),
                    "{what}: #{id} refers forward: {refs:?}"
                );
            }
            // The representation `#10` names the solid, which is among the last entities.
            let ten = &all[9];
            assert_eq!(ten.0, 10);
            assert!(
                ten.1.iter().any(|&r| r > ids.len() as u64 - 3),
                "{what}: {ten:?}"
            );
            // and the file's last entities are the shell and the solid
            assert!(
                text.contains(&format!("#{}=CLOSED_SHELL(", ids.len() - 1)),
                "{what}"
            );
            assert_eq!(stats.solids, 1);
        }
    }

    #[test]
    fn the_representation_comes_last_and_names_every_solid() {
        let mut triangles = cube([0.0; 3], 1.0, false);
        triangles.extend(cube([5.0, 0.0, 0.0], 2.0, false));
        let (text, _) = write(&triangles, &fixed_time());
        let file = StepFile::parse(&text);
        let at = |needle: &str| {
            text.find(needle)
                .unwrap_or_else(|| panic!("{needle} in {text}"))
        };
        assert!(at("#10=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#11,") > at("MANIFOLD_SOLID_BREP("));
        assert!(at("#10=") > at("#11="), "#10 is out of order on purpose");
        let solids = file.ids_named("MANIFOLD_SOLID_BREP");
        assert_eq!(solids.len(), 2);
        let listed = crate::step::testkit::refs(&file.entities[&10].args);
        assert_eq!(&listed[1..3], &solids[..]);
        assert_eq!(listed.len(), 4, "{listed:?}");
        verify(&file);
    }

    #[test]
    fn a_box_has_one_direction_for_each_way_it_points() {
        let (text, _) = write(&unit_cube(), &fixed_time());
        let file = StepFile::parse(&text);
        // six normals, the edges along three axes written in either way, the reference directions: all of
        // them are one of the six unit vectors along the axes
        assert!(
            file.ids_named("DIRECTION").len() <= 6 + 3,
            "{}",
            file.ids_named("DIRECTION").len()
        );
        assert!(file.ids_named("VECTOR").len() <= 6);
        // the points are the eight corners and the origin of the product part
        assert_eq!(file.ids_named("CARTESIAN_POINT").len(), 8 + 1);
        verify(&file);
    }

    #[test]
    fn what_is_shared_is_what_was_written_twice_and_nothing_else() {
        let (outer, inner) = square_with_round_hole(20.0, 16, 6.0);
        let parts = [
            holed_prism(&outer, &inner, 0.0, 8.0),
            uv_sphere(12, 18, 5.0),
            rounded_box((40.0, 30.0, 20.0), 4.0, 12),
            prism(&polygon(24, 5.0, [1.0, 2.0], 0.3), 0.0, 12.0),
        ];
        // With the usual entities every part repeats directions and vectors; with the compact ones a
        // part whose faces all look different (the sphere of quads) repeats nothing.
        for (options, repeats) in [(usual(), true), (fixed_time(), false)] {
            for triangles in &parts {
                let solid = prepare(&model_of(triangles)).expect("a valid solid");
                let brep = solid.brep(true, true, true).expect("a B-rep");
                let (mut shared, mut apart) = (Vec::new(), Vec::new());
                let a = write_brep_with(&brep, &options, &mut shared, true).unwrap();
                let b = write_brep_with(&brep, &options, &mut apart, false).unwrap();
                assert_eq!(a.bytes, shared.len() as u64);
                assert_eq!(b.bytes, apart.len() as u64);
                assert!(
                    a.bytes < b.bytes || (!repeats && a.bytes == b.bytes),
                    "sharing saves bytes: {} against {}",
                    a.bytes,
                    b.bytes
                );
                let (x, y) = (
                    StepFile::parse(&String::from_utf8(apart).unwrap()),
                    StepFile::parse(&String::from_utf8(shared).unwrap()),
                );
                assert!(
                    y.entities.len() < x.entities.len()
                        || (!repeats && y.entities.len() == x.entities.len())
                );
                if let Err(why) = crate::step::same::same_solid(&x, &y, Default::default()) {
                    panic!("{why}");
                }
            }
        }
    }

    fn compact(polyline_edges: bool, omit_plane_reference: bool) -> StepOptions {
        StepOptions {
            compact: Compact {
                polyline_edges,
                omit_plane_reference,
            },
            ..fixed_time()
        }
    }

    #[test]
    fn the_compact_entities_are_the_default_and_off_gives_the_usual_ones() {
        assert_eq!(StepOptions::default().compact, Compact::default());
        assert!(Compact::default().polyline_edges && Compact::default().omit_plane_reference);
        let (text, _) = write(&unit_cube(), &fixed_time());
        assert!(text.contains("POLYLINE") && text.contains(",$)") && !text.contains("LINE('',#"));
        let (text, _) = write(&unit_cube(), &usual());
        assert!(text.contains("LINE('',#") && !text.contains("POLYLINE") && !text.contains(",$)"));
    }

    #[test]
    fn straight_edges_as_polylines_are_the_same_solid_and_smaller_without_reference_directions() {
        let (outer, inner) = square_with_round_hole(20.0, 16, 6.0);
        for (what, triangles) in [
            ("a cube", unit_cube()),
            (
                "a plate with a round hole",
                holed_prism(&outer, &inner, 0.0, 8.0),
            ),
            ("a rounded box", rounded_box((40.0, 30.0, 20.0), 4.0, 12)),
            ("a sphere of quads", uv_sphere(12, 18, 5.0)),
        ] {
            let (usual, usual_stats) = write(&triangles, &usual());
            let a = verify(&StepFile::parse(&usual));
            for omit in [false, true] {
                let (variant, stats) = write(&triangles, &compact(true, omit));
                let b = verify(&StepFile::parse(&variant));
                assert_eq!(
                    (a.faces, a.edges, a.vertices, a.holes),
                    (b.faces, b.edges, b.vertices, b.holes),
                    "{what}"
                );
                assert_eq!((a.circles, a.splines), (b.circles, b.splines), "{what}");
                assert!(
                    (a.volume - b.volume).abs() <= 1e-12 * a.volume.abs(),
                    "{what}: {} {}",
                    a.volume,
                    b.volume
                );
                // every straight edge is a polyline and nothing else is
                assert_eq!(b.polylines, b.edges - b.circles - b.splines, "{what}");
                assert_eq!(a.polylines, 0);
                assert!(
                    !variant.contains("LINE('',#") && !variant.contains("VECTOR("),
                    "{what}"
                );
                // The polylines alone do not always save bytes: a triangle borrowed the direction of its
                // first edge for the reference direction of its plane and now has one of its own. Nor do
                // they where the directions repeat (a box: its edges share three of them); they save
                // where the directions of the edges are all different, as in a mesh of free-form facets.
                if omit && what.contains("sphere") {
                    assert!(
                        stats.bytes < usual_stats.bytes,
                        "{what}: {} against {}",
                        stats.bytes,
                        usual_stats.bytes
                    );
                }
            }
        }
    }

    #[test]
    fn a_plane_without_a_reference_direction_ends_its_placement_with_a_dollar() {
        let (outer, inner) = square_with_round_hole(20.0, 16, 6.0);
        let triangles = holed_prism(&outer, &inner, 0.0, 8.0);
        let (usual, usual_stats) = write(&triangles, &usual());
        let (variant, stats) = write(&triangles, &compact(false, true));
        let file = StepFile::parse(&variant);
        let planes = file.ids_named("PLANE");
        assert_eq!(planes.len(), usual_stats.planar_faces);
        for plane in planes {
            let placement = crate::step::testkit::refs(&file.entities[&plane].args)[0];
            assert!(
                file.entities[&placement].args.ends_with(",$)"),
                "{}",
                file.entities[&placement].args
            );
        }
        // the cylinder of the hole keeps its reference direction: the angle starts from it
        let cylinder = file.ids_named("CYLINDRICAL_SURFACE")[0];
        let placement = crate::step::testkit::refs(&file.entities[&cylinder].args)[0];
        assert_eq!(
            crate::step::testkit::refs(&file.entities[&placement].args).len(),
            3
        );
        let (a, b) = (verify(&StepFile::parse(&usual)), verify(&file));
        assert_eq!(
            (a.faces, a.cylinders, a.holes),
            (b.faces, b.cylinders, b.holes)
        );
        assert!((a.volume - b.volume).abs() <= 1e-12 * a.volume.abs());
        assert!(stats.bytes < usual_stats.bytes);
    }

    #[test]
    fn both_variants_together_leave_no_direction_but_the_normals_and_the_axes() {
        let (usual, usual_stats) = write(&uv_sphere(12, 18, 5.0), &usual());
        let (variant, stats) = write(&uv_sphere(12, 18, 5.0), &compact(true, true));
        let (a, b) = (StepFile::parse(&usual), StepFile::parse(&variant));
        let faces = a.ids_named("ADVANCED_FACE").len();
        // one normal for each face at most: the triangles at the poles and the quads are all different
        // (and the two of the product part)
        assert!(
            b.ids_named("DIRECTION").len() <= faces + 2,
            "{}",
            b.ids_named("DIRECTION").len()
        );
        assert!(a.ids_named("DIRECTION").len() > faces + 100);
        assert!(
            stats.bytes * 100 < usual_stats.bytes * 85,
            "{} against {}",
            stats.bytes,
            usual_stats.bytes
        );
        let (found, expected) = (verify(&b), verify(&a));
        assert!((found.volume - expected.volume).abs() <= 1e-12 * expected.volume);
    }

    #[test]
    fn computed_positions_keep_the_decimals_that_the_uncertainty_asks_for() {
        // a thousandth of the uncertainty, in a point: sqrt(3) / 2 * 10^-d <= 1e-3 * u
        for (uncertainty, decimals) in [
            (1e-7, 10),
            (2e-5, 8),
            (1.2e-3, 6),
            (0.5, 4),
            (1e-3, 6),
            (1e-4, 7),
            (100.0, 3),
        ] {
            assert_eq!(
                position_digits(uncertainty),
                Digits::Fixed(decimals),
                "{uncertainty}"
            );
            let moved = 0.5 * 3f64.sqrt() * 10f64.powi(-i32::from(decimals));
            assert!(
                moved <= 1e-3 * uncertainty * 1.0000001 || decimals == 3,
                "{uncertainty}"
            );
        }
        // a part in a generic position: its corners are computed, and a B-rep that declares an
        // uncertainty of 2e-5 (as the reference models do) gets them to 8 decimals
        let (outer, inner) = square_with_round_hole(20.0, 16, 6.0);
        let part = turned(
            &holed_prism(&outer, &inner, 0.0, 8.0),
            [0.3, -0.7, 1.1],
            [100.0, -50.0, 30.0],
        );
        let solid = prepare(&model_of(&part)).expect("a valid solid");
        let mut brep = solid.brep(true, true, true).expect("a B-rep");
        brep.deviation = 5e-6;
        brep.exact_deviation = 5e-6;
        let mut out = Vec::new();
        write_brep(&brep, &fixed_time(), &mut out).unwrap();
        let file = StepFile::parse(&String::from_utf8(out).unwrap());
        assert_eq!(crate::step::same::uncertainty(&file), 2e-5);
        assert_eq!(
            most_decimals(&file),
            8,
            "a computed corner has as many decimals as that"
        );
    }

    /// The most decimals of any coordinate of a vertex in the file (the planes and the curved surfaces are placed at
    /// points that keep all their digits).
    fn most_decimals(file: &StepFile) -> usize {
        let decimals = |number: &str| number.split_once('.').map_or(0, |(_, after)| after.len());
        let mut most = 0;
        for vertex in file.ids_named("VERTEX_POINT") {
            let id = crate::step::testkit::refs(&file.entities[&vertex].args)[0];
            let args = &file.entities[&id].args;
            for number in args[args.rfind('(').unwrap() + 1..args.find("))").unwrap()].split(',') {
                most = most.max(decimals(number));
            }
        }
        most
    }

    #[test]
    fn the_surfaces_are_written_with_every_digit_of_the_numbers_they_were_made_to_touch_with() {
        use crate::brep::{Face, Surface};
        use crate::step::testkit::{fields, numbers, refs};
        use crate::validate::dot;
        // A box with every edge rounded, in a generic position: flat faces of several triangles, strips of cylinders and
        // patches of spheres that are tangent to them, the numbers of every one of them computed.
        let part = turned(
            &rounded_box((40.0, 30.0, 20.0), 4.0, 12),
            [0.3, -0.7, 1.1],
            [100.0, -50.0, 30.0],
        );
        let solid = prepare(&model_of(&part)).expect("a valid solid");
        let brep = solid.brep(true, true, true).expect("a B-rep");
        let mut out = Vec::new();
        write_brep(&brep, &fixed_time(), &mut out).unwrap();
        let file = StepFile::parse(&String::from_utf8(out).unwrap());
        // The location and the axis of what a surface is placed by.
        let placement = |surface: u64| {
            let placement = refs(&file.entities[&surface].args)[0];
            let parts = refs(&file.entities[&placement].args);
            let triple = |id: u64| numbers(fields(&file.entities[&id].args)[1]);
            (triple(parts[0]), triple(parts[1]))
        };
        // The flat faces come in the order of the faces: the normal is the normal of the face, and a plane of several
        // triangles is placed at a point that lies on it to the rounding of the numbers, though the vertices are written
        // with 8 decimals.
        let planes = file.ids_named("PLANE");
        let faces: Vec<&Face> = brep
            .faces
            .iter()
            .filter(|f| f.surface == Surface::Plane)
            .collect();
        assert_eq!(planes.len(), faces.len());
        for (&id, face) in planes.iter().zip(&faces) {
            let (at, normal) = placement(id);
            assert_eq!(normal, face.normal.to_vec(), "the normal keeps every digit");
            if face.merged {
                let off = dot(face.normal, [at[0], at[1], at[2]]) - face.offset;
                assert!(off.abs() < 1e-12, "a plane is {off:e} off its face");
            }
        }
        // The cylinders and the spheres come in the order that the faces first use them.
        let mut order: Vec<usize> = Vec::new();
        for face in &brep.faces {
            if let Surface::Curved(k) = face.surface
                && !order.contains(&(k as usize))
            {
                order.push(k as usize);
            }
        }
        let mut surfaces = file.ids_named("CYLINDRICAL_SURFACE");
        surfaces.extend(file.ids_named("SPHERICAL_SURFACE"));
        surfaces.sort_unstable();
        assert_eq!(surfaces.len(), order.len());
        for (&id, &k) in surfaces.iter().zip(&order) {
            let (at, axis) = placement(id);
            let surface = &brep.curved[k];
            assert_eq!(axis, surface.axis().to_vec(), "the axis keeps every digit");
            assert_eq!(at, surface.origin().to_vec(), "the place keeps every digit");
        }
    }

    #[test]
    fn the_seam_of_a_thick_torus_is_in_the_plane_of_its_axis_to_a_nanometre() {
        use crate::step::testkit::{fields, numbers, refs};
        use crate::testutil::{arc, revolution};
        use crate::validate::{dot, sub};
        use std::f64::consts::{FRAC_PI_2, PI};
        // A bell: a wall round the axis that flares out along a quarter of a circle thirty times as wide as the wall (a
        // torus that touches the wall at its inner ring, major radius the wall and the tube, and the flat top at its outer
        // one), closed by a flat top and bottom.
        // OpenCASCADE closes the boundary of a face in the parameters of its surface to 1e-7 over the sum of the radii of
        // the torus, and a seam (the plane of a meridian) that is `d` off the axis is off by `d` over the radius of the
        // inner ring in them: `d` must be under 6e-9 mm for a wall of 3.9 mm, and a centre rounded to the seven decimals of
        // the corners leaves a few hundredths of a micron. The test asks for 1e-10.
        for scale in [0.1, 1.0, 10.0] {
            let (wall, tube) = (3.86 * scale, 30.0 * scale);
            let mut profile = vec![(0.0, -10.0 * scale), (wall, -10.0 * scale), (wall, 0.0)];
            profile.extend(
                arc((wall + tube, 0.0), tube, PI, FRAC_PI_2, 12)
                    .into_iter()
                    .skip(1),
            );
            let top = profile.last().unwrap().1;
            profile.push((0.0, top));
            let part = turned(
                &revolution(&profile, 48),
                [0.3, -0.7, 1.1],
                [100.0 * scale, -50.0 * scale, 30.0 * scale],
            );
            let solid = prepare(&model_of(&part)).expect("a valid solid");
            let mut brep = solid.brep(true, true, true).expect("a B-rep");
            // A model whose numbers carry the noise of an `f32` declares an uncertainty of a tenth of a micron and has its
            // corners written to seven decimals; these are exact to the last digit.
            brep.deviation = 1e-4 * scale;
            brep.exact_deviation = 1e-5 * scale;
            let mut out = Vec::new();
            write_brep(&brep, &fixed_time(), &mut out).unwrap();
            let file = StepFile::parse(&String::from_utf8(out).unwrap());
            let tori = file.ids_named("TOROIDAL_SURFACE");
            assert_eq!(tori.len(), 1, "scale {scale}: one torus");
            let placement = |id: u64| {
                let parts = refs(&file.entities[&refs(&file.entities[&id].args)[0]].args);
                let triple = |id: u64| -> [f64; 3] {
                    numbers(fields(&file.entities[&id].args)[1])
                        .try_into()
                        .unwrap()
                };
                (triple(parts[0]), triple(parts[1]))
            };
            let number = |args: &str, k: usize| fields(args)[k].trim().parse::<f64>().unwrap();
            let minor = number(&file.entities[&tori[0]].args, 3);
            // The circle of the meridian is the one as wide as the tube.
            let seams: Vec<u64> = file
                .ids_named("CIRCLE")
                .into_iter()
                .filter(|&id| (number(&file.entities[&id].args, 2) - minor).abs() < 1e-9 * minor)
                .collect();
            assert_eq!(seams.len(), 1, "scale {scale}: one seam");
            let (centre, normal) = placement(seams[0]);
            let (at, _) = placement(tori[0]);
            let off = dot(normal, sub(at, centre)).abs();
            assert!(
                off < 1e-10 * scale,
                "scale {scale}: the seam is {off:e} off the axis"
            );
        }
    }

    #[test]
    fn chords_widen_the_uncertainty_but_not_the_rounding_of_the_corners() {
        // A thin triangle of a part with thin fillets (3.3 long, 0.04 wide) is no longer a
        // valid face for OpenCASCADE when its corners are rounded to a micron, as the chords of a model
        // that declare an uncertainty of 7e-3 would have them: the digits follow the placed corners.
        let options = fixed_time();
        let (outer, inner) = square_with_round_hole(20.0, 16, 6.0);
        let part = turned(
            &holed_prism(&outer, &inner, 0.0, 8.0),
            [0.3, -0.7, 1.1],
            [100.0, -50.0, 30.0],
        );
        let solid = prepare(&model_of(&part)).expect("a valid solid");
        let mut brep = solid.brep(true, true, true).expect("a B-rep");
        brep.exact_deviation = 5e-6;
        brep.deviation = 1.8e-3; // a chord that is that far from its surfaces
        let mut out = Vec::new();
        write_brep(&brep, &options, &mut out).unwrap();
        let file = StepFile::parse(&String::from_utf8(out).unwrap());
        assert_eq!(crate::step::same::uncertainty(&file), 7.2e-3);
        assert_eq!(
            most_decimals(&file),
            8,
            "the corners are as exact as before"
        );
        // Corners that are only known to a thousandth of a millimetre are written to 6 decimals, but
        // chords keep seven whatever the corners say.
        brep.exact_deviation = 1e-3;
        let mut out = Vec::new();
        write_brep(&brep, &options, &mut out).unwrap();
        let file = StepFile::parse(&String::from_utf8(out).unwrap());
        assert_eq!(
            most_decimals(&file),
            7,
            "seven decimals at least with chords"
        );
        brep.deviation = brep.exact_deviation;
        let mut out = Vec::new();
        write_brep(&brep, &options, &mut out).unwrap();
        let file = StepFile::parse(&String::from_utf8(out).unwrap());
        assert_eq!(most_decimals(&file), 6, "without chords the corners decide");
        // The corners that fitting moved onto the surfaces it found are the same: faces as thin as a
        // few microns exist beside them (a small part with tori, with fitting on, had a sliver 0.4 micron wide that
        // three decimals turned inside out), so a file made with fitting keeps seven decimals too.
        brep.fitted = true;
        let mut out = Vec::new();
        write_brep(&brep, &options, &mut out).unwrap();
        let file = StepFile::parse(&String::from_utf8(out).unwrap());
        assert_eq!(
            most_decimals(&file),
            7,
            "seven decimals at least with fitting"
        );
    }

    #[test]
    fn the_declared_uncertainty_covers_a_vertex_that_is_off_its_circle_or_its_curve() {
        use crate::testutil::pin_with_cross_hole;
        // A pin with a hole across it: circles and B-spline edges.
        let solid = prepare(&model_of(&pin_with_cross_hole(
            6.0, 30.0, 2.5, 15.0, 48, 64, true,
        )))
        .expect("a valid solid");
        let brep = solid.brep(true, true, true).expect("a B-rep");
        assert!(
            brep.curves
                .iter()
                .any(|c| matches!(c, Curve::Circle { .. }))
        );
        assert!(brep.curves.iter().any(|c| matches!(c, Curve::Spline(_))));
        let declared = |brep: &Brep| {
            let mut out = Vec::new();
            write_brep(brep, &fixed_time(), &mut out).unwrap();
            let file = StepFile::parse(&String::from_utf8(out).unwrap());
            crate::step::same::uncertainty(&file)
        };
        assert!(edge_mismatch(&brep) < 1e-9, "{}", edge_mismatch(&brep));
        assert_eq!(
            declared(&brep),
            MIN_UNCERTAINTY.max(UNCERTAINTY_MARGIN * brep.deviation)
        );

        // An end vertex of a circle moves 5e-4 away along the axis of its ring: the circle no longer
        // passes through it, and the file declares what covers that.
        let mut moved = brep;
        let circle = moved
            .curves
            .iter()
            .position(|c| matches!(c, Curve::Circle { .. }))
            .unwrap();
        let Curve::Circle { axis, .. } = moved.curves[circle] else {
            unreachable!()
        };
        let vertex = moved.edges[circle][0] as usize;
        moved.points[vertex] = std::array::from_fn(|i| moved.points[vertex][i] + 5e-4 * axis[i]);
        let mismatch = edge_mismatch(&moved);
        assert!((mismatch - 5e-4).abs() < 1e-9, "{mismatch}");
        let mut out = Vec::new();
        write_brep(&moved, &fixed_time(), &mut out).unwrap();
        let file = StepFile::parse(&String::from_utf8(out).unwrap());
        // the reader of the tests, with no leeway, measures the same mismatch in the file and finds
        // it below what the file declares
        let found = verify(&file);
        assert!(
            (found.edge_mismatch - mismatch).abs() < 1e-8,
            "{}",
            found.edge_mismatch
        );
        assert!(
            found.uncertainty >= UNCERTAINTY_MARGIN * mismatch * 0.999_999
                && found.edge_mismatch <= found.uncertainty,
            "{} against {mismatch}",
            found.uncertainty
        );
    }

    /// The models of the database (the folder `SOLIDIFY_MODELS`, `SOLIDIFY_MODEL` picks some): the uncertainty each
    /// declares, what it was before the vertices of circles and curves counted, and what the B-rep says.
    ///
    /// `SOLIDIFY_MODELS=FOLDER cargo test --release -p solidify-core declared_uncertainty_of_models
    /// -- --ignored --nocapture`
    #[test]
    #[ignore = "converts the models of the database"]
    fn declared_uncertainty_of_models() {
        println!(
            "{:<28} {:>12} {:>12} {:>12} {:>12}",
            "model", "deviation", "mismatch", "declared was", "declared now"
        );
        for path in crate::testutil::solids() {
            let model = crate::testutil::database_model(&path);
            let solid = prepare(&model).expect("a solid");
            let brep = solid.brep(true, true, true).expect("a B-rep");
            let (deviation, mismatch) = (brep.deviation, edge_mismatch(&brep));
            let was = MIN_UNCERTAINTY.max(UNCERTAINTY_MARGIN * deviation);
            let now = MIN_UNCERTAINTY.max(UNCERTAINTY_MARGIN * deviation.max(mismatch));
            let name = path.file_name().unwrap().to_string_lossy();
            println!("{name:<28} {deviation:>12.3e} {mismatch:>12.3e} {was:>12.3e} {now:>12.3e}");
        }
    }
}
