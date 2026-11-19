# What is supported, and the roadmap

Part of the [Solidify documentation](../README.md#documentation).

## What is supported

| Area | Status |
|---|---|
| Read STL, binary and ASCII (format detected automatically) | Working. A text file written with few digits is read with a tolerance that follows them (see below) |
| **Read 3MF, OBJ and PLY** (the format is told by the extension): one object per file for 3MF and OBJ (several are refused with their number), the unit a 3MF declares preselects the unit, quads and polygons are cut into triangles, colours and materials are ignored, a PLY may be ASCII or binary in either byte order and a point cloud is refused; the reader of 3MF uses two small crates (`miniz_oxide`, `quick-xml`); **what a slicer says is not the shape is left out and counted** (modifiers, support blockers and enforcers, items marked not printable), a negative volume is refused by name, and copies and instances are several objects ([the audit](3mf-audit.md)) | **Working, in the command line and in the window.** Checked with OpenCASCADE with files made by the project's scripts (`scripts/make_3mf.py`, `scripts/make_obj.py`, `scripts/make_ply.py`) and, for 3MF, with 14 packages in the layouts of the slicers (`scripts/make_3mf_slicers.py`), the same faces as the STL. **One real file from a slicer has been tried** (the Bambu Studio 3MF of the maintainer: it converts, 4 solids and a void); PrusaSlicer, Cura and the parts of Bambu Studio and OrcaSlicer other than a normal part follow the programs' sources and no real file; no file from a scanner, a CAD program or a mesh program has been tried, and none was opened in Fusion |
| Mesh check: watertightness, holes, flipped triangles, non-manifold edges, degenerate triangles, shells, area, volume | Working |
| **Repair of meshes that are not closed solids**: cracks, triangles with no area (needles and caps: three corners on a line that close a T-junction), repeated and turned triangles, holes (closed with triangles between their own corners, no vertex added) and closed pieces that face inwards, after reading, with a note for each kind | **Working, in the command line (`--no-repair` refuses the model instead; `info` says what would be done) and in the window (notices in 17 languages).** Checked with OpenCASCADE on five CAD-like parts damaged six ways (the same faces, volume, area and box as the original, a crack of one unit in the last place within 1.4e-4 in volume) and on damaged 3MF, OBJ and PLY models; the same mesh in every run. Any combination of the faults closes (a repeated triangle used to hide the corners of a crack). Not repaired: edges shared by more than two triangles, holes of more than 256 corners, a hole made of three corners on a line (a cap that is missing); a cavity that touches, crosses or overlaps another shell is refused with the reason. **A real file, model A** (225,706 triangles, closed, 563 with no area, 11 of them caps), was refused before the caps were cut and converts now in every mode (2 to 3 s here, 192,646 faces of which about 170,000 are single triangles because its hull is a free surface, a 147 MB STEP file): **Fusion will open it slowly, a known limit** (free-form surfaces stay triangles). Not opened in Fusion; the damaged files of the maintainer other than this one not tried |
| **Solids with voids (cavities)**: a closed piece that faces inwards inside a piece that faces outwards (how a slicer or a CAD program writes a hollow part) becomes a void of that solid (STEP `BREP_WITH_VOIDS`), and a piece inside a cavity is one more solid; a cavity that touches, crosses or overlaps another shell is refused with the reason | **Working, in the command line and in the window (never seen on a screen).** Checked with OpenCASCADE on six hollow parts and on the two real models that were refused until 2026-11-16 (`model-c.stl` is 3 solids and 1 void, `model-b.3mf` 4 solids and 1 void), and by an independent reader that judges how the voids face, which OpenCASCADE cannot; **not yet opened in Fusion** (a kit was handed to the maintainer). The command line (`1 solid(s) and 1 void(s)`), the card of the result in the window ("Solids: N. Voids: M."), a row of the queue and the Help report say the voids; the window was never seen on a screen. Design: [voids-design.md](voids-design.md) |
| Command line (`info`, `convert` with `--unit`, `--overwrite`, `--shapes`, `--planar`, `--triangles`, `--no-repair` and `--report`; several files, folders and patterns with `-r`, `--only`, `--out-dir`, `-j`, `--summary`, `-q`, `--report-dir` and `--report-csv`) | Working, on Linux; the batch options and `--report` were never run on Windows or macOS |
| **STEP export**: a closed mesh becomes a solid, units um/mm/cm/m/in/ft (AP214) | **Working.** Checked with OpenCASCADE and a strict STEP parser; opened in Autodesk Fusion by the maintainer with models of their own: imported correctly (the files of the writer as it was before 2026-11-16: **the writer was reorganised that day**, with another order and numbering, shared entities and fewer decimals in computed positions; the same solid by a comparer of the tests, **not yet opened in Fusion**) |
| **Planar faces (M2)**: coplanar triangles merged into faces with holes, straight shared edges, exact corners | **Working.** Checked with OpenCASCADE on CAD-like parts (valid, same volume and area, the flat faces of the original found again); opened in Fusion by the maintainer with models of their own: imported correctly |
| **Cylinders (M3.1)**: holes, bores, bosses and fillets as cylindrical faces bounded by circles, arcs and tangent lines, with round radii and axes; other curved areas stay as triangles | **Working, in the command line and in the window (on by default).** Checked with OpenCASCADE on CAD-like parts (valid, same volume and area, the radii and axes of the original found again, also on a part turned about a skew axis); opened in Fusion by the maintainer with the sample parts: imported correctly. The command line and the window do it by default |
| **Cones, tori and spheres (M3.2, M3.3)**: chamfers, countersinks, rounded rims, fillets round circular edges, rounded corners, boxes with every edge rounded and domes as conical, toroidal and spherical faces bounded by circles, arcs and tangent lines | **Working, in the command line and in the window (on by default).** Checked with OpenCASCADE on seven parts (a chamfered boss and a countersunk bore: 12 faces instead of 1,535; a boss with a rounded base and rim: 12 instead of 12,355; a dome; a plate with a rounded or chamfered top edge: 18 each; a box with every edge rounded: 26 faces instead of 9,062; a plate with every feature at once: 29) and by an independent reader of the files that integrates the volume; opened in Fusion by the maintainer with the sample parts: imported correctly |
| **Alignment (M4)**: parallel planes, axes parallel or perpendicular to the faces and to each other, axes on one line and equal radii made exact, never further than the noise of the numbers | **Working, in the command line and in the window (on by default).** Checked with OpenCASCADE on 14 parts, plain and turned about a skew axis and moved: the same faces and surfaces, valid solids, the worst departure from parallel or perpendicular from `1e-7` to `1e-12`; opened in Fusion by the maintainer with the models he tried |
| **Chamfers that meet at a miter, arcs and zigzag bores (M3.4)**: a cone that ends against a flat face along any straight edge, the arcs of flat faces as the start of the search, cylinders written as strips of zigzag triangles | **Working, in the command line and in the window (on by default).** Checked with OpenCASCADE on a clip with 0.2 mm chamfers all round and two C-shaped bores (2,092 triangles): 60 faces instead of 1,130, a valid solid whose volume is 1.2e-4 from the mesh's; the bore of a tall part meshed in strips of different kinds (zigzag triangles at the ends, flat facets between them) is one cylinder between two cones; opened in Fusion by the maintainer with the models he tried |
| **Free-form walls (M5.1)**: the walls of an outline that is a smooth curve but no circle, as a B-spline swept along a line, with B-spline edges | **Working, in the command line and in the window (on by default).** Checked with OpenCASCADE on an oval plate with an oval hole (4 faces since M5 step 3, 14 before; a valid solid whose volume is the true one of the ellipses to 2e-6) and by an independent reader that follows the curves and integrates the walls; all the earlier parts unchanged; opened in Fusion by the maintainer with the models he tried |
| **Miters as curves (M5.2)**: where a plane cuts a cone (the miter of two chamfers) the edge is the conic itself, a B-spline, not a chord of it | **Working, in the command line and in the window (on by default).** On the clip the uncertainty the file declares goes from 4.3e-3 mm to 6.8e-5 mm, and it is still a valid solid in OpenCASCADE; opened in Fusion by the maintainer with the models he tried |
| **Saddle curves of cylinders (M5 step 1)**: a cylinder that ends where another cylinder (not parallel) or a tilted plane cuts it, a hole drilled across a shaft, a branch on a pipe, a pin cut at an angle, stays a cylinder, and the curve is a closed B-spline edge (only closed curves; a cone, a sphere or a torus across a cylinder, open and overlapping cuts stay flat triangles) | **Working, in the command line and in the window (on by default).** Checked with OpenCASCADE on the parts `shaft` (749 faces before, 10 now), `tee` (1,103 to 6), `blind` (600 to 5), `slanted` (422 to 4) and `drilled` (1,311 to 5) of `scripts/make_parts.py`, and on the 14 earlier parts and the oval; **not yet opened in Fusion, and none of the maintainer's own files tried** |
| **Free-form walls from the outline of a flat face (M5 step 2)**: a wall that is a B-spline surface meshed with staggered nodes (facets that lean up to a degree: a squircle plate, a D, a tab with a curved end) is found by marching from the outline of a flat face and written with the profile of the wall as the edges of the face | **Working, in the command line and in the window (on by default).** Checked with OpenCASCADE on 44 parts in both modes (the volume of the walls from a fine tessellation); the edges are the profile of the wall (a deviation of nil); the nearest-point search of a B-spline is several times faster; **not yet opened in Fusion** |
| **Recognition on real meshes (M5 step 3)**: the slivers of a sphere that a fillet's facet takes in no longer break the cylinders round it, the bands of a corner meshed with six facets are found, and the free-form walls of an outline are looked for before the cylinders (an oval plate is 4 faces, as the original part) | **Working, in the command line and in the window (on by default).** Faces before and after, counted by the reviewers: a box with rounded edges meshed finely 32,377 to 26, a domed pin 31,807 to 29, the same box written with six digits 9,062 to 26, a coarse `combo` 69 to 29, the oval 14 to 4 (59 to 4 turned); the other 42 of the 44 parts unchanged (reported); **not yet opened in Fusion**; files rounded to five digits and meshes with noise still fail |
| **Text files with few digits**: an ASCII STL, an OBJ or a PLY written with six significant digits or four decimals is recognised with a tolerance that follows the digits (`precision.rs`, `Mesh::resolution`), kept when what it builds is at most 80% of the faces of the tolerance of an `f32` and no vertex lies farther than that tolerance (both are built: about 29% more time on a 204,000-triangle text file, nothing on a binary one); files with seven digits or more are unchanged, and a binary file whose numbers were rounded to a decimal step is read the same way (`precision::lattice_step`; the model A is not improved, on purpose); **a part far from its origin in an ASCII STL, a PLY or a 3MF is read about a round centre and moved back** (`position.rs`: the same faces wherever it sits, a rounded box as text 26 faces at (600, -250, 15) where it was 8,510; a binary STL and OBJ are not touched) | **Working.** Checked with OpenCASCADE on `%g` and `%.4f` files of the bracket, the combo and the shaft (17, 29 and 10 faces, as their binary twins) and of the squircle and the tab, and on seven parts damaged in every way; **no file from a real program tried**; it works from six significant digits or four decimals (17, 29, 10 and 26 faces for the bracket, the combo, the shaft and the rounded box), below that only the axis-aligned parts come out right (five digits: 48, 10,482, 10 and 9,042 faces); a file rounded more coarsely than a thousandth of the size of the model (the cap of the tolerance) stays flat triangles; a scan with noise is out of scope; **text with seven digits or fewer is a toss-up at a far place, and a binary STL at 1,000 mm still falls apart** (the turned dome and rounded box of the tests: 2,001 and 2,039 faces) |
| **Walls of real meshes**: the arcs of an outline and the short last facet of an arc as cylinders, arcs that end against planes that cut them obliquely (cylinders with B-spline edges), a countersink that cuts into the wall of a counterbore, the tip of a small oval ([walls-design.md](walls-design.md)) | **Working, in the command line and in the window (on by default).** model G 503 to 91 faces, model D 2,888 to 2,315, the model C 3,099 to 2,978; `tests/real_world.rs` keeps model G at 100 faces or less; checked with OpenCASCADE on those models, the 88 conversions of the regression give no difference; **not opened in Fusion**; model G's largest deviation is 5.0e-4 mm (7.2e-5 before) |
| **Chords**: a curved face whose boundary is no exact curve (a fillet that runs into a flat face that cuts it, into loose triangles or into a surface about another axis) ends along a chain of straight chords inside the declared uncertainty (a chord may be off by 1.5 times the sag of the facets, at most 2e-3 mm) | **Working, on by default (`StepOptions.chords`, no flag).** model F 8,716 to 5,390 faces (the file 7.1 to 4.0 MB), the model E 76,694 to 75,456, the model A 192,669 to 192,646; a file with chords keeps seven decimals in its positions (six made three thin triangles of the model E invalid in OpenCASCADE); checked with OpenCASCADE on model F, the model E and the model A; **not opened in Fusion** |
| **Inspection of the result**: a deviation map and a shape map in the 3D view with a legend, the list of the faces with the highlight of the selected one, and `--report FILE` (JSON or CSV, format version 1) on `convert` and `info`; what is shown is what is written (one analysis) | **Working in the command line** (tested: the same counts and deviation as the export, the report parsed back by a strict reader). **The maps, the legend, the highlight and the faces list were never seen on a screen** (laid out in memory in 17 languages; a second OpenGL shader never run). Design: [inspect-design.md](inspect-design.md) |
| **Batch conversion**: several files, folders and patterns in the command line, and a queue in the window; every model on its own (unit, repair, result), a table and exit codes, `--summary`, `--report-dir` | **Working in the command line, on Linux.** Checked with OpenCASCADE on a mixed folder of about twenty models in four formats, and 15 end-to-end tests. **The queue of the window was never run on a screen**; patterns typed in `cmd.exe` and PowerShell, case-insensitive disks and the hidden attribute of Windows were not tried. Design: [batch-design.md](batch-design.md) |
| **Deviation report (M4)**: the largest and the mean distance between the vertices of the STL and the result | **Working**: a line of the command line and of the result card of the window |
| Drag-and-drop window with the drop card, 3D preview (rotate, zoom, pan, fit, up axis), floating inspector, File and Settings menus (recent models, show in folder, surfaces), dark, light and PC look, saved settings | Working; run on Windows 11 by the maintainer: all the functions it had then work (the queue and the inspection were never run there) |
| Convert button with its save dialog, unit selector and overwrite confirmation in the window | Working; tried on Windows 11 |
| Queue for several models, selector Model/Deviation/Shapes with a legend, list of faces (in 17 languages) | Built and tested in memory; **never run on any system**; the translations are machine-made |
| Window in 17 languages, switched at once from Settings > Language (English by default) | Working; tried on Windows 11. The translations are machine-made and have not been reviewed by native speakers |
| **Help menu**: Help > Report a problem... and Send a request or feedback..., a card that writes a report (a description, the input and output type, the system, the version with its commit, technical details), previews it, copies it, opens the project's GitHub *new issue* page with the text in the address, and saves a zip with the model and the result if ticked; `scripts/collect_feedback.py` and the issue templates receive them. No networking in the program, no path or name in a report | Built and tested without a display (the card laid out in 17 languages and three sizes, the pure logic with its golden files, the collector with 37 tests); cross-reviewed twice. **Never seen on a screen on any system; nothing of GitHub tried** (the repository is private: the issue page is a 404 for everybody but the maintainer; a reviewer measured how GitHub treats a long address for a visitor who is signed out and read that it takes a `.zip` of up to 25 MB); the 61 texts are machine-made; the card's text field draws Japanese and Chinese beyond the embedded subsets as empty boxes (it says so). Design and hand test: [feedback-design.md](feedback-design.md); how to read the reports: [Building from source](building.md#collecting-the-reports-feedback) |
| **Model colour**: Settings > Model colour, a card with a colour square, a hue bar, a hex field and R G B fields, live, any colour, a way back to the default, remembered in `settings.txt` (`model_colour = #RRGGBB`); only the Model view uses it, Deviation, Shapes and the orange of surfaces seen from behind keep their colours | Built and tested in memory (the file, the menu, the card in 17 languages and three sizes; the plain shader draws each colour on Mesa); **never seen on a screen on any system**; the three texts are machine-made. Design and hand test: [model-colour-design.md](model-colour-design.md) |
| **Reset card**: Settings > Reset settings... asks in a card of the window (modal, dimmed area, Cancel and Escape change nothing, the keyboard starts on Cancel), in the look of the window and with no native message box (it looked like an old Windows box and needed `zenity` on Linux) | Built and tested in memory (13 tests; the card in 17 languages, two looks and three sizes; no new text); **never seen on a screen on any system**: the maintainer's remark of 2026-11-14 is answered and is to be tried again by hand |
| Windows | Supported target: the MSVC build is made and used on Windows 11 (window and command line) |
| Linux | Command line builds, passes its tests and runs. The window builds, lints and passes its portable tests (no display needed); **it has never been run with a display**. A script packs a tarball and has never been run to the end ([Linux study](linux-port-study.md)) |
| macOS | The window compiles and lints for Apple silicon and Intel; **it has never been run on a Mac**. A script makes the bundle and the zip: it was run to its end only with stand-ins for Apple's tools, never on a Mac ([macOS study](macos-port-study.md)) |

Speed (one thread): on the development server reading and checking a binary STL
with 2 million triangles (95 MB) takes about 0.7 s. Converting, measured on a
Windows 11 PC with the release build:

| Model (about 2 million triangles) | Time | Memory | STEP file |
|---|---|---|---|
| A slab, one huge flat face on top and bottom | 2.3 s | 275 MB | **6 faces, 5.7 KB** (1.3 GB with `--triangles`, 12 s) |
| A fine sphere, nothing bigger than two triangles is flat | 11.8 s | 534 MB | 1.0 GB (1.5 GB with `--triangles`, 14.7 s) |

A mesh that cannot be merged stays as large as before (about 500 bytes per
triangle); a part with large flat faces gets orders of magnitude smaller.
Looking for curved surfaces is an extra pass: on a sphere of 1.96 million triangles,
which has none, it took 26 s with `--shapes` against 14 s with `--planar`, and the
alignment of its 910 thousand unrelated flat faces adds 2 s (28 s by default); the
slab takes 3 s in every mode.

Known limits of the input: STL, OBJ and PLY files carry **no units** (3MF does), so sizes are
reported without one; free-form surfaces that are no extrusion are stored as flat triangles, so
they are only approximated; a text file rounded to few digits is recognised only down to a
thousandth of the size of the model, and a mesh with noise (a scan) has no exact surface to
recover; an OBJ and the `float`s of a binary PLY are read as `f32` (500000.123 gives 500000.13) and a binary STL is final, so a part
far from the origin has a coarse grid there (an ASCII STL, a PLY text and a 3MF are read about a centre since 2026-11-16); several objects in one 3MF or OBJ are refused (a slicer's plate is one such file); a cavity that
touches, crosses or overlaps another shell is refused (a hollow part is not); and a repaired model can still be wrong in the ways listed under "What it does not repair" in
[How it works](how-it-works.md#how-a-mesh-is-repaired) (a gap wider than the weld tolerance gives two solids, an
island of open triangles refuses the model).

## Not recognised yet, and what can go wrong

Found by the review of 2026-11-13, which converted parts the way a real exporter meshes them. **Tried** means that it was
run again with the current build for this page (the reviewer's own numbers, where different, are given); **reported**
means that only the reviewer ran it. These are gaps of the recognition: the file is still a valid solid (made of flat
triangles where nothing was found), except where the third item says otherwise.

1. **The mitre where two equal fillets meet is not recognised.** A block whose top edges are rounded (most blocks
   a CAD user draws) comes out as flat triangles. A box 50 x 60 x 10 with its four top edges rounded, radius 3, is
   **178 faces, all flat, instead of 10** (tried); two adjacent edges give 156 instead of 8 and three edges 199 (tried; tried again on
   2026-11-16 with the binary of the lead's gate, which has the chords: 178, 156 and, for three edges, 157).
   One edge, two opposite edges, the vertical edges and chamfers on any edges are recognised (tried: 7, 8, 10 and 10
   faces). Reported: 6 of 6 random parts with a rounded top edge and sharp vertical edges came out as 176 to 5,976
   faces. The probable cause is that the saddle-curve code takes closed loops only, and the mitre of two fillets is an
   open conic arc between two cylinders that ends on planes (reported). A CAD user meets it first: it is every block with
   a rounded top edge.
2. **A part far from the origin can collapse into thousands of flat faces, erratically.** The recognition has to
   tell flat from not flat with a tolerance that grows with the largest coordinate. The rounded box (40 x 30 x 20,
   radius 4) is 26 faces where it is, moved by 600 and moved by 2,000 (tried, all three axes), and **8,204 flat faces**
   moved by 1,000 (tried). The reviewer's own shifts gave 26 up to 600, 8,372 at 650, 26 at 2,000 to 3,000 and 8,125
   and 6,166 at 1,000 and 5,000; the pin with a dome fails from 600 (300 before step 3; reported). Probable cause (read,
   not proven): slivers merge into every facet. Nothing in the program moves a part: if a model is far from the origin,
   try it again moved near the origin (not tried on a real part). A mesh 1e6 mm from the origin is refused, and one at
   1e5 mm is valid (reported). **Better since 2026-11-16, not solved.** The limit for a small triangle follows the noise of the numbers and a facet with a sliver
   stays in its strip ([how it works](how-it-works.md#slivers-short-corners-and-the-order-of-the-search)); the tip of a small oval stays in
   its wall; and the readers of text numbers (an ASCII STL, a PLY, a 3MF) centre the part and move the faces back ([where a part
   sits](how-it-works.md#where-a-part-sits-text-files-are-read-about-a-centre), [the audit](3mf-audit.md), [the tolerance
   note](tolerance-design.md)). The position battery of the walls note has none of its 308 conversions (44 parts at 7 positions) that differs
   from the part at the origin, and with the 12 positions of the tolerance work only the `offset` part. **Tried again for this page** with
   the binary of the lead's gate: a turned dome and a turned rounded box as **binary STL** are 29 and 26 faces at 0, 100 to 900, 1,500,
   2,000 and 3,000 mm along x and **2,001 and 2,039 faces at 1,000 mm** (the dome 999 at 1,100 mm); as ASCII STL with nine digits they are
   29 and 26 at 0, 600, 1,000 and 2,000 mm; text with seven digits or fewer is a toss-up. On the real models the position moves the faces
   only through the tolerance (a larger tolerance, fewer faces, polygons made of curved facets: the model A -23% at +600 mm), and model G
   stayed at about 500 faces wherever it sat (it is 91 now, [the tolerance note](tolerance-design.md)).
3. **A noisy file can give an INVALID solid, because nothing checks the finished solid before it is written.** A text
   file with six digits that is also far from the origin can have a false free-form wall found in it: the bracket
   written as `%g` text and moved by (1000, -1300, 400) is 226 faces, 35 of them free-form, instead of 17 (tried: its
   solid is valid in OpenCASCADE). The reviewer's own file of this kind (253 faces, corner radii of 3.82 to 3.93 for 4.0,
   one flat face with six wires) was an **invalid solid in OpenCASCADE** (reported, not repeated). It can happen in the
   default mode and in `--shapes`; `--planar` and `--triangles` stay valid (reported). Of random six-digit text parts only 9 of 40
   came out exact at the default tessellation (22 of 40 at a medium one) against 26 of 40 as binary files (reported).
   There is no check of the B-rep (loops that cross, a radius against its neighbours, an uncertainty against the shortest
   edge) and no fall back to the flat faces; if a file does not open, convert it again with `--planar` (reported to stay
   valid).
4. **A torus whose minor radius is larger than its major radius** (a spindle: the corner of a part whose top edge is
   rounded by more than what is left of its rounded corner, corner 6 and top edge 4 for example) is written as a
   `TOROIDAL_SURFACE`, where AP214 has a `DEGENERATE_TOROIDAL_SURFACE` for it. OpenCASCADE accepts the file; **Fusion:
   unknown** (the reviewer of the conversion kept a file, `rc6-rt4.step`, to try there). Reported, not repeated.
5. **Two overlapping through holes lose both walls.** A plate 60 x 40 x 10 with two holes of radius 5 whose centres are
   8 mm apart is **206 flat faces instead of 8** (tried). Reported: a hole whose countersink breaks out of the edge of
   the plate is 583 faces instead of 15, and a pointed cone on a disc stays 48 triangles although a drill point is found.
6. **Very different sizes in one file.** A slab 1e6 wide with a 10 mm cube loses the cube silently (reported: only "18
   triangles with no area were removed" is said, exit code 0; at 1e5 it is refused). The smallest uncertainty written
   in a file is 1e-7 in its unit, so a part of about 1e-6 units is an invalid solid in OpenCASCADE. Reported.
7. **Not done at all:** the corner where three fillets meet when it is not a sphere (a random part with four such patches
   was 2,446 faces, reported), fillets of variable radius, several objects in one 3MF or OBJ (refused), snapping to angles
   other than 0 and 90 degrees, equal distances between faces, NURBS patches for organic shapes (the opt-in `convert --nurbs` writes the patches that
   fit, and the large models mostly stay triangles, the model B 98%: see slice C in `nurbs-design.md`).

What stays true: where nothing is found the triangles stay as flat faces, and the *Loose* column of a batch,
`--report` and the Shapes view of the window say how much was not recognised; the one silent loss known is the one of
item 6.

## Roadmap

| Milestone | Goal | State |
|---|---|---|
| **M0** | Project skeleton, STL reader, mesh validation, command line, minimal GUI | Done |
| **M0.5** | 3D preview of the loaded model (rotate, zoom, pan) | Done |
| **M1** | STEP export of the mesh as a solid of planar faces (each triangle becomes a face) | Done; imported correctly in Fusion |
| **M2** | Merge coplanar triangles into real planar faces with holes | Done; imported correctly in Fusion |
| **M3.1** | Recognise cylinders (holes, bores, bosses, fillets) | Done, in the command line and the window; imported correctly in Fusion |
| **M3.2** | Recognise cones, tori and spheres round circles (chamfers, fillets round circular edges, domes) | Done, in the command line and the window; imported correctly in Fusion |
| **M3.3** | Recognise rings that are only partly there (rounded corners, boxes with rounded edges) | Done, in the command line and the window; imported correctly in Fusion. **This closes M3** |
| **M4** | Regularise geometry (parallel, perpendicular, coaxial, equal radii) and report the deviation from the original mesh | Done, in the command line and the window; opened in Fusion by the maintainer with the models he tried |
| **M3.4** | Chamfers that meet at a miter (a cone that ends against a flat face along any straight edge), arcs of flat faces as seeds and cylinders of zigzag triangles: found from a real part, a clip | Done, in the command line and the window; opened in Fusion by the maintainer with the models he tried |
| **M5.1** | Free-form walls: an outline that is a smooth curve but no circle, as a B-spline swept along a line, with B-spline edges | Done, in the command line and the window; opened in Fusion by the maintainer with the models he tried |
| **M5.2** | The edge where a plane cuts a cone (the miter of two chamfers) as a B-spline through points of the conic | Done, in the command line and the window; opened in Fusion by the maintainer with the models he tried |
| **Mesh repair** | Repair a model that is not a closed solid after reading it (cracks, triangles with no area including the caps of a T-junction, turned and repeated triangles, holes, pieces that face inwards), and say what was done | Done, in the command line and the window; checked with OpenCASCADE, not tried in Fusion |
| **M5, step 1** | Cylinders cut by another cylinder or a tilted plane (a hole drilled across a shaft, a pin cut at an angle) as cylinders with closed B-spline edges | Done, in the command line and the window; checked with OpenCASCADE, not tried in Fusion |
| **3MF, OBJ, PLY** | Read 3MF, OBJ and PLY models as input formats, the three the maintainer chose in this order (one object per file for 3MF and OBJ; the unit a 3MF declares) | Done, in the command line and the window; checked with OpenCASCADE with files made by the project's scripts. **OBJ is on hold since 2026-11-16 and was never tried with a real file** (the maintainer's decision). The one real 3MF tried (Bambu Studio, 2026-11-14) was refused because it holds a void, not because of the format; it converts since 2026-11-16 (4 solids and 1 void), not tried again by the maintainer |
| **3MF from slicers** | Read what the slicers write: leave out the modifiers, support blockers and enforcers and the items that are not printable, count them, refuse a negative volume by name ([the audit](3mf-audit.md)) | Done on 2026-11-16 and merged; checked with 14 synthetic packages in the layouts of PrusaSlicer, Bambu Studio and OrcaSlicer, Cura and the production extension, and with the one real Bambu file. **Not checked against a real file:** PrusaSlicer, Cura and the parts of Bambu Studio and OrcaSlicer other than a normal part (the audit lists the files that would settle it) |
| **Position of text files** | Give the same faces wherever a part sits in an ASCII STL, a PLY text or a 3MF: read about a round centre, move the faces back | Done on 2026-11-16 and merged (`position.rs`); checked on test parts at far places, by a guard of `Brep::translate` and by OpenCASCADE on 20 conversions. Not done: a binary STL at 1,000 mm still falls apart (the turned dome and rounded box: 2,001 and 2,039 faces), text with seven digits or fewer is a toss-up, OBJ is untouched |
| **Linux and macOS** | The window on Linux (X11 and Wayland) and on macOS, with a tarball and a zip | Built, linted and tested through the portable parts; **never run on a desktop or a Mac**, the packages never made: the hand tests are in the [Linux](linux-port-study.md) and [macOS](macos-port-study.md) studies |
| **M5, step 2** | Free-form walls whose facets lean (a B-spline surface meshed with staggered nodes) found from the outline of a flat face, with the profile of the wall as the edges | Done, in the command line and the window; checked with OpenCASCADE on 44 parts, not tried in Fusion |
| **M5, step 3** | The recognition on real meshes: the slivers of a sphere, the bands of a corner with six facets, the free-form walls before the cylinders (the oval is 4 faces, a box with rounded edges meshed finely is 26 and not 32,377) | Done, in the command line and the window; checked with OpenCASCADE, not tried in Fusion |
| **Digits of text files** | Recognise the surfaces of a text file written with few digits (six significant digits, four decimals) with a tolerance that follows them, and close any combination of damage | Done; checked with OpenCASCADE with files made by the project's scripts, none from a real program yet; the binary lattice (a decimal step in the numbers of a binary file) was added on 2026-11-16 and recognises one test part, not the model A and not eight finely meshed parts rounded to a micrometre (five stay broken) |
| **Inspect** | Check the result in the tool: a deviation map, a shape map, a list of faces, `--report` | Done in the command line; **the window part was never seen on a screen** |
| **Batch** | Convert several files, folders and patterns in one command and in a queue in the window | Done in the command line; **the queue was never seen on a screen** |
| **Help menu** | Report a problem or send feedback from the window, and collect what comes in on GitHub | Done; tried by the maintainer on Windows on 2026-11-14 (the card works and the issue page opens); never seen on Linux or macOS, the repository is private |
| **Model colour** | The person chooses the colour of the model in Settings, and puts the default back | Done; tried by the maintainer on Windows on 2026-11-14 (it works, it is remembered and it resets); the confirmation of the reset looked like an old Windows box, and is a card of the window since 2026-11-16 (the next row); never seen on Linux or macOS |
| **Reset card** | Ask before Settings > Reset settings... forgets the settings, in a card of the window and not in a native message box | Done on 2026-11-16 (the maintainer's remark of 2026-11-14); built and tested in memory, **never seen on a screen**: to be tried again by hand on Windows |
| **Recognition on real models** | Recognise the surfaces of the seven real models kept in `samples/real-world/` (the facets of walls, fillets, bodies of revolution, holes and slots), and make the result the same wherever the part sits | In progress (2026-11-16). Done: model G 503 to 91 faces, model D 2,888 to 2,315, the model C 2,978, model F 8,693 to 5,390, the model E 76,637 to 75,456 (the walls of [walls-design.md](walls-design.md) and the chords), the sliver rule that follows the noise, the lattice, text files read about a centre, the table in [`samples/real-world/`](../samples/real-world/README.md). Left: only 5.5% (the model A) to 9.9% (the model E) of the triangles of the big models are in a real face: the fillet networks of the model E and model F need NURBS patches or the finder of surfaces from loose triangles (`fit.rs`, on by default since 2026-11-18: see [rounds-design.md](rounds-design.md)), the model A hull is organic and quantised to 1e-3 mm, a binary STL still falls apart at 1,000 mm, and model G's largest deviation is 5.0e-4 mm (7.2e-5 at first) |
| **Lighter STEP files** | Make the STEP file as light as possible without losing information: fewer bytes per face, other containers and encodings as options, B-spline patches for the free-form regions | In progress (2026-11-16). Done: the sink writer (files 0.9% to 7.6% smaller on the same faces), the chords (model F 7.3 to 4.0 MB, the model E 57 MB, the model A 147 MB), the `compact` variants (22% to 26% smaller, **the default since 2026-11-18**: Fusion opened them), the `fit` search as the default (model F 5,390 to 2,055 faces, 2026-11-18), the opt-in `convert --nurbs` with B-spline faces (Fusion opened them, 2026-11-18) and with B-spline curves for the edges where a flat face cuts a patch (2026-11-19); the tessellated and faceted forms studied and not built; **the `.stpZ` is closed** (Fusion does not open it, 2026-11-17). Left: a face still costs about 800 bytes; a file with B-spline curves was never opened in Fusion; slice C, so that the large models (model E, model B, model A) gain from `--nurbs` too ([nurbs-design.md](nurbs-design.md), measured: C1 about a day); `--nurbs` becoming the default is the maintainer's call ([the size of the STEP file](architecture.md#the-size-of-the-step-file)) |
| **Solids with voids** | Convert a solid with closed cavities (STEP `BREP_WITH_VOIDS`) and the pieces that lie inside them: the two real files that were refused (a Bambu Studio 3MF and a binary STL) | Done on 2026-11-16 in the core, the command line, the window and the Help report (the model C is 3 solids and 1 void, the model B 4 and 1; valid in OpenCASCADE, the model B's file of today not judged there yet). Fusion (2026-11-17): a hollow block opens as one body with the cavity; **the model C opens with two solids and its largest body as a surface body** (1,917 faces in the file, 1,916 in Fusion; Stitch does not help; valid in OpenCASCADE; a test model, not chased); left: the window never seen on a screen; a cavity that touches or crosses the wall needs a boolean operation and is refused ([voids-design.md](voids-design.md)) |
| **Update notice** | Help > "Check for updates" opens the Releases page of the repository in the browser; later a notice at start-up when a newer version exists (on by default, version and link only, no download or installation inside the program, can be switched off) | **Decided by the maintainer on 2026-11-16, not built.** The pre-release channel is undecided; it all starts when the repository becomes public, which he will do when a stable version converts STL to STEP with enough reliability, precision and lightness; the settings survive an update (a newer version only adds keys; see [Architecture](architecture.md#the-window)) |
| **M5, the rest** | Other surfaces that meet along curves that are no circle or line (a cone, a sphere or a torus across a cylinder, open and overlapping cuts), organic regions as NURBS patches | Idea; for the patches there is a study, a library (`nurbs/`) and an opt-in `convert --nurbs` ([nurbs-design.md](nurbs-design.md)) |

Later: the hand tests of the window on Windows (the queue and the inspection), Linux and macOS and,
once they are done, release builds of the Linux and macOS packages; real files from slicers, CAD
programs, scanners and mesh programs; the slice C of the B-spline patches (the large models); and, if the maintainer wants them, more input
formats ([the study of formats](input-formats-study.md) lists the candidates) and more output
formats. The input formats the maintainer chose, 3MF, OBJ and PLY, are all done; STEP stays the only
output.

### To try by hand on the Windows PC

The Windows levels of the [status](status.md) stay at 60% ("tests pass") until these are done: the tests last recorded
on the PC are the 179 of M2, and there were 895 at `6330180` and 1,075 passed and 15 ignored at `ac7335a` (the lead's gate of
2026-11-16), and the new functions were never run there. In this order:

1. **`cargo test --workspace`** (about two minutes): every test must pass (1,075 and 15 ignored at `ac7335a`). It is the first thing
   to run: it says whether the Windows-only code and the shared code agree.
2. Start the new `solidify-gui.exe` by a double click; then over a remote desktop session if there is one (the new
   start-up failure: a second start without multisampling, then an English message box that says why; before this it
   ended without a word).
3. Convert a model that needs a repair and read the result card (the notes scroll when the panel is short).
4. *Deviation* then *Shapes* on a model of about 200,000 triangles, a click on faces in the list, another model, *Close
   model*.
5. A queue: three files, a folder and a STEP file; choose the folder, *Convert all*, *Cancel*, *Show in folder*; while it
   runs Import and Open Recent are greyed, and **closing the window** during a conversion ends it within about three
   seconds and leaves no `.<name>.solidify-tmp` file next to the model.
6. Several files chosen at once in **File > Import**; `solidify-gui.exe C:/Models/part.stl`, then *Show in folder* (Explorer
   must select the file: the path is given with backslashes now).
7. 125% and 150% scaling at the smallest window (860 x 560); PC mode against the Windows theme.
8. The command line: `solidify.exe` on a folder (`-r`, `--only`, `--out-dir`, `--summary`, `--report-dir`) and `--report`,
   which were never run there.
9. In Fusion: the files of the newer functions (saddle curves, free-form walls from outlines, the oval as 4 faces, a repaired
   model, a text file with few digits, a 3MF, an OBJ and a PLY), and the file with a spindle torus that the reviewer of the
   conversion kept (`rc6-rt4.step`: written as `TOROIDAL_SURFACE` with the minor radius larger than the major one).
   Also the model A file (192,646 faces, 147 MB: expect it to open slowly; the point is that it opens and is one solid). **The kit
   that was handed over on 2026-11-16 was answered on 2026-11-17**: a solid with a void opens as one body with a cavity (the
   Model C is the exception: two solids and a surface body), the polyline files select and measure straight edges (a chamfer and a fillet
   work), a `.stpZ` does not open, and a trimmed B-spline face opens (with and without `PCURVE`s). **Still to open in Fusion**
   (they wait for the maintainer, in `fusion-test/` of the branch `rev`): the model G, model D and model F files with the `fit` default
   (`5-fit-default`), the model F with B-spline faces and curves (`6-m2-model-f-bspline`), and the model C as a sentinel at each milestone.
10. **Settings > Model colour**: the steps are at the end of [model-colour-design.md](model-colour-design.md) (the card, a live change while
    dragging, the hex field, Escape, the way back to the grey-blue, the line `model_colour = #...` in `%APPDATA%\Solidify\settings.txt`).
11. **Help > Report a problem...** and **Send a request or feedback...**: the steps are in section 9 of
    [feedback-design.md](feedback-design.md) (the preview and what is in it, Copy report, Save bundle... and the zip, the issue page signed in, then
    signed out with addresses of about 2,000, 4,500 and 5,900 bytes, a zip dragged into the text box, a Japanese IME, a path with spaces and accents
    in the model's folder, the system line on Windows 11).
12. **Settings > Reset settings...**: the card of the window that replaces the native message box (it should look like the app in both looks and
    in a few languages; Cancel and Escape close it and change nothing; the keyboard starts on Cancel, so a double Enter resets nothing; the
    confirm button puts the defaults back at once; a model dropped while the card is open is not taken; Tab and the arrows move between the two
    buttons and the focus has a ring).

13. **A hollow part in the window**: convert `model-c.stl` and `model-b.3mf` (and a folder of both in the queue): the card
    of the result should say "Solids: 3. Voids: 1." and "Solids: 4. Voids: 1." and a row of the queue "Done. Faces: n. Voids: 1. ...";
    a model without a cavity says nothing of voids. Never seen on a screen.
14. **A 3MF from a slicer with a helper part**: a PrusaSlicer or OrcaSlicer project with an object that has a modifier (and, in another file,
    a negative volume; in a third, an item marked not printable): the modifier must be left out with a notice that counts it, the negative
    volume refused by name, the item not printed left out. The files that would settle the audit are listed at the end of
    [the audit](3mf-audit.md#real-files-that-would-settle-it).

Before any release the packages must carry the notices of the third-party code (see below).

### Before any release: third-party notices

The macOS zip and the Linux tarball carry `LICENSE`, `NOTICE` and a short `README.txt`, and **no third-party notices** (the Windows
`.exe` has no packaging script yet). The binaries contain code and fonts under other licences, and those licences ask for their text to travel with the binary: the SIL
Open Font License of the embedded fonts (`crates/solidify-gui/assets/fonts/OFL-OpenSans.txt` and `OFL.txt`), the notices of
the fonts of `egui` (Ubuntu Light under the Ubuntu Font Licence, Hack under MIT and the Bitstream Vera licence, Noto Emoji
under the OFL, emoji-icon-font under MIT) and the notices of the crates linked into the program (MIT, Apache-2.0, BSD,
Zlib, ISC, Unicode, BSL-1.0: about 125 crates in the window for Windows, 150 for macOS and 170 for Linux; one,
`self_cell`, is Apache-2.0 or GPL-2.0 and is used under Apache-2.0). A `THIRD-PARTY-NOTICES.txt` in every archive is the
way. **Since 2026-11-17** the licence of the program is the GPL-3.0-or-later and `scripts/make_third_party_notices.py` writes that file
(461 KB for 224 crates by Cargo's count, which is more than the guess above), with the inventory and its verdicts in
[licensing.md](licensing.md); wiring the script into the two packaging scripts is not done, and no release has been made.
## Ideas collected from the review of 2026-11-13

What the reviewers proposed, by area and in the order of value they gave, with the rough size each of them gave (a day is a working
day of one developer). **Nothing here is decided or started** unless it says *done*; the maintainer chooses. The findings that are
faults and not ideas are in [Not recognised yet](#not-recognised-yet-and-what-can-go-wrong) and in the
[changelog](changelog.md#review-of-2026-11-13---what-a-second-team-checked-and-changed).

**The window** (Windows and Linux)

1. Start-up failure handling: a second start without multisampling and a message box (half a day): *done* in the second round.
2. Progress and a cancel button for a single conversion (1 to 2 days).
3. A script that checks both OpenGL programs on Mesa (1 hour): *done*, `scripts/check_shaders.py`.
4. Keyboard shortcuts Ctrl+O, Ctrl+E, Ctrl+W and F for Fit (3 to 4 hours).
5. "All supported models" in the Import filter, and the model name in the title bar (2 hours).
6. Say in the window when a drop cannot work (Wayland), and gather a dropped folder on a worker thread (3 hours).
7. "Save report" and "Copy report" next to Show in folder (4 to 6 hours).
8. Zoom of the whole window with Ctrl +/- (2 hours), then accessibility with AccessKit (1 day).
9. Remember the size of the window and the last folders (3 hours).
10. A measuring tool in the 3D view (2 to 3 days).
11. A system font as a fallback for Chinese and Japanese file names (half a day to 1 day).
12. One running instance that takes the files, a Windows file association and "Send to" (1 day).

**macOS and distribution**

1. A cold start from Finder that is safe: the saved patch (branch `macos-cold-start-dev`, `fbce4aa`, not merged) or `openURLs` on the delegate of
   `winit` (half a day to 1 day, with a Mac; high): apply it only if a Finder double click fails on the first Mac test.
2. A continuous-integration run on a `macos-14` runner of `package-macos.sh`, `--check-bundle`, `codesign --verify` and the tests (3 hours; high; the
   maintainer declined GitHub Actions for now).
3. GitHub Releases with one file per system (`solidify-<version>-<os>-<arch>.zip` or `.tar.gz`), a `.sha256`, a `SHA256SUMS` and the
   `THIRD-PARTY-NOTICES.txt` that must travel with the binary, pre-releases while it is unstable, the notes taken from the changelog, built by a
   workflow with a matrix (half a day to 1 day; high).
4. Command hints in the menus of a Mac, "Quit" instead of "Exit", and guard Cmd+W during a conversion (3 hours; low to medium).
5. One line on the standard error when an open-document event arrives (minutes).
6. A Homebrew cask in the project's own tap (2 to 3 hours); a signed `.dmg` (2 hours; low); a "new version" link instead of an updater (1 hour): **decided by the maintainer on 2026-11-16, not built** (see the row "Update notice"
   of the roadmap table: first Help > "Check for updates", which opens the Releases page and makes no network call, then a notice at
   start-up that is on by default, carries the version and a link and nothing else, and can be switched off in Settings; "skip this
   version" and the time of the last check would be remembered in `settings.txt`; the pre-release channel is undecided; it starts when
   the repository becomes public). A "portable mode" (a `settings.txt` next to the program wins) is not built (a few hours).
   Notarisation (99 USD a year and half a day; the script has the switches) was declined by the maintainer; the universal build stays.

**Readers and repair**

1. Several objects of a 3MF or OBJ: a slicer's plate is refused today (hours to 1 day for the first form). See the one line at the end.
2. Cavities as `BREP_WITH_VOIDS` instead of refusing a hollow part (2 to 3 days): *done* on 2026-11-16 (`nesting.rs`, [voids-design.md](voids-design.md)); two of the
   eight nesting patterns still export overlapping solids, by design, and the number of voids is not shown in the command line or the window yet.
3. Split the shells at non-manifold edges, so that an assembly of touching bodies in one STL is not refused (1 to 2 days).
4. Read OBJ and PLY as `f64` and move the origin before rounding to `f32` (1 day): *done* on 2026-11-16 for ASCII STL, PLY text and `double`s and 3MF
   (`position.rs`); OBJ is on hold and untouched, and a binary STL has no digits to read back (a turned dome as binary STL still falls apart at
   1,000 mm).
5. The digits of the numbers of a 3MF, and a tolerance estimated from the data below six digits (days).
6. Take out islands of open triangles and bridge gaps wider than the weld tolerance, with a notice (hours to 2 days).
7. New input formats: OFF (hours), glTF (3 to 4 days), Collada (2 to 3 days), AMF (2 to 3 days, obsolete), 3DS (1 to 2 days, legacy), VRML or X3D (3 to 5 days, low), STEP (low for this goal).
8. Mutation tests of the readers inside `cargo test` (1 day).

**The command line and the batch**

1. `--dry-run` (3 hours); a memory estimate from the number of triangles and not the size of the file (3 hours).
2. `info --json` and several inputs for `info` (4 hours).
3. Clean up on Ctrl-C and SIGTERM and cancel between files (half a day; needs `unsafe` or a dependency, which the lead declined: the sweep of
   stale temporary files older than 24 hours was done instead).
4. A progress line on the standard error for a terminal (3 hours).
5. `--opt=value`, `--`, options before the file, and shell completions (half a day).
6. `SOURCE_DATE_EPOCH` for a STEP file that is byte for byte the same (1 hour).
7. A no-clobber that cannot be raced (`hard_link` instead of check-then-rename; 3 hours).
8. `--watch` and a configuration file (low).

**The conversion**

1. The mitre where two equal fillets meet: open conic arcs between two cylinders (or a cylinder and a cone) that end on planes (days; the most common gap).
2. **Never write an invalid file**: check the finished B-rep (loops that do not cross, a radius against its neighbours, an uncertainty below the shortest edge),
   fall back to `--planar` or `--triangles`, try a second finer tolerance (the check alone: hours; with the fall back: 1 to 2 days).
3. Overlapping holes, keyholes and arcs that end at a concave line against another cylinder (days); then vertex blends, fillets of variable radius, pointed
   cones and poles of spheres, snapping to angles other than 0 and 90 degrees, equal distances between faces.
4. An honest deviation (the distance to the trimmed face), and `DEGENERATE_TOROIDAL_SURFACE` for a torus whose minor radius is the larger, after a test in
   Fusion (hours).
5. Align the axes of free-form walls, or relax `verify_step.py` for them (hours): *done* on the side of the script (`--aligned` judges them apart).

**The Help menu** (the reviewers of the report window, and the author's own list in [feedback-design.md](feedback-design.md#12-out-of-scope-proposals-with-their-cost))

1. The face report of the recognition in the bundle, so that the maintainer sees what the recogniser did without the model (hours): **only as an explicit
   tick, if at all**, because the report holds control points, areas and bounds, which is part of the geometry of the model.
2. Detect the link to the zip in the body of the issue, so that "model attached: yes" means that it is (hours), and warn when the cap of 1,000 issues is hit.
3. A system font as a last resort for what the embedded fonts lack (Chinese, Japanese, Arabic, Thai, Hindi; the card only warns today; days). *Done*: the exact
   hint (`has_glyph`), the *Clear text* link and the title in *Copy report*.
4. `solidify report` on the command line (1 to 2 days); a screenshot of the window in the bundle, as an opt-in (1 day).
5. Show what the model file carries (the header of an STL, the name in an ASCII STL, the title and designer of a 3MF) before it is attached, and offer to
   blank it (a day); a local deny-list of the user name, the home folder and the host name, to warn or redact and never to send (hours).
6. "Open the page with only the title and the block", the text copied for the person to paste, so that GitHub receives nothing until Submit (hours).
7. An "About Solidify" window and a "Project page" entry (small); `PRIVATE_EMAIL` for models that must not be public, if the maintainer gives an address.

**Several objects in one file.** Work on it has its own reference branch, `multi-obj-dev`, with two study notes and no code (see
[Git workflow](git-workflow.md#the-reference-branch-for-several-objects)); it is not part of `sw-dev`.

## How close to a native CAD file?

The goal is a STEP file that behaves in your CAD as if it had come out of the
original one, with the dimensions preserved. What each stage delivers:

| Stage | What the CAD sees | Dimensions |
|---|---|---|
| **M1** | A real solid, but every triangle is a separate flat face: thousands of faces on a curved part | Exact on flat faces. Curved surfaces stay as facets |
| **M2** | Flat areas become single faces, with their holes: a bracket's plates are plates. Curved areas are still facets | Exact on flat faces, to the precision of the numbers |
| **M3.1** | Holes, bores, bosses and fillets become true cylinders that can be selected, measured and edited | Exact radii and axes (see below) |
| **M3.2** | Chamfers, countersinks, fillets round circular edges and domes become true cones, tori and spheres | Exact radii, angles and axes |
| **M3.3** | Rounded corners and boxes with rounded edges too: every cylinder, cone, torus and sphere of a CAD part. What meets along a curve that is no circle or line (a hole drilled across a shaft) is still facets here; M5 step 1 below finds the curves of a cylinder | Exact radii, angles and axes |
| **M4** | Parallel, perpendicular, coaxial and equal-radius features snapped as in the original design, plus a report of the largest and the mean deviation from the STL | As designed: the numbers of the STL cannot tell the difference, and the report says how big it is |
| **M5.1** | The walls of an outline that is a smooth curve become single faces on a B-spline swept along a line | The curve through the corners of the mesh: closer to the true outline than the mesh itself |
| **M5.2** | The miter of two chamfers is the conic where the plane cuts the cone, a B-spline edge, not a chord | The curve lies on both surfaces: within the tolerance of the mesh |
| **M5 step 1** | A cylinder that another cylinder or a tilted plane cuts keeps its faces, and the curve (a saddle, an ellipse) is a closed B-spline edge shared by the two faces | The curve is moved onto both surfaces; how far it is from them goes into the uncertainty the file declares |
| **M5 step 2** | A wall that is a B-spline surface meshed with staggered nodes becomes a free-form face too, found from the outline of a flat face, and its edges are the profile of the wall | The edge is the profile of the wall: they agree to the last digit; the corners of the mesh lie on it |
| **M5 step 3** (today) | The same surfaces from meshes that a real exporter writes: finer or coarser, with the slivers of a sphere in them, or an ellipse as a wall and not as arcs of cylinders | As before: nothing new is written, it is found where it was lost |
| **Voids** (2026-11-16) | A hollow part is one solid with a void (`BREP_WITH_VOIDS`), and a part lying in its cavity is a solid of its own: the cavity can be sectioned and measured as a cavity, and the volume is the material's | As for the other faces: the cavity is recognised like any shell; checked in OpenCASCADE, not yet opened in Fusion |
| **Walls and chords** (2026-11-16) | The arcs and flats of a real outline are cylinders, an arc that ends against an oblique plane keeps its cylinder with B-spline edges, a countersink in the wall of a counterbore is a cone and a cylinder, and a fillet that ends against a plane that cuts it or against loose triangles keeps its surface and ends along chords | The surfaces are the exact ones; a chord is within the declared uncertainty of the surfaces it bounds (1.5 times the sag of the facets, at most 2e-3 mm); not yet opened in Fusion |
| **M5**, the rest | Free-form surfaces as NURBS patches | Approximate, within a stated tolerance |

Why exact dimensions are realistic: a mesh exported from a CAD system has its
vertices **on** the true surface, and only the triangles are chords between
them. Fitting a cylinder or a plane through those vertices therefore recovers
the true radius or position, to the precision of the STL (about 7 significant
digits), not merely to the tolerance of the tessellation. Solidify already
exports coordinates as the shortest decimal that identifies each stored number,
so a value designed as `25.4` is written as `25.4`.

Limits to know:

- **STEP carries geometry, not feature history.** A STEP exported from the
  original CAD has no sketches or timeline either: what you get is a solid with
  exact faces, edited directly (push/pull, fillets, holes). That is the sense in
  which the result can behave like the original.
- STL stores numbers with about 7 significant digits and **no unit** (OBJ and PLY have none either;
  3MF declares one, which is kept, never scaled).
- A model that is repaired is closed with flat triangles between the corners of each hole:
  that is a guess at the surface, and the note says how many holes were closed.
- Features smaller than the triangles that describe them cannot be recovered,
  and meshes from scans or heavy decimation have no exact surface to recover.
- Free-form surfaces can only be approximated.
