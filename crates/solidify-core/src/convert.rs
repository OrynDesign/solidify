// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! High-level entry points shared by the command line and the GUI.
//!
//! The flow is always the same: [`load`] a file (read, weld, validate), then
//! [`export`] the loaded model to a CAD format. Loading is separate so a UI can
//! show the validation report before the user decides to convert.

use std::fs::{self, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use crate::brep::Brep;
use crate::obj;
use crate::objects::{ObjectInfo, object_label, solid_names};
use crate::ply;
use crate::solid::{Blocker, prepare};
use crate::step::{Compact, StepOptions, StepStats, write_breps, write_step};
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
    /// Which object of its file this is, when the file holds several (see
    /// [`load_objects`](crate::load_objects)); `None` for a file of one object, and from
    /// [`load`].
    pub object: Option<ObjectInfo>,
}

/// Reads and validates `path`, choosing the format from its extension.
pub fn load(path: &Path) -> Result<LoadedModel> {
    load_as(path, format_of(path)?)
}

/// The format `path` is read as, from its extension.
pub(crate) fn format_of(path: &Path) -> Result<InputFormat> {
    InputFormat::from_path(path).ok_or_else(|| {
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
    })
}

/// Reads and validates `path` as the given `format`, ignoring its extension.
pub fn load_as(path: &Path, format: InputFormat) -> Result<LoadedModel> {
    match format {
        InputFormat::Stl => Ok(from_stl(path, stl::read_file(path)?)),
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
                object: None,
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
                object: None,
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
                object: None,
            })
        }
    }
}

/// The model of an STL read from `path`, checked.
pub(crate) fn from_stl(path: &Path, parsed: stl::ParsedStl) -> LoadedModel {
    let report = analyze(&parsed.mesh);
    LoadedModel {
        path: path.to_path_buf(),
        format: InputFormat::Stl,
        stl_kind: Some(parsed.kind),
        declared_unit: None,
        mesh: parsed.mesh,
        report,
        warnings: parsed.warnings,
        object: None,
    }
}

/// What the user can choose when exporting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExportOptions {
    /// Unit the coordinates of the model are expressed in.
    pub unit: LengthUnit,
    /// Replace the output file if it already exists.
    pub overwrite: bool,
    /// How the straight edges and the planes are written: the compact entities (the default, about a
    /// fifth smaller) or the usual ones, [`Compact::OFF`].
    pub compact: Compact,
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
    /// Faces in the file that lie on a B-spline surface (`solidify convert --nurbs`).
    pub nurbs_faces: usize,
    /// Separate solids in the file (a solid with cavities counts once).
    pub solids: usize,
    /// Cavities (voids) in those solids: shells that enclose empty space inside a solid.
    pub voids: usize,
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
            + self.nurbs_faces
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
    export_with_fit(
        model,
        format,
        output,
        options,
        faces,
        crate::fit::BY_DEFAULT,
    )
}

/// [`export_with`] with the switch of fitting (EXPERIMENTAL): the cylinders, cones, spheres and tori
/// that no circle leads to (the fillet round a tilted hole, a chamfer cut by another surface) are
/// looked for in the loose triangles by fitting. Off unless asked for: it costs about half a second
/// on a part of a few thousand triangles, the files of the reference models are valid in OpenCASCADE
/// with it on, and nothing made with it has been opened in a CAD tool (`doc/design/rounds-design.md`).
pub fn export_with_fit(
    model: &LoadedModel,
    format: OutputFormat,
    output: &Path,
    options: &ExportOptions,
    faces: FaceMode,
    fit: bool,
) -> Result<ExportReport> {
    match format {
        OutputFormat::Step => export_step(model, output, options, faces, fit),
    }
}

fn export_step(
    model: &LoadedModel,
    output: &Path,
    options: &ExportOptions,
    faces: FaceMode,
    fit: bool,
) -> Result<ExportReport> {
    check_output(&model.path, output, options)?;
    let solid = prepare(model)?;
    let warnings = solid_warnings(solid.flipped, solid.dropped_triangles);
    let mut step_options = step_options(&product_name(model), output, options, faces);
    step_options.fit = fit;
    let stats = write_atomically(output, |writer| write_step(&solid, &step_options, writer))?;
    Ok(report_of(&stats, output, warnings))
}

