# The size of the STEP file: where the bytes go and what the writer does about it

The maintainer's order for the optimisation of the output was: "make the `.step` file as light as
possible without losing information". This note says where the bytes of a file go (measured, not
assumed), what the writer now does about them, what is left off by default until the maintainer has
tried it in Fusion, and what was measured and not done. Written on branch `step-size-dev` (Amber,
2026-11-16); the numbers are from `solidify` built from the commits of that branch and from
`98472b7`, the writer before it, on the seven models of `samples/real-world/` (five of them
convert).

## 1. Where the bytes go

`scripts/step_stats.py` reads a STEP file (memory-mapped, one statement at a time) and says, for the
DATA section, how many entities and bytes each type takes, what the bytes are made of, how many
entities repeat another one and what a few simple savings would take out. On the files of `98472b7`:

| model | bytes | bytes per face | entities per face | DIRECTION | ORIENTED_EDGE | EDGE_CURVE | CARTESIAN_POINT |
|---|---|---|---|---|---|---|---|
| Model G | 442,429 | 879.6 | 20.9 | 22.5% | 18.4% | 9.9% | 9.2% |
| Model D | 2,394,162 | 829.0 | 18.7 | 22.9% | 17.6% | 9.8% | 7.6% |
| model F | 7,616,996 | 876.2 | 18.8 | 25.5% | 17.1% | 9.6% | 6.8% |
| model E | 61,663,636 | 804.6 | 16.8 | 23.9% | 17.1% | 9.9% | 4.7% |
| model A | 157,657,731 | 818.3 | 16.7 | 23.2% | 17.0% | 10.1% | 4.6% |

What the bytes of the DATA section are made of, on all five: **type names 21-25%, entity numbers
(`#12=`) 14-18%, references (`#12`) 16-22%, brackets, commas and flags 17-20%, empty names (`''`)
4-5%, real numbers 16-20%, line breaks and indentation about 2%.** Three quarters of a file is the
syntax that every entity needs, and an entity is what a face is made of: a face needs a face, a
bound, a loop, one oriented edge for each edge it has, a plane, a placement and a normal, and each
edge a curve, a line, a vector and a direction (shared between two faces), each vertex a point
and a vertex. For the triangles that make up 99% of the faces of these models that is 16-17
entities and about 800 bytes, whatever is done to the digits.

So the size of the file is the number of its faces, and what changes the order of magnitude is
fewer faces (the recognition of surfaces) or another way of writing a free-form patch (a B-spline
surface, a tessellated or faceted representation): not a compaction of this structure. The
compaction below is what can be done without changing what the file says.

## 2. What the writer does now

**One sink, children first.** `step/sink.rs`: the writer no longer computes entity numbers from
counts. A `Sink` hands out the numbers as it writes (dense, from 1) and returns them; every entity
is written after what it refers to, so a reference points back. The product part keeps `#1` to
`#20` (`#23` for the inch and the foot) and the representation `#10`, which names the solids, keeps
its number and is written last. The order of the file is: header, product part, vertices (point,
vertex), edges (curve, `EDGE_CURVE`), faces (oriented edges, loop, bound, surface, face), shells and
solids, `#10`. `edges.rs`, `faces.rs` and `shells.rs` write each family; `writer.rs` has the
options, the stats and the order. The file is still streamed in one pass.

**Geometry that repeats is written once.** `Sink::point`, `direction`, `vector` and `axis2` look in
a table before they write; `Sink::shared` does it by the text for the kinds of which there are few
(circles, curved surfaces). Two entities are the same when the numbers they hold are equal as `f64`
after the round trip through their text (`0.1 + 0.2` and `0.3` are two points; a direction computed
twice is one). A curved surface that several faces lie on is written once. Topology (vertices,
edges, loops, bounds, faces, shells, solids) is never shared. Written once, the file says the same:
every reference to the removed copy goes to the kept one. It saves where the directions of a part
repeat (model G: 491 of 1,705 directions, 252 of 1,028 vectors) and little where they do not (a free-form
hull: every edge has a direction of its own).

**Computed positions to a thousandth of the uncertainty.** A corner that was moved onto the planes
that meet there, the centre of a circle, the place of a surface and the control points of a curve
were written with twelve decimals (15 significant digits at 150 mm from the origin) while the file
declares an uncertainty (four times the largest distance of a vertex from its planes) of 2e-5 (model G)
to 1.2e-3 (model F). They are now written with the fewest decimals that round a point by at most
a thousandth of it (10 decimals for the smallest uncertainty, 1e-7; 8 for 2e-5; 6 for 1.2e-3;
never fewer than 3). A vertex that is an `f32` value of the mesh keeps the shortest decimal that
reads back as it. **Everything that is not a position keeps twelve decimals:** the directions of
planes, axes and reference directions (they carry the parallel and perpendicular relations that
`verify_step.py --aligned` measures at 1e-11), radii, angles and the directions of lines.

