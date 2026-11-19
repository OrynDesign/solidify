# Walls: why surfaces stayed facets on real meshes, and what was done

Design note of the work of 2026-11-16 (branch `walls-dev`, by Scarlet, Team 1). It says, class by class, why the
recognisers of walls (`cylinder.rs`, `extrusion.rs`, `bands.rs`, `shapes.rs`, and `brep.rs` where a face had to be
built differently) left the walls of the maintainer's real meshes as facets, what was changed, what it gained, what
the first versions got wrong, and what is left. The numbers are those of `sw-dev` at the start of the day (the
baseline of `scripts/real_world_report.py`) and at 8987a0f, where `walls-dev` was merged. Nothing here was opened
in Fusion; every STEP file was judged by OpenCASCADE (`scripts/verify_step.py`) and by the tests of the repository.

## 1. The question

`samples/real-world/` holds seven models from real projects. Before this work their walls were mostly facets:
Model G (a bracket of 1,578 triangles with arcs, chamfers, counterbores and countersinks) was 503 faces of
which 477 were "bad" (a flat face of exactly two triangles, or of one: the facets of a surface that was not
recognised), with 5 cylinders and no cone. The assignment: find, class by class, why the recognisers leave a wall as
facets on a real mesh, fix each class in a principled way with a synthetic test that fails without the fix, and
measure again on the real models, the 88-conversion regression and the position battery (44 parts at 7 positions,
section 8).

## 2. Result

Faces (and `bad` = faces of one or two triangles; `recog%` = triangles that are in real faces), baseline -> `sw-dev`
8987a0f:

| model | faces | bad | recog% | what changed |
|---|---|---|---|---|
| Model G | 503 -> **91** | 477 -> **55** | 61.8 -> **94.0** | 60 planes, 12 cylinders, 4 cones; 15 triangles left |
| Model D | 2,888 -> 2,315 | 2,689 -> 2,109 | 60.4 -> 68.1 | cylinders 20 -> 29, cones 1 -> 4, free-form 6 -> 2 |
| Model C | (refused: cavities) -> 2,978 | 2,739 | 73.8 | the same changes; it converts since the cavities (Coral) |
| model F | 8,693 -> 8,716 | 8,579 -> 8,608 | 11.2 -> 11.0 | +23 faces are Olive's sliver rule; nothing of mine yet |
| model E | 76,637 -> 76,694 | 76,344 -> 76,420 | 7.6 -> 7.5 | +57 faces are Olive's sliver rule; nothing of mine yet |
| model A | 192,669 -> 192,669 | 191,456 | 5.5 | unchanged, on purpose (it is the canary of 4.6) |
| Model B | (refused: cavities) -> 154,970 | 154,937 | 0.1 | unchanged by this work |

Model G on the way, each number on the tree of its day: 503 -> 459 (the arcs of radius 14 as cylinders, 4.1); 459 -> 452
(the left notch fillet, 4.4); then, on `sw-dev` 3a97dad, which also had Olive's sliver rule and the other merges,
461 -> 91 (the counterbores and countersinks, 4.5).

Checks of the merged state, with the binary of the last commit:

* OpenCASCADE: model G valid solid, volume 9.1e-4 and area 5.3e-6 from the STL's (12 cylinders and 4 cones listed);
  Model D 2.0e-4 and 8.6e-5; model F 2.1e-6 and 5.3e-7; model C (3 solids) 8.1e-5 and 1.3e-5. The face
  reports of the model A, the model E, the model B and model F are byte for byte those of `sw-dev` before the merge, so
  their earlier verdicts stand; they were not run again.
* The 88 conversions of the regression: 0 differences. Tests: 969 passed, 0 failed, 10 ignored; fmt and clippy of the
  workspace clean.
* **The position battery: 0 of 308 conversions differ from the same part at the origin** (44 parts of
  `scripts/make_parts.py`, plain and turned, at 0, +100, +200, +300 mm in x, +600 mm in x and in z, and at
  (-250, 120, 60)). Against the baseline binary of the battery: 291 the same, 17 better, 0 worse; against `sw-dev` before the last
  commit: 301 the same, 7 better (the ovals), 0 worse. The items that Olive's note (`doc/design/tolerance-design.md`,
  section 8) lists as left over after his sliver rule (`domed` turned, `rounded_box` turned, the two `oval`s) are
  clean. With Olive's own 12 positions (44 parts x 12 = 528 runs, +100, +300 and +600 mm along each axis, (300, 300, 300)
  and the origin) 13 runs differ from the part at its own place, all of them the `offset` part (its numbers are on a grid
  of 6e-5, below the noise: 10 faces at its place, 134 at +100 y and +100 z; turned, about 400 everywhere but at its
  place), the same with the baseline binary and with `sw-dev` before the merge: not touched by this work.
* Declared deviation (largest distance of a vertex of the STL from the result): model G 5.0e-4 mm (7.2e-5 at the baseline:
  the step of 4.1 moved it, a corner of the radius-14 arc against its tangent flat; the later commits left it at
  5.0e-4); the `boundary_tolerance` of model G is 1e-3. Model D 5.4e-4 and model C 6.7e-4, the same before the
  last three commits.

## 3. What the recognisers do, in the words this note needs

`shapes::search` finds candidate surfaces in this order: free-form walls from the outline of a flat face
(`extrusion::outline_walls`), cylinders and the strips and rings they need (`cylinder::candidates_and_trims`), the
walls that were put off (`late_outline_walls`), free-form walls by marching (`extrusion::candidates`), cones, tori
and spheres (`bands::candidates`), saddle curves (`crossing::complete`), then `resolve`, then `merge_cylinders`.
`brep::build` turns what is left into faces and edges.

