# Tolerance, noise and position

Design note of the work of 2026-11-16 (branch `tol-dev`, by Olive). It says what the tolerance of the
recognition is, what the position of a part does to it, what was measured, the rules that came out of it
(all merged), how they are tested, and what is left. The numbers are those of that day on `sw-dev`
98472b7 and the commits after it; the claims of older documents about the tolerance are not repeated here.

## 1. The question

The maintainer's real files (`samples/real-world/`) sit far from the origin (model G and the model C at
x = 120..175 mm, model D at y = -152..-84, model F at x = 574..604) and recognise worst. An earlier
test had one synthetic part going from 29 faces at x = 0 to about 8,750 at x = 110..210. Everything the
recognisers decide depends on one number, `planar::tolerance`: four units in the last place of the largest
coordinate (`4 * f32::EPSILON * largest`, at most a thousandth of the size), that is 4 to 8 spacings of the
`f32` numbers at that coordinate. It grows with the position, and so do all the limits written as multiples
of it (`ROUGH`, `STRICT`, the sliver limit, the move of a node, the radii of the alignment).

## 2. What was measured

Method (scripts outside the repository, see section 8; the method is all that is needed to redo it): read a
binary STL, move every vertex by an exact amount computed in `f64` and rounded once to `f32` (what an exporter
that wrote the part there would have done), run `solidify info --report` (the recognition of the export without
writing the STEP file) and read the face report. Positions: the file as it is (*place*); moved towards the
origin by a multiple of 32 mm, which is exact in `f32` (*origin*: the noise of the file does not change, only
the tolerance); the model at the origin moved by +100, +300 and +600 mm along x, y and z and by (300, 300, 300).
Models: the five real ones that convert and the 22 parts of `scripts/make_parts.py`, plain and turned.

Faces (the kinds of surface are the same at every position unless said):

| model | place | origin | +100x | +300x | +600x | diag |
|---|---|---|---|---|---|---|
| model A | 192,669 | 192,669 | 185,383 | 169,307 | 148,874 | 168,008 |
| Model D | 2,888 | 2,916 | 2,893 | 2,850 | 2,836 | 2,849 |
| Model G | 503 | 526 | 505 | 502 | 500 | 502 |
| model E | 76,637 | 76,637 | 72,455 | 65,401 | 58,061 | 65,434 |
| model F | 8,693 | 11,026 | 9,508 | 9,126 | 8,671 | 9,123 |
| bracket, domed, combo, rounded_box, shaft | 17, 29, 29, 26, 10 | same | same | same | same | same |
| domed, turned | 29 | 29 | **8,768** | 29 | **8,403** | 29 |
| rounded_box, turned | 26 | 26 | 26 | 26 | 26 | 26 (8,736 at +300y) |

Deviation (largest, mm) of the real models grows from place to +600 mm by 10 to 13 times (model A 1.8e-4 to
2.4e-3). The seven other turned parts (bracket, combo, shaft, tilted, filleted, rounded_plate, chamfered) are
the same everywhere. A scan of x from 0 to 700 mm in steps of 10 on `domed` turned: 29 faces at 35 positions
and about 8,700 at 36 (x = 90..240 and 510..700); `rounded_box` turned: 24 of 71.

What it says:

* **The position moves the faces of a real model only through the tolerance, and always the same way: a larger
  tolerance, fewer faces** (model A -23%, model E -24% at +600 mm). It is merging of curved facets into planar
  polygons of two or three triangles (`recog%` 5.5 to 20.7 on the model A) while the cylinders and cones stay
  as they were (model E 15 and 24, then 17 and 26): not recognition. Model G stays at about 500 faces wherever it
  sits: its trouble is not the position.
* **One number carries it.** With the tolerance of *place* forced on the shifted copies, model G gives 503 faces at
  every position, model F 8,693, model D 2,882..2,893, the model E and the model A within 2 to 4% (the
  new rounding noise of the shifted file is a second, small effect).
