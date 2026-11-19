# Solids with voids (cavities): design note

Written on branch `cavity-dev` (2026-11-16), after the code and the checks it describes. Where a sentence
says "measured" it was measured on this branch; where it says "not verified" nobody has run it.

## Why

Two of the seven real models of `samples/real-world/` were refused for one reason, and it is not the
3MF format: `model-b.3mf` and `model-c.stl` both hold a closed piece that faces
**inwards** inside a piece that faces outwards, and the export said "1 of N shells face inwards
while the others face outwards: cavities and flipped parts are not supported yet". A closed shell
with a negative volume inside another is how a slicer or a CAD program writes a hollow part. The goal
of the project is a STEP file that behaves in the CAD as if the CAD had written it, with no loss of
information, so a cavity must become a cavity (`BREP_WITH_VOIDS`), not be dropped and not be refused.

## What the two files contain (measured, exact welding)

| | shells (by shared edges) | what they are |
|---|---|---|
| `model-c.stl` (11,256 triangles) | 4 | the body (8,624 triangles, +12,000.2 mm3), two posts (1,312 each, +2,409.2) and a slit (8 triangles, -0.0239 mm3) |
| `model-b.3mf` (155,622) | 5 | four pieces of the figure (42,630, 40,844, 37,680, 33,982 triangles, +26,958 to +42,631 mm3) and a void (486 triangles, -1.2265 mm3) |

* The slit of the model C is a wedge: 6 vertices, 8 triangles, 2.9 x 0.0105 x 3.5 mm, nothing at one edge and
  0.0105 mm thick at the other (a knife edge: the two big faces meet at 0.17 degrees), wholly inside the body, 0.007 mm
  from a wall of it. Its volume is 1.4e-6 of the body's.
* The void of the model B is 12.5 x 1.14 x 1.43 mm, inside the box of the 40,844-triangle piece, 0.059 mm from its
  surface.
* The body of the model C and each post share exactly one vertex (a corner contact; no shared edge, no coincident triangle):
  counting by shared vertices gives 2 pieces, by shared edges 4. The core counts by edges: a cube that touches another at a
  corner has always converted to two valid solids.
* The four big pieces of the model B never touch or cross: the smallest gaps are 0.68, 0.92 and 0.95 mm.
  Nothing lies in a cavity of another piece. Both files have depth 1 at most: solids, and cavities in them.

## The rule

The file says what a shell is by the way it faces, and what encloses it by where it lies. This is the non-zero
winding rule a slicer applies (it fills where the shells around a point add up to something positive), and it is
what `nesting.rs` implements:

| the shell faces | its innermost container | it is |
|---|---|---|
| outwards (volume > 0) | none | a solid |
| outwards | a shell that faces outwards | one more solid; the two overlap, as before (no boolean operation) |
| outwards | a shell that faces inwards (a cavity) | a solid of its own, lying in the cavity |
| inwards (volume < 0) | a shell that faces outwards | a **void** of that solid |
| inwards | none, or a shell that faces inwards | a flipped part: not a cavity, still refused (`InwardShells`); the repair turns it |

A shell of (almost) no volume (<= 1e-12 of the cube of the size of the model) is still refused (`FlatShells`): it encloses
nothing, so it is neither a solid nor a cavity.

**Orientation first.** Where the file is ambiguous the orientation decides. The even-odd rule (nest by depth, ignore the
way the shells face) would make a hollow part of three nested outward shells, but it would also hollow every legitimate
overlapping body, and a slicer does not do that. Two of the eight ways to face a wall, its cavity and a ball in the
cavity stay "solid in a solid" for this reason (see the table below); the maintainer may overrule it: the rule is in one
place (`nesting::classify`, the `match` on the volume of the container).

**The shells of one solid stay apart.** A solid's outer shell and its voids (and two voids of one solid) must not touch
and must not cross: a void that shares a vertex with the shell around it would make the surface not a manifold, and a void that
pokes through the wall is no cavity but a notch, which needs a boolean operation. Both are refused with the reason, as
`Blocker::Topology(text)`. Different solids may touch or overlap, as they always could (corner contact converts; edge contact is
refused as non-manifold by the existing check; coincident faces are merged by the repair).

