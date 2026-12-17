// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The XML of a 3MF package: a model part (`3D/3dmodel.model` and the parts that
//! the production extension points to) and the relationships of the package.
//!
//! The model part is read as a stream of events, never as a tree, so a model of
//! millions of triangles needs memory for its numbers and nothing else. The
//! reader keeps only what a conversion needs: the unit, the objects (a mesh, or
//! components that place other objects) and the items of the build. Colours,
//! materials, metadata, thumbnails and the elements of extensions that
//! are not required are read past; the names and part numbers of the objects are kept.
//!
//! Hostile input is expected: DOCTYPE declarations are refused (nothing is ever
//! expanded), nesting and element size are limited, and the number of vertices
//! and triangles is counted against a budget shared by every part of the file.

use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, Read};

use quick_xml::events::attributes::Attribute;
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use crate::objects::kept_name;
use crate::{Error, InputFormat, LengthUnit, Result};

/// The most vertices of all the parts of a package together.
pub(super) const MAX_VERTICES: usize = 30_000_000;
/// The most triangles of all the parts of a package together.
pub(super) const MAX_TRIANGLES: usize = 30_000_000;
/// The most objects, components and build items of all the parts together (each).
pub(super) const MAX_RECORDS: usize = 1_000_000;
/// The most events of the XML (a tag, a text, a comment each) of all the parts together.
/// Everything that the limits above allow, in a file with a line to every element, comes to
/// 190 million; a few hundred kilobytes of ZIP can inflate to billions of `<a/>`, which are
/// cheap in memory and slow to read (5 million events a second).
pub(super) const MAX_EVENTS: usize = 250_000_000;
/// The deepest nesting of elements that is read.
const MAX_DEPTH: usize = 64;
/// The largest single piece of XML (a tag with its attributes, a text, a comment).
const MAX_EVENT_BYTES: usize = 16 << 20;

const PRODUCTION: &str = "http://schemas.microsoft.com/3dmanufacturing/production/2015/06";
const MATERIALS: &str = "http://schemas.microsoft.com/3dmanufacturing/material/2015/02";
const TRIANGLE_SETS: &str = "http://schemas.microsoft.com/3dmanufacturing/trianglesets/2021/07";

/// An affine transform as 3MF writes it: twelve numbers, the rows
/// `m00 m01 m02`, `m10 m11 m12`, `m20 m21 m22`, `m30 m31 m32` of a 4x4 matrix whose
/// last column is `0 0 0 1`, applied to a row vector `[x y z 1]`.
pub(super) type Transform = [f64; 12];

pub(super) const IDENTITY: Transform = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];

/// Where `t` takes the point `p`.
pub(super) fn apply(t: &Transform, p: [f64; 3]) -> [f64; 3] {
    [
        p[0] * t[0] + p[1] * t[3] + p[2] * t[6] + t[9],
        p[0] * t[1] + p[1] * t[4] + p[2] * t[7] + t[10],
        p[0] * t[2] + p[1] * t[5] + p[2] * t[8] + t[11],
    ]
}

/// The transform that does `first` and then `second`.
pub(super) fn then(first: &Transform, second: &Transform) -> Transform {
    let mut out = [0.0; 12];
    for row in 0..4 {
        for col in 0..3 {
            let mut sum = 0.0;
            for k in 0..3 {
                sum += first[3 * row + k] * second[3 * k + col];
            }
            if row == 3 {
                sum += second[9 + col];
            }
            out[3 * row + col] = sum;
        }
    }
    out
}

/// The determinant of the linear part: negative when the transform is a mirror.
pub(super) fn determinant(t: &Transform) -> f64 {
    t[0] * (t[4] * t[8] - t[5] * t[7]) - t[1] * (t[3] * t[8] - t[5] * t[6])
        + t[2] * (t[3] * t[7] - t[4] * t[6])
}

