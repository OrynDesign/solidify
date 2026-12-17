# Rounds: what the leftover of the real meshes is, the chords, and the search by fitting

> Local names in this page: model A is a clamp-like part with a stepped arched bore and filleted tab rims; model B is a large part with a network of thin fillets; model C is a part with rounded corners and bores that blend into fillets; model D is a small bracket with counterbored and countersunk holes and a notch with a fillet; model E is a hull-shaped organic model whose coordinates are rounded to a micrometre; model F is a sculpted articulated figure in a slicer 3MF (4 solids and 1 void); model G is a hollow part (3 solids and 1 void) with a thin slit; `CAD part N` is a part of the maintainer's set of 46 CAD parts; `corpus part N` is one of the 65 meshes of the maintainer's corpus. The models are not part of the repository: see [models.md](../models.md).

What the patches that no recogniser takes (the "leftover": single triangles and faces of two triangles) really are on
the real models, how fillets, chamfers, cones, tori and spheres are recognised, and what stays
triangles. Every STEP file was judged by OpenCASCADE (`scripts/verify_step.py`) and by the independent reader of the
tests (`step/testkit.rs`).

## What the leftover is

Fitting each patch with a plane, a cylinder, a sphere, a cone and a torus (least squares on the distances of its
vertices, plausibility filters: a radius of at least 0.05 mm, a turn of a few degrees at least) showed that
**the leftover is analytic, not free-form**: on model A 78% of it is tori (11% explained by nothing), on model B 68% tori and 12% cones, on model C 43% cylinders and 38% tori, on model D 61% cylinders and 21% spheres.
Free-form describes only the hull of model E and model F.

- **A face of two triangles is not always bad**: it is a real flat wall for half of the pairs of model C, but on
  model A and model B it is the quad of a tessellated fillet.
- **Fillet networks are not one surface per fillet.** A ball of constant radius rolling along a free curve is a chain of tori
  of equal minor radius whose axes wander (up to 90 degrees over a chain): a canal surface, which no analytic surface
  describes. It is the case for B-spline patches ([the note](nurbs-design.md)); there is no `Curved::Revolution`.
