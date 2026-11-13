//! High-level entry points shared by the command line and the GUI.
//!
//! The flow is always the same: [`load`] a file (read, weld, validate), then
//! [`export`] the loaded model to a CAD format. Loading is separate so a UI can
//! show the validation report before the user decides to convert.

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

use crate::obj;
use crate::ply;
use crate::solid::prepare;
use crate::step::{StepOptions, StepStats, write_step};
use crate::stl::{self, StlKind};
use crate::threemf;
use crate::unit::LengthUnit;
use crate::validate::{MeshReport, analyze};
use crate::{Error, InputFormat, Mesh, OutputFormat, Result, Warning};

/// A model that has been read and validated.
#[derive(Debug)]
pub struct LoadedModel {
    /// File the model was read from.
    pub path: PathBuf,
    /// Format of that file.
    pub format: InputFormat,
    /// STL flavour, when the input is an STL file.
    pub stl_kind: Option<StlKind>,
    /// The unit the file says its numbers are in, for the formats that say so
    /// (3MF). Interfaces preselect it; nothing is scaled either way.
    pub declared_unit: Option<LengthUnit>,
    /// Triangles with welded vertices.
    pub mesh: Mesh,
    /// Validation findings.
    pub report: MeshReport,
    /// Non-fatal oddities found while reading.
    pub warnings: Vec<Warning>,
}

/// Reads and validates `path`, choosing the format from its extension.
pub fn load(path: &Path) -> Result<LoadedModel> {
    let format = InputFormat::from_path(path).ok_or_else(|| {
        let ext = path.extension().map_or_else(
            || "no extension".into(),
            |e| format!("`.{}`", e.to_string_lossy()),
        );
        Error::UnsupportedFormat(format!(
            "{ext}; supported input formats: {}",
            InputFormat::ALL
                .iter()
                .map(|f| f.name())
                .collect::<Vec<_>>()
                .join(", ")
        ))
    })?;
    load_as(path, format)
}

/// Reads and validates `path` as the given `format`, ignoring its extension.
pub fn load_as(path: &Path, format: InputFormat) -> Result<LoadedModel> {
    match format {
        InputFormat::Stl => {
            let parsed = stl::read_file(path)?;
            let report = analyze(&parsed.mesh);
            Ok(LoadedModel {
                path: path.to_path_buf(),
                format,
                stl_kind: Some(parsed.kind),
                declared_unit: None,
                mesh: parsed.mesh,
                report,
                warnings: parsed.warnings,
            })
        }
        InputFormat::ThreeMf => {
            let parsed = threemf::read_file(path)?;
            let report = analyze(&parsed.mesh);
            Ok(LoadedModel {
                path: path.to_path_buf(),
                format,
                stl_kind: None,
                declared_unit: parsed.unit,
                mesh: parsed.mesh,
                report,
                warnings: parsed.warnings,
            })
        }
        InputFormat::Obj => {
            let parsed = obj::read_file(path)?;
            let report = analyze(&parsed.mesh);
            Ok(LoadedModel {
                path: path.to_path_buf(),
                format,
                stl_kind: None,
                declared_unit: None,
                mesh: parsed.mesh,
                report,
                warnings: parsed.warnings,
            })
        }
        InputFormat::Ply => {
            let parsed = ply::read_file(path)?;
            let report = analyze(&parsed.mesh);
            Ok(LoadedModel {
                path: path.to_path_buf(),
                format,
                stl_kind: None,
                declared_unit: None,
                mesh: parsed.mesh,
                report,
                warnings: parsed.warnings,
            })
        }
    }
}

/// What the user can choose when exporting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExportOptions {
    /// Unit the coordinates of the model are expressed in.
    pub unit: LengthUnit,
    /// Replace the output file if it already exists.
    pub overwrite: bool,
}

/// How the triangles of the model become faces of the CAD file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FaceMode {
    /// As [`FaceMode::Analytic`], and then the faces that the numbers cannot tell
    /// apart are made to agree: parallel planes get one normal, a hole is square
    /// to the face it is drilled in, surfaces on one line share it, equal radii are
    /// equal. Nothing moves further than the noise of the coordinates.
    #[default]
    Aligned,
    /// Neighbouring triangles that lie in one plane become one face, with holes
    /// where the face has them, and the facets of a cylinder (a hole, a boss, a
    /// fillet) become one cylindrical face with its true radius, and the cones,
    /// tori and spheres next to it too; triangles that are not part of such a face
    /// stay faces of their own.
    Analytic,
    /// Neighbouring triangles that lie in one plane become one face, with holes
    /// where the face has them; a cylinder stays a ring of small flat faces.
    Planar,
    /// Every triangle is a face of its own.
    Triangles,
}

