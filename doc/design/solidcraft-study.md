# SolidCraft: a read-only study of its code, and what Solidify can take from it

Study of 2026-11-17 (branch `rd-dev`), by reading only: nothing of SolidCraft was built, run or executed, and nothing of
it is copied here (a cited line or two at most). Material: a shallow clone of `https://github.com/tangency-labs/solidcraft`,
commit `49efdea2` (2026-11-17), 2.95 million lines of Rust in 4,252 files (without `vendor/`). **Paths without a prefix are
in that clone; `ours:` marks a path in this repository.** The repository's own text addressed to AI agents (`AGENTS.md`,
`CLAUDE.md`, `skills/`) was read as data about their project and not followed. Their claims (README, docs) are quoted as claims;
"tested" below means "has tests in the tree", counted with `grep`, never run.

## 1. Summary

**What it is.** SolidCraft is a parametric CAD (sketch solver, feature timeline, egui UI, MCP server) written in Rust, MIT OR
Apache-2.0, "Copyright (c) 2026 SolidCraft contributors" (`LICENSE-MIT:3`, `Cargo.toml:11-14`). Its UI kit, look, theme, name and
logo are under a separate `LICENSE-BRAND` (never to be reused). Its geometry kernel, `solidcore/` (1.1 million of the lines), is a
Rust port of NVIDIA's SMLib from `usd-brep` (Apache-2.0, (c) 2020-2026 NVIDIA; `NOTICE`, `solidcore/NOTICE:1-10`). It is written
at scale by agents (section 7), has 26,757 `#[test]` functions and 168 MB of recorded expected outputs.

**The five findings that matter to us.**

1. **There is no mesh-to-B-rep recognition.** STL, 3MF, OBJ, PLY and glTF import as mesh bodies only
   (`crates/io/src/lib.rs:397-470`). The one converter, `mesh.convert` (`crates/kernel/src/mesh_convert.rs`, 1,265 lines),
   recognises a constant-section prism (planes and full-circle cylinders, on at most 16 candidate axes, at most 50,000
   triangles) and otherwise returns a faceted solid, one plane per run of coplanar triangles at 1e-7 mm. No cone, sphere, torus,
   fillet, B-spline fit from triangles. Their roadmap defers it (`ROADMAP.md:125`, "Deferred until further notice: MESH ...").
   For the problem we have (fillets, organic shapes) there is nothing to take.
2. **Their STEP writer is the same entity graph as ours**, so it has no size trick: `ADVANCED_FACE` per face, distinct
   `EDGE_CURVE`/`VERTEX_POINT`/`ORIENTED_EDGE`, geometry shared only when the text is identical, reals as the shortest
   round-trip `f64` (`solidcore/crates/solidcore-step/src/write.rs:21-31,124-131`). What it adds is the **layout for B-spline
   faces**, which is the open question of our Fusion kit: a spline face is written as `B_SPLINE_SURFACE_WITH_KNOTS` (a complex
   entity when rational, `write.rs:521-550`) and its edges as `SURFACE_CURVE` carrying `PCURVE` +
   `DEFINITIONAL_REPRESENTATION` (`write.rs:383-415`, `write/topology.rs:605-631`). **Nothing in the repository tests or claims
   that Fusion, SolidWorks or Onshape open their files**, and their rules forbid producing such evidence (section 3, Q2).
3. **Their reader would read B-spline faces bounded by 3D edges only.** It ignores the file's own `PCURVE` entities and makes the
   pcurves itself with the kernel (`solidcore-step/src/topology.rs:30-34`); two fixtures in the tree (one written by `smlibpy`,
   the Python binding of SMLib, per its header; one by their previous exporter) are exactly such files. This says nothing about Fusion.
4. **NURBS fitting is a port of the NURBS Book for regular grids** (`solidcore/crates/solidcore/src/nurbs/srf_fit.rs`,
   `crv_fit/`), with no scattered-data fitting and no parametrisation of a triangle patch. Our `crates/solidify-core/src/nurbs/`
   (LSCM, adaptive banded least squares, foot-point correction) answers the question they do not ask. Their theory of blends
   (`solidcore/docs/generic-blend.md`: exact rational classes of rolling-ball fillets, certified nets) is worth reading for our
   canal fillets; there is little code to lift.
5. **Licence: nothing under GPL-3.0-or-later is blocked, nothing is worth porting today.** All candidates are MIT or Apache-2.0
   with notices to keep (section 5); the useful ones are small and cannot be taken without their kernel types. Their independent
   judgement of a STEP file (edge-off-surface and vertex-off-curve measures, section 3 Q5) is cheap to reimplement in our own
   checker, and catches what OpenCASCADE's volume, area and box do not.

**Recommendations, in order** (details in section 6): (a) add to the Fusion kit a second B-spline variant that uses
`SURFACE_CURVE` + `PCURVE` as their writer does, so that one session of the maintainer answers both questions (2 h); (b) write an
independent STEP geometry checker of our own (edge-off-surface, vertex-off-curve, loop gaps, declared versus measured uncertainty;
2-4 h); (c) test on the model F canal chains whether a rational circle-section parametrisation needs fewer control points than
the bicubic fit (6-8 h, a hypothesis); (d) port nothing now; (e) do not build their workspace.

## 2. Map of the repository

