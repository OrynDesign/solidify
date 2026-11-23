#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tries to chamfer and fillet the edges of a STEP file in OpenCASCADE, one edge at a time.

The question is "can a CAD tool edit this file?": the maintainer's tool (Autodesk Fusion) answers it
at the cost of his time, this probe answers a close one on a computer. For every candidate edge it runs
`BRepFilletAPI_MakeChamfer` and `BRepFilletAPI_MakeFillet`, each at the given sizes (default 1 mm and
0.2 mm), on that edge alone, and says whether it worked (the kernel is done AND the result is a valid
shape; a result that is done but invalid is counted apart, "+N inv, M fix" in the table: N invalid results, M of them
repaired by `ShapeFix_Shape`) or why not: the stripe status of the fillet (`StartsolFailure`, `WalkingFailure`, `TwistedSurface`,
...), an exception, a timeout, a crash. With every edge it lists the kind and the size of the two faces
that meet there (kind, area, number of edges, radius), so that a failure can be told to depend on
faces that are small, on faces that are triangles, or on the edge being cut in pieces (an arc of a
circle that is not a whole circle).

Candidates, by kind of curve: `circle` (circles and arcs), `line` (a straight edge), `polyline` (a
degree-1 B-spline: the way `solidify` writes a straight edge by default), `bspline` (degree 2 or more).
An edge is a candidate when exactly two faces meet at it, it is at least `--min-length` long and the faces
bend at least `--min-angle` degrees there (the angle between their normals: a seam or the inside of a
tessellated curved surface is not an edge anyone would chamfer). The sample is `--per-kind` edges of each
kind, drawn at random with `--seed` (0 = all of them; use the sample for a big model).

`--clean` replaces the tests by one count, for information: of the edges one would chamfer, how many are "clean",
that is, the chain of tangent edges that the kernel takes with the edge has at most `--max-chain` (3) edges and no
face along the chain is a triangle (three edges or fewer), with the distribution of the lengths of the chains. It is the
measure of how far the recognition is from edges that a CAD tool can chamfer; it does not need the chamfer to succeed.

Every attempt runs in a child process (fork) with a time limit `--timeout` seconds: a hang or a crash of
the kernel is one result, not the end of the run. shortcut: needs `fork` (Linux, macOS), not Windows.

Setup (once):   python3 -m venv venv && venv/bin/pip install cadquery-ocp
Usage:          venv/bin/python scripts/probe_edit.py part.step [more.step ...] [--sizes 1,0.2]
                    [--ops chamfer,fillet] [--kinds circle,line,polyline,bspline] [--min-length 2]
                    [--min-angle 20] [--per-kind 20] [--seed 1] [--timeout 30] [--json out.json]
                    [--clean [--max-chain 3]]
