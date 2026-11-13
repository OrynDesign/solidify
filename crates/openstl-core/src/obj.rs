//! OBJ reader (Wavefront): polygon meshes as text.
//!
//! OBJ is what many CAD systems, 3D scanners, photogrammetry programs and
//! modelling tools write when they have nothing more specific to say. The format
//! is a list of statements, one per line, and openSTL reads three of them:
//!
//! - `v x y z` a vertex (a fourth number, a weight, and the `r g b` colour that
//!   some exporters add are read past);
//! - `f a b c ...` a face of three or more corners. A corner is `v`, `v/vt`,
//!   `v//vn` or `v/vt/vn`; only the vertex counts. Indices start at 1, and a
//!   negative one counts back from the last vertex defined so far. Faces with
//!   more than three corners (quads, and polygons that are not convex) are cut
//!   into triangles that keep every corner, so that neighbouring faces still
//!   share their edges;
//! - `o name` an object. A file that places faces in more than one object is
//!   refused with the number found, never merged. Groups (`g`), smoothing groups,
//!   materials (`usemtl`, `mtllib`), normals, texture coordinates, lines and
//!   points do not matter and are skipped; free-form surfaces (`surf`) would
//!   change the solid and are refused by name.
//!
//! An OBJ has no unit, no up axis and no promise that its mesh is closed or
//! consistently oriented: the checks of the library say what is wrong with it.
//! Positions are read as `f32`, like the rest of openSTL, and equal positions
//! become one vertex however many `v` lines repeat them (a vertex is often written
//! once for every normal or texture coordinate it has).

use std::fs;
use std::path::Path;

use crate::{Error, InputFormat, Mesh, MeshBuilder, Result, Warning};

const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];
/// How far into the file a zero byte is looked for: text has none, an object file
/// (the other thing that is called `.obj`) and any binary data has.
const SNIFF_LEN: usize = 4096;
/// The most corners a face may have. Cutting a polygon into triangles takes time
/// that grows with the square of it (and the cube, for a spiky one).
const MAX_CORNERS: usize = 1000;
/// Largest triangle count whose corners still fit `u32` vertex indices.
const MAX_TRIANGLES: usize = (u32::MAX / 3) as usize;

/// Result of reading an OBJ file.
#[derive(Debug)]
pub struct ParsedObj {
    /// Triangles with welded vertices.
    pub mesh: Mesh,
    /// Non-fatal oddities found while reading.
    pub warnings: Vec<Warning>,
}

/// Reads and parses the OBJ file at `path`.
pub fn read_file(path: &Path) -> Result<ParsedObj> {
    let bytes = fs::read(path).map_err(|e| Error::io(path, e))?;
    parse(&bytes)
}

fn invalid(detail: impl Into<String>) -> Error {
    Error::invalid(InputFormat::Obj, detail)
}

/// Parses OBJ data held in memory.
pub fn parse(bytes: &[u8]) -> Result<ParsedObj> {
    let bytes = bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes);
    if bytes[..bytes.len().min(SNIFF_LEN)].contains(&0) {
        return Err(invalid("this is binary data, not the text of an OBJ"));
    }
    // Lines end with `\n` (`\r\n` too: the `\r` is white space). Old Macintosh
    // files end them with a bare `\r`.
    let separator = if bytes.contains(&b'\n') { b'\n' } else { b'\r' };

    let mut reader = Reader::default();
    let mut lines = bytes.split(|&b| b == separator);
    let mut line_no = 0;
    // The lines of a statement that continues over several, joined.
    let mut joined: Vec<u8> = Vec::new();
    while let Some(first) = lines.next() {
        line_no += 1;
        let start = line_no;
        if !continues(first) {
            reader.statement(first, start)?;
            continue;
        }
        joined.clear();
        joined.extend_from_slice(without_backslash(first));
        for next in lines.by_ref() {
            line_no += 1;
            joined.push(b' ');
            if continues(next) {
                joined.extend_from_slice(without_backslash(next));
            } else {
                joined.extend_from_slice(next);
                break;
            }
        }
        reader.statement(&joined, start)?;
    }
    reader.finish()
}

/// Whether the line ends with the backslash that joins it to the next one.
fn continues(line: &[u8]) -> bool {
    line.trim_ascii_end().last() == Some(&b'\\')
}

fn without_backslash(line: &[u8]) -> &[u8] {
    let line = line.trim_ascii_end();
    &line[..line.len() - 1]
}

/// What has been read so far.
#[derive(Default)]
struct Reader {
    positions: Vec<[f32; 3]>,
    builder: MeshBuilder,
    triangles: usize,
    /// Objects (`o` blocks, or what comes before the first one) that have faces.
    objects: usize,
    /// Whether the current block has had a face yet.
    faces_in_block: bool,
    // Scratch space, kept between faces.
    corners: Vec<usize>,
    polygon: Vec<[f32; 3]>,
    cutter: Cutter,
    cut: Vec<[usize; 3]>,
}

