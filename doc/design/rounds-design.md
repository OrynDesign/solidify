# Rounds: what the leftover of the real meshes is, and the chains of chords

Design note of the work of 2026-11-16 (branch `rounds-dev`, by Indigo, Team 1). The assignment: find out what the
patches that no recogniser takes (the "leftover": single triangles and faces of two triangles) really are on the
maintainer's real models (`samples/real-world/`), teach the recognisers fillets, chamfers, cones, tori and spheres, say
what stays free-form. The numbers are those of `sw-dev` c325d65 (the baseline of `scripts/real_world_report.py`) and
of f0f67d5, where the chords were merged. Nothing here was opened in Fusion; every STEP file was judged by
OpenCASCADE (`scripts/verify_step.py`) and by the independent reader of the tests (`step/testkit.rs`).

## 1. What the leftover is

Every patch of leftover triangles was fitted (least squares on the distances of its vertices, not of its facets) with a
plane, a cylinder, a sphere, a cone and a torus, growing from seeds, with plausibility filters (a radius of at least
0.05 mm, a fillet that turns by a few degrees at least). The share of the leftover triangles each family explains:

| model | leftover | cylinder | cone | torus | sphere | nothing fits |
|---|---|---|---|---|---|---|
| model F (tol 5e-4) | 12,356 | 6.4% | 2.9% | **78.3%** | 0.9% | 11.4% |
| model E (2e-3) | 85,856 | 8.6% | 11.5% | **67.8%** | 3.3% | 7.6% (and 1.1% plane) |
| Model D (2e-3) | 2,960 | 42.8% | 3.1% | 38.0% | 3.7% | 12.3% |
| Model G (2e-3) | 603 | 61.1% | 4.4% | 7.7% | 20.6% | 6.1% |

* **The leftover is analytic, not free-form.** What stays as triangles are the fillets and chamfers of the parts, and
  they are cylinders, tori, cones and spheres. "Free-form" only describes the model A's hull (no patch fits anything,
  which is what the real free-form surface looks like) and the model B (an organic mesh, 0.1% recognised).
* **"Pairs" overstates the bad.** A face of exactly two triangles is a real flat wall for 52% of the pairs of
  Model D (284 triangles, every outer edge turns more than 25 degrees) and 24% on model G, but for none on model F and
  the model E, where they are the quads of a tessellated fillet.
* **Most of the leftover of the model E and of model F is not one surface per fillet.** The fillets form networks: a
  rolling ball of constant radius along a free curve is a chain of tori of equal minor radius whose axes wander (up to
  90 degrees over a chain: 78 chains of 150 triangles or more on the model E, r 0.3, 0.5, 1.0, 2.0; r 1.2 on model F,
  axes spread 33 to 36 degrees). That is a canal surface: no single analytic surface describes it (section 5).
* **The corners on the edges are noisier than those inside the faces.** The exporter puts the nodes of an edge on the
  chords of its own mesh: 3e-4 to 1e-3 rms on the thin fillets of the model E, against 3e-5 inside. This is why the
  limit of the boundary (`Regions::boundary_tolerance`, `precision::boundary_limit`) differs from the tolerance of the
  interior.

## 2. The chord fallback

Before: a torus that runs into a flat face that cuts it, a cone or a cylinder that ends against loose triangles, two
surfaces about different axes meet along a curve that `brep` cannot write (a circle, a line, a saddle), so
`shapes::resolve` killed the candidate and `brep::classify` answered `Unsupported`: the face went back to its triangles.
The mesh has the curve as a chain of straight edges between corners that lie on both surfaces, which is how the miters
of two chamfers have been written since M3.4. Now such a face ends along **chords**.

What it does (`chords.rs`, `brep.rs`, `shapes.rs`, `bands.rs`):

* `classify` returns a new `Boundary::Chords` where it said `Unsupported` (loose triangles across, a tilted plane
  against a torus, a sphere or a cone, two surfaces about different axes); a circle or a crossing that
  `circle_segment`/`crossing_segment` cannot build (an open chain, vertices off the circle) falls back to chords instead
  of demoting both surfaces.