* **The noise of a file does not shrink when the file is moved towards the origin; the tolerance does.**
  model F at the origin (tolerance 1.3e-5, noise 3e-5): 11,026 faces instead of 8,693; a rounded box at
  +600 mm with the tolerance of the origin: 9,062 faces; the `offset` part (numbers on a grid of 6e-5) turns
  its four cylinders into free-form walls at the origin. A tolerance below the noise of the numbers splits what
  is flat.
* **The turned parts collapse in bands of the tolerance, not of the position.** Forcing the tolerance on the
  same data gives 29 faces at 3e-5..8e-5 and 1.6e-4..3e-4, and about 8,750 at 9e-5..1.3e-4 and 4e-4..6e-4,
  also on the copy moved +100 mm in y: the bands belong to the mesh and the old rule fell into them at some
  positions.
* **Tolerance sweep on the real models at their place** (tolerance times 0.125 to 8 of the 4-ulp rule): the faces
  change smoothly and slowly (model G 516, 526, 505, 503, ..., 494; model A 196,548 at 0.125, 192,669 at 1, 165,120
  at 8), the deviation with them (model A 2.3e-5 to 1.5e-3). Nothing in them is a tolerance problem.

## 3. The mechanism of the collapse

The first triangle of a sphere beside a facet of a cylinder (in the OpenCASCADE mesh: 0.196 by 0.046 mm, two
corners on the plane of the facet to 1e-6 and the third 4.4e-5 off, its normal 1.0e-3 radian away) is a sliver.
`planar::grow_at` takes the triangles whose corners are within the tolerance of the plane of the region and
releases at the end the small ones (below 5% of the area of their region) that are farther than half of the
tolerance. At 8.0e-5 the limit was 4.0e-5, the sliver stayed out; at 9.43e-5 it was 4.7e-5 and the sliver was
taken in: 17 of 739 facets had three or four triangles instead of two, 54 triangles changed region, the strips
of the cylinders were no quads and all 13 cylinders and 9 spheres were lost. At x = 200 mm the whole collapse
hangs on three triangles of about a hundred facets. With the limit held at an absolute 1.5e-5 or 2.5e-5 mm,
independent of the tolerance, the same data gives 29 faces at every tolerance from 3e-5 to 1e-3.

## 4. The rules (merged into `sw-dev`)

### 4.1 The limit of a small triangle follows the noise (`planar.rs`, `precision.rs`)

The limit is `min(SLIVER_DISTANCE * tolerance, SLIVER_NOISE * noise)`, with `SLIVER_DISTANCE = 0.5` as before,
**`SLIVER_NOISE = 2`** and `noise` = `Regions::noise` = `max(precision::noise_bound, 0.87 * Mesh::resolution)`:

* `precision::noise_bound(vertices)`: half the length of the vector of the `f32` spacings (`precision::spacing`)
  at the largest coordinate of each axis. Each coordinate is off by at most half a spacing; along the normal of
  any surface the three halves add up to at most that length (Cauchy-Schwarz). A part at the origin has a bound
  of a few millionths of a millimetre, the same part 600 mm away thirty millionths.
* The constant 2 is the corner's own rounding plus the fitted plane's, one bound each.
* A text file written with few digits has `0.87 * step` (a corner is off by up to `sqrt(3) / 2` of a step); there
  half of the tolerance is the smaller and nothing changes. The lattice of a binary file works the same way
  (4.3): for the model A the limit is half of the tolerance again.
* **The noise is that of the whole mesh, not of the triangle.** A limit from the numbers of each triangle (and
  one from the normal of its plane too) was tried: it rejects the jittered flat faces of
  `noise_below_the_tolerance_does_not_split_a_face`, and adds 24, 37 and 160 faces to model G, model D and the
  model E. A program that turns and moves a mesh in `f32` leaves every vertex off by the rounding at the size of
  its largest numbers, also those that end near the origin.

