# Architecture

## Layout

```text
Cargo.toml              workspace (release profile: speed, LTO, stripped binary)
.cargo/config.toml      static C runtime for the Windows MSVC target
rust-toolchain.toml     pinned Rust version (1.92.0) with clippy and rustfmt
.gitattributes          LF in the repository, CRLF for Windows scripts, binaries untouched
scripts/                Windows setup: setup-windows.ps1 and its .cmd wrapper
crates/
  openstl-core/         library, no dependencies
    format.rs             InputFormat / OutputFormat (mirror the GUI selectors)
    error.rs              Error / Result
    mesh.rs               indexed Mesh + MeshBuilder (vertex welding, fast hasher)
    stl.rs                binary + ASCII STL parser
    validate.rs           MeshReport: topology, area, volume, degenerate triangles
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
     --> LoadedModel --export (M1+)--> STEP file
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
- **No units.** STL has none, so reports and (later) STEP files carry plain
  numbers; a unit option is planned together with M1.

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

## Conversion strategy (towards STEP)

| Level | Result | Milestone |
|---|---|---|
| Faceted | each triangle becomes a planar face, sewn into a solid; opens in any CAD but has thousands of faces | M1 |
| Planar faces | coplanar triangles merged into real faces with holes | M2 |
| Analytic surfaces | cylinders, cones, spheres, tori recognised; edges from surface intersections | M3 |
| Regularised | parallel/perpendicular/coaxial/equal-radius snapping, deviation report | M4 |
| Free-form | NURBS patches for organic regions | M5 |

Segmentation uses region growing on the angle between normals plus RANSAC for
primitives, refined by least squares. The hard part is the topology: building a
valid shell where near-tangent surfaces (fillets) meet.

For M1 the plan is to write ISO 10303-21 text (AP214) directly: a faceted solid
needs no geometry kernel. If hand-written B-rep construction proves too fragile
for M3, OpenCASCADE can be reconsidered for that part only.

Out of scope: reconstructing the original feature tree. STEP carries geometry,
not history.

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

- Core: unit tests next to the code, with a small unit-cube/tetrahedron toolkit
  (`testutil.rs`) that writes binary and ASCII STL.
- View: unit tests of the camera (drag directions, clamping, matrices, up axes,
  degenerate bounds).
- CLI: end-to-end tests running the real executable.
- GUI: the drop-classification rule is tested; the window itself is compiled and
  linted for Windows but has no automated test.
- Planned: round-trip tests (CadQuery model -> STL -> openstl -> compare volume,
  area, deviation and face counts with the original STEP).
