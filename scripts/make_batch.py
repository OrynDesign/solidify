#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tries the batch conversion of Solidify on a mixed folder, with OpenCASCADE.

It builds a folder of models in all four input formats (STL, 3MF, OBJ, PLY) from CAD-like
parts (scripts/make_parts.py, so the meshes are what a CAD system exports), with units
declared by some of the 3MF files, models of one name in several formats, a model that is
damaged but can be repaired, a model with a free-form surface (refused), a file that is not a mesh
(failed), a model whose result already exists, and a file that is not a model at all.
Then it runs one batch,

    solidify convert FOLDER -r --out-dir OUT --summary OUT/summary.json --jobs 3 --report-dir REP

and checks, with OpenCASCADE as an independent reader:

  - the exit code (1: not everything was converted) and the totals of the summary;
  - every result that was written is a valid STEP solid of the size of its model, in the
    unit that the file declares or that was asked for (scripts/verify_step.py);
  - the damaged model comes out as a valid solid (the repair), the others are not written;
  - the models of one name got different names and none replaced another;
  - the result of each model is the one that converting it alone gives (the batch changes
    nothing about a conversion, whatever the number of workers);
  - with `--report-dir` a face report is written for every converted model and only for
    those, each byte for byte the one that `convert --report` gives for that model alone;
    without it the STEP files are the same;
  - text files with few digits (6 significant digits, 4 decimals, as some programs write
    them) come out with the faces of the binary STL they were made from.

This is a development tool, not part of the program. All the files go in WORKDIR.

