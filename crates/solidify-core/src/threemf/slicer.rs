// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! What a slicer says about the parts of an object, next to the model.
//!
//! A 3MF written by a slicer holds the shape of each object, and also what the slicer needs
//! in order to slice it: *modifiers* (a box that changes the settings where it overlaps the
//! object), blockers and enforcers of supports, and *negative volumes* (a shape that the slicer
//! subtracts from the object: a cut). They are parts of the object and are written into the
//! model like any other mesh, so the model part alone cannot tell them from the shape: only the
//! settings file of the slicer does.
//!
//! * **PrusaSlicer** writes one mesh for an object, with the triangles of all its volumes one
//!   after the other, and `Metadata/Slic3r_PE_model.config` that gives each volume its range of
//!   triangles (`firstid` to `lastid`, both included) and its kind (`volume_type`:
//!   `ModelPart`, `NegativeVolume`, `ParameterModifier`, `SupportBlocker`, `SupportEnforcer`;
//!   older versions have `modifier` = 1).
//! * **Bambu Studio and OrcaSlicer** write each part as a mesh object of its own and the object
//!   that the build places holds a component for each; `Metadata/model_settings.config` lists
//!   the parts of each object (`<object id>` of the object that is placed, `<part id>` of the
//!   mesh object) with their kind (`subtype`: `normal_part`, `negative_part`, `modifier_part`,
//!   `support_blocker`, `support_enforcer`).
//!
//! The reader leaves out what is not the shape of the object (a modifier, a support blocker or
//! enforcer) and says so, and refuses a negative volume by name (the cut is not applied by the
//! file, only by the slicer when it slices, so the shape in the file is not the shape that is
//! printed). The settings file is metadata: when it cannot be read, or is larger than a few
//! megabytes, the model is read as if it were not there.
//!
//! Only the format of PrusaSlicer's file was checked against its documented constants, and the
//! the one real file this layout was checked on (Bambu Studio) has a single normal part: the
//! parts of other kinds in Bambu's and Orca's file are NOT checked against a real file.

use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::Event;

use super::zip::Archive;

/// The settings files of the slicers, in the order they are looked at.
const FILES: [&str; 2] = [
    "Metadata/Slic3r_PE_model.config",
    "Metadata/model_settings.config",
];
/// The largest settings file that is read.
const MAX_BYTES: u64 = 8 << 20;
/// The most volumes and parts that are kept.
const MAX_ENTRIES: usize = 100_000;
/// The most XML events that are read from one settings file.
const MAX_EVENTS: usize = 5_000_000;

/// What a slicer says a volume of an object is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// Part of the shape (not kept in the hints: it is what is read anyway).
    Part,
    /// A modifier, or a blocker or enforcer of supports: not part of the shape.
    Helper,
    /// A negative volume: a cut that the slicer applies when it slices.
    Cut,
}

impl Kind {
    /// The kind that a slicer's word stands for: `ModelPart`, `normal_part`, `NegativeVolume`,
    /// `negative_part`, `ParameterModifier`, `modifier_part`, `SupportBlocker`, `support_blocker`,
    /// `SupportEnforcer`, `support_enforcer`. Anything that is not known is a part.
    fn named(word: &str) -> Kind {
        let word = word.to_ascii_lowercase();
        if word.contains("negative") {
            Kind::Cut
        } else if ["modifier", "support", "blocker", "enforcer"]
            .iter()
            .any(|helper| word.contains(helper))
        {
            Kind::Helper
        } else {
            Kind::Part
        }
    }
}

/// What the settings files of the package say about the parts that are not the shape.
#[derive(Debug, Default)]
pub(super) struct Hints {
    /// PrusaSlicer: for an object, its volumes that are not parts, as ranges of triangles
    /// (first, last, kind).
    pub volumes: HashMap<u32, Vec<(u32, u32, Kind)>>,
    /// Bambu Studio and OrcaSlicer: for an object that is placed and one of its parts (the id of
    /// a mesh object), what kind the part is when it is not a normal one.
    pub parts: HashMap<(u32, u32), Kind>,
}

impl Hints {
    /// What the settings files of `archive` say; nothing if there are none or they cannot be
    /// read.
    pub(super) fn of(archive: &Archive<'_>) -> Hints {
        let mut hints = Hints::default();
        for name in FILES {
            let Some(entry) = archive.find(name) else {
                continue;
            };
            let Ok(bytes) = archive.read_to_vec(entry, MAX_BYTES) else {
                continue;
            };
            if let Some(found) = parse(&bytes) {
                hints.merge(found);
            }
        }
        hints
    }

    fn merge(&mut self, other: Hints) {
        for (object, mut volumes) in other.volumes {
            self.volumes.entry(object).or_default().append(&mut volumes);
        }
        self.parts.extend(other.parts);
    }

