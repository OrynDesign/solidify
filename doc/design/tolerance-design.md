# Tolerance, noise and position

What the tolerance of the recognition is, what the position of a part does to it, the rules that came out of it, and what is
left.

## The question

The real files (`samples/real-world/`) sit far from the origin (model G and the model C at x = 120..175 mm, model D at y = -152..-84,
model F at x = 574..604) and recognise worst. A synthetic part went from 29 faces at x = 0 to about 8,750 at x = 110..210.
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
  fewer faces** (model A -23%, model E -24% at +600 mm, with the deviation growing 10 to 13 times, model A 1.8e-4 to 2.4e-3). It
  is curved facets merging into planar polygons of two or three triangles while the cylinders and cones stay as they were: not
  recognition. With the tolerance of the original place forced on the shifted copies the faces are the same at every position.
- **The noise of a file does not shrink when the file is moved towards the origin; the tolerance does.** model F at the origin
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
  flat faces of `noise_below_the_tolerance_does_not_split_a_face` and adds faces to model G, model D and the model E: a program
  that turns and moves a mesh in `f32` leaves every vertex off by the rounding at the size of its largest numbers, also those
  that end near the origin.
- Effect on the real models: at most 0.4% more faces (small triangles 3 to 4 noise bounds off the plane of their face, merged
  before, free now), deviation and STEP size unchanged.

**The limit for the corners on a boundary** (`Regions::boundary_tolerance` = `precision::boundary_limit(tolerance, diagonal,
resolution)` = `max(tolerance, min(1e-3, 3e-5 * diagonal), 2 * resolution)`). A corner on the edge where a surface meets another,
or where two cross, is farther from either than a corner inside it, because the exporter puts the nodes of such an edge on its
chords: 1.3e-4 to 3.6e-4 in model G, 5e-4 to 8.6e-4 in the model F, 3e-4 to 1e-3 on the thin fillets of the model E. These do not
follow the position, so no multiple of the tolerance can cover them. Model G, the model E and the model F get 1e-3, a part of 5 mm
1.5e-4, a file rounded to 1e-3 gets 2e-3. `Regions::tolerance` stays the tolerance of the interior. The boundary limit is read
by `bands::march_pass` (corners on an edge a marched group shares with another unit) and by `brep.rs` as the ceiling for the
corners and chords of a face that ends against anything (`chords.rs`); what the corners let in are off is measured like every
other corner (`Brep::max_distance`) and declared in the file. The `3e-5 * diagonal` ceiling was the coordinator's choice.

**The lattice of a binary file** (`precision::lattice_step`, `Solid::lattice_only`). Every `f32` coordinate of `model-a.stl` is
the number nearest to a multiple of 0.001 mm (0.1% to 6% for every other model at that step): the mesh was rounded to a micrometre
before it was stored, every vertex off the surface by up to 5e-4 on each axis, so no tolerance of a few ulps can hold on its tilted
faces. `lattice_step` takes the coarsest of 1, 2 and 5 times the powers of ten from 0.1 to 1e-5 on which all but a thousandth of
the coordinates lie, needs 64 numbers, ignores a step finer than 8 spacings of the numbers, and rejects a coarsest lattice that is
more than a ten-thousandth of the diagonal (a grid the part was designed on, a block of whole millimetres). `prepare` makes it the
`Mesh::resolution` of the solid when the reader gave none, so the noise, the boundary limit and the second look with the coarser
tolerance of a rounded file (`Solid::brep`, at most 80% of the faces and no vertex farther than the tolerance, as for the digits of
a text file) follow it.

**The model A is not improved by the lattice, on purpose.** The second look at 2e-3 takes 3.6 s against 0.3 s and gives -68% faces
(61,316) and a 66.7 MB STEP, with a deviation of 0.016 mm at most (1.8e-4 now): eight times the tolerance, the cap of `MAX_MOVE`,
so the guard refuses it. What a larger tolerance gives are polygons, not recognition of the hull, which is free-form (the way to
a light model A is B-spline patches). A mesh on a lattice with more than 60,000 triangles (`LATTICE_PASS_LIMIT`) is therefore not
searched a second time; text files always get the second look. A box of 40 x 30 x 20 mm with every edge rounded and its numbers
rounded to a micrometre goes from 1,302 flat faces to 26 (6 planes, 12 cylinders, 8 spheres).

**A tolerance for lightness is recorded, not built.** A larger tolerance at far positions merges curved facets into polygons: a
face count bought with geometry, and a strip of facets that has become polygons blocks the recogniser. It must not become an
accident of the position; if a lighter STEP at the price of geometry is wanted, it is a deliberate, opt-in, lossy option with a
declared tolerance (decided against for the model A).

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
  rounds; check the model A too (OpenCASCADE reads 21 more planar faces than are written: perhaps self-touching outlines, a vertex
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