* `resolve` no longer kills a band that is only a part of a ring (it ends along its profile, so it has sides) for a
  neighbour that is no surface found; a full ring, a cylinder that another surface cuts and a free-form wall keep the
  old rule, their edges being circles or curves that need what is across. (It is a greatest fixed point: two bands that
  are each other's neighbour confirm each other.)
* A torus that is a part of a ring may end against a flat face along any straight edge (`Edges::Cone` in `bands.rs`).
* A profile circle whose centre is within twice the limit of the axis is a sphere and no torus (`on_the_axis`): the
  model E had a torus of major radius 9e-5 and minor 0.3, a spindle that OpenCASCADE finds self-intersecting.

The rules (every one of them is a number somebody may want to change):

1. **A corner** that cannot be put on its surface within `Regions::boundary_tolerance` (1e-3 mm at most, 3e-5 of the
   diagonal, twice the step of a lattice or of the digits) sends its face back to triangles. This is the one rule of
   the boundary of the whole recognition.
2. **A chord** (a mesh edge) may be off the surfaces it bounds, measured at its middle, by `chords::chord_limit`: 1.5
   times the sag of the facets of those faces (a chord is as faithful as the mesh itself), never less than the boundary
   limit, at most 2e-3 mm. The tab rims of model F (r 0.3 fillets of R 2) sag by 1.1 to 1.6e-3: a limit of 6.7e-4 would
   have kept every one of them as triangles. A chord beyond the limit sends its face back to triangles (and, today, the
   curved face across it too).
3. **The deviation is declared.** The largest chord deviation is part of `Brep::deviation`, so the file declares four
   times it as its uncertainty, and the `Deviation:` line shows the distance of the vertices dropped along a chord.
   `Brep::exact_deviation` is the same without the chords.
4. **Seven decimals at least in a file with chords.** The writer rounds a computed position to a thousandth of the
   uncertainty (`position_digits`). With chords the uncertainty is 4 to 9e-3, so six decimals: three thin triangles of
   the model E (3 to 14 mm long, 0.03 to 0.5 wide) are then not valid faces for OpenCASCADE. The baseline's own file
   rounded to six decimals has the same three and three more: the rule was latent. The digits now follow
   `exact_deviation` (the placed corners) and a file with chords keeps seven decimals
   (`CHORD_POSITION_UNCERTAINTY`). Only OpenCASCADE sees the invalidity (the reader of the tests judges by the declared
   uncertainty, which covers it); the test of the rule is `chords_widen_the_uncertainty_but_not_the_rounding_of_the_corners`,
   and the model E is the check.
5. **The switch.** `StepOptions.chords` (default on) and `Regions.chords`; off, the code is exactly the old one. No
   command line option (decided with the lead).

## 3. Numbers

Faces on the seven models, `sw-dev` c325d65 -> f0f67d5 (release CLI, `real_world_report.py --step`):

| model | faces | bad | recog% | found | STEP MB |
|---|---|---|---|---|---|
| model F | 8,716 -> **5,390** | 8,608 -> 5,258 | 11.0 -> 55.3 | +6 cylinders, +6 cones, +12 tori | 7.1 -> 4.0 |
| model E | 76,694 -> **75,456** | 76,420 -> 75,149 | 7.5 -> 9.9 | +14 cyl., +11 cones, +5 tori, +4 spheres | 58.3 -> 57.2 |
| model A | 192,669 -> 192,646 | 191,456 -> 191,424 | 5.5 | +10 cylinders | 147.1 |
| Model G, model D, model C, model B | 91, 2,315, 2,978, 155,389 (unchanged) | | | | |

Conversion times did not change (model E 0.9 s, model A 2.7 s). The 88 conversions of `regress.sh`: 0 differences.
OpenCASCADE (`verify_step.py --timing`): model E, model F, model A, model G, model D and model C (`--solids 3 --voids 1`)
are valid solids; volume and area from the STL's: model E 2.7e-5 and 2.9e-5, model F 7.9e-5 and 8.1e-5.

The declared uncertainty against the boundary limit, and the `Deviation:` line:

| model | boundary limit | declared uncertainty | `Deviation:` |
|---|---|---|---|
| model E | 1e-3 | 5.6e-3 | 2.0e-4 |
| model F | 1e-3 | 8.6e-3 | 2.3e-3 (vertices dropped along straight chords) |
| model A | 2e-3 (lattice of 1e-3) | 4.2e-3 | 1.8e-4 |

The independent reader now also reads a circle cut into arcs by the faces beside it (the bore of the model C is one circle
of four arcs and a whole one, which the old assertion called "5 rings") and a reference direction that is square only to
1e-6 radian (the writer lends a plane the direction of one of its edges: 2.5e-9 on the model B), as a receiver does
(`step/testkit.rs`, `cargo test -p solidify-core --release -- --ignored real_`).

## 4. The rule to keep

**Anything that raises the declared uncertainty, or changes how positions are rounded, must re-run the model E in
OpenCASCADE** (and model F, the model A, model G, model D and the model C): `verify_step.py --timing` through `hv.sh`, the
Model C with `--solids 3 --voids 1`. It is the only check that sees a thin face made invalid by rounding; the first
version of the chords passed every test of the repository and made the model E and the model A invalid. Also: Cargo
shares one target folder between trees and calls a path dependency fresh from the times of the files alone, so a
baseline built in another tree can be the binary that is then run for the tree under test (it happened: the whole chain
ran on the baseline once): touch the sources of the tree before every release build you will quote.

## 5. Limits and what is not solved

* **Fillet networks (canal surfaces) stay triangles.** A chain of tori of one minor radius with a wandering axis is
  not one analytic surface; the right model is a NURBS patch or a surface swept by a profile along a spine
  (`doc/design/nurbs-design.md`). Decided with the lead: the canal fillets go to that study, and there is no
  `Curved::Revolution` (a canal is no surface of revolution). The model E keeps 66,624 leftover triangles (72% of its
  faces), model F 4,296.
* **The faces that end in chords are approximations within the declared uncertainty, not exact edges.** A chord that
  is farther than the limit still sends its face back to triangles: about one chord in five on the model E, a quarter
  of those within 1.5 times the limit. Raising the cap raises the declared uncertainty of every file.
* **The mitre of two equal fillets** (the tab rims of model F) is an open chain that `crossing_segment` cannot build
  exactly; the chords catch it, an exact curve would be better (Scarlet's area).
* **A large declared uncertainty may collapse thin features on import** (5.6e-3 mm for the model E, 8.6e-3 for
  model F): not tried in Fusion.
* Files whose numbers were quantised (lattice) get a coarser boundary limit and, with the digits rule, are unchanged.

## 6. `fit.rs`, the finder from loose triangles (written 2026-11-16; on by default since 2026-11-18, see section 8)

*What follows is the state of 2026-11-16, when the switch was off; the failures it lists are the ones that section 8 fixed.*

What exists (`crates/solidify-core/src/fit.rs`, switch `StepOptions.fit` -> `Regions.fit`, default `fit::BY_DEFAULT` =
false; with the switch off `shapes::find` takes the old path and the output of the seven real models and of the 88
conversions of the regression is byte for byte what it was): a finder of cylinders, cones, spheres and tori in the units
that nothing took, **without a circle to start from**: the fillet round a tilted hole, a chamfer cut by another surface,
the rim of a part that is square to nothing. It fits a neighbourhood of the loose triangles and of the small flat regions
(the quads of a tessellated fillet) by robust least squares (Levenberg-Marquardt on the distances of the corners, a
cost that grows slowly beyond a scale that comes down in steps, so that the corners of the next surface count for
little), takes the neighbours that lie on the surface and face the way it does, and checks the result: every corner
inside the surface within the tolerance and every corner on the boundary within the boundary limit, a radius of 0.05 mm
at least, a turn of 8.6 degrees at least, the facets all on one side. Seeds go from the middle of a strip to its ends.
A face found has no rings and no sides: `brep` ends it along the exact curve where it knows one and along chords where
it does not. Candidates whose boundary against loose triangles has a chord beyond the chord limit are trimmed by whole
units until none is left (`trim_ends`), so that `brep` does not give a face up as a whole for one chord. A neighbourhood
where nothing fits is not a seed again. The work is counted in distance evaluations and capped (deterministic), and a
model with more than 20,000 units that nothing took (the model E 70,000, the model A 170,000, the model B 155,000) is not
searched at all. `shapes::search` leaves its candidates unconfirmed when the switch is on (`Pass`) and `fit_and_confirm`
adds what fitting finds before `resolve`, which is a greatest fixed point: a band that ends against a fillet needs it
to be one (fitting after `resolve` gave model F 5,055 faces instead of 1,700).

What the numbers say (switch on, on top of the chords, release CLI): model F 5,390 -> **1,762** faces in 0.9 s
(conversion 0.2 s before), model D 2,315 -> 2,061, the model C 2,978 -> 2,644, model G 91 -> 76; the model E, the model A and
the model B are skipped and unchanged. Without the cap on units the model E goes from 75,456 to about 69,500 faces and the
Model A from 192,646 to about 181,000, at a cost of 3 s each: a fifth of what is found is fragments of canal fillets (the
model E) and hundreds of small cylinders of radius 0.1 to 0.3 mm (the model A), which is why the cap is a rule.

Why it is off (the verdicts of OpenCASCADE with the switch on, `verify_step.py --timing`, the last numbers of the
day): model G and the model C are valid solids with it on. **Model D was valid but its volume and area were 4.2e-3 off the
STL's** (the limit for curved faces is 1e-3): three tori of 24 facets each (minor radius 4, area 86 mm2 each) and four
cylinders of radius 5.5 and 7 are rounder than their facets, which the rule of the sag (a facet may lie inside its
surface by a fourth of the radius, as for the cylinders of `bands.rs`) let in. With a twentieth of the radius
(`fit::MAX_SAG`, what the tree has now) the model D is a valid solid with volume 2.1e-4 and area 1.0e-4 off, 2,094 faces
(2,315 with the switch off). **model F is still not a valid solid** with it on (1,663 faces, volume 2.3e-3 and area
7.4e-4 off): one planar triangle of a tab rim (0.5 mm long, 12 microns wide, its corners almost on a line) comes out
turned over (negative area) once the corners are placed on the new surfaces (three did before the sag was tightened),
and one cylinder face has two edges and an area of 0.008 mm2. Two things tried in the last minutes did not remove them
and are not in the tree: letting a triangle of no width whose corners are on the surface join it, and a smallest area
for a face found (1e-5 of the square of the diagonal). It is the same kind of trouble as the first version of the chords
had, which only OpenCASCADE sees.

What is missing before it can be on, in the order to do it: (a) a rule in `brep`, after the corners are placed and
before the loops are built, that a planar face whose triangles turned over (negative area against its normal, or a
quarter of what it was, from the placed positions: the `area` of `RawLoop` is from the mesh and does not see it) sends
the curved faces across its edges back to triangles, and the same for a face of fewer than three edges that is no
whole circle; (b) a smallest area for a face found by fitting, relative to the model (the two-edge cylinder is 1e-5 of
the square of the diagonal); (c) then the verdicts of OpenCASCADE on every real model with the switch on (model F,
Model D, the model C and model G are the ones it changes), the ignored real tests of the reader, `regress.sh` with it on
(each difference explained), the table with `--compare`, and the tests of the workspace with `fit::BY_DEFAULT` = true;
(d) a cheaper fit for the big models (analytic derivatives and a start from the normals would cut the cost by three,
and the cap of 20,000 units could then go up); (e) the fragments of one fillet that come out as several cylinders: a
merge pass for adjacent fragments of one family, or leaving them to the NURBS study.

How to continue (a new branch from `sw-dev`: `rounds-dev` is deleted after the last merge): first change
`fit::BY_DEFAULT` to true on the new branch and run section 4 on all seven real models, to see the state above again
(model F 5,390 -> about 1,700 faces and one flipped triangle; model D 2,315 -> 2,094, valid; the model C 2,978 ->
2,644, valid; model G 91 -> 76, valid; the model E, the model A and the model B are skipped by the cap). Then (a) and (b) above.
Only when every real model is valid and the regression is clean, make it the default and say so in `convert.rs` if the
command line should have an option. The scratch tools that found the faces (a script that lists the faces that
OpenCASCADE calls invalid with their vertices and areas, one that reads the entities of a face from the STEP text, the
trace of why candidates die in `brep`) were not committed; they are simple to write again from `BRepCheck_Analyzer`
per face and the `ADVANCED_FACE` of the file.

The risks: a free-form hull becomes hundreds of small cylinders within the declared uncertainty (the model A: 800 of
them at first; why the cap exists, and why the faces found should be looked at), the faces are fragments of a canal
fillet (several cylinders where a designer drew one fillet), and the declared uncertainty grows with every chord that is
let in (it cannot grow beyond the 2e-3 that the chords already allow: the chord check of `brep` judges the faces of
fitting like any other).

## 7. 2026-11-17: `fit` valid on the five real models, the cap, the walls of the model E (Garnet, `fillets-dev`)

Partially implemented, `fit` still OFF by default at the time (it is on since 2026-11-18: section 8). Numbers: release CLI of
`sw-dev` f57eedc plus this branch, `fit` switched on in the build that is named; every file judged by OpenCASCADE
(`verify_step.py`, through `hv.sh`). Nothing here was opened in Fusion.

**What made model F invalid with `fit` on** (section 6 said: a sliver triangle of a tab rim turned over, one two-edge
cylinder). Neither of the two rules proposed there was needed. The sliver (triangle 1274 of the mesh, 0.53 mm long and
0.4 micron wide, area 8.5e-5 mm2, edges all straight, neighbours all loose triangles) is in the STL, and it was valid in the
baseline. With `fit` on the corners of the file are *computed* (moved onto the surfaces that were found), the placed corners
deviate by up to 2.3e-3, the writer declares four times that and rounds a computed position to a thousandth of it: three
decimals, which is 5e-4 mm, more than the width of the sliver. The file of the same model with the digits at seven is valid.
This is the rule of section 4 again (a change of the rounding of positions re-runs OpenCASCADE). Now `write_brep_with` keeps
seven decimals at least when `StepOptions.fit` is on (`step/writer.rs`, with the chords' rule). A planar triangle that turns
over once its corners are placed was written as a rule in `brep` and measured: it did not fire on this sliver (its placed area
is 1.3 times its area in the mesh) and was removed. A smallest area for a face found (1e-5 of the square of the diagonal) was
written and also removed: with the digits fixed it changed nothing.

The two-edge cylinder is a face found by fitting (R 1.4417, 29 triangles) whose two B-spline edges came out with an edge
tolerance of 0.068 mm in OpenCASCADE: it is a piece of a fillet beside another piece of the same fillet, the two surfaces
meet at a few degrees, and the "intersection curve" that `crossing_segment` builds through the corners placed on both of them
slides along them. `brep::grazes`: when the normals of the two sides make less than ten degrees at the middle corner of the
chain, with `fit` on, the edge is the chain of chords (judged by the chord rule) and no B-spline. A crossing (a hole across a
cylinder) makes large angles along its curve and is not touched.

Also: `fit` took the walls of a ten-sided prism for a cylinder (their corners are on a circle): two neighbouring flat facets
of a round surface turn by 30 degrees at most, as in `cylinder.rs` (`MAX_FACET_COS` in `settle`); and `brep` panicked with an
index out of bounds when a cone had a free-form wall across a straight edge (`cone_plane_border`; only seen on the model E
with the cap on its units lifted).

Result with `fit` on (`solidify convert --fit` of `sw-dev` f57eedc plus this branch; faces; OpenCASCADE: valid solid, volume and area from the STL's; the times are those of a measure on 729602b, before Jade's last pieces):

| model | `sw-dev` | `fit` on | volume | area | `convert`, off -> on |
|---|---|---|---|---|---|
| Model G | 91 | 76 | 9.2e-4 | 5.3e-6 | 0.01 -> 0.02 s |
| Model D | 2,243 | 2,194 | 2.0e-4 | 9.9e-5 | 0.10 -> 0.56 s |
| model F | 5,390 | **1,692** | 3.5e-5 | 5.6e-5 | 0.17 -> 0.85 s |
| Model C (3 solids, 1 void) | 2,806 | 2,584 | 1.4e-4 | 5.0e-5 | 0.21 -> 0.64 s |
| model E | 75,407 | 75,407 (skipped by the cap) | 2.7e-5 | 3.0e-5 | 1.2 -> 1.2 s |

Why it is still off: (1) the rule of the cost (at most about +10% of the conversion time, or it skips itself) is not met: the
parts that it changes take four to five times as long (0.4 to 0.7 s more); the absolute cost is small and bounded (the work
counter), but it is not 10%; (2) with `fit::BY_DEFAULT` = true two unit tests of the repository fail: the fine sphere with thousands
of unrelated planes (`regular::tests::a_fine_sphere_with_thousands_of_unrelated_planes_is_quick`: a corner farther than 1.6
tolerances from a surface) and `step::writer::tests::corners_beyond_the_limit_of_a_boundary_are_not_the_curve_of_a_countersink`
(the independent reader: a circle edge that does not lie in the plane of its face); two more that failed (the walls of a ten-sided
prism, in `bands.rs` and `cylinder.rs`) are fixed by the facet rule above. (3) `regress.sh` with it on was not run. It is available as an opt-in: `solidify convert --fit` (CLI only,
experimental, one model at a time, no `info`, no `--report`, no batch; `export_with_fit` in the core; the window is not
touched), so that the maintainer can open model F with 1,692 faces in Fusion.

**The cap, measured (negative result).** The model E's walls with a vertical axis (the central bore R5.000 with 91 tall
triangles and 189 mm2, R2.4, R3.7, R1.7, R1.5, R1.0: 2,896 tall triangles and 1,282 of the 1,920 mm2 that are left, circle
fits with rms 3e-7 mm; section 9 of `walls-design.md` has them inside "the fillet network") are not found by lifting the cap or
raising the work budget: cap lifted, budget as it is: 75,456 -> 70,922 faces, `convert` 1.3 -> 4.3 s, `Deviation` 2.0e-4 ->
1.04e-3, leftover area 1,920 -> 1,913 mm2; budget times a hundred as well (9.5 s): leftover area 1,774 mm2. The budget is
spent on the canal blob before the seeds of the walls come (1,368 of 71,076 seeds are processed). Three things stand in
the way of a wall: (a) the neighbourhood of 24 triangles round a seed on a tall wall contains the foot fillet, the axis of
`Patch::cylinder_axis` comes out as the tangent direction and the fit runs away (an axis from pairs of normals, with the
inliers of a hundredth of a radian, fixes the start; it was tried and not kept: the fit was then still short of a face); (b) the
march from the top arc does reach the whole wall (179 units) and dies in `analyse_arc_cuts`: the foot is a chain of 159
slanted edges, 150 against loose triangles and 9 against pair faces of the fillet, and an end against a mix of flat faces and
loose triangles is refused; (c) the corners of the ring are up to four degrees apart, a chord of R5 sags by 3.2e-3 (median
4.5e-4), more than the 2e-3 cap of the chord rule, so `trim_ends` would take the coarse stretches off. (b) and (c) are a rule
to be decided, not a cap: see the next section when it exists.

**The model E's walls: (b) done, (c) measured and refused by the numbers.** (b) An end against loose triangles and the
quads of a tessellated fillet (flat regions of two triangles) is accepted for an arc that the march found
(`bands.rs::march_pass`, after `analyse_arc_cuts`), and a cylinder that meets such a quad has the chords of the chain for its
edge instead of an ellipse through the plane of the quad (`brep::classify`, with the list of the flat regions of two
triangles). A first version without the second rule raised the declared uncertainty of the model E from 5.6e-3 to 5.4e-2 and the
file was INVALID in OpenCASCADE (the curve through the plane of a fillet's quad left the fillet by 1.4e-2). With both: of the
seven models only the model E changes, 75,407 -> 74,520 faces, leftover 66,574 -> 65,714 triangles, 12 new cylinders (R1.5 x2,
R1.0 x6 with a vertical axis, R0.3 x3, R0.5), declared uncertainty 5.6e-3 -> 7.0e-3 (chords of the new faces, under four times the
2e-3 cap), `Deviation` 5.3e-4 -> 6.3e-4, valid solid in OpenCASCADE (volume 2.3e-5, area 3.0e-5), the other six files byte for byte
the same, `regress.sh` 0 differences, fitting on: all five valid as before.
(c) Peeling the coarse stretches of a wall by whole units would take off the whole wall of the R5.000 bore, and the cap
is not what is wrong with the rule: its 346 triangles (220 mm2) have 1,038 edges, 310 of them over 2e-3, and they are the ring edges
(the mesh steps 5.99 degrees round the circle, a chord of R5 sags by 6.8e-3, 3.4 times the cap); the top ring against the flat
top is an exact circle, the foot ring against loose triangles is nothing but chords. By radius, for the ring steps of the model E (6
degrees at most): R1.0 1.4e-3 (passes), R1.5 2.1e-3 (the edge of the cap), R1.7 2.3e-3, R2.4 3.3e-3, R3.7 5.1e-3, R5 6.8e-3. So the
vertical fillets of radius 1 and 1.5 are cylinders now, and the bores of radius 1.7 and more stay triangles under the cap. To take
R5 the declared uncertainty would be at least 4 x 6.8e-3 = 2.7e-2 mm, five times what the model E declares today, and the first
version of (b) shows what a large uncertainty did to the model E's validity: not proposed. The way out of it is to give the
neighbours of such a bore an exact edge (the fillets as faces: `doc/design/nurbs-design.md`), after which the circle is the edge of both.

**The 45-degree chamfer cones of model F (14 patches, 359 triangles): not feasible in the time, and why.** Each of the four
rows (z 11.6, 15.1, 18.8 and 22.4) is a 153-degree arc of a cone about the bore axis, 1 mm high, made of pair quads and loose
triangles. The march does start from the arc of the flat face (seeds at R6.9 on the bottom face and R7.1 on the top face) and takes
116 units, then stops for two reasons: (1) one loose triangle of the ring has its three corners on the profile line but its normal is
off the surface's by 67 degrees (a sliver across the quads: side 0.39 against a limit of 0.5), and the cone case refuses the
whole march for one such unit where the cylinder case leaves the unit out; leaving it out (tried: `continue` for cones) is not
enough; (2) `boundary()` then finds no ring at all: the level arc at the top, 153 degrees long, goes on at both ends into slanted
cuts, and a ring that goes on in a cut is taken away (`goes_on` in `cylinder.rs::boundary_with`), which leaves `rings` empty and a cone
needs one or two. It would need what `analyse_arc_cuts` is for the cylinders, for a cone (an arc with a level end against a flat face
and a chain end), and then the lower end of the ring lies against the arch wall, the pair quads of the three 153-degree arcs that are
no cylinder yet (they are the arcs of Jade's list, and `resolve` needs the neighbour of a ring to be flat or kept): the two have to
be found together. Nothing was committed for it.

**The synthetic part for (b).** `testutil::zigzag_wedge_on_a_skirt` (see the commit): a quarter of a disc standing on a
skirt of quads and loose triangles; its test fails with the arm of `march_pass` off (no cylinder) and passes with it on.

## 8. 2026-11-18: `fit` is the default, and it adds no uncertainty (Giallo, `recog-dev`)

`sw-dev` `b36d9ff` (the polyline edges are the default there) plus this branch, rebased onto it; the first measurements of the day were on 5305661 and
the faces, the `Deviation:` and the uncertainties are the same to the digit on `b36d9ff`, only the bytes changed (about a fifth fewer); the release CLI of the branch, one thread, on a PC that three workers share (the times are
rough); every file that changed was judged by OpenCASCADE (`verify_step.py`, the model C with `--solids 3 --voids 1`) and the
independent reader (`cargo test -p solidify-core --release -- --ignored real_`, see the end of the section). Nothing was opened in
Fusion, and the model F that the maintainer opened with `--fit` (1,692 faces) is not the file of today (2,055, see below).

**With the switch on three tests failed, not two, and the real files declared more than they should.** The first run with
`fit::BY_DEFAULT` = true (a scratch change) gave 659 passed and 5 failed. Two of the five write a file named `we,ird "name".stl` and
have nothing to do with fitting (Windows does not take a quote in a name; two command-line tests also expect `/` where the program
prints `\`: these four were not run on `sw-dev` itself). The other three:

* `regular::tests::a_fine_sphere_with_thousands_of_unrelated_planes_is_quick` (a corner 146 tolerances from its surface). The 19,776
  flat quads of the sphere are just under the cap of 20,000 units, so the finder ran, found no sphere (a full sphere goes all round
  its axis and is refused) and took 38 cones and cylinders out of single rows of its facets, each corner moved by up to 1e-3 mm.
  A strip one facet wide has nothing but corners on its edges and none inside to judge (`settle` judges the interior only from
  ten corners), so the limit of the boundary (1e-3 mm: a hundred tolerances there) let it be a piece of anything smooth. **Fix:**
  `plausible` asks for a median corner within `TYPICAL` = 9 tolerances of the surface (three times what an interior corner may be).
  Measured on 238 fits of the real models: 5.4 tolerances at most (model D), model G 0.03, model F 2.1, the model C 4.4; on the rows of
  the sphere 24 at least. It also removes fits that cost faces: model D went from 2,194 to 2,082.
* `step::writer::tests::corners_beyond_the_limit_of_a_boundary_are_not_the_curve_of_a_countersink` (a circle outside the plane of its
  face). `brep::classify` builds the ring where a surface meets a plane as a circle about the axis of the surface when the axis is
  within `PLANE_ANGLE` (5e-3 rad) of the normal of the plane. The axis of a surface found by fitting is not the normal: a cone of
  model F is off by 8.4e-4 rad and its circle by 6.0e-3 mm (R 7.1), a cone of the model C by 4.4e-3 rad and 3.1e-2 mm. The circle is no
  edge of the plane, and the writer declares four times the largest such distance: model F 2.4e-2 mm (8.6e-3 without fitting);
  Model D and the model C 6.6e-3 (1.9e-3 and 1.2e-3), mostly from the chords of the fitted faces.
* `step::writer::tests::a_hole_with_flat_sides_across_a_pin_is_not_a_cylinder`. Only the number was out of date: the pin round the
  octagonal hole is a cylinder (96 facets of 3.75 degrees, which `cylinder.rs` takes for round) that the march cannot reach
  because the rim of the hole zigzags, and fitting finds it (180 faces to 126). The test says what it is about now: the only
  cylinder of the file is the pin (radius 6), the hole stays flat, and the volume is the pin's to 2e-3.

**The rule: fitting adds faces and no uncertainty.** `Solid::brep` runs the search without fitting and, where there is something left
for it to look at (`fit::worth_trying`: at most 20,000 triangles in no region and small flat regions), the search with it, and builds both
(`solid::build_faces`, `Looked`). The second is kept only if it has fewer faces and declares no more than the first: `max(deviation,
edge_mismatch)`, a quarter of the uncertainty of the file, or a tolerance if that is less (noise). That is the model; the rest is per
face, with the same numbers in the second search only (`Regions::budget`, `Regions::reach`, unbounded in the first, so that the search
without fitting is byte for byte what it was). A face goes back to triangles when its circle or its curve is farther than the budget from
the surfaces beside it (`circle_segment`, `crossing_segment`), when the corners of its circle are farther than the budget from it (the old
`spread` of 8 tolerances is now at most the budget), when the ends of its circle or curve were placed farther than the budget from it,
when a chord is beyond it (`chord_limit(..).min(budget)`), when a corner of it was moved farther than `reach` or a plane is off a corner by
more than the budget, and when a corner of it is farther than `reach` from its surface. No corner at all is moved farther than `reach`, the
largest distance of a vertex from the result of the search without fitting (`place_on` is given `reach / MAX_MOVE` as its tolerance when that
is smaller): a node between two nearly parallel planes, whose directions `regular::align` had settled with the fitted surfaces among them, was
placed 5.4e-4 away on model D (7.5e-5 without fitting), which made the `Deviation:` line 9.5 nanometres larger. `build_faces` keeps the
second result only if its `max_distance` is not above `reach` either (a guard: it did not fire on any of the four real models that fitting changes).
A circle that is refused is the chords of its chain
(the faces beside a plane that a fitted axis is not square to). `Brep::fitted` says which search the faces are from, and the seven
decimals that such a file keeps follow it (they followed `StepOptions.fit`, which would have lengthened every file).

**Result** (release CLI against that of `b36d9ff`; `--no-fit` is byte for byte the file of `b36d9ff` on the four models that fitting changes, and the default is
byte for byte that file on the model A, the model B and the model E, which fitting does not touch: more than 20,000 units are left):

| model | faces: before -> now | STEP bytes | `Deviation:` (largest distance of a vertex) | declared uncertainty | OpenCASCADE: volume, area off the STL's |
|---|---|---|---|---|---|
| Model G | 91 -> **76** | 76,612 -> 68,352 | 5.05e-4 (same) | 2.544e-3 (same) | 9.2e-4, 5.3e-6 |
| Model D | 2,131 -> **2,091** | 1,373,510 -> 1,352,140 | 5.35e-4 (same) | 1.903e-3 (same) | 2.1e-4, 1.0e-4 |
| model F | 5,390 -> **2,055** | 3,351,178 -> 1,696,777 | 2.289e-3 -> 2.288e-3 | 8.614e-3 (same) | 1.7e-4, 3.2e-5 |
| Model C (3 solids, 1 void) | 2,632 -> **2,612** | 1,733,583 -> 1,727,148 | 6.68e-4 -> 5.82e-4 | 1.171e-3 (same) | 1.4e-4, 5.1e-5 |
| model E, model A, model B | 74,508, 192,646, 155,389 (same) | same files | same | same | not run again (same files, checked by hash) |

The rule of the maintainer (on none of the seven models more faces, more bytes or a larger declared deviation than the old default) holds on
all seven, with the `Deviation:` line and the uncertainty of the file both as the "declared deviation". The mean distance of the vertices is
larger on three (model G 2.11e-5 -> 2.13e-5, model D 5.97e-6 -> 6.15e-6, model F 1.40e-4 -> 2.08e-4) and is not part of the rule: a triangle is
exact, and a face on a surface is within the tolerance of it. (`scripts/real_world_report.py --step --compare`, the same Windows PC, the binary
of `b36d9ff` against the one of this branch; the test `real_fitting_is_never_worse_than_the_search_without_it` in `tests/real_world.rs` checks
faces, bytes, deviation and the declared uncertainty on the four models that fitting changes.)

For comparison, the finder without the rule (the tree of the same day before the budget, with the median rule): model G 76, model D 2,082
(declared 6.6e-3), model F 1,692 (declared 2.4e-2), the model C 2,584 (declared 6.6e-3). The rule costs model F 363 faces, model D 9 of
its 49 and the model C 28 of its 48: the faces whose circles, curves and chords are 0.07% to 4% beyond the worst of what the search without
fitting declares (2.153e-3 on model F, from a circle of the baseline itself) go back to triangles. The time of
`convert`: model G 0.04 s (same), model D 0.09 to 0.42, model F 0.14 to 0.67, the model C 0.16 to 0.58: three to four times the time, a few tenths of a
second, and nothing on a model above the cap (the rule of section 7, at most +10%, is not met, as there).

**The independent reader** (`step/testkit.rs`, through the ignored `real_` tests: model G, the model C and the model B) reads model G (76 faces; 1.6e-3 off the
mesh's volume, 91 faces and 1.58e-3 without fitting) and the model C (1.5e-4, with and without), and the model B. It **refuses model D and model F
with and without fitting**: model D "more than two circles round its axis (3 arcs)" in a face of the file of the old default as well, model F "its seam
goes 6.28 round the profile, the face 1.40" without fitting and, with it, "a circle must lie in the plane of its face" (the axis of a circle
about a fitted cone is not the normal of the plane that cuts it to within 1e-9, and the reader wants exactly that; the circle is kept only
where it is within the budget of both faces, OpenCASCADE calls the shape valid, and the reader stops at the first face it refuses, so how many
more there are was not counted). So the reader is no judge of model F and model D before or after: OpenCASCADE is
(`--aligned` fails the same way with and without fitting on the three real parts it was tried on, 2.9e-5 to 1.0e-4 off parallel or
perpendicular, and is for the made-up parts).

**Not done, and the risks.**

* The `Deviation:` line was the one number that was larger in the first version of this section (model D by 9.5 nanometres, model F
  by 14): the cap on the move of a corner above removed it. It also took model F from 2,077 to 2,055 faces (probably because a corner that
  would have been moved farther than `reach` stays nearer to where it was instead of taking its curved faces back to triangles; not traced
  face by face).
* A fitted axis that is within `PLANE_ANGLE` of the normal of a plane could be turned onto it where the corners allow (the way
  `regular::align` does for the others), which would give those faces exact circles instead of chords and win back part of the 363, and let the independent reader read model F.
* The faces of model F are not the ones the maintainer opened (1,692): the new file has 111 cylinders, 20 cones and 20 tori, is valid
  in OpenCASCADE, and has not been opened in Fusion.
* `fit` is skipped on the model E (65,714 units left), the model A and the model B: nothing of this changes there.
* `convert --nurbs` (Rosso's B-spline faces, experimental) took its faces from the search without fitting (`analyse_with_fit(.., false)`) until
  2026-11-19 and follows the default search now, so `--nurbs --no-fit` is the old one: with the fitting the files have fewer faces on every model
  (model F 1,726 faces against 2,042, the model D 1,869 against 1,909, the model C 2,201 against 2,221) and they pass OpenCASCADE
  (`doc/design/nurbs-design.md`, "The writer, run on the seven models").
