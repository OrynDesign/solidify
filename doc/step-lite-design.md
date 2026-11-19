# STEP-lite study: other encodings and containers for the STEP file

The maintainer wants the `.step` file "as light as possible without losing information".
Three lines of work attack the size: fewer faces (the recognition), fewer bytes per entity
(the writer), and **other ways of carrying the same solid**. This note is the third: a
compressed container, AP242 tessellated geometry, `FACETED_BREP` and lossy modes. They are
judged by one test: *lighter is worthless if Autodesk Fusion cannot open the result as an
editable solid*. The default output of the program is not touched by anything here; whatever
is built from this study is opt-in.

Written on 2026-11-16 on the branch `step-lite-dev` (stage 1: the study; no code of the
program was written). Not yet reviewed by the maintainer. Nothing here was opened in Fusion.

## How to read this report

- **Evidence tags**, as in [the input formats study](input-formats-study.md): `[V]` = checked
  in a source during this study (link given); `[K]` = from my own knowledge, not re-checked;
  `[?]` = could not be verified. "Via search" after `[V]` means I saw the fact in a
  search-result summary and could not open the page myself (the Autodesk forums and blog
  refuse automated readers, the SOLIDWORKS help needs a browser). A claim with no tag is
  something I measured or a judgement of mine, and says which.
- **Sizes** are in MB = 2^20 bytes, as in the other reports of this wave, unless the unit is
  written. "Default" is what `solidify convert` writes today (`sw-dev` 98472b7, aligned shapes).
- **Measured** means measured on this server, one thread, lowest priority: the times are
  indicative. **OpenCASCADE** is `cadquery-ocp` 8.0.1.1 (OpenCASCADE 8.0), the reader of
  `scripts/verify_step.py`.

## 1. The answer first

| Option | model A, MB (default 150.35) | What OpenCASCADE 8 reads | What Fusion is documented to read | Verdict |
|---|---|---|---|---|
| **1. Zipped STEP** (`.stpZ`) | **34.19** (22.7%) | nothing by itself; the unpacked file is the default one | **not listed**; the cloud translators of Autodesk list STPZ but not as a source for a Fusion design | **Build, opt-in, small.** Storage and transfer, not Fusion |
| **2. AP242 tessellated** | 6.92 (4.6%) | one face with a triangulation and **no surface**: not a B-rep, not valid | no source says anything | **Do not build** as a solid: it is a mesh, and cannot share a shell with B-rep faces |
| **3a. `FACETED_BREP`, `FACE` + `POLY_LOOP`** | 32.10 (21.4%) | **nothing**: "Face is not of FaceSurface Type; not mapped" | a forum report and the SOLIDWORKS help suggest a faceted B-rep comes in as a mesh | **Do not build** |
| **3b. `FACE_SURFACE` + `PLANE` + `POLY_LOOP`** | 84.87 (56.4%) | a valid solid, one face per triangle | same | **Do not build**: heavier than the default whenever recognition works |
| **4. Lossy modes** | not measured | n/a | n/a | Listed in section 6 only |

1. **The encoding is not where the weight is; the number of faces is.** A face of the default
   file costs about 800 bytes and 16-21 entities (Amber's number, confirmed: 805-880 bytes on
   the five models). A triangle of a mesh costs 32-36 bytes as a tessellated face and 137-152 bytes
   as the plain faceted form. None of the encodings that keep a B-rep face per triangle gets near
   the cost of the mesh; fewer faces is the lever, and that is the other two lines of work.
2. **Only the zip keeps everything.** It is lossless, standard, and needs the same DEFLATE that
   `zipwrite.rs` already uses (`miniz_oxide`, no new dependency). It makes the model A file
   4.4 times smaller to store and send. It does not make Fusion's work lighter: Fusion has to be
   given the unpacked file (to be confirmed by a one-minute test of the maintainer).
3. **The other two cannot be mixed with the B-rep.** A tessellated face is not a `face`, so it
   cannot be in a `CLOSED_SHELL`; a faceted face (a `POLY_LOOP`) shares no edge entity with an
   advanced face, so OpenCASCADE reads the two parts as two open shells (section 4.3, 5.4).
   Amber's "3-4 entities per triangle for faceted/tessellated" holds for form 3a (3.5); for
   tessellated it is next to nothing (23 entities for the whole model); and it is 7.5 for the
   form OpenCASCADE can read.
4. **What to ask the maintainer:** six small files made from `model G` (section 8), to
   see in one sitting what Fusion does with each of these containers.

## 2. What was measured, and how

- **Models:** the five models of `samples/real-world/` that convert (model G,
  Model D, model F, model E, model A). Model C and the model B are
  refused (voids) and were not used.
- **The mesh.** The variants are written from the mesh the STEP writer itself sees: loaded,
  repaired as `convert` repairs it, prepared as a solid (welded corners, triangles
  counter-clockwise seen from outside), and each corner is written as the writer writes a
  vertex of the mesh (the shortest decimal that identifies the `f32`). A scratch program over
  `solidify-core` wrote them; it is not in the repository. The 12-triangle box and the
  hand-made hybrids of section 4.3 and 5.4 were written by a Python script.
