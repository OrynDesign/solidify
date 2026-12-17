# Models and checks

Part of the [Solidify documentation](../README.md#documentation). The repository holds **no model**: no STL, 3MF, OBJ,
PLY or STEP file, and no text that names a model of somebody else. A model belongs to its author and to its licence, and a
repository of code stays light without them. Every test and every check that needs a model takes it from a **models
database** that you give: a folder of your own, or a private git repository, with the STEP and mesh files that you may use.

## A database

A database is any folder (a git repository cloned into a folder is one). What is in it is found by its extension, in any
subfolder and through links; names that start with a dot (`.git`) are skipped:

| Extension | What it is |
|---|---|
| `.step`, `.stp` | a **CAD part**: the original, the right answer |
| `.stl`, `.3mf`, `.obj`, `.ply` | a **mesh**: what the program converts |

The identifier of a file is its path below the folder without the extension, with `/`. A mesh with the identifier of a CAD
part is the mesh that an exporter wrote for that part, and it becomes its mesh. A mesh tagged `of:ID` in `models.json` is a mesh of
the part with that identifier whatever its name, so that a part can have several (the starter database holds three qualities of each);
when the part has no mesh of its own name, its mesh is the one tagged `medium`, else the first by identifier, and the others keep
their own half and unit. A folder of meshes alone is a database too (the checks that need the right answer skip, and say so).

An optional `models.json` in the folder adds to what the extensions say or corrects it:

```json
{"format": "solidify-models", "version": 1, "models": [
  {"id": "brackets/b1", "file": "brackets/b1.step", "kind": "cad", "unit": "mm", "set": "dev",
   "sha256": "...", "mesh": "brackets/b1.stl", "tags": ["solids=1"]}]}
```

Only `file` is needed. Without the file the unit is `mm` and every model is in the `dev` half. `set` is `dev` (the models
you work with) or `test` (models that nothing was tuned on, for the last check before a change is merged); `sha256` is
checked by `models_db.py check`; `tags` are read by the scripts that name them.

## Giving it to the scripts and to the tests

- **Python scripts:** `--models SPEC` or the environment variable `SOLIDIFY_MODELS`. `SPEC` is a folder or a git URL
  (`https://`, `ssh://`, `git@host:path`, `file://`). A URL is cloned with `--depth 1` into `~/.cache/solidify-models/<hash
  of the URL>` (or `$SOLIDIFY_MODELS_CACHE`), with the git credentials that you already have: the scripts neither read nor
  store them. `--refresh` updates the clone. `venv/bin/python scripts/models_db.py list [--kind cad|mesh] [--set dev|test]` and
  `check` (hashes, missing files, pairs of part and mesh) show what a database holds; `--models` and `--refresh` go before
  or after the command.
- **Rust tests:** `SOLIDIFY_MODELS=FOLDER cargo test --release -p solidify-core -p solidify-cli -- --ignored` (a folder, not a
  URL: clone a private repository first). The tests look in the folder, its subfolders and through links for `.stl`, `.3mf`, `.obj`
  and `.ply` files; they do not read `.step` files, and `models.json` is for the scripts only, so `unit` and `set` do not apply to
  them. `SOLIDIFY_MODEL=text` keeps the models whose path below the folder holds `text`. A mesh that is not yet a solid that the program
  takes (open, or enclosing no volume) is skipped with a line that says why. For every model they check what holds for any model:
  the conversion is written, makes no more faces than the mesh has triangles, lies within a hundredth of the size of the part from
  the mesh, and a second run gives the same bytes (the line with the time apart); the solids and voids written are the ones found;
  the 3MF files are read with a finite box; the command line, a batch and a conversion with a report write the same file. The
  independent reader of the tests reads the file back, and one line per model says why it stops (it does not read every face the
  writer makes yet) or how far the volume of the file is from the mesh's, with a total: those are printed, not asserted. In a
  `--nurbs` file the faces on B-spline surfaces, their uncertainty and their area are checked; a conversion where an edge lies
  farther from its surface than the file declares is printed and counted, not asserted. Fitting and the search without it are
  compared and the totals printed, with no limit (fitting is not always lighter). The `real_*` tests of the `nurbs` module print
  their lines (`-- --ignored real_ --nocapture --test-threads 4`); the two diagnoses of patches need `SOLIDIFY_MODEL` to pick one
  model and with more they say `skipped`. All of them on a database of forty models take about 35 minutes with `--test-threads 4`. A plain
  `cargo test` builds its own shapes (a cube, a disc, a plate with holes) and needs no database; the tests that need one are
  `#[ignore]`, and run with no database they print `skipped: SOLIDIFY_MODELS not set` and pass.
- **With no database** every script ends with code 2 and the message *No models database: give --models
  FOLDER_OR_GIT_URL or set SOLIDIFY_MODELS*, and every test skips: a clone of the repository builds and tests with nothing else.

To fill a database from public sources, `venv/bin/python scripts/fetch_models.py --manifest FILE --dir FOLDER` takes a manifest of your
own (each entry names a public repository, a commit, a path, a size and a SHA-256; the format is in
`venv/bin/python scripts/fetch_models.py --help`) and refuses any file that is not the one of the manifest; the repository holds no manifest.

## The starter database

`venv/bin/python scripts/make_starter_db.py DIR` writes a small database of parts that the script itself builds with OpenCASCADE:
each part as a STEP file (the right answer) and as three STL meshes (coarse, medium and fine), with a `models.json` that says which
mesh is of which part (tag `of:PART`) and the SHA-256 of every file. There are 15 parts (a plate with holes, pins and bushings,
countersinks, fillets, chamfers, a ring, a spherical cap, a T-slot, a thin wall, a solid of revolution, free-form walls, a
cavity, three solids, a domed pin, a bracket); `--only GLOB` writes some of them, `--list` shows them. It is made of nothing of
anybody's and is the same, byte for byte, on every run, so the checks below can be tried by anyone before they have models of
their own.

With the program as it is, `check_suite.py` on this database gives 43 PASS and 2 FAIL out of 45 meshes: `ring.medium` (the torus is
not recognised: none of its true faces is found again) and `domed.medium` (a limit of the program with the spherical cap of the
dome). They are known limits of the program, not mistakes of the check, so the first run ends with status 1 and two FAIL lines;
a change that makes them PASS is a gain, and a third FAIL is a loss.

## The automatic check

`scripts/check_suite.py` converts the meshes of a database with the program and OpenCASCADE judges every result against the mesh
(and, for a CAD part, against the part itself). Each check is `PASS`, `FAIL`, `INFO` (said, not judged) or `SKIP` (with the
reason):

```text
venv/bin/python scripts/check_suite.py --models DIR --bin target/release/solidify [--nurbs] [--only GLOB] [--set dev|test] [--qualities medium,fine] [--jobs N] [--json OUT]
```

A CAD part is judged on the meshes that belong to it (the mesh with its identifier, the `mesh` of its entry in `models.json`, or a mesh
tagged `of:ID`); a part with none is meshed here, at each of `--qualities`. A mesh that is not the mesh of a part is judged alone,
without the right answer. A mesh tagged `coarse` is judged on its file and structure only. The tags `solids=N` and `voids=N` of a
model (the ones `check_golden.py` reads; `solids:N` is accepted too) say how many solids and cavities its result has when the mesh does not tell (pieces that touch).

The result is read in OpenCASCADE, valid, with the solids and voids that the mesh has, only faces of known surface kinds, and the
box, volume and area of the mesh; every vertex of the mesh is no farther from the faces than the program says and than the file
declares; the declared uncertainty stays under a share of the diagonal; `check_fidelity.py` agrees in both directions; and, for a CAD part, a share of its true faces is found
again (`truth_min_recovered`). The tolerances are in `scripts/tolerances.json`, each with the reason for its value. Most limits
are shares of a size that the data give (the diagonal, the facets' sag, the noise of the numbers) and not lengths in millimetres,
so that the check holds for a part of any size; the few lengths (a rounding floor, a search margin) are in the file with their reasons. `--tolerances FILE` replaces the ones it names. Exit code 0 when nothing fails,
1 when a check fails, 2 with no database or no OpenCASCADE. It gives the verdict of one run; whether a run is worse than an earlier one is the next check.

## Before and after

`scripts/check_golden.py` is the golden rule of the recognition: it measures a run (faces by kind, bytes of the STEP, deviation,
declared uncertainty, the verdicts of OpenCASCADE) and judges it against an earlier one: a check that failed now and did not
before is WORSE; the faces and the bytes of a model may rise by 10% at most; over 20 models the median must not rise. The
baseline is a file of your own (it holds the names of your models, so never commit it: git ignores `before.json` and `golden.json`
in the root of the repository, and a folder outside it is better still):

```text
venv/bin/python scripts/check_golden.py --models DIR --bin target/release/solidify --out before.json      # with the program as it is
venv/bin/python scripts/check_golden.py --models DIR --bin target/release/solidify --compare before.json  # after the change
```

`--out FILE` keeps the rows of a run as the baseline of a later one; without it nothing is written. `--only` takes parts of the identifiers; `--set test` measures the other half, for the last check, not to tune on. The tags of a
model in `models.json` say what it needs: `solids=N` and `voids=N` (the solids and voids the STEP must hold), `clean` and
`clean=circle` (count the clean edges), `nurbs` (the models that `--nurbs` measures). `scripts/real_world_report.py` measures the
recognition alone (faces by kind, loose triangles, the share of triangles in a real face, STEP size, time and memory).

## The truth bench

`scripts/truth_bench.py` meshes the CAD parts of a database at three qualities, converts them and compares the result with the
TRUE faces and edges of the STEP file: per face recovered, in pieces, merged or left as loose triangles. It tells what a mesh
cannot give (wrong only with a coarse mesh) from a defect (wrong with a fine one). It needs CAD parts.

## Kits for Fusion

A database of CAD parts also makes a kit for the probe that runs in Autodesk Fusion on your own computer: see
[Kits for the Fusion probe](kits.md).

## What does not go in

Nothing that a database holds, nor the name of a model or of its source, goes into the repository: not in a file, a test, a
comment, a document, a commit message or a pull request. Describe the shape (*a plate with six holes of 3 mm*) and, if a
table needs rows, name them `part A`, `part B`. `.gitignore` refuses the extensions of models so that none is added by mistake.
