# Kits for the Fusion probe

A **kit** is a folder that you carry to a PC with Autodesk Fusion and run with the probe `scripts/fusion/SolidifyProbe`. For each reference part it holds the CAD
file and the file that a program writes from the mesh of the part, and the places (faces and edges) to try in both, so that the report says where an edit
(chamfer, fillet, Press/Pull) fails on the program's file and works on the CAD's at the same place. Nothing of a kit is in this repository: it is built from
your own database of parts ([models](models.md)), and only the Fusion probe is supported.

## Build a kit

You need Python 3.8 or later with OpenCASCADE and numpy (`pip install cadquery-ocp numpy`, see [building](building.md)), a database of CAD parts
(`.step`/`.stp`, with the meshes that an exporter wrote for them if you have them) and the program to try (a `solidify` executable).

```
venv/bin/python scripts/kit/build_kit.py --models FOLDER_OR_GIT_URL --out kit \
    --program ours=/path/to/solidify [--program old=/path/to/the-one-of-before]
```

- `--program NAME=PATH` is repeated for each program; `NAME` becomes the name of its file (`PART__NAME.step`). The FIRST program decides the places: they are drawn
  among the faces and edges of its files that the CAD has at the same place, in turn from each class of face and each kind of edge (`kit_targets.py`); every
  other program gets the same places where it has a face or a sharp edge there.
- The mesh of a part is the one the database pairs with it; a part without one is meshed from the CAD (`--mesh-quality coarse|medium|fine`, default medium, with
  the faces that lie on one surface merged first, since a mesh has no edge between them).
- `--parts GLOB ...`, `--exclude GLOB ...` and `--set dev|test` choose the parts; `--max-places` (60) caps the places of a part, `--max-extent-mm` (250) leaves out a
  part with a longer side (a print bed keeps the probe busy for hours), `--max-faces` (15000) a part whose file has more faces, `--max-mb` (190) the size of
  the kit; `--seed` changes the draw; `--zip` also writes `kit.zip`.
- A part that is left out, because of those limits or because a program cannot convert it, is named in `KIT.md`; `--timeout` is the seconds a program may take.

The folder has the STEP files, `targets/`, `config.json` (what the probe tries), `manifest.json` (sha256 of every file and program, number of tests) and
`KIT.md`: what is in it, how to run it and how long it takes (about 0.3 s a test and 1 s a file, from the earlier runs). Every STEP file of the kit is read by
OpenCASCADE and has faces, every part has all its files, every edge target is on an edge of its file, the probe accepts `config.json` and the targets, and a
rehearsal of the probe against the stand-in for Fusion (`scripts/kit/fake_run.py`), on six parts spread over the kit, plans the tests that the manifest says: if one fails the command ends
with status 1 and says which. Rebuilding with the same inputs gives the same places and the same files, except that a STEP file written by a program has the
time of its conversion in the header (the lines before `DATA;`).

## Run it in Fusion

`KIT.md` has the steps. In short: copy the kit and `scripts/fusion/SolidifyProbe` to the PC, in Fusion run the script (Utilities > Scripts and Add-Ins), choose the kit
folder, and wait; after a block of Fusion run it again with the same folders and answer yes to resuming. The reports (`fusion_report.md`, `fusion_report.json`,
`fusion_progress.jsonl`) end in `~/SolidifyProbe/`. What that does and how it behaves on a block is in [building](building.md#fusion-probe).

## Read the report

```
venv/bin/python scripts/fusion_pairs.py fusion_report.json --targets kit/targets
```

pairs each program's tests with the CAD's by place and counts the places where only the program fails (with a 95% interval, by kind of place and by part);
`scripts/fusion_survey.py` reads the survey and `scripts/fusion_compare.py` says why the failed edits failed. To see the same questions without Fusion, on a pair of files:
`scripts/class_shares.py`, `scripts/fusion_metrics.py`, `scripts/chain_map.py` and `scripts/probe_edit.py` (the same edits in OpenCASCADE).

## What it does not tell

A kit measures what Fusion does with the files of the parts in your database, at the places drawn: it is not a random sample of every part, and a run is one session of Fusion. A CAD file that places its solid with an assembly transformation can be read by Fusion at another place than OpenCASCADE reads it (seen once): its targets are then not found, and the report says `notfound` for them.