| Path | Rust lines | What it does | Licence of the code |
|---|---|---|---|
| `solidcore/crates/solidcore` | 1,118,070 | the kernel: port of SMLib (NURBS 85k, curves 69k, surfaces 146k, topology 133k, blends 200k, intersection 71k, offsets 42k, queries 38k, booleans 28k, sweeps 23k, healing 20k, primitives 19k) | Apache-2.0 (`solidcore/Cargo.toml:8`), derived from NVIDIA |
| `solidcore/crates/goldens` | 404,220 | runs every unit's cases against recorded outputs (`expected/`, 168 MB); `fixtures/` 130 MB | Apache-2.0 |
| `solidcore-ops` / `-record` / `-convert` / `-tess` | 61,703 / 14,665 / 6,355 / 15,277 | modelling API over the kernel; geometry as data (B-rep record, Part 21 parser, neutral STEP model); record to kernel conversion; display meshing | Apache-2.0 |
| `solidcore-step` / `step-export` / `step-import` | 17,077 / 7,719 / 90 | STEP reader and writer on the record; an older neutral-model writer and mapper | Apache-2.0 |
| `solidcore/crates/ssi`, `solidcore-ssi` | 11,778 / 2,187 | a surface-surface intersection of their own ("written without reading SMLib", `solidcore/docs/ssi.md:12-16`), not yet called by the kernel | Apache-2.0 |
| `solidcore/crates/nurbs-grid-mesh` | 2,998 | fast grid meshing of dense trimmed NURBS faces | Apache-2.0 |
| `crates/kernel`, `crates/smlib`, `crates/geom` | 73,251 / 26,518 / 34,786 | SolidCraft's own boundary over the kernel (mesh bodies, mesh conversion, sew, repair, blends glue); geometry helpers (fills, arcfit, mesh compare, simplify) | MIT OR Apache-2.0 |
| `crates/io`, `crates/format` | 46,895 / 1,403 | file formats: STEP via the kernel, IGES, STL, 3MF, OBJ, PLY, glTF, DXF, KiCad, Gerber, VRML; FreeCAD/Rhino through the external `cadmpeg` | MIT OR Apache-2.0 |
| `crates/engine`, `doc`, `sketch`, `render`, `gpu`, `mcp` | 335k, 103k, 40k, 62k, 20k, 8k | command registry, timeline, constraint solver, renderers, MCP server | MIT OR Apache-2.0 |
| `crates/ui-egui`, `ui-kit`, `look`, `theme`, `assets/branding`, `assets/icons/app` | 403k, 57k, 1k, 3k | interface | **ui-kit, look, theme, branding, app icons: LICENSE-BRAND, never reuse** |
| `vendor/` | not counted | forks of `egui-wgpu`, `winit` | their own licences, of no interest |

Size and checks: about 1.04 million of the 2.95 million Rust lines are in test or golden paths. Workspace lints forbid `unsafe`
(`Cargo.toml:156`, `solidcore/Cargo.toml:19`) and deny `unwrap`/`panic` in library code. The kernel crate depends only on `serde`
and `thiserror` (no `build.rs`); `solidcore-record` adds `serde_json`; `solidcore-tess` adds `spade`.

## 3. Answers to the seven questions

### Q1. Mesh to B-rep

**Evidence that import stays a mesh.** `mesh_import_feature_in` (`crates/io/src/lib.rs:405-470`) reads STL (`read_stl`, f32
triangles, line 1333), OBJ, PLY, 3MF or glTF into `MeshObject`s and checks them with `mesh_body_with_normals`
(`crates/kernel/src/meshbody.rs:97-127`): vertices are merged only when their coordinates are bit-equal, degenerate triangles are
dropped, winding is repaired; the result is a mesh body that "renders, measures, moves and exports; B-rep features refuse it"
(`meshbody.rs:1-2`, `docs/capabilities.md:63-69`).

**The only conversion**, `mesh.convert` (`crates/engine/src/cmd/mesh.rs:22,45-60`, feature at `crates/doc/src/eval.rs:11621-11635`,
function `convert_prismatic_mesh`, `mesh_convert.rs:38`):

- Limits: 50,000 triangles (`:13`), 8,192 boundary nodes (`:14`), 50 loops (`:18`), user tolerance 1e-6 to 1 mm, default 0.05 mm
  (`:42`, `mesh.rs:59`). Welding by a grid of cell `min(1e-7 x diagonal, 0.01 x tolerance)` with an 8 million comparison budget
  (`:90-135`); collinear slivers are split to remove T-junctions (`:140-224`).
- The mesh must be closed and consistently oriented, two triangles per edge (`:71-73`). Then, for each of the 16 most-used
  normal axes (`:77`), `extrusion` (`:224`) looks for two caps at the extreme heights (within epsilon) whose boundaries are the
  same loops, fits each loop with `solidcore::prism::fit::fit_loop` (a full circle if all nodes are within the tolerance of one,
  else a polygon of joined straight runs, `solidcore/crates/solidcore/src/prism/fit.rs:1-30`, "Not upstream"), requires every wall
  triangle to lie within the tolerance of one fitted segment (`wall_on`, `:381`), certifies the loop nesting by planar booleans
  (`certify_nesting`, `:650`) and checks the volume against `perimeter x height x tolerance` (`:366-370`). Only lines and
  whole circles exist as section segments (`:373-378`): no arcs, no cones, no taper (a 0.2 mm lean over 5 mm height is refused
  as "no prism", test at `:787`).
- Otherwise `faceted_solid` (`:455`): coplanar triangle groups grown from a seed plane within `COPLANAR = 1e-7` mm (`:23`), one
  planar face each; "a rounded wall stays a band of flat triangles rather than a cylinder the mesh does not certify" (`:82-86`).

**What is absent** (searched: `ransac`, `region grow`, `reverse engineer`, `fit_cylinder`, `fit_sphere`, `primitive detection`,
`segmentation` in `crates/`, `solidcore/`, `docs/`: no hit in geometry code). SMLib's `SmPointSet` only gives best-fit plane and
boxes (`solidcore/crates/solidcore/src/geom/point_set.rs:1-45`). Their own benchmark says it plainly: "`mesh.convert` only
handles planar and cylindrical meshes" (`docs/scx-hybrid/README.md:336`), and the models that tried to rebuild a Fusion-made
candle vessel from its STL had to model it by hand (`:326-345`).

**Against ours.** Ours recognises planes, cylinders, cones, spheres and tori from triangles on meshes up to hundreds of
thousands of triangles; theirs is a recogniser for one shape class on meshes of 50,000 triangles. The only idea of value:
**certify the result against the mesh afterwards** (nodes on the fitted loops, nesting, volume), which we do with our own
yardstick. Verdict: nothing to reuse.

### Q2. STEP out and in

**Written** (`solidcore/crates/solidcore-step/src/write/product.rs:166-418`, `write/topology.rs`, `write.rs`; app entry
`crates/kernel/src/step_out.rs`, `step.rs:6-16`):