/// What an export did.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportReport {
    /// File that was written.
    pub output: PathBuf,
    /// Vertices in the file.
    pub vertices: usize,
    /// Edges in the file.
    pub edges: usize,
    /// Faces in the file.
    pub faces: usize,
    /// Faces in the file that are flat and made of several triangles.
    pub planar_faces: usize,
    /// Faces in the file that lie on a cylinder.
    pub cylindrical_faces: usize,
    /// Faces in the file that lie on a cone.
    pub conical_faces: usize,
    /// Faces in the file that lie on a torus.
    pub toroidal_faces: usize,
    /// Faces in the file that lie on a sphere.
    pub spherical_faces: usize,
    /// Faces in the file that are free-form walls: a curve swept along a line.
    pub extruded_faces: usize,
    /// Separate solids in the file.
    pub solids: usize,
    /// Size of the file in bytes.
    pub bytes: u64,
    /// The largest distance between a vertex of the model and the result, in the
    /// unit of the coordinates: how far the faces are from the triangles they
    /// were made of. Only the vertices are measured; a tessellated curve cuts
    /// inside the true surface between its vertices, and the result has the surface.
    pub max_deviation: f64,
    /// The mean of that distance over all the vertices.
    pub mean_deviation: f64,
    /// Things the user should know about, such as a model that was turned around.
    pub warnings: Vec<Warning>,
}

impl ExportReport {
    /// Faces on a cylinder, a cone, a torus or a sphere, and free-form walls.
    pub fn curved_faces(&self) -> usize {
        self.cylindrical_faces
            + self.conical_faces
            + self.toroidal_faces
            + self.spherical_faces
            + self.extruded_faces
    }

    /// Faces that are a single triangle: what the recognition could not merge into
    /// a flat or a curved face. The fewer, the better the conversion; with
    /// [`FaceMode::Triangles`] every face is one.
    pub fn loose_faces(&self) -> usize {
        self.faces
            .saturating_sub(self.planar_faces + self.curved_faces())
    }
}

/// Writes `model` to `output` in the given CAD `format`.
///
/// The model must be a closed, consistently oriented surface: see
/// [`export_blockers`](crate::export_blockers) for what stands in the way. The
/// file is written to a temporary name and renamed when complete, so a failure
/// never leaves a half-written file behind, and an existing file is only
/// replaced when `options.overwrite` is set.
pub fn export(
    model: &LoadedModel,
    format: OutputFormat,
    output: &Path,
    options: &ExportOptions,
) -> Result<ExportReport> {
    export_with(model, format, output, options, FaceMode::default())
}

/// [`export`] with a choice of how triangles become faces.
pub fn export_with(
    model: &LoadedModel,
    format: OutputFormat,
    output: &Path,
    options: &ExportOptions,
    faces: FaceMode,
) -> Result<ExportReport> {
    match format {
        OutputFormat::Step => export_step(model, output, options, faces),
    }
}

fn export_step(
    model: &LoadedModel,
    output: &Path,
    options: &ExportOptions,
    faces: FaceMode,
) -> Result<ExportReport> {
    check_output(&model.path, output, options)?;
    let solid = prepare(model)?;
    let warnings = solid_warnings(solid.flipped, solid.dropped_triangles);
    let step_options = step_options(&part_name(&model.path), output, options.unit, faces);
    let stats = write_atomically(output, |writer| write_step(&solid, &step_options, writer))?;
    Ok(report_of(&stats, output, warnings))
}

/// Refuses an output that is the model's own file, or that exists when it must not be
/// replaced.
pub(crate) fn check_output(model: &Path, output: &Path, options: &ExportOptions) -> Result<()> {
    if is_same_file(model, output) {
        return Err(Error::OutputIsInput(output.to_path_buf()));
    }
    if !options.overwrite && output.exists() {
        return Err(Error::OutputExists(output.to_path_buf()));
    }
    Ok(())
}

/// What `prepare` did to the mesh that the user should be told.
pub(crate) fn solid_warnings(flipped: bool, dropped_triangles: usize) -> Vec<Warning> {
    let mut warnings = Vec::new();
    if flipped {
        warnings.push(Warning::TurnedInsideOut);
    }
    if dropped_triangles > 0 {
        warnings.push(Warning::DroppedTriangles(dropped_triangles));
    }
    warnings
}

