# Building from source

Part of the [Solidify documentation](../README.md#documentation).

Requires [Rust](https://rustup.rs): the version used (1.92.0) is pinned in `rust-toolchain.toml`, so rustup picks it up inside the
repository. On Windows, Rust also needs the MSVC linker, i.e. the *Visual Studio Build Tools* with the "Desktop development with
C++" workload (the setup script below takes care of all of this); on Linux a C linker (`cc`), on a Mac Xcode or its Command Line
Tools.

```text
cargo build --release -p solidify-cli     # command line  -> target/release/solidify
cargo build --release -p solidify-gui     # the window    -> target/release/solidify-gui (.exe on Windows)
cargo test                                # core, view and command-line tests
cargo test --workspace                    # and the window's tests (they need no display)
```

`default-members` leave the window out, so a plain `cargo build` or `cargo test` never builds its ~170 crates. The core has two small
dependencies, `miniz_oxide` and `quick-xml`, both only for reading 3MF; the view crate and the command line have none.

The command-line tests (`crates/solidify-cli/tests/cli.rs`) each work in a folder of their own, `target/tmp/own/<name>`, new and empty at every run, so that they run in
parallel and again in the same target folder (`cube.stl` and `cube.obj` both give a `cube.step` next to them). A name belongs to one test: a second test that uses it fails at once.

On Windows the C runtime is linked statically (`.cargo/config.toml`), so the executables are meant to run on a clean PC without the
Visual C++ Redistributable (never tried on one; `scripts/package_windows.py` checks that the programs import neither
`vcruntime140.dll` nor `msvcp140.dll`). The icon and the version information of `solidify-gui.exe` are put in by the Windows
SDK's resource compiler (`rc.exe`, part of the Build Tools workload) through a build script; without it the build still works and only
the icon is missing. The same script runs `git` to say which commit is being built (`0.1.0 (<hash>)` in the version line of the Help
report; `-dirty` when tracked files have changed; just `0.1.0` when there is no `git`, no checkout, or the folder is inside another
project's checkout: a tarball unpacked at the root of another repository would name that repository's commit); it never fails the
build.

```text
python scripts\package_windows.py                # build, check, pack -> dist\windows\solidify-<version>-windows-x86_64.zip (+ .sha256)
python scripts\package_windows.py --no-build     # pack what is already built
python scripts\package_windows.py --check-only EXE...   only the checks, on files
```

The zip holds `solidify-gui.exe`, `solidify.exe`, `LICENSE`, `NOTICE`, `THIRD-PARTY-NOTICES.txt` (as for Linux, so `cargo fetch` runs
first) and a `README.txt` that says how to open a program that SmartScreen stops (the programs are not signed). The script builds
with the folders of the machine mapped away, as the other two do, and refuses a program that holds one or needs the Visual C++
runtime. `python3 scripts/release_check.py package --run FILE` judges any of the three packages
([Making a release](releasing.md)). Run on Windows only by the workflow of GitHub; its tests use stand-in programs
(`python scripts/test_package_windows.py`).

The logo is the mark of the brand, `brand/solidify-mark.svg` (a verbatim copy; `brand/README.md` says where it comes from). Every
asset, and how to make it again (icons, lockups, status pictures, contrast table), is in
[visual-identity.md](visual-identity.md#regenerating-every-asset). The fonts are rebuilt with `scripts/make_latin_fonts.py` and
`scripts/make_cjk_fonts.py` (fonttools) and checked with `scripts/check_fonts.py`; their licences are in
[Fonts in the window](../README.md#fonts-in-the-window).

## Linux

The window builds on Linux with no development package at all: the libraries of X11, Wayland, OpenGL and D-Bus are opened when the
program runs, so building needs no `libx11-dev`, `libgl-dev` or `pkg-config`. `cargo test --workspace` works on a machine with no
display: the window is laid out in memory, and everything that needs a display (the OpenGL drawing, the dialogs, drops, the file
manager) has no test. On Linux (AlmaLinux 8) `cargo test --workspace` gave 1,198 passed, 0 failed and 28 ignored (2026-11-22). **The
window was run by the maintainer on Ubuntu 24.04** over a remote desktop session and works (start, drag and drop, preview, dialogs,
Convert and Show in folder, settings, theme, `install.sh`, the maps, the queue, the Help menu); not tried on other distributions or a
real GPU. The hand tests are in the [Linux study](design/linux-port-study.md).

```text
scripts/package-linux.sh                       # build, check, pack -> dist/linux/solidify-<version>-linux-<arch>.tar.gz (+ .sha256)
scripts/package-linux.sh --no-build            # pack what is already built
scripts/package-linux.sh --check-only BINARY...   only the two checks, on files (options go before the files)
```

- **Build it on an old machine.** A program needs the glibc of the machine that built it (and any newer one). The script refuses a
  binary that needs a glibc newer than `--max-glibc` (2.28 by default: RHEL, Alma and Rocky 8, Debian 10, Ubuntu 20.04 and later) and
  one that links to a library other than glibc's and `libgcc_s` (`--allow-newer-glibc` lifts the first check). Use an AlmaLinux or
  Rocky 8 host or container, or a `manylinux_2_28` image; `cargo zigbuild --target x86_64-unknown-linux-gnu.2.28` is the other way and
  has not been tried. The release is made in an `almalinux:8` container ([Making a release](releasing.md)). A static musl
  program cannot open the libraries the window needs at run time, so the window has no static build.
- **No folder of the build machine in the program.** Both package scripts map the folder of the sources, the cargo home and the home of the user to `.`, `~/.cargo` and `~` while they build (`--remap-path-prefix`; the `RUSTFLAGS` already set are kept), and `package-linux.sh` refuses a program that still holds the first two, in `--no-build` and `--check-only` too.
- **What is in the tarball:** `bin/solidify`, `bin/solidify-gui`, `share/applications/solidify.desktop`, the logo as the scalable icon
  and 64, 128 and 256 pixel PNGs, `LICENSE`, `NOTICE`, `THIRD-PARTY-NOTICES.txt` (written by the script from the licence files of the crates, so `cargo fetch` runs first and
  the first time needs the network; see the [roadmap](roadmap.md#before-any-release-third-party-notices)), a `README.txt` and `install.sh`, which adds the entry and the icons
  under `~/.local/share` for the current user (the `Exec` line holds the whole path of the program, so do not move the folder
  afterwards; it passes `%F`, so a file manager's *Open with* can give the window several files); `./install.sh --remove` takes them
  away. Nothing is system-wide.
- **Needs:** bash, `cargo` (unless `--no-build`), `objdump` and `readelf`, `tar`, `gzip`, `sha256sum`, and Python 3 for the PNG icons.
- **State:** the script built the tarball on glibc 2.28 (its checks passed) and the maintainer started it from the extracted folder on
  Ubuntu 24.04: `install.sh` created the menu entry with the icon. Not tried on other distributions. `scripts/test_linux_scripts.sh`
  checks both scripts on dummy files (`install.sh` works in a folder whose name has a space, an ampersand, a bar or a percent sign and
  refuses one with a double quote, a backtick, a dollar sign or a backslash).

## macOS

```text
xcode-select --install                    # once: the linker, the SDK, lipo, codesign
rustup target add aarch64-apple-darwin x86_64-apple-darwin
scripts/package-macos.sh                  # universal (Apple silicon and Intel), ad hoc signature -> dist/macos/*.zip
scripts/package-macos.sh --arch arm64     # one architecture, a smaller file
scripts/package-macos.sh --check-bundle PATH/Solidify.app   # anywhere: only the structure of a bundle
python3 scripts/make_icns.py              # rebuilds the icon from the logo (needs rsvg-convert and Pillow)
```

- **What it makes:** `solidify-<version>-macos-<arch>.zip` (and its `.sha256`) holding `Solidify.app` (the window), `bin/solidify` (the
  command line, outside the bundle because the two names differ only in case), `LICENSE`, `NOTICE`, `THIRD-PARTY-NOTICES.txt` (as for Linux) and a
  `README.txt`. It builds both targets with `MACOSX_DEPLOYMENT_TARGET=11.0`, joins them with `lipo`, refuses a program that links to
  anything but the system's libraries, makes the bundle with `scripts/make_macos_bundle.py`, signs it **ad hoc** (`codesign --sign -`)
  and zips it with `ditto`. The zip is the only format.
- **Signing.** The project has no Apple Developer account, so the package is not signed with a Developer ID and not notarised: a
  downloaded copy is stopped once by Gatekeeper and the user allows it ([Usage](usage.md#the-window-on-linux-and-macos)). `--sign
  IDENTITY` and `--notarize PROFILE` exist for someone with a certificate of their own and are not planned for the project.
- **When something changes:** after a change of the logo, run `scripts/make_icns.py` (and `scripts/make_icons.py` for the Windows icon)
  and commit `solidify.icns`; when a format is added, add its extension and type to `crates/solidify-gui/assets/macos/Info.plist.in`
  (a test names the formats that are missing).
- **Trying a package without a Mac:** Actions, `macos-check`, Run workflow. It builds the Apple silicon package, checks the bundle,
  converts models with the command line, starts the app and opens a model with the app closed, open and marked as downloaded, on macOS
  15 and 26. It runs by hand only (macOS minutes cost ten times those of Linux); `scripts/macos_app_check.py` says what it looks at.
- **State:** a Mac is needed (the SDK, `lipo`, `codesign` and `ditto` run nowhere else). The window compiles and lints for both targets
  on Linux, and the script runs with stand-ins for Apple's tools (`python3 scripts/test_package_macos.py`: that found a bug in the
  default universal build, fixed). It has also run with the real tools on a GitHub runner (Apple silicon, `--arch arm64`, the bash 3.2 and
  the BSD tools of the system): the package was made, its checks passed, and the app started and loaded a model on macOS 15.8 and 26.7.
  **Not tried:** the universal build, an Intel Mac, a real Mac and a real double click in Finder ([macOS study](design/macos-port-study.md)).

## Tools in `scripts/`

Every Python script has a `test_*.py` and `python3 -m unittest discover -s scripts` runs them (the `verify_step.py` tests need
OpenCASCADE and skip without it).

The scripts that use OpenCASCADE run in a virtual environment, made once with
`python3 -m venv venv && venv/bin/pip install cadquery-ocp numpy` (no compiler needed; `venv/` is not committed) and
launched as `venv/bin/python scripts/NAME.py`.

| Script | What it does | Needs |
|---|---|---|
| `setup-windows.cmd`, `setup-windows.ps1` | Set up a Windows machine (below) | Windows, `winget` |
| `package-linux.sh`, `install-linux-user.sh`, `test_linux_scripts.sh` | The Linux tarball, its user-level installer and the tests of both | see Linux |
| `package-macos.sh`, `make_macos_bundle.py`, `make_icns.py` | The macOS zip, the bundle and the icon (the tests run the script with stand-ins for Apple's tools) | see macOS |
| `package_windows.py`, `release_check.py` | The Windows zip, and the checks of a release: whether the version of the workspace is a new one and has its notes, and the packages of the three systems (hash, files, version everywhere, the command line started) | see Windows above; [releasing](releasing.md) |
| `check_shaders.py` | Compiles, links and draws the two OpenGL programs of the window on Mesa with no display (80 checks: the colour of each look, six model colours, a back face, the colour maps). It says SKIPPED and exits 0 where there is no `libEGL.so.1` (2 with `--require`), and cannot say how a real GPU or driver behaves | Linux with Mesa's EGL |
| `make_status.py`, `readme_images.py`, `make_wordmark.py` | Build the Status section of the README, `doc/status.md` and the pictures from `doc/status.json`; `--check` fails when they are out of date. `make_wordmark.py` writes `wordmark.json` (the outlines of the digits), only when a digit changes | standard library; `fonttools` for the wordmark |
| `make_roadmap.py` | Draw the timeline of the README's Roadmap section (`doc/roadmap/timeline-light.svg` and `timeline-dark.svg`) from the stages written at the top of the script, with the palette of the window; `--check` fails when a picture is out of date, and a phrase that does not fit its column is refused | standard library |
| `make_parts.py`, `verify_step.py` | CAD-like test parts (crossing holes, free-form walls, cavities: `hollow`, `hollow2`, `captive`, `thin`, `nested`, `knife`), and the check of a STEP file against its STL in OpenCASCADE: `--aligned` holds planes, cylinders, cones and tori to 1e-11 (the axes of free-form walls, left as fitted, at 1e-6); `--solids N` and `--voids N`; `--timing`. It judges about 190,000 faces (the model A: 204 s and 3.4 GB, the model E 82 s and 1.6 GB), so run it through a wrapper that limits the load on a shared machine; the comparison of how exactly the directions are parallel or perpendicular grows with the square of the number of faces and is **skipped, and says so**, above about 31,000 distinct directions | `cadquery-ocp`, `numpy` |
| `real_world_report.py` | Measure the recognition on the seven real models of `samples/real-world/` ([README](../samples/real-world/README.md)): faces by kind, loose triangles, the share of triangles in a real face, STEP size, time and memory. `--step` converts as well, `--json FILE` keeps the numbers, `--compare FILE` shows what changed, `--bin FILE` names the program. Run it after any change to the recognition or the writer | standard library, a built `solidify` |
| `check_golden.py` | The golden rule: measures the real models (`--only` for a few) and judges a run against an earlier `--out` file (`--compare`) by the rule of 2026-11-23: a check of `verify_step.py` that fails and did not is WORSE (one that failed already is `known`); the faces and the STEP bytes of a model may rise by 10% at most and fall as they like; over 20 models or more (the corpus) the median of faces now over before must not be above 1.00 (the mean and the models that rise by more than 5% are printed); the declared uncertainty and the largest deviation, in the default mode, stay under 3e-4 of the diagonal of the model (no ceiling with `--nurbs`); for model G, model D and model F also the share of edges one would chamfer that are clean (short chain, no triangle). `--nurbs` measures the opt-in path against a baseline of its own (the faces are read from the converter's output, which has no face report); a check that already failed in the file given to `--compare` is `known`, not worse. `--corpus FOLDER` measures the real models of `corpus.json` in the same way (`--set dev` by default, `test` only at the merge, `all` for a baseline; a refusal, a crash or a timeout is a row, never the end of the run; the clean-edge count is of the circles only), with a baseline of its own. Each row also runs `check_fidelity.py`: in the default mode a failure the baseline did not have is WORSE, with `--nurbs` it only informs (worst ratio) and excuses a bounding-box failure of `verify_step.py` when it passes; it costs minutes and gigabytes on the big models (the whole row of the model E, `--jobs 1`: 6.4 min and 4 GB; the dev corpus in the default mode: 8 min with `--jobs 4`) and `--no-fidelity` skips it; a baseline made without it counts its failures as new. `--jobs N` measures N models at a time, each in a folder of its own, with the rows in the order of the models and the same numbers (`--memory-gb`, 16, holds the checks of a big model back until the models that run leave the memory it needs: about 0.5 GB plus 120 times the STEP file); the four checks of a file run from one process that reads it once (`check_step.py`) | `cadquery-ocp`, `numpy`, a built `solidify` |
| `check_step.py` | The process that `check_golden.py` starts for each STEP file: it reads the file once (a third to a half of what the checks of a big file cost) and runs `verify_step.py`, `check_fidelity.py`, `check_exactness.py` and `probe_edit.py --clean` each in a child of its own, as the script would run alone, from the shape as it was read: the same numbers, and a crash or a timeout of one check ends one child. Not for use by hand | `cadquery-ocp`, `numpy` |
| `check_exactness.py` | How exact a STEP file is for a CAD kernel, as INFORMATION: the share of the corners that are more than a micron from the surfaces around them and the angle at the joints of tangent edges (what decided a 1 mm fillet in Fusion: 85% where the corners were within 1e-6 mm, 43% above 1e-5 mm). It also counts the faces that are tangent in the design (normals within a degree along their edge, plane against plane left out) whose normals differ by more than 1e-5 degrees, by pair of surfaces: the angle that Press/Pull of a face beside them fails over (97% where it is exact, 65% where it is not). It is a column of `check_golden.py` (`off%/joint/tan`, `--no-exactness` skips it) and never makes a run worse | `cadquery-ocp` |
| `fetch_corpus.py` | Downloads the models of `corpus.json` (public mesh, 65 models and 50 MB: 35 `dev` and 30 `test`) from `huggingface.co` into one folder, checks the SHA-256 of each and never goes over 80 MB; the models are never part of the repository, delete the folder when done. A `test` model that was used to work on goes to `dev` and a new one of the same kind and about the same size takes its place in `test`, chosen from the public mesh tables before it is converted or looked at (one model per source object, a closed manifold mesh of one piece) | the stdlib, a network |
| `check_invariance.py` | Does the same part give the same result wherever it sits, turned or in another unit? Converts it as it is and turned (two angles), times 0.1, 10 and 25.4, moved far from the origin (listed apart, a known gap) and, for a file rounded to a lattice, re-rounded, and says per variant the faces, bytes, largest deviation, declared uncertainty and the verdict of `verify_step.py`, as a ratio to the original: faces outside 0.9 to 1.1 are an ANOMALY (exit 1). With `--bin old=A --bin new=B` it measures both and lists what the second makes worse | `cadquery-ocp`, `numpy` |
| `probe_edit.py` | Chamfers and fillets of 1 and 0.2 mm on the edges of a STEP file, one at a time, in OpenCASCADE: which work and why not (the tangent chain, the faces, how a circle sits on its face); `--clean` counts the clean edges | `cadquery-ocp` |
| `edit_kpi.py` | The editability of a STEP file as a number: the share of its candidate edges (two faces, 2 mm, 20 degrees) that a chamfer of 1 mm and of 0.2 mm goes through in OpenCASCADE, in all and by class of edge and of the two faces (`plane-cylinder`, `triangle`, ...), with why the rest fails (a triangle next to, along or at the ends of the chain, a face narrower than twice the chamfer, a chain cut in pieces); in parallel (`--workers`), sampled by `--seed`. `--unify` measures again after `ShapeUpgrade_UnifySameDomain`, the ceiling of merging the faces and edges of one surface: on the model F, model G, model D and model C it moves the 1 mm rate by one point at most (model F 0% before and after) and on the dev corpus by 0 points in the median (15 on the best of 16 models). Read the rate against the original CAD parts: 46 printer parts from the public CAD repositories reach 30% at 1 mm and 79% at 0.2 mm (64% of their edges touch a face narrower than 1 mm); where the faces are wide enough our files chamfer like them (73% against 65% at 1 mm, 81% against 82% at 0.2 mm). The count of `probe_edit.py --clean` does not predict the rate (a whole cylinder has three edges and counts as a triangle) | `cadquery-ocp` |
| `fusion_compare.py` | What a report of the Fusion probe says about the DIFFERENCE between the original STEP and ours (tests that the probe skipped are left out, a hang of Fusion counts as a failure apart): it pairs the edges and faces of `NAME__original.step` and `NAME__ours.step` by place and counts, per test, both worked, only ours failed, only the original failed (a limit of Fusion), both failed; for a failure of ours alone it says what differs (the tangent chain of another length, a loose triangle, a face with many more edges). On the second kit (9 parts): the 30 faces of Press/Pull that are the same in both files behave the same, and the 9 fillets of 1 mm that fail only on ours all have a chain of another length | stdlib |
| `fusion_survey.py` | What a report of the probe 1.4 says per part about ours, the original and the B-spline variant (`PART__ours`, `__original`, `__nurbs`): the matrix of the API, faces by surface type, tangent chains of faces and edges as Fusion sees them (`--faces` pairs ours and the original by place and counts the curved faces that are alone in ours and in a chain in the original), volume and area against the original, the fidelity that Fusion measured, the round trip through STEP, how often each test worked and the seconds. A `stesso riferimento: falso` is not always ours: Fusion applies the placement that a SolidWorks Y-up STEP lists in its shape representation (the original of `part-25` comes in turned by a quarter, OpenCASCADE and our files do not), so the 10 to 35 mm of that part with the same volume say nothing about ours | standard library |
| `fusion_pairs.py` | The one command to read the report of a complete run (the kit 9): the edge and face tests of ours, `__nurbs`, `__blends` and the original paired by the place id that every target has in its `why` (`@E12`, `@F3`; the report keeps the `why`, so the pairing is by content and `--targets KIT/targets` stops if a target is not the kit's), per stratum and part, with the pairs where only the variant fails (a defect of ours) and Wilson at 95%, ours next to the rounds 7 and 8 with the same criterion; then the survey (`fusion_survey.py`), the fidelity per variant, the battery, the blocks and the slow tests | standard library |
| `kit9/build_final.sh BIN_DEFAULT BIN_NURBS BIN_BLENDS TAG` | The kit of the complete Fusion run, from the medium meshes and the CAD originals of the truth parts to the commit of `last-rev` prepared and not pushed (`kit/`, `KIT.md`, `msg.txt`, `INFO.txt` in a new folder): our file of the program, `__nurbs` (`--nurbs`) and `__blends` (`--blends`) where they differ from it, the original; the places drawn per part (strata of the kit 7 and 8 and the B-spline faces of the variants), the config of `kit_targets.py config --profile full`, the checks (`check-edges` 0 bad, the probe reads the config, at most 150 MB) and an estimate; cached by the bytes of the files, so that a new binary redoes only the parts it changes; `compare_runs.py` compares two runs, `fake_run.py KIT OUT` runs the probe on the kit against the stand-in for Fusion, `an9.py` is `fusion_pairs.py`. It uses the layout of the build server (`KIT9_ROOT`, `KIT9_WORK`) | `cadquery-ocp`, `numpy` |
| `fusion_classes.py`, `class_shares.py` | The class of the flat and cylindrical faces of our STEP file for Press/Pull, from the file and the original alone: `S` (neither of the others), `X` (a joint that should be tangent is off by 1e-5 degrees or more, with a cone, torus or sphere near) or `F` (a facet of a curved face of the original, or next to one). In the fifth round of the probe Press/Pull worked on 91% of the faces of `S`, 73% of `X` where the worst joint is under 0.01 degrees (`Xs`) and 12% from there up (`Xb`, `--list Xb`), and 19% of `F`: `class_shares.py OURS.step ORIGINAL.step ...` gives the shares and the success rate that follows (`expected`) WITHOUT running Fusion, and `fusion_compare.py --kit DIR` the classes of the faces of a report | `cadquery-ocp`, `numpy` |
| `kit_targets.py` | The faces and edges that the Fusion probe should try, as its TARGETS (one JSON per STEP file, with the point of each face or edge in the file's own frame): `census` draws them over many parts by class and structure (every Xb, Xs and S blend corners, S as a control, cylinders by the number of flat faces around, F by subtype; `--same-files` and `--strata`, a fixed `--seed`, files of up to 3,500 faces) and `OLD.step NEW.step ORIGINAL.step` the places where two versions of a part differ (class, joint or surface moved, face only in one, and the edges along their tangent chains); `edges OURS.step ORIGINAL.step ...` the sharp edges of our files by stratum (a chain of chords where the original has one edge, a B-spline, a blend, straight, arc), each with the edge of the original at the same place, and `check-edges KIT` that every edge target lands on an edge of its file; `config KIT --profile smoke\|survey-all\|full` the `config.json` of a kit for the probe 1.4 and the `pair` of each file | `cadquery-ocp`, `numpy` |
| `fusion_metrics.py` | The metrics that predict a failure in Fusion, for our STEP files and their originals WITHOUT running Fusion (what the probe's rounds 4 to 6 found: the structure around a face, the flat faces around a curved one, a curved face found in part, straight edges written as chords): the classes `S`/`Xs`/`Xb`/`F` and how many are blend corners, the curved faces by fan-out of flat faces and by how much of the original's they cover, the chords, and an EXPECTED share of Press/Pull, of the 0.2 mm chamfer and of the 1 mm fillet from the shares the probe measured ([the estimate](design/rounds-design.md#judging-a-change-without-fusion-fusion_metricspy)). `fusion_metrics.py [--json F] [--jobs N] OURS.step ORIGINAL.step ...`, and `--compare OLD_DIR NEW_DIR --originals DIR` for the difference of every metric between two folders of `NAME.step` (the gate of a change of recognition or of writing) | `cadquery-ocp`, `numpy` |
| `fetch_truth.py`, `truth_bench.py` | The truth bench: real CAD parts of open 3D-printer repositories (`truth.json`: STEP files of public CAD projects, GPL-3.0, never part of this repository) are meshed by OpenCASCADE at three qualities (fractions of the diagonal of the part), converted by the `solidify` that `--bin` names and compared with the TRUE faces and edges of the STEP file: per face recovered, in pieces, merged, loose triangles; per edge one or a chain; the chamfers of 1 and 0.2 mm that still work; for free-form faces, how far they lie from the true surface against how far the mesh does. It tells what the mesh cannot give (wrong only with a coarse mesh) from a defect (wrong with a fine one). `fetch_truth.py --dir FOLDER` fetches the files (SHA-256, 5 GB limit), and the STL that the repository holds for six of them; `truth_bench.py run --bin SOLIDIFY --files FOLDER --work FOLDER [--modes default,nurbs,blends]`, `report --work FOLDER`, `features --files FOLDER` (no path is built in: the folders and the converter are arguments) | `cadquery-ocp`, `numpy` (VTK comes with it), a built `solidify` |
| `fusion/SolidifyProbe/` | A script of Autodesk Fusion, not of Python: tries chamfer, fillet and Press/Pull on the STEP files of a folder and writes a report ([below](#fusion-probe)). Its tests, `test_fusion_probe_logic.py` and `test_fusion_probe_flow.py` (against a fake `adsk`), run anywhere | Fusion; Python 3 for the tests |
| `check_distance.py` | The distance of the STL vertices from the faces of the STEP, measured again by OpenCASCADE and compared with the `Deviation:` line of the converter (sampled on big models) | `cadquery-ocp`, `numpy` |
| `check_fidelity.py` | A STEP file against its STL in both directions, between the corners too, with the face to blame: every point of every face (tessellated at a quarter of the declared uncertainty, on the surface) against the nearest triangle of the mesh, every corner, edge middle and triangle centre of the mesh against the result, the box, the volume, the area, the validity and a torus face that crosses its own axis. The limits are multiples of what the data give (the declared uncertainty, the noise of the f32 numbers, the residual of the face at its corners, the sag of the facets read from the turn of the mesh), never millimetres, and the mesh may be any STL (a fine tessellation of the original CAD part gives the distance from the true surfaces). It sees what the deviation of the vertices and `verify_step.py` cannot: a surface that leaves the mesh between corners that lie on it (the `--nurbs` B-spline faces of model F and model C do, by 0.3 and 0.45 mm; the facets cannot say whether that is wrong, so on a B-spline face it is information). `python scripts/check_fidelity.py model.stl model.step [--json F] [--all]`, or `fidelity(stl, step)`; exit 1 on FAIL; 200,000 points against 80,000 triangles in 8 s | `cadquery-ocp`, `numpy` |
| `step_stats.py` | Where the bytes of a STEP file go (entities and bytes by type, what the bytes are made of, how many entities repeat another). A 150 MB file takes about two minutes | standard library |
| `make_3mf.py`, `make_obj.py`, `make_ply.py` | Write an STL as a 3MF, an OBJ or a PLY in many variants, to try the readers | Python 3, `numpy` |
| `make_3mf_slicers.py` | Write 14 synthetic 3MF packages in the layouts of PrusaSlicer, Bambu Studio, OrcaSlicer and Cura (modifiers, mirrors, copies, items not printable), each with a promise of what a reader must do: `python scripts/make_3mf_slicers.py OUT_DIR --check path/to/solidify` runs `solidify info` over them and exits 1 if any differs; `--list`, `--stl MODEL.stl`. The only real slicer file is the Bambu Studio one of the samples ([the audit](design/3mf-audit.md)) | standard library; a built `solidify` for `--check` |
| `make_batch.py` | Builds a mixed folder of models in the four input formats (damaged, refused, text with few digits, free-form walls), converts it in one batch and checks the results with OpenCASCADE: `python make_batch.py WORKDIR [--solidify PATH]` | `cadquery-ocp`, `numpy`, a built `solidify` |
| `make_icons.py`, `make_latin_fonts.py`, `make_cjk_fonts.py`, `check_fonts.py`, `make_lockups.py`, `contrast_table.py` | The icons, fonts, lockups and contrast table ([visual-identity.md](visual-identity.md#regenerating-every-asset)) | Pillow, `fonttools`, a browser or `rsvg-convert` |
| `collect_feedback.py` | Sum up the Help-menu reports that come in as GitHub issues (below) | standard library; no token |
| `license_headers.py`, `make_third_party_notices.py` | Check or add the licence headers of the source files; write `THIRD-PARTY-NOTICES.txt` ([licensing](licensing.md)) | standard library |

## Fusion probe

`scripts/fusion/SolidifyProbe/` does what the maintainer did by hand in Fusion. Install it with **Utilities > Scripts and Add-Ins >
Scripts > + > add existing** (the folder `SolidifyProbe`), run it and choose the folder with the STEP files. It first builds a block
with a hole and chamfers it (if that fails the script is wrong, not the models, and it says so); then, for each `*.step` and
`*.stp`, it imports the file into a new document that is never saved, counts faces by surface type and tangent chains, and tries
chamfer (1, 0.2, 0.05 mm), fillet (1, 0.2 mm) and Press/Pull (+-0.1 mm) on the same fixed sample of edges and faces every time,
undoing each. Nothing is saved or sent. The reports end in `~/SolidifyProbe/`: `fusion_report.md` to read, `fusion_report.json` to
send, `fusion_progress.jsonl` with a line before each operation (the last line says where Fusion hung). Folders, the limit of
120 s per model and the sample size are in `config.json` beside the script (a `config.json` inside the folder of the STEP files replaces it, so that a kit brings its own settings; its `files` key gives the settings of the files whose name starts with a prefix, so that one kit mixes the import only, the full probe and a census of faces). **It has never run in Fusion**: the names were checked
against the API reference and the flow against a stand-in for `adsk`.

Press/Pull on a file of thousands of faces can take from seconds to 1,142 s (one of 21,121 tests of rounds 4 to 6), and in round 6 Fusion
hung for good inside one call, losing the last file of the kit. Neither can be foretold from the face (its edges and area do not matter;
the size of the file does), so the script accounts for them:

- **After a block** (Fusion stops answering and is closed by hand, or by `SolidifyWatch.ps1`): reopen Fusion, run the script again and
  choose the same folders. It finds the unfinished run in the report folder (`status` `in_corso`, same folder, same files, each of the
  size it had: a file replaced by another of the same name is another kit) and asks "Riprendere la prova interrotta?", yes by default
  (`"resume": true` or `false` in `config.json` answers in advance). Starting again over an unfinished report (the answer No, `false`,
  another kit) does not wipe it: `fusion_report.json`, `.md` and `fusion_progress.jsonl` are renamed to `NAME.old-YYYYMMDD-HHMMSS` and
  the new report says so. The test that Fusion did not return from becomes `{"ok": false, "hang": true}`, what is done is not
  done again, the model is imported again and goes on with the next test; the top of `fusion_report.md` counts the blocks and says where.
  This works because the plan (the sample and the targets) is in the report before the first test of a model and the report is saved
  after every test (at most every ten times its own cost; a rename that fails for a moment, as it does on Windows when something
  has the file, is tried three times). A stop outside a test (import, scan) ends that model as `parziale` and the run goes on with
  the next one.
- **Slow tests**: a test longer than `slow_s` (10 s) leaves the other tests of the same face or edge as `{"skipped": "lenta"}`; an operation that has used `op_budget_s` (240 s,
  blocks not counted) in a file is skipped for the rest of THAT file, so ours and the original get the same seconds (1.4's `slow_max` cut a file after 3 slow tests: 1,303 tests of round 9,
  the original of a pair before ours). A block is the file's own too: a check or battery test that hung is skipped only there. Both keys can be set per file (`files`); `seconds` is the time of creating the feature, not of its undo.
- **Targets**: instead of the random sample, the kit says which faces and edges to try. For `NAME.step` the script reads `targets/NAME.json`
  beside `config.json` if it exists and tries only those; the entry of `files` can name another file (`"targets"`, a path relative to
  the kit) or ask for the random sample too (`"targets_only": false`). The file is `{"schema": "solidify-probe-targets", "version": 1,
  "faces": [{"point_mm": [x, y, z], "kind": "plane|cylinder|cone|torus|sphere|bspline|other|any", "area_mm2": 12.3, "why": "..."}], "edges": [{"mid_mm": [x, y, z], "length_mm": 4.2,
  "kind": "line|circle|arc|bspline|other|any"}]}` with the coordinates of the STEP file (the point is tried as it is and turned, since Fusion
  turns a file whose axis up is Y). Each target is found by the component's `findBRepUsingPoint` within 1e-4 of the diagonal, its kind is checked (`any` takes
  whatever type Fusion gives it: it reads a B-spline that follows a conic back as an arc or an ellipse, in round 7 14 of the 16 spline edges
  of two parts, so `kit_targets.py` writes `any` for them), and it goes in `sample.faces` or `sample.edges` with `target` (`found`,
  `declared` kind, `why`, `asked_mm` (the length in mm or the area in mm2 that the list asked for, next to the `length_mm` or `area_mm2` found: the one
  nearest in size is taken and none is ever refused, so the analysis can drop the doubtful ones), and `reason` if not found; the type found is the `curve` of an edge and the `class` of a face); `targets` of each model says where the list came from
  and how many were found. A list that is missing or does not read, or a search that fails with an error on every target, gives a warning
  and the random sample.
- **A big file is not a block**: during the scan and the search for the targets the window changes its text ("scansione: facce 12000 di
  16599, spigoli ...", "bersagli: leggo gli spigoli 4000 di 13594", "cerco il bersaglio 3 di 8") and `fusion_progress.jsonl` gets a
  `scan_progress` line every 5 s or so, a `target_index` line the same way while the edges or faces of a list are read (only the kind that
  the list has targets of; the tempId of an edge costs about 11 ms on a big file and the scan has read one edge in every `ceil(edges / max_scan_edges)`, so only the others are read: 27,188 edges, 313 s of round 8 become about 157 s, expected and not yet measured), and for each target a `target_search_start` line before the search (so that a Fusion that stops inside it leaves
  it as the last line) and a `target_search` line after (k of N, seconds, found); round 7: a file of 16,599 faces gave 257 s without a line
  and was closed as a block. The report is also written before the search for the targets, so that a block there loses neither the import
  nor the geometry read. Every record of an edge or a face that was found has `geometry_type`, the API class of its geometry
  (`adsk::core::NurbsCurve3D`, `Ellipse3D`...), so that an `altro` says what it is; a target that was not found has none.
- **`SolidifyWatch.ps1`** (Windows PowerShell 5.1, nothing to install; **not tried on Windows**): every 30 s it reads the last line of
  `fusion_progress.jsonl` and, if it is the start of a test and its text has not changed for 240 s (it keeps its own clock: the date
  that Windows shows for a file that Fusion has open can lag), writes `watchdog_kill` and closes Fusion (all of it), so that the run can be
  resumed. It never reopens Fusion or starts the script: neither can be done reliably from outside. Two limits: `-Progress` must be the
  real progress file of the run (with another `output_dir` than the default it watches nothing), and a block in an import or a scan is
  not seen. 240 s would have closed the one test of 1,142 s of rounds 4 to 6 and no other; in round 8 (edges) three fillets of 1 mm out of
  891 took 217 s and 648 s (closed by hand) and 348 s (it came back with `ASM_ACIS_EXCEPTION_ACCESS_VIOLATION`: 240 s would cut it; the next
  slowest took 64 s), all on one piece of OUR chains of chords whose neighbours join it at under 4 degrees (Fusion reads it as a chain of
  one): 3 of the 21 such pieces, while 16 of those 21 fail or work in under a second. That pattern is all that was found (the radius of
  curvature against the 1 mm, the length, the size of the faces and of the neighbours separate nothing: about twenty features, 3 events), so
  no test is skipped or moved on it; OpenCASCADE fails all three in a second without hanging. Run the watcher with a kit that fillets chains.
- **1.4: the survey, the fidelity and the battery** (off unless `config.json` lists them; **none of it has run in Fusion**: the first run partly finds out the API, and the table "Matrice delle API" at the top of the report says for each check and test `ok`, `api_missing: Class.name` or the error text). `survey` lists the checks that only read the model, in the order they run (a block loses the last first): `census` (faces by surface type, edges by curve, the 20 smallest, slivers by fraction of the area), `chains` (`tangentiallyConnectedFaces` and `Edges` over ALL faces and edges, a row per face to pair ours and the original by place), `physical`, `booleans`, `interference` and `hausdorff` (they need the twin file, `"pair": "NAME__original.step"` in the `files` entry of ours: it is brought into the same document, `TemporaryBRepManager` gives the volumes of the intersection and the differences, `measureMinimumDistance` the distance from `hausdorff_points` places of each body to the other, p50/p95/max both ways), `roundtrip` (STEP out, in again), `sections` and `projection` (a sketch made and taken back). `battery` lists `shell`, `draft`, `split_face`, `hole`, `move_face` (on the first `battery_targets` faces of the plan, fewer over `battery_big_faces`) and `scale`, `mirror`, `split_body`, `combine_cut`, `combine_join`, `combine_intersect` (once, on the body), each taken back like Press/Pull. A block inside one of them is that check or test: the resume records it and does not try it again in the run.
- **1.5** (repairs from round 9, **not tried in Fusion**): `chains` asks `tangentiallyConnectedFaces` once per chain (the list is the whole chain, 10,000 of 10,000 faces: reading it for every face cost 286 s on 2,036), compares every `chains_check_every`-th face (20) and stops at `chains_limit_s` (300 s) as `partial`; a block loses no test (`op_end` carries its record, `recovered_tests`); `interference` None, a twin that is an assembly and a face without area are answered; `move_face` is not run (parametric design moves bodies only), `shell` and `draft` only with `battery_v2` (their 1.4 calls failed on the original too), and the report names the battery tests that fail on over 30% of the originals. `fillet_skip_after_chamfer_fail` (off) skips the fillet of an edge shorter than its radius and sharper than 60 degrees where every chamfer failed: on round 9 14 of the 16 blocks (1,430 of 1,704 slow seconds) for 25 of 1,196 working fillets, calibrated on 17 events. The API has no way to stop an operation from a script (only `TrimFeatureInput.cancel`, before `add`): `SolidifyWatch.ps1` is the way.
- **1.6** (`shell_chain`): the shell takes the tangent chain of the face with it (`[true]`, the default: the call and the ids of 1.5), the face alone (`[false]`, id `shell0.5_single`) or both, also per file in `files`; an older copy of the script ignores the key with a warning in the report, and the version is the only way to tell it. The face alone has not run in Fusion yet.
- **Writing a kit**: `kit_targets.py config KIT --profile smoke|survey-all|full`. First `smoke` (the 2 smallest parts, every check, under 20 minutes) to read the matrix and mend the names; then `survey-all` (no operation) or `full` (hours): run `SolidifyWatch.ps1 -StallSeconds 900` beside it (not tried on Windows) and read the report with `fusion_survey.py REPORT.json [--faces]`. A kit of several variants of each part (`NAME__ours`, `__nurbs`, `__blends`, `__original`) puts the same place in the `why` of every file's target (`@E7`, `@F3`: one draw per part, from a seed of the part, so that the unchanged parts keep their targets); `config --profile full --battery-parts A,B` gives the battery to those parts only, and a file whose targets have faces takes only them; read the report with `fusion_pairs.py REPORT.json --targets KIT/targets`.
- **The short kit of the chains (kit 10)**: `kit10/build_chains.sh BIN_DEFAULT [TAG]` makes `__ours` of the 14 parts with most `c-chain` places with EVERY place under the id of the kit 9 (a place stays in even if ours has turned it into another stratum, a new one is numbered after the highest id of any stratum), the three edge tests (chamfer 0.2, single chamfer, fillet 1) and the survey, about 10 minutes of Fusion; Fusion answers the same on the same file, so the originals are those of the round 9 (`--with-originals` adds them): `kit10/an10.py REPORT [--originals REPORT9] [--before REPORT]` gives ours-works over original-works by operation, part and type of our edge with Wilson at 95%, Fusion's chain of ours against the original's and the transitions on the same places (it stops if the pairing is off). `build_chains.py intermediate OUTDIR` makes the kit 10a: the survey of the 85 files of the kit 9, the battery v2 on two parts and the ladder (`kit10/ladder.py`: a rounded corner of 5 mm as one arc, as N chords, as three arcs or a straight side as three pieces, the joints bending by a set angle, convex and concave), read in the table D of `an10.py`.
- **The short kit of the afternoon and the join of the rounds (kit 12, 3 December)**: `kit12/build_kit12.sh BIN_DEFAULT [TAG [--with-originals]]` makes `__ours` of three parts (part-01, part-27, part-17) and three controls, with the places fixed by the ORIGINAL's edge, found in the new file by position: the edges of the CAD on a tangent chain of two or more edges with a curved face (`kit_targets.chain_edges`; Fusion chains 117 of the 159 that it picks) and the places of the kits 9 and 11 (the ids of the round 11 are kept: 217 of 217 found again with the reference binary), the three edge tests and the shell on a few planar faces, 9 minutes of Fusion; without `--with-originals` a place stays only where the round 11 has the CAD's outcome (202 of 489), with it the CAD files too (24 minutes, 35 with blocks). `kit10/join_rounds.py` (or `an10.py --round NAME=REPORT:TARGETS --control NAME`) joins rounds by that position, not by id or stratum, which change from kit to kit: the rounds 9, 10 and 11 on the 163 places where the CAD works give the chamfer on the chain 32, 42 and 44 (20, 26, 27%) and the CAD itself the same outcome at the same place 180 times of 180; `an10.py` also reads the shell (ours ok of tried by part and the pairs where only ours fails: 2 of 50 and 20 of 31 at the round 11). The big kit leaves out the print beds, labels `c-chain` by the original and has the variants on four parts (about 3 hours instead of 8).

## Collecting the reports (feedback)

**Help > Report a problem...** and **Help > Send a request or feedback...** write a report that the person files as a GitHub issue
([Usage](usage.md#reporting-a-problem-or-sending-feedback)). The repository carries what receives them:

- `.github/ISSUE_TEMPLATE/`: `bug_report.md` (title `[Problem] `, label `bug`) and `feature_request.md` (title `[Request] `, label
  `enhancement`), with the same block and headings as the window's report, and `config.yml` with `blank_issues_enabled: true` (the
  address that the window opens is a blank issue with a text).
- **`scripts/collect_feedback.py`** reads the issues and writes a **CSV** (UTF-8 with a byte order mark, for a spreadsheet) and a
  **Markdown digest** (counts by kind, format and system, the open problems, requests and feedback, what is left to triage and what
  could not be read). Standard library only, **no token: it never asks for one, reads one or stores one**.

```text
python3 scripts/collect_feedback.py --issues issues.json --md digest.md --csv digest.csv
python3 scripts/collect_feedback.py --repo OrynDesign/Solidify --state open --since 2026-11-01 --md digest.md   (a public repository)
python3 scripts/collect_feedback.py --reports folder-of-zips-and-md-files --csv digest.csv --force
```

The reports come from the GitHub REST API (a public repository, without a token: 60 requests an hour), from files saved with the GitHub
command line (`gh api --paginate repos/OrynDesign/Solidify/issues -f state=all > issues.json`, which has its own login: **the way to
read a private repository, which this is for now**) or from a folder of `.zip` and `.md` files that came by e-mail (`--reports`).
**A file written by Windows PowerShell 5.1 with `>` is UTF-16 with a byte order mark: the script reads it as it is.** A report is read
from its `solidify-report` block, else from the bullet lines of its details, else from the prefix of its title, else from its labels;
what none of them explains is listed as "not parsed". The CSV and the digest are written **only to a file that does not exist yet, or
with `--force`**, never over an input file, and a cell that starts with `=`, `+`, `-` or `@` gets an apostrophe, so that a title
written by anybody cannot run in a spreadsheet. Not tried against the private repository; the triage by hand and the labels to create
are in [the design note](design/feedback-design.md).

## Setting up a Windows machine

After cloning, run the setup script from the repository:

```text
scripts\setup-windows.cmd -Check    only report what is missing
scripts\setup-windows.cmd           install what is missing, then test and build the GUI
```

It looks for Git, rustup (with the Rust version from `rust-toolchain.toml`) and the Visual Studio Build Tools, installs whatever is
missing through `winget`, checks again, and ends with a smoke test (`cargo test` and a debug build of the GUI). Rust libraries are
downloaded by Cargo on the first build. Good to know:

- The Build Tools are several GB and the Visual Studio installer asks for administrator rights. If the PC belongs to a company, check
  the licence terms of the Build Tools first.
- If `winget` is missing, the script prints where to download each tool.
- It has been run on a Windows 11 PC and installed Rust and the Build Tools. A terminal (or VS Code) that was open before the
  installation does not see `cargo` yet: close it and open it again, or refresh `PATH`. `-Check` is a good first step.
- For the first run of the GUI use `cargo run -p solidify-gui`: that debug build keeps a console window where start-up errors are
  printed, which the release build does not have.
