# Input formats study: which formats, and why

Which file formats Solidify could accept as **input** (STEP stays the only output). The conclusions drove the order of the readers:
STL (done), 3MF, PLY and OBJ (built: see [the status](../status.md) for how far each is checked; OBJ is on hold and was never tried with a
real file). Autodesk Fusion's *Insert Mesh* accepts STL, OBJ and 3MF as a mesh body, so for those three Solidify's gain is the
conversion to real faces; Fusion cannot open PLY at all, so there Solidify gives access too. Effort figures below are rough
estimates in days of work for one developer writing the reader from scratch with `std` only (`solidify-core` has no dependencies
for the readers).

## Verdicts

| Format | Verdict | Why |
|---|---|---|
| **OBJ** | built (on hold) | Cheapest format with the widest reach (CAD exports, printing sites, scans, game assets); ASCII, no units |
| **3MF** | built | Today's printing standard (ISO/IEC 25422:2025); the spec *requires* manifold, consistently oriented, outward meshes with explicit units. Costs the most (ZIP + XML), reusable |
| **PLY** | built | The exchange format of 3D scanners; Fusion cannot open it |
| **OFF** | optional | 0.5 day after PLY, little demand among CAD users |
| **AMF** (ISO/ASTM 52915), **glTF/GLB** (ISO/IEC 12113) | later, only on demand | AMF is cheap after 3MF but its audience is small and Fusion cannot open it; glTF is Y-up metres, mostly visual and organic content, Draco compression is 8-15 days |
| **COLLADA, FBX, VRML/X3D, DXF** | no | legacy or proprietary (FBX has no public spec), little CAD demand |
| **STEP as an input (faceted)** | later (idea) | A Part 21 reader for a handful of entities (4-6 days); a Fusion user already has the same faceted file and cannot edit it either, which is a real use case |
| **IGES, JT, Parasolid, ACIS, Rhino 3DM, IFC, DWG, native CAD, FreeCAD/BREP** | no | See below |
| **Point clouds, voxels/CT** | no | Surface reconstruction is a research area of its own; reconstruct a mesh in CloudCompare or MeshLab, save PLY or OBJ, convert with Solidify |

**Why the B-rep family stays out.** Those formats already carry exact geometry; Solidify's reason to exist is to *rebuild* it from
triangles. Converting them would be a translation between two B-rep data models, a different product: the writer would need B-spline
surfaces, surfaces of revolution, trimmed faces and tolerance healing; the readers are weeks to months each (IGES 60-120 days, JT
30-60, Parasolid 40-90, ACIS 30-60, 3DM 40-80, IFC 60+; DWG and native CAD files are proprietary and not feasible without the vendors'
SDKs); and Fusion, the maintainer's CAD, already imports all of them **and exports STEP**. The one exception, a B-rep file that only
holds a tessellation (a JT visualisation, the render mesh of a 3DM, DXF `3DFACE`s, an IFC `IfcTriangulatedFaceSet`), is the mesh case
again and harder to read than the mesh formats. For a user with an IGES or Parasolid file the answer is "open it in Fusion and export
STEP".

**What the mesh formats will and will not give.** Recognition of planes and cylinders relies on the vertices lying *on* the true
surface, with only the rounding of an `f32` as noise. That holds for meshes exported from CAD (3MF and OBJ from Fusion, SolidWorks, a
slicer) and fails for scans, photogrammetry and decimated or quantised game assets (PLY from a scanner, most glTF): those become the
faceted result with thousands of faces. Most OBJ, PLY and glTF files found online are not closed, so the repair decides how useful
they are.

## Policies for every reader

- **Never move the model.** Solidify does not rotate or scale: a glTF is Y-up, a COLLADA file declares its axis, an STL says nothing;
  report the declared axis, keep the numbers.
