//! The faceted STEP writer.
//!
//! Every triangle becomes a planar face and neighbouring triangles share their
//! edge, so the faces close into a shell and the result is a real solid, not a
//! bag of polygons. The structure is the one CAD systems write for a part (AP214:
//! product, shape representation, `MANIFOLD_SOLID_BREP` over `ADVANCED_FACE`s on
//! `PLANE`s bounded by `EDGE_CURVE`s on `LINE`s), so other tools read it as an
//! ordinary solid they can measure and edit.
//!
//! Coordinates are written as the shortest decimal that identifies each `f32`
//! (see [`snap`]), and directions and lengths are derived from those exact
//! decimals, so the file is consistent with itself and keeps the model's
//! dimensions.
//!
//! Entity numbers are computed from indices instead of being kept in a table:
//! the file is streamed in one pass, however large the model.

use std::io::{self, Write};

use super::format::{snap, string, timestamp, write_derived, write_real};
use crate::solid::Solid;
use crate::unit::LengthUnit;
use crate::validate::{cross, norm, sub};

/// Uncertainty written into the file, in the file's length unit.
const UNCERTAINTY: &str = "1.E-07";
/// Entities of the fixed part of the file that do not depend on the unit.
const FIXED_ENTITIES: u64 = 20;
/// Extra entities that define the inch in terms of the millimetre.
const INCH_ENTITIES: u64 = 3;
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
}

impl Default for StepOptions {
    fn default() -> Self {
        Self {
            unit: LengthUnit::default(),
            name: "part".into(),
            file_name: "part.step".into(),
            created: None,
        }
    }
}

/// What was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepStats {
    /// Vertices.
    pub vertices: usize,
    /// Edges shared between faces.
    pub edges: usize,
    /// Faces (one per triangle).
    pub faces: usize,
    /// Separate solids.
    pub solids: usize,
    /// Size of the file in bytes.
    pub bytes: u64,
}

/// First entity number of every group of entities.
struct Ids {
    point: u64,
    vertex: u64,
    /// Four entities per edge: `EDGE_CURVE`, `LINE`, `VECTOR`, `DIRECTION`.
    edge: u64,
    /// Nine per face: face, bound, loop, three oriented edges, plane,
    /// placement, normal.
    face: u64,
    /// Two per solid: `CLOSED_SHELL`, `MANIFOLD_SOLID_BREP`.
    shell: u64,
}

impl Ids {
    fn new(unit: LengthUnit, vertices: u64, edges: u64, faces: u64) -> Self {
        let fixed = FIXED_ENTITIES
            + if unit == LengthUnit::Inch {
                INCH_ENTITIES
            } else {
                0
            };
        let point = fixed + 1;
        let vertex = point + vertices;
        let edge = vertex + vertices;
        let face = edge + 4 * edges;
        let shell = face + 9 * faces;
        Self {
            point,
            vertex,
            edge,
            face,
            shell,
        }
    }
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
    let mesh = &solid.mesh;
    let topology = &solid.topology;
    let (vertices, edges, faces) = (
        mesh.vertices.len() as u64,
        topology.edges.len() as u64,
        mesh.triangles.len() as u64,
    );
    let solids = topology.shells as u64;
    let ids = Ids::new(options.unit, vertices, edges, faces);
    let mut w = Counting {
        inner: out,
        bytes: 0,
    };

    // Coordinates as the exact decimals that are printed; everything derived
    // from them (directions, normals) uses these same values.
    let coords: Vec<[f64; 3]> = mesh.vertices.iter().map(|v| v.map(snap)).collect();

    write_header(&mut w, options)?;
    write_product(&mut w, options, &ids, solids)?;

