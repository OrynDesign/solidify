// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Decides whether two STEP files say the same thing, for the tests.
//!
//! The writer may change the numbers of the entities, the order they come in, how many times a
//! geometric entity is written, and (inside a stated tolerance) the digits of the numbers; it may
//! not change what the file means. This reads both files with the independent reader of the tests
//! ([`StepFile`]) and walks them side by side, starting from the entities of the product part
//! (they keep their numbers, `#1` to `#20`) and from the representation that lists the solids:
//!
//! * two entities are paired when the same place of the same parent holds them; they must have
//!   the same name and the same arguments, a reference being checked by pairing what it points
//!   to (so sharing is no difference: two entities of the old file that the new file writes as
//!   one are both paired with it);
//! * numbers are equal, except in a `CARTESIAN_POINT` (the position tolerance) and a `DIRECTION`
//!   (the direction tolerance), where they may differ by that much;
//! * every entity of both files must be reached: nothing was dropped and nothing is left over.
//!
//! It judges what the file says and not whether that is right: [`super::testkit::verify`] does that.

use std::collections::HashSet;

use super::testkit::StepFile;

/// How far apart two numbers of one kind may be (0: they must be equal).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Tolerance {
    /// Coordinates of a `CARTESIAN_POINT`.
    pub position: f64,
    /// Components of a `DIRECTION`.
    pub direction: f64,
    /// Coordinates of the `CARTESIAN_POINT` that a `PLANE` is placed at: the new writer places a flat face beside a curved one at
    /// its vertex taken onto the plane, with every digit, and the vertex was placed that far off it.
    pub plane: f64,
}

/// The uncertainty a file declares, in its unit.
pub(crate) fn uncertainty(file: &StepFile) -> f64 {
    let measure = file.ids_named("UNCERTAINTY_MEASURE_WITH_UNIT");
    assert_eq!(measure.len(), 1, "one uncertainty expected");
    match parse(&file.entities[&measure[0]].args).first() {
        Some(Arg::Typed(name, value)) if name == "LENGTH_MEASURE" => match value[..] {
            [Arg::Real(u)] => u,
            _ => panic!("a length measure holds one real"),
        },
        other => panic!("the uncertainty starts with {other:?}"),
    }
}

/// How many entities the product part has: it comes first, with the numbers `#1` up, and the
/// writer does not change it (the inch and the foot add three entities that define them).
fn product_entities(file: &StepFile) -> u64 {
    if file.ids_named("DIMENSIONAL_EXPONENTS").is_empty() {
        20
    } else {
        23
    }
}

#[derive(Debug, PartialEq)]
enum Arg {
    Ref(u64),
    Real(f64),
    Int(i64),
    Text(String),
    Enum(String),
    Star,
    Dollar,
    List(Vec<Arg>),
    /// `LENGTH_MEASURE(0.5)`, and the parts of a complex entity.
    Typed(String, Vec<Arg>),
}