| Item | What they write |
|---|---|
| schema, header | `FILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF { 1 0 10303 442 1 1 4 }'))` (`product.rs:418`); `FILE_DESCRIPTION`, `FILE_NAME` with 7 fields (`:405-417`); `APPLICATION_PROTOCOL_DEFINITION('international standard','ap242_managed_model_based_3d_engineering',2014,...)` (`:267-271`) |
| product structure | `PRODUCT`, `PRODUCT_DEFINITION_FORMATION`, `PRODUCT_DEFINITION`, `..._SHAPE`, `SHAPE_REPRESENTATION`, `SHAPE_DEFINITION_REPRESENTATION`; assemblies by `NEXT_ASSEMBLY_USAGE_OCCURRENCE` + `ITEM_DEFINED_TRANSFORMATION`; `ADVANCED_BREP_SHAPE_REPRESENTATION` linked by `SHAPE_REPRESENTATION_RELATIONSHIP` (`:272-370`); colours by `MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION` (`:402`) |
| units, uncertainty | millimetre, radian, steradian complex entities (`:272-288`); `UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(u), mm, 'distance_accuracy_value', 'confusion accuracy')` with `u` = the loosest tolerance of the record, its edges and vertices, at least 1e-6 mm (`:160,256-265,289-296`); context `GEOMETRIC_REPRESENTATION_CONTEXT(3)` + `GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT` + `GLOBAL_UNIT_ASSIGNED_CONTEXT` |
| solids | `MANIFOLD_SOLID_BREP`, `BREP_WITH_VOIDS` over `ORIENTED_CLOSED_SHELL`, `SHELL_BASED_SURFACE_MODEL` for open shells (`write/topology.rs:1-22,482-495`); `CLOSED_SHELL`/`OPEN_SHELL`; `ADVANCED_FACE` with `FACE_OUTER_BOUND`/`FACE_BOUND` of `EDGE_LOOP`/`VERTEX_LOOP` and `ORIENTED_FACE` for the second side (`:634-670`) |
| surfaces | `PLANE`, `CYLINDRICAL_SURFACE`, `CONICAL_SURFACE`, `SPHERICAL_SURFACE`, `TOROIDAL_SURFACE`, `DEGENERATE_TOROIDAL_SURFACE`, `SURFACE_OF_REVOLUTION`, `SURFACE_OF_LINEAR_EXTRUSION`, `OFFSET_SURFACE`, `RECTANGULAR_TRIMMED_SURFACE`, `B_SPLINE_SURFACE_WITH_KNOTS` (`write.rs:462-550`) |
| curves | `LINE`, `CIRCLE`, `ELLIPSE`, `HYPERBOLA`, `PARABOLA`, `POLYLINE`, `TRIMMED_CURVE`, `B_SPLINE_CURVE_WITH_KNOTS`, `SURFACE_CURVE`/`SEAM_CURVE` with `PCURVE` (`write.rs:358-440`) |
| numbers | `real()` writes Rust's shortest round-trip `{:?}` with a decimal point and `E` (`write.rs:21-31`): up to 17 digits, no rounding; non-finite becomes `0.`, each one is counted and the file is refused (`write.rs:21-23,141-149`, `product.rs:244-246,341-345`) |
| numbering, sharing | ids from 1 in order of creation, children before parents; simple geometric entities (points, directions, vectors, placements, curves, surfaces) shared when their text is identical (`Writer::push`, `write.rs:124-131`); topological entities (`VERTEX_POINT`, `EDGE_CURVE`, `ORIENTED_EDGE`, loops, faces, shells, products) always distinct (`add_distinct`, `:154`); complex entities with records in alphabetical order (`:160-171`) |

**B-spline faces and their boundary** (the question of our kit). `B_SPLINE_SURFACE_WITH_KNOTS(name, u_deg, v_deg, ((points)),
form, u_closed, v_closed, self_intersect, u_mult, v_mult, u_knots, v_knots, knot_spec)`, each control point its own shared
`CARTESIAN_POINT`; rational: `(BOUNDED_SURFACE() B_SPLINE_SURFACE(...) B_SPLINE_SURFACE_WITH_KNOTS(...)
GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_SURFACE(weights) REPRESENTATION_ITEM('') SURFACE())` (`write.rs:521-550`).
The bound of such a face is an `EDGE_CURVE` whose geometry is a `SURFACE_CURVE('', curve_3d, (PCURVE, PCURVE), .CURVE_3D.)` when the
edge has one or two uses; each `PCURVE('', surface, DEFINITIONAL_REPRESENTATION('', (curve_2d), ctx2d))` with the 2D context
`(GEOMETRIC_REPRESENTATION_CONTEXT(2) PARAMETRIC_REPRESENTATION_CONTEXT() REPRESENTATION_CONTEXT('2D SPACE',''))`
(`write.rs:383-415,425-436`; `write/topology.rs:605-631`). The pcurves are the kernel's exact ones from the record, so their faces
always have real trims; edges are not straight segments pretending to lie on the surface. The exception: a face that is an
analytic surface carried on a NURBS form is written as the analytic surface "with no pcurves" (`write/topology.rs:559`, `:614`).
Spline rounds that are of an exact class are promoted to `TOROIDAL_SURFACE` and free-form ones stay B-spline (tests at
`write/product.rs:885,920,936`).

**Files in the tree** (what real writers emit):
- `solidcore/crates/solidcore-step/tests/fixtures/discord-2026-10-30-fillet.step` (37,690 bytes, 15 faces, about 2.5 KB per
  face): header `smlibpy (SMLib kernel)`, AP214; 6 planes, 5 cylinders, 4 rational B-spline surfaces, 39 `EDGE_CURVE` on
  `LINE`/`CIRCLE`/`B_SPLINE_CURVE_WITH_KNOTS`, **no `PCURVE`, no `SURFACE_CURVE`**. A user report from Discord.
- `.../fixtures/rod_doubled_edge.step` (167,791 bytes, 7 faces): "SolidCraft's own export" by an earlier writer
  (`topology_tests.rs:2216-2231`): 3 rational B-spline surfaces, 12 `EDGE_CURVE`, again no `PCURVE`; 1,620 `CARTESIAN_POINT`
  (about 100 bytes per control point; ours is about 92). Their present reader **refuses** it: the folded rim has no closed-form
  pcurves and the kernel cannot make them, and the refusal names the face.
