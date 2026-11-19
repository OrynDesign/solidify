# Inspect: checking the result without opening the CAD

Design note (2026-11-13, branch `inspect-dev`), written before the code and brought up to
date with what was built. The point of Solidify is a STEP file that behaves as if the
original CAD had written it, so the user must be able to see, in the tool, **what was
recognised** and **how far it is from the STL**, before saving. Three things come out of it:
a *deviation map* and a *shape map* in the 3D view, a list of the faces with their numbers
(and, first of all, the triangles that were *not* recognised), and a machine-readable report
of the same from the command line.

## What was known

- Recognition happens in the export path only: `export_step` -> `prepare` (a `Solid`) ->
  `write_step` -> `Solid::brep(merge, cylinders, align)` -> `write_brep`. The window showed
  the mesh and never saw the faces before Convert.
- `brep::build` gives a `Brep`: one `Face` per planar or curved region (a region is exactly
  one face) and one per leftover triangle, **in the order of their first triangle**, with
  the surfaces (`Brep::curved`) and the plane of a flat face (normal and a vertex). It
  forgot which triangles belong to which face.
- M4 deviation (`brep::vertex_distances`) is **per vertex** and was computed there: for every
  vertex of the mesh, the distance to the surface of the region(s) it belongs to (the
  largest), or to the corner it was moved to. Only the largest and the mean left the
  function (`Brep::max_distance`, `mean_distance` -> `ExportReport`). It already works for
  every surface (`Curved::distance` has an arm for each of the four revolution surfaces and
  for the free-form wall). It does not see the gap between the flat facets of a
  tessellated curve and the true surface (by design: that gap belongs to the mesh).

So the per-vertex distances existed and were thrown away, and the faces existed and were not
linked to the triangles. Both were cheap to keep: `Brep` now has `triangle_face` and
`vertex_distance`.

## What is shown

**Model / Deviation / Shapes**: a selector floating at the top left of the 3D view (the
toolbar at the foot is too narrow for a third control at the smallest window), with its legend
under it. The selector waits below the note about a refused drop while that is on screen.

- *Model*: the preview as it is, drawn by the shader that was there (untouched).
- *Shapes*: every triangle painted by the kind of face it became: flat face, cylinder, cone,
  torus, sphere, free-form wall, and **not recognised** (leftover flat triangles, in a
  strong red; always listed, a zero too). The legend gives the number of faces of each kind
  (of triangles, for the unrecognised ones, which are faces of the file one by one).
- *Deviation*: a heat map. Each corner of each triangle has the distance of its vertex from
  the result; the ramp (blue: on the surface, then cyan, green, yellow, red) runs from 0 to the
  99th percentile of the vertices, never less than 1e-5 of the diagonal of the model, so that
  a perfect model is uniformly blue and the legend says how small the scale is. The legend
  shows the ramp with its ends in the unit chosen for the output, and the largest, the mean
  and the 95th percentile. Vertices beyond the scale are the end colour: the worst spots. The
  colour of a corner is the level of its distance (a byte); the shader applies the ramp with
  the same stops as the legend, so the legend is the key of the picture.
- Both maps keep the shading and the orange of back faces, so a hole in the model still
  shows. The orange is not one of the colours of the kinds.

**Faces** (a section of the inspector, shown while a map is on and its analysis is there): the
recognised faces grouped by kind, each row with its main number (area of a flat face, R of a
cylinder or a sphere, the half angle of a cone, R and r of a torus, the length of a free-form
wall) and the largest deviation; a selected face shows all its numbers (radius, length, axis,
concave, area, triangles, largest and mean deviation). The first group is the **leftover
triangles**, grouped into connected patches (a patch is a set of leftover triangles that touch),
because it is what the user wants to know first; "Every triangle belongs to a recognised face"
when there are none. Selecting a row dims the rest of the model and brightens that face or
patch; a second click clears it. Picking a face with the mouse in the 3D view is not done (it
needs a ray cast and a decision about clicks versus the camera). A group lists at most 200 rows,
by area while the shapes are shown and the worst by deviation while the deviation is shown, and
says how many there are.

**Report** (`solidify convert ... --report FILE`, `solidify info ... --report FILE`): JSON
(`.json`, or any name that does not end in `.csv`) with the model, the totals, the deviation
statistics and one entry per face, or CSV (`.csv`) with one row per face. A face is the
exporter's face; the leftover triangles are reported as patches (`kind: "leftover"`), not
one entry each, which could be hundreds of thousands. The format is versioned
(`"version": 1`), its keys and their order are fixed and pinned by a test, numbers are written in
the unit of the model. `info` writes it without converting (repairing the model first, as
`convert` does) and takes `--unit`, `--shapes`, `--planar`, `--triangles`, `--no-repair` and
`--overwrite` only together with `--report`. The report is never written over the model or the
converted file, over another file only with `--overwrite`, and this is checked before any work.