struct Cursor<'a> {
    text: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn skip(&mut self) {
        while self.at < self.text.len() && self.text[self.at].is_ascii_whitespace() {
            self.at += 1;
        }
    }

    fn items(&mut self, close: u8) -> Vec<Arg> {
        let mut items = Vec::new();
        loop {
            self.skip();
            let c = *self.text.get(self.at).expect("an unclosed list");
            self.at += usize::from(c == close || c == b',');
            if c == close {
                return items;
            }
            if c != b',' {
                items.push(self.item());
            }
        }
    }

    fn take_while(&mut self, keep: impl Fn(u8) -> bool) -> &str {
        let start = self.at;
        while self.at < self.text.len() && keep(self.text[self.at]) {
            self.at += 1;
        }
        std::str::from_utf8(&self.text[start..self.at]).expect("ASCII")
    }

    fn item(&mut self) -> Arg {
        self.skip();
        match self.text[self.at] {
            b'(' => {
                self.at += 1;
                Arg::List(self.items(b')'))
            }
            b'#' => {
                self.at += 1;
                Arg::Ref(
                    self.take_while(|c| c.is_ascii_digit())
                        .parse()
                        .expect("a number"),
                )
            }
            b'\'' => {
                let mut text = String::new();
                self.at += 1;
                loop {
                    let c = self.text[self.at];
                    self.at += 1;
                    if c == b'\'' {
                        if self.text.get(self.at) != Some(&b'\'') {
                            return Arg::Text(text);
                        }
                        self.at += 1; // a doubled quote
                    }
                    text.push(char::from(c));
                }
            }
            b'.' if self.text[self.at + 1].is_ascii_alphabetic() => {
                self.at += 1;
                let name = self.take_while(|c| c != b'.').to_string();
                self.at += 1;
                Arg::Enum(name)
            }
            b'*' => {
                self.at += 1;
                Arg::Star
            }
            b'$' => {
                self.at += 1;
                Arg::Dollar
            }
            c if c.is_ascii_alphabetic() => {
                let name = self
                    .take_while(|c| c.is_ascii_alphanumeric() || c == b'_')
                    .to_string();
                self.skip();
                assert_eq!(
                    self.text[self.at], b'(',
                    "`{name}` is not followed by its arguments"
                );
                self.at += 1;
                Arg::Typed(name, self.items(b')'))
            }
            _ => {
                let number = self.take_while(|c| c.is_ascii_digit() || b"+-.eE".contains(&c));
                assert!(
                    !number.is_empty(),
                    "unexpected `{}`",
                    char::from(self.text[self.at])
                );
                if number.contains(['.', 'E', 'e']) {
                    Arg::Real(number.parse().expect("a real"))
                } else {
                    Arg::Int(number.parse().expect("an integer"))
                }
            }
        }
    }
}

/// The arguments of an entity: the items of the outer brackets of `args`.
fn parse(args: &str) -> Vec<Arg> {
    let mut cursor = Cursor {
        text: args.as_bytes(),
        at: 0,
    };
    cursor.skip();
    assert_eq!(args.as_bytes()[cursor.at], b'(', "{args}");
    cursor.at += 1;
    cursor.items(b')')
}

struct Walk<'a> {
    old: &'a StepFile,
    new: &'a StepFile,
    tolerance: Tolerance,
    /// Are the arguments being compared those of a `PLANE`?
    in_plane: bool,
    paired: HashSet<(u64, u64)>,
    reached_old: HashSet<u64>,
    reached_new: HashSet<u64>,
}