- Bytes per face by derivation: the entity graph per face is ours (one `ADVANCED_FACE`, bound, loop, one oriented edge per side,
  shared edge curves), so a small planar face costs the same order, about 700-900 bytes; I found no example in the tree to
  measure it more closely (the hand-written tetrahedron `step-export/src/tetra_disk.stp` is 3,477 bytes for 5 faces).

**Read.** The app's reader `crates/kernel/src/step_in/mod.rs` is a driver over `solidcore_step::topology` (`step_in/mod.rs:4`,
`:712`): manifold solid B-reps with voids, faceted B-reps, shell-based models; all the surfaces above; `SURFACE_OF_REVOLUTION`,
`SURFACE_OF_LINEAR_EXTRUSION`; B-spline curves and surfaces (rational, Bezier, uniform, quasi-uniform); `SURFACE_CURVE`,
`SEAM_CURVE`, `TRIMMED_CURVE`; length and angle units including `CONVERSION_BASED_UNIT`; assemblies (`docs/step-import.md:39`;
"not read yet: offset surfaces, pcurve-only edges"). Caps: 500,000 faces per solid, 5 million per file (`topology.rs:67,73`).
**Would it read our files?** Everything we write from `ours:crates/solidify-core/src/step/` is in the list: `MANIFOLD_SOLID_BREP`,
`BREP_WITH_VOIDS`, `ORIENTED_CLOSED_SHELL`, `ADVANCED_FACE`, `FACE_OUTER_BOUND`/`FACE_BOUND`, `EDGE_LOOP`, `ORIENTED_EDGE`,
`EDGE_CURVE`, `VERTEX_POINT`, `LINE`, `CIRCLE`, `B_SPLINE_CURVE_WITH_KNOTS`, `PLANE`, `CYLINDRICAL_SURFACE`,
`CONICAL_SURFACE`, `SPHERICAL_SURFACE`, `TOROIDAL_SURFACE`, `SURFACE_OF_LINEAR_EXTRUSION`, `SI_UNIT`,
`CONVERSION_BASED_UNIT`, `UNCERTAINTY_MEASURE_WITH_UNIT`, product entities. Our 3D-only edges are exactly what it accepts:
"The file's own PCURVE entities are not used" and a use without pcurve "gets its pcurve from the kernel" (`topology.rs:30-34`).
Whether it would accept a trimmed B-spline face whose boundary is straight chords off the surface depends on the gap: the reader
raises the edge tolerance to cover it and refuses beyond 1.0 mm (Q5). I did not check `LENGTH_MEASURE_WITH_UNIT` handling in
`CONVERSION_BASED_UNIT` beyond `units.rs:74`.

**Interoperability claims or tests.** None for Fusion, SolidWorks, Onshape (grep of `docs/`, `solidcore/docs`, `plan/`,
`skills/`, `ROADMAP.md`: the only "Fusion" hits are a candle vessel "modelled in Fusion" by a user, `docs/scx-hybrid/README.md:326`,
and trademark notes). FreeCAD/OpenCASCADE is used as an external oracle for volumes, areas and surface distance
(`docs/oracle.md:1-10`, `tools/freecad-oracle/`, `skills/solidcraft-checking/SKILL.md:20`). Their rules make a Fusion test
impossible by design: "do not drive, script, automate or extract data from commercial CAD products (Fusion, SolidWorks,
Onshape, ...): no test data, measurements ... or files produced with them" (`skills/solidcraft-ground-rules/SKILL.md:14`,
`CONTRIBUTING.md:150-154`). **So SolidCraft cannot answer our Fusion question, and asking them would not help.** One real-world
file from a commercial exporter is in the tree: an extract of a HOOPS Exchange STEP assembly with neutralised names
(`solidcore/crates/solidcore-ops/tests/data/assembly_extract.stp`, `step_assembly_real.rs:1-8`); it shows only that exporter's
non-conforming transformations.

### Q3. NURBS and fitting

| Topic | SolidCraft | Evidence | Ours (`crates/solidify-core/src/nurbs/`) |
|---|---|---|---|
| curve fit | global interpolation (plain, end derivatives, first derivatives), least squares with chosen knots, chord / centripetal / uniform parameters, knots by averaging (NURBS Book 9.2) | `solidcore/.../nurbs/crv_fit/p1.rs:224,267,420,485`, `p2.rs:205,246`, `p3.rs:241,344`; 4,385 lines | none (cubic through nine points in a prototype only) |
| surface fit | **regular grids only**: parameters per row and column, global interpolation, least squares with a chosen net size, function interpolation | `srf_fit.rs:145,194,272,496,683`; 938 lines; header says "regular grids of points" (`:1-5`) | scattered vertices of a patch, LSCM parameters (`param.rs`), banded Cholesky, adaptive knot insertion by error, foot-point re-projection (`fit.rs`, `survey.rs`, `study.rs`) |
| fill by LS with continuity | a bicubic over a domain developed from a loop, G0/G1/G2 to the neighbours, thin-plate term, through given points (`fit_positions`, `fit_coupled`) | `crates/geom/src/fill_general.rs:1-40,777-889`, `fill.rs`, `network.rs`, `spline_space.rs:1-30` (NURBS Book 2.2, 5.2, 5.5, 9.2) | not needed for triangles |
| evaluation, insertion, elevation | full set, rational, up to degree 16 | `nurbs/knots.rs`, `basis_*`, `b_spline_*`; `crates/geom/src/bspline.rs` (1,185) | cubic non-rational only (`surface.rs`) |
| closest point | global solver from control-net polygon guesses plus local stepper, with Krawczyk tests | `surface/surface_point_solve/p1.rs`, `p2.rs` (5k lines); `solidcore-step/src/kernel.rs:76` | `surface.rs` nearest point |
| intersection | SMLib's intersector, and `ssi/` (certified, 11.8k lines) | `solidcore/docs/ssi.md:12-20`; `crates/ssi/src/` | Gauss-Newton on nine points (design note) |
| error bounds | per-span certificates by Bernstein hulls and interval Krawczyk | `nurbs/certificate.rs:1-50`, `docs/definitions-and-certificates.md` | vertex distance, check in both directions |

