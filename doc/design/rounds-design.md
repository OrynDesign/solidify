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

1. **A corner** that cannot be put on its surface within `Regions::boundary_tolerance` (1e-3 mm at most, 3e-5 of the diagonal)
   sends its face back to triangles: the one rule of the boundary of the whole recognition.
2. **A chord** may be off the surfaces it bounds, at its middle, by `chords::chord_limit`: 1.5 times the sag of the facets of
   those faces, never less than the boundary limit, at most 2e-3 mm. The tab rims of the model F (r 0.3 fillets of R 2) sag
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

**The rule to keep: anything that raises the declared uncertainty, or changes how positions are rounded, must re-run the
model E in OpenCASCADE** (and the model F, the model A, model G, model D and the model C, with `--solids 3 --voids 1`). It is the
only check that sees a thin face made invalid by rounding: the first version of the chords passed every test of the repository
and made the model E and the model A invalid. Also: Cargo shares one target folder between trees and judges a path dependency
fresh from the times of the files alone, so a binary built in another tree can be the one that is run for the tree under test
(it happened); touch the sources before every release build whose numbers you will quote.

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
- **Skipped above 20,000 units that nothing took** (the model E, the model A, the model B), and the work is counted in distance
  evaluations and capped, so the result is deterministic. Without the cap the model E and the model A gain about 5% fewer faces at
  3 s each, but a fifth of what is found is fragments of canal fillets and hundreds of small cylinders of radius 0.1 to 0.3 mm
  on a free-form hull; the cap is a rule.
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
- **Fragments of one fillet may come out as several cylinders** (a merge pass for adjacent fragments of one family, or leaving them
  to the B-spline patches).
- **The independent reader cannot judge the model F and the model D**, with or without fitting (a cylinder with arcs on three
  circles; a torus with a seam; a circle not exactly in the plane of its face): OpenCASCADE is the judge for them.
- Files whose numbers were quantised (a lattice) get a coarser boundary limit.
