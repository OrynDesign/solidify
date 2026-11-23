# Inspect: checking the result without opening the CAD

The point of Solidify is a STEP file that behaves as if the original CAD had written it, so the person must be able to see, in the tool,
**what was recognised** and **how far it is from the STL**, before saving. Three things came out of it: a *deviation map* and a *shape
map* in the 3D view, a list of the faces with their numbers (and, first of all, the triangles that were *not* recognised), and a
machine-readable report of the same from the command line.

## What is shown

**Model / Deviation / Shapes:** a selector floating at the top left of the 3D view, with its legend under it.

- *Model*: the preview as it is, drawn by the shader that was there (untouched).
- *Shapes*: every triangle painted by the kind of face it became (flat face, cylinder, cone, torus, sphere, free-form wall) and **not
  recognised** (leftover flat triangles, in a strong red; always listed, a zero too). The legend gives the number of faces of each kind
  (of triangles, for the unrecognised ones, which are faces of the file one by one).
- *Deviation*: a heat map. Each corner of each triangle has the distance of its vertex from the result; the ramp (blue on the surface,
  then cyan, green, yellow, red) runs from 0 to the 99th percentile of the vertices, never less than 1e-5 of the diagonal of the model, so
  that a perfect model is uniformly blue and the legend says how small the scale is. The legend shows the ramp with its ends in the unit
  chosen for the output and the largest, the mean and the 95th percentile. Vertices beyond the scale take the end colour: the worst spots.
- Both maps keep the shading and the orange of back faces, so a hole in the model still shows; the orange is not one of the colours of the
  kinds. A deviation map by vertex does not show the sagitta of tessellated curves (the gap in the middle of a facet): by design it is the
  same number as the "Deviation" line of the result card.

**Faces** (a section of the inspector, shown while a map is on and its analysis is there): the recognised faces grouped by kind, each row
with its main number (area of a flat face, R of a cylinder or a sphere, the half angle of a cone, R and r of a torus, the length of a
free-form wall) and the largest deviation; a selected face shows all its numbers. The first group is the **leftover triangles**, grouped
into connected patches, because it is what the person wants to know first. Selecting a row dims the rest of the model and brightens that
face or patch; a second click clears it. Picking a face with the mouse is not done (it needs a ray cast and a decision about clicks versus
the camera). A group lists at most 200 rows (by area while the shapes are shown, the worst by deviation while the deviation is shown).

**Report** (`solidify convert ... --report FILE`, `solidify info ... --report FILE`): JSON (any name that does not end in `.csv`) or CSV
(`.csv`). A face is the exporter's face; the leftover triangles are reported as patches (`kind: "leftover"`), not one entry each. `info`
writes it without converting (repairing the model first, as `convert` does) and takes `--unit`, `--shapes`, `--planar`, `--triangles`,
`--no-repair` and `--overwrite` only together with `--report`. The report is never written over the model or the converted file, over
another file only with `--overwrite`, and this is checked before any work.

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

`id` is the number of the face in the STEP file (from 0; the unrecognised triangles have numbers too, which is why the ids of `faces`
skip). `mode` is `aligned`, `shapes`, `planar` or `triangles`. A number that is not finite is `null`; numbers are in the unit of the
model. Keys are added at the end of an object without a new version; one that is removed, renamed or changes its meaning raises `version`.
Keys and their order are pinned by a test. The CSV has the columns `id, kind, triangles, area, min_x..max_z, max_deviation, mean_deviation,
concave, radius, major, minor, half_angle, length, axis_x..z, point_x..z, offset` (a column that does not apply to the kind is empty; for
a plane the axis columns are its normal).

**What the numbers of a report are:**

- `area` and `bounds` of a face are those of **its triangles**, not of the STEP face: the facets of a cylinder cut inside it. Per face the
  area differs from OpenCASCADE's area of the STEP face by up to 4e-4 on the bracket (about 1% on tiny faces of a `--planar` file); added
  up over all the faces it is the area of the mesh (to 1e-9).
- `model.triangles` leaves out the degenerate triangles that were dropped (the `Read` line of the command line counts them).
- `totals.faces` counts the recognised faces **and** the triangles that no face took; `faces` lists the recognised faces only.
  `totals.kinds.leftover.faces` counts triangles, `totals.patches` the patches. With `--triangles` nothing is recognised: `faces` is empty
  and `totals.faces` is the number of triangles.
