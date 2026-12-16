# NURBS patches: free-form regions as B-spline faces

> Local names in this page: model A is a clamp-like part with a stepped arched bore and filleted tab rims; model B is a part with rounded corners and bores that blend into fillets; model C is a hull-shaped organic model whose coordinates are rounded to a micrometre; model D is a sculpted articulated figure in a slicer 3MF (4 solids and 1 void); model E is a hollow part (3 solids and 1 void) with a thin slit; model F is a small bracket with counterbored and countersunk holes and a notch with a fillet; model G is a large part with a network of thin fillets; `CAD part N` is a part of the maintainer's set of 46 CAD parts; `corpus part N` is one of the 65 meshes of the maintainer's corpus. The models are not part of the repository: see [models.md](../models.md).

Every triangle that no recogniser takes is a face of its own in the STEP file (about 850 bytes
each), so a smooth region of 150,000 triangles costs 130 MB, and a heap of triangles cannot take a fillet or
a shell. A CAD holds such a region as a few trimmed B-spline surfaces. This note records how the patches are
found and fitted, what the writer does with them, the limits, and what is left.

## What is built

- **The library** `solidify_core::nurbs` (`crates/solidify-core/src/nurbs/`): the bicubic surface (`surface.rs`),
  the fit (`fit.rs`), the parametrisation (`param.rs`), the checks in both directions (`check.rs`), the study of
  one patch (`study.rs`), the survey of the free-form regions of a model (`survey.rs`) and the edges of a patch
  (`boundary.rs`).
- **The writer**: `solidify convert --nurbs[=TOL]` (experimental, one model, no `--report`, no batch; the default
  tolerance is 0.001 mm) replaces the patches of the survey by faces on B-spline surfaces (`Surface::Nurbs` in
  `brep.rs`, `nurbs_faces.rs`, `faces.rs::write_nurbs`). It takes the search of the plain conversion (`fit`). Without the option nothing changes in any file. An independent evaluator in `step/testkit.rs`
  (tests only) reads the faces back: the distance of every corner and edge point from the surface, the volume and
  the area; seven negative tests check that a corrupted file is refused for the stated reason.
- **Cut, choose, guard.** A patch that fails for a reason that smaller pieces may not have (its surface wanders or
  leaves the facets, its outline is too far from it, it crosses the plane of a flat face) is cut into pieces by a fraction of
  its reach, every flat facet face going wholly to the piece that holds most of its triangles, five times at most, and the
  pieces are tried in its place; the pieces that touch are then joined again, two at a time, wherever the patch of the two passes
  the same checks and its edges are no farther from it than those of either, so that the file declares no more (`join`): the edge between two surfaces fitted apart is a crease of up to a degree in the file where the part has
  none (on the 46 CAD parts of the truth bench the B-spline faces went from 2,158 to 1,959). Of the surfaces that result the ones that take the most faces for what they spend of two
  budgets (3e-4 of the area of the mesh and 5e-4 of its volume, the fractions of the 1e-3 that the checks of the part allow
  a curved face) are written first. Whatever is written passes the checks below and, as the last one, that no edge of the
  file is run along twice the same way (a face that is, stays triangles).
- **Walls and the fit budget** (4 December). A flat face of up to 12 triangles with an edge over 4 times the median longest edge of its
  loose neighbours is a wall, not a facet (the sag goes with the square of the length; 3 to 6 give the same files, 2 and 8 lose
  faces); where a cut fails the patch is also tried without its walls (`peel`, whose planes close only such patches) and what takes
  more faces off the file is kept; five cuts, not three. `--nurbs` takes the normal fit budget (two shares) only where it leaves
  clearly fewer faces (`planar::MIN_GAIN`) than one share (`analyse_for_nurbs`): alone it takes cylinders back to facets (+13.8%
  faces on a dev model) and leaves a dome face that the box check of OpenCASCADE misses. 30 CAD parts 17,954 to 9,951 faces (heaps
  77 to 59), 46 truth parts 99,708 to 87,675, dev half 159,730 to 157,130; CPU 1.34 at the median, 1.42 in total (walls and cuts
  alone 1.03 and 1.54). Not done: thin ribbons that wander, outlines along free-form and analytic faces, one search for both budgets.