/// Writes the objects of one file, `models` (see [`load_objects`](crate::load_objects)), to `output`
/// as the solids of ONE file: one product named like the file, a solid for each object (or for
/// each of its shells) under the name of the object, each at the place the file puts it. Every
/// object is prepared, recognised and aligned on its own, as it is when alone, and only the writer
/// joins them, so what an object becomes does not depend on its neighbours; the file declares the
/// uncertainty that its worst object needs. All or nothing: when any object cannot be a solid
/// the error names each of them (`Error::Unsuitable`) and nothing is written. With one model it
/// is [`export_with_fit`], byte for byte.
///
/// # Errors
/// As [`export`], with the objects that cannot be solids named. Panics if `models` is empty.
pub fn export_together(
    models: &[LoadedModel],
    format: OutputFormat,
    output: &Path,
    options: &ExportOptions,
    faces: FaceMode,
    fit: bool,
) -> Result<ExportReport> {
    let [first, ..] = models else {
        panic!("export_together needs at least one object");
    };
    if let [only] = models {
        return export_with_fit(only, format, output, options, faces, fit);
    }
    match format {
        OutputFormat::Step => {
            check_output(&first.path, output, options)?;
            let (merge, cylinders, align) = recognition(faces);
            let (mut breps, mut warnings, mut refused) = (Vec::new(), Vec::new(), Vec::new());
            let mut labels = Vec::new();
            for model in models {
                let name = product_name(model);
                match prepare(model) {
                    Ok(solid) => {
                        for warning in solid_warnings(solid.flipped, solid.dropped_triangles) {
                            if !warnings.contains(&warning) {
                                warnings.push(warning);
                            }
                        }
                        match solid.placed_brep_chords(merge, cylinders, align, true, fit) {
                            Ok(brep) => {
                                breps.push(brep);
                                let own = model.object.as_ref().is_some_and(|o| o.name.is_some());
                                labels.push((name, own));
                            }
                            Err(reason) => {
                                refused.push(Blocker::Topology(format!("{name}: {reason}")))
                            }
                        }
                    }
                    Err(Error::Unsuitable(blockers)) => refused.extend(
                        blockers
                            .iter()
                            .map(|b| Blocker::Topology(format!("{name}: {b}"))),
                    ),
                    Err(other) => return Err(other),
                }
            }
            if !refused.is_empty() {
                return Err(Error::Unsuitable(refused));
            }
            let names = solid_names(labels);
            let parts: Vec<_> = breps
                .iter()
                .zip(&names)
                .map(|(brep, name)| (brep, name.as_str()))
                .collect();
            write_together(&parts, &first.path, output, options, faces, warnings)
        }
    }
}

/// Writes the B-reps of the objects of one file, each with the name of its solids, as the one file
/// `output`; the product is named like `path`, the file of the objects.
pub(crate) fn write_together(
    parts: &[(&Brep, &str)],
    path: &Path,
    output: &Path,
    options: &ExportOptions,
    faces: FaceMode,
    mut warnings: Vec<Warning>,
) -> Result<ExportReport> {
    let step = step_options(&part_name(path), output, options, faces);
    let stats = write_atomically(output, |writer| write_breps(parts, &step, writer))?;
    warnings.push(Warning::ObjectsTogether {
        objects: parts.len(),
        solids: stats.solids,
    });
    Ok(report_of(&stats, output, warnings))
}

/// The most a file name can be on the systems Solidify writes to: 255 bytes on Linux and
/// macOS (ext4, xfs, APFS...), 255 UTF-16 units on Windows (NTFS).
const NAME_LIMIT: usize = 255;

/// The length of a file name as the limit counts it, and what it is counted in.
fn name_length(name: &std::ffi::OsStr) -> (usize, &'static str) {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        (name.as_bytes().len(), "bytes")
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        (name.encode_wide().count(), "UTF-16 units")
    }
    #[cfg(not(any(unix, windows)))]
    {
        (name.to_string_lossy().len(), "bytes")
    }
}