/// A mesh as the file gives it, with its numbers as written.
#[derive(Debug, Default)]
pub(super) struct MeshData {
    pub vertices: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

/// One use of an object inside another.
#[derive(Debug, Clone)]
pub(super) struct Component {
    pub object: u32,
    /// The model part that holds the object, when it is not this one (production
    /// extension).
    pub path: Option<String>,
    pub transform: Transform,
}

#[derive(Debug)]
pub(super) enum Content {
    /// Neither a mesh nor components (an object of an extension, such as a slice
    /// stack, that this reader does not read).
    Nothing,
    Mesh(MeshData),
    Components(Vec<Component>),
}

#[derive(Debug)]
pub(super) struct Object {
    /// Whether it is of type `model`, the only kind that is part of the result.
    pub is_model: bool,
    pub content: Content,
    /// The `name` and the `partnumber` of the object, when it has them.
    pub name: Option<String>,
    pub partnumber: Option<String>,
}

/// An entry of `<build>`: an object placed in the world.
#[derive(Debug)]
pub(super) struct Item {
    pub object: u32,
    pub path: Option<String>,
    pub transform: Transform,
    /// Whether the item is meant to be printed: the `printable` attribute, which is true when
    /// it is not there. A slicer marks what it keeps on the plate but does not print as `0`.
    pub printable: bool,
    /// The `partnumber` of the item, when it has one.
    pub partnumber: Option<String>,
}

/// What was read from one model part.
#[derive(Debug)]
pub(super) struct Part {
    pub unit: LengthUnit,
    pub objects: HashMap<u32, Object>,
    pub items: Vec<Item>,
}

/// How many vertices, triangles, objects, components, build items and events of XML all
/// the parts read so far hold.
#[derive(Debug, Default)]
pub(super) struct Budget {
    pub vertices: usize,
    pub triangles: usize,
    pub objects: usize,
    pub components: usize,
    pub items: usize,
    pub events: usize,
}

impl Budget {
    /// Counts one more of something that is limited to [`MAX_RECORDS`].
    fn record(count: &mut usize, what: &str) -> Result<()> {
        *count += 1;
        if *count > MAX_RECORDS {
            return Err(invalid(format!(
                "more than {MAX_RECORDS} {what}: too many for Solidify"
            )));
        }
        Ok(())
    }
}

fn invalid(detail: impl Into<String>) -> Error {
    Error::invalid(InputFormat::ThreeMf, detail)
}

fn xml_error(error: impl std::fmt::Display) -> Error {
    invalid(format!("the XML is not valid: {error}"))
}

/// A reader that gives up when one XML event is longer than [`MAX_EVENT_BYTES`].
///
/// The XML reader collects an event (a tag, a text) in one buffer, however long
/// it is; a file that opens a tag and never closes it would make that buffer as
/// large as the whole file. The parsing loop calls [`Guard::next_event`] before
/// every event, and the bytes handed over since then are counted.
pub(super) struct Guard<R> {
    inner: R,
    taken: usize,
}

impl<R> Guard<R> {
    pub(super) fn new(inner: R) -> Self {
        Self { inner, taken: 0 }
    }

    fn next_event(&mut self) {
        self.taken = 0;
    }
}

impl<R: Read> Read for Guard<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.inner.read(out)
    }
}

impl<R: BufRead> BufRead for Guard<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.taken > MAX_EVENT_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "an element or a text is larger than 16 MiB",
            ));
        }
        self.inner.fill_buf()
    }

    fn consume(&mut self, amount: usize) {
        self.taken += amount;
        self.inner.consume(amount);
    }
}

/// What the element on the stack is, for the elements that matter.
#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Model,
    Resources,
    Object,
    Mesh,
    Vertices,
    Triangles,
    Components,
    Build,
    /// Anything else, and everything inside it.
    Other,
}

/// The unit that a 3MF unit name stands for.
fn unit_named(name: &str) -> Option<LengthUnit> {
    Some(match name {
        "micron" => LengthUnit::Micrometre,
        "millimeter" => LengthUnit::Millimetre,
        "centimeter" => LengthUnit::Centimetre,
        "meter" => LengthUnit::Metre,
        "inch" => LengthUnit::Inch,
        "foot" => LengthUnit::Foot,
        _ => return None,
    })
}

fn text(value: &[u8]) -> Result<&str> {
    std::str::from_utf8(value).map_err(|_| invalid("an attribute is not valid UTF-8"))
}

fn number(value: &[u8]) -> Result<f64> {
    let text = text(value)?;
    match text.trim().parse::<f64>() {
        Ok(n) if n.is_finite() => Ok(n),
        _ => Err(invalid(format!("`{text}` is not a finite number"))),
    }
}

/// A non-negative whole number such as a vertex index (digits only, no sign).
fn index(value: &[u8]) -> Result<u32> {
    let trimmed = value.trim_ascii();
    if trimmed.is_empty() || !trimmed.iter().all(u8::is_ascii_digit) {
        return Err(invalid(format!(
            "`{}` is not an index",
            String::from_utf8_lossy(value)
        )));
    }
    let mut n: u32 = 0;
    for &digit in trimmed {
        n = n
            .checked_mul(10)
            .and_then(|n| n.checked_add(u32::from(digit - b'0')))
            .ok_or_else(|| {
                invalid(format!(
                    "`{}` is too large for an index",
                    String::from_utf8_lossy(value)
                ))
            })?;
    }
    Ok(n)
}

fn transform(value: &[u8]) -> Result<Transform> {
    let text = text(value)?;
    let mut out = [0.0; 12];
    let mut words = text.split_ascii_whitespace();
    for slot in &mut out {
        let word = words
            .next()
            .ok_or_else(|| invalid(format!("the transform `{text}` has fewer than 12 numbers")))?;
        *slot = number(word.as_bytes())?;
    }
    if words.next().is_some() {
        return Err(invalid(format!(
            "the transform `{text}` has more than 12 numbers"
        )));
    }
    Ok(out)
}

