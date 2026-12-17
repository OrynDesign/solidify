#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""How far the vertices of an STL are from the faces of a STEP file, measured by OpenCASCADE.

`solidify convert` says "Deviation: ... mm at most, ... on average (distance from the vertices of the STL to the
result)" and the face report has the same numbers (`deviation`). This script measures that distance again with an
independent kernel: for each vertex of the STL, the shortest distance to the trimmed faces of the STEP file
(`BRepExtrema_DistShapeShape`), and prints the largest, the mean and the 95th and 99th percentile, with the vertices
that are farthest (and what the nearest point of the STEP is: the inside of a face of which surface, an edge, a
vertex). With `--report FILE` (the face report of the same conversion, `solidify convert --report`) it puts the
converter's numbers beside them and judges: the converter must not claim a largest deviation that is smaller than
the one measured here (by more than `--slack`, 1e-6 mm). Exit status 1 when it does, or when the STEP cannot be read.

Big models are sampled: `--max-vertices` (3000; 0 = all) random vertices (`--seed`), so the measured largest value
is a lower bound of the true one and the verdict can only fail, never wrongly pass on what it saw. `--budget` seconds
(900) stops the run early and says how many vertices it measured. Faster than one search over every face: the faces
whose bounding box, grown by `--margin` mm (0.05), holds the vertex are searched first, which gives the exact answer
whenever it is shorter than the margin; farther vertices fall back to a search over all faces.

Setup (once):   python3 -m venv venv && venv/bin/pip install cadquery-ocp numpy
Usage:          venv/bin/python scripts/check_distance.py model.stl model.step [--unit um|mm|cm|m|in|ft]
                    [--report faces.json] [--max-vertices 3000] [--seed 1] [--margin 0.05] [--budget 900]
                    [--slack 1e-6] [--json out.json]
The STL is read as `verify_step.py` reads it (binary or ASCII; 3MF and the others: convert to STL first). Distances are
in mm (OpenCASCADE reads every STEP unit as mm; `--unit` is the unit of the STL, as in `verify_step.py`).
"""
import argparse
import json
import math
import random
import sys
import time

import verify_step as vs

try:
    import numpy
    from OCP.BRep import BRep_Builder
    from OCP.BRepAdaptor import BRepAdaptor_Surface
    from OCP.BRepBndLib import BRepBndLib
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
    from OCP.BRepExtrema import BRepExtrema_DistShapeShape
    from OCP.Bnd import Bnd_Box
    from OCP.IFSelect import IFSelect_RetDone
    from OCP.STEPControl import STEPControl_Reader
    from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_VERTEX
    from OCP.TopoDS import TopoDS, TopoDS_Compound
    from OCP.gp import gp_Pnt
except ImportError:  # `percentile` and `judge` stay importable (scripts/test_check_distance.py)
    HAVE_OCC = False
else:
    HAVE_OCC = True


def percentile(sorted_values, p):
    """Nearest-rank percentile (p in 0..100) of an ascending list."""
    return sorted_values[min(len(sorted_values) - 1, max(0, int(math.ceil(p / 100.0 * len(sorted_values))) - 1))]


def judge(measured_max, claimed_max, slack):
    """True when the converter's claim holds: it is not smaller than what was measured, up to `slack`."""
    return claimed_max + slack >= measured_max


def support_of(dss):
    """What the nearest point of the STEP is: 'plane face', 'cylinder face', ..., 'edge' or 'vertex'."""
    shape = dss.SupportOnShape2(1)
    kind = shape.ShapeType()
    if kind == TopAbs_FACE:
        return BRepAdaptor_Surface(TopoDS.Face(shape), False).GetType().name.replace("GeomAbs_", "").lower() + " face"
    return "edge" if kind == TopAbs_EDGE else "vertex" if kind == TopAbs_VERTEX else "other"


