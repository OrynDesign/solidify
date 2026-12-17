# Several objects in one file: feasibility study, the input side and the core

The way IN (formats, how objects are found, the data model, the processing per object), written before the feature was built, from measurements on
the program of 2026-11-13. A second study, `multi-object-output-study.md`, covers the way OUT (the STEP, the names, the command line, the batch, the window). The request:
*import files that hold several objects, and let the user choose whether the output has the objects separate or all together.*

**What was built.** The command line and the batch, as section 5 (b) and section 6 propose: `load_objects()` reads a 3MF (each item of the build), an OBJ (each `o` block)
and an ASCII STL (each `solid` block) as a list of objects, each a complete model with its number and name, repaired and recognised on its own; the failure policy of 6.3
(together: all or nothing; separate: the others go on) and `--objects together|separate`, `together` the default. A block of an OBJ or an ASCII STL that is no solid alone is
joined with the other such blocks when the union is a solid (4.4). A file of more than 1,000 objects is refused with the number it holds. **Not built:** the window (it refuses a 3MF or OBJ of several objects),
the pieces of a binary STL or a PLY as objects (section 7), the `Frame` and the fields `instance_of`, `parts` and `placement` of section 5 and 6.4 (the position of an object is kept
apart in `Mesh::offset`), the preview `together()`, an overlap notice. What the program does is told by [Files with several objects](../usage.md#files-with-several-objects);
where this text differs, that page holds.

**Evidence tags.** `[S]` measured by a spike of this study on the program of 2026-11-13 (scratch code that is not in the repository; STEP files judged by
OpenCASCADE where it says so). `[C]` read in the code of that day (its `file:line` pointers are of that code). `[V]` read in a public specification.
`[?]` not verified. Times are from a shared server at load 50 to 55 (absolute numbers are high, ratios hold).

## 1. Answer in short

- **Feasible, and the core part is small.** The 3MF reader already walks every build item and every component and collects
  each placed mesh; it refuses only at the end (`threemf/mod.rs:109-123`). A prototype in a scratch copy of the crate that
  reads all objects, with names, part numbers and instances, is about 130 lines in two files; one that joins per-object results
  into one STEP is about 90 (`Brep::append` and a joint export) [S]. The OBJ reader already counts its `o` blocks (the ASCII STL reader skips its
  `solid` lines and would have to note them). For STL and PLY (a plate is one mesh) the objects are the connected pieces, and that needs one
  extra step, a nesting check, because splitting naively gave **wrong solids with a +134.6% volume** [S].
- **Recommendation (section 5).** A new `load_objects()` returns a list of objects, each a complete `LoadedModel`; `load()`
  does not change. "Separate" runs the existing pipeline per object. "Together" is a choice of the output: the objects, each
  recognised on its own, written to one file. Merging the meshes first (the free way, through the multi-shell export) works
  on clean plates but **couples the objects**: a file that should have 32 faces came out with 8,212 when a 10 mm cube sat 1,000 mm away [S].
- **Per object costs nothing**: 200 CAD-like parts in 0.46 s as 200 files, 0.32 s as one file; 0.2 ms per extra file; 4 to 10
  times less peak memory [S].
- **One thing to decide early (section 6.4):** the recognition of that day depended on where a part sat, not monotonically
  (a part at x = 200 mm lost its 29 faces, at 0, 50, 100, 300 mm it did not) [S]. A 3MF keeps the placement apart from the
  geometry; separate results must be able to use that. (Since 2026-11-16 the readers of ASCII STL, PLY text and 3MF keep it apart
  as `Mesh::offset`, `position.rs`; 4.6 says what is left.)

## 2. Vocabulary

**Object**: what the file says is one thing (3MF build item, OBJ `o` block, ASCII STL `solid` block). **Part**: a mesh inside
an object (3MF components); an object may have several. **Instance**: one placement of an object resource (the same resource
can be placed many times). **Shell**: an edge-connected set of triangles (`Topology::shells`, `MeshReport::shells`).
**Piece**: the only kind of "object" in STL and PLY: an outward shell plus the inward shells it encloses (its cavities).
**Solid**: what the STEP writer writes for a shell (`MANIFOLD_SOLID_BREP`). One object is one or more solids.

## 3. What each format carries

| Format | An "object" is | Found by | Name | Transform | Unit |
|---|---|---|---|---|---|
| 3MF | a build `<item>` that places an object (a mesh, or components: an assembly) | items of `<build>` in document order, components followed (`collect`, `mod.rs:213`) | `<object name>`, item `partnumber` (neither read today [C]) | item and component transforms, composed, applied in `f64`; a mirror turns the winding | one per model (`unit`, default mm); parts in another unit are refused |
| 3MF, production | the same, the resource lives in another model part (`p:path`) | root build only: child builds are ignored [V] | as above | as above | same unit in all parts |
| OBJ | an `o` block that has faces; `g` is no object (maintainer); `usemtl` and `mtllib` are ignored | `o` lines; faces before the first `o` are one block | text after `o` | none (world numbers) | none |
| PLY | none: one object per file by definition, no instances or hierarchy [V] | connected pieces only | none | none | none |
| STL binary | none (80-byte header, vendor text) | connected pieces only | none reliable | none | none |
| STL ASCII | a `solid ... endsolid` block; a de-facto extension: the original format has one, Moldflow's docs say one, three.js and admesh accept several [V, via search] | `solid` lines; today the blocks are merged **and welded together** [C, S] | the text after `solid` | none | none |

3MF details. Types [V core spec 1.4.0]: `model` is the part; `solidsupport` follows the mesh rules but a consumer may ignore it;
`support` must not be filled; `surface` is exempt from the mesh rules; `other` must not be in the build. The reader keeps
`model` only (`is_model`, `model.rs:376`) and counts the rest in `Warning::SkippedObjects` [C]; a resource that no item places is not
output [V], as today [S]. The same resource placed N times is N instances [S] (a file of one resource placed by three items: "holds 3 objects").
An **assembly** (one item, two components) was counted as 2 objects then [S, and a test
pinned "three components is three objects"]; it is now one object of two shells (D3). The spec says overlapping items and components must be
**united** by the consumer [V]; Solidify has no boolean kernel (section 8). `Title` names the document, not an object. A mesh with no triangles counts as an object today
[S: a file of a good mesh and an empty one "holds 2 objects"]. Slicer projects keep names and part ranges also in vendor files (`Metadata/*.config`) [?].

## 4. What the spikes showed

### 4.1 "Together" by merging the objects into one mesh (the free way)

Thirteen scenarios, each three ways: *weld* (all triangles in one mesh welded by position, which is what an STL plate
is), *concat* (each object welded alone, then joined with moved indices: what a 3MF merge would be), and *each* object
alone. Every file that was written was read by OpenCASCADE: valid every time, with the expected solids and volume except the two
*weld* rows marked below [S].

| Scenario | weld (STL plate) | concat (3MF) | each alone |
|---|---|---|---|
| 01 three cubes apart | 3 solids | 3 | 3 files |
| 02 two cubes sharing a face, same diagonal | repair cancels the shared face: **ONE solid**, the objects are lost | 2 | 2 |
| 03 sharing a face, other diagonal; 04 sharing an edge | **refused**, 4 and 1 non-manifold edges | 2 | 2 |
| 05 meeting at a corner | 2 | 2 | 2 |
| 06 a ball floating in the cavity of a hollow box | refused (cavity) | refused | ball converts, box refused (cavity) |
| 07 a ball inside a solid cube | 2 solids, volumes overlap | same | same |
| 08 one inverted cube of three | 3 (the repair turns 12 triangles) | 3 | 3 (notice "turned inside out") |
| 09 an inverted ball inside a cube (a broken object, not a cavity) | **refused** | **refused** | 2: the ball is turned |
| 10 one cube twice, apart | 2 | 2 | 2 |
| 11 one cube twice, same place | **ONE solid**, volume 1,000 not 2,000, no word | 2 coincident | 2 |
| 12 two cubes + a sphere with a 300-corner hole | **everything refused**, "300 boundary edges" without saying where | same | 2 convert, the third refused with its reason |
| 13 two cubes + a cube with a face missing | 3 (hole closed) | 3 | 3 |

Welding across objects fuses or refuses touching objects and drops duplicates silently. Concatenation avoids that. Both
refuse the whole file when one object is bad, and treat any inverted object inside another as a cavity.

### 4.2 Merging couples the objects (tolerance, "flat", repair)

A CAD-like part at the origin, alone and with a 10 mm cube (6 faces) placed far away, one file, concat [S]:

| Part | alone | cube at x=100 | 1,000 | 10,000 | 100,000 | 1,000,000 |
|---|---|---|---|---|---|---|
| rounded box (26 faces) | 26 | 32 | **8,212**, dev 3.8e-3 | **5,557**, dev 3.8e-2 | refused: "1 of 2 shells are flat" | "OK", 2,132 faces, 7,296 triangles removed |
| bracket (17) | 17 | 23 | 23 | 23 | refused | "OK", 249 faces |
| domed (29) | 29 | 35 | 35 | 35 | refused | "OK", 485 faces |

Causes [C]: the planar tolerance is 4 ulp of the **largest coordinate of the whole model** (`planar.rs:154`); a shell is "flat"
below 1e-12 of the cube of the **whole** model's size (`solid.rs:20`); the repair welds at 1e-5 of the whole diagonal
(`repair.rs:35`), 10 mm at 1,000,000 mm, and then the small parts are destroyed and reported as converted. With the objects
processed each on its own the same file gives 26 + 6 faces; joining the per-object B-reps gave 32 faces, dev 2.0e-6 (OpenCASCADE:
valid, same volume as separate); merging the meshes gave 8,212 faces, volume -0.0075% [S, prototype].

### 4.3 STL and PLY plates: stray pieces and nesting

- A floating triangle: today the repair removes it. A loose quad (2 triangles): the repair closes it as a flat pillow and **the
  whole plate is refused** ("1 of 6 shells are flat"). Split first: 5 of 5 good objects convert, the quad fails alone [S].
- A hollow box (outer 40 mm, cavity 30 mm) with a ball in the cavity and a cube, in ONE STL. Then: refused (an inward shell; cavities are supported since, `nesting.rs`).
  **Naive split by connected pieces: four "valid" solids, total volume 94,110 against a true 40,110 (+134.6%)**: the outer wall
  became a full cube and the cavity wall was "turned inside out" into a solid of 27,000. With a nesting check (an inward piece
  belongs to the outward piece that encloses it, by ray parity, as `repair.rs` did then) there are 3 objects: the hollow one refused
  as then, the ball and the cube convert (the check took 0.02 ms) [S]. Splitting needs the check, or must not split when any
  shell faces inwards.

### 4.4 OBJ and ASCII STL

Per `o` block, from my own reader prototype on generated files [S]: two cubes with their own vertices: both ways fine. Two cubes
sharing a face and one vertex pool: each converts alone, merged by index is **refused**. **One cube written as two `o` blocks**
(5 faces and 1 face, shared vertices): alone, one is closed by the repair and the other fails; merged by index, a closed cube.
A rule that covers it: *objects that are open alone but closed together (0 boundary edges in the union) are one object.* ASCII
STL, two touching cubes as two `solid` blocks: the reader welds the blocks (24 triangles, 12 vertices) and the file is
refused; block by block both convert.

### 4.5 Cost (release, opt-level 3, minimum of three runs; `merged` = one file, `each` = one file per object)

| Objects x triangles | split | merged: time, peak | each: time, peak |
|---|---|---|---|
| 1,000 pins x 64 = 64,000 | 0.016 s | 0.14 s, 19 MB | 0.33 s, 5 MB (1,000 files) |
| 100 brackets x 636 = 63,600 | 0.013 s | 0.16 s, 18 MB | 0.19 s, 5 MB |
| 200 brackets x 636 = 127,200 | 0.040 s | 0.32 s, 31 MB | 0.46 s, 6 MB |
| 1 / 10 / 100 / 1,000 UV spheres, about 190,000 in all | 0.08 / 0.07 / 0.06 / 0.03 s | 1.3 / 2.1 / 1.9 / 1.0 s, 61 / 93 / 87 / 51 MB | 1.3 / 1.8 / 1.3 / 1.4 s, 57 / 17 / 9 / 7 MB |

Splitting costs 0.3 to 0.4 microseconds per triangle (the method of `analyze`); each extra file about 0.2 ms (write and rename). The sphere rows are
the worst case (an unrecognised sphere is 10,000 faces and 100 MB of STEP: the writer dominates). OpenCASCADE: 10 and 100 brackets and 100 pins, as one
file with N solids and as N files, all valid, equal total volume. Reading a 60-object 3MF (plain or production layout): 15 ms [S].

### 4.6 The position of a part matters (behaviour of that day, found on the way)

The real CLI on one STL (`rounded_box` and `domed`, 9,460 and 13,963 triangles) moved along x [S]: 26 and 29 faces at 0, 50, 100,
300, 500 mm; **8,764 and 8,745 faces at 200 mm**; the rounded box also 8,198 at 1,000 and 5,498 at 10,000. The flat-face stage already differed (with `--planar`, an option since removed:
572 flat faces at 200 mm against 390 at 0): the tolerance, 4 ulp of the largest coordinate, merges facets of the fillets into flat faces and breaks the strips of the cylinders. On a 3MF bed with objects at 7 places, converted separately in
world coordinates, the two domed parts at x = 200 came out as 8,748 and 8,746 faces; **with each object in its own frame (the translation of its placement left out) all
seven were 26 or 29 faces and the run took 0.22 s instead of 0.40 s**; with the placement baked into the vertices (identity transforms, six
decimals) world coordinates lost the same two objects (8,744 faces each) and recentring every object on its box in `f64` before the rounding fixed all
seven (0.22 s instead of 0.38 s) [S, prototype]. Binary STL and PLY have no source finer than `f32`: moving them would not remove their noise. Today (2026-12-09) the two STL parts give
26 and 29 faces at 0, 50, 100, 200, 300 and 500 mm, 2,578 and 45 at 1,000 mm, 5,331 and 5,144 at 10,000 mm.

## 5. The data model for the core

| Option | What it is | Consequences |
|---|---|---|
| (a) `LoadedModel.objects: Vec<Object>` | one struct holds all | every consumer must choose an object: 13 files name the type, 69 times (CLI `main.rs:329-693`, window `app.rs:169,827`, `viewer.rs:361`, `inspect.rs`, `inspector.rs:134`, `batch.rs:795`, `repair.rs:113`, `solid.rs:173`, `inspect.rs:294`); the fields `mesh` and `report`, read in all of them, would become lists or a merged view. `repair`, `prepare`, `analyse` and `export_with` all mean "one mesh and its facts". |
| (b) `load_objects()` returns a list of complete `LoadedModel`s | **recommended** | additive: `load()` and its ~10 tests of the refusal stay valid (`obj/tests.rs:181,212,401`, `threemf/tests.rs:325-363`, `queue_view.rs:803,874`, `i18n/mod.rs:445`, `error.rs`); every function that takes `&LoadedModel` works per object unchanged [S]; "together" is a function of the list |
| (c) an option `Objects::{Together, Separate}` on the load | decides at the reader | too early: the STL/PLY objects exist only after the mesh is welded; the window needs the list and the merged view (preview); a loader that merges by itself contradicts "must never happen silently" (`threemf/mod.rs:16`) |

Shape of (b): `load_objects(path) -> ObjectFile { path, format, stl_kind, declared_unit, warnings (file level), objects: Vec<LoadedModel> }`, and
`LoadedModel` gets ONE new field, `object: Option<ObjectInfo { number, count, name, part_number, instance_of, parts, placement: Option<[f64; 12]> }>` (`None`
from `load()` and for a file of one object), so that `export_with`, `analyse` and the reports take the name and the place in the file from the model alone (today
`part_name(&path)`: `convert.rs:247`, `inspect.rs:635,669`). That touches 6 struct literals (`convert.rs` x4, `repair.rs:125`, `testutil.rs:589`).
`ObjectFile::together() -> LoadedModel` (concatenated, nothing welded) is for the window's preview only. The 3MF reader can place one resource 100,000 times
(`MAX_INSTANCES`): the list must be capped or built on demand (the prototype builds all and groups in O(items x instances); the real one groups while it collects).

**What breaks.** Nothing is removed. Public API: additive (`threemf::parse_objects` beside `parse`; `Parsed3mf`, `ParsedObj` keep their shape;
`Error::SeveralObjects` stays the error of `load()`). JSON face report v1: one report per object, `model.file` is that result; a new key `object`
at the end of `model` needs no new version (`inspect-design.md:103`) but the test that pins the order of keys changes. Summary v1
(`batch::COLUMNS`, 19): one row per result and a new last column `object`; the totals stay per file. Texts: each new `Warning`, `Error` or
`Msg` is 17 machine translations and the font check; mine are about 5 to 8 (objects left out, empty objects, stray pieces left out, objects
that close together, an object failed, overlap); the labels of the output side come on top.

## 6. Processing per object

**6.1 What runs per object (all existing code, unchanged).** Welding (by the reader, per object); `analyze`; `export_blockers` and `repair` (only when
something blocks; tolerance from the object's own box); `prepare` (orientation, flat and inward shells, from its own size); the recognition (planar
tolerance from its own coordinates, surfaces, `regular::align`, deviation); `analyse` (face report); `export_with`. **Shared by the file:** path,
format, the unit (one per file: 3MF declares one, the rest the user chooses), the file-level warnings, the output options.

**6.2 Driver.** The loop of `batch::convert_into` without `load`: for each object `repair` (it does nothing when nothing blocks) and `export_with_fit`. My
`pipeline()` is that, 50 lines, and ran the 13 scenarios x 3 ways on the unchanged library [S].

**6.3 Failure policy (proposal).** Damage of the *file* (ZIP, XML, an index out of range, `Content::Nothing`) is an error of the whole file, as today.
A problem of one *object* (open, flat, cavity, a transform that flattens it) is that object's result. **Separate:** the others convert, every failed
object is listed with its reason (scenario 12: 2 of 3), exit code 1 if any failed (the batch rule). **Together:** all or nothing, and the error names
the objects (today's merged error does not). An empty object is left out with a notice (today it counts as an object); `support`, `solidsupport`,
`surface` are left out with the existing notice; instances are not collapsed; a cap on results for "separate" (the 3MF limit is 100,000 instances).

**6.4 Placement (a proposal, not built as written).** 3MF keeps an object's coordinates and its placement apart, as STEP's assembly keeps a product and its placement; the reader applied the
build transform in `f64` and rounded to `f32` at the plate position, which is where 4.6 loses the faces (it now keeps the translation apart, in `Mesh::offset`). Proposal: `ObjectInfo.placement` always delivered;
`load_objects(path, Frame::{World, Own})`, `World` the default (today's numbers); `Own` brings each object to the centre of its box in `f64` before the numbers
are rounded, whatever the layout (about 15 lines in `mesh_of`, prototyped; the shift is the `placement`). The other study proposes to keep positions and
offer no own origin, because one `f32` step at bed size is 3e-5 mm: true of the deviation, not of the recognition (4.6). An assembly output would meet both
wishes (parts in their own frames, placements in the file). For the other formats nothing changes, except that text files could be read in `f64` too (done since for ASCII STL and PLY text; OBJ keeps `f32`).

## 7. STL and PLY plates (not built)

- Pieces are found as `analyze` finds shells; numbered by first triangle (file order, as `Topology::build` does: deterministic). Ordering by position
  is not needed: the summary lists each piece's box and volume. Names: `object-1..n`.
- **Rule 1: a piece of fewer than 4 triangles is no object** (a closed solid needs 4; [V] 3MF spec, via `input-formats-study.md`); it is counted in
  a notice. It covers the floating triangle and the loose quad; anything larger that fails is a failed object, visible, never dropped silently.
- **Rule 2: nesting before splitting** (4.3). Phase 4a: if any shell faces inwards, do not split (today's behaviour). Phase 4b: group inward pieces
  with their enclosing piece; outward pieces inside a cavity or inside another solid are objects of their own (a notice for the overlap).
- Hollow objects stay refused (cavities are another feature); the others of the plate convert. With ONE piece the choice changes nothing.

## 8. Decisions, risks, what I would not do

**For the maintainer** (the program took D1, D2, D6 and D9 as leaned, D3 as one object of several shells and D8 as a cap of 1,000 above which a file is refused; the decisions of the maintainer are in section 9 of the output study). D1 default of the choice (lean: together). D2 instances: one result per placement (lean) or collapsed. D3 an assembly (one item, several
components): one object with several solids (lean: the item is what the slicer lists) or one object per component. D4 stray pieces: Rule 1, otherwise
a visible failed object. D5 hollow parts stay refused in plates. D6 together with a failed object: all or nothing (lean). D7 placement of separate results (6.4).
D8 a cap on results, for example 1,000, above which "separate" must be asked for. D9 `load()` keeps refusing several objects (lean).

**Risks.** R1 no real multi-object file from a slicer, a CAD program or a scanner was available: every input was generated [?]. R2 the recognition depends on
the position (4.6), so some objects of a real bed may convert badly whatever we do here. R3 STL ASCII with several solids is a de-facto extension, sources
disagree. R4 objects that only close together (OBJ blocks) need the rule of 4.4. R5 3MF unites overlapping items; we write bodies and say so. R6 the summary and report
formats are read by scripts: new columns last, version unchanged.

**I would not:** unite or glue touching objects (no boolean kernel; weld-merging does it by accident, scenarios 02 and 11); weld vertices across objects of a 3MF;
split a connected mesh into parts by geometry; support cavities inside this feature; read vendor side files in version 1; recentre `f32` plates;
drop duplicates silently; build the window's object list before the command line is agreed.

**Not verified.** Fusion (nothing here opens STEP in Fusion); any real multi-object file; the window;
the exact cause of 4.6 (only located); ASCII-STL multi-solid conventions beyond the sources cited; the vendor layouts of Bambu and Prusa.
