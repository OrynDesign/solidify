# Rounds: what the leftover of the real meshes is, the chords, and the search by fitting

What the patches that no recogniser takes (the "leftover": single triangles and faces of two triangles) really are on
the real models of `samples/real-world/`, how fillets, chamfers, cones, tori and spheres are recognised, and what stays
triangles. Every STEP file was judged by OpenCASCADE (`scripts/verify_step.py`) and by the independent reader of the
tests (`step/testkit.rs`).

## What the leftover is

Fitting each patch with a plane, a cylinder, a sphere, a cone and a torus (least squares on the distances of its
vertices, plausibility filters: a radius of at least 0.05 mm, a turn of a few degrees at least) showed that
**the leftover is analytic, not free-form**: on the model F 78% of it is tori (11% explained by nothing), on the
model E 68% tori and 12% cones, on the model D 43% cylinders and 38% tori, on model G 61% cylinders and 21% spheres.
Free-form describes only the model A hull and the model B.

- **A face of two triangles is not always bad**: it is a real flat wall for half of the pairs of the model D, but on
  the model F and the model E it is the quad of a tessellated fillet.
- **Fillet networks are not one surface per fillet.** A ball of constant radius rolling along a free curve is a chain of tori
  of equal minor radius whose axes wander (up to 90 degrees over a chain): a canal surface, which no analytic surface
  describes. It is the case for B-spline patches ([the note](nurbs-design.md)); there is no `Curved::Revolution`.
- **The corners on the edges are noisier than those inside the faces** (the exporter puts the nodes of an edge on the chords
  of its own mesh: 3e-4 to 1e-3 rms on the thin fillets of the model E, against 3e-5 inside). Hence the boundary limit
  (`Regions::boundary_tolerance`) differs from the tolerance of the interior.

## Chords where no exact edge is known

A torus running into a flat face that cuts it, or a cone or cylinder that ends against loose triangles, meets its neighbours
along a curve that `brep` cannot write. The mesh has that curve as a chain of straight edges between corners that lie on both
surfaces (as the mitres of two chamfers have always been written), so such a face now ends along **chords**
(`chords.rs`, `brep.rs`, `shapes.rs`, `bands.rs`; `Boundary::Chords`). The rules, each a number somebody may want to change:

1. **A corner** that cannot be put on its surface within `Regions::boundary_tolerance` (3.3e-5 of the size of the part, at most 14 tolerances: about 1e-3 mm for the real models)
   sends its face back to triangles: the one rule of the boundary of the whole recognition.
