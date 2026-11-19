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
doc/                    documentation (this folder), the mark in doc/logo, the pictures of the Status
                        section in doc/status, the generated doc/status.md from doc/status.json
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
maintainer's, from the candidates of the [study of input formats](input-formats-study.md).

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
  that Bambu Studio and OrcaSlicer write. **Exactly one placed mesh is accepted**: several are
  refused with their number and never merged (one item with three components is three; copies, two
  instances, one mesh used by two components and an object of several normal parts are several).
  **What a slicer says is not the shape is left out and counted** (`threemf/slicer.rs`, since
  2026-11-16, [3mf-audit.md](3mf-audit.md)): the modifiers, support blockers and enforcers (a part of a
  Bambu Studio or OrcaSlicer object, a volume of a PrusaSlicer object, read from
  `Metadata/model_settings.config` and `Metadata/Slic3r_PE_model.config`, at most 8 MB, no DOCTYPE, a file that cannot
  be read means "no hints") and the build items marked `printable="0"` are counted in `Warning::SkippedObjects`
  (no new variant and no new text: the command line, the card of the model and the card of the result say it); a
  **negative volume** (a cut that the slicer makes only when it slices) is refused by name
  (`Error::UnsupportedFeature`); a build of nothing but items that are not printable says so. Before this a
  PrusaSlicer modifier that stuck out of the part became a second shell and the file converted into a solid 12 mm tall
  instead of 6 mm with no warning, and a Bambu or Orca modifier made the file "2 objects". The words of the slicers are
  matched loosely (`negative`, `modifier`, `support`, `blocker`, `enforcer`), because the exact strings of every version
  are not known. A package that requires an extension that would change
  the solid (beam lattice, slices, booleans, displacement, volumetric data, secure content) is
  refused by name; parts in different units are refused, not rescaled. Colours, materials,
  textures, names and thumbnails are read past.
- **OBJ** (`obj.rs`, no dependency). `v`, `f` and `o`; everything else is skipped, and a free-form
  surface (`surf`) is refused by name. Positions are read as `f32` and equal positions become one
  vertex however often a `v` line repeats them; a corner is `v`, `v/vt`, `v//vn` or `v/vt/vn`, a
  negative index counts back from the last vertex so far, a statement may continue over lines with
  a backslash, CR LF, a bare CR, a byte order mark and `#` comments are understood. A quad or a
  polygon is cut by the cutter of `polygon.rs` (shared with PLY): it clips ears in the plane of the
  Newell normal, so a concave face is cut correctly and every corner stays a corner (a corner dropped
  from one face would open the edge with its neighbour); a convex quad is cut along its shorter
  diagonal whichever corner the file starts at; a degenerate polygon gets a fan, whose zero-area
  triangles the export reports; a face has at most 1,000 corners. Faces in
  more than one `o` are refused with their number (what comes before the first `o` counts as one;
  groups are not objects). A mistake is reported with its line number, and a file with a zero byte in
  its first 4 KiB is refused as binary data.
- **PLY** (`ply.rs`, no dependency; the format of scanners, photogrammetry and mesh tools). The header
  gives the `format` (ASCII, binary little-endian or binary big-endian), the elements and their
  properties in the eight number types and their `int8` to `float64` names (lines end with LF, CR LF
  or a bare CR). The `x`, `y` and `z` of the `vertex` element (any number type; the numbers of a text file and the
  `double`s of a binary one are read as `f64`, and a part far from its origin is centred before they are rounded to `f32`,
  see Where a part sits; the `float`s of a binary file are final) and the `vertex_indices` (or `vertex_index`) list of the `face` element (whatever the
  types of its count and numbers) are read; every other property, list and element (normals, colours,
  confidence, texture coordinates, edges, materials) is stepped over exactly, from the header alone, in
  text and in binary. A `face` element that comes before `vertex` is read and checked afterwards; polygons
  go through the cutter; equal positions become one vertex. **A PLY has no objects and declares no
  unit**, so nothing is refused for being several (pieces that are not connected are shells, as in an
  STL) and `declared_unit` is `None`. **Refused by name:** a file with vertices and no faces (a point
  cloud, which is not a mesh) and the `tristrips` element of some old files (ignoring it would leave
  out the geometry). A mistake says where it is, a line in text or a byte offset in binary (a bad
  number, a vertex that does not exist, a face with fewer than three or more than 1,000 corners, a
  file that ends in the middle of a face). A count in the header is never trusted to size anything: a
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
  promise for each; the same layouts are built in code in `threemf/slicer_tests.rs`. **Only one real file from a slicer
  has been tried**: the Bambu Studio file of the maintainer (`model-b.3mf`, which converts, 4 solids and
  a void), read where the slicer puts it (an ignored test checks its box); the rest about the slicers was written from
  their sources and documentation, and the real files that would settle it are listed in the audit. **No file from a
  scanner, a CAD program or a modeller has been tried**, and none was opened in Fusion.

## Text files with few digits

The tolerance of the recognition of flat faces is four units in the last place of the largest
coordinate: what the rounding of an `f32` explains. A text file may have been rounded much more
(`%g` gives six significant digits, `%.4f` four decimals), and then the corners of a face that is not
square to the axes are no longer coplanar to that precision and the part comes out as hundreds or
thousands of flat triangles (the bracket, the combo, the chamfered part, the shaft and the tee instead of
17, 29, 12, 10 and 6 faces). How it works is in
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
  with (`Brep::max_distance`): the first test, made on the regions, let a coarse tolerance spoil curved meshes. A
  design drawn on a grid, whose numbers are only round, keeps the finer tolerance. A test pins that the digits
  never make the result worse (a 360-sided prism with three digits, a sphere with five).
- **The analysis follows.** `inspect::analyse` calls the same function, so the faces on screen, in the report and
  in the file are the same ones (a test pins it with a tilted cube written with 5 and with 9 significant digits).
- **Cost.** The second look is a second build of the model only when the numbers were rounded and the regions
  found with the coarse tolerance are at most 80% of the first's: about 29% more time on a 204,000-triangle text
  file with few digits (measured by the reviewer), nothing on a binary file.
- **A binary file that was rounded.** A binary file has no digits, but `precision::lattice_step` reads a rounding
  from the numbers themselves (every coordinate of `model-a.stl` is the `f32` nearest to a multiple of 0.001 mm), and
  `solid::prepare` makes it the `Mesh::resolution` of the solid when the reader gave none, so that everything that follows
  the digits follows it. `Solid::lattice_only` remembers that it is no digits: a mesh of more than 60,000 triangles is not
  searched a second time (`LATTICE_PASS_LIMIT`, `second_look`: on the model A the second look costs 3.6 s against 0.3 s
  and its result is refused by the check of the distances), a text file always is. How it works, the numbers and the
  limits: [How it works](how-it-works.md#binary-files-rounded-to-a-decimal-step-the-lattice).
- **Not done.** Noise: a scan has no exact surface to recover, and the tolerance is capped, so a file rounded
  more coarsely than that stays flat. **Checked** with files made by the project's scripts (`make_batch.py`
  writes the bracket and the combo with six significant digits and the shaft with four decimals as text files
  and requires the faces of their binary twins), none from a real program.

## Where a part sits

