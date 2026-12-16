#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Builds a KIT for the Fusion probe (`scripts/fusion/SolidifyProbe`) from a database of reference parts: a folder (or a private git repository)
with CAD parts as STEP files and, if it has them, the meshes that an exporter wrote for them (`scripts/models_db.py`).

    python3 scripts/kit/build_kit.py --models FOLDER_OR_GIT_URL --out DIR --program NAME=PATH [--program NAME=PATH ...]
        [--parts GLOB ...] [--exclude GLOB ...] [--set dev|test] [--mesh-quality coarse|medium|fine] [--max-places N]
        [--max-mb N] [--max-extent-mm MM] [--max-faces N] [--seed N] [--timeout S] [--zip] [--refresh]

For each CAD part the kit holds `NAME__original.step` (the CAD, copied) and one `NAME__PROGRAM.step` per `--program`: the mesh of the part (the one
the database pairs with it, else the CAD meshed with OpenCASCADE at `--mesh-quality`) converted by the program at PATH (`PATH convert MESH -o FILE`).
The places to try (faces and edges, `targets/NAME__ROLE.json`) are drawn from the CAD and from the file of the FIRST program (the one whose faces are
classified, `fusion_classes.py`), and every other file of the part gets the same places where it has a face or a sharp edge there, so that the probe can
say where a program fails and the CAD does not. `config.json` has the settings of the probe (chamfer 0.2 mm on the tangent chain and on the edge alone,
fillet 1 mm, Press/Pull of 0.1 and 1 mm both ways), `manifest.json` the sha256 of every file and program, `KIT.md` how to run the kit in Fusion and how
long it takes.

A part is left out, and `KIT.md` says why, when its longest side is over `--max-extent-mm` (a print bed makes the probe run for hours), the file of the
first program has more than `--max-faces` faces, a program cannot convert it, or it has no place to try. At the end the kit is checked: every STEP file
is read and has faces, every part has all its files, every edge target lands on an edge of its file, the probe accepts `config.json` and the targets,
a rehearsal of the probe against the stand-in for Fusion (`kit/fake_run.py`) on six parts spread over the kit plans as many tests as the manifest says, and the size is under
`--max-mb`.
The same inputs give the same places and the same files, but for the two lines of the header of a STEP file that a program writes (the time of its conversion and the
name of the file); the product name in it is the name of the mesh file. Exit status 1 if a check fails, 2 if there is no database. OpenCASCADE and numpy are needed (doc/building.md).
"""
import argparse
import collections
import fnmatch
import hashlib
import json
import math
import os
import random
import re
import subprocess
import sys
import tempfile
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPTS = os.path.dirname(HERE)
sys.path.insert(0, SCRIPTS)
sys.path.insert(0, os.path.join(SCRIPTS, "fusion", "SolidifyProbe"))
import class_shares as cs  # noqa: E402
import fusion_classes as fcl  # noqa: E402
import kit_targets as kt  # noqa: E402
import models_db  # noqa: E402
import probe_logic as pl  # noqa: E402

if fcl.HAVE_OCC:
    from OCP.BRepBndLib import BRepBndLib
    from OCP.BRepCheck import BRepCheck_Analyzer
    from OCP.BRepMesh import BRepMesh_IncrementalMesh
    from OCP.Bnd import Bnd_Box
    from OCP.ShapeUpgrade import ShapeUpgrade_UnifySameDomain
    from OCP.StlAPI import StlAPI_Writer

# The mesh of a CAD part that has none: (linear deflection as a share of the diagonal of its box, angular deflection in radians); an exporter gives
# 0.01 to 0.1 mm on a part of 100 mm (1e-4 to 1e-3 of the diagonal) and 0.1 to 0.5 rad.
QUALITIES = {"coarse": (5e-4, 0.5), "medium": (1e-4, 0.2), "fine": (2e-5, 0.1)}
# What the probe asks at a place, as `config.json`: chamfer 0.2 mm on the tangent chain and on the edge alone, fillet 1 mm; Press/Pull of 0.1 and 1 mm both ways.
CONFIG = {
    "input_dir": "", "output_dir": "", "show_progress": True, "time_limit_s": 1800, "chamfer_mm": [0.2], "fillet_mm": [1], "min_edge_mm": 2.0, "min_angle_deg": 20.0, "slow_s": 10,
    "op_budget_s": 240, "resume": None, "fillet_skip_after_chamfer_fail": True, "battery_v2": True, "chains_limit_s": 300, "survey": [], "battery": [], "battery_targets": 8,
    "battery_big_faces": 5000, "battery_targets_big": 2, "pull_mm": [0.1, -0.1, 1, -1], "targets_only": True, "edges_per_class": 0, "faces_per_class": 4, "survey_limit_s": 600,
    "max_reopens": 10,
}
REHEARSED = 6  # parts of the kit that the rehearsal of the probe runs (spread over it)
PER_TRIAL_S, PER_FILE_S = 0.285, 1.05  # seconds of Fusion for a test and for a file, from earlier runs of the probe (8445 tests in 73 files took 41 minutes)
FLOOR_AREA, FLOOR_EDGE = 4.0, 2.0  # mm2, mm: the probe's own smallest face and edge; a big part scales them with its diagonal (`scaled`)


def sha256_of(path):
    return models_db.sha256_file(path)


def part_name(identifier):
    """The file name of a part: its identifier with every run of characters that a file name or the probe's `NAME__ROLE` cannot have turned into `-`."""
    return re.sub(r"[^A-Za-z0-9.]+", "-", identifier).strip("-.")


