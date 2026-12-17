#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""A test bench WITH the right answer: real CAD parts (their STEP files are the truth), meshed, converted, compared.

For each CAD part (`.step`) of the database (`models_db.py`: a folder of your own, or a private git repository; nothing of it enters this
repository): the STEP file is read with OpenCASCADE and its faces that
lie on one surface are merged (what a clean native STEP holds); the part is meshed (`BRepMesh_IncrementalMesh`) at three qualities
and written as a binary STL; `solidify convert` makes a STEP of each (default mode, and `--nurbs` for the cases asked for); the
STEP of the result is read back and compared with the TRUE faces and edges. The comparison reads only the STEP of the result: it
does not depend on how the converter works inside. The fourth quality, `repo`, is the mesh that the database holds for a
part (the mesh next to it with the same name: a real exporter's mesh, in its own frame): it is put on the STEP part first (principal axes and iterative closest points,
refused when it does not fit to 1e-3 of the diagonal) and converted as it is.

For every true face the verdict is one of: `recovered` (one face of the result, of the same kind, on the same surface to the
tolerance, with an area within 10%), `params` (one face of the same kind but off by more than the tolerance), `wrong_type` (one
face, another kind), `split_same` (several faces of its own kind: a seam, a halved cylinder), `split_other` (several faces of other
kinds), `triangles` (only loose triangles: planar faces of three edges or fewer), `merged` (one face that is also over its
neighbours), `missing` (the surface is not in the result). Every true straight or circular edge between two faces that bend by
20 degrees or more (as `probe_edit.py` takes them) is `unique` (one edge of the result), a `chain` of k edges, `merged` (one edge
longer than the true one), `partial` or `absent`; and a chamfer of 1 mm and 0.2 mm (`probe_edit.py` does it) is tried on a sample
of them, on the true part and on the result: it is kept when it works on the result as far along the edge as on the true part.
The report tells what the mesh cannot give from what the program fails to find: a face or an edge that is right with the finest
mesh and not with a coarser one is a limit of the information (`info`), one that is wrong with the finest as well is a `defect`;
the faces are grouped by class (hole, peg, chamfer, blends, ...), by what bounds them (a spline edge: another curved surface cuts
them) and by what cuts them.

Everything is relative to the part: the mesh qualities are fractions of the diagonal of its box and radians, the tolerance of
the comparison is 1e-3 of the diagonal and 1 degree, and what a face is (hole wall, peg, chamfer, blend, ...) is told from its
surface and its neighbours. No rule or threshold belongs to a part.

Setup (once):   python3 -m venv venv && venv/bin/pip install cadquery-ocp numpy      (OpenCASCADE and VTK; VTK is a requirement of cadquery-ocp)
Usage:          venv/bin/python scripts/truth_bench.py run --bin SOLIDIFY --work FOLDER [--models FOLDER_OR_GIT_URL] [--first N | --parts ID ...]
                    [--qualities coarse,medium,fine,repo] [--modes default,nurbs,blends] [--mode-bin MODE=SOLIDIFY] [--chamfer 6] [--max-triangles 400000] [--force]
                venv/bin/python scripts/truth_bench.py report --work FOLDER [--json FILE] [--worst 12] [--brief]
                venv/bin/python scripts/truth_bench.py features [--models FOLDER_OR_GIT_URL]     (counts what each part is made of)
