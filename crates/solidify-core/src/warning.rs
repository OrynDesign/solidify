// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Things worth telling the user that do not stop the work.

use std::fmt;

/// A notice produced while reading or exporting a model.
///
/// It is data rather than a sentence so that a user interface can word it in
/// any language; [`Display`](fmt::Display) gives the English text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warning {
    /// A binary STL had this many bytes after its last triangle; they were ignored.
    TrailingBytes(usize),
    /// The count of triangles in the header of a binary STL was smaller than what the file
    /// holds (a writer that streams the triangles leaves 0 there): the size of the file
    /// was believed, and every whole triangle in it was read.
    TriangleCountFromSize {
        /// The count in the header.
        declared: usize,
        /// The triangles the file holds, all of which were read.
        found: usize,
    },
    /// Every normal pointed inwards, so the model was turned inside out for the export.
    TurnedInsideOut,
    /// This many triangles that had collapsed to a line were left out of the export.
    DroppedTriangles(usize),
    /// The repair merged this many corners with another one a hair away (a crack).
    WeldedVertices(usize),
    /// The repair removed this many triangles that had no area.
    RemovedDegenerateTriangles(usize),
    /// The repair removed this many repeated triangles, or triangles that cancel
    /// out (the same triangle facing both ways).
    RemovedDuplicateTriangles(usize),
    /// The repair turned this many triangles around so that neighbours agree on
    /// which side is outside.
    FlippedTriangles(usize),
    /// The repair closed holes with triangles between their own corners.
    FilledHoles {
        /// Holes that were closed.
        holes: usize,
        /// Triangles added to close them.
        triangles: usize,
    },
    /// This many objects of the file are not part of the model (supports, surfaces,
    /// helper objects) and were left out.
    SkippedObjects(usize),
    /// This many objects of the file hold no triangles and were left out.
    EmptyObjects(usize),
    /// The objects of the file were written together, as solids of one file.
    ObjectsTogether {
        /// Objects of the file that were written.
        objects: usize,
        /// Solids they make in the file (an object may hold several).
        solids: usize,
    },
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Warning::TrailingBytes(n) => {
                write!(f, "ignored {n} trailing bytes after the last triangle")
            }
            Warning::TriangleCountFromSize { declared, found } => write!(
                f,
                "the header declares {declared} triangles but the file holds {found}: all {found} were read"
            ),
            Warning::TurnedInsideOut => f.write_str(
                "every normal pointed inwards: the model was turned inside out so the solid \
                 faces outwards",
            ),
            Warning::DroppedTriangles(n) => {
                write!(
                    f,
                    "{n} triangles that had collapsed to a line were left out"
                )
            }
            Warning::WeldedVertices(n) => {
                write!(f, "repair: {n} corners merged with a neighbour a hair away")
            }
            Warning::RemovedDegenerateTriangles(n) => {
                write!(f, "repair: {n} triangles with no area removed")
            }
            Warning::RemovedDuplicateTriangles(n) => {
                write!(f, "repair: {n} repeated triangles removed")
            }
            Warning::FlippedTriangles(n) => {
                write!(f, "repair: {n} triangles turned around to face outwards")
            }
            Warning::FilledHoles { holes, triangles } => {
                write!(f, "repair: {holes} holes closed with {triangles} triangles")
            }
            Warning::SkippedObjects(n) => write!(
                f,
                "objects that are not part of the model (supports, surfaces, helpers) were left out: {n}"
            ),
            Warning::EmptyObjects(n) => {
                write!(f, "objects that hold no triangles were left out: {n}")
            }
            Warning::ObjectsTogether { objects, solids } => write!(
                f,
                "{objects} objects were written together as {solids} solids in one file"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings_read_as_the_english_sentences_the_command_line_prints() {
        assert_eq!(
            Warning::TrailingBytes(7).to_string(),
            "ignored 7 trailing bytes after the last triangle"
        );
        assert_eq!(
            Warning::DroppedTriangles(3).to_string(),
            "3 triangles that had collapsed to a line were left out"
        );
        assert!(Warning::TurnedInsideOut.to_string().contains("inside out"));
        assert_eq!(
            Warning::TriangleCountFromSize {
                declared: 0,
                found: 12
            }
            .to_string(),
            "the header declares 0 triangles but the file holds 12: all 12 were read"
        );
        assert!(
            Warning::SkippedObjects(2)
                .to_string()
                .ends_with("were left out: 2")
        );
    }
}
