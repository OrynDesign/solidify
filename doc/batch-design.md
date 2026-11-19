# Batch conversion: design

How `solidify` converts many models in one go, in the command line and in the window.
Written before the code (branch `batch-dev`); the sections "What was built" and "Hand
test" at the end say what exists and how to try the window.

## 1. One engine for both

Everything that is not drawing or printing lives in `solidify-core::batch`
(std only, no new dependency), so the command line and the window cannot disagree:

| Step | Function | What it decides |
|---|---|---|
| Find the files | `collect` | files, folders, globs; which formats; recursion; what is skipped |
| Name the results | `output_paths` | next to the input or in `--out-dir`; two inputs, one name |
| Convert one file | `convert_file` | load, repair, unit, export, time; never panics out, never stops the others |
| Convert all | `run` | a few worker threads, a memory budget, cancel between files |
| Report | `Totals`, `to_json`, `to_csv` | counts, machine-readable summary |

A file's result is a `FileResult`: its status (`Converted`, `Exists`, `Failed(Error)`,
`Cancelled`), its unit and where the unit came from, the notices, the numbers of the
`ExportReport`, the time. The window words a `Failed(Error)` in its own language; the
command line prints the English text.

## 2. Command line

```text
solidify model.stl                         one file: exactly as before
solidify convert model.stl -o out.step     one file: exactly as before
solidify convert a.stl b.3mf c.obj         several files
solidify convert models/                   a folder (its models, not the subfolders)
solidify convert models/ -r                ... and the subfolders
solidify convert "models/*.stl" "scans/**/*.ply"    globs
solidify models/                           the shorthand takes folders and several files too
```

A glob is expanded by the program when the shell did not (cmd and PowerShell never do);
`*`, `?`, `[abc]`, `[!abc]` and `**` (any depth) work in every part of the path, in any
case (`*.STL` finds `part.stl`). A name that exists is never taken for a glob.

**One file or a batch?** One argument that is an existing file (or a name that does not
exist and has no wildcard) and no option of the table below: the old single-file mode, with
its old output, `-o` and `--unit` semantics. Anything else is a batch.

| Option | Meaning |
|---|---|
| `-r`, `--recursive` | go into the subfolders of the folders (and of the folders a glob matches) |
| `--only stl,3mf,obj,ply` | which formats a folder or a glob contributes (default: all four); a file named one by one is always taken |
| `--out-dir DIR` | write the results there (created if missing); default: next to each input |
| `--overwrite` | replace results that exist (default: never, as before) |
| `-u`, `--unit UNIT` | the unit of the files that declare none (see 4) |
| `-j`, `--jobs N` | files converted at the same time (default `min(4, cores/2)`, at least 1, at most 64) |
| `--report-dir DIR` | also write the face report of every converted model in `DIR` (see below) |
| `--report-csv` | the face reports are CSV instead of JSON |
| `--summary FILE` | write a machine-readable summary: `.json` or `.csv` (checked before anything is converted: a summary that exists is not replaced without `--overwrite`) |
| `-q`, `--quiet` | no line per file while it runs; the final table stays |
| `--shapes --planar --triangles --no-repair` | as in a single conversion, for every file |

`-o` is refused with a batch (it names one file): use `--out-dir`. So is `--report FILE`, the
face report of a single model: use `--report-dir DIR`. With one model nothing changes
(`--report FILE`, JSON, or CSV when the name ends in `.csv`).

**Face reports.** `--report-dir DIR` writes, for every converted model, the report that
`convert --report` gives for it alone, named after its result: `part.step` has
`part.report.json` (`part-stl.step` has `part-stl.report.json`; `.report.csv` with
`--report-csv`), in `DIR` with the subfolders copied as for `--out-dir`. A report is never
replaced without `--overwrite`: if the STEP file or its report exists, the model is
`exists` and nothing of it is written. The file and the report come from one `analyse`
(the faces are recognised once, so the report is about the file that was written); without
`--report-dir` nothing changes and nothing more is held in memory. A model that is refused
or fails has no report, and the summary says so: `face_report` is empty, and a line under
the table says how many reports were written and for how many models there are none.

## 3. Names and overwriting

* **Where.** `part.stl` gives `part.step` next to it. With `--out-dir out`: `out/part.step`;
  for the files a folder gave with `-r`, the subfolders are copied (`models/a/x.stl` gives
  `out/a/x.step`), because flat names would collide.