- **The corners on the edges are noisier than those inside the faces** (the exporter puts the nodes of an edge on the chords
  of its own mesh: 3e-4 to 1e-3 rms on the thin fillets of model B, against 3e-5 inside). Hence the boundary limit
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
   for the faces that `brep` builds the cap follows `precision::chord_base`, [below](#the-cap-of-a-chord-follows-the-size-of-the-part-not-where-it-lies)). The tab rims of model A (r 0.3 fillets of R 2) sag
   by 1.1 to 1.6e-3: a limit of 6.7e-4 would have kept all of them as triangles. A chord beyond the limit sends its face back
   to triangles; raising the cap raises the declared uncertainty of every file.
3. **The deviation is declared**: the largest chord deviation is part of `Brep::deviation`, so the file declares four times it
   as its uncertainty (model B 5.6e-3, model A 8.6e-3, model E 4.2e-3); `Brep::exact_deviation` is the same without chords.
4. **Seven decimals at least in a file with chords** (`CHORD_POSITION_UNCERTAINTY`): the writer rounds a computed position
   to a thousandth of the uncertainty, and with six decimals three thin triangles of model B (3 to 14 mm long, 0.03 to
   0.5 wide) are not valid faces for OpenCASCADE. Only OpenCASCADE sees such a face; the independent reader judges by the
   declared uncertainty, which covers it. The same holds for files made with the search by fitting.
5. A profile circle whose centre is within twice the limit of the axis is a sphere and no torus (`on_the_axis`): model B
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
   chord cannot judge, and still needs a face across: without that rule CAD part 1 went from 409 faces and valid to 102 and
   invalid in OpenCASCADE (a cone whose ring ran against a tilted plane, 58 B-spline edges). More faces alive means more
   regions to give up, one round of `brep::build` after another (a loop that touches itself takes the next one with it), and
   `MAX_ROUNDS` is 16 and no longer 6: with 6 the fitted search of CAD part 2 at the fine mesh ran out of rounds
   and the file came from the search without fitting (7,664 faces against 5,672; 6,496 with 16); the 16 change nothing
   without this (no part of the 46 changes on its own). Measured on the 46 parts of `scripts/truth_bench.py` (45 at the fine
   mesh) against the build before: medium 12 parts change, 72,318 faces to 69,389 (-4.1%, a bracket 1,035 to 315, another
   393 to 103), none has more; fine 21 change, 448,591 to 435,511 (-2.9%), one has more (CAD part 2, 5,672 to
   6,496: planar facets beside the new faces whose outline touches itself go back to triangles); coarse 5 change, -3.4%.
   Every changed file is valid in OpenCASCADE but CAD part 3 at the fine mesh (its box, volume and area, as before),
   and so are CAD part 2 at the fine mesh and CAD part 4 moved ten diagonals from the origin, which an
   earlier version of this made invalid (a horn torus; a cone strip 0.02 mm wide) and the fixes of `brep.rs` for outlines
   that touch themselves cured; the declared deviation is the same (largest change 6.8e-5 to 9.7e-5 mm). The tangent chains come nearer the original's: of 480 edges of the original CAD files of eight of the changed
   parts, 169 have the same chain (the contour of a chamfer) in the build before and 214 in this one, and of the 287 on chains
   of four edges or more, 47 and 90.

**The rule to keep: anything that raises the declared uncertainty, or changes how positions are rounded, must re-run model B in OpenCASCADE** (and model A, model E, model D, model C and model G, with `--solids 3 --voids 1`). It is the
only check that sees a thin face made invalid by rounding: the first version of the chords passed every test of the repository
and made model B and model E invalid. Also: Cargo shares one target folder between trees and judges a path dependency
fresh from the times of the files alone, so a binary built in another tree can be the one that is run for the tree under test
(it happened); touch the sources before every release build whose numbers you will quote.

### The cap of a chord follows the size of the part, not where it lies

The boundary limit is capped at 14 tolerances, and the tolerance follows the largest coordinate of the part ([tolerance-design.md](tolerance-design.md)):
a part within 20 mm of its origin has a limit 10 to 15 times tighter than the share of its size (3.3e-5), while the sag of a chord is the
deflection of the mesh, which follows the size. On the 46 parts of `scripts/truth_bench.py` (their frames are those of their CAD) the cap
bound in 40, and at the medium mesh `brep` gave back at the gate of the chords 741 curved faces that the searches had found (about 40,000
triangles, and 437 more beside them). CAD part 5 lost six of its seven: three cones, two cylinders of radius 4 and a bore, with
chords off by 1.8 to 2.7e-3 mm against a limit of 2.4e-4.

`brep::attempt` now caps the chords of the faces it builds by twice `Regions::chord_base`, the larger of the boundary limit and 3.3e-5 of the
diameter (`precision::chord_base`): the same at every position, and the file declares at most 2.64e-4 of the size as before. Two guards, each
found by a corpus model that broke without it:

- `fit::peel` and the march of `bands.rs` keep the narrow cap, because it is also what tells a wrong surface that fits a patch (its chords
  leave it at once): with the wide cap in `peel`, corpus part 1 went from 3,989 faces to 4,532 and from 210 cylinders to 93 (a torus of R 1.9
  took the units of the torus of R 8.9); with the narrow one it is 3,273 and 211.
- A file whose wide cap leaves a curved face narrower than `chords::THIN_DEVIATIONS` = 64 deviations (sixteen of the uncertainties it
  declares, four deviations each) is built twice: with those faces back to triangles (the others keep the wide cap) and with the narrow cap,
  all of it, which is what was done to the whole file before. A thin strip is what a smooth surface makes of its rows of
  facets, which a cone or a cylinder fits to the sag of a chord: the rows of a dome of corpus part 2 are seven cones 0.17 mm wide and an invalid
  solid; in corpus part 3 a strip 0.28 mm wide, the same face as before, sticks out of the box of the mesh by more than a facet may once the file
  declares 0.048 mm (it was 0.011). The first build is kept when it has fewer faces than the second and declares no more than the second
  does or 3.3e-5 of the size of the part (`Regions::chord_base`): see [below](#faces-that-the-search-found-whole-and-brep-gave-back).

Tests: `chords::a_part_on_the_origin_has_the_chords_of_its_size_as_on_the_plate`,
`chords::a_curved_face_too_thin_for_the_uncertainty_keeps_the_file_to_the_narrow_cap`. The 46 parts of the truth bench, default mode, true
faces found against sw-dev before the change (parts that change, none recovers fewer): coarse 12, 66.8% to 68.7% (tori 16.4 to 35.7), faces in the files
83,279 to 81,421; medium 18, 74.1% to 75.6% (cylinders 60.5 to 62.8, cones 76.2 to 82.8, tori 52.8 to 56.6), 253,126 to 234,884 faces, edges
that are one edge 90.2 to 91.7%; fine 9, 74.2% to 75.7% (cylinders 59.1 to 62.1, tori 46.9 to 53.1), 771,421 to 730,820 faces (45 parts). The other parts are the same file. The largest declared uncertainty of a changed file is 2.6e-4 of the diagonal at the coarse mesh
(it was 1.9e-4), 2.3e-4 at the medium and 1.3e-4 at the fine, the last two as before (sw-dev declares 9.6e-2 for one fine file, CAD part 3, here too). The changed files are valid in
OpenCASCADE and pass `check_fidelity.py` but for what sw-dev fails too (the surface, the area and, for the second, the volume of CAD part 6 and
CAD part 39; four volumes of coarse parts at 1.0 to 1.5e-3) and two cases that are new: the volume of CAD part 6 at the medium mesh, by a hair (1.006e-3 against a limit of 1e-3), and,
at the fine mesh, one strip of a bore wall of a part (0.16 mm wide, 11 mm long, 185 deviations across) whose samples the check puts 1.1e-3
below the plane of the base: it evaluates them on the surface midway between the nodes of its own tessellation, which for a face this thin
are outside its edges (tessellated finer, none of the nodes is outside the box), and the box has no allowance for the sag of the tessellation,
as the surface has. The guard of thin faces cannot tell it from the files that pass: more than a dozen changed files that pass have a curved face that
reaches the box and is 70 to 190 deviations across. CAD part 5 scaled by 0.1 and 10 and turned is 4,144, 4,109,
4,145 and 4,009 faces with the uncertainty in proportion (before 4,530, and an uncertainty that went from 8.9e-6 to 6.1e-5 as it turned).

**What is left at the medium mesh** is told in the sections on where the curved faces of the 46 parts are lost and on the faces that no search
finds. CAD part 7 of the truth bench has no analytic face left: it keeps as triangles one free-form face of 44 mm2 (2,876 triangles at the
medium mesh) and six extruded walls of free-form profile, which only `--nurbs` writes.

### A smooth run of chords between the same two faces is one spline edge

Fusion does much worse on an edge written as chords than on a true one (chamfer of 0.2 mm on a sharp edge with a curved face beside it: 47% against
94%, rounds 4 to 6), so where a curved face ends against another face along a chain of chords, the chain is one cubic B-spline edge
(`Brep::smooth_chords` in `brep.rs`, run in `Solid::brep_all` once the faces are chosen: the faces cannot change, and the uncertainty that it lowers
is not what chooses them). A run is the straight edges (or the short conics where a plane cuts a cone) between the same two faces, joined at vertices
that belong to no other edge, whose joints turn by 15 degrees or less (`SMOOTH_COSINE`: at the medium mesh the 46 parts of the truth bench have 1,800
such joints that turn by 0.01 to 10 degrees, two by 10 to 15 and 102 by 15 or more, which are corners of the part and end a run). Both faces are
regions of their own and have no seam (a flat face of two triangles or fewer is taken for a facet of a curved face and is never an end of a run,
which is a limit: a true plane that small keeps its chords; so does a face that goes all round, with its seam). The spline goes through the vertices of the run, with
points halfway taken onto both surfaces where the corners alone leave it farther than the chords were, and is kept when it lies no farther from the
two surfaces than the declared uncertainty allows, passes every corner in order, is no longer than 1.05 times the chords (`SMOOTH_LENGTH`: a cubic
through corners that turn by 15 degrees is under half a per cent longer; two chords a hundredth of a millimetre long between two surfaces that
nearly touch had come out as a curve of a sixth of a millimetre), and leaves the outline of both faces clear of itself (the same test as for the loops of
chords, on points along every edge, two for each control point of a curve). **That test cannot judge an outline of more than 1,024 points
(`MAX_TOUCH_NODES`): a run keeps its chords when either of its two faces has such an outline**. Two spline pieces of a run (the conics where a plane cuts a cone) are judged by their tangents at the joint, the straight ones by their chords. An end leaves along the edge that goes on from it if that is within 2 degrees (`TANGENT_COSINE`), and two new
curves that meet at a corner leave it along the mean; that is what keeps the joints of tangent edges as exact as they were (`check_exactness.py`). Anything
else stays as it was.

Measured on the 46 parts at three meshes (137 files): the faces and their kinds are the same in all of them, the declared uncertainty is not higher in any
(lower in 3), 52 files change (6 coarse, 19 medium, 27 fine) and all are valid in OpenCASCADE, edges -0.5% and bytes -0.4% at the medium mesh, CPU
+0.2% (median; the seven real models at most +1.5%). The chains between the same two faces (with turns up to 15 degrees) at the medium mesh go from 210 (2,014
chords, 15 parts) to 21 (49 chords); `fusion_metrics.py` counts 251 fusible chains and 2,100 edges before, 62 and 135 after. Of the seven real models only model A has chains (122 with 353 chords, and one in model G): 46 of the 123 become one edge (3,087 edges to 2,976). The exactness of the 14 parts that
`check_exactness.py` looks at is not worse (faces with normals over 1e-5 degrees apart along an edge 356 to 270; the largest joint of one part 5.3e-4 to 5.6e-4
degrees, under the 1e-3 that counts). Without the test of the outline and the one of the length three fine-mesh files were invalid in OpenCASCADE, each by a thin curved face (0.012 mm
across at an uncertainty of 0.005 mm) whose wire crossed itself once an edge was a curve; with them all are valid, and a minimum length of a run was not needed.

What stays chords, and why: of 353 runs looked at, 85 are not kept and 83 of them lie between two surfaces that graze one another (under 10 degrees:
the pieces of one fillet that fitting found, where the curve is not determined by the surfaces and the points taken onto both slide along it);
the isolated straight edges (4,205 at the medium mesh, with the exact lines among them) are no chain; and 95% of the chord pieces of the 46 parts lie between two flat
faces that nothing recognised, which no spline can mend. **The gain in OpenCASCADE is marginal**: a chamfer on the whole chain before (every chord
selected) and on its spline after, on 139 chains of 19 parts, goes through 2 to 3 times at 1 mm and 11 to 13 at 0.2 mm, none lost; what stops the others is
the ends of the edge and the faces beside it, which this does not touch. What it does for Fusion was not measured: the shares behind this (47% against 94%)
are observations, not a proof, and `fusion_metrics.py` does not see it (its expected shares are by class: 56.86% to 56.84%).

### What stops the chains, the fringe that `settle` refused, and the curves where two surfaces cross (`chains2`, 6 December)

Of the 1,392 places where a chain of ours is shorter than the CAD's (`chain_map.py`, 46 parts, medium mesh) 94% have a facet beside the edge that does not continue (a face of ours that is flat where the CAD's is curved, or the reverse): a face was not found, and no edge mends that. Of the extra edges of the 491 faces with 20 edges or more alone under one CAD face (11,289 in excess) 82.8% run along a heap of triangles, 11.8% along a strip of the CAD cut in several faces of ours, 3.4% are one edge cut in pieces and 2.0% have no CAD edge near. Bridging the facets that touch two pieces of one curved kind does not pay: 1,009 fits, one union, never more than 7 facets.
`settle` judges a group by its corners inside (three tolerances, `INTERIOR`), and three is right: what refuses a group is the fringe of its border (a corner of the next surface, a stray vertex), which pulls the fit of all the corners (a cone of 1.28 mm2 has its 14 inside corners within 0.05 tolerances of the CAD's cone, and the fit of the whole group is 4 to 6 off). `tighten` fits the inside corners alone, takes off the border units that are farther than that (a tenth of the group at most) and judges again: at the medium mesh 193,758 to 191,026 faces (CAD part 8 5,638 to 3,807, CAD part 9 3,719 to 2,901), torus pieces -2,752. A torus that the polish takes to a ring no wider than its tube (R <= r) is refused: its face has a wire that crosses itself in OpenCASCADE (the dev model corpus part 3). Three parts rise, a cascade (CAD part 8 +8 at the coarse mesh; CAD part 10 +81 at the fine, where a cone of 81.9 degrees and 40.6 mm2 that the CAD has as a plane becomes the plane and 37 faces of three edges; CAD part 7 +97), against -749 and -2,539 in all. Still refused: cone groups of 10 to 20 inside corners (`tighten` needs 32: the small cones of CAD part 2) and groups that fail only the boundary test (CAD part 11: a face of 13.5 mm2 at 1.2 limits, its inside at 2.5 to 4 tolerances).
Where a circle fails (a plane a tenth of a degree off square to a pin) or a plane cuts a cone, the edge is the curve where the two surfaces cross, one B-spline through the corners and no longer a chord for every column of facets, and a B-spline edge that no run takes leaves its ends along the straight edge that goes on from it (`smooth_chords`): tangent joints bent over 0.1 degrees 767 to 742, and on the 14 parts of `check_exactness.py` joints over 1e-3 degrees 147 to 106 and the worst joint 0.464 to 0.366 degrees. The rings that go all round and the faces with a seam (the arcs of the fins) are not touched by `smooth_chords`, which is why they stay chords. Cost: two files lose a thousandth of what `check_fidelity.py` allows (CAD part 12 at the coarse mesh, volume 9.7e-4 to 1.1e-3 against 1e-3; CAD part 13 at the fine, surface ratio 1.01).

### An arc of facets that ends against loose triangles is a cylinder (`chains2`, 7 December)

A strip of facets about the axis of a circle was refused where it ends against triangles that leave the circle (the loose facets of a fillet of another radius), and the free-form wall search took it: one B-spline face that `brep` gave back as a flat face for every facet. `Edges::LooseArc` lets the strip end there where the third vertex of the loose triangle is more than four tolerances from the circle (the triangles that go on along the circle are still refused), `arcs_in` runs the strip search over the facets of one wall alone and `cylinders_or_wall` (`extrusion.rs`) puts the cylinders it finds in the place of the wall. Measured against the `sw-dev` of the night of 6 December, before the other deliveries of that night, on the same core commit: at the medium mesh three of the 46 parts change and none rises (faces -256: CAD part 14 787 to 553, CAD part 15 263 to 254, CAD part 16 97 to 84); `place_edges` on the 29 kit parts, hi (excess >= 6) 159 to 143 (CAD part 15 19 to 5), places with excess 239 to 225, estimated chamfer failures 78 to 73; chains as long as the CAD's 5,005 to 5,029; coarse mesh -66 faces, fine -1,005; the CPU of the seven is the same (ratios up to 1.001). The cost is exactness: on the 14 parts of `check_exactness.py` corners off the surface 1,339 to 1,354 (CAD part 14 +16; the share 9.59% to 9.84%), joints over 1e-3 degrees 114 to 116, tangent joints over 1e-5 degrees 861 to 867.
Tried and dropped: ending the arc in the first pass as well (CAD part 3 -205, but CAD part 17 +28 and CAD part 8 +6: the result depends on the order in which the faces come); moving the late outline walls to the second pass (no change); the wide judge of the chords in place of the narrow cap in `trim_ends` for every face it takes apart (-4,360 faces, but CAD part 18 +179, CAD part 19 +125, CAD part 20 +94, CAD part 17 +76, CAD part 8 +23); and the same faces given back in a build of their own that is kept only where the file made exact has fewer faces and declares no more than fitting is let (`fit::rescue`, `solid::best`; not in the tree): 12 of the 46 parts lose 4,974 faces more and none rises (CAD part 21 19,907 to 17,377, CAD part 22 9,996 to 9,248, CAD part 3 3,705 to 3,396; `place_edges` hi 143 to 138; CAD part 19, CAD part 17 and CAD part 18 stay what they were), and with the build tried only where the rescued regions come to 95% of those without them the instructions of the seven are the base's (CAD part 2 1.013, CAD part 19 in `--nurbs` 1.001; 1.116 and 1.251 without that); but the dev model corpus part 4 comes out 2.3e-3 off the volume of its mesh in OpenCASCADE (1e-3 allowed; the file declares 8.1e-3 against 5.6e-3 without it) and has 26% more faces in `--nurbs`, and on the 14 parts of `check_exactness.py` the tangent joints over 1e-5 degrees go from 867 to 947 and the corners off the surface from 9.84% to 10.57%.

### One curve behind a chain of facets? (`scripts/chain_fit.py`, measured offline on 30 November)

A line, circle, ellipse and cubic B-spline fitted to the corners of 395 chains (30 parts of the kit of round 8, its 88 `c-chain` targets among them: several sharp edges of ours on one edge of the CAD): every chain lies within the declared uncertainty U of one curve, an analytic one for 69% (58% within the boundary limit, which U exceeds 7.5 times at the median), and the circle of a CAD circle comes back to 3e-4 U; but the 187 B-spline edges of the CAD are no conics (none to 1e-6 of the diagonal) and a cubic of 8 control points within U (1.3e-2 mm, against corners 1.9e-6 mm off the true edge) proves little. The chamfer failures of round 8 are not the chains that no curve explains (all 49 are explained): they grow with the sides of the chain that are still loose facets (0 sides 6 failures in 14 pairs, 1 side 31 in 58, 2 sides 12 in 14), and 42 of them have only cylinders and cones of the CAD beside them (strips that are 93 to 95% single triangles); that every one of the 49 would close with one edge and the right faces (47 estimated) is a ceiling, not a forecast.
Offline rule, nothing taken from the original: a chain of 5 corners or more on a circle or an ellipse with loose triangles beside it seeds a strip that grows while the corners of the next triangle are within the boundary limit of a cone or cylinder about the axis of the circle, or of the extrusion of the ellipse. Over the 46 parts at the medium mesh it takes 9,801 of 185,429 loose triangles (5.3%; 29% of the 33,700 that lie on a true cylinder or cone) in 166 strips, 9,635 faces fewer (4.2%), in 24 parts with more than 50 (55% in three: CAD part 23, CAD part 24, CAD part 6), 91% of them on true faces of which none of our faces lies, 93% on true cylinders and cones; within U it doubles and a third are not. A free-form sweep or loft (142 families, 111 in one part) is not worth a fit. The ends and the neighbours of a strip (`resolve`) and the golden rule decide what the program would take: this is not the program.

### Why the chains fail in Fusion: the loose facets beside them (round 9 read again, 1 December)

On the 190 `c-chain` places where the CAD works our chamfer of 0.2 mm works on 51 (27%); the 190 are about 120 distinct geometries and the outcome is the geometry's (3 of them mixed). 119 of the 139 failures are `ASM_BL_CAP_COMPLEX` (the cap at the end of the chain, in Fusion's words; the CAD fails so 18 times in 429), 17 `ASM_BL_UNFIN_SHEET`. Fusion's own chain of the edge (`chain` in the record) is 1 at 150 of the 152 places where ours is a chain of chords, at a bend of 0.43 or 0.08 degrees as at 5, and the chamfer on the chain and on the edge alone agree at 182 of 186; our arcs are chained at 36 of 39 places, our B-spline pieces at 11 of 29. Fusion joins two faces whose normals along the edge differ by under 1.000 degrees (0.9965 to 1.0011; 828 of 828 faces of CAD part 24). The bend of the joints does not separate: of the 12 places with every joint under 1 degree 3 work, of the other 178 48. What does: 186 of the 190 places have a loose facet of ours beside the chain and 47 of them work, the 4 without one all work, and 57 of the 139 failures have a face along the chain narrower than 0.47 mm (area over length; 2 of 59 work). A refit of the joints is not the lever; the recognition of the facets as a cone, cylinder or torus is (`smooth_chords` and the circle follow once both faces are recognised). Not to be had: the 63 places where the CAD edge is free-form (6 work).

### The fans beside a recognised face were found by fitting and given back (edgecurve, 1 December)

Of the 94 places of round 9 where the CAD has one B-spline edge or one arc and ours several pieces (classes 2 and 3 of `chaindiag`) none has a run of two edges between the same two faces, so `smooth_chords` cannot act and a pass that writes one curve has nothing to join: one side is a fan of 3 to 90 flat facets of two triangles (63 places), or, in class 3, one arc and the chord of a facet whose corners are 3e-3 mm (350 tolerances) off the cylinder beside it (31 places, never two arcs to unite). Traced in a copy of the program (not kept), at 36 of the 63 places fitting had found the fan and `brep` gave it back, 26 of them by `chord_units` taking back the units beside chords that sag by 1.7 to 2 boundary limits: refused by a fit budget of one share, accepted by the chord cap of the search without fitting (two); 12 are not found (the closest fitted surface leaves their corners 1.0 to 1.5 limits off for half of them; a limit of 1.25 to 2 times makes CAD part 10 9% to 52% worse and CAD part 22 56% to 69%). `FIT_BUDGET_SHARES` is now that cap, with the base of the chords of the faces of fitting (the wide build was given up whole at three dev models without it) and a conic held to the budget (CAD part 10 at the fine mesh was +47%); `--nurbs` takes it where it leaves clearly fewer faces than one share (nurbs-design).

At the medium mesh 11 of the 46 truth parts change, all by fewer faces (-0.9 to -47%: CAD part 10 2,036 to 1,322), 46 valid, true faces recovered 4,919 to 4,946, declared at most 2.4e-4 of the diagonal; of 33 dev models five (-14 to +7%, one at +9.9% bytes), model B +0.25%; joints over a thousandth of a degree 73 to 82 on the 7 of the 14 parts that change. The cost, at the other meshes: CAD part 24 fine +12.9% and CAD part 13 fine +1.6% (a larger declared deviation sends more thin faces back), CAD part 8 coarse +1.1%. In Fusion (round 10, the same 192 places) the chamfer of 0.2 mm went from failed to worked at 10 places and none the other way; 13 more went from a cap too complex to `ASM_INCONS_FACE` or `ASM_BODY_VERTEX_CRUMBLE` at a single curve whose distance from its two surfaces (7e-6 to 9e-5 mm), ends, tolerances and joints (0.00 to 0.02 degrees) are those of the places that worked: not explained. Not solved: 41 places of class 2 (11 loops that touch themselves, 9 fits that no group survives).

### An offline proxy for Fusion on the chains (`scripts/chain_proxy.py`, 1 December)

A tree of three questions (`obs`, `fit`, `apply`; the models are in `scripts/fixtures/chain_proxy/`) on what our STEP and the CAD's show at a `c-chain` place: our curve (chords, arcs, one piece), loose sides, the narrowest face over the size of the operation, the bends, the CAD's own tangent chain and whether it is a ring. Grown on the 365 places of rounds 9 and 10 where the CAD works (242 distinct geometries) and left out one part at a time (19 parts), it beats the rate of the others for the chamfer on the edge alone (Brier 0.168 against 0.228, AUC 0.70, error 3.3 places per part against 4.9; at six depths and leaves 27 to 35% lower), for the chamfer on the chain only at depth three (0.178 against 0.205; at depth one and two 8 to 14% worse) and not for the 1 mm fillet (0.280 against 0.264). What it reads, edge alone: a chain of chords with a face under 9 chamfers wide 4 of 154 places work, our arcs among chords 25 of 25, no arc in ours, wide faces and a ring of the CAD 17 of 19; with the chain chamfer two loose sides never work (0 of 41 geometries) and our arcs against a CAD chain of 9 edges or more 5 of 33.
It misses whole parts (CAD part 25 20 expected and 0 worked, CAD part 13 13 and 16) and the gain of `edgecurve`: at the same 167 places the chain chamfer went from 35 to 45 worked, the tree expects +2.9 (+14 against +2.7 for the edge alone, +8 against -0.2 for the fillet), because the places that changed all failed before and a class does not know it. At the medium mesh of the 46 truth parts (40 of 10,000 faces or fewer, 424 places) it expects 89 chamfers to work (21%); read it as the mix of a part to a few places, never as the forecast of ten.

### The chord across the inflection of an S of two cylinders (`ring`, 3 December)

CAD part 25 had the faces and the types of the CAD (315 faces against 307) and its chain of 110 tangent faces in pieces of 50 or fewer, 0 of 12 chain chamfers working. The joints were not what cuts it: of the 262 edges tangent in the CAD only 3 are over a thousandth of a degree in ours, none over 0.1. Eight flat regions of 4 triangles were: where two cylinders of opposite bend meet (the S of a slot's wall) a mesh that steps both by one angle has a node on their line of contact, the chord from the last node of one to the first of the other is two coplanar facets, and the region stands at the sag of a facet over its width (2.8 degrees for 5.5) to both. `split_between_cylinders` (`shapes.rs`, after `absorb_free_units`, the same corner limit, facing and span) gives such a region to the cylinders when every one of its triangles lies on one of them and it is more than one cylinder's: 315 to 307 faces, the chain of 110 again (the CAD's chains 110, 50, 50, 16, 8 and ours the same), multi-piece edges 20 to 0, no new threshold.
Of the 46 truth parts 3 change at the medium mesh (CAD part 25 -8 faces, CAD part 26 103 to 102 and its deviation 1.8e-4 to 2.2e-5, CAD part 8 -2), 2 at the coarse and 6 at the fine, never with more faces or a larger deviation; the seven models, the 35 of the dev half and the 14 of the exactness (joints over 1e-3 degrees 109, tangent over 1e-5 320) are unchanged. Not solved: cones and tori (a generalised rule gave model A 1,258 to 1,571 faces), a chord of one facet, about 200 such slivers in 11 parts of the kit; and the 0.3 to 1 degree joints of CAD part 2 (r of 0.4 mm on about 15 triangles, corners 13 to 40 tolerances off the line of contact): sliding the corners onto it costs more than the golden rule (CAD part 14 1.8e-3 to 4.1e-3 mm, 877 to 1,012 faces).

### The fans that the search took off by pieces (`fans`, 3 December)

Of the 145 chain places where the CAD chamfer works and ours fails, 87 are in CAD part 24, CAD part 27 and CAD part 28, whose fans of long thin triangles (cylinders, 45-degree cones) were found by fitting and given back. `peel` judged their chords against loose triangles by twice the boundary limit while `brep` accepts them by the cap of the build (`chord_base`): the units were taken off down to a few pieces and `brep` gave the face back whole for the holes, each of two fans waiting for the other (flat faces of ours on CAD cylinders: CAD part 24 343 to 48, CAD part 27 636 to 279). `peel` now judges by the cap of the build only a face that the narrow cap leaves in more pieces or loops than it had (`brep::outline_count`); by the wide cap alone CAD part 17 went from 2,107 to 4,157 faces, because chords of 5e-3 raised the declared uncertainty and its thin fillets went back. The crease that stops a neighbourhood of the fit was the cosine of 45 degrees, the angle of a chamfer, so a chamfer was cut from its wall or not by the noise; it is 37.5 degrees now, half way between the 30 of a facet of a round surface and the 45 of a chamfer.

At the medium mesh 16 of the 46 truth parts change (214,526 to 206,435 faces, the most +0.5%), all valid in OpenCASCADE, declared at most 3.4e-5 of the diagonal; 5 of 33 dev models (-16% to +9%, the +9% is the crease); of the 227 places of kit 11 with a curved CAD face, ours has the CAD's surface type along the edge at 143 (69 before; CAD part 27 and CAD part 28 7 to 34 of 36, CAD part 24 0 to 15 of 41); faces ours over the CAD's CAD part 27 8.9 to 6.1, CAD part 24 13.5 to 8.9. The cost: more recognised faces mean more tangent joints that are not exact (the 14 parts: joints over a thousandth of a degree 109 to 136, tangent joints over 1e-5 degrees 320 to 380, all in four parts). The window of the crease is 36 to 39 degrees: CAD part 27 and CAD part 28 need 39 or less, CAD part 15 breaks at 35 and CAD part 17 loses half of its gain below 45.

Left: the ten 45-degree cones of CAD part 24 (447 flat faces; the seeds of 24 triangles of a thin ribbon fit no cone) and the B-spline faces of CAD part 27 (770 flat faces). Growing the seed when nothing fits finds four of the cones (CAD part 24 549 to 390) and breaks CAD part 29 and CAD part 30 by +58-70% (cylinders lost) and CAD part 3 loses its fit altogether past one step: dropped.

### The thin 45-degree cones that the rough fit missed (`cones2`, 3 December)

The ten 45-degree chamfer cones of CAD part 24 stayed loose triangles (549 faces, 401 of them loose) not for the width of the ribbon or the seed but for the rough schedule of `refine_with` (3 steps per scale, made for neighbourhoods that are no surface): on a strip a few facets wide the axis, the apex and the angle of a cone all do nearly the same to its corners, and it stops at a tilted cone (about 60 degrees for a chamfer of 45) that the share test refuses; the full schedule with `polish_cone` gives 45.00 degrees with residuals of 1e-6. At the last seed size a neighbourhood that the four families refused is now fitted once more as a cone by the full schedule and taken only if all of it is on the cone (no new threshold); its work is not charged to the budget (charged, CAD part 19 stalled) and when `settle` refuses what it grew to only its own neighbourhood is shut out of the seeds (shutting out what it grew to lost eight cones the rough fit had found: CAD part 24 fine 1,035 to 1,211 faces, now 1,024). Tried before and dropped: the rescue at both seed sizes or accepting part of the neighbourhood (CAD part 15, CAD part 2, CAD part 10, CAD part 19, model A up).
Of the 46 truth parts 8 change at the medium mesh, 12 at the fine and 2 at the coarse, none less valid than before, the most +0.5% (CAD part 2 fine): CAD part 24 549 to 140 faces (loose triangles 401 to 25; the CAD's surface type along the edge at 35 of its 41 places, 15 before), CAD part 6 233 to 161, CAD part 21 21,159 to 20,946; the 35 of the dev half are the same in both modes; the 14 of the exactness change in two (joints over 1e-3 degrees 136 to 138, tangent over 1e-5 degrees 380 to 384, the worst joint the same); of the seven model G -0.5% and model A +2.6% (+8.9% in `--nurbs`: a cone of 81 degrees over 13 triangles at the end of a cylinder, which loses 37). Left: a strip of a smooth surface that is no cone is also taken when its corners are within the limit of one (model A); the limit that admits it is the one that admits a true chamfer.

### The joints of 0.1 to 2 degrees do not explain the failing chains (`tangents`, 3 December)

Measured on the 14 parts of the exactness with the program of `fans` (1,173 tangent edges, 380 over 1e-5 degrees, as the gate counts them), looking out to 2 degrees and leaving plane-plane edges out: 1,775 edges, 793 exact, 119 to 1e-3 degrees, 124 to 0.1, 137 to 1 and 602 from 1 to 2 (445 are plane-torus facets of CAD part 4 that have no edge in the CAD); 92% of the inexact ones have a face under 4 mm2. Of the 137 from 0.1 to 1 degree 37 lie beside a loose triangle of a patch, 33 are between two faces of ours that the CAD does not have, 47 are tangent in the CAD (most in CAD part 2: fillets of r = 0.4 whose cylinder and plane touch to 1e-14 but whose corners, of 4 or 5 surfaces with a cone beside them, are 1 to 6 microns off the line of contact; `contact::on_contact_line` moves a corner only where the lines of contact of all its surfaces meet).
Against the 278 places of round 12a (the faces of the place edge and their tangent neighbours): the chain chamfer fails at 18% (19 of 108) of the places with no edge in the band, 55% (32 of 58) of those with one that the CAD has exact and 53% (36 of 68) of those with one that it does not have (a face of ours the CAD lacks, a loose triangle, or an edge of the CAD itself): a band edge triples the failures whatever it is, so exactness is not told from clutter, and on the faces of the place edge alone only 8 of 87 failing chamfers and 7 of 88 failing fillets have an edge that the CAD has exact. In CAD part 27 and CAD part 28 (18 failing places of the CAD's types) every band edge near a place is a loose triangle of a patch, the CAD has a B-spline face there and the round 11 file with B-spline patches fails at the same places; in CAD part 10 33 failing fillets stand on 11 band edges, 5 of them at one end of a bore of r = 11 where the CAD has a B-spline blend of 7 mm2 and ours over a hundred triangles and seven cylinder strips of r = 1.
Not built: the joint is a corner that its surfaces cannot all make exact (the solve of 30 November), and the failing places do not stand on joints that the CAD has exact. What a round in Fusion would decide: plates whose arcs are turned from the tangent by 0 to 3 degrees, to read Fusion's own tolerance on the chain chamfer.

### Why the 1 mm fillet fails where the CAD's works (`fillet`, 3 December)

Of the 199 places of rounds 11, 13 and 12a where the CAD's fillet works, ours fails at 90 (ABL_CAP_COMPLEX 25, BL_CAP_COMPLEX 23, NO_GEOM_EF 15, END_TOO_CMPLX 8, CVXTY 7; our edge a B-spline 54, an arc 20, a line 16; CAD part 10 33, CAD part 24 14, CAD part 27 11, CAD part 25 11, CAD part 28 10, CAD part 2 9): many small reasons, none over 40%. What sorts them is the face: where our face is under 90% of the CAD's on a whole edge 0 of 13 work, with the same types, areas and chain 66 of 95; the edges whose vertices are exact to 1e-7 work at 87% against 49% (CAD part 25 9 of 9 and 0 of 11; OpenCASCADE's own fillet is no proxy, it fails as much on the CAD). Of the 12 places lost between rounds 13 and 12a, CAD part 10 6 are one thing: the crease of 37.5 degrees lets the neighbourhood cross a 32-degree bend at the rim of the R11 wall, a 12-triangle concave torus fits there, takes facets from the cylinder and gives them back loose (the wall was 553 mm2, the CAD's 576); CAD part 27 3 and CAD part 28 3 are a 0.3 mm sliver that becomes a one-triangle cone, which no rule solves.
Joining a smaller cone, torus or sphere to the bigger piece as it is (`merge_fragments`, no refit) took the torus out (CAD part 10's wall 576.2 mm2, faces -1.7% with the deviation the same, 4 of 46 parts changed and none with more faces) but made `exactly` build and make exact the merged regions a second time in models that had no join before: CPU 1.235 on model B (the result is thrown away, the same 73,966 faces) and 1.336 on CAD part 2 (kept, 991 faces against 997); it was merged on the maintainer's order of 4 December with that CPU cost (my gate: instructions 1.235 and 1.336, the rest of the seven 1.00). Left for the fit pipeline: joining the mixed pairs before the first build, so that no second round is made.

### Why Fusion's shell fails on a faceted part, and the strips of a chain of fillets (`shell`, 3 December)

The shell of 0.5 mm (one flat face removed, every other face offset inward) is a property of the whole body: the error is the same whichever face is taken off (`ASM_LOP_TWK_NO_LOOP`, `ASM_REM_NO_SOLUTION`) and it works only where almost no loose triangle is left (CAD part 25 6 of 6, CAD part 31 2 of 2, CAD part 26 3 of 5; 0 of 5 or 6 on CAD part 2, CAD part 10, CAD part 24, CAD part 27, CAD part 28, CAD part 17, CAD part 11 and CAD part 32 in round 13). What breaks it is what stands where a fillet, a 45-degree cone (CAD part 24), an R0.4 cone (CAD part 2), a torus or a B-spline face should be (CAD part 17, CAD part 10, CAD part 27, CAD part 11): single-triangle faces and slivers under the 0.5 mm of the wall; on the real parts nothing of the face taken off (size, neighbours, tangent chain) goes with the result. The shell is the recognition and has no cause of its own.
A count from the STEP alone tells the files that the shell takes from those it does not (round 18: ours 2 of 44, the originals 18 of 31): the vertices where four or more faces meet across creases under 8 degrees and whose faces, moved inward by the wall, do not meet in one point (a fan of facets that stands for a smooth patch). Of the 75 files of rounds 10a to 18 that have shell trials, ours and the variants that pass have 12 such vertices at most (11 files), the ones that fail 11 or more (51 files, median 315), the originals that pass none (10 files). A strong correlation with a plausible mechanism, not proven in Fusion: an OpenCASCADE offset does not reproduce Fusion's failures (it fails on the originals too). The free-form specks that stay facets are those under `min_triangles` 20, which is read only under `--nurbs`; at 3 it acts on every part that has free-form facets of 3 to 19 triangles (50 of 62 convertible dev and truth parts: faces -40% in all, conversion time 1.5 times at the median, flat faces of 5 mm2 or more -16% in number and -2% in area over the 62 parts, but one part alone explains 78% of the loss (without it -5% and -0.7%), the count lower on 37 of 42 pairs and higher on 3), so it stays a measurement and not a proposal. Round 19 (the shell alone: 101 files, 1,288 trials) tried the count out of sample. Of the eight files with none of those vertices that had never been tried, 7 pass at 0.5 mm and all 8 at 0.1 mm; the three new files with 15 to 54 fail; the four with 2 to 7 come out between 1 of 3 and 3 of 5, so it is a marker and not a threshold. It is not the cause: on plates with one smooth bump meshed in 4 to 8 cells a side (17 to 55 such vertices) the faces that the fan does not touch take the shell at 0.5 and 1 mm (24 of 24 trials), and what fails, at every wall, is taking off the face the fan hangs on (`ASM_REM_NO_SOLUTION` in 15 of 16 trials): a fan alone breaks the removal of the face it hangs on, not the shell of the body. A `min_triangles` of 3 is not a lever either: one file of nine passes (CAD part 6, 6 of 7 trials), and where free-form patches replace the fans (CAD part 15, CAD part 33, CAD part 30) the offset of the patches fails (`ASM_LOP_OFF_NO_SURF`, 8 of 8, 2 of 2 and 7 of 7) although the CAD originals with B-spline faces pass (CAD part 6 has 27). The wall has no single reading (5 variants pass at 0.1 mm and fail from 0.5 mm, 3 do best at 1 mm, the rest fail at every wall). The shell at 0.5 mm is 16 of the 626 places where our file fails in Fusion and the CAD original works, and the program does not change for it.
The smallest case, a CAD part with three convex R0.8 fillets and a corner sphere, is a chain of 18 strips for each fillet, 0.07 mm wide and up to 37 mm long, that meet at mitres with axes 18 to 30 degrees apart: a neighbourhood of the fit that crosses the short end of a strip has two cylinders in it and no one fits it. `seed_round` now has a second, thin round, run only after a plain round that went through all its seeds (it never changes what that found, and a search that stalled, model E and model F, pays nothing): its seeds are the facets with an edge under a quarter of the longest (`THIN_LINK`, an aspect of 4:1) and a neighbourhood leaves a unit only by an edge of at least a quarter of the longest of the two. The result is the same from an eighth to a half and gone at a sixteenth.
Medium mesh of the 46 truth parts: 14 change, all by fewer faces (206,424 to 203,702: CAD part 16 265 to 97 with the CAD at 84, CAD part 33 310 to 138 with 84, CAD part 2 997 to 651, CAD part 8 6,662 to 5,674), at the coarse 10 (78,417 to 78,054, CAD part 12 +3.1%), at the fine 12 (694,768 to 689,266), all valid in OpenCASCADE, the fidelity verdicts of the 8 parts that change at the medium mesh as before. The cost: exactness of the 14 (8 change) joints over 1e-3 degrees 136 to 149, tangent joints over 1e-5 degrees 380 to 413 of 1,173 to 1,223, worst joint 0.464 as before, corners off 6.4% to 7.3% (CAD part 2 9.4% to 17.9%: the exact build is already used; the corners on flat facets, exact, are gone and those where four or more curved faces meet stay 1e-5 to 1e-3 mm off), declared deviation CAD part 2 5.7e-4 to 8.5e-4 and CAD part 7 6.7e-5 to 3.1e-4 mm, instructions 1.14 on CAD part 2, 1.025 on model A and 1.00 on the rest of the seven. About half of the gain at the medium mesh and three quarters at the fine come from seeds that the plain round gave up with the units of a failed neighbourhood and that fit once their neighbours were taken (leaving out the groups equal to the plain ones keeps -1,423 of -2,722 faces at the medium mesh, instructions 1.04): trying the failed seeds again is the lead. A stretched dome whose rows have slivers now has its rows as cones.
Merged by the maintainer's order on 4 December **without the dev-half checks passing**: the gate found on the dev half corpus part 1 from 3391 to 5043 faces and the fidelity of corpus part 3 and the volume of corpus part 4 (`--nurbs`) failing; the three are the place to start from if the round is narrowed.

### The crumbs: a peel that breaks an outline, the border that was not absorbed, and why the fit is discarded (`crumbs`, 4 December)

Of the loose triangles beside recognised faces about 85% belong to regions that went back whole (a corner off by more than the boundary limit, `too_thin`, the outline rule), not to chords that were peeled; the 28 crumbs of CAD part 15 are fragments of true torus faces whose neighbour surface is 12 to 375 tolerances away, not thin true faces. In `attempt`, a face whose peel breaks its outline now gives back its smaller pieces and keeps the largest when that alone is clean (`minor_pieces`, with a test): kit 14 205 faces fewer (CAD part 2 -119, CAD part 14 -83, CAD part 10 -3), none worse by `fusion_pieces.py --compare`, tangent joints over 1e-5 degrees 412 to 409, fidelity verdicts and the predictor the same; on the dev half corpus part 5 1917 to 1905, corpus part 6 583 to 576 and corpus part 3 4163 to 3692, which already failed fidelity (box) and now also fails `cover` on one cone of 0.19 mm2, with tangent joints over 1e-5 degrees 154 to 158 (with `--nurbs` also corpus part 7 -22%, corpus part 8, corpus part 1; corpus part 5 +8).
Not done: absorbing the loose facets beside cones and tori at the boundary limit (4 tolerances, or any limit above the strict one) raises the tangent joints over 1e-5 degrees by 24 to 28 on the 14 parts or falls off a cliff, and the strict one (1.5 tolerances) takes 18 faces for 6 more tangent joints.
Why the fit is discarded (`finish`: the fitted file stays only with fewer faces): of the 46 truth parts 32 are fitted and one is discarded, CAD part 18 (3597 against 2845); of the 34 dev models 20 are fitted and 7 discarded (4 equal, corpus part 9 1208 against 251, corpus part 5 2022 against 1905, corpus part 10 2125 against 2083); none is the peel. CAD part 18: the wide chords of the fit declare 4.5e-3 against 2.6e-3, so `too_thin` (64 declared deviations) sends back 95 of 148 curved regions, the 46 chamfer cones of 0.17 to 0.29 mm among them (planes 2758 to 3554, cones 46 to 0); with 40 deviations the fit gives 1919 faces. Corpus part 9: the volume budget gives up the largest mover, a free-form wall of 2018 triangles, and not the bore of 182 that fitting added (the cheapest face that is enough gives 250 against 251; not merged, one part of 80). Corpus part 5: a border `Unsupported` between a fitted torus and a free-form wall sends both back (+117); corpus part 10: 2,410 chord units peeled against 1,930 (+42).

## The search by fitting (`fit.rs`, in every conversion; the `--no-fit` that turned it off is gone)

`crates/solidify-core/src/fit.rs` finds cylinders, cones, spheres and tori in the units that nothing took, **without a circle to
start from**: the fillet round a tilted hole, a chamfer cut by another surface, the rim of a part square to nothing. It fits
a neighbourhood of loose triangles and small flat regions by robust least squares (Levenberg-Marquardt on the distances of the
corners, a cost that grows slowly beyond a scale that comes down in steps), takes the neighbours that lie on the surface, and
checks the result (corners within the tolerance, boundary corners within the boundary limit, a radius of 0.05 mm at least, a
turn of 8.6 degrees at least, the facets all on one side). A face found has no rings and no sides: `brep` ends it along the exact
curve where it knows one and along chords where it does not. It runs before `resolve` (a band that ends against a fillet needs
it to be one: fitting after `resolve` gave model A 5,055 faces instead of 1,700).

Decisions and rules to remember:

- **Fitting adds faces and no uncertainty.** `Solid::brep` runs the search without fitting and, where there is something left to
  look at (`fit::worth_trying`), the search with it, and keeps the second only if it has fewer faces and declares no more than the
  first (`max(deviation, edge_mismatch)`). Per face, the same numbers hold in the second search only (`Regions::budget`,
  `Regions::reach`): a face goes back to triangles when its circle, curve or chord is farther than the budget from the surfaces
  beside it, and no corner is moved farther than `reach` (the largest distance of a vertex from the result of the search without
  fitting). Without the search the file was byte for byte the old one. The maintainer's rule: on none of the seven models more faces, more bytes or a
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
  fitting (corpus part 11: 374 faces; 44, invalid, with a volume 1.1e-3 over, before; 66 and valid now).
  Two cylinders about parallel axes that touch and are tangent to within a tolerance (`tangent_cylinders` in `brep.rs`) are left a
  hairline (0.05 tolerance) from the tangent place: circles whose centres were rounded to the digits of the design cross by a micron
  and OpenCASCADE finds the wire of the face crossing itself (the exact build makes the pairs that continue one another exactly tangent, see below; the cusps stay a hairline apart).
  A cylinder and the flat faces that touch it along a line (the fillet between two walls, the end of a slot) are made exactly
  tangent (`tangent_planes`, run before `tangent_cylinders`, which still leaves two circles a hairline apart: the axis moves across
  itself by what the walls ask, two tolerances at most), and a corner where they meet is put on the line of contact
  (`on_tangent_line`). Why: fitted on their own they were a few microns off tangent, and tangent surfaces a micron apart cross at a
  tenth of a degree. In Fusion the 1 mm fillet along a tangent chain of 54 edges of CAD part 31 failed 6 times in 6 on our file and
  worked 5 in 5 on the original, with the same 92 faces; the original has every corner on its surfaces to 1e-10 mm and every tangent
  pair to 1e-14, ours had corners up to 7e-5 mm off (a tolerant edge in Fusion, with that very tolerance). On 351 sampled edges of 14
  parts a 1 mm fillet works on 85% of the chains whose corners are within 1e-6 mm of their surfaces and on 43% of those above 1e-5 mm
  (88% and 62% in the original files). Measured with `scripts/fusion_compare.py` and OpenCASCADE (the distance of every corner from the
  surfaces around it, the angle of the curves and of the faces at the joints).
  The B-spline where two surfaces cross (two cylinders, a cylinder and a cone, a plane that cuts a cone) left its ends 0.03 to 0.3
  degrees off the edge it goes on with: three points tie a cubic down at its end, and the corner is placed after the curve is made. Its
  ends now go along the cross of the two normals at the corner (`meeting_ends`, from `crossing_curve` and `intersection_curve`, and
  `BSpline::set_ends` moves the control point next to an end with it and turns it to that direction): on the 14 parts the joints of a
  spline with a line or an arc that were over a thousandth of a degree are 0 where they were 12 (CAD part 31), 8 (CAD part 33),
  40 (CAD part 10) and 20 (CAD part 16). The surfaces must cross at more than ten degrees (`GRAZING_SINE`) at an end for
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
  search without it declares, and a more exact result declares less), and keeps them unless they have more faces or declare more than a twentieth more uncertainty (`SLACK`)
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
- **Cylinders that touch each other and the flat faces beside them are made tangent together (`contact::make_cylinders_tangent`, in the exact build).**
  `tangent_planes` made a cylinder tangent to its flat faces, and `tangent_cylinders` then moved the cylinder next to it to touch this one a hairline off
  (0.05 tolerance: circles that cross by a micron are a wire that crosses itself in OpenCASCADE), which lost the flat faces again; and two surfaces that miss by `g`
  cross at `sqrt(2 g / r)`, so a hairline on a millimetre is 0.01 to 0.05 degrees, the line under which Fusion's Press/Pull of a face beside the joint works 73% of
  the time and over which 12%. The axes of a group (a chain of cylinders that touch along lines, with the flat faces beside it) now move together by the least that
  closes every gap (Newton steps on the distances, `blend_surface::solve`), a cylinder between two parallel flat faces has the radius that they ask for (the end of a
  slot: the faces a hair more than a diameter apart left it a hair from each, and the corners of the faces, in the double root where they meet, wandered by the square
  root of the hair, 0.03 degrees), and the corner where two exactly tangent cylinders meet a flat face is on their line of contact (`contact_lines`). Only the pairs that
  continue one another are made tangent (a pin against a hole, or two of a kind one inside the other: an S, a compound curve), not two arcs that touch and turn back
  (a cusp: the wire of the face crosses itself), which `tangent_cylinders` still leaves a hairline apart. A group is kept only if every contact in it is exact to the
  rounding of the numbers and no cylinder of it is farther from its corners than `make_tangent` lets a surface be; where that raises what the file declares,
  `made_exact` builds as it did before (dev model corpus part 11: 5.1e-5 against 8.8e-5, the corner on the line of two tangent cylinders is off a third surface there by what
  the data disagree about). On the 46 truth parts (medium mesh): Xb 201 to 164, S 1,713 to 1,777, Xs 305 to 278, the expected share of Press/Pull 56.0% to 56.9%;
  tangent joints over 1e-5 degrees 1,898 to 1,789 (cylinder-cylinder 172 to 120, cylinder-plane 348 to 323; the 14 parts 359 to 356), joints of edges over a thousandth
  of a degree 298 to 257, corners more than a micron off 2.52% to 2.41%; 14 parts change (CAD part 26 Xb 27 to 0 and S 28 to 60, CAD part 14 Xb 29 to 22,
  CAD part 16 6 to 3, CAD part 17 S 39 to 49, CAD part 25 S 130 to 146), none has more faces or declares more (one by 0.06%,
  3.304e-5 to 3.306e-5 mm), the worst cone-cone joint of the 14 parts 0.028 to 0.029 degrees (the cones follow the cylinders that moved), and all 42 files that differ
  from the reference at the three meshes, the dev half of the corpus and the seven are valid in OpenCASCADE (three checks of the volume, 1.3e-3 to 3.0e-3 against the 1e-3 of curved
  faces, fail in the same way before). Of the 138 meshes of the truth sweep 100 are the same files.
  Tests: `contact.rs` (a pin against a hole and a compound curve made tangent at three sizes and a turned frame, the corner on their line, the end of a slot at
  three sizes, turned, at 18, 36 and 54 facets: 3.4e-3 degrees without, under 2e-4 with).
- **The search is limited by its work and by no count of triangles.** The fits cost at most 30 million distance evaluations
  (about four seconds), counted and not timed, so the result is deterministic; a search that is out of work before it has
  been through half of its seeds is dropped whole. It was a skip above 20,000 units that nothing took. Why: the work a part
  asks for goes with its surfaces, not with its triangles (CAD part 19 at 3.4 times the triangles asks for twice the work), so a
  count of units refused the same part meshed finer (the search never ran in 131 of 270 cases of a cylinder with a curved
  edge, in nine parts of the open 3D-printer repositories), while a hull that needs ten times the work gives fragments and, on model B, a shape that OpenCASCADE refuses: with the drop, model B, model E and model F come out as before, three
  to four seconds later. A part that needs more than the limit is dropped too (CAD part 19 at 2e-5 of its diagonal needs 81
  million): the limit, not the mesh, is what is left to raise (see the lead below). A search that has found nothing for ten million evaluations (about three hundred seeds that fail,
  three times the longest stretch between two finds in a search that goes on finding) stops too, keeping what it found (`STALL_WORK`, each round of seeds counting from its own start): the same files over the
  seven real models, the dev half of the corpus and the 138 truth meshes, 11% fewer instructions over the seven (model E 0.81 times, model F 0.76) and 15% over the dev half, and 0.97, 1.00 and 0.99 times over the truth meshes.
- **Seeds, neighbourhoods and fits go with the surface and not with the mesh.** A unit is a seed if it turns from a neighbour
  at all (it was 1.5 degrees: the same fillet meshed ten times finer had no seed); a neighbourhood that is flat within the
  limit, or that a surface fits and is only too short to turn by the 8.6 degrees that `plausible` asks for, grows fourfold up to
  three times while all of it is on the surface (24 triangles of a fine mesh are a speck of the fillet; across the end of a
  surface a bigger one would only have the next surface in it). A cylinder or cone that turns by less than `MIN_TURN` is a surface where no plane within 100 limits (`GENTLE_SAG_LIMITS`) fits its corners (a fillet of radius 612 over 64 mm: CAD part 24, 140 to 92 faces; a plane that the noise bent is off by tens). A surface is fitted to at most 4,096 corners of its patch,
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
  cylinders rounder than their facets (model C's volume was 4.2e-3 off the STL's; the limit for curved faces is 1e-3).
  Two neighbouring flat facets of a round surface turn by 30 degrees at most (`MAX_FACET_COS`), or the walls of a ten-sided prism
  are taken for a cylinder.
- **`brep::grazes`**: when the normals of the two sides make less than ten degrees at the middle corner of a chain, with `fit` on,
  the edge is the chain of chords and no B-spline: the intersection curve of two surfaces that meet at a few degrees slides
  along them (an edge tolerance of 0.068 mm in OpenCASCADE on one face of model A). A crossing, such as a hole across a
  cylinder, makes large angles and is not touched.
- The axis of a surface found by fitting is not exactly the normal of the plane that cuts it (a cone of model A is off by
  8.4e-4 rad, its circle by 6e-3 mm), so a circle that is farther than the budget from both faces is written as the chords of its
  chain. A fitted axis within `PLANE_ANGLE` of a plane normal could be turned onto it (as `regular::align` does for the others),
  which would give those faces exact circles and win back faces; not done.
- A cylinder that meets a quad of a tessellated fillet has the chords of the chain for its edge, not an ellipse through the plane
  of the quad: the first version without this raised model B's declared uncertainty from 5.6e-3 to 5.4e-2 and the file was
  INVALID in OpenCASCADE (the curve left the fillet by 1.4e-2). An end against loose triangles and such quads is accepted for an arc
  that the march found (`bands.rs::march_pass`): 12 new cylinders on model B, uncertainty 5.6e-3 to 7.0e-3.

Result (release CLI), faces without and with fitting: model D 91 to 76, model C 2,131 to 2,091, model A 5,390 to 2,055
(111 cylinders, 20 cones, 20 tori), model G 2,632 to 2,612 (3 solids, 1 void); all valid in OpenCASCADE, volume and area within
2e-4 of the STL's, `Deviation:` and declared uncertainty not larger. The conversion takes three to four times as long on the
models it changes (a few tenths of a second). The test `real_fitting_is_never_worse_than_the_search_without_it` in
`tests/models_database.rs` prints faces, bytes, deviation and declared uncertainty with and without fitting for every model of a database (those four were the models of the numbers above); it judges nothing: on many other models fitting ends farther from the vertices of the mesh than the search without it.

In Fusion (2706.1.17) the default search was verified on model A and model D: real cylinders (Press/Pull changes the diameter),
model D reproduced well, worse with `--no-fit`.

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
   whose chords `brep` would give up is not taken, so that what else is in its units is still found (without this model A
   went from 1,366 to 2,630 faces).
3. **A wall that a rib or a step cuts has more than two ends**: the pin of the rib has three heights (its foot, the top of the
   rib, its top). Rings against flat faces square to the axis are ledges and no longer count (`wrong_ends`): two other ends at
   most and one at least, or the wall is two walls that a step separates (a bore through a plate and the part above it: one
   corpus model went from 66 to 44 faces and a volume 1.1e-3 over the STL's).

Measured on a pin with a foot fillet (the same faces at 0.1 and 10 times the size and turned about a skew axis, except where
said), **fine mesh**: a rib across the fillet 501 faces to 13 (turned: 11,981 to 13; valid in OpenCASCADE), a pin with two ribs
521 to 28 (not turned: 11,939 stay); a hole across, tilted and parallel through the fillet 17,733, 17,944 and 18,023 to 915, 300
and 326 (the hole across, turned: no gain); a hole across a pin without fillet 406 and 151 to 10 at the medium and fine mesh. The
seven real models: model A, model D, model C, model E and model F byte for byte; model G 2,529 to 2,256 faces and model B 74,647 to 74,601, valid and faithful, the declared uncertainty as before. Tests: `is_chord_across` and `wrong_ends`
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

## A cone that ends against loose triangles (the chamfers of a rounded pocket)

A chamfer along an arc that ends where the chamfer of a nearly flat wall begins (CAD part 24: pockets of arcs of radius 7 against arcs of radius 612, chamfers of
0.4 mm at 45 degrees) is a cone of 123 units whose two rings, 36 to 40 chords each, `cylinder::boundary` dropped as arcs that go on in a cut: the seam is a chord of the cone, 0.57 mm
long and 0.6 degrees off its profile, against loose triangles. The neighbour is no tangent face (cosines 0.980 and 0.994 between facets, a crease of 6 to 11 degrees, against the
0.9994 of `TANGENT_COSINE`), so a tangent rule changes nothing, and the loose end of a torus given to every cone raises one part by 2,398 faces (found, then given back by `brep`). What works is
`Edges::LooseCone`, tried only for a cone that `Edges::Cone` does not read, with both its rings, its chords within `chord_limit` and the triangle across within `MAX_CHORD_SAG` of its length from
the cone. That bound is a cliff: scanned from 0.5 to 2 times, CAD part 24 is the same from 0.7 up, three parts join between 0.7 and 1, two parts gain 47 faces from 1.3, and from 2 CAD part 17 declares
0.0204 and not 0.0048 (a right cone that frees a cylinder with wide chords). The 46 parts at the medium mesh lose 889 faces and 861 loose triangles (CAD part 24 1,480 to 838, six more of its 31 cones as the CAD has them,
34 to 42 unique circle edges; CAD part 6 declares 6% more, 1.6e-4 of its diagonal), at the fine mesh 1,467 and 1,280; at the coarse one only CAD part 24 changes, 30 faces, and declares 2e-3 where it was exact (chords). The
interior limit of `settle` is not the lever: its noise is 35 to 52 times below the worst corner of the 15 cones it refuses, and doubling the limit changes 10 parts (CAD part 11 by 1,214 faces and 2.3 times the deviation).

### Why the 45-degree cones of a rounded pocket stay facets (`cone45`, 1 December: the 52 `c-chain` places whose CAD face is a cone)

The 52 places (26 geometries, 14 parts, 48 failing the 0.2 mm chamfer in Fusion) have **no dominant cause**: the march from the ring is refused at nine different points (no cone, the wall and no cone 16, the cone and no wall 16, neither 18; 9 are arcs of under 8 facets), and none stands behind more than 9 places, which are one part whose corners on the edge are 1.0e-3 mm off against the 9.5e-4 of the limit (14 tolerances). Taken, each a few lines: the ring of a cone is one circle within `boundary_tolerance` (the `edge_limit` of its corners) and no longer within four tolerances, and a profile circle that is no torus is tried again with straight profiles (CAD part 2 1,481 to 1,274 faces, CAD part 14 1,231 to 1,071, at the coarse mesh CAD part 14 1,250 to 615; the seven models and the dev corpus are the same), a coaxial cone and cylinder whose axes miss by what a chord of the ring may be off (twice `chord_base`) meet in a circle (CAD part 2 53 of 55 cone-cylinder edges circles, 42 before), and a wall marched over loose triangles stays alive when its cuts are loose triangles (CAD part 6 587 to 233 faces; flat-region walls keep the rule, `a_pin_with_a_lifted_rim_corner` and `a_noisy_part_comes_to_the_same_faces` hold). In the chain kit only CAD part 6 E5 and E12 change (one cone-cylinder edge), the other 50 places keep their state. Tried and not taken: the limit of the profile of the march at x1.5 and x2 (7 and 9 parts change, mixed), flat facets in the fringe of a cone (CAD part 2 +81 faces), a third robust march (CAD part 10 -289 faces, CAD part 4 +239, CAD part 14 +143; it recovers none of the 32 places of the cone without wall or wall without cone); the 15 joints of CAD part 2 in 0.1 to 0.5 degrees (tangent in the CAD, 0.014) are the wall plane not tangent to the corner cylinder (0.37 degrees), past the 0.29 degrees of `contact.rs`. What would move the places is the chamfer and its wall found together.

## What three CAD parts lost (CAD part 10, CAD part 2 and CAD part 12)

`scripts/truth_bench.py` said which faces of the original STEP files the file did not have, and traces of the search (not kept)
why. At the medium mesh, the one of the Fusion kit, 95 of the 634 true faces of the three parts were lost: 27 found whole and
given back to triangles by `brep`, 23 found in pieces, 40 never found (strips of a cone 0.02 mm wide, fillets of 0.4 mm: the mesh
does not tell), five free-form blends (`--nurbs`). Over the 46 parts of the bench at that mesh 1,653 faces are lost: 1,051 never
found (347 of them cylinders), 283 in pieces, 188 or more found whole and given back for the sag of their chords. Two causes were
rules of noise and none of shape:

- **A corner that slid.** Where a slot ends in a hole whose wall is tangent to the fillet the slot cuts, three surfaces are tangent
  at one vertex, and the point of the curve between the two curved ones that is nearest to a corner that is off them by a tenth of
  a micron is a millimetre along them (the sine of their angle there is 1e-4): the end of the spline came out 0.1 to 3 mm from its
  vertex and `brep` gave both faces up (`give_up`: nine cylinders of CAD part 10, and with them the pieces of its R 11 fillet). A
  corner that is within the budget of both surfaces stays where it is (`corner_on`; the search without fitting, whose budget is
  infinite, moves every corner as before).
- **A curve that grazes at one end had no direction at the other.** `meeting_ends` gave the ends of a crossing curve their direction
  (the cross of the two normals) only where the surfaces crossed at more than ten degrees at both of them; the saddle curves that the
  first rule keeps graze at one end, and the other went without it, 0.25 to 0.30 degrees off the edge it goes on with. Each end has
  its own now (`[Option<_>; 2]` through `meeting_ends`, `BSpline::thinned`, `interpolate_ending` and `set_ends`).

Measured on the 46 parts at the medium mesh, the two rules recover 9 true faces more (4,732 to 4,741 of 6,385) and take 406 faces
out of the files (253,126 to 252,720); two parts change, CAD part 10 (184 to 191 of 202, 2,484 to 2,148 faces) and
CAD part 2 (233 to 235 of 268, 1,694 to 1,624), five more in the control points of a spline end, the other 39 files are the same,
every file is valid. At the fine mesh only CAD part 10 changes in what it recovers (179 to 185, 6,485 to 5,650 faces), at the coarse
one none. The seven models give the same files, also with `--nurbs` for the four smaller ones; of the 34 models of the dev corpus
31 do, two are refused as before and one (corpus part 6) goes from 819 to 725 faces with the same deviation and uncertainty. The joints
that `check_exactness.py` counts (the seven parts whose file changes): 1,060 to 1,076, those over a thousandth of a degree 242 to
231 and over 1e-5 degree 635 to 643 (59.9% and 59.8%); the worst joint of CAD part 10 is the 0.12 degrees it had (0.30 without the
second rule). CAD part 10, CAD part 2 and CAD part 14 turned and in two sizes give valid files of as many faces or fewer, with the same
deviation and uncertainty; the plates of rounded corners and edges that `truth_bench.py` makes of OpenCASCADE (a ring, a horn, a
spindle, a sphere, a box, three corners of a radius under that of the edge) give the same files at three meshes but one, 15 faces
fewer.

What was tried and is not in the program, and what is not solved, from the same data:

- **A torus ending against loose triangles that lie on it** (`march_pass` refuses a torus with a loose triangle across an edge that
  is neither a ring nor its profile when that triangle lies on the torus; without that clause the middle of the edge only has to be
  within `chord_limit`). It makes CAD part 14 1,561 to 863 faces and CAD part 4 4,757 to 2,783 at the medium mesh, and finds 72 faces
  more of CAD part 19 wrench at the fine one, but it is not safe. A copy of CAD part 14 turned by 23, 41 and 67 degrees comes out with a
  plane whose loop is reversed (area -232 mm2, the file 7.6% short of the mesh's area, the shape valid: `verify_step.py` fails the
  area), and at the fine mesh of CAD part 15 four fillet tori go back to triangles (4,333 faces become 5,717): a torus fragment of
  six to twelve facets is taken beside the big torus, which the old clause left to be absorbed into it, and `brep` gives both up at
  the chord check.
- **Giving up the smaller of two curved faces whose chord is too far from them** (`attempt` gives up both: a fragment of a few
  facets takes the big face with it). At the medium mesh it recovers 13 faces more over the 46 parts and takes CAD part 10 from 2,484
  to 1,487 faces, with none of the parts worse, and on the dev corpus three models lose 3 to 14% of their faces; but one of them
  (corpus part 2) declares 0.152 mm where it declared 0.00004, above 3e-4 of its diagonal: nine cones that were given back are kept, a
  sliver of them of 0.02 mm2 with its edge 0.04 mm from the mesh. The error of those cones has to be capped under the gate first.
- **The nodes of a ring** are off the circle by more than four tolerances at an edge (`boundary_with` asks no more of the chords of
  a ring): allowing the limit of the boundary found 11 cones more of CAD part 2 at the fine mesh and cut 67 faces of
  CAD part 14, and left the joints of the new faces up to 0.45 degrees off tangent (0.04 before). Not done.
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
true faces recovered in them go from 280 to 291 (curved ones; CAD part 34 has all of its 166). The second change: CAD part 24 1,930 to
1,480 (it declares 1.25e-2 and then 1.35e-2, 1.5e-4 of its diagonal) and CAD part 34 716 to 166 (the deviation 1.1e-4 to 3.9e-5); the
first: CAD part 13 1,051 to 1,037, CAD part 35 9,980 to 9,970 and CAD part 2 1,624 to 1,622; the other 41 are the same file. What
Fusion's Press/Pull survives (`class_shares.py`) goes from 56.08% to 56.35%: 21 faces of CAD part 2 and CAD part 13 from X to S, six more
S in CAD part 34, four more F in CAD part 24. Of the 7 real models and 34 dev models three change, corpus part 5 (2,872 to 2,837), corpus part 3
(5,348 to 5,267) and corpus part 1 (3,989 to 3,988), valid, with the same deviation. Of the 14 parts of the kit only CAD part 2 changes, by
the first change: corner and face pairs more than a micron apart 1,140 to 1,160 (nodes of the chords of the joined cylinder),
tangent joints over 1e-5 degrees 91 to 89 and over 0.01 degrees 38 to 38, joints of edges over a thousandth of a degree 8 to 8,
the worst 0.040 to 0.045 degrees. At the coarse and fine meshes 11 more files change, all valid shapes (the volume of CAD part 36
at the coarse mesh is 1.0e-3 off, as it was), none declaring more than before.

What was tried:

- **The torus clause** (`march_pass`, as in the section on the three CAD parts) is not in the program: lifting it gives 2.7% fewer faces and 56.1% to 56.6%, and
  judging the chords of the torus with the cap that `brep` uses 3.6% fewer and 56.8%, but a copy of CAD part 14 turned comes out valid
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
  its faces that need the wide cap (a wrench 9,858 to 9,823 faces and 22 curved faces more, CAD part 17 4,215 to 2,139, CAD part 3 10,021 to
  6,525). The file with fewer faces: CAD part 20 has 278 strips among its 284 curved faces and the narrow cap is its better file.
  The floor on what it declares: with fewer faces alone, CAD part 15 went from 3,076 to 1,646 faces declaring 4.7e-3 against 1.7e-3 and
  its tangent joints over 0.01 degrees from 3 to 26, and the dev model corpus part 8 from 4,043 to 4,327 faces (and bytes +9.9%), because
  what a file declares is the budget of fitting and a larger one lets through strips that go back in their turn. A torus with a corner
  within the uncertainty of its axis counts as thin (`brep::pinched`): its tube touches the axis there, a pinch that OpenCASCADE finds
  degenerate once the face is meshed; without it CAD part 2 at the medium mesh is a shape that BRepCheck finds invalid after the meshing (1,591
  faces; the file built with the narrow cap, 1,622, is valid). Tests: `chords::a_thin_strip_beside_wide_faces_goes_back_to_triangles_and_does_not_cost_them` (the strip
  goes back and the wall and the torus of the second sector stay, at 24, 27 and 36 facets),
  `chords::a_thin_strip_back_to_triangles_does_not_raise_what_the_file_declares_over_a_share` (a torus whose chords are off by more than a
  share, at 18 and 21 facets: the file keeps the narrow cap) and `brep::a_torus_with_a_corner_near_its_axis_is_pinched`.
- **A face is not given back for the shape of its loops in a round in which a flat face goes back** (`attempt`): the loops of the faces
  beside a flat face that goes back to triangles change with it, and the countersinks of a bracket (two cones of 190 triangles) were
  given back for a circle that started at a corner of a flat face that was given back in the same round. Test:
  `brep::a_bore_stays_a_cylinder_where_the_flat_face_that_touches_itself_at_its_rim_goes_back`, at 192, 256 and 384 facets.

Measured, at the medium mesh of the 46 parts unless said otherwise, over the program before each change:

- **The first change**, over the program before it. Of the 7 real models model B changes: 74,601 to
  73,908 faces, 2.7e-3 to 7.2e-3 declared (1.1e-4 of its diagonal), valid and `check_fidelity.py` passes; the tangent faces that are not
  exact 28 to 39. Of the 34 dev models three: corpus part 7 (7,147 to 6,434), corpus part 2 (1,890 to 1,680) and corpus part 3 (5,267 to 5,089), valid, with the
  fidelity check passed, declaring at most 1.1e-4 of the diagonal. Of the 46 truth parts six at the medium mesh (233,154 to 227,265 faces
  in all, 62,618 to 56,729 in the six), none at the coarse and five at the fine, all valid after the meshing, none declaring more than 1.2e-4
  of its diagonal. The curved true faces recovered in the six: 360 to 407 (CAD part 19 22 more, CAD part 3 21 more and 3 fewer, CAD part 21 4,
  CAD part 17 2, CAD part 9 1), and in the five at the fine mesh 132 to 140 of 190; Press/Pull (`class_shares.py`) on the six 42% to 43% (S 109 to
  112, X 67 to 94, Fa 172 to 167). Of the 14 parts of the kit only CAD part 3 changes, and it is the cost: tangent joints over 1e-5
  degrees 11 to 38 and over 0.01 degrees 3 to 22, corners more than a micron off 658 to 976, joints of edges over a thousandth of a degree
  9 to 0 (the worst joint 0.033 to 0.0006 degrees). They are the cylinder-torus rings that `contact` leaves a hair off (a cylinder and a torus
  coaxial to 3e-6 to 7e-6 mm, or an elbow of one radius with square axes): they need the cylinder against the torus to be made tangent
  exactly. CAD part 2, where the thin faces alone made the worst joint 0.04 to 0.13 degrees, is the same file: with its torus pinched at the
  axis back as well the file has more faces than the one built with the narrow cap.
- **The second change**, over the first: of the 46 parts CAD part 9 only, 6,871 to 6,493 faces at the medium mesh (two cones more,
  40% to 41% in Press/Pull) and 26,565 to 24,805 at the fine (four more); the real and the dev models are the same files.

Tried and not in the program:

- **The budget of fitting at two shares of the size** (`fit_budget` in `solid.rs`: the floor is one share, and a face that fitting finds is
  refused where a chord or a corner of it is off by more than the budget). Two shares are the cap of a chord (`chords::CHORD_CAP_OVER_BOUNDARY`),
  which a face of the search without fitting may be off by as well, and the file declares at most four times it, 2.6e-4 of its size; it takes back
  faces found whole and given back for a chord 0 to 15% past one share (a fillet of 576 mm2 of CAD part 10). It does not stand.
  *Alone* it is not additive with the first change: corpus part 8 4,043 to 4,618 faces, CAD part 3 6,525 back to 9,978, and model B, CAD part 21
  and three dev models lose what the first change gave them (the fitted file has thin strips, the guard sends it to the narrow cap, and the whole
  fitted file is refused); trying both floors and keeping the result with fewer faces cures that. *With both floors* the faces that come in at
  two shares are strips of cylinder: CAD part 4 got 30 more (62 cylinders for 32, 33 of them under 1 mm2 in 5.2 mm2, 0.06 to 0.24 mm
  wide, all under the limit of thin faces of its file, 0.41 mm, where the others are 0.56 and up), pieces of fillets of 0.4 and 1.9 found by
  fitting with the radius off by 2% (0.392 to 0.407) and the axis 0.4 to 1 degree from square to the flat face beside them (a dot product
  of 0.01 against the 5e-3 radians that `regular::align` turns an axis by, and its rule that no corner ends farther than the tolerance from the
  surface). None is tangent to what it touches: the tangent edges over 0.01 degrees go from 3 to 30 (cylinder-plane 3 to 16, cylinder-cylinder 0
  to 8, cylinder-torus 0 to 4, plane-torus 0 to 2) and the flat faces beside them from exact to bad. The guard of the thin faces fires there (35
  faces) and cannot help: with the budget at two shares the narrow cap (twice the boundary limit) is the wide cap and the budget, so the file
  built again with it has the same strips, and fewer faces than the one with them back to triangles. CAD part 14 (1,263 to 720 faces), CAD part 10 (2,148 to 1,769) and CAD part 4 (4,757 to 3,182) owed their gains to faces under that width. Asking the second floor for a
  width, its narrowest curved face at least 64 times 2 deviations (twice what the guard asks, in proportion to the budget), takes them out:
  those parts are the files of the first change again, and what is left is small: three medium parts 5,938 to 5,861 faces (-1.3%, the same 47
  of 75 curved true faces recovered), CAD part 31 at the coarse mesh 176 to 157 (one curved face more, declaring 4.1e-2 mm where it
  declared 1e-7, all its faces exact), two fine parts 747 to 558 (three curved faces more), the 14 parts of the kit as with the first change
  alone. Without the width the tangent joints over 0.01 degrees of the 14 go from 172 to 196. The factor is a heuristic (the width needed
  grows with the budget, and 128 is the one that takes out the last strip that CAD part 27 kept, 0.181 mm against a limit of 0.176, with four
  tangent joints over 0.01 degrees), no shape of the tests reaches the choice (it needs a strip that fitting finds), and it asks for more
  code (the two floors, a field of the build) than it gives.
- **A hole in a face that goes all round as a loop of several edges** (`attempt` takes only a closed curve of its own
  for a hole there; a window with straight sides in a bore, the bore of CAD part 18, 822 mm2, has none). Its place round the axis can
  come from points along its edges, as the turns of a ring do, and the bore comes out one cylinder (2,845 to 2,601 faces), but the plane
  at the bottom of that part (33 mm2) is then a face that OpenCASCADE finds invalid before any meshing: `SelfIntersectingWire`, between the
  arc of the bore and the arc of a fillet (radius 0.25) that touches it from the outside, where the outline runs the fillet one way round and
  the bore the other (a cusp, the two arcs a hairline apart, 2.8e-6 mm, which `tangent_cylinders` leaves on purpose). Giving up the faces
  whose loops turn back at two arcs makes the part valid (2,691 faces) but is no rule: dev model corpus part 11 has the same cusp (arcs of radius 20 and
  2) and is a valid file, and the rule takes it from 66 to 374 faces, and CAD part 2 from 1,622 to 2,370.

What the two say, for the exactness of what fitting finds: a face found by fitting is known to the budget, not to the tolerance, and the
alignment (`regular::align`) and the tangency (`tangent_planes`, `contact`) work to the tolerance; the faces that fitting finds beyond one
share would need their axis turned onto the directions of the flat faces beside them where the corners stay within the budget, which
may make the strips tangent (not tried) and give back the gains of CAD part 14, CAD part 10 and CAD part 4; and what
makes one cusp of two tangent arcs valid in OpenCASCADE (corpus part 11) and the other not (the plane of CAD part 18) is open, the exact
tangency of the two circles being the first thing to look at.

### The rim that touches itself and the thin ring fillet (`smalls`, 4 December)

A face found whole was often given back for a rim of more than one piece or one that touches itself: `fit::mend_outlines` (the end of `fit_and_confirm`) keeps its biggest clean piece
(kit 14: faces -15.5%; 46 parts: -1.4%; a mended strip of 0.04 mm made one part invalid, hence the width of `THIN_DEVIATIONS` limits). The four thin tori of the fan cover (R 18.8, r 0.2) are not lost
by the seeds (a union of the cylinder pieces started from the circle of their axes does find them, and changed no file) but in `brep`: the cap of a chord (twice the boundary limit) is under the sag of the
profile chords (2e-3, fifteen limits), and then `THIN_DEVIATIONS` times the declared deviation (2.8e-3 once the cap is let go) is 0.18 mm against strips 0.11 and 0.16 wide. Measured, not merged: a cap
that adds the bend of the surface (`r - sqrt(r^2 - c^2/4)`) frees CAD part 23 by 1,772 faces and breaks five tests of the cap; the strip rule on the limit alone gives CAD part 13 1033 to 929 faces and CAD part 15 363 to 245, but breaks CAD part 3 (not valid for OpenCASCADE: volume, area), the fidelity of CAD part 35 (box) and of the print bed (surface).

### Faces given back for the deviation of the file, and the two searches that keep them (`thin`, 6 December)

The cap of the chords is not what loses the thin ring fillets in production: of the 299 true tori of the 46 parts 86 (25,342 pieces) are never found by the seed and 14 are lost in `brep`; `join_tubes` of `smalls` finds 2 of the 59 thin ones (fan cover) but adds 472 faces at the fine mesh and CPU: not kept.
What `brep` does give back is judged against the file (`too_thin`: 64 times what it declares, which the wide cap raises for other faces). Two searches in `settle`, in the exact builds only (the plain, fitted and merged builds are what they are judged against; not in `--nurbs`):
a build where each curved face is judged by its own deviation (a corner out of the box of the mesh by more than one `f32::EPSILON` of the largest coordinate sends its faces back) and a second narrow build with the cap raised to what the first declares
(`chord_floor`; no torus whose tube crosses its own axis within `THIN_DEVIATIONS` of it, `deep_spindle`; the floor is remembered, `floor_found`), each kept when it has fewer faces and declares at most 1.01 times. 46 parts, medium: faces 193,758 -> 191,081
(CAD part 3 5275 -> 3810, CAD part 2 526 -> 443, CAD part 8 -478), declared deviation up nowhere, CPU of the seven +0.1% to +5.1%, median +0.14% (CAD part 28 +10.0%). In every build they gave -3,637 faces but model B +28.7%: the price of the rule is CAD part 18 -926 and model B -1,199 faces,
and the box guard keeps 409 faces that a looser rule on planes would give (the sphere of CAD part 35). Not kept, measured on 46 parts x 3 meshes: cone lines beyond `held_to` to the peel (`off_segments`) instead of the whole face: no effect, the cone reaches the line with 10 triangles
and `demote_units` sends it back; the narrow build against the wide and the second build on CAD part 2: the narrow wins by 560 faces.

The box guard keeps a face whose corner is out of the box of the mesh by a hair: in the own pass such a corner goes back to the box when that leaves it within the ceiling of the curved faces and the budget of the planes
(`attempt`), and the faces stay instead of going back. 46 parts, medium: -91 faces (CAD part 9 -66, CAD part 21 -19, CAD part 19 -6), coarse and fine none, valid and faithful, CPU of the seven unchanged. Not kept: the own
pass in every build (the `fork` of `settle` with `searches` off): medium -77, coarse -5, fine -93 faces (CAD part 17 -65, CAD part 36 -12 at the medium mesh), model B and CAD part 18 unchanged (72,130 and 1,669
faces, `align` took what the first variant took), and model A costs 9.8% more instructions (1.148 times the reference program against 1.046) and model B 2.7% more, for 77 faces of 184,000.

### The strips of tube along a short arc are tori (`thin`, 7 December)

A fillet of 0.25 to 0.5 mm along about 5 degrees of a ring of 7 to 20 mm (R/r 14 to 80) is a strip that no plain family fits: `strip_tori` fits its tube as a cylinder and the bend of its corners by a linear fit and then Levenberg-Marquardt in the numbers of the tube, and gives the torus. `fit::Pass::Strips` tries it last at each seed, never while a family waits for the neighbourhood to grow, and once more for what a round left, with a budget of its own (a tenth of `MAX_WORK`, counted apart), so that where no strip is found the search is the one without strips (test: a sector, a rounded box, a prism). `Solid::brep_all` builds again without them where one is no torus face of the result and keeps the file with them only where it has fewer faces and declares no more than fitting is let: of the 138 builds (46 parts, three meshes) 36 are made twice, 9 keep the strips, 7 go back (CAD part 18 fine 10,613 faces against 9,536, which would be +11.3%; CAD part 23 medium 33,703 against 32,926) and 20 give the same file; none in `--nurbs` (CAD part 19 +371 and CAD part 4 +6 faces against -46 in CAD part 15 and CAD part 9).
46 parts: medium -3,492 faces in 7 parts (CAD part 19 -1,562, CAD part 22 -1,006, CAD part 37 -610, CAD part 4 -279), coarse -1,482 (CAD part 19), fine -12,403 in 10 (CAD part 8 -5,260, CAD part 9 -2,250, CAD part 2 -2,107, CAD part 14 -1,703, CAD part 21 -760), no part up at any mesh, as valid in OpenCASCADE and as faithful as the reference's (the failures are the reference's); declared deviation up in two files (CAD part 19 coarse 0.00018 to 0.00117 mm, 1.2e-5 of the diagonal; CAD part 3 fine 0.00025 to 0.00026) and down in four; the 14 parts of the exactness check: joints over 1e-3 degrees 102 to 102, tangent joints over 1e-5 degrees 457 to 464 of 1,441 to 1,451 (the new tori bring new joints that are not exact: CAD part 4 +15). The price is the second build: the seven +6.2% at most (model A +3.0%) against the program of the same tip, the median of the 46 +2.7%, but 10 of them take 1.7 to 2.2 times the instructions (total 1.44 times, 1.48 with the extension of `align`); with the strips that no face of a finished search holds taken off the list (`keep_held_strips`) the files are the same (the 46 parts at the three meshes and in `--nurbs`, the dev half) and the total is 1.26 times at the medium mesh, where 5 parts are left above 1.5 times (CAD part 13 1.7, CAD part 4 2.0, CAD part 23 2.1, CAD part 22 2.1, CAD part 19 2.2), and 1.06 at the coarse mesh, where 14 parts took more than 1.5 times and none does; against the tip with `align` that is 0.85 and 0.67 of its instructions (CAD part 21, CAD part 38, CAD part 28, CAD part 27 and CAD part 37 at 0.52 to 0.53 at the medium mesh, none above 1.001, the median and the seven the same), the files that `align` extends included (CAD part 21, CAD part 38 and CAD part 37 at the medium mesh 0.52 to 0.53, CAD part 23, CAD part 19 and CAD part 36 the same), and at the fine mesh it spares nothing (1.0002).
Not kept: strips at every neighbourhood and no last-resort rule (CAD part 17 fine +39), only at the last seed size (-1,975, -1,551, -8,173 faces), only in the late look (-748, -943, -10,638; model A 2.04 times the instructions), both files always (model A 2 times), taking off the list the strips that no face of the search holds also where the search was cut short (CAD part 23 medium +777: those strips are what makes the guard build again), strips in `--nurbs`.

### Cylinders that go all the way round beside a fillet, the pieces that a curved region gives back, and curves that cross (`align`, 6 December)

A cylinder that goes all the way round (the wall of a hole, a pin) beside a torus, a cone or another cylinder on its axis was taken apart by `fit::drop_closed_beside_others`, because `brep` starts the
circles of every surface on one line at one azimuth and the seam of the wall crossed the loops of its neighbours (a torus round the mouth of a hole came back as its thousands of facets). It stays now
when its outline is one piece with no pinch (`settle`); the start of the circles is turned to the azimuth that leaves the most triangles in faces whose loops all have a vertex there (`seam_turns`),
the seam runs between the nearest vertices on its line (`seam_ends`), and for a line with a cone every loop starts at a vertex exactly on the half plane of the seam (`exact_turns`, `Attempt::Exact`:
OpenCASCADE gives no triangles to a cone whose seam leans by 1.5e-7 radians at the deflection of the fidelity check; a cylinder or a torus is meshed at any lean).

Apart from it, a curved region in several pieces that no edge joins gives back only the pieces smaller than the largest when that one is valid alone (`minor_pieces`, as the peel does).

Two curves of a flat loop that cross (the thin neck of a cone: corpus corpus part 3 had a plane of 0.0104 mm2 that OpenCASCADE repairs into a figure of eight) are no outline for the flat face (`chords_cross`, the points
along every edge sorted along the longest axis of the loop), but the face is not given back in the first round and not at any price: `attempt` builds it and lists it (`Attempt::Done`), and `settle` gives its
triangles back at the end of the rounds, after the budget of the chords and the thin faces, and keeps that build only where the file declares no more than before and has no more faces than the triangles that
went back add (rounds that run out give all of them; the rule of the second narrow build and of `made_exact`, no new threshold). Two files of the held-out half showed what the first round does. Corpus part 12
(a sleeve for a Raspberry Pi): a spline of 148 chords overshoots by 8 mm between a chord of 31 mm and chords of 0.11 mm and crosses a line of the loop of a plane of 274 triangles; the budget of the chords gives
that curve back, the loop is clear and the plane stays (145 faces declaring 1.08e-3 mm in both modes), where the plane that went back in the first round ended with 372 faces (223 in `--nurbs`) and 148 loose
triangles. Corpus part 13 (a pot): 40 slivers of two triangles between a cone and a plane have an arch of the two that comes out through their far side; the file is not valid for OpenCASCADE with them (the face that
is not is the cone, of 53 edges) and was not before, but giving them back leaves the chords of the cone off its surface and the file declares 1.97 mm for 7.1e-5 (942 faces for 845; the limit of the file is
5.2e-2 mm), so they stay. Of the 170 files of the dev half and the 46 parts at three meshes, six are not what the same build without the check makes: corpus part 3 (valid, and not without the check; 3,713 to 3,717
faces) and five at the fine mesh (+1 to +4 faces, valid before and after, declaring what they declared); `place_edges` is the same with and without it. The test is a rectangle of two triangles beside a cone
whose conic comes out through its far side.

The three commits (`minor_pieces` and the crossing, the closed cylinders, this note) on `sw-dev` with `thin` and `heaps` of 6 December, the 46 parts: faces 187,448 to 184,309 at the medium mesh (-1.7%), 75,946 to
74,893 at the coarse (-1.4%), 675,896 to 672,043 at the fine (45 parts, -0.6%); the 170 files (the 46 parts at three meshes and the dev half) are valid for OpenCASCADE, two were not before (CAD part 4 at the
coarse mesh, CAD part 24 at the fine); the places of `place_edges` with excess 252 to 239 (hi 173 to 159, the sum of excess 3,969 to 3,594: CAD part 29 hi 11 to 2, CAD part 32 2 to 0, CAD part 4
7 to 4; one place goes up, CAD part 10 12 to 13 with hi the same); the dev half of the corpus in both modes has no model up by 5% (median 1.000, mean 0.961 and 0.992 against the evening baselines)
and no line is worse than them.

Costs: instructions of the seven of the CPU gate against `sw-dev`: 1.003 model E, 1.302 model B (1.26 against the one of 4 December: the search with fitting, which the reference computes and throws away for it, is
kept for 70 faces of 73,565 there: five builds for three, and it declares 0.0143 mm for 0.0027, 2.3e-4 of the diagonal; without the fit 1.004 times), 1.000 model F, 1.016 model A, 1.067 CAD part 2 (the loops of curves
that the check looks at), 1.000 and 0.842 the two `--nurbs`; the restart of the crossing costs none (1.000 on all seven against the face given back in the first round, CAD part 2 0.993); model A goes from 791 to 746 faces
in the default mode and from 434 to 448 in `--nurbs` (the pieces given back are heaps that the B-spline patch of the whole region took as one); CAD part 18 at the coarse mesh is 1.1e-3 under the volume of its mesh
(limit 1e-3, 7.1e-4 before: its bore, a 38-gon, is a cylinder whose circle is 0.46% larger, 6.8 mm3 of 21,864); CAD part 4 has more excess where a cylinder meets the torus round it (sum 164 to 197: the curve is a
65-point polyline because `circle_segment` refuses it, the height spread being 3.9e-2 mm against 2.8e-3).

Second night (`align`, 6-7 December). The pieces of one surface that fitting found apart are made one only up to 60,000 triangles (`MERGE_PASS_LIMIT`): above that it is one more build and one more made exact for 50 faces
of 72,130, and model B goes from 1.243 to 0.991 times the instructions of the `sw-dev` of the morning of 6 December; of the 170 files in both modes only it and CAD part 17 at the fine mesh (952 to 954 faces,
`--nurbs` 509 to 511) change, valid and passing the fidelity check. Skipping only the `made_exact` of the file without the merge is not neutral: exactness raises the largest distance (model B 3.2e-4 to 9.9e-3 mm) and with it the choice.
Kept as they are: the 13th place of CAD part 10 (the merge joins 11 curved faces, 135 to 124, but adds two flat ones, 1,182 faces against 1,180, so `exactly` keeps the file without it; counting the faces
by the units they hold changed three files and made the meter call CAD part 10 WORSE); CAD part 18's volume at the coarse mesh is the chord error of the mesh (mesh 21,864.4 mm3, CAD 21,841.3, ours 21,840.9); model A
`--nurbs` (434 to 448): giving whole regions back there brings it to 434 but costs +1,271 faces over the 46 parts at the medium mesh (CAD part 19 +1,509) and +573 at the fine. Of the 14 closed cylinders still given back
(46 parts, medium mesh) 12 are CAD part 23's, whose search with fitting runs out of work (30,000,000 evaluations) before half its seeds and is dropped whole; one is CAD part 21's, one CAD part 8's bore (cut
every 3 mm by thin layers). It is the budget of the search and not the alignment: 11 of the 170 files are cut off, and with 4 times the budget the 46 parts have 184,309 to 173,696 faces at the medium mesh and 672,043 to
601,987 at the fine, at 1.5 to 7.5 times the instructions on the files that gain and 1.6 to 2.2 on model E, model F and model B, which gain nothing. The free branch of `settle` is tested by a rectangle beside a cone whose
conic crosses its far side, at four scales and angles: it goes back where the file declares no more than the noise.

Third night (`align`, 7 December). A search with fitting that is `sparse` (under a quarter of its seeds at half of its work, one look per seed afterwards) and runs out of work after half of its seeds or more is
given 4 times the work, once (`EXTENSION`: the six such files are through all their seeds in at most twice the work), and its file is kept only against the one without (`extension_pays`): 5% fewer faces, no vertex
over 3e-4 of the size and no more declared uncertainty. Never in `--nurbs` (never sparse) nor in a search that was dropped (model B: 3.6 times for 26% fewer faces, and nothing tells it from the files that would
gain). The work is judged once (`EXTENSION_YIELD`), at the end of its first quarter or of the round if that is sooner: where the surfaces found since the cut take fewer than three quarters of the triangles per unit
of work of the work before it, they are given back and the file is not built twice (0.00 to 0.47 in CAD part 21, CAD part 23, CAD part 37 and CAD part 38, which gain nothing; 1.84 in CAD part 19, sent back for what it declares; 4.09
in CAD part 36). Of the 170 files one changes in the default mode, none in `--nurbs`: CAD part 36 at the fine mesh, 35,831 to 28,958 faces (-1.06% of the 46 parts at the fine mesh; chains as long as the
CAD's 48 to 53 places; corners off by a micron 2.3% to 5.0%). Instructions: the seven 1.000; CAD part 21 fine 1.11, CAD part 37 1.13, CAD part 38 1.17 and CAD part 23 1.13 at the medium mesh, for nothing, and built once; CAD part 19 fine
2.5 for nothing (it finds as much as CAD part 36, is built twice and is sent back for what it declares); CAD part 36 4.75, for its faces. Without the condition on the declaration CAD part 19 (26,716 to
14,232 faces) and CAD part 21 (53,662 to 40,966) change too, declare 1.8 times more, and CAD part 21 fails fidelity (two cones 1.3e-2 mm off the mesh). Tried and left: a factor of 2 (2.2 to 4.2 times, 29,912 faces).

Not done: closed cylinders are still given back (14 of the 46 parts at the medium mesh, above).

Next day (`align2`, 9 December). On `sw-dev` (46 parts, medium mesh) no cause of curved regions given back is a lever alone: a corner beyond the boundary limit 132 regions (4,565 triangles; 15 with the K35 package), loops
of no valid shape 183 (4,249), `thin` 167 (3,279; 238 and 5,956 with K35), no outline 19 (1,675). Two changes: a wall that goes all round with no vertex at its seam line gets one on an arc of its circle (`seam_cuts`,
`cut_arc`: CAD part 21 19,888 to 19,756 faces) and a curved patch of an outline and holes is one face (`outline_and_holes`: CAD part 8 3,008 to 2,136), not under `--nurbs`, where `settle` counts a face per loose triangle (CAD part 3 600
to 665 with K35, whose CAD part 15 gain is given up). Coarse, fine and `--nurbs` files of `sw-dev` do not change, CPU 1.000; the two edges worse in CAD part 8 are arcs cut 4 mm from where the CAD cuts them.

The width limit of `thin` (64 deviations) at 48, 40, 32, 16 and 8 (a proto, not delivered) keeps 21 fewer, 2, 17, 243 and 259 more curved faces (from 16 down the bed's) and at 16 5,907 fewer faces in 13 parts, all
valid, but no expected failure of `place_meter` moves (9.8 of 77 at 64, 32, 16 and 8; with K35 19.1 to 19.7 at 16, 6 places worse for 2 better), the file declares more from 48 (CAD part 13 7.6e-5 to 1.2e-4 mm,
CAD part 18 x1.04; at 16 six of 13 parts) and the bed fails the fidelity check at 16 (surface 1.02): a narrower strip is not told from its facets within what the file declares, and 64 stays.

### The circle where a torus is tangent to a cylinder, and the slack of the made exact (`joints`, 7 December)

A torus whose tube goes on as the wall of a cylinder (or lies on a flat face) touches it along a circle that the surfaces give exactly (`contact_hoops`, `tangent_ring`), but the corners of its chain wander over a band (a corner a lateral x
from a ring of double root is only x^2/2r off the surface), so `circle_segment` (8 times the tolerance, 2.8e-3 mm, where the corners on the circle of CAD part 4 spread 3.9e-2) gave the circle up for a polyline of 65 chords. `Regions::bands`,
the first of the five variants of `made_exact`, takes the ring from the surfaces where every corner of the chain is within the limit of both, and `on_contact_ring` puts the corner on it. The exact build is kept where it declares no more than a
twentieth over the plain one (`SLACK`, was 1%: one chord of a small cylinder made CAD part 4 declare 2.8% more and the file was written plain; a tolerance more, tried first, kept files that declare far less than one, corpus corpus part 14 1.7e-5 to 1.7e-4 mm).

On the 14 parts the tangent joints over 1e-5 degrees go 861 to 546, those over 1e-3 degrees 114 to 99, the corners off by a micron 9.592% to 8.651% (46 parts: 1,919 to 1,610, 496 to 481, 3.614% to 3.498%); CAD part 4's sum of excess in `place_edges` 197 to 10; the declared
uncertainty goes up on two files only (CAD part 4 x1.028, CAD part 39 at the coarse mesh x1.019); CPU of the seven on top of `align` 1.000 to 1.001. No gain: reaching twice as far for torus contacts (546 to 556 tangents), a hoop for
the tube of a pipe bend (10 polylines of CAD part 2 become circles, tangents 546 to 547, six sliver cones, 420 to 426 faces); what is left are chord sags of curves that cross at 0.1 to 1 degree (CAD part 3 plane-torus 118, torus-torus 66, cylinder-cylinder 63).

### Where the two lines of contact miss each other at a corner of four faces (`joints`, 7 December)

At a corner where a cone and a cylinder that end against one another each touch a flat face along a line, the two lines meet in the design and in the file miss each other by a micron or less (the fit of the corners of a cone is rank five), so the
corner sits on one line and a hair across the other and the edge along that one is 1e-3 to 0.1 degree off tangent at that end, where Press/Pull of a face beside it fails from 1e-5. `contact::meet_lines`, in all five variants of `made_exact`, slides
the surfaces against one another (a flat face along its normal, a cylinder across its axis, a cone by its apex: the least slide, linear in them) so that every contact stays exact and the gaps that can close together do; the worst gap that the others
leave no room for is given up (at most 16) and a group of more than 400 rows is left as it is. Nothing turns or changes its radius, and a surface beside a torus, a sphere or a free-form wall, a flat face or a cylinder with a short decimal (designed
as it is) and any slide beyond `limit` stay as they are. A gap closed already is a row that stays closed (`Need::Keep`): without it the slides opened it again.

On the 46 parts at the medium mesh the tangent joints over 1e-5 degrees go 1,647 to 1,345 (the 14 parts 553 to 457), the joints over 1e-3 degrees 485 to 483 and `chain_short` (the faces whose tangent chain lacks a face of the original's: 30 failures
of 76 against 0 of 54 in round 7) 1,568 to 1,488; the 42 of 173 jobs that change keep their faces, edges and vertices, the declared uncertainty goes up in four cases (file and mesh) by 1.2e-5 of its value at most and down in seven, the CPU of the
seven is 0.999 to 1.037. `exp_faces` goes 57.20% to 56.90% only because 155 faces pass from Xs with a blend (rate 0.63 of 322 tests) to S with a blend (0.51 of 70): a difference of the table, no mechanism known.

No gain: sliding the radii too or freeing the designed faces (1,324 and 1,325 against 1,326, on the first base). Left, of the 2,353 cylinder-plane and cone-plane edges with a joint of 1e-5 to 1 degree: 1,920 cross at 0.05 degree or more (no tangent
contact to make exact: CAD part 19 778, the two bed parts 326), 282 are within 0.05 degree and 1e-3 mm of one (they need a turn), 151 touch with the corners off or are farther.

## The 201 faces that sit beside a joint a hundredth of a degree off (class Xb)

Press/Pull of a flat or cylindrical face of 4 mm2 or more beside a curved one works 73% of the time where the worst joint of the face is under a hundredth of a
degree (class Xs) and 12% from there up (class Xb; `class_shares.py`, `xcount.py`). At the medium mesh of the 46 parts, before the cylinders made tangent together (the list above), 201 faces were
Xb, from 103 joints; the surfaces of the worst joint were plane-plane 57, cylinder-plane 41, plane-torus 39, cylinder-cylinder 34, extrusion-plane 14, cone-plane 5,
plane-sphere 4, cylinder-torus 4 and cylinder-sphere 3. By cause, measured from the area of the faces, the original STEP at the middle of each joint and the numbers of the surfaces:

- **Crumbs, strips and facets, 114 faces (57%)**: a face under 0.05 mm2 or thinner than 0.1 mm, or with no twin in the original: chains of flat strips of 0.01 to 0.05 mm between a
  plane and its fillet that neither a cylinder nor a torus takes (CAD part 17 14 and CAD part 10 22, each from ONE strip), rings of facets around a torus
  (CAD part 19 20), cylinders and spheres of a few triangles (17). This is recognition and not exactness.
- **Two cylinders left a hairline apart, 33 (16%)**: the cylinder-cylinder joints that `tangent_cylinders` leaves 0.05 tolerances from the tangent place, which also lost the flat faces that
  `tangent_planes` had made tangent to the first cylinder.
- **Not exact in ours and exact in the original, other pairs, 34 (17%)**: cylinder-plane with an axis 0.003 to 0.005 degrees off square to the plane and a fit at 1e-3 (18), tori where the original has cones (8), and a few more.
- **The original is not tangent, 14 (7%)**: extrusion against plane, 0.08 to 3.1 degrees in the original file itself.
- **The first edge the two faces share is a chord of 0.1 mm, 6 (3%)**: the measure puts the joint there.

None is born after the exact stage: `made_exact` runs and keeps the exact result in 23 of the 25 parts that have Xb (CAD part 8 and CAD part 35 refuse it: 10 Xb, and 34 more faces or 45%
more declared uncertainty; forced, 9 Xb go to 7), and what fitting and the join of pieces find goes through it (it falls back to the plain faces in 5 of the 138 truth meshes, 2 of the 35 dev models and none of the seven).
The cause that `giveback` named, strips of a cylinder with a wrong radius and a tilted axis, is not the exact stage either.

With the cylinders made tangent together Xb go from 201 to 164 (cylinder-cylinder 34 to 1, cylinder-plane 41 to 34), S from 1,713 to 1,777 and the expected share from 56.0% to 56.9%. Of the 164 left, 46 are crumbs
under 0.05 mm2, 32 have an original that is not tangent or has no joint there, about 50 are thin strips and faces of the fit that nothing takes, 6 end in a chord and about thirty are exactness (an axis 0.003 degrees off
square, cone against cone, a torus that stands for a cone). Between 1e-5 and 0.01 degrees (Xs, 73%) there are 278 faces, 191 of them cone-plane, 36 cylinder-torus, 20 cylinder-plane, 17 cone-cone and 14 of other pairs: the corners of the chamfers (see the limits).

What the class hides (rounds 4 to 6: 1,227 of our faces and 1,468 of our edges in 17 parts; intervals at 95%). The class is mostly a proxy for what is around the face. A face with at most one joint
tangent to a neighbour works 456 of 458 times whatever its exactness; with two or more and a cone, torus, sphere or free-form face within two faces (a blend corner, which every X face is) S works 51% [40-63]
(35 faces), Xs 63% [58-68] (161) and Xb 14% [9-20] (77), the original files 65%, 69% and 33%: under a hundredth of a degree exactness gains nothing measurable, and 0.01 degrees is the cliff (inside Xb, a joint of 0.01 to 0.1
degrees works 23% [15-34], of 0.1 to 1 degrees 14% [8-23]). A cylinder with 0 to 4 flat neighbours works 62% [58-66] (270 faces), with 5 to 19 only 9% [5-14] (70), whole or not (one that covers under 90% of its surface
in the original, 4%: 2 of 54), so the fan-out of flat faces around a curved one is what to minimise. A chamfer of 0.2 mm on a straight edge that is a piece of a chord chain works 47% [36-58] beside an F face, against
94% [90-97] on a true straight edge (a fillet of 1 mm 38% against 79%): writing the chords as curves is worth it for edges, and adds nothing for Press/Pull. The chamfer of 1 mm tells nothing (it fails on geometry, in both
files), and 0.2, 0.05 and the fillet of 0.2 agree 94 to 97% of the time. `kit_targets.py census --strata` draws the faces for the probe by class and by structure and writes them as its targets (`"targets"` in `config.json`);
`kit_targets.py OLD NEW ORIGINAL` the places that a change of the program touched.

Tried, and not in the program:

- **Turning the axis of a cylinder onto the direction square to the flat face beside it**, in a window taken from the data (where the corners stay within their budget: the way out that the section on faces found beyond one share left open).
  It turns the strips of fillets and breaks the rings on the end planes: S 1,775 to 1,731 over the 46 parts (CAD part 4 42 to 13, CAD part 2 43 to 24), worse.
- **Absorbing the flat regions of two triangles or fewer beside a curved face in it, as chords, along a chain** (a prototype of `absorb_facets`): without fitting it takes 2 to 28 triangles in 6 parts of 46, with fitting
  740 (CAD part 17), 1,778 (CAD part 9) and 390 (CAD part 8), but `brep` already has those facets inside the curved face; the faces of the files fall by 61 in 5 parts and rise by 92 in 3, +31 over 226,887. No gain.
- **A rule for the strips that make the Xb.** They are not strips between a plane and a fillet that nobody takes, as it looked, but faces of the fit that the budget sends back, or faces that no search finds. CAD part 10 (22 faces from one joint):
  six free triangles in the ordinary search; the fit puts them in a cylinder of radius 11 of 410 triangles that `brep::attempt` sends back to triangles in the first round with 24 other faces of the fit, because its chord is at
  7 to 8.5e-3 against a budget of 6.65e-3 (1.0 to 1.3 times: the budget of `giveback`, the gain that one would give up). CAD part 17 (14): fragments of the fit (13 and 21 triangles) are sent back for chords at 0.66 against a limit of
  0.017 (a sag of 0.59: really out); the cylinder that joins them (68 triangles, 51 faces fewer) is refused by the gate of the join (declared 6.0e-3 against 2.8e-3), and with the floor `chord_base` it passes and changes one file of 46
  (2,139 to 2,088 faces, the same classes). CAD part 19 (20): a ring of facets around a torus that do not enter at 40 tolerances (38 faces fewer). No general rule passes the gate, so there is no change for them.
- **Looser limits for the tangent joints that stay off** (the 14 parts, tangent edges over 1e-5 degrees, 270 before): the turn that `regular::align` allows from one tolerance to three +120; the gap that makes two surfaces tangent doubled +0 (CAD part 14 1,263 to 1,561 faces, CAD part 4 3 to 53 where `tangent_planes` alone is doubled);
  the corners allowed a gap more from their surface +2; the ring window four times wider -2; the radius of a fillet fitted again with the axis tangent to both walls +97. The cones made tangent by the larger allowance (18 to 4 not tangent) have corners that are not on their lines of contact: 2 to 15 exact but off.
- **A fillet between two flat faces has its axis turned to the line where they meet (`brep::squared_to_flats`, exact build only)** where the walls are not parallel (a sine of a half or more), the cylinder is within the gap that they allow (two tolerances, or how far its own corners are from it) and square to both within 5e-3 radians: the walls carry far more triangles, and in CAD part 10 their normals are within 2e-4 degrees of the original's while the fitted axes are 0.003 to 0.006 off. Kept if the mean square distance of its corners does not rise by more than 5%. 14 parts: tangent edges over 1e-5 degrees 270 to 257, over a hundredth (class Xb) 120 to 105, joints over a thousandth 84 to 79, faces and declared uncertainty the same (2 parts change); 46 parts at the medium mesh S +4, Xs -5, Xb +1, expected Press/Pull 53.95% to 53.94%.
  It heals about 1 or 2 of the 64 faces that fail with us where the original works, because their chains are cut by strips of curved faces that nothing recognised; and a cone that touches a turned cylinder follows its axis and can lose a joint that was exact (a large plane of CAD part 10 goes from Xs to Xb): a guard for it needs the joints after `make_tangent`, and refusing the cylinders that touch a curved face leaves no gain.
- **Touching up two faces so that the joint between them is exact (a generic solve in `contact.rs`, measured on 30 November and not taken).** The 14 parts have 284 tangent edges over 1e-5 degrees (`sw-dev` 257): 110 from 1e-5 to 1e-3 degrees, 46 to 0.01, 46 to 0.1 and 82 to 1; over 1e-3 degrees 174 (153), cylinder-plane 54, cylinder-torus 47, cylinder-cylinder 25, cone-plane 24, plane-torus 10.
  The least move of one face that makes a joint exact is a shift along its normal of alpha^2 r / 2 (and the turn of its axis), not angle times width (a hundred to a thousand times as much): for the 174 it is under one tolerance in 46%, under the boundary limit in 77% and under a quarter of the declared uncertainty in 78% (46 parts: 641 joints over 1e-3, 54% under the limit). The cost is not what stops it: the CAD original is tangent where ours is for 76% on the 14 parts (133 of 174) and 49% on the 46 (317 of 641), and from 0.1 to 1 degree 265 of 481 are real edges of the original (cylinder against cylinder, 14 of 63 tangent), which the program cannot tell from the others without it.
  A solve of the numbers of every surface of a chain at once (tangent to its neighbours and to the flat faces, held to its own corners, no face farther from them than the file already has vertices from its result, and the boundary limit) leaves 287 tangent edges over 1e-5 degrees with its guards and 301 to 347 without: 0 to 9 joints repaired and 3 to 65 broken. Half of the chains do not converge (the neighbours are not tangent to one another: it is the consistency of the constraints, not the drift along a chain), a third of the joints cannot be judged (one mesh edge between their regions, or no curvature across them), and `made_exact` goes back to the plain build where a face more appears. Of the 166 joints over 1e-3 degrees with analytic surfaces 34 have surfaces that are tangent to 1e-9 mm already and mostly an edge of two poles whose corners, of 6 to 14 faces, lie off the line of contact (median 1.8e-4 mm); taking the corner onto the line by up to twice the limit of `place_on` repairs 1 and breaks 95. The 110 joints under 1e-3 degrees are gaps of 1e-12 mm: computed numbers written with 15 decimals change none (+1.4% bytes).
- **What stops the 319 class-X faces of the 14 parts from being S, by cause of the joint (6 December; S 502 of 999).** 187 of them would be S if every cause of ours were removed, but of the 160 Xb only 45; 115 are out of reach: 68 beside a joint that the CAD does not have tangent and an edge that is not tangent along its length, 36 with only the second (facets), 11 with only the first (CAD part 10 64, CAD part 4 13, CAD part 2 12, CAD part 27 8, CAD part 15 8, CAD part 14 6, others 4). The 383 plane-torus joints of CAD part 4 are one correct torus (R 2.1, r 0.4, as in the CAD) with about 60 facet planes whose edges are up to 2 degrees off tangent along their length. Of the 397 edges over 1e-5 degrees that were decomposed: corners with two or more exact lines that miss each other by 1e-6 to 6e-6 mm 126, exactly one exact line at the corner 92, none 25, surfaces not tangent 54, a joint that the CAD does not have tangent 100. **Not done: the skew lines** (93 faces, 19.8 expected successes by themselves): a cone tangent to two flat faces has no freedom to close both misses (up to 4e-5 mm before the refit), it takes one solve of all the surfaces of a corner; weighting the corners in the refit worsened or did nothing, and writing every digit of the computed corners (not the writer) moves 136 to 131 joints and 393 to 391 tangent edges.
- **Cones and tori refitted among their own corners (`fit_corners`, `fit_torus`), the root of a rounding taken as zero (`contact::root`) and a corner put on its line of contact where the data cannot tell it from one in the band of the double root (`across_the_band`; `made_exact` builds with it first and again without it where the corners that moved raise what the file declares, as on the fine mesh of CAD part 10, where the limit is 6e-3 mm).** The refit: joints over 1e-3 degrees 147 to 136, tangent over 1e-5 degrees 430 to 391, S 497 to 502, X 324 to 319. A torus made exactly tangent to a flat face leaves 4e-12 in `r^2 - h^2` and its root is a ring 2e-6 mm too wide, a thousandth of a degree at the joint: CAD part 40 went from S 29 to 14 with the refit and to 49 with `root`. The band: 136 to 127 and 391 to 369, `chain_map` joints bent over 0.1 degrees 767 to 755 (chains the same), no face freed (73 of the 92 stay: the vertex is already on its line, and the pair of the joint in the decimated meshes of CAD part 2 is a few tolerances off tangent, so it has none); with no slide limit, no guard on the others and tori and spheres in it the band rule made 287 joints.
- **Not done: the exact circle of the cylinder-torus pairs of CAD part 4 (252 joint edges of 1e-6 to 5e-4 degrees, polylines of 65 points where the radius of the cylinder is R + r to the rounding of the numbers).** Corners put on the circle of contact (a torus on a flat face or on a cylinder about its axis, and the tangent point of a line and a circle), with a test, left the part at 342 tangent joints (716 on the 14 parts with the five deliveries): the corners of the chain lie in the band of the double root (heights of 0.039 mm, `sqrt(2 r limit)`) and `circle_segment` refuses a chain whose corners are farther than 2.8e-3 mm from one circle. Missing: `fit_torus` making the torus coaxial with the cylinder to 1e-11, the band rule for circles and `circle_segment` taking the corners of a chain in the band where `ring` gives the circle; about half a day.

## Why the other faces fail where the original works (round 7: the tangent chain)

Of the 64 faces that work in the CAD original and fail in our file (round 7: 385 pairs, Press/Pull of 0.1 mm at the same place of both), 27 are Xb and 37 are in the strata that carry no bad joint within two faces (S-blend 6, Xs 4, near 9, plane by curved 8, curved 5-19 6, Fa 4).
They are not noise. Measured on the 199 faces of those strata where the original works, with the *tangent chain* of a face (the faces joined to it by joints under 1e-5 degrees, which the kernel moves together) taken in both files: where no face of the original's chain is missing from ours **0 of 54 fail**; a face that has no chain in the original 7 of 69 (10%); where faces of the chain are missing 30 of 76 (39%), 24 of 51 with joints a hair off tangent (1e-5 to 1 degree) in our chain and 6 of 25 where it is cut at joints of 1 degree or more.
By cause (37 faces, 26 distinct chains):

- **A joint a hair off tangent in the chain, the original exact there: 24 faces, 13 chains.** 16 with a joint of 0.01-1 degrees (CAD part 14: a chain of 91 faces against 156 in the original, 59 almost tangent joints, a sphere or torus against a plane at 0.34 degrees; seven faces of the stratum list are this one chain), 8 with only 1e-5 to 0.01 degrees (cylinder against plane 4e-5 to 3e-4, cone against plane 1e-3). The nearest such joint is a joint of the face itself for 11, one face away for 5, two to four for 8; among the faces with such a chain the failing ones have it at the median 1 face away, those that work 3. The classes of `fusion_classes.py` look two faces away and file these as S-blend (4 of 6), Xs (3 of 4), near or curved 5-19.
- **The chain is cut at joints of 1 degree or more: 6 faces** (the neighbour is a facet of a curved face that is not recognised: a chain of 3 faces against 36).
- **No chain: 7 faces**, 4 planes with a fringe of facets round them (54 facets of two cylinders of 4 mm2) and 3 that are a piece of the original's face (a cylinder of 4.6 of 60.5 mm2).

Behind the last two groups stand curved faces that no search found (8 to 782 flat faces each) or that are held at 80-91% with the rest loose (a cylinder of radius 1.6 and 116.6 mm2: ours 103.8 and ten flat pieces); the four Fa faces are pieces of one bore, 822 mm2 in 155 flat faces.
The joints are only part of it. Reading the chains of all 64 faces (Xb too) for what lies in them: only joints that are off (each with a whole face behind it) 6 faces; such joints and also facets or strips of a curved face that was not recognised 26 (20 of them with a joint of 0.01 degrees or more); only facets and strips 13; no almost tangent joint (the chain is cut at 1 degree or more, or the original has none) 19.
A chain with both fails 26 of 43, one with off joints alone works 32 of 38: making the joints exact cures at most about 6 of the 64 (an ESTIMATE) and the rest is recognition that stops short. No small, general change is known for it (see the patches that were parked).
`fusion_metrics.py` counts the faces whose chain lacks a face of the original's chain (`chain_short`, below): the measure of this without Fusion.

## Judging a change without Fusion (`fusion_metrics.py`)

Fusion gives an hour for each round, so a change of recognition or of writing is judged by what rounds 4 to 6 showed to predict a failure, measured on the file and its original:
`scripts/fusion_metrics.py OURS.step ORIGINAL.step ...` (per file and in total; `--json`, `--jobs`) and `--compare OLD_DIR NEW_DIR --originals DIR` (every metric before and after, and the
parts that changed). It counts, over the flat and cylindrical faces of 4 mm2 or more (the probe's faces) and the curved faces of the same size:

- **Class and structure**: S, Xs, Xb and F as in `class_shares.py`; of them the *blend* corners (2 or more joints tangent to a neighbour, under 1 degree, and a cone, torus, sphere or free-form face within two faces: the
  structure the kernel takes apart to move a face) and the faces by tangent joints (0-1, 2, 3 or more).
- **Fan-out and completeness**: cylinders, cones, tori and spheres by the flat faces that touch them (0-4, 5-19, 20 or more) and those with 30 or more edges; those whose area is under 0.9 of the original's face of the
  same kind at the same place (`partial`), the others with such a face (`whole`) and those with none (`unmatched`).
- **Tangent chain** (`chain_short`, and its share of the faces counted): the flat and cylindrical faces whose chain (the faces joined to it by joints under `fusion_classes.EXACT`, the limit of the classes: the faces that the kernel moves together)
  lacks a face of the chain of the original's face at the same place (the section above: where the original works, ours failed on 30 of 76 such faces and on 0 of 54 whose chain was whole). A face with no face of the original near it is not counted. A count, not an estimate: it should go down.
- **Chords**: straight edges that meet another straight edge and turn by 0.01 to 10 degrees (a curve written as chords; kitdata's rule, on which the rates below rest), the faces that have one, the edges that
  the probe chamfers (20 degrees or more) and the chords among them, and the true curves (circle, arc, ellipse, B-spline). Of the chords, the *fusible chains*: maximal runs of straight edges between the
  SAME two faces, with no third edge at the vertices between them and a turn of 0.01 to 10 degrees there (what one smooth edge can take the place of, as faces that differ cannot be merged), the edges in
  them, the runs that close on themselves (counted apart), and the sharp edges that are a single true edge now and if every chain became one edge.

It also gives an **expected share** of Press/Pull, of the 0.2 mm chamfer and of the 1 mm fillet: an ESTIMATE from the shares that the probe measured on our files (rounds 4 to 6, 17 parts, 95% intervals), not a
measurement, and it does not replace the paired tests when a change moves a dozen faces of class. A face takes the rate of its class (S without blend 97% [96-98], S blend 51% [40-63], Xs 63% [58-68], Xb 14% [9-20], F 20% [17-23]);
a cylinder with 5 to 19 flat faces around it, 9% [5-14], with 20 or more, 20% (2 of 10), if that is lower (the two overlap, so the lower is taken, not their product: on the 987 faces that the rates come from the class alone has a log-loss
of 0.408, this rule 0.407 and the fan-out for every cylinder 0.478, in sample). A sharp edge takes the rate of its kind: chamfer 0.2 mm 47% [36-58] on a chord and 94% [90-97] on any other, fillet 1 mm 38% [28-49] and 79% [72-84].
Sources and counts are in `RATES` of the script and in the JSON.

The 46 truth parts as the program leaves them (the three meshes of `truth_bench.py`; the fine one has 45 parts):

| | coarse | medium | fine |
|---|---|---|---|
| faces of 4 mm2 or more (flat and cylindrical) | 4,313 | 3,741 | 3,429 |
| S / Xs / Xb / F | 1,552 / 196 / 96 / 2,469 | 1,776 / 278 / 164 / 1,523 | 1,597 / 330 / 257 / 1,245 |
| blend corners | 594 | 921 | 1,085 |
| curved faces / with 5 or more flat faces around / with 30 or more edges | 900 / 66 / 1 | 1,160 / 188 / 56 | 1,187 / 239 / 157 |
| curved faces found for less than 0.9 of the original's | 34 | 28 | 71 |
| sharp edges that are chords | 39% | 79% | 82% |
| fusible chains / edges in them | 5 / 11 | 251 / 2,100 | 4,141 / 11,667 |
| sharp edges that are one true edge: now / if every chain became one edge | 17,546 / 17,547 | 8,640 / 8,706 | 11,048 / 11,453 |
| expected Press/Pull / chamfer 0.2 mm / fillet 1 mm | 46.1% / 75.5% / 62.9% | 53.9% / 56.9% / 46.6% | 54.8% / 55.5% / 45.4% |
| faces whose tangent chain lacks a face of the original's (`chain_short`) | 2,295 (53.2%) | 1,810 (48.4%) | 1,586 (46.3%) |

The chords are the straight edges of the facets of a curved face, so the finer the mesh the more of them; the expected shares of the edges are for comparing two versions at one mesh, not meshes with each other.
Of the 258,303 chord pieces at the medium mesh 245,304 (95%) lie between two flat faces: two planes share ONE straight edge, and every facet is another face, so no run of them is between the same two faces and
no edge can take their place without first merging the facets into the curved face they stand for (recognition). Merging edges reaches the 2,100 pieces in a fusible chain, 0.8% of the chords (cylinder against
plane 87 of 7,935, cone against plane 138 of 1,366, torus against torus 770 of 771, cylinder against cylinder 799 of 873): +66 single sharp edges of 8,640.

### Pieces per true face and the heaps of triangles (`fusion_pieces.py`, 4 December)

`scripts/fusion_pieces.py ORIGINAL.step OURS.step` (also `--kit DIR`, `--dir DIR --originals DIR`, `--json`, `--compare OLD.json NEW.json`: WORSE where `excess` or the heaps went up) puts each face of ours under the true face nearest to a point ON it (the centre of mass of a ring lies in its hole: the first version, `frag.py`, counted 154 broken cylinders where there are 99) and counts `excess` (pieces beyond the first of each true face) and the heaps (20 or more faces of 3 edges or fewer joined by edges). Medium mesh, program of 4 December: 46 parts, 202,734 faces on 6,543 true, 249 heaps hold 168,108 (83%); kit 14, 22,032 on 4,069, 96 heaps hold 10,944 (50%), pieces per true face: planes 1.0, cylinders 3.6, cones 2.0, tori 70, spheres 16, free 27. The heaps sit under SMALL true faces: the root of their area is 1.9-2.2% of the diagonal (median), the mesh's triangle edge 0.2-0.3%, so 8-11 facets across (median; p10 3); 92% of the faces in heaps of the 46 parts are under free-form faces, 13,500 under tori, cones, cylinders and spheres (the ones a fit could find). The six exact parts of `make_parts.py` give `excess` 0.
The 6 blocks of round 14 (3-12 minutes): the 4 edge blocks lie on a face with 22-47 triangle neighbours (planes of 194-268 mm2, 40-111 edges) within 0.54 edge lengths of a heap of 23 or more triangles; of the 909 edges tried 55 meet both conditions (all 4 hangs, 28 failures, 23 successes), the other 854 have no hang and 26% failures; the hangs of rounds 11 and 13 (same 194 mm2 plane; a 0.15 mm sliver beside a heap) are within 0.85 edge lengths of a heap too. Set after seeing the 4, so only a lead. CAD part 10 `--blends` pull is on one of five alike 6.5 mm2 triangles (the other four did not hang), the CAD part 25 `--planar` shell the largest file of the shell tests (7,352 faces, 2.6 times the next).
`CAD part 2 __ours` came back dirty because four 1 mm pulls (`pull+1`) on class Xb planes of 5-18 mm2, 1.8-6.7 mm from a heap of 23 triangles (the two others that failed so were 10 and 18 mm away and were restored), failed with ASM_REM_NO_SOLUTION and were not restored; the probe re-imports a part `max_reopens` = 3 times and the 4th stops it (117 tests of faces 30-58 not run): put `max_reopens` at 10 in the kit.
Without Fusion, from our STEP alone (round 14, 30 parts; the tables are in `scratch/meter/predictor/`): the worst tangent joint (under 1 degree) near the target predicts the failures better than the heaps (AUC 0.83 chamfer on the chain, 0.79 fillet, 0.76 pull; heap distance 0.5-0.65). For chamfer and fillet it is a proxy of faces left as flat facets: of the 407 edge targets with a joint off by 1e-3 degrees or more the worst joint is a sliver (edge under 1 mm or 5% of the chain) in 70%, plane-plane in 20%, and the targets whose only off joints are curved fail 0 of 15; for the pull it is exactness proper: faces whose only off joints are analytic curved ones fail 61% (pull+0.1) against 19% for clean ones, 15 of 15 far from fans. The shell is not predicted by tiny, loose, heaps or excess per part (17 files, 4 with successes), and 4 hangs are too few to predict.

## Faces that no search finds, what was tried and the leads

Where the curved faces that could still be found are lost, measured on the program of 27 November (instrumented build and traces, not kept): the 45 truth parts that have all
three meshes, 2,634 true cylinders, cones, spheres and tori (66,400 mm2), with the verdict of `truth_bench.py` at the coarse, medium and fine mesh and the stage where each triangle of
a true face ends in the search (the true face nearest to the middle of the triangle). **1,289 (49%, 34,800 mm2) are recovered at every mesh; 502 (19%, 9,800 mm2) only at the finest, a
limit of the information; 843 (32%, 21,800 mm2) are not recovered at the finest either, the defects** (676 at no mesh, 167 at a coarser one and not at the finest). All but 19 of the
defects have 32 triangles or more at the finest mesh: they are not faces too small to know. By class they are fillet cylinders 443 of 1,058, bores 99 of 358, fillet tori 99 of 227,
inner cones 61 of 433, feet of pegs 47 of 82; 480 of the 655 faces that a free-form edge bounds. At the finest mesh the defects end at (faces, mm2):

- **The seed is never reached** (357, 11,200): the work of the search is spent (30 million evaluations, or ten million with no find) before it gets to them; seven parts
  (CAD part 23 59 faces, CAD part 36, CAD part 38, CAD part 37, CAD part 21, CAD part 35, CAD part 19); 85 to 96% of the work goes to seeds that fail.
  Not a lack of work: with ten times the work 92 of the 285 faces of those parts that were never reached at the finest mesh are found and the rest fail at a later stage, and the seven parts
  recover 15 true faces more at the medium mesh (326 to 341) and 24 at the fine (293 to 317); the search that is dropped whole when it runs out (`cut_short`) and is kept instead recovers
  none more at the medium mesh and one at the fine.
- **The triangles that no seed reaches are free-form, and the cap is not the lever** (46 parts, medium mesh: 59,196 of the 185,316 loose triangles, 32%; 66,600 counted as the seeds left untried;
  instrumented copy, not kept). Five parts hold 92% (CAD part 23, CAD part 38, CAD part 37, CAD part 21, CAD part 36); under them the original has B-spline faces for 79% (four faces
  hold 65% of CAD part 23), analytic ones for 18% and flat ones for 3%. The search costs 3.1 to 4.6 thousand evaluations per loose triangle, so 30 million cover about seven thousand of them: 1, 8 and 12 of the
  46 parts hit the cap at the coarse, medium and fine mesh (4.7%, 36% and 62% of the loose triangles never reached). With ten times the work (or 5,000 per loose triangle, which ends every search) 0 to 1% of
  them end in a face (11% in CAD part 36) and 73 to 93% as "no family fits" (in CAD part 21 half in `settle`, which refuses the cylinders). At twice the work the faces of the 46 parts go from 226,887 to 224,821
  (minus 0.9%: CAD part 19 9,823 to 8,649, CAD part 36 13,499 to 12,681, no other part over 50), the declared uncertainty is the same, and the CPU is 1.5 to 2.0 times on seven of the eight parts that hit
  the cap (CAD part 19 1.2 times for 8,785 faces at a fourth more work); the seven at twice the work (stall too) cost model E 1.56, model B 1.28, model F 1.16, and at 5,000 per loose triangle 8.9, 4.3
  (73,908 to 64,650 faces, validity not checked) and 10.8. Keeping the search that runs out instead of dropping it gives nothing (the file with it has more faces, and is refused).
- **Found by fitting and not whole in the file** (183, 4,500): of the 254 defects that some found group covers at all, in the biggest group's way: pieces of one face in several
  groups 46 (2,700 mm2), covered under half 74, covered half to nine tenths 14, whole and then lost in `brep` 22, groups of another kind 86 (almost all a few triangles of a face that
  is mostly unreached), groups mostly of other faces 12. Of the neighbouring pieces that are four fifths one true face, 97% (2,800 pairs at the fine mesh, 850 at the medium, against 78 and 24 joined)
  are refused by `merge_fragments` because the fit of both leaves a corner off by more than the limit (1.1 to 7 limits, the median 3.7 at the fine mesh and 5.6 at the medium).
- **Taken before the fit, not recovered** (65, 2,400): the faces of the search without fitting (nine bores of 1,660 mm2: the bore with a window in its wall, the bores of CAD part 23
  that `brep` gives back) and the flat regions of more than six triangles inside a curved face.
- **No family fits** 45 (1,600 mm2), **`settle` refuses** 87 (560), **a fit that is not plausible or has too few units on it** 93 (1,200): at the medium mesh of the 118 faces whose seed
  `settle` refused, 75 have an interior corner off by three tolerances (the groups are not one surface: in 194 of the 232 cases over a fifth of the interior corners are off), 36 a corner beyond the limit,
  six go all round. The seeds are not what fails where the surface has a pure neighbourhood: of 4,155 fits of the right family on a seed of a true curved face that failed at the medium mesh 29% had a
  neighbourhood that is 90% that face, and on 13 of the faces nothing ever succeeded; 124 defects (1,030 mm2) have no neighbourhood over 60% pure (54 at the finest mesh).

What they weigh for Fusion (class F of `class_shares.py`, medium mesh, 1,523 flat and cylindrical faces of 4 mm2 and over that are a facet of a curved face of the original or beside one): 61% are
behind a defect, 14% behind a face that is only a limit of the information, 25% behind free-form faces. By the point that loses the face behind them: the seed never reached 305 (224 in CAD part 23), found and not whole 199 (134 on CAD part 10), no family fits 121, `settle` 98, `trim_ends` 74, the search without fitting 67, not plausible 37.
Seen from our own curved faces (the fan-out that the Fusion rounds tie the failures to): 715 of the 2,324 curved faces of the medium mesh have five flat neighbours or more (12,531 of them; 179 of 1,446 at
the coarse mesh, 1,762 of 4,336 with 30,137 at the fine) and 200 have thirty edges or more (4,601 flat neighbours); of those flat neighbours 51% are facets of curved faces of the original (85% of them of
defects), 39% are free-form and 10% are true flat faces; of the facets of curved faces, the true face behind them is found and not whole 31%, a family fits none of it 16%, taken before the fit 15%,
refused by `settle` 13%, a fit with too few units on it 9%, never reached 7%, peeled by `trim_ends` 5%, not plausible 2%. Our faces that cover under 90%
of a true face of their kind: 33, 54 and 61 at the three meshes.

What is left, in the order that these numbers give. The searches are not where the defects are: the work, the families, the seeds and the merge of the pieces were each measured above and none gives more than a
few faces. What `brep` and the guards of the file decide is: (1) a torus or a cone is a face only when its outline is one loop of distinct corners, and a group that fitting finds with a hole or a pinch goes back whole
(taking with it the units of the faces that the search finds beside it): a face with an inner loop, as STEP has it, would let the second opinion below stand; (2) the guards of the file are all or nothing (`max_distance` within a hundredth of the
file without the join, the declared uncertainty), so one piece that is a little off vetoes every merge of the file: the guard could be applied to each join on its own; (3) the parts that end at the limit of work
(free-form hulls) spend nine tenths of it on seeds that fail, and what they find at ten times the work is the same few faces: a rejection of a seed before its fits (the normals of the neighbourhood do not turn about one axis or two) would
reach more of them for the same work, but it was not tried.

**A fit that fails far off is dropped after its first fit** (`fit_family`, `FIRST_MEDIAN_LIMITS`, 6 December). The robust refits bring a median down by a factor of five at the most and a fit is kept at 60% of the corners within a limit, so a fit whose median corner is still over
five limits after the first fit is dropped: the sphere and the torus at 5, the cylinder at 8 and not in the small neighbourhood across the end of a surface (13 to 17 limits off, the corners of the next surface), the cone never (its first fit is the rough one); 99.9% of the winners of
the 46 truth parts were within 5. What the failing fits no longer spend goes to more seeds. Against the program of 6 December, coarse / medium / fine faces -200, -1,312, -383 (2, 5 and 3 parts, none up), places `hi` of the edge-excess predictor 190 to 177, CPU 0.96 at the median of the 46 (CAD part 19 1.16), the seven 0.89 to 1.01. The cost: the declared uncertainty of CAD part 35 0.0094 to 0.0116 mm and one part of the 14 less exact (vertices 736 to 681, corners off 159 to 165). The first design (all four at 5, the full schedule of the cone at 3) took 2,270 faces off
the medium mesh but put two coarse parts up and, with the extra reach, a model of the dev half failed its fidelity check through a needle face that `brep` made round one more flat cone: **needle faces bounded by B-spline edges (`brep`, `thin`) are an open defect with no owner.**
Out, with the numbers: giving the small winners last (a surface that grows by less than a fourth keeps its place for the end) took `hi` 177 to 169 alone, but on the integration the medium mesh rose by 222 faces (one part 590 to 1,894), the fine by 663, and `hi` fell only 159 to 156; choosing
the family by `settle` instead of the first that passes (257 of the 309 wrong winners on tori had no passing alternative, and free-form parts changed, +633 faces on one); `merge_fragments` of a cylinder on a torus (no effect). Left: the thin tori that no seed reaches, the fringe of tiny
groups that `settle` and `trim_ends` leave, and a bigger budget, which helps only parts that are not in the kit.

**A search that runs out of work is judged by the ground it went through, and one on course to be dropped spends its second half on that ground** (`seed_round`, `MIN_SEEDS_TRIED`, 7 December). In 3 of the 46 truth parts at the medium mesh (CAD part 37, CAD part 23, CAD part 38) the 30 million
evaluations ended with the search under half through its seeds and the whole search was dropped, as in the corpus hulls corpus part 15 and corpus part 16. The test was the place of the seed in the order, but a failed look shuts out the units round its seed and those are anywhere in the order, so it undercounted
(44%, 43% and 43% of the ground at the end of the work). Now the units that a surface took or that a failed look shut out are counted, and a search that has spent half its work with under a quarter of that ground is `sparse`: one look per seed at the first size, no second size, no rescue of the
cone, the whole neighbourhood of a failed look shut out (79%, 63% and 76% now). `--nurbs` keeps the old test: a heap is one patch there, and a search that takes part of it cuts the rest in pieces (the first version raised four models by 0.3% to 25%).
Against the program of 6 December the 46 parts lose 3,062 faces at the medium mesh (CAD part 37 -2,285, CAD part 23 -777; faces in heaps -577, tori pieces 25,467 to 22,417; `solid` refuses CAD part 38's result) and three parts more at the fine mesh (CAD part 21, CAD part 36, CAD part 19; 45 parts), none up; coarse mesh, kit, `hi`, chains and exactness the same; the dev corpus loses 9.8% (corpus part 15: 115 cylinders and 119 cones now) and 14% (corpus part 16: 146 and 7), and corpus part 16 declares 2.3e-4 of its diagonal where it declared 4.5e-6. The cost: CPU of the seven 1.00 (model B
0.97) but +16% on CAD part 23, -4% on CAD part 37, +65% and +40% on the two hulls (the faces that are kept go through the later stages); what only the second look takes (twelve units inside one surface where twenty-four are not) is not found in the second half (a box of strips of four
facets beside an oval wall: nothing kept at a ninth of the work where the old test kept five surfaces; on no real file).
Out, with the faces of the 8 parts that run out of work at the medium mesh (144,179): seeds beside a winner first +1,163; the seeds with many failures round them last -2,843 to +1,563 with two parts up; every failure shutting out 24 units in every search -4,597 on the 46 with 16 parts up;
interleaving or shallow seeds first +3,516 and +5,547; the exit of the cone at 5 limits -825 (the cone winners reach 4.78); three times the work -9,966 (CAD part 19 9,014 to 5,556), which the CPU of model B does not leave (see `MAX_WORK`).

Tried, and not in the program:

- **A surface that goes all the way round its axis, found by fitting unless it is the whole of its shell** (`fit::settle` without its refusal of a
  turn of more than 0.92 of a round: the march has had its turn before and what it took is not offered to a seed, so what is left of such a surface is
  one that the march could not find, a bore whose ends are cut by something that is no circle; a surface that is the whole shell, a ball or a pipe,
  stays the march's). It does what it was made for on a plate with a round bore through it, a tenth of the size, the size and ten times it, meshed in
  6, 12 and 24 facets a side and turned about a skew axis with the noise of an exporter, offered to fitting alone (one concave cylinder of the radius
  of the bore with every facet of it; without the change nothing is found), and it is neutral on the data. Before the join of pieces it found two of
  the 14 bores and pegs that were refused, the bores of 700 mm2 of CAD part 34 (1,802 to 1,804 true faces recovered over the 46 parts), and
  the join finds them now. After it: no true face gained or lost (1,860); two files change at the medium mesh (CAD part 4, 4,757 to 4,831
  faces: three slivers of a cylinder of under a tenth of a square millimetre become flat facets; CAD part 21), four at the coarse mesh
  (CAD part 23, CAD part 37, CAD part 12 and CAD part 29, 154 to 210 faces) with the same true
  faces recovered, none at the fine mesh; the expected share of Press/Pull (the rates of the fifth round before X was split at a hundredth of a
  degree: S 91, X 54, F 19) goes from 56.37% to 56.35% (two faces of CAD part 4 from S to X); over the 14 parts of the kit the tangent joints
  over 0.01 degrees go from 172 to 169 (CAD part 4) and the corners more than a micron off their surface from 5.56% to 5.64%. Of the seven real
  models and the 35 of the dev half of the corpus three change (corpus part 4: 7,015 to 6,943 faces, but it declares 2.2e-3 mm where it declared 6.7e-5;
  corpus part 3: 5,089 to 5,133; model G has the same faces) and the golden check finds none worse. No gain on the data, and a looser file in one model.
  Taken again on 4 December only for a cylinder that shares its axis with no other surface (`drop_closed_beside_others`): CAD part 12 411 to 106 faces at the medium mesh, the other 29 parts of the kit 14 unchanged, 6 of the 25 faces of 25 mm2 or more that were flat pieces recovered and none lost,
  the tangent joints over 1e-5 degrees (412) and over 1e-3 (140) of the 14 as before, but in CAD part 12 the corners over a micron off their surface 1.8% to 7.2% and the declared uncertainty 2.0e-4 to 3.4e-4 mm (8e-6 of the diagonal). 8 of the 17 cylinders still flat pieces share their axis with another surface of the CAD
  (the four bores of CAD part 4, three of CAD part 18, one of another CAD part: a bore with a fillet or a countersink); the wall accepted there gives the torus back as 2,706 facets and the file falls back whole to the build without fitting (2,318 to 4,831 faces), because `Attempt::Align` in `brep.rs` turns the circles of every surface about a line by one angle,
  the first vertex of the first loop that fails. It needs an azimuth that is a vertex of every loop of every surface on the line (a bore wall has loops of 4 and 65 vertices, the torus 65 and a circle: one azimuth in common within 1e-6 radian for one bore of four, within 1e-5 for all) and the 1e-6 of `starts_right` made 1e-5: not small, not done.
  The other 9 are the peel (CAD part 11 x4), a pinched outline (CAD part 27, CAD part 28), no seed (CAD part 14) and CAD part 18.
- **Counting each corner for the area it is a corner of** in a second fit of a seed that failed, where a few corners hold most of the area (the
  heavier half of them four fifths of it: the others are corners of faces meshed four times as finely and outvote the face in a count of
  corners). Measured before the remedy for thin faces. It does what it was made for on a box with every edge rounded by 8 mm and nine or more big
  facets along each edge (no face found at any size; all twenty with it), and on the 46 parts it does not pay: 15 true faces more (1,813 to 1,828; 20
  gained, of 55 mm2 in all, and 5 lost, of 121 mm2: a peg of 84 mm2 in CAD part 17, a cone of 20 and a torus of 15), the share of Fusion
  unchanged (56.35% to 56.33%; CAD part 3 49% to 52%, CAD part 4 75% to 74%, CAD part 8 50% to 49%), the 14 parts of the kit less exact
  (tangent joints over 1e-5 degrees 332 to 334, over 0.01 degrees 153 to 154, joints of edges over a thousandth of a degree 101 to 112, corners more
  than a micron off their surface 4.8% to 5.2%: CAD part 10 8.1% to 11.9% with 273 faces more, the worst joint of CAD part 14 0.19 to
  0.31 degrees) and a third more CPU.
- **Ten times the work** (300 million evaluations, about forty seconds, in place of 30 million). The searches that are out of work end before ten times
  the limit. 15 true faces more over the 46 parts (1,860 to 1,875, none lost: five in CAD part 36, a cylinder of 79 mm2 among them, and ten fillets of
  0.8 mm2 in CAD part 19), 2,110 faces fewer, the expected share of Press/Pull 0.15 points higher (56.35% to 56.50%, measured with the first
  change above, which moves it by 0.02 points; Fa 1,192 to 1,176, X 508 to 512; CAD part 36 from 39% to 46%), the 14 parts of the kit unchanged.
  CAD part 23 and CAD part 38 come out as the same file as before, so their CPU is spent for nothing. Seconds of CPU of one conversion, before
  and after: CAD part 23 3.5 to 13, CAD part 36 3.0 to 6.0, CAD part 38 3.2 to 10, CAD part 37 3.4 to 11, CAD part 21 3.7
  to 9.1, CAD part 19 3.7 to 5.4, CAD part 22 2.9 to 4.5; the 39 other parts end before the old limit and do not change (the
  46 together 51 to 88 seconds). The models with no analytic face to find fail seed after seed until the limit and pay all of it: of the seven real
  models and the 35 of the dev half of the corpus six change, model E takes 8.9 seconds and then 43 (192,651 to 192,404 faces), model F 5.5 and 38
  (the same file), model B 6.6 and 43 (73,908 to 64,631 faces, a shape that OpenCASCADE refuses: see the lead), corpus part 15 3.3 and 10 (37,398 to 33,375), the 42
  together 85 and 238 seconds. Too much for what it gives.
- **Three times the work, once, for a search that spends its 30 million evaluations with over half its ground behind it** (`fit::seed_round`: `KEPT_WORK_TIMES` of 3 when `MIN_SEEDS_TRIED` of the ground is behind it; not under `--nurbs`). The 46 lose 6,146 faces at the medium mesh (-3.4%, six
  parts) and 42,041 at the fine (-6.4%, seven), none up, but their instructions rise 38% at the medium mesh (five parts 2.1 to 2.6 times, CAD part 36 3.8 times at the fine) and two outputs that pass the strict fidelity check without it **fail it**: CAD part 36 (a needle cylinder face of
  1.6e-6 mm2 that the kernel gives no triangles for, the open defect of the needle faces) and CAD part 38 (a strip of a cylinder of radius 0.6 mm that is 1.25e-2 mm out of the box); the program fails that check on 6 of the 46. Of the 153,491 faces in heaps at the medium mesh, 143,984 lie
  under the 679 B-spline true faces of the 46 parts (0.9% of their area, 188 faces of ours a face), which only patches (`--nurbs`) make one face; 9,507 lie under planes, cylinders, cones, tori and spheres, and this takes 5,709 faces out of the heaps. Without the bound that follows it also leaves
  the vertices of a corpus hull 0.055 mm from its result (the golden rule allows 3e-4 of the diagonal).
- **A bound on how far a made exact may leave a vertex of the mesh** (`brep::made_exact`, `Regions::far`: no vertex farther than the largest of what the plain faces have, `Regions::reach` and 2.64e-4 of the size, the most that a file may declare, and the build given up at its first corner that
  is, the next variant being the same without the bands). The first variant puts the corners where two surfaces that are all but tangent meet onto their line of contact (`Regions::bands`), and a corner moves along such a line by far more than the surfaces move: vertices were left 0.005 to 0.06
  mm from the mesh where the plain faces leave 0.0001 to 0.001, and the declared uncertainty counts nodes only. Of the 46 parts it changed two, with the same faces and pieces: CAD part 24 at the medium mesh (Deviation 0.0384 to 0.00029 mm, 4.3e-4 of its diagonal to 3.3e-6) and CAD part 10 at the
  fine (0.0809 to 0.00416 mm, 6.1e-4 to 3.1e-5), and **both lost chains**: CAD part 24 108 to 102 as long as the CAD's, 32 to 38 shorter of 140 places and tangent joints bent over 0.1 degrees 4 to 6, CAD part 10 65 to 73 shorter of 264, because the corners beyond the bound are what made them tangent; the
  rest of the 233 jobs of the identity gate and the exactness gate did not move, and the instructions fell where the variant was no longer built to the end (CAD part 8 -9% at the medium mesh, CAD part 10 -4% at the fine). **Out: it improves no measure of Fusion and the corpus passes the golden rule
  without it.** It is the belt that the longer search above needs. A test only after the whole build, with the bound at what the plain faces and the fit have, was worse still (tangent joints over 1e-5 degrees 553 to 803 on the 14 parts of the exactness gate, model B 14% dearer).
- **The pieces of one face merged with a looser fit** (`merge_fragments` with the corners of the union allowed up to three limits off, and, apart, the guard of the file on `max_distance`
  loosened to what the file declares): six files change at the three meshes, 1 true face fewer at the medium mesh and 5 at the fine, none more; with the guard alone three files at the fine mesh, no true face.
  The pieces that are refused leave their corners a few limits off any one surface, and what the file declares would rise with them.
- **A cylinder tangent to the two flat faces, for the fillets between them.** Of the 443 defects of class fillet cylinder 356 (80%, 3,450 of 9,600 mm2) are the fillet of a textbook, tangent along two straight lines to two
  flat faces that are recovered (61 with only those two tangent faces, 295 with tangent ends too: a cylinder 168, free-form 99, torus 14, sphere 8) and 21 (2,000 mm2) have no flat face beside them; but only 73 of the 359 fillets
  between two flat faces have both of them cut into more than six triangles (the mesher cuts a flat face as coarsely as it can and a curved one finer: 267 have one of two to six big triangles), so the flat faces are
  not units that nothing separates from the facets of a fillet. The axis is the line where the two faces meet and the radius one number, `t tan(half the angle between the faces)`, with `t` the distance from that line that
  corners of both faces have in common within the limit (the tangent lines): no seed is needed and a neighbourhood that holds other surfaces does no harm. The pieces of free units that no crease cuts and that border two flat
  faces (of more than six triangles, or of triangles four times the median of the piece) take that cylinder as the seed of `grow` and `settle`. Flat faces of more than six triangles alone: no file changes. With the big
  triangles, after the seeds: true faces recovered 1,863 to 1,879 at the medium mesh and 1,791 to 1,794 at the fine (cylinders; none lost anywhere, the fillet of CAD part 11 comes out of radius 3.0000), the seven the same files;
  but the Press/Pull share of the metrics of `fusion_metrics.py` goes down 0.13 points at the medium mesh and 0.05 at the fine (two parts of the same shape +75 faces each and six faces fewer in S; at the
  fine mesh the curved faces with 5 to 19 flat neighbours 97 to 103 and those found for under nine tenths 71 to 79), so it is not in the program. Before the seeds: 5, 9 and 15 true faces more at the three meshes and the
  CAD part 14 at the fine mesh from 12,184 to 17,715 faces. What the strips lack is an end: they meet free-form faces (99 of the 356) or cylinders in a chain at their ends, the pass takes what lies on the cylinder
  and the rest stays loose round it, a curved face with a fringe. A synthetic slab (60 by 40 by 12, vertical edges rounded by 8 to 12 and the top edge by 4 to 5, 12 to 16 by 4 to 5 facets) is 8 cylinders and 4 tori with it and nothing without.
- **A second opinion for the specks** (the first family that fits a few dozen facets is the seed, and a cylinder fits a few dozen facets of a torus within the limit: a slab of 400 by 300 with its top
  edge rounded by 1 and its corners by 3, 64 by 32 facets, is 292 cylinders and 17 cones in the search by fitting alone and 8 cylinders and 4 tori with it, at a tenth of the size, ten times it and turned; the whole
  conversion finds that shape by the march and is 18 faces either way). When what the first family took is under half of what the neighbourhood four times as big holds, the families after it are asked on that neighbourhood, and
  the one that takes twice the triangles, fits no worse, is a face for `settle`, loses no unit to `trim_ends` and is one disc (one outline) replaces it, with a budget of work apart. Over the 46 parts at the three meshes:
  5 true faces more (1,866 and 1,793 against 1,863 and 1,791), 919 and 3,016 fewer faces, 11 files change; the fan-out does not fall at the medium mesh (curved faces with five flat neighbours or more 715 to 731,
  with thirty edges or more 200 to 210) and falls 5% at the fine (1,762 to 1,665), model A goes from 1,366 to 1,396 faces (1,586 without the disc: a torus of 252 triangles that `brep` refuses because its loops are not one outline takes the units of the cylinders
  that the search finds beside it), and the share of Press/Pull falls from 57.04% to 56.82% (CAD part 2 or CAD part 14: the faces beside the new tori are Xb where those beside the cylinders were S). Without the work apart the parts that
  end at the limit of work lose their whole search (CAD part 19 181 to 133 true faces); without the test of `settle` and `trim_ends` the plate with bores at the fine mesh goes from 6,677 to 21,091 faces. Not in the program.
- Also tried, and each changed nothing or lost more true faces than it gained: marking only the seed as tried and not its neighbourhood (18 true faces fewer: the work goes to the neighbourhoods that failed), a share of 0.4 in place of 0.6 (3 more), a start of the cylinder from the edges of the generator, a neighbourhood
  that grows while its normals turn by less than `MIN_TURN`, weights of one for the unit and not for the corner, a second try of a failed seed without
  the unit that poisoned it, a separate second pass over the seeds that failed, another order of the families.
- **Taking the loose units beside a cylinder in, at a looser limit of their corners** (`absorb_free_units` in `shapes.rs` asks 1.5 tolerances; it takes 167 of the 791 triangles that pass its tests, 4,719 would pass
  at the limit of the boundary). Total faces over the 46 parts, medium / fine, and the parts with MORE faces at the fine mesh: 1.5 tolerances 226,887 / 716,277; 3 (`cylinder::ROUGH`) 226,835 / 714,408, one part +22
  (a cylinder lost); 6 tolerances 226,755 / 712,819, three parts up to +29; half the boundary limit 226,737 / 713,075, six parts up to +139; the boundary limit 226,700 / 713,558, seven parts up to +315 and two 0.4
  mm cylinders of one part lost at the medium mesh. The step between 6 and 7 tolerances (two parts -1 to +37 faces) is calibration and not geometry: not in the program, the limit cannot be tuned. Where
  the gain is real (model A 1,366 to 1,295 faces, the expected share of Press/Pull +0.10 points on the nine parts that change) it is the fringe and not the cylinders nobody finds.
  The 1,558 curved true faces of 4 mm2 and over at the medium mesh: 1,081 whole; 358 never recognised with more than 12 flat faces of ours on them (57,244 flat faces; 273 cylinders, 44 tori, 40 cones, 1 sphere; no
  cylinder of ours stands on them, so it is no fringe); 28 with a fringe (80% or more of the face in one curved face of ours, 299 flat faces round it); 9 partial (480); 18 coarse (up to 12 flat faces, 110); 62 found
  as another kind or by nothing. Where a fringe is lost: (1) corners 5 to 12 tolerances off a fitted fragment (r=3 cylinder, 71 triangles); (2) the check of the chords: a strip of four quads of 4.3 degrees whose
  corners lie on the cylinder is taken out because its last chord, against a loose facet, sags 1.4e-3 mm (51 tolerances, 3.6 boundary limits, beyond the cap of twice the limit that `brep` allows), and the refusal
  runs back along the whole strip; (3) fit fragments of one cylinder with a wrong radius and axis (r=11.000 to 11.010, axes 1e-5 to 8e-5 rad apart: nine pieces, 54% of 1,233 mm2). About 4,000 triangles (1.8% of the
  faces) are behind the check of the chords, in 126 curved faces. Leads, in this order: a judgement PER UNIT in the check of the chords, not all-or-nothing (relaxing it alone gives +80, +48 and -122 faces at 8
  tolerances, one limit and two, against -187 for the corners alone, because the guard of the file refuses the whole fit: +297 on one part); the missing head at the ends of the strips (the surface that continues the
  cylinder). Fragments of one original cylinder that are coaxial (radius within 1%) are few: 54 originals with two or more cylinders of ours, 5 within 0.1% and 18 within 1%, so at most 18 to 23 true faces (an
  estimate: one per group, counted from the files and the nearest original face).
- **A judgement per unit in the check of the chords** (`brep::attempt`, `Regions::chord_units`): a chord beyond `min(cap, budget)` gives back the flat regions or loose triangles beside it and the face keeps the rest, where it used to go back whole; the units that stand beside loose triangles by an edge that is off go back too, to the end
  in one round (`brep::cascade`); a face that gave units back is held to what the file declares without it (`Regions::held_to`, the lowest of the rounds), and goes back whole at once where what is left is not one outline (`outline_count`: pieces, loops, pinched corners; 35 of the 65 faces that model B touched in a round). 46 parts,
  coarse / medium / fine: faces 81,110 to 80,784, 226,887 to 220,633 (-2.8%, 13 parts), 716,277 to 712,060, no part with more faces, true faces recovered on the parts that change +10 / +8 / +2 and none lost, every changed file valid; on the 13 parts at the medium mesh `chain_short` 706 to 684, the expected share of Press/Pull +0.24 points,
  the c-chain edges of the kit of round 8 on the 6 parts that change 102 to 98 (1,826 to 1,666 pieces; an offline count, not Fusion); CPU of the seven at most +6.7% (model B +0.1%). Three things that the first try (+12.5% on model B, 11 faces more on one part, 22 true cylinders of another lost) got wrong: the loss was not `held_to` but
  the choice of the cap, which counts faces and found the narrow cap smaller only because units kept part of its faces (so the faces are counted without them, `Brep::units_saved`; that costs the coarse CAD part 4 1,985 faces for 2,509 and keeps its two 0.4 mm cylinders); `held_to` was the rest of the first round, above what the file
  ends up declaring; and the rounds, three more per build, came from faces peeled and then refused for their outline. Not met: the exactness of the 14 parts (corners off 5.43% to 6.21%, joints over 1e-3 degrees 79 to 86, tangent joints over 1e-5 degrees 257 to 284): 46 new tangent joints, 31 inexact, 15 of them fragments of one blend
  (cylinder against cylinder of the same radius and axis within 10 degrees, cylinder against the torus of its radius), the rest facets beside a partial face; and the declared uncertainty rises in 8 cases of file and mesh (three over x10, with 54, 66 and 164 faces fewer, the fit budget, under 3e-4 of the diagonal). Tried and out: the old
  result built beside it (CPU x2 to x3), a ceiling of what the file declares without ALL the chords of the face (parts up to +625 faces), the cascade through every exposed edge (coarse parts +99 to +196 faces), the narrow build without units (the gain goes: -0.3%), a single pass of units (+0.95%), a face that keeps less than half goes back
  whole (no CPU gain).
- **Corners of curved faces moved onto their surfaces to the boundary limit** (`brep::made_exact`). The premise that the failing places have four flat faces at a corner was wrong: the 53 places with only planes at their corners are exact (1 fails). Of 657 places 58 have a corner 3e-5 or more off
  a surface (1 to 14 tolerances) and 35 fail in Fusion (60%, against 8% below), all with a curved face; moved wide 9 corners become exact, but Newton finds none for 29 of 59 (tiny cones: the surface must be remade), at most 5 of the 82 failing places gain and CPU rises **12.4%**. Out.
- **A chord alone between two corners made the curve where its two faces cross,** as a run of two or more already is: 23 of the 46 outputs change at the medium mesh, faces as before, edges -65, expected failures 80.0 to 80.1, CPU +0.47% (+34% on one synthetic shape at the fine mesh). Out.
- **Wide corners and the chords alone, on the 35 tolerances of the boundary limit of `facets` (from 14):** expected failures at the medium mesh 83.3 to 65.7 by `place_meter`, but 80.1 to 68.2 by the corner residual and 80.0 to 84.7 by the worst straight chord (the 35 alone: 70.7 and 85.7): mean
  -3.6 where -8 was needed. Why: 195 of the 215 new cylinder-torus chords are three closed rings of one part (a closed run is not smoothed), 5,285 corners placed wide stay 3e-5 off, 404 of the 520 chords of 3e-5 or more lie beside a face under 1 mm2. Out.
- **A looser judge in `trim_ends`, or none:** its first calls throw away 1,152 faces at the medium mesh (29,870 triangles, 96% of the faces under 30) and cut 619 more, and no ceiling separates the right from the wrong (181 of the 1,771 lie on one analytic surface; five limits on cylinders keep
  59 right and 311 wrong); off or wide, 15 and 14 places heal (5 and 2 worse), expected failures 83.3 to 81.7 and 81.2, faces -5,561 and -7,863 yet one part up by 1,825 and one by 2,152. Out.
- **The tori that Fusion sees broken** (113 of the 321 true tori and spheres, medium mesh): 47 a whole torus with a fringe of flat pieces, 11 found and given back (`thin`), 55 never found; the seam vertices lie 6 to 18 tolerances off the torus, on CAD edges of tolerance up to 3.8e-3 mm.
- **False mergers of the 35 tolerances** (55 synthetic parts, 218 cases: coaxial cylinders, cones, pins, caps, variable fillets, bends, bosses with a fillet; three meshes, x0.1, x10, turned, 300 mm off): 173 identical, none changed among cylinders, cones, pins and caps; **two** outputs are no
  valid solid with fewer faces (a boss with a fillet of 3 microns, 1,270 to 1,124; a boss at +300 mm with `--nurbs`, 843 to 790), 11 default cases gain faces (a bend of 0.2 degrees 244 to 878).
- **The face that goes on tangent from a recognised one as the seed of a search, and what `chain_short` is made of** (offline on the 46 parts at the medium mesh, and three prototypes in `bands.rs`, `fit.rs` and `shapes.rs` kept outside the repository, none in the program). Of 180,669 loose triangles 21% touch a face of ours;
  9.6% by a joint within twice the median turn between the loose facets of the file (2.5 degrees) and 3.8% a true face (flat 1,987, cylinder 3,364, torus 1,406, cone 140), the rest being the fringe of facets of faces that were never recognised; under the true ones the CAD has an analytic face for 48%. A torus or sphere tangent
  to the neighbour along its circle (one free number) explains 4,210 triangles (1.9% of the faces, 6.8% with the quads; the turn limit x0.5 takes 42% off), but as a seed of `fit.rs` 11 circles of one part give 3 faces, the strips end against loose triangles beyond the cap of a chord, and 3 of 46 parts change (-170, +13 and +41
  faces; with the next prototype 2 more, -154 and -22): `chain_short` of the five 184 to 184, expected Press/Pull -0.24 points. Marching from the ends of the faces that fitting found changes 1 part (-170 faces, a face from S to Xb); a march that its edges refuse, left to stand alone, with the seeds at the fine mesh: 9 parts,
  2.3% fewer faces, a declared uncertainty 1.4 to 5.3 times higher. `chain_short` at the medium mesh, 1,788 in all (coarse 2,211), adds up to: the CAD split one surface in two faces and ours is one 74 (4.1%; coarse 1.9%), a fault of the metric, which counts such a face missing; only analytic faces missing and nothing of ours on
  them 90 (5.0%; coarse 7.3%), the most that recognition alone completes; every missing face has a face of ours, with a joint a hair off tangent 170 (9.5%) or none joined 145 (8.1%); analytic faces of ours and missing ones together 973 (54.4%: 322 with a joint a hair off, 651 with none joined; coarse 64.6%); a free-form face in
  the chain 336 (18.8%; coarse 19.6%). 72% of them are in a CAD chain of 9 faces or more (19% of 4 to 8, 9% of 1 to 3); on the 29 parts of the kit of round 8 free-form is 0.5%, analytic faces of ours and missing ones 66.6%, joints 27%, the metric 5.9%. The lever is the whole chain, recognition and exact joints together on long
  chains, neither tangency nor the free-form faces.

The stop of the lead is in the program (`STALL_WORK`, see the list above), in work and not in a count of seeds: ten million evaluations with no face found, which is
about three hundred seeds that fail at thirty thousand each. **A bigger limit of work does not go in.** Model B finds surfaces to the end (one every 150 thousand evaluations, 281 million in all), so it is searched
to the limit and dropped whatever the limit is under that, and every million is spent on it. In instructions of user code (`perf stat`: they do not move with the load of the server as seconds do), against the program with the
stop and the limit of 30 million:

- **40 million** (`MAX_WORK`, with `MERGE_WORK` held at its 10 million; about the most that the gate on CPU, each of the seven within a tenth, lets through): model B 19.2 to 20.9 billion (1.09 times), the other six of the seven the same
  files at the same cost; the 35 models of the dev half 1.09 times (corpus part 15 8.0 to 12.6, 37,398 to 34,512 faces and 9 to 160 curved, corpus part 16 1.6 times for one curved face); the 46 truth parts 1.01, 1.07 and 1.09 times at the coarse,
  medium and fine meshes (the median of the ratios 1.00 in the three), with none, three and seven files changed (medium 226,887 to 225,815 faces and 2,324 to 2,374 curved faces, CAD part 19 190 to 236; fine 716,277
  to 709,236 faces and 4,330 to 4,438 curved faces). All the files that change are valid in OpenCASCADE (the fine CAD part 3 fails the box, as it does without the change) and keep the classes of Press/Pull but for one face of
  CAD part 35 and one of CAD part 3 at the fine mesh, from S to Xs. **It is out because of `--nurbs`**: the golden check says WORSE for corpus part 15 there, 2,149 to 2,727 faces and 3.0 to 3.8 MB (the 160 curved
  faces that the fit finds cut the free-form region, and the patches that covered it leave 407 more triangles loose), the default mode being better.
- **60 million**: model B 1.27 times (and the same file), the dev half 1.17 (corpus part 15 9 to 202 curved faces), the truth parts at the medium mesh 1.21 (four files, 2,400 curved faces) and at the fine mesh 1.17 (seven, 4,613). **100 million**: model B 1.64.
- **300 million** (ten times the work, with `MERGE_WORK` at 10 million): model B 3.9 times (19.2 to 74.6) and no longer a valid shape in OpenCASCADE (three tori of 0.017, 0.001 and 0.40 mm2 and one wire that it finds invalid make the shell
  invalid, the volume and the area being within 4e-5 and 8e-5; the same on the program before the exact cylinders, so it is the fit and not the exact stage), 73,908 to 64,650 faces and 132 to 668 curved faces; the dev half 1.24 times
  (corpus part 15 8.0 to 18.9, 9 to 229 curved faces); the truth parts 1.01, 1.44 and 1.73 times, with none, four and twelve files changed (medium 224,795 faces and 2,403 curved faces; fine 687,099 faces and 5,156 curved faces: CAD part 21 30 to 248,
  CAD part 36 16 to 189, CAD part 35 95 to 229), CAD part 38 3.3 and 5.2 times and its file unchanged at the medium mesh. The faces it finds are not as exact as the others: over the four files that change at the medium mesh S 60 to 64 and
  Xb 31 to 35, over the twelve at the fine mesh S 282 to 288 and Xb 66 to 79 (CAD part 35 3 to 11, its expected share of Press/Pull 47% to 42%). The other files that it changes, two of the dev half and sixteen of the truth bench, are valid.

What it would need first: a guard that sends back to triangles the torus that OpenCASCADE finds invalid (the loop that touches itself, `loop_touches_itself`), joints between the new faces and their neighbours that are exact, a way for
the B-spline patches of `--nurbs` to keep the free-form region that the new faces cut, and a search that costs less per face found.

### A wider limit for the faces of the search: measured, not delivered (`facets`, 7 December)

The rim corners of a face that a spline edge of the CAD bounds lie tens of the noise of the numbers off its exact surface, so a face that the search judges by a limit of 14 tolerances is cut at them and comes out in pieces
(`boundary_limit` is the share of the size of the part, `BOUNDARY_RELATIVE`, at most `BOUNDARY_TOLERANCES` tolerances, which binds on most parts). Tried on the 46 truth parts at the medium mesh (place meter: expected failures of
the 0.2 mm chamfer where the CAD works, 83.3 of 657 at the base): a cap of **35** tolerances for the face that grows from a seed, **the seed itself judged by 0.4 of it** (the 14 that it was: a neighbourhood of a few facets
is the inside of a face), **the corners inside a face by 4.5 tolerances** (it was 3) and, where the wide settle gives nothing or a face narrower than 8 limits, **the same seed again at its own limit** (never worse than the
base where the wide limit fails). Without the retry 66.0 (79 places better, 11 worse, faces 177,407 to 159,910, minus 9.9%); with it **63.9 (88 better, 9 worse, faces minus 13.8%)**, and six of the seven parts that grew
without it shrink (CAD part 22 +975 to -1,653, CAD part 18 +362 to -880, CAD part 3 +314 to -1,065, CAD part 11 +120 to -1,218, CAD part 24 +151 to -18; CAD part 2 +47). The corpus of 65 models:
faces minus 0.8%, no exit code changes, corpus part 6 0.53 times the faces, corpus part 1 1.13 times (1.30 without the retry), corpus part 2 0.93. CPU of the sweep of the 46 parts the same to within the noise (45.8 s, 48.1 s).

**Why it is not delivered: it does not lower the failures once the corners are measured, and it breaks gates.**
- **The places that the place meter calls clean carry chords.** Mitres' dose-response by the worst straight chord of the place (`place_edges.py`, `estimate.py`; the base reproduces the kit 16 exactly, 80 failures expected and observed in
  622 places) says 80.0 to 85.7 for the wide limit without the retry and **84.1 with it**; with the state and the chord taken as independent causes 120.3 to 112.8, as the larger of the two 103.3 to 101.1. The places with a chord of
  3e-5 or more go from 142 to 148 (156 without the retry): the chords are the circles of 0.29 mm of the cones of CAD part 2 at 5e-4 to 1.3e-3, the cylinder-plane chords of CAD part 10 at 5e-4 to 4.8e-3, 103 plane-plane chords at 3e-5
  to 3e-4 (the boundary vertices of the flat regions follow the same limit). It pays only with corners put on the two surfaces. By part (without the retry): worse CAD part 14 +3.9, CAD part 28 +2.6, CAD part 10 +1.9, CAD part 27 +1.9, CAD part 4 +1.4; better
  CAD part 33 -2.1, CAD part 24 -1.9, CAD part 2 -1.4, CAD part 11 -0.8.
- **Nine tests of the core encode the limit**: with 35 and the seeds at the whole limit eight fail (`chords`: a curved face too thin for the uncertainty keeps the file to the narrow cap, a thin ring or strip beside wide faces,
  the thin ring with patches; `inspect`: the countersink with corners 1e-3 off has 8 faces instead of 9 (a true face is lost); `precision`: the numbers of the old cap; `shapes`: the wall of a pin with slivers is found in a group
  of 12 triangles of 192; `solid`: 8 faces instead of 9), and with the seed at 0.4 also `step::writer` (a circle that is not in the plane of its face). With 14, a seed at 0.4 and 4.5 inside, two fail (`solid`, `step::writer`).
- **Fidelity**: CAD part 20 goes from PASS to FAIL (small cylinders, 27 triangles, stick out of the box of the mesh by 1.6e-2 mm, 3.8e-5 allowed: a grazing intersection with a flat face multiplies the limit), with the wide
  limit alone (35, the seeds at the whole limit), with the seed at 0.4 and with the retry; CAD part 19 fails the box at the edge of what is allowed (7.60e-6 for 7.63e-6). Of the 46 with the retry 41 pass (40 at the base): CAD part 35, CAD part 14 and CAD part 4 pass that failed, CAD part 41 and CAD part 19 fail that passed, and CAD part 6, CAD part 10 and CAD part 39 fail as before; all 46 are valid in OpenCASCADE.
- **Validity in OpenCASCADE** (the battery of false mergers of mitres, 218 cases): two cases become invalid that are valid at the base, and none is a merger (every `MERGE` is refused). In `boss-a` (a fillet of 0.003 mm round a boss,
  fine mesh) four faces of 1,124 (three strips of cylinder of radius 0.003 and a piece of torus), of width 3.7e-4 to 8.2e-4 mm, that is 1.1 to 2.5 limits at 35 tolerances (3.7 or more at 14, where the 252 tiny faces of the base are valid), have loops that cross themselves, one with
  a negative signed area. Sending every curved face narrower than 8 limits back to triangles in `brep` (twice its area over its rim, `curved_widths`) makes the file valid, at 1,888 faces against the 1,270 of the base. In `boss-b` moved
  300 mm with `--nurbs` one B-spline face of the tubes (width 9.9e-4 mm, less than one limit) is invalid, and with the rule of 8 limits another one, wider (0.022 mm2), still is: the blend tubes of `--nurbs` are not covered.

**Measured and not worth it** (46 parts, medium mesh, expected failures at the base 83.3): the seeds judged by 1.5 times the limit 92.0 (47 places worse, faces +8.4%); the seeds tighter at the old limit alone (0.25, 0.33, 0.5 of it at 14
tolerances) 85.1, 84.0, 84.5, and the corners inside a face at 4.5 or 6 tolerances alone 83.3 and 79.2 (faces +0.5%); `BOUNDARY_RELATIVE` three times larger at 42 tolerances 70.6 with 28 places worse and no fewer faces (-0.2%); twice
the work of the search at 42 tolerances 69.7 as without it (faces minus 7.8% instead of 1.5%); a seed that is not judged by a share of the limit but by the old limit itself, 69.1 (68 places better, 14 worse) against 66.0 (the parts where the share of the size binds
lose their gains); a second round that takes the units beside the faces found at a looser limit where the surface is tangent to what is beside it, 71.4 as without it (no test told it apart); the cones of the same kind merged by
`merge_fragments` (null); a cap above 49 (72.3 at 49, 71.1 at 70 with seeds at 0.2, faces +6.6%) or tighter than 28 (82.2 at 20, 75.9 at 28); the march leak given back to fitting (`shapes::give_back_dropped`: 40 faces fewer, 80% in one
part, places 0 and 0). A tighter seed finds nothing (74.4 at a sixth of 42).

**Where the faces of the parts that grew go**: CAD part 22 (99 to 550) is not the all-or-nothing guard of `finish` (every flag but `fewer` is true) but `Attempt::Align` in `brep`: the wide limit merges its 10 cylinders into two that
are coaxial within 8 tolerances and "turning did not clear it" demotes both, so the file with fitting has the 550 faces of the file without; the second should take the reference of the first (it is the work of the `align` agent). For
the other six the file with fitting wins every time (`fewer` true); the growth is faces that the wide limit does not find: the seeds that fail in `settle` (groups that took in what lies across the rim) go from 2 to 18 (CAD part 24), 17 to 55
(CAD part 18) and 21 to 154 (CAD part 22), and in CAD part 22 the first round stalls after 1,201 seeds instead of 3,239 (a wide seed costs about 1.4 times as much and the stall is in work), so the torus of 1,007 triangles is never tried
(70 seeds on it against 347). The retry above is the remedy.

**What it would need**: corners put on the two surfaces (the width and the chord limit following the same cap), a floor on the width of a face found at the wide limit, a guard of the box for the grazing intersections, and the nine tests
recalculated for it one by one (the ones that state a property, not a number, would have to pass unchanged).

### Where the part sits: what decides the faces, and what was tried and not merged (`pose`, 9 December)

**Not valid far from the origin.** A box with every edge rounded (30 x 24 x 18, radius 2) came out at +300 mm as 1,545 faces not valid (fine mesh: 5,608): one look after the slivers are taken out leaves strips of 8 triangles at the corners, fitted as tori with a ring (1.6e-3) under the deviation of the file (2.5e-3) and a corner on their axis; looking again while no surface is lost gives 26. Not merged: a guard for a torus whose tube crosses its axis (it fires in 2 meshes of the battery and changes no output) and a ring under the deviation made a sphere (it cures that face without the second look, but changes 2 of the 46 parts at the fine mesh: 653 to 677 faces and 25,431 to 41,285).
**The limit of the corners on an edge follows the largest coordinate**: `boundary_limit` is the smaller of 3.3e-5 of the size and 14 tolerances, and 14 tolerances bind in 43 of 46 truth meshes and 22 of 23 dev meshes read, so a limit that does not follow the position would change that of 65 of 69. A tube with ribs (size 48) has 1.5e-4, 3.5e-4 and 8.1e-4 at 0, 30 and 100 mm and comes to 891, 460 and 17 faces; with the limit alone raised at the origin: 891 up to 2e-4, 466 at 3e-4, 17 from 4e-4 (it needs 3e-4 to 4e-4). A box with three fillets of different radii follows the tolerance (2,814 faces at 1.4e-5, 820 at 3e-4); a washer breaks at a tolerance of 4e-4 (8 faces, then 6,402; 1000 mm is 4.8e-4); a quarter of a torus comes to 63 cylinders at some poses.
**Rings and bends.** `MAX_TURN` refuses 5 fits in 2 of the 46 parts (a torus of 4,212 triangles and three cones that turn 0.99; a torus of 0.96): at 1.01 turns one part goes from 19,888 to 19,851 faces and the other is the same. A quarter of a torus was given back for the chords (0.318 mm3 against a budget of 0.306: 5e-4 of the volume, half of the 1e-3 that the volume check allows, and the chords of the search without fitting). A bend that closes round its tube is 71 faces with a strip cut along it (2 ends, 3 tori, 66 flat quads) and would be 4 with a seam along the tube (not attempted); the strip must run along one line round the tube: a plain shortest one drifted by 85 degrees and left a face that is valid, with the volume and area right, that OpenCASCADE tessellates in part (5.6% of the mesh uncovered in `check_fidelity`). Where a mesh of a bend finds the torus depends on the place: of eight densities (24 x 40 to 60 x 96 rows by sides) at 0 and at 200 mm, 5 and 6 find it, 24 x 40 never.

### Facets that a recognised curved face leaves loose beside it enter it, wide (`absorb`, 9 December)

The facets that a recognised curved face leaves loose beside it where its chain ends (units of two triangles or fewer in a heap, along a sharp edge) are what kit 18a found to matter (a face split in two is 44% of the failing edges), not the distance of the corners (kit 18b: 0 of 900 failures for a plane moved 0.1 mm). `absorb_free_units` has a second, wide pass for cylinders, cones, tori and spheres: all corners within 35 tolerances of the extended surface (`ABSORB_FACET_CORNERS`, never over `CHORD_CAP_OVER_BOUNDARY` times the chord base), the normal within 20 degrees, each unit to the face it lies nearest to, its chord against any other found face within the chord cap; `brep` judges a face that took units wide by that limit (`Regions::wide`), and `solid::finish` keeps the build with them only where it has fewer faces than the build without them (`Regions::wide_units`), so it builds both.
46 parts: 176,387 to 172,299 faces at the medium mesh (-2.32%; 25 parts change, none up by more than 19, median 1.000), -0.27% coarse, -1.84% fine; the file declares at most 2.51e-4 of the diagonal (base 2.50e-4). On the sharp edges `edge_meter` has 108 better and 7 worse (4 of them one arc where the CAD has two), at the places of kit 16 the expected failures go from 61.4 to 56.9 of 339, and the tangent edges of a cone, torus or sphere over 1e-3 degrees are more on 4 parts. The build with the wide units has MORE faces than the one without in 6 of 64 builds (+9.5% to +81.5%; fewer in 54, equal in 4; the declared deviation does not tell which), hence the two builds: CPU +54% on model E, +13% model B, +10% CAD part 2, +4.5% model A, median of the 46 parts +1.0% and the worst part +27% as first written.
The same output for less CPU (byte for byte against the first version: the seven and the 46 parts at three meshes, default and `--nurbs`): the two searches of a file (without fitting and with it) begin with one growth of the flat regions and share one shape search (`shapes::Seen`: a search is a function of the regions and reads nothing that differs between the two looks, not even `Regions::fit`, and must not), `BSpline::closest` keeps its answers by the bits of the point (at most 2^18 for a curve) and `Topology::snapped` the shortest decimals of each vertex. User instructions against `sw-dev`: model E 1.007, model B 0.845, model F 0.895, model A 0.971, CAD part 2 1.039, CAD part 23 0.991, CAD part 19 0.989; median of the 46 parts 0.873 (1.010 before), the largest 1.147 (CAD part 8: the narrow build that loses cannot be told before it is made, +52 attempts, and a dearer `made_exact`), all 46 faster than before (0.43 to 0.98 of it); peak memory as before (model E 246 to 253 MB, `sw-dev` about 190). Dropped: skipping a build that cannot have fewer faces than the file (it fired on none of the seven or the 46, and builds that share `Regions::floor_found` cannot be left out or reordered without a proof) and building the wide one first (+25% peak memory).
Next: (a) a minimum share of faces for the wide units, to skip the second build where it cannot matter; (b) the wide pass for cylinders and cones only (-1.71%: 176,387 to 173,373 faces, 20 parts; CAD part 22 and CAD part 15 gain nothing, CAD part 35 8,636 instead of 8,683). Open: the cone of the finest synthetic mesh, turned, takes the facets whole only up to 8 tolerances or so (24 off: 771 faces at x0.1, 761 at x1, 137 at x10, 3 when exact; 12 with the nearest-face rule off: 3 of 72 combinations of the test). Discarded: one ceiling of 35 tolerances for every node (7 of 13 parts up), the first face to reach a unit takes it (+14 on tiny cylinders), the wide pass after `resolve` and `merge_cylinders` (CAD part 8 1,836 to 2,125).

### The pieces of one cylinder or cone are given one surface (`unify`, 11 December)

The pieces of one CAD cylinder or cone that the search fits apart are 0.3 to 10 microns off one another, and Fusion does not join them (kit 25: two pieces of one surface 0.3 micron or more apart poison the places beside them, 100% of them on a torus and 21 to 26% on a cylinder), so they stay two faces. `Brep::unify_pieces` (`unify.rs`, called by `Solid::placed_brep_chords` before the file is placed; no option) gives them one surface from the mesh alone. Two pieces are linked where they are cylinders, or cones, of one sense with no seam, share an edge along which their normals are within 3 degrees at seven points, and the points of the edges of each, taken onto its own surface, are within twice the uncertainty that the file declares (`REACH` = 2; the uncertainty is `UNCERTAINTY_MARGIN` = 4 times the declared deviation) of the surface of the other. The surface of a group of linked pieces is the mean of theirs weighted by the area of their triangles; a piece that the mean leaves farther than 1.05 times the declared deviation from its corners or edge points is taken out (the surface of the biggest piece stands in for the mean where that fits all), a group that would leave a vertex of the mesh in its faces farther from its surface than the farthest vertex of the file is now by more than a tenth (`RISE_SHARE`) of the uncertainty that the file declares is given up, and then so is a group that would bend a joint with a face outside it by more than 0.5 degrees, or take a joint that was within 0.3 degrees of tangent over 0.5, the worst first, the joints being measured again with the groups that stay in place. The faces of a group are then pointed at one surface, which the writer writes once: no face, edge, loop or vertex is added, taken away or moved, the sense of a face is kept (the members have one `concave` and one `same_sense`), the declared deviation grows by 5% at most. Tori, spheres, extrusions, faces with a seam and files with free-form faces are left alone.
Against the prototype of the same rule (groups from the STEP file alone) on its 11 files: the same groups in 10 and 3 of the 5 in CAD part 3 (the other two are tori), every face within 0.013 microns of the prototype's surface (the means are taken from the mesh here, from the file there), and by the rule by which Fusion merges faces (adjacent faces on one surface) the merges go from 0 to 46, the faces of the groups less the groups. The STEP text is not the prototype's line by line: the prototype changed the faces in place and left the old surfaces unreferenced (12 of 165 in CAD part 2). 46 parts (medium mesh): 10 change and 36 are the same file; faces equal in all, no CAD face lost, covered less or absent, holes, volume and area as before (1e-5 of the CAD's). Dev half of the corpus: 5 of 33 change in the default conversion and 3 in `--nurbs` (bytes -0.00% to -1.82%, one declared uncertainty 6.46e-4 to 6.59e-4); of the golden models three change (bytes -0.5% on model A, whose clean edges go from 42.0% to 48.0% of 50), none is worse. User instructions against the base: the seven 0.996 to 1.009, the 46 parts median 1.0016, largest 1.015.
**The check of the prototype is another one in the program**: the prototype refused a group where the largest distance of the vertices of the mesh from the result would rise by more than 1%, which refused every group in 6 of the 11 files, the ones with a precise mesh (largest distance 0.1 to 0.6 micron against pieces 3 microns apart). The program refuses a group only where its farthest vertex would end farther than the largest distance of the file by more than a tenth of the uncertainty that the file declares (`RISE_SHARE`: 0.4 to 3.1 microns on the 11 files, 1.26 on CAD part 28), one group at a time and before the joints: 34 of the 37 groups of the 11 files stay (29 at a twentieth, 36 at a fifth), and the `Deviation ... at most` line of the converter rises by 0.8 micron at most (CAD part 28 0.64 to 1.42 microns, CAD part 13 0.08 to 0.87, CAD part 13 0.16 to 0.38, CAD part 3 0.54 to 0.73, CAD part 29 0.23 to 0.28, CAD part 8 3.14 to 3.21; without the ceiling CAD part 28 3.2 and CAD part 13 2.35), never beyond 1.05 times what the file declared, and is the same in the other five. Not done: tori and spheres (a moved face must take its sense from the orientation of its triangles, not from the old flag), faces with a seam, files with free-form faces. Not measured in Fusion: the files that the program writes (the lever was measured with groups taken from the CAD).
**The box of the mesh**: a group is also left as it is where its surface would take a vertex of one of its faces out of the box of the mesh by more than the surface of that face does now, by more than the noise of the numbers of the mesh at its largest coordinate (two units in the last place of an `f32`) and by more than one and a half sags of the facets round the vertex (what `scripts/check_fidelity.py` allows a face beyond the box). In a soak of 404 synthetic parts and poses of the corpus parts the program joins pieces in 62 files (51 with `--nurbs`) and this leaves one group, a fillet tangent to the top of a box in a fine mesh that the mean took 0.66 micron out where 0.64 is allowed; the other files, the 11 of the corpus among them, are written byte for byte as before.

## Limits and what is not solved

- **Many fillets and curved faces of model A and model C are still many triangle faces**, and a 1 mm chamfer on
  a circular edge of model A fails in Fusion ("cannot create the fillet/chamfer at the requested size"). This is the priority
  work. Model B keeps about 65,700 leftover triangles (canal fillets and networks), model E and model F are free-form.
- **Faces that end in chords are approximations within the declared uncertainty, not exact edges.** About one chord in five on model B is beyond the limit. The mitre of two equal fillets (the tab rims of model A) is an open chain that
  `crossing_segment` cannot build exactly; an exact curve would be better. A large declared uncertainty (5.6e-3 mm for model B,
  8.6e-3 for model A) may collapse thin features on import: not tried in Fusion.
- **Model B's vertical bores of radius 1.7 mm and more stay triangles** under the chord cap: the ring steps of 6 degrees make
  a chord sag by R 1.0 1.4e-3 (passes), R 1.5 2.1e-3, R 1.7 2.3e-3, R 2.4 3.3e-3, R 3.7 5.1e-3, R 5 6.8e-3. Taking R5 would declare at
  least 2.7e-2 mm, five times today's, and a large uncertainty already made model B invalid once. The way out is an exact edge
  for the neighbours of such a bore (the fillets as faces: [the note on B-spline patches](nurbs-design.md)). Peeling a wall by
  whole units does not help, and a march from the top arc dies where the foot is a chain of slanted edges against a mix of flat faces
  and loose triangles.
- **The 45-degree chamfer cones of model A (14 patches, 359 triangles) are not found**: the march starts, takes 116 units,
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
  the corners 1e-4 off. Two arcs of cylinders that touch and turn back (a cusp) are left a hairline apart on purpose (`tangent_cylinders`; the ones that continue one another are made tangent together, see above); a torus and a cylinder with square axes end in chords where the edge is not a
  ring (40 chords of a tenth of a millimetre at 0.03 degrees in one part); the 768 pairs of one part are torus against torus. Rounding the half angle and the size of a cone
  to twelve decimals flips a marginal region in a few meshes (one adds 34 faces, one rescaled by ten 143), and then the whole exact result is refused and the faces stay as
  they were. The corners of faceted free-form surfaces, four flat faces of a few triangles each, are on no exact surface (the original has a B-spline there), and the same
  faces that are a degree apart are not tangent faces: `check_exactness.py` leaves plane against plane out.
- **A strip of big facets beside a tangent neighbour of another curvature** (the dome of CAD part 22: two cylinders of radius 66
  and 68 and two tori of minor radius 66 and 68, 171 of its 177 F facets). Counting the corners by area (see above) gets the share and not the surface: the quads of the
  strip lie in two rows that are not above one another, so no side is along the axis (a start from the sides that are parallel found nothing
  there), the normals of 24 to 384 triangles give an axis that is 35 to 90 degrees off for the torus (6 only at 1,500), and the fit that starts
  near the cylinder settles in a valley of its radius and its centre. In a slab whose top edge is rounded (a torus at its corners, 24 rows) and
  whose vertical corners are cut in six steps or fewer, a corner cylinder of big quads beside the finer torus fails, and `trim_ends` takes every
  torus and cylinder beside it (a face given up is loose for its neighbours): nothing is found at all.
- **Fragments of one fillet that graze come out as several cylinders, and joining them is not the way back** (measured on 30 November, the 46 parts at the medium mesh, no
  code kept): `fit::merge_fragments` refuses 1,005 pairs of cylinders whose normals graze (17 parts; 6 at the coarse mesh, 21 at the fine). Under the two pieces the CAD
  has a B-spline face for 66%, one cylinder for 10% (a union within twice the limit for 28 pairs), a torus for 9%, two faces tangent in the design for 14%: the pieces of a
  torus have axes 2 to 9 degrees apart, those of a B-spline face have parallel axes and radii a tenth of a millimetre apart, and no cylinder fits them. Of the 23,949
  triangles that were found and lost to their own edge, 13,652 lie in such pairs (11,349 in one part whose pairs are B-spline faces) and 889 in fragments of one CAD cylinder; in
  the part that holds 213 of those they are lost to a chord against a plane, not to the seam, and a union that is kept inherits it (314 faces to 335). A looser limit for the
  union (1.5 to 4 times) changes two parts, +10 and +2 faces; letting the chords between cylinders of one axis and one radius pass takes 70 and 62 faces off two parts of 46.
  The 17 cylinder-cylinder joints over 1e-5 degrees on the 14 parts are none of them coaxial with one radius: tangent circles of torus or B-spline pieces, whose fix is the
  seam on the line of contact. The rest is left to the B-spline patches.
- **The independent reader cannot judge model A and model C**, with or without fitting (a cylinder with arcs on three
  circles; a torus with a seam; a circle not exactly in the plane of its face): OpenCASCADE is the judge for them.
- Files whose numbers were quantised (a lattice) get a coarser boundary limit.
- **A free-form wall found or not by how the exporter cut it** (30 November). The extruded wall of a plate cut to a spline was found for 4 meshes of 10 (squircle; 7 of 10 for a lobed outline, 5 of 10
  for a wavy one, the same at scales 0.1 and 10): not the seed limit or the swelling test but `Piece::Off`. The cubic through the corners a gap apart misses the ones it leaves out by 1.7 to 22 tolerances
  (its own error), and the units taken out leave holes whose oblique edges `boundary` refuses. Now a corner that it misses by less than `ON_CURVE` tolerances and by under `CUBIC_ERROR` = 3% of the sag
  of its chord (no unit; plates 0.03 to 1.3%, the kinks of the text under model E 8 to 28%) is a node and the curve is made again: squircle 4 to 8, lobed 7 to 10, wavy 5 to 9 of 10, polygons of arcs and
  chamfered plates unchanged, the same for 1.5% to 6% (model E: one wall more at 3% and 6%, none at 1.5%). Without the 3% model E text joined across its corners (OpenCASCADE's default integral of
  the planar face off by 4%, volume 1.7e-3). **On real parts it changes little**: the 46 parts at three meshes, the seven models and the dev half give the same files but model E (192,651 to 192,646 faces,
  valid), and 200 meshes of the 20 parts with such walls (10 deflections) change once, CAD part 7 2,000 to 1,753 faces, valid, never the other way; CPU within 0.05%. Not done: an outline with one edge
  more than 4 times those beside it (a chord of a flat stretch) is cut there, its wall refused (3 of 10).