**The declared uncertainty covers the vertices of circles and curves.** The file declares four times
the largest distance of a vertex from the surfaces of its faces and from the curves of its edges
(`edge_mismatch`: the end vertices of circles and free-form curves; a line is written from vertex
to vertex). Before, only the surfaces counted, and the model C of the real-world models had a circle
with an end vertex 2.93e-4 mm off it against a declared 2.70e-4. Declared before and now: model G
1.4e-4 and 2.0e-4, model C 2.7e-4 and 1.2e-3, and unchanged on the model A, model D, model E,
model F and the model B. The reader of the tests fails a file whose declaration does not cover
the largest distance of an end vertex from its curve.

**Results** (release CLI; STEP size in bytes; the faces and the kinds of face do not change):

| model | faces | before | now | change | bytes per face | with polylines and `$` (off by default) |
|---|---|---|---|---|---|---|
| Model G | 503 | 442,433 | 408,804 | -7.6% | 879.6 -> 812.7 | 341,038 (-22.9%) |
| Model D | 2,888 | 2,394,156 | 2,292,550 | -4.2% | 829.0 -> 793.8 | 1,857,793 (-22.4%) |
| model F | 8,693 | 7,616,993 | 7,380,424 | -3.1% | 876.2 -> 849.0 | 5,646,963 (-25.9%) |
| model E | 76,637 | 61,663,621 | 61,078,526 | -0.9% | 804.6 -> 797.0 | 47,945,620 (-22.2%) |
| model A | 192,669 | 157,657,729 | 154,218,978 | -2.2% | 818.3 -> 800.4 | 123,556,815 (-21.6%) |

The model A converts in 2.81 s of user time against 2.43 s (+16%) and 141 MB of peak memory against
105 MB (+35%): the tables of what was written take memory, sized from the B-rep before writing so
that they do not grow and copy themselves.

## 3. The compact variants (on by default since 2026-11-18)

`StepOptions::compact` (`Compact`; **on by default** since the maintainer opened files written with both variants in Fusion on
2026-11-17 (`fusion-test/opzionale/3-spigoli`): one solid, the right volume, chamfer and fillet work; `Compact::OFF`, `ExportOptions::compact` and the command-line
flag `--no-compact` write the usual entities). They change which entities a CAD system reads, not what they say. Measured on
2026-11-18 on the seven models of `samples/real-world` with the same faces: model G 87,260 to 76,620 bytes (-12.2%), model D
1,680,458 to 1,373,516 (-18.3%), model F 4,231,443 to 3,351,181 (-20.8%), model E 59,287,314 to 46,565,806 (-21.5%), model C
2,084,977 to 1,733,589 (-16.9%), model A 154,204,500 to 123,546,593 (-19.9%), model B 120,914,475 to 96,465,850 (-20.2%): -20.3% in
all. The text of this section is what it said before the default changed.

* `polyline_edges`: a straight edge is `POLYLINE('',(#from,#to))` instead of a `LINE` with a
  `VECTOR` and a `DIRECTION` of its own. OpenCASCADE judges the file valid with the same faces,
  volume, area and box, but reads each such edge as a B-spline of degree 1 (model G: 0 lines and 1,028
  B-splines instead of 1,028 lines): a CAD may no longer treat it as a straight line. That is the
  risk, and what the test kit asks the maintainer.
* `omit_plane_reference`: the placement of a plane ends with `$` (the standard makes the
  reference direction optional and a reader chooses one, which a plane does not care about). A
  triangle borrows the direction of its first edge for it, which a polyline does not have, so the
  polylines alone save little; together they save the last column of the table above, and where
  the directions of the edges repeat (a box, a bracket) they save nothing.

The test kit (model G, model D and a bracket with ten cylindrical faces, each as a usual file and
with both variants) and a note of what to try, with the questions that decide: does it open
without a warning, is it one solid body with the same volume, is a straight edge selected whole
and called straight, does a chamfer or a fillet on it work, do the holes of the bracket still
behave as round faces. Until they are answered the default does not change.

## 4. Measured and not done

* **The 35% fewer bytes per face** that the first brief hoped for is not reachable by lossless
  means in this structure: sharing and the digits above take 0.9-7.6% of the file; with the
  variants of section 3 it is 22-26%. More needs fewer faces or another encoding.
* **Numbering the most referred-to entities first** (shorter numbers where they are used most):
  0.1-0.3% on all five. A permutation of the numbers leaves the definitions as they are and
  changes only the references, which are spread evenly. Not done.
* **A canonical sign for the direction of a line** (first non-zero component positive, `same_sense`
  of the edge curve absorbing the rest, so that anti-parallel edges share a `VECTOR`): 24, 69 and
  179 entities fewer on model G, model D and model F, 0.2-0.55% of the file, and a line with
  `same_sense` false is rarer than the readers have seen. Not done.
* **Line directions at fewer decimals** (error times edge length at most a thousandth of the
  uncertainty, never fewer than 9 decimals, and only for the lines whose direction a triangle does
  not borrow for its plane): 0.65% (model G), 0.66% (model D), 1.16% (model F). It needs the
  comparison to allow a different tolerance for the directions of lines than for those of planes,
  and the edges that a triangle uses as a reference to be found before the lines are written. Not
  done for that gain.
