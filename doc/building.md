# Building from source

Part of the [Solidify documentation](../README.md#documentation).

Requires [Rust](https://rustup.rs): the version used (1.92.0) is pinned in
`rust-toolchain.toml`, so rustup picks it up inside the repository. On Windows,
Rust also needs the MSVC linker, i.e. the *Visual Studio Build Tools* with the
"Desktop development with C++" workload (the setup script below takes care of
all of this); on Linux a C linker (`cc`), on a Mac Xcode or its Command Line Tools.

```text
cargo build --release -p solidify-cli     # command line  -> target/release/solidify
cargo build --release -p solidify-gui     # the window    -> target/release/solidify-gui (.exe on Windows)
cargo test                                # core, view and command-line tests
cargo test --workspace                    # and the window's tests (they need no display)
```

`default-members` leave the window out, so a plain `cargo build` or `cargo test` never builds
its ~170 crates. The core has two small dependencies, `miniz_oxide` and `quick-xml`, both only
for reading 3MF (a ZIP package of XML); the OBJ and PLY readers are written by hand, and the view
crate and the command line have none.

On Windows the C runtime is linked statically (see `.cargo/config.toml`) so the
executables are meant to run on a clean PC without the Visual C++
Redistributable. The icon and the version information of `solidify-gui.exe` are
put in by the Windows SDK's resource compiler (`rc.exe`, part of the Build Tools
workload above) through a build script; without it the build still works and
only the icon is missing. The same script of the window runs `git` to say which commit is being built
(`0.1.0 (ab12cd3)` in the version line of the Help menu's report; `-dirty` when tracked files have changed;
just `0.1.0` when there is no `git`, no checkout, or the folder is inside another project's checkout: a tarball
unpacked at the root of another repository would name that repository's commit); it never fails the build.

The logo is the mark of the brand, `brand/solidify-mark.svg` (a verbatim copy; `brand/README.md`
says where it comes from). `scripts/make_icons.py` (Pillow, and Edge or Chrome, or `rsvg-convert`
with `--renderer rsvg`) derives the simplified drawings the icons are made from (the two in `crates/solidify-gui/assets/icons/`; the mark itself serves for the large sizes) and turns them into `solidify.ico`
and the window icon; `--check` verifies the drawings without a renderer. Every asset, and how to make it
again, is listed in [visual-identity.md](visual-identity.md#regenerating-every-asset). The fonts are
rebuilt with `scripts/make_latin_fonts.py` and
`scripts/make_cjk_fonts.py` (fonttools) and checked with `scripts/check_fonts.py`,
see [Fonts in the window](../README.md#fonts-in-the-window).

## Linux

The window builds on Linux with no development package at all: the libraries of X11, Wayland,
OpenGL and D-Bus are opened when the program runs, so building needs no `libx11-dev`, `libgl-dev`
or `pkg-config` (the build was repeated with `pkg-config` made blind). The test binary links
only to glibc. `cargo test --workspace` works on a machine with no display: the window is laid
out in memory, and everything that needs a display (the OpenGL drawing, the dialogs, drops, the
file manager) has no test. **The window itself has never been run on Linux**; the hand tests are in
the [Linux study](design/linux-port-study.md).

To pack a tarball:

```text
scripts/package-linux.sh                       # build, check, pack -> dist/linux/solidify-<version>-linux-<arch>.tar.gz (+ .sha256)
scripts/package-linux.sh --no-build            # pack what is already built
scripts/package-linux.sh --check-only BINARY...   only the two checks, on files (a file that is missing or not an ELF file is refused; options go before the files)
```

- **Build it on an old machine.** A program needs the glibc of the machine that built it (and any
  newer one). The script refuses a binary that needs a glibc newer than `--max-glibc` (2.28 by
  default: RHEL, Alma and Rocky 8, Debian 10, Ubuntu 20.04 and later) and one that links to a
  library other than glibc's and `libgcc_s` (`--allow-newer-glibc` lifts the first check). Use an
  AlmaLinux or Rocky 8 host or container, or a `manylinux_2_28` image;
  `cargo zigbuild --target x86_64-unknown-linux-gnu.2.28` is the other way and has not been tried.
  A static musl program cannot open the libraries the window needs at run time, so the window has no
  static build; the command line could be one (not tried).
- **What is in it:** `bin/solidify`, `bin/solidify-gui`, `share/applications/solidify.desktop`, the
  logo as the scalable icon and 64, 128 and 256 pixel PNGs (cut out of `solidify.ico` with
  Python 3), `LICENSE` and `NOTICE` (no third-party notices yet: see the [roadmap](roadmap.md#before-any-release-third-party-notices)),
  a `README.txt` with what the desktop has to provide and `install.sh`, which
  adds the entry and the icons under `~/.local/share` for the current user (the `Exec` line holds
  the whole path of the program, so do not move the folder afterwards; the line passes `%F`, so a file
  manager's *Open with* can give the window several files) and `./install.sh --remove`
  takes them away. Nothing is system-wide.
- **Needs:** bash, `cargo` (unless `--no-build`), `objdump` and `readelf`, `tar`, `gzip`,
  `sha256sum`, and Python 3 for the PNG icons (without it the icon is the SVG only).
- **Not done:** the script was checked in part (`bash -n`, `--help`, the checks on a debug test
  binary, the extraction of the icons, `install.sh` with and without `--remove` on dummy files) and, since the
  review of 2026-11-13, by `scripts/test_linux_scripts.sh` (16 checks on dummy files in a temporary folder: `--check-only`
  refuses a missing or non-ELF file, accepts a program that needs only glibc and refuses it below the limit;
  `install.sh` works in a folder whose name has a space, an ampersand, a bar or a percent sign and refuses one with a
  double quote, a backtick, a dollar sign or a backslash). It **has never been run to the end**: no package has
  been made. The sizes and the glibc version
  quoted in the study are those of a debug test binary, not of a release build.

## macOS

```text
xcode-select --install                    # once: the linker, the SDK, lipo, codesign
rustup target add aarch64-apple-darwin x86_64-apple-darwin   # the Rust version is pinned in rust-toolchain.toml
cargo test --workspace --locked           # optional: the window's tests need no display
scripts/package-macos.sh                  # universal (Apple silicon and Intel), ad hoc signature -> dist/macos/*.zip
scripts/package-macos.sh --arch arm64     # one architecture, a smaller file
scripts/package-macos.sh --check-bundle PATH/Solidify.app   # anywhere: only the structure of a bundle
python3 scripts/make_icns.py              # rebuilds the icon from the logo (needs rsvg-convert and Pillow)
```

- **What it makes:** `solidify-<version>-macos-<arch>.zip` (and its `.sha256`) holding
  `Solidify.app` (the window; `Contents/MacOS/Solidify`, `Info.plist`, `PkgInfo` and the icon
  `solidify.icns`), `bin/solidify` (the command line, outside the bundle because the two names differ
  only in case), `LICENSE` and `NOTICE` (no third-party notices yet: see the [roadmap](roadmap.md#before-any-release-third-party-notices))
  and a `README.txt`. It builds both targets with
  `MACOSX_DEPLOYMENT_TARGET=11.0`, joins them with `lipo`, refuses a program that links to
  anything but the system's libraries, makes the bundle with `scripts/make_macos_bundle.py`
  (standard library only; `--check` reads a bundle back), signs it **ad hoc** (`codesign --sign -`)
  and zips it with `ditto`. The zip is the only format.
- **Signing.** The project is free and has no Apple Developer account, so the package is not
  signed with a Developer ID and not notarised: a downloaded copy is stopped once by Gatekeeper
  and the user allows it (see [Usage](usage.md#the-window-on-linux-and-macos)). `--sign IDENTITY`
  and `--notarize PROFILE` exist for someone with a certificate of their own and are not planned
  for the project.
- **When something changes:** after a change of the logo, run `scripts/make_icns.py` (and
  `scripts/make_icons.py` for the Windows icon) and commit `solidify.icns`; when a format is
  added to the program, add its extension and type to
  `crates/solidify-gui/assets/macos/Info.plist.in` (a test names the formats that are missing).
- **Not done:** a Mac is needed (the SDK, `lipo`, `codesign` and `ditto` run nowhere else). The
  window compiles and lints for both targets on Linux (clippy, no linker); the script was checked
  with `bash -n`, `--help` and its refusals, the bundle with a stand-in program, and the whole script,
  from its first line to its last, with stand-ins for Apple's tools that print what the real ones print
  (`python3 scripts/test_package_macos.py`: that found a bug in the default universal build, fixed). It
  **has never been run with the real tools**, and not under the bash 3.2 and the BSD tools of macOS.
  The details, the hand tests and the risks are in the [macOS study](design/macos-port-study.md).

## Tools in `scripts/`

| Script | What it does | Needs |
|---|---|---|
| `setup-windows.cmd`, `setup-windows.ps1` | Set up a Windows machine (below) | Windows, `winget` |
| `package-linux.sh`, `install-linux-user.sh`, `test_linux_scripts.sh` | The Linux tarball, its user-level installer and the tests of both on dummy files | see Linux; the test needs bash and `readelf` |
| `package-macos.sh`, `make_macos_bundle.py`, `make_icns.py`, `test_package_macos.py`, `test_make_macos_bundle.py` | The macOS zip, the bundle and the icon, and their tests (the packaging script runs with stand-ins for Apple's tools, on any system with bash) | see macOS; the tests need only Python 3 and bash |
| `check_shaders.py` | Compiles, links and draws the two OpenGL programs of the window on Mesa with no display (an offscreen EGL context, a software renderer; the plain preview and the colour maps; every uniform and attribute the Rust code asks for; four kinds of pixel against what the Rust says): 80 checks (the colour of each look, six colours a person may choose in Settings > Model colour, a back face, the colour maps). It says SKIPPED and exits 0 where there is no `libEGL.so.1` (2 with `--require`). It cannot say how a real GPU or driver behaves | Linux with Mesa's EGL, Python 3.6 or later |
| `collect_feedback.py`, `test_collect_feedback.py`, `fixtures/feedback/` | Sum up the reports that the Help menu of the window writes and that come in as GitHub issues: a CSV and a Markdown digest (below); the tests (37) read the golden reports that the window's tests also read | Python 3.6 or later, standard library only; no token |
| `make_status.py`, `readme_images.py`, `test_make_status.py` | Build the Status section of the README, `doc/status.md` and the pictures from `doc/status.json` and the palette of the window; `--check` fails when they are out of date; `python3 -m unittest discover -s scripts` runs the tests of all the Python scripts (192 on Python 3.6.8, counted on 2026-11-16 after the 3MF audit: 67 for the status, 37 for the collector, 6 and 5 for the macOS packaging, 41 for `verify_step.py`, 17 for `make_3mf_slicers.py`, 15 for `step_stats.py`, 4 for `real_world_report.py`; 9 of them skip where OpenCASCADE is not installed (8) or where there is no program to try (1), see below) | Python 3.6 or later, standard library only |
| `make_wordmark.py` (writes `wordmark.json`) | The outlines of the digits of the progress bars of the README, from the window's fonts | `fonttools`; only when a digit changes |
| `make_parts.py`, `verify_step.py`, `test_verify_step.py` | CAD-like test parts (among them the ones with crossing holes, with free-form walls and with cavities: `hollow`, `hollow2`, `captive`, `thin`, `nested`, `knife`), and the check of a STEP file against its STL in OpenCASCADE (the volume of free-form walls from a fine tessellation; `--aligned` holds planes, cylinders, cones and tori to 1e-11 and judges the axes of free-form walls, which are left as fitted, apart, at 1e-6; `--solids N` and `--voids N` count the solids and their cavities; `--timing` prints the time of each stage and the peak memory on the standard error). **It judges a result of about 190,000 faces** (it did not finish on one before 2026-11-16): the model A takes 204 s and 3.4 GB, the model E of 76,637 faces 82 s and 1.6 GB, so run it through a wrapper that limits the load on a shared machine. The one comparison that grows with the square of the number of faces, how exactly the directions of the faces are parallel or perpendicular (`--aligned`), is exact up to about 31,000 distinct directions and is **skipped, and says so**, above that. 41 tests (`scripts/test_verify_step.py`): all of them run with OpenCASCADE (`venv/bin/python -m unittest discover -s scripts -p test_verify_step.py`, Python 3.12), 8 skip without it | `cadquery-ocp` (and `numpy`) |
| `real_world_report.py`, `test_real_world_report.py` | Measure the recognition on the seven real models of `samples/real-world/` (see [its README](../samples/real-world/README.md), which holds the table): the faces by kind, the triangles that no surface took, the planar faces of exactly two triangles (the facets of curved surfaces), the share of the triangles in a real face, the size of the STEP file, the time and the memory, in one table. `--step` converts as well, `--json FILE` keeps the numbers, `--compare FILE` shows what changed since an earlier run, `--bin FILE` names the program; a model that cannot be converted is listed with its reason. Run it after any change to the recognition or to the writer; 4 tests | Python 3.6 or later, standard library only, a built `solidify` |
| `step_stats.py`, `test_step_stats.py` | Where the bytes of a STEP file go: the entities and bytes of each type, what the bytes are made of (numbers, type names, references, real numbers, text, white space), how many entities repeat another one, and what a few ways of writing the same file smaller would save. It reads any STEP file, memory-mapped, one statement at a time (a 150 MB file takes about two minutes and a few hundred MB); 15 tests | Python 3.6 or later, standard library only |
| `make_3mf.py`, `make_obj.py`, `make_ply.py` | Write an STL as a 3MF, an OBJ or a PLY in many variants, to try the readers | Python 3 and `numpy` |
| `make_3mf_slicers.py`, `test_make_3mf_slicers.py` | Write 14 synthetic 3MF packages in the layouts of the programs that write 3MF for 3D printing (the layout of the real Bambu Studio file, the production extension, OrcaSlicer parts, PrusaSlicer volumes, Cura's y-up frame, mirrors, copies, items that are not printable), each with a promise of what a reader must do: `python scripts/make_3mf_slicers.py OUT_DIR --check path/to/solidify` runs `solidify info` over them and compares the box, the triangles, the verdict and the words of a refusal with the promise (exit 1 if any differs); `--list` names the cases, `--stl MODEL.stl` uses any model as the part. The only real slicer file is the Bambu Studio one of the samples; the others follow the programs' sources and documentation ([the audit](design/3mf-audit.md)); 17 tests, one of which runs the check when the environment variable `SOLIDIFY` names the program (it was run with the binary of the lead's gate of 2026-11-16: all 14 packages keep their promise) | Python 3.6 or later, standard library only; a built `solidify` for `--check` |
| `make_batch.py` | Builds a mixed folder of models in the four input formats (damaged, refused, text files with few digits, free-form walls), converts it in one batch and checks the results with OpenCASCADE; `python make_batch.py WORKDIR [--solidify PATH]` | `cadquery-ocp`, `numpy`, a built `solidify` |
| `make_icons.py`, `test_make_icons.py`, `make_latin_fonts.py`, `make_cjk_fonts.py`, `check_fonts.py` | The icons of the window, derived from the brand mark (`--renderer {browser,rsvg}`, `--check`), the fonts of the window and the check that every text can be drawn | Pillow (icons), `fonttools` (fonts); a browser or `rsvg-convert` to render the icons |
| `make_lockups.py`, `test_brand.py` | The lockups of `brand/`, made from the upstream ones without the line under the wordmark (`--check` compares), and the tests of the brand files | Python 3.6 or later, standard library only |
| `contrast_table.py`, `test_contrast_table.py` | The contrast of every pair of colours of the window, read from `theme.rs`, as the table of [visual-identity.md](visual-identity.md) (`--check` and `--write`) | Python 3.6 or later, standard library only |

## Collecting the reports (feedback)

**Help > Report a problem...** and **Help > Send a request or feedback...** in the window write a report that the person files as a
GitHub issue ([Usage](usage.md#reporting-a-problem-or-sending-feedback)). The repository carries what receives them:

- `.github/ISSUE_TEMPLATE/`: `bug_report.md` (title `[Problem] `, label `bug`) and `feature_request.md` (title `[Request] `, label
  `enhancement`), with the same block and the same headings as the window's report, and `config.yml` with
  `blank_issues_enabled: true` (the address that the window opens is a blank issue with a text) and a link to the documentation.
- **`scripts/collect_feedback.py`**, which reads the issues and writes a **CSV** (UTF-8 with a byte order mark, for a spreadsheet: number,
  date, state, kind, input, output, system, version, language, surfaces, what was attached, labels, title, address) and a **Markdown digest**
  (counts by kind, by format and by system, the open problems, requests and feedback, what is left to triage and what could not be read).
  Standard library only, **Python 3.6 or later**, **no token: it never asks for one, reads one or stores one**.

```text
python3 scripts/collect_feedback.py --issues issues.json --md digest.md --csv digest.csv
python3 scripts/collect_feedback.py --repo OrynDesign/Solidify --state open --since 2026-11-01 --md digest.md   (a public repository)
python3 scripts/collect_feedback.py --reports folder-of-zips-and-md-files --csv digest.csv --force
```

The reports come from the GitHub REST API (a public repository, without a token: 60 requests an hour; the script says when the limit is
reached, and when the pages asked for were all full), from files saved with the GitHub command line (`gh api --paginate
repos/OrynDesign/Solidify/issues -f state=all > issues.json`, which has its own login: **the way to read a private repository, which
this is for now**) or from a folder of `.zip` and `.md` files that came by e-mail (`--reports`). **A file written by Windows PowerShell
5.1 with `>` is UTF-16 with a byte order mark: the script reads it as it is.** A report is read from its `solidify-report` block, else from
the bullet lines of its details, else from the prefix of its title, else from its labels; what none of them explains is listed as "not
parsed". The CSV and the digest are written **only to a file that does not exist yet, or to one that exists when `--force` is given**, never
over an input file, and a cell that starts with `=`, `+`, `-` or `@` gets an apostrophe, so that a title written by anybody cannot run in a
spreadsheet. Tried for this page on the two golden reports of `scripts/fixtures/feedback/`: the digest and the CSV come out as described
and a second run without `--force` writes nothing and says so (exit 1). Not tried by the author against the real API, a rate limit or the
private repository (a reviewer ran it against a public repository and it parsed 40 issues); the triage by hand and the labels to create are in
[the design note](design/feedback-design.md#7-the-receiving-side-d3).

The tests of the script run with the others: `python3 -m unittest discover -s scripts` (`test_collect_feedback.py`, 37 tests on fixture JSON
written in the shape of the API and on every hostile case the review found; nothing touches the network). They pass on Python 3.6.8 (the
server's system Python) and 3.12.

## Setting up a Windows machine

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
- It has been run on a Windows 11 PC and installed Rust and the Build Tools. A
  terminal (or VS Code) that was open before the installation does not see
  `cargo` yet: close it and open it again, or refresh `PATH` in that terminal.
  `-Check` is a good first step.
- For the first run of the GUI use `cargo run -p solidify-gui`: that debug build
  keeps a console window where start-up errors are printed, which the release
  build does not have.