/// Whether a boolean attribute of 3MF says no (`false` or `0`; anything else, and an empty value,
/// is yes: the attributes that are read this way default to true).
fn is_false(value: &[u8]) -> bool {
    let value = value.trim_ascii();
    value == b"0" || value.eq_ignore_ascii_case(b"false")
}

/// What a name of a required extension says, for the message.
fn describe_extension(uri: &str) -> String {
    let known = [
        ("beamlattice", "the beam lattice extension"),
        ("slice", "the slice extension"),
        ("booleanoperations", "the boolean operations extension"),
        ("volumetric", "the volumetric extension"),
        ("displacement", "the displacement extension"),
        ("securecontent", "the secure content extension (encryption)"),
        ("toolpath", "the toolpath extension"),
    ];
    for (key, name) in known {
        if uri.contains(key) {
            return format!("{name} (`{uri}`) as a required extension");
        }
    }
    format!("the required extension `{uri}`")
}

/// Reads one model part from `source`, adding what it holds to `budget`.
pub(super) fn read_part<R: BufRead>(source: R, budget: &mut Budget) -> Result<Part> {
    let mut reader = Reader::from_reader(Guard::new(source));
    {
        let config = reader.config_mut();
        config.expand_empty_elements = true;
        config.check_end_names = true;
    }
    let mut buf = Vec::new();
    let mut stack: Vec<Scope> = Vec::new();
    let mut part = Part {
        unit: LengthUnit::Millimetre,
        objects: HashMap::new(),
        items: Vec::new(),
    };
    // The prefixes that the root element binds to the production extension.
    let mut production: HashSet<String> = HashSet::new();
    let mut seen_root = false;
    let mut current: Option<(u32, Object)> = None;
    let mut mesh = MeshData::default();
    let mut components: Vec<Component> = Vec::new();

    loop {
        reader.get_mut().next_event();
        let event = reader.read_event_into(&mut buf).map_err(xml_error)?;
        budget.events += 1;
        if budget.events > MAX_EVENTS {
            return Err(invalid(format!(
                "more than {MAX_EVENTS} tags, texts and comments: too many for Solidify"
            )));
        }
        match event {
            Event::Start(e) => {
                if stack.len() >= MAX_DEPTH {
                    return Err(invalid("the XML is nested too deeply"));
                }
                let name = e.local_name();
                let name = name.as_ref();
                let scope = match stack.last() {
                    None => {
                        if seen_root {
                            return Err(invalid("the XML has more than one root element"));
                        }
                        if name != b"model" {
                            return Err(invalid(format!(
                                "the root element is `{}`, not `model`",
                                String::from_utf8_lossy(name)
                            )));
                        }
                        seen_root = true;
                        read_model_element(&e, &mut part, &mut production)?;
                        Scope::Model
                    }
                    Some(Scope::Model) => match name {
                        b"resources" => Scope::Resources,
                        b"build" => Scope::Build,
                        _ => Scope::Other,
                    },
                    Some(Scope::Resources) if name == b"object" => {
                        let mut id = None;
                        let mut is_model = true;
                        let (mut name, mut partnumber) = (None, None);
                        for attribute in e.attributes().with_checks(false) {
                            let attribute = attribute.map_err(xml_error)?;
                            match attribute.key.as_ref() {
                                b"id" => id = Some(index(&attribute.value)?),
                                b"type" => is_model = attribute.value.as_ref() == b"model",
                                b"name" => name = kept_name(&value_of(&attribute)?),
                                b"partnumber" => partnumber = kept_name(&value_of(&attribute)?),
                                _ => {}
                            }
                        }
                        let id = id
                            .filter(|&id| id != 0)
                            .ok_or_else(|| invalid("an object has no valid `id`"))?;
                        Budget::record(&mut budget.objects, "objects")?;
                        current = Some((
                            id,
                            Object {
                                is_model,
                                content: Content::Nothing,
                                name,
                                partnumber,
                            },
                        ));
                        Scope::Object
                    }
                    Some(Scope::Object) => match name {
                        b"mesh" => {
                            mesh = MeshData::default();
                            Scope::Mesh
                        }
                        b"components" => {
                            components = Vec::new();
                            Scope::Components
                        }
                        _ => Scope::Other,
                    },
                    Some(Scope::Mesh) => match name {
                        b"vertices" => Scope::Vertices,
                        b"triangles" => Scope::Triangles,
                        _ => Scope::Other,
                    },
                    Some(Scope::Vertices) if name == b"vertex" => {
                        let (mut x, mut y, mut z) = (None, None, None);
                        for attribute in e.attributes().with_checks(false) {
                            let attribute = attribute.map_err(xml_error)?;
                            match attribute.key.as_ref() {
                                b"x" => x = Some(number(&attribute.value)?),
                                b"y" => y = Some(number(&attribute.value)?),
                                b"z" => z = Some(number(&attribute.value)?),
                                _ => {}
                            }
                        }
                        let (Some(x), Some(y), Some(z)) = (x, y, z) else {
                            return Err(invalid("a vertex lacks `x`, `y` or `z`"));
                        };
                        budget.vertices += 1;
                        if budget.vertices > MAX_VERTICES {
                            return Err(invalid(format!(
                                "more than {MAX_VERTICES} vertices: too many for Solidify"
                            )));
                        }
                        mesh.vertices.push([x, y, z]);
                        Scope::Other
                    }
                    Some(Scope::Triangles) if name == b"triangle" => {
                        let (mut a, mut b, mut c) = (None, None, None);
                        for attribute in e.attributes().with_checks(false) {
                            let attribute = attribute.map_err(xml_error)?;
                            match attribute.key.as_ref() {
                                b"v1" => a = Some(index(&attribute.value)?),
                                b"v2" => b = Some(index(&attribute.value)?),
                                b"v3" => c = Some(index(&attribute.value)?),
                                _ => {}
                            }
                        }
                        let (Some(a), Some(b), Some(c)) = (a, b, c) else {
                            return Err(invalid("a triangle lacks `v1`, `v2` or `v3`"));
                        };
                        budget.triangles += 1;
                        if budget.triangles > MAX_TRIANGLES {
                            return Err(invalid(format!(
                                "more than {MAX_TRIANGLES} triangles: too many for Solidify"
                            )));
                        }
                        mesh.triangles.push([a, b, c]);
                        Scope::Other
                    }
                    Some(Scope::Components) if name == b"component" => {
                        let (mut object, mut path, mut placed) = (None, None, IDENTITY);
                        for attribute in e.attributes().with_checks(false) {
                            let attribute = attribute.map_err(xml_error)?;
                            let key = attribute.key.as_ref();
                            if key == b"objectid" {
                                object = Some(index(&attribute.value)?);
                            } else if key == b"transform" {
                                placed = transform(&attribute.value)?;
                            } else if is_path(key, &production) {
                                path = Some(path_of(&attribute)?);
                            }
                        }
                        Budget::record(&mut budget.components, "components")?;
                        components.push(Component {
                            object: object
                                .ok_or_else(|| invalid("a component has no `objectid`"))?,
                            path,
                            transform: placed,
                        });
                        Scope::Other
                    }
                    Some(Scope::Build) if name == b"item" => {
                        let (mut object, mut path, mut placed) = (None, None, IDENTITY);
                        let mut printable = true;
                        let mut partnumber = None;
                        for attribute in e.attributes().with_checks(false) {
                            let attribute = attribute.map_err(xml_error)?;
                            let key = attribute.key.as_ref();
                            if key == b"objectid" {
                                object = Some(index(&attribute.value)?);
                            } else if key == b"transform" {
                                placed = transform(&attribute.value)?;
                            } else if key == b"printable" {
                                printable = !is_false(&attribute.value);
                            } else if key == b"partnumber" {
                                partnumber = kept_name(&value_of(&attribute)?);
                            } else if is_path(key, &production) {
                                path = Some(path_of(&attribute)?);
                            }
                        }
                        Budget::record(&mut budget.items, "build items")?;
                        part.items.push(Item {
                            object: object
                                .ok_or_else(|| invalid("a build item has no `objectid`"))?,
                            path,
                            transform: placed,
                            printable,
                            partnumber,
                        });
                        Scope::Other
                    }
                    Some(_) => Scope::Other,
                };
                stack.push(scope);
            }
            Event::End(_) => match stack.pop() {
                Some(Scope::Mesh) => {
                    let count = mesh.vertices.len();
                    if mesh
                        .triangles
                        .iter()
                        .flatten()
                        .any(|&v| v as usize >= count)
                    {
                        return Err(invalid(format!(
                            "a triangle refers to a vertex beyond the {count} the mesh has"
                        )));
                    }
                    if let Some((_, object)) = &mut current {
                        object.content = Content::Mesh(std::mem::take(&mut mesh));
                    }
                }
                Some(Scope::Components) => {
                    if let Some((_, object)) = &mut current {
                        object.content = Content::Components(std::mem::take(&mut components));
                    }
                }
                Some(Scope::Object) => {
                    if let Some((id, object)) = current.take()
                        && part.objects.insert(id, object).is_some()
                    {
                        return Err(invalid(format!("two objects have the id {id}")));
                    }
                }
                _ => {}
            },
            Event::DocType(_) => {
                return Err(invalid("a DOCTYPE declaration is not allowed in 3MF"));
            }
            Event::Eof => {
                if !stack.is_empty() {
                    return Err(invalid("the XML ends before the model is closed"));
                }
                if !seen_root {
                    return Err(invalid("the XML has no `model` element"));
                }
                return Ok(part);
            }
            // The declaration, comments, processing instructions, text and the
            // references in it carry nothing that is needed.
            _ => {}
        }
        buf.clear();
    }
}

