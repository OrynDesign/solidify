# What is supported, and the roadmap

Part of the [Solidify documentation](../README.md#documentation). How well each part is verified, and by whom, is in the
[status](status.md); the history is in the [changelog](changelog.md).

## What is supported

| Area | State |
|---|---|
| **Input:** STL (binary and ASCII), 3MF, OBJ, PLY, told by the extension | Working in the command line and the window. A 3MF, an OBJ or an ASCII STL that holds several objects (build items, `o` blocks, `solid` blocks) is written by the command line as one STEP with a solid for each object or as a file for each (`--objects`); the window refuses a 3MF or OBJ of several with their number and reads an ASCII STL as one mesh; the unit a 3MF declares preselects the unit; polygons are cut into triangles; colours and materials are ignored; a PLY may be ASCII or binary in either byte order and a point cloud is refused. What a slicer says is not the shape (modifiers, support blockers and enforcers, items marked not printable) is left out and counted; a negative volume is refused by name ([the audit](design/3mf-audit.md)). Checked with files made by the project's scripts and one real Bambu Studio 3MF; no real OBJ or PLY was tried and OBJ is on hold (the maintainer's decision) |
| **Mesh check and repair:** holes, flipped, repeated and zero-area triangles, cracks, the caps of a T-junction, pieces that face inwards, with a note for each kind | Working (`--no-repair` refuses the model instead; `info` says what would be done). Not repaired: edges shared by more than two triangles, holes of more than 256 corners, a gap wider than the weld tolerance (two solids), an island of open triangles (refused). A hole is closed with flat triangles between its corners: a guess at the surface |
| **Solids with voids:** a closed piece that faces inwards inside one that faces outwards becomes a void of the solid (`BREP_WITH_VOIDS`); a piece inside a cavity is one more solid | Working, in the command line (`1 solid(s) and 1 void(s)`), the window and the Help report. A cavity that touches, crosses or overlaps another shell is refused with the reason. A hollow block opens in Fusion as one body with the cavity; the thin-slit part does not (see the status). Design: [voids](design/voids-design.md) |
| **STEP export** (AP214), units um/mm/cm/m/in/ft | Working; opened in Fusion by the maintainer. A face costs about 800 bytes before the polyline edges, which are the default |
| **Planes, cylinders, cones, tori and spheres** (holes, bores, bosses, chamfers, countersinks, fillets, rounded corners, domes), **alignment** (parallel, perpendicular, coaxial, equal radii made exact, never further than the noise of the numbers), the **deviation report** | Working in every conversion (there is no option for less). Opened in Fusion with the models the maintainer tried. A countersunk bore is 12 faces instead of 1,535; a box with every edge rounded 26 instead of 9,062 |
| **Free-form walls** (a smooth outline that is no circle, as a B-spline swept along a line) and **miters as curves** (the conic where a plane cuts a cone, a B-spline edge) | Working by default; opened in Fusion with the maintainer's models. Walls whose facets lean up to a degree (a squircle, a tab, a D) are found from the outline of a flat face: checked in OpenCASCADE, not in Fusion |
| **Saddle curves of cylinders:** a hole across a shaft, a branch on a pipe, a pin cut at an angle keep their cylinders and the curve is a closed B-spline edge | Working by default; checked in OpenCASCADE (`shaft` 749 faces to 10), not in Fusion. Only a cylinder against a non-parallel cylinder or a tilted plane; a cone, sphere or torus across a cylinder and open or overlapping cuts stay triangles |
| **Chords:** a curved face whose boundary is no exact curve ends along straight chords inside the declared uncertainty (1.5 times the sag of the facets, at most twice 3.3e-5 of the size of the part) | On by default; checked in OpenCASCADE, not in Fusion (the clamp-like part 8,716 to 5,390 faces) |
| **`fit`:** surfaces found among loose triangles (fillet networks, canal fillets) | In every conversion since 2026-11-18, with no switch. Verified in Fusion on the clamp-like part and the small bracket ([rounds](design/rounds-design.md)) |
| **`convert --nurbs`:** smooth patches as B-spline faces, with B-spline edges where a flat face cuts a patch | Opt-in, one model. Opened in Fusion on the clamp-like part; most curved faces of the real models are still triangles ([nurbs](design/nurbs-design.md)) |
| **Text files with few digits** (six significant digits or four decimals), **position** (a part far from its origin in an ASCII STL, a PLY text or a 3MF) | Working; checked in OpenCASCADE with files made by the project's scripts, none from a real program. Below six digits only axis-aligned parts come out right; text with seven digits or fewer is a toss-up far from the origin; a binary STL has no digits to read back (a turned dome and a rounded box fall apart at 1,000 mm) ([tolerance](design/tolerance-design.md)) |
| **Command line:** `info`, `convert`, a folder, several files and patterns with `-r`, `--only`, `--out-dir`, `-j`, `--summary`, `--report-dir`, `--report` (JSON or CSV) | Working on Linux and Windows ([batch](design/batch-design.md), [inspection](design/inspect-design.md)). Patterns typed in `cmd.exe` and PowerShell and names that differ only in case were not tried |
| **Window:** drop card, 3D preview, inspector, queue, Deviation and Shapes maps with a legend and the faces list, File and Settings menus, dark, light and PC look, 17 languages, Model colour, the reset card, the Help menu (report a problem, feedback) | Run on Windows 11 and on Linux (Ubuntu 24.04, remote desktop). The translations are machine-made and not reviewed by native speakers. Never run on a Mac |
| **Systems** | Windows: MSVC build, window and command line. Linux: command line and window; a tarball built on glibc 2.28 ([Linux study](design/linux-port-study.md)). macOS: compiles and lints for both Apple targets, never run; the zip script was run only with stand-ins for Apple's tools ([macOS study](design/macos-port-study.md)) |

