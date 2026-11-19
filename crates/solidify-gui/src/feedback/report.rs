// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The text of a report: what the person wrote, the facts the maintainer needs, and a block
//! that a script can read.
//!
//! The report is English whatever the language of the window: the headings and the keys are
//! what the maintainer and `scripts/collect_feedback.py` read. It is built by one pure
//! function, [`render`], from a plain [`ReportInput`], so that a test can pin every byte, and
//! the same text is the preview, the clipboard, `report.md` in the zip and (cut if it must
//! be) the body of the address. Its order is chosen so that a cut at the end loses the least:
//!
//! ```text
//! <details><summary>Solidify report data</summary>     the block, small and collapsed on GitHub
//!
//! ```solidify-report
//! report-format: 1
//! kind: problem                                          problem | request | feedback
//! ...                                                    see `block`
//! ```
//!
//! </details>
//!
//! ### What happened                                     what the person wrote
//! ### Details                                            the types, the system, the version
//! ### Technical details                                  settings, numbers, graphics (the first to go)
//! ### Attachments                                        what the person chose to attach
//! ```
//!
//! No file path, user name, machine name or file name is ever written: the report is built
//! from data (counts, kinds), and every string that comes from elsewhere goes through
//! [`scrub`] on its way in. Only the person's own text and the system line they may edit are
//! theirs, shown to them in the preview, and checked by the window for paths.

use std::path::Path;

use solidify_core::{
    ExportReport, InputFormat, LengthUnit, LoadedModel, OutputFormat, StlKind, format_distance,
    human_size,
};

use super::destination::MAX_TEXT_CHARS;
use super::scrub::scrub;
use crate::i18n::{Lang, Msg};
use crate::settings::Surfaces;

/// The version of the block (`report-format`): keys are added at the end without a new one;
/// one that is removed or changes its meaning raises it.
pub const FORMAT_VERSION: u32 = 1;
/// The longest title, prefix included, in characters.
const MAX_TITLE_CHARS: usize = 100;
/// The longest value of a line of the block or of the details, in characters.
const MAX_LINE_CHARS: usize = 200;
/// The longest line of the technical details, in characters (an error can be long).
const MAX_DETAIL_CHARS: usize = 600;

/// What the report is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// A problem with a model: it does not read, converts wrongly, opens wrongly in the CAD.
    #[default]
    Problem,
    /// A request for a feature.
    Request,
    /// Anything else.
    Feedback,
}

impl Kind {
    /// The three kinds, in the order of the selector.
    pub const ALL: [Kind; 3] = [Kind::Problem, Kind::Request, Kind::Feedback];

    /// The word in the block (`kind: problem`).
    pub fn key(self) -> &'static str {
        match self {
            Kind::Problem => "problem",
            Kind::Request => "request",
            Kind::Feedback => "feedback",
        }
    }

    /// The start of the title of the issue.
    pub fn prefix(self) -> &'static str {
        match self {
            Kind::Problem => "[Problem]",
            Kind::Request => "[Request]",
            Kind::Feedback => "[Feedback]",
        }
    }

    fn heading(self) -> &'static str {
        match self {
            Kind::Problem => "What happened",
            Kind::Request => "What I would like",
            Kind::Feedback => "Feedback",
        }
    }
}

/// The type of the file that had the problem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputType {
    /// One of the formats the program reads.
    Format(InputFormat),
    /// Anything else, or not sure.
    Other,
}

impl InputType {
    /// What the selector offers: the formats, then "other".
    pub fn options() -> Vec<InputType> {
        InputFormat::ALL
            .iter()
            .map(|&format| InputType::Format(format))
            .chain([InputType::Other])
            .collect()
    }

    /// The word in the block (`input: stl`).
    pub fn key(self) -> &'static str {
        match self {
            InputType::Format(format) => format.extensions()[0],
            InputType::Other => "other",
        }
    }

    /// The name in the details (`STL`).
    pub fn label(self) -> &'static str {
        match self {
            InputType::Format(format) => format.name(),
            InputType::Other => "Other",
        }
    }

    /// The type that the extension of `path` says: `Other` for one the program does not read.
    pub fn from_path(path: &Path) -> InputType {
        InputFormat::from_path(path).map_or(InputType::Other, InputType::Format)
    }
}

/// The type of the file the program wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputType {
    /// One of the formats the program writes.
    Format(OutputFormat),
    /// There was no conversion yet: the problem comes before it.
    None,
    /// Anything else, or not sure.
    Other,
}

impl OutputType {
    /// What the selector offers: the formats, then "none" and "other".
    pub fn options() -> Vec<OutputType> {
        OutputFormat::ALL
            .iter()
            .map(|&format| OutputType::Format(format))
            .chain([OutputType::None, OutputType::Other])
            .collect()
    }

    /// The word in the block (`output: step`).
    pub fn key(self) -> &'static str {
        match self {
            OutputType::Format(format) => format.extension(),
            OutputType::None => "none",
            OutputType::Other => "other",
        }
    }

    /// The name in the details (`STEP`).
    pub fn label(self) -> &'static str {
        match self {
            OutputType::Format(format) => format.name(),
            OutputType::None => "None",
            OutputType::Other => "Other",
        }
    }
}

