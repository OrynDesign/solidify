# Tolerance, noise and position

> Local names in this page: model A is a small bracket with counterbored and countersunk holes and a notch with a fillet; model B is a hollow part (3 solids and 1 void) with a thin slit; model C is a part with rounded corners and bores that blend into fillets; model D is a clamp-like part with a stepped arched bore and filleted tab rims; model E is a hull-shaped organic model whose coordinates are rounded to a micrometre; model F is a large part with a network of thin fillets; `corpus part N` is one of the 65 meshes of the maintainer's corpus. The models are not part of the repository: see [models.md](../models.md).

What the tolerance of the recognition is, what the position of a part does to it, the rules that came out of it, and what is
left.

## The question

The files of the real reference models sit far from the origin (model A and model B at x = 120..175 mm, model C at y = -152..-84,
model D at x = 574..604) and recognise worst. A synthetic part went from 29 faces at x = 0 to about 8,750 at x = 110..210.
Everything the recognisers decide depends on one number, `planar::tolerance`: four units in the last place of the largest
coordinate (`4 * f32::EPSILON * largest`, at most a thousandth of the size), that is 4 to 8 spacings of the `f32` numbers at that
coordinate. It grows with the position, and so do all the limits written as multiples of it (`ROUGH`, `STRICT`, the sliver
limit, the move of a node, the radii of the alignment).

## What was measured, and what it says

Method (the scripts were scratch; the method is all that is needed to redo it): read a binary STL, move every vertex by an
exact amount computed in `f64` and rounded once to `f32` (what an exporter that wrote the part there would have done), run
`solidify info --report` (the recognition without writing the STEP file) and read the face report. Models: the real ones and the
parts of `scripts/make_parts.py`, plain and turned.

- **The position moves the faces of a real model only through the tolerance, and always the same way: a larger tolerance,
  fewer faces** (model E -23%, model F -24% at +600 mm, with the deviation growing 10 to 13 times, model E 1.8e-4 to 2.4e-3). It
  is curved facets merging into planar polygons of two or three triangles while the cylinders and cones stay as they were: not
  recognition. With the tolerance of the original place forced on the shifted copies the faces are the same at every position.
- **The noise of a file does not shrink when the file is moved towards the origin; the tolerance does.** model D at the origin
  (tolerance 1.3e-5, noise 3e-5) is 11,026 faces instead of 8,693; the `offset` part (numbers on a grid of 6e-5) turns its
  cylinders into free-form walls. A tolerance below the noise of the numbers splits what is flat.
- **Turned parts collapse in bands of the tolerance, not of the position** (29 faces at 3e-5..8e-5 and 1.6e-4..3e-4, about 8,750
  at 9e-5..1.3e-4 and 4e-4..6e-4): the bands belong to the mesh and the old rule fell into them at some positions.
- Sweeping the tolerance on the real models changes the faces smoothly and slowly: nothing in them is a tolerance problem.

**The mechanism of the collapse.** The first triangle of a sphere beside a facet of a cylinder is a sliver (0.196 by 0.046 mm,
two corners on the plane of the facet to 1e-6 and the third 4.4e-5 off). `planar::grow_at` takes the triangles whose corners
are within the tolerance of the plane of the region and releases at the end the small ones (below 5% of the area of their region)
that are farther than half of the tolerance. At 8.0e-5 the sliver stayed out; at 9.43e-5 it was taken in: 17 of 739 facets had
three or four triangles instead of two, the strips of the cylinders were no quads and all 13 cylinders and 9 spheres were lost.
At x = 200 mm the whole collapse hangs on three triangles of about a hundred facets.

## The rules

**The limit of a small triangle follows the noise** (`planar.rs`, `precision.rs`): `min(SLIVER_DISTANCE * tolerance,
SLIVER_NOISE * noise)` with `SLIVER_DISTANCE = 0.5`, **`SLIVER_NOISE = 2`** and `noise` = `Regions::noise` =
`max(precision::noise_bound, 0.87 * Mesh::resolution)`.