* **`resolve` is all or nothing, and mutual.** A candidate lives only if every triangle across its ring and across
  its sides belongs to a kept candidate or is a flat face the candidate can end against. The kept set is the
  greatest fixed point of that rule: two candidates that need each other both live, one that needs a candidate
  that dies dies too. A surface that is found but not confirmed is dropped silently and its triangles go back to
  being facets (`model G`'s arc of radius 14 was such a case, 4.1).
* **Two tolerances.** `Regions::tolerance` is that of the interior of a surface (four units in the last place of the
  largest coordinate, so it grows with the position); `Regions::boundary_tolerance` is the wider one of a corner on
  the edge where two surfaces meet (`doc/design/tolerance-design.md` 4.2: `max(tolerance, min(1e-3, 3e-5 * diagonal),
  2 * resolution)`, the same wherever the part sits). `STRICT` is 1.5 tolerances and `ROUGH` 3. The vertices of such
  an edge are 1.3e-4 to 6e-4 off both surfaces in model G: the exporter puts them on its own approximation of the curve.
* **Where an arc of a cylinder ends.** In rings (chords at one height, perpendicular to the axis), in lines along the
  axis against a flat face tangent to the cylinder (a fine cut), or in a chain of edges against something that cuts
  the axis obliquely (a cut, 4.4).

## 4. The classes

### 4.1 A run of arcs and flats is no spline (`a4a7b6b`)

`extrusion::outline_walls` made a free-form B-spline wall of every smooth run of the outline of a flat face that is
not one circle. A run made of arcs and the straight chords between them (a slot with short flats, a flat tangent to a
rounded corner) is what a designer draws with lines and arcs and what a CAD system edits as planes and cylinders; a
spline through it is neither. In model G the two arcs of radius 14 at its ends (8 facets of 3.7 degrees and a tangent
flat of 3 mm) were one spline each, and `resolve` killed it, because the bottom edge of the flat lies against a 45
degree chamfer plane that no candidate can be: 18 pairs and the 0.4 mm chamfer cones next to them (32 triangles,
found but unsupported) stayed facets. With the extrusions switched off both arcs came out as cylinders of radius
14.0004.

`made_of_arcs` sets a run aside when every corner of it is on an arc (at least eight corners within the rough
tolerance of one circle, `bands::circular_runs_from`; the outline is cut at its longest chord, because an outline that
is smooth all round has no real corner to cut at and a cut inside an arc finds it in two pieces), or, in an open run,
is the far corner of a chord at one end. The cylinder search takes the arcs; `late_outline_walls` marches over what
it did not take, so a run whose arcs are no flat facets still gets its wall. Model G 503 -> 459 faces, bad 477 -> 429,
cylinders 5 -> 7, cones 0 -> 2; model D: four free-form walls are cylinders now. The deviation of model G went from
7.2e-5 to 5.05e-4: the corner of the arc of radius 14.0004 against the tangent flat is that far off, a corner on a
boundary (the lead accepted it as under the 1e-3 ceiling).

### 4.2 The last facet of an arc is narrow (`592f71f`)

`cylinder::grow_group` asked every facet of a group to be within a factor of three of the median width. The angle of
an arc is rarely a whole number of the steps an exporter cuts it in, so it ends with what is left: a short last
facet, and the whole arc was refused. The stepped bore of the arch of model F has arcs of 57 and 63 facets of
0.2864 mm and one of 0.0459 (limit 0.095), so none of its cylinders (radii 6.1 and 7.1) was found. The facets at the
ends of an arc (those with one neighbour in the group) may be narrower than a third of the median now, never wider
than three times it; inside an arc and all round a ring the rule is as it was, and the turn between facets is still
told by the circle. No count changed: the model F cylinders are found now but `resolve` kills them, because the
cones and fillets they end against are not found yet (5.2).

### 4.3 A facet with a sliver in its strip, and the rescue that was lost (`d31f2a8`)

A facet whose region has a small triangle of another surface merged in (the first triangle of a dome beside the rim
of a pin) has corners off the cylinder: the sliver's. Between the strict limit (1.5 tolerances) and the rough one (3,
the limit while a group grows) the facet joins the group, and the final fit dropped it again. A dropped member broke
the strip, and a dropped seed ended the search for good (the links of the strip were marked as tried, with no trim
asked for): the cylinder and the sphere beside it were lost with every facet of the strip. Three of a hundred facets
with such a sliver, in a part moved 200 mm from the origin (the tolerance grows with the position and so does the
noise), were enough: Olive's `domed` turned at +200 mm was 8,756 faces, and every position from +100 to +600 mm gave
8,400 to 8,770.

The final fit keeps a facet that `slivers` recognises and the group is looked at without those triangles; if it is a
cylinder then, the group asks for them to be taken out (`Trim`), which `shapes::find` does before it looks again.

**The lesson of the lost rescue.** The first version of this change returned as soon as the boundary of the group,
read before the trim, failed. That is exactly where an older rescue lived (it runs when a group is refused for
triangles with a slanted edge that are small beside the rest of their region), and nothing at the origin or at +100 mm
runs it. The unit tests and the seven real models were green. The position battery found it at once: five
conversions at +600 mm went from 26 to 29 faces to about 8,400, because the strips there had been saved by the old
rescue. The final version, when the group is still refused, runs the old rescue with both lists of slivers (the known
ones and the slanted triangles) and takes their union. The rule behind it, for everyone who touches a decision that
is taken earlier than an old one: **keep what the old rule rescued, and look for it at several positions, because the
cases it saves are the ones where the tolerance and the noise meet, and those move with the position.** The test is a
strip of 960 facets (the sag of a facet is then a few tolerances, which puts the corner of the sliver between the two
limits; at 96 facets the test did not tell the versions apart) and fails with either half of the change taken out.
Result: `domed` turned at +100 and +200 mm 8,768 and 8,756 -> 29 faces; the battery 298 the same, 10 better, 0 worse.