Speed (one thread): reading and checking a binary STL of 2 million triangles (95 MB) takes about 0.7 s. Converting
2 million triangles on a Windows 11 PC: a slab with one huge flat face 2.3 s and 275 MB, a 5.7 KB file of 6 faces; a fine
sphere with nothing flat 11.8 s and 534 MB, a 1.0 GB file. A mesh that cannot be merged stays at about 500 bytes per
triangle. Looking for curved surfaces is an extra pass (a sphere of 1.96 million triangles: 28 s, of which the flat faces
alone take 14 s).

Known limits of the input: STL, OBJ and PLY carry **no unit** (3MF does), so sizes are reported without one; free-form
surfaces that are no extrusion are stored as flat triangles; a mesh with noise (a scan) has no exact surface to recover; OBJ and
the `float`s of a binary PLY are read as `f32`; several objects in one 3MF or OBJ are refused by the window (the command line writes them together or apart);
a repaired model can still be wrong in the ways listed in [How it works](how-it-works.md).

## Not recognised yet, and what can go wrong

Gaps of the recognition: the file is still a valid solid (flat triangles where nothing was found), except in item 3.

1. **The mitre where two equal fillets meet.** A block whose top edges are rounded comes out as flat triangles: a box
   50 x 60 x 10 with its four top edges rounded (radius 3) is **178 faces instead of 10**, two adjacent edges 156 instead of 8,
   three edges 157. One edge, two opposite edges, the vertical edges and chamfers are recognised. The saddle-curve code takes
   closed loops only; the mitre is an open conic arc between two cylinders that ends on planes. The most common gap, because
   every block with a rounded top edge meets it.
2. **A part far from the origin can collapse into thousands of flat faces.** The tolerance grows with the largest coordinate.
   The rounded box (40 x 30 x 20, radius 4) is 26 faces at the origin and **8,204 flat faces** moved by 1,000 as a binary STL
   (a turned dome 2,001 faces, a turned rounded box 2,039). Text files are read about a centre and no longer have the problem
   above six decimals; a binary STL, and text with seven digits or fewer, can still fall apart. Nothing in the program moves a
   part: move a model that is far from the origin near it. A mesh 1e6 mm from the origin is refused, one at 1e5 mm is valid.
3. **A noisy file can give an INVALID solid, because nothing checks the finished solid before it is written.** A text file
   with six digits that is also far from the origin can have a false free-form wall found in it (the bracket as `%g` text
   moved by (1000, -1300, 400): 226 faces, 35 free-form, instead of 17). A file of this kind was an invalid solid in
   OpenCASCADE. There is no check of the B-rep and no fall back to flat faces (the `--planar` and `--triangles` options, whose
   files stayed valid, are gone).
