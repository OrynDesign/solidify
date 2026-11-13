# Building from source

Part of the [openSTL documentation](../README.md#documentation).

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
