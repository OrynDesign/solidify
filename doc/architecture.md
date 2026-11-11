# Architecture

## Layout

```text
Cargo.toml              workspace (release profile: speed, LTO, stripped binary)
.cargo/config.toml      static C runtime for the Windows MSVC target
crates/
  openstl-core/         library, no dependencies
    format.rs             InputFormat / OutputFormat (mirror the GUI selectors)
    error.rs              Error / Result
    mesh.rs               indexed Mesh + MeshBuilder (vertex welding, fast hasher)
    stl.rs                binary + ASCII STL parser
    validate.rs           MeshReport: topology, area, volume, degenerate triangles
    convert.rs            load() and export(): the entry points of CLI and GUI
  openstl-cli/          `openstl` executable, no dependencies (hand-written parser)
  openstl-gui/          `openstl-gui` executable (eframe/egui + rfd), Windows only
    drop.rs               portable rule "file = model, folder = destination"
    app.rs                the window (compiled on Windows only)
doc/                    documentation (this folder), logo in doc/logo
```

`default-members` is the core and the CLI, so a plain `cargo build` and
`cargo test` stay fast and never touch the ~150 GUI crates; the GUI is built
with `-p openstl-gui`.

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

## Testing

- Core: unit tests next to the code, with a small unit-cube/tetrahedron toolkit
  (`testutil.rs`) that writes binary and ASCII STL.
- CLI: end-to-end tests running the real executable.
- GUI: the drop-classification rule is tested; the window itself is compiled and
  linted for Windows but has no automated test.
- Planned: round-trip tests (CadQuery model -> STL -> openstl -> compare volume,
  area, deviation and face counts with the original STEP).