* **The directions of planes, axes and reference directions at fewer decimals** (all the directions
  at nine decimals would take 2.3-3.1% of the file): it changes the parallel and perpendicular
  relations that the alignment made exact, which the file is judged by (1e-11). Not done.
* **No line break between entities** (2.0-2.4%): readers with a buffer for a line need the breaks
  (the writer breaks long lists for them). Not done. **`$` for the empty names** (about 1.3%): the
  name is not optional in the schema. Not done.

## 5. How the file is checked

* `step/legacy.rs` is the writer of `sw-dev` 5672f20 (before the sink; with cavities), compiled for the tests only, and `step/same.rs`
  decides whether two files are the same solid: it walks them side by side from the product part,
  pairs the entities that the same place of the same parent holds, requires the same name and
  arguments (a reference is checked by pairing what it points to, so sharing is no difference),
  allows a stated tolerance in the numbers of a `CARTESIAN_POINT` and a `DIRECTION`, and requires
  every entity of both files to be reached. A test writes 36 parts (three of them hollow) in three
  modes with both writers and compares them (the positions to a thousandth of the uncertainty,
  which may be larger in the new file, everything else exactly); two ignored tests compare the
  real models: the same-named files of two folders (`SOLIDIFY_STEP_OLD`, `SOLIDIFY_STEP_NEW`,
  `SOLIDIFY_POSITION_TOL=auto`) and, in one process and from one B-rep, the models named by
  `SOLIDIFY_MODELS`.
* `step/testkit.rs` still reads everything the writer writes (including `POLYLINE` and a placement
  without a reference direction) and judges the file by its own declared uncertainty: its check that
  an end vertex is on the line of its edge is a thousandth of the uncertainty (and no longer 1e-9
  absolute), since the vertices are rounded to that.
* OpenCASCADE (`scripts/verify_step.py`) on the real models, the strict Part 21 reader
  (`steputils`) on the files of the kit, and the regression of 88 conversions of 22 parts, plain and
  turned, aligned and `--shapes`: valid, the documented face counts, no difference.

## 6. Adding an entity

New entities are written by a function that writes what it refers to first and returns its number:
`sink.point(p, digits)`, `sink.direction(d)`, `sink.vector(d)`, `sink.axis2(location, axis,
reference)` for what is shared, `sink.entity("NAME", |a| { a.label(); a.reference(id); ... })` for
what is not and `sink.shared("NAME", |a| ...)` for what is shared by its text. A new kind of curved
surface is one function in `faces.rs` that returns the number of the surface and one arm in
`write_curved`; a new curve is a function in `edges.rs`; the solids are in `shells.rs`. The
independent reader in `testkit.rs` has to read the new entity, and `legacy.rs` need not.

## 7. What only the maintainer can judge

Whether Fusion opens the files of section 3 as solids with straight edges. Whether it opens a file of
150 MB at all (the largest are now 154 MB and, with the variants, 124 MB). Nothing in this note was
tried in Fusion.

## 8. In progress and not done

What is still open in this area (nothing here is built unless it says so):

* **The `compact` variants** (section 3) are the default since 2026-11-18 (the maintainer's Fusion answer of
  2026-11-17 was yes). The switch for the command line exists (`--no-compact`); the window has none.
* **The default file changed in this work** (section 2): other numbers and order, shared directions,
  fewer decimals in computed positions, and a larger declared uncertainty on the models whose circles
  have end vertices off them: model G from 1.4e-4 to 2.0e-4 mm and the model C from 2.7e-4 to 1.2e-3 mm. It is
  standard Part 21 and the same solid by the comparer. Fusion opened files of this writer on 2026-11-17 and
  2026-11-18 (the model F, the model D and a plate: one solid each, chamfers and extrusions work); model G
  was not compared with the file of before, and the model C is the known exception (two solids and a surface body;
  see [the changelog](../changelog.md#2026-11-19---the-maintainers-fusion-answers-of-2026-11-17-and-2026-11-18-recorded-doc-dv)). The files of 2026-11-19 with `fit` as
  the default (`fusion-test/5-fit-default` on `rev`) wait for the maintainer.
* **The zipped output (`.stpZ`)**: **closed.** The plan is in section 10.4 of `doc/design/step-lite-design.md` (a
  `step/zipped.rs`, a sibling `export_step_zipped`, streaming deflate with `miniz_oxide`, the command
  line `--zip`) and was to be built only if Fusion opened a `.stpZ` directly. The maintainer's probe of
  2026-11-17 says it does not, and he chose the B-spline faces instead. Not built.
* **B-spline surfaces**: written since 2026-11-18 (`faces.rs::write_nurbs`, `B_SPLINE_SURFACE_WITH_KNOTS` as the
  surface of an `ADVANCED_FACE`, the knots over [0, 1]); the independent reader has the evaluator and judges the volume and
  the area ([nurbs-design.md](nurbs-design.md#slice-b-the-writing-side-what-exists-2026-11-18)).
* **`scripts/verify_step.py`** (the verifier that scales to the model A, handed over by Mint) is in this
  area now: `scripts/test_verify_step.py` has its tests; its limits are in `doc/design/step-lite-design.md`
  section 10.
