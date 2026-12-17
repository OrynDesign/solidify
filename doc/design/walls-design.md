# Walls: why surfaces stayed facets on real meshes, and what was done

> Local names in this page: model A is a small bracket with counterbored and countersunk holes and a notch with a fillet; model B is a part with rounded corners and bores that blend into fillets; model C is a hollow part (3 solids and 1 void) with a thin slit; model D is a clamp-like part with a stepped arched bore and filleted tab rims; model E is a large part with a network of thin fillets; model F is a hull-shaped organic model whose coordinates are rounded to a micrometre; model G is a sculpted articulated figure in a slicer 3MF (4 solids and 1 void). The models are not part of the repository: see [models.md](../models.md).

Class by class, why the recognisers of walls (`cylinder.rs`, `extrusion.rs`, `bands.rs`, `shapes.rs`, and `brep.rs` where a
face had to be built differently) left the walls of the real meshes of the reference models as facets, what was changed,
what the first versions got wrong, and what is left. Every STEP file was judged by OpenCASCADE (`scripts/verify_step.py`) and
by the tests of the repository.

Effect on the real models (faces, before to after this work; the later search by fitting is in [rounds-design.md](rounds-design.md)):
model A 503 to 91 faces (recognised triangles 62% to 94%), model B 2,888 to 2,131, model C (3 solids, 1 void) to
2,632; model D, model E, model F and model G are not touched by it. Model A, model B, model D and model C
are valid solids in OpenCASCADE with volume and area within 2.1e-4 of the STL's (model A 9e-4). The declared deviation of model A is 5.0e-4
mm (7.2e-5 before: a corner of an arc of radius 14 against its tangent flat is that far off, under the boundary limit of 1e-3).

## How the search works, in the words this note needs

`shapes::search` finds candidates in this order: free-form walls from the outline of a flat face (`extrusion::outline_walls`),
cylinders and the strips and rings they need (`cylinder::candidates_and_trims`), the walls that were put off
(`late_outline_walls`), free-form walls by marching (`extrusion::candidates`), cones, tori and spheres (`bands::candidates`),
saddle curves (`crossing::complete`), then `resolve`, then `merge_cylinders`; `brep::build` turns what is left into faces.

- **`resolve` is all or nothing, and mutual.** A candidate lives only if every triangle across its ring and its sides belongs
  to a kept candidate or is a flat face it can end against; the kept set is the greatest fixed point of that rule. A surface that is
  found but not confirmed is dropped silently and its triangles go back to being facets.
- **Two tolerances.** `Regions::tolerance` is that of the interior of a surface (four units in the last place of the largest
  coordinate, so it grows with the position); `Regions::boundary_tolerance` is the wider one of a corner on the edge where two
  surfaces meet (`max(tolerance, min(3.3e-5 * size, 14 * tolerance), 2 * resolution)`, `size` the diameter of the part;
  [tolerance-design.md](tolerance-design.md)). `STRICT` is 1.5 tolerances and `ROUGH` 3. The vertices of such an edge are 1.3e-4
  to 6e-4 off both surfaces in model A, because the exporter puts them on its own approximation of the curve.
- **An arc of a cylinder ends** in rings (chords at one height, perpendicular to the axis), in lines along the axis against a flat
  face tangent to the cylinder, or in a chain of edges against something that cuts the axis obliquely.

## The classes, and what was decided

1. **A run of arcs and flats is no spline.** `extrusion::outline_walls` made a free-form B-spline wall of every smooth run of
   the outline of a flat face that is not one circle; a run made of arcs and the chords between them is what a designer draws with
   lines and arcs, and what a CAD edits as planes and cylinders. `made_of_arcs` sets such a run aside (at least eight corners
   within the rough tolerance of one circle; the outline is cut at its longest chord) and the cylinder search takes the arcs;
   `late_outline_walls` marches over what it did not take.
2. **The last facet of an arc is narrow.** The angle of an arc is rarely a whole number of the steps an exporter cuts it in, so a
   short last facet refused the whole arc (the stepped bore of model D: facets of 0.2864 mm and one of 0.0459). Facets at
   the ends of an arc may be narrower than a third of the median, never wider than three times it.
3. **A facet with a sliver in its strip.** A facet whose region has a small triangle of another surface merged in has corners
   off the cylinder; the group is looked at without the sliver and asks for a trim. Three slivers in a hundred facets, in a part
   200 mm from the origin (tolerance and noise both grow with the position), turned a part of 29 faces into 8,756.