def measure(shape, points, margin, budget):
    """[(distance, point, support)] for the points, in the order given, until the budget (seconds) is spent."""
    face_list, boxes = vs.unique(shape, TopAbs_FACE), []
    for face in face_list:
        box = Bnd_Box()
        BRepBndLib.Add_s(face, box)
        low, high = box.CornerMin(), box.CornerMax()
        boxes.append((low.X(), low.Y(), low.Z(), high.X(), high.Y(), high.Z()))
    boxes = numpy.array(boxes)  # xmin ymin zmin xmax ymax zmax
    lows, highs = boxes[:, :3] - margin, boxes[:, 3:] + margin
    everything = BRepExtrema_DistShapeShape()
    everything.LoadS2(shape)
    results, start = [], time.time()
    for point in points:
        if time.time() - start > budget:
            break
        vertex = BRepBuilderAPI_MakeVertex(gp_Pnt(*point)).Vertex()
        near = numpy.nonzero(numpy.all((lows <= point) & (point <= highs), axis=1))[0]
        best = None
        if len(near):
            compound, builder = TopoDS_Compound(), BRep_Builder()
            builder.MakeCompound(compound)
            for i in near:
                builder.Add(compound, face_list[i])
            local = BRepExtrema_DistShapeShape(vertex, compound)
            if local.IsDone() and local.Value() < margin:  # nearer than the margin: no face outside the box can beat it
                best = (local.Value(), support_of(local))
        if best is None:
            everything.LoadS1(vertex)
            everything.Perform()
            best = (everything.Value(), support_of(everything))
        results.append((best[0], point, best[1]))
    return results


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("stl")
    ap.add_argument("step")
    ap.add_argument("--unit", default="mm", choices=vs.MM_PER_UNIT)
    ap.add_argument("--report", metavar="FILE", help="the face report of the conversion (solidify convert --report)")
    ap.add_argument("--max-vertices", type=int, default=3000)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--margin", type=float, default=0.05)
    ap.add_argument("--budget", type=float, default=900.0)
    ap.add_argument("--slack", type=float, default=1e-6)
    ap.add_argument("--json", metavar="FILE")
    a = ap.parse_args()
    if not HAVE_OCC:
        sys.exit("OpenCASCADE and numpy are not installed here (python3 -m venv venv && venv/bin/pip install cadquery-ocp numpy)")
    scale = vs.MM_PER_UNIT[a.unit]
    vertices = sorted({tuple(c * scale for c in p) for triangle in vs.read_binary_stl(a.stl) for p in triangle})
    total = len(vertices)
    if a.max_vertices and total > a.max_vertices:
        random.Random(a.seed).shuffle(vertices)
        vertices = vertices[:a.max_vertices]
    reader = STEPControl_Reader()
    if reader.ReadFile(a.step) != IFSelect_RetDone:
        sys.exit("FAIL: OpenCASCADE cannot read %s" % a.step)
    reader.TransferRoots()
    results = measure(reader.OneShape(), vertices, a.margin, a.budget)
    distances = sorted(r[0] for r in results)
    out = {"format": "solidify-check-distance", "version": 1, "stl": a.stl, "step": a.step, "vertices": total,
           "measured": len(results), "max": distances[-1], "mean": sum(distances) / len(distances),
           "p95": percentile(distances, 95), "p99": percentile(distances, 99),
           "worst": [{"distance": d, "at": list(p), "support": s} for d, p, s in sorted(results, reverse=True)[:5]]}
    print("%s vs %s: %d of %d vertices measured%s" % (a.stl, a.step, len(results), total, "" if len(results) == len(vertices) else " (budget spent)"))
    print("  independent: max %.3e  mean %.3e  p95 %.3e  p99 %.3e  mm" % (out["max"], out["mean"], out["p95"], out["p99"]))
    for w in out["worst"]:
        print("  farthest: %.3e mm at (%.4f, %.4f, %.4f), nearest point of the STEP: %s" % ((w["distance"],) + tuple(w["at"]) + (w["support"],)))
    verdict = None
    if a.report:
        with open(a.report) as f:
            claimed = json.load(f)["deviation"]
        out["claimed"] = {k: claimed[k] for k in ("vertices", "max", "mean", "p95", "p99")}
        verdict = judge(out["max"], claimed["max"], a.slack)
        out["claim_holds"] = verdict
        print("  converter  : max %.3e  mean %.3e  p95 %.3e  p99 %.3e  mm (%d vertices)" % (claimed["max"], claimed["mean"], claimed["p95"], claimed["p99"], claimed["vertices"]))
        print("  %s: the converter's largest deviation is %s than the one measured here" % (
            "PASS" if verdict else "FAIL", "not smaller" if verdict else "smaller"))
    if a.json:
        with open(a.json, "w") as f:
            json.dump(out, f, indent=1)
            f.write("\n")
    sys.exit(0 if verdict in (None, True) else 1)


if __name__ == "__main__":
    main()