4. **A torus whose minor radius is larger than its major one** (a spindle: a corner of radius 6 with a top edge of 4) is
   written as a `TOROIDAL_SURFACE`, where AP214 has a `DEGENERATE_TOROIDAL_SURFACE`. OpenCASCADE accepts it; Fusion: unknown.
5. **Two overlapping through holes lose both walls:** a plate with two holes of radius 5 whose centres are 8 mm apart is
   206 flat faces instead of 8. A countersink that breaks out of the edge of the plate and a pointed cone on a disc stay
   triangles.
6. **Very different sizes in one file.** A slab 1e6 wide with a 10 mm cube loses the cube silently (the note says only that
   triangles with no area were removed, exit code 0; at 1e5 it is refused). The smallest uncertainty written is 1e-7 in the
   unit, so a part of about 1e-6 units is an invalid solid in OpenCASCADE. This is the one silent loss known.
7. **Not done at all:** the corner where three fillets meet when it is not a sphere, fillets of variable radius,
   snapping to angles other than 0 and 90 degrees, equal distances between faces, and organic surfaces
   by default (the opt-in `--nurbs` writes the patches that fit; the sculpted figure stays 98% triangles).

Where nothing is found the triangles stay as flat faces, and the *Loose* column of a batch, `--report` and the Shapes view
say how much was not recognised.

## Roadmap

M0 to M5.2 (skeleton, STEP export, planes, cylinders, cones, tori and spheres, rounded corners, alignment and the
deviation report, miters, free-form walls, saddle curves, the recognition on real meshes) are done in the command line and
the window; what Fusion has and has not opened is in the [status](status.md). Also done: mesh repair, 3MF, OBJ and PLY
input (the three formats the maintainer chose), 3MF from slicers, the position and the few digits of text files, the
inspection, the batch and queue, the Help menu, the model colour, the reset card, the Linux window, solids with voids.

| Work | State |
|---|---|
| **Recognition on the real models** | **The priority.** The small bracket (95.2% of its triangles in a real face) and the clamp-like part (90.5%, 83.8% on 2026-11-22, and 1,366 faces instead of 2,055) are reproduced well by `fit` in Fusion, but many fillets and curved faces of the rounded-corner part (71.3%) are still many triangle faces, only 5.5% (the organic hull model) to 11.0% (the large filleted part) of the triangles of the big models are in a real face, and a 1 mm chamfer on a circular edge of the clamp-like part fails in Fusion (in OpenCASCADE 1 of its 12 circular edges takes it). The large filleted part and the clamp-like part fillet networks need B-spline patches or a better `fit`; the organic hull model is organic and quantised to 1e-3 mm |
| **Lighter STEP files** | Done: the sink writer, chords, the compact variants (default), `fit` (default), opt-in `--nurbs` with B-spline faces and edges. Closed: the zipped `.stpZ` (Fusion does not open it). Left: a face still costs about 800 bytes; slice C of the B-spline patches, so that the large models (the large filleted part, the sculpted figure, the organic hull model) gain from `--nurbs` too; making `--nurbs` the default is the maintainer's call ([the size of the STEP file](architecture.md#the-size-of-the-step-file)) |
| **Update notice** | **Decided by the maintainer, not built:** Help > "Check for updates" opens the Releases page of the repository in the browser; later a notice at start-up when a newer version exists (on by default, version and link only, no download or installation inside the program, can be switched off, "skip this version" remembered in `settings.txt`). The pre-release channel is undecided. It starts when the repository becomes public. The settings survive an update: a newer version only adds keys and never renames one |
| **macOS** | Window and package never run on a Mac: the hand tests are in the [macOS study](design/macos-port-study.md) |
| **M5, the rest** | Idea: a cone, a sphere or a torus across a cylinder, open and overlapping cuts, organic regions as NURBS patches |