4. **Arcs that end against planes that cut them obliquely** (a rounded corner with a sloped face): `cylinder::analyse_arc_cuts`
   reads the open chains of cut edges, each with one flat face across it that cuts the axis obliquely; `brep.rs`
   `open_crossing_segment` gives an open chain a thinned B-spline whose ends are the two nodes. An end whose neighbours are
   several flat regions is refused on purpose, unless each has at least three edges of the chain (`MIN_CUT_EDGES`): the facets of a
   sphere beside one of its strips are flat regions one beside another, and a version that took them for ends found 241 bogus arcs
   on a dome that supported each other in `resolve`.
5. **A countersink that cuts into the wall of a counterbore** (the largest class of model A: 368 of 477 bad faces). Four things stood
   in the way: a corner on an edge shared with another unit is judged against `boundary_tolerance`, not the strict limit
   (`bands::march_pass`); free triangles beside a group that lie on its surface within that limit are taken in (not for spheres);
   a cone takes cuts as a cylinder does; and in `brep.rs` a cone and a cylinder with parallel but distinct axes meet along a
   B-spline crossing, not a circle, and a face that goes all round may have a loop of several edges (`Attempt::Align` turns the
   start of the circles of every surface on the seam line to a vertex of the loop).
6. **The tip of a small oval and the curvature test.** At the vertex where an exporter starts a closed curve it puts two short
   edges; the middle corner of the tip of a curve of radius 0.8 is 2.4e-4 off the line of its neighbours, which is a bend at the
   origin (tolerance 1e-6) and a line at 300 mm (tolerance 1.2e-4). A loop with no corner whose flat-looking stretches are short is
   read whole if every corner in a stretch turns at half the rate, at least, of the weaker of the corners either side of it (a flat
   does not bend at all). The first version used the length alone and took the straight sides of model F's letters for parts of
   curves: **Model F is the canary of this function** (its 13 free-form walls are the only ones in the seven models that
   `runs_of` decides on).
7. **The ends of an arc against several flat faces** (model C's rounded walls were exact cylinders meshed as zigzag strips of
   single triangles). In `march_pass`, for a cylinder, when `analyse_cuts` gives `None` the open-arc reading is tried; an end with
   several flat faces across it is taken if each has at least three edges of the chain; a chain across a perpendicular plane and a
   tilted one is taken (a plane along the axis is still a line, never the end of a chain; one perpendicular plane alone is still a
   ring); an arc bounded by one closed loop of flat faces is a face if every edge of the loop is justified by what lies across it
   (`cylinder::is_a_patch_between_flat_faces`): no loose triangles, curved neighbours or `sides` anywhere. A pin with a flat (the
   D face: a loop of two edges, an arc and a line) is accepted, and a flat face along the axis that takes more than 30 degrees
   about it and whose middle is more than a twentieth of the radius off the cylinder (`CHORD_SAG`) is a chord across it and the
   end of the wall, not a facet. Loose triangles whose corners all lie on a known cylinder are grouped (at least six) and marched
   from as from a circle (`known_cylinder_seeds`); a face is one patch, so the largest patch is the group and the others wait.

## Lessons (each cost a day)

- **A rule that decides earlier than an old one must keep what the old one rescued.** The first version of item 3 returned as
  soon as the boundary of the group failed, which is where an older rescue lived; the unit tests and the seven real models were
  green and only the position battery found it (five conversions at +600 mm went from 26 to 29 faces to about 8,400). The cases
  an old rescue saves are those where the tolerance and the noise meet, and they move with the position: test the same part at
  0, 300 and 600 mm.
- A test must fail without the change, and with either half of it where there are two.
- A criterion in one dimension (the length of a stretch) is not enough where a flat and a curve can look alike: look for what
  tells them apart (the curvature goes on across a curve and is zero on a flat), and keep a canary.
- A new reading of a loop or a run needs a way back (`outline_run`, the old rescue with both lists of slivers): `brep` can give
  a wall up much later, and nothing then restores the old result.
- Decide what a corner on a boundary may be off by from the part (`boundary_tolerance`), not from the position.
- The size of a change in `brep.rs` is hard to predict: a countersink planned as 60 lines took about 250.

## Decisions not to build, and things not explained

- **The pinch fan cut was not built.** A flat region whose outline touches itself at a vertex is no disc with holes, and
  `brep::build` gives the whole region up: 2 to 10 triangles each, under 30 triangles a model on the real models. Only a
  synthetic repro loses hundreds. Not worth a change of `planar.rs`, which must keep model F as it is.
- **The 21 extra faces of model F in OpenCASCADE's reading are unexplained** (the file has 192,669 faces, OpenCASCADE reads
  192,690: 21 planar faces split by the reader; perhaps outlines that touch themselves). Low priority.
