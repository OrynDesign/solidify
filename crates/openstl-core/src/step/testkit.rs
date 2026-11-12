//! A small STEP reader used by the tests to check the files the writer
//! produces, independently of the code that wrote them.
//!
//! It understands exactly the entities the writer emits, resolves every
//! reference, and rebuilds the geometry from the file: faces, loops, shared
//! edges, planes and the volume of the solid.

use std::collections::{HashMap, HashSet};

pub(crate) struct Entity {
    pub name: String,
    pub args: String,
}

pub(crate) struct StepFile {
    pub entities: HashMap<u64, Entity>,
}

impl StepFile {
    pub(crate) fn parse(text: &str) -> StepFile {
        assert!(
            text.starts_with("ISO-10303-21;\nHEADER;"),
            "not a STEP file"
        );
        assert!(text.ends_with("END-ISO-10303-21;\n"), "missing end of file");
        let data = text.split_once("DATA;").expect("DATA section").1;
        let data = data.split_once("ENDSEC;").expect("end of DATA").0;
        let mut entities = HashMap::new();
        // Entities may span lines; none of the text they hold contains `;`.
        for statement in data.split(';') {
            let statement = statement.trim();
            if statement.is_empty() {
                continue;
            }
            let (id, rest) = statement.split_once('=').expect("`#id=...` statement");
            let id: u64 = id
                .trim()
                .strip_prefix('#')
                .expect("`#`")
                .parse()
                .expect("id");
            let rest = rest.trim();
            let (name, args) = if rest.starts_with('(') {
                (String::new(), rest.to_string()) // complex entity
            } else {
                let at = rest.find('(').expect("arguments");
                (rest[..at].to_string(), rest[at..].to_string())
            };
            let previous = entities.insert(id, Entity { name, args });
            assert!(previous.is_none(), "entity #{id} is defined twice");
        }
        StepFile { entities }
    }

    pub(crate) fn ids_named(&self, name: &str) -> Vec<u64> {
        let mut ids: Vec<u64> = self
            .entities
            .iter()
            .filter(|(_, e)| e.name == name)
            .map(|(&id, _)| id)
            .collect();
        ids.sort_unstable();
        ids
    }

    fn args(&self, id: u64) -> &str {
        &self.entities[&id].args
    }

    fn refs_of(&self, id: u64) -> Vec<u64> {
        refs(self.args(id))
    }

    /// Coordinates of a `CARTESIAN_POINT` or components of a `DIRECTION`.
    fn triple(&self, id: u64) -> [f64; 3] {
        let args = self.args(id);
        let inner = &args[args.rfind('(').expect("tuple") + 1..];
        let inner = &inner[..inner.find(')').expect("end of tuple")];
        let numbers: Vec<f64> = inner
            .split(',')
            .map(|n| {
                n.trim()
                    .parse()
                    .unwrap_or_else(|_| panic!("bad number `{n}` in #{id}"))
            })
            .collect();
        numbers
            .try_into()
            .unwrap_or_else(|_| panic!("#{id} is not a triple"))
    }

    fn vertex_position(&self, vertex: u64) -> [f64; 3] {
        let point = self.refs_of(vertex)[0];
        self.triple(point)
    }
}

