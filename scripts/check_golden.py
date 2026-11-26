#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""The golden rule of the recognition. Measures the models of `samples/real-world/` with `solidify convert` (the default
mode, one model at a time) and says what got worse than an earlier run, by the rule of 2026-11-23 (see `--compare`).

Per model: faces by kind (the face report), the triangles of the `leftover` faces (loose) and the share of the
triangles in real faces (not loose, not a planar face of two triangles), the bytes of the STEP, the seconds of the
conversion (noise on a shared machine, never judged), the deviation of the vertices (largest, 99th percentile), the
uncertainty that the STEP declares (mm), and the verdict of OpenCASCADE: `verify_step.py` (a valid shape with the
volume, area and box of the STL; the model C must be 3 solids and 1 void, the model B 4 and 1; the 3MF is turned into an
STL here) and `check_fidelity.py` (the STEP against the mesh between the vertices too, naming the face to blame). For model G, model D and model F also the count of clean edges of `probe_edit.py --clean` (information:
how many of the edges one would chamfer have a short chain and no triangle along it; it never makes a run worse).

Usage (the stdlib only, but run it with the interpreter that has `cadquery-ocp`, see `doc/building.md`; the big
models are slow, so on a shared machine put the team's `heavy` wrapper in front):

    venv/bin/python scripts/check_golden.py --bin target/release/solidify --out now.json
    venv/bin/python scripts/check_golden.py --only model-g,model-d,model-f,model-c --compare baseline.json     # the quick loop
    venv/bin/python scripts/check_golden.py --nurbs --out nurbs.json                              # the opt-in path
    venv/bin/python scripts/check_golden.py FILE.stl ...                                          # other models
    venv/bin/python scripts/check_golden.py --corpus DIR --jobs 4                                 # four models at a time

`check_fidelity.py` is one more check of a row: in the default mode a failure that the earlier file did not have is WORSE (one
it had: `known`; a file made without it has none, so it fails as new there); with `--nurbs` it only informs (the table says the
worst ratio: it is not yet a judge of B-spline faces) and, only there, a failure of `verify_step.py` in the bounding box alone
is excused when it passes. It costs minutes and gigabytes on a big model (model E 6 min and 5 GB, model A 15 min and 11 GB, the
dev corpus about 25 min more): `--no-fidelity` skips it.

Every row also carries `exactness` (`check_exactness.py`, INFORMATION: the share of the corners more than a micron off the
surfaces around them, the largest angle at a joint of tangent edges and how many faces that are tangent in the design have
normals more than 1e-5 degrees apart along their edge, the column `off%/joint/tan`): it is never in `--compare` and never
makes a run worse; `--no-exactness` skips it.

`--nurbs` measures the opt-in path (`solidify convert --nurbs`, off by default): the converter takes no `--report`
with it, so the faces by kind, the loose triangles and the deviation are read from its output ("Wrote ...: N faces
(...)", "Deviation: ..."); the share of recognised triangles and the planar pairs are not known then. It writes and
compares a file of its own (a baseline of `--nurbs`, never the default one: the modes must match) and, with no
`--only` and no model, runs model G, model D, model F and model C. A check that OpenCASCADE already failed in the file given to
`--compare` is printed as `known` and does not make the run worse; a new failure does.

`--corpus FOLDER` measures the real models of `scripts/corpus.json` (STL files of the public mesh data set, which
`scripts/fetch_corpus.py` puts in a folder outside the repository; `--corpus-list FILE` reads another list) in the
default mode or, with `--nurbs`, in that one, with a baseline of its own (a corpus file is not compared with one of
the real-world models). Every model of the list is in one half, `dev` or `test`, and `--set dev|test|all` (default
`dev`) takes the half: the people who work on the recognition measure `dev`, `test` is for the merge, to see whether a
gain holds beyond the models one worked on. A baseline holds the whole corpus (`--set all`) and `--compare` looks only
at the models of the run. One model never stops the rest: a refusal, a crash, a conversion or a check that takes more
than `--timeout` seconds (default 600) is a row (`REFUSED`, `ERROR`, `TIMEOUT`), and the numbers are those of the other
models. The kind of each model (mechanical, organic, prismatic, thin, defective) and its half are in its row. The
clean-edge count is made, for the circles and arcs only, for the models that have a curved face (it is one fork of
OpenCASCADE per edge chain: the whole count is a minute on a model with 500 edges to chamfer).

`--jobs N` measures N models at a time (default 1: one after the other, as before): each in a folder of its own, the rows in
the order of the models whatever the order they end in, the same numbers. The checks of a big model need a lot of memory (the peak is
about 0.5 GB plus 120 times the size of the STEP file: 1 GB for a part of 5,000 faces, 5.5 GB for the model E, 11 GB for the model A),
so a model waits for its checks until the ones that are running leave `--memory-gb` (16) free, and a model that alone needs more
than that runs alone. The conversions are not held back: put the team's `heavy` wrapper in front, which decides how many cores.

The checks of a STEP file (`verify_step.py`, `check_fidelity.py`, `check_exactness.py` and the clean-edge count of `probe_edit.py`) run
from one process, `check_step.py`, that reads the file once (a third to a half of what the four cost together on a big one) and runs each
as a child of its own, as the script would run alone: the same numbers, the same time limits, a crash ends one child. A script of
another place (`--verify`, `--fidelity`, `--exactness`) is run alone, as it always was.

`--only` takes parts of the file names (case does not matter). `--compare` judges a run against an earlier `--out` file and
exits 1 on a `WORSE` line; models that are not in the earlier file are not compared. The rule: (a) validity is strict:
a check of OpenCASCADE that fails now and did not in the earlier file is WORSE (one that failed already is `known`);
(b) the faces and the STEP bytes of a model may rise by 10% at most over the earlier file, and fall as much as they like;
(c) over a run of 20 models or more (the corpus) the median of faces now over faces before must not be above 1.00
(the mean and the models that rise by more than 5% are printed too); (d) in the default mode the declared uncertainty
and the largest deviation must stay under 3e-4 of the diagonal of the model (a ceiling that follows the size of the
part: the model F, whose chords are the coarsest of the real models, declares 2.6e-4 of its diagonal), as a NEW failure (above it already in the earlier file: `known`); `--nurbs` has no
ceiling (opt-in: the numbers are only reported). A conversion that fails now and did not is WORSE. `--no-clean`
skips the clean-edge count (minutes for model D). `--keep DIR` keeps the STEP files under 20 MB. `--txt FILE`
also writes the table. The JSON (`"format": "solidify-baseline"`) is the baseline: keep it outside the repository.
Python 3.6 or later.
"""
import argparse
import concurrent.futures
import functools
import json
import os
import re
import select
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import threading
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import real_world_report  # noqa: E402
from fetch_corpus import load_list, sha256_of  # noqa: E402
from real_world_report import KINDS, refusal_reason, repo_root, run  # noqa: E402

# solids and voids that the STEP must hold (verify_step.py --solids and --voids)
EXPECT = {"model-c.stl": (3, 1), "model-b.3mf": (4, 1)}
CLEAN = ("model-g.stl", "model-d.stl", "model-f.stl")  # the models of the clean-edge count
CORPUS_CLEAN_KINDS = "circle"  # corpus: the clean-edge count looks at the circles and arcs only (the whole count is minutes a model)
CORPUS_TIMEOUT = 600  # seconds, per conversion, per check of OpenCASCADE and per clean-edge count of a corpus model
WROTE = re.compile(r"^Wrote .*?: .*?, (\d+) faces(?: \((.*?)\))?, \d+ edges", re.M)
READ = re.compile(r"^Read .*?: (\d+) triangles", re.M)
DEVIATION = re.compile(r"^Deviation: (\S+) mm at most, (\S+) mm on average", re.M)
OUTPUT_KINDS = {"planar": "plane", "cylindrical": "cylinder", "conical": "cone", "toroidal": "torus", "spherical": "sphere",
                "free-form": "free-form", "B-spline": "bspline"}  # the words of the "Wrote" line
NURBS_ONLY = "model-g,model-d,model-f,model-c"
UNCERTAINTY = re.compile(rb"UNCERTAINTY_MEASURE_WITH_UNIT\(LENGTH_MEASURE\(([^)]*)\)")
# The golden rule (`--compare`): the faces and the bytes of a model may rise by this factor over the baseline...
RISE_BAND = 1.10
# ...the declared uncertainty and the largest deviation may be this share of the diagonal of the model at most (the model F,
# whose chords are the coarsest of the real models, declares 2.6e-4 of its diagonal)...
RELATIVE_CEILING = 3e-4
# ...and from this many models on, the median of faces now over faces before must not be above 1.
MEDIAN_FROM = 20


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


def model_diagonal(path):
    """The length of the diagonal of the box of an STL (binary or ASCII), or None when it cannot be read."""
    try:
        with open(path, "rb") as f:
            data = f.read()
        low, high = [float("inf")] * 3, [float("-inf")] * 3
        if len(data) >= 84 and 84 + 50 * struct.unpack("<I", data[80:84])[0] == len(data):
            for rec in struct.iter_unpack("<12fH", data[84:]):
                for k in range(3):
                    low[k], high[k] = min(low[k], rec[3 + k], rec[6 + k], rec[9 + k]), max(high[k], rec[3 + k], rec[6 + k], rec[9 + k])
        else:
            for m in re.finditer(rb"vertex\s+(\S+)\s+(\S+)\s+(\S+)", data):
                for k in range(3):
                    low[k], high[k] = min(low[k], float(m.group(k + 1))), max(high[k], float(m.group(k + 1)))
        diagonal = sum((h - l) ** 2 for l, h in zip(low, high)) ** 0.5
        return diagonal if 0 < diagonal < float("inf") else None
    except (OSError, ValueError, struct.error):
        return None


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


class SharedRead:
    """The checks of one STEP file as `check_step.py` runs them: that process is started when the first of them asks, reads the
    file once and runs each check as its script would run alone (what each costs in reading the file is a third to a half of it).
    `run` gives what `execute` does for one of our scripts, and None for anything else and for a process that is not there (it could
    not read the file, or it died): the check is then run alone, as it always was."""

    def __init__(self, python, step):
        self.python, self.step, self.process = python, step, None

    def run(self, cmd, timeout):
        script = os.path.splitext(os.path.basename(cmd[1]))[0] if len(cmd) > 1 and os.path.dirname(os.path.abspath(cmd[1])) == HERE else None
        if script not in ("verify_step", "check_fidelity", "check_exactness", "probe_edit") or cmd[0] != self.python or self.process is False:
            return None
        if self.process is None:
            self.process = subprocess.Popen([self.python, os.path.join(HERE, "check_step.py"), self.step], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                            stderr=subprocess.DEVNULL, universal_newlines=True, start_new_session=True)
        out = "%s.%s.out" % (self.step, script)
        try:
            self.process.stdin.write(json.dumps({"script": script, "argv": cmd[2:], "timeout": timeout, "out": out}) + "\n")
            self.process.stdin.flush()
            if not select.select([self.process.stdout], [], [], timeout + 60)[0]:  # it enforces the limit itself: this is for a process that hangs
                raise ValueError("no answer")
            code = json.loads(self.process.stdout.readline())["code"]
        except (OSError, ValueError, KeyError):  # nothing came back, or not an answer: the process is gone
            self.close()
            self.process = False
            return None
        if code is None:
            raise subprocess.TimeoutExpired(cmd, timeout)
        try:
            with open(out) as f:
                return code, f.read()
        except OSError:  # a child that was killed before it opened its file wrote nothing
            return code, ""

    def close(self):
        if self.process:
            try:
                self.process.stdin.close()  # it ends with its standard input
            except OSError:  # a broken pipe: it is gone already
                pass
            try:
                self.process.wait(30)
            except subprocess.TimeoutExpired:
                os.killpg(self.process.pid, signal.SIGKILL)
                self.process.wait()
            self.process.stdout.close()
            self.process = None


def execute(cmd, timeout, shared=None):
    """Runs a command and returns (exit code, stdout); after `timeout` seconds the whole process group is killed (the
    probe forks) and subprocess.TimeoutExpired is raised. `shared` (a SharedRead) runs the checks of ours that read a STEP file."""
    done = shared.run(cmd, timeout) if shared else None
    if done is not None:
        return done
    p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, universal_newlines=True, start_new_session=True)
    try:
        out, _ = p.communicate(timeout=timeout)
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, signal.SIGKILL)
        p.communicate()
        raise
    return p.returncode, out


def verify(a, stl, step, solids, voids, shared=None):
    try:
        code, out = execute([a.python, a.verify, stl, step, "--solids", str(solids), "--voids", str(voids)], a.timeout or 3600, shared)
    except subprocess.TimeoutExpired:
        return {"verify_ok": False, "valid_shape": False, "failed": ["timeout"], "summary": "", "checks": {}}
    return {"verify_ok": code == 0, "valid_shape": "[ok] valid shape" in out, "failed": re.findall(r"\[FAIL\] ([^:]+):", out),
            "summary": next((l.split(": ", 1)[1] for l in out.splitlines() if "solid(s)" in l), ""),
            "checks": {m.group(2): m.group(1) + ": " + m.group(3) for m in re.finditer(r"^  \[(ok|FAIL)\] ([^:]+): (.*)$", out, re.M)}}


def fidelity(a, stl, step, shared=None):
    """The verdict of check_fidelity.py on a STEP file, as {"ok": bool, "failed": [names of its checks], "worst_ratio": the
    largest ratio of a face or None when it did not run}, or None with --no-fidelity. It looks between the corners of the mesh, where verify_step.py and the deviation of the vertices cannot."""
    if a.no_fidelity:
        return None
    path = os.path.join(os.path.dirname(step), "fidelity.json")
    try:
        execute([a.python, a.fidelity, stl, step, "--json", path], a.timeout or 3600, shared)
    except subprocess.TimeoutExpired:
        return {"ok": False, "failed": ["timeout"], "worst_ratio": None}
    if not os.path.exists(path):
        return {"ok": False, "failed": ["not run"], "worst_ratio": None}
    with open(path) as f:
        data = json.load(f)
    worst = max((x["ratio"] for x in data["faces"]), default=0.0)
    return {"ok": data["verdict"] == "PASS", "failed": data["failed"], "worst_ratio": round(worst, 3)}


def exactness(a, step, shared=None):
    """INFORMATION, never a judge: the numbers of check_exactness.py on a STEP file (the share of the corners that are off the
    surfaces around them by more than a micron, the largest angle at a joint of tangent edges, the tangent faces whose normals
    differ along their edge), or None with --no-exactness or when it did not run. A CAD kernel fillets along a chain of tangent edges only where these are small (see the script)."""
    if a.no_exactness:
        return None
    path = os.path.join(os.path.dirname(step), "exactness.json")
    try:
        execute([a.python, a.exactness, step, "--json", path], a.timeout or 3600, shared)
    except subprocess.TimeoutExpired:
        return None
    if not os.path.exists(path):
        return None
    with open(path) as f:
        data = json.load(f)
    keys = ("corners", "off_share", "off_max", "joints", "joints_over", "joint_max", "tangent", "tangent_over", "tangent_max")
    return {k: data[k] for k in keys if k in data}  # (a file of an older version has no tangent faces)


def clean_edges(a, step, work, shared=None):
    """The summary of `probe_edit.py --clean` of a STEP file (without the list of the edges); the corpus counts circles only."""
    path = os.path.join(work, "clean.json")
    kinds = ["--kinds", CORPUS_CLEAN_KINDS] if a.corpus else []
    try:
        execute([a.python, os.path.join(HERE, "probe_edit.py"), step, "--clean", "--json", path] + kinds, a.timeout or 3600, shared)
    except subprocess.TimeoutExpired:
        return None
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


def wants_clean(a, name, entry):
    """Whether the clean-edge count is made for this model: the three models of the real-world set, or (corpus) a model
    with a curved face, that is, with circles and arcs among its edges."""
    if a.no_clean:
        return False
    if not a.corpus:
        return name in CLEAN
    return any(entry[k] for k in ("cylinder", "cone", "torus", "sphere"))


def check_memory(step_bytes):
    """GB that the checks of a STEP file of `step_bytes` need at their peak (check_fidelity.py): 0.5 GB of the interpreter and the
    kernel and 120 bytes for each byte of the file; measured 1.0 GB for 3.5 MB, 5.5 GB for 47 MB and 11 GB for 124 MB."""
    return 0.5 + 120 * step_bytes / 2 ** 30


class Memory:
    """The memory that the checks of the models running at the same time may need together: `hold(need)` waits until `need` GB
    fit under `limit` and leaves at once when nothing else holds any (a model that needs more than the limit runs alone)."""

    def __init__(self, limit):
        self.limit, self.used, self.changed = limit, 0.0, threading.Condition()

    def hold(self, need):
        with self.changed:
            while self.used and self.used + need > self.limit:
                self.changed.wait()
            self.used += need

    def leave(self, need):
        with self.changed:
            self.used -= need
            self.changed.notify_all()


def measure(a, model):
    name = os.path.basename(model)
    entry = {"model": name, "mode": "nurbs" if a.nurbs else "default", "input_bytes": os.path.getsize(model)}
    work = tempfile.mkdtemp(prefix="solidify-golden-")
    try:
        step, report = os.path.join(work, "r.step"), os.path.join(work, "r.json")
        command = [a.bin, "convert", model, "-o", step, "--overwrite"] + (["--nurbs"] if a.nurbs else ["--report", report])
        code, seconds, _, text = run(command, work)
        entry["seconds"] = round(seconds, 2)  # no RSS: ru_maxrss of a forked child inherits the parent's
        if code == -1:
            entry.update(status="timeout", reason="no result in %d s" % real_world_report.TIMEOUT)
            return entry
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
        entry["diagonal"] = model_diagonal(stl)
        need, shared = check_memory(entry["step_bytes"]), SharedRead(a.python, step)
        a.memory.hold(need)
        try:
            entry["occ"] = verify(a, stl, step, *EXPECT.get(name, (1, 0)), shared=shared)
            entry["fidelity"] = fidelity(a, stl, step, shared)
            entry["exactness"] = exactness(a, step, shared)
            if wants_clean(a, name, entry):
                entry["clean_edges"] = clean_edges(a, step, work, shared)
        finally:
            shared.close()
            a.memory.leave(need)
        if a.keep and entry["step_bytes"] < 20 << 20:
            os.makedirs(a.keep, exist_ok=True)
            shutil.copy(step, os.path.join(a.keep, os.path.splitext(name)[0] + ".step"))
    finally:
        shutil.rmtree(work, ignore_errors=True)
    return entry


def box_excused(entry):
    """Whether a result of `--nurbs` fails verify_step.py only in the bounding box and check_fidelity.py passes it: a face on a
    B-spline surface leaves the box of the mesh by the sagitta of the facets it follows (which verify_step.py grants only to
    the analytic faces), and check_fidelity.py has judged every face, the box included, by the distance of its points from the mesh."""
    fid = entry.get("fidelity")
    return bool(entry.get("mode") == "nurbs" and not entry["occ"]["verify_ok"] and entry["occ"]["failed"] == ["bounding box"] and fid and fid["ok"])


def occ_failed(entry):
    """The checks that failed in an entry, those of verify_step.py and `fidelity` (empty when it passed)."""
    occ, fid = entry["occ"], entry.get("fidelity")
    failed = set() if occ["verify_ok"] or box_excused(entry) else set(occ["failed"] or ["not valid"])
    # the arbiter of the default mode; for the B-spline faces of `--nurbs` it is information until it is calibrated against true surfaces
    return failed | ({"fidelity"} if fid and not fid["ok"] and entry.get("mode", "default") == "default" else set())


def over_ceiling(entry, key, diagonal):
    """Whether `key` (the declared uncertainty or the largest deviation) of an entry is above RELATIVE_CEILING of the diagonal."""
    return bool(diagonal) and entry.get(key) is not None and entry[key] > RELATIVE_CEILING * diagonal


def worse(new, old, ceiling=True):
    """What got worse in `new` than in `old` (the entries of one model) by the golden rule: the faces and the bytes up by
    more than RISE_BAND, a new check of OpenCASCADE that fails, and (with `ceiling`, the default mode) a declared uncertainty
    or a largest deviation above RELATIVE_CEILING of the diagonal that `old` did not have. What failed or was above
    already is not here (see `known`)."""
    if old.get("status") != "ok":
        return []
    if new.get("status") != "ok":
        return [new.get("status", "error").upper() + ": " + new.get("reason", "")]
    found = ["%s %s -> %s (more than %d%% up)" % (k, old[k], new[k], round(100 * (RISE_BAND - 1))) for k in ("faces", "step_bytes")
             if new[k] > old[k] * RISE_BAND * (1 + 1e-9)]
    if ceiling:
        for k in ("uncertainty", "deviation_max"):
            if over_ceiling(new, k, new.get("diagonal")) and not over_ceiling(old, k, new.get("diagonal")):
                found.append("%s %.2e is above %.0e of the diagonal (%.2e)" % (k, new[k], RELATIVE_CEILING, RELATIVE_CEILING * new["diagonal"]))
    fresh = sorted(occ_failed(new) - occ_failed(old))
    if fresh:
        found.append("occ: " + ", ".join(fresh))
    return found


def known(new, old, ceiling=True):
    """What is wrong in `new` and was wrong in `old` too: the checks of OpenCASCADE that fail, an uncertainty or a deviation
    above the ceiling. Not new, so not worse."""
    if old.get("status") != "ok" or new.get("status") != "ok":
        return []
    found = ["occ " + ", ".join(sorted(occ_failed(new) & occ_failed(old)))] if occ_failed(new) & occ_failed(old) else []
    if ceiling:
        found += ["%s above the ceiling" % k for k in ("uncertainty", "deviation_max")
                  if over_ceiling(new, k, new.get("diagonal")) and over_ceiling(old, k, new.get("diagonal"))]
    return found


def faces_ratios(rows, old):
    """Faces now over faces before of every model that was measured in both runs."""
    return [r["faces"] / old[r["model"]]["faces"] for r in rows
            if r["model"] in old and r.get("status") == "ok" and old[r["model"]].get("status") == "ok" and old[r["model"]]["faces"]]


def median_verdict(ratios):
    """(the line that says the median, the mean and the models that rise by more than 5%, whether the run is worse): the
    median of faces now over faces before must not be above 1.00 over MEDIAN_FROM models or more."""
    if not ratios:
        return None, False
    ordered = sorted(ratios)
    mid = len(ordered) // 2
    median = ordered[mid] if len(ordered) % 2 else (ordered[mid - 1] + ordered[mid]) / 2
    line = "faces now over faces before, %d models: median %.3f, mean %.3f, %d rise by more than 5%%" % (
        len(ordered), median, sum(ordered) / len(ordered), sum(1 for x in ordered if x > 1.05))
    bad = len(ordered) >= MEDIAN_FROM and median > 1 + 1e-9
    return line + ("  WORSE: the median is above 1.00" if bad else ""), bad


def clean_note(new, old):
    """' (clean edges 36.4% -> 40.0%)' for the information line, or ''."""
    a, b = (old or {}).get("clean_edges"), new.get("clean_edges")
    return "" if not a or not b else "  (clean edges %s%% of %s -> %s%% of %s)" % (a["pct"], a["candidates"], b["pct"], b["candidates"])


def occ_text(r):
    """The cell of the table for the checks: PASS, PASS with a note when check_fidelity.py excused the box, or FAIL and the names;
    with `--nurbs` also what check_fidelity.py found, which does not decide there."""
    failed, fid = sorted(occ_failed(r)), r.get("fidelity")
    note = ""
    if r.get("mode") == "nurbs" and fid and not fid["ok"]:
        note = " (fidelity, information: %s)" % ("worst ratio %s" % fid["worst_ratio"] if fid["worst_ratio"] is not None else ",".join(fid["failed"]))
    return "FAIL " + ",".join(failed) + note if failed else ("PASS (box by fidelity)" if box_excused(r) else "PASS") + note


def table(rows):
    head = "model faces plane cyl cone torus sph free bspl left pairs loose% recog% STEPbytes dev_max dev_p99 uncert s occ clean% off%/joint/tan".split()
    lines, failed = [head], []
    for r in rows:
        if r["status"] != "ok":
            failed.append("%s  %s %s" % (r["model"], r["status"].upper(), r["reason"]))  # a long reason must not widen a column
            continue
        clean = r.get("clean_edges")
        number = lambda key, form: "-" if r.get(key) is None else form % r[key]  # noqa: E731  (`--nurbs` has no pairs, recog%, p99)
        lines.append([r["model"], r["faces"], r["plane"], r["cylinder"], r["cone"], r["torus"], r["sphere"], r["free-form"],
                      number("bspline", "%d"), r["leftover"], number("pairs", "%d"), r["loose_pct"], number("recognised_pct", "%s"),
                      r["step_bytes"], "%.2e" % r["deviation_max"], number("deviation_p99", "%.2e"), "%.2e" % r["uncertainty"],
                      r["seconds"], occ_text(r),
                      "-" if not clean else "%s(%d/%d)" % (clean["pct"], clean["clean"], clean["candidates"]),
                      "-" if not r.get("exactness") else "%.1f/%.0e/%s" % (100 * r["exactness"]["off_share"], r["exactness"]["joint_max"],
                                                                         r["exactness"].get("tangent_over", "-"))])
    widths = [max(len(str(l[i])) for l in lines if len(l) > i) for i in range(len(head))]
    return "\n".join(["  ".join(str(c).ljust(widths[i]) if i == 0 else str(c).rjust(widths[i]) for i, c in enumerate(l)) for l in lines] + failed)


def corpus_models(folder, only, listing, half="all"):
    """The (path, entry of the list) of the corpus models of a half (`dev`, `test` or `all`) in `folder`, after checking
    that each is there with the size and the hash of the list; `only` keeps those whose id, kind, name or file holds one
    of its comma-separated parts."""
    models = [m for m in load_list(listing) if half in ("all", m["set"])]
    if only:
        wanted = [w.strip().lower() for w in only.split(",") if w.strip()]
        text = lambda m: ("%d %s %s %s" % (m["id"], m["kind"], m["name"], m["file"])).lower()  # noqa: E731
        for w in wanted:
            if not any(w in text(m) for m in models):
                raise SystemExit("--only %s: no model of the corpus has that in its id, kind, name or file" % w)
        models = [m for m in models if any(w in text(m) for w in wanted)]
    found = []
    for m in models:
        path = os.path.join(folder, "%d.stl" % m["id"])
        if not os.path.isfile(path):
            found.append((path, "missing"))
        elif os.path.getsize(path) != m["bytes"] or sha256_of(path) != m["sha256"]:
            found.append((path, "not the file of the list"))
    if found:
        raise SystemExit("corpus: %d of %d models are not in %s (%s: %s): run scripts/fetch_corpus.py --dir %s (it never replaces a different file: delete it first)"
                         % (len(found), len(models), folder, found[0][1], os.path.basename(found[0][0]), folder))
    return [(os.path.join(folder, "%d.stl" % m["id"]), m) for m in models]


def measure_safe(a, model, listed):
    """`measure` of a corpus model, which never raises: whatever goes wrong with it is its row (status error)."""
    try:
        entry = measure(a, model)
    except (Exception, SystemExit) as e:  # SystemExit: the converter printed what read_nurbs_output cannot read
        entry = {"model": os.path.basename(model), "mode": "nurbs" if a.nurbs else "default", "input_bytes": os.path.getsize(model),
                 "status": "error", "reason": str(e).strip()[-300:] or type(e).__name__}
    entry["kind"], entry["set"] = listed["kind"], listed["set"]
    return entry


def run_all(todo, jobs, said):
    """What the functions of `todo` return, in the order of the list, `jobs` at a time (a thread for each, which waits for
    the converter and the checks, processes of their own); `said(result)` is the line of progress of each, as it ends."""
    def one(f):
        result = f()
        sys.stderr.write(said(result))
        sys.stderr.flush()
        return result
    if jobs <= 1:
        return [one(f) for f in todo]
    with concurrent.futures.ThreadPoolExecutor(jobs) as pool:
        return list(pool.map(one, todo))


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
    ap.add_argument("--corpus", metavar="FOLDER", help="measure the models of scripts/corpus.json that fetch_corpus.py put in FOLDER; its own baseline")
    ap.add_argument("--set", choices=("dev", "test", "all"), default="dev", help="with --corpus: the half of the corpus to measure (default dev; test is for the merge)")
    ap.add_argument("--corpus-list", metavar="FILE", default=os.path.join(HERE, "corpus.json"), help="the corpus list (default scripts/corpus.json)")
    ap.add_argument("--timeout", type=int, metavar="SECONDS", help="most seconds of a conversion, of a check and of a clean-edge count (default: %d with --corpus, else 900 and 3600)" % CORPUS_TIMEOUT)
    ap.add_argument("--python", default=sys.executable, help="the interpreter with cadquery-ocp (and numpy) for verify_step.py, check_fidelity.py and probe_edit.py")
    ap.add_argument("--verify", default=os.path.join(HERE, "verify_step.py"))
    ap.add_argument("--fidelity", default=os.path.join(HERE, "check_fidelity.py"), help="the check of the result against the mesh between the corners")
    ap.add_argument("--exactness", default=os.path.join(HERE, "check_exactness.py"), help="the information on how exact the corners and the joints of the result are")
    ap.add_argument("--no-exactness", action="store_true", help="do not run check_exactness.py (a minute on a big model)")
    ap.add_argument("-j", "--jobs", type=int, default=1, metavar="N", help="models measured at a time (default 1)")
    ap.add_argument("--memory-gb", type=float, default=16, metavar="GB", help="with --jobs: the checks of the models that run together may need this much memory at most (default 16; a model that needs more runs alone)")
    ap.add_argument("--no-fidelity", action="store_true", help="do not run check_fidelity.py (minutes and gigabytes on a big model; about 25 minutes more over the dev corpus)")
    a = ap.parse_args()
    if not os.path.isfile(a.bin):
        sys.exit("no solidify binary at %s: build it or pass --bin" % a.bin)
    if a.corpus and a.models:
        sys.exit("--corpus measures the models of the list: no files besides")
    if a.corpus and a.timeout is None:
        a.timeout = CORPUS_TIMEOUT
    if a.timeout:
        real_world_report.TIMEOUT = a.timeout  # the limit of `run`, which the conversion goes through
    if a.nurbs and not a.only and not a.models and not a.corpus:
        a.only = NURBS_ONLY
    a.memory = Memory(a.memory_gb)
    if a.corpus:
        todo = [functools.partial(measure_safe, a, model, listed) for model, listed in corpus_models(a.corpus, a.only, a.corpus_list, a.set)]
        rows = run_all(todo, a.jobs, lambda r: "  measured %s: %s\n" % (r["model"], r["status"]))
    else:
        models = [os.path.abspath(m) for m in a.models] or select_models(os.path.join(repo_root(), "samples", "real-world"), a.only)
        rows = run_all([functools.partial(measure, a, model) for model in models], a.jobs, lambda r: "  measured %s\n" % r["model"])
    with open(a.out, "w") as f:
        json.dump(dict({"format": "solidify-baseline", "version": 1, "binary": os.path.abspath(a.bin), "units": "mm; seconds are indicative (shared server)"},
                       **({"suite": "corpus", "half": a.set} if a.corpus else {}), models=rows), f, indent=1)
        f.write("\n")
    text = table(rows)
    print(text)
    if a.txt:
        with open(a.txt, "w") as f:
            f.write(text + "\n")
    if a.compare:
        with open(a.compare) as f:
            data = json.load(f)
        old = {r["model"]: r for r in data["models"]}
        kind = "corpus" if a.corpus else "real-world"
        if data.get("suite", "real-world") != kind:
            sys.exit("%s is a baseline of the %s models, this run measures the %s models: compare a run with its own kind" % (a.compare, data.get("suite", "real-world"), kind))
        mode = "nurbs" if a.nurbs else "default"
        if {r.get("mode", "default") for r in old.values()} != {mode}:
            sys.exit("%s is not a baseline of the %s mode: compare a run with its own kind" % (a.compare, mode))
        ceiling = not a.nurbs
        bad = {r["model"]: worse(r, old[r["model"]], ceiling) for r in rows if r["model"] in old}
        for r in rows:
            if r["model"] in bad:
                if bad[r["model"]]:
                    print("WORSE " + r["model"] + ": " + "; ".join(bad[r["model"]]))
                else:
                    print("ok    " + r["model"] + clean_note(r, old[r["model"]]))
                still = known(r, old[r["model"]], ceiling)
                if still:
                    print("known " + r["model"] + ": " + "; ".join(still) + " (already so in " + os.path.basename(a.compare) + ")")
        line, median_bad = median_verdict(faces_ratios(rows, old))
        if line:
            print(line)
        sys.exit(1 if any(bad.values()) or median_bad else 0)


if __name__ == "__main__":
    main()
