# Linux port: decisions and state

The window is the same program on Linux as on Windows. The command line runs on Linux, and the window builds, is linted and
passes its tests there (`eframe`/`egui` 0.35.0, `winit` 0.30.13, `glutin` 0.32.3, `rfd` 0.18.0). The maintainer ran the window on
**Ubuntu 24.04 over a remote desktop session on 2026-11-22**: start, drag and drop of files, preview, dialogs, Convert and *Show in
folder*, settings, theme, `install.sh`, the Deviation and Shapes maps, the queue, a hollow part and the Help menu all work. Not
tried: macOS, any other distribution, a real GPU (the session was remote); which desktop and window system that session used was
not recorded. No system development package is needed to build: the libraries of X11, Wayland, OpenGL and D-Bus are opened when
the program runs, and a binary links only to glibc.

## Decisions, and why

### Window system
`winit` picks Wayland if `WAYLAND_DISPLAY` is set, else X11 if `DISPLAY` is set. **`winit` 0.30 has no file drop on Wayland**
(eframe 0.36 and 0.37 still use the same `winit`), and dropping a model is how the program is used, so `backend.rs` makes the window
open on **X11 under XWayland** when both variables are set. Native Wayland (no XWayland, or forced) has no drop and the console
says so. On native Wayland GNOME draws no title bar, so the program draws an Adwaita-style frame (`wayland-csd-adwaita`).

| Variable | Values | What it does |
|---|---|---|
| `SOLIDIFY_BACKEND` | `x11`, `wayland`, `auto` | The window system. `auto`: X11 when the session has both, else what `winit` finds |
| `SOLIDIFY_GL` | `0`, `1`, `2` | 0: 4x multisampling. 1: none. 2: none, with software rendering. The program raises it by itself after a failure |
| `LIBGL_ALWAYS_SOFTWARE` | `1` | Mesa's own: software rendering; the program sets it on its last start |

Libraries opened at run time: X11 (`libX11`, `libXcursor`, `libXi`, `libxcb`, `libxkbcommon`, `libxkbcommon-x11`), Wayland
(`libwayland-client`, `-cursor`, `-egl`), OpenGL (`libEGL`, `libGL`), dialogs (`libdbus-1`, the program `zenity`). A minimal
container or server has none of them. `wayland-sys` gets its `dlopen` feature through `smithay-clipboard` and `winit`; check
`cargo tree -e features -i wayland-sys` after dependency changes, or the build will need `libwayland-dev`.

### OpenGL
The 3D preview needs GLSL 1.40 (OpenGL 3.1) or OpenGL ES 3.0; below that it says so and the rest of the window works. eframe asks
for a 24-bit depth buffer with **4x multisampling** and a **core 3.3** context (OpenGL ES as a retry). **Remote X desktops** (Xvnc,
X2Go, xrdp) often have only indirect GLX, which stops at OpenGL 1.4: the remedy is `LIBGL_ALWAYS_SOFTWARE=1`.

If the window cannot open (no multisampled visual, no 3.3 context, no driver), the program **starts itself again with `exec`**
(`winit` cannot create its event loop twice): without multisampling, then, if it had sent the window to XWayland on its own
initiative, on native Wayland, then with Mesa's software renderer; five starts at most, then the console says what is missing.
`retry.rs` holds the steps as data. **`eframe` panics** instead of returning an error when `glutin` lists no configuration (EGL and
WGL return an empty list; GLX an error): `session::run` catches the panic and `retry::classify_panic` takes "matching
configuration" or "glutin" in its message for an OpenGL failure (other panics are raised again). The panic of a real driver was
never seen; macOS (CGL) returns an error and is not wired to the catch.

### File dialogs (`rfd`)
The default back end is kept (`xdg-portal`: nothing to build, `libdbus` opened at run time, an XDG desktop portal with a file
chooser (`-gtk`, `-gnome` or `-kde`, **not** `-wlr`), and `zenity` as the fallback; **message boxes always use `zenity`**). The
`gtk3` and `gtk4` back ends were rejected: GTK linked at build and run time breaks "no installation". On Linux and the BSDs each
dialog runs on **a thread of its own** and the window polls for the answer (a light veil, pointer and dropped files ignored, no
second dialog); a desktop that gets no answer from a frozen window offers to kill it. With neither portal nor `zenity`, `rfd`
returns "cancelled": the window says so in a note, Open does nothing and **Convert saves next to the model**, never over a file.
The filters are offered in both cases (`*.stl` and `*.STL`; GTK matches letter by letter), and the save dialog does not add an
extension on Linux, so the window does (`ensure_extension`, without a silent overwrite). No parent window is given to the dialogs
(the veil does the modality). The reset question is a card of the window and needs no dialog.

### Look of the desktop ("PC mode")
`winit` cannot see the desktop theme on Linux (X11 returns none, Wayland only what the program set), so `desktop_theme.rs` asks the
desktop: the portal's `color-scheme` (`dbus-send`, then `gdbus`), then `gsettings` `color-scheme`, then the GTK theme name (a name
with "dark" counts as dark); "no preference" lets the next source speak, and all of them silent gives light. It is applied as
egui's `fallback_theme` and as the title-bar theme, and asked again every three seconds while PC mode is on. **Not covered**: MATE
(`org.mate.interface`), Cinnamon (`org.cinnamon.desktop.interface`) and XFCE (xfconf) keep the theme under other keys and stay
light. A D-Bus crate (`zbus`, `dark-light`) was rejected: many crates, where `dbus-send` is enough.

