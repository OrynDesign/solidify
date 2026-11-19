# NURBS patches: can free-form regions become B-spline faces?

Design note (2026-11-16, branch `nurbs-dev`), written after the feasibility study and before any
code: the question, what was measured, the method that worked, its limits and the plan with its
price. **What is built:** slice A of the plan below, the library `solidify_core::nurbs` (`crates/solidify-core/src/nurbs/`: the
surface, the fit, the parametrisation, the check in both directions, the study of a patch and the survey of the free-form
regions), merged into `sw-dev` as `74f7e8b`. **Slice B, the writing side, was built on 2026-11-18** (`bspline-write-dev`, the
last section of this note): `Surface::Nurbs` in `brep.rs`, the entity in the STEP file, the evaluator and the checks in the independent
reader, and an opt-in `solidify convert --nurbs[=TOL]` that replaces the patches of the survey by faces on B-spline surfaces with the
straight mesh edges as their boundary. The maintainer's Fusion test of 2026-11-17 said yes to a face of this kind (one solid, the right
volume, with and without parameter-space curves, non-rational and rational), and on 2026-11-18 the six files of milestone M1 that Solidify wrote
(the plate, the model F and the model D, each plain and with `--nurbs`) opened as one solid each, editable, with chamfers and extrusions working;
**no file with B-spline curves for the edges (2026-11-19) was opened in Fusion yet**. **Not built:** `PCURVE`s, rational surfaces, the layout of big components (slice C). "Slice A2" says what the library gained after that
(edges that follow the surface, smoother fits, a surface that follows the chords that stay), how they are wired into the writer (the edge where a flat face cuts a patch is a B-spline curve in the file, 2026-11-19),
what the writer does to the seven real models, and what slice C should be, measured. The rest of this note, up to the last two sections, is the study as it was written, before any code. The prototype was Python with numpy and OpenCASCADE and is not in
the repository; every number below was measured with it, on the real models of
`samples/real-world/` (through a dump of the recognition of `sw-dev` 98472b7: the faces by kind and
the owner of every triangle) and on one synthetic part whose true surface is known.

## The question

Every triangle that no recogniser takes is a face of its own in the STEP file (about 850 bytes
each), so a smooth region of 150,000 triangles costs 130 MB. A CAD would hold such a region as a
few trimmed B-spline surface faces. If a smooth patch of thousands of triangles can become one
trimmed `B_SPLINE_SURFACE_WITH_KNOTS` face within a stated deviation, the file shrinks by one to two
orders of magnitude and the surface is a real face again (a fillet, a shell or a hole can be
applied at its edges, which no heap of triangles allows). The price is that the fit is an
approximation: the file stops being a lossless image of the mesh. This note says by how much, what
it takes, and what it is worth on the models the maintainer uses.

## What is free-form, and how much it is worth

"Free-form candidates" are the leftover triangles and the planar faces of at most 12 triangles (the
facets of a curved surface that the planar recogniser took by accident: 21,426 two-triangle faces
in the model A alone). They are 97 to 100% of the faces of every model, so the question is how many
of them are really analytic. Team 1's answer so far (Indigo's lists, tolerance 2e-3, and 5e-4 for
model F; they will move as the recognisers improve):

| model (file) | triangles | analytic fits leave | canal fillets (axes wander) | so free-form is about |
|---|---|---|---|---|
| Model G (503 faces) | 1,578 | 33 triangles (2.1%) | none | 2% |
| Model D (2,888 faces, 2.3 MB) | 7,466 | 329 (4.4%, 42 patches, largest 41) | none (its tori are coaxial) | 4% |
| model F (8,693 faces, 7.3 MB) | 13,918 | 1,414 (10.2%, 46 patches, largest 372) | 2 chains, 2,142 triangles, 2,457 in all | 26-28% of the triangles, about a third of the faces |
| model E (76,637 faces, 58.8 MB) | 92,898 | 6,539 (7.0%, 554 patches, largest 354) | up to 13,851 triangles (upper bound: some chains are networks) | up to 22% |
| Model C | 11,256 | (not run: refused today; a mechanical mount, planar walls and round holes) | | |
| model A (192,669 faces, 150 MB) | 225,154 | the hull: one smooth component of 156,858 triangles | | 70% of the triangles |
| Model B (refused today) | 155,622 | sculpted blobs, four pieces of 34,000 to 43,000 triangles | | about all |

A *canal fillet* is a ball of constant radius rolling along a spine that is no circle (a fillet
along a curved edge): Indigo's tori of equal minor radius whose axes wander. It is what a CAD
writes as a B-spline surface, and the natural first customer: chains of 300 to 1,800 triangles on
areas of 0.3 to 14 mm2. On the four mechanical models B-spline patches could take 2 to 28% of the
faces and about as much of the bytes (model F: about 2.2 MB of 7.3). **The big payoff, one to
two orders of magnitude, is on the organic models** (the model A hull, the model B).

## The method

### A smooth component is not a patch

A tensor-product B-spline surface covers a square of parameters; the face is that surface trimmed
by a loop. The smooth components of a mesh (neighbours differ by less than 35 degrees) are
discs when small. The model A hull is one component of 156,858 triangles (3,627 mm2) with 51 holes
once planar faces of up to 12 triangles are counted in (525 if only the two-triangle ones are:
every tiny flat facet is a hole). A genus-0 surface with b holes is a disc with b-1 holes, so no
cut is needed for the topology, but one parametrisation of 150,000 triangles is hopelessly
distorted: the component has to be cut into patches of a few thousand triangles. The cut edges
have no meaning in the CAD; they are the price of the approach.

### Parametrisation

Least-squares conformal maps (LSCM), free boundary, the two farthest boundary vertices pinned, a
matrix-free conjugate gradient on the normal equations, then a rotation to the principal axes of
the parameter points. Measured against the alternatives on an 876-triangle piece of model F (a
0.25 mm hole chamfer: a surface of revolution, used here as a test patch):

| parametrisation | control points for 1e-3 | for 1e-4 |
|---|---|---|
| projection on the best plane | 400 reach only 1.3e-2 (a steep wall is foreshortened) | |
| harmonic (mean-value Tutte) on a circle | 196 | 784 (8e-5) |
| **LSCM** | 110 | 240 (4.7e-5) |

On a patch that is a **height field over a plane** the projection is as good as LSCM and needs no
solver: the two canal fillets of model F (normals within 47 degrees of the plane normal, no fold)
take 196 and 192 control points for 1e-3 with the projection against 196 and 110 with LSCM, and 441
and 288 against 378 and 288 for 2e-4.

LSCM has no folded triangle on the small discs; on the 52-patch layout of the model A 13 patches
had some (269 of 156,858 triangles), mostly patches with holes or concave outlines (6 of the 13 were plain discs). A patch that
folds has to be split or given up: the construction already demotes what it cannot build.

### The fit

A bicubic B-spline by least squares on the vertices, a small fairness term (second differences of
the control net), **knots inserted where the error is largest** (the span holding the most error,
in u or in v, until the largest vertex distance is below the tolerance) and the parameters
corrected by foot-point projection (Gauss-Newton, three rounds) with the fit repeated. A vertex
touches 16 control points, so the normal equations are banded; the prototype solved them dense
up to 2,900 control points; the Rust version needs a banded Cholesky and nothing else.

Control points needed, vertices to surface (maximum distance), clean data (a control point is
about 92 bytes in the file, a triangle face about 850):

| patch | triangles / vertices | tolerance | control points | per vertex |
|---|---|---|---|---|
| model F tab rim | 1,708 / 922 | 1e-3 | 168 | 0.18 |
| | | 1e-4 | 672 | 0.73 |
| | | 2e-5 | 1,204 | 1.3 |
| model F canal fillet, chain 1 (with a little more) | 1,543 / 825 | 1e-3 (3.9e-4 reached) | 196 | 0.24 |
| | | 2e-4 (1.7e-4) | 378 | 0.46 |
| | | 5e-5 | 768 | 0.93 |
| model F canal fillet, chain 2 | 1,472 / 795 | 1e-3 (9.5e-4) | 110 | 0.14 |
| | | 2e-4 (1.3e-4) | 288 | 0.36 |
| synthetic bump (a CAD tessellation) | 1,653 / 854 | 1e-3 | 288 | 0.34 |
| | | 1e-4 | 1,024 | 1.2 |

At 0.2 control points per vertex the 1,543 triangles of canal chain 1 (1,266 faces, 1.08 MB) are
196 control points (18 KB) and a boundary loop of 105 edges (25 KB): 25 times smaller.

### The quantised model A

**Every coordinate of `model-a.stl` is a multiple of 0.001 mm** (100.00% of the f32 values; every
other sample 0.1 to 6%). Its vertices are noisy samples of the true surface: +-5e-4 per coordinate,
2.9e-4 rms normal to the surface, 8.7e-4 at worst. No smooth fit can honestly go below that: the
residuals of a fit are speckle, not structure, and the error of a 5,500-triangle piece stops
falling at 6.5e-4 with one control point per vertex. A tolerance of 1e-3 to 2e-3 is the resolution
of this file (the planar tolerance of 2e-5 can never hold on its tilted faces: a finding for the
recognition, reported to Team 1).