Calibration of the constant (44 parts of `make_parts.py`, plain and turned, at 12 positions; pairs whose faces
differ from the part at its place with the old rule): old rule 31; constant 4: 30; 3: 29; 2.5: 29; **2: 28**;
1.5: 29 (`dee` turned breaks: a flat sliver is rejected); 1: 73 of 358. At 2.5 the x-scan of `domed` turned still
fails at 35 of 71 positions, at 2 at 5, at 1.75 at 4. What is left at 2 is the noise limit (at 600 mm the noise,
6e-5 per coordinate, equals the offset of the sliver, which no distance can tell from noise) and other
mechanisms (`oval` and `offset`, section 8). Real models at their place, faces against the same `sw-dev` without it:
Model A +78, model D +4, model G +2, model E +57, model F +23 (at most 0.4%), recognition -0.1 to -0.3 points,
deviation and STEP size unchanged: small triangles 3 to 4 noise bounds off the plane of their face, merged
before, free now (model G: two of 0.037 mm2 at 3.8e-5). Accepted by the lead.

### 4.2 The limit for the corners on a boundary (`Regions::boundary_tolerance`)

A corner on the edge where a surface meets another, or on the curve where two cross, is farther from either
than a corner inside it: the exporter puts the nodes of such an edge on its chords. Measured by Scarlet on model G
(1.3e-4 to 3.6e-4 off, tolerance 8.4e-5) and model F (5e-4 to 8.6e-4, 2.9e-4), by Indigo on the thin fillets
of the model E (3e-4 to 1e-3, 2.4e-5). They do not follow the position: moved by exact shifts, the same corners of model G are
off by the same amount (1.34e-4 and 1.27e-4 at place and 100 mm further) while the tolerance goes from 8.4e-5 to
5.5e-5, and 1.9e-5 at the origin. So no multiple of the tolerance can cover them.

`Regions::boundary_tolerance` = `precision::boundary_limit(tolerance, diagonal, resolution)` =
`max(tolerance, min(1e-3, 3e-5 * diagonal), 2 * resolution)`: model G, the model E and model F (33 mm) get 1e-3, a
part of 5 mm 1.5e-4, a file rounded to 1e-3 gets 2e-3. `Regions::tolerance` stays the tolerance of the interior,
with its name and meaning. The field is read where a corner on a boundary is judged. It was `#[allow(dead_code)]`
when this note was written and nothing changed in the output; since the merges of 2026-11-16 two places read it:
`bands::march_pass` judges a corner on an edge that a marched group shares with another unit against it (the
countersink in the wall of a counterbore of model G, [walls-design.md](walls-design.md) 4.5), and `brep.rs` uses it as the
ceiling for the corners and the chords of a face that ends against anything (`chords.rs`, which sends the face back to its
triangles when a corner cannot be put on its surface within it). What the corners let in are off is measured like every
other corner (`Brep::max_distance`) and declared in the file (uncertainty, `Deviation:` line): nothing else has to be told.

### 4.3 The lattice of a binary file (`precision::lattice_step`, `Solid::lattice_only`)

Lilac found that every `f32` coordinate of `model-a.stl` is the number nearest to a multiple of 0.001 mm
(0.1% to 6% for every other model at that step): the mesh was rounded to a micrometre before it was stored, every
vertex off the surface by up to 5e-4 on each axis, so that no tolerance of a few ulps can hold on its tilted
faces. The axis-aligned faces are exactly flat (spread 0 to 2 ulp), the big tilted planes of the other files are
1 to 5 times the rounding bound, the model A 340 times.

`lattice_step` takes the coarsest of 1, 2 and 5 times the powers of ten from 0.1 to 1e-5 on which all but a
thousandth of the coordinates lie (a number lies on a lattice when it is the `f32` nearest to a multiple of the
step), needs 64 numbers, ignores a step finer than 8 spacings of the numbers (every number lies on it by chance)
and rejects a coarsest lattice that is more than a ten-thousandth of the diagonal (a grid the part was designed
on, a block of whole millimetres: it is not read as a finer one either). `prepare` makes it the `Mesh::resolution`
of the solid when the reader gave none, so the noise of 4.1, the boundary limit of 4.2 and the second look with
the coarser tolerance of a rounded file (`Solid::brep`, at most 80% of the faces and no vertex farther than the
tolerance, as for the digits of a text file) follow it. One pass over the numbers, a few milliseconds on the model A.