* **Two inputs, one name.** `part.stl` and `part.3mf` in one folder would both be
  `part.step`. Nothing is ever overwritten silently, so every input of such a group
  keeps its format in the name: `part-stl.step`, `part-3mf.step` (the same whatever the
  order of the arguments). If names still collide (two folders flattened into one
  `--out-dir`), the later inputs get `-2`, `-3`: `part-stl-2.step`. Names are compared
  without regard to case, for the file systems of Windows and macOS.
* **A result that exists** is not touched: that file is reported as `exists` and the batch
  goes on. `--overwrite` replaces all of them. As in the single mode, the existing file wins
  over speed: the check is made before the model is read.
* **Hidden entries** (names starting with a dot, such as the `._part.stl` that macOS leaves
  in archives) are skipped when a folder or a glob is read. Links to folders are not followed.
* The inputs are taken in the order of the arguments, the files of a folder sorted by name,
  and a file reached twice is converted once.

## 4. Units, repair, failures

Every file is converted on its own: its own repair, its own unit, its own result.
*The unit*: the unit that the file declares (3MF) if it declares one, else `--unit`, else
millimetres. (In the single mode `--unit` overrides a declared unit with a warning; for a
batch it only fills in where a file says nothing, because one unit cannot be right for
files that declare their own.) A refused model (not closed and not repairable), several
objects, a damaged file, a missing file, a result that exists: each is a row of the summary
and the next file is converted.

**Summary.** After the last file, one table in the order of the inputs:

```text
[1/3] part.stl: converted, 17 faces (0 loose) -> part.step          (a line as each model ends)
[2/3] twin.3mf: exists: twin.step already exists (use --overwrite to replace it)
[3/3] broken.stl: refused: 3 boundary edges: the surface has holes...

File        Result     Faces  Loose  Deviation  Time  Reason
part.stl    converted     17      0  3.7e-6 mm  0.4s
twin.3mf    exists         -      -  -          0.0s  twin.step already exists (use --overwrite to replace it)
broken.stl  refused        -      -  -          0.1s  3 boundary edges: the surface has holes...

Notices:                                    (the repairs and the other notices, per model)
  part.stl: repair: 2 holes closed with 3 triangles

Batch: 3 files: 1 converted, 1 refused, 1 skipped (result exists).
```

*Loose* is the number of faces that are a single triangle (what the recognition could
not merge into a flat or curved face): the figure that says how good a conversion is.
Repair notices and other warnings are listed below the table, per file.
`--summary report.json|csv` writes the same facts for scripts (`file`, `output`, `face_report`, `format`,
`result`, `reason`, `unit`, `unit_source`, `triangles`, `faces`, `planar_faces`,
`curved_faces`, `loose_faces`, `solids`, `max_deviation`, `mean_deviation`, `output_bytes`,
`seconds`, `notes`).