All of `solidcore`'s fitting is the NLib layer of SMLib (every file header names `source/SMLib/src/NL_*.cpp` and lists
the Rust-to-C++ names, e.g. `crv_fit/p1.rs:1-30`) with SMLib's idioms kept on purpose ("ported code keeps upstream's numerics",
`solidcore/docs/agent-style.md:21-27`): row-major blocks, banded matrices as flat arrays, `NL_*` error codes. **Better:**
breadth, rationals, closest point, certified bounds, intersections. **Worse for us:** grids only (a triangle patch has no grid
until parametrised), no parametrisation, heavy coupling to `Vec3`, `Curve`, `Surface`, `SolidError`, `KnotVector`,
`fit_arrays` (the fit alone is 5.3k lines, with its dependencies about 15k), the C++ operation order that is the opposite of
light. **Reusable:** as a reference (the algorithms are the NURBS Book's, which we can write ourselves in 150-300 lines when
we need curve interpolation for B-spline edges) and, if a build were ever allowed, as a test oracle. Verdict: do not port.

### Q4. Fillets and chamfers

**Representation.** A round or chamfer is built by one construction (spine, two rails, section, events): `solidcore/docs/generic-blend.md:35-60`.
The section is the chord (chamfer), the circle of the ball (n = 1, "the exact canal surface, the envelope of the balls"), or
Hartmann's G^n blend (n = 2..4) (`:80-110`). The circle is a **rational quadratic arc with middle weight cos(theta/2)** (`:95-97`).
Each blend face is stored as its definition (support surfaces, sides, radius law, order, thumbweight, leader, seeds) plus a
**certified approximating net** that serves display, boxes and export (`:129-175`: `SmProceduralBlend`, certificate by interval
Krawczyk, knots inserted until the bound is a tenth of the zone tolerance). The record names the surface kinds
`Surface::Blend { definition }`, `BlendDefinition::ExactRound(ExactNetKindRecord::Torus | Revolution)`, `BallPatch`,
`RationalSpline` (`write/product.rs:885-960`, `write/topology.rs:329-331`).
**Exact classes** (Dahl and Krasauskas): plane/plane along a line is a cylinder, plane/cylinder or coaxial pairs along a circle a
torus, plane/cone a (4,2) rational patch, two cones (6,2) or (12,2), cone/sphere (8,2) (`:470-490`). Everything else gets the
certified net. At STEP export an exact-class round is written as the analytic surface (a rim round of R 10, r 2.5 becomes
`TOROIDAL_SURFACE` 7.5 / 2.5, `write/product.rs:885-905`), a free-form one as a rational B-spline.

**What it suggests for the model E and the model F** (canal fillets, axes that wander):
1. Their section is an exact circle, so a canal chain has a natural parametrisation: angle along the section, arc length along the
   spine. No LSCM, no folds, and a rational (2, k) surface with three control points per ring instead of a bicubic grid. For
   chain 1 of the model F (196 control points bicubic at 1e-3, `doc/design/nurbs-design.md`) a rational quadratic by spine might need
   a third to a half; **this is a hypothesis, not measured**, and the exact rational form only holds in their classes (a
   generic spine gives a certified approximation, not an exact surface).
2. The fit would be of the **spine and radius** (ball centres from the recognised tori, whose axes wander) instead of the
   surface, and the deviation is checked on the triangles; that turns a 2D fit into a 1D one.
3. STEP carries it only as a rational B-spline (complex entity), which our kit must also test with Fusion.
For the fillet networks of the model E (corners where several canals meet) their corner events live in the kernel
(`solidcore/.../blend/blend_corner*`) and cannot be lifted; read `generic-blend.md` section 3 for the vocabulary.

### Q5. Tolerance and validity

**Tolerance model** (`solidcore/docs/validity-and-tolerances.md:144-200`, `solidcore/.../geom/tol.rs:192-206`): tolerant B-rep,
a tolerance per vertex (ball), edge (tube) and face (band); the body's zone tolerance by model size (1e-5 mm for sizes 0.5 to
500, by factors of 100 each way), intersection tolerance twice that, approximation half; default model size 50 (`tol.rs:196`).
Edge tolerance `max(tau_0, tau_face, 1.1 g_ee / 2, 1.1 g_ef - tau_0)` from the end gaps and the largest edge-to-face gap; vertex
tolerance the same from its gaps. A tolerance grows only to a bound, never to a sample (`:37`). On read the body is healed
(`:260-300`); healing never moves geometry, "a gap the formula covers stays in the body as a large tolerance" (`:296-297`).
Limits: no tolerance above 1.0 mm (`solidcore-step/src/assembly.rs:53`), file default 1e-3 mm when no uncertainty is stated,
minimum 1e-7 (`topology.rs:61-63`).

**What their reader measures and reports** (this is the part that could judge our STEP):
- A vertex off its curve or surface: its tolerance is raised to 1.5 x the gap, the solid is refused if 1.5 x gap exceeds 1.0 mm
  (`assembly.rs:55,410-418`).
- An edge's curve off a face's surface: **17 samples** along the edge (`EDGE_GAP_SAMPLES = 16`, `assembly.rs:57,455-461`), the
  distance to the surface (closed form for plane, cylinder, cone, sphere, torus: `measure_edges`, `:427-466`; on a spline face
  measured on the pcurves the kernel makes, `raise_edges`, `:494-518`); edge tolerance = margin x gap, **margin 3.0** on analytic
  faces (`solidcore/.../eval/pcurve.rs:102`) and 1.5 on spline faces (`assembly.rs:65`), refused beyond 1.0 mm (`cover_edge`,
  `:469-486`). The solid's notes say "how many and how far" (`topology.rs:24-29`).
- Loop gaps between the end of one edge use and the start of the next (`g_ee`), seams, poles, sliver faces (`assembly/seams.rs`,
  `OPEN_DOMAIN_SPAN`, `assembly.rs:62`).
- The kernel's own check `AssertValid` (numbered tests, whose report quotes e.g. "Test #82"; Edge test 13: every point of the edge within
  `tau_e + tau_f` of each face's surface; `solidcore-ops/src/check.rs:1-60`) at three levels (basic, geometry, all).