No path is built in: `--bin` is the converter (a built `solidify`), the database is `--models` or $SOLIDIFY_MODELS (no database: the
program stops with code 2 and says how to give one), `--work` a folder of your own (created by `run`); a missing one stops the
program with a message that names it. `--parts` takes identifiers or glob patterns (`a/*`), `--set dev|test` the half of models.json.
`run` keeps what it made in `--work` (the STL files, the results, one JSON per case) and skips what is there; a whole run on a
shared machine goes through that machine's rules for heavy jobs. `report` reads the cases of the work folder, prints the tables
(`--brief`: the short one) and, with `--json`, writes them with the worst cases and what is needed to redo each (part, quality,
mode, face). Exit status 0, whatever the numbers are (it measures, it does not judge).
"""
import argparse
import itertools
import json
import math
import os
import random
import re
import struct
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import models_db  # noqa: E402
import probe_edit as pe  # noqa: E402  (importable without OpenCASCADE)

try:
    import numpy as np
    from OCP.BRep import BRep_Tool
    from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
    from OCP.BRepBndLib import BRepBndLib
    from OCP.BRepBuilderAPI import BRepBuilderAPI_Transform
    from OCP.BRepCheck import BRepCheck_Analyzer
    from OCP.BRepGProp import BRepGProp, BRepGProp_Face
    from OCP.BRepMesh import BRepMesh_IncrementalMesh
    from OCP.BRepTools import BRepTools
    from OCP.Bnd import Bnd_Box
    from OCP.GCPnts import GCPnts_QuasiUniformDeflection
    from OCP.GProp import GProp_GProps
    from OCP.IFSelect import IFSelect_RetDone
    from OCP.ShapeAnalysis import ShapeAnalysis_CanonicalRecognition
    from OCP.ShapeUpgrade import ShapeUpgrade_UnifySameDomain
    from OCP.StlAPI import StlAPI_Writer
    from OCP.STEPControl import STEPControl_Reader
    from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_REVERSED, TopAbs_SOLID
    from OCP.TopLoc import TopLoc_Location
    from OCP.TopoDS import TopoDS
    from OCP.gp import gp_Cone, gp_Cylinder, gp_Pln, gp_Pnt, gp_Sphere, gp_Trsf, gp_Vec
    from vtkmodules.util import numpy_support
    from vtkmodules.vtkCommonCore import mutable, vtkPoints, vtkSMPTools
    from vtkmodules.vtkCommonDataModel import vtkCellArray, vtkPolyData, vtkStaticCellLocator
except ImportError:  # the pure helpers below stay importable (scripts/test_truth_bench.py)
    HAVE_OCC = False
else:
    HAVE_OCC = pe.HAVE_OCC
    vtkSMPTools.Initialize(1)  # the machine is shared: one thread

# Mesh quality: (linear deflection as a fraction of the diagonal of the box of the part, angular deflection in radians).
# A CAD export or a slicer gives 0.01 to 0.1 mm on a part of 100 mm, that is 1e-4 to 1e-3 of its diagonal, and 0.1 to 0.5 rad.
QUALITIES = {"coarse": (5e-4, 0.5), "medium": (1e-4, 0.2), "fine": (2e-5, 0.1)}
REFERENCE = (1e-5, 0.2)  # the mesh the samples are drawn from and the nearest face is found on: finer than the finest quality
LEN_TOL = 1e-3  # a face or an edge is where it should be when it is within this fraction of the diagonal of it ...
ANG_TOL = 1.0  # ... and the directions of its surface agree within this many degrees
TANGENT = 5.0  # neighbours whose normals differ by less than this many degrees are tangent: the face is a blend
MIN_BEND = 20.0  # an edge is one to chamfer when its faces bend at least this many degrees (as probe_edit.py)
MIN_LENGTH = 2.0  # mm: an edge shorter than twice the largest chamfer (1 mm) is not tried
SIZES = (1.0, 0.2)  # chamfers tried, mm (as probe_edit.py)
HALF_TURN = math.radians(150)  # a cylinder that goes round at least this far is a hole or a peg; less is a part of a blend or of a slot
STRIP = 0.05  # a plane narrower than this fraction of the diagonal, with both long edges bent by 10 to 80 degrees, is a chamfer
FIT = 1e-3  # the mesh of a database is on its STEP part when the points of the STL are, on average, within this fraction of the diagonal of it
SAMPLES = 60000  # points on the true faces (at least 48 each) and on the faces of the result (at least 1 each), by area
KIND_OF = {"plane": "plane", "cylinder": "cylinder", "cone": "cone", "sphere": "sphere", "torus": "torus"}
VERDICTS = ("recovered", "params", "wrong_type", "split_same", "split_other", "triangles", "merged", "missing")
EDGE_VERDICTS = ("unique", "chain", "merged", "partial", "absent")


class Refused(Exception):
    """A part or a file that cannot be used: the message says why."""


# ---------------------------------------------------------------- verdicts (no kernel: tested on numbers)

def decide_face(true_kind, true_area, entries, params_ok, homes, far):
    """The verdict on one true face. `entries`: the faces of the result that hold some of its sample points, largest `share`
    first, each {"share": fraction of the face's points that are nearest to it, "kind", "area", "triangle": a planar face of
    three edges or fewer}. `params_ok`: the largest one lies on the surface of the true face. `homes`: how many faces of the
    result belong to this true face (most of their points are on it). `far`: the surface is not near any face of the result.
    Returns (verdict, number of faces). A face of the result that is as large as the true face and holds most of it is that
    face: the points along a border where two faces are tangent are nearest to either, so a share of 0.75 is full cover; what
    lies on this true face of a face of the result is its share of the true area, `inside` (1 when it is all there)."""
    for e in entries:
        e["inside"] = min(1.0, e["share"] * true_area / max(e["area"], 1e-300))
    if far or not entries:
        return "missing", 0
    top = entries[0]
    ratio = top["area"] / max(true_area, 1e-300)
    if any(e["share"] >= 0.25 and e["inside"] < 0.75 for e in entries):
        return "merged", max(homes, 1)
    if top["share"] >= 0.75:
        if ratio > 1.1:
            return "merged", 1
        if ratio >= 0.9:
            if top["kind"] != true_kind:
                return "wrong_type", 1
            return ("recovered" if params_ok else "params"), 1
    k = max(homes, 2)
    own = [e for e in entries if e["inside"] >= 0.5]
    if own and sum(e["share"] for e in own if e["triangle"]) >= 0.8 * sum(e["share"] for e in own):
        return "triangles", k
    if own and sum(e["share"] for e in own if e["kind"] == true_kind) >= 0.8 * sum(e["share"] for e in own):
        return "split_same", k
    return "split_other", k


def decide_edge(distances, nearest, lengths, true_length, tol, homes):
    """The verdict on one true edge, from sample points along it: `distances[j]` of point j from the nearest edge of the
    result, `nearest[j]` the index of that edge, `lengths[index]` the length of an edge of the result, `homes` how many edges
    of the result have their middle on this true edge. Returns (verdict, number of edges)."""
    near = [i for d, i in zip(distances, nearest) if d <= tol]
    cover = len(near) / max(len(distances), 1)
    if cover < 0.9:
        return ("partial" if cover >= 0.1 else "absent"), 0
    distinct = set(near)
    if len(distinct) == 1:
        ratio = lengths[near[0]] / max(true_length, 1e-300)
        return ("unique" if 0.9 <= ratio <= 1.1 else "merged" if ratio > 1.1 else "partial"), 1
    return "chain", max(len(distinct), homes)


# ---------------------------------------------------------------- the kernel side

def read_step(path):
    reader = STEPControl_Reader()
    if reader.ReadFile(path) != IFSelect_RetDone:
        raise Refused("OpenCASCADE cannot read %s" % path)
    reader.TransferRoots()
    return reader.OneShape()


def unified(shape):
    """The same shape with the faces that lie on one surface merged (what a clean native STEP holds)."""
    maker = ShapeUpgrade_UnifySameDomain(shape, True, True, True)
    maker.Build()
    return maker.Shape()


def diagonal(shape):
    box = Bnd_Box()
    BRepBndLib.Add_s(shape, box)
    lo, hi = box.CornerMin(), box.CornerMax()
    return math.sqrt((hi.X() - lo.X()) ** 2 + (hi.Y() - lo.Y()) ** 2 + (hi.Z() - lo.Z()) ** 2)


def count_of(shape, kind):
    return pe.sub_shapes(shape, kind).Extent()


def unit(v):
    n = math.sqrt(sum(x * x for x in v))
    return [x / n for x in v] if n > 0 else list(v)


def angle(a, b):
    """The angle in degrees between two directions."""
    d = sum(x * y for x, y in zip(unit(a), unit(b)))
    return math.degrees(math.acos(max(-1.0, min(1.0, d))))


def acute(a, b):
    """The angle in degrees between two lines (the direction of an axis has no sign)."""
    d = abs(sum(x * y for x, y in zip(unit(a), unit(b))))
    return math.degrees(math.acos(min(1.0, d)))


def line_distance(point, origin, direction):
    """The distance of a point from the line through `origin` along `direction`."""
    d = unit(direction)
    w = [p - o for p, o in zip(point, origin)]
    along = sum(x * y for x, y in zip(w, d))
    return math.sqrt(max(0.0, sum(x * x for x in w) - along * along))


def xyz(p):
    return [p.X(), p.Y(), p.Z()]


def outward_normal(face):
    """The unit normal of a face at the middle of its parameters, pointing out of the solid (None where it is singular)."""
    u0, u1, v0, v1 = BRepTools.UVBounds_s(face)
    point, normal = gp_Pnt(), gp_Vec()
    BRepGProp_Face(face).Normal((u0 + u1) / 2, (v0 + v1) / 2, point, normal)
    return None if normal.Magnitude() < 1e-12 else unit([normal.X(), normal.Y(), normal.Z()])


def canonical_of(face, tol):
    """A free-form face that is a plane, a cylinder, a cone or a sphere to `tol` (a CAD system writes some blends as B-splines
    that are circles swept straight): (kind, params) as `surface_of` gives them, or None."""
    rec = ShapeAnalysis_CanonicalRecognition(face)
    plane, cylinder, cone, sphere = gp_Pln(), gp_Cylinder(), gp_Cone(), gp_Sphere()
    if rec.IsPlane(tol, plane):
        n, out = xyz(plane.Axis().Direction()), outward_normal(face)
        return "plane", {"n": n if out is None or sum(a * b for a, b in zip(n, out)) >= 0 else [-x for x in n], "p": xyz(plane.Location())}
    if rec.IsCylinder(tol, cylinder):
        return "cylinder", {"o": xyz(cylinder.Location()), "a": xyz(cylinder.Axis().Direction()), "r": cylinder.Radius()}
    if rec.IsCone(tol, cone):
        return "cone", {"o": xyz(cone.Location()), "a": xyz(cone.Axis().Direction()), "r": cone.RefRadius(), "half": abs(math.degrees(cone.SemiAngle()))}
    if rec.IsSphere(tol, sphere):
        return "sphere", {"o": xyz(sphere.Location()), "r": sphere.Radius()}
    return None


def surface_of(face, canonical_tol=None):
    """What the surface of a face is: {"kind": plane, cylinder, cone, sphere, torus or freeform, "raw": the OpenCASCADE name,
    "params": numbers of it (the normal of a plane points out of the solid)}. With `canonical_tol` a free-form face that is
    a plane, cylinder, cone or sphere to that tolerance has that kind (and "canonical": True): the truth is the shape of the
    surface, not how the file wrote it."""
    s = BRepAdaptor_Surface(face, True)
    raw = s.GetType().name.replace("GeomAbs_", "")
    kind = KIND_OF.get(raw.lower(), "freeform")
    out = {"kind": kind, "raw": raw, "params": {}}
    if kind == "plane":
        pl = s.Plane()
        n = xyz(pl.Axis().Direction())
        if face.Orientation() == TopAbs_REVERSED:
            n = [-x for x in n]
        out["params"] = {"n": n, "p": xyz(pl.Location())}
    elif kind == "cylinder":
        c = s.Cylinder()
        out["params"] = {"o": xyz(c.Location()), "a": xyz(c.Axis().Direction()), "r": c.Radius()}
    elif kind == "cone":
        c = s.Cone()
        out["params"] = {"o": xyz(c.Location()), "a": xyz(c.Axis().Direction()), "r": c.RefRadius(), "half": abs(math.degrees(c.SemiAngle()))}
    elif kind == "sphere":
        c = s.Sphere()
        out["params"] = {"o": xyz(c.Location()), "r": c.Radius()}
    elif kind == "torus":
        c = s.Torus()
        out["params"] = {"o": xyz(c.Location()), "a": xyz(c.Axis().Direction()), "R": c.MajorRadius(), "r": c.MinorRadius()}
    elif canonical_tol:
        found = canonical_of(face, canonical_tol)
        if found:
            out.update({"kind": found[0], "params": found[1], "canonical": True})
    return out


def angular_extent(face, params, deflection):
    """How far round its axis a cylinder or a cone goes, in radians, from the points of its edges (for a face that is not
    parametrised by the angle: a canonical one). 2 pi minus the largest gap between the angles of the points, less the usual
    spacing of them."""
    axis = unit(params["a"])
    ref = unit([1.0 if abs(axis[0]) < 0.9 else 0.0, 0.0 if abs(axis[0]) < 0.9 else 1.0, 0.0])
    ref = unit([r - sum(a * b for a, b in zip(ref, axis)) * c for r, c in zip(ref, axis)])
    side = [axis[1] * ref[2] - axis[2] * ref[1], axis[2] * ref[0] - axis[0] * ref[2], axis[0] * ref[1] - axis[1] * ref[0]]
    angles = []
    for edge in pe.sub_shapes(face, TopAbs_EDGE):
        for p in discretize(TopoDS.Edge(edge), deflection):
            w = [a - b for a, b in zip(p, params["o"])]
            angles.append(math.atan2(sum(a * b for a, b in zip(w, side)), sum(a * b for a, b in zip(w, ref))))
    if len(angles) < 2:
        return 0.0
    angles = sorted({round(a, 9) for a in angles})
    gaps = [b - a for a, b in zip(angles, angles[1:])] + [angles[0] + 2 * math.pi - angles[-1]]
    return 2 * math.pi - max(0.0, max(gaps) - sorted(gaps)[len(gaps) // 2])  # the usual spacing of the points is not a gap of the face


def concave_of(face, surface):
    """True when the solid is outside the curved surface (a hole wall, a groove, the foot of a peg), false when it is inside
    (a peg, a rounded edge). Told by the normal, which points out of the solid, against the axis, the centre or the tube."""
    kind, p = surface["kind"], surface["params"]
    if kind not in ("cylinder", "cone", "sphere", "torus"):
        return False
    u0, u1, v0, v1 = BRepTools.UVBounds_s(face)
    point, normal = gp_Pnt(), gp_Vec()
    BRepGProp_Face(face).Normal((u0 + u1) / 2, (v0 + v1) / 2, point, normal)
    if normal.Magnitude() < 1e-12:
        return False
    x, n = xyz(point), [normal.X(), normal.Y(), normal.Z()]
    if kind == "sphere":
        away = [a - b for a, b in zip(x, p["o"])]
    else:
        axis = unit(p["a"])
        w = [a - b for a, b in zip(x, p["o"])]
        along = sum(a * b for a, b in zip(w, axis))
        radial = [a - along * b for a, b in zip(w, axis)]
        if kind == "torus":  # from the centre of the tube (a circle of the major radius) to the point
            ring = unit(radial)
            away = [r - p["R"] * q + along * b for r, q, b in zip(radial, ring, axis)]
        else:
            away = radial
    return sum(a * b for a, b in zip(n, away)) < 0


def area_of(shape):
    props = GProp_GProps()
    BRepGProp.SurfaceProperties_s(shape, props)
    return props.Mass()


def describe(shape, diag):
    """The faces and the edges worth testing of a shape (the truth): faces [{kind, params, area, concave, extent, edges, g1,
    bends, class}], the maps, and the candidate edges {kind: [indices]} with their bends."""
    _, edge_map, face_map, faces_of = pe.index(shape)
    faces = []
    for i in range(1, face_map.Extent() + 1):
        face = TopoDS.Face(face_map.FindKey(i))
        s = surface_of(face, 0.1 * LEN_TOL * diag)
        u0, u1, v0, v1 = BRepTools.UVBounds_s(face)
        extent = u1 - u0
        if s.get("canonical") and s["kind"] in ("cylinder", "cone"):
            extent = angular_extent(face, s["params"], 0.1 * LEN_TOL * diag)
        edges_here = pe.sub_shapes(face, TopAbs_EDGE)
        kinds_here = {pe.edge_kind(BRepAdaptor_Curve(TopoDS.Edge(edges_here.FindKey(k)))) for k in range(1, edges_here.Extent() + 1)}
        s.update({"index": i, "area": area_of(face), "concave": concave_of(face, s), "extent": extent if s["kind"] != "plane" else 0.0,
                  "edges": edges_here.Extent(), "neighbours": [],
                  "boundary": "plain" if kinds_here <= {"line", "circle"} else "conic" if kinds_here <= {"line", "circle", "other"} else "spline"})
        faces.append(s)
    pool = pe.candidates(edge_map, faces_of, ("line", "circle"), 0.0)  # every straight or circular edge between two faces
    bends = {}
    for i in range(1, edge_map.Extent() + 1):
        faces_here = sorted(faces_of.get(i, ()))
        edge = TopoDS.Edge(edge_map.FindKey(i))
        if len(faces_here) != 2 or BRep_Tool.Degenerated_s(edge):
            continue
        fa, fb = (TopoDS.Face(face_map.FindKey(f)) for f in faces_here)
        try:
            bend = pe.bend_of(edge, fa, fb)
        except Exception:  # a face with no usable normal at the edge: no bend, and the edge is not tried
            bend = None
        bends[i] = bend
        for a, b in ((faces_here[0], faces_here[1]), (faces_here[1], faces_here[0])):
            faces[a - 1]["neighbours"].append({"face": b, "edge": i, "bend": bend, "length": pe.mass(edge, False)})
    for f in faces:
        near = [n for n in f["neighbours"] if n["bend"] is not None]
        f["g1"] = any(n["bend"] < TANGENT for n in near)
        longest = sorted(near, key=lambda n: -n["length"])[:2]
        perimeter = sum(n["length"] for n in near)
        f["strip"] = (f["kind"] == "plane" and len(longest) == 2 and all(10.0 <= n["bend"] <= 80.0 for n in longest)
                      and perimeter > 0 and 2 * f["area"] / perimeter < STRIP * diag)
    edge_kind_of = {n["edge"]: pe.edge_kind(BRepAdaptor_Curve(TopoDS.Edge(edge_map.FindKey(n["edge"])))) for f in faces for n in f["neighbours"]}
    for f in faces:  # the first pass of the classes, then the blends beside holes and pegs
        f["class"] = base_class(f)
    for f in faces:
        if f["class"].startswith("fillet"):
            beside = {faces[n["face"] - 1]["class"] for n in f["neighbours"] if n["bend"] is not None and n["bend"] < TANGENT}
            if beside & {"peg", "hole"}:
                f["class"] = "rim-round" if not f["concave"] else "foot-round"
    for f in faces:  # what lies across the edges that are neither lines nor circles: the surface that cuts this one
        f["cut_by"] = sorted({faces[n["face"] - 1]["class"] for n in f["neighbours"] if edge_kind_of[n["edge"]] not in ("line", "circle")})
    return {"faces": faces, "maps": (edge_map, face_map, faces_of), "pool": pool, "bends": bends}


def base_class(f):
    """What a face of a part is, from its surface and its neighbours: plane, chamfer (a narrow plane that bends 10 to 80
    degrees on both long edges), hole (a concave cylinder that goes at least 150 degrees round), peg (a convex one), a blend
    (a curved face tangent to a neighbour: fillet-cyl, fillet-torus, fillet-sphere, fillet-free), cyl-part (the rest of the
    cylinders), cone-in (a concave cone: a countersink or the entry of a hole), cone-out (a convex one), torus, sphere,
    freeform."""
    k = f["kind"]
    if k == "plane":
        return "chamfer" if f["strip"] else "plane"
    if k == "cylinder":
        if f["extent"] >= HALF_TURN:
            return "hole" if f["concave"] else "peg"
        return "fillet-cyl" if f["g1"] else "cyl-part"
    if k == "cone":
        return "cone-in" if f["concave"] else "cone-out"
    if k == "torus":
        return "fillet-torus" if f["g1"] else "torus"
    if k == "sphere":
        return "fillet-sphere" if f["g1"] else "sphere"
    return "fillet-free" if f["g1"] else "freeform"


def mesh_shape(shape, linear, angular):
    BRepTools.Clean_s(shape)
    BRepMesh_IncrementalMesh(shape, linear, False, angular, False)  # not in parallel: the machine is shared


def triangles_of(shape, face_map):
    """The triangles of a meshed shape: (array (n, 3, 3) of corners, array (n,) of the index of the face)."""
    corners, labels = [], []
    for i in range(1, face_map.Extent() + 1):
        loc = TopLoc_Location()
        t = BRep_Tool.Triangulation_s(TopoDS.Face(face_map.FindKey(i)), loc)
        if t is None or t.NbTriangles() == 0:
            continue
        trsf = loc.Transformation()
        nodes = np.array([xyz(t.Node(k).Transformed(trsf)) for k in range(1, t.NbNodes() + 1)])
        index = np.array([t.Triangle(k).Get() for k in range(1, t.NbTriangles() + 1)]) - 1
        corners.append(nodes[index])
        labels.append(np.full(len(index), i, dtype=np.int32))
    if not corners:
        return np.zeros((0, 3, 3)), np.zeros(0, dtype=np.int32)
    return np.concatenate(corners), np.concatenate(labels)


def triangle_counts(face_map):
    counts = {}
    for i in range(1, face_map.Extent() + 1):
        t = BRep_Tool.Triangulation_s(TopoDS.Face(face_map.FindKey(i)), TopLoc_Location())
        counts[i] = 0 if t is None else t.NbTriangles()
    return counts


def write_stl(shape, path):
    writer = StlAPI_Writer()
    writer.ASCIIMode = False
    if not writer.Write(shape, path):
        raise Refused("cannot write %s" % path)


class Locator:
    """The nearest cell (a triangle or a segment) of a set of them to a point: a VTK static cell locator. `cells` is an array
    (n, 3, 3) of triangles or (n, 2, 3) of segments and `labels` the number each cell carries."""

    def __init__(self, cells, labels):
        self.labels = np.asarray(labels)
        self.empty = len(cells) == 0
        if self.empty:
            return
        n, k = cells.shape[0], cells.shape[1]
        points = vtkPoints()
        points.SetData(numpy_support.numpy_to_vtk(np.ascontiguousarray(cells.reshape(-1, 3), dtype=np.float64), deep=True))
        array = vtkCellArray()
        array.SetData(numpy_support.numpy_to_vtkIdTypeArray(np.arange(0, k * n + 1, k, dtype=np.int64), deep=True),
                      numpy_support.numpy_to_vtkIdTypeArray(np.arange(k * n, dtype=np.int64), deep=True))
        self.poly = vtkPolyData()
        self.poly.SetPoints(points)
        (self.poly.SetPolys if k == 3 else self.poly.SetLines)(array)
        self.locator = vtkStaticCellLocator()
        self.locator.SetDataSet(self.poly)
        self.locator.BuildLocator()

    def closest(self, points):
        """(the point of the mesh nearest to each point, its distance)."""
        n = len(points)
        found, closest, cell, sub, d2 = np.empty((n, 3)), [0.0] * 3, mutable(0), mutable(0), mutable(0.0)
        dist = np.empty(n)
        for j in range(n):
            self.locator.FindClosestPoint(points[j], closest, cell, sub, d2)
            found[j], dist[j] = closest, math.sqrt(float(d2))
        return found, dist

    def nearest(self, points):
        """(the label of the nearest cell of each point, its distance)."""
        n = len(points)
        if self.empty or n == 0:
            return np.full(n, -1, dtype=np.int64), np.full(n, np.inf)
        closest, cell, sub, d2 = [0.0] * 3, mutable(0), mutable(0), mutable(0.0)
        cells, dist = np.empty(n, dtype=np.int64), np.empty(n)
        for j in range(n):
            self.locator.FindClosestPoint(points[j], closest, cell, sub, d2)
            cells[j], dist[j] = int(cell), math.sqrt(float(d2))
        return self.labels[cells], dist


def sample_triangles(cells, labels, counts, rng):
    """`counts[label]` random points on the triangles of each label, spread by area. Returns (points, labels of the points)."""
    area = 0.5 * np.linalg.norm(np.cross(cells[:, 1] - cells[:, 0], cells[:, 2] - cells[:, 0]), axis=1)
    order = np.argsort(labels, kind="stable")
    points, owners = [], []
    for group in np.split(order, np.flatnonzero(np.diff(labels[order])) + 1) if len(order) else []:
        label = int(labels[group[0]])
        m, a = counts.get(label, 0), area[group]
        if m <= 0 or a.sum() <= 0:
            continue
        pick = group[np.minimum(np.searchsorted(np.cumsum(a) / a.sum(), rng.random(m), side="right"), len(group) - 1)]
        u, v = rng.random(m), rng.random(m)
        flip = u + v > 1
        u[flip], v[flip] = 1 - u[flip], 1 - v[flip]
        points.append(cells[pick, 0] + u[:, None] * (cells[pick, 1] - cells[pick, 0]) + v[:, None] * (cells[pick, 2] - cells[pick, 0]))
        owners.append(np.full(m, label, dtype=np.int64))
    if not points:
        return np.zeros((0, 3)), np.zeros(0, dtype=np.int64)
    return np.concatenate(points), np.concatenate(owners)


def area_by_label(cells, labels):
    area = 0.5 * np.linalg.norm(np.cross(cells[:, 1] - cells[:, 0], cells[:, 2] - cells[:, 0]), axis=1)
    found, inverse = np.unique(labels, return_inverse=True)
    return {int(l): float(a) for l, a in zip(found, np.bincount(inverse, weights=area))}


def sample_counts(areas, budget, least):
    total = sum(areas.values()) or 1.0
    return {label: max(least, int(round(budget * a / total))) for label, a in areas.items()}


def params_error(true_surface, result_surface, tol_len):
    """How far the parameters of a result face are from those of the true face: (errors, true when all are within the tolerance).
    The kinds are the same here; free-form faces have no parameters (the distance of their points is judged apart)."""
    t, r = true_surface["params"], result_surface["params"]
    kind = true_surface["kind"]
    if kind == "plane":
        err = {"normal_deg": angle(t["n"], r["n"])}
        return err, err["normal_deg"] <= ANG_TOL
    if kind in ("cylinder", "cone"):
        err = {"axis_deg": acute(t["a"], r["a"]), "axis_off": line_distance(t["o"], r["o"], r["a"])}
        ok = err["axis_deg"] <= ANG_TOL and err["axis_off"] <= tol_len
        if kind == "cylinder":
            err["radius"] = abs(t["r"] - r["r"])
            return err, ok and err["radius"] <= tol_len
        err["half_deg"] = abs(t["half"] - r["half"])
        return err, ok and err["half_deg"] <= ANG_TOL
    if kind == "sphere":
        err = {"center_off": math.dist(t["o"], r["o"]), "radius": abs(t["r"] - r["r"])}
        return err, err["center_off"] <= tol_len and err["radius"] <= tol_len
    if kind == "torus":
        err = {"axis_deg": acute(t["a"], r["a"]), "center_off": math.dist(t["o"], r["o"]), "major": abs(t["R"] - r["R"]), "minor": abs(t["r"] - r["r"])}
        return err, err["axis_deg"] <= ANG_TOL and max(err["center_off"], err["major"], err["minor"]) <= tol_len
    return {}, True


def discretize(edge, deflection):
    """The points of an edge as a polyline that is within `deflection` of it."""
    curve = BRepAdaptor_Curve(edge)
    q = GCPnts_QuasiUniformDeflection(curve, deflection)
    if q.IsDone() and q.NbPoints() >= 2:
        return np.array([xyz(q.Value(i)) for i in range(1, q.NbPoints() + 1)])
    return np.array([xyz(curve.Value(curve.FirstParameter())), xyz(curve.Value(curve.LastParameter()))])


def edge_segments(edge_map, deflection):
    """The segments of every edge of a map: (array (n, 2, 3) of segments, array (n,) of the index of the edge each belongs to,
    {index: length}, {index: the point in the middle of the edge}). A degenerated edge has none."""
    segments, labels, lengths, mids = [], [], {}, {}
    for i in range(1, edge_map.Extent() + 1):
        edge = TopoDS.Edge(edge_map.FindKey(i))
        if BRep_Tool.Degenerated_s(edge):
            continue
        p = discretize(edge, deflection)
        segments.append(np.stack([p[:-1], p[1:]], axis=1))
        labels.append(np.full(len(p) - 1, i, dtype=np.int64))
        lengths[i] = pe.mass(edge, False)
        curve = BRepAdaptor_Curve(edge)
        mids[i] = xyz(curve.Value((curve.FirstParameter() + curve.LastParameter()) / 2))
    if not segments:
        return np.zeros((0, 2, 3)), np.zeros(0, dtype=np.int64), lengths, mids
    return np.concatenate(segments), np.concatenate(labels), lengths, mids


def volume_of(shape):
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, props)
    return props.Mass()


def pair_counts(a, b):
    """{x: {y: how many j have a[j] == x and b[j] == y}} for two arrays of labels of one length."""
    out = {}
    if len(a):
        keys, counts = np.unique(np.stack([a, b]), axis=1, return_counts=True)
        for (x, y), c in zip(keys.T, counts):
            out.setdefault(int(x), {})[int(y)] = int(c)
    return out


def load_truth(path, move=None):
    """The true part: its shape (faces that lie on one surface merged, and moved by the transformation `move` if there is one),
    faces and edges described, the diagonal of its box, its volume, the mesh of reference (triangles and the true face of each)
    and the locator of its edges."""
    shape = unified(read_step(path))
    if move is not None:
        shape = BRepBuilderAPI_Transform(shape, move, True).Shape()
    diag = diagonal(shape)
    truth = describe(shape, diag)
    truth.update({"shape": shape, "diag": diag, "solids": count_of(shape, TopAbs_SOLID), "volume": volume_of(shape)})
    mesh_shape(shape, REFERENCE[0] * diag, REFERENCE[1])
    cells, labels = truth["mesh"] = triangles_of(shape, truth["maps"][1])
    truth["locator"] = Locator(cells, labels)
    truth["samples"] = sample_triangles(cells, labels, sample_counts(area_by_label(cells, labels), SAMPLES, 48), np.random.default_rng(1))
    seg, lab, lengths, _ = edge_segments(truth["maps"][0], 0.1 * LEN_TOL * diag)
    truth["edge_locator"], truth["edge_lengths"] = Locator(seg, lab), lengths
    return truth


def summary(distances):
    """The median, the 95th percentile and the largest of some distances, in mm."""
    return [round(float(np.median(distances)), 6), round(float(np.percentile(distances, 95)), 6), round(float(np.max(distances)), 6)]


def freeform_fidelity(truth, rfaces, rloc, rpoints, rown, d_true, stl):
    """How far each free-form face of the result (a B-spline surface, or a wall swept from a free-form curve) lies from the TRUE
    surface, against how far the input mesh lies from it over the same part of the part. The truth is the mesh of reference (the
    original, very finely meshed); the mesh is the STL, whose triangles touch the true surface at their corners and are off it
    between them by the sagitta. A face of the result that is nearer to the truth than the mesh is where it should be even if it
    leaves the mesh. Per face: the number of sample points on it, [median, 95th percentile, largest] distance of them from the
    truth (`to_true`), of the points of the STL that lie nearest to this face from the truth (`mesh_to_true`), and of the samples
    of the face from the STL (`to_mesh`). Points are drawn by area; nothing if there is no free-form face or no binary STL."""
    free = [r for r, s in rfaces.items() if s["kind"] == "freeform" and (rown == r).any()]
    if not free or stl is None:
        return []
    try:
        cells = read_binary_stl(stl)
    except (Refused, OSError):
        return []
    zero = np.zeros(len(cells), dtype=np.int32)
    points, _ = sample_triangles(cells, zero, {0: SAMPLES}, np.random.default_rng(5))
    owner = rloc.nearest(points)[0]
    from_truth = truth["locator"].nearest(points)[1]
    mesh = Locator(cells, zero)
    out = []
    for r in sorted(free):
        mine, near = rown == r, owner == r
        out.append({"face": r, "raw": rfaces[r]["raw"], "area": round(rfaces[r]["area"], 4), "n": int(mine.sum()), "n_mesh": int(near.sum()),
                    "to_true": summary(d_true[mine]), "mesh_to_true": summary(from_truth[near]) if near.any() else None,
                    "to_mesh": summary(mesh.nearest(rpoints[mine])[1])})
    return out


def compare_faces(truth, result, tol, stl=None):
    """The verdict on every true face. `result` is (shape, edge map, face map, faces_of) of the converted STEP; `stl` the mesh it was made
    from (for the free-form faces, see `freeform_fidelity`)."""
    shape, _, face_map, _ = result
    diag = truth["diag"]
    rfaces = {}
    for i in range(1, face_map.Extent() + 1):
        face = TopoDS.Face(face_map.FindKey(i))
        s = surface_of(face)
        s["area"], s["edges"] = area_of(face), pe.sub_shapes(face, TopAbs_EDGE).Extent()
        s["triangle"] = s["kind"] == "plane" and s["edges"] <= 3
        rfaces[i] = s
    mesh_shape(shape, REFERENCE[0] * diag, REFERENCE[1])
    rcells, rlab = triangles_of(shape, face_map)
    tpoints, town = truth["samples"]
    counts = sample_counts(area_by_label(rcells, rlab), SAMPLES, 1)
    counts.update({r: max(counts.get(r, 0), 64) for r, s in rfaces.items() if s["kind"] == "freeform"})  # a free-form face is judged by its points
    rpoints, rown = sample_triangles(rcells, rlab, counts, np.random.default_rng(2))
    rloc = Locator(rcells, rlab)
    on_result, d_true = rloc.nearest(tpoints)
    on_true, d_result = truth["locator"].nearest(rpoints)
    share, purity = pair_counts(town, on_result), pair_counts(rown, on_true)
    n_true, n_result = np.bincount(town, minlength=len(truth["faces"]) + 1), np.bincount(rown, minlength=face_map.Extent() + 1)
    homes = {}
    for r, row in purity.items():
        f, c = max(row.items(), key=lambda kv: kv[1])
        if c >= 0.5 * n_result[r]:
            homes.setdefault(f, []).append(r)
    records = []
    for t in truth["faces"]:
        i, n = t["index"], int(n_true[t["index"]]) if t["index"] < len(n_true) else 0
        rec = {"index": i, "kind": t["kind"], "raw": t["raw"], "class": t["class"], "area": t["area"], "concave": t["concave"],
               "edges": t["edges"], "radius": t["params"].get("r"), "extent_deg": round(math.degrees(t["extent"]), 1), "boundary": t["boundary"],
               "g1": t["g1"], "cut_by": t["cut_by"]}
        if n == 0:
            records.append(dict(rec, verdict="unsampled", k=0))
            continue
        entries = sorted(({"rid": r, "share": c / n, "kind": rfaces[r]["kind"], "area": rfaces[r]["area"], "triangle": rfaces[r]["triangle"]}
                          for r, c in share.get(i, {}).items()), key=lambda e: -e["share"])  # a face in hundreds of pieces has none with 1%
        mine = town == i
        far = bool(np.median(d_true[mine]) > 3 * tol)
        err, ok, dev = {}, False, None
        if entries:
            top = entries[0]
            on_top = d_true[mine & (on_result == top["rid"])]
            dev = float(np.percentile(on_top, 95)) if len(on_top) else None
            if top["kind"] == t["kind"]:
                err, ok = params_error(t, rfaces[top["rid"]], tol)
                ok = ok and dev is not None and dev <= tol
        pieces = homes.get(i, [])
        verdict, k = decide_face(t["kind"], t["area"], entries, ok, len(pieces), far)
        kinds = {}
        for r in pieces:
            kinds[rfaces[r]["kind"]] = kinds.get(rfaces[r]["kind"], 0) + 1
        rec.update({"verdict": verdict, "k": k, "dev95": dev, "err": {a: round(b, 6) for a, b in err.items()}, "pieces": kinds,
                    "top": None if not entries else {"kind": entries[0]["kind"], "share": round(entries[0]["share"], 3),
                                                     "inside": round(entries[0]["inside"], 3), "area_ratio": round(entries[0]["area"] / max(t["area"], 1e-300), 3)}})
        records.append(rec)
    return records, {"faces": face_map.Extent(), "triangles_loose": sum(1 for r in rfaces.values() if r["triangle"])}, freeform_fidelity(truth, rfaces, rloc, rpoints, rown, d_result, stl)


def compare_edges(truth, result, tol, wanted):
    """The verdict on each true edge in `wanted` (indices of the true edge map). `result` as in `compare_faces`."""
    _, edge_map, _, _ = result
    seg, lab, lengths, mids = edge_segments(edge_map, 0.1 * tol)
    locator = Locator(seg, lab)
    steps = 32  # sample points along an edge
    tedge_map = truth["maps"][0]
    points = []
    for i in wanted:
        curve = BRepAdaptor_Curve(TopoDS.Edge(tedge_map.FindKey(i)))
        a, b = curve.FirstParameter(), curve.LastParameter()
        points += [xyz(curve.Value(a + (b - a) * (j + 0.5) / steps)) for j in range(steps)]
    nearest, dist = locator.nearest(np.array(points).reshape(-1, 3)) if points else (np.zeros(0, dtype=np.int64), np.zeros(0))
    where, d_home = truth["edge_locator"].nearest(np.array([mids[i] for i in sorted(mids)]).reshape(-1, 3)) if mids else (np.zeros(0), np.zeros(0))
    homes = {}
    for label, d in zip(where, d_home):
        if d <= tol:
            homes[int(label)] = homes.get(int(label), 0) + 1
    out = {}
    for n, i in enumerate(wanted):
        sl = slice(n * steps, (n + 1) * steps)
        verdict, k = decide_edge(dist[sl], nearest[sl], lengths, truth["edge_lengths"][i], tol, homes.get(i, 0))
        close = [int(e) for e, d in zip(nearest[sl], dist[sl]) if d <= tol]
        best = max(set(close), key=close.count) if close else None
        kinds = {}
        for e in set(close):
            kind = pe.edge_kind(BRepAdaptor_Curve(TopoDS.Edge(edge_map.FindKey(e))))
            kinds[kind] = kinds.get(kind, 0) + 1
        out[i] = {"verdict": verdict, "k": k, "result_edge": best, "result_kinds": kinds}
    return out


def chamfer_tests(shape, maps, index, timeout):
    """A chamfer of each size on one edge of a shape, in a child process each: {size: {ok, chain_mm, reason}}. A chamfer
    that works takes the chain of tangent edges with the edge: `chain_mm` is how long it is."""
    edge_map, face_map, faces_of = maps
    edge = TopoDS.Edge(edge_map.FindKey(index))
    out = {}
    for size in SIZES:
        a = pe.isolated(lambda: pe.attempt(shape, edge, "chamfer", size), timeout)
        chain = pe.isolated(lambda: pe.chain_of(shape, edge, size, edge_map, face_map, faces_of), timeout) if a.get("ok") else {}
        out["%g" % size] = {"ok": bool(a.get("ok")), "reason": a.get("reason"), "chain_mm": chain.get("chain_mm")}
    return out


def retention(true_tests, result_tests):
    """What became of one chamfer: `kept` (works on the result as far along as on the true part), `partial` (works, but on a
    shorter chain), `failed` (works on the true part, not on the result), `timeout` (the same, but the kernel did not answer in
    time), `gained` (only the result takes it), `neither`."""
    t, r = true_tests["ok"], result_tests["ok"]
    if t and r:
        return "kept" if (result_tests["chain_mm"] or 0) >= 0.95 * (true_tests["chain_mm"] or 0) else "partial"
    if t and str(result_tests.get("reason")).startswith("timeout"):
        return "timeout"  # too slow to be a chamfer anyone waits for, which is not the same as one the kernel refuses
    return "failed" if t else "gained" if r else "neither"


# ---------------------------------------------------------------- the mesh of the database on its STEP part

def read_binary_stl(path):
    """The triangles of a binary STL as an array (n, 3, 3). An ASCII file, or one whose size is not that of its count, is refused."""
    with open(path, "rb") as f:
        data = f.read()
    n = struct.unpack("<I", data[80:84])[0] if len(data) >= 84 else -1
    if n < 0 or 84 + 50 * n != len(data):
        raise Refused("%s is not a binary STL" % path)
    record = np.dtype([("normal", "<f4", 3), ("corners", "<f4", (3, 3)), ("attribute", "<u2")])
    return np.frombuffer(data, dtype=record, count=n, offset=84)["corners"].astype(np.float64)


def principal_axes(cells):
    """The centre of the surface of a mesh (of its triangles, an array (n, 3, 3)) and its principal axes (the columns of a proper
    rotation), from the exact first and second moments of the triangles: sampled points would move the centre by a tenth of a
    millimetre or more, and the iterative closest points that follow cannot undo that quickly."""
    a, b, c = cells[:, 0], cells[:, 1], cells[:, 2]
    area = 0.5 * np.linalg.norm(np.cross(b - a, c - a), axis=1)
    total = area.sum()
    centre = (area[:, None] * (a + b + c) / 3).sum(0) / total
    s = a + b + c
    second = (area / 12.0)[:, None, None] * (a[:, :, None] * a[:, None, :] + b[:, :, None] * b[:, None, :] + c[:, :, None] * c[:, None, :] + s[:, :, None] * s[:, None, :])
    spread = second.sum(0) / total - np.outer(centre, centre)
    axes = np.linalg.eigh(spread)[1][:, ::-1]
    if np.linalg.det(axes) < 0:
        axes[:, 2] = -axes[:, 2]
    return centre, axes


def cube_rotations():
    """The 24 rotations that turn the axes of a cube into themselves (the principal axes of a part have no sign and, when two
    spreads are alike, no order)."""
    found = []
    for perm in itertools.permutations(range(3)):
        for signs in itertools.product((1, -1), repeat=3):
            m = np.zeros((3, 3))
            for i in range(3):
                m[i, perm[i]] = signs[i]
            if np.linalg.det(m) > 0:
                found.append(m)
    return found


def fit_rigid(points, locator, rotation, shift, rounds=25):
    """The rigid motion that puts `points` on the mesh of `locator` (iterative closest points, the 80% nearest at each step, so
    that what the two files do not share does not pull): (rotation, shift, RMS of the nearest 90%, 99th percentile, mean of all)."""
    for _ in range(rounds):
        near, d = locator.closest(points @ rotation.T + shift)
        keep = d <= np.quantile(d, 0.8)
        a, b = points[keep].mean(0), near[keep].mean(0)
        u, _, vt = np.linalg.svd((points[keep] - a).T @ (near[keep] - b))
        rotation = vt.T @ np.diag([1.0, 1.0, np.linalg.det(vt.T @ u.T)]) @ u.T
        shift = b - rotation @ a
    d = locator.closest(points @ rotation.T + shift)[1]
    return rotation, shift, float(np.sqrt(np.mean(d[d <= np.quantile(d, 0.9)] ** 2))), float(np.percentile(d, 99)), float(np.mean(d))


def register(triangles, truth, count=3000):
    """Where an STL lies on a true part: the rigid motion (rotation, shift) that takes the STL onto the part, found from the
    principal axes (24 turns tried, the best eight refined) and iterative closest points, with its RMS (of the nearest 90%) and
    99th percentile distance. A part that is nearly its own mirror image or half-turn fits in more than one way; the way that
    leaves the smallest mean distance over ALL the points is the one (a small feature that only one way matches shows there,
    where the RMS of the nearest points would not see it). The success is the caller's to judge (a fraction of the diagonal)."""
    points, _ = sample_triangles(triangles, np.zeros(len(triangles), dtype=np.int32), {0: count}, np.random.default_rng(3))
    centre, axes = principal_axes(triangles)
    target, target_axes = principal_axes(truth["mesh"][0])
    tries = []
    for m in cube_rotations():
        rotation = target_axes @ m @ axes.T
        shift = target - rotation @ centre
        tries.append((float(np.mean(truth["locator"].closest(points[:1000] @ rotation.T + shift)[1])), rotation, shift))
    tries.sort(key=lambda t: t[0])
    best = min((fit_rigid(points, truth["locator"], r, t) for _, r, t in tries[:8]), key=lambda fit: fit[4])
    return best[:4]