- **In Fusion** (2706.1.17): the files of model A with B-spline faces and with B-spline curves for the edges,
  written by Solidify, open as one solid each; chamfer, fillet and Press/Pull work on the B-spline edges and faces;
  no warning; volumes 1,302.0 and 1,296.787 mm3, as predicted (the lower one is the file whose three large patches
  are B-splines: see "The volume"). Earlier, hand-made faces (with and without `PCURVE`, non-rational and rational)
  and six Solidify files (plate, model A, model B, each plain and with `--nurbs`) also opened as one solid.
- **Not built**: `PCURVE`s (Fusion does not need them; the mitigation if another CAD complains is a 2D B-spline in
  the parameter square for each edge, which the fit already knows), rational surfaces, shared exact edges between
  the patches of a cut, corners as exact edges.

Most curved faces of the real models are still triangles: see the limits below.

## Decisions and why

**A smooth component is not a patch.** A tensor-product surface covers a square of parameters. One
parametrisation of a component of 150,000 triangles (the hull of model C) is hopelessly distorted, and one patch for
the whole skin leaves 0.65 mm of error. The component is cut into patches of a few hundred triangles **by shape**:
farthest-point seeds and Voronoi growth in a metric where crossing a bend costs its dihedral angle in degrees on top
of the hop. The layout by size (3,000 triangles each) gave folded maps (13 of 52 patches) and missed the tolerance
on 15 patches; the layout by shape gave no fold, all patches in tolerance and half the control points. The cuts
between patches are artefacts of the method, not features of the part.

**Parametrisation: LSCM** (least-squares conformal map, free boundary, the two farthest boundary vertices pinned,
conjugate gradient on the normal equations). On a test patch it needed 110 control points for 1e-3 where a
harmonic map needed 196 and a projection on a plane did not get below 1.3e-2. A patch that is a height field over a
plane (a fillet along an edge) could use the projection, which is as good and needs no solver; it does not.

**The fit**: bicubic B-spline by least squares on the vertices, a small fairness term (second differences of the
control net), knots inserted where the error is largest, parameters corrected by foot-point projection (three rounds
of Gauss-Newton). The normal equations are banded: a banded Cholesky, no dependency, no `unsafe`, fixed iteration
counts, so the same input gives the same bytes. A clean CAD tessellation needs about 0.1 to 0.4 control points per
vertex at 1e-3 (a control point is about 92 bytes in the file); a sculpted mesh needs up to 1 per triangle.

**The nearest point is damped** (a step is halved until it does not take the point farther): an undamped
projection sometimes failed, which showed as a distance of 1.2 mm to a surface that was within 5e-5 of the vertices.

**The tolerance is the resolution of the file.** Every coordinate of model C is a multiple of 0.001 mm (noise
of 5e-4 per coordinate, 8.7e-4 at worst), so no honest fit goes below 1e-3 to 2e-3 on it, and the planar tolerance
of 2e-5 can never hold on its tilted faces. Model D is clean but rough at 1e-3 to 3e-3. A tolerance matched to the
roughness of the mesh is the knob that matters.

**Check in both directions, and densely.** The flat facets of a CAD tessellation cut inside the true surface by
their sagitta, and a surface fitted to the vertices is closer to the true surface than the mesh is: the
surface is the smooth shape through the vertices, so the volume and the area change by the sagitta of the facets times
the area. Between sparse vertices a least-squares surface can wander (long thin triangles along an outline), and
taking samples on the facets does not help (they sit on the chord, not on the surface). So the library skips a patch
whose surface is farther from a facet than 0.2 of the facet's longest edge (`StudyOptions::max_off_mesh`; a smooth
surface through the vertices is about `h*h/(8r)` from a facet of edge `h`, so 0.2 is a turn of more than a radian over one facet),
after smoothing it harder first (fairness weight 1e-6, then heavier: this is what accepts the canal fillets,
which wiggle only because they are not smooth). The survey checks 3 points to a side of every triangle; **the
writer checks 12** (`DENSE_SAMPLES`) and keeps a patch that fails as triangles: correctness before gain.

