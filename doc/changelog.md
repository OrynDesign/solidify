# Changelog

Entries are grouped by milestone, newest first. See the
[roadmap](../README.md#roadmap) for what is planned.

## Window: save dialog and languages

**Added**

- A language selector at the top of the window: English (the default), Italian,
  French, German, Spanish, Portuguese (Portugal), Dutch, Polish, Swedish, Czech,
  Greek, Romanian, Hungarian, Ukrainian, Russian, Simplified Chinese and
  Japanese. The change is instant, also for the messages already on screen; it is
  not remembered between runs.
- The `i18n` module of the window: 79 messages, one exhaustive `match` per
  language so that a missing translation does not compile, numbered placeholders
  and *label: value* wording that avoids plural rules. Tested on every platform:
  placeholders, completeness, no table that just repeats English, descriptions of
  every problem, warning and error.
- Chinese and Japanese: Noto Sans SC and Noto Sans JP cut down to the characters
  the texts use (223 and 225 characters, about 50 KB each, SIL OFL 1.1, licence
  in `crates/openstl-gui/assets/fonts/OFL.txt`). `scripts/make_cjk_fonts.py`
  builds them; `scripts/check_fonts.py` checks that every text of every language
  can be drawn.
- In the core, `Warning`, `Issue` and `Blocker` describe problems as data (their
  `Display` is the unchanged English text of the command line), and
  `OutputFormat` knows its file extensions (`extensions`, `ensure_extension`).

**Changed**

- **Convert** opens a save dialog for the folder and the name of the STEP file. It
  starts next to the model, with the model's name, and later in the folder used
  last; Windows asks before replacing a file.
- The Output drop zone is gone: there is nothing to drop for the output. The Output
  block keeps the format selector (only STEP for now) and the units. A dropped
  folder or STEP file is refused with a note.
- The report of the model in the window is a table of translated labels instead of
  the English text of the library, and what the window remembers (notes, failures,
  blockers) is data that is worded again whenever the language changes.
- The worker threads send typed errors instead of strings.

**Not yet**

- The window with the selector, the fonts and the save dialog has been compiled and
  linted for Windows but never run. Checked without opening it: all 17 languages
  pass `check_fonts.py`, and the Chinese and Japanese fonts parse and shape with
  the libraries egui uses.
- The translations have not been reviewed by native speakers.
- Chinese or Japanese letters in a file name are drawn as empty boxes (the fonts
  hold only the characters of the texts).
- The choice of language is not remembered.

## M1 - STEP export

**Added**

- STEP export (AP214): a closed mesh becomes a solid of planar faces, one per
  triangle, with edges shared between neighbouring faces and normals pointing
  outwards. Several separate pieces become several solids.
- Exact numbers: each coordinate is written as the shortest decimal that
  identifies the stored `f32`, so a value designed as `25.4` is exported as
  `25.4`; directions and normals are derived from those decimals.
- Units: millimetres (default), centimetres, metres or inches, written into the
  file. The numbers are never scaled.
- Export checks: a model whose normals all point inwards is turned around and
  triangles that collapsed to a line are left out, both with a note; holes,
  non-manifold edges, flipped triangles, degenerate triangles, cavities and flat
  shells are refused with the reasons and nothing is written.
- Safe writing: temporary file renamed when complete, no replacement of an
  existing file unless asked, the input file is never overwritten.
- Command line: `--unit`, `--overwrite`, a summary of the result and the unit used,
  and `openstl info` says whether the model can be exported.
- Window: units selector, the report says why a model cannot be exported and the
  Convert button is disabled then, Replace/Cancel before overwriting, result with
  faces and size.
- `scripts/verify_step.py`: checks a STEP file with OpenCASCADE against its STL.

**Verified**

- An independent STEP reader in the tests (references, shared edges, closed loops,
  planes, shells, rebuilt volume), OpenCASCADE on eight sample models (box, inch
  cube, L-bracket, hexagonal prism, 48-segment cylinder, sphere, two separate
  boxes, centimetres) and on a 199,080-face sphere, and a strict Part 21 parser.
- Measured, one thread: 200,000 triangles written in 0.85 s using 28 MB of memory
  (147 MB file, about 740 bytes per triangle).

**Not yet**

- Opening the files in Autodesk Fusion.
- The new controls of the window have been compiled and linted for Windows, not
  run.
- Every triangle is still its own face: merging them into real faces is M2.
- Repairing the models that are refused (holes, flipped triangles, cavities).

## Windows development setup

**Added**

- `rust-toolchain.toml`: pins Rust 1.92.0 with `clippy` and `rustfmt`.
- `.gitattributes`: LF in the repository, CRLF for `.cmd`/`.bat`/`.ps1`, binary
  files untouched, so working from Windows leaves no line-ending noise.
- `scripts/setup-windows.cmd` and `scripts/setup-windows.ps1`: check for Git,
  rustup (with the pinned toolchain) and the Visual Studio Build Tools, install
  what is missing through `winget`, and finish with a smoke test (`cargo test`
  and a debug build of the GUI). `-Check` only reports.
- README section "Setting up a Windows machine" and git workflow rules for
  working from more than one machine.

**Not yet**

- The setup script has never been run: the development server has no Windows or
  PowerShell. A first `scripts\setup-windows.cmd -Check` on a real machine is the
  safest start.

## M0.5 - 3D preview

**Added**

- `openstl-view` crate: turntable orbit camera with view and projection
  matrices, selectable up axis (Z or Y), zoom clamped in model radii, pan, fit
  and clipping planes that always enclose the model. Unit-tested.
- 3D preview of the loaded model in the window: left-drag rotates, the wheel
  zooms, Shift+drag or right/middle drag pans, double-click or **Fit** frames
  the model. Drawn on the GPU with flat shading; surfaces seen from behind are
  tinted orange to reveal holes and flipped triangles.
- New window layout: compact Input/Output zones on top, the preview in the
  middle and the validation report in a resizable panel on the right.

**Not yet**

- The OpenGL drawing and the mouse handling have been compiled and linted for
  Windows but never run. If the window does not open at all, try
  `multisampling: 0` in `crates/openstl-gui/src/app.rs`.
- STEP export (milestone M1).

## M0 - Project skeleton

**Added**

- Cargo workspace with three crates: `openstl-core` (library, no dependencies),
  `openstl-cli` (`openstl`) and `openstl-gui` (`openstl-gui`, Windows).
- STL reader for binary and ASCII files with structural format detection, which
  copes with binary files whose header starts with `solid`, trailing bytes, a
  BOM, CRLF and several solids. Truncated files, NaN/infinite coordinates and
  malformed numbers are reported with the triangle or line number.
- Vertex welding while reading, producing an indexed mesh.
- Mesh validation: bounding box, surface area, signed volume, shells, boundary
  (hole) edges, non-manifold edges, flipped triangles, inverted normals and
  degenerate triangles, with a readable report.
- Command line: `openstl info`, `openstl convert` and the `openstl <file>`
  shorthand, with exit codes 0/1/2.
- Minimal window: input zone and output zone with format selectors, drag-and-drop
  or click-to-browse, validation report and a Convert button.
- Project logo, generic `.gitignore`, this documentation.

**Not yet**

- STEP export: `convert` and the Convert button read and check the model, then
  report that export is not implemented (milestone M1).
- The Windows GUI has been compiled and linted for Windows, but not linked or run
  on a Windows PC.

**Measured**: 1,998,000 triangles (95 MB binary STL) are read and validated in
about 0.7 s, using 169 MB of memory, on one thread.
