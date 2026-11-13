# Building from source

Part of the [openSTL documentation](../README.md#documentation).

Requires [Rust](https://rustup.rs): the version used (1.92.0) is pinned in
`rust-toolchain.toml`, so rustup picks it up inside the repository. On Windows,
Rust also needs the MSVC linker, i.e. the *Visual Studio Build Tools* with the
"Desktop development with C++" workload (the setup script below takes care of
all of this); on Linux a C linker (`cc`), on a Mac Xcode or its Command Line Tools.

```text
cargo build --release -p openstl-cli     # command line  -> target/release/openstl
cargo build --release -p openstl-gui     # the window    -> target/release/openstl-gui (.exe on Windows)
cargo test                               # core, view and command-line tests
cargo test --workspace                   # and the window's tests (they need no display)
```

`default-members` leave the window out, so a plain `cargo build` or `cargo test` never builds
its ~170 crates. The core has two small dependencies, `miniz_oxide` and `quick-xml`, both only
for reading 3MF (a ZIP package of XML); the OBJ and PLY readers are written by hand, and the view
crate and the command line have none.

On Windows the C runtime is linked statically (see `.cargo/config.toml`) so the
executables are meant to run on a clean PC without the Visual C++
Redistributable. The icon and the version information of `openstl-gui.exe` are
put in by the Windows SDK's resource compiler (`rc.exe`, part of the Build Tools
workload above) through a build script; without it the build still works and
only the icon is missing.

The logo and the icon are drawn in `doc/logo/openstl-logo.svg` and the two
simplified drawings in `crates/openstl-gui/assets/icons/`;
`scripts/make_icons.py` (Pillow and Edge or Chrome) turns them into `openstl.ico`
and the window icon. The fonts are rebuilt with `scripts/make_latin_fonts.py` and
`scripts/make_cjk_fonts.py` (fonttools) and checked with `scripts/check_fonts.py`,
see [Fonts in the window](../README.md#fonts-in-the-window).

## Linux

The window builds on Linux with no development package at all: the libraries of X11, Wayland,
OpenGL and D-Bus are opened when the program runs, so building needs no `libx11-dev`, `libgl-dev`
or `pkg-config` (the build was repeated with `pkg-config` made blind). The test binary links
only to glibc. `cargo test --workspace` works on a machine with no display: the window is laid
out in memory, and everything that needs a display (the OpenGL drawing, the dialogs, drops, the
file manager) has no test. **The window itself has never been run on Linux**; the hand tests are in
the [Linux study](linux-port-study.md).

To pack a tarball:

```text
scripts/package-linux.sh                       # build, check, pack -> dist/linux/openstl-<version>-linux-<arch>.tar.gz (+ .sha256)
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
- **What is in it:** `bin/openstl`, `bin/openstl-gui`, `share/applications/openstl.desktop`, the
  logo as the scalable icon and 64, 128 and 256 pixel PNGs (cut out of `openstl.ico` with
  Python 3), `LICENSE` (no third-party notices yet: see the [roadmap](roadmap.md#before-any-release-third-party-notices)),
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
scripts/package-macos.sh --check-bundle PATH/openSTL.app   # anywhere: only the structure of a bundle
python3 scripts/make_icns.py              # rebuilds the icon from the logo (needs rsvg-convert and Pillow)
```

- **What it makes:** `openstl-<version>-macos-<arch>.zip` (and its `.sha256`) holding
  `openSTL.app` (the window; `Contents/MacOS/openSTL`, `Info.plist`, `PkgInfo` and the icon
  `openstl.icns`), `bin/openstl` (the command line, outside the bundle because the two names differ
  only in case), `LICENSE` (no third-party notices yet: see the [roadmap](roadmap.md#before-any-release-third-party-notices))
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
  `scripts/make_icons.py` for the Windows icon) and commit `openstl.icns`; when a format is
  added to the program, add its extension and type to
  `crates/openstl-gui/assets/macos/Info.plist.in` (a test names the formats that are missing).
- **Not done:** a Mac is needed (the SDK, `lipo`, `codesign` and `ditto` run nowhere else). The
  window compiles and lints for both targets on Linux (clippy, no linker); the script was checked
  with `bash -n`, `--help` and its refusals, the bundle with a stand-in program, and the whole script,
  from its first line to its last, with stand-ins for Apple's tools that print what the real ones print
  (`python3 scripts/test_package_macos.py`: that found a bug in the default universal build, fixed). It
  **has never been run with the real tools**, and not under the bash 3.2 and the BSD tools of macOS.
  The details, the hand tests and the risks are in the [macOS study](macos-port-study.md).

## Tools in `scripts/`

| Script | What it does | Needs |
|---|---|---|
| `setup-windows.cmd`, `setup-windows.ps1` | Set up a Windows machine (below) | Windows, `winget` |
| `package-linux.sh`, `install-linux-user.sh`, `test_linux_scripts.sh` | The Linux tarball, its user-level installer and the tests of both on dummy files | see Linux; the test needs bash and `readelf` |
| `package-macos.sh`, `make_macos_bundle.py`, `make_icns.py`, `test_package_macos.py`, `test_make_macos_bundle.py` | The macOS zip, the bundle and the icon, and their tests (the packaging script runs with stand-ins for Apple's tools, on any system with bash) | see macOS; the tests need only Python 3 and bash |
| `check_shaders.py` | Compiles, links and draws the two OpenGL programs of the window on Mesa with no display (an offscreen EGL context, a software renderer; the plain preview and the colour maps; every uniform and attribute the Rust code asks for; four kinds of pixel against what the Rust says): 52 checks. It says SKIPPED and exits 0 where there is no `libEGL.so.1` (2 with `--require`). It cannot say how a real GPU or driver behaves | Linux with Mesa's EGL, Python 3.6 or later |
| `make_status.py`, `readme_images.py`, `test_make_status.py` | Build the Status section of the README, `doc/status.md` and the pictures from `doc/status.json` and the palette of the window; `--check` fails when they are out of date; `python -m unittest discover -s scripts` | Python 3.6 or later, standard library only |
| `make_wordmark.py` (writes `wordmark.json`) | The outlines of the words and digits of the README pictures, from the window's fonts | `fonttools`; only when a word changes |
| `make_parts.py`, `verify_step.py` | CAD-like test parts (among them the ones with crossing holes and with free-form walls), and the check of a STEP file against its STL in OpenCASCADE (the volume of free-form walls from a fine tessellation; `--aligned` holds planes, cylinders, cones and tori to 1e-11 and judges the axes of free-form walls, which are left as fitted, apart, at 1e-6) | `cadquery-ocp` (and `numpy`) |
| `make_3mf.py`, `make_obj.py`, `make_ply.py` | Write an STL as a 3MF, an OBJ or a PLY in many variants, to try the readers | Python 3 and `numpy` |
| `make_batch.py` | Builds a mixed folder of models in the four input formats (damaged, refused, text files with few digits, free-form walls), converts it in one batch and checks the results with OpenCASCADE; `python make_batch.py WORKDIR [--openstl PATH]` | `cadquery-ocp`, `numpy`, a built `openstl` |
| `make_icons.py`, `make_latin_fonts.py`, `make_cjk_fonts.py`, `check_fonts.py` | The icons and fonts of the window and the check that every text can be drawn | Pillow, `fonttools` |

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
- For the first run of the GUI use `cargo run -p openstl-gui`: that debug build
  keeps a console window where start-up errors are printed, which the release
  build does not have.
