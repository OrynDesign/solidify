// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Where the entities of a STEP file are written: the sink hands out their numbers.
//!
//! A STEP file is a list of entities, `#12=DIRECTION('',(0.,0.,1.));`, that refer to one another by
//! number. The sink numbers them from 1 in the order they are written and returns the number of each
//! ([`Id`]); an entity is written after everything it refers to, so a reference always points to a
//! smaller number (the product part, whose numbers are fixed, is the only exception: see `writer.rs`).
//! Nobody computes a number from a count.
//!
//! Geometry that repeats is written once. [`Sink::point`], [`Sink::direction`], [`Sink::vector`] and
//! [`Sink::axis2`] look in a table before they write, and [`Sink::shared`] does the same by the text of
//! the entity, for the kinds of which there are few (circles, surfaces). Two entities are the same when
//! the numbers they hold are equal as `f64` after the round trip through their text: `0.1 + 0.2` and
//! `0.3` are two points, a direction computed twice is one. Topology (vertices, edges, loops, bounds,
//! faces, shells, solids) is written with [`Sink::entity`] and never shared.
//!
//! The sink owns the output and counts what it writes. It builds each entity in a buffer of its own,
//! so a call writes once, and it keeps nothing but the numbers of what may be shared (a few tens of
//! bytes for each distinct point, direction, vector and placement).

use std::collections::HashMap;
use std::io::{self, Write};

use super::format::{string, write_derived, write_fixed, write_real};

/// The number of an entity. Numbers start at 1; 0 is never used.
pub(crate) type Id = u32;

/// The error of a model that cannot be written.
pub(super) fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// How the numbers of a point are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Digits {
    /// The shortest text that reads back as the same `f64`: for coordinates that were `f32` values of
    /// the mesh (they come out as the round numbers of the design).
    Exact,
    /// Twelve decimals, trailing zeros trimmed: for values that were computed.
    Derived,
    /// This many decimals (at most 12), trailing zeros trimmed: for positions that were computed and
    /// need no more than the uncertainty the file declares.
    Fixed(u8),
}

/// References per line in long lists.
const REFERENCES_PER_LINE: usize = 8;
/// Knots per line in long lists.
const REALS_PER_LINE: usize = 8;

/// The arguments of the entity being written, between its brackets. It puts the commas in.
pub(crate) struct Args<'a> {
    buf: &'a mut Vec<u8>,
    first: bool,
    /// The next comma is followed by a line break (and two spaces), as the writer has always done
    /// inside the long entities, for the readers that have a buffer for a line.
    wrap: bool,
}