    /// The triangles of `object`, which has `triangles` of them, that are not its shape
    /// (PrusaSlicer's volumes). A volume whose range is empty, or lies outside the mesh, says
    /// nothing about it.
    pub(super) fn left_out(&self, object: u32, triangles: usize) -> LeftOut {
        let Some(volumes) = self.volumes.get(&object) else {
            return LeftOut::default();
        };
        let inside: Vec<(u32, u32, Kind)> = volumes
            .iter()
            .copied()
            .filter(|&(first, last, _)| first <= last && (first as usize) < triangles)
            .collect();
        let mut ranges: Vec<(u32, u32)> = inside
            .iter()
            .filter(|&&(_, _, kind)| kind == Kind::Helper)
            .map(|&(first, last, _)| (first, last))
            .collect();
        let volumes_left_out = ranges.len();
        ranges.sort_unstable();
        let mut merged: Vec<(u32, u32)> = Vec::with_capacity(ranges.len());
        for (first, last) in ranges {
            match merged.last_mut() {
                Some(previous) if first <= previous.1.saturating_add(1) => {
                    previous.1 = previous.1.max(last);
                }
                _ => merged.push((first, last)),
            }
        }
        LeftOut {
            ranges: merged,
            volumes: volumes_left_out,
            has_cut: inside.iter().any(|&(_, _, kind)| kind == Kind::Cut),
        }
    }
}

/// The triangles of one object that are not its shape.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct LeftOut {
    /// Ranges of triangle numbers (first, last, both included) that do not overlap or touch,
    /// in order.
    pub ranges: Vec<(u32, u32)>,
    /// How many volumes they are made of.
    pub volumes: usize,
    /// Whether one of the volumes of the object is a cut.
    pub has_cut: bool,
}

impl LeftOut {
    /// Whether triangle number `index` is among them, given the `position` in the ranges
    /// that the previous triangle left off at (the triangles are asked in order).
    pub(super) fn contains(&self, index: usize, position: &mut usize) -> bool {
        while let Some(&(_, last)) = self.ranges.get(*position) {
            if (last as usize) < index {
                *position += 1;
            } else {
                break;
            }
        }
        self.ranges
            .get(*position)
            .is_some_and(|&(first, _)| first as usize <= index)
    }
}

/// The attribute `name` of `element` as text.
fn attribute(element: &quick_xml::events::BytesStart<'_>, name: &[u8]) -> Option<String> {
    element
        .attributes()
        .with_checks(false)
        .flatten()
        .find(|attribute| attribute.key.as_ref() == name)
        .and_then(|attribute| {
            attribute
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .ok()
                .map(std::borrow::Cow::into_owned)
        })
}

fn number(element: &quick_xml::events::BytesStart<'_>, name: &[u8]) -> Option<u32> {
    attribute(element, name)?.trim().parse().ok()
}

