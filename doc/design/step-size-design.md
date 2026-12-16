# The size of the STEP file: where the bytes go and what the writer does about it

> Local names in this page: model A is a small bracket with counterbored and countersunk holes and a notch with a fillet; model B is a part with rounded corners and bores that blend into fillets; model C is a clamp-like part with a stepped arched bore and filleted tab rims; model D is a large part with a network of thin fillets; model E is a hull-shaped organic model whose coordinates are rounded to a micrometre; model F is a hollow part (3 solids and 1 void) with a thin slit; model G is a sculpted articulated figure in a slicer 3MF (4 solids and 1 void). The models are not part of the repository: see [models.md](../models.md).

The maintainer's order for the output was: "make the `.step` file as light as possible without losing information". This note says where
the bytes of a file go (measured), what the writer does about them, and what was measured and not done. Numbers are from seven reference models (five converted at the time).

## 1. Where the bytes go

`scripts/step_stats.py` reads a STEP file (memory-mapped, one statement at a time) and says how many entities and bytes each type takes,
what the bytes are made of, how many entities repeat another one and what a few simple savings would take out. On the five models
measured (model A, model B, model C, model D, model E) a face costs 805 to 880 bytes and 16.7 to 20.9 entities. The bytes of the DATA
section are made of: **type names 21-25%, entity numbers (`#12=`) 14-18%, references (`#12`) 16-22%, brackets, commas and flags
17-20%, empty names (`''`) 4-5%, real numbers 16-20%, line breaks and indentation about 2%.** By type, `DIRECTION` is 22.5-25.5%,
`ORIENTED_EDGE` 17-18%, `EDGE_CURVE` about 10%, `CARTESIAN_POINT` 4.6-9.2%.

Three quarters of a file is the syntax that every entity needs, and an entity is what a face is made of: a face needs a face, a bound, a
loop, one oriented edge for each edge it has, a plane, a placement and a normal, and each edge a curve, a line, a vector and a direction
(shared between two faces), each vertex a point and a vertex. For the triangles that make up 99% of the faces of these models that is
16-17 entities and about 800 bytes, whatever is done to the digits. **So the size of the file is the number of its faces:** what changes
the order of magnitude is fewer faces (the recognition) or another way of writing a free-form patch (a B-spline surface), not a
compaction of this structure.

## 2. What the writer does

- **One sink, children first** (`step/sink.rs`): the writer no longer computes entity numbers from counts. A `Sink` hands out the numbers
  as it writes (dense, from 1); every entity is written after what it refers to. The product part keeps `#1` to `#20` (`#23` for the inch
  and the foot) and the representation `#10`, which names the solids, keeps its number and is written last. `edges.rs`, `faces.rs` and
  `shells.rs` write each family; `writer.rs` has the options, the stats and the order. The file is still streamed in one pass.
- **Geometry that repeats is written once** (`Sink::point`, `direction`, `vector`, `axis2`; `Sink::shared` by the text for the kinds of
  which there are few: circles, curved surfaces). Two entities are the same when the numbers they hold are equal as `f64` after the round
  trip through their text (`0.1 + 0.2` and `0.3` are two points). Topology is never shared. It saves where the directions of a part repeat
  (model A: 491 of 1,705 directions) and little where they do not (a free-form hull).
- **Computed positions to a thousandth of the uncertainty.** A corner moved onto the planes that meet there, the centre of a circle, the
  place of a surface and the control points of a curve were written with twelve decimals while the file declares an uncertainty of 2e-5
  (model A) to 1.2e-3 (model C). They are written with the fewest decimals that round a point by at most a thousandth of it (10 decimals for
  1e-7; 8 for 2e-5; 6 for 1.2e-3; never fewer than 3). A vertex that is an `f32` value of the mesh keeps the shortest decimal that reads
  back as it. **Everything that is not a position keeps twelve decimals:** the directions of planes, axes and reference directions (they
  carry the parallel and perpendicular relations that `verify_step.py --aligned` measures at 1e-11), radii, angles and the directions of
  lines.
- **The declared uncertainty covers the vertices of circles and curves.** The file declares four times the largest distance of a vertex
  from the surfaces of its faces and from the curves of its edges (`edge_mismatch`: the end vertices of circles and free-form curves; a
  line is written from vertex to vertex). Before, only the surfaces counted, and model F had a circle with an end vertex 2.93e-4 mm off
  it against a declared 2.70e-4. The reader of the tests fails a file whose declaration does not cover the largest distance of an end
  vertex from its curve.
- **Results** (same faces): files 0.9% (model D) to 7.6% (model A) smaller; model E converts in 2.81 s of user time against 2.43 s (+16%)
  and 141 MB of peak memory against 105 MB (+35%): the tables of what was written take memory, sized from the B-rep before writing.

## 3. The compact variants (the default)

`StepOptions::compact` (`Compact`; `Compact::OFF`, `ExportOptions::compact` and the command-line flag `--no-compact` write the usual
entities; the window has no setting) is **on by default** since the maintainer opened files written with both variants in Fusion (one
solid, the right volume, chamfer and fillet work). They change which entities a CAD system reads, not what they say. The seven models:
-20.3% in all (model A -12.2%, model B -18.3%, model C -20.8%, model D -21.5%, model F -16.9%, model E -19.9%, model G -20.2%).