**The model A is not improved, on purpose.** The second look at the tolerance 2e-3 (two steps) takes 3.6 s against
0.3 s the first time (all in `shapes::find` on the noisy hull of 158,000 triangles; the builds are 0.3 s) and
gives 47,139 regions, built 61,316 faces (-68%: 37,476 planar, 105 cylinders against 2, 4 cones, 5 free-form), a
STEP of 66.7 MB (150.4), a deviation of 0.016 mm at most and 0.0029 on average (1.8e-4 and 6e-6 now). Its largest
vertex distance is 1.6e-2 = eight times the tolerance, the cap of `MAX_MOVE`, so the guard refuses it and the
output is unchanged; the polygons are what a larger tolerance does (section 7), not recognition of the hull, which
is free-form (the way to a light model A is B-spline patches). A mesh on a lattice with more than 60,000 triangles
(`LATTICE_PASS_LIMIT`, `second_look`) is therefore not searched a second time, so the model A costs no more than
before; text files always get the second look. A box of 40 x 30 x 20 mm with every edge rounded, its numbers rounded to
a micrometre (`testutil::quantised`): 1,302 flat faces before, 26 after (6 planes, 12 cylinders, 8 spheres), the
same at 5e-4 and 2e-3. **Known gap:** the same part turned about a skew axis is not recognised: its coarse result is
26 faces but with nodes 1.3e-2 off (tangent junctions between a plane and a cylinder, moved up to eight tolerances,
the coarse one being 2e-3), which the guard refuses.

## 5. Tests

* `precision`: spacing of the `f32` numbers, noise bound (follows the coarsest axis and the size of the numbers;
  signs and order do not matter; no vertex, no noise), boundary limit (model G, model E, model F, small part,
  position-free, never below the tolerance, rounded file), lattice (three steps, a mesh that was not rounded, a
  design with round numbers, a few numbers off and many, finer than the numbers, a block of millimetres, too few).
* `planar`: a strip of a slab at 110 mm is two triangles at 0.4 tolerances and four at 0.15; the 96 facets of a pin
  with a sliver of its dome beside every other one stay two triangles at 0, 100 and 200 mm; a sliver that is flat to
  the noise stays at 0, 100, 200 and 600 mm; the regions carry both limits.
* `solid`: the same pin, turned about a skew axis and moved to 0, 100 and 200 mm, is three faces (it was 2,258 at
  200 mm); the quantised rounded box above; an unrounded part and a text file have no lattice; `second_look`.
* `testutil` gained `pin_with_sliver_dome` and `quantised`. Each new test fails with the old code.

## 6. Evidence that was kept out of the code

* **A tolerance rewritten as K times the noise (plan (a)) was skipped.** K window (tolerance = K times the 4-ulp
  rule, with the new sliver rule, 44 parts at 4 positions): K 0.5 to 1 keeps every CAD-like part, 0.25 breaks 25
  runs (the noise is above the tolerance), 1.5, 2 and 4 break 13, 15 and 28 at +600 mm (the tolerance swallows
  geometry). The old rule is K = 8..10 noise bounds on the real models and sits at the top edge of the window,
  so a rewrite gains nothing and cannot lower the tolerance without costing the real models faces.
* **Stage 3, planar faces that fall apart: negative.** In the five real models no adjacent pair of planar regions
  can be merged by the rule of the growth (0 at one tolerance; 37..52 pairs at two, 247..549 at eight, all regions
  of two or three triangles whose normals are 2e-3 to 8e-3 rad apart: facets of curves). The 9,512 pairs of
  the model E are not pieces of flat faces. Repair (`repair.rs`) removed 17 triangles of model D (0.2%) and
  563 of the model A (0.25%) with no measurable effect on the faces.
* **Noise of the real files**: see 4.3; flat axis-aligned faces are exact, so the f32 noise bound is the right
  scale for them.

## 7. A tolerance for lightness (recorded, not built)