**Thin voids are kept.** No loss of information: a void is never refused for being thin. Measured with the real
files and a synthetic wedge: the corner solver keeps a knife edge of 0 to 0.01 mm over 3 mm valid (below).

## How containment is decided

Bounding boxes first (the box of a container holds the box of what it contains, and it encloses more volume), then **the
generalised winding number** of one vertex of the shell about the triangles of the candidate container: the sum of the solid
angles of the triangles at the point over 4 pi (Van Oosterom and Strackee). For a closed surface it is an integer
away from the surface (1 inside a shell that faces outwards, -1 inside one that faces inwards, 0 outside), whatever the
triangles look like: there is no ray to graze an edge, and a point on the surface shows as a fraction (a cavity that touches the
wall is seen). One test per candidate pair, never one per triangle, and only the shells that face inwards look for a container (what
lies round a solid does not change what the solid is).

Touching and crossing are checked only where the surfaces can meet: a cavity is tested against the shell around it only if a
triangle of that shell has a box that meets the cavity's box (elsewhere the cavity, whose probe is inside, is wholly inside). Where they
can, the extreme vertices of the cavity along each axis and others spread through it are tested (at most 64, at least 6, as many as 4,000,000
triangle tests allow for the pair), and the vertices of the wall that lie in the box of the cavity are tested against the cavity. A budget of 300 million
triangle tests for the whole model cuts the samples down to the 6 extremes, and to none after twice that.

Measured (fast release build, one `solidify info`, which classifies twice):

