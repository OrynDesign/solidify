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
(`step/testkit.rs`, `cargo test -p openstl-core --release -- --ignored real_`).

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
  (`doc/nurbs-design.md`). Decided with the lead: the canal fillets go to that study, and there is no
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

## 6. In progress: partially implemented, off: `fit.rs`

What exists (`crates/openstl-core/src/fit.rs`, switch `StepOptions.fit` -> `Regions.fit`, default `fit::BY_DEFAULT` =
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