/// The unit and the required extensions of the `<model>` element, and the
/// prefixes bound to the production extension.
fn read_model_element(
    e: &BytesStart<'_>,
    part: &mut Part,
    production: &mut HashSet<String>,
) -> Result<()> {
    // Looked up by prefix for every name of `requiredextensions`: a map, because the
    // element is only limited in size, and a file may declare tens of thousands of
    // prefixes (the first declaration of a prefix is the one that counts).
    let mut namespaces: HashMap<String, String> = HashMap::new();
    let mut required = String::new();
    for attribute in e.attributes().with_checks(false) {
        let attribute = attribute.map_err(xml_error)?;
        let key = attribute.key.as_ref();
        let value = value_of(&attribute)?;
        if key == b"unit" {
            part.unit = unit_named(&value)
                .ok_or_else(|| invalid(format!("`{value}` is not a unit of 3MF")))?;
        } else if key == b"requiredextensions" {
            required = value.into_owned();
        } else if let Some(prefix) = key.strip_prefix(b"xmlns:") {
            namespaces
                .entry(String::from_utf8_lossy(prefix).into_owned())
                .or_insert_with(|| value.into_owned());
        }
    }
    production.extend(
        namespaces
            .iter()
            .filter(|(_, uri)| *uri == PRODUCTION)
            .map(|(prefix, _)| prefix.clone()),
    );
    // Extensions that change nothing that matters (colours, triangle sets, the
    // production paths) may be required; the others would give a different solid.
    for prefix in required.split_ascii_whitespace() {
        match namespaces.get(prefix).map(String::as_str) {
            Some(PRODUCTION | MATERIALS | TRIANGLE_SETS) => {}
            Some(uri) => {
                return Err(Error::UnsupportedFeature {
                    format: InputFormat::ThreeMf,
                    feature: describe_extension(uri),
                });
            }
            None => {
                return Err(Error::UnsupportedFeature {
                    format: InputFormat::ThreeMf,
                    feature: format!("a required extension, `{prefix}`, that is not declared"),
                });
            }
        }
    }
    Ok(())
}

