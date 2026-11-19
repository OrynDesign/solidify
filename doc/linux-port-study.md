# Linux (and macOS) port: study and state

Written on 2026-11-13 on the branch `linux-dev`, on a Linux server with no display, and
updated the same day after the maintainer's instruction: **the goal is the same
experience on Linux that the window has on Windows.** The document answers three
questions: what is Windows-only, what the window needs to run on Linux (and, briefly, on
macOS), and what was built and what is left. Everything that was **run** is separated
from everything that was only **read in the sources** or known in general: the window
itself has never been started on Linux, and nothing here says it works there. The last
sections list what to try by hand and what was not checked.

Versions studied: `eframe`/`egui` 0.35.0, `winit` 0.30.13, `glutin` 0.32.3, `rfd`
0.18.0 (the versions of `Cargo.lock`); their sources are the ones in the Cargo
registry.

## Summary

- The command line builds and runs on Linux. **The window compiles, lints and passes
  its 67 tests on `x86_64-unknown-linux-gnu`** (168 at `57a97f4`), with no system development package at
  all: the libraries of X11, Wayland, OpenGL and D-Bus are opened when the program
  runs, and the test binary links only to glibc (needs glibc 2.28 at most). The two
  Windows targets and `aarch64-apple-darwin` check and lint clean, and their
  dependency graphs did not change (126 and 151 crates; Linux has 172).
- What the study found missing was built, all of it in code that no display could
  test: file drop (the window opens on X11 under Wayland), dialogs that do not freeze
  the window and a visible note when there is no dialog at all, "PC mode" that follows
  the desktop, an icon and an application id with a desktop entry, a proper frame on
  GNOME's Wayland, a way back when OpenGL cannot be had as asked, "Show in folder" that
  selects the file, and a script that packs a tarball.
- **What is not known** is how any of it behaves on a real Linux desktop. Section 6 is a
  list to follow by hand, with what to expect and what to send back.
- A Linux release is a **tarball** built on an old-glibc host (this server is
  AlmaLinux 8, glibc 2.28). A static musl build is not possible for the window.

## 1. Inventory: what was Windows-only, and where it stands

| Item | Where | State now |
|---|---|---|
| The window's modules and `main` were `#[cfg(windows)]`; other systems got a stub | `crates/solidify-gui/src/main.rs` | **Done**: built everywhere. Only `windows_subsystem = "windows"` (no console in the release build) stays Windows-only, as it should |
| The GUI dependencies (`eframe`, `rfd`) were listed for Windows only | `crates/solidify-gui/Cargo.toml` | **Done**: plain dependencies; on Linux and the BSDs `eframe` gets `x11` and `wayland`, and `winit` is listed to choose X11 and to draw the Wayland frame (section 7) |
| Icon and version information of the `.exe` | `build.rs`, build-dependency `winresource` (host Windows only) | Windows only by nature. On Linux the icon comes from the desktop entry and the PNGs and SVG of the tarball (3.9) |
| Static C runtime | `.cargo/config.toml`, only for `x86_64-pc-windows-msvc` | MSVC only. On Linux the program is dynamic against glibc (3.11) |
| Settings file | `settings.rs`: `%APPDATA%\Solidify\settings.txt`, `~/Library/Application Support/Solidify/`, `$XDG_CONFIG_HOME/solidify/` or `~/.config/solidify/` | **Already portable**, tested for the three systems (an empty or relative `XDG_CONFIG_HOME` is ignored, as the XDG rules say). Paths in the file are raw text, one per line; a Linux path that is not valid UTF-8 is left out of the file |
| "Show in folder" | `reveal.rs` | **Done**: Linux selects the file through `FileManager1.ShowItems`, else opens the folder (3.10). Never run with a file manager |
| File dialogs | `app.rs` through `rfd` | **Done**: off the UI thread on Linux, a note when none exists, a fall-back save (3.3). The question of Reset settings is not a dialog any more: it is a card of the window (`reset_card.rs`, 2026-11-16), which needs nothing from the system |
| Window icon | `app.rs`: `with_icon` with 64x64 RGBA | X11 and Windows: yes. macOS: eframe sets the Dock icon. Wayland: winit ignores it, so the desktop entry and the application id give the icon (3.9) |
| Drag and drop of a model | `winit` | X11: yes. Wayland: not in winit 0.30. **Done**: the window opens on X11 under Wayland (3.1, 3.4) |
| "PC mode" (follow the system look) | `theme.rs`, `winit` | **Done**: asks the desktop (3.8) |
| Fonts | `fonts.rs`: Open Sans and two Noto subsets embedded, plus egui's own | Portable: no system font, no fontconfig. (The Adwaita frame of native Wayland draws its title with its own 31 KB Cantarell font) |
| Paths and separators | `Path`/`PathBuf` everywhere | Portable. File names that are not UTF-8 are shown lossily and are not remembered as recent files |
| Scripts | `scripts/setup-windows.{cmd,ps1}` | Windows only. A Linux machine needs `rustup` and a C linker (`cc`); `scripts/package-linux.sh` is the new one |
| Line endings | `.gitattributes` | **Done**: `*.sh` and `*.desktop` are LF everywhere |
| The command line (`solidify`) | `crates/solidify-cli` | Nothing Windows-only |
| Documentation | `README.md` says "Linux: GUI not yet"; `doc/architecture.md` has "Portability on Windows" | To be updated by the documentation branch after a merge |

### What the window does on Windows, checked against Linux