- **Readers.** `STEPControl_Reader` and the XDE `STEPCAFControl_Reader`, with
  `read.step.tessellated` set to `On`, `OnNoBRep` and `Off` (OpenCASCADE 8 reads tessellated
  data by default); `BRepCheck_Analyzer`; the volume and the area by `GProp` for exact faces
  and by summing the triangles for a triangulation. The hand-made files pass the strict
  Part 21 parser (`steputils`).
- **Compressors.** gzip 1.9, bzip2, xz 5.2.4 and zstd as references, and `miniz_oxide` 0.9.1
  (the core's own dependency) through `zipwrite::write_zip`, the function that a zipped output
  would call.

### 2.1 The default file and what compresses it

| Model | Triangles | Faces | Default, MB | Bytes per face | `miniz_oxide` 6, MB | % | gzip 9, % | xz 6, % | zstd 19, % |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Model G | 1,578 | 503 | 0.42 | 880 | 0.10 | 24.3 | 24.0 | 14.7 | 16.8 |
| Model D | 7,466 | 2,888 | 2.28 | 829 | 0.55 | 24.3 | 24.1 | 14.5 | 16.9 |
| model F | 13,918 | 8,693 | 7.26 | 876 | 1.78 | 24.5 | 24.4 | 14.5 | 16.9 |
| model E | 92,898 | 76,637 | 58.81 | 805 | 13.87 | 23.6 | 23.4 | 14.2 | 16.5 |
| model A | 225,154 | 192,669 | 150.35 | 818 | 34.19 | 22.7 | 22.6 | 13.6 | 15.5 |

(Triangles are those of the solid the writer sees, after the repair: the STL of the model A has
225,706 and the solid 225,154; model D 7,482 and 7,466.)

The files compress to about a quarter with anything that is DEFLATE, and to a seventh with
LZMA (xz), which is not DEFLATE: the readers that the recommended practice names (zlib, Windows
Compressed Folders) would not open it [K]. The ratio is the same on every model: what the
bytes are made of does not change (Amber's measure of model G: type names 24.7%, `#12=` numbers
14.2%, references 16.1%, real numbers 18.2%, the rest punctuation). The CAx-IF recommended
practice says "between 15% and 40%" for CATIA files [V]; ours are inside that range.

### 2.2 The same triangles in the other encodings (no recognition at all)

Every encoding below carries the **triangles of the mesh only**: no merged plane, no cylinder.
"One face per triangle" is `--triangles`, the M1 style that the maintainer opened in Fusion.

| Model | Default (recognised) | One face per triangle (`--triangles`) | 3b `FACE_SURFACE` + `PLANE` + `POLY_LOOP` | 3a `FACE` + `POLY_LOOP` | Tessellated |
|---|---:|---:|---:|---:|---:|
| Model G | 0.42 | 1.00 | 0.51 | 0.21 | 0.05 |
| Model D | 2.28 | 4.92 | 2.53 | 1.02 | 0.24 |
| model F | 7.26 | 9.61 | 4.95 | 1.91 | 0.44 |
| model E | 58.81 | 67.15 | 34.72 | 13.45 | 3.18 |
| model A | 150.35 | 165.55 | 84.87 | 32.10 | 6.92 |
| **bytes per triangle** | 280-700 (by model) | 662-771 | 336-395 | 137-152 | 32-36 |
| **entities per triangle** | 6.7-14.3 (by model; 16.7-20.9 per face) | 16.0 | 7.5 | 3.5 | about 0 (23 entities in all) |

Each of the three right-hand columns writes one list of corners and one entity set per
triangle; the tessellated form is one `COORDINATES_LIST` and one `TRIANGULATED_FACE` for the
whole model. Gzip level 6 of the same files, MB (3a / 3b / tessellated): model G 0.04 / 0.13 / 0.01,
Model D 0.21 / 0.63 / 0.07, model F 0.38 / 1.30 / 0.12, model E 2.68 / 9.24 / 0.97,
Model A 5.81 / 21.52 / 1.83.

Two things to read from it. The faceted forms are lighter than the default **only where the
recognition finds little** (model F, model E, model A: 0.56-0.68 for 3b); on model G and
Model D, where planes and cylinders are found, 3b is 1.1-1.2 times *heavier* than the
default, and it has lost the cylinders. And the tessellated form is lighter than the
default on model F, the model E and the model A (16 to 22 times) because it is a different
kind of object, not a different spelling of the same one.

## 3. Option 1: a compressed STEP (`.stpZ`)

### 3.1 What it is

- ISO 10303-21:2016 (Part 21 edition 3) added "support for compressed exchange structures in a
  ZIP-based archive" ([Wikipedia](https://en.wikipedia.org/wiki/ISO_10303-21) [V]).
- The CAx-IF recommended practice [STEP File Compression, v1.3, 12 April 2023](https://www.mbx-if.org/home/wp-content/uploads/2024/05/rec_prac_file_compression_v13.pdf)
  [V] says, quoting: "According to ISO 10303-21:2016 Annex A.4, all compressed STEP files shall
  be written using the ZIP compression algorithm"; the extension is `*.stpZ` ("STEP zipped")
  for one Part 21 file; "There shall be only a single STEP file in each compressed file" and
  "The name of the STEP file, and the name of the STEP compressed file shall be the same, i.e.,
  sample_123.stp will be compressed in sample_123.stpZ"; the file "shall not be encrypted".
  It overrides the root name `ISO-10303.p21` of Annex A.4 for that reason. It adds that "many
  CAx-IF members however use GZip / Zlib" and that readers shall support both; the media type
  is `model/step+zip`. Its use case for `.stpZ` is "long-term archiving" and, for processors
  that cannot read it, "manually unpack the files using any available unzip tool". Its table
  of CATIA files: compressed STEP is 15% to 40% of the plain one.
- ZIP means DEFLATE here: `zipwrite.rs` writes exactly that (one entry per file, deflated,
  `miniz_oxide` level 6, no ZIP64, a limit of 4 GiB that a 150 MB result is far from).

### 3.2 Size and cost (measured)

| Model | Default, MB | Zipped (`write_zip`), MB | Ratio | Time to deflate (level 6) | Peak memory of the spike |
|---|---:|---:|---:|---:|---:|
| Model G | 0.42 | 0.10 | 24.3% | 0.03 s | 4 MB |
| Model D | 2.28 | 0.55 | 24.3% | 0.15 s | 7 MB |
| model F | 7.26 | 1.78 | 24.5% | 0.45 s | 16 MB |
| model E | 58.81 | 13.87 | 23.6% | 3.6 s | 108 MB |
| model A | 150.35 | 34.19 | 22.7% | 5.1 s | 228 MB |

Level 1 is 1.25 s and 24.2% on the model A, level 9 is 12 s and 22.7%: level 6 (the value in
`zipwrite.rs`) is the right one. The archives were opened with `unzip -t`, with Python's
`zipfile`; the inflated file is byte for byte the default one (`cmp` on model G, model D,
model F and the model A; the model E by the CRC that `unzip -t` checks). The 228 MB is because the
spike holds the text, its deflated copy and the archive at once (`write_zip` builds the archive
in memory); the conversion alone peaks at 105 MB at most (the lead's measure), so doing both in
memory would need about the sum.

### 3.3 Who reads it

- **OpenCASCADE:** no. `STEPControl_Reader.ReadFile` on a `.stpZ` (ZIP) and on a gzip stream
  fails with a syntax error ("Incorrect syntax: unexpected TYPE, expecting STEP" for the ZIP).
  Whoever uses it unpacks first.
  FreeCAD does: its [`stepZ.py`](https://huggingface.co/AbdulElahGwaith/FreeCAD/blob/main/src/Mod/Import/stepZ.py)
  reads and writes `.stpZ`, gzip or ZIP, with the comment "Catia seems to use gz, Inventor
  zipfile" [V, via a mirror of the FreeCAD source].
- **Autodesk Inventor** is reported to have written and read `.stpZ`: a CAD Forum tip of 2015
  on Inventor 2016 names a "Compress STEP file" option [via search; the page could not be
  opened]. The
  current [Inventor help](https://help.autodesk.com/cloudhelp/2024/ENU/Inventor-Help/files/GUID-68FCAD0E-93BD-4D90-B9FE-9CF82AA4E64D.htm)
  lists `.stp`, `.ste`, `.step` and no compression [V].
- **Autodesk Platform Services** (the cloud translation of Autodesk's viewer): the
  [supported translations](https://aps.autodesk.com/en/docs/model-derivative/v2/supported-translations)
  list, "current as of 2025-11-03" [V], has the rows `STEP -> F3D, OBJ, SVF, SVF2, Thumbnail`,
  `STP -> F3D, OBJ, SVF, SVF2, Thumbnail` and `STPZ -> OBJ, SVF, SVF2, Thumbnail`. F3D is
  Fusion's own design archive: the translators that make a Fusion design list STEP and STP as
  sources and **do not list STPZ**. That is a hint, not a proof: it is not Fusion's own
  importer.
- **Fusion:** its [supported file formats](https://help.autodesk.com/cloudhelp/ENU/Fusion-Designs/files/TPD-SUPPORTED-FILE-FORMATS.htm)
  page lists STEP as `*.ste`, `*.step`, `*.stp` and has no row for a ZIP of STEP [V]. There is
  an archived Fusion 360 idea, "Support for compressed STEP format" (the request, a reply that Adobe and
  Tetra 4D read `.stpz`, no Autodesk commitment) [V, via search;
  [link](https://forums.autodesk.com/t5/fusion-360-ideastation-archived/support-for-compressed-step-format/idi-p/4345703)].
  **How sure am I that Fusion does not open `.stpZ`:** fairly (the three pieces above point the
  same way), but a file dropped on the window settles it in a minute: see section 8.

### 3.4 What it is worth

It is the one option that loses nothing and breaks nothing, so it is the one worth building,
**but for what it is**: a way to store, attach and send the result (a 150 MB file becomes
34 MB). Unless the maintainer's test says Fusion opens it, he unpacks before he uploads, and
Fusion reads the same 150 MB file as today. Windows opens a `.zip` as a folder and has nothing
for a `.stpZ` [K]: a second name `part.step.zip` (the same archive, the inner file
`part.step`) may be friendlier; the CAx-IF name is `.stpZ`.

### 3.5 What I would build (after the lead agrees)

- `crates/solidify-core/src/step/zipped.rs`: write the STEP text into memory with the existing
  `write_step`, then `zipwrite::write_zip_file` (atomic, never overwrites without being asked,
  the same as the default). About 60 lines and the tests: the archive has one entry named like
  the file with `.stp`; the inflated text equals the plain output byte for byte; OpenCASCADE
  judges the inflated file; refusal to overwrite; a name that is too long. No change of the
  default writer: a hook in `convert.rs::export_step` and a flag.
- CLI: `--zip` (the result is `<name>.stpZ`), or by the extension of `-o` (`.stpz`, `.zip`).
  Batch: the same for every model. Window: a check box in the Output block would need new texts
  in 17 languages and the font subsets, which only Navy may touch: do it only if the
  maintainer asks.
- Memory: the simple way holds the text and its deflated copy (228 MB for the zipping alone on
  the model A, on top of the conversion's own); a streaming deflate (`miniz_oxide::deflate::core`,
  in the same crate and feature set) with a ZIP data descriptor would keep it near today's
  figure. About 120 more lines; worth it only if the memory matters.

## 4. Option 2: AP242 tessellated geometry

### 4.1 What was written

AP242 has `TESSELLATED_SOLID` / `TESSELLATED_SHELL` with `TRIANGULATED_FACE` and one
`COORDINATES_LIST`: a mesh in a STEP file. The test file is the whole model as one list of
corners and one triangulated face, in a `TESSELLATED_SHAPE_REPRESENTATION`, schema
`AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF`. It is 23 entities for any model and 32-36
bytes per triangle (model G 0.05 MB, model A 6.92 MB). It is the whole mesh: nothing is recognised.

### 4.2 What OpenCASCADE reads (measured on the 12-triangle box, model G, model D, model E)

| File | What `STEPControl_Reader` makes of it (`STEPCAFControl_Reader`, run on the box, the same) |
|---|---|
| tessellated solid, `read.step.tessellated` = `On` or `OnNoBRep` | a solid with **one face that has a triangulation and no surface, no wire, no edge**; the triangles are all there (model G 1,578; model E 92,898) and give the volume and the area of the mesh; `BRepCheck_Analyzer`: **not valid** |
| the same, `Off` | an empty compound: the file imports as nothing |
| exact solid and a tessellated twin linked to it by `geometric_link` (the AP242 way of carrying both; hand-made) | `On` and `OnNoBRep`: a compound of **two** solids (the volume doubles); `Off`: the one solid |
| a `TRIANGULATED_FACE` listed in a `CLOSED_SHELL` among 5 advanced faces (hand-made) | the tessellated face is **dropped**: an open shell of 5 faces |

So OpenCASCADE keeps the tessellation as a *display* triangulation of a face that has no
geometry. Nothing can be measured, edited or sewn on it as a solid.

### 4.3 The standard does not let it mix with the B-rep

From the EXPRESS of ISO 10303-42 ([geometric model schema](https://www.steptools.com/stds/smrl/data/resources/geometric_model_schema/geometric_model_schema.htm),
[topology schema](https://www.steptools.com/stds/smrl/data/resources/topology_schema/topology_schema.htm) [V]):

- `connected_face_set` (and so `closed_shell`): `cfs_faces : SET[1:?] OF face`. A
  `tessellated_face` is a `tessellated_structured_item`, a `tessellated_item`, a
  `geometric_representation_item`: **it is not a `face`**.
- `tessellated_item` WR1: it may only be used by a `TESSELLATED_SHAPE_REPRESENTATION`. So a
  tessellated face lives in a representation of its own, beside the `ADVANCED_BREP_SHAPE_REPRESENTATION`.
- The way to carry both is a **link**, not a mixture: `tessellated_solid.geometric_link :
  OPTIONAL manifold_solid_brep`, `tessellated_face.geometric_link : OPTIONAL face_or_surface`,
  `tessellated_shell.topological_link : OPTIONAL connected_face_set`. The CAx-IF practice
  [Tessellated 3D Geometry, v1.1, 2019](https://www.mbx-if.org/home/wp-content/uploads/2024/05/rec_prac_3dtess_geo_v11.pdf)
  [V] describes exactly that: "tessellated geometry is derived from exact geometry", one
  tessellated entity "per exact geometric entity", and its purposes are the electrical harness
  as context, composite plies, "pre-visualization of STEP data" before the exact data is
  converted, and "quick review of PMI". None of them is "the faces that no surface took".
- A `TESSELLATED_SHAPE_REPRESENTATION` of AP242 edition 1 may only hold tessellated items; in
  edition 2 at least one (the same document, section 4).

So "a B-rep for what was recognised and tessellated faces for the leftover patches" **cannot be
written as one solid**: the B-rep part would be an open shell with a hole for every patch, and
the patches a second object that the first does not know. I did not build the full hybrid; the
hand-made 5-face shell above is what OpenCASCADE does with the idea.

### 4.4 What Fusion does with it

**No source says.** Autodesk's help does not mention tessellated STEP; Fusion's October 2026
release notes add STEP AP242 *export* with PMI [via search]; Inventor's help lists AP203, AP214
and AP242 and says nothing of tessellated data [V]. The only thing a CAD can reasonably do is
show a mesh or ignore it (OpenCASCADE with `Off` ignores it). Fusion's own mesh bodies are not
editable solids either: Autodesk says Convert Mesh in its "Faceted" method "generates one face
on the solid or surface body for each individual face on the mesh body" [V, via search,
[help](https://help.autodesk.com/cloudhelp/ENU/Fusion-Mesh/files/MESH-CONVERT-TO-SOLID.htm)].

### 4.5 Verdict

A tessellated STEP is the STL again with a unit: Fusion already opens STL, OBJ and 3MF as mesh
bodies, so nothing is gained for the maintainer, and the goal (a solid that behaves as if it
came from the original CAD) is lost. **Not recommended.** If the maintainer wants to know what
Fusion does with it, one file of the probe kit answers (section 8).

## 5. Option 3: `FACETED_BREP`

### 5.1 What M1 wrote

Not a faceted B-rep. From the commit `035bc3f` ("core: add faceted STEP export"), the code
and every file since: `MANIFOLD_SOLID_BREP` over `ADVANCED_FACE`s on `PLANE`s bounded by
`FACE_OUTER_BOUND` and `EDGE_LOOP` of `ORIENTED_EDGE`s over shared `EDGE_CURVE`s on `LINE`s,
in an `ADVANCED_BREP_SHAPE_REPRESENTATION` (AP214 `AUTOMOTIVE_DESIGN`). It is what
`FaceMode::Triangles` writes today (`--triangles`: one such face per triangle). The word
"faceted" in the project's documents is the *geometry* (every face a triangle), not the STEP
entity. There is no `FACETED_BREP` and no `POLY_LOOP` in the code or in its history (`git log
-S` finds `FACETED_BREP` only in a sentence of the input formats study). What the maintainer
opened in Fusion on 2026-11-12 ("it imports correctly", `doc/changelog.md`) was that form, so
**nothing so far says that Fusion accepts a `FACETED_BREP` solid as an editable body.**

### 5.2 Two forms, and what they cost (sizes in section 2.2)

- **3a, the classic AP203 form:** a `FACE` bounded by a `FACE_OUTER_BOUND` over a `POLY_LOOP` of
  three `CARTESIAN_POINT`s, under a `CLOSED_SHELL` and a `FACETED_BREP`. No edge, no surface:
  3.5 entities and 137-152 bytes per triangle.
- **3b, with a surface under each face:** `FACE_SURFACE` on a `PLANE` of its own (placement at
  the first corner, the normal and the first side) bounded by a `POLY_LOOP`: 7.5 entities and
  336-395 bytes per triangle. It is the M1 form without the edges.

### 5.3 What OpenCASCADE reads (measured)

- **3a: nothing.** On the box and on model G OpenCASCADE returns an **empty shell** (0 faces); for the
  box its messages say, for each of the 12 faces, "Face is not of FaceSurface Type; not mapped
  to TopoDS". The XDE reader the same. A reader that needs a surface under each face drops
  the classic form.
- **3b: a valid solid**, with the faces and edges of the mesh (model G 1,578 faces / 2,367 edges;
  Model D 7,466 / 11,199; model F 13,918 / 20,877; model E 92,898 / 139,347), shared
  edges, `BRepCheck_Analyzer` true, volume and area equal to the mesh's (model E: volume
  5622.454 against 5622.570 of the default, which has true cylinders; area 5937.264 against
  5937.425).

### 5.4 Faceted and advanced faces in one shell

- By the schema: an `ADVANCED_BREP_SHAPE_REPRESENTATION` needs, for each solid, "each face
  shall be an Advanced_face" ([ISO/TS 10303-1514](https://steptools.com/stds/smrl/data/modules/advanced_boundary_representation/sys/4_info_reqs.htm) [V]),
  and a face may not mix loop types (`face` WR1: `NOT (mixed_loop_type_set(...))`, ISO 10303-42 [V]).
  A faceted face is not an advanced face.
- By OpenCASCADE (measured, a box whose bottom is two `FACE_SURFACE`/`POLY_LOOP` triangles in
  the same `CLOSED_SHELL` as 5 advanced faces, with and without the plain
  `SHAPE_REPRESENTATION`): **two shells and no solid**: 17 edges instead of 13, because the
  polygon edges are not the `EDGE_CURVE`s of the neighbours; the shell is not closed.
- A reader that sews by coordinates might accept it; one that follows entity identity (as
  OpenCASCADE does) cannot, and I do not know which kind Fusion is. A "faceted for the leftover
  patches" mode would be a gamble on that: **not recommended**.

### 5.5 What Fusion does with a faceted B-rep

No Autodesk document says. Two indications that point to a mesh, not an editable solid:

- A Fusion support-forum thread, ".step import results in a mesh": the file opens in
  Fusion as a mesh and in Rhino as a B-rep; one reply reads it as Fusion converting a faceted
  B-rep into a mesh on import, another as a file that is a mesh converted to a B-rep [V, via
  search; [link](https://forums.autodesk.com/t5/fusion-support-forum/step-import-results-in-a-mesh/td-p/13179872)].
  One user, no entity names: weak evidence.
- SOLIDWORKS 2024's help, as a search result paraphrases it: a STEP file with `FACETEDBREP`
  data comes in as a graphics body by default, and the option "Load Geometry" imports it as
  B-rep [V, via search of the
  [help page](https://help.solidworks.com/2024/English/SolidWorks/Sldworks/t_reading_step_iges_acis_sw.htm)].
  Another vendor, but the same habit: a faceted B-rep is a display object.
- The CAx-IF itself says that faceted geometry "with one face, one polyloop, and three
  cartesian_points per triangle" is how AP203/AP214 carried tessellations, and that "the size
  of the STEP files becomes very large so that models cannot be efficiently managed" [V,
  Tessellated 3D Geometry, section 4].

### 5.6 Verdict

3a is the lightest solid-like form and OpenCASCADE cannot read it; 3b can be read and is
valid, but it is half of `--triangles` only, it is 1.1-1.2 times the *default* on model G and
Model D, it throws the cylinders and merged planes away, and Fusion may open it as a mesh.
**Not recommended.** If the maintainer wants to know, the probe kit has both forms.

## 6. Option 4: lossy "lightweight" modes (listed, not studied)

None is built or measured here. Each would be an opt-in, named in the window and the command
line as "lightweight", and the result card would say what was changed:

1. **Simplify the free-form regions within a stated deviation** (edge collapse or vertex
   clustering over the triangles that no surface took; the recognised faces untouched). The
   size follows the face count (about 800 bytes per face): a mode that keeps a tenth of the
   faces of such a region makes that part of the file a tenth. The user would be told:
   "Surfaces on which no shape could be recognised were simplified; no point of them moves
   more than D mm; features smaller than D are lost; the recognised faces are unchanged; do
   not measure the simplified areas."
2. **Drop slivers and micro-faces** below a size within the declared tolerance.
3. **Fewer digits** in coordinates and directions: Amber measured 1-2% (a rounding of the
   positions), not worth a mode.
4. **B-spline patches for the free-form regions** (Lilac's study): lossy within a tolerance,
   the only route that changes the *kind* of object and so the order of magnitude, while
   staying an editable face.

## 7. Considered and left out

- **ACIS `.sat` / `.sab` and Autodesk `.smt` / `.smb`.** Fusion's list has `*.sab`, `*.sat`,
  `*.smt` and `*.smb`, and says "Fusion only supports up to ACIS version 7" [V, the
  supported-formats page; which of them it imports and which it only exports I could not read
  from my copy of the table]. It would be Fusion's home family, and a binary one could be
  lighter than STEP. Left out: there is no independent reader here (OpenCASCADE does not read
  ACIS), so nothing could be judged, and the entities of a face (face, loop, coedges, edge,
  curve, vertex, point, surface) are about the same as STEP's [K]. Ask only if the maintainer
  wants it explored.
- **IGES, STEP-XML (`.stpx`, Part 28), STEP Part 26 (HDF5)**, and the CAx-IF `.stpA` archive:
  larger, not read by Fusion, or for assemblies. The CAx-IF says compression "shall not be
  used with the Part 26 files".
- **3MF, OBJ, STL** carry meshes: Fusion opens them as mesh bodies, which is what the project
  exists to improve on.

## 8. Recommendation, and what to ask the maintainer

**Build, if the lead agrees:** the zipped output of section 3.5, about a day with its tests,
as `--zip` on the command line. **Do not build** options 2 and 3. Do not spend on option 4
until the recognition of Team 1 has said how many faces are really left.

**One sitting in Fusion, six files** (all from `model G`, 1,578 triangles, so they open
at once; the kit is made with notes in English for the lead to translate):

| File | Size, KB (2^10 bytes) | What it is | What to look for |
|---|---:|---|---|
| `model-g-default.step` | 432 | what the program writes today | the control: solid body, 503 faces |
| `model-g-default.stpZ` | 105 | the same, zipped (one entry `model-g-default.stp`) | does Fusion take the file (Upload and Open), or refuse it? If it refuses, rename to `.zip`, extract, open the `.stp` |
| `model-g-triangles.step` | 1,020 | one advanced face per triangle: the M1 form, opened in Fusion before | solid body, 1,578 faces; how long it takes |
| `model-g-faceted-planes.step` | 517 | form 3b | **solid body or mesh body?** how many faces if a solid |
| `model-g-faceted-plain.step` | 210 | form 3a, the classic `FACE` and `POLY_LOOP` | an error, nothing, a mesh, or a solid? |
| `model-g-tessellated.step` | 50 | AP242 `TESSELLATED_SOLID` | an error, nothing, a mesh body, or a solid? |

For each: what the browser tree shows (solid body, mesh body, surface body), the number of
faces, the time to open, and any message. What only this test can settle: whether Fusion reads
a `.stpZ`; whether a faceted B-rep is a mesh or a solid there; whether tessellated AP242 is
read at all; and, for the future, whether a `FACETED_BREP` with 150,000 faces opens faster than
the default.

## 9. Sources

All opened on 2026-11-16 unless marked "via search".

- CAx-IF (MBx-IF), [STEP File Compression v1.3](https://www.mbx-if.org/home/wp-content/uploads/2024/05/rec_prac_file_compression_v13.pdf) (v1.1 of 2013 read too).
- CAx-IF (MBx-IF), [Tessellated 3D Geometry v1.1](https://www.mbx-if.org/home/wp-content/uploads/2024/05/rec_prac_3dtess_geo_v11.pdf), and the [list of practices](https://www.mbx-if.org/home/?p=194).
- STEP Tools, EXPRESS of ISO 10303-42: [geometric model schema](https://www.steptools.com/stds/smrl/data/resources/geometric_model_schema/geometric_model_schema.htm), [topology schema](https://www.steptools.com/stds/smrl/data/resources/topology_schema/topology_schema.htm); ISO/TS 10303-1514: [advanced B-rep](https://steptools.com/stds/smrl/data/modules/advanced_boundary_representation/sys/4_info_reqs.htm).
- Autodesk: [Fusion, supported file formats](https://help.autodesk.com/cloudhelp/ENU/Fusion-Designs/files/TPD-SUPPORTED-FILE-FORMATS.htm); [APS Model Derivative, supported translations](https://aps.autodesk.com/en/docs/model-derivative/v2/supported-translations); [Inventor, Save As export options](https://help.autodesk.com/cloudhelp/2024/ENU/Inventor-Help/files/GUID-68FCAD0E-93BD-4D90-B9FE-9CF82AA4E64D.htm); [Inventor translators](https://help.autodesk.com/cloudhelp/2023/ENU/Inventor-Help/files/GUID-AF41FA87-7588-4698-9C41-756A01EBE7F4.htm).
- FreeCAD, [`stepZ.py`](https://huggingface.co/AbdulElahGwaith/FreeCAD/blob/main/src/Mod/Import/stepZ.py) (a mirror of the source); [ISO 10303-21 on Wikipedia](https://en.wikipedia.org/wiki/ISO_10303-21).
- Via search only: the [Fusion idea](https://forums.autodesk.com/t5/fusion-360-ideastation-archived/support-for-compressed-step-format/idi-p/4345703) on compressed STEP; the Fusion support thread [".step import results in a mesh"](https://forums.autodesk.com/t5/fusion-support-forum/step-import-results-in-a-mesh/td-p/13179872); the [CAD Forum tip](https://www.cadforum.cz/en/support-of-step-ap242-and-stpz-in-inventor-2016-tip10495) on `.stpZ` in Inventor 2016; the SOLIDWORKS 2024 help ([STEP import](https://help.solidworks.com/2024/English/SolidWorks/Sldworks/t_reading_step_iges_acis_sw.htm)); Fusion's [Convert Mesh](https://help.autodesk.com/cloudhelp/ENU/Fusion-Mesh/files/MESH-CONVERT-TO-SOLID.htm); Fusion's [October 2026 update](https://www.autodesk.com/products/fusion-360/blog/october-2026-major-product-update-whats-new/).

## 10. Hand-over

Written on 2026-11-16 when the author left the project (the team was reduced). What is decided, what is
waiting for the maintainer, and where everything is.

### 10.1 `scripts/verify_step.py` on big files

- Run it through the shared wrapper from the OpenCASCADE venv: `hv.sh <name> <venv>/bin/python -I
  scripts/verify_step.py model.stl result.step --timing`. `--timing` prints on stderr the time of each stage, the
  peak memory and the peak address space (what `hv.sh`'s `ulimit -v` of 12 GB counts). Measured on the model A
  (192,690 faces as OpenCASCADE reads them): 204 s, 3.4 GB of memory, 4.2 GB of address space; of those 127 s are the
  kernel making the shape from the STEP entities, 32 s its validity check, 18 s reading the file; the script's own
  Python is about 7 s. The model E (76,637 faces): 82 s, 1.6 GB. Nothing runs in parallel.
- The one comparison that grows with the square of the number of faces, how exactly the directions of the faces are
  parallel or perpendicular (the `directions:` line and `--aligned`), is exact up to `MAX_PAIRS` pairs of distinct
  directions (5e8, about 31,000 directions, 4 s with numpy) and **skipped, and says so** (`skipped (too big: ...)`,
  and `[skipped]` for a requested `--aligned`) above it, or when numpy cannot rule out `MAX_CLOSE_PAIRS` pairs (5e6).
  The model A has 190,971 distinct directions and the model E 75,693: skipped. It means nothing there anyway: the
  normals of thousands of loose triangles are at every angle, so some pair is always within 1e-4 of perpendicular
  (the real models show 9.93e-5 to 9.99e-5), and `--aligned` can never pass such a model; use it on the parts of
  `scripts/make_parts.py`. At most 200 curved faces of a kind are listed (`LISTED`), the rest are counted.
- It keeps the command line and the output lines that `run_parts.py`, `regress.sh` and `make_batch.py` read
  (`[ok]`, `[FAIL]`, `PASS` or `FAILED: ...`); the 88 conversions of `regress.sh` give the same lines as before
  (72 byte for byte, 16 with other digits in the volume of the free-form walls, 5e-5 at most); `scripts/test_verify_step.py`
  has 41 tests (25 do not need OpenCASCADE and run on Python 3.6 and 3.12).
- Why it was slow: a Python double loop over every pair of directions (18 billion pairs on the model A). Everything
  else was linear. The volume of a shape with free-form walls is one `BRepGProp` call over the whole shape after
  meshing only the walls: the volume of the parts of a shape cannot be added, because each call measures from the
  average of the corners it is given.

### 10.2 The thresholds, and what they mean

- **Box**: the result's box may differ from the STL's by 2 units in the last place of an f32 at the largest coordinate
  of the model (`f32_spacing`, `NOISE_ULPS`; in the unit of the STL), never less than 1e-9 + 1.5e-7 of that coordinate
  (the floor, for a part near the origin), plus 0.00125 of the largest radius when there are curved faces (the sagitta
  of a facet of 0.1 radian). model F (604 mm from the origin) failed the old limit: 9.24e-5 mm off, 9.06e-5 allowed;
  it is 1.2e-4 now. It is the same idea as `precision::noise_bound` of the converter.
- **Volume and area**: 1e-5 relative without curved faces (the noise of the f32 numbers); **1e-3 with curved faces,
  which is room for the chord error**: a circle meshed in N segments is rounder than its polygon by 2 pi^2 / (3 N^2)
  (1e-3 at 80 segments, 1e-2 at 25). The model A is at 9.9e-4: as the recognition finds more curved faces on coarse
  meshes the true surfaces will legitimately differ from the facets by more, and **a failure on a model with many
  recognised curved faces must be looked at** (the facets round each face, the deviation of the vertices, a radius that
  is a little off) **and never ignored or loosened to pass**. The help of the script says so.
- **Directions**: 1e-4 is "meant to be parallel or perpendicular"; `--aligned` requires 1e-11 for planes and axes of
  cylinders, cones and tori (the file has twelve decimals) and 1e-6 for the axes of free-form walls (left as fitted).

### 10.3 Where the tools are (the author's session folder, `<scratch>/work/mint/`; it may not survive)

- `spike/`: a Rust crate over `solidify-core` that writes the faceted and tessellated variants and measures DEFLATE
  (`mint-spike variants|deflate`), and the OpenCASCADE probes (`occ_probe.py`, `occ_xde.py`) and `make_hybrids.py`. Not
  in the repository; section 2 says how they were made.
- `kit-probe/`: the six small files for the maintainer and their English read-me (section 8).
- `vs/`: the old script, the 88-file old-versus-new comparison (`compare_old_new.py`), the profiling experiments and the
  logs of the final runs. `research/`: the text of the CAx-IF practices (compression v1.3, tessellated geometry v1.1).

### 10.4 What the maintainer's answers decide (the kit, section 8)

**Answered on 2026-11-17: `model-g-default.stpZ` does not open in Fusion**, so the second case below holds (the zip stays a
storage and transfer container, **not built**) and the first one, the plan to build it, is kept only as the record of what
it would have been. The other answers (the polyline files, the B-spline faces, the voids) are in
[architecture.md](architecture.md#the-size-of-the-step-file).

- **`model-g-default.stpZ` opens in Fusion as it is** -> reopen the zip option and build it like this. A new file
  `crates/solidify-core/src/step/zipped.rs` (a `mod zipped;` line in `step/mod.rs`, a `pub use` in `lib.rs`) with a
  function beside `convert.rs::export_step`, called `export_step_zipped`: **not** a new field of `ExportOptions` or a new
  `OutputFormat` (the window matches on them). It writes `<name>.stpZ`, a ZIP with one entry `<name>.stp` (CAx-IF
  v1.3, ISO 10303-21:2016 Annex A.4), atomically and never over a file that exists (`write_atomically`, as the plain
  output does). **Streaming deflate**: `miniz_oxide::deflate::core` (`CompressorOxide`, `compress`, `TDEFLFlush`,
  `create_comp_flags_from_zip_params`: the same crate and features, no new dependency), a local header with bit 3 of the
  flags set (sizes and CRC after the data), a data descriptor, the central directory and the end record as
  `zipwrite.rs` writes them; the incremental CRC is `crc32_update` in `threemf/zip.rs`, private today: make it
  `pub(crate)` (the smallest edit). The memory stays near the converter's 105 MB; the simple way (the text in memory, then
  `zipwrite::write_zip_file`) costs 228 MB more on the model A. Level 6 (5 s on the model A, 22.7%). CLI: `--zip` in
  `main.rs` and `batch.rs` (the result is `<name>.stpZ`; `-o` with `.stpz` or `.zip` may choose it). Tests: one entry
  with the right name; the inflated text equals the plain output byte for byte; OpenCASCADE judges the inflated file;
  no overwrite; a name of 255 bytes. A window check box needs new texts in 17 languages and the font subsets: only if the
  maintainer asks.
- **It does not open** -> the zip stays a storage and transfer container, not built (the lead's decision of 2026-11-16).
- **`model-g-faceted-planes.step` is a solid body** -> reconsider a "faceted" mode, but only for models where the recognition
  finds little: it is 2 times lighter than `--triangles` and 1.1 to 1.2 times *heavier* than the default where planes
  and cylinders are found. **A mesh body or an error** -> dropped for good, with the plain `FACE` form
  (`model-g-faceted-plain.step`, which OpenCASCADE cannot read at all) and the tessellated one (`model-g-tessellated.step`).
  If the tessellated file opens as a solid body, which nothing says it will, it is 20 times lighter than the default
  on the big models and has no editable faces: a different product, ask the maintainer.

### 10.5 Open findings

- OpenCASCADE reads **192,690 faces, 302,657 edges and 109,971 vertices from the model A file that has 192,669, 302,615
  and 109,950**: 21 planar faces are split by the reader (loops that touch themselves, a pinched outline). The model E
  matches exactly. A `--faces 192669` check on the model A fails. It is the pinch fan cut of the recognition (Scarlet).
- The model A volume is within 9.9e-4 of the STL against the 1e-3 limit (see 10.2).
- `doc/changelog.md` says that `verify_step.py` does not finish on 190,000 faces; it does now.
- Never run: Fusion on any file of this study; the fallback import of `TopTools_IndexedMapOfShape` for OpenCASCADE 7
  (OCP 8.0.1.1 only was tried).