Sizes are in millimetres (OpenCASCADE reads every STEP unit as mm). Big files: run it through the team's
`heavy` wrapper and keep `--per-kind` small. Output: per file a table (tried/ok for each kind and test),
the failed edges, and the full detail as JSON with `--json` (format `solidify-probe-edit`, version 1).
Exit status 0, whatever the verdicts are (it measures, it does not judge).
"""
import argparse
import json
import math
import multiprocessing
import random
import sys
import time

try:
    from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Curve2d, BRepAdaptor_Surface
    from OCP.BRep import BRep_Tool
    from OCP.BRepCheck import BRepCheck_Analyzer
    from OCP.BRepFilletAPI import BRepFilletAPI_MakeChamfer, BRepFilletAPI_MakeFillet
    from OCP.BRepGProp import BRepGProp, BRepGProp_Face
    from OCP.GProp import GProp_GProps
    from OCP.IFSelect import IFSelect_RetDone
    from OCP.ShapeFix import ShapeFix_Shape
    from OCP.STEPControl import STEPControl_Reader
    from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE
    from OCP.TopExp import TopExp, TopExp_Explorer
    from OCP.TopoDS import TopoDS
    from OCP.gp import gp_Pnt, gp_Vec

    try:  # OpenCASCADE 8 (cadquery-ocp 8) keeps the indexed map of shapes in `collections`
        from OCP.TopTools import TopTools_IndexedMapOfShape as ShapeMap
    except ImportError:
        from OCP.collections import IndexedMap_TopoDS_Shape_TopTools_ShapeMapHasher as ShapeMap
except ImportError:  # the helpers below that need no kernel stay importable (scripts/test_probe_edit.py)
    HAVE_OCC = False
else:
    HAVE_OCC = True

KINDS = ("circle", "line", "polyline", "bspline")


def isolated(fn, timeout):
    """fn() in a forked child, at most `timeout` seconds: its result (a dict), or a failure that says
    how the child ended. Adds `seconds`."""
    ctx = multiprocessing.get_context("fork")
    rx, tx = ctx.Pipe(duplex=False)

    def child():
        try:
            tx.send(fn())
        except BaseException as ex:  # noqa: B902  (whatever the kernel throws is a verdict)
            tx.send({"ok": False, "reason": "%s: %s" % (type(ex).__name__, ex)})

    proc = ctx.Process(target=child)
    start = time.time()
    proc.start()
    tx.close()
    try:
        result = rx.recv() if rx.poll(timeout) else {"ok": False, "reason": "timeout after %g s" % timeout}
    except EOFError:
        result = {"ok": False, "reason": "crash: the kernel process died"}
    proc.terminate()  # SIGTERM kills a child stuck in the kernel too (Process.kill is Python 3.7+)
    proc.join()
    result["seconds"] = round(time.time() - start, 3)
    return result


def attempt(shape, edge, op, size):
    """One chamfer or fillet of `size` mm on `edge` alone: {"ok": bool, "done": the kernel finished, "fixable": ShapeFix repairs an invalid result, "reason": text if not ok,
    "contour": {kind of edge: how many}}. ok = done and the result is a valid shape."""
    maker = (BRepFilletAPI_MakeChamfer if op == "chamfer" else BRepFilletAPI_MakeFillet)(shape)
    maker.Add(size, edge)
    maker.Build()
    # the contour is the chain of tangent edges the kernel took with the edge (a circle cut in pieces: several)
    result = {"contour": {}, "done": bool(maker.IsDone())}
    for j in range(1, maker.NbEdges(1) + 1 if maker.NbContours() else 1):  # before Build NbEdges(1) crashes
        kind = edge_kind(BRepAdaptor_Curve(maker.Edge(1, j)))
        result["contour"][kind] = result["contour"].get(kind, 0) + 1
    if not result["done"]:
        result["reason"] = "not done (the kernel gives no reason)"
        if op == "fillet" and maker.NbFaultyContours():
            result["reason"] = "; ".join(maker.StripeStatus(maker.FaultyContour(i)).name.replace("ChFiDS_", "")
                                         for i in range(1, maker.NbFaultyContours() + 1))
    elif not BRepCheck_Analyzer(maker.Shape()).IsValid():
        fixer = ShapeFix_Shape(maker.Shape())  # does the usual repair make it valid? (some CAD tools heal on their own)
        fixer.Perform()
        result["fixable"] = bool(BRepCheck_Analyzer(fixer.Shape()).IsValid())
        result["reason"] = "done, but the result is not a valid shape (%s by ShapeFix)" % ("repaired" if result["fixable"] else "not repaired")
    result["ok"] = "reason" not in result
    return result


def sub_shapes(shape, kind):
    found = ShapeMap()
    TopExp.MapShapes_s(shape, kind, found)
    return found


def mass(shape, face):
    props = GProp_GProps()
    (BRepGProp.SurfaceProperties_s if face else BRepGProp.LinearProperties_s)(shape, props)
    return props.Mass()


def face_info(face):
    surface = BRepAdaptor_Surface(face, False)
    info = {"kind": surface.GetType().name.replace("GeomAbs_", "").lower(), "area": round(mass(face, True), 4),
            "edges": sub_shapes(face, TopAbs_EDGE).Extent()}
    kind = info["kind"]
    if kind == "cylinder":
        info["radius"] = round(surface.Cylinder().Radius(), 4)
    elif kind == "cone":
        info["radius"], info["half_angle_deg"] = round(surface.Cone().RefRadius(), 4), round(math.degrees(surface.Cone().SemiAngle()), 3)
    elif kind == "sphere":
        info["radius"] = round(surface.Sphere().Radius(), 4)
    elif kind == "torus":
        info["radius"], info["tube_radius"] = round(surface.Torus().MajorRadius(), 4), round(surface.Torus().MinorRadius(), 4)
    return info


def circle_fit(circle, surface):
    """How a circle edge sits on the geometry of a face: the distance of its centre from the plane (or from
    the axis of the cylinder, cone or torus) and the angle between its axis and the plane's normal (or the
    surface's axis). All zero when the circle lies on the surface as a CAD would have made it."""
    name = surface.GetType().name.replace("GeomAbs_", "")
    geometry = {"Plane": surface.Plane, "Cylinder": surface.Cylinder, "Cone": surface.Cone, "Torus": surface.Torus}.get(name)
    if geometry is None:
        return None
    axis, origin = geometry().Axis(), geometry().Location()
    along = gp_Vec(axis.Direction())
    offset = gp_Vec(origin, circle.Location())
    distance = abs(offset.Dot(along)) if name == "Plane" else offset.Crossed(along).Magnitude()
    tilt = math.degrees(gp_Vec(circle.Axis().Direction()).Angle(along))
    return {"offset_mm": round(distance, 7), "tilt_deg": round(min(tilt, 180.0 - tilt), 6)}