/// The hints in one settings file; `None` when it is not XML that can be read.
fn parse(bytes: &[u8]) -> Option<Hints> {
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().expand_empty_elements = true;
    let mut buf = Vec::new();
    let mut hints = Hints::default();
    let mut object: Option<u32> = None;
    // A volume of PrusaSlicer's file that is open: its range and what its metadata say.
    let mut volume: Option<(u32, u32, Kind)> = None;
    let mut entries = 0usize;
    for events in 0.. {
        if events > MAX_EVENTS {
            return None;
        }
        match reader.read_event_into(&mut buf).ok()? {
            Event::Start(e) => match e.local_name().as_ref() {
                b"object" => object = number(&e, b"id"),
                b"volume" => {
                    volume = match (number(&e, b"firstid"), number(&e, b"lastid")) {
                        (Some(first), Some(last)) => Some((first, last, Kind::Part)),
                        _ => None,
                    };
                }
                b"metadata" => {
                    if let Some(open) = &mut volume {
                        let key = attribute(&e, b"key").unwrap_or_default();
                        let value = attribute(&e, b"value").unwrap_or_default();
                        match key.as_str() {
                            "volume_type" => open.2 = Kind::named(&value),
                            // The older way: `modifier` = 1.
                            "modifier" if value.trim() == "1" => open.2 = Kind::Helper,
                            _ => {}
                        }
                    }
                }
                b"part" => {
                    if let (Some(object), Some(part)) = (object, number(&e, b"id")) {
                        let kind =
                            attribute(&e, b"subtype").map_or(Kind::Part, |s| Kind::named(&s));
                        if kind != Kind::Part {
                            entries += 1;
                            if entries > MAX_ENTRIES {
                                return None;
                            }
                            hints.parts.insert((object, part), kind);
                        }
                    }
                }
                _ => {}
            },
            Event::End(e) => match e.local_name().as_ref() {
                b"volume" => {
                    if let (Some(object), Some(open)) = (object, volume.take())
                        && open.2 != Kind::Part
                    {
                        entries += 1;
                        if entries > MAX_ENTRIES {
                            return None;
                        }
                        hints.volumes.entry(object).or_default().push(open);
                    }
                }
                b"object" => object = None,
                _ => {}
            },
            Event::DocType(_) => return None,
            Event::Eof => return Some(hints),
            _ => {}
        }
        buf.clear();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_the_slicers_name_three_kinds() {
        for word in ["ModelPart", "normal_part", "", "something else"] {
            assert_eq!(Kind::named(word), Kind::Part, "{word}");
        }
        for word in [
            "ParameterModifier",
            "modifier_part",
            "SupportBlocker",
            "support_blocker",
            "SupportEnforcer",
            "support_enforcer",
        ] {
            assert_eq!(Kind::named(word), Kind::Helper, "{word}");
        }
        for word in ["NegativeVolume", "negative_part"] {
            assert_eq!(Kind::named(word), Kind::Cut, "{word}");
        }
    }

    #[test]
    fn prusaslicers_volumes_are_read_with_their_ranges_and_the_old_modifier_flag() {
        let hints = parse(
            br#"<?xml version="1.0"?><config>
            <object id="1" instances_count="1">
              <metadata type="object" key="name" value="a"/>
              <volume firstid="0" lastid="11"><metadata type="volume" key="volume_type" value="ModelPart"/></volume>
              <volume firstid="12" lastid="23"><metadata type="volume" key="volume_type" value="ParameterModifier"/></volume>
              <volume firstid="24" lastid="29"><metadata type="volume" key="modifier" value="1"/></volume>
              <volume firstid="30" lastid="35"><metadata type="volume" key="volume_type" value="NegativeVolume"/></volume>
            </object>
            <object id="2"><volume firstid="0" lastid="5"><metadata type="volume" key="modifier" value="0"/></volume></object>
            </config>"#,
        )
        .unwrap();
        assert_eq!(
            hints.volumes[&1],
            [
                (12, 23, Kind::Helper),
                (24, 29, Kind::Helper),
                (30, 35, Kind::Cut)
            ]
        );
        assert!(!hints.volumes.contains_key(&2), "modifier = 0 is a part");
        let one = hints.left_out(1, 36);
        assert!(one.has_cut, "a cut among them");
        assert_eq!((one.ranges.clone(), one.volumes), (vec![(12, 29)], 2));
        // A mesh that ends before the volumes begin has none of them.
        let short = hints.left_out(1, 12);
        assert!(!short.has_cut && short == LeftOut::default());
        assert_eq!(hints.left_out(2, 36), LeftOut::default());
        assert_eq!(hints.left_out(3, 36), LeftOut::default());
    }

    #[test]
    fn ranges_that_touch_or_overlap_are_one() {
        let mut hints = Hints::default();
        hints.volumes.insert(
            1,
            vec![
                (20, 29, Kind::Helper),
                (0, 9, Kind::Helper),
                (10, 12, Kind::Helper),
                (25, 40, Kind::Helper),
                (50, 49, Kind::Helper),
            ],
        );
        // The last one is empty (it ends before it begins): it is neither counted nor kept.
        let left = hints.left_out(1, 100);
        assert_eq!(
            (left.ranges.clone(), left.volumes),
            (vec![(0, 12), (20, 40)], 4)
        );
        // Asked for in order, as the triangles are, it says which ones are in.
        let mut position = 0;
        let inside: Vec<usize> = (0..45)
            .filter(|&index| left.contains(index, &mut position))
            .collect();
        let wanted: Vec<usize> = (0..=12).chain(20..=40).collect();
        assert_eq!(inside, wanted);
    }

    #[test]
    fn bambus_parts_are_read_by_the_object_that_is_placed_and_the_id_of_the_part() {
        let hints = parse(
            br#"<?xml version="1.0"?><config>
            <object id="3"><metadata key="name" value="a"/>
              <part id="1" subtype="normal_part"><metadata key="name" value="a"/></part>
              <part id="2" subtype="modifier_part"/>
              <part id="4" subtype="negative_part"/>
              <part id="5" subtype="support_blocker"/>
            </object>
            <plate><model_instance><metadata key="object_id" value="3"/></model_instance></plate>
            </config>"#,
        )
        .unwrap();
        assert_eq!(hints.parts.len(), 3);
        assert_eq!(hints.parts[&(3, 2)], Kind::Helper);
        assert_eq!(hints.parts[&(3, 4)], Kind::Cut);
        assert_eq!(hints.parts[&(3, 5)], Kind::Helper);
        assert!(!hints.parts.contains_key(&(3, 1)));
    }

    #[test]
    fn a_file_that_is_not_xml_or_has_a_doctype_says_nothing() {
        assert!(parse(b"; layer_height = 0.2\n").is_some_and(|h| h.parts.is_empty()));
        assert!(parse(b"<config><object id=\"1\">").is_some_and(|h| h.volumes.is_empty()));
        assert!(parse(b"<!DOCTYPE x [<!ENTITY a 'b'>]><config/>").is_none());
        assert!(parse(b"<config><object id=\"1\"></config>").is_none());
    }
}
