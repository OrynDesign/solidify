# Usage

Part of the [Solidify documentation](../README.md#documentation). What has been tried on which system is on the
[status page](status.md); the window has been run on Windows 11 and on Ubuntu 24.04 (a remote desktop session), never on a Mac.

## Graphical interface

1. Start `solidify-gui.exe` (or drag a model onto the executable's icon). The first time the window is dark and in
   English; after that it comes back as you left it. **Settings** changes the look, the language, how faces are made and
   the colour of the model ([Menus and settings](#menus-and-settings), [Languages](#languages)).
2. **Open a model:** drop an `.stl`, `.3mf`, `.obj` or `.ply` file on the window, click the drop card, use
   **File > Import...** or pick one of the last eight in **File > Open Recent**. Anything else is refused with a note
   that names the formats the window reads. **Several files, or a folder, open a queue**:
   [Converting several models](#converting-several-models). See [Input formats](#input-formats).
3. The model appears in the **3D preview**; the **inspector** floats at the right. It says first whether the model can be
   exported (and, if not, why), then lists its measurements and what the check found. A model that was not a closed solid
   is repaired right after it is read and the notices say what was done ("Repair: holes closed: 1. Triangles added: 2.");
   see [What can be exported](#what-can-be-exported).
4. **Output**, at the foot of the inspector: the format (STEP) and the **units** of the numbers of the model
   (micrometres, millimetres, centimetres, metres, inches or feet; millimetres by default). An STL, OBJ or PLY has no
   unit. A 3MF declares one: the window chooses it, even over what you had chosen, and says so; choosing a unit by hand
   makes it yours again. The numbers are never scaled, the unit only tells the CAD tool how to read them. The **?** next
   to *OUTPUT* explains the format, the units and the Convert button.
5. Press **Convert**: a save dialog asks for the folder and the name of the STEP file (it starts next to the model, later
   in the folder you used last; the system asks before an existing file is replaced). The result (saved, or why not, how
   many faces are flat ones made of several triangles) appears above the button. **File > Show in folder** opens the
   folder with the STEP file selected.
6. To look at the result before opening it in your CAD use the selector at the top left of the 3D view (**Model**,
   **Deviation**, **Shapes**) and the **Faces** list: [Inspecting the result](#inspecting-the-result).

**If the window does not open** (Windows). A remote desktop or a virtual machine whose OpenGL is 1.1 has no pixel format
with the depth buffer and the 4x multisampling the window asks for. The program then starts itself once more without
multisampling (`SOLIDIFY_GL=1`); if that fails too, a message box says what happened and what to try (OpenGL 3.3, the PC
itself instead of a remote desktop, the graphics driver; `solidify.exe` needs none of it). The second start and the box
were tested only as rules, not with a real failing driver. For the first run use `cargo run -p solidify-gui`: a debug
build keeps a console where start-up errors are printed.

### Menus and settings

Drop-down menus in the manner of macOS: an entry with options of its own shows an arrow and opens a submenu, the current
option has a check mark, an action that cannot be used now is greyed.

```text
File       Import...                         opens the file dialog, like the drop card
           Open Recent >   bracket.stl       the last 8 models, the newest first (the whole path shows on hover)
                           ...
                           ----------
                           Clear menu
           ----------
           Export as STEP...                 the Convert button
           Show in folder                    the saved STEP file, else the loaded model
           ----------
           Close model                       back to the drop card
           Exit
Settings   Theme >         Dark mode
                           Light mode
                           PC mode           follow the computer's setting (also while running)
           Language >      English, Italiano, ... 日本語
           Model colour >  [#] Choose a colour...   a swatch of the colour in use; opens a card
                           Reset to default colour  greyed while the model has the colour of the look
           ----------
           Reset settings...                 after a question (a card of the window): back to the defaults
Help       Report a problem...               a card that prepares a report
           Send a request or feedback...     the same card, for a request or a comment
           ----------
           About Solidify...                 a card: version, copyright, the licence
```

- **Open Recent** lists models newest first, by **whole path** (a path given on the command line is stored with the
  current folder in front). A model whose file has been moved stays in the list, greyed. While a conversion or a queue is
  writing, the models are greyed too.
- **Show in folder** opens the file manager with the file selected: Explorer on Windows (forward slashes from the command
  line are turned into backslashes, because Explorer selects nothing for them); on macOS the entry is **Reveal in
  Finder**; on Linux the file manager is asked through D-Bus and, when that fails, the folder is opened with `xdg-open`.
- **Close model** also stops reading a model still being read. While a STEP file is being written **Import**, **Open
  Recent**, **Export**, **Close model** and **Exit** are greyed, the drop card opens no dialog and a dropped file is
  ignored. A result is written under a temporary name and renamed when complete, so it is never half written. **Closing
  the window anyway** tells a queue to start no new file, gives the files under way **at most 3 seconds**, and removes the
  temporary files of the writes that did not end.
- **PC mode** follows the light or dark setting of the computer, also while the program runs. On Linux the program asks
  the desktop every three seconds; when the desktop answers "no preference" the name of the GTK theme decides (a name with
  "dark" in it gives a dark window); MATE, Cinnamon and XFCE are not covered and stay light.
- **Model colour** changes the colour of the model in the 3D preview. **Choose a colour...** opens a small card that is
  **not modal**: the model stays in view and **changes live**. It has a colour square, a bar of hues, a field for the hex
  value (`#RRGGBB`; `RRGGBB` and `#RGB` are read too; it turns red while the text is no colour) and the R, G and B fields.
  There is no OK and no Cancel: **Reset to default colour** is the way back; **Close**, **Escape** or the entry again
  closes the card. The colour is that of a face that looks at the light; the others are darker, down to 30%. **Only the
  Model view uses it**: *Deviation* and *Shapes* keep their colours, and **surfaces seen from behind stay orange** whatever
  you choose (a model chosen orange loses that signal; holes and flipped triangles are still listed in the inspector).
- **About Solidify...** shows the name and version (`0.1.0 (<commit>)`), the copyright line, "Original architecture and
  design by Edoardo Guerra.", the SPDX name of the licence, the short GNU GPL notice (free software, version 3 or any later
  version, **without any warranty**), two addresses that open in the browser (the licence on gnu.org and the project's
  repository) and a pointer to `NOTICE`. It is in English in every language, because it is the wording of the licence.
  What it covers: [Licensing](licensing.md).
- **Reset settings...** asks first, in a card of the window: **Cancel** and Escape change nothing and the keyboard starts
  on Cancel, so that a double Enter resets nothing. If you agree, the settings file is deleted and the window goes back at
  once to dark, English, shapes recognised and aligned, the colour of the look and an empty recent list.
- **Help > Report a problem...** and **Send a request or feedback...** are described in
  [Reporting a problem or sending feedback](#reporting-a-problem-or-sending-feedback).

The look, the language, the way faces are made, the model colour (if chosen), the folder you last chose for the results and
the recent models are **remembered between runs** in a small text file in your own configuration folder (nothing is installed; the program stays portable):

| System | The settings file |
|---|---|
| Windows | `%APPDATA%\Solidify\settings.txt` (`C:\Users\<you>\AppData\Roaming\Solidify\settings.txt`) |
| macOS | `~/Library/Application Support/Solidify/settings.txt` |
| Linux | `$XDG_CONFIG_HOME/solidify/settings.txt`, or `~/.config/solidify/settings.txt` |

It is plain text, one setting per line. **It holds the full paths of the models you opened last** (at most eight
`recent = ...` lines) and of the folder you last chose for the results, so look at it before you share it:

```text
theme = dark
language = en
model_colour = #3D6CF0
last_save_dir = C:\Users\you\models\results
recent = C:\Users\you\models\bracket.stl
```

`theme` is `dark`, `light` or `system` (PC mode); `language` is the language code (`it`, `fr`, `de`...);
`model_colour` is there **only when you chose a colour** (`#RRGGBB`, one colour for both looks; a value that is no colour
is ignored); `last_save_dir` is there **only after you chose a folder for the results** (the Save window of one model, or the
folder of a queue) and is where the next such window starts, also in the next run: it never changes where the results go
when you choose nothing (next to each model), and a folder that is gone is skipped. A line that makes no sense is ignored; if the file cannot be read or written the defaults are used, silently.
The file survives an update (a newer version only adds lines; an older one skips the lines it does not know and drops them
the next time it saves). The unit is not remembered: it is chosen for each model or declared by the file.

**Decided, not built:** Help > "Check for updates" will open the Releases page of the repository in the browser (the
program makes no network call), and later a start-up notice of a newer version, on by default, carrying the version and a
link and nothing else, switchable off in Settings. It starts when the repository becomes public ([roadmap](roadmap.md#roadmap)).

### The look

The logo is the Solidify mark (`brand/solidify-mark.svg`). The window takes its colours from the brand's Ocean palette:
near-black in the dark look, white with a wash of cyan in the light one, and cyan as the one accent colour. The contrast
of each pair is measured by tests and listed in [visual-identity.md](visual-identity.md).

**Navigating the 3D preview**

| Action | Effect |
|---|---|
| Drag with the left button | Rotate |
| Mouse wheel | Zoom in and out |
| Shift + drag, or drag with the right or middle button | Pan |
| Double-click, or **Fit** in the toolbar at the bottom | Frame the whole model |
| **Z up / Y up** in the toolbar | Which model axis points up (STL does not say; Fusion exports Y-up by default) |

Surfaces seen from behind are tinted orange. On a closed, correctly oriented model they stay hidden, so seeing orange means
holes or flipped triangles. The preview needs OpenGL 3.1 or newer.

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
solidify convert model.stl --nurbs[=TOL]  replace the free-form patches that a bicubic B-spline surface follows to
                                         within TOL (default 0.001, in the unit of the model) by faces on such surfaces
solidify convert model.stl --blends       like --nurbs, but only the strips that one ball radius explains (fillets and
                                         rounds between two recognised faces), as faces on the exact surface of their tube
solidify convert model.stl --no-compact   write a LINE for every straight edge and a reference direction for every plane
solidify convert model.stl --report faces.json   also write what every face became (JSON, or CSV)
solidify convert a.stl b.3mf models/ -r   several files and folders: a batch (see below)
solidify convert plate.3mf --objects separate   a file of several objects: a file for each (see Files with several objects)
```

- **`--nurbs`** is opt-in, one model at a time, no `--report`. A smooth top of 1,000 triangles becomes one face: an
  approximation, and the program says how far every vertex and edge is from its surface (the file declares four times the
  largest distance of an edge). Where a flat face cuts a patch the edge is a B-spline curve, elsewhere the straight edges of
  the mesh; a patch whose edges are more than ten times TOL from its surface, or whose surface leaves the facets between
  the vertices, stays triangles (the program says why, patch by patch).
- **`--blends`** (opt-in, as `--nurbs`, which it implies; `--nurbs=TOL` with it gives the tolerance) writes no patch fitted to the
  vertices: only the strips between two recognised faces that a ball of one radius rolls along, each as one face on the surface of
  its tube, with the contact curve of the ball as its edge where it meets one of the two faces. A tube is taken only where its
  outline is no farther from it than the file already declares and only where the file gets smaller, so the declared uncertainty and
  the largest deviation are those of the plain conversion; a model with no such strip is written byte for byte as the plain
  conversion. It takes more CPU than the plain one (1.25 times at the median over 46 parts, 4.4 at most).
- **The recognition** has no levels: every conversion recognises the flat faces, cylinders, cones, spheres and tori, aligns
  them (parallel, perpendicular, coaxial, equal radii made exact) and searches the loose triangles for more (`fit`, kept only
  where it leaves fewer faces and no more uncertainty). There is no option to ask for less, in a single conversion, a batch,
  `--report` or `info --report`, and the window has no setting for it.
- **`--no-compact`**: the default writes a `POLYLINE` through the two end points of a straight edge and leaves the
  direction of a plane out (about a fifth smaller, opened in Fusion); `info` refuses the option.

A conversion (a plate with rounded corners, a boss, four holes and a bore: 3,568 triangles become 7 flat faces and 10
cylinders):

```text
$ solidify convert bracket.stl
Read bracket.stl: 3568 triangles, closed solid
Wrote bracket.step: 1 solid(s), 17 faces (7 planar, 10 cylindrical), 42 edges, 28 vertices, 18.4 KB
Deviation: 3.7e-6 mm at most, 8.1e-7 mm on average (distance from the vertices of the STL to the result).
Units: millimetres (the file declares no unit; use --unit to change it).
```

The **Deviation** line: for every vertex of the STL that became a corner of the result, how far it was moved to that corner,
and for any other vertex the distance to the faces it is a corner of; the largest and the mean (the window shows it on the
result card). For a model of CAD faces on the axes it is the rounding of the numbers (the 3.7e-6 above is what an `f32`
coordinate of 20 can be off by); it is larger when the STL is rough. Only vertices are measured: the flat triangles of a
tessellated cylinder cut inside its surface between their corners, and that gap belongs to the mesh.

**It is not the distance between the STL and the result.** A corner may be moved along the faces it lies in, which costs
nothing in distance but counts here: on a part turned about a skew axis the line says 5 to 57 times more than OpenCASCADE
measures from the same vertices to the file, and where a cylinder is cut by another cylinder or a tilted plane (the saddle
B-spline edges) it can say 0.3 to 0.5 times less; for an axis-aligned part the two agree. The **uncertainty that the STEP
file declares** is another number: four times the largest distance of a corner or an edge from the surfaces it bounds
(never less than 1e-7 in the unit of the file); a CAD that uses it as its tolerance (OpenCASCADE does) follows that one.

`info` prints the measurements and a verdict (a valid model ends with `Verdict: valid closed solid.` and `STEP export:
possible.`). A model that is not closed is repaired when that can be done, and `info` says what `convert` would do:

```text
$ solidify info box_open.stl            (a 20 x 10 x 5 box without one side)
...
Problems found:
  - 4 boundary edges: the surface has holes and is not watertight
STEP export: not possible as it is:
  - 4 boundary edges: the surface has holes and does not enclose a volume
Repair (done by `convert`, `--no-repair` turns it off):
  - repair: 1 holes closed with 2 triangles
  Afterwards the STEP export is possible.

$ solidify convert box_open.stl --no-repair -o refused.step
error: this model cannot be exported as a solid yet:
  - 4 boundary edges: the surface has holes and does not enclose a volume
```

A 3MF says its unit; `--unit` against it prints `warning: --unit mm overrides the unit the file declares (inches)`.

Exit codes: `0` success, `1` the command failed, `2` wrong usage. A closed pipe (`| head -1`) ends quietly and a write
error of the standard output is reported with exit code 1. Options and paths that cannot work are refused **before** the
conversion (an `--out-dir` or `--report-dir` that names a file, a `--report` in a folder that does not exist, a file name
that no file system takes). **Not accepted** (known, minor): `--unit=mm` (write `--unit mm`), `--` (a file whose name starts
with a dash), and `solidify --unit mm model.stl` with an option before the file (the shorthand takes the file first).

## Input formats

The format is told by the extension (`.stl`, `.3mf`, `.obj`, `.ply`, in any case); an STL is told apart as binary or ASCII
by its size, not by its first word. Every format ends in the same mesh, so the check, the repair, the recognition and the
STEP file are the same. The numbers are never scaled.

| | STL | 3MF | OBJ | PLY |
|---|---|---|---|---|
| What it is | Triangles, binary or ASCII | A ZIP package of XML parts (the 3D printing format) | Wavefront text: vertices and faces | What scanners and mesh tools write: ASCII or binary |
| Unit | None: you say which (millimetres if not) | Declared by the file; it preselects the unit | None | None |
| Faces | Triangles | Triangles | Triangles, quads and polygons (cut into triangles) | Triangles and polygons (cut into triangles) |
| Objects | One mesh; an ASCII file has an object for each `solid` | One object for each item of the build | One object for each `o` block | No objects: unconnected pieces are shells, as in an STL |

- **3MF.** The model is found through the package's relationships and the items of the `<build>` are followed with their
  components and transforms (a mirror turns the triangles round); the production extension (`p:path`) that Bambu Studio and
  OrcaSlicer write is read. Colours, materials, textures and thumbnails are ignored; the names are kept as the names of
  the objects. **Each item of the build is an object** ([several objects](#files-with-several-objects)): an item made of
  components is one object of several shells, and two placements of one object are two objects. **What a slicer says is not
  the shape is left out, and a notice says how many**: supports and surfaces, modifiers, support blockers and enforcers, and
  items marked not printable (`warning: objects that are not part of the model (supports, surfaces, helpers) were left
  out: 1`), and objects with no triangles. **Refused**, with the reason: a **negative volume**; more than 1,000 objects; a
  package that requires an extension that would change
  the solid (beam lattice, slices, boolean operations, displacement, volumetric data, encryption); parts in different
  units; anything that is not a valid package. Units: micron, millimetre, centimetre, metre, inch and foot. The reader is
  written for hostile files (sizes and offsets checked, no entry inflates beyond what the directory says or 4 GiB,
  checksums verified, DOCTYPE refused, at most **250 million** XML events). **Not done:** the attributes of the XML are not
  unescaped, so `id="&#49;"` is refused.
- **OBJ** (on hold: never tried with a real file). Only `v`, `f` (three or more corners, `v`, `v/vt`, `v//vn` or `v/vt/vn`;
  negative indices count back; a backslash continues a line) and `o` are read; `g`, `s`, `usemtl`, `mtllib`, `vn`, `vt`,
  `l` and `p` are skipped, so colours, materials and normals are ignored. Equal positions become one vertex, inside an
  `o` block only: each block is an object ([several objects](#files-with-several-objects)). A polygon is
  cut into triangles by clipping ears in its own plane (a concave face is cut correctly; a convex quad along its shorter
  diagonal). **Refused**: a free-form surface (`surf`), a vertex index of 0 or beyond what is
  defined, a number that is not finite, a face with fewer than three or more than 1000 corners, more than 1,000 objects,
  and a file with zero bytes
  in its first 4 KiB (a compiled `.obj`). The numbers are read as `f32`, so a part far from the origin loses what `f32`
  cannot hold (500000.123 is written as 500000.13).
- **PLY.** ASCII, binary little-endian or big-endian, all eight number types. The `x`, `y`, `z` of `vertex` and the
  `vertex_indices` (or `vertex_index`) list of `face` are read; every other property, list and element is stepped over
  exactly. Text and `double` numbers are read as `f64` (a part far from its origin is centred, see
  [Text files with few digits](#text-files-with-few-digits)); the `float`s of a binary file are final. Polygons are cut like
  those of an OBJ. **Refused by name:** vertices and no faces (a point cloud is not a mesh) and the `tristrips` element;
  every mistake is reported where it is (a line, or a byte offset in a binary file).
- **STL.** Binary and ASCII. A binary file is known by its size even when its header starts with `solid`; an ASCII file by
  `facet` or `endsolid` in the first line and the 4,096 bytes after it. Lines may end in LF, CR LF or a bare CR. **Text
  saved as UTF-16 is refused by name.** **A binary file whose header says 0 triangles, or fewer than the file holds** (a
  writer that streams the triangles) is read by its size when the bytes after the declared triangles are whole triangles
  and not only zeros, and a notice says so; bytes that are not a whole triangle are ignored with a notice, and a file that
  is only zeros after its header is refused. The rule is a heuristic: a trailer of exactly a whole number of non-zero
  triangles would be read as triangles, with the notice.

**Verified** with files written by the project's own scripts (`scripts/make_3mf.py`, `make_obj.py`, `make_ply.py`,
`make_3mf_slicers.py`: 14 packages in the layouts of the slicers), compared in OpenCASCADE. **One real file from a slicer**
has been tried (the Bambu Studio 3MF of the maintainer, a sculpted figure: 4 solids and a
void); what is said about PrusaSlicer, Cura and the other Bambu Studio and OrcaSlicer parts comes from the programs' sources
and documentation, and the real files that would settle it are listed in [the audit](design/3mf-audit.md). No file from a
scanner, a CAD program or a mesh program has been tried, and none has been opened in Fusion through 3MF, OBJ or PLY.

## Files with several objects

A 3MF whose build has several items (a slicer's plate, with copies and instances), an OBJ with several `o` blocks and an
ASCII STL with several `solid` blocks hold several **objects**. Each is checked, repaired and recognised **on its own**,
wherever it stands, so the result of an object is the one it would be in a file of its own. `solidify info` lists them
(`Object        : 2 of 4, bracket`, and the measurements and the verdict of each). The window still refuses a 3MF or an OBJ of
several objects, with the number it holds, and reads the `solid` blocks of an ASCII STL as one mesh.

```text
$ solidify convert bed.3mf
Read bed.3mf: 4 objects, 1296 triangles, closed solids
Wrote bed.step: 4 solid(s), 72 faces (40 planar, 16 cylindrical, 16 conical), 160 edges, 96 vertices, 52.1 KB
Deviation: 2.8e-6 mm at most, 5.2e-7 mm on average (distance from the vertices of the 3MF to the result).
Objects: 4 objects written together as 4 solid(s) in one file; `--objects separate` writes one file for each.
Units: millimetres (declared by the file; use --unit to change it).
```

`--objects together|separate` chooses what is written:

- **`together`** (the default): one STEP file, `<model>.step`, with one product and a solid for each object, named after
  the object (`<model>-<number>` when the file gives none; the copies of one object are `gear`, `gear-2`, ...; inside a
  file case tells names apart). **All or nothing**: an object that cannot be written (it is no solid even after the repair)
  stops the file, and the message names it. The declared uncertainty is that of the least exact object. No face report is
  written (`--report` is refused, `--report-dir` writes none for the file); `--nurbs` and `--blends` are refused.
- **`separate`**: one STEP file for each object, `<model>-<object>.step`, in the folder of the model or in `--out-dir`;
  an object with no name is called by its number. It is an option of a batch (`-o` and `--report` are refused for it, with
  the way to `--out-dir` and `--report-dir`), and the table has a row for each object. An object that
  cannot be written does not stop the others: its row is *refused* with the reason, the others are converted, the model is
  *partial* in the totals (`1 partial`) and the exit code is 1. A result that exists is left alone for that object only.
  `--report-dir` writes a face report for each object, `<model>-<object>.report.json`, whose `model` also has `object`,
  `object_number` and `objects`.
- **A file of one object** is converted as it always was, whatever `--objects` says: the same name, the same bytes.

The name of an object in a file name has what a file system does not take (`< > : " / \ | ? *`, control characters,
invisible characters) replaced by `_`, no blank or dot at its ends, a `_` before a Windows device name (`con`), and at most
80 characters; two names that are one without regard to case are told apart by `-2`, `-3`, never by a name another object
really has. The batch table has an *Object* column (`all 4` for a file written together) only when a file of several
objects is in it. The summary has three more columns at the end: `object` (its name) and `object_number`, empty unless the
row is an object of a file written as a file each, and `objects` (how many the file holds), empty for a file of one
object; its totals say `partial` and `results` (a row for each object).

**3MF.** The objects are the items of the build, in order. **OBJ.** The objects are the `o` blocks, and the faces that
come before the first one; the vertices of a block are welded among themselves, so two blocks that touch stay two shells.
**ASCII STL.** The objects are the `solid` blocks that have facets, named by the text after `solid`, in the one frame of the
file; a file with one block, a binary file and a file of more than 1,000 blocks are one model as before. A block that is
no solid alone (one `o` or `solid` for each material or face of a solid) is joined with the other blocks that are none,
by position, **only if the union is a solid**: it is then one object, named after the first of them. **PLY** has no
objects. A 3MF or OBJ of more than 1,000 objects is refused, with the number found. **Not done:** an assembly (one
product with parts placed in it) is not written; the window and `--nurbs` do not take several objects.

## Converting several models

The command line and the window use one engine (`solidify-core::batch`, [design](design/batch-design.md)): the models are
found, named, converted on a few threads within a memory budget, and a table says what happened to each. Every model is
converted **on its own**, with its own repair, unit and result; one that fails does not stop the others.

**Command line.** Several files, a folder or a pattern make a batch; one file with no batch option is the single
conversion, with its own `-o` and messages.

```text
solidify convert a.stl b.3mf c.obj                several files
solidify convert models/                          a folder (its models, not its subfolders)
solidify convert models/ -r                       ... and the subfolders
solidify convert "scans/*.ply" "parts/**/*.stl"   patterns
solidify models/                                  the shorthand takes folders and several files too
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
| `--objects MODE` | for a file of [several objects](#files-with-several-objects): `together` (default), one file with a solid for each object, or `separate`, a file for each |
| `--report-dir DIR`, `--report-csv` | also write the [face report](#inspecting-the-result) of every converted model there, named after its result (`part-stl.report.json`); `--report FILE` is for a single model |
| `--no-repair` | as for a single conversion, for every model |

- **Patterns.** The program expands them when the shell did not (`cmd.exe` and PowerShell never do): `*`, `?`, `[abc]`,
  `[!abc]` and `**` (any depth), in any case; a name that exists is never taken for a pattern.
- **Names.** `part.stl` gives `part.step`. Two models of one name in one folder (`part.stl`, `part.3mf`) give
  `part-stl.step` and `part-3mf.step`; names that still collide get `-2`, `-3`, compared without regard to case. A result
  that exists is left alone (reported `exists`) unless `--overwrite`; names that start with a dot (the `._part.stl` that
  macOS leaves in archives) are skipped; a model reached twice is converted once.
- **Unit.** The unit the file declares (3MF), else `--unit`, else millimetres. When a file declares a unit and `--unit` says
  another, the declared one wins and the batch says so for that model (under the table and in the `notes` column of the
  summary). The window does not say it.
- **Exit code.** `0` when every model was converted; `1` when any was refused, damaged, missing or not converted because its
  result exists; `2` for a wrong command line.
- **Memory.** The workers start the next model only if the estimated peak use of those running fits a budget of 2 GiB; a
  larger model is converted alone. The estimate follows the size of the file, not the number of triangles, so it is wrong in
  both directions (a binary PLY is 47% under-estimated, an ASCII STL 3.6 times over-estimated); known, not fixed.
- **Writing.** A result, report and summary are written under a temporary name (`.<name>.<process>-<n>.solidify-tmp`) and
  renamed when complete; a killed run leaves its file, and the first write of a process into a folder removes such files
  that are more than 24 hours old. A name a file system does not take fails **before any work** (Windows counts UTF-16
  units, Linux and macOS bytes): a model name of up to 250 characters converts, 243 with `--report-dir`. Known, minor: the
  check that a result does not exist and the rename are two steps, so a file created in between is replaced without
  `--overwrite`; control characters in a name are printed raw.

```text
$ solidify convert models/ --out-dir out --summary summary.json
Converting 4 at a time.

File                  Result     Faces  Loose  Deviation  Time  Reason
models/box.stl        converted      6      0  0 mm       0.0s
models/box_open.stl   converted      6      0  0 mm       0.0s
models/tilted-6g.stl  converted     17      0  7.7e-4 mm  0.2s
models/curved.obj     refused        -      -  -          0.0s  this OBJ file uses a free-form surface (line 5), which is not supported yet

Notices:
  models/box_open.stl: repair: 1 holes closed with 2 triangles

Batch: 4 files: 3 converted, 1 refused.
Summary written to summary.json.
```

*Loose* is the number of faces that are a single triangle: what the recognition could not merge into a flat or curved face,
the figure that says how good a conversion is.

**Window.** Dropping several files or a folder (or choosing several in **File > Import...**, or being opened with several by
the file manager) opens a **queue** in place of the drop area, titled *Models: N*, with a row per model: *waiting*,
*converting...*, *Done. Faces: n. Deviation: up to d* (*Done. Faces: n. Voids: m. Deviation: up to d* with cavities),
*Refused: why* or *Not converted: ... already exists*. A folder takes its models, not those of its subfolders; a file that is
not a model is a refused row. At the top of the card you choose where the results go (next to each model, or in a folder),
the unit of the files that declare none and whether to replace results that exist; **Convert all** runs the queue with a
progress bar and **Cancel** lets the files under way finish. At the end: a summary (*Converted: a. Refused: b. Not converted:
c.*), **Show in folder** and **Close**. While a queue runs, dropping files does nothing. On Linux the desktop entry passes
every file (`%F`), so a file manager's *Open with* can give it several. Not tried: patterns typed in `cmd.exe` and
PowerShell, names that differ only in case on a case-insensitive disk, the hidden attribute of Windows.

## Inspecting the result

The result can be checked inside the tool before it is opened in a CAD. The converter recognises the faces once
(`solidify_core::analyse`) and writes the STEP file and the report from that same analysis, so the numbers are the ones of
the file ([design](design/inspect-design.md)).

**In the window**, a selector at the top left of the 3D view has three entries, with a legend under it:

- **Model**: the preview as it always was.
- **Deviation**: every corner of every triangle coloured by the deviation of its vertex (the number of the *Deviation* line,
  see [Command line](#command-line)), from blue (none) through cyan, green and yellow to red; the scale runs from 0 to the
  99th percentile of the vertices, never less than a hundred-thousandth of the size of the model, so a part as exact as its
  numbers allow is blue all over and the legend says how small the scale is. The legend gives the largest, the mean and the
  95% distances in the unit of the result.
- **Shapes**: every triangle coloured by the kind of face it became (flat face, cylinder, cone, torus, sphere, free-form
  wall) and, in strong red, the triangles that no face took ("not recognised", always listed, a zero too).

The **Faces** section of the inspector (while a map is on) lists what every face became, grouped by kind; first the
triangles that no face took, grouped into patches of triangles that touch. A row is a face with its main number (the area
of a flat face, R of a cylinder or a sphere, the half angle of a cone, R and r of a torus, the length of a free-form wall)
and the largest deviation of its vertices. Click a row to select the face: its numbers show under it and the face is drawn
bright over the dimmed rest; a second click clears it. Nothing is picked with the mouse in the view. A group shows at most
200 rows (the largest faces for *Shapes*, the worst by deviation for *Deviation*). A model that cannot be exported has no
faces to show. If a driver refuses one of the two OpenGL programs, the preview (or the legend) says why in the driver's
words, cut to 300 characters.

**In the command line**, `--report FILE` on `convert` and on `info` writes the face report for a program to read: JSON by
default, CSV when the name ends in `.csv`. `convert --report` writes the STEP file and the report from the same faces;
`info --report` writes the report without converting (repairing first, as `convert` does) and takes `--unit`,
`--no-repair` and `--overwrite` only together with it. The report is never written over the
model or the converted file, over another file only with `--overwrite`, checked before any work. Lengths are in the unit of
the conversion. With a batch, `--report-dir` writes one report per model.

The JSON has `"format": "solidify-face-report"` and a `"version"` (1) that changes only when a key is removed, renamed or
changes its meaning; keys and their order are fixed. It holds the `model` (file, unit, triangles, vertices, mode), the
`totals` (faces, triangles, area, and the faces, triangles and area of each kind: `plane`, `cylinder`, `cone`, `torus`,
`sphere`, `free-form`, `leftover`; the edges by kind), the `deviation` of the vertices (largest, mean, 95th and 99th
percentile), one entry per face in the order of the STEP file (with the numbers of its surface) and one entry per patch of
triangles no face took. The CSV has one row per face and per patch with a fixed header ([format](design/inspect-design.md)).

**What the numbers of a report are:** `area` and `bounds` of a face are those of **its triangles**, not of the STEP face
(the facets of a cylinder cut inside it), and over all faces the area adds up to that of the mesh; `model.triangles` leaves
out the degenerate triangles that were dropped, so it can be a few less than the `Read` line; `totals.faces` counts the
recognised faces **and** the triangles that no face took, while `faces` lists the recognised faces only; and the STEP header holds the file name and the time, so two conversions of one
model are byte for byte equal only after `DATA;`.

## Text files with few digits

A text file (ASCII STL, OBJ, PLY) may have been written with few digits: `%g` or C++'s default stream write six significant
digits, `%.4f` four decimals, and every vertex then lies off the surface of the part by up to half of the last digit, far
more than the rounding of an `f32` for a flat face not square to the axes. Solidify counts the digits when it reads the
file and recognises the solid with a tolerance that follows them, kept only when it builds **at most 80% of the faces** of
the plain one and no vertex lies farther from its faces than that tolerance; a binary file whose numbers were all rounded to
a decimal step (the organic hull model: a micrometre) is read like one with few digits. How:
[How it works](how-it-works.md).

**Where it stops.** It works from **six significant digits (`%g`) or four decimals (`%.4f`)** (the tilted bracket of
`scripts/make_parts.py` gives the same 17 faces as a binary STL, with a deviation of 7.7e-4 mm for the text file against
2.4e-5 mm for the binary one). Below that only axis-aligned parts come out right and the rest is as many flat faces as
without the digits (five significant digits: 48 faces for the bracket, 10,482 for the combo). It costs about 29% more time
on a 204,000-triangle text file and nothing on a binary file. A file rounded more coarsely than the cap (a step above half
of a thousandth of the size of the model) stays flat triangles, and a mesh with noise, such as a scan, is out of scope. It
was **checked only with files made by the project's scripts**, none from a real program.

**A part far from the origin.** A text file (an ASCII STL, a PLY, a 3MF; not an OBJ) is read from its numbers as `f64`, a
part far from its origin is centred before the numbers are rounded to `f32` and moved back afterwards, so the same part gives
the same faces wherever it sits (a rounded box written as text: 26 faces at the origin and at (600, -250, 15), 8,510 the old
way). A binary STL has no digits to read back and is not touched: a turned part still falls apart into flat faces at
1,000 mm, and with seven digits or fewer the result is a toss-up.

## Languages

**Settings > Language** lists every language by its own name: English (the default), Italiano, Français, Deutsch, Español,
Português (Portugal), Nederlands, Polski, Svenska, Čeština, Ελληνικά, Română, Magyar, Українська, Русский, 简体中文 and 日本語.
Choosing one changes every text at once, including the messages already on screen; the choice is remembered. The command
line is English only.

- The translations were written without a native review, so wording that sounds odd to a native speaker is a bug to report.
  The texts are in `crates/solidify-gui/src/i18n/langs/`, one small file per language.
- Details that come from the file or the system are shown as they are, after the translated sentence that introduces them
  (why an STL is not valid, the message of the OpenGL driver, the error text of Windows). The standard Windows dialogs use
  the language of Windows.
- Numbers keep a decimal point in every language.
- A file name with Chinese or Japanese letters is drawn with empty boxes: the window embeds only the characters its own texts
  need (see [Fonts in the window](../README.md#fonts-in-the-window)).

## Reporting a problem or sending feedback

**Help > Report a problem...** and **Help > Send a request or feedback...** open the same card, with the kind of report
already chosen ([design](design/feedback-design.md)).

**The program does no networking**: no HTTP client, no telemetry, no identifier, nothing sent on its own. It writes a report
and opens your browser on the project's GitHub *new issue* page with the text in the address, and you press **Submit** there.
**But the text is in the address, so GitHub receives it as soon as the page opens, even if you never press Submit** (the
browser also keeps the address in its history, and on Linux the address is in the process list while the browser starts).
The card says so. **To keep a report private until you decide, use Copy report** and paste it yourself.

**The card** floats over the window; Escape or Close closes it, and a dropped file is ignored while it is open. You choose
the kind (*Problem with a model*, *Request for a feature* or *Other feedback*) and write the text, in any language, at most
6,000 characters (what you typed is kept until the program ends). For a problem the card also has the input and output file
types, the operating system (filled in by the program; you may edit or empty it) and the Solidify version with the commit
it was built from (`-dirty` when the build had uncommitted changes). A request or other feedback has no file types, technical
details or attachments, and no *Save bundle...*.

- **Attach, if you want**: *the model* and *the result* (the STEP file of the last conversion of that model); *Choose a
  file...* attaches another model. **Both ticks are off every time the card opens and are never remembered.** A file is
  copied as it is: it may hold names and notes that the program that made it wrote, and **an issue on GitHub is public:
  anyone can download what you attach**.
- **Add technical details** (on by default): the settings, the numbers of the open model and of the last result, the notices
  and the reasons it cannot be exported, the window system and the graphics driver. Everything is in the preview.
- **Preview** shows everything that would leave the computer; **Copy report** puts the title, a blank line and the text on
  the clipboard (the program never reads the clipboard); **Save bundle...** writes the zip (only for a problem, with some
  text and a tick on a file); **Open the issue page** is the main button. All of them need some text first.

**What is in the report, and what never is.** The report is in English whatever the language of the window. It starts with a
small block (`solidify-report`, collapsed on GitHub) that the collection script reads, then what you wrote, the details and
what you chose to attach. **No file path, no user name, no home folder, no machine name and no file name is written**: the
report is built from counts and kinds, and a last gate replaces whatever still looks like a path, in the operating system
line too, by `<path>`. Your own text is not changed, but a line warns you when it seems to hold a path or an e-mail address.

**The address has a limit of 4,500 bytes.** A typical report (1.5 to 3.3 KB) fits. A longer one (a description of more than
about 2,500 characters) is cut in the address: the technical details go first, then the end of the text; the preview shows
where, a line says that the report was cut, and **the whole report is copied to the clipboard when you press the button**: on
the GitHub page, click in the text box, select all and paste. The limit is that low because the text survives a GitHub
sign-in only up to about 5,700 bytes (a Chinese or Japanese text fails near 4,800). **If GitHub asks you to sign in, press
the button again afterwards.** **The repository is private for now**, so the issue page answers *404* for everybody but the
maintainer until it is made public; you need a GitHub account to submit.

**The bundle.** *Save bundle...* asks where to save `solidify-report-YYYYMMDD-HHMMSS.zip` (UTC). It holds `report.md` (exactly
the preview) and, only if ticked, `model.<ext>` and `result.step`: the original file name is never written. The zip is never
written over the model or the result; a file over 128 MB is not offered; where there is no save dialog (Linux without a
portal and without `zenity`) the zip goes next to the model, never over a file, and a note says so. **GitHub accepts a `.zip`
of up to 25 MB as an attachment and, by its documentation, not an `.stl`, `.step`, `.3mf`, `.obj` or `.ply`**: that is why
the files go in a zip; drag the zip into the text box of the issue. The card warns when the zip is over 25 MB.

How the maintainer reads the reports: [Building from source](building.md#collecting-the-reports-feedback).

**Known limits.** Japanese and Chinese beyond the embedded subsets are boxes in the text field; the *Choose a file...* dialog
has only the filters of the four formats; a build from a tarball unpacked at the root of another repository reports that
repository's commit in its version line; the 61 texts of the card are machine-made.

## What can be exported

The model must be a **closed surface**. Solidify checks it right after reading and:

- **fixes**, with a note: a model whose normals all point inwards (it is turned around) and triangles that collapsed to a
  line (left out);
- **repairs**, with a note for each kind: cracks between faces (corners a hair apart are merged), triangles with no area
  (also the caps that close a T-junction), repeated triangles, triangles that face the wrong way, holes (closed with
  triangles between their own corners: no vertex is added and no dimension changes) and closed pieces that face inwards and
  lie in no solid (flipped parts: they are turned around; a cavity is no flipped part). The tolerance is relative to the
  size of the model; the way it works and its limits are in [How it works](how-it-works.md). In the command line `convert`
  repairs and says what it did, `--no-repair` turns it off and `info` says what the repair would do; in the window the
  repair is done after reading and its notices are among those of the model;
- **writes hollow parts as solids with cavities**: a closed piece that faces inwards inside a piece that faces outwards is how
  a slicer or a CAD program writes a cavity, and it becomes a void of that solid (STEP `BREP_WITH_VOIDS`); a solid inside a
  cavity is one more solid;
- **refuses**, listing the reasons and writing nothing, what the repair could not fix: edges shared by more than two
  triangles, holes of more than 256 corners, shells that enclose no volume, a hole made of three corners on a line (a cap
  that is missing), and a cavity that touches, crosses or overlaps another shell of its solid (and any of the faults above
  when `--no-repair` is given, with a closed piece that faces inwards and lies in no solid).

Any combination of the faults is repaired. The repair was checked in OpenCASCADE on CAD-like parts damaged in every way; it
was not opened in Fusion, and none of the maintainer's own damaged files was tried.

**Hollow parts.** The thin-slit part (3 solids and a void) and the sculpted figure (4 solids and a void) of
the maintainer's reference models convert for this reason. The rule is the one a slicer applies: a
piece that faces outwards is a solid, a piece that faces inwards inside a solid is a cavity of it, and a piece inside a
cavity is a solid of its own; where the file is ambiguous the way the pieces face decides, so three nested pieces that all
face outwards stay three solids that overlap. A cube of 10 with a cube of 4 inside it that faces inwards:

```text
$ solidify convert hollow.stl
Read hollow.stl: 24 triangles, closed solid
Wrote hollow.step: 1 solid(s) and 1 void(s), 12 faces (12 planar), 24 edges, 16 vertices, 8.2 KB
```

(the words about the void appear only when there is one: `info` says `Solids        : 1 and 1 void(s)`, the card of the
result "Solids: 4. Voids: 1.", a row of the queue ", voids N"). A cavity that touches the wall, pokes through it or overlaps
another cavity needs a boolean operation and is refused with the reason. A closed piece that faces inwards and lies in no
solid is a flipped part: the repair turns it around (`warning: repair: 12 triangles turned around to face outwards`), and
with `--no-repair` it is refused. In Fusion a hollow block opens as one body with the cavity; the thin-slit part opens as solids and a
surface body (a test model, not chased).

An existing output file is never replaced unless you ask (`--overwrite`, or *Replace* in the window), the input file is
never overwritten, and the result is written to a temporary file and renamed when complete.

## The window on Linux and macOS

The command line has no platform-specific code. **The Linux window** was run by the maintainer on Ubuntu 24.04 (a remote
desktop session): start-up, file drop, the preview, the dialogs, Convert and Show in folder, the settings, the theme,
`install.sh`, the Deviation and Shapes maps, the queue, a hollow part and the Help menu all work. Not tried: other
distributions and a real GPU (the session was remote). **The macOS window has never been run on a Mac**; it is built and
linted for both targets. How to build and pack each: [Building from source](building.md); the hand tests still to do:
[Linux study](design/linux-port-study.md), [macOS study](design/macos-port-study.md).

**Linux** (X11 or Wayland; the program opens the libraries of X11, Wayland, OpenGL and D-Bus at run time, so none is needed
to build it):

- It needs a graphics driver with OpenGL 3.3 (Mesa will do), an X11 or a Wayland session, `xdg-desktop-portal` with a back
  end for the desktop or `zenity` for the dialogs, and `xdg-utils`; the tarball is made on glibc 2.28 so that it runs on
  newer ones.
- **File drop works on X11 only** (`winit` 0.30 has none on its Wayland back end), so in a session that has both the window
  opens on X11 under Wayland; `SOLIDIFY_BACKEND=wayland` or `x11` forces the other choice.
- If the window cannot be opened (no multisampled visual, no OpenGL 3.3 context, no driver) the program starts itself again
  with gentler settings, up to five starts: no multisampling (`SOLIDIFY_GL=1`), native Wayland when the window had been sent
  to XWayland, and Mesa's software renderer (`SOLIDIFY_GL=2`, which sets `LIBGL_ALWAYS_SOFTWARE=1`); the same variables can be
  set by hand. After that the console says what is missing.
- Without a portal and without `zenity` there is no dialog: the window says so in a note, and Convert writes the STEP file
  next to the model (never over an existing file).
- The icon, the id `solidify` and the menu entry come from `solidify.desktop`: the tarball's `install.sh` puts them under
  `~/.local/share` for the current user, and `--remove` takes them away.

**macOS** (macOS 11 or later, Apple silicon and Intel in one program):

- The window is an application bundle, `Solidify.app`, in a zip. **It is signed ad hoc and not notarised** (the project has
  no Apple Developer account), so a downloaded copy is stopped once by Gatekeeper: open System Settings > Privacy & Security
  and press **Open Anyway**, or run `xattr -dr com.apple.quarantine Solidify.app` (the `README.txt` in the zip says so). A
  copy built on your own Mac is not stopped.
- Double-clicking a model in Finder, "Open With", dropping a file on the Dock icon and `open -a Solidify model.stl` hand the
  file over as an Apple event, which `winit` ignores; a small handler in `macos.rs` takes it (the least certain part of the
  port; `SOLIDIFY_NO_OPEN_EVENTS=1` keeps it from being installed).
- **Cmd+O** (Import), **Cmd+W** (close the window) and **Cmd+M** (minimise) are added to the menus; **Show in folder** is
  **Reveal in Finder**. **Closing the window** with Cmd+W or Cmd+Q follows the same path as the close button.
- The command line is not in the bundle: it is `bin/solidify` next to it in the zip.

| Variable | Effect |
|---|---|
| `SOLIDIFY_BACKEND` | `wayland` or `x11`: the window system of a Linux session that has both |
| `SOLIDIFY_GL` | `1`: no multisampling (a Mac without 3D acceleration gets it by itself); `2`: Mesa's software renderer (Linux). Set by the program when it starts itself again |
| `SOLIDIFY_NO_OPEN_EVENTS` | `1`: do not install the handler of the documents that Finder and the Dock hand over (macOS) |