Later: the hand tests below; release builds of the Linux and macOS packages; real files from slicers, CAD programs,
scanners and mesh programs; slice C of the B-spline patches; proper 3MF and OBJ support, files with several objects and
more input formats ([the study of formats](design/input-formats-study.md)); and, last, eventually, export to other
formats (STEP is the only output today). The [README](../README.md#roadmap) draws the order as a timeline.

### Still to try by hand

Windows 11 (the Windows levels of the [status](status.md) stay at 60% until these are done):

1. **`cargo test --workspace`** (about two minutes): it says whether the Windows-only code and the shared code agree; the
   last run on the PC was the 179 tests of M2. Find out why the window shows `0.1.0` without the commit code.
2. The start-up failure (a second start without multisampling, then a message box that says why).
3. A model that needs a repair: the result card (the notes scroll when the panel is short); a click on faces in the list.
4. **Closing the window** during a conversion ends it within about three seconds and leaves no `.<name>.solidify-tmp`
   file (a small model is converted too fast to catch it: use the sculpted figure 3MF or the large filleted part).
5. Several files chosen at once in **File > Import**; `solidify-gui.exe C:/Models/part.stl`, then Show in folder (Explorer
   must select the file).
6. The command line: patterns typed in `cmd.exe` and PowerShell (a batch run and `--report` were marked Ok on 2026-11-22).
7. Settings > Model colour, Help > Report a problem... and Send a request or feedback..., Settings > Reset settings...,
   a hollow part (the thin-slit part: "Solids: 3. Voids: 1."): the steps are in [model colour](design/model-colour-design.md)
   and [feedback](design/feedback-design.md).
8. A 3MF from a slicer with a modifier, a negative volume and an item not printable: the modifier is left out with a notice
   that counts it, the negative volume is refused by name ([the audit](design/3mf-audit.md)).

Linux: a real GPU and other distributions. macOS: everything.

Fusion, files not opened yet: the saddle curves, the walls from outlines, the oval as 4 faces, a repaired model, text files
with few digits, a 3MF, an OBJ and a PLY, the file with a spindle torus (written as `TOROIDAL_SURFACE` with the minor
radius larger than the major), the chords files of the large filleted part and the organic hull model, whose file has 192,646 faces and 147 MB:
expect it to open slowly; the point is that it opens and is one solid).

### Before any release: third-party notices

The Windows zip, the macOS zip and the Linux tarball carry `LICENSE`, `NOTICE`, `THIRD-PARTY-NOTICES.txt` and a short
`README.txt` (the three packaging scripts write the notices with `scripts/make_third_party_notices.py`, 461 KB for 224 crates,
inventory in [licensing](licensing.md)); `NOTICE` and the About card point to the file. How a release is made:
[Making a release](releasing.md). No release has been made.

## Open ideas

What reviewers proposed; **no design here is decided or started**, the maintainer chooses (the goals in the roadmap
above, such as several objects and more formats, are decided; how to reach them is not).

- **Window:** progress and a cancel button for a single conversion; keyboard shortcuts (Ctrl+O, Ctrl+E, Ctrl+W, F for
  Fit); "All supported models" in the Import filter and the model name in the title bar; say when a drop cannot work
  (Wayland); a report saved or copied next to Show in folder; zoom of the whole window and accessibility (AccessKit);
  remember the size of the window and the folder of Import (the folder chosen for the results is remembered already); a
  measuring tool; a system font as a fallback for Chinese and
  Japanese file names; one running instance that takes the files, a Windows file association and "Send to".
- **macOS and distribution:** a cold start from Finder that is safe (done and in the program: on a GitHub macOS runner, macOS 15 and 26,
  a model opened while Solidify was closed was refused without the fix, see the macOS study); command hints in the menus of a Mac; a
  Homebrew cask in the project's own tap; a signed `.dmg`. Notarisation (99 USD a year) was declined by the maintainer; the universal
  build stays. The arm64 package was built, checked and started on Apple silicon with macOS 15 and 26 by `macos-check.yml`, a workflow started
  by hand; the universal file (`release.yml` will build it) and its Intel half have never been run. A "portable mode" (a `settings.txt` next to
  the program wins) is not built.