def normal_at_edge(edge, face):
    """Outward unit normal of `face` at the middle of `edge` (None where it is singular)."""
    pcurve = BRepAdaptor_Curve2d(edge, face)
    uv = pcurve.Value((pcurve.FirstParameter() + pcurve.LastParameter()) / 2)
    point, normal = gp_Pnt(), gp_Vec()
    BRepGProp_Face(face).Normal(uv.X(), uv.Y(), point, normal)
    return None if normal.Magnitude() < 1e-12 else (normal.X() / normal.Magnitude(), normal.Y() / normal.Magnitude(), normal.Z() / normal.Magnitude())


def edge_kind(curve):
    name = curve.GetType().name.replace("GeomAbs_", "")
    if name == "Line":
        return "line"
    if name == "Circle":
        return "circle"
    if name in ("BSplineCurve", "BezierCurve"):
        return "polyline" if name == "BSplineCurve" and curve.Degree() == 1 else "bspline"
    return "other"


def load(path):
    """(shape, edge map, face map, faces_of) of a STEP file: faces_of maps an edge index to the set of the
    indices of the distinct faces it bounds."""
    reader = STEPControl_Reader()
    if reader.ReadFile(path) != IFSelect_RetDone:
        raise SystemExit("OpenCASCADE cannot read %s" % path)
    reader.TransferRoots()
    return index(reader.OneShape())


def index(shape):
    """What `load` returns for a shape that is already in memory."""
    edge_map, face_map = sub_shapes(shape, TopAbs_EDGE), sub_shapes(shape, TopAbs_FACE)
    faces_of = {}
    for i in range(1, face_map.Extent() + 1):
        explorer = TopExp_Explorer(face_map.FindKey(i), TopAbs_EDGE)
        while explorer.More():
            faces_of.setdefault(edge_map.FindIndex(explorer.Current()), set()).add(i)
            explorer.Next()
    return shape, edge_map, face_map, faces_of


def candidates(edge_map, faces_of, kinds, min_length):
    """The edges by kind that pass the cheap filters: two faces, not degenerated, long enough."""
    pool = {k: [] for k in KINDS}
    for i in range(1, edge_map.Extent() + 1):
        edge = TopoDS.Edge(edge_map.FindKey(i))
        if len(faces_of.get(i, ())) != 2 or BRep_Tool.Degenerated_s(edge):
            continue
        kind = edge_kind(BRepAdaptor_Curve(edge))
        if kind in kinds and mass(edge, False) >= min_length:
            pool[kind].append(i)
    return pool


def bend_of(edge, fa, fb):
    """The angle in degrees between the outward normals of two faces at the middle of their edge (None where singular)."""
    na, nb = normal_at_edge(edge, fa), normal_at_edge(edge, fb)
    return None if na is None or nb is None else math.degrees(math.acos(max(-1.0, min(1.0, sum(x * y for x, y in zip(na, nb))))))


