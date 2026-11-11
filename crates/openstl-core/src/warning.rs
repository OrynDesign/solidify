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
    }
}