- `precision::noise_bound`: half the length of the vector of the `f32` spacings at the largest coordinate of each axis (each
  coordinate is off by at most half a spacing; along the normal of any surface the three halves add up to at most that length).
  A part at the origin has a bound of a few millionths of a millimetre, the same part 600 mm away thirty millionths.
- The constant 2 is the corner's own rounding plus the fitted plane's. Calibrated on 44 parts at 12 positions: 4 and 3 leave the
  collapse, 1.5 breaks a part (a flat sliver is rejected), 1 breaks 73 of 358; what is left at 2 is the noise limit itself.
- **The noise is that of the whole mesh, not of the triangle.** A limit from the numbers of each triangle rejects the jittered
  flat faces of `noise_below_the_tolerance_does_not_split_a_face` and adds faces to model A, model C and model F: a program
  that turns and moves a mesh in `f32` leaves every vertex off by the rounding at the size of its largest numbers, also those
  that end near the origin.
- Effect on the real models: at most 0.4% more faces (small triangles 3 to 4 noise bounds off the plane of their face, merged
  before, free now), deviation and STEP size unchanged.

**The limit for the corners on a boundary** (`Regions::boundary_tolerance` = `precision::boundary_limit(tolerance, size,
resolution)` = `max(tolerance, min(3.3e-5 * size, 14 * tolerance), 2 * resolution)`, `size` the diameter of the part: see below).
A corner on the edge where a surface meets another, or where two cross, is farther from either than a corner inside it, because
the exporter puts the nodes of such an edge on its chords: 1.3e-4 to 3.6e-4 in model A, 5e-4 to 8.6e-4 in model D, 3e-4 to 1e-3
on the thin fillets of model F, that is 2e-6 to 2.6e-5 of the size of the part. These do not follow the position, so a
multiple of the tolerance alone is not their measure, and they follow the size and not a unit: the limit was
`min(1e-3 mm, 3e-5 * diagonal)`, and
a part ten times as big lost its curved faces (model A at x10: 437 faces instead of 76). The share of the size alone is too wide for a
big part, though: 3.3e-5 of 194 mm is 6.4e-3, and what that lets in is not the chord of an exporter but another surface (corpus part 1:
seven rings of cones 0.05 to 0.17 mm wide, one cone of 0.014 mm2 whose wire crosses itself, a solid that OpenCASCADE refuses;
corpus part 2: 1,381 faces for 1,000, 24 of its 30 cylinders gone). So the limit is also capped at **14 tolerances**: the 1e-3 mm ceiling
that it had, written without a unit (the tolerance is `4 * f32::EPSILON * largest coordinate`, 4.8e-5 to 9.5e-5 mm for a part that
reaches 100 to 200 mm, so 14 of them are 0.7e-3 to 1.3e-3 mm; it follows the unit of the part as the size does).
`Regions::tolerance` stays the tolerance of the interior. The boundary limit is read by `bands::march_pass` (corners on an edge a
marched group shares with another unit), by `nurbs_faces.rs` (the blends) and by `brep.rs` as the ceiling for the corners and
chords of a face that ends against anything (`chords.rs`); what the corners let in are off is measured like every other corner
(`Brep::max_distance`) and declared in the file. A chord may be off by twice the limit at most (`CHORD_CAP_OVER_BOUNDARY`, a cap
of 2e-3 mm before), so the file declares at most 2.64e-4 of the size (`scripts/check_golden.py` holds every model under 3e-4 of
its diagonal).

**The lattice of a binary file** (`precision::lattice_step`, `Solid::lattice_only`). Every `f32` coordinate of model E is
the number nearest to a multiple of 0.001 mm (0.1% to 6% for every other model at that step): the mesh was rounded to a micrometre
before it was stored, every vertex off the surface by up to 5e-4 on each axis, so no tolerance of a few ulps can hold on its tilted
faces. `lattice_step` takes the coarsest of 1, 2 and 5 times the powers of ten from 0.1 to 1e-5 on which all but a thousandth of
the coordinates lie, needs 64 numbers, ignores a step finer than 8 spacings of the numbers, and rejects a coarsest lattice that is
more than a ten-thousandth of the diagonal (a grid the part was designed on, a block of whole millimetres). `prepare` makes it the
`Mesh::resolution` of the solid when the reader gave none, so the noise, the boundary limit and the second look with the coarser
tolerance of a rounded file (`Solid::brep`, at most 80% of the faces and no vertex farther than the tolerance, as for the digits of
a text file) follow it.

