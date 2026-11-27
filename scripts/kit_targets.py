#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""The faces of our STEP files that the Fusion probe should try, chosen by class instead of at random: the TARGETS of the probe
(`"targets"` in a file of the kit's `config.json`: one JSON per STEP file, with the point of each face in the file's own frame).

The probe samples 8 faces and 8 edges at random in each file. That is too little to tell two classes apart (the faces that a change
moves are 3 of 100, and a random sample of 4 cylinders and 4 planes meets one of them about one time in five), and it cannot tell whether
a class works worse than another one with the few faces of each that the files happen to give.

    census   kit_targets.py census --out DIR [--seed N] OURS1.step ORIGINAL1.step OURS2.step ORIGINAL2.step ...

Over ALL the pairs (our file, the CAD's own file): every face of class Xb (a tangent joint off by 0.01 degrees or more, with a cone, torus
or sphere near), `--xs` faces Xs (the same under 0.01 degrees) and `--s` faces S (neither: exact) and `--f` faces F (a facet of a curved
face of the original, or next to one: Fa, Ff and Fm as they come) drawn at random from what is left (`random.Random(seed)`: the same
seed gives the same list), flat and cylindrical faces of `--min-area` mm2 and over, at most `--per-file` for a file, and the smaller
the file the likelier a face of it is drawn (a file of 100 faces weighs ten times a file of 1000, whatever its classes), so that the few files that carry the load are small. A
file of more than `--max-faces` faces is left out and named: the big ones slow Fusion down or block it. `DIR/NAME.json` per file, and
`DIR/census.out`: the table that is printed, the faces of each class that each file has and how many of them were drawn. With `--same-files`
S and F come only from the files that have X faces, as many S as the X faces drawn of that file (6 at least) and half as many F (3 at
least), so that S, Xs and Xb can be compared inside each file: the part then does not decide the difference. The S faces drawn are
the blend corners first (`blend` in the table: two or more tangent joints and a cone, torus, sphere or free-form face near, as the X
faces always have): the rounds 4 to 6 of the probe found that S faces with at most one tangent joint work 99.6% whatever their exactness, so that
an S drawn at random says little about what exactness does.

    paired   kit_targets.py OLD.step NEW.step ORIGINAL.step --out DIR [--min-area 4] [--max 120 60] [--list]

The faces and edges that a change of the program touched, in the same places of the old and of the new file of a part: see `paired`.