impl Args<'_> {
    fn separate(&mut self) {
        if !self.first {
            self.buf
                .extend_from_slice(if self.wrap { b",\n  " } else { b"," });
        }
        self.first = false;
        self.wrap = false;
    }

    /// The empty name that every entity of ours has: `''`.
    pub(crate) fn label(&mut self) {
        self.raw("''");
    }

    /// A text, quoted and escaped.
    pub(crate) fn text(&mut self, text: &str) {
        self.raw(&string(text));
    }

    /// A reference to an entity that was written before: `#12`.
    pub(crate) fn reference(&mut self, id: Id) {
        self.separate();
        self.buf.push(b'#');
        self.number(i64::from(id));
    }

    /// A list of references: `(#1,#2,#3)`, with a line break after every eighth.
    pub(crate) fn references(&mut self, ids: impl IntoIterator<Item = Id>) {
        self.separate();
        self.buf.push(b'(');
        for (i, id) in ids.into_iter().enumerate() {
            if i > 0 {
                self.buf.push(b',');
                if i % REFERENCES_PER_LINE == 0 {
                    self.buf.extend_from_slice(b"\n  ");
                }
            }
            self.buf.push(b'#');
            self.number(i64::from(id));
        }
        self.buf.push(b')');
    }

    /// A real number as the shortest text that reads back exactly.
    #[cfg(test)]
    pub(crate) fn real(&mut self, value: f64) {
        self.separate();
        write_real(self.buf, value).expect("writing to a Vec cannot fail");
    }

    /// A computed real number: twelve decimals, trailing zeros trimmed.
    pub(crate) fn derived(&mut self, value: f64) {
        self.separate();
        write_derived(self.buf, value).expect("writing to a Vec cannot fail");
    }

    pub(crate) fn int(&mut self, value: i64) {
        self.separate();
        self.number(value);
    }

    /// `.T.` or `.F.`.
    pub(crate) fn flag(&mut self, value: bool) {
        self.raw(if value { ".T." } else { ".F." });
    }

    /// Text as it is: `*`, `$`, `.UNSPECIFIED.`, `1.`.
    pub(crate) fn raw(&mut self, text: &str) {
        self.separate();
        self.buf.extend_from_slice(text.as_bytes());
    }

    /// Three numbers in brackets: `(x,y,z)`.
    #[cfg(test)]
    pub(crate) fn triple(&mut self, values: [f64; 3], how: Digits) {
        self.separate();
        self.buf.push(b'(');
        for (i, value) in values.into_iter().enumerate() {
            if i > 0 {
                self.buf.push(b',');
            }
            write_number(self.buf, value, how);
        }
        self.buf.push(b')');
    }

    /// A list of integers: `(4,1,1,4)`.
    pub(crate) fn ints(&mut self, values: impl IntoIterator<Item = i64>) {
        self.list(|list| {
            for value in values {
                list.int(value);
            }
        });
    }

    /// A list of computed reals, with a line break after every eighth: `(0.,0.5,1.)`.
    pub(crate) fn reals(&mut self, values: impl IntoIterator<Item = f64>) {
        self.separate();
        self.buf.push(b'(');
        for (i, value) in values.into_iter().enumerate() {
            if i > 0 {
                self.buf.push(b',');
                if i % REALS_PER_LINE == 0 {
                    self.buf.extend_from_slice(b"\n   ");
                }
            }
            write_derived(self.buf, value).expect("writing to a Vec cannot fail");
        }
        self.buf.push(b')');
    }

    /// A list in brackets whose items `items` writes the way the arguments are written, so that lists
    /// nest: a grid of references is a list of lists.
    pub(crate) fn list(&mut self, items: impl FnOnce(&mut Args)) {
        self.separate();
        self.buf.push(b'(');
        items(&mut Args {
            buf: self.buf,
            first: true,
            wrap: false,
        });
        self.buf.push(b')');
    }

    /// Starts the next argument on a new line.
    pub(crate) fn wrap(&mut self) {
        self.wrap = true;
    }

    fn number(&mut self, value: i64) {
        if value < 0 {
            self.buf.push(b'-');
        }
        push_unsigned(self.buf, value.unsigned_abs());
    }
}

