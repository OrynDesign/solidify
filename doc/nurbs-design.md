# NURBS patches: can free-form regions become B-spline faces?

Design note (2026-11-16, branch `nurbs-dev`), written after the feasibility study and before any
code: the question, what was measured, the method that worked, its limits and the plan with its
price. **What is built:** slice A of the plan below, the library `openstl_core::nurbs` (`crates/openstl-core/src/nurbs/`: the
surface, the fit, the parametrisation, the check in both directions, the study of a patch and the survey of the free-form
regions), merged into `sw-dev` as `74f7e8b`; **nothing calls it**, so no output, no option and no STEP entity changes (the section
"Slice A: what exists" at the end says what is in it). **Not built:** slice B (the B-spline face in the STEP file, an opt-in
`--nurbs`) and slice C (the layout of big components), which are held until the maintainer says whether Fusion opens a
trimmed B-spline face whose edges are 3D curves without pcurves. The rest of this note, up to the last section, is the study as it was
written, before any code. The prototype was Python with numpy and OpenCASCADE and is not in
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
- **Fusion has not opened any file of this kind.** A trimmed B-spline face whose edges are 3D curves
  without pcurves, and edges that are only tolerant to 1e-3, are new; the free-form walls of M5 were
  exact. The behaviour stays off until he has tried one. A four-file kit (the plate and the
  model F, with and without B-spline faces) was made for that and costs him ten minutes.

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
`openstl_core::nurbs` (`crates/openstl-core/src/nurbs/`) is a library that nothing calls: no output,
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
any surface, come out at 0.21 and 0.24 and are skipped; the limit is an option.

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