At far positions the larger tolerance merged curved facets into planar polygons: the model A has 23% fewer faces
at +600 mm, the model E 24%, and the deviation grew 10 to 13 times, up to 2.4e-3 mm. That is a face count bought
with geometry, and a strip of facets of a cylinder that has become polygons blocks the recogniser. It is not done
on purpose and must not become an accident of the position. If the maintainer wants a lighter STEP at the price of
geometry, it is a deliberate, opt-in, lossy option with a declared tolerance, not a side effect of where the
model sits (the lead decided against it for the model A: the lattice pass above would give -68% faces and 66.7 MB at
0.016 mm).

## 8. Hand-over (Olive leaves; Scarlet and Indigo take it on)

**State on 2026-11-16, after the day's merges** (`sw-dev` 1bb2ef1; written by the documentation round from the code,
[walls-design.md](walls-design.md) section 2, [3mf-audit.md](3mf-audit.md) section 4 and a few runs of the binary of the lead's
gate; the text below this paragraph is the hand-over as Olive wrote it, before the rescue, the lattice and the oval fix were
all in):

- *The rescue is in* (`5c5d86e`, `cylinder.rs`: `slivers`, `Trim`; walls-design 4.3). A facet that has a sliver of another
  surface stays in its strip and the sliver is asked to be taken out; the older rescue still runs when a group is refused. The
  turned `domed` at +100 and +200 mm, 8,768 and 8,756 faces, is 29.
- *`lattice_step` is in* (4.3). The model A is not improved, on purpose. It is no cure for a finely meshed part rounded to a
  thousandth of a millimetre: tried with the binary of the gate, five of eight parts of `make_parts.py` so rounded stay
  broken (`combo` 10,505 faces, `domed` 13,111, `filleted` 22,428, `tilted` 3,112, `shaft` 695; the `bracket` keeps its 17 faces
  with its cylinders as free-form walls; `chamfered` and `stepped` are as before).
- *`boundary_tolerance` is read* (4.2), by `bands::march_pass` and by `brep.rs` (the chords): it is no longer dead code.
- *The ovals are fixed* (`cd338dd`, walls-design 4.6): 4 faces at +300 and +600 mm.
- *Text formats are centred* (`position.rs`, 3mf-audit section 4): ASCII STL, PLY text and `double`s and 3MF are read about a
  round centre and the finished B-rep is moved back; the rounded box as text at (600, -250, 15) is 26 faces (8,510 before).
- *The battery now.* 0 of 308 conversions differ from the same part at the origin (44 parts, plain and turned, at 0, +100,
  +200, +300 mm in x, +600 mm in x and in z and at (-250, 120, 60)); with the 12 positions of section 2 (528 runs) 13 differ, all
  of them the `offset` part (walls-design section 2).
- *What is not solved.* The `offset` part (numbers on a grid of 6e-5, below the noise). **A binary STL far from its origin**: tried
  again with the binary of the gate, the turned `domed` and `rounded_box` at 1,000 mm are 2,001 and 2,039 faces (8,132 and 8,173 with
  the build of `f61c972`), `domed` is 999 at 1,100 mm, and both are 29 and 26 at 0, 100 to 900, 1,500, 2,000 and 3,000 mm: a collapse
  in bands of the tolerance that the positions of the battery do not hit; the same parts written as ASCII with nine digits are 29 and
  26 at 0, 600, 1,000 and 2,000 mm. Text with seven digits or fewer is a toss-up. The quantised and turned part (item 3). The pinch fan
  cut was not built (walls-design 4.7). The lossy tolerance of section 7 is still not wanted.

**Merged** (when Olive wrote this): the sliver rule (4.1), `boundary_tolerance` (4.2), the lattice (4.3), with their tests. Scarlet's
`Trim` rescue in `cylinder.rs` fixes the same collapse from the other side (his strip of 960 facets test); when it is in,
the position battery below should be run once with both (done: see above).

**Not done**

