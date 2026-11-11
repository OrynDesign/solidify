# Architecture

## Layout

```text
Cargo.toml              workspace (release profile: speed, LTO, stripped binary)
.cargo/config.toml      static C runtime for the Windows MSVC target
rust-toolchain.toml     pinned Rust version (1.92.0) with clippy and rustfmt
.gitattributes          LF in the repository, CRLF for Windows scripts, binaries untouched
scripts/                setup-windows.ps1 (+ .cmd wrapper); verify_step.py (OpenCASCADE check)
crates/
  openstl-core/         library, no dependencies
    format.rs             InputFormat / OutputFormat (mirror the GUI selectors)
    error.rs              Error / Result
    mesh.rs               indexed Mesh + MeshBuilder (vertex welding, fast hasher)
    stl.rs                binary + ASCII STL parser
    validate.rs           MeshReport: topology, area, volume, degenerate triangles
    unit.rs               LengthUnit (mm, cm, m, in)
    topology.rs           shared edges and shells of a closed mesh
    solid.rs              what can become a solid: checks, fixes, refusals
    step/format.rs        STEP numbers, text, dates; snapping f32 to its decimal
    step/writer.rs        the faceted STEP writer (streamed)
    step/testkit.rs       independent STEP reader used by the tests
    convert.rs            load() and export(): the entry points of CLI and GUI
  openstl-view/         library, no dependencies: viewing logic, no GUI toolkit
    camera.rs             orbit camera, view/projection matrices
  openstl-cli/          `openstl` executable, no dependencies (hand-written parser)
  openstl-gui/          `openstl-gui` executable (eframe/egui + rfd), Windows only
    drop.rs               portable rule "file = model, folder = destination"
    app.rs                the window (compiled on Windows only)
    viewer.rs             3D preview: OpenGL drawing + mouse navigation (Windows only)
doc/                    documentation (this folder), logo in doc/logo
```

`default-members` are the core, the view crate and the CLI, so a plain
`cargo build` and `cargo test` stay fast and never touch the ~150 GUI crates;
the GUI is built with `-p openstl-gui`.

## Data flow

```text
file --stl::parse--> MeshBuilder (welds vertices while reading)
     --> Mesh (indexed triangles) --validate::analyze--> MeshReport
     --> LoadedModel --solid::prepare--> Solid --step::write_step--> STEP file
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
reads and writes daily. Entity numbers come from indices, so the file is streamed
in one pass and no entity table is kept in memory:

| Group | Entities | Per |
|---|---|---|
| Fixed block | product, shape representation, units, uncertainty (`#1`-`#20`, `#23` with inches) | file |
| Points | `CARTESIAN_POINT` | vertex |
| Vertices | `VERTEX_POINT` | vertex |
| Edges | `EDGE_CURVE`, `LINE`, `VECTOR` (magnitude 1), `DIRECTION` | edge shared by two faces |
| Faces | `ADVANCED_FACE`, `FACE_OUTER_BOUND`, `EDGE_LOOP`, 3 `ORIENTED_EDGE`, `PLANE`, `AXIS2_PLACEMENT_3D`, `DIRECTION` | triangle |
| Shells | `CLOSED_SHELL`, `MANIFOLD_SOLID_BREP` | separate piece |

Neighbouring triangles share one `EDGE_CURVE`, run in opposite directions by their
two faces, so the faces close into a shell and the result is a real solid. Every
face normal points out of the solid; a plane's reference direction is the
direction of its first edge. Long entities and the shell's list of faces are broken
over several lines for readers with fixed-size line buffers.

**Exact numbers.**

- A coordinate is written as the **shortest decimal that identifies the stored
  `f32`** (`snap`): `25.4` is stored as `25.399999618530273`, and the file says
  `25.4`. CAD models are designed with round numbers, so this recovers the intent
  instead of exporting the storage error (a cube of 25.4 gets the volume 25.4³ =
  16387.064, where the `f32` values would give 16387.0633).
- Directions, normals and lengths are derived from those exact decimals, so the
  file is consistent with itself, and printed with 12 decimals, trimmed.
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
Measured on one thread: 200,000 triangles in 0.85 s using 28 MB of memory,
producing 147 MB (about 740 bytes per triangle).

**Verification** at three independent levels:

1. `step/testkit.rs` reads the file back in the tests, without using the writer:
   every reference resolves, every edge is used by exactly two faces in opposite
   directions, every loop is closed and lies in its plane with the normal following
   the loop, every face belongs to one shell, and the volume rebuilt from the file
   equals the mesh's.
2. `scripts/verify_step.py` reads the file with **OpenCASCADE** (the kernel behind
   FreeCAD and many CAD tools) and compares it with the STL: valid solid, only
   planar faces, same bounding box, volume and area, in every unit. All the sample
   models passed (box, inch cube, L-bracket, hexagonal prism, 48-segment cylinder,
   sphere, two separate boxes), and so did a 199,080-face sphere.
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

Not measured yet: the Windows executables. They compile and pass Clippy for the
`x86_64-pc-windows-msvc` and `-gnu` targets, but they have not been linked or
run on Windows yet, so their size and start-up time are still unknown.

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

### M2 - planar faces (design)

1. **Planar regions.** Region growing over triangle adjacency: a neighbour joins a
   region when its normal is within a small angle of the region's normal and its
   vertices lie within a distance tolerance of the plane fitted so far (least
   squares). The tolerance follows the `f32` precision and the model size, since a
   planar face of a CAD-exported mesh is flat to floating-point noise. The plane is
   refitted at the end and every vertex re-checked; a region that fails is split.
2. **Boundaries.** The boundary edges of a region (the other side belongs to a
   different region) chain into loops: one outer loop and any number of holes.
3. **Edges between regions.** The polyline two regions share is cut at *junction
   vertices* (where three or more regions meet) and becomes one `EDGE_CURVE` on a
   `LINE`; vertices in the middle of a straight run disappear. Two planes meet in a
   line: a run that is not straight within tolerance means the segmentation is
   wrong, and that part falls back to triangles.
4. **Exact geometry.** Face planes come from the fit, not from one triangle. A
   corner where three planes meet is *their* intersection (least squares when
   more meet), so every face is exactly planar and every edge exactly the
   intersection of its two planes, with no floating-point noise inherited from the
   triangles.
5. **Faces with holes.** `FACE_OUTER_BOUND` for the outer loop and `FACE_BOUND`
   with the opposite sense for each hole.
6. **Hybrid output.** Whatever is not recognised stays as M1 triangles in the same
   solid, so partial recognition never loses geometry.

Checks: a cube gives 6 faces, 12 edges and 8 vertices; the L-bracket 8 faces; a
plate with a square hole a face with an inner loop; always valid for OpenCASCADE,
same volume and bounding box.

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

About 130 tests run with `cargo test --workspace`:

- Core: unit tests next to the code, with a small toolkit (`testutil.rs`) that
  builds cubes, spheres and models and writes binary and ASCII STL; the STEP
  writer is checked by an independent reader (`step/testkit.rs`).
- View: unit tests of the camera (drag directions, clamping, matrices, up axes,
  degenerate bounds).
- CLI: unit tests of the parser and end-to-end tests running the real executable.
- GUI: the drop-classification rule is tested; the window is compiled and linted
  for Windows but has no automated test.
- Outside `cargo test`: `scripts/verify_step.py` (OpenCASCADE), described above.
- Planned: round-trip tests (CadQuery model -> STL -> openstl -> compare volume,
  area, deviation and face counts with the original STEP) once M2 gives something
  to compare.