def probe(path, sizes=(1.0, 0.2), ops=("chamfer", "fillet"), kinds=KINDS, min_length=2.0, min_angle=20.0,
          per_kind=20, seed=1, timeout=30.0):
    """The report (a dict, JSON-able) of one STEP file."""
    shape, edge_map, face_map, faces_of = load(path)
    pool = candidates(edge_map, faces_of, kinds, min_length)
    rng = random.Random(seed)
    tests = ["%s%g" % (op, size) for op in ops for size in sizes]
    report = {"format": "solidify-probe-edit", "version": 1, "file": path, "faces": face_map.Extent(),
              "edges": edge_map.Extent(), "options": {"sizes_mm": list(sizes), "min_length": min_length, "min_angle": min_angle,
              "per_kind": per_kind, "seed": seed, "timeout": timeout}, "pool": {k: len(v) for k, v in pool.items()},
              "rejected_by_angle": {}, "edges_tried": []}
    for kind in kinds:
        order = pool[kind][:]
        rng.shuffle(order)
        taken, rejected = [], 0
        for i in order:
            if per_kind and len(taken) >= per_kind:
                break
            edge = TopoDS.Edge(edge_map.FindKey(i))
            fa, fb = (TopoDS.Face(face_map.FindKey(f)) for f in sorted(faces_of[i]))
            bend = bend_of(edge, fa, fb)
            if bend is not None and bend < min_angle:
                rejected += 1
                continue
            curve = BRepAdaptor_Curve(edge)
            middle = curve.Value((curve.FirstParameter() + curve.LastParameter()) / 2)
            entry = {"edge": i, "kind": kind, "length": round(mass(edge, False), 4), "at": [round(middle.X(), 4), round(middle.Y(), 4), round(middle.Z(), 4)],
                     "bend_deg": None if bend is None else round(bend, 2), "faces": [face_info(fa), face_info(fb)], "tests": {}}
            if kind == "circle":
                entry["radius"] = round(curve.Circle().Radius(), 4)
                entry["arc_deg"] = round(math.degrees(curve.LastParameter() - curve.FirstParameter()), 2)
                for info, face in zip(entry["faces"], (fa, fb)):
                    info["circle_fit"] = circle_fit(curve.Circle(), BRepAdaptor_Surface(face, False))
            elif kind in ("polyline", "bspline"):
                entry["degree"], entry["poles"] = curve.Degree(), curve.NbPoles()
            for op in ops:
                for size in sizes:
                    entry["tests"]["%s%g" % (op, size)] = isolated(lambda: attempt(shape, edge, op, size), timeout)
            taken.append(entry)
        report["rejected_by_angle"][kind] = rejected
        report["edges_tried"] += sorted(taken, key=lambda e: e["edge"])
    report["summary"] = summarize(report["edges_tried"], tests, kinds)
    return report


def chain_of(shape, edge, size, edge_map, face_map, faces_of):
    """The tangent chain that a chamfer of `edge` takes with it: the indices of its edges, the number of
    faces on either side of the chain that have at most three edges, and the length of the chain in mm."""
    maker = BRepFilletAPI_MakeChamfer(shape)
    maker.Add(size, edge)
    maker.Build()  # the contour exists only after Build; NbEdges(1) before it crashes
    members = [edge_map.FindIndex(maker.Edge(1, j)) for j in range(1, maker.NbEdges(1) + 1)] if maker.NbContours() else []
    faces = set().union(*[faces_of.get(i, set()) for i in members]) if members else set()
    return {"members": members, "chain_mm": round(maker.Length(1), 3) if members else 0.0, "ok": True,
            "triangles": sum(1 for f in faces if sub_shapes(face_map.FindKey(f), TopAbs_EDGE).Extent() <= 3)}