impl Reader {
    fn statement(&mut self, line: &[u8], line_no: usize) -> Result<()> {
        let mut words = line
            .split(u8::is_ascii_whitespace)
            .filter(|word| !word.is_empty())
            // A comment may follow a statement on its line.
            .take_while(|word| word[0] != b'#');
        let Some(keyword) = words.next() else {
            return Ok(());
        };
        match keyword {
            b"v" => self.vertex(words, line_no),
            b"f" => self.face(words, line_no),
            b"o" => {
                self.faces_in_block = false;
                Ok(())
            }
            b"surf" => Err(Error::UnsupportedFeature {
                format: InputFormat::Obj,
                feature: format!("a free-form surface (line {line_no})"),
            }),
            _ => Ok(()),
        }
    }

    fn vertex<'a>(
        &mut self,
        mut words: impl Iterator<Item = &'a [u8]>,
        line_no: usize,
    ) -> Result<()> {
        let mut position = [0f32; 3];
        for slot in &mut position {
            let word = words.next().ok_or_else(|| {
                invalid(format!("line {line_no}: a vertex needs three coordinates"))
            })?;
            *slot = number(word, line_no)?;
        }
        if self.positions.len() >= u32::MAX as usize {
            return Err(invalid("more vertices than openSTL can index"));
        }
        self.positions.push(position);
        Ok(())
    }

    fn face<'a>(&mut self, words: impl Iterator<Item = &'a [u8]>, line_no: usize) -> Result<()> {
        self.corners.clear();
        let defined = self.positions.len() as i64;
        for word in words {
            if self.corners.len() == MAX_CORNERS {
                return Err(invalid(format!(
                    "line {line_no}: a face with more than {MAX_CORNERS} corners"
                )));
            }
            // `v`, `v/vt`, `v//vn` or `v/vt/vn`: only the first part is a vertex.
            let vertex = word.split(|&b| b == b'/').next().unwrap_or(word);
            let index = whole(vertex).ok_or_else(|| {
                invalid(format!(
                    "line {line_no}: `{}` is not a vertex index",
                    String::from_utf8_lossy(vertex)
                ))
            })?;
            let at = match index {
                0 => {
                    return Err(invalid(format!(
                        "line {line_no}: vertex 0 does not exist (the first one is 1)"
                    )));
                }
                1.. => index - 1,
                _ => defined + index,
            };
            if at < 0 || at >= defined {
                return Err(invalid(format!(
                    "line {line_no}: the face refers to vertex {index}, but {defined} are defined so far"
                )));
            }
            self.corners.push(at as usize);
        }
        if self.corners.len() < 3 {
            return Err(invalid(format!(
                "line {line_no}: a face needs at least three corners"
            )));
        }

        if !self.faces_in_block {
            self.faces_in_block = true;
            self.objects += 1;
        }
        if self.corners.len() == 3 {
            self.triangle(self.corners[0], self.corners[1], self.corners[2])?;
        } else {
            self.polygon.clear();
            self.polygon
                .extend(self.corners.iter().map(|&c| self.positions[c]));
            self.cutter.cut(&self.polygon, &mut self.cut);
            for k in 0..self.cut.len() {
                let [a, b, c] = self.cut[k];
                self.triangle(self.corners[a], self.corners[b], self.corners[c])?;
            }
        }
        Ok(())
    }

    fn triangle(&mut self, a: usize, b: usize, c: usize) -> Result<()> {
        self.triangles += 1;
        if self.triangles > MAX_TRIANGLES {
            return Err(invalid("more triangles than openSTL can index"));
        }
        self.builder
            .push_triangle([self.positions[a], self.positions[b], self.positions[c]]);
        Ok(())
    }

    fn finish(self) -> Result<ParsedObj> {
        match self.objects {
            0 => Err(invalid("the file contains no triangles")),
            1 => Ok(ParsedObj {
                mesh: self.builder.finish(),
                warnings: Vec::new(),
            }),
            found => Err(Error::SeveralObjects {
                format: InputFormat::Obj,
                found,
            }),
        }
    }
}

/// A coordinate. Anything that is not a finite number is refused.
fn number(word: &[u8], line_no: usize) -> Result<f32> {
    let text = std::str::from_utf8(word).unwrap_or("?");
    match text.parse::<f32>() {
        Ok(value) if value.is_finite() => Ok(value),
        _ => Err(invalid(format!(
            "line {line_no}: `{}` is not a finite number",
            String::from_utf8_lossy(word)
        ))),
    }
}

/// A whole number with an optional sign, as a face corner is written.
fn whole(word: &[u8]) -> Option<i64> {
    let (negative, digits) = match word.first()? {
        b'-' => (true, &word[1..]),
        b'+' => (false, &word[1..]),
        _ => (false, word),
    };
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut value: i64 = 0;
    for &digit in digits {
        value = value
            .checked_mul(10)?
            .checked_add(i64::from(digit - b'0'))?;
    }
    Some(if negative { -value } else { value })
}

