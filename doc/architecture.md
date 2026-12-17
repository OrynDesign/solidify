# Architecture

> Local names in this page: model A is a sculpted articulated figure in a slicer 3MF (4 solids and 1 void); model B is a hull-shaped organic model whose coordinates are rounded to a micrometre; model C is a hollow part (3 solids and 1 void) with a thin slit; model D is a large part with a network of thin fillets; model E is a small bracket with counterbored and countersunk holes and a notch with a fillet; model F is a clamp-like part with a stepped arched bore and filleted tab rims. The models are not part of the repository: see [models.md](models.md).

## Layout

```text
Cargo.toml              workspace (release profile: speed, LTO, stripped binary)
.cargo/config.toml      static C runtime for the Windows MSVC target
rust-toolchain.toml     pinned Rust version (1.92.0) with clippy and rustfmt
.gitattributes          LF in the repository; CRLF for Windows scripts, LF for .sh and .desktop (Linux refuses a CR)
scripts/                tools and checks, in Python or shell (see below)
.github/ISSUE_TEMPLATE/ the issue templates that go with the Help menu
brand/                  the logo as the brand publishes it (the mark, two lockups)
crates/
  solidify-core/        library; two small dependencies, both for 3MF only (miniz_oxide, quick-xml)
    format.rs, error.rs, warning.rs, unit.rs   InputFormat/OutputFormat, Error, Warning (notices as data, not text), LengthUnit
    mesh.rs             indexed Mesh + MeshBuilder (vertex welding, fast hasher); `Mesh::offset` and `Mesh::resolution`
    stl.rs, obj.rs, ply.rs, polygon.rs, threemf/   the readers (polygon.rs cuts polygons for OBJ and PLY; threemf/ has
                        zip.rs, model.rs, slicer.rs); zipwrite.rs is the ZIP writer of the Help menu
    precision.rs, position.rs   the digits of a text file, the lattice of a binary one, the noise, the round centre
    validate.rs, topology.rs    MeshReport, shared edges, shells
    repair.rs, nesting.rs, solid.rs   repair; which shell is a solid or a cavity; what can become a solid (Blocker)
    planar.rs           coplanar triangles by region growing
    curved.rs, cylinder.rs, crossing.rs, bands.rs, extrusion.rs, spline.rs   cylinders (rings, strips, saddle cuts),
                        cones, tori and spheres by marching from a circle, free-form walls, B-spline curves
    chords.rs, fit.rs   chords where no exact edge is known; surfaces fitted to loose triangles (always on)
    shapes.rs           the order of the search, which candidates are kept or merge, the second search
    regular.rs          alignment (parallel, perpendicular, coaxial, equal radii)
    brep.rs             faces from regions: edges, loops with holes, exact corners, circles, seams, miters, saddle
                        curves, the deviation, `Brep::roles` (a solid or a void)
    unify.rs            the pieces of one cylinder or cone that were found apart get one surface, before the file is placed
    nurbs/, nurbs_faces.rs   B-spline patches fitted to free-form regions; only `convert --nurbs` writes them
    step/               the writer (`writer.rs`, one sink that numbers entities as it writes: `sink.rs`, `edges.rs`,
                        `faces.rs`, `shells.rs`), and for the tests an independent reader (`testkit.rs`), the
                        comparer of two files (`same.rs`) and the old writer kept as an oracle (`legacy.rs`)
    convert.rs, inspect.rs, batch/   load() and export() (the entry points of CLI and window); the analysis behind the
                        maps and the report; many models in one go (shared by CLI and window)
    testutil.rs         (tests only) builders of the test meshes
  solidify-view/        library, no dependencies: the orbit camera
  solidify-cli/         `solidify`, no dependencies (hand-written parser): `convert`, `info`, the batch
  solidify-gui/         `solidify-gui` (eframe/egui + rfd) for Windows, Linux and macOS
    build.rs            icon and version information in the .exe; the `xdg` configuration (Unix but macOS);
                        `SOLIDIFY_GIT` (the short commit, `-dirty`, or `unknown`)
    app.rs, topbar.rs, menu.rs, hero.rs, inspector.rs, overlay.rs, viewer.rs   state and worker threads, the menus
                        as data, the drop card, the floating panel, the 3D view (OpenGL)
    i18n/               the texts of the window in 17 languages (portable, tested everywhere)
    theme.rs, fonts.rs, icons.rs, logo.rs, widgets.rs   palette, fonts, the mark painted from the SVG numbers
    settings.rs, model_colour.rs, colour_card.rs, reset_card.rs   remembered settings and their cards
    feedback/           the Help menu (see Reporting a problem)
    queue.rs, queue_view.rs, inspect*.rs   the queue; the maps (a second OpenGL shader), the legend, the faces list
    drop.rs, dialogs.rs, reveal.rs   what a model file is, the native dialogs, Show in folder
    backend.rs, session.rs, retry.rs, desktop_theme.rs, macos.rs   Linux and macOS start-up, the restarts, PC mode
    preview.rs          (tests only) software picture of the window
    assets/             fonts, icons, `solidify.desktop`, `Info.plist.in`
doc/                    the documentation; `status.json` generates `doc/status.md` and the pictures in `doc/status/`
doc/design/             one note per subject: the decisions and limits
```

Scripts: `verify_step.py` (OpenCASCADE judges a STEP file; 190,000 faces in about 200 s), `make_parts.py` (CAD-like
test parts, hollow ones included), `make_3mf.py`, `make_obj.py`, `make_ply.py`, `make_3mf_slicers.py` (14 slicer
layouts), `make_batch.py` (a mixed folder, judged by OpenCASCADE), `real_world_report.py`, `step_stats.py`,
`check_shaders.py` (both OpenGL programs on Mesa with no display), `package-linux.sh`, `install-linux-user.sh`,
`package-macos.sh`, `make_macos_bundle.py`, `make_status.py` with `readme_images.py` and `make_wordmark.py`, the font
and icon makers (`make_latin_fonts.py`, `make_cjk_fonts.py`, `check_fonts.py`, `make_icons.py`, `make_icns.py`,
`make_lockups.py`, `contrast_table.py`), `collect_feedback.py`, `license_headers.py`, `make_third_party_notices.py`,
and a `test_*.py` for each.

`default-members` are the core, the view crate and the CLI, so a plain `cargo build` and `cargo test` stay fast and never
touch the 120 to 170 GUI crates; the GUI is built with `-p solidify-gui` (`cargo test --workspace` runs its tests too).

## Data flow

```text
file --stl, threemf, obj or ply::parse--> MeshBuilder (welds vertices while reading)
     --> Mesh (indexed triangles) --validate::analyze--> MeshReport
     --> LoadedModel --repair::repair (only if it cannot be exported)--> LoadedModel
     --> solid::prepare--> Solid
     --planar::grow--> Regions --shapes::find--> Regions --regular::align--> Regions
     --brep::build--> Brep --step::write_step--> STEP file
```

The library lets `shapes::find` and `regular::align` be left out (`FaceMode`: the flat faces only, the shapes as they were
fitted, or the shapes aligned, the default); the command line and the window always ask for the last. `load` and `export` are separate on purpose: the window shows the report before the
person decides to convert, and conversions run on worker threads. `load` picks the reader by the extension
(`InputFormat::from_path`) or by the format it is told (`load_as`). `repair` runs between them, in the command line
(`--no-repair` skips it) and in the reading thread of the window, and returns `None` for a model that needs nothing.