def trsf_of(rotation, shift):
    """The OpenCASCADE transformation of x -> rotation x + shift."""
    t = gp_Trsf()
    t.SetValues(*[float(v) for row, d in zip(rotation, shift) for v in (*row, d)])
    return t


# ---------------------------------------------------------------- running the parts

def convert(binary, stl, step, mode, timeout):
    """`solidify convert` of an STL (with `--nurbs` for a mode whose name begins with `nurbs`, `--blends` for `blends`), at the lowest priority: {seconds, exit, faces, log}."""
    flags = ["--blends"] if mode.startswith("blends") else ["--nurbs"] if mode.startswith("nurbs") else []
    command = ["nice", "-n", "19", binary, "convert", stl, "-o", step, "--overwrite"] + flags
    start = time.time()
    try:
        done = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, universal_newlines=True, timeout=timeout)
        text, code = done.stdout, done.returncode
    except subprocess.TimeoutExpired:
        text, code = "timeout after %g s" % timeout, -1
    found = re.search(r"(\d+) solid\(s\), (\d+) faces", text)
    return {"seconds": round(time.time() - start, 2), "exit": code, "faces": int(found.group(2)) if found else None,
            "log": text.strip().splitlines()[-3:]}


def edges_to_try(truth):
    """The true edges worth comparing and chamfering: straight or circular, between two faces that bend MIN_BEND degrees or more,
    at least MIN_LENGTH long. {index: {kind, length, bend, classes}}."""
    faces = truth["faces"]
    found = {}
    for kind in ("line", "circle"):
        for i in truth["pool"][kind]:
            bend, length = truth["bends"].get(i), truth["edge_lengths"].get(i, 0.0)
            if bend is None or bend < MIN_BEND or length < MIN_LENGTH:
                continue
            ours = sorted(faces[f - 1]["class"] for f in truth["maps"][2][i])
            found[i] = {"kind": kind, "length": round(length, 3), "bend": round(bend, 1), "classes": "|".join(ours)}
    return found


