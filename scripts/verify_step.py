#!/usr/bin/env python3
"""Checks a STEP file written by openSTL with OpenCASCADE, against its STL.

OpenCASCADE (the kernel behind FreeCAD and many CAD tools) is an independent
reader: if it accepts the file as a valid solid with the same size as the
STL, the file is sound. This is a development tool, not part of the program.

Setup (once):   python3 -m venv venv && venv/bin/pip install cadquery-ocp
Usage:          venv/bin/python scripts/verify_step.py model.stl model.step [--unit um|mm|cm|m|in|ft]
                                                         [--solids N] [--voids N] [--faces N] [--cylinders N]
                                                         [--cones N] [--tori N] [--spheres N] [--extrusions N]
                                                         [--splines N]

Checks: the STEP is read without errors; it holds the expected number of solids
(and of cavities, the shells of a solid beyond its outer one, when --voids is given; and of faces,
when --faces is given) and only planes, cylinders, cones, tori and
spheres (their numbers are checked when --cylinders, --cones, --tori or --spheres
is given, and their sizes are listed); the shape is valid for OpenCASCADE; its bounding box, volume and area match
the STL (the box to the precision of an f32, 1.5e-7 of its value; volume and area to
1e-5 relative; the volume of a solid with cavities is its outer shell's minus theirs, which is what the
signed volume of the mesh adds up to). OpenCASCADE reads a cavity whichever way its shell was written
(it turns the shells of the voids by itself), so it cannot judge the orientation convention of the
`BREP_WITH_VOIDS` that the file has: that is judged by the independent reader of the test suite
(`step/testkit.rs`). With cylinders the match is looser, because a true cylinder is rounder
than the facets of its mesh, whose corners lie on it: volume and area to 1e-3, the box
by the sagitta of a facet of 0.1 radian (the usual angular deflection of an exporter),
0.00125 of the largest radius. The volume of a shape with free-form walls (surfaces of
extrusion over a B-spline) is that of a tessellation within 1e-5 of the size of the shape,
because OpenCASCADE's own integral is off by up to 1e-2 for those faces. A
vertex of the mesh is written as the shortest decimal of its f32 coordinates, so
round design values such as 25.4 come out exact; a corner of several merged planar
faces is the exact intersection of their planes. It also reports how many faces
have holes or more than three edges, which is what merging triangles produced.
Exit status 0 when everything passes.
"""
import argparse
import math
import re
import struct
import sys

from OCP.Bnd import Bnd_Box
from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
from OCP.BRepBndLib import BRepBndLib
from OCP.BRep import BRep_Tool
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.GeomAbs import (
    GeomAbs_BezierCurve,
    GeomAbs_BSplineCurve,
    GeomAbs_Circle,
    GeomAbs_Cone,
    GeomAbs_Cylinder,
    GeomAbs_Line,
    GeomAbs_Plane,
    GeomAbs_Sphere,
    GeomAbs_SurfaceOfExtrusion,
    GeomAbs_Torus,
)
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import (
    TopAbs_EDGE,
    TopAbs_FACE,
    TopAbs_REVERSED,
    TopAbs_SHELL,
    TopAbs_SOLID,
    TopAbs_VERTEX,
    TopAbs_WIRE,
)
from OCP.TopExp import TopExp_Explorer
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS

MM_PER_UNIT = {"um": 0.001, "mm": 1.0, "cm": 10.0, "m": 1000.0, "in": 25.4, "ft": 304.8}


