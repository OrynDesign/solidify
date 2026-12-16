# Solids with voids (cavities): design note

> Local names in this page: model A is a sculpted articulated figure in a slicer 3MF (4 solids and 1 void); model B is a hollow part (3 solids and 1 void) with a thin slit. The models are not part of the repository: see [models.md](../models.md).

## Why

Two of the seven reference models were refused for one reason, and it is not the 3MF format:
model A and model B both hold a closed piece that faces **inwards** inside a piece that faces outwards,
and the export said "1 of N shells face inwards while the others face outwards: cavities and flipped parts are not supported yet". A
closed shell with a negative volume inside another is how a slicer or a CAD program writes a hollow part. The goal of the project is a
STEP file that behaves in the CAD as if the CAD had written it, with no loss of information, so a cavity must become a cavity
(`BREP_WITH_VOIDS`), not be dropped and not be refused.

What the two files contain (measured): model B has 4 shells (the body of 8,624 triangles, two posts, and a slit of 8 triangles, -0.0239
mm3: a wedge 2.9 x 0.0105 x 3.5 mm, nothing at one edge and 0.0105 mm thick at the other, a knife edge, wholly inside the body, 0.007 mm
from a wall); model A has 5 (four pieces of the figure and a void of 486 triangles, -1.2265 mm3, 12.5 x 1.14 x 1.43 mm, 0.059 mm from
the surface). The body of model B and each post share exactly one vertex (a corner contact: counting by shared vertices gives 2 pieces,
by shared edges 4; the core counts by edges, and a cube that touches another at a corner has always converted to two valid solids). Both
files have depth 1 at most.

## The rule

The file says what a shell is by the way it faces, and what encloses it by where it lies: the non-zero winding rule a slicer applies,
which is what `nesting.rs` implements.

| the shell faces | its innermost container | it is |
|---|---|---|
| outwards (volume > 0) | none | a solid |
| outwards | a shell that faces outwards | one more solid; the two overlap, as before (no boolean operation) |
| outwards | a shell that faces inwards (a cavity) | a solid of its own, lying in the cavity |
| inwards (volume < 0) | a shell that faces outwards | a **void** of that solid |
| inwards | none, or a shell that faces inwards | a flipped part: not a cavity, still refused (`InwardShells`); the repair turns it |

A shell of (almost) no volume (<= 1e-12 of the cube of the size of the model) is still refused (`FlatShells`).

- **Orientation first.** Where the file is ambiguous the orientation decides. The even-odd rule (nest by depth, ignore the way the shells
  face) would make a hollow part of three nested outward shells, but it would also hollow every legitimate overlapping body, and a slicer
  does not do that. The maintainer may overrule it: the rule is in one place (`nesting::classify`, the `match` on the volume of the
  container).
- **The shells of one solid stay apart.** A void that shares a vertex with the shell around it would make the surface not a manifold, and
  a void that pokes through the wall is no cavity but a notch, which needs a boolean operation: both, and two voids of one solid that
  overlap, are refused with the reason (`Blocker::Topology(text)`). Different solids may touch or overlap, as they always could (corner
  contact converts; edge contact is refused as non-manifold by the existing check; coincident faces are merged by the repair).
- **Thin voids are kept.** A void is never refused for being thin (no loss of information).

## How containment is decided

Bounding boxes first, then **the generalised winding number** of one vertex of the shell about the triangles of the candidate container:
the sum of the solid angles of the triangles at the point over 4 pi. For a closed surface it is an integer away from the surface (1
inside a shell that faces outwards, -1 inside one that faces inwards, 0 outside), whatever the triangles look like: there is no ray to
graze an edge, and a point on the surface shows as a fraction (a cavity that touches the wall is seen). One test per candidate pair, and
only the shells that face inwards look for a container.

Touching and crossing are checked only where the surfaces can meet (a cavity is tested against the shell around it only if a triangle of
that shell has a box that meets the cavity's box). There the extreme vertices of the cavity along each axis and others spread through it
are tested (at most 64, at least 6, as many as 4,000,000 triangle tests allow for the pair), and the vertices of the wall in the box of
the cavity are tested against the cavity; a budget of 300 million triangle tests for the whole model cuts the samples down to the 6
extremes, and to none after twice that. Measured (`solidify info`, which classifies twice): model A 0.79 s against 0.72 s before; a
sphere of 107,400 triangles with 500 cavities 9.2 s (57 s before the culling and the budget). What is left is one winding number per
cavity against the shell around it (about 4 ms for 100,000 triangles); a faster test (a ray cast on a grid) is the next step if a file
with hundreds of cavities turns up.

## What goes into the STEP file

A solid with voids is one `BREP_WITH_VOIDS(name, #outer, (#o1, ...))`; each void is `ORIENTED_CLOSED_SHELL('', *, #closed_shell, .F.)`; a
solid in a cavity is one more `MANIFOLD_SOLID_BREP` in the same `ADVANCED_BREP_SHAPE_REPRESENTATION`. The convention: in ISO 10303-42,
`brep_with_voids` WR1, every void is `orientation = FALSE` and `oriented_closed_shell` reverses the faces of its closed shell when the flag
is FALSE. All the shells of a solid must end up with their normals pointing away from the material, so the closed shell that a void refers
to is written **like the shell of an ordinary solid, its normals pointing away from the space it encloses (into the material)**, and the
flag turns it round. OpenCASCADE's own writer does exactly that (a cube with a reversed inner shell: `BREP_WITH_VOIDS('',#16,(#345))`,
`#345 = ORIENTED_CLOSED_SHELL('',*,#346,.F.)`).