### The format, version 1

```text
{ "format": "solidify-face-report", "version": 1,
  "model":     { "file", "unit", "triangles", "vertices", "mode" },
  "totals":    { "faces", "triangles", "area",
                 "kinds": { "plane" | "cylinder" | "cone" | "torus" | "sphere" | "free-form" | "leftover":
                            { "faces", "triangles", "area" } },
                 "patches", "edges": { "lines", "circles", "b_splines" } },
  "deviation": { "vertices", "max", "mean", "p95", "p99" },
  "faces":     [ one per recognised face, in the order of the STEP file ],
  "patches":   [ one per connected group of leftover triangles ] }

a face: { "id", "kind", "triangles", "area", "bounds": {"min", "max"},
          "deviation": {"max", "mean"}, "edges": {"lines", "circles", "b_splines"},
          "geometry": ... }             (a patch has no "geometry")
geometry: plane      {normal, offset}
          cylinder   {radius, axis, point, length, concave}
          cone       {half_angle (degrees), axis, apex, length, concave}
          torus      {major, minor, axis, centre, concave}
          sphere     {radius, centre, concave}
          free-form  {control_points, axis, origin, length, concave}
```

`id` is the number of the face in the STEP file (counting from 0; the unrecognised triangles
have numbers too, which is why the ids of `faces` skip). `mode` is `aligned`, `shapes`, `planar`
or `triangles`. A number that is not finite is `null`. Keys are added at the end of an object
without a new version; one that is removed, renamed or changes its meaning raises `version`.
The value of `format` was `openstl-face-report` until the rename of the program on 2026-11-19; the
rename left `version` at 1.
The CSV has the columns `id, kind, triangles, area, min_x..max_z, max_deviation,
mean_deviation, concave, radius, major, minor, half_angle, length, axis_x..z, point_x..z,
offset` (a column that does not apply to the kind is empty; for a plane the axis columns are
its normal).

**What the numbers of a report are** (each tried on the bracket, the domed pin and a cube with the current build):

- `area` and `bounds` of a face are those of **its triangles**, not of the STEP face: the facets of a cylinder cut
  inside it. Per face the area differs from OpenCASCADE's area of the STEP face by up to 4e-4 on the bracket (about 1% on
  tiny faces of a `--planar` file, as reported by the reviewer); added up over all the faces it is the area of the
  mesh (to 1e-9, as reported), and 9e-6 from OpenCASCADE's on the bracket and 1.2e-4 on the domed pin.
- `model.triangles` leaves out the degenerate triangles that were dropped: the domed pin has 13,954 in the report and
  13,963 in the file (the `Read` line of the command line says 13,963).
- `totals.faces` counts the recognised faces **and** the triangles that no face took; `faces` lists the recognised
  faces only. `totals.kinds.leftover.faces` counts triangles, while `totals.patches` counts the patches (groups of
  such triangles that touch). With `--triangles` nothing is recognised: `faces` is empty, `totals.faces` is the number
  of triangles (3,568 for the bracket) and there is one patch per connected group (1 for the bracket, 2 for the pin of
  two solids).