**The edges of a patch.** The outline is a chain of mesh edges that the neighbours share, and a chord is not on the
fitted surface where the mesh is coarse (a 3 mm chord can be 0.1 mm off). For a run of the outline against one
recognised plane, the edge is the **curve where the plane cuts the surface**: points of the chords moved onto both
by Newton's method, a cubic B-spline through them (`B_SPLINE_CURVE_WITH_KNOTS`, `boundary.rs`); a curve costs about one
control point per mesh edge. The writer puts one use of the new edge in place of the chords in the loop of the new
face and in the loop of the flat face across; a run for which this does not hold keeps its chords. Where the
plane is nearly **tangent** to the surface (under 3 degrees: a fillet blends tangentially) there is no cut (the
intersection of two surfaces that touch is ill conditioned), and the chord is the right edge: it is within `s*s/(2r)`
of the true surface. The surface must then follow the chords: `fit_with_edges` fits it again to the vertices and to
points of those chords (refit refused when the vertices or the facets cannot hold; 135 of 145 refits were taken
on the seven models). A writer calls `fit_with_edges`, never `fit_local` then `outline_edges`. Positions
in the patch are in the frame of the mesh (a writer adds `Mesh::offset`); the first and last control points of a
curve are the corners exactly as the B-rep has them. Edges against a curved face (cylinder, cone, torus, sphere) are
not cut, only against flat faces.

**The uncertainty the file declares** is four times the largest distance of a corner or edge point from its surface
(`Brep::nurbs_mismatch`), not the 1e-3 of the fit. A patch whose chords are farther than ten tolerances from the surface
(`MAX_OFFSET`) stays triangles, so the declared uncertainty is at most 0.04 mm at the default tolerance; the plain
files declare 7e-5 to 9e-3. The chords against no plane are followed (the surface is fitted again to points of them) from a
quarter of that distance (`FOLLOW_OFFSET`): waiting until one was ten tolerances off left most parts declaring four times
that. Limiting every edge to a quarter of it (a declared 0.01) was measured too: it keeps most of the faces of the other
models and none of the gain on model B (1,978 faces against 1,399) and model E (2,488 against 2,242).

