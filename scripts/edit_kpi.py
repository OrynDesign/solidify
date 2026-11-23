#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""The editability of a STEP file as one number: the share of its edges that a 1 mm chamfer goes through in OpenCASCADE.

What the maintainer does by hand in Autodesk Fusion (chamfer an edge) is done here on the edges of one or more STEP files, in parallel.
For every candidate edge (two faces, at least `--min-length` long, the faces bending at least `--min-angle` degrees there: the filter of
`probe_edit.py`, which this script uses for everything it can) it runs `BRepFilletAPI_MakeChamfer` (and with `--ops chamfer,fillet` the
fillet) at each of `--sizes` (default 1 mm and 0.2 mm) on that edge alone. The number that matters is the RATE OF CHAMFERS THAT WORK at
the first size: the kernel is done and the result is a valid shape ("ok"; done but not valid is counted apart, "+N inv"; the rest
failed, and the report says why). It is the measure that the count of "clean" edges (`probe_edit.py --clean`, also given here, from the
same tests) only estimates.

The rate comes for all the candidates and by CLASS: of the edge (`circle`, `line`, `polyline` = the degree-1 B-spline that `solidify`
writes for a straight edge, `bspline`) and of its two neighbours (`plane-plane`, `plane-cylinder`, ... with plane, cylinder, cone, sphere,
torus, bspline for a free-form face; `triangle` as soon as one of them is a loose triangle: planar, three straight edges). For the failed
edges the RESIDUAL says what they touch, from the edge and its tangent chain (the contour that the kernel takes with it) and the faces that
touch the vertices of the chain, where the chamfer must end: a triangle next to the edge, a triangle along the chain or at its ends, a face
there narrower than twice the chamfer (2 x area / perimeter below twice the size: the chamfer eats a strip as wide as its size from each
face and needs about as much again to end on), a chain of several edges between faces that are all fine (an edge cut in pieces), or a
single edge between fine faces (what is left is the kernel's own limit).

`--unify` asks how much of the failure is FRAGMENTATION that a step of "unification" would repair: every file is measured as it is and
after `ShapeUpgrade_UnifySameDomain` (faces, edges, concatenation of the B-splines) for every `--unify-tol` (multiples of the
uncertainty the file declares, read from the STEP) and every `--unify-angle` (radians). A result that is not valid as it comes gets the
first of the kernel's usual repairs that makes it valid (`BRepLib::SameParameter`, then `ShapeFix_Shape`: the report says which); it counts
as unified only if volume and area changed by less than the declared uncertainty leaves open (u x area, u x length); one that no repair
makes valid is not measured. This is the CEILING of the union in OpenCASCADE, not what any program does.

Setup (once):   python3 -m venv venv && venv/bin/pip install cadquery-ocp
Usage:          venv/bin/python scripts/edit_kpi.py part.step [more.step ...] [--workers 4] [--sizes 1,0.2]
                    [--ops chamfer,fillet] [--min-length 2] [--min-angle 20] [--sample 0] [--seed 1] [--timeout 30]
                    [--unify [--unify-tol 1,4] [--unify-angle 1e-3,1e-2]] [--uncertainty MM] [--workdir DIR] [--json out.json]
`--sample N` tries N edges of each file (0 = all of them) drawn at random by `--seed`: the same file gives the same edges on any machine and
a bigger sample contains a smaller one. Sizes are in millimetres (OpenCASCADE reads every STEP unit as mm; the declared uncertainty is
taken as written, in mm for every file `solidify` writes unless `--unit` said otherwise: `--uncertainty` overrides it). Every attempt runs
in a forked child with a time limit, one that times out is repeated once (a pause of the server stops the clock of a healthy attempt too),
a child that dies is repeated once and then counted as lost. shortcut: needs `fork` (Linux, macOS), not Windows. Big files: keep
`--sample` small, raise `--timeout`, and run it with the team's wrappers. Output: per file a table, at the end one line per run and
the median and quartiles of the rate over the files, and the detail as JSON with `--json` (format `solidify-edit-kpi`, version 1).
Exit status 0, whatever the numbers are (it measures, it does not judge).
"""
import argparse
import collections
import hashlib
import json
import multiprocessing
import os
import re
import shutil
import statistics
import sys
import tempfile
import time
from multiprocessing import connection

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import probe_edit as pe  # noqa: E402  (importable without OpenCASCADE)

if pe.HAVE_OCC:
    from OCP.BRep import BRep_Builder
    from OCP.BRepAdaptor import BRepAdaptor_Curve
    from OCP.BRepCheck import BRepCheck_Analyzer
    from OCP.BRepGProp import BRepGProp
    from OCP.BRepLib import BRepLib
    from OCP.BRepTools import BRepTools
    from OCP.GProp import GProp_GProps
    from OCP.ShapeFix import ShapeFix_Shape
    from OCP.ShapeUpgrade import ShapeUpgrade_UnifySameDomain
    from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_VERTEX
    from OCP.TopExp import TopExp
    from OCP.TopoDS import TopoDS, TopoDS_Shape

    try:  # OpenCASCADE 8 (cadquery-ocp 8) keeps the indexed data map of shapes in `collections`
        from OCP.TopTools import TopTools_IndexedDataMapOfShapeListOfShape as AncestorMap
    except ImportError:
        from OCP.collections import IndexedDataMap_TopoDS_Shape_List_TopoDS_Shape_TopTools_ShapeMapHasher as AncestorMap

KINDS = pe.KINDS
FACE_CLASSES = ("plane", "cylinder", "cone", "sphere", "torus", "bspline", "other")  # the order of a pair: plane first
STRAIGHT = ("line", "polyline")
UNCERTAINTY = re.compile(rb"UNCERTAINTY_MEASURE_WITH_UNIT\s*\(\s*LENGTH_MEASURE\s*\(\s*([-+0-9.eE]+)")
RESIDUALS = ("triangle next to the edge", "triangle along the chain or at its ends", "face narrower than twice the chamfer",
             "chain of several edges, faces fine", "single edge, faces fine")
# The chamfer needs room: in 20 models (and in 46 original CAD parts) the share of chamfers that work is under 70% where the narrowest face along
# the chain or at its ends is under twice the chamfer, and 80% to 97% above it.
NARROW = 2.0


# ---- what needs no kernel: samples, classes, tallies, the pool of processes -----------------------------------------------------------

def declared_uncertainty(path):
    """The largest uncertainty that a STEP file declares, as written (mm in every file `solidify` writes by default), None if it says none."""
    with open(path, "rb") as f:
        values = [float(m.group(1)) for m in UNCERTAINTY.finditer(f.read())]
    return max(values) if values else None


def pick(rows, count, seed):
    """`count` of the rows (tuples that start with the edge index), all of them if count is 0: the first in an order that only the seed and the
    edge index decide, so a bigger sample holds a smaller one and a file gives the same sample anywhere. Sorted by edge."""
    order = sorted(rows, key=lambda row: hashlib.sha1(("%d:%d" % (seed, row[0])).encode()).digest())
    return sorted(order[:count] if count else order)


def neighbours(a, b):
    """The class of the two faces of an edge: `triangle` when either is a loose triangle, else the pair with the plane first."""
    return "triangle" if "triangle" in (a, b) else "-".join(sorted((a, b), key=FACE_CLASSES.index))


def reason_key(text):
    """A reason of failure without its numbers, so that "timeout after 30 s" and "after 60 s" are one reason."""
    return re.sub(r"\d+(?:\.\d+)?(?:e[-+]?\d+)?", "#", text)[:80]


def tally(results):
    """Counts of a list of results {ok, done, fixable, w, length}: tried, ok (done and valid), invalid (done, not valid), fixable (of those,
    ShapeFix repairs them), failed (not done), the rate of ok in percent, and the same rate counting every tangent chain once (`w`, the
    weight of the edge: 1 over the candidates in its chain) and by the length of the edges (so that cutting an edge in pieces does not
    change it: the rates of two representations of one shape can be compared)."""
    def rate(weight):
        total = sum(weight(r) for r in results)
        return round(100.0 * sum(weight(r) for r in results if r["ok"]) / total, 1) if total else None

    ok = sum(1 for r in results if r["ok"])
    done = sum(1 for r in results if r.get("done"))
    return {"tried": len(results), "ok": ok, "invalid": done - ok, "fixable": sum(1 for r in results if r.get("fixable")),
            "failed": len(results) - done, "pct": rate(lambda r: 1), "chain_pct": rate(lambda r: r.get("w", 1)), "length_pct": rate(lambda r: r.get("length", 1))}


def is_clean(chain, max_chain=3):
    """The `probe_edit.py --clean` verdict from the chain facts of an edge (None where the chain is not known)."""
    return None if not chain or not chain.get("ok") else chain["edges"] <= max_chain and chain["triangles"] == 0


def residual(record, size):
    """Why a failed edge fails, from what it touches (see RESIDUALS), first match: a triangle on either side, a triangle anywhere along the
    chain or at one of its vertices, a face there narrower than NARROW times the chamfer `size`, a chain of several edges, else nothing but
    the edge itself."""
    chain = record.get("chain") or {}
    if record["nb"] == "triangle":
        return RESIDUALS[0]
    if chain.get("classes", {}).get("triangle") or chain.get("end_classes", {}).get("triangle"):
        return RESIDUALS[1]
    widths = [f["width"] for f in record["faces"]] + [chain.get("min_width", float("inf")), chain.get("end_min_width") or float("inf")]
    if min(widths) < NARROW * size:
        return RESIDUALS[2]
    return RESIDUALS[3] if chain.get("edges", 1) > 1 else RESIDUALS[4]


def summarize(records, tests, size):
    """The numbers of one run from its edge records: every test (and `clean`) over all of them and by class of edge and of neighbours, the
    reasons of failure of each test, and the residual of the first test. `size` is the first size, in mm. Records of lost edges are left out."""
    rows = [r for r in records if r.get("tests")]

    def counts(group):
        out = {t: tally([dict(r["tests"][t], w=r["w"], length=r["length"]) for r in group if t in r["tests"]]) for t in tests}
        out["clean"] = tally([{"ok": c is True, "done": c is True, "w": r["w"], "length": r["length"]}  # no chain: not clean
                              for r, c in ((r, is_clean(r.get("chain"))) for r in group)])
        return out

    summary = {"tried": len(rows), "lost": len(records) - len(rows), "all": counts(rows), "by_kind": {}, "by_neighbours": {}, "failures": {},
               "residual": {"test": tests[0], "failed": 0, "by_category": {}, "by_neighbours": {}, "by_kind": {}}}
    for key, field in (("by_kind", "kind"), ("by_neighbours", "nb")):
        for name in sorted({r[field] for r in rows}):
            summary[key][name] = counts([r for r in rows if r[field] == name])
    for t in tests:
        summary["failures"][t] = dict(collections.Counter(reason_key(r["tests"][t]["reason"]) for r in rows if not r["tests"][t]["ok"]).most_common())
    failed = [r for r in rows if not r["tests"][tests[0]]["ok"]]
    res = summary["residual"]
    res["failed"] = len(failed)
    for name, field in (("by_neighbours", "nb"), ("by_kind", "kind")):
        res[name] = dict(collections.Counter(r[field] for r in failed).most_common())
    res["by_category"] = dict(collections.Counter(residual(r, size) for r in failed).most_common())
    return summary


def quartiles(values):
    """(first quartile, median, third quartile) of a list of numbers, None if it is empty."""
    if not values:
        return None
    return tuple(statistics.quantiles(values, n=4, method="inclusive")) if len(values) > 1 else (values[0],) * 3


def _child(work, item, tx):
    try:
        tx.send(work(item))
    except BaseException as ex:  # noqa: B902  (whatever happens to one item is its result, not the end of the run)
        tx.send({"error": "%s: %s" % (type(ex).__name__, ex)})


def run_pool(items, work, workers, on_done):
    """`work(item)` (a dict) for every item, each in a forked child of its own, `workers` at a time. `on_done(item, result)` returns the
    new items that the result calls for (they go to the end of the queue). A child that dies gives {"error": "crash..."}."""
    ctx = multiprocessing.get_context("fork")
    todo, running = list(items), {}
    try:
        while todo or running:
            while todo and len(running) < workers:
                item = todo.pop(0)
                rx, tx = ctx.Pipe(duplex=False)
                proc = ctx.Process(target=_child, args=(work, item, tx))
                proc.start()
                tx.close()
                running[rx] = (proc, item)
            for rx in connection.wait(list(running)):
                proc, item = running.pop(rx)
                try:
                    result = rx.recv()
                except EOFError:
                    result = {"error": "crash: the process died"}
                rx.close()
                proc.join()
                todo += on_done(item, result) or []
    finally:
        for proc, _ in running.values():
            proc.terminate()
            proc.join()


# ---- what needs the kernel -------------------------------------------------------------------------------------------------------------

def read(path):
    """`probe_edit.load` for a STEP file, and for the BREP file in which this script keeps a unified shape (a STEP written by
    OpenCASCADE would lose the tolerances of the sub-shapes that the union relies on)."""
    if not path.endswith(".brep"):
        return pe.load(path)
    shape = TopoDS_Shape()
    if not BRepTools.Read_s(shape, path, BRep_Builder()):
        raise SystemExit("OpenCASCADE cannot read %s" % path)
    return pe.index(shape)


def face_facts(face):
    """What the classes need of a face: its class (plane, cylinder, cone, sphere, torus, bspline, other, or triangle), area, number of edges
    and width = 2 x area / perimeter (the radius of the circle a convex face holds: what a chamfer finds to eat)."""
    info = pe.face_info(face)
    kind = info["kind"]
    cls = kind if kind in FACE_CLASSES else "bspline" if kind in ("beziersurface", "bsplinesurface") else "other"
    if cls == "plane" and info["edges"] == 3:
        edges = pe.sub_shapes(face, TopAbs_EDGE)
        if all(pe.edge_kind(BRepAdaptor_Curve(TopoDS.Edge(edges.FindKey(i)))) in STRAIGHT for i in range(1, 4)):
            cls = "triangle"
    perimeter = pe.mass(face, False)
    return {"class": cls, "area": info["area"], "edges": info["edges"], "width": round(2 * info["area"] / perimeter, 5) if perimeter > 0 else 0.0}


def measures(shape):
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, props)
    return {"volume": props.Mass(), "area": pe.mass(shape, True), "length": pe.mass(shape, False)}


def same_parameter(shape):
    BRepLib.SameParameter_s(shape, 1e-7, True)  # 1e-7 is Precision::Confusion, the kernel's own default; `forced` rebuilds the pcurves the union left off
    return shape


def shape_fix(shape):
    fixer = ShapeFix_Shape(shape)
    fixer.Perform()
    return fixer.Shape()


REPAIRS = (("none", lambda shape: shape), ("SameParameter", same_parameter), ("ShapeFix", shape_fix))


def union_once(shape, linear, angular, repair, brep):
    """In a child: the union of the faces and edges of `shape` (tolerances in mm and radians) and one repair of it; if the result is valid
    it is written to `brep`. Returns whether it is valid and, if it is, its volume, area and length."""
    unifier = ShapeUpgrade_UnifySameDomain(shape, True, True, True)
    unifier.SetLinearTolerance(linear)
    unifier.SetAngularTolerance(angular)
    unifier.Build()
    result = repair(unifier.Shape())
    out = {"valid": bool(BRepCheck_Analyzer(result).IsValid())}
    if out["valid"]:
        out.update(measures(result))
        BRepTools.Write_s(result, brep)
    return out


def unified(shape, linear, angular, brep, uncertainty, timeout):
    """The union of `shape` with the first of the kernel's usual repairs (REPAIRS) that makes it valid, written to `brep`. Each try runs in
    a child of its own, because a repair works in place on what the union shares with the input and would spoil the next one. Returns
    `repair` (None if none worked), `valid_raw` (the union as it comes was valid), `valid`, the change of volume and area and `kept`: whether
    they are within what the declared uncertainty leaves open (u x area, u x length)."""
    before = measures(shape)
    out = {"repair": None, "valid": False}
    for name, repair in REPAIRS:
        after = pe.isolated(lambda: union_once(shape, linear, angular, repair, brep), timeout)
        out.setdefault("valid_raw", bool(after.get("valid")))
        if after.get("valid"):
            out.update(repair=name, valid=True, volume_rel=(after["volume"] - before["volume"]) / before["volume"] if before["volume"] else None,
                       area_rel=(after["area"] - before["area"]) / before["area"] if before["area"] else None,
                       kept=abs(after["volume"] - before["volume"]) <= uncertainty * before["area"] and abs(after["area"] - before["area"]) <= uncertainty * before["length"])
            break
    return out


def prepare(job, o):
    """In a child: the shape of a job (the file, or its union), how many faces and edges it has, and the sample of its candidate edges as
    records {edge, kind, length, bend, faces, nb}. Returns {meta, path (where the chunks read it), records}."""
    path = job["file"]
    shape, edge_map, face_map, faces_of = pe.load(path)
    meta = {"faces": face_map.Extent(), "edges": edge_map.Extent(), "valid": bool(BRepCheck_Analyzer(shape).IsValid()),
            "uncertainty": declared_uncertainty(path)}
    if job["unify"]:
        meta["original"] = {"faces": meta["faces"], "edges": meta["edges"], "valid": meta["valid"]}
        path = os.path.join(o.workdir, "%d.brep" % job["id"])
        u = job["unify"]
        meta["unify"] = unified(shape, u["linear_mm"], u["angular"], path, o.uncertainty or meta["uncertainty"] or 1e-7, o.unify_timeout)
        if not meta["unify"].get("valid"):  # the union failed or leaves no valid shape: nothing to measure
            meta["faces"] = meta["edges"] = None
            return {"meta": meta, "path": path, "records": []}
        shape, edge_map, face_map, faces_of = read(path)
        meta.update(faces=face_map.Extent(), edges=edge_map.Extent(), valid=True)  # only a valid union comes this far
    rows = []
    for kind, indices in pe.candidates(edge_map, faces_of, o.kinds, o.min_length).items():
        for i in indices:
            fa, fb = (TopoDS.Face(face_map.FindKey(f)) for f in sorted(faces_of[i]))
            try:
                bend = pe.bend_of(TopoDS.Edge(edge_map.FindKey(i)), fa, fb)
            except Exception:  # noqa: B902  shortcut: an edge whose pcurve the kernel cannot give stays a candidate with no bend, count them if they are many
                bend = None
            if bend is None or bend >= o.min_angle:
                rows.append((i, kind, bend))
    meta["candidates"] = len(rows)
    meta["candidate_edges"] = [i for i, _, _ in rows]
    meta["by_kind"] = dict(collections.Counter(kind for _, kind, _ in rows))
    records, cache = [], {}
    for i, kind, bend in pick(rows, o.sample, o.seed):
        faces = [cache.setdefault(f, face_facts(TopoDS.Face(face_map.FindKey(f)))) for f in sorted(faces_of[i])]
        records.append({"edge": i, "kind": kind, "length": round(pe.mass(TopoDS.Edge(edge_map.FindKey(i)), False), 4),
                        "bend": None if bend is None else round(bend, 2), "faces": faces, "nb": neighbours(faces[0]["class"], faces[1]["class"])})
    return {"meta": meta, "path": path, "records": records}


def attempt(shape, edge, op, size, timeout):
    """`probe_edit.attempt` in a child; once more if it timed out (a pause of the server stops the clock of a healthy attempt too)."""
    for tries in (1, 2):
        result = pe.isolated(lambda: pe.attempt(shape, edge, op, size), timeout)
        if not result.get("reason", "").startswith("timeout"):
            break
    if tries == 2:
        result["retried"] = True
    return result


def run_chunk(path, records, o):
    """In a child: the tests of some edges of one shape: for each, the facts of its tangent chain (the faces along it, and those that only touch
    one of its vertices, where the chamfer must end) and the result of every op and size."""
    shape, edge_map, face_map, faces_of = read(path)
    around = AncestorMap()
    TopExp.MapShapesAndAncestors_s(shape, TopAbs_VERTEX, TopAbs_FACE, around)  # the faces around every vertex
    cache, out = {}, []
    for record in records:
        edge = TopoDS.Edge(edge_map.FindKey(record["edge"]))
        chain = pe.isolated(lambda: pe.chain_of(shape, edge, o.sizes[0], edge_map, face_map, faces_of), o.timeout)
        if chain.get("members"):
            faces = sorted(set().union(*[faces_of.get(m, set()) for m in chain["members"]]))
            facts = [cache.setdefault(f, face_facts(TopoDS.Face(face_map.FindKey(f)))) for f in faces]
            touching = set()
            for m in chain["members"]:
                member = TopoDS.Edge(edge_map.FindKey(m))
                for vertex in (TopExp.FirstVertex_s(member), TopExp.LastVertex_s(member)):
                    touching.update(face_map.FindIndex(f) for f in around.FindFromKey(vertex))
            ends = [cache.setdefault(f, face_facts(TopoDS.Face(face_map.FindKey(f)))) for f in sorted(touching - set(faces))]
            chain = {"ok": True, "members": chain["members"], "edges": len(chain["members"]), "mm": chain["chain_mm"], "triangles": chain["triangles"],
                     "classes": dict(collections.Counter(f["class"] for f in facts)), "min_width": min(f["width"] for f in facts),
                     "end_classes": dict(collections.Counter(f["class"] for f in ends)), "end_min_width": min((f["width"] for f in ends), default=None)}
        else:
            chain = {"ok": False, "reason": chain.get("reason", "no chain")}
        out.append({"edge": record["edge"], "chain": chain,
                    "tests": {"%s%g" % (op, size): attempt(shape, edge, op, size, o.timeout) for op in o.ops for size in o.sizes}})
    return {"edges": out}


def do_work(item):
    return prepare(item["job"], item["options"]) if item["kind"] == "prepare" else run_chunk(item["path"], item["records"], item["options"])


# ---- the runs --------------------------------------------------------------------------------------------------------------------------

def measure(files, o, work=do_work):
    """The runs (dicts: file, label, meta, summary, records) of every file as it is and, with `o.unify`, after each union asked for."""
    jobs = []
    for path in files:
        jobs.append({"id": len(jobs), "file": path, "label": "as is", "unify": None})
        for factor in (o.unify_tol if o.unify else ()):
            for angular in o.unify_angle:
                linear = factor * (o.uncertainty or declared_uncertainty(path) or 1e-7)
                jobs.append({"id": len(jobs), "file": path, "label": "unify %gx %g" % (factor, angular),
                             "unify": {"factor": factor, "angular": angular, "linear_mm": linear}})
    runs = {j["id"]: {"file": j["file"], "label": j["label"], "options": None, "meta": None, "summary": None, "records": [], "left": 0} for j in jobs}
    tests = ["%s%g" % (op, size) for op in o.ops for size in o.sizes]

    def say(text):
        if not o.quiet:
            print(text, file=sys.stderr, flush=True)

    def finish(run):
        candidates = set(run["meta"].get("candidate_edges", ()))
        for record in run["records"]:
            record.update(run["found"].get(record["edge"], {"tests": None}))
            members = (record.get("chain") or {}).get("members") or [record["edge"]]
            record["w"] = 1.0 / max(1, len(candidates.intersection(members)))  # every tangent chain counts once, however many of its edges are candidates
        run["summary"] = summarize(run["records"], tests, o.sizes[0]) if run["meta"]["faces"] is not None else None
        say("done %s (%s): %s" % (run["file"], run["label"], rate_line(run)))

    def on_done(item, result):
        run = runs[item["job"]["id"]]
        if "error" in result and item.get("tries", 1) < 2:  # a crash or an exception of the kernel: once more
            return [dict(item, tries=item.get("tries", 1) + 1)]
        if item["kind"] == "prepare":
            if "error" in result:
                run["error"] = result["error"]
                return []
            run.update(meta=result["meta"], records=result["records"], found={}, left=0)
            size = min(16, max(2, -(-len(run["records"]) // (o.workers * 2))))  # chunks: the shape is read once per chunk, so not too small
            chunks = [run["records"][i:i + size] for i in range(0, len(run["records"]), size)]
            run["left"] = len(chunks)
            if not chunks:
                finish(run)
            return [{"kind": "chunk", "job": item["job"], "path": result["path"], "records": chunk, "options": o} for chunk in chunks]
        run["left"] -= 1
        if run["left"] % 10 == 0 and run["left"]:
            say("  %s (%s): %d chunks to go" % (run["file"], run["label"], run["left"]))
        for edge in result.get("edges", []):
            run["found"][edge["edge"]] = {"tests": edge["tests"], "chain": edge["chain"]}
        if "error" in result:
            run["lost_chunks"] = run.get("lost_chunks", 0) + 1
        if run["left"] == 0:
            finish(run)
        return []

    run_pool([{"kind": "prepare", "job": j, "options": o} for j in jobs], work, o.workers, on_done)
    return [{k: v for k, v in run.items() if k not in ("left", "found", "options")} for run in runs.values()]


# ---- reading the numbers ---------------------------------------------------------------------------------------------------------------

def main_rate(run, test):
    """The rate of the first test of a run, percent (None where nothing was tried or the run has no summary)."""
    return run["summary"]["all"][test]["pct"] if run.get("summary") else None


def rate_line(run):
    if run.get("error"):
        return "ERROR %s" % run["error"]
    meta, s = run["meta"], run["summary"]
    if s is None:
        return "no measure: the union leaves no valid shape (%s)" % json.dumps(meta.get("unify"))
    first = next(iter(s["all"]))
    return "%s faces, %s edges, candidates %s, tried %d: %s %s" % (meta["faces"], meta["edges"], meta["candidates"], s["tried"], first,
                                                                  "%(ok)d/%(tried)d = %(pct)s%%" % s["all"][first])


def cell(t):
    return "-" if not t["tried"] else "%d (%.1f%%)" % (t["ok"], t["pct"]) + (" +%dinv" % t["invalid"] if t["invalid"] else "")


def render(run, shown=8):
    """The text of one run: the header, the table of rates by class, the reasons of failure and the residual."""
    meta, s = run["meta"], run["summary"]
    head = "%s (%s)" % (run["file"], run["label"])
    if run.get("error") or s is None:
        return "%s: %s" % (head, rate_line(run))
    lines = ["%s: %s faces, %s edges, %s as a shape, declared uncertainty %s" % (head, meta["faces"], meta["edges"], "valid" if meta["valid"] else "NOT valid",
                                                                              meta["uncertainty"])]
    if meta.get("unify"):
        u, o = meta["unify"], meta["original"]
        lines.append("  union: %d -> %d faces, %d -> %d edges; valid as it comes: %s%s; volume %+.2e and area %+.2e of the original: %s" % (
            o["faces"], meta["faces"], o["edges"], meta["edges"], "yes" if u["valid_raw"] else "NO", "" if u["valid_raw"] else ", repaired by " + u["repair"],
            u.get("volume_rel") or 0, u.get("area_rel") or 0, "kept" if u["kept"] else "NOT kept (more than the uncertainty leaves open)"))
    lines.append("  candidates %d (%s), tried %d%s" % (meta["candidates"], ", ".join("%s %d" % kv for kv in sorted(meta["by_kind"].items())) or "none",
                                                      s["tried"], ", LOST %d" % s["lost"] if s["lost"] else ""))
    tests = list(s["all"])
    lines.append("  %-26s" % "class" + "".join("%18s" % t for t in tests))
    lines.append("  %-26s" % "all" + "".join("%18s" % cell(s["all"][t]) for t in tests))
    for field, title in (("chain_pct", "all, every chain once"), ("length_pct", "all, by length")):
        lines.append("  %-26s" % title + "".join("%18s" % ("-" if s["all"][t][field] is None else "%.1f%%" % s["all"][t][field]) for t in tests))
    for title, rows in (("edge ", s["by_kind"]), ("faces ", s["by_neighbours"])):
        for name, counts in rows.items():
            lines.append("  %-26s" % (title + name) + "".join("%18s" % cell(counts[t]) for t in tests))
    first = tests[0]
    for t, reasons in s["failures"].items():
        if reasons:
            lines.append("  failed %s: %s" % (t, "; ".join("%s %d" % kv for kv in list(reasons.items())[:shown])))
    res = s["residual"]
    if res["failed"]:
        lines.append("  residual of %s (%d failed): %s" % (first, res["failed"], "; ".join("%s %d (%.0f%%)" % (k, v, 100.0 * v / res["failed"]) for k, v in res["by_category"].items())))
        lines.append("    by faces: %s" % "; ".join("%s %d" % kv for kv in list(res["by_neighbours"].items())[:shown]))
    return "\n".join(lines)


def render_summary(runs, o):
    """One line per run and, for every label, the median and quartiles over the files of the rate of the first test."""
    first = "%s%g" % (o.ops[0], o.sizes[0])
    lines = ["%-40s %-18s %8s %8s %6s %8s %9s %9s" % ("file", "label", "faces", "edges", "tried", first, "clean", "valid")]
    for run in runs:
        s = run.get("summary")
        lines.append("%-40s %-18s %8s %8s %6s %8s %9s %9s" % (os.path.basename(run["file"])[:40], run["label"], run["meta"]["faces"] if run.get("meta") else "-",
                     run["meta"]["edges"] if run.get("meta") else "-", s["tried"] if s else "-", "-" if main_rate(run, first) is None else "%.1f%%" % main_rate(run, first),
                     "-" if not s or s["all"]["clean"]["pct"] is None else "%.1f%%" % s["all"]["clean"]["pct"],
                     "-" if not run.get("meta") else "yes" if run["meta"].get("valid") else "no"))
    labels = list(dict.fromkeys(run["label"] for run in runs))
    if len({r["file"] for r in runs}) > 1:
        for label in labels:
            rates = [main_rate(r, first) for r in runs if r["label"] == label and main_rate(r, first) is not None]
            q = quartiles(rates)
            if q:
                lines.append("%s over %d files, %s: quartiles %.1f / median %.1f / %.1f%%" % (label, len(rates), first, q[0], q[1], q[2]))
    return "\n".join(lines)


def options(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("step", nargs="+")
    ap.add_argument("--workers", type=int, default=4, help="processes at once (default 4; OpenCASCADE uses one thread each)")
    ap.add_argument("--sizes", default="1,0.2", help="chamfer distances and fillet radii, mm; the first one is the rate that counts (default 1,0.2)")
    ap.add_argument("--ops", default="chamfer", help="chamfer, fillet or both, comma separated (default chamfer; the fillet is slower)")
    ap.add_argument("--kinds", default=",".join(KINDS))
    ap.add_argument("--min-length", type=float, default=2.0, help="shortest edge tried, mm (default 2, as `probe_edit.py --clean`; 0 counts every sharp edge, the pieces of a cut chain too)")
    ap.add_argument("--min-angle", type=float, default=20.0, help="least bend between the two faces, degrees (default 20: the facets of a tessellated curve bend less)")
    ap.add_argument("--sample", type=int, default=0, help="edges tried per file, 0 = all of them (default 0)")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--timeout", type=float, default=30.0, help="seconds for one attempt (default 30)")
    ap.add_argument("--unify", action="store_true", help="also measure every file after ShapeUpgrade_UnifySameDomain")
    ap.add_argument("--unify-tol", default="1,4", help="with --unify: linear tolerances, multiples of the declared uncertainty (default 1,4: what the file claims to be exact to, and a margin)")
    ap.add_argument("--unify-angle", default="1e-3,1e-2", help="with --unify: angular tolerances, radians (default 1e-3,1e-2: 0.06 and 0.6 degrees; a bigger one flattens the facets of a curved surface)")
    ap.add_argument("--unify-timeout", type=float, default=900.0, help="with --unify: seconds for one union (default 900)")
    ap.add_argument("--uncertainty", type=float, help="the uncertainty of the files, mm, instead of the one they declare")
    ap.add_argument("--workdir", help="where the unified shapes are kept (default: a temporary folder, deleted at the end)")
    ap.add_argument("--quiet", action="store_true", help="no progress lines on the error output")
    ap.add_argument("--json", metavar="FILE")
    o = ap.parse_args(argv)
    o.sizes, o.ops, o.kinds = [float(s) for s in o.sizes.split(",")], o.ops.split(","), o.kinds.split(",")
    o.unify_tol, o.unify_angle = [float(s) for s in o.unify_tol.split(",")], [float(s) for s in o.unify_angle.split(",")]
    return o


def main():
    o = options()
    if not pe.HAVE_OCC:
        sys.exit("OpenCASCADE is not installed here (python3 -m venv venv && venv/bin/pip install cadquery-ocp)")
    own = o.workdir is None
    o.workdir = o.workdir or tempfile.mkdtemp(prefix="edit_kpi")
    os.makedirs(o.workdir, exist_ok=True)
    try:
        start = time.time()
        runs = measure(o.step, o)
    finally:
        if own:
            shutil.rmtree(o.workdir, ignore_errors=True)
    for run in runs:
        print(render(run))
    print(render_summary(runs, o))
    print("%.0f s" % (time.time() - start), file=sys.stderr)
    if o.json:
        keep = {k: v for k, v in vars(o).items() if k != "workdir"}
        with open(o.json, "w") as f:
            json.dump({"format": "solidify-edit-kpi", "version": 1, "options": keep, "runs": runs}, f, indent=1)
            f.write("\n")


if __name__ == "__main__":
    main()
