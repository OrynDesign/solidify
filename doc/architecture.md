# Architecture

## Layout

```text
Cargo.toml              workspace (release profile: speed, LTO, stripped binary)
.cargo/config.toml      static C runtime for the Windows MSVC target
rust-toolchain.toml     pinned Rust version (1.92.0) with clippy and rustfmt
.gitattributes          LF in the repository, CRLF for Windows scripts, binaries untouched
scripts/                setup-windows.ps1 (+ .cmd wrapper); verify_step.py (OpenCASCADE check)
                        and make_parts.py (CAD-like test parts); make_cjk_fonts.py and
                        check_fonts.py (the fonts of the window)
crates/
  openstl-core/         library, no dependencies
    format.rs             InputFormat / OutputFormat (mirror the GUI selectors)
    error.rs              Error / Result
    warning.rs            Warning: notices that do not stop the work (data, not text)
    mesh.rs               indexed Mesh + MeshBuilder (vertex welding, fast hasher)
    stl.rs                binary + ASCII STL parser
    validate.rs           MeshReport and Issue: topology, area, volume, degenerate triangles
    unit.rs               LengthUnit (mm, cm, m, in)
    topology.rs           shared edges, the triangles of each edge, and shells of a closed mesh
    solid.rs              what can become a solid: checks, fixes, refusals (Blocker)
    planar.rs             planar regions: coplanar triangles found by region growing (M2)
    brep.rs               faces from regions: edges, loops with holes, exact corners (M2)
    step/format.rs        STEP numbers, text, dates; snapping f32 to its decimal
    step/writer.rs        the STEP writer for any such solid (streamed)
    step/testkit.rs       independent STEP reader used by the tests
    convert.rs            load() and export(): the entry points of CLI and GUI
  openstl-view/         library, no dependencies: viewing logic, no GUI toolkit
    camera.rs             orbit camera, view/projection matrices
  openstl-cli/          `openstl` executable, no dependencies (hand-written parser)
  openstl-gui/          `openstl-gui` executable (eframe/egui + rfd), Windows only
    drop.rs               portable rule "a model file is an input, anything else is refused"
    i18n/                 the texts of the window in 17 languages (portable, tested everywhere)
      mod.rs                Lang, fill(), words Issue/Blocker/Warning/Error
      msg.rs                Msg: the list of messages
      langs/                one file per language
    fonts.rs              egui's fonts plus the two CJK subsets (Windows only)
    app.rs                the window (compiled on Windows only)
    viewer.rs             3D preview: OpenGL drawing + mouse navigation (Windows only)
    assets/fonts/         Noto Sans SC and JP subsets and their licence (OFL.txt)
doc/                    documentation (this folder), logo in doc/logo
```

`default-members` are the core, the view crate and the CLI, so a plain
`cargo build` and `cargo test` stay fast and never touch the ~150 GUI crates;
the GUI is built with `-p openstl-gui`.

## Data flow

```text
file --stl::parse--> MeshBuilder (welds vertices while reading)
     --> Mesh (indexed triangles) --validate::analyze--> MeshReport
     --> LoadedModel --solid::prepare--> Solid
     --planar::grow--> Regions --brep::build--> Brep --step::write_step--> STEP file
```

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
- **No units.** STL has none, so reports carry plain numbers. The user declares
  the unit of the STL (millimetres by default); the numbers are never scaled and
  the unit is only written into the STEP file, so a CAD tool reads the model at
  exactly its size.

## STEP export

**Structure.** AP214, the structure CAD systems write for a part and OpenCASCADE
reads and writes daily. Entity numbers come from indices (a prefix sum for the
faces, which have different sizes), so the file is streamed in one pass and no
entity table is kept in memory:

| Group | Entities | Per |
|---|---|---|
| Fixed block | product, shape representation, units, uncertainty (`#1`-`#20`, `#23` with inches) | file |
| Points | `CARTESIAN_POINT` | vertex |
| Vertices | `VERTEX_POINT` | vertex |
| Edges | `EDGE_CURVE`, `LINE`, `VECTOR` (magnitude 1), `DIRECTION` | straight edge shared by two faces |
| Faces | `ADVANCED_FACE`; for each loop a `FACE_OUTER_BOUND` (first) or `FACE_BOUND` (a hole), an `EDGE_LOOP` and an `ORIENTED_EDGE` for every edge; `PLANE`, `AXIS2_PLACEMENT_3D`, `DIRECTION` (and one more `DIRECTION` for the reference of a merged face) | face |
| Shells | `CLOSED_SHELL`, `MANIFOLD_SOLID_BREP` | separate piece |