- `deviation` is the number of the *Deviation* line: measured to the surfaces as if unbounded, not to the B-spline edges; the 99th
  percentile never exceeds the maximum.
- The STEP header holds the file name and the time, so two conversions of one model are byte for byte equal only after `DATA;`.

## The API (core)

Module `solidify_core::inspect`, no new dependency (the report is written by hand: a small JSON writer that escapes strings and writes
`null` for a number that is not finite). `analyse(&LoadedModel, FaceMode) -> Result<Analysis>`; `Analysis` has `mesh()`, `faces()` and
`patches()`, `owner(t)` (`Owner::Face(i)` or `Owner::Patch(j)` of triangle `t`), `vertex_deviations()`, `deviation()` (max, mean, 95th and
99th percentile), `totals()`, `export(..)`, `write_report(path, ..)` (atomically), `report_json(unit)`, `report_csv()`, `memory_bytes()`.

**What is shown IS what is written.** `Analysis` owns the `Brep` that `write_brep` writes. `export` does not recognise again: the window,
when it has an analysis of the model for the surfaces setting in use, converts from it, so the faces on screen and the faces in the file
are the same object (and Convert is faster by the whole of the recognition); so does `convert --report`. A test checks that the counts and
the deviation of `analyse` equal the `ExportReport` of `export_with` for eleven parts in all four modes, and that the files are the same.

## The window

Modules: `inspect.rs` (state, the worker, the colour data; no OpenGL: portable and tested), `inspect_gl.rs` (the OpenGL part: its own
shader and buffers), `inspect_panel.rs` (the selector and the legend), `inspect_list.rs` (the list of faces); in the existing files only
hooks.

- **Off the UI thread, once.** Choosing a map the first time spawns a worker that runs `analyse` and builds the colour data and the rows of
  the list; the legend shows "Analysing the model..." and the window goes on. The result is kept until the model, or the Surfaces setting,
  changes. A model that cannot be exported cannot be analysed: the legend says why. A frame only draws.
- **Drawing.** The maps need a colour for each face, which the welded vertex buffer of the preview cannot hold (a vertex is shared by
  faces of different kinds). So the coloured view has buffers of its own: the triangles in the order of their face, each with its three
  corners (12 bytes of position) and a colour per corner (4 bytes). A selected face is a contiguous range: everything is drawn dimmed and the
  range is drawn again, bright, with the depth test `LEQUAL` and a hair of polygon offset. Its own shader (GLSL 1.40 like the existing one,
  the ramp as a uniform array): the shader of the plain preview is not touched, so *Model* looks exactly as before on every system. If the
  coloured view cannot be made, the plain model is drawn and the legend says why.
- The numbers in the face list use only symbols that every embedded font has (`R`, `L`, `°`, `²`).

**Cost** (release, a sphere of flat quads, 199,134 triangles, 98,125 faces): `analyse` 1.4 s and 65.6 MB held (329 bytes per triangle; 82.9
MB with every triangle a face of its own), the colour data and rows 0.06 s and 60 bytes per triangle until uploaded to the graphics card.
Extrapolated linearly to a million triangles: about 330 MB held, 540 MB at the peak, about 7 s of worker time. Nothing beyond 200,000
triangles was run.

## What is not verified

The queue and the Deviation and Shapes maps were seen working by the maintainer on Windows 11 and on Linux (Ubuntu 24.04), 2026-11-22. Not
recorded as tried on a screen: the highlight of a face and the faces list; never on a Mac or a real GPU. The OpenGL part is the riskiest (a
second shader and vertex layout), kept apart so that a failure shows "the colours cannot be drawn" and leaves *Model* working. Free-form
walls and B-spline edges: the vertices of such a wall are measured against its B-spline surface (`Curved::distance`), and the intersection
curves between surfaces show as the deviation of the vertices at their ends; a curve does not get a map of its own. The list of recognised
faces can have thousands of rows (a gear, a perforated plate); groups other than the unrecognised one start closed. The 35 texts are
machine-made.
