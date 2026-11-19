# How it works

Part of the [Solidify documentation](../README.md#documentation).

## How a mesh is repaired

Most STL files found on the internet are not closed solids: a face is missing, two
neighbours do not quite meet, some triangles face the wrong way, a triangle appears
twice. After reading (an STL, a 3MF, an OBJ or a PLY alike) Solidify checks what stops the model
from being a solid. If something does, and it can be fixed without guessing the shape of
the part, the mesh is repaired and each kind of repair is reported (a line of the command
line, a notice of the window in the 17 languages). A model that is already a valid solid
is never touched; a model whose only fault is that every normal points inwards is turned
inside out by the export, as before, with its note; and `--no-repair` skips the repair, so
that the model is refused with its reasons as it was before the repair existed.

The steps, in the order the code makes them:

1. **Triangles that name one corner twice** have no area and are dropped.
2. **Short sides.** A triangle with a side no longer than the tolerance has almost no
   area: the two ends of that side are merged, as long as the surface stays a surface
   (up to eight rounds, because merging can expose another such triangle).
3. **Cracks.** Corners on the edge of a hole that lie within the tolerance of each other
   are merged into one of them (the first in the file): two neighbours that did not quite
   meet become one edge. The weld also looks up the other corners of the mesh near each corner
   on the boundary, because a triangle that is there twice, once exact and once with its corners
   a hair off, closes the edges of its neighbours with its exact twin and hides the corners of
   the loose copy from the boundary. Two corners of one triangle are never merged, and a corner
   moves by at most the tolerance.
4. **Caps.** A triangle whose three corners are different and lie on one line has no area either, and
   its sides are too long for step 2 to merge. It is what closes a **T-junction**: a corner `m` lies in
   the middle of the side `u`-`w` of the triangle across from it, and the cap `u`, `m`, `w` fills the gap
   between that triangle and the two that end at `m`. The triangle across the longest side of the cap is cut in two at `m`
   and the cap goes: nothing moves, no corner is added, the surface is the same, and the two other sides of
   the cap are shared with the two halves as they were with the cap. A strip of caps side by side is cut from its
   end, one in each round (at most 64 rounds). A cap is left for the checks to report when its longest side has no
   other triangle (the mesh is open there), more than one, or one with no area itself. The cut and the removal of
   repeated triangles (step 5) are repeated after each other, at most three times, because each can expose the other,
   and a cap that waited for a triangle that a hole lacks is cut after the holes are closed (step 7). Caps are counted
   among "triangles with no area removed": there is no notice of their own. A real file showed it: model A (225,706
   triangles, closed, one shell) has 563 triangles with no area, 552 that repeat a corner (step 1) and 11 caps, and it was refused
   for those 11.
5. **Repeated triangles.** A triangle that appears several times is kept once; two copies
   that face opposite ways (a wall of no thickness inside the model) cancel, and both go.
6. **Orientation.** Neighbouring triangles are made to agree on which side is outside,
   piece by piece, turning the smaller half of each piece.
7. **Holes.** Every hole is closed with triangles between its own corners, by ear clipping
   in the plane that fits the loop. No vertex is added or moved, no existing edge is used
   again and no triangle without area is made, so no dimension changes. A hole of more
   than 256 corners is left alone, and so is one that cannot be closed this way.
   **A stray triangle** (all three sides open: what is left when a patch of a mesh is cut out, or an island of
   a scan) is a hole of three corners. Closing it meant making the same triangle turned the other way, a shell
   that encloses no volume, and the whole model was refused; it is now taken out together with the pair the fill
   made, the holes are closed again, and the notice counts it among the repeated triangles ("1 repeated triangles
   removed"). A cube with a floating triangle is a valid solid of volume 1000 after it. **The repair is
   idempotent**: repairing what was repaired changes nothing (a test damages a cube, a sphere and a prism in 1,700
   random ways and repairs the result again; it failed at round 1,037 before).
8. **Pieces that face inwards.** The pieces are turned by the rule of the export, from the outside in (the
   rule is in [How hollow parts are written](#how-hollow-parts-are-written)): a closed piece that faces inwards and
   lies inside no other piece is a flipped part and is turned around; a piece inside a cavity must face outwards
   (it is a solid in the cavity); a piece inside a solid keeps the way it faces (a cavity stays a cavity). Whatever
   lies in a piece that was turned faces the way its depth in it asks: outwards at an even depth, inwards at an
   odd one. A hollow part with every normal reversed is therefore turned whole and is the hollow part (it used
   to be exported as a solid inside a solid, with the volume of both added: 9000 for a hollow box of 7000, and not
   a word said; then, until 2026-11-16, it was refused for its cavity). A piece that faces inwards and pokes out of
   a solid it is partly in is a cavity open to the outside: it is not turned, and the export refuses it with the
   reason. Nothing changes where no piece was turned: a solid inside a solid that both face outwards stays two
   solids, on purpose. An earlier version counted ray crossings by parity and disagreed with the export for an
   overlapping solid with a cavity of its own; both use the same containers now (`nesting::arrange`).

The **tolerance** is relative to the model: the larger of `1e-5` of the diagonal of its
bounding box and `1e-6` of its largest coordinate (the `f32` coordinates of a model far
from the origin are coarser). The repair is deterministic: the same model gives the same
mesh in every run (a test repairs a damaged sphere 31 times and requires it).

**What it does not repair**, and the model is then refused with the reasons as before:
edges shared by more than two triangles, holes of more
than 256 corners, and shells that enclose no volume; and a cap that cannot be cut (its longest
side has no triangle across, or two, or one with no area itself), a needle whose short side was not merged,
and **a hole made of three corners on a line** (a cap that is missing: a mesh with a T-junction and no triangle
to close it has three open edges, and no triangle with an area can be made between three corners on a line; tried
on a cube, `info` says "nothing that can be done automatically"). A cavity that touches, crosses or overlaps another
shell of its solid is not a repair either: the export refuses it with the reason (below). **Limits that remain**,
found by the review and
tried: a gap wider than the weld tolerance (`1e-5` of the diagonal) between two parts of one solid gives **two closed
solids**, and the notice "2 holes closed" does not say so; an island of open triangles of more than one triangle
(a floating quad) is closed into a flat shell and the model is refused ("1 of 2 shells are flat and enclose no
volume"); a stray triangle is reported as "repeated triangles removed"; and of the eight ways to face the wall, the
cavity and a ball in the cavity, **two** are still exported as overlapping solids (all three outward, and all three
inward, which is turned whole into the first), because nothing says which piece is wrong: the table is in
[How hollow parts are written](#how-hollow-parts-are-written).

**Checked** (OpenCASCADE, outside `cargo test`): five CAD-like parts from
`scripts/make_parts.py`, each damaged on purpose six ways: holes, a flat hole, 7% of the
triangles turned around, repeated triangles, all of them together, and a crack of one unit
in the last place of every coordinate. After the repair the first five come back with the
same faces, volume, area and bounding box as the original part; the crack gives a valid
solid with the same faces and a volume within `1.4e-4`. Every combination of holes, turned
triangles, repeated triangles and cracks on one part closes (before, any combination with both
repeated triangles and cracks stayed open: five parts checked), and seven parts damaged in every
way and written with few digits were checked too. Damaged 3MF and OBJ models (copies
of `tee`, `bracket`, `shaft` and `combo`) give the same faces as the damaged STL, and so do damaged
PLY models (51 of 54 copies of `tee`, `bracket` and `combo` in four encodings repair to the original
solid; the other 3 are a bracket with all four kinds of damage at once, which the damaged STL refuses
in the same way). **Not
done:** opening a repaired model in Fusion, and trying the maintainer's own damaged files.
A repaired hole is a guess: it is closed with flat triangles between its corners, which the
file then holds as flat faces, and the notice says how many holes were closed.

## How hollow parts are written

A mesh can hold several closed pieces (shells), and a piece can lie inside another. A slicer or a CAD program writes
the cavity of a hollow part as a closed piece that faces **inwards** inside the piece that faces outwards, and the
export used to refuse such a file (two of the seven real models of [`samples/real-world/`](../samples/real-world/README.md)
were refused for it, and not because of the 3MF format). Now the cavity is a cavity. The file says what a piece is by
the way it faces, and what encloses it by where it lies; this is the non-zero winding rule that a slicer applies
(it fills where the pieces around a point add up to something positive), and it is what `nesting.rs` does:

| the piece faces | what lies round it, innermost | it is |
|---|---|---|
| outwards | nothing | a solid |
| outwards | a piece that faces outwards | one more solid; the two overlap, as they always did (no boolean operation is made) |
| outwards | a piece that faces inwards (a cavity) | a solid of its own, lying in the cavity |
| inwards | a piece that faces outwards | a **void** of that solid |
| inwards | nothing, or another cavity | a flipped part: the repair turns it, and with `--no-repair` the export refuses it ("1 of 2 shells face inwards but are not a cavity of any solid (they lie inside no solid): flipped parts are not supported") |

A piece that encloses (almost) no volume is still refused: it is neither a solid nor a cavity.

- **Orientation first.** Where the file is ambiguous the way a piece faces decides. The even-odd rule (nest by depth
  and ignore the facing) would make a hollow part of three nested pieces that all face outwards, but it would also
  hollow every legitimate overlapping body, and a slicer does not do that. So of the eight ways to face a wall, its
  cavity and a ball in the cavity (each outwards or inwards), the repair and the export give: the hollow part with its
  ball (2 solids, 1 void) for outwards, inwards, outwards and for the four ways that the repair turns into it;
  three overlapping solids for all outwards, and for all inwards (the export turns the whole model); and a solid with,
  inside it, a second solid that has a void (the ball is the void of the cavity-solid) for outwards, outwards,
  inwards.
  The maintainer may overrule the rule: it is in one place, `nesting::classify`.
- **How containment is decided.** By the bounding boxes first, then by the generalised winding number of one vertex of
  the piece about the triangles of the candidate (the sum of the solid angles of the triangles at the point over 4 pi:
  an integer away from a closed surface whatever the triangles look like, 1 inside a piece that faces outwards, -1
  inside one that faces inwards, 0 outside, a fraction on the surface, so there is no ray to graze an edge). One test
  per candidate pair; only the pieces that face inwards look for a container. A model with 500 cavities in one
  shell of 107,000 triangles takes about 4.6 s to classify (9.2 s for `solidify info`, which does it twice); nobody
  has such a file.
- **The pieces of one solid stay apart.** A cavity that touches the solid around it at a corner would make the surface
  not a manifold, and a cavity that pokes through the wall is open to the outside: both need a boolean operation. They
  are refused with the reason ("a cavity (12 triangles) crosses the surface of a solid (12 triangles): it is open to
  the outside, which needs a boolean operation, and that is not supported"; "two cavities (12 triangles and 12
  triangles) of one solid overlap"). Different solids may touch or overlap, as they always could. Crossing is judged by
  the extreme vertices of the cavity and others spread through it (at most 64 in all): a cavity whose surface crosses
  the wall between vertices, with every vertex inside, is not seen.
- **No loss of information.** A thin cavity is never refused for being thin: a wedge 0 to 0.01 mm thick over 3 mm in a
  block converts to a valid solid.
- **What is written.** A solid with voids is one `BREP_WITH_VOIDS(name, #outer, (#o1, ...))`; each void is an
  `ORIENTED_CLOSED_SHELL('', *, #shell, .F.)` of a `CLOSED_SHELL` written like the shell of any solid (its normals
  point away from the space it encloses, into the material) and the flag turns it round, which is the convention of
  ISO 10303-42 and what OpenCASCADE's own writer does; a solid in a cavity is one more `MANIFOLD_SOLID_BREP` in the same
  representation. The recognition sees the cavity as a shell like any other (the B-rep is built from a copy of the mesh
  with the triangles of the cavities turned), and the face report turns the faces back: a cylinder that bounds a cavity
  is `concave`, like a hole.

**Checked** (tried with the command line on nested cubes for this page, and in the [design note](voids-design.md)):
a cube of 10 with a cube of 4 inside it facing inwards is `1 solid(s), 12 faces` with one `BREP_WITH_VOIDS`; a ball in
the cavity is 2 solids; a cavity that is cut by the wall, or two cavities that overlap, exit 1 with the reasons above; a
single flipped cube beside a solid is turned by the repair. The model C (3 solids and 1 void, 2,632 faces) and the model B
(4 solids and 1 void, 155,389 faces) of the real models convert; OpenCASCADE reads the model C as valid with the volume of the
mesh to 8e-5 (the gate of 2026-11-16) and read the model B of the voids work, 154,954 faces, to 1.6e-7 (the design note; the
file of today was not judged again), and the test reader reads `BREP_WITH_VOIDS` and fails a void written the wrong way
round. The interfaces say the cavities: the command line writes `1 solid(s) and 1 void(s), 12 faces` and `info` a line
`Solids        : 1 and 1 void(s)` (only when there is a cavity: a model without one prints what it always printed), the card
of the result in the window says "Solids: 4. Voids: 1." and a row of the queue "Done. Faces: 6. Voids: 2. Deviation: up to
0 mm.", and the report of the Help menu says ", voids N" after the solids (`ExportReport.voids`). **Fusion**
(the maintainer, 2026-11-17: a hollow block opens as one body with the cavity; the model C, with a cavity 0.0105 mm thick at its thick end,
opens with two solids and its largest body as a surface body, which is open and not blocking; the window was never seen on a screen). **Not done:** a
boolean operation anywhere (overlapping solids stay overlapping).

## How text files with few digits are read

A recognised flat face is a set of triangles whose corners lie in one plane to within a tolerance: four
units in the last place of the largest coordinate, which is what the rounding of an `f32` can explain. A
text file may carry fewer digits than an `f32` has. A program that prints with `%g` (C) or with C++'s
default stream writes six significant digits, one that prints `%.4f` four decimals; every vertex is then
off the surface of the part by up to half of the last digit, and the corners of a face that is not square
to the axes are no longer coplanar to the precision of an `f32`. Before this step the bracket, the combo,
the chamfered part, the shaft and the tee, written that way, came out as hundreds or thousands of flat
triangles instead of their 17, 29, 12, 10 and 6 faces.

- **Counting the digits.** The digits are in the file, so the readers of STL (ASCII), OBJ and PLY count
  them (`precision.rs`) and the mesh carries the step the numbers were rounded to (`Mesh::resolution`, `0`
  when it is not known or no finer than an `f32`). Two readings are kept, because the two kinds of writer
  leave different traces: a writer of a fixed count of significant digits (`%g`, `%e`) gives that count to
  numbers of any size, and one of a fixed count of decimals (`%f`) gives the same decimals to all of them;
  the coarser of the two steps at the size of the model is the one the numbers were rounded to. Fewer than
  64 numbers say nothing, and a zero says nothing about the digits.
- **Two looks, the finer kept when it is as good.** The solid is recognised twice in `Solid::brep`: with the
  tolerance of an `f32`, and with one that follows the step (twice the step, a corner in three dimensions
  being off by up to 0.87 of it, and never more than a thousandth of the size of the model). Both are built, and
  the second is kept only when it comes to at most **80% of the faces BUILT** from the first **and no vertex of the
  mesh lies farther from its faces than that tolerance** (`Solid::brep`): the number of regions found is no judge
  (a coarse tolerance merges the facets of a curved surface into polygons: a 360-sided prism written with three
  significant digits was 402 faces and 0.14 mm of deviation against 270 faces and 2e-6 without the digits, and a
  `bracket` with four digits 276 faces and 0.15 against 157 and 9.2e-5). A mesh whose numbers are only round (a
  design on a grid) comes to the same faces at both, and keeps the finer tolerance. What is shown in the
  window and written in the report is the same function, so it is what is written.
- **Text files with seven digits or more, and binary files, have no digits to count.** A binary file may still have
  been rounded before it was written: its numbers say so (the next section).

**Where it stops** (faces of the bracket, the combo, the shaft and the rounded box, reference 17, 29, 10 and 26;
the current build, files written by a script from the binary STL): from seven significant digits or five decimals the
digits are not used (the reference); **six significant digits or four decimals give the reference** (deviation at
most 8.7e-5 mm); five significant digits give 48, 10,482, 10 and 9,042; four significant digits 157, 8,825, 706 and
8,825; three decimals 17, 10,505, 720 and 9,014. So it works from six significant digits or four decimals, and below
that only the axis-aligned parts (the bracket, the shaft) come out right. The second look costs about 29% more time on
a 204,000-triangle text file with few digits (measured by the reviewer) and nothing on a binary file.

**Limits.** A file rounded so coarsely that twice its step passes the cap of a thousandth of the size of the
model stays made of flat triangles; the deviation reported for a file with few digits is the rounding of its
numbers (7.7e-4 mm against 2.4e-5 mm for the same part as a binary file); and a mesh with noise, such as a
scan, has no exact surface to recover and is out of scope. **Checked** (OpenCASCADE and tests) only with
files made by the project's scripts: `%g` and `%.4f` text files of the bracket, the combo and the shaft (17,
29 and 10 faces, the same as their binary twins), of the squircle and the tab, and seven parts damaged in
every way; a tilted cube with five digits in a test. No file from a real program was tried.

### Binary files rounded to a decimal step (the lattice)

A binary file has no digits, but its numbers can say how they were rounded. In `model-a.stl` every `f32` coordinate
is the number nearest to a multiple of 0.001 mm (all of them; 0.1% to 6% of the numbers of every other sample lie on
such a lattice): the mesh was rounded to a micrometre before it was stored, so every vertex is off its surface by up to
5e-4 on each axis, and no tolerance of a few units in the last place can hold on its tilted faces. The numbers are
read like the digits of a text file (`precision::lattice_step`): the coarsest of 1, 2 and 5 times the powers of ten from
0.1 to 1e-5 on which all but a thousandth of the numbers lie. It needs 64 numbers, takes no step finer than 8 spacings
of the `f32` numbers (every number lies on it by chance) and no step coarser than a ten-thousandth of the diagonal (a
grid that the part was designed on, a block of whole millimetres, is not a rounding). `solid::prepare` makes it the
step of the mesh (`Mesh::resolution`) when the reader gave none, so that what follows the digits of a text file follows
it: the noise of the numbers (see [the sliver rule](#slivers-short-corners-and-the-order-of-the-search)), the limit for
the corners on a boundary, and the second look with the coarser tolerance (twice the step; kept at most 80% of the faces
and no vertex farther than the tolerance). One pass over the numbers, a few milliseconds on the model A.

**The model A is not improved, on purpose.** A mesh on a lattice of more than 60,000 triangles is not searched a second
time: on the model A the second look costs 3.6 s against 0.3 s the first time, builds 61,316 faces (-68%) and a STEP of
66.7 MB at a deviation of 0.016 mm, which the check of the distances refuses (the polygons are what a larger tolerance
does, not a recognition of a hull that is free-form), so the lattice leaves it as it was (192,669 faces then, 192,646 since the
chords). **Checked:** one test
part, a box of 40 x 30 x 20 mm with every edge rounded and its numbers rounded to a micrometre
(`testutil::quantised`): 1,302 flat faces without the lattice and 26 with it (6 planes, 12 cylinders, 8 spheres), at 5e-4,
1e-3 and 2e-3. **Limits:** the same part turned about a skew axis is not recognised (the nodes of the tangent junctions
are moved up to eight tolerances, which the guard refuses). Tried for this page with the binary of the lead's gate (`ac7335a`):
eight parts of `scripts/make_parts.py` (meshed finely, as that script does) with their numbers rounded to 1e-3 by a
small script outside the repository. `chamfered` and `stepped` came out as before (12 and 21 faces), the `bracket` as 17
faces but with its 10 cylinders written as free-form walls, and `combo` (29 faces), `domed` (29), `filleted` (12),
`tilted` (17) and `shaft` (10) did not: 10,505, 13,111, 22,428, 3,112 and 695 faces. So the rule is no cure for a
finely meshed part rounded to a micrometre (no build without the rule was tried to see whether it was worse before),
and only the model A is a real file of this kind.

## Where a part sits: text files are read about a centre

A mesh keeps its corners as `f32`, whose steps grow with the size of the number (7.6e-6 at 100 mm, 1.5e-5 at 150, 6e-5 at 600), and
the tolerance of the recognition follows the largest coordinate of the model. A part that sits far from the origin in its file was
therefore recognised from coarser numbers with a coarser tolerance than the same part at the origin: a rounded box of about 10,000
triangles, written as text with six decimals, was 26 faces at the origin and at x = 128 mm but 8,510 faces at (600, -250, 15) and
8,438 at (1000, 1000, 1000); a pin of 720 sides 3 faces and 408 at 1,000 mm. Since 2026-11-16 the readers of the formats whose numbers
are text (ASCII STL, PLY text and `double`s, 3MF; **OBJ is on hold and keeps `f32`**) have the numbers as `f64` before they round, and
`position.rs` does the rest ([3mf-audit.md](3mf-audit.md) section 4 has the measurements):

- **A round centre is taken off.** On an axis on which the model is far from its origin (its largest coordinate there is more than
  twice its size) the centre is the middle of the box rounded to a power of ten of the size of the part (55 mm gives 10), so that a
  number that was round in the file stays round (a plane at 140.5 is at 0.5 from a centre of 140, and the file written back says
  140.5) and a number with few decimals has no more. The centre is kept, as an `f64`, in `Mesh::offset`; a model that is not far from
  its origin keeps its numbers to the last bit, except that the numbers of ASCII STL and PLY text are parsed as `f64` and rounded
  once (they differ from the old reading by one step of an `f32` in about one number of 10^9).
- **The part is recognised about the centre, and the faces are moved back.** The recognition works on small, finely rounded
  numbers; `Solid::placed_brep` moves the finished B-rep back with `Brep::translate` (in `f64`: the vertices, the centres of
  circles, the point of every curved surface, the control points of the curves; the directions, the roles and the shells stay).
  What the STEP writer writes and what the analysis (`inspect.rs`) reports come from there, and the coordinates are written where
  the file puts them to the precision of the part (a box of 12.3 mm at x = 600 within 2e-6 of the file's numbers; rounded to `f32`
  where it stood it was off by up to 3e-5). `Mesh::resolution` is still the step of the digits at the size of the original numbers.
- **3MF.** The translation of the build item (and of the components) is not added to the numbers before they are rounded: it is the
  offset, exactly, together with the centre of a mesh that is stored far from its own origin, so the object is recognised in its own
  frame, which is where the CAD's round numbers are. The triangles that are left out (a slicer's modifiers) do not move the centre.

**Checked.** Parts of `testutil` written as text with six decimals: 26, 3 and 3 faces at every place (8,510, 408 and 1,234 the old way).
A guard (`position/guard.rs`, `threemf/slicer_tests.rs`) writes ten parts that have between them every kind of face the writer can say
(cylinders, a cone, a torus, spheres, free-form walls, circles, B-spline edges where surfaces cross), plain and turned about a skew
axis, as ASCII STL at the origin and at (600, -450, 300) and as 3MF with a build item and with a mesh stored far: the independent reader
finds the same counts and volume, every position the one at the origin moved by the shift, every direction the same, and the face
reports agree (a free-form wall has an origin that the report says and the STEP file does not); a deliberate fault in each part of
`Brep::translate` (the vertices, the centre of a circle, the origin of a surface, the profile of a wall, a pole of a B-spline...)
fails both tests. OpenCASCADE judged 20 conversions of text files written with seven digits at two far places (all valid, with the
box, volume and area of the text). The ASCII model A (43 MB) reads in 1.0 s and 69 MB. **Tried again for these pages** with the binary of the lead's gate (`ac7335a`): the turned `domed` and
`rounded_box` parts written as ASCII STL with nine significant digits are 29 and 26 faces at 0, 600, 1,000 and 2,000 mm along x.

**Limits.**

- **A binary STL (and a binary PLY with `float`s) has no digits to read back**: its numbers are final and its noise is in the file, so
  it is not touched (`Mesh::offset` is zero), and a decimal lattice is looked for instead (above). The same two parts as binary files
  at 1,000 mm are **still 2,001 and 2,039 faces** (8,132 and 8,173 with the build of `f61c972`, which had not the chords); `domed`
  is 999 at 1,100 mm; at 0, 100, 200, 300, 600, 700, 800, 900, 1,500, 2,000 and 3,000 mm both are 29 and 26 faces. The position is
  not solved for a file whose writer rounded its numbers where they stood.
- **Text with seven digits or fewer is a toss-up.** The position cannot give back digits that the file does not have: with fewer
  digits the noise (half a step, 5e-5 at these sizes) is as large as the tolerance of the recognition, and whether a face comes
  together is decided by how it falls. Ten parts of `make_parts.py` were written as ASCII STL with different digits at their own
  place, at (130, 90, 60) and at (600, 450, 150) and read both ways (the 20 cells that are far): with nine digits or more the new
  way finds the faces of the control at every place (the oval at (600, 450, 150) is 4 faces, 21 the old way); with seven digits it
  finds fewer faces than the old way in 4 cells and more in 2; with six digits most cells fail both ways (3mf-audit section 4). The
  old way was no better, it was differently lucky.
- **No text file from a real program** has been through this: the model A is binary (a lattice of a micrometre) and the model B is a
  3MF written by Bambu Studio (its faces went from 154,970 to 155,389, a free-form figure where what changes is how many pairs of
  triangles pass for a plane).

## How triangles become faces

Neighbouring triangles that lie in one plane are written as **one face**, with a
loop for its outline and one for each hole: a plate with 64 holes is one face with
64 holes, not thousands of triangles, and a part made of 2 million flat triangles
becomes a handful of faces. The faces and edges that remain are straight, and each
corner is the exact intersection of the planes that meet there.

- **What counts as flat.** A corner may lie off its plane by what the rounding of
  the stored numbers can explain (about four units in the last place of the
  largest coordinate, roughly `5e-7` of it for a binary STL). Anything less flat,
  such as the first facets of a fillet, stays as triangles, so the result never
  differs from the STL by more than the noise of its numbers. A small triangle (under 5% of the area of its
  region) is held to a stricter limit that follows the noise of the numbers and not the tolerance
  ([below](#slivers-short-corners-and-the-order-of-the-search)), and a corner on the edge where two
  surfaces meet may be farther off than a corner inside a surface: the limit for it is
  `Regions::boundary_tolerance` (a thousandth of a millimetre for a part of 33 mm and more, the same wherever the part
  sits). It is read where such a corner is judged: by the march over the units of a cone, a torus or a sphere
  (`bands::march_pass`, see [the countersink](#walls-of-real-meshes-oblique-ends-countersinks-and-the-tips-of-ovals)) and by
  `brep.rs` for the corners and the chords of the faces that end against anything ([chords](#chords-where-a-curved-face-ends-and-no-exact-edge-is-known)).
- **What is not recognised stays as triangles**, in the same solid. Today that is
  free-form surfaces that are no extrusion, and surfaces that meet along a curve that is
  no circle or line, except where a cylinder is cut by another cylinder or by a tilted
  plane ([below](#how-the-curves-where-a-cylinder-is-cut-are-found)); the cylinders, cones,
  tori, spheres and free-form walls below are found.
- **If a region cannot be a clean face** (its outline is not one loop with holes)
  it goes back to triangles and the file is still a valid solid.
- Use `--triangles` (or **Settings > Surfaces > One face per triangle** in the
  window) to get one face per triangle, as before this stage. With merging on, the
  result card of the window also says how many faces are made of several triangles
  (*Flat faces*).

## How cylinders are found

A CAD exporter writes a hole, a bore, a boss or a rounded edge as a ring or a strip
of long thin flat facets. Among the flat faces just made, Solidify looks for facets
that share straight, parallel edges and turn a little from one to the next, fits
a circle through their corners and keeps the group only if it behaves as a cylinder
does: the corners lie on the circle, the facets turn by what two chords of that
circle turn by, they are about as wide as each other, their normals all point away
from the axis (a boss) or all towards it (a hole), and the group ends against flat
faces perpendicular to the axis (the rim is a circle) or parallel to it (a tangent
line, as at a fillet). The result is one **cylindrical face** bounded by true
circles and arcs.

- **Round numbers.** The radius, the centre and the axis are the vertices' own, so
  a hole designed with radius 3.2 is written 3.2, not `3.1999996`, when the digits
  allow it.
- **Not mistaken for a prism.** A closed ring needs at least 8 facets and an arc at
  least 3: a hexagonal bar stays a hexagon, as it may well be one.
- **An arc ends in a short facet.** The angle of an arc is rarely a whole number of the steps an exporter cuts it in,
  so it ends with what is left. The facets at the ends of an arc (those with one neighbour in the group) may be
  narrower than a third of the median width, never wider than three times it; inside an arc and all round a ring a
  facet must be within a factor of three of the median, as before, and the turn between facets is still told by the
  circle. The stepped bore of the arch in `model-f.stl` has arcs of 57 and 63 facets of 0.2864 mm and a last one of
  0.0459 mm: none of its cylinders (r = 6.1 and 7.1) was found, and the arcs were free-form walls with the flat walls
  beside them merged in. The arcs are found now (a test on a quarter circle with a short last facet), but **the three
  arcs of that stepped bore (radius 6.1, 7.1 and 6.1) are still refused** in `analyse_arc_cuts`: at the four corners of
  every arc the last chord of a ring is 0.04 mm long and 2e-3 mm off the height of the ring, and along the axis the arcs end
  against zigzag fillets that are no flat face (`doc/walls-design.md` 5.2). model F has 6 cylinders, 6 cones and 12 tori
  since the chords, and none of them is that bore ([the table](../samples/real-world/README.md)).
- **Not recognised yet** (they stay as small flat faces, in the same valid solid): a
  cylinder that ends against facets that are no cone, torus or sphere either (below), and
  a cylinder cut by anything but another cylinder or a tilted plane. A cylinder that meets
  another cylinder or a tilted plane (a hole drilled across a shaft) is found: see
  [How the curves where a cylinder is cut are found](#how-the-curves-where-a-cylinder-is-cut-are-found).
- `--planar` (or **Settings > Surfaces > Merge flat faces** in the window) turns
  the search off, as `--triangles` turns merging off. Recognising shapes is the
  default in both: a converter should find a cylinder by itself.
- The search is one more pass over the model (see the speed in [What is supported](roadmap.md#what-is-supported)).

## How cones, tori and spheres are found

Chamfers, countersinks, the rounded rim of a boss or the fillet at its foot, and
domes are rings of facets between two circles. Solidify **marches** over them from a
circle it already knows, the circular edge of a flat face or the end of a cylinder.
That circle gives the axis, and every corner of the facets across it is described by
two numbers: its height along the axis and its distance from it. Together they trace
a curve, and the march goes on while the corners stay on one: a **straight line** is
a **cone**, a **circle off the axis** a **torus**, a **circle centred on the axis** a
**sphere**. The corners lie on the true surface, so the angle of the cone and the
radii of the torus and the sphere come out exact, as round numbers where the digits
allow it.

- **A ring is the edge of two faces.** A cylinder that ends against a chamfer is a face
  only if the chamfer is one too, and the other way round: the candidates stay when
  what lies across each of their circles is a flat face perpendicular to the axis or
  another candidate that stays, and go back to flat faces otherwise.
- **Parts of rings too.** A band does not have to go all round: the corner of a plate
  with a rounded or a chamfered top edge is a quarter of a torus or of a cone, and every
  corner of a box with all its edges rounded is a patch of a sphere. They are found the
  same way, from the end of the cylinder next to them, and kept when everything beside
  them (the strips along the sides, the flat faces tangent to a cone) is recognised or
  flat.
- **What it does not find:** a ring whose axis is not that of the circle the march starts
  from, and a cone or a torus that is next to no circular edge, flat face or cylinder that
  is recognised.
- A cone to its apex, a sphere cap and a dome are one face with a single circle;
  a band that goes all round is two circles and a seam (a line on a cone, an arc on a
  torus or a sphere).

## How faces are aligned

Every plane and every curved surface is fitted on its own, so what a CAD system made
parallel, perpendicular or coaxial comes out a few parts in ten million off, whichever
way the part lies (the numbers of an STL are `f32`). The CAD would see two faces that
are *almost* parallel, and the circle where a hole meets a plate would not be quite in
the plane of the plate (a strict reader of the file says so). After the shapes are found
Solidify gives the design back:

- planes that are parallel get one normal; a cylinder, cone or torus whose axis is
  parallel to a normal, or to another axis, takes the same direction;
- what is perpendicular to the heaviest faces is made exactly perpendicular: a hole
  square to its plate, a wall square to the base;
- the axes of surfaces that lie on one line become one line (the steps of a shaft, a
  counterbore), and the point of an axis along a coordinate axis gets the round decimal
  of the design;
- cylinders, fillets and spheres whose radii are the same number get the same radius
  (the mean, at a round decimal if one is near).

**A change is made only if the data cannot tell the difference.** After it every corner
of the face must still lie within the tolerance of the mesh of its surface (the distance
that decided it was flat or round in the first place), so nothing moves further than the
noise of the numbers, and a real slope stays a slope (2 mm in a thousand is not
straightened). The directions are settled heaviest first, by area, since a large face has
the best normal: the first against the axes of the coordinate system, then against what
the heavier faces decided.

Checked on the 14 CAD-like parts, plain and turned about a skew axis and moved: the worst
departure from parallel or perpendicular among the faces of a turned part went from
`1e-7` (`8e-6` for a part four metres from the origin, where `f32` is coarse) to `1e-12`,
which is as much as the twelve decimals of the file can say; the solids stay valid in
OpenCASCADE with the same faces, volume and area.

Not done: angles other than a right angle and a straight one (a 45 degree chamfer plane
is parallel to the others of its kind, but not set at exactly 45 degrees to its
neighbours), equal distances between parallel faces and other relations between heights.
A free-form wall is left as it was fitted, as a sphere is (`regular.rs`): on a part that is turned
its axis is 1e-8 to 5e-8 from being parallel to the flat faces that it should be parallel to
(measured on the oval, squircle, tab and dee parts), where the aligned faces are exact to 1e-11.
`--shapes` (**Settings > Surfaces > Recognise shapes**) recognises the shapes and leaves
them as they were fitted.

## How free-form walls are found

A plate cut to an oval, a slot, the flank of a clip: a part that is an outline extruded has
walls of long thin facets like those of a cylinder, but the outline is any smooth curve.
Among the flat faces the cylinders left, Solidify looks for chains of facets that share
edges parallel to one axis and turn by at most 20 degrees from one to the next. Seen along
the axis, every facet is a chord, and the corners where the chords meet are points of the
outline, which lie on the true curve like those of any tessellation. A **cubic B-spline**
is passed through them, and the wall is that curve swept along the axis (a STEP
`SURFACE_OF_LINEAR_EXTRUSION`); the edges where it ends against a plane are the same curve
in the plane (`B_SPLINE_CURVE_WITH_KNOTS`).

- **Smooth, or it is a polygon.** A chain is taken only if each corner is where a cubic
  through its neighbours puts it (within the noise, or a third of the bend it makes): a
  polygon with real corners stays made of flat faces, as does everything that turns by
  more than 20 degrees between two facets.
- **Ends at two heights**, like a cylinder, against planes perpendicular to the axis or
  against what is recognised as a surface; a wall meets a plane parallel to its axis, or
  another wall or cylinder with a parallel axis, along a straight line.
- **Closer than the mesh.** The corners lie on the true curve and the chords between them
  do not: an oval plate with an oval hole converted from its STL has the volume of the
  two ellipses to a few parts in a million, where the mesh is 2e-4 off.
- **An ellipse is one wall, not arcs.** Where the curvature of an ellipse is stationary a
  cylinder fits three facets or more to the noise of the numbers, and when the cylinders were
  searched first an oval was a chain of arcs and free-form pieces that met along lines (14
  faces). The walls that start from the outline of a flat face are now looked for before the
  cylinders (below, and [the order of the search](#slivers-short-corners-and-the-order-of-the-search)):
  the oval plate with its oval hole is 4 faces, the faces of the original part. A circle stays
  a cylinder.
- **Not found by chains:** a wall that the exporter meshed with staggered nodes (OpenCASCADE
  does it for a wall that is a B-spline surface): its facets lean by up to a degree and are not
  a chain. It is found another way, below. The curves that surfaces make where they meet are
  found only where a cylinder is cut (below), and free-form surfaces that are no extrusion are
  not done.

### Walls found from the outline of a flat face

An exporter that meshes a wall that is a B-spline surface puts the nodes at different heights on
neighbouring facets: the triangles lean (up to a degree) and no two are coplanar, so the search over
chains cannot see the wall (a squircle plate, a D, a tab with a curved end stayed flat). What the wall still has is that every corner lies on the true surface, and so, seen along the
axis, on the outline; and the outline is known where the wall meets a flat face. So the search starts
from a flat face:

- **Runs.** The boundary loop of a flat face is cut into the stretches that bend smoothly: not across
  a turn of more than 20 degrees, and not along a straight side (three corners on a line, or an edge many
  times longer than those either side), so that planes stay planes.
- **Arcs and flats are left to the cylinders.** A run made of arcs and the straight chords between them (a slot with
  short flats, a flat tangent to a rounded corner) is what a designer draws with lines and arcs, and a CAD system edits
  it as planes and cylinders, not as one spline. A run is set aside when every corner of it is on an arc (at least eight
  corners within the rough tolerance of one circle; the outline is cut at its longest chord, because an outline that is
  smooth all round has no real corner to cut at), and so is an open run that ends in such a chord. The search for
  cylinders takes the arcs, and a late pass (`late_outline_walls`) marches over what it did not take, so
  a run whose arcs are no flat facets still gets its wall. On `model-g.stl` the two arcs of radius 14 at its ends
  were a spline each and are cylinders of radius 14.0004 now (503 to 459 faces, 5 to 7 cylinders, 0 to 2 cones with this change
  alone; 91 faces with the ones of [the next sections](#walls-of-real-meshes-oblique-ends-countersinks-and-the-tips-of-ovals));
  on model D four free-form walls are cylinders (20 to 24 cylinders, 6 to 2 free-form).
- **The march.** From a run it goes over the facets and flat regions whose corners, seen along the axis
  of the face, are on the curve through the run's corners; it leaves out those that lean too much or whose
  chord leaves the curve (the straight side of a D), and makes a wall of every connected piece: a
  spline through all its corners (not bulging between them, thinned within a quarter of the tolerance),
  every corner within 1.5 tolerances of it or left out and the rest looked at again, two heights, and
  the side of the material taken from the facets. The walls of a part with flat sides are several pieces
  of one curve, and each is a face. These walls are looked for before the cylinders and the strips of facets.
- **The edge is the profile.** The edge where such a wall meets a flat face used to be a spline through the
  corners of the chain, which agrees with the wall only as well as two different splines through the same
  points do. The wall is swept from a profile, so the control points of the profile are taken onto the plane
  of the face (an affine map, which maps the curve) and written as the edge: its deviation from the wall is
  nil, and the two agree to the last digit. A flat face bounded by two edges is valid when one of them is a
  spline (the flat end of a D).
- **Faster.** The search for the nearest point of a B-spline keeps the samples of the curve and uses arrays
  for the basis functions: a squircle of 1,400 triangles took 3.6 s and takes 0.17 s.
- **Reported as a hole only where the material is outside it.** The face report and the faces list read the
  sense of a wall as "the material is outside the surface", as for a cylinder, and used to call both the
  outline of a plate and the hole in it holes; `Extrusion::material_outside` now judges it on the wall.

Example (`scripts/make_parts.py`, converted with the current build): the `squircle` plate, whose outline and
hole are B-splines (5,726 triangles), is 4 faces, 2 planar and 2 free-form, with a deviation of 0 mm; the
`oval` plate with an oval hole (1,324 triangles) is 4 faces, 2 planar and 2 free-form (14 faces, 6 of them
cylindrical, before M5 step 3). **Checked** (OpenCASCADE): 44 parts in both modes, the volume of the walls taken from a fine tessellation
(OpenCASCADE's own integral is off by up to `1e-2` for those faces). **Limits:** the march starts from a flat
face, so a wall that ends against none is not found; **not opened in Fusion**, and none of the maintainer's own
files tried.

## Slivers, short corners and the order of the search

The curved surfaces are looked for in a fixed order, and what one step takes is out of the reach of the next
(`shapes::search`):

1. the **free-form walls that start from the outline of a flat face** (the circles of an outline, and the runs made of
   arcs and flats, are left to the cylinders);
2. the **cylinders**, from the facets that are left;
3. a late pass of the **outline walls** over the runs that the cylinders did not take;
4. the **free-form walls that are chains of facets**;
5. the **cones, tori and spheres**, marching from circles that are already known;
6. the **wall of a hole drilled across a cylinder** (no ring to start from), looked for beyond the rim of the cylinder
   it cuts.

A candidate stays one until it is known what lies across its circles (a circle is the edge of exactly two faces):
`resolve` keeps the ones whose neighbours are flat or kept, and the rest go back to being flat regions. The walls come
before the cylinders because an ellipse has places, where its curvature is stationary, that a cylinder fits to the
noise of the numbers once the mesh is fine: the cylinders took them and the wall was left in pieces (an oval plate was
14 faces, 59 turned, 17 with six digits and hundreds at a fine tessellation).

Three more things make the search hold on meshes that a real exporter writes:

- **The slivers of a sphere.** A finely meshed sphere puts a row of nodes a few hundredths of a millimetre from the
  circle where it meets a fillet. A sliver between that row and the circle is flat to within the tolerance of the long
  facet beside it, so the flat region of that facet takes it in now and then. The facet is then no quad: one of its
  corners is off the cylinder, or an edge of it slants away from the end, and the strip of the cylinder breaks there.
  Because a cylinder is kept only with the sphere that ends it, and the sphere only with the cylinders round it, one
  such facet used to cost the whole box of rounded edges (`rounded_box` at an angular deflection of 0.05: 32,377
  faces, now 26). A group that is a cylinder but for such facets says which triangles to take out of which regions
  (a neighbour whose corners are off the cylinder, or a member whose edge at the end slants, when the sliver is small
  beside the rest of its region); the search is made again **once** with those triangles free, and its result is kept
  only if the surfaces then cover more triangles. A model with no such facet is not touched.
- **The limit for a small triangle follows the noise of the numbers, not the tolerance.** The region of a flat facet lets
  go, at the end of its growth, of the triangles that are smaller than 5% of its area and farther from its plane than
  a limit: they are the slivers of a neighbouring surface that the tolerance lets in. The limit was half of the
  tolerance, which is four units in the last place of the largest coordinate and so grows with the distance of the part
  from the origin, while a sliver is off the plane by the geometry of the mesh, the same wherever the part sits. At a
  tolerance of 9.43e-5 the limit took in a triangle 4.4e-5 off the plane of its facet (0.196 by 0.046 mm, the first
  of a sphere beside a facet of a cylinder): 17 of 739 facets had three or four triangles, the strips of the cylinders
  were no quads, and all 13 cylinders and 9 spheres of the turned `domed` part were lost (29 faces at 35 of 71
  positions from 0 to 700 mm in steps of 10, about 8,700 at the other 36). The limit is now the smaller of half of the
  tolerance and twice the noise of the numbers (`Regions::noise`: half the length of the vector of the `f32` spacings
  at the largest coordinate of each axis, or 0.87 of the step of a text file with few digits or of a binary file on a
  lattice when that is larger, where half of the tolerance is the smaller and nothing changes). The noise is that of the
  whole mesh and not of the triangle: a program that turns and moves a mesh in `f32` leaves every vertex off by the
  rounding at the size of its largest numbers, also those that end near the origin, and a limit from the numbers of
  each triangle rejected jittered flat faces and added 24 to 160 faces to model G, model D and the model E. **Checked**
  ([the tolerance note](tolerance-design.md)): 44 parts, plain and turned, at 12 positions: 31 results differ from the
  part at its place with the old rule and 28 with the new (the constant 2; at 1 it is 73 of 358); the x-scan of `domed`
  turned fails at 5 of 71 positions instead of 36. On the real models at their place the faces went up by 0.4% at most
  (model E +57, model F +23, model D +4, model G +2; the model A +78 at that commit and unchanged since the lattice),
  small triangles that were merged and are faces now; the commit measured no change of the deviation or of the size
  of the file.
- **A facet with a sliver stays in its strip, and the sliver is asked to be taken out.** A facet whose region took in a
  small triangle of another surface has corners that are off the cylinder (the sliver's). When they are off by more than
  the strict limit (1.5 tolerances) and less than the rough one (3, the limit while a group grows) the facet joins the
  group, the final fit used to drop it again, and a dropped member broke the strip: the cylinder and the sphere beside it
  were lost with every facet of the strip, for three facets in a hundred of a part 200 mm from the origin. The final fit
  keeps a facet when its core corners are on the cylinder and the rest is small and one piece, looks at the group
  without those triangles and, if it is a cylinder then, asks for them to be taken out (`Trim`), which `shapes::find`
  does before it looks again; where the group is refused anyway the older rescue runs with both lists of slivers.
  **Checked** (the commit): 44 parts at 7 positions from the origin to +600 mm: 298 conversions the same, 10 better (8,403
  to 8,770 faces become 26 to 29), none worse; the seven real models and the 88 conversions of the regression
  unchanged. **Tried again for these pages** with the binary of the lead's gate (`ac7335a`), the turned `domed` and
  `rounded_box` moved along x: 29 and 26 faces at every position tried **except at 1,000 mm, where they are 2,001 and 2,039
  faces** (8,132 and 8,173 with the build of `f61c972`), for the numbers of a binary file; as text they are 29 and 26 everywhere (see
  [Where a part sits](#where-a-part-sits-text-files-are-read-about-a-centre) and
  [What is not recognised yet](#what-is-not-recognised-yet)).
- **Corners with six facets.** The cone of a chamfer or the torus of a rounded edge that runs round the corner of a
  plate is a band with as many facets as the corner has. A quick export (a linear deflection of 0.2 mm on a radius of
  6 mm) gives six, and the march gave up below eight: a coarse `combo` was 69 faces. A march that starts from a known
  circle now takes six; the search for the wall of a hole across a cylinder, which has no circle to start from, still
  wants eight.
- **Walls that are cut in big triangles.** The walls of an ellipse meshed at an angular deflection of 0.05 have nodes
  at hundreds of heights, triangles that lean by up to eleven degrees and run across thirty degrees of the curve, and
  corners at no regular spacing. The limits were widened for them: the normal of a triangle may lean from being at right angles to the axis by
  a sine of 0.4, 23 degrees (it was 0.17, 10 degrees; a cap, a chamfer and a fillet are far above that), a chord may sag 6.5% of its length (15% for a triangle on its own),
  the curve is made through corners no closer than a tenth of the spacing of the nodes of its edge, and an edge more
  than four times longer than its neighbours is a straight wall (six before).

**Checked** (OpenCASCADE and by running the build): the faces of `rounded_box`, `domed`, `combo` and the oval at the
tessellations above, before and after, are in the [changelog](changelog.md#m5-step-3---the-recognition-on-real-meshes).
**Limits:** a sliver is trimmed only when it is the occasional one (if every facet of a cylinder has one, as in a
regular mesh, nothing is trimmed); a file written with five significant digits and a mesh with noise still fail
(reported: 48 to 6,980 faces on the test parts written with five digits); **not opened in Fusion**, and none of the
maintainer's own files tried.

## How the curves where a cylinder is cut are found

A hole drilled across a shaft ends, where it meets the shaft, in a saddle-shaped curve; a pin
cut at an angle ends in an ellipse. No ring and no straight line describes such an end, so a
cylinder used to be a face only if it ended in rings and tangent lines, and these holes stayed
flat triangles (the `shaft` test part: 749 faces). Now the cylinder is a face and the curve is a
B-spline edge, as for the miters of two chamfers.

- **Cuts.** While a cylinder grows from its facets, an edge that is neither a chord of a ring
  nor allowed by the kind of group is kept as a *cut* instead of refusing the group. The cuts are
  sorted into closed loops, each going once round the axis (an end of the cylinder, as a ring
  does) or not at all (a hole in it); lines that dangle off a loop are left out. Across a loop
  there is one flat face that is neither perpendicular nor parallel to the axis (a tilted
  plane), or a surface that is found as well (the other cylinder).
- **The wall of the hole.** It has no flat facets (a mesher writes it as a strip of triangles
  between its two rims) and no circle to start from. The triangles across the cuts of a cylinder
  are the wall: a cylinder is fitted to their corners (the axis from their normals, which are all
  at right angles to it, then Gauss-Newton over the axis, a point on it and the radius), grown
  over the triangles whose corners lie on it, and kept if it ends in two curves that go round
  it (or a ring and one) and has no wide facet (a hexagonal hole is no cylinder).
- **The curve.** One closed B-spline edge, shared by the two faces. Every corner of the rim is
  moved onto both surfaces (Gauss-Newton), the curve starts at angle 0 about the axis of the
  surface it goes round, and only as many corners are kept as stay within a quarter of the
  tolerance of the surfaces halfway between them (the 172 corners of a rim become 45 to 60
  control points). How far the curve is from the surfaces goes into the uncertainty the file
  declares, as for circles. A closed B-spline is closed with the tangent of the parabola through
  the start and its two neighbours (the first-order one was off by up to `2e-4` mm where the
  steps round a rim are unequal).
- **The seam.** A face that goes all round a cylinder has a seam along its axis. If it would
  run through a hole (a hole along y through a shaft along z), the start of the circles is turned
  about the axis to the middle of the widest stretch no hole touches; a hole that cannot be
  cleared demotes its face to flat triangles.
- **Limits.** Only a cylinder against another cylinder that is not parallel to it, and a cylinder
  against a plane that is neither perpendicular nor parallel to its axis, and only closed curves.
  A cone, a sphere or a torus across a cylinder, open curves and overlapping cuts stay flat.
- **Checked** (OpenCASCADE): the parts of `scripts/make_parts.py` `shaft` (749 faces before, 10
  now), `tee` (a pipe with a branch fused on its side: 1,103 to 6), `blind` (a hole that stops in
  a pin: 600 to 5), `slanted` (a pin cut by a plane at 30 degrees, with a tilted bore: 422 to 4)
  and `drilled` (two holes across one wall: 1,311 to 5) are valid solids with those face counts;
  the 14 earlier parts and the oval were checked too; the same faces come out of the STL, the 3MF,
  the OBJ and the PLY of those parts. **Not done:** opening these files in Fusion, and trying the
  maintainer's own files.

## Walls of real meshes: oblique ends, countersinks and the tips of ovals

Three more classes of wall that the searches above left as facets on the maintainer's models, found by reading what the exporter
really wrote. [walls-design.md](walls-design.md) has the evidence, the first versions that were wrong and what is left.

- **An arc that ends against a plane that cuts it obliquely** (`cylinder::analyse_arc_cuts`). An arc of a cylinder (a fillet, a
  rounded corner) ends in two lines along its axis, against flat faces tangent to it, and in two ends between them: a ring of chords
  at one height or, where a plane that is neither perpendicular nor parallel to the axis cuts it, an arc of an ellipse. The second was
  refused ("a slanted edge"): cuts were collected only for rings. Now the chains of cut edges of an arc are read: each runs from the end
  of one line along the axis to the end of the other and has one flat face across it that cuts the axis obliquely, or triangles that
  are no flat face (for `resolve` to confirm). An end whose neighbours are several flat regions is refused on purpose: the facets of a
  sphere beside one of its strips are flat regions one beside another, and a first version without that rule found 241 bogus arcs on a
  dome that supported each other. In `brep.rs` an open chain is written as a thinned B-spline through the corners projected onto both
  surfaces (`open_crossing_segment`). A plate with a rounded corner cut by tilted planes is 7 faces with one cylinder and two B-spline
  edges and the volume exact to 1e-4 (it was 18 faces). In model G the left fillet of the notch is a cylinder; the right one has zigzag
  facets and stays.
- **A countersink that cuts into the wall of a counterbore.** The largest class of model G: two counterbores (radius 3, 3 deep, the wall a
  zigzag of triangles) have the 45 degree countersink of the neighbouring hole cut into their wall, 368 of its 477 bad faces. Four
  things stood in the way. The vertices on the curve where the cone meets the wall are 1.3e-4 to 6e-4 off both surfaces (the tolerance
  there is 8.4e-5): `bands::march_pass` judges a corner on an edge that the group shares with another unit against
  `Regions::boundary_tolerance` now (1e-3 for this part) and keeps the strict limit for the corners inside. Tiny free triangles beside
  the group that lie on its surface to within that limit and face the way it does are taken in (not for spheres). A cone takes cuts as a
  cylinder does. And `brep.rs` meets a cone and a cylinder whose axes are parallel but not one line along a B-spline, and lets a face
  that goes all round have a loop of several edges. Model G 461 to **91 faces**, model D 2,892 to 2,315, the model C 3,099 to 2,978. A
  synthetic part of the class (a plate with a pocket and a hole whose countersink overlaps the pocket's wall, zigzag triangles, at
  150 mm from the origin) is 7 faces and was 295; with 2e-3 of noise, beyond the limit of the boundary, it is not recognised, and
  nothing is made up.
- **The tip of a small oval, and the test of curvature** (`extrusion::runs_of`). Far from the origin the free-form wall of a small
  ellipse was cut at its tip and the two facets there stayed flat faces: the oval of `make_parts.py` was 6 faces at +300 mm and 21 to
  26 at +600 mm (4 at the origin). Three corners of an outline within two tolerances of a line make a straight wall, which is a plane
  and ends the run, and at the vertex where an exporter starts a closed curve it puts two short edges. A loop that has no corner and
  whose flat-looking stretches are short (no longer than four times the edges beside them) is read whole, with those stretches taken
  for parts of the curve, when every corner of a stretch turns at half the rate, at least, of the weaker of the two corners either
  side of it; a flat does not bend at all and fails the test, and if nothing comes of the whole loop it is read run by run as before.
  A first version used the length alone and was wrong: it took the straight sides of the letters on the base of the model A for parts of
  their curves and six of its thirteen free-form walls went back to flat faces. The oval is 4 faces at +300 mm, at (-250, 120, 60) and
  at +600 mm along x and along z.

**Checked** (the walls note): OpenCASCADE judged model G, model D, model F and the model C valid, the 88 conversions of the regression
give no difference, and the position battery (44 parts of `make_parts.py`, plain and turned, at 0, +100, +200, +300 mm in x, +600 mm in
x and in z and at (-250, 120, 60)) has 0 of 308 conversions that differ from the same part at the origin; with the 12 positions of the
tolerance work (528 runs) 13 differ, all of them the `offset` part, whose numbers are on a grid of 6e-5, below the noise. A test
(`crates/solidify-core/tests/real_world.rs`) keeps model G at 100 faces or less, with at least 12 cylinders and 4 cones. **Not opened in
Fusion.** model G's largest deviation is 5.0e-4 mm (7.2e-5 before the arcs of radius 14 became cylinders: a corner of the arc against its
tangent flat is that far off, which is under the 1e-3 that a corner on a boundary is allowed).

## Chords: where a curved face ends and no exact edge is known

An edge between two faces is written as the curve the two surfaces make when it is a circle, a straight line or a curve that
`brep.rs` can find (a saddle, a conic). A torus that runs into a flat face that cuts it, a cone or a cylinder that ends against loose
triangles, a surface about another axis: the curve is none of these. The mesh has it as a chain of straight edges between corners that
lie on both surfaces, which is how the miters of two chamfers have been written since M3.4, and since 2026-11-16 (`chords.rs`) the
same is done for these faces instead of giving them up to triangles:

- **The face is the exact surface and its edges are the chords.** After the corners are placed the middle of every chord is measured
  against the surfaces it bounds, and the face goes back to its triangles when it is farther than `chords::chord_limit`: **1.5 times
  the sag of the facets of the faces it bounds** (a chord is a mesh edge, as faithful as the mesh itself), **at most 2e-3 mm** and never
  below the boundary limit. So does a corner that cannot be put on its surface within `Regions::boundary_tolerance`.
- **The file says how far the chords are.** It goes into the uncertainty that the file declares (the model E 5.6e-3 mm, model F 8.6e-3,
  the model A 4.2e-3; the `Deviation:` line, which measures the vertices of the STL, says 2.0e-4, 2.3e-3 and 1.8e-4), and a file with chords keeps seven decimals in its positions: rounded to a thousandth of an uncertainty of 5.6e-3, six
  decimals, three thin triangles of the model E (3 to 14 mm long, 0.03 to 0.5 mm wide) are no valid faces for OpenCASCADE. The file of
  the baseline rounded to six decimals had the same three (and three more), so the rule was latent; only OpenCASCADE sees it, the reader of
  the tests judges by the declared uncertainty, which covers it.
- **What was freed in the search.** `shapes::resolve` no longer kills a band that is only a part of a ring (it ends along its profile,
  so it has sides) for a neighbour that is no surface found; a torus that is part of a ring may end against a flat face along any
  straight edge; and a profile circle whose centre is within twice the limit of the axis is a sphere and no torus (the model E had one
  with a major radius of 9e-5 and a minor of 0.3, a spindle that gave two faces OpenCASCADE finds invalid).
- **A switch for diagnosis.** `Regions.chords` and `StepOptions.chords`, **on by default**; off, the code is exactly the old one.

**Measured** (release command line, `real_world_report.py --step`): model F 8,716 to **5,390 faces** (12 tori, 6 cones and 6 cylinders
found; the file 7.1 to 4.0 MB), the model E 76,694 to 75,456 (58.3 to 57.2 MB; 14 cylinders, 11 cones, 5 tori and 4 spheres more), the
Model A 192,669 to 192,646 (10 cylinders more), the others unchanged; the 88 conversions of the regression give no difference.
OpenCASCADE judged model F, the model E (volume 2.7e-5, area 2.9e-5 from the STL's) and the model A valid. Tests that failed before: a
torus that ends against flat faces is 6 faces (1,728 triangles without chords), its file read back by the independent reader is a
closed solid with the volume of the sector within 1e-6, and a profile circle a hair off the axis is a sphere. **Not opened in Fusion.**
**What is left** is in [walls-design.md](walls-design.md) section 9 and in the table of [the real models](../samples/real-world/README.md):
the canal fillets (model F, the model E) need B-spline patches, the C-shaped rings round bores and the tangent blobs need a finder of
surfaces from loose triangles (`fit.rs`: **on by default since 2026-11-18**, see [rounds-design.md](rounds-design.md) sections 6-8), and a long arc that ends against loose triangles was tried and reverted because it made the
model E invalid in OpenCASCADE.

## What is not recognised yet

The searches above find the surfaces of a part that is meshed regularly and sits near the origin. The review of
2026-11-13 tried others and found these gaps (the page [Not recognised yet, and what can go wrong](roadmap.md#not-recognised-yet-and-what-can-go-wrong)
has the numbers and says which were tried again and which are the reviewer's):

- **The mitre of two equal fillets.** Where two rounded edges of equal radius meet at a corner, as on a block with
  its top edges rounded, the saddle search of the previous section does not apply (it takes closed loops, and a mitre
  is an open arc that ends on planes), and the cylinders die with it: 178 flat faces instead of 10 (tried again for this
  page with the binary of the lead's gate: 178 for four rounded top edges, 156 for two adjacent ones and 8 for two opposite
  ones). The chords above do not reach it, and the walls note names it as the clearest case for a finder of the exact
  mitre curve of two fillets, which is not started (`doc/walls-design.md` 5.3).
- **Distance from the origin.** The tolerance is four units in the last place of the largest coordinate; far from the
  origin it grows, slivers merge into the facets, and a rounded box can fall apart into thousands of faces (erratically:
  26 at 600, 8,204 at 1,000, 26 at 2,000 in the review). Since 2026-11-16 three things work on it: the limit for a small
  triangle follows the noise and a facet with a sliver is kept in its strip (above), and the readers of text numbers recentre
  the part ([Where a part sits](#where-a-part-sits-text-files-are-read-about-a-centre)). The position battery of the walls
  note (44 parts, plain and turned, at 7 positions, 308 conversions) has none that differs from the part at the origin, and
  with the 12 positions of the tolerance work only the `offset` part (numbers on a grid of 6e-5, below the noise).
  **It is not solved for a binary file:** tried again for this page, the turned `domed` and `rounded_box` as binary STL are
  **2,001 and 2,039 faces at 1,000 mm** (and 29 and 26 at the other positions tried), and `domed` 999 at 1,100 mm; as text with
  nine digits they are 29 and 26 at every one; a text file with seven digits or fewer is a toss-up. On the real models the
  position moved the faces only through the tolerance, in the same direction (a larger tolerance, fewer faces: the model A
  -23% and the model E -24% at +600 mm, polygons made of curved facets at a deviation 10 to 13 times larger), and model G stayed
  at about 500 faces wherever it sat: [the tolerance note](tolerance-design.md) has the measurements. A lossy option that
  trades geometry for faces was considered and left out on purpose.
- **No check of the finished solid.** Nothing looks at the B-rep before it is written, so a noisy file (six digits,
  far from the origin) can give a false free-form wall and, rarely, an invalid solid, in the default and `--shapes`
  modes (not in `--planar` and `--triangles`).
- **Spindle tori** (a corner rounded by less than the edge that runs into it) are written as `TOROIDAL_SURFACE` with the
  minor radius larger than the major one; Fusion's reading is unknown.
- **Overlapping holes** lose both walls (206 flat faces instead of 8), and a few other shapes that sit across two of the
  recognised ones stay flat: a pointed cone on a disc, a countersink that breaks out of the edge.
- **Organic and free-form surfaces that are no extrusion** stay single triangles (and two-triangle pairs): 99% of the
  faces of the model A, the model E and the model B, about 800 bytes each in the STEP file. A study of 2026-11-16 found that
  a smooth patch of thousands of triangles can be one trimmed B-spline surface face within a stated deviation, which
  would make the faces it replaces 8 to 30 times smaller (the survey of the real models, counting the bytes of the
  fitted patches only); a library for it exists (`nurbs/`) and the opt-in `solidify convert --nurbs` writes the
  patches that it fits as faces on B-spline surfaces, with a B-spline curve where a flat face cuts a patch (the model F
  2,055 faces to 1,726, the model E 74,508 to 43,050, the model A 192,646 to 141,096; no such file was opened in Fusion yet;
  [the note](nurbs-design.md)).
- **What is left on the seven real models** ([the table](../samples/real-world/README.md); the evidence is in
  [walls-design.md](walls-design.md) sections 5 and 9): the networks of rolling-ball fillets of the model E (30,776
  triangles) and the fillets at the ends of the arch of model F are canal surfaces, tori of equal minor radius whose axes
  wander by up to 90 degrees, which no analytic surface is: they need B-spline patches; the C-shaped rings round the bores
  of the model E, the flanks of the arch and the blobs of model D, where bores, fillet tori and corner walls join by
  tangent junctions, need a finder of surfaces from loose triangles (`fit.rs`, **on by default since 2026-11-18**: [rounds-design.md](rounds-design.md) sections 6-8);
  the three arcs of the stepped bore of model F are refused for their ends; the right fillet of the notch of model G (12
  zigzag triangles beside four pairs) is the case of the same finder. A long arc that ends against loose triangles was
  tried and **reverted**: it found the arch but made the model E file invalid in OpenCASCADE. The model A hull is organic
  and its numbers are rounded to a micrometre, and the model B is sculpted.
