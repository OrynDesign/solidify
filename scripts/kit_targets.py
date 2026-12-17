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

    edges    kit_targets.py edges --out DIR [--seed N] [--per-stratum 80] [--per-file 40] [--min-edge-mm 2.0] OURS1.step ORIGINAL1.step ...

Over the same pairs, the SHARP edges of our files (the dihedral angle is `MIN_ANGLE` or more: what a chamfer or a fillet is tried on), each with
the edge of the original at the same place (the two ends and the middle within `NEAR` of it), by stratum: `c-chain` (several edges of ours where
the original has one: our target is the longest of them, the original's is its whole edge), `d-spline` (a B-spline of ours), `e-blend` (an edge of
a blend corner's face), `a-line` (straight, between planes), `b-arc` (an arc or circle between a plane and a cylinder), `f-other`; at most
`--per-stratum` over all the files, `--per-file` for a file, small files first. `DIR/NAME__ours.json` and `DIR/NAME__original.json` (`kind` `any`:
Fusion gives back some of our curves as another type): the k-th target of the original is the edge at the place of the k-th of ours (its
`ours_mid_mm`), and `DIR/edges.out` is the table. A file of more than `--max-faces` faces is left out and named.

    check-edges   kit_targets.py check-edges KIT [--steps DIR] [--role NAME]

Every edge target of the JSON files of KIT (`KIT/targets/*.json` or `KIT/*.json`) must be on an edge of its STEP file (`KIT` or `--steps`), of
the length it says and the kind it declares (or `any`), and the targets of `NAME__original.json` must pair with those of `NAME__ROLE.json` (`--role`,
default `ours`: the program whose files decided the places; `kit/build_kit.py` builds whole kits with these functions). Exit status 1 if any is bad.

    paired   kit_targets.py OLD.step NEW.step ORIGINAL.step --out DIR [--min-area 4] [--max 120 60] [--list]

The faces and edges that a change of the program touched, in the same places of the old and of the new file of a part: see `paired`.

    config   kit_targets.py config KIT --profile smoke|survey-all|full [--parts 2] [--out DIR]

The `config.json` of a kit for the probe 1.4 (its survey, its battery and the fidelity with the original: doc/building.md, "Fusion probe"), built on the
`config.json` that KIT already has (the chamfers, fillets and pulls of the kit stay unless the profile says), and the twin of each file for the checks that
need two: `NAME__ours.step` and `NAME__nurbs.step` (any `NAME__VARIANT.step`) get `"pair": "NAME__original.step"` in `files` when that file is in the kit.
`smoke`: the `--parts` smallest parts of the kit (all their files, and their `targets/`) copied to the new folder `--out` with EVERY check on, to read the
matrix of the API in under 20 minutes before the long run; `survey-all`: the survey and the fidelity on every file, no operation; `full`: survey,
battery and fidelity on every file, with the battery on fewer faces of the big files (`--battery-parts NAME,NAME`: the battery only on the files of those
parts, the rest of the kit gets the survey and the tests of its targets). A file whose targets have faces takes only them (`targets_only`), one whose targets
have no edge gets a few at random. Written to `KIT/config.json` (`smoke`: to `OUT/config.json`).

OpenCASCADE and numpy: `venv/bin/pip install cadquery-ocp numpy` (doc/building.md; `config` needs neither). Exit status 0 (`check-edges`: 1 if a target is bad).
"""
import argparse
import collections
import json
import math
import os
import random
import re
import shutil
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "fusion", "SolidifyProbe"))
import probe_logic as pl  # noqa: E402  (the names of the checks and of the battery: one list, the probe's)
import class_shares as cs  # noqa: E402
import fusion_classes as fcl  # noqa: E402
import fusion_compare as fc  # noqa: E402

if fcl.HAVE_OCC:
    import numpy as np
    from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
    from OCP.BRepBndLib import BRepBndLib
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
    from OCP.BRepExtrema import BRepExtrema_DistShapeShape
    from OCP.BRepGProp import BRepGProp
    from OCP.Bnd import Bnd_Box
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


def tangent_joints(step, i):
    """How many joints of face i with its neighbours are tangent (under `fusion_classes.TANGENT` degrees)."""
    return sum(1 for a in (step.joint(i, j) for j in step.neighbours(i)) if a is not None and a < fcl.TANGENT)  # (0.0 is an angle: not `or`)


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
                tangent = tangent_joints(step, i)  # a blend corner: two or more of them, and a cone, torus, sphere or free-form face near
                twin_of, distance = orig.locate(point)  # the face of the original at this place: what the same surface is there, whole
                rows.append({"class": label, "kind": step.kind(i), "area": step.area(i), "point": point, "why": why(label, step.kind(i), facts),
                             "blend": tangent >= 2 and facts["curved_near"], "tangent": tangent, "joint": facts["worst_joint"], "index": i,
                             "fan_out": sum(1 for j in around if step.kind(j) == "plane"), "planes": [j for j in around if step.kind(j) == "plane"],
                             "facet_kind": facts["facet"] or "", "subtype": "near" if label[0] == "F" and not facts["facet"] else label,
                             "orig_kind": orig.kind(twin_of) if twin_of is not None and distance <= NEAR * orig.diagonal else "",
                             "orig_area": orig.area(twin_of) if twin_of is not None and distance <= NEAR * orig.diagonal else 0.0})
    return rows, len(step.faces)


def small_first(pool, files, rng):
    """`pool` ([(file, row)]) in random order, a row of a small file before one of a big one: the weight of a row is 1 / (rows of its file)^2,
    so that a file weighs 1 / its rows: keys exponential with that rate, smallest first (Efraimidis and Spirakis)."""
    return sorted(pool, key=lambda p: -math.log(1.0 - rng.random()) * len(files[p[0]]) ** 2)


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
        order = small_first(pool, files, rng)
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

    order = lambda pool: small_first(pool, files, rng)  # noqa: E731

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


def chain_edges(path, min_length=0.0):
    """The middle points of the sharp edges of the CAD file `path` at least `min_length` mm long that are on a tangent chain of two or more sharp edges (`chains`) and have a curved face at one side: the
    places of the question about chains, as the ORIGINAL has them, whatever our file has made of them (our edge may be one B-spline, a chain of chords, or a single edge: the place is the same)."""
    step = fcl.Step.read(path)
    rows = edge_rows(step)[0]
    chain = chains(rows)
    size = collections.Counter(c for r, c in zip(rows, chain) if r["sharp"])
    return [r["mid"] for r, c in zip(rows, chain) if r["sharp"] and size[c] >= 2 and r["length"] >= min_length and any(step.kind(i) != "plane" for i in r["sides"])]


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
            out_edges.append(edge_entry(r, text(t)))
        write(os.path.join(a.out, os.path.splitext(os.path.basename(path))[0] + ".json"), os.path.basename(path), out_faces, out_edges)
    if lost:
        print("%d face targets have no point on the face (not written to either file)" % lost)


def edge_entry(row, why):
    """The target of an edge row. A B-spline is written `any`: Fusion reads one back as the arc, ellipse or curve of the conic it follows
    (round 7: 14 of the 16 spline edges of two parts came back as another type), so the probe takes the edge whatever type it finds."""
    return {"mid_mm": list(row["mid"]), "length_mm": row["length"], "kind": "any" if row["kind"] == "bspline" else row["kind"], "why": why}


def write(path, name, faces, edges=()):
    with open(path, "w", encoding="utf-8") as f:
        json.dump({"schema": "solidify-probe-targets", "version": 1, "file": name, "frame": "step", "faces": faces, "edges": list(edges)}, f, indent=1)
        f.write("\n")


def face_entry(r, why=None):
    """The target of a face row of `classify_file` (`why` replaces the row's own)."""
    return {"point_mm": list(r["point"]), "kind": r["kind"], "area_mm2": r["area"], "why": why or r["why"], "class": r["class"], "stratum": r.get("stratum", bucket(r["class"])),
            "tangent_joints": r["tangent"], "blend": r["blend"], "joint_deg": r["joint"], "fan_out": r["fan_out"], "facet_kind": r["facet_kind"],
            "orig_kind": r["orig_kind"], "orig_area_mm2": r["orig_area"], **({"parent_fan_out": r["parent_fan_out"]} if "parent_fan_out" in r else {})}


EDGE_STRATA = ("c-chain", "d-spline", "e-blend", "a-line", "b-arc", "f-other")  # in the order they are drawn: the questions that are new first


def tangent_blends(step):
    """The faces of a blend corner (`blend` of `classify_file`): two or more tangent joints and a cone, torus, sphere or free-form face near."""
    return {i for i in range(len(step.faces)) if tangent_joints(step, i) >= 2 and step.facts(i)["curved_near"]}


def edge_boxes(rows):
    """The boxes (min, max) of the edges of `rows`, one line each, to find the edges near a point without measuring them all."""
    boxes = np.zeros((len(rows), 6))
    for n, r in enumerate(rows):
        box = Bnd_Box()
        BRepBndLib.Add_s(r["edge"], box, False)
        boxes[n] = list(box.CornerMin().Coord()) + list(box.CornerMax().Coord())
    return boxes


def edges_at(rows, boxes, point, slack):
    """{n: distance} of the rows whose edge is within `slack` of `point` (the boxes first, then the exact distance)."""
    p, found = np.array(point), {}
    vertex = BRepBuilderAPI_MakeVertex(gp_Pnt(*point)).Vertex()
    for n in np.nonzero(np.all(boxes[:, :3] - slack <= p, axis=1) & np.all(boxes[:, 3:] + slack >= p, axis=1))[0]:
        d = BRepExtrema_DistShapeShape(vertex, rows[n]["edge"])
        if d.IsDone() and d.Value() <= slack:
            found[int(n)] = d.Value()
    return found


def twins(rows, others, near):
    """{n: m}: for each sharp row n of `rows` the sharp row m of `others` that the two ends and the middle of it are all within `near` of
    (the nearest by the farthest of the three: the ends of a chord of a curved edge are on the edge, its middle is a sagitta off). The two
    files are fits of one mesh, so `near` is `NEAR` of the diagonal, looser than the probe's own limit."""
    boxes, found = edge_boxes(others), {}
    for n, r in enumerate(rows):
        if r["sharp"]:
            curve = BRepAdaptor_Curve(r["edge"])
            first, last = curve.FirstParameter(), curve.LastParameter()
            seen = [edges_at(others, boxes, p, near) for p in (curve.Value(first).Coord(), r["mid"], curve.Value(last).Coord())]
            same = [m for m in set(seen[0]) & set(seen[1]) & set(seen[2]) if others[m]["sharp"]]
            if same:
                found[n] = min(same, key=lambda m: max(s[m] for s in seen))
    return found


def classify_edges(path, original, min_edge, max_faces):
    """([entry], skips, faces) for the sharp edges of `path` that have an edge of `original` at the same place (`twins`): an entry per edge
    of the original, so that none is drawn twice. The stratum of an entry, `EDGE_STRATA`: `c-chain` two or more edges of ours where the
    original has one and their lengths add up to its (the entry is the longest of them: the chord a Fusion user would pick), `d-spline` one
    B-spline edge of ours of the same length as the original's edge, `e-blend` one edge that has a face of a blend corner at its side
    (`tangent_blends`), `a-line` one straight edge between two planes, `b-arc` one arc or circle between a plane and a cylinder; each one at
    least `min_edge` mm long (the chain by its sum); `f-other` every other single edge (a circle between a plane and a cone, a straight edge
    against a cylinder or a free-form face), so that no edge with a twin is left out unseen. `skips`: the sharp edges of `min_edge` mm that
    have no twin, and the twins of another length. rows is None for a file of more than `max_faces` faces."""
    step = fcl.Step.read(path)
    if len(step.faces) > max_faces:
        return None, None, len(step.faces)
    orig = fcl.Step.read(original)
    rows, orows, near = edge_rows(step)[0], edge_rows(orig)[0], NEAR * orig.diagonal
    twin, blends, entries = twins(rows, orows, near), tangent_blends(step), []
    skips = collections.Counter({"no twin": sum(1 for n, r in enumerate(rows) if r["sharp"] and r["length"] >= min_edge and n not in twin)})
    by = collections.defaultdict(list)
    for n, m in twin.items():
        by[m].append(n)
    for m, ns in sorted(by.items()):
        o, r = orows[m], rows[max(ns, key=lambda n: rows[n]["length"])]
        total = sum(rows[n]["length"] for n in ns)
        sides = sorted(step.kind(i) for i in r["sides"])
        if abs(total - o["length"]) > SIZE * max(total, o["length"]) + near:
            skips["length differs"] += 1
        elif total < min_edge:
            continue
        else:
            stratum = ("c-chain" if len(ns) > 1 else "d-spline" if r["kind"] == "bspline" else "e-blend" if blends & set(r["sides"]) else "a-line" if r["kind"] == "line" and sides == ["plane", "plane"]
                       else "b-arc" if r["kind"] in ("arc", "circle") and sides == ["cylinder", "plane"] else "f-other")
            entries.append({"stratum": stratum, "ours": r, "original": o, "orig": m, "pieces": len(ns), "chain_mm": total, "sides": sides, "blend": bool(blends & set(r["sides"]))})
    return entries, skips, len(step.faces)


def draw_edges(files, quota, per_file, seed):
    """{file: [entries]} from `files` ({file: entries}): for each stratum of `EDGE_STRATA`, in that order, `quota` entries (an int, or a dict
    {stratum: int}) in random order, an entry of a small file before one of a big one, at most `per_file` for a file (`random.Random(seed)`:
    the same seed gives the same list)."""
    rng, chosen = random.Random(seed), collections.defaultdict(list)
    for stratum in EDGE_STRATA:
        taken, most = 0, quota[stratum] if isinstance(quota, dict) else quota
        for name, e in small_first([(name, e) for name in sorted(files) for e in files[name] if e["stratum"] == stratum], files, rng):
            if taken < most and len(chosen[name]) < per_file:
                chosen[name].append(e)
                taken += 1
    return chosen


def edge_targets_of(entries, side):
    """The edge targets of a file, in the order of `entries`: the k-th of `original` is the edge of the original at the place of the k-th of
    `ours` (written with `ours_mid_mm`, `ours_length_mm`). `any`: Fusion gives some of our curves back as another type."""
    out = []
    for e in entries:
        r, o = e["ours"], e["original"]
        why = "%s: nostro %s%s, originale %s" % (e["stratum"], r["kind"], " (catena di %d)" % e["pieces"] if e["pieces"] > 1 else "", o["kind"])
        row = o if side == "original" else r
        extra = {"ours_mid_mm": list(r["mid"]), "ours_length_mm": r["length"]} if side == "original" else {}
        out.append({"mid_mm": list(row["mid"]), "length_mm": row["length"], "kind": "any", "why": why, "stratum": e["stratum"], "kind_found": row["kind"],
                    "ours_kind": r["kind"], "orig_kind": o["kind"], "blend": e["blend"], "pieces": e["pieces"], "chain_mm": e["chain_mm"], "faces": e["sides"], **extra})
    return out


def edges(a):
    files, skipped, skips = {}, [], {}
    for ours, original in zip(a.files[::2], a.files[1::2]):
        entries, skip, faces = classify_edges(ours, original, a.min_edge_mm, a.max_faces)
        if entries is None:
            skipped.append("%s (%d)" % (os.path.basename(ours), faces))
        else:
            files[ours], skips[ours] = entries, skip
    chosen = draw_edges(files, a.per_stratum, a.per_file, a.seed)
    counts = lambda rows: collections.Counter(e["stratum"] for e in rows)  # noqa: E731
    line = lambda name, t, h, s: "%-40s %s  %s" % (name[:40], "  ".join("%3d of %-3d" % (t[c], h[c]) for c in sorted(EDGE_STRATA)), s)  # noqa: E731
    table = ["%-40s %s  %s" % ("file (chosen of the edges of the stratum it has)", "  ".join("%-10s" % c for c in sorted(EDGE_STRATA)), "skipped: no twin / length differs")]
    table += [line(os.path.basename(n), counts(chosen.get(n, [])), counts(files[n]), "%d / %d" % (skips[n]["no twin"], skips[n]["length differs"])) for n in sorted(files)]
    every = [e for rows in files.values() for e in rows]
    table.append(line("ALL", counts([e for rows in chosen.values() for e in rows]), counts(every), "%d / %d" % tuple(sum(s[k] for s in skips.values()) for k in ("no twin", "length differs"))))
    if skipped:
        table.append("left out, more than %d faces: %s" % (a.max_faces, ", ".join(skipped)))
    print("\n".join(table))
    os.makedirs(a.out, exist_ok=True)
    with open(os.path.join(a.out, "edges.out"), "w", encoding="utf-8") as f:
        f.write("\n".join(table) + "\n")
    for path, rows in chosen.items():
        stem = os.path.splitext(os.path.basename(path))[0]
        stem = stem[:-len("__ours")] if stem.endswith("__ours") else stem
        for side in ("ours", "original"):
            write(os.path.join(a.out, "%s__%s.json" % (stem, side)), "%s__%s.step" % (stem, side), [], edge_targets_of(rows, side))


def found(rows, boxes, slack, t):
    """(n, ok) for the edge target `t`: the row n of the edge nearest to its point (None if there is none within `slack`) and whether that is the
    edge it says, of its length within `slack` and of its kind (`any` is every kind)."""
    near = edges_at(rows, boxes, t["mid_mm"], slack)
    n = min(near, key=near.get) if near else None
    return n, n is not None and abs(rows[n]["length"] - t["length_mm"]) <= slack and t["kind"] in ("any", rows[n]["kind"])


def check_edges(a):
    """Every edge target of the kit must land on an edge of its file: the point on it and the length as the target says (within `ON` of the
    diagonal, the probe's limit), the declared kind the kind found unless it is `any`; and the files of a part must pair up: as many edge
    targets in `NAME__original.json` as in `NAME__ours.json`, each of the same stratum."""
    folder = os.path.join(a.kit, "targets")
    folder = folder if os.path.isdir(folder) else a.kit
    role, total, bad = getattr(a, "role", "ours"), 0, 0
    for jf in sorted(os.path.join(folder, n) for n in os.listdir(folder) if n.endswith(".json")):
        with open(jf, encoding="utf-8") as f:
            data = json.load(f)
        path = os.path.join(a.steps or a.kit, data["file"])
        if data.get("edges") and not os.path.exists(path):
            total, bad = total + len(data["edges"]), bad + len(data["edges"])
            print("  no STEP file %s for its %d edge targets" % (data["file"], len(data["edges"])))
            continue
        if data.get("edges"):
            step = fcl.Step.read(path)
            rows, slack = edge_rows(step)[0], ON * step.diagonal
            boxes = edge_boxes(rows)
        for k, t in enumerate(data.get("edges", []), 1):  # the report numbers the targets from 1
            n, ok = found(rows, boxes, slack, t)
            total += 1
            if not ok:
                bad += 1
                print("  %s edge target %d: declared %s, %s" % (data["file"], k, t["kind"], "no edge there" if n is None else "found %s of %.6g mm (asked %.6g)" % (rows[n]["kind"], rows[n]["length"], t["length_mm"])))
        twin_path = jf.replace("__%s.json" % role, "__original.json")
        if jf.endswith("__%s.json" % role) and os.path.exists(twin_path):
            with open(twin_path, encoding="utf-8") as f:
                strata = lambda d: [t.get("stratum") for t in d.get("edges", [])]  # noqa: E731
                if strata(json.load(f)) != strata(data):
                    bad += 1
                    print("  %s: the edge targets of the original do not pair with ours (count or stratum)" % os.path.basename(twin_path))
    print("TOTAL edge targets %d, bad %d" % (total, bad))
    return bad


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
        write(os.path.join(a.out, os.path.splitext(os.path.basename(name))[0] + ".json"), os.path.basename(name), [face_entry(r) for r in rows])


PROFILES = {  # what each profile of `config` sets over the kit's own config.json; the rest of the keys stays what the kit (or the probe) has
    # the battery needs faces: a kit of edges has no face in its targets, so `targets_only` false and a few faces at random (no random edge)
    "smoke": {"survey": list(pl.SURVEY_CHECKS), "battery": list(pl.BATTERY), "battery_targets": 6, "pull_mm": [0.1, -0.1, 1, -1], "targets_only": False, "edges_per_class": 0, "faces_per_class": 4, "time_limit_s": 600, "survey_limit_s": 600},
    "survey-all": {"survey": list(pl.SURVEY_CHECKS), "battery": [], "chamfer_mm": [], "fillet_mm": [], "pull_mm": [], "edges_per_class": 0, "faces_per_class": 0, "time_limit_s": 600, "survey_limit_s": 1800},
    "full": {"survey": list(pl.SURVEY_CHECKS), "battery": list(pl.BATTERY), "battery_targets": 8, "battery_big_faces": 5000, "battery_targets_big": 2, "pull_mm": [0.1, -0.1, 1, -1], "targets_only": False, "edges_per_class": 0, "faces_per_class": 4, "time_limit_s": 1800, "survey_limit_s": 1800},
}
NOTES = {
    "smoke": "Kit smoke: i file piu' piccoli, TUTTI i controlli. Serve a leggere la matrice delle API in cima al rapporto e a correggere i nomi sbagliati prima del giro lungo.",
    "survey-all": "Kit survey-all: tipi di facce, catene tangenti, proprieta' fisiche, fedelta' con l'originale (booleane, interferenza, distanza), sezioni e andata e ritorno su ogni file; nessuna operazione.",
    "full": "Kit full: survey, fedelta' e batteria di operazioni su ogni file (la batteria su meno facce nei file grossi). Usare SolidifyWatch.ps1 con -StallSeconds 900.",
}


def kit_files(folder):
    """The STEP files of a kit folder: {file name: (part, variant)}, the part and the variant being the two sides of the last `__` of the name (`NAME__ours.step`)."""
    found = {}
    for name in sorted(os.listdir(folder)):
        stem, ext = os.path.splitext(name)
        if ext.lower() in (".step", ".stp") and os.path.isfile(os.path.join(folder, name)):
            found[name] = tuple(stem.rsplit("__", 1)) if "__" in stem else (stem, "")
    return found


def target_counts(folder, name):
    """(faces, edges) that `targets/NAME.json` of a kit folder has, (0, 0) if it has none."""
    path = os.path.join(folder, "targets", os.path.splitext(name)[0] + ".json")
    if not os.path.isfile(path):
        return 0, 0
    with open(path, encoding="utf-8") as f:
        data = json.load(f)
    return len(data.get("faces", [])), len(data.get("edges", []))


def kit_config(folder, profile, parts=2, battery_parts=None):
    """(config dict, the file names it is for) of the profile over the kit `folder`: its own config.json under the profile's keys and a `pair` for each file that has an original in the kit.
    `smoke` keeps only the `parts` smallest parts (by the bytes of all their files)."""
    files = kit_files(folder)
    if profile == "smoke":
        size = collections.Counter()
        for name, (part, _) in files.items():
            size[part] += os.path.getsize(os.path.join(folder, name))
        keep = {p for p, _ in sorted(size.items(), key=lambda kv: (kv[1], kv[0]))[:parts]}
        files = {n: pv for n, pv in files.items() if pv[0] in keep}
    path = os.path.join(folder, "config.json")
    config = {}
    if os.path.isfile(path):
        with open(path, encoding="utf-8-sig") as f:
            config = json.load(f)
    config.update(PROFILES[profile])
    if profile == "full" and battery_parts is not None:
        config["battery"] = []
    config["_note"] = NOTES[profile]
    by_pv = {pv: n for n, pv in files.items()}
    per_file = dict(config.get("files", {}))
    for name, (part, variant) in files.items():
        stem, twin, one = os.path.splitext(name)[0], by_pv.get((part, "original")), {}
        if variant not in ("", "original") and twin:
            one["pair"] = twin
        if profile == "full":
            faces, edges = target_counts(folder, name)
            if battery_parts is not None and (part in battery_parts or re.sub(r"^[a-z]-", "", part) in battery_parts):  # a part is named with or without the group prefix of the kit (`e-`)
                one["battery"] = list(pl.BATTERY)
            if faces:
                one["targets_only"] = True
            if not edges:  # a file too big for its edges to be drawn, or one with no targets: a few at random
                one["edges_per_class"] = 4
        if one:
            per_file[stem] = dict(per_file.get(stem, {}), **one)
    config["files"] = per_file
    return config, sorted(files)


def make_config(a):
    if not a.list and (a.profile == "smoke") != bool(a.out):
        sys.exit("config: --out DIR goes with --profile smoke (a new folder with the smallest parts) and only with it")
    config, names = kit_config(a.kit, a.profile, a.parts, set(a.battery_parts.split(",")) if a.battery_parts else None)
    pairs = sum(1 for v in config["files"].values() if v.get("pair"))
    if a.list:
        print("%s: %d files, %d pairs: %s" % (a.profile, len(names), pairs, ", ".join(names)))
        return
    target = a.out or a.kit
    if a.out:
        if os.path.exists(a.out) and os.listdir(a.out):
            sys.exit("config: %s is not empty (a new folder, nothing is overwritten)" % a.out)
        os.makedirs(os.path.join(a.out, "targets"), exist_ok=True)
        for name in names:
            shutil.copy2(os.path.join(a.kit, name), os.path.join(a.out, name))
            one = os.path.join(a.kit, "targets", os.path.splitext(name)[0] + ".json")
            if os.path.isfile(one):
                shutil.copy2(one, os.path.join(a.out, "targets", os.path.basename(one)))
    with open(os.path.join(target, "config.json"), "w", encoding="utf-8", newline="\n") as f:
        json.dump(config, f, indent=4, ensure_ascii=False)
        f.write("\n")
    print("%s: %s/config.json for %d files (%d pairs)" % (a.profile, target, len(names), pairs))


def main():
    if sys.argv[1:2] == ["config"]:  # no OpenCASCADE needed
        ap = argparse.ArgumentParser(prog="kit_targets.py config", description="the config.json of a kit for the probe 1.4")
        ap.add_argument("kit", help="the kit folder (STEP files, targets/, config.json)")
        ap.add_argument("--profile", required=True, choices=sorted(PROFILES))
        ap.add_argument("--parts", type=int, default=2, help="smoke: how many of the smallest parts (default 2)")
        ap.add_argument("--out", help="smoke: the new folder to copy them to")
        ap.add_argument("--battery-parts", help="full: the parts (NAME,NAME) whose files get the battery; none of the others does")
        ap.add_argument("--list", action="store_true", help="print the files and pairs and write nothing")
        return make_config(ap.parse_args(sys.argv[2:]))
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
    elif sys.argv[1:2] == ["edges"]:
        ap = argparse.ArgumentParser(prog="kit_targets.py edges", description="the sharp edges of our files, with the edge of the CAD's file at the same place")
        ap.add_argument("files", nargs="+", help="OURS.step ORIGINAL.step, in pairs")
        ap.add_argument("--out", required=True)
        ap.add_argument("--seed", type=int, default=1)
        ap.add_argument("--per-stratum", type=int, default=80, help="the most edges of a stratum over all the files (default 80)")
        ap.add_argument("--per-file", type=int, default=40, help="the most edges for a file (default 40)")
        ap.add_argument("--min-edge-mm", type=float, default=2.0, help="mm: the shortest edge, a chain by its sum (the probe's limit, 2)")
        ap.add_argument("--max-faces", type=int, default=5000, help="a file with more faces is left out (default 5000)")
        a = ap.parse_args(sys.argv[2:])
        if len(a.files) % 2:
            ap.error("the files go in pairs: OURS.step ORIGINAL.step")
        edges(a)
    elif sys.argv[1:2] == ["check-edges"]:
        ap = argparse.ArgumentParser(prog="kit_targets.py check-edges", description="every edge target of a kit lands on an edge of its file")
        ap.add_argument("kit", help="the kit folder: NAME.step files and targets/NAME.json (or the JSON files themselves, with --steps)")
        ap.add_argument("--steps", help="the folder of the STEP files if it is not the kit folder")
        ap.add_argument("--role", default="ours", help="the program whose edge targets must pair with the original's (default ours: NAME__ours.json)")
        sys.exit(1 if check_edges(ap.parse_args(sys.argv[2:])) else 0)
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