/// The name of the part: the model's file name without its extension.
pub(crate) fn part_name(model: &Path) -> String {
    model
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "part".into())
}

/// What recognition a [`FaceMode`] asks for: whether to merge planes, to find the curved
/// surfaces and to align them (the arguments of `Solid::brep`).
pub(crate) fn recognition(faces: FaceMode) -> (bool, bool, bool) {
    (
        faces != FaceMode::Triangles,
        matches!(faces, FaceMode::Aligned | FaceMode::Analytic),
        faces == FaceMode::Aligned,
    )
}

/// The options the STEP writer gets for a part, a file and a [`FaceMode`].
pub(crate) fn step_options(
    name: &str,
    output: &Path,
    unit: LengthUnit,
    faces: FaceMode,
) -> StepOptions {
    let (merge_planes, cylinders, align) = recognition(faces);
    StepOptions {
        unit,
        name: name.to_string(),
        file_name: output
            .file_name()
            .map_or_else(|| "part.step".into(), |n| n.to_string_lossy().into_owned()),
        created: None,
        merge_planes,
        cylinders,
        align,
    }
}

/// The report of an export from what the STEP writer counted.
pub(crate) fn report_of(stats: &StepStats, output: &Path, warnings: Vec<Warning>) -> ExportReport {
    ExportReport {
        output: output.to_path_buf(),
        vertices: stats.vertices,
        edges: stats.edges,
        faces: stats.faces,
        planar_faces: stats.planar_faces,
        cylindrical_faces: stats.cylindrical_faces,
        conical_faces: stats.conical_faces,
        toroidal_faces: stats.toroidal_faces,
        spherical_faces: stats.spherical_faces,
        extruded_faces: stats.extruded_faces,
        solids: stats.solids,
        bytes: stats.bytes,
        max_deviation: stats.max_distance,
        mean_deviation: stats.mean_distance,
        warnings,
    }
}