def read_binary_stl(path):
    """Returns the triangles of an STL (binary, or ASCII as many real files are) as tuples of
    three (x, y, z) points."""
    with open(path, "rb") as f:
        data = f.read()
    count = struct.unpack_from("<I", data, 80)[0] if len(data) >= 84 else 0
    if len(data) < 84 or 84 + 50 * count != len(data):
        text = data.decode("ascii", errors="replace")
        numbers = re.findall(r"vertex\s+(\S+)\s+(\S+)\s+(\S+)", text)
        if not numbers or len(numbers) % 3:
            sys.exit(f"{path}: not an STL")
        points = [tuple(float(x) for x in n) for n in numbers]
        return [tuple(points[i : i + 3]) for i in range(0, len(points), 3)]
    triangles = []
    for fields in struct.iter_unpack("<12fH", data[84:]):  # normal, 3 corners, attribute
        v = fields[3:12]
        triangles.append(((v[0], v[1], v[2]), (v[3], v[4], v[5]), (v[6], v[7], v[8])))
    return triangles


def stl_facts(triangles):
    """Bounding box, signed volume and area of the mesh, in the STL's own units."""
    lo = [min(p[i] for t in triangles for p in t) for i in range(3)]
    hi = [max(p[i] for t in triangles for p in t) for i in range(3)]
    centre = [(a + b) / 2 for a, b in zip(lo, hi)]
    volume = area = 0.0
    for a, b, c in triangles:
        a, b, c = ([p[i] - centre[i] for i in range(3)] for p in (a, b, c))
        cross = (b[1] * c[2] - b[2] * c[1], b[2] * c[0] - b[0] * c[2], b[0] * c[1] - b[1] * c[0])
        volume += (a[0] * cross[0] + a[1] * cross[1] + a[2] * cross[2]) / 6
        u = [b[i] - a[i] for i in range(3)]
        v = [c[i] - a[i] for i in range(3)]
        w = (u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0])
        area += 0.5 * (w[0] ** 2 + w[1] ** 2 + w[2] ** 2) ** 0.5
    return lo, hi, volume, area


def unique(shape, kind):
    """The distinct sub-shapes of a kind (an edge shared by two faces counts once)."""
    explorer = TopExp_Explorer(shape, kind)
    seen = {}
    while explorer.More():
        item = explorer.Current()
        seen.setdefault(hash(item), item)
        explorer.Next()
    return list(seen.values())


def count(shape, kind):
    """How many sub-shapes of a kind a shape has (a shared edge counts once per face)."""
    explorer = TopExp_Explorer(shape, kind)
    n = 0
    while explorer.More():
        n += 1
        explorer.Next()
    return n