def edge_key(truth, i):
    """What names an edge from one run to the next: its kind and its middle point."""
    curve = BRepAdaptor_Curve(TopoDS.Edge(truth["maps"][0].FindKey(i)))
    m = curve.Value((curve.FirstParameter() + curve.LastParameter()) / 2)
    return "%s@%.3f,%.3f,%.3f" % (pe.edge_kind(curve), m.X(), m.Y(), m.Z())


def pick_edges(truth, per_kind):
    """The edges to compare (all those that `edges_to_try` gives) and the few of each kind to chamfer, drawn the same way every time."""
    wanted = edges_to_try(truth)
    chosen = []
    for kind in ("line", "circle"):
        pool = sorted(i for i, e in wanted.items() if e["kind"] == kind)
        random.Random(1).shuffle(pool)
        chosen += pool[:per_kind]
    return wanted, chosen


def make_case(part, quality, mode, truth, stl, work, args, tri, say, extra=None):
    """One case: the STL is converted (unless the result is there already), compared with the truth, and the JSON written."""
    diag, tol = truth["diag"], LEN_TOL * truth["diag"]
    wanted, chosen = pick_edges(truth, args.chamfer)
    cache_path = os.path.join(work, "true.json")
    cache = {}
    if os.path.exists(cache_path):
        with open(cache_path) as f:
            cache = json.load(f)
    for i in chosen:  # the chamfers of the true part: the same for every case of a part, kept
        if edge_key(truth, i) not in cache:
            cache[edge_key(truth, i)] = chamfer_tests(truth["shape"], truth["maps"], i, args.attempt_timeout)
    with open(cache_path, "w") as f:
        json.dump(cache, f)
    step = os.path.join(work, "%s-%s.step" % (quality, mode))
    triangles = (os.path.getsize(stl) - 84) // 50
    big = triangles > args.max_triangles  # a result of millions of faces would need gigabytes on a shared machine
    binary = getattr(args, "mode_bin", {}).get(mode, args.bin)  # a mode may be made by another build of the converter
    conv = {"exit": 0, "skipped": True} if big else convert(binary, stl, step, mode, args.timeout) if args.force or not os.path.exists(step) else {"reused": True, "exit": 0}
    case = dict({"format": "solidify-truth-case", "version": 1, "part": part["id"], "cad": part.get("cad", "unknown"), "quality": quality, "mode": mode, "binary": binary, "diagonal": round(diag, 3),
                 "tolerance_mm": round(tol, 5), "deflection": QUALITIES.get(quality), "stl_triangles": triangles, "convert": conv}, **(extra or {}))
    if big:
        case["error"] = "not run: %d triangles, over the %d of --max-triangles" % (triangles, args.max_triangles)
    elif conv["exit"] != 0 or not os.path.exists(step):
        case["error"] = "the conversion failed: %s" % " | ".join(conv.get("log", []))
    else:
        try:
            case.update(compare_case(truth, step, tol, wanted, chosen, cache, tri, args, stl))
        except Exception as e:  # a case that cannot be compared is a row of the report, not the end of the run
            case["error"] = "%s: %s" % (type(e).__name__, e)
    with open(os.path.join(work, "%s-%s.json" % (quality, mode)), "w") as f:
        json.dump(case, f, separators=(",", ":"))
    say("  %s %s: %s" % (quality, mode, case.get("error") or "%d faces: %s" % (conv.get("faces") or case["result"]["faces"], summary_line(case))))


