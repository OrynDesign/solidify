# Usage

Part of the [Solidify documentation](../README.md#documentation).

## Graphical interface

This is the window as it was tried, on Windows 11. On Linux and macOS the window is built and
linted but has never been run on a desktop: see
[The window on Linux and macOS](#the-window-on-linux-and-macos).

1. Start `solidify-gui.exe` (or drag a model onto the executable's icon). The
   first time the window is dark and in English; after that it comes back as you
   left it. **Settings** in the menu bar changes the look, the language, how
   flat faces are made and the colour of the model, see [Menus and settings](#menus-and-settings) below and
   [Languages](#languages).
2. **Open a model:** drop an `.stl`, `.3mf`, `.obj` or `.ply` file on the window, or click the
   drop card, or use **File > Import...**, or pick one of the last eight in **File > Open
   Recent**. Anything else (a STEP file, another extension) is refused with a note that
   names the formats the window reads and goes away by itself. **Several files, or a folder,
   open a queue** instead: see [Converting several models](#converting-several-models). See
   [Input formats](#input-formats).
3. The model appears large in the **3D preview**; the **inspector** floats at the
   right. It says first whether the model can be exported (and, if not, why),
   then lists its measurements and what the check found. A model that was not a closed
   solid is repaired right after it is read, and the notices say what was done, in the
   language of the window ("Repair: holes closed: 1. Triangles added: 2."); see
   [What can be exported](#what-can-be-exported).
4. **Output**, at the foot of the inspector: the format (for now only STEP) and the
   **units** the numbers of the model are in (micrometres, millimetres, centimetres,
   metres, inches or feet; millimetres by default). An STL, an OBJ or a PLY has no unit, so
   Solidify cannot know. A 3MF declares one: the window chooses it for the result, even over
   what you had chosen, and says so ("unit declared by the file: ..."); choosing a unit by
   hand makes it yours again, and a later file that declares none does not take it back.
   The numbers are never scaled, the unit only tells the CAD tool how to read them. The
   **?** next to *OUTPUT* opens a short explanation of the format, the units and the
   Convert button.
5. Press **Convert**: a save dialog asks for the folder and the name of the STEP
   file. It starts next to the model with the model's name (and later in the folder
   you used last), and Windows asks before an existing file is replaced. The result
   (saved, or why not, and how many faces are flat ones made of several triangles)
   appears above the button; its notes (one for everything a repair did, and the path) scroll inside the card when
   the panel is too short for them. **File > Show in folder** then opens the folder with the
   STEP file selected.
6. To look at the result before opening it in your CAD, use the selector at the top left of the
   3D view (**Model**, **Deviation**, **Shapes**) and the **Faces** list of the inspector:
   see [Inspecting the result](#inspecting-the-result).

The format selectors are on the drop card and in the inspector: the input offers STL, 3MF,
OBJ and PLY (the file dialog opens on the one shown and offers the others as filters, and the
extension of a dropped file decides what it is), the output only STEP.

**If the window does not open** (Windows). A remote desktop or a virtual machine whose OpenGL is 1.1 has no pixel
format with the depth buffer and the 4x multisampling that the window asks for. The release build has no console,
and it used to end without a word. It now starts itself once more, as a new process, without multisampling
(`SOLIDIFY_GL=1`), and if that fails too, or the cause is not OpenGL, an English message box says what happened in the
words of the library and what to try (OpenGL 3.3, the PC itself instead of a remote desktop, the driver of the
graphics card; `solidify.exe` needs none of it). **Never run on Windows**: the second process, the message box and
the failure of a real driver were tested only as rules, with the answers chosen by the tests.

### Menus and settings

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
           Model colour >  [#] Choose a colour...   a swatch of the colour in use; opens a card (see below)
                           Reset to default colour  greyed while the model has the colour of the look
           ----------
           Reset settings...                 after a question (a card of the window): back to the defaults
Help       Report a problem...               a card that prepares a report (see below)
           Send a request or feedback...     the same card, for a request or a comment
           ----------
           About Solidify...                 a card: version, copyright, the licence (see below)
```

A few details:

- **Open Recent** lists the models that were opened, newest first (a model that is
  opened again moves to the top). A model whose file has since been moved or deleted
  stays in the list, greyed, so the list does not change under the hand; **Clear
  menu** empties it. A model is remembered by its **whole path**: one given on the command line as
  `part.stl` is stored with the current folder in front of it (no link is followed), so that it is found
  again when the program is started from another folder. While a conversion or a queue is writing, the models are
  greyed too (see **Close model** below).
- **Show in folder** opens the file manager with the file selected: Explorer on
  Windows (`explorer /select,`, with backslashes: a path that came with forward slashes on the command line is turned
  into one, because Explorer is known to select nothing for it; not tried on a real PC); on macOS the entry is called **Reveal in Finder**
  (`open -R`); on Linux the file manager is asked through D-Bus
  (`org.freedesktop.FileManager1.ShowItems`, by `dbus-send`), and when that fails the
  folder is opened with `xdg-open`. The arguments of the commands are checked by tests;
  only the one of Windows has been run on a real system.
- **Close model** also stops reading a model that is still being read. While a STEP
  file is being written (one conversion, or a queue) **Import**, the models of **Open Recent**, **Export**,
  **Close model** and **Exit** are greyed, the click on the drop card and Cmd+O open no dialog and a dropped
  file is ignored: taking another model then would drop the model, and the answer of the conversion with it,
  while the file is still being written. A result is written under a temporary name and renamed when it is
  complete, so it is never half written. **Closing the window anyway** (its close button, or Cmd+W or Cmd+Q on a
  Mac) tells a queue to start no new file, gives the files under way, and a single conversion, **at most 3
  seconds** to finish, and then removes the temporary files of the writes that did not end, so that nothing stays
  next to the model. Read in the code and tested with stand-ins and with a real conversion of a sphere of 80,000
  triangles in a process of its own; the close button of a real window, Cmd+Q (it reaches the same code through
  `applicationWillTerminate:` in `winit` and `LoopExiting` in `eframe`, by reading) and, on Windows, the removal of a
  file that a worker still holds open were not tried.
- The window is **dark** until you choose otherwise. **PC mode** makes it follow the
  light or dark setting of the computer, also when that changes while the program
  runs. (On Linux the program asks the desktop every three seconds through `dbus-send`,
  `gdbus` or `gsettings`; on Windows and macOS the window system says. When the portal, or the `color-scheme` setting,
  answers "no preference" the look is not simply light: the name of the GTK theme (`gsettings get
  org.gnome.desktop.interface gtk-theme`) decides, and a name with "dark" in it, such as `Adwaita-dark` or
  `Breeze-Dark`, gives a dark window. Desktops that keep their GTK theme under other keys, MATE, Cinnamon and XFCE,
  are not covered and stay light. The rule is tested with the answers chosen by the tests; no desktop but the
  server's was tried.)
- **Model colour** changes the colour of the model in the 3D preview. The swatch in the menu is the colour in
  use (the default one, the grey-blue of the look, until you choose). **Choose a colour...** opens a small card that
  floats at the top right, over the inspector, and is **not modal**: the model stays in view, turns with the mouse
  and **changes live** while you choose. The card has a square (saturation to the right, brightness upwards), a bar
  of hues, a swatch with a field for the hex value (`#RRGGBB`; `RRGGBB` and `#RGB` are read too, in capitals or not;
  it turns red while the text is no colour, and nothing changes then) and three number fields, R, G and B, that you
  drag or type in. There is no OK and no Cancel: **Reset to default colour** (in the card and in the menu, greyed
  while it is the default) is the way back, and **Close**, **Escape** or choosing the entry again closes the card
  (Escape leaves the card alone while a menu, the window of the Help menu or a native dialog is open). The colour
  chosen is that of a face that looks at the light: the others are darker, down to 30% of it, as before. **Only the
  Model view uses it.** *Deviation* and *Shapes* keep their colours, which mean something, and **surfaces seen from
  behind stay orange** whatever you choose: a model chosen orange loses that signal (holes and flipped triangles are
  still listed in the inspector). The colour is the same in the dark and the light look; with no choice made the
  model follows the look, as it always did. It is remembered (see below). **Never seen on a screen**: the card and
  the picture of the colour were laid out in memory with no display and the shader drew the colour on Mesa
  (`scripts/check_shaders.py`); how the square and the bar look, and the live change, are for the first hand test
  ([the design note](model-colour-design.md) has the steps).
- **Help** has three entries: **Report a problem...** and **Send a request or feedback...**, always enabled, open a card
  that writes a report for the project's GitHub page and, if you ask, a zip with the model and the result. What it does,
  and what it never puts in a report: [Reporting a problem or sending feedback](#reporting-a-problem-or-sending-feedback).
- **About Solidify...**, the last entry of Help, opens a card (never seen on a screen yet) with the name and the version
  (`0.1.0 (<commit>)`, the line of the report of the Help menu), the copyright line, the line "Original architecture and design by
  Edoardo Guerra.", the SPDX name of the licence, the short notice of the GNU General Public License for programs with an
  interface (free software, version 3 or any later version, **without any warranty**), two addresses that open in the browser (the
  licence on gnu.org and the project's repository) and a line that points to the file `NOTICE`. It is in English in every
  language, because it is the wording of the licence; only its title and the menu entry are translated. **Close** and Escape close
  it; the keyboard starts on Close. What it covers and why: [Licensing](licensing.md).
- **Reset settings...** asks first, in a card of the window (not a message box of the system): **Cancel** and Escape change
  nothing, and the keyboard starts on Cancel, so that a double Enter cannot reset anything (never seen on a screen yet).
  If you agree, the settings file is deleted and
  the window goes back at once to dark, English, shapes recognised and aligned, the model in the colour of the look
  and an empty recent list.

The look, the language, the way faces are made, the colour of the model (if you chose one) and the recent models are **remembered
between runs** in a small text file in your own configuration folder (nothing is
installed, and the program stays portable):

| System | The settings file |
|---|---|
| Windows | `%APPDATA%\Solidify\settings.txt` (that is `C:\Users\<you>\AppData\Roaming\Solidify\settings.txt`) |
| macOS | `~/Library/Application Support/Solidify/settings.txt` |
| Linux | `$XDG_CONFIG_HOME/solidify/settings.txt`, or `~/.config/solidify/settings.txt` |

It is plain text, one setting per line. **It holds the full paths of the models you
opened last** (at most eight lines `recent = ...`), so look at it before you share or
publish it:

```text
theme = dark
language = en
surfaces = aligned
model_colour = #3D6CF0
recent = C:\Users\you\models\bracket.stl
recent = C:\Users\you\models\gear-housing.stl
```

`theme` is `dark`, `light` or `system` (PC mode), `language` is the code of the
language (`it`, `fr`, `de`...) and `surfaces` is `aligned`, `shapes-only`, `flat` or
`triangles`. (`shapes` and `merge`, which earlier versions saved as their default,
are read as `aligned`.) `model_colour` is there **only when you chose a colour** (`#RRGGBB` in capitals, one colour for both
looks): without the line the model has the colour of the look, and the file of a person who never chose one is the same as
before; a value that is no colour is ignored, and a program from before the colour skips the line and drops it the next time it saves. **To reset everything use Settings > Reset settings..., or
delete the file.** A line that makes no sense is ignored; if the file cannot be read
or written, Solidify says nothing and uses the defaults.

**Your settings survive an update.** The file is in your own configuration folder and not next to the program, so a newer version
finds it as it was: a newer version only adds lines, and an older one that you start again skips the lines it does not know (and, since
it writes only the lines it knows, it drops them the next time it saves: read from the code, not tried with two builds). The unit is
not remembered: it is chosen for each model, or declared by the file. **Decided by the maintainer on 2026-11-16, not built:** Help >
"Check for updates" will open the Releases page of the repository in the browser (the program itself makes no network call), and later
a notice at start-up when a newer version exists, **on by default** and with no question at the first run, that carries the version and
a link and nothing else (no download and no installation inside the program) and can be switched off in Settings; whether it also
announces pre-releases is undecided. It starts when the repository becomes public, which he will do when a stable version converts STL
to STEP with enough reliability, precision and lightness; until then the page that the Help card opens is a 404 for outsiders
([Architecture](architecture.md#the-window) has the detail).

### The look

The logo is the Solidify mark: a black tile with an S in a cyan-to-blue gradient and, behind it, the
same S with a triangle mesh in it (`brand/solidify-mark.svg`). The window takes its colours from the
brand's Ocean palette: near-black in the dark look and white with a wash of cyan in the light one, and
cyan as the one accent colour (a deeper cyan, Ocean Ink, where the surface is light, because cyan
alone is too pale for lines and small text on white) for the Convert button, the highlighted menu
entry, the active toggle and the drag-and-drop highlight. Both looks keep every text readable: the
contrast of each pair is measured by tests and listed in [visual-identity.md](visual-identity.md).

**Navigating the 3D preview**

| Action | Effect |
|---|---|
| Drag with the left button | Rotate |
| Mouse wheel | Zoom in and out |
| Shift + drag, or drag with the right or middle button | Pan |
| Double-click, or **Fit** in the toolbar at the bottom of the view | Frame the whole model |
| **Z up / Y up** in the toolbar | Which model axis points up (STL does not say; Fusion exports Y-up by default) |

The mouse controls are also written over the view until you first move the
camera. Surfaces seen from behind are tinted orange (whatever colour you chose for the model). On a closed, correctly oriented
model they stay hidden, so seeing orange means holes or flipped triangles.
The preview needs OpenGL 3.1 or newer.

## Command line

```text
solidify info model.stl                   check the model and say if it can be exported (and what repair would do)
solidify convert model.stl -o part.step   convert (output defaults to model.step)
solidify model.stl                        shorthand for `convert`

solidify convert model.3mf                STL, 3MF, OBJ and PLY are read (by the extension of the file)
solidify convert model.stl --unit in      unit of the numbers: um, mm, cm, m, in or ft (default: the one the file
                                         declares, 3MF does, else mm)
solidify convert model.stl --overwrite    replace an existing output file
solidify convert model.stl --no-repair    refuse a model that is not a closed solid instead of repairing it
solidify convert model.stl --shapes       recognise the shapes but do not align them (parallel, perpendicular...)
solidify convert model.stl --planar       merge flat areas but keep cylinders as rings of small flat faces
solidify convert model.stl --triangles    one face per triangle, without merging flat areas
solidify convert model.stl --nurbs[=TOL]  EXPERIMENTAL: replace the free-form patches of triangles that a bicubic B-spline surface follows
                                         to within TOL (default 0.001, in the unit of the model; every vertex is that close to its
                                         surface) by faces on such surfaces: a smooth top of 1,000 triangles becomes one face (an
                                         approximation: the program says how far every vertex and every edge is from its surface, and
                                         the file declares four times the largest distance of an edge). Where a flat face cuts a patch the edge is a
                                         B-spline curve, elsewhere the straight edges of the mesh, so a patch whose edges are more than ten times TOL
                                         from its surface stays triangles, and so does one whose surface leaves the facets between the vertices (the
                                         program says why, patch by patch); one model at a time, with no `--report`, built on the same search as the
                                         plain conversion (`--no-fit` goes with it); off by default; nothing of this kind was opened in a CAD tool yet
solidify convert model.stl --no-compact   write a LINE for every straight edge and a reference direction for every plane, as before
                                         2026-11-18 (the default writes a POLYLINE through the two end points and leaves the direction
                                         out: about a fifth smaller, opened in Fusion on 2026-11-17); `info` refuses it
solidify convert model.stl --no-fit       do not look for cylinders, cones, spheres and tori in the triangles that no other search took
                                         (done by default, where it leaves fewer faces and no more uncertainty: model F 5,390 to 2,055
                                         faces); a batch, `--report` and `info --report` take it too
solidify convert model.stl --report faces.json   also write what every face became (JSON, or CSV)
solidify convert a.stl b.3mf models/ -r   several files and folders: a batch (see below)
```

A conversion looks like this (an L-shaped bracket of 20 triangles becomes 8
faces):

```text
$ solidify convert l_bracket.stl
Read l_bracket.stl: 20 triangles, closed solid
Wrote l_bracket.step: 1 solid(s), 8 faces (8 planar), 18 edges, 12 vertices, 7.6 KB
Deviation: 0 mm at most, 0 mm on average (distance from the vertices of the STL to the result).
Units: millimetres (the file declares no unit; use --unit to change it).
```

and a plate with rounded corners, a boss, four holes and a bore (3,568 triangles)
becomes 7 flat faces and 10 cylinders:

```text
$ solidify convert bracket.stl
Read bracket.stl: 3568 triangles, closed solid
Wrote bracket.step: 1 solid(s), 17 faces (7 planar, 10 cylindrical), 42 edges, 28 vertices, 18.4 KB
Deviation: 3.7e-6 mm at most, 8.1e-7 mm on average (distance from the vertices of the STL to the result).
Units: millimetres (the file declares no unit; use --unit to change it).
```

and a plate with a countersunk bore and a boss with a chamfered rim (2,426 triangles)
becomes 12 faces, three of them cones:

```text
$ solidify convert chamfered.stl
Read chamfered.stl: 2426 triangles, closed solid
Wrote chamfered.step: 1 solid(s), 12 faces (7 planar, 2 cylindrical, 3 conical), 24 edges, 15 vertices, 11.1 KB
Deviation: 1.9e-6 mm at most, 3.8e-7 mm on average (distance from the vertices of the STL to the result).
Units: millimetres (the file declares no unit; use --unit to change it).
```

The **Deviation** line says how far the vertices of the STL had to be moved: for every vertex of the
STL that became a corner of the result, how far it was moved to that corner, and for any other vertex the distance to
the faces it is a corner of; the largest and the mean (the window shows it on the result card, in the unit you
chose). It is the rounding of the numbers when the model is made of CAD faces and axis-aligned (the 3.7e-6 above is
what an `f32` coordinate of 20 can be off by), and larger when the STL is rough: a mesh from a scan has no exact
planes or cylinders, and this is how far the ones Solidify fitted are from it. Only the vertices are measured. The flat
triangles of a tessellated cylinder cut inside its true surface between their corners, and that gap belongs to the
mesh: the file has the cylinder itself.

**It is not the distance between the STL and the result**, whatever the line in brackets says. A corner may be
moved along the faces it lies in, which costs nothing in distance but counts here: on a part turned about a skew axis
the line says **5 to 57 times more** than OpenCASCADE measures from the same vertices to the file (the `offset` part
turned: 0.0128 mm against 2.2e-4 mm; the turned bracket 2.4e-5 against 4.7e-6), and where a cylinder is cut by another
cylinder or by a tilted plane (the saddle B-spline edges) it can say **0.3 to 0.5 times less** (the `slanted` part:
1.2e-6 mm against 3.3e-6 mm). For an axis-aligned part the two agree (the `offset` part: 5.8e-5 mm both). The
**uncertainty that the STEP file declares** is another number: four times the largest distance of a corner or of an
edge from the surfaces it bounds (never less than 1e-7 in the unit of the file), and a CAD that uses it as its
tolerance (OpenCASCADE does) follows that one.

Example report:

```text
$ solidify info model.stl
File          : model.stl (binary STL)
Triangles     : 1998000
Vertices      : 999002
Bounding box  : 2 x 2 x 2 (in the units of the file)
Surface area  : 12.566314
Volume        : 4.188752
Shells        : 1
Watertight    : yes
Orientation   : consistent
Unit          : not declared by the file

Verdict: valid closed solid.
STEP export: possible.
```

A model that is not closed is repaired when that can be done, and `info` says what
`convert` would do (an open box of 10 triangles, a 20 x 10 x 5 box without one side):

```text
$ solidify info box_open.stl
File          : box_open.stl (binary STL)
Triangles     : 10
Vertices      : 8
Bounding box  : 20 x 10 x 5 (in the units of the file)
Surface area  : 650
Volume        : 833.333333
Shells        : 1
Watertight    : no
Orientation   : consistent
Unit          : not declared by the file

Problems found:
  - 4 boundary edges: the surface has holes and is not watertight
STEP export: not possible as it is:
  - 4 boundary edges: the surface has holes and does not enclose a volume
Repair (done by `convert`, `--no-repair` turns it off):
  - repair: 1 holes closed with 2 triangles
  Afterwards the STEP export is possible.

$ solidify convert box_open.stl
Read box_open.stl: 10 triangles, 1 issue(s), see `solidify info`
warning: repair: 1 holes closed with 2 triangles
Wrote box_open.step: 1 solid(s), 6 faces (6 planar), 12 edges, 8 vertices, 5.7 KB
Deviation: 0 mm at most, 0 mm on average (distance from the vertices of the STL to the result).
Units: millimetres (the file declares no unit; use --unit to change it).

$ solidify convert box_open.stl --no-repair -o refused.step
Read box_open.stl: 10 triangles, 1 issue(s), see `solidify info`
error: this model cannot be exported as a solid yet:
  - 4 boundary edges: the surface has holes and does not enclose a volume
```

A 3MF says its unit, and `--unit` against it prints a warning (a 3MF made with the
project's script `scripts/make_3mf.py`, in inches):

```text
$ solidify convert box.3mf
Read box.3mf: 12 triangles, closed solid
Wrote box.step: 1 solid(s), 6 faces (6 planar), 12 edges, 8 vertices, 5.8 KB
Deviation: 0 in at most, 0 in on average (distance from the vertices of the 3MF to the result).
Units: inches (declared by the file; use --unit to change it).

$ solidify convert box.3mf --unit mm -o box_mm.step
warning: --unit mm overrides the unit the file declares (inches)
...
Units: millimetres (chosen with --unit).
```

Exit codes: `0` success, `1` the command failed, `2` wrong usage. A closed pipe (`solidify info model.stl | head -1`)
ends quietly instead of panicking, and a write error of the standard output (`> /dev/full`) is reported with exit
code 1; `--help` and `-h` work after `convert` and `info` too; an error of reading names the file; the options and
the paths that cannot work are refused **before** the conversion (`--out-dir` or `--report-dir` that names a
file, a `--report` in a folder that does not exist, a file name that no file system takes). **Not accepted**
(known, minor): `--unit=mm` (write `--unit mm`), `--` (a file whose name starts with a dash), and the shorthand
`solidify --unit mm model.stl` with an option before the file (the shorthand takes the file first).

## Input formats

The format is told by the extension of the file (`.stl`, `.3mf`, `.obj`, `.ply`, in any case); an STL
is also told apart as binary or ASCII by its size, not by its first word. Every format ends in
the same mesh, so the check, the repair, the recognition of shapes and the STEP file are the
same for all of them. The numbers are never scaled.

| | STL | 3MF | OBJ | PLY |
|---|---|---|---|---|
| What it is | Triangles, binary or ASCII | A ZIP package of XML parts (the 3D printing format) | Wavefront text: vertices and faces | What scanners and mesh tools write: ASCII or binary |
| Unit | None: you say which (millimetres if you do not) | Declared by the file; it preselects the unit | None: you say which | None: you say which |
| Faces | Triangles | Triangles | Triangles, quads and polygons (cut into triangles) | Triangles and polygons (cut into triangles) |
| Objects | One mesh | **One object** per file | **One object** per file | No objects: pieces that are not connected are shells, as in an STL |
| Damaged models | Repaired | Repaired | Repaired | Repaired |

- **3MF.** The model is found through the package's relationships, and the items of the `<build>`
  are followed with their components and transforms (a mirror turns the triangles round); the
  files that slicers such as Bambu Studio and OrcaSlicer write, a root model that points with the
  production extension (`p:path`) into `3D/Objects/object_1.model`, are read. Colours, materials,
  textures, names and thumbnails are ignored. **What a slicer says is not the shape is left out, and a notice says how
  many** (since 2026-11-16, [the audit](3mf-audit.md)): supports and surfaces, the **modifiers, support blockers and
  enforcers** (a part of a Bambu Studio or OrcaSlicer object, a volume of a PrusaSlicer object) and the items that the
  slicer marks **not printable** (`printable="0"`: kept on the plate, not printed), with a line `warning: objects that are not part of
  the model (supports, surfaces, helpers) were left out: 1` before the `Wrote` line. Before this a PrusaSlicer modifier that
  stuck out of the part became part of the solid, with no word (a part of 6 mm came out 12 mm). **Refused**, with the
  reason: a **negative volume** (a cut that the slicer makes only when it slices: "this 3MF file uses negative volumes ...
  which is not supported yet"); a file that
  places several objects (merging them is not supported yet, and must never happen silently: the
  number found is said, and one item with three components counts as three; two copies of an object, two instances, one
  mesh used by two components and an object of several normal parts are several objects too); a package that
  requires an extension that would change the solid (beam lattice, slices, boolean operations,
  displacement, volumetric data, encryption), parts in different units, and anything that is not
  a valid package. Units: micron, millimetre, centimetre, metre, inch and foot. The reader is
  written for hostile files: every size and offset is checked, an entry may not inflate beyond
  what the directory says (nor beyond 4 GiB), checksums are verified and a DOCTYPE is refused; the events of the XML
  (a tag, a text, a comment) are counted over all the parts and a package stops at **250 million** of them ("more than
  250000000 tags, texts and comments: too many for Solidify": a 1 MB package that inflates to 1 GiB of `<a/>` is refused
  after about 25 s in a release build, where it used to be read to the end), and the namespaces of the model are read
  in linear time (40,000 `xmlns:` declarations took 19 s in a debug build). **Not done:** the attributes of the XML are
  not unescaped, so `id="&#49;"` is refused ("`&#49;` is not an index").
- **OBJ.** Only `v` (a vertex; a weight or an `r g b` colour after it is read past), `f` (a
  face of three or more corners, written `v`, `v/vt`, `v//vn` or `v/vt/vn`; a negative index
  counts back from the last vertex so far; a statement may go on over several lines with a
  backslash) and `o` (an object) are read; `g`, `s`, `usemtl`, `mtllib`, `vn`, `vt`, `l` and
  `p` are skipped, so colours, materials and normals are ignored. Equal positions become one
  vertex however many `v` lines repeat them. A quad or a polygon is cut into triangles by
  clipping ears in its own plane, so a concave face is cut correctly and no corner is dropped;
  a convex quad is cut along its shorter diagonal. **Refused**: a free-form surface (`surf`),
  a file with faces in more than one object (`o`; what comes before the first `o` counts as one,
  groups `g` are not objects), a vertex index of 0 or beyond what is defined, a number that is
  not finite, a face with fewer than three or more than 1000 corners (each with its line number),
  and a file with zero bytes in its first 4 KiB (a compiled `.obj`). The numbers of an OBJ are read as `f32`
  (the format is on hold and was left as it was; an ASCII STL, a PLY and a 3MF are read as `f64` and a part far from its origin is
  centred, see [Text files with few digits](#text-files-with-few-digits)): a coordinate of 500000.123 is written to the STEP
  file as 500000.13, a grid of about 0.03 at that size, so a part far from the origin loses what `f32` cannot hold.
- **PLY.** The header says the `format` (ASCII, binary little-endian or binary big-endian), the
  elements and their properties, in the eight number types and their `int8` to `float64` names (lines
  may end in LF, CR LF or a bare CR). The `x`, `y` and `z` of the `vertex` element (any number type; the numbers of a text file and the `double`s of a binary one
  are read as `f64` and a part far from its origin is centred before they are rounded to `f32`; the `float`s of a binary file are
  final) and the `vertex_indices` (or `vertex_index`) list of the `face` element
  are read; every other property, list and element (normals, colours, confidence, texture coordinates,
  edges, materials) is stepped over exactly. Polygons are cut into triangles like those of an OBJ and
  equal positions become one vertex. A PLY has no objects and declares no unit, so nothing is refused
  for being several. **Refused by name:** a file with vertices and no faces (a point cloud is not a
  mesh) and the `tristrips` element of some old files (ignoring it would leave out the geometry);
  every mistake is reported where it is, as a line in a text file or a byte offset in a binary one (a
  bad number, a vertex that does not exist, a face with fewer than three or more than 1000 corners, a
  file that ends in the middle of a face).
- **STL.** Binary and ASCII. A binary file is known by its size even when its header starts with `solid`, and an
  ASCII file by `facet` or `endsolid` in the first line and the 4,096 bytes after it, so a solid with a very long name
  is still ASCII (it used to be refused as a truncated binary file whose count was made of the letters of the name).
  The lines of an ASCII file may end in LF, CR LF or a bare CR. **A text file saved as UTF-16 is refused by name**
  ("the file is text saved as UTF-16, which Solidify does not read: save it again as ASCII or UTF-8"). **A binary file
  whose header says 0 triangles, or fewer than the file holds** (a writer that streams the triangles does not know
  their number when it writes the header) is read by its size when the bytes after the declared triangles are whole
  triangles and not only zeros, and a notice says so: "the header declares 0 triangles but the file holds 12: all 12
  were read" (one new text, in the 17 languages, machine-made). Bytes that are not a whole triangle are still ignored
  with their notice, and a file that is only zeros after its header is still refused as having no triangles. The
  rule is a heuristic: a trailer of exactly a whole number of triangles of non-zero bytes would be read as triangles,
  with the notice.

A text file (ASCII STL, OBJ, PLY) written with few digits is read with a tolerance that follows
them: see [Text files with few digits](#text-files-with-few-digits).

**Verified:** with files written by the project's own scripts (`scripts/make_3mf.py`,
`scripts/make_obj.py` and `scripts/make_ply.py`, which write an STL as a 3MF, an OBJ or a PLY in many
variants, and `scripts/make_3mf_slicers.py`, which writes 14 packages in the layouts of the slicers), converted and compared in
OpenCASCADE: all valid, with the bounding box, volume and area of the STL. **One real file from a slicer has been tried**: the
Bambu Studio 3MF of the maintainer (`samples/real-world/model-b.3mf`; it was refused on 2026-11-14 for the void it
holds and converts now, 4 solids and a void); what is said above about PrusaSlicer, Cura and the parts of Bambu Studio and
OrcaSlicer other than a normal part was written from the programs' sources and documentation, and the real files that would settle
it are listed in [the audit](3mf-audit.md#real-files-that-would-settle-it). **No file from a scanner, a CAD program or a mesh program
has been tried yet**, and none of the three has been opened in Fusion through 3MF, OBJ or PLY.

## Converting several models

The command line and the window use one engine (`solidify-core::batch`, designed in
[the batch design note](batch-design.md)): the models are found, named, converted on a few
threads within a memory budget, and a table says what happened to each. Every model is converted
**on its own**, with its own repair, its own unit and its own result; one that fails does not stop
the others.

**Command line.** Several files, a folder or a pattern make a batch; one file with no batch
option is the single conversion it always was, with its own `-o` and messages.

```text
solidify convert a.stl b.3mf c.obj          several files
solidify convert models/                    a folder (its models, not its subfolders)
solidify convert models/ -r                 ... and the subfolders
solidify convert "scans/*.ply" "parts/**/*.stl"   patterns
solidify models/                            the shorthand takes folders and several files too
```

| Option | Meaning |
|---|---|
| `-r`, `--recursive` | go into the subfolders of the folders |
| `--only stl,3mf,obj,ply` | which formats a folder or a pattern gives (default: all); a file named on its own is always taken |
| `--out-dir DIR` | write the results there (made if missing; with `-r` the subfolders are copied); default: next to each model |
| `-u`, `--unit UNIT` | the unit of the files that declare none (a file that declares its unit keeps it; in a single conversion `--unit` overrides it with a warning) |
| `--overwrite` | replace results that exist |
| `-j`, `--jobs N` | models converted at a time, 1 to 64 (default: the number of cores divided by two, at most 4) |
| `--summary FILE` | also write the results as a `.json` or `.csv` file |
| `-q`, `--quiet` | no line per model while it runs; the table stays |
| `--report-dir DIR`, `--report-csv` | also write the [face report](#inspecting-the-result) of every converted model there, named after its result (`part-stl.report.json`), made from the same faces as its STEP file; `--report FILE` is for a single model |
| `--shapes`, `--planar`, `--triangles`, `--no-repair` | as for a single conversion, for every model |

- **Patterns.** The program expands them when the shell did not (`cmd.exe` and PowerShell never
  do): `*`, `?`, `[abc]`, `[!abc]` and `**` (any depth) work in every part of the path, in any case
  (`*.STL` finds `part.stl`); a name that exists is never taken for a pattern.
- **Names.** `part.stl` gives `part.step`. Two models of one name in one folder (`part.stl` and
  `part.3mf`) give `part-stl.step` and `part-3mf.step`, whatever the order of the arguments; names
  that still collide (two folders flattened into one `--out-dir`) get `-2`, `-3`, compared without
  regard to case. A result that exists is left alone (that model is reported `exists`) unless
  `--overwrite`; names that start with a dot (the `._part.stl` that macOS leaves in archives) are
  skipped, and a model reached twice is converted once.
- **Unit.** The unit the file declares (3MF), else `--unit`, else millimetres. When a file declares a unit and
  `--unit` says another, the declared one wins and the batch **says so for that model**: `--unit mm ignored: the file
  declares inches`, under the table in the *Notices* (`  box.3mf: --unit mm ignored: the file declares inches`) and
  in the `notes` column of the `--summary` file (JSON and CSV; several notes of one model are joined with "; "). The
  window does not say it (a new text in 17 languages would be needed).
- **Exit code.** `0` when every model was converted; `1` when any was refused, damaged, missing or
  not converted because its result exists; `2` for a wrong command line (`-o` or `--report` with
  several models, for instance).
- **Memory.** The workers start the next model only if the estimated peak use of those running
  (8 bytes per byte of an STL, OBJ or PLY, 40 for a zipped 3MF, 13 and 65 with `--report-dir`, plus
  32 MiB each) fits a budget of 2 GiB; a model larger than that is converted alone. The estimate follows the size
  of the file, not the number of triangles, so it is wrong in both directions (measured by the reviewer: a binary PLY is
  47% under-estimated, an ASCII STL 3.6 times over-estimated); known, not fixed.
- **Writing.** A result, a report and a summary are written under a temporary name next to the final one and
  renamed when complete, so a file that is there is never half written. The temporary name is
  `.<the first 24 characters of the name>.<process>-<number>.solidify-tmp` (hidden on Linux and macOS, visible on
  Windows), so two runs that write one name never touch each other's file. A run that is killed leaves its file; the
  first write of a process into a folder removes the files of exactly that form, regular files (not a folder, not a
  link), that are **more than 24 hours old** (the ones of a run in progress are not). A name that a file system does not
  take fails **before any work** with a sentence: "the file name is 256 bytes long and a file system takes at most
  255: a shorter name is needed" (Windows counts UTF-16 units, Linux and macOS bytes). A model whose name has up to 250
  characters converts; with `--report-dir` the name of the report adds 12, so 243 (tried: 250 and 243 convert, 251
  and 244 are refused). Known, minor: the check that a result does not exist and the rename are two steps, so a file
  created in between is replaced without `--overwrite`; control characters in a name are printed raw in the table and
  the notices; a name that is not valid UTF-8 shows as U+FFFD in the summary and the report.

A batch of five files, one of them refused, one repaired and one a text file written with six
significant digits (see [below](#text-files-with-few-digits)); the file `notes.txt` is not a model
and is not taken from the folder (these outputs were made with the current build):

```text
$ solidify convert models/ --out-dir out --summary summary.json
Converting 4 at a time.
[1/5] models/box.stl: converted, 6 faces (0 loose) -> out/box.step
[2/5] models/box_in.3mf: converted, 6 faces (0 loose) -> out/box_in.step
[3/5] models/two.3mf: refused: this 3MF file holds 2 objects; Solidify converts a single object per file and does not support several yet
[4/5] models/box_open.stl: converted, 6 faces (0 loose) -> out/box_open.step
[5/5] models/tilted-6g.stl: converted, 17 faces (0 loose) -> out/tilted-6g.step

File                  Result     Faces  Loose  Deviation  Time  Reason
models/box.stl        converted      6      0  0 mm       0.0s
models/box_in.3mf     converted      6      0  0 in       0.0s
models/box_open.stl   converted      6      0  0 mm       0.0s
models/tilted-6g.stl  converted     17      0  7.7e-4 mm  0.2s
models/two.3mf        refused        -      -  -          0.0s  this 3MF file holds 2 objects; Solidify converts a single object per file and does not support several yet

Notices:
  models/box_open.stl: repair: 1 holes closed with 2 triangles

Batch: 5 files: 4 converted, 1 refused.
Summary written to summary.json.
```

*Loose* is the number of faces that are a single triangle: what the recognition could not merge
into a flat or curved face, the figure that says how good a conversion is.

**Window.** Dropping several files or a folder (or choosing several in **File > Import...**, or
being opened with several by the file manager) opens a **queue** in place of the drop area, titled
*Models: N*, with a row per model: *waiting*, *converting...*, *Done. Faces: n. Deviation: up to d* (*Done. Faces: n. Voids: m. Deviation: up to d* when the model has cavities),
*Refused: why* or *Not converted: ... already exists*. One file is what it always was; a folder that
holds one model is that model, and a folder takes its models, not those of its subfolders. A file that
is not a model is a refused row. At the top of the card you choose where the results go (next to each
model, or in a folder), the unit of the files that declare none (a file that declares its unit keeps
it) and whether to replace results that exist; **Convert all** runs the queue with a progress bar and
**Cancel** lets the files under way finish. At the end a summary (*Converted: a. Refused: b. Not
converted: c.*), **Show in folder** and **Close**. While a queue runs, dropping files does nothing and
Import, Close model, Exit and the models of Open Recent are greyed (opening one would drop a queue whose files go on
being written). On Linux the desktop entry passes every file (`%F`), so a file
manager's *Open with* can give it several.

**Never seen on a screen.** The queue is tested with real files and laid out in memory in the 17
languages, the two looks and three sizes, but no window was run: the hand test of twelve steps, and what
was not verified (the real file dialogs, several files from Explorer, Finder or a file manager, patterns
typed in `cmd.exe` and PowerShell, names that differ only in case on a case-insensitive disk, the hidden
attribute of Windows), are at the end of [the batch design note](batch-design.md).
**Checked** with OpenCASCADE: `scripts/make_batch.py` converts a mixed folder of about twenty models in the four
formats (units declared by some 3MF files, one name in four formats, a damaged model, a model with two
objects, a file that is no mesh, a result that exists): every converted model is a valid solid of its
size in its unit, the same as converting it alone, with and without reports.

## Inspecting the result

The result can be checked inside the tool, before it is opened in a CAD. What is shown is what is
written: the converter recognises the faces once (`solidify_core::analyse`) and writes the STEP file and
the report from that same analysis, so the numbers are the ones of the file. The design is in
[the inspection design note](inspect-design.md).

**In the window**, a selector at the top left of the 3D view has three entries, with a legend under it:

- **Model**: the preview as it always was.
- **Deviation**: every corner of every triangle coloured by the deviation of its vertex (the number of the
  *Deviation* line, which is how far the vertex was moved or is from its faces, and not always the distance from the
  result: see [Command line](#command-line)), from
  blue (none) through cyan, green and yellow to red; the scale runs from 0 to the 99th percentile of the
  vertices, never less than a hundred-thousandth of the size of the model, so a part as exact as its
  numbers allow is blue all over and the legend says how small the scale is. The legend gives the scale
  in the unit of the result, the largest, the mean and the 95% distances. Only the vertices are measured:
  between them a curve is cut by flat triangles, and that gap is not counted (the same number as the
  *Deviation* line of the result card).
- **Shapes**: every triangle coloured by the kind of face it became (flat face, cylinder, cone, torus,
  sphere, free-form wall) and, in strong red, the triangles that no face took ("not recognised", always
  listed, a zero too), with how many faces there are of each kind.

The **Faces** section of the inspector (shown while a map is on) lists what every face became, grouped by
kind. First come the triangles that no face took, grouped into patches of triangles that touch (or a line
that says that every triangle belongs to a recognised face). A row is a face with its main number (the area
of a flat face, R of a cylinder or a sphere, the half angle of a cone, R and r of a torus, the length of a
free-form wall) and the largest deviation of its vertices. Click a row to select the face: all
its numbers show under it (radius, length, axis, concave or not, area, triangles, largest and mean
deviation) and in the 3D view the face is drawn bright over the rest, dimmed; a second click clears it.
Nothing is picked with the mouse in the view. A group shows at most 200 rows (the largest faces while the
shapes are shown, the worst by deviation while the deviation is shown) and says how many there are. A model
that cannot be exported has no faces to show: the legend says why.

**In the command line**, `--report FILE` on `convert` and on `info` writes the face report for a program to
read: JSON by default, CSV when the name ends in `.csv`. `convert --report` writes the STEP file and the report
from the same faces; `info --report` writes the report without converting (repairing the model first, as
`convert` does) and takes `--unit`, `--shapes`, `--planar`, `--triangles`, `--no-repair` and `--overwrite` only
together with it. The report is never written over the model or the converted file, over another file only
with `--overwrite`, and that is checked before any work. Lengths are in the unit of the conversion. With a
batch, `--report-dir` writes one report per converted model.

```text
$ solidify convert box.stl --report faces.json
Read box.stl: 12 triangles, closed solid
Wrote box.step: 1 solid(s), 6 faces (6 planar), 12 edges, 8 vertices, 5.6 KB
Deviation: 0 mm at most, 0 mm on average (distance from the vertices of the STL to the result).
Units: millimetres (the file declares no unit; use --unit to change it).
Face report: faces.json (JSON, version 1): 6 recognised faces, every triangle belongs to a recognised face.
```

The JSON has `"format": "solidify-face-report"` and a `"version"` (1) that changes only when a key is removed,
renamed or changes meaning; keys and their order are fixed. It holds the `model` (file, unit, triangles,
vertices, mode), the `totals` (faces, triangles, area, and the faces, triangles and area of each kind: `plane`,
`cylinder`, `cone`, `torus`, `sphere`, `free-form`, `leftover`; the edges by kind), the `deviation` of the
vertices (largest, mean, 95th and 99th percentile) and one entry per face in the order of the STEP file (id,
kind, triangles, area, bounds, deviation, edges and the numbers of its surface: normal and offset of a plane;
radius, axis and length of a cylinder; half angle of a cone; the two radii of a torus; the control points of a
free-form wall), and one entry per patch of triangles no face took. The CSV has one row per face and per patch
with a fixed header. The full format is in [the design note](inspect-design.md#the-format-version-1).

**What the numbers of a report are** (each tried on the bracket, the domed pin and a cube with the current build):

- `area` and `bounds` of a face are those of **its triangles**, not of the STEP face: the facets of a cylinder cut
  inside it. Per face the area differs from OpenCASCADE's area of the STEP face by up to 4e-4 on the bracket (about 1% on
  tiny faces of a `--planar` file, as reported by the reviewer); added up over all the faces it is the area of the
  mesh (to 1e-9, as reported), and 9e-6 from OpenCASCADE's on the bracket and 1.2e-4 on the domed pin.
- `model.triangles` leaves out the degenerate triangles that were dropped: the domed pin has 13,954 in the report and
  13,963 in the file (the `Read` line of the command line says 13,963).
- `totals.faces` counts the recognised faces **and** the triangles that no face took; `faces` lists the recognised
  faces only. `totals.kinds.leftover.faces` counts triangles, while `totals.patches` counts the patches (groups of
  such triangles that touch). With `--triangles` nothing is recognised: `faces` is empty, `totals.faces` is the number
  of triangles (3,568 for the bracket) and there is one patch per connected group (1 for the bracket, 2 for the pin of
  two solids).
- `deviation` is the number of the *Deviation* line, see [Command line](usage.md#command-line): measured to the
  surfaces as if unbounded, not to the B-spline edges, and the 99th percentile never exceeds the maximum (it could by
  1e-8 before).
- The STEP header holds the file name and the time, so two conversions of one model differ in `FILE_NAME`: they are
  byte for byte equal only after `DATA;`.

**Never seen on a screen.** The maps, the legend, the highlight of a face (a second OpenGL shader, kept apart
so that a failure leaves *Model* working) and the faces list were tested as data and laid out in memory in the
17 languages, but no window was run on any system. The report and the analysis are tested (counts and deviation
equal the export for eleven parts in four modes, every triangle has an owner, the report parsed back by a
strict reader) and were measured on a sphere of about 200,000 triangles: 1.4 s and 66 MB for the analysis.
If a driver refuses one of the two OpenGL programs, the preview (or the legend of the maps) says why in the driver's
words, **cut to 300 characters** (the start and the end of a longer text, joined by dots: the first lines hold the
error), so that a page of log does not run off the stage. Both programs compile, link and draw on Mesa's software
renderer (`scripts/check_shaders.py`, no display: 80 checks); no real GPU or driver was tried.

## Text files with few digits

The coordinates of a binary STL are `f32` numbers and nothing says they were ever rounded further. A text
file (an ASCII STL, an OBJ, a PLY) may be: a program that prints with `%g` or C++'s default stream writes six
significant digits, one that prints `%.4f` four decimals, and a vertex then lies off the surface of the part
by up to half of the last digit. For a flat face that is not square to the axes that is far more than the
rounding of an `f32`, the corners of the face are no longer coplanar, and a bracket came out as hundreds of
flat triangles instead of its 17 faces.

The digits are in the file, so the readers count them (`precision.rs`) and the mesh carries the step the
numbers were rounded to. The solid is then recognised twice, once with the tolerance of an `f32` and once with
one that follows the step (twice the step, never more than a thousandth of the size of the model). Both are
built, and the second is kept only when what it builds is **at most 80% of the faces of the first and no vertex lies
farther from its faces than that tolerance** (it is judged on the faces built, not on the number of regions found,
which gave worse results than none on some meshes), so a design drawn on a grid keeps the finer tolerance and a mesh
that the coarse tolerance would spoil is built as if the digits were not known. Text files with seven digits or more have no
digits to count, and a binary file whose numbers were all rounded to a decimal step (the model A: a micrometre) is read like one with few
digits ([the lattice](how-it-works.md#binary-files-rounded-to-a-decimal-step-the-lattice)). How it works is in
[How text files with few digits are read](how-it-works.md#how-text-files-with-few-digits-are-read).

**A part far from the origin.** A text file (an ASCII STL, a PLY, a 3MF; not an OBJ) is read from its numbers as `f64`, and a part
that sits far from its origin is centred before the numbers are rounded to `f32` and moved back afterwards, so that the same part
gives the same faces wherever it sits (a rounded box written as text: 26 faces at the origin and at (600, -250, 15), 8,510 the old
way). A binary STL has no digits to read back: it is not touched, and a turned test part still falls apart at 1,000 mm (2,001
and 2,039 faces for the dome and the rounded box of the tests, tried on 2026-11-16). With seven digits or fewer the result is a
toss-up. See [How it works](how-it-works.md#where-a-part-sits-text-files-are-read-about-a-centre) and
[the audit](3mf-audit.md#4-the-position-of-a-text-file).

Example (the tilted bracket of `scripts/make_parts.py`, 3,568 triangles, as a binary STL and as an ASCII STL
written with `%g`): both give the same 17 faces, 7 planar and 10 cylindrical; the deviation reported is
2.4e-5 mm at most for the binary file and 7.7e-4 mm for the text one, which is the rounding of its numbers.

**Where it stops.** Faces of the four parts below, written from their binary STL with different formats and converted
with the current build (the reference is the binary file):

| Written with | bracket | combo | shaft | rounded_box |
|---|---|---|---|---|
| a binary file, 7 or more significant digits, 5 or more decimals | 17 | 29 | 10 | 26 |
| **6 significant digits (`%g`) or 4 decimals (`%.4f`)**: the case the logic is for | 17 | 29 | 10 | 26 |
| 5 significant digits (`%.4e`) | 48 | 10,482 | 10 | 9,042 |
| 4 significant digits (`%.3e`) | 157 | 8,825 | 706 | 8,825 |
| 3 decimals (`%.3f`) | 17 | 10,505 | 720 | 9,014 |

It works from six significant digits or four decimals; below that only the axis-aligned bracket and shaft come out
right, and the rest is as many flat faces as without the digits. A text file with few digits costs about 29% more time on a 204,000-triangle file (both looks are
built; measured by the reviewer, not repeated), and a binary file costs nothing.

**Limits.** A file rounded more coarsely than the cap (a step above half of a thousandth of the size of the
model) stays flat triangles; a mesh with noise, such as a scan, has no exact surface to recover and is out of
scope; and it was **checked only with files made by the project's scripts** (`%g` and four decimals, from the
bracket, the combo, the shaft, the squircle and the tab, and a tilted cube with five digits in a test), none
from a real program.

## Languages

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
  `crates/solidify-gui/src/i18n/langs/`, one small file per language.
- Details that come from the file or from the system are shown as they are, after
  the translated sentence that introduces them: why an STL file is not valid, the
  message of the OpenGL driver, the error text of Windows. The standard Windows
  dialogs (open and save) use the language of Windows; only their title and the
  name of the file type follow the window.
- Numbers keep a decimal point in every language.
- A file name with Chinese or Japanese letters is drawn with empty boxes: the
  window embeds only the characters its own texts need (see [Fonts in the window](../README.md#fonts-in-the-window)).

## Reporting a problem or sending feedback

**Help > Report a problem...** and **Help > Send a request or feedback...** open the same card, with the kind
of report already chosen. Design, privacy rules and hand test: [the design note](feedback-design.md). **The card was
never seen on a screen, on any system, and nothing of GitHub was tried** (the repository is private, see below): it is
laid out in memory in the 17 languages and tested without a display.

**The program does no networking**: no HTTP client, no telemetry, no identifier, nothing sent on its own. It writes a
report and opens your browser on the project's GitHub *new issue* page with the text in the address, and you press
**Submit** there. **But the text is in the address, so GitHub receives it as soon as the page opens, even if you never
press Submit** (the browser also keeps the address in its history, and on Linux the address is in the process list while
the browser starts). The card says so. **To keep a report private until you decide, use Copy report** and paste it
yourself.

**The card.** It floats over the window; Escape or its Close button closes it, and a dropped file is ignored while it
is open.

- **The kind**: *Problem with a model*, *Request for a feature* or *Other feedback*. The Help entries only choose which
  is selected first.
- **The text**, in any language, at most 6,000 characters (a line says when you reach it); **Clear text** empties it. What you
  typed is kept until the program ends, also after you close the card or open the issue page (a person who has to sign in
  opens it again). It is the first text field of the window: a Japanese or Chinese character that the embedded fonts do not
  have is drawn as an empty box here, and the card says so; the report keeps the text as you typed it.
- **For a problem**: the *input file type* (STL, 3MF, OBJ, PLY, or *Other / not sure*; it follows the model that is open, and says
  *Other / not sure* when none is), the *output file type* (STEP, *None (before converting)* or *Other / not sure*), the
  *operating system* (the program looks it up once and fills it in; you may edit or empty it) and the *Solidify version* with
  the commit it was built from (`0.1.0 (ab12cd3)`, `-dirty` when the build had uncommitted changes, just `0.1.0` when the commit
  is not known, for example a build from a tarball).
- **Attach, if you want**: *the model* and *the result* (the STEP file of the last conversion of that model). **Both ticks
  are off every time the card opens and are never remembered.** *Choose a file...* attaches a model that is not the open one
  (the dialog has only the filters of the four formats). A file is copied as it is: it may hold names and notes that the program
  that made it wrote, and **an issue on GitHub is public: anyone can download what you attach**.
- **Add technical details** (on by default): the settings (surfaces, unit, language, display scale), the numbers of the open
  model and of the last result, the notices and the reasons it cannot be exported, the window system and the graphics driver.
  Everything is in the preview.
- **A request or other feedback** has the same card without the file types, the technical details and the attachments (the
  operating system line stays) and no *Save bundle...*.
- **Preview** shows everything that would leave the computer (the title, the text, the size of the address and what the zip
  would hold); **Copy report** puts the title, a blank line and the text on the clipboard (the program never reads the
  clipboard); **Save bundle...** writes the zip (only for a problem, with some text and a tick on a file); **Open the issue
  page** is the main button. All of them need some text first.

**What is in the report, and what never is.** The report is in English whatever the language of the window. It starts with a small
block (`solidify-report`, collapsed on GitHub) that the collection script reads: the kind, the file types, the system, the version
and what is attached; then what you wrote, the details, the technical details and what you chose to attach. **No file path, no
user name, no home folder, no machine name and no file name is written**: the report is built from counts and kinds, the
words that a reader quotes from a file in an error (`invalid number ...`) are left out, and a last gate replaces whatever still looks
like a path, in the operating system line too, by `<path>`. Your own text is not changed, but a line warns you when it seems to hold a
path or an e-mail address. The program reads neither the clipboard, nor the host name, nor the user name; on Windows it asks
the registry for four values (the product name and the build number, never the whole key), on Linux it reads two files and starts
nothing, on macOS it runs `sw_vers` and `sysctl`.

**The address has a limit of 4,500 bytes.** A typical report (1.5 to 3.3 KB) fits. A longer one, which means a description of
more than about 2,500 characters, is cut in the address: the technical details go first, then the end of the text; the preview
shows where, a line says that the report was cut, and **the whole report is copied to the clipboard when you press the button**:
on the GitHub page, click in the text box, select all and paste. The limit is that low because a reviewer measured GitHub with
a visitor who was signed out: the text survives a sign-in only up to about 5,700 bytes (8 KB is the limit of the address itself),
a Chinese or Japanese text, which an address makes much longer, fails near 4,800. **If GitHub asks you to sign in, press the button
again afterwards** (the text stays in the box). What a signed-in visitor gets was not measured.

**The repository is private for now**, so the issue page answers *404* for everybody but the maintainer until it is made public.
You need a GitHub account to submit.

**The bundle.** *Save bundle...* asks where to save `solidify-report-YYYYMMDD-HHMMSS.zip` (the time is UTC; the card shows the
sizes first and the real size of the zip after). It holds `report.md` (exactly the preview) and, only if ticked, `model.<ext>` and
`result.step` (`.stp` if that is what the result was saved as; the model keeps its own extension, `bin` when it has none that is short and plain):
the original file name is never written. The zip is never written over the model or the result; a file over
128 MB is not offered; where there is no save dialog (Linux without a portal and without `zenity`) the zip goes next to the model,
never over a file, and a note says so. **GitHub accepts a `.zip` of up to 25 MB as an attachment and, by its documentation,
not an `.stl`, `.step`, `.3mf`, `.obj` or `.ply`** (read in its documentation by a reviewer; no attachment was tried): that is why the files
go in a zip. The card warns when the zip is over 25 MB; drag the zip into the text box of the issue on GitHub.

**How the reports are read** by the maintainer: [Building from source](building.md#collecting-the-reports-feedback) describes
`scripts/collect_feedback.py`.

**Known limits.** The Japanese and Chinese beyond the embedded subsets are boxes in the text field (see above); the *Choose a
file...* dialog has only the filters of the four formats; a build from a tarball unpacked at the root of another repository reports
that repository's commit in its version line; the translations of the card (61 texts) are machine-made.

## What can be exported

The model must be a **closed surface**. Solidify checks it right after reading and:

- **fixes**, with a note: a model whose normals all point inwards (it is turned
  around) and triangles that collapsed to a line (they are left out);
- **repairs**, with a note for each kind: cracks between faces (corners a hair apart are
  merged), triangles with no area (also the caps that close a T-junction: three corners on a line, the triangle
  across is cut at the middle corner and the cap goes, with nothing moved), repeated triangles, triangles that face the wrong way, holes
  (closed with triangles between their own corners: no vertex is added and no dimension changes)
  and closed pieces that face inwards and lie in no solid (flipped parts: they are turned around; a cavity is no
  flipped part, see below). The tolerance is relative to the size of the model, and
  the way it works, and its limits, are in [How a mesh is repaired](how-it-works.md#how-a-mesh-is-repaired).
  In the command line `convert` repairs and says what it did, `--no-repair` turns it off and
  `info` says what the repair would do and whether the model can be exported afterwards; in the
  window the repair is done after reading and its notices are among those of the model, in the
  17 languages;
- **writes hollow parts as solids with cavities**: a closed piece that faces inwards inside a piece that faces outwards
  is how a slicer or a CAD program writes a cavity, and it becomes a void of that solid (STEP `BREP_WITH_VOIDS`); a
  solid that lies inside a cavity is one more solid. See below;
- **refuses**, listing the reasons and writing nothing, what the repair could not fix: edges
  shared by more than two triangles, holes of more than 256
  corners, shells that enclose no volume, a hole made of three corners on a
  line (a cap that is missing), and a cavity that touches, crosses or overlaps another shell of its solid (and any of the
  faults above when `--no-repair` is given, with a closed piece that faces inwards and lies in no solid).

Any combination of the faults is repaired (a repeated triangle used to hide the corners of a crack,
so a model with both stayed open). The repair was checked in OpenCASCADE on five CAD-like parts damaged
six ways and on seven parts damaged in every way and written with few digits; it was not opened in
Fusion, and the maintainer's own damaged files were not tried.

**Hollow parts (cavities).** Two of the seven real models of [`samples/real-world/`](../samples/real-world/README.md) were
refused until 2026-11-16 for this reason and are converted now: `model-c.stl` (3 solids and a void) and
`model-b.3mf` (4 solids and a void). The rule is the one a slicer applies (it fills where the closed
pieces around a point add up to something positive): a piece that faces outwards is a solid, a piece that faces inwards
inside a solid is a cavity of it, and a piece inside a cavity is a solid of its own. Where the file is ambiguous the way
the pieces face decides, so three nested pieces that all face outwards stay three solids that overlap, as before ([how it
is decided and the eight ways to face a wall, a cavity and a ball](how-it-works.md#how-hollow-parts-are-written)). A cube
of 10 with a cube of 4 inside it that faces inwards:

```text
$ solidify convert hollow.stl
Read hollow.stl: 24 triangles, closed solid
Wrote hollow.step: 1 solid(s) and 1 void(s), 12 faces (12 planar), 24 edges, 16 vertices, 8.2 KB
Deviation: 0 mm at most, 0 mm on average (distance from the vertices of the STL to the result).
Units: millimetres (the file declares no unit; use --unit to change it).
```

(the 12 faces are the 6 of the wall and the 6 of the cavity; the words about the void appear only when there is one: `info` says
`Solids        : 1 and 1 void(s)`, the card of the result in the window "Solids: 4. Voids: 1.", a row of the queue "Done. Faces: 6.
Voids: 2. Deviation: up to 0 mm." and the report of the Help menu ", voids N"; the window was never seen on a screen). A cavity that touches the wall, pokes through it or overlaps another cavity needs a boolean operation and is
refused with the reason:

```text
error: this model cannot be exported as a solid yet:
  - a cavity (12 triangles) crosses the surface of a solid (12 triangles): it is open to the outside, which needs a boolean operation, and that is not supported
```

A closed piece that faces inwards and lies in no solid is a flipped part: the repair turns it around (`warning: repair: 12
triangles turned around to face outwards`), and with `--no-repair` it is refused (`1 of 2 shells face inwards but are not a
cavity of any solid (they lie inside no solid): flipped parts are not supported`). **Checked** in OpenCASCADE and by the
independent reader of the tests; **not verified in Fusion** (whether it opens a solid with a void as one body with a
cavity): a kit of test files was handed to the maintainer and his answer is awaited.

An existing output file is never replaced unless you ask (`--overwrite`, or
*Replace* in the window), the input file is never overwritten, and the result is
written to a temporary file and renamed when complete, so a failure leaves no
half-written file behind.

## The window on Linux and macOS

The window is built for both, and the command line has no platform-specific code. **The window
has never been run on a Linux or macOS desktop**: the server it was written on has no display
and no Mac. What follows is what the code does, read from it and tested without a display (the
window is laid out in memory and its portable rules are unit tests). The hand tests that are
still to do, with what to expect and what to send back, are in the
[Linux study](linux-port-study.md) and the [macOS study](macos-port-study.md); how to build and
pack each is in [Building from source](building.md).

**Linux** (X11 or Wayland; the program opens the libraries of X11, Wayland, OpenGL and D-Bus at
run time, so none is needed to build it):

- It needs a graphics driver with OpenGL 3.3 (Mesa will do), an X11 or a Wayland session,
  `xdg-desktop-portal` with a back end for the desktop or `zenity` for the dialogs, and
  `xdg-utils`; the tarball is made on an old glibc (2.28) so that it runs on newer ones.
- **File drop works on X11 only** (`winit` 0.30 has none on its Wayland back end), so in a
  session that has both the window opens on X11 under Wayland; `SOLIDIFY_BACKEND=wayland` or `x11`
  forces the other choice. What XWayland costs on a scaled desktop has not been seen.
- If the window cannot be opened (no multisampled visual, no OpenGL 3.3 context, no driver) the
  program starts itself again with gentler settings, up to five starts: no multisampling
  (`SOLIDIFY_GL=1`), native Wayland when the window had been sent to XWayland, and Mesa's software renderer (`SOLIDIFY_GL=2`, which
  sets `LIBGL_ALWAYS_SOFTWARE=1`); the same variables can be set by hand. After that the console
  says what is missing. `eframe` 0.35 does not return an error when no OpenGL configuration is listed on EGL
  (native Wayland) or on WGL (Windows): it panics. The window now catches that panic and treats it as an OpenGL
  failure, with the same restarts; any other panic ends the program as before (exit code 101). Read in `eframe` and
  `glutin`, with the panic of a stand-in for the library tested; the panic of a real driver was not seen.
- The dialogs run on a thread of their own, so a desktop that pings the window does not offer to
  kill it. Without a portal and without `zenity` there is no dialog: the window says so in a
  note, and Convert writes the STEP file next to the model (never over an existing file).
  File names in capitals (`PART.STL`) are offered by the dialogs too (the GTK filter is believed to be case-sensitive; not seen).
- **PC mode** follows the desktop (see Menus and settings); **Show in folder** selects the file;
  the settings are in `$XDG_CONFIG_HOME/solidify` or `~/.config/solidify`.
- The icon, the id `solidify` and the menu entry come from `solidify.desktop` (the tarball's
  `install.sh` puts them under `~/.local/share` for the current user, and `--remove` takes them
  away again); GNOME's Wayland gets a title bar the program draws itself.

**macOS** (macOS 11 or later, Apple silicon and Intel in one program):

- The window is an application bundle, `Solidify.app`, in a zip. **It is signed ad hoc and not
  notarised** (the project has no Apple Developer account), so a copy that was downloaded is
  stopped once by Gatekeeper: open System Settings > Privacy & Security and press **Open
  Anyway**, or run `xattr -dr com.apple.quarantine Solidify.app` in a terminal (the `README.txt`
  in the zip says so). A copy built on your own Mac is not stopped.
- Double-clicking a model in Finder, "Open With", dropping a file on the Dock icon and
  `open -a Solidify model.stl` hand the file over as an Apple event, which `winit` ignores; a small
  handler in `macos.rs` takes it. This is the least certain part of the port and has never run
  (`SOLIDIFY_NO_OPEN_EVENTS=1` keeps the handler from being installed). The bundle offers Solidify
  in "Open With" for STL, 3MF, OBJ and PLY files without taking the files over.
- **Cmd+O** (Import), **Cmd+W** (close the window) and **Cmd+M** (minimise) are added to the
  menus the window draws; **Show in folder** is called **Reveal in Finder**, in all 17 languages.
- If a Mac cannot give the window the 4x multisampling it asks for (a virtual machine without 3D
  acceleration, perhaps) the program starts again without it (`SOLIDIFY_GL=1`).
- The command line is not in the bundle: it is `bin/solidify` next to it in the zip.

| Variable | Effect |
|---|---|
| `SOLIDIFY_BACKEND` | `wayland` or `x11`: the window system of a Linux session that has both |
| `SOLIDIFY_GL` | `1`: no multisampling; `2`: Mesa's software renderer (Linux). Set by the program when it starts itself again |
| `SOLIDIFY_NO_OPEN_EVENTS` | `1`: do not install the handler of the documents that Finder and the Dock hand over (macOS) |