**Could it serve as an independent judge?** Their *judgement* yes; their *code*, only by building the workspace, which the lead
has ruled out (and it ships its own healing, so it would also change what it measures). What it would catch that OpenCASCADE's
volume, area and bounding box do not: a face or edge shifted by a hundredth of a millimetre keeps the volume and the box; an edge
that does not lie on its face is silently absorbed by OpenCASCADE as a larger edge tolerance (our `doc/design/nurbs-design.md` measured
0.12 mm on the model F rim chords), so a reader stricter than OpenCASCADE (which we cannot rule out for Fusion) could refuse
or heal it differently; a declared uncertainty (we write 4 x the measured deviation, `ours:step/writer.rs:39-42,239`) smaller than
the real gap; vertices off their curves; loops that do not close. **Reimplementing it ourselves** is a small job: sample each
`EDGE_CURVE` 17 times, closed-form distance to each adjacent plane, cylinder, cone, sphere, torus (a few lines each), our own
nearest point for B-spline faces, vertex-to-curve and vertex-to-face distances, end-to-start gaps in each loop, report
max gap per edge and per file against the declared uncertainty, with their margins (1.5 and 3.0) and their 1.0 mm limit as the
"a strict reader may refuse" line. About 1.5-2 hours for the analytic part if our reader exposes the entity graph, 1-2 more
for B-spline faces. It would be a check on the written text, independent of the writer's own `Brep::deviation`.

### Q6. Meshes

- **Welding:** bit-equal merge at import (`meshbody.rs:108-120`); epsilon grid welding with a work budget in the converter
  (`mesh_convert.rs:90-135`); winding repair and dropped zero-area triangles (`meshbody.rs:121-127`, `mesh_convert.rs:140-160`).
- **Repair of a B-rep, not of a mesh:** `crates/kernel/src/repair.rs:1-30` rebuilds faces the kernel refuses, sews free edges that pair
  within a gap, offers a patch for a loop of free edges. No mesh hole filling, no general mesh repair (searched).
- **Simplification:** quadric edge collapse (Garland and Heckbert) for display levels (`crates/geom/src/simplify.rs:1-25`, 546
  lines; `solidcore-tess/src/simplify.rs`, 672): display only, "nothing measured, exported or picked reads a simplified mesh".
- **Tessellation of a B-rep:** `solidcore-tess` (chord tolerance, facet angle 20 degrees, `tolerance.rs:1-30`; constrained
  triangulation with `spade`), and `nurbs-grid-mesh` for dense trimmed NURBS faces on a grid in (u, v), with measured refinement
  (`lib.rs:1-45`; their claim: 0.12 s against 12 s for SMLib on a degree-7 surface of 318 x 281 poles).
- **Comparing two closed meshes without a boolean:** `crates/geom/src/compare.rs:1-14`: sample both surfaces, distance to the other's
  triangle tree, cluster the deviating samples, integrate one-sided volume on a grid of lines. Together with `solidcore-step` +
  `solidcore-tess` it would make an independent chain "STEP, tessellate, compare with the STL" without OpenCASCADE, but only by
  building their workspace (not done). A 3MF extension that tags each triangle with its B-rep face is specified in
  `docs/formats/3mf-face-tags.md`.

### Q7. Other cheap and valuable items

- **Oracle practice:** 90 reference cases from analytic formulas (69) and FreeCAD (21) with a distance report
  (`docs/oracle.md`), and a "kernel ladder" of 12 tiers of increasing complexity (`docs/kernel-ladder.md`). We have a yardstick;
  the analytic-first habit and the ladder are worth copying as practice.
- **`compare_step.py`**: exact volume of the difference between two STEP files and where it sits, with OpenCASCADE
  (`skills/solidcraft-checking/SKILL.md:20`): we can write the same with the OpenCASCADE we already use.
- **Certified approximation:** a surface as definition plus net with a proved error bound `epsilon` carried to the export
  (`solidcore/docs/definitions-and-certificates.md`): the idea to state a proved deviation for each fitted patch instead of a sampled one.
- **`crates/geom/src/arcfit.rs`** (414 lines): free-form segments to chains of tangent circular arcs (biarcs), error falling with
  the cube of the length; useful if a planar section is ever fitted by arcs.
- **Mutation testing** (`solidcore/docs/mutation-testing.md`) and a "mesh decisions" lint that only shrinks
  (`xtask/mesh-decisions.txt`): process ideas.

## 4. Comparison with ours

| Topic | Solidify | SolidCraft | Better |
|---|---|---|---|
| mesh to analytic faces | planes, cylinders, cones, spheres, tori recognised from triangles, large meshes | constant-section prism only, at most 50,000 triangles | ours |
| unrecognised triangles | one face per triangle (about 800 B each) | one face per coplanar run (same cost in practice) | equal |
| free-form faces | B-spline patches designed, not built (`doc/design/nurbs-design.md`, slice A library only) | none from meshes; B-spline surfaces exist as kernel output | open |
| STEP writer | AP214, `MANIFOLD_SOLID_BREP` over `ADVANCED_FACE`, 3D-only edges, shortest `f32` digits | AP242, products and assemblies, colours, pcurves, `f64` round trip | theirs richer, ours lighter |
| bytes per face | about 800-850 | same entity graph, same order (not measured) | equal |
| B-spline face in STEP | not written yet (slice B waits for Fusion answer) | written, with `SURFACE_CURVE` + `PCURVE`; older writer and `smlibpy` wrote none | theirs, untested in Fusion |
| STEP reader | own reader (what we write) | `solidcore-step`: broad, tolerant, bounded, caps 500k faces per solid | theirs |
| uncertainty written | 4 x measured deviation, at least 1e-7 (`writer.rs:39-42`) | loosest tolerance of the record, at least 1e-6 | comparable |
| tolerance model | file-level uncertainty, check in both directions | per vertex, edge, face, with healing rules | theirs, heavier |
| NURBS fit | scattered patch, LSCM, banded Cholesky, adaptive knots | grids only (NURBS Book port) | ours for our job |
| intersection, closest point | Gauss-Newton on samples | certified SSI, global point solver | theirs |
| dependencies | `miniz_oxide`, `quick-xml`; no `unsafe`; deterministic | kernel: `serde`, `thiserror`; no `unsafe`; C++ operation order kept | ours lighter |
| tests | yardstick on real models | 26,757 `#[test]`, goldens 168 MB, 554,873 difftest cases (Oct snapshot) | theirs, but see section 7 |
| Fusion evidence | the kit is waiting for the maintainer | none, and forbidden by their rules | open |