### 4.4 Arcs that end against planes that cut them obliquely (`7aaa5b6`)

An arc of a cylinder (a fillet, a rounded corner) ends in two lines along its axis, against flat faces tangent to it,
and in two ends between them: a circle (a ring of chords at one height) or, where a plane that is neither
perpendicular nor parallel to the axis cuts it, an arc of an ellipse. The second was refused ("a slanted edge"): cuts
were collected only for rings. In model G the two quarter fillets of radius 1.0 of the notch (axis tilted 31 degrees, cut
by the top face and by a 45 degree chamfer plane) stayed 8 pairs each, and so would every rounded corner of a part
with a sloped face.

`cylinder::analyse_arc_cuts` reads the chains of cut edges of an arc: each runs from the end of one line along the
axis to the end of the other and has one flat face across it that cuts the axis obliquely, or triangles that are no
flat face (`chain_sides`, for `resolve` to confirm). An end whose neighbours are several flat regions is refused on
purpose: the facets of a sphere beside one of its strips are flat regions one beside another, and **a first version
that took them for ends found 241 bogus arcs on a dome that supported each other in `resolve`** (14 unit tests failed).
In `brep.rs` `crossing_segment` hands an open chain to the new `open_crossing_segment`: the corners of the chain
projected onto both surfaces, a thinned B-spline, its ends the two nodes of the chain. Test: a plate with a rounded
corner whose top and bottom are cut by tilted planes is 7 faces with one cylinder and two B-spline edges and the
exact volume to 1e-4; it was 18 faces. In model G the left notch fillet is a cylinder (459 -> 452 faces); the right one
has zigzag facets and stayed (5.1).

### 4.5 A countersink that cuts into the wall of a counterbore (`b7a49e7`)

The largest class of model G: two counterbores (radius 3, 3 deep, the wall a zigzag of triangles) have the 45 degree
countersink (0.4) of the neighbouring hole cut into their wall; 368 of the 477 bad faces were there, among them the two
cylindrical holes of radius 1.7 that end against the countersink (a circle is the edge of exactly two faces). Four
things stood in the way, one after the other:

1. `bands::march_pass` judged every corner of a marched group against 1.5 tolerances, and the vertices on the curve
   where the cone meets the wall are 1.3e-4 to 6e-4 off both surfaces (the tolerance is 8.4e-5). A corner on an edge
   that the group shares with another unit is judged against `boundary_tolerance` now (1e-3 for this part); the
   corners inside keep the strict limit.
2. The tiny triangles at the top of that curve (corners within the boundary limit of the cone, a few thousandths of a
   square millimetre) were refused while the group grew and stayed free, so the wall of the pocket had two sides that
   nothing owned. Free triangles beside the group that lie on its surface to within the boundary limit and face the
   way it does are taken in (not for spheres).
3. A cone refused any edge against a triangle that is no flat face: it takes cuts as a cylinder does now, and
   `analyse_cuts` no longer lists a flat face across a loop that is not one plane as a side to be confirmed.
4. `brep.rs`: a cone and a cylinder whose axes are parallel but not one line meet along a `Crossing` (a B-spline), not
   a circle; and a face that goes all round may have a loop of several edges (the bottom of the pocket: an arc of a
   circle and that curve): the seam runs from the vertex where the circles of the surface start to a vertex of the
   loop, and `Attempt::Align` turns the start of the circles of every surface on that line to a vertex of the loop
   when none is there.

**The size of the change in `brep.rs`.** The plan was about 60 lines, as a new function with a minimal hook. The
countersink needed about 250 lines in all (the open crossing of 4.4 and the four things above). The lead accepted
that on the evidence: OpenCASCADE on the four models that changed, the regression with 0 differences, 969 tests and
the battery.

Result: model G 461 -> 91 faces (bad 432 -> 55, recog% 65.6 -> 94.0), model D 2,892 -> 2,315, model C 3,099 ->
2,978. Test: `testutil::counterbore_beside_countersink` (a plate with a pocket and a hole whose countersink overlaps the
pocket's wall, zigzag triangles, the corners of the curve with an optional noise) at 150 mm from the origin, with the
corners of the curve 0 or 4e-4 off: 7 faces (3 cylinders, 1 cone, one B-spline) and the exact volume to 5e-5; it was
295 faces. With 2e-3 of noise, beyond the limit of the boundary, it is not recognised, and nothing is made up.

### 4.6 The tip of a small oval, and the curvature test (`cd338dd`)

Found by Olive's battery: the oval of `make_parts.py` was 6 faces at +300 mm and 21 to 26 at +600 mm (4 at the
origin). `extrusion::runs_of` takes three corners of an outline that are within two tolerances of a line for a
straight wall, which is a plane and ends the run. At the vertex where an exporter starts a closed curve it puts two
short edges: the middle corner of the tip of a curve of radius 0.8 with edges of 0.0198 mm is 2.4e-4 off the line of
its neighbours, which is a bend at the origin (a tolerance of 1e-6) and a line at 300 mm (a tolerance of 1.2e-4). The
two facets of the tip stayed flat faces.

A loop that has no corner and whose flat-looking stretches are short (no longer than four times the edges beside
them, the factor that makes one long edge a flat wall) is read whole, with those stretches taken for parts of the
curve, if every corner in a stretch turns at half the rate, at least, of the weaker of the two corners either side of
it (the turn over the mean length of its two edges: 71.8, 71.7 and 71.5 degrees per millimetre at the tip of the oval,
a radius of 0.8). A flat does not bend at all and fails the test. If nothing comes of the whole loop it is read run
by run as before (`outline_run`).

