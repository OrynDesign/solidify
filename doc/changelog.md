# Changelog

Entries are grouped by milestone or by piece of work, newest first. See the
[roadmap](roadmap.md#roadmap) for what is planned.

## 2026-11-19 - The visual identity of Solidify: the mark and the Ocean palette (`identity-dev`)

The window and the pages take the look of the brand files (`brand/`). Nothing the program does has changed.

- **Logo:** the Solidify mark (a black tile and an S in a cyan-to-blue gradient in front of its own triangle mesh) is painted in the window from the numbers of the SVG (`logo.rs`) and shown beside the title of the About card. The icons (`solidify.ico`, `solidify.icns`, `window-64.rgba`, the small and medium drawings, `doc/logo/solidify-logo.svg`) are made from it by `scripts/make_icons.py`. The header of the README is the lockup of the brand (the mark and the name, nothing else), in a light and a dark version made by `scripts/make_lockups.py`; the old banner and its generator are gone.
- **Palette:** the Ocean palette in the dark and in the light theme (`theme.rs`): the stage is the brand gradient, the text tones are the brand's, the accent is Ocean Cyan in the dark look and Ocean Ink in the light one, and the main button is a cyan pill with Ink text in both. There is a new `selection` colour and the focus ring is the accent. The default model colours, the orange of the back faces and the colours of the categories did not change. The light status colours are deeper so that they read as text.
- **Contrast:** measured with the WCAG formulas and tested, for the palette and for the texts the window really paints, in both looks; every measured pair is at least as good as before and the weakest is 4.59:1 (4.08:1 for faint text). A defect found in review is fixed: the label of a selected segment of a selector was painted in the wrong colour (2.11:1 in the dark look, 4.31:1 in the light one).
- **Pictures of the status:** `doc/status/*.svg` are regenerated from the new palette. The note [Visual identity](visual-identity.md) has the tokens, the contrast table, how to regenerate every asset and a study of the Inter font, which is not adopted.
- **Not seen:** the window on a screen. The layout was looked at in pictures drawn by the repository's own `render_previews` (a CPU picture: no OpenGL, so not the model colour, the deviation ramp or the back faces); not seen either are the icons in the file managers of the systems and the lockups on GitHub.

## 2026-11-19 - The program is renamed: openSTL becomes Solidify (`rename-dev`)

The program is called Solidify from today; it was called openSTL. The conversion and the window do the same as before; what changes for a user is listed here. The entries below were renamed with it: where they say Solidify, the program was still called openSTL.

- **Commands:** `openstl` is `solidify`, `openstl-gui` is `solidify-gui` (`solidify.exe` and `solidify-gui.exe` on Windows). The Cargo packages are `solidify-core`, `solidify-view`, `solidify-cli` and `solidify-gui` (`cargo build --release -p solidify-cli`), their folders `crates/solidify-*`, the Rust paths `solidify_core::`. `solidify --version` prints `solidify 0.1.0`.
- **Environment variables:** every `OPENSTL_*` is `SOLIDIFY_*` (`SOLIDIFY_GL`, `SOLIDIFY_BACKEND`, `SOLIDIFY_NO_OPEN_EVENTS` and the ones of the tests and the scripts), and `$OPENSTL` of `real_world_report.py` and `make_3mf_slicers.py` is `$SOLIDIFY`. The old names are not read any more.
- **Settings folder:** `%APPDATA%\openSTL` is `%APPDATA%\Solidify`, `~/Library/Application Support/openSTL` is `~/Library/Application Support/Solidify`, `$XDG_CONFIG_HOME/openstl` (or `~/.config/openstl`) is `$XDG_CONFIG_HOME/solidify` (or `~/.config/solidify`). The old file is not read and not moved: copy `settings.txt` to the new folder to keep the settings.
- **Repository:** `https://github.com/OrynDesign/Solidify`, written once in `Cargo.toml` (`repository`); the window takes the address of the About card and of the issue page of the Help menu from it. The repository does not exist under this name yet: the links do not open until it is renamed or moved.
- **What the program writes:** the `FILE_NAME` of a STEP file names `Solidify` (the author) and `Solidify <version>` (the preprocessor and the originating system); the face report has `"format": "solidify-face-report"`; the temporary file next to a result ends in `.solidify-tmp`; the report of the Help menu is the block `solidify-report` with the key `solidify:`, and the zip is `solidify-report-<time>.zip`. `scripts/collect_feedback.py` reads these and, for the issues filed before today, the old ones (`openstl-report`, `openstl:`, `- openSTL:`); its digest column is `solidify`.
- **Packages and desktop:** `solidify-<version>-linux-<arch>.tar.gz` and `solidify-<version>-macos-<arch>.zip`; `Solidify.app` with the executable `Solidify` and the identifier `org.solidify.solidify`; the desktop entry `solidify.desktop` (`StartupWMClass=solidify`, `Icon=solidify`); the window id is `solidify`. The files of the icons and the logo are named `solidify*`: `assets/icons/solidify*.{svg,ico,icns}`, `doc/logo/solidify-logo.svg`.
- **Scripts:** `make_batch.py --openstl` is `--solidify`; `real_world_report.py` runs `target/release/solidify` when `--bin` and `$SOLIDIFY` are not given.

## 2026-11-19 - The maintainer's Fusion answers of 2026-11-17 and 2026-11-18, recorded (`doc-dv`)

Documents only, no code. What Fusion said (the maintainer opened the files of the kits in `fusion-test/` of the branch `rev`):

- **Yes:** B-spline faces with and without `PCURVE`, non-rational and rational (one solid, the right volume, chamfer, fillet and Press/Pull work); polyline edges (a bracket,
  the model F and the model D: one solid, a chamfer and a fillet on an edge work); a hollow block (`BREP_WITH_VOIDS`) as one body with the cavity, in both orientations
  of the cavity shell; the model F found by fitting (1,692 faces: one solid); and the six files of milestone M1 that Solidify wrote (a plate, the model F and the model D,
  each plain and with `--nurbs`): one solid each, editable, chamfers and extrusions work, the top of the plate is one smooth face.
- **No:** a zipped STEP (`.stpZ`) does not open, so the zipped output is closed and will not be built. The model C (3 solids and 1 void) opens with two solids and its largest body as a
  surface body (1,917 faces in the file, 1,916 in Fusion; Stitch at 0.01 and 0.1 mm changes nothing; the shell is closed and valid in OpenCASCADE): it is kept as a test model and not chased.
- **Decisions that follow:** the B-spline output goes on (done: the curves for the edges, below), the `fit` search and the polyline edges are the default, the first release is a converter of STL files
  that recognises every kind of face, and the strict rule for `fit` (the model F at 2,055 faces declaring 8.6e-3 mm, not the 1,692 faces that declared 2.4e-2 mm).
- **Still to open in Fusion:** the files of `sw-dev` with the `fit` default (model G, model D, model F), and the model F with B-spline curves for the edges.
- The documents that said "not opened in Fusion" or "waiting for the maintainer's answer" for these are brought up to date: [architecture](architecture.md#the-size-of-the-step-file),
  [step-size-design](step-size-design.md), [step-lite-design](step-lite-design.md), [voids-design](voids-design.md), [nurbs-design](nurbs-design.md), [how-it-works](how-it-works.md),
  the [roadmap](roadmap.md), the table of [the real models](../samples/real-world/README.md) and `doc/status.json`.

## 2026-11-19 - B-spline patches: the curves where a flat face cuts a patch are in the STEP file, and `--nurbs` follows the default search

(`bspline-fit-dev`, on `sw-dev` `e04f047`; the numbers, the data a writer takes, how it is wired and the proposal for slice C are in [nurbs-design.md](nurbs-design.md), "Slice A2"). The survey numbers of the first three items are those of the search without fitting
(`SOLIDIFY_NO_FIT=1`); with the default search the model F has 2,311 loose triangles left instead of 6,590, and the model E, the model B and the model A are the same.

- **Edges that follow the surface** (`nurbs/boundary.rs`): along a run of the outline of a patch against one recognised plane the edge is the curve where the plane cuts the fitted surface
  (Newton's method on the signed distance, a cubic B-spline through the points, the ends stay the mesh vertices), as plain data for a writer (`Edge`, `Curve`). On the synthetic plate 99 of 126
  outline edges are curves, 1.0e-2 -> 1.6e-4 from the surface; on the real models the curves are within 2e-4 (model F, model D) to 9.5e-4 (model E, model A) of both faces (three curves of the model C are 1.9e-3 to 4.3e-3).
- **Canal fillets are fitted** (`study.rs`): a surface that leaves the facets by more than the limit is fitted again with a heavier fairness term (1e-4, then 1e-3) before it is skipped; the
  limit is not lifted. model F 188 -> 4,560 of 6,590 candidate triangles, the model E 69,989 -> 74,862 of 83,319, the model A 185,178 -> 195,946; a patch that fails is fitted up to three times (survey of
  model F 0.6 -> 1.6 s, the model E 3.0 -> 4.1 s, the model A 7.4 -> 10.2 s, up to three times that on a busy PC). Still skipped: model F 9 patches (2,025 triangles), the model E 7 (1,217) and 1,512 crumbs.
- **The surface follows the chords that stay** (`study.rs`, `fit_with_edges`): where a plane touches a surface tangentially there is no cut and the chords stay, and a surface fitted to the vertices only was up to 0.12 mm off
  them between two vertices 5 mm apart. The surface is now fitted again to the vertices and to points of those chords (refined until the vertices are within the tolerance and the points within five), and taken only if it
  stays within the limit of the facets (135 of 145 refits of the seven models were taken). model F: the largest distance of an edge from the surface goes from 0.12 mm (0.26 on four single edges) to
  4.3e-3 on the two canal fillets and the first patch, so the three patches that hold 4,176 of its 4,560 fitted triangles are within the ten tolerances at which the writer of B-spline faces keeps a patch as triangles (none was);
  the four patches of 96 triangles keep 1.4e-2 (and 0.025 against a cylinder or a cone, where no cut is made). On the model E, the model B and the model A the edges add almost nothing: what keeps a patch out is a
  cut between two patches (0.4 to 1.1 mm), which is slice C.
- **The curves are written** (`nurbs_faces.rs`, `brep.rs`; `solidify convert --nurbs`): for every run of the outline of a patch where a flat face cuts the surface, one B-spline edge (the writer's
  `Curve::Spline`: no new STEP entity) takes the place of the chain of chords in the loops of both faces, and the file declares the distance of the curve, not of the chords (the bump plate has three of its
  four walls cut as curves and declares 6.8e-4 where it declared 4e-2). A patch whose surface leaves the facets between the vertices (the check in both directions at 12 points to a side, where the survey
  takes 3) stays triangles, whatever the survey said. `convert` prints how many edges are curves and why patches stay triangles (`Kept as triangles:`, with their triangles). `Brep::node_of` (the node every
  mesh vertex became) is the one new piece of the B-rep.
- **`--nurbs` follows the default search** (fitting on; `--nurbs --no-fit` is the old one). Fewer faces on every model where the fitting changes anything: model F 1,726 faces against 2,042, model D
  1,869 against 1,909, the model C 2,201 against 2,221, model G 76 against 91; and what the fitting finds is exact where a B-spline face is an approximation. `--nurbs --no-fit` is the way to the three large B-spline
  faces of the model F (the two canal fillets and the tab rim: 3,351 faces of the mesh become 3, with 8 curves), which the fitting leaves almost nothing of.
- **The seven models, plain -> `--nurbs`** (faces, MB; release, one thread; in brackets what `--nurbs` gave before this branch): model G 76 -> 76 (91); model D 2,091 -> 1,869 (1,909), 1.3 -> 1.2 MB; model F
  2,055 -> 1,726 (5,390), 1.6 -> 1.4; the model C 2,612 -> 2,201 (2,410), 1.6 -> 1.5; the model E 74,508 -> 43,050 (43,602), 44.4 -> 28.3; the model B 155,389 -> 151,767 (151,947), 92.0 -> 90.2; the model A
  192,646 -> 141,096 (142,658), 117.8 -> 90.0. The gain over what `--nurbs` gave is on the small models; on the three large ones it is 779, 183 and 1,779 triangles more in B-spline faces, for 2.7 to 3.3 times the
  seconds. The files declare at most 0.04 mm, where a face has an edge as far as the rule of ten tolerances allows.
- **Checked in OpenCASCADE** (`scripts/verify_step.py`): the plate, the model D, the model C and the model F (`--nurbs`: volume 3.4e-4 and area 1.6e-4 off the STL's) pass; the model C file has one degenerated edge in a face on a B-spline surface (valid, but OpenCASCADE counts the edge as "other"). The model F
  `--nurbs --no-fit` is a valid solid whose volume is 4.4e-3 below the STL's, which the script fails at 1e-3: the surfaces pass through the vertices, the mesh alone says they hold 5.84 mm3 less than its
  facets and the file differs from the plain one by 5.86 (rounder than the STL, not wrong).
- **Slice C measured, not built** (the proposal is in the note): what keeps the large models out is the cuts between two patches (the model B's 142,483 triangles, the model E's 16,037 and the model A's 23,389 are
  in patches whose outline is farther than ten tolerances) and the faces that a cut goes through (the model A's 110,005 and the model E's 23,279 triangles are in patches that hold only part of a face). Fitting every
  surface to the chords of its outline (one word, not in the code) takes the model B from 151,767 to 40,279 faces (51 MB), the model E to 33,029 and the model A to 121,455; a layout by face is estimated at +88,768
  triangles for the model A and +10,765 for the model E.
- **Tests and tools**: the ignored real-model tests of `nurbs/real.rs` print the survey of the seven models as JSON lines (candidates, patches, the patches smoothed harder, the patches a writer would take, the
  skips by reason, the outlines), look at chosen patches and outlines, audit every curve, count what lies across the outline edges, check the two canal fillets of the model F, check every fitted patch again
  with 12 points to a side instead of 3 (model F: nothing over the limit; the model E 5 patches, the model B 2 and the model A 43 are over it: the writer takes 12 and keeps them as triangles, the survey keeps 3),
  read the files of the writer back with the independent reader and estimate the volume that the surfaces hold more than the facets; the unit tests cut an exactly known graph and the synthetic plate, make a
  surface that left a chord follow it, refuse chords that the vertices contradict, and write the plate with its curves (the independent reader finds three B-spline edges on both faces).
- **Not verified**: Fusion on a file with these curves (only the maintainer has Fusion, and no file of this kind written by Solidify was opened there), OpenCASCADE on the model E, the model B and the model A (the shared PC
  had 1 GB of RAM free), and the experiment of slice C in OpenCASCADE. On this Windows PC four tests fail for Windows reasons that are not in this code (two of the CLI expect `rep/` where the program prints
  `rep\`, two of the core write a file named `we,ird "name".stl`).

## 2026-11-18 - the finder of surfaces from loose triangles is the default, and `--no-fit` turns it off

([rounds-design.md](rounds-design.md) section 8; numbers in [the samples](../samples/real-world/README.md); `recog-dev`)

- **`fit` is on by default** in the library, the command line, the batch and the window, and **`solidify convert --no-fit`** turns it off (a
  conversion, a conversion with `--report`, a batch, and `info --report`; `--fit`, which was experimental and off, is gone; `analyse_with_fit`
  and `batch::Options::fit` are the same switch for a program). Model G 91 to 76 faces, model F 5,390 to 2,055 (3.4 to 1.7 MB with the polyline edges), model D 2,131 to
  2,091 (1.37 to 1.35 MB), the model C 2,632 to 2,612 (1.733 to 1.727 MB); the model E, the model A and the model B are byte for byte as before (more than 20,000 triangles are left
  for the finder, which skips them). All four valid in OpenCASCADE (volume 1.4e-4 to 9.2e-4 off the STL's); not opened in Fusion. The independent reader of the tests reads model G and the model C
  (as it does without fitting) and refuses model D and model F, with and without fitting (see section 8).
- **It adds faces and no uncertainty.** The search with fitting is built beside the one without it and kept only where it leaves fewer
  faces and declares no more (`max(deviation, edge mismatch)`, or a tolerance), and its faces go back to triangles where a circle, a curve,
  a chord or a corner is farther from the surfaces beside it than the search without fitting declares, and no corner is moved farther than the
  search without fitting moved one. On none of the seven models is the file larger, has more faces, declares more uncertainty or has a larger
  `Deviation:` (the mean distance of the vertices is larger on model G, model D and model F: faces that were triangles are surfaces now).
- **Two failures at their root.** A strip of one facet is no cone: the median corner of a fitted surface must be within 9 tolerances of it
  (the rows of the facets of a sphere were 38 cones and cylinders, 24 tolerances off at the median corner and 146 at the worst). A circle about the axis of a fitted cone or torus was
  off the plane that cuts it (3e-2 mm on the model C, and the file declared 2.4e-2 on model F): it is chords now, unless it is within
  the budget. A third test (the octagonal hole) had an out-of-date number: the pin round it is a cylinder that only fitting finds.
- **`--nurbs` was built on the search without fitting** until 2026-11-19, as Rosso measured it (it was refused together with `--fit`; fitting is the default now, so
  `--nurbs` turned it off by itself and `--no-fit` changed nothing with it): the files of `convert --nurbs` were those of `b36d9ff`. It follows the default search now (entry above).
- **Costs** three to four times the conversion time on a part of 7,000 to 14,000 triangles (0.09 to 0.16 s become 0.4 to 0.7 s), nothing on a larger model.
- **Not verified:** Fusion on any of these files (the model F is not the one the maintainer opened, 2,055 faces against 1,692); the window.
  Five tests of the Rust workspace fail on Windows for reasons of the platform and not of the finder (two of the command line expect `/` in a path, two of the batch
  write a file named with a quote, one of the window reads a macOS `Info.plist`; none was run on `sw-dev` itself).

## 2026-11-18 - polyline edges by default, B-spline faces in the STEP output (opt-in)

(`bspline-write-dev`; [nurbs-design.md](nurbs-design.md#slice-b-the-writing-side-what-exists-2026-11-18), [step-size-design.md](step-size-design.md))

- **Polyline edges and planes without a reference direction are the default** (`StepOptions::compact`, `ExportOptions::compact`; `solidify convert
  --no-compact` writes the usual entities; the window takes the default). The maintainer opened such files in Fusion on 2026-11-17 (one solid, the right
  volume, chamfer and fillet work). The seven real models are 12% (model G) to 21.5% (model E) smaller, 20.3% in all (342.5 MB to 273.1 MB); with `--no-compact` the
  files are byte for byte the old ones but for the time of the header. OpenCASCADE judges model G, model D, model F and the model C valid;
  `scripts/verify_step.py` counts the edges it reads as B-splines of degree 1 as polylines.
- **`Surface::Nurbs` and `B_SPLINE_SURFACE_WITH_KNOTS`**: a face on a bicubic, non-rational B-spline surface is written as the surface of an `ADVANCED_FACE`
  (no `PCURVE`), and the file declares four times the largest distance of a corner or an edge of such a face from its surface.
- **The independent reader evaluates B-spline surfaces** (`step/testkit.rs`): de Boor from the textbook, the nearest point, the distance of every edge point from the
  surface within the declared uncertainty, the volume and the area by Green's theorem over the parameters that the loops enclose; seven negative tests (corrupted files that it
  must refuse).
- **`solidify convert --nurbs[=TOL]`** (experimental, off by default, one model): the patches that `nurbs::survey` fits to within TOL become faces on B-spline
  surfaces with the straight mesh edges as their boundary; a patch whose chords are farther than ten tolerances from its surface stays triangles. A synthetic bump plate goes
  from 869 faces and 465 KB to 6 faces and 29 KB (valid in OpenCASCADE, volume 2.9e-5 of the STL's). **The model F: the library fits one patch of 188 triangles (47 faces) and
  its chords are 0.019 mm off the surface (0.088 with the tight fit), so the file declares 0.078 mm; at the default tolerance no patch is replaced.** `scripts/verify_step.py`
  has `--bsplines N`.
- **The real models with `--nurbs=0.002`** (the model F needs `0.005`): model D 2,131 to 1,909 faces (two patches), the model C 2,632 to 2,332 (six), both valid in
  OpenCASCADE with the volume within 1.4e-4 and the area within 1.0e-4 of the STL's; the independent reader reads the faces on B-spline surfaces of these three files
  (an ignored test). Files to open in Fusion: `out/m1/` of the work (the model F, the model D and the bump plate, each with its normal file beside it).
- **Not verified:** Fusion on a file that Solidify wrote with a B-spline face; OpenCASCADE on the model E, the model A and the model B with the compact entities (not enough
  memory on the shared PC at the time); the independent reader on the whole real model D and model F (it cannot read a cylinder with arcs on three circles, nor a torus
  that ends in chords, with or without any of this).

## 2026-11-17 - the licence is GPL-3.0-or-later, source headers, the About card, a CLA draft

The maintainer decided the licence of the project (nothing had been published): the **GNU General Public License, version 3 or later**,
Copyright (c) 2026 Edoardo Guerra. The texts are drafts that no lawyer has reviewed; the questions for the lawyer are in the report
of the work. See [Licensing](licensing.md).

**Also on 2026-11-17: recognition on the real models, the opt-in finder, a study** (two engineers; [walls-design.md](walls-design.md) sections 9-10, [rounds-design.md](rounds-design.md) sections 6-7, [solidcraft-study.md](solidcraft-study.md); numbers in [the samples](../samples/real-world/README.md))

- **Arcs that end against flat faces** (open chains against one or several oblique planes, a perpendicular plane in a chain, one closed loop of flat faces; a face is accepted only if every edge of its loop is justified by what lies across it and at least three edges across a slanted flat face, so that the strips of a sphere or a torus stay refused), **a pin with one flat** (a D-shaft: 183 faces to 4 on a synthetic pin) and **the patches of an already found cylinder**: the model C 2,978 to 2,632 faces, model D 2,315 to 2,131.
- **Cylinders that end in chords against loose triangles and the quads of a fillet** (twelve holes of the model E; its declared uncertainty 5.6e-3 to 7.0e-3 mm): the model E 75,456 to 74,508.
- **`solidify convert --fit`** (experimental, off by default): the finder of surfaces from loose triangles is valid in OpenCASCADE on the real models (positions keep 7 decimals with it; two grazing pieces of one fillet are written in chords; neighbouring flat facets turn by at most 30 degrees) and takes the model F from 5,390 to 1,692 faces; it stayed off because two repository tests failed with it on (it is the default since 2026-11-18, above). A latent crash (a curved face across the straight edge of a cone read as a plane) was fixed.
- **A read-only study of SolidCraft** ([solidcraft-study.md](solidcraft-study.md)): no recognition of surfaces from meshes, the same STEP entity graph as ours, nothing to reuse now.
- **Dead ends, recorded:** a per-patch cap or a bigger budget for the finder on the model E (four times slower, no gain), the arch of the model F and its 45-degree cones (they need the arcs, the cones, the end fillets and the resolution at once), the R5 bore of the model E (a chord of radius 5 sags 6.8e-3, 3.4 times the cap: it needs the fillets beside it to carry the exact circle, that is B-spline patches).
- **Not verified:** Fusion on any of these files; the window (the About card in particular) on any screen.

**Added**

- **`LICENSE` is the GPL v3** (verbatim, replacing Apache-2.0) and **`NOTICE`** adds the only terms that section 7 allows (the
  notices and attributions stay, a modified version is marked, no trademark rights in the name and the logo), a request (not a
  condition) to credit the author, and the third-party material: the seven sample models are not covered by the GPL.
- **Source headers**: three lines (`Copyright (c) 2026 Edoardo Guerra`, `SPDX-License-Identifier: GPL-3.0-or-later` and `Additional terms
  (GPLv3 section 7): see the file NOTICE.`, the notice that section 7 asks for) at the top of the
  files that can carry a comment (179 today), written by **`scripts/license_headers.py`** (`--check` lists the files without them and exits 1,
  `--apply` adds them; the release program converts a model into the same STEP before and after). The metadata, the macOS
  `Info.plist.in`, the Windows version resource and the `README.txt` of the two archives (which now carry `NOTICE` and say where the source is) say the same.
  The STEP files that the program writes carry no copyright and no owner.
- **Help > About Solidify...** (`about.rs`, `about_card.rs`): version, copyright, the notice of the GPL, two links and a line about
  `NOTICE`, in English in every language (two new texts, machine-made: the menu entry and the title). Never seen on a screen.
- **`CLA.md`** (a draft: a licence grant, not an assignment), `CONTRIBUTING.md` and the pull-request template.
- **`scripts/make_third_party_notices.py`** and the inventory of the 224 crates and the fonts in `doc/licensing.md`.
- `samples/real-world/README.md` says where the models come from: the model A page says CC0 (read on 2026-11-17), the other six
  were not checked.

**Fixed**

- The Japanese text of a model that cannot be made into a solid (`BlockTopology`) used two characters that no embedded font has
  (構 and 築) and drew empty boxes; `scripts/check_fonts.py` had failed for `ja` since it was written. It is reworded with glyphs the
  subsets have; the check passes for all 17 languages. Machine-made, no native review.

## 2026-11-16 - solids with voids, 3MF from slicers, the position of text files, walls and chords on real models, a lighter writer, and the tools

On 2026-11-14 the maintainer tried the program on seven real models (now in
[`samples/real-world/`](../samples/real-world/README.md)) and found that the recognition of faces and curved surfaces is the
weak part, that the STEP files are far too heavy (about 160 MB for the model A, because a face costs about 800 bytes) and that two
models are refused. Eight engineers in three teams worked on it on 2026-11-16; this is what reached `sw-dev` (every piece
rebased, checked and merged `--no-ff`), up to `1bb2ef1`. **Nothing of it was opened in Fusion, and nothing of the window was
seen on a screen.** The numbers of the seven models are in the README of the samples (the binary of the lead's gate at
`ac7335a`); the notes are the sources: [voids](voids-design.md), [tolerance](tolerance-design.md), [STEP size](step-size-design.md),
[other encodings](step-lite-design.md), [NURBS patches](nurbs-design.md), [walls](walls-design.md), [chords and the finder of surfaces](rounds-design.md) and [the 3MF audit](3mf-audit.md).

**Added**

- **Solids with voids** (`cavity-dev`, merged with `5672f20`; `nesting.rs`). A closed piece that faces inwards inside a piece
  that faces outwards is a cavity, and it is written as a `BREP_WITH_VOIDS` (each void an `ORIENTED_CLOSED_SHELL` with the flag
  `.F.` of a shell written like any other); a solid that lies in a cavity is one more solid. Orientation first: where the file
  is ambiguous the way a piece faces decides, so three nested pieces that all face outwards stay three solids. Containment is the
  generalised winding number of one vertex; a cavity that touches, crosses or overlaps another shell of its solid is refused with
  the reason, a thin one is never refused for being thin. `model-c.stl` (3 solids and 1 void) and
  `model-b.3mf` (4 solids and 1 void), the two models that were refused, convert. Explanation:
  [How hollow parts are written](how-it-works.md#how-hollow-parts-are-written); design: [voids-design.md](voids-design.md).
- **The voids in the interfaces** (`3mf-dev`, merged with `200ff26`; `c8dfb99`, `09a4bd0`, `61dd56e`). `ExportReport.voids`; the command line writes
  `1 solid(s) and 1 void(s), 12 faces` in the result line and `Solids        : 1 and 1 void(s)` in `info`, both only when there is a
  cavity (a model without one prints what it always printed); the card of the result in the window says "Solids: N. Voids: M.", a row
  of the queue "Done. Faces: n. Voids: m. ...", and the report of the Help menu ", voids N". Two new texts in the 17 languages
  (`SolidsVoids`, `QueueDoneVoids`, machine-made, no new glyph) and the text of `BlockTopology`, which also carries the refusals of the
  cavities, reworded ("The model cannot be built as a solid: {0}"). Never seen on a screen.
- **3MF from slicers** (`3mf-dev`, `5116f71`; `threemf/slicer.rs`, `scripts/make_3mf_slicers.py`; [3mf-audit.md](3mf-audit.md)). The audit of
  the reader against the layouts that slicers write (14 synthetic packages, because the Bambu Studio file of the maintainer is the
  only real one; against the command line before it 5 of the 14 differed, against the new one none) found four faults, all fixed (the
  first gave a wrong solid): the **modifiers, support blockers and enforcers** (a part of a Bambu Studio or OrcaSlicer object,
  a volume of a PrusaSlicer object, read from the slicers' own settings files) and the items marked `printable="0"` are left out and
  counted in `Warning::SkippedObjects` (a PrusaSlicer modifier that stuck out of the part used to be a second shell: the file
  converted into a solid 12 mm tall instead of 6 mm, with no warning); a **negative volume** is refused by name
  (`Error::UnsupportedFeature`); copies, instances and an object of several normal parts are several objects, refused with their
  number. 19 tests, and eight mutants of the new logic each caught; the real Bambu file is read where the slicer puts it (an ignored test). **Not checked against a real
  file:** PrusaSlicer, Cura and the parts of Bambu Studio and OrcaSlicer other than a normal part (the audit lists the real files that
  would settle it).
- **The position of text files** (`3mf-dev`, `c3ad0c7`; `position.rs`, `Mesh::offset`, `Brep::translate`, `Solid::placed_brep`; the guard
  `position/guard.rs`, `a42b917`). A part that sits far from its origin in an ASCII STL, a PLY text or a 3MF is read about a round
  centre and the finished B-rep is moved back, so that the same part gives the same faces wherever it sits: a rounded box as text is
  26 faces at the origin and at (600, -250, 15), where it was 8,510. Binary STL and PLY `float`s have no digits to read back and are not
  touched (a turned dome as binary STL is still 2,001 faces at 1,000 mm), OBJ is on hold and untouched, and text with seven digits or
  fewer is a toss-up. Explanation: [Where a part sits](how-it-works.md#where-a-part-sits-text-files-are-read-about-a-centre).
  The model B went from 154,970 to 155,389 faces because its 3MF is read about its own centre.
- **The lattice of a binary file** (`tol-dev`, `f61c972`; `precision::lattice_step`). A binary file whose numbers were rounded to
  a decimal step (every coordinate of `model-a.stl` is a multiple of 0.001 mm) is read like the digits of a text file. The
  Model A is not improved on purpose (the second look is skipped above 60,000 triangles); a test box with every edge
  rounded, rounded to a micrometre, is 26 faces instead of 1,302, and eight finely meshed parts rounded to 1e-3 were tried for these
  pages: five stay broken. Explanation:
  [Binary files rounded to a decimal step](how-it-works.md#binary-files-rounded-to-a-decimal-step-the-lattice).
- **`Regions::boundary_tolerance`** (`94b98ea`): the limit for the corners on the edge where two surfaces meet. It was dead code when
  it was merged, and is read now by `bands::march_pass` (the countersink below) and by `brep.rs` (the chords).
- **Walls of real meshes** (`walls-dev`, `3bae42f`, `8987a0f`; [walls-design.md](walls-design.md)). The arcs of an outline and the short last facet
  of an arc go to the cylinders; **arcs that end against planes that cut them obliquely** are cylinders with B-spline edges;
  **a countersink that cuts into the wall of a counterbore** is a cone, a cylinder and the curve between them; the tip of a small oval stays
  in its wall (a test of curvature). Model G **503 to 91 faces**, model D 2,888 to 2,315, the model C 3,099 to 2,978; `crates/solidify-core/tests/real_world.rs`
  keeps model G at 100 faces or less; the 88 conversions of the regression give no difference and the position battery (308 conversions) has none that
  differs from the part at the origin. Explanation: [Walls of real meshes](how-it-works.md#walls-of-real-meshes-oblique-ends-countersinks-and-the-tips-of-ovals).
- **Chords** (`rounds-dev`, `ac7335a`; `chords.rs`, `StepOptions.chords`, on by default). A curved face whose boundary is no exact curve ends along a
  chain of straight chords inside the uncertainty the file declares (a chord may be off its surfaces by 1.5 times the sag of the facets, at most
  2e-3 mm): model F 8,716 to **5,390 faces** (the file 7.1 to 4.0 MB), the model E 76,694 to 75,456 (58.3 to 57.2 MB), the model A 192,669 to
  192,646. A file with chords keeps seven decimals in its positions, because six made three thin triangles of the model E no valid faces for
  OpenCASCADE. **Not opened in Fusion.** Explanation: [Chords](how-it-works.md#chords-where-a-curved-face-ends-and-no-exact-edge-is-known).
- **The reset card** (`dialog-dev`, merged with `5a8d279`; `reset_card.rs`). Settings > Reset settings... asks in a card of the
  window (modal, dimmed area, Cancel and Escape change nothing, the keyboard starts on Cancel) and no longer in a native message
  box, which looked like an old Windows box (the maintainer's remark of 2026-11-14) and needed `zenity` on Linux. No new text; 13
  tests drawn in memory. The secondary buttons of the queue and of the Help card show the keyboard focus now. **Never seen on a
  screen; to be tried again by hand.**
- **A faster, scalable `scripts/verify_step.py`** (`step-lite-dev`, `3a97dad`): it judges the model A (192,690 faces as OpenCASCADE
  reads them) in 204 s and 3.4 GB, the model E in 82 s, with `--timing`, `--solids` and `--voids`; 41 tests. **`scripts/real_world_report.py`**
  (the table of the seven models, with `--step`, `--json` and `--compare`) and **`scripts/step_stats.py`** (where the bytes of a
  STEP file go), each with tests; **`scripts/make_3mf_slicers.py`** (the 14 packages) with its 17 tests. Six hollow parts in
  `scripts/make_parts.py`. The script tests are 192 on Python 3.6.
- **The STEP writer as a sink** (`step-size-dev`, `0b21550`; `step/sink.rs`, `edges.rs`, `faces.rs`, `shells.rs`): dense numbering,
  every entity written after what it refers to, geometry that repeats written once, computed positions to a thousandth of the
  declared uncertainty, an uncertainty that covers the end vertices of circles and curves. Files are 0.9% (the model E) to 7.6%
  (Model G) smaller on the same faces; the model A takes 16% more time and 35% more memory to write. `StepOptions::compact`
  (polylines for straight edges, `$` for the reference direction of a plane) is written and tested and is **off**, with no
  command-line flag, until the maintainer's Fusion test. A comparer of two STEP files (`step/same.rs`) with the old writer kept as
  the oracle for the tests. See [The size of the STEP file](architecture.md#the-size-of-the-step-file).
- **A library for B-spline patches** (`nurbs-dev`, `74f7e8b`; `nurbs/`): the surface, the fit, the parametrisation, the check in both
  directions and a survey of the free-form regions of the real models. **Nothing calls it: no output, no option and no entity
  changes**; writing such faces waits for the maintainer's answer on Fusion ([nurbs-design.md](nurbs-design.md)).
- **Studied and not built** (`3a97dad`, [step-lite-design.md](step-lite-design.md)): a zipped output (22.7% of the size; the plan is
  written and goes ahead only if Fusion opens a `.stpZ`), AP242 tessellated and faceted forms (not valid as solids, or heavier than
  the default).
- **Tests.** The gate of the lead at `ac7335a` read 1,075 passed and 15 ignored (command line 26 and 75, core 642 with 9 ignored and
  2 integration tests, window 315 with 6 ignored, view 15), the 88 conversions judged by OpenCASCADE gave no difference, and
  `make_batch.py` and the 80 shader checks passed. The guard of `Brep::translate` (`a42b917`) and the ignored tests of the independent
  reader on the real models (`cargo test -p solidify-core --release -- --ignored real_`: the model C and the model B as `BREP_WITH_VOIDS`,
  the real Bambu file, the survey of the free-form regions) pass; two of them had failed on `sw-dev` because nobody had run them, and
  the reader now reads a circle cut into arcs by the faces beside it and a reference direction that is perpendicular to a millionth of
  a radian, as a receiver does (`2cecf7d`).

**Changed**

- **Recognition on the real models.** The limit for a small triangle follows the noise of the numbers and not half of the tolerance
  (`26a50b2`), and a facet with a sliver stays in its strip while the sliver is asked to be taken out (`5c5d86e`): the turned `domed`
  part, 29 faces at 35 of 71 positions from 0 to 700 mm in steps of 10 and about 8,700 at the other 36, is 29 at every one, and
  `rounded_box` as well; the real models gained at most 0.4% of faces at that commit (small triangles that were merged). Explanation:
  [Slivers, short corners and the order of the search](how-it-works.md#slivers-short-corners-and-the-order-of-the-search);
  measurements: [tolerance-design.md](tolerance-design.md). **Not solved:** a binary STL at 1,000 mm (the turned dome and rounded box
  are 2,001 and 2,039 faces, tried again for these pages), the largest deviation of model G went from 7.2e-5 to 5.0e-4 mm, and the three
  arcs of the stepped bore of model F are still refused.
- **The text about inward shells** (`dialog-dev`, `68af248`). A shell that faces inwards is a cavity now unless it lies in no solid
  (or in another cavity): the command line says "N of M shells face inwards but are not a cavity of any solid (they lie inside no
  solid): flipped parts are not supported", and the window's text was reworded the same way in the 17 languages (machine-made, no
  new glyph). The old text said that cavities were not supported.
- **The repair turns the pieces by the rule of the export** (`8427106`): a hollow part with every normal reversed becomes the hollow
  part (it was refused for its cavity); two of the eight ways to face a wall, a cavity and a ball still export overlapping solids,
  and one case is new (a solid and, inside it, a second solid with a void). An earlier version counted ray crossings by parity and
  disagreed with the export; it made a solid of one of two overlapping cavities, and now they are refused with the reason.

**Decided by the maintainer, not built.** An **update notice** (his answers of 2026-11-16; no code exists): first Help > "Check for
updates", which opens the Releases page of the repository in the browser (the program itself makes no network call); then a notice at
start-up when a newer version exists, **on by default** and with no question at the first run, that carries the version and a link and
nothing else (no download and no installation inside the program), can be switched off in Settings, and would remember "skip this
version" and the time of the last check in `settings.txt`. Whether it also announces pre-releases is undecided. It starts when the
repository becomes public, which he will do when a stable version converts STL to STEP with enough reliability, precision and
lightness. **The settings survive an update**: they are in a per-user file and a newer version only adds keys; the rule for the code
is never to rename a key or change what it means. A "portable mode" (a `settings.txt` next to the program wins) is not built. See
[Architecture](architecture.md#the-window).

**Corrected in the documents**

- The sentences that said cavities are refused (README, usage, how it works, architecture, roadmap, status), that two of the seven
  real models are refused, that three of the eight nesting patterns export overlapping solids (two do), that the reset question is
  a message box that needs `zenity` or an `NSAlert` (the two port studies), that the entity numbers come from counts, that
  `verify_step.py` does not finish on a file of 190,000 faces (it does: the entry on the repair of caps, below) and that the menu
  bar has no Help entries. Then, after the later merges: that `Regions::boundary_tolerance` is read by nothing, that the command line
  and the window say nothing of the cavities, that the modifiers of a slicer are merged into the part or the object is "2 objects", that
  no file from a slicer was tried (one was), that every input is read as `f32` (the text formats are not), that the tolerance note's
  battery had the ovals and the turned dome and rounded box left over, that the NURBS note says nothing is built (the library is), that
  the table of the real models was measured before the walls, the chords, the writer and the position (it was measured again with
  the binary of the gate), and the test counts. The status has checks for voids and for the reset card.

**Not done, and in progress.** More recognition (the fillet networks of the model E and model F need B-spline patches or the finder of
surfaces from loose triangles, `fit.rs`, which is in the code but off (work in progress, [rounds-design.md](rounds-design.md)); the mitre of two equal fillets; the pinch fan cut was not built).
**Not verified:** Fusion on any of the above (a kit of test files for the voids, the polylines, the zip and the B-spline faces was handed to
the maintainer and his answers are awaited), the window on any screen, a real PrusaSlicer, Cura or OrcaSlicer file, and the OpenCASCADE
verdict on the model B's file of today (the gate's log stops after "make the shape").

## Window: the colour of the model

The maintainer asked for it: in the Settings menu a person can change the colour of the model (any colour) and put it
back quickly. **The default is exactly what it was** (`Palette::model` of the look: dark `0.76 0.79 0.85`, light
`0.50 0.54 0.62`). Design and hand test: [model-colour-design.md](model-colour-design.md). **Never seen on a screen**; the
window of this build was never run on any system.

**Added** (`color-dev`, merged with `6330180`):

- **Settings > Model colour**, a submenu after Surfaces with **Choose a colour...** (a swatch of the colour in use) and
  **Reset to default colour** (greyed while it is the default).
- **A card**, drawn by hand in the look of the window (egui's own picker is English only, switches the colour space of the
  whole window and has no hex field): a square of saturation and value, a bar of hues, a hex field (`#RRGGBB`, `RRGGBB` or
  `#RGB`; red while it is no colour) and R, G and B number fields. It floats at the top right over the inspector, is not modal
  and the model changes live behind it; it closes with its button, Escape or the menu entry. There is no OK and no Cancel:
  Reset is the way back. The mouse over the card does not turn the model.
- **Remembered** in `settings.txt` as `model_colour = #RRGGBB`, only when a colour was chosen: the file of a person who never
  chose one is byte for byte what it was, an older program skips the line, and **Reset settings...** clears it.
- **Only the plain model uses it**: Deviation and Shapes never read the choice (their colours mean something), and the
  orange of surfaces seen from behind stays (a model chosen orange loses that signal; the inspector still lists the faults).
  The colour chosen is that of a face that looks at the light, the others are darker, down to 30%.
- Three new texts in the 17 languages, machine-made (`MenuModelColour`, `ModelColourChoose`, `ModelColourReset`); no font
  subset had to be rebuilt.

**Checked** (by the author, and the gate run on `sw-dev`): 39 new tests (the conversions between hex, bytes and hue-saturation-value
are exact for all 16.7 million colours, an ignored test run once; the file, the menu rows and the swatches in both looks;
the card at three sizes, a drag, a typed hex and number, Escape with and without a menu; the layout in 17 languages) and
`scripts/check_shaders.py`, which draws the plain program on Mesa (OpenGL core 3.3 and ES 3.2) with each look's colour, six chosen
colours and a back face: it has 80 checks now (52 before) and 28 of them fail with a deliberately broken shader.

**Not yet**: nothing of it was seen on a screen (the square and the bar are meshes laid out in memory; the 60 Hz of a drag
repaints the 3D view as an orbit does); the square and the bar answer the mouse only (the hex and the numbers can be typed
and tabbed to); no eyedropper, no palette of swatches, no colour per look; 8-bit colours; the card covers the top of the
inspector while it is open.

## Window: the Help menu, to report a problem or send feedback

The maintainer asked for three things in the **Help** menu: a way to report a problem with a model (a description, the input file
type, the output file type and the operating system), a way to attach the model and, if wanted, the result, and a way to collect the
requests and the feedback that come in. Design, privacy rules and hand test: [feedback-design.md](feedback-design.md) (the design note of the
author, corrected after the cross-review). Usage: [Reporting a problem or sending feedback](usage.md#reporting-a-problem-or-sending-feedback).
**Nothing of the window was seen on a screen, and nothing of GitHub was tried.**

**Added** (`help-dev`, merged with `38dff12`):

- **Help > Report a problem...** and **Help > Send a request or feedback...** open one card (kind: problem, request, other feedback;
  a text of at most 6,000 characters; input and output type; the operating system, looked up on a thread of its own with the standard library
  only; the version with its commit; technical details; the model and the result as ticks that are off at every opening and never
  remembered; **Preview**, **Copy report**, **Save bundle...**, **Open the issue page**).
- **No networking, no new dependency.** The browser is opened on the project's GitHub *new issue* page with the text in the address, and the
  person presses Submit there. **The text is in the address, so GitHub receives it when the page opens**; the card says so and *Copy report*
  keeps it private until the person decides. The address is under 4,500 bytes; a longer report is cut there, with the whole report on the clipboard.
- **The bundle**: `solidify-report-YYYYMMDD-HHMMSS.zip` with `report.md`, `model.<ext>` and `result.step` (the last two if ticked), written by a
  new ZIP writer in the core, **`solidify_core::zipwrite`** (a new public API: `ZipEntry`, `ZipTime`, `write_zip`, `write_zip_file`; no ZIP64,
  at most 65,534 entries). GitHub takes a `.zip` of up to 25 MB and, by its documentation, not an `.stl`, `.step`, `.3mf`, `.obj` or `.ply`.
- **The commit in the version line** (`0.1.0 (ab12cd3)`; `-dirty`; just `0.1.0` without `git`): `build.rs` of the window.
- **The receiving side**: `.github/ISSUE_TEMPLATE/` (two templates and `config.yml`) and `scripts/collect_feedback.py`, a CSV and a Markdown digest of the
  issues, with its 37 tests ([Building from source](building.md#collecting-the-reports-feedback)).
- 61 new texts in the 17 languages (machine-made); the Latin, Greek, Cyrillic, Chinese and Japanese font subsets were rebuilt.

**What the cross-review corrected** (two reviewers who had not written it, and the author's third round): 

- **The promise.** The line under the buttons did not say that GitHub receives the text as soon as the page opens, before Submit (the note said it
  did); it does now, in the 17 languages, and the note says that the address is also in the history of the browser and, on Linux, in the process list.
- **The budget of the address was 6,000 bytes and is 4,500.** A reviewer measured GitHub against a public repository with a visitor who is signed out
  or whose session has expired: the text survives the sign-in up to about 5,700 bytes, is lost from 5,749, GitHub answers with an error from 6,990 and a
  refusal from 8,200, and a Chinese or Japanese text fails near 4,800. The card tells the person to press the button again after signing in, and the text
  stays in the box (a *Clear text* link empties it). What a signed-in person gets was not measured.
- **Reader errors no longer echo a file's words** into a report (the technical details are on by default): `invalid number ...`, a part of a 3MF, the
  name of an element of a PLY header are left out.
- **Windows: `reg` is asked for four values** (`ProductName`, `CurrentBuildNumber`, `DisplayVersion`, `UBR`), by value and never the whole key, which also
  holds the name of the registered owner and the product id; `reg`, `cmd`, `sw_vers` and `sysctl` are started by their full paths, so that a `reg.exe`
  unpacked beside the program is not run; the output of a command is read while it runs, so a long output cannot stall the lookup.
- **The scrub** that replaces a path by `<path>`: a path may now follow any character that is not a letter, a digit, `/`, `.` or `:`, and more shapes are
  recognised (`//nas/share`, `\Device\...`, `..\x`, `C:x`, `%USERPROFILE%\x`, `$HOME/x`, `file:/home/x`, `host:/home/x`); it is stable in one pass
  (it was not in 60 of 3 million random texts) and it also cleans the operating system line.
- **The collector**: a title that starts with `=`, `+`, `-` or `@` could run in a spreadsheet (a cell now starts with an apostrophe); a file saved by
  PowerShell 5.1 (UTF-16) and a standard output that cannot hold a letter stopped it; a saved error object of GitHub was taken for a report; an
  `--csv` or `--md` could overwrite the input file; `aarch64` was read as Arch Linux; zips that are bombs, encrypted or named like a folder; all fixed, a test each.
- **The card at every frame**: it read two files and rebuilt the report, the address and the check of the text at every frame (3 ms instead of 16 ms
  for a box with 6,000 words, measured in a debug build); it now works things out when what they come from changes.
- After *Choose a file...* the zip held the chosen model with the result of the other model (the result now belongs to the open model), and *Save bundle...*
  could be written over the model or the result (it is refused now); a text cut at its limit no longer ends in a space or splits an emoji.
- A line says when the text reached its limit, a hint names the characters the fonts cannot draw (it was shown by guesswork), the title is in *Copy report*,
  and the text box scrolls inside itself with a solid scroll bar.
- Tests that did not prove the claims (17 mutants of 69 survived: the three constants, the five English promise texts, the hint about private data, a body that
  exactly fills the budget) have tests now.

**Not yet / known limits.**

- **Never seen on a screen**: the card (an opaque pop-up over a dimmed 3D view), the first text field of the program, the keyboard and a Japanese IME, the
  scroll bars, the clipboard and the browser on any desktop. Not run on Windows or macOS: `reg`, `cmd /d /c ver`, `sw_vers`, `sysctl` and `build.rs`.
- **Nothing of GitHub was tried signed in**: the prefill with the templates, `blank_issues_enabled`, a real attachment, the labels; the repository is
  private, so the issue page is a 404 for everybody but the maintainer until it is public (the maintainer can try it signed in today).
- **The text field draws Japanese and Chinese beyond the embedded subsets as empty boxes** (the report, the address and the zip are right, and the card says
  so); a system font as a last resort is an idea ([roadmap](roadmap.md#ideas-collected-from-the-review-of-2026-11-13)).
- **A tarball unpacked at the root of another repository** reports that repository's commit in its version line.
- **The "choose a file" dialog has only the filters of the four formats** (a wildcard filter is not portable in `rfd`; the type selector has *Other*).
- `PRIVATE_EMAIL`, an address for models that must not be public, is empty until the maintainer gives one.
- The 61 translations are machine-made and were never read by native speakers.

## Repair of caps: triangles on a line that close a T-junction

Found with a real file of the maintainer, **model A** (225,706 triangles, closed, one shell, every triangle facing the
right way): it could not be exported. It has 563 triangles with no area: 552 repeat a corner (they were dropped already)
and **11 are caps**, three different corners on one line (the same x and z and three values of y) that close a
T-junction, a corner that lies in the middle of the side of the triangle across from it. Their sides are 1e-3 to 1.1 mm,
longer than what the step for needles merges (`1e-5` of the size of the model), so the repair left them and the export was
refused with "11 degenerate triangles with (almost) no area". The module said as much ("needle triangles with a long
side").

**Changed** (`mesh-dev`, merged with `e1dac20` and `5fa5636`):

- A new step, `cut_caps`, after the needles and the cracks: the triangle across the longest side of a cap is cut in two at
  the middle corner and the cap goes. **No corner moves and none is added**; the two other sides of the cap stay shared with
  the two halves as they were with the cap, so the mesh is as closed and as oriented as it was. A strip of caps side by side
  is cut from its end, one in each round (at most 64); a cap whose longest side has no other triangle, more than one, or one
  with no area itself is left for the checks to report. Cutting and the removal of repeated triangles alternate (at most
  three times, each can expose the other), and a cap that waits for a triangle that a hole lacks is cut after the holes are
  closed. Caps are counted among "triangles with no area removed": no new notice, no new text.
- The repair is still idempotent (the test of idempotence now damages with caps too, and it had found a repair that left a
  cap that a second run cut).

**Checked.** By the author: synthetic damage only (a cube whose bottom face is cut at the middle of an edge and closed by a cap,
a strip of caps, a cap with the triangle across missing, shared or degenerate, a cap beside a hole), 181,000 rounds of random
blocks and of idempotence, 2,000,000 mutations, 459 damaged files, 751 tests. Run again for this page, on the build of
`sw-dev` (6330180): a cube of side 10 with one T-junction and its cap (14 triangles) and with two (16): `info` says "1 degenerate
triangles (zero area)" and, after the repair, that the export is possible; `convert` says "repair: 1 triangles with no area removed"
and writes 6 faces (14 with `--triangles`, a valid solid in OpenCASCADE, volume 1000 and area 600 exactly, the same box);
`--no-repair` refuses it; the same cube with the cap missing (a hole of three corners on a line) is **not** repaired: "3 boundary
edges", "nothing that can be done automatically". **model A, converted again on this build** (release, this server): `info` says
563 triangles with no area removed and the export possible; `convert` in every mode, default 2.3 s, 192,669 faces (22,624
planar, 2 cylindrical, 13 free-form and **about 170,000 single triangles**: the hull is a free surface), 302,615 edges, a STEP
file of 150.4 MB (157.7 million bytes), deviation 1.8e-4 mm at most; `--shapes` 2.3 s, `--planar` 1.8 s (193,761 faces) and
`--triangles` 1.8 s (225,154 faces, 165.5 MB); the same files as the author's, byte for byte after the header. **Read with OpenCASCADE** (the default file; 142 s to read and 35 s to
check): one solid, valid, box 60.0011 x 31.0041 x 48.0001 against the STL's 60.0010 x 31.004 x 48, volume 15,565.8 against the
STL's 15,550.5 (1e-3: the curved faces are rounder than their facets). The author reports the files without curved faces (`--planar`,
`--triangles`) as valid too, with the volume of the STL to 7e-8 (not repeated here).

**Not yet / limits.**

- **Fusion will open the model A file slowly**, as it has about 192,000 faces. It is a known limit, not a fault of the repair:
  free-form surfaces stay triangles (see [the roadmap](roadmap.md#not-recognised-yet-and-what-can-go-wrong)). Not opened in Fusion.
- A hole made of three corners on a line (a cap that is missing) is not repaired: still left to the checks.
- `scripts/verify_step.py` does not finish on a file of 190,000 faces (its loops are Python): a limit of the script; the model A
  file was read and checked with OpenCASCADE directly. **Corrected on 2026-11-16: it does finish now** (the one loop that grew
  with the square of the number of faces is exact up to about 31,000 distinct directions and says "skipped" above): the model A
  takes 204 s and 3.4 GB, see [the entry of 2026-11-16](#2026-11-16---solids-with-voids-3mf-from-slicers-the-position-of-text-files-walls-and-chords-on-real-models-a-lighter-writer-and-the-tools).

## Review of 2026-11-13 - what a second team checked and changed

A second team checked the work of the day: every function, its integration on Windows, Linux and macOS, and what
the documents claim. Five reviewers each had an area; their fixes are below, by area, with the branch and the merge that
brought them into `sw-dev` (the commit messages hold the detail). What was run, and what was not, is said in each
entry and in the documents they changed.

### The window and the Linux scripts (`linux-dev`, merged as `28693ec` and `57a97f4`)

Round 1:

- **File > Open Recent was still enabled while a queue ran.** Choosing a model there dropped the queue and its cancel
  flag, but the batch thread went on writing the rest of the files, which nothing showed and nothing could cancel; the
  recent models are now greyed while a queue runs and open through `accept_many`, which leaves a running queue alone.
- **A model given by a relative path** (`solidify-gui part.stl`) was remembered as `part.stl` and, from another folder,
  found nothing or another file; it is now stored by its whole path.
- **The result card ran over the file card** when a repair added several notes and the path was long (15 of the 17
  languages at 860 x 560); the notes now scroll inside a card that is taller than the panel can spare.
- **Show in folder on Windows** gives Explorer backslashes (it selects nothing for a path with forward slashes); not
  tried on a Windows PC.
- `package-linux.sh --check-only` accepted a missing file ("needs glibc 0 at most", exit 0) and took an option written
  after the files for files; a file that is missing or is not an ELF file is now refused. `install-linux-user.sh` wrote a
  broken `Exec=` line for a folder name with an ampersand or a bar; it is right now, and a name with a double quote, a
  backtick, a dollar sign or a backslash is refused. `scripts/test_linux_scripts.sh` has 16 checks on dummy files.

Round 2:

- **A window that could not be opened was silent on Windows** (no console, no message box, no second try). It now
  starts once more without multisampling (`SOLIDIFY_GL=1`, a new process) and, if that fails or the cause is not OpenGL,
  says why in an English message box. `eframe` 0.35 panics, and does not return an error, when `glutin` lists no OpenGL
  configuration (WGL and EGL; GLX and CGL return an error): the panic is now caught on Linux and Windows and treated as
  an OpenGL failure (Linux restarts; any other panic ends the program as before). macOS is not wired. **Never run on
  Windows**; the panic of a real driver was not seen.
- **Closing the window during a conversion or a queue** ended the process in the middle of a write and left its
  temporary file (visible on Windows). It now tells a queue to start no new file, waits at most 3 seconds, and removes the
  temporary files of the writes that did not end (`solidify_core::remove_unfinished_temporary_files`). **This corrects the
  sentence of an earlier commit of the documents ("closing the window is not guarded").**
- Import, Open Recent, the drop card, Cmd+O and a dropped file are greyed or ignored while a conversion (not only a
  queue) is writing: they replaced the model and lost the answer of the conversion.
- PC mode on Linux: the GTK theme decides when the portal and `color-scheme` have no preference (a name with "dark" in
  it is dark); MATE, Cinnamon and XFCE are not covered.
- A driver's message about a shader is cut to 300 characters in the legend and in the preview.
- `scripts/check_shaders.py`: both OpenGL programs compile, link and draw on Mesa with no display (52 checks); it
  skips without `libEGL.so.1`.

Checked again for these entries, by someone who did not write them: the diffs read, the window's tests (168 now, all
passing), `scripts/test_linux_scripts.sh` and `scripts/check_shaders.py` run (16 of 16 and 52 of 52), `--check-only` run
on the old and the new script (the old accepts a missing file with exit 0, the new refuses it) and the old installer run
with an ampersand in the folder name (a broken `Exec=` line, rejected by `desktop-file-validate`). Not run: anything
on Windows or on a screen.

### The conversion (`m5-dev`, merged as `e3530be`)

- `BSpline::closest` never searched the side before the seam of a closed curve, so a point on the curve came back up
  to half a sample away; this changed the B-splines of the oval, squircle, tab and dee (same faces, other control
  points).
- The deviation of a circle is measured along the arc it is, not all round it: for a torus whose minor radius is
  larger than its major one the far half of the circle made `Brep::deviation` 4 to 6 mm and the file declare 16 mm of
  uncertainty for a plate of 60 mm, and a random part came out as an invalid solid in OpenCASCADE.
- Three stale texts: the order of the search in `shapes.rs`, the oval in `scripts/make_parts.py` and the
  `FILE_DESCRIPTION` of every STEP file ("planar faces" only).
- Found and **not fixed** (see [Not recognised yet](roadmap.md#not-recognised-yet-and-what-can-go-wrong)): the mitre of
  two equal fillets, parts far from the origin, no check of the finished solid, the spindle torus, overlapping holes; and
  that the *Deviation* line is the move of a corner node and not the distance to the result (see [Usage](usage.md#command-line)).
- "84 of 88 identical" in the entry of M5 step 3 was wrong: 72 are.

### Readers, repair and digits (`port-dev` and `mesh-dev`, merged as `b3e5596` and `38b8258`)

- STL: an ASCII file with a bare CR line end is read; a text file saved as UTF-16 is refused by name; an ASCII file
  with a very long first line is no longer taken for binary; a binary file whose header count is 0 or smaller than
  the data is read by its size, with a notice (one new text, in the 17 languages, machine-made).
- 3MF: the namespaces of the model are read in linear time (40,000 `xmlns:` took 19 s), and a package whose XML is
  endless tiny events is stopped after 250 million of them.
- Repair: a stray triangle is taken out instead of being closed with its own twin (a flat shell that made the whole
  model refused), and the repair is idempotent; the pieces inside a turned piece face the way their depth asks, so a
  hollow part with every normal reversed is refused for its cavity and no longer exported as two overlapping solids with
  the volume of both (9000 for 7000). *(Changed on 2026-11-16: cavities are supported, and such a part is now turned and
  written as the hollow part.)*
- Digits of text files: the second look is kept only when what it builds is at most 80% of the faces and no vertex lies
  farther than its tolerance (it made curved meshes worse: a 360-sided prism with three digits was 402 faces and
  0.14 mm of deviation instead of 270 and 2e-6), at about 29% more time on a text file with few digits.
- Found and not fixed: assemblies in one STL (bodies that touch) are refused as non-manifold; a gap above the weld
  tolerance gives two solids; open islands of more than one triangle refuse the model; 3MF attributes are not unescaped;
  OBJ and PLY are read as `f32`; three nesting patterns still export overlapping solids (*two since 2026-11-16, with the
  cavities*); no real file from a slicer, a
  CAD program or a scanner was tried.

### The command line, the batch and the reports (`batch-dev` and `inspect-dev`, merged as `ea202f5` and `bdece35`)

- The command line no longer panics on a closed pipe (`solidify ... | head`), reports a write error of the standard
  output (`> /dev/full` was exit 0), shows the help after `convert` and `info`, names the file in an error of reading,
  writes the summary through a temporary file, refuses an `--out-dir` or `--report-dir` that is a file and a `--report` in a
  missing folder before the work, and starts the table of `--quiet` with the table.
- Every temporary file of a write has a name of its own (`.<start of the name>.<process>-<number>.solidify-tmp`): two
  instances writing one output used to fail (12 of 12), and names of 238 to 250 bytes failed with "os error 36". A name
  that no file system takes fails before the work with a sentence that says its length. The first write of a process into
  a folder removes such files that are more than 24 hours old.
- A batch says per model when `--unit` was not used because the file declares another unit.
- The 99th percentile of the deviation of a report never exceeds the maximum (it could, by 1e-8).
- The `--help` text says what the converter recognises today.
- Found and not fixed: `--unit=mm` and `--` are not accepted, no-clobber is check-then-rename, the memory estimate
  follows the size of the file, control characters in names print raw, the deviation is measured to unbounded surfaces.

### macOS packaging (`macos-dev`, merged as `d0f53f2`)

- `package-macos.sh`: the default universal build stopped at its own check of the libraries with "links to
  .../work/solidify: only the system's libraries are allowed". `otool -L` prints a header line for each architecture of
  a universal program ("file (architecture arm64):"); the check skipped only the first and took the second for a
  library. It now reads the lines that start with a tab. Found by running the script from its first line to its last
  with stand-ins for `lipo`, `otool`, `codesign`, `ditto` and `shasum` (the real tools were not run: there is no Mac).
- `make_macos_bundle.py --check` (and `package-macos.sh --check-bundle`) called a bundle whose
  `CFBundleDocumentTypes` is an empty list well formed.
- `package-macos.sh --help` read its comment with a brace right after `p`, which BSD sed (macOS) is not expected to
  accept (read from its grammar, not run); no braces now, the output is the same.
- `package-macos.sh` made the folder of the package first and left it when a run stopped half way (a library that is
  not the system's, a missing tool, a failed signature), and the next try said "exists already: remove it first". It
  now removes the folder it made when it exits without having finished, and never one that was there before.
- `scripts/test_package_macos.py` (6 tests) and `scripts/test_make_macos_bundle.py` (5): run on any system with bash and
  Python; the first one fails without the first and the last fix above.

### The documents

The entry for M5 step 3, and the oval is 4 faces, not 14, everywhere; the macOS study says what `winit` 0.30.13 does with
the Apple events and why a cold start from Finder rests on the first install of the handler only, has a table of what
was verified on a Mac function by function, and puts the hand tests in the order that a failure makes useless; the
status has a check for M5 step 3 and says that no wall that goes all round has been opened in Fusion. After the second
round: what is not recognised yet, in plain words ([roadmap](roadmap.md#not-recognised-yet-and-what-can-go-wrong)); what the
*Deviation* line measures; the readers, the repair and the table of the digits; the command line, the batch and the face
report; the start-up failures and closing the window; the test counts (744 at `57a97f4`); and the hand tests that the
maintainer can run on the Windows PC. After the third round: the Help menu, the model colour and the repair of caps (the three sections above), the test counts
(895 passed and 8 ignored at `6330180`; 115 script tests; `check_shaders.py` 80 checks), the hand tests of the Help card and of the model
colour on the Windows PC, and the ideas of the review, by area, in the [roadmap](roadmap.md#ideas-collected-from-the-review-of-2026-11-13).

## M5, step 3 - the recognition on real meshes

The parts of `scripts/make_parts.py` meshed the way a real exporter meshes them (finer, or coarser, or written with
few digits) came out as tens of thousands of flat triangles or as pieces: a box with rounded edges at an angular
deflection of 0.05 was 32,377 faces, a coarse `combo` 69 instead of 29, the oval plate 14 instead of 4. Six
commits of `m5-dev`, merged as `7fcadf8`. Explanation: [Slivers, short corners and the order of the
search](how-it-works.md#slivers-short-corners-and-the-order-of-the-search).

**Changed** (all in `solidify-core`)

- **The slivers of a sphere** (`cylinder.rs`, `shapes.rs`). A finely meshed sphere puts a row of nodes a few
  hundredths of a millimetre from the circle where it meets a fillet. A sliver between that row and the circle is
  flat to within the tolerance of the long facet beside it, and the region of that facet took it in now and then
  (one facet in sixty at 0.05). The facet was then no quad, the strip of the cylinder broke there, and because a
  cylinder is kept only with the sphere that ends it, and the sphere only with the cylinders round it, the whole
  box came out flat. A group that is a cylinder but for such facets now says which triangles to take out of which
  regions (`Trim`); `shapes::find` frees them in a copy of the regions, searches **once** more and keeps the copy
  only if the surfaces then cover more triangles. A model with no such facets is not touched. (The message of
  `c4a1ea6` says "up to four times"; `ed849d1` made it one.)
- **The bands of a corner with six facets** (`bands.rs`). The cone of a chamfer or the torus of a rounded edge that
  runs round the corner of a plate is a band of as many facets as the corner has, and at a quick export (a linear
  deflection of 0.2 mm on a radius of 6 mm) that is six. A march that starts from a circle that is known already
  takes six (`MIN_BAND_UNITS`); eight stays where `crossing.rs` looks for the wall of a hole across a cylinder.
- **Free-form walls before cylinders** (`extrusion.rs`, `cylinder.rs`, `shapes.rs`). An ellipse has places, where
  its curvature is stationary, that a cylinder fits to the noise of the numbers once the mesh is fine; they were found
  first and the wall was left in pieces. `shapes::search` now marches the walls that start from the outline of a flat
  face first (circles are left to the cylinders at once, as before) and the cylinder search skips what they took.
  To take walls meshed the way OpenCASCADE meshes a B-spline outline at 0.05 (nodes at 290 heights, triangles that
  lean up to eleven degrees and run across thirty degrees of the curve) four limits moved: the normal of a triangle
  may lean from being at right angles to the axis by a sine of 0.4, 23 degrees (`LEAN`, was 0.17), a chord of a facet may sag 6.5% of its length and one of a triangle on its own 15%,
  the curve is made through corners no closer than a tenth of the spacing of the nodes of the edge (`gap`) and an
  edge more than four times longer than those beside it is a straight wall (`LONG_EDGE`, was six).
- `testutil.rs` and `step/writer.rs`: `pin_with_staggered_dome`, `ragged_plate`, a slab with six-facet corners, and
  tests for what a trim must leave alone; each fails without the rule it is for.

**Checked.** By the reviewers, with the build of `sw-dev` at `7fcadf8` against the build before it (faces before and
after): `rounded_box` at 0.05 32,377 to 26 (6 planes, 12 cylinders, 8 spheres), `domed` at 0.05 31,807 to 29, the
rounded box with six digits 9,062 to 26, the coarse `combo` 69 to 29, the oval 14 to 4 (2 planes, 2 free-form walls:
the faces of the original part), the oval turned 59 to 4, the oval with six digits 17 to 4; the oval at a medium
tessellation was 4 and still is. OpenCASCADE reads the oval as a valid solid with the box, the surfaces (2 planes,
2 surfaces of extrusion) and a volume and area that differ from the mesh's by 1.8e-4 and 1.3e-4, as in the earlier
checks of the oval (the chords of the mesh cut the curve). `cargo test --workspace` at `7fcadf8`: 687 passed, 3 ignored. Reported when it was merged
and not repeated: 44 parts in both modes in OpenCASCADE, all valid; the volume against the true solid of the fine tessellations (oval -1.5e-6, squircle
-4.0e-6, tab +3.3e-6, dee -6.8e-6); a corpus of 9 parts in 7 variants (5 better, 58 unchanged); the cost, 1 to 4%
of instructions (+4.1% on a sphere of 2 million triangles); 17 mutation checks, 14 of which fail a test as wanted.

**Corrected by the review.** The worker reported that 84 of the 88 conversions (44 parts in two modes) were
identical to the build before; **72 were, and 16 differ**: the oval, the squircle, the tab and the dee, plain and
turned, in both modes (the oval has 4 faces instead of 14 and 59; the other three have the same faces and other control
points of their B-splines). The review ran the 22 plain parts in the aligned mode against the build before: 18 are
byte for byte the same after `DATA;` and those four differ (tried). The B-splines of these four also changed with
the fix of the nearest-point search of a closed curve (`55ba0a4`: a point on the curve just before the seam came back up
to half a sample away), made by the review. Their volumes against the true solid are within 1e-6 (reported).

**Not yet**

- **Not opened in Fusion**, and none of the maintainer's own files tried. The oval that was opened there before had 14
  faces.
- A file rounded to five significant digits (`%.4e`) still comes out in many faces (reported: bracket 48, `slanted`
  142, `tee` 628, `combo` 6,553, `domed` 6,942, `rounded_box` 6,980), and a mesh with Gaussian noise (27 of the 63
  variants of the corpus) still fails, by design.
- A sliver is trimmed only when it is the occasional one: if every facet of a cylinder has one (a regular mesh) nothing
  is trimmed. Two facets of two triangles in the wall of the turned oval written as text, 4e-4 to 8e-4 off the curve,
  stay flat (reported: the oval turned and written as text is 6 faces, not 4).
- Three of the 17 mutation checks pass without a test failing: "the facet that is left is at least two triangles" and
  "the facet that is left is one piece" (both defensive), and the `gap` of the corners of the curve, which only a
  real mesh shows (the oval at an angular deflection of 0.05 is 3,984 faces without it).

## M5, step 2 - free-form walls found from the outline of a flat face

A wall that is a B-spline surface is meshed by some exporters (OpenCASCADE does) with nodes at different heights
on neighbouring facets: its triangles lean by up to a degree and no two are coplanar, so the chains of facets of M5.1
cannot see it (the `squircle` test part had been removed for it). Explanation: [Walls found from the outline of a
flat face](how-it-works.md#walls-found-from-the-outline-of-a-flat-face).

**Added**

- `extrusion.rs`: `runs_of` (the stretches of a flat face's outline that bend smoothly) and `march` (over the facets
  and flat regions whose corners, seen along the axis, are on the curve through the run's corners; a spline through all
  the corners of each connected piece; every corner within 1.5 tolerances or left out and looked at again; two
  heights; the side of the material from the facets). `Edges::Outline` in `cylinder.rs`, `bands::boundary_loops`
  shared, and `shapes::find` runs these walls before the strips of facets and no longer gives up with fewer than three
  flat regions.
- `brep.rs`: the edge where such a wall meets a flat face is the **profile of the wall** (its control points taken
  onto the plane of the face by an affine map), so its deviation from the wall is nil; `profile_segment`, the ends of
  every open spline made the vertices as placed (`BSpline::set_ends`), and a flat face bounded by two edges is valid
  when one is a spline (the flat end of a D). `BSpline::thinned` is shared with the saddle curves.
- `spline.rs`: the search for the nearest point of a B-spline keeps its samples and uses arrays for the basis
  functions, several times faster (a squircle of 1,400 triangles: 3.6 s to 0.17 s).
- `curved.rs`, `inspect.rs`: `Extrusion::material_outside`, so that the face report and the faces list no longer call
  the outline of a plate and the hole in it both holes (the file written to STEP does not change).
- `testutil.rs`: closed meshes with walls meshed with staggered nodes (`staggered_plate`, `staggered_d_plate`,
  `staggered_ring`, `staggered_tab`: an oval, a squircle that bends unevenly, also turned, a D, a squircle with a hole,
  a tab) with the volume of the file against the exact one and the deviation of the edges. `scripts/make_parts.py` has
  `squircle`, `tab` and `dee`; `scripts/make_batch.py` converts them in a batch, and `verify_step.py` takes the volume
  of a shape with surfaces of extrusion over a B-spline from a tessellation within 1e-5 of its size (OpenCASCADE's own
  integral is off by up to 1e-2 for those faces).

**Checked** (OpenCASCADE): 44 parts in both modes, all valid. The `squircle` plate (5,726 triangles) is 4 faces, 2
planar and 2 free-form, and the `oval` plate with an oval hole is 14 faces (made with the current build).

**Not yet**

- Not opened in Fusion; none of the maintainer's own files tried.
- The march starts from a flat face: a wall that ends against none is not found.

## Batch conversion

Several models, a folder or a pattern in one command, and a queue in the window. Design:
[batch-design.md](batch-design.md); how to use it: [Converting several models](usage.md#converting-several-models).

**Added**

- `batch.rs` in the core (std only): `collect` (files, folders, patterns with `*`, `?`, `[abc]`, `[!abc]` and `**`,
  formats, recursion, hidden names skipped, each file once), `output_paths` (`part-stl.step` and `part-3mf.step` when
  two inputs would give one name, then `-2`, compared without regard to case), `convert_file` and `convert_job` (load,
  repair, the unit that the file declares else the chosen one else millimetres, export, time; a failure never gets
  out), `run` (a few threads, a memory budget, cancelling between files), `totals`, `to_json` and `to_csv`.
  `ExportReport::loose_faces`; errors and results are `Clone`.
- `solidify convert a.stl b.3mf dir/ "scans/*.ply"` and `solidify dir/`: `-r`, `--only`, `--out-dir`, `-j`, `--summary`,
  `-q`; a line per model as it ends, the table (file, result, faces, loose faces, deviation, time, reason), the notices
  and the totals; exit 0 when every model was converted, 1 when not, 2 for a wrong command line (`-o` and `--report`
  are for a single file). One file with no batch option is the single conversion it always was.
- `--report-dir DIR` and `--report-csv`: a face report per converted model, named after its result
  (`part-stl.report.json`), made from the same analysis as the STEP file; a result or a report that exists makes the
  model `exists` and nothing of it is written.
- The window: dropping several files or a folder (or choosing several in File > Import, or being opened with several
  by the file manager) opens a queue (`queue.rs`, `queue_view.rs`) with the choice of where the results go, the unit of
  the files that declare none, the tick for replacing, a progress bar, Convert all, Cancel and a summary with Show in
  folder; `dialogs.rs` takes several files and a folder; `main.rs` takes every argument; the Linux desktop entry and
  `install.sh` pass `%F`. 24 new texts in the 17 languages and the four font subsets rebuilt.
- `scripts/make_batch.py`: a mixed folder in the four formats, judged by OpenCASCADE (see Checked).

**Checked**: `batch/tests.rs` (37 tests, then 6 for the reports), the end-to-end tests of the executable, and
`make_batch.py` on the 20 models in four formats it had when the batch was merged (17 converted, one refused, one
failed, one result that existed left alone; the converted ones valid in OpenCASCADE and in the right unit, text files with 6 digits or 4
decimals giving the faces of their binary twin, four models of one name in four results, each result and each report
the same as converting that model alone, the same STEP files with and without `--report-dir`); clippy for the
workspace and the window on both Windows targets and both Apple targets.

**Not yet**: the queue on any screen (the hand test of twelve steps is in the design note); the real dialogs for
several files and a folder; several files from Explorer, Finder and a Linux file manager; patterns typed in `cmd.exe`
and PowerShell; names that differ only in case on a case-insensitive disk; the hidden attribute of Windows; the memory
budget on a small machine; the translations (machine-made).

## Inspection of the result

The result can be checked inside the tool. Design: [inspect-design.md](inspect-design.md); how to use it:
[Inspecting the result](usage.md#inspecting-the-result).

**Added**

- `inspect.rs` in the core: `analyse(model, FaceMode)` runs the recognition of the exporter and keeps the faces in the
  order of the STEP file with their numbers, the face of every triangle, the distance of every vertex from the result
  (largest, mean, 95th and 99th percentile) and, per face, the area, bounds, edge uses and deviation; the triangles
  that no face took are grouped into patches. **What is shown is what is written**: the analysis owns the `Brep` that
  `Analysis::export` writes, and the file is the one `export_with` writes (checked byte for byte after the header).
  `report_json` and `report_csv` write the face report by hand (format version 1, fixed keys and order, pinned by a
  test); `write_report` never writes over the model or the converted file.
- Command line: `--report FILE` on `convert` (one recognition for the file and the report) and on `info` (the report
  without converting, repairing first, taking the options that shape the faces only with it); the destination is checked
  before any work.
- The window: a selector at the top left of the 3D view (Model, Deviation, Shapes) with a legend; the deviation ramp
  from blue to red up to the 99th percentile (never less than 1e-5 of the size of the model), the kinds of face and, in
  strong red, the triangles no face took; a Faces section in the inspector (the unrecognised patches first, then the
  faces by kind, at most 200 rows a group) and the highlight of the selected face. A second shader and buffers of
  their own (`inspect_gl.rs`), so *Model* is untouched; the analysis is made once on a worker thread. 35 new texts in
  the 17 languages and the font subsets rebuilt.

**Checked**: 23 new tests of the analysis (counts and deviation equal the export for eleven parts in all four modes,
every triangle has an owner, the report parsed back by a strict reader, patches against an independent union-find) and
the end-to-end tests of the executable; measured on a sphere of 199,134 triangles (release): 1.4 s and 66 MB for the
analysis. The window's maps, legend and list fit in every language at both window sizes (laid out in memory).

**Not yet**: anything of the window on a screen, on any system: the OpenGL part is the riskiest (a second shader with
no GPU to try it on); the colours as a user would judge them. Nothing beyond 200,000 triangles was run.

## Text files with few digits, and any combination of damage

**Added**

- `precision.rs`: the readers of ASCII STL, OBJ and PLY count the digits the numbers were written with (six
  significant digits as `%g` gives, four decimals as `%.4f`) and the mesh carries the step they were rounded to
  (`Mesh::resolution`). `Solid::brep` recognises the surfaces with the tolerance of an `f32` and, when the numbers were
  rounded, again with one that follows the step (twice the step, never more than a thousandth of the size of the
  model); the second result is kept when it comes to at most 80% of the faces of the first, so a design drawn on a grid
  keeps the finer tolerance. Binary files and text files with seven digits or more are unchanged. Before this the
  bracket, combo, chamfered, shaft and tee written that way came out as hundreds or thousands of flat triangles instead
  of their 17, 29, 12, 10 and 6 faces; the faces of the window, the report and the file are the same function.
- **The repair closes any combination of damage.** A triangle that is there twice, once exact and once with its
  corners a hair off, left the second one hanging loose after the crack weld (the exact twin closed the edges of its
  neighbours, so the corners of the copy had no partner among the corners on the boundary). The weld now also looks up
  the other corners of the mesh near each corner on the boundary. Every combination of holes, turned triangles,
  repeated triangles and cracks closes on five parts (before, any combination with both repeated triangles and cracks
  stayed open).

**Checked** (OpenCASCADE): seven parts damaged in every way and written with few digits; `%g` and `%.4f` text files of
the bracket, combo and shaft (17, 29 and 10 faces, as in `convert --report`, `info --report` and the batch) and of the
squircle and the tab give the faces of their binary twin; a tilted cube with five digits in a test.

**Not yet**: no file from a real program; a file rounded more coarsely than the cap stays flat triangles (the deviation
reported is then the rounding of its numbers: 7.7e-4 mm against 2.4e-5 mm for the tilted bracket); scans with noise are
out of scope; not opened in Fusion.

## PLY input

`InputFormat::Ply` reads the Polygon File Format (what scanners, photogrammetry programs and mesh tools
such as MeshLab write) into the same mesh as the other readers, in the command line and in the window,
in 17 languages. It is the third of the formats the maintainer chose (3MF, OBJ, PLY).

**Added**

- **`ply.rs`** (no dependency): the header (`format` ascii, binary little-endian or big-endian; `comment`
  and `obj_info` skipped; `element` and `property` with the eight number types and their `int8` to
  `float64` names, scalar or list; lines ending in LF, CR LF or a bare CR); the `x`, `y` and `z` of the
  `vertex` element in any number type (a `double` is rounded to `f32`) and the `vertex_indices` (or
  `vertex_index`) list of the `face` element whatever the types of its count and numbers. Every other
  property, list and element (normals, colours, confidence, texture coordinates, edges, materials) is
  stepped over exactly from the header alone, in text and in binary. A `face` element before `vertex` is
  read and checked afterwards. Equal positions become one vertex.
- **`polygon.rs`**: the cutter of polygons into triangles moved out of `obj.rs`, so that OBJ and PLY share
  it (ears clipped in the plane of the Newell normal, every corner stays a corner, a convex quad is cut
  along its shorter diagonal, at most 1,000 corners). No change in behaviour for OBJ.
- **No objects, no unit.** A PLY has no objects and declares no unit: nothing is refused for being several
  (pieces that are not connected are shells, as in an STL) and `declared_unit` is `None`. **Refused by
  name:** a point cloud (vertices and no faces) and the `tristrips` element of some old files, because
  ignoring it would leave out the geometry.
- Mistakes say where they are: a line in a text file, a byte offset in a binary one. A count in the header
  is never trusted to size anything: a header that declares 4 billion vertices for a file of a hundred
  bytes fails at once, without allocating.
- `.ply` is an input of the window's drop rules and a document type of the macOS bundle (role Viewer, rank
  Alternate) and of the Linux desktop entry (`application/x-ply`, and the types that older
  shared-mime-info versions give STL and OBJ files); `scripts/make_ply.py` writes an STL as a PLY in many
  variants.
- 17 tests in core (every encoding with every coordinate type, every count and index type and every kind
  of extra property; other elements before, between and after; faces before vertices; the three header line
  endings; a concave prism; welding; two cubes as two shells; sixteen header mistakes and nine data
  mistakes with their place; strips; a `double` that comes out as the designed 25.4 in the STEP file;
  damaged models repaired in text and in binary; truncated and corrupted files), the command line end to
  end, and the window's reading thread on a PLY in text and in binary (a point cloud is refused in every
  language, naming PLY).

**Checked** (OpenCASCADE, `scripts/make_ply.py`): the parts of `make_parts.py` (bracket, combo, domed,
rounded_box, chamfered, oval, gear) in combinations of the options are valid, with the faces, solids,
bounding box, volume and area of the STL; the parts with crossing holes (`tee`, `blind`, `slanted`,
`drilled`, `shaft`) give the same faces, edges and vertices from the STL and from three kinds of PLY; of 54
damaged copies of `tee`, `bracket` and `combo` (four encodings) 51 repair to the original solid, and the 3
that do not are a bracket with all four kinds of damage at once, which the damaged STL refuses in the same
way (4 boundary edges left). A 199,080-triangle PLY reads in 0.15 to 0.26 s (text, binary, big-endian or with
400,000 split vertices), in 31 MB.

**Not yet**

- **No PLY from a scanner or a mesh program has been opened**, only files written by the project's script,
  and none was opened in Fusion.

## Window: the macOS port

The window gets what a Mac needs that Windows and Linux do not. It was written on a Linux server: it
compiles and lints for `aarch64-apple-darwin` and `x86_64-apple-darwin` (clippy with `-D warnings`, no
linker), its portable parts are tested on Linux, and **it has never run on a Mac**.
[`macos-port-study.md`](macos-port-study.md) has the reasoning, the risks, the checklist of hand tests and
what was not verified.

**Added**

- **`macos.rs`.** Documents: Finder, "Open With", the Dock and `open -a` hand a file over as an Apple event,
  which `winit` 0.30 ignores; a small Objective-C class (`objc2`, `define_class!`) that `NSAppleEventManager`
  calls reads the file list into an inbox, which the window takes at every frame like dropped files
  (`SOLIDIFY_NO_OPEN_EVENTS=1` keeps it out; the least certain part of the port, never run). The Dock icon of
  the bundle is kept (eframe would replace it with a 64-pixel one: inside an `.app` the window gets no icon).
  Cmd+O (Import), Cmd+W and Cmd+M (`App::mac_shortcuts`).
- **"Reveal in Finder"**: the File menu entry has the name macOS uses for the command, in each of the 17
  languages (`Msg::MenuRevealInFinder`, `reveal::menu_label`); the Chinese text needed a character the
  embedded subset lacked and the subset was rebuilt.
- **A restart without multisampling** when no pixel format with samples can be had (a virtual machine
  without 3D acceleration, perhaps): the program starts again with `SOLIDIFY_GL=1` (`retry::plan_mac`;
  `session.rs` is shared with Linux).
- **The bundle**: `assets/macos/Info.plist.in` (identifier `org.solidify.solidify`, macOS 11 as the minimum
  because `rfd` uses the UniformTypeIdentifiers framework, a document type for each input format, role
  Viewer, rank Alternate: Solidify is offered in "Open With" and does not take the files over),
  `assets/icons/solidify.icns` (`scripts/make_icns.py`, from the three drawings of the logo),
  `scripts/make_macos_bundle.py` (standard library only; `--check` reads a bundle back) and
  `scripts/package-macos.sh` (both architectures, `lipo`, an **ad hoc** signature, `ditto`: a zip, with
  `bin/solidify`, `LICENSE` and a `README.txt` for the user).
- **No Apple Developer account**, so no Developer ID and no notarisation: a downloaded copy is stopped once by
  Gatekeeper and the user allows it ("Open Anyway" in System Settings > Privacy & Security, or
  `xattr -dr com.apple.quarantine`). `--sign` and `--notarize` exist for someone with a certificate and are
  not planned for the project.
- Dependencies: `objc2`, `objc2-app-kit` and `objc2-foundation`, for macOS only; the same versions were in the
  tree already (`Cargo.lock` gains three lines and no package; the graphs are Windows 126 crates, Linux 172,
  macOS 151). Tests: the inbox, the bundle path, the icon file read back, `Info.plist.in`, that every input
  format is a document type with exactly its extensions, the Mac wording of the entry in every language.

**Not yet**

- Everything that needs a Mac: the Apple events, the Dock icon, the shortcuts, OpenGL, the dialogs,
  `scripts/package-macos.sh` run to the end (checked with `bash -n`, `--help` and its refusals; the bundle
  with a stand-in program), a release build, and every translation of the new texts (machine-made).

## 3MF and OBJ input

3MF and OBJ models are read, checked, repaired and converted like an STL, in the command line and in the
window, in 17 languages. STEP stays the only output.

**Added**

- **3MF** (`threemf/`, the first dependencies of the core: `miniz_oxide` 0.9 and `quick-xml` 0.41, both pure
  Rust). A small ZIP reader written for hostile input (central directory with ZIP64, bounds on every offset,
  no encryption, stored and deflated entries only, CRC-32 checked, an entry may not inflate beyond its
  directory entry nor beyond 4 GiB, read in 64 KiB pieces); the model part as a stream of XML events (DOCTYPE
  refused, nesting and event size limited, one budget for all counts); the model found through
  `_rels/.rels`, the `<build>` items and components followed with their transforms (applied in `f64`, the
  winding turned round for a mirror), and the production extension (`p:path`) that Bambu Studio and
  OrcaSlicer write. **Exactly one object per file**: several are refused with their number
  (`Error::SeveralObjects`), never merged; supports and surfaces are left out with a notice
  (`Warning::SkippedObjects`); a package that requires an extension that would change the solid (beam lattice,
  slices, booleans, displacement, volumetric data, secure content) and parts in different units are refused.
  Colours, materials and names are ignored.
- **OBJ** (`obj.rs`, no dependency). `v`, `f` and `o`; a corner is `v`, `v/vt`, `v//vn` or `v/vt/vn`, a
  negative index counts back, a statement may go on over lines with a backslash, quads and polygons are cut
  into triangles in their own plane. Several objects are refused with their number; `surf` is refused by
  name; a mistake is reported with its line; a compiled `.obj` is refused as binary data.
- **Units.** `LengthUnit` gains micrometres and feet (3MF has both); the STEP writer writes the foot like the
  inch, as a conversion-based unit. `LoadedModel::declared_unit` carries the unit a 3MF declares: without
  `--unit` the command line uses it and says so (the `Units:` line says whether it was declared by the file,
  chosen with `--unit` or declared by nothing; `--unit` against a declared unit prints a warning), and the
  window chooses it for the result and says where it came from. `Error::InvalidStl` became
  `Error::InvalidFile { format, detail }`, with `UnsupportedFeature`.
- **The window and the dialogs**: the input selector lists the format; `drop.rs::dialog_filter_list` is what a
  file dialog is given (the selected format first, each extension in both cases for Linux, without the dot
  for macOS); the Linux desktop entry names `model/3mf` and `model/obj`; the texts of the new errors and notes
  are in 17 languages (machine-made) and the Chinese and Japanese subsets were rebuilt.
- **Damaged models are repaired too**: `repair()` carries `declared_unit` over and keeps the warnings of the
  reader first; `testutil::damaged_cubes` is read as 3MF and OBJ, repaired and converted to the six faces of
  a cube. 50 tests for 3MF, 34 for OBJ, and `tests/cli.rs` builds real 3MF packages.
- `scripts/make_3mf.py` and `scripts/make_obj.py` write an STL as a 3MF or an OBJ in many variants, an
  independent writer; `verify_step.py` takes `--unit um` and `--unit ft`.

**Checked** (OpenCASCADE): files made from the parts of `make_parts.py` in combinations of the options (inches,
microns scaled and moved, feet mirrored in the production layout, centimetres, metres with two shells, quads,
negative indices, normals) are valid, with the bounding box, volume and area of the reference; damaged copies of
`tee`, `bracket`, `shaft` and `combo` are repaired to the same faces as the STL gives; the parts with crossing
holes and cuts give identical faces, edges and vertices from the STL, the 3MF and the OBJ. A 199,080-triangle OBJ
reads in 0.15 s (the same STL in 0.11 s).

**Not yet**

- **No file from a slicer, a CAD program or a modeller has been tried**, only files written by the project's
  scripts, and none was opened in Fusion. Several objects in one file are refused, not merged.

## M5, step 1 - cylinders that end in a saddle curve or an ellipse

A hole drilled across a shaft, a branch on a pipe, a pin cut at an angle: the cylinder keeps its faces and the
curve where another surface cuts it is a closed B-spline edge, instead of thousands of flat triangles (`shaft`
had 553 triangle faces).

**Added**

- **`cylinder.rs`**: `boundary` takes `cuts` (an edge that is neither a chord of a ring nor allowed by the kind of
  group is kept as a cut instead of refusing the group); `analyse_cuts` sorts them into closed loops, each going
  once round the axis or not at all, with one flat face across that is neither perpendicular nor parallel to the
  axis, or a surface that is found as well; `Edges::Arc`.
- **`crossing.rs`**: the wall of the hole has no ring to start from; the triangles across the cuts are the wall, a
  cylinder is fitted to their corners and grown, and kept if it ends in two curves that go round it. `bands.rs`
  takes a unit into the march only if it lies on the cylinder (`wide_facets` replaces `small_facets`);
  `shapes.rs::merge_cylinders` merges cylinders that touch along any edge.
- **`brep.rs`**: `Boundary::Crossing`, `crossing_segment` (the corners taken onto both surfaces by Gauss-Newton,
  `project_onto`; `thin_spline` keeps as few as stay within a quarter of the tolerance, so 172 corners of a rim
  become 45 to 60 control points; the distance from the surfaces goes into the declared uncertainty), faces with
  more than two loops, and a seam moved away from a hole (`Attempt::Turn`, `free_azimuth`).
- `step/testkit.rs` integrates the volume of a cylinder whose loops are no circles; `testutil::pin_with_cross_hole`
  and `slanted_pin`; `scripts/make_parts.py` has `tee`, `blind`, `slanted` and `drilled`; `verify_step.py` lists the
  edges by kind and takes `--splines N`.

**Fixed**

- **`BSpline::interpolate` closed a chain with the wrong tangent.** It gave a chain that comes back to its start the
  same tangent at both ends (the difference of the two neighbours over their distance), right only where the steps
  either side of the start are equal; round a rim they are not, and the curve was off by up to `2e-4` mm, a hundred
  times the tolerance of the mesh. The tangent is now that of the parabola through the start and its two neighbours.

**Checked** (OpenCASCADE): `shaft` 749 faces before and 10 now, `tee` 1,103 to 6, `blind` 600 to 5, `slanted` 422
to 4, `drilled` 1,311 to 5, valid solids; the 14 parts and the oval were checked too.

**Not yet**

- **Not opened in Fusion, and none of the maintainer's own files tried.** Only a cylinder against another cylinder
  that is not parallel, and a cylinder against a tilted plane, only closed curves: a cone, a sphere or a torus across
  a cylinder, open curves and overlapping cuts stay flat.

## Repair of meshes that are not closed

Most STL files found in the wild are not closed solids. After reading, a model that cannot be exported is repaired
when that can be done without guessing the shape of the part, in the command line and in the window, and what was
done is said.

**Added**

- **`repair.rs`**: tolerance relative to the size of the model (the larger of `1e-5` of the diagonal of the box and
  `1e-6` of the largest coordinate); triangles that name a corner twice are dropped, triangles with a side no longer
  than the tolerance are collapsed, cracks (corners on the edge of a hole a hair apart) are welded, repeated
  triangles are kept once (two that cancel go), the orientation is made to agree piece by piece, holes of up to 256
  corners are closed by ear clipping between their own corners (no vertex added or moved, no existing edge used,
  no triangle without area), and closed pieces that face inwards and are not inside another one are turned (a
  cavity stays). A model that is already a valid solid is never touched, and one whose only fault is that it faces
  inwards is turned by the export itself. Five new `Warning` variants say what was done.
- **Command line:** `convert` repairs and prints `warning: repair: ...`; `--no-repair` refuses the model as before;
  `info` says what the repair would do. **Window:** the reading thread repairs the model and the notices are among
  its warnings, in 17 languages ("Repair: holes closed: 1. Triangles added: 2."); the refusal of a model with holes
  no longer promises that repair is coming, and the CJK subsets were rebuilt for the new words.
- The repair is deterministic: the hash tables of the standard library start from a random seed, so a test repairs
  a sphere damaged every way 31 times and requires the same mesh.

**Checked** (OpenCASCADE, five CAD-like parts of `make_parts.py` damaged six ways): holes, a flat hole, 7% of the
triangles turned, repeated triangles and all of them together come back with the same faces, volume, area and box as
the original part; a crack of one unit in the last place of every coordinate gives a valid solid with the same faces
and a volume within 1.4e-4. Tests with a cube and a sphere (missing triangles and faces, flipped, repeated and
cancelling triangles, a crack, a needle, loose pieces, a cavity).

**Not yet**

- **Not opened in Fusion, and none of the maintainer's own damaged files tried.** Not repaired: edges shared by more
  than two triangles, thin triangles with a long side (the caps are cut since the review: see
  [Caps](#repair-of-caps-triangles-on-a-line-that-close-a-t-junction)), holes of more than 256 corners, cavities.

## Window: the Linux port

The window is built on Linux (it was Windows-only: every other system got a stub). It was written on a server with no
display: it compiles, lints and passes its tests there (the window is laid out in memory), and **it has never run on a
Linux desktop**. [`linux-port-study.md`](linux-port-study.md) has the reasoning, the risks, the checklist of hand tests
and the table of what was not verified.

**Added**

- `eframe` and `rfd` on every system, `x11` and `wayland` features on Linux and the BSDs. The libraries of X11,
  Wayland, OpenGL and D-Bus are opened at run time, so building needs no development package and the test binary links
  only to glibc. `main.rs` builds the window everywhere.
- **`backend.rs`, `session.rs`**: `winit` 0.30 has no file drop on native Wayland, so a session that has both
  `WAYLAND_DISPLAY` and `DISPLAY` gets the window on X11 under Wayland (`SOLIDIFY_BACKEND=wayland` or `x11` overrides);
  the window id `solidify` and the Adwaita frame GNOME's Wayland needs. **`retry.rs`**: when the window cannot open, the
  program starts itself again with `exec` and gentler settings (no multisampling, `SOLIDIFY_GL=1`; native Wayland; Mesa's
  software renderer, `SOLIDIFY_GL=2`), five starts at most.
- **`dialogs.rs`**: the dialogs run on a thread of their own, so a desktop does not offer to kill the window, and a
  note says when there is no dialog at all (no portal and no `zenity`); Convert then saves next to the model.
  **`desktop_theme.rs`**: PC mode follows the desktop through `dbus-send`, `gdbus` or `gsettings`, asked every three
  seconds. **`reveal.rs`**: "Show in folder" selects the file through D-Bus (`FileManager1.ShowItems`), else opens
  the folder with `xdg-open`. The file dialogs list capitalised names.
- `assets/linux/solidify.desktop`, `scripts/package-linux.sh` (builds with `--locked`, refuses a binary that needs a
  glibc newer than 2.28 or links to anything but glibc, packs a tarball and its SHA-256 in `dist/linux`) and
  `scripts/install-linux-user.sh` (the tarball's `install.sh`); `.gitattributes` keeps `*.sh` and `*.desktop` with LF.
- Nine small crates come in with the Adwaita frame; `Cargo.lock` gains 31 entries (the X11 and Wayland crates and the
  `wgpu` stack that eframe's weak features make Cargo list, not compiled); the dependency graphs are Windows 126
  crates, Linux 172.

**Checked** (on the server): `clippy --all-targets -D warnings` for Linux, both Windows targets and
`aarch64-apple-darwin`; the window's tests on Linux without a display; `scripts/package-linux.sh --check-only` on a
debug test binary (glibc 2.28 accepted, refused with `--max-glibc 2.17`).

**Not yet**

- Everything that needs a display: the window, the dialogs with a real portal, OpenGL on a real or software driver,
  the restarts, XWayland, the Adwaita frame, "Show in folder" with a file manager, PC mode on a desktop; the tarball
  was never made (the script was not run to the end); a release build; the translations of the new notes
  (machine-made).

## README and status

The README is short again (a banner, the aim, the status, a quick start, how to build, the list of pages and the
licence) and the long material is in pages: [usage](usage.md), [how it works](how-it-works.md),
[what is supported and the roadmap](roadmap.md) and [building](building.md); nothing was reworded in the move.

**Added**

- **A banner and pictures in the look of the window**, as committed SVG files in a dark and a light version that the
  README picks with `<picture>`: the palette comes from `crates/solidify-gui/src/theme.rs`, the logo from
  `doc/logo`, and the words and digits are outlines of the window's Open Sans (`scripts/make_wordmark.py`).
- **A Status section with percentages** (Input, Output, OS), from `doc/status.json`: the percentage of an item is the
  `percent` of its level in `scales` (0 to 100 in steps of 20), computed by `scripts/make_status.py`, never typed.
  The verification checks and the criteria of the levels are on the generated page [`status.md`](status.md). The STEP
  output lists the surface kinds it carries, each with a level of its own. `make_status.py --check` fails when the
  README block, the page or a picture is out of date; `scripts/test_make_status.py` has 67 tests.
- The documentation of everything merged on 2026-11-13: the repair, the saddle curves, 3MF, OBJ and PLY, the Linux
  and macOS windows, with what was and was not verified.

## M3.4, second round - bores meshed in strips of different kinds

From a second part of the same series as the clip, a taller one (16 mm): its bore of 2 mm
radius came out as 408 loose triangles, 525 faces in all, while the bore of the clip was found.
The wall of this bore has rows of nodes between its ends: a strip of zigzag triangles at each
end, a strip of flat facets between them, and 0.2 mm chamfers that zigzag too. The checks of
the clip had counted planar faces, and a triangle is a planar face: the clip itself was right,
but nothing in them could have told a loose triangle from a face.

**Added**

- **A second march with straight profiles** (`bands.rs`). The march from the arc of a chamfer
  took the chamfer and the first strip of the wall as the three points of a "circle" (any three
  points that are not on a line make one) and ended with too few points to be a torus or a
  sphere: the cone was lost, and the bore with it. A march that ends that way is made again with
  straight profiles only, which takes the chamfer alone (the cone); the units of the first pass
  are free again for the march from the far ring of the cone, which takes the wall.
- **`Edges::Strip`** (`cylinder.rs`, `bands.rs`): a cylinder found by the march may end against a
  flat face parallel to its axis along any edge, not only one along the profile. The slot that
  opens a bore meets a wall of zigzag triangles along an edge that runs a little slantwise (the
  rows of nodes are not at the same angles on its two sides).
- **A chain on a circle is no free-form wall** (`extrusion.rs`, `on_a_circle`). The strip of flat
  facets in the middle of the wall had been taken for a free-form wall, a B-spline: it was taken
  away from the march and the bore became three faces of two kinds.
- **Cylinders on one surface that meet along a ring are one face** (`shapes.rs`,
  `merge_cylinders`): same axis, radius and side, and one has the other across a ring. A strip of
  facets found by the cylinder search and the strips of zigzag triangles found by the march are
  one bore. Two bores on one axis that a groove separates stay two.
- `testutil::chamfered_zigzag_holed_prism` (a plate with a chamfered round hole whose wall is 1
  to 4 strips) and tests in `bands.rs`, `brep.rs` and `extrusion.rs`.

**Checked** (OpenCASCADE): the part goes from 525 faces to 68 (47 planar, 7 cylindrical, 14
conical), no triangle left, a valid solid whose volume is 3.4e-4 from the mesh's and whose area
is 2.1e-4; the clip (60 faces), the other part of the series (76 faces) and the 14 parts, plain
and turned, and the oval (60 conversions, all valid) are as they were. 309 tests. The sphere
of 1.96 million triangles takes 38 s: about 10 s more than at M4, and so does the conversion
without shapes (`--planar`, 14 s then, 22 s now), so it is the reading, checking and writing
of a 1 GB file on this PC and not the search.

**Not yet**

- `Edges::Strip` is exercised only by the real part (a test part would need a slot with
  slantwise edges).
- Not opened in Autodesk Fusion.

## M5.2 - miters as intersection curves

**Added**

- **The curve where a plane cuts a cone.** Where a cone ends against a flat face along a straight
  edge of the mesh (M3.4), the true edge is a conic and the mesh has a chord of it. `brep.rs`
  (`intersection_curve`) finds seven points of that conic between the two corners of the edge:
  each starts on the chord and is moved the least that puts it on both surfaces (Gauss-Newton on
  the two distances). A cubic B-spline passes through the corners and those points and is the edge
  (`B_SPLINE_CURVE_WITH_KNOTS`). It is done only where the middle of the chord is farther from
  the surfaces than the tolerance; where the two surfaces are tangent, or the points do not
  converge, or one moves by more than a quarter of the chord, the edge stays a line and counts in
  the deviation as before.
- `step/testkit.rs` accepts a B-spline edge that lies on a surface of revolution (each of its
  points is checked against the surface).

**Fixed**

- `BSpline::interpolate` refused every curve whose whole length is under one unit (it compared a
  raw chord length with a normalised one): found with the miters of a 0.2 mm chamfer. A test builds
  curves of 4 to 12 points a tenth of a unit long.

**Checked** (OpenCASCADE): the clip has 28 B-spline edges and declares an uncertainty of 6.8e-5 mm
instead of 4.3e-3 mm (the largest distance from a vertex of the STL to the result is 2.7e-5 mm); it
is still a valid solid, 60 faces, volume 1.2e-4 and area 1.3e-4 from the mesh's. The 14 parts,
plain and turned, and the oval, aligned or not (60 conversions) are valid solids with the faces
they had. 306 tests.

**Not yet**

- The file with B-spline miters has not been opened in Autodesk Fusion.
- Only the edges of a cone and a plane. The curve of two cylinders that cross (a hole across a
  shaft) is still flat: it needs the search to accept irregular ends and the faces to carry the
  loops it makes.

## M3.4 - chamfers that meet at a miter and bores of zigzag triangles

From the study of a real part, a clip of 2,092 triangles (a body with 0.2 mm chamfers all round
and two C-shaped bores) that came out as 1,130 faces with 46% of its triangles loose.

**Added**

- **A cone may end against a flat face along any straight edge** (`Edges::Cone` in `cylinder.rs`,
  used by `bands.rs`). A chamfer along an arc meets the chamfer of the straight wall that turns
  away from it along a *miter*: the line where a plane cuts a cone, which is not along the profile
  of the cone. The search refused such an edge, so every cone of that kind was dropped, and with
  it the cylinder whose ring it was the neighbour of. `brep.rs` (`classify`) writes a cone against
  a plane that is not perpendicular to its axis as a chain of straight edges, the chords the mesh
  has for the conic (`cone_lines`), measured and counted in the deviation.
- **The arcs of flat faces are seeds** (`bands.rs::circular_runs`): at least 8 consecutive corners
  of the closed outline of a flat face within 3 tolerances of one circle, turning the same way by
  at most 30 degrees each and 15 in all, found greedily from the corner where the outline turns
  most, so the work is linear. A C-shaped bore or a rounded corner is no closed circle, but it
  starts the march.
- **Cylinders of zigzag triangles** (`bands.rs`, `small_facets`). Some exporters write a cylinder as
  a strip of triangles that zigzag between rings of points at different angles: no two are
  coplanar, so there is no flat region for `cylinder.rs` to link and the bore stayed loose. The
  march finds it: a profile that is a line parallel to the axis (under half a degree) is a
  cylinder when every unit takes at most 30 degrees about the axis (eight corners on a circle are
  the walls of an octagonal prism, not a cylinder), ends at exactly two rings and against flat
  faces parallel to its axis.
- `testutil::sector` (a sector prism with a chamfered top edge, optionally with a zigzag wall) and
  `zigzag_holed_prism`; tests of the arcs, the polygons that must stay prisms, and of every rule
  (each fails a test when it is taken out).

**Checked** (OpenCASCADE): the clip goes from 1,130 faces to 60 (39 planar, 7 cylindrical, 14
conical), no triangle left, and is a valid solid whose volume is 1.2e-4 from the mesh's and whose
area is 1.3e-4. The 14 parts, plain and turned, and the oval give what they gave before.

**Limits**

- The miters are straight chords of the conic until M5.2 (see above), and the file declares an
  uncertainty that covers them (4.3e-3 mm on the clip).
- A cone that meets a flat face only along such an edge is found only if the flat face is there:
  without it the cone is not recognised.

## M5.1 - free-form walls and B-spline edges

**Added**

- **Free-form walls** (`extrusion.rs`): the walls of an outline that is a smooth curve but no circle
  (an oval, a spline). Chains of facets that share edges parallel to one axis, turn by at most 20
  degrees and make one chain of chords seen along the axis (a path or a ring), end at exactly two
  heights and are smooth, become one face on a `SURFACE_OF_LINEAR_EXTRUSION` whose curve is a cubic
  B-spline through the corners, bounded by `B_SPLINE_CURVE_WITH_KNOTS` edges in the planes they
  end against. The cheap tests come first, so a fine sphere (columns of facets with parallel edges)
  costs one look at each; the curve is fitted only to what passes.
- **B-spline curves** (`spline.rs`): `BSpline::interpolate` (banded system, chord-length parameters,
  end tangents from the parabola through three points, equal where a chain closes), evaluation,
  derivative, nearest point, translation and the knots as STEP lists them.
- `Curved::Extrusion` (distance and gradient from the nearest point of the curve; `Curved` is no
  longer `Copy`), `Curve::Spline`, `Boundary::Profile`, `Edges::Wall` (the rings of a group need not
  be circles), `ExportReport::extruded_faces` (the command line says *free-form*, the window counts
  them as curved faces).
- `step/testkit.rs` reads B-splines and extrusion walls independently and integrates their volume
  along the curve (Green's theorem); `testutil::ellipse`; `scripts/make_parts.py` has `oval`;
  `scripts/verify_step.py --extrusions`.

**Checked** (OpenCASCADE): an oval plate with an oval hole is a valid solid whose volume is that of the
ellipses to 2e-6 (the mesh's is 2e-4 low); all 14 parts, plain and turned, aligned or not, unchanged.
295 tests.

**Not yet**

- A wall meshed with staggered nodes (OpenCASCADE does it for a B-spline wall) stays flat. (Found since, by M5 step 2.)
- The curves where two surfaces meet (a hole drilled across a shaft) and organic surfaces.
- The files with free-form walls have not been opened in Autodesk Fusion.

## M4 - the deviation and the alignment of faces

**Added**

- **The deviation.** For every vertex of the STL, the distance to the corner it became or
  to the faces it is a corner of: the largest and the mean go into `ExportReport`
  (`max_deviation`, `mean_deviation`), the command line (a `Deviation:` line after
  *Wrote*, in the unit of `--unit`) and the result card of the window (*Deviation: up to
  X, mean Y*). Only vertices are measured, not the sagitta of a tessellated curve.
  `format_distance` gives the numbers three significant digits.
- **Alignment** (`regular.rs`, `FaceMode::Aligned`, the new default). Planes that are
  parallel get one normal; the axis of a cylinder, cone or torus parallel to a normal or to
  another axis takes it; what is perpendicular to the heaviest faces is made exactly so;
  axes on one line become one line (its point at the round decimal of the design along a
  coordinate axis); cylinders, fillets and spheres with the same radius get the mean of
  the class. Nothing moves further than the tolerance of the mesh from its surface (the
  corners of the face are checked after every change), so a real slope stays. Directions
  are settled heaviest first by area, against the axes of the coordinate system and then
  against the heavier faces, found through hashes so that the work does not grow with
  their number (a sphere of 910 thousand unrelated planes: 2 s more).
- The command line has `--shapes` (recognise, do not align); the window has the choice
  *Recognise and align shapes* (the default) in Settings > Surfaces, and *Recognise
  shapes* keeps the previous behaviour as `surfaces = shapes-only`. `shapes`, which the
  previous version saved as its default, reads as `aligned`.
- `Curved::with_axis` and `placed`; `testutil::turned` (parts in a generic position with
  the noise of `f32`); `scripts/make_parts.py` builds `part+turned`;
  `scripts/verify_step.py` prints how exactly the faces agree and `--aligned` requires it.
- Two texts in 17 languages (machine-made, not reviewed by native speakers); the Chinese
  and Japanese subsets were rebuilt for the new characters.

**Changed**

- `planar::grow`: a triangle of less than 5% of its region's area stays only if its corners
  are within half the tolerance of the plane. Found by turning the parts: the tolerance
  grows with the distance from the origin, and a sliver of a fillet running off a face
  tangentially (4.3e-5 from the plane) came inside it (4.66e-5), joined the facet, and the
  strip of the cylinder broke in two: the turned `domed` part was 8,964 faces instead of 29.
  The shaft part has two more triangle faces.
- A sphere of 1.96 million triangles takes 26 s with `--shapes`, 28 s aligned (14 s with
  `--planar`); the slab 3 s in every mode.
- The files with cylinders, cones, tori and spheres were opened in Autodesk Fusion by the
  maintainer with the sample parts: imported correctly.

**Checked** (OpenCASCADE, 56 conversions: 14 parts, plain and turned, aligned or not): valid
solids with the same faces, kinds of surface, volume and area; the worst departure from
parallel or perpendicular on the turned parts from 1e-7 (8e-6 far from the origin) to 1e-12.
Unit tests turn a plate with a hole, a stepped pin and a box with rounded edges; a turned
plate written as STEP is accepted by the strict reader only once it is aligned. 281 tests.

**Not yet**

- The aligned files have not been opened in Autodesk Fusion.
- Angles other than a right angle and a straight one (a 45 degree chamfer plane), equal
  distances between parallel faces and other relations between heights are not snapped.

## M3.3 - parts of rings (M3 is closed)

**Added**

- **Rounded corners and boxes with rounded edges.** The corner of a plate whose top edge is
  rounded or chamfered is a quarter of a torus or of a cone, every corner of a box with all
  its edges rounded a patch of a sphere. A plate with a chamfered top edge is 18 faces
  (10 planes, 4 cylinders, 4 cones), one with a rounded top edge 18 (6, 8, 4 tori), a box
  with every edge rounded 26 (6, 12 cylinders, 8 spheres) instead of 9,062, and the dome
  part 29 instead of 9,049. A plate with a chamfered top edge, a boss with a rounded foot
  and four countersunk holes is 29 (11, 9, 8 cones and a torus).
- `cylinder::boundary` takes what a group may have besides circles about its axis
  (`Edges`): tangent lines (a cylinder), chords in a plane through the axis (a part of a
  ring), anything (a patch of a sphere). The triangles across those edges are the *sides*
  of the candidate, and `shapes::resolve` looks at them as at the rings. A flat face
  tangent to a cone along a line of it (the chamfer along an edge) does not stop it.
- `brep.rs`: the circle between two surfaces is a ring about the axis of the one that has
  a meaningful axis (a cylinder first, a sphere last); a plane tangent to a cone is a line;
  a chain that is not one circle gives both surfaces up.
- `step/testkit.rs` finds the volume of a patch of a sphere from its loop;
  `testutil::slab_with_top_edge` and `rounded_box` build the parts; new tests for the
  surfaces, the topology (26 faces, 48 edges, 24 corners, genus 0) and the volumes against
  their closed forms.
- `scripts/make_parts.py`: `rounded_plate`, `chamfered_plate`, `rounded_box` and `combo`.

**Changed**

- The march is linear: the points of a profile are found in a grid of cells, and a profile
  with many points is only checked against its curve and fitted again when the points have
  doubled. A march that failed marks what it has been over. The seeds go biggest circle
  first (a band marched from a small circle beside the true one took a column of facets
  and left the rest short), a band needs corners at three angles about its axis, and the
  radii of a patch are rounded with the wider margin of an arc.
- A sphere of 1.96 million triangles takes 27 s by default (12 s with `--planar`).

**Checked** (OpenCASCADE, valid, volume within 8e-5): the four new parts, the dome part and every earlier
one, unchanged.

**Not yet**

- The files with curved surfaces have not been opened in Autodesk Fusion.
- Two curved surfaces that meet along a curve that is no circle or line (a hole drilled
  across a shaft), free-form surfaces and bands next to nothing recognised stay flat
  faces: the first needs B-spline edges, with the other two they are for M5.

## M3.2 - cones, tori and spheres

**Added**

- **Cones, tori and spheres.** Chamfers, countersinks, the rounded rim of a boss, the
  fillet at its foot and domes are written as `CONICAL_SURFACE`, `TOROIDAL_SURFACE` and
  `SPHERICAL_SURFACE` faces bounded by circles, with round radii and angles. A plate
  with a countersunk bore and a boss with a chamfered rim is 12 faces instead of 1,535;
  a boss with a rounded base and rim 12 instead of 12,355. The command line and the
  window do it by default, `--planar` and *Merge flat faces* do not.
- `bands.rs`: the bands are found by **marching** from a circle that is already known,
  the closed circular edge of a flat face or the end ring of a cylinder. The circle gives
  the axis; every corner becomes (distance from the axis, height), and the units are added
  while those points stay on one curve: a line is a cone, a circle off the axis a torus,
  a circle centred on it a sphere. It works on regions and loose triangles alike (the
  facets of a cone or a sphere are in no region). A cone is built from its two end
  rings, rounded to the design.
- `shapes.rs`: the cylinders and the bands are candidates, kept when what lies across each
  of their circles is a flat face perpendicular to the axis or a candidate that is kept.
  A cylinder can now end against a chamfer or a fillet, which used to make it a
  rejected candidate.
- `curved.rs`: the four surfaces as one type (signed distance, gradient, angle about the
  axis). `brep.rs` measures the circle between two surfaces round one axis, makes it
  exact where a neighbour says so, builds the seam (a line on a cone, an arc of the
  profile on a torus or a sphere), a face with a single circle (a dome) and counts
  the faces by kind; every circle starts at the same direction whichever surface made it.
- The CLI result line names every kind: `12 faces (7 planar, 2 cylindrical, 3 conical)`.
  The window's card says *Curved faces: N* (all kinds), in the 17 languages (machine-made,
  not reviewed by native speakers; the Chinese and Japanese subsets were rebuilt for the
  character of "curved surface").
- Tests: the independent STEP reader reads the four surfaces, checks that corners,
  circles, seams and straight edges lie on them, and integrates the volume of any
  surface of revolution along its profile; `testutil::revolution` builds solids of
  revolution; new tests for a chamfer, a countersink, a rounded rim, a rounded base,
  a dome, a ring that is no surface, a fine sphere, the files, and the command line. A
  seam that takes the wrong arc fails two of them.
- `scripts/verify_step.py` accepts the four curved kinds and takes `--cones`, `--tori`
  and `--spheres`; `scripts/make_parts.py` has three more parts, `chamfered`, `filleted`
  and `domed`.

**Checked** (OpenCASCADE): `chamfered` (7 planes, 2 cylinders, 3 cones; volume 1.2e-5,
area 1.4e-6 from the STL), `filleted` (7, 2 cylinders, 3 tori; volume 2.9e-5), `domed` (a
sphere of radius 6 and a cylinder) and every earlier part, unchanged.

**Changed**

- A sphere of 1.96 million triangles takes 21 s by default (13 s with `--planar`). A
  cylinder whose neighbour across a ring is almost parallel to its axis is refused:
  those are the strips beside the poles of a fine sphere, which are cylinders to within
  the tolerance and would each start a march over the whole sphere (it took more than six
  minutes).

**Not yet**

- The files with curved surfaces have not been opened in Autodesk Fusion.
- Parts of rings stay flat faces: a rounded corner of a plate, a chamfer on part of a
  circle, a box with all its edges rounded; so do cones and tori that are not next to a
  circular edge or a cylinder that is recognised (M3.3).

## M3.1 - cylinders

**Added**

- **In the window**, cylinders are recognised by default. *Settings > Surfaces* has
  three choices: *Recognise shapes* (the default, `FaceMode::Analytic`), *Merge flat
  faces* (`FaceMode::Planar`) and *One face per triangle*; the result card says
  *Cylindrical faces: N* next to *Flat faces: N*. The settings file keeps
  `surfaces = shapes | flat | triangles`, and the old `merge` reads as `shapes`.
  Two new messages in the 17 languages (machine-made, not reviewed by native
  speakers), the Chinese and Japanese font subsets rebuilt (258 and 246
  characters), the reset question shortened (it no longer lists the surfaces).
- **Cylinders.** Holes, bores, bosses and the rounded edges and corners of a CAD
  part, which an exporter writes as rings and strips of long thin flat facets, are
  found among the planar regions and written as one **cylindrical face** each:
  `CYLINDRICAL_SURFACE` bounded by `CIRCLE` arcs and whole circles and by straight
  lines where the cylinder is tangent to a wall. The radius, the centre and the axis
  are the vertices' own, written as round numbers when the digits allow it (a hole
  of 3.2 is written 3.2). A cylinder that goes all round is one loop with its seam
  used twice; the wall of a hole has `same_sense` false. The unit of the model is
  respected as before.
- `cylinder.rs`: facets that share straight, parallel edges and turn by a small
  angle are grown into a group, narrowest facets first, and a circle is fitted
  through the corners; the group is a cylinder only if its corners lie on the
  circle, its turns are those of a circle, its widths are alike, its normals all
  point out or all in, it has eight facets as a ring or three as an arc, and it
  ends against planes perpendicular or parallel to its axis at exactly two heights.
  A strip that was grown and rejected is not grown again from each of its facets.
- `brep.rs` has surfaces (`Plane`, `Cylinder`) and curves (`Line`, `Circle`);
  corners are placed on the cylinders as well as the planes; a cylinder that cannot
  be built is given back to its flat facets and the construction repeated, so the
  file is still a valid solid.
- `step/writer.rs` writes `CYLINDRICAL_SURFACE` and `CIRCLE`; `FaceMode::Analytic`
  (the default of `export`) recognises cylinders, `Planar` keeps them as rings of
  flat faces (the output of M2), `Triangles` is unchanged; the report counts the
  cylindrical faces.
- **Command line:** cylinders by default, `--planar` to keep them as flat faces; the
  result line says `17 faces (7 planar, 10 cylindrical)`.
- Tests: the independent STEP reader (`step/testkit.rs`) reads circles and
  cylinders back (exact area vectors of arcs, the volume of a cylindrical wall by
  integrating over angle and height, the sense of a face against its loops); new
  tests for a pin, a hole, a rounded corner, a pin far from the origin, a lifted rim
  corner (not a cylinder), the face modes and the command line. A deliberately wrong
  `same_sense` makes two of them fail.
- `scripts/verify_step.py` accepts cylinders, checks `--cylinders N` and lists each
  cylinder; `scripts/make_parts.py` has two more parts, `tilted` and `shaft`.

**Checked** (OpenCASCADE): the bracket (7 planes and 10 cylinders, radii 4, 3.2, 5
and 9 exact, volume 46755.99 against 46756.19, area 12641.49 against 12641.38), the
plate with 64 holes (6 + 64), the gear (50 + 1), the offset block (6 + 4), the
bracket turned about a skew axis (17 faces, the same radii), and a shaft where one
cylinder meets another (valid, that one stays flat).

**Changed**

- Fine meshes: a first version of the search took 33 s on a sphere of 160,000
  triangles; a strip that is rejected is marked and the same sphere takes 3 s. A
  sphere of 1.96 million triangles takes 49 s by default and 24 s with `--planar`.
- The documentation says that the maintainer opened the output of M1 and M2 in
  Autodesk Fusion with models of their own: it imports correctly.

**Not yet**

- The files with cylinders have not been opened in Autodesk Fusion.
- Cylinders that meet another cylinder, a cone or a tilted plane, cones, spheres and
  tori stay as flat faces (M3.2).

## Window: Settings and File menus, recent models and surfaces

**Added**

- **Settings** (formerly Preferences) has **Theme**, **Language**, **Surfaces** and
  **Reset settings...**. The language selector left the top bar and is now
  *Settings > Language* (17 names in their own language, a check on the current
  one); the tagline stays at the right of the bar.
- **Settings > Surfaces**: *Merge flat faces* (the default) or *One face per
  triangle*, which Convert passes to the library as `FaceMode::Planar` or
  `FaceMode::Triangles` (`export_with`), the window's equivalent of `--triangles`.
  When faces were merged the result card says *Flat faces: N*.
- **Settings > Reset settings...** asks with a native dialog; on yes the settings
  file is deleted and the defaults apply at once (dark, English, flat faces merged,
  no recent models).
- **File > Open Recent**: the last 8 models, newest first, with the whole path as a
  tooltip and **Clear menu**; a model whose file is gone stays in the list, greyed.
  **Export as STEP...** (as Convert, greyed when it is), **Show in folder** (the
  saved STEP file, else the model: Explorer, Finder or `xdg-open`, `reveal.rs`),
  **Close model** (back to the drop card, also cancels a read) and **Exit**.
  *Export*, *Close model* and *Exit* are greyed while a file is being written.
- The settings file keeps two more things: `surfaces = merge|triangles` and up to
  eight `recent = <full path>` lines. The README says that the file holds paths.
- `menu.rs`: disabled entries (greyed, not clickable) and tooltips.
- 14 new messages, 100 in all, in the 17 languages; Open Sans and the CJK subsets
  were rebuilt for the new characters (Chinese 253, Japanese 242).
- Tests: which entries are enabled in each state, the recent list (names, tooltips,
  missing files, opening one from the menu, clearing), the Surfaces choice against
  the real export of a cube (6 faces merged, 12 not), the reset, what Show in folder
  targets, Close model, and the fit of every menu and submenu in 17 languages.

**Changed**

- The third level of a menu is set in 10.5 points (it was 11.5); the titles (13.5)
  and the drop-down entries (12.5) are unchanged.
- The drop label and the title of the drop card keep the text colour while a model
  is dragged over the window; the accent stays in the wash and the outline (the
  accent text was about 3 : 1 against the wash).
- `scripts/check_fonts.py` no longer looks for the icon of the old selector.
- Merged from `logo-dev`: the Charcoal blue logo and palette (`BRAND_BLUE`
  `#3D6CF0`), and from `sw-dev`: M2 (planar faces).

**Not yet**

- Nothing of this has run in a real window: the menus, the reset question, the
  recent list on a real disk and *Show in folder* were tested and drawn without a
  display, and the three file-manager commands have never been run.
- The translations of the new texts have not been reviewed by native speakers.
- The Help menu is empty.

## M2 - planar faces

**Added**

- Coplanar triangles become **one face**, with a loop for the outline and one for
  each hole (`FACE_OUTER_BOUND` and `FACE_BOUND`). Edges are straight lines shared
  by two faces, vertices in the middle of a straight run disappear, and every
  corner is the exact intersection of the planes that meet there. A plate with 64
  holes is one face with 64 holes; a part made of 2 million flat triangles is a
  handful of faces.
- Triangles that are not part of a flat region stay faces of their own in the same
  solid (hybrid output), and a region whose outline is not a clean outer loop with
  holes goes back to triangles, so the result is always a valid solid.
- `solidify convert --triangles` writes one face per triangle, as before; the
  conversion message says how many faces are planar. In the library, `FaceMode` and
  `export_with` expose the choice, and `ExportReport` has a new field
  `planar_faces` (`ExportOptions` is unchanged).
- `planar.rs` (regions) and `brep.rs` (faces); `topology.rs` also keeps the two
  triangles of every edge.
- `scripts/make_parts.py` builds CAD-like parts with OpenCASCADE; `verify_step.py`
  takes `--faces` and reports the faces with holes.

**Changed**

- The STEP writer writes any solid of faces with several loops. The uncertainty it
  declares is `1.E-07` or four times the measured deviation of a vertex from the
  planes of its faces, whichever is larger (a vertex shared by four or more faces
  cannot lie exactly on all of them when the coordinates carry `f32` noise).
- A cube is 6 faces, 12 edges and 8 vertices instead of 12, 18 and 8; the
  20-triangle L-bracket is 8 faces and 7.6 KB instead of 20 faces and 12.3 KB.

**Verified**

- By an independent reader in the tests (loops, holes, uncertainty, volume) and by
  OpenCASCADE on CAD-like parts: valid solids, volume and area equal to the STL to
  between `1e-16` and `3e-9`, and the flat faces of the original found again (a
  bracket's 7, the 50 of a gear, the two faces with 64 holes of a plate). Also on a
  noisy sphere, a rotated slab and a part with coordinates up to 4331.
- Speed on a Windows 11 PC: 2 million flat triangles in 2.3 s and 275 MB (6 faces,
  5.7 KB); 2 million triangles that cannot be merged in 11.8 s and 534 MB.
- By the maintainer on Windows 11 with the MSVC release build: the window, the
  Convert button with its save dialog, the unit and language selectors.

**Not done yet**

- Opening the files in Autodesk Fusion.
- Curved surfaces: a cylinder is still a ring of small planar faces (M3).
- Repairs of models that are not closed (holes, flipped triangles, cavities).

## Window: remembered settings, PC mode and macOS-style menus

**Added**

- The window starts **dark**. A third look, **PC mode**, follows the computer's
  light or dark setting, also while the program runs; the native title bar follows
  the choice too.
- **Settings remembered between runs**: the look and the language, in a small
  plain-text file in the per-user configuration folder (`%APPDATA%\Solidify\settings.txt`
  on Windows, `~/Library/Application Support/Solidify/settings.txt` on macOS,
  `$XDG_CONFIG_HOME/solidify/settings.txt` or `~/.config/solidify/settings.txt` on
  Linux), found without any dependency and without installing anything. A file that
  cannot be read or written is ignored in silence; deleting it resets everything.
- Menus as a reusable structure (`menu.rs`) in the manner of macOS: an entry with
  options shows an arrow and opens a submenu beside it, a plain action has no arrow,
  the current option has a check mark. **Preferences > Theme > Dark mode / Light
  mode / PC mode** uses it; **File > Import...** is a plain action; **Help** is
  still empty. The type gets smaller at each level (13.5, 12.5 and 11.5, named in
  `theme.rs`).
- Two messages (`MenuTheme`, `ThemeSystem`), 86 in all, in the 17 languages; the
  fonts were rebuilt for the new characters (Chinese 244, Japanese 232).
- `Lang::code` and `Lang::from_code`, and tests for the settings, the saved choices,
  the menus and the submenu in every language.

**Changed**

- Preferences no longer lists Light mode and Dark mode directly: they are in the
  Theme submenu, with PC mode.
- The choice of language is no longer lost when the window is closed.

**Not yet**

- The settings file as written by the program on a real disk, PC mode following a
  real change of the system setting, the title bar changing theme and the menus in a
  real window have not been run; they were tested and drawn without a display.
- The translations of the new texts have not been reviewed by native speakers.
- The Help menu is empty.

## Window: new design

**Added**

- A new look in one flow: a drop card on the welcome screen, the 3D view filling
  the window with a slim floating inspector and a toolbar over it, light and dark
  themes that follow the system, a type scale and colours in one file
  (`theme.rs`). The model is framed in the part of the view the inspector does
  not cover. Drag-over, hover and state changes are animated.
- The inspector puts the verdict first: whether the model can be exported and, if
  not, why; then the measurements and the check. The output settings (format and
  units side by side) and the Convert button stay in view at its foot, with the
  result of the last conversion above them.
- The **?** next to OUTPUT opens a popover that explains the format, the units
  and the Convert button.
- A menu bar: **File > Import...**, **Preferences** (Light mode, Dark mode; the
  choice overrides the system while the program runs and is not remembered) and
  **Help**, still without entries.
- A new logo (a charcoal tile with the cube, white and silver solid faces and a
  blue mesh, the "Charcoal blue" colourway), drawn at three levels of detail, with
  `scripts/make_icons.py` to build `solidify.ico` and the window icon. The icon
  and the version information are embedded in the .exe by `build.rs`
  (`winresource`, a build-time dependency only).
- The colours of the window follow the logo: charcoal (dark theme) and white and
  silver (light theme) for every surface, the blue of the logo's mesh as the only
  brand colour (primary button, selection, focus, the active segment of the
  toolbar). Green, red and orange keep their meaning (done, error, warning and the
  back faces of the model).
- **Open Sans** (Regular and SemiBold, subsets of about 26 KB each, SIL OFL 1.1)
  replaces egui's Ubuntu Light for Latin, Greek and Cyrillic, the same on every
  platform; `scripts/make_latin_fonts.py` builds it and `scripts/check_fonts.py`
  checks it. The CJK subsets were rebuilt for the new texts (240 and 231
  characters).
- Nine new messages (`MenuFile`, `MenuImport`, `MenuPreferences`, `ThemeLight`,
  `ThemeDark`, `Help`, `Units`, `UnitsDefault`, `HelpStep`) in all 17 languages;
  84 messages now (`Input`, `UnitsLabel`, `NoModelYet` and `PreviewPlaceholder`
  are gone).
- Tests that draw the whole window without a display (17 languages, both themes,
  two sizes; no overflowing or overlapping text; popover, menus and theme switch;
  the framing of the model) and `preview.rs`, a software renderer that turns a
  frame into a picture for looking at the layout.

**Changed**

- The window icon is set at run time (eframe showed its own icon before).
- The Input drop zone and the Output block of the first window are gone: the
  drop card, the file card and *Import...* choose the model, and the output
  settings are in the inspector.

**Not yet**

- The menus, the help popover, Open Sans and the new logo have never been run in
  a real window; they were drawn without a display and looked at as pictures. The
  OpenGL drawing on the new light and dark stages, the animations, the dialogs
  and the icon in Explorer at every size have not been seen.
- The translations of the new texts have not been reviewed by native speakers.
- The choice of language and of the light or dark look is not remembered.
- The Help menu is empty.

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
  in `crates/solidify-gui/assets/fonts/OFL.txt`). `scripts/make_cjk_fonts.py`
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
  and `solidify info` says whether the model can be exported.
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

- `solidify-view` crate: turntable orbit camera with view and projection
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
  `multisampling: 0` in `crates/solidify-gui/src/app.rs`.
- STEP export (milestone M1).

## M0 - Project skeleton

**Added**

- Cargo workspace with three crates: `solidify-core` (library, no dependencies),
  `solidify-cli` (`solidify`) and `solidify-gui` (`solidify-gui`, Windows).
- STL reader for binary and ASCII files with structural format detection, which
  copes with binary files whose header starts with `solid`, trailing bytes, a
  BOM, CRLF and several solids. Truncated files, NaN/infinite coordinates and
  malformed numbers are reported with the triangle or line number.
- Vertex welding while reading, producing an indexed mesh.
- Mesh validation: bounding box, surface area, signed volume, shells, boundary
  (hole) edges, non-manifold edges, flipped triangles, inverted normals and
  degenerate triangles, with a readable report.
- Command line: `solidify info`, `solidify convert` and the `solidify <file>`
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