- **Readers and repair:** several objects of a 3MF or OBJ in the window (the command line has them: see [usage](usage.md#files-with-several-objects)),
  the pieces of an STL or PLY as objects, and an assembly as output; split the shells at non-manifold edges so that an assembly of
  touching bodies in one STL is not refused; the digits of the numbers of a 3MF; take out islands of open triangles and bridge
  wide gaps with a notice; new input formats (OFF, glTF, Collada, AMF, 3DS, VRML or X3D, STEP); mutation tests of the readers.
- **Command line and batch:** `--dry-run` and a memory estimate from the number of triangles; `info --json`; clean-up on
  Ctrl-C and SIGTERM (needs `unsafe` or a dependency, which the coordinator declined: a sweep of stale temporary files older
  than 24 hours was done instead); a progress line for a terminal; `--opt=value` and shell completions;
  `SOURCE_DATE_EPOCH` for reproducible files; a no-clobber that cannot be raced; `--watch`.
- **Conversion:** the mitre of two equal fillets (days; the most common gap); **never write an invalid file** (check the
  finished B-rep, fall back to flat faces or to triangles, try a finer tolerance); overlapping holes, keyholes and arcs that
  end at a concave line; vertex blends, fillets of variable radius, pointed cones and poles of spheres; an honest deviation
  (the distance to the trimmed face); `DEGENERATE_TOROIDAL_SURFACE` after a test in Fusion.
- **Help menu:** the face report of the recognition in the bundle (only as an explicit tick: it holds control points, areas
  and bounds, which is part of the geometry of the model); detect the zip link in the issue body; a system font for what the
  embedded fonts lack; `solidify report` in the command line; show and offer to blank what the model file carries (the STL
  header, the name, the title and designer of a 3MF) before it is attached; an "About Solidify" window and a "Project page"
  entry.

## How close to a native CAD file?

The goal is a STEP file that behaves in your CAD as if it had come out of the original one, with the dimensions preserved.
What each stage delivers:

| Stage | What the CAD sees | Dimensions |
|---|---|---|
| **M1** | A real solid, but every triangle is a separate flat face | Exact on flat faces; curved surfaces stay facets |
| **M2** | Flat areas are single faces with their holes | Exact on flat faces, to the precision of the numbers |
| **M3** | Holes, bores, bosses, fillets, chamfers, countersinks, rounded corners and domes are true cylinders, cones, tori and spheres that can be selected, measured and edited | Exact radii, angles and axes |
| **M4** | Parallel, perpendicular, coaxial and equal-radius features snapped as in the original design, plus a report of the largest and the mean deviation from the STL | As designed; the report says how big the deviation is |
| **M5** | Smooth outlines are single faces on a B-spline swept along a line; miters and the saddle curves where cylinders are cut are B-spline edges; the same from the meshes a real exporter writes | The curve lies on both surfaces, within the tolerance of the mesh |
| **Voids** | A hollow part is one solid with a void and a part in its cavity is a solid of its own: the cavity can be sectioned and measured, and the volume is the material's | As for the other faces |
| **Walls and chords** | The arcs and flats of a real outline are cylinders; an arc that ends against an oblique plane keeps its cylinder with B-spline edges; a fillet that ends against a plane that cuts it or loose triangles keeps its surface and ends along chords | The surfaces are the exact ones; a chord is within the declared uncertainty |
| **Organic regions** | B-spline patches (`--nurbs`, opt-in) | Approximate, within a stated tolerance |

Why exact dimensions are realistic: a mesh exported from a CAD system has its vertices **on** the true surface, and only the
triangles are chords between them. Fitting a cylinder or a plane through those vertices recovers the true radius or
position, to the precision of the STL (about 7 significant digits), not merely to the tolerance of the tessellation.
Solidify exports coordinates as the shortest decimal that identifies each stored number, so a value designed as `25.4` is
written as `25.4`.

Limits to know:

- **STEP carries geometry, not feature history.** A STEP exported from the original CAD has no sketches or timeline either:
  you get a solid with exact faces, edited directly (push/pull, fillets, holes).
- STL stores numbers with about 7 significant digits and **no unit** (OBJ and PLY have none either; 3MF declares one, which is
  kept, never scaled).
- Features smaller than the triangles that describe them cannot be recovered, and meshes from scans or heavy decimation have
  no exact surface to recover. Free-form surfaces can only be approximated.