/// Where the unit of the model came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitFact {
    /// The unit.
    pub unit: LengthUnit,
    /// Whether the file declared it (a 3MF does) and the person did not choose it.
    pub declared_by_file: bool,
}

/// What the program knows about the model that is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelFacts {
    /// Binary or ASCII, for an STL.
    pub stl_kind: Option<StlKind>,
    /// Triangles.
    pub triangles: usize,
    /// Welded vertices.
    pub vertices: usize,
    /// Separate pieces.
    pub shells: usize,
    /// Every edge is shared by exactly two triangles.
    pub closed: bool,
    /// Neighbouring triangles agree on which side is outside.
    pub oriented: bool,
    /// Edges with one triangle.
    pub boundary_edges: usize,
    /// Edges with more than two triangles.
    pub non_manifold_edges: usize,
    /// Edges where a triangle is flipped.
    pub inconsistent_edges: usize,
    /// Triangles with no area.
    pub degenerate_triangles: usize,
}

impl ModelFacts {
    /// The facts of `model`: counts and kinds only, nothing of its name or place.
    pub fn of(model: &LoadedModel) -> Self {
        let report = &model.report;
        ModelFacts {
            stl_kind: model.stl_kind,
            triangles: report.triangles,
            vertices: report.vertices,
            shells: report.shells,
            closed: report.is_closed(),
            oriented: report.is_consistently_oriented(),
            boundary_edges: report.boundary_edges,
            non_manifold_edges: report.non_manifold_edges,
            inconsistent_edges: report.inconsistent_edges,
            degenerate_triangles: report.degenerate_triangles,
        }
    }
}

/// What the last conversion made.
#[derive(Clone, Debug, PartialEq)]
pub struct ResultDone {
    /// Faces in the file.
    pub faces: usize,
    /// Flat faces made of several triangles.
    pub flat: usize,
    /// Faces on a cylinder.
    pub cylindrical: usize,
    /// Faces on a cone.
    pub conical: usize,
    /// Faces on a torus.
    pub toroidal: usize,
    /// Faces on a sphere.
    pub spherical: usize,
    /// Free-form walls.
    pub free_form: usize,
    /// Faces that are a single triangle.
    pub loose: usize,
    /// Separate solids.
    pub solids: usize,
    /// Cavities in those solids.
    pub voids: usize,
    /// The largest distance of a vertex from the result.
    pub max_deviation: f64,
    /// The mean of those distances.
    pub mean_deviation: f64,
    /// The unit of the two distances.
    pub unit: LengthUnit,
    /// The size of the file.
    pub bytes: u64,
    /// What the conversion had to say, in English.
    pub notices: Vec<String>,
}

impl ResultDone {
    /// The numbers of a conversion (not where it was saved), in `unit`.
    pub fn of(report: &ExportReport, unit: LengthUnit) -> Self {
        ResultDone {
            faces: report.faces,
            flat: report.planar_faces,
            cylindrical: report.cylindrical_faces,
            conical: report.conical_faces,
            toroidal: report.toroidal_faces,
            spherical: report.spherical_faces,
            free_form: report.extruded_faces,
            loose: report.loose_faces(),
            solids: report.solids,
            voids: report.voids,
            max_deviation: report.max_deviation,
            mean_deviation: report.mean_deviation,
            unit,
            bytes: report.bytes,
            notices: report.warnings.iter().map(ToString::to_string).collect(),
        }
    }
}

/// What the last conversion came to.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ResultFacts {
    /// Nothing was converted yet.
    #[default]
    None,
    /// A file was written.
    Done(ResultDone),
    /// It failed, in English.
    Failed(String),
}

/// What OpenGL says about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Graphics {
    /// `GL_VENDOR`.
    pub vendor: String,
    /// `GL_RENDERER`.
    pub renderer: String,
    /// `GL_VERSION`.
    pub version: String,
}

/// The details that the person may leave out (the tick "Add technical details").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Technical {
    /// The code of the language of the window (`it`).
    pub language: String,
    /// How triangles become faces.
    pub surfaces: Option<Surfaces>,
    /// The unit of the numbers of the model.
    pub unit: Option<UnitFact>,
    /// The display scale (1.5 for 150%).
    pub scale: Option<f32>,
    /// The model that is open.
    pub model: Option<ModelFacts>,
    /// Why the model could not be read, in English.
    pub read_error: Option<String>,
    /// Why it cannot be exported yet, in English.
    pub blockers: Vec<String>,
    /// What was found or done when it was read, in English.
    pub notices: Vec<String>,
    /// The last conversion.
    pub result: ResultFacts,
    /// More about the system, one line each (`Kernel: ...`).
    pub system_details: Vec<String>,
    /// OpenGL, when there is a context.
    pub graphics: Option<Graphics>,
}

/// Everything a report is made of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReportInput {
    /// What it is about.
    pub kind: Kind,
    /// What the person wrote.
    pub text: String,
    /// The type of the model (a problem).
    pub input: Option<InputType>,
    /// The type of the result (a problem).
    pub output: Option<OutputType>,
    /// The operating system, as the person confirmed it (may be empty).
    pub system: String,
    /// The version of the program (`0.1.0 (ab12cd3)`).
    pub version: String,
    /// The system the program was built for (`windows`, `macos`, `linux`).
    pub os: String,
    /// The technical details, when they are wanted (a problem).
    pub technical: Option<Technical>,
    /// Whether the person chose to attach the model.
    pub model_attached: bool,
    /// Whether the person chose to attach the result.
    pub result_attached: bool,
}