def clean_edges(path, size=1.0, min_length=2.0, min_angle=20.0, max_chain=3, timeout=30.0, kinds=KINDS):
    """How many of the edges one would chamfer (two faces, `min_length` mm long, bending `min_angle` degrees or
    more) are clean: the chain that the kernel takes with the edge has at most `max_chain` edges and none of the
    faces along it is a triangle (three edges or fewer). Information only: the progress of the recognition, not
    a verdict of the kernel. Edges of one chain share it (the chain is computed once). Returns a JSON-able dict."""
    shape, edge_map, face_map, faces_of = load(path)
    pool = candidates(edge_map, faces_of, kinds, min_length)
    sharp = {}  # edge index -> kind, for the edges that bend enough
    for kind in kinds:
        for i in pool[kind]:
            edge = TopoDS.Edge(edge_map.FindKey(i))
            fa, fb = (TopoDS.Face(face_map.FindKey(f)) for f in sorted(faces_of[i]))
            bend = bend_of(edge, fa, fb)
            if bend is None or bend >= min_angle:
                sharp[i] = kind
    rows = {}
    for i, kind in sorted(sharp.items()):
        if i in rows:
            continue
        edge = TopoDS.Edge(edge_map.FindKey(i))
        result = isolated(lambda: chain_of(shape, edge, size, edge_map, face_map, faces_of), timeout)
        members = result.get("members") or []
        for j in members or [i]:
            if j in sharp and j not in rows:
                rows[j] = {"kind": sharp[j], "chain": len(members) if members else None, "triangles": result.get("triangles"),
                           "chain_mm": result.get("chain_mm")}
    buckets = [("1", 1, 1), ("2", 2, 2), ("3", 3, 3), ("4-5", 4, 5), ("6-10", 6, 10), ("11-30", 11, 30), ("31+", 31, 10 ** 9)]
    summary = {"candidates": len(rows), "clean": 0, "chain_edges": {b[0]: 0 for b in buckets}, "unknown": 0, "with_triangles": 0, "by_kind": {}}
    for row in rows.values():
        kind = summary["by_kind"].setdefault(row["kind"], {"candidates": 0, "clean": 0})
        kind["candidates"] += 1
        if row["chain"] is None:
            summary["unknown"] += 1
            continue
        for name, low, high in buckets:
            if low <= row["chain"] <= high:
                summary["chain_edges"][name] += 1
        summary["with_triangles"] += row["triangles"] > 0
        if row["chain"] <= max_chain and row["triangles"] == 0:
            summary["clean"] += 1
            kind["clean"] += 1
    summary["pct"] = round(100.0 * summary["clean"] / len(rows), 1) if rows else None
    return {"format": "solidify-clean-edges", "version": 1, "file": path, "options": {"size_mm": size, "min_length": min_length,
            "min_angle": min_angle, "max_chain": max_chain}, "summary": summary,
            "edges": [dict(row, edge=i) for i, row in sorted(rows.items())]}


def render_clean(report):
    s = report["summary"]
    return "%s: %d chamfer-able edges, %d clean (chain of %d edges at most, no triangle along it) = %s%%; with a triangle along the chain %d, unknown %d\n  chain length in edges: %s\n  by kind: %s" % (
        report["file"], s["candidates"], s["clean"], report["options"]["max_chain"], s["pct"], s["with_triangles"], s["unknown"],
        "  ".join("%s: %d" % kv for kv in s["chain_edges"].items()),
        "  ".join("%s %d/%d" % (k, v["clean"], v["candidates"]) for k, v in sorted(s["by_kind"].items())))


def summarize(entries, tests, kinds):
    """tried and ok for each kind and test, the percentage of each test, and the failed attempts."""
    def count(rows, test):
        ok = sum(1 for e in rows if e["tests"][test]["ok"])
        done = sum(1 for e in rows if e["tests"][test].get("done"))  # done and not ok: the result is not valid
        fixable = sum(1 for e in rows if e["tests"][test].get("fixable"))
        return {"tried": len(rows), "done": done, "fixable": fixable, "ok": ok, "pct": round(100.0 * ok / len(rows), 1) if rows else None}

    by_kind = {k: {t: count([e for e in entries if e["kind"] == k], t) for t in tests} for k in kinds}
    return {"by_test": {t: count(entries, t) for t in tests}, "by_kind": by_kind,
            "failed": [{"edge": e["edge"], "kind": e["kind"], "test": t, "reason": r["reason"], "length": e["length"], "contour": r.get("contour"),
                        "faces": ["%s area=%g edges=%d" % (f["kind"], f["area"], f["edges"]) for f in e["faces"]]}
                       for e in entries for t, r in e["tests"].items() if not r["ok"]]}