OpenCASCADE and numpy: `venv/bin/pip install cadquery-ocp numpy` (doc/building.md). Exit status 0.
"""
import argparse
import collections
import json
import math
import os
import random
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import class_shares as cs  # noqa: E402
import fusion_classes as fcl  # noqa: E402
import fusion_compare as fc  # noqa: E402

if fcl.HAVE_OCC:
    import numpy as np
    from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
    from OCP.BRepGProp import BRepGProp
    from OCP.GProp import GProp_GProps
    from OCP.GeomAbs import GeomAbs_BezierCurve, GeomAbs_BSplineCurve, GeomAbs_Circle, GeomAbs_Line, GeomAbs_Plane
    from OCP.TopAbs import TopAbs_VERTEX
    from OCP.TopExp import TopExp
    from OCP.TopoDS import TopoDS_Vertex
    from OCP.gp import gp_Pnt, gp_Vec

JOINT = 1e-6  # degrees: the exactness of a joint that the kernel reaches is about a thousandth of this, so a bigger change is the program's
MOVE = 1e-6  # of the diagonal: a length that moves, and an angle (radians) that turns a point at the far end of the part by this much
SIZE = 0.05  # the twin of a face has its area within this share of the bigger one plus 0.05 mm2: the meshes of the two files are not the same (`fusion_compare.partner`)
NEAR = 1e-3  # of the diagonal: the twin of a face or an edge is this near its place; looser than the probe's 1e-4, the two files are fits of one mesh
MIN_ANGLE = 20.0  # degrees: the probe's `min_angle_deg`, the edges that it chamfers and fillets are at least this sharp
MAX_FACES, MAX_EDGES = 120, 60
CHANGE = 0.1  # a change of joint or surface that leaves the class alone counts a tenth; a face that only one file has, a half
ON = 1e-4  # of the diagonal: the probe's limit (`fusion_compare.find`): a point is on its face if the nearest face is that one within this
CLASSES = ("Xb", "Xs", "S", "F")  # Fa, Ff and Fm are one class to draw from: they come as the files give them


def on(step, i, point):
    """True if `point` is on face i of `step` (by the probe's rule), so that the probe finds the same face."""
    j, distance = step.locate(point)
    return j == i and distance <= ON * step.diagonal


def why(label, kind, facts):
    """What the probe's report says about a face in a word: its class, its kind and what put it there."""
    detail = {"X": ", giunto %.0e gradi" % facts["worst_joint"], "F": ", faccette di %s" % "/".join(facts["facet_kinds"]) if facts["facet_kinds"] else ", vicina a faccette"}
    return "%s: %s%s" % (label, fc.KINDS[kind], detail.get(label[0], ""))


def bucket(label):
    """The class that is drawn from: S, Xs, Xb, or F for Fa, Ff and Fm."""
    return "F" if label[0] == "F" else label


def text(target):
    """The `why` of a target: its reasons in a line."""
    return "; ".join(t for _, t in target["reasons"])


def classify_file(path, original, min_area, max_faces):
    """([{class, kind, area, point, why}], faces): the flat and cylindrical faces of `path` of `min_area` mm2 and over that have a point
    on them, and the number of faces of the file; rows is None for a file of more than `max_faces` faces."""
    step = fcl.Step.read(path)
    if len(step.faces) > max_faces:
        return None, len(step.faces)
    orig, rows = fcl.Step.read(original), []
    for i in range(len(step.faces)):
        if step.kind(i) in cs.KINDS and step.area(i) >= min_area:
            facts, point = step.facts(i, orig), step.inside(i)
            if point is not None and on(step, i, point):
                label = cs.label(facts)
                around = step.neighbours(i)
                # a blend corner: two or more joints with the neighbours are tangent (under `fusion_classes.TANGENT`) and a cone, torus, sphere or free-form face is near
                tangent = sum(1 for j in around if (a := step.joint(i, j)) is not None and a < fcl.TANGENT)  # (0.0 is an angle: not `or`)
                twin_of, distance = orig.locate(point)  # the face of the original at this place: what the same surface is there, whole
                rows.append({"class": label, "kind": step.kind(i), "area": step.area(i), "point": point, "why": why(label, step.kind(i), facts),
                             "blend": tangent >= 2 and facts["curved_near"], "tangent": tangent, "joint": facts["worst_joint"], "index": i,
                             "fan_out": sum(1 for j in around if step.kind(j) == "plane"), "planes": [j for j in around if step.kind(j) == "plane"],
                             "facet_kind": facts["facet"] or "", "subtype": "near" if label[0] == "F" and not facts["facet"] else label,
                             "orig_kind": orig.kind(twin_of) if twin_of is not None and distance <= NEAR * orig.diagonal else "",
                             "orig_area": orig.area(twin_of) if twin_of is not None and distance <= NEAR * orig.diagonal else 0.0})
    return rows, len(step.faces)


def draw(files, quota, per_file, seed, same_files=False):
    """{file: [rows]} from `files` ({file: rows}): for each class of `CLASSES`, in that order, `quota[class]` rows (all of them if None)
    in random order, a row of a small file before one of a big one, at most `per_file` for a file. With `same_files` only the files that
    have a face of class X are drawn from, and S and F are not drawn by quota but file by file: as many S as the file has X faces drawn
    (6 at least) and half as many F (3 at least), as far as the file and `per_file` allow, so that the classes can be compared PER FILE."""
    rng, chosen = random.Random(seed), collections.defaultdict(list)
    if same_files:
        files = {name: rows for name, rows in files.items() if any(r["class"][0] == "X" for r in rows)}
        quota = dict(quota, S=0, F=0)
    for c in CLASSES:
        pool = [(name, r) for name in sorted(files) for r in files[name] if bucket(r["class"]) == c]
        # the weight of a row is 1 / (faces of its file)^2, so that a file weighs 1 / its faces: keys exponential with that rate, smallest first
        # (Efraimidis and Spirakis)
        order = sorted(pool, key=lambda p: -math.log(1.0 - rng.random()) * len(files[p[0]]) ** 2)
        taken = 0
        for name, r in order:
            if (quota[c] is None or taken < quota[c]) and len(chosen[name]) < per_file:
                chosen[name].append(r)
                taken += 1
    if same_files:
        for name in sorted(chosen):
            x = len(chosen[name])
            for c, want in (("S", max(6, x)), ("F", max(3, x // 2))):
                pool = [r for r in files[name] if bucket(r["class"]) == c]
                rng.shuffle(pool)
                if c == "S":  # the S faces that are blend corners like the X faces first (S and X are then alike but for the joints), then the others
                    pool.sort(key=lambda r: not r["blend"])
                chosen[name] += pool[:max(0, min(want, per_file - len(chosen[name])))]
    return chosen


FAN_OUT = ((0, 4), (5, 19), (20, 10**9))  # the flat neighbours of a face: few, some, a facet fan; the strata of the question about curved faces among facets
STRATA = ("Xb", "Xs", "S-blend", "S-plain", "curved 0-4", "curved 5-19", "curved 20+", "plane by curved", "Fa", "near", "Ff", "Fm")
EXIST = {"Xb": lambda r: r["class"] == "Xb", "Xs": lambda r: r["class"] == "Xs", "S-blend": lambda r: r["class"] == "S" and r["blend"],
         "S-plain": lambda r: r["class"] == "S" and not r["blend"], "plane by curved": lambda r: False, "Fa": lambda r: r["subtype"] == "Fa",
         "near": lambda r: r["subtype"] == "near", "Ff": lambda r: r["subtype"] == "Ff", "Fm": lambda r: r["subtype"] == "Fm",
         **{"curved %d-%d" % (lo, hi) if hi < 10**9 else "curved %d+" % lo: (lambda r, lo=lo, hi=hi: r["kind"] == "cylinder" and lo <= r["fan_out"] <= hi) for lo, hi in FAN_OUT}}


def draw_strata(files, xs, s_blend, s_plain, curved, f, per_file, seed):
    """{file: [rows]} by strata, in this order, a row of a small file before one of a big one, at most `per_file` for a file, no face twice:
    every Xb; `xs` Xs from the files that have an S blend corner; `s_blend` S blend corners; `s_plain` S that is not (the control: from the files
    that have an X); `curved` cylinders for each of the `FAN_OUT` strata of flat neighbours (any class), and a flat neighbour of each one
    drawn; `f` faces of class F in turn from the four subtypes Fa, near (next to a facet), Ff, Fm, so that each has its share."""
    rng, chosen, taken = random.Random(seed), collections.defaultdict(list), set()
    has = lambda name, pred: any(pred(r) for r in files[name])  # noqa: E731
    is_x = lambda r: r["class"][0] == "X"  # noqa: E731
    is_blend = lambda r: r["class"] == "S" and r["blend"]  # noqa: E731

    def order(pool):
        # the weight of a row is 1 / (faces of its file)^2, so that a file weighs 1 / its faces: keys exponential with that rate, smallest first
        # (Efraimidis and Spirakis)
        return sorted(pool, key=lambda p: -math.log(1.0 - rng.random()) * len(files[p[0]]) ** 2)

    def take(name, r, stratum, **more):
        if len(chosen[name]) < per_file and (name, r["index"]) not in taken:
            chosen[name].append(dict(r, stratum=stratum, **more))
            taken.add((name, r["index"]))
            return True
        return False

    def pool(pred, where=lambda name: True):
        return [(name, r) for name in sorted(files) if where(name) for r in files[name] if pred(r)]

    def fill(pairs, quota, stratum):
        n = 0
        for name, r in order(pairs):
            n += (quota is None or n < quota) and take(name, r, stratum)

    fill(pool(lambda r: r["class"] == "Xb"), None, "Xb")
    fill(pool(lambda r: r["class"] == "Xs", lambda name: has(name, is_blend)), xs, "Xs")
    fill(pool(is_blend), s_blend, "S-blend")
    fill(pool(lambda r: r["class"] == "S" and not r["blend"], lambda name: has(name, is_x)), s_plain, "S-plain")
    for lo, hi in FAN_OUT:
        stratum = "curved %d-%d" % (lo, hi) if hi < 10**9 else "curved %d+" % lo
        fill(pool(lambda r: r["kind"] == "cylinder" and lo <= r["fan_out"] <= hi), curved, stratum)
    for name in sorted(chosen):  # a flat neighbour of each curved face drawn, to see whether the facets around it work like it
        by_index = {r["index"]: r for r in files[name]}
        for r in [r for r in chosen[name] if r["stratum"].startswith("curved")]:
            near = [by_index[j] for j in r["planes"] if j in by_index]
            rng.shuffle(near)
            next((True for n in near if take(name, n, "plane by curved", parent_fan_out=r["fan_out"])), False)
    queues = {sub: order(pool(lambda r: r["subtype"] == sub)) for sub in ("Fa", "near", "Ff", "Fm")}
    drawn = 0
    while drawn < f and any(queues.values()):
        for sub, queue in queues.items():
            while queue and drawn < f:
                name, r = queue.pop(0)
                if take(name, r, sub):
                    drawn += 1
                    break
    return chosen


def twin(a, i, b):
    """The face of `b` at the place of face i of `a` (`a.inside(i)` is on it), of the same kind and about the same area, or None."""
    point = a.inside(i)
    j, distance = b.locate(point) if point else (None, None)
    if j is None or distance > NEAR * b.diagonal or b.kind(j) != a.kind(i):
        return None
    x, y = a.area(i), b.area(j)
    return j if abs(x - y) <= SIZE * max(x, y) + 0.05 else None


def surface(step, i):
    """(a point on it, the direction of its axis or normal, the radius or None) of a plane or cylinder."""
    s = BRepAdaptor_Surface(step.faces[i], False)
    g = s.Plane() if s.GetType() == GeomAbs_Plane else s.Cylinder()
    axis = g.Axis()
    return np.array(axis.Location().Coord()), np.array(axis.Direction().Coord()), None if s.GetType() == GeomAbs_Plane else g.Radius()


def movement(new, i, old, j):
    """(how far the surface of face i of `new` is from that of its twin j of `old`, what moved): the biggest of the turn of the axis in
    radians and the place and the radius as shares of the diagonal."""
    (_, dn, rn), (po, do, ro) = surface(new, i), surface(old, j)
    q = np.array(new.inside(i))
    turn = math.acos(min(1.0, abs(float(dn @ do))))
    # shortcut: the place is the distance of the middle of the face from the old surface, not the Hausdorff distance of the two faces
    shift = abs(float(do @ (q - po))) if ro is None else abs(float(np.linalg.norm(np.cross(q - po, do))) - rn)
    moved = [(turn, "%s girato %.1e gradi" % ("normale" if ro is None else "asse", math.degrees(turn))), (shift / new.diagonal, "faccia spostata %.1e mm" % shift)]
    if ro is not None:
        moved.append((abs(rn - ro) / new.diagonal, "raggio mosso %.1e mm" % abs(rn - ro)))
    return max(moved)


def face_targets(old, new, original, min_area):
    """[{new, old, score, reasons}] for the faces of `new` (or of `old`) of `min_area` mm2 and over that changed between the two files:
    `new` and `old` are face indices, None where a file has no face there; `reasons` is a list of (bucket, text)."""
    faces = lambda s: [i for i in range(len(s.faces)) if s.kind(i) in cs.KINDS and s.area(i) >= min_area]  # noqa: E731
    pairs = [(i, twin(new, i, old)) for i in faces(new)]
    taken = {j for _, j in pairs if j is not None}
    for j in faces(old):  # a face of the old file that no face of the new one found, found from its own side or gone
        if j not in taken:
            i = twin(old, j, new)
            matched = [n for n, (m, k) in enumerate(pairs) if m == i and k is None and i is not None]
            if matched:
                pairs[matched[0]] = (i, j)
            else:
                pairs.append((None, j))
    found = []
    for i, j in pairs:
        if i is None or j is None:
            only = "nuova" if j is None else "tolta"
            found.append({"new": i, "old": j, "score": 0.5, "reasons": [("faccia " + only, "faccia " + only)]})
            continue
        fn, fo = new.facts(i, original), old.facts(j, original)
        ln, lo = cs.label(fn), cs.label(fo)
        reasons = []
        if ln != lo:
            reasons.append(("classe %s -> %s" % (lo, ln), "%s -> %s: %s" % (lo, ln, fc.KINDS[new.kind(i)])))
        if abs(fn["worst_joint"] - fo["worst_joint"]) > JOINT:
            reasons.append(("giunto", "giunto %.0e -> %.0e gradi" % (fo["worst_joint"], fn["worst_joint"])))
        size, what = movement(new, i, old, j)
        if size > MOVE:
            reasons.append(("superficie", what))
        if reasons:
            found.append({"new": i, "old": j, "score": max(CHANGE, abs(cs.RATE[bucket(ln)] - cs.RATE[bucket(lo)])), "reasons": reasons})
    return found


def tangent(curve, u, sign):
    """The unit tangent of an edge's curve at parameter u, turned by `sign`."""
    point, d = gp_Pnt(), gp_Vec()
    curve.D1(u, point, d)
    t = sign * np.array(d.Coord())
    return t / (np.linalg.norm(t) or 1.0)


def edge_rows(step):
    """One row per edge between two faces: sides, kind, length, middle point (on the edge), centre (where it is, closed or not), the two
    vertices, the tangents leaving them, whether it is `sharp` (the probe chamfers it), the faces at each vertex under `vertices`."""
    ids = fcl.ShapeMap()
    TopExp.MapShapes_s(step.shape, TopAbs_VERTEX, ids)
    rows, vertices = [], collections.defaultdict(set)
    for edge, i, j in step.edges():
        curve = BRepAdaptor_Curve(edge)
        first, last = curve.FirstParameter(), curve.LastParameter()
        p = curve.Value(0.5 * (first + last))
        mid = (p.X(), p.Y(), p.Z())
        ends = (TopoDS_Vertex(), TopoDS_Vertex())
        TopExp.Vertices_s(edge, *ends)
        ends = [ids.FindIndex(v) - 1 for v in ends]
        for v in ends:
            vertices[v] |= {i, j}
        try:
            angle = math.degrees(math.acos(max(-1.0, min(1.0, float(step.normal(i, mid) @ step.normal(j, mid))))))
        except Exception:  # a pole or a degenerate point of a surface
            continue
        props = GProp_GProps()
        BRepGProp.LinearProperties_s(edge, props)
        c, t = props.CentreOfMass(), curve.GetType()
        # a straight edge written as a B-spline of degree 1 is a line to the probe (Fusion's `segmento`): it is straight if it is no longer than the distance between its ends
        a, b = curve.Value(first), curve.Value(last)
        straight = t == GeomAbs_Line or (t in (GeomAbs_BSplineCurve, GeomAbs_BezierCurve) and props.Mass() <= (1.0 + 1e-6) * a.Distance(b))
        kind = ("line" if straight else "circle" if t == GeomAbs_Circle and last - first > 2 * math.pi - 1e-9 else "arc" if t == GeomAbs_Circle
                else "bspline" if t in (GeomAbs_BSplineCurve, GeomAbs_BezierCurve) else "other")
        rows.append({"edge": edge, "sides": (i, j), "kind": kind, "length": props.Mass(), "mid": mid, "centre": np.array(c.Coord()), "ends": ends,
                     "away": [tangent(curve, first, 1.0), tangent(curve, last, -1.0)], "sharp": angle >= MIN_ANGLE})
    return rows, vertices


def chains(rows):
    """The tangent chain of each sharp row (the index of one of its rows): sharp edges that meet at a vertex and continue each other
    within `fusion_classes.TANGENT` degrees. shortcut: the continuation of the curves, not Fusion's own rule for the chain; upgrade
    if a chain that Fusion takes is found to be cut here."""
    parent = list(range(len(rows)))

    def root(n):
        while parent[n] != n:
            parent[n] = parent[parent[n]]
            n = parent[n]
        return n

    at = collections.defaultdict(list)
    for n, r in enumerate(rows):
        if r["sharp"]:
            for v, t in zip(r["ends"], r["away"]):
                at[v].append((n, t))
    for items in at.values():
        for x, (m, tm) in enumerate(items):
            for n, tn in items[x + 1:]:
                if m != n and math.degrees(math.acos(max(-1.0, min(1.0, float(-tm @ tn))))) < fcl.TANGENT:
                    parent[root(m)] = root(n)
    return [root(n) for n in range(len(rows))]


def edge_targets(rows, vertices, scored, min_length):
    """[{row, score, reasons}] for the sharp rows at least `min_length` mm long that have a face of `scored` ({face: (score, text)}) along
    their tangent chain or at each of their two vertices."""
    chain = chains(rows)
    best, size = {}, collections.Counter(c for r, c in zip(rows, chain) if r["sharp"])
    for r, c in zip(rows, chain):
        for f in r["sides"] if r["sharp"] else ():
            if f in scored and scored[f][0] > best.get(c, (-1,))[0]:
                best[c] = scored[f]
    found = []
    for n, (r, c) in enumerate(zip(rows, chain)):
        if not r["sharp"] or r["length"] < min_length:
            continue
        ends = [max((scored[f] for f in vertices[v] if f in scored), default=None) for v in r["ends"]]
        if c in best:
            found.append({"row": n, "score": best[c][0], "reasons": [("catena", "catena di %d spigoli, una faccia lungo la catena cambia: %s" % (size[c], best[c][1]))]})
        elif all(ends):
            top = max(ends)
            found.append({"row": n, "score": top[0], "reasons": [("capi", "facce che cambiano a tutti e due i capi: %s" % top[1])]})
    return found


def edge_twin(row, others, near):
    """The index of the row of `others` at the same place (the centre of the edge within `near`) with the same kind and about the same length."""
    for n, o in enumerate(others):
        if o["kind"] == row["kind"] and np.linalg.norm(o["centre"] - row["centre"]) <= near and abs(o["length"] - row["length"]) <= SIZE * max(o["length"], row["length"]) + 0.05:
            return n
    return None


def points(t, new, old):
    """{file: point} of a face target: the point of the new face in both files if it is on the old face too, else each its own; a file
    that has no face there takes the other's. A file whose face has no point on it is None."""
    p = {side: step.inside(t[side]) if t[side] is not None else None for side, step in (("new", new), ("old", old))}
    if None not in (t["new"], t["old"]) and p["new"] and on(old, t["old"], p["new"]):
        p["old"] = p["new"]
    p["new"], p["old"] = p["new"] or p["old"], p["old"] or p["new"]
    if any(t[side] is not None and not (p[side] and on(step, t[side], p[side])) for side, step in (("new", new), ("old", old))):
        return None
    return p


def paired(a):
    steps = dict(zip(("old", "new"), (fcl.Step.read(p) for p in (a.old, a.new))))
    original = fcl.Step.read(a.original)
    faces = face_targets(steps["old"], steps["new"], original, a.min_area)
    rows = {side: edge_rows(step) for side, step in steps.items()}
    edges = []
    for side, other in (("new", "old"), ("old", "new")):
        scored = {t[side]: (t["score"], text(t)) for t in faces if t[side] is not None}
        for t in edge_targets(*rows[side], scored, a.min_edge):
            twin_row = edge_twin(rows[side][0][t["row"]], rows[other][0], NEAR * steps[other].diagonal)
            if not any(e[side] == t["row"] or (twin_row is not None and e[other] == twin_row) for e in edges):
                edges.append({side: t["row"], other: twin_row, "score": t["score"], "reasons": t["reasons"]})
    faces.sort(key=lambda t: -t["score"])
    edges.sort(key=lambda t: -t["score"])
    kept = (faces[:a.max[0]], edges[:a.max[1]])
    count = lambda targets: collections.Counter(bucket_ for t in targets for bucket_, _ in t["reasons"])  # noqa: E731
    new_faces = sum(1 for i in range(len(steps["new"].faces)) if steps["new"].kind(i) in cs.KINDS)
    for name, found, shown, total in (("faces", faces, kept[0], "of %d flat and cylindrical faces of the new file" % new_faces), ("edges", edges, kept[1], "")):
        print("%s: %d targets %s, %d left out by --max" % (name, len(found), total, len(found) - len(shown)))
        print("\n".join("  %4d  %s" % (n, k) for k, n in sorted(count(found).items(), key=lambda kv: -kv[1])))
    if a.list:
        print("\n".join("face new %-5s old %-5s %.2f  %s" % (t["new"], t["old"], t["score"], text(t)) for t in kept[0]))
        return
    os.makedirs(a.out, exist_ok=True)
    placed = [(t, points(t, steps["new"], steps["old"])) for t in kept[0]]
    lost = sum(1 for _, p in placed if p is None)
    for side, path in (("old", a.old), ("new", a.new)):
        other = "new" if side == "old" else "old"
        out_faces, out_edges = [], []
        for t, p in placed:
            if p is not None:
                who = side if t[side] is not None else other
                out_faces.append({"point_mm": list(p[side]), "kind": steps[who].kind(t[who]), "area_mm2": steps[who].area(t[who]), "why": text(t)})
        for t in kept[1]:
            r = rows[side][0][t[side]] if t[side] is not None else rows[other][0][t[other]]
            out_edges.append({"mid_mm": list(r["mid"]), "length_mm": r["length"], "kind": r["kind"], "why": text(t)})
        write(os.path.join(a.out, os.path.splitext(os.path.basename(path))[0] + ".json"), os.path.basename(path), out_faces, out_edges)
    if lost:
        print("%d face targets have no point on the face (not written to either file)" % lost)


def write(path, name, faces, edges=()):
    with open(path, "w", encoding="utf-8") as f:
        json.dump({"schema": "solidify-probe-targets", "version": 1, "file": name, "frame": "step", "faces": faces, "edges": list(edges)}, f, indent=1)
        f.write("\n")


def census(a):
    files, skipped = {}, []
    for ours, original in zip(a.files[::2], a.files[1::2]):
        rows, faces = classify_file(ours, original, a.min_area, a.max_faces)
        if rows is None:
            skipped.append("%s (%d)" % (os.path.basename(ours), faces))
        else:
            files[ours] = rows
    if a.strata:
        chosen = draw_strata(files, a.xs if a.xs is not None else 40, a.s_blend, a.s_plain, a.curved, a.f if a.f is not None else 80, a.per_file, a.seed)
        columns = STRATA
        took = lambda rows: collections.Counter(r["stratum"] for r in rows)  # noqa: E731
        have = lambda rows: collections.Counter({c: sum(1 for r in rows if pred(r)) for c, pred in EXIST.items()})  # noqa: E731
    else:
        chosen = draw(files, {"Xb": None, "Xs": a.xs if a.xs is not None else 80, "S": a.s, "F": a.f if a.f is not None else 40}, a.per_file, a.seed, a.same_files)
        columns = CLASSES + ("S-blend",)
        took = lambda rows: collections.Counter([bucket(r["class"]) for r in rows] + ["S-blend" for r in rows if r["class"] == "S" and r["blend"]])  # noqa: E731
        have = lambda rows: collections.Counter([bucket(r["class"]) for r in rows] + ["S-blend" for r in rows if r["class"] == "S" and r["blend"]])  # noqa: E731
    line = lambda name, n, t, h: "%-40s %6d %s" % (name[:40], n, "  ".join("%3d of %-3d" % (t[c], h[c]) if h[c] or not a.strata else "%3d" % t[c] for c in columns))  # noqa: E731
    table = ["%-40s %6s %s" % ("file (chosen of the faces of the class or stratum it has)", "faces", "  ".join("%-10s" % c for c in columns))]
    table += [line(os.path.basename(name), len(files[name]), took(chosen.get(name, [])), have(files[name])) for name in sorted(files)]
    everything = [r for rows in files.values() for r in rows]
    table.append(line("ALL", len(everything), took([r for rows in chosen.values() for r in rows]), have(everything)))
    if skipped:
        table.append("left out, more than %d faces: %s" % (a.max_faces, ", ".join(skipped)))
    print("\n".join(table))
    if a.list:
        return
    os.makedirs(a.out, exist_ok=True)
    with open(os.path.join(a.out, "census.out"), "w", encoding="utf-8") as f:
        f.write("\n".join(table) + "\n")
    for name, rows in chosen.items():
        faces = [{"point_mm": list(r["point"]), "kind": r["kind"], "area_mm2": r["area"], "why": r["why"], "class": r["class"], "stratum": r.get("stratum", bucket(r["class"])),
                  "tangent_joints": r["tangent"], "blend": r["blend"], "joint_deg": r["joint"], "fan_out": r["fan_out"], "facet_kind": r["facet_kind"],
                  "orig_kind": r["orig_kind"], "orig_area_mm2": r["orig_area"], **({"parent_fan_out": r["parent_fan_out"]} if "parent_fan_out" in r else {})} for r in rows]
        write(os.path.join(a.out, os.path.splitext(os.path.basename(name))[0] + ".json"), os.path.basename(name), faces)


def main():
    if not fcl.HAVE_OCC:
        sys.exit("kit_targets.py needs OpenCASCADE and numpy: venv/bin/pip install cadquery-ocp numpy (doc/building.md)")
    if sys.argv[1:2] == ["census"]:
        ap = argparse.ArgumentParser(prog="kit_targets.py census", description="the faces of each class over many parts")
        ap.add_argument("files", nargs="+", help="OURS.step ORIGINAL.step, in pairs")
        ap.add_argument("--out", required=True)
        ap.add_argument("--seed", type=int, default=1)
        ap.add_argument("--xs", type=int, help="faces of class Xs to draw (default 80; 40 with --strata)")
        ap.add_argument("--s", type=int, default=80, help="faces of class S to draw (default 80)")
        ap.add_argument("--f", type=int, help="faces of class F to draw (default 40; 80 with --strata)")
        ap.add_argument("--strata", action="store_true", help="the strata: every Xb, --xs Xs where the file has an S blend corner, every S blend corner, --s-plain S that is not (control), --curved cylinders for each fan-out stratum with a flat neighbour of each, --f F by subtype; ignores --s and --same-files")
        ap.add_argument("--s-blend", type=int, default=80, help="with --strata: S faces that are blend corners (default 80; there are 351 in the 46 truth parts at the medium mesh)")
        ap.add_argument("--s-plain", type=int, default=10, help="with --strata: S faces that are not blend corners (default 10)")
        ap.add_argument("--curved", type=int, default=25, help="with --strata: cylinders for each stratum of flat neighbours, 0-4, 5-19, 20 and more (default 25)")
        ap.add_argument("--per-file", type=int, default=60, help="the most faces for a file (default 60)")
        ap.add_argument("--max-faces", type=int, default=3500, help="a file with more faces is left out (default 3500)")
        ap.add_argument("--min-area", type=float, default=4.0, help="mm2: the smallest face (the probe's limit, 4)")
        ap.add_argument("--same-files", action="store_true", help="draw only from the files that have X faces, and S and F file by file (as many S as X, at least 6; half as many F, at least 3), ignoring --s and --f")
        ap.add_argument("--list", action="store_true", help="print the count and write nothing")
        a = ap.parse_args(sys.argv[2:])
        if len(a.files) % 2:
            ap.error("the files go in pairs: OURS.step ORIGINAL.step")
        census(a)
    else:
        ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
        ap.add_argument("old")
        ap.add_argument("new")
        ap.add_argument("original")
        ap.add_argument("--out", required=True)
        ap.add_argument("--min-area", type=float, default=4.0, help="mm2: the smallest face (the probe's limit, 4)")
        ap.add_argument("--min-edge", type=float, default=2.0, help="mm: the shortest edge (the probe's limit, 2)")
        ap.add_argument("--max", type=int, nargs=2, default=[MAX_FACES, MAX_EDGES], metavar=("FACES", "EDGES"), help="the most targets for a file (default 120 60)")
        ap.add_argument("--list", action="store_true", help="print the targets and write nothing")
        paired(ap.parse_args())


if __name__ == "__main__":
    main()
