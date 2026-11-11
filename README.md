<p align="center">
  <img src="doc/logo/openstl-logo.svg" alt="openSTL logo" width="140">
</p>

<h1 align="center">openSTL</h1>

<p align="center"><b>Turn STL meshes into CAD files you can open and edit.</b></p>

> **Status: early development (milestone M0.5).** openSTL can already read and
> validate STL files and show them in a 3D preview, but it cannot write STEP
> files yet. STEP export is the next milestone (M1). See
> [What is supported](#what-is-supported) and the [roadmap](#roadmap).

## Goal

An STL file is only a bag of triangles: CAD programs cannot measure it
precisely, select its faces or edit it like a real part. **openSTL** converts
such meshes into boundary-representation CAD files (first target: **STEP**), so
the result opens in tools like Autodesk Fusion with real faces, edges and exact
measurements.

Design goals:

- **Portable:** a single executable, no installer and no runtime to install.
- **Light and fast:** small binary, no dependencies in the core, converts big
  models in seconds.
- **Converter-like:** drop a file in, get the CAD file out.
- **Windows first:** Linux and macOS are planned afterwards.

## Usage

### Graphical interface (Windows)

1. Start `openstl-gui.exe` (or drag a model onto the executable's icon).
2. **Input:** drop an `.stl` file on the window, or click the *Input* zone to
   browse for one.
3. **Output:** optionally drop a folder on the window, or click the *Output*
   zone to choose where the result is saved. By default it is saved next to the
   input file.
4. The model appears in the **3D preview** and its check report on the right.
   Look at it, then press **Convert**.

Both zones have a format selector; for now it only offers STL (input) and STEP
(output).

**Navigating the 3D preview**

| Action | Effect |
|---|---|
| Drag with the left button | Rotate |
| Mouse wheel | Zoom in and out |
| Shift + drag, or drag with the right or middle button | Pan |
| Double-click, or the **Fit** button | Frame the whole model |
| **Z up / Y up** selector | Which model axis points up (STL does not say; Fusion exports Y-up by default) |

Surfaces seen from behind are tinted orange. On a closed, correctly oriented
model they stay hidden, so seeing orange means holes or flipped triangles.
The preview needs OpenGL 3.1 or newer.

### Command line

```text
openstl info model.stl                   check the model and print a report
openstl convert model.stl -o part.step   convert (output defaults to model.step)
openstl model.stl                        shorthand for `convert`
```

Example report:

```text
$ openstl info model.stl
File          : model.stl (binary STL)
Triangles     : 1998000
Vertices      : 999002
Bounding box  : 2 x 2 x 2 (STL has no units)
Surface area  : 12.566314
Volume        : 4.188752
Shells        : 1
Watertight    : yes
Orientation   : consistent

Verdict: valid closed solid.
```

Exit codes: `0` success, `1` the command failed, `2` wrong usage.

## What is supported

| Area | Status |
|---|---|
| Read STL, binary and ASCII (format detected automatically) | Working |
| Mesh check: watertightness, holes, flipped triangles, non-manifold edges, degenerate triangles, shells, area, volume | Working |
| Command line (`info`, `convert`) | Working (`convert` stops after the check) |
| Drag-and-drop window with input/output zones | Written and compiled for Windows, not yet run on a real Windows PC |
| 3D preview: rotate, zoom, pan, fit, choice of up axis | Written and compiled for Windows, not yet run on a real Windows PC |
| **STEP export** | **Not available yet (milestone M1)** |
| Windows | Supported target |
| Linux | Command line builds, passes its tests and runs; GUI not yet |
| macOS | Not tested yet |

Speed: reading and checking a binary STL with 2 million triangles (95 MB) takes
about 0.7 s on a single thread (measured on the development server).

Known limits of the input: STL files carry **no units**, so sizes are reported
without one; curved surfaces are stored as flat triangles, so they are only
approximated.

## Roadmap

| Milestone | Goal | State |
|---|---|---|
| **M0** | Project skeleton, STL reader, mesh validation, command line, minimal GUI | Done |
| **M0.5** | 3D preview of the loaded model (rotate, zoom, pan) | Done, to be tried on Windows |
| **M1** | STEP export of the mesh as a faceted solid (each triangle becomes a planar face) | Next |
| **M2** | Merge coplanar triangles into real planar faces | Planned |
| **M3** | Recognise cylinders, cones, spheres and tori (holes, fillets) | Planned |
| **M4** | Regularise geometry (parallel, perpendicular, coaxial, equal radii) and report the deviation from the original mesh | Planned |
| **M5** | Free-form regions as NURBS patches | Idea |

Later: Linux and macOS builds, more input formats (OBJ, 3MF, PLY) and more
output formats.

A note on expectations: STEP stores geometry, not the feature history of a CAD
program. The result is a solid with exact faces that can be measured and edited
directly (push/pull, fillets, holes), but it will not come with the original
sketches and feature tree.

## Building from source

Requires [Rust](https://rustup.rs): the version used (1.92.0) is pinned in
`rust-toolchain.toml`, so rustup picks it up inside the repository. On Windows,
Rust also needs the MSVC linker, i.e. the *Visual Studio Build Tools* with the
"Desktop development with C++" workload. The setup script below takes care of
all of this.

```text
cargo build --release -p openstl-cli     # command line  -> target/release/openstl
cargo build --release -p openstl-gui     # GUI (Windows) -> target/release/openstl-gui.exe
cargo test                               # core and command-line tests
```

On Windows the C runtime is linked statically (see `.cargo/config.toml`) so the
executables are meant to run on a clean PC without the Visual C++
Redistributable.

### Setting up a Windows machine

After cloning, run the setup script from the repository:

```text
scripts\setup-windows.cmd -Check    only report what is missing
scripts\setup-windows.cmd           install what is missing, then test and build the GUI
```

It looks for Git, rustup (with the Rust version from `rust-toolchain.toml`) and
the Visual Studio Build Tools, installs whatever is missing through `winget`,
checks again, and ends with a smoke test (`cargo test` and a debug build of the
GUI). Rust libraries are downloaded by Cargo on the first build, so nothing else
is needed. Good to know:

- The Build Tools are several GB and the Visual Studio installer asks for
  administrator rights. If the PC belongs to a company, check the licence terms
  of the Build Tools first.
- If `winget` is missing, the script prints where to download each tool.
- It has not been run yet (the development server has no Windows or PowerShell),
  so `-Check` is a good first step.
- For the first run of the GUI use `cargo run -p openstl-gui`: that debug build
  keeps a console window where start-up errors are printed, which the release
  build does not have.

## Documentation

- [Architecture and technology choices](doc/architecture.md)
- [Git workflow and commit conventions](doc/git-workflow.md)
- [Changelog](doc/changelog.md)

## License

Apache License 2.0, see [LICENSE](LICENSE).