def render(report, shown=25):
    tests = list(report["summary"]["by_test"])
    lines = ["%s: %d faces, %d edges; pool %s; rejected by angle %s" % (report["file"], report["faces"], report["edges"],
             report["pool"], report["rejected_by_angle"]), "%-9s" % "ok/tried" + "".join("%22s" % t for t in tests)]
    for kind, row in report["summary"]["by_kind"].items():
        lines.append("%-9s" % kind + "".join("%22s" % ("%d/%d" % (row[t]["ok"], row[t]["tried"]) + (" (+%d inv, %d fix)" % (row[t]["done"] - row[t]["ok"], row[t]["fixable"]) if row[t]["done"] > row[t]["ok"] else "")) for t in tests))
    lines.append("%-9s" % "all" + "".join("%22s" % ("%(ok)d/%(tried)d = %(pct)s%%" % report["summary"]["by_test"][t]
                                                    if report["summary"]["by_test"][t]["tried"] else "-") for t in tests))
    lines.append("%-9s" % "ok+fix" + "".join("%22s" % ("%d/%d" % (report["summary"]["by_test"][t]["ok"] + report["summary"]["by_test"][t]["fixable"],
                                                              report["summary"]["by_test"][t]["tried"])) for t in tests))
    failed = report["summary"]["failed"]
    for f in failed[:shown]:
        lines.append("  FAIL edge %d (%s, %.2f mm) %s: %s | %s | chain %s" % (f["edge"], f["kind"], f["length"], f["test"], f["reason"],
                     " / ".join(f["faces"]), ",".join("%d %s" % (n, k) for k, n in sorted((f["contour"] or {}).items())) or "-"))
    if len(failed) > shown:
        lines.append("  ... and %d more failed attempts (all in the JSON)" % (len(failed) - shown))
    return "\n".join(lines)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("step", nargs="+")
    ap.add_argument("--sizes", default="1,0.2", help="chamfer distances and fillet radii, mm (default 1,0.2)")
    ap.add_argument("--ops", default="chamfer,fillet")
    ap.add_argument("--kinds", default=",".join(KINDS))
    ap.add_argument("--min-length", type=float, default=2.0, help="shortest edge tried, mm (default 2)")
    ap.add_argument("--min-angle", type=float, default=20.0, help="least bend between the two faces, degrees (default 20)")
    ap.add_argument("--per-kind", type=int, default=20, help="edges tried of each kind, 0 = all (default 20)")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--timeout", type=float, default=30.0, help="seconds for one attempt (default 30)")
    ap.add_argument("--clean", action="store_true", help="instead of the tests, count the clean chamfer-able edges (see clean_edges)")
    ap.add_argument("--max-chain", type=int, default=3, help="with --clean: most edges in a clean chain (default 3)")
    ap.add_argument("--json", metavar="FILE")
    a = ap.parse_args()
    if not HAVE_OCC:
        sys.exit("OpenCASCADE is not installed here (python3 -m venv venv && venv/bin/pip install cadquery-ocp)")
    reports = []
    for path in a.step:
        if a.clean:
            reports.append(clean_edges(path, float(a.sizes.split(",")[0]), a.min_length, a.min_angle, a.max_chain, a.timeout, a.kinds.split(",")))
            print(render_clean(reports[-1]), flush=True)
            continue
        reports.append(probe(path, [float(s) for s in a.sizes.split(",")], a.ops.split(","), a.kinds.split(","), a.min_length,
                             a.min_angle, a.per_kind, a.seed, a.timeout))
        print(render(reports[-1]), flush=True)
    if a.json:
        with open(a.json, "w") as f:
            json.dump(reports[0] if len(reports) == 1 else {"files": reports}, f, indent=1)
            f.write("\n")


if __name__ == "__main__":
    main()