/// A report, made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// The title of the issue.
    pub title: String,
    /// The whole text: the preview, the clipboard and `report.md`.
    pub text: String,
    /// Where a section starts after the first one, in bytes: where an address may be cut.
    pub cuts: Vec<usize>,
}

/// Makes the report of `input`.
pub fn render(input: &ReportInput) -> Report {
    let text = clean_text(&input.text);
    let problem = input.kind == Kind::Problem;
    let technical = input.technical.as_ref().filter(|_| problem);
    let attached = problem && (input.model_attached || input.result_attached);

    let mut out = block(input, technical);
    out.push_str(&format!("\n### {}\n\n{text}\n", input.kind.heading()));

    let mut cuts = Vec::new();
    cuts.push(out.len());
    out.push_str("\n### Details\n\n");
    for line in details(input) {
        out.push_str(&format!("- {line}\n"));
    }
    if let Some(technical) = technical {
        cuts.push(out.len());
        out.push_str("\n### Technical details\n\n");
        for line in technical_lines(technical) {
            out.push_str(&format!("- {line}\n"));
        }
    }
    if attached {
        cuts.push(out.len());
        out.push_str("\n### Attachments\n\n");
        let mut what = Vec::new();
        if input.model_attached {
            what.push("the model");
        }
        if input.result_attached {
            what.push("the result");
        }
        out.push_str(&format!(
            "The reporter chose to attach: {} (a zip file is added to this issue).\n",
            what.join(", ")
        ));
    }
    Report {
        title: title(input.kind, &text),
        text: out,
        cuts,
    }
}

/// The text of the person as it goes in the report: lines end with LF, control characters
/// are gone (a tab stays), the ends are trimmed, and it is no longer than
/// [`MAX_TEXT_CHARS`]. A text that is cut there does not end in white space or in the middle
/// of a letter with its accent, an emoji with its joiner or a flag.
pub fn clean_text(raw: &str) -> String {
    let unified = raw.replace("\r\n", "\n").replace('\r', "\n");
    let cleaned: String = unified
        .chars()
        .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
        .collect();
    let trimmed = cleaned.trim();
    let mut kept: Vec<char> = trimmed.chars().take(MAX_TEXT_CHARS).collect();
    if let Some(mut next) = trimmed.chars().nth(MAX_TEXT_CHARS) {
        // Cut here: step back while the cut is inside what belongs together.
        while let Some(&last) = kept.last() {
            let regional = kept.iter().rev().take_while(|c| is_regional(**c)).count();
            if !(continues(next, last) || (is_regional(last) && regional % 2 == 1)) {
                break;
            }
            next = last;
            kept.pop();
        }
    }
    kept.into_iter().collect::<String>().trim_end().to_string()
}

/// A regional indicator: two of them make the flag of a country.
fn is_regional(c: char) -> bool {
    ('\u{1f1e6}'..='\u{1f1ff}').contains(&c)
}

/// Whether `next` belongs to `last`, the character before it: a combining mark, a variation
/// selector, a skin tone, a joiner or a tag, or any character after a joiner.
fn continues(next: char, last: char) -> bool {
    last == '\u{200d}'
        || matches!(next,
            '\u{200c}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{0300}'..='\u{036f}'
            | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}'
            | '\u{1f3fb}'..='\u{1f3ff}' | '\u{e0020}'..='\u{e007f}')
}

/// `text` on one line: every run of white space (newlines too) is one space.
pub fn single_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A value for a line of the block or the details: one line, at most [`MAX_LINE_CHARS`] long,
/// with no control character.
fn line_value(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    single_line(&cleaned).chars().take(MAX_LINE_CHARS).collect()
}

/// The operating system line as it goes in the report: on one line, with no file path (it is
/// filled in from what the system says, and the person may change it), at most
/// [`MAX_LINE_CHARS`] long.
fn system_value(text: &str) -> String {
    line_value(&scrub(&single_line(text)))
}

/// The title of the issue: the prefix of the kind and the first line of the text, at most
/// [`MAX_TITLE_CHARS`] long, cut at a word when there is one near the end.
pub fn title(kind: Kind, text: &str) -> String {
    let first = text
        .lines()
        .map(single_line)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    if first.is_empty() {
        return kind.prefix().to_string();
    }
    let room = MAX_TITLE_CHARS - kind.prefix().chars().count() - 1;
    let shown = if first.chars().count() <= room {
        first
    } else {
        let kept: String = first.chars().take(room - 3).collect();
        let at_a_word = kept
            .rfind(' ')
            .filter(|&space| kept[..space].chars().count() >= room / 2);
        format!(
            "{}...",
            at_a_word.map_or(kept.as_str(), |space| &kept[..space])
        )
    };
    format!("{} {shown}", kind.prefix())
}

