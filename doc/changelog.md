# Changelog

> Local names in this page: model A is a hull-shaped organic model whose coordinates are rounded to a micrometre; model B is a clamp-like part with a stepped arched bore and filleted tab rims; model C is a large part with a network of thin fillets; model D is a sculpted articulated figure in a slicer 3MF (4 solids and 1 void); model E is a small bracket with counterbored and countersunk holes and a notch with a fillet; model F is a hollow part (3 solids and 1 void) with a thin slit; `CAD part N` is a part of the maintainer's set of 46 CAD parts. The models are not part of the repository: see [models.md](models.md).

One short entry per result, newest first: what is new for whoever uses the program. How well each part is verified is
in the [status](status.md); what is planned is in the [roadmap](roadmap.md#roadmap).

## 2026-12-17

- **A file of several objects converts in the command line.** A 3MF (each item of the build), an OBJ (each `o` block) and an ASCII STL (each `solid` block) is written as one STEP
  file with a solid for each object (`--objects together`, the default) or as a file for each object (`--objects separate`); each object is checked, repaired and recognised on its own,
  wherever it stands. A file of one object is written as before, byte for byte after the header (checked on 101 files made from synthetic parts, in STL, 3MF, OBJ and PLY, with and without `--nurbs`);
  one 3MF item made of components, which was refused, is one object of several shells now. Checked in OpenCASCADE with files made by the project's scripts: the solids of the STEP file are
  the objects of the file. Not done: the window still refuses a 3MF or an OBJ of several objects, an assembly is not written, and nothing was opened in Fusion. See
  [several objects](usage.md#files-with-several-objects).

## 2026-12-16

- **On macOS, a model opened from the Finder while Solidify is closed now loads.** Opening a model with `open -a Solidify.app model.stl` (the
  Apple event that a double click sends) while the application was closed gave an empty window and the message "The document could not be
  opened"; the program now installs its handler of that event again when the application is about to finish launching. On GitHub's macOS
  machines (virtual Apple silicon, macOS 15.8.3 and 26.7.3) the model was not loaded in 3 of 3 tries on each version before the change and was
  loaded in 3 of 3 on each after it; an application that was already open loaded it before and after. Not tried: a real Mac, a real double
  click in the Finder, Open With, the Dock icon, Intel and macOS 14 or earlier. The change is in code that only the macOS build compiles.

## 2026-12-11

- **The one surface of the pieces keeps the mesh inside its box.** A group of pieces of one cylinder or cone that would get one surface (the entry below) is also left as
  it is where that surface would take a vertex of one of its faces out of the box of the mesh by more than the surface of the face does now, by more than the noise of the numbers of
  the mesh and by more than one and a half sags of the facets round the vertex. In a soak of 404 synthetic parts and poses of the corpus models the program joins pieces in 62 files
  (51 with `--nurbs`) and this leaves one group, a fillet tangent to the top of a box in a fine mesh that the mean took 0.66 micron out where 0.64 is allowed; the other files,
  the 11 of the corpus among them, are written byte for byte as before. See [the note](design/rounds-design.md#the-pieces-of-one-cylinder-or-cone-are-given-one-surface-unify-11-december).
- **The pieces of one cylinder or cone that the search found apart get one surface.** A CAD program joins two faces only where their surfaces are the same, and Fusion does not
  join pieces that are 0.3 to 10 microns off one another (report 25: such a pair spoils the places beside it in 21 to 26% of the cylinders and in all of the tori), so the chamfers,
  fillets and Press/Pull next to them failed. Pieces of cylinders or cones that touch, are tangent along their edges and lie within twice the uncertainty that the file declares of one
  another are now written on one surface, the mean of theirs weighted by their areas; a group that would take a vertex of the mesh farther from its surface than the farthest vertex of the
  file is now by more than a tenth of the declared uncertainty, or bend a joint, is left as it is. No face, edge or hole is added, taken away or moved; tori, spheres, faces with a seam
  and files with free-form faces are not done. On the 46 CAD parts of the truth bench (medium mesh) 10 files change and 36 are the same, with the same faces and the volume and area of the CAD's
  to 1e-5, and the declared uncertainty grows by 5% at most. In Fusion (report 29, 8 parts, the groups taken from the CAD): of the 737 tests compared 28 now work that failed and 10 now fail that
  worked (net +18); of the 57 tests that fail only on our file beside a group 17 work, of the 52 far from a group none changes; the groups that a reference tool builds from the file alone
  give the same tests (report 30b: 1 of 119 different on the notch). With the file that the program writes (report 33) CAD part 1 has 3 tests fixed and none new, CAD part 2 2 and 1. See [the note](design/rounds-design.md#the-pieces-of-one-cylinder-or-cone-are-given-one-surface-unify-11-december).

## 2026-12-10

- **A curved face takes the loose facets beside it, wide.** Where a cylinder, cone, torus or sphere that the search found leaves loose triangles in a heap along its edge, they now join it
  when their corners lie within 35 of the declared uncertainties of its surface and their normals within 20 degrees; a face split in two beside such facets was 44% of the edges that failed in
  Fusion (kit 18). The file is built with and without them and the one with fewer faces is kept. On the 46 CAD parts of the truth bench (medium mesh) the faces go from 176,387 to 172,299 (-2.3%;
  25 parts change, none by more than 19 faces; -0.3% at the coarse mesh, -1.8% at the fine one) and the file declares at most 2.51e-4 of the diagonal (2.50e-4 before). In Fusion (report 18,
  17 of 37 parts, 1,982 tests that work on the CAD's own file, Fusion 2707.1.23) the tests that fail on our file and work on the CAD's go from 506 to 453 (-53: 74 fixed, 21 new). The two builds
  cost no more CPU than the one before: the median of the 46 parts takes 0.87 of the instructions of the program without it, model A 1.01 and the slowest part 1.15. See
  [the note](design/rounds-design.md#facets-that-a-recognised-curved-face-leaves-loose-beside-it-enter-it-wide-absorb-9-december).

## 2026-12-09

- **Every conversion makes the complete recognition: the options for less are gone.** `--shapes`, `--planar`, `--triangles` and `--no-fit` no longer exist in the
  command line (they are unknown options, exit code 2), and the window has no *Settings > Surfaces* menu: shapes are always recognised, aligned and searched in the loose
  triangles. The files do not change by a byte. A `surfaces` line left in the settings file by an earlier version is ignored.

## 2026-11-27

- **A smooth edge between two curved faces is one B-spline, not a chain of chords.** Where a torus, cone or cylinder ends against another face along a run of
  straight chords that turn by 15 degrees or less, the run is now one cubic B-spline through its corners, kept only if it lies as near the surfaces as the file
  declares, is no longer than the chords by more than 5%, and leaves the outlines of both faces clear of themselves. On the 46 CAD parts of the truth bench (three
  meshes, 137 files) the faces are the same in every file, the declared uncertainty is not higher in any, and the 52 files that change are all valid in OpenCASCADE;
  at the medium mesh the runs go from 210 to 21 and the edges fall by 0.5%. Of the seven real models only model B changes (46 of its 123 runs, 3,087 edges to 2,976).
  A chamfer in OpenCASCADE goes through only a little more often (139 chains: 2 to 3 at 1 mm, 11 to 13 at 0.2 mm); whether Fusion does better is not measured. See [the note](design/rounds-design.md).

## 2026-11-26

- **The conversion is faster, with the same files.** On the 88 models that were measured (the seven real ones, 35 of the dev half of the corpus and the 46 CAD
  parts of the truth bench at the medium mesh) the default conversion takes 25% fewer instructions and `--nurbs` 64% fewer, and every STEP file is the same
  byte for byte (but for the line with the name of the file and the time), with the same text on the screen and, in the default conversion, the same face report.
  On one thread of the same machine, one after the other: model A takes 4.5 s instead of 6.8 s, model C 3.6 s instead of 5.8 s, and CAD part 3 with
  `--nurbs` 28 s instead of 52 s (model D with `--nurbs`: 642 G instructions instead of 2,210 G). Nothing that is computed was changed: what was
  computed twice (the basis of a B-spline surface at the point that the search has just accepted, the axis of a surface at every point of a fit) or whose result
  nothing reads (the nearest point of the surface for the points that cannot raise the two numbers that the check reads, the plane of a seed that nothing joined, the plane fitted again to the same triangles) is
  no longer computed, and a few loops are written out. What takes the time now: the search for blends (`--nurbs`, a fifth to two thirds of a conversion on the parts with fillets)
  and the fit of the surfaces.
- **Cylinders that touch each other, and the flat faces beside them, are exactly tangent.** Two cylinders that continue one another (the two sides of a slot, a pin
  and its hole, an S) used to be left a hairline apart, which lost the flat faces made tangent to the first one, and a joint 0.01 degrees off is where Press/Pull in
  Fusion works 12% of the time instead of 73%. They now move together by the least that closes every gap, and the end of a slot takes the radius of its walls. On the 46 CAD parts
  of the truth bench (medium mesh) the faces beside a joint that is a hundredth of a degree off or more go from 201 to 164, the share of faces expected to work in Press/Pull
  from 56.0% to 56.9%; 14 files change, none with more faces. Not tried in Fusion. See [the note](design/rounds-design.md).
- **A search that finds nothing stops sooner.** The search by fitting gives up after ten million evaluations with no face found and keeps what it had, where it used to spend
  its whole limit on a model with no surface to find: model A and model D take 0.81 and 0.76 of the CPU, the seven real models 0.89 and the dev half of the corpus 0.85,
  with the same files; the 138 meshes of the truth bench are the same files at 0.97 to 1.00 of the CPU.
- **The pieces of one cylinder or torus become one face.** When the search finds a cylinder or a torus in two pieces that touch and one surface fits the
  corners of both, the program now writes one face (after the faces are made exact, and only where that leaves fewer faces), and the arcs of a step at the
  top of a peg count as one end of the cylinder, so that a peg with a stepped top is no longer refused. On the 46 CAD parts of the truth bench (medium mesh)
  five files change: CAD part 4 goes from 716 to 166 faces (all its true faces) and CAD part 5 from 1,930 to 1,480; the other 41 are the
  same. On the `test` half of the corpus one model goes from 367 to 136 faces. A joint of two splines on one part is a little further from tangent (0.040
  to 0.045 degrees). Not tried in Fusion. See [the note](design/rounds-design.md).
- **A curved face that is too thin goes back to triangles alone.** A file with one curved face too thin for the uncertainty it declares was built again
  as a whole with the narrow cap of the chords, and every other curved face lost the wide one. Now only the thin face goes back to triangles, where that
  leaves fewer faces and declares no more uncertainty than the file built as before; a curved face is also no longer given back for the shape of its loops in a
  round in which a flat face goes back to triangles. On the 46 parts of the truth bench the files lose 2.5% of their faces (9.4% on the six that change: the deck panel 4,215 to 2,139,
  CAD part 6 10,021 to 6,525) and 47 more curved faces are found; one model of the `test` half goes from 31,476 to 29,910 faces. The price is exactness:
  the new faces meet their neighbours with joints that are not tangent to a hundredth of a degree (CAD part 6 has 22 joints over that, 3 before), which
  Press/Pull in Fusion does not forgive (see the [status](status.md)). Not tried in Fusion. See [the note](design/rounds-design.md).
- **`--nurbs` makes fewer faces of a free-form region.** When a region cannot be one B-spline surface the program cuts it into pieces, and the pieces
  that touch are now joined again wherever one surface holds the two: the edge between two surfaces fitted apart is a crease of up to a degree
  where the part has none. On the 46 CAD parts of the truth bench (medium mesh) the B-spline faces go from 2,158 to 1,959 and the files are 0.45% smaller (the dev half of the corpus: 10 of 33 models change, none has more faces, bytes -0.3%);
  the conversion takes as long to 40% longer on the four slowest parts. Without `--nurbs` the files are the same. Not tried in Fusion: its Press/Pull works on
  a face next to a joint only if the joint is under a hundredth of a degree off, and the joints of the B-spline faces are not yet (see
  [the design note](design/nurbs-design.md#limits-and-what-to-remember)).

## 2026-11-25

- **Fillets, chamfers and bores that the mesh of a CAD gives with chords are kept wherever the part lies.** A curved face that ends against faces
  nothing recognised (a free-form blend) is the exact surface with straight chords for its edge, and the program gave it back to triangles when
  the chords were off by more than a limit that follows the largest coordinate of the part and not its size, so that a part within 20 mm of its
  origin lost them (CAD part 7 of the truth bench: 1.2e-4 mm against chords of 1.8 to 2.7e-3). The cap is now twice 3.3e-5 of the size
  of the part, as it already was far from the origin, unless that leaves a curved face thinner than sixteen of the uncertainties the file declares:
  then the file is built as before. On the 46 CAD parts of the truth bench (medium mesh) 18 parts change and none gets worse: true faces found
  74.1% to 75.6%, faces of the files 253,126 to 234,884, the largest declared uncertainty of a changed file 2.3e-4 of the diagonal (2.6e-4 at the coarse mesh). Not tried in Fusion:
  the uncertainty a file declares is larger on the parts that change (CAD part 7 7.2e-3 mm). See [the note](design/rounds-design.md#the-cap-of-a-chord-follows-the-size-of-the-part-not-where-it-lies).

## 2026-11-23

- **Fillets and rounds as tubes with `--nurbs`.** Where the loose facets between two recognised faces are the fillet or round of a ball
  of one radius, `convert --nurbs` writes one face on the tube of the ball (a B-spline surface) instead of a fit to the vertices,
  and the contact curve of the ball as the edge where it can. Model B goes from 775 to 485 faces with nine tubes (radius 0.3
  and 0.6), valid in OpenCASCADE, the declared uncertainty as before; the other models are as they were (a tube is not taken
  where it would raise the declared uncertainty). Without `--nurbs` the files are the same. Corners where three faces meet, rings
  and strips whose other face is itself loose stay triangles. See [the design note](design/nurbs-design.md).

## 2026-11-22

- **The window runs on Linux.** The maintainer ran it on Ubuntu 24.04 (remote desktop session): start, drag and drop,
  preview, dialogs, Convert and Show in folder, settings, theme, `install.sh`, the Deviation and Shapes maps, the queue,
  a hollow part and the Help menu all work. Not tried: macOS, other distributions, a real GPU.
- **The Linux tarball** (`scripts/package-linux.sh`) is built on glibc 2.28 and starts from the extracted folder;
  `install.sh` creates the menu entry with the icon. There is no macOS package yet.
- **Windows 11 25H2:** the numbers of the command line match the expected ones; the queue, the Deviation and Shapes maps,
  the scale at 125% and 150% and a batch run are Ok.
- **Fusion opens the B-spline output.** Fusion 2706.1.17 opened model B files with B-spline faces and B-spline edge
  curves written by `--nurbs`: one solid each, chamfer, fillet and Press/Pull work on the B-spline edges and faces, no
  warning, the volumes as expected. The default `fit` search gives true cylinders on model B and reproduces model E well.
  Still open: many fillets and curved faces of the real models stay triangles, and a 1 mm chamfer on a circular edge of model B fails in Fusion.

## 2026-11-19

- **Visual identity.** The window and the pages use the Solidify mark and the Ocean palette (dark and light, tested for
  WCAG contrast); the icons, the lockups and the status pictures are regenerated from the brand files
  ([visual identity](visual-identity.md)).
- **B-spline edges.** With `convert --nurbs`, where a flat face cuts a B-spline patch the edge is a B-spline curve, and the
  file declares the distance of the curve, not of the chords. `--nurbs` follows the default `fit` search (`--nurbs --no-fit`
  is the old one), which gives fewer faces on every model where fitting changes anything. Canal fillets are fitted harder
  before a patch is given up. See [the design note](design/nurbs-design.md).

## 2026-11-18

- **`fit` is the default.** The search for surfaces among loose triangles runs by default in the library, the command
  line, the batch and the window; `convert --no-fit` turns it off. It adds faces and no uncertainty: it is kept only where
  it leaves fewer faces and declares no more. Model E 91 to 76 faces, model B 5,390 to 2,055; a part of 7,000 to 14,000
  triangles takes three to four times as long, a larger model the same time ([rounds](design/rounds-design.md)).
- **Lighter files by default.** Polyline edges and planes without a reference direction are the default (`--no-compact`
  writes the usual entities): the seven real models are 20% smaller in all.
- **B-spline faces (opt-in).** `convert --nurbs[=TOL]` writes the smooth patches that a bicubic B-spline surface follows as
  faces (a synthetic bump plate goes from 869 faces to 6).

## 2026-11-17

- **Licence.** The project is under GPL-3.0-or-later with the additional terms of `NOTICE`; every source file has the
  licence header, the About card shows it, and a contributor licence agreement is drafted (no lawyer has reviewed the
  texts) ([licensing](licensing.md)).
- **Better recognition on the real models.** Arcs that end against flat faces, and cylinders that end in chords against
  loose triangles and the quads of a fillet, are found; model C declares at most 7.0e-3 mm.

## 2026-11-16

The seven real models of the maintainer showed that recognition is the weak part, that STEP files
are far too heavy and that two models were refused. What came out of it:

- **Solids with voids.** A closed piece that faces inwards inside a piece that faces outwards is a cavity, written as a
  `BREP_WITH_VOIDS`; a solid inside a cavity is one more solid. A cavity that touches, crosses or overlaps another shell is
  refused with the reason. Model F and model D, which were refused, now convert. The
  command line, the window and the Help report show the number of voids ([voids](design/voids-design.md)).
- **3MF from slicers.** Modifiers, support blockers and enforcers, and items marked not printable, are left out and
  counted; a negative volume is refused by name; copies and objects of several parts are refused with their number
  ([3MF audit](design/3mf-audit.md)).
- **The position of text files.** A part far from its origin in an ASCII STL, a PLY text or a 3MF gives the same faces
  wherever it sits (a rounded box: 26 faces, where it was 8,510). A binary STL has no digits to read back and is not
  helped; a binary file rounded to a decimal step is read like the digits of a text file ([tolerance](design/tolerance-design.md)).
- **Walls of real meshes.** Arcs that end against planes that cut them obliquely, countersinks that cut into a
  counterbore, and the tips of small ovals: model E 503 to 91 faces ([walls](design/walls-design.md)).
- **Chords.** A curved face whose boundary is no exact curve ends along straight chords inside the declared uncertainty (at
  most 2e-3 mm): model B 8,716 to 5,390 faces ([rounds](design/rounds-design.md)).
- **A lighter STEP writer:** dense numbering, geometry that repeats written once, uncertainty that covers the ends of
  circles and curves; files 0.9% to 7.6% smaller on the same faces ([STEP size](design/step-size-design.md)).
- **A library for B-spline patches** (`nurbs/`), the base of `--nurbs` ([nurbs](design/nurbs-design.md)).
- **Settings > Reset settings...** asks in a card of the window instead of a native message box.
- **Tools.** A faster `scripts/verify_step.py` that judges model A (204 s, 3.4 GB), `scripts/real_world_report.py`
  (the table of the seven models), `scripts/step_stats.py` (where the bytes of a STEP file go), `scripts/make_3mf_slicers.py`
  (14 slicer layouts) and six hollow parts in `scripts/make_parts.py`.
- **Studied and not built:** a zipped output (Fusion does not open a `.stpZ`) and the AP242 tessellated forms
  ([other encodings](design/step-lite-design.md)).

## Before 2026-11-16

- **Settings > Model colour:** a card drawn by hand (any colour, live, remembered), checked by 80 shader tests on Mesa.
- **Help > Report a problem... and Send a request or feedback...:** a card writes a report with no path and no name,
  opens the project's GitHub new-issue page with the text in the address (the program makes no network call), and saves a
  zip with the model and the result if you tick them ([feedback](design/feedback-design.md)).
- **Caps repair:** triangles on a line that close a T-junction are cut and repaired.
- **Fixes from the review of 2026-11-13:** File > Open Recent is disabled while a queue runs; a model given by a relative path is
  remembered with its full path; the result card no longer runs over the file card; Show in folder on Windows gives Explorer
  backslashes; a window that cannot open now says why on Windows; closing the window during a conversion or a queue no
  longer cuts a write in the middle.
- **Recognition on real meshes:** the slivers of a sphere are no cones, the bands of a corner with six facets, and
  free-form walls before cylinders (a box with rounded edges meshed finely: 32,377 faces to 26; the oval 14 to 4).
- **Free-form walls from the outline of a flat face:** walls whose facets lean up to a degree (a squircle, a tab, a D) are
  found (a squircle plate of 5,726 triangles is 4 faces).
- **Batch conversion:** `solidify convert a.stl b.3mf dir/ "scans/*.ply"` and `solidify dir/` with `-r`, `--only`,
  `--out-dir`, a result per model and a table; the window converts several files or a folder in a queue
  ([batch](design/batch-design.md)).
- **Inspection of the result:** the Deviation and Shapes maps and the faces list in the window, and `--report`
  (JSON or CSV) in the command line: what is shown is what is written ([inspect](design/inspect-design.md)).
- **Text files with few digits** (`%g` with six digits, four decimals) are recognised with a tolerance that follows the step
  of the digits; any combination of damage is repaired.
- **PLY input** (ASCII and binary, either byte order); **3MF and OBJ input** (OBJ is on hold since 2026-11-16).
- **Window ports:** Linux (the libraries of X11, Wayland, OpenGL and D-Bus are opened at run time, no development package
  needed) and macOS (files from Finder, Open With and the Dock arrive as an Apple event); neither was run when written.

## The first milestones

- **Repair of meshes that are not closed:** holes, a flat hole, turned or repeated triangles, cracks; the repair is the
  same in every run.
- **M5 step 1:** cylinders that end in a saddle curve or an ellipse keep their faces and the curve is a B-spline edge
  (`shaft` 749 faces to 10).
- **M5.2:** miters as intersection curves (the curve where a plane cuts a cone is a B-spline edge); **M5.1:** free-form
  walls as a B-spline swept along a line and B-spline curves for edges (an oval plate with an oval hole).
- **M3.4:** chamfers that meet at a miter, bores of zigzag triangles and bores meshed in strips of different kinds (a
  clip 1,130 faces to 60; a part 525 to 68).
- **M4:** the deviation (the distance of every vertex of the STL to the corner it became) is reported, and planes that
  are almost parallel or at right angles are aligned (`--shapes`, the default).
- **M3.3, M3.2, M3.1:** rounded corners and parts of rings; cones, tori and spheres (chamfers, countersinks, fillets,
  domes); cylinders (holes, bores, bosses, rounded edges).
- **M2:** coplanar triangles become one face with its holes; a plate with 64 holes is one face with 64 holes.
- **Window:** a save dialog and 17 languages, a new design with a drop card and a floating inspector, remembered settings
  with dark, light and PC mode, a File and Settings menu with recent models.
- **M1:** STEP export (AP214): a closed mesh becomes a solid, separate pieces become several solids.
- **M0.5:** the 3D preview (orbit camera). **M0:** the workspace (`solidify-core`, `solidify-cli`, `solidify-gui`,
  `solidify-view`); 1,998,000 triangles (95 MB) are read and validated in about 0.7 s on one thread.
- **Windows development setup:** `rust-toolchain.toml` (Rust 1.92.0), `.gitattributes`, `scripts/setup-windows.ps1`.
