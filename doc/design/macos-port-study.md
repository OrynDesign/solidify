# macOS port: decisions and state

The goal is the same experience on a Mac as on Windows (Apple silicon first, Intel where it costs little). Companion of
[`linux-port-study.md`](linux-port-study.md), which describes what the two systems share. **Nothing here has ever run on a Mac**: the
window and the CLI compile and lint clean for `aarch64-apple-darwin` and `x86_64-apple-darwin` (no linker), the portable
tests run on Linux (the inbox of documents, the check of a bundle path, the icon file, `Info.plist`), and `scripts/package-macos.sh`
was run from its first line to its last only on Linux with stand-ins for the Apple tools (two bugs found that way). No macOS
package exists. Versions studied: `eframe`/`egui` 0.35.0, `winit` 0.30.13, `glutin` 0.32.3, `rfd` 0.18.0, `objc2` 0.6.5,
`objc2-app-kit` 0.3.2, `objc2-foundation` 0.3.2.

## What was built for a Mac (all unrun)

- **Documents handed over by the system** (`macos.rs`): a bundled app is not given a document as an argument; Launch Services sends
  an Apple event (`aevt`/`odoc`), which `winit` 0.30 ignores (no `openFile`/`openURLs` in its delegate; eframe 0.36 and 0.37 still use
  it). An Objective-C class made with `define_class!` handles `odoc` through `NSAppleEventManager`, collects the files in an inbox
  and the window takes the inbox at every frame, through the same `accept` as a dropped file. Two calls with four-character codes
  are raw `msg_send!`s because typed wrappers would need the new crate `objc2-core-services`. `solidify-gui model.stl` from a
  terminal still works through the argument.