Two layouts of the hull component (156,858 triangles) were cut into patches, each patch
parametrised by LSCM and fitted adaptively at 2e-3 (at most 1,600 control points):

| layout | patches | control points | per triangle | tolerance reached | folds | prototype time |
|---|---|---|---|---|---|---|
| by size (breadth-first growth from farthest-point seeds, about 3,000 triangles each) | 52 (35 discs, 17 with holes) | 38,482 | 0.245 | 37 of 52 (worst 1.4e-2) | 13 patches | 22 s + 162 s |
| **by shape** (farthest-point seeds and Voronoi growth in a metric where crossing a bend costs its dihedral angle in degrees on top of the hop; radius 45) | 351 (324 discs, 27 with holes; median 315 triangles) | **21,107** | **0.135** | **351 of 351** (median of the largest vertex distance 1.3e-3, worst 2.0e-3) | none | 172 s + 51 s |

The layout by shape is the one to build: small patches of limited bend are parametrised without folds,
all reach the tolerance, and they need half the control points. At 92 bytes a control point the
surfaces are 1.9 MB; the 11,900 cuts between the 351 patches (27,119 edge uses by the patches, less
the 3,290 edges of the hull's 51 outlines, halved) are chains of mesh edges at 230 bytes each,
2.7 MB, less as B-spline edges. The hull, 128 MB of triangle faces today, becomes about 4.7 MB, **a
factor of 27** (about 3 MB with B-spline cuts); the whole file, 150 MB, about 10 MB, because the
chimney and the cabin are smooth components of 14,000 to 16,000 triangles too. A single patch for
the whole skin does not work: the height-field parametrisation (angle about the vertical axis,
height) has no fold over 72,586 triangles, but 3,364 control points leave a maximum error of 0.65 mm.

### The model B

Clean data (nine digits) but a surface that is rough at 1e-3 to 3e-3: the error of a 300-triangle
piece falls to 5e-3 with 25 control points and then stalls (4e-3 with 64, 2.5e-3 with 144; a second
piece 1.3e-3 with 100 and no better with 144). The largest shell (42,630 triangles, about 36 MB of
triangle faces) cut into 60 patches by shape (radius 150, median 637 triangles, all discs, no fold):

| tolerance | control points | per triangle | reached | file (surfaces + cuts) |
|---|---|---|---|---|
| 1e-3 | 41,965 | 0.98 | 57 of 60 (worst 3.1e-3) | 3.9 + 0.6 = 4.5 MB (8 times smaller) |
| 3e-3 | 26,150 | 0.61 | 59 of 60 (worst 3.1e-3) | 2.4 + 0.6 = 3.0 MB (12 times smaller) |

Smaller patches (radius 45: 311 patches of median 129 triangles) needed 0.83 control points per
triangle at 1e-3. The refinement of the prototype is naive (the largest error decides, whole rows
and columns are refined), so these are upper bounds; the point is that a sculpted mesh is far from
the 0.1 control points per triangle of a CAD tessellation, and that a tolerance matched to the
mesh's own roughness is the knob that matters.

### Both directions

The distance from the mesh **vertices** to the surface is what the program reports and what the fit
controls. The others need care:

- The flat facets of a CAD tessellation cut inside (or outside) the true surface by their
  sagitta. On the synthetic part meshed at a deflection of 0.02 mm the facets are up to 1.9e-2
  from the true surface (mean 3e-3) while the vertices are 4e-7 from it. The fitted surface, which
  follows the vertices, is closer to the true surface than the mesh is: median 1.2e-4, 99th
  percentile 9e-4 at a vertex tolerance of 1e-3. Its top face has an area of 1210.7825 mm2 against
  the true 1210.7784 (3e-6); the facets, 1210.7869.
- On a coarse mesh that is what "lost" means: the facets of the model F rim are up to 3 mm long
  and the surface is up to 0.08 mm from them (the 1,450 of its 1,708 triangles with edges under
  0.3 mm are within 3.3e-3). The surface is the smooth shape through the vertices; the mesh's own
  chord error is not in it.
- **Between sparse vertices a least-squares surface can wander.** On the synthetic part 5 of 9,918
  samples were 0.02 to 0.44 mm from the true surface (the median is 1.2e-4), all in long thin triangles along the outline.
  Samples taken on the facets do not help (they sit on the chord, not on the surface: 2,500
  control points and a worse fit), and adding the mesh points where the surface leaves the
  facets made it worse. The surface has to be controlled at its outline (fit the outline as a
  curve first and constrain the surface to it, or stiffen the fairness there); a check in both
  directions on a dense sample, with a demotion when it fails, is part of the method.

### The boundary

The face is trimmed by the outline of the patch, today a chain of straight mesh edges that are
also the edges of the neighbours. The chord is **not on the fitted surface** where the mesh is
coarse. Measured on the model F rim (134 boundary edges; OpenCASCADE reads the face as written):

- chords kept: a valid solid; 6 chords of 2 to 3 mm are 0.02 to 0.12 mm from the surface and
  OpenCASCADE raises the tolerance of those edges to 0.12 mm;
- the 65 edges that are more than 2e-4 from the surface and meet a plane at more than 10 degrees
  replaced by the curve where the plane cuts the surface (nine points moved onto both by
  Gauss-Newton, a cubic B-spline through them): a valid solid, and the largest tolerance falls
  to 2.6e-2, that of the chords where the surface is **nearly tangent to the plane** (2 to 3
  degrees, kept as chords: the intersection of two surfaces that touch is ill-conditioned, and the
  mesh says little about the true rim between two vertices 3 mm apart);
- on the synthetic part (creases of 90 degrees) all 53 edges were curves and the largest tolerance
  after reading was 3.8e-3 for a fit of 1e-3 (1.2e-2 for a fit of 1e-4, whose surface leaves the
  vertices between them).

The file must declare an uncertainty that covers the edges: the program's rule (4 times the largest
distance) gives 4e-3 to 8e-3 mm for fits of 1e-3 to 2e-3. A shared edge between two patches of a cut is
a curve through the vertices of the cut: both surfaces pass within their tolerance of it, so the
shell closes within twice the tolerance (an edge tolerance, not a crack).

### The STEP entity

`B_SPLINE_SURFACE_WITH_KNOTS('',3,3,((#p,..),..),.UNSPECIFIED.,.F.,.F.,.F.,(4,1,..,4),(4,1,..,4),
(0.,..,1.),(0.,..,1.),.UNSPECIFIED.)` as the surface of an `ADVANCED_FACE` whose loops are the
existing edge loops; no rational surface was needed; no `PCURVE`s (the edges are 3D curves only,
like every edge the program writes). The files parse with a strict Part 21 reader and
OpenCASCADE reads them: `BRepCheck_Analyzer` valid, one B-spline face, volume and area from the
adaptive integrator. The 925 faces of the model F rim (0.88 MB) become 168 control points and a loop
of 134 edges: the file goes from 7.62 to 6.74 MB; the synthetic bump from 1.33 MB to 0.27 MB.

## What the maintainer should be told