def run_part(part, args, say=print):
    """Makes every case (quality, mode) of a part (`id`, the STEP file `path`, the mesh `mesh` that goes with it or None) that has no
    JSON in the work folder yet. The quality `repo` is the mesh that the database holds for the part, put on the part first."""
    work = os.path.join(args.work, part["id"].replace("/", "__"))
    os.makedirs(work, exist_ok=True)
    path, repo_stl = part["path"], part.get("mesh")
    has_mesh = bool(repo_stl) and repo_stl.lower().endswith(".stl") and os.path.exists(repo_stl)  # shortcut: only a binary STL is read, no 3MF, OBJ or PLY yet
    todo = {(q, m) for q in args.qualities for m in args.modes if (q != "repo" or has_mesh)
            and (args.force or not os.path.exists(os.path.join(work, "%s-%s.json" % (q, m))))}
    if not todo:
        return
    truth = load_truth(path)
    part = dict(part, cad=cad_program(path))
    say("%s: %d faces, diagonal %.1f" % (part["id"], len(truth["faces"]), truth["diag"]))
    for q in args.qualities:
        modes = [m for m in args.modes if (q, m) in todo]
        if not modes:
            continue
        if q == "repo":
            rotation, shift, rms, p99 = register(read_binary_stl(repo_stl), truth)
            extra = {"registration": {"rms": rms, "p99": p99, "rms_over_diagonal": rms / truth["diag"]}}
            if rms > FIT * truth["diag"]:
                for mode in modes:
                    with open(os.path.join(work, "repo-%s.json" % mode), "w") as f:
                        json.dump(dict(extra, format="solidify-truth-case", version=1, part=part["id"], quality=q, mode=mode,
                                       error="the mesh is not on the part: RMS %.4g mm is %.1e of the diagonal" % (rms, rms / truth["diag"])), f)
                    say("  repo %s: the mesh does not fit the part (RMS %.1e of the diagonal)" % (mode, rms / truth["diag"]))
                continue
            moved = load_truth(path, trsf_of(rotation.T, -rotation.T @ shift))  # the part in the frame of the STL
            for mode in modes:
                make_case(part, q, mode, moved, repo_stl, work, args, {}, say, extra)
            continue
        linear, angular = QUALITIES[q]
        mesh_shape(truth["shape"], linear * truth["diag"], angular)
        tri = triangle_counts(truth["maps"][1])
        stl = os.path.join(work, q + ".stl")
        write_stl(truth["shape"], stl)
        for mode in modes:
            make_case(part, q, mode, truth, stl, work, args, tri, say)


