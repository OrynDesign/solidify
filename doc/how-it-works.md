# How it works

> Local names in this page: model A is a hull-shaped organic model whose coordinates are rounded to a micrometre; model B is a hollow part (3 solids and 1 void) with a thin slit; model C is a sculpted articulated figure in a slicer 3MF (4 solids and 1 void); model D is a clamp-like part with a stepped arched bore and filleted tab rims; model E is a small bracket with counterbored and countersunk holes and a notch with a fillet; model F is a part with rounded corners and bores that blend into fillets; model G is a large part with a network of thin fillets. The models are not part of the repository: see [models.md](models.md).

Part of the [Solidify documentation](../README.md#documentation). This page says what the program does to a mesh and why; the code
layout and its decisions are in [Architecture](architecture.md), the reasoning behind each feature in [`design/`](design/).

## How a mesh is repaired

Most STL files found on the internet are not closed solids: a face is missing, two neighbours do not quite meet, some triangles
face the wrong way, a triangle appears twice. After reading (an STL, a 3MF, an OBJ or a PLY alike) Solidify checks what stops the
model from being a solid. If something does, and it can be fixed without guessing the shape of the part, the mesh is repaired and
each kind of repair is reported (a line of the command line, a notice of the window in the 17 languages). A model that is already
a valid solid is never touched; a model whose only fault is that every normal points inwards is turned inside out by the export,
with its note; `--no-repair` skips the repair, so that the model is refused with its reasons.

The steps, in the order the code makes them:

1. **Triangles that name one corner twice** have no area and are dropped.
2. **Short sides.** A triangle with a side no longer than the tolerance has almost no area: the two ends of that side are merged,
   as long as the surface stays a surface (up to eight rounds, because merging can expose another such triangle).
3. **Cracks.** Corners on the edge of a hole that lie within the tolerance of each other are merged into one of them (the first in
   the file). The weld also looks up the other corners of the mesh near each boundary corner, because a triangle that is there
   twice, once exact and once with its corners a hair off, closes the edges of its neighbours with its exact twin and hides the
   corners of the loose copy from the boundary. Two corners of one triangle are never merged, and a corner moves by at most the
   tolerance.
4. **Caps.** A triangle whose three corners are different and lie on one line has no area either, and its sides are too long for
   step 2. It is what closes a **T-junction**: a corner `m` lies in the middle of the side `u`-`w` of the triangle across from it,
   and the cap `u`, `m`, `w` fills the gap. The triangle across the longest side of the cap is cut in two at `m` and the cap goes:
   nothing moves, no corner is added. A strip of caps is cut from its end, one in each round (at most 64 rounds). A cap is left for
   the checks to report when its longest side has no other triangle (the mesh is open there), more than one, or one with no area
   itself. The cut and step 5 alternate at most three times, and a cap that waited for a triangle that a hole lacks is cut after the
   holes are closed (step 7). Caps are counted among the "triangles with no area removed". A real file showed it: model A (225,706
   triangles, closed) has 563 triangles with no area, 552 that repeat a corner and 11 caps, and it was refused for those 11.
5. **Repeated triangles.** A triangle that appears several times is kept once; two copies that face opposite ways (a wall of no
   thickness inside the model) cancel, and both go.
6. **Orientation.** Neighbouring triangles are made to agree on which side is outside, piece by piece, turning the smaller half of
   each piece.
7. **Holes.** Every hole is closed with triangles between its own corners, by ear clipping in the plane that fits the loop. No
   vertex is added or moved, no existing edge is used again and no triangle without area is made, so no dimension changes. A hole
   of more than 256 corners is left alone, and so is one that cannot be closed this way. **A stray triangle** (all three sides
   open) is a hole of three corners; closing it made the same triangle turned the other way, a shell that encloses no volume, so it
   is taken out together with the pair the fill made, the holes are closed again, and the notice counts it among the repeated
   triangles. **The repair is idempotent:** repairing what was repaired changes nothing.
8. **Pieces that face inwards.** The pieces are turned by the rule of the export, from the outside in (the rule is in
   [How hollow parts are written](#how-hollow-parts-are-written)): a closed piece that faces inwards and lies inside no other piece
   is a flipped part and is turned around; a piece inside a cavity must face outwards; a piece inside a solid keeps the way it faces
   (a cavity stays a cavity). Whatever lies in a piece that was turned faces the way its depth asks: outwards at an even depth,
   inwards at an odd one, so a hollow part with every normal reversed is turned whole and is the hollow part. A piece that faces
   inwards and pokes out of a solid it is partly in is a cavity open to the outside: it is not turned, and the export refuses it.
   Nothing changes where no piece was turned: a solid inside a solid that both face outwards stays two solids, on purpose.
9. **A pole spread over a line of corners** (second try). Some meshers write the pole of a sphere or the tip of a cone as a line
   of corners a few millionths of the diagonal apart, and close the hole between them with triangles with no area whose sides are
   also sides of the surface around: an edge is then shared by four triangles, which no step above can mend. When steps 1 to 8
   leave a mesh that the export still refuses, they are done again with a first step that merges the corners joined by the
   triangles that are small (all three sides within eight times the tolerance), as long as the corners of such a group are all
   within four times the tolerance of the one nearest to their middle, which they become; no corner moves. The second result is
   kept only if the export accepts it: otherwise the first stands, and the model is refused with the same reasons as before.

The **tolerance** is relative to the model: the larger of `1e-5` of the diagonal of its bounding box and `1e-6` of its largest
coordinate (the `f32` coordinates of a model far from the origin are coarser). The repair is deterministic.

**What it does not repair**, and the model is then refused with the reasons: edges shared by more than two triangles, holes of
more than 256 corners, shells that enclose no volume, a cap that cannot be cut, a needle whose short side was not merged, and **a
hole made of three corners on a line** (a cap that is missing: no triangle with an area can be made between three corners on a
line). **Limits that remain:** a gap wider than the weld tolerance (`1e-5` of the diagonal) between two parts of one solid gives
**two closed solids**, and the notice "2 holes closed" does not say so; two holes that face each other (the ring that a mesh lacks
between two loops, such as a countersink: each loop gets its own flat face and a thin slab closes where the ring was; the truth bench
has it on 2 of its 46 parts at the medium and fine mesh, where `BRepMesh` leaves a 45 degree cone ring of 0.4 mm without triangles, and
the result is 2.5 and 2.9 mm off the CAD there while the file declares 7e-3 mm, which is about the vertices of the STL); an island of open triangles of more than one triangle (a
floating quad) is closed into a flat shell and the model is refused ("1 of 2 shells are flat and enclose no volume"); and of the
eight ways to face the wall, the cavity and a ball in the cavity, **two** are still exported as overlapping solids (all three
outward, and all three inward, which is turned whole into the first), because nothing says which piece is wrong.

**Checked** in OpenCASCADE on five CAD-like parts of `scripts/make_parts.py`, each damaged six ways (holes, a flat hole, 7% of the
triangles turned, repeated triangles, all of them together, a crack of one unit in the last place of every coordinate): the same
faces, volume, area and box as the original (the crack within `1.4e-4` in volume), also on damaged 3MF, OBJ and PLY copies. **Not
done:** opening a repaired model in Fusion, and trying the maintainer's own damaged files. A repaired hole is a guess: the file
holds flat faces there, and the notice says how many holes were closed.

## How hollow parts are written

A mesh can hold several closed pieces (shells), and a piece can lie inside another. A slicer or a CAD program writes the cavity of a
hollow part as a closed piece that faces **inwards** inside the piece that faces outwards; the export used to refuse such a file (two
of the seven real models were refused for it). The file says what a piece is by the way it faces and what encloses it by where it
lies: the non-zero winding rule that a slicer applies, which is what `nesting.rs` does:

| the piece faces | what lies round it, innermost | it is |
|---|---|---|
| outwards | nothing | a solid |
| outwards | a piece that faces outwards | one more solid; the two overlap (no boolean operation is made) |
| outwards | a piece that faces inwards (a cavity) | a solid of its own, lying in the cavity |
| inwards | a piece that faces outwards | a **void** of that solid |
| inwards | nothing, or another cavity | a flipped part: the repair turns it, and with `--no-repair` the export refuses it |

A piece that encloses (almost) no volume is still refused.

- **Orientation first.** Where the file is ambiguous the way a piece faces decides. The even-odd rule (nest by depth and ignore the
  facing) would make a hollow part of three nested pieces that all face outwards, but it would also hollow every legitimate
  overlapping body, and a slicer does not do that. Of the eight ways to face a wall, its cavity and a ball in the cavity: the
  hollow part with its ball (2 solids, 1 void) for outwards, inwards, outwards and the four ways that the repair turns into it; three
  overlapping solids for all outwards and all inwards; and a solid with a second solid inside it that has a void (the ball is the void
  of the cavity-solid) for outwards, outwards, inwards. The maintainer may overrule the rule: it is in one place, `nesting::classify`.
- **Containment** is decided by the bounding boxes first, then by the generalised winding number of one vertex of the piece about
  the triangles of the candidate (1 inside a piece that faces outwards, -1 inside one that faces inwards, 0 outside; there is no ray
  to graze an edge). Only the pieces that face inwards look for a container. A model with 500 cavities in one shell of 107,000
  triangles takes about 4.6 s to classify (twice that for `solidify info`, which does it twice); nobody has such a file.
- **The pieces of one solid stay apart.** A cavity that touches the solid around it at a corner would make the surface not a
  manifold, and a cavity that pokes through the wall is open to the outside: both need a boolean operation and are refused with the
  reason ("a cavity (12 triangles) crosses the surface of a solid (12 triangles): it is open to the outside, which needs a boolean
  operation, and that is not supported"; "two cavities of one solid overlap"). Different solids may touch or overlap. Crossing is
  judged by the extreme vertices of the cavity and others spread through it (at most 64 in all): a cavity whose surface crosses the
  wall between vertices, with every vertex inside, is not seen.
- **No loss of information.** A thin cavity is never refused for being thin: a wedge 0 to 0.01 mm thick over 3 mm in a block converts
  to a valid solid.
- **What is written.** A solid with voids is one `BREP_WITH_VOIDS`; each void an `ORIENTED_CLOSED_SHELL` with the flag `.F.` of a
  `CLOSED_SHELL` written like any other (ISO 10303-42, and what OpenCASCADE's own writer does); a solid in a cavity is one more
  `MANIFOLD_SOLID_BREP`. The face report turns the faces of a cavity back: a cylinder that bounds a cavity is `concave`, like a hole.

**Checked:** a cube of 10 with a cube of 4 inside it facing inwards is `1 solid(s), 12 faces` with one `BREP_WITH_VOIDS`; a ball in
the cavity is 2 solids; a cavity cut by the wall, or two cavities that overlap, exit 1 with the reasons above. Model B (3 solids and
1 void) and model C (4 solids and 1 void) convert; OpenCASCADE reads them as valid with the volume of the mesh (8e-5 and 1.6e-7),
and the test reader fails a void written the wrong way round. The command line, the card of the result, a queue row and the Help
report say the voids, only when there is a cavity. **Fusion:** a hollow block opens as one body with the cavity; model B (a cavity
0.0105 mm thick at its thick end) opens as bodies with its largest one a surface body, which is not blocking. **Not done:** a boolean
operation anywhere (overlapping solids stay overlapping).

## How text files with few digits are read

A recognised flat face is a set of triangles whose corners lie in one plane to within a tolerance: four units in the last place of
the largest coordinate, which is what the rounding of an `f32` can explain. A text file may carry fewer digits than an `f32` has: a
program that prints with `%g` (C) or C++'s default stream writes six significant digits, one that prints `%.4f` four decimals; every
vertex is then off the part by up to half of the last digit, and the corners of a face that is not square to the axes are no longer
coplanar to the precision of an `f32`. Written that way, the bracket, the combo, the chamfered part, the shaft and the tee came out as
hundreds or thousands of flat triangles instead of 17, 29, 12, 10 and 6 faces.

- **The digits are counted** by the readers of ASCII STL, OBJ and PLY and the mesh carries the step the numbers were rounded to
  (`Mesh::resolution`). Two readings are kept because writers leave different traces (a fixed count of significant digits, or of
  decimals); the coarser step at the size of the model is the one. Fewer than 64 numbers say nothing.
- **Two looks, the finer kept when it is as good.** The solid is recognised twice: with the tolerance of an `f32` and with one that
  follows the step (twice the step, never more than a thousandth of the size of the model). The second is kept only when it comes to
  at most **80% of the faces built** from the first **and no vertex of the mesh lies farther from its faces than that tolerance**:
  the number of regions found is no judge (a coarse tolerance merges the facets of a curved surface into polygons: a 360-sided prism
  written with three significant digits was 402 faces and 0.14 mm of deviation against 270 faces and 2e-6 without the digits).
- **Where it stops** (faces of the bracket, the combo, the shaft and the rounded box, reference 17, 29, 10 and 26): from seven
  significant digits or five decimals the digits are not used; **six significant digits or four decimals give the reference**
  (deviation at most 8.7e-5 mm); five significant digits give 48, 10,482, 10 and 9,042; four give 157, 8,825, 706 and 8,825. Below six
  digits only the axis-aligned parts come out right.
- **Limits.** A file rounded so coarsely that twice its step passes the cap of a thousandth of the size of the model stays flat
  triangles; the deviation reported for a file with few digits is the rounding of its numbers (7.7e-4 mm against 2.4e-5 mm for the same
  part as a binary file); a mesh with noise, such as a scan, has no exact surface to recover. **Checked** only with files made by the
  project's scripts; no file from a real program was tried.

### Binary files rounded to a decimal step (the lattice)

A binary file has no digits, but its numbers can say how they were rounded. In model A every `f32` coordinate is the number
nearest to a multiple of 0.001 mm, so every vertex is off its surface by up to 5e-4 on each axis and no tolerance of a few units in
the last place can hold on its tilted faces. `precision::lattice_step` reads it like the digits of a text file: the coarsest of 1, 2
and 5 times the powers of ten from 0.1 to 1e-5 on which all but a thousandth of the numbers lie; it needs 64 numbers, takes no step
finer than 8 spacings of the `f32` numbers and none coarser than a ten-thousandth of the diagonal (a grid the part was designed on is
not a rounding). `solid::prepare` makes it the step of the mesh when the reader gave none.

**Model A is not improved, on purpose.** A mesh on a lattice of more than 60,000 triangles is not searched a second time: on model A the second look costs 3.6 s against 0.3 s, builds 61,316 faces (-68%) at a deviation of 0.016 mm, which the check of the
distances refuses (polygons are what a larger tolerance does, not a recognition of a free-form hull). A test box of 40 x 30 x 20 mm
with every edge rounded and its numbers rounded to a micrometre is 1,302 flat faces without the lattice and 26 with it; the same part
turned about a skew axis is not recognised; eight finely meshed parts of `make_parts.py` rounded to 1e-3 were tried and five stay
broken, so the rule is no cure for a finely meshed part rounded to a micrometre, and only model A is a real file of this kind.

## Where a part sits: text files are read about a centre

A mesh keeps its corners as `f32`, whose steps grow with the size of the number (7.6e-6 at 100 mm, 6e-5 at 600), and the tolerance
follows the largest coordinate of the model. A part far from the origin in its file was recognised from coarser numbers with a
coarser tolerance than the same part at the origin: a rounded box written as text with six decimals was 26 faces at the origin but
8,510 at (600, -250, 15). The readers of the formats whose numbers are text (ASCII STL, PLY text and `double`s, 3MF; **OBJ keeps
`f32`**) keep the numbers as `f64`, and `position.rs` does the rest:

- **A round centre is taken off** on an axis on which the model is far from its origin (its largest coordinate there is more than
  twice its size): the middle of the box rounded to a power of ten of the size of the part (55 mm gives 10), so that a number that
  was round in the file stays round and a number with few decimals has no more. The centre is kept as an `f64` in `Mesh::offset`.
- **The part is recognised about the centre, and the faces are moved back** (`Solid::placed_brep`, `Brep::translate` in `f64`), so the
  STEP writer and the analysis see the coordinates where the file puts them.
- **3MF:** the translation of the build item (and of the components) is the offset, exactly, together with the centre of a mesh stored
  far from its own origin; the triangles left out (a slicer's modifiers) do not move the centre.

**Checked:** parts written as text with six decimals are 26, 3 and 3 faces at every place (8,510, 408 and 1,234 the old way); a guard
writes ten parts with every kind of face, plain and turned, as ASCII STL at the origin and at (600, -450, 300) and as 3MF, and requires
the same counts, volume, positions moved by the shift and directions; OpenCASCADE judged 20 conversions of text files with seven
digits at two far places.

**Limits.**

- **A binary STL (and a binary PLY with `float`s) has no digits to read back:** its numbers are final and its noise is in the file, so
  it is not touched. The turned `domed` and `rounded_box` parts as binary files at 1,000 mm are **still 2,001 and 2,039 faces**
  (`domed` is 999 at 1,100 mm); at 0, 100 to 900, 1,500, 2,000 and 3,000 mm both are 29 and 26 faces. The position is not solved for a
  file whose writer rounded its numbers where they stood.
- **Text with seven digits or fewer is a toss-up.** The position cannot give back digits that the file does not have: with fewer
  digits the noise (half a step) is as large as the tolerance, and whether a face comes together is decided by how it falls. With nine
  digits or more the new way finds the faces at every place; with seven fewer in 4 cells and more in 2; with six most cells fail both
  ways. The old way was no better, it was differently lucky.
- **No text file from a real program** has been through this: model A is binary and model C is a 3MF written by Bambu Studio.

## How triangles become faces

Neighbouring triangles that lie in one plane are written as **one face**, with a loop for its outline and one for each hole: a plate
with 64 holes is one face with 64 holes, and a part made of 2 million flat triangles becomes a handful of faces. The edges that
remain are straight, and each corner is the exact intersection of the planes that meet there.

- **What counts as flat.** A corner may lie off its plane by what the rounding of the stored numbers can explain (about four units in
  the last place of the largest coordinate, roughly `5e-7` of it for a binary STL). Anything less flat, such as the first facets of a
  fillet, stays as triangles, so the result never differs from the STL by more than the noise of its numbers. A small triangle (under
  5% of the area of its region) is held to a stricter limit that follows the noise of the numbers and not the tolerance
  ([below](#slivers-short-corners-and-the-order-of-the-search)); a corner on the edge where two surfaces meet may be farther off than
  a corner inside a surface (`Regions::boundary_tolerance`, a thousandth of a millimetre for a part of 33 mm and more, the same
  wherever the part sits).
- **What is not recognised stays as triangles**, in the same solid: free-form surfaces that are no extrusion (unless `--nurbs`), and
  surfaces that meet along a curve that is no circle or line, except where a cylinder is cut by another cylinder or a tilted plane.
- **If a region cannot be a clean face** (its outline is not one loop with holes) it goes back to triangles and the file is still a
  valid solid.
- The result card of the window says how many faces are made of several triangles (*Flat faces*).

## How cylinders are found

A CAD exporter writes a hole, a bore, a boss or a rounded edge as a ring or a strip of long thin flat facets. Among the flat faces
just made, Solidify looks for facets that share straight, parallel edges and turn a little from one to the next, fits a circle through
their corners and keeps the group only if it behaves as a cylinder does: the corners lie on the circle, the facets turn by what two
chords of that circle turn by, they are about as wide as each other, their normals all point away from the axis (a boss) or all
towards it (a hole), and the group ends against flat faces perpendicular to the axis (the rim is a circle) or parallel to it (a
tangent line, as at a fillet). The result is one **cylindrical face** bounded by true circles and arcs.

- **Round numbers.** The radius, the centre and the axis are the vertices' own, so a hole designed with radius 3.2 is written 3.2, not
  `3.1999996`, when the digits allow it.
- **Not mistaken for a prism.** A closed ring needs at least 8 facets and an arc at least 3: a hexagonal bar stays a hexagon.
- **An arc ends in a short facet.** The angle of an arc is rarely a whole number of the steps an exporter cuts it in, so it ends with
  what is left. The facets at the ends of an arc may be narrower than a third of the median width, never wider than three times it;
  inside an arc and all round a ring a facet must be within a factor of three of the median. **Known failure:** the three arcs of
  the stepped bore of the arch in model D (radius 6.1, 7.1 and 6.1) are still refused in `analyse_arc_cuts`: at the four
  corners of every arc the last chord of a ring is 0.04 mm long and 2e-3 mm off the height of the ring, and along the axis the arcs
  end against zigzag fillets that are no flat face ([walls](design/walls-design.md)).
- **Not recognised yet** (they stay as small flat faces): a cylinder that ends against facets that are no cone, torus or sphere
  either, and a cylinder cut by anything but another cylinder or a tilted plane.
- Every conversion makes this search and no option turns it off: a converter should find a cylinder by itself. The search is one
  more pass over the model (speed: [roadmap](roadmap.md#what-is-supported)).

## How cones, tori and spheres are found

Chamfers, countersinks, the rounded rim of a boss or the fillet at its foot, and domes are rings of facets between two circles.
Solidify **marches** over them from a circle it already knows, the circular edge of a flat face or the end of a cylinder. That circle
gives the axis, and every corner of the facets across it is described by two numbers: its height along the axis and its distance from
it. Together they trace a curve, and the march goes on while the corners stay on one: a **straight line** is a **cone**, a **circle off
the axis** a **torus**, a **circle centred on the axis** a **sphere**. The corners lie on the true surface, so the angle of the cone
and the radii of the torus and the sphere come out exact.

- **A ring is the edge of two faces.** A cylinder that ends against a chamfer is a face only if the chamfer is one too, and the other
  way round: the candidates stay when what lies across each of their circles is a flat face perpendicular to the axis or another
  candidate that stays, and go back to flat faces otherwise.
- **Parts of rings too.** The corner of a plate with a rounded or a chamfered top edge is a quarter of a torus or of a cone, and every
  corner of a box with all its edges rounded is a patch of a sphere. They are found the same way, from the end of the cylinder next to
  them, and kept when everything beside them is recognised or flat.
- **Not found:** a ring whose axis is not that of the circle the march starts from, and a cone or a torus that is next to no
  recognised circular edge, flat face or cylinder.
- A cone to its apex, a sphere cap and a dome are one face with a single circle; a band that goes all round is two circles and a seam
  (a line on a cone, an arc on a torus or a sphere).
- **A cone may end against a flat face along any straight edge**, which gives the miter of two chamfers; the arcs of flat faces are
  seeds of the march (at least 8 consecutive corners on a circle); **cylinders of zigzag triangles** (an exporter that writes a
  cylinder as strips of different kinds) are found by a second march with straight profiles. A chain on a circle is no free-form
  wall, and cylinders on one surface that meet along a ring are one face.

## How faces are aligned

Every plane and every curved surface is fitted on its own, so what a CAD system made parallel, perpendicular or coaxial comes out a
few parts in ten million off, whichever way the part lies (the numbers of an STL are `f32`). The CAD would see two faces that are
*almost* parallel, and the circle where a hole meets a plate would not be quite in the plane of the plate. After the shapes are found
Solidify gives the design back:

- planes that are parallel get one normal; a cylinder, cone or torus whose axis is parallel to a normal, or to another axis, takes
  the same direction;
- what is perpendicular to the heaviest faces is made exactly perpendicular (a hole square to its plate);
- the axes of surfaces that lie on one line become one line (the steps of a shaft), and the point of an axis along a coordinate axis
  gets the round decimal of the design;
- cylinders, fillets and spheres whose radii are the same number get the same radius (the mean, at a round decimal if one is near);
- the pieces of one cylinder or cone that the search found apart, a few microns off one another and tangent along their edges, get one
  surface, the mean of theirs weighted by their areas (`unify.rs`), since a CAD program joins two faces only where their surfaces
  are the same; tori and spheres are not done.

**A change is made only if the data cannot tell the difference.** After it every corner of the face must still lie within the
tolerance of the mesh of its surface, so nothing moves further than the noise of the numbers, and a real slope stays a slope (2 mm in
a thousand is not straightened). Directions are settled heaviest first, by area, since a large face has the best normal. Checked on
14 CAD-like parts, plain and turned about a skew axis: the worst departure from parallel or perpendicular went from `1e-7` to
`1e-12`, as much as the twelve decimals of the file can say.

**Not done:** angles other than a right angle and a straight one (a 45 degree chamfer plane is parallel to the others of its kind but
not at exactly 45 degrees to its neighbours), equal distances between parallel faces. A free-form wall is left as it was fitted, as a
sphere is (`regular.rs`): on a turned part its axis is 1e-8 to 5e-8 from parallel to the flat faces it should be parallel to, where the
aligned faces are exact to 1e-11. The library's `FaceMode::Analytic` recognises the shapes and leaves them as they were fitted; the
program no longer asks for it.

## How free-form walls are found

A plate cut to an oval, a slot, the flank of a clip: a part that is an outline extruded has walls of long thin facets like those of a
cylinder, but the outline is any smooth curve. Among the flat faces the cylinders left, Solidify looks for chains of facets that
share edges parallel to one axis and turn by at most 20 degrees from one to the next. Seen along the axis, every facet is a chord and
the corners are points of the outline. A **cubic B-spline** is passed through them, and the wall is that curve swept along the axis (a
STEP `SURFACE_OF_LINEAR_EXTRUSION`); the edges where it ends against a plane are the same curve in the plane
(`B_SPLINE_CURVE_WITH_KNOTS`).

- **Smooth, or it is a polygon.** A chain is taken only if each corner is where a cubic through its neighbours puts it (within the
  noise, or a third of the bend it makes): a polygon with real corners stays flat faces, as does everything that turns by more than 20
  degrees between two facets.
- **Ends at two heights**, like a cylinder; a wall meets a plane parallel to its axis, or another wall or cylinder with a parallel
  axis, along a straight line.
- **Closer than the mesh.** The corners lie on the true curve and the chords do not: an oval plate with an oval hole has the volume of
  the two ellipses to a few parts in a million, where the mesh is 2e-4 off.
- **An ellipse is one wall, not arcs.** Where the curvature of an ellipse is stationary a cylinder fits three facets or more to the
  noise, and when cylinders were searched first an oval was 14 faces. The walls that start from the outline of a flat face are looked
  for before the cylinders: the oval plate with its oval hole is 4 faces. A circle stays a cylinder.

### Walls found from the outline of a flat face

An exporter that meshes a wall that is a B-spline surface puts the nodes at different heights on neighbouring facets: the triangles
lean (up to a degree) and no two are coplanar, so the search over chains cannot see the wall (a squircle plate, a D, a tab with a
curved end). What the wall still has is that every corner lies on the true surface, and so, seen along the axis, on the outline, which
is known where the wall meets a flat face. So the search starts from a flat face:

- **Runs.** The boundary loop of a flat face is cut into the stretches that bend smoothly: not across a turn of more than 20 degrees,
  and not along a straight side (three corners on a line, or an edge many times longer than those either side), so that planes stay
  planes.
- **Arcs and flats are left to the cylinders.** A run made of arcs and the straight chords between them is what a designer draws with
  lines and arcs, and a CAD system edits it as planes and cylinders, not as one spline. A run is set aside when every corner of it is
  on an arc (at least eight corners within the rough tolerance of one circle; the outline is cut at its longest chord, because an
  outline that is smooth all round has no real corner to cut at). A late pass (`late_outline_walls`) marches over what the cylinders
  did not take, so a run whose arcs are no flat facets still gets its wall.
- **The march** goes over the facets and flat regions whose corners, seen along the axis, are on the curve through the run's corners,
  leaves out those that lean too much or whose chord leaves the curve (the straight side of a D), and makes a wall of every connected
  piece: a spline through all its corners (not bulging between them), every corner within 1.5 tolerances of it or left out and the
  rest looked at again, two heights, and the side of the material taken from the facets.
- **The edge is the profile.** The wall is swept from a profile, so the control points of the profile are taken onto the plane of the
  face (an affine map, which maps the curve) and written as the edge: its deviation from the wall is nil, and the two agree to the last
  digit (a spline through the corners of the chain agreed only as well as two different splines through the same points do). A flat
  face bounded by two edges is valid when one of them is a spline (the flat end of a D).

Checked in OpenCASCADE on 44 parts in both modes (the `squircle` plate of 5,726 triangles is 4 faces, the `oval` plate 4 faces). The
volume of the walls is taken from a fine tessellation, because OpenCASCADE's own integral is off by up to `1e-2` for those faces.
**Limits:** the march starts from a flat face, so a wall that ends against none is not found; not opened in Fusion.

## Slivers, short corners and the order of the search

The curved surfaces are looked for in a fixed order, and what one step takes is out of the reach of the next (`shapes::search`):

1. the **free-form walls that start from the outline of a flat face** (the circles of an outline, and the runs made of arcs and flats,
   are left to the cylinders);
2. the **cylinders**, from the facets that are left;
3. a late pass of the **outline walls** over the runs that the cylinders did not take;
4. the **free-form walls that are chains of facets**;
5. the **cones, tori and spheres**, marching from circles that are already known;
6. the **wall of a hole drilled across a cylinder** (no ring to start from), looked for beyond the rim of the cylinder it cuts.

A candidate stays one until it is known what lies across its circles (a circle is the edge of exactly two faces): `resolve` keeps the
ones whose neighbours are flat or kept, and the rest go back to being flat regions. The walls come before the cylinders because an
ellipse has places, where its curvature is stationary, that a cylinder fits to the noise of the numbers once the mesh is fine: the
cylinders took them and the wall was left in pieces. Four more things make the search hold on meshes that a real exporter writes:

- **The slivers of a sphere.** A finely meshed sphere puts a row of nodes a few hundredths of a millimetre from the circle where it
  meets a fillet. A sliver between that row and the circle is flat to within the tolerance of the long facet beside it, so the flat
  region of that facet takes it in now and then; the facet is then no quad and the strip of the cylinder breaks there. Because a
  cylinder is kept only with the sphere that ends it, and the sphere only with the cylinders round it, one such facet used to cost the
  whole box of rounded edges (32,377 faces instead of 26). A group that is a cylinder but for such facets says which triangles to take
  out of which regions (`Trim`); the search is made again **once** with those triangles free, and its result is kept only if the
  surfaces then cover more triangles. A model with no such facet is not touched. Limit: a sliver is trimmed only when it is the
  occasional one (if every facet of a cylinder has one, as in a regular mesh, nothing is trimmed).
- **The limit for a small triangle follows the noise of the numbers, not the tolerance.** The region of a flat facet lets go, at the
  end of its growth, of the triangles that are smaller than 5% of its area and farther from its plane than a limit (they are the
  slivers of a neighbouring surface). The limit was half of the tolerance, which grows with the distance of the part from the origin,
  while a sliver is off the plane by the geometry of the mesh, the same wherever the part sits: the turned `domed` part lost all its
  cylinders and spheres at about half of the positions tried. It is now the smaller of half of the tolerance and twice the noise of
  the numbers (`Regions::noise`: half the length of the vector of the `f32` spacings at the largest coordinate of each axis, or 0.87
  of the step of a text file with few digits or of a binary file on a lattice when that is larger). The noise is that of the whole
  mesh and not of the triangle: a program that turns and moves a mesh in `f32` leaves every vertex off by the rounding at the size of
  its largest numbers, also those that end near the origin, and a limit from each triangle's own numbers rejected jittered flat faces
  and added 24 to 160 faces to model E, model F and model G. On the real models the faces went up by 0.4% at most (small
  triangles that were merged and are faces now). The constant 2 was chosen over 1 by the position battery ([tolerance](design/tolerance-design.md)).
- **A facet with a sliver stays in its strip.** A facet whose region took in a small triangle of another surface has corners off the
  cylinder. When they are off by more than the strict limit (1.5 tolerances) and less than the rough one (3, the limit while a group
  grows) the facet joins the group; the final fit keeps it when its core corners are on the cylinder and the rest is small and one
  piece, and asks for the sliver to be trimmed. (A dropped member used to break the strip: the cylinder and the sphere beside it were
  lost with every facet of it, for three facets in a hundred of a part 200 mm from the origin.)
- **Corners with six facets and walls cut in big triangles.** The cone of a chamfer or the torus of a rounded edge that runs round the
  corner of a plate is a band with as many facets as the corner has; a quick export gives six, and the march gave up below eight
  (`MIN_BAND_UNITS` = 6 for a march from a known circle; the search for the wall of a hole across a cylinder, with no circle to start
  from, still wants eight). The walls of an ellipse meshed at an angular deflection of 0.05 have triangles that lean by up to eleven
  degrees, so the limits of `extrusion.rs` were widened: `LEAN` 0.17 to 0.4 (23 degrees; a cap, a chamfer and a fillet are far above
  that), `WALL_CHORD_SAG` 6.5% and `LOOSE_CHORD_SAG` 15% of the chord, the curve made through corners no closer than a tenth of the
  spacing of the nodes of its edge (`gap`; without it the oval at 0.05 is 3,984 faces), `LONG_EDGE` six to four.

**Limits:** a file written with five significant digits and a mesh with noise still fail (48 to 6,980 faces on the test parts written
with five digits).

## How the curves where a cylinder is cut are found

A hole drilled across a shaft ends, where it meets the shaft, in a saddle-shaped curve; a pin cut at an angle ends in an ellipse. No
ring and no straight line describes such an end, so these holes used to stay flat triangles (the `shaft` test part: 749 faces). Now the
cylinder is a face and the curve is a B-spline edge, as for the miters of two chamfers.

- **Cuts.** While a cylinder grows from its facets, an edge that is neither a chord of a ring nor allowed by the kind of group is kept
  as a *cut* instead of refusing the group. The cuts are sorted into closed loops, each going once round the axis (an end of the
  cylinder) or not at all (a hole in it); lines that dangle off a loop are left out. Across a loop there is one flat face that is
  neither perpendicular nor parallel to the axis, or a surface that is found as well (the other cylinder). Only a closed ring takes
  cuts (scanning arcs cost a 200,000-triangle sphere 12%).
- **The wall of the hole** has no flat facets (a mesher writes it as a strip of triangles between its two rims) and no circle to start
  from. The triangles across the cuts are the wall: a cylinder is fitted to their corners (the axis from their normals, which are all at
  right angles to it, then Gauss-Newton over the axis, a point on it and the radius), grown over the triangles whose corners lie on
  it, and kept if it ends in two curves that go round it (or a ring and one) and has no wide facet (a hexagonal hole is no cylinder).
- **The curve** is one closed B-spline edge shared by the two faces. Every corner of the rim is moved onto both surfaces
  (Gauss-Newton), the curve starts at angle 0 about the axis of the surface it goes round, and only as many corners are kept as stay
  within a quarter of the tolerance of the surfaces halfway between them (the 172 corners of a rim become 45 to 60 control points).
  How far the curve is from the surfaces goes into the declared uncertainty. A closed B-spline is closed with the tangent of the
  parabola through the start and its two neighbours (the first-order one was off by up to `2e-4` mm where the steps round a rim are
  unequal).
- **The seam.** If the seam of a face that goes all round a cylinder would run through a hole, the start of the circles is turned about
  the axis to the middle of the widest stretch no hole touches; a hole that cannot be cleared demotes its face to flat triangles.
- **Limits.** Only a cylinder against another cylinder that is not parallel to it, and a cylinder against a plane that is neither
  perpendicular nor parallel to its axis, and only closed curves. A cone, a sphere or a torus across a cylinder, open curves and
  overlapping cuts stay flat. **Checked** in OpenCASCADE: `shaft` 749 faces to 10, `tee` 1,103 to 6, `blind` 600 to 5, `slanted` 422 to 4,
  `drilled` 1,311 to 5, the same faces from the STL, 3MF, OBJ and PLY; not opened in Fusion.

## Walls of real meshes: oblique ends, countersinks and the tips of ovals

Three classes of wall that the searches above left as facets on the maintainer's models ([walls-design.md](design/walls-design.md) has
the evidence and what is left):

- **An arc that ends against a plane that cuts it obliquely** (`cylinder::analyse_arc_cuts`). An arc of a cylinder (a fillet, a rounded
  corner) ends in two lines along its axis, against flat faces tangent to it, and in two ends between them: a ring of chords at one
  height or, where a plane that is neither perpendicular nor parallel to the axis cuts it, an arc of an ellipse. The chains of cut edges
  of an arc are read: each runs from the end of one line to the end of the other and has one flat face across it that cuts the axis
  obliquely, or triangles that are no flat face. An end whose neighbours are several flat regions is refused on purpose (a first version
  without that rule found 241 bogus arcs on a dome that supported each other). An open chain is written as a thinned B-spline through
  the corners projected onto both surfaces (`open_crossing_segment`).
- **A countersink that cuts into the wall of a counterbore** (the largest class of model E). The vertices on the curve where the cone meets
  the wall are 1.3e-4 to 6e-4 off both surfaces (the tolerance there is 8.4e-5): `bands::march_pass` judges a corner on an edge that
  the group shares with another unit against `Regions::boundary_tolerance` and keeps the strict limit for the corners inside. Tiny free
  triangles beside the group that lie on its surface within that limit and face the way it does are taken in (not for spheres); a cone
  takes cuts as a cylinder does; and `brep.rs` meets a cone and a cylinder whose axes are parallel but not one line along a B-spline,
  and lets a face that goes all round have a loop of several edges. With 2e-3 of noise, beyond the limit of the boundary, it is not
  recognised, and nothing is made up.
- **The tip of a small oval, and the test of curvature** (`extrusion::runs_of`). Three corners of an outline within two tolerances of a
  line make a straight wall that ends the run, and at the vertex where an exporter starts a closed curve it puts two short edges, so
  far from the origin the tip of a small ellipse was cut and its two facets stayed flat. A loop with no corner whose flat-looking
  stretches are short (no longer than four times the edges beside them) is read whole when every corner of a stretch turns at half the
  rate, at least, of the weaker of the two corners either side of it; a flat does not bend at all and fails the test. A first version
  used the length alone and took the straight sides of the letters on the base of model A for parts of their curves.

A test kept model E at 100 faces or less, with at least 12 cylinders and 4 cones; the repository does not hold that model any more, and `scripts/check_golden.py --compare` keeps the faces of every model of a database of yours from rising ([models](models.md)). Model E's largest
deviation is 5.0e-4 mm (a corner of an arc against its tangent flat is that far off, under the 1e-3 allowed for a corner on a boundary).

## Chords: where a curved face ends and no exact edge is known

An edge between two faces is written as the curve the two surfaces make when it is a circle, a straight line or a curve that `brep.rs`
can find (a saddle, a conic). A torus that runs into a flat face that cuts it, a cone or a cylinder that ends against loose triangles,
a surface about another axis: the curve is none of these. The mesh has it as a chain of straight edges between corners that lie on both
surfaces (as for the miters of two chamfers), and `chords.rs` does the same for these faces instead of giving them up to triangles:

- **The face is the exact surface and its edges are the chords.** After the corners are placed the middle of every chord is measured
  against the surfaces it bounds, and the face goes back to its triangles when it is farther than `chords::chord_limit`: **1.5 times the
  sag of the facets of the faces it bounds** (a chord is a mesh edge, as faithful as the mesh itself), **at most twice a share of the size of the
  part (3.3e-5)** and never below the boundary limit. So does a corner that cannot be put on its surface within `Regions::boundary_tolerance`.
- **The file says how far the chords are:** it goes into the declared uncertainty (model G 5.6e-3 mm, model D 8.6e-3, model A
  4.2e-3; the `Deviation:` line, which measures the vertices of the STL, says 2.0e-4, 2.3e-3 and 1.8e-4), and a file with chords keeps
  seven decimals in its positions: at six, three thin triangles of model G (3 to 14 mm long, 0.03 to 0.5 mm wide) are no valid faces
  for OpenCASCADE (only OpenCASCADE sees it; the reader of the tests judges by the declared uncertainty, which covers it).
- **What was freed in the search:** `shapes::resolve` no longer kills a band that is only a part of a ring for a neighbour that is no
  surface found; a torus that is part of a ring may end against a flat face along any straight edge; a profile circle whose centre is
  within twice the limit of the axis is a sphere and no torus (model G had a spindle with a major radius of 9e-5 and a minor of
  0.3 that gave two faces OpenCASCADE finds invalid).
- `Regions.chords` and `StepOptions.chords` are **on by default**; off, the code is exactly the old one.

Model D 8,716 to 5,390 faces, model G 76,694 to 75,456 and model A 192,669 to 192,646 (12 tori, 6 cones and 6 cylinders found
on model D); OpenCASCADE judged the three valid. Not opened in Fusion. A long arc that ends against loose triangles was tried and
reverted: it found the arch of model D but made model G invalid in OpenCASCADE.

## Design decisions worth remembering

What the stages M2 to M5 settled, and why. Every stage keeps the safety net of M2: what cannot be built goes back to its triangles and
the construction is repeated (up to six rounds), so the file is always a valid solid.

- **Planar regions** (`planar::grow`): grown over triangle adjacency from the largest triangle not yet taken (its normal is the most
  reliable); a neighbour joins when its three corners are within the tolerance of the plane fitted so far (the distance test alone
  proved more robust than also testing the angle between normals, because the distance of a corner does not depend on the shape of the
  triangle); the plane is the least-squares fit over the *area* of the triangles. **The tolerance** is four units in the last place of
  the largest coordinate: a vertex rounded to `f32` is off its plane by at most about `1e-7` of that coordinate, so four units leave a
  margin of two, and no more (at 16 it swallowed the first facet of a fillet). It is capped at a thousandth of the model's size.
- **Edges and exact geometry:** a mesh edge separates two faces when its triangles belong to different regions; vertices where three or
  more faces meet are nodes; chains between nodes are cut Douglas-Peucker style; every node goes onto the planes that meet there
  (least squares, damped, never more than eight tolerances). A vertex shared by four or more planes cannot lie on all of them better
  than the noise: the file declares that deviation as its uncertainty.
- **Cylinders** look in the planar regions, not the triangles (a facet of a tessellated cylinder is a long thin quad that M2 already made
  one region, so a *link* between two regions is cheap to test); seeds go **narrowest first** (a wall 72 mm wide next to two fillet
  facets of 0.3 mm fits a circle of radius 1,470 and ate the fillet), and the widths in a group must be within a factor of three of
  their median; a ring needs eight facets (fewer is as likely a prism), an arc three. A strip that was grown and rejected marks its
  links so no seed tries them again (a sphere is near-cylindrical everywhere within the tolerance of a fine mesh: 33 s against 3 s).
  An arc leaves its centre and radius correlated, so its round-number margin is half the tolerance (the fillets of the bracket came out
  3.99999 with the narrower one).
- **Cones, tori and spheres** work on *units* (regions and loose triangles alike) because a cone or a sphere is single triangles in no
  region; the march starts from a known circle (the closed circular boundaries of flat faces with at least 8 corners, the arcs, and the
  end rings of cylinders), which gives the axis, so the axis is not searched. A circle needs 5 distinct points, 3 to define it and 2 to
  prove it (any three points are on a circle, and a flat face was taken for a bend). A line slanted between half a degree and 85
  degrees from the axis is a cone; a circle centred on the axis is a sphere, one off it a torus. A cone is built from its two end rings,
  not from the fitted line (a few parts in 10^9 off, so the volume of a chamfer was not exact). Seeds go **biggest circle first**. The
  circle between two surfaces round one axis is a ring about the axis of the one that has a meaningful axis (a cylinder first, then a
  cone or torus, a sphere last); the arc of the seam of a torus or sphere is the one that contains the facet farthest from both circles
  (choosing it by one of the first facets gave faces of 270 degrees).
- **Alignment** changes a face only if every corner stays within the tolerance of its surface or 1.05 times what it was, and a
  direction turns by at most 5e-3 radians; directions are settled heaviest first and found through a hash of their cell (so the work does
  not grow with the number of directions); radii of one class get the mean weighted by area (the heaviest member's value was tried
  first: a fillet of 25.4/6 came out 1.3e-5 off). `FaceMode::Aligned` is the default, `Analytic` the same without alignment.
- **The deviation** (`max_deviation`, `mean_deviation`) measures every STL vertex to what the result has in its place (a vertex that
  became a corner to that corner, any other to the surfaces of its faces). **What it is not:** a corner may slide along the faces it lies
  in (up to eight tolerances), so on a part turned about a skew axis the number is 5 to 57 times the distance from the written shape in
  OpenCASCADE, and where saddle B-spline edges exist it is 0.3 to 0.5 times that distance (surfaces are measured as if unbounded). For an
  axis-aligned part the two agree. The line "distance from the vertices of the STL to the result" is only approximately what it says; the
  mean tells how the rest is.
- **B-splines** (`spline.rs`): clamped cubic through a chain by chord-length parameters, knots the averages of three parameters, end
  tangents from the parabola through the first and last three points (equal at both ends of a chain that closes, so the seam has no
  kink), a banded system solved without pivoting. A wall is `Curved::Extrusion` (`SURFACE_OF_LINEAR_EXTRUSION`, the profile in the plane
  of its lower end); the independent reader of the tests uses Cox and de Boor and integrates volumes with Green's theorem along the curve.
  Miters (`intersection_curve`): seven points between two corners, each moved the least that puts it on both surfaces (Gauss-Newton for
  two constraints); if the gradients are nearly parallel, it has not converged or a point moved by more than a quarter of the chord, the
  edge stays a line. `BSpline::interpolate` once normalised each cumulative length while checking the gaps and refused a good curve
  shorter than one unit (the miter of a 0.2 mm chamfer).
- **Free-form walls from outlines** go before the cylinders and the strips of facets (a cylinder fits an ellipse where its curvature is
  stationary and cuts the wall in pieces); `Extrusion::material_outside` judges whether a wall is a hole from the wall itself, summed
  along it, so it does not depend on the middle chosen.
- **A seam** that would run through a hole is moved (`Attempt::Turn`, `free_azimuth`); a face on a curved surface may have more than two
  loops (the two that go round it joined by the seam, and one per hole).

## What is left on the real models

The searches find the surfaces of a part that is meshed regularly and sits near the origin. The gaps found by the review of 2026-11-13
(the mitre of two equal fillets, the distance from the origin, no check of the finished solid, spindle tori, overlapping holes) are in
[Not recognised yet, and what can go wrong](roadmap.md#not-recognised-yet-and-what-can-go-wrong). Organic surfaces that are no
extrusion stay single triangles (99% of the faces of model A, model G and model C, about 800 bytes each) unless `--nurbs`
fits them (model D 2,055 faces to 1,726, model G 74,508 to 43,050, model A 192,646 to 141,096). On the seven models
(evidence in [walls-design.md](design/walls-design.md)): the networks of rolling-ball
fillets of model G (30,776 triangles) and the fillets at the ends of the arch of model D are canal surfaces (tori of equal
minor radius whose axes wander by up to 90 degrees), which no analytic surface is: they need B-spline patches; the C-shaped rings round
the bores of model G, the flanks of the arch and the blobs of model F, where bores, fillet tori and corner walls join by
tangent junctions, need the finder of surfaces from loose triangles (`fit.rs`: [rounds-design.md](design/rounds-design.md)); the three
arcs of the stepped bore of model D are refused for their ends; the right fillet of the notch of model E (12 zigzag triangles beside
four pairs) is a case of the same finder. Model A hull is organic and its numbers are rounded to a micrometre, and model C is
sculpted.

**Out of scope:** reconstructing the original feature tree. STEP carries geometry, not history, even when it comes from the original CAD.
