# Input formats study

Which file formats could Solidify accept as **input** and convert to STEP? A study for
the roadmap: no code was written. STEP stays the only output format.

Written on 2026-11-13 on the branch `port-dev`. Not yet reviewed by the maintainer.

## How to read this report

- **Evidence tags.** `[V]` = checked in a source during this study (URL given).
  `[K]` = from my own knowledge, not re-checked. `[?]` = could not be verified. A claim
  without a tag is a judgement of mine. "Via search" after `[V]` means I saw the fact in a
  search-result summary and did not open the page myself.
- **Effort** = days of focused work for one developer, writing the reader from scratch
  with `std` only (as `solidify-core` requires), including unit tests, **excluding** the
  window's texts in 17 languages. The "shared blocks" of section 3 (ZIP/inflate, XML, JSON,
  polygon triangulation) are counted once, not per format. All effort figures are
  estimates; the ones for the CAD formats are rough guesses.
- **Value** = value for the maintainer's own use (Autodesk Fusion, 3D printing, CAD).
- **Fusion** = does Autodesk Fusion import the format itself. Source for every row of
  the table: Autodesk's list of [supported file formats](https://help.autodesk.com/cloudhelp/ENU/Fusion-Designs/files/TPD-SUPPORTED-FILE-FORMATS.htm) [V].
  Fusion's *Insert Mesh* command accepts **STL, OBJ and 3MF** and makes a *mesh body*
  of them ([Insert Mesh](https://help.autodesk.com/cloudhelp/ENU/Fusion-Mesh/files/MESH-INSERT-MESH.htm) [V]).

## 1. Summary table

**Badge name** is the name to use everywhere (README, GitHub status indicators, code).
**Recommendation** values: **Recommended** (do, in this order), **Optional** (cheap, do it
if wanted), **Later** (only if a user asks), **No** (not for this tool).

| Badge name | Extensions | Family | Openness | Read effort (days) | Fusion imports it | Value | Recommendation |
|---|---|---|---|---|---|---|---|
| **STL** | `.stl` | A mesh | Public 1988 spec of 3D Systems [K] | done | yes, as mesh | reference | **Supported today** |
| **OBJ** | `.obj` | A mesh | Documented (1990s manual), no formal licence | 1.5 | yes, as mesh | high | **Recommended (1)** |
| **3MF** | `.3mf` | A mesh | Free specs, royalty-free, ISO/IEC 25422:2025 | 3 + ZIP/inflate 2.5 + XML 2 | yes, as mesh | high | **Recommended (2)** |
| **PLY** | `.ply` | A mesh | Documented (1994), free to use | 1.5 | no | high (scans) | **Recommended (3)** |
| **OFF** | `.off` | A mesh | Documented (Geomview) | 0.5 | no | low | Optional |
| **AMF** | `.amf` | A mesh | ISO/ASTM 52915:2020, sold by ISO | 2 (after 3MF) | no | low | Later |
| **glTF/GLB** | `.gltf` `.glb` | A mesh | Royalty-free, ISO/IEC 12113:2022 | 1 JSON + 3 | no | low-medium | Later |
| **COLLADA** | `.dae` | A mesh | Royalty-free, Khronos | 3 (after XML) | no | low | No |
| **FBX** | `.fbx` | A mesh | **Proprietary**, no public spec | 8-12 | yes, as mesh | low | No |
| **VRML/X3D** | `.wrl` `.x3d` | A mesh | ISO/IEC 14772, 19775 | 3-4 | no | low | No |
| **DXF (3D faces)** | `.dxf` | A/B | Spec published (incomplete) | 2.5 | yes (2D focus [?]) | low | No |
| **STEP (faceted)** | `.step` `.stp` | A/B | ISO 10303 (sold) | 4-6 | yes | low | Later (idea) |
| **IGES** | `.igs` `.iges` | B B-rep | Public spec (1996) | 60-120 | yes | none | No |
| **JT** | `.jt` | B mesh+B-rep | ISO 14306, royalty-free | 30-60 | yes | none | No |
| **Parasolid** | `.x_t` `.x_b` | B B-rep | Documented, kernel proprietary | 40-90 | yes (commercial) | none | No |
| **ACIS** | `.sat` `.sab` | B B-rep | Public only up to v7 | 30-60 | yes (up to v7) | none | No |
| **Rhino 3DM** | `.3dm` | B NURBS | openNURBS, permissive licence | 40-80 | yes (commercial) | none | No |
| **IFC** | `.ifc` `.ifczip` | B BIM | ISO 16739-1, schema open | 60+ | no | none | No |
| **DWG** | `.dwg` | B | **Proprietary** | not feasible | yes | none | No |
| **Native CAD** (SolidWorks, Inventor, CATIA, NX, Creo, Solid Edge, Fusion F3D) | many | B | **Proprietary** | not feasible | yes | none | No |
| **FreeCAD / OCCT BREP** | `.FCStd` `.brep` | B | Open | 15-40 | no | none | No |
| **Point clouds** (LAS/LAZ, E57, XYZ, PTS, PCD) | many | C | LAS open, E57 sold | n/a | no | none | No |
| **Voxels / CT** (DICOM, NRRD, NIfTI) | many | C | DICOM open | n/a | no | none | No |

## 2. The short list

1. **OBJ**: the cheapest format with the widest reach (CAD exports, 3D-printing sites, scans,
   game assets). The README already lists it.
2. **3MF**: the one that fits the pipeline best: the specification *requires* manifold,
   consistently oriented, outward-facing meshes with explicit units, and it is today's
   3D-printing standard. It costs the most (ZIP + XML) but that work is reusable.
3. **PLY**: the exchange format of 3D scanners; Fusion cannot open it at all, so here Solidify
   gives access, not only conversion. About the same cost as OBJ.
4. **OFF** (0.5 day) if a third trivial text format is wanted.
5. **AMF** and **glTF/GLB** only on demand. Everything in families B and C: no.

Together OBJ + 3MF + PLY come to roughly **14 days** with all the shared blocks (plumbing 1.5,
triangulation 1, transforms 0.75, ZIP/inflate 2.5, XML 2, OBJ 1.5, PLY 1.5, 3MF 3). OBJ + PLY alone are
about 6 days with the plumbing and the triangulation.

**What the new formats will and will not give.** Solidify's recognition of planes and cylinders
relies on the vertices of the mesh lying **on** the true surface, with only the rounding of an `f32`
as noise (`doc/architecture.md`, "Conversion strategy"). That is true for meshes exported from
CAD (3MF and OBJ from Fusion, SolidWorks, a slicer's project) and false for scans, photogrammetry,
decimated or quantised game assets (PLY from a scanner, most glTF): those become the faceted M1/M2
result with thousands of faces. The report on each format says which case is typical. And most
OBJ/PLY/glTF files found online are not closed: the repair work on `mesh-dev` decides how useful
they are.

**Why the B-rep family stays out.** Fusion, the maintainer's CAD, already imports IGES, JT,
Parasolid, ACIS SAT, Rhino 3DM and every native CAD file of the table, **and exports STEP**
([V], same Autodesk list). For those formats a translation to STEP exists in the tool he already
owns. See section 6.

## 3. What the current code means for a new reader

Where a format plugs in (all in the worktree at the time of writing):

| Place | Today | What a second format needs |
|---|---|---|
| `crates/solidify-core/src/format.rs` | `InputFormat` has one variant (`Stl`); `ALL`, `name()`, `extensions()`, `from_path()` | one variant per format; detection by extension is not enough for `.amf` (plain XML or ZIP: `PK` magic), `.off`, `.obj` (the extension is also used by compiled object files): sniff the first bytes |
| `crates/solidify-core/src/convert.rs` | `load_as()` matches the format, calls `stl::read_file`, then `analyze` | one reader per format returning a `Mesh` plus warnings; `LoadedModel.stl_kind: Option<StlKind>` is STL-only (also used in the CLI at `main.rs:262` and the window's `inspector.rs:146`): generalise into a `source` description |
| `crates/solidify-core/src/error.rs` | `Error::InvalidStl(String)` ("invalid STL file: ...") | a format-neutral variant (format name + message); the window words errors in 17 languages (`i18n/mod.rs:161`) |
| `crates/solidify-core/src/mesh.rs` | `Mesh` = `Vec<[f32; 3]>` + `Vec<[u32; 3]>`; `MeshBuilder` welds **bit-identical** positions | readers that deliver indexed meshes (OBJ, PLY, 3MF, glTF) can feed `push_triangle` with positions: duplicated vertices (one per normal or UV seam) then weld by position. Coordinates are `f32`: formats that store `f64` or long decimals (3MF, OBJ, PLY `double`, AMF, DAE) lose digits exactly as a decimal STL does; the existing snapping of round decimals applies |
| `crates/solidify-core/src/unit.rs` | `LengthUnit` mm, cm, m, in; the user picks, nothing is scaled | formats that declare a unit (3MF, AMF, glTF, DAE, DXF) could preselect it; 3MF also has micron and foot, AMF micrometre and feet, which `LengthUnit` lacks |
| `crates/solidify-core/src/solid.rs` | several shells become several solids in one STEP | covers files with several objects without new export code |
| `crates/solidify-gui` (`drop.rs`, `i18n/`) | a dropped path is an input if `InputFormat::from_path` knows it; 5 texts per language say "STL" (`msg.rs` lines 79, 105, 115, 117, 143) | wording that does not name the format, plus one text per new error kind, times 17 languages (machine-made, unreviewed) |
| `README.md` | "Later: ... more input formats (OBJ, 3MF, PLY)" | the maintainer already named the same three |

**Shared building blocks** (written once, reused):

| Block | Used by | Days |
|---|---|---|
| Reader plumbing: enum variants, `load_as`, neutral error and source info, content sniffing | all | 1-1.5 |
| Polygon triangulation (fan for convex, ear clipping in a best-fit plane for concave n-gons) | OBJ, PLY, OFF, DAE, X3D, DXF | 1 |
| Instance transforms (compose 4x4 in `f64`, apply once per vertex) | 3MF, AMF, glTF, DAE, FBX, X3D | 0.5-1 |
| ZIP reader with **inflate** (RFC 1951, CRC-32, ZIP64, caps on the decompressed size against zip bombs). A tiny reference: [tinf](https://github.com/jibsen/tinf), an inflate in C under the zlib licence [V] | 3MF, AMF (zipped), FBX (zlib arrays), `.fcstd`, `.usdz` | 2-3 |
| XML pull parser: elements, attributes, namespaces, the five predefined entities and numeric references, CDATA, comments; **no DTD** (no entity expansion) | 3MF, AMF, DAE, X3D (XML), ifcXML | 2 |
| JSON parser with a depth limit | glTF | 1 |

**Policies to settle once for every reader** (questions in section 9):

- *Never move the model.* Solidify does not rotate or scale: a glTF is Y-up, a COLLADA file
  declares its axis, an STL says nothing; report the declared axis, keep the numbers.
- *Several objects.* One solid per object, in one STEP file (the exporter already writes several solids).
- *Colours, materials, textures, names*: read past them and say they were ignored.
- Parsers face untrusted files: caps on sizes, counts and nesting, no panics on malformed data.

## 4. Family A, recommended

### 4.1 OBJ (Wavefront)

- **Who and where.** Created by Wavefront Technologies around 1990 for the Advanced Visualizer;
  the Library of Congress calls it widely used for 3D printing, especially multi-colour prints
  ([LoC](https://www.loc.gov/preservation/digital/formats/fdd/fdd000507.shtml) [V]). Also game and
  DCC assets, photogrammetry output and CAD exports [K]. PrusaSlicer imports OBJ and discards
  its materials ([Prusa help](https://help.prusa3d.com/article/supported-file-formats_1772) [V]).
- **Openness.** Published as Appendix B1 of the Advanced Visualizer manual before 1995; no formal
  licence statement, and the LoC page judges it probably proprietary to Autodesk from a legal
  standpoint, yet it is openly documented and implemented everywhere ([LoC](https://www.loc.gov/preservation/digital/formats/fdd/fdd000507.shtml) [V]).
  No patents known. A copy of the 1994 manual:
  [scratchapixel.com/.../obj_spec.pdf](https://scratchapixel.com/lessons/3d-techiques-app-builders/obj-file-format/obj_spec.pdf) (seen in search results, not opened).
- **Encoding.** ASCII text, one statement per line, `#` comments, `\` continues a line [V].
- **Stores.** Vertices `v` (position, optional `w`; an unofficial `r g b` after the position is
  common), `vn`, `vt`, faces `f` with any number of corners (`v`, `v/vt`, `v//vn`, `v/vt/vn`),
  1-based indices and **negative** ones counted back from the last vertex [V], lines and points,
  groups `g`, objects `o`, smoothing groups `s`, `usemtl`/`mtllib` to a separate MTL file
  [V], free-form curves and surfaces (`curv`, `surf`, NURBS; rarely used and ignored by most
  tools [V]). **No units** [V]. No closed-solid guarantee.
- **Read effort.** 1.5 days plus the triangulation. No ZIP, XML or JSON. Must stay fast: a
  2 M-triangle file is tens of MB of text.
- **Pitfalls.** Quads and concave n-gons (triangulate); negative indices; relative-index support
  varies between tools [V]; one vertex index per normal or UV, so positions repeat (the
  welding handles it); several `o`/`g` blocks (do not split solids on groups, see question 5);
  windows line endings; scientific notation; no unit and no up axis (Y-up from DCC tools, Z-up
  from many CAD tools); winding not guaranteed (the pipeline already turns a mesh inside out
  when every normal points inwards); open meshes are the rule for game assets.
  The `.obj` extension is shared with compiled object files, and the repository's
  `.gitignore` ignores `*.obj`; fixtures under `tests/data/` are re-included by the existing
  `!tests/data/**` rule, so this only matters elsewhere.
- **Fusion.** Yes, as a mesh body ([V]); converting a mesh body to BRep in Fusion is limited to
  roughly 10,000 mesh elements according to an Autodesk support article of August 2024 (seen
  only through a search summary; the page itself refused my request) [?].
- **Priority and recommendation.** **Recommended, first.** Cheapest format that reaches most
  users; the plumbing and the triangulation it forces are needed by the others anyway.

### 4.2 3MF (3D Manufacturing Format)

- **Who and where.** The successor of STL in 3D printing. PrusaSlicer calls it "the preferred file format"
  and also uses it for its project files ([Prusa help](https://help.prusa3d.com/article/supported-file-formats_1772) [V]);
  Fusion imports and exports it [V]; Bambu Studio and OrcaSlicer save with the Production
  Extension ([Bambu wiki](https://wiki.bambulab.com/en/software/bambu-studio/3mf-compatibility) via search [V]); Cura adopted it [secondary source, V]. The
  consortium: Microsoft, HP, Autodesk, Stratasys and others [K].
- **Openness.** All specifications are free and royalty-free, with the members' patent claims
  licensed royalty-free; the core specification is **ISO/IEC 25422:2025** ([3mf.io/spec](https://3mf.io/spec/) [V]).
  Versions listed there: core 1.3.0 (1.4.0 is the latest revision), Materials 1.2.1, Production 1.1.2
  (1.2.0), Slice 1.0.2, Beam Lattice 1.2.0, Boolean Operations 1.1.0, Displacement, Volumetric,
  Toolpath, Secure Content [V]. Text: [core specification 1.4.0](https://github.com/3MFConsortium/spec_core/blob/master/3MF%20Core%20Specification.md) [V].
- **Encoding.** A ZIP package (Open Packaging Conventions) of XML parts. Entries are Deflate or
  stored; **consumers must support ZIP64** [V]. The model part is found through the package's
  *StartPart* relationship; `/3D/3dmodel.model` is only the recommended name [V].
- **Stores.** `<object>` with a `<mesh>` of `<vertex x y z>` (xs:double text, zero-based
  implicit indices) and `<triangle v1 v2 v3>` in **counter-clockwise order, normal pointing out**
  [V]; `<components>` that reuse other objects, each with a `transform`; `<build>` with
  `<item objectid transform>`: **only objects referenced by an item may be output** [V]. A
  transform is 12 numbers `m00 m01 m02 m10 m11 m12 m20 m21 m22 m30 m31 m32` (row-vector
  convention, translation last) [V]. Unit attribute on `<model>`: micron, millimeter,
  centimeter, inch, foot, meter; **default millimeter** [V]. Right-handed coordinates [V].
  Object `type`: model, solidsupport, support, surface, other [V]. Colours, materials, textures
  (Materials extension), slices, beam lattices, boolean shapes, volumetric data and toolpaths are
  extensions [V]. **Triangles only, no curved surfaces.**
- **What the spec guarantees.** For `model` and `solidsupport` objects the mesh *must* have
  manifold edges, consistently oriented neighbours and outward normals, "a continuous surface
  without holes, gaps, open edges, or non-orientable surfaces", and at least 4 triangles; it
  may self-intersect, and consumers must accept that [V]. That is exactly what Solidify's
  `export` needs.
- **Read effort.** Format logic 3 days (parts, relationships, objects, components, nested
  transforms, units, build items, production extension paths, skipping non-`model` objects, refusing
  a package that *requires* an extension Solidify cannot honour such as beam lattice [K: the
  `requiredextensions` attribute]) + ZIP/inflate 2.5 + XML 2 + transforms 0.75. **About 8 days
  the first time**, then the ZIP and XML blocks are free for AMF and others.
- **Pitfalls.**
  - *Multi-file packages.* Bambu Studio and OrcaSlicer write a root `3D/3dmodel.model` with **no
    geometry**, only components whose `p:path` points to `/3D/Objects/object_1.model`; each file
    has its own object-id space ([Production extension 1.1.2](https://github.com/3MFConsortium/spec_production/blob/1.1.2/3MF%20Production%20Extension.md) [V], [anatomy of a Bambu 3MF](https://dev.to/joyfunc/whats-actually-inside-a-bambuorca-3mf-24p0) [V, blog]). Tools without support (PrusaSlicer) reject such files, so a reader
    that handles them is a feature.
  - Transforms on the build item **and** on nested components; a slicer file is in plate space,
    already placed on the bed.
  - One file, several plates and parts: several solids.
  - Slicer-specific parts (modifiers, support blockers, negative volumes) live in vendor
    metadata files outside the spec [K]; objects of type `support` or `other` are skipped. (Built since this study
    was written: the reader now reads those files and leaves such parts out and counts them, and refuses a
    negative volume by name: [3mf-audit.md](3mf-audit.md).)
  - Real files break the manifold rule now and then [K]; the pipeline reports what it finds.
  - Units differ between files; the per-file `unit` is a good default for the window's selector
    (question 3).
- **Fusion.** Yes, as a mesh body [V].
- **Priority and recommendation.** **Recommended, second.** The best-defined input and the
  natural successor of STL for the community the project comes from. Do it after OBJ because it
  costs four times as much; if the budget is short, OBJ and PLY together are cheaper than 3MF alone.

### 4.3 PLY (Polygon File Format, Stanford triangle format)

- **Who and where.** Made at the Stanford Computer Graphics Laboratory, specified by Greg Turk
  in 1994 ([LoC](https://www.loc.gov/preservation/digital/formats/fdd/fdd000501.shtml) [V]). The usual output of **3D scanners and photogrammetry**: Artec Studio exports
  PLY with and without vertex colour ([Artec docs](https://docs.artec3d.com/as/17/en/projects.html) [V]); Metashape and RealityCapture list it too (secondary sources [V]); MeshLab
  and CloudCompare read and write it [K]. Fusion cannot open it [V].
- **Openness.** Openly documented, "not maintained through a formal governance structure"; the
  1994 Stanford notice allows use, copying, modification and distribution of the documentation
  without fee; no patent or licensing concerns reported ([LoC](https://www.loc.gov/preservation/digital/formats/fdd/fdd000501.shtml) [V]).
  Description: [Paul Bourke](https://paulbourke.net/dataformats/ply/) [V].
- **Encoding.** An ASCII header (`ply`, `format ascii|binary_little_endian|binary_big_endian 1.0`,
  `comment`, `element`, `property`, `end_header`), then ASCII or binary records in the order the
  header declares [V].
- **Stores.** One object: `vertex` (x, y, z, optionally normals, colours and anything else),
  `face` with a variable-length `property list` of vertex indices (read as a triangle fan [V]),
  optional extra elements. Types `char uchar short ushort int uint float double` [V]; the
  `int8`/`uint16`/`float32` aliases appear in the wild [K]. Point clouds are PLY files with
  vertices and no faces [V]. **No units, no axes** [V]. No transformations, instancing or curved
  surfaces [V].
- **Read effort.** 1.5 days: header parser, a generic record reader for both endiannesses,
  list properties; plus the shared triangulation. No ZIP, XML or JSON.
- **Pitfalls.** The face property is called `vertex_index` or `vertex_indices`; count types
  other than `uchar`; `double` coordinates (precision beyond `f32`); big-endian files; a
  `tristrips` element in some old files [K]; extra elements (`edge`, `material`) that must be
  skipped correctly; a file with no faces is a **point cloud**: refuse with a clear message.
  Scans are noisy, open and often non-manifold, and their vertices are not on a CAD surface:
  expect faceted results and a "not closed" verdict until the repair work exists.
- **Fusion.** No ([V]).
- **Priority and recommendation.** **Recommended, third.** Same cost as OBJ and the format that
  opens the scan workflow (scan, clean in MeshLab, PLY, Solidify). The README already lists it.

## 5. Family A, optional and later

### 5.1 OFF (Object File Format) - Optional

- **Who.** The format of Geomview, used by academic mesh collections and tools (Princeton
  Shape Benchmark, ModelNet, CGAL, MeshLab) [K]. Fusion: no [V].
- **Openness.** Documented in the [Geomview manual](https://geomview.sourceforge.io/docs/html/OFF.html) [V]; no licence statement found [?].
- **Encoding.** ASCII: optional header `[ST][C][N][4][n]OFF`, then vertex, face and edge counts
  (the edge count is not used), the vertices, then faces as *count + zero-based indices* with an optional
  colour; a binary variant exists [V]. **No units.**
- **Effort.** 0.5 day (plus triangulation). **Pitfalls:** the counts sometimes sit on the
  same line as `OFF`; comments with `#`; per-vertex colour and normal columns that must be
  skipped by the header prefix; binary OFF is rare.
- **Recommendation.** Optional: nearly free once PLY exists, little demand among CAD users.

### 5.2 AMF (Additive Manufacturing File Format) - Later

- **Who.** The ISO/ASTM answer to STL: presented by Hiller and Lipson in 2006 as "STL 2.0",
  first official revision in 2011, managed jointly by ISO and ASTM since 2013 ([Wikipedia](https://en.wikipedia.org/wiki/Additive_manufacturing_file_format) [V]). Adoption stayed
  weak next to 3MF (sources disagree on whether it is dying or just legacy [V via search]); the
  PrusaSlicer help lists AMF as supported but recommends 3MF instead ([Prusa help](https://help.prusa3d.com/article/supported-file-formats_1772) [V]). Fusion: no [V].
- **Openness.** **ISO/ASTM 52915:2020** (AMF 1.2), a standard sold by ISO/ASTM, with an XML
  schema and an implementation guide in Annex A ([ISO](https://www.iso.org/standard/74640.html) [V]). Whether the schema is freely downloadable: [?].
- **Encoding.** XML, either plain or **ZIP-compressed under the same `.amf` extension**, so the
  reader must detect which [V].
- **Stores.** `<object>` with a `<mesh>` of vertices and several `<volume>`s of triangles;
  materials and colours (RGBA 0-1, per volume, vertex or triangle), textures, `<constellation>`
  (instances with displacement and rotation, nestable), metadata; **units**: millimetre default,
  inch, feet, metre, micrometre [V]. **Optional curved triangles** (vertex normals and edge tangents,
  subdivided into flat triangles on reading) [V]: the only mesh format that can say "this edge is
  curved", and nobody uses it [K].
- **Effort.** 2 days of format logic **after 3MF** (ZIP, XML and transforms are shared); about
  8 days alone. **Pitfalls:** unit; zipped or not (`PK` magic); several volumes per object share
  one vertex list; constellations; ignore curvature and say so.
- **Recommendation.** Later, on demand: cheap after 3MF, but the audience is small and Fusion
  cannot open the file either, so users of old AMF archives would be the only ones who gain.

### 5.3 glTF 2.0 and GLB - Later

- **Who.** The "JPEG of 3D": web, AR, games, scene viewers; also AI text-to-3D and photogrammetry
  services [K]. Khronos Group; **ISO/IEC 12113:2022** ([ISO](https://www.iso.org/standard/83990.html) [V]). Fusion: no [V].
- **Openness.** "A royalty-free specification" ([repository](https://github.com/KhronosGroup/glTF) [V]); the licence text of the
  specification files was not read [?].
- **Encoding.** JSON (`.gltf`) with `.bin` buffers beside it or as base64 data URIs, or the
  single-file binary container `.glb` (12-byte header, a JSON chunk, a BIN chunk, little-endian)
  [V for little-endian buffers and data URIs; header layout K]. Images are separate and not needed.
- **Stores.** Scene graph of nodes (TRS or a matrix that must be decomposable [V]); meshes of
  primitives with modes triangles, strip and fan [V]; accessors with component types byte to
  float, `normalized`, `byteStride`, sparse storage [V]; **positions are float VEC3** [V];
  materials, textures, animations, skins (all ignorable). **Units are metres, +Y is up, right-handed**
  [V]. Triangles only. Extensions that matter: `KHR_draco_mesh_compression`,
  `KHR_mesh_quantization`, `EXT_meshopt_compression`, all ratified ([list](https://github.com/KhronosGroup/glTF/blob/main/extensions/README.md) [V]).
- **Effort.** JSON parser 1 day + the format 3 days (GLB, buffers, accessors with strides and
  sparse data, node transforms, primitive modes); meshopt or quantization +1-2; **Draco 8-15 days**
  [K estimate: a large entropy codec, not worth it]. Core only is enough for most files.
- **Pitfalls.** Metres and Y-up by definition (report them, do not rotate); vertices duplicated
  at every normal or UV seam (welding by position fixes it); meshes shared by several nodes
  (instancing); non-watertight, textured, organic content; quantised or Draco positions lie on a
  grid, not on a CAD surface, so the plane and cylinder search fails (tolerance model);
  several scenes.
- **Recommendation.** Later, only if asked: the content is mostly visual, organic and open,
  which suits the faceted M1 result at best until M5 (NURBS) exists.

## 6. Family B: CAD, B-rep and neutral formats (not recommended)

**The argument, once for all.** These formats already carry *exact* geometry: planes, cylinders,
NURBS and their topology. Solidify's reason to exist is to **rebuild** that geometry from
triangles. For a B-rep source there is nothing to rebuild; "converting to STEP" would be a
**translation** between two B-rep data models: read the exact surfaces, curves and topology,
heal and sew them, write them as `ADVANCED_FACE` entities. That is a different product,
for four reasons.

1. **The writer cannot do it.** `step/writer.rs` writes planes, cylinders, cones, tori, spheres,
   linear extrusions and B-spline *curves*. A translator needs B-spline *surfaces*, surfaces
   of revolution, trimmed faces with curves on surfaces and tolerance healing. That is the M5
   NURBS milestone, still an idea in the README.
2. **The readers are huge** (weeks to months each, see the table), mostly proprietary or
   versioned, and need the vendors' kernels or test files to be sure.
3. **The user already has the tool.** Fusion imports IGES, JT, Parasolid, SAT, SMT, 3DM and the
   native files of SolidWorks, Inventor, CATIA, NX, Creo and Solid Edge, **and exports STEP**
   ([V]). Free alternatives that do exactly this exist (FreeCAD, Open CASCADE based tools [K]).
4. **No added value.** The recognition, alignment and deviation report of Solidify have no job
   when the surfaces are given.

The one exception is a B-rep file that only holds a *tessellation* (a JT "visualisation" file,
the render mesh of a 3DM, a DXF of `3DFACE`s, an IFC `IfcTriangulatedFaceSet`): that is the mesh case
again, and each of those formats is more complicated to read than the mesh formats above.
The sections below say what "to STEP" would mean for each.

| Format | What it holds | What "to STEP" would mean | Verdict |
|---|---|---|---|
| **IGES** | Curves, trimmed and NURBS surfaces, optional solid B-rep. ASCII, fixed 80-column records in five sections (Start, Global, Directory Entry, Parameter Data, Terminate) ([Wikipedia](https://en.wikipedia.org/wiki/IGES) [V], [Solid Edge help](https://soliddna.com/SEHelp/ST6/EN/importing_exporting_files/iges1a.htm) [V]). Last version 5.3 (1996), ANSI standard; interest fell after STEP appeared in 1994 [V]. Spec free as a PDF through the US Product Data Association (the linked copy is archived) [V]. | Translation of entities (planes, cylinders, trimmed surfaces 144, NURBS 128...) [K]. Many IGES files are **surfaces without topology**: they must be sewn into a solid, the classic IGES pain. | No. Fusion imports IGES and exports STEP. 60-120 days [K estimate]. |
| **JT** | Siemens format for visualisation: faceted geometry at several levels of detail, optional B-rep (JT B-rep, XT B-rep, STEP B-rep in V2), PMI, assembly tree. **ISO 14306** (V1 2012, V2 2017, later parts 2025-2026), "neutral and royalty-free"; Siemens publishes a format reference (10.6, 2024) ([Wikipedia](https://en.wikipedia.org/wiki/JT_(visualization_format)) [V], [ISO](https://www.iso.org/standard/89233.html) [V]). | If only meshes are inside: the mesh case, from LOD 0. If a B-rep is inside: a translation. | No. Compressed codecs, lossy quantisation, versions: 30-60 days [K estimate]. Fusion imports JT. |
| **Parasolid** `.x_t` text, `.x_b` binary | Exact B-rep of the Parasolid kernel (SolidWorks, NX, Solid Edge, Onshape...). Kernel proprietary; the XT format is documented (a 2006 reference is cited) but needs the **schema** of the file's version to be decoded ([Wikipedia](https://en.wikipedia.org/wiki/Parasolid) [V], [Okino](https://okino.com/solutions/parasolid.htm) [V], [Siemens note](https://support.sw.siemens.com/en-US/okba/PL8658242/What-are-the-differences-in-Parasolid-file-formats/index.html) [V]). Licence terms of the reference: [?]. | Translation of a very rich B-rep model. | No. 40-90 days [K estimate]. Fusion imports it (commercial subscription only [V]). |
| **ACIS** `.sat` text, `.sab` binary | B-rep of the ACIS kernel (Spatial). The format was published for **version 7.0** (about 2001) and an older 4.0; newer versions are **not public** ([Wikipedia](https://en.wikipedia.org/wiki/ACIS) via search [V], [CAD Exchanger](https://cadexchanger.com/blog/3d-formats-overview-acis/) [V]). Fusion itself imports "up to ACIS version 7" [V]. ACIS data also travels inside DXF `3DSOLID` ([Blender manual](https://docs.blender.org/manual/en/3.6/addons/import_export/scene_dxf.html) [V]). | Translation; version 7 only is feasible. | No. 30-60 days [K estimate]. |
| **Rhino 3DM** | NURBS curves and surfaces, B-reps, meshes, SubD, layers. **openNURBS** is McNeel's open-source toolkit ("reads and writes all Rhino 3DM files"; the repository's licence is zlib-style, McNeel says "no restrictions") ([McNeel](https://developer.rhino3d.com/guides/opennurbs/what-is-opennurbs/) [V], [LICENSE](https://raw.githubusercontent.com/mcneel/opennurbs/8.x/LICENSE) [V]). Chunked binary with compressed chunks, many versions [K]; Rhino stores even cylinders as NURBS or extrusions [K]. | Translation that needs a NURBS-surface writer (M5). Only its render meshes would be the mesh case. | No. 40-80 days [K estimate]. Fusion imports 3DM (commercial only [V]); Rhino exports STEP. |
| **IFC** | Building information model: walls, slabs, MEP. **ISO 16739-1** (2018, 2024 edition [V]); schema open (EXPRESS); encodings: STEP-File `.ifc` (ISO 10303-21, the common one), ifcXML, ifcJSON, ifcZIP, RDF, HDF ([Wikipedia](https://en.wikipedia.org/wiki/Industry_Foundation_Classes) [V]). Geometry as swept profiles, CSG, B-reps, NURBS or tessellated sets (`IfcTriangulatedFaceSet`, `IfcPolygonalFaceSet`, `IfcAdvancedBrep`) ([IFC 4.3 docs](https://ifc43-docs.standards.buildingsmart.org/IFC/RELEASE/IFC4x3/HTML/lexical/IfcTriangulatedFaceSet.htm) [V]). Documentation copyright buildingSMART, "some rights reserved" [V]. | An evaluator for swept solids and CSG plus placement trees and units: a BIM geometry engine. | No. 60+ days [K estimate]. Not in Fusion's list [V]; Revit and open tools such as IfcOpenShell cover it [K]. Note: IFC-SPF shares the Part 21 syntax with STEP. |
| **DXF / DWG** | AutoCAD exchange. DXF: ASCII or binary, published by Autodesk ("incomplete"), ACIS solids undocumented, units in `$INSUNITS` when present ([Wikipedia](https://en.wikipedia.org/wiki/AutoCAD_DXF) [V]). 3D content: `3DFACE`, polyface and polygon meshes, `MESH`, `3DSOLID` as embedded ACIS [V, Blender manual]. DWG is **proprietary**: Autodesk publishes nothing, the Open Design Alliance reverse-engineered a partial spec, LibreDWG is GPLv3 and reverse-engineered ([LibreDWG](https://www.gnu.org/software/libredwg/manual/html_node/Overview.html) [V]). | DXF `3DFACE` soups would be the mesh case (2.5 days of ASCII parsing), but they are open surfaces (terrain, TIN) far more often than solids [K]. DWG: not feasible. | No. Revisit DXF only if a user asks. Fusion imports both (its DXF focus is 2D sketches [?]). |
| **Native CAD** (SolidWorks `.sldprt`, Inventor `.ipt`, CATIA `.CATPart`, NX `.prt`, Creo `.prt`, Solid Edge `.par`, Fusion `.f3d`) | Proprietary. A `.sldprt` is an OLE compound file with Parasolid data inside, "exact file format specifications are not available"; third parties read it only with licensed SDKs such as HOOPS Exchange or CAD Exchanger ([HOOPS](https://docs.techsoft3d.com/hoops/exchange/start/format/solidworks_reader.html) [V]). | Not feasible without the vendors' SDKs, and pointless: each of these programs exports STEP, STL, 3MF and OBJ. | No. All are in Fusion's list [V]. |
| **FreeCAD `.FCStd`, OCCT `.brep`** | `.FCStd` is a ZIP with `Document.xml`, `GuiDocument.xml` and one OpenCASCADE BREP file per object ([FreeCAD wiki](https://wiki.freecad.org/File_Format_FCStd) [V]); the BREP text format is OCCT's [K]. Open, but the whole value is in a tool that already exports STEP. | Translation of OCCT shapes. | No. |

## 7. Family A formats not recommended, and family C

### COLLADA `.dae`

Khronos XML format, version 1.5.1 published in November 2025, "royalty free"; stores meshes **and
B-rep**, scenes, shaders, physics, kinematics and animation; a `.zae` ZIP variant
([Khronos](https://www.khronos.org/collada/) [V]). Units in `<asset><unit meter>` and an
`<up_axis>` (default Y_UP; importers disagree when it is missing [V via search]). Geometry as
`<triangles>`, `<polylist>`, `<polygons>` with interleaved per-input index offsets, in nodes with
transforms [K]. ISO/PAS 17506 [K]. About 3 days once the XML block exists. **No:** a legacy
interchange format (SketchUp and game tools) superseded in practice by glTF, not in Fusion's
list [V], little demand from CAD users. If XML is already there for 3MF, it stays an easy yes
later.

### FBX

Autodesk's proprietary scene format. There is **no public specification**: the binary layout
was reverse-engineered and published by Blender developers, who describe it as incomplete,
with an unknown footer ([Blender post](https://code.blender.org/2013/08/fbx-binary-file-format-specification/) [V]): a header "Kaydara FBX Binary", nested node records, 64-bit
offsets from version 7.5, typed properties, arrays optionally deflate-compressed [V]. How
geometry and transforms are encoded is not in that post (polygon vertex indices with a
negated last index, pivots and pre/post rotations [K]). The FBX SDK is Autodesk's licensed
library; its terms restrict redistribution and are discussed in forum threads that are not
authoritative ([forum](https://forums.autodesk.com/t5/fbx-forum/about-fbx-sdk-2020-license/td-p/11655924) [V]). Fusion imports FBX [V]. **No:** 8-12 days, a
reverse-engineered format whose semantics change between versions, needs inflate, and its
audience (animation and games) has the least overlap with solids.

### VRML (`.wrl`) and X3D (`.x3d`)

VRML97 is ISO/IEC 14772-1:1997; X3D is its royalty-free successor, ISO/IEC 19775, with an XML
encoding, a "classic VRML" text encoding (19776-2) and a compressed binary one (19776-3)
([Wikipedia](https://en.wikipedia.org/wiki/X3D) via search [V]). Geometry is an `IndexedFaceSet`
(`coordIndex`, faces closed by `-1`) inside nested `Transform` nodes, with `DEF`/`USE` reuse
[V, K]. Artec Studio still exports VRML [V, Artec docs]; colour 3D-printing services accepted
VRML/X3D [K]. Not in Fusion [V]. **No:** a legacy format; 3-4 days for VRML97 text alone, 5 with
X3D XML; no user asked.

### 3DS, USD/USDZ, Blender, SketchUp and the rest

- **3DS** (Autodesk 3D Studio): 1990s chunked binary with a 16-bit limit on vertices per mesh [K]. No.
- **USD / USDZ** (Pixar): Fusion imports `.usdz` [V]; OpenUSD is under a modified Apache 2.0
  licence ([Fedora review](https://gitlab.com/fedora/legal/fedora-license-data/-/issues/304) [V]). USDZ is an uncompressed ZIP holding `usdc`/`usda`/`usd`
  layers [K]; the crate (`usdc`) binary format and the composition rules (references, variants)
  make a reader from scratch a very large job [K]. No.
- **Blender `.blend`**, **SketchUp `.skp`** (SDK-only, Fusion imports it directly [V]), **Cinema 4D**,
  **Maya**, **3ds Max**: proprietary scene files. No.
- **Draco `.drc`**, **OpenCTM**: compressed mesh codecs [K]; no.
- **Finite-element and scientific meshes** (VTK, Gmsh `.msh`, Nastran `.bdf`, Abaqus `.inp`) [K]:
  surface skins of simulation meshes, a few users; no.
- **Slice and toolpath formats** (SLC, CLI, G-code) [K]: contours, not surfaces; no.

### Family C: point clouds and volumetric data

Not relevant for Solidify.

- **Point clouds**: LAS 1.4 (ASPRS, public; revision R15 published 2019) and its
  compressed form LAZ (OGC community standard; LASzip relicensed to Apache 2.0 in 2021) ([LAZ 1.4](https://www.ogc.org/announcement/ogc-announces-publication-of-the-laz-1-4-community-standard/) [V], [LAS 1.4 approval](https://lidarmag.com/2011/11/21/las-1-4-specification-approved-by-asprs-board/) [V]);
  **E57** (ASTM E2807: the standard is sold, a free reference library `libE57Format` is
  open source under the Boost licence ([libE57Format](https://asmaloney.github.io/libE57Format-docs) [V])); plain `XYZ`, `PTS`, `PCD` text or PLY without faces [K].
  They hold points, no surface. Turning them into a closed solid is *surface reconstruction*
  (Poisson, ball pivoting, alpha shapes [K]): a research area of its own, noisy, and at odds with
  Solidify's premise that the vertices lie exactly on the original surface. The workable
  route already exists outside: reconstruct a mesh in CloudCompare or MeshLab, save PLY or OBJ,
  convert with Solidify. This is one more reason to take **PLY**.
- **Voxels and CT**: DICOM stacks (medical), industrial CT volumes, NRRD, NIfTI, `.vox` [K].
  A mesh is only obtained after choosing a threshold or segmenting and running marching
  cubes (the patent US 4,710,876 expired in 2005, [Wikipedia](https://en.wikipedia.org/wiki/Marching_cubes) [V]) or an equivalent; segmentation tools such as
  3D Slicer already export STL, OBJ and PLY [K]. Scanning-grade noise again. No.

## 8. Other candidates that came up

- **STEP as an input (faceted).** CAE tools, some scanners and the first milestone of this very
  project (M1) write STEP files whose solids are made of planar triangular faces
  (`FACETED_BREP`, or AP242 tessellated entities such as `TRIANGULATED_FACE` [K]). Reading
  them as a mesh and running the whole pipeline would turn a faceted STEP into a recognised
  one. Needs a Part 21 reader for a handful of entities (4-6 days; `step/testkit.rs` is a test-only reader
  of Solidify's own output, not a general one). Niche; a Fusion user already has the same file
  as a STEP and cannot edit it either, which is a real use case. **Later (idea)**, ask the maintainer.

## 9. Open questions for the maintainer

My suggested answer is in parentheses.

1. **Order.** OBJ, 3MF, PLY as in the README, or OBJ and PLY first (6 days together, then 3MF with
   its 8)? (OBJ, then 3MF, then PLY, as the README says; OBJ and PLY first if time is short.)
2. **Precision.** Keep `Mesh` in `f32` for every format? Formats with `f64` or long decimals lose
   digits just as decimal STLs do, and the snapping of round decimals still works. (Yes, for now.)
3. **Units.** Should a reader that finds a declared unit (3MF, AMF, glTF, DAE) preselect it in
   the window and on the command line, with the user still free to change it? That needs
   `LoadedModel` to carry an optional unit and `LengthUnit` to gain micrometre and foot (or the
   numbers to be scaled, which Solidify never does). (Preselect; add the two units.)
4. **Up axis.** Only report the declared axis and never rotate? (Yes, as the window already says
   "STL does not say".)
5. **Several objects.** One solid per object in one STEP file? Merge them? Ask the user which to
   convert? Do OBJ `o`/`g` groups split solids? (One solid per 3MF/AMF object; OBJ groups do not split;
   a file with several shells already gives several solids.)
6. **Where do the parsers live, and the "no dependencies" rule.** Hand-written inflate, ZIP, XML
   and JSON are about 1,500 lines of untrusted-input code. In `solidify-core`, in modules under one
   `formats` folder, or in a new dependency-free crate? Is a vetted external crate ever acceptable
   for inflate? (In `core`, no dependencies, with size and depth limits.)
7. **Repair first?** OBJ, PLY and glTF are mostly open meshes; the repair on `mesh-dev` decides
   how often they convert at all. Should the new readers wait for it? (Readers do not depend on it;
   the real value arrives together.)
8. **Colours and materials.** Ignore them (and say so), or later write them into STEP (3MF and
   OBJ carry them)? (Ignore.)
9. **B-rep family.** Confirm that none of it belongs here, and that the answer for a user with an IGES or
   Parasolid file is "open it in Fusion and export STEP". (Confirm.)
10. **STEP-as-input idea** of section 8: interesting or not? (Park it.)
11. **Window and languages.** Five texts per language name "STL" today; the new readers need neutral
    wording and per-format error texts, times 17 machine-made translations. Accept the extra review debt? (Yes; keep
    the texts few and format-neutral.)
12. **Test files.** Generate small fixtures in code, as `testutil.rs` does, rather than commit third-party
    files whose licences differ (Stanford scans, Khronos samples). (Generate.)
13. **Status indicators.** The badge names, one per line of the table: STL, OBJ, 3MF, PLY, OFF, AMF,
    glTF/GLB, COLLADA, FBX, VRML/X3D, DXF, STEP (faceted), IGES, JT, Parasolid, ACIS, Rhino 3DM, IFC, DWG,
    Native CAD, FreeCAD/OCCT, Point clouds, Voxels/CT. States: **Supported**, **Recommended**, **Optional**,
    **Later**, **Not planned**. (One indicator for each of STL, OBJ, 3MF, PLY, OFF, AMF and glTF/GLB;
    everything else as a single "not planned" line that links to this study.)

## 10. What was not verified

- The licence text of the glTF specification files, of the IFC schema files, of the Parasolid XT
  reference, and whether the AMF schema is free to download.
- The 10,000-element limit of Fusion's mesh-to-BRep conversion: the Autodesk article returned
  HTTP 403 and I only saw a search summary of it.
- Whether Fusion's DXF import reads 3D faces at all.
- The effort figures. They come from my reading of each format's structure, not from
  implementations; the ones for the CAD formats are guesses to show the order of magnitude.
- Nothing was run: no file of any of these formats was parsed, and no cargo command was
  executed (no code changed).