def compare_case(truth, step, tol, wanted, chosen, cache, tri, args, stl=None):
    """The comparison of one result STEP with the truth: global checks, a verdict on every face and edge, the chamfers."""
    shape, edge_map, face_map, faces_of = pe.load(step)
    result = (shape, edge_map, face_map, faces_of)
    faces, info, freeform = compare_faces(truth, result, tol, stl)
    for rec in faces:
        rec["tri"] = tri.get(rec["index"])  # the triangles of the mesh on the face: none known for a mesh that is not ours
    verdicts = compare_edges(truth, result, tol, sorted(wanted))
    edges = [dict(wanted[i], edge=i, **verdicts[i]) for i in sorted(wanted)]
    out = {"result": dict(info, valid=bool(BRepCheck_Analyzer(shape).IsValid()), volume_ratio=round(volume_of(shape) / truth["volume"], 6)),
           "faces": faces, "edges": edges}
    if freeform:
        out["freeform"] = freeform
    if chosen:
        out["chamfer"] = []
        for i in chosen:
            ours = cache[edge_key(truth, i)]
            best = verdicts[i]["result_edge"]
            theirs = chamfer_tests(shape, (edge_map, face_map, faces_of), best, args.attempt_timeout) if best is not None else None
            beside = [pe.face_info(TopoDS.Face(face_map.FindKey(f))) for f in sorted(faces_of.get(best, ()))] if best is not None else []  # what the kernel had to work with
            out["chamfer"].append({"edge": i, "kind": wanted[i]["kind"], "length": wanted[i]["length"], "edge_verdict": verdicts[i]["verdict"], "result_faces": beside,
                                   "sizes": {s: {"true": ours[s], "result": theirs and theirs[s],
                                                 "status": retention(ours[s], theirs[s]) if theirs else ("failed" if ours[s]["ok"] else "neither")}
                                             for s in ours}})
    return out


def summary_line(case):
    c = {}
    for f in case["faces"]:
        c[f["verdict"]] = c.get(f["verdict"], 0) + 1
    e = {}
    for x in case["edges"]:
        e[x["verdict"]] = e.get(x["verdict"], 0) + 1
    return "faces %s | edges %s" % (" ".join("%s %d" % kv for kv in sorted(c.items())), " ".join("%s %d" % kv for kv in sorted(e.items())))


# ---------------------------------------------------------------- the report

ORDER = list(QUALITIES)
COLUMNS = ORDER + ["repo"]  # the qualities, then the mesh that the database holds
BINS = (("<=2", 0, 2), ("3-8", 3, 8), ("9-24", 9, 24), ("25-80", 25, 80), (">80", 81, 10 ** 12))  # triangles of the mesh on one face


def load_cases(work):
    cases = []
    for part in sorted(os.listdir(work)):
        folder = os.path.join(work, part)
        for name in sorted(os.listdir(folder)) if os.path.isdir(folder) else []:
            if name.endswith(".json") and name != "true.json":
                with open(os.path.join(folder, name)) as f:
                    cases.append(json.load(f))
    return cases


def face_class(f):
    """The class of a face in the tables: a hole wall or a peg whose border has a spline (another curved surface cuts it: a blend, a
    cone, a sphere) is `hole-cut` or `peg-cut`, which is another problem than a hole between two planes (or cut by one slanted
    plane: its border has an ellipse, `boundary` is `conic`)."""
    return f["class"] + "-cut" if f["class"] in ("hole", "peg") and f.get("boundary") == "spline" else f["class"]


def cut_by_kinds(classes):
    """What lies across the spline edges of a face, by the kind of surface (the classes of the neighbours, as `describe` gives them)."""
    kind = {"chamfer": "plane", "plane": "plane", "hole": "cylinder", "peg": "cylinder", "cyl-part": "cylinder", "fillet-cyl": "cylinder", "cone-in": "cone",
            "cone-out": "cone", "fillet-torus": "torus", "torus": "torus", "fillet-sphere": "sphere", "sphere": "sphere", "rim-round": "torus-like blend",
            "foot-round": "torus-like blend", "fillet-free": "free-form", "freeform": "free-form"}
    return "+".join(sorted({kind.get(c, c) for c in classes}))


def tally_faces(cases, key):
    """{mode: {quality: {group: {n, area, area_recovered, verdicts}}}} with the group of a face given by `key(face)` (None: left out)."""
    out = {}
    for c in cases:
        for f in c.get("faces", ()):
            group = key(f)
            if group is None or f["verdict"] == "unsampled":
                continue
            cell = out.setdefault(c["mode"], {}).setdefault(c["quality"], {}).setdefault(group, {"n": 0, "area": 0.0, "area_recovered": 0.0, "verdicts": {}, "parts": []})
            cell["n"] += 1
            if c["part"] not in cell["parts"]:
                cell["parts"].append(c["part"])  # how many parts the faces come from: a few parts can hold most of a group
            cell["area"] += f["area"]
            cell["area_recovered"] += f["area"] * (f["verdict"] == "recovered")
            cell["verdicts"][f["verdict"]] = cell["verdicts"].get(f["verdict"], 0) + 1
    return out


def tally_edges(cases):
    """{mode: {quality: {kind: {n, verdicts, chain_k: [k of every chain]}}}}."""
    out = {}
    for c in cases:
        for e in c.get("edges", ()):
            cell = out.setdefault(c["mode"], {}).setdefault(c["quality"], {}).setdefault(e["kind"], {"n": 0, "verdicts": {}, "chain_k": []})
            cell["n"] += 1
            cell["verdicts"][e["verdict"]] = cell["verdicts"].get(e["verdict"], 0) + 1
            if e["verdict"] == "chain":
                cell["chain_k"].append(e["k"])
    return out


def tally_retention(cases):
    """{mode: {quality: {kind: {size: {status: n}}}}}."""
    out = {}
    for c in cases:
        for e in c.get("chamfer", ()):
            for size, r in e["sizes"].items():
                cell = out.setdefault(c["mode"], {}).setdefault(c["quality"], {}).setdefault(e["kind"], {}).setdefault(size, {})
                cell[r["status"]] = cell.get(r["status"], 0) + 1
    return out


def tally_retention_by_class(cases):
    """{mode: {quality: {size: {edge classes: {status: n}}}}}: what became of the chamfers, by the two classes of faces of the true edge."""
    out = {}
    for c in cases:
        classes = {e["edge"]: e["classes"] for e in c.get("edges", ())}
        for e in c.get("chamfer", ()):
            for size, r in e["sizes"].items():
                cell = out.setdefault(c["mode"], {}).setdefault(c["quality"], {}).setdefault(size, {}).setdefault(classes.get(e["edge"], "?"), {})
                cell[r["status"]] = cell.get(r["status"], 0) + 1
    return out


def render_retention_by_class(tally, modes, size="0.2"):
    lines = []
    for mode in modes:
        lines.append("== chamfers of %s mm by the classes of the two true faces of the edge, mode %s: kept / partial / failed / timeout, of those that work on the true part" % (size, mode))
        rows = {}
        for q in ORDER:
            for classes, st in tally.get(mode, {}).get(q, {}).get(size, {}).items():
                tried = st.get("kept", 0) + st.get("partial", 0) + st.get("failed", 0) + st.get("timeout", 0)
                if tried:
                    rows.setdefault(classes, {})[q] = "%d/%d/%d/%d" % (st.get("kept", 0), st.get("partial", 0), st.get("failed", 0), st.get("timeout", 0))
        for classes, cells in sorted(rows.items()):
            lines.append("%-28s %s" % (classes, "   ".join("%s %s" % (q, cells.get(q, "-")) for q in ORDER)))
    return lines


def tally_freeform(cases):
    """{mode: {quality: {raw type: {faces, to_true: [per-face medians], max_to_true, mesh: [per-face medians], ratios: [median over median], closer: n, to_mesh: [medians], max_to_mesh}}}}."""
    out = {}
    for c in cases:
        for f in c.get("freeform", ()):
            cell = out.setdefault(c["mode"], {}).setdefault(c["quality"], {}).setdefault(f["raw"], {"faces": 0, "to_true": [], "max_to_true": 0.0, "mesh": [], "max_mesh": 0.0, "ratios": [],
                                                                                              "ratio_max": [], "closer": 0, "to_mesh": [], "max_to_mesh": 0.0, "area": 0.0})
            cell["faces"] += 1
            cell["area"] += f["area"]
            cell["to_true"].append(f["to_true"][0])
            cell["max_to_true"] = max(cell["max_to_true"], f["to_true"][2])
            cell["to_mesh"].append(f["to_mesh"][0])
            cell["max_to_mesh"] = max(cell["max_to_mesh"], f["to_mesh"][2])
            m = f["mesh_to_true"]
            if m and m[0] > 0 and m[2] > 0:  # a face where the mesh is on the surface (a plane) has no sagitta to compare with
                cell["mesh"].append(m[0])
                cell["max_mesh"] = max(cell["max_mesh"], m[2])
                cell["ratios"].append(f["to_true"][0] / m[0])
                cell["ratio_max"].append(f["to_true"][2] / m[2])
                cell["closer"] += f["to_true"][0] < m[0]
    return out