def parse_programs(specs):
    """[(role, path)] of the `NAME=PATH` of `--program`: a role is lower case letters and digits, not `original`, unique; the program must be there."""
    found = []
    for spec in specs:
        role, sep, path = spec.partition("=")
        if not (sep and path and re.match(r"^[a-z][a-z0-9]*$", role)):
            raise SystemExit("--program %r: give NAME=PATH, NAME lower case letters and digits" % spec)
        if role == "original" or role in [r for r, _ in found]:
            raise SystemExit("--program %s: the name is taken (`original` is the CAD)" % role)
        if not (os.path.isfile(path) and os.access(path, os.X_OK)):
            raise SystemExit("--program %s: %s is not an executable file" % (role, path))
        found.append((role, os.path.abspath(path)))
    return found


def scaled(diagonal):
    """(smallest face in mm2, shortest edge in mm) to draw: the probe's floors, or a share of the diagonal where that is more (1e-4 of its square, 1e-2 of it)."""
    return max(FLOOR_AREA, 1e-4 * diagonal * diagonal), max(FLOOR_EDGE, 1e-2 * diagonal)


def extent(step):
    """The longest side of the box of a `fusion_classes.Step`, in mm."""
    box = Bnd_Box()
    BRepBndLib.Add_s(step.shape, box, False)
    return max(b - a for a, b in zip(box.CornerMin().Coord(), box.CornerMax().Coord()))


def tessellate(step, quality, path):
    """Writes the binary STL of a CAD part meshed at `quality`: its faces that lie on one surface merged first (a mesh has no edge between them), as `truth_bench.py` does."""
    maker = ShapeUpgrade_UnifySameDomain(step.shape, True, True, True)
    maker.Build()
    shape, box = maker.Shape(), Bnd_Box()
    BRepBndLib.Add_s(shape, box)
    linear, angular = QUALITIES[quality]
    BRepMesh_IncrementalMesh(shape, linear * math.dist(box.CornerMin().Coord(), box.CornerMax().Coord()), False, angular, False)  # not in parallel: the machine may be shared
    writer = StlAPI_Writer()
    writer.ASCIIMode = False
    if not writer.Write(shape, str(path)):
        raise ValueError("cannot write %s" % path)


def convert(program, mesh, step_path, unit, timeout):
    """Runs `program convert MESH -o STEP_PATH` (with the unit of the mesh when it is not mm): None if it worked, else why not."""
    command = [program, "convert", str(mesh), "-o", step_path, "--overwrite"] + (["--unit", unit] if unit != "mm" else [])
    try:
        done = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, universal_newlines=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        return "the program took more than %g s" % timeout
    except OSError as e:
        return "the program cannot be run: %s" % e
    if done.returncode or not os.path.isfile(step_path):
        return "the program ended with status %d: %s" % (done.returncode, " ".join(done.stdout.split())[-160:])
    return None