- A Dock icon that is not replaced by the 64-pixel one (inside a bundle the window is given an empty icon), the Cmd shortcuts
  (**Cmd+O** import, **Cmd+W** close, **Cmd+M** minimise; Cmd+Q, Cmd+H and About come from `winit`'s application menu; none is
  active while a dialog or the Help card is open), one retry without multisampling when OpenGL cannot be had (`retry::plan_mac`),
  the entry **"Reveal in Finder"** for "Show in folder" (`open -R`; 17 machine-made translations using Finder's own words), and an
  application bundle plus a script that builds both architectures, signs it ad hoc and zips it.
- **Bundle** (`Solidify.app`): `Contents/Info.plist` (from `crates/solidify-gui/assets/macos/Info.plist.in`), `PkgInfo`,
  `MacOS/Solidify` (the GUI program, named for the menu bar), `Resources/solidify.icns`. The command line is **not** inside (it is in
  `bin/` next to the bundle): `Solidify` and `solidify` differ only in case and a case-insensitive APFS volume would make them one
  file. Identifier `org.solidify.solidify` (the project's name only, no person or organisation; changing it later loses the
  settings the system filed under it). `LSMinimumSystemVersion` 11.0 (`rfd` uses `UTType`, so Big Sur is the floor; the script sets
  `MACOSX_DEPLOYMENT_TARGET=11.0`), `NSHighResolutionCapable`, graphics category. `NSRequiresAquaSystemAppearance` is not set.
- **One document type per input format** (STL, 3MF, OBJ, PLY), role Viewer, rank Alternate, so Finder offers Solidify in "Open With"
  without taking the files from other programs. STL also carries Apple's `public.standard-tesselated-geometry-format`; the other
  three are declared by extension only (an entry with `LSItemContentTypes` is matched by it and its extensions are ignored, and a
  wrong identifier makes Launch Services ignore the extension). A test goes over `InputFormat::ALL` with a `match` without a
  wildcard: a new format does not compile until it is named and its extension is in `Info.plist.in`. If Finder does not offer
  Solidify for `.obj` or `.ply`, try the system identifiers (from memory: `public.geometry-definition-format`,
  `public.polygon-file-format`).
- **Icon**: `solidify.icns`, PNG elements 16 to 1024 pixels at 1x and 2x, made by `scripts/make_icns.py` from the three drawings of the
  logo, the logo at 80% of the square from 64 pixels up (Apple's grid; a full tile looks too big). Rebuild it when the logo changes
  and commit it; the test in `macos.rs` reads it back.
- Environment: `SOLIDIFY_GL=1` (no multisampling; the program sets it after an OpenGL failure), `SOLIDIFY_NO_OPEN_EVENTS=1` (does not
  install the document handler, in case it misbehaves).
- No new crate: `objc2`, `objc2-app-kit` and `objc2-foundation` were already pulled in by `eframe`, `winit` and `rfd` and become direct
  dependencies for macOS only.

## Decisions, and why

- **No Developer ID, no notarisation** (the maintainer's decision: Solidify is free and has no Apple Developer account). The package
  carries the ad hoc signature (`codesign --sign -`) that Apple silicon requires (an unsigned arm64 program is killed on launch;
  a signature does not survive `lipo`, so the script signs after joining and after bundling). A downloaded copy (quarantine
  attribute) is stopped once by Gatekeeper and the user allows it by hand: **Open Anyway** in System Settings > Privacy & Security
  (the Control-click bypass is gone in macOS 15) or `xattr -dr com.apple.quarantine Solidify.app` (and `bin/solidify`); a copy built
  on the user's own Mac, or copied by `scp`, `curl`, `git` or a USB stick, is not stopped. The `README.txt` in the zip says so
  (general knowledge for macOS 13 to 15, never confirmed on a Mac). `--sign` and `--notarize` exist in the script for someone with a
  certificate; they are not planned and were never tried.
- **The deliverable is a zip** (`solidify-<version>-macos-<arch>.zip`, universal by default, and its `.sha256`: `Solidify.app`,
  `bin/solidify`, `LICENSE`, `README.txt`), made with `ditto -c -k --sequesterRsrc --keepParent` because the plain `zip` breaks
  bundles. Not used: `.dmg`, `.pkg` (needs an Installer certificate), a Homebrew cask (quarantined too), the Mac App Store,
  `cargo-bundle`/`cargo-packager` (new tools, less control over the plist). **Apple silicon first, Intel for free**: the script builds
  both and joins them with `lipo` into one universal binary; `arch -x86_64` runs the Intel half under Rosetta.
- **The window keeps its in-window menus** (same on every system). Not added: an application menu with "Settings..." (Cmd+,) and a Window
  menu. Dialogs run **inline**, like Windows, not on a worker thread (`NSOpenPanel` and `NSSavePanel` run their own loop; `rfd` also hops
  to the main thread by itself; `winit` 0.30.13 queues events while its handler is in use, so a nested modal loop is not expected to
  panic: read, not run). The Open panel gets one filter per input format and joins their extensions (`setAllowedFileTypes`, deprecated
  and working), so it lists every supported model at once; the Save panel uses `setAllowedContentTypes`; whether it adds `.step` to a
  name without extension is untried. The reset question is a card of the window, no `NSAlert`.
- **OpenGL**: Apple's is deprecated since macOS 10.14 and frozen at 4.1 core, but present (macOS 14 and 15). glutin's CGL builds a
  pixel format with 24-bit depth and **4 samples**, profile 4.1 core, else 3.2 core, else legacy, and asks for the best-resolution
  surface (Retina). Way out if Apple removes it: the `wgpu` back end (Metal) **and a rewrite of `viewer.rs`**, which draws raw OpenGL.
  A Mac with **no sampled pixel format** (a virtual machine without 3D) gets no window, hence the retry with `SOLIDIFY_GL=1` through
  `exec`; CGL reports "no pixel format" as an error, so `eframe` returns `NoGlutinConfigs` and `session::fail_mac` sees it. Linux and
  Windows catch an `eframe` panic for the empty-list case; macOS is not wired to it, which holds only if CGL behaves as the error it is
  in the source.
- Dark and light: `winit` reports `effectiveAppearance` and its changes, so PC mode follows the system with no code of ours; the title
  bar takes the window's appearance. Settings are in `~/Library/Application Support/Solidify/settings.txt` (tested as data).
  Retina, pinch and two-finger scroll come from `winit` and the existing camera code.
- **Building without a Mac is not possible**: linking needs the macOS SDK, which Apple's licence ties to Apple hardware
  (`osxcross`, `cargo-zigbuild` with a copy of the SDK are not worth it). What can be done is `cargo clippy`/`check` for the targets, the
  data tests and the script structure checks. A `macos-14` runner of a CI service would do the build; **no workflow is used or
  planned**, and such a runner has no GPU (it would only offer OpenGL 2.1 and no sampled format).
- Other facts: a first read of Desktop, Documents or Downloads may raise the system's privacy prompt (a file chosen in a panel or
  dropped carries its permission); `eframe`'s `accesskit` is off, so VoiceOver sees an empty window; a quarantined app run from
  Downloads is translocated read-only, which does not matter (only the settings are written, in the home folder); from a bundle the
  program's errors are in Console.app (`log stream --predicate 'process == "Solidify"'`).

## The uncertain point: a cold start by double-click

For a program *started* by a document the event arrives during the launch, before `applicationDidFinishLaunching:` (Apple's
documentation of `application:openFile:`, from memory). `winit` makes the window inside `applicationDidFinishLaunching:`, so **for a
cold start only the first install of the handler counts** (in `main`, before `winit` exists); the second install (`macos::attach`)
covers documents that arrive once the window is up (a file dropped on the Dock icon, `open -a`). Whether AppKit puts its own `odoc`
handler back during `-[NSApplication run]` could not be settled by reading. If it does, a double-click on a model in Finder opens the
window empty (and AppKit may show its own "cannot open" alert) while everything later works. Apple's supported road is
`application:openURLs:` of the delegate (when implemented, `openFile:` and `openFiles:` are not called), and `winit`'s delegate
implements only `applicationDidFinishLaunching:` and `applicationWillTerminate:`. Remedies if the first file does not arrive, cheapest
first: install the handler once more from an observer of `NSApplicationWillFinishLaunchingNotification` (+45/-16 lines and the
`NSNotification` feature of `objc2-foundation`; **merged**: on a GitHub macOS runner, Apple silicon, macOS 15 and 26, a model opened with
`open -a` while Solidify was closed got AppKit's "could not be opened" alert and no model without it, and is loaded with it); add
`application:openURLs:` to `winit`'s delegate class through the Objective-C runtime (hackier); `winit` 0.31 (needs a newer Rust and `eframe`).

## Limits and what is not tried

Everything that needs a Mac, in the order a first session should take it (a failure early makes the rest useless):

1. **Does the window open and draw a model?** `cargo run -p solidify-gui`: OpenGL under Apple's GLSL 1.40 (the shaders have run on
   Windows drivers and, in `scripts/check_shaders.py`, on Mesa, which is more lenient; on failure the preview says "OpenGL error:" and
   the compiler's message), the pixel format, 4x multisampling, Retina sharpness. Menu bar says "Solidify" with About, Services, Hide,
   Quit; Cmd+Q quits.
2. **`scripts/package-macos.sh`** with the real tools (`lipo`, `otool`, `codesign`, `ditto`; also under bash 3.2 and the BSD tools):
   prints `x86_64 arm64` and `minos 11.0`, accepts the binaries, writes the zip; `--check-bundle PATH/Solidify.app` checks the
   structure (anywhere); `codesign --verify --deep --strict` and `Signature=adhoc`.
3. **Documents**: double-click `Solidify.app` (with and without `SOLIDIFY_NO_OPEN_EVENTS=1`); drop a model on the Dock icon of the
   running app and `open -a ... model.stl` (`.3mf`, `.obj`, `.ply`); then the cold start: quit and double-click a `.stl` and a
   `.ply`; Finder should offer Solidify in "Open With" for all four kinds. The handler prints nothing: what tells is whether the model
   loads (stderr can be captured with `open -n -a ... --stderr FILE`, option from memory).
4. The Open and Save panels (`.step` added, `PART.STL` listed, an existing name asks), Reveal in Finder, settings and Reset card, PC
   mode (Light and Dark in System Settings, also automatic), trackpad (pinch, two-finger scroll, two-finger click and Shift+drag pan),
   an external non-Retina display, Cmd+W/Cmd+M/Cmd+H, closing during a conversion or a queue (Cmd+W, red button, Cmd+Q: gone in about
   three seconds and no hidden `.<name>.solidify-tmp` left beside the model).
5. Intel (`arch -x86_64`, then a real Intel Mac); a downloaded copy sent by AirDrop or a browser (Gatekeeper dialog, Open Anyway,
   `xattr`); the icon at 16 to 128 pixels in the Dock and Finder (only the 512 pixel image was looked at); a release build, its size
   and start-up time; the floor (macOS 11) on an old Mac; a virtual machine (the retry, or a sentence about OpenGL 3.2).

The 17 translations of "Reveal in Finder" are machine-made.

## The recipe for a Mac

```text
xcode-select --install                    # once: the linker, the SDK, lipo, codesign
rustup target add aarch64-apple-darwin x86_64-apple-darwin   # the version is pinned in rust-toolchain.toml
cargo test --workspace --locked           # the window's tests need no display
scripts/package-macos.sh                  # universal, ad hoc signature -> dist/macos/*.zip
scripts/package-macos.sh --arch arm64     # one architecture
scripts/package-macos.sh --check-bundle PATH/Solidify.app    # anywhere: the structure only
python3 scripts/make_icns.py              # rebuilds the icon from the logo (needs rsvg-convert and Pillow)
```

When a format is added to the program, add its extension and type to `Info.plist.in`; the test in `macos.rs` names it.