**Model E is not improved by the lattice, on purpose.** The second look at 2e-3 takes 3.6 s against 0.3 s and gives -68% faces
(61,316) and a 66.7 MB STEP, with a deviation of 0.016 mm at most (1.8e-4 now): eight times the tolerance, the cap of `MAX_MOVE`,
so the guard refuses it. What a larger tolerance gives are polygons, not recognition of the hull, which is free-form (the way to
a light model E is B-spline patches). A mesh on a lattice with more than 60,000 triangles (`LATTICE_PASS_LIMIT`) is therefore not
searched a second time; text files always get the second look. A box of 40 x 30 x 20 mm with every edge rounded and its numbers
rounded to a micrometre goes from 1,302 flat faces to 26 (6 planes, 12 cylinders, 8 spheres).

**A tolerance for lightness is recorded, not built.** A larger tolerance at far positions merges curved facets into polygons: a
face count bought with geometry, and a strip of facets that has become polygons blocks the recogniser. It must not become an
accident of the position; if a lighter STEP at the price of geometry is wanted, it is a deliberate, opt-in, lossy option with a
declared tolerance (decided against for model E).

## The same result at any size, turn and place (2026-11-23)

`scripts/check_invariance.py` converts a part as it is, turned by two angles, times 0.1, 10 and 25.4, and (for a quantised file)
re-rounded; a rule without a unit gives the same faces to within 10%. On the 46 models of the real set, the twelve shapes and the
`dev` half of the corpus it found 28 of 231 copies off by more than that (15 models); after the changes below 19 of 240 (8 models,
with the copy that is the same numbers as a binary file): the copies off in scale went from 16 to 7 (x0.1: 8 to 2) and those off
by a turn stay 11. Of the 19, 6 are a text file against its binary copies (corpus part 3) and 4 are corpus part 4. On the 44 models of the scan
of the boundary limit (each as it is, turned, times 0.1 and times 10) sw-dev has 20 copies of 132 off and the largest uncertainty
declared is 9.8e-4 of the diagonal (9 files over the 3e-4 of the golden rule); the limits of this commit 9 and 2.7e-4 (none). The
causes, one by one:

- **Limits in millimetres.** The boundary limit (`min(1e-3, 3e-5 * diagonal)`) and the cap of a chord (2e-3) were lengths: a part
  ten times as big lost its curved faces (model A at x10: 437 faces for 76, model D 8,489 for 1,834) and one a tenth the size
  accepted chords ten times as far off in proportion (corpus part 5, corpus part 6, corpus part 7, corpus part 8, corpus part 9 and model B at x0.1, with a declared
  uncertainty 30 to 4,000 times larger, and corpus part 6 not even a valid solid for OpenCASCADE). Both follow the size now (above). The
  other lengths in the path of the recognition: the least radius of a fitted surface (50 boundary limits, was 0.05 mm), the digits
  of the vertices of a file with chords (3e-6 of the size, was 7 decimals), the steps of the lattice (the ones, twos and fives and
  the inch of every power of ten between the size of the part and the spacing of its numbers, was a list from 0.1 to 1e-5, so a
  part in metres had none). Left as they are, on purpose: `MIN_UNCERTAINTY` (1e-7, the confusion distance of the CAD kernels that
  read the file) and `LATTICE_PASS_LIMIT` (60,000 triangles, a budget of time).
- **The size is the diameter.** A limit that is a share of "the diagonal" must not change when the part is turned: the box round a
  part turned about three axes is up to 43% larger (corpus part 10: 171 mm, 244 turned), and the faces moved with it (model A turned: 256 faces
  for 76). The size is the longest line between two vertices (`precision::diameter`, three sweeps), the same turned or moved.