| model | shells | `info` |
|---|---|---|
| the model B (155,622 triangles; the cavity's wall has 40,844) | 5 | 0.79 s (0.72 s before cavities were supported: the classification is about 0.1 s of it) |
| the model C (11,256) | 4 | 0.03 s |
| a sphere of 102,600 triangles with 100 cubic cavities inside | 101 | 2.0 s |
| a sphere of 107,400 with 500 cavities | 501 | 9.2 s (57 s before the culling and the budget) |
| the same sphere with 500 loose cubes facing outwards | 501 | 0.09 s (no inward shell: the classification does not run) |

What is left is one winding number per cavity against the shell around it: about 4 ms for 100,000 triangles. `convert` classifies twice
(the check, then the export).

## What goes into the STEP file

A solid with voids is one `BREP_WITH_VOIDS(name, #outer, (#o1, ...))`; each void is
`ORIENTED_CLOSED_SHELL('', *, #closed_shell, .F.)`; a solid in a cavity is one more `MANIFOLD_SOLID_BREP` in the same
`ADVANCED_BREP_SHAPE_REPRESENTATION`. The convention (not from memory):

* ISO 10303-42, `brep_with_voids` WR1: every void is `orientation = FALSE`; `oriented_closed_shell` derives its faces as
  `conditional_reverse(orientation, closed_shell_element.cfs_faces)`, which reverses them when the flag is FALSE.
  All the shells of a solid must end up with their normals pointing away from the material, so the closed shell that a void
  refers to is written **like the shell of an ordinary solid, its normals pointing away from the space it encloses (into
  the material)**, and the flag turns it round.
* OpenCASCADE's own writer does exactly that: for a cube with a reversed inner shell it writes
  `BREP_WITH_VOIDS('',#16,(#345))`, `#345 = ORIENTED_CLOSED_SHELL('',*,#346,.F.)` and a `CLOSED_SHELL` #346 whose faces all point
  away from the centre of the cavity (tried).

So the B-rep of a cavity is built from its shell **turned round** (`Solid::brep` makes a copy of the mesh with the triangles of every
cavity swapped): recognition, `concave`, `same_sense`, `Extrusion::material_outside` and the deviation then see a shell like any other
and need no change; `Brep.roles` says which shells are voids. The face report undoes the turn for the faces of a cavity (a plane's
normal points out of the material, into the cavity; a cylinder that bounds a cavity is `concave`, like a hole), and adds no column.

Entities of the solid section, per solid: the `CLOSED_SHELL` of the outer shell, then for each void a `CLOSED_SHELL` and the
`ORIENTED_CLOSED_SHELL`, then the solid. A solid without voids is the same two entities as ever (see the byte-for-byte comparison below).

## What was checked, and what was not

* **OpenCASCADE does not judge the convention.** `STEPControl_Reader` reads the file with the flag `.T.`, and the file whose void shell faces
  the other way, as the same valid hollow block of the same volume (936 for a 10 mm cube with a 4 mm cavity): it turns the shells of the
  voids by itself. It does check that the result is a valid solid with the right volume and number of solids and shells, and that is
  what `verify_step.py --solids N --voids M` reports.
* **The independent reader** in `step/testkit.rs` is the judge: it reads `BREP_WITH_VOIDS` and `ORIENTED_CLOSED_SHELL`, rebuilds the volume of every
  closed shell from its faces, and takes a solid as outer minus voids. It fails a void whose flag is `.T.`, whose shell encloses a
  negative volume (written facing into the cavity) or is not smaller than the outer shell, and a shell used twice or by nothing. Three
  negative tests show it (`step/void_tests.rs`), and so does the old way of writing a cavity as a solid (volume 1064 instead of 936).
* **Synthetic parts**, meshed by OpenCASCADE (`scripts/make_parts.py`): `hollow`, `hollow2` (a box and a drum), `captive` (a pin loose in a cylindrical
  cavity), `thin` (0.05 mm), `nested` (five shells deep, three solids) and `knife` (the wedge). All convert, OpenCASCADE calls them valid with the right
  numbers of solids and voids and the volume of the mesh.
* **The wedge.** A cavity 0 to 0.01 mm thick over 3 mm in a block, through the whole pipeline: valid, the volume within 0.02%, near the origin
  with no deviation; at x = 160, y = -150 the two corners of the knife edge are moved by the corner solver by up to 8 tolerances along the edge
  (5.5e-4 mm for 0.01, 2.9e-4 for 0.001), while the file declares an uncertainty of 1e-7 mm (the declared uncertainty is the file's own
  consistency, the "Deviation:" line is the distance to the mesh). It does not collapse. A hand-made ASCII file with few digits does collapse a wedge
  of 0.01 mm: the tolerance that follows the digits (up to 1/1000 of the size) is larger than it. A binary file (the model C) has no such rounding.
* **The real files** (fast release build, on `sw-dev` 26a50b2). The model C converts to 3 solids and 1 void, 3,099 faces (475 planar, 14 cylindrical, 8 conical, 4 toroidal,
  5 free-form), 2.5 MB; OpenCASCADE: valid, the slit -0.023903 mm3 against the mesh's -0.023909, the whole volume 16,817.401 against the mesh's 16,818.680
  (8e-5: the true surfaces are rounder than the facets), area within 9e-6. The model B converts to 4 solids and 1 void, 154,954 faces, 114.8 MB, in 2.4 s using 85 MB
  (nesting about 0.1 s); OpenCASCADE reads that file (159 s of CPU, 3.4 GB) as a valid shape of 4 solids and 5 shells, volume 135,599.050 mm3 against the mesh's
  135,599.028 (1.6e-7), the cavity -1.226463 against -1.226460, area 32,926.192 against 32,926.194. The size of the model B is the size of its faces (organic: 154,362 of
  its triangles are in 5 patches that no surface took), not of the cavity: it is far too big for the kit that goes to the maintainer (it is the same structure as the model C).
  Both files are also read back by the independent reader (`step/void_tests.rs`, ignored tests: `cargo test -p solidify-core -- --ignored real_`; the model B in 31 s and
  0.7 GB), which needed two of its strict checks (the loop of a plane against its normal, the seam of a torus) to allow for the uncertainty the file declares: real meshes
  are noisier than the synthetic parts it was written for. One more finding, which has nothing to do with cavities: on the model C the end vertex of a circle of a post is 2.9e-4 mm off its
  circle while the file declares an uncertainty of 2.7e-4 (the writer declares 4 times the largest distance of a vertex from its plane, which does not include the vertices of circles);
  the real-file tests allow 4 times the declared uncertainty for that reason.
  The models without cavities are untouched: 96 conversions (44 parts in two modes, `model G`, `model D`, `model F`, `model E`) are byte for byte those of
  `sw-dev` (apart from the time in the header), `regress.sh` (88 conversions judged by OpenCASCADE) gives 0 differences for both, and the table of the seven models is the same for
  the five that have no cavity.
* **Fusion (the maintainer, 2026-11-17):** a hollow block opens as one body with the cavity, in both orientations of the cavity shell
  (volume 21,760). The model C (a void 0.0105 mm thick against the declared uncertainty of 6.3e-4 mm at the time: the slit is 17 times thicker at its
  thick end and 6 times at its mean) opens with two solids of the three, and the largest body stays a *surface body* (1,917 faces in the file, 1,916 in Fusion;
  Stitch at 0.01 and 0.1 mm changes nothing; the shell is closed in the file and valid in OpenCASCADE). Not chased: the model C is a test model, and the
  maintainer will try it again with a newer version.

## The repair uses the same rule

`repair::orient_shells` (a damaged model that has several pieces) turns pieces by the rule of the export, from the outside in: a piece in nothing must
face outwards (a flipped part is turned, unless it pokes out of a solid it is partly in: that is a cavity open to the outside, which the export refuses); a piece in
a cavity must face outwards (a solid in the cavity); a piece in a solid keeps the way it faces. Everything in a wall that was turned follows its depth in it
(outwards at an even depth, inwards at an odd one): a hollow part with every normal reversed becomes the hollow part. The containers are those of `nesting::arrange`. An earlier
version counted ray crossings by parity: it disagreed with the export for an overlapping solid with a cavity of its own, and it made a solid of one of two overlapping cavities
(found with the command line, fixed: they are refused with the reason).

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

`how-it-works.md` said that three of the eight "still export overlapping solids"; two do. The case o o i is new.

## API for the window and the command line

`Solid::solids()`, `Solid::voids()` (`shells() == solids() + voids()`), `StepStats.voids`; `StepStats.solids` counts solids only.
No variant was added to `Blocker`, `Warning` or `Issue`; `Blocker::InwardShells { inward, total }` means "inward and not a cavity of any solid" now and its
text no longer says cavities are unsupported (the window's texts were reworded in the 17 languages afterwards, `68af248`); the new refusals are `Blocker::Topology(String)`. `ExportReport` had no
`voids` field when this note was written (adding one breaks five struct literals in the window's tests, so it was left to the
integration in the window); it has one since `c8dfb99`, and the interfaces say the voids: the command line (`1 solid(s) and 1
void(s)` in the result line and `Solids : 1 and 1 void(s)` in `info`, both only when there is a cavity), the card of the result
("Solids: N. Voids: M."), a row of the queue and the report of the Help menu.

## Limits

* **A cavity that touches or crosses** the shell around it is refused (a boolean operation would be needed); so is one cavity that overlaps another.
* **Crossing is judged by vertices** (extremes and a spread of at most 64 per pair, fewer when the container is big): a cavity whose surface crosses the wall between
  vertices, with every vertex inside, is not seen. Such a file would also need a wall with detail finer than the triangles of the cavity.
* **No boolean operation** anywhere: overlapping solids stay overlapping.
* **Many cavities in a big shell** cost one winding number each (4 ms against 100,000 triangles): 500 of them take about 4.6 s per classification
  (see the table above). Nobody has such a file yet; a faster test (a ray cast on a grid for the probe) is the next step if one turns up.
* **Position.** Nothing here depends on where the model sits, but the recognition of a model that is far from the origin does
  ([tolerance-design.md](tolerance-design.md), [3mf-audit.md](3mf-audit.md) section 4); the cavity inherits that.
