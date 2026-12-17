# Several objects in one file: the output side (feasibility study)

Written on 2026-11-13, before the feature was built; the spikes (scratch code and files) are not in the repository. The maintainer asked that a file with
**several objects** can be imported and that the user **chooses** whether the output has the objects **separate** or **together**. This note is what came out (STEP, names,
command line, batch, reports, window); the input side and the core data model are in `multi-object-input-study.md`. Evidence: **[M]** measured in a spike on the program of
2026-11-13, **[C]** read in the code of that day (its `file:line` pointers are of that code), **[W]** only a web-search summary (Autodesk's pages answered HTTP 403: not opened),
**[K]** my knowledge, **[?]** not verified.

**What was built.** `--objects together|separate`, `together` the default (decision 1 of section 9); the joint writer (one product with the solids of every object, each B-rep
kept whole; the file declares the uncertainty of its worst object); `separate` writes the files next to one another as `<model>-<object>.step` (decision 2 of section 9, not the
folder per model that sections 5 and 6 recommend); the batch table has an *Object* column, the summary three columns at the end (`object`, `object_number`, `objects`) and `partial`
and `results` in its totals; `info` lists the objects; `-o` and `--report` are refused with `separate`; a face report for each object of a file written separately, none for a file
written together. **Not built:** the window (section 7; it still refuses a 3MF or OBJ of several objects), the assembly (b) (decision 4), `--nurbs` and `--blends` with several
objects. Where the text below differs from section 9, section 9 holds; [Files with several objects](../usage.md#files-with-several-objects) tells what the program does.

## 1. Summary

- **Feasible; the writer already does the hard part** (one product with N solids, `Solid::shells()`, [C]). **Together** = ONE product, N
  `MANIFOLD_SOLID_BREP` named after their objects, **each object recognised and aligned on its own and then joined** (`Brep::concat`, 86 lines,
  prototyped [M]), not by merging the meshes (section 3). **Separate** = one STEP per object (section 9: next to one another as `<model>-<object>.step`; the study first proposed a folder `<model>/`).
- `--objects separate|together`, **default `together`** (one input, one output; STL plates unchanged), with a notice, never silent. Window: a
  remembered setting plus two radio buttons that appear when the file has several objects.
- **The position of an object changed what the recogniser made of it**: measured, 26-29 faces became about 8,750 at some positions, and a plate
  puts objects anywhere (section 4; the input study found it too); recentring each object before the `f32` rounding is the remedy that works (done since
  2026-11-16 for ASCII STL, PLY text and 3MF, `position.rs`). An **assembly** (a product per object with placements) is an
  optional later phase: it reads in OpenCASCADE like a file from its own writer [M]; only a test in Fusion can say whether it beats bodies in one
  component. The window is the larger part of the work (section 7).

## 2. How several solids are written, and how a CAD reads them (question 1)

| | (a) one product, N solids | (b) assembly: a product per object | (c) N files |
|---|---|---|---|
| Entities | what the writer does: one `PRODUCT`, one representation with N `MANIFOLD_SOLID_BREP` | per object the 18 entities of a part file (#3-#20); per placement 9 more: `NEXT_ASSEMBLY_USAGE_OCCURRENCE`, `PRODUCT_DEFINITION_SHAPE`, `AXIS2_PLACEMENT_3D` (+point, 2 directions), `ITEM_DEFINED_TRANSFORMATION`, `REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION`, `CONTEXT_DEPENDENT_SHAPE_REPRESENTATION` | today's file, N times |
| OpenCASCADE, plain reader [M] | one compound of N solids at their places | the same compound, placements applied | N solids |
| OpenCASCADE, XDE [M] | one top-level "simple compound" named after the product; **solid names lost**, also when they differ | an **assembly**; components named after the products; locations (0,0,0), (100,0,0), (40,90,0) | N shapes named after their products |
| Fusion | one component, N bodies [K, expected] | N components [W] | N designs (inserted: N components) [K] |
| size, 3 objects / 40 copies of one | 95 KB / 772 KB | 101 KB / **40 KB** (one product, 40 occurrences) | 3 files / 40 files |

**Spike**: bracket, stepped block and gear of `scripts/make_parts.py` at (0,0,0), (100,0,0), (40,90,0), and a pin through the
bracket's bore. (a), (b) with own origins and placements, (b) with plate coordinates and identity placements, and (c) give the same solids in
OpenCASCADE (volumes 46,755.99 / 47,000.00 / 16,812.44, same boxes), valid, and pass the strict Part 21 parser (`steputils`) [M]. A **control**
assembly written by OpenCASCADE's own XDE writer has exactly the entity kinds of mine [M].

**What Fusion does is not known.** Forum posts (search summaries [W]): a STEP assembly arrives as components; component names survive
Fusion -> STEP -> Fusion, body names do not; a reply: no option to import a STEP with components as a multi-body part; one user got bodies, no
components, from an Inventor file; in the API forum an imported STEP lands in an occurrence of its own, the bodies one level down. Creo's help
imports a single-part STEP with several solids as an assembly of parts [W]: the importer's policy decides, not the standard. Nothing official was
found on N solids in one product, so the Fusion cells are guesses of medium confidence. **Only the maintainer can settle it: the kit**
(13 STEP files made for this study, not kept in the repository, and named for what they are: 1a-1d one product, 2-3 assemblies, 4 separate, 5-6 a pin in the bore, 0 the
OpenCASCADE control), with File > Open and Insert into current design: what the browser tree shows (one component with bodies, or components), the
names, the positions, the pin in the bore.

**Judgement.** A plate of parts: (a) keeps the layout and is the least surprising (a CAD exports a multi-body part this way [K]); (c) when the
parts are used one by one. An assembly: (b) is the faithful form (placements, instances), (a) is acceptable. Start with (a) and (c); build (b)
only if the Fusion test or the maintainer asks.

## 3. What the writer needs (question 2)

**(a) together.** Missing: a name per solid (`MANIFOLD_SOLID_BREP` takes the product's name, `step/shells.rs`, [C]), the join of objects, an entry
that takes several. Prototype in a patched copy of the core [M]: `StepOptions.solid_names` and `write_parts` (29 lines), `Brep::concat` (86: every
index of an object moves up by what the earlier ones hold; deviation = the largest, which becomes the file's uncertainty `4 x deviation`, at least
1e-7; mean weighted by vertices). Recognition (planes, cylinders, free-form), alignment, tolerance and deviation are **per object** (`Solid::brep`
runs per object); the uncertainty is per file.
- 3 objects: 89 faces, 243 edges, 162 vertices, 3 solids = the merged mesh = the sum of the three alone; valid in OpenCASCADE.
  With **one** object `write_parts` equals `write_step` **byte for byte** (the guard of the single-object path).
- 40 brackets (142,720 triangles, debug build, peak RSS): merged mesh 36.4 MB, 3.25 s; per object and joined 21.0 MB, 2.59 s
  (all `Solid`s kept; each one freed in turn gets near the 9.1 MB of the one-by-one run). Reading time left out.
- **Why not merge the meshes first**: tolerance, alignment and validation work per mesh [C]: `planar::tolerance` is `min(ULPS x eps x
  largest coordinate, a fraction of the SIZE of the mesh)`, `regular::align` shares frames and radii among all shells, `prepare`
  refuses an inward shell that is no cavity of any solid. Merging changes an object's result **in either direction**, by its neighbours. The input study: a cube 1,000 mm
  away turns a 26-face rounded box into 8,212 faces, at 100,000 mm it is refused as flat [M, input study]. Mine: six varied parts (`shaft`, `oval`,
  `domed`, `chamfered`, `filleted`, `rounded_box`) give 93 faces overlapping at the origin; at a 100 mm pitch 97 merged against 8,810 per
  object in place; at 200 mm 16,498 against 8,265 [M]. Per object an object gives what it gives alone: predictable, and a rule to test.

**(b) assembly.** A product block with its own context, units and uncertainty per object (in (a) one noisy object raises the file's
uncertainty for all; here nothing leaks), 9 entities per placement. The writer numbers entities from index tables (`FIXED_ENTITIES = 20`): the
blocks need a size table and the one forward reference (the representation lists all solids) moves to the end. `testkit.rs` (the independent
reader, 2,386 lines) must learn products and placements. About 3-4 days with an XDE check and the Fusion
test. Instances (the `instance_of` of the input study) become one product with N occurrences, 19 times smaller for 40 copies [M]. STL, OBJ and PLY have no
placements: (b) would add names only.

## 4. Placement (question 3)

**Keep the positions in the output.** Dimensions survive any translation; what one destroys is the relation between objects, which in a plate or an
assembly *is* information (a result that keeps it can be moved in the CAD, one that lost it cannot be put back), and "never move the model" is
already a rule (`doc/design/input-formats-study.md`). But **where an object sits changes what the recogniser makes of it** [M, code of that day]: `domed`
alone gives 29 faces at x = 0, 100, 300, 500, 3,000 and at y or z = 150, but **8,185-8,769 faces** at x = 110-210 (11 of 52 positions tried), -250,
1,000 and (100,100,100); `rounded_box` 26 faces, but 8,740-8,762 at x = 150-240 (10 of 52); `filleted` never. The cause was not analysed then: it starts
in the flat regions (`domed` has 575 planar faces at x = 150 against 7 at x = 100), and the tolerance, four units in the last place of the largest
coordinate, was the suspect (confirmed since: `how-it-works.md`, "Where a part sits"). It is older than this feature, but a plate puts objects anywhere. **The input study found the same effect
independently** (`multi-object-input-study.md`, 4.6, same numbers).

**What helps, tried in the copy of the core** [M]: shift the mesh by an offset before `prepare`, recognise there, shift the faces back
(`Brep::translate`, about 50 lines; a vertex of the mesh is snapped again in the original frame, so 175.4 stays 175.4). With the offset at the
**corner** of the box all 21 failing positions recover (29 and 26 faces, written at their place); at its centre only 11 (probably because the
tolerance shrinks below the noise that the far position baked into the `f32` numbers); no shift, 0. But far from the origin a shift does not recover
(x = 1,000 to 100,000: 9,000-13,000 faces against 4,000-8,500 in place) and it **breaks the one far position that works** (x = 3,000: `domed` 29
becomes 13,269, `rounded_box` 26 becomes 9,062). So a shift in the core is no general fix for files whose noise is already in `f32` (binary STL and
PLY): the tolerance rule itself needs a study (not sized). Where the numbers are decimals (3MF, OBJ, ASCII STL and PLY) the noise can be avoided at
its source: **recentre each object in `f64` before the rounding to `f32`** (input study: a bed of 7 objects, 17,627 faces become 191), keep the offset, and
write the file at the original position with `Brep::translate` or the placement as a transform.

**Proposal (phase 1b)**: the input study's `Frame::Own` in the readers of decimal formats plus `Brep::translate`, so the files keep the positions and the
result no longer depends on them (done since 2026-11-16 as `Mesh::offset` and `Solid::placed_brep`). **The maintainer decides** whether separate files hold the positions (mine) or the own frame (the input study's D7: no write-back,
and copies of one 3MF object become identical files), and who studies the tolerance. An own-origin *output* is a user option, not needed for
quality. The `f32` step at a print bed (3e-5 mm) alone does not matter for the deviation [M].

## 5. Names of the results (question 4)

Rules, as a pure function with 10 tests [M]:
1. The stem is the object's name if it has one, else `<model>-<n>` (`n` from 1 in the file's order, so it says which object even when others
   were left out). The model's stem is sanitised the same way.
2. `< > : " / \ | ? *`, control and invisible characters (right-to-left override U+202E, zero-width) become `_`: a name never makes a folder
   (`../x` is `_x`). Blanks and dots at the ends go (Windows drops them, a leading dot hides the file); a leading `-` becomes `_`; nothing left
   (or only `_`) means "no name".
3. Windows device names get a `_` in front, judged on what precedes the first dot, any case: `CON PRN AUX NUL COM0-9 LPT0-9 COM¹²³ CONIN$
   CONOUT$ CLOCK$` (`con.step` is the console on Windows).
4. At most 80 characters, 200 bytes and 100 UTF-16 units, cut between characters: `<stem>-999.report.json` then fits 255 bytes (Linux, macOS)
   and 255 UTF-16 units (Windows), also for CJK and emoji. `check_file_name` stays.
5. Collisions, compared without regard to case as `output_paths` does: the first keeps the name, the others get `-2`, `-3`; a name an object
   really has is never taken by a number (`a`, `a`, `a-2` give `a`, `a-3`, `a-2`). The same object placed twice: `gear`, `gear-2`.
6. In the file the product and solid name is the object's own name (control characters as blanks, 255 characters); `format::string()`
   already escapes quotes, backslashes and all non-ASCII characters (`\X2\`, `\X4\`).

| name in the file | stem | | name in the file | stem |
|---|---|---|---|---|
| `CON`, `nul`, `LPT9.txt` | `_CON`, `_nul`, `_LPT9.txt` | | `a/b\c`, `C:\temp\x` | `a_b_c`, `C__temp_x` |
| `report: <final>?*` | `report_ _final___` | | `..`, `...`, `   `, `???` | none: `plate-<n>` |
| `Bracket`, `bracket`, `BRACKET` | `Bracket`, `bracket-2`, `BRACKET-3` | | `.hidden`, `-rf`; 300 x `x`, 100 x CJK, 100 emoji | `hidden`, `_rf`; 80, 66, 50 characters |

**Fit with `output_paths`** (the folder is not what was built: decision 2 of section 9 puts the results next to one another): it stays as it is and names the result of each input (`plate.step`, `plate-3mf.step`, `-2`). A file that
yields several results gets a **folder named like its result without `.step`** (`plate/`, `plate-3mf/`): the stems must be unique only
inside it, the paths are known before the object list is, nothing collides with another input. Flat names (`plate-bracket.step`) would
need the object names of every input before naming, i.e. reading every file twice. Limits: names that differ only by Unicode
normalisation (NFC/NFD) are one file on macOS (the "exists" check protects, unless `--overwrite`); a Windows path can pass 260 characters.

## 6. The command line and the batch (question 5)

- **`--objects separate|together`, default `together`.** One input, one output as every conversion so far; an STL plate (disjoint shells)
  already gives one file with N solids and keeps doing so; no folder appears unasked; "several objects must never be merged silently" holds
  through a notice: `plate.3mf: 3 objects written together as 3 solids in one file (--objects separate writes one file per object)`.
  `--objects` is a batch option like `--out-dir` (`Settings::is_default`): `separate` sends even one file through the batch table.
- `-o FILE` names one file: with `separate` it is a usage error before any work (exit 2; the message points to `--out-dir`), as is `--report FILE`
  (`--report-dir`). `--out-dir out` gives `out/plate-bracket.step`; `--report-dir DIR` gives `DIR/plate-bracket.report.json` (decision 2 of section 9).
- **Failures**: **separate** converts what can be and names each object that cannot; **together** is all or nothing and
  names the objects that block it, with the way out `--objects separate` (a file is never written with fewer objects than it has). **Exit
  code** 0 only when every object of every file was written, 1 for any refused, failed or existing object, 2 for usage. Repair notices are per
  object and name it (`plate.3mf (gear): repair: 1 holes closed with 2 triangles`). `info` lists the objects and what is possible. Cancel is
  checked between objects.
- **Summary and reports**: one row per **result** (a STEP file, or the failure of one). Columns `object` (name), `object_number` and
  `objects` (count in the file) are appended; the old ones are unchanged, so **summary and face report stay at v1**
  (`doc/design/inspect-design.md`: a key added at the end needs no new version; the summary has none). Totals: `files` stays per input
  file, `partial` and `results` are appended. Face report: `model.object`, `object_number`, `objects`; for `together` an `object` on
  every face; the CSV a last column. A script that keys the rows by `file` (`scripts/make_batch.py` does) needs `object_number` too.
- **Memory**: `estimated_memory` (8 x the file, 40 x a 3MF, 32 MiB) stays an upper bound. Converting one object needs a flat 7-8 MB for 1, 10,
  40, 200 and 1,000 single-object files in one process [M]; all objects of one file are in memory (the input study), so a peak is its meshes plus one object.

```
$ solidify convert plate.3mf box.stl --objects separate --out-dir out
File       Object  Result     Faces  Loose  Deviation  Time  Reason
plate.3mf  1       converted     17      0  4.0e-6 mm  0.0s
plate.3mf  2       converted     17      0  4.0e-6 mm  0.0s
plate.3mf  3       converted     17      0  4.0e-6 mm  0.0s
box.stl    -       converted     12      0  0 mm       0.0s

Notices:
  plate.3mf: 3 objects written as separate files (--objects together writes one file)

Batch: 2 files (4 results): 2 converted.
```
That run writes `out/plate-1.step`, `out/plate-2.step`, `out/plate-3.step` and `out/box.step`. With `together` one row: `plate.3mf  all 3  converted  51  0  4.0e-6 mm ...`.
A summary row (JSON, the new keys last) has `"object": "gear", "object_number": 1, "objects": 3`, and the totals have `"partial"` and `"results"` after the old ones.

## 7. The window (question 6)

**Where the choice lives**: a remembered setting (`objects = together|separate` in `settings.txt`, like `theme`), changed in **Settings >
Objects** (two `Choice` entries: the pattern of the Theme submenu, about 40 lines with tests) and by two radio buttons in the Output
block of the inspector, **shown only when the loaded file has several objects**; both change the same setting. No dialog at import (it
would stop "drop a file, get the result") and no check boxes (not asked, section 8).

```
 Settings > Objects >  v One file per object        (v: the current choice, remembered)
                         All objects in one file
+-------------------------------------------------+----------------------------+
|                                                 | [logo] plate.3mf           |
| 3D view: the objects of the file as             |        3MF - 3 objects     |
| one model. The row you point at lights          | STEP EXPORT                |
| up in the view, the others dim.                 |  v Ready                   |
|                                                 | OBJECTS                    |
|                                                 |  1 bracket       3,568 tri |
|                                                 |  2 stepped          76 tri |
|                                                 |  3 gear            696 tri |
|                                                 | (o) One file per object    |
|                                                 | ( ) All objects in 1 file  |
|                                                 | [STEP v] [Millimetres v]   |
|                                                 | [        Convert       ]   |
+-------------------------------------------------+----------------------------+
 Result, separate:  v Saved 3 files in D:\parts\plate (74 KB). Faces: 17 + 21 + 51. Deviation: up to 3.7e-6 mm.
 Result, partial:   ! Saved 2 of 3 files in D:\parts\plate. gear: 3 boundary edges: the surface has holes.
 Queue row (46 px, one per FILE: its objects are not known when it is dropped), tooltip: the file names:
 [v] plate.3mf   Done. 3 files in plate\ (3 objects). Deviation: up to 3.7e-6 mm.
```
- **Preview**: all objects as one model (`ObjectFile::together()` of the input study, for the view only); the list shows at most 200 rows, as the faces list
  does. A click on a row brightens that object and dims the rest: `inspect_gl.rs` highlights a range of triangles in buffers ordered by face, so
  ordered by object an object is one range; the plain preview has no highlight, so the map shader is used (about 6 h). Deviation and Shapes then
  show the selected object (an `Analysis` per object, cached); a colour per object can follow. Names in scripts the fonts lack (the CJK subsets
  hold only the ~220 characters of the texts; Korean, Arabic or Thai are not embedded) draw as boxes: the number and triangles stay beside them and
  the files get the right names [C `fonts.rs`].
- **Convert**: `together` opens today's Save dialog; `separate` opens the folder dialog (`Kind::Destination` exists) and writes
  `<folder>/<model>/<object>.step` as the command line does; files that exist are not replaced and the card says so (a "Replace" tick
  as in the queue is a detail to decide). For `together` Convert is disabled while any object is blocked (the existing rule), for
  `separate` while none can be written. **Show in folder** reveals the first result.
- **Texts**: about 18 new `Msg` (menu title and two choices, "Objects: {0}", a help text, the folder dialog title, 3 result lines, 2 queue
  lines, an `{0}: {1}` object-warning line, tooltips) x 17 languages = about 300 machine translations, plus the `Warning`/`Error` variants of the input study;
  `ErrSeveralObjects` goes. Fonts: a new CJK character costs ~330 bytes (Chinese 108,224 and Japanese 85,544 bytes now, for 430 and 362 characters): +13-26 KB each for 40-80
  characters; rerun `make_cjk_fonts.py`, `make_latin_fonts.py`, `check_fonts.py` (the Noto fonts again). The look is untouched (`radio`, `section_label`).
- **Hand tests on Windows** (never seen on a screen): a 3MF of 3 objects (list, preview, radios and menu in step); Convert in both modes; a
  blocked object; a result that exists; Show in folder; a queue with a multi-object file; Chinese names; 17 languages at 860 x 560; restart.

## 8. Decisions for the maintainer, and what I would not do

1. Default `together` with a notice (recommended) or `separate`; in the window the same setting.
2. Separate results in a folder per model (recommended) or flat `<model>-<object>.step`.
3. Frame: objects recentred before the `f32` rounding (recommended, 1b); separate files hold the original positions (mine) or the own frame
   (the input study's D7); copies of one 3MF object: N files, or one file and a notice (that needs the own frame); who studies the tolerance rule.
4. Is an assembly (components in Fusion) wanted? Decide after the kit.
5. Summary and face report: appended columns, a row per result, v1 stays (recommended).
6. Together all or nothing, separate partial; a "Replace" tick for separate in the window.

**I would not**: merge meshes for `together`; build the assembly before the Fusion test; add check boxes to pick objects, an own-origin option,
a third `--objects` value or parallel conversion of the objects of one file (the batch already parallelises files); write the objects into a
temporary folder renamed at the end (partial results are wanted); normalise Unicode (it needs a dependency); touch the single-object path.

## 9. Decisions of the maintainer (2026-11-13), taken after the study

1. **Default: together.** One input file gives one output file with all its objects as solids; `--objects separate` gives one file per object (the window's setting is not built).
2. **Names in a single folder.** Not a folder per model: the separate results go next to each other in the output folder, named `<model>-<object>.step` (the object's own name when the file has one,
   else a number), with the rules of section 5 for forbidden characters, collisions and length. A file with one object keeps `<model>.step`.
3. **One result per placed copy, as in the slicer.** An object placed five times gives five results in "separate" and five solids in "together" (the copies are numbered: `-2`, `-3`...).
4. **The assembly (a component per object in the CAD) is NOT decided.** It waits for the maintainer's test of the Fusion kit (13 STEP files): what Fusion shows for one product with several solids (bodies in one
   component, or components) decides whether an assembly output is wanted. The rest does not depend on it.
