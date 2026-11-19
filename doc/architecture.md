# Architecture

## Layout

```text
Cargo.toml              workspace (release profile: speed, LTO, stripped binary)
.cargo/config.toml      static C runtime for the Windows MSVC target
rust-toolchain.toml     pinned Rust version (1.92.0) with clippy and rustfmt
.gitattributes          LF in the repository; CRLF for Windows scripts, LF for .sh and .desktop
                        (Linux refuses a CR), binaries untouched
scripts/                setup-windows.ps1 (+ .cmd wrapper)
                        verify_step.py (OpenCASCADE check; judges a result of 190,000 faces in about 200 s),
                        make_parts.py (CAD-like test parts, hollow ones included), test_verify_step.py
                        real_world_report.py (the recognition and the STEP size on samples/real-world/),
                        step_stats.py (where the bytes of a STEP file go), and their tests
                        (test_real_world_report.py, test_step_stats.py)
                        make_3mf.py, make_obj.py, make_ply.py (write an STL as a 3MF, an OBJ or a PLY)
                        make_3mf_slicers.py, test_make_3mf_slicers.py (14 packages in the layouts of PrusaSlicer,
                        Bambu Studio and OrcaSlicer, Cura and the production extension, each with a promise of
                        what a reader must do with it)
                        make_batch.py (a mixed folder of models, converted in one batch and judged
                        by OpenCASCADE)
                        make_latin_fonts.py, make_cjk_fonts.py, check_fonts.py (the fonts of the window)
                        make_icons.py (the icons and the drawings they come from, derived from the mark),
                        make_icns.py (the macOS icon), make_lockups.py (the lockups of brand/ without the
                        line under the wordmark), contrast_table.py (the contrast of the palette),
                        test_make_icons.py, test_brand.py, test_contrast_table.py
                        package-linux.sh, install-linux-user.sh (the Linux tarball and its installer)
                        package-macos.sh, make_macos_bundle.py (the macOS zip and Solidify.app)
                        make_status.py, readme_images.py, make_wordmark.py + wordmark.json,
                        test_make_status.py (the README status, its pictures and doc/status.md)
                        test_package_macos.py, test_make_macos_bundle.py (the macOS packaging, with
                        stand-ins for the tools of a Mac)
                        check_shaders.py (both OpenGL programs on Mesa with no display, 80 checks),
                        test_linux_scripts.sh (the Linux scripts on dummy files)
                        collect_feedback.py, test_collect_feedback.py, fixtures/feedback/ (the reports of
                        the Help menu, read from GitHub issues: see Reporting a problem)
.github/ISSUE_TEMPLATE/ the issue templates and config.yml that go with the Help menu
brand/                  the logo as the brand publishes it (the mark, two lockups) and where it comes from
samples/real-world/     seven models from real projects (not ours: see its README for the licences) and the
                        table of what the program makes of them, the place for those numbers
crates/
  solidify-core/        library; two small dependencies, both for 3MF only (miniz_oxide, quick-xml)
    format.rs             InputFormat (STL, 3MF, OBJ, PLY) / OutputFormat (mirror the GUI selectors)
    error.rs              Error / Result
    warning.rs            Warning: notices that do not stop the work (data, not text)
    mesh.rs               indexed Mesh + MeshBuilder (vertex welding, fast hasher); `Mesh::offset`, where the
                          numbers of a text file stand in their file (see Where a part sits)
    stl.rs                binary + ASCII STL parser
    precision.rs          how many digits the numbers of a text file were written with (STL, OBJ, PLY), the
                          decimal lattice that a binary file was rounded to, the noise that the `f32` numbers
                          of a mesh explain and the limit for the corners on a boundary (see Tolerance, noise and
                          position)
    position.rs           where a model stands, for the readers that have its numbers as text (ASCII STL, PLY, 3MF):
                          the round centre that is taken off a part far from its origin and kept in `Mesh::offset`;
                          position/guard.rs (tests only) guards `Brep::translate`, which moves the faces back
    obj.rs                OBJ reader: v, f, o (no dependency)
    ply.rs                PLY reader: ASCII and binary, both byte orders (no dependency)
    polygon.rs            the cutter of polygons into triangles, shared by OBJ and PLY
    threemf/              3MF reader: mod.rs (package, build items, transforms), model.rs
                          (the XML as a stream), zip.rs (a small ZIP reader for hostile input), slicer.rs (the
                          settings files of the slicers: which parts are modifiers, supports or cuts) and
                          slicer_tests.rs (the layouts of the slicers built in code)
    zipwrite.rs           the ZIP writer, public: the zip of the Help menu (see Reporting a problem)
    validate.rs           MeshReport and Issue: topology, area, volume, degenerate triangles
    unit.rs               LengthUnit (um, mm, cm, m, in, ft)
    topology.rs           shared edges, the triangles of each edge, and shells of a closed mesh
    repair.rs             repair of meshes that are not closed solids: cracks, needles, caps (triangles
                          on a line that close a T-junction), repeated and turned triangles, holes,
                          pieces that face inwards (turned by the rule of the export, see nesting.rs)
    solid.rs              what can become a solid: checks, fixes, refusals (Blocker); which shell is a solid
                          and which a cavity of one (`Solid::solids`, `voids`); `Solid::placed_brep`, the B-rep
                          moved back to where the file put the part
    nesting.rs            solids with voids: which shell is a solid, a cavity of a solid or a solid in a
                          cavity, by the way it faces and where it lies (the winding number of a vertex), and the
                          cavities that touch or cross the shell around them, which are refused
    planar.rs             planar regions: coplanar triangles found by region growing (M2)
    curved.rs             the curved surfaces as one type: cylinder, cone, torus, sphere, extrusion
    cylinder.rs           rings and strips of planar facets that are one cylinder (M3.1), the
                          cuts where another surface ends it (M5 step 1), and the slivers of a
                          sphere to take out of a facet (M5 step 3)
    crossing.rs           the wall of a hole drilled across a cylinder, fitted from the triangles
                          across the cuts (M5 step 1)
    bands.rs              cones, tori and spheres found by marching from a known circle (M3.2)
    spline.rs             B-spline curves: free-form edges and the profile of a free-form wall
    extrusion.rs          free-form walls: a smooth curve swept along an axis (M5.1), found from chains
                          of facets or by marching from the outline of a flat face (M5 step 2)
    chords.rs             chords: how far a chain of straight edges may be from the surfaces it bounds where a curved
                          face ends and no exact edge is known (`brep.rs` builds the faces, `Boundary::Chords`)
    fit.rs                cylinders, cones, spheres and tori found by fitting the triangles that nothing took, with no circle
                          to start from (on by default; `solid.rs` keeps them only where they leave fewer faces and add no
                          uncertainty, `Regions::budget`)
    shapes.rs             the order of the search (walls from outlines, cylinders, chains of facets,
                          bands, walls across a cylinder), which candidates are kept, which merge,
                          and the second search with the slivers freed (M5 step 3)
    regular.rs            alignment: parallel, perpendicular, coaxial, equal radii (M4)
    brep.rs               faces from regions: edges, loops with holes, exact corners (M2),
                          circles and curved faces with their seams (M3.1, M3.2), miters and
                          saddle curves as B-spline edges (M5.2, M5 step 1), the deviation (M4), what each
                          shell is (`Brep::roles`: a solid or a void)
    nurbs.rs, nurbs/      B-spline surface patches fitted to free-form regions (surface, fit, param, check,
                          study, survey, boundary: the curves where flat faces cut a patch; real.rs, tests on
                          the real models); only `solidify convert --nurbs` (opt-in) uses them, through `nurbs_faces.rs`
    nurbs_faces.rs        the opt-in path: the faces of a fitted patch of the B-rep replaced by one face on its B-spline
                          surface (`Surface::Nurbs`), with the loops the replaced faces had and one B-spline edge for every
                          run where a flat face cuts the patch (`fit_with_edges`, `Brep::node_of`); a patch whose surface
                          leaves the facets at 12 points a side stays triangles; `NurbsReport` says why patches stay
    step/format.rs        STEP numbers, text, dates; snapping f32 to its decimal; a computed value written to a
                          given number of decimals
    step/writer.rs        the STEP writer for any such solid: the options (`StepOptions`, with the `Compact`
                          variants, on by default), the stats and the order of the file (streamed in one pass)
    step/sink.rs          the entity sink: hands out the numbers as it writes (dense, from 1), children first,
                          and writes once what repeats (points, directions, vectors, placements, curved surfaces)
    step/edges.rs, faces.rs, shells.rs   the entities of each family: curves and edges; planes, curved
                          surfaces, loops and faces; the shells, solids and `BREP_WITH_VOIDS`
    step/testkit.rs       independent STEP reader used by the tests (planes, curved surfaces,
                          circles, B-splines, B-spline surfaces with an evaluator, voids, volumes)
    step/legacy.rs, same.rs, void_tests.rs, nurbs_tests.rs   (tests only) the writer of `sw-dev` 5672f20 kept as the
                          oracle, the comparer that decides whether two STEP files are the same solid, the tests that
                          read hollow parts and the real files with cavities back, and those that write B-spline
                          faces and read them back (with the negative tests: corrupted files the reader must refuse)
    testutil.rs           (tests only) the builders of the test meshes: cubes, spheres, prisms, plates with holes,
                          solids of revolution, walls meshed in the ways of real exporters, `turned`, STL writers
    convert.rs            load() and export(): the entry points of CLI and GUI
    inspect.rs            analyse(): the faces the exporter makes with their numbers, the face of every
                          triangle, the deviation of every vertex, and the report (JSON and CSV)
    batch.rs, batch/      many models in one go: collect (files, folders, patterns), names, convert one
                          file, run on a few threads, totals and summaries; shared by CLI and window
  solidify-view/        library, no dependencies: viewing logic, no GUI toolkit
    camera.rs             orbit camera, view/projection matrices
  solidify-cli/         `solidify` executable, no dependencies (hand-written parser)
    main.rs               the commands `convert` and `info`, the options, `--report`
    batch.rs              `convert` with several inputs: the batch options, the table, the summary
  solidify-gui/         `solidify-gui` executable (eframe/egui + rfd): Windows, Linux and macOS
    build.rs              icon and version information in the .exe (Windows SDK rc.exe);
                          defines the configuration `xdg` (Unix but macOS); says which commit is built
                          (`SOLIDIFY_GIT`: the short hash, `-dirty`, or `unknown`)
    drop.rs               portable rules: a model file is an input, anything else is refused; the
                          filters of the file dialogs; the unit a file declares (all tested everywhere)
    i18n/                 the texts of the window in 17 languages (portable, tested everywhere)
      mod.rs                Lang, fill(), words Issue/Blocker/Warning/Error
      msg.rs                Msg: the list of messages
      langs/                one file per language
    theme.rs              colours (light, dark), sizes, type scale, the egui style
    fonts.rs              Open Sans, the two CJK subsets and egui's fonts as fallback
    icons.rs              the small icons, drawn with the painter, and the entry point of the logo
    logo.rs               the mark of the brand, painted from the numbers of the SVG (tests compare them)
    widgets.rs            main button, segmented control, rows, glass panels
    app.rs                state, worker threads (read, repair, convert), the frame, the tests
    topbar.rs             logo, the menus as data (File, Settings, Help), tagline
    menu.rs               reusable macOS-style menus: Menu, Entry, bar()
    settings.rs           the look, language, surfaces, the colour of the model (if chosen) and recent files
                          remembered between runs (portable)
    model_colour.rs       the colour a person may choose for the model: hex, hue-saturation-value, the
                          colours the plain shader is given (portable, no egui)
    colour_card.rs        the card that picks it: Settings > Model colour > Choose a colour...
    reset_card.rs         the card that asks before the settings are forgotten: Settings > Reset settings...
                          (a modal card of the window, in its look; no native message box, no zenity)
    feedback/             the Help menu: report a problem, send a request or feedback (see Reporting a
                          problem): destination.rs, scrub.rs, report.rs, url.rs, sysinfo.rs, bundle.rs
                          (portable, tested everywhere), mod.rs (the state), view.rs (the card)
    reveal.rs             "Show in folder" ("Reveal in Finder"): the commands of each system (portable)
    dialogs.rs            the native file dialogs (open, folder, save) on a thread of their own, and the note
                          when there is none
    backend.rs            which window system a Linux session gets (X11 under Wayland, by rule)
    session.rs, retry.rs  how the window is started on Linux and macOS, and the restarts with
                          gentler OpenGL settings when it cannot open
    desktop_theme.rs      the dark or light look of the desktop on Linux, for PC mode
    macos.rs              what a Mac needs: documents from Finder and the Dock, the bundle path,
                          Cmd shortcuts
    queue.rs, queue_view.rs  the queue of several models: its rows and states (portable, tested with
                          real files) and the card that draws them
    inspect.rs            the state of the analysis of the loaded model and the data the maps draw from it
    inspect_gl.rs         the OpenGL side of the maps: a second shader and buffers of their own
    inspect_panel.rs, inspect_list.rs   the selector and the legend; the list of faces
    hero.rs               the drop card: welcome, reading, read errors
    inspector.rs          floating panel: verdict, measurements, output, Convert, help popover
    overlay.rs            toolbar, mouse hint, drag highlight, note about a refused drop
    viewer.rs             3D preview: OpenGL drawing + mouse navigation
    preview.rs            (tests only) software picture of the window, see Testing
    assets/fonts/         Open Sans, Noto Sans SC and JP subsets and their licences
    assets/icons/         the two small drawings of the mark, solidify.ico, solidify.icns, window-64.rgba
    assets/linux/         solidify.desktop
    assets/macos/         Info.plist.in
doc/                    documentation (this folder), the generated doc/status.md from
                        doc/status.json and its pictures in doc/status
doc/design/             the design notes and studies of the work (one note per subject)
```