    // Points and vertices.
    for (v, c) in coords.iter().enumerate() {
        write!(w, "#{}=CARTESIAN_POINT('',(", ids.point + v as u64)?;
        write_triple(&mut w, *c, write_real)?;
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

    // Edges: a line from the lower to the higher vertex, shared by two faces.
    for (e, &[low, high]) in topology.edges.iter().enumerate() {
        let id = ids.edge + 4 * e as u64;
        let (from, to) = (coords[low as usize], coords[high as usize]);
        let delta = sub(to, from);
        let length = norm(delta);
        if length <= 0.0 || !length.is_finite() {
            return Err(invalid(format!("edge {e} has no length")));
        }
        writeln!(
            w,
            "#{id}=EDGE_CURVE('',#{},#{},#{},.T.);",
            ids.vertex + u64::from(low),
            ids.vertex + u64::from(high),
            id + 1
        )?;
        writeln!(
            w,
            "#{}=LINE('',#{},#{});",
            id + 1,
            ids.point + u64::from(low),
            id + 2
        )?;
        writeln!(w, "#{}=VECTOR('',#{},1.);", id + 2, id + 3)?;
        write!(w, "#{}=DIRECTION('',(", id + 3)?;
        write_triple(&mut w, delta.map(|x| x / length), write_derived)?;
        w.write_all(b"));\n")?;
    }

    // Faces: one plane per triangle, its normal pointing out of the solid.
    for (t, &[a, b, c]) in mesh.triangles.iter().enumerate() {
        let id = ids.face + 9 * t as u64;
        let [pa, pb, pc] = [a, b, c].map(|i| coords[i as usize]);
        let normal = cross(sub(pb, pa), sub(pc, pa));
        let length = norm(normal);
        if length <= 0.0 || !length.is_finite() {
            return Err(invalid(format!("triangle {t} has no area")));
        }
        let sides = topology.sides[t];
        let edge_curve = |side: usize| ids.edge + 4 * u64::from(sides[side].0);
        let way = |side: usize| if sides[side].1 { ".T." } else { ".F." };

        writeln!(w, "#{id}=ADVANCED_FACE('',(#{}),#{},.T.);", id + 1, id + 6)?;
        writeln!(w, "#{}=FACE_OUTER_BOUND('',#{},.T.);", id + 1, id + 2)?;
        writeln!(
            w,
            "#{}=EDGE_LOOP('',(#{},#{},#{}));",
            id + 2,
            id + 3,
            id + 4,
            id + 5
        )?;
        for side in 0..3 {
            writeln!(
                w,
                "#{}=ORIENTED_EDGE('',*,*,#{},{});",
                id + 3 + side as u64,
                edge_curve(side),
                way(side)
            )?;
        }
        writeln!(w, "#{}=PLANE('',#{});", id + 6, id + 7)?;
        // The plane's reference direction is the direction of the first edge,
        // which lies in the plane.
        writeln!(
            w,
            "#{}=AXIS2_PLACEMENT_3D('',#{},#{},#{});",
            id + 7,
            ids.point + u64::from(a),
            id + 8,
            edge_curve(0) + 3
        )?;
        write!(w, "#{}=DIRECTION('',(", id + 8)?;
        write_triple(&mut w, normal.map(|x| x / length), write_derived)?;
        w.write_all(b"));\n")?;
    }

    // One closed shell, and one solid, per separate piece of the model.
    let mut faces_of_shell: Vec<Vec<u64>> = vec![Vec::new(); topology.shells];
    for (t, &shell) in topology.shell_of.iter().enumerate() {
        faces_of_shell[shell as usize].push(ids.face + 9 * t as u64);
    }
    for (s, face_ids) in faces_of_shell.iter().enumerate() {
        let shell_id = ids.shell + 2 * s as u64;
        write!(w, "#{shell_id}=CLOSED_SHELL('',(")?;
        write_references(&mut w, face_ids.iter().copied())?;
        w.write_all(b"));\n")?;
        writeln!(
            w,
            "#{}=MANIFOLD_SOLID_BREP({},#{shell_id});",
            shell_id + 1,
            string(&options.name)
        )?;
    }

    w.write_all(b"ENDSEC;\nEND-ISO-10303-21;\n")?;
    w.flush()?;
    Ok(StepStats {
        vertices: mesh.vertices.len(),
        edges: topology.edges.len(),
        faces: mesh.triangles.len(),
        solids: topology.shells,
        bytes: w.bytes,
    })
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
         FILE_DESCRIPTION(('Solid made of planar faces, converted from a triangle mesh'),'2;1');\n\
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
    ids: &Ids,
    solids: u64,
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
    for s in 0..solids {
        write!(w, ",#{}", ids.shell + 2 * s + 1)?;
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
        LengthUnit::Millimetre => writeln!(
            w,
            "#17=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.));"
        )?,
        LengthUnit::Centimetre => writeln!(
            w,
            "#17=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.CENTI.,.METRE.));"
        )?,
        LengthUnit::Metre => writeln!(w, "#17=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT($,.METRE.));")?,
        LengthUnit::Inch => {
            // The inch is defined as 25.4 millimetres.
            writeln!(
                w,
                "#17=(CONVERSION_BASED_UNIT('INCH',#21) LENGTH_UNIT() NAMED_UNIT(#22));"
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
        "#20=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE({UNCERTAINTY}),#17,"
    )?;
    writeln!(w, "  'distance_accuracy_value','confusion accuracy');")?;
    if options.unit == LengthUnit::Inch {
        writeln!(w, "#21=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#23);")?;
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
    use crate::testutil::{cube, model_of, unit_cube, uv_sphere};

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

    #[test]
    fn a_cube_is_written_as_a_closed_solid() {
        let (text, stats) = write(&unit_cube(), &fixed_time());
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
    fn every_unit_is_declared_and_the_file_stays_consistent() {
        let expectations = [
            (LengthUnit::Millimetre, "SI_UNIT(.MILLI.,.METRE.)"),
            (LengthUnit::Centimetre, "SI_UNIT(.CENTI.,.METRE.)"),
            (LengthUnit::Metre, "SI_UNIT($,.METRE.)"),
            (LengthUnit::Inch, "CONVERSION_BASED_UNIT('INCH',#21)"),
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
    fn a_sphere_keeps_its_volume_and_long_lists_wrap() {
        let triangles = uv_sphere(24, 36, 10.0);
        let expected = analyze(&model_of(&triangles).mesh).signed_volume;
        let (text, stats) = write(&triangles, &fixed_time());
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
    fn several_pieces_become_several_solids() {
        let mut triangles = cube([0.0; 3], 1.0, false);
        triangles.extend(cube([5.0, 0.0, 0.0], 2.0, false));
        let (text, stats) = write(&triangles, &fixed_time());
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
}
