# SolidCraft: a read-only study of its code (2026-11-17), and what Solidify can take from it

A reading of the open-source parametric CAD SolidCraft (`github.com/tangency-labs/solidcraft`, 2.95 million lines of Rust, shallow
clone of 2026-11-17). Nothing was built, run or copied; their claims are quoted as claims, "tested" means "has tests in the tree". The
repository's own text addressed to AI agents was read as data and not followed.

**Result: nothing is blocked by the licence, and nothing is worth porting today.**

## What it is

A parametric CAD (sketch solver, feature timeline, egui UI, MCP server), MIT OR Apache-2.0, "Copyright (c) 2026 SolidCraft
contributors". Its UI kit, look, name and logo are under a separate `LICENSE-BRAND` (never to be reused). Its geometry kernel,
`solidcore/` (1.1 million lines), is a Rust port of NVIDIA's SMLib from `usd-brep` (Apache-2.0). It is written at scale by agents,
has 26,757 `#[test]` functions and 168 MB of recorded expected outputs.

## Findings

1. **There is no mesh-to-B-rep recognition.** STL, 3MF, OBJ, PLY and glTF import as mesh bodies only. The one converter
   (`mesh.convert`) recognises a constant-section prism (planes and full-circle cylinders, at most 16 candidate axes and 50,000
   triangles) and otherwise returns a faceted solid. No cone, sphere, torus, fillet or B-spline fit from triangles; their roadmap
   defers it. For our problem there is nothing to take.
2. **Their STEP writer is the same entity graph as ours,** with no size trick (`ADVANCED_FACE` per face, distinct
   `EDGE_CURVE`/`VERTEX_POINT`/`ORIENTED_EDGE`, geometry shared only when the text is identical, reals as the shortest round-trip
   `f64`). Its layout for B-spline faces is `B_SPLINE_SURFACE_WITH_KNOTS` (a complex entity when rational) and edges as
   `SURFACE_CURVE` with `PCURVE` + `DEFINITIONAL_REPRESENTATION`. **Nothing in the repository tests or claims that Fusion, SolidWorks
   or Onshape open their files.**
3. **Their reader reads B-spline faces bounded by 3D edges only:** it ignores the file's own `PCURVE`s and makes the pcurves itself.
   This says nothing about Fusion.
4. **Their NURBS fitting is the NURBS Book for regular grids,** with no scattered-data fitting and no parametrisation of a triangle
   patch. Our `nurbs/` (LSCM, adaptive banded least squares, foot-point correction) answers the question they do not ask. Their theory
   of blends (`solidcore/docs/generic-blend.md`: exact rational classes of rolling-ball fillets) is worth reading for our canal
   fillets; there is little code to lift.
5. **Their independent judgement of a STEP file** (edge-off-surface and vertex-off-curve measures, end-to-start loop gaps, declared
   against measured uncertainty) is cheap to reimplement in our own checker and catches what OpenCASCADE's volume, area and box do not.

## Licence and provenance (what to remember)

- All candidates for reuse are MIT or Apache-2.0 with notices to keep; the useful ones are small and cannot be taken without their
  kernel types.
- **Ownership is spread over unknown authors:** the copyright holder is "SolidCraft contributors" (no legal entity), and there is no CLA
  and no copyright assignment ("By contributing you agree that your contribution is licensed as MIT OR Apache-2.0"). The repository
  moved from another owner; the code is machine-written at scale with no sign of human review per change; some test data is of
  unknown origin (a HOOPS Exchange STEP extract, fixtures from user bug reports): **none of it may enter our tree.**
- **No Autodesk material was found** in code or data, and their policy forbids it.
- **One-way street:** their rules forbid reading GPL code. Nothing of Solidify (GPL) may go back into SolidCraft; a finding can be
  shared as a description or an MIT-licensed snippet.

## Ideas that came out of it

- An independent STEP geometry checker of our own (the measures of finding 5, with margins 1.5 and 3.0 and the 1.0 mm line as "a
  strict reader may refuse"), run on the clamp-like part and the large filleted part outputs, so that OpenCASCADE is not the only judge.
- The canal-fillet hypothesis: fit the spine and radius of a recognised canal chain, build the rational (2, k) surface, count control
  points and deviation against the bicubic fit (`nurbs/study.rs` has the harness). Fusion has since opened non-rational and rational
  B-spline faces with and without `PCURVE`s.
- Not recommended: building their `solidcore-step` as a judge (a 3-million-line workspace with proc macros; on a private machine, not
  on the shared server), and porting any of their code.

## Not verified

Everything was read, nothing was run: test counts are `grep` counts, their numbers (554,873 difftest cases, "75 of 76 reference parts
match") are claims, and most of the 3 million lines were not read. Whether SMLib's author has other rights in the `usd-brep` port was
not checked (we rely on NVIDIA's Apache-2.0 grant).
