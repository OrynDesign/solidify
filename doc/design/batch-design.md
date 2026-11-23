# Batch conversion: design

How `solidify` converts many models in one go, in the command line and in the window. The options, as a user meets them, are in
[Usage](../usage.md#command-line); this note keeps the decisions and the limits.

## One engine for both

Everything that is not drawing or printing lives in `solidify-core::batch` (std only, no new dependency), so the command line and the
window cannot disagree: `collect` (files, folders, globs; formats; recursion), `output_paths` (next to the input or in `--out-dir`),
`convert_file` (load, repair, unit, export, time; never panics out, never stops the others), `run` (a few worker threads, a memory
budget, cancel between files), `Totals`, `to_json`, `to_csv`. A file's result is a `FileResult`: its status (`Converted`, `Exists`,
`Failed(Error)`, `Cancelled`), its unit and where it came from, the notices, the numbers of the `ExportReport` and the time. The window
words a `Failed(Error)` in its own language; the command line prints the English text.

## Command line decisions

- **One file or a batch?** One argument that is an existing file (or a name that does not exist and has no wildcard) and none of the
  batch options: the old single-file mode, with its old output, `-o` and `--unit` semantics. Anything else is a batch. `-o` and
  `--report FILE` are refused with a batch (they name one file): use `--out-dir` and `--report-dir DIR`.
- **Globs** are expanded by the program when the shell did not (`cmd` and PowerShell never do): `*`, `?`, `[abc]`, `[!abc]` and `**`
  (any depth), in any case (`*.STL` finds `part.stl`). A name that exists is never taken for a glob. A folder gives its models, not those
  of the subfolders unless `-r`; `--only stl,3mf,obj,ply` limits what a folder or glob contributes (a file named one by one is always
  taken). Hidden entries (names starting with a dot, such as the `._part.stl` that macOS leaves in archives) are skipped; links to
  folders are not followed; a file reached twice is converted once; inputs keep the order of the arguments, the files of a folder
  sorted by name.
- **Names.** `part.stl` gives `part.step` next to it, or `out/part.step` with `--out-dir`, where the subfolders of a folder given with
  `-r` are copied (flat names would collide). Two inputs of one name (`part.stl` and `part.3mf`) keep their format in the name
  (`part-stl.step`, `part-3mf.step`, the same whatever the order); remaining collisions get `-2`, `-3`. Names are compared without
  regard to case, for the file systems of Windows and macOS. Nothing is ever overwritten silently: a result that exists is reported as
  `exists` and the batch goes on (`--overwrite` replaces); the check is made before the model is read.
- **Units.** Every file is converted on its own: its own repair, unit and result. The unit is the one the file declares (3MF), else
  `--unit`, else millimetres. (In the single mode `--unit` overrides a declared unit with a warning; for a batch it only fills in where
  a file says nothing, because one unit cannot be right for files that declare their own.)
- **Failures** (a refused model, several objects, a damaged or missing file, a result that exists) are a row of the summary and the next
  file is converted. **Exit code:** 0 when every file was converted; 1 when any was refused, damaged, missing, or not converted because its
  result exists; 2 for a wrong command line. Ctrl-C ends the process (nothing can be done without a dependency).
- **The summary** is a table in the order of the inputs (file, result, faces, *loose*, deviation, time, reason), then the notices per
  file and the totals; *loose* is the number of faces that are a single triangle, the figure that says how good a conversion is.
  `--summary report.json|csv` writes the same facts for scripts (checked before anything is converted: a summary that exists is not
  replaced without `--overwrite`).
- **Face reports.** `--report-dir DIR` writes, for every converted model, the report that `convert --report` gives for it alone (named
  `part.report.json`, or `.report.csv` with `--report-csv`), with the subfolders copied as for `--out-dir`. The file and the report come
  from one `analyse` (the faces are recognised once), and a report is never replaced without `--overwrite`; a model that is refused or
  fails has no report, and the summary says so.
- **Writing.** A result, a report and the summary are written to a temporary file and renamed when complete, so a `.step` is never half
  written. The temporary name is `.<the first 24 characters of the name>.<process>-<number>.solidify-tmp` (two writers of one name must
  not share a file); a file left by a killed process stays until the first write of another process into that folder removes, once, the
  regular files of exactly that form more than 24 hours old. Names are checked before the work against the 255 bytes (255 UTF-16 units on
  Windows) that a file system takes: a model of up to 250 characters converts, 243 with `--report-dir` (the report adds 12).

## Parallelism and memory

The machine may be shared: by default `min(4, cores/2)` workers (`-j`, at most 64), never one per core, each converting a file with one
thread. **Memory** is bounded by a budget of 2 GiB of *estimated* peak use: 8 bytes per byte of file for STL, OBJ and PLY, 40 for the
zipped 3MF, plus 32 MiB (13 and 65 with a face report). It follows the size of the file and not the triangles (a binary PLY is 47%
under-estimated, an ASCII STL 3.6 times over-estimated; not fixed). A worker starts the next file only if the sum of the files running
fits the budget, or if nothing else runs (a model bigger than the budget is converted alone). Measured: a 2-million-triangle STL of 100
MB takes 800 MB at its peak (estimate 830 MB), one of 200,000 triangles and 10 MB takes 90 MB; with a face report 1.27 GB and 156 MB.

## Window

Dropping **several files, or a folder** (also File > Import with several selected, the files a file manager hands over, the files dropped
on the icon of the program) opens a **queue** in place of the drop area; one file is exactly what it is today, and a folder that holds
one model is that model. A folder gives its models, not those of its subfolders (drop those folders too).

- **Before:** every row says *waiting*; where the results go (next to each model, or in one folder), the unit (for the files that declare
  none) and *Replace results that exist* can be chosen; the files that are not models are rows refused from the start, with the reason.
- **While it runs:** rows turn to *converting...* and then to their result; *Cancel* stops after the files being converted (the rest says
  *cancelled*; a file in the middle of its conversion is never cut). Drops are ignored, and Import, Close model, Exit and the models of
  Open Recent are greyed, as while a single conversion writes a file.
- **At the end:** *Converted: a. Refused: b. Not converted: c.* (*not converted*: the result exists, or cancelled), *Show in folder* (the
  first result written) and *Close*. The summary does not close itself; a new drop replaces the queue.
- The rows scroll and only the ones in view are laid out (a folder of a thousand models is as light as one of ten); a text too long for
  its line ends in an ellipsis and is whole in the tooltip, with the notes of the repair. Same workers and memory budget as the command
  line. The code is `queue.rs` (no drawing, tested with real files) and `queue_view.rs`.

## Checked and not verified

Checked on Linux: `cargo test --workspace`, and `scripts/make_batch.py` (20 models in four formats: 17 converted, one refused, one
failed, one result that existed left alone; the converted ones valid in OpenCASCADE, three text files with 6 digits or 4 decimals giving
the faces of their binary twin, four models of one name in four results, each result and each face report the same as converting that
model alone, the same STEP files with and without `--report-dir`). On 2026-11-22 the maintainer ran the queue on Windows 11 and on
Linux (Ubuntu 24.04), and a command-line batch on Windows 11. **Not tried:** the queue on a Mac; several files from Finder (Apple event) and from every Linux file manager
(`%F`); patterns typed in `cmd.exe` and PowerShell, drive letters and backslashes in patterns (the expansion is tested on Linux through
the real executable); names that differ only in case on a case-insensitive disk; the hidden attribute of Windows (only names that start
with a dot are skipped); the memory budget on a small machine and with thousands of models in the window; the translations (machine-made).