`default-members` are the core, the view crate and the CLI, so a plain
`cargo build` and `cargo test` stay fast and never touch the 120 to 170 GUI crates;
the GUI is built with `-p solidify-gui` (`cargo test --workspace` runs the window's tests too).

## Data flow

```text
file --stl, threemf, obj or ply::parse--> MeshBuilder (welds vertices while reading)
     --> Mesh (indexed triangles) --validate::analyze--> MeshReport
     --> LoadedModel --repair::repair (only if it cannot be exported)--> LoadedModel
     --> solid::prepare--> Solid
     --planar::grow--> Regions --shapes::find--> Regions --regular::align--> Regions
     --brep::build--> Brep --step::write_step--> STEP file
```

`shapes::find` and `regular::align` are optional (see `FaceMode`): the flat faces
only, the shapes as they were fitted, or the shapes aligned (the default).

`solid::prepare` also sorts the closed pieces (shells) of the mesh into solids and cavities (`nesting.rs`, see
[Solids with voids](#solids-with-voids)): `Solid::brep` builds the faces from a copy of the mesh in which the triangles of
every cavity are turned round, so that for the recognition a cavity is a shell like any other, `Brep::roles` says which
shells are voids, and the writer writes a `BREP_WITH_VOIDS` for a solid that has some.

A text file (ASCII STL, OBJ, PLY) leaves its digits behind: the reader counts them and the mesh
carries the step the numbers were rounded to (`Mesh::resolution`), which `solid::prepare` and
`Solid::brep` use (see [Text files with few digits](#text-files-with-few-digits)). A part that stands far from its
origin in a text file (ASCII STL, PLY, 3MF; not OBJ) is read about a round centre that the mesh keeps in `Mesh::offset`,
and `Solid::placed_brep` moves the finished B-rep back before the writer and the analysis see it (see [Where a part
sits](#where-a-part-sits)). `inspect::analyse`
runs the same recognition as `export` and keeps what it found (see [Inspecting the result](#inspecting-the-result)),
and `batch` runs `load`, `repair` and `export` (or `analyse` and `Analysis::export` when a report is
asked for) over many files (see [Batch conversion](#batch-conversion)).

`load` picks the reader by the extension of the file (`InputFormat::from_path`) or by the format
it is told (`load_as`). `repair` runs between `load` and `export`, in the command line (`convert`;
`--no-repair` skips it) and in the window's reading thread (`App::read_model`: read, repair, list
what still stands in the way), and it returns `None` for a model that needs nothing.

`load` and `export` are separate on purpose: the GUI shows the report before the
user decides to convert, and conversions run on worker threads.

Notable details:

- **Format detection is structural.** A file whose size equals `84 + 50 * n`
  (with `n` read from the header) is binary even if its header starts with
  `solid`, which many exporters do. Only then is the text checked.
- **Welding while reading.** STL repeats every corner of every triangle; the
  builder merges bit-identical vertices as it goes, so no "triangle soup" copy
  is ever held in memory. A multiplicative hasher with a murmur-style finaliser
  replaces SipHash (hostile-input resistance is irrelevant here).
- **Volume relative to the box centre.** The signed-volume formula sums terms of
  size distance³; far from the origin it would cancel catastrophically.
  Computing relative to the centre of the bounding box keeps it exact.
- **No units.** STL and OBJ have none, so reports carry plain numbers. The user declares
  the unit (millimetres by default); a 3MF declares its own (`LoadedModel::declared_unit`),
  which preselects it. The numbers are never scaled and the unit is only written into the STEP
  file, so a CAD tool reads the model at exactly its size. `LengthUnit` has six units: um, mm, cm,
  m, in and ft (the STEP writer writes the foot like the inch, as a conversion-based unit of
  304.8 mm).

## Input formats

`InputFormat` has four variants, STL, 3MF, OBJ and PLY (`format.rs`; the GUI selector and the
command line list `InputFormat::ALL`). The four readers end in the same `Mesh`, built by
`MeshBuilder` with vertices welded, and `load_as` wraps it in a `LoadedModel` with its report,
its warnings, the format, whether an STL was binary or ASCII (`stl_kind`) and the unit the file
declares (`declared_unit`: only a 3MF has one). What a reader refuses is data too:
`Error::InvalidFile { format, detail }` (the format is named, so the window says "not a valid 3MF
file"), `Error::UnsupportedFeature` and `Error::SeveralObjects { format, found }`; what it leaves
out is `Warning::SkippedObjects`. The choice of the formats (3MF, OBJ and PLY, in that order, all done) is the
maintainer's, from the candidates of the [study of input formats](design/input-formats-study.md). What each format reads, refuses and does with the unit, as the user meets it, is in [Input formats](usage.md#input-formats); the bullets below keep what only the code shows.

- **3MF** (`threemf/`). A ZIP package of XML parts, read for hostile input: the ZIP reader
  (`zip.rs`) reads the central directory with ZIP64, checks every offset and size against the bytes
  that exist, refuses encryption, split archives and any method but stored and deflated, checks the
  CRC-32, and an entry may inflate neither beyond what its directory entry says nor beyond 4 GiB
  (it is read in 64 KiB pieces, never held whole); the XML reader (`model.rs`) works on a stream of
  `quick-xml` events, never a tree, refuses a DOCTYPE, limits nesting and the size of one event,
  and counts the vertices, triangles, objects, components and build items of all parts against one
  budget. `mod.rs` finds the model through `_rels/.rels`, follows the `<build>` items and the
  components (depth 32, 100,000 placed meshes, 1,000,000 visits, 1,000 parts at most) with their
  transforms (row-vector convention, composed and applied in `f64`, rounded to `f32` once, the
  winding turned round for a mirror) and follows the production extension (`p:path`) into the files
  that Bambu Studio and OrcaSlicer write.
  **What a slicer says is not the shape is left out and counted** (`threemf/slicer.rs`, since
  2026-11-16, [3mf-audit.md](design/3mf-audit.md)): the modifiers, support blockers and enforcers (a part of a
  Bambu Studio or OrcaSlicer object, a volume of a PrusaSlicer object, read from
  `Metadata/model_settings.config` and `Metadata/Slic3r_PE_model.config`, at most 8 MB, no DOCTYPE, a file that cannot
  be read means "no hints") and the build items marked `printable="0"` are counted in `Warning::SkippedObjects`
  (no new variant and no new text: the command line, the card of the model and the card of the result say it); a
  **negative volume** (a cut that the slicer makes only when it slices) is refused by name
  (`Error::UnsupportedFeature`); a build of nothing but items that are not printable says so.
- **OBJ** (`obj.rs`, no dependency). Positions are read as `f32`; CR LF, a bare CR, a byte order mark and `#` comments are understood. A quad or a
  polygon is cut by the cutter of `polygon.rs` (shared with PLY): it clips ears in the plane of the
  Newell normal, so a concave face is cut correctly and every corner stays a corner (a corner dropped
  from one face would open the edge with its neighbour); a convex quad is cut along its shorter
  diagonal whichever corner the file starts at; a degenerate polygon gets a fan, whose zero-area
  triangles the export reports; a face has at most 1,000 corners.
- **PLY** (`ply.rs`, no dependency; the format of scanners, photogrammetry and mesh tools). Every other property, list and element is stepped over exactly, from the header alone, in text and in binary. A `face` element that comes before `vertex` is read and checked afterwards; polygons go through the cutter.  A count in the header is never trusted to size anything: a
  header that declares four billion vertices for a file of a hundred bytes fails at once, without
  allocating.
- **In the window.** The input selector lists every format; `drop.rs::dialog_filter_list` is what a
  file dialog is given (the selected format first, the others as filters; each extension in both
  cases, because the dialogs of Linux match a glob letter by letter); `drop.rs::unit_after_reading`
  decides the unit (a declared unit wins, even over the user's choice; a later file that declares
  none gives up what the earlier one chose but not the user's own choice). The desktop entry of
  Linux and `Info.plist.in` of macOS name every format, and a test fails for one that is not named
  (the `match` has no wildcard, so a new format will not compile until it is named).
- **Verification.** `scripts/make_3mf.py` (any unit, a scale, a move or a mirror, several copies, the
  production layout, a support object), `scripts/make_obj.py` (quads, negative indices, normals,
  textures, colours, split vertices, groups, CR LF, continuations, several objects) and
  `scripts/make_ply.py` (ASCII, binary in either byte order, `float` or `double`, any count and index
  type, quads, extra properties and lists, split vertices, faces before vertices, a CR LF header) write
  an STL as a 3MF, an OBJ or a PLY, independently of the Rust readers, and `verify_step.py` compares the
  STEP file with the reference in OpenCASCADE: valid, with the faces, bounding box, volume and area of
  the STL (the parts with crossing holes give the same faces, edges and vertices from every format;
  of 54 damaged PLY copies 51 repair to the original solid, and the other 3 are a bracket with all four
  kinds of damage at once, which the damaged STL refuses in the same way). A 199,080-triangle OBJ reads
  in 0.15 s (the same STL in 0.11 s), a PLY in 0.15 to 0.26 s, and 400,000 split vertices in 0.27 s.
  `scripts/make_3mf_slicers.py` writes 14 packages in the layouts of the slicers (PrusaSlicer, Bambu Studio and
  OrcaSlicer, Cura, the production extension, mirrors at every level) and `solidify info` is run over them against a
  promise for each; the same layouts are built in code in `threemf/slicer_tests.rs`. The one real file from a slicer (`model-b.3mf`, read where the slicer puts it: an ignored test checks its box), what is not tried yet and the files that would settle it are in [Input formats](usage.md#input-formats).

## Text files with few digits

The tolerance, the digits that are enough and the limits are in
[How text files with few digits are read](how-it-works.md#how-text-files-with-few-digits-are-read); the
design decisions:

- **The digits are counted, not guessed.** `precision.rs` (`Digits::see`, `Digits::step`) looks at every
  number of the file as written (a sign, a point, an exponent; zero and what is no plain decimal number say
  nothing; fewer than 64 numbers say nothing). It keeps the most significant digits any number has and the
  last digit of the finest number; the step is the coarser of the one by significant digits at the size of
  the largest coordinate and the one by decimals. The ASCII STL reader, `obj.rs` and `ply.rs` fill
  `Mesh::resolution` with it (`0` for a binary file, and when nothing is known or the step is no coarser
  than an `f32`); `repair` carries it over.
- **Two looks at the same solid.** `Solid::brep` recognises the surfaces with the tolerance of an `f32` and,
  when `planar::rounded_tolerance` gives a coarser one (twice the step, `RESOLUTION_MARGIN`; never more than a
  thousandth of the size of the model, `MAX_FRACTION_OF_SIZE`; only if it exceeds 1.5 times the finer), again
  with that. Both are built (`finish(exact)`, `finish(coarse)`), and the second is kept only when its faces are
  at most 80% of the first's (`MIN_GAIN`) **and** its largest vertex distance is within the tolerance it was found
  with (`Brep::max_distance`). A test pins that the digits
  never make the result worse (a 360-sided prism with three digits, a sphere with five).
- **The analysis follows.** `inspect::analyse` calls the same function, so the faces on screen, in the report and
  in the file are the same ones (a test pins it with a tilted cube written with 5 and with 9 significant digits).
- **Cost.** The second look is a second build of the model only when the numbers were rounded and the regions
  found with the coarse tolerance are at most 80% of the first's: about 29% more time on a 204,000-triangle text
  file with few digits (measured by the reviewer), nothing on a binary file.
- **A binary file that was rounded.** `precision::lattice_step` reads a rounding from the numbers themselves and `solid::prepare` makes it the `Mesh::resolution` of the solid when the reader gave none, so that everything that follows the digits follows it. `Solid::lattice_only` remembers that it is no digits: a mesh of more than 60,000 triangles is not searched a second time (`LATTICE_PASS_LIMIT`, `second_look`), a text file always is. The numbers, the model A and the limits: [How it works](how-it-works.md#binary-files-rounded-to-a-decimal-step-the-lattice).
- **Not done and checked.** Noise, and a file rounded more coarsely than the cap, stay as they are (see Limits in how it works). `make_batch.py` writes the bracket and the combo with six significant digits and the shaft with four decimals as text files and requires the faces of their binary twins; none from a real program.

## Where a part sits

The design notes are [3mf-audit.md](design/3mf-audit.md) (section 4, Navy, 2026-11-16) and [tolerance-design.md](design/tolerance-design.md); the
explanation and the numbers are in [How it works](how-it-works.md#where-a-part-sits-text-files-are-read-about-a-centre).

- **The problem.** A mesh keeps its corners as `f32`, whose steps grow with the size of the number, and the tolerance follows the
  largest coordinate, so the same part was recognised differently where it sat in its file (a rounded box written as text: 26 faces
  at the origin, 8,510 at (600, -250, 15)).
- **What was built.** The readers of the formats whose numbers are text (ASCII STL, PLY text and `double`s, 3MF; OBJ is on hold and
  untouched) have the numbers as `f64`; `position::round_centre` gives a round centre on each axis on which the model is far from its
  origin (`FAR` = 2: its largest coordinate more than twice its size; the middle of the box rounded to a power of ten of the size of
  the part); it is subtracted before the numbers are rounded to `f32` and kept as an `f64` in `Mesh::offset`. `repair.rs` and
  `solid::clean` copy the offset as they copy `resolution`; `Solid::placed_brep` (and `placed_brep_chords`) moves the finished B-rep
  back; the writer and the analysis (`inspect.rs`, which adds the offset to the corners it reads from the mesh) take the faces from
  there. A model that is not far from its origin is read as before; in a 3MF the translation of the build item is the offset, exactly.
  `Mesh::offset` is public data of a public struct: a program that reads `LoadedModel::mesh` and compares it with the faces must add
  it (the window draws the mesh in its own frame, which is what it needs).
- **Guarded** by `position/guard.rs` and `threemf/slicer_tests.rs`: ten parts with every kind of face the writer can say, plain and
  turned, as ASCII STL at the origin and at (600, -450, 300) and as 3MF with a build item and with a mesh stored far, compared with the
  one at the origin (counts, volume, every position moved by the shift, every direction) and by the face reports; a deliberate fault in
  each part of `Brep::translate`, in `Solid::placed_brep` and in the offset of `inspect.rs` fails both tests.
- **What it does not do:** a binary STL and a binary PLY of `float`s are final and are not touched (a decimal lattice is looked for
  instead, see [Text files with few digits](#text-files-with-few-digits)); the binary numbers at 1,000 mm and the text with seven digits
  or fewer are in [How it works](how-it-works.md#where-a-part-sits-text-files-are-read-about-a-centre). OBJ keeps `f32`.

## Tolerance, noise and position

The design note is [tolerance-design.md](design/tolerance-design.md) (2026-11-16): what the tolerance of the recognition is,
what the position of a part does to it, what was measured, the rules that came out of it, and what is left.

- **One number carries the recognition.** `planar::tolerance` is four units in the last place of the largest
  coordinate (`4 * f32::EPSILON * largest`, at most a thousandth of the size of the model). It grows with the
  position of the part, and so do all the limits written as multiples of it (`ROUGH`, `STRICT`, the move of a
  node, the radii of the alignment).
- **The limit for a small triangle follows the noise** (`planar.rs`, `precision.rs`): a triangle of less than 5% of
  the area of its region that is farther from the plane than `min(SLIVER_DISTANCE * tolerance, SLIVER_NOISE * noise)`
  is let go (`SLIVER_DISTANCE` 0.5, `SLIVER_NOISE` 2), where `noise` is `Regions::noise`, that of the whole mesh,
  not of the triangle (note, 4.1).
- **The limit for a corner on a boundary** (`Regions::boundary_tolerance`, `precision::boundary_limit`) is
  `max(tolerance, min(1e-3, 3e-5 * diagonal), 2 * resolution)`; `bands::march_pass` and `brep.rs` (`chords.rs`) read
  it, and what such corners are off by is measured like every other corner (`Brep::max_distance`) and declared in
  the file (note, 4.2).
- **The lattice of a binary file** (`precision::lattice_step`, `Solid::lattice_only`): see
  [Text files with few digits](#text-files-with-few-digits).
- **Not done** (the note's hand-over): the pinch fan cut ([walls-design.md](design/walls-design.md) 4.7), a quantised part
  that is also turned (the node move is capped at eight tolerances) and the `offset` part of the position battery.
  **Recorded and not built:** a deliberately lossy tolerance for a lighter file; the note says it must be an opt-in
  with a declared tolerance and never an accident of the position.

## Inspecting the result

The design note is [inspect-design.md](design/inspect-design.md); this is what was built, on `sw-dev`.

- **One analysis, written and shown.** `inspect::analyse(model, FaceMode)` runs the recognition of the exporter
  (the same code, the same mode) and keeps an `Analysis`: the faces in the order of the STEP file with their `Geometry`,
  the face of every triangle (`Owner`), the distance of every vertex from the result and, per face, the area, the
  bounds, the edge uses and the deviation; the triangles that no face took are grouped by the edges they share into
  *patches* of the kind `Leftover` (the API is in [the note](design/inspect-design.md#the-api-core)). The analysis owns the
  `Brep` that `Analysis::export` writes, so a conversion from an analysis does not recognise a second time and the
  file is the one `export_with` writes (checked byte for byte after the header, which has the time in it).
- **The report.** `report_json` and `report_csv` are written by hand (the core keeps its dependencies);
  `write_report` puts it in a file (CSV when the name ends in `.csv`; a temporary name, then renamed; never over
  the model, over another file only with `overwrite`). JSON with fixed keys in a fixed order, `"version": 1`
  (`REPORT_VERSION`), `null` for a number that is not finite, escaped strings; the report of the unit cube is
  pinned in a test.
- **The window** (the four modules, the worker thread, the buffers and the second shader are in
  [the note](design/inspect-design.md#the-window)). Convert writes the file from the analysis when it is there for the
  surfaces in use. About 60 new texts in the 17 languages (the note says 35), and the four font subsets rebuilt.
- **Cost** (release, a sphere of flat quads, 199,134 triangles and 98,125 faces): 1.4 s and 66 MB held by the
  analysis, then 60 bytes a triangle on the graphics card; the table and the extrapolation to a million triangles are
  in [the note](design/inspect-design.md#cost-measured).
- **Not verified.** Nothing of the window was seen on a screen: the OpenGL part is the riskiest (see
  [the note](design/inspect-design.md#risks-and-what-is-not-verified)); the layout was only checked in memory.
- **A fix found on the way.** The `concave` flag of a free-form wall depended on the way its profile is run, so
  the report and the list called both the outline of a plate and its hole holes; `Extrusion::material_outside`
  judges it on the wall now (the face written to the STEP file does not change).
- **Cavities.** The B-rep of a cavity is built from its shell turned round, so `inspect.rs` undoes the turn for the faces
  of a cavity and reports them as the material sees them: a plane's normal points out of the material, into the cavity,
  and a cylinder, cone, torus, sphere or wall that bounds a cavity is `concave`, like a hole. No column was added: the
  report is still version 1. The command line, the window and the Help report say the voids since 2026-11-16 (see
  [Solids with voids](#solids-with-voids)); the face report has no count of them.

## Batch conversion

The design note is [batch-design.md](design/batch-design.md). One engine, `solidify-core::batch` (std only, no new
dependency), serves both interfaces:

| Step | Function | What it decides |
|---|---|---|
| Find the files | `collect` (`expand_glob`, `is_pattern`) | files, folders, patterns; formats (`Selection`); recursion; hidden names skipped; each file once; what is no model is a `Problem` |
| Name the results | `output_paths`, `report_paths` | next to the input or in `--out-dir`; two inputs of one name keep their format in the name (`part-stl.step`), then `-2`; compared without regard to case |
| Convert one file | `convert_file`, `convert_job` | load, repair, pick the unit (declared, else chosen, else millimetres), export (or `analyse` and `Analysis::export` with a report), time; never lets a failure out |
| Convert all | `run` | `Workers`, a few threads, a memory budget (`estimated_memory`: 8 bytes per byte of an STL, OBJ or PLY, 40 for a zipped 3MF, 13 and 65 with a report, plus 32 MiB), cancelling between files |
| Sum up | `totals`, `to_json`, `to_csv` | counts and a machine-readable summary |

A `FileResult` has a `Status` (`Converted`, `Exists`, `Failed(Error)`, `Cancelled`), the unit and where it came from (`UnitSource`), the notices, the numbers of the `ExportReport` (and `loose_faces`) and the time; `Error` and the results are `Clone` (the note, 1). The command line is `solidify-cli/src/batch.rs`. The window (`queue.rs`, no drawing, tested with real files; `queue_view.rs`, the card) gathers the
models, hands the
rows to `batch::run` on a thread, polls what the workers send, and lets the files under way finish when
cancelled. `dialogs.rs` takes several files and a folder (`Outcome::Paths`, `Kind::Destination`).

**Checked** on Linux: `batch/tests.rs` (37 tests on files written in code, all four input formats, then 6 more for the
reports), the end-to-end tests of `tests/cli.rs` (15 for the batch, more for the reports), and `scripts/make_batch.py`: about twenty models in four formats (units declared by some
3MF files, a damaged model repaired, a model with two objects refused, a file that is no mesh, a result that
exists, a squircle, a tab and a dee, and three text files with few digits): every converted model is a valid solid
of its size in its unit, the same as converting it alone, and each report is the one `convert --report` gives.
**Not verified:** the window on a screen and the rest of the hand test ([the note](design/batch-design.md#7-what-was-built-and-hand-test), [roadmap](roadmap.md)): the real file dialogs for several files and a folder, several files from Explorer, Finder and a Linux file manager, patterns typed in `cmd.exe` and PowerShell, the memory budget on a small machine.

## Repair

`repair.rs` repairs a mesh that cannot be exported as a solid, without guessing the shape of the
part (how it works, step by step, is in [How a mesh is repaired](how-it-works.md#how-a-mesh-is-repaired)).
Decisions:

- **Nothing is added but triangles** (step 7 of how it works): the result cannot be thinner than the mesh, and a
  repaired hole is still a guess at the surface, so every repair is reported.
- **A valid solid is never touched.** `repair(&LoadedModel)` returns `None` when `solid::blockers` finds nothing, and
  when it finds something but the repair changes nothing.
- **The order of the steps** is the list in how it works; the code adds that the cap cut and `remove_duplicates`
  alternate at most three times, and that `fill_holes` used to close a hole of three corners with its own twin (a flat
  shell of no volume, and the model refused): `repair_mesh` takes out the pairs that the fill made
  (`cancel_closed_islands`) and closes the holes again, at most three times. `orient_shells` turns the pieces by the
  rule of the export, from the outside in, with the containers of `nesting::arrange` (the generalised winding number,
  not ray crossings).
- **Caps are cut, never moved** (`cut_caps`). A cap is a triangle whose area is at most `DEGENERATE_RATIO` of the square
  of its longest side; a strip of caps is cut from its end (`CAP_ROUNDS` = 64), and a cap that waits for a triangle
  that a hole lacks is cut after `fill_holes` when it added triangles (the added triangle that is cut counts as two).
  Caps are counted among the triangles with no area that were removed: no new field of `Repairs` and no new text.
  Found with model A (see the changelog).
- **The tolerance is relative:** the larger of `1e-5` of the diagonal of the bounding box (`WELD_RATIO`) and `1e-6` of
  the largest coordinate (`WELD_COORDINATE_RATIO`, because `f32` coordinates far from the origin are coarser). A hole
  has at most 256 corners (`MAX_HOLE`) and needles are merged in at most eight rounds.
- **It is deterministic and idempotent.** The hash tables of the standard library start from a random seed, so a test
  repairs a sphere damaged in every way 31 times and requires the same mesh each time;
  `repairing_what_was_repaired_changes_nothing_more` damages a cube, a sphere and a prism in 1,700 random ways and
  repairs the result again (36,000 more rounds with three other seeds were run once).
- **Limits found by the review** (not fixed, tried): "What it does not repair" and "Limits that remain" in
  [How a mesh is repaired](how-it-works.md#how-a-mesh-is-repaired).
- **API.** `repair_mesh(&Mesh) -> (Mesh, Repairs)` for a mesh, `repair(&LoadedModel) -> Option<Repaired>`
  for a model: the model it returns is built field by field, carries `declared_unit` over, keeps the
  warnings of the reader first and adds the notices of the repair (five `Warning` variants:
  `WeldedVertices`, `RemovedDegenerateTriangles`, `RemovedDuplicateTriangles`, `FlippedTriangles`,
  `FilledHoles { holes, triangles }`). What it cannot fix stays in the blockers of `solid.rs`, and
  `Blocker::BoundaryEdges` no longer says that repair is not available.
- **Command line:** `convert` repairs and prints `warning: repair: ...`. **Window:** the reading thread repairs the
  model (`App::read_model`), so the preview and the report show the repaired mesh and the notices are among its
  warnings, worded in the 17 languages (the Chinese and Japanese subsets were rebuilt for the new words).
- **Tests.** A cube and a sphere with missing triangles and faces, flipped, repeated and cancelling
  triangles, a crack, a needle, loose pieces and a cavity; `testutil::damaged_cubes` (the five kinds of
  damage) read as 3MF and OBJ (and PLY, in text and in binary), repaired and converted to the six faces of a cube; the
  command line end to end. The checks in OpenCASCADE and what is not done (Fusion, the maintainer's own damaged files)
  are in how it works.

## Solids with voids

The design note is [voids-design.md](design/voids-design.md) (2026-11-16, `cavity-dev`): the rule, the measurements, the checks, the real files and
the Fusion results; how the rule reads is in [How hollow parts are written](how-it-works.md#how-hollow-parts-are-written). What was built,
on `sw-dev`:

- **`nesting.rs` sorts the shells.** `classify` (called by `solid::prepare` when some shells face inwards and some outwards) gives each
  shell a `Role` (`Solid`, or `Void { of }`, the outer shell of the solid it hollows) or a `Refusal` (`Flipped`: an inward shell that is no
  cavity; `Together(reason)`: a cavity that touches, crosses or overlaps another shell of its solid). `arrange` gives the containers that
  `repair::orient_shells` uses too, so the repair and the export cannot disagree.
- **`solid.rs`.** `Solid` keeps `roles`; `Solid::solids()` and `Solid::voids()` (`shells() == solids() + voids()`) and
  `StepStats::{solids, voids}` (the first counts solids only). `Blocker::InwardShells { inward, total }` means "inward and no cavity of any
  solid", and the new refusals are `Blocker::Topology(reason)`; no variant was added to `Warning` or `Issue`. `ExportReport` has `voids` next
  to `solids` (since `c8dfb99`, filled from `StepStats.voids` in `convert::report_of`): a solid with cavities is one solid and its cavities
  are counted apart. The command line writes `Wrote x.step: 1 solid(s) and 1 void(s), 12 faces ...` and `info` adds `Solids        : 1 and
  1 void(s)` before `STEP export: possible.`, **both only when there is a cavity** (the summary and the face report v1 are unchanged); the
  card of the result says "Solids: 4. Voids: 1." (`Msg::SolidsVoids`), a row of the queue "Done. Faces: 6. Voids: 2. Deviation: up to 0 mm."
  (`Msg::QueueDoneVoids`), the report of the Help menu says ", voids N" after the solids, and the text of `BlockTopology` is reworded ("The
  model cannot be built as a solid: {0}") because the refusals of the cavities are no internal failure; the new texts are machine-made in the
  17 languages, no new glyph, the font subsets untouched.
- **`brep.rs`.** `Solid::brep` copies the mesh with the triangles of every cavity swapped, so that the recognition, `concave`, `same_sense`,
  `Extrusion::material_outside` and the deviation see a shell like any other; `Brep::roles` says which shells are voids.
- **The STEP file** (`step/shells.rs`). A solid with voids is `BREP_WITH_VOIDS(name, #outer, (#o1, ...))`; each void is
  `ORIENTED_CLOSED_SHELL('', *, #closed_shell, .F.)`, the closed shell written like the shell of an ordinary solid (normals pointing away from
  the space it encloses) and the flag turning it round (ISO 10303-42 `brep_with_voids` WR1, checked against OpenCASCADE's own writer). A solid
  without voids is the same two entities as ever; a solid in a cavity is one more `MANIFOLD_SOLID_BREP` in the same
  `ADVANCED_BREP_SHAPE_REPRESENTATION`. If the orientation is ever wrong, the one place is `write_solids` of the writer (the flag, and which
  way the cavity shell faces) and two lines of the test reader.
- **Not done:** a faster test than one winding number per cavity (a ray cast on a grid) if a file with hundreds of cavities turns up; the
  window's card and queue row were never seen on a screen. A hollow block opens in Fusion as one body with the cavity; the model C stays a
  surface body (the slit is a void 0.0105 mm thick at its thick end and a knife edge at the other, against the 1.2e-3 mm that the file declares
  as its uncertainty): an open question, not blocking.

## STEP export

**Structure.** AP214, the structure CAD systems write for a part and OpenCASCADE
reads and writes daily. The writer is one sink, children first (`step/sink.rs`, since 2026-11-16; before it the numbers
came from counts, a prefix sum for the faces): a `Sink` hands the entity numbers out as it writes them (dense, from 1)
and every entity is written after what it refers to, so a reference points back. The file is still streamed in one pass ([The size of the STEP file](#the-size-of-the-step-file)).
The order of the file is: the header, the product part (`#1` to `#20`, `#23` for the inch and the foot; the
representation `#10`, which names the solids, keeps its number and is written last), the vertices (point, vertex), the
edges (curve, `EDGE_CURVE`), the faces (oriented edges, loop, bound, surface, face) and the shells and solids:

| Group | Entities | Per |
|---|---|---|
| Fixed block | product, shape representation, units, uncertainty (`#1`-`#20`, `#23` with inches) | file |
| Points | `CARTESIAN_POINT` | vertex |
| Vertices | `VERTEX_POINT` | vertex |
| Edges | `EDGE_CURVE` and `POLYLINE` through the two end points (a `LINE`, `VECTOR` (magnitude 1) and `DIRECTION` with `--no-compact`); or `CIRCLE`, `AXIS2_PLACEMENT_3D`, `CARTESIAN_POINT` and two `DIRECTION`s | edge shared by two faces (straight, or an arc or circle) |
| Faces | `ADVANCED_FACE`; for each loop a `FACE_OUTER_BOUND` (first) or `FACE_BOUND` (a hole), an `EDGE_LOOP` and an `ORIENTED_EDGE` for every edge; `PLANE`, `AXIS2_PLACEMENT_3D`, `DIRECTION` (and one more `DIRECTION` for the reference of a merged face); or `CYLINDRICAL_SURFACE`, `CONICAL_SURFACE`, `TOROIDAL_SURFACE` or `SPHERICAL_SURFACE` with its placement, point and two directions | face |
| Shells | `CLOSED_SHELL`, `MANIFOLD_SOLID_BREP`; for a solid with cavities one `BREP_WITH_VOIDS` and, for each void, a `CLOSED_SHELL` and an `ORIENTED_CLOSED_SHELL` (see [Solids with voids](#solids-with-voids)) | separate piece |

Two faces share every `EDGE_CURVE` and run along it in opposite directions, so the
faces close into a shell and the result is a real solid. Every face normal points
out of the solid; the outer loop turns with the normal (right-hand rule) and each
hole against it. A triangle's reference direction is the direction of its first
edge; a merged face has a direction of its own, exactly in the plane. Long
entities and the shell's list of faces are broken over several lines for readers
with fixed-size line buffers.

A cylindrical face is written the way CAD systems write one. Its surface is a
`CYLINDRICAL_SURFACE` whose normal points away from the axis; `ADVANCED_FACE`
says whether the face agrees with it (`.T.`) or not (`.F.`, the wall of a hole,
which faces the axis), and the loops turn counter-clockwise seen from the side the
face looks to. A circle runs counter-clockwise about its axis; an edge that is a
whole circle starts and ends at one vertex. A cylinder that goes all round is one
loop: the circle at one end, the seam up the cylinder, the circle at the other end
the other way, the seam down again, so the seam is one `EDGE_CURVE` used twice by
the same face in opposite directions.

The other surfaces of revolution are written the same way. A cone is a
`CONICAL_SURFACE` placed at one of its circles (the narrower one, with the axis
pointing to the side where it widens, so the half angle is positive); a torus a
`TOROIDAL_SURFACE` and a sphere a `SPHERICAL_SURFACE`, both placed at their centre.
The seam of a cone is a line, that of a torus or a sphere an arc of the circle of
its profile, a `CIRCLE` in a plane through the axis. A face that closes at a point
(a dome, a cone to its apex) is one loop with a single circle and no seam. Every
circle round one axis starts at the same place, whichever surface made it, so the
seams of the faces on either side of it meet.

**Exact numbers.**

- A coordinate is written as the **shortest decimal that identifies the stored
  `f32`** (`snap`): `25.4` is stored as `25.399999618530273`, and the file says
  `25.4`. CAD models are designed with round numbers, so this recovers the intent
  instead of exporting the storage error (a cube of 25.4 gets the volume 25.4³ =
  16387.064, where the `f32` values would give 16387.0633).
- Directions, normals and lengths are derived from those exact decimals, so the
  file is consistent with itself, and printed with 12 decimals, trimmed.
- A vertex that is a corner of merged faces is *computed* (the intersection of
  their planes, see M2 below); round planes give round corners, so a cube of 25.4 still has corners at `25.4`.
  **Computed positions are written to a thousandth of the uncertainty the file declares** (since 2026-11-16; the decimals are in [step-size-design.md](design/step-size-design.md)), and **everything that is not a position
  keeps twelve decimals**: the directions of planes, axes and reference directions (they carry the parallel and
  perpendicular relations that `verify_step.py --aligned` measures at 1e-11), radii, angles and the directions of lines.
- **Geometry that repeats is written once** (`Sink::point`, `direction`, `vector`, `axis2` and `Sink::shared`; topology is never shared): [step-size-design.md](design/step-size-design.md).
- **Uncertainty.** The file declares `1.E-07` in its unit, unless the measured
  deviation of a vertex from the planes of its faces is larger: a vertex shared by
  four or more faces cannot lie exactly on all their planes when the coordinates
  carry `f32` noise, so the file then declares four times the largest deviation
  instead of a promise it cannot keep. (That is four times the largest distance of a corner or of an edge from
  the surfaces it bounds, `Brep::deviation`, written into the file, **and, since 2026-11-16, of the end vertices of
  circles and free-form curves from their curves** (`edge_mismatch`; a line is written from vertex to vertex); a face whose edges are chords adds how far a chord is from the
  surfaces it bounds (see [Chords](how-it-works.md#chords-where-a-curved-face-ends-and-no-exact-edge-is-known): the model E
  declares 5.6e-3 mm), and a file with chords keeps seven decimals at least in its positions
  (`CHORD_POSITION_UNCERTAINTY`), because at six three thin triangles of the model E are no valid faces for OpenCASCADE; the
  deviation of M4.1 below is **another
  number**: the move of every corner node and the distance of every other vertex from the surfaces of its faces,
  which is only reported. A circle that is an arc of a torus whose minor radius is larger than its major one is
  measured along that arc only: all round it the far half, past the axis, made the file declare 16 mm for a plate
  of 60 mm and an invalid solid in OpenCASCADE.)
- STEP is strict: reals always carry a decimal point (`25.`), the exponent is a
  capital `E` (`1.E-7`), text escapes quotes, backslashes and non-ASCII characters.

**What is exported** (`solid.rs`). A STEP solid must be a closed, consistently
oriented surface with outward normals.

| Situation | What happens |
|---|---|
| Closed, consistent, outward | Exported |
| Several separate closed pieces, all outward | Exported as several solids (they may touch or overlap, as they always could: no boolean operation) |
| Every normal points inwards | Turned around, with a note |
| A closed piece that faces inwards inside a solid (a cavity) | A void of that solid, one `BREP_WITH_VOIDS` (see [Solids with voids](#solids-with-voids)) |
| A piece that faces outwards inside a cavity | One more solid, lying in the cavity |
| Triangles that repeat a corner | Left out (they have no edges), with the vertices only they used, with a note |
| Holes, non-manifold edges, flipped triangles | Holes and flipped triangles are repaired first when they can be (see [Repair](#repair)); what is left is refused with the reasons and nothing is written |
| Degenerate triangles with (almost) no area | Refused: no plane can be defined |
| A cavity that touches, crosses or overlaps another shell of its solid | Refused, with the reason (it needs a boolean operation) |
| A piece that faces inwards and lies in no solid, or in another cavity (a flipped part) | Turned by the repair; refused with `--no-repair` ("N of M shells face inwards but are not a cavity of any solid") |
| Flat shells that enclose nothing | Refused |

The repairs (closing holes, reorienting flipped triangles, removing slivers) were left out of
the first versions of the export, being a job of their own on real meshes; they are done by
`repair.rs` before this check (see [Repair](#repair)), and the export itself only turns around a
model that faces inwards and refuses the rest.

**Writing.** The file is written to a temporary name next to the destination and
renamed when complete, so a failure never leaves a half-written file; an existing
output is replaced only on request; the input file is never overwritten. The temporary name
is `.<the first 24 characters of the name>.<process>-<number>.solidify-tmp` (`write_atomically`), so writers of one
name never share a file; the first write of a process into a folder removes the files of exactly that form, regular
files more than 24 hours old, that a killed run left (`remove_stale_temporaries`, once per folder per process); the
temporary files of the writes in flight are noted in a registry, and
`solidify_core::remove_unfinished_temporary_files() -> usize` (public) removes them, which is what the window does
when it is closed. `check_file_name` refuses before any work a name of more than 255 bytes (255 UTF-16 units on
Windows) with the sentence of the command line.
Measured on one thread, with the writer as it was before the sink: 200,000 triangles written one face each in 0.85 s
using 28 MB of memory, producing 147 MB (about 740 bytes per triangle); see
[Measured](#measured) for the merged output of M2, and [The size of the STEP file](#the-size-of-the-step-file) for
what the sink costs (the model A: +16% time and +35% memory).

**Verification** at three independent levels:

1. `step/testkit.rs` reads the file back in the tests, without using the writer:
   every reference resolves, every edge is used by exactly two faces in opposite
   directions, every loop is closed and lies on its surface (a plane with the
   normal following the loop; a cylinder, cone, torus or sphere with its corners,
   circles, seams and straight edges on it), every face belongs to one shell, and
   the volume rebuilt from the file equals the mesh's. For a surface of revolution
   that volume is computed from the surface itself by integrating along its
   profile (Green's theorem over the circles that bound the face), the sense of the
   face is checked against the way its loops run, and the seam of a torus or a
   sphere must go as far round the profile as the face does: the wrong arc, which
   OpenCASCADE showed as a face of 270 degrees, fails a test.
2. `scripts/verify_step.py` reads the file with **OpenCASCADE** (the kernel behind
   FreeCAD and many CAD tools) and compares it with the STL: valid solid, only
   planes, cylinders, cones, tori and spheres (their numbers when it is told, and
   the size of each listed), same bounding box, volume and area, in every unit, and
   the number of faces, of solids and of cavities when it is told (`--faces`, `--solids`, `--voids`). Since 2026-11-16 it
   judges a result of 190,000 faces (the model A: 204 s and 3.4 GB; before it did not finish: its one quadratic
   loop, over the pairs of directions, is exact up to about 31,000 distinct directions and says "skipped" above it). With curved surfaces the match is looser: a
   true surface is rounder than the facets whose corners lie on it, by the sagitta of
   a facet (1.25e-3 of the radius for 0.1 radian). All the sample models passed (box,
   inch cube, L-bracket, hexagonal prism, 48-segment cylinder, sphere, two separate
   boxes), a 199,080-face sphere, and the CAD-like parts of `scripts/make_parts.py`
   (see M2 and M3.1).
3. A strict Part 21 parser (`steputils`) accepts the files: OpenCASCADE is lenient,
   so this checks the syntax independently.
4. For the work on the size of the file, `step/legacy.rs` keeps the writer of `sw-dev` 5672f20 (before the sink; with cavities) for the tests only, and `step/same.rs` decides whether two files are the same solid (both in [step-size-design.md](design/step-size-design.md)).

The maintainer opened the files of M1 and M2 in Autodesk Fusion with models of
their own: they import correctly. The files with curved surfaces (M3.1 and M3.2)
have not been opened in Fusion yet.

## The size of the STEP file

The maintainer's order for the output was "make the `.step` file as light as possible without losing information". Four design notes of
2026-11-16 are the sources (their numbers are theirs, from the commits they name):

- [step-size-design.md](design/step-size-design.md): where the bytes of a file go, and what the writer does about it (merged);
- [step-lite-design.md](design/step-lite-design.md): other encodings and containers, a zip, AP242 tessellated and faceted forms
  (**studied, not built**);
- [nurbs-design.md](design/nurbs-design.md): B-spline patches for the free-form regions (**the library behind the opt-in `convert --nurbs`**);
- [rounds-design.md](design/rounds-design.md): curved faces that end along chains of chords (merged, on by default) and the finder of surfaces
  from loose triangles `fit.rs` (**on by default since 2026-11-18**: section 8).

**Where the bytes go** (`scripts/step_stats.py` reads any STEP file). A face costs about 800 bytes and 16 to 21 entities, whatever is
done to the digits, because an entity is what a face is made of (a face, a bound, a loop, an oriented edge per edge, a plane, a
placement and a normal; per edge a curve, a line, a vector and a direction; per vertex a point and a vertex). So **the size of the file is
the number of its faces**: what changes the order of magnitude is fewer faces (the recognition) or another way of writing a free-form
patch, not a compaction of this structure; the percentages are in section 1 of the note.

**What the writer does now** (`step/sink.rs`, [STEP export](#step-export)): dense numbering, children first; geometry that repeats written
once; computed positions to a thousandth of the declared uncertainty; an uncertainty that covers the end vertices of circles and curves.
**On by default since 2026-11-18: `StepOptions::compact`** (`ExportOptions::compact`, `batch::Options::compact`; `solidify convert
--no-compact` turns it off, the window has no setting): `polyline_edges` writes a straight edge as a `POLYLINE` and `omit_plane_reference`
ends the placement of a plane with `$`. They make the files 12% (model G) to 21.5% (the model E) smaller, 20.3% in all (342.5 MB to 273.1 MB),
and OpenCASCADE reads each such edge as a B-spline of degree 1 (`verify_step.py` calls them polylines). The maintainer opened files
written with them in Fusion on 2026-11-17 (`fusion-test/opzionale/3-spigoli`) and decided that they become the default; with
`--no-compact` the seven files of the real models are byte for byte those of `sw-dev` 5305661 but for the time of the header. What was
measured and not done (0.1% to 3% each) is in section 4 of the note.

**Studied and not built** ([the STEP-lite study](design/step-lite-design.md); the default output is not touched by anything in it). The test was
"lighter is worthless if Fusion cannot open the result as an editable solid": a zipped STEP (`.stpZ`, 22.7% of the model A) is **closed**
(Fusion does not open it, 2026-11-17); AP242 tessellated is a mesh that cannot share a shell with B-rep faces; `FACETED_BREP` is not
read by OpenCASCADE; `FACE_SURFACE` with `POLY_LOOP` is heavier than the default wherever the recognition works.

**B-spline patches** ([the NURBS study](design/nurbs-design.md)): `solidify convert --nurbs[=TOL]` (off by default, a single model) writes the
smooth patches that a bicubic B-spline surface follows within TOL as faces on such surfaces, with a B-spline curve where a flat face
cuts a patch; Fusion opens B-spline faces with and without `PCURVE`s (`fusion-test/2-bspline-pcurve-razionale`, 2026-11-17).

What Fusion answered on 2026-11-17 and 2026-11-18 (including the model C, which stays a surface body) is recorded in the
[changelog](changelog.md#2026-11-19---the-maintainers-fusion-answers-of-2026-11-17-and-2026-11-18-recorded-doc-dv); the files still to
open (`fusion-test/5-fit-default`, `fusion-test/6-m2-model-f-bspline`) wait for the maintainer.

## Technology choices

Requirements: portable (no install), light, fast, Windows first, simple GUI now
and nicer later.

| Option | Weight | Verdict |
|---|---|---|
| Python + OpenCASCADE bindings, bundled | hundreds of MB, slow start | Rejected: not light |
| C++ + OpenCASCADE, static | tens of MB, heavy cross-platform build | Rejected for now; may come back for booleans in M3+ |
| Go | small, easy cross-compiling | Fine for a CLI; weaker numeric ecosystem and GUI options |
| .NET (WPF/WinForms) | needs a runtime | Rejected: not "no installation" |
| Web view / Electron / Tauri | small exe + system web view, or 100+ MB | Rejected: heavy at run time |
| Rust + raw Win32 | smallest (<1 MB) | Kept as a fallback for the GUI; Windows only |
| **Rust + egui/eframe** | single exe, no runtime | **Chosen** |

Rust gives a single static executable with no runtime, native speed and safe
parallelism, and the same code builds on Linux and macOS (never run there on a desktop, see below). egui draws the
window itself, so there is no toolkit to install and the look can be restyled
freely. The sizes above are indicative; only the numbers in "Measured" below
were actually taken.

The core has **two small dependencies, both only for 3MF** (a ZIP package of XML parts):
`miniz_oxide` 0.9 for the DEFLATE decompressor (MIT OR Zlib OR Apache-2.0, default features off;
it brings `adler2`) and `quick-xml` 0.41 for the XML reader (MIT, no features; it brings `memchr`).
Both are pure Rust and need no system library or build script. Everything else in the core, the
view crate and the CLI is std only: fast to build, little to audit, and the CLI stays tiny. The OBJ reader and the ZIP
reader are written by hand. The window pulls in 126 crates for Windows, 172 for Linux (the X11
and Wayland ones, opened at run time) and 151 for macOS.

## The window

One flow: drop a model, see it large, read what the check found, press
*Convert*. The window is a top bar and one stage under it, with panels that float
over the stage instead of boxes. Everything about the look (colours of the light
and the dark theme, sizes, type scale, the egui style) is in `theme.rs`; the
controls and icons are drawn by hand with the painter (`widgets.rs`, `icons.rs`),
so there is no icon font and no image to load. Two later additions have sections of their own:
the queue for several models ([Batch conversion](#batch-conversion)) and the maps, the faces list
and the report ([Inspecting the result](#inspecting-the-result)); the window on Linux and macOS is
[further down](#the-window-on-linux-and-macos).

- **Top bar** (`topbar.rs`). The logo and the name, then the menus, and at the
  right the tagline. The menus are described as data in `topbar.rs`
  (`App::menus`) and drawn by `menu.rs`, which is the pattern for every menu, now
  and later: a `Menu` has a title and a list of `Entry` values, each a plain action
  (no arrow; it can be disabled, which greys it, and can have a tooltip), a `Choice`
  (check mark when it is the current one), a `Submenu` (a right-pointing arrow; it
  opens beside the entry as soon as the pointer is on it, by egui's `SubMenu`) or a
  separator, and a menu with no entries is only a title. A label is a
  `Cow<'static, str>`, so it may be a translation or a text made on the spot (a file
  name). The items are drawn by hand in the manner of macOS (rounded accent
  highlight, check mark in a column at the left, arrow at the right, padding inside
  the item); opening, hovering and closing are egui's. The type gets smaller at each
  level: `theme::MENU_TEXT` is 13.5 for the titles of the bar, 12.5 for the entries
  of a drop-down and 10.5 for the entries of a submenu (a deeper level stays at
  10.5). What a choice does is the `match` in `App::top_bar`.

  ```text
  File      Import...                    the file dialog of the drop card
            Open Recent >  <file names>  last 8, newest first; tooltip = whole path;
                           ----------    a missing file is greyed (all are, while a queue runs);
                                         empty: "No recent files"
                           Clear menu
            ----------
            Export as STEP...            as the Convert button, disabled when it is
            Show in folder               the saved STEP, else the loaded model
            ----------
            Close model                  back to the drop card
            Exit
  Settings  Theme >     Dark / Light / PC mode
            Language >  17 names in their own language
            Surfaces >  Recognise and align shapes / Recognise shapes / Merge flat
                        faces / One face per triangle
            Model colour >  Choose a colour... / Reset to default colour
            ----------
            Reset settings...            a card of the window asks (Cancel / Reset settings), then
                                         the defaults (see reset_card.rs, below)
  Help      Report a problem...          the card of the Help menu (see Reporting a problem)
            Send a request or feedback...
  ```

  *Close model* and *Exit* are the one place where state and menu meet: a model
  being read can be closed (the worker's answer is simply dropped), but a conversion
  in progress is writing a file, so `App::is_writing` (a conversion or a queue is writing) greys *Import*, the
  models of *Open Recent*, *Export*, *Close model* and *Exit*, `pick_file` opens no dialog and `accept_many` (a drop, a
  recent model, the files that a system hands over) leaves the model alone: another model would drop the answer of the
  conversion while its file is still written. Closing the window anyway (the close button, Cmd+W, Cmd+Q) goes through
  `App::on_exit` and `stop_work`: a queue is told to start no new file (`Queue::stop`), the files under way and a single
  conversion get at most 3 seconds (`EXIT_WAIT`), then `solidify_core::remove_unfinished_temporary_files` removes the
  temporary files of the writes that did not end. *Open Recent*
  loads like a drop (`App::accept_many`); a model is stored by its whole path (`settings::absolute`); whether the files still exist is asked of
  the disk at most every two seconds (`Existence`), not every frame. *Show in
  folder* (`reveal.rs`) runs `explorer /select,"<path>"` on Windows (the argument is
  passed whole with `raw_arg`, because Explorer does its own quoting, and the path is written with backslashes,
  because Explorer selects nothing for one with forward slashes), `open -R
  <path>` on macOS and `xdg-open <folder>` elsewhere, with only the standard
  library; the commands are built by a pure function that the tests check for the
  three systems, but none has been run on a real machine.
- **Look and settings** (`settings.rs`, `theme.rs`). The look is dark by default;
  *PC mode* is egui's `ThemePreference::System` (it follows the computer, also while
  the program runs) and the native title bar follows the choice through
  `ViewportCommand::SetTheme`. What is remembered goes in a plain-text file in the
  per-user configuration folder, found from environment variables with no dependency
  (`%APPDATA%\Solidify\settings.txt`, `~/Library/Application
  Support/Solidify/settings.txt`, `$XDG_CONFIG_HOME/solidify/settings.txt` or
  `~/.config/solidify/settings.txt`): `theme = dark|light|system`,
  `language = <code>`, `surfaces = aligned|shapes-only|flat|triangles` and up to eight lines
  `recent = <full path>` (the models opened last, newest first). The reader is
  tolerant (unknown keys, bad values and lines without `=` are ignored; paths keep
  their case and spaces; a path with a line break cannot be stored and is left
  out), it is read at start-up and the file is written whenever a setting changes or
  a model is opened. Anything unreadable means the defaults (dark, English, shapes
  recognised and aligned, no recent files) and a file that cannot be written is not written,
  silently. *Reset settings...* asks first (the reset card, below), then deletes the file and puts the defaults in
  effect at once, without writing it again. The module is portable and tested on every
  platform, and the window tests set no settings path, so they never touch the
  settings of whoever runs them. The file holds paths of the user's own files, which
  the README says.
- **The reset card** (`reset_card.rs`; Settings > Reset settings...). The question used to be a native Yes/No message box
  (`rfd::MessageDialog`), which on Windows looked like an old system box and not like the window (the maintainer's remark
  of 2026-11-14) and on Linux needed `zenity`. It is a card of the window now, drawn by hand in the look of the colour
  card and the Help card: modal (`egui::Modal`, centred; the area around it is dimmed and does not answer the pointer,
  the keyboard focus cannot leave it, dropped models and the shortcuts of a Mac are ignored while it is open, and a
  click on the dimmed area does nothing). **Cancel** and **Escape** close it and change nothing; the confirm button
  closes it and puts the defaults in effect at once (`App::apply_defaults`, unchanged). The keyboard starts on Cancel,
  so that a double or held Enter cannot reset anything; Tab and the arrow keys move between the two buttons and the
  focus has a ring (`widgets::focus_ring`, which the secondary buttons of the queue and of the Help card draw now too).
  No new text: the title and the question are the ones the native box had, the confirm button says what the title says,
  and Cancel is the Cancel of the queue (the buttons stack in a window too narrow for them). The native path is gone
  (`Kind::Reset`, `Job::Reset`, `Outcome::Answer` and the notice that asked for `zenity` for this action); the file
  dialogs are unchanged, and the start-up failure box of `session.rs` stays native on Windows (it appears before any
  window exists). 13 tests without a display: frames drawn in memory and given the clicks and keys of a person (Cancel,
  Escape and a click on the dimmed area reset nothing, the confirm button resets, Enter on a card that has just opened
  cancels, the menu and a dropped model are out of reach, the card fits in 17 languages, 2 looks and 3 sizes).
  **Never seen on a screen:** the look of the card (spacing, shadow, ring) and the keys on Windows, Linux and macOS
  are for the maintainer to try by hand.
- **An update notice, and the settings that survive an update (decided by the maintainer on 2026-11-16; nothing of the notice is
  built).** **Decided by the maintainer; nothing of it is built:** Help > "Check for updates" opens the Releases page (level 0: the program makes no network call); later a notice at start-up, on by default with no question at the first run and no download or installation inside the program; "skip this version" and the time of the last check would be remembered in `settings.txt`. The pre-release channel is undecided, and it all starts when the repository becomes public ([roadmap](roadmap.md), *Update notice*).
  **The settings survive an update** because they are in a per-user file and not next to the program (`settings.rs`; the paths are given above). It stores the look (`theme`), the language, the level of recognition (`surfaces`), the colour
  of the model (`model_colour`, only when chosen) and the recent files (`recent`, at most eight), and **not the unit**. A newer
  version only adds keys, and an older one skips the keys it does not know (`Settings::parse` ignores what it does not
  understand). **A rule for the code: never rename a key and never change what an existing key means; only add keys.** Not tried:
  an older version that saves the file again writes only the keys it knows (`Settings::to_text` writes the five it has), so it
  would lose the new ones (read from the code, not run with two builds).
- **Surfaces.** *Settings > Surfaces* picks the `FaceMode` that Convert passes to
  `export_with`: `Aligned` (*Recognise and align shapes*, the default: what `Analytic`
  does, and then the planes and axes that the numbers cannot tell apart are made
  parallel, perpendicular, coaxial and equal in radius, M4), `Analytic` (*Recognise
  shapes*: flat faces with their holes, M2, and cylinders, cones, tori and spheres,
  M3, as they were fitted), `Planar` (*Merge flat faces*: coplanar triangles become
  faces with holes, cylinders stay rings of small flat faces) or `Triangles` (one face
  per triangle, as in M1). The four are the levels of the conversion strategy, each
  doing what the one below does and more; a converter should do the most by itself,
  so the first is the default and the others are for whoever wants less. Changing it
  does not clear the last result card (the units do, because they change the file's
  meaning). The card adds a *Flat faces: N* note, N being
  `ExportReport::planar_faces` (faces made of several triangles), a *Curved faces: N*
  note with `curved_faces()`, each only if above zero, *Solids: N. Voids: M.* when the model has cavities
  (`ExportReport::voids`, `Msg::SolidsVoids`), and always *Deviation: up to X,
  mean Y* with `max_deviation` and `mean_deviation` in the unit of the file
  (`format_distance`: three significant digits). The settings file says
  `surfaces = aligned`, `shapes-only`, `flat` or `triangles`; the values `merge` and
  `shapes`, which the files of earlier versions hold because it was then the default,
  read as `aligned`: whoever has them did not ask for less than the default.
- **Welcome** (`hero.rs`). Until there is a model the stage is one drop card with
  the logo, "Drop a STL file here", "or click to browse" and the STL -> STEP
  selectors. It lifts under the mouse, grows and takes the accent colour while a
  model is dragged over the window, and is also where reading a model and a read
  error are shown.
- **Input.** What is dropped on the window, or picked with the card, with the file
  card of the inspector or with *Import...*, goes through `drop.rs`: a `.stl` file
  is a model; a folder, or any other file, a STEP file included (it is what
  Solidify writes, never what it reads), is refused with a note that disappears
  after a few seconds.
- **Model** (`viewer.rs`, `overlay.rs`). The 3D view fills the stage. The model is
  framed in the part of it that the inspector does not cover: the projection matrix
  is scaled and shifted in clip space (`fit_into`, unit-tested). Over the view
  float the toolbar (Fit and Z up / Y up), the mouse hint (until the first move of
  the camera), the highlight shown while a model is dragged over a loaded window,
  and the note about a refused drop.
- **Inspector** (`inspector.rs`). What scrolls: the file card (a click chooses
  another model), whether the model can be exported and, if not, why (first,
  because it is what one wants to know), the measurements and what the check
  found. What stays in view at the foot: the output settings (the format and the
  units side by side), the Convert button, and above them the result of the last
  conversion. The **?** next to *OUTPUT* opens a popover that explains the format,
  the units (an STL has no unit, the numbers are never scaled, the unit only tells
  the CAD tool how to read them, millimetres by default) and Convert; it opens
  under the mark when there is room and above it when there is not, and closes with
  a click elsewhere or Escape.
- **Convert** opens the native save dialog (`rfd`), with the name of the model and
  the `.step` extension, in the folder of the last file saved or of the model. The
  system asks before replacing a file. If the chosen name has no extension one is
  added (`OutputFormat::ensure_extension`); that file was not confirmed by the
  dialog, so the export refuses to replace it unless it is new: nothing is
  overwritten silently.
- **Threads.** Reading and converting run on worker threads and send their result
  back as typed values (`Result<_, solidify_core::Error>`), so the window never
  freezes on a big model.
- **State is data, not sentences.** What the window keeps (a `Notice`, a `Failure`,
  the blockers, the report of the export) is never a ready-made sentence: the
  sentence is built each time the window is drawn, in the language of the moment.
  See [Languages](#languages).
- **Logo, icons and palette.** The logo is the mark of the brand, `brand/solidify-mark.svg`
  (a verbatim copy of the file the maintainer publishes; `brand/README.md` says where it
  comes from): a black rounded tile, an S of bars and bends in a cyan-to-blue gradient and, behind
  it, the same S as a wash with a mesh of triangles in it: what it was, behind what it is now.
  The window paints it with the painter (`logo.rs`: the numbers and colours of the SVG, no image
  and no SVG library; `icons::logo` is the entry point and `detailed`, from about 64 points,
  adds the mesh); tests read the file and compare numbers, colours and the pixels that come out.
  The colours of the window are the Ocean palette of the brand (`theme.rs`; the reason of every
  value and the contrast of every pair are in [visual-identity.md](visual-identity.md)). Text that is not on an
  accent fill is drawn in the text colour (links are the exception). Every text and mark is
  measured against what it sits on, by the tests of `theme.rs`, of `widgets.rs` and by an audit of
  ten screens and the queue in both looks (WCAG contrast).  Because the mesh turns into noise when small, `scripts/make_icons.py`
  derives three drawings from the mark (the mark itself, `solidify-medium.svg` and
  `solidify-small.svg`) and renders them, with a headless Edge or Chrome or with `rsvg-convert`, into
  `solidify.ico` (9 sizes: the small drawing up to 48 px, the medium one at 64, the full one from 128)
  and `window-64.rgba`; `make_icns.py` makes the macOS icon. `build.rs` embeds the icon and the
  version information in the .exe with `rc.exe` through the `winresource` build dependency (nothing
  of it ends up in the program; without `rc.exe` the build goes on and only the icon is missing); the
  window icon is set at run time.

## Reporting a problem and sending feedback (the Help menu)

Design, privacy rules, the format of the report and the hand test are in [feedback-design.md](design/feedback-design.md) (the design
note of the author, corrected after the cross-review); what a person sees is in
[Usage](usage.md#reporting-a-problem-or-sending-feedback). **Nothing of the window was seen on a screen.**

- **No networking.** No HTTP client, no new dependency, no telemetry, nothing sent on its own. The window writes a report, opens the
  browser on the project's GitHub *new issue* page with `ctx.open_url` (the `links` feature of `egui-winit` and `webbrowser`
  were linked already) and puts text on the clipboard with `ctx.copy_text`; it never reads the clipboard. A failure to open the
  browser is invisible to the program, so the card always shows the plain address too. **The text is in the address, so GitHub
  receives it when the page opens**: the card says so, and *Copy report* is the way to send nothing until the person decides.
- **The modules** (`crates/solidify-gui/src/feedback/`; all but `view.rs` need no display and are tested on every system):

  | Module | What it does |
  |---|---|
  | `destination.rs` | **the one place that knows where a report goes**, and the limits: `ISSUES_URL`, `PRIVATE_EMAIL` (`None` until the maintainer gives an address), `URL_BUDGET` (4,500 bytes), `ATTACHMENT_LIMIT` (25 MB), `MAX_FILE` (128 MB), `MAX_TEXT_CHARS` (6,000); one test pins them |
  | `scrub.rs` | replaces what looks like a file path (Windows, UNC, Linux, macOS, `~`, `file:`, environment variables) by `<path>` in every string that comes from the program, says whether the person's own text holds one, and `redact_quoted` takes out what a reader quotes from a file in an error (`invalid number ...`) |
  | `report.rs` | `render(&ReportInput)`: one pure function that makes the text of the report from plain data (kind, text, types, system, version, technical facts, what is attached), in English, with a block `solidify-report` (`report-format: 1`) first, so that a cut at the end loses the least; the same text is the preview, the clipboard, `report.md` and the body of the address; the golden file is `scripts/fixtures/feedback/problem.md`, read by the Rust tests and by the Python ones |
  | `url.rs` | percent-encoding (RFC 3986: a space is `%20`, never `+`) and the address under the budget, cut between characters (the cost of a character is counted before it is taken); only `title` and `body`, no `labels=` (GitHub answers an address with it from a person without the right with a 404 page) and no `template=` |
  | `sysinfo.rs` | the operating system with the standard library only, on a thread of its own, at most 2 seconds per command, the output read while the command runs (up to 256 KiB): Linux reads `/etc/os-release` and `/proc/sys/kernel/osrelease` and starts nothing; Windows asks `reg query ... /v` for four values (`ProductName`, `CurrentBuildNumber`, `DisplayVersion`, `UBR`, never the whole key) and falls back to `cmd /d /c ver`, both by their full path under `%SystemRoot%\System32` and with `CREATE_NO_WINDOW`; macOS runs `/usr/bin/sw_vers` and `/usr/sbin/sysctl`; the parsers are pure functions of text |
  | `bundle.rs` | which files go in the zip (`report.md`, `model.<ext>`, `result.step`), the name `solidify-report-YYYYMMDD-HHMMSS.zip` (UTC), that it is never written over the model or the result, and the writing, on a worker thread, with `solidify_core::zipwrite` |
  | `mod.rs`, `view.rs` | the state of the card and what it does with the application; the card (a modal `egui::Modal`, a solid surface, a body that scrolls and a foot that does not) |

- **What is worked out at a frame, and what is not.** The card keeps the report, its address, the check of the text for paths and
  for letters the fonts cannot draw, and the sizes of the files, and makes them again only when what they come from changes or
  the person acts; tests count the work. (A first version read two files and rebuilt the report at every frame.)
- **Privacy is by construction.** The report is built from data, not from the text of an error that holds a path; the last gate is
  `scrub`; nothing is attached unless ticked; nothing is stored (no key in `settings.txt`): the text of the person lives in memory
  until the program ends, the ticks and the choice of a file are reset at every opening.
- **The commit in the version line.** `build.rs` of the window sets `SOLIDIFY_GIT` (`cargo:rustc-env`) to the short hash of the
  commit being built, `ab12cd3-dirty` when tracked files differ, or `unknown` when `git` is missing, the folder is not a checkout, or
  it is a folder inside another project's checkout; `feedback::program_version()` makes `0.1.0 (ab12cd3)` of it, or `0.1.0` for
  `unknown`. It reaches the Rust program only: the version information of the `.exe` is made from the package version and
  cannot take a hash. **A tarball unpacked at the root of another repository reports that repository's commit** (nothing tells
  them apart). The command line has no commit: `solidify --version` says `solidify 0.1.0`.
- **New public API of `solidify-core`: `solidify_core::zipwrite`**, the counterpart of the reader of 3MF: `ZipEntry { name, data }`
  (and `ZipEntry::new`), `ZipTime` (`EARLIEST`, `from_unix(seconds)`, `now()`, UTC, two-second steps, 1980 to 2107),
  `write_zip(&[ZipEntry], ZipTime) -> io::Result<Vec<u8>>` and `write_zip_file(path, &[ZipEntry], ZipTime, overwrite) ->
  Result<u64>`. The rules of names, sizes and compression are in [feedback-design.md](design/feedback-design.md). It uses the CRC-32 of the reader (made `pub(crate)`), and adds no dependency.
- **Hooks in existing files**: `app.rs` (a field, one call after the stage, the arms of `dialog_done`, a guard that ignores a drop, a file
  from Finder and the macOS shortcuts while the card is open, one line that reads the OpenGL strings once through
  `viewer::gl_strings`), `topbar.rs` (two entries), `dialogs.rs` (the kinds `Bundle` and `ReportModel`), `queue_view.rs` (a few helpers
  made `pub(crate)`), and the 61 texts at the end of `msg.rs` and of the 17 language files.
- **The receiving side**: `.github/ISSUE_TEMPLATE/` (two templates and `config.yml` with `blank_issues_enabled: true`, because the
  address of the window is a blank issue with a text) and `scripts/collect_feedback.py`, which reads the issues and writes a CSV and a
  Markdown digest (see [Building from source](building.md#collecting-the-reports-feedback)).
- **Not verified**: the card on any screen and the rest of the list in [feedback-design.md](design/feedback-design.md). Measured by a reviewer against a public repository: what GitHub does with an
  address for a visitor who is signed out (the reason for the budget of 4,500 bytes).

## Model colour

`model_colour.rs` is the pure part (no egui, no OpenGL): `Rgb` (sRGB bytes; `#RRGGBB`, `RRGGBB` and `#RGB` are read, `#RRGGBB` in
capitals is written), `Hsv` (exact on bytes: the round trip through hue, saturation and value was run over all 16.7 million
colours once) and `plain_colours`, which returns the colour of the look **bit for bit** when no colour was chosen and `bytes / 255`
when one was, and the orange of the surfaces seen from behind whatever was chosen. The path to the shader is
`App::plain_colours` -> `View::colours` -> `Viewer::show` -> `GlMesh::paint` -> the uniforms `u_front` and `u_back`: **only
`u_front` changes**, and `inspect_gl.rs` (Deviation and Shapes) never reads the choice. `colour_card.rs` draws the picker by hand (a
mesh of 16 x 16 cells for the square, one of seven stops for the bar) because the picker of egui is English only, flips the colour
space of the whole window and has no hex field; the card is a non-modal `Area` above the stage. `settings.rs` writes `model_colour =
#RRGGBB` only when a colour was chosen, so the file of a person who never chose one is byte for byte what it was. Design:
[model-colour-design.md](design/model-colour-design.md). **Never seen on a screen**; the plain shader draws every colour on Mesa
(`scripts/check_shaders.py`).

## Languages

The window speaks English (the default), Italian, French, German, Spanish,
Portuguese (Portugal), Dutch, Polish, Swedish, Czech, Greek, Romanian, Hungarian,
Ukrainian, Russian, Simplified Chinese and Japanese. *Settings > Language*
changes the language at once; the choice is remembered between runs (see
[The window](#the-window)), and the command line stays English.

**Design** (`crates/solidify-gui/src/i18n/`).

- Every text is a variant of `Msg` (100 today); its doc comment is the English text.
  Each language is a module with **one exhaustive `match` over `Msg`**, so a missing
  translation is a compile error, not a blank in a window.
- Texts with values use numbered placeholders (`{0}`, `{1}`), filled in by `fill`,
  so a language may reorder them. They are worded as *label: value* ("Boundary
  edges: 12. The surface has holes...") and never put a number inside a sentence
  that would need a plural: languages disagree wildly on plurals (Polish, Russian
  and Czech have three or four forms, Chinese and Japanese none) and a hand-made
  table cannot cover them.
- The library does not write sentences for the window. It reports `Issue`,
  `Blocker`, `Warning` and `Error` as data (their `Display` is the English text
  the command line prints) and `Lang::issue`, `blocker`, `warning` and `error` word
  them. Together with the state described above, this is why a language change is
  instant, also for the messages already on screen, and why nothing is cached.
- The module has no window code, so its tests run on any platform: every language
  keeps the placeholders of English, no text is empty or padded, a table that
  mostly repeats English is rejected, every description shows its numbers.
- Not translated: the details that come with the data (why an STL file is invalid,
  the message of the OpenGL driver, the text of an operating-system error), the
  library's English for errors the window cannot produce, the standard dialogs of
  Windows (only their title and file type follow the window) and the decimal point.

**Fonts.** Latin, Greek and Cyrillic are drawn with **Open Sans** (SIL OFL 1.1, no
reserved font name; licence `assets/fonts/OFL-OpenSans.txt`), a humanist sans that
looks like Segoe UI and, unlike it, exists as the same files on every platform. It
is embedded as two subsets, Regular and SemiBold (titles, the main button), cut
from the variable font of Google Fonts by `scripts/make_latin_fonts.py` to the
characters of the 17 languages, printable ASCII and Latin-1 (333 characters, 26
KB each, kerning kept, hinting dropped). It was chosen against Noto Sans, Source
Sans 3, Inter and Selawik: Selawik has no Greek or Cyrillic in its release, Source
Sans 3 is small and has a reserved font name (a subset would have to be renamed),
Inter is a different, wide design, and Noto Sans is close to Open Sans but half
as big again as a subset. Open Sans is a little larger than Segoe UI at the same
size, so the type scale in `theme.rs` is half a point smaller than it would be.
egui's Ubuntu Light stays behind it as the fallback for a letter the subset lacks
(a rare one in a file name).

Chinese and Japanese have nothing in those, and a complete CJK font is 10-20 MB,
against the aim of a light program. So the window also embeds Noto Sans SC and
Noto Sans JP (SIL OFL 1.1) cut down to the characters of the Chinese and Japanese
tables and the two language names: 434 and 368 characters in their character maps, 106 KB and 84 KB (they were 345 and 316, 83 KB and 71 KB,
before the Help card added its texts, and 253 and 242, 61 KB and 64 KB, before the queue and the inspection added theirs), fixed
at the Regular weight (`scripts/make_cjk_fonts.py` subsets the variable fonts
first and then instances `wght=400`).

- Both CJK subsets are **always loaded**, because the Language submenu writes every
  language name whichever language is active (at the third menu level, 10.5 points:
  the Greek, Cyrillic and CJK names were checked in pictures). The same Han character is shaped differently
  in Chinese and in Japanese, so the font of the active language comes first: the
  family is Open Sans, Ubuntu Light, the active CJK font, the other one, then the
  emoji fonts, and egui takes, character by character, the first font that has it.
  The fonts are replaced only when that order changes (Japanese against the rest).
  The `semibold` family used for titles is the same stack with Open Sans SemiBold
  in front.
- `scripts/check_fonts.py` rebuilds that stack for each language and looks up every
  character of its texts and of the language names, insists
  that Chinese and Japanese texts come from their own font, and insists that both
  weights of Open Sans have every non-CJK character of every table. Run it after
  `make_latin_fonts.py` and `make_cjk_fonts.py` whenever the texts change.
- Checked, without opening the window: all 17 languages pass the script; the CJK
  subsets agree with the original fonts at the same weight to within the rounding
  of TrueType coordinates; and the files parse with `skrifa` and shape with
  `harfrust`, the libraries of egui 0.35. The text of every screen was drawn in
  memory in all 17 languages (see Testing), including checks that nothing spills
  out or overlaps. How the fonts *look* in the real window has been seen by the
  maintainer only for an earlier build, before Open Sans.
- Limit: a character outside the tables, such as Chinese or Japanese letters in a
  file name, is drawn as an empty box. Loading a system font as a last fallback
  would fix it, at the cost of the program no longer being self-contained.

**Adding a language.** Copy `langs/en.rs` to `langs/<code>.rs` and translate it, add
the module to `langs/mod.rs` and a line to the `languages!` list in `i18n/mod.rs`
(variant, name in its own language, module); the compiler and the tests then
insist on completeness. A language in another script needs a font: extend
`fonts.rs`, `make_cjk_fonts.py` and `check_fonts.py`. Right-to-left languages are
not covered (text layout and mirroring would need testing).

Status: the translations were written without a native review (the 14 texts of the
File and Settings menus included). An earlier build of the new window was tried by
the maintainer on Windows; the latest changes (menus, settings, recent files, help
popover, Open Sans) have only been drawn without a display.

## 3D preview

The loaded model is drawn by the GPU through an `egui_glow` paint callback
inside the egui window.

- **Upload once, move the camera.** Welded vertices (12 bytes each) and `u32`
  indices go to the GPU when a model is loaded; per frame only the view and
  projection matrices change, so millions of triangles stay smooth.
- **Flat shading without normals.** The fragment shader derives the face normal
  from `dFdx`/`dFdy` of the view-space position, so nothing but positions is
  stored. The light is a headlight with a small offset.
- **Back faces are orange.** `gl_FrontFacing` is false for surfaces seen from
  behind. On a closed, correctly oriented mesh they are hidden, so orange means
  holes or flipped triangles: a free visual check that complements the report.
- **Context requirements.** The window asks for a 24-bit depth buffer and 4x
  multisampling. Shaders take their `#version` line from the context (via
  `egui_glow::ShaderVersion`) and need the "new" interface, i.e. OpenGL 3.1 or
  ES 3.0; below that the preview shows a message and the rest keeps working.
- **Camera (`solidify-view`).** Turntable orbit with a selectable up axis (STL
  does not say which axis is up; Fusion exports Y-up by default), zoom clamped in
  model radii, pan where the model follows the cursor, fit/reset, and near/far
  planes that always enclose the model. It uses `f64` and has no GUI dependency.

Why the GPU: a CPU rasteriser would be easier to test on a server but too slow
for multi-million-triangle models, and the window already needs OpenGL anyway.

Status: the camera maths and the framing of the model next to the inspector are
unit-tested. The OpenGL drawing and the mouse handling were tried by the maintainer
on Windows with a preliminary build and with an earlier build of the new design;
the colours of the model on the new light and dark stages have not been seen
there. If the window does not open at all, `multisampling` in
`crates/solidify-gui/src/app.rs` is the first thing to set to `0`.

### Portability on Windows

- `.cargo/config.toml` links the MSVC C runtime statically, so no Visual C++
  Redistributable is needed.
- The window is rendered with OpenGL. A PC with a normal graphics driver is
  fine, but a virtual machine or remote-desktop session **without** GPU
  acceleration may only offer OpenGL 1.1 and fail to open the window. If that
  shows up, options are the `wgpu` backend of eframe (DirectX 12 incl. software
  fallback) or a native Win32 window. The CLI is unaffected.
- **A start-up failure says why, and is tried once more** (since the review of 2026-11-13). The release
  `solidify-gui.exe` has no console (`windows_subsystem = "windows"`), and a window that could not be opened used to end
  without a word. When `glutin` lists no OpenGL configuration (no pixel format with the depth buffer and the
  multisampling asked for: a remote desktop, a virtual machine) `eframe` 0.35 does not return an error: its
  configuration picker does `config_iterator.next().expect("failed to find a matching configuration ...")`
  (`glow_integration.rs`) and panics. `glutin` 0.32.3 returns an empty list on WGL and on EGL and an error on GLX and
  CGL. `session::run` now catches that panic (Linux and Windows; macOS is not wired: its `main` is unchanged, which
  holds if CGL reports no pixel format as the error it is in `glutin`, as read), `retry::classify_panic` takes
  the message for an OpenGL failure, and the rules of `retry.rs` apply to it. On Windows `retry::plan_windows` asks
  for one more start without multisampling (`SOLIDIFY_GL=1`, a new process that the first one waits for and ends like:
  `session::fail_windows`; Windows has no `exec`) and, when that fails too or the cause is not OpenGL, an English
  `rfd` message box (`retry::windows_message`) gives the words of the library and what to try. Windows asks for the
  multisampling that `SOLIDIFY_GL` says, as Linux and macOS do. **Never run on Windows**: the second process, the box and
  the panic of a real driver are tested as data in, data out (`plan_windows`, `classify_panic`, `advice_for`,
  `windows_message`, `session::catch` with an error and with a panic).

## The window on Linux and macOS

The window was Windows-only: `main.rs` split the crate in two and every other system got a stub that
printed "Windows only". It is now built everywhere (what is left for Windows is
`windows_subsystem = "windows"`, so the release build has no console), `eframe` and `rfd` are plain
dependencies on every system, and `build.rs` defines the configuration `xdg` for the Unixes but macOS.
**Nothing of it has ever been run on a desktop**: the server has no display and there is no Mac. What
exists was compiled, linted (`clippy --all-targets -D warnings` on Linux, on both Windows targets and on
both Apple targets, with no linker) and tested without a display: the window is laid out in memory
(`Frame::_new_kittest`) and every rule that is plain data is a unit test. The studies
([Linux](design/linux-port-study.md), [macOS](design/macos-port-study.md)) hold the reasoning, the risks, the lists of
hand tests and a table of what was not verified.

Linux and the BSDs (`session.rs` starts the window, the rest is rules that are tested on every system):

- **`backend.rs`**: `winit` 0.30 has no file drop on its Wayland back end, so the window goes to X11 under Wayland unless there is no X11 or `SOLIDIFY_BACKEND=wayland` says so (the [Linux study](design/linux-port-study.md) has the rules); the libraries of X11, Wayland, OpenGL and D-Bus are opened at run time.
- **`retry.rs`, `session::fail`**: opening the window can fail before anything is shown (no multisampled
  visual, no OpenGL 3.3 core context, no driver, no X11). `winit` cannot create its event loop twice in a
  process, so the program starts itself again with `exec` and gentler settings: no multisampling
  (`SOLIDIFY_GL=1`), native Wayland when the window had gone to XWayland, then Mesa's software renderer
  (`SOLIDIFY_GL=2`, `LIBGL_ALWAYS_SOFTWARE=1`); at most five starts. `session::run` hands back a panic of `eframe`
  as `Startup::Panic`: "no configuration" is an error on GLX (X11) but a panic on EGL (native Wayland), and
  `retry::classify_panic` makes it an OpenGL failure like the error; a panic that is not about OpenGL is raised again
  (the same message and exit status 101 as before). See "Portability on Windows".
- **`dialogs.rs`**: `rfd` blocks until a dialog closes, which on Linux makes a desktop offer to kill the
  window, so dialogs run on a thread of their own and the window polls for the answer (a light veil,
  drops ignored meanwhile). `rfd` cannot tell "cancelled" from "there is no dialog", so a logger notices the
  failure of `zenity` and the window says so in a note (`NoticeNoOpenDialog`, `NoticeNoSaveDialog` and
  `NoticeNoFolderDialog`, in the 17 languages; the question of *Reset settings...* is a card of the window now and needs
  no dialog); Convert then saves next to the model, never over a file.
- **`desktop_theme.rs`**: PC mode asks the desktop (the freedesktop `color-scheme` setting) every three
  seconds through `dbus-send`, `gdbus` or `gsettings`, because the program has no D-Bus library and `winit`
  gives no system theme on X11. **`reveal.rs`**: `commands_for` is a list of commands in the order to try
  (`dbus-send` to `FileManager1.ShowItems`, then `xdg-open <folder>`); they run on a thread of their own.
- The id `solidify`, the desktop entry (`assets/linux/solidify.desktop`), the icons, the Adwaita frame
  GNOME's Wayland needs, and `scripts/package-linux.sh` (glibc and library checks, a tarball, `install.sh`).
  `winit` and `log` are direct dependencies here, and the build brings nine small crates more (the Adwaita
  frame and its font renderer).

macOS (`macos.rs`, shared `session.rs` and `retry.rs`):

- **Documents.** Finder, "Open With", the Dock and `open -a` hand a file over as an Apple event, which
  `winit` 0.30 ignores. `macos::cocoa` defines a small Objective-C class (`objc2`) that
  `NSAppleEventManager` calls, reads the file list into an inbox, and the window takes the inbox at every
  frame like dropped files. It is installed before the window (`macos::start`, the install that counts for a
  document that starts the program: the document is sent before `applicationDidFinishLaunching:`, where the
  window is made) and again when the window exists (the one that counts for a document that comes later);
  `SOLIDIFY_NO_OPEN_EVENTS=1` keeps it out. **This is the least certain part**: written from the AppKit
  documentation and the sources of `objc2` and `winit`, never run; whether AppKit puts its own handler back
  after ours at launch is not known ([macOS study](design/macos-port-study.md#34-files-into-the-program-drop-finder-the-dock-open)).
- The Dock icon is not replaced by the 64-pixel one eframe sets (inside an `.app` the window is given no
  icon: `inside_app_bundle` is a path check); Cmd+O, Cmd+W and Cmd+M are `App::mac_shortcuts`; the entry
  "Show in folder" is "Reveal in Finder" (`reveal::menu_label`, a text in each language); a Mac with no
  multisampled pixel format starts the program again without it (`retry::plan_mac`).
- **The bundle**: `Info.plist.in` (identifier `org.solidify.solidify`, macOS 11 as the minimum because `rfd`
  uses the UniformTypeIdentifiers framework, a document type for each input format), `solidify.icns` (`scripts/make_icns.py`), `scripts/make_macos_bundle.py` and `scripts/package-macos.sh`; the signature is ad hoc and the package is not notarised, because the project has no Apple Developer account ([macOS study](design/macos-port-study.md)). `objc2`, `objc2-app-kit` and `objc2-foundation` become
  direct dependencies of the macOS build; they were in the tree already.

Not run, in short: the window on any desktop or Mac, `package-linux.sh` and `package-macos.sh` to the end with the real tools (the macOS one was run with stand-ins), and every translation of the new notes (machine-made, never read by a native speaker); the studies hold the table.

## Measured

On the development server (Linux, single thread), binary STL of a sphere with
1,998,000 triangles (95 MB):

| What | Result |
|---|---|
| `solidify info` (read + weld + validate) | ~0.7 s, 169 MB peak memory |
| `solidify` release executable (Linux, stripped) | 0.40 MB |
| Geometry check | area 12.566314 (4π = 12.566371), volume 4.188752 (4π/3 = 4.188790): the small gap is the tessellation |

On a Windows 11 PC (release build, MSVC, single thread), conversion to STEP of
models with about 2 million triangles, peak memory read from the process:

| Model | Merged (M2) | One face per triangle (`--triangles`) |
|---|---|---|
| Slab, 700 x 700 cells: one flat face on top and one underneath | 2.3 s, 275 MB, 6 faces, 5.7 KB | 12.1 s, 458 MB, 1,965,600 faces, 1.3 GB |
| UV sphere, 1000 x 1000: only pairs of triangles are flat | 11.8 s, 534 MB, 949,594 faces, 1.0 GB | 14.7 s, 466 MB, 1,998,000 faces, 1.5 GB |

With the search for cylinders (M3.1), same PC, a UV sphere of 700 x 1400 (1,957,200
triangles, no cylinder in it): 24 s with `--planar`, 49 s by default, 910,149 faces,
985 MB; the memory was not measured. The search used to cost a strip of facets for
each link of each region, which on a sphere of 160,000 triangles was 33 s; a strip
that was grown and rejected is now marked, and the same sphere takes 3 s.

With the bands as well (M3.2, M3.3), a sphere of 1,957,200 triangles takes 27 s by
default and 12 s with `--planar`. A fine sphere has strips beside its poles that look
like cylinders to within the tolerance; each of them is a candidate cylinder with a ring
to march from, and a march over the whole sphere that was quadratic (a point of the
profile looked for among all the others, a fit at every unit) took more than six minutes.
Now the march is linear (points are found in a grid of cells, the profile is checked
against the curve and fitted again only when the points have doubled) and a march that
failed marks what it has been over, so that the sphere is walked over once.

With the alignment (M4), the same sphere takes 26 s with `--shapes`, 14 s with `--planar`
and 28 s by default: its 910 thousand flat faces are unrelated, and what the alignment
does with them is a hash lookup each and a check of their corners. The slab takes 3 s in
every mode. (The directions are found through a hash of their cell and the lines through
a hash of where they cross a plane, because a search through all of them would be
quadratic.)

The seven real models of `samples/real-world/` (2026-11-16, release build, one thread, on the shared server): the table is
in [samples/real-world/README.md](../samples/real-world/README.md), the place for those numbers (faces by kind, the share
of the triangles that are in a real face, the size of the STEP file, time and memory). For example the recognition of
the model A (225,154 triangles) takes 2.6 s and 100 MB, that of the model B (155,622, with its cavity) 2.9 s and 81 MB and
that of the model E (92,898) 0.9 s and 44 MB; the files are 147, 115 and 57 MB because a face costs about 800 bytes and
most faces are single triangles.

Sizes of the Windows executables (release): `solidify.exe` 0.62 MB,
`solidify-gui.exe` about 7.3 MB.

## Conversion strategy (towards a native-like STEP)

| Level | Result | Milestone |
|---|---|---|
| Faceted | each triangle is a planar face of a closed solid; opens in any CAD but has thousands of faces | M1 (done) |
| Planar faces | coplanar triangles merged into real faces with holes | M2 (done) |
| Analytic surfaces | cylinders, cones, tori, spheres recognised; edges from surface intersections | M3.1 cylinders, M3.2 cones, tori and spheres round circles, M3.3 the rest (done) |
| Regularised | parallel/perpendicular/coaxial/equal-radius snapping, deviation report | M4 (done) |
| Free-form | walls swept by a B-spline (M5.1), the miter of a cone and a plane (M5.2) and the curves of a cylinder that is cut (M5 step 1), all done; NURBS patches for organic regions (the opt-in `--nurbs` writes them, with B-spline edges where a flat face cuts a patch; the layout of big components is what is left) and the other crossings (M5) | M5 |

**Why exact dimensions are realistic.** In a mesh exported from a CAD system the
vertices lie **on** the true surface and the triangles are chords between them. A
plane or cylinder fitted through the vertices therefore recovers the true position
and radius to the precision of the stored numbers (about 7 digits), not to the
tolerance of the tessellation. Meshes from scans or decimation have no exact
surface to recover; features smaller than the triangles cannot be seen.

The writer is built for what follows: faces already have the general shape (a
plane or surface, a loop of oriented edges shared by two faces), so M2 and M3
add geometry, not a new file structure. If hand-written B-rep construction proves
too fragile for M3, OpenCASCADE can be reconsidered for that part only.

How each level works, stage by stage (M2 to M5: what each stage put in the code, what turned out differently from the first design,
what was checked), is in [How it works](how-it-works.md#design-notes-stage-by-stage-m2-to-m5); the history of each stage is in the
[changelog](changelog.md); what is not recognised yet and the milestones that are left are in the
[roadmap](roadmap.md#not-recognised-yet-and-what-can-go-wrong). The recognition is searched in a fixed order (the free-form walls that
start from the outline of a flat face, the cylinders, the other walls, the cones, tori and spheres, the cylinder cut by a hole):
[the order of the search](how-it-works.md#slivers-short-corners-and-the-order-of-the-search). The NURBS patches have their own page,
[nurbs-design.md](design/nurbs-design.md); the size of the file is [above](#the-size-of-the-step-file).

## Development setup on Windows

Dependencies come in three layers:

1. **Rust libraries**: `Cargo.toml` and `Cargo.lock`; Cargo downloads them on the
   first build.
2. **The Rust version**: `rust-toolchain.toml` pins 1.92.0 with `clippy` and
   `rustfmt`, so every machine builds with the same compiler.
3. **System tools Cargo cannot install**: Git, rustup and the Visual Studio Build
   Tools (the MSVC linker).

`scripts/setup-windows.ps1` covers the third layer and installs the toolchain of
the second. Design choices:

- **A script, not an executable.** It can be read before running, does not trigger
  Windows warnings about unsigned programs, and avoids having to compile an
  installer with a toolchain that is not installed yet.
- **A `.cmd` wrapper**, because the default PowerShell policy of Windows clients
  does not allow running scripts; the wrapper bypasses it for that one process.
- **No separate dependency manifest.** Three tools do not justify one; layers 1
  and 2 already have their own files.
- **Detection decides, not exit codes.** Git and rustup are looked up on `PATH`,
  the C++ workload through `vswhere` (installed with every Visual Studio
  installer), the toolchain through `rustup`. After installing, everything is
  checked again, because `winget` also returns non-zero for "already installed".
- **`-Check`** only reports; running without it installs what is missing through
  `winget` (`Git.Git`, `Rustlang.Rustup`, `Microsoft.VisualStudio.BuildTools` with
  the `VCTools` workload) and ends with `cargo test` plus a debug build of the GUI.

Limits: it needs `winget` (otherwise it prints download links), it is written for
64-bit Intel/AMD Windows, and it has never been run, because the development
server has no Windows or PowerShell. The exact `winget` override string for the
Build Tools comes from public sources and still has to be confirmed on a real
machine.

## Testing

`cargo test --workspace` runs the tests: **895 passed and 8 ignored** on Linux, with no display, when `sw-dev` was at
`6330180` (core 480 and one integration test, CLI 26 and 74, window 299, view 15, each as the integration gate of 2026-11-13 counted
them; the same gate counted 687 at `7fcadf8`, 691 at `28693ec` and 744 at `57a97f4`). **At `ac7335a` the gate of 2026-11-16 read
1,075 passed and 15 ignored** (from its `cargo test --workspace` output, which this documentation round did not run: command line
26 and 75, core 642 with 9 ignored and the two integration tests `real_world.rs` and `unfinished.rs` with one each, window 315 with 6
ignored, view 15); the five tests that `2cecf7d` added to the independent reader came after it, and the 4 ignored tests of the real
models pass when they are asked for (`cargo test -p solidify-core --release -- --ignored real_`: the model C and the model B as
`BREP_WITH_VOIDS`, the real Bambu file where the slicer puts it, and the survey of the free-form regions). The scripts have 192 tests
(`python3 -m unittest discover -s scripts`, run for this page on Python 3.6.8: 192 tests, 9 of them skipped where OpenCASCADE is
not installed or where there is no program to run; 67 of the status script, 37 of the collector of the Help menu's reports, 11 of
the macOS packaging, `test_package_macos.py` and `test_make_macos_bundle.py`, which run the packaging script with stand-ins for the
tools of a Mac, 41 of `verify_step.py`, all of which run in the OpenCASCADE environment on Python 3.12, 17 of
`test_make_3mf_slicers.py`, 15 of `step_stats.py` and 4 of `real_world_report.py`), `scripts/test_linux_scripts.sh`
has 16 checks and `scripts/check_shaders.py` 80 (Mesa, no display):

- New on 2026-11-16 (later in the day): **the 3MF audit** (19 tests in `threemf/slicer_tests.rs`, `slicer.rs` and `model.rs`, an
  ignored one on the real Bambu file, and 17 of the script that writes the 14 packages; eight mutants of the new logic each
  caught), **the position of text files** (16 tests in `position.rs`, `threemf/slicer_tests.rs` and `ply/tests.rs`, and the guard of
  `Brep::translate` in `position/guard.rs`, see [Where a part sits](#where-a-part-sits)), **the walls** (`testutil` generators for the
  counterbore beside a countersink and the tip of an oval; `tests/real_world.rs` keeps model G at 100 faces or less) and **the chords**
  (a torus that ends against flat faces, the file read back, a profile circle a hair off the axis; the independent reader reads a
  circle cut into arcs by the faces beside it and a reference direction that is perpendicular to a millionth of a radian, as a
  receiver does: two ignored tests of the real models failed on `sw-dev` without that and nobody had run them).
- New on 2026-11-16: **voids** (the six hollow parts of `make_parts.py` through OpenCASCADE; the eight ways to face a hollow
  part with a ball in its cavity, `repair::tests`; the cavities that touch, cross or overlap are refused with their reason; the
  negative tests of the independent reader; the real model C and model B as ignored tests), **tolerance and position** (`planar`:
  a strip of a slab at 110 mm and the 96 facets of a pin with a sliver of its dome beside every other one stay two triangles
  at 0, 100 and 200 mm; `solid`: that pin, turned about a skew axis and moved, is three faces; `precision`: the spacing of the
  `f32` numbers, the noise bound, the boundary limit, the lattice; each fails with the old code), **the STEP writer** (the
  comparer `step/same.rs` writes 36 parts, three of them hollow, in three modes with the writer of `sw-dev` 5672f20 and the
  new one and requires the same solid; two ignored tests do it for the real models), **the reset card** (13 tests of
  `reset_card.rs`, drawn in memory) and **the NURBS library** (37 tests, one ignored). Eleven mutants of the reset card
  were each caught by at least one test (the commit's own check).
- New with the inspection, the batch, the digits and M5 step 2: the analysis (23 tests: counts and deviation
  equal the `ExportReport` of `export_with` for eleven parts in all four modes, every triangle has an owner and
  the numbers of its face fit its corners, patches are the connected groups found by an independent union-find, the
  report is parsed back by a strict JSON reader of the tests and its keys and order are checked, a tilted cube with 5
  and with 9 digits analyses to 6 faces); the digits (`precision.rs`: six significant digits, four decimals, nine
  digits, too few numbers, zeros and words that are no numbers); the batch (37 engine tests, the end-to-end tests of
  the executable through real files, the rows of the queue in 17 languages, the card in every language, state, look
  and size, also a thousand rows, whole batches through the button); the view maps (ramp, palette, levels, ranges of
  every face, the worker and its invalidation, the selector, legend and list fitting in every language at both
  sizes) and the free-form walls from outlines (`staggered_*` meshes: the volume of the file against the exact one, the
  deviation of the edges, the planes staying planes, a dodecagon that is no wall).
- Core: the repair (a cube and a sphere damaged every way, run 31 times for the same mesh), the
  readers (3MF: 50 tests, every package built in code, one per pitfall: multi-file packages,
  transforms, mirrors, required extensions, units, several objects, supports, cycles and exponential
  trees, damaged and truncated archives, zip bombs, wrong checksums; OBJ: 34 tests, every form of a
  corner, negative indices, continuations, objects, polygon cutting, refusals with their line; PLY: 17
  tests, every encoding with every number type, extra properties and elements, header and data mistakes
  with their place, strips and point clouds, truncated and corrupted files), and the crossing cylinders
  of M5 step 1 (the volume read back from the file against the exact one). Unit tests next to the code,
  with a small toolkit (`testutil.rs`) that
  builds cubes, spheres, models made of cells (`voxels`: big flat faces made of many
  coplanar triangles, with holes), prisms of a polygon or of a rounded square, plates
  with a round hole (the facets of a tessellated cylinder) and solids of revolution
  (`revolution` and `arc`: chamfers, fillets, domes), turns any of them into a generic
  position with the noise of `f32` (`turned`), and writes binary and ASCII
  STL; the STEP writer is checked by an independent reader (`step/testkit.rs`) that
  follows loops with holes, reads circles and the four curved surfaces, integrates
  their volumes and judges the file by its own declared uncertainty. The alignment is
  tested on turned parts (exact directions to 1e-14, one radius, a real slope left
  alone, a model along the axes untouched, a sphere of thousands of planes in a
  few seconds), and the deviation on whole numbers, on 25.4, on a vertex a step of
  the last digit off its plane and on a cylinder.
- View: unit tests of the camera (drag directions, clamping, matrices, up axes,
  degenerate bounds).
- CLI: unit tests of the parser and end-to-end tests running the real executable.
- GUI: the drop-classification rule, the filters of the file dialogs, the rule that picks the window
  system on Linux, the restarts, the desktop-theme parsers, the commands of "Show in folder", the inbox of
  macOS documents, the check of a bundle path, the icon file and `Info.plist.in` (every input format is
  a document type of the bundle) and the translation tables are tested on every
  platform (see [Languages](#languages)). On Windows and on Linux the whole window is drawn
  without a display (the Linux run is the one that was made on the server): egui lays a frame out into shapes in memory
  (`Context::run_ui` with `eframe::Frame::_new_kittest`), which is enough to test
  that every language draws in both themes and sizes, that the inspector stays in
  the window with the button at its foot, that no text spills out sideways or
  overlaps another in 17 languages on every screen, that the help popover and every
  menu and submenu (File, Open Recent, Settings, Theme, Language, Surfaces) open on
  a click and fit in 17 languages at 860 x 560, that the looks, the language and the
  surfaces can be chosen and are saved and restored, that a recent file opens from
  the menu, is remembered and can be cleared, that the Surfaces choice really
  changes the faces in the STEP file (a cube: 6 faces merged, 12 with one per
  triangle; a round pin: 3 faces with its cylinder, 50 flat, 192 triangles) and the
  result card says so, which menu entries are enabled in each
  state (nothing loaded, loaded, cannot be exported, loading, converting), what
  *Show in folder* targets, that *Close model* obeys its rules and that the reset
  puts every default in effect, and the projection maths of the 3D view. The
  settings module (defaults, reading, recent files, the folder of each system) and
  the commands of *Show in folder* are tested on every platform. The OpenGL drawing
  itself, the dialogs and the real launch of the file manager have no test.
- GUI pictures: `preview.rs` is a small software renderer of those shapes, with the
  glyphs of the font atlas, that writes PPM pictures: `SOLIDIFY_PREVIEW_DIR=dir cargo
  test -p solidify-gui render_previews -- --ignored`. The 3D view is a disc where the
  model would be. It is how the layout was judged without opening the window; it is
  not part of a normal test run.
- Outside `cargo test`: `scripts/make_parts.py` and `scripts/verify_step.py`
  (OpenCASCADE builds a part (the six hollow ones among them, judged with `--solids` and `--voids`), tessellates it, Solidify converts it, OpenCASCADE reads
  the result and compares volume, area, bounding box and the number of faces and of
  each curved kind; fourteen parts, among them a tilted bracket, a shaft, a chamfered
  boss, a rounded one, a dome, plates with a rounded or a chamfered top edge, a
  rounded box and a plate with every feature; each can also be built as `part+turned`,
  turned about a skew axis and moved, and `verify_step.py --aligned` then requires the
  faces that are meant to be parallel or perpendicular to be so to 1e-11; since then the parts with
  crossing holes, with free-form walls and the damaged copies of five of them), `scripts/make_3mf.py`,
  `make_obj.py` and `make_ply.py` (the same parts as 3MF, OBJ and PLY), `scripts/make_batch.py` (a mixed
  folder converted in one batch, judged by OpenCASCADE: every result valid and equal to the model converted
  alone, with and without reports, and text files with few digits against their binary twins), and
  `scripts/check_fonts.py` (every text can be drawn), described under Languages.