1. **The pinch fan cut** (`planar.rs`). A region whose outline touches itself at one vertex (two or more separate
   fans of its triangles meet there) is no disc with holes: `brep::build` (`attempt`, the loop that checks
   `ring.len() < 3`, two outer loops, a loop without area and `nodes.windows(2).all(|w| w[0] != w[1])`, "no vertex
   used twice", about lines 1527..1578) gives the WHOLE region up and its triangles become faces of one triangle.
   Lilac's plate `<scratch>/work/lilac/synth/bump_d02.stl` reproduces it: the 265-triangle wall at y = 0 is one
   region at the planar stage (dump `<scratch>/work/olive/tmp/bump.planar`) and one pinch vertex, (20.0084, 0, 0), where
   a folded pair of two triangles hangs on it, demotes it to 265 faces. In the real models only 4 regions are
   pinched (model E 2 of 3 triangles, model A 2 of 10; model G, model D, model F none), so the gain there is small.
   Plan: at the end of `grow_at` (after the `LONELY` to `FREE` conversion) count, for every region, the edges of its
   outline that end at each vertex (`ends`: two for an ordinary corner, four or more for a pinch), find the fans of
   the region's triangles round the pinch vertex (two triangles are in one fan when they are neighbours across an
   edge that ends there; `Topology::sides` and `edge_triangles`), release every fan but the largest (the first
   triangle wins a tie), keep the larger piece of a region that the cut leaves in two, repeat at most 4 rounds. A draft of
   the four functions is `<scratch>/work/olive/pinch_code.rs`, never compiled or tested. Test idea: a closed mesh that
   is edge-manifold with one pinched vertex: a "C" lofted between a top outline whose two tips touch at one vertex
   and a bottom outline whose tips are 1 mm apart (walls between corresponding corners, the caps triangulated
   by hand as three quads); `Topology::build` accepts it; after the cut the top region has the larger part of the six
   triangles and the others are free, and `brep` gives a planar face of at least four triangles where it gave six
   faces of one. **Also check the model A**: OpenCASCADE reads 192,690 faces, 302,657 edges and 109,971 vertices from the
   file that has 192,669 / 302,615 / 109,950 (Mint's `verify_step.py`; 21 planar faces split by the reader, perhaps
   outlines that touch themselves); after the cut it must read back with exactly the faces it was written with, the file
   must not rely on the reader's repair. It is not known that the pinched regions are the cause: the 2 pinched regions
   of the model A are demoted, not written as faces. Look for the other self-touching outlines (a vertex of one loop on
   an edge of another is not caught by the check above).
2. **The position battery** (repeated with the rescue merged: see the state above): `<scratch>/work/olive/` has `shiftstl.py`
   (exact or rounded shift of a binary STL), `sweep.py` (models x positions, `--env`, `--tol-abs`, `--tolk`, x-scan with
   `x=100`), `battery.sh` and `battery_report.py` (44 parts x 12 positions, one run per value of the constant),
   `xscan.sh`, `table.py`, the instrumented copy of the core in `diag/` (dump of the regions, overrides of the tolerance
   and the constant, timings; build it with `cb.sh olive-diag`), `dumpio.py`, `noise.py`, `resid.py`, `splits.py`,
   `pinches.py` (analyses of the dumps) and the logs. The method is in section 2 and the part files are
   `<scratch>/work/shared/parts44/`. Remaining differences after the sliver fix alone (before the rescue, the lattice and the
   oval fix; today only `offset` is left): `domed` turned at +600x and +600z
   (noise limit), `rounded_box` turned at +600z, `offset` (numbers on a grid of 6e-5: the tolerance is below the noise
   at +100y and +100z, 134 flat faces), the two `oval`s from +300 mm (the tip facets of the ellipse are called straight
   by `extrusion.rs::runs_of`, `STRAIGHT * tolerance`; Scarlet has it).
3. A quantised and turned part (4.3, known gap): the node move of tangent junctions is capped at eight tolerances,
   which the lattice tolerance inflates; a cap that follows the noise would pass the guard but contradicts the
   boundary limit of 4.2 and needs deciding with the owners of `brep.rs`.

**Open questions**: the ceiling `3e-5 * diagonal` (model F: 1e-3 exactly) was the lead's; whether the lattice step
should also reach the STEP writer (a file with three decimals needs no more digits: Amber); the `offset` case above (the
ovals are fixed); whether a lossy opt-in tolerance (section 7) is ever wanted.