| Window feature | On Linux |
|---|---|
| Drop a model on the window, hover highlight | Yes on X11 (and so, by default, on a Wayland session with XWayland). Not on native Wayland |
| Click the drop card, File > Import, Open Recent | Yes (the dialog is the desktop's: GTK or Qt through the portal, or `zenity`) |
| Model given on the command line (`solidify-gui model.stl`) | Yes; the desktop entry passes the file with `%f` ("Open with Solidify") |
| Convert: save dialog with the suggested name and folder, extension added when missing, no silent overwrite | Yes; without any dialog it saves next to the model and says so |
| Result card, units, surfaces, languages (17), fonts, CJK | Yes: embedded fonts, nothing from the system |
| Menus (File, Settings, Help), "?" popover | Drawn inside the window: the same |
| Settings and recent files, Reset settings | Yes: `~/.config/solidify/settings.txt`; the reset question is a card of the window and needs nothing (it needed `zenity` as a message box until 2026-11-16; never run on a desktop) |
| Show in folder | Yes: selects the file where the file manager supports `ShowItems` |
| Dark, light, PC mode | Yes: PC mode asks the desktop every three seconds |
| 3D preview: rotate, pan (right or middle button, Shift+drag), wheel, fit, up axis | Yes if the driver gives OpenGL 3.1 or more; otherwise the window says so and goes on |
| Window icon, title bar | X11: icon and the desktop's title bar. Wayland: icon through the desktop entry; GNOME draws no title bar, so the program does (Adwaita style) |
| Close, Exit | Yes |
| An Open dialog that starts where the last one ended | The portal does what the desktop does (Windows remembers per program) |
| Keyboard shortcuts | None on Windows either |

## 2. What was done on this branch

Commits, oldest first (see `git log`):

1. `build: depend on the window toolkit on every system`, `gui: compile and test the
   window on Linux too`, `gui: list capitalised file names in the file dialogs`: the
   first round (the window builds and is tested on Linux).
2. `doc: study the port of the window to Linux and macOS`: the first version of this file.
3. `build: add the desktop entry and a script that packs the Linux tarball`.
4. `gui: open on X11 under Wayland, start again after an OpenGL failure`.
5. `gui: show the dialogs without freezing the window, and say when there is none`.
6. `gui: select the file in the file manager on Linux ("Show in folder")`.
7. `gui: make PC mode follow the look of the desktop on Linux`.
8. `doc: update the Linux study` (this version).

Environment variables the program reads on Linux and the BSDs (all optional):

| Variable | Values | What it does |
|---|---|---|
| `SOLIDIFY_BACKEND` | `x11`, `wayland`, `auto` | The window system. `auto` (the default): X11 when the session has both, else what `winit` finds |
| `SOLIDIFY_GL` | `0`, `1`, `2` | 0: 4x multisampling. 1: none. 2: none (and set `LIBGL_ALWAYS_SOFTWARE=1` yourself for software rendering). The program raises it by itself after a failure |
| `LIBGL_ALWAYS_SOFTWARE` | `1` | Mesa's own: software rendering. The program sets it on its last start |

Results, all on this server:

| Check | Result |
|---|---|
| `fmt --check`, `clippy --workspace --all-targets -D warnings` (Linux) | clean |
| `clippy -p solidify-gui --all-targets -D warnings`, `x86_64-pc-windows-msvc`, `x86_64-pc-windows-gnu`, `aarch64-apple-darwin` | clean (no linker; macOS compile only) |
| `cargo test --workspace` on Linux, without `DISPLAY` | 329 passed, 1 ignored (core 218, view 19, cli 15 and 10, gui 67); at `57a97f4`, by the lead's gate: 744 passed, 4 ignored (core 460 and one integration test, view 15, cli 26 and 74, gui 168) |
| `scripts/check_fonts.py` (17 languages) | every text can be drawn (the CJK subsets were rebuilt) |
| Test binary: `readelf -d` | `NEEDED`: `libdl`, `libgcc_s`, `libpthread`, `libm`, `libc`, `ld-linux`; nothing else |
| Test binary: `objdump -T` | highest glibc symbol version `GLIBC_2.28` |
| `scripts/package-linux.sh --check-only` on that binary | accepted; refused with `--max-glibc 2.17` |
| Build with `pkg-config` made blind | builds |
| Crates in the dependency tree (`cargo tree`, names and versions) | Windows 126, Linux 172, macOS 151 |

The tests draw the whole window in memory (egui lays a frame out through
`Frame::_new_kittest`): the 17 languages in both themes, the menus, the inspector, the
settings, the three new notes on two screens, the window with a dialog open, the choice
of the window system, the steps of the OpenGL fall-back, the parsers of the desktop's
look, the commands of "Show in folder". They need no display and no OpenGL. They do **not**
exercise the real window, the OpenGL drawing, a real dialog, the drag-and-drop or any
desktop.

## 3. What Linux needs

### 3.1 The window system: X11 and Wayland through winit

`eframe` 0.35 opens its window with `winit` 0.30. Both back ends are compiled in
(`x11` and `wayland` features of `eframe`). Which one runs is decided by `winit` at
start-up: **Wayland if `WAYLAND_DISPLAY` (or `WAYLAND_SOCKET`) is set, otherwise X11
if `DISPLAY` is set**, otherwise an error ("neither WAYLAND_DISPLAY nor ... is
set"). `WINIT_UNIX_BACKEND` no longer exists (removed in winit 0.29). A user can force
X11 under XWayland with `WAYLAND_DISPLAY= solidify-gui`. In code, a backend can be
forced with `EventLoopBuilderExtX11::with_x11()` through eframe's
`NativeOptions::event_loop_builder`, but the trait lives in `winit::platform::x11`,
which eframe does not re-export: it would need `winit` as a direct dependency (it is
already in the tree).

Nothing is linked at build time. The crates open these libraries when the program
starts (the names are those in the sources of `x11-dl`, `xkbcommon-dl`, `wayland-sys`,
`glutin` and `rfd`; the list the program really opens was not measured):

| For | Libraries |
|---|---|
| X11 | `libX11.so.6`, `libXcursor.so.1`, `libXi.so.6`, `libxcb.so.1`, `libxkbcommon.so.0`, `libxkbcommon-x11.so.0` |
| Wayland | `libwayland-client.so.0`, `libwayland-cursor.so.0`, `libwayland-egl.so.1`, `libxkbcommon.so.0` |
| OpenGL | `libEGL.so.1` (Wayland, and X11 as a fallback), `libGL.so.1` (GLX, X11) |
| Dialogs | `libdbus-1.so.3`, the program `zenity` |

Every desktop installation has these; a minimal container or a server does not.
`wayland-sys` gets its `dlopen` feature **indirectly**, through `smithay-clipboard`
(the Wayland clipboard of `egui-winit`). If that clipboard were ever dropped the
Wayland library would be linked at build time and run time: keep an eye on
`cargo tree -e features -i wayland-sys`.

**Done (commit `gui: open on X11 under Wayland...`).** `backend.rs` decides, and
`session.rs` hands it to eframe: when `WAYLAND_DISPLAY` and `DISPLAY` are both set
(the usual Wayland session, XWayland being there) the window opens on **X11**, because
dropping a model on the window is how the program is used and only X11 delivers it
(see 3.4); with only one of the two it is left to `winit`; `SOLIDIFY_BACKEND=x11` or
`wayland` forces either. X11 windows also have the title bar of the desktop and a real
icon. Native Wayland, when it is used, gets an Adwaita-styled frame
(`wayland-csd-adwaita`, 3.9) and the program prints a note that drops do not work
there. The cost of XWayland on a scaled desktop (a blurred window, perhaps) is not
known: it is the first thing to look at (section 6).

### 3.2 OpenGL

The 3D preview (`viewer.rs`) needs the "new" shader interface: GLSL 1.40 (OpenGL 3.1)
or OpenGL ES 3.0; below that the preview says so and the rest of the window works.
What `eframe` asks the system for, from its sources:

- a framebuffer with a 24-bit depth buffer and **4x multisampling** (`app.rs`
  `depth_buffer: 24, multisampling: 4`), any hardware (software allowed);
- a context created with glutin's defaults, which on GLX and EGL is an **OpenGL
  core 3.3** context (`pick_profile` in glutin, used by both its GLX and its EGL
  back ends: no version and no profile mean core 3.3); if that fails it retries as
  OpenGL ES (version left to the driver).

What follows is from those sources and from general knowledge, **not tried**:

- Real GPUs (Mesa, NVIDIA) and Mesa's software rasteriser (llvmpipe) offer core 3.3
  and 4x MSAA, so a normal desktop and a Wayland remote session (RDP, VNC of the
  compositor) should be fine. This server has Mesa 23.1.
- **Remote X desktops** (Xvnc, X2Go, xrdp) often provide only indirect GLX, which
  stops at OpenGL 1.4: the core 3.3 context cannot be created, the ES retry may not
  give ES 3.0, and the preview would say it needs OpenGL 3.1. The usual remedy is
  `LIBGL_ALWAYS_SOFTWARE=1` (Mesa renders in the client).
- If the X server offers **no multisampled visual** at all, glutin finds no
  configuration and the window does not open (the architecture document already says:
  set `multisampling` to 0 if the window does not open). `winit` cannot create a
  second event loop in the same process, so the program cannot simply retry without
  MSAA; it would have to be a start-up option or an environment variable.

**A panic of `eframe` (read in the sources of `eframe` 0.35.0 and `glutin` 0.32.3; the review of 2026-11-13 made it
a restart).** When `glutin` lists no configuration at all, `eframe`'s picker does
`config_iterator.next().expect("failed to find a matching configuration ...")` (`glow_integration.rs`) and the program
**panics** instead of returning `NoGlutinConfigs`. `glutin` reports "nothing matches" as an error on GLX (X11:
`glXChooseFBConfig` finds nothing, `BadConfig`) but as an empty list on EGL (native Wayland, and X11 when GLX cannot be
had) and on WGL (Windows). Until the review the restart below saw only the first: on native Wayland the process ended
with the panic message (exit code 101) and no restart, and on Windows nothing showed at all. `session::run` now catches
the panic and `retry::classify_panic` takes "matching configuration" (or "glutin") in its message for an OpenGL failure,
so the same restarts apply; any other panic is raised again as before. The tests use a stand-in that panics the way the
iterator does; **the panic of a real driver, which needs a stack that lists no configuration, was never seen**. CGL
(macOS) returns an error, so the macOS restart never needed it (macOS is not wired to the catch).

**Done (commit `gui: open on X11 under Wayland...`).** If the window cannot be opened
(`NoGlutinConfigs`, a glutin or OpenGL error, or the panic above: no multisampled visual, no 3.3 core
context, no driver) the program starts itself again with `exec`, since `winit` cannot
create its event loop twice: first without multisampling (`SOLIDIFY_GL=1`), then, if the
window had been sent to XWayland on the program's own initiative, on native Wayland
from the start, and last with Mesa's software renderer (`SOLIDIFY_GL=2` and
`LIBGL_ALWAYS_SOFTWARE=1`). Five starts at the most; then the console says what is
missing. A window that opens with less than OpenGL 3.1 still says so in the preview
and works otherwise. `retry.rs` holds the rules as data (tested), `session.rs` the
`exec`. The table of the steps is at the top of `retry.rs`.

### 3.3 File dialogs: `rfd` 0.18

`rfd` has three Linux back ends; exactly one must be chosen. The project keeps the
default (`xdg-portal` plus `wayland`).

| Back end | Build needs | Run needs | Notes |
|---|---|---|---|
| **`xdg-portal` (default, kept)** | nothing | `libdbus-1.so.3` (opened at run time), an XDG desktop portal implementation (`xdg-desktop-portal` with the `-gtk`, `-gnome` or `-kde` back end; **not** the `-wlr` one, which has no file chooser), `zenity` (the file dialogs, if the portal fails; the message box of the reset question is gone) | The dialog is the desktop's own (GTK or Qt). If libdbus or the portal is missing `rfd` falls back to `zenity`; **message boxes always use `zenity`** (there is no portal for them) |
| `gtk3` | `libgtk-3-dev` 3.24 or newer (`gtk-sys` asks for `v3_24`; this server has 3.22.30, so it would **not** build here), `pkg-config` | GTK 3 (linked, not opened at run time: the program does not start without it) | Rejected: breaks the "no installation" and "build with nothing" properties |
| `gtk4` | `libgtk-4-dev` | GTK 4, linked | Same objection |

Consequences, from the `rfd` sources:

- **No dialog backend at all** (no portal and no `zenity`): the file dialogs return
  "cancelled". Open does nothing, and **Convert does nothing**, because the
  destination is only chosen in the save dialog. (The reset-settings question used to count
  as "no" here; it is a card of the window now and does not depend on a dialog.) A fallback
  (for instance "save next to the model" when no dialog can be shown) would remove the dead end.
- **No parent window is given** to the dialogs (`rfd` `set_parent` is unused), so the
  portal dialog is not attached to the window: it may open behind it or not be modal.
  `eframe::Frame` implements `HasWindowHandle` and `HasDisplayHandle`, which is what
  `set_parent` takes (on Wayland `rfd` exports the window through xdg-foreign, which
  is what its `wayland` feature is for). The `Frame` is only available in
  `App::ui`, not in `pick_file`/`request_convert`: a small refactor.
- **The dialogs are synchronous**: they run on the UI thread and stop the event loop
  while they are open. On Windows the dialog has its own message loop, so nothing
  notices. On Linux a desktop that pings the window and gets no answer for a few
  seconds (GNOME shows "is not responding") may offer to kill it. This is known
  behaviour of single-threaded GUIs, **not seen here**. The fix is the pattern the
  program already uses for loading and converting: run the dialog on a worker thread
  and poll a channel. `rfd` supports this: its Windows back end initialises COM on the
  calling thread for each dialog, and its macOS one hops to the main thread by
  itself inside a windowed program (its README says it costs a little overhead).
- The filter globs are passed as `*.stl` and `*.step`. GTK file choosers are believed
  to match them letter by letter, so `PART.STL` would be hidden: the dialogs now offer
  both cases (commit 3, `drop::dialog_extensions`). Not seen.
- The save dialog does not add the extension on Linux (Windows does). The window
  already handles that (`ensure_extension`; if it had to add one, the overwrite is not
  silently confirmed).

**Done (commit `gui: show the dialogs without freezing the window...`).** On Linux and the
BSDs each dialog runs on a thread of its own and the window polls for the answer; while
a dialog is open the window shows a light veil, ignores the pointer and dropped files
and starts no second dialog. On Windows and macOS the dialog runs where it always did.
`rfd` logs an error and returns "cancelled" when there is neither a portal nor `zenity`;
a logger (`log`, now a direct dependency, no new crate) recognises the failure of
`zenity`, and the window then says so in a note (new texts, 17 languages): Open only says
it, Convert saves next to the model (never over a file that is there). The reset question
used to say it too; it is a card of the window now (the notice for it was removed). Not done: a parent window for the dialogs (the Windows dialogs have none either,
and the veil keeps the window quiet), and an Open dialog that starts in the folder of
the last model (Windows keeps its own memory; the portal does what the desktop does).

### 3.4 File drag-and-drop

- **X11**: works in `winit` 0.30 (XDND, `text/uri-list` becomes `DroppedFile` and
  `HoveredFile`).
- **Wayland: not implemented in `winit` 0.30.13.** The Wayland back end has no
  `DroppedFile` or `HoveredFile` event at all (grepped in the sources), so on a native
  Wayland session the drop card does not react to a file. `with_drag_and_drop(true)`
  only matters on Windows. The window still works through the card (click to open),
  File > Open, and the command line argument (`solidify-gui model.stl`, also what a
  desktop entry with `%f` passes).
- Options, from cheap to costly: (a) accept it and tell users; (b) prefer XWayland
  when `DISPLAY` is also set (drops work, but X11 windows on a scaled Wayland desktop
  are rendered at 1x and stretched by the compositor, which is blurry: general
  knowledge, not seen), by clearing `WAYLAND_DISPLAY` before the event loop or with
  `with_x11()`; (c) wait for a `winit` that has Wayland drops: eframe 0.36 and 0.37
  (Rust 1.95 or newer) still use `winit` 0.30.13, so an eframe upgrade alone does not
  bring it. The recommendation is (a) first, then decide after seeing the window on a
  Wayland desktop.

**Done:** the window opens on X11 under Wayland (3.1), which is what makes the drop
work. Native Wayland remains for sessions without XWayland and for
`SOLIDIFY_BACKEND=wayland`; there the drop does not work and the console says so.

### 3.5 HiDPI

`winit` handles the scale and `egui` follows `native_pixels_per_point`. On X11 the
scale comes from `Xft.dpi` (and RandR), overridable with `WINIT_X11_SCALE_FACTOR`. On
Wayland the back end has code for `wp-fractional-scale-v1` with `wp-viewporter`
(fractional scales such as 125% or 150% render sharply when the compositor offers
them) and falls back to the integer `wl_output` scale. Nothing to implement; to look
at on a 150% screen.

### 3.6 Settings folder

Done and tested (`settings.rs`, section 1): XDG on Linux, `~/Library/Application
Support/Solidify` on macOS. Note the lower-case folder on Linux (`solidify`), as XDG
programs do.

### 3.7 Fonts

Nothing to do: the window embeds Open Sans (two weights), two cut-down Noto CJK fonts
and egui's own fonts, and reads no system font. The font checks
(`scripts/check_fonts.py`) are unaffected.

### 3.8 "PC mode" cannot see the desktop theme

`Settings > Theme > PC mode` asks `winit` for the system theme. In `winit` 0.30.13 the
X11 back end's `theme()` is always `None`, and the Wayland one returns only the theme
the program itself set (also never detected from the desktop); there is no
`ThemeChanged` event on Linux. `egui` then falls back to **dark**. So on Linux PC mode
is today the same as Dark, and the title-bar theme (`ViewportCommand::SetTheme`) is
`_GTK_THEME_VARIANT` on X11, where "no theme" (what PC mode sends) is written as "dark".
Options: (a) leave it and say so; (b) read the freedesktop setting
`org.freedesktop.appearance color-scheme` (a D-Bus call to the portal) or
`gsettings get org.gnome.desktop.interface color-scheme` by running the program,
about 40 lines with no dependency, polled when the window gets focus; (c) a crate
such as `dark-light` (it brings a D-Bus client: a new dependency). (b) is the
recommendation if PC mode matters on Linux.

**Done (commit `gui: make PC mode follow the look of the desktop on Linux`).**
`desktop_theme.rs` asks the desktop (`dbus-send` then `gdbus` call the portal, then
`gsettings`), applies the answer as egui's `fallback_theme` and as the title-bar theme,
and asks again every three seconds while PC mode is on; the first question is asked
before the first frame. The parsers are tested with output copied from this server. No
new dependency.

**Done in the review (commit `gui: let the GTK theme say dark when the desktop has no preference`).** The portal's 0
("no preference") and the `'default'` of `color-scheme` used to count as light, and the GTK theme was asked only when
nothing else answered, so a desktop that never set its color scheme but has a dark GTK theme (`Adwaita-dark`,
`Breeze-Dark`, `Materia-dark-compact`) got a light window. The parsers now say "no preference" apart from light, and
`decide` runs over the sources: an answer that says dark or light ends the asking, "no preference" lets the next source
speak (the portal, then `color-scheme`, then `gsettings get org.gnome.desktop.interface gtk-theme`), and a name with
"dark" in it counts as dark. When every answer was no preference the look is light, as before. **Not covered:** MATE
(`org.mate.interface`), Cinnamon (`org.cinnamon.desktop.interface`) and XFCE (xfconf) keep the theme under other keys
and stay light. The rule is data in, data out (four tests choose the answers and look at which programs were run);
on the server (portal 0, no `color-scheme`, `'Adwaita'`) the result is the same light as before, and no other desktop was
tried.

### 3.9 Window decorations, icon and application id on Wayland

- GNOME does not draw decorations for Wayland windows (no server-side decorations:
  general knowledge), so the window draws its own. Without winit's `wayland-csd-adwaita` feature (it is
  off here: eframe's `default` features that turn it on are not used) the toolkit
  draws its **"default ugly frame"**: a small header with three buttons and no title.
  KDE and wlroots compositors decorate the window themselves, so only GNOME is
  affected. Turning the feature on needs `winit` as a direct dependency
  (`winit = { version = "0.30", default-features = false, features = ["wayland-csd-adwaita"] }`):
  it was tried in this branch and **compiles**, adding nine small crates
  (`sctk-adwaita`, `tiny-skia`, `tiny-skia-path`, `ab_glyph`, `ab_glyph_rasterizer`,
  `owned_ttf_parser`, `ttf-parser`, `arrayref`, `strict-num`) and no system library.
  It is on now (the maintainer accepted the dependency).
- No window icon on Wayland (see section 1). A desktop shows the icon of the
  **desktop entry whose name equals the window's application id**. The program sets
  no id: on X11 `WM_CLASS` is then the executable name (`solidify-gui`), on Wayland the
  id is empty, so the compositor groups the window under a generic icon. The fix is
  `ViewportBuilder::with_app_id(...)` plus a `.desktop` file of the same name and the
  icons in `hicolor/<size>/apps/`. The choice of the id (`solidify`, `solidify-gui`, or a
  reverse-DNS name such as `org.solidify.solidify` that Flatpak and AppStream
  expect) is the maintainer's: it is the name of the file in the package.

**Done (commit `gui: open on X11 under Wayland...`, `build:` for the files).** The window
id is `solidify` (`with_app_id`; X11 class and Wayland application id), the desktop entry
is `crates/solidify-gui/assets/linux/solidify.desktop` (`StartupWMClass=solidify`, opens
STL files), the icons are the SVG logo and the PNGs of `solidify.ico`; `install.sh` of the
tarball adds them for the user. The Adwaita frame is on (`winit` as a direct dependency
with `wayland-csd-adwaita`, nine small crates, 31 KB Cantarell font inside `sctk-adwaita`).

### 3.10 Show in folder

`xdg-open <folder>` opens the folder in the default file manager, without selecting
the file. Most Linux file managers (Nautilus, Dolphin, Nemo, Thunar, PCManFM) answer
the D-Bus call `org.freedesktop.FileManager1.ShowItems`, which selects the file; the
code could try it first (`dbus-send`) and fall back to `xdg-open`. Optional; not seen.

**Done (commit `gui: select the file in the file manager on Linux`).** `reveal.rs`
tries `dbus-send` with `org.freedesktop.FileManager1.ShowItems` (the file is selected) and
falls back to `xdg-open <folder>`; the commands run on a thread of their own.

### 3.11 Shipping a Linux binary

- **glibc baseline.** A binary needs the glibc symbol versions of the machine that
  built it. The test binary built here needs at most `GLIBC_2.28`, and this server is
  AlmaLinux 8 (glibc 2.28), which makes it a good build host: the result should run on
  RHEL and Alma/Rocky 8 and later, Debian 10 and later, Ubuntu 20.04 and later, Fedora.
  (Ubuntu 18.04 has 2.27.) The debug test binary was measured, not a release build.
  On a newer host (a GitHub `ubuntu-latest` runner has glibc 2.39 at the time of writing) the baseline rises:
  use a container such as `almalinux:8` or `manylinux_2_28`, or `cargo-zigbuild --target
  x86_64-unknown-linux-gnu.2.28` (zig pins the glibc version; not tried here for
  Linux).
- **Static musl: no, for the window.** A statically linked musl program cannot open
  shared libraries (its `dlopen` is a stub), and this window must open `libEGL`,
  `libGL`, `libX11` and the others at run time; those are glibc libraries from the
  host's Mesa or NVIDIA driver, which a musl program could not load anyway. The
  **command line** has no dependency and could be a static musl binary that runs on
  any distribution (not tried: the musl target is not installed here).
- **Tarball (recommended first)**: `solidify-gui`, `solidify`, `LICENSE`, a short
  `README` with the run-time needs, `solidify.desktop` and the icons in the
  `hicolor` layout. It matches "portable, no installation": unpack and run. Releases
  are already built `strip = "symbols"`, LTO.
- **AppImage**: the same binary plus the desktop entry and the icon in one file. It
  cannot bundle the GPU driver, so it brings nothing more for a program that already
  opens everything at run time; its classic runtime needs FUSE 2 on the user's machine
  (from general knowledge, not checked). Worth doing only if a double-clickable single
  file matters.
- **Flatpak** gives the portals natively and a known GL runtime, but needs a manifest
  and a review; a larger commitment, for later if at all.
- **Run-time needs to state in the README**: glibc 2.28 or newer, a graphics driver
  with OpenGL 3.3 (Mesa will do), an X11 or Wayland session, `xdg-desktop-portal` with
  a back end for the desktop, `zenity`, `xdg-utils`.

**Done (commit `build: add the desktop entry and a script that packs the Linux tarball`).**
`scripts/package-linux.sh` builds with `--locked`, refuses a binary that needs a glibc
newer than `--max-glibc` (2.28) or links to anything but glibc, and packs
`solidify-<version>-linux-<arch>.tar.gz` and its SHA-256 in `dist/linux` (git ignores it):
`bin/`, the desktop entry, the icons, `install.sh`, `README.txt`, `LICENSE`.
`--check-only` runs just the checks. It was **not run to the end** (no package is made
here); its checks, the PNG extraction and `install.sh` were run on a test binary and on
dummy files.

### 3.12 What a CI build would need (not built: it touches the repository settings)

A GitHub Actions workflow would need: a Linux job (a container with an old glibc, see
above; `rustup` with the version of `rust-toolchain.toml`; **no development package**,
checked here) running `cargo test --workspace` (the GUI tests need no display and took
about 30 s here) and `cargo build --release -p solidify-cli -p solidify-gui`, then
packaging the tarball and uploading it as an artifact or a release asset; a Windows job
(`windows-latest`); and, for macOS, a `macos` runner (section 3.13). A smoke test of the
real window in CI would need `xvfb-run` and Mesa's software renderer; it is the one
thing that would shorten the "never run" list automatically, and whether to add it is
the maintainer's call.

### 3.13 macOS, briefly

- **Window:** `winit` talks to Cocoa through the `objc2` crates; no system library to
  install and nothing opened at run time. `eframe` sets the Dock icon at run time.
  Drag-and-drop of files works in `winit` on macOS. The scale (Retina) is handled by
  `winit`. The menus are drawn inside the window, as on every system.
- **OpenGL:** Apple's OpenGL is deprecated but still present (4.1 core). glutin's CGL
  back end tries a 4.1 core, then a 3.2 core, then a legacy profile (its source), so
  the preview gets a core profile with GLSL 1.40 or more. If Apple ever removes it, the
  `wgpu` back end of eframe (Metal) is the way out, as DirectX 12 is on Windows.
- **Dialogs:** `rfd` uses `NSOpenPanel` and `NSAlert` natively (it links the AppKit
  framework) and runs them on the main thread by itself, so the worker-thread dialogs
  of 3.3 are fine there too.
- **Compiled here** for `aarch64-apple-darwin`: clippy clean, nothing linked, nothing
  run, no test run. `x86_64-apple-darwin` was not checked.
- **Shipping:** a `.app` bundle with `Info.plist` and the icon (`.icns`), ideally a
  universal binary (`lipo` of the two architectures). Without signing and notarisation
  (an Apple developer account) Gatekeeper blocks a downloaded program ("right-click,
  Open" or removing the quarantine attribute); Apple Silicon needs at least an ad-hoc
  signature, which the linker adds. Cross-compiling from Linux needs Apple's SDK, which
  its licence ties to Apple hardware: build on a `macos` runner or a Mac.
- **Settings and Show in folder** are written for macOS (`~/Library/Application
  Support`, `open -R`), tested as data, never run.

## 4. Risks (what is still open)

| Risk | Likelihood | Effect | What reduces it |
|---|---|---|---|
| XWayland blurs the window on a scaled Wayland desktop | Unknown (general knowledge says it can) | The preview and text look soft | Look at it first (section 6, item 8); `SOLIDIFY_BACKEND=wayland` for sharpness at the price of the drop; a future `winit` with Wayland drops |
| The OpenGL fall-back does not reach a window on some remote X desktop | Low to medium | The console shows what is missing | `LIBGL_ALWAYS_SOFTWARE=1`; try an Xvnc session |
| A dialog backend works but looks wrong (no parent window, modal only by the veil) | Medium | Cosmetic | Look at it on GNOME and KDE; a parent window can be added later (rfd `set_parent`) |
| `dbus-send`, `gdbus` and `gsettings` are all missing | Low on desktops | PC mode stays dark; Show in folder opens the folder | They are in every desktop install; the program does not complain |
| The Adwaita frame of native Wayland has an odd size, shadow or button | Medium | Cosmetic | Look at it (section 6, item 2); the window system can be left on X11 |
| An uncommon file manager rejects `ShowItems` | Low | Falls back to opening the folder | `xdg-open` |
| Binary too new for older distributions | Certain on a new build host | "GLIBC_2.xx not found" | `package-linux.sh` refuses a binary newer than glibc 2.28 |
| `wayland-sys` loses its `dlopen` feature by accident | Low (now set by `winit` directly) | Build needs `libwayland-dev` | Check `cargo tree -e features -i wayland-sys` after dependency changes |
| Every `cargo clippy --workspace` and `cargo test --workspace` on Linux compiles the window's ~170 crates | Certain | The first build of each target folder takes one to one and a half minutes with two jobs | Use `-p solidify-core` while iterating |

## 5. Plan: where each step stands

| Step | State |
|---|---|
| 1. A first look on a real desktop | **Open**: section 6. It is the next thing to do and decides whether anything below needs a second pass |
| 2. Dialogs off the UI thread, a message when none exists | **Done** (3.3); without a parent window |
| 3. Wayland: the drop and the frame | **Done**: the window opens on X11 under Wayland; native Wayland has the Adwaita frame |
| 4. PC mode | **Done** (3.8) |
| 5. Desktop integration: id, `solidify.desktop`, icons | **Done** (3.9) |
| 6. Tarball | **Script done, never run to the end** (3.11) |
| 7. CI | **Not done**: it touches the repository settings (3.12) |
| 8. Documentation | This file; `README.md` and `doc/architecture.md` are for the documentation branch: "Building from source" for Linux (`rustup` and `cc`), the run-time needs of the tarball, the new settings variables, "What is supported", the fonts section (Cantarell, 31 KB, inside `sctk-adwaita`; and the licences of the nine new crates, section 7) |
| 9. macOS | **Not done**: compiles and lints (`aarch64-apple-darwin`); a Mac or runner is needed (3.13) |

## 6. Hand tests on a Linux desktop (nothing of this could be run here)

Get the program with `scripts/package-linux.sh` on an old host (or `cargo build --release
-p solidify-gui -p solidify-cli` on the desktop itself), and have a few STL files, one of
them named `PART.STL` in capitals. Start it from a terminal so that the console can be
read. When something fails, send: the console output, `echo $XDG_SESSION_TYPE
$XDG_CURRENT_DESKTOP`, the graphics driver (`glxinfo -B` or `eglinfo -B`), and a screenshot.

**A. GNOME on Wayland with XWayland (the common case), then KDE Plasma (Wayland), then an X11 session**

1. `./bin/solidify-gui`. The window opens, with the logo as its icon and the title bar of
   the desktop; the console shows nothing, or only warnings of libraries. `xprop WM_CLASS`
   (click the window) mentions `solidify`: the window is on X11. There is no line "running
   on native Wayland".
2. `SOLIDIFY_BACKEND=wayland ./bin/solidify-gui`. The console says that drops do not work. On
   GNOME the window has an Adwaita-style title bar drawn by the program (the title reads
   "Solidify"; close, minimise, maximise, move and resize by the edges work); on KDE the
   desktop's own title bar. Check the theme of that frame in Dark and Light.
3. Drop `PART.STL` from the file manager onto the window: the drop card lights up while the
   file hovers, then the model loads and the preview shows it. Drop a folder, then a `.step`:
   a note each. Drop on a loaded window: it lights up and replaces the model.
4. Preview: rotate (drag), pan (right button, middle button, Shift+drag), wheel zoom,
   double-click to fit, the toolbar (Fit, up axis). The edges are smooth (4x multisampling).
   Resize the window to its minimum (860 x 560).
5. File > Import (and the click on the drop card): the desktop's own dialog opens; both
   `PART.STL` and `part.stl` are listed; cancel does nothing. Leave it open for 15 seconds:
   the desktop does not call the window "not responding", the window is dimmed and
   ignores clicks. A file chosen loads.
6. Convert: the save dialog starts in the folder of the model with `<name>.step` suggested.
   Type a name without extension: `.step` is added, and if that file exists the result card
   says "already exists" (it is never replaced silently). Choose an existing name from the
   dialog: the dialog asks, and then it is replaced. The result card shows the path; **Show in
   folder** opens the file manager with the file selected (Nautilus, Dolphin, Nemo) or at
   least the folder.
7. Settings: language (a few, and Chinese and Japanese), the surfaces, Reset settings (asks
   in a card of the window, which needs no `zenity`: Cancel and Escape change nothing, and the
   keyboard starts on Cancel; after the confirm button the window is dark and English). Quit and
   start again: the language and look are remembered; `~/.config/solidify/settings.txt` exists
   (or under `$XDG_CONFIG_HOME`). Recent models are listed.
8. HiDPI: at 100%, 150% and 200% scale, on X11-under-Wayland (default) and with
   `SOLIDIFY_BACKEND=wayland`: is the window sharp, are the sizes right? Report which one
   looks better, and whether XWayland blurs it.
9. PC mode: Settings > Theme > PC mode, then change the desktop between light and dark
   (GNOME: Settings > Appearance; KDE: Global Theme). The window and its title bar follow
   within about three seconds. Dark mode and Light mode stay as chosen whatever the
   desktop says. Start the program with PC mode saved and a light desktop: no dark flash. A desktop that never set
   its color scheme but has a dark GTK theme (`Adwaita-dark`, `Breeze-Dark`) gives a dark window; MATE, Cinnamon and XFCE
   keep the theme under other keys and stay light (3.8).
10. `install.sh` (in the tarball): "Solidify" appears in the menu of the desktop (log out and
    in if it does not) with its icon; start it from the menu: the dock or panel shows the
    icon and groups the window under it; in the file manager "Open with Solidify" on an STL
    file loads it. `./install.sh --remove` removes it.

**B. Missing pieces and failures (each is a simulation, nothing is broken)**

11. No dialog at all: `PATH=/nonexistent DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent
    ./bin/solidify-gui part.stl`. Import says in a note that there is no file dialog;
    Convert saves `part.step` next to the model and says so; Reset settings still asks in its
    card, which needs no dialog (it used to say that there was no message dialog). The console
    shows the errors of the library.
12. OpenGL: `SOLIDIFY_GL=1 ./bin/solidify-gui` works (jagged edges); `LIBGL_ALWAYS_SOFTWARE=1
    ./bin/solidify-gui` works with software rendering. On a remote desktop (Xvnc, X2Go, xrdp)
    or a virtual machine without 3D: start it and read the console. It either opens (perhaps
    after "starting again with SOLIDIFY_GL=..." lines) or ends with a sentence that says what
    to install. If a window opens but the preview says it needs OpenGL 3.1, that is the
    old behaviour of the preview and the rest works.
13. A session with `WAYLAND_DISPLAY` set and no XWayland (some wlroots setups): the window
    opens on native Wayland with the console note.

**C. The tarball**

14. `scripts/package-linux.sh` on an old host (AlmaLinux 8, Rocky 8, a `manylinux_2_28`
    container): it builds, accepts the two binaries, and writes
    `dist/linux/solidify-<version>-linux-<arch>.tar.gz` and its `.sha256`. On a newer host it
    refuses with "too new" unless `--allow-newer-glibc`. Unpack the tarball on a new
    (Fedora, Ubuntu 24.04) and an old (Ubuntu 20.04, Debian 10) distribution and start it.
    `solidify --help` and a conversion work.

## 7. Dependencies and decisions

Added to the window in this round (the maintainer accepted dependencies that are pure Rust,
need no system development package, build on Windows, Linux and macOS with Rust 1.92, have a
licence compatible with the licence of the project (Apache-2.0 when this was written, GPL-3.0-or-later now) and few transitive crates). `crates/solidify-gui/Cargo.toml`:

| Dependency | Version | Licence | Where | Why | New crates it brings |
|---|---|---|---|---|---|
| `winit`, features `x11`, `wayland`, `wayland-dlopen`, `wayland-csd-adwaita` | 0.30.13 (the one eframe uses) | Apache-2.0 | Linux and the BSDs only | `with_x11`/`with_wayland` to choose the window system; Wayland opened at run time on purpose; the Adwaita frame that GNOME needs | **9**: `sctk-adwaita` 0.10.1 (MIT; it embeds the 31 KB Cantarell font), `tiny-skia` 0.11.4 and `tiny-skia-path` 0.11.4 (BSD-3-Clause), `ab_glyph` 0.2.32, `ab_glyph_rasterizer` 0.1.10 and `owned_ttf_parser` 0.25.1 (Apache-2.0), `ttf-parser` 0.25.1 (MIT or Apache-2.0), `arrayref` 0.3.9 (BSD-2-Clause), `strict-num` 0.1.1 (MIT) |
| `log` | 0.4.35 (already in the tree) | MIT or Apache-2.0 | all systems | A logger that notices that `rfd` could not show a dialog and prints the warnings of eframe, glutin and rfd on the console of Linux | none |
| `eframe` features `x11`, `wayland` | 0.35.0 | MIT or Apache-2.0 | Linux and the BSDs only | A window system for winit (features of a dependency that was already there) | 31 on the first round (X11 and Wayland crates), none in this one |

All are pure Rust, build without any system development package (checked with `pkg-config`
made blind, on a machine that has the packages: a clean machine was not available), and
build on the three systems (Windows and macOS compile-checked only: their dependency graphs
did not change). The three BSD and MIT licences ask for their notice in a binary
distribution: the third-party notices of the README (the fonts section) should list the nine
crates and the Cantarell font (SIL Open Font License 1.1, as far as the crate says; the
crate ships no licence file for it) when a Linux build is published.

Considered and not done: a D-Bus crate (`zbus`, `dark-light`) for the theme (many crates,
where `dbus-send` is enough); the `gtk3`/`gtk4` back ends of `rfd` (GTK linked at build and
run time); drawing the title bar in egui on every system (would change the look on Windows);
`rfd` `set_parent` (needs the window handle in a thread and macOS/Wayland care; the veil
does the job of modality).

Left to the maintainer: whether to ship the Linux tarball and on which glibc; whether to add
a CI workflow (and a smoke test of the real window under Xvfb); macOS; the wording of the
three new texts in the 16 languages other than English (machine-made).

## 8. What was not verified

- That the window opens, draws, accepts input, drops a file, shows a dialog, follows the
  desktop's theme or is given an icon on **any** Linux session: the server has no display and
  running the window is not allowed. Everything in sections 3 and 6 about behaviour is read
  from sources, general knowledge, or tests that draw the window in memory.
- The dialogs (portal, `zenity`, GTK filters, the veil), the OpenGL context on any real or
  software driver, MSAA, the fall-back starts (`exec`), HiDPI, "Show in folder" with a file
  manager (`dbus-send` was seen to fail cleanly once; it did not select anything), the Adwaita
  frame, XWayland.
- `scripts/package-linux.sh` was not run to the end and no package exists: its checks, the PNG
  extraction and `install.sh` were run on a test binary and dummy files, and since the review of 2026-11-13
  `scripts/test_linux_scripts.sh` runs 16 checks on dummy files in a temporary folder (`--check-only` refuses a file that
  is missing or is not an ELF file, and an option written after the files; `install.sh` works in a folder whose name has a
  space, an ampersand, a bar or a percent sign and refuses one with a double quote, a backtick, a dollar sign or a
  backslash).
- A **release** build: the glibc version and the library list are those of the debug test
  binary. No `aarch64` Linux, no `x86_64-apple-darwin`, no musl target, no `gtk3` or `gtk4`
  build of `rfd`.
- macOS beyond `clippy` on `aarch64-apple-darwin`; Windows beyond `clippy` on the two targets
  (the dialogs of Windows now go through `dialogs::start`, which runs them where they always
  ran; the test suite of the window runs on Linux only here).
- Statements marked "general knowledge": GNOME's "not responding", GTK's case-sensitive globs,
  XWayland blur, remote-desktop GL limits, AppImage and FUSE, Apple signing, the desktop's
  `color-scheme` values on KDE.
- The 48 translations of the three new notes, the Czech rewording and the rebuilt CJK subsets:
  `check_fonts.py` says every text can be drawn; nobody has read the translations.
