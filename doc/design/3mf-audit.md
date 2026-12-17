# The 3MF reader against the files that slicers write, and the position of text files

> Local names in this page: model A is a sculpted articulated figure in a slicer 3MF (4 solids and 1 void). The models are not part of the repository: see [models.md](../models.md).

An audit of the reader against the layouts that slicers write, prompted by the maintainer's own 3MF
(model A, written by Bambu Studio), and the second thing the task asked for: the position of the
files whose numbers are text. Measured with the release command line and `cargo test`; what was NOT checked against a real file is said
in each place.

## 1. How the audit was done

The only real slicer file is model A. For the others the layouts were written down from the public sources and documentation of the
programs (PrusaSlicer's and OrcaSlicer's `3mf.cpp`, Cura's writer, the production extension) and written as small packages by
`scripts/make_3mf_slicers.py`: 14 cases, each with the files its program puts around the model (settings, pictures, relationships,
UUIDs) and each with a promise of what a reader must do. `python scripts/make_3mf_slicers.py OUT --check path/to/solidify` runs
`solidify info` over them and compares the bounding box, the triangles, the verdict and the words of the refusal with the promise; the
same layouts are built in code by `threemf/slicer_tests.rs`. Before the audit 5 of the 14 differed from their promise; now none does.

## 2. What the reader does with a slicer's file

| What the file has | Result |
|---|---|
| The real Bambu layout (mesh object, an object that only holds a component with a tiny translation, the item with the translation of the plate, `printable="1"`, `paint_color`, `BambuStudio:` metadata, settings, pictures); the same with the production extension (`p:path`, `p:UUID`, `requiredextensions="p"`, the meshes in `3D/Objects/object_1.model`); an item that names a file of its own | read; the object stands where the build puts it |
| PrusaSlicer (one mesh, `Slic3r_PE*.config`, an item with the translation of the bed); Cura (the mesh in its y-up frame, a quarter turn in the item) | read |
| A mirrored build transform; mirrors in components and components of components, any number | read; the winding follows the determinant of the composed transform, so the solid faces outwards in every case |
| Colours, materials, `pid`/`pindex`, thumbnails, `<metadatagroup>`, a byte order mark, comments; slicer settings (`project_settings.config`, `slice_info.config`) | ignored / never opened |
| A modifier or a support blocker/enforcer (a part of a Bambu/Orca object, a volume of a PrusaSlicer object) | **left out and counted** (`Warning::SkippedObjects`) |
| A negative volume or part (a cut that the slicer makes only when it slices) | **refused by name** ("this 3MF file uses negative volumes ... which is not supported yet") |
| An item with `printable="0"` | **left out and counted**; a build of nothing else is refused with a message that says so |
| Several items, copies, instances, one mesh used by two components, an object of several normal parts | refused with their number ("holds 2 objects ...") |
| Parts in different units, a required extension that would change the solid (beams, slices, booleans...), a transform that flattens the object, a cycle of components, a triangle that names a missing vertex | refused with a message that names it |

**What the person reads when something is left out** (it is never silent): the count goes in `Warning::SkippedObjects` (the variant and
its generic text "objects that are not part of the model (supports, surfaces, helpers) were left out: N" were there for supports and
helper objects), which every interface shows: the command line before the `Wrote ...` line (`info`: a `Warning` line), the card of the
loaded model (an orange row) and the card of the result (a note), the tooltip of a queue row. A negative volume is not left out but refused,
by name.

## 3. What was wrong, and is fixed

1. **PrusaSlicer's modifiers became part of the solid, silently.** PrusaSlicer keeps ONE mesh per object with the triangles of all its
   volumes one after the other, and says which are modifiers, supports or cuts only in `Metadata/Slic3r_PE_model.config`
   (`firstid`..`lastid`, `volume_type`). Without it a box that sticks out of the part became a second shell: the audit case converted into
   a solid 12 mm tall instead of 6 mm, with no warning.
2. Bambu's and Orca's modifier and support parts were refused as "2 objects" (the kind of each part is in
   `Metadata/model_settings.config`, `subtype`); a negative volume was read as one more shell (PrusaSlicer) or refused as "2 objects"
   (Bambu); `printable="0"` was not read, so two copies of an object, one of them not printed, looked like two objects.

The fix is `threemf/slicer.rs` (the two settings files, at most 8 MB, no DOCTYPE, bounded work; a file that cannot be read means "no
hints") and a few lines in `threemf/mod.rs`. The words of the slicers are matched loosely (`negative` is a cut; `modifier`, `support`,
`blocker`, `enforcer` are helpers) because the exact strings of every version are not known.

## 4. The position of a text file

A mesh keeps its corners as `f32`, whose steps grow with the size of the number: 7.6e-6 at 100 mm, 1.5e-5 at 150, 6e-5 at 600. The
recognition's tolerance follows the largest coordinate (4 ulp, `planar.rs`), so a part far from the origin is recognised from coarser
numbers with a coarser tolerance. Four of the six real STL files sit 100 to 600 mm from the origin, and model A is moved by the build
item before the rounding. Synthetic parts written as text (six decimals) read the old way (every number rounded to `f32` where it stands:
what a binary file holds) and the new way:

| part | at the origin | at (128, 128, 20) | at (600, -250, 15) | at (1000, 1000, 1000) |
|---|---|---|---|---|
| rounded box 40 x 30 x 10, about 10,000 triangles | 26 | 26 | **8,510** (new: 26) | **8,438** (new: 26) |
| pin of radius 5, 720 sides | 3 | 3 | 3 | **408** (new: 3) |
| pin of radius 30, 2,000 sides | 3 | 3 | **1,234** (new: 3) | 866 (new: 3) |

**What was done** (the mechanism is in [Architecture](../architecture.md) and [How it works](../how-it-works.md)): a round centre is
subtracted and kept in `Mesh::offset`, the recognition works on the small, finely rounded numbers, and `Solid::placed_brep` moves the
finished faces back. Details worth remembering: a model is far on an axis when its largest coordinate there is more than twice its size;
the centre is the middle of the box rounded to a power of ten of the size of the part (55 mm gives 10), so a number that was round in
the file stays round; in a 3MF the translation of the build item is kept apart, exactly, as the offset; `Mesh::resolution` is still
counted at the size of the ORIGINAL numbers; the coordinates of the faces are written within about 1e-7 of the size of the part (a box
of 12.3 mm at x = 600 within 2e-6 of the file's numbers; rounded to `f32` where it stood, up to 3e-5). The numbers of ASCII STL and PLY
text are now parsed as `f64` and rounded once, which differs by one step of an `f32` in about one number of 10^9.

**On the real models:** the six STL files are binary and not touched. Model A (item at 128, 128, 20 on the plate) is 154,970 faces
with 588 planes read the old way and 155,389 with 210 read the new way; with its item moved to the origin it is 155,389 and 210 with
either reader, so the result no longer depends on where the part sits. It is a free-form figure: what changes is only how many pairs of
triangles pass for a plane (the tolerance is 3e-5 about its own origin against 6e-5 at the plate).

**Text with few digits: a gain where the numbers are good, a toss-up where they are not.** Ten parts of `make_parts.py` written as ASCII
STL with different digits, at their own place, at (130, 90, 60) and at (600, 450, 150), read both ways (20 cells each): with nine digits or
more the new way finds the faces of the control at every place (one cell better, none worse); with seven digits it is fewer faces in 4
cells and more in 2; with four decimals 3 and 3; with six significant digits most cells fail both ways. With fewer digits the numbers carry
a noise (half a step: 5e-5 at these sizes) as large as the tolerance of the recognition, and whether a face comes together is decided by
how it falls. The old way was no better, it was differently lucky (the turned part with seven digits: 17 faces at the origin and at
(600, 450, 150), 2,744 at (130, 90, 60), 777 at (1500, 900, 400)). In the turned part at 600 mm the second look does find 17 faces, and
`build_faces` throws them away because the largest distance of a vertex from them is 1.4e-3, more than the tolerance (the old way had a
first tolerance of 2.4e-4 there and no such check): that check is the business of the recognition (`solid.rs`), not of the position.
OpenCASCADE judged 20 files written with seven digits at two far places valid.

## 5. Not verified, and not done on purpose

- **Only the Bambu Studio model A is a real 3MF.** Everything else about the slicers (modifiers, volumes and instances of PrusaSlicer, the
  frame of Cura, the parts of Orca and Bambu Studio, negative parts, copies, items not printable) comes from the programs' sources and
  the 14 packages; a real file may differ in an id, a name or a unit the sources do not show. In particular that the `id` of a `<part>`
  in `model_settings.config` is the id of the mesh object that the object's component points at (it is in the real file, where both are
  1) was read from the exporters' code, not seen with two parts.
- No STEP file of this work was opened in Fusion (OpenCASCADE judged them); the notice about left-out objects was checked as data and in
  frame tests in every language, the texts are machine-made.
- **On purpose:** the row of the queue does not say that something was left out (its tooltip does); the notice for an item marked not
  printable says "supports, surfaces, helpers", the existing text (a better wording would be a new text); a negative volume is refused, not
  applied; OBJ keeps `f32` (the format is on hold); binary STL and PLY `float`s cannot be helped, the noise is in the file; `Mesh::offset`
  is public data (a program that compares `LoadedModel::mesh` with the faces must add it).

## Real files that would settle it

Each is worth a few minutes of the maintainer's time and none needs to be large:

1. A **PrusaSlicer** project saved as `.3mf` with one object that has a *modifier* (Add modifier: a box over part of it) and, in a second
   file, one with a *negative volume*: the first must convert without the box (a notice counts it left out), the second must be refused by
   name. This is the case where the old reader gave a wrong solid without a word.
2. An **OrcaSlicer or Bambu Studio** project with an object of two parts, one a *modifier* (Add part > modifier), and another with a
   *negative part* (the ids of the parts and of the mesh objects were assumed to agree).
3. A **Cura** `.3mf` of a part rotated and moved on the plate, to see the quarter turn of its frame in a real file.
4. Any **3MF with two copies of an object** and one with an item marked not printable (Bambu/Orca: the checkbox on the object in the plate
   list), to see `printable="0"` as written.
5. A **Fusion 360** or **3D Builder** `.3mf`, which the audit did not look at at all (no slicer metadata; the plain layout).