/// The decimal digits of `n` at the end of `buf` (the formatting machinery is far slower, and an
/// entity has a dozen of these).
fn push_unsigned(buf: &mut Vec<u8>, mut n: u64) {
    let mut digits = [0u8; 20];
    let mut at = digits.len();
    loop {
        at -= 1;
        digits[at] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    buf.extend_from_slice(&digits[at..]);
}

fn write_number(buf: &mut Vec<u8>, value: f64, how: Digits) {
    match how {
        Digits::Exact => write_real(buf, value),
        Digits::Derived => write_derived(buf, value),
        Digits::Fixed(decimals) => write_fixed(buf, value, decimals),
    }
    .expect("writing to a Vec cannot fail");
}

/// The value a text reads back as, as the bits of an `f64`: what makes two numbers one.
fn key(text: &[u8], value: f64, how: Digits) -> u64 {
    match how {
        // The shortest exact text reads back as `value` itself (and `-0` is written as `0.`).
        Digits::Exact => (if value == 0.0 { 0.0 } else { value }).to_bits(),
        Digits::Derived | Digits::Fixed(_) => std::str::from_utf8(text)
            .ok()
            .and_then(|t| t.parse::<f64>().ok())
            .map_or(value.to_bits(), f64::to_bits),
    }
}

/// The two kinds of entity that hold three numbers.
#[derive(Clone, Copy)]
enum Triple {
    Point = 0,
    Direction = 1,
}

/// The output of the writer.
pub(crate) struct Sink<W: Write> {
    out: W,
    bytes: u64,
    /// The next number to hand out.
    next: Id,
    /// Is anything shared? (Off, every call writes a new entity: the tests compare the two.)
    share: bool,
    /// The entity being built.
    body: Vec<u8>,
    /// What went out: `#12=` and the end of the entity.
    line: Vec<u8>,
    /// The point or the direction that the three numbers make, and for a direction the `VECTOR`
    /// along it (0 until it is written).
    triples: [HashMap<[u64; 3], [Id; 2]>; 2],
    axes: HashMap<[Id; 3], Id>,
    named: HashMap<Vec<u8>, Id>,
}

impl<W: Write> Sink<W> {
    pub(crate) fn new(out: W, share: bool) -> Self {
        Self {
            out,
            bytes: 0,
            next: 1,
            share,
            body: Vec::new(),
            line: Vec::new(),
            triples: [HashMap::new(), HashMap::new()],
            axes: HashMap::new(),
            named: HashMap::new(),
        }
    }

    /// How many bytes have been written.
    pub(crate) fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Makes room in the tables for what the model will need, so that they do not grow (and copy
    /// themselves, which doubles their memory for a moment) while the file is written.
    pub(crate) fn reserve(&mut self, points: usize, directions: usize, placements: usize) {
        if self.share {
            self.triples[Triple::Point as usize].reserve(points);
            self.triples[Triple::Direction as usize].reserve(directions);
            self.axes.reserve(placements);
        }
    }

    /// Does this sink share what repeats?
    pub(crate) fn shares(&self) -> bool {
        self.share
    }

    /// The number the next entity will get.
    #[cfg(test)]
    pub(crate) fn next_id(&self) -> Id {
        self.next
    }

    /// Leaves the numbers up to `last` to entities that are written with [`Sink::entity_numbered`].
    pub(crate) fn reserve_to(&mut self, last: Id) {
        self.next = self.next.max(last + 1);
    }

    pub(crate) fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }

    /// Builds `NAME(args)` in the buffer.
    fn build(&mut self, name: &str, args: impl FnOnce(&mut Args)) {
        self.body.clear();
        self.body.extend_from_slice(name.as_bytes());
        self.body.push(b'(');
        args(&mut Args {
            buf: &mut self.body,
            first: true,
            wrap: false,
        });
        self.body.push(b')');
    }

    /// Writes the buffer as the entity `id`.
    fn emit(&mut self, id: Id) -> io::Result<()> {
        self.line.clear();
        self.line.push(b'#');
        push_unsigned(&mut self.line, u64::from(id));
        self.line.push(b'=');
        self.line.extend_from_slice(&self.body);
        self.line.extend_from_slice(b";\n");
        self.out.write_all(&self.line)?;
        self.bytes += self.line.len() as u64;
        Ok(())
    }

    fn fresh(&mut self) -> Id {
        let id = self.next;
        self.next += 1;
        id
    }

    /// Writes an entity that is never shared and returns its number.
    pub(crate) fn entity(&mut self, name: &str, args: impl FnOnce(&mut Args)) -> io::Result<Id> {
        self.build(name, args);
        let id = self.fresh();
        self.emit(id)?;
        Ok(id)
    }

    /// Writes an entity with a number given (a number of the product part, or the one that lists the
    /// solids, which is written last).
    pub(crate) fn entity_numbered(
        &mut self,
        id: Id,
        name: &str,
        args: impl FnOnce(&mut Args),
    ) -> io::Result<()> {
        self.build(name, args);
        self.emit(id)
    }

    /// Writes an entity unless one of that name with the same text was written before, and returns
    /// its number. For the kinds of which there are few: the table keeps the text.
    pub(crate) fn shared(&mut self, name: &str, args: impl FnOnce(&mut Args)) -> io::Result<Id> {
        self.build(name, args);
        if self.share
            && let Some(&id) = self.named.get(&self.body)
        {
            return Ok(id);
        }
        let id = self.fresh();
        self.emit(id)?;
        if self.share {
            self.named.insert(self.body.clone(), id);
        }
        Ok(id)
    }

    /// Writes `NAME('',(x,y,z))` unless the same numbers were written before. Returns what the table
    /// of that kind holds for them: the key, the number of the entity and, for a direction, that of
    /// its vector (0 until it is written).
    fn triple(
        &mut self,
        kind: Triple,
        name: &str,
        values: [f64; 3],
        how: Digits,
    ) -> io::Result<([u64; 3], [Id; 2])> {
        self.body.clear();
        self.body.extend_from_slice(name.as_bytes());
        self.body.extend_from_slice(b"('',(");
        let mut bits = [0u64; 3];
        for (i, value) in values.into_iter().enumerate() {
            if i > 0 {
                self.body.push(b',');
            }
            let start = self.body.len();
            write_number(&mut self.body, value, how);
            bits[i] = key(&self.body[start..], value, how);
        }
        self.body.extend_from_slice(b"))");
        let table = kind as usize;
        if self.share
            && let Some(&entry) = self.triples[table].get(&bits)
        {
            return Ok((bits, entry));
        }
        let id = self.fresh();
        self.emit(id)?;
        let entry = [id, 0];
        if self.share {
            self.triples[table].insert(bits, entry);
        }
        Ok((bits, entry))
    }

    /// `CARTESIAN_POINT('',(x,y,z))`.
    pub(crate) fn point(&mut self, p: [f64; 3], how: Digits) -> io::Result<Id> {
        Ok(self.triple(Triple::Point, "CARTESIAN_POINT", p, how)?.1[0])
    }

    /// `DIRECTION('',(x,y,z))` with the components to twelve decimals, the precision of the file.
    pub(crate) fn direction(&mut self, d: [f64; 3]) -> io::Result<Id> {
        Ok(self
            .triple(Triple::Direction, "DIRECTION", d, Digits::Derived)?
            .1[0])
    }

    /// `DIRECTION('',(x,y,z))` with every digit of the components: the normal of a flat face and the axis of a curved one.
    /// Two faces that are tangent are judged by the angle between their normals along the edge, which goes with the
    /// square root of how far the two surfaces are from touching, and a direction rounded to twelve decimals moves a
    /// surface by that much over ten millimetres.
    pub(crate) fn exact_direction(&mut self, d: [f64; 3]) -> io::Result<Id> {
        Ok(self
            .triple(Triple::Direction, "DIRECTION", d, Digits::Exact)?
            .1[0])
    }

    /// `VECTOR('',#direction,1.)` along `d`, the speed along a line being one. The direction is
    /// the one [`Sink::direction`] writes for `d`, and the vector is kept with it.
    pub(crate) fn vector(&mut self, d: [f64; 3]) -> io::Result<Id> {
        let (bits, [direction, vector]) =
            self.triple(Triple::Direction, "DIRECTION", d, Digits::Derived)?;
        if vector != 0 {
            return Ok(vector);
        }
        let vector = self.entity("VECTOR", |a| {
            a.label();
            a.reference(direction);
            a.raw("1.");
        })?;
        if self.share
            && let Some(entry) = self.triples[Triple::Direction as usize].get_mut(&bits)
        {
            entry[1] = vector;
        }
        Ok(vector)
    }

    /// `AXIS2_PLACEMENT_3D('',#location,#axis,#reference)`; with no reference direction the last
    /// argument is `$` (the standard lets a reader choose one).
    pub(crate) fn axis2(
        &mut self,
        location: Id,
        axis: Id,
        reference: Option<Id>,
    ) -> io::Result<Id> {
        let key = [location, axis, reference.unwrap_or(0)];
        if self.share
            && let Some(&id) = self.axes.get(&key)
        {
            return Ok(id);
        }
        let id = self.entity("AXIS2_PLACEMENT_3D", |a| {
            a.label();
            a.reference(location);
            a.reference(axis);
            match reference {
                Some(reference) => a.reference(reference),
                None => a.raw("$"),
            }
        })?;
        if self.share {
            self.axes.insert(key, id);
        }
        Ok(id)
    }
}

/// Raw text (the header and the product part) goes out and is counted like an entity.
impl<W: Write> Write for Sink<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.out.write(buf)?;
        self.bytes += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sink(share: bool) -> Sink<Vec<u8>> {
        Sink::new(Vec::new(), share)
    }

    fn text(sink: Sink<Vec<u8>>) -> String {
        String::from_utf8(sink.out).expect("ASCII")
    }

    #[test]
    fn numbers_are_handed_out_from_one_in_the_order_of_writing() {
        let mut s = sink(true);
        let a = s.point([1.0, 2.0, 3.0], Digits::Exact).unwrap();
        let b = s.direction([0.0, 0.0, 1.0]).unwrap();
        let c = s.entity("VERTEX_POINT", |x| {
            x.label();
            x.reference(a);
        });
        assert_eq!((a, b, c.unwrap()), (1, 2, 3));
        assert_eq!(s.next_id(), 4);
        assert_eq!(
            text(s),
            "#1=CARTESIAN_POINT('',(1.,2.,3.));\n#2=DIRECTION('',(0.,0.,1.));\n#3=VERTEX_POINT('',#1);\n"
        );
    }

    #[test]
    fn the_bytes_written_are_counted() {
        let mut s = sink(true);
        s.point([1.5, 2.0, 0.25], Digits::Derived).unwrap();
        writeln!(s, "ENDSEC;").unwrap();
        let counted = s.bytes();
        assert_eq!(counted, text(s).len() as u64);
    }

    #[test]
    fn the_same_numbers_are_written_once_and_others_are_not() {
        let mut s = sink(true);
        let p = s.point([1.0, 2.0, 3.0], Digits::Exact).unwrap();
        assert_eq!(s.point([1.0, 2.0, 3.0], Digits::Exact).unwrap(), p);
        assert_ne!(s.point([1.0, 2.0, 3.5], Digits::Exact).unwrap(), p);
        // a direction and a point of the same numbers are not the same entity
        let d = s.direction([1.0, 2.0, 3.0]).unwrap();
        assert_ne!(d, p);
        assert_eq!(s.direction([1.0, 2.0, 3.0]).unwrap(), d);
        // negative zero and zero are written the same, so they are one
        let z = s.point([0.0, 1.0, 0.0], Digits::Exact).unwrap();
        assert_eq!(s.point([-0.0, 1.0, -0.0], Digits::Exact).unwrap(), z);
        // computed values that agree to twelve decimals are one entity, as the text says
        let a = s.direction([0.372283150632, 0.0, 0.0]).unwrap();
        assert_eq!(s.direction([0.372283150632 + 1e-14, 0.0, 0.0]).unwrap(), a);
        assert_ne!(s.direction([0.372283150633, 0.0, 0.0]).unwrap(), a);
        // the shortest exact text tells apart what twelve decimals would not
        let e = s.point([0.1 + 0.2, 0.0, 0.0], Digits::Exact).unwrap();
        assert_ne!(s.point([0.3, 0.0, 0.0], Digits::Exact).unwrap(), e);
        let out = text(s);
        assert_eq!(out.matches("CARTESIAN_POINT").count(), 5);
        assert!(out.contains("(0.30000000000000004,0.,0.)"), "{out}");
    }

    #[test]
    fn with_sharing_off_every_call_writes_an_entity() {
        let mut s = sink(false);
        let a = s.direction([0.0, 0.0, 1.0]).unwrap();
        let b = s.direction([0.0, 0.0, 1.0]).unwrap();
        assert_ne!(a, b);
        let v = s.vector([0.0, 0.0, 1.0]).unwrap();
        assert_ne!(s.vector([0.0, 0.0, 1.0]).unwrap(), v);
        let p = s.point([0.0; 3], Digits::Exact).unwrap();
        assert_ne!(
            s.axis2(p, a, Some(b)).unwrap(),
            s.axis2(p, a, Some(b)).unwrap()
        );
        assert_ne!(
            s.shared("CIRCLE", |x| x.label()).unwrap(),
            s.shared("CIRCLE", |x| x.label()).unwrap()
        );
    }

    #[test]
    fn vectors_placements_and_named_entities_are_shared_by_what_they_hold() {
        let mut s = sink(true);
        let (x, z) = (
            s.direction([1.0, 0.0, 0.0]).unwrap(),
            s.direction([0.0, 0.0, 1.0]).unwrap(),
        );
        let o = s.point([0.0; 3], Digits::Exact).unwrap();
        let v = s.vector([0.0, 0.0, 1.0]).unwrap();
        assert_eq!(s.vector([0.0, 0.0, 1.0]).unwrap(), v);
        assert_ne!(s.vector([1.0, 0.0, 0.0]).unwrap(), v);
        // the vector goes with the direction that `direction` returns for the same numbers
        assert!(v > z, "the vector is written after the direction");
        assert_eq!(s.direction([0.0, 0.0, 1.0]).unwrap(), z);
        let placement = s.axis2(o, z, Some(x)).unwrap();
        assert_eq!(s.axis2(o, z, Some(x)).unwrap(), placement);
        assert_ne!(s.axis2(o, z, None).unwrap(), placement);
        let circle = |s: &mut Sink<Vec<u8>>, r: f64| {
            s.shared("CIRCLE", |a| {
                a.label();
                a.reference(placement);
                a.wrap();
                a.derived(r);
            })
            .unwrap()
        };
        let c = circle(&mut s, 5.0);
        assert_eq!(circle(&mut s, 5.0), c);
        assert_ne!(circle(&mut s, 5.5), c);
        let out = text(s);
        assert!(out.contains("AXIS2_PLACEMENT_3D('',#3,#2,$);"), "{out}");
        assert!(
            out.contains(&format!("CIRCLE('',#{placement},\n  5.);")),
            "{out}"
        );
        assert_eq!(out.matches("VECTOR(").count(), 2);
    }

    #[test]
    fn a_named_number_is_given_to_an_entity_and_the_others_go_on_after_the_reserved_ones() {
        let mut s = sink(true);
        s.reserve_to(20);
        assert_eq!(s.next_id(), 21);
        let a = s.direction([0.0, 0.0, 1.0]).unwrap();
        s.entity_numbered(10, "ADVANCED_BREP_SHAPE_REPRESENTATION", |x| {
            x.label();
            x.list(|l| {
                l.reference(11);
                l.reference(a);
            });
            x.reference(16);
        })
        .unwrap();
        assert_eq!(a, 21);
        assert_eq!(s.next_id(), 22);
        assert!(text(s).ends_with("#10=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#11,#21),#16);\n"));
    }

    #[test]
    fn the_arguments_come_out_in_the_formats_of_the_standard() {
        let mut s = sink(true);
        s.entity("THING", |a| {
            a.label();
            a.text("O'Brien");
            a.reference(7);
            a.references([1, 2, 3]);
            a.real(25.4);
            a.derived(1.0 / 3.0);
            a.int(-3);
            a.flag(true);
            a.flag(false);
            a.raw("*");
            a.raw("$");
            a.triple([1.0, 0.0, -2.5], Digits::Exact);
            a.ints([4, 1, 1, 4]);
            a.reals([0.0, 0.5, 1.0]);
            a.list(|l| {
                l.references([8, 9]);
                l.references([10]);
            });
        })
        .unwrap();
        assert_eq!(
            text(s),
            "#1=THING('','O''Brien',#7,(#1,#2,#3),25.4,0.333333333333,-3,.T.,.F.,*,$,(1.,0.,-2.5),(4,1,1,4),(0.,0.5,1.),((#8,#9),(#10)));\n"
        );
    }

    #[test]
    fn long_lists_wrap_after_every_eighth_item() {
        let mut s = sink(true);
        s.entity("SHELL", |a| {
            a.label();
            a.references(1..=20);
            a.wrap();
            a.reals((0..10).map(f64::from));
        })
        .unwrap();
        let out = text(s);
        assert!(out.contains("#8,\n  #9,#10"), "{out}");
        assert!(out.contains("#16,\n  #17"), "{out}");
        assert!(
            out.contains("),\n  (0.,1.,2.,3.,4.,5.,6.,7.,\n   8.,9.)"),
            "{out}"
        );
        assert!(out.lines().all(|l| l.len() < 80), "{out}");
    }
}