impl Walk<'_> {
    fn pair(&mut self, o: u64, n: u64) -> Result<(), String> {
        if !self.paired.insert((o, n)) {
            return Ok(());
        }
        let (old, new) = (self.old, self.new);
        let a = old
            .entities
            .get(&o)
            .ok_or_else(|| format!("the old file refers to #{o}, which it does not define"))?;
        let b = new
            .entities
            .get(&n)
            .ok_or_else(|| format!("the new file refers to #{n}, which it does not define"))?;
        self.reached_old.insert(o);
        self.reached_new.insert(n);
        if a.name != b.name {
            return Err(format!(
                "old #{o} is a {:?} and new #{n} a {:?}",
                a.name, b.name
            ));
        }
        let (args_a, args_b) = (parse(&a.args), parse(&b.args));
        if a.name == "UNCERTAINTY_MEASURE_WITH_UNIT" {
            return self
                .uncertainty(&args_a, &args_b)
                .map_err(|why| format!("old #{o} {} vs new #{n}: {why}", a.name));
        }
        let allowed = match a.name.as_str() {
            "CARTESIAN_POINT" if self.in_plane => self.tolerance.plane,
            "CARTESIAN_POINT" => self.tolerance.position,
            "DIRECTION" => self.tolerance.direction,
            _ => 0.0,
        };
        let was = self.in_plane;
        self.in_plane = a.name == "PLANE" || (was && a.name == "AXIS2_PLACEMENT_3D");
        let result = self
            .args(&args_a, &args_b, allowed)
            .map_err(|why| format!("old #{o} {} vs new #{n}: {why}", a.name));
        self.in_plane = was;
        result
    }

    /// The uncertainty of the new file may be larger than that of the old one (the writer now
    /// counts the vertices of circles and curves too) and may not be smaller; the rest is equal.
    fn uncertainty(&mut self, old: &[Arg], new: &[Arg]) -> Result<(), String> {
        let value = |args: &[Arg]| match args.first() {
            Some(Arg::Typed(name, v)) if name == "LENGTH_MEASURE" => match v[..] {
                [Arg::Real(u)] => Some(u),
                _ => None,
            },
            _ => None,
        };
        let (Some(was), Some(is)) = (value(old), value(new)) else {
            return Err("the uncertainty is not a length measure".to_string());
        };
        if is < was {
            return Err(format!(
                "the new file declares {is:e}, less than the old one's {was:e}"
            ));
        }
        self.args(&old[1..], &new[1..], 0.0)
    }

    fn args(&mut self, old: &[Arg], new: &[Arg], allowed: f64) -> Result<(), String> {
        if old.len() != new.len() {
            return Err(format!("{} arguments against {}", old.len(), new.len()));
        }
        for (k, (a, b)) in old.iter().zip(new).enumerate() {
            let same = match (a, b) {
                (Arg::Ref(o), Arg::Ref(n)) => self.pair(*o, *n),
                (Arg::List(x), Arg::List(y)) => self.args(x, y, allowed),
                (Arg::Typed(p, x), Arg::Typed(q, y)) if p == q => self.args(x, y, allowed),
                (Arg::Real(x), Arg::Real(y)) if (x - y).abs() <= allowed => Ok(()),
                (Arg::Int(x), Arg::Int(y)) if x == y => Ok(()),
                (Arg::Real(x), Arg::Int(y)) | (Arg::Int(y), Arg::Real(x)) if *x == *y as f64 => {
                    Ok(())
                }
                (Arg::Text(x), Arg::Text(y)) | (Arg::Enum(x), Arg::Enum(y)) if x == y => Ok(()),
                (Arg::Star, Arg::Star) | (Arg::Dollar, Arg::Dollar) => Ok(()),
                _ => Err(format!("{a:?} against {b:?}")),
            };
            same.map_err(|why| format!("argument {}: {why}", k + 1))?;
        }
        Ok(())
    }
}