def render_freeform(tally, modes):
    lines = []
    for mode in modes:
        rows = [(q, raw, cell) for q in ORDER for raw, cell in sorted(tally.get(mode, {}).get(q, {}).items())]
        if not rows:
            continue
        lines.append("== free-form faces of the result, mode %s: their distance from the TRUE surface (the original meshed very finely), against that of the input mesh over the same part" % mode)
        lines.append("%-7s %-22s %6s %9s %9s %9s %9s %9s %9s %10s %9s" % ("quality", "kind of face", "faces", "to true", "to true", "mesh to", "mesh to", "median of", "closer", "to the", "to the"))
        lines.append("%-7s %-22s %6s %9s %9s %9s %9s %9s %9s %10s %9s" % ("", "", "", "median", "largest", "true med", "true max", "ratios", "than mesh", "mesh med", "mesh max"))
        for q, raw, c in rows:
            lines.append("%-7s %-22s %6d %9.4f %9.4f %9s %9s %9s %9s %10.4f %9.4f" % (
                q, raw, c["faces"], float(np.median(c["to_true"])), c["max_to_true"], "%.4f" % np.median(c["mesh"]) if c["mesh"] else "-", "%.4f" % c["max_mesh"] if c["mesh"] else "-",
                "%.2f" % np.median(c["ratios"]) if c["ratios"] else "-", "%d/%d" % (c["closer"], len(c["ratios"])) if c["ratios"] else "-",
                float(np.median(c["to_mesh"])), c["max_to_mesh"]))
    return lines


def tally_parts(cases):
    """{part: {mode: {quality: {faces, recovered, edges, unique, kept, chamfers}}}}."""
    out = {}
    for c in cases:
        row = out.setdefault(c["part"], {}).setdefault(c["mode"], {})[c["quality"]] = {"error": c.get("error")}
        if "faces" in c:
            row.update({"faces": len(c["faces"]), "recovered": sum(f["verdict"] == "recovered" for f in c["faces"]),
                        "edges": len(c["edges"]), "unique": sum(e["verdict"] in ("unique", "merged") for e in c["edges"]),
                        "chamfers": sum(len(e["sizes"]) for e in c.get("chamfer", ())),
                        "kept": sum(r["status"] == "kept" for e in c.get("chamfer", ()) for r in e["sizes"].values()),
                        "result_faces": c["result"]["faces"], "seconds": c["convert"].get("seconds"), "valid": c["result"]["valid"]})
    return out


def pct(a, b):
    return "%3d%%" % round(100.0 * a / b) if b else "   -"


def render_faces(title, tally, modes):
    lines = []
    for mode in modes:
        lines.append("== %s, mode %s" % (title, mode))
        lines.append("%-14s %-7s %6s %5s %5s %6s %6s %6s %6s %6s %6s %7s %7s" % ("group", "quality", "faces", "parts", "recov", "params", "wrongT", "split=", "split~", "tris", "merged", "missing", "area%"))
        for group in sorted({g for q in tally.get(mode, {}).values() for g in q}):
            for q in COLUMNS:
                cell = tally.get(mode, {}).get(q, {}).get(group)
                if cell:
                    v = cell["verdicts"]
                    lines.append("%-14s %-7s %6d %5d %5s %6s %6s %6s %6s %6s %6s %7s %7s" % ((group, q, cell["n"], len(cell["parts"]), pct(v.get("recovered", 0), cell["n"]), pct(v.get("params", 0), cell["n"]),
                                 pct(v.get("wrong_type", 0), cell["n"]), pct(v.get("split_same", 0), cell["n"]), pct(v.get("split_other", 0), cell["n"]),
                                 pct(v.get("triangles", 0), cell["n"]), pct(v.get("merged", 0), cell["n"]), pct(v.get("missing", 0), cell["n"]),
                                 pct(cell["area_recovered"], cell["area"]))))
    return lines


