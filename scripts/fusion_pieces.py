#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""How many pieces our STEP file has for each true face of the CAD original, and where the damage is, WITHOUT running Fusion.

The diagnosis of 4 December 2026 (`doc/design/rounds-design.md`): the flat faces come back whole, the cones and cylinders in a few pieces,
and what is left is a handful of HEAPS of triangles per part, each the facets of one small, strongly curved true face (a torus, a sphere,
a free-form patch) that the program leaves as hundreds of faces. This script measures exactly that, in a few seconds, as a before/after
indicator for any change of the program and as a check of the gate. It joins the two scripts that found it (`frag.py`, `clusters.py`).

    venv/bin/python -I scripts/fusion_pieces.py ORIGINAL.step OURS.step [--json FILE] [--top 12] [--min-heap 20]
    venv/bin/python -I scripts/fusion_pieces.py --kit KIT_DIR [--variant ours] [--json FILE] [--jobs N] [-v]    (`NAME__original.step` and `NAME__ours.step`)
    venv/bin/python -I scripts/fusion_pieces.py --dir OURS_DIR --originals ORIG_DIR [--json FILE] [--jobs N] [-v]    (`NAME.step` in each folder)
    venv/bin/python -I scripts/fusion_pieces.py --compare OLD.json NEW.json    (exit status 1 if a part got WORSE)

What it prints for a pair (the ORIGINAL comes first, as in the kits; `fusion_metrics.py` takes OURS first):
* by KIND OF TRUE FACE (plane, cylinder, cone, torus, sphere, free = any other surface): `faces` of the original, `pieces` of ours under them,
  `per face`, `broken` (true faces with 2 or more pieces), `empty` (true faces with none: ours covers them with a face whose point is under a
  neighbour, or lacks them) and the `area` of the original. A face of ours is counted under the true face NEAREST to a point ON it
  (`fusion_classes.Step.inside`: the middle of its area where the face holds it, else a point of its parameters or of its mesh; the boxes
  of the true faces choose the candidates; no length in the rule). The first version (`frag.py`) took the centre of mass, which for a ring or a
  face with holes lies in the hole: in a plate with a hole it is as near to the wall of the hole as to the ring itself;
* `excess`: the pieces beyond the first of every true face (0 where each true face is one face of ours or none): the one number to compare;
  `unplaced` is the faces of ours with no true face to count under (a file that is not of this original);
* the HEAPS: sets of faces of ours with 3 edges or fewer (a triangle is the least a face can be; every edge of a face is counted, a seam twice)
  joined by edges that two faces share. Those of `--min-heap` faces (20: a corner of a chamfer is 1-4, a surface left as facets is hundreds)
  are listed with their size, their area and the true faces under them (kind, area, pieces in the heap). `tiny` is the number of faces
  with 3 edges or fewer and `loose` those that are in no such heap (crumbs);
* the `--top` true faces with the most pieces, and the kinds of face of ours that make them.