- **The boundary limit has a cap in tolerances, and why.** The first version of the limit was `max(tolerance, 3.3e-5 * size)`, and
  the 28 unseen parts of the corpus found what it lets in on a big part: corpus part 1 (194 mm across, limit 6.4e-3) was no valid solid
  and corpus part 2 had 1,381 faces for 1,000 (a cone of 0.014 mm2 whose wire crosses itself; seven rings of cones 0.05 to 0.17 mm wide).
  No share of the size can be right for both that part and model D: model D (30 mm) needs 8.6e-4 for the corners of
  its tab rims, 2.9e-5 of its size, and corpus part 1 must stay under about 2e-3, 1.0e-5 of its. The exporters deviate by a length (model A
  3.6e-4 mm, model D 8.6e-4, model F 1e-3), not by a share of the part, and a rule without a unit has only the numbers to look
  at: the tolerance is the scale of the coordinates, and the cap of the old 1e-3 mm is **14 tolerances**. Measured with the knob
  `K` (44 models, each as it is, turned, times 0.1 and times 10; faces of the copy as it is against sw-dev): K 14 is the middle of
  the window. Corpus part 2 has 1.47 for K 6 and 8, 0.89 at 10, 0.94 at 12, 1.01 at 14, 0.99 at 16, 0.90 at 20, 1.35 at 28 and 1.38
  without the cap; corpus part 1 is 1.00 from 6 to 16, 0.97 at 20, 0.86 at 28 and 0.66 without it; corpus part 4 0.96 at 40 and 0.78 without
  it; corpus part 5 0.79 without it, 1.00 up to 40; corpus part 11 is 0.83 up to 12, 0.84 at 14 and 16, and 1.00 from 20 (fewer faces, not worse).
  So the window is 10.5 to 20 (9 to 24 if only a rise counts), its geometric middle 14.5; the copies of 44 models that differ by
  more than 10% from the copy as it is (turned, x0.1, x10) are 9 of 132 for K 6 to 14, 10 at 16 and 11 without a cap (the cap is
  not what moves them). The twelve parts of `scripts/truth_bench.py` (Fusion 4, Inventor 2, SolidWorks 3, ST-Developer, PTC and
  CATIA 1 each, at three mesh qualities) did not choose it: the faces found as the true ones are 74.8%, 79.8% and 78.8% (coarse,
  medium, fine) with sw-dev and 75.8%, 81.1% and 78.8% with this limit (cylinders 52 to 55%, 61 to 64% at coarse and medium, tori
  25 to 37% and 44 to 56%; against it the pegs at the fine quality, 67 to 63%, and the cut holes, 22 to 17%), and 75.2%, 79.3% and
  78.8% with K 6, 76.0%, 81.1% and 79.0% with K 40, 76.3%, 81.8% and 79.0% with no cap: none of the twelve is a big part that the
  cap protects, so they show that 6 is under the window (79.3% against 79.8% of sw-dev at medium) and that the cap costs them
  nothing that matters, and cannot tell where the window ends (that is corpus part 2 and corpus part 1).
