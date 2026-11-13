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
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Warning::TrailingBytes(n) => {
                write!(f, "ignored {n} trailing bytes after the last triangle")
            }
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
        assert!(
            Warning::SkippedObjects(2)
                .to_string()
                .ends_with("were left out: 2")
        );
    }
}