Two faces share every `EDGE_CURVE` and run along it in opposite directions, so the
faces close into a shell and the result is a real solid. Every face normal points
out of the solid; the outer loop turns with the normal (right-hand rule) and each
hole against it. A triangle's reference direction is the direction of its first
edge; a merged face has a direction of its own, exactly in the plane. Long
entities and the shell's list of faces are broken over several lines for readers
with fixed-size line buffers.

**Exact numbers.**

- A coordinate is written as the **shortest decimal that identifies the stored
  `f32`** (`snap`): `25.4` is stored as `25.399999618530273`, and the file says
  `25.4`. CAD models are designed with round numbers, so this recovers the intent
  instead of exporting the storage error (a cube of 25.4 gets the volume 25.4³ =
  16387.064, where the `f32` values would give 16387.0633).
- Directions, normals and lengths are derived from those exact decimals, so the
  file is consistent with itself, and printed with 12 decimals, trimmed.
- A vertex that is a corner of merged faces is *computed* (the intersection of
  their planes, see M2 below) and printed with 12 decimals, trimmed; round planes
  give round corners, so a cube of 25.4 still has corners at `25.4`.
- **Uncertainty.** The file declares `1.E-07` in its unit, unless the measured
  deviation of a vertex from the planes of its faces is larger: a vertex shared by
  four or more faces cannot lie exactly on all their planes when the coordinates
  carry `f32` noise, so the file then declares four times the largest deviation
  instead of a promise it cannot keep.
- STEP is strict: reals always carry a decimal point (`25.`), the exponent is a
  capital `E` (`1.E-7`), text escapes quotes, backslashes and non-ASCII characters.

**What is exported** (`solid.rs`). A STEP solid must be a closed, consistently
oriented surface with outward normals.

| Situation | What happens |
|---|---|
| Closed, consistent, outward | Exported |
| Several separate closed pieces, all outward | Exported as several solids |
| Every normal points inwards | Turned around, with a note |
| Triangles that repeat a corner | Left out (they have no edges), with the vertices only they used, with a note |
| Holes, non-manifold edges, flipped triangles | Refused with the reasons; nothing is written |
| Degenerate triangles with (almost) no area | Refused: no plane can be defined |
| Cavities (an inward inner shell with outward ones) | Refused for now: they need `BREP_WITH_VOIDS` |
| Flat shells that enclose nothing | Refused |

Repairs (closing holes, reorienting flipped triangles, removing slivers) are
deliberately left to a later step: they are a job of their own on real meshes.