- **A part near the origin with the noise of a file written far away** (model A shifted exactly by (-147.7, 138.2, 0) is 476 faces, at
  (-300, 300, 0) 91): the rounding noise of a file written at x = 175 stays when the file is moved and the tolerance follows the
  new, smaller coordinates. A known limit; a real part written at the origin by an exporter was never tested.
- The straight test of `runs_of` stays in tolerances and does not follow `Regions::noise` (the nodes of the neighbouring walls
  on a straight edge are off it by the exporter's noise, not by rounding). Not tried.

## What is left

- **Model A (91 faces): the right notch fillet** (12 zigzag triangles and four pairs: a cylinder of radius 1 on a tilted axis, twin of
  the left one that is found). The four pair facets are refused in `analyse_arc_cuts` because the ends of the group lie against
  zigzag triangles, which are no flat face, and the march needs a circle to start from. Taking the loose triangles that lie on
  the group's cylinder into the group before its ends are read would find it; not built (20 triangles on one model, nothing else
  would gain). It is a case for a finder from loose triangles, which is `fit.rs` now.
- **The arch of model D** (stepped bore: arcs of 153 degrees, radii 6.1, 7.1, 6.1 and 10.3, 49 to 63 pair facets each,
  corners on the circle to 4e-5). They die in `analyse_arc_cuts`: the end facets are 0.04 mm wide and their corners 2e-3 off the
  heights of the rings (eight tolerances where the gap of a ring is four), so every chord of both rings becomes a cut and the
  boundary is one closed loop; and across the ends are zigzag fillets and 45 degree cones of 100 to 112 loose triangles that are no
  candidate. The arcs, the cones with loose triangles beyond their ends, the fillets and `resolve` would have to be found at once;
  nothing is gained by one alone. A prototype that leaves a narrow end facet out of the group made the 7.1 arc pass `grow_group`
  and `resolve` killed it.
- **Tried and not safe: a long arc (16 facets or more) that ends against loose triangles that go on from it and across chains of
  mixed flat and loose faces.** It found the arch (model D 5,390 to 5,216 faces) and gave model E 10 cylinders, but raised
  its declared uncertainty from 5.6e-3 to 1.4e-2, the file of model E was no valid shape in OpenCASCADE and five unit tests failed:
  the strips of a sphere or a torus look like long arcs again. Reverted. It needs something that tells the neighbours of a fillet
  from those of a sphere's strip.
- **Model E's fillet network** (30,876 triangles of bands of thin triangles, median edge 0.083 mm) is a network of rolling-ball
  fillets, not walls swept along z: chains of tori of equal minor radius (0.3, 0.5, 1.0, 2.0) whose axes wander by up to 90
  degrees (canal surfaces). The C-shaped rings round its round bores (5,500 triangles each at the two ends, 3,500 in the middle)
  are tori and cylinders of radius 1.7. `bands.rs` needs a known circle, the closed outline of a flat face, and here the flat
  faces are cut by slots. The mitre of two equal fillets (178 faces instead of 10 on a block with rounded top edges) is the
  clearest case: a crease across the chain (normals that turn by more than a few degrees, which sphere facets do not) would tell a
  mitre from the facets of a sphere.
- **Model B**: about 1,800 triangles in 27 patches, the largest two (667 and 317) the arcs of the rounded corners of the
  base and rings round two bores along y, joined by tangent junctions into one blob each, which no search can isolate.

## How to repeat the checks

- `python scripts/real_world_report.py --bin <solidify> --step --json now.json --compare base.json`: faces, bad faces and
  recognised share per model against a baseline.
- `scripts/verify_step.py <stl> <step> [--solids N]` on model A, model B, model D and model C (`--solids 3 --voids 1`).
- The 88 conversions of the regression (14 parts of `scripts/make_parts.py`, plain and turned, `--shapes` and aligned),
  compared with a binary from before the change.
- **The position battery**: the 44 parts of `make_parts.py`, plain and turned, each moved by an exact amount computed in `f64` and
  rounded once to `f32` (0, +100, +200, +300 and +600 mm in x, +600 mm in z, and (-250, 120, 60)), converted with
  `solidify info --report`, the faces compared with the part's own at the origin. At the end of this work 0 of 308 conversions
  differed (the `offset` part, whose numbers are on a grid of 6e-5 below the noise, differs at some positions: not touched by it).
  The scripts are scratch, not in the repository; the method is that of [tolerance-design.md](tolerance-design.md).
