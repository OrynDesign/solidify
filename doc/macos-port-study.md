# macOS port: study and state

Written on 2026-11-13 on the branch `macos-dev`, on a Linux server with no Mac and no
display. The maintainer's goal is the **same experience on a Mac that the window has on
Windows** (Apple silicon first, Intel where it costs little). This is the companion of
[`linux-port-study.md`](linux-port-study.md), which it does not repeat: what the two
systems share (the dependency-free tools, the window code that is portable and tested
everywhere, the dialogs moved off the UI thread on Linux, the `Os` enum, the settings
folder) is described there. Everything that was **run** is kept apart from what was only
**read in the sources** or known in general: **nothing here has run on a Mac**, and
nothing says it works there. Section 6 is a list to follow by hand, section 8 says what
was not verified, section 9 is the recipe for a Mac.

Versions studied (the ones in `Cargo.lock`, read from the Cargo registry): `eframe`/`egui`
0.35.0, `winit` 0.30.13, `glutin` 0.32.3 (its CGL back end), `rfd` 0.18.0, `objc2` 0.6.5,
`objc2-app-kit` 0.3.2, `objc2-foundation` 0.3.2.

## Summary

- The window already **compiles and lints for `aarch64-apple-darwin` and
  `x86_64-apple-darwin`** (clippy with `-D warnings`, no linker, nothing run), both before
  and after this round (checked again by the review of 2026-11-13 on `7fcadf8`, both targets clean). Its tests
  (168 in the window now, six of them in `macos.rs`) run on Linux and test the macOS pieces that are plain data (the
  inbox of documents, the check of a bundle path, the icon file, `Info.plist`).
- What macOS needs that the window lacked, and what was built (all unrun): the documents
  that Finder, the Dock and `open` hand over (as Apple events, which `winit` 0.30 ignores),
  a Dock icon that is not replaced by a 64-pixel one, the Cmd shortcuts, one retry
  without multisampling when OpenGL cannot be had, an application bundle (`Info.plist`,
  an `.icns` icon, a document type for each input format: STL, 3MF, OBJ and PLY), and a script that builds both architectures,
  makes the bundle, signs it ad hoc and zips it (the zip is the deliverable).
- **No new crate.** Three crates that `eframe`, `winit` and `rfd` already pull in become
  direct dependencies for macOS only; the dependency graphs did not change (Windows 126
  crates, Linux 172, macOS 151). The Windows and Linux behaviour is unchanged.