**Writing.** The file is written to a temporary name next to the destination and
renamed when complete, so a failure never leaves a half-written file; an existing
output is replaced only on request; the input file is never overwritten.
Measured on one thread: 200,000 triangles written one face each in 0.85 s using
28 MB of memory, producing 147 MB (about 740 bytes per triangle); see
[Measured](#measured) for the merged output of M2.

**Verification** at three independent levels:

1. `step/testkit.rs` reads the file back in the tests, without using the writer:
   every reference resolves, every edge is used by exactly two faces in opposite
   directions, every loop is closed and lies in its plane with the normal following
   the loop, every face belongs to one shell, and the volume rebuilt from the file
   equals the mesh's.
2. `scripts/verify_step.py` reads the file with **OpenCASCADE** (the kernel behind
   FreeCAD and many CAD tools) and compares it with the STL: valid solid, only
   planar faces, same bounding box, volume and area, in every unit, and the
   number of faces when it is told. All the sample models passed (box, inch cube,
   L-bracket, hexagonal prism, 48-segment cylinder, sphere, two separate boxes), a
   199,080-face sphere, and the CAD-like parts of `scripts/make_parts.py` (see M2).
3. A strict Part 21 parser (`steputils`) accepts the files: OpenCASCADE is lenient,
   so this checks the syntax independently.

Not yet verified: opening the files in Autodesk Fusion.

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
parallelism, and the same code builds on Linux and macOS later. egui draws the
window itself, so there is no toolkit to install and the look can be restyled
freely. The sizes above are indicative; only the numbers in "Measured" below
were actually taken.

The core has **no dependencies** (std only): fast to build, nothing to audit,
and the CLI stays tiny. The GUI pulls in about 150 crates for Windows.

## The window

A header (title and language selector), an *Input* zone and an *Output* block side
by side, the 3D preview below them, the report of the model in a panel on the right
and the *Convert* button at the bottom.

- **Input.** What is dropped on the window, or picked with the Input zone, goes
  through `drop.rs`: a `.stl` file is a model; a folder, or any other file, a STEP
  file included (it is what openSTL writes, never what it reads), is refused with a
  note.
- **Output.** The format (only STEP for now) and the units. There is nothing to
  drop: *Convert* opens the native save dialog (`rfd`), with the name of the model
  and the `.step` extension, in the folder of the last file saved or of the model.
  The system asks before replacing a file. If the chosen name has no extension one
  is added (`OutputFormat::ensure_extension`); that file was not confirmed by the
  dialog, so the export refuses to replace it unless it is new: nothing is
  overwritten silently.
- **Threads.** Reading and converting run on worker threads and send their result
  back as typed values (`Result<_, openstl_core::Error>`), so the window never
  freezes on a big model.
- **State is data, not sentences.** What the window keeps (a `Notice`, a `Failure`,
  the blockers, the report of the export) is never a ready-made sentence: the
  sentence is built each time the window is drawn, in the language of the moment.
  See [Languages](#languages).

## Languages

The window speaks English (the default), Italian, French, German, Spanish,
Portuguese (Portugal), Dutch, Polish, Swedish, Czech, Greek, Romanian, Hungarian,
Ukrainian, Russian, Simplified Chinese and Japanese. A selector in the header
changes the language at once; the choice is not remembered, and the command line
stays English.

**Design** (`crates/openstl-gui/src/i18n/`).

- Every text is a variant of `Msg` (79 today); its doc comment is the English text.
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

**Fonts.** egui draws Latin (all the European diacritics, checked), Greek and
Cyrillic with the fonts it brings, but has nothing for Chinese or Japanese, and a
complete CJK font is 10-20 MB, against the aim of a light program. So the window
embeds Noto Sans SC and Noto Sans JP (SIL OFL 1.1) cut down to the characters of
the Chinese and Japanese tables and the two language names: 223 and 225
characters, 53 KB and 50 KB, fixed at the Regular weight (`scripts/make_cjk_fonts.py`
subsets the variable fonts first and then instances `wght=400`).

- Both subsets are **always loaded**, because the selector writes every language
  name whichever language is active. The same Han character is shaped differently
  in Chinese and in Japanese, so the font of the active language comes first: the
  family is Ubuntu Light, the active CJK font, the other one, then the emoji
  fonts, and egui takes, character by character, the first font that has it.
  The fonts are replaced only when that order changes (Japanese against the rest).
- `scripts/check_fonts.py` rebuilds that stack for each language and looks up every
  character of its texts, of the language names and of the selector icon, and
  insists that Chinese and Japanese texts come from their own font. Run it, after
  `make_cjk_fonts.py`, whenever those texts change.
- Checked so far, without opening the window: all 17 languages pass the script;
  the subsets agree with the original fonts at the same weight to within the
  rounding of TrueType coordinates (at most 0.5 of 1000 units); and the files
  parse with `skrifa` and shape with `harfrust`, the libraries of egui 0.35, with
  every character mapped to a drawable glyph. How they *look* in the window has
  not been seen.
- Limit: a character outside the tables, such as Chinese or Japanese letters in a
  file name, is drawn as an empty box. Loading a system font as a last fallback
  would fix it, at the cost of the program no longer being self-contained.

**Adding a language.** Copy `langs/en.rs` to `langs/<code>.rs` and translate it, add
the module to `langs/mod.rs` and a line to the `languages!` list in `i18n/mod.rs`
(variant, name in its own language, module); the compiler and the tests then
insist on completeness. A language in another script needs a font: extend
`fonts.rs`, `make_cjk_fonts.py` and `check_fonts.py`. Right-to-left languages are
not covered (text layout and mirroring would need testing).

Status: the translations were written without a native review. The window has been
compiled and linted for Windows but never run.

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
- **Camera (`openstl-view`).** Turntable orbit with a selectable up axis (STL
  does not say which axis is up; Fusion exports Y-up by default), zoom clamped in
  model radii, pan where the model follows the cursor, fit/reset, and near/far
  planes that always enclose the model. It uses `f64` and has no GUI dependency.

Why the GPU: a CPU rasteriser would be easier to test on a server but too slow
for multi-million-triangle models, and the window already needs OpenGL anyway.

Status: the camera maths are unit-tested. The OpenGL drawing and the mouse
handling are compiled and linted for Windows but have never been run, so the
first real run on Windows may still reveal problems. If the window does not open
at all, `multisampling` in `crates/openstl-gui/src/app.rs` is the first thing to
set to `0`.

### Portability on Windows

- `.cargo/config.toml` links the MSVC C runtime statically, so no Visual C++
  Redistributable is needed.
- The window is rendered with OpenGL. A PC with a normal graphics driver is
  fine, but a virtual machine or remote-desktop session **without** GPU
  acceleration may only offer OpenGL 1.1 and fail to open the window. If that
  shows up, options are the `wgpu` backend of eframe (DirectX 12 incl. software
  fallback) or a native Win32 window. The CLI is unaffected.

## Measured

On the development server (Linux, single thread), binary STL of a sphere with
1,998,000 triangles (95 MB):

| What | Result |
|---|---|
| `openstl info` (read + weld + validate) | ~0.7 s, 169 MB peak memory |
| `openstl` release executable (Linux, stripped) | 0.40 MB |
| Geometry check | area 12.566314 (4π = 12.566371), volume 4.188752 (4π/3 = 4.188790): the small gap is the tessellation |

On a Windows 11 PC (release build, MSVC, single thread), conversion to STEP of
models with about 2 million triangles, peak memory read from the process:

| Model | Merged (M2) | One face per triangle (`--triangles`) |
|---|---|---|
| Slab, 700 x 700 cells: one flat face on top and one underneath | 2.3 s, 275 MB, 6 faces, 5.7 KB | 12.1 s, 458 MB, 1,965,600 faces, 1.3 GB |
| UV sphere, 1000 x 1000: only pairs of triangles are flat | 11.8 s, 534 MB, 949,594 faces, 1.0 GB | 14.7 s, 466 MB, 1,998,000 faces, 1.5 GB |

Sizes of the Windows executables (release): `openstl.exe` 0.51 MB,
`openstl-gui.exe` about 6.7 MB.

## Conversion strategy (towards a native-like STEP)

| Level | Result | Milestone |
|---|---|---|
| Faceted | each triangle is a planar face of a closed solid; opens in any CAD but has thousands of faces | M1 (done) |
| Planar faces | coplanar triangles merged into real faces with holes | M2 |
| Analytic surfaces | cylinders, cones, spheres, tori recognised; edges from surface intersections | M3 |
| Regularised | parallel/perpendicular/coaxial/equal-radius snapping, deviation report | M4 |
| Free-form | NURBS patches for organic regions | M5 |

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

**Limits.** Only planes: a cylinder is a ring of small planar faces until M3. A
face is recognised only if it is flat within the tolerance, so a very coarse or a
noisy source (an ASCII STL written with few digits, a scan) merges little; the
fallback is always the triangles, never a wrong face. A hole whose outline touches
the outline of the face at a vertex is not a clean loop and stays as triangles. Not
yet opened in Autodesk Fusion.

### M3 - analytic surfaces (design)

- Curved regions grow over *smooth* adjacency (small dihedral angles) and are
  tested against primitives, with RANSAC for robustness and least squares for the
  result: cylinder (normals perpendicular to one axis), cone, sphere, torus.
- Radii and positions come from the vertices, which lie on the true surface.
- A plane meets a cylinder in a circle (perpendicular) or an ellipse; edges become
  `CIRCLE` or `ELLIPSE` curves, as arcs or full circles. A full cylindrical face
  needs its seam edge, which appears twice in its loop.
- Holes are cylinders with two circular edges; fillets are cylinders or tori
  tangent to two faces; chamfers are planes or cones.
- The hard part is the topology where near-tangent surfaces meet (fillets): the
  intersection curves must close consistently around every face.

### M4 and M5

M4 snaps what the original design most likely had (parallel and perpendicular
planes, coaxial axes, equal radii, round numbers within tolerance) and reports
the largest and mean distance between the STL's vertices and the result. M5 fits
NURBS patches to what remains free-form.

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

About 180 tests run with `cargo test --workspace`:

- Core: unit tests next to the code, with a small toolkit (`testutil.rs`) that
  builds cubes, spheres, models made of cells (`voxels`: big flat faces made of many
  coplanar triangles, with holes) and writes binary and ASCII STL; the STEP writer
  is checked by an independent reader (`step/testkit.rs`) that follows loops with
  holes and judges the file by its own declared uncertainty.
- View: unit tests of the camera (drag directions, clamping, matrices, up axes,
  degenerate bounds).
- CLI: unit tests of the parser and end-to-end tests running the real executable.
- GUI: the drop-classification rule and the translation tables are tested (see
  [Languages](#languages)); the window is compiled and linted for Windows but has
  no automated test.
- Outside `cargo test`: `scripts/make_parts.py` and `scripts/verify_step.py`
  (OpenCASCADE builds a part, tessellates it, openstl converts it, OpenCASCADE reads
  the result and compares volume, area, bounding box and the number of faces), and
  `scripts/check_fonts.py` (every text can be drawn), described under Languages.
- Planned: deviation reports between the STL and the STEP, once M3 and M4 give
  something finer to compare.