- `deviation` is the number of the *Deviation* line, see [the *Deviation* line](../usage.md#command-line): measured to the
  surfaces as if unbounded, not to the B-spline edges, and the 99th percentile never exceeds the maximum (it could by
  1e-8 before).
- The STEP header holds the file name and the time, so two conversions of one model differ in `FILE_NAME`: they are
  byte for byte equal only after `DATA;`.

## The API (core)

Module `solidify_core::inspect`, no new dependency. Core stays as it was: the report is written
by hand (a small JSON writer that escapes strings and writes `null` for a number that is not
finite).

```text
analyse(&LoadedModel, FaceMode) -> Result<Analysis>
Analysis::mesh()               the mesh the faces are of (turned round or cleaned by `prepare`)
Analysis::faces() / patches()  recognised faces in the order of the STEP file / leftover patches
Analysis::owner(t)             Owner::Face(i) | Owner::Patch(j) of triangle t
Analysis::vertex_deviations()  deviation of every vertex of mesh() (f32): the move of a corner node, else the
                               distance from the surfaces of its faces (not always the distance from the result)
Analysis::deviation()          max, mean, 95th and 99th percentile
Analysis::totals()             counts, triangles and area by kind
Analysis::export(output, ..)   writes the STEP file from these same faces
Analysis::write_report(path, ..)   the report, JSON or CSV by the name, atomically
Analysis::report_json(unit) / report_csv()
Analysis::memory_bytes()       an estimate of what it holds
FaceKind, Geometry, Face, Owner, Totals, Deviation, REPORT_VERSION
```

**What is shown IS what is written.** `Analysis` owns the `Brep` that `write_brep` writes.
`export` does not recognise again: the window, when it has an analysis of the model for the
surfaces setting in use, converts from it, so the faces on screen and the faces in the file are
the same object (and Convert is much faster, since recognition is most of its time); so does
`convert --report`. Without an analysis (no map was asked for) Convert works as it always did.
A test checks that the counts and the deviation of `analyse` equal the `ExportReport` of
`export_with` for eleven parts in all four modes, and that the files are the same.

## The window

New modules, so that the merge with the batch-conversion branch stays easy: `inspect.rs` (state,
the worker, the colour data; no OpenGL: portable and tested), `inspect_gl.rs` (the OpenGL part:
its own shader and buffers), `inspect_panel.rs` (the selector and the legend), `inspect_list.rs`
(the list of faces). In the existing files only hooks: a field in `App`, one call per frame and
the file written from the analysis in `app.rs`, the view passed on and the choice of what the
paint callback draws in `viewer.rs`, the position of the note in `overlay.rs`, one call in
`inspector.rs`.

- **Off the UI thread, once.** Choosing a map the first time spawns a worker (like loading
  and converting do) that runs `analyse` and builds the colour data and the rows of the list;
  the legend shows "Analysing the model..." and the window goes on. The result is kept until the
  model, or the Surfaces setting, changes; another model goes back to the plain view. A model that
  cannot be exported cannot be analysed: the legend says why, with the sentence of the inspector.
- **No work per frame.** Colours and ranges are made once. A frame only draws.
- **Drawing.** The maps need a colour for each face, which the welded vertex buffer of the
  preview cannot hold (a vertex is shared by faces of different kinds). So the coloured view has
  buffers of its own: the triangles in the order of their face, each with its three corners (12
  bytes of position) and a colour per corner (4 bytes), one buffer of colours per map. A selected
  face is a contiguous range of it: everything is drawn dimmed (faded towards the middle of the
  stage) and the range is drawn again, bright, with the depth test `LEQUAL` and a hair of polygon
  offset. Its own shader (GLSL 1.40 like the existing one, an extra attribute and varying, the
  ramp as a uniform array): the shader of the plain preview is not touched, so *Model* looks
  exactly as before, on every system. If the coloured view cannot be made, the plain model is drawn
  and the legend says why.
- **Texts.** 35 new texts in the 17 languages (machine-made like the others); the numbers in the
  face list use only symbols that every embedded font has (`R`, `L`, `°`, `²`).

## Cost, measured

Release build, a sphere of flat quads (199,134 triangles, 99,569 vertices, 98,125 faces), the
largest model the development server was asked to run:

| what | time | memory |
|---|---|---|
| `analyse` (recognition, faces, deviation, patches) | 1.4 s | the analysis holds 65.6 MB (329 bytes per triangle); the process grew by 101 MB while it ran (peak 108 MB) |
| `analyse` with every triangle a face of its own | 0.2 s | 82.9 MB (416 bytes per triangle) |
| scale, colour data and list rows (worker, after `analyse`) | 0.06 s (1 ms, 9 ms, 51 ms) | 60 bytes per triangle until uploaded (11.9 MB), then on the graphics card |

Extrapolated linearly to a million triangles: about 330 MB held (410 MB in the worst case of
one face per triangle), 540 MB at the peak, about 7 s of worker time, then 60 MB on the
graphics card (the processor's copy of it is freed once uploaded). Nothing beyond 200,000 triangles was run. The analysis is dropped when the model
or the Surfaces setting changes; while it is kept, Convert is faster by the whole of the
recognition.

## Risks and what is not verified

- **Not seen:** nothing of the window can be run here. The OpenGL part is the riskiest (a second
  shader and vertex layout, with no GPU to try them on); it is kept apart so that a failure shows
  "the colours cannot be drawn" and leaves *Model* working. The checklist for a hand test is in the
  report of the work.
- A deviation map by vertex does not show the sagitta of tessellated curves (the gap in the
  middle of a facet): by design, it is the same number as the "Deviation" line of the result
  card, so what the map shows is what the card says.
- Free-form walls and B-spline edges: the vertices of such a wall are measured against its
  B-spline surface (`Curved::distance`), so they show on the map; the intersection curves
  between surfaces are built through points taken onto both surfaces, so their error shows as the
  deviation of the vertices at their ends. A curve does not get a map of its own.
- Big models: the list of recognised faces can have thousands of rows (a gear, a perforated
  plate); groups other than the unrecognised one start closed, and a group shows at most 200 rows
  with a note.
