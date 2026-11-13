# How it works

Part of the [openSTL documentation](../README.md#documentation).

## How a mesh is repaired

Most STL files found on the internet are not closed solids: a face is missing, two
neighbours do not quite meet, some triangles face the wrong way, a triangle appears
twice. After reading (an STL, a 3MF, an OBJ or a PLY alike) openSTL checks what stops the model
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
4. **Repeated triangles.** A triangle that appears several times is kept once; two copies
   that face opposite ways (a wall of no thickness inside the model) cancel, and both go.
5. **Orientation.** Neighbouring triangles are made to agree on which side is outside,
   piece by piece, turning the smaller half of each piece.
6. **Holes.** Every hole is closed with triangles between its own corners, by ear clipping
   in the plane that fits the loop. No vertex is added or moved, no existing edge is used
   again and no triangle without area is made, so no dimension changes. A hole of more
   than 256 corners is left alone, and so is one that cannot be closed this way.
7. **Pieces that face inwards.** A closed piece that faces inwards and is not inside another
   piece is turned around. A cavity (an inward piece inside an outward one) is left as it
   is: it needs another kind of solid.

The **tolerance** is relative to the model: the larger of `1e-5` of the diagonal of its
bounding box and `1e-6` of its largest coordinate (the `f32` coordinates of a model far
from the origin are coarser). The repair is deterministic: the same model gives the same
mesh in every run (a test repairs a damaged sphere 31 times and requires it).

**What it does not repair**, and the model is then refused with the reasons as before:
edges shared by more than two triangles, thin triangles with a long side, holes of more
than 256 corners, cavities, and shells that enclose no volume.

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
  being off by up to 0.87 of it, and never more than a thousandth of the size of the model). The second is
  kept when it comes to at most **80%** of the faces of the first; a mesh whose numbers are only round (a
  design on a grid) comes to the same faces at both, and keeps the finer tolerance. What is shown in the
  window and written in the report is the same function, so it is what is written.
- **Binary files, and text files with seven digits or more, are not touched.**

**Limits.** A file rounded so coarsely that twice its step passes the cap of a thousandth of the size of the
model stays made of flat triangles; the deviation reported for a file with few digits is the rounding of its
numbers (7.7e-4 mm against 2.4e-5 mm for the same part as a binary file); and a mesh with noise, such as a
scan, has no exact surface to recover and is out of scope. **Checked** (OpenCASCADE and tests) only with
files made by the project's scripts: `%g` and `%.4f` text files of the bracket, the combo and the shaft (17,
29 and 10 faces, the same as their binary twins), of the squircle and the tab, and seven parts damaged in
every way; a tilted cube with five digits in a test. No file from a real program was tried.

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
  differs from the STL by more than the noise of its numbers.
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
of long thin flat facets. Among the flat faces just made, openSTL looks for facets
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
domes are rings of facets between two circles. openSTL **marches** over them from a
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
openSTL gives the design back:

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
`--shapes` (**Settings > Surfaces > Recognise shapes**) recognises the shapes and leaves
them as they were fitted.

## How free-form walls are found

A plate cut to an oval, a slot, the flank of a clip: a part that is an outline extruded has
walls of long thin facets like those of a cylinder, but the outline is any smooth curve.
Among the flat faces the cylinders left, openSTL looks for chains of facets that share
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
- **An ellipse is partly cylinders.** Where the curvature is nearly constant over three
  facets or more the cylinder search takes them first, so an oval is a chain of arcs and
  free-form pieces that meet along lines. They are all within the tolerance of the mesh.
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
- **The march.** From a run it goes over the facets and flat regions whose corners, seen along the axis
  of the face, are on the curve through the run's corners; it leaves out those that lean too much or whose
  chord leaves the curve (the straight side of a D), and makes a wall of every connected piece: a
  spline through all its corners (not bulging between them, thinned within a quarter of the tolerance),
  every corner within 1.5 tolerances of it or left out and the rest looked at again, two heights, and
  the side of the material taken from the facets. The walls of a part with flat sides are several pieces
  of one curve, and each is a face. These walls are looked for before the strips of facets.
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
`oval` plate with an oval hole (1,324 triangles) is 14 faces, 2 planar, 6 cylindrical and 6 free-form.
**Checked** (OpenCASCADE): 44 parts in both modes, the volume of the walls taken from a fine tessellation
(OpenCASCADE's own integral is off by up to `1e-2` for those faces). **Limits:** the march starts from a flat
face, so a wall that ends against none is not found; **not opened in Fusion**, and none of the maintainer's own
files tried.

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
