#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""How exact a STEP file is, as a CAD kernel sees it: INFORMATION, it judges nothing.

A CAD system that fillets or chamfers along a chain of tangent edges needs the corners to lie on the surfaces around them
and the edges that continue one another to leave a corner in one direction. A file made from a mesh is a few microns off
in both, and Fusion's 1 mm fillet worked on 85% of the chains whose corners were within 1e-6 mm of their surfaces and on
43% of those above 1e-5 mm (the original files of the same parts: 88% and 62%). This reads a STEP file with OpenCASCADE
and says

* `off`: the share of the corners (a vertex with each of the faces around it) that are farther than `--limit` (1e-6 mm)
  from the surface of the face, and the largest distance;
* `joints`: where two edges meet at a corner and go on within half a degree (a chain of tangent edges; the straight edges
  of a mesh that is no surface are left out: a joint needs one curve), how many there are, how many are more than a
  thousandth of a degree off a straight continuation, and the largest angle;
* `tangent`: the edges whose two faces have normals within a degree of one another (a fillet that runs into a wall, a
  rounded corner: faces that are tangent in the design; two flat faces are the facets of a free-form surface and are left
  out), how many there are, how many have normals that differ by more than
  `--tangent` (1e-5 degrees, the angle at which Fusion's Press/Pull of a face next to them begins to fail) at the worst of
  three points of the edge, and the largest angle; with the kinds of the two surfaces (`tangent_kinds` in the JSON).

Usage (the interpreter with `cadquery-ocp`, see `doc/building.md`):

    venv/bin/python scripts/check_exactness.py model.step [--limit MM] [--json FILE] [--most N]

Big files: at most `--most` corners (20000 by default) are looked at, evenly spaced through the file, so the time stays
a minute or two; the numbers say how many. Exit status 0 whatever the numbers are.
"""
import argparse
import json
import math
import sys

import verify_step as vs

CONTINUES = 0.5  # degrees: two edges that leave a corner this close to opposite directions are the same chain
JOINT_LIMIT = 1e-3  # degrees: a joint more off than this is counted
TANGENT_ISH = 1.0  # degrees: two faces whose normals along an edge are this close are tangent in the design
TANGENT_LIMIT = 1e-5  # degrees: tangent faces whose normals differ by more than this along the edge are counted
SAMPLES = (0.15, 0.5, 0.85)  # where along an edge the normals of its faces are compared
MEANS_STRAIGHT = ("line", "polyline")

try:
    from OCP.BRep import BRep_Tool
    from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
    from OCP.GeomAbs import (GeomAbs_BSplineCurve, GeomAbs_Cone, GeomAbs_Cylinder, GeomAbs_Line, GeomAbs_Plane, GeomAbs_Sphere,
                             GeomAbs_Torus)
    from OCP.GeomAPI import GeomAPI_ProjectPointOnSurf
    from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_REVERSED, TopAbs_VERTEX
    from OCP.TopExp import TopExp
    from OCP.TopoDS import TopoDS
    from OCP.gp import gp_Pnt, gp_Vec

    try:  # OpenCASCADE 8 (cadquery-ocp 8) keeps the indexed data map of shapes in `collections`
        from OCP.TopTools import TopTools_IndexedDataMapOfShapeListOfShape as AncestorMap
    except ImportError:
        from OCP.collections import IndexedDataMap_TopoDS_Shape_List_TopoDS_Shape_TopTools_ShapeMapHasher as AncestorMap
    HAVE_OCC = True
except ImportError:  # the summary and the tests need no kernel
    HAVE_OCC = False


def summary(distances, joints, limit=1e-6):
    """What the numbers say: `distances` (mm: how far a corner is from the surface of each face around it) and `joints`
    (degrees off a straight continuation, one per joint of the file)."""
    n = len(distances)
    return {
        "corners": n,
        "off_share": (sum(d > limit for d in distances) / n) if n else 0.0,
        "off_max": max(distances, default=0.0),
        "joints": len(joints),
        "joints_over": sum(j > JOINT_LIMIT for j in joints),
        "joint_max": max(joints, default=0.0),
    }


def tangent_summary(angles, limit=TANGENT_LIMIT):
    """What the numbers say about faces that are tangent in the design: `angles` is `[(kinds, degrees)]`, the worst angle
    between the normals of the two faces along each edge whose faces are within `TANGENT_ISH` of tangent."""
    kinds = {}
    for kind, angle in angles:
        count, over, largest = kinds.get(kind, (0, 0, 0.0))
        kinds[kind] = (count + 1, over + (angle > limit), max(largest, angle))
    return {
        "tangent": len(angles),
        "tangent_over": sum(angle > limit for _, angle in angles),
        "tangent_max": max((angle for _, angle in angles), default=0.0),
        "tangent_kinds": {kind: list(numbers) for kind, numbers in sorted(kinds.items())},
    }


def spread(items, most):
    """At most `most` of the items, evenly spaced through them (all of them when there are no more)."""
    if len(items) <= most:
        return list(items)
    return [items[i * len(items) // most] for i in range(most)]


def joint_angle(first, second):
    """Degrees by which two unit directions that leave a corner are off being opposite, or None when they are not within
    `CONTINUES` of it (the two edges are no chain)."""
    dot = max(-1.0, min(1.0, sum(a * b for a, b in zip(first, second))))
    off = 180.0 - math.degrees(math.acos(dot))
    return off if off <= CONTINUES else None


def read(path):
    shape = vs.read_shape(path)
    if shape is None:
        sys.exit("%s is no STEP file that OpenCASCADE reads" % path)
    return shape


def items(shapes):
    """The shapes of an OpenCASCADE list, in order. Iterating the list from Python costs 0.2 ms an item (seconds on a big file);
    taking the items off a copy of it a fiftieth of that."""
    rest = type(shapes)()
    rest.Assign(shapes)
    found = []
    while not rest.IsEmpty():
        found.append(rest.First())
        rest.RemoveFirst()
    return found


def cached(cache, shape, make):
    """`make(shape)`, once for each shape of a run: a corner meets several faces and edges, an edge two faces and two corners, and
    each time the adaptor of the same face or edge was made again."""
    key = hash(shape)
    if key not in cache:
        cache[key] = make(shape)
    return cache[key]


def curve_kind(curve):
    kind = curve.GetType()
    if kind == GeomAbs_Line or (kind == GeomAbs_BSplineCurve and curve.Degree() == 1):
        return "line"
    return "curve"


def end_directions(curve):
    """[(point, unit direction leaving the curve there)] at its two ends."""
    first, last = curve.FirstParameter(), curve.LastParameter()
    found = []
    for at, sign in ((first, 1.0), (last, -1.0)):
        point, derivative = gp_Pnt(), gp_Vec()
        curve.D1(at, point, derivative)
        if derivative.Magnitude() < 1e-12:  # a degenerate end: a little way in
            curve.D1(at + sign * 1e-3 * (last - first), point, derivative)
        if derivative.Magnitude() >= 1e-12:
            derivative.Normalize()
            found.append((point, (sign * derivative.X(), sign * derivative.Y(), sign * derivative.Z())))
    return found


def kind_of(adaptor):
    return {GeomAbs_Plane: "pln", GeomAbs_Cylinder: "cyl", GeomAbs_Cone: "con", GeomAbs_Sphere: "sph", GeomAbs_Torus: "tor"}.get(
        adaptor.GetType(), "oth")


def outward_normal(face, adaptor, point):
    """The unit normal of the face at `point` (a point of its surface), pointing out of the solid; None where there is none."""
    if adaptor.GetType() == GeomAbs_Plane:
        d = adaptor.Plane().Axis().Direction()
        n = (d.X(), d.Y(), d.Z())
    else:
        projection = GeomAPI_ProjectPointOnSurf(point, BRep_Tool.Surface_s(face))
        if not projection.NbPoints():
            return None
        u, v = projection.LowerDistanceParameters()
        at, du, dv = gp_Pnt(), gp_Vec(), gp_Vec()
        adaptor.D1(u, v, at, du, dv)
        cross = du.Crossed(dv)
        if cross.Magnitude() < 1e-14:
            return None
        cross.Normalize()
        n = (cross.X(), cross.Y(), cross.Z())
    return tuple(-x for x in n) if face.Orientation() == TopAbs_REVERSED else n


def tangent_angles(shape, most, surfaces=None, curves=None):
    """`[(kinds, degrees)]` for the edges between two faces that are tangent in the design (see `tangent_summary`)."""
    surfaces, curves = {} if surfaces is None else surfaces, {} if curves is None else curves
    faces_of = AncestorMap()
    TopExp.MapShapesAndAncestors_s(shape, TopAbs_EDGE, TopAbs_FACE, faces_of)
    found = []
    for i in spread(list(range(1, faces_of.Extent() + 1)), most):
        faces, seen = [], set()
        for face in items(faces_of.FindFromIndex(i)):
            if hash(face) not in seen:
                seen.add(hash(face))
                faces.append(TopoDS.Face(face))
        if len(faces) != 2:
            continue
        adaptors = [cached(surfaces, face, BRepAdaptor_Surface) for face in faces]
        curve = cached(curves, TopoDS.Edge(faces_of.FindKey(i)), BRepAdaptor_Curve)
        first, last = curve.FirstParameter(), curve.LastParameter()
        worst = 0.0
        for t in SAMPLES:
            point = curve.Value(first + (last - first) * t)
            n = [outward_normal(face, adaptor, point) for face, adaptor in zip(faces, adaptors)]
            if None not in n:
                dot = max(-1.0, min(1.0, sum(a * b for a, b in zip(*n))))
                worst = max(worst, math.degrees(math.acos(dot)))
        kinds = "-".join(sorted(kind_of(a) for a in adaptors))
        # two flat faces a degree apart are facets of a free-form surface, not faces that are tangent in the design
        if worst < TANGENT_ISH and kinds != "pln-pln":
            found.append((kinds, worst))
    return found


def measure(path, limit, most, a_limit=TANGENT_LIMIT):
    shape = read(path)
    around = AncestorMap()
    TopExp.MapShapesAndAncestors_s(shape, TopAbs_VERTEX, TopAbs_FACE, around)
    edges_at = AncestorMap()
    TopExp.MapShapesAndAncestors_s(shape, TopAbs_VERTEX, TopAbs_EDGE, edges_at)
    corners = spread(list(range(1, around.Extent() + 1)), most)
    distances, joints = [], []
    surfaces, curves, ends = {}, {}, {}  # the adaptors of the faces and the edges, and where an edge leaves its two ends

    def leave(edge):
        curve = cached(curves, edge, BRepAdaptor_Curve)
        return curve_kind(curve), end_directions(curve)

    for i in corners:
        vertex = TopoDS.Vertex(around.FindKey(i))
        point = BRep_Tool.Pnt_s(vertex)
        for face in items(around.FindFromIndex(i)):
            face = TopoDS.Face(face)
            adaptor = cached(surfaces, face, BRepAdaptor_Surface)
            if adaptor.GetType() == GeomAbs_Plane:
                distances.append(adaptor.Plane().Distance(point))
                continue
            projection = GeomAPI_ProjectPointOnSurf(point, BRep_Tool.Surface_s(face))
            if projection.NbPoints():
                distances.append(projection.LowerDistance())
        leaving = []
        seen = set()
        for edge in items(edges_at.FindFromKey(vertex)):
            if hash(edge) in seen:  # an edge is listed once for each of its two sides
                continue
            seen.add(hash(edge))
            kind, ended = cached(ends, TopoDS.Edge(edge), leave)
            leaving += [(kind, direction) for at, direction in ended if at.Distance(point) < 1e-4]
        for a in range(len(leaving)):
            for b in range(a + 1, len(leaving)):
                if "curve" in (leaving[a][0], leaving[b][0]):
                    off = joint_angle(leaving[a][1], leaving[b][1])
                    if off is not None:
                        joints.append(off)
    result = summary(distances, joints, limit)
    result.update(tangent_summary(tangent_angles(shape, most, surfaces, curves), a_limit))
    result.update(vertices=around.Extent(), looked_at=len(corners))
    return result


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("step", help="the STEP file")
    ap.add_argument("--limit", type=float, default=1e-6, help="mm: a corner farther than this from a surface around it is off (default 1e-6)")
    ap.add_argument("--tangent", type=float, default=TANGENT_LIMIT, help="degrees: tangent faces whose normals differ by more than this along their edge are counted (default 1e-5)")
    ap.add_argument("--most", type=int, default=20000, help="the most corners and the most edges looked at (default 20000)")
    ap.add_argument("--json", metavar="FILE", help="also write the numbers here")
    a = ap.parse_args()
    if not HAVE_OCC:
        sys.exit("OpenCASCADE (cadquery-ocp) is needed: see doc/building.md")
    result = measure(a.step, a.limit, a.most, a.tangent)
    print("%s: corners %d of %d, off by more than %g mm: %.1f%% (largest %.2e mm); joints %d, %d over %g deg (largest %.2e deg); "
          "tangent faces %d, %d over %g deg (largest %.2e deg)"
          % (a.step, result["looked_at"], result["vertices"], a.limit, 100 * result["off_share"], result["off_max"], result["joints"],
             result["joints_over"], JOINT_LIMIT, result["joint_max"], result["tangent"], result["tangent_over"], a.tangent,
             result["tangent_max"]))
    if a.json:
        with open(a.json, "w") as f:
            json.dump(dict({"format": "solidify-exactness", "version": 2, "limit_mm": a.limit, "tangent_deg": a.tangent}, **result), f, indent=1)
            f.write("\n")


if __name__ == "__main__":
    main()