/// True when both paths exist and lead to the same file.
fn is_same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Runs `write` on a temporary file next to `path`, then moves it into place.
/// If anything fails the temporary file is removed and `path` is untouched.
pub(crate) fn write_atomically<T>(
    path: &Path,
    write: impl FnOnce(&mut BufWriter<fs::File>) -> io::Result<T>,
) -> Result<T> {
    let directory = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path.file_name().ok_or_else(|| {
        Error::io(
            path,
            io::Error::new(io::ErrorKind::InvalidInput, "no file name"),
        )
    })?;
    let mut temporary_name = OsString::from(".");
    temporary_name.push(file_name);
    temporary_name.push(".openstl-tmp");
    let temporary = directory.join(temporary_name);

    let _ = fs::remove_file(&temporary); // left over from an interrupted run
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|e| Error::io(path, e))?;
    let mut writer = BufWriter::with_capacity(1 << 20, file);
    let result = write(&mut writer).and_then(|value| writer.flush().map(|()| value));
    drop(writer); // close the file before renaming it (required on Windows)
    let outcome = result.and_then(|value| fs::rename(&temporary, path).map(|()| value));
    if outcome.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    outcome.map_err(|e| Error::io(path, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export_blockers;
    use crate::step::testkit::{StepFile, verify};
    use crate::testutil::{TempFile, binary_stl, cube, polygon, prism, unit_cube};

    #[test]
    fn load_reads_and_validates_a_binary_stl() {
        let file = TempFile::new("cube.stl", &binary_stl("cube", &unit_cube()));
        let model = load(file.path()).unwrap();
        assert_eq!(model.format, InputFormat::Stl);
        assert_eq!(model.stl_kind, Some(StlKind::Binary));
        assert_eq!(model.mesh.triangle_count(), 12);
        assert!(model.report.is_valid_solid());
        assert!(model.warnings.is_empty());
    }

    #[test]
    fn load_accepts_an_uppercase_extension() {
        let file = TempFile::new("CUBE.STL", &binary_stl("", &unit_cube()));
        assert!(load(file.path()).is_ok());
    }

    #[test]
    fn load_rejects_unknown_extensions_and_lists_the_supported_ones() {
        let file = TempFile::new("cube.dxf", &binary_stl("", &unit_cube()));
        let msg = load(file.path()).unwrap_err().to_string();
        assert!(msg.contains("`.dxf`") && msg.contains("STL"), "{msg}");
    }

    #[test]
    fn load_as_ignores_the_extension() {
        let file = TempFile::new("cube.dat", &binary_stl("", &unit_cube()));
        assert!(load_as(file.path(), InputFormat::Stl).is_ok());
    }

    #[test]
    fn load_reports_a_missing_file() {
        let err = load(Path::new("missing.stl")).unwrap_err();
        assert!(matches!(err, Error::Io { .. }), "{err}");
    }

    fn cube_model(name: &str, triangles: &[crate::testutil::Tri]) -> (TempFile, LoadedModel) {
        let file = TempFile::new(name, &binary_stl("", triangles));
        let model = load(file.path()).unwrap();
        (file, model)
    }

    fn directory_listing(path: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn the_triangles_mode_writes_one_face_per_triangle() {
        let (file, model) = cube_model("faceted.stl", &unit_cube());
        let output = file.path().with_extension("step");
        let report = export_with(
            &model,
            OutputFormat::Step,
            &output,
            &ExportOptions::default(),
            FaceMode::Triangles,
        )
        .unwrap();
        assert_eq!(
            (report.faces, report.edges, report.planar_faces),
            (12, 18, 0)
        );
        let text = fs::read_to_string(&output).unwrap();
        let found = verify(&StepFile::parse(&text));
        assert_eq!((found.faces, found.holes), (12, 0));
    }

    #[test]
    fn the_face_modes_tell_a_cylinder_from_its_facets() {
        let (file, model) = cube_model(
            "pin.stl",
            &prism(&polygon(48, 5.0, [0.0, 0.0], 0.0), 0.0, 12.0),
        );
        let output = file.path().with_extension("step");
        let run = |mode| {
            let options = ExportOptions {
                overwrite: true,
                ..ExportOptions::default()
            };
            export_with(&model, OutputFormat::Step, &output, &options, mode).unwrap()
        };
        let analytic = run(FaceMode::Analytic);
        assert_eq!(
            (
                analytic.faces,
                analytic.planar_faces,
                analytic.cylindrical_faces
            ),
            (3, 2, 1)
        );
        assert_eq!(run(FaceMode::default()).cylindrical_faces, 1);
        let found = verify(&StepFile::parse(&fs::read_to_string(&output).unwrap()));
        assert_eq!((found.cylinders, found.circles), (1, 2));

        let planar = run(FaceMode::Planar);
        assert_eq!(
            (planar.faces, planar.planar_faces, planar.cylindrical_faces),
            (50, 50, 0)
        );
        let triangles = run(FaceMode::Triangles);
        assert_eq!(
            (
                triangles.faces,
                triangles.planar_faces,
                triangles.cylindrical_faces
            ),
            (4 * 48, 0, 0)
        );
    }

    #[test]
    fn the_report_says_how_far_the_result_is_from_the_vertices() {
        // A pin of 32 sides: its vertices lie on a circle to the rounding of f32.
        let (file, model) = cube_model(
            "round.stl",
            &prism(&polygon(32, 5.0, [10.0, 20.0], 0.3), 0.0, 12.0),
        );
        let output = file.path().with_extension("step");
        for mode in [FaceMode::Analytic, FaceMode::Planar, FaceMode::Triangles] {
            let options = ExportOptions {
                overwrite: true,
                ..ExportOptions::default()
            };
            let report = export_with(&model, OutputFormat::Step, &output, &options, mode).unwrap();
            assert!(
                report.mean_deviation <= report.max_deviation && report.max_deviation < 5e-6,
                "{mode:?}: mean {} max {}",
                report.mean_deviation,
                report.max_deviation
            );
        }
        // Whole numbers, flat faces: nothing moves.
        let (file, model) = cube_model("whole.stl", &cube([0.0, 0.0, 0.0], 10.0, false));
        let output = file.path().with_extension("step");
        let report = export(
            &model,
            OutputFormat::Step,
            &output,
            &ExportOptions::default(),
        )
        .unwrap();
        assert!(report.max_deviation < 1e-12, "{}", report.max_deviation);
    }

    #[test]
    fn export_writes_a_valid_step_solid_next_to_the_input() {
        let (file, model) = cube_model("bracket.stl", &unit_cube());
        let output = file.path().with_extension("step");
        let report = export(
            &model,
            OutputFormat::Step,
            &output,
            &ExportOptions::default(),
        )
        .unwrap();
        assert_eq!(
            (report.faces, report.edges, report.vertices, report.solids),
            (6, 12, 8, 1)
        );
        assert_eq!(report.planar_faces, 6);
        assert!(report.warnings.is_empty());
        let text = fs::read_to_string(&output).unwrap();
        assert_eq!(report.bytes, text.len() as u64);
        assert!(
            text.contains("PRODUCT('bracket','bracket'"),
            "named after the input file"
        );
        let found = verify(&StepFile::parse(&text));
        assert!((found.volume - 1.0).abs() < 1e-12);
        // Nothing but the two files: no temporary file is left behind.
        assert_eq!(directory_listing(&output), ["bracket.step", "bracket.stl"]);
    }

    #[test]
    fn the_unit_chosen_is_written_into_the_file() {
        let (file, model) = cube_model("inches.stl", &unit_cube());
        let output = file.path().with_extension("step");
        let options = ExportOptions {
            unit: LengthUnit::Inch,
            ..ExportOptions::default()
        };
        export(&model, OutputFormat::Step, &output, &options).unwrap();
        assert!(
            fs::read_to_string(&output)
                .unwrap()
                .contains("CONVERSION_BASED_UNIT('INCH'")
        );
    }

    #[test]
    fn an_existing_file_is_only_replaced_on_request() {
        let (file, model) = cube_model("again.stl", &unit_cube());
        let output = file.path().with_extension("step");
        let keep = ExportOptions::default();
        export(&model, OutputFormat::Step, &output, &keep).unwrap();
        let first = fs::read(&output).unwrap();

        let error = export(&model, OutputFormat::Step, &output, &keep).unwrap_err();
        assert!(matches!(error, Error::OutputExists(_)), "{error}");
        assert_eq!(
            fs::read(&output).unwrap(),
            first,
            "the existing file must be untouched"
        );

        let replace = ExportOptions {
            overwrite: true,
            ..keep
        };
        export(&model, OutputFormat::Step, &output, &replace).unwrap();
        assert_eq!(directory_listing(&output), ["again.step", "again.stl"]);
    }

    #[test]
    fn the_input_file_is_never_overwritten() {
        let (file, model) = cube_model("precious.stl", &unit_cube());
        let before = fs::read(file.path()).unwrap();
        let options = ExportOptions {
            overwrite: true,
            ..ExportOptions::default()
        };
        let error = export(&model, OutputFormat::Step, file.path(), &options).unwrap_err();
        assert!(matches!(error, Error::OutputIsInput(_)), "{error}");
        assert_eq!(fs::read(file.path()).unwrap(), before);
    }

    #[test]
    fn a_model_that_is_not_a_solid_writes_nothing() {
        let mut open = unit_cube();
        open.truncate(10);
        let (file, model) = cube_model("open.stl", &open);
        let output = file.path().with_extension("step");
        let error = export(
            &model,
            OutputFormat::Step,
            &output,
            &ExportOptions::default(),
        )
        .unwrap_err();
        assert!(matches!(error, Error::Unsuitable(_)), "{error}");
        assert!(!output.exists());
        assert_eq!(
            directory_listing(&output),
            ["open.stl"],
            "no temporary file either"
        );
        assert!(!export_blockers(&model).is_empty());
    }

    #[test]
    fn a_model_turned_inside_out_is_fixed_with_a_warning() {
        let (file, model) = cube_model("inside_out.stl", &cube([0.0; 3], 2.0, true));
        let output = file.path().with_extension("step");
        let report = export(
            &model,
            OutputFormat::Step,
            &output,
            &ExportOptions::default(),
        )
        .unwrap();
        assert_eq!(report.warnings, [Warning::TurnedInsideOut]);
        assert!(report.warnings[0].to_string().contains("inside out"));
        let found = verify(&StepFile::parse(&fs::read_to_string(&output).unwrap()));
        assert!((found.volume - 8.0).abs() < 1e-12);
        assert!(
            export_blockers(&model).is_empty(),
            "fixable, so not a blocker"
        );
    }

    #[test]
    fn an_unwritable_destination_reports_an_error_and_leaves_nothing() {
        let (file, model) = cube_model("nowhere.stl", &unit_cube());
        let output = file
            .path()
            .parent()
            .unwrap()
            .join("missing-folder")
            .join("out.step");
        let error = export(
            &model,
            OutputFormat::Step,
            &output,
            &ExportOptions::default(),
        )
        .unwrap_err();
        assert!(matches!(error, Error::Io { .. }), "{error}");
        assert_eq!(directory_listing(file.path()), ["nowhere.stl"]);
    }
}