- **The package is not signed with a Developer ID and not notarised**: Solidify is free and
  has no Apple Developer account (the maintainer's decision). It carries only the ad hoc
  signature that Apple silicon requires. A copy that was downloaded is stopped once by
  Gatekeeper and the user allows it by hand (**Open Anyway** in System Settings > Privacy
  & Security, or `xattr -dr com.apple.quarantine`: section 3.12; the `README.txt` in the
  zip says so); a copy built on the user's own Mac is not stopped. `--sign` and
  `--notarize` exist in the script for someone who has a certificate; they are not
  planned.
- Not known: how the window behaves on a Mac at all. The least certain parts are the
  opening of documents from Finder and the OpenGL path on a Mac in a virtual machine.

## 1. Inventory

### 1.1 What was Windows-only or Linux-only, and where macOS stands

| Item | Where | macOS |
|---|---|---|
| Window modules and `main` | `main.rs` | Built since the Linux round; a Mac had the Windows `main` and now has its own (handler for documents, retry) |
| `windows_subsystem` (no console), `winresource` (icon and version of the `.exe`) | `main.rs`, `build.rs` | Windows only. A Mac gets its icon and version from the bundle (3.10) |
| Static C runtime | `.cargo/config.toml` | MSVC only; nothing to do: macOS programs link `libSystem` dynamically, as they must |
| `xdg` code: X11/Wayland choice, retry through Mesa, the desktop's look, the logger of `rfd` failures, `.desktop` entry | `backend.rs`, `session.rs`, `desktop_theme.rs`, `dialogs.rs` | Not used: a Mac has one window system, the system tells its look to `winit`, and its dialogs cannot be missing. `session.rs` and `retry.rs` are shared for the one retry that makes sense |
| Dialogs run on a worker thread | `dialogs.rs`, `cfg!(xdg)` | **Inline**, like Windows: `NSOpenPanel` and `NSSavePanel` run their own loop and the system does not call the window unresponsive. `rfd` also hops to the main thread by itself (3.3) |
| Settings file | `settings.rs`: `~/Library/Application Support/Solidify/settings.txt` | **Already portable**, tested as data for the three systems (it follows the convention of the Mac) |
| "Show in folder" | `reveal.rs`: `open -R <file>`; the entry reads **"Reveal in Finder"** on a Mac | Written and tested as data, never run (3.8) |
| Fonts | `fonts.rs` | Embedded: the same everywhere |
| Window icon | `app.rs` | `winit` ignores window icons on macOS; `eframe` sets the Dock icon at run time, which this round stops inside a bundle (3.10) |
| Scripts | `scripts/setup-windows.*`, `package-linux.sh` | **New**: `package-macos.sh`, `make_macos_bundle.py`, `make_icns.py` |
| Line endings | `.gitattributes` | `*.sh` is LF already; `Info.plist.in` is plain text under `* text=auto` |
| The command line | `solidify-cli` | Nothing platform-specific; built for both Mac targets by the script |

### 1.2 The window's features on Windows, and on a Mac

| Window feature | On a Mac |
|---|---|
| Drop a model on the window, hover highlight | `winit` receives dropped files on macOS (`performDragOperation:`, `NSFilenamesPboardType`) and the hover (`draggingEntered:`). Same code as Windows |
| Drop a model (STL, 3MF, OBJ, PLY) on the program's icon, "Open With", double-click one | On Windows the path is argument 1. On a Mac it is an **Apple event** (`odoc`), not an argument: handled by `macos.rs` this round (3.4). `solidify-gui model.stl` from a terminal still works through the argument |
| Click the drop card, File > Import, Open Recent | Yes (`NSOpenPanel` through `rfd`). **Cmd+O** also imports |
| Convert: save dialog, suggested name, folder, extension, overwrite question | `NSSavePanel` through `rfd`; it adds the extension of the chosen type and asks about replacing a file itself. The window's own check for a name without extension stays as a second line |
| Result card, units, surfaces, 17 languages, CJK fonts | Yes: nothing of it depends on the system |
| Menus (File, Settings, Help), "?" popover | Drawn inside the window, as on every system. The menu bar of the system holds the application menu that `winit` makes: About, Services, Hide, Hide Others, Show All, Quit (Cmd+Q) |
| Settings, recent files, Reset settings | Yes. The question of the reset is a card of the window (`reset_card.rs`, 2026-11-16), drawn by the program like the Help card: no `NSAlert` and nothing from the system |
| Show in folder | "Reveal in Finder": `open -R` (Finder shows the file selected) |
| Dark, light, "PC mode" | `winit` reports the system appearance and its changes on macOS: PC mode follows it with no code of ours; the title bar takes the window's appearance |
| 3D preview: rotate, pan, wheel, fit, up axis | If the OpenGL context is there (3.2). Trackpad: two-finger scroll zooms, a pinch zooms (`zoom_delta`, already in `viewer.rs`), two-finger click or Shift+drag pans |
| Title bar, close, minimise, zoom, full screen | The system's. **Cmd+W** closes, **Cmd+M** minimises |
| Window icon | Dock and Finder show the icon of the bundle |
| Keyboard shortcuts | None on Windows; the three above are the Mac's own conventions |

### 1.3 What was verified, function by function (review of 2026-11-13)

Same words as the Windows and Linux table of the review: **run** = executed on the Linux server with an observable
result; **lint+tests** = compiled and clippy-clean for `aarch64-apple-darwin` and `x86_64-apple-darwin` (no linker),
and the portable unit tests that exercise the logic ran on Linux (the window is laid out in memory); **read only** =
read in the sources of the versions in `Cargo.lock` and with the documentation of the platform in mind; **not
verified** = needs a Mac. Nothing of the window has been seen on a Mac.

| Function | On a Mac | Evidence and what stays open |
|---|---|---|
| The window starts and opens, draws the 3D view | not verified | clippy clean for both targets; the shaders (`#version 140`) compiled on Mesa only, never under Apple's GLSL 1.40; glutin asks for a 4.1 core context (read) |
| Documents from Finder, the Dock, `open -a` (`macos.rs`) | **not verified, the riskiest** | compiled; the inbox is tested; the handler was read against `objc2` 0.6.5 and `winit` 0.30.13: a document that arrives once the window is up works if AppKit keeps our handler; **a cold start depends on AppKit internals that reading cannot settle** (3.4) |
| Drop on the window | not verified | `winit`'s drop code read; same code as Windows |
| File > Import, Cmd+O, Open Recent, several files to the queue | lint+tests | flow tested with injected answers; `NSOpenPanel` through `rfd` 0.18 read (filters joined as extensions) |
| Convert and its save dialog | lint+tests | injected answers; `NSSavePanel` read: `setAllowedContentTypes` from the extension, the added `.step` is a hand test |
| Reset settings (a card of the window, no `NSAlert` since 2026-11-16) | lint+tests | 13 tests of the card drawn in memory (Cancel, Escape, the confirm button, the keyboard, the dimmed area); the look and the keys on a Mac are a hand test |
| Dialogs run inline in the frame (nested modal loop in `winit`) | read only | `winit` 0.30.13 ignores redraws and queues events while its handler is in use (3.3) |
| Cmd+O, Cmd+W, Cmd+M | read only | `mac_shortcuts` and egui's `Modifiers::COMMAND`; Cmd+Q, Cmd+H, About come from `winit`'s application menu (read) |
| Closing during a conversion or a queue (Cmd+W, the red button, Cmd+Q) | read only | `App::on_exit` stops a queue, waits at most 3 s and removes the temporary files of the writes that did not end; Cmd+W and the button reach it through the close request, Cmd+Q through `applicationWillTerminate:` and `LoopExiting` (`eframe`'s `exiting` says so for Cmd+Q); Import, Open Recent and Cmd+O are greyed or ignored while writing (tests on Linux) |
| Show in folder, called "Reveal in Finder" (`open -R`) | read only | the command is tested as data; the 17 words are tested to say Finder (or 访达) |
| Settings in `~/Library/Application Support/Solidify` | lint+tests | the path is tested as data; never written on a Mac |
| PC mode, dark and light | read only | `winit` observes `effectiveAppearance` and sends `ThemeChanged`; `egui-winit` maps it; `SetTheme(SystemDefault)` becomes `set_theme(None)` |
| Retina scale, trackpad (pinch, two-finger scroll) | read only | `winit` gives the scale factor; the camera maths has 15 tests; the gestures are not tried |
| Retry without multisampling, and a window that cannot be opened | lint+tests | the rule is tested as data (`retry::plan_mac`); `exec` after AppKit started is not tried; the console advice shows only from a terminal or in Console.app; macOS is not wired to the panic catch that Linux and Windows have (`glutin`'s CGL returns an error, read) and has no message box |
| 17 languages, the fonts | lint+tests | embedded fonts, nothing read from the system |
| `Info.plist` and the icon | **run** | `Info.plist` parses (`plistlib`), has every key, one type per format with its extensions (6 tests in `macos.rs`, 11 in `scripts/test_*macos*.py`); `make_icns.py --check`: 11 elements, all PNG of the right size; a bundle made from a stand-in program passed `--check-bundle`, and 15 kinds of damage were each refused except an empty list of types (fixed) |
| `scripts/package-macos.sh` | run with stand-ins | run from its first line to its last for one architecture and for the universal build with stand-ins for Apple's tools (two bugs found and fixed, section 2, last rows); never with `lipo`, `otool`, `codesign` and `ditto`, and not under bash 3.2 and the BSD tools |
| Gatekeeper and the steps of the `README.txt` (Open Anyway, `xattr`) | read only | general knowledge for macOS 13 to 15; the Control-click way is gone in macOS 15 |
| `x86_64-apple-darwin`, Rosetta | lint+tests | clippy only |

## 2. What was done on this branch

Commits, oldest first (`git log`):

1. `build: add the macOS bundle assets and the scripts that make and pack it`
   (`assets/macos/Info.plist.in`, `assets/icons/solidify.icns`, `scripts/make_icns.py`,
   `scripts/make_macos_bundle.py`, `scripts/package-macos.sh`).
2. `gui: take the documents macOS hands over, keep the bundle's Dock icon, add Cmd
   shortcuts` (`src/macos.rs`, a few lines of `app.rs` and `main.rs`).
3. `gui: start again without multisampling on macOS when OpenGL cannot be had`
   (`retry.rs`, `session.rs`).
4. `gui: call the entry "Reveal in Finder" on a Mac` (a macOS-only wording of "Show in
   folder" in the 17 languages).
5. `doc: study the port of the window to macOS` (this file).

Environment variables the program reads on a Mac (optional):

| Variable | What it does |
|---|---|
| `SOLIDIFY_GL=1` | No multisampling (the program sets it by itself after an OpenGL failure) |
| `SOLIDIFY_NO_OPEN_EVENTS=1` | Does not install the handler for documents from the system |

Results, all on the Linux server:

| Check | Result |
|---|---|
| `clippy -p solidify-gui --all-targets -D warnings` for `aarch64-apple-darwin` and `x86_64-apple-darwin` (the second target was added to the scratch toolchain) | clean (no link, nothing run) |
| The same for Linux, `x86_64-pc-windows-msvc` and `-gnu` | clean |
| `cargo test --workspace` on Linux, on the branch rebased onto `sw-dev` 92dc5f5 (mesh repair, M5 step 1, 3MF and OBJ) | 472 passed, 1 ignored (core 326, view 32, cli 15 and 11, window 88: the new ones are in `macos.rs`, `retry.rs`, `reveal.rs` and `app.rs`); at `57a97f4`, by the lead's gate: 744 passed, 4 ignored (core 460 and one integration test, cli 26 and 74, window 168, view 15) |
| A deliberate type error in `macos.rs` | the compiler reports it for `aarch64-apple-darwin`: the Apple code is really compiled |
| Crates in the dependency tree (`cargo tree`, names and versions) | Windows 126, Linux 172, macOS 151 (both Mac targets): unchanged (the review counted 128, 172 and 153 with the three crates of the project) |
| `scripts/make_icns.py` and `--check` | 350 KiB, 11 elements, all PNG of the right size; `rsvg-convert` 2.42 drew the logo (the 512 pixel image was looked at) |
| `scripts/make_macos_bundle.py` with a stand-in program, and `--check` | the plist parses and has every key; the check fails when the icon or the program is missing; it refuses to overwrite a bundle |
| `scripts/package-macos.sh` | `bash -n`, `--help`, its refusals (a wrong `--arch`, not a Mac). **Never run to the end with the real tools.** The review ran it from its first line to its last on Linux, with stand-ins for `uname`, `lipo`, `otool`, `codesign`, `ditto` and `shasum` that print what the real ones print (`scripts/test_package_macos.py`): the default universal build stopped at its own check of the libraries (`otool -L` prints a header line for each architecture, which the check took for a library; fixed), a run that stopped half way left its folder and the next run refused to start (fixed), the one-architecture build and the bundle checks passed |

## 3. What a Mac needs

### 3.1 The window system and the event loop

`eframe` 0.35 opens its window through `winit` 0.30, which talks to Cocoa through the
`objc2` crates: no library to install, nothing opened at run time (the opposite of the
Linux build). Facts from its sources:

- the event loop must be made on the main thread (it says so); the application object is
  made if it does not exist yet (`NSApplication::sharedApplication`), so another part of
  the program may make it first (the handler for documents does);
- it overrides `sendEvent:` so that key-up events under Cmd are delivered, makes the
  application menu (About, Services, Hide Cmd+H, Hide Others, Show All, **Quit Cmd+Q**,
  all named after the process: the program is `Solidify` inside the bundle on purpose),
  and activates the application when it launches. It makes **no Window menu**, so Cmd+W and
  Cmd+M are the window's own shortcuts (3.5);
- it sets the delegate of the application itself, and implements nothing about documents
  (3.4).

### 3.2 OpenGL, Metal, and what is deprecated

- Apple's OpenGL is **deprecated since macOS 10.14 (2018)** and frozen at 4.1 core, but it
  is still there (macOS 14 and 15, Apple silicon through a translation layer to Metal). No
  removal has been announced. The preview uses it through `egui_glow`, so a move to
  Metal means the `wgpu` back end of eframe (Metal on a Mac, DirectX 12 on Windows,
  Vulkan on Linux) **and a rewrite of `viewer.rs`**, which draws with raw OpenGL in a
  paint callback. It is the way out if Apple ever removes OpenGL; it is not needed now.
- `glutin`'s CGL back end builds the pixel format itself: 24-bit depth, **4 samples** (the
  window asks for 4x multisampling), double buffering, and the profile **4.1 core, else 3.2
  core, else legacy** (its source, `cgl/config.rs`), so a Mac gets a core profile and the
  preview's shaders (`#version 140` from `egui_glow`) compile there. It also turns on the
  "best resolution" surface, so a Retina screen gets all its pixels.
- A Mac with **no format that has samples** (a virtual machine without 3D acceleration is
  the case to think of) gets no window: every profile is tried with the same samples.
  Hence the retry of commit 3: `exec` again with `SOLIDIFY_GL=1`, which asks for none. `glutin`'s CGL back end
  reports "no pixel format" as an error (`ok_or(ErrorKind::BadConfig)`), so `eframe` returns `NoGlutinConfigs` and
  `session::fail_mac` sees it; the EGL and WGL back ends return an empty list instead and `eframe` 0.35 panics
  (read in `glutin` 0.32.3 and `eframe` 0.35.0: see "Portability on Windows" in the architecture document). Linux and
  Windows catch that panic since the review of 2026-11-13 (`session::run`); macOS is **not wired** to it (its `main` is
  unchanged), which holds only if CGL behaves as the error it is in the source. A
  machine that only offers OpenGL 2.1 opens a window whose preview says it needs OpenGL
  3.1, as on any system.
- Not seen: whether Apple's GLSL 1.40 compiler accepts everything in the shaders of
  `viewer.rs` (they have run on Windows drivers only, and since the review on Mesa's software renderer: `scripts/check_shaders.py`
  compiles, links and draws both programs, 80 checks, but Mesa is lenient where Apple's compiler may not be). If it does
  not, the preview says "OpenGL error:" and the compiler's message, cut to 300 characters (section 6).

### 3.3 Dialogs

`rfd` 0.18 uses `NSOpenPanel`, `NSSavePanel` and `NSAlert` natively (the program uses the first two: the
question of Reset settings was an `NSAlert` until 2026-11-16 and is a card of the window now). The file types of a
filter become `UTType`s (`typeWithFilenameExtension`), which links the
**UniformTypeIdentifiers framework: macOS 11** is the oldest the program runs on, whatever
the Rust target says (that is why `LSMinimumSystemVersion` is 11.0). Without a parent
window the panel is modal on its own (`runModal`), like the dialogs of Windows. `rfd`
runs a dialog asked from another thread on the main thread by itself, and **the window
runs them inline**, as Windows does, so the thread of Linux is not used. The window gives
the Open and Save filters both cases of an extension (`stl`, `STL`): harmless here, a
`UTType` lookup ignores the case. The Open dialog is given one filter per input format
(`drop::dialog_filter_list`: STL, 3MF, OBJ, PLY, the selected one first); `rfd`'s macOS
back end does not make a menu of them as the dialogs of Windows and GTK do, it joins
the extensions of all the filters in one list of allowed file types
(`setAllowedFileTypes`, deprecated since macOS 12 and still working), so the Open panel
lists every supported model at once, which is what the window wants. The Save panel is different
(read in `rfd` 0.18.0, `file_dialog/panel_ffi.rs`): with one filter, as the window has, it calls
`setAllowedContentTypes` with a `UTType` made from each extension (`typeWithFilenameExtension`, which gives a
dynamic type for an extension that no installed program declares), and with several filters it adds a "Format:"
pop-up. Whether the panel then adds `.step` to a name without extension is a hand test (6 A, item 4).
Dialogs run inline inside the window's frame, which is a nested modal loop inside `winit`'s event handler: `winit`
0.30.13 guards that (it ignores a redraw and queues the other events while the handler is in use; only
`Resized` and `ScaleFactorChanged` are delivered at once, and the user cannot resize a window behind a modal
panel), so no panic is expected; read, not run.

The first time a program reads a file in Desktop, Documents or Downloads the system may
ask the user (privacy prompts, "TCC"). A file chosen in a panel or dropped from Finder
carries its permission; a path typed on the command line may bring the prompt. Nothing to
do in the code; it is worth knowing when a first run asks something.

### 3.4 Files into the program: drop, Finder, the Dock, `open`

- **Dropped on the window:** works in `winit` (3.1). No policy to choose, unlike
  Wayland.
- **Handed over by the system.** A bundled application is not given a document as an
  argument: Launch Services sends an Apple event of the core suite, `aevt` / `odoc`
  (open documents). AppKit would pass it to `application:openFile:` of the delegate, and
  `winit`'s delegate has none (grepped: its macOS back end has no `openFile`, `openURLs`
  or Apple event code): Finder says the file cannot be opened. Newer `winit` lines may
  handle it (not checked), but eframe 0.36 and 0.37 still use `winit` 0.30.13, so a new
  eframe does not bring it.
- **What was built** (`macos.rs`, unrun): an Objective-C class defined with `define_class!`
  whose method `NSAppleEventManager` calls for `odoc`; it reads the file list of the
  event into an inbox and the window takes the inbox at every frame. It is installed
  before the window exists (after making the application object) and again once the
  window is up. The two calls that use four-character codes (`aevt`, `odoc`, `----`) are raw
  `msg_send!`s, because their typed wrappers need the crate `objc2-core-services`, which
  would be a new crate.
- **The uncertain point:** for a program *started* by a document, the event is delivered
  during the launch, and **before** `applicationDidFinishLaunching:` (this is what Apple's documentation of
  `application:openFile:` says, from memory: none of the sources read here says it). The
  review read `winit` 0.30.13 to see what that means here: `EventLoop::new` makes the application
  object and sets `winit`'s delegate, `run` starts `-[NSApplication run]`, and the window (and so
  `macos::attach`, the second install) is made inside `applicationDidFinishLaunching:`
  (`dispatch_init_events`). So **for a cold start only the first install counts**, the one in
  `main` before `winit` exists; the second one is the net for the documents that arrive once the
  window is up (a file dropped on the Dock icon, `open -a`), not for the first one. Whether AppKit
  puts its own handler for `odoc` back during `-[NSApplication run]` (`finishLaunching`), after
  ours, could not be settled by reading: it is AppKit's own code. If it does, a double-click
  on a model in Finder opens the window with nothing in it (and AppKit may show its own
  "cannot open" alert), while everything that arrives later works. Apple's header says what the
  supported road is: `application:openURLs:` of the delegate "will be called for any URLs your
  application is asked to open", including the document types of `Info.plist` that have no
  `NSDocument` class, and when it is implemented `application:openFiles:` and `openFile:` are not
  called. `winit`'s delegate implements only `applicationDidFinishLaunching:` and
  `applicationWillTerminate:`. The remedies, if the first file does not arrive, from the cheapest: install the
  handler once more from an observer of `NSApplicationWillFinishLaunchingNotification` (posted during the launch,
  before the launch events are sent: Apple's recommended place for such a handler, from memory; +45/-16 lines
  and the `NSNotification` feature of `objc2-foundation`, compiled for both targets by the review, never run; it
  is **saved, not merged, on the local branch `macos-cold-start-dev`, commit `fbce4aa`** (based on `15d775d`: take
  the commit with `git cherry-pick fbce4aa` only if a Finder double-click on a closed Solidify fails), the method
  `application:openURLs:` added to `winit`'s
  delegate class with the Objective-C runtime (hackier), or `winit` 0.31 (needs a newer Rust and `eframe`).
  `SOLIDIFY_NO_OPEN_EVENTS=1` turns the handler off if it ever misbehaves.
- The bundle declares **one document type for each input format**: STL (the extension and
  Apple's own type `public.standard-tesselated-geometry-format`), 3MF, OBJ and PLY (the
  extension alone: no system type is relied on, and a wrong type identifier would make
  Launch Services ignore the extension), role Viewer, rank Alternate, so Finder offers
  Solidify in "Open With" and does not take the files over from other programs. A test
  goes through `InputFormat::ALL` with a `match` that has no wildcard: a new format (PLY)
  does not compile until it is named, and then its type has to be in `Info.plist.in`
  with exactly its extensions (PLY was added that way, and the test passes). What the system hands over goes through the same
  `accept` as a dropped file (`App::accept_opened`): a `.3mf` or `.obj` becomes the
  model in any case, an unsupported file gets the note that names the formats read.
- **Types, from memory (not checked on a Mac).** Apple declares `public.standard-tesselated-geometry-format` for STL
  (one "l" in "tesselated" is how Apple spells it), and, I believe, `public.geometry-definition-format` for OBJ and
  `public.polygon-file-format` for PLY; it declares none for 3MF. A bundle may list any identifier in
  `LSItemContentTypes`: one that nothing declares is no error and matches no file, and a type of the program's own
  would have to be declared in `UTImportedTypeDeclarations`. An entry that has `LSItemContentTypes` is matched by it and
  its extensions are ignored, which is why the three newer formats are declared by extension only. If Finder
  does not offer Solidify in "Open With" for a `.obj` or a `.ply` (hand test 10), the next try is those two system
  identifiers in `LSItemContentTypes`; the same goes for an `.stl` that another program declared with a type of its
  own.

### 3.5 Menu bar and shortcuts

The window keeps its in-window menus (the maintainer likes the layout, and it is the same on
every system). The menu bar of the system shows what `winit` made. Added, for the Mac only:
**Cmd+O** Import, **Cmd+W** close, **Cmd+M** minimise (nothing while a dialog is open).
The entry "Show in folder" reads **"Reveal in Finder"** on a Mac, in the words macOS
uses in each language (3.9). Not added: a custom application menu with "Settings..."
(Cmd+,), a Window menu. The About panel (`orderFrontStandardAboutPanel:`) shows the
icon, name, version and copyright from `Info.plist`, so it is only useful in a bundle.

### 3.6 Dark and light, and the title bar

`winit` 0.30 reports `Theme` from `effectiveAppearance` on macOS, at start and when it
changes (`ThemeChanged`), and `set_theme` sets the window's appearance. The window's
"PC mode" sends "no theme" and so follows the system with no code of its own; Dark and
Light set the title bar to match (what `theme::set_look` does on Windows). A Mac in
automatic mode switches at dusk and the window follows. `NSRequiresAquaSystemAppearance` is
not set in `Info.plist`, so the system does not force a light window.

### 3.7 Retina, displays and the trackpad

`winit` gives the backing scale factor (2 on a Retina screen) and its changes when the
window moves between displays; `egui` follows it and `glutin` asks for the best
resolution surface (3.2). The window is 1100 x 720 points, 2200 x 1440 pixels with 4x
multisampling on a Retina screen. The viewer already takes the pinch (`zoom_delta`) and
the scroll (two fingers on a trackpad) that a Mac produces; a Mac without a mouse pans
with a two-finger click or Shift+drag, which exist.

### 3.8 Settings, recent files, Show in folder

`Os::Mac` gives `~/Library/Application Support/Solidify/settings.txt`. "Show in folder" is
`open -R <file>` (Finder opens the folder with the file selected); both were written from
the manuals and are tested as data. Recent files are plain paths, stored as the
system gives them.

### 3.9 Fonts and languages

The fonts are embedded and no system font is read. One text is new, a macOS-only wording
of the File menu entry "Show in folder": `Msg::MenuRevealInFinder`, "Reveal in Finder" and
its 16 translations (`Show in folder` stays on Windows and Linux, `reveal::menu_label`
chooses). The translations use the words that macOS itself uses for that command in each
language, as far as they are known (Finder context menus: "Mostra nel Finder", "Im Finder
anzeigen", "Afficher dans le Finder", "Mostrar en el Finder", ..., "在访达中显示",
"Finder で表示"): **machine-made, not reviewed by native speakers**. The Chinese text
needed one character (达) that the embedded Chinese subset lacked, so
`NotoSansSC-Regular-subset.ttf` was rebuilt (67.0 to 67.3 KB; the Japanese subset is
unchanged) and `scripts/check_fonts.py` passes for all 17 languages.

### 3.10 The icon, `Info.plist` and the bundle

```text
Solidify.app/
  Contents/
    Info.plist             crates/solidify-gui/assets/macos/Info.plist.in, version filled in
    PkgInfo                APPL????
    MacOS/Solidify         the solidify-gui program (named for the menu bar)
    Resources/solidify.icns crates/solidify-gui/assets/icons/solidify.icns
```

- **Icon.** `solidify.icns` has PNG elements for 16 to 1024 pixels at 1x and 2x, made by
  `scripts/make_icns.py` from the three drawings of the logo (the small one at 16 and
  32, the medium at 64, the large from 128), the logo in 80% of the square from 64 pixels
  up (the grid of Apple's icons: a full-size tile looks too big in the Dock). Inside a
  bundle `eframe` must not set the Dock icon itself (it would draw the 64-pixel
  `window-64.rgba`): the window is given an empty icon there, which `eframe` treats as
  none.
- **Info.plist.** Identifier `org.solidify.solidify`: a reverse-DNS name made from the
  project's name only, with no person, account or organisation in it (it is a name that
  preferences and permissions are filed under, not a claim on a domain). `CFBundleExecutable` `Solidify`,
  `CFBundleIconFile` `solidify`, short and full version from `Cargo.toml`,
  `LSMinimumSystemVersion` 11.0, `NSHighResolutionCapable`, `NSPrincipalClass`
  `NSApplication`, `NSSupportsAutomaticGraphicsSwitching` (the integrated GPU is enough),
  category graphics, the copyright line, and a document type for each input format (STL, 3MF, OBJ, PLY).
- The command line is **not** in the bundle: `Solidify` and `solidify` differ only in case,
  and a case-insensitive APFS volume would make them one file. It goes next to the
  bundle, in `bin/`, in the archive.
- Alternatives: `cargo-bundle` or `cargo-packager` make bundles from `Cargo.toml` metadata
  (new tools and dependencies, less control over the plist); an `.app` made by a shell
  script, as here, needs nothing.

### 3.11 The oldest macOS, and the architectures

- **macOS 11 Big Sur** (2020) is the floor, from `rfd`'s use of `UTType` (3.3), whatever
  Rust says (its default minimum is, as far as I know, 11.0 for Apple silicon and 10.12 for Intel). The
  script sets `MACOSX_DEPLOYMENT_TARGET=11.0`, so no symbol newer than Big Sur is
  linked by accident. Intel Macs that Big Sur supports go back to 2013 and 2014.
- **Apple silicon first, Intel for free:** both targets compile and lint here. The script
  builds both and joins them with `lipo -create` into one **universal** binary, a single
  download for every Mac. A Mac on Apple silicon builds the Intel half by
  cross-compiling (the SDK has both), and `arch -x86_64 Solidify` runs it under Rosetta 2
  for a smoke test. One drawback: the signature of a program does not survive `lipo`, so
  the script signs after joining.
- Size: not measured (no release build was made, the rule being to avoid them here); the
  Linux one was 0.40 MB for the command line, the window is several MB.

### 3.12 Signing, Gatekeeper, and what a downloaded copy needs

**The decision:** Solidify is free, so there is no Apple Developer account, no Developer ID
certificate and no notarisation. The package is signed **ad hoc** (`codesign --sign -`),
which is the signature that Apple silicon requires of every program and costs nothing. The
consequence is the second row of the table, and it is what the `README.txt` inside the zip
explains to the user.

What the system does with a program that came from elsewhere (general knowledge, to be
confirmed on a Mac; Apple changes the details between releases):

| How the program got to the Mac | What the user sees |
|---|---|
| **Built on the user's own Mac** (`cargo build`, or the script) | Nothing. No quarantine mark; on Apple silicon the linker has already signed it ad hoc |
| **Downloaded** by a browser, AirDrop, Mail, a chat (the file has `com.apple.quarantine`): **ad hoc, not notarised: this is the Solidify package** | A dialog: Apple cannot check it for malicious software. The user opens System Settings > Privacy & Security, finds the message about Solidify and presses **Open Anyway** (and enters a password); or, before macOS 15, Control-clicks the app and chooses Open (in macOS 15 that no longer works); or runs `xattr -dr com.apple.quarantine Solidify.app` (and the same for `bin/solidify`) in Terminal. It is asked once per download |
| Signed with a Developer ID and notarised (not planned) | Nothing, or the one-time "downloaded from the Internet, are you sure?" |
| Copied by `scp`, `curl`, `git` or a USB stick | No quarantine mark: as a local build |

For Apple silicon an executable **must carry a signature**, even an ad hoc one (an
unsigned arm64 program is killed on launch); `rustc`'s linker adds one, and the script signs
again after `lipo` and after bundling (a signature does not survive `lipo`).

**Optional, for someone who has a certificate of their own, and not planned for the
project:** `scripts/package-macos.sh --sign "Developer ID Application: Name (TEAMID)"
[--notarize PROFILE]` signs with that certificate, the hardened runtime and a secure
timestamp, and with `--notarize` sends the zip to Apple (`notarytool`), waits and staples
the ticket to the app. No entitlement is needed: the program loads no plug-in and generates
no code. This needs a paid Apple Developer Program membership, which is why the project does
not use it; it was written so that a fork or a company can. The Mac App Store is a different
road (sandbox, review, an account) and is not planned either.

### 3.13 Packaging

**The deliverable is a zip**, `solidify-<version>-macos-<arch>.zip` (universal by default)
and its `.sha256`: `Solidify.app`, `bin/solidify`, `LICENSE` and a `README.txt` with the
first-start steps of 3.12. It is made with `ditto -c -k --sequesterRsrc --keepParent`,
because the plain `zip` of other systems breaks bundles. Safari and Finder unzip it by
double-click; the app is then dragged to Applications.

Formats that are **not** used: a `.dmg` disk image (the script has no path for it), a
`.pkg` installer (needs a Developer ID *Installer* certificate), a Homebrew cask (wants a
stable public URL; a cask-installed app is quarantined too). `cargo install` builds from
source on the user's Mac: no Gatekeeper dialog, needs Rust and the Command Line Tools.

### 3.14 Building without a Mac

It cannot be done on Linux or Windows: the macOS SDK (headers and frameworks) is needed to
link, and Apple's licence ties it to Apple hardware; third-party cross toolchains exist
(`osxcross`, `cargo-zigbuild` with a copy of the SDK) and are not worth the legal and
practical trouble for a program that a CI runner builds in minutes. What **can** be done
without a Mac is what was done here: `cargo clippy` / `cargo check` for the Mac targets
(the standard library of the target is a download, no SDK), the tests that only read
data, and the scripts' structure checks.

The way to build it without owning a Mac would be a macOS runner of a CI service (GitHub
offers Apple-silicon ones, `macos-14` or `macos-latest`, with Xcode, the Command Line Tools
and a window server). **That is an idea only: no workflow is used, none is added to the
repository, and none is planned for now** (a workflow touches the repository settings).
For the record, it would be about this:

```yaml
# NOT USED. An idea.
on: workflow_dispatch
jobs:
  package:
    runs-on: macos-14
    steps:
      - uses: actions/checkout@v4
      - run: rustup target add aarch64-apple-darwin x86_64-apple-darwin   # rust-toolchain.toml pins 1.92.0
      - run: cargo test --workspace --locked          # the window's tests draw in memory: no display needed
      - run: scripts/package-macos.sh                  # universal, ad hoc signature
      - uses: actions/upload-artifact@v4
        with: { name: solidify-macos, path: "dist/macos/*.zip*" }
```

Such a runner has no GPU: the Mac in its virtual machine may only offer OpenGL 2.1 and no
multisampled format, which would be a place to see the retry of commit 3 work (or not), and
a reason not to count on a screenshot test there.

### 3.15 Anything else

- **App translocation:** a quarantined app that runs from a downloads folder is mounted
  read-only at a random path. The program writes only its settings, in the home folder: it
  does not mind.
- **Case-insensitive volumes:** handled in the layout (the command line is outside the
  bundle).
- **Accessibility:** `eframe`'s `accesskit` feature is off, so VoiceOver sees an empty window,
  as a screen reader does on every system.
- **Crash reports:** Console.app > Crash Reports, and `~/Library/Logs/DiagnosticReports`.
  The program prints its errors on the console; from a bundle they are in Console.app
  (`log stream --predicate 'process == "Solidify"'`).
- **Full screen:** the green button works (a `winit` window is resizable and zoomable).
- **Notification of a finished conversion, a progress bar in the Dock:** nothing on
  Windows either.
- **Open file dialog start folder:** the system remembers it per application.

## 4. Risks (what is still open)

| Risk | Likelihood | Effect | What reduces it |
|---|---|---|---|
| Finder does not hand the first document to a program started by it | Medium: depends on the order inside AppKit | Double-click opens the window empty; Dock drops onto a running program work | Section 6 item 10; the saved patch (`macos-cold-start-dev`, `fbce4aa`), the delegate method added through the runtime, or `winit` 0.31 |
| The Apple event code crashes at launch | Low (it compiles, uses the types the runtime wants) | The program does not start | `SOLIDIFY_NO_OPEN_EVENTS=1`; delete `macos.rs`'s `cocoa` module |
| Apple's GLSL 1.40 rejects a shader | Low to medium | The preview says "OpenGL error" with the message | Read the message; the shaders are in `viewer.rs` |
| No window in a virtual machine without 3D | Medium there | The retry opens it without multisampling; a Mac with only OpenGL 2.1 shows no preview | Real Macs have 4.1 |
| Gatekeeper stops a downloaded copy (ad hoc, not notarised: accepted by decision) | Certain for a download | The user allows it once by hand | The `README.txt` in the zip and 3.12 say how (Open Anyway, or `xattr`) |
| Apple removes OpenGL | Low for years | The preview would not draw | `wgpu`'s Metal back end and a rewrite of `viewer.rs` |
| Bundle identifier or version scheme changed later | Possible | Settings of the system filed under the old identifier are lost | Decide before the first release; the identifier is `org.solidify.solidify` |

## 5. Plan: where each step stands

| Step | State |
|---|---|
| Compile and lint for both Mac targets | **Done** |
| Bundle, icon, `Info.plist`, document types (STL, 3MF, OBJ, PLY) | **Done** (checked as data: the tests of `macos.rs` and `scripts/test_make_macos_bundle.py`), never opened in Finder |
| Documents from Finder, the Dock and `open` | **Written, never run** (3.4) |
| Dock icon, Cmd shortcuts | **Written, never run** |
| Retry without multisampling | **Written, never run**; the rule is tested |
| Packaging script | **Written, run to the end only with stand-ins for Apple's tools** (two bugs found and fixed that way), never with the real ones |
| First look on a Mac, then Intel | **Open**: section 6 |
| Developer ID, notarisation | **Not planned** (the tool is free: ad hoc signature only; the switches stay in the script for others) |
| CI on a macOS runner | **Not used, not planned**; a sketch is kept as an idea (3.14) |
| README and `doc/architecture.md` | For the documentation branch (a Mac section in "Building from source" and "What is supported") |

## 6. Hand tests on a Mac (nothing of this could be run here)

Needs: a Mac (Apple silicon, then an Intel one or `arch -x86_64`), Xcode's Command Line
Tools (`xcode-select --install`), Rust through `rustup` (the repository pins 1.92.0),
a few models (STL, 3MF, OBJ and PLY), one named `PART.STL` in capitals. Send back, for each failure: the macOS
version and the chip, the console output (run from Terminal), the crash report of
Console.app, and a screenshot.

**In what order** (the review's advice: what a failure makes useless goes first)

1. A, items 1 and 2: the tests and `cargo run -p solidify-gui`: does the window open and draw a model? Everything
   else depends on it (OpenGL under Apple's GLSL, the pixel format).
2. B, item 9: `scripts/package-macos.sh`. It has only been run with stand-ins; the first run on a Mac is where
   what is left in it shows, and every later test uses its zip.
3. B, item 10, in three steps: double-click `Solidify.app` (does it start at all, with the handler installed, and with
   `SOLIDIFY_NO_OPEN_EVENTS=1`); drop a model on the Dock icon of the running app; then the one that decides the
   cold start: quit it and double-click a `.stl` (do the same for a `.ply`). If only the cold start fails, the cause
   is the order inside AppKit (3.4) and the first remedy to try is the saved patch (branch `macos-cold-start-dev`,
   commit `fbce4aa`), then the delegate method of `winit`. The handler prints nothing, so
   what tells is whether the model loads; the messages of the program itself (a restart, an OpenGL error) are in files
   if it is started with `open -n -a /path/Solidify.app --stderr /tmp/solidify.err model.stl` (the `--stderr` option of
   `open` is from memory), and an alert of AppKit would show on the screen.
4. A, items 4 and 6: the Open and Save panels (does `.step` get added, is `PART.STL` listed) and PC mode.
5. The rest of A (trackpad, shortcuts, settings), then B 11 to 13 (Intel, Gatekeeper, signature), then C.

**A. From source, in Terminal**

1. `cargo test --workspace` passes (895 tests at `6330180`; the window's tests draw in memory
   and need no display).
2. `cargo run -p solidify-gui` (or `target/release/solidify-gui`): the window opens and the
   preview draws a model with flat shading and smooth edges; a Retina screen is sharp.
   The menu bar says "Solidify" with About, Services, Hide and Quit; **Cmd+Q** quits.
3. Drop `PART.STL` from Finder onto the window: the card lights up while it hovers, then the
   model loads. Do the same with a `.3mf`, an `.obj` and a `.ply` (the unit of a 3MF is taken from
   the file). Drop a folder, then a `.step`: a note each.
4. **Cmd+O** and File > Import open an Open panel that lists STL, 3MF, OBJ and PLY files at once;
   `PART.STL` and `part.stl` are both selectable; Cancel does nothing. Convert opens a Save panel with the suggested name; a
   name without extension gets `.step`; choosing an existing file asks and then replaces
   it. File > **Reveal in Finder** (the entry's name on a Mac) opens Finder with the file selected.
5. Settings: language (a few, then Chinese and Japanese), the surfaces, Reset settings
   (a card of the window, not an alert: Cancel and Escape change nothing, the keyboard starts on Cancel; after the
   confirm button the window is dark and English); quit and start again: they are
   remembered in `~/Library/Application Support/Solidify/settings.txt`; recent models.
6. Appearance: System Settings > Appearance, Light then Dark: with "PC mode" the window
   and its title bar follow at once; Dark mode and Light mode stay as chosen. Try
   Auto at dusk if there is time.
7. Trackpad: two fingers scroll to zoom, a pinch zooms, a two-finger click and Shift+drag
   pan, double-click fits. Move the window to an external non-Retina display and back: it
   stays sharp. **Cmd+W** closes, **Cmd+M** minimises, **Cmd+H** hides. Start a conversion of a big model (or a
   queue) and press Cmd+W, then again with Cmd+Q: the window goes within about three seconds and no hidden
   `.<name>.solidify-tmp` file stays next to the model (`ls -a`).
8. In a terminal: `SOLIDIFY_GL=1 ... solidify-gui` (no antialiasing) works.

**B. The package** (`scripts/package-macos.sh`, no signing account needed)

9. `scripts/package-macos.sh` on the Mac: it builds both targets, prints `x86_64 arm64` for
   the two programs and `minos 11.0`, accepts them (nothing linked but system libraries),
   makes `Solidify.app` and `dist/macos/solidify-<version>-macos-universal.zip` with its
   `.sha256`. `scripts/package-macos.sh --check-bundle dist/macos/<folder>/Solidify.app`
   says the bundle is well formed and that it opens STL, 3MF, OBJ and PLY models. The About panel (menu "About Solidify") shows the
   logo and the version.
10. Open the bundle: the Dock icon is the sharp logo (not a 64-pixel blur) and Finder shows
    it. **Documents** (the uncertain part): with the app running, drag an STL, a 3MF, an
    OBJ and a PLY onto its Dock icon; `open -a /path/Solidify.app model.stl` (and `.3mf`, `.obj`, `.ply`);
    with the app **not running**, double-click a model after "Open With > Other >
    Solidify" (choose "Always Open With" if offered), and drag one onto the icon in
    Finder. Finder should offer Solidify for all four kinds. In each case the model
    should load (a file of another kind gets the note). Report which work. `SOLIDIFY_NO_OPEN_EVENTS=1` in front of `Solidify.app/Contents/MacOS/Solidify`
    starts it without the handler: if the window opens only then, the handler crashes.
11. `arch -x86_64 Solidify.app/Contents/MacOS/Solidify` (Rosetta) works; on an Intel Mac the
    whole of A.
12. Send the zip to another Mac by AirDrop or a browser, unzip, open: expect the Gatekeeper
    dialog for the ad hoc build and **Open Anyway** in Privacy & Security to work (macOS
    15: no Control-click bypass); then `xattr -dr com.apple.quarantine` as the other way.
13. `codesign --verify --deep --strict --verbose=2 Solidify.app` accepts the ad hoc signature
    (the script runs it too), and `codesign -dv Solidify.app` shows `Signature=adhoc`. (The
    `--sign`/`--notarize` path needs a certificate that the project does not have and was
    not tried.)

**C. Virtual machine (optional)**

14. In a Mac virtual machine: start the window from a terminal.
    Expect either a window (perhaps after "starting again with SOLIDIFY_GL=1" on the
    console) or a sentence about OpenGL 3.2.

## 7. Dependencies and decisions

No new crate. `crates/solidify-gui/Cargo.toml`, for macOS only (`cfg(target_os = "macos")`):

| Dependency | Version | Licence | Why | New crates |
|---|---|---|---|---|
| `objc2` | 0.6 (0.6.5) | MIT | `define_class!` and `msg_send!` for the handler of documents | none (eframe, rfd use it) |
| `objc2-app-kit`, features `std`, `NSApplication` | 0.3 (0.3.2) | MIT | make the application object before the window | none |
| `objc2-foundation`, features `std`, `NSAppleEventDescriptor`, `NSAppleEventManager`, `NSString`, `NSURL` | 0.3 (0.3.2) | MIT | read the Apple event; the paths of the files | none (the features pull in `bitflags`, which the tree has) |

Pure Rust, no system development package (the frameworks are the system's own and the
linker finds them), builds for the Mac targets with Rust 1.92 (checked for both by
`clippy`), unchanged for Windows and Linux (their graphs are identical). Not used:
`objc2-core-services` (a new crate, only for typed four-character codes: two `msg_send!`
calls do it), `cargo-bundle` and `cargo-packager` (new tools; the bundle is a script),
`create-dmg`.

Decided by the maintainer: a bundle identifier made from the name of the program only (`org.solidify.solidify`; it was
`org.openstl.openstl` until the rename of 2026-11-19); the deliverable is
a **zip** only (no `.dmg`); **no CI workflow** for now; **no Apple Developer account**, so
an ad hoc signature and no notarisation (the `--sign` and `--notarize` switches stay for
anyone who has a certificate); and the Mac wording "Reveal in Finder" for "Show in folder".
Left open: a "Settings..." entry in the application menu with Cmd+, (not done); whether the
Intel half is worth its build time in the long run.

## 8. What was not verified

| Item | Why not | What would verify it |
|---|---|---|
| That the window opens, draws, takes input or drops on any Mac | No Mac, no display, and running the window is not allowed here | Section 6 A |
| The Apple event handler: that it does not crash, that `odoc` reaches it, and in time for a cold start | Needs AppKit | Section 6 B item 10 |
| OpenGL on a Mac: the pixel format, the shaders under Apple's GLSL, 4x multisampling, Retina | Needs a Mac | Section 6 A item 2 |
| The retry without multisampling (`exec` on a Mac) | Needs a Mac without sampled formats | Section 6 C |
| `NSOpenPanel` and `NSSavePanel` through `rfd` (no `NSAlert` since the reset card), the filters with `UTType` | Needs a Mac | Section 6 A item 4 |
| "Show in folder" (`open -R`) and the settings path | Written from the manuals, tested as data | Section 6 A items 4, 5 |
| "PC mode" and the title bar following the system | Read from `winit`'s source | Section 6 A item 6 |
| The Cmd shortcuts, the application menu | Needs a Mac | Section 6 A items 2, 7 |
| The bundle in Finder: the icon, the About panel, the document type, "Open With" | Needs a Mac | Section 6 B items 9, 10 |
| `scripts/package-macos.sh` end to end (`lipo`, `codesign`, `ditto`; `notarytool` and `stapler` only for the optional switches) | These tools exist only on a Mac | Section 6 B items 9, 12, 13 |
| Gatekeeper's behaviour for each kind of download, and macOS 15's "Open Anyway" | General knowledge | Section 6 B item 12 |
| `x86_64-apple-darwin` beyond `clippy`; Rosetta | Needs a Mac | Section 6 B item 11 |
| A release build, its size and its start-up time on a Mac | No release build here by rule, no Mac | Any Mac |
| The macOS floor (11.0) in practice, on an old Mac | Derived from `rfd`'s use of `UTType` | A Mac on Big Sur |
| The icon's look at 16 to 128 pixels in the Dock and Finder | Only the 512 pixel image was looked at | A Mac |

Statements marked "general knowledge" in sections 3.2 and 3.12 (the deprecation of OpenGL,
what Gatekeeper shows and how to allow a download, Apple's procedures) come from memory of
Apple's documentation, not from anything run, and may have changed.

## 9. The recipe for a Mac

```text
xcode-select --install                    # once: the linker, the SDK, lipo, codesign
rustup target add aarch64-apple-darwin x86_64-apple-darwin   # the version is pinned in rust-toolchain.toml
cargo test --workspace --locked           # optional: the window's tests need no display
scripts/package-macos.sh                  # universal, ad hoc signature -> dist/macos/*.zip
scripts/package-macos.sh --arch arm64     # one architecture, a smaller file
scripts/package-macos.sh --sign "Developer ID Application: ..." --notarize PROFILE   # only with a certificate of your own: not planned
scripts/package-macos.sh --check-bundle PATH/Solidify.app    # anywhere: the structure only
python3 scripts/make_icns.py              # rebuilds the icon from the logo (needs rsvg-convert and Pillow)
```

When the logo changes: `scripts/make_icns.py` (and `scripts/make_icons.py` for the Windows
icon), commit `solidify.icns`; the test in `macos.rs` reads it back. When a format is added
to the program: add its extension and type to `Info.plist.in`; the same test names it.