2. **A chord** may be off the surfaces it bounds, at its middle, by `chords::chord_limit`: 1.5 times the sag of the facets of
   those faces, never less than the boundary limit, at most twice the boundary limit (`CHORD_CAP_OVER_BOUNDARY`, about 2e-3 mm for the real models;
   for the faces that `brep` builds the cap follows `precision::chord_base`, [below](#the-cap-of-a-chord-follows-the-size-of-the-part-not-where-it-lies)). The tab rims of the model F (r 0.3 fillets of R 2) sag
   by 1.1 to 1.6e-3: a limit of 6.7e-4 would have kept all of them as triangles. A chord beyond the limit sends its face back
   to triangles; raising the cap raises the declared uncertainty of every file.
3. **The deviation is declared**: the largest chord deviation is part of `Brep::deviation`, so the file declares four times it
   as its uncertainty (model E 5.6e-3, model F 8.6e-3, model A 4.2e-3); `Brep::exact_deviation` is the same without chords.
4. **Seven decimals at least in a file with chords** (`CHORD_POSITION_UNCERTAINTY`): the writer rounds a computed position
   to a thousandth of the uncertainty, and with six decimals three thin triangles of the model E (3 to 14 mm long, 0.03 to
   0.5 wide) are not valid faces for OpenCASCADE. Only OpenCASCADE sees such a face; the independent reader judges by the
   declared uncertainty, which covers it. The same holds for files made with the search by fitting.
5. A profile circle whose centre is within twice the limit of the axis is a sphere and no torus (`on_the_axis`): the model E
   had a torus of major radius 9e-5 and minor 0.3, a spindle that OpenCASCADE finds self-intersecting.
6. A torus that is part of a ring may end against a flat face along any straight edge (`Edges::Cone` in `bands.rs`); a band
   that is only part of a ring is not killed by a neighbour that is no surface found (`resolve` is a greatest fixed point).
7. A ring may end against loose triangles and the facets of a tessellated fillet (flat regions of at most
   `MAX_FACET_TRIANGLES`): `shapes::alive_of` used to kill a cylinder, cone or torus found from a circle unless every face
   across its rings was another surface that was kept, so that the wall of a bore whose mouth is a free-form cap, or a
   chamfer beside a fillet that no surface fits, stayed triangles. The ring is now a chain of chords like those of the fitted
   faces and `brep` holds it to the same limit (`chord_limit`): a ring of N facets of radius r lies inside its circle by
   r (1 - cos(pi / N)), so the same bore is a face with 256 facets and triangles with 48, at every size and turn. A ring
   against a flat region of more than `MAX_FACET_TRIANGLES` that is not square to the axis is an ellipse, which the sag of a
   chord cannot judge, and still needs a face across: without that rule `part-05` went from 409 faces and valid to 102 and
   invalid in OpenCASCADE (a cone whose ring ran against a tilted plane, 58 B-spline edges). More faces alive means more
   regions to give up, one round of `brep::build` after another (a loop that touches itself takes the next one with it), and
   `MAX_ROUNDS` is 16 and no longer 6: with 6 the fitted search of `part-35` at the fine mesh ran out of rounds
   and the file came from the search without fitting (7,664 faces against 5,672; 6,496 with 16); the 16 change nothing
   without this (no part of the 46 changes on its own). Measured on the 46 parts of `scripts/truth_bench.py` (45 at the fine
   mesh) against the build before: medium 12 parts change, 72,318 faces to 69,389 (-4.1%, a bracket 1,035 to 315, another
   393 to 103), none has more; fine 21 change, 448,591 to 435,511 (-2.9%), one has more (`part-35`, 5,672 to
   6,496: planar facets beside the new faces whose outline touches itself go back to triangles); coarse 5 change, -3.4%.
   Every changed file is valid in OpenCASCADE but `part-26` at the fine mesh (its box, volume and area, as before),
   and so are `part-35` at the fine mesh and `part-23` moved ten diagonals from the origin, which an
   earlier version of this made invalid (a horn torus; a cone strip 0.02 mm wide) and the fixes of `brep.rs` for outlines
   that touch themselves cured; the declared deviation is the same (largest change 6.8e-5 to 9.7e-5 mm). The tangent chains come nearer the original's: of 480 edges of the original CAD files of eight of the changed
   parts, 169 have the same chain (the contour of a chamfer) in the build before and 214 in this one, and of the 287 on chains
   of four edges or more, 47 and 90.

**The rule to keep: anything that raises the declared uncertainty, or changes how positions are rounded, must re-run the
model E in OpenCASCADE** (and the model F, the model A, model G, model D and the model C, with `--solids 3 --voids 1`). It is the
only check that sees a thin face made invalid by rounding: the first version of the chords passed every test of the repository
and made the model E and the model A invalid. Also: Cargo shares one target folder between trees and judges a path dependency
fresh from the times of the files alone, so a binary built in another tree can be the one that is run for the tree under test
(it happened); touch the sources before every release build whose numbers you will quote.

### The cap of a chord follows the size of the part, not where it lies

The boundary limit is capped at 14 tolerances, and the tolerance follows the largest coordinate of the part ([tolerance-design.md](tolerance-design.md)):
a part within 20 mm of its origin has a limit 10 to 15 times tighter than the share of its size (3.3e-5), while the sag of a chord is the
deflection of the mesh, which follows the size. On the 46 parts of `scripts/truth_bench.py` (their frames are those of their CAD) the cap
bound in 40, and at the medium mesh `brep` gave back at the gate of the chords 741 curved faces that the searches had found (about 40,000
triangles, and 437 more beside them). The thermistor holder lost six of its seven: three cones, two cylinders of radius 4 and a bore, with
chords off by 1.8 to 2.7e-3 mm against a limit of 2.4e-4.

`brep::attempt` now caps the chords of the faces it builds by twice `Regions::chord_base`, the larger of the boundary limit and 3.3e-5 of the
diameter (`precision::chord_base`): the same at every position, and the file declares at most 2.64e-4 of the size as before. Two guards, each
found by a corpus model that broke without it:

- `fit::peel` and the march of `bands.rs` keep the narrow cap, because it is also what tells a wrong surface that fits a patch (its chords
  leave it at once): with the wide cap in `peel`, `corpus-54` went from 3,989 faces to 4,532 and from 210 cylinders to 93 (a torus of R 1.9
  took the units of the torus of R 8.9); with the narrow one it is 3,273 and 211.
- A file whose wide cap leaves a curved face narrower than `chords::THIN_DEVIATIONS` = 64 deviations (sixteen of the uncertainties it
  declares, four deviations each) is built twice: with those faces back to triangles (the others keep the wide cap) and with the narrow cap,
  all of it, which is what was done to the whole file before. A thin strip is what a smooth surface makes of its rows of
  facets, which a cone or a cylinder fits to the sag of a chord: the rows of a dome of `corpus-44` are seven cones 0.17 mm wide and an invalid
  solid; in `corpus-25` a strip 0.28 mm wide, the same face as before, sticks out of the box of the mesh by more than a facet may once the file
  declares 0.048 mm (it was 0.011). The first build is kept when it has fewer faces than the second and declares no more than the second
  does or 3.3e-5 of the size of the part (`Regions::chord_base`): see [below](#faces-that-the-search-found-whole-and-brep-gave-back).

Tests: `chords::a_part_on_the_origin_has_the_chords_of_its_size_as_on_the_plate`,
`chords::a_curved_face_too_thin_for_the_uncertainty_keeps_the_file_to_the_narrow_cap`. The 46 parts of the truth bench, default mode, true
faces found against sw-dev before the change (parts that change, none recovers fewer): coarse 12, 66.8% to 68.7% (tori 16.4 to 35.7), faces in the files
83,279 to 81,421; medium 18, 74.1% to 75.6% (cylinders 60.5 to 62.8, cones 76.2 to 82.8, tori 52.8 to 56.6), 253,126 to 234,884 faces, edges
that are one edge 90.2 to 91.7%; fine 9, 74.2% to 75.7% (cylinders 59.1 to 62.1, tori 46.9 to 53.1), 771,421 to 730,820 faces (45 parts). The other parts are the same file. The largest declared uncertainty of a changed file is 2.6e-4 of the diagonal at the coarse mesh
(it was 1.9e-4), 2.3e-4 at the medium and 1.3e-4 at the fine, the last two as before (sw-dev declares 9.6e-2 for one fine file, `part-26`, here too). The changed files are valid in
OpenCASCADE and pass `check_fidelity.py` but for what sw-dev fails too (the surface, the area and, for the second, the volume of part-45 and
part-39; four volumes of coarse parts at 1.0 to 1.5e-3) and two cases that are new: the volume of part-45 at the medium mesh, by a hair (1.006e-3 against a limit of 1e-3), and,
at the fine mesh, one strip of a bore wall of a part (0.16 mm wide, 11 mm long, 185 deviations across) whose samples the check puts 1.1e-3
below the plane of the base: it evaluates them on the surface midway between the nodes of its own tessellation, which for a face this thin
are outside its edges (tessellated finer, none of the nodes is outside the box), and the box has no allowance for the sag of the tessellation,
as the surface has. The guard of thin faces cannot tell it from the files that pass: more than a dozen changed files that pass have a curved face that
reaches the box and is 70 to 190 deviations across. The thermistor holder scaled by 0.1 and 10 and turned is 4,144, 4,109,
4,145 and 4,009 faces with the uncertainty in proportion (before 4,530, and an uncertainty that went from 8.9e-6 to 6.1e-5 as it turned).

**What is left at the medium mesh** is told in the sections on where the curved faces of the 46 parts are lost and on the faces that no search
finds. The part-15 of the truth bench has no analytic face left: it keeps as triangles one free-form face of 44 mm2 (2,876 triangles at the
medium mesh) and six extruded walls of free-form profile, which only `--nurbs` writes.

## The search by fitting (`fit.rs`, on by default; `--no-fit` turns it off)

`crates/solidify-core/src/fit.rs` finds cylinders, cones, spheres and tori in the units that nothing took, **without a circle to
start from**: the fillet round a tilted hole, a chamfer cut by another surface, the rim of a part square to nothing. It fits
a neighbourhood of loose triangles and small flat regions by robust least squares (Levenberg-Marquardt on the distances of the
corners, a cost that grows slowly beyond a scale that comes down in steps), takes the neighbours that lie on the surface, and
checks the result (corners within the tolerance, boundary corners within the boundary limit, a radius of 0.05 mm at least, a
turn of 8.6 degrees at least, the facets all on one side). A face found has no rings and no sides: `brep` ends it along the exact
curve where it knows one and along chords where it does not. It runs before `resolve` (a band that ends against a fillet needs
it to be one: fitting after `resolve` gave the model F 5,055 faces instead of 1,700).

Decisions and rules to remember:

- **Fitting adds faces and no uncertainty.** `Solid::brep` runs the search without fitting and, where there is something left to
  look at (`fit::worth_trying`), the search with it, and keeps the second only if it has fewer faces and declares no more than the
  first (`max(deviation, edge_mismatch)`). Per face, the same numbers hold in the second search only (`Regions::budget`,
  `Regions::reach`): a face goes back to triangles when its circle, curve or chord is farther than the budget from the surfaces
  beside it, and no corner is moved farther than `reach` (the largest distance of a vertex from the result of the search without
  fitting). `--no-fit` is byte for byte the old file. The maintainer's rule: on none of the seven models more faces, more bytes or a
  larger declared deviation than before.
  The budget has a floor (`fit_budget` in `solid.rs`): the largest of what the search without fitting declares, the tolerance and
  one share of the size of the part (`precision::BOUNDARY_RELATIVE` of `planar::size_of`, never a sum). A clean mesh declares
  millionths of its size and the faces that fitting finds there end in chords that sag by a thousandth of a millimetre; on nine CAD
  parts at three meshes a third of a share takes back 13 of the 27 cylinders that the budget refused, one share 24, a budget a thousand
  times larger 27. The floor has no cap of 14 tolerances like the limit of the boundary (`precision::boundary_limit`); measuring it
  with one is open.
  The curved faces of the search with fitting may also move the volume of the part off its facets (a true surface is not the volume of
  the facets inscribed in it, and the check of the project allows 1e-3) by 5e-4 of it more than the search without fitting did
  (`Brep::chord_volumes`, estimated from the middle of every triangle: within a few per cent on cylinders, a fifth too much on free-form
  walls). The surfaces that add the most go back to triangles first, and a result that is still over is left to the search without
  fitting (corpus-08.stl: 374 faces; 44, invalid, with a volume 1.1e-3 over, before; 66 and valid now).
  Two cylinders about parallel axes that touch and are tangent to within a tolerance (`tangent_cylinders` in `brep.rs`) are left a
  hairline (0.05 tolerance) from the tangent place: circles whose centres were rounded to the digits of the design cross by a micron
  and OpenCASCADE finds the wire of the face crossing itself.
  A cylinder and the flat faces that touch it along a line (the fillet between two walls, the end of a slot) are made exactly
  tangent (`tangent_planes`, run before `tangent_cylinders`, which still leaves two circles a hairline apart: the axis moves across
  itself by what the walls ask, two tolerances at most), and a corner where they meet is put on the line of contact
  (`on_tangent_line`). Why: fitted on their own they were a few microns off tangent, and tangent surfaces a micron apart cross at a
  tenth of a degree. In Fusion the 1 mm fillet along a tangent chain of 54 edges of `part-28` failed 6 times in 6 on our file and
  worked 5 in 5 on the original, with the same 92 faces; the original has every corner on its surfaces to 1e-10 mm and every tangent
  pair to 1e-14, ours had corners up to 7e-5 mm off (a tolerant edge in Fusion, with that very tolerance). On 351 sampled edges of 14
  parts a 1 mm fillet works on 85% of the chains whose corners are within 1e-6 mm of their surfaces and on 43% of those above 1e-5 mm
  (88% and 62% in the original files). Measured with `scripts/fusion_compare.py` and OpenCASCADE (the distance of every corner from the
  surfaces around it, the angle of the curves and of the faces at the joints).
  The B-spline where two surfaces cross (two cylinders, a cylinder and a cone, a plane that cuts a cone) left its ends 0.03 to 0.3
  degrees off the edge it goes on with: three points tie a cubic down at its end, and the corner is placed after the curve is made. Its
  ends now go along the cross of the two normals at the corner (`meeting_ends`, from `crossing_curve` and `intersection_curve`, and
  `BSpline::set_ends` moves the control point next to an end with it and turns it to that direction): on the 14 parts the joints of a
  spline with a line or an arc that were over a thousandth of a degree are 0 where they were 12 (`part-28`), 8 (`part-41`),
  40 (`part-33`) and 20 (`part-09`). The surfaces must cross at more than ten degrees (`GRAZING_SINE`) at an end for
  it to have its direction (each end on its own): the normals of fitted surfaces are a twentieth of a degree off, which at a
  shallower crossing is no direction (at a hundredth of a sine 194 of the 265 cylinders of a model of twelve thousand faces went
  back to triangles). What is left is not in the curve: two splines that meet at a
  corner of surfaces that `align` left a twentieth of a degree off one another (0.04 to 0.12 degrees), and a crossing of two cylinders
  that all but touch (0.03 degrees).
- **Surfaces that are tangent in the design touch exactly (`contact.rs`, `brep::made_exact`, the writer).** In Fusion, Press/Pull of a face succeeds
  97% of the time beside a clean joint and 65% beside one where two faces that should be tangent have normals more than 1e-5 degrees apart along their
  edge (two populations: 73% where the worst joint is under a hundredth of a degree and 12% from there up, 148 of 204 against 11 of 92 in the fifth round, so
  the angle to reach is 0.01 degrees and not 1e-5), and that angle grows with the square root of how far the two surfaces are from touching (`sqrt(2 g / r)`: a micron on a millimetre of radius is
  a tenth of a degree). `check_exactness.py` counts those edges: 620 of 999 on the 14 parts were over (cone-plane 252 of 263, cylinder-plane 156 of 483,
  cylinder-torus 100 of 118, cylinder-sphere 66 of 66, plane-torus 16 of 37, cylinder-cylinder 19 of 21), 3,551 of 5,806 on the truth meshes, and 152 of 1,497
  on the original files (all free-form). Four causes. The apex of a cone and the centre of a sphere or a torus were a hair off the flat faces and cylinders they
  touch, and the angle of a cone was not that of its chamfers (`make_tangent`: the least move, the axis and angle that two chamfers a hair off symmetric
  ask for, the radius or the tube that a cylinder asks for; and a cone that two chamfers touch and a cylinder ends is turned and slid so that its lines of contact
  go as near as the data allow to the corners where the cylinder meets the chamfers, the chamfers held exact: `fit_corners`, for a corner off its line by more than the
  rounding of the numbers; all of it kept where the corners of the surface stay as near as they were and within `reach` and the boundary tolerance, and only where the noise
  of the numbers is at most 0.3 of the tolerance, which an `f32` coordinate meets and a number rounded to a lattice does not). The ring where two surfaces about one axis meet came from the mean of the corners found on it (`ring`: from the surfaces, kept within a tolerance of the
  corners; a cone against a cylinder crosses it and keeps the corners). A corner where a straight line of contact meets another surface was left anywhere in the
  double root by the eight Gauss-Newton steps of `place_on` (`on_contact_line`, tried first; two lines that miss one another by more than a hundred times rounding
  leave it to the steps). And the file: a flat face was placed at a vertex written to 8 decimals and the sizes of a surface to 12, a gap of 1e-8 and 0.02 degrees;
  now a size is what 12 decimals say (`snap_sizes`) and the normal and place of a flat face that a curved face is tangent to, the place and axis of a curved
  surface and the centre of a circle keep every digit (OpenCASCADE closes the boundary of a face in the parameters of its surface to 1e-7 over the largest radius of
  the surface, and a meridian plane that a centre rounded to seven decimals leaves 5e-8 off the axis is off by that over the radius of the inner ring of a thick
  torus: once the surfaces are exact it no longer widens the tolerance of the edges to cover it, and it refused the torus of one model). `made_exact` makes the faces once more with all of it on, after recognition has chosen them (what fitting may add is judged by what the
  search without it declares, and a more exact result declares less), and keeps them unless they have more faces or declare more than 1% more uncertainty
  (or the rounding of the numbers, for a part whose faces are all exact), in which case it tries once more without the fit of the cones to their corners: a corner that cannot be put on its surfaces within the move limit stays where the mesh has
  it, and an exact surface leaves it farther off. On the 14 parts, over 1e-5 degrees 620 of 999 to 320 of 1,004 (cone-plane 109, cylinder-plane 63, cylinder-torus 68,
  cylinder-sphere 38, plane-torus 12), joints over a thousandth of a degree 218 to 99, corners off by more than a micron 5.6% to 4.7%, and the feature edges of
  2 mm and 20 degrees (the ones the Fusion tests take) with an end more than 1e-6 mm off 29.4% to 7.5% (original files: 6.1%), with the same faces (but one part: 1,561 to 1,263) and 0.33% fewer
  bytes. On the truth meshes (coarse and medium) over 1e-5 degrees 3,551 of 5,806 to 2,386 of 5,811 (cone-plane 1,123 to 599, cylinder-plane 635 to 307, cylinder-torus 269 to 118)
  and joints over a thousandth of a degree 827 to 483, with no mesh worse than before by more than two tangent edges; of 137 meshes none has more
  faces (1,047,119 to 1,046,821), bytes are +0.16% (two parts of about a hundred faces +10.5% and +11.2%: a flat face now has its own point and direction), five declare up to 0.5% more
  uncertainty (under the 3e-4 of the diagonal, as before), and none that OpenCASCADE accepted is refused. Tests: `contact.rs` (a cone, a sphere and a torus made tangent at
  three sizes and a turned axis; a cone fitted to its chamfers and corners; the ring of every pair; the line and the corner; the sizes of twelve decimals) and two parts that are none of the models (a box with
  every edge rounded, a slab with its top edge rounded and chamfered; three sizes, turned, five meshes), where the worst angle falls from 5e-3 degrees (cylinder-plane),
  1e-3 (cone-plane) and 2e-4 (cylinder-sphere) to 3e-5, 1e-6 and 1e-6; `writer.rs` (every digit of the normal, the place and the axis; the seam of a thick torus: a bell whose torus touches its wall and its top, three sizes, turned).
- **The search is limited by its work and by no count of triangles.** The fits cost at most 30 million distance evaluations
  (about four seconds), counted and not timed, so the result is deterministic; a search that is out of work before it has
  been through half of its seeds is dropped whole. It was a skip above 20,000 units that nothing took. Why: the work a part
  asks for goes with its surfaces, not with its triangles (part-18 at 3.4 times the triangles asks for twice the work), so a
  count of units refused the same part meshed finer (the search never ran in 131 of 270 cases of a cylinder with a curved
  edge, in nine parts of the public CAD repositories), while a hull that needs ten times the work gives fragments and, on the
  model E, a shape that OpenCASCADE refuses: with the drop, the model E, the model A and the model B come out as before, three
  to four seconds later. A part that needs more than the limit is dropped too (part-18 at 2e-5 of its diagonal needs 81
  million): the limit, not the mesh, is what is left to raise.
- **Seeds, neighbourhoods and fits go with the surface and not with the mesh.** A unit is a seed if it turns from a neighbour
  at all (it was 1.5 degrees: the same fillet meshed ten times finer had no seed); a neighbourhood that is flat within the
  limit, or that a surface fits and is only too short to turn by the 8.6 degrees that `plausible` asks for, grows fourfold up to
  three times while all of it is on the surface (24 triangles of a fine mesh are a speck of the fillet; across the end of a
  surface a bigger one would only have the next surface in it). A surface is fitted to at most 4,096 corners of its patch,
  drawn evenly (a torus of fifty thousand triangles took 30 million evaluations to be fitted again as it grew), and judged
  by every corner.
- **A face that fitting finds is a face OpenCASCADE accepts, or it is triangles.** The search now runs on big meshes, and what it finds
  there has ends of the B-rep that the search without fitting never met. Five rules, each told by a shape and by no size, each a unit
  test on a shape that is none of the models, and the sweep of the 138 truth meshes (46 parts at three qualities, `OpenCASCADE` and
  `check_fidelity` on every one that changes) is the check that a change to the recognition has to pass before it is merged:
  (1) where a plane is all but tangent to a cone, the points of the conic between two corners slide along it when they are moved onto
  it, change places, and the spline through them doubles back on itself: when a point slides along the chord by more than a quarter of
  the way to the next, the edge stays the chord (`intersection_curve`); (2) a conic that bows away from its chord by more than half the
  width of the facet that the plane is (a flat region of two triangles, the quad of a tessellated fillet) comes out through its far
  side: the edge stays the chord; (3) a cone or a torus whose only loop is a ring of chords round its axis is a polygon about a point
  that is no regular one (the apex, the tip of a tube that crosses its own axis) and that no seam reaches: only a cap bounded by one
  circle is a face, the rest goes back to triangles (a sphere keeps its corners of a rounded box); (4) a loop whose chords touch,
  cross or fold back on one another within the tolerance is no outline (a needle cut into a cylinder that comes back along its own
  wall): its face goes back to triangles. A major radius under the minor one is no reason to refuse a torus: real fillets of small
  bosses have it (a sweep with that rule gave a quarter more faces on one truth part and a tenth more on another); (5) a surface is fitted to at most 4,096 corners of its
  patch: half of it lost a torus of four and a half thousand triangles to the noise of a real mesh.
- **`plausible` asks for a median corner within `TYPICAL` = 9 tolerances of the surface**: a strip one facet wide has only
  corners on its edges and none inside to judge, and the boundary limit let it be a piece of anything smooth (a fine sphere
  gave 38 cones and cylinders out of single rows of facets). Measured on 238 fits of the real models: 5.4 tolerances at most.
- **A facet may lie inside its surface by at most a twentieth of the radius** (`fit::MAX_SAG`); a fourth let in tori and
  cylinders rounder than their facets (the model D's volume was 4.2e-3 off the STL's; the limit for curved faces is 1e-3).
  Two neighbouring flat facets of a round surface turn by 30 degrees at most (`MAX_FACET_COS`), or the walls of a ten-sided prism
  are taken for a cylinder.
- **`brep::grazes`**: when the normals of the two sides make less than ten degrees at the middle corner of a chain, with `fit` on,
  the edge is the chain of chords and no B-spline: the intersection curve of two surfaces that meet at a few degrees slides
  along them (an edge tolerance of 0.068 mm in OpenCASCADE on one face of the model F). A crossing, such as a hole across a
  cylinder, makes large angles and is not touched.
- The axis of a surface found by fitting is not exactly the normal of the plane that cuts it (a cone of the model F is off by
  8.4e-4 rad, its circle by 6e-3 mm), so a circle that is farther than the budget from both faces is written as the chords of its
  chain. A fitted axis within `PLANE_ANGLE` of a plane normal could be turned onto it (as `regular::align` does for the others),
  which would give those faces exact circles and win back faces; not done.
- A cylinder that meets a quad of a tessellated fillet has the chords of the chain for its edge, not an ellipse through the plane
  of the quad: the first version without this raised the model E's declared uncertainty from 5.6e-3 to 5.4e-2 and the file was
  INVALID in OpenCASCADE (the curve left the fillet by 1.4e-2). An end against loose triangles and such quads is accepted for an arc
  that the march found (`bands.rs::march_pass`): 12 new cylinders on the model E, uncertainty 5.6e-3 to 7.0e-3.

Result (release CLI), faces without and with fitting: model G 91 to 76, model D 2,131 to 2,091, model F 5,390 to 2,055
(111 cylinders, 20 cones, 20 tori), the model C 2,632 to 2,612 (3 solids, 1 void); all valid in OpenCASCADE, volume and area within
2e-4 of the STL's, `Deviation:` and declared uncertainty not larger. The conversion takes three to four times as long on the
models it changes (a few tenths of a second). The test `real_fitting_is_never_worse_than_the_search_without_it` in
`tests/real_world.rs` checks faces, bytes, deviation and declared uncertainty on those four models.

In Fusion (2706.1.17) the default search was verified on the model F and model G: real cylinders (Press/Pull changes the diameter),
Model G reproduced well, worse with `--no-fit`.

## A torus cut by a hole or a rib

A fillet at the foot of a pin that a hole, a rib or a slot cuts was nothing but triangles at every mesh (a pin on a plate with a
foot fillet and a hole across it: 1,065, 4,398 and 17,735 faces at the coarse, medium and fine mesh, no torus). The traces of
the march and of `brep`, on shapes that are none of the reference models, gave these causes:

1. **The march took the wall of the hole and gave the whole band up.** The long triangles that close the cut are chords between
   two rims that lie on the torus, so their corners pass and their middle is 5 mm from it. A cylinder already left such units
   out (`MAX_SAG`); a torus refused the band at the first of them. A torus now leaves out the units whose middle is farther from it
   than `MAX_CHORD_SAG` of their length (0.125: neighbouring facets turn by 30 degrees at most, a chord of that turn sags 0.066 of
   its length, twice that is the limit; `is_chord_across`) and the units that face the other way than most of it (a plane that
   cuts it has its corners on it). **Only a torus**: for a cone or a sphere the same rule took the flat quads of another surface
   for chords and made nine cones of the rounding of a corner (a part of 220 mm: 1,890 faces and 4e-5 mm declared became 1,818
   and 0.15 mm).
2. **A torus could not end against loose triangles** (`Edges::Torus`), only against flat regions. It may now, where the triangles
   are the wall of a hole (the same test of the middle) and the chords of that edge are within `chords::chord_limit`: a torus
   whose chords `brep` would give up is not taken, so that what else is in its units is still found (without this the model F
   went from 1,366 to 2,630 faces).
3. **A wall that a rib or a step cuts has more than two ends**: the pin of the rib has three heights (its foot, the top of the
   rib, its top). Rings against flat faces square to the axis are ledges and no longer count (`wrong_ends`): two other ends at
   most and one at least, or the wall is two walls that a step separates (a bore through a plate and the part above it: one
   corpus model went from 66 to 44 faces and a volume 1.1e-3 over the STL's).

Measured on a pin with a foot fillet (the same faces at 0.1 and 10 times the size and turned about a skew axis, except where
said), **fine mesh**: a rib across the fillet 501 faces to 13 (turned: 11,981 to 13; valid in OpenCASCADE), a pin with two ribs
521 to 28 (not turned: 11,939 stay); a hole across, tilted and parallel through the fillet 17,733, 17,944 and 18,023 to 915, 300
and 326 (the hole across, turned: no gain); a hole across a pin without fillet 406 and 151 to 10 at the medium and fine mesh. The
seven real models: model F, model G, model D, the model A and the model B byte for byte; the model C 2,529 to 2,256 faces and the
model E 74,647 to 74,601, valid and faithful, the declared uncertainty as before. Tests: `is_chord_across` and `wrong_ends`
(a fixture of the rib at the fine mesh weighs 1.3 MB and was left out).

**Not solved.** (a) The foot fillet cut by a hole at the coarse and medium mesh, and when the part is turned: the chords against the
wall of the hole are past `chord_limit` (it follows the largest coordinate of the part), and only an exact edge would keep the
torus: the wall as a cylinder, which `crossing.rs` finds but whose boundary mixes arcs against flat faces, the torus and the pin
that `analyse_cuts` refuses. (b) The edge of a tilted plane across a torus as the B-spline through the corners on both surfaces
(`Boundary::Crossing`, as for a cylinder) takes the rib to 13 faces at the coarse and medium mesh too (929 and 3,067), and was
left out: on one truth mesh (a part of 76 mm at the medium mesh) it declared 1.7 mm of uncertainty, and neither the crossing curve,
the straight edges of the cones nor the chords are where it comes from (not found). (c) A torus cut by a slot whose floor is above its
foot has three rings and is refused: a torus of many rings is the fragments of several fillets in the real models. (d) Two truth
meshes at the medium mesh have 1.5% more faces: small cylinders (radius 0.25 and 1) go to a group that `brep` gives back as triangles.

## What three public CAD parts lost (part-33, part-35 a and b)

`scripts/truth_bench.py` said which faces of the original STEP files the file did not have, and traces of the search (not kept)
why. At the medium mesh, the one of the Fusion kit, 95 of the 634 true faces of the three parts were lost: 27 found whole and
given back to triangles by `brep`, 23 found in pieces, 40 never found (strips of a cone 0.02 mm wide, fillets of 0.4 mm: the mesh
does not tell), five free-form blends (`--nurbs`). Over the 46 parts of the bench at that mesh 1,653 faces are lost: 1,051 never
found (347 of them cylinders), 283 in pieces, 188 or more found whole and given back for the sag of their chords. Two causes were
rules of noise and none of shape:

- **A corner that slid.** Where a slot ends in a hole whose wall is tangent to the fillet the slot cuts, three surfaces are tangent
  at one vertex, and the point of the curve between the two curved ones that is nearest to a corner that is off them by a tenth of
  a micron is a millimetre along them (the sine of their angle there is 1e-4): the end of the spline came out 0.1 to 3 mm from its
  vertex and `brep` gave both faces up (`give_up`: nine cylinders of the skirt, and with them the pieces of its R 11 fillet). A
  corner that is within the budget of both surfaces stays where it is (`corner_on`; the search without fitting, whose budget is
  infinite, moves every corner as before).
- **A curve that grazes at one end had no direction at the other.** `meeting_ends` gave the ends of a crossing curve their direction
  (the cross of the two normals) only where the surfaces crossed at more than ten degrees at both of them; the saddle curves that the
  first rule keeps graze at one end, and the other went without it, 0.25 to 0.30 degrees off the edge it goes on with. Each end has
  its own now (`[Option<_>; 2]` through `meeting_ends`, `BSpline::thinned`, `interpolate_ending` and `set_ends`).

Measured on the 46 parts at the medium mesh, the two rules recover 9 true faces more (4,732 to 4,741 of 6,385) and take 406 faces
out of the files (253,126 to 252,720); two parts change, the skirt (184 to 191 of 202, 2,484 to 2,148 faces) and part-35 (233 to 235 of 268, 1,694 to 1,624), five more in the control points of a spline end, the other 39 files are the same,
every file is valid. At the fine mesh only the skirt changes in what it recovers (179 to 185, 6,485 to 5,650 faces), at the coarse
one none. The seven models give the same files, also with `--nurbs` for the four smaller ones; of the 34 models of the dev corpus
31 do, two are refused as before and one (corpus-42) goes from 819 to 725 faces with the same deviation and uncertainty. The joints
that `check_exactness.py` counts (the seven parts whose file changes): 1,060 to 1,076, those over a thousandth of a degree 242 to
231 and over 1e-5 degree 635 to 643 (59.9% and 59.8%); the worst joint of the skirt is the 0.12 degrees it had (0.30 without the
second rule). The skirt, part-35 and part-36 turned and in two sizes give valid files of as many faces or fewer, with the same
deviation and uncertainty; the plates of rounded corners and edges that `truth_bench.py` makes of OpenCASCADE (a ring, a horn, a
spindle, a sphere, a box, three corners of a radius under that of the edge) give the same files at three meshes but one, 15 faces
fewer.

What was tried and is not in the program, and what is not solved, from the same data:

- **A torus ending against loose triangles that lie on it** (`march_pass` refuses a torus with a loose triangle across an edge that
  is neither a ring nor its profile when that triangle lies on the torus; without that clause the middle of the edge only has to be
  within `chord_limit`). It makes part-36 1,561 to 863 faces and part-23 4,757 to 2,783 at the medium mesh, and finds 72 faces
  more of the part-18 wrench at the fine one, but it is not safe. A copy of part-36 turned by 23, 41 and 67 degrees comes out with a
  plane whose loop is reversed (area -232 mm2, the file 7.6% short of the mesh's area, the shape valid: `verify_step.py` fails the
  area), and at the fine mesh of part-20 four fillet tori go back to triangles (4,333 faces become 5,717): a torus fragment of
  six to twelve facets is taken beside the big torus, which the old clause left to be absorbed into it, and `brep` gives both up at
  the chord check.
- **Giving up the smaller of two curved faces whose chord is too far from them** (`attempt` gives up both: a fragment of a few
  facets takes the big face with it). At the medium mesh it recovers 13 faces more over the 46 parts and takes the skirt from 2,484
  to 1,487 faces, with none of the parts worse, and on the dev corpus three models lose 3 to 14% of their faces; but one of them
  (corpus-44) declares 0.152 mm where it declared 0.00004, above 3e-4 of its diagonal: nine cones that were given back are kept, a
  sliver of them of 0.02 mm2 with its edge 0.04 mm from the mesh. The error of those cones has to be capped under the gate first.
- **The nodes of a ring** are off the circle by more than four tolerances at an edge (`boundary_with` asks no more of the chords of
  a ring): allowing the limit of the boundary found 11 cones more of part-35 at the fine mesh and cut 67 faces of
  part-36, and left the joints of the new faces up to 0.45 degrees off tangent (0.04 before). Not done.
- **Faces that end in chords against loose triangles at the medium mesh.** The sag of the facets (1e-4 of the diagonal) is above
  the cap of two limits of the boundary, which the declared uncertainty (3e-4 of the diagonal) fixes. The way out is an exact
  edge, that is, to recognise what lies across.
- **A vertex blend that is a B-spline** (a plate whose corner radius is under its edge radius: 18 faces in the original, 563,
  2,874 and 11,600 here at the three meshes): the cylinders beside it are lost with it.
- **A cone strip whose corners are nearly all edge nodes** has a profile that is no line to within the limit, is fitted by a circle
  of a radius of hundreds and refused (`march_pass`: its centre is on the other side of the axis); so is a spindle or a horn torus.
- **A box with every edge rounded, at the finest mesh** (13,978 faces for 26): a facet of a strip has a sliver of the sphere in its
  region and one triangle of its core is left, where a trim needs two.

## Where the curved faces of the 46 parts are lost, and the two changes that came of it

At the medium mesh of the bench, 858 of the 2,661 curved true faces (25,866 mm2) are not recovered. Traces of the search (not kept),
joined to the faces of the original through the true face nearest to each triangle, say where the program lets each one go
(faces, mm2):

- **Never a candidate**: 361, 8,087. The 160 cylinders of 4 mm2 and over (6,120 mm2, 37 triangles at the median) are mostly fillets
  (131) bounded by curves where other fillets or free-form blends cross them, with no circle of their own to start a march from;
  the search by fitting does not reach them either (the reason is not found). The largest block, not touched.
- **Refused by `march_pass`**: 127, 8,331. The rule of the ends of a cylinder (`wrong_ends`): 59 faces, 5,362 mm2. The clause of a
  torus that ends against loose triangles: 30 faces (27 tori of 20,683 triangles, 405 mm2: the facets that make class F).
- **Given back by `brep`**: 178, 4,324. The cap of the chords: 121 faces, 2,163 mm2; a loop that touches itself or turns back: 47
  faces, 1,995 mm2.
- **Found and alive, not whole**: 172, 4,120 (in pieces of one kind 57, as another kind 40, partly 61, whole and not matched 14);
  dead in `resolve`: 20, 1,004.

Two changes went in, each with a synthetic test that fails without it (a tenth of the size, ten times it, turned, three meshes):

- **The neighbouring pieces of one cylinder or torus that fitting found apart are one face** (`fit::merge_fragments`, called by
  `solid::build_faces` on the result of fitting, after the faces are made exact). A long fillet is found strip by strip, each with
  numbers of its own, and `merge_cylinders` only joins pieces whose numbers agree to a few tolerances. Two neighbours of one kind and
  one concavity are tried as one surface, started from the bigger: the corners of the smaller must be within `MERGE_SCREEN` = 50
  boundary limits of its surface (over the 3,004 neighbouring pairs of the 46 parts, the smaller of two pieces of one true face is 5
  limits from the other at the median and 10 at three in four, two different faces 300 at the tenth part: the fit of both together
  judges), and the fit of both has every corner within the limit, is plausible, goes less than `MAX_TURN` round (as any fitted face),
  keeps the interior within the tolerance and every facet on the surface and on the side the pieces were. The work is capped at a
  third of what the search had. The file with the join is kept where it has fewer faces, declares no more uncertainty and takes no
  vertex farther from the result than the file without it (a hundredth is rounding, as in `made_exact`), and its chords are within
  their budget; chosen before the exact stage and against the fitting budget it made a dev model 13% bigger. Only the result of
  fitting is looked at: the pieces of the search without it, those that no one surface fits (a fillet of two radii) and those that
  go all round (a hole in two halves) stay apart.
- **A wall with a step at its top has two ends, not three** (`cylinder::counted_rings`): the arcs at two heights that the two walls
  of a step join into one loop that goes once round the axis count as one end, so that `wrong_ends` no longer refuses a peg with a
  notch or a stepped boss. A peg of which half the top is lower, meshed in 24, 48 and 96 facets, is 28, 52 and 100 flat faces before
  and a cylinder and four flat faces after, at every size and turn of the test.

Measured against the program before, at the medium mesh of the 46 parts: five files change (234,180 to 233,154 faces) and the
true faces recovered in them go from 280 to 291 (curved ones; part-16 has all of its 166). The second change: part-27 1,930 to
1,480 (it declares 1.25e-2 and then 1.35e-2, 1.5e-4 of its diagonal) and part-16 716 to 166 (the deviation 1.1e-4 to 3.9e-5); the
first: part-21 1,051 to 1,037, part-02 9,980 to 9,970 and part-35 1,624 to 1,622; the other 41 are the same file. What
Fusion's Press/Pull survives (`class_shares.py`) goes from 56.08% to 56.35%: 21 faces of part-35 and part-21 from X to S, six more
S in part-16, four more F in part-27. Of the 7 real models and 34 dev models three change, corpus-01 (2,872 to 2,837), corpus-25
(5,348 to 5,267) and corpus-54 (3,989 to 3,988), valid, with the same deviation. Of the 14 parts of the kit only part-35 changes, by
the first change: corner and face pairs more than a micron apart 1,140 to 1,160 (nodes of the chords of the joined cylinder),
tangent joints over 1e-5 degrees 91 to 89 and over 0.01 degrees 38 to 38, joints of edges over a thousandth of a degree 8 to 8,
the worst 0.040 to 0.045 degrees. At the coarse and fine meshes 11 more files change, all valid shapes (the volume of the part-31 at the coarse mesh is 1.0e-3 off, as it was), none declaring more than before.

What was tried:

- **The torus clause** (`march_pass`, as in the section on the three public CAD parts) is not in the program: lifting it gives 2.7% fewer faces and 56.1% to 56.6%, and
  judging the chords of the torus with the cap that `brep` uses 3.6% fewer and 56.8%, but a copy of part-36 turned comes out valid
  with a plane whose loop is reversed. The cause: a corner where the loop goes out along one edge and comes back along another
  within the uncertainty that the file declares (a needle a fraction of a micron wide) is read by OpenCASCADE as the wire crossing
  itself, whichever way the face is turned; giving the face up for such a corner (`loop_touches_itself` with a distance for the
  fold) made that copy an invalid solid instead, because the faces round it lose their edge.

## Faces that the search found whole and `brep` gave back

A trace of `brep::attempt` (every curved region that went back to triangles, the first rule that failed and the true face of
`scripts/truth_bench.py` it was; not kept) said what became of the 2,663 curved true faces of the 46 parts at the medium mesh with the
program of the evening of 25 November: 1,788 found whole and kept, **110 found whole and given back** (3,540 mm2, 20,675 triangles), 74 found in pieces and given back,
121 pieces kept, 570 found by no search. Of the 110, by the rule that gave them back: a chord past the cap 78 (77 of them in files that
were built again with the narrow cap for the whole file because a curved face of it was thin: 15,273 triangles, the fillets of a wrench),
a neighbour that was given back 10, the budget of fitting 8, the shape of the loops 8, the rest 6. Two changes went in, each with a test on
a shape that is none of the models (a tenth of the size, ten times it, turned about a skew axis, and at the meshes where the shape has
more than one):

- **A thin face goes back alone** (`brep::build_with`): the thin faces go back to triangles, the others keep the wide cap, and the file is
  built with the narrow cap too; the first is kept when it has fewer faces and declares no more than the second or 3.3e-5 of the size.
  Each part of the rule was found by a file that broke without it. The strips go back alone: the narrow cap cost the whole file
  its faces that need the wide cap (a wrench 9,858 to 9,823 faces and 22 curved faces more, part-14 4,215 to 2,139, part-26 10,021 to
  6,525). The file with fewer faces: `part-10` has 278 strips among its 284 curved faces and the narrow cap is its better file.
  The floor on what it declares: with fewer faces alone, part-20 went from 3,076 to 1,646 faces declaring 4.7e-3 against 1.7e-3 and
  its tangent joints over 0.01 degrees from 3 to 26, and the dev model corpus-48 from 4,043 to 4,327 faces (and bytes +9.9%), because
  what a file declares is the budget of fitting and a larger one lets through strips that go back in their turn. A torus with a corner
  within the uncertainty of its axis counts as thin (`brep::pinched`): its tube touches the axis there, a pinch that OpenCASCADE finds
  degenerate once the face is meshed; without it part-35 at the medium mesh is a shape that BRepCheck finds invalid after the meshing (1,591
  faces; the file built with the narrow cap, 1,622, is valid). Tests: `chords::a_thin_strip_beside_wide_faces_goes_back_to_triangles_and_does_not_cost_them` (the strip
  goes back and the wall and the torus of the second sector stay, at 24, 27 and 36 facets),
  `chords::a_thin_strip_back_to_triangles_does_not_raise_what_the_file_declares_over_a_share` (a torus whose chords are off by more than a
  share, at 18 and 21 facets: the file keeps the narrow cap) and `brep::a_torus_with_a_corner_near_its_axis_is_pinched`.
- **A face is not given back for the shape of its loops in a round in which a flat face goes back** (`attempt`): the loops of the faces
  beside a flat face that goes back to triangles change with it, and the countersinks of a bracket (two cones of 190 triangles) were
  given back for a circle that started at a corner of a flat face that was given back in the same round. Test:
  `brep::a_bore_stays_a_cylinder_where_the_flat_face_that_touches_itself_at_its_rim_goes_back`, at 192, 256 and 384 facets.

Measured, at the medium mesh of the 46 parts unless said otherwise, over the program before each change:

- **The first change**, over the program before it. Of the 7 real models the model E changes: 74,601 to
  73,908 faces, 2.7e-3 to 7.2e-3 declared (1.1e-4 of its diagonal), valid and `check_fidelity.py` passes; the tangent faces that are not
  exact 28 to 39. Of the 34 dev models three: corpus-14 (7,147 to 6,434), corpus-44 (1,890 to 1,680) and corpus-25 (5,267 to 5,089), valid, with the
  fidelity check passed, declaring at most 1.1e-4 of the diagonal. Of the 46 truth parts six at the medium mesh (233,154 to 227,265 faces
  in all, 62,618 to 56,729 in the six), none at the coarse and five at the fine, all valid after the meshing, none declaring more than 1.2e-4
  of its diagonal. The curved true faces recovered in the six: 360 to 407 (the wrench 22 more, part-26 21 more and 3 fewer, part-13 4,
  part-14 2, part-43 1), and in the five at the fine mesh 132 to 140 of 190; Press/Pull (`class_shares.py`) on the six 42% to 43% (S 109 to
  112, X 67 to 94, Fa 172 to 167). Of the 14 parts of the kit only part-26 changes, and it is the cost: tangent joints over 1e-5
  degrees 11 to 38 and over 0.01 degrees 3 to 22, corners more than a micron off 658 to 976, joints of edges over a thousandth of a degree
  9 to 0 (the worst joint 0.033 to 0.0006 degrees). They are the cylinder-torus rings that `contact` leaves a hair off (a cylinder and a torus
  coaxial to 3e-6 to 7e-6 mm, or an elbow of one radius with square axes): they need the cylinder against the torus to be made tangent
  exactly. part-35, where the thin faces alone made the worst joint 0.04 to 0.13 degrees, is the same file: with its torus pinched at the
  axis back as well the file has more faces than the one built with the narrow cap.
- **The second change**, over the first: of the 46 parts the part-43 bracket only, 6,871 to 6,493 faces at the medium mesh (two cones more,
  40% to 41% in Press/Pull) and 26,565 to 24,805 at the fine (four more); the real and the dev models are the same files.

Tried and not in the program:

- **The budget of fitting at two shares of the size** (`fit_budget` in `solid.rs`: the floor is one share, and a face that fitting finds is
  refused where a chord or a corner of it is off by more than the budget). Two shares are the cap of a chord (`chords::CHORD_CAP_OVER_BOUNDARY`),
  which a face of the search without fitting may be off by as well, and the file declares at most four times it, 2.6e-4 of its size; it takes back
  faces found whole and given back for a chord 0 to 15% past one share (a fillet of 576 mm2 of the part-33). It does not stand.
  *Alone* it is not additive with the first change: corpus-48 4,043 to 4,618 faces, part-26 6,525 back to 9,978, and the model E, part-13
  and three dev models lose what the first change gave them (the fitted file has thin strips, the guard sends it to the narrow cap, and the whole
  fitted file is refused); trying both floors and keeping the result with fewer faces cures that. *With both floors* the faces that come in at
  two shares are strips of cylinder: the part-23 got 30 more (62 cylinders for 32, 33 of them under 1 mm2 in 5.2 mm2, 0.06 to 0.24 mm
  wide, all under the limit of thin faces of its file, 0.41 mm, where the others are 0.56 and up), pieces of fillets of 0.4 and 1.9 found by
  fitting with the radius off by 2% (0.392 to 0.407) and the axis 0.4 to 1 degree from square to the flat face beside them (a dot product
  of 0.01 against the 5e-3 radians that `regular::align` turns an axis by, and its rule that no corner ends farther than the tolerance from the
  surface). None is tangent to what it touches: the tangent edges over 0.01 degrees go from 3 to 30 (cylinder-plane 3 to 16, cylinder-cylinder 0
  to 8, cylinder-torus 0 to 4, plane-torus 0 to 2) and the flat faces beside them from exact to bad. The guard of the thin faces fires there (35
  faces) and cannot help: with the budget at two shares the narrow cap (twice the boundary limit) is the wide cap and the budget, so the file
  built again with it has the same strips, and fewer faces than the one with them back to triangles. part-36 (1,263 to 720 faces), the
  part-33 (2,148 to 1,769) and the part-23 (4,757 to 3,182) owed their gains to faces under that width. Asking the second floor for a
  width, its narrowest curved face at least 64 times 2 deviations (twice what the guard asks, in proportion to the budget), takes them out:
  those parts are the files of the first change again, and what is left is small: three medium parts 5,938 to 5,861 faces (-1.3%, the same 47
  of 75 curved true faces recovered), part-28 at the coarse mesh 176 to 157 (one curved face more, declaring 4.1e-2 mm where it
  declared 1e-7, all its faces exact), two fine parts 747 to 558 (three curved faces more), the 14 parts of the kit as with the first change
  alone. Without the width the tangent joints over 0.01 degrees of the 14 go from 172 to 196. The factor is a heuristic (the width needed
  grows with the budget, and 128 is the one that takes out the last strip that the part-01 kept, 0.181 mm against a limit of 0.176, with four
  tangent joints over 0.01 degrees), no shape of the tests reaches the choice (it needs a strip that fitting finds), and it asks for more
  code (the two floors, a field of the build) than it gives.
- **A hole in a face that goes all round as a loop of several edges** (`attempt` takes only a closed curve of its own
  for a hole there; a window with straight sides in a bore, the bore of the spool holder, 822 mm2, has none). Its place round the axis can
  come from points along its edges, as the turns of a ring do, and the bore comes out one cylinder (2,845 to 2,601 faces), but the plane
  at the bottom of that part (33 mm2) is then a face that OpenCASCADE finds invalid before any meshing: `SelfIntersectingWire`, between the
  arc of the bore and the arc of a fillet (radius 0.25) that touches it from the outside, where the outline runs the fillet one way round and
  the bore the other (a cusp, the two arcs a hairline apart, 2.8e-6 mm, which `tangent_cylinders` leaves on purpose). Giving up the faces
  whose loops turn back at two arcs makes the part valid (2,691 faces) but is no rule: dev model corpus-08 has the same cusp (arcs of radius 20 and
  2) and is a valid file, and the rule takes it from 66 to 374 faces, and part-35 from 1,622 to 2,370.

What the two say, for the exactness of what fitting finds: a face found by fitting is known to the budget, not to the tolerance, and the
alignment (`regular::align`) and the tangency (`tangent_planes`, `contact`) work to the tolerance; the faces that fitting finds beyond one
share would need their axis turned onto the directions of the flat faces beside them where the corners stay within the budget, which
may make the strips tangent (not tried) and give back the gains of part-36, the part-33 and the part-23; and what
makes one cusp of two tangent arcs valid in OpenCASCADE (corpus-08) and the other not (the plane of the spool holder) is open, the exact
tangency of the two circles being the first thing to look at.

## Faces that no search finds, what was tried and the leads

The numbers below say what they were measured on; those that say nothing were measured with the remedy for thin faces and before the last change of
`brep.rs` (a curved face is not given back for the shape of its loops in a round in which a flat face goes back to triangles).

At the medium mesh of the 46 parts, on the program before the join of pieces and the remedy for thin faces, the trace of the search (an
instrumented build, not kept: the stage where each triangle of a true face ends, through the true face nearest to it) says of the 2,640 true faces
that are cylinders, cones, spheres or tori in the original STEP that 1,928 are found whole by some search (1,799 end as one face of the file), 193
in pieces, 18 are killed by `resolve` and **501 (16,700 mm2) are found by no search**. By the point of the program that loses them:

- **The work** (153 faces, 6,640 mm2). On `part-30`, `part-31`, `part-32` and `part-24` the search by fitting is
  out of its 30 million evaluations before half of its seeds and is dropped whole: what it found is thrown away. Nine tenths of the work are
  seeds on free-form walls that no surface fits (a seed that fails costs 28 thousand evaluations: four families at two sizes, each with its
  trimming rounds; one in twenty succeeds).
- **Seeds whose neighbourhood is not one surface** (201 faces, 6,470 mm2): a face of a few big triangles beside a neighbour meshed finely (the
  corners of the neighbour outnumber it in a patch of 24 triangles and the fit settles on a compromise), or a surface of a radius much larger than
  its patch, whose axis the normals do not tell. Marking only the seed as tried, and not its neighbourhood, is no cure (-18 true faces: the work
  goes to the neighbourhoods that failed), nor is a share of 0.4 (+3).
- **`settle`** (116 faces, 2,500 mm2): 14 bores and pegs that go all round their axis (2,100 mm2), refused as the march's (the first of the changes tried below).
- **Found, then peeled by `trim_ends`** (29 faces, 1,100 mm2): chords against loose triangles beyond the cap.

What they weigh for Fusion: of the 1,130 F facets (class F of `class_shares.py`) of the twelve parts that have most of them, 751 (66%) are facets of
faces that no search finds, by the point that loses the face behind each: the seeds 335 (30%: `part-38` 171 of 177, two cylinders
and two tori of a dome; `part-43` 58 of 81; `part-46` and `part-01` 37 of 93 and 92), the work 271 (24%: `part-30` 215 of 236,
`part-31` 53 of 58), `trim_ends` 82 (7%: `part-46` and `part-01` 39 of 93 and 92) and `settle` 63 (6%: `part-18` 60 of 107). Of the rest,
201 (18%) are facets of faces found whole and given back by `brep` (`part-33` 87 of 138, `part-29` 41 of 48), 75 (7%) of faces
found in pieces, 12 (1%) of faces killed by `resolve`, and 91 (8%) are facets that the trace cannot place.

Tried, and not in the program:

- **A surface that goes all the way round its axis, found by fitting unless it is the whole of its shell** (`fit::settle` without its refusal of a
  turn of more than 0.92 of a round: the march has had its turn before and what it took is not offered to a seed, so what is left of such a surface is
  one that the march could not find, a bore whose ends are cut by something that is no circle; a surface that is the whole shell, a ball or a pipe,
  stays the march's). It does what it was made for on a plate with a round bore through it, a tenth of the size, the size and ten times it, meshed in
  6, 12 and 24 facets a side and turned about a skew axis with the noise of an exporter, offered to fitting alone (one concave cylinder of the radius
  of the bore with every facet of it; without the change nothing is found), and it is neutral on the data. Before the join of pieces it found two of
  the 14 bores and pegs that were refused, the bores of 700 mm2 of `part-16` (1,802 to 1,804 true faces recovered over the 46 parts), and
  the join finds them now. After it: no true face gained or lost (1,860); two files change at the medium mesh (`part-23`, 4,757 to 4,831
  faces: three slivers of a cylinder of under a tenth of a square millimetre become flat facets; `part-13`), four at the coarse mesh
  (`part-30`, `part-24`, `part-04` and `part-22`, 154 to 210 faces) with the same true
  faces recovered, none at the fine mesh; the expected share of Press/Pull (the rates of the fifth round before X was split at a hundredth of a
  degree: S 91, X 54, F 19) goes from 56.37% to 56.35% (two faces of `part-23` from S to X); over the 14 parts of the kit the tangent joints
  over 0.01 degrees go from 172 to 169 (`part-23`) and the corners more than a micron off their surface from 5.56% to 5.64%. Of the seven real
  models and the 35 of the dev half of the corpus three change (`corpus-24`: 7,015 to 6,943 faces, but it declares 2.2e-3 mm where it declared 6.7e-5;
  `corpus-25`: 5,089 to 5,133; the model C has the same faces) and the golden check finds none worse. No gain on the data, and a looser file in one model.
- **Counting each corner for the area it is a corner of** in a second fit of a seed that failed, where a few corners hold most of the area (the
  heavier half of them four fifths of it: the others are corners of faces meshed four times as finely and outvote the face in a count of
  corners). Measured before the remedy for thin faces. It does what it was made for on a box with every edge rounded by 8 mm and nine or more big
  facets along each edge (no face found at any size; all twenty with it), and on the 46 parts it does not pay: 15 true faces more (1,813 to 1,828; 20
  gained, of 55 mm2 in all, and 5 lost, of 121 mm2: a peg of 84 mm2 in `part-14`, a cone of 20 and a torus of 15), the share of Fusion
  unchanged (56.35% to 56.33%; part-26 49% to 52%, part-23 75% to 74%, part-11 50% to 49%), the 14 parts of the kit less exact
  (tangent joints over 1e-5 degrees 332 to 334, over 0.01 degrees 153 to 154, joints of edges over a thousandth of a degree 101 to 112, corners more
  than a micron off their surface 4.8% to 5.2%: `part-33` 8.1% to 11.9% with 273 faces more, the worst joint of `part-36` 0.19 to
  0.31 degrees) and a third more CPU.
- **Ten times the work** (300 million evaluations, about forty seconds, in place of 30 million). The searches that are out of work end before ten times
  the limit. 15 true faces more over the 46 parts (1,860 to 1,875, none lost: five in `part-31`, a cylinder of 79 mm2 among them, and ten fillets of
  0.8 mm2 in `part-18`), 2,110 faces fewer, the expected share of Press/Pull 0.15 points higher (56.35% to 56.50%, measured with the first
  change above, which moves it by 0.02 points; Fa 1,192 to 1,176, X 508 to 512; `part-31` from 39% to 46%), the 14 parts of the kit unchanged.
  `part-30` and `part-32` come out as the same file as before, so their CPU is spent for nothing. Seconds of CPU of one conversion, before
  and after: `part-30` 3.5 to 13, `part-31` 3.0 to 6.0, `part-32` 3.2 to 10, `part-24` 3.4 to 11, `part-13` 3.7
  to 9.1, `part-18` 3.7 to 5.4, `part-38` 2.9 to 4.5; the 39 other parts end before the old limit and do not change (the
  46 together 51 to 88 seconds). The models with no analytic face to find fail seed after seed until the limit and pay all of it: of the seven real
  models and the 35 of the dev half of the corpus six change, the model A takes 8.9 seconds and then 43 (192,651 to 192,404 faces), the model B 5.5 and 38
  (the same file), the model E 6.6 and 43 (73,908 to 64,631 faces, the one gain that is worth it), `corpus-19` 3.3 and 10 (37,398 to 33,375), the 42
  together 85 and 238 seconds. Too much for what it gives.
- Also tried, and each changed nothing or lost more true faces than it gained: a start of the cylinder from the edges of the generator, a neighbourhood
  that grows while its normals turn by less than `MIN_TURN`, weights of one for the unit and not for the corner, a second try of a failed seed without
  the unit that poisoned it, a separate second pass over the seeds that failed, another order of the families.

Lead, with its conditions: **ten times the work with a stop after 300 seeds that fail in a row** (in the loop of `seed_round`: a count of the seeds
that give no face, back to zero at one that gives a face, and the loop ends at 300; measured with the limit at 300 million evaluations, in a build
that is not kept). Over the 46 parts at the medium mesh it has the same 15 true faces more as ten times the work alone (1,860 to 1,875) and the same
56.50% (S 1,696, X 512, Fa 1,176, Ff 104, Fm 246). Of the seven real models and the 35 of the dev half of the corpus the model E (73,908 to 64,631 faces)
and `corpus-19` (37,398 to 33,375) gain as with ten times the work, and the model A and the model B come out as the files they are now, in 4.5 and 2.8
seconds of CPU where ten times the work alone takes 30; the 42 models take a fifth more time to convert, against nearly three times as much. With the
stop at 100 only the model E gains, at 30 nothing: the seeds go by how much the surface turns, and the fillets come after the noise of a free-form
wall. What it needs before it goes in: a synthetic test of the stop (a free-form wall with more than 300 seeds that fail and a fillet after them,
three sizes, turned), the golden check of the whole dev half (here the identity of the files and the check of three models), the same measures at the
coarse and fine meshes, and a look at its risk, a part with more than 300 failures before its fillets, which the limit of 30 million (about a
thousand seeds) still reaches. What it does not do: `part-30` (13 seconds of CPU) and `part-32` stay without gain, because the file with the fit
is discarded by the gate (for part-30 it was the number of faces, 37,782 against 35,557, before the remedy for thin faces; not looked at again since).
That needs another remedy.

## Limits and what is not solved

- **Many fillets and curved faces of the model F and the model D are still many triangle faces**, and a 1 mm chamfer on
  a circular edge of the model F fails in Fusion ("cannot create the fillet/chamfer at the requested size"). This is the priority
  work. The model E keeps about 65,700 leftover triangles (canal fillets and networks), the model A and the model B are free-form.
- **Faces that end in chords are approximations within the declared uncertainty, not exact edges.** About one chord in five on the
  model E is beyond the limit. The mitre of two equal fillets (the tab rims of the model F) is an open chain that
  `crossing_segment` cannot build exactly; an exact curve would be better. A large declared uncertainty (5.6e-3 mm for the model E,
  8.6e-3 for the model F) may collapse thin features on import: not tried in Fusion.
- **The model E's vertical bores of radius 1.7 mm and more stay triangles** under the chord cap: the ring steps of 6 degrees make
  a chord sag by R 1.0 1.4e-3 (passes), R 1.5 2.1e-3, R 1.7 2.3e-3, R 2.4 3.3e-3, R 3.7 5.1e-3, R 5 6.8e-3. Taking R5 would declare at
  least 2.7e-2 mm, five times today's, and a large uncertainty already made the model E invalid once. The way out is an exact edge
  for the neighbours of such a bore (the fillets as faces: [the note on B-spline patches](nurbs-design.md)). Peeling a wall by
  whole units does not help, and a march from the top arc dies where the foot is a chain of slanted edges against a mix of flat faces
  and loose triangles.
- **The 45-degree chamfer cones of the model F (14 patches, 359 triangles) are not found**: the march starts, takes 116 units,
  and stops because one loose triangle of the ring has its corners on the profile line but a normal 67 degrees off, and `boundary()`
  then finds no ring (a 153-degree arc that goes on into slanted cuts is taken away). It needs the cone equivalent of
  `analyse_arc_cuts`, and the lower end of the ring lies against arch-wall quads that are no cylinder yet: the two have to be found
  together.
- **Tangent faces that are still not exact** (109 of 263 cone-plane, 68 of 120 cylinder-torus, 38 of 66 cylinder-sphere, 19 of 21 cylinder-cylinder, 63 of 485
  cylinder-plane on the 14 parts). A cone that two chamfers touch and a cylinder ends: the data of the cone, the chamfers and the cylinder disagree at its two corners by
  some 3e-5 mm in opposite senses (the cylinder is a hair off the plane of symmetry of the chamfers), and no cone goes through both, so `fit_corners` goes between them
  and each line of contact misses its corner by half. The cylinder would have to
  slide along its flat face too (a seventh unknown, shared by every cone that ends on it). Putting the corner on the line of one pair only made cone-plane 143 to 22 and
  cylinder-plane 63 to 154 and the joints worse, and making the cone coaxial with the cylinder with its apex on the axis leaves the apex and the chamfers 3e-5 mm apart and
  the corners 1e-4 off. Two cylinders are left a hairline apart on purpose (`tangent_cylinders`); a torus and a cylinder with square axes end in chords where the edge is not a
  ring (40 chords of a tenth of a millimetre at 0.03 degrees in one part); the 768 pairs of one part are torus against torus. Rounding the half angle and the size of a cone
  to twelve decimals flips a marginal region in a few meshes (one adds 34 faces, one rescaled by ten 143), and then the whole exact result is refused and the faces stay as
  they were. The corners of faceted free-form surfaces, four flat faces of a few triangles each, are on no exact surface (the original has a B-spline there), and the same
  faces that are a degree apart are not tangent faces: `check_exactness.py` leaves plane against plane out.
- **A strip of big facets beside a tangent neighbour of another curvature** (the dome of `part-38`: two cylinders of radius 66
  and 68 and two tori of minor radius 66 and 68, 171 of its 177 F facets). Counting the corners by area (see above) gets the share and not the surface: the quads of the
  strip lie in two rows that are not above one another, so no side is along the axis (a start from the sides that are parallel found nothing
  there), the normals of 24 to 384 triangles give an axis that is 35 to 90 degrees off for the torus (6 only at 1,500), and the fit that starts
  near the cylinder settles in a valley of its radius and its centre. In a slab whose top edge is rounded (a torus at its corners, 24 rows) and
  whose vertical corners are cut in six steps or fewer, a corner cylinder of big quads beside the finer torus fails, and `trim_ends` takes every
  torus and cylinder beside it (a face given up is loose for its neighbours): nothing is found at all.
- **Fragments of one fillet may still come out as several cylinders**: `fit::merge_fragments` joins the neighbours that one surface
  fits, in the result of fitting only (see above); the rest are left to the B-spline patches.
- **The independent reader cannot judge the model F and the model D**, with or without fitting (a cylinder with arcs on three
  circles; a torus with a seam; a circle not exactly in the plane of its face): OpenCASCADE is the judge for them.
- Files whose numbers were quantised (a lattice) get a coarser boundary limit.