- `solid::prepare` sorts the closed pieces into solids and cavities (`nesting.rs`, see [Solids with voids](#solids-with-voids)):
  `Solid::brep` builds the faces from a copy of the mesh in which the triangles of every cavity are turned round, so that for
  the recognition a cavity is a shell like any other.
- A text file leaves its digits behind: the reader counts them and the mesh carries the step (`Mesh::resolution`). A part
  far from its origin in a text file is read about a round centre kept in `Mesh::offset`, and `Solid::placed_brep` moves the
  finished B-rep back before the writer and the analysis see it.
- `inspect::analyse` runs the same recognition as `export` and keeps what it found; `batch` runs `load`, `repair` and
  `export` (or `analyse` and `Analysis::export` when a report is asked for) over many files.

Notable details:

- **Format detection is structural.** A file whose size equals `84 + 50 * n` (with `n` read from the header) is binary even
  if its header starts with `solid`, which many exporters do. Only then is the text checked.
- **Welding while reading.** The builder merges bit-identical vertices as it goes, so no triangle-soup copy is ever held in
  memory; a multiplicative hasher with a murmur-style finaliser replaces SipHash (hostile-input resistance is irrelevant here).
- **Volume relative to the box centre.** The signed-volume formula sums terms of size distance^3; far from the origin it would
  cancel catastrophically.
- **No units.** STL, OBJ and PLY have none, so reports carry plain numbers. The person declares the unit (millimetres by
  default); a 3MF declares its own (`LoadedModel::declared_unit`), which preselects it. Numbers are never scaled and the unit
  is only written into the STEP file. `LengthUnit` has um, mm, cm, m, in and ft (the foot is written like the inch, as a
  conversion-based unit of 304.8 mm).

## Input formats

`InputFormat` has four variants (STL, 3MF, OBJ, PLY: `InputFormat::ALL`); all four readers end in the same `Mesh`. What a
reader refuses is data too (`Error::InvalidFile { format, detail }`, `UnsupportedFeature`, `SeveralObjects { format, found }`);
what it leaves out is `Warning::SkippedObjects`. What each format reads and does with the unit is in
[Usage](usage.md#input-formats); the choice of formats is the maintainer's, from the
[study of input formats](design/input-formats-study.md).

- **3MF** (`threemf/`) is read as hostile input. The ZIP reader reads the central directory with ZIP64, checks every offset
  and size against the bytes that exist, refuses encryption, split archives and any method but stored and deflated, checks
  the CRC-32, and an entry may inflate neither beyond its directory entry nor beyond 4 GiB (read in 64 KiB pieces). The XML
  reader works on a stream of `quick-xml` events, never a tree, refuses a DOCTYPE, limits nesting and the size of one
  event, and counts vertices, triangles, objects, components and build items against one budget. The model is found through
  `_rels/.rels`; build items and components are followed (depth 32, 100,000 placed meshes, 1,000,000 visits, 1,000 parts)
  with their transforms (row-vector convention, composed in `f64`, rounded to `f32` once, the winding turned round for a
  mirror) and the production extension (`p:path`) into the files of Bambu Studio and OrcaSlicer. **What a slicer says is not
  the shape is left out and counted** (`slicer.rs`): modifiers, support blockers and enforcers (read from
  `Metadata/model_settings.config` and `Metadata/Slic3r_PE_model.config`, at most 8 MB, no DOCTYPE; a file that cannot be read
  means "no hints") and items marked `printable="0"` go to `Warning::SkippedObjects`; a **negative volume** (a cut that a
  slicer makes only when it slices) is refused by name. See [the audit](design/3mf-audit.md).
- **OBJ** (`obj.rs`): positions are read as `f32`; CR LF, a bare CR, a byte order mark and `#` comments are understood. The
  cutter of `polygon.rs` (shared with PLY) clips ears in the plane of the Newell normal, so a concave face is cut correctly and
  every corner stays a corner (a dropped corner would open the edge with its neighbour); a convex quad is cut along its shorter
  diagonal; a degenerate polygon gets a fan, whose zero-area triangles the export reports; a face has at most 1,000 corners.
- **PLY** (`ply.rs`): every other property, list and element is stepped over from the header alone, in text and in binary; a
  `face` element before `vertex` is read and checked afterwards. A count in the header is never trusted to size anything (a
  header that declares four billion vertices for a file of a hundred bytes fails at once, without allocating).
- **In the window,** `drop.rs::dialog_filter_list` gives a file dialog the selected format first and the others as filters,
  each extension in both cases (the dialogs of Linux match a glob letter by letter); `drop.rs::unit_after_reading` decides the
  unit (a declared unit wins, even over the person's choice; a later file that declares none gives up what the earlier one
  chose but not the person's own choice). The desktop entry of Linux and `Info.plist.in` of macOS name every format, and a test
  fails for one that is not named.
- **Verification.** `make_3mf.py`, `make_obj.py` and `make_ply.py` write an STL as a 3MF, an OBJ or a PLY independently of
  the Rust readers (any unit, scale, move or mirror, copies, the production layout, quads, negative indices, split vertices,
  either byte order...), and `verify_step.py` compares the STEP file with the reference in OpenCASCADE: valid, with the
  faces, box, volume and area of the STL. `make_3mf_slicers.py` writes 14 packages in the layouts of the slicers and
  `solidify info` is run over them against a promise for each; the same layouts are built in code in
  `threemf/slicer_tests.rs`. A 199,080-triangle OBJ reads in 0.15 s. The one real file from a slicer is
  model A.

## Tolerance, digits and position

The notes are [tolerance](design/tolerance-design.md) and [3MF audit](design/3mf-audit.md); the explanation and the numbers are in
[How it works](how-it-works.md).

- **One number carries the recognition.** `planar::tolerance` is four units in the last place of the largest coordinate
  (`4 * f32::EPSILON * largest`, at most a thousandth of the size of the model). It grows with the position of the part, and
  so do all the limits written as multiples of it (`ROUGH`, `STRICT`, the move of a node, the radii of the alignment).
- **The limit for a small triangle follows the noise** (`planar.rs`, `precision.rs`): a triangle of less than 5% of the area of its
  region that is farther from the plane than `min(SLIVER_DISTANCE * tolerance, SLIVER_NOISE * noise)` is let go
  (`SLIVER_DISTANCE` 0.5, `SLIVER_NOISE` 2; `noise` is `Regions::noise`, that of the whole mesh). The limit for a corner on a
  boundary (`Regions::boundary_tolerance`) is `max(tolerance, min(3.3e-5 * size, 14 * tolerance), 2 * resolution)` (`size` the diameter of the part); what such corners
  are off by is measured like every other corner (`Brep::max_distance`) and declared in the file.
- **The digits are counted, not guessed** (`precision.rs`): every number of a text file is looked at as written; fewer than 64
  numbers say nothing. The step is the coarser of the one by significant digits at the size of the largest coordinate and the one
  by decimals. The ASCII STL, OBJ and PLY readers fill `Mesh::resolution` (`0` for a binary file, and when the step is no coarser
  than an `f32`); `repair` carries it over.
- **Two looks at the same solid.** `Solid::brep` recognises the surfaces with the tolerance of an `f32` and, when
  `planar::rounded_tolerance` gives a coarser one (twice the step; never more than a thousandth of the size of the model; only
  if it exceeds 1.5 times the finer), again with that. The second is kept only when its faces are at most 80% of the first's
  (`MIN_GAIN`) **and** its largest vertex distance is within the tolerance it was found with, so the digits never make the
  result worse. `inspect::analyse` calls the same function, so the faces on screen, in the report and in the file are the
  same. Cost: about 29% more time on a 204,000-triangle text file with few digits, nothing on a binary file.
- **A binary file that was rounded.** `precision::lattice_step` reads a decimal rounding from the numbers themselves and
  `solid::prepare` makes it the `Mesh::resolution` when the reader gave none. A mesh of more than 60,000 triangles is not
  searched a second time (`LATTICE_PASS_LIMIT`), a text file always is.
- **Where a part sits.** A mesh keeps its corners as `f32`, whose steps grow with the size of the number, and the tolerance
  follows the largest coordinate, so the same part was recognised differently where it sat (a rounded box as text: 26 faces
  at the origin, 8,510 at (600, -250, 15)). The readers of text numbers (ASCII STL, PLY text and `double`s, 3MF) have the
  numbers as `f64`; `position::round_centre` gives a round centre on each axis where the model is far from its origin (`FAR` = 2:
  its largest coordinate more than twice its size; the middle of the box rounded to a power of ten of the size of the part); it
  is subtracted before the numbers are rounded to `f32` and kept in `Mesh::offset`. `repair.rs` and `solid::clean` copy the
  offset; `Solid::placed_brep` moves the finished B-rep back; `inspect.rs` adds the offset to the corners it reads. In a 3MF the
  translation of the build item is the offset, exactly. `Mesh::offset` is public data: a program that compares `LoadedModel::mesh`
  with the faces must add it. Guarded by `position/guard.rs` (ten parts, plain and turned, as ASCII STL at the origin and at
  (600, -450, 300) and as 3MF, compared with the one at the origin; a deliberate fault in `Brep::translate`, `Solid::placed_brep`
  or the offset of `inspect.rs` fails it). A binary STL and a binary PLY of `float`s are final and are not moved; OBJ keeps `f32`.
- **Not done:** the pinch fan cut ([walls](design/walls-design.md)), a quantised part that is also turned (the node move is
  capped at eight tolerances). **Recorded, not built:** a deliberately lossy tolerance for a lighter file would have to be an
  opt-in with a declared tolerance, never an accident of the position.

## Inspecting the result

The note is [inspect-design.md](design/inspect-design.md).

- **One analysis, written and shown.** `inspect::analyse(model, FaceMode)` runs the recognition of the exporter (the same code, the
  same mode) and keeps an `Analysis`: the faces in the order of the STEP file with their `Geometry`, the face of every triangle
  (`Owner`), the distance of every vertex from the result and, per face, area, bounds, edge uses and deviation; triangles that no
  face took are grouped into *patches* of the kind `Leftover`. The analysis owns the `Brep` that `Analysis::export` writes, so a
  conversion from an analysis does not recognise a second time and the file is the one `export_with` writes.
- **The report.** `report_json` and `report_csv` are written by hand (the core keeps its dependencies); `write_report` writes a
  temporary name, then renames it; never over the model, over another file only with `overwrite`. JSON with fixed keys in a fixed
  order, `"version": 1`, `null` for a number that is not finite.
- **Cost** (release, a sphere of 199,134 triangles and 98,125 faces): 1.4 s and 66 MB held by the analysis, then 60 bytes a
  triangle on the graphics card.
- **Cavities.** The B-rep of a cavity is built from its shell turned round, so `inspect.rs` undoes the turn for the faces of a
  cavity and reports them as the material sees them: a plane's normal points out of the material, into the cavity, and a
  cylinder, cone, torus, sphere or wall that bounds a cavity is `concave`, like a hole.
- The `concave` flag of a free-form wall is judged on the wall (`Extrusion::material_outside`), not on the way its profile is run.

## Batch conversion

The note is [batch-design.md](design/batch-design.md). One engine, `solidify-core::batch` (std only), serves both interfaces:

| Step | Function | What it decides |
|---|---|---|
| Find the files | `collect` | files, folders, patterns; formats (`Selection`); recursion; hidden names skipped; each file once; what is no model is a `Problem` |
| Name the results | `output_paths`, `report_paths` | next to the input or in `--out-dir`; two inputs of one name keep their format in the name (`part-stl.step`), then `-2`; compared without regard to case |
| Convert one file | `convert_file`, `convert_job` | load, repair, pick the unit (declared, else chosen, else millimetres), export (or `analyse` and `Analysis::export` with a report), time; never lets a failure out |
| Convert all | `run` | a few threads, a memory budget (`estimated_memory`: 8 bytes per byte of an STL, OBJ or PLY, 40 for a zipped 3MF, 13 and 65 with a report, plus 32 MiB), cancelling between files |
| Sum up | `totals`, `to_json`, `to_csv` | counts and a machine-readable summary |

A `FileResult` has a `Status` (`Converted`, `Exists`, `Failed(Error)`, `Cancelled`), the unit and where it came from, the
notices, the numbers of the `ExportReport` and the time. The window (`queue.rs`, no drawing, tested with real files;
`queue_view.rs`, the card) hands the rows to `batch::run` on a thread, polls what the workers send, and lets the files under way
finish when cancelled. Checked on Linux with `batch/tests.rs`, `tests/cli.rs` and `scripts/make_batch.py` (every converted model
a valid solid of its size, the same as converting it alone). Not tried: patterns typed in `cmd.exe` and PowerShell, the memory
budget on a small machine.

## Repair

`repair.rs` repairs a mesh that cannot be exported as a solid, without guessing the shape of the part (the steps are in
[How a mesh is repaired](how-it-works.md#how-a-mesh-is-repaired)). Decisions:

- **Nothing is added but triangles:** the result cannot be thinner than the mesh, and a repaired hole is still a guess at the
  surface, so every repair is reported.
- **A valid solid is never touched.** `repair(&LoadedModel)` returns `None` when `solid::blockers` finds nothing, and when it
  finds something but the repair changes nothing.
- **Caps are cut, never moved** (`cut_caps`): a cap is a triangle whose area is at most `DEGENERATE_RATIO` of the square of its
  longest side; a strip of caps is cut from its end (`CAP_ROUNDS` = 64), and a cap that waits for a triangle that a hole lacks is
  cut after `fill_holes`. Caps are counted among the zero-area triangles removed. Found with model B.
- **Order.** The cap cut and `remove_duplicates` alternate at most three times; `fill_holes` used to close a hole of three corners
  with its own twin (a flat shell of no volume), so `repair_mesh` takes out the pairs that the fill made and closes the holes
  again, at most three times. `orient_shells` turns the pieces by the rule of the export, from the outside in, with the containers
  of `nesting::arrange` (the generalised winding number, not ray crossings).
- **The tolerance is relative:** the larger of `1e-5` of the diagonal of the bounding box (`WELD_RATIO`) and `1e-6` of the
  largest coordinate (`WELD_COORDINATE_RATIO`: `f32` coordinates far from the origin are coarser). A hole has at most 256 corners
  (`MAX_HOLE`); needles are merged in at most eight rounds.
- **Deterministic and idempotent.** The hash tables of the standard library start from a random seed, so a test repairs a sphere
  damaged in every way 31 times and requires the same mesh each time; repairing what was repaired changes nothing more (tested on
  1,700 random damages).
- **API.** `repair_mesh(&Mesh) -> (Mesh, Repairs)` and `repair(&LoadedModel) -> Option<Repaired>`: the model it returns carries
  `declared_unit` over, keeps the warnings of the reader first and adds the notices of the repair (`WeldedVertices`,
  `RemovedDegenerateTriangles`, `RemovedDuplicateTriangles`, `FlippedTriangles`, `FilledHoles`). What it cannot fix stays in the
  blockers of `solid.rs`.

## Solids with voids

The note is [voids-design.md](design/voids-design.md); how the rule reads is in
[How hollow parts are written](how-it-works.md#how-hollow-parts-are-written).

- **`nesting.rs` sorts the shells.** `classify` (called by `solid::prepare` when some shells face inwards and some outwards) gives each
  shell a `Role` (`Solid`, or `Void { of }`) or a `Refusal` (`Flipped`: an inward shell that is no cavity; `Together(reason)`: a cavity
  that touches, crosses or overlaps another shell of its solid). `arrange` gives the containers that `repair::orient_shells` uses too,
  so the repair and the export cannot disagree.
- **`solid.rs`.** `Solid` keeps `roles`; `Solid::solids()` and `Solid::voids()`; `StepStats::{solids, voids}`;
  `Blocker::InwardShells` means "inward and no cavity of any solid"; the new refusals are `Blocker::Topology(reason)`.
  `ExportReport` has `voids` next to `solids`. The command line, the window (card of the result, queue row) and the Help report
  say the voids, only when there is a cavity; the summary and the face report v1 are unchanged.
- **The STEP file** (`step/shells.rs`): a solid with voids is `BREP_WITH_VOIDS(name, #outer, (#o1, ...))`; each void is
  `ORIENTED_CLOSED_SHELL('', *, #closed_shell, .F.)`, the closed shell written like the shell of an ordinary solid (normals pointing
  away from the space it encloses) and the flag turning it round (ISO 10303-42 `brep_with_voids` WR1, checked against OpenCASCADE's own
  writer). A solid in a cavity is one more `MANIFOLD_SOLID_BREP` in the same `ADVANCED_BREP_SHAPE_REPRESENTATION`. If the orientation is
  ever wrong, the one place is `write_solids` of the writer (the flag, and which way the cavity shell faces) and two lines of the test
  reader.
- **Not done:** a faster test than one winding number per cavity (a ray cast on a grid) if a file with hundreds of cavities turns up.
  A hollow block opens in Fusion as one body with the cavity; model C stays a surface body (the slit is a void 0.0105 mm thick at its
  thick end and a knife edge at the other, against the 1.2e-3 mm that the file declares as its uncertainty): an open question, not blocking.

## STEP export

**Structure.** AP214, the structure CAD systems write for a part and OpenCASCADE reads and writes daily. The writer is one
sink, children first (`step/sink.rs`): a `Sink` hands the entity numbers out as it writes them (dense, from 1) and every entity
is written after what it refers to. The file is streamed in one pass. The order is: the header, the product part (`#1` to
`#20`, `#23` for the inch and the foot; the representation `#10`, which names the solids, keeps its number and is written
last), the vertices, the edges, the faces (oriented edges, loop, bound, surface, face), the shells and solids:

| Group | Entities | Per |
|---|---|---|
| Fixed block | product, shape representation, units, uncertainty | file |
| Points, vertices | `CARTESIAN_POINT`, `VERTEX_POINT` | vertex |
| Edges | `EDGE_CURVE` and `POLYLINE` through the two end points (a `LINE`, `VECTOR` and `DIRECTION` with `--no-compact`); or `CIRCLE` with its placement; or a B-spline | edge shared by two faces |
| Faces | `ADVANCED_FACE`; per loop a `FACE_OUTER_BOUND` (first) or `FACE_BOUND` (a hole), an `EDGE_LOOP` and an `ORIENTED_EDGE` per edge; `PLANE` (its placement ends with `$` by default), `CYLINDRICAL_SURFACE`, `CONICAL_SURFACE`, `TOROIDAL_SURFACE`, `SPHERICAL_SURFACE` or a B-spline surface | face |
| Shells | `CLOSED_SHELL`, `MANIFOLD_SOLID_BREP`; for a solid with cavities one `BREP_WITH_VOIDS` and, per void, a `CLOSED_SHELL` and an `ORIENTED_CLOSED_SHELL` | separate piece |

Two faces share every `EDGE_CURVE` and run along it in opposite directions, so the faces close into a shell and the result is
a real solid. Every face normal points out of the solid; the outer loop turns with the normal (right-hand rule) and each hole
against it. Long entities and the shell's list of faces are broken over several lines for readers with fixed-size line buffers.

**Curved faces are written the way CAD systems write them.** A `CYLINDRICAL_SURFACE` has its normal pointing away from the
axis; `ADVANCED_FACE` says whether the face agrees with it (`.T.`) or not (`.F.`, the wall of a hole, which faces the axis), and
the loops turn counter-clockwise seen from the side the face looks to. A circle runs counter-clockwise about its axis; an edge
that is a whole circle starts and ends at one vertex. A cylinder that goes all round is one loop: the circle at one end, the seam
up, the circle at the other end the other way, the seam down again (one `EDGE_CURVE` used twice by the same face in opposite
directions). A cone is a `CONICAL_SURFACE` placed at its narrower circle, with the axis pointing to the side where it widens (a
positive half angle); a torus and a sphere are placed at their centre; the seam of a cone is a line, that of a torus or a sphere
an arc of the circle of its profile. A face that closes at a point (a dome, a cone to its apex) is one loop with a single circle and
no seam. Every circle round one axis starts at the same place, whichever surface made it, so the seams of the faces on either
side of it meet.

**Exact numbers.**

- A coordinate is written as the **shortest decimal that identifies the stored `f32`** (`snap`): `25.4` is stored as
  `25.399999618530273` and the file says `25.4`. CAD models are designed with round numbers, so this recovers the intent
  (a cube of 25.4 gets the volume 16387.064, where the `f32` values give 16387.0633).
- A vertex that is a corner of merged faces is *computed* (the intersection of their planes). **Computed positions are written to
  a thousandth of the uncertainty the file declares**; **everything that is not a position keeps twelve decimals**: the
  directions of planes, axes and reference directions (they carry the parallel and perpendicular relations that
  `verify_step.py --aligned` measures at 1e-11), radii, angles and the directions of lines.
- **Geometry that repeats is written once** (`Sink::point`, `direction`, `vector`, `axis2`, `Sink::shared`); topology is never shared.
- **Uncertainty.** The file declares `1.E-07` in its unit, unless the measured deviation is larger: a vertex shared by four or more
  faces cannot lie exactly on all their planes with `f32` noise, so the file then declares four times the largest distance of a
  corner or an edge from the surfaces it bounds (`Brep::deviation`) **and of the end vertices of circles and free-form curves from
  their curves** (`edge_mismatch`). A face whose edges are chords adds how far a chord is from the surfaces it bounds (model D declares 5.6e-3 mm), and a file with chords keeps seven decimals at least in its positions (`CHORD_POSITION_UNCERTAINTY`):
  at six, three thin triangles of model D were no valid faces for OpenCASCADE. The deviation of M4 (the move of every corner
  node and the distance of every other vertex from its surfaces) is **another number** and is only reported. A circle that is an
  arc of a torus whose minor radius is larger than its major one is measured along that arc only: all round it the far half made
  the file declare 16 mm for a plate of 60 mm and an invalid solid in OpenCASCADE.
- STEP is strict: reals always carry a decimal point (`25.`), the exponent is a capital `E` (`1.E-7`), text escapes quotes,
  backslashes and non-ASCII characters.

**What is exported** (`solid.rs`). A STEP solid must be a closed, consistently oriented surface with outward normals.

| Situation | What happens |
|---|---|
| Closed, consistent, outward | Exported |
| Several separate closed pieces, all outward | Several solids (they may touch or overlap: no boolean operation) |
| Every normal points inwards | Turned around, with a note |
| A closed piece that faces inwards inside a solid | A void of that solid (`BREP_WITH_VOIDS`) |
| A piece that faces outwards inside a cavity | One more solid, lying in the cavity |
| Triangles that repeat a corner | Left out, with the vertices only they used, with a note |
| Holes, non-manifold edges, flipped triangles | Holes and flipped triangles are repaired first when they can be; what is left is refused with the reasons and nothing is written |
| Degenerate triangles with (almost) no area | Refused: no plane can be defined |
| A cavity that touches, crosses or overlaps another shell of its solid | Refused, with the reason (it needs a boolean operation) |
| A piece that faces inwards and lies in no solid, or in another cavity | Turned by the repair; refused with `--no-repair` ("N of M shells face inwards but are not a cavity of any solid") |
| Flat shells that enclose nothing | Refused |

**Writing.** The file is written to a temporary name next to the destination and renamed when complete, so a failure never
leaves a half-written file; an existing output is replaced only on request; the input file is never overwritten. The temporary
name is `.<the first 24 characters of the name>.<process>-<number>.solidify-tmp` (`write_atomically`), so writers of one name
never share a file; the first write of a process into a folder removes the files of exactly that form, regular files more than 24
hours old, that a killed run left; the temporary files of the writes in flight are noted in a registry and
`solidify_core::remove_unfinished_temporary_files()` removes them, which is what the window does when it is closed.
`check_file_name` refuses before any work a name of more than 255 bytes (255 UTF-16 units on Windows).

**Verification** at independent levels:

1. `step/testkit.rs` reads the file back in the tests, without the writer: every reference resolves, every edge is used by
   exactly two faces in opposite directions, every loop is closed and lies on its surface, every face belongs to one shell, and
   the volume rebuilt from the file equals the mesh's. For a surface of revolution the volume is integrated along its profile
   (Green's theorem), the sense of the face is checked against the way its loops run, and the seam of a torus or a sphere must go
   as far round the profile as the face does (the wrong arc, which OpenCASCADE showed as a face of 270 degrees, fails a test).
   It also evaluates B-spline surfaces (de Boor, nearest point, the distance of every edge point from the surface within the
   declared uncertainty) and refuses corrupted files; it fails a void written the wrong way round, which OpenCASCADE cannot judge.
2. `scripts/verify_step.py` reads the file with **OpenCASCADE** and compares it with the STL: valid solid, only the expected
   surface kinds, the same bounding box, volume and area in every unit, and the number of faces, solids and cavities when told
   (`--faces`, `--solids`, `--voids`). It judges model B (192,690 faces) in about 200 s and 3.4 GB; its one quadratic loop,
   over the pairs of directions, is exact up to about 31,000 distinct directions and says "skipped" above it. With curved
   surfaces the match is looser: a true surface is rounder than the facets whose corners lie on it, by the sagitta of a facet
   (1.25e-3 of the radius for 0.1 radian).
3. A strict Part 21 parser (`steputils`) accepts the files: OpenCASCADE is lenient, so this checks the syntax independently.
4. `step/same.rs` decides whether two files are the same solid, and `step/legacy.rs` keeps the old writer as the oracle of the
   tests ([step-size-design.md](design/step-size-design.md)).

What Fusion has and has not opened is in the [status](status.md).

## The size of the STEP file

The maintainer's order for the output was "make the `.step` file as light as possible without losing information". The notes are
[step-size](design/step-size-design.md) (where the bytes go, and what the writer does about it),
[step-lite](design/step-lite-design.md) (other encodings and containers: studied, not built),
[nurbs](design/nurbs-design.md) (B-spline patches, behind the opt-in `convert --nurbs`) and
[rounds](design/rounds-design.md) (chords and the finder of surfaces `fit.rs`, always on).

- **Where the bytes go** (`scripts/step_stats.py` reads any STEP file): a face costs about 800 bytes and 16 to 21 entities
  whatever is done to the digits, because an entity is what a face is made of (a face, a bound, a loop, an oriented edge per
  edge, a plane, a placement and a normal; per edge a curve, a line, a vector and a direction; per vertex a point and a vertex).
  So **the size of the file is the number of its faces**: what changes the order of magnitude is fewer faces (the recognition) or
  another way of writing a free-form patch, not a compaction of this structure.
- **What the writer does:** dense numbering, children first; geometry that repeats written once; computed positions to a
  thousandth of the declared uncertainty; an uncertainty that covers the end vertices of circles and curves. **`StepOptions::compact`
  is the default** (`ExportOptions::compact`, `batch::Options::compact`; `convert --no-compact` turns it off, the window has no
  setting): `polyline_edges` writes a straight edge as a `POLYLINE` and `omit_plane_reference` ends the placement of a plane with
  `$`. The seven real models are 12% (model E) to 21.5% (model D) smaller, 20.3% in all; OpenCASCADE reads each such edge as a
  B-spline of degree 1 (`verify_step.py` calls them polylines). Fusion opens such files (one solid, the right volume, chamfer and
  fillet work).
- **Studied and not built.** The test was "lighter is worthless if Fusion cannot open the result as an editable solid": a zipped
  STEP (`.stpZ`, 22.7% of model B) is **closed** (Fusion does not open it); AP242 tessellated is a mesh that cannot share a
  shell with B-rep faces; `FACETED_BREP` is not read by OpenCASCADE; `FACE_SURFACE` with `POLY_LOOP` is heavier than the default
  wherever the recognition works.
- **B-spline patches:** `convert --nurbs[=TOL]` (off by default, a single model) writes the smooth patches that a bicubic
  B-spline surface follows within TOL as faces on such surfaces, with a B-spline curve where a flat face cuts a patch. Fusion opens
  B-spline faces with and without `PCURVE`s and model F files with B-spline edge curves.

## Technology choices

Requirements: portable (no install), light, fast, Windows first, simple window now and nicer later.

| Option | Weight | Verdict |
|---|---|---|
| Python + OpenCASCADE bindings, bundled | hundreds of MB, slow start | Rejected: not light |
| C++ + OpenCASCADE, static | tens of MB, heavy cross-platform build | Rejected for now; may come back for booleans |
| Go | small, easy cross-compiling | Fine for a CLI; weaker numeric ecosystem and GUI options |
| .NET (WPF/WinForms) | needs a runtime | Rejected: not "no installation" |
| Web view / Electron / Tauri | small exe + system web view, or 100+ MB | Rejected: heavy at run time |
| Rust + raw Win32 | smallest (<1 MB) | Kept as a fallback for the window; Windows only |
| **Rust + egui/eframe** | single exe, no runtime | **Chosen** |

Rust gives a single static executable with no runtime, native speed and safe parallelism, and the same code builds on Linux and
macOS. egui draws the window itself, so there is no toolkit to install and the look can be restyled freely. The sizes above are
indicative.

The core has **two small dependencies, both only for 3MF**: `miniz_oxide` 0.9 (DEFLATE, default features off) and `quick-xml`
0.41 (the XML reader, no features). Both are pure Rust and need no system library or build script. Everything else in the core,
the view crate and the CLI is std only: fast to build, little to audit, and the CLI stays tiny. The OBJ reader and the ZIP reader
are written by hand. The window pulls in 126 crates for Windows, 172 for Linux (the X11 and Wayland ones, opened at run time)
and 151 for macOS.

## The window

One flow: drop a model, see it large, read what the check found, press *Convert*. The window is a top bar and one stage
under it, with panels that float over the stage. Everything about the look (the palettes of the light and dark themes, sizes,
type scale, the egui style) is in `theme.rs`; the controls and icons are drawn by hand with the painter (`widgets.rs`,
`icons.rs`), so there is no icon font and no image to load. The queue is in [Batch conversion](#batch-conversion), the maps,
the faces list and the report in [Inspecting the result](#inspecting-the-result), the window on Linux and macOS
[further down](#the-window-on-linux-and-macos).

- **Menus** (`topbar.rs`, `menu.rs`). The menus are data (`App::menus`): a `Menu` has a title and `Entry` values (an action,
  which can be disabled or have a tooltip; a `Choice`; a `Submenu`; a separator). Labels are `Cow<'static, str>`, so they may be a
  translation or a text made on the spot. The items are drawn by hand in the manner of macOS; the type gets smaller at each level
  (`theme::MENU_TEXT`: 13.5, 12.5, 10.5). What a choice does is the `match` in `App::top_bar`.

  ```text
  File      Import... / Open Recent > (last 8, newest first; a missing file is greyed) / Clear menu
            Export as STEP... / Show in folder / Close model / Exit
  Settings  Theme > Dark / Light / PC mode;  Language > 17 names in their own language
            Model colour > Choose a colour... / Reset to default colour;  Reset settings...
  Help      Report a problem... / Send a request or feedback...
  ```

- **A conversion in progress is writing a file,** so `App::is_writing` greys *Import*, the models of *Open Recent*, *Export*,
  *Close model* and *Exit*, `pick_file` opens no dialog and `accept_many` (a drop, a recent model, the files a system hands over)
  leaves the model alone. Closing the window anyway goes through `App::on_exit` and `stop_work`: a queue is told to start no new
  file, the files under way and a single conversion get at most 3 seconds (`EXIT_WAIT`), then
  `remove_unfinished_temporary_files` removes the temporary files of the writes that did not end. A model is stored by its whole
  path (`settings::absolute`); whether the files still exist is asked of the disk at most every two seconds.
- **Show in folder** (`reveal.rs`) runs `explorer /select,"<path>"` on Windows (the argument is passed whole with `raw_arg`
  because Explorer does its own quoting, and the path must use backslashes: Explorer selects nothing for forward slashes),
  `open -R <path>` on macOS and `xdg-open <folder>` elsewhere. The commands are built by a pure function that the tests check for
  the three systems.
- **Look and settings** (`settings.rs`). The look is dark by default; *PC mode* is egui's `ThemePreference::System` (it follows the
  computer, also while the program runs) and the native title bar follows the choice. What is remembered goes in a plain-text file
  in the per-user configuration folder (`%APPDATA%\Solidify\settings.txt`, `~/Library/Application Support/Solidify/settings.txt`,
  `$XDG_CONFIG_HOME/solidify/settings.txt` or `~/.config/solidify/settings.txt`): `theme = dark|light|system`, `language = <code>`,
  `model_colour = #RRGGBB` (only when chosen), `last_save_dir = <folder>` (only
  after a folder was chosen for the results: the start of the next Save and queue-folder dialogs, used only if it is still a folder)
  and up to eight lines `recent = <full path>`; **not the unit**. The reader is tolerant (unknown keys, bad values and lines without `=` are ignored); it
  is read at start-up and the file is written whenever a setting changes or a model is opened. Anything unreadable means the
  defaults. A `surfaces` line of an earlier version (the setting is gone: the window always makes the complete recognition) is an unknown key and is ignored. The module is portable and the window tests set no
  settings path, so they never touch the settings of whoever runs them. The file holds paths of the person's own files.
  **The settings survive an update** because they are in a per-user file and not next to the program. **A rule for the code:
  never rename a key and never change what an existing key means; only add keys.** Not tried: an older version that saves the
  file again writes only the keys it knows, so it would lose the new ones (read from the code, not run with two builds).
- **The reset card** (`reset_card.rs`; Settings > Reset settings...) is a modal card of the window (`egui::Modal`, the area around
  it dimmed and dead to the pointer, the keyboard focus cannot leave it, dropped models and the shortcuts of a Mac are ignored
  while it is open), no longer a native message box (which looked like an old Windows box and needed `zenity` on Linux).
  **Cancel** and **Escape** close it and change nothing; the confirm button puts the defaults in effect at once
  (`App::apply_defaults`). The keyboard starts on Cancel, so that a double or held Enter cannot reset anything. The start-up
  failure box of `session.rs` stays native on Windows (it appears before any window exists). 13 tests without a display.
- **Faces.** Convert always passes `FaceMode::Aligned` (`inspect::FACES`) to `export_with`: flat faces with their holes, cylinders,
  cones, tori and spheres, then planes and axes that the numbers cannot tell apart made parallel, perpendicular, coaxial and equal in
  radius. A converter should do the most by itself, so the window has no setting for less. The result
  card adds *Flat faces: N* and *Curved faces: N* (each only if above zero), *Solids: N. Voids: M.* when there are cavities, and
  always *Deviation: up to X, mean Y* in the unit of the file (three significant digits).
- **Input** (`drop.rs`). What is dropped on the window, or picked with the card, the file card or *Import...*, goes through
  `drop.rs`: a model file is an input; a folder, or any other file, a STEP file included (it is what Solidify writes, never what it
  reads), is refused with a note that disappears after a few seconds.
- **Model** (`viewer.rs`, `overlay.rs`). The 3D view fills the stage; the model is framed in the part that the inspector does not
  cover (the projection matrix is scaled and shifted in clip space, `fit_into`). The *Inspector* (`inspector.rs`) scrolls the file
  card, whether the model can be exported and why not, the measurements and what the check found; the output settings, Convert and
  the last result stay in view at the foot.
- **Convert** opens the native save dialog (`rfd`) with the name of the model and the `.step` extension. If the chosen name has no
  extension one is added (`OutputFormat::ensure_extension`); that file was not confirmed by the dialog, so the export refuses to
  replace it unless it is new: nothing is overwritten silently.
- **Threads.** Reading and converting run on worker threads and send their result back as typed values, so the window never
  freezes on a big model.
- **State is data, not sentences.** What the window keeps (a `Notice`, a `Failure`, the blockers, the report of the export) is
  never a ready-made sentence: the sentence is built each time the window is drawn, in the language of the moment
  ([Languages](#languages)).
- **Logo, icons and palette.** The logo is the mark of the brand, `brand/solidify-mark.svg` (a verbatim copy of the file the
  maintainer publishes), painted with the painter from the numbers and colours of the SVG (`logo.rs`; no image and no SVG library;
  tests compare numbers, colours and the pixels that come out). The colours are the Ocean palette of the brand (`theme.rs`; the
  reason of every value and the contrast of every pair are in [visual-identity](visual-identity.md)); every text and mark is
  measured against what it sits on by the tests (WCAG contrast). Because the mesh turns into noise when small,
  `scripts/make_icons.py` derives three drawings from the mark and renders them (with a headless Edge or Chrome or `rsvg-convert`)
  into `solidify.ico` (9 sizes) and `window-64.rgba`; `make_icns.py` makes the macOS icon. `build.rs` embeds the icon and the
  version information in the .exe with `rc.exe` through `winresource` (without `rc.exe` the build goes on and only the icon is
  missing).
- **An update notice is decided, not built** (see the [roadmap](roadmap.md#roadmap)).

## Reporting a problem and sending feedback (the Help menu)

Design, privacy rules and the format of the report are in [feedback-design.md](design/feedback-design.md); what a person sees is in
[Usage](usage.md#reporting-a-problem-or-sending-feedback).

- **No networking.** No HTTP client, no new dependency, no telemetry, nothing sent on its own. The window writes a report, opens
  the browser on the project's GitHub *new issue* page with `ctx.open_url` and puts text on the clipboard with `ctx.copy_text`; it
  never reads the clipboard. A failure to open the browser is invisible to the program, so the card always shows the plain address
  too. **The text is in the address, so GitHub receives it when the page opens**: the card says so, and *Copy report* is the way to
  send nothing until the person decides.
- **Modules** (`crates/solidify-gui/src/feedback/`; all but `view.rs` need no display and are tested everywhere): `destination.rs`
  (**the one place that knows where a report goes**, and the limits: `ISSUES_URL`, `PRIVATE_EMAIL` (`None` until the maintainer gives
  an address), `URL_BUDGET` 4,500 bytes, `ATTACHMENT_LIMIT` 25 MB, `MAX_FILE` 128 MB, `MAX_TEXT_CHARS` 6,000); `scrub.rs` (replaces what
  looks like a file path by `<path>` in every string that comes from the program); `report.rs` (one pure function that makes the
  text from plain data, with a block `solidify-report` (`report-format: 2`) first so that a cut at the end loses the least; the
  golden file is `scripts/fixtures/feedback/problem.md`, read by the Rust and the Python tests); `url.rs` (percent-encoding, a space is
  `%20`, and the address under the budget, cut between characters; only `title` and `body`: no `labels=`, which GitHub answers with a
  404 page for a person without the right, and no `template=`); `sysinfo.rs` (the operating system with the standard library only,
  on a thread, at most 2 seconds per command: Linux reads `/etc/os-release`; Windows asks `reg query` for four values and falls
  back to `cmd /d /c ver`, by full path and with `CREATE_NO_WINDOW`; macOS runs `sw_vers` and `sysctl`); `bundle.rs` (the zip
  `solidify-report-YYYYMMDD-HHMMSS.zip` with `report.md`, `model.<ext>`, `result.step`, never over the model or the result, written
  on a worker thread with `solidify_core::zipwrite`); `mod.rs` and `view.rs` (the state and the modal card).
- **Privacy is by construction.** The report is built from data, not from the text of an error that holds a path; the last gate is
  `scrub`; nothing is attached unless ticked; nothing is stored (no key in `settings.txt`).
- **The commit in the version line.** `build.rs` sets `SOLIDIFY_GIT` to the short hash of the commit being built, `-dirty` when
  tracked files differ, or `unknown` when `git` is missing or the folder is not a checkout of its own;
  `feedback::program_version()` makes `0.1.0 (<hash>)` of it, or `0.1.0` for `unknown`. It reaches the Rust program only; the
  version information of the `.exe` cannot take a hash. **A tarball unpacked at the root of another repository reports that
  repository's commit.** The command line has no commit: `solidify --version` says `solidify 0.1.0`.
- **`solidify_core::zipwrite`** (public, no dependency): `ZipEntry`, `ZipTime` (UTC, two-second steps, 1980 to 2107),
  `write_zip` and `write_zip_file(path, entries, time, overwrite)`.
- **The receiving side:** `.github/ISSUE_TEMPLATE/` (two templates and `config.yml` with `blank_issues_enabled: true`, because the
  address of the window is a blank issue with a text) and `scripts/collect_feedback.py`, which reads the issues and writes a CSV and a
  Markdown digest ([Building from source](building.md#collecting-the-reports-feedback)). The budget of 4,500 bytes comes from what
  GitHub does with an address for a visitor who is signed out.

## Model colour

`model_colour.rs` is the pure part (no egui, no OpenGL): `Rgb` (`#RRGGBB`, `RRGGBB` and `#RGB` are read), `Hsv` (exact on bytes) and
`plain_colours`, which returns the colour of the look **bit for bit** when no colour was chosen and `bytes / 255` when one was, and the
orange of the surfaces seen from behind whatever was chosen. **Only `u_front` changes** in the shader; `inspect_gl.rs` (Deviation and
Shapes) never reads the choice. `colour_card.rs` draws the picker by hand because the picker of egui is English only, flips the colour
space of the whole window and has no hex field. `settings.rs` writes `model_colour` only when a colour was chosen, so the file of a
person who never chose one is byte for byte what it was. Design: [model-colour-design.md](design/model-colour-design.md).

## Languages

The window speaks English (the default), Italian, French, German, Spanish, Portuguese (Portugal), Dutch, Polish, Swedish,
Czech, Greek, Romanian, Hungarian, Ukrainian, Russian, Simplified Chinese and Japanese. *Settings > Language* changes the
language at once and the choice is remembered; the command line stays English.

**Design** (`crates/solidify-gui/src/i18n/`):

- Every text is a variant of `Msg`; its doc comment is the English text. Each language is a module with **one exhaustive
  `match` over `Msg`**, so a missing translation is a compile error, not a blank in a window.
- Texts with values use numbered placeholders (`{0}`, `{1}`), filled in by `fill`, so a language may reorder them. They are worded
  as *label: value* and never put a number inside a sentence that would need a plural: languages disagree on plurals (Polish,
  Russian and Czech have three or four forms, Chinese and Japanese none) and a hand-made table cannot cover them.
- The library does not write sentences for the window. It reports `Issue`, `Blocker`, `Warning` and `Error` as data (their
  `Display` is the English text the command line prints) and `Lang::issue`, `blocker`, `warning` and `error` word them. With the
  state kept as data, this is why a language change is instant, also for messages already on screen, and why nothing is cached.
- The module has no window code, so its tests run on any platform: every language keeps the placeholders of English, no text is
  empty or padded, a table that mostly repeats English is rejected.
- Not translated: the details that come with the data (why an STL file is invalid, the message of the OpenGL driver, the text of an
  operating-system error), the standard dialogs of Windows (only their title and file type follow the window), the decimal point.
- **Adding a language:** copy `langs/en.rs` to `langs/<code>.rs` and translate it, add the module to `langs/mod.rs` and a line to
  the `languages!` list in `i18n/mod.rs`; the compiler and the tests insist on completeness. A language in another script needs a
  font (`fonts.rs`, `make_cjk_fonts.py`, `check_fonts.py`). Right-to-left languages are not covered.
- The translations are machine-made and were never reviewed by native speakers.

**Fonts.** Latin, Greek and Cyrillic are drawn with **Open Sans** (SIL OFL 1.1, no reserved font name), a humanist sans that looks
like Segoe UI and, unlike it, exists as the same files on every platform. It is embedded as two subsets, Regular and SemiBold, cut
from the variable font by `scripts/make_latin_fonts.py` to the characters of the 17 languages, printable ASCII and Latin-1 (333
characters, 26 KB each, kerning kept, hinting dropped). It was chosen against Noto Sans, Source Sans 3, Inter and Selawik: Selawik
has no Greek or Cyrillic, Source Sans 3 is small and has a reserved font name (a subset would have to be renamed), Inter is a
different, wide design, and Noto Sans is close but half as big again as a subset. Open Sans is a little larger than Segoe UI at the
same size, so the type scale in `theme.rs` is half a point smaller. egui's Ubuntu Light stays behind it as the fallback.

Chinese and Japanese have nothing in those, and a complete CJK font is 10 to 20 MB, against the aim of a light program, so the
window also embeds Noto Sans SC and Noto Sans JP (SIL OFL 1.1) cut down to the characters of the Chinese and Japanese tables and
the two language names (about 106 and 84 KB), fixed at the Regular weight (`scripts/make_cjk_fonts.py` subsets the variable
fonts first and then instances `wght=400`).

- Both CJK subsets are **always loaded**, because the Language submenu writes every language name whichever language is active.
  The same Han character is shaped differently in Chinese and in Japanese, so the font of the active language comes first: Open
  Sans, Ubuntu Light, the active CJK font, the other one, then the emoji fonts; egui takes, character by character, the first
  font that has it. The fonts are replaced only when that order changes. The `semibold` family is the same stack with Open Sans
  SemiBold in front.
- `scripts/check_fonts.py` rebuilds that stack for each language and looks up every character of its texts and of the language
  names, insists that Chinese and Japanese texts come from their own font and that both weights of Open Sans have every non-CJK
  character of every table. Run it after `make_latin_fonts.py` and `make_cjk_fonts.py` whenever the texts change.
- Limit: a character outside the tables, such as Chinese or Japanese letters in a file name, is drawn as an empty box. Loading a
  system font as a last fallback would fix it, at the cost of the program no longer being self-contained. The look of the fonts in
  the real window is not confirmed for the Chinese and Japanese ones.

## 3D preview

The loaded model is drawn by the GPU through an `egui_glow` paint callback inside the egui window (a CPU rasteriser would be
easier to test on a server but too slow for multi-million-triangle models, and the window needs OpenGL anyway).

- **Upload once, move the camera.** Welded vertices (12 bytes each) and `u32` indices go to the GPU when a model is loaded; per
  frame only the view and projection matrices change.
- **Flat shading without normals.** The fragment shader derives the face normal from `dFdx`/`dFdy` of the view-space position, so
  nothing but positions is stored. The light is a headlight with a small offset.
- **Back faces are orange** (`gl_FrontFacing`). On a closed, correctly oriented mesh they are hidden, so orange means holes or
  flipped triangles: a free visual check that complements the report.
- **Context requirements.** A 24-bit depth buffer and 4x multisampling. Shaders take their `#version` line from the context (via
  `egui_glow::ShaderVersion`) and need OpenGL 3.1 or ES 3.0; below that the preview shows a message and the rest keeps working.
- **Camera** (`solidify-view`, `f64`, no GUI dependency): turntable orbit with a selectable up axis (STL does not say which axis
  is up; Fusion exports Y-up by default), zoom clamped in model radii, pan where the model follows the cursor, fit/reset, and
  near/far planes that always enclose the model.

If the window does not open at all, `multisampling` in `crates/solidify-gui/src/app.rs` is the first thing to set to `0`.

### Portability on Windows

- `.cargo/config.toml` links the MSVC C runtime statically, so no Visual C++ Redistributable should be needed (never tried on a PC
  without it).
- The window is rendered with OpenGL. A virtual machine or remote-desktop session **without** GPU acceleration may only offer
  OpenGL 1.1 and fail to open the window; the options are the `wgpu` backend of eframe (DirectX 12 with a software fallback) or a
  native Win32 window. The command line is unaffected.
- **A start-up failure says why, and is tried once more.** The release `solidify-gui.exe` has no console
  (`windows_subsystem = "windows"`). When `glutin` lists no OpenGL configuration (a remote desktop, a virtual machine) `eframe` 0.35
  does not return an error: its configuration picker panics (`expect("failed to find a matching configuration ...")`). `glutin`
  0.32.3 returns an empty list on WGL and on EGL and an error on GLX and CGL. `session::run` catches that panic (Linux and Windows;
  macOS is not wired), `retry::classify_panic` takes the message for an OpenGL failure, and on Windows `retry::plan_windows` asks
  for one more start without multisampling (`SOLIDIFY_GL=1`, a new process that the first one waits for: Windows has no `exec`)
  and, when that fails too or the cause is not OpenGL, an English `rfd` message box gives the words of the library and what to
  try. Tested as data in, data out; the real failure path was never run on Windows.

## The window on Linux and macOS

The window is built on every system (what is left for Windows is `windows_subsystem = "windows"`); `eframe` and `rfd` are plain
dependencies everywhere and `build.rs` defines the configuration `xdg` for the Unixes but macOS. **The Linux window has been run by
the maintainer on Ubuntu 24.04 over a remote desktop session and works** (start, drag and drop, preview, dialogs, Convert, Show in
folder, settings, theme, `install.sh`, the maps, the queue, the Help menu); not tried on other distributions or a real GPU.
**Nothing has been run on a Mac.** It is compiled and linted (`clippy --all-targets -D warnings` on Linux, both Windows targets and
both Apple targets, with no linker) and tested without a display: the window is laid out in memory (`Frame::_new_kittest`) and every
rule that is plain data is a unit test. The studies ([Linux](design/linux-port-study.md), [macOS](design/macos-port-study.md)) hold
the reasoning, the risks and the hand tests.

Linux and the BSDs (`session.rs` starts the window, the rest is rules tested on every system):

- **`backend.rs`**: `winit` 0.30 has no file drop on its Wayland back end, so the window goes to X11 under Wayland unless there is
  no X11 or `SOLIDIFY_BACKEND=wayland` says so; the libraries of X11, Wayland, OpenGL and D-Bus are opened at run time, so no
  development package is needed.
- **`retry.rs`, `session::fail`**: opening the window can fail before anything is shown (no multisampled visual, no OpenGL 3.3 core
  context, no driver, no X11). `winit` cannot create its event loop twice in a process, so the program starts itself again with
  `exec` and gentler settings: no multisampling (`SOLIDIFY_GL=1`), native Wayland when the window had gone to XWayland, then Mesa's
  software renderer (`SOLIDIFY_GL=2`, `LIBGL_ALWAYS_SOFTWARE=1`); at most five starts. "No configuration" is an error on GLX (X11)
  but a panic on EGL (native Wayland); `retry::classify_panic` makes it an OpenGL failure like the error, and a panic that is not
  about OpenGL is raised again.
- **`dialogs.rs`**: `rfd` blocks until a dialog closes, which on Linux makes a desktop offer to kill the window, so dialogs run on
  a thread of their own and the window polls for the answer (a light veil, drops ignored meanwhile). `rfd` cannot tell "cancelled"
  from "there is no dialog", so a logger notices the failure of `zenity` and the window says so in a note; Convert then saves next
  to the model, never over a file.
- **`desktop_theme.rs`**: PC mode asks the desktop (the freedesktop `color-scheme` setting) every three seconds through `dbus-send`,
  `gdbus` or `gsettings`, because the program has no D-Bus library and `winit` gives no system theme on X11. **`reveal.rs`**
  tries `dbus-send` to `FileManager1.ShowItems`, then `xdg-open <folder>`, on a thread of its own.
- The id `solidify`, the desktop entry (`assets/linux/solidify.desktop`), the icons, the Adwaita frame that GNOME's Wayland needs, and
  `scripts/package-linux.sh` (glibc and library checks, a tarball, `install.sh`).

macOS (`macos.rs`, shared `session.rs` and `retry.rs`):

- **Documents.** Finder, "Open With", the Dock and `open -a` hand a file over as an Apple event, which `winit` 0.30 ignores.
  `macos::cocoa` defines a small Objective-C class (`objc2`) that `NSAppleEventManager` calls and reads the file list into an
  inbox that the window takes at every frame like dropped files. It is installed before the window (the document that starts the
  program is sent before `applicationDidFinishLaunching:`) and again when the window exists; `SOLIDIFY_NO_OPEN_EVENTS=1` keeps it
  out. **This is the least certain part**: written from the AppKit documentation and the sources of `objc2` and `winit`, never
  run; whether AppKit puts its own handler back after ours at launch is not known.
- The Dock icon is not replaced by the 64-pixel one eframe sets (inside an `.app` the window is given no icon); Cmd+O, Cmd+W and
  Cmd+M are `App::mac_shortcuts`; "Show in folder" is "Reveal in Finder"; a Mac with no multisampled pixel format starts the
  program again without it (`retry::plan_mac`).
- **The bundle:** `Info.plist.in` (identifier `org.solidify.solidify`, macOS 11 as the minimum because `rfd` uses the
  UniformTypeIdentifiers framework, a document type for each input format), `solidify.icns`, `scripts/make_macos_bundle.py` and
  `scripts/package-macos.sh`; the signature is ad hoc and the package is not notarised, because the project has no Apple Developer
  account.

## Measured

Single thread, release build. On the development server (Linux), a binary STL of a sphere with 1,998,000 triangles (95 MB):
`solidify info` (read, weld, validate) about 0.7 s and 169 MB peak; the stripped `solidify` is 0.40 MB. On a Windows 11 PC,
conversion to STEP: a slab of 2 million triangles (one flat face on top and one underneath) takes 2.3 s and 275 MB and gives 6 faces and 5.7 KB; a UV sphere of 2 million triangles (only pairs of triangles are flat) takes 11.8 s and 534 MB and gives a 1.0 GB file.

The search for curved surfaces is an extra pass: a sphere of 1,957,200 triangles with none takes 28 s (the alignment adds a hash lookup and a check of the corners for each of its
910 thousand unrelated flat faces; the library's `Analytic` and `Planar` modes take 26 s and 14 s); the slab takes 3 s in every mode. Three searches were quadratic on a fine sphere and were made linear, which is worth
remembering when touching them: the strips of facets of each link of each region (a strip that was grown and rejected is now marked),
the march of the bands (points are found in a grid of cells, the profile is checked against the curve and fitted again only when the
points have doubled, and a march that failed marks what it has been over), and the alignment (directions are found through a hash of
their cell and lines through a hash of where they cross a plane).

`scripts/real_world_report.py` measures a models database (faces by kind, the share of the triangles that are in a real face, the
size of the STEP file, time and memory). Executables (release): `solidify.exe` 0.62 MB,
`solidify-gui.exe` about 7.3 MB.

## Conversion strategy

The levels are faceted (M1), planar faces (M2), analytic surfaces (M3), regularised (M4) and free-form (M5; NURBS patches for organic regions are opt-in, `--nurbs`). The writer is built for what follows: faces already have the general shape (a plane or surface, a loop of oriented edges shared by
two faces), so each level added geometry, not a new file structure. What each level delivers and where the limits are:
[How close to a native CAD file?](roadmap.md#how-close-to-a-native-cad-file); how the recognition works:
[How it works](how-it-works.md). The B-spline patches have their own note, [nurbs-design.md](design/nurbs-design.md).

## Development setup on Windows

Dependencies come in three layers: the **Rust libraries** (`Cargo.toml` and `Cargo.lock`), the **Rust version** (`rust-toolchain.toml`
pins 1.92.0 with `clippy` and `rustfmt`) and the **system tools Cargo cannot install** (Git, rustup and the Visual Studio Build Tools,
the MSVC linker). `scripts/setup-windows.ps1` covers the third layer and installs the toolchain of the second. Design choices:

- **A script, not an executable:** it can be read before running, does not trigger warnings about unsigned programs, and avoids
  compiling an installer with a toolchain that is not installed yet. A **`.cmd` wrapper** bypasses the default PowerShell policy for
  that one process.
- **Detection decides, not exit codes.** Git and rustup are looked up on `PATH`, the C++ workload through `vswhere`, the toolchain
  through `rustup`; after installing, everything is checked again, because `winget` also returns non-zero for "already installed".
- **`-Check`** only reports; running without it installs what is missing through `winget` (`Git.Git`, `Rustlang.Rustup`,
  `Microsoft.VisualStudio.BuildTools` with the `VCTools` workload) and ends with `cargo test` plus a debug build of the window.

Limits: it needs `winget` (otherwise it prints download links) and is written for 64-bit Intel/AMD Windows. It has been run on a
Windows 11 PC, where it installed Rust and the Build Tools.

## Testing

`cargo test --workspace` runs the tests, and needs no model: every test builds its own shapes, so a clone of the repository builds and tests with nothing else
(on Linux, AlmaLinux 8, no display, 1,198 passed, 0 failed and 28 ignored on 2026-11-22, when some of them read the maintainer's models). The ignored ones that read models are run on
request against a models database ([models](models.md)): `SOLIDIFY_MODELS=FOLDER cargo test -p solidify-core --release -- --ignored`; without the variable they print
`skipped: SOLIDIFY_MODELS not set` and pass. They check what holds for any model: the solids and voids written and read back by the independent reader (model C and model A
as `BREP_WITH_VOIDS` among the models they were first run on), the 3MF files read with a finite box, the survey of the free-form regions and the B-spline patches, and the same file from the command line, a batch and a conversion with a report
(`-- --ignored real_ --nocapture --test-threads 1` for the diagnoses of `nurbs`). The scripts have
their own tests (`venv/bin/python -m unittest discover -s scripts`; the `verify_step.py` ones need OpenCASCADE and are skipped without it),
`scripts/test_linux_scripts.sh` checks the Linux scripts on dummy files and `scripts/check_shaders.py` draws both OpenGL programs
on Mesa with no display. The tests are unit tests next to the code, with these tools:

- **`testutil.rs`** builds the test meshes: cubes, spheres, models made of cells (`voxels`: big flat faces of many coplanar triangles,
  with holes), prisms, plates with a round hole, solids of revolution (`revolution`, `arc`: chamfers, fillets, domes), walls meshed
  the way real exporters do (`staggered_*`), `turned` (any of them in a generic position with the noise of `f32`) and writers of
  binary and ASCII STL.
- **An independent STEP reader** (`step/testkit.rs`) that follows loops with holes, reads circles, the four curved surfaces and
  B-spline surfaces, integrates volumes and judges the file by its own declared uncertainty; **a comparer** (`step/same.rs`) that
  decides whether two files are the same solid.
- **OpenCASCADE outside `cargo test`:** `scripts/make_parts.py` builds the parts (hollow ones, crossing holes, free-form walls and the
  damaged copies among them; each can be built as `part+turned`, turned about a skew axis and moved), Solidify converts them, and
  `verify_step.py` compares volume, area, bounding box and the number of faces of each curved kind (`--aligned` requires the faces
  meant to be parallel or perpendicular to be so to 1e-11). `make_3mf.py`, `make_obj.py` and `make_ply.py` write the same parts as
  other formats and `make_batch.py` converts a mixed folder in one batch.
- **The window without a display:** egui lays a frame out into shapes in memory (`Context::run_ui` with
  `eframe::Frame::_new_kittest`), which is enough to test that every language draws in both themes and sizes, that no text spills
  out or overlaps another in 17 languages, that the menus open and fit at 860 x 560, that settings are saved and restored, which menu entries are enabled in each state, and the projection maths of the
  view. The OpenGL drawing itself, the native dialogs and the real launch of a file manager have no test. `preview.rs` is a small
  software renderer that writes PPM pictures to judge the layout (`SOLIDIFY_PREVIEW_DIR=dir cargo test -p solidify-gui
  render_previews -- --ignored`); the 3D view is a disc where the model would be.
- **Regression rule:** the 88 conversions judged by OpenCASCADE (44 parts in two modes) must not change, and on a models database `scripts/check_golden.py --compare` must find nothing WORSE than the run before; a test is written for every fix and fails without it.