/// The `#n` references in `args`, skipping text inside quotes.
pub(crate) fn refs(args: &str) -> Vec<u64> {
    let bytes = args.as_bytes();
    let (mut out, mut i, mut in_text) = (Vec::new(), 0, false);
    while i < bytes.len() {
        match bytes[i] {
            b'\'' => in_text = !in_text, // `''` inside text toggles twice: still correct
            b'#' if !in_text => {
                let digits = bytes[i + 1..]
                    .iter()
                    .take_while(|b| b.is_ascii_digit())
                    .count();
                out.push(
                    args[i + 1..i + 1 + digits]
                        .parse()
                        .expect("reference number"),
                );
                i += digits;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// What [`verify`] found in a file.
#[derive(Debug)]
pub(crate) struct Verified {
    pub faces: usize,
    pub edges: usize,
    pub vertices: usize,
    pub solids: usize,
    /// Loops that are holes of a face.
    pub holes: usize,
    /// Volume enclosed by all the solids, rebuilt from the faces in the file.
    pub volume: f64,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

/// Checks the file as a CAD system would and rebuilds its geometry: every
/// reference resolves, every edge is shared by two faces that run along it in
/// opposite directions, every loop is closed and lies in its plane (the outer loop
/// turning the way the normal points, each hole the other way, no vertex used
/// twice), every face belongs to one shell, and the result encloses a volume.
/// Panics with a message otherwise.
pub(crate) fn verify(file: &StepFile) -> Verified {
    // The uncertainty the file declares: how far a vertex may lie from a plane.
    let uncertainty = {
        let measure = file.ids_named("UNCERTAINTY_MEASURE_WITH_UNIT");
        assert_eq!(measure.len(), 1, "one uncertainty expected");
        let args = file.args(measure[0]);
        let at = args.find("LENGTH_MEASURE(").expect("a length measure") + "LENGTH_MEASURE(".len();
        let text = &args[at..at + args[at..].find(')').expect("end of the measure")];
        text.parse::<f64>().expect("a number")
    };

    // Every reference points to an entity that exists.
    for (id, entity) in &file.entities {
        for target in refs(&entity.args) {
            assert!(
                file.entities.contains_key(&target),
                "#{id} refers to missing #{target}"
            );
        }
    }

    // Edges: geometry and use by faces.
    let mut uses: HashMap<u64, Vec<bool>> = HashMap::new();
    for id in file.ids_named("ORIENTED_EDGE") {
        let args = file.args(id);
        let target = file.refs_of(id);
        assert_eq!(target.len(), 1, "#{id}");
        uses.entry(target[0])
            .or_default()
            .push(args.ends_with(".T.)"));
    }
    let edge_curves = file.ids_named("EDGE_CURVE");
    for &edge in &edge_curves {
        let ways = uses.get(&edge).map_or(&[][..], Vec::as_slice);
        assert_eq!(
            ways.len(),
            2,
            "edge #{edge} must be used by exactly two faces"
        );
        assert_ne!(
            ways[0], ways[1],
            "edge #{edge} must be run in opposite directions"
        );

        let r = file.refs_of(edge);
        let (start, end) = (file.vertex_position(r[0]), file.vertex_position(r[1]));
        let line = file.refs_of(r[2]);
        assert_eq!(file.entities[&r[2]].name, "LINE");
        let origin = file.triple(line[0]);
        assert_eq!(
            origin, start,
            "edge #{edge}: the line must start at the start vertex"
        );
        let direction = file.triple(file.refs_of(line[1])[0]);
        assert!(
            (length(direction) - 1.0).abs() < 1e-9,
            "edge #{edge}: direction not unit"
        );
        let span = sub(end, start);
        let along = dot(span, direction);
        assert!(
            along > 0.0,
            "edge #{edge}: the line does not run to the end vertex"
        );
        let off_line = length(sub(span, direction.map(|d| d * along)));
        assert!(
            off_line <= 1e-9 * (1.0 + along),
            "edge #{edge}: end vertex not on the line"
        );
    }

    // No two vertices at the same place: the mesh was welded.
    let vertices = file.ids_named("VERTEX_POINT");
    let mut places = HashSet::new();
    for &v in &vertices {
        let p = file.vertex_position(v);
        assert!(places.insert(p.map(f64::to_bits)), "two vertices at {p:?}");
    }

    // Faces.
    let origin = file.vertex_position(vertices[0]);
    let faces = file.ids_named("ADVANCED_FACE");
    let mut volume = 0.0;
    let mut holes = 0;
    for &face in &faces {
        let r = file.refs_of(face);
        assert!(r.len() >= 2, "face #{face}: bounds and a surface");
        assert!(
            file.args(face).ends_with(".T.)"),
            "face #{face}: same sense expected"
        );
        let (surface, bounds) = r.split_last().expect("a face has a surface");
        assert_eq!(file.entities[surface].name, "PLANE");

        let placement = file.refs_of(*surface)[0];
        let placement_refs = file.refs_of(placement);
        let plane_point = sub(file.triple(placement_refs[0]), origin);
        let axis = file.triple(placement_refs[1]);
        assert!(
            (length(axis) - 1.0).abs() < 1e-9,
            "face #{face}: normal not unit"
        );
        let reference = file.triple(placement_refs[2]);
        assert!(
            dot(reference, axis).abs() < 1e-9,
            "face #{face}: reference not in the plane"
        );

        // A vertex belongs to one place of one loop of a face.
        let mut used = HashSet::new();
        let mut total = [0.0; 3];
        for (i, &bound) in bounds.iter().enumerate() {
            let expected = if i == 0 {
                "FACE_OUTER_BOUND"
            } else {
                "FACE_BOUND"
            };
            assert_eq!(
                file.entities[&bound].name, expected,
                "face #{face}: bound {i}"
            );
            assert!(file.args(bound).ends_with(".T.)"));
            let lp = file.refs_of(bound)[0];
            assert_eq!(file.entities[&lp].name, "EDGE_LOOP");

            // The loop as a closed chain of vertices.
            let mut corners = Vec::new();
            let mut chain: Vec<(u64, u64)> = Vec::new();
            for oriented in file.refs_of(lp) {
                let edge = file.refs_of(oriented)[0];
                let ends = file.refs_of(edge);
                let (from, to) = if file.args(oriented).ends_with(".T.)") {
                    (ends[0], ends[1])
                } else {
                    (ends[1], ends[0])
                };
                assert!(
                    used.insert(from),
                    "face #{face}: vertex #{from} is used twice by its loops"
                );
                corners.push(sub(file.vertex_position(from), origin));
                chain.push((from, to));
            }
            assert!(corners.len() >= 3, "face #{face}: a loop needs 3 edges");
            for k in 0..chain.len() {
                assert_eq!(
                    chain[k].1,
                    chain[(k + 1) % chain.len()].0,
                    "face #{face}: open loop"
                );
            }

            // The outer loop turns the way the normal points (right-hand rule);
            // a hole turns the other way. Every corner lies in the plane.
            let mut area = [0.0; 3];
            for k in 0..corners.len() {
                let c = cross(corners[k], corners[(k + 1) % corners.len()]);
                area = [area[0] + c[0], area[1] + c[1], area[2] + c[2]];
            }
            let along = dot(axis, area);
            if i == 0 {
                assert!(
                    along > length(area) * (1.0 - 1e-9),
                    "face #{face}: the plane's normal must follow the outer loop"
                );
            } else {
                assert!(
                    along < -length(area) * (1.0 - 1e-9),
                    "face #{face}: hole {i} must turn against the normal"
                );
                holes += 1;
            }
            let scale = corners.iter().map(|c| length(*c)).fold(1.0, f64::max);
            for corner in &corners {
                let off_plane = dot(sub(*corner, plane_point), axis).abs();
                assert!(
                    off_plane <= uncertainty.max(1e-9 * scale),
                    "face #{face}: a corner is {off_plane:e} off its plane (declared {uncertainty:e})"
                );
            }
            total = [total[0] + area[0], total[1] + area[1], total[2] + area[2]];
        }

        // Volume contribution: a third of the distance of the plane from the
        // origin times the area of the face (outer loop minus holes).
        volume += dot(axis, plane_point) * dot(axis, total) / 6.0;
    }

    // Shells and solids.
    let mut face_in_shell = HashSet::new();
    for shell in file.ids_named("CLOSED_SHELL") {
        for face in file.refs_of(shell) {
            assert_eq!(file.entities[&face].name, "ADVANCED_FACE");
            assert!(face_in_shell.insert(face), "face #{face} is in two shells");
        }
    }
    assert_eq!(
        face_in_shell.len(),
        faces.len(),
        "every face must belong to a shell"
    );
    let solids = file.ids_named("MANIFOLD_SOLID_BREP");
    let shells = file.ids_named("CLOSED_SHELL");
    assert_eq!(solids.len(), shells.len());
    let representation = file.ids_named("ADVANCED_BREP_SHAPE_REPRESENTATION");
    assert_eq!(representation.len(), 1);
    let items = file.refs_of(representation[0]);
    for solid in &solids {
        assert!(
            items.contains(solid),
            "solid #{solid} is not part of the representation"
        );
    }

    Verified {
        faces: faces.len(),
        edges: edge_curves.len(),
        vertices: vertices.len(),
        solids: solids.len(),
        holes,
        volume,
    }
}
