# Changelog

Entries are grouped by milestone, newest first. See the
[roadmap](../README.md#roadmap) for what is planned.

## M3.4, second round - bores meshed in strips of different kinds

From a second part of the same series as the clip, a taller one (16 mm): its bore of 2 mm
radius came out as 408 loose triangles, 525 faces in all, while the bore of the clip was found.
The wall of this bore has rows of nodes between its ends: a strip of zigzag triangles at each
end, a strip of flat facets between them, and 0.2 mm chamfers that zigzag too. The checks of
the clip had counted planar faces, and a triangle is a planar face: the clip itself was right,
but nothing in them could have told a loose triangle from a face.

**Added**

- **A second march with straight profiles** (`bands.rs`). The march from the arc of a chamfer
  took the chamfer and the first strip of the wall as the three points of a "circle" (any three
  points that are not on a line make one) and ended with too few points to be a torus or a
  sphere: the cone was lost, and the bore with it. A march that ends that way is made again with
  straight profiles only, which takes the chamfer alone (the cone); the units of the first pass
  are free again for the march from the far ring of the cone, which takes the wall.
- **`Edges::Strip`** (`cylinder.rs`, `bands.rs`): a cylinder found by the march may end against a
  flat face parallel to its axis along any edge, not only one along the profile. The slot that
  opens a bore meets a wall of zigzag triangles along an edge that runs a little slantwise (the
  rows of nodes are not at the same angles on its two sides).
- **A chain on a circle is no free-form wall** (`extrusion.rs`, `on_a_circle`). The strip of flat
  facets in the middle of the wall had been taken for a free-form wall, a B-spline: it was taken
  away from the march and the bore became three faces of two kinds.
- **Cylinders on one surface that meet along a ring are one face** (`shapes.rs`,
  `merge_cylinders`): same axis, radius and side, and one has the other across a ring. A strip of
  facets found by the cylinder search and the strips of zigzag triangles found by the march are
  one bore. Two bores on one axis that a groove separates stay two.
- `testutil::chamfered_zigzag_holed_prism` (a plate with a chamfered round hole whose wall is 1
  to 4 strips) and tests in `bands.rs`, `brep.rs` and `extrusion.rs`.

**Checked** (OpenCASCADE): the part goes from 525 faces to 68 (47 planar, 7 cylindrical, 14
conical), no triangle left, a valid solid whose volume is 3.4e-4 from the mesh's and whose area
is 2.1e-4; the clip (60 faces), the other part of the series (76 faces) and the 14 parts, plain
and turned, and the oval (60 conversions, all valid) are as they were. 309 tests. The sphere
of 1.96 million triangles takes 38 s: about 10 s more than at M4, and so does the conversion
without shapes (`--planar`, 14 s then, 22 s now), so it is the reading, checking and writing
of a 1 GB file on this PC and not the search.

**Not yet**

- `Edges::Strip` is exercised only by the real part (a test part would need a slot with
  slantwise edges).
- Not opened in Autodesk Fusion.

## M5.2 - miters as intersection curves

**Added**

- **The curve where a plane cuts a cone.** Where a cone ends against a flat face along a straight
  edge of the mesh (M3.4), the true edge is a conic and the mesh has a chord of it. `brep.rs`
  (`intersection_curve`) finds seven points of that conic between the two corners of the edge:
  each starts on the chord and is moved the least that puts it on both surfaces (Gauss-Newton on
  the two distances). A cubic B-spline passes through the corners and those points and is the edge
  (`B_SPLINE_CURVE_WITH_KNOTS`). It is done only where the middle of the chord is farther from
  the surfaces than the tolerance; where the two surfaces are tangent, or the points do not
  converge, or one moves by more than a quarter of the chord, the edge stays a line and counts in
  the deviation as before.
- `step/testkit.rs` accepts a B-spline edge that lies on a surface of revolution (each of its
  points is checked against the surface).

**Fixed**

- `BSpline::interpolate` refused every curve whose whole length is under one unit (it compared a
  raw chord length with a normalised one): found with the miters of a 0.2 mm chamfer. A test builds
  curves of 4 to 12 points a tenth of a unit long.

**Checked** (OpenCASCADE): the clip has 28 B-spline edges and declares an uncertainty of 6.8e-5 mm
instead of 4.3e-3 mm (the largest distance from a vertex of the STL to the result is 2.7e-5 mm); it
is still a valid solid, 60 faces, volume 1.2e-4 and area 1.3e-4 from the mesh's. The 14 parts,
plain and turned, and the oval, aligned or not (60 conversions) are valid solids with the faces
they had. 306 tests.

**Not yet**

- The file with B-spline miters has not been opened in Autodesk Fusion.
- Only the edges of a cone and a plane. The curve of two cylinders that cross (a hole across a
  shaft) is still flat: it needs the search to accept irregular ends and the faces to carry the
  loops it makes.

## M3.4 - chamfers that meet at a miter and bores of zigzag triangles

From the study of a real part, a clip of 2,092 triangles (a body with 0.2 mm chamfers all round
and two C-shaped bores) that came out as 1,130 faces with 46% of its triangles loose.

**Added**

- **A cone may end against a flat face along any straight edge** (`Edges::Cone` in `cylinder.rs`,
  used by `bands.rs`). A chamfer along an arc meets the chamfer of the straight wall that turns
  away from it along a *miter*: the line where a plane cuts a cone, which is not along the profile
  of the cone. The search refused such an edge, so every cone of that kind was dropped, and with
  it the cylinder whose ring it was the neighbour of. `brep.rs` (`classify`) writes a cone against
  a plane that is not perpendicular to its axis as a chain of straight edges, the chords the mesh
  has for the conic (`cone_lines`), measured and counted in the deviation.
- **The arcs of flat faces are seeds** (`bands.rs::circular_runs`): at least 8 consecutive corners
  of the closed outline of a flat face within 3 tolerances of one circle, turning the same way by
  at most 30 degrees each and 15 in all, found greedily from the corner where the outline turns
  most, so the work is linear. A C-shaped bore or a rounded corner is no closed circle, but it
  starts the march.
- **Cylinders of zigzag triangles** (`bands.rs`, `small_facets`). Some exporters write a cylinder as
  a strip of triangles that zigzag between rings of points at different angles: no two are
  coplanar, so there is no flat region for `cylinder.rs` to link and the bore stayed loose. The
  march finds it: a profile that is a line parallel to the axis (under half a degree) is a
  cylinder when every unit takes at most 30 degrees about the axis (eight corners on a circle are
  the walls of an octagonal prism, not a cylinder), ends at exactly two rings and against flat
  faces parallel to its axis.
- `testutil::sector` (a sector prism with a chamfered top edge, optionally with a zigzag wall) and
  `zigzag_holed_prism`; tests of the arcs, the polygons that must stay prisms, and of every rule
  (each fails a test when it is taken out).

**Checked** (OpenCASCADE): the clip goes from 1,130 faces to 60 (39 planar, 7 cylindrical, 14
conical), no triangle left, and is a valid solid whose volume is 1.2e-4 from the mesh's and whose
area is 1.3e-4. The 14 parts, plain and turned, and the oval give what they gave before.

**Limits**

- The miters are straight chords of the conic until M5.2 (see above), and the file declares an
  uncertainty that covers them (4.3e-3 mm on the clip).
- A cone that meets a flat face only along such an edge is found only if the flat face is there:
  without it the cone is not recognised.

## M5.1 - free-form walls and B-spline edges

**Added**

- **Free-form walls** (`extrusion.rs`): the walls of an outline that is a smooth curve but no circle
  (an oval, a spline). Chains of facets that share edges parallel to one axis, turn by at most 20
  degrees and make one chain of chords seen along the axis (a path or a ring), end at exactly two
  heights and are smooth, become one face on a `SURFACE_OF_LINEAR_EXTRUSION` whose curve is a cubic
  B-spline through the corners, bounded by `B_SPLINE_CURVE_WITH_KNOTS` edges in the planes they
  end against. The cheap tests come first, so a fine sphere (columns of facets with parallel edges)
  costs one look at each; the curve is fitted only to what passes.
- **B-spline curves** (`spline.rs`): `BSpline::interpolate` (banded system, chord-length parameters,
  end tangents from the parabola through three points, equal where a chain closes), evaluation,
  derivative, nearest point, translation and the knots as STEP lists them.
- `Curved::Extrusion` (distance and gradient from the nearest point of the curve; `Curved` is no
  longer `Copy`), `Curve::Spline`, `Boundary::Profile`, `Edges::Wall` (the rings of a group need not
  be circles), `ExportReport::extruded_faces` (the command line says *free-form*, the window counts
  them as curved faces).
- `step/testkit.rs` reads B-splines and extrusion walls independently and integrates their volume
  along the curve (Green's theorem); `testutil::ellipse`; `scripts/make_parts.py` has `oval`;
  `scripts/verify_step.py --extrusions`.

**Checked** (OpenCASCADE): an oval plate with an oval hole is a valid solid whose volume is that of the
ellipses to 2e-6 (the mesh's is 2e-4 low); all 14 parts, plain and turned, aligned or not, unchanged.
295 tests.

**Not yet**

- A wall meshed with staggered nodes (OpenCASCADE does it for a B-spline wall) stays flat.
- The curves where two surfaces meet (a hole drilled across a shaft) and organic surfaces.
- The files with free-form walls have not been opened in Autodesk Fusion.

## M4 - the deviation and the alignment of faces

**Added**

- **The deviation.** For every vertex of the STL, the distance to the corner it became or
  to the faces it is a corner of: the largest and the mean go into `ExportReport`
  (`max_deviation`, `mean_deviation`), the command line (a `Deviation:` line after
  *Wrote*, in the unit of `--unit`) and the result card of the window (*Deviation: up to
  X, mean Y*). Only vertices are measured, not the sagitta of a tessellated curve.
  `format_distance` gives the numbers three significant digits.
- **Alignment** (`regular.rs`, `FaceMode::Aligned`, the new default). Planes that are
  parallel get one normal; the axis of a cylinder, cone or torus parallel to a normal or to
  another axis takes it; what is perpendicular to the heaviest faces is made exactly so;
  axes on one line become one line (its point at the round decimal of the design along a
  coordinate axis); cylinders, fillets and spheres with the same radius get the mean of
  the class. Nothing moves further than the tolerance of the mesh from its surface (the
  corners of the face are checked after every change), so a real slope stays. Directions
  are settled heaviest first by area, against the axes of the coordinate system and then
  against the heavier faces, found through hashes so that the work does not grow with
  their number (a sphere of 910 thousand unrelated planes: 2 s more).
- The command line has `--shapes` (recognise, do not align); the window has the choice
  *Recognise and align shapes* (the default) in Settings > Surfaces, and *Recognise
  shapes* keeps the previous behaviour as `surfaces = shapes-only`. `shapes`, which the
  previous version saved as its default, reads as `aligned`.
- `Curved::with_axis` and `placed`; `testutil::turned` (parts in a generic position with
  the noise of `f32`); `scripts/make_parts.py` builds `part+turned`;
  `scripts/verify_step.py` prints how exactly the faces agree and `--aligned` requires it.
- Two texts in 17 languages (machine-made, not reviewed by native speakers); the Chinese
  and Japanese subsets were rebuilt for the new characters.

**Changed**

- `planar::grow`: a triangle of less than 5% of its region's area stays only if its corners
  are within half the tolerance of the plane. Found by turning the parts: the tolerance
  grows with the distance from the origin, and a sliver of a fillet running off a face
  tangentially (4.3e-5 from the plane) came inside it (4.66e-5), joined the facet, and the
  strip of the cylinder broke in two: the turned `domed` part was 8,964 faces instead of 29.
  The shaft part has two more triangle faces.
- A sphere of 1.96 million triangles takes 26 s with `--shapes`, 28 s aligned (14 s with
  `--planar`); the slab 3 s in every mode.
- The files with cylinders, cones, tori and spheres were opened in Autodesk Fusion by the
  maintainer with the sample parts: imported correctly.

**Checked** (OpenCASCADE, 56 conversions: 14 parts, plain and turned, aligned or not): valid
solids with the same faces, kinds of surface, volume and area; the worst departure from
parallel or perpendicular on the turned parts from 1e-7 (8e-6 far from the origin) to 1e-12.
Unit tests turn a plate with a hole, a stepped pin and a box with rounded edges; a turned
plate written as STEP is accepted by the strict reader only once it is aligned. 281 tests.

**Not yet**

- The aligned files have not been opened in Autodesk Fusion.
- Angles other than a right angle and a straight one (a 45 degree chamfer plane), equal
  distances between parallel faces and other relations between heights are not snapped.

## M3.3 - parts of rings (M3 is closed)

**Added**

- **Rounded corners and boxes with rounded edges.** The corner of a plate whose top edge is
  rounded or chamfered is a quarter of a torus or of a cone, every corner of a box with all
  its edges rounded a patch of a sphere. A plate with a chamfered top edge is 18 faces
  (10 planes, 4 cylinders, 4 cones), one with a rounded top edge 18 (6, 8, 4 tori), a box
  with every edge rounded 26 (6, 12 cylinders, 8 spheres) instead of 9,062, and the dome
  part 29 instead of 9,049. A plate with a chamfered top edge, a boss with a rounded foot
  and four countersunk holes is 29 (11, 9, 8 cones and a torus).
- `cylinder::boundary` takes what a group may have besides circles about its axis
  (`Edges`): tangent lines (a cylinder), chords in a plane through the axis (a part of a
  ring), anything (a patch of a sphere). The triangles across those edges are the *sides*
  of the candidate, and `shapes::resolve` looks at them as at the rings. A flat face
  tangent to a cone along a line of it (the chamfer along an edge) does not stop it.
- `brep.rs`: the circle between two surfaces is a ring about the axis of the one that has
  a meaningful axis (a cylinder first, a sphere last); a plane tangent to a cone is a line;
  a chain that is not one circle gives both surfaces up.
- `step/testkit.rs` finds the volume of a patch of a sphere from its loop;
  `testutil::slab_with_top_edge` and `rounded_box` build the parts; new tests for the
  surfaces, the topology (26 faces, 48 edges, 24 corners, genus 0) and the volumes against
  their closed forms.
- `scripts/make_parts.py`: `rounded_plate`, `chamfered_plate`, `rounded_box` and `combo`.

**Changed**

- The march is linear: the points of a profile are found in a grid of cells, and a profile
  with many points is only checked against its curve and fitted again when the points have
  doubled. A march that failed marks what it has been over. The seeds go biggest circle
  first (a band marched from a small circle beside the true one took a column of facets
  and left the rest short), a band needs corners at three angles about its axis, and the
  radii of a patch are rounded with the wider margin of an arc.
- A sphere of 1.96 million triangles takes 27 s by default (12 s with `--planar`).

**Checked** (OpenCASCADE, valid, volume within 8e-5): the four new parts, the dome part and every earlier
one, unchanged.

**Not yet**

- The files with curved surfaces have not been opened in Autodesk Fusion.
- Two curved surfaces that meet along a curve that is no circle or line (a hole drilled
  across a shaft), free-form surfaces and bands next to nothing recognised stay flat
  faces: the first needs B-spline edges, with the other two they are for M5.

## M3.2 - cones, tori and spheres

**Added**

- **Cones, tori and spheres.** Chamfers, countersinks, the rounded rim of a boss, the
  fillet at its foot and domes are written as `CONICAL_SURFACE`, `TOROIDAL_SURFACE` and
  `SPHERICAL_SURFACE` faces bounded by circles, with round radii and angles. A plate
  with a countersunk bore and a boss with a chamfered rim is 12 faces instead of 1,535;
  a boss with a rounded base and rim 12 instead of 12,355. The command line and the
  window do it by default, `--planar` and *Merge flat faces* do not.
- `bands.rs`: the bands are found by **marching** from a circle that is already known,
  the closed circular edge of a flat face or the end ring of a cylinder. The circle gives
  the axis; every corner becomes (distance from the axis, height), and the units are added
  while those points stay on one curve: a line is a cone, a circle off the axis a torus,
  a circle centred on it a sphere. It works on regions and loose triangles alike (the
  facets of a cone or a sphere are in no region). A cone is built from its two end
  rings, rounded to the design.
- `shapes.rs`: the cylinders and the bands are candidates, kept when what lies across each
  of their circles is a flat face perpendicular to the axis or a candidate that is kept.
  A cylinder can now end against a chamfer or a fillet, which used to make it a
  rejected candidate.
- `curved.rs`: the four surfaces as one type (signed distance, gradient, angle about the
  axis). `brep.rs` measures the circle between two surfaces round one axis, makes it
  exact where a neighbour says so, builds the seam (a line on a cone, an arc of the
  profile on a torus or a sphere), a face with a single circle (a dome) and counts
  the faces by kind; every circle starts at the same direction whichever surface made it.
- The CLI result line names every kind: `12 faces (7 planar, 2 cylindrical, 3 conical)`.
  The window's card says *Curved faces: N* (all kinds), in the 17 languages (machine-made,
  not reviewed by native speakers; the Chinese and Japanese subsets were rebuilt for the
  character of "curved surface").
- Tests: the independent STEP reader reads the four surfaces, checks that corners,
  circles, seams and straight edges lie on them, and integrates the volume of any
  surface of revolution along its profile; `testutil::revolution` builds solids of
  revolution; new tests for a chamfer, a countersink, a rounded rim, a rounded base,
  a dome, a ring that is no surface, a fine sphere, the files, and the command line. A
  seam that takes the wrong arc fails two of them.
- `scripts/verify_step.py` accepts the four curved kinds and takes `--cones`, `--tori`
  and `--spheres`; `scripts/make_parts.py` has three more parts, `chamfered`, `filleted`
  and `domed`.

**Checked** (OpenCASCADE): `chamfered` (7 planes, 2 cylinders, 3 cones; volume 1.2e-5,
area 1.4e-6 from the STL), `filleted` (7, 2 cylinders, 3 tori; volume 2.9e-5), `domed` (a
sphere of radius 6 and a cylinder) and every earlier part, unchanged.

**Changed**

- A sphere of 1.96 million triangles takes 21 s by default (13 s with `--planar`). A
  cylinder whose neighbour across a ring is almost parallel to its axis is refused:
  those are the strips beside the poles of a fine sphere, which are cylinders to within
  the tolerance and would each start a march over the whole sphere (it took more than six
  minutes).

**Not yet**

- The files with curved surfaces have not been opened in Autodesk Fusion.
- Parts of rings stay flat faces: a rounded corner of a plate, a chamfer on part of a
  circle, a box with all its edges rounded; so do cones and tori that are not next to a
  circular edge or a cylinder that is recognised (M3.3).

## M3.1 - cylinders

**Added**

- **In the window**, cylinders are recognised by default. *Settings > Surfaces* has
  three choices: *Recognise shapes* (the default, `FaceMode::Analytic`), *Merge flat
  faces* (`FaceMode::Planar`) and *One face per triangle*; the result card says
  *Cylindrical faces: N* next to *Flat faces: N*. The settings file keeps
  `surfaces = shapes | flat | triangles`, and the old `merge` reads as `shapes`.
  Two new messages in the 17 languages (machine-made, not reviewed by native
  speakers), the Chinese and Japanese font subsets rebuilt (258 and 246
  characters), the reset question shortened (it no longer lists the surfaces).
- **Cylinders.** Holes, bores, bosses and the rounded edges and corners of a CAD
  part, which an exporter writes as rings and strips of long thin flat facets, are
  found among the planar regions and written as one **cylindrical face** each:
  `CYLINDRICAL_SURFACE` bounded by `CIRCLE` arcs and whole circles and by straight
  lines where the cylinder is tangent to a wall. The radius, the centre and the axis
  are the vertices' own, written as round numbers when the digits allow it (a hole
  of 3.2 is written 3.2). A cylinder that goes all round is one loop with its seam
  used twice; the wall of a hole has `same_sense` false. The unit of the model is
  respected as before.
- `cylinder.rs`: facets that share straight, parallel edges and turn by a small
  angle are grown into a group, narrowest facets first, and a circle is fitted
  through the corners; the group is a cylinder only if its corners lie on the
  circle, its turns are those of a circle, its widths are alike, its normals all
  point out or all in, it has eight facets as a ring or three as an arc, and it
  ends against planes perpendicular or parallel to its axis at exactly two heights.
  A strip that was grown and rejected is not grown again from each of its facets.
- `brep.rs` has surfaces (`Plane`, `Cylinder`) and curves (`Line`, `Circle`);
  corners are placed on the cylinders as well as the planes; a cylinder that cannot
  be built is given back to its flat facets and the construction repeated, so the
  file is still a valid solid.
- `step/writer.rs` writes `CYLINDRICAL_SURFACE` and `CIRCLE`; `FaceMode::Analytic`
  (the default of `export`) recognises cylinders, `Planar` keeps them as rings of
  flat faces (the output of M2), `Triangles` is unchanged; the report counts the
  cylindrical faces.
- **Command line:** cylinders by default, `--planar` to keep them as flat faces; the
  result line says `17 faces (7 planar, 10 cylindrical)`.
- Tests: the independent STEP reader (`step/testkit.rs`) reads circles and
  cylinders back (exact area vectors of arcs, the volume of a cylindrical wall by
  integrating over angle and height, the sense of a face against its loops); new
  tests for a pin, a hole, a rounded corner, a pin far from the origin, a lifted rim
  corner (not a cylinder), the face modes and the command line. A deliberately wrong
  `same_sense` makes two of them fail.
- `scripts/verify_step.py` accepts cylinders, checks `--cylinders N` and lists each
  cylinder; `scripts/make_parts.py` has two more parts, `tilted` and `shaft`.

**Checked** (OpenCASCADE): the bracket (7 planes and 10 cylinders, radii 4, 3.2, 5
and 9 exact, volume 46755.99 against 46756.19, area 12641.49 against 12641.38), the
plate with 64 holes (6 + 64), the gear (50 + 1), the offset block (6 + 4), the
bracket turned about a skew axis (17 faces, the same radii), and a shaft where one
cylinder meets another (valid, that one stays flat).

**Changed**

- Fine meshes: a first version of the search took 33 s on a sphere of 160,000
  triangles; a strip that is rejected is marked and the same sphere takes 3 s. A
  sphere of 1.96 million triangles takes 49 s by default and 24 s with `--planar`.
- The documentation says that the maintainer opened the output of M1 and M2 in
  Autodesk Fusion with models of their own: it imports correctly.

**Not yet**

- The files with cylinders have not been opened in Autodesk Fusion.
- Cylinders that meet another cylinder, a cone or a tilted plane, cones, spheres and
  tori stay as flat faces (M3.2).

## Window: Settings and File menus, recent models and surfaces

**Added**

- **Settings** (formerly Preferences) has **Theme**, **Language**, **Surfaces** and
  **Reset settings...**. The language selector left the top bar and is now
  *Settings > Language* (17 names in their own language, a check on the current
  one); the tagline stays at the right of the bar.
- **Settings > Surfaces**: *Merge flat faces* (the default) or *One face per
  triangle*, which Convert passes to the library as `FaceMode::Planar` or
  `FaceMode::Triangles` (`export_with`), the window's equivalent of `--triangles`.
  When faces were merged the result card says *Flat faces: N*.
- **Settings > Reset settings...** asks with a native dialog; on yes the settings
  file is deleted and the defaults apply at once (dark, English, flat faces merged,
  no recent models).
- **File > Open Recent**: the last 8 models, newest first, with the whole path as a
  tooltip and **Clear menu**; a model whose file is gone stays in the list, greyed.
  **Export as STEP...** (as Convert, greyed when it is), **Show in folder** (the
  saved STEP file, else the model: Explorer, Finder or `xdg-open`, `reveal.rs`),
  **Close model** (back to the drop card, also cancels a read) and **Exit**.
  *Export*, *Close model* and *Exit* are greyed while a file is being written.
- The settings file keeps two more things: `surfaces = merge|triangles` and up to
  eight `recent = <full path>` lines. The README says that the file holds paths.
- `menu.rs`: disabled entries (greyed, not clickable) and tooltips.
- 14 new messages, 100 in all, in the 17 languages; Open Sans and the CJK subsets
  were rebuilt for the new characters (Chinese 253, Japanese 242).
- Tests: which entries are enabled in each state, the recent list (names, tooltips,
  missing files, opening one from the menu, clearing), the Surfaces choice against
  the real export of a cube (6 faces merged, 12 not), the reset, what Show in folder
  targets, Close model, and the fit of every menu and submenu in 17 languages.

**Changed**

- The third level of a menu is set in 10.5 points (it was 11.5); the titles (13.5)
  and the drop-down entries (12.5) are unchanged.
- The drop label and the title of the drop card keep the text colour while a model
  is dragged over the window; the accent stays in the wash and the outline (the
  accent text was about 3 : 1 against the wash).
- `scripts/check_fonts.py` no longer looks for the icon of the old selector.
- Merged from `logo-dev`: the Charcoal blue logo and palette (`BRAND_BLUE`
  `#3D6CF0`), and from `sw-dev`: M2 (planar faces).

**Not yet**

- Nothing of this has run in a real window: the menus, the reset question, the
  recent list on a real disk and *Show in folder* were tested and drawn without a
  display, and the three file-manager commands have never been run.
- The translations of the new texts have not been reviewed by native speakers.
- The Help menu is empty.

## M2 - planar faces

**Added**

- Coplanar triangles become **one face**, with a loop for the outline and one for
  each hole (`FACE_OUTER_BOUND` and `FACE_BOUND`). Edges are straight lines shared
  by two faces, vertices in the middle of a straight run disappear, and every
  corner is the exact intersection of the planes that meet there. A plate with 64
  holes is one face with 64 holes; a part made of 2 million flat triangles is a
  handful of faces.
- Triangles that are not part of a flat region stay faces of their own in the same
  solid (hybrid output), and a region whose outline is not a clean outer loop with
  holes goes back to triangles, so the result is always a valid solid.
- `openstl convert --triangles` writes one face per triangle, as before; the
  conversion message says how many faces are planar. In the library, `FaceMode` and
  `export_with` expose the choice, and `ExportReport` has a new field
  `planar_faces` (`ExportOptions` is unchanged).
- `planar.rs` (regions) and `brep.rs` (faces); `topology.rs` also keeps the two
  triangles of every edge.
- `scripts/make_parts.py` builds CAD-like parts with OpenCASCADE; `verify_step.py`
  takes `--faces` and reports the faces with holes.

**Changed**

- The STEP writer writes any solid of faces with several loops. The uncertainty it
  declares is `1.E-07` or four times the measured deviation of a vertex from the
  planes of its faces, whichever is larger (a vertex shared by four or more faces
  cannot lie exactly on all of them when the coordinates carry `f32` noise).
- A cube is 6 faces, 12 edges and 8 vertices instead of 12, 18 and 8; the
  20-triangle L-bracket is 8 faces and 7.6 KB instead of 20 faces and 12.3 KB.

**Verified**

- By an independent reader in the tests (loops, holes, uncertainty, volume) and by
  OpenCASCADE on CAD-like parts: valid solids, volume and area equal to the STL to
  between `1e-16` and `3e-9`, and the flat faces of the original found again (a
  bracket's 7, the 50 of a gear, the two faces with 64 holes of a plate). Also on a
  noisy sphere, a rotated slab and a part with coordinates up to 4331.
- Speed on a Windows 11 PC: 2 million flat triangles in 2.3 s and 275 MB (6 faces,
  5.7 KB); 2 million triangles that cannot be merged in 11.8 s and 534 MB.
- By the maintainer on Windows 11 with the MSVC release build: the window, the
  Convert button with its save dialog, the unit and language selectors.

**Not done yet**

- Opening the files in Autodesk Fusion.
- Curved surfaces: a cylinder is still a ring of small planar faces (M3).
- Repairs of models that are not closed (holes, flipped triangles, cavities).

## Window: remembered settings, PC mode and macOS-style menus

**Added**

- The window starts **dark**. A third look, **PC mode**, follows the computer's
  light or dark setting, also while the program runs; the native title bar follows
  the choice too.
- **Settings remembered between runs**: the look and the language, in a small
  plain-text file in the per-user configuration folder (`%APPDATA%\openSTL\settings.txt`
  on Windows, `~/Library/Application Support/openSTL/settings.txt` on macOS,
  `$XDG_CONFIG_HOME/openstl/settings.txt` or `~/.config/openstl/settings.txt` on
  Linux), found without any dependency and without installing anything. A file that
  cannot be read or written is ignored in silence; deleting it resets everything.
- Menus as a reusable structure (`menu.rs`) in the manner of macOS: an entry with
  options shows an arrow and opens a submenu beside it, a plain action has no arrow,
  the current option has a check mark. **Preferences > Theme > Dark mode / Light
  mode / PC mode** uses it; **File > Import...** is a plain action; **Help** is
  still empty. The type gets smaller at each level (13.5, 12.5 and 11.5, named in
  `theme.rs`).
- Two messages (`MenuTheme`, `ThemeSystem`), 86 in all, in the 17 languages; the
  fonts were rebuilt for the new characters (Chinese 244, Japanese 232).
- `Lang::code` and `Lang::from_code`, and tests for the settings, the saved choices,
  the menus and the submenu in every language.

**Changed**

- Preferences no longer lists Light mode and Dark mode directly: they are in the
  Theme submenu, with PC mode.
- The choice of language is no longer lost when the window is closed.

**Not yet**

- The settings file as written by the program on a real disk, PC mode following a
  real change of the system setting, the title bar changing theme and the menus in a
  real window have not been run; they were tested and drawn without a display.
- The translations of the new texts have not been reviewed by native speakers.
- The Help menu is empty.

## Window: new design

**Added**

- A new look in one flow: a drop card on the welcome screen, the 3D view filling
  the window with a slim floating inspector and a toolbar over it, light and dark
  themes that follow the system, a type scale and colours in one file
  (`theme.rs`). The model is framed in the part of the view the inspector does
  not cover. Drag-over, hover and state changes are animated.
- The inspector puts the verdict first: whether the model can be exported and, if
  not, why; then the measurements and the check. The output settings (format and
  units side by side) and the Convert button stay in view at its foot, with the
  result of the last conversion above them.
- The **?** next to OUTPUT opens a popover that explains the format, the units
  and the Convert button.
- A menu bar: **File > Import...**, **Preferences** (Light mode, Dark mode; the
  choice overrides the system while the program runs and is not remembered) and
  **Help**, still without entries.
- A new logo (a charcoal tile with the cube, white and silver solid faces and a
  blue mesh, the "Charcoal blue" colourway), drawn at three levels of detail, with
  `scripts/make_icons.py` to build `openstl.ico` and the window icon. The icon
  and the version information are embedded in the .exe by `build.rs`
  (`winresource`, a build-time dependency only).
- The colours of the window follow the logo: charcoal (dark theme) and white and
  silver (light theme) for every surface, the blue of the logo's mesh as the only
  brand colour (primary button, selection, focus, the active segment of the
  toolbar). Green, red and orange keep their meaning (done, error, warning and the
  back faces of the model).
- **Open Sans** (Regular and SemiBold, subsets of about 26 KB each, SIL OFL 1.1)
  replaces egui's Ubuntu Light for Latin, Greek and Cyrillic, the same on every
  platform; `scripts/make_latin_fonts.py` builds it and `scripts/check_fonts.py`
  checks it. The CJK subsets were rebuilt for the new texts (240 and 231
  characters).
- Nine new messages (`MenuFile`, `MenuImport`, `MenuPreferences`, `ThemeLight`,
  `ThemeDark`, `Help`, `Units`, `UnitsDefault`, `HelpStep`) in all 17 languages;
  84 messages now (`Input`, `UnitsLabel`, `NoModelYet` and `PreviewPlaceholder`
  are gone).
- Tests that draw the whole window without a display (17 languages, both themes,
  two sizes; no overflowing or overlapping text; popover, menus and theme switch;
  the framing of the model) and `preview.rs`, a software renderer that turns a
  frame into a picture for looking at the layout.

**Changed**

- The window icon is set at run time (eframe showed its own icon before).
- The Input drop zone and the Output block of the first window are gone: the
  drop card, the file card and *Import...* choose the model, and the output
  settings are in the inspector.

**Not yet**

- The menus, the help popover, Open Sans and the new logo have never been run in
  a real window; they were drawn without a display and looked at as pictures. The
  OpenGL drawing on the new light and dark stages, the animations, the dialogs
  and the icon in Explorer at every size have not been seen.
- The translations of the new texts have not been reviewed by native speakers.
- The choice of language and of the light or dark look is not remembered.
- The Help menu is empty.

## Window: save dialog and languages

**Added**

- A language selector at the top of the window: English (the default), Italian,
  French, German, Spanish, Portuguese (Portugal), Dutch, Polish, Swedish, Czech,
  Greek, Romanian, Hungarian, Ukrainian, Russian, Simplified Chinese and
  Japanese. The change is instant, also for the messages already on screen; it is
  not remembered between runs.
- The `i18n` module of the window: 79 messages, one exhaustive `match` per
  language so that a missing translation does not compile, numbered placeholders
  and *label: value* wording that avoids plural rules. Tested on every platform:
  placeholders, completeness, no table that just repeats English, descriptions of
  every problem, warning and error.
- Chinese and Japanese: Noto Sans SC and Noto Sans JP cut down to the characters
  the texts use (223 and 225 characters, about 50 KB each, SIL OFL 1.1, licence
  in `crates/openstl-gui/assets/fonts/OFL.txt`). `scripts/make_cjk_fonts.py`
  builds them; `scripts/check_fonts.py` checks that every text of every language
  can be drawn.
- In the core, `Warning`, `Issue` and `Blocker` describe problems as data (their
  `Display` is the unchanged English text of the command line), and
  `OutputFormat` knows its file extensions (`extensions`, `ensure_extension`).

**Changed**

- **Convert** opens a save dialog for the folder and the name of the STEP file. It
  starts next to the model, with the model's name, and later in the folder used
  last; Windows asks before replacing a file.
- The Output drop zone is gone: there is nothing to drop for the output. The Output
  block keeps the format selector (only STEP for now) and the units. A dropped
  folder or STEP file is refused with a note.
- The report of the model in the window is a table of translated labels instead of
  the English text of the library, and what the window remembers (notes, failures,
  blockers) is data that is worded again whenever the language changes.
- The worker threads send typed errors instead of strings.

**Not yet**

- The window with the selector, the fonts and the save dialog has been compiled and
  linted for Windows but never run. Checked without opening it: all 17 languages
  pass `check_fonts.py`, and the Chinese and Japanese fonts parse and shape with
  the libraries egui uses.
- The translations have not been reviewed by native speakers.
- Chinese or Japanese letters in a file name are drawn as empty boxes (the fonts
  hold only the characters of the texts).
- The choice of language is not remembered.

## M1 - STEP export

**Added**

- STEP export (AP214): a closed mesh becomes a solid of planar faces, one per
  triangle, with edges shared between neighbouring faces and normals pointing
  outwards. Several separate pieces become several solids.
- Exact numbers: each coordinate is written as the shortest decimal that
  identifies the stored `f32`, so a value designed as `25.4` is exported as
  `25.4`; directions and normals are derived from those decimals.
- Units: millimetres (default), centimetres, metres or inches, written into the
  file. The numbers are never scaled.
- Export checks: a model whose normals all point inwards is turned around and
  triangles that collapsed to a line are left out, both with a note; holes,
  non-manifold edges, flipped triangles, degenerate triangles, cavities and flat
  shells are refused with the reasons and nothing is written.
- Safe writing: temporary file renamed when complete, no replacement of an
  existing file unless asked, the input file is never overwritten.
- Command line: `--unit`, `--overwrite`, a summary of the result and the unit used,
  and `openstl info` says whether the model can be exported.
- Window: units selector, the report says why a model cannot be exported and the
  Convert button is disabled then, Replace/Cancel before overwriting, result with
  faces and size.
- `scripts/verify_step.py`: checks a STEP file with OpenCASCADE against its STL.

**Verified**

- An independent STEP reader in the tests (references, shared edges, closed loops,
  planes, shells, rebuilt volume), OpenCASCADE on eight sample models (box, inch
  cube, L-bracket, hexagonal prism, 48-segment cylinder, sphere, two separate
  boxes, centimetres) and on a 199,080-face sphere, and a strict Part 21 parser.
- Measured, one thread: 200,000 triangles written in 0.85 s using 28 MB of memory
  (147 MB file, about 740 bytes per triangle).

**Not yet**

- Opening the files in Autodesk Fusion.
- The new controls of the window have been compiled and linted for Windows, not
  run.
- Every triangle is still its own face: merging them into real faces is M2.
- Repairing the models that are refused (holes, flipped triangles, cavities).

## Windows development setup

**Added**

- `rust-toolchain.toml`: pins Rust 1.92.0 with `clippy` and `rustfmt`.
- `.gitattributes`: LF in the repository, CRLF for `.cmd`/`.bat`/`.ps1`, binary
  files untouched, so working from Windows leaves no line-ending noise.
- `scripts/setup-windows.cmd` and `scripts/setup-windows.ps1`: check for Git,
  rustup (with the pinned toolchain) and the Visual Studio Build Tools, install
  what is missing through `winget`, and finish with a smoke test (`cargo test`
  and a debug build of the GUI). `-Check` only reports.
- README section "Setting up a Windows machine" and git workflow rules for
  working from more than one machine.

**Not yet**

- The setup script has never been run: the development server has no Windows or
  PowerShell. A first `scripts\setup-windows.cmd -Check` on a real machine is the
  safest start.

## M0.5 - 3D preview

**Added**

- `openstl-view` crate: turntable orbit camera with view and projection
  matrices, selectable up axis (Z or Y), zoom clamped in model radii, pan, fit
  and clipping planes that always enclose the model. Unit-tested.
- 3D preview of the loaded model in the window: left-drag rotates, the wheel
  zooms, Shift+drag or right/middle drag pans, double-click or **Fit** frames
  the model. Drawn on the GPU with flat shading; surfaces seen from behind are
  tinted orange to reveal holes and flipped triangles.
- New window layout: compact Input/Output zones on top, the preview in the
  middle and the validation report in a resizable panel on the right.

**Not yet**

- The OpenGL drawing and the mouse handling have been compiled and linted for
  Windows but never run. If the window does not open at all, try
  `multisampling: 0` in `crates/openstl-gui/src/app.rs`.
- STEP export (milestone M1).

## M0 - Project skeleton

**Added**

- Cargo workspace with three crates: `openstl-core` (library, no dependencies),
  `openstl-cli` (`openstl`) and `openstl-gui` (`openstl-gui`, Windows).
- STL reader for binary and ASCII files with structural format detection, which
  copes with binary files whose header starts with `solid`, trailing bytes, a
  BOM, CRLF and several solids. Truncated files, NaN/infinite coordinates and
  malformed numbers are reported with the triangle or line number.
- Vertex welding while reading, producing an indexed mesh.
- Mesh validation: bounding box, surface area, signed volume, shells, boundary
  (hole) edges, non-manifold edges, flipped triangles, inverted normals and
  degenerate triangles, with a readable report.
- Command line: `openstl info`, `openstl convert` and the `openstl <file>`
  shorthand, with exit codes 0/1/2.
- Minimal window: input zone and output zone with format selectors, drag-and-drop
  or click-to-browse, validation report and a Convert button.
- Project logo, generic `.gitignore`, this documentation.

**Not yet**

- STEP export: `convert` and the Convert button read and check the model, then
  report that export is not implemented (milestone M1).
- The Windows GUI has been compiled and linted for Windows, but not linked or run
  on a Windows PC.

**Measured**: 1,998,000 triangles (95 MB binary STL) are read and validated in
about 0.7 s, using 169 MB of memory, on one thread.