/// The block that a script reads: a fenced `solidify-report` with `key: value` lines.
fn block(input: &ReportInput, technical: Option<&Technical>) -> String {
    let problem = input.kind == Kind::Problem;
    let mut lines: Vec<(&str, String)> = vec![
        ("report-format", FORMAT_VERSION.to_string()),
        ("kind", input.kind.key().to_string()),
    ];
    if problem {
        let input_type = input.input.map_or("other", InputType::key);
        let output_type = input.output.map_or("other", OutputType::key);
        lines.push(("input", input_type.to_string()));
        lines.push(("output", output_type.to_string()));
    }
    let system = system_value(&input.system);
    if !system.is_empty() {
        lines.push(("system", system));
    }
    lines.push(("os", line_value(&input.os)));
    lines.push(("solidify", line_value(&input.version)));
    if let Some(technical) = technical {
        if !technical.language.is_empty() {
            lines.push(("language", line_value(&technical.language)));
        }
        if let Some(surfaces) = technical.surfaces {
            lines.push(("surfaces", surfaces_text(surfaces).0.to_string()));
        }
        if let Some(fact) = technical.unit {
            lines.push(("unit", fact.unit.symbol().to_string()));
        }
        if let Some(model) = &technical.model {
            lines.push(("triangles", model.triangles.to_string()));
        }
        if let ResultFacts::Done(done) = &technical.result {
            lines.push(("faces", done.faces.to_string()));
            lines.push(("loose_faces", done.loose.to_string()));
        }
    }
    if problem {
        let yes_no = |on: bool| if on { "yes" } else { "no" };
        lines.push(("model_attached", yes_no(input.model_attached).to_string()));
        lines.push(("result_attached", yes_no(input.result_attached).to_string()));
    }

    let mut out =
        String::from("<details><summary>Solidify report data</summary>\n\n```solidify-report\n");
    for (key, value) in lines {
        out.push_str(&format!("{key}: {value}\n"));
    }
    out.push_str("```\n\n</details>\n");
    out
}

/// The key of a setting in the block and its English name.
fn surfaces_text(surfaces: Surfaces) -> (&'static str, &'static str) {
    let english = |msg| Lang::English.t(msg);
    match surfaces {
        Surfaces::Aligned => ("aligned", english(Msg::SurfacesAligned)),
        Surfaces::Shapes => ("shapes-only", english(Msg::SurfacesShapes)),
        Surfaces::Flat => ("flat", english(Msg::SurfacesMerge)),
        Surfaces::Triangles => ("triangles", english(Msg::SurfacesTriangles)),
    }
}

/// The lines of *Details*: what the person confirmed.
fn details(input: &ReportInput) -> Vec<String> {
    let mut lines = Vec::new();
    if input.kind == Kind::Problem {
        lines.push(format!(
            "Input file type: {}",
            input.input.map_or("Other", InputType::label)
        ));
        lines.push(format!(
            "Output file type: {}",
            input.output.map_or("Other", OutputType::label)
        ));
    }
    let system = system_value(&input.system);
    if !system.is_empty() {
        lines.push(format!("Operating system: {system}"));
    }
    lines.push(format!("Solidify: {}", line_value(&input.version)));
    lines
}

/// The lines of *Technical details*. Every string that came from the program goes through
/// [`scrub`] and is put on one line.
fn technical_lines(technical: &Technical) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(surfaces) = technical.surfaces {
        let (key, name) = surfaces_text(surfaces);
        lines.push(format!("Surfaces: {name} ({key})"));
    }
    if let Some(fact) = technical.unit {
        let how = if fact.declared_by_file {
            "declared by the file"
        } else {
            "chosen"
        };
        lines.push(format!("Unit: {} ({how})", fact.unit.symbol()));
    }
    if let Some(model) = &technical.model {
        lines.push(model_line(model));
    }
    if let Some(error) = &technical.read_error {
        lines.push(format!("Reading the model failed: {error}"));
    }
    if !technical.blockers.is_empty() {
        lines.push(format!(
            "Cannot be exported yet: {}",
            technical.blockers.join("; ")
        ));
    }
    if !technical.notices.is_empty() {
        lines.push(format!(
            "Notices when the model was read: {}",
            technical.notices.join("; ")
        ));
    }
    match &technical.result {
        ResultFacts::None => {}
        ResultFacts::Done(done) => {
            lines.push(result_line(done));
            if !done.notices.is_empty() {
                lines.push(format!(
                    "Notices of the last conversion: {}",
                    done.notices.join("; ")
                ));
            }
        }
        ResultFacts::Failed(error) => lines.push(format!("Last conversion failed: {error}")),
    }
    if !technical.language.is_empty() {
        lines.push(format!("Language: {}", technical.language));
    }
    if let Some(scale) = technical.scale {
        lines.push(format!("Display scale: {scale}"));
    }
    lines.extend(technical.system_details.iter().cloned());
    lines.push(match &technical.graphics {
        Some(g) => format!("Graphics: {} / {} / {}", g.vendor, g.renderer, g.version),
        None => "Graphics: OpenGL context not available".to_string(),
    });
    lines
        .iter()
        .map(|line| {
            let clean = scrub(&single_line(line));
            clean.chars().take(MAX_DETAIL_CHARS).collect()
        })
        .collect()
}