- **What the cap costs: the limit follows the largest coordinate** (for the corners on an edge; the cap of the chords of the faces that `brep`
  builds does not, see [rounds-design.md](rounds-design.md#the-cap-of-a-chord-follows-the-size-of-the-part-not-where-it-lies): on the 46 truth
  parts, whose frames are those of their CAD, it cost 741 found curved faces). The tolerance is four units in the last place of the largest
  coordinate, so a cap of 14 of them is a limit that follows the position, where the share of the size does not. Near the origin
  it is no cost: the 44 models moved to the centre of their box give the faces of sw-dev within 10% in every case (median 1.000;
  model A, model D, model C and model B are as broken centred in sw-dev as here: 476 faces for model A, 76 where it sits).
  Far from it the cap does not bind: the same models moved ten diameters from the origin give the same faces as with no cap
  (within 2% in 44 of 44), because their tolerance is ten times larger and 14 of it is more than 3.3e-5 of the size. Against
  sw-dev 6 of the 44 differ by more than 10% (the copy that was moved of corpus part 1: 5,526 faces, nothing recognised, against 1,072
  with a declared uncertainty of 0.046 mm; corpus part 12 5,741 and 4,650; corpus part 4 735 and 501; corpus part 13 5,416 and 3,239; corpus part 5 3,839 and
  2,874; corpus part 2 927 and 1,376), and the copies that are moved are off their own original in 19 of 44 in sw-dev and in 21 here: the
  noise of the numbers there is real (the file is rounded to 1e-4 mm), but the limit that follows it is a jump of the same kind as
  corpus part 1 at the origin and not a smooth cost, and a limit that is a property of the mesh and not of the numbers (a least width of
  the curved faces that it lets in, as the least radius is 50 limits) would replace the cap; it is not built. Parts of the unit
  tests that sat at the origin with chords a share of their size off (a rounded sector of 20 mm, the arcs of 6) have moved to
  `testutil::on_the_plate`, a hundred millimetres from it, for the same reason.
- **In `--nurbs`** the limit is the one the blends read (`nurbs_faces.rs`, the size is the diameter too:
  [nurbs-design.md](nurbs-design.md)), and the B-spline guard of fidelity that came after it keeps its numbers: model B, model C and model A have the faces they had, model D 762 for 610, the 28 models of the `dev` half 153,540 faces for
  153,618 (none rises by more than 5%, corpus part 11 falls by 11%), the ten parts of `truth_bench.py` (coarse and medium) 65.9% and 68.3%
  right faces for 65.9% and 69.1%, and `check_fidelity.py` passes the same 16 of 20 outputs (the same four fail), its worst ratios
  the same (0.681 and 0.546). Model D is a ridge of the limit and not a trend: with a share of its size from 3.0e-5 to
  4.0e-5 it has 648, 652, 762, 718, 939, 833, 744, 1,128 and 806 faces in `--nurbs` (3.3e-5 is the third) and 2,643, 1,746, 1,768,
  1,921, 1,925, 1,928, 2,199, 2,414 and 1,807 in the default mode, and 610 and 1,736 with the limit that was.
- **What was tried and is not in.** `cylinder::ROUGH` (the corners that a growing cylinder takes, in tolerances) from 3 to 4: the
  corners that an exporter puts on the edge of a cylinder are off by its mesh, 2.4e-4 in model A, while the tolerance follows the
  largest coordinate and goes from 8.4e-5 to 7.4e-5 as model A is turned, so three tolerances are under the corners for one turn (256
  faces for 76) and 3.2 is enough; but corpus part 8 goes from 1,864 to 2,666 faces at 3.9 (and one of its turned copies at 3.4) and
  corpus part 3 from 288 to 348 at 3.4, so between model A (3.2) and the others (3.3) there is a window a tenth wide, not a plateau, and 3
  stays. A floor of the tolerance as a share of the size (the first idea: the numbers of a part near its origin are so fine that
  four units in the last place are a millionth of the part): it mends corpus part 10 (2,115 faces, and 1,631 and 1,304 turned, all 954
  with a floor of 3e-7) and, at 1.4e-6, model A, but from 3e-7 the position test `every_position_..._far_ascii_part` fails (a slab with
  a rounded top edge), from 9e-7 a clean synthetic block with a rounded corner has 11 to 16 faces instead of 7, and from 1e-6
  corpus part 8 goes from 1,864 to 2,660 faces and corpus part 14 from 46 to 63..75: the floor treats as flat what a fine mesh makes round. And
  `SLIVER_NOISE` 6 instead of 2: it makes corpus part 4 the same in every copy (3,787, 1,468, 1,898 faces turned become 722, 722, 598)
  and brings back the collapse of the position battery (a sliver of 4e-5 beside a facet at 200 mm is taken in: 2,266 faces for 3
  at `solid::a_part_with_slivers_at_its_fillets_comes_to_the_same_faces_wherever_it_sits`).
- **What is left**, and is not a constant: the noise bound steps by two where the largest coordinate of an axis passes a power of
  two (corpus part 4, corpus part 11, corpus part 15: a turn takes them over the step, and the faces move by tens of per cent); the faces of model D are a ridge of the boundary limit, not a plateau (2,114, 2,643, 2,182, 1,819, 1,746, 1,698 and 1,768 faces for a limit
  of 2.9e-5 to 3.3e-5 of its size, and 769, 1,542, 741, 1,059, 990, 908 and 768 with `--nurbs`; 3.3e-5 puts both in the band of
  the golden rule, 1,768 and 768, and so does 4e-5, 1,807 and 796); the rounding of the numbers is a variable of its own (corpus part 16 is
  188 faces and 110, the same as 2^k times its size but not at x5 or x10, and a rotation); and a text file is not the binary of
  the same numbers (corpus part 3: 288 faces and 452).

## Tried and not worth it

- **A tolerance rewritten as K times the noise** was skipped: K 0.5 to 1 keeps every CAD-like part, 0.25 breaks 25 runs, 1.5, 2
  and 4 break 13, 15 and 28 at +600 mm. The old rule is K = 8..10 noise bounds on the real models and sits at the top edge of the
  window, so a rewrite gains nothing and cannot lower the tolerance without costing the real models faces.
- **Merging planar faces that fell apart** is negative: in the real models no adjacent pair of planar regions can be merged by the
  rule of the growth; the pairs at two to eight tolerances are facets of curves, and `repair.rs` removed only 0.2% of triangles
  with no effect on the faces.

## What is not solved

- **A binary STL far from its origin.** The turned `domed` and `rounded_box` at 1,000 mm are about 2,000 faces (29 and 26 at 0,
  100 to 900, 1,500, 2,000 and 3,000 mm): a collapse in bands of the tolerance that the positions of the battery do not hit; the
  same parts as ASCII with nine digits are 29 and 26 at 0, 600, 1,000 and 2,000 mm. Text with seven digits or fewer is a toss-up
  (text formats are centred: `position.rs`, [3mf-audit.md](3mf-audit.md)).
- **The `offset` part** (numbers on a grid of 6e-5, below the noise): 10 faces at its place, 134 at +100 mm in y or z.
- **A quantised file rounded to a micrometre is no cure for a finely meshed part**: five of eight parts of `make_parts.py` so
  rounded stay broken. A quantised and turned part (about a skew axis) gives 26 faces with nodes 1.3e-2 off, which the guard
  refuses: the node move of tangent junctions is capped at eight tolerances, which the lattice tolerance inflates; a cap that
  follows the noise would pass the guard but contradicts the boundary limit and needs deciding with the owners of `brep.rs`.
- **The pinch fan cut was not built.** A region whose outline touches itself at one vertex (two or more separate fans of its
  triangles meet there) is no disc with holes, and `brep::build` gives the WHOLE region up, so its triangles become faces of one
  triangle. A synthetic plate loses hundreds; the real models only a handful (under 30 triangles a model). The plan, if it is
  needed: at the end of `grow_at` count, for every region, the outline edges that end at each vertex (two for an ordinary corner,
  four or more for a pinch), find the fans round the pinch vertex, release every fan but the largest, repeat at most four
  rounds; check model E too (OpenCASCADE reads 21 more planar faces than are written: perhaps self-touching outlines, a vertex
  of one loop on an edge of another is not caught).
- Whether the lattice step should also reach the STEP writer (a file with three decimals needs no more digits) is open.

## How it is tested

`precision` (spacing of the `f32` numbers, noise bound, boundary limit, lattice step in its cases), `planar` (a strip of a slab at
110 mm; a pin with a sliver of its dome beside every other facet at 0, 100 and 200 mm; a sliver flat to the noise at 0 to 600 mm),
`solid` (the same pin turned about a skew axis at 0, 100 and 200 mm; the quantised rounded box; an unrounded part and a text file
have no lattice; `second_look`). Each test fails with the old code. The check that finds this class of bug is **the position
battery** (44 parts of `make_parts.py`, plain and turned, at 0, +100, +200, +300 mm in x, +600 mm in x and in z and at
(-250, 120, 60), compared with the same part at the origin; 0 of 308 differ, and 13 of 528 with twelve positions, all the `offset`
part); see [walls-design.md](walls-design.md).
