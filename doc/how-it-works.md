# How it works

Part of the [openSTL documentation](../README.md#documentation).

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
  free-form surfaces and surfaces that meet along a curve that is no circle or line;
  the cylinders, cones, tori and spheres below are found.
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
  cylinder that meets another cylinder or a tilted plane (a hole drilled across a
  shaft), and a cylinder that ends against facets that are no cone, torus or
  sphere either (below).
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
- **Not found:** a wall that the exporter meshed with staggered nodes (OpenCASCADE does
  it for a wall that is a B-spline surface): its facets lean by up to a degree and are not
  a chain, so it stays flat. The curves that surfaces make where they meet (a hole drilled
  across a shaft) and free-form surfaces that are no extrusion are not done.