### Desktop integration
The window id is `solidify` (`with_app_id`: X11 class and Wayland application id), matching
`crates/solidify-gui/assets/linux/solidify.desktop` (`StartupWMClass=solidify`, opens STL files with `%f`), and the icons are the SVG
logo and the PNGs of `solidify.ico`; `install.sh` of the tarball adds them for the user (`--remove` takes them away). Wayland
ignores the window icon, so the desktop entry and the id give it. *Show in folder* tries `dbus-send`
`org.freedesktop.FileManager1.ShowItems` (selects the file) and falls back to `xdg-open <folder>`. Settings live in
`$XDG_CONFIG_HOME/solidify/` or `~/.config/solidify/` (an empty or relative `XDG_CONFIG_HOME` is ignored; a path that is not valid
UTF-8 is not written to the file). The fonts are embedded: no fontconfig. HiDPI is `winit`'s: `Xft.dpi` on X11 (override
`WINIT_X11_SCALE_FACTOR`), `wp-fractional-scale-v1` on Wayland.

### Shipping a Linux binary
- **glibc baseline.** A binary needs the glibc symbols of the machine that built it. The server (AlmaLinux 8, glibc 2.28) is a good
  host: the result runs on RHEL/Alma/Rocky 8 and later, Debian 10, Ubuntu 20.04 and later, Fedora (not Ubuntu 18.04, glibc 2.27). On
  a newer host use an `almalinux:8` or `manylinux_2_28` container, or `cargo-zigbuild --target x86_64-unknown-linux-gnu.2.28`
  (not tried).
- **Static musl: no, for the window**: a statically linked musl program cannot `dlopen`, and the window must open Mesa or NVIDIA's
  glibc libraries. The command line has no dependency and could be a static musl binary (not tried).
- **Tarball**, as built by `scripts/package-linux.sh`: `solidify-<version>-linux-<arch>.tar.gz` and its SHA-256 in `dist/linux`, with
  `bin/`, the desktop entry, the icons, `install.sh`, `README.txt`, `LICENSE`. The script builds with `--locked` and refuses a binary
  that needs a glibc newer than `--max-glibc` (2.28) or links to anything but glibc. It built the tarball on glibc 2.28 and the
  maintainer started it from the extracted folder on Ubuntu 24.04 (`install.sh` created the menu entry with its icon); not tried on
  other distributions. AppImage (cannot bundle the GPU driver, needs FUSE 2) and Flatpak (portals natively, needs a manifest and a
  review) are for later, if at all.
- **Run-time needs**: glibc 2.28 or newer, OpenGL 3.3 (Mesa will do), an X11 or Wayland session, `xdg-desktop-portal` with a back end
  for the desktop, `zenity`, `xdg-utils`.
- **CI** (not built: it touches the repository settings): a Linux job in an old-glibc container running `cargo test --workspace` (the
  window tests need no display) and the release build, a Windows job, a `macos` runner; a smoke test of the real window would need
  `xvfb-run` and Mesa. The maintainer decides.

### macOS, briefly (see [macos-port-study.md](macos-port-study.md))
`winit` uses Cocoa through `objc2` (no run-time library); eframe sets the Dock icon; drag and drop and Retina work in `winit`;
`rfd` uses `NSOpenPanel` and `NSAlert` on the main thread; glutin's CGL tries a 4.1 core, then 3.2 core, then a legacy profile
(if Apple removes OpenGL, the `wgpu` back end is the way out).

## Dependencies added for the port
All pure Rust, no system development package, and the dependency graphs of the Windows and macOS targets did not change. `winit`
0.30.13 with `x11`, `wayland`, `wayland-dlopen` and `wayland-csd-adwaita` (Linux and the BSDs only) brings nine small crates:
`sctk-adwaita` (MIT, it embeds the 31 KB Cantarell font), `tiny-skia`, `tiny-skia-path` (BSD-3-Clause), `ab_glyph`,
`ab_glyph_rasterizer`, `owned_ttf_parser`, `ttf-parser`, `arrayref` (BSD-2-Clause), `strict-num`. `log` is a direct dependency (a
logger that notices when `rfd` could not show a dialog). `eframe` gets `x11` and `wayland` on Linux. A binary distribution must list
the notices of those crates and of Cantarell (SIL Open Font License 1.1 as far as the crate says; it ships no licence file for it).
Considered and not done: `zbus` or `dark-light`, the `gtk3`/`gtk4` back ends, drawing the title bar in egui on every system, `rfd`
`set_parent`.

## Limits and what is not tried
- **Not tried** (the Ubuntu 24.04 session above did not cover them, or did not record them): native Wayland and the Adwaita frame;
  KDE and other desktops; XWayland blur on a scaled Wayland desktop (the first thing to look at: `SOLIDIFY_BACKEND=wayland` is
  sharp but has no drop); HiDPI at 150% and 200%; the fall-back restarts on a remote X desktop; a portal dialog that looks wrong
  (no parent window); *Show in folder* with other file managers; PC mode on a desktop that never set its color scheme; the tests of
  the no-dialog case (`PATH=/nonexistent DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent`); a real GPU.
- The tarball was not checked as a **release** build against other distributions, and no `aarch64` Linux, musl, AppImage or
  Flatpak exists.
- A path with a Linux name that is not UTF-8 is shown lossily and not remembered as a recent file.
- The 48 translations of the three notes about missing dialogs are machine-made.
