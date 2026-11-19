# The 3MF reader against the files that slicers write, and the position of text files

Written on 2026-11-16 (Navy, branch `3mf-dev`), after the maintainer's own 3MF
(`samples/real-world/model-b.3mf`, written by Bambu Studio) was refused. The
refusal is about voids (Coral's work), not about the reader; this note is about what the audit
of the reader found and about the second thing the task asked for, the position of the files
whose numbers are text.

Everything here was measured with the release command line (`solidify info`, `convert`) and with
`cargo test`; what was NOT checked against a real file is said in each place.

## 1. How the audit was done

The only real slicer file we have is the model B. For the others the layouts were written down
from the public sources and documentation of the programs (PrusaSlicer's and OrcaSlicer's `3mf.cpp`,
Cura's writer, the production extension) and written as small packages by
`scripts/make_3mf_slicers.py`: 14 cases, each with the files its program puts around the model
(settings, pictures, relationships, UUIDs) and each with a promise of what a reader must do.
`python scripts/make_3mf_slicers.py OUT --check path/to/solidify` runs `solidify info` over them and
compares the bounding box, the triangles, the verdict and the words of the refusal with the
promise. The same layouts are built in code by `threemf/slicer_tests.rs`.

Against the command line of `sw-dev` 5 of the 14 differed; against this branch none does.

## 2. What the reader does with a slicer's file

| What the file has | Result |
|---|---|
| The layout of the real Bambu file: mesh object, an object that only holds a component with a tiny translation, the item with the translation of the plate, `printable="1"`, `paint_color` on triangles, `BambuStudio:` metadata, settings, pictures | read; the object stands where the build puts it (checked on the real file: 84.26..171.74, 62.67..193.32, 0..40.21) |
| The same with the production extension (`p:path`, `p:UUID`, `requiredextensions="p"`, the meshes in `3D/Objects/object_1.model`, a `.rels` for it) | read |
| An item that names a file of its own (`p:path` on the item) and an object of that file that places another | read |
| PrusaSlicer: one mesh, `Slic3r_PE*.config`, `slic3rpe:` metadata, an item with the translation of the bed | read |
| Cura: the mesh in Cura's y-up frame, a quarter turn in the item | read (rotation, determinant +1) |
| A mirrored build transform; mirrors in components, in components of components, and any number of them (0 to 3 were tried) | read; the winding follows the determinant of the transform that is composed, so the solid faces outwards in every case |
| Colours, materials, `pid`/`pindex`, a part number, a thumbnail, a `<metadatagroup>`, a byte order mark, comments | ignored |
| Slicer settings (`project_settings.config`, `slice_info.config`, pictures...) | never opened |
| A modifier or a support blocker/enforcer: a part of a Bambu/Orca object, or a volume of a PrusaSlicer object | **left out and counted** (`Warning::SkippedObjects`) |
| A negative volume or part (a cut that the slicer makes only when it slices) | **refused by name** ("this 3MF file uses negative volumes ... which is not supported yet") |
| An item with `printable="0"` | **left out and counted**; a build of nothing else is refused with a message that says so |
| Several items, two copies, two instances, one mesh used by two components, an object of several normal parts | refused with their number ("holds 2 objects ...": several objects is `multi-obj-dev`'s subject and nothing of it is in `sw-dev`) |
| Parts in different units, a required extension that would change the solid (beams, slices, booleans...), a transform that flattens the object, a cycle of components, a triangle that names a missing vertex | refused with a message that names it (unchanged) |

## 2b. What the person reads when something is left out

Leaving a part out changes what is converted, so it is never silent. A modifier, a support
blocker or enforcer, and an item that is not printable are counted in `Warning::SkippedObjects`
(no new variant, no new text: the variant and its text were there for supports and helper
objects), which every interface already shows:

* command line, `convert`: `warning: objects that are not part of the model (supports, surfaces,
  helpers) were left out: 1` before the `Wrote ...` line; `info`: a `Warning` line before the
  verdict;
* window: the card of the loaded model has a warning row (orange) as soon as the file is read
  ("Warning: Objects that are not part of the model (supports, surfaces, helpers) were left out:
  1."), and the card of the result repeats it as a note ("Note: ...");
* the queue: a note in the tooltip of the row, as for the notices of a repair (not on the line
  itself: that is how the queue treats every notice, and it is open to change).

The words say "helpers" for a modifier and "objects" for an item that is not printable: they
are generic on purpose, since the text is shared with supports and surfaces. A negative volume
is not left out but refused, by name (see the table).

## 3. What was wrong, and is fixed

1. **PrusaSlicer's modifiers became part of the solid, silently.** PrusaSlicer keeps ONE mesh per
   object with the triangles of all its volumes one after the other, and says which are
   modifiers, supports or cuts only in `Metadata/Slic3r_PE_model.config` (`firstid`..`lastid`,
   `volume_type`). Without it a box that sticks out of the part became a second shell: the case of
   the audit converted into a solid 12 mm tall instead of 6 mm, with no warning.
2. **Bambu's and Orca's modifier and support parts were refused as "2 objects".** The kind of each
   part is in `Metadata/model_settings.config` (`subtype`).
3. **A negative volume** was read as one more shell (PrusaSlicer) or refused as "2 objects" (Bambu).
4. **`printable="0"`** was not read, so two copies of an object, one of them not printed, looked
   like two objects.

The fix is `threemf/slicer.rs` (the two settings files, at most 8 MB, no DOCTYPE, bounded work; a
file that cannot be read means "no hints") and a few lines in `threemf/mod.rs`. The words of the
slicers are matched loosely (`negative` is a cut; `modifier`, `support`, `blocker`, `enforcer` are
helpers), because the exact strings of every version are not known.

**Not verified against a real file:** the settings of PrusaSlicer, and the parts other than
`normal_part` of Bambu Studio and OrcaSlicer (the one real file has a single normal part). In
particular that the `id` of a `<part>` in `model_settings.config` is the id of the mesh object that
the object's component points at (it is in the real file, where both are 1) was read from the
exporters' code, not seen with two parts.

## 4. The position of a text file

### What the problem is

A mesh keeps its corners as `f32`, whose steps grow with the size of the number: 7.6e-6 at 100 mm,
1.5e-5 at 150, 6e-5 at 600. The recognition's tolerance follows the largest coordinate of the
model (4 ulp, `planar.rs`), so a part far from the origin is recognised from coarser numbers
with a coarser tolerance. Four of the six real STL files of the samples sit 100 to 600 mm from
the origin, and the model B is moved by the build item before the rounding. On 2026-11-13 a
domed part gave 29 faces at the origin and about 8,750 at x = 110..210.

Measured here with synthetic parts of `testutil` written as text (six decimals) at several places,
read the old way (every number rounded to `f32` where it stands: what a binary file holds) and
the new way:

| part | at the origin | at (128, 128, 20) | at (600, -250, 15) | at (1000, 1000, 1000) |
|---|---|---|---|---|
| rounded box 40 x 30 x 10, patches of 32 x 32, about 10,000 triangles | 26 | 26 | **8,510** (new: 26) | **8,438** (new: 26) |
| pin of radius 5, 720 sides | 3 | 3 | 3 | **408** (new: 3) |
| pin of radius 30, 2,000 sides | 3 | 3 | **1,234** (new: 3) | 866 (new: 3) |
| holed plate, rounded box with 8 steps, domed pin, tilted cube | 7, 26, 4, 6 | same | same | same |

(The new way gives the faces of the origin everywhere. Parts that were never sensitive stay so.)

### What was done

The readers of the formats whose numbers are text (ASCII STL, PLY, 3MF; OBJ is on hold and is
not touched) have the numbers as `f64` before they round. They now subtract a **round centre** (see
`position.rs`) and keep it, as an `f64`, in `Mesh::offset`; the recognition works on the small,
finely rounded numbers; `Solid::placed_brep` moves the finished faces back with `Brep::translate`
(`f64`), and the STEP writer and the analysis (`inspect.rs`) take the faces from there. Binary
STL and binary PLY with `float`s are final and are not touched (`offset` is zero; binary PLY with
`double`s is centred, since those numbers are not rounded yet).

* **A model that is not far from its origin is read as before** (a model is far on an axis when its
  largest coordinate there is more than twice its size): nothing is taken off on an axis that is
  not far. One thing differs, by one step of an `f32` in about one number of 10^9: the numbers of
  ASCII STL and PLY text are now parsed as `f64` and rounded once, where they were parsed as `f32`
  directly (the two roundings of a decimal that lies next to the middle of two `f32`s can differ).
* **The centre is round**: the middle of the box rounded to a power of ten of the size of the part
  (55 mm gives 10), so a number that was round in the file stays round (a plane at 140.5 is at 0.5
  from a centre of 140) and a number with few decimals has no more.
* **3MF**: the translation of the build item (and of the components) is NOT added to the numbers
  before they are rounded: it is kept apart, exactly, as the offset, with the centre of a mesh that
  is stored far from its own origin. The object is recognised in its own frame, which is the CAD's
  frame where round numbers are. The triangles that are left out do not move the centre.
* **`Mesh::resolution`** (the step the digits of a text file were written to) is still counted at the
  size of the ORIGINAL numbers, as `precision.rs` asks; the digits of the numbers do not change.
* Where the offset goes: `repair.rs` and `solid.rs::clean` copy it; `inspect.rs` adds it to the
  corners it reads from the mesh, so the face report is in the frame of the file.
* The coordinates of the faces are written where the file puts them to the precision of the
  PART (about 1e-7 of its size), no longer of the place: the box of the test, 12.3 mm at x = 600,
  comes out within 2e-6 of the file's numbers; rounded to `f32` where it stood, it was off by up to
  3e-5. A corner that is a vertex of the mesh is rounded to nine decimals after the offset is added
  (so it prints 600.123457, not 600.1234570000001).

### On the real models

The six STL files of the samples are binary: they are not touched, and in the table of the seven
models they come out the same as on `sw-dev` in every column. The model B (a Bambu Studio file, its
item at 128, 128, 20 on the plate) is 154,970 faces with 588 planes read the old way and 155,389
faces with 210 planes read the new way; the same file with its item moved to the origin gives
155,389 and 210 with either reader, so the result no longer depends on where the part sits. It is
a free-form figure, nothing of it is flat, and what changes is only how many pairs of triangles
pass for a plane: the tolerance (4 ulp of the largest coordinate) is 3e-5 about its own origin
(65 mm) against 6e-5 at the plate (193 mm). That is the business of the tolerance rule
(`planar.rs`), not of the position. With its internal void taken out (the smallest of its five shells, 486
triangles: `work/navy/make_model_b_novoid.py`, not in the repository) the figures are 154,470
faces the old way and 154,900 the new way.

### Text with few digits: a gain where the numbers are good, a toss-up where they are not

Ten parts of `make_parts.py` were written as ASCII STL with different digits, at their own place
(the control), at (130, 90, 60) and at (600, 450, 150), and read both ways (faces found, old / new).
OpenCASCADE judged the 20 files of the new way written with seven digits at two far places: all
valid, with the box, the volume and the area of the text.

| text | cells (of 20) where the new way finds fewer faces | where it finds more | which |
|---|---|---|---|
| nine digits or more (`%.8e`, `%.6f`) | 1 | 0 | oval at (600, 450, 150) 21 / 4; every other cell is the control's |
| seven digits (`%.6e`) | 4 | 2 | offset 134 / 10 at the plate and far, oval 21 / 4, turned part at the plate 2,744 / 2,727; against combo at the plate 29 / 91 and the turned part at (600, 450, 150) 17 / 2,723 |
| four decimals (`%.4f`) | 3 | 3 | shaft at the plate 726 / 10, oval 21 / 4, turned part at the plate 2,752 / 2,541; against combo 29 / 153 and gear 51 / 176 at the plate, the turned part at (600, 450, 150) 17 / 2,723 |
| six digits (`%.5e`) | 6 | 8 | most cells fail both ways (8,000 to 13,000 faces for the rounded box, the domed part and the combo); bracket 623 / 17 and perforated 7,484 / 70 at (600, 450, 150) |

With nine digits or more the new way finds the faces of the control at every place. With fewer the
numbers carry a noise (half a step: 5e-5 at these sizes) that is as large as the tolerance of the
recognition, and whether a face comes together is decided by how that noise falls. The old way was
no better, it was differently lucky: the turned part written with seven digits comes to 17 faces at
the origin and at (600, 450, 150), to 2,744 at (130, 90, 60), 1,535 at (310, 250, 90) and 777 at
(1500, 900, 400); the new way to 17 at the origin and to 2,200 to 3,100 anywhere else. Two of the
cells that the new way loses are the combo and the gear at the plate: their first look has a
tolerance of 6.7e-5 against a noise of up to 8.7e-5, and the second look at 2e-4 (the digits) does
not find clearly fewer regions. In the turned part at 600 mm the second look does find 17 faces,
and `build_faces` throws them away because the largest distance of a vertex from them is 1.4e-3
(the corners of tilted planes made from noisy planes), more than the tolerance; the old way had a
first tolerance of 2.4e-4 there and no such check. That check is the business of the recognition
(`solid.rs`), not of the position.

## 5. In progress and not done

Nothing is in progress: the audit, the position of text files and the cavities in the interfaces are
merged. What follows is what was not verified, what was left undone on purpose, and the real files
that would settle the first.

### Not verified

* **Only the Bambu Studio model B is a real 3MF.** Everything else about the slicers (the modifiers,
  volumes and instances of PrusaSlicer, the frame of Cura, the parts of Orca and Bambu Studio, the
  negative parts, the copies, the items that are not printable) was written from the programs'
  sources and documentation and checked on the 14 packages of `scripts/make_3mf_slicers.py`. A real
  file may differ in an id, a name or a unit that the sources do not show.
* **No STEP file of this work was opened in Fusion.** OpenCASCADE judged them: the 88 conversions
  of `regress.sh` and 20 ASCII conversions at far places (section 4). The faces are the same, in
  the same places, with numbers that are closer to the file's, but that is not Fusion.
* **The window was never seen on a screen.** The notice and the note about cavities are checked as
  data and in frame tests, in every language; the texts are machine-made and no native speaker has
  read them.
* **Text with seven digits or fewer is a toss-up** (section 4): the position cannot give back digits
  that the file does not have.

### Not done, on purpose

* The row of the queue does not say that something was left out (its tooltip does): no new text.
* The notice for an item that the person marked not printable says "supports, surfaces, helpers",
  the existing text for what is left out; a better wording would be a new text.
* A negative volume is refused, not applied: the slicer subtracts it only when it slices.
* OBJ keeps its numbers as `f32` (the format is on hold). Binary STL and PLY `float`s cannot be
  helped: the noise is in the file.
* `Mesh::offset` is public data of a public struct: a program that reads `LoadedModel::mesh`
  and compares it with the faces must add it. The window draws the mesh in its own frame, which is
  what it needs.

### Real files that would settle it

Each one is worth a few minutes of the maintainer's time and none needs to be large:

1. A **PrusaSlicer** project saved as `.3mf` with one object that has a *modifier* (Add modifier:
   a box over part of it) and, in a second file, one with a *negative volume*. The first must
   convert without the box (a notice counts it left out), the second must be refused by name. This
   is the case where the old reader gave a wrong solid without a word.
2. An **OrcaSlicer or Bambu Studio** project with an object of two parts, one of them a
   *modifier* (Add part > modifier), and another with a *negative part*. The ids of the parts in
   `Metadata/model_settings.config` and of the mesh objects were assumed to agree (they do in the
   one-part file we have).
3. A **Cura** `.3mf` of a part rotated and moved on the plate, to see the quarter turn of its
   frame in a real file.
4. Any **3MF with two copies of an object** and one with an item the person marked not printable
   (Bambu/Orca: the checkbox on the object in the plate list), to see `printable="0"` as written.
5. A **Fusion 360** or **3D Builder** `.3mf`, which the audit did not look at at all (no
   slicer metadata; the plain layout).