- **Units**: a declared unit preselects the unit (3MF has micron and foot, AMF micrometre and feet).
- **Colours, materials, textures, names**: read past them and say they were ignored.
- **Precision**: `Mesh` stays `f32`; formats that store `f64` or long decimals (3MF, OBJ, PLY `double`) lose digits exactly as a decimal
  STL does, and the snapping of round decimals applies.
- **Untrusted files**: caps on sizes, counts and nesting, no panics on malformed data.
- Fixtures are generated in code (or by the project's scripts), not committed from third parties, whose licences differ.
- Content, not only the extension, must tell a format apart when it is ambiguous (`.obj` is also compiled object files; `.amf` is XML
  or a ZIP with `PK` magic).

## Format facts to remember

**OBJ.** ASCII, `#` comments, `\` continues a line. `v` (an unofficial `r g b` after the position is common), `vn`, `vt`, `f` with any
number of corners (`v`, `v/vt`, `v//vn`, `v/vt/vn`), 1-based indices and **negative ones counted back** from the last vertex
(support varies between tools); `o`, `g`, `s`, `usemtl`/`mtllib`; free-form curves and surfaces (`curv`, `surf`) are ignored by most
tools and refused here. **No units, no up axis** (Y-up from DCC tools, Z-up from many CAD tools), no closed-solid or winding
guarantee. Quads and concave n-gons are triangulated; one vertex index per normal or UV repeats positions (the welding handles it); do
not split solids on groups. The repository's `.gitignore` ignores `*.obj` (fixtures under `tests/data/` are re-included).

**3MF.** A ZIP (Open Packaging Conventions) of XML parts; ZIP64 must be supported, the model part is found through the *StartPart*
relationship (`/3D/3dmodel.model` is only the recommended name). `<mesh>` of `<vertex>` (double text) and `<triangle>` in
counter-clockwise order, normal outward; `<components>` with a `transform` and `<build>` items (**only objects referenced by an item may be
output**); the transform is 12 numbers (row-vector convention, translation last); `unit` on `<model>`: micron, millimeter, centimeter,
inch, foot, meter, **default millimeter**; right-handed. Object `type`: model, solidsupport, support, surface, other. Triangles only.
For `model` and `solidsupport` the mesh must be manifold, oriented, outward, at least 4 triangles; it may self-intersect. Pitfalls:
**Bambu Studio and OrcaSlicer write a root `3D/3dmodel.model` with no geometry**, only components whose `p:path` points to
`/3D/Objects/object_1.model`, each with its own object-id space (the Production extension; PrusaSlicer rejects such files); transforms
on the build item *and* nested components (a slicer file is in plate space); modifiers and support blockers live in vendor metadata;
real files break the manifold rule now and then; a package that *requires* an extension Solidify cannot honour (beam lattice) is
refused. Audit against slicer layouts: [3mf-audit.md](3mf-audit.md).

**PLY.** ASCII header (`ply`, `format ascii|binary_little_endian|binary_big_endian 1.0`, `element`, `property`, `end_header`), then
records. `vertex`, and `face` with a variable-length list property named `vertex_index` or `vertex_indices` (count types other than
`uchar` occur); types `char uchar short ushort int uint float double` (aliases `int8`, `uint16`, `float32` appear in the wild);
`double` coordinates lose digits; big-endian files; extra elements (`edge`, `material`) must be skipped correctly; a `tristrips`
element in old files. **No units, no axes.** A file with no faces is a **point cloud**: refused with a clear message. Scans are noisy,
open and often non-manifold: expect faceted results.

## What was not verified

Effort figures are estimates from reading each format's structure; those for the CAD formats are order-of-magnitude guesses. Whether
Fusion's mesh-to-BRep conversion is limited to about 10,000 mesh elements was seen only in a search summary of an Autodesk article, and
whether Fusion's DXF import reads 3D faces at all was not checked. The licence texts of the glTF files, the IFC schema and the Parasolid
XT reference, and whether the AMF schema is free to download, were not read.