- The surfaces are an **approximation**: the vertices of the STL are within the declared tolerance of
  the surface (the `Deviation:` line), the flat facets between them become a smooth surface through
  them, so the volume and the area change by the sagitta of the facets times the area (on the
  synthetic plate, volume 3,943.0 against 3,942.2 mm3 (0.02%) and area 2,846.11 against 2,846.25 mm2
  (0.005%), both from OpenCASCADE's adaptive integrator).
- The edge between a patch and its neighbours becomes a curve and the file's uncertainty goes from
  2e-5 to 4e-3 or 8e-3 mm for the model A (4 times a fit of 1e-3 or 2e-3).
- Edges of cuts inside a smooth region are artefacts of the method, not features.
- **Fusion, answered (2026-11-17 and 2026-11-18).** A trimmed B-spline face whose edges are 3D curves
  without pcurves, and edges that are only tolerant to 1e-3, were new; the free-form walls of M5 were
  exact. The maintainer's kit of 2026-11-17 (hand-made faces, with and without `PCURVE`, non-rational and rational) opened as one
  solid with the right volume, and on 2026-11-18 the six files that Solidify wrote opened as one solid each, editable, with chamfers
  and extrusions working. Files with B-spline *curves* for the edges (2026-11-19) wait for his test.

## Plan, effort and risk

A split that follows the risk, each slice ending where the numbers decide the next:

| slice | what | hours | owner | the numbers that decide |
|---|---|---|---|---|
| A | `nurbs.rs`: the surface type, evaluation, closest point, LSCM, the fit with its checks in both directions, a report of what would be fitted (`info`), no STEP | 20-25 | Lilac | the fit within tolerance of the TRUE surface on a synthetic part; control points per vertex on the real models; no change to any output |
| B | opt-in `--nurbs[=TOL]`: `Surface::Nurbs` in `brep.rs` for discs and strips (canal fillets, crumbs, small organic parts), polyline boundary with intersection curves where the neighbour is a plane at a crease, the uncertainty, the entity through the sink and the independent evaluator with volume and area in `testkit.rs` | 55-65 (Lilac 40-45, Amber 14) | both | Fusion's verdict on the kit; model F and model E in OpenCASCADE; the 88 conversions unchanged by default |
| C | the layout of big components (curvature-aware cut, shared cut edges, corners, tangent contact, non-planar neighbours, demotion) | 35-45 | Lilac | the model A hull below 10 MB and valid in OpenCASCADE; the model B once voids exist |

Public notes on STEP import in other kernels point the same way (nothing about Fusion was found):
kernels that rely on parameter-space curves keep the boundary of a face on its surface and a file
without them is more prone to trim problems (<https://takuto-na.github.io/step-standards-explained/format/geometry-and-topology>);
some receivers map a B-spline surface differently when it comes without them
(<https://discourse.mcneel.com/t/step-export-import-strange-behavior/207799>); and a Siemens note
advises exporting with a B-spline tolerance of 0.005 or lower
(<https://support.sw.siemens.com/en-US/okba/PL8005544/Problems-with-the-quality-of-step-files-in-Catia-after-importing-the-result-from-NX/index.html>),
so a tolerance of a few thousandths of a millimetre is within what exporters work with. If Fusion complains, the mitigation is to
write a `PCURVE` (a 2D B-spline in the parameter square, which the fit knows) for each edge of a
B-spline face: a slice of its own, not needed before the kit says so.

The hours are engineering hours with the tests; the Python prototype already holds the algorithm
of slice A. Risks, by size: (1) Fusion's reading of the faces and of tolerant edges (gate: the kit,
before slice B); (2) the boundary: tangent contact, non-planar neighbours, and the surface wandering
between sparse vertices at the outline (slice B and C); (3) the layout: folds, holes, corners (slice C);
(4) the recognisers are changing under it (slice B starts from `sw-dev` as it will be); (5) time: the
prototype needed 162 s for the hull in numpy, the Rust version should be several times faster,
opt-in costs nothing for the default path. Determinism holds by construction (fixed iteration
counts, no hash order). No new dependency and no `unsafe`: only `+ - * /`, comparisons and
`std`, a conjugate-gradient solver and a banded Cholesky written by hand.

## Slice A: what exists (2026-11-16)

The lead said GO for slice A and held slice B until the maintainer has tried the Fusion kit.
`solidify_core::nurbs` (`crates/solidify-core/src/nurbs/`) is a library that nothing calls: no output,
no CLI and no STEP entity changes. `surface.rs` (the bicubic surface, nearest point), `fit.rs` (banded
Cholesky, fairness, knot insertion, foot-point correction), `param.rs` (LSCM by conjugate gradient),
`check.rs` (the distances in both directions), `study.rs` (`study_patch`: boundary, topology, map, fit,
checks, bytes, or the reason for a skip) and `survey.rs` (`survey`: the candidates of an `Analysis`,
smooth regions, the cut by shape). 37 tests, one of them ignored (the real-world survey); no new
dependency, no `unsafe`, one thread, the same input gives the same bytes.

**The Rust numbers are the prototype's** (largest distance of a vertex from the surface; control points):

| patch | tolerance | Python | Rust |
|---|---|---|---|
| OpenCASCADE plate top, 1,653 triangles | 1e-3 | 18 x 16 = 288, 9.5e-4 | 18 x 16 = 288, 9.51e-4 |
| | 1e-4 | 32 x 32 = 1,024, 7.8e-5 | 32 x 32 = 1,024, 7.59e-5 |
| | 1e-5 | 42 x 37 = 1,554 | 37 x 39 = 1,443 (another refinement path) |
| model F tab rim, 1,708 | 1e-3 | 14 x 12 = 168, 9.05e-4 | 14 x 12 = 168, 9.05e-4 |
| model F chamfer piece, 876 | 1e-3 | 11 x 10 = 110, 3.4e-4 | 11 x 10 = 110, 3.38e-4 |
| canal fillet chain 1 / chain 2 | 1e-3, 2e-4, 5e-5 | 196, 378, 768 / 110, 288, 768 | the same grids |

Two things differ from the prototype. The nearest point is damped (a step is halved until it does not
take the point farther): the prototype's projection sometimes failed, which showed as a distance of
1.2 mm from the mesh to a surface that was within 5e-5 of the vertices. And a patch is skipped when its
surface is farther from a facet than 0.2 of the facet's longest edge (`StudyOptions::max_off_mesh`): a
smooth surface through the vertices of a tessellation is about `h * h / (8 r)` from a facet of edge `h`,
so 0.2 means a turn of more than a radian over one facet, and a surface that is farther wanders between
sparse vertices (the long thin triangles of model D, 0.8 to 2.6). It is conservative: the canal
fillet pieces of model F, whose coarse facets (up to 5 mm on a radius of 1.2) are really that far from
any surface, come out at 0.21 and 0.24 and are skipped; the limit is an option (since 2026-11-18 a surface that wanders is smoothed harder before it is skipped, see "Slice A2").

**The survey of the real-world models** (default options: vertex tolerance 1e-3, patches cut above 3,000
triangles; release build, one thread; it counts the leftover triangles of the CURRENT pipeline, many of
them analytic surfaces that Team 1 will take; the bytes are those of the fitted patches only):

| model | candidates | patches (fitted) | control points | bytes before -> after | survey | memory |
|---|---|---|---|---|---|---|
| Model G | 576 | 50 (2) | 72 | 115 KB -> 14 KB (8x) | 0.03 s | 5 MB |
| Model D | 3,602 | 226 (10) | 272 | 519 KB -> 59 KB (9x) | 0.3 s | 8 MB |
| model F | 12,758 | 14 (7) | 818 | 3.4 MB -> 115 KB (30x) | 1.2 s | 12 MB |
| model E | 86,603 | 2,754 (897) | 23,047 | 53 MB -> 3.8 MB (14x) | 3.4 s | 57 MB |
| model A, 1e-3 | 217,047 | 3,377 (1,205) | 38,426 | 141 MB -> 7.0 MB (20x) | 8.7 s | 139 MB |
| model A, 2e-3 | 217,047 | 3,377 (1,210) | 29,088 | 140 MB -> 6.1 MB (23x) | 7.8 s | 139 MB |

The skips: 34 patches fold under the map, 215 to 220 wander (the model A), 1,918 are under 20 triangles
(pieces of the cut). Model C and the model B were not run (the program refuses them for their cavity).

## Slice A2: the edges, the fairness and the layout (2026-11-18, `bspline-fit-dev`)

Three things were built on top of slice A, wired into the writer of `sw-dev` (`nurbs_faces.rs`, `solidify convert --nurbs`) on 2026-11-19 and measured on the
seven models with the ignored tests of `nurbs/real.rs` (`cargo test -p solidify-core --release -- --ignored real_ --nocapture --test-threads 1`;
`SOLIDIFY_MODEL`, `SOLIDIFY_PATCHES`, `SOLIDIFY_FAIRNESS` and `SOLIDIFY_MAX_OFF_MESH` choose what the diagnostics look at):

1. **The edges of a patch follow the surface** (`nurbs/boundary.rs`): along a run of the outline against one recognised plane the edge is the curve where the plane
   cuts the fitted surface, instead of the chords.
2. **A surface that wanders is smoothed harder before it is skipped** (`study.rs`, `FAIRNESS`): this is what accepts the canal fillets.
3. **A surface follows the chords that stay** (`study.rs`, `fit_with_edges`): where a plane touches the surface tangentially no cut exists and the chords stay; the surface is then fitted again to the vertices and to
   points of those chords, so that it does not leave them between two vertices.

### What a writer takes (the data shapes)

All in `crates/solidify-core/src/nurbs/`. The types a report needs are public (`nurbs::{BoundaryStudy, Curve, Edge, EdgeShape, Kept}`); the functions are
`pub(crate)`, and a `pub(crate) use` in `nurbs.rs` is all it takes to call them from outside (`nurbs_faces.rs` calls `fit_with_edges`, `check`, `faces_across` and `plane_faces` that way).

- **The patch.** `LocalPatch::new(&mesh, &triangles)` is the patch as a mesh of its own: `positions` (`f64`, **in the frame of the mesh**: a writer adds `Mesh::offset`),
  `vertex_ids` (the mesh number of every local vertex), `triangles`, and `outlines` (each boundary loop as its local vertices in order, the patch on the left of every
  edge; a disc has one, every hole another). `fit_local(&patch, &StudyOptions) -> Result<PatchFit, Skip>` gives `PatchFit { surface, uv, rounds, area_spread, checks, fairness }` (the weight of the fairness term
  that gave the surface: 1e-6 unless it had to be smoothed), or the reason (`Skip::name()`, `Display`).
- **The surface** (`BSplineSurface`, unchanged). Cubic in `u` and `v`, not rational. `knots_u` and `knots_v` hold **all** the knots (`nu + 4` and `nv + 4`, the ends four times),
  `points[i * nv + j]` is the control point `i` along `u` and `j` along `v`, and `knot_list_u()` and `knot_list_v()` give the multiplicities and the distinct knots as
  `B_SPLINE_SURFACE_WITH_KNOTS` lists them. The domain is `[0, 1] x [0, 1]`; `uv[v]` is the parameter pair of every local vertex on the surface (its foot point; a `PCURVE` would
  start from them).
- **The outline.** `outline_edges(&patch, &surface, &uv, across, tolerance) -> Vec<Edge>` gives one `Edge` for every maximal run of outline edges that lie against the same face.
  `across(from, to)` takes the mesh numbers of an outline edge in the direction the patch runs along it and answers `Some((face number, Plane { point, normal }))` when a flat
  face of the model lies across, and `None` for anything else. The plane is **in the frame of the mesh**: a placed plane `n . p = d` has `point = n (d - n . Mesh::offset)`.
  The survey's `faces_across` is an example; it leaves out the planar faces of at most `max_facet_triangles`, which are facets of curved surfaces and patches themselves.
  - `Edge { vertices, face, shape, chords }`: `vertices` are local vertex numbers, the first and the last are the corners of the run (the same vertex when one face runs round the
    whole loop); `chords` is the largest distance of the chords of the run from the surface, which is what the file has today.
  - `EdgeShape::Curve { curve, to_surface, to_plane, degrees }`: `curve` is a clamped cubic B-spline on `[0, 1]`, with `knots` (all of them, the ends four times, `points.len() + 4`)
    and `points` (the control points; the first and the last are the two corners **exactly as they are in `patch.positions`**, so pass the placed corners there if `brep.rs` moves
    them). It is written as `B_SPLINE_CURVE_WITH_KNOTS('', 3, (points), .UNSPECIFIED., .F., .F., (multiplicities), (distinct knots), .UNSPECIFIED.)`, the multiplicities coming
    from `knots` the way `knot_list` does it for a surface. `to_surface` and `to_plane` are the largest distances of the curve from the two faces it bounds (the ends are mesh
    vertices, within the tolerance of the fit; the rest of the curve is on both); `degrees` is the smallest angle between them along the run.
  - `EdgeShape::Chords(Kept)`: the chords stay (a polyline edge, as every edge the writer makes today). `Kept::Close`: within the tolerance of the surface already.
    `Kept::Tangent(degrees)`: the surface meets the plane at less than 3 degrees somewhere along the run. `Kept::NoCut`: no cut near the chords, or a curve that is not clearly
    better than them (its two ends are fixed, so it cannot be better than they are). `Kept::NoPlane`: what lies across is no plane (another patch, a curved face, loose triangles).
  - `BoundaryStudy::of(&edges)` adds a list of runs up (edges, cut, close, tangent, failed, other, curve points, the largest distances); `Fit::boundary` and the totals of `survey`
    carry it.
- **The method.** For a run against a plane the points of the chords (the vertices, and points between them when the run has fewer than four edges) are put on the plane and moved
  along it by Newton's method on the signed distance from the surface until they are on it (at most half the longest edge away, at most 12 steps, ending within the tolerance of the
  surface: a point beyond the domain of the surface counts its distance). A cubic B-spline passes through the moved points (chord-length parameters, the average of three parameters
  for every inner knot, the banded Cholesky factor of the fit). Where the curve is farther than a tenth of the tolerance from the surface between two points, the cut point nearest to
  the curve there is added and the curve is made again (eight rounds at most). Chords that are within the tolerance already stay. Everything is `+ - * /` with fixed bounds: the same
  input gives the same bytes.
- **The surface and its edges belong together.** `fit_with_edges(&patch, &options, across) -> Result<(PatchFit, Vec<Edge>), Skip>` is the call a writer makes (not `fit_local` and then
  `outline_edges`): it fits the patch, takes the runs, and, where a run stays chords because the plane across is nearly tangent (`Kept::Tangent`, or `Kept::NoCut`) and the surface is farther than the
  tolerance from them, fits the surface again to the vertices **and to points of those chords** (see "The chords that a tangent contact leaves"), then takes the runs again from the surface that results.
  The survey uses it, so its numbers are those of the surface that a writer gets.

### How it is wired (`nurbs_faces.rs`, 2026-11-19)

`Analysis::export_nurbs` (`solidify convert --nurbs[=TOL]`) gives `with_nurbs` the analysis as well as the survey. For every fitted patch `replacement` makes the survey's own fit again, with the
same call (`fit_with_edges`: the same surface and the same runs, the plane of every flat face across coming from `faces_across` and `plane_faces`), and then:

1. **Keeps the patch as triangles if its surface leaves the facets between the vertices**: the check in both directions with 12 points to a side of every triangle (`DENSE_SAMPLES`; the survey takes 3)
   must stay within `max_off_mesh`, whatever the survey said (the maintainer's rule: correctness before gain).
2. **Puts a B-spline edge where a plane cuts the surface.** For a run of the outline that is a curve (`EdgeShape::Curve`), `curved_run` finds the chain of boundary uses between its two corners
   (`Brep::node_of` says which node every mesh vertex became: `attempt` knew and `Brep` did not keep it), wants the same flat face across all along, which has the chain backwards in a row in a loop of its own, puts
   the curve of the library on the corners as the B-rep has them (`BSpline::set_ends`, at most the tolerance away) and numbers it after the edges of the B-rep. `rewrite` then puts one use of the new edge in place of the
   chords in the loop of the new face (forwards) and in the loop of the flat face across (backwards): the only change to a face that stays; if its first vertex went with the chords, its origin is the start
   of its first use. The chords are used by no face after that, and `rebuild` drops them and the vertices that only they had. A run for which any of this does not hold keeps its chords. `Curve::Spline`, `BSpline` and
   `write_bspline` were there (the free-form walls use them), with the convention of `nurbs::Curve`: nothing was added to the STEP writer.
3. **Applies the rule of ten tolerances to the file that will be written**: `Brep::offset_of_curve` measures a curve that is not in the B-rep yet the way `offset_from` measures an edge that is, so the distance that
   decides `MAX_OFFSET` is the one the file declares (four times the largest of the declaration, `nurbs_mismatch`).
4. **Says why a patch stays**: `NurbsReport::kept` lists the reasons with the patches and the triangles (`convert` prints them), and `curves` counts the runs that are curves.

`--nurbs` takes the search of the plain conversion, with the fitting (the default) or without it (`--no-fit`); until 2026-11-19 it took the search without fitting (see "The writer, run on the seven models" below for why it does not
any more). `PCURVE`s are not needed (Fusion opened B-spline faces without them, `fusion-test/4-m1-bspline/`).

**Tests.** The bump plate of the writer tests has three of its four walls cut as curves, three B-spline edges in the file that the independent reader finds on both faces (the file declares 6.8e-4 where the chords made it
4e-2; its volume is within 8e-6 of the mesh's); a ring whose walls are cylinders (no cut) is kept as triangles when its chords are too far; a surface that leaves the facets between the vertices (the survey made blind with
one point to a side) is kept as triangles; `rewrite` and the search for a run in a loop are tested on rings that the chain goes round the end of, backwards, whole and in twos; every vertex of a cube names its node. The ignored
test `real_models_have_their_faces_on_bspline_surfaces_right` reads the model F (0.001 and 0.005), the model D and the model C back with both searches, and `real_the_volume_gap_is_the_gap_between_the_surfaces_and_the_facets`
estimates from the mesh alone how much volume the surfaces hold more than the facets.

### The numbers

**These are the numbers of the search without fitting** (the search of `sw-dev` until 2026-11-18, `SOLIDIFY_NO_FIT=1` for the diagnostics; the search by fitting, the default since, is in the next section: it leaves the
model F 2,311 loose triangles of 6,590, and changes nothing for the model E, the model B and the model A, where it is skipped).

The survey of the seven models (`cargo test -p solidify-core --release -- --ignored real_models_are_surveyed --nocapture --test-threads 1`, one JSON line each): `sw-dev` 5305661 as it was
(the harness of this branch run on its library, commit `55d273b`), then this branch; default options; candidate triangles are the triangles that no recogniser took and the flat faces of at most
12 triangles; the bytes are the survey's own estimate (850 a face, 92 a control point).

| model | candidate triangles | fitted patches (triangles), before -> after | patches that wander (triangles), before -> after | control points, before -> after |
|---|---|---|---|---|
| Model G | 128 | 0 -> 1 (0 -> 25) | 1 (25) -> 0 | 0 -> 100 |
| Model D | 2,826 | 3 -> 5 (291 -> 365) | 6 (1,509) -> 4 (1,435) | 116 -> 260 |
| model F | 6,590 | 1 -> 7 (188 -> 4,560) | 15 (6,397) -> 9 (2,025) | 42 -> 2,078 |
| model E | 83,319 | 908 -> 964 (69,989 -> 74,862) | 63 (6,090) -> 7 (1,217) | 23,252 -> 26,069 |
| Model C | 3,509 | 19 -> 23 (2,213 -> 2,419) | 7 (492) -> 3 (286) | 1,672 -> 2,446 |
| Model B (3MF) | 155,622 | 1,561 -> 1,606 (146,249 -> 148,885) | 48 (3,213) -> 3 (577) | 124,505 -> 128,373 |
| model A | 216,979 | 1,206 -> 1,338 (185,178 -> 195,946) | 217 (20,046) -> 85 (9,278) | 38,517 -> 44,879 |

The faces of the fitted patches take 3,097 KB on model F, 57,106 KB on the model E, 149,729 KB on the model A and 126,386 KB on the model B, and their surfaces and curves would take 283,
4,402, 8,000 and 14,788 KB (8 to 19 times less). The vertices are within 1e-3 of their surface on every model (the survey asserts it). What is still skipped, and why:

- **model F**, 9 patches of 2,025 triangles: a band of 1,657 triangles with 5 loops (about 8 vertex rows across, facets of 3 mm on a tight roundover: no weight of the fairness term
  cures it) and eight rings of 46 triangles (3 vertex rows across and facets of 2.7 mm: the cross-section is under-determined).
- **model E**, 7 wandering patches of 1,217 triangles and 1,512 patches of fewer than 20 triangles (7,240 triangles: the crumbs that the cut by shape leaves).
- **Model D**, 4 patches of 1,435 triangles whose surface is 5 to 10 mm from the facets (they are blobs, not strips). **Model A**, 85 patches of 9,278 triangles, 33 that fold (3,852)
  and 1,924 crumbs (7,903).

**The canal fillets (the strips).** The patches that the plain fit leaves off the facets and a heavier fairness term takes are what the survey adds to the triangles it covers (the counts are exact:
model F 188 + 4,372 = 4,560, the model E 69,989 + 4,873 = 74,862):

| model | patches fitted only with a heavier weight (triangles) | control points | KB before -> after |
|---|---|---|---|
| Model G | 1 (25) | 100 | 15 -> 14 |
| Model D | 2 (74) | 144 | 37 -> 21 |
| model F | 6 (4,372) | 2,036 | 3,057 -> 265 |
| model E | 56 (4,873) | 2,597 | 3,766 -> 391 |
| Model C | 4 (206) | 517 | 80 -> 58 |
| Model B (3MF) | 45 (2,636) | 3,868 | 2,230 -> 431 |
| model A | 132 (10,768) | 6,320 | 8,208 -> 910 |

On model F they are the two canal fillets (patches 445 and 637, 1,994 triangles each, 24 x 23 and 28 x 21 control points) and four patches of 96 triangles (14 x 16). Patch 445 (the fillet at the ends of the arch): with
the weight 1e-6 of the fairness term the surface is within 7.7e-4 of the vertices and 0.43 mm from the facets (`off_mesh` 0.298 against the limit 0.2) with 14 x 18 control points; with 1e-4 it is 0.15 mm and 0.069
(24 x 21 control points), with 1e-3 0.069 mm and 0.059 (32 x 28), with 1e-2 0.11 mm and 0.105 (43 x 37), and with 1e-1 the tolerance is not reached. The wiggling surface was cheap because it was not smooth. A weight that is
tried only when the plain fit fails the check leaves every patch that passed unchanged to the last bit; the price is time, because a patch that fails is fitted up to three times. The survey takes (release build without
link-time optimisation, one thread, before -> after, the quietest of the complete runs of the same output): model F 0.6 -> 1.6 s, the model E 3.0 -> 4.1 s, the model B 11.7 -> 9.9 s, the model A 7.4 -> 10.2 s, model D
0.24 -> 1.2 s. The runs made with other jobs on the shared PC took up to three times as long (model F 4.0 s, the model E 10.6 s, the model A 25.5 s): timings here are good to a factor of three.

**Between the vertices.** The check of the survey puts 3 points to a side over every triangle (`StudyOptions::check_samples`); `real_fits_are_checked_densely` makes it again with 12 on every patch the
survey fits, on the surface that `fit_with_edges` gives. Between the vertices, with the limit 0.2 on `off_mesh` (the distance in both directions over the longest edge of the triangle):

| model | worst `off_mesh` at 3 -> 12 points | patches over the limit at 12 points (triangles) |
|---|---|---|
| Model G | 0.196 -> 0.232 | 1 of 1 (25) |
| Model D | 0.194 -> 0.195 | 0 of 5 |
| model F | 0.080 -> 0.109 | 0 of 7 |
| model E | 0.198 -> 0.226 | 5 of 964 (1,068) |
| Model C | 0.155 -> 0.155 | 0 of 23 |
| Model B (3MF) | 0.199 -> 0.208 | 2 of 1,606 (2,308) |
| model A | 0.200 -> 0.534 | 43 of 1,338 (5,149 of 195,946) |

The seven patches of model F do not wander between the sample points (the two strips 0.084 at 12 points, the 96-triangle patches 0.109, the first one 0.022): the largest distance in either direction is
0.20 mm from the facets to the surface and 0.17 mm from the surface to the facets (the facets are 2.7 to 3 mm and the surface is the smooth shape through the vertices; before the chords were followed it was 0.26 mm).
What the 3 points miss is marginal on the model E (5 patches, 0.200 to 0.226) and on the model B (0.204 and 0.208), and the model A has patches over the limit, one of them (196 triangles, facets of 0.1 to 0.3 mm) at 0.534: the surface is
0.084 mm from the facets and 0.018 mm in the other direction. The default is not changed here, because a denser check costs time (the dense run of the model A, fits included, takes 47 s against about 10 s for the survey)
and moves the numbers above; the writer takes 12 (`DENSE_SAMPLES` of `nurbs_faces.rs`) and keeps a patch over the limit as triangles (what the survey itself would do with the patches of the last column, skip them or smooth them harder, was not run).

**The edges**, the outlines of the fitted patches (edge counts are mesh edges; the curves are within the tolerance of both faces except where said; the last-but-one column is the worst chord that stays against a
plane, before (the plain surface, four points to an edge) and after (the curves and the surface that follows the chords, eight points to an edge)):

| model | outline edges | on curves | chords within the tolerance | tangent | cut not found | against no plane | worst curve (mm) | worst chord kept against a plane (mm), before -> after | worst chord against no plane (mm) |
|---|---|---|---|---|---|---|---|---|---|
| Model G | 27 | 10 | 0 | 0 | 15 | 2 | 5.2e-5 | 0.49 -> 0.52 | 0.42 |
| Model D | 315 | 51 | 6 | 2 | 0 | 256 | 1.7e-4 | 0.082 -> 0.0085 | 0.082 |
| model F | 494 | 360 | 4 | 38 | 0 | 92 | 2.1e-4 | 0.26 -> 0.0135 | 0.025 |
| model E | 30,058 | 1,147 | 714 | 113 | 63 | 28,021 | 9.4e-4 | 0.36 -> 0.36 | 0.87 |
| Model C | 1,001 | 285 | 54 | 99 | 0 | 563 | 4.3e-3 | 0.42 -> 0.065 | 1.4 |
| Model B (3MF) | 49,923 | 0 | 0 | 0 | 0 | 49,923 | 0 | 0 | 0.42 |
| model A | 67,292 | 84 | 1,433 | 44 | 37 | 65,694 | 9.1e-4 | 0.24 -> 0.0021 | 1.1 |

On the synthetic plate (36 x 27 cells) 99 of the 126 outline edges are curves and 27 are chords already within the tolerance; the largest distance from the surface goes from 1.0e-2 (chords)
to 1.6e-4, and against the true rim `bump(x, 0)` the curve is 3.4e-4 off and the chords 5.0e-3. A curve costs about one control point to a mesh edge (model F 707 control points for 360 edges,
the model E 2,299 for 1,147). Three of the 35 curves of the model C are 1.9e-3, 2.1e-3 and 4.3e-3 from the surface (`real_curves_are_audited`: the cut falls just outside the domain of the surface); every other curve of
the seven models is within 9.5e-4 of both faces. The model E keeps 0.36 mm on a patch of 29 triangles whose tangent run (3.6 mm) the refit could not follow (it was not accepted).

**The chords that a tangent contact leaves.** The first version of the edges left 34 model F edges as chords up to 0.12 mm off the surface and four single edges of 3 mm 0.26 mm off it: where a fillet touches a plane
tangentially there is no cut (the surface is 0.017 degrees from the plane at the vertices of patch 445, and a cut is ill conditioned under 3 degrees), and a surface fitted to the vertices only is not controlled between
them. On patch 445 the run against face 9 is 11.8 mm and 15 edges (two chords of 5.2 mm and thirteen of 0.14 mm round a rounded end), and at the middle of each long chord the surface was **0.12 mm below the plane although
both ends are on it**; on another patch (1039) the angle between the surface and the plane swings between 1 and 45 degrees within single edges. A fillet is tangent to the planes it blends, so the chord is the right
edge: it is within `s * s / (2 r)` of the true surface (`s` the sag of the true rim from the chord, `r` the radius across the fillet: 0.005 mm for `s` = 0.12 and `r` = 1.2), and the surface is what must move to it.
`fit_with_edges` does that. Every chord of a `Tangent` or `NoCut` run that is farther than the tolerance from the surface gets points at the eighths of its length; the surface is fitted again, from the knots it has, to the
vertices and to those points, refined until the vertices are within the tolerance and the points within five tolerances (`CHORD_FACTOR`: the points are a few thousandths of a millimetre from the true surface, and
the vertices say what is true), up to four times (a surface that follows one run can lean on another differently), and the runs are taken again from the surface that results. It is taken only if the vertices stay within
the tolerance, the points can be reached, and the surface stays within the limit of the facets; otherwise the first fit stands. Of the 145 refits that the survey of the seven models tried, 135 were taken, 9 left the
facets and one did not reach the points. The chords are measured at points that were not fitted to (the odd sixteenths of every edge):

| patch of the model F | run (chord against the surface, before -> after) | the largest distance of any edge of the patch from the surface |
|---|---|---|
| 536 (188 triangles) | two tangent runs of 11.8 mm: 0.092, 0.089 -> 1.7e-4, 9.8e-5 | 2.0e-3 (the curves: 1.7e-4) |
| 445 (1,994) | tangent run of 11.8 mm: 0.121 -> 4.3e-3 | 4.3e-3 |
| 637 (1,994) | tangent run of 11.8 mm: 0.107 -> 3.3e-3 | 3.3e-3 |
| 2168, 2170, 8076, 8078 (96) | two single edges of 3.04 mm: 0.17 and 0.26 -> 9.8e-3 and 1.4e-2; 23 edges against a cylinder or a cone: 0.025 | 0.025 |

So the target of 5e-3 mm on the rim is met by the three patches that hold 4,176 of the 4,560 fitted triangles (the file would declare four times the largest distance, 0.017 mm, where the chords had 0.12 mm and 0.49 mm
would have been declared). It is not met by the four patches of 96 triangles (3 vertex rows across and facets of 3 mm: the surface cannot be made to follow the chords closer than 1e-2), nor where a patch ends
against a curved face (92 edges of the model F, in the same four patches: 0.025 mm; a cut with a cylinder, a cone, a torus or a sphere is not made, only with flat faces).

**What the writer would take.** `MAX_OFFSET` of `nurbs_faces.rs` keeps a patch as triangles when a chord of its outline is farther than ten tolerances from the surface (1e-2 mm at the default). The survey's outline
numbers say which patches pass (`writable` in the JSON: the patches whose curves and chords are all within 1e-2), with every run left as chords (the surface following the tangent ones) and with the
curves cut where a plane crosses the surface:

| model | fitted patches (triangles) | within ten tolerances, runs left as chords | with the curves cut |
|---|---|---|---|
| Model G | 1 (25) | 0 | 0 |
| Model D | 5 (365) | 2 (230) | 2 (230) |
| model F | 7 (4,560) | 1 (188) | 3 (4,176) |
| model E | 964 (74,862) | 573 (44,635) | 576 (44,897) |
| Model C | 23 (2,419) | 4 (234) | 8 (466) |
| Model B (3MF) | 1,606 (148,885) | 48 (3,790) | 48 (3,790) |
| model A | 1,338 (195,946) | 821 (147,973) | 824 (148,109) |

On the model F: with the surface and the chords of `sw-dev` not one patch passes at the default tolerance (the one that is fitted has 0.088 mm in its outline: Rosso's `--nurbs` at 1e-3 replaces nothing, at 5e-3 that
patch, 188 triangles), 188 triangles pass when the surface follows the tangent chords, and **4,176 of its 6,590 candidate triangles (three patches) when the curves are cut too**: the long runs of the two canal
fillets are against planes at 64 degrees, where the chords are 0.09 to 0.19 mm off the surface and the curves 2e-4. These are the outline numbers of the survey, not the writer run on them (the next section has that: the writer measures
the edges of the B-rep with its own `offset_from`). On the model E, the model B and the model A the curves add almost nothing: what keeps a patch out is a cut between two patches or a crease (the `other` edges: 0.4 to
1.1 mm), which is slice C.

### The writer, run on the seven models (2026-11-19)

**The search.** The search for surfaces by fitting (`fit`, the default since 2026-11-18) takes most of the loose triangles of the model F for cylinders, cones and tori, and `--nurbs` used to be built on the search without it.
It now takes the search of the plain conversion; the numbers say which is better. Faces and size of the four models where the fitting changes anything (the model E, the model B and the model A are the same in both, the fitting is skipped on them):

| model | plain, with fitting (default) | `--nurbs`, with fitting | plain, `--no-fit` | `--nurbs --no-fit` |
|---|---|---|---|---|
| Model G | 76 faces, 66.8 KB | 76, 66.8 KB (no patch passes) | 91, 74.8 KB | 91, 74.8 KB (its one patch fails the check at 12 points) |
| Model D | 2,091, 1.3 MB | 1,869, 1.2 MB | 2,131, 1.3 MB | 1,909, 1.2 MB |
| model F | 2,055, 1.6 MB | **1,726**, 1.4 MB | 5,390, 3.2 MB | 2,042, 1.4 MB |
| Model C | 2,612, 1.6 MB | 2,201, 1.5 MB | 2,632, 1.7 MB | 2,221, 1.5 MB |

With the fitting the files have fewer faces on every model, and what the fitting found is exact (the model F's 111 cylinders, 20 cones and 20 tori) where the B-spline faces are an approximation, so `--nurbs` follows the
default search. The `--nurbs` files of the model D, the model F and the model C pass OpenCASCADE; so does the model F's `--nurbs --no-fit` except for its volume (below). `--nurbs --no-fit` is still there, and it is the way to get the three large B-spline faces of the model F (the two canal
fillets and the tab rim, 3,351 faces of the mesh become 3 faces, with 8 edge curves), which the fitting leaves almost nothing of.

**The seven models**, plain and `--nurbs` (the default tolerance 0.001; release build, one thread; the size is the program's: MB of 1,048,576 bytes; the file declares four times the largest distance of an edge, or its own
uncertainty if that is larger):

| model | faces | MB | seconds | B-spline faces (triangles), curves | `Deviation:` at most | declared uncertainty | OpenCASCADE |
|---|---|---|---|---|---|---|---|
| Model G | 76 -> 76 | 0.07 -> 0.07 | 0.3 -> 0.1 | 0 | 5.0e-4 | 2.5e-3 -> 2.5e-3 | passes |
| Model D | 2,091 -> 1,869 | 1.3 -> 1.2 | 0.5 -> 1.8 | 2 (230), 1 | 5.4e-4 | 1.9e-3 -> 3.5e-2 | passes |
| model F | 2,055 -> 1,726 | 1.6 -> 1.4 | 0.8 -> 1.6 | 5 (519), 2 | 2.3e-3 | 8.6e-3 -> 8.6e-3 | passes (volume 3.4e-4) |
| Model C | 2,612 -> 2,201 | 1.6 -> 1.5 | 0.7 -> 2.2 | 9 (557), 9 | 5.8e-4 | 1.2e-3 -> 4.0e-2 | passes |
| model E | 74,508 -> 43,050 | 44.4 -> 28.3 | 1.0 -> 16.0 | 425 (34,287), 32 | 6.3e-4 -> 1.0e-3 | 7.0e-3 -> 4.0e-2 | not run |
| Model B (3MF) | 155,389 -> 151,767 | 92.0 -> 90.2 | 1.5 -> 46.3 | 50 (3,700), 0 | 2.0e-4 -> 9.9e-4 | 7.3e-5 -> 4.0e-2 | not run |
| model A | 192,646 -> 141,096 | 117.8 -> 90.0 | 2.4 -> 29.0 | 434 (56,843), 6 | 1.8e-4 -> 1.0e-3 | 4.2e-3 -> 4.0e-2 | not run |

The price of a B-spline face is the uncertainty the file declares: 0.04 mm wherever a patch is as far as the rule allows (ten tolerances) from its edges. OpenCASCADE could not be run on the model E, the model B and the model A: the
shared PC had 1 GB of its 6.9 GB free, and the check needs 1.6 to 3.4 GB. The model C file (`--nurbs`, with or without the fitting) has one edge that OpenCASCADE counts as "other" and the plain file has none: a degenerated edge, a single point, in one face on a B-spline
surface (at (133.1, -118.8, 9.9)); the shape is valid for `BRepCheck_Analyzer` and the volume (9.3e-5) and the area (1.4e-4) match, but a CAD that dislikes degenerated edges may say something. The model D files have none
(checked again on 2026-11-19 on the committed code: valid, volume 1.5e-4, area 9.4e-5; the model C with its 3 solids and 1 void).

**Before this branch**: the same `convert --nurbs` of `sw-dev` `e04f047` (Rosso's writer on the library as it was: the straight chords as edges, the search
without fitting, no check at 12 points), built from `git archive` of that commit and run the same way, against what the branch gives now:

| model | faces | MB | seconds | B-spline faces (triangles) | now (this branch) |
|---|---|---|---|---|---|
| Model G | 91 | 0.07 | 0.1 | 0 | 76 faces |
| Model D | 1,909 | 1.2 | 0.4 | 2 (230) | 1,869 faces, 2 (230) |
| model F | 5,390 | 3.2 | 0.7 | 0 | 1,726 faces, 5 (519) |
| Model C | 2,410 | 1.6 | 0.6 | 4 (234) | 2,201 faces, 9 (557) |
| model E | 43,602 | 28.6 | 4.8 | 409 (33,508) | 43,050 faces, 425 (34,287) |
| Model B (3MF) | 151,947 | 90.3 | 17.4 | 47 (3,517) | 151,767 faces, 50 (3,700) |
| model A | 142,658 | 90.8 | 10.9 | 408 (55,064) | 141,096 faces, 434 (56,843) |

The gain is on the small models and it comes from two things: `--nurbs` follows the default search (the model F file was the plain one without fitting, 5,390 faces, and no patch of it passed; it is 1,726 now) and the
curves and the chords that the surface follows let more of the fitted triangles pass (the model C 234 -> 557 triangles, the model F 0 -> 519 with the fitting and 0 -> 4,176 without it). **On the three large models it is
small and costs time**: the model E +779 triangles in B-spline faces, the model B +183, the model A +1,779, in 2.7 to 3.3 times the seconds (4.8 -> 16.0, 17.4 -> 46.3, 10.9 -> 29.0): what keeps their patches out is
a cut between two patches or a face that a cut goes through (next table), which is slice C. The uncertainty that the files declare did not go down either: the edges of the B-spline faces were within 0.0084
(Model D), 0.0075 (model C) and 0.0099 to 0.0100 (the model E, the model B, the model A) before, so 0.034, 0.030 and 0.040 were declared, and with more patches under the same rule of ten tolerances they are 0.035, 0.040 and 0.040.

**The survey with the default search** (the estimates, run again on 2026-11-19 on the library as committed; "without -> with the fitting"; the model E, the model B and the model A are the same, the fitting is skipped on them),
against what the writer replaced:

| model | loose triangles (candidates) | fitted patches (triangles) | patches that pass the rule of ten tolerances (triangles), by the survey | replaced by the writer |
|---|---|---|---|---|
| Model G | 128 -> 108 | 1 (25) -> 0 | 0 -> 0 | 0 |
| Model D | 2,826 -> 2,754 | 5 (365) -> 3 (291) | 2 (230) -> 2 (230) | 2 (230) |
| model F | 6,590 -> 2,311 | 7 (4,560) -> 17 (1,716) | 3 (4,176) -> 5 (519) | 5 (519) |
| Model C | 3,509 -> 3,474 | 23 (2,419) -> 22 (2,380) | 8 (466) -> 8 (466) | 9 (557) |
| model E | 83,319 | 964 (74,862) | 576 (44,897) | 425 (34,287) |
| Model B (3MF) | 155,622 | 1,606 (148,885) | 48 (3,790) | 50 (3,700) |
| model A | 216,979 | 1,338 (195,946) | 824 (148,109) | 434 (56,843) |

With the fitting the canal fillets and the tab rim of the model F are cylinders, cones and tori, and what is left for B-splines is 17 small patches, 5 of which pass. The survey agrees with the writer on the small models
(the model F 519 and 519, the model D 230 and 230, the model C 466 and 557) and overstates it on the large ones, where the faces that a cut goes through and the check at 12 points take triangles off
(the model A 148,109 and 56,843).

**What stays triangles, and why** (patches and triangles, the writer's own report; the model F and the model C with the fitting):

| model | outline farther than ten tolerances | holds part of a face | too small | wanders | other |
|---|---|---|---|---|---|
| model F | 11 (719) | 0 | 46 (148) | 1 (447) | touches itself 1 (478) |
| Model C | 11 (1,783) | 0 | 142 (574) | 3 (286) | folded 3 (234), no smaller 2 (40) |
| model E | 238 (16,037) | **296 (23,279)** | 1,512 (7,240) | 7 (1,217) | touches itself 2 (959), check at 12 points 2 (278) |
| Model B (3MF) | **1,550 (142,483)** | 4 (394) | 417 (3,476) | 3 (577) | tolerance not reached 1 (2,684), check at 12 points 2 (2,308) |
| model A | 291 (23,389) | **574 (110,005)** | 1,924 (7,903) | 85 (9,278) | folded 33 (3,852), touches itself 14 (3,162), check at 12 points 24 (2,487) |

**The volume.** Without the fitting the model F's three large patches are written and OpenCASCADE finds the volume 4.4e-3 below the STL's (1,296.77 against 1,302.53 mm3; `verify_step.py` holds a curved face to 1e-3). The mesh
alone explains it: the surfaces pass through the vertices, which are on the true fillets, and the facets (6 mm on a roundover of the tab rim, 3 to 5 mm on the canal fillets) are chords of them, so the volume between the
surfaces and the facets, over the points of the facets (`real_the_volume_gap_is_the_gap_between_the_surfaces_and_the_facets`), is -5.84 mm3 (the surfaces enclose less than the facets), and the file differs from the plain one by -5.86 (at 0.005, -3.69 and -3.64). The
file is rounder than the STL, not wrong. With the fitting the volume is 3.4e-4 from the STL's.

### Slice C: what keeps the large models out, measured, and the proposal

What lies across the outline edges of the fitted patches (mesh edges, the search without fitting, the ignored test `real_neighbours_across_the_outlines`):

| model | a flat face | a curved face (cylinder, cone, torus, sphere) | a patch of the same smooth region (a cut of the layout) | a patch of another region (a crease) |
|---|---|---|---|---|
| Model G | 25 | 1 | 0 | 1 |
| Model D | 59 | 4 | 0 | 252 |
| model F | 402 | 92 | 0 | 0 |
| model E | 2,037 | 694 | 25,506 | 1,821 |
| Model C | 438 | 0 | 0 | 563 |
| Model B (3MF) | 0 | 0 | 48,869 | 1,054 |
| model A | 1,598 | 70 | 49,155 | 16,469 |

On the mechanical parts the outlines are mostly against flat faces, which the edges above serve. On the model E, the model B and the model A 91%, 100% and 98% of the outline edges are against another patch, and 85%, 98% and 73% are **cuts between two
patches** of one smooth region (the rest are creases between regions). The table of what the writer keeps as triangles (previous section) says that two different things hold these models back: the cuts (the model B's 142,483 triangles, the model E's 16,037 and the model A's 23,389 are in
patches whose outline is farther than ten tolerances) and the faces that a cut goes through (the model A's 110,005 and the model E's 23,279 triangles are in patches that hold only part of a face of the B-rep).

**1. The cuts: follow the chords, do not share a curve.** The survey measured what a curve shared by the two patches of a cut would have to do. Along the cuts that keep a patch out (the patches fine in every other respect) the
chords of the mesh are 0.03 (model B) to 0.08 mm (model A) from the surface at the median and 0.07 to 0.28 mm at the 90th percentile, and the two surfaces, each within 1e-3 of the vertices, are 0.04 (model B) to 0.13 mm (model A) apart
at the median and 0.1 to 0.3 mm at the 90th. A surface fitted to the vertices is not controlled between them along its own outline, and the one-sided data at a boundary make it worse: two such surfaces share no curve, so the
design of "edges first, a curve shared by the two patches" (C3 below) would need both surfaces fitted again, to the same curve. What slice A2 did for the tangent runs does it more simply: **fit each surface to its vertices and to points of the
chords of its outline**. The chords are the edges that both neighbours keep, so both surfaces end within five tolerances of the same polyline, and the edge stays a chord (a polyline edge, as it has always been). Measured with a
one-word change that is **not in the code** (`Kept::NoPlane` joins `Kept::Tangent` and `Kept::NoCut` in `follow_chords`), the writer run on the models (faces, MB and seconds of `--nurbs`, now -> with it):

| model | faces | MB | seconds | B-spline faces (triangles replaced) | control points |
|---|---|---|---|---|---|
| model F | 1,726 -> 1,253 | 1.4 -> 1.3 | 1.6 -> 2.3 | 5 (519) -> 14 (1,046) | 126 -> 953 |
| Model C | 2,201 -> 1,695 | 1.5 -> 1.4 | 2.2 -> 2.4 | 9 (557) -> 11 (1,142) | 623 -> 1,967 |
| model E | 43,050 -> 33,029 | 28.3 -> 24.3 | 16.0 -> 28.8 | 425 (34,287) -> 563 (45,220) | 9,890 -> 30,227 |
| Model B (3MF) | 151,767 -> **40,279** | 90.2 -> **51.3** | 46.3 -> 113.7 | 50 (3,700) -> 1,239 (116,502) | 2,874 -> 317,305 |
| model A | 141,096 -> 121,455 | 90.0 -> 80.5 | 29.0 -> 41.6 | 434 (56,843) -> 709 (78,628) | 10,542 -> 27,002 |

The vertices stay within 1e-3 and every patch within the limit of the facets at 12 points (the writer's own check), the file declares at most 0.04 as before; the files were not checked in OpenCASCADE (the experiment is not
in the code). The price is control points (1.3 to 2.9 times as many for the same patches by the survey, because a surface that follows chords every few tenths of a millimetre needs the knots for it) and time (the writer run takes up to two and a half times as long, the model B's 46 s become 114 s; the fit alone, in the survey, up to 4.4 times). The model B, the model that no other
lever reaches, goes from 155,389 faces to 40,279.

**2. The faces that a cut goes through: lay the patches out by face.** `survey::layout` cuts a smooth region by the shape of its triangles, and a flat facet of a few triangles (a candidate: the planar faces of at most 12
triangles are facets of curved surfaces) can fall in two patches, which the writer cannot replace (a patch must hold every face it touches whole). The survey measured how much of this alone keeps patches out: of the model A's 111,142
triangles in such patches, 88,768 are in patches that would otherwise be within ten tolerances (the model E's 23,301: 10,765). The change is in the layout, not in the fit: after the cut every candidate face goes wholly to one patch
(the one that holds most of its triangles), and the patches are fitted as before.

**The proposal, in order.** (C1) Follow the chords of every run that stays chords: the change itself is the word above; what makes it production code is the choice of the points of a chord (a chord of 0.3 mm needs one point, not seven: the
cost falls), a limit on the control points it may add, a test with two patches cut along a known curve (both surfaces end within five tolerances of the chords, the vertices within the tolerance), the run of the writer on the seven models and
OpenCASCADE on the model E and the model A: **about a day**, for the model B from 2% to 75% of its triangles (+112,802 replaced), the model E +10,933, the model A +21,785, as measured. (C2) The layout by face: **about a day**, for the
Model A up to +88,768 and the model E up to +10,765 triangles by the survey's count (more once C1 is in, since the same patches then also pass the rule); a roughly quarter-sized model A file is the estimate (not measured). (C3) Later, if the
declared uncertainty matters (0.04 mm where a face is as far out as the rule allows, up from 7e-5 to 9e-3 mm in the plain files): shared curves and corners as exact edges, which needs both surfaces fitted to the same curve: three to four days, and the gain is the uncertainty, not the faces.
Risks: C1 bends a surface towards the chords by up to five tolerances where the facets are coarse (the refit is refused when the vertices or the facets cannot hold, 9 of 145 in the survey of the seven models for the tangent runs);
C2 changes the outlines of the patches (new holes and pinches, which the writer already refuses).

Two older points of the design stand. **Corners**: the vertices where three or more patches or faces meet are corners of the loops, mesh vertices that never move (as `outline_edges` does for a run). **Demotion**: a patch that folds,
wanders after every weight or cannot reach the tolerance is written as its triangles, and what lies across its outline is then loose triangles with chords as edges, so nothing needs a second pass. The band 1039 of the model F
without the fitting (1,657 triangles, five loops, a tight roundover) needs a cross-section fitted along a spine, which none of this covers.

**Not verified:** Fusion on a file with these curves (nobody but the maintainer has it); OpenCASCADE on the model E, the model B and the model A; whether the surfaces of model F that follow the chords are the true fillets (there is
no truth for them: they are within the limit of the facets and of the vertices, and the edges are within five tolerances of the chords, which are within a few thousandths of a millimetre of the truth if the contact is tangent, as a fillet's is);
the curves were checked against exact surfaces and the true surface of the synthetic plate in the tests, and against the fitted surface on the real models.

## Slice B, the writing side: what exists (2026-11-18)

Built on `bspline-write-dev` (the survey and the fit are slice A, untouched but for the two things the writing side asked of
them: `SurveyPatch::triangles`, the triangles of every patch, and the `pub(crate)` use of `LocalPatch`, `fit_local`, `BSplineSurface`
and `DEGREE` in `nurbs.rs`). Nothing changes when the option is off: with `--no-compact` the seven files of `samples/real-world` are
byte for byte those of `sw-dev` 5305661 but for the time of the header.

- **The face.** `Surface::Nurbs(i)` (`brep.rs`, a number in `Brep::nurbs`, `Brep::nurbs_faces`); `faces.rs::write_nurbs` writes
  `B_SPLINE_SURFACE_WITH_KNOTS('',3,3,((#p,..),..),.UNSPECIFIED.,.F.,.F.,.F.,(4,1,..,4),(4,1,..,4),(0.,..,1.),(0.,..,1.),
  .UNSPECIFIED.)` as the surface of an `ADVANCED_FACE`, after its control points (a list of rows along `u`), the knots scaled to
  [0, 1], bicubic and non-rational, with no `PCURVE`; the loops are the edges that are already in the file. The file is the same
  bytes for the same input.
- **The declared uncertainty.** `Brep::nurbs_mismatch` is the largest distance of a corner, or of a point along an edge (the two ends
  and four points between), of a face on a B-spline surface from its surface, by Newton's method from the point under the nearest
  control point; the writer declares four times the largest of the deviation, the distance of the end vertices of circles and curves
  from their curves, and this (the rule of the section on the boundary above: four times the largest distance). The chords that a
  patch ends in are off the surface by the sagitta of the mesh, **so this is not the 1e-3 of the fit but the distance of the chords**:
  0.0100 mm on the synthetic plate (the file declares 0.040), 0.0194 on the one patch of the model F that the library fits (0.078).
- **The path.** `Analysis::export_nurbs` (`solidify convert --nurbs[=TOL]`, one model, no `--report` or `--fit`): `nurbs::survey`, then
  `nurbs_faces.rs`: a patch is replaced only if it holds every face it touches whole (a flat facet of up to 12 triangles may lie in two
  pieces of a cut), its outline is a closed chain with no vertex visited twice, its loops are one outer loop and holes, the faces of
  the patch are in one shell, **and its chords are not farther than ten tolerances from the surface** (`MAX_OFFSET`: the file would
  declare four times that); otherwise it stays triangles and the reason is counted (`NurbsReport::kept`). The new face takes the loops
  that the replaced faces had towards the rest of the part (the neighbours keep their edges, so the shell stays closed), the sense of
  the face comes from the way its loops turn against the normal of the surface, the interior edges and the vertices that only they used
  are dropped, and the distance of every vertex of the mesh from the result is the larger of its old one and its distance from the
  surface (the `Deviation:` line). The fit is made again (`fit_local` gives the same surface as the survey).
- **The independent reader** (`step/testkit.rs`, tests only): an evaluator written from the textbook (Cox and de Boor, derivatives of the
  basis functions, the nearest point), the distance of every corner and of every point of every edge of the face from its surface
  within the declared uncertainty, and the volume and the area from the parameters that the loops enclose (Green's theorem along the loops
  of the integral along `u`, span by span, ten Gauss points, every side cut where it crosses a knot line). The cube with a hill on top has the
  volume of the closed form of the integral of a spline to 1e-6 (1.01822792, which OpenCASCADE says too). **Seven negative tests**: a
  corrupted file must be refused, and for the stated reason (a declaration that the edges do not keep, a control point lifted off
  its edges, a sense that the loops do not follow, multiplicities that do not add up, a degree that the knots do not follow, knots that span
  nothing, and a surface with no extent at the writer).
- **Numbers** (release build, one thread; OpenCASCADE through `scripts/verify_step.py --bsplines`, which counts faces on B-spline surfaces):

| part | `--nurbs` | faces | bytes | vertices within | edges within | OpenCASCADE |
|---|---|---|---|---|---|---|
| the bump plate of the tests, 40 by 30, 1,944 triangles on top | 0.001 | 869 to 6 | 1,094,486 to 59,138 (-94.6%) | 7.5e-4 | 0.0100 | the independent reader: volume 5e-4 of the mesh's, area 2e-3 |
| the bump plate of the command-line tests, 20 by 15, 864 triangles on top | 0.002 | 869 to 6 | 476,581 to 29,943 (-93.7%) | 1.4e-3 | 0.0047 | valid; volume 2.9e-5 and area 9.7e-6 from the STL's |
| a ring with a free-form top and a hole (4,000 triangles on top), tests | 0.002 | 4,202 to 202 | | 1.6e-3 | 0.0053 | the independent reader: volume 5e-4 of the mesh's, a face of two loops |
| model F | 0.001 | 5,390, no patch is replaced | | | | |
| model F | 0.005 | 5,390 to 5,344 | 3,351,181 to 3,333,919 (-0.5%) | 2.4e-3 | 0.0194 | valid; volume 6.4e-4 (7.6e-5 before), area 5.8e-6, bounding box 3.4e-3 |
| Model D (two patches of 230 triangles, 25 control points each) | 0.002 | 2,131 to 1,909 | 1,373,516 to 1,282,152 (-6.7%) | 3.9e-4 | 0.0084 | valid; volume 9.5e-5, area 1.0e-4 |
| Model C (six patches of 316 triangles in all) | 0.002 | 2,632 to 2,332 | 1,733,589 to 1,617,657 (-6.7%) | 1.9e-3 | 0.0076 | valid, 3 solids and a void; volume 1.4e-4, area 5.1e-5 |

  **The model F is the finding.** Its 20 patches at the default tolerance: 15 are skipped by the library as *surface wanders* (the two
  canal fillets of 1,994 triangles come out at 0.30 of the size of a facet, 0.49 mm from the facets; the limit is `max_off_mesh` = 0.2, an
  option of `StudyOptions`), 4 are too small, and one of 188 triangles (47 faces) is fitted with 25 control points but its outline is
  0.088 mm from the surface with the tight fit of 1e-3 (88 tolerances; 0.0194 mm with the coarser fit), so that file would declare
  0.35 mm: it stays triangles. With `--nurbs=0.005` it is replaced and the file is 17 KB smaller. **The patches that would shrink the
  model F are out of the library's reach today**, and the chords of the one that is within it are what the boundary work of the
  design note (intersection curves in place of chords) is for.
- **What the reader cannot read yet** (found on the way, not caused by B-spline faces: it fails the same on the files of `sw-dev`): the
  torus faces that end in chords with a seam (model F: "its seam goes 6.28 round the profile") and a cylinder with arcs on three
  circles (model D), so the whole model F is judged by OpenCASCADE and not by the independent reader; the reader judges model G, the
  Model C and the synthetic parts. **Its faces on B-spline surfaces alone** are read back from the real files by an ignored test
  (`verify_nurbs_faces`): the model F's one face (204.85 mm2, OpenCASCADE says 204.75; the file declares 0.0774 and every point of its
  edges is within it), the model D's two (328.19 mm2, the same as OpenCASCADE's) and the model C's six.
- **Not done, next:** `PCURVE`s for the B-spline faces (for the CADs that want them; Fusion did not), rational surfaces (the exact
  fillets of the design note), the boundary as curves (Blu's part), the layout of big components, and a verdict from Fusion on a file with
  B-spline curves for the edges (the M1 files, with straight edges, opened there on 2026-11-18: one solid each, editable).