**The first version used the length alone and was wrong.** It took the straight sides of the letters on the base of
the model A (stretches of 1.2 mm between edges of 0.4) for parts of their curves; six of the thirteen free-form walls of
the model A, which are those letters, went back to flat faces (193,070 faces instead of 192,669) and `brep` gave two of
them up. The model A is the canary of this function: its free-form walls are the only ones in the seven models that
`runs_of` decides on. The curvature test leaves all seven models as they were. Result: the oval 6 -> 4 faces at +300
mm and at (-250, 120, 60), 21 -> 4 at +600 mm in x, 26 -> 4 at +600 mm in z. Tests: the tip at 0, 300 and 600 mm is 96
facets in one closed curve (94 without the change at 300 mm), and the same tip with its middle corner on the line
stays a flat (94 facets, an open curve).

### 4.7 Evidence kept out of the code

* **The pinch fan cut was not built (decided with the lead).** A flat region whose outline touches itself at a vertex
  is no disc with holes, and `brep::build` gives the whole region up (`doc/design/tolerance-design.md` 8, item 1: the draft is
  Olive's). I counted the planar regions that `brep::build` gives up in the seven models: 2 to 10 triangles each, a
  handful per model (model A 2, 10, 10, 2; model F 3, 5, 6, 7; model E 4, 3; model B 3, 2, 4, 6; model D 4; model G and
  Model C none), under 30 triangles a model. Only the repro `bump_d02.stl` of Lilac, which is synthetic, loses hundreds.
  Not worth a change of `planar.rs` that must keep the model A as it is.
* **The 21 extra faces of the model A in OpenCASCADE's reading are open and unexplained.** The file has 192,669 faces,
  302,615 edges and 109,950 vertices; OpenCASCADE reads 192,690, 302,657 and 109,971 (Mint's `verify_step.py`; 21 planar
  faces split by the reader). Not mine, low priority; perhaps outlines that touch themselves.
* **A part near the origin with the noise of a file written far away.** model G moved by an exact shift to (-147.7, 138.2, 0)
  (box +-27 mm) is 476 faces with the binary before and after this work, and 482 at (-120, 145, 0); at (-300, 300, 0)
  it is 91 and at z = 300 it is 89. The rounding noise of a file that was written at x = 175 (spacing 1.5e-5) stays when
  the file is moved, and the tolerance follows the new, smaller coordinates (4 units in the last place of 27 is
  7.6e-6): the same effect as the model F at the origin in `doc/design/tolerance-design.md` section 2. A known limit; no
  action. A real part written at the origin by an exporter was never tested: there is none among the samples.
* **The straight test stays in tolerances.** I did not make `runs_of` follow `Regions::noise`: the nodes that the
  neighbouring walls put on a straight edge are off it by the exporter's noise, not by rounding. Not tried.

## 5. What is left (not done, with the evidence)

The three items that the lead put after this note (the right notch of model G, the arch of model F, the model E's biggest
patch) were looked at with traces of the search (an instrumented copy of the core, not committed). None needed a
change that is small and safe, and all three wait for the same missing piece: a finder of surfaces from loose
triangles (Indigo's `fit.rs`, not merged then; it is merged and on by default since 2026-11-18, see
[rounds-design.md](rounds-design.md) section 8) with the exact ends of this note.

### 5.1 What is left of model G (91 faces)

15 triangles in two patches and 40 faces of two triangles, 36 of which are flat faces that really are two triangles
(the floor of the `pairs` metric for this part). What is not legit is about 23 triangles:

* **The right notch fillet** (12 zigzag triangles and four pairs, 20 triangles): the fillet of radius 1 with its axis
  parallel to (-0.513, 0, 0.858) that the left one (found, 4.4) has a twin of. By its triangles (read from the dump, not
  checked against the CAD) it lies between a flat face of normal -y (y = -143.257) and a tilted plane (normal
  (-0.858, 0, -0.513)), ending on the top face (z = 5.5) and on a 45 degree plane whose triangles are a fan from one
  vertex. **Why it is not found**: the search for cylinders works on flat regions, and of the ten facets of this
  fillet four are regions (pairs) and six are zigzag free triangles (12). The four pairs are a group of four facets;
  it is refused in `analyse_arc_cuts` (the trace says "4 members, 10 cuts"): the ends of the group along its axis lie
  against the zigzag triangles of the rest of the fillet, which are no flat face, so the chains of cut edges do not run
  from a line along the axis to another. The march of `bands.rs` needs a circle to start from, which an arc cut
  obliquely by two planes does not have. Taking the free triangles that lie on the group's cylinder into the group
  before its ends are read (as `march_pass` does since 4.5) would make it the fillet of the left one; not built:
  20 triangles on one model, and the free triangles beside a found cylinder that lie on it are none in model G,
  Model D, model C and the model E (counted), so nothing else would gain from it. It is the case of a finder that
  starts from loose triangles.
* **A sliver of three triangles** 0.03 mm wide at x = 121.2175 (the tip of an arc).

### 5.2 model F (8,716 faces, recog 11.0%)

The arch has a stepped bore: three arcs of cylinders about one axis (z, through (588.915, -249.300)), radius 6.1
(z = 12.4 to 15.1), 7.1 (16.1 to 18.8) and 6.1 (19.8 to 22.4), each 153 degrees (angles 13.5 to 166.5) in 57 or 63
pair faces whose corners are on the circle to 4e-5 (found as strips by a script outside the search, and as groups by
the search itself). The trace says all three are refused in `cylinder::grow_group`, at `analyse_arc_cuts` (the groups
of 63, 57 and 57 facets, 128 and 116 cuts), and what stops them is on both kinds of end:

* **At the four corners of every arc**: the last chord of each ring is 0.04 mm long and its end is 2e-3 mm off the
  height of the ring, where the fillet that closes the arc starts (the gap that `boundary_with` allows is four
  tolerances, 9.8e-4 at x = 590). That leaves four slanted edges per arc, the arc is read as having cuts, and the chains
  of cut edges are not lines between two lines.
* **Across the ends**: along the axis the arcs end against zigzag fillets (about twenty free triangles each, the normal
  turns by 30 degrees or more in a few of them), and at the rings against the 45 degree cones between the bands
  (112 and 100 free triangles, zigzag), none of which is a flat face or a candidate. `resolve` is a greatest fixed
  point, so the three cylinders and the two cones would confirm each other, as soon as the cones and the fillets exist
  as candidates.

So the arch needs the tiny slanted edges at the corners to be tolerated (a decision about the corner of a ring and a
line, in `boundary_with`) and the cones and fillets to be found from their loose triangles. The rest of model F is
organic: of its 201 strips of three or more pair faces linked by parallel edges, 150 have a circle fit that is no
circle (residual 0.09 to 0.17 mm) and axes that turn from strip to strip (a sphere or a torus cut in facets).

### 5.3 The model E (76,694 faces) and the split of the work with Indigo

Its biggest patch (30,880 triangles, one edge-connected component of bands of thin triangles, median edge 0.083 mm,
2.6% of its edges within two degrees of z) is a network of rolling-ball fillets, not walls swept along z (Lilac's first
reading of it was the other one). Indigo's fits to its vertices say torus 66%, cone 14.5%, cylinder 8.6%, sphere 2.5%,
none 7%: chains of tori of equal minor radius (0.3, 0.5, 1.0, 2.0) whose axes wander by up to 90 degrees (78 chains),
which is a canal surface along a space curve, not one analytic surface. The next four patches (5,484, 5,506, 3,568 and
3,545 triangles) are C-shaped rings round round bores; none is a sphere (a sphere fit has an rms of 0.5 mm). What stops
the circle-spine part is that `bands.rs` needs a known circle, the closed outline of a flat face, and here the flat
faces are cut by slots. Indigo has a finder from loose triangles (`fit.rs`: cylinder, cone, sphere, torus, no circle
needed; 298 candidates, 54 of which survive `brep`, because 1,034 of 5,238 chords fail the limit: a cap of 2e-3 against
facet sags of 3 to 4e-3 on fillets of radius 0.3, and the corners on the edges are noisier than the inside).

The split agreed with him: **he keeps** the bands on a circle, the chord fallback (`classify` arms for
`Boundary::Chords`, `chord_border`, the chord check after `cone_lines`) and `fit.rs`, which takes only units that no
other search took; **this note's author takes** the exact edges: bands along straight edges with their cuts, and the
mitres and junctions of two fillets in `brep.rs` (`classify` and `crossing_segment`), where the several flat regions
across one chain that `resolve` cannot judge are decided. An exact mitre curve will win over his chords. Not started.
The mitre of two equal fillets (178 faces against 10 in the review's list) is the clearest case: a chain with several
flat regions across it is refused in 4.4 on purpose (the facets of a sphere beside its strips), and a crease across the
chain (normals that turn by more than a few degrees, which sphere facets do not) would tell a mitre from them.

### 5.4 model D (2,315 faces)

1,839 triangles in 27 patches. The two largest (667 and 317 triangles) are on opposite sides, x = 13.5..27.5 and
x = -27.5..-13.5, y = -151.7..-103.7, z = 81.9..104.3; in the plots they are the arcs of the rounded corners of the base
and rings round two bores along y at (+-18, 93), with a gradient of normals. Not analysed beyond that: the searches for
cylinders, cones and extrusions leave them as they are.

## 6. Files outside the area of the branch

`bands.rs` (`march_pass`: the boundary-corner limit and the absorption of free triangles; Indigo was told through
the lead), `shapes.rs` (three lines in `search`), `brep.rs` (4.4 and 4.5), `planar.rs` (one attribute),
`testutil.rs` (two generators), `step/writer.rs` (tests), `tests/real_world.rs` (model G stays at 100 faces or less).

## 7. Lessons

* A rule that decides earlier than an old one must keep what the old one rescued (4.3); the unit tests and the real
  models were green and only the battery saw it.
* A test must fail without the change, and with either half of it where there are two (the strip of 960 facets, 4.3).
* A criterion in one dimension (the length of a stretch, 4.6) is not enough where a flat and a curve can look alike:
  look for what tells them apart (the curvature goes on across a curve and is zero on a flat), and keep a canary (the
  Model A's letters).
* A new reading of a loop or a run needs a way back (`outline_run` run by run, the old rescue with both lists):
  `brep` can still give a wall up much later, and nothing then restores the old result.
* Decide what a corner on a boundary may be off by from the part (`boundary_tolerance`), not from the position; and
  test the same part at 0, 300 and 600 mm.

## 8. How to repeat the checks

* `python scripts/real_world_report.py --bin <solidify> --step --json now.json --compare base.json` (the table of
  section 2).
* `scripts/verify_step.py <stl> <step> [--solids N]` on model G, model D, model F and model C (3 solids).
* The 88 conversions of the regression (14 parts of `scripts/make_parts.py`, plain and turned, `--shapes` and aligned,
  and the others of the gate), compared with a binary of `sw-dev` before the change.
* The position battery: the 44 parts of `make_parts.py`, plain and turned, each moved by an exact amount computed in
  `f64` and rounded once to `f32`, converted with `solidify info --report`, the faces compared with the part's own at the
  origin (or with a second binary). The scripts are in the session scratch folder, not in the repository; the method is
  that of `doc/design/tolerance-design.md` section 2.
* The instruments of the study: a dump of the mesh with the owner of every triangle (JSON), plots, and a traced copy of
  the core; they are scratch and are not committed.

## 9. Leftovers after the chords (2026-11-16)

`sw-dev` ac7335a, `info --report`; the families are those of Indigo's segment tables (made before the chords: the big groups
are the same ones, with the same sizes and places). `left` = faces of one triangle, `pairs` = planar faces of two.

* **model F**, 5,390 faces (8,716 before): 1,070 planar (962 pairs), 6 cylinders, 6 cones, 12 tori; left 4,296 in 105 patches;
  recog 55.3% (11.0). Groups: 692 + 617 triangles at x 579.6..581.1 and 530 + 364 + 289 at x 596.7..598.2, fillets of radius 1.2 whose
  axes wander by 33 to 36 degrees at the two ends of the arch (a canal surface, no single torus): a surface that follows a spine
  (NURBS). 329 + 319 + 323 at x 581..583 and 594.7..596.5: flanks of the arch, cones of 0.7 degrees and cylinders of radius 0.6
  (coaxial families): a finder from loose triangles. The three arcs of the arch (57, 57 and 63 pairs, radius 6.1, 7.1, 6.1, and one
  of 49, radius 10.3; about 230 pairs) are still refused in `analyse_arc_cuts`: their axial ends lie against zigzag fillets.
* **model E**, 75,456 faces (76,694): 8,759 planar (8,525 pairs), 29 cylinders, 35 cones, 5 tori, 4 spheres; left 66,624 in 83
  patches; recog 9.9% (7.5). 30,776 triangles (x 7.3..32.6): the fillet network, tori of radius 0.1 to 2.0 with axes that wander
  up to 90 degrees (canal surfaces): NURBS. 5,506 + 5,484 (the two end bores) and 3,568 + 3,545 (the middle bores): C-shaped rings of
  tori of radius 0.3 to 1.0 and cylinders of radius 1.7: `fit.rs`-style finder. 2,624 (x 20.9..32.1): tori R 4.0 r 1.0, 397 unexplained.
* **Model D**, 2,315 faces (the same): 441 planar (270 pairs), 29 cylinders, 4 cones, 2 free-form; left 1,839 in 27 patches; recog
  68.1%. 667 + 317 (x +-13.5..27.5): the radius-14 corner walls (100 and 109 triangles), bores of radius 3.1 and fillet tori of radius 4,
  joined by tangent junctions into one blob each, which no search can isolate: a finder from loose triangles with exact ends. 273
  (one torus R 8.5, r 4.0), 109 and 94 (tori of radius 1.5): the same finder.
* **Model G**, 91 faces (the same): 60 planar (40 pairs, 36 of them flat faces), 12 cylinders, 4 cones; 15 triangles: the right notch fillet
  (12 zigzag triangles beside four pair facets of one cylinder of radius 1) and a sliver of 3: taking the loose triangles that lie on the
  group's cylinder into the group would give 3 faces.
* **Tried and not safe: a long arc (16 facets or more) that ends against loose triangles that go on from it (to 15 degrees) and across
  chains of mixed flat and loose faces.** It finds the arch (model F 5,390 -> 5,216 faces, three cylinders about z, declared
  uncertainty 8.6e-3 unchanged) and gives the model E 10 cylinders and 2 cones (75,456 -> 75,174) but raises its declared
  uncertainty from 5.6e-3 to 1.4e-2, the model E file is no valid shape in OpenCASCADE (model F is valid; volume and area of both
  within 1e-4), and five unit tests fail (the fine sphere, the dome far from the origin, the torus with chords, the arc ends):
  strips of a sphere or a torus look like long arcs again. Reverted. What it needs is something that tells the neighbours of a
  fillet from those of a sphere's strip (half a day), or Indigo's finder. For the record, ac7335a itself: model F and the model E
  are valid solids in OpenCASCADE (volumes 7.9e-5 and 2.7e-5, areas 8.1e-5 and 2.9e-5 from the STL's).

## 10. The ends of an arc against several flat faces (2026-11-17, Jade, `edges-dev`)

Why: the maintainer's review of the model C (3 solids, 2,978 faces) showed its rounded walls as fine triangle strips. Read with
a dump of the owner of every triangle (scratch, outside the repository): of its 2,531 loose triangles about 940 are walls
that are **exact cylinders** (the corners lie on a cylinder to 1e-6 to 1e-3 mm) meshed as strips of single triangles that
zigzag between rows of points at different angles, so no two are coplanar and `cylinder.rs` has no flat facet to start from:
r = 14 (the rounded front of the base, axis z, 45 + 15 triangles at each end), r = 11.54 (the inner wall of the two posts, six
patches), r = 12 (their outer wall, with 45 degree chamfer cones, 151 triangles each), r = 5 (the pins) and a few smaller. The
census of section 9 did not list the model C at all.

What stopped them, from a traced copy of the core (scratch): the band march of `bands.rs` finds them (they are free triangles
on a circle: it starts from the arc in the outline of the flat top) and refuses them at the ends.

* **r = 14, the rounded front (4 patches, 120 triangles).** An arc of 70 degrees: a ring at the top, two lines along the axis
  against flat faces tangent to it, and at the foot a chain of cut edges that runs from one line to the other against **two**
  flat faces that cut the axis obliquely (34 and 11 triangles, a crease where they meet). `march_pass` called `analyse_cuts`,
  which knows only closed loops, and it gave `None` for an open chain; `analyse_arc_cuts`, which reads open chains, was called by
  `cylinder.rs` for facets that are flat regions and never by the march. And `analyse_arc_cuts` itself refused an end with two
  flat faces on purpose (4.4: the facets of a sphere beside one of its strips are flat regions one beside another).
* **The change.** In `march_pass`, for a cylinder, when `analyse_cuts` gives `None` the open-arc reading is tried
  (`analyse_arc_cuts`) and the ends are counted `rings + winding + chains == 2` as in `cylinder.rs`. `analyse_arc_cuts` takes an
  end with several flat faces across it if **each of them has at least three edges of the chain** (`MIN_CUT_EDGES`) and cuts the
  axis obliquely: a plane that cuts an arc has a good few edges of it, the facet of a sphere beside a strip has one or two.
  `brep.rs` needed no change: each (cylinder, plane) pair is its own chain and its own B-spline (`open_crossing_segment`).
* **Test**: `testutil::zigzag_corner_with_creased_foot` (a block with a rounded corner of radius 8 whose wall is a zigzag of 24
  points at the top and 20 at the foot, the foot cut by two tilted planes that meet in a crease at 45 degrees) is 8 faces, one
  cylinder, with the volume of the true quarter circle to 1e-4, at the origin and 150 mm away; it was 51 faces (the wall as 44
  triangles). It fails without either half of the change.
* **Result** (`edges-dev` on `sw-dev` 0c02deb; the model C at the maintainer's seven models): model C 2,978 -> **2,858** faces (the four
  patches are two cylinder faces: 120 triangles), declared deviation unchanged (6.7e-4), 3 solids and 1 void, valid in
  OpenCASCADE (volume 3.5e-5, area 5.0e-6); the model E 75,456 -> 75,407 (one cylinder of radius 0.5, 50 triangles), valid
  (volume 2.7e-5, area 3.0e-5, the same as before); model G, model D, model F unchanged; `regress.sh` 0 differences of 88;
  `--ignored real_` (the independent reader on the model C, the model B, the Bambu file and the survey) passes.
* **A chain across a perpendicular plane and a tilted one** (second commit of the day). Model D has four arcs (axis y, radius
  5.5 and 3.5) whose end is one chain of cut edges across a plane perpendicular to the axis (12 to 17 chords: an arc of a circle)
  and a tilted one (4 edges: an arc of an ellipse), which meet at a node. `boundary` had demoted the chords from a ring to cuts
  because the chain goes on from them; `analyse_arc_cuts` refused the perpendicular plane (a ring, not a cut). In a chain of
  several flat faces it is now taken (a plane along the axis is still a line, never the end of a chain; one perpendicular plane
  alone is still a ring). `brep.rs` again needed no change (a circle and a B-spline edge meeting at a node). Test:
  `testutil::zigzag_corner_with_stepped_foot` (foot `z = 1 + x/2` and `z = 3`, the two meet at 60 degrees on the arc): 8 faces,
  one cylinder, volume of the true quarter circle to 1e-4, at the origin and 150 mm away; it was 49 faces. The generator is
  now one function of two foot planes (`zigzag_corner`). Result: model D 2,315 -> **2,299** faces (two cylinders, 16
  triangles); the model C, the model E, model G and model F unchanged; OpenCASCADE valid on all five (model D volume 1.8e-4, area
  7.7e-5); `regress.sh` 0 differences; the ignored real tests pass.
* **An arc bounded by one closed loop of flat faces** (third commit of the day). When the rings of an arc go on into its cuts, the
  whole boundary is one closed loop of edges (a line along the axis, chords across the perpendicular planes at the top and the
  foot, and a lengthwise cut by a plane that is a little tilted: an ellipse arc), and the arc has fewer than two ends to count.
  `analyse_cuts` reads such a loop as a hole (winding 0), `rings + winding + chains` is 0 or 1 and the cylinder was refused. It is
  now a face bounded by its loop if `cylinder::is_a_patch_between_flat_faces` says every edge of the loop is justified by what lies
  across it: a flat face that no other surface took, for a slanted edge one that has at least three edges of the loop (a plane
  that cuts a surface has a good few edges of its curve, the facets of a sphere or a torus beside a strip have one or two:
  the revert of section 9 is why), and no loose triangles, curved neighbours or `sides` anywhere. Test:
  `testutil::zigzag_corner_cut_lengthwise` (the arc cut off by `y = 6 + 0.12 z`, five rows of nodes of their own): 7 faces, one
  cylinder, the volume to 1e-4 at the origin and at 150 mm; it was 214 faces. Result: model C 2,858 -> **2,806** (the r = 11.54 wall
  of the posts, two cylinders of 27 units), model D 2,299 -> **2,243** (the radius-7 bores, two cylinders of 29 units);
  Model G, model F and the model E unchanged; OpenCASCADE valid on all five (model C volume 4.3e-5, model D 2.0e-4 and area
  9.7e-5); `regress.sh` 0 differences; the ignored real tests pass; the declared deviation does not move (6.7e-4, 5.4e-4).
* **A pin with a flat: the D face and the chord that is no facet** (fourth commit of the day; found while writing the test of
  the next item). `brep::attempt` refused a flat face whose loop is **two edges, an arc of a circle and a line** (the cap of a
  D-shaft: a pin with one flat), so the cylinder was demoted with it: a pin of 60 quad facets with one flat was **183 faces and
  no cylinder** (it is 4 now: two caps, the flat, one cylinder; the check had allowed two edges only when one is a spline). And
  the march of `bands.rs` took the flat itself for a facet of the cylinder (its four corners lie on it) and went through it,
  and `wide_facets` then refused the whole wall: a flat face along the axis that takes up more than 30 degrees about it and whose
  middle is more than a twentieth of the radius off the cylinder (`CHORD_SAG`: a facet of 36 degrees) is a chord across it and
  the end of the wall, not a facet; the facets round the opening of a hole across a pin (also wide, but on the cylinder) and the
  loose triangles of the wall of a hole stay with `wide_facets`: a first version without the sag test broke
  `a_hole_across_a_pin_is_two_cylinders_that_meet_along_saddle_curves`. Tests: `a_pin_with_a_flat_is_a_cylinder_a_flat_and_two_caps`
  (quad wall, fails without the first half) and `a_zigzag_wall_that_ends_against_a_flat_is_one_cylinder`
  (`testutil::zigzag_pin_with_flats`, zigzag wall, 4 faces, volume to 1e-4 at the origin and 150 mm; it was 202 faces; and
  401 with only the exclusion of the chord and not the D face: the two go together). Result: model D 2,243 -> **2,131**
  (two cylinders of radius 3.5, 40 units each, and the loose triangles round them, -116); model C, model E, model G and model F
  unchanged; OpenCASCADE valid on all five (model D volume 2.1e-4, area 9.9e-5); `regress.sh` 0 differences; the
  ignored real tests pass; declared deviation unchanged.
* **Other patches of a cylinder that is found** (fifth commit of the day). The traces showed the rest of the model C's r = 11.54 wall
  (four patches of 29 and 35 triangles) and the pins' 52 loose triangles to lie on cylinders that are found, with nothing to
  start a march from (three chords against a perpendicular plane: no arc of eight corners in the outline of any flat face).
  `bands::candidates` now looks, when its queue is empty, at the loose triangles whose corners all lie on a known cylinder (the
  ones `cylinder.rs` and the marches found) and do not lie across its axis, groups them along their edges (at least six) and
  marches from each group as from a circle, with the same checks and the same ends as any march
  (`known_cylinder_seeds`; skipped above 1e8 triangles times cylinders). It also needed a rule that a face is one patch:
  the march starts from every unit across the outline of a flat face whose corners lie on one circle (the corners of the chords
  between two arcs do), so it could go over two patches that nothing joins and make one group of them, which `brep` cannot build
  (a face of two loops): the largest patch is the group now and the others are left for the march from the cylinder.
  Test: `testutil::zigzag_pin_with_flats` with two arcs between flats of 60 and 40 degrees (a long arc that is found from the top
  and a short one of four corners): 6 faces, two cylinders, the volume to 1e-4 at the origin and at 150 mm. (The test passes
  with the rule of one patch alone, because the short arc is also found from a ring seed here: it does not isolate the march
  from the known cylinder; the model C does.) Result: model C 2,806 -> **2,632** (six cylinders: the r = 11.54 wall four times, the
  pins' r = 5 twice; loose 2,357 -> 2,177; recog 77.0%), model E 75,407 -> 75,395 (a cone of 26 units that a group of two patches
  hid); model D, model G, model F, model A, model B unchanged; OpenCASCADE valid on all five (model C volume 1.5e-4, area 4.6e-5;
  model E 2.8e-5 and 3.0e-5); `regress.sh` 0 differences; the ignored real tests pass; declared deviation unchanged.
* **Not done, with the reason** (from the same traces): the r = 12 outer walls of the posts end against **loose triangles** (47
  edges: the small fillets of the windows), which is the chord and finder side (Garnet). The model G notch (a cylinder of radius 1 on a
  tilted axis: four pair facets that are refused and twelve zigzag triangles) is not found at all, so there is no known cylinder to
  start from; it stays. Fusion has not seen any of this.

### 10.1 In progress: the arch of model F, not done (2026-11-17, Jade; nothing of it is in the code)

Time-boxed look after Garnet's chord arm reached `sw-dev` (4a53436), with the rule that every edge of a loop is justified by what
lies across it and the 3-edge test for a slanted flat face. A traced copy of the core (scratch) says, for the four arcs
(radius 6.1, 7.1, 6.1 and 10.3; 63, 57, 57 and 49 facets):

* **Where they die**: `cylinder::grow_group`, `analyse_arc_cuts` returns `None` with **no fine cut at all** (63 facets, 128 cuts;
  57, 116; 49, 124): every chord of both rings has become a cut, because each ring goes on into slanted edges at its ends, and
  the whole boundary is one closed loop (winding 0) of chords and ends, not an arc with two rings. The slanted edges are the
  end facets, 0.04 mm wide against a median of 0.286: their corners are 2e-3 off the heights of the rings (z 16.0815 to 18.7521
  for the end facet, 16.0835 to 18.7502 for the others: eight tolerances at x = 590, where the gap of a ring is four, 9.8e-4,
  and the boundary tolerance 1e-3): the fillet that closes the arc starts there and the exporter's corners are on it.
* **A prototype** (patch kept in `<scratch>/work/jade/arch-wip.patch`, not committed): leave a narrow end facet (under a third
  of the median width, touching one other facet) out of the group when its corners are off the heights of the others by more than
  the gap and by at most a tenth of its width, and only when no other facet is off (so a sphere's strip, whose facets are not at
  one height, is not touched). The 7.1 arc (63 facets, 61 left) is then an arc with two rings and two lines against the dropped
  facets, and passes `grow_group`. `resolve` kills it: its rings have loose triangles across (the 45 degree cones of 112 and
  100 zigzag triangles between the bands) that are no candidate, and it has no side. The other three arcs do not match the rule
  (not traced why).
* **The cones are the next wall**: the marches from the rings of the arcs all end in `return None` of `march_pass`, on loose
  triangles beyond the end of the cone (the zigzag fillets: their corners lie on the cone profile, their normals agree with it by
  0.39 to 0.47 only). Letting the march drop such loose triangles for a cone (an experiment, not kept) takes it to the analysis of
  its ends, which fails there: across its rings are the facets of the other arcs, which are not candidates yet.

So the arch needs, at once: the arcs with their narrow ends (all four), the cones with loose triangles beyond their ends (the
bands of `bands.rs`: Garnet's side), the fillets at the ends of the arcs as chords or candidates, and `resolve` to confirm the
whole set. Nothing is gained by one of them alone (model F is 5,390 faces with each, checked), and the earlier attempt shows
the danger of taking the arcs without the rest. The next try starts from the four traces (the 57 and 49 facet arcs first).