The design notes are [3mf-audit.md](3mf-audit.md) (section 4, Navy, 2026-11-16) and [tolerance-design.md](tolerance-design.md); the
explanation and the numbers are in [How it works](how-it-works.md#where-a-part-sits-text-files-are-read-about-a-centre).

- **The problem.** A mesh keeps its corners as `f32`, whose steps grow with the size of the number, and the tolerance follows the
  largest coordinate, so the same part was recognised differently where it sat in its file (a rounded box written as text: 26 faces
  at the origin, 8,510 at (600, -250, 15)).
- **What was built.** The readers of the formats whose numbers are text (ASCII STL, PLY text and `double`s, 3MF; OBJ is on hold and
  untouched) have the numbers as `f64`; `position::round_centre` gives a round centre on each axis on which the model is far from its
  origin (`FAR` = 2: its largest coordinate more than twice its size; the middle of the box rounded to a power of ten of the size of
  the part); it is subtracted before the numbers are rounded to `f32` and kept as an `f64` in `Mesh::offset`. `repair.rs` and
  `solid::clean` copy the offset as they copy `resolution`; the recognition works on the small numbers; `Solid::placed_brep` (and
  `placed_brep_chords`) moves the finished B-rep back with `Brep::translate` (`f64`: the vertices, the centres of circles, the point of
  every curved surface, the control points of the curves; the directions, the roles and the shells stay); the writer
  (`step/writer.rs`) and the analysis (`inspect.rs`, which adds the offset to the corners it reads from the mesh) take the faces from
  there. A model that is not far from its origin is read as before. In a 3MF the translation of the build item is the offset, exactly
  (the object is recognised in its own frame).
- **Guarded.** `position/guard.rs` and `threemf/slicer_tests.rs`: ten parts that have between them every kind of face the writer can
  say, plain and turned, as ASCII STL at the origin and at (600, -450, 300) and as 3MF with a build item and with a mesh stored far,
  read by the independent reader and compared with the one at the origin (counts, volume, every position moved by the shift, every
  direction) and by the face reports; a deliberate fault in each part of `Brep::translate`, in `Solid::placed_brep` and in the offset
  of `inspect.rs` fails both tests.
- **What it does not do.** A binary STL and a binary PLY of `float`s are final and are not touched (a decimal lattice is looked for
  instead, see [Text files with few digits](#text-files-with-few-digits)): tried again, the turned `domed` and `rounded_box` as binary
  STL are 2,001 and 2,039 faces at 1,000 mm and 29 and 26 at 0, 100 to 900, 1,500, 2,000 and 3,000 mm (`domed` 999 at 1,100 mm). A text
  file with seven digits or fewer is a toss-up (the noise of the digits is as large as the tolerance). OBJ keeps `f32`.
  `Mesh::offset` is public data of a public struct: a program that reads `LoadedModel::mesh` and compares it with the faces must add
  it (the window draws the mesh in its own frame, which is what it needs).

## Tolerance, noise and position

The design note is [tolerance-design.md](tolerance-design.md) (2026-11-16): what the tolerance of the recognition is,
what the position of a part does to it, what was measured, the rules that came out of it, and what is left.

- **One number carries the recognition.** `planar::tolerance` is four units in the last place of the largest coordinate
  (`4 * f32::EPSILON * largest`, at most a thousandth of the size of the model), that is 4 to 8 spacings of the `f32`
  numbers at that coordinate. It grows with the position of the part, and so do all the limits written as multiples of it
  (`ROUGH`, `STRICT`, the move of a node, the radii of the alignment).
- **The limit for a small triangle follows the noise** (`planar.rs`, `precision.rs`). A triangle of less than 5% of the area
  of its region that is farther from the plane than `min(SLIVER_DISTANCE * tolerance, SLIVER_NOISE * noise)` is let go
  (`SLIVER_DISTANCE` 0.5, `SLIVER_NOISE` 2), where `noise` is `Regions::noise`: `precision::noise_bound` (half the length of
  the vector of the `f32` spacings at the largest coordinate of each axis; a part at the origin has a few millionths of a
  millimetre, the same part 600 mm away thirty millionths) or 0.87 of `Mesh::resolution` when that is larger. The noise is
  that of the whole mesh, not of the triangle. The constant 2 was calibrated on 44 parts at 12 positions (see the note).
- **The limit for a corner on a boundary** (`Regions::boundary_tolerance`, `precision::boundary_limit`): the corners on
  the edge where two surfaces meet are farther off their surfaces than a corner inside one (model G: 1.3e-4 to 3.6e-4 against
  a tolerance of 8.4e-5), by the deviation of the exporter's own mesh and not by the position, so no multiple of the
  tolerance covers them. The limit is `max(tolerance, min(1e-3, 3e-5 * diagonal), 2 * resolution)`. It was a field that
  nothing read; it is read now, where a corner on a boundary is judged: `bands::march_pass` judges a corner on an edge that a
  group shares with another unit against it (the countersink in the wall of a counterbore of model G), and `brep.rs` uses it for
  the corners and the chords of the faces that end against anything (`chords.rs`). What such corners are off by is measured
  like every other corner (`Brep::max_distance`) and declared in the file.
- **The lattice of a binary file** (`precision::lattice_step`, `Solid::lattice_only`): see
  [Text files with few digits](#text-files-with-few-digits).
- **Not done** (the note's hand-over): the pinch fan cut (a region whose outline touches itself at one vertex is given up
  whole by `brep::build`: it was not built, because the regions given up are a handful of triangles in each real model,
  [walls-design.md](walls-design.md) 4.7), a quantised part that is also turned (the node move is capped at eight tolerances),
  and the `offset` part of the position battery (numbers on a grid of 6e-5, below the noise; the ovals are fixed since
  `cd338dd`). **Recorded and not built:** a deliberately lossy tolerance for a
  lighter file; the note says it must be an opt-in with a declared tolerance and never an accident of the position.

## Inspecting the result

The design note is [inspect-design.md](inspect-design.md); this is what was built, on `sw-dev`.

- **One analysis, written and shown.** `inspect::analyse(model, FaceMode)` runs the recognition of the exporter
  (the same code, the same mode) and keeps an `Analysis`: the faces in the order of the STEP file with their
  numbers (`Geometry`: plane normal and offset, cylinder radius and axis, cone half angle, torus radii, sphere
  radius, free-form wall length and control points, concave or not), the face of every triangle (`Owner`), the
  distance of every vertex from the result and, per face, the area, the bounds, the edge uses and the largest
  and mean deviation. Triangles that no face took are grouped by the edges they share into *patches* of the kind
  `Leftover` instead of being listed one by one. The analysis owns the `Brep` that `Analysis::export` writes, so
  a conversion from an analysis does not recognise a second time and the file is the one `export_with` writes
  (checked byte for byte after the header, which has the time in it). `brep.rs` keeps `triangle_face` and the
  per-vertex distances that `vertex_distances` used to throw away.
- **The report.** `report_json` and `report_csv` are written by hand (the core keeps its dependencies);
  `write_report` puts it in a file (CSV when the name ends in `.csv`; a temporary name, then renamed; never over
  the model, over another file only with `overwrite`). JSON with fixed keys in a fixed order, `"version": 1`
  (`REPORT_VERSION`), `null` for a number that is not finite, escaped strings; the report of the unit cube is
  pinned in a test. The command line: `convert --report` writes the file and the report from one analysis;
  `info --report` writes the report without converting (and takes the options that shape the faces only with it);
  the destination is checked before any work.
- **The window.** `inspect.rs` (state, worker, colours and buffers: portable, no OpenGL), `inspect_gl.rs` (a
  second shader and buffers of their own, so *Model* is untouched; if anything fails the plain model is drawn and
  the legend says why), `inspect_panel.rs` (selector and legend), `inspect_list.rs` (the list of faces). The
  analysis is made on a worker thread when a map is first chosen and kept until the model or the Surfaces
  setting changes; nothing is computed per frame. Every triangle is stored with its three corners in the order of
  the faces, 60 bytes a triangle, so a face is one range of the buffers and a selected face is drawn again,
  brighter, over the rest dimmed. Convert writes the file from the analysis when it is there for the surfaces in
  use. The deviation ramp runs from 0 to the 99th percentile of the vertices (never less than 1e-5 of the size).
  The faces list shows at most 200 rows of a group (the largest while the shapes are shown, the worst while the
  deviation is shown), found once on the worker thread. About 60 new texts in the 17 languages, and the four font
  subsets rebuilt.
- **Cost** (release, a sphere of flat quads, 199,134 triangles and 98,125 faces): 1.4 s and 66 MB held by the
  analysis (329 bytes per triangle, 416 with a face per triangle), 101 MB of growth while it ran, 0.06 s more for
  the colour data and the rows, then 60 bytes a triangle on the graphics card. Nothing beyond 200,000 triangles
  was run; for a million triangles that is about 330 MB held and 7 s.
- **Not verified.** Nothing of the window was seen on a screen: the OpenGL part is the riskiest (a second
  shader and vertex layout with no GPU to try them on); the layout was only checked in memory. A deviation map
  by vertex does not show the sagitta of tessellated curves, by design: it is the number of the *Deviation* line.
- **A fix found on the way.** The `concave` flag of a free-form wall depended on the way its profile is run, so
  the report and the list called both the outline of a plate and its hole holes; `Extrusion::material_outside`
  judges it on the wall now (the face written to the STEP file does not change).
- **Cavities.** The B-rep of a cavity is built from its shell turned round, so `inspect.rs` undoes the turn for the faces
  of a cavity and reports them as the material sees them: a plane's normal points out of the material, into the cavity,
  and a cylinder, cone, torus, sphere or wall that bounds a cavity is `concave`, like a hole. No column was added: the
  report is still version 1. The command line, the window and the Help report say the voids since 2026-11-16 (see
  [Solids with voids](#solids-with-voids)); the face report has no count of them.

## Batch conversion

The design note is [batch-design.md](batch-design.md). One engine, `solidify-core::batch` (std only, no new
dependency), serves both interfaces:

| Step | Function | What it decides |
|---|---|---|
| Find the files | `collect` (`expand_glob`, `is_pattern`) | files, folders, patterns; formats (`Selection`); recursion; hidden names skipped; each file once; what is no model is a `Problem` |
| Name the results | `output_paths`, `report_paths` | next to the input or in `--out-dir`; two inputs of one name keep their format in the name (`part-stl.step`), then `-2`; compared without regard to case |
| Convert one file | `convert_file`, `convert_job` | load, repair, pick the unit (declared, else chosen, else millimetres), export (or `analyse` and `Analysis::export` with a report), time; never lets a failure out |
| Convert all | `run` | `Workers`, a few threads, a memory budget (`estimated_memory`: 8 bytes per byte of an STL, OBJ or PLY, 40 for a zipped 3MF, 13 and 65 with a report, plus 32 MiB), cancelling between files |
| Sum up | `totals`, `to_json`, `to_csv` | counts and a machine-readable summary |

A `FileResult` has a `Status` (`Converted`, `Exists`, `Failed(Error)`, `Cancelled`), the unit and where it came
from (`UnitSource`), the notices, the numbers of the `ExportReport` (and `loose_faces`, the faces that are one
triangle) and the time; `Error` and the results are `Clone`, so the window words a failure in its own language
and the command line prints the English text. The command line (`solidify-cli/src/batch.rs`) reads the options,
prints a line as each model ends, the table, the notices and the totals, and exits with 0 when every model was
converted, 1 when not and 2 for a wrong command line; one file with no batch option is the single conversion it
always was. The window (`queue.rs`, no drawing, tested with real files; `queue_view.rs`, the card) gathers the
models (a folder gives its models, not those of its subfolders; what is no model is a refused row), hands the
rows to `batch::run` on a thread, polls what the workers send, and lets the files under way finish when
cancelled. `dialogs.rs` takes several files and a folder (`Outcome::Paths`, `Kind::Destination`); `main.rs` takes
every argument (all the files dropped on the icon of the program); the Linux desktop entry and `install.sh` pass
`%F`.

**Checked** on Linux: `batch/tests.rs` (37 tests on files written in code, all four input formats, then 6 more for the
reports), the end-to-end tests of `tests/cli.rs` (15 for the batch, more for the reports), and `scripts/make_batch.py`: about twenty models in four formats (units declared by some
3MF files, a damaged model repaired, a model with two objects refused, a file that is no mesh, a result that
exists, a squircle, a tab and a dee, and three text files with few digits): every converted model is a valid solid
of its size in its unit, the same as converting it alone, and each report is the one `convert --report` gives.
**Not verified:** the window on a screen, the real file dialogs for several files and a folder, several files from
Explorer, Finder and a Linux file manager, patterns typed in `cmd.exe` and PowerShell, names that differ only in
case on a case-insensitive disk, the hidden attribute of Windows, the memory budget on a small machine.

## Repair

`repair.rs` repairs a mesh that cannot be exported as a solid, without guessing the shape of the
part (how it works, step by step, is in [How a mesh is repaired](how-it-works.md#how-a-mesh-is-repaired)).
Decisions:

- **Nothing is added but triangles.** A hole is closed by ear clipping between its own corners, so no
  vertex is added or moved, no existing edge is used again and no triangle has no area: no dimension
  changes and the result cannot be thinner than the mesh. A repaired hole is still a guess at the
  surface, so every repair is reported.
- **A valid solid is never touched.** `repair(&LoadedModel)` returns `None` when `solid::blockers`
  finds nothing, and when it finds something but the repair changes nothing. A model whose only fault
  is that every normal points inwards is turned inside out by the export, with its note, as before.
- **The order of the steps matters.** Triangles that name a corner twice go first; then the short
  sides (corners that were duplicated a hair apart leave needle triangles around them), then the
  cracks (the weld also looks up the other corners of the mesh near each corner on the boundary, because a
  repeated triangle, exact once and a hair off once, closes the edges of its neighbours with its exact twin and
  hides the corners of the loose copy: before this, any combination with both repeated triangles and cracks
  stayed open), then the caps and the repeated triangles (each can expose the other: `cut_caps` and
  `remove_duplicates` alternate at most three times), the orientation, the holes and, last, the pieces that face
  inwards
  (a cavity is an inward piece inside an outward one, and stays). A hole of three corners is a floating triangle:
  `fill_holes` used to close it with its own twin (a flat shell of no volume, and the model refused), so
  `repair_mesh` takes out the pairs that the fill made (`cancel_closed_islands`) and closes the holes again, at most
  three times, and the triangle is counted among the repeated ones. `orient_shells` turns the pieces by the rule of the
  export, from the outside in, with the containers of `nesting::arrange` (the generalised winding number, not ray
  crossings: an earlier version counted ray crossings by parity and disagreed with the export for an overlapping
  solid with a cavity of its own, and it made a solid of one of two overlapping cavities): a piece in nothing must face
  outwards (a flipped part is turned, unless it pokes out of a solid it is partly in, which is a cavity open to the
  outside, refused by the export), a piece in a cavity must face outwards, a piece in a solid keeps the way it faces,
  and whatever lies in a wall that was turned follows its depth in it (outwards at an even depth, inwards at an odd one),
  so a hollow part with every normal reversed becomes the hollow part and is written as a solid with a void, and not
  exported as two solids with the volume of both (nor, as until 2026-11-16, refused for its cavity).
- **Caps are cut, never moved.** A triangle whose three corners are different and lie on a line (what the checks call
  degenerate: its area is at most `DEGENERATE_RATIO` of the square of its longest side) closes a T-junction, where a corner
  `m` lies in the middle of a side `u`-`w` of the triangle across from it, and its sides are longer than what the needle
  step merges. `cut_caps` cuts the one triangle across the longest side in two at `m`, in its own order of corners, and
  drops the cap: the two other sides of the cap stay shared with the two halves exactly as they were with the cap, so
  the mesh is as closed and as oriented as it was, no corner moves and none is added. A cap is left for the checks when
  that side has no other triangle or more than one, or the triangle across is degenerate itself (a strip of caps is
  cut from its end: `CAP_ROUNDS` = 64). A cap that waits for a triangle that a hole lacks is cut after `fill_holes`
  when it added triangles (the added triangle that is cut counts as two). It is counted among the triangles with no
  area that were removed: no new field of `Repairs` and no new text. A hole made of three corners on a line is not
  repaired (no triangle with an area can close it). Found with model A (see the changelog).
- **The tolerance is relative:** the larger of `1e-5` of the diagonal of the bounding box
  (`WELD_RATIO`) and `1e-6` of the largest coordinate (`WELD_COORDINATE_RATIO`, because `f32`
  coordinates far from the origin are coarser). A hole has at most 256 corners (`MAX_HOLE`) and
  needles are merged in at most eight rounds.
- **It is deterministic.** The hash tables of the standard library start from a random seed, so a test
  repairs a sphere damaged in every way 31 times and requires the same mesh each time.
- **It is idempotent.** `repairing_what_was_repaired_changes_nothing_more` damages a cube, a sphere and a prism in
  1,700 random ways and repairs the result again (36,000 more rounds with three other seeds were run once).
- **Limits found by the review** (not fixed, tried): a gap above the weld tolerance gives two closed solids and the
  notice does not say so; an open island of more than one triangle is closed into a flat shell and refuses the model;
  of the eight inversions of wall, cavity and ball **two** still export overlapping solids (all three outward, and all
  three inward, which is turned whole into it; it was three before cavities); 3MF attributes are not
  unescaped (`id="&#49;"` is refused); OBJ coordinates are read as `f32` (500000.123 becomes 500000.13; OBJ is on hold), and so are binary PLY `float`s, while
  ASCII STL, PLY text and `double`s and 3MF are read as `f64` and centred since 2026-11-16 (see Where a part sits).
- **API.** `repair_mesh(&Mesh) -> (Mesh, Repairs)` for a mesh, `repair(&LoadedModel) -> Option<Repaired>`
  for a model: the model it returns is built field by field, carries `declared_unit` over, keeps the
  warnings of the reader first and adds the notices of the repair (five `Warning` variants:
  `WeldedVertices`, `RemovedDegenerateTriangles`, `RemovedDuplicateTriangles`, `FlippedTriangles`,
  `FilledHoles { holes, triangles }`). What it cannot fix stays in the blockers of `solid.rs`, and
  `Blocker::BoundaryEdges` no longer says that repair is not available.
- **Command line:** `convert` repairs and prints `warning: repair: ...`; `--no-repair` refuses the
  model with the reasons as before; `info` says what `convert` would do and whether the model can be
  exported afterwards. **Window:** the reading thread repairs the model (`App::read_model`), so the
  preview and the report show the repaired mesh and the notices are among its warnings, worded in the
  17 languages (the Chinese and Japanese subsets were rebuilt for the new words).
- **Tests.** A cube and a sphere with missing triangles and faces, flipped, repeated and cancelling
  triangles, a crack, a needle, loose pieces and a cavity; `testutil::damaged_cubes` (the five kinds of
  damage) read as 3MF and OBJ (and PLY, in text and in binary), repaired and converted to the six faces of a cube; the command line end
  to end. Outside `cargo test`, five CAD-like parts of `scripts/make_parts.py` damaged six ways and
  compared with the original in OpenCASCADE (see How it works). **Not done:** Fusion, and the
  maintainer's own damaged files.

## Solids with voids

The design note is [voids-design.md](voids-design.md) (2026-11-16, `cavity-dev`); how the rule reads is in
[How hollow parts are written](how-it-works.md#how-hollow-parts-are-written). This is what was built, on `sw-dev`.

- **`nesting.rs` sorts the shells.** `classify` (called by `solid::prepare` when some shells face inwards and some
  outwards) gives each shell a `Role` (`Solid`, or `Void { of }`, the outer shell of the solid it hollows) or a `Refusal`
  (`Flipped`: an inward shell that is no cavity; `Together(reason)`: a cavity that touches, crosses or overlaps another
  shell of its solid). `arrange` gives the containers that `repair::orient_shells` uses too, so the repair and the export
  cannot disagree. Containment is the generalised winding number (Van Oosterom and Strackee) of one vertex of a shell
  about the triangles of the candidate container, after the bounding boxes; touching and crossing are looked for only
  where the surfaces can meet, with at most 64 vertices of the cavity per pair, and a budget of 300 million triangle
  tests for the whole model cuts the samples down to the 6 extreme vertices of each shell (and to none after twice
  that). **Measured** (fast release build; `solidify info`, which classifies twice): the model B (155,622 triangles, 5
  shells) 0.79 s against 0.72 s before cavities; the model C 0.03 s; a sphere of 102,600 triangles with 100 cavities 2.0 s;
  one of 107,400 with 500 cavities 9.2 s (57 s before the culling and the budget).
- **`solid.rs`.** `Solid` keeps `roles`; `Solid::solids()` and `Solid::voids()` (`shells() == solids() + voids()`) and
  `StepStats::{solids, voids}` (the first counts solids only). `Blocker::InwardShells { inward, total }` means "inward and
  no cavity of any solid" now, and its text says so (the English one of the command line, and the window's, reworded in the
  17 languages: machine-made, no new glyph, the font subsets untouched); the new refusals are `Blocker::Topology(reason)`.
  No variant was added to `Blocker`, `Warning` or `Issue`. `ExportReport` has `voids` next to `solids` (since `c8dfb99`,
  filled from `StepStats.voids` in `convert::report_of`): a solid with cavities is one solid and its cavities are counted
  apart. The command line writes `Wrote x.step: 1 solid(s) and 1 void(s), 12 faces ...` and `info` adds `Solids        : 1 and
  1 void(s)` before `STEP export: possible.`, **both only when there is a cavity** (a model without one prints what it always
  printed; the summary and the face report v1 are unchanged); the card of the result in the window says "Solids: 4. Voids: 1."
  (`Msg::SolidsVoids`) and a row of the queue "Done. Faces: 6. Voids: 2. Deviation: up to 0 mm." (`Msg::QueueDoneVoids`), two
  new texts in the 17 languages (machine-made, no new glyph, the font subsets untouched); the report of the Help menu says ", voids
  N" after the solids; and the text of `BlockTopology`, which also carries the refusals of the cavities, is reworded ("The model
  cannot be built as a solid: {0}") because they are no internal failure.
- **`brep.rs`.** `Solid::brep` copies the mesh with the triangles of every cavity swapped, so that the recognition,
  `concave`, `same_sense`, `Extrusion::material_outside` and the deviation see a shell like any other and need no
  change; `Brep::roles` says which shells are voids.
- **The STEP file** (`step/shells.rs`). A solid with voids is `BREP_WITH_VOIDS(name, #outer, (#o1, ...))`; each void is
  `ORIENTED_CLOSED_SHELL('', *, #closed_shell, .F.)`. The convention (read from the standard and checked against
  OpenCASCADE's own writer, which writes the same for a cube with a reversed inner shell): ISO 10303-42 `brep_with_voids`
  WR1 makes every void `orientation = FALSE`, and `oriented_closed_shell` derives its faces with `conditional_reverse`,
  which reverses them when the flag is FALSE; all the shells of a solid must end up with their normals pointing away from
  the material, so the closed shell that a void refers to is written like the shell of an ordinary solid (its normals
  pointing away from the space it encloses, into the material) and the flag turns it round. Per solid the entities are
  the `CLOSED_SHELL` of the outer shell, for each void a `CLOSED_SHELL` and the `ORIENTED_CLOSED_SHELL`, then the solid; a
  solid without voids is the same two entities as ever. A solid in a cavity is one more `MANIFOLD_SOLID_BREP` in the same
  `ADVANCED_BREP_SHAPE_REPRESENTATION`.
- **Checks.** OpenCASCADE does **not** judge the convention: `STEPControl_Reader` reads the file with the flag `.T.`, and
  the file whose void shell faces the other way, as the same valid hollow block of the same volume (936 for a cube of 10
  with a cavity of 4): it turns the shells of the voids by itself. It does judge that the shape is valid with the right
  volume and number of solids and shells (`verify_step.py --solids N --voids M`). The convention is judged by the
  independent reader of `step/testkit.rs`: it reads `BREP_WITH_VOIDS` and `ORIENTED_CLOSED_SHELL`, rebuilds the volume of
  every closed shell from its faces, takes a solid as outer minus voids, and fails a void whose flag is `.T.`, one whose
  shell encloses a negative volume (written facing into the cavity) or is not smaller than the outer shell, and a shell
  used twice or by nothing; three negative tests show it (`step/void_tests.rs`), and so does the old way of writing a
  cavity as a solid (volume 1064 instead of 936). Six synthetic parts of `scripts/make_parts.py` (`hollow`, `hollow2`,
  `captive`, `thin`, `nested`, `knife`) convert and OpenCASCADE calls them valid with the right numbers of solids and
  voids; the wedge-shaped cavity of 0 to 0.01 mm over 3 mm is valid, with its corners moved by the corner solver by up
  to 8 tolerances at 160 mm from the origin (it does not collapse). The real files are read back by the independent
  reader in ignored tests (`cargo test -p solidify-core -- --ignored real_`; the numbers are the note's, on `sw-dev`
  26a50b2, and the table of today is in [samples/real-world](../samples/real-world/README.md)): the model C (3 solids and
  1 void, 3,099 faces: 475 planar, 14 cylindrical, 8 conical, 4 toroidal, 5 free-form; 2.5 MB; the volume 8e-5 from the
  mesh's, the slit -0.023903 mm3 against -0.023909) and the model B (4 solids and 1 void, 154,954 faces, 114.8 MB in 2.4 s
  and 85 MB; OpenCASCADE reads it, in 159 s and 3.4 GB, as a valid shape of 4 solids and 5 shells with the volume 1.6e-7
  from the mesh's). The models without cavities are unchanged: 96 conversions are byte for byte those of `sw-dev` before it
  (apart from the time in the header) and the 88 conversions of the regression give no difference.
- **Limits.** A cavity that touches or crosses the shell around it, or overlaps another cavity, is refused (a boolean
  operation would be needed); crossing is judged by vertices, so a cavity whose surface crosses the wall between its
  vertices, with every vertex inside, is not seen; no boolean operation anywhere (overlapping solids stay overlapping);
  many cavities in a big shell cost one winding number each (about 4 ms against 100,000 triangles); the recognition of a
  model far from the origin depends on where it sits and the cavity inherits that.
- **Fusion (the maintainer, 2026-11-17):** a hollow block (`BREP_WITH_VOIDS`) opens as one body with the cavity, in both orientations
  of the cavity shell, volume 21,760 as expected. **The model C does not work as well**: of its 3 solids and 1 void two open as solids
  and the largest stays a surface body (the slit is a void 0.0105 mm thick at its thick end and a knife edge at the other, against the
  1.2e-3 mm that the file declares as its uncertainty with the writer of today; the shell is closed in the file and valid in OpenCASCADE;
  Stitch at 0.01 and 0.1 mm changes nothing). Open and not blocking: the model C is a test model. If the orientation is ever wrong, the one
  place is `write_solids` of the writer (the flag, and which way the cavity shell faces) and two lines of the test reader.
- **Not done:** a faster test than one winding number per cavity (a ray cast on a grid) if a file with hundreds of cavities
  turns up; the window's card and queue row were never seen on a screen.

## STEP export

**Structure.** AP214, the structure CAD systems write for a part and OpenCASCADE
reads and writes daily. The writer is one sink, children first (`step/sink.rs`, since 2026-11-16; before it the numbers
came from counts, a prefix sum for the faces): a `Sink` hands the entity numbers out as it writes them (dense, from 1)
and every entity is written after what it refers to, so a reference points back. The file is still streamed in one
pass; what stays in memory is the tables of what was written, to write what repeats once ([The size of the STEP
file](#the-size-of-the-step-file)), sized from the B-rep before writing so that they do not grow and copy themselves.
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
  **Computed positions are written to a thousandth of the uncertainty the file declares** (since 2026-11-16): a
  corner moved onto the planes that meet there, the centre of a circle, the place of a surface and the control points of
  a curve were written with twelve decimals (15 significant digits at 150 mm from the origin) while the file declares
  2e-5 (model G) to 1.2e-3 (model F); they are now written with the fewest decimals that round a point by at most a
  thousandth of it (10 for an uncertainty of 1e-7, 8 for 2e-5, 6 for 1.2e-3; never fewer than 3). A vertex that is an
  `f32` value of the mesh keeps the shortest decimal that reads back as it, and **everything that is not a position
  keeps twelve decimals**: the directions of planes, axes and reference directions (they carry the parallel and
  perpendicular relations that `verify_step.py --aligned` measures at 1e-11), radii, angles and the directions of lines.
- **Geometry that repeats is written once.** `Sink::point`, `direction`, `vector` and `axis2` look in a table before
  they write, and `Sink::shared` does it by the text for the kinds of which there are few (circles, curved surfaces):
  two entities are the same when the numbers they hold are equal as `f64` after the round trip through their text. A
  curved surface that several faces lie on is one entity. Topology (vertices, edges, loops, bounds, faces, shells,
  solids) is never shared.
- **Uncertainty.** The file declares `1.E-07` in its unit, unless the measured
  deviation of a vertex from the planes of its faces is larger: a vertex shared by
  four or more faces cannot lie exactly on all their planes when the coordinates
  carry `f32` noise, so the file then declares four times the largest deviation
  instead of a promise it cannot keep. (That is four times the largest distance of a corner or of an edge from
  the surfaces it bounds, `Brep::deviation`, written into the file, **and, since 2026-11-16, of the end vertices of
  circles and free-form curves from their curves** (`edge_mismatch`; a line is written from vertex to vertex): the
  Model C had a circle with an end vertex 2.93e-4 mm off it against a declared 2.70e-4, and the test reader now fails a file
  whose declaration does not cover it. The declaration went from 1.4e-4 to 2.0e-4 mm for model G and from 2.7e-4 to 1.2e-3 mm
  for the model C, and is unchanged for the other real models; a face whose edges are chords adds how far a chord is from the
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
4. For the work on the size of the file, `step/legacy.rs` keeps the writer of `sw-dev` 5672f20 (before the sink; with
   cavities) for the tests only, and `step/same.rs` decides whether two files are the same solid: it walks them side by
   side from the product part, pairs the entities that the same place of the same parent holds, requires the same
   name and arguments (a reference is checked by pairing what it points to, so sharing is no difference), allows a
   stated tolerance in the numbers of a `CARTESIAN_POINT` and a `DIRECTION`, and requires every entity of both files to
   be reached. A test writes 36 parts (three of them hollow) in three modes with both writers and compares them; two
   ignored tests compare the real models.

The maintainer opened the files of M1 and M2 in Autodesk Fusion with models of
their own: they import correctly. The files with curved surfaces (M3.1 and M3.2)
have not been opened in Fusion yet.

## The size of the STEP file

The maintainer's order for the output was "make the `.step` file as light as possible without losing information". Three
design notes of 2026-11-16 are the sources (their numbers are theirs, from the commits they name, and **nothing in them was
tried in Fusion**):

- [step-size-design.md](step-size-design.md): where the bytes of a file go, and what the writer does about it (merged);
- [step-lite-design.md](step-lite-design.md): other encodings and containers, a zip, AP242 tessellated and faceted forms
  (**studied, not built**);
- [nurbs-design.md](nurbs-design.md): B-spline patches for the free-form regions (**the library behind the opt-in `convert --nurbs`**);
- [rounds-design.md](rounds-design.md): curved faces that end along chains of chords (merged, on by default) and the finder of surfaces
  from loose triangles `fit.rs` (**on by default since 2026-11-18**: section 8).

**Where the bytes go** (`scripts/step_stats.py`, which reads any STEP file). A face of the file costs about 800 bytes and 16
to 21 entities, whatever is done to the digits, because an entity is what a face is made of: a face, a bound, a loop, an
oriented edge for each edge it has, a plane, a placement and a normal, and for each edge a curve, a line, a vector and a
direction, for each vertex a point and a vertex. In the DATA section of the five models that convert, the type names are
21-25% of the bytes, the entity numbers (`#12=`) 14-18%, the references 16-22%, the brackets, commas and flags 17-20%, the
empty names 4-5%, the real numbers 16-20% and the line breaks about 2%. So **the size of the file is the number of its faces**:
what changes the order of magnitude is fewer faces (the recognition) or another way of writing a free-form patch, not a
compaction of this structure. The compaction below is what can be done without changing what the file says.

**What the writer does now** (merged, the default; `step/sink.rs` and the notes of [STEP export](#step-export)): dense
numbering, children first; geometry that repeats written once (model G: 491 of 1,705 directions and 252 of 1,028 vectors are
not written twice; little where they do not repeat, a free-form hull has a direction of its own for every edge); computed positions to a
thousandth of the declared uncertainty; and an uncertainty that covers the end vertices of circles and curves. The faces and
the kinds of face do not change. Bytes, on the five models that convert, with the recognition of `98472b7` (the faces of
today are in [samples/real-world](../samples/real-world/README.md)):

| model | faces | writer before | writer now | change | with `Compact` (the default since 2026-11-18) |
|---|---|---|---|---|---|
| Model G | 503 | 442,433 | 408,804 | -7.6% | 341,038 (-22.9%) |
| Model D | 2,888 | 2,394,156 | 2,292,550 | -4.2% | 1,857,793 (-22.4%) |
| model F | 8,693 | 7,616,993 | 7,380,424 | -3.1% | 5,646,963 (-25.9%) |
| model E | 76,637 | 61,663,621 | 61,078,526 | -0.9% | 47,945,620 (-22.2%) |
| model A | 192,669 | 157,657,729 | 154,218,978 | -2.2% | 123,556,815 (-21.6%) |

The model A converts in 2.81 s of user time against 2.43 s (+16%) and 141 MB of peak memory against 105 MB (+35%): the tables
of what was written take memory. **The default file changed**: other numbers and order, shared directions, fewer decimals in
computed positions, and a larger declared uncertainty on the models whose circles have end vertices off them (model G from
1.4e-4 to 2.0e-4 mm, the model C from 2.7e-4 to 1.2e-3 mm). It is standard Part 21 and the same solid by the comparer of the
tests (`step/same.rs`). **Fusion has seen files of this writer** (the maintainer, 2026-11-17 and 2026-11-18: the model F, the
Model D and a plate open as one solid each, with chamfers, fillets, extrusions and Press/Pull working), but model G and the model C
of the files with the larger declared uncertainty were not compared with the files of before (the model C is a special case, see
the next paragraphs and [the real models](../samples/real-world/README.md)).

**On by default since 2026-11-18: `StepOptions::compact`** (`Compact`; `ExportOptions::compact` and `batch::Options::compact`;
`solidify convert --no-compact` turns it off, the window has no setting). Two variants that change which entities a CAD system
reads and not what they say. `polyline_edges` writes a straight edge as `POLYLINE('',(#from,#to))` instead of a `LINE` with a
`VECTOR` and a `DIRECTION` of its own: OpenCASCADE judges the file valid with the same faces, volume, area and box, but reads
each such edge as a B-spline of degree 1 (`verify_step.py` calls them polylines and keeps `--splines` for the free-form
curves). `omit_plane_reference` ends the placement of a plane with `$` (the reference direction is optional in the standard).
**The maintainer opened files written with them in Fusion on 2026-11-17** (`fusion-test/opzionale/3-spigoli`: one solid, the
right volume, a chamfer and a fillet on an edge work), and decided that they become the default. Measured on the seven models of
`samples/real-world` (release build, the same faces): 12% (model G, a small file with few edges) to 21.5% (the model E) smaller, 20.3%
in all (342.5 MB to 273.1 MB); with `--no-compact` the seven files are byte for byte those of `sw-dev` 5305661 but for the time
of the header.

**Measured and not done**, with the gains: a file that is lighter by 35% per face without loss is not reachable in this
structure (sharing and the digits give 0.9-7.6%, the variants 22-26%); numbering the most referred-to entities first
0.1-0.3%; a canonical sign for the direction of a line 0.2-0.55%; line directions at fewer decimals 0.65-1.16%; the
directions of planes and axes at nine decimals 2.3-3.1%, which would break the parallel and perpendicular relations that the
alignment made exact (the file is judged by 1e-11); no line break between entities 2.0-2.4%, which readers with a line buffer
do not allow; `$` for the empty names about 1.3%, which the schema does not allow.

**Studied and not built** ([the STEP-lite study](step-lite-design.md); the default output is not touched by anything in it).
The test was "lighter is worthless if Fusion cannot open the result as an editable solid". Model A, MB (the default is
150.35):

| option | MB | what OpenCASCADE reads | verdict of the study |
|---|---|---|---|
| a zipped STEP (`.stpZ`) | 34.19 (22.7%) | nothing by itself; the unpacked file is the default one | **closed**: the maintainer's probe of 2026-11-17 says that Fusion does not open a `.stpZ`; not built |
| AP242 tessellated | 6.92 | one face with a triangulation and no surface: not valid, not a B-rep | do not build: it is a mesh and cannot share a shell with B-rep faces |
| `FACETED_BREP`, `FACE` and `POLY_LOOP` | 32.10 | nothing ("Face is not of FaceSurface Type") | do not build |
| `FACE_SURFACE`, `PLANE` and `POLY_LOOP` | 84.87 | a valid solid, one face per triangle | do not build: heavier than the default wherever the recognition works |

The zip is the one option that loses nothing: with `miniz_oxide`, which the core has already, level 6 takes 5.1 s on the
Model A and gives 22.7% (the unzipped file is byte for byte the default). **It is not built and the road is closed**: the plan
(`step/zipped.rs`, an `export_step_zipped` beside `export_step`, streaming deflate, the option `--zip`) was to go ahead only if
Fusion opened a `.stpZ` directly, and on 2026-11-17 the maintainer tried it: it does not open. The maintainer's choice is the
B-spline faces and fewer faces, not a container. The same study delivered the scalable `scripts/verify_step.py` (see
[STEP export](#step-export)).

**B-spline patches for the free-form regions** ([the NURBS study](nurbs-design.md)). Every triangle that no recogniser takes
is a face of its own, so a smooth region of 150,000 triangles costs 130 MB; a CAD would hold it as a few trimmed B-spline
surface faces. A feasibility study (a Python prototype, then slice A in Rust) found that a smooth component cut into patches
by shape (least-squares conformal maps, a bicubic B-spline fitted by banded least squares with the knots inserted where the
error is largest, a check of the distances in both directions) reaches a stated deviation with 0.1 to 1.3 control points per
vertex, by tolerance. **Slice A exists as `solidify_core::nurbs`** (`surface.rs`, `fit.rs`, `param.rs`, `check.rs`, `study.rs`, `survey.rs`; 37
tests, one ignored; no new dependency, no `unsafe`; the same input gives the same bytes), **and when slice A was merged nothing called it:
no output, no command-line option and no STEP entity changed.** Its survey of what the current pipeline leaves (the bytes of the fitted
patches only, vertex tolerance 1e-3): model G 115 KB to 14 KB, model D 519 to 59 KB, model F 3.4 MB to 115 KB, model E 53 to
3.8 MB, model A 141 to 7.0 MB. The price: the surface is an approximation, a smooth surface through the vertices, so the volume
and the area change by the sagitta of the facets (0.02% on a synthetic plate), the edge between a patch and its neighbours
becomes a curve, and the uncertainty the file declares would go to 4e-3 to 8e-3 mm for the model A. Slice B (an opt-in
`--nurbs`, `Surface::Nurbs` in `brep.rs`, the entity written through the sink, an evaluator in the test reader) was held until
the maintainer said whether Fusion opens a trimmed B-spline face whose edges are 3D curves without parameter-space curves: it
does (2026-11-17, `fusion-test/2-bspline-pcurve-razionale`: one solid with the right volume, with and without `PCURVE`s,
non-rational and rational; a chamfer, a fillet and Press/Pull work). **The writing side of slice B was built on 2026-11-18**
(`bspline-write-dev`): see [the section of the note](nurbs-design.md#slice-b-the-writing-side-what-exists-2026-11-18).
`solidify convert --nurbs[=TOL]` (off by default, a single model) replaces the patches that `nurbs::survey` fits to within TOL by
faces on bicubic B-spline surfaces (`B_SPLINE_SURFACE_WITH_KNOTS`, no `PCURVE`), keeping the straight mesh edges as their
boundary: the plate of the synthetic bump goes from 869 faces and 465 KB to 6 faces and 29 KB. **Since 2026-11-19** (`bspline-fit-dev`)
the edge where a flat face cuts a patch is a B-spline curve in the file, a patch whose surface leaves the facets between the vertices
(checked at 12 points a side, both directions) stays triangles, and `--nurbs` follows the default search (the one by fitting); the
numbers of the seven models are in [the note](nurbs-design.md#the-writer-run-on-the-seven-models-2026-11-19).
**Fusion, 2026-11-18** (the files of milestone M1 of the writing side, `fusion-test/4-m1-bspline`: the plate, the model F and the
Model D, each plain and with `--nurbs`): all six open as one solid, editable, with chamfers and extrusions working; the top of the
plate in the `--nurbs` file is one smooth face. **No file with B-spline curves for the edges (the M2 files of 2026-11-19,
`fusion-test/6-m2-model-f-bspline`) was opened in Fusion yet.**

**What the maintainer's Fusion answers decided** (2026-11-17 and 2026-11-18): the polyline edges are the default (`--no-compact` is the way
back); the B-spline faces are written, with no `PCURVE` (Fusion opens them with and without); the `.stpZ` is closed; solids with a void
open as one body with the cavity (the hollow block, in both orientations; the model C is the exception, below); the `fit` search is the
default (the model F of 1,692 faces opened as one solid). **The model C** (3 solids and 1 void, 1,917 faces in the file, valid in
OpenCASCADE with a closed shell, every edge used twice in opposite directions): in Fusion two of the three bodies are solids and the
largest stays a *surface body* (the browser shows 1,916 faces, one less than the file), and Stitch with 0.01 and 0.1 mm does not change it. It is
**kept as a test model and not chased**: the effort goes to the recognition and the B-spline faces, and the maintainer will try
the model C again with a newer version. **What waits for the maintainer:** the files of 2026-11-19 (`fusion-test/5-fit-default`, the
`fit` default on model G, the model D and the model F; `fusion-test/6-m2-model-f-bspline`, the B-spline curves) and the model C as a
sentinel (its icon and volume, at each milestone). The recognition work (fewer faces) and slice C of the B-spline fitting are the levers
that are in progress or next.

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
  built).** *Level 0 first:* **Help > "Check for updates"** opens the Releases page of the project's repository in the browser; the
  program itself makes no network call. *Then level 1:* a notice at start-up when a newer version exists, **on by default, with no
  question at the first run** (level 0 stays the voluntary check); it carries the version and a link and **nothing else: no download
  and no installation inside the program**; it can be switched off in Settings, and "skip this version" and the time of the last
  check would be remembered in `settings.txt`. Whether the notice also announces pre-releases is **undecided**: the maintainer will
  decide later. It all starts when the repository becomes public, which he will do when a **stable version converts STL to STEP with
  enough reliability, precision and lightness** (his words); until then the page that the Help card opens is a 404 for outsiders.
  **The settings survive an update** because they are in a per-user file and not next to the program (`settings.rs`: Windows
  `%APPDATA%\Solidify\settings.txt`, macOS `~/Library/Application Support/Solidify/settings.txt`, Linux `$XDG_CONFIG_HOME/solidify/settings.txt`
  or `~/.config/solidify/settings.txt`). It stores the look (`theme`), the language, the level of recognition (`surfaces`), the colour
  of the model (`model_colour`, only when chosen) and the recent files (`recent`, at most eight), and **not the unit**. A newer
  version only adds keys, and an older one skips the keys it does not know (`Settings::parse` ignores what it does not
  understand). **A rule for the code: never rename a key and never change what an existing key means; only add keys.** Not tried:
  an older version that saves the file again writes only the keys it knows (`Settings::to_text` writes the five it has), so it
  would lose the new ones (read from the code, not run with two builds). **Not built:** a "portable mode" (a `settings.txt` next to
  the program wins), a few hours of work.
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
  value and the contrast of every pair are in [visual-identity.md](visual-identity.md)): the stage
  is the brand's page gradient, the accent is Ocean Cyan on the dark surfaces and the deeper Ocean
  Ink on the light ones (the brand forbids cyan lines and small text on white), the main button is
  the brand's pill (cyan with Ink text, with a thin Deep Cyan edge on light surfaces) and what is
  selected or highlighted is the accent with the text of the accent. Text that is not on an
  accent fill is drawn in the text colour (links are the exception). Every text and mark is
  measured against what it sits on, by the tests of `theme.rs`, of `widgets.rs` and by an audit of
  ten screens and the queue in both looks (WCAG contrast). Orange is not a brand colour: it marks warnings and
  the back faces of the 3D view. Because the mesh turns into noise when small, `scripts/make_icons.py`
  derives three drawings from the mark (the mark itself, `solidify-medium.svg` and
  `solidify-small.svg`) and renders them, with a headless Edge or Chrome or with `rsvg-convert`, into
  `solidify.ico` (9 sizes: the small drawing up to 48 px, the medium one at 64, the full one from 128)
  and `window-64.rgba`; `make_icns.py` makes the macOS icon. `build.rs` embeds the icon and the
  version information in the .exe with `rc.exe` through the `winresource` build dependency (nothing
  of it ends up in the program; without `rc.exe` the build goes on and only the icon is missing); the
  window icon is set at run time.

## Reporting a problem and sending feedback (the Help menu)

Design, privacy rules, the format of the report and the hand test are in [feedback-design.md](feedback-design.md) (the design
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
  Result<u64>`. **No ZIP64: at most 65,534 entries** (65,535 is the sign of ZIP64 in the end record) and nothing at or over 4 GiB;
  a name has no `..` or `.` part, no empty part, no leading `/`, no `\`, no NUL and no drive letter, and two names that differ only
  by the case of an ASCII letter are refused; an entry is deflated (`miniz_oxide`, level 6) only when that makes it smaller; the UTF-8
  flag is set for a name that is not ASCII; a file is written under a temporary name and renamed, and never over another unless
  asked. It uses the CRC-32 of the reader (made `pub(crate)`), and adds no dependency.
- **Hooks in existing files**: `app.rs` (a field, one call after the stage, the arms of `dialog_done`, a guard that ignores a drop, a file
  from Finder and the macOS shortcuts while the card is open, one line that reads the OpenGL strings once through
  `viewer::gl_strings`), `topbar.rs` (two entries), `dialogs.rs` (the kinds `Bundle` and `ReportModel`), `queue_view.rs` (a few helpers
  made `pub(crate)`), and the 61 texts at the end of `msg.rs` and of the 17 language files.
- **The receiving side**: `.github/ISSUE_TEMPLATE/` (two templates and `config.yml` with `blank_issues_enabled: true`, because the
  address of the window is a blank issue with a text) and `scripts/collect_feedback.py`, which reads the issues and writes a CSV and a
  Markdown digest (see [Building from source](building.md#collecting-the-reports-feedback)).
- **Not verified**: the card on any screen; the browser and the clipboard on any desktop; what GitHub does with the address for a
  signed-in person and with a real attachment; the four `reg` queries, `cmd /d /c ver`, `sw_vers`, `sysctl`, `CREATE_NO_WINDOW` and
  `build.rs` on Windows or macOS; the translations. Measured by a reviewer against a public repository: what GitHub does with an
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
[model-colour-design.md](model-colour-design.md). **Never seen on a screen**; the plain shader draws every colour on Mesa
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
([Linux](linux-port-study.md), [macOS](macos-port-study.md)) hold the reasoning, the risks, the lists of
hand tests and a table of what was not verified.

Linux and the BSDs (`session.rs` starts the window, the rest is rules that are tested on every system):

- **`backend.rs`**: `winit` 0.30 has no file drop on its Wayland back end, so a session that has both
  `WAYLAND_DISPLAY` and `DISPLAY` gets the window on X11 under Wayland, and native Wayland only when there
  is no X11 or `SOLIDIFY_BACKEND=wayland` says so. The libraries of X11, Wayland, OpenGL and D-Bus are
  opened at run time, so building needs no development package and the test binary links only to glibc.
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
  after ours at launch is not known ([macOS study](macos-port-study.md#34-files-into-the-program-drop-finder-the-dock-open)).
- The Dock icon is not replaced by the 64-pixel one eframe sets (inside an `.app` the window is given no
  icon: `inside_app_bundle` is a path check); Cmd+O, Cmd+W and Cmd+M are `App::mac_shortcuts`; the entry
  "Show in folder" is "Reveal in Finder" (`reveal::menu_label`, a text in each language); a Mac with no
  multisampled pixel format starts the program again without it (`retry::plan_mac`).
- **The bundle**: `Info.plist.in` (identifier `org.solidify.solidify`, macOS 11 as the minimum because `rfd`
  uses the UniformTypeIdentifiers framework, a document type for each input format, role Viewer and rank
  Alternate), `solidify.icns` (`scripts/make_icns.py`), `scripts/make_macos_bundle.py` and
  `scripts/package-macos.sh` (both architectures, `lipo`, an ad hoc signature, `ditto`). The signature is
  ad hoc and the package is not notarised because the project has no Apple Developer account, so a
  downloaded copy needs the user to allow it once. `objc2`, `objc2-app-kit` and `objc2-foundation` become
  direct dependencies of the macOS build; they were in the tree already.

Not run, in short: the window on any desktop or Mac, the dialogs with a real portal, OpenGL on any real or
software driver, the restarts, "Show in folder" with a file manager, the Adwaita frame, XWayland, the Apple
events, `package-linux.sh` and `package-macos.sh` to the end with the real tools (the macOS one was run with stand-ins), a release build of either, and every
translation of the new notes (machine-made, never read by a native speaker).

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

### M2 - planar faces (done)

Implemented in `planar.rs` (regions) and `brep.rs` (faces); `step/writer.rs`
writes what they produce. How it works, with what turned out differently from the
first design:

1. **Planar regions** (`planar::grow`). Region growing over triangle adjacency,
   from the largest triangle not yet taken (its normal is the most reliable). A
   neighbour joins when its three corners are within a tolerance of the plane
   fitted so far, and it is not folded back on the region (judged by its normal
   only when the triangle is not a sliver, whose normal is mostly noise). The plane
   is the least-squares fit over the *area* of the triangles (second moments and an
   eigenvector of a 3x3 matrix, Jacobi), refitted as the region grows and swept
   again with the final plane; the corners are then checked once more and a
   triangle that does not fit is released. A region of one triangle is not a
   region. The first design also tested the angle between normals; the distance
   test alone proved more robust, since the distance of a corner does not depend on
   the shape of the triangle.
2. **The tolerance** is four units in the last place of the largest coordinate: a
   vertex rounded to `f32` is off its plane by at most about `1e-7` of that
   coordinate, so four units leave a margin of two, and no more. It started at 16
   units; on a rounded block far from the origin that was wide enough to swallow
   the first facet of a fillet (0.0037 off the plane with 0.0048 allowed), moving a
   corner by 0.0015, more than the noise of the data. It is capped at a thousandth
   of the model's size: a part much smaller than its distance from the origin has
   coordinates too coarse to recognise any plane, and nothing is merged.
3. **Round values.** A fitted plane whose coefficients are the `f32` rounding of a
   round decimal (an offset of `25.399999618530273`) is snapped to that decimal.
4. **Edges.** A mesh edge separates two faces when its triangles belong to
   different regions. Vertices where three or more faces meet, or that touch a
   triangle outside any region, are *nodes*. The boundary edges between nodes form
   chains; each chain is cut Douglas-Peucker style wherever it stops being
   straight within the tolerance (or turns back), and every piece becomes one
   `EDGE_CURVE` on a `LINE`. The vertices in the middle of a piece disappear.
   Around a triangle that is not in a region every edge stays a mesh edge.
5. **Loops with holes.** The boundary of a region is walked half-edge by
   half-edge, turning round each vertex through the triangles of the region, which
   keeps a region that touches itself at a vertex apart. The loop that turns with
   the plane's normal is the outer one; the others are holes.
6. **Exact geometry.** Every node is moved onto the planes that meet there: the
   least-squares solution of its planes' equations (damped so that planes that do
   not meet in a point leave the movement along their line alone, and never moving
   it further than eight tolerances). With three planes that is their
   intersection; a vertex of a face next to free triangles is projected onto it.
   A vertex shared by four or more planes (the vertex of a quad mesh on a sphere)
   cannot lie on all of them to better than the noise; the file declares that
   deviation as its uncertainty.
7. **Hybrid output and the safety net.** Triangles outside any region are faces of
   their own in the same solid. A region whose loops are not one outer loop plus
   holes (two outer loops, a loop with fewer than three edges, a vertex used
   twice, no area), or whose edge collapses after the move, goes back to
   triangles and the construction is repeated (up to six rounds, then everything
   is triangles), so the result is always a valid solid.

Faces appear in the order of their first triangle, so a mesh with no flat area
gives exactly the M1 file.

**Checked** (OpenCASCADE, `scripts/make_parts.py` and `verify_step.py`): CAD-like
parts tessellated by OpenCASCADE itself, valid in every case, volume and area equal
to the STL to between `1e-16` and `3e-9`, and the planar faces of the original
found again: a bracket (7 planar faces: top and bottom with holes, four walls, the
boss; the holes, bore and corners are cylinders, still triangles), blocks (21 faces
= the original after merging coplanar neighbours), a gear (all 50 planar faces,
the bore as triangles), a plate with 64 holes (two faces with 64 inner loops), a
rounded block with coordinates up to 4331 (6 planar faces). Also valid: a noisy,
scan-like sphere (nothing merges, as it should), a sphere of 40,000 triangles
(20,000 faces) and a slab rotated about two axes. The unit tests build a cube
(6 faces, 12 edges, 8 vertices), an L-bracket (8 faces), a plate with a hole
(a face with an inner loop, genus 1), two cubes touching at a corner, and a region
that has to go back to triangles.

**Limits.** Only planes: a cylinder is a ring of small planar faces until M3.1
(and with `--planar`). A face is recognised only if it is flat within the
tolerance, so a very coarse or a noisy source (an ASCII STL written with few
digits, a scan) merges little; the fallback is always the triangles, never a wrong
face. A hole whose outline touches the outline of the face at a vertex is not a
clean loop and stays as triangles. Opened in Autodesk Fusion by the maintainer
with models of their own: imported correctly.

### M3.1 - cylinders (done)

Implemented in `cylinder.rs` (finding them), `brep.rs` (faces and circles) and
`step/writer.rs`. The bracket of `scripts/make_parts.py` shows the problem: each
fillet is a strip of 32 long thin flat facets, each hole a ring of 126. How it
works, with what turned out differently from the first design:

1. **Where to look.** Not in the triangles: in the planar regions of M2. A facet of
   a tessellated cylinder is a long thin quad, which M2 already made one region;
   regions have a plane, an area and straight boundary edges, so a "link" between
   two regions is cheap to test: they share a chain of edges that is one straight
   segment (the line of the cylinder), and the angle between the two normals is
   small (at most 30 degrees).
2. **Growing a group.** From a seed region and one of its links, the first two
   facets give an axis (the direction of the shared edge) and, projected along it,
   a circle through their corners (algebraic fit, then Gauss-Newton on the true
   distances). A neighbour joins over a link parallel to the axis if its corners
   lie within three tolerances of the cylinder fitted so far and the two facets
   turn by what two chords of that circle turn by (the angle between two sides of
   a polygon inscribed in a circle is half the sum of the angles they subtend, so
   a wide wall beside two narrow facets, which would fit a huge circle, is
   rejected). The fit is repeated as the group doubles, and at the end corners
   farther than one and a half tolerances are dropped, keeping what is still
   connected to the seed.
3. **Seeds, narrowest first.** The seeds are taken in order of the width of their
   facet. A wall 72 mm wide next to two fillet facets of 0.3 mm fits a circle of
   radius 1,470 through the corners, and when it was a seed it ate the fillet: the
   first version recognised four bogus cylinders and lost the four real ones.
   Narrow facets first means the fillets are taken before the walls are tried, and
   the widths in a group must lie within a factor of three of their median.
4. **When a group is a cylinder.** A closed ring has every facet touching exactly
   two others of the group and needs eight facets (fewer is as likely a prism); an
   arc needs three. The normals must all point away from the axis or all towards it
   (and agree with the sign of the edges), and the group must end against planes
   perpendicular to the axis, or parallel to it (a tangent plane), at exactly two
   heights: anything else around it, a free triangle, another cylinder or a tilted
   plane (an ellipse), rejects the group.
5. **Not grown twice.** A strip that was grown and rejected marks the links of its
   facets that run along its axis, and no seed tries them again. A sphere is
   near-cylindrical everywhere within the tolerance of a fine mesh, and without
   this a sphere of 160,000 triangles took 33 s (a quadratic search), against 3 s.
6. **Round numbers.** The axis along a coordinate axis is written exactly; the
   radius and, for an axis along a coordinate axis, the centre are rounded to the
   shortest decimal within an eighth of the tolerance. An arc leaves its centre and
   radius correlated (the centre can slide along the bisector while the radius
   follows), so its margin is half the tolerance: the fillets of the bracket came
   out as 3.99999 with the first.
7. **Faces and edges** (`brep.rs`). The boundary between a cylinder and a plane
   perpendicular to its axis is a **circle**, cut at the intersection of the
   plane and the axis (its centre), run counter-clockwise about the axis; when it
   closes on itself it is a whole circle from one vertex to itself, with a vertex
   added at angle 0 if no corner of the mesh lies there. The boundary with a plane
   parallel to the axis (a tangent plane) is a **line**. A cylinder that goes all
   round is one loop with its seam used twice; a partial one is four edges (arc,
   line, arc, line). The surface normal points away from the axis, so a hole has
   `same_sense` false.
8. **Corners.** A corner where a cylinder meets planes is moved onto all of them,
   as in M2, with the distance to the cylinder as one more equation.
9. **Safety net.** A cylinder whose loops cannot be built, or whose corners cannot
   be placed, is given back to its original planar regions and the construction is
   repeated, as for a plane: the output is always a valid solid.

**Checked** (OpenCASCADE, `scripts/make_parts.py` and `verify_step.py`, valid in
every case, volume and area within 9e-5): the bracket (7 planes and 10 cylinders:
four fillets r=4 with centres exactly at (4,4), (4,46), (76,4), (76,46), four holes
r=3.2, a bore r=5, a boss r=9), the plate with 64 holes (6 + 64), the gear (50 + 1:
the teeth stay flat, the bore is a cylinder), the offset block far from the origin
(6 + 4), a bracket turned about a skew axis (the same 17 faces with radii 4, 3.2, 9
and 5, no face parallel to a coordinate plane), and a shaft with a sideways hole,
where the thin cylinder meets another cylinder and stayed flat faces (valid solid,
the other cylinders found; M5 step 1, below, finds this one too). The unit tests cover a pin, a hole, a rounded corner, a
tilted axis, noise, a sphere (no cylinder), a pin with a lifted rim corner (not a
cylinder), the file of each (read back by the independent reader, volume from the
cylinder itself) and the command line.

**Limits.** A cylinder that meets another cylinder or a tilted plane (a hole drilled
across a shaft) stays as flat faces: its boundary would be a saddle curve, which M3.3
or later has to describe. A cylinder that ends against facets that are no band is
refused. An arc of fewer than three facets stays flat. A very coarse tessellation (a
ring of fewer than 8 facets) is taken for a prism. Models from scans have no exact
cylinder to find. Opened in Autodesk Fusion by the maintainer with the sample parts:
imported correctly (2026-11-12).

### M3.2 - cones, tori and spheres round circles (done)

Implemented in `curved.rs` (the surfaces), `bands.rs` (finding them), `shapes.rs`
(deciding), with `brep.rs` and `step/writer.rs` building and writing them. The
bracket-like parts of M3.1 had every chamfer and fillet round a circular edge as
thousands of facets, and a boss with a chamfered rim was not even a cylinder (its
end was no plane). How it works, and what turned out differently:

1. **Not in the regions.** The facets of a torus are coplanar in pairs, so
   `planar::grow` already made regions of them; those of a cone or a sphere are
   single triangles that no region contains (OpenCASCADE's chamfer is a strip of
   triangles between circles of different numbers of points). The first version
   marched over regions and found no cone: everything works on *units*, which are
   regions and loose triangles alike, and the rings and neighbours are told by
   triangle.
2. **Marching from a circle that is known** (`bands::march`). The seeds are the closed
   circular boundaries of flat faces with at least 8 corners (a fit of a circle in the
   plane of the face, within three tolerances) and the end rings of the cylinder
   candidates. The circle gives the axis, which is not searched for: it is the normal
   of the plane, or the axis of the cylinder. Every corner of every unit across it is
   a point `(distance from the axis, height)`; a unit joins when the points stay on
   one curve, a line (found as a total least squares fit) else a circle (algebraic
   fit, then Gauss-Newton). A flat face perpendicular to the axis never joins. A
   circle needs 5 distinct points, 3 to define it and 2 to prove it: any three points
   are on a circle, and the first version took a flat face for a bend.
3. **What the curve is.** A line slanted between half a degree and 85 degrees from the
   axis is a cone (a flatter one is a cylinder, which the other finder has already
   taken, a steeper one a plane); a circle whose centre is on the axis is a sphere, one
   off it, on the side of the points, a torus. Every corner must then be within one and
   a half tolerances of the surface and all the facets must face the same side of it
   (this gives `concave`, as for a cylinder).
4. **Exact numbers.** The radii, the centre and the axis go to round decimals, as for a
   cylinder; a cone is built from its two end rings, with their radii and heights
   rounded, and not from the fitted line: the line was a few parts in 10^9 off and the
   volume of a chamfer was not exact. The axis of a torus or a sphere is given the
   canonical sign, so that surfaces round the same line start their circles from the
   same direction.
5. **Candidates and the verdict** (`shapes::resolve`). A circle is the edge of exactly
   two faces, so a cylinder that ends against a ring of facets is a face only if that
   ring is, and a band whose far ring meets facets that are nothing is not one. Every
   candidate lists the triangles across each of its rings that are not a flat face
   perpendicular to the axis; it is kept if each of those belongs to a candidate that
   is kept, and the rest go back to flat regions. A band's far ring is a seed in its
   turn: a chamfer, a fillet and a bore follow each other round one axis.
6. **Faces** (`brep.rs`). The circle between two surfaces round one axis is measured on
   the corners of the chain (they lie on both) and made exact where a neighbour says
   so; a surface that goes all round is two circles and a seam, which is a line on a
   cone and an arc of the profile on a torus or a sphere (the arc is the one that
   contains the facet farthest from both circles: choosing it by one of the first
   facets, which lies on a circle, gave faces of 270 degrees); a dome or a cone to its
   apex is a single circle. How far the circles are from the surfaces on their two
   sides is measured and counted in the uncertainty of the file, like the corners.

**Checked** (OpenCASCADE, valid in every case): a plate with a countersunk bore and a
boss with a chamfered rim, 2,426 triangles: 7 planes, 2 cylinders and 3 cones of 45
degrees, volume 1.2e-5 and area 1.4e-6 from the STL (1,535 faces before); a boss with a
rounded base and rim and a rounded bore, 25,216 triangles: 7 + 2 cylinders + 3 tori
(R 13 r 3, R 8 r 2, R 7.5 r 1.5), volume 2.9e-5 (12,355 faces before); a pin with a dome:
a sphere of radius 6 and the cylinder under it. Every earlier part gives what it gave.
The unit tests build solids of revolution (`testutil::revolution`) with a chamfer, a
countersink, a rounded rim, a rounded base and a dome, check the surfaces found and
their numbers, the faces, edges and loops, the files read back by the independent
reader (the volume of each against its closed form, which also proves the arcs and
the senses), a wobbling ring that is no surface (everything stays flat), and a fine
sphere (nothing to start from).

**Limits.** M3.2 found whole rings only; M3.3 lifts that. A ring whose axis is not the one
of the circle the march starts from is not found. A cone or a torus not next to a circular
edge, a flat face or a cylinder that is recognised, is not found either. Opened in Autodesk
Fusion by the maintainer with the sample parts, the rounded and chamfered plates, the
rounded box and the plate with every feature among them: imported correctly (2026-11-12).

### M3.3 - parts of rings (done)

A plate with rounded corners whose top edge is rounded or chamfered, and a box with every
edge rounded, are the CAD parts that M3.2 left flat: a quarter of a torus or of a cone at
each corner, a sphere in each corner of the box. Everything the part has was already
found except those pieces, and without them its cylinders had nothing to end against.

1. **The edges of a band are no longer only rings** (`cylinder::boundary` with `Edges`).
   Besides circles about the axis (chords at one height) a cylinder may have tangent lines
   against a plane parallel to its axis; a cone or a torus that is only part of a ring has
   chords along its profile, in a plane through the axis, where it meets the strip along the
   side; a patch of a sphere is bounded by arcs about different axes and may have anything.
   The triangles across those edges are the *sides* of the candidate. A flat face tangent to
   a cone along a straight line of it (the chamfer along an edge) is no reason to refuse it.
2. **The verdict looks at the sides too** (`shapes::resolve`): a candidate stays if what is
   across its rings and its sides is a flat face or a candidate that stays.
3. **Biggest circle first.** A torus marched from the end of the strip along a side (a
   circle of radius 2) gets a column of facets that happens to lie on a circle about that
   axis, as a bogus sphere of 12 facets, and the torus marched from the corner of the plate
   (radius 6) is left short and dies with its neighbours. A band marched round its own axis
   takes all its facets: the seeds go by decreasing radius. A band must also have corners at
   three angles about its axis.
4. **Faces and edges** (`brep.rs`). The circle between two surfaces is a ring about the axis
   of the one that has a meaningful axis (a cylinder first, then a cone or a torus, a sphere
   last), so the torus meets the strip along a side in a circle about the axis of the strip;
   a plane tangent to a cone is a line; a chain that is not one circle (all its corners at
   one height and one distance from the axis) gives both surfaces up. The corners where
   three surfaces meet are placed on all of them, as for the arcs of M3.1. The radii of a
   patch are rounded with the wider margin of an arc.
5. **Verification.** `step/testkit.rs` finds the volume of a patch of a sphere from the loop
   that bounds it (Green's theorem in angle and latitude about an axis with no pole in the
   patch), and a torus or cone that is part of a ring needs no more than its pair of arcs.
   The unit tests build a slab with a rounded or chamfered top edge and a box with every
   edge rounded (`testutil::slab_with_top_edge`, `rounded_box`) and check the surfaces, the
   topology (26 faces, 48 edges and 24 corners for the box, genus 0) and each volume against
   its closed form to 1e-9 (1e-6 for the box).

**Checked** (OpenCASCADE, valid in every case, volume and area within 8e-5): a plate with a
chamfered top edge (10 planes, 4 cylinders, 4 cones of 45 degrees), one with a rounded top
edge (6, 8, 4 tori of R 4 r 2), a box with every edge rounded (6, 12, 8 spheres of r 4: 26
faces, 9,062 before), the dome part complete (7 planes, 13 cylinders, 9 spheres: 29 faces,
9,049 before), a plate with a chamfered top edge, a boss with a rounded foot and four
countersunk holes (11 planes, 9 cylinders, 8 cones and a torus), and every earlier part
unchanged.

**Limits.** What is left as flat faces, in a valid solid: two curved surfaces that meet along
a curve that is no circle or line (a hole drilled across a shaft: the edge is a saddle
curve, which STEP wants as a B-spline with the pcurves a CAD system needs), free-form
surfaces, and bands next to nothing recognised. They are for M5, with the NURBS patches.

### M3.4 - chamfers that meet at a miter and bores of zigzag triangles (done)

Implemented in `cylinder.rs` (`Edges::Cone`), `bands.rs` (`circular_runs`, the zigzag cylinder),
`brep.rs` (`classify`, `cone_lines`) and `testutil.rs`. It came from a clip of 2,092 triangles: a
body of a single extrusion with 0.2 mm chamfers on every edge and two C-shaped bores, which
M3.3 left as 1,130 faces with 46% of its triangles loose, for three reasons.

1. **A cone against a plane that cuts it.** The chamfer along an arc is a cone; the chamfer of
   the straight wall that turns away from it is a plane at 45 degrees; the two meet along
   the intersection of a cone and a plane that is neither tangent to it nor perpendicular to its
   axis, which is a conic. `cylinder::boundary` had edges for rings (circles about the axis), for
   tangent lines and for chords of the profile, and refused this one, so the cone was dropped,
   and with it the cylinder next to it, whose ring the cone was across from (`shapes::resolve`
   keeps a candidate only if what lies across its rings is a flat face or a candidate that
   stays). `Edges::Cone` lets a cone end against a flat region along any straight edge, and the
   flat face across is no reason to refuse it. `classify` writes the edge as a chain of straight
   segments, the chords the mesh has for the conic, and `cone_lines` remembers them: the middle
   of each is measured against the cone and the plane and counted in `deviation`, so the
   uncertainty the file declares covers it.
2. **Arcs as seeds.** The march of `bands.rs` starts from a circle that is known: the closed
   circular boundary of a flat face with at least 8 corners, or the end ring of a cylinder. A
   C-shaped bore or a rounded corner has an arc and no closed circle. `circular_runs` finds
   the arcs in the closed outline of a flat face: at least 8 consecutive corners within 3
   tolerances of one circle, turning the same way by at most 30 degrees each and by 15 in all,
   taken greedily from the corner where the outline turns most (linear work, with a budget). The
   circles of `circle_seeds` are those and the whole ones.
3. **Zigzag.** Some exporters write a cylinder as a strip of triangles that zigzag between
   rings of points at different angles: no two are coplanar, so `cylinder.rs` has no flat region
   to link. The march works on loose triangles already, and only lacked a name for what it
   finds: a profile that is a line parallel to the axis (under 0.5 degree) is a cylinder when
   every unit takes at most 30 degrees about the axis (`small_facets`: eight corners on a circle
   are the walls of an octagonal prism, a decagonal one is a prism too, and neither is a
   cylinder), ends at exactly two rings and against flat faces parallel to its axis, takes the
   origin and the round numbers of `cylinder::finish`, and gets the wider margin of an arc.

4. **Bores meshed in strips of different kinds** (second round, from a taller part of the same
   series, whose bore of 2 mm radius stayed as 408 triangles). The wall has rows of nodes
   between its ends: zigzag triangles at each end, flat facets between them. Four things had
   to change.
   - *A second march* (`bands.rs::march`). The march from the arc of a chamfer takes the
     chamfer and the first strip of the wall: three points of the profile, which are a
     "circle" whenever they are not on a line, and the next strip adds a fourth that is not on
     it. It ends with a circle of fewer than `MIN_CIRCLE_POINTS` points, which is neither a
     torus nor a sphere, and the cone is lost with the bore. When a march ends so, it is made
     again with straight profiles only (`lines_only`), which takes the chamfer alone; the units
     of the first pass are marked as explored, and are freed when the second one succeeds, so
     that the march from the far ring of the cone can take the wall.
   - *`Edges::Strip`* (`cylinder.rs::boundary`). A cylinder found by the march may end against a
     flat face parallel to its axis along any edge. `Band` accepted only edges along the
     profile, and the slot that opens a bore meets a zigzag wall along an edge that runs a
     little slantwise (the rows of nodes are not at the same angles on its two sides).
   - *A chain on a circle is no free-form wall* (`extrusion.rs::on_a_circle`). The strip of
     flat facets between the zigzag strips was a smooth chain of chords: a B-spline wall of
     M5.1, taken before the march, which left the bore as three faces of two kinds.
   - *One face for one surface* (`shapes.rs::merge_cylinders`, after `resolve`). Cylinders with
     the same axis, radius and side, one of which has the other across a ring, become one: the
     rings between the strips are no edges of the part. Only a ring that is shared counts, so
     two bores on one axis that a groove separates stay two.

**Checked** (OpenCASCADE): the clip is 60 faces (39 planar, 7 cylindrical, 14 conical, no triangle
left), 150 edges and 92 vertices, converted in a third of a second, a valid solid whose volume is
1.2e-4 from the mesh's and whose area is 1.3e-4; the 14 parts, plain and turned, give what they
gave. The unit tests build a sector with a chamfered top edge (planes along the straight sides,
a cone along the arc whose facets zigzag between two rows of points, miters at its ends) and check
the faces, the topology (closed, genus 0), the deviation, and the volume of the file read
back by the independent reader to 1e-7; each rule fails a test when it is taken out.

**Checked, second round** (OpenCASCADE): the taller part goes from 525 faces to 68 (47 planar, 7
cylindrical, 14 conical, no triangle left): a valid solid whose volume is 3.4e-4 from the mesh's and
whose area is 2.1e-4. The clip, the other part of the series (76 faces) and the 14 parts, plain and
turned, and the oval (60 conversions) are as they were. The unit tests build a plate with a
chamfered round hole whose wall has 1 to 4 strips (`testutil::chamfered_zigzag_holed_prism`: zigzag
at the ends, flat facets between) and expect two cones and one cylinder of radius 2, 9 faces and
genus 1; each rule fails a test when it is taken out, except `Edges::Strip`, which only the real
part exercises. What the checks of the clip could not say: a triangle is a planar face too, so
"planar faces" never meant "no triangles"; the face list of the file (`faces` with 3-edge loops)
says it.

**Limits.** A cone that ends against a plane is found only if the plane is there (without a flat
face across the miter the cone is not recognised). The miters were chords until M5.2.

### M4 - the deviation and the alignment (done)

Implemented in `brep.rs` (the report), `regular.rs` (the alignment), `curved.rs`
(turning a surface) and `planar.rs` (a fix found on the way). M4 snaps what the
original design most likely had (parallel and perpendicular planes, coaxial axes,
equal radii, round numbers within tolerance) and reports the largest and mean distance
between the STL's vertices and the result.

**M4.1 - the deviation.** `vertex_distances` measures, for every vertex of the mesh, how
far it is from what the result has in its place: a vertex that became a corner is
measured to that corner (where it was moved, up to eight tolerances), any other vertex
to the surfaces of the faces it is a corner of (the largest of them), and a vertex that
only touches single triangles is where it was, apart from the rounding of its numbers to
their shortest decimals (a cube of 25.4 is 3.8e-7 per axis from its vertices, 6.6e-7
at a corner). The largest and the mean over all the vertices go into `Brep`,
`StepStats` and `ExportReport` (`max_deviation`, `mean_deviation`); the command line
prints them after the *Wrote* line and the window on the result card, with
`format_distance` (three significant digits). What it is not: only vertices are
measured. The chord of a tessellated cylinder cuts inside the true surface between its
corners (a facet of 0.05 radian on a radius of 4 by 1.2e-3), and that gap belongs to
the mesh, not to the result, which has the cylinder itself. What it tells: for a mesh
of CAD faces the rounding of its numbers (the largest is 3.7e-6 for coordinates around
20, from 2e-5 to 3e-4 for parts about 100 mm from the origin, and the mean is 3.6e-4 at
4,500 mm, which is half a unit of the last digit of an `f32` there); for a rough mesh,
how far the planes and cylinders that were fitted are from it. The largest figure is
often a corner where a fillet runs off a face tangentially: it is determined only along
the tangent, so it can slide up to eight tolerances (2.5e-4 on a turned plate with a
rounded top edge whose mean is 1.3e-6, 1.3e-2 on the block 4,500 mm from the origin):
the report shows it, and the mean says how the rest of the model is. **What it is not** (measured by the
review against the distance from every vertex to the written shape in OpenCASCADE): a node is measured to the corner
it was moved to, and a corner may slide along the faces it lies in, so on a part turned about a skew axis the number
is 5 to 57 times the distance (the `offset` part turned 0.0128 mm against 2.2e-4, the turned bracket 2.4e-5 against
4.7e-6), and where saddle B-spline edges exist (a cylinder cut by another cylinder) it is 0.3 to 0.5 times the distance
(`slanted` 1.2e-6 against 3.3e-6), because the surfaces are measured as if unbounded and not the B-spline edges. For an
axis-aligned part the two agree. The line printed by the command line, "distance from the vertices of the STL to the
result", is therefore only approximately what it says.

**M4.2 - the alignment.** After `shapes::find`, `regular::align` goes over the planes
and curved surfaces that are still faces (a facet that a cylinder took over is not).

1. **What may change.** A face may end up this far from its surface: the tolerance of the
   mesh (four units in the last place of the largest coordinate), or 1.05 times what it
   already was if that is more. That is the distance that decided it was flat or round,
   and the noise of the numbers is a fraction of it (a vertex is off by half a unit of the
   last digit, the tolerance is eight of them), so nothing moves further than the noise,
   and a slope of 2 mm in a thousand is not touched (tested). Every change is checked on
   the corners of the face (`deviation_of_plane`, `deviation_of_surface`) and refused if
   it fails: the face keeps what it was fitted to. A direction is turned by at most 5e-3
   radians (and by less than the limit over the reach of the face).
2. **Directions.** The normal of a plane and the axis of a cylinder, a cone or a torus are
   directions (a sphere has no axis). They are taken heaviest first, by area (a large face
   has the best normal), against what is settled: first the three axes of the coordinate
   system, then the directions of the faces before it. One that is parallel to a settled
   one takes it exactly (found through a hash of the cell of the direction, in both
   signs, so that the work does not grow with the number of directions: a sphere of
   910 thousand unrelated planes takes 2 s). Otherwise it is made perpendicular to the
   settled ones it is perpendicular to (Gram-Schmidt over the 32 heaviest, skipping one
   that is not perpendicular to those already used; all of them if the face allows it,
   else only the heaviest) and settles itself for the lighter faces. The offset of a plane
   is recomputed from the centre of its area and rounded to its decimal if it is one.
3. **Lines.** Surfaces whose axis is the same direction are on one line if they cross a
   plane perpendicular to it within the limit of each other (found through a hash of the
   crossing point): the lighter one is moved onto the heavier one's line, only if its
   corners allow it. A surface that starts a line has its origin rounded to the decimal of
   the design when the axis is along a coordinate axis.
4. **Radii.** The radius of a cylinder, the tube of a torus and the radius of a sphere that
   are the same number within the limit form a class. The class gets the mean of its radii
   weighted by area (each carries the noise of its own corners, the mean has less), at a
   round decimal if the mean is near one; a member whose corners would not allow it keeps
   its own. (The heaviest member's value was tried first: a fillet of 25.4/6 came out 1.3e-5
   off, which is the noise of one arc.)

`FaceMode::Aligned` is the new default (`StepOptions::align`, `Solid::brep`);
`FaceMode::Analytic` is the same without the alignment. The command line has `--shapes`,
the window the choice *Recognise shapes* (`surfaces = shapes-only`).

**What turning the parts showed.** The alignment was made for parts that lie in any
position, and `scripts/make_parts.py` gained `part+turned` (about a skew axis, moved) to
try it. The first run left the `domed` part, turned, as 8,964 faces instead of 29. The
tolerance of the mesh is four units in the last place of its *largest coordinate*, so it
grows with the distance of the model from the origin, from 3.8e-5 to 4.7e-5 here. Where a
fillet runs off a face tangentially, the tessellation has a sliver whose far corner is off
the plane of the facet by the geometry, 4.3e-5, and from that tolerance on it was inside
and joined the facet. The facet then had a corner on another surface (the other vertices
were at 1e-6), was no facet of a cylinder, the strip broke in two, and the verdict of
`shapes::resolve` took the whole corner with it. `planar::grow` now holds a triangle of
less than 5% of its region's area to half the tolerance (`SLIVER_AREA`, `SLIVER_DISTANCE`):
it has hardly any say in where the plane lies, and the noise of a flat face is a fraction
of the tolerance. Released, it is a free triangle, which the search for spheres and cones
works with. The same strip in a part along the axes (tolerance 3.8e-5, below the 4.3e-5)
had never shown the fault; the only other change is two more triangle faces in the shaft
part, which is flat there by design.

**Checked.** All 14 parts of `make_parts.py`, plain and turned and moved, converted with
and without the alignment (`--shapes`) and read by OpenCASCADE (`verify_step.py`): 56
conversions, every one a valid solid with the same faces, the same number of each kind of
surface and volume and area as before (the shaft aside, see above). The worst departure
from parallel or perpendicular among the normals of the planes and the axes of the curved
faces (`verify_step.py --aligned`, from the cross product, since `sqrt(1 - dot^2)` cannot
see below 1.5e-8) went, on the turned parts, from `1e-7` to `4e-13` (a bracket: 17
distinct directions, 6 after), `8e-6` to `2e-13` for a block 4,500 mm from the origin
(10 directions, 6 after), and is `1e-12` at most: the twelve decimals of the file. The
unit tests turn a plate with a hole, a stepped pin and a box with rounded edges by an
arbitrary rotation, round the numbers to `f32` and check the faces to `1e-14` (the box:
20 surfaces, one radius), a radius with no short decimal (25.4/6), a model along the axes
(nothing is touched), a real slope, a fine sphere (quick), and write a turned plate as
STEP, which the strict reader of the tests accepts only once it is aligned (without it,
the circle where the hole meets the plate is not in the plane of the plate to 1e-9). Taking
out the perpendicular, line or radius step makes tests fail.

**Limits.** Angles other than a right angle and a straight one are not snapped (a 45
degree chamfer plane takes the direction of the others of its kind, but is not set at
exactly 45 degrees to its neighbours), nor are equal distances between parallel faces or
other relations between heights. A surface that the alignment would take further than the
limit from its corners keeps its fit (an arc with few facets, a noisy mesh). The surfaces
that a failed construction gives back to flat faces keep their own planes. Not yet opened
in Autodesk Fusion.

### M5.1 - free-form walls and B-spline edges (done)

Implemented in `spline.rs` (the curves), `extrusion.rs` (finding the walls), `curved.rs`
(`Curved::Extrusion`), `brep.rs` (the edges and faces), `step/writer.rs` and
`step/testkit.rs`. A part that is an outline extruded has walls of facets that follow a
curve; the cylinders of M3.1 are the walls whose curve is a circle, and this is the rest.

1. **Curves** (`spline.rs`). `BSpline::interpolate` passes a clamped cubic B-spline through a
   chain of points: parameters by chord length, the knots the averages of three parameters
   (the interpolation of Piegl and Tiller with end derivatives), end tangents from the
   parabola through the first and last three points (equal at both ends of a chain that
   closes, so the seam has no kink), and a banded system solved without pivoting (a chain of
   20,000 points takes a fraction of a second). Evaluation (de Boor), the derivative (a
   spline of degree 2), the nearest point (samples, then a golden-section search), the
   translated curve and the knots with their multiplicities as STEP lists them. Points a
   step of 0.1 radian apart on a circle are followed to 2e-5 of a radius of 4, where the
   chords are off by 1.2e-3.
2. **Finding the walls** (`extrusion::candidates`), after the cylinders (which mark their
   regions taken) and before the bands. A group grows over the links between planar regions
   whose edge is parallel to the axis (as for a cylinder) and whose normals differ by at most 20
   degrees; the chain is then looked at as a set of *chords*. A facet seen along the axis is a
   chord (its corners lie on a line, and the ends are the corners of the outline), because an
   exporter may put nodes along a vertical edge at any height, so that several facets stand on
   one chord and a facet touches a neighbour along a part of its edge. The chords make one
   chain, a path (two corners with one chord) or a ring (none). The tests, cheapest first so
   that the columns of a fine sphere (chains of facets with parallel edges, between two
   meridians) cost one look each: the group ends at exactly two heights with only planes
   parallel to the axis beside it (`cylinder::boundary` with `Edges::Wall`: the rings need not
   be circles), every facet stands on its chord and they all face the same way, and the chain is smooth
   (`is_smooth`: each corner within the noise, or 0.3 of its bend, of where a cubic through the two
   neighbours on either side puts it, distances measured along the chain). The curve is only
   fitted to what passes. A wall is `Curved::Extrusion`: the B-spline in the plane of its lower
   end, the axis, and whether the normal of the face goes against that of the surface (the
   tangent of the curve crossed with the axis). `Curved` is no longer `Copy`: the curve is
   shared (`Arc`).
3. **Edges and faces** (`brep.rs`). `Boundary::Profile` (a wall against a plane perpendicular to
   its axis) turns the chain of the ring into `Curve::Spline`: a curve through its corners taken
   onto the plane, so that the height is exact. A ring that goes all round starts where the
   profile starts and goes the way it goes, so that the rings at the two ends start one above the
   other and the seam is a line along the axis, as for a cylinder. A wall meets a plane
   parallel to its axis, or another surface with a parallel axis, along a line (`Boundary::Line`);
   anything else gives the wall up. How far the curves are from the surfaces on their two sides
   is measured and counted in the uncertainty of the file, like the circles.
4. **STEP** (`step/writer.rs`): `B_SPLINE_CURVE_WITH_KNOTS` for the edges (a `CARTESIAN_POINT` for
   each control point) and `SURFACE_OF_LINEAR_EXTRUSION` for the walls, whose swept curve is the
   profile and whose axis is a `VECTOR`. The counts are `extruded_faces` (the command line says
   *free-form*; the window's *Curved faces* includes them).
5. **The independent reader** (`step/testkit.rs`) reads B-splines (Cox and de Boor, nothing like
   the writer's code) and walls: each edge starts and ends on its curve, every point of a curve
   and every corner of a face is on its surface, and the volume of a wall comes from Green's theorem
   along its curve: with `p = c(t) + s axis`, `p . normal dA = c . (c' x axis) dt ds` does not
   depend on `s`, so the integral over a face is `-` the integral of `g(t) s dt` round its loops,
   and the same sum with `g = 1` is the area of the face in `(t, s)`, whose sign says whether the face
   agrees with its surface.

**Checked.** An oval plate with an oval hole (`scripts/make_parts.py oval`): the written file has
4 faces (2 planes with a hole, 2 free-form walls), 6 edges and 4 vertices, the reader finds the
volume of the two ellipses to 2e-4 (the test), and OpenCASCADE reads it as a valid solid whose volume is
the true one to 2e-6, where the mesh's is 2e-4 low. Converted from the STL of OpenCASCADE the
ellipse is partly taken by the cylinders (where the curvature is nearly constant over three
facets), so the plate has 6 cylinders and 6 free-form walls that meet along lines, all within
the tolerance (14 faces, 36 edges; **since M5 step 3 the oval is 4 faces**, see below). All 14 parts, plain and
turned, with and without alignment, are what they were; a polygon (hexagon) is no wall, a spike in an outline keeps its two facets flat and
the rest is a wall, and a circle stays a cylinder.

**Limits (M5.1; M5 step 2 below finds these walls).** A wall that the exporter meshed with staggered nodes (OpenCASCADE does it for a wall
that is a B-spline surface: nodes along the vertical edges at different heights, facets that lean
by up to a degree) has facets that are no chain of chords and neighbours that are not parallel to the
axis: it stays flat. Chains with an inflection (convex and concave edges) are cut where the bend
changes, and the pieces meet along lines. The curves that two surfaces make where they meet (a
hole drilled across a shaft, a plane cutting a cylinder at an angle) and organic surfaces are
the rest of M5.

### M5.2 - miters as intersection curves (done)

Implemented in `brep.rs` (`intersection_curve`, and the loop over `cone_lines` after the corners
are placed), `spline.rs` and `step/testkit.rs`. The edge where a plane cuts a cone is a conic.
M3.4 wrote it as the chain of chords the mesh has for it, and the file declared an uncertainty
that covered the sag of the chord (4.3e-3 mm on the clip, against 1.4e-5 for the same part
before it was recognised).

1. **Where.** Only the straight edges that `classify` marks as a cone against a plane (`cone_lines`).
   The middle of the edge is measured against both surfaces; if it is within the tolerance the
   chord is good and the edge stays a line (that is, the plane is tangent to the cone, or the
   mesh is fine enough).
2. **How.** Between the two corners of the edge, seven points: each starts on the chord and is
   moved the least that puts it on both surfaces. With `d1`, `d2` the distances to the plane and to
   the cone and `g1`, `g2` their gradients, the step is `-(l1 g1 + l2 g2)` where `l1`, `l2` solve the
   2x2 system of the dot products of the gradients (Gauss-Newton for two constraints, so the point
   lands on the nearest point of the curve). It stops when both distances are a thousandth of the
   tolerance, after 40 steps at most. If the gradients are nearly parallel (the surfaces are
   tangent there), if it has not converged or if a point has moved by more than a quarter of the
   chord, the edge stays a line. A cubic B-spline through the corners and the seven points is the
   edge: `Curve::Spline`, like the edges of a free-form wall (M5.1).
3. **Deviation.** The curve is sampled at 17 points against both surfaces and the worst distance
   goes to the uncertainty the file declares; the chords that stayed lines are counted as before.
4. **A bug that this showed.** `BSpline::interpolate` normalised each cumulative length while it
   was checking the gaps, so for a curve shorter than one unit the check compared a raw length with
   a normalised one and refused a good curve. A miter of a 0.2 mm chamfer is a fraction of a unit long.
5. **Verification.** `step/testkit.rs` accepts a B-spline edge on a surface of revolution by
   checking each of its points against the surface. The tests of the chamfer along an arc expect
   two B-spline edges on the cone, a deviation under 1e-4 and the volume of the part.

**Checked** (OpenCASCADE): the clip has 28 B-spline edges and declares 6.8e-5 mm (4.3e-3 before);
the largest distance from a vertex of the STL to the result is 2.7e-5 mm; 60 faces, a valid solid
with volume 1.2e-4 and area 1.3e-4 from the mesh's. The 14 parts, plain and turned, and the
oval, with and without alignment (60 conversions): valid solids with the faces they had.

**Limits.** The curve of two surfaces that are not a cone and a plane was still made of flat triangles
after M5.2; the next step (below) does it for a cylinder cut by another cylinder or by a tilted plane.

### M5, step 1 - cylinders that end in a saddle curve or an ellipse (done)

A hole drilled across a shaft ends in a saddle, a pin cut at an angle in an ellipse: both stayed flat
(`shaft` had 553 triangle faces). Commits `core: find cylinders that end in a saddle curve or an
ellipse`, `core: write the curves where a cylinder is cut as B-spline edges` and `core: close a B-spline
with the tangent of a parabola`. The explanation is in
[How the curves where a cylinder is cut are found](how-it-works.md#how-the-curves-where-a-cylinder-is-cut-are-found);
here the design:

1. **`cylinder.rs`.** `boundary` takes `cuts`: an edge that is neither a chord of a ring nor allowed by
   the kind of group goes in `Ends::cuts` instead of refusing the group, with `fine` for the straight
   edges a group has anyway. `analyse_cuts` sorts the cuts into closed loops (dangling fine edges are left
   out; each loop goes once round the axis, an end of the cylinder, or not at all, a hole in it); across a
   loop there is one flat face that is neither perpendicular nor parallel to the axis, or `sides` for
   `resolve` to confirm. A run of level chords is a ring only if it does not go on in a cut. `Edges::Arc`:
   an arc of a cylinder that is not a closed ring ends in a line along the axis with a flat face across.
   Only a closed ring takes cuts (the 200k sphere paid 12% for scanning arcs).
2. **`bands.rs`.** The march takes a unit only if it lies on the cylinder (a unit whose normal disagrees
   or whose middle is farther than a quarter of the radius is left out, and so is what that
   disconnects); `wide_facets` replaces `small_facets`: a cylinder that is cut may have up to half of its
   units wide, one that is not still has none, which keeps a polygon a prism.
3. **`crossing.rs`.** The wall of the hole has no ring or circle to start from. The triangles across the
   cuts (`Found::crossed`) are the wall: a cylinder is fitted to their corners (the axis from the
   normals, then Gauss-Newton over axis, point and radius), grown, and kept if it ends in two curves that
   go round it (or a ring and one) and has no wide facet. `shapes.rs::merge_cylinders` merges cylinders
   of one surface that touch along any edge, not only across a ring.
4. **`brep.rs`.** `classify` returns `Boundary::Crossing` for two cylinders that are not parallel and for
   a cylinder against a plane that is neither perpendicular nor parallel to its axis. `crossing_segment`
   makes the edge: the chain must be closed, every corner is taken onto both surfaces by Gauss-Newton
   (`project_onto`, with no limit on the distance, unlike `place_on`), the curve starts at angle 0 about
   the axis of the surface it goes round, and `thin_spline` keeps as few corners as stay within a quarter
   of the tolerance of the surfaces halfway between them. How far the curve is from the surfaces goes into
   the uncertainty the file declares. A face on a curved surface may have more than two loops (the two
   that go round it joined by the seam, and a loop for each hole); a face with another kind of loop is
   demoted. A seam that would run through a hole is moved: `Attempt::Turn` turns the start of the circles
   of every surface about that axis (`Curved::turn_reference`) to the middle of the widest stretch no hole
   touches (`free_azimuth`); a hole that cannot be cleared demotes its face.
5. **`spline.rs`.** `BSpline::interpolate` gave a closed chain the same tangent at both ends (the
   difference of the two neighbours over their distance), right only where the steps either side of the
   start are equal; round a rim they are not (0.03 to 0.1 mm on a rim of radius 2.5) and the curve was off
   by up to `2e-4` mm. The tangent is now the derivative at the start of the parabola through the start and
   its two neighbours, right to the second order.
6. **Verification.** `step/testkit.rs` integrates the volume of a cylinder whose loops are no circles from
   every loop (Green's theorem in angle and height, `cylinder_loops_volume`, which also checks that the
   loops add up to nothing round the axis and that the sense of the face matches the way they run).
   `testutil.rs` has `pin_with_cross_hole` and `slanted_pin`. Each rule has a test that fails when it is
   taken out: the volume of the part read back from the file against the exact one (`1e-6` for the hole),
   the same turned about z by a quarter turn (the seam moves) and in any position, a wall of flat quads,
   a pin far from the origin, an octagonal hole (flat sides, no cylinder, everything stays flat), a pin cut
   at an angle, `free_azimuth` and `project_onto`. `scripts/make_parts.py` has four new parts, `tee`,
   `blind`, `slanted` and `drilled`, and `verify_step.py` takes `--splines N` and lists the edges by kind.

**Checked** (OpenCASCADE): `shaft` 749 faces before and 10 now, `tee` 1,103 to 6, `blind` 600 to 5,
`slanted` 422 to 4, `drilled` 1,311 to 5, valid solids; the 14 parts and the oval were checked too; the
same faces come out of STL, 3MF, OBJ and PLY. **Not opened in Fusion; none of the maintainer's own files tried.**

**Limits.** Only a cylinder against another cylinder that is not parallel, and a cylinder against a plane
that is neither perpendicular nor parallel to its axis, and only closed loops. A cone, a sphere or a torus
across a cylinder, open curves and overlapping cuts stay flat.

### M5, step 2 - free-form walls found from the outline of a flat face (done)

Commits `core: speed up the search for the nearest point of a B-spline`, `core: write the profile of a
free-form wall as the curve of its edges`, `core: find free-form walls by marching from the outline of a flat
face`, `core: report a free-form wall as a hole only where the material is outside it` and the tests. The
explanation is in [Walls found from the outline of a flat face](how-it-works.md#walls-found-from-the-outline-of-a-flat-face);
the design:

1. **`extrusion.rs`.** `runs_of` cuts a boundary loop into the stretches that bend smoothly (not across a turn of
   more than 20 degrees, not along a straight wall: three corners on a line, or an edge many times longer than
   those either side). `march` goes from a run over the facets and flat regions whose corners, seen along the axis
   of the face, are on the curve through the run's corners, leaves out those that lean too much (the normal of a
   triangle of such a wall leans at most ten degrees from being at right angles to the axis; 23 since M5 step 3) or whose chord leaves
   the curve, and makes a wall of every connected piece: the spline through all its corners (thinned within a
   quarter of the tolerance), every corner within 1.5 tolerances or left out and the rest looked at again (a
   corner may be 64 tolerances from the first curve, which has only as many points as the edge was cut in), two
   heights, the side of the material from the facets. The walls of a part with flat sides are several pieces of
   one curve and each is a face.
2. **`cylinder.rs`, `bands.rs`, `shapes.rs`.** `Edges::Outline` keeps only the lines along the axis as the sides of
   such a wall; `bands::boundary_loops` (the loops of a flat face that `circle_seeds` walked) is shared;
   `shapes::find` runs these walls before the strips of facets (which leave facets taken behind when they die; since
   M5 step 3 also before the cylinders) and no longer gives up with fewer than three flat regions.
3. **`brep.rs`.** `profile_segment` writes the edge as the profile of the wall (its control points taken onto the
   plane of the face by an affine map, which maps the curve), from one end of an open profile to the other (the ends
   are the corners of the chain, within 8 tolerances of the profile's) and, for a wall that goes all round, from a
   vertex of its own at the start of the profile, as for a circle. After the vertices are placed the ends of every
   open spline are made the vertices as they were placed (`BSpline::set_ends`), so that no edge starts a hair away
   from its vertex; a flat face bounded by two edges is valid when one of them is a spline (the flat end of a D);
   `crossing_segment` thins its curve with the new generic `BSpline::thinned`.
4. **`spline.rs`.** `BSpline::closest` keeps the samples of a curve (made at the first search, left out of the
   comparison of two curves) and puts the basis functions in arrays: a squircle of 1,400 triangles took 3.6 s and
   takes 0.17 s.
5. **`curved.rs`, `inspect.rs`.** `Extrusion::material_outside`: whether the normal of the solid points to the
   middle of the curve, summed along it (for a closed curve minus or plus twice the area it encloses, so it does not
   depend on the middle chosen); used for the `FreeForm` geometry of the report and the faces list.
6. **Tests.** `testutil.rs` generates closed meshes whose walls are meshed the way a CAD exporter meshes a B-spline
   surface (`staggered_plate`, `staggered_d_plate`, `staggered_ring`, `staggered_tab`: an oval, a squircle that bends
   unevenly, also turned, a D, a squircle with a hole, a tab; each a free-form wall or two, the flat sides stay
   planes and a dodecagon is no wall) and checks the volume of the file against the exact one and the deviation of
   the edges (nil). `scripts/make_parts.py` has `squircle`, `tab` and `dee`.

**Checked** (OpenCASCADE): 44 parts in both modes; `verify_step.py` takes the volume of a shape with surfaces of
extrusion over a B-spline from a tessellation within 1e-5 of its size, because OpenCASCADE's own integral is off by
up to 1e-2 for those faces (a squircle plate failed its volume check with a correct file); `make_batch.py` converts
the squircle, the tab and the dee in a batch. **Not opened in Fusion.** **Limits:** the march starts from a flat
face, so a wall that ends against none is not found.

### M5, step 3 - the recognition on real meshes (done)

The same parts, meshed as a real exporter does (finer, coarser, or written with few digits), came out as tens of
thousands of flat triangles or in pieces. Six commits of `m5-dev` (merged as `7fcadf8`); the explanation is in
[Slivers, short corners and the order of the search](how-it-works.md#slivers-short-corners-and-the-order-of-the-search),
the numbers in the [changelog](changelog.md#m5-step-3---the-recognition-on-real-meshes). The design:

1. **The order of `shapes::search`.** `extrusion::outline_walls` first (a wall that starts from the outline of a flat
   face; circles are left to the cylinders, and so, since 2026-11-16, are the runs made of arcs and flats), then
   `cylinder::candidates_and_trims` over the units that are not taken, then `extrusion::late_outline_walls` (the runs
   that were set aside and that the cylinders did not take), `extrusion::candidates` (chains of facets),
   `bands::candidates`, `crossing::complete`, `resolve` and `merge_cylinders`. The walls go before the cylinders because a cylinder fits an ellipse where its curvature is
   stationary and cuts the wall in pieces.
2. **Trims.** A cylinder group that is one but for a few facets reports a `cylinder::Trim`: the triangles to take out of
   the regions that took them (a neighbour whose corners are off the cylinder: `slivers`; a member whose edge at the end
   slants: `boundary_with` and `slivers_of`, accepted only when the triangles are small beside the rest of their
   region). `shapes::find` frees them in a copy of the regions, runs `search` once more and keeps the copy only if the
   surfaces cover more triangles; with no trim nothing changes.
3. **Bands with six facets.** `bands.rs` has `MIN_BAND_UNITS` = 6 for a march that starts from a known circle; `MIN_UNITS`
   = 8 stays for `crossing.rs`.
4. **Limits of `extrusion.rs` that moved** (to take walls meshed at an angular deflection of 0.05): `LEAN` (the sine of the lean of a triangle's normal from being at right angles to the axis: 10 to 23 degrees) 0.17 to 0.4,
   `WALL_CHORD_SAG` 6.5% and `LOOSE_CHORD_SAG` 15% of the chord (measured on the curve between its ends), the curve made
   through corners no closer than a tenth of the spacing of the nodes of the edge (`gap`), `LONG_EDGE` six to four.
5. **Tests.** `testutil.rs`: `pin_with_staggered_dome`, `ragged_plate`, a slab with six-facet corners; `step/writer.rs`:
   the pin, the dome and the bottom are three faces, a rounded box far from the origin is 26 faces, an oval plate and its
   hole at 200 and 160 nodes are four faces, the facets that a trim must leave alone. Each test fails without the rule it
   is for, except the `gap` (a real mesh shows it: the oval at 0.05 is 3,984 faces without it).

**Checked.** Faces before and after on the repro files of the lead, by the reviewers: 32,377 to 26, 31,807 to 29, 9,062
to 26, 69 to 29, 14 to 4 (the oval; 59 to 4 turned), 17 to 4 (the oval with six digits); OpenCASCADE reads the oval as a
valid solid. 687 tests passed at `7fcadf8`. Reported and not repeated: 44 parts in both modes in OpenCASCADE, all valid; instruction counts +1.0% to +4.1%; 14 of 17 mutation checks fail a test.
**Corrected by the review:** the worker said that 84 of the 88 conversions were identical to the build before; 72 were,
16 differ (the oval, squircle, tab and dee, plain and turned, both modes: the oval 14 faces to 4, the others the same faces
with other B-spline control points, also because of the fix of the nearest-point search of a closed curve, `55ba0a4`);
18 of the 22 plain parts are the same after `DATA;` (tried).
**Limits.** A regular mesh in which every facet of a cylinder has a sliver is not trimmed; files rounded to five
significant digits and meshes with noise still fail; **not opened in Fusion**.

### The recognition on the real models (2026-11-16)

The maintainer's seven real models showed that the recognition is the weak part: 5.5% to 61.8% of the triangles of the five that
converted were in a real face when the work started (the model C and the model B were refused), and 0.0% to 94.0% of the seven are now
(the table is in [samples/real-world](../samples/real-world/README.md)). What was
merged that day, with the notes as the sources ([walls-design.md](walls-design.md), [rounds-design.md](rounds-design.md), [tolerance-design.md](tolerance-design.md),
[3mf-audit.md](3mf-audit.md) and the commit messages; the explanations are in [How it works](how-it-works.md)):

- **Arcs and flats of an outline go to the cylinders** (`extrusion.rs`, `bands.rs`, `shapes.rs`). `outline_walls` used to make a
  free-form B-spline wall of every smooth run of the outline of a flat face that is not one circle; a run made of arcs and the
  chords between them (a slot with short flats, a flat tangent to a rounded corner) is what a designer draws with lines and arcs.
  `made_of_arcs` sets such a run aside when every corner of it is on an arc (`bands::circular_runs_from`: at least eight corners
  within the rough tolerance of one circle; the outline is cut at its longest chord), the cylinder search takes the arcs and
  `late_outline_walls` marches over what it did not take. Model G: the two arcs of radius 14 are cylinders of radius 14.0004 (503 to 459
  faces by this change alone), model D: four walls that were free-form are cylinders.
- **The short last facet of an arc** (`cylinder::grow_group`). A group asked every facet to be within a factor of three of the
  median width, and the angle of an arc is rarely a whole number of the steps an exporter cuts it in, so the arc was refused.
  The facets at the ends of an arc may be narrower than a third of the median, never wider than three times it; the turn
  between facets is still told by the circle. The three arcs of the stepped bore of model F are found as groups but still
  refused in `analyse_arc_cuts` (the last chord of a ring is 0.04 mm long and 2e-3 mm off the height of the ring, and the ends lie
  against zigzag fillets).
- **A facet with a sliver stays in its strip** (`cylinder.rs`: `slivers`, `Trim`).
- **Arcs that end against oblique planes** (`cylinder::analyse_arc_cuts`, `brep::open_crossing_segment`): the chains of cut edges
  of an arc, each with one flat face across it that cuts the axis obliquely; an open chain is a thinned B-spline through the corners
  projected onto both surfaces. **A countersink that cuts into the wall of a counterbore** (`bands::march_pass` reads
  `Regions::boundary_tolerance`, free triangles on the group's surface are taken in, a cone takes cuts, `brep.rs` meets a cone
  and a cylinder of parallel axes along a B-spline and lets a face have a loop of several edges, about 250 lines in all).
  Model G 461 to 91 faces, model D 2,892 to 2,315, the model C 3,099 to 2,978; `crates/solidify-core/tests/real_world.rs` keeps model G at
  100 faces or less.
- **The tip of a small oval** (`extrusion::runs_of`): a loop with no corner whose flat-looking stretches are short is read whole
  when every corner turns at half the rate of its neighbours at least (a test of curvature: a flat does not bend); the first
  version, by length alone, took the straight sides of the model A's letters for curves and was wrong.
- **Chords** (`chords.rs`, `brep.rs` `Boundary::Chords`, `shapes::resolve`, `bands.rs`, `step/writer.rs`; `Regions.chords` and
  `StepOptions.chords`, on by default): a curved face whose boundary is no exact curve ends along a chain of chords, within
  1.5 times the sag of the facets and at most 2e-3 mm, and the file declares how far they are; model F 8,716 to 5,390 faces
  (the file 7.1 to 4.0 MB), the model E 76,694 to 75,456, the model A 192,669 to 192,646. A profile circle whose centre is within twice
  the limit of the axis is a sphere and no torus.
- **The limit for a small triangle, the boundary limit and the lattice** (`planar.rs`, `precision.rs`, `solid.rs`): the section
  [Tolerance, noise and position](#tolerance-noise-and-position). **Where a part sits** (`position.rs`): the section
  [Where a part sits](#where-a-part-sits).
- **What is left** ([walls-design.md](walls-design.md) sections 5 and 9): the canal fillets of the model E and model F (tori of
  equal minor radius whose axes wander by up to 90 degrees) need B-spline patches; the C-shaped rings round bores and the tangent
  blobs need a finder of surfaces from loose triangles (`fit.rs`, **on by default since 2026-11-18**: [rounds-design.md](rounds-design.md) sections 6-8); the mitre of two
  equal fillets needs a finder of the exact mitre curve (not started); a long arc against loose triangles was tried and reverted
  because it made the model E file invalid in OpenCASCADE; the largest deviation of model G is 5.0e-4 mm (7.2e-5 before the arcs of
  radius 14 became cylinders); a binary file far from its origin is not solved (1,000 mm). The model A hull is organic and quantised
  to 1e-3 mm. **Not opened in Fusion.**

### M5, the rest

What is left of M5: the curves that other surfaces make where they meet (a cone, a sphere or a torus across
a cylinder, open and overlapping cases) and NURBS patches for what remains free-form. See the limits above. For the
patches there is a study, a library (`nurbs/`) and an opt-in `convert --nurbs` that writes them ([nurbs-design.md](nurbs-design.md); slice C,
the layout of big components, is what keeps the model E, the model B and the model A out); no file of this kind written by Solidify was
opened in Fusion yet ([The size of the STEP
file](#the-size-of-the-step-file)).
The review of 2026-11-13 added to the list, in this order of value for the aim of the project: **the mitre of two
equal fillets** (open conic arcs between two cylinders, or a cylinder and a cone, that end on planes: a block with its
top edges rounded is 178 flat faces instead of 10, tried again on 2026-11-16), **a check of the finished B-rep before it is
written** (loops that cross, a radius against its neighbours, an uncertainty below the shortest edge, with a fall back to
`--planar`: today a noisy file can give an invalid solid in the default and `--shapes` modes), the **distance from the origin**
(the recognition collapsed erratically from a few hundred mm: text files are centred now, a binary file at 1,000 mm still
collapses, see [Where a part sits](#where-a-part-sits)), overlapping holes and keyholes, the corners where three
fillets meet that are not spheres, and the spindle torus written as a `DEGENERATE_TOROIDAL_SURFACE` after a test in
Fusion. The list with the numbers is in [Not recognised yet](roadmap.md#not-recognised-yet-and-what-can-go-wrong).

Out of scope: reconstructing the original feature tree. STEP carries geometry,
not history, even when it comes from the original CAD.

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
