# STEP-lite study: other encodings and containers for the STEP file (studied, not built)

> Local names in this page: model A is a hull-shaped organic model whose coordinates are rounded to a micrometre; model B is a clamp-like part with a stepped arched bore and filleted tab rims; model C is a large part with a network of thin fillets; model D is a small bracket with counterbored and countersunk holes and a notch with a fillet; model E is a part with rounded corners and bores that blend into fillets. The models are not part of the repository: see [models.md](../models.md).

The maintainer wants the `.step` file "as light as possible without losing information". Three lines of work attack the size: fewer
faces (the recognition), fewer bytes per entity (the writer: [step-size-design.md](step-size-design.md)), and **other ways of carrying
the same solid**, which this note judged: a compressed container, AP242 tessellated geometry, `FACETED_BREP` and lossy modes. One
test decided: *lighter is worthless if Autodesk Fusion cannot open the result as an editable solid*. Nothing here changed the default
output; no code was written.

## The answer

| Option | model A, MB (default 150.35) | What OpenCASCADE 8 reads | Verdict |
|---|---|---|---|
| **Zipped STEP** (`.stpZ`) | **34.19** (22.7%) | nothing by itself (the unpacked file is the default one) | **Closed: Fusion does not open a `.stpZ`** (the maintainer, 2026-11-17). Would have been storage and transfer only |
| **AP242 tessellated** | 6.92 (4.6%) | one face with a triangulation and **no surface**: not a B-rep, not valid | **Do not build** as a solid: it is a mesh, and cannot share a shell with B-rep faces |
| **`FACETED_BREP`, `FACE` + `POLY_LOOP`** | 32.10 (21.4%) | **nothing**: "Face is not of FaceSurface Type; not mapped" | **Do not build**: a forum report and the SOLIDWORKS help suggest a faceted B-rep comes in as a mesh |
| **`FACE_SURFACE` + `PLANE` + `POLY_LOOP`** | 84.87 (56.4%) | a valid solid, one face per triangle | **Do not build**: heavier than the default whenever recognition works |
| **Lossy modes** | not measured | n/a | Listed below only |

1. **The encoding is not where the weight is; the number of faces is.** A face of the default file costs about 800 bytes and 16 to 21
   entities (805 to 880 bytes on the five models measured). A triangle of a mesh costs 32 to 36 bytes as a tessellated face, 137 to
   152 as the plain faceted form, 336 to 395 as `FACE_SURFACE` + `POLY_LOOP`, 662 to 771 as one advanced face per triangle
   (`--triangles`). None of the encodings that keep a B-rep face per triangle gets near the cost of the mesh; fewer faces is the lever.
2. **The faceted forms are lighter than the default only where the recognition finds little** (model B, model C, model A); on model D and
   model E, where planes and cylinders are found, the `FACE_SURFACE` form is 1.1 to 1.2 times *heavier* and has lost the
   cylinders. The tessellated form is 16 to 22 times lighter on the big models because it is a different kind of object, not a
   different spelling of the same one.
3. **The other two cannot be mixed with the B-rep.** A tessellated face is not a `face`, so it cannot be in a `CLOSED_SHELL`; a
   faceted face (a `POLY_LOOP`) shares no edge entity with an advanced face, so OpenCASCADE reads the two parts as two open shells.
4. **Only the zip keeps everything,** and it needs the same DEFLATE that `zipwrite.rs` already uses (no new dependency). The default
   file compresses to about a quarter with anything that is DEFLATE (22.7% for model A, 24% for the small models; `xz` reaches
   14%, but the readers that the CAx-IF recommended practice names would not open it) because what the bytes are made of does not
   change (type names 25%, `#12=` numbers 14%, references 16%, real numbers 18%). The CAx-IF practice (STEP File Compression v1.3):
   extension `.stpZ`, one Part 21 file per archive with the same root name, not encrypted; media type `model/step+zip`. Deflate costs
   5 s and 228 MB of memory on model A (`write_zip` builds the archive in memory).

## Who reads a `.stpZ`

OpenCASCADE: no (`STEPControl_Reader.ReadFile` fails with a syntax error; whoever uses it unpacks first). FreeCAD reads and writes it.
Autodesk's cloud translators list STPZ as a source for OBJ and SVF but not for F3D (Fusion's own design archive), and Fusion's
supported-formats page lists `*.ste`, `*.step`, `*.stp` only. The maintainer's test settled it: Fusion does not open it. The plan that
was written (a `step/zipped.rs`, `export_step_zipped`, `--zip`, about 60 lines for the simple way and 120 more for a streaming
deflate) is not built. If the question returns: Windows opens a `.zip` as a folder and has nothing for a `.stpZ`, so a second name
`part.step.zip` (the same archive, the inner file `part.step`) may be friendlier than the CAx-IF name.

## Considered and left out

- **AP242 tessellated:** Autodesk's help does not mention it; Fusion already opens STL, OBJ and 3MF as mesh bodies, which is what the
  project exists to improve on. **`FACETED_BREP`:** the M1 file that Fusion "imported correctly" was one advanced face per triangle,
  so nothing says that Fusion accepts a faceted solid as an editable body.
- **ACIS `.sat` / `.sab` and Autodesk `.smt` / `.smb`** (Fusion's home family, "only up to ACIS version 7"): no independent reader
  here (OpenCASCADE does not read ACIS), so nothing could be judged, and a face costs about the same entities as in STEP. Ask only if
  the maintainer wants it explored. **IGES, STEP-XML (`.stpx`), STEP Part 26 (HDF5), `.stpA`:** larger, not read by Fusion, or for
  assemblies. **3MF, OBJ, STL** carry meshes.

## Lossy "lightweight" modes (listed, not studied)

Each would be an opt-in, named in the window and the command line, and the result card would say what was changed.

1. **Simplify the free-form regions within a stated deviation** (edge collapse or vertex clustering over the triangles that no surface
   took; the recognised faces untouched): the size follows the face count, so a mode that keeps a tenth of the faces of such a region
   makes that part of the file a tenth, at the cost of features smaller than the deviation D. The user would be told not to measure
   the simplified areas.
2. **Drop slivers and micro-faces** below a size within the declared tolerance.
3. **Fewer digits** in coordinates: measured 1 to 2%, not worth a mode.
4. **B-spline patches for the free-form regions:** lossy within a tolerance, the only route that changes the *kind* of object and so
   the order of magnitude, while staying an editable face. This is what `convert --nurbs` does ([nurbs-design.md](nurbs-design.md)).

## Findings to remember

- OpenCASCADE reads 192,690 faces from the file of model A that has 192,669: 21 planar faces are split by the reader (loops that touch
  themselves, a pinched outline). A `--faces 192669` check on model A fails; it is the pinch fan cut of the recognition. Model C matches exactly.
- `scripts/verify_step.py` judges model A (192,690 faces) in about 200 s and 3.4 GB; the volume is within 9.9e-4 of the STL's
  against its limit of 1e-3.
- Never run: Fusion on a faceted or tessellated file; the fallback import of `TopTools_IndexedMapOfShape` for OpenCASCADE 7 (only OCP
  8.0.1.1 was tried).