**A surface is kept only where it follows the mesh between its vertices.** The declared uncertainty measures the vertices
and the edges, and a surface can pass through every vertex and leave the mesh between them: the check of 0.2 of the longest
side of a facet let faces out that were 0.1 to 0.55 mm from a mesh that was within 0.002 of the true part (the CAD part
meshed finely, `scripts/truth_bench.py`). The writer now measures the final patch as `scripts/check_fidelity.py` does: points
on the surface (five to a side of every triangle, twelve where that comes within a third of the limit, more where the knots
are close), the exact distance to the nearest triangle, and the same for points of the mesh to the surface. What is allowed
at a point is a sum of terms, each a multiple of a size that the data give: twice the largest distance of a vertex of the
patch from the surface (the surface is fitted to the vertices, it does not go through each), the distance of the edges of
the patch (a quarter of what the file declares), twice the sag of the triangles (`facet_sags`: a smooth surface through the
corners of a facet bulges out of it by height times turn over eight across each edge, summed, and along a chain of
creases that turns, as for a circle of N segments; an edge that turns by more than the survey's crease angle gives none)
and the noise of the numbers of the mesh. A patch over the limit is cut and tried again, then stays triangles. On the ten
parts of the bench (coarse and medium meshes) the farthest B-spline face from the true part went from 0.34 and 0.55 mm to
0.031 and 0.026 (the mesh itself is 0.033 and 0.021 off), and `check_fidelity.py` passes the 16 of 20 outputs that it did not
fail already in the default mode (the four others fail the volume of the coarse mesh, 1.1e-3, with or without `--nurbs`).
A surface that twists (two crossing ripples) is off its facets by up to three times the sag that the turns say, and the
check takes it for a surface that wanders: those patches stay triangles.

**`--nurbs` follows the default search.** The search by fitting finds exact cylinders, cones and tori (model A's 111 cylinders, 20 cones and 20 tori), and a B-spline face is an approximation, so exact first. With the
fitting `--nurbs` gives fewer faces on every model (model A 2,055 to 1,726; model E 2,612 to 2,201; model B 2,091
to 1,869). `--nurbs --no-fit` was the way to get model A's three large B-spline faces (the two canal fillets
and the tab rim: 3,351 mesh faces became 3 faces, with 8 edge curves); the option is gone.

**The STEP entity**: `B_SPLINE_SURFACE_WITH_KNOTS`, bicubic, non-rational, knots scaled to [0, 1], as the surface of an
`ADVANCED_FACE` whose loops are the edges already in the file, no `PCURVE`. OpenCASCADE reads it as valid.

**A patch is replaced only if** it holds every face it touches whole (a flat facet of up to 12 triangles may lie in
two pieces of a cut), its outline is a closed chain with no vertex visited twice, its loops are one outer loop and
holes, its faces are in one shell, its outline does not come within a tolerance of itself (two parts of it that far apart
along it are one place to the file: OpenCASCADE joins the vertices and the face is a loop that crosses itself, which made a
solid invalid on a model of the corpus), it passes the check of the sag and `MAX_OFFSET`. Otherwise it stays triangles
and `NurbsReport::kept` counts the reason (`convert` prints it).

## Blends: the strips that one ball radius explains (`blend.rs`, `blend_surface.rs`)

A fillet or a round in a CAD is two faces and one radius: the ball of that radius that touches both. Where the loose
facets of a survey patch are such a strip between two recognised faces, `--nurbs` makes them one face on the tube of the
ball, a B-spline surface that is that tube and no fit to the vertices, with the contact curve of the ball as the edge
where the outline runs along a blended face.

- **Detection** (`blend::find`). The spine is where the two faces, moved by the radius towards the side of the ball, meet;
  a vertex `v` is on the blend when the nearest point `c` of the spine is a radius away. `c` solves `d_A(c) = s r`,
  `d_B(c) = s r` and `(v - c) . t(c) = 0` (Newton with `solve3`, `t` the cross product of the normals), and `|v - c| - r`
  is the distance of `v` from the blend. With `|c - v| = r` in place of the last equation every radius below the true one
  has a solution for every vertex (87% of the vertices of an OpenCASCADE fillet at 0.8 of its radius): no minimum. The radius
  is the one free number: for every pair of faces across the patch (16 at most, the biggest first) and both sides, the
  radius that puts most vertices on the blend (a soft count, from a scale of 30 limits down to 1), then the facets all of
  whose corners are on it are one strip, and strips are taken one after the other.
- **Thresholds, all derived.** On the blend is within twice the limit the program holds a corner to (the tolerance inside
  a face, the boundary limit on an edge: 3.3e-5 of the diameter of the part, at most 14 tolerances,
  [tolerance-design.md](tolerance-design.md)). A strip needs four vertices inside it that agree (the radius is one free number:
  three more than it can fix) and two corners on each face to the limit; the faces turn by ten degrees at least
  (`GRAZING_SINE`, as in `brep.rs`) and by less than a fold back. The radii run from the shorter edges of the mesh of the patch
  (a smaller ball is not seen) to its second extent over the sine of ten degrees (the arc of a blend that turns by the least
  angle is as long as the strip is wide). A flat facet joins a strip when its corners are on the tube; the faces across are the
  curved ones and the flat ones of more triangles than a facet (`max_facet_triangles`).
- **The tube** (`blend_surface::tube`). The spine is marched from one end of the strip to the other (a step along the tangent,
  then back onto both moved faces, the spine turning by six degrees a step at most); the section at every station is the arc
  of the ball between its two touching points, in cubic arcs of a quarter of a right angle at most (a cubic Bezier is within
  4.3e-6 of the radius at 45 degrees, 2.7e-4 at 90 and 1.5e-3 at 120: no rational form is needed); the rows of control points are
  interpolated along the spine by one cubic B-spline, and the surface is checked against the tube between the stations
  (within the tolerance, or the stations are closed up, three times).
- **Where it replaces.** In `with_nurbs`, a patch that is not one fitted face already, or that the tubes cover whole, gets its
  tubes (`blend_replacements`); nothing changes without `--nurbs`. The outline of a tube is the chain of mesh edges, as for a
  fitted patch, but a run along one of the two blended faces is one B-spline edge, the contact curve of the ball, in the loop of
  the tube and of the face across it, when the curve stays within ten tolerances of that face.
- **Results.** Model A with `--nurbs`: 775 faces to 485 with 9 tubes (radius 0.298 once and 0.600 eight times, the arch),
  valid in OpenCASCADE, the deviation and the declared uncertainty as before, 13% fewer bytes. Model B, model E, model F,
  model G and the dev half of the corpus give the files they gave: a tube is taken only where its outline is no farther from
  it than the file already declares (`floor` in `with_nurbs`), and theirs would have raised it (model E's two, radius 1.0,
  would have taken it from 3.7e-3 to 3.4e-2). A prototype (not in the repository) found that on model A one radius
  explains 65% of the triangles of its strips at the limits of the program and 73% at twice the boundary limit, with the radius
  constant along every strip; the rest are corners where three faces meet, strips with fewer than four vertices inside, and
  strips whose faces are fragments of the same fillet.
- **Limits.** A strip whose spine turns by half a turn or more, or closes on itself (a ring), is not built (its ends are the
  centres farthest apart); a corner where three faces meet stays triangles. The strip of model A of radius 1.2 (38 facets
  on a cylinder of radius 10 and one of radius 3) is refused for one chord, 12 micrometres off the tube against a fragment of
  the same fillet: the contact curve cannot end at a corner that far from it, and letting go of the facets at that corner leaves
  an outline that touches itself. The wall of a hole that a fillet cuts (CAD part 1) is not found, the other face of the
  fillet being that wall, which is loose. The loose region of model G is no blends: 11% of its loose triangles touch a
  recognised face and 32% are within two facets of one, and no tube of one radius fits its windows.
- **`--blends`: the tubes alone** (`StudyOptions::fit_patches` off: no patch is fitted; a tube is taken only where it makes
  the file smaller and raises neither the declared uncertainty nor the largest deviation; with no tube the file is the plain
  one byte for byte). Over the 46 truth parts: medium mesh 3 change (219,744 faces to 214,667, -2.3%; CAD part 2 -51% with 39
  tubes of 0.5 mm; model A -30%), fine 10 of 45 (-2.9%), coarse none. The CAD face under a tube is a blend of the
  tube's own radius for 41 of 41 (medium, within 0.008 mm) and 57 of 78 (fine; 13 more are B-spline blends). Of the 201,488
  loose triangles on a blend of the CAD part (medium) 5.5% are taken, 67% lie in patches with fewer than two recognised
  faces across, 25% in mosaics that no pair of faces and one radius explains, 1.6% have fewer than four inner vertices and
  0.6% are refused at the tube (rings, corners): the lever is what is recognised across the strip. CPU 1.25 times the plain
  conversion at the median (1.54 before `centre` dropped the Newton runs that do not halve their residual in three steps,
  which changed no file but two tubes in one fine part). Fusion: not measured.

## Limits and what to remember

- **Large models** (faces, seconds, against the `--nurbs` before the cuts, the chords and the guard): model C 130,595 to
  38,085 (55 to 82 s), model G 43,064 to 27,149 (35 to 54 s), model D 145,987 to 148,300 (120 to about 240 s on a loaded
  server). Model D is rough at 1e-3 to 3e-3, and the guard keeps most of what the cuts find as triangles; the others gain
  because the chords of the cuts between two patches are followed and the patches are laid out by face. All three are valid in
  OpenCASCADE (model D needs 2.8 GB) and `check_fidelity.py` passes model G and model D; model C fails the box by
  4 micrometres (3 allowed) at one face of 0.4 mm2. What still keeps patches out: crumbs under 20 triangles, patches that fold
  under the map, patches that wander, outlines that touch themselves.
- **The corpus** (28 models of the dev half, against the `--nurbs` before): the faces 168,435 to 153,618 (-9%) and the
  STEP bytes -8%; the median model is unchanged, 7 models gain more than 5% (corpus part 1 -58%, corpus part 2 -32%, corpus part 3 -30%,
  corpus part 4 -28%) and 5 lose more than 5%: the ones whose earlier B-spline faces failed `check_fidelity.py` (corpus part 5 at a ratio of
  1.04 to what is allowed, corpus part 6 at 4.1) and are triangles now. Before the guard the faces were -24%; the difference is
  what the mesh does not say.
- On the mechanical models the outlines are mostly against flat faces, which the curves serve; the patches left
  there are few and small (model A: 17 small patches, 5 pass; a band of 1,657 triangles on a tight roundover needs a
  cross-section fitted along a spine, which nothing here covers).
- **The volume is rounder than the STL's.** The surfaces pass through the vertices, which are on the true fillets,
  and the facets are chords of them: on model A without the fitting the file is 5.8 mm3 smaller than the STL
  (1,296.77 against 1,302.53), the volume between surfaces and facets estimated from the mesh alone is -5.84.
  That is 4.4e-3, over the 1e-3 that `verify_step.py` allows a curved face. With the fitting the volume is
  3.4e-4 from the STL's.
- The file of model E made with `--nurbs` has one degenerate edge (a single point) in a face on a B-spline surface:
  valid for OpenCASCADE, volume and area match; a CAD that dislikes degenerate edges may say something.
- The independent reader cannot read the torus faces that end in chords with a seam (model A) nor a cylinder with arcs on
  three circles (model B), with or without B-spline faces; those models are judged by OpenCASCADE.
- The `--nurbs` files of model B, model A, model E, model G and model D pass `check_fidelity.py`.
- There is a truth for ten CAD parts (`scripts/truth_bench.py`): the B-spline faces are within 0.03 mm of it at the most,
  median 0.001 (medium meshes), about as far as the input mesh is. Where a mesh is coarse (a tolerance of 5e-4 of the
  diagonal) there are few B-spline faces (75 on the ten parts, against 1,221 with the medium mesh): the mesh cannot say
  more than its facets do, and the surfaces would only round it off.
- Model D stays 98% triangles.

- **What Fusion asks of a joint, and why `--nurbs` does not gain in Fusion yet.** Press/Pull of a face worked on 73% of the tests
  where the worst joint that should be tangent, within two faces of it, was under 0.01 degrees (148 of 204, fifth round of the
  probe), on 7% from 0.01 to 0.1 degrees (2 of 28) and on 14% from 0.1 to 1 degree (9 of 64): from a hundredth of a degree up a
  joint is as bad as a facet (F, 19%), and the limit is not 1e-5 degrees. A fit to the vertices has no slope to say, so a B-spline
  face meets the flat face it blends into at 0.1 to 1 degree (3,959 tangent joints on the 46 truth parts at the medium mesh, 99%
  from 0.01 degrees up) and the other patch of its region at up to 0.8 degrees (1,615 joints, 97%). `--nurbs` takes 73 faces
  off class F (of 3,707) and puts faces next to such joints in their place (179 to 298 of the class X that is 0.01 degrees or
  more off): the share of Press/Pull that is expected to work is 56.0% for the default and 54.5% for `--nurbs` (S 91%, X under
  0.01 degrees 73%, from there up 12%, F 19%), with 53% fewer faces, 43% fewer bytes and a declared uncertainty of 1.3e-2 mm
  (median; 4.0e-2 at most) against 5.5e-3. Asking the fit for the tangent plane of the wall at the points of the chords of a run
  (rows of the derivatives in the least squares, the plane's part of them taken out) brings the joints with a flat face from
  0.1-0.6 degrees to 0.001-0.03 where the surface takes it, and changes nothing for the faces that matter: one joint of 0.01
  degrees or more within two faces is enough, and there are others of the same size (a cut between patches, a facet that was
  left); the X faces of 0.01 degrees or more went from 283 to 298 and the faces rose by 4.5% (more patches fell back to
  facets). Press/Pull on a face next to a free-form region should work when every joint within two faces of it is that exact.

## What is left

Built since the first version: following the chords of every run that stays chords, the cuts between patches included
(`Kept::NoPlane` joined to `Tangent` and `NoCut` in `follow_chords`, from a quarter of `MAX_OFFSET`); the layout by face
(`claim_faces`: every flat facet face goes wholly to one piece of a cut); the cut of a patch that fails; the choice of what
to write by faces per budget spent; the guard of fidelity.

1. **Shared curves and corners as exact edges**, if the declared uncertainty matters (0.04 mm at most): both surfaces fitted
   to the same curve. Three to four days; the gain is the uncertainty, not the faces.
2. **`PCURVE`s** (the 2D curves of the edges in the parameter square, which the fit knows): OpenCASCADE rebuilds them by
   projecting the 3D curves on the surface and gets it wrong for a thin ribbon and for an outline that comes within the
   tolerance of itself; those patches stay triangles today.
3. **A surface that twists** is kept as triangles by the guard (see above); an estimate of the sag that counts the twist of
   the mesh would let more of them through.

4. **Joints within a hundredth of a degree at every edge of a face next to a free-form region** (see "What Fusion asks of a
   joint"): the slope of a patch along a wall at every point of the chords of the run (tried: it works where the surface takes
   it), one normal at the corners that two patches share, which both keep, and no leftover facet beside a patch.

Corners (vertices where three or more patches or faces meet) would be mesh vertices that never move. A patch that
folds, wanders after every weight or cannot reach the tolerance is written as its triangles, so nothing needs a second pass.

Not verified: Fusion on files with chord-following surfaces; Fusion on B-spline edge curves of the models other than model A.

## Why free faces stay in pieces (`--nurbs`, 46 CAD parts, medium mesh: one fix built, the ceiling measured)

A patch that misses the facets by up to three times what they allow is fitted once more with the smoothest weight (`MAX_SMOOTHABLE`): faces 83,350 to 62,594, pieces under free faces 48,836 to 30,416, free
faces in one piece 95 to 102 of 679, instructions up 8% (22% at most), the uncertainty a file declares up in three parts (CAD part 3 2.0e-2 to 3.3e-2 mm, 5.9e-4 of its diagonal). The ceiling is
elsewhere: 211 faces have over 20 pieces (over four fifths of the free area) and 27,142 of their 29,282 pieces are single triangles; if a surface beside took each, 217 faces would be whole and 325 would
have five pieces or fewer (127 now). A patch inside one CAD face is fitted whole 67% of the time, one over two or more 31% (at every size, 64 to 80% against 27 to 48%): cutting along the CAD's face
boundaries and not by `layout` cells would save about a quarter of the loose triangles, the rest fail inside one face. Tried on 12 parts, not kept: the allowance of the writer x2, x4, x6 (faces -31%, -41%,
-44%, whole 18 to 21, 24, 30; the fidelity check is at 0.98 of its limit at x2 and fails at x4 and x6), one join over the patches of a region (CPU x1.9, no class changes), merging cells under 20 triangles
(more faces), a layout radius of 90 for 45 (whole 10 to 6 on five parts).

## Seams between patches: why moving control points does not make them tangent (measured, nothing built)

On the 46 CAD parts at the medium mesh with `--nurbs` (1,873 B-spline faces, 25,597 seams, a seam being the edges two faces share) 99% of the edges of a
B-spline face are chords; 2,067 seams are between two B-spline faces, 1,558 against an analytic face, 21,972 against a facet (a flat face where the CAD has
another kind). The largest angle along a seam is over 1 degree for 64%, 79% and 96% of them. Where the CAD is smooth (90% of the first kind, 1,769 of them
inside one face of the CAD, a cut that `join` did not take back; 30% of the second) the median angle between two patches is 0.85 degrees. Moving control points
does not close it: only 15-20% of the outline of a patch lies on the border of its parameter square, so there are no two rows next to a seam, and tilting the
surfaces with the seam held needs 0.1 to 1.3 mm; a joint refit (vertices plus a common tangent plane on the chords) takes the median from 0.23 to 0.03 degrees at
4 micrometres but never every sample under 0.01 and throws 22% of the patches over 0.05 mm; and 75% of the B-spline faces have a smooth seam against a facet, which
no control point closes. A shared curve in place of the chords reaches the 43% of the edges not against facets, leaves the angle and lowers the declared
uncertainty by more than a fifth in 4 of 30 parts. The lever is the fringe of facets round the patches.

## Profile fits: a curve in place of a strip of facets (design study, nothing built)

The question was whether fitting the profile of a face (a circle, an ellipse or a cubic spline, swept along a line or round an axis) would close
the chains of round 8 of the Fusion probe: a face that the CAD has with one edge is a strip of facets here and its edge is 9 to 19 chords (a
chamfer of 0.2 mm works on 22% of those edges of ours and on 69% of the same edges of the CAD). The answer is that it is not the first thing to build.
The numbers are those of the 29 parts of that round at the medium mesh, with an instrumented copy of the program kept outside the repository:
16,629 triangles end as faces of their own.

- **What the CAD has under them**: analytic faces 62% (cylinder 32%, cone 15%, torus 12%, sphere 2%), free-form faces that are no extrusion 19% (blends
  and sweeps: the two B-spline faces of CAD part 4, 1,024 triangles, one a tube of about 1 mm radius along a curve), free-form extrusions 19%
  (15 faces of three parts: 1,397 triangles in CAD part 5, 1,688 in two hotends that are one part twice). An analytic curve explains the corners of 69%
  of the 395 chains of the kit and a free spline the rest, which are no conics (the study of the chains in `rounds-design.md`).
- **Where they stop** (the last stage a triangle reaches): a face was found and lost to its own edge 27% (the chords are farther from it than the cap
  allows: two thirds of the crossings that fail are two cylinders that graze, fragments of one fillet; 26% of their triangles end against loose
  triangles, where chords cannot be avoided); no analytic family fits the neighbourhood 26%; a fit that `settle` refuses 25% (2,082 of them the free-form
  extrusions: the fit finds a cylinder or a cone that is not within the limit); a march from a circle refused 10% (the group is right: a chamfer cone of 123
  units, a line at 45 degrees; both its rings are dropped as arcs that go on in a cut, its straight ends lying against loose triangles of the next
  chamfer; marching the failed seeds again changes nothing, letting a cone end against loose triangles as a torus may takes 388 of 16,629 and
  raises one part's declared uncertainty fourfold); a free-form wall refused 9%. Of the 80 chains of ours in
  round 8 the nearest facets went through "no family fits" 63 times, a chord-edge loss 45, a fit not settled 15 and a refused wall end 8: a profile
  fit reaches 10% of the chains at the most. CAD part 6 is 24 faces of the CAD that are all cones (tilted axes) and cylinders.
- **What the free-form walls (`extrusion.rs`) refuse**: an end against a plane that is neither square nor parallel to the axis, against a surface of
  another axis (CAD part 5: 1,391 of its loose triangles), and any chord (`classify` and `alive_of` exclude them); `crossing_segment` has two
  lines that leave the extrusions out. The wall of a synthetic spline plate is found for 4 of 10 meshes (3 faces) and is 375 to 746 faces for the
  others, the same at scales of 0.1 and 10; the cause is traced: a few units are 2.3 to 9.9 tolerances off the curve through its own corners (the
  limit is 1.5), they are dropped, and the slanted edges they leave make the end test refuse the whole wall. A limit of 12 gives 7 of the 10 meshes
  and changes nothing on the 29 parts (tried, not kept).
- **Closing a face that is a profile**: its straight edges are `Boundary::Line`; its edge against a plane that is not parallel to the axis is the
  control points of the profile moved along the axis onto the plane (an affine map, exact, no iteration, as `profile_segment` does for a plane square
  to it, which is the same map), good while the move of a corner stays under the node move (`|n.e| >= 1/MAX_MOVE`); against a surface of another
  axis it is `crossing_segment` (Newton to both surfaces, a spline thinned to a quarter of the tolerance); against loose triangles it can only be
  the chords. A wall written by hand with two oblique ends opens in OpenCASCADE as one valid solid, its volume on the mesh is 1.3e-4 from the closed
  form, and a fillet of 1 mm and a chamfer of 0.2 mm work on both its edges (OpenCASCADE's own volume of such B-spline faces is off by up to 3%).
- **In Fusion** (round 8, chamfer 0.2 / fillet 1): our chains of straight edges 10/52 and 21/52, the CAD's arcs at the same places 35/51 and 43/51, its
  NURBS edges 16/27 and 11/27; our B-spline edges that Fusion reads back as elliptical arcs 32/40 and 33/40, those it keeps as NURBS 5/10 and 2/10.
  A conic written as a B-spline is already an arc in Fusion in most cases (44 of 54), so an `ELLIPSE` (as OpenCASCADE writes it, bare, in
  `EDGE_CURVE` and under a `SURFACE_OF_LINEAR_EXTRUSION`, no `TRIMMED_CURVE`) would remove only the 10 that are not. Not measured: how Fusion reads an
  extrusion over an `ELLIPSE`, and the same edge as a strip of chords, as a fitted profile and as the analytic curve in one file.
- **Order**, if it is taken up: the end of a free-form wall against an oblique plane and against a cylinder of another axis first (about 200 lines
  and the tests; CAD part 5 would fall from 2,088 faces by about 1,400, counted from its triangles, and nothing would change in Fusion because it has no
  chain among the targets), then the
  wall found by the fit (a fifth family after the torus, about 400 lines; the faces next to it would still be free-form or loose, so most of its
  edges would be chords), `ELLIPSE` last. What the chains need first is the analytic search: the fragments of one fillet that graze, the rings of a
  chamfer cone that a cut takes away, the neighbourhoods of the fit that hold more than one small face (a third, smaller neighbourhood of 8 units made
  it worse: 16,818 loose triangles for 16,629). Every limit of such a change is a multiple of the
  tolerance or of the boundary limit, the number of corners that tells a curve (`2n > 3c`) or an angle (twenty degrees a chord), and it is tried on
  the scaled, turned, moved, finer and coarser forms; the declared uncertainty is four times the farthest corner or curve from its two surfaces, as it is.