def render_edges(edges, retention_, modes):
    lines = []
    for mode in modes:
        lines.append("== edges and chamfers, mode %s" % mode)
        lines.append("%-7s %-7s %6s %7s %6s %7s %8s %7s %6s | %s" % ("kind", "quality", "edges", "unique", "chain", "merged", "partial", "absent", "k~", "chamfer kept (1 mm / 0.2 mm), +partial, failed, timeout"))
        for kind in ("line", "circle"):
            for q in COLUMNS:
                cell = edges.get(mode, {}).get(q, {}).get(kind)
                if not cell:
                    continue
                v, ks = cell["verdicts"], sorted(cell["chain_k"])
                ret = []
                for size in ("1", "0.2"):
                    r = retention_.get(mode, {}).get(q, {}).get(kind, {}).get(size, {})
                    tried = r.get("kept", 0) + r.get("partial", 0) + r.get("failed", 0) + r.get("timeout", 0)
                    ret.append("%s of %d (+%dp %df %dt)" % (pct(r.get("kept", 0), tried).strip(), tried, r.get("partial", 0), r.get("failed", 0), r.get("timeout", 0)))
                lines.append("%-7s %-7s %6d %7s %6s %7s %8s %7s %6s | %s" % (kind, q, cell["n"], pct(v.get("unique", 0), cell["n"]), pct(v.get("chain", 0), cell["n"]),
                             pct(v.get("merged", 0), cell["n"]), pct(v.get("partial", 0), cell["n"]), pct(v.get("absent", 0), cell["n"]),
                             ks[len(ks) // 2] if ks else "-", " / ".join(ret)))
    return lines


def failure_map(cases, key):
    """Where a true face or edge goes wrong, told by the quality of the mesh: {mode: {group: {n, ok, info, defect, never}}}.
    `ok`: right at every quality that was run; `info`: right with the finest mesh but not with a coarser one (the mesh does not
    tell enough: a limit of the information); `defect`: not right with the finest mesh either (the program fails with all the
    information the part can give). Faces and edges are recognised from one quality to the next by their index in the part.
    `key(case, row, kind)` names the group of a row of faces or edges (None: left out); a face is right when it is recovered, an
    edge when it is unique or merged (one edge of the result that is longer than the true one: a circle that the CAD file cuts
    in two is one circle in the result, which is the better answer)."""
    seen = {}
    for c in (c for c in cases if c["quality"] in ORDER):
        for kind, rows, good in (("face", c.get("faces", ()), ("recovered",)), ("edge", c.get("edges", ()), ("unique", "merged"))):
            for r in rows:
                group = key(c, r, kind)
                if group is not None and r["verdict"] != "unsampled":
                    seen.setdefault((c["mode"], c["part"], kind, r.get("index", r.get("edge"))), {"group": group, "q": {}})["q"][c["quality"]] = r["verdict"] in good
    out = {}
    for (mode, _, _, _), item in seen.items():
        q = item["q"]
        fine = ORDER[-1] in q
        cell = out.setdefault(mode, {}).setdefault(item["group"], {"n": 0, "ok": 0, "info": 0, "defect": 0, "no_fine": 0})
        cell["n"] += 1
        if not fine:
            cell["no_fine"] += 1
        elif all(q.values()):
            cell["ok"] += 1
        elif q[ORDER[-1]]:
            cell["info"] += 1
        else:
            cell["defect"] += 1
    return out


def render_failure_map(fmap, modes, title="where it goes wrong"):
    lines = []
    for mode in modes:
        lines.append("== %s (right = recovered face, unique or merged edge), mode %s: ok at all qualities | info limit (right with the finest mesh, not with a coarser) | defect (wrong with the finest)" % (title, mode))
        lines.append("%-22s %6s %6s %6s %6s" % ("group", "n", "ok", "info", "defect"))
        for group, c in sorted(fmap.get(mode, {}).items()):
            n = c["n"] - c["no_fine"]
            lines.append("%-22s %6d %6s %6s %6s" % (group, n, pct(c["ok"], n), pct(c["info"], n), pct(c["defect"], n)))
    return lines


def worst_faces(cases, quality, mode, limit):
    """The largest faces that are not recovered at one quality, each with what is needed to redo the case."""
    rows = []
    for c in cases:
        if c["quality"] == quality and c["mode"] == mode:
            for f in c.get("faces", ()):
                if f["verdict"] not in ("recovered", "unsampled"):
                    rows.append({"part": c["part"], "quality": quality, "mode": mode, "face": f["index"], "kind": f["kind"], "class": face_class(f), "area": round(f["area"], 3),
                                 "radius": f["radius"], "tri": f["tri"], "verdict": f["verdict"], "k": f["k"], "pieces": f["pieces"], "dev95": f["dev95"],
                                 "redo": "venv/bin/python scripts/truth_bench.py run --parts %s --qualities %s --modes %s --force" % (c["part"], quality, mode)})
    return sorted(rows, key=lambda r: -r["area"])[:limit]


def render_brief(cases, modes):
    """The short table: faces recovered by kind, edges that are one edge and chamfers kept, each at coarse / medium / fine."""
    lines = []
    for mode in modes:
        kinds, edges, ret = tally_faces(cases, lambda f: f["kind"]).get(mode, {}), tally_edges(cases).get(mode, {}), tally_retention(cases).get(mode, {})
        lines.append("== brief, mode %s (the parts that are in the work folder; coarse / medium / fine)" % mode)
        for kind in sorted({k for q in kinds.values() for k in q}):
            cells = [kinds.get(q, {}).get(kind) for q in ORDER]
            lines.append("faces %-9s %5s of them: recovered %s | triangles only %s | split %s | merged %s" % (
                kind, "/".join(str(c["n"]) if c else "-" for c in cells),
                "/".join(pct(c["verdicts"].get("recovered", 0), c["n"]).strip() if c else "-" for c in cells),
                "/".join(pct(c["verdicts"].get("triangles", 0), c["n"]).strip() if c else "-" for c in cells),
                "/".join(pct(c["verdicts"].get("split_same", 0) + c["verdicts"].get("split_other", 0), c["n"]).strip() if c else "-" for c in cells),
                "/".join(pct(c["verdicts"].get("merged", 0), c["n"]).strip() if c else "-" for c in cells)))
        for kind in ("line", "circle"):
            cells = [edges.get(q, {}).get(kind) for q in ORDER]
            lines.append("edges %-9s %5s of them: one edge %s | a chain %s" % (
                kind, "/".join(str(c["n"]) if c else "-" for c in cells),
                "/".join(pct(c["verdicts"].get("unique", 0) + c["verdicts"].get("merged", 0), c["n"]).strip() if c else "-" for c in cells),
                "/".join(pct(c["verdicts"].get("chain", 0), c["n"]).strip() if c else "-" for c in cells)))
        for size in ("1", "0.2"):
            for kind in ("line", "circle"):
                parts = []
                for q in ORDER:
                    r = ret.get(q, {}).get(kind, {}).get(size, {})
                    tried = r.get("kept", 0) + r.get("partial", 0) + r.get("failed", 0) + r.get("timeout", 0)
                    parts.append("%s of %d" % (pct(r.get("kept", 0), tried).strip(), tried) if tried else "-")
                lines.append("chamfer %s mm on a %-6s kept where it works on the true part: %s" % (size, kind, " / ".join(parts)))
    return lines


def cad_program(path):
    """The program that wrote a STEP file, without the version, from the head of the file ("unknown" when the header names none)."""
    with open(path, "rb") as f:
        head = f.read(8192).decode("latin-1")
    for key, family in (("Autodesk Translation Framework", "Autodesk Fusion"), ("SolidWorks", "SolidWorks"), ("Autodesk Inventor", "Autodesk Inventor"),
                        ("Autodesk Fusion", "Autodesk Fusion"), ("ST-DEVELOPER", "ST-DEVELOPER"), ("Pro/ENGINEER", "Pro/ENGINEER"),
                        ("CATIA", "CATIA"), ("Solid Edge", "Solid Edge")):
        if key in head:
            return family
    return "unknown"


def report(work, json_path, worst, say=print, brief=False):
    cases = load_cases(work)
    modes = sorted({c["mode"] for c in cases})
    for c in cases:  # the program that wrote the STEP of the part is a property of each of its faces, for the table by program
        for f in c.get("faces", ()):
            f["cad"] = c.get("cad", "unknown")
    if brief:
        for line in render_brief(cases, modes):
            say(line)
        return
    by_kind, by_class = tally_faces(cases, lambda f: f["kind"]), tally_faces(cases, face_class)
    by_size = tally_faces(cases, lambda f: ("curved " + next(n for n, lo, hi in BINS if lo <= f["tri"] <= hi)) if f["kind"] != "plane" and f.get("tri") is not None else None)
    edges, ret = tally_edges(cases), tally_retention(cases)
    parts = tally_parts(cases)
    lines = ["%d cases (%d parts), %d with an error" % (len(cases), len(parts), sum(1 for c in cases if "error" in c))]
    fmap = failure_map(cases, lambda c, r, kind: ("face " + face_class(r)) if kind == "face" else ("edge %s (%s)" % (r["kind"], r["classes"])))
    bmap = failure_map(cases, lambda c, r, kind: ("%s, %s" % ("tangent to a neighbour" if r["g1"] else "no tangent neighbour", {"plain": "only line and circle edges", "conic": "an ellipse edge (a slanted cut)", "spline": "a spline edge (cut by a curved surface)"}[r["boundary"]]))
                       if kind == "face" and r["kind"] not in ("plane",) else None)
    by_cad = tally_faces(cases, lambda f: f["cad"])
    lines += render_faces("faces by kind", by_kind, modes) + render_faces("faces by class", by_class, modes) + render_failure_map(fmap, modes)
    lines += render_faces("faces by the program that wrote the STEP file", by_cad, modes)
    lines += render_failure_map(bmap, modes, "curved faces by their border")
    rbc = tally_retention_by_class(cases)
    lines += render_retention_by_class(rbc, modes)
    ffd = tally_freeform(cases)
    lines += render_freeform(ffd, modes)
    cmap = failure_map(cases, lambda c, r, kind: ("%s cut by %s" % (r["kind"], cut_by_kinds(r["cut_by"]))) if kind == "face" and r["kind"] not in ("plane",) and r.get("cut_by") else None)
    lines += render_failure_map(cmap, modes, "curved faces that another surface cuts, by what cuts them")
    lines += render_faces("curved faces by the triangles of the mesh on them", by_size, modes) + render_edges(edges, ret, modes)
    lines.append("== per part (default mode): recovered faces / edges that are one edge (unique or merged) / chamfers kept, for coarse | medium | fine | repo")
    for part, row in sorted(parts.items()):
        cells = []
        for q in COLUMNS:
            r = row.get("default", {}).get(q)
            cells.append("-" if not r else "ERROR" if r.get("error") else "%s/%s/%s" % (pct(r["recovered"], r["faces"]).strip(), pct(r["unique"], r["edges"]).strip(), pct(r["kept"], r["chamfers"]).strip()))
        lines.append("%-40s %s" % (part, " | ".join("%-14s" % c for c in cells)))
    errors = [(c["part"], c["quality"], c["mode"], c["error"]) for c in cases if "error" in c]
    lines += ["ERROR %s %s %s: %s" % e for e in errors[:20]]
    for line in lines:
        say(line)
    if json_path:
        data = {"format": "solidify-truth-baseline", "version": 1, "cases": len(cases), "parts": parts, "faces_by_kind": by_kind, "faces_by_class": by_class,
                "curved_faces_by_triangles": by_size, "edges": edges, "chamfer_retention": ret, "failure_map": fmap, "failure_map_curved_faces_by_border": bmap, "failure_map_curved_faces_by_cut": cmap, "faces_by_cad": by_cad, "chamfer_retention_by_edge_class": rbc, "freeform_faces_against_the_truth": ffd, "errors": errors,
                "worst": {m: worst_faces(cases, "fine", m, worst) for m in modes}}
        with open(json_path, "w") as f:
            json.dump(data, f, indent=1)
            f.write("\n")


# ---------------------------------------------------------------- the list

def database_parts(a):
    """The CAD parts of the database as dicts (`id`, `path`, `mesh`), those `--parts` names (identifiers or glob patterns, all when it is
    not given) and of the half `--set` (all when it is not given); exit 2 when there is no database."""
    _, entries = models_db.load(a.models, a.refresh)
    parts = models_db.select(entries, getattr(a, "parts", None), "cad", a.set)
    if not parts:
        sys.exit("no CAD part (.step) of the database fits: see `python3 scripts/models_db.py list --kind cad`")
    return [{"id": e.id, "path": str(e.path), "mesh": str(e.mesh) if e.mesh else None} for e in parts]


def features(shape_path):
    """What a part is made of, counted in its STEP file: solids, faces after merging, faces by class, edges by kind, the box."""
    shape = unified(read_step(shape_path))
    diag = diagonal(shape)
    truth = describe(shape, diag)
    classes, kinds = {}, {}
    for f in truth["faces"]:
        classes[f["class"]] = classes.get(f["class"], 0) + 1
    freeform = {"as_written": sum(1 for f in truth["faces"] if f["raw"] not in ("Plane", "Cylinder", "Cone", "Sphere", "Torus")),
                "canonical": sum(1 for f in truth["faces"] if f.get("canonical"))}
    for kind, ids in truth["pool"].items():
        kinds[kind] = len(ids)
    box = Bnd_Box()
    BRepBndLib.Add_s(shape, box)
    lo, hi = box.CornerMin(), box.CornerMax()
    return {"solids": count_of(shape, TopAbs_SOLID), "faces": len(truth["faces"]), "classes": dict(sorted(classes.items())),
            "written_as_free_form": freeform["as_written"], "free_form_that_are_canonical": freeform["canonical"], "edges": kinds, "size_mm": [round(hi.X() - lo.X(), 1), round(hi.Y() - lo.Y(), 1), round(hi.Z() - lo.Z(), 1)]}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="command", required=True)
    run = sub.add_parser("run", help="make the cases of some parts")
    run.add_argument("--first", type=int, help="the first N parts of the database")
    run.add_argument("--parts", nargs="+", metavar="ID", help="these parts (identifiers or glob patterns)")
    run.add_argument("--qualities", default=",".join(QUALITIES))
    run.add_argument("--modes", default="default", help="default, nurbs, blends (comma-separated)")
    run.add_argument("--bin", required=True, metavar="SOLIDIFY", help="the converter: a built `solidify` binary")
    run.add_argument("--mode-bin", action="append", default=[], metavar="MODE=PATH", help="the converter of one mode, to measure two builds side by side (a mode `nurbs-x` is `--nurbs` too)")
    run.add_argument("--work", required=True, metavar="FOLDER", help="where the cases are made and kept (created if it is not there)")
    models_db.add_arguments(run)
    run.add_argument("--set", choices=("dev", "test"), help="only the parts of this half of models.json")
    run.add_argument("--chamfer", type=int, default=6, help="edges of each kind chamfered, 0 = none (default 6)")
    run.add_argument("--max-triangles", type=int, default=400000, help="a mesh of more triangles than this is written but not converted (default 400000)")
    run.add_argument("--timeout", type=float, default=1800, help="seconds for one conversion (default 1800)")
    run.add_argument("--attempt-timeout", type=float, default=20, help="seconds for one chamfer (default 20)")
    run.add_argument("--force", action="store_true", help="make the cases again")
    rep = sub.add_parser("report", help="the tables of the cases that are in the work folder")
    rep.add_argument("--work", required=True, metavar="FOLDER", help="the work folder of `run`")
    rep.add_argument("--json", metavar="FILE")
    rep.add_argument("--worst", type=int, default=12, help="the worst faces listed per mode (default 12)")
    rep.add_argument("--brief", action="store_true", help="only the short table: faces by kind, edges, chamfers")
    fea = sub.add_parser("features", help="count what each part is made of")
    models_db.add_arguments(fea)
    fea.add_argument("--set", choices=("dev", "test"), help="only the parts of this half of models.json")
    fea.add_argument("--parts", nargs="+", metavar="ID", help="these parts (identifiers or glob patterns)")
    a = ap.parse_args()
    if a.command == "report":
        report(a.work, a.json, a.worst, brief=a.brief)
        return
    parts = database_parts(a)
    if not HAVE_OCC:
        sys.exit("OpenCASCADE, numpy or VTK is not installed here (python3 -m venv venv && venv/bin/pip install cadquery-ocp numpy)")
    if a.command == "features":
        for part in parts:
            print("%s: %s" % (part["id"], json.dumps(features(part["path"]))), flush=True)
        return
    if a.first:
        parts = parts[:a.first]
    a.qualities, a.modes = a.qualities.split(","), a.modes.split(",")
    a.mode_bin = dict(item.split("=", 1) for item in a.mode_bin)
    for part in parts:
        try:
            run_part(part, a)
        except Exception as e:  # a part that cannot be read does not stop the others
            print("%s: %s: %s" % (part["id"], type(e).__name__, e), file=sys.stderr)


if __name__ == "__main__":
    main()