In a kit or a folder each part gets a line and the totals by kind of true face; `-v` prints the full report of every part. `--compare` prints the
totals of both runs and the difference, then the parts that changed, and `WORSE` on those whose `excess`, heaps or faces in heaps went up (or
that could not be read now and could before). Everything is in the JSON of `--json`. Needs OpenCASCADE and numpy (`doc/building.md`).
"""
import argparse
import collections
import json
import math
import multiprocessing
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fusion_classes as fcl  # noqa: E402

if fcl.HAVE_OCC:
    import numpy as np
    from OCP.BRep import BRep_Tool
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
    from OCP.BRepClass import BRepClass_FaceClassifier
    from OCP.BRepExtrema import BRepExtrema_DistShapeShape
    from OCP.BRepTools import BRepTools
    from OCP.GeomAPI import GeomAPI_ProjectPointOnSurf
    from OCP.TopAbs import TopAbs_EDGE, TopAbs_OUT
    from OCP.TopExp import TopExp_Explorer
    from OCP.gp import gp_Pnt, gp_Pnt2d

MIN_HEAP = 20  # faces: a corner of a chamfer is 1 to 4 triangles, a surface left as facets is hundreds
TINY = 3  # edges: a triangle, the least a face can have
KINDS = ("plane", "cylinder", "cone", "torus", "sphere", "free")
SCALARS = ("faces", "true_faces", "excess", "broken", "empty", "heaps", "heap_faces", "tiny", "loose", "unplaced")
WATCHED = ("excess", "heaps", "heap_faces")  # a part that goes up in one of these is WORSE


def kind(step, i):
    k = step.kind(i)
    return "free" if k in ("bspline", "other") else k


def edge_uses(face):
    n, e = 0, TopExp_Explorer(face, TopAbs_EDGE)
    while e.More():
        n += 1
        e.Next()
    return n


def nearest(original, point, projectors):
    """The face of `original` nearest to `point`, like `fusion_classes.Step.locate` (which measures the exact distance to every face whose box
    is near: 19 ms a point on the faces of a print bed, minutes for a part of 10000 faces) but faster: a face is never nearer than its whole
    surface, so the candidates go in the order of that distance and the first whose surface point is inside its edges ends the search; only
    a face with a nearer surface than the best so far is measured exactly. `projectors` keeps one projector for each face between points
    (a B-spline surface takes 5 ms to set up and a fraction of it to project onto). None where no face box is near."""
    p, vertex = np.array(point), BRepBuilderAPI_MakeVertex(gp_Pnt(*point)).Vertex()
    for tolerance in (1e-4, 1e-3, 1e-2, 1e-1):
        slack = tolerance * original.diagonal
        near = np.nonzero(np.all(original._boxes[:, :3] - slack <= p, axis=1) & np.all(original._boxes[:, 3:] + slack >= p, axis=1))[0]
        if len(near):
            break
    else:
        return None
    onto = []
    for j in near:
        if j not in projectors:
            projectors[j] = GeomAPI_ProjectPointOnSurf()
            projectors[j].Init(BRep_Tool.Surface_s(original.faces[j]), *BRepTools.UVBounds_s(original.faces[j]))  # inside the box of the face's parameters: nearer to it
        found = projectors[j]
        found.Perform(gp_Pnt(*point))
        onto.append((found.LowerDistance() if found.NbPoints() else 0.0, int(j), found.LowerDistanceParameters() if found.NbPoints() else None))
    best, found = float("inf"), None
    for d, j, uv in sorted(onto, key=lambda c: c[:2]):
        if d >= best:
            break
        if uv is not None and BRepClass_FaceClassifier(original.faces[j], gp_Pnt2d(*uv), 1e-9).State() != TopAbs_OUT:
            best, found = d, j
        else:  # off the face, or a surface whose parameters are not the face's (a periodic one): the exact distance
            exact = BRepExtrema_DistShapeShape(vertex, original.faces[j])
            if exact.IsDone() and exact.Value() < best:
                best, found = exact.Value(), j
    return found


def heaps_of(ours, tiny, under, original, min_heap):
    """The heaps (sets of tiny faces joined by shared edges) of `min_heap` faces or more, largest first."""
    parent = {i: i for i in tiny}

    def root(i):
        while parent[i] != i:
            parent[i] = parent[parent[i]]
            i = parent[i]
        return i

    for _, a, b in ours.edges():
        if a in tiny and b in tiny:
            parent[root(a)] = root(b)
    groups = collections.defaultdict(list)
    for i in tiny:
        groups[root(i)].append(i)
    found = []
    for g in sorted((g for g in groups.values() if len(g) >= min_heap), key=len, reverse=True):
        box = ours._boxes[g]
        size = float(math.dist(box[:, :3].min(axis=0), box[:, 3:].max(axis=0)))
        count = collections.Counter(under[i] for i in g if i in under)
        found.append({"faces": len(g), "area": sum(ours.area(i) for i in g), "size": size, "true_faces": len(count),
                      "under": [{"kind": kind(original, j), "area": original.area(j), "pieces": n} for j, n in count.most_common(3)]})
    return found


def measure(original, ours, min_heap=MIN_HEAP, top=12):
    """The numbers of the module docstring for two `fusion_classes.Step`: a dict of `SCALARS`, `types`, `worst` and `heaps`."""
    under, unplaced, projectors = {}, 0, {}
    for i in range(len(ours.faces)):
        point = ours.inside(i)
        j = nearest(original, point, projectors) if point else None
        if j is None:
            unplaced += 1
        else:
            under[i] = j
    pieces = collections.defaultdict(list)
    for i, j in under.items():
        pieces[j].append(i)
    types = {k: {"faces": 0, "pieces": 0, "broken": 0, "empty": 0, "area": 0.0} for k in KINDS}
    for j in range(len(original.faces)):
        t, n = types[kind(original, j)], len(pieces.get(j, ()))
        t["faces"] += 1
        t["pieces"] += n
        t["broken"] += n > 1
        t["empty"] += n == 0
        t["area"] += original.area(j)
    worst = []
    for j, ids in sorted(pieces.items(), key=lambda kv: -len(kv[1]))[:top]:
        if len(ids) > 1:
            worst.append({"kind": kind(original, j), "area": original.area(j), "at": original.inside(j), "pieces": len(ids),
                          "kinds": dict(collections.Counter(kind(ours, i) for i in ids))})
    tiny = {i for i in range(len(ours.faces)) if edge_uses(ours.faces[i]) <= TINY}
    heaps = heaps_of(ours, tiny, under, original, min_heap)
    held = sum(h["faces"] for h in heaps)
    out = {"faces": len(ours.faces), "true_faces": len(original.faces), "diagonal": original.diagonal,
           "excess": sum(len(ids) - 1 for ids in pieces.values()), "broken": sum(t["broken"] for t in types.values()),
           "empty": sum(t["empty"] for t in types.values()), "heaps": len(heaps), "heap_faces": held, "tiny": len(tiny),
           "loose": len(tiny) - held, "unplaced": unplaced}
    out.update(types=types, worst=worst, heaps_list=heaps)
    return out


def work(task):
    name, original, ours, min_heap, top = task
    try:
        return name, measure(fcl.Step.read(original), fcl.Step.read(ours), min_heap, top)
    except Exception as e:  # one unreadable file must not lose the others
        return name, {"error": "%s: %s" % (type(e).__name__, e)}


def run(tasks, jobs):
    if jobs <= 1:
        return dict(work(t) for t in tasks)
    with multiprocessing.get_context("fork").Pool(jobs, maxtasksperchild=1) as pool:
        return dict(pool.map(work, tasks, chunksize=1))


def report(name, m):
    print("== %s" % name)
    print("ours %d faces, original %d; excess %d, broken %d, empty %d, unplaced %d" % tuple(m[k] for k in ("faces", "true_faces", "excess", "broken", "empty", "unplaced")))
    print("true faces by kind:    faces  pieces  per face  broken  empty  area mm2")
    for k, t in m["types"].items():
        if t["faces"]:
            print("  %-8s %12d %7d %9.1f %7d %6d %9.1f" % (k, t["faces"], t["pieces"], t["pieces"] / t["faces"], t["broken"], t["empty"], t["area"]))
    print("heaps of triangles (3 edges or fewer, joined by edges): %d holding %d faces; faces with 3 edges or fewer %d, loose %d" % (m["heaps"], m["heap_faces"], m["tiny"], m["loose"]))
    for h in m["heaps_list"]:
        print("  %5d faces, %5.1f mm, %7.2f mm2, on %d true faces: %s" % (h["faces"], h["size"], h["area"], h["true_faces"], ", ".join("%s %.1f mm2 (%d)" % (u["kind"], u["area"], u["pieces"]) for u in h["under"])))
    if m["worst"]:
        print("the true faces with most pieces:")
        for w in m["worst"]:
            print("  %-8s area %8.2f at (%.0f,%.0f,%.0f): %5d pieces %s" % ((w["kind"], w["area"]) + tuple(w["at"]) + (w["pieces"], w["kinds"])))


def part_line(name, m):
    return "%-44s" % name[:44] + (" ERROR " + m["error"] if "error" in m else "".join(" %*d" % (max(len(k), 6), m[k]) for k in SCALARS))


def table(parts, verbose):
    good = {n: m for n, m in parts.items() if "error" not in m}
    if verbose:
        for n, m in good.items():
            report(n, m)
        print()
    print("%-44s" % "part" + "".join(" %*s" % (max(len(k), 6), k) for k in SCALARS))
    for n in sorted(parts):
        print(part_line(n, parts[n]))
    if len(good) > 1:
        print(part_line("ALL", {k: sum(m[k] for m in good.values()) for k in SCALARS}))
    print("\ntrue faces of all the parts by kind:   faces  pieces  per face  broken  empty  area mm2")
    for k in KINDS:
        t = {f: sum(m["types"][k][f] for m in good.values()) for f in ("faces", "pieces", "broken", "empty", "area")}
        if t["faces"]:
            print("  %-8s %12d %7d %9.1f %7d %6d %9.1f" % (k, t["faces"], t["pieces"], t["pieces"] / t["faces"], t["broken"], t["empty"], t["area"]))


def compare(old_path, new_path):
    old, new = ({}, {})
    for parts, path in ((old, old_path), (new, new_path)):
        with open(path, encoding="utf-8") as f:
            parts.update(json.load(f)["parts"])
    for n in sorted(set(old) ^ set(new)):
        print("only in one file, left out: %s" % n, file=sys.stderr)
    names = sorted(set(old) & set(new))
    ok = [n for n in names if "error" not in old[n] and "error" not in new[n]]
    print("old: %s\nnew: %s\n%d parts in both, measured:" % (old_path, new_path, len(ok)))
    print("%-26s %10s %10s %10s" % ("", "old", "new", "difference"))
    for k in SCALARS:
        a, b = sum(old[n][k] for n in ok), sum(new[n][k] for n in ok)
        print("%-26s %10d %10d %+10d" % (k, a, b, b - a))
    for k in KINDS:
        for f in ("pieces", "broken"):
            a, b = (sum(p[n]["types"][k][f] for n in ok) for p in (old, new))
            if a or b:
                print("%-26s %10d %10d %+10d" % ("%s %s" % (k, f), a, b, b - a))
    worse = 0
    print("\nparts that changed (difference new - old):")
    print("%-44s" % "part" + "".join(" %*s" % (max(len(k), 6), k) for k in SCALARS))
    for n in names:
        if "error" in new[n]:
            worse += "error" not in old[n]
            print("%-44s ERROR %s%s" % (n[:44], new[n]["error"], "" if "error" in old[n] else "  WORSE: it was readable before"))
        elif "error" not in old[n] and any(old[n][k] != new[n][k] for k in SCALARS):
            bad = any(new[n][k] > old[n][k] for k in WATCHED)
            worse += bad
            print("%-44s" % n[:44] + "".join(" %+*d" % (max(len(k), 6) - 1, new[n][k] - old[n][k]) for k in SCALARS) + ("  WORSE" if bad else ""))
    print("\nWORSE parts: %d (excess, heaps or faces in heaps went up)" % worse if worse else "\nno part is worse (excess, heaps, faces in heaps)")
    return worse == 0


def pairs_of(a):
    if a.kit:
        suffix = "__%s.step" % a.variant
        names = sorted(f[: -len("__original.step")] for f in os.listdir(a.kit) if f.endswith("__original.step") and os.path.exists(os.path.join(a.kit, f[: -len("__original.step")] + suffix)))
        return [(n, os.path.join(a.kit, n + "__original.step"), os.path.join(a.kit, n + suffix)) for n in names]
    ours = {f[:-5] for f in os.listdir(a.dir) if f.endswith(".step")}
    orig = {f[:-5] for f in os.listdir(a.originals) if f.endswith(".step")}
    for n in sorted(ours ^ orig):
        print("only in one folder, left out: %s" % n, file=sys.stderr)
    return [(n, os.path.join(a.originals, n + ".step"), os.path.join(a.dir, n + ".step")) for n in sorted(ours & orig)]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("files", nargs="*", help="ORIGINAL.step OURS.step")
    ap.add_argument("--kit", help="folder of the kit: NAME__original.step next to NAME__VARIANT.step")
    ap.add_argument("--variant", default="ours", help="with --kit: which file of the part (ours, nurbs, blends, planar...)")
    ap.add_argument("--dir", help="folder of our files NAME.step (with --originals)")
    ap.add_argument("--originals", help="with --dir: the folder of the originals, NAME.step")
    ap.add_argument("--compare", nargs=2, metavar=("OLD.json", "NEW.json"), help="two files of --json: totals, difference, the parts that changed")
    ap.add_argument("--json", help="write the numbers here (for --compare)")
    ap.add_argument("--jobs", type=int, default=1, help="parts measured at the same time, one process each (a kit is a validate job: 1)")
    ap.add_argument("--min-heap", type=int, default=MIN_HEAP, help="faces: the smallest heap listed")
    ap.add_argument("--top", type=int, default=12, help="how many of the most broken true faces to list")
    ap.add_argument("-v", "--verbose", action="store_true", help="the full report of every part of a kit or folder")
    a = ap.parse_args()
    if a.compare:
        return 0 if compare(*a.compare) else 1
    if [bool(a.files), bool(a.kit), bool(a.dir)].count(True) != 1 or (a.files and len(a.files) != 2) or (a.dir and not a.originals):
        ap.error("give ORIGINAL.step OURS.step, or --kit DIR, or --dir DIR --originals DIR, or --compare OLD.json NEW.json")
    if a.files:
        tasks = [(os.path.basename(a.files[1]), a.files[0], a.files[1], a.min_heap, a.top)]
    else:
        tasks = [(n, o, u, a.min_heap, a.top) for n, o, u in pairs_of(a)]
    parts = run(tasks, a.jobs)
    if len(tasks) == 1:
        (name, m), = parts.items()
        if "error" in m:
            print("ERROR " + m["error"])
        else:
            report(name, m)
    else:
        table(parts, a.verbose)
    if a.json:
        with open(a.json, "w", encoding="utf-8") as f:
            json.dump({"min_heap": a.min_heap, "parts": parts}, f, indent=1)
    return 1 if any("error" in m for m in parts.values()) else 0


if __name__ == "__main__":
    sys.exit(main())