/// Whether `key` is the `path` attribute of the production extension.
fn is_path(key: &[u8], production: &HashSet<String>) -> bool {
    key.strip_suffix(b":path")
        .and_then(|prefix| std::str::from_utf8(prefix).ok())
        .is_some_and(|prefix| production.contains(prefix))
}

/// The value of an attribute with the five predefined entities and the character
/// references resolved (nothing else can be: DOCTYPE is refused).
fn value_of<'a>(attribute: &Attribute<'a>) -> Result<std::borrow::Cow<'a, str>> {
    attribute
        .normalized_value(XmlVersion::Implicit1_0)
        .map_err(xml_error)
}

fn path_of(attribute: &Attribute<'_>) -> Result<String> {
    Ok(value_of(attribute)?.into_owned())
}

/// The target of the relationship of the 3D model in the `.rels` part of the
/// package root (`/3D/3dmodel.model` in practice).
pub(super) fn model_relationship(rels: &[u8]) -> Result<Option<String>> {
    let mut reader = Reader::from_reader(rels);
    reader.config_mut().expand_empty_elements = true;
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf).map_err(xml_error)? {
            Event::Start(e) if e.local_name().as_ref() == b"Relationship" => {
                let (mut kind, mut target) = (String::new(), String::new());
                for attribute in e.attributes().with_checks(false) {
                    let attribute = attribute.map_err(xml_error)?;
                    match attribute.key.as_ref() {
                        b"Type" => kind = value_of(&attribute)?.into_owned(),
                        b"Target" => {
                            target = value_of(&attribute)?.into_owned();
                        }
                        _ => {}
                    }
                }
                if kind.ends_with("/3dmodel") && !target.is_empty() {
                    return Ok(Some(target));
                }
            }
            Event::DocType(_) => {
                return Err(invalid("a DOCTYPE declaration is not allowed in 3MF"));
            }
            Event::Eof => return Ok(None),
            _ => {}
        }
        buf.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(xml: &str) -> Result<Part> {
        read_part(xml.as_bytes(), &mut Budget::default())
    }

    fn message(error: Error) -> String {
        error.to_string()
    }

    #[test]
    fn a_transform_moves_a_point_by_the_rows_of_the_matrix() {
        // Scale by 2 in x, turn nothing, move by (10, 20, 30).
        let t = [
            2.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 10.0, 20.0, 30.0,
        ];
        assert_eq!(apply(&t, [1.0, 1.0, 1.0]), [12.0, 21.0, 31.0]);
        assert_eq!(apply(&IDENTITY, [3.0, -4.0, 5.0]), [3.0, -4.0, 5.0]);
        // A quarter turn about z in the row-vector convention: x -> y.
        let turn = [0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
        assert_eq!(apply(&turn, [1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
        assert_eq!(determinant(&turn), 1.0);
    }

    #[test]
    fn transforms_compose_in_the_order_of_use() {
        let turn = [0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
        let shift = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 5.0, 0.0, 0.0];
        // Turn first, then shift: (1,0,0) -> (0,1,0) -> (5,1,0).
        assert_eq!(
            apply(&then(&turn, &shift), [1.0, 0.0, 0.0]),
            [5.0, 1.0, 0.0]
        );
        // Shift first, then turn: (1,0,0) -> (6,0,0) -> (0,6,0).
        assert_eq!(
            apply(&then(&shift, &turn), [1.0, 0.0, 0.0]),
            [0.0, 6.0, 0.0]
        );
        assert_eq!(then(&IDENTITY, &shift), shift);
        assert_eq!(then(&shift, &IDENTITY), shift);
    }

    #[test]
    fn a_mirror_has_a_negative_determinant() {
        let mirror = [-1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
        assert_eq!(determinant(&mirror), -1.0);
    }

    #[test]
    fn units_and_objects_are_read() {
        let part = read(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <model unit="inch" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
              <metadata name="Title">ignored</metadata>
              <resources>
                <object id="1" type="model" name="a">
                  <mesh>
                    <vertices>
                      <vertex x="0" y="0" z="0"/><vertex x="1.5" y="0" z="0"/><vertex x="0" y="2e0" z="0"/>
                    </vertices>
                    <triangles><triangle v1="0" v2="1" v3="2"/></triangles>
                  </mesh>
                </object>
                <object id="2" type="support"><components><component objectid="1"/></components></object>
              </resources>
              <build><item objectid="1" transform="1 0 0 0 1 0 0 0 1 5 6 7"/></build>
            </model>"#,
        )
        .unwrap();
        assert_eq!(part.unit, LengthUnit::Inch);
        assert_eq!(part.objects.len(), 2);
        let Content::Mesh(mesh) = &part.objects[&1].content else {
            panic!("a mesh")
        };
        assert_eq!(
            mesh.vertices,
            [[0.0, 0.0, 0.0], [1.5, 0.0, 0.0], [0.0, 2.0, 0.0]]
        );
        assert_eq!(mesh.triangles, [[0, 1, 2]]);
        assert!(part.objects[&1].is_model && !part.objects[&2].is_model);
        assert_eq!(part.items.len(), 1);
        assert_eq!(part.items[0].transform[9..], [5.0, 6.0, 7.0]);
    }

    #[test]
    fn an_item_is_printable_unless_it_says_it_is_not() {
        let part = read(
            r#"<model><build>
              <item objectid="1"/>
              <item objectid="2" printable="1"/>
              <item objectid="3" printable="0"/>
              <item objectid="4" printable="false"/>
              <item objectid="5" printable=" FALSE "/>
              <item objectid="6" printable="true"/>
              <item objectid="7" printable=""/>
            </build></model>"#,
        )
        .unwrap();
        let printable: Vec<bool> = part.items.iter().map(|item| item.printable).collect();
        assert_eq!(printable, [true, true, false, false, false, true, true]);
    }

    #[test]
    fn the_unit_defaults_to_millimetres_and_every_name_is_known() {
        assert_eq!(read("<model/>").unwrap().unit, LengthUnit::Millimetre);
        for (name, unit) in [
            ("micron", LengthUnit::Micrometre),
            ("millimeter", LengthUnit::Millimetre),
            ("centimeter", LengthUnit::Centimetre),
            ("meter", LengthUnit::Metre),
            ("inch", LengthUnit::Inch),
            ("foot", LengthUnit::Foot),
        ] {
            assert_eq!(
                read(&format!(r#"<model unit="{name}"/>"#)).unwrap().unit,
                unit
            );
        }
        let error = message(read(r#"<model unit="furlong"/>"#).unwrap_err());
        assert!(error.contains("furlong"), "{error}");
    }

    #[test]
    fn prefixed_elements_and_production_paths_are_understood() {
        let part = read(
            r#"<m:model xmlns:m="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"
                        xmlns:p="http://schemas.microsoft.com/3dmanufacturing/production/2015/06"
                        xmlns:q="http://example.org/other" requiredextensions="p">
              <m:resources>
                <m:object id="2"><m:components>
                  <m:component objectid="1" p:path="/3D/Objects/o.model" q:path="/ignored"/>
                </m:components></m:object>
              </m:resources>
              <m:build><m:item objectid="2" p:path="/3D/other.model"/></m:build>
            </m:model>"#,
        )
        .unwrap();
        let Content::Components(list) = &part.objects[&2].content else {
            panic!("components")
        };
        assert_eq!(list[0].path.as_deref(), Some("/3D/Objects/o.model"));
        assert_eq!(part.items[0].path.as_deref(), Some("/3D/other.model"));
    }

    #[test]
    fn extensions_that_change_the_solid_are_refused_by_name() {
        for (prefix, uri, word) in [
            (
                "b",
                "http://schemas.microsoft.com/3dmanufacturing/beamlattice/2017/02",
                "beam lattice",
            ),
            (
                "s",
                "http://schemas.microsoft.com/3dmanufacturing/slice/2015/07",
                "slice",
            ),
            (
                "e",
                "http://schemas.microsoft.com/3dmanufacturing/securecontent/2019/04",
                "secure content",
            ),
            (
                "x",
                "http://example.org/something/1",
                "http://example.org/something/1",
            ),
        ] {
            let xml = format!(r#"<model xmlns:{prefix}="{uri}" requiredextensions="{prefix}"/>"#);
            match read(&xml).unwrap_err() {
                Error::UnsupportedFeature { feature, .. } => {
                    assert!(feature.contains(word), "{feature}");
                }
                other => panic!("{other}"),
            }
        }
        // A prefix that no namespace declaration binds.
        assert!(matches!(
            read(r#"<model requiredextensions="z"/>"#),
            Err(Error::UnsupportedFeature { .. })
        ));
    }

    #[test]
    fn extensions_that_only_add_colour_or_paths_may_be_required() {
        let xml = r#"<model xmlns:m="http://schemas.microsoft.com/3dmanufacturing/material/2015/02"
            xmlns:p="http://schemas.microsoft.com/3dmanufacturing/production/2015/06"
            xmlns:t="http://schemas.microsoft.com/3dmanufacturing/trianglesets/2021/07"
            requiredextensions="m p t"/>"#;
        assert!(read(xml).is_ok());
    }

    #[test]
    fn an_extension_that_is_not_required_is_read_past() {
        let part = read(
            r#"<model xmlns:b="http://schemas.microsoft.com/3dmanufacturing/beamlattice/2017/02">
              <resources><object id="1"><mesh>
                <vertices><vertex x="0" y="0" z="0"/></vertices>
                <triangles/>
                <b:beamlattice minlength="1"><b:beams><b:beam v1="0" v2="1"/></b:beams></b:beamlattice>
              </mesh></object></resources></model>"#,
        )
        .unwrap();
        assert_eq!(part.objects.len(), 1);
    }

    #[test]
    fn malformed_content_is_refused_with_a_reason() {
        let cases = [
            (
                "<model><resources><object><mesh/></object></resources></model>",
                "`id`",
            ),
            (
                r#"<model><resources><object id="1"><mesh><vertices>
                   <vertex x="0" y="0"/></vertices></mesh></object></resources></model>"#,
                "`x`, `y` or `z`",
            ),
            (
                r#"<model><resources><object id="1"><mesh><vertices>
                   <vertex x="nan" y="0" z="0"/></vertices></mesh></object></resources></model>"#,
                "not a finite number",
            ),
            (
                r#"<model><resources><object id="1"><mesh><vertices>
                   <vertex x="0" y="0" z="0"/></vertices>
                   <triangles><triangle v1="0" v2="0" v3="1"/></triangles>
                   </mesh></object></resources></model>"#,
                "beyond the 1",
            ),
            (
                r#"<model><resources><object id="1"><mesh><vertices/>
                   <triangles><triangle v1="-1" v2="0" v3="0"/></triangles>
                   </mesh></object></resources></model>"#,
                "not an index",
            ),
            (
                r#"<model><resources><object id="1"/><object id="1"/></resources></model>"#,
                "two objects have the id 1",
            ),
            (
                r#"<model><build><item objectid="1" transform="1 2 3"/></build></model>"#,
                "fewer than 12",
            ),
            (
                r#"<model><build><item objectid="1" transform="1 0 0 0 1 0 0 0 1 0 0 0 0"/></build></model>"#,
                "more than 12",
            ),
            ("<notmodel/>", "not `model`"),
            ("<model>", "ends before"),
            ("", "no `model` element"),
            ("<model></other>", "not valid"),
            ("<!DOCTYPE model [<!ENTITY a \"b\">]><model/>", "DOCTYPE"),
            ("<model/><model/>", "more than one root"),
        ];
        for (xml, wanted) in cases {
            let error = message(read(xml).unwrap_err());
            assert!(error.contains(wanted), "{xml}: {error}");
        }
    }

    #[test]
    fn deep_nesting_is_refused_not_followed() {
        let deep = format!("<model>{}{}</model>", "<a>".repeat(200), "</a>".repeat(200));
        assert!(message(read(&deep).unwrap_err()).contains("nested too deeply"));
    }

    #[test]
    fn a_tag_that_never_ends_is_stopped_at_the_event_limit() {
        // An open tag with attributes that go on and on: the event is bounded.
        struct Endless(u64);
        impl Read for Endless {
            fn read(&mut self, _out: &mut [u8]) -> io::Result<usize> {
                Ok(0)
            }
        }
        impl BufRead for Endless {
            fn fill_buf(&mut self) -> io::Result<&[u8]> {
                static START: &[u8] = b"<model a=\"";
                static FILL: [u8; 65_536] = [b'a'; 65_536];
                if self.0 == 0 {
                    self.0 = START.len() as u64;
                    Ok(START)
                } else {
                    Ok(&FILL)
                }
            }
            fn consume(&mut self, _amount: usize) {}
        }
        let error = message(read_part(Endless(0), &mut Budget::default()).unwrap_err());
        assert!(error.contains("larger than 16 MiB"), "{error}");
    }

    #[test]
    fn the_budget_is_shared_and_enforced() {
        let mesh = r#"<model><resources><object id="1"><mesh><vertices>
            <vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/>
            </vertices><triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh>
            </object></resources></model>"#;
        for (budget, what) in [
            (
                Budget {
                    vertices: MAX_VERTICES - 2,
                    ..Budget::default()
                },
                "vertices",
            ),
            (
                Budget {
                    triangles: MAX_TRIANGLES,
                    ..Budget::default()
                },
                "triangles",
            ),
            (
                Budget {
                    objects: MAX_RECORDS,
                    ..Budget::default()
                },
                "objects",
            ),
        ] {
            let mut budget = budget;
            let error = message(read_part(mesh.as_bytes(), &mut budget).unwrap_err());
            assert!(
                error.contains("too many") && error.contains(what),
                "{error}"
            );
        }
        let components = r#"<model><resources><object id="1"><components>
            <component objectid="1"/></components></object></resources></model>"#;
        let mut budget = Budget {
            components: MAX_RECORDS,
            ..Budget::default()
        };
        assert!(
            message(read_part(components.as_bytes(), &mut budget).unwrap_err())
                .contains("components")
        );
        let items = r#"<model><build><item objectid="1"/></build></model>"#;
        let mut budget = Budget {
            items: MAX_RECORDS,
            ..Budget::default()
        };
        assert!(
            message(read_part(items.as_bytes(), &mut budget).unwrap_err()).contains("build items")
        );
    }

    #[test]
    fn a_byte_order_mark_does_not_matter() {
        let mut xml = vec![0xEF, 0xBB, 0xBF];
        xml.extend(br#"<?xml version="1.0"?><model unit="meter"/>"#);
        assert_eq!(
            read_part(&xml[..], &mut Budget::default()).unwrap().unit,
            LengthUnit::Metre
        );
    }

    #[test]
    fn tens_of_thousands_of_prefixes_are_read_in_linear_time() {
        // A `<model>` may be up to 16 MiB long. With 40,000 prefixes bound to the
        // materials extension, all of them required, a list that is searched for every
        // name needs 1.6 billion comparisons (seconds in a release build); a map needs
        // 40,000 lookups. The same prefixes bound to the production extension are
        // looked up for every `p:path` of an item.
        let count = 40_000;
        let declared: String = (0..count)
            .map(|i| format!(r#" xmlns:n{i}="{MATERIALS}""#))
            .collect();
        let required: String = (0..count).map(|i| format!("n{i} ")).collect();
        let started = std::time::Instant::now();
        read(&format!(
            r#"<model unit="meter"{declared} requiredextensions="{required}"/>"#
        ))
        .unwrap();
        let spread: String = (0..count)
            .map(|i| format!(r#" xmlns:q{i}="{PRODUCTION}""#))
            .collect();
        let items = r#"<item objectid="1" q39999:path="/3D/a.model"/>"#.repeat(2_000);
        let part = read(&format!(
            r#"<model unit="meter"{spread}><build>{items}</build></model>"#
        ))
        .unwrap();
        assert_eq!(part.items.len(), 2_000);
        assert_eq!(part.items[0].path.as_deref(), Some("/3D/a.model"));
        let seconds = started.elapsed().as_secs_f64();
        assert!(seconds < 4.0, "took {seconds:.1} s for 40,000 prefixes");
    }

    #[test]
    fn xml_of_endless_tiny_events_is_stopped() {
        // A package of a few hundred kilobytes can inflate to gigabytes of `<a/>`: memory
        // stays small, but reading them takes minutes. The events are counted.
        let xml = "<model><a/><a/><a/></model>";
        let mut budget = Budget {
            events: MAX_EVENTS - 5,
            ..Budget::default()
        };
        let error = message(read_part(xml.as_bytes(), &mut budget).unwrap_err());
        assert!(error.contains("too many for Solidify"), "{error}");
        assert!(read_part(xml.as_bytes(), &mut Budget::default()).is_ok());
    }

    #[test]
    fn relationships_name_the_model() {
        let rels = br#"<?xml version="1.0"?>
          <Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
            <Relationship Target="/Metadata/thumbnail.png" Id="rel0"
              Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail"/>
            <Relationship Target="/3D/3dmodel.model" Id="rel1"
              Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
          </Relationships>"#;
        assert_eq!(
            model_relationship(rels).unwrap().as_deref(),
            Some("/3D/3dmodel.model")
        );
        assert_eq!(model_relationship(b"<Relationships/>").unwrap(), None);
    }
}