/// Cuts polygons into triangles by clipping ears.
///
/// The polygon is projected on the plane it lies in (the one that its Newell
/// normal is most nearly perpendicular to, so the projection is never edge-on) and
/// ears are clipped one at a time: a corner that turns the way the polygon turns,
/// whose triangle holds no other corner. That cuts a concave polygon correctly. It
/// also keeps every corner of the polygon as a corner of a triangle, which a
/// closed mesh needs: a corner that is dropped from one face is still a corner of
/// its neighbour, and the edge between them would be open.
///
/// A polygon that is degenerate (all its corners on a line, or twisted so that no
/// ear exists) is cut as a fan instead, whose zero-area triangles the conversion
/// reports and leaves out.
#[derive(Default)]
struct Cutter {
    flat: Vec<[f64; 2]>,
    ring: Vec<usize>,
}

fn cross(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

impl Cutter {
    /// The triangles of `polygon` (three corners or more), as indices into it, in
    /// `out`, wound like the polygon.
    fn cut(&mut self, polygon: &[[f32; 3]], out: &mut Vec<[usize; 3]>) {
        out.clear();
        let n = polygon.len();
        if n == 3 {
            out.push([0, 1, 2]);
            return;
        }
        // Newell's normal of the polygon, and the axis it points along most.
        let mut normal = [0f64; 3];
        for i in 0..n {
            let a = polygon[i].map(f64::from);
            let b = polygon[(i + 1) % n].map(f64::from);
            normal[0] += (a[1] - b[1]) * (a[2] + b[2]);
            normal[1] += (a[2] - b[2]) * (a[0] + b[0]);
            normal[2] += (a[0] - b[0]) * (a[1] + b[1]);
        }
        let axis = (0..3)
            .max_by(|&i, &j| normal[i].abs().total_cmp(&normal[j].abs()))
            .unwrap_or(2);
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        self.flat.clear();
        self.flat
            .extend(polygon.iter().map(|p| [f64::from(p[u]), f64::from(p[v])]));
        // Twice the signed area: which way the polygon turns in the projection.
        let area: f64 = (0..n)
            .map(|i| {
                let (a, b) = (self.flat[i], self.flat[(i + 1) % n]);
                a[0] * b[1] - a[1] * b[0]
            })
            .sum();
        let turn = if area >= 0.0 { 1.0 } else { -1.0 };

        self.ring.clear();
        self.ring.extend(0..n);
        // A convex quad can be cut along either diagonal. The shorter one is used (a
        // quad that is not quite flat then folds along its shorter diagonal, as
        // modelling programs cut it), whichever corner the file starts at.
        let mut first = 0;
        if n == 4 && self.is_ear(0, turn) && self.is_ear(1, turn) {
            let length = |a: usize, b: usize| -> f64 {
                (0..3)
                    .map(|c| (f64::from(polygon[a][c]) - f64::from(polygon[b][c])).powi(2))
                    .sum()
            };
            // Clipping the corner 0 leaves the diagonal 1-3, clipping 1 leaves 0-2.
            if length(0, 2) < length(1, 3) {
                first = 1;
            }
        }
        while self.ring.len() > 3 {
            let m = self.ring.len();
            let Some(k) = (0..m)
                .map(|i| (i + first) % m)
                .find(|&k| self.is_ear(k, turn))
            else {
                break;
            };
            first = 0;
            let m = self.ring.len();
            out.push([
                self.ring[(k + m - 1) % m],
                self.ring[k],
                self.ring[(k + 1) % m],
            ]);
            self.ring.remove(k);
        }
        // What is left is a triangle, or a polygon without an ear: a fan.
        for k in 1..self.ring.len() - 1 {
            out.push([self.ring[0], self.ring[k], self.ring[k + 1]]);
        }
    }

    /// Whether the corner at position `k` of the ring is an ear.
    fn is_ear(&self, k: usize, turn: f64) -> bool {
        let m = self.ring.len();
        let (i, j, l) = (
            self.ring[(k + m - 1) % m],
            self.ring[k],
            self.ring[(k + 1) % m],
        );
        let (a, b, c) = (self.flat[i], self.flat[j], self.flat[l]);
        if cross(a, b, c) * turn <= 0.0 {
            return false; // a reflex corner, or three corners on a line
        }
        // No other corner may lie in the triangle (on its border counts); a corner
        // at the same place as one of the three does not.
        self.ring.iter().all(|&o| {
            if o == i || o == j || o == l {
                return true;
            }
            let p = self.flat[o];
            if p == a || p == b || p == c {
                return true;
            }
            let inside = cross(a, b, p) * turn >= 0.0
                && cross(b, c, p) * turn >= 0.0
                && cross(c, a, p) * turn >= 0.0;
            !inside
        })
    }
}

#[cfg(test)]
mod tests;
