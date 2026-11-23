# NURBS patches: free-form regions as B-spline faces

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
  `brep.rs`, `nurbs_faces.rs`, `faces.rs::write_nurbs`). It takes the search of the plain conversion (`fit`, or
  `--no-fit`). Without the option nothing changes in any file. An independent evaluator in `step/testkit.rs`
  (tests only) reads the faces back: the distance of every corner and edge point from the surface, the volume and
  the area; seven negative tests check that a corrupted file is refused for the stated reason.
- **In Fusion** (2706.1.17): the files of the model F with B-spline faces and with B-spline curves for the edges,
  written by Solidify, open as one solid each; chamfer, fillet and Press/Pull work on the B-spline edges and faces;
  no warning; volumes 1,302.0 and 1,296.787 mm3, as predicted (the lower one is the file whose three large patches
  are B-splines: see "The volume"). Earlier, hand-made faces (with and without `PCURVE`, non-rational and rational)
  and six Solidify files (plate, model F, model D, each plain and with `--nurbs`) also opened as one solid.
- **Not built**: `PCURVE`s (Fusion does not need them; the mitigation if another CAD complains is a 2D B-spline in
  the parameter square for each edge, which the fit already knows), rational surfaces, shared exact edges between
  the patches of a cut, corners as exact edges.

Most curved faces of the real models are still triangles: see the limits below and
[the real-world samples](../../samples/real-world/README.md).

## Decisions and why

**A smooth component is not a patch.** A tensor-product surface covers a square of parameters. One
parametrisation of a component of 150,000 triangles (the model A hull) is hopelessly distorted, and one patch for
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

**The tolerance is the resolution of the file.** Every coordinate of `model-a.stl` is a multiple of 0.001 mm (noise
of 5e-4 per coordinate, 8.7e-4 at worst), so no honest fit goes below 1e-3 to 2e-3 on it, and the planar tolerance
of 2e-5 can never hold on its tilted faces. The model B is clean but rough at 1e-3 to 3e-3. A tolerance matched to the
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
files declare 7e-5 to 9e-3.

**`--nurbs` follows the default search.** The search by fitting finds exact cylinders, cones and tori (the
model F's 111 cylinders, 20 cones and 20 tori), and a B-spline face is an approximation, so exact first. With the
fitting `--nurbs` gives fewer faces on every model (model F 2,055 to 1,726; model C 2,612 to 2,201; model D 2,091
to 1,869). `--nurbs --no-fit` remains the way to get the model F's three large B-spline faces (the two canal fillets
and the tab rim: 3,351 mesh faces become 3 faces, with 8 edge curves).

**The STEP entity**: `B_SPLINE_SURFACE_WITH_KNOTS`, bicubic, non-rational, knots scaled to [0, 1], as the surface of an
`ADVANCED_FACE` whose loops are the edges already in the file, no `PCURVE`. OpenCASCADE reads it as valid.

**A patch is replaced only if** it holds every face it touches whole (a flat facet of up to 12 triangles may lie in
two pieces of a cut), its outline is a closed chain with no vertex visited twice, its loops are one outer loop and
holes, its faces are in one shell, it passes the check at 12 points and `MAX_OFFSET`. Otherwise it stays triangles
and `NurbsReport::kept` counts the reason (`convert` prints it).

## Limits and what to remember

- **Large models gain little and `--nurbs` costs time** on them (the model E, the model B, the model A: a few hundred to
  a few thousand more triangles in B-spline faces, 2.7 to 3.3 times the seconds, for example 10.9 to 29.0 s on the model A). What keeps their
  patches out is, first, the cuts between two patches of one smooth region (85%, 98% and 73% of the outline edges
  of the model E, the model B and the model A are such cuts; the outline is farther than ten tolerances from
  the surface) and, second, the faces that a cut goes through (a flat facet of a few triangles falls in two patches).
  Other reasons: crumbs under 20 triangles, patches that fold under the map, patches that wander, outlines that touch
  themselves.
- On the mechanical models the outlines are mostly against flat faces, which the curves serve; the patches left
  there are few and small (model F: 17 small patches, 5 pass; a band of 1,657 triangles on a tight roundover needs a
  cross-section fitted along a spine, which nothing here covers).
- **The volume is rounder than the STL's.** The surfaces pass through the vertices, which are on the true fillets,
  and the facets are chords of them: on the model F without the fitting the file is 5.8 mm3 smaller than the STL
  (1,296.77 against 1,302.53), the volume between surfaces and facets estimated from the mesh alone is -5.84.
  That is 4.4e-3, over the 1e-3 that `verify_step.py` allows a curved face. With the fitting the volume is
  3.4e-4 from the STL's.
- The model C file made with `--nurbs` has one degenerate edge (a single point) in a face on a B-spline surface:
  valid for OpenCASCADE, volume and area match; a CAD that dislikes degenerate edges may say something.
- The independent reader cannot read the torus faces that end in chords with a seam (model F) nor a cylinder with arcs on
  three circles (model D), with or without B-spline faces; those models are judged by OpenCASCADE.
- OpenCASCADE was not run on the `--nurbs` files of the model E, the model B and the model A (it needs 1.6 to 3.4 GB). The
  `--nurbs` files of the model D, the model F and the model C pass.
- The surfaces of the model F that follow the chords are not checked against a truth (there is none): they are
  within the limit of the facets and of the vertices, and the edges within five tolerances of the chords. The
  curves were checked against exact surfaces and against the true surface of a synthetic plate in the tests.
- The model B stays 98% triangles.

## What is left: slice C (measured, not built)

1. **Follow the chords of every run that stays chords**, including the cuts between patches and the runs against
   no plane (`Kept::NoPlane` joined to `Kept::Tangent` and `Kept::NoCut` in `follow_chords`: a one-word change that was
   measured and is not in the code). Both neighbours then end within five tolerances of the same polyline and the
   edge stays a polyline. Measured with the writer: the model B from 155,389 faces to 40,279 (51 MB instead of 90 MB), the
   model E 43,050 to 33,029, the model A 141,096 to 121,455, the model F 1,726 to 1,253. The price is 1.3 to 2.9 times
   the control points and up to 2.5 times the time (the model B 46 s to 114 s). To be production code it needs the choice
   of the points of a chord (a chord of 0.3 mm needs one point, not seven), a limit on the control points it may add, a test
   with two patches cut along a known curve, and OpenCASCADE on the model E and the model A. About a day.
2. **Lay the patches out by face**: after the cut, give every candidate face wholly to one patch (the one that
   holds most of its triangles), so that a flat facet is not split. The survey counts up to +88,768 triangles for the model A
   and +10,765 for the model E. About a day.
3. Later, if the declared uncertainty matters (0.04 mm): shared curves and corners as exact edges, which needs both surfaces
   fitted to the same curve. Three to four days; the gain is the uncertainty, not the faces.

Corners (vertices where three or more patches or faces meet) would be mesh vertices that never move. A patch that
folds, wanders after every weight or cannot reach the tolerance is written as its triangles, so nothing needs a second pass.

Not verified: Fusion on files with chord-following surfaces (not in the code); Fusion on B-spline edge curves of the
models other than the model F; OpenCASCADE on the `--nurbs` files of the large models.