## 5. Licence, provenance and the reuse table

### 5.1 Licences and what the notices demand

- **Code outside `solidcore/`:** `MIT OR Apache-2.0` (`NOTICE:1-4`, `LICENSE-MIT`: "Copyright (c) 2026 SolidCraft contributors",
  `LICENSE-APACHE`). Reusable in a GPL-3.0-or-later project with the MIT notice (or Apache text) kept; choose MIT to avoid the
  Apache patent and NOTICE clauses.
- **`solidcore/`:** Apache-2.0 only (`solidcore/Cargo.toml:8`; `solidcore/LICENSE` is upstream's text, beginning "Copyright (c)
  2020-2026 NVIDIA CORPORATION & AFFILIATES"), "a Rust port (a derivative work) of the SMLib and SM_API components of USD BRep
  (v1.0.1, commit 3fd5b95)" (`solidcore/NOTICE:6-8`). I read the upstream page on 2026-11-17: Apache-2.0, "Copyright (c)
  2020-2026, NVIDIA CORPORATION & AFFILIATES", with three MIT bootstrap files that are not part of SMLib. **Apache-2.0 code can go
  into a GPL-3.0-or-later work (one way; not into GPLv2-only).** What Apache section 4 demands of us on reuse: a copy of the
  licence; a prominent note on every file we changed; **keep the copyright, patent, trademark and attribution notices of the
  source**; and carry the NOTICE text. **Red flag:** their Rust files carry **no** per-file copyright or SPDX line (searched: no
  Rust file under `solidcore/` has an SPDX or copyright line); they name the upstream C++ file and a table of names in the header instead. A file
  copied from them would therefore have to receive the NVIDIA and "solidcore contributors" notices from us, taken from
  `solidcore/NOTICE`, and a "not upstream" file (e.g. `prism/fit.rs`, whose header says so) is "solidcore contributors", not NVIDIA.
- **`LICENSE-BRAND`** (`crates/ui-kit`, `crates/look` (icons, glyphs, themes), `crates/theme`, `assets/branding`,
  `assets/icons/app`, the name SolidCraft, the logo): use in "another program, product, service or library" needs the
  maintainers' written permission (`LICENSE-BRAND:33-40`). **Never proposed, not even for reading-to-imitate.** `DISCLAIMER.md`
  is a warranty disclaimer, not a licence.
- **Others inside:** adapted from sibling projects CADCraft, GridCraft, PhotoCraft (MIT OR Apache-2.0 / Apache-2.0,
  `ATTRIBUTION.md:193-203,899-903`), an Apache-2.0 packaging set, `image` 0.25.10 (`NOTICE`); none of it is a candidate.
  `THIRD-PARTY-LICENSES.txt` (1 MB, 815 packages) is the generated dependency list; its GPL-like lines are dual-licensed crates.
  Assets: model A as "Public Domain" (`ATTRIBUTION.md`), fonts under OFL, images made with an AI image model
  (`solidcore/ATTRIBUTION.md:97`): none is a candidate.

### 5.2 Reuse table

| Candidate | Where | Licence, holder | Lines | Fit with `solidify-core` | Effort | Risk | Verdict |
|---|---|---|---|---|---|---|---|
| NURBS Book fitting (curve interpolation, grid least squares) | `solidcore/.../nurbs/crv_fit/`, `srf_fit.rs` (+ `knots`, `basis_*`, `math`, `fit_arrays`) | Apache-2.0, NVIDIA (port, notices to add) | 5.3k (about 15k with dependencies) | no: kernel types, `serde`/`thiserror`, SMLib block idioms; grids only | high (3-5 days) | medium (derivative work, notices) | **no**; write the 150-300 lines needed from the book |
| LS patch fill with G0/G1/G2 | `crates/geom/src/fill_general.rs`, `fill.rs`, `network.rs`, `spline_space.rs`, `bspline.rs` | MIT OR Apache-2.0, SolidCraft contributors | 1,157 + 1,170 + 1,715 + 630 + 1,185 | partly: pure Rust but built on `solidcore_record::Vec3` and their prelude | medium-high | low | **no now**; read when we fill holes between patches |
| mesh compare (deviation and one-sided volume) | `crates/geom/src/compare.rs` (+ triangle tree) | MIT OR Apache-2.0 | 926 | mostly; needs their `Mesh`, `Aabb3`, `TriangleTree` | medium | low | **maybe later** as a check tool; we have a yardstick |
| QEM simplification | `crates/geom/src/simplify.rs` | MIT OR Apache-2.0 | 546 | yes in principle | low | low | **no**: we do not display |
| biarc fitting | `crates/geom/src/arcfit.rs` | MIT OR Apache-2.0 | 414 | planar, on their `Seg2` | low | low | **no** |
| prism recogniser | `crates/kernel/src/mesh_convert.rs`, `prism/fit.rs` | MIT OR Apache-2.0 / Apache-2.0 | 1,265 + 262 | needs bodies, planar booleans | medium | low | **no**: ours recognises more |
| STEP reader and writer | `solidcore-step`, `solidcore-record/src/step/` (Part 21 parser 1,306) | Apache-2.0, solidcore contributors | 17k + 7k | no: needs the kernel for pcurves and healing | very high | high | **no**; use as a reference for entity layout only |
| display meshing | `solidcore-tess`, `nurbs-grid-mesh` | Apache-2.0 | 15k + 3k | no: kernel types, `spade` | high | medium | **no** |
| the kernel (`solidcore`) | `solidcore/crates/solidcore` | Apache-2.0, NVIDIA | 1.1M | no: size, `serde`/`thiserror`, 1.1M lines | n/a | high | **never** as a dependency; it is the opposite of light |
| **UI kit, look, theme, name, logo, icons** | `crates/ui-kit`, `look`, `theme`, `assets/branding`, `assets/icons/app` | **LICENSE-BRAND** | n/a | n/a | n/a | n/a | **NEVER** |

## 6. What to do next, ranked

1. **Fusion kit: add a PCURVE variant (2 h).** Their writer gives the exact entity pattern (`SURFACE_CURVE` + `PCURVE` +
   `DEFINITIONAL_REPRESENTATION` + the 2D context, `write.rs:383-436`). One session of the maintainer then answers both "straight
   segments, no pcurves" and "edges with pcurves", and one rational variant (the canal case needs it). The answer cannot
   come from SolidCraft.
2. **Independent STEP geometry checker of our own (2-4 h):** the Q5 list (edge-off-surface at 17 samples, vertex-off-curve and
   off-face, end-to-start loop gaps, declared versus measured uncertainty, orientation of loops, with the margins 1.5/3.0 and the
   1.0 mm line as "a strict reader may refuse"). Run on the model F and model E outputs; report the worst edges.
3. **Canal-fillet hypothesis (6-8 h, after 1):** fit the spine and radius of a recognised canal chain, build the rational (2, k)
   surface, count control points and deviation against the bicubic fit, on the two model F chains (`nurbs/study.rs` has the
   harness). Only worth it if Fusion accepts rational B-splines.
4. **Read-only follow-up (3 h, optional):** `fill_general.rs` and `network.rs` against our boundary problem (chords versus
   surface, hole fills between patches), and `compare.rs` as a model for a mesh-to-mesh deviation report.
5. **Not recommended:** building `solidcore-step` as a judge (a 3-million-line stranger's workspace with proc macros on the shared
   server; if one day wanted, on a private machine: 3-4 h to wire a harness that reads a STEP and prints their notes and
   tolerances); porting any of their code (section 5.2).

## 7. What I did not verify, provenance notes, open questions

**Not verified (I only read).** Nothing was built or run; test counts are `grep -c '#\[test\]'` over the tree (26,757 in all:
7,052 in the kernel crate, 839 in `solidcore-ops`, 138 in `solidcore-step`, 972 in `crates/kernel`), not results. The numbers
in their docs (554,873 difftest cases on 2026-10-23, 90 of 90 oracle cases, "75 of 76 reference parts match", the 0.12 s
against 12 s meshing) are claims. The Oct difftest compared the port with the C++ through FFI; the README now says nothing
builds or runs the C++ ("a golden proves a result unchanged, not correct", `solidcore/README.md`), so today's assurance
is goldens and their own tests. I did not read most of the 3 million lines: searches and the files named above. I did not
determine whether the app uses the `step-export` crate (the app's STEP goes through `solidcore-step`: `step_out.rs:1-4`).
I did not check the usd-brep tree itself against the port, nor whether SMLib's author has other rights in it (the upstream page
says nothing about who wrote SMLib; I recall it as a commercial kernel before NVIDIA, which I could not verify; we rely on
NVIDIA's Apache-2.0 grant). I did not test any claim about Fusion because none exists. `AGENTS.md:16` says "only `crates/kernel`
uses truck" while no `Cargo.toml` mentions truck: their docs lag their code.

**Provenance notes and red flags.**
1. **Copyright holder** is "SolidCraft contributors" (`LICENSE-MIT:3`, `Cargo.toml:13`), "the solidcore contributors"
   (`solidcore/NOTICE:2`), "the SolidCraft maintainers" (`LICENSE-BRAND:3`); `DISCLAIMER.md` names "Tangency Labs". No legal
   entity is named as owner of the code. **No CLA and no copyright assignment seen**: only "By contributing you agree that your
   contribution is licensed as MIT OR Apache-2.0" (`CONTRIBUTING.md:563`; the brand licence adds that the maintainers may
   relicense brand contributions, `LICENSE-BRAND:42-45`). Ownership of any one file is therefore spread over unknown authors.
2. **The repository moved from another owner:** `Cargo.toml:14` still says `https://github.com/bherbruck/solidcraft`, the
   3MF face-tag namespace names the same account (`docs/formats/3mf-face-tags.md:3`), the project now lives at
   `tangency-labs`. I did not check how the transfer was made.
3. **Machine-written at scale.** `solidcore/AGENTS.md:9` ("Many agents work here at once"), `solidcore/docs/agent-style.md:7`
   ("8 cores / 16 threads shared by every agent", rules for claiming units), a `skills/` tree of instructions to agents,
   `solidcore/plan/units/` with 282 unit files, issue numbers above 17,000 by November 2026 (commit message of `49efdea2`), images
   made with an AI image model (`solidcore/ATTRIBUTION.md:97`). The shallow clone has one commit, so I cannot show authorship per
   file. The code is typed, documented (every public item) and heavily tested, but I saw no sign of human review per change; the
   port was checked against the C++ in October and now relies on goldens.
4. **Third-party test data of unknown origin:** a HOOPS Exchange STEP extract (`solidcore-ops/tests/data/assembly_extract.stp`;
   HOOPS is a commercial toolkit, the model's owner is unknown, names made neutral), fixtures taken from user bug reports
   (`discord-2026-10-30-fillet.step`, many `issue_*_solidcraft_*.smb`), a STEP of a rod from a user issue. None may enter our tree.
5. **No Autodesk material found.** A search of code and data for Autodesk, Fusion, `adsk` finds only DXF reference comments
   (`crates/io/src/dxf_out.rs:15,1360`), plugin tests that use `f3d`/`ipt` as example extensions
   (`crates/craft-plugin/src/tests.rs:203`) and trademark notes (`NOTICE`); their policy forbids Autodesk assets
   (`ATTRIBUTION.md:7-9`). The external `cadmpeg` crate (Apache-2.0) reads FreeCAD and Rhino files; I did not read it.
6. **One-way street:** their rules forbid reading GPL code (`CONTRIBUTING.md:155`). Nothing of Solidify (GPL) may ever go back into
   SolidCraft; if the maintainer wants to give them a fix or a finding, it has to be a description or an MIT-licensed snippet.

**Open questions for the maintainer.**
1. Fusion kit: may the agents add the PCURVE and rational variants (recommendation 1), so that one Fusion session settles
   what is accepted?
2. Is an independent geometry checker of our own wanted (recommendation 2), given that it would make OpenCASCADE not the only judge?
3. Is it acceptable to contribute nothing back to SolidCraft (GPL against MIT/Apache), or to share only findings?
4. If one day a build of their reader is wanted, on which machine, and who clears it (not on the shared work server)?