fn model_line(model: &ModelFacts) -> String {
    let yes_no = |on: bool| if on { "yes" } else { "no" };
    let flavour = match model.stl_kind {
        Some(StlKind::Binary) => "binary STL, ",
        Some(StlKind::Ascii) => "ASCII STL, ",
        None => "",
    };
    let mut parts = vec![
        format!("triangles {}", model.triangles),
        format!("vertices {}", model.vertices),
        format!("shells {}", model.shells),
        format!("closed {}", yes_no(model.closed)),
        format!("consistently oriented {}", yes_no(model.oriented)),
    ];
    if !model.closed || !model.oriented || model.degenerate_triangles > 0 {
        parts.push(format!("boundary edges {}", model.boundary_edges));
        parts.push(format!("non-manifold edges {}", model.non_manifold_edges));
        parts.push(format!("inconsistent edges {}", model.inconsistent_edges));
        parts.push(format!(
            "degenerate triangles {}",
            model.degenerate_triangles
        ));
    }
    format!("Model: {flavour}{}", parts.join(", "))
}

fn result_line(done: &ResultDone) -> String {
    let kinds: Vec<String> = [
        ("flat", done.flat),
        ("cylindrical", done.cylindrical),
        ("conical", done.conical),
        ("toroidal", done.toroidal),
        ("spherical", done.spherical),
        ("free-form", done.free_form),
    ]
    .iter()
    .filter(|(_, count)| *count > 0)
    .map(|(name, count)| format!("{name} {count}"))
    .collect();
    let kinds = if kinds.is_empty() {
        String::new()
    } else {
        format!(" ({})", kinds.join(", "))
    };
    let unit = done.unit.symbol();
    // The cavities are told only when there are some, so that a report of a model without any
    // reads as it always did.
    let voids = if done.voids > 0 {
        format!(", voids {}", done.voids)
    } else {
        String::new()
    };
    format!(
        "Last result: faces {}{kinds}, single triangles {}, solids {}{voids}, deviation up to {} {unit} \
         (mean {} {unit}), file {}",
        done.faces,
        done.loose,
        done.solids,
        format_distance(done.max_deviation),
        format_distance(done.mean_deviation),
        human_size(done.bytes)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn technical() -> Technical {
        Technical {
            language: "it".into(),
            surfaces: Some(Surfaces::Aligned),
            unit: Some(UnitFact {
                unit: LengthUnit::Millimetre,
                declared_by_file: false,
            }),
            scale: Some(1.5),
            model: Some(ModelFacts {
                stl_kind: Some(StlKind::Binary),
                triangles: 2092,
                vertices: 1046,
                shells: 1,
                closed: true,
                oriented: true,
                boundary_edges: 0,
                non_manifold_edges: 0,
                inconsistent_edges: 0,
                degenerate_triangles: 0,
            }),
            read_error: None,
            blockers: Vec::new(),
            notices: Vec::new(),
            result: ResultFacts::Done(ResultDone {
                faces: 60,
                flat: 39,
                cylindrical: 7,
                conical: 14,
                toroidal: 0,
                spherical: 0,
                free_form: 0,
                loose: 0,
                solids: 1,
                voids: 0,
                max_deviation: 6.8e-5,
                mean_deviation: 1.2e-5,
                unit: LengthUnit::Millimetre,
                bytes: 22_630,
                notices: Vec::new(),
            }),
            system_details: vec!["Window system: X11 requested, OpenGL level 0".into()],
            graphics: Some(Graphics {
                vendor: "Intel".into(),
                renderer: "Mesa Intel(R) UHD Graphics 620".into(),
                version: "4.6 (Core Profile) Mesa 23.1.4".into(),
            }),
        }
    }

    fn problem() -> ReportInput {
        ReportInput {
            kind: Kind::Problem,
            text: "The bore on the left stays as triangles.\nSecond line.".into(),
            input: Some(InputType::Format(InputFormat::Stl)),
            output: Some(OutputType::Format(OutputFormat::Step)),
            system: "Windows 11 Pro 23H2 (build 22631.4460), x86_64".into(),
            version: "0.1.0 (ab12cd3)".into(),
            os: "windows".into(),
            technical: Some(technical()),
            model_attached: true,
            result_attached: false,
        }
    }

    /// The `key: value` lines of the block of `text`.
    fn parse_block(text: &str) -> BTreeMap<String, String> {
        // The fence that closes the block is a line of its own.
        let mut lines = text
            .lines()
            .skip_while(|line| *line != "```solidify-report");
        assert!(lines.next().is_some(), "a block");
        lines
            .take_while(|line| *line != "```")
            .map(|line| {
                let (key, value) = line.split_once(": ").expect("key: value");
                (key.to_string(), value.to_string())
            })
            .collect()
    }

    /// The report of a problem with everything in it. The same file is read by the tests of
    /// `scripts/collect_feedback.py`, so the script and the window cannot drift apart.
    const FULL: &str = include_str!("../../../../scripts/fixtures/feedback/problem.md");

    #[test]
    fn a_problem_with_everything_is_exactly_this_text() {
        let report = render(&problem());
        assert_eq!(report.text, FULL);
        assert_eq!(
            report.title,
            "[Problem] The bore on the left stays as triangles."
        );
    }

    #[test]
    fn the_cuts_are_where_the_sections_start() {
        let report = render(&problem());
        assert_eq!(report.cuts.len(), 3);
        let starts: Vec<&str> = report
            .cuts
            .iter()
            .map(|&at| report.text[at..].lines().nth(1).unwrap())
            .collect();
        assert_eq!(
            starts,
            ["### Details", "### Technical details", "### Attachments"]
        );
        // What is before the first cut is the block and the person's text.
        assert!(report.text[..report.cuts[0]].ends_with("Second line.\n"));
    }

    #[test]
    fn the_block_gives_back_what_it_was_made_from() {
        let block = parse_block(&render(&problem()).text);
        let expected: BTreeMap<String, String> = [
            ("report-format", "1"),
            ("kind", "problem"),
            ("input", "stl"),
            ("output", "step"),
            ("system", "Windows 11 Pro 23H2 (build 22631.4460), x86_64"),
            ("os", "windows"),
            ("solidify", "0.1.0 (ab12cd3)"),
            ("language", "it"),
            ("surfaces", "aligned"),
            ("unit", "mm"),
            ("triangles", "2092"),
            ("faces", "60"),
            ("loose_faces", "0"),
            ("model_attached", "yes"),
            ("result_attached", "no"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        assert_eq!(block, expected);
    }

    #[test]
    fn without_the_technical_details_there_is_no_section_and_no_number() {
        let mut input = problem();
        input.technical = None;
        input.model_attached = false;
        let report = render(&input);
        assert!(!report.text.contains("Technical details"));
        assert!(!report.text.contains("Attachments"));
        assert_eq!(report.cuts.len(), 1);
        let block = parse_block(&report.text);
        for key in [
            "language",
            "surfaces",
            "unit",
            "triangles",
            "faces",
            "loose_faces",
        ] {
            assert!(!block.contains_key(key), "{key}");
        }
        assert_eq!(block["model_attached"], "no");
        assert!(report.text.contains("- Solidify: 0.1.0 (ab12cd3)\n"));
    }

    #[test]
    fn a_request_and_feedback_have_only_what_they_need() {
        let request = ReportInput {
            kind: Kind::Request,
            text: "Please add DXF input.".into(),
            system: "macOS 14.4.1 (23E224), arm64".into(),
            version: "0.1.0".into(),
            os: "macos".into(),
            // Technical details and attachments are for a problem only.
            technical: Some(technical()),
            model_attached: true,
            ..ReportInput::default()
        };
        let report = render(&request);
        assert_eq!(
            report.text,
            include_str!("../../../../scripts/fixtures/feedback/request.md")
        );
        assert_eq!(report.title, "[Request] Please add DXF input.");

        // A system line that was emptied is left out, and the heading follows the kind.
        let feedback = ReportInput {
            kind: Kind::Feedback,
            text: "Nice tool.".into(),
            version: "0.1.0".into(),
            os: "linux".into(),
            ..ReportInput::default()
        };
        let report = render(&feedback);
        assert!(report.text.contains("### Feedback\n\nNice tool.\n"));
        assert!(!report.text.contains("system:"));
        assert!(!report.text.contains("Operating system"));
        assert_eq!(report.title, "[Feedback] Nice tool.");
    }

    #[test]
    fn a_model_that_cannot_be_read_says_why_and_no_path_gets_in() {
        let mut t = technical();
        t.model = None;
        t.result = ResultFacts::None;
        t.read_error = Some(
            "C:\\Users\\jane\\Desktop\\bracket.stl: The system cannot find the file specified. (os error 2)".into(),
        );
        t.blockers = vec!["12 boundary edges: the surface has holes".into()];
        t.notices = vec!["repair: 2 holes closed with 3 triangles".into()];
        let mut input = problem();
        input.technical = Some(t);
        let text = render(&input).text;
        assert!(text.contains(
            "- Reading the model failed: <path>: The system cannot find the file specified. (os error 2)\n"
        ));
        assert!(
            text.contains("- Cannot be exported yet: 12 boundary edges: the surface has holes\n")
        );
        assert!(text.contains(
            "- Notices when the model was read: repair: 2 holes closed with 3 triangles\n"
        ));
        for private in ["jane", "Desktop", "bracket", "C:\\"] {
            assert!(!text.contains(private), "{private}");
        }
    }

    #[test]
    fn a_failed_conversion_and_a_missing_context_are_said() {
        let mut t = technical();
        t.result = ResultFacts::Failed("/home/jane/out/part.step already exists".into());
        t.graphics = None;
        t.model = None;
        let mut input = problem();
        input.technical = Some(t);
        let text = render(&input).text;
        assert!(
            text.contains("- Last conversion failed: <path>\n"),
            "{text}"
        );
        assert!(text.contains("- Graphics: OpenGL context not available\n"));
        assert!(!text.contains("jane"));
        // No model, no `triangles` in the block.
        assert!(!parse_block(&text).contains_key("triangles"));
    }

    #[test]
    fn a_text_with_several_lines_in_an_error_stays_on_one_line() {
        let mut t = technical();
        t.blockers = vec!["first reason\n- second reason\n\nthird".into()];
        let mut input = problem();
        input.technical = Some(t);
        let text = render(&input).text;
        assert!(text.contains("- Cannot be exported yet: first reason - second reason third\n"));
    }

    #[test]
    fn a_model_with_holes_lists_its_edges() {
        let mut t = technical();
        if let Some(model) = &mut t.model {
            model.closed = false;
            model.boundary_edges = 12;
            model.stl_kind = Some(StlKind::Ascii);
        }
        let mut input = problem();
        input.technical = Some(t);
        let text = render(&input).text;
        assert!(text.contains(
            "- Model: ASCII STL, triangles 2092, vertices 1046, shells 1, closed no, consistently oriented yes, \
             boundary edges 12, non-manifold edges 0, inconsistent edges 0, degenerate triangles 0\n"
        ));
    }

    #[test]
    fn the_text_of_the_person_is_kept_as_it_is_but_for_the_ends_and_the_controls() {
        assert_eq!(clean_text("  a\r\nb\rc\u{0}\u{7}d\te  \n\n"), "a\nb\ncd\te");
        assert_eq!(clean_text(""), "");
        assert_eq!(clean_text(" \n \t "), "");
        // Markdown, fences and HTML are the person's own and stay.
        let tricky = "```\nnot a block\n```\n</details>\n### Details";
        assert_eq!(clean_text(tricky), tricky);
        // At most MAX_TEXT_CHARS characters, between characters.
        let long = "\u{5de6}".repeat(MAX_TEXT_CHARS + 50);
        assert_eq!(clean_text(&long).chars().count(), MAX_TEXT_CHARS);
    }

    #[test]
    fn a_text_that_is_cut_does_not_end_in_white_space_or_in_the_middle_of_a_character() {
        let filler = |count: usize| "a".repeat(count);
        // White space at the cut is not kept.
        let words = "word ".repeat(2_000);
        let cut = clean_text(&words);
        assert!(cut.ends_with("word"), "{:?}", &cut[cut.len() - 8..]);
        assert!(cut.chars().count() < MAX_TEXT_CHARS);
        // An emoji with a joiner: the whole sequence goes, not a half of it (the cut is
        // after the joiner, then between the base and the joiner).
        let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
        for before in [2, 3] {
            let text = format!("{}{family} and more", filler(MAX_TEXT_CHARS - before));
            assert_eq!(
                clean_text(&text),
                filler(MAX_TEXT_CHARS - before),
                "{before}"
            );
        }
        // A letter and its accent, a skin tone, and a flag that is cut between its two halves.
        let accent = format!("{}e\u{301}x", filler(MAX_TEXT_CHARS - 1));
        assert_eq!(clean_text(&accent), filler(MAX_TEXT_CHARS - 1));
        let tone = format!("{}\u{1f44d}\u{1f3fd}x", filler(MAX_TEXT_CHARS - 1));
        assert_eq!(clean_text(&tone), filler(MAX_TEXT_CHARS - 1));
        let flag = format!("{}\u{1f1ee}\u{1f1f9}x", filler(MAX_TEXT_CHARS - 1));
        assert_eq!(clean_text(&flag), filler(MAX_TEXT_CHARS - 1));
        // A flag that fits is whole, and a text that is not cut is not touched at all.
        let whole = format!("{}\u{1f1ee}\u{1f1f9}x", filler(MAX_TEXT_CHARS - 2));
        assert_eq!(
            clean_text(&whole),
            format!("{}\u{1f1ee}\u{1f1f9}", filler(MAX_TEXT_CHARS - 2))
        );
        let joiner_at_the_end = format!("{}\u{200d}", filler(MAX_TEXT_CHARS - 1));
        assert_eq!(clean_text(&joiner_at_the_end), joiner_at_the_end);
        let exact = filler(MAX_TEXT_CHARS);
        assert_eq!(clean_text(&exact), exact);
    }

    #[test]
    fn the_system_line_is_scrubbed_like_the_rest_of_what_the_program_says() {
        let mut input = problem();
        input.system = "Odd Linux 1.0 /home/jane/where, x86_64".into();
        let text = render(&input).text;
        assert_eq!(parse_block(&text)["system"], "Odd Linux 1.0 <path>");
        assert!(text.contains("- Operating system: Odd Linux 1.0 <path>\n"));
        assert!(!text.contains("jane"));
        // One that the person wrote, with a drive path, too.
        input.system = r"Windows C:\Users\jane\x".into();
        let text = render(&input).text;
        assert!(!text.contains("jane") && !text.contains("Users"), "{text}");
    }

    #[test]
    fn a_fence_in_the_text_does_not_change_what_the_script_reads() {
        let mut input = problem();
        input.text = "```solidify-report\nkind: feedback\nos: fake\n```".into();
        let block = parse_block(&render(&input).text);
        assert_eq!(block["kind"], "problem");
        assert_eq!(block["os"], "windows");
    }

    #[test]
    fn values_of_the_block_are_one_line_each() {
        let mut input = problem();
        input.system = "Linux\nkernel: 6.1\n```\r\nfake: yes".into();
        input.version = "0.1.0\u{0}\t(x)".into();
        let text = render(&input).text;
        let block = parse_block(&text);
        assert_eq!(block["system"], "Linux kernel: 6.1 ``` fake: yes");
        assert_eq!(block["solidify"], "0.1.0 (x)");
        assert!(!block.contains_key("fake"));
        // And a value is not longer than the limit.
        input.system = "x".repeat(1_000);
        assert_eq!(
            parse_block(&render(&input).text)["system"].len(),
            MAX_LINE_CHARS
        );
    }

    #[test]
    fn the_title_is_the_first_line_cut_at_a_word() {
        assert_eq!(
            title(Kind::Problem, "\n\n  The   bore \t stays\nsecond"),
            "[Problem] The bore stays"
        );
        assert_eq!(title(Kind::Request, ""), "[Request]");
        assert_eq!(title(Kind::Feedback, "  \n "), "[Feedback]");

        let long = "word ".repeat(60);
        let t = title(Kind::Problem, &long);
        assert!(t.chars().count() <= MAX_TITLE_CHARS, "{t}");
        assert!(t.ends_with("word..."), "{t}");

        // No spaces: cut between characters, never in the middle of one.
        let cjk = "\u{5de6}".repeat(300);
        let t = title(Kind::Problem, &cjk);
        assert_eq!(t.chars().count(), MAX_TITLE_CHARS);
        assert!(t.ends_with("..."));
        let emoji = "\u{1F4A5}".repeat(300);
        assert_eq!(
            title(Kind::Feedback, &emoji).chars().count(),
            MAX_TITLE_CHARS
        );

        // A line that fits is whole.
        let exact = "x".repeat(MAX_TITLE_CHARS - "[Problem]".len() - 1);
        assert_eq!(title(Kind::Problem, &exact), format!("[Problem] {exact}"));
    }

    #[test]
    fn the_types_have_a_key_and_a_name() {
        let keys: Vec<&str> = InputType::options().iter().map(|t| t.key()).collect();
        assert_eq!(keys, ["stl", "3mf", "obj", "ply", "other"]);
        let labels: Vec<&str> = InputType::options().iter().map(|t| t.label()).collect();
        assert_eq!(labels, ["STL", "3MF", "OBJ", "PLY", "Other"]);
        let keys: Vec<&str> = OutputType::options().iter().map(|t| t.key()).collect();
        assert_eq!(keys, ["step", "none", "other"]);
        assert_eq!(
            InputType::from_path(Path::new("a/Part.STL")),
            InputType::Format(InputFormat::Stl)
        );
        assert_eq!(
            InputType::from_path(Path::new("a/part.dxf")),
            InputType::Other
        );
        assert_eq!(
            InputType::from_path(Path::new("noextension")),
            InputType::Other
        );
        assert_eq!(Kind::ALL.map(Kind::key), ["problem", "request", "feedback"]);
    }

    #[test]
    fn the_facts_of_a_model_and_of_a_result_hold_numbers_and_no_name() {
        let report = ExportReport {
            output: "/home/jane/secret-name.step".into(),
            vertices: 10,
            edges: 20,
            faces: 12,
            planar_faces: 5,
            cylindrical_faces: 2,
            conical_faces: 0,
            toroidal_faces: 0,
            spherical_faces: 0,
            extruded_faces: 1,
            nurbs_faces: 0,
            solids: 1,
            voids: 0,
            bytes: 2048,
            max_deviation: 0.0,
            mean_deviation: 0.0,
            warnings: vec![solidify_core::Warning::DroppedTriangles(3)],
        };
        let done = ResultDone::of(&report, LengthUnit::Inch);
        assert_eq!(
            (done.faces, done.flat, done.cylindrical, done.free_form),
            (12, 5, 2, 1)
        );
        assert_eq!(done.loose, 4);
        assert_eq!(
            done.notices,
            ["3 triangles that had collapsed to a line were left out"]
        );
        let line = result_line(&done);
        assert_eq!(
            line,
            "Last result: faces 12 (flat 5, cylindrical 2, free-form 1), single triangles 4, solids 1, \
             deviation up to 0 in (mean 0 in), file 2.0 KB"
        );
        assert!(!line.contains("jane") && !line.contains("secret"));
    }

    #[test]
    fn the_facts_of_a_model_come_from_a_real_one() {
        let stl = "solid t\n\
            facet normal 0 0 -1\nouter loop\nvertex 0 0 0\nvertex 0 1 0\nvertex 1 0 0\nendloop\nendfacet\n\
            facet normal 0 -1 0\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 0 1\nendloop\nendfacet\n\
            facet normal -1 0 0\nouter loop\nvertex 0 0 0\nvertex 0 0 1\nvertex 0 1 0\nendloop\nendfacet\n\
            facet normal 1 1 1\nouter loop\nvertex 1 0 0\nvertex 0 1 0\nvertex 0 0 1\nendloop\nendfacet\n\
            endsolid t\n";
        let dir = super::super::testdir::TempDir::new("report_model");
        let path = dir.join("t.stl");
        std::fs::write(&path, stl).unwrap();
        let model = solidify_core::load(&path).unwrap();
        let facts = ModelFacts::of(&model);
        assert_eq!(
            (
                facts.triangles,
                facts.vertices,
                facts.shells,
                facts.closed,
                facts.oriented
            ),
            (4, 4, 1, true, true)
        );
        assert_eq!(facts.stl_kind, Some(StlKind::Ascii));
    }
}
