# Usage

Part of the [openSTL documentation](../README.md#documentation).

## Graphical interface (Windows)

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

### The look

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

## Command line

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
  `crates/openstl-gui/src/i18n/langs/`, one small file per language.
- Details that come from the file or from the system are shown as they are, after
  the translated sentence that introduces them: why an STL file is not valid, the
  message of the OpenGL driver, the error text of Windows. The standard Windows
  dialogs (open and save) use the language of Windows; only their title and the
  name of the file type follow the window.
- Numbers keep a decimal point in every language.
- A file name with Chinese or Japanese letters is drawn with empty boxes: the
  window embeds only the characters its own texts need (see [Fonts in the window](../README.md#fonts-in-the-window)).

## What can be exported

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