**Exit code**: 0 when every file was converted; 1 when any was refused, damaged, missing, or
not converted because its result exists (as a single conversion does in that case); 2 for a
wrong command line. Nothing can be done about Ctrl-C without a dependency: the process ends.
A result, a report and the summary are written to a temporary file and renamed when complete, so a `.step` is
never half written. The temporary name is `.<the first 24 characters of the name>.<process>-<number>.solidify-tmp` (two
writers of one name no longer share one: with the old `.<name>.solidify-tmp` the second deleted the first's file); a
file left by a process that was killed in the middle stays until the first write of another process into that folder
removes, once, the regular files of exactly that form that are more than 24 hours old. Names are checked before the work
against the 255 bytes (255 UTF-16 units on Windows) that a file system takes: a model of up to 250 characters converts,
243 with `--report-dir` (the report adds 12), and a longer one fails with a sentence that says how long its name is.

## 5. Parallelism and memory

The machine may be shared: by default `min(4, cores/2)` workers, never one per core.
Each worker takes the next file in the order of the list and converts it with one thread.
**Memory** is bounded by a budget of 2 GiB of *estimated* peak use: a file is estimated at
8 bytes per byte of file for STL, OBJ and PLY, 40 per byte for the zipped 3MF, plus 32 MiB (it follows the size of the
file and not the triangles: a binary PLY is 47% under-estimated, an ASCII STL 3.6 times over-estimated; not fixed).
A worker starts the next file only if the sum of the files running fits the budget, or if
nothing else runs (a model bigger than the budget is converted alone, as in a single
conversion). The estimates are rough and say so; the numbers are in `batch.rs`. Measured
with the release build: a 2-million-triangle STL of 100 MB takes 800 MB at its peak (the
estimate says 830 MB), a 200-thousand-triangle one of 10 MB takes 90 MB. With a face report
the faces are kept to write it: 1.27 GB and 156 MB for the same two files, so the estimate
is 13 bytes per byte (65 for a 3MF) when `--report-dir` is given.

## 6. Window

Dropping **several files, or a folder** (also File > Import with several selected, and the
files that the file manager hands over, and the files dropped on the icon of the program)
opens a **queue** in place of the drop area; one file is exactly what it is today, and a
folder that holds one model is that model. A folder gives its models (not those of its
subfolders: drop those folders too; a folder with none says so).

```text
+----------------------------------------------------------------------+
| Models: 12                                              [x Close]    |
|  o part-1.stl     waiting                                            |
|  o bracket.3mf    converting...                                      |
|  v gear.obj       Done. Faces: 51. Deviation: up to 3.7e-6 mm.       |
|  ! broken.stl     Refused: Boundary edges: 3. The surface has holes. |
|  ! twin.ply       Not converted: twin.step already exists            |
|                                                                      |
|  RESULTS                                          (before it starts) |
|  (o) Next to each model   ( ) In a folder  [Choose folder...]  /out  |
|  Units [millimetres v]      [ ] Replace results that exist           |
|  A file that declares its unit keeps it.                             |
|  [                        Convert all                              ] |
|                                                                      |
|  ==========----------   Done: 4 of 12             (while it runs)     |
|  [                          Cancel                                 ] |
|                                                                      |
|  ====================                                  (at the end)  |
|  Converted: 9. Refused: 2. Not converted: 1.                         |
|  [   Show in folder   ] [                Close                     ] |
+----------------------------------------------------------------------+
```

* **Before** (ready): every row says *waiting*; where the results go (next to each model, or in
  one folder), the unit (for the files that declare none) and *Replace results that exist* can
  be chosen; *Convert all* starts. The files that are not models are rows that are refused
  from the start, with the reason. *Close* (top right) gives the queue up.
* **While it runs**: rows turn to *converting...* and then to their result; the bar and *Done:
  n of N* follow; *Cancel* stops after the files being converted (the rest says *cancelled*; a
  file in the middle of its conversion is never cut). Drops are ignored, and Import, Close
  model, Exit and the models of Open Recent are greyed in the File menu (the recent models since the review of
  2026-11-13), as while a single conversion writes a file.
* **At the end**: a line *Converted: a. Refused: b. Not converted: c.* (*not converted*: the
  result exists, or cancelled), *Show in folder* (the first result written) and *Close*. The
  summary does not close itself. A new drop replaces the queue.
* The rows scroll and only the ones in view are laid out (a folder of a thousand models is as
  light as one of ten); a text too long for its line ends in an ellipsis and is whole in the
  tooltip, with the notes of the repair. The surfaces (Settings > Surfaces) apply as for one
  model. Same workers and memory budget as the command line. The window's thread only draws
  and polls the events that the workers send.
* **Code**: `queue.rs` (the queue and its states, `gather`, the start/cancel/poll, tested with
  real files and no window), `queue_view.rs` (drawing, tested in memory in every language), the
  few lines in `app.rs`, `topbar.rs`, `dialogs.rs`, and `batch.rs` of the core, the same engine
  as the command line.

## 7. What was built and hand test

**Built** (branch `batch-dev`, on `sw-dev` b560f86):

| Commit | What |
|---|---|
| `doc:` | this note |
| `core:` | `solidify-core/src/batch.rs`: `collect` (with globs), `output_paths`, `convert_file`, `run`, `totals`, `to_json`, `to_csv`; `ExportReport::loose_faces`; `Error` and `FileResult` are `Clone` |
| `cli:` | `convert` with several files, folders, patterns; `-r`, `--only`, `--out-dir`, `-j`, `--summary`, `-q`; table, notices, totals, exit code; 15 end-to-end tests |
| `gui:` | the texts in 17 languages (+ the four font subsets) |
| `gui:` | the queue: `queue.rs`, `queue_view.rs`, multi-select import, folder dialog, `%F` in the Linux entry, all the files given on the command line |
| `core:` | a `Job` is a model, its result and, if asked, its face report, made from one `analyse`; `report_paths`; the `face_report` column of the summary |
| `cli:` | `--report-dir` and `--report-csv` (`--report` stays for a single model) |
| `test:` | `scripts/make_batch.py`: a mixed folder, one batch with and one without reports, OpenCASCADE as the judge |

No new dependency. Checked on Linux (the only machine): `cargo test --workspace` (core 419,
cli 25 + 66, window 143), clippy `-D warnings` for the workspace and for the window on
`x86_64-pc-windows-msvc`, `x86_64-pc-windows-gnu`, `aarch64-apple-darwin`,
`x86_64-apple-darwin`; `check_fonts.py` passes for the 17 languages; `make_batch.py` passes
(20 models in four formats: 17 converted, one refused, one failed, one result that existed
left alone; the converted ones valid in OpenCASCADE, three text files with 6 digits or 4
decimals giving the faces of their binary twin, four models of one name in four results, each
result and each face report the same as converting that model alone, and the same STEP files
with and without `--report-dir`).

**Hand test of the window** (it was never run here; each line on Windows, Linux and macOS):

1. Drop two or more models of different formats on the welcome screen: the queue opens, titled
   *Models: N*, every row *waiting*. Drop one model: the 3D view, as before.
2. Drop a folder with several models: a queue of them. A folder with one model: that model. A
   folder with none (or only subfolders with models): a note that says so.
3. Drop a model and a file that is not a model together with another model: a row *Refused:
   not a supported model file*.
4. File > Import, select several files (Ctrl or Shift): the queue; select one: the 3D view.
   Windows: select several in Explorer and drop them on `solidify-gui.exe`. Linux: select
   several, *Open with Solidify* (reinstall the desktop entry: `%F`). macOS: several in Finder,
   *Open With*.
5. *Next to each model* is chosen. Click *In a folder*: the folder dialog opens; cancel it and
   nothing changes; choose a folder and its name appears; *Choose folder...* changes it.
6. Choose a unit; tick *Replace results that exist*. *Convert all*: rows turn to the spinner,
   then to *Done. Faces: n. Deviation...*, *Refused: ...* or *Not converted: ... already
   exists*; the bar and *Done: n of N* advance; the window stays responsive (move it, resize it).
7. While it runs: dropping files does nothing; File > Import, Close model, Exit and the models of Open Recent are
   greyed.
8. *Cancel* in the middle: *Cancelling...*, the files under way finish, the rest say
   *cancelled*; no half-written `.step` file.
9. At the end: *Converted: a. Refused: b. Not converted: c.*; *Show in folder* (*Reveal in
   Finder* on a Mac) opens the folder with a result selected; *Close* goes back to the welcome
   screen; a new drop replaces the queue.
10. Run the same folder again: every row is *Not converted: ... already exists*; with the tick
    they are replaced. A 3MF with another unit keeps its own unit (hover a row for the notes of
    a repaired model).
11. Change the language with the queue on screen (all texts change, also the CJK ones); light
    and dark look; the smallest window (860 x 560) and a maximised one; a 150% display scale.
12. A folder of several hundred models: the list scrolls smoothly and the window does not freeze.

**Not verified**

| What | Why |
|---|---|
| Any drawing and behaviour of the window on a real display, on any system | rules of the work: no GUI run; the layout is only checked in memory (17 languages, both looks, 3 sizes) |
| The real file dialogs: several files (`pick_files`) and a folder (`pick_folder`) on Windows, macOS, and Linux with the portal and with `zenity` | needs a desktop |
| Several files from Explorer (arguments), from Finder (Apple event), from a Linux file manager (`%F`) | the lines are written and the macOS handler passes the list on; never run with a file manager |
| Patterns typed in `cmd.exe` and PowerShell (which never expand them), drive letters and backslashes in patterns | the expansion is tested on Linux through the real executable; Windows paths only reasoned about |
| Names that differ only in case on case-insensitive disks (Windows, macOS) | the rule compares lower-case names and is tested on Linux; no such disk here |
| Windows' *hidden* attribute (only names that start with a dot are skipped, which covers `._x.stl` and `.DS_Store`) | not run on Windows |
| The memory budget on a small machine, and with thousands of models in the window | calibrated on two measurements (above); a thousand rows are only drawn in memory |
| The 17 translations | machine-made, not read by native speakers; the Open Sans subsets were rebuilt from the file Google Fonts serves today and may differ a little from the one used for the old ones |