/// Is `new` the solid that `old` is? `Ok` when every entity of the two files is reached from the
/// product part and agrees with the entity it is paired with; otherwise says where they differ.
pub(crate) fn same_solid(
    old: &StepFile,
    new: &StepFile,
    tolerance: Tolerance,
) -> Result<(), String> {
    let mut walk = Walk {
        old,
        new,
        tolerance,
        in_plane: false,
        paired: HashSet::new(),
        reached_old: HashSet::new(),
        reached_new: HashSet::new(),
    };
    let product = product_entities(old);
    if product != product_entities(new) {
        return Err("the two files do not have the same unit".to_string());
    }
    for id in 1..=product {
        walk.pair(id, id)?;
    }
    for (file, reached, which) in [
        (old, &walk.reached_old, "old"),
        (new, &walk.reached_new, "new"),
    ] {
        let mut left: Vec<u64> = file
            .entities
            .keys()
            .copied()
            .filter(|id| !reached.contains(id))
            .collect();
        left.sort_unstable();
        if !left.is_empty() {
            let names: Vec<String> = left
                .iter()
                .take(5)
                .map(|id| format!("#{id} {}", file.entities[id].name))
                .collect();
            return Err(format!(
                "{} entities of the {which} file are not part of the solid: {}",
                left.len(),
                names.join(", ")
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::step::StepOptions;
    use crate::step::legacy;
    use crate::step::testkit::verify;
    use crate::testutil::{
        Tri, arc, cube, ellipse, holed_prism, model_of, pin_with_cross_hole, polygon, prism,
        revolution, rounded_box, slab_with_top_edge, square_with_round_hole, staggered_plate,
        turned, unit_cube, uv_sphere, voxels,
    };

    /// A B-rep from the triangles, written by the oracle and by the writer of the program.
    fn both(triangles: &[Tri], options: &StepOptions) -> (String, String) {
        let solid = crate::solid::prepare(&model_of(triangles)).expect("a valid solid");
        let brep = solid
            .brep(options.merge_planes, options.cylinders, options.align)
            .expect("a B-rep");
        let (mut old, mut new) = (Vec::new(), Vec::new());
        legacy::write_brep(&brep, options, &mut old).unwrap();
        crate::step::write_brep(&brep, options, &mut new).unwrap();
        (
            String::from_utf8(old).expect("ASCII"),
            String::from_utf8(new).expect("ASCII"),
        )
    }

    /// The oracle writes the usual entities (a `LINE` for every straight edge), so the writer is asked
    /// for them too.
    fn fixed_time() -> StepOptions {
        StepOptions {
            created: Some(0),
            compact: crate::step::Compact::OFF,
            ..StepOptions::default()
        }
    }

    /// The parts of the writer's tests, plain and turned about a skew axis (the name, the
    /// triangles, and whether they were turned).
    fn parts() -> Vec<(&'static str, Vec<Tri>, bool)> {
        use std::f64::consts::FRAC_PI_2;
        let (outer, inner) = square_with_round_hole(20.0, 16, 6.0);
        let hole = holed_prism(&outer, &inner, 0.0, 8.0);
        let mut turned_profile = vec![(0.0, 0.0), (5.0, 0.0)];
        turned_profile.extend(arc((3.5, 10.5), 1.5, 0.0, FRAC_PI_2, 24));
        turned_profile.push((0.0, 12.0));
        let mut dome = vec![(0.0, 0.0), (6.0, 0.0)];
        dome.extend(arc((0.0, 14.0), 6.0, 0.0, FRAC_PI_2, 24));
        let oval = holed_prism(
            &ellipse(64, 12.0, 8.0, [0.0, 0.0], 0.0),
            &ellipse(64, 5.0, 2.0, [0.0, 0.0], 0.0),
            0.0,
            6.0,
        );
        let l_bracket: Vec<[i32; 3]> = vec![[0, 0, 0], [1, 0, 0], [0, 1, 0]];
        let mut hollow = cube([0.0; 3], 10.0, false);
        hollow.extend(cube([3.0; 3], 4.0, true));
        let mut two_cavities = cube([0.0; 3], 30.0, false);
        two_cavities.extend(cube([3.0; 3], 8.0, true));
        two_cavities.extend(cube([16.0, 3.0, 3.0], 8.0, true));
        let mut ball_in_a_cavity = cube([0.0; 3], 20.0, false);
        ball_in_a_cavity.extend(cube([5.0; 3], 10.0, true));
        ball_in_a_cavity.extend(cube([8.0; 3], 4.0, false));
        let base = vec![
            ("a block with a cavity", hollow),
            ("a block with two cavities", two_cavities),
            ("a ball in a cavity", ball_in_a_cavity),
            ("cube", unit_cube()),
            ("a cube with 25.4 sides", cube([0.0; 3], 25.4, false)),
            ("a cube turned inside out", cube([0.0; 3], 2.0, true)),
            ("an L bracket", voxels(&l_bracket, 10.0)),
            ("a sphere of quads", uv_sphere(24, 36, 10.0)),
            (
                "a round pin",
                prism(&polygon(48, 5.0, [10.0, 20.0], 0.3), 0.0, 12.0),
            ),
            ("a plate with a round hole", hole),
            (
                "a chamfered pin",
                revolution(
                    &[
                        (0.0, 0.0),
                        (5.0, 0.0),
                        (5.0, 11.0),
                        (4.0, 12.0),
                        (0.0, 12.0),
                    ],
                    48,
                ),
            ),
            ("a rounded rim", revolution(&turned_profile, 48)),
            ("a dome", revolution(&dome, 48)),
            (
                "a box with every edge rounded",
                rounded_box((40.0, 30.0, 20.0), 4.0, 12),
            ),
            (
                "a slab with a rounded top edge",
                slab_with_top_edge((40.0, 30.0, 10.0), 6.0, 2.0, true, (12, 12)),
            ),
            ("an oval plate with an oval hole", oval),
            (
                "a pin with a hole across it",
                pin_with_cross_hole(6.0, 30.0, 2.5, 15.0, 48, 64, true),
            ),
            (
                "an oval plate with nodes at different heights",
                staggered_plate(
                    &|t: f64| [12.0 * t.cos(), 8.0 * t.sin()],
                    &[0.0, 1.1, 2.3, 3.9, 4.7, 6.0],
                    72,
                ),
            ),
        ];
        let mut parts = Vec::new();
        for (name, triangles) in base {
            let moved = turned(&triangles, [0.3, -0.5, 0.9], [4.0, -3.0, 2.0]);
            parts.push((name, triangles, false));
            parts.push((name, moved, true));
        }
        parts
    }

    #[test]
    fn the_oracle_and_the_writer_say_the_same_about_every_part() {
        let triangles = StepOptions {
            merge_planes: false,
            cylinders: false,
            align: false,
            ..fixed_time()
        };
        let unaligned = StepOptions {
            align: false,
            ..fixed_time()
        };
        for options in [fixed_time(), unaligned, triangles] {
            for (name, triangles, turned) in parts() {
                let (old, new) = both(&triangles, &options);
                let (a, b) = (StepFile::parse(&old), StepFile::parse(&new));
                // The new file writes a computed position to a thousandth of the uncertainty it
                // declares (which is that of the old file or more), the normal of a flat face beside a
                // curved one and the axis of a curved one with every digit where the old file wrote twelve
                // decimals, places that flat face at a point of its plane (a vertex is off it by what the
                // file declares at most), and nothing else differs.
                let tolerance = Tolerance {
                    position: 1e-3 * uncertainty(&b),
                    direction: 1e-12,
                    plane: 0.25 * uncertainty(&b),
                };
                if let Err(why) = same_solid(&a, &b, tolerance) {
                    panic!("{name}: {why}");
                }
                // and the new file is still a solid that the independent reader accepts (it judges
                // by the declared uncertainty to 1e-9, which a part that was turned does not always
                // meet, nor any part that was not made exactly parallel and perpendicular: those are
                // compared and not verified)
                if options.align && !turned {
                    assert_eq!(verify(&b).faces, verify(&a).faces, "{name}");
                }
            }
        }
    }

    /// The text of a file with its entity numbers permuted: the product part stays, the others go
    /// in the opposite order, and so do the statements.
    fn renumbered(text: &str) -> String {
        let (head, rest) = text.split_once("DATA;\n").expect("DATA");
        let (data, tail) = rest.split_once("ENDSEC;").expect("ENDSEC");
        let mut statements: Vec<(u64, String)> = Vec::new();
        for line in data.lines() {
            if line.starts_with('#') {
                let id: u64 = line[1..line.find('=').unwrap()].parse().unwrap();
                statements.push((id, line.to_string()));
            } else if let Some(last) = statements.last_mut() {
                last.1.push('\n');
                last.1.push_str(line);
            }
        }
        let top = statements.iter().map(|s| s.0).max().unwrap();
        let product = product_entities(&StepFile::parse(text));
        let map = |id: u64| {
            if id <= product {
                id
            } else {
                product + top + 1 - id
            }
        };
        let rewrite = |s: &str| {
            let mut out = String::new();
            let (mut text, mut chars) = (false, s.chars().peekable());
            while let Some(c) = chars.next() {
                if c == '\'' {
                    text = !text;
                }
                if c == '#' && !text {
                    let mut digits = String::new();
                    while let Some(d) = chars.peek().filter(|d| d.is_ascii_digit()) {
                        digits.push(*d);
                        chars.next();
                    }
                    out.push_str(&format!("#{}", map(digits.parse().unwrap())));
                } else {
                    out.push(c);
                }
            }
            out
        };
        let mut moved: Vec<(u64, String)> = statements
            .iter()
            .map(|(id, s)| (map(*id), rewrite(s)))
            .collect();
        moved.sort_by_key(|(id, _)| std::cmp::Reverse(*id));
        let mut out = format!("{head}DATA;\n");
        for (_, s) in moved.iter().filter(|(id, _)| *id > product) {
            out.push_str(s);
            out.push('\n');
        }
        for (_, s) in moved.iter().rev().filter(|(id, _)| *id <= product) {
            out.push_str(s);
            out.push('\n');
        }
        format!("{out}ENDSEC;{tail}")
    }

    fn pin() -> (String, StepFile) {
        let (text, _) = both(
            &prism(&polygon(24, 5.0, [1.0, 2.0], 0.3), 0.0, 12.0),
            &fixed_time(),
        );
        let file = StepFile::parse(&text);
        (text, file)
    }

    #[test]
    fn the_numbers_and_the_order_of_the_entities_make_no_difference() {
        let (text, file) = pin();
        let other = StepFile::parse(&renumbered(&text));
        assert_eq!(other.entities.len(), file.entities.len());
        same_solid(&file, &other, Tolerance::default()).unwrap();
        same_solid(&other, &file, Tolerance::default()).unwrap();
        // the permuted file is still a solid: only the numbers changed
        assert_eq!(verify(&other).faces, verify(&file).faces);
    }

    #[test]
    fn a_geometric_entity_written_once_instead_of_twice_makes_no_difference() {
        let (text, file) = pin();
        // two DIRECTIONs of the same numbers become one: the second is dropped and the references to
        // it go to the first
        let mut seen: std::collections::HashMap<String, u64> = Default::default();
        let mut merged: std::collections::HashMap<u64, u64> = Default::default();
        let mut ids: Vec<u64> = file.ids_named("DIRECTION");
        ids.sort_unstable();
        for id in ids {
            let first = *seen.entry(file.entities[&id].args.clone()).or_insert(id);
            if first != id {
                merged.insert(id, first);
            }
        }
        assert!(
            !merged.is_empty(),
            "the pin has directions that repeat: {text}"
        );
        let mut out = String::new();
        let (head, rest) = text.split_once("DATA;\n").unwrap();
        out.push_str(head);
        out.push_str("DATA;\n");
        let mut skipping = false;
        for line in rest.lines() {
            if line.starts_with('#') {
                let id: u64 = line[1..line.find('=').unwrap()].parse().unwrap();
                skipping = merged.contains_key(&id);
            }
            if skipping {
                continue;
            }
            let mut line = line.to_string();
            for (gone, kept) in &merged {
                line = line
                    .replace(&format!("#{gone})"), &format!("#{kept})"))
                    .replace(&format!("#{gone},"), &format!("#{kept},"));
            }
            out.push_str(&line);
            out.push('\n');
        }
        let shared = StepFile::parse(&out);
        assert!(shared.entities.len() < file.entities.len());
        same_solid(&file, &shared, Tolerance::default()).unwrap();
        same_solid(&shared, &file, Tolerance::default()).unwrap();
    }

    #[test]
    fn a_number_that_moved_is_found_unless_the_tolerance_allows_it() {
        let (text, file) = pin();
        let at = text.find("CARTESIAN_POINT('',(").unwrap() + "CARTESIAN_POINT('',(".len();
        let end = at + text[at..].find(',').unwrap();
        let x: f64 = text[at..end].parse().unwrap();
        let moved = format!("{}{}{}", &text[..at], x + 3e-7, &text[end..]);
        let other = StepFile::parse(&moved);
        let why = same_solid(&file, &other, Tolerance::default()).unwrap_err();
        assert!(why.contains("CARTESIAN_POINT"), "{why}");
        let loose = Tolerance {
            position: 1e-6,
            ..Tolerance::default()
        };
        same_solid(&file, &other, loose).unwrap();
        // a direction is judged by its own tolerance, not by that of the positions
        assert!(
            same_solid(
                &file,
                &other,
                Tolerance {
                    direction: 1e-6,
                    ..Tolerance::default()
                }
            )
            .is_err()
        );
    }

    #[test]
    fn a_swapped_reference_a_stray_entity_and_another_kind_are_found() {
        let (text, file) = pin();
        // two faces swap their surfaces
        let faces = file.ids_named("ADVANCED_FACE");
        let (a, b) = (&file.entities[&faces[0]], &file.entities[&faces[1]]);
        let surface = |args: &str| crate::step::testkit::refs(args)[1];
        let (surface_a, surface_b) = (surface(&a.args), surface(&b.args));
        assert_ne!(surface_a, surface_b);
        let line = |id: u64, args: &str| format!("#{id}=ADVANCED_FACE{args}");
        let swap = |args: &str, from: u64, to: u64| {
            args.replacen(&format!("#{from},"), &format!("#{to},"), 1)
        };
        let swapped = text
            .replacen(
                &line(faces[0], &a.args),
                &line(faces[0], &swap(&a.args, surface_a, surface_b)),
                1,
            )
            .replacen(
                &line(faces[1], &b.args),
                &line(faces[1], &swap(&b.args, surface_b, surface_a)),
                1,
            );
        assert_ne!(swapped, text);
        assert!(same_solid(&file, &StepFile::parse(&swapped), Tolerance::default()).is_err());

        // a stray entity that nothing refers to, in either file
        let stray = text.replace(
            "ENDSEC;\nEND-ISO",
            "#99999=DIRECTION('',(0.,0.,1.));\nENDSEC;\nEND-ISO",
        );
        let why = same_solid(&file, &StepFile::parse(&stray), Tolerance::default()).unwrap_err();
        assert!(why.contains("not part of the solid"), "{why}");
        let why = same_solid(&StepFile::parse(&stray), &file, Tolerance::default()).unwrap_err();
        assert!(why.contains("not part of the solid"), "{why}");
        // a different kind of entity
        let renamed = text.replacen("EDGE_CURVE(", "EDGE_LOOP(", 1);
        assert!(same_solid(&file, &StepFile::parse(&renamed), Tolerance::default()).is_err());
    }

    /// The same-named `.step` files of two folders (or two files), for the models that are too big for
    /// a unit test: the files of the program before a change in one folder and after it in the other.
    /// It reads both files whole (a model A of 150 MB takes about 1.5 GB): run it through `hv.sh`.
    ///
    /// `SOLIDIFY_STEP_OLD=<folder or file> SOLIDIFY_STEP_NEW=<folder or file> [SOLIDIFY_POSITION_TOL=1e-9]
    /// [SOLIDIFY_DIRECTION_TOL=1e-12] cargo test -p solidify-core files_of_two_folders -- --ignored --nocapture`.
    /// `SOLIDIFY_POSITION_TOL=auto` allows a thousandth of the uncertainty that each new file declares.
    #[test]
    #[ignore = "compares the files named by SOLIDIFY_STEP_OLD and SOLIDIFY_STEP_NEW"]
    fn files_of_two_folders_are_the_same_solids() {
        let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("set {name}"));
        let number = |name: &str| {
            std::env::var(name).map_or(0.0, |v| {
                if v == "auto" {
                    f64::NAN
                } else {
                    v.parse().expect("a number")
                }
            })
        };
        let (position, direction) = (
            number("SOLIDIFY_POSITION_TOL"),
            number("SOLIDIFY_DIRECTION_TOL"),
        );
        let (old, new) = (
            std::path::PathBuf::from(var("SOLIDIFY_STEP_OLD")),
            std::path::PathBuf::from(var("SOLIDIFY_STEP_NEW")),
        );
        let pairs: Vec<(std::path::PathBuf, std::path::PathBuf)> = if old.is_dir() {
            let mut names: Vec<_> = std::fs::read_dir(&old)
                .expect("the old folder")
                .filter_map(|e| e.ok().map(|e| e.file_name()))
                .filter(|n| n.to_string_lossy().ends_with(".step"))
                .collect();
            names.sort();
            names.iter().map(|n| (old.join(n), new.join(n))).collect()
        } else {
            vec![(old, new)]
        };
        assert!(!pairs.is_empty(), "no .step file to compare");
        let mut failures = Vec::new();
        for (a, b) in &pairs {
            let read = |path: &std::path::Path| {
                StepFile::parse(&std::fs::read_to_string(path).expect("a STEP file"))
            };
            let (x, y) = (read(a), read(b));
            let tolerance = Tolerance {
                position: if position.is_nan() {
                    1e-3 * uncertainty(&y)
                } else {
                    position
                },
                direction: if direction.is_nan() {
                    1e-3 * uncertainty(&y)
                } else {
                    direction
                },
                plane: 0.25 * uncertainty(&y),
            };
            let result = same_solid(&x, &y, tolerance);
            println!(
                "{}: {} entities against {}: {}",
                a.file_name().unwrap().to_string_lossy(),
                x.entities.len(),
                y.entities.len(),
                result
                    .as_ref()
                    .map_or_else(|why| why.clone(), |()| "the same solid".to_string())
            );
            if let Err(why) = result {
                failures.push(format!("{}: {why}", a.display()));
            }
        }
        assert!(
            failures.is_empty(),
            "{} of {} differ: {failures:#?}",
            failures.len(),
            pairs.len()
        );
    }

    /// The models named by `SOLIDIFY_MODELS` (paths separated by `:`), converted as the command line
    /// converts them (repaired, recognised, aligned) and written by the oracle and by the writer of
    /// the program from the one B-rep, then compared as solids (a thousandth of the uncertainty in
    /// a position, nothing in anything else): the check that does not need the old program, so it
    /// holds on the recognition of the day. It keeps both files in memory (a model A of 150 MB takes
    /// about 2 GB): run it with `--release`, through `hv.sh`.
    #[test]
    #[ignore = "converts the models named by SOLIDIFY_MODELS with both writers"]
    fn models_written_by_both_writers_are_the_same_solid() {
        let models = std::env::var("SOLIDIFY_MODELS")
            .expect("set SOLIDIFY_MODELS to paths separated by `:`");
        for path in models.split(':').filter(|p| !p.is_empty()) {
            let model = crate::load(std::path::Path::new(path)).expect("a model");
            let model = match crate::repair(&model) {
                Some(done) => done.model,
                None => model,
            };
            let solid = crate::solid::prepare(&model).expect("a solid");
            let brep = solid.brep(true, true, true).expect("a B-rep");
            let options = fixed_time();
            let (mut old, mut new) = (Vec::new(), Vec::new());
            let started = std::time::Instant::now();
            legacy::write_brep(&brep, &options, &mut old).unwrap();
            let old_time = started.elapsed();
            let started = std::time::Instant::now();
            crate::step::write_brep(&brep, &options, &mut new).unwrap();
            let new_time = started.elapsed();
            let sizes = (old.len(), new.len());
            let (a, b) = (
                StepFile::parse(&String::from_utf8(old).unwrap()),
                StepFile::parse(&String::from_utf8(new).unwrap()),
            );
            let tolerance = Tolerance {
                position: 1e-3 * uncertainty(&b),
                direction: 1e-12,
                plane: 0.25 * uncertainty(&b),
            };
            let result = same_solid(&a, &b, tolerance);
            println!(
                "{path}: {} bytes, {} entities and {:.2?} by the oracle, {} bytes, {} entities and {:.2?} now: {}",
                sizes.0,
                a.entities.len(),
                old_time,
                sizes.1,
                b.entities.len(),
                new_time,
                result
                    .as_ref()
                    .map_or_else(|why| why.clone(), |()| "the same solid".to_string())
            );
            assert!(result.is_ok(), "{path}");
        }
    }

    #[test]
    fn the_arguments_of_every_kind_are_read() {
        let args = parse("('it''s',#12,(1.5E-3,-2.,3),.T.,*,$,LENGTH_MEASURE(0.5))");
        assert_eq!(
            args,
            vec![
                Arg::Text("it's".into()),
                Arg::Ref(12),
                Arg::List(vec![Arg::Real(1.5e-3), Arg::Real(-2.0), Arg::Int(3)]),
                Arg::Enum("T".into()),
                Arg::Star,
                Arg::Dollar,
                Arg::Typed("LENGTH_MEASURE".into(), vec![Arg::Real(0.5)]),
            ]
        );
        // a complex entity: parts separated by white space only
        let parts = parse("(LENGTH_UNIT() NAMED_UNIT(*)\n  SI_UNIT(.MILLI.,.METRE.))");
        assert_eq!(parts.len(), 3);
        assert_eq!(
            parts[2],
            Arg::Typed(
                "SI_UNIT".into(),
                vec![Arg::Enum("MILLI".into()), Arg::Enum("METRE".into())]
            )
        );
    }
}