def spread(items, label, n, rng):
    """At most `n` of `items`, taken in turn from each `label` (in random order inside it), so that a cap cuts every label evenly."""
    pools = collections.defaultdict(list)
    for item in items:
        pools[label(item)].append(item)
    for pool in pools.values():
        rng.shuffle(pool)
    chosen = []
    while len(chosen) < n and any(pools.values()):
        for key in sorted(pools):
            if pools[key] and len(chosen) < n:
                chosen.append(pools[key].pop())
    return chosen


def face_at(step, point, kind):
    """The area of the face of `step` at `point` if it is of `kind` and the probe finds it there (the nearest face within `kt.ON` of the diagonal), else None."""
    j, distance = step.locate(point)
    return step.area(j) if j is not None and distance <= kt.ON * step.diagonal and step.kind(j) == kind else None


def edge_at(rows, boxes, diagonal, mid, shortest):
    """The row of the sharp edge nearest to `mid` within `kt.ON` of the diagonal that is `shortest` mm long or more, else None."""
    near = {n: d for n, d in kt.edges_at(rows, boxes, mid, kt.ON * diagonal).items() if rows[n]["sharp"] and rows[n]["length"] >= shortest}
    return rows[min(near, key=near.get)] if near else None


def choose(role, path, original, others, a):
    """({role: (face targets, edge targets)}, why not): the places of a part, drawn in turn from each class of face and each stratum of edge (`kit_targets.py`) of the
    file `path` of the first program (named `role`) that the CAD at `original` has at the same place too, half of `--max-places` for faces at most. `others` is
    {role: path}: those files get the same places where they have a face of the same kind or a sharp edge there."""
    orig = fcl.Step.read(original)
    min_area, min_edge = scaled(orig.diagonal)
    rows, nfaces = kt.classify_file(path, original, min_area, a.max_faces)
    if rows is None:
        return None, "%d faces in the file of %s, over --max-faces" % (nfaces, role)
    entries = kt.classify_edges(path, original, min_edge, a.max_faces)[0]
    rng = random.Random("%s:%d" % (os.path.basename(original), a.seed))  # a text seeds the same on every Python 3
    rows = [dict(r, orig_area=face_at(orig, r["point"], r["kind"])) for r in rows if r["kind"] in cs.KINDS]
    faces = spread([r for r in rows if r["orig_area"] is not None], lambda r: kt.bucket(r["class"]), a.max_places // 2, rng)
    edges = spread(entries, lambda e: e["stratum"], a.max_places - len(faces), rng)
    if not faces and not edges:
        return None, "no face or edge that the CAD has at the same place"
    why_f = ["%s @F%d: %s" % (kt.bucket(r["class"]), k, r["why"]) for k, r in enumerate(faces, 1)]
    why_e = ["%s @E%d: %s%s, the CAD has %s" % (e["stratum"], k, e["ours"]["kind"], " (chain of %d)" % e["pieces"] if e["pieces"] > 1 else "", e["original"]["kind"]) for k, e in enumerate(edges, 1)]
    out = {role: ([kt.face_entry(r, w) for r, w in zip(faces, why_f)], [dict(kt.edge_targets_of([e], "ours")[0], why=w) for e, w in zip(edges, why_e)]),
           "original": ([{"point_mm": list(r["point"]), "kind": r["kind"], "area_mm2": r["orig_area"], "why": w, "stratum": kt.bucket(r["class"])} for r, w in zip(faces, why_f)],
                        [dict(kt.edge_targets_of([e], "original")[0], why=w) for e, w in zip(edges, why_e)])}
    for other, other_path in others.items():
        step = fcl.Step.read(other_path)
        rws = kt.edge_rows(step)[0]
        boxes = kt.edge_boxes(rws)
        out[other] = ([], [])
        for r, w in zip(faces, why_f):
            area = face_at(step, r["point"], r["kind"])
            if area is not None:
                out[other][0].append({"point_mm": list(r["point"]), "kind": r["kind"], "area_mm2": area, "why": w, "stratum": kt.bucket(r["class"])})
        for e, w in zip(edges, why_e):
            row = edge_at(rws, boxes, step.diagonal, e["ours"]["mid"], 0.5 * min_edge)
            if row is not None:
                out[other][1].append(dict(kt.edge_entry(row, w), kind="any", stratum=e["stratum"]))
    return out, None


def trials_of(faces, edges, config):
    """The tests of the probe on a file with these places: each edge the chamfer of each size on its tangent chain and on its own, and the fillets; each face the pulls."""
    return edges * (2 * len(config["chamfer_mm"]) + len(config["fillet_mm"])) + faces * len(config["pull_mm"])


def write_json(path, data):
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        json.dump(data, f, indent=1)
        f.write("\n")


def make_part(e, name, programs, out, work, config, a):
    """(part for the manifest, why not): writes the files of one part to `out`."""
    try:
        cad = fcl.Step.read(str(e.path))
    except ValueError as ex:
        return None, "OpenCASCADE cannot read it: %s" % ex
    if not cad.faces:
        return None, "the file has no face"
    if extent(cad) > a.max_extent_mm:
        return None, "%.0f mm long, over --max-extent-mm" % extent(cad)
    if e.mesh:
        mesh, unit, source = str(e.mesh), e.unit, "database"
    else:
        mesh, unit, source = os.path.join(work, name + ".stl"), "mm", "CAD meshed at " + a.mesh_quality
        tessellate(cad, a.mesh_quality, mesh)
    made = {role: os.path.join(work, "%s__%s.step" % (name, role)) for role, _ in programs}
    for role, program in programs:
        failed = convert(program, mesh, made[role], unit, a.timeout)
        if failed:
            return None, "%s: %s" % (role, failed)
    role, others = programs[0][0], {r: made[r] for r, _ in programs[1:]}
    try:
        targets, why = choose(role, made[role], str(e.path), others, a)
    except ValueError as ex:  # a file of a program that OpenCASCADE cannot read
        return None, str(ex)
    if targets is None:
        return None, why
    part = {"part": name, "id": e.id, "mesh": source, "unit": unit, "files": {}}
    for r, path in [("original", str(e.path))] + sorted(made.items(), key=lambda kv: [x for x, _ in programs].index(kv[0])):
        step_name, faces, edges = "%s__%s.step" % (name, r), targets[r][0], targets[r][1]
        with open(path, "rb") as src, open(os.path.join(out, step_name), "wb") as dst:
            dst.write(src.read())
        json_path = os.path.join("targets", "%s__%s.json" % (name, r))
        kt.write(os.path.join(out, json_path), step_name, faces, edges)
        part["files"][r] = {"file": step_name, "sha256": sha256_of(os.path.join(out, step_name)), "size": os.path.getsize(os.path.join(out, step_name)), "targets": json_path.replace(os.sep, "/"),
                            "targets_sha256": sha256_of(os.path.join(out, json_path)), "faces": len(faces), "edges": len(edges), "trials": trials_of(len(faces), len(edges), config)}
    return part, None


def check(out, manifest, a):
    """(problems, warnings, tests planned by the rehearsal): the checks of the finished kit."""
    problems, warnings = [], []
    files = [f for p in manifest["parts"] for f in p["files"].values()]
    if not files:
        return ["the kit has no file: every part was left out"], warnings, None
    mb = sum(f["size"] for f in files) / 1e6
    if mb > a.max_mb:
        problems.append("the kit is %.1f MB, over --max-mb %g: leave parts out (--exclude, --max-extent-mm, --max-places)" % (mb, a.max_mb))
    for p in manifest["parts"]:
        if set(p["files"]) != {"original"} | set(manifest["programs"]):
            problems.append("%s misses a file of its roles" % p["part"])
    for f in files:
        try:
            step = fcl.Step.read(os.path.join(out, f["file"]))
        except ValueError as ex:
            problems.append(str(ex))
            continue
        if not step.faces:
            problems.append("%s has no face" % f["file"])
        elif not BRepCheck_Analyzer(step.shape).IsValid():
            warnings.append("%s is not a valid shape for OpenCASCADE (BRepCheck)" % f["file"])
        problems += ["%s: %s" % (f["targets"], n) for n in pl.load_targets(os.path.join(out, f["targets"]))[1]]
    if kt.check_edges(argparse.Namespace(kit=out, steps=None, role=next(iter(manifest["programs"])))):
        problems.append("some edge targets are not on the edge they say (the lines above)")
    problems += pl.load_config(os.path.join(out, "config.json"))[1]
    sample = [p for k, p in enumerate(manifest["parts"]) if k % -(-len(manifest["parts"]) // REHEARSED) == 0]  # parts spread over the kit: the probe rewrites its report after every file, so a big kit is slow
    expected = sum(f["trials"] for p in sample for f in p["files"].values())
    with tempfile.TemporaryDirectory(prefix="solidify-rehearsal-") as tmp:
        done = subprocess.run([sys.executable, os.path.join(HERE, "fake_run.py"), out, os.path.join(tmp, "run"), "--only", ",".join(p["part"] + "__" for p in sample)], stdout=subprocess.PIPE,
                              stderr=subprocess.STDOUT, universal_newlines=True)
    found = re.search(r"^(\d+) models, (\d+) tests, (\d+) warnings", done.stdout, re.M)
    planned = int(found.group(2)) if found else None
    if done.returncode or not found or int(found.group(3)):
        problems.append("the rehearsal of the probe did not run clean: " + " ".join(done.stdout.split())[-300:])
    elif planned != expected:
        problems.append("the rehearsal planned %d tests for %d parts, the manifest says %d" % (planned, len(sample), expected))
    return problems, warnings, planned


def kit_md(manifest, config, mb, minutes):
    """The text of `KIT.md`."""
    files = [f for p in manifest["parts"] for f in p["files"].values()]
    trials = sum(f["trials"] for f in files)
    lines = ["# Kit for the Fusion probe", "",
             "**%d STEP files of %d parts, %d tests, %.1f MB.** Built by `scripts/kit/build_kit.py` for the probe %s. In Fusion, if it does not block, it takes about **%d minutes** "
             "(%d to %d); each block of Fusion adds 2 to 9 minutes." % (len(files), len(manifest["parts"]), trials, mb, manifest["probe_version"], minutes[0], minutes[1], minutes[2]), "",
             "## What it is", "",
             "For each part `NAME`: `NAME__original.step` (the CAD) and `NAME__ROLE.step`, the file that a program writes from the mesh of the part, for each program below. "
             "`targets/NAME__*.json` lists the faces and edges to try, the SAME places in every file of the part, and `config.json` what to try on them (chamfer 0.2 mm on the "
             "tangent chain and on the edge alone and fillet 1 mm on each edge; Press/Pull of 0.1 and 1 mm, both ways, on each face). The question: where does an operation fail "
             "on the file of a program and work on the CAD at the same place? Read it with `scripts/fusion_pairs.py`.", "",
             "| role | program file | sha256 |", "|---|---|---|"]
    lines += ["| `%s` | `%s` | `%s` |" % (r, p["program"], p["sha256"]) for r, p in manifest["programs"].items()]
    lines += ["", "## How to run it", "",
              "1. Copy this folder and the folder `scripts/fusion/SolidifyProbe` of the repository to the PC that has Fusion.",
              "2. Empty the output folder of the probe (`~/SolidifyProbe`, on Windows `C:\\Users\\<you>\\SolidifyProbe\\`). If the script asks to resume an interrupted run and you did not expect one, answer No.",
              "3. In Fusion: **Utilities > Scripts and Add-Ins > Scripts > + > add existing**, the folder `SolidifyProbe`, then Run. When it asks for a folder, choose THIS folder. "
              "The version of the script (%s) is at the top of `fusion_report.md`; the notice that the `config.json` of the folder is used instead of the script's is normal." % manifest["probe_version"],
              "4. Switch off sleep and the screen lock and do not use Fusion until the window with the summary appears. Files run in alphabetical order. Cancel is safe: the report of what was done is saved.",
              "5. If the text of the progress window changes, even slowly, Fusion is not blocked: wait. If it has not changed for 10 minutes and Fusion does not answer, close Fusion, open it, "
              "run the script again with the same folders and answer Yes to the question about the interrupted run: it goes on where it stopped.", "",
              "Do not touch `config.json`, `targets/` and the file names; do not open or save the STEP files in Fusion (their bytes are the control); do no other work in Fusion while it runs.", "",
              "## What to read", "",
              "From the output folder: `fusion_report.md` (to read), `fusion_report.json` and `fusion_progress.jsonl`. `python3 scripts/fusion_pairs.py fusion_report.json --targets KIT/targets` "
              "pairs the tests of each program with the CAD's by place; `scripts/fusion_survey.py` and `scripts/fusion_compare.py` read the rest of the report.", "",
              "## Parts", "", "| part | mesh | " + " | ".join("%s: faces, edges" % r for r in ["original"] + list(manifest["programs"])) + " | tests | size |",
              "|---|---|" + "---|" * (len(manifest["programs"]) + 3)]
    for p in manifest["parts"]:
        lines.append("| `%s` | %s | %s | %d | %.1f MB |" % (p["part"], p["mesh"], " | ".join("%d, %d" % (f["faces"], f["edges"]) for f in p["files"].values()), sum(f["trials"] for f in p["files"].values()),
                                                         sum(f["size"] for f in p["files"].values()) / 1e6))
    if manifest["left_out"]:
        lines += ["", "## Left out", "", "| part | why |", "|---|---|"] + ["| `%s` | %s |" % (x["id"], x["reason"]) for x in manifest["left_out"]]
    lines += ["", "## Checked before (none of it is Fusion)", "",
              "Every STEP file is read by OpenCASCADE and has faces; every part has all its files; every edge target is on an edge of its file; the probe accepts `config.json` and the targets; "
              "a rehearsal of the probe against the stand-in for Fusion, on up to six parts spread over the kit, plans the tests of the manifest. `manifest.json` has the sha256 of every file.", ""]
    return "\n".join(lines)


def write_zip(out):
    """`OUT.zip` with the files of the kit in sorted order and a fixed date, so that the same kit is the same file."""
    with zipfile.ZipFile(out.rstrip(os.sep) + ".zip", "w", zipfile.ZIP_DEFLATED) as z:
        for root, _, names in sorted(os.walk(out)):
            for n in sorted(names):
                path = os.path.join(root, n)
                info = zipfile.ZipInfo(os.path.join(os.path.basename(out), os.path.relpath(path, out)).replace(os.sep, "/"), (1980, 1, 1, 0, 0, 0))
                info.compress_type, info.external_attr = zipfile.ZIP_DEFLATED, 0o644 << 16
                with open(path, "rb") as f:
                    z.writestr(info, f.read())


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    models_db.add_arguments(ap)
    ap.add_argument("--out", required=True, help="the new folder of the kit")
    ap.add_argument("--program", action="append", default=[], metavar="NAME=PATH", help="a program to try; the first one's faces decide the places; repeat it for the program of before")
    ap.add_argument("--parts", nargs="+", metavar="GLOB", help="only the parts whose identifier (or its last part) matches")
    ap.add_argument("--exclude", nargs="+", default=[], metavar="GLOB", help="leave out the parts whose identifier (or its last part) matches")
    ap.add_argument("--set", choices=("dev", "test"), help="only the parts of this half of the database")
    ap.add_argument("--mesh-quality", choices=sorted(QUALITIES), default="medium", help="the mesh of a part that has none (default medium)")
    ap.add_argument("--max-places", type=int, default=60, help="the most places for a part, half of them faces at most (default 60)")
    ap.add_argument("--max-mb", type=float, default=190, help="the most the kit may weigh (default 190)")
    ap.add_argument("--max-extent-mm", type=float, default=250, help="a part with a side longer than this is left out (default 250)")
    ap.add_argument("--max-faces", type=int, default=15000, help="a part whose file of the first program has more faces is left out (default 15000)")
    ap.add_argument("--seed", type=int, default=1, help="the seed of the draw of the places (default 1)")
    ap.add_argument("--timeout", type=float, default=900, help="seconds a program may take for a part (default 900)")
    ap.add_argument("--zip", action="store_true", help="also write OUT.zip")
    a = ap.parse_args(argv)
    if not a.program:
        ap.error("give at least one --program NAME=PATH")
    programs = parse_programs(a.program)
    if not fcl.HAVE_OCC:
        sys.exit("build_kit.py needs OpenCASCADE and numpy: venv/bin/pip install cadquery-ocp numpy (doc/building.md)")
    if os.path.exists(a.out) and os.listdir(a.out):
        sys.exit("%s exists and is not empty: give a new folder" % a.out)
    root, found = models_db.load(a.models, a.refresh)
    match = lambda e, globs: any(fnmatch.fnmatchcase(e.id, g) or fnmatch.fnmatchcase(e.id.rsplit("/", 1)[-1], g) for g in globs)  # noqa: E731
    entries = [e for e in models_db.select(found, a.parts, "cad", a.set) if not match(e, a.exclude)]
    if not entries:
        sys.exit("no CAD part (.step) of %s matches" % root)
    names = collections.Counter(part_name(e.id) for e in entries)
    if any(c > 1 for c in names.values()):
        sys.exit("these parts get the same file name, rename one: " + ", ".join(n for n, c in sorted(names.items()) if c > 1))
    out = os.path.abspath(a.out)
    os.makedirs(os.path.join(out, "targets"), exist_ok=True)
    config = dict(CONFIG, _note="Kit of %s: the CAD (`__original`) and what each program writes from the mesh of the part, at the same places." % ", ".join(r for r, _ in programs), files={})
    manifest = {"format": "solidify-kit", "version": 1, "probe_version": pl.SCRIPT_VERSION, "programs": {r: {"program": os.path.basename(p), "sha256": sha256_of(p)} for r, p in programs},
                "parts": [], "left_out": []}
    with tempfile.TemporaryDirectory(prefix="solidify-kit-") as work:
        for e in entries:
            part, why = make_part(e, part_name(e.id), programs, out, work, config, a)
            if part:
                manifest["parts"].append(part)
            else:
                manifest["left_out"].append({"id": e.id, "reason": why})
                print("left out %s: %s" % (e.id, why))
    write_json(os.path.join(out, "config.json"), config)
    problems, warnings, planned = check(out, manifest, a)
    files = [f for p in manifest["parts"] for f in p["files"].values()]
    trials, mb = sum(f["trials"] for f in files), sum(f["size"] for f in files) / 1e6
    seconds = PER_TRIAL_S * trials + PER_FILE_S * len(files)
    minutes = [round(x / 60) for x in (seconds, 0.8 * seconds, 1.25 * seconds)]  # the estimate and a range of a fifth either way
    manifest["totals"] = {"parts": len(manifest["parts"]), "files": len(files), "trials": trials, "size_mb": round(mb, 1), "estimate_min": minutes[0]}
    manifest["config.json"] = {"sha256": sha256_of(os.path.join(out, "config.json"))}
    write_json(os.path.join(out, "manifest.json"), manifest)
    with open(os.path.join(out, "KIT.md"), "w", encoding="utf-8", newline="\n") as f:
        f.write(kit_md(manifest, config, mb, minutes))
    if a.zip:
        write_zip(out)
    for w in warnings:
        print("warning:", w)
    for p in problems:
        print("PROBLEM:", p)
    print("kit %s: %d parts, %d files, %d tests, %.1f MB, about %d min in Fusion; %d left out; %s" % (out, len(manifest["parts"]), len(files), trials, mb, minutes[0], len(manifest["left_out"]),
                                                                                                       "%d problems" % len(problems) if problems else "checks passed"))
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
