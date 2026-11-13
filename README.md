<p align="center">
  <img src="doc/logo/openstl-logo.svg" alt="openSTL logo" width="128">
</p>

<h1 align="center">openSTL</h1>

<p align="center"><b>Turn STL meshes into CAD files you can open and edit.</b></p>

> **Status: early development (milestone M4 done).** openSTL reads and checks STL
> files, shows them in a 3D preview and writes them as **STEP solids in which
> flat areas are real faces, with their holes, and holes, bores, bosses, chamfers,
> fillets, rounded corners and domes are true cylinders, cones, tori and spheres**,
> **parallel, perpendicular, coaxial and equal in radius where the design had them**,
> and it says how far the result is from the STL.
> The walls of an outline that is a smooth curve but no circle (an oval, a spline) are
> **free-form walls**: a B-spline swept along a line. Organic surfaces and surfaces that
> meet along curves that are no circle or line (a hole drilled across a shaft) are still
> made of flat triangles; they are what the next steps do: see
> [How close to a native CAD file?](#how-close-to-a-native-cad-file) and the
> [roadmap](#roadmap). The command line and the window recognise and align these
> surfaces by default; you can ask for less. The window speaks [17 languages](#languages).

## Goal

An STL file is only a bag of triangles: CAD programs cannot measure it
precisely, select its faces or edit it like a real part. **openSTL** converts
such meshes into boundary-representation CAD files (first target: **STEP**), so
the result opens in tools like Autodesk Fusion with real faces, edges and exact
measurements.

The aim is a STEP file that, in your CAD, **behaves as if it had come out of the
original one, with the dimensions of the model preserved**. That needs more than
converting triangles: see [How close to a native CAD file?](#how-close-to-a-native-cad-file)
for what each stage delivers and where the limits are.

Design goals:

- **Portable:** a single executable, no installer and no runtime to install.
- **Light and fast:** small binary, no dependencies in the core, converts big
  models in seconds.
- **Converter-like:** drop a file in, get the CAD file out.
- **Windows first:** Linux and macOS are planned afterwards.

## Usage

### Graphical interface (Windows)

1. Start `openstl-gui.exe` (or drag a model onto the executable's icon). The
   first time the window is dark and in English; after that it comes back as you
   left it. **Settings** in the menu bar changes the look, the language and how
   flat faces are made, see [Menus and settings](#menus-and-settings) below and
   [Languages](#languages).
2. **Open a model:** drop an `.stl` file on the window, or click the drop card, or
   use **File > Import...**, or pick one of the last eight in **File > Open
   Recent**. Anything else (a folder, a STEP file) is refused with a note that goes
   away by itself.
3. The model appears large in the **3D preview**; the **inspector** floats at the
   right. It says first whether the model can be exported (and, if not, why),
   then lists its measurements and what the check found.
4. **Output**, at the foot of the inspector: the format (for now only STEP) and the
   **units** the numbers of the STL are in (millimetres by default). An STL has no
   unit, so openSTL cannot know: the numbers are never scaled, the unit only tells
   the CAD tool how to read them. The **?** next to *OUTPUT* opens a short
   explanation of the format, the units and the Convert button.
5. Press **Convert**: a save dialog asks for the folder and the name of the STEP
   file. It starts next to the model with the model's name (and later in the folder
   you used last), and Windows asks before an existing file is replaced. The result
   (saved, or why not, and how many faces are flat ones made of several triangles)
   appears above the button. **File > Show in folder** then opens the folder with the
   STEP file selected.

The format selectors (STL for the input, STEP for the output) are on the drop card
and in the inspector; for now each offers one format.

#### Menus and settings

The menu bar, at the top left, has drop-down menus in the manner of macOS: an entry
that has options of its own shows a right-pointing arrow and opens a submenu beside
it, a plain action has no arrow, the current option has a check mark and an action
that cannot be used now is greyed. The type gets smaller at each level.

```text
File       Import...                         opens the file dialog, like the drop card
           Open Recent >   bracket.stl       the last 8 models, the newest first
                           ...               (the whole path shows when the pointer rests on one)
                           ----------
                           Clear menu
           ----------
           Export as STEP...                 the Convert button (greyed when it is)
           Show in folder                    the saved STEP file, else the loaded model
           ----------
           Close model                       back to the drop card
           Exit
Settings   Theme >         Dark mode         the current choice has a check mark
                           Light mode
                           PC mode           follow the computer's setting (also while running)
           Language >      English, Italiano, ... 日本語
           Surfaces >      Recognise and align shapes  the default: shapes, then aligned (see below)
                           Recognise shapes  flat faces, cylinders, cones, tori, spheres, as fitted
                           Merge flat faces  cylinders stay rings of small flat faces
                           One face per triangle
           ----------
           Reset settings...                 after a question: back to the defaults
Help                                         there but without entries yet
```

A few details:

- **Open Recent** lists the models that were opened, newest first (a model that is
  opened again moves to the top). A model whose file has since been moved or deleted
  stays in the list, greyed, so the list does not change under the hand; **Clear
  menu** empties it.
- **Show in folder** opens the file manager with the file selected: Explorer on
  Windows, Finder on macOS, and on Linux the folder through `xdg-open`. The
  arguments of the three commands are checked by tests, but none of them has been
  run on a real system yet.
- **Close model** also stops reading a model that is still being read. While a STEP
  file is being written **Export**, **Close model** and **Exit** are greyed, so that
  no half-written file is left behind.
- The window is **dark** until you choose otherwise. **PC mode** makes it follow the
  light or dark setting of the computer, also when that changes while the program
  runs.
- **Reset settings...** asks first. If you agree, the settings file is deleted and
  the window goes back at once to dark, English, shapes recognised and aligned and
  an empty recent list.

The look, the language, the way faces are made and the recent models are **remembered
between runs** in a small text file in your own configuration folder (nothing is
installed, and the program stays portable):

| System | The settings file |
|---|---|
| Windows | `%APPDATA%\openSTL\settings.txt` (that is `C:\Users\<you>\AppData\Roaming\openSTL\settings.txt`) |
| macOS | `~/Library/Application Support/openSTL/settings.txt` |
| Linux | `$XDG_CONFIG_HOME/openstl/settings.txt`, or `~/.config/openstl/settings.txt` |

It is plain text, one setting per line. **It holds the full paths of the models you
opened last** (at most eight lines `recent = ...`), so look at it before you share or
publish it:

```text
theme = dark
language = en
surfaces = aligned
recent = C:\Users\you\models\bracket.stl
recent = C:\Users\you\models\gear-housing.stl
```

`theme` is `dark`, `light` or `system` (PC mode), `language` is the code of the
language (`it`, `fr`, `de`...) and `surfaces` is `aligned`, `shapes-only`, `flat` or
`triangles`. (`shapes` and `merge`, which earlier versions saved as their default,
are read as `aligned`.) **To reset everything use Settings > Reset settings..., or
delete the file.** A line that makes no sense is ignored; if the file cannot be read
or written, openSTL says nothing and uses the defaults.

#### The look

The logo is a charcoal tile with a cube whose faces are white and silver and whose
mesh is blue (the "Charcoal blue" colourway, `doc/logo/openstl-logo.svg`), and the
window takes its colours from it: charcoal in the dark look, white and silver in the
light one, and the blue of the mesh (`#3D6CF0`) as the one accent colour for the
Convert button, the highlighted menu entry, the active toggle and the
drag-and-drop highlight.

**Navigating the 3D preview**

| Action | Effect |
|---|---|
| Drag with the left button | Rotate |
| Mouse wheel | Zoom in and out |
| Shift + drag, or drag with the right or middle button | Pan |
| Double-click, or **Fit** in the toolbar at the bottom of the view | Frame the whole model |
| **Z up / Y up** in the toolbar | Which model axis points up (STL does not say; Fusion exports Y-up by default) |

The mouse controls are also written over the view until you first move the
camera. Surfaces seen from behind are tinted orange. On a closed, correctly oriented
model they stay hidden, so seeing orange means holes or flipped triangles.
The preview needs OpenGL 3.1 or newer.

### Command line

```text
openstl info model.stl                   check the model and say if it can be exported
openstl convert model.stl -o part.step   convert (output defaults to model.step)
openstl model.stl                        shorthand for `convert`

openstl convert model.stl --unit in      units of the STL: mm (default), cm, m or in
openstl convert model.stl --overwrite    replace an existing output file
openstl convert model.stl --shapes       recognise the shapes but do not align them (parallel, perpendicular...)
openstl convert model.stl --planar       merge flat areas but keep cylinders as rings of small flat faces
openstl convert model.stl --triangles    one face per triangle, without merging flat areas
```

A conversion looks like this (an L-shaped bracket of 20 triangles becomes 8
faces):

```text
$ openstl convert l_bracket.stl
Read l_bracket.stl: 20 triangles, closed solid
Wrote l_bracket.step: 1 solid(s), 8 faces (8 planar), 18 edges, 12 vertices, 7.6 KB
Deviation: 0 mm at most, 0 mm on average (distance from the vertices of the STL to the result).
Units: millimetres (an STL has no unit; use --unit to change it).
```

and a plate with rounded corners, a boss, four holes and a bore (3,568 triangles)
becomes 7 flat faces and 10 cylinders:

```text
$ openstl convert bracket.stl
Read bracket.stl: 3568 triangles, closed solid
Wrote bracket.step: 1 solid(s), 17 faces (7 planar, 10 cylindrical), 42 edges, 28 vertices, 18.4 KB
Deviation: 3.7e-6 mm at most, 8.1e-7 mm on average (distance from the vertices of the STL to the result).
Units: millimetres (an STL has no unit; use --unit to change it).
```

and a plate with a countersunk bore and a boss with a chamfered rim (2,426 triangles)
becomes 12 faces, three of them cones:

```text
$ openstl convert chamfered.stl
Read chamfered.stl: 2426 triangles, closed solid
Wrote chamfered.step: 1 solid(s), 12 faces (7 planar, 2 cylindrical, 3 conical), 24 edges, 15 vertices, 11.1 KB
Deviation: 1.9e-6 mm at most, 3.8e-7 mm on average (distance from the vertices of the STL to the result).
Units: millimetres (an STL has no unit; use --unit to change it).
```

The **Deviation** line is how far the result is from the STL: for every vertex of the
STL, the distance to the corner it became or to the faces it is a corner of, the largest
and the mean (the window shows it on the result card, in the unit you chose). It is
the rounding of the numbers when the model is made of CAD faces (the 3.7e-6 above is
what an `f32` coordinate of 20 can be off by), and larger when the STL is rough:
a mesh from a scan has no exact planes or cylinders, and this is how far the ones
openSTL fitted are from it. Only the vertices are measured. The flat triangles of a
tessellated cylinder cut inside its true surface between their corners, and that gap
belongs to the mesh: the file has the cylinder itself.

Example report:

```text
$ openstl info model.stl
File          : model.stl (binary STL)
Triangles     : 1998000
Vertices      : 999002
Bounding box  : 2 x 2 x 2 (STL has no units)
Surface area  : 12.566314
Volume        : 4.188752
Shells        : 1
Watertight    : yes
Orientation   : consistent

Verdict: valid closed solid.
```

Exit codes: `0` success, `1` the command failed, `2` wrong usage.

### Languages

**Settings > Language** lists every language by its own
name: English (the default), Italiano, Français, Deutsch, Español, Português
(Portugal), Nederlands, Polski, Svenska, Čeština, Ελληνικά, Română, Magyar,
Українська, Русский, 简体中文 and 日本語. Choosing one changes every text at once,
including the messages already on screen. The choice is remembered between runs (see
[Menus and settings](#menus-and-settings)); with no saved choice the window starts in
English. The command line is English only.

Good to know:

- The translations were written without a native review, so wording that sounds
  odd to a native speaker is a bug to report. The texts are in
  `crates/openstl-gui/src/i18n/langs/`, one small file per language.
- Details that come from the file or from the system are shown as they are, after
  the translated sentence that introduces them: why an STL file is not valid, the
  message of the OpenGL driver, the error text of Windows. The standard Windows
  dialogs (open and save) use the language of Windows; only their title and the
  name of the file type follow the window.
- Numbers keep a decimal point in every language.
- A file name with Chinese or Japanese letters is drawn with empty boxes: the
  window embeds only the characters its own texts need (see below).

### What can be exported

The model must be a **closed surface**. openSTL checks it first and:

- **fixes**, with a note: a model whose normals all point inwards (it is turned
  around) and triangles that collapsed to a line (they are left out);
- **refuses**, listing the reasons and writing nothing: holes, edges shared by
  more than two triangles, flipped triangles, degenerate triangles with no area,
  and cavities (inner shells). Repairing these is not available yet.

An existing output file is never replaced unless you ask (`--overwrite`, or
*Replace* in the window), the input file is never overwritten, and the result is
written to a temporary file and renamed when complete, so a failure leaves no
half-written file behind.

### How triangles become faces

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

### How cylinders are found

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
- The search is one more pass over the model (see the speed below).

### How cones, tori and spheres are found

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

### How faces are aligned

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

### How free-form walls are found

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

## What is supported

| Area | Status |
|---|---|
| Read STL, binary and ASCII (format detected automatically) | Working |
| Mesh check: watertightness, holes, flipped triangles, non-manifold edges, degenerate triangles, shells, area, volume | Working |
| Command line (`info`, `convert` with `--unit`, `--overwrite`, `--shapes`, `--planar` and `--triangles`) | Working |
| **STEP export**: a closed mesh becomes a solid, units mm/cm/m/in (AP214) | **Working.** Checked with OpenCASCADE and a strict STEP parser; opened in Autodesk Fusion by the maintainer with models of their own: imported correctly |
| **Planar faces (M2)**: coplanar triangles merged into faces with holes, straight shared edges, exact corners | **Working.** Checked with OpenCASCADE on CAD-like parts (valid, same volume and area, the flat faces of the original found again); opened in Fusion by the maintainer with models of their own: imported correctly |
| **Cylinders (M3.1)**: holes, bores, bosses and fillets as cylindrical faces bounded by circles, arcs and tangent lines, with round radii and axes; other curved areas stay as triangles | **Working, in the command line and in the window (on by default).** Checked with OpenCASCADE on CAD-like parts (valid, same volume and area, the radii and axes of the original found again, also on a part turned about a skew axis); opened in Fusion by the maintainer with the sample parts: imported correctly. The command line and the window do it by default |
| **Cones, tori and spheres (M3.2, M3.3)**: chamfers, countersinks, rounded rims, fillets round circular edges, rounded corners, boxes with every edge rounded and domes as conical, toroidal and spherical faces bounded by circles, arcs and tangent lines | **Working, in the command line and in the window (on by default).** Checked with OpenCASCADE on seven parts (a chamfered boss and a countersunk bore: 12 faces instead of 1,535; a boss with a rounded base and rim: 12 instead of 12,355; a dome; a plate with a rounded or chamfered top edge: 18 each; a box with every edge rounded: 26 faces instead of 9,062; a plate with every feature at once: 29) and by an independent reader of the files that integrates the volume; opened in Fusion by the maintainer with the sample parts: imported correctly |
| **Alignment (M4)**: parallel planes, axes parallel or perpendicular to the faces and to each other, axes on one line and equal radii made exact, never further than the noise of the numbers | **Working, in the command line and in the window (on by default).** Checked with OpenCASCADE on 14 parts, plain and turned about a skew axis and moved: the same faces and surfaces, valid solids, the worst departure from parallel or perpendicular from `1e-7` to `1e-12`; not yet opened in Fusion |
| **Chamfers that meet at a miter, arcs and zigzag bores (M3.4)**: a cone that ends against a flat face along any straight edge, the arcs of flat faces as the start of the search, cylinders written as strips of zigzag triangles | **Working, in the command line and in the window (on by default).** Checked with OpenCASCADE on a clip with 0.2 mm chamfers all round and two C-shaped bores (2,092 triangles): 60 faces instead of 1,130, a valid solid whose volume is 1.2e-4 from the mesh's; the bore of a tall part meshed in strips of different kinds (zigzag triangles at the ends, flat facets between them) is one cylinder between two cones; not yet opened in Fusion |
| **Free-form walls (M5.1)**: the walls of an outline that is a smooth curve but no circle, as a B-spline swept along a line, with B-spline edges | **Working, in the command line and in the window (on by default).** Checked with OpenCASCADE on an oval plate with an oval hole (a valid solid whose volume is the true one of the ellipses to 2e-6) and by an independent reader that follows the curves and integrates the walls; all the earlier parts unchanged; not yet opened in Fusion |
| **Miters as curves (M5.2)**: where a plane cuts a cone (the miter of two chamfers) the edge is the conic itself, a B-spline, not a chord of it | **Working, in the command line and in the window (on by default).** On the clip the uncertainty the file declares goes from 4.3e-3 mm to 6.8e-5 mm, and it is still a valid solid in OpenCASCADE; not yet opened in Fusion |
| **Deviation report (M4)**: the largest and the mean distance between the vertices of the STL and the result | **Working**: a line of the command line and of the result card of the window |
| Drag-and-drop window with the drop card, 3D preview (rotate, zoom, pan, fit, up axis), floating inspector, File and Settings menus (recent models, show in folder, surfaces), dark, light and PC look, saved settings | Working; tried on Windows 11 with earlier builds of this design. The menus, PC mode, the saved settings file, recent models, Show in folder, the choice of surfaces in the window and the Charcoal blue logo and colours have so far only been drawn without a display (tests and pictures) |
| Convert button with its save dialog, unit selector and overwrite confirmation in the window | Working; tried on Windows 11 |
| Window in 17 languages, switched at once from Settings > Language (English by default) | Working; tried on Windows 11. The translations are machine-made and have not been reviewed by native speakers |
| Windows | Supported target: the MSVC build is made and tested on Windows 11 |
| Linux | Command line builds, passes its tests and runs; GUI not yet |
| macOS | Not tested yet |

Speed (one thread): on the development server reading and checking a binary STL
with 2 million triangles (95 MB) takes about 0.7 s. Converting, measured on a
Windows 11 PC with the release build:

| Model (about 2 million triangles) | Time | Memory | STEP file |
|---|---|---|---|
| A slab, one huge flat face on top and bottom | 2.3 s | 275 MB | **6 faces, 5.7 KB** (1.3 GB with `--triangles`, 12 s) |
| A fine sphere, nothing bigger than two triangles is flat | 11.8 s | 534 MB | 1.0 GB (1.5 GB with `--triangles`, 14.7 s) |

A mesh that cannot be merged stays as large as before (about 500 bytes per
triangle); a part with large flat faces gets orders of magnitude smaller.
Looking for curved surfaces is an extra pass: on a sphere of 1.96 million triangles,
which has none, it took 26 s with `--shapes` against 14 s with `--planar`, and the
alignment of its 910 thousand unrelated flat faces adds 2 s (28 s by default); the
slab takes 3 s in every mode.

Known limits of the input: STL files carry **no units**, so sizes are reported
without one; free-form surfaces are stored as flat triangles, so they are only
approximated.

## Roadmap

| Milestone | Goal | State |
|---|---|---|
| **M0** | Project skeleton, STL reader, mesh validation, command line, minimal GUI | Done |
| **M0.5** | 3D preview of the loaded model (rotate, zoom, pan) | Done |
| **M1** | STEP export of the mesh as a solid of planar faces (each triangle becomes a face) | Done; imported correctly in Fusion |
| **M2** | Merge coplanar triangles into real planar faces with holes | Done; imported correctly in Fusion |
| **M3.1** | Recognise cylinders (holes, bores, bosses, fillets) | Done, in the command line and the window; imported correctly in Fusion |
| **M3.2** | Recognise cones, tori and spheres round circles (chamfers, fillets round circular edges, domes) | Done, in the command line and the window; imported correctly in Fusion |
| **M3.3** | Recognise rings that are only partly there (rounded corners, boxes with rounded edges) | Done, in the command line and the window; imported correctly in Fusion. **This closes M3** |
| **M4** | Regularise geometry (parallel, perpendicular, coaxial, equal radii) and report the deviation from the original mesh | Done, in the command line and the window; to be tried in Fusion |
| **M3.4** | Chamfers that meet at a miter (a cone that ends against a flat face along any straight edge), arcs of flat faces as seeds and cylinders of zigzag triangles: found from a real part, a clip | Done, in the command line and the window; to be tried in Fusion |
| **M5.1** | Free-form walls: an outline that is a smooth curve but no circle, as a B-spline swept along a line, with B-spline edges | Done, in the command line and the window; to be tried in Fusion |
| **M5.2** | The edge where a plane cuts a cone (the miter of two chamfers) as a B-spline through points of the conic | Done, in the command line and the window; to be tried in Fusion |
| **M5** | The rest: other surfaces that meet along curves that are no circle or line (a hole drilled across a shaft), organic regions as NURBS patches | Idea |

Later: Linux and macOS builds, more input formats (OBJ, 3MF, PLY) and more
output formats.

## How close to a native CAD file?

The goal is a STEP file that behaves in your CAD as if it had come out of the
original one, with the dimensions preserved. What each stage delivers:

| Stage | What the CAD sees | Dimensions |
|---|---|---|
| **M1** | A real solid, but every triangle is a separate flat face: thousands of faces on a curved part | Exact on flat faces. Curved surfaces stay as facets |
| **M2** | Flat areas become single faces, with their holes: a bracket's plates are plates. Curved areas are still facets | Exact on flat faces, to the precision of the numbers |
| **M3.1** | Holes, bores, bosses and fillets become true cylinders that can be selected, measured and edited | Exact radii and axes (see below) |
| **M3.2** | Chamfers, countersinks, fillets round circular edges and domes become true cones, tori and spheres | Exact radii, angles and axes |
| **M3.3** | Rounded corners and boxes with rounded edges too: every cylinder, cone, torus and sphere of a CAD part. What meets along a curve that is no circle or line (a hole drilled across a shaft) is still facets | Exact radii, angles and axes |
| **M4** (today) | Parallel, perpendicular, coaxial and equal-radius features snapped as in the original design, plus a report of the largest and the mean deviation from the STL | As designed: the numbers of the STL cannot tell the difference, and the report says how big it is |
| **M5.1** (today) | The walls of an outline that is a smooth curve become single faces on a B-spline swept along a line | The curve through the corners of the mesh: closer to the true outline than the mesh itself |
| **M5** | Free-form surfaces as NURBS patches | Approximate, within a stated tolerance |

Why exact dimensions are realistic: a mesh exported from a CAD system has its
vertices **on** the true surface, and only the triangles are chords between
them. Fitting a cylinder or a plane through those vertices therefore recovers
the true radius or position, to the precision of the STL (about 7 significant
digits), not merely to the tolerance of the tessellation. openSTL already
exports coordinates as the shortest decimal that identifies each stored number,
so a value designed as `25.4` is written as `25.4`.

Limits to know:

- **STEP carries geometry, not feature history.** A STEP exported from the
  original CAD has no sketches or timeline either: what you get is a solid with
  exact faces, edited directly (push/pull, fillets, holes). That is the sense in
  which the result can behave like the original.
- STL stores numbers with about 7 significant digits and **no unit**.
- Features smaller than the triangles that describe them cannot be recovered,
  and meshes from scans or heavy decimation have no exact surface to recover.
- Free-form surfaces can only be approximated.

## Building from source

Requires [Rust](https://rustup.rs): the version used (1.92.0) is pinned in
`rust-toolchain.toml`, so rustup picks it up inside the repository. On Windows,
Rust also needs the MSVC linker, i.e. the *Visual Studio Build Tools* with the
"Desktop development with C++" workload. The setup script below takes care of
all of this.

```text
cargo build --release -p openstl-cli     # command line  -> target/release/openstl
cargo build --release -p openstl-gui     # GUI (Windows) -> target/release/openstl-gui.exe
cargo test                               # core and command-line tests
```

On Windows the C runtime is linked statically (see `.cargo/config.toml`) so the
executables are meant to run on a clean PC without the Visual C++
Redistributable. The icon and the version information of `openstl-gui.exe` are
put in by the Windows SDK's resource compiler (`rc.exe`, part of the Build Tools
workload above) through a build script; without it the build still works and
only the icon is missing.

The logo and the icon are drawn in `doc/logo/openstl-logo.svg` and the two
simplified drawings in `crates/openstl-gui/assets/icons/`;
`scripts/make_icons.py` (Pillow and Edge or Chrome) turns them into `openstl.ico`
and the window icon. The fonts are rebuilt with `scripts/make_latin_fonts.py` and
`scripts/make_cjk_fonts.py` (fonttools) and checked with `scripts/check_fonts.py`,
see [Fonts in the window](#fonts-in-the-window).

### Setting up a Windows machine

After cloning, run the setup script from the repository:

```text
scripts\setup-windows.cmd -Check    only report what is missing
scripts\setup-windows.cmd           install what is missing, then test and build the GUI
```

It looks for Git, rustup (with the Rust version from `rust-toolchain.toml`) and
the Visual Studio Build Tools, installs whatever is missing through `winget`,
checks again, and ends with a smoke test (`cargo test` and a debug build of the
GUI). Rust libraries are downloaded by Cargo on the first build, so nothing else
is needed. Good to know:

- The Build Tools are several GB and the Visual Studio installer asks for
  administrator rights. If the PC belongs to a company, check the licence terms
  of the Build Tools first.
- If `winget` is missing, the script prints where to download each tool.
- It has been run on a Windows 11 PC and installed Rust and the Build Tools. A
  terminal (or VS Code) that was open before the installation does not see
  `cargo` yet: close it and open it again, or refresh `PATH` in that terminal.
  `-Check` is a good first step.
- For the first run of the GUI use `cargo run -p openstl-gui`: that debug build
  keeps a console window where start-up errors are printed, which the release
  build does not have.

## Documentation

- [Architecture and technology choices](doc/architecture.md)
- [Git workflow and commit conventions](doc/git-workflow.md)
- [Changelog](doc/changelog.md)

## License

Apache License 2.0, see [LICENSE](LICENSE).

### Fonts in the window

The window draws its text with fonts that are embedded in the program, so it looks
the same on every platform:

- **Open Sans** (Regular and SemiBold), cut down to the characters of the 17
  languages plus ASCII and Latin-1 (about 26 KB each), for Latin, Greek and
  Cyrillic. Copyright 2020 The Open Sans Project Authors, SIL Open Font License
  1.1: the licence is
  [`crates/openstl-gui/assets/fonts/OFL-OpenSans.txt`](crates/openstl-gui/assets/fonts/OFL-OpenSans.txt).
  `scripts/make_latin_fonts.py` rebuilds them from the original variable font.
- **Noto Sans SC** and **Noto Sans JP**, cut down to the few hundred characters of
  the Chinese and Japanese texts (about 60 KB each), for those two languages.
  Copyright 2014-2021 Adobe, SIL Open Font License 1.1: the licence is
  [`crates/openstl-gui/assets/fonts/OFL.txt`](crates/openstl-gui/assets/fonts/OFL.txt).
  `scripts/make_cjk_fonts.py` rebuilds them from the original fonts.
- The fonts of the [egui](https://github.com/emilk/egui) toolkit (crate
  `epaint_default_fonts`): Ubuntu Light (Ubuntu Font Licence 1.0), Hack (MIT and
  the Bitstream Vera licence), Noto Emoji (SIL Open Font License 1.1) and
  emoji-icon-font (MIT). Ubuntu Light is only the fallback for a letter Open Sans
  lacks (a rare one in a file name); the emoji fonts are the last fallback. Their
  licence files are in that crate.