So the B-rep of a cavity is built from its shell **turned round** (`Solid::brep` copies the mesh with the triangles of every cavity
swapped): recognition, `concave`, `same_sense`, `Extrusion::material_outside` and the deviation see a shell like any other and need no
change; `Brep.roles` says which shells are voids. The face report undoes the turn for the faces of a cavity and adds no column. A solid
without voids is the same two entities as ever.

## What was checked

- **OpenCASCADE does not judge the convention:** it reads the file with the flag `.T.`, and the file whose void shell faces the other way,
  as the same valid hollow block of the same volume (it turns the shells of the voids by itself). It does check that the result is a valid
  solid with the right volume and number of solids and shells (`verify_step.py --solids N --voids M`).
- **The independent reader** (`step/testkit.rs`) is the judge: it rebuilds the volume of every closed shell from its faces and takes a solid
  as outer minus voids; it fails a void whose flag is `.T.`, whose shell encloses a negative volume or is not smaller than the outer shell,
  and a shell used twice or by nothing (negative tests in `step/void_tests.rs`; the old way of writing a cavity as a solid gives volume
  1064 instead of 936).
- **Synthetic parts** meshed by OpenCASCADE (`scripts/make_parts.py`): `hollow`, `hollow2`, `captive` (a pin loose in a cylindrical cavity),
  `thin` (0.05 mm), `nested` (five shells deep, three solids) and `knife` (the wedge): all valid with the right numbers of solids and voids.
  The wedge, 0 to 0.01 mm thick over 3 mm, converts valid with the volume within 0.02%; far from the origin the corner solver moves the two
  corners of the knife edge by up to 8 tolerances along the edge. A hand-made ASCII file with few digits does collapse a wedge of 0.01 mm:
  the tolerance that follows the digits is larger than it.
- **The real files:** model B converts to 3 solids and 1 void (OpenCASCADE: valid, the whole volume 16,817.401 against the mesh's 16,818.680,
  8e-5); model A to 4 solids and 1 void (valid, volume 1.6e-7 from the mesh's, the cavity -1.226463 against -1.226460; OpenCASCADE takes
  159 s and 3.4 GB on it). The size of model A's file is the size of its faces (organic), not of the cavity. Both are read back by the
  independent reader (ignored tests: `cargo test -p solidify-core -- --ignored real_`), which needed two of its strict checks (the loop of
  a plane against its normal, the seam of a torus) to allow for the uncertainty the file declares: real meshes are noisier than the
  synthetic parts. Models without cavities are untouched (96 conversions byte for byte, the 88 regression conversions no difference).
- **Fusion (the maintainer):** a hollow block opens as one body with the cavity, in both orientations of the cavity shell. Model B (a void
  0.0105 mm thick against the declared uncertainty of 6.3e-4 mm at the time) opens as 4 bodies (one tiny) and the largest stays a *surface
  body* (1,917 faces in the file, 1,916 in Fusion; Stitch at 0.01 and 0.1 mm changes nothing; the shell is closed in the file and valid
  in OpenCASCADE). Not chased: model B is the sentinel model, opened again with each newer version.

## The repair uses the same rule

`repair::orient_shells` (a damaged model with several pieces) turns pieces by the rule of the export, from the outside in: a piece in
nothing must face outwards (a flipped part is turned, unless it pokes out of a solid it is partly in: that is a cavity open to the outside,
which the export refuses); a piece in a cavity must face outwards; a piece in a solid keeps the way it faces. Everything in a wall that was
turned follows its depth in it (outwards at an even depth, inwards at an odd one), so a hollow part with every normal reversed becomes the
hollow part. The containers are those of `nesting::arrange`. (An earlier version counted ray crossings by parity: it disagreed with the
export for an overlapping solid with a cavity of its own.)

## The eight ways to face a hollow part with a ball in its cavity

A wall W, its cavity K and a ball B in the cavity, each facing outwards (o) or inwards (i); the export plus the repair give (checked in
`repair::tests::the_eight_ways_to_face_a_hollow_part_with_a_ball_in_its_cavity`):

| W K B | result | volume (wall 20, cavity 10, ball 4) |
|---|---|---|
| o i o | the hollow part and its ball: 2 solids, 1 void | 7,064 |
| o i i, i i o, i o i, i o o | turned by the repair to o i o | 7,064 |
| o o o | three solids, one inside the other (nothing says which is wrong) | 9,064 |
| i i i | the whole model is turned: o o o | 9,064 |
| o o i | a solid, and inside it a second solid with a void (the inward ball is a cavity of the cavity-solid) | 8,936 |

## API

`Solid::solids()`, `Solid::voids()` (`shells() == solids() + voids()`), `StepStats.voids` (`StepStats.solids` counts solids only),
`ExportReport.voids`. `Blocker::InwardShells { inward, total }` means "inward and not a cavity of any solid" and its text no longer says
cavities are unsupported; the new refusals are `Blocker::Topology(String)`; no variant was added to `Warning` or `Issue`. The command line
(`1 solid(s) and 1 void(s)` in the result line and `Solids : 1 and 1 void(s)` in `info`, both only when there is a cavity), the card of the
result ("Solids: N. Voids: M."), a row of the queue and the report of the Help menu say the voids.

## Limits

- A cavity that touches or crosses the shell around it is refused (a boolean operation would be needed); so is one cavity that overlaps
  another. **Crossing is judged by vertices:** a cavity whose surface crosses the wall between vertices, with every vertex inside, is not
  seen. **No boolean operation** anywhere: overlapping solids stay overlapping.
- Many cavities in a big shell cost one winding number each: 500 of them take about 4.6 s per classification; nobody has such a file yet.
- Nothing here depends on where the model sits, but the recognition of a model far from the origin does ([tolerance](tolerance-design.md),
  [3MF audit](3mf-audit.md)); the cavity inherits that.
