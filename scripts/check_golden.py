#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""The golden rule of the recognition: no real model gets worse. Measures the models of `samples/real-world/` with
`solidify convert` (the default mode, one model at a time) and says what got worse than an earlier run.

Per model: faces by kind (the face report), the triangles of the `leftover` faces (loose) and the share of the
triangles in real faces (not loose, not a planar face of two triangles), the bytes of the STEP, the seconds of the
conversion (noise on a shared machine, never judged), the deviation of the vertices (largest, 99th percentile), the
uncertainty that the STEP declares (mm), and the verdict of OpenCASCADE: `verify_step.py` (a valid shape with the
volume, area and box of the STL; the model C must be 3 solids and 1 void, the model B 4 and 1; the 3MF is turned into an
STL here). For model G, model D and model F also the count of clean edges of `probe_edit.py --clean` (information:
how many of the edges one would chamfer have a short chain and no triangle along it; it never makes a run worse).

Usage (the stdlib only, but run it with the interpreter that has `cadquery-ocp`, see `doc/building.md`; the big
models are slow, so on a shared machine put the team's `heavy` wrapper in front):

    venv/bin/python scripts/check_golden.py --bin target/release/solidify --out now.json
    venv/bin/python scripts/check_golden.py --only model-g,model-d,model-f,model-c --compare baseline.json     # the quick loop
    venv/bin/python scripts/check_golden.py --nurbs --out nurbs.json                              # the opt-in path
    venv/bin/python scripts/check_golden.py FILE.stl ...                                          # other models

`--nurbs` measures the opt-in path (`solidify convert --nurbs`, off by default): the converter takes no `--report`
with it, so the faces by kind, the loose triangles and the deviation are read from its output ("Wrote ...: N faces
(...)", "Deviation: ..."); the share of recognised triangles and the planar pairs are not known then. It writes and
compares a file of its own (a baseline of `--nurbs`, never the default one: the modes must match) and, with no
`--only` and no model, runs model G, model D, model F and model C. A check that OpenCASCADE already failed in the file given to
`--compare` is printed as `known` and does not make the run worse; a new failure does.

`--only` takes parts of the file names (case does not matter); `--compare` prints `WORSE model: what` for a model
whose faces, STEP bytes, largest deviation, declared uncertainty or loose triangles grew, whose recognised share fell
or that OpenCASCADE rejects, and exits 1; models that are not in the earlier file are not compared. `--no-clean`
skips the clean-edge count (minutes for model D). `--keep DIR` keeps the STEP files under 20 MB. `--txt FILE`
also writes the table. The JSON (`"format": "solidify-baseline"`) is the baseline: keep it outside the repository.
Python 3.6 or later.
"""
import argparse
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from real_world_report import KINDS, refusal_reason, repo_root, run  # noqa: E402

# solids and voids that the STEP must hold (verify_step.py --solids and --voids)
EXPECT = {"model-c.stl": (3, 1), "model-b.3mf": (4, 1)}
CLEAN = ("model-g.stl", "model-d.stl", "model-f.stl")  # the models of the clean-edge count
WROTE = re.compile(r"^Wrote .*?: .*?, (\d+) faces(?: \((.*?)\))?, \d+ edges", re.M)
READ = re.compile(r"^Read .*?: (\d+) triangles", re.M)
DEVIATION = re.compile(r"^Deviation: (\S+) mm at most, (\S+) mm on average", re.M)
OUTPUT_KINDS = {"planar": "plane", "cylindrical": "cylinder", "conical": "cone", "toroidal": "torus", "spherical": "sphere",
                "free-form": "free-form", "B-spline": "bspline"}  # the words of the "Wrote" line
NURBS_ONLY = "model-g,model-d,model-f,model-c"
UNCERTAINTY = re.compile(rb"UNCERTAINTY_MEASURE_WITH_UNIT\(LENGTH_MEASURE\(([^)]*)\)")


def three_mf_to_stl(path, out):
    """Writes the mesh of a 3MF as a binary STL: one mesh object, moved by the translation of its component and
    its build item (what the model B has). shortcut: no rotation and a single object; upgrade when another 3MF enters."""
    text = zipfile.ZipFile(path).read("3D/3dmodel.model").decode()
    vertices = [tuple(map(float, m)) for m in re.findall(r'<vertex x="([^"]+)" y="([^"]+)" z="([^"]+)"', text)]
    triangles = [tuple(map(int, m)) for m in re.findall(r'<triangle v1="(\d+)" v2="(\d+)" v3="(\d+)"', text)]
    move = [0.0, 0.0, 0.0]
    for transform in re.findall(r'<(?:component|item)[^>]*transform="([^"]+)"', text):
        for i, x in enumerate(transform.split()[9:12]):
            move[i] += float(x)
    vertices = [(x + move[0], y + move[1], z + move[2]) for x, y, z in vertices]
    with open(out, "wb") as f:
        f.write(b"3mf".ljust(80, b"\0") + struct.pack("<I", len(triangles)))
        for a, b, c in triangles:
            f.write(struct.pack("<12fH", 0, 0, 0, *(vertices[a] + vertices[b] + vertices[c] + (0,))))


def select_models(folder, only):
    """The model files of a folder, or those whose name holds one of the comma-separated parts of `only`."""
    names = sorted(n for n in os.listdir(folder) if n.lower().endswith((".stl", ".3mf")))
    if only:
        wanted = [w.strip().lower() for w in only.split(",") if w.strip()]
        for w in wanted:
            if not any(w in n.lower() for n in names):
                raise SystemExit("--only %s: no model of %s has that in its name (%s)" % (w, folder, ", ".join(names)))
        names = [n for n in names if any(w in n.lower() for w in wanted)]
    return [os.path.join(folder, n) for n in names]


def execute(cmd, timeout):
    p = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, universal_newlines=True, timeout=timeout)
    return p.returncode, p.stdout


def verify(a, stl, step, solids, voids):
    code, out = execute([a.python, a.verify, stl, step, "--solids", str(solids), "--voids", str(voids)], 3600)
    return {"verify_ok": code == 0, "valid_shape": "[ok] valid shape" in out, "failed": re.findall(r"\[FAIL\] ([^:]+):", out),
            "summary": next((l.split(": ", 1)[1] for l in out.splitlines() if "solid(s)" in l), ""),
            "checks": {m.group(2): m.group(1) + ": " + m.group(3) for m in re.finditer(r"^  \[(ok|FAIL)\] ([^:]+): (.*)$", out, re.M)}}


def clean_edges(a, step, work):
    """The summary of `probe_edit.py --clean` of a STEP file (without the list of the edges)."""
    path = os.path.join(work, "clean.json")
    execute([a.python, os.path.join(HERE, "probe_edit.py"), step, "--clean", "--json", path], 3600)
    if not os.path.exists(path):
        return None
    with open(path) as f:
        return json.load(f)["summary"]


def read_report(entry, path):
    with open(path) as f:
        data = json.load(f)
    totals, faces = data["totals"], data["faces"]
    entry["triangles"], entry["faces"] = data["model"]["triangles"], totals["faces"]
    for kind in KINDS:
        entry[kind] = totals["kinds"][kind]["faces"]
    entry["leftover_triangles"] = totals["kinds"]["leftover"]["triangles"]
    entry["pairs"] = sum(1 for f in faces if f["kind"] == "plane" and f["triangles"] == 2)
    real = sum(f["triangles"] for f in faces if f["kind"] != "leftover" and not (f["kind"] == "plane" and f["triangles"] <= 2))
    entry["loose_pct"] = round(100.0 * entry["leftover_triangles"] / entry["triangles"], 2)
    entry["recognised_pct"] = round(100.0 * real / entry["triangles"], 2)
    deviation = data["deviation"]
    entry["deviation_max"], entry["deviation_p99"], entry["deviation_mean"] = deviation["max"], deviation["p99"], deviation["mean"]


def read_nurbs_output(entry, text):
    """The numbers of a `--nurbs` conversion, which has no face report, from what the converter prints. The faces that
    the "Wrote" line does not name are single triangles (as in the report: one triangle each); the share of recognised
    triangles, the planar pairs and the 99th percentile are not known (None)."""
    triangles, wrote, deviation = READ.search(text), WROTE.search(text), DEVIATION.search(text)
    if not (triangles and wrote and deviation):
        raise SystemExit("cannot read the faces and the deviation from the output of the converter:\n" + text[-600:])
    entry["triangles"], entry["faces"] = int(triangles.group(1)), int(wrote.group(1))
    named = {}
    for part in (wrote.group(2) or "").split(", "):
        if part:
            count, word = part.split(" ", 1)
            named[OUTPUT_KINDS[word]] = int(count)
    for kind in KINDS:
        entry[kind] = named.get(kind, 0)
    entry["bspline"] = named.get("bspline", 0)
    entry["leftover"] = entry["faces"] - sum(named.values())
    entry["leftover_triangles"] = entry["leftover"]
    entry["pairs"] = entry["recognised_pct"] = entry["deviation_p99"] = None
    entry["loose_pct"] = round(100.0 * entry["leftover_triangles"] / entry["triangles"], 2)
    entry["deviation_max"], entry["deviation_mean"] = float(deviation.group(1)), float(deviation.group(2))


def measure(a, model):
    name = os.path.basename(model)
    entry = {"model": name, "mode": "nurbs" if a.nurbs else "default", "input_bytes": os.path.getsize(model)}
    work = tempfile.mkdtemp(prefix="solidify-golden-")
    try:
        step, report = os.path.join(work, "r.step"), os.path.join(work, "r.json")
        command = [a.bin, "convert", model, "-o", step, "--overwrite"] + (["--nurbs"] if a.nurbs else ["--report", report])
        code, seconds, _, text = run(command, work)
        entry["seconds"] = round(seconds, 2)  # no RSS: ru_maxrss of a forked child inherits the parent's
        if code != 0 or not os.path.exists(step):
            entry.update(status="refused", reason=refusal_reason(text))
            return entry
        entry["status"] = "ok"
        if a.nurbs:
            read_nurbs_output(entry, text)
        else:
            read_report(entry, report)
        entry["step_bytes"] = os.path.getsize(step)
        with open(step, "rb") as f:
            found = UNCERTAINTY.search(f.read(4096))  # the context entities are at the head of the DATA section
        entry["uncertainty"] = float(found.group(1)) if found else None
        stl = model
        if model.lower().endswith(".3mf"):
            stl = os.path.join(work, "m.stl")
            three_mf_to_stl(model, stl)
        entry["occ"] = verify(a, stl, step, *EXPECT.get(name, (1, 0)))
        if name in CLEAN and not a.no_clean:
            entry["clean_edges"] = clean_edges(a, step, work)
        if a.keep and entry["step_bytes"] < 20 << 20:
            os.makedirs(a.keep, exist_ok=True)
            shutil.copy(step, os.path.join(a.keep, os.path.splitext(name)[0] + ".step"))
    finally:
        shutil.rmtree(work, ignore_errors=True)
    return entry


def occ_failed(entry):
    """The checks of verify_step.py that failed in an entry (empty when it passed)."""
    occ = entry["occ"]
    return set() if occ["verify_ok"] else set(occ["failed"] or ["not valid"])


def worse(new, old):
    """What got worse in `new` than in `old` (the entries of one model). A check that failed in `old` already is
    not here (see `known`)."""
    if old.get("status") != "ok":
        return []
    if new.get("status") != "ok":
        return ["REFUSED: " + new.get("reason", "")]
    found = ["%s %s -> %s" % (k, old[k], new[k]) for k in ("faces", "step_bytes", "deviation_max", "uncertainty", "leftover_triangles")
             if new[k] is not None and old[k] is not None and new[k] > old[k] * (1 + 1e-9)]
    if None not in (new["recognised_pct"], old["recognised_pct"]) and new["recognised_pct"] < old["recognised_pct"] - 1e-9:
        found.append("recognised_pct %s -> %s" % (old["recognised_pct"], new["recognised_pct"]))
    fresh = sorted(occ_failed(new) - occ_failed(old))
    if fresh:
        found.append("occ: " + ", ".join(fresh))
    return found


def known(new, old):
    """The checks of OpenCASCADE that fail in `new` and failed in `old` too: not new, so not worse."""
    return sorted(occ_failed(new) & occ_failed(old)) if old.get("status") == "ok" and new.get("status") == "ok" else []


def clean_note(new, old):
    """' (clean edges 36.4% -> 40.0%)' for the information line, or ''."""
    a, b = (old or {}).get("clean_edges"), new.get("clean_edges")
    return "" if not a or not b else "  (clean edges %s%% of %s -> %s%% of %s)" % (a["pct"], a["candidates"], b["pct"], b["candidates"])


def table(rows):
    head = "model faces plane cyl cone torus sph free bspl left pairs loose% recog% STEPbytes dev_max dev_p99 uncert s occ clean%".split()
    lines = [head]
    for r in rows:
        if r["status"] != "ok":
            lines.append([r["model"], "REFUSED " + r["reason"]])
            continue
        clean = r.get("clean_edges")
        number = lambda key, form: "-" if r.get(key) is None else form % r[key]  # noqa: E731  (`--nurbs` has no pairs, recog%, p99)
        lines.append([r["model"], r["faces"], r["plane"], r["cylinder"], r["cone"], r["torus"], r["sphere"], r["free-form"],
                      number("bspline", "%d"), r["leftover"], number("pairs", "%d"), r["loose_pct"], number("recognised_pct", "%s"),
                      r["step_bytes"], "%.2e" % r["deviation_max"], number("deviation_p99", "%.2e"), "%.2e" % r["uncertainty"],
                      r["seconds"], "PASS" if r["occ"]["verify_ok"] else "FAIL " + ",".join(r["occ"]["failed"]),
                      "-" if not clean else "%s(%d/%d)" % (clean["pct"], clean["clean"], clean["candidates"])])
    widths = [max(len(str(l[i])) for l in lines if len(l) > i) for i in range(len(head))]
    return "\n".join("  ".join(str(c).ljust(widths[i]) if i == 0 else str(c).rjust(widths[i]) for i, c in enumerate(l)) for l in lines)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("models", nargs="*", help="files to measure (default: samples/real-world)")
    ap.add_argument("--bin", default=os.environ.get("SOLIDIFY") or os.path.join(repo_root(), "target", "release", "solidify"))
    ap.add_argument("--only", metavar="NAMES", help="comma-separated parts of the names of the models of samples/real-world")
    ap.add_argument("--out", default="golden.json", help="the JSON written (default golden.json)")
    ap.add_argument("--txt", metavar="FILE", help="also write the table here")
    ap.add_argument("--compare", metavar="JSON", help="an earlier --out file: say what got worse, exit 1 if anything did")
    ap.add_argument("--keep", metavar="DIR", help="keep the STEP files under 20 MB there")
    ap.add_argument("--nurbs", action="store_true", help="the opt-in path (solidify convert --nurbs); its own baseline; default --only %s" % NURBS_ONLY)
    ap.add_argument("--no-clean", action="store_true", help="skip the clean-edge count")
    ap.add_argument("--python", default=sys.executable, help="the interpreter with cadquery-ocp for verify_step.py and probe_edit.py")
    ap.add_argument("--verify", default=os.path.join(HERE, "verify_step.py"))
    a = ap.parse_args()
    if not os.path.isfile(a.bin):
        sys.exit("no solidify binary at %s: build it or pass --bin" % a.bin)
    if a.nurbs and not a.only and not a.models:
        a.only = NURBS_ONLY
    models = [os.path.abspath(m) for m in a.models] or select_models(os.path.join(repo_root(), "samples", "real-world"), a.only)
    rows = []
    for model in models:
        rows.append(measure(a, model))
        sys.stderr.write("  measured %s\n" % rows[-1]["model"])
        sys.stderr.flush()
    with open(a.out, "w") as f:
        json.dump({"format": "solidify-baseline", "version": 1, "binary": os.path.abspath(a.bin),
                   "units": "mm; seconds are indicative (shared server)", "models": rows}, f, indent=1)
        f.write("\n")
    text = table(rows)
    print(text)
    if a.txt:
        with open(a.txt, "w") as f:
            f.write(text + "\n")
    if a.compare:
        with open(a.compare) as f:
            old = {r["model"]: r for r in json.load(f)["models"]}
        mode = "nurbs" if a.nurbs else "default"
        if {r.get("mode", "default") for r in old.values()} != {mode}:
            sys.exit("%s is not a baseline of the %s mode: compare a run with its own kind" % (a.compare, mode))
        bad = {r["model"]: worse(r, old[r["model"]]) for r in rows if r["model"] in old}
        for r in rows:
            if r["model"] in bad:
                if bad[r["model"]]:
                    print("WORSE " + r["model"] + ": " + "; ".join(bad[r["model"]]))
                else:
                    print("ok    " + r["model"] + clean_note(r, old[r["model"]]))
                if known(r, old[r["model"]]):
                    print("known " + r["model"] + ": occ " + ", ".join(known(r, old[r["model"]])) + " (already failing in " + os.path.basename(a.compare) + ")")
        sys.exit(1 if any(bad.values()) else 0)


if __name__ == "__main__":
    main()