/// Refuses a name that a file system would not take, saying how long it is. The system
/// says only `File name too long (os error 36)`, and the name of a result is the one of the
/// model with `.step` (or `-stl.step`, or `.report.json`) added: a model of 251 characters
/// is fine, its result is not.
///
/// # Errors
/// [`Error::Io`] when the last part of `path` is longer than 255 bytes (255 UTF-16 units on
/// Windows).
pub fn check_file_name(path: &Path) -> Result<()> {
    let Some(name) = path.file_name() else {
        return Ok(());
    };
    let (length, unit) = name_length(name);
    if length <= NAME_LIMIT {
        return Ok(());
    }
    Err(Error::io(
        path,
        io::Error::new(
            io::ErrorKind::InvalidFilename,
            format!(
                "the file name is {length} {unit} long and a file system takes at most \
                 {NAME_LIMIT}: a shorter name is needed"
            ),
        ),
    ))
}

/// Refuses an output that is the model's own file, that has a name no file system takes, or
/// that exists when it must not be replaced.
pub(crate) fn check_output(model: &Path, output: &Path, options: &ExportOptions) -> Result<()> {
    check_file_name(output)?;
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

/// The name of the product of the STEP file of `model`: the file's name for a file of one object,
/// the object's own name (else `<file>-<number>`) for one of several.
pub(crate) fn product_name(model: &LoadedModel) -> String {
    match &model.object {
        Some(info) => object_label(&model.path, info),
        None => part_name(&model.path),
    }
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
    options: &ExportOptions,
    faces: FaceMode,
) -> StepOptions {
    let (merge_planes, cylinders, align) = recognition(faces);
    StepOptions {
        unit: options.unit,
        compact: options.compact,
        name: name.to_string(),
        file_name: output
            .file_name()
            .map_or_else(|| "part.step".into(), |n| n.to_string_lossy().into_owned()),
        created: None,
        merge_planes,
        cylinders,
        align,
        ..StepOptions::default()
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
        nurbs_faces: stats.nurbs_faces,
        solids: stats.solids,
        voids: stats.voids,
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

/// How long a temporary file must have been left alone before another run takes it for the
/// leftover of a run that was killed.
const STALE_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// Whether `name` is the name of a temporary file of this program, as [`write_atomically`]
/// makes it: `.<start of the name>.<process>-<number>.solidify-tmp`.
fn is_temporary_name(name: &str) -> bool {
    let Some(rest) = name
        .strip_prefix('.')
        .and_then(|rest| rest.strip_suffix(".solidify-tmp"))
    else {
        return false;
    };
    let Some((start, numbers)) = rest.rsplit_once('.') else {
        return false;
    };
    let Some((process, number)) = numbers.split_once('-') else {
        return false;
    };
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    !start.is_empty() && digits(process) && digits(number)
}

/// Removes from `directory` the temporary files that a run that was killed left behind: the
/// regular files (not a folder, not a link) whose name is exactly the one of ours
/// ([`is_temporary_name`]) and that nobody has written to for 24 hours (a conversion that is
/// running writes its file within minutes). Nothing else is touched, and nothing that is
/// not provably ours; a file that cannot be removed stays and no error is reported.
fn remove_stale_temporaries(directory: &Path) {
    let Ok(listing) = fs::read_dir(directory) else {
        return;
    };
    let now = SystemTime::now();
    for entry in listing.flatten() {
        let ours = entry.file_name().to_str().is_some_and(is_temporary_name);
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        // `DirEntry::metadata` does not follow a link: a link is not a regular file.
        let old = metadata
            .modified()
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > STALE_AFTER);
        if ours && metadata.file_type().is_file() && old {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// [`remove_stale_temporaries`], the first time a process writes into `directory` (a batch
/// writes thousands of files into one folder: once is enough).
fn sweep_once(directory: &Path) {
    static SWEPT: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
    let first = {
        let mut swept = SWEPT.lock().unwrap_or_else(|e| e.into_inner());
        let first = !swept.iter().any(|done| done == directory);
        if first {
            swept.push(directory.to_path_buf());
        }
        first
    };
    if first {
        remove_stale_temporaries(directory);
    }
}

/// The temporary files of the writes that are going on: what a program that is being closed
/// has to clean up, since their names (`.<start>.<process>-<number>.solidify-tmp`) cannot be
/// guessed from outside. See [`remove_unfinished_temporary_files`].
struct InFlight {
    files: Mutex<Vec<PathBuf>>,
}

/// The writes of this process.
static IN_FLIGHT: InFlight = InFlight::new();

impl InFlight {
    const fn new() -> Self {
        InFlight {
            files: Mutex::new(Vec::new()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Vec<PathBuf>> {
        self.files.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Notes a temporary file for as long as the guard lives.
    fn note(&self, path: PathBuf) -> Noted<'_> {
        self.lock().push(path.clone());
        Noted {
            registry: self,
            path,
            done: false,
        }
    }

    /// Removes the files that are noted and still there, forgets them all, and says how many
    /// it removed.
    fn remove_all(&self) -> usize {
        let paths = std::mem::take(&mut *self.lock());
        paths
            .iter()
            .filter(|path| fs::remove_file(path).is_ok())
            .count()
    }
}

/// A temporary file that is noted while its write goes on. However the write ends (the end,
/// an error, even a panic) the guard forgets the file and, unless the file was moved into
/// place (`done`), removes it.
struct Noted<'a> {
    registry: &'a InFlight,
    path: PathBuf,
    done: bool,
}

impl Noted<'_> {
    /// The file was moved into place: there is nothing left to remove.
    fn done(&mut self) {
        self.done = true;
    }
}

impl Drop for Noted<'_> {
    fn drop(&mut self) {
        if !self.done {
            let _ = fs::remove_file(&self.path);
        }
        let mut files = self.registry.lock();
        if let Some(at) = files.iter().position(|path| *path == self.path) {
            files.swap_remove(at);
        }
    }
}

/// Removes the temporary files of the writes that are going on in this process, and forgets
/// them: what a program that is closed in the middle of a conversion (a queue of the window)
/// would leave behind, since the names of the temporary files cannot be guessed from
/// outside. Best effort: the files that are already gone, or that cannot be removed, are not
/// counted. A write that is cut off this way fails when it comes to move its file into place
/// (`No such file`) and leaves nothing.
///
/// Returns how many files it removed.
pub fn remove_unfinished_temporary_files() -> usize {
    IN_FLIGHT.remove_all()
}

/// Runs `write` on a temporary file next to `path`, then moves it into place.
/// If anything fails the temporary file is removed and `path` is untouched.
///
/// The temporary file has a name of its own (the process and a counter are in it), so
/// two writers of one path, in two threads or in two programs, never touch each other's
/// file: each rename puts a complete file in place and the later one wins. With one
/// name for all of them the second writer deleted the file of the first, the first
/// renamed the half-written file of the second into place and the second then failed
/// with "No such file". The name is also short whatever the length of the file name: a
/// file name of 250 bytes is valid, `.` + the name + a suffix is not. A run that is
/// killed leaves its temporary file behind (hidden on Unix), ending in `.solidify-tmp`; the
/// first write of a process into a folder removes the ones that are a day old (see
/// [`remove_stale_temporaries`]).
pub(crate) fn write_atomically<T>(
    path: &Path,
    write: impl FnOnce(&mut BufWriter<fs::File>) -> io::Result<T>,
) -> Result<T> {
    write_atomically_in(&IN_FLIGHT, path, write)
}

/// [`write_atomically`] noting its temporary file in `in_flight` (the tests have registries
/// of their own: a call that removes the files of every write of the process would cut
/// the writes of the tests that run at the same time).
fn write_atomically_in<T>(
    in_flight: &InFlight,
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
    sweep_once(directory);
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let start: String = file_name.to_string_lossy().chars().take(24).collect();
    let temporary = directory.join(format!(
        ".{start}.{}-{}.solidify-tmp",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));

    // Noted while the write goes on, and removed with it if it does not end well. It is
    // declared before the writer, so the file is closed before it is removed (Windows).
    let mut noted = in_flight.note(temporary.clone());
    // The name is ours alone, so a file that has it is left over from a killed run that
    // had the same process number.
    let _ = fs::remove_file(&temporary);
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|e| Error::io(path, e))?;
    let mut writer = BufWriter::with_capacity(1 << 20, file);
    let result = write(&mut writer).and_then(|value| writer.flush().map(|()| value));
    drop(writer); // close the file before renaming it (required on Windows)
    let outcome = result.and_then(|value| fs::rename(&temporary, path).map(|()| value));
    if outcome.is_ok() {
        noted.done();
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
    fn two_writers_of_one_file_never_touch_each_others_temporary_file() {
        use std::sync::atomic::AtomicUsize;
        use std::time::Duration;

        // Two programs converting one model into one place at the same time: the second
        // used to delete the temporary file of the first, the first then renamed the
        // half-written file of the second into place and the second failed.
        let folder = TempFile::new("keep.txt", b"");
        let path = folder.path().with_file_name("out.step");
        let (one, other) = (vec![b'A'; 3 << 20], vec![b'B'; 3 << 20]);
        let inside = AtomicUsize::new(0);
        let write = |content: &[u8]| {
            write_atomically(&path, |writer| {
                inside.fetch_add(1, Ordering::SeqCst);
                // Both are in, with their temporary files made, before either writes.
                for _ in 0..2000 {
                    if inside.load(Ordering::SeqCst) >= 2 {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                writer.write_all(content)
            })
        };
        let (first, second) = std::thread::scope(|scope| {
            let first = scope.spawn(|| write(&one));
            let second = scope.spawn(|| write(&other));
            (first.join().unwrap(), second.join().unwrap())
        });
        assert!(first.is_ok(), "{first:?}");
        assert!(second.is_ok(), "{second:?}");
        let data = fs::read(&path).unwrap();
        assert!(data == one || data == other, "a mixed or short file");
        assert_eq!(directory_listing(&path), ["keep.txt", "out.step"]);
    }

    #[test]
    fn the_temporary_files_of_killed_runs_are_swept_when_a_day_old_and_nothing_else() {
        let folder = TempFile::new("keep.txt", b"");
        let directory = folder.path().parent().unwrap().to_path_buf();
        let aged = |name: &str, hours: u64| {
            let path = directory.join(name);
            fs::write(&path, b"left over").unwrap();
            let time = SystemTime::now() - Duration::from_secs(hours * 3600);
            fs::OpenOptions::new()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(time)
                .unwrap();
        };
        // What goes: exactly our name, a regular file, two days old (the start of the name
        // may have dots, and the process may be any number).
        aged(".part.step.4242-7.solidify-tmp", 48);
        aged(".a.b.c.step.1-0.solidify-tmp", 25);
        // What stays: too young, and everything that is not exactly our name, old as it is.
        aged(".young.step.4242-8.solidify-tmp", 1);
        aged(".other.step.4242-9.solidify-temp", 48); // another suffix
        aged("part.step.4242-7.solidify-tmp", 48); // no dot in front
        aged(".part.step.solidify-tmp", 48); // no process and number
        aged(".part.step.x-y.solidify-tmp", 48); // not numbers
        aged(".part.step.4242-.solidify-tmp", 48);
        aged("notes.txt", 48);
        // A folder with such a name is not touched either, however old.
        let folder_like = directory.join(".dir.step.4242-1.solidify-tmp");
        fs::create_dir(&folder_like).unwrap();
        fs::write(folder_like.join("inside.txt"), b"x").unwrap();

        write_atomically(&directory.join("out.step"), |writer| {
            writer.write_all(b"data")
        })
        .unwrap();

        assert_eq!(
            directory_listing(&directory.join("out.step")),
            [
                ".dir.step.4242-1.solidify-tmp",
                ".other.step.4242-9.solidify-temp",
                ".part.step.4242-.solidify-tmp",
                ".part.step.solidify-tmp",
                ".part.step.x-y.solidify-tmp",
                ".young.step.4242-8.solidify-tmp",
                "keep.txt",
                "notes.txt",
                "out.step",
                "part.step.4242-7.solidify-tmp",
            ]
        );
        assert!(folder_like.join("inside.txt").exists());
        assert!(!directory.join(".part.step.4242-7.solidify-tmp").exists());
    }

    #[test]
    fn a_write_that_ends_leaves_nothing_noted_and_no_file_however_it_ends() {
        let registry = InFlight::new();
        let folder = TempFile::new("keep.txt", b"");
        let path = folder.path().with_file_name("out.step");

        write_atomically_in(&registry, &path, |writer| writer.write_all(b"data")).unwrap();
        assert!(registry.lock().is_empty(), "a write that completed");

        let failed = write_atomically_in(&registry, &path, |writer| -> io::Result<()> {
            writer.write_all(b"half")?;
            Err(io::Error::other("cut"))
        });
        assert!(failed.is_err());
        assert!(registry.lock().is_empty(), "a write that failed");

        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            write_atomically_in(&registry, &path, |writer| -> io::Result<()> {
                writer.write_all(b"half").unwrap();
                panic!("cut")
            })
        }));
        assert!(panicked.is_err());
        assert!(registry.lock().is_empty(), "a write that panicked");
        assert_eq!(registry.remove_all(), 0);

        // Only the result is there: a write that failed or panicked left no temporary file.
        assert_eq!(directory_listing(&path), ["keep.txt", "out.step"]);
        assert_eq!(fs::read(&path).unwrap(), b"data");
    }

    #[cfg(unix)] // Windows gives a file that is open back to its owner only when it is closed
    #[test]
    fn the_temporary_file_of_a_write_in_flight_can_be_removed_from_outside() {
        use std::sync::mpsc;

        let registry = InFlight::new();
        let folder = TempFile::new("keep.txt", b"");
        let path = folder.path().with_file_name("out.step");
        let (inside_tx, inside_rx) = mpsc::channel::<()>();
        let (go_tx, go_rx) = mpsc::channel::<()>();
        let outcome = std::thread::scope(|scope| {
            let (registry, path) = (&registry, &path);
            let writer = scope.spawn(move || {
                write_atomically_in(registry, path, |writer| {
                    writer.write_all(b"the first half")?;
                    inside_tx.send(()).unwrap();
                    go_rx.recv().unwrap(); // blocked until the test has done its part
                    writer.write_all(b" and the second")
                })
            });
            inside_rx.recv().unwrap();

            // The write is in flight: its temporary file is there and is the one noted.
            let listing = directory_listing(path);
            assert_eq!(listing.len(), 2, "{listing:?}");
            assert!(listing.iter().any(|name| name.ends_with(".solidify-tmp")));
            assert_eq!(registry.lock().len(), 1);

            // Removed from outside: counted, gone, forgotten.
            assert_eq!(registry.remove_all(), 1);
            assert_eq!(directory_listing(path), ["keep.txt"]);
            assert!(registry.lock().is_empty());
            assert_eq!(registry.remove_all(), 0);

            go_tx.send(()).unwrap();
            writer.join().unwrap()
        });
        // The write that was cut off fails when it comes to move its file, and leaves nothing.
        assert!(outcome.is_err(), "{outcome:?}");
        assert!(!path.exists());
        assert_eq!(directory_listing(&path), ["keep.txt"]);
        assert!(registry.lock().is_empty());
    }

    #[test]
    fn a_long_file_name_can_be_written() {
        // 250 bytes is a valid name on the usual file systems; `.` + the name + a suffix
        // for the temporary file is not.
        let folder = TempFile::new("keep.txt", b"");
        let path = folder
            .path()
            .with_file_name(format!("{}.step", "a".repeat(245)));
        if fs::write(&path, b"").is_err() {
            return; // a file system with shorter names: nothing to learn here
        }
        fs::remove_file(&path).unwrap();
        write_atomically(&path, |writer| writer.write_all(b"data")).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"data");
        assert_eq!(directory_listing(&path).len(), 2, "no temporary file left");
    }

    #[test]
    fn a_name_that_no_file_system_takes_is_refused_with_its_length() {
        let longest = "a".repeat(255 - ".step".len()) + ".step";
        assert!(check_file_name(&Path::new("folder").join(&longest)).is_ok());
        let too_long = "a".repeat(256 - ".step".len()) + ".step";
        let message = check_file_name(&Path::new("folder").join(&too_long))
            .unwrap_err()
            .to_string();
        assert!(
            message.contains("256") && message.contains("255") && !message.contains("os error"),
            "{message}"
        );
        // Only the name counts, not the folder it is in.
        assert!(check_file_name(&Path::new(&"d".repeat(300)).join("ok.step")).is_ok());
        assert!(check_file_name(Path::new("..")).is_ok());

        // An export to such a name is refused before anything is read or written.
        let (file, model) = cube_model("name.stl", &unit_cube());
        let output = file.path().with_file_name(too_long);
        let error = export(
            &model,
            OutputFormat::Step,
            &output,
            &ExportOptions::default(),
        )
        .unwrap_err();
        assert!(matches!(error, Error::Io { .. }), "{error}");
        assert!(error.to_string().contains("256"), "{error}");
        assert_eq!(directory_listing(file.path()), ["name.stl"]);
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