Setup (once):   python3 -m venv venv && venv/bin/pip install cadquery-ocp
Usage:          venv/bin/python scripts/make_batch.py WORKDIR [--solidify target/release/solidify]
Exit status 0 when everything passes.
"""
import argparse
import json
import shutil
import struct
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
PARTS = ["bracket", "stepped", "shaft", "tee", "domed", "gear", "oval", "combo", "squircle", "tab", "dee"]


def run(args, check=True, cwd=None):
    """Runs a command; returns (exit status, standard output, standard error)."""
    done = subprocess.run(
        [str(a) for a in args],
        cwd=None if cwd is None else str(cwd),
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        universal_newlines=True,
    )
    if check and done.returncode != 0:
        sys.exit("FAIL: {} -> {}\n{}".format(" ".join(map(str, args)), done.returncode, done.stderr))
    return done.returncode, done.stdout, done.stderr


def script(name, *args):
    return run([sys.executable, HERE / name] + list(args))


def write_ascii(source, target, number):
    """The binary STL `source` as the text of an STL whose numbers are written with
    `number` (`%g`: 6 significant digits; `%.4f`: 4 decimals)."""
    data = Path(source).read_bytes()
    count = int.from_bytes(data[80:84], "little")
    lines = ["solid x"]
    for i in range(count):
        record = struct.unpack("<12fH", data[84 + 50 * i : 84 + 50 * (i + 1)])
        lines.append("facet normal 0 0 0\nouter loop")
        for k in range(3):
            lines.append("vertex " + " ".join(number % c for c in record[3 + 3 * k : 6 + 3 * k]))
        lines.append("endloop\nendfacet")
    lines.append("endsolid x")
    Path(target).write_text("\n".join(lines) + "\n")


def build(work):
    """The mixed folder; returns {path relative to the folder: what to expect}."""
    parts, root = work / "parts", work / "models"
    shutil.rmtree(str(root), ignore_errors=True)
    parts.mkdir(parents=True, exist_ok=True)
    script("make_parts.py", parts, *PARTS)
    expect = {}

    def to(kind, part, relative, *options):
        target = root / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        source = parts / (part + ".stl")
        if kind == "stl":
            shutil.copy(str(source), str(target))
        else:
            script("make_{}.py".format(kind), source, target, *options)
        return source

    declared = {"micron": "um", "millimeter": "mm", "centimeter": "cm", "meter": "m", "inch": "in", "foot": "ft"}

    def good(relative, part, *options):
        """A model that converts; its unit is the one a 3MF declares (millimetres when it
        says nothing) and for the others the `--unit cm` that the batch is given."""
        kind = relative.rsplit(".", 1)[1]
        source = to(kind, part, relative, *options)
        unit = "cm"
        if kind == "3mf":
            named = options[options.index("--unit") + 1] if "--unit" in options else "millimeter"
            unit = declared[named]
        expect[relative] = {"result": "converted", "reference": source, "unit": unit}

    good("flat/bracket.stl", "bracket")
    # One name, four formats: nothing may replace anything.
    good("same/stepped.stl", "stepped")
    good("same/stepped.3mf", "stepped")
    good("same/stepped.obj", "stepped")
    good("same/stepped.ply", "stepped")
    # Units that a file declares, and a file that declares none (the batch's --unit).
    good("units/bracket.3mf", "bracket", "--unit", "inch")
    good("units/shaft.3mf", "shaft", "--unit", "micron")
    good("units/plain.stl", "shaft")
    # The other formats, with the options that real exporters use.
    good("formats/tee.obj", "tee", "--quads", "--normals")
    good("formats/domed.ply", "domed", "--format", "be", "--quads")
    good("formats/gear.stl", "gear")
    good("formats/oval.3mf", "oval", "--layout", "production")
    good("formats/combo.stl", "combo")
    # Free-form walls (B-spline surfaces) with the nodes of neighbouring facets at different
    # heights: the walls of a squircle plate with a hole, of a tab and of a D.
    good("freeform/squircle.stl", "squircle")
    good("freeform/tab.stl", "tab")
    good("freeform/dee.3mf", "dee")

    # Text files with few digits: each must come out with the faces of the binary STL it
    # was made from (the unit of the batch is cm for all of them).
    for relative, part, number, binary in (
        ("texts/bracket-6-digits.stl", "bracket", "%g", "flat/bracket.stl"),
        ("texts/combo-6-digits.stl", "combo", "%g", "formats/combo.stl"),
        ("texts/shaft-4-decimals.stl", "shaft", "%.4f", "units/plain.stl"),
        ("texts/squircle-6-digits.stl", "squircle", "%g", "freeform/squircle.stl"),
        ("texts/tab-4-decimals.stl", "tab", "%.4f", "freeform/tab.stl"),
    ):
        (root / relative).parent.mkdir(parents=True, exist_ok=True)
        write_ascii(parts / (part + ".stl"), root / relative, number)
        expect[relative] = {"result": "converted", "unit": "cm", "text": True, "same_faces_as": binary}

    # The part has a pin and a box: two solids, as it should be.
    expect["formats/domed.ply"]["solids"] = 2

    # A model that is open (three triangles missing): repaired, so converted.
    damaged = root / "damaged" / "open.stl"
    damaged.parent.mkdir(parents=True, exist_ok=True)
    data = (parts / "stepped.stl").read_bytes()
    count = int.from_bytes(data[80:84], "little")
    keep = count - 3
    damaged.write_bytes(data[:80] + keep.to_bytes(4, "little") + data[84 : 84 + 50 * keep])
    expect["damaged/open.stl"] = {"result": "converted", "repaired": True}

    # Refused (a free-form surface), failed (not a mesh), exists (its result is there).
    surface = root / "refused" / "surface.obj"
    surface.parent.mkdir(parents=True, exist_ok=True)
    surface.write_text("v 0 0 0\nv 1 0 0\nv 0 1 0\nv 1 1 0\nsurf 0 1 0 1 1 2 3 4\n")
    expect["refused/surface.obj"] = {"result": "refused"}
    junk = root / "failed" / "garbage.ply"
    junk.parent.mkdir(parents=True, exist_ok=True)
    junk.write_bytes(b"ply\nthis is not what it says it is\n")
    expect["failed/garbage.ply"] = {"result": "failed"}
    good_exists = to("stl", "stepped", "exists/old.stl")
    expect["exists/old.stl"] = {"result": "exists", "reference": good_exists}

    # Not a model: a folder scan leaves it out without a word.
    (root / "flat" / "notes.txt").write_text("not a model\n")
    (root / "flat" / ".hidden.stl").write_bytes(b"")
    return root, expect


def valid_solid(step):
    """Whether OpenCASCADE reads `step` as one valid solid."""
    from OCP.BRepCheck import BRepCheck_Analyzer
    from OCP.IFSelect import IFSelect_RetDone
    from OCP.STEPControl import STEPControl_Reader
    from OCP.TopAbs import TopAbs_SOLID
    from OCP.TopExp import TopExp_Explorer

    reader = STEPControl_Reader()
    if reader.ReadFile(str(step)) != IFSelect_RetDone:
        return False
    reader.TransferRoots()
    shape = reader.OneShape()
    explorer = TopExp_Explorer(shape, TopAbs_SOLID)
    solids = 0
    while explorer.More():
        solids += 1
        explorer.Next()
    return solids == 1 and BRepCheck_Analyzer(shape).IsValid()


def without_time(path):
    """The text of a STEP file but for the line that has the time it was written."""
    return [l for l in Path(path).read_text().splitlines() if not l.startswith("FILE_NAME(")]


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("workdir")
    parser.add_argument("--solidify", default="target/release/solidify")
    args = parser.parse_args()
    work = Path(args.workdir).resolve()
    solidify = Path(args.solidify).resolve()
    root, expect = build(work)

    out = work / "out"
    shutil.rmtree(str(out), ignore_errors=True)
    shutil.rmtree(str(work / "rep"), ignore_errors=True)
    shutil.rmtree(str(work / "alone"), ignore_errors=True)
    (out / "exists").mkdir(parents=True)
    (out / "exists" / "old.step").write_text("a result that is already there\n")
    # From the work folder and with relative names, as a person types them.
    status, stdout, stderr = run(
        [solidify, "convert", "models", "-r", "--out-dir", "out", "--unit", "cm", "--jobs", "3",
         "--summary", "out/summary.json", "--report-dir", "rep"],
        check=False,
        cwd=work,
    )
    print(stdout)
    failures = []

    def check(label, ok, detail=""):
        print("  [{}] {} {}".format("ok" if ok else "FAIL", label, detail))
        if not ok:
            failures.append(label)

    check("exit status 1 (not everything was converted)", status == 1, "got {}".format(status))
    summary = json.loads((out / "summary.json").read_text())
    rows = {}
    for row in summary["files"]:
        rows[str(Path(row["file"]).relative_to("models"))] = row
    check("one row per model", sorted(rows) == sorted(expect), "{} rows".format(len(rows)))
    verdicts = {"converted": 0, "refused": 0, "failed": 0, "exists": 0}
    for relative, wanted in sorted(expect.items()):
        row = rows.get(relative)
        if row is None:
            check(relative, False, "no row")
            continue
        verdicts[wanted["result"]] += 1
        check(relative + " is " + wanted["result"], row["result"] == wanted["result"], row["result"] + " " + row["reason"])
        output = work / row["output"] if row["output"] else None
        if wanted["result"] != "converted":
            check(relative + " has no face report", row["face_report"] is None, str(row["face_report"]))
            if wanted["result"] in ("refused", "failed"):
                check(relative + " writes nothing", output is not None and not output.exists())
            continue
        check(relative + " has its result", output.is_file(), str(output.relative_to(out)))
        face_report = work / row["face_report"] if row["face_report"] else None
        check(relative + " has its face report", face_report is not None and face_report.is_file(), str(row["face_report"]))
        # The report of `convert --report` for that model alone, from the same folder so that
        # the model is named the same way in both.
        alone_report = work / "alone" / (relative.replace("/", "_") + ".json")
        alone_step = work / "alone" / (relative.replace("/", "_") + ".step")
        alone_step.parent.mkdir(exist_ok=True)
        unit_flags = ["--unit", "cm"] if row["unit_source"] != "declared" else []
        run([solidify, "convert", "models/" + relative, "-o", alone_step, "--report", alone_report] + unit_flags, cwd=work)
        if face_report is not None:
            check(
                relative + " report is the one made alone",
                face_report.read_bytes() == alone_report.read_bytes(),
            )
        check(relative + " is what converting it alone gives", without_time(alone_step) == without_time(output))
        if wanted.get("repaired"):
            check(relative + " is a valid solid (repaired)", valid_solid(output))
            check(relative + " says it was repaired", "repair" in row["notes"], row["notes"])
            continue
        if wanted.get("text"):
            twin = rows[wanted["same_faces_as"]]
            check(
                relative + " has the faces of its binary twin",
                row["faces"] == twin["faces"],
                "{} faces, {} for {}".format(row["faces"], twin["faces"], wanted["same_faces_as"]),
            )
            check(relative + " is a valid solid", valid_solid(output))
            continue
        check(
            relative + " unit " + wanted["unit"],
            row["unit"] == wanted["unit"],
            "{} ({})".format(row["unit"], row["unit_source"]),
        )
        _, text, _ = run(
            [sys.executable, HERE / "verify_step.py", wanted["reference"], output,
             "--unit", wanted["unit"], "--solids", wanted.get("solids", 1)],
            check=False,
        )
        passed = "FAIL" not in text
        check(relative + " matches the model (OpenCASCADE)", passed, "" if passed else "\n" + text)
    totals = summary["totals"]
    check(
        "totals",
        (totals["converted"], totals["refused"], totals["failed"], totals["exists"])
        == (verdicts["converted"], verdicts["refused"], verdicts["failed"], verdicts["exists"]),
        json.dumps(totals),
    )
    same = sorted(p.name for p in (out / "same").glob("*.step"))
    check(
        "four models of one name, four results",
        same == ["stepped-3mf.step", "stepped-obj.step", "stepped-ply.step", "stepped-stl.step"],
        str(same),
    )
    check(
        "the result that existed was left alone",
        (out / "exists" / "old.step").read_text() == "a result that is already there\n",
    )
    written = sum(1 for row in summary["files"] if row["face_report"])
    check(
        "the line about the face reports",
        "Face reports: {} written in rep; none for the 3 models that were not converted.".format(written) in stdout,
        stdout.splitlines()[-3:].__repr__(),
    )

    # The same batch without `--report-dir`: the same STEP files, and no report.
    out2 = work / "out2"
    shutil.rmtree(str(out2), ignore_errors=True)
    status2, stdout2, _ = run(
        [solidify, "convert", "models", "-r", "--out-dir", "out2", "--unit", "cm", "--jobs", "2", "-q"],
        check=False,
        cwd=work,
    )
    check("without reports the exit status is 1 too", status2 == 1, "got {}".format(status2))
    check("without reports there is no line about them", "Face reports" not in stdout2)
    for relative, wanted in sorted(expect.items()):
        if wanted["result"] == "converted":
            first = work / rows[relative]["output"]
            second = work / rows[relative]["output"].replace("out/", "out2/", 1)
            check(
                relative + " is the same with or without a report",
                second.is_file() and without_time(first) == without_time(second),
            )
    print("\n{}".format("PASS" if not failures else "FAIL: " + ", ".join(failures)))
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