- `polyline_edges`: a straight edge is `POLYLINE('',(#from,#to))` instead of a `LINE` with a `VECTOR` and a `DIRECTION` of its own.
  OpenCASCADE judges the file valid with the same faces, volume, area and box but reads each such edge as a B-spline of degree 1 (model A: 0
  lines and 1,028 B-splines instead of 1,028 lines): a CAD may no longer treat it as a straight line (Fusion selects and measures it as a
  straight edge).
- `omit_plane_reference`: the placement of a plane ends with `$` (the standard makes the reference direction optional and a reader chooses
  one, which a plane does not care about). A triangle borrows the direction of its first edge for it, which a polyline does not have, so
  the polylines alone save little; together they save the last column, and where the directions of the edges repeat (a box, a bracket)
  they save nothing.

## 4. Measured and not done

- **The 35% fewer bytes per face** that the first brief hoped for is not reachable by lossless means in this structure: sharing and the
  digits take 0.9-7.6% of the file; with the variants of section 3 it is 22-26%. More needs fewer faces or another encoding.
- **Numbering the most referred-to entities first:** 0.1-0.3% (a permutation leaves the definitions and changes only the references, which
  are spread evenly).
- **A canonical sign for the direction of a line** (so that anti-parallel edges share a `VECTOR`): 0.2-0.55% of the file, and a line with
  `same_sense` false is rarer than the readers have seen.
- **Line directions at fewer decimals:** 0.65-1.16%; it needs a different tolerance for the directions of lines than for those of planes.
- **The directions of planes, axes and reference directions at fewer decimals** (nine would take 2.3-3.1% of the file): it changes the
  parallel and perpendicular relations that the alignment made exact, which the file is judged by (1e-11).
- **No line break between entities** (2.0-2.4%): readers with a buffer for a line need the breaks. **`$` for the empty names** (about 1.3%):
  the name is not optional in the schema.

## 5. How the file is checked

- `step/legacy.rs` is the old writer (before the sink; with cavities), compiled for the tests only, and `step/same.rs` decides whether two
  files are the same solid: it walks them side by side from the product part, pairs the entities that the same place of the same parent
  holds, requires the same name and arguments (a reference is checked by pairing what it points to, so sharing is no difference), allows a
  stated tolerance in the numbers of a `CARTESIAN_POINT` and a `DIRECTION`, and requires every entity of both files to be reached. A test
  writes 36 parts (three of them hollow) in three modes with both writers and compares them; two ignored tests compare the real models
  (`SOLIDIFY_STEP_OLD`, `SOLIDIFY_STEP_NEW`, `SOLIDIFY_POSITION_TOL=auto`, `SOLIDIFY_MODELS`).
- `step/testkit.rs` reads everything the writer writes (including `POLYLINE` and a placement without a reference direction) and judges the
  file by its own declared uncertainty: its check that an end vertex is on the line of its edge is a thousandth of the uncertainty.
- OpenCASCADE (`scripts/verify_step.py`) on the real models, the strict Part 21 reader (`steputils`), and the regression of 88 conversions
  of 22 parts, plain and turned, aligned and `--shapes`: valid, the documented face counts, no difference.

## 6. Adding an entity

New entities are written by a function that writes what it refers to first and returns its number: `sink.point(p, digits)`,
`sink.direction(d)`, `sink.vector(d)`, `sink.axis2(location, axis, reference)` for what is shared, `sink.entity("NAME", |a| { a.label();
a.reference(id); ... })` for what is not and `sink.shared("NAME", |a| ...)` for what is shared by its text. A new kind of curved surface is
one function in `faces.rs` that returns the number of the surface and one arm in `write_curved`; a new curve is a function in `edges.rs`;
the solids are in `shells.rs`. The independent reader in `testkit.rs` has to read the new entity, and `legacy.rs` need not.

## 7. State

- Fusion opened files of this writer (model C, model B and a plate: one solid each, chamfers and extrusions work); model F
  is the known exception (see the [status](../status.md)). Whether Fusion opens a file of 150 MB at all was not tried (the largest are
  124 MB with the variants).
- The default file differs from the old one in numbers and order, shared directions, fewer decimals in computed positions, and a larger
  declared uncertainty on the models whose circles have end vertices off them (model A from 1.4e-4 to 2.0e-4 mm, model F from 2.7e-4 to 1.2e-3
  mm). It is standard Part 21 and the same solid by the comparer.
- **The zipped output (`.stpZ`) is closed** (Fusion does not open it): see [step-lite-design.md](step-lite-design.md). **B-spline
  surfaces** are written (`faces.rs::write_nurbs`, `B_SPLINE_SURFACE_WITH_KNOTS` as the surface of an `ADVANCED_FACE`, the knots over
  [0, 1]); the independent reader has the evaluator and judges the volume and the area ([nurbs-design.md](nurbs-design.md)).
