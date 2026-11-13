# What is supported, and the roadmap

Part of the [openSTL documentation](../README.md#documentation).

## What is supported

| Area | Status |
|---|---|
| Read STL, binary and ASCII (format detected automatically) | Working |
| Mesh check: watertightness, holes, flipped triangles, non-manifold edges, degenerate triangles, shells, area, volume | Working |
| Command line (`info`, `convert` with `--unit`, `--overwrite`, `--shapes`, `--planar` and `--triangles`) | Working |
| **STEP export**: a closed mesh becomes a solid, units mm/cm/m/in (AP214) | **Working.** Checked with OpenCASCADE and a strict STEP parser; opened in Autodesk Fusion by the maintainer with models of their own: imported correctly |
| **Planar faces (M2)**: coplanar triangles merged into faces with holes, straight shared edges, exact corners | **Working.** Checked with OpenCASCADE on CAD-like parts (valid, same volume and area, the flat faces of the original found again); opened in Fusion by the maintainer with models of their own: imported correctly |
| **Cylinders (M3.1)**: holes, bores, bosses and fillets as cylindrical faces bounded by circles, arcs and tangent lines, with round radii and axes; other curved areas stay as triangles | **Working, in the command line and in the window (on by default).** Checked with OpenCASCADE on CAD-like parts (valid, same volume and area, the radii and axes of the original found again, also on a part turned about a skew axis); opened in Fusion by the maintainer with the sample parts: imported correctly. The command line and the window do it by default |
| **Cones, tori and spheres (M3.2, M3.3)**: chamfers, countersinks, rounded rims, fillets round circular edges, rounded corners, boxes with every edge rounded and domes as conical, toroidal and spherical faces bounded by circles, arcs and tangent lines | **Working, in the command line and in the window (on by default).** Checked with OpenCASCADE on seven parts (a chamfered boss and a countersunk bore: 12 faces instead of 1,535; a boss with a rounded base and rim: 12 instead of 12,355; a dome; a plate with a rounded or chamfered top edge: 18 each; a box with every edge rounded: 26 faces instead of 9,062; a plate with every feature at once: 29) and by an independent reader of the files that integrates the volume; opened in Fusion by the maintainer with the sample parts: imported correctly |
| **Alignment (M4)**: parallel planes, axes parallel or perpendicular to the faces and to each other, axes on one line and equal radii made exact, never further than the noise of the numbers | **Working, in the command line and in the window (on by default).** Checked with OpenCASCADE on 14 parts, plain and turned about a skew axis and moved: the same faces and surfaces, valid solids, the worst departure from parallel or perpendicular from `1e-7` to `1e-12`; not yet opened in Fusion |
| **Chamfers that meet at a miter, arcs and zigzag bores (M3.4)**: a cone that ends against a flat face along any straight edge, the arcs of flat faces as the start of the search, cylinders written as strips of zigzag triangles | **Working, in the command line and in the window (on by default).** Checked with OpenCASCADE on a clip with 0.2 mm chamfers all round and two C-shaped bores (2,092 triangles): 60 faces instead of 1,130, a valid solid whose volume is 1.2e-4 from the mesh's; the bore of a tall part meshed in strips of different kinds (zigzag triangles at the ends, flat facets between them) is one cylinder between two cones; not yet opened in Fusion |
| **Free-form walls (M5.1)**: the walls of an outline that is a smooth curve but no circle, as a B-spline swept along a line, with B-spline edges | **Working, in the command line and in the window (on by default).** Checked with OpenCASCADE on an oval plate with an oval hole (a valid solid whose volume is the true one of the ellipses to 2e-6) and by an independent reader that follows the curves and integrates the walls; all the earlier parts unchanged; not yet opened in Fusion |
| **Miters as curves (M5.2)**: where a plane cuts a cone (the miter of two chamfers) the edge is the conic itself, a B-spline, not a chord of it | **Working, in the command line and in the window (on by default).** On the clip the uncertainty the file declares goes from 4.3e-3 mm to 6.8e-5 mm, and it is still a valid solid in OpenCASCADE; not yet opened in Fusion |
| **Deviation report (M4)**: the largest and the mean distance between the vertices of the STL and the result | **Working**: a line of the command line and of the result card of the window |
| Drag-and-drop window with the drop card, 3D preview (rotate, zoom, pan, fit, up axis), floating inspector, File and Settings menus (recent models, show in folder, surfaces), dark, light and PC look, saved settings | Working; tried on Windows 11 with earlier builds of this design. The menus, PC mode, the saved settings file, recent models, Show in folder, the choice of surfaces in the window and the Charcoal blue logo and colours have so far only been drawn without a display (tests and pictures) |
| Convert button with its save dialog, unit selector and overwrite confirmation in the window | Working; tried on Windows 11 |
| Window in 17 languages, switched at once from Settings > Language (English by default) | Working; tried on Windows 11. The translations are machine-made and have not been reviewed by native speakers |
| Windows | Supported target: the MSVC build is made and tested on Windows 11 |
| Linux | Command line builds, passes its tests and runs; GUI not yet |
| macOS | Not tested yet |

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

Known limits of the input: STL files carry **no units**, so sizes are reported
without one; free-form surfaces are stored as flat triangles, so they are only
approximated.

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
| **M4** | Regularise geometry (parallel, perpendicular, coaxial, equal radii) and report the deviation from the original mesh | Done, in the command line and the window; to be tried in Fusion |
| **M3.4** | Chamfers that meet at a miter (a cone that ends against a flat face along any straight edge), arcs of flat faces as seeds and cylinders of zigzag triangles: found from a real part, a clip | Done, in the command line and the window; to be tried in Fusion |
| **M5.1** | Free-form walls: an outline that is a smooth curve but no circle, as a B-spline swept along a line, with B-spline edges | Done, in the command line and the window; to be tried in Fusion |
| **M5.2** | The edge where a plane cuts a cone (the miter of two chamfers) as a B-spline through points of the conic | Done, in the command line and the window; to be tried in Fusion |
| **M5** | The rest: other surfaces that meet along curves that are no circle or line (a hole drilled across a shaft), organic regions as NURBS patches | Idea |

Later: Linux and macOS builds, more input formats (OBJ, 3MF, PLY) and more
output formats.

## How close to a native CAD file?

The goal is a STEP file that behaves in your CAD as if it had come out of the
original one, with the dimensions preserved. What each stage delivers:

| Stage | What the CAD sees | Dimensions |
|---|---|---|
| **M1** | A real solid, but every triangle is a separate flat face: thousands of faces on a curved part | Exact on flat faces. Curved surfaces stay as facets |
| **M2** | Flat areas become single faces, with their holes: a bracket's plates are plates. Curved areas are still facets | Exact on flat faces, to the precision of the numbers |
| **M3.1** | Holes, bores, bosses and fillets become true cylinders that can be selected, measured and edited | Exact radii and axes (see below) |
| **M3.2** | Chamfers, countersinks, fillets round circular edges and domes become true cones, tori and spheres | Exact radii, angles and axes |
| **M3.3** | Rounded corners and boxes with rounded edges too: every cylinder, cone, torus and sphere of a CAD part. What meets along a curve that is no circle or line (a hole drilled across a shaft) is still facets | Exact radii, angles and axes |
| **M4** (today) | Parallel, perpendicular, coaxial and equal-radius features snapped as in the original design, plus a report of the largest and the mean deviation from the STL | As designed: the numbers of the STL cannot tell the difference, and the report says how big it is |
| **M5.1** (today) | The walls of an outline that is a smooth curve become single faces on a B-spline swept along a line | The curve through the corners of the mesh: closer to the true outline than the mesh itself |
| **M5** | Free-form surfaces as NURBS patches | Approximate, within a stated tolerance |

Why exact dimensions are realistic: a mesh exported from a CAD system has its
vertices **on** the true surface, and only the triangles are chords between
them. Fitting a cylinder or a plane through those vertices therefore recovers
the true radius or position, to the precision of the STL (about 7 significant
digits), not merely to the tolerance of the tessellation. openSTL already
exports coordinates as the shortest decimal that identifies each stored number,
so a value designed as `25.4` is written as `25.4`.

Limits to know:

- **STEP carries geometry, not feature history.** A STEP exported from the
  original CAD has no sketches or timeline either: what you get is a solid with
  exact faces, edited directly (push/pull, fillets, holes). That is the sense in
  which the result can behave like the original.
- STL stores numbers with about 7 significant digits and **no unit**.
- Features smaller than the triangles that describe them cannot be recovered,
  and meshes from scans or heavy decimation have no exact surface to recover.
- Free-form surfaces can only be approximated.