def mesh_volume(shape, deflection):
    """The volume of `shape` from a tessellation of its faces within `deflection` (signed
    tetrahedra over the origin). OpenCASCADE's own integral is unreliable for a surface of
    extrusion over a B-spline with hundreds of poles (off by 1e-3 to 1e-2 of the volume); the
    facets of a mesh this fine are off by far less, so this is the reference for such a face."""
    BRepMesh_IncrementalMesh(shape, deflection, False, 0.05, True)
    volume = 0.0
    for face in unique(shape, TopAbs_FACE):
        face = TopoDS.Face(face)
        location = TopLoc_Location()
        mesh = BRep_Tool.Triangulation_s(face, location)
        if mesh is None:
            continue
        reversed_face = face.Orientation() == TopAbs_REVERSED
        points = [mesh.Node(i).Transformed(location.Transformation()) for i in range(1, mesh.NbNodes() + 1)]
        for i in range(1, mesh.NbTriangles() + 1):
            a, b, c = mesh.Triangle(i).Get()
            if reversed_face:
                b, c = c, b
            p, q, r = points[a - 1], points[b - 1], points[c - 1]
            volume += (
                p.X() * (q.Y() * r.Z() - q.Z() * r.Y())
                - p.Y() * (q.X() * r.Z() - q.Z() * r.X())
                + p.Z() * (q.X() * r.Y() - q.Y() * r.X())
            ) / 6.0
    return volume


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("stl")
    parser.add_argument("step")
    parser.add_argument("--unit", default="mm", choices=MM_PER_UNIT)
    parser.add_argument("--solids", type=int, default=1, help="expected number of solids")
    parser.add_argument(
        "--voids",
        type=int,
        help="expected number of cavities: the shells of the solids beyond their outer shell",
    )
    parser.add_argument("--faces", type=int, help="expected number of faces")
    parser.add_argument("--cylinders", type=int, help="expected number of cylindrical faces")
    parser.add_argument("--cones", type=int, help="expected number of conical faces")
    parser.add_argument("--tori", type=int, help="expected number of toroidal faces")
    parser.add_argument("--spheres", type=int, help="expected number of spherical faces")
    parser.add_argument("--extrusions", type=int, help="expected number of free-form walls (surfaces of extrusion)")
    parser.add_argument("--splines", type=int, help="expected number of B-spline edges")
    parser.add_argument(
        "--aligned",
        action="store_true",
        help="require the normals of the planes and the axes of the surfaces to be exactly "
        "parallel or perpendicular to one another (1e-11: the file has twelve decimals) where "
        "they are meant to be (within 1e-4)",
    )
    args = parser.parse_args()

    reader = STEPControl_Reader()
    if reader.ReadFile(args.step) != IFSelect_RetDone:
        sys.exit(f"FAIL: OpenCASCADE cannot read {args.step}")
    reader.TransferRoots()
    shape = reader.OneShape()

    lo, hi, volume, area = stl_facts(read_binary_stl(args.stl))
    scale = MM_PER_UNIT[args.unit]  # OpenCASCADE reports millimetres
    failures = []

    def check(label, ok, detail):
        print(f"  [{'ok' if ok else 'FAIL'}] {label}: {detail}")
        if not ok:
            failures.append(label)

    face_list = unique(shape, TopAbs_FACE)
    solids, faces = len(unique(shape, TopAbs_SOLID)), len(face_list)
    edges, vertices = len(unique(shape, TopAbs_EDGE)), len(unique(shape, TopAbs_VERTEX))
    print(f"{args.step}: {solids} solid(s), {faces} faces, {edges} edges, {vertices} vertices")
    check("solids", solids == args.solids, f"{solids} (expected {args.solids})")
    if args.voids is not None:
        voids = sum(count(solid, TopAbs_SHELL) - 1 for solid in unique(shape, TopAbs_SOLID))
        check("voids", voids == args.voids, f"{voids} (expected {args.voids})")
    if args.faces is not None:
        check("faces", faces == args.faces, f"{faces} (expected {args.faces})")
    shapes = [TopoDS.Face(face) for face in face_list]
    edge_kinds = {}
    for edge in unique(shape, TopAbs_EDGE):
        kind = BRepAdaptor_Curve(TopoDS.Edge(edge)).GetType()
        edge_kinds[kind] = edge_kinds.get(kind, 0) + 1
    splines = edge_kinds.get(GeomAbs_BSplineCurve, 0) + edge_kinds.get(GeomAbs_BezierCurve, 0)
    print(
        f"  edges: {edge_kinds.get(GeomAbs_Line, 0)} lines, {edge_kinds.get(GeomAbs_Circle, 0)} circles, "
        f"{splines} B-splines, {edges - sum(edge_kinds.get(k, 0) for k in (GeomAbs_Line, GeomAbs_Circle)) - splines} other"
    )
    if args.splines is not None:
        check("B-spline edges", splines == args.splines, f"{splines} (expected {args.splines})")
    holed = sum(count(face, TopAbs_WIRE) > 1 for face in shapes)
    big = sum(count(face, TopAbs_WIRE) > 1 or len(unique(face, TopAbs_EDGE)) > 4 for face in shapes)
    print(f"  faces with a hole: {holed}; with a hole or more than four edges: {big}")
    check("valid shape", BRepCheck_Analyzer(shape).IsValid(), "BRepCheck_Analyzer")

    kinds = [BRepAdaptor_Surface(TopoDS.Face(face)).GetType() for face in face_list]
    by_kind = {
        name: [TopoDS.Face(f) for f, k in zip(face_list, kinds) if k == kind]
        for name, kind in (
            ("cylinders", GeomAbs_Cylinder),
            ("cones", GeomAbs_Cone),
            ("tori", GeomAbs_Torus),
            ("spheres", GeomAbs_Sphere),
            ("extrusions", GeomAbs_SurfaceOfExtrusion),
        )
    }
    curved = [face for faces_of_kind in by_kind.values() for face in faces_of_kind]
    other = len(kinds) - kinds.count(GeomAbs_Plane) - len(curved)
    summary = ", ".join(f"{len(v)} {k}" for k, v in by_kind.items() if v)
    check("surfaces", other == 0, f"{kinds.count(GeomAbs_Plane)} planes, {summary or 'no curved faces'}, {other} other")
    for name in by_kind:
        expected = getattr(args, name)
        if expected is not None:
            check(name, len(by_kind[name]) == expected, f"{len(by_kind[name])} (expected {expected})")

    def scale_of(face):
        """A length that says how big a curved face is (for the box tolerance)."""
        surface = BRepAdaptor_Surface(face)
        kind = surface.GetType()
        if kind == GeomAbs_Cylinder:
            return surface.Cylinder().Radius()
        if kind == GeomAbs_Cone:
            return surface.Cone().RefRadius() + 1.0
        if kind == GeomAbs_Torus:
            return surface.Torus().MajorRadius() + surface.Torus().MinorRadius()
        if kind == GeomAbs_SurfaceOfExtrusion:
            box = Bnd_Box()
            BRepBndLib.Add_s(face, box)
            low, high = box.CornerMin(), box.CornerMax()
            return math.dist((low.X(), low.Y(), low.Z()), (high.X(), high.Y(), high.Z())) / 2
        return surface.Sphere().Radius()

    for face in by_kind["cylinders"]:
        c = BRepAdaptor_Surface(face).Cylinder()
        a, o = c.Axis().Direction(), c.Location()
        print(
            f"    cylinder r={c.Radius():.6g} axis=({a.X():.3g}, {a.Y():.3g}, {a.Z():.3g}) "
            f"through ({o.X():.6g}, {o.Y():.6g}, {o.Z():.6g})"
        )
    for face in by_kind["cones"]:
        c = BRepAdaptor_Surface(face).Cone()
        print(f"    cone half angle {math.degrees(c.SemiAngle()):.6g} deg, r={c.RefRadius():.6g} at its placement")
    for face in by_kind["tori"]:
        t = BRepAdaptor_Surface(face).Torus()
        print(f"    torus R={t.MajorRadius():.6g} r={t.MinorRadius():.6g}")
    for face in by_kind["spheres"]:
        print(f"    sphere r={BRepAdaptor_Surface(face).Sphere().Radius():.6g}")
    for face in by_kind["extrusions"]:
        d = BRepAdaptor_Surface(face).Direction()
        print(f"    free-form wall along ({d.X():.3g}, {d.Y():.3g}, {d.Z():.3g})")

    # How exactly the faces that are meant to be parallel or perpendicular are so: for
    # every pair of normals of planes and axes of curved faces, the smaller of the sine of
    # the angle between them and the cosine of it (pairs at any other angle, 1e-4 or more
    # from both, are not meant to be anything).
    # The axes of free-form walls (surfaces of extrusion) are left as fitted, on purpose (the
    # converter does not align them: `regular.rs`), so they are judged apart, at 1e-6.
    directions = []
    extrusions = []
    for face in shapes:
        surface = BRepAdaptor_Surface(face)
        kind = surface.GetType()
        if kind == GeomAbs_Plane:
            d = surface.Plane().Axis().Direction()
        elif kind == GeomAbs_Cylinder:
            d = surface.Cylinder().Axis().Direction()
        elif kind == GeomAbs_Cone:
            d = surface.Cone().Axis().Direction()
        elif kind == GeomAbs_Torus:
            d = surface.Torus().Axis().Direction()
        elif kind == GeomAbs_SurfaceOfExtrusion:
            d = surface.Direction()
            extrusions.append((d.X(), d.Y(), d.Z()))
            continue
        else:
            continue
        directions.append((d.X(), d.Y(), d.Z()))
    directions = list({tuple(round(x, 13) for x in d): d for d in directions}.values())
    extrusions = list({tuple(round(x, 13) for x in d): d for d in extrusions}.values())

    def departure(a, b):
        dot = abs(sum(x * y for x, y in zip(a, b)))
        # The cross product itself: sqrt(1 - dot^2) cannot see below 1.5e-8.
        cross = math.sqrt(
            (a[1] * b[2] - a[2] * b[1]) ** 2
            + (a[2] * b[0] - a[0] * b[2]) ** 2
            + (a[0] * b[1] - a[1] * b[0]) ** 2
        )
        return min(cross, dot)

    worst_relation = 0.0
    for i, a in enumerate(directions):
        for b in directions[i + 1 :]:
            off = departure(a, b)
            if off < 1e-4:
                worst_relation = max(worst_relation, off)
    print(f"  directions: {len(directions)}; worst departure from parallel or perpendicular {worst_relation:.2e}")
    worst_extrusion = 0.0
    for a in extrusions:
        for b in directions + extrusions:
            if a is not b:
                off = departure(a, b)
                if off < 1e-4:
                    worst_extrusion = max(worst_extrusion, off)
    if extrusions:
        print(f"  free-form wall axes: {len(extrusions)}; worst departure {worst_extrusion:.2e} (left as fitted)")
    if args.aligned:
        check("aligned", worst_relation < 1e-11, f"{worst_relation:.2e}")
        if extrusions:
            check("free-form axes", worst_extrusion < 1e-6, f"{worst_extrusion:.2e}")

    box = Bnd_Box()
    BRepBndLib.AddOptimal_s(shape, box, False, False)
    low, high = box.CornerMin(), box.CornerMax()
    got = [low.X(), low.Y(), low.Z(), high.X(), high.Y(), high.Z()]
    want = [v * scale for v in (*lo, *hi)]
    # An f32 coordinate is only exact to ~1.5e-7 of its value, and the file holds the
    # round decimal (25.4) where the STL holds the nearest f32 (25.3999996).
    tolerance = 1e-9 + 1.5e-7 * max(abs(w) for w in want)
    if curved:
        tolerance += 0.00125 * max(scale_of(f) for f in curved)
    worst = max(abs(g - w) for g, w in zip(got, want))
    check(
        "bounding box",
        worst <= tolerance,
        f"worst difference {worst:.2e} mm (allowed {tolerance:.1e}); box {[round(g, 6) for g in got]}",
    )

    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, props)
    mass = props.Mass()
    how = ""
    if by_kind["extrusions"]:
        mass = mesh_volume(shape, 1e-5 * math.dist(got[:3], got[3:]))
        how = " (fine tessellation: the integral is unreliable for free-form walls)"
    # A model turned inside out has a negative signed volume; openSTL turns it around.
    wanted = abs(volume) * scale**3
    rel = abs(mass - wanted) / wanted
    limit = 1e-3 if curved else 1e-5
    check("volume", rel < limit, f"{mass:.6f} mm3 vs {wanted:.6f} (relative {rel:.1e}){how}")
    props = GProp_GProps()
    BRepGProp.SurfaceProperties_s(shape, props)
    wanted = area * scale**2
    rel = abs(props.Mass() - wanted) / wanted
    check("area", rel < limit, f"{props.Mass():.6f} mm2 vs {wanted:.6f} (relative {rel:.1e})")

    print("PASS" if not failures else f"FAILED: {', '.join(failures)}")
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
