#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Builds CAD-like test parts with OpenCASCADE and writes them as binary STL.

The parts are tessellated the way a CAD system exports them (nodes shared along
edges, long thin triangles on flat faces with holes), so they are a fair stand-in
for real exported meshes. For each part it prints how many planar faces the
original B-rep has, raw and after merging coplanar neighbours: the second number
is what a clean native STEP of the part holds, and what `solidify` should find.
This is a development tool, not part of the program.

Setup (once):   python -m venv venv && venv/bin/pip install cadquery-ocp
Usage:          venv/bin/python scripts/make_parts.py out-folder [part ...]
                (a part named `part+turned` is the same part turned about a skew axis and
                moved, to try how solidify aligns faces that lie in a generic position)
Then:           solidify convert out-folder/bracket.stl -o out-folder/bracket.step
                venv/bin/python scripts/verify_step.py out-folder/bracket.stl out-folder/bracket.step

Parts: bracket (plate with rounded corners, holes, a boss and a bore), stepped
(blocks, only flat faces), perforated (a plate with 64 holes: two faces with 64
inner loops each), gear (a star polygon with a bore), offset (a rounded block far
from the origin, where f32 coordinates are coarse), tilted (the bracket turned about
a skew axis: no face is parallel to a coordinate plane), shaft (three cylinders on
one axis, a bore and a sideways hole that cuts the thin one: that cylinder meets
another cylinder: a saddle curve, which Solidify writes as a B-spline edge since M5 step 1),
chamfered (a plate with a countersunk bore and a boss with a chamfered rim: cones),
filleted (a boss with a rounded base and rim, and a rounded bore: tori), domed (a
pin with a hemispherical end, and a box with every edge rounded: a sphere and
cylinders, and spheres at the corners), rounded_plate (a plate with rounded corners
and its top edge rounded: cylinders along the edges, a quarter of a torus at each
corner), chamfered_plate (the same with a chamfer: planes along the edges, a quarter
of a cone at each corner) and rounded_box (a box with every edge rounded: twelve
cylinders and eight spheres), combo (a plate with rounded corners and a chamfered
top edge, a boss with a rounded base and four countersunk holes: every kind
of surface at once) and oval (an oval plate with an oval hole: walls swept by a curve that is no circle:
4 faces, two planes and two free-form walls, as in the original).
The curves where two surfaces meet that are neither circles nor lines: tee (a pipe with a
branch fused onto its side and a hole across it along y, which crosses the seam of the pipe),
blind (a pin with a hole drilled from the side that stops in the pin: a cylinder with one end
against a plane and the other against another cylinder), slanted (a pin whose top is cut by a
tilted plane and which has a tilted bore through it: ellipses against planes) and
drilled (the shaft with two crossing holes through the same wall).
Free-form walls (B-spline curves swept along an axis, meshed with nodes at different heights on
neighbouring facets): squircle (a plate whose outline and hole are B-splines through the points of
a squircle), tab (three straight sides and a free-form end: only part of the outline is a
free-form wall) and dee (half an ellipse that is a B-spline and the straight side between its
ends: the flat faces have two edges).
Solids with cavities (a shell inside a shell, which an exporter writes with the inner shell facing into
the cavity; STEP calls it a `BREP_WITH_VOIDS`): hollow (a block with a closed box inside it), hollow2 (two
cavities, a box and a drum), captive (a pin that is loose in a cylindrical cavity: a solid lying in a
void), thin (a slit of 0.05 mm inside a block), nested (a hollow box in the cavity of a hollow box, with a
small block in the cavity of that one: four shells deep) and knife (a wedge-shaped cavity, 0 at one end and
0.01 mm thick at the other, 3 mm long: a knife edge).
"""
import math
import sys
from pathlib import Path

from OCP.BRep import BRep_Builder
from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut, BRepAlgoAPI_Fuse
from OCP.BRepBuilderAPI import (
    BRepBuilderAPI_MakeEdge,
    BRepBuilderAPI_MakeFace,
    BRepBuilderAPI_MakePolygon,
    BRepBuilderAPI_MakeWire,
    BRepBuilderAPI_Transform,
)
from OCP.BRepFilletAPI import BRepFilletAPI_MakeChamfer, BRepFilletAPI_MakeFillet
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.BRepPrimAPI import (
    BRepPrimAPI_MakeBox,
    BRepPrimAPI_MakeCylinder,
    BRepPrimAPI_MakePrism,
    BRepPrimAPI_MakeSphere,
)
from OCP.GeomAbs import GeomAbs_Circle, GeomAbs_Cylinder, GeomAbs_Line, GeomAbs_Plane
from OCP.GeomAPI import GeomAPI_Interpolate
from OCP.gp import gp_Ax1, gp_Ax2, gp_Dir, gp_Elips, gp_Pnt, gp_Trsf, gp_Vec
from OCP.collections import HArray1_gp_Pnt
from OCP.ShapeUpgrade import ShapeUpgrade_UnifySameDomain
from OCP.StlAPI import StlAPI_Writer
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS, TopoDS_Compound


def box(x, y, z, dx, dy, dz):
    return BRepPrimAPI_MakeBox(gp_Pnt(x, y, z), dx, dy, dz).Shape()


def cylinder(x, y, z, radius, height):
    axis = gp_Ax2(gp_Pnt(x, y, z), gp_Dir(0, 0, 1))
    return BRepPrimAPI_MakeCylinder(axis, radius, height).Shape()


def fuse(a, b):
    return BRepAlgoAPI_Fuse(a, b).Shape()


def cut(a, b):
    return BRepAlgoAPI_Cut(a, b).Shape()


def unique(shape, kind):
    explorer = TopExp_Explorer(shape, kind)
    seen = {}
    while explorer.More():
        seen.setdefault(hash(explorer.Current()), explorer.Current())
        explorer.Next()
    return list(seen.values())


def surface_kinds(shape):
    """How many faces are planes, cylinders and anything else."""
    kinds = {"plane": 0, "cylinder": 0, "other": 0}
    for face in unique(shape, TopAbs_FACE):
        kind = BRepAdaptor_Surface(TopoDS.Face(face)).GetType()
        key = {GeomAbs_Plane: "plane", GeomAbs_Cylinder: "cylinder"}.get(kind, "other")
        kinds[key] += 1
    return kinds


def unified(shape):
    """The same part with coplanar neighbouring faces merged."""
    maker = ShapeUpgrade_UnifySameDomain(shape, True, True, True)
    maker.Build()
    return maker.Shape()


def fillet_vertical(shape, radius):
    """Rounds the edges parallel to Z."""
    maker = BRepFilletAPI_MakeFillet(shape)
    for edge in unique(shape, TopAbs_EDGE):
        curve = BRepAdaptor_Curve(TopoDS.Edge(edge))
        if curve.GetType() == GeomAbs_Line and abs(abs(curve.Line().Direction().Z()) - 1.0) < 1e-9:
            maker.Add(radius, TopoDS.Edge(edge))
    return maker.Shape()


def circle_edges(shape, z, radius):
    """The circular edges of `shape` at height `z` with this radius."""
    found = []
    for edge in unique(shape, TopAbs_EDGE):
        curve = BRepAdaptor_Curve(TopoDS.Edge(edge))
        if curve.GetType() != GeomAbs_Circle:
            continue
        circle = curve.Circle()
        if abs(circle.Radius() - radius) < 1e-6 and abs(circle.Location().Z() - z) < 1e-6:
            found.append(TopoDS.Edge(edge))
    return found


def chamfer(shape, edges, distance):
    maker = BRepFilletAPI_MakeChamfer(shape)
    for edge in edges:
        maker.Add(distance, edge)
    return maker.Shape()


def round_edges(shape, edges, radius):
    maker = BRepFilletAPI_MakeFillet(shape)
    for edge in edges:
        maker.Add(radius, edge)
    return maker.Shape()


def edges_at_height(shape, z):
    """The edges of `shape` that lie in the plane at height `z` (lines and circles)."""
    found = []
    for edge in unique(shape, TopAbs_EDGE):
        curve = BRepAdaptor_Curve(TopoDS.Edge(edge))
        if curve.GetType() == GeomAbs_Line:
            first = curve.Value(curve.FirstParameter())
            last = curve.Value(curve.LastParameter())
            if abs(first.Z() - z) < 1e-6 and abs(last.Z() - z) < 1e-6:
                found.append(TopoDS.Edge(edge))
        elif curve.GetType() == GeomAbs_Circle:
            circle = curve.Circle()
            if abs(circle.Location().Z() - z) < 1e-6 and abs(abs(circle.Axis().Direction().Z()) - 1) < 1e-9:
                found.append(TopoDS.Edge(edge))
    return found


def bracket():
    part = fillet_vertical(box(0, 0, 0, 80, 50, 12), 4.0)
    part = fuse(part, cylinder(40, 25, 12, 9.0, 8.0))
    for x, y in ((9, 9), (71, 9), (9, 41), (71, 41)):
        part = cut(part, cylinder(x, y, -1, 3.2, 14))
    return cut(part, cylinder(40, 25, -1, 5.0, 22))


def stepped():
    part = box(0, 0, 0, 60, 40, 10)
    part = fuse(part, box(0, 0, 10, 30, 40, 20))
    part = fuse(part, box(30, 10, 10, 30, 20, 10))
    part = cut(part, box(10, 10, 5, 10, 20, 40))
    return cut(part, box(40, 15, -1, 10, 10, 30))


def perforated(n=8):
    pitch = 15.0
    size = pitch * (n + 1)
    part = box(0, 0, 0, size, size, 6)
    for i in range(n):
        for j in range(n):
            part = cut(part, cylinder(pitch * (i + 1), pitch * (j + 1), -1, 4.0, 8))
    return part


def gear(teeth=24):
    outer, inner = 30.0, 24.0
    poly = BRepBuilderAPI_MakePolygon()
    for k in range(2 * teeth):
        radius = outer if k % 2 == 0 else inner
        angle = math.pi * k / teeth
        poly.Add(gp_Pnt(radius * math.cos(angle), radius * math.sin(angle), 0.0))
    poly.Close()
    face = BRepBuilderAPI_MakeFace(poly.Wire()).Face()
    part = BRepPrimAPI_MakePrism(face, gp_Vec(0, 0, 8)).Shape()
    return cut(part, cylinder(0, 0, -1, 7.0, 10))


def offset():
    return fillet_vertical(box(1234.5, -987.25, 4321.0, 40, 25, 10), 3.0)


def tilted():
    turn = gp_Trsf()
    turn.SetRotation(gp_Ax1(gp_Pnt(0, 0, 0), gp_Dir(1, 2, 3)), 0.7)
    return BRepBuilderAPI_Transform(bracket(), turn, True).Shape()


def shaft():
    part = cylinder(0, 0, 0, 10.0, 20.0)
    part = fuse(part, cylinder(0, 0, 20, 6.0, 30.0))
    part = fuse(part, cylinder(0, 0, 50, 8.0, 10.0))
    part = cut(part, cylinder(0, 0, -1, 3.0, 15.0))
    sideways = BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(-20, 0, 35), gp_Dir(1, 0, 0)), 2.5, 40).Shape()
    return cut(part, sideways)


def along(point, direction, radius, height):
    """A cylinder from `point` along `direction`."""
    return BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(*point), gp_Dir(*direction)), radius, height).Shape()


def tee():
    part = fuse(cylinder(0, 0, 0, 8.0, 40.0), along((0, 0, 28), (1, 0, 0), 4.0, 26.0))
    return cut(part, along((0, -20, 10), (0, 1, 0), 2.0, 40.0))


def blind():
    part = cylinder(0, 0, 0, 10.0, 30.0)
    return cut(part, along((20, 0, 15), (-1, 0, 0), 3.0, 25.0))


def slanted():
    part = cylinder(0, 0, 0, 9.0, 30.0)
    turn = gp_Trsf()
    turn.SetRotation(gp_Ax1(gp_Pnt(0, 0, 24), gp_Dir(0, 1, 0)), math.radians(30))
    cutter = BRepBuilderAPI_Transform(box(-30, -30, 24, 60, 60, 30), turn, True).Shape()
    part = cut(part, cutter)
    tilt = math.radians(15)
    return cut(part, along((-8 * math.sin(tilt), 0, -8 * math.cos(tilt)), (math.sin(tilt), 0, math.cos(tilt)), 2.5, 60.0))


def drilled():
    part = cylinder(0, 0, 0, 10.0, 40.0)
    part = cut(part, along((-20, 0, 12), (1, 0, 0), 2.5, 40.0))
    return cut(part, along((-20, 0, 28), (1, 0, 0), 3.0, 40.0))


def chamfered():
    part = fuse(box(0, 0, 0, 60, 40, 10), cylinder(45, 20, 10, 10.0, 8.0))
    part = cut(part, cylinder(15, 20, -1, 6.0, 12))
    part = chamfer(part, circle_edges(part, 10, 6.0) + circle_edges(part, 0, 6.0), 1.5)
    return chamfer(part, circle_edges(part, 18, 10.0), 1.0)


def filleted():
    part = fuse(box(0, 0, 0, 60, 40, 10), cylinder(45, 20, 10, 10.0, 10.0))
    part = cut(part, cylinder(15, 20, -1, 6.0, 12))
    part = round_edges(part, circle_edges(part, 10, 10.0), 3.0)  # the base of the boss
    part = round_edges(part, circle_edges(part, 20, 10.0), 2.0)  # its rim
    return round_edges(part, circle_edges(part, 10, 6.0), 1.5)  # the rim of the bore


def domed():
    part = cylinder(0, 0, 0, 6.0, 20.0)
    dome = BRepPrimAPI_MakeSphere(gp_Pnt(0, 0, 20), 6.0).Shape()
    pin = fuse(part, dome)
    block = box(40, 0, 0, 40, 30, 20)
    maker = BRepFilletAPI_MakeFillet(block)
    for edge in unique(block, TopAbs_EDGE):
        maker.Add(4.0, TopoDS.Edge(edge))
    return fuse(pin, maker.Shape())


def rounded_plate():
    plate = fillet_vertical(box(0, 0, 0, 60, 40, 10), 6.0)
    return round_edges(plate, edges_at_height(plate, 10.0), 2.0)


def chamfered_plate():
    plate = fillet_vertical(box(0, 0, 0, 60, 40, 10), 6.0)
    return chamfer(plate, edges_at_height(plate, 10.0), 1.5)


def combo():
    plate = fillet_vertical(box(0, 0, 0, 80, 50, 10), 6.0)
    plate = chamfer(plate, edges_at_height(plate, 10.0), 1.0)
    part = fuse(plate, cylinder(40, 25, 10, 9.0, 8.0))
    part = round_edges(part, circle_edges(part, 10, 9.0), 2.0)  # the foot of the boss
    for x, y in ((14, 12), (66, 12), (14, 38), (66, 38)):
        part = cut(part, cylinder(x, y, -1, 3.0, 12))
        part = chamfer(part, circle_edges(part, 10, 3.0), 1.0)  # a countersink
    return part


def rounded_box():
    block = box(0, 0, 0, 40, 30, 20)
    maker = BRepFilletAPI_MakeFillet(block)
    for edge in unique(block, TopAbs_EDGE):
        maker.Add(4.0, TopoDS.Edge(edge))
    return maker.Shape()


def outline_face(edge, z):
    """A planar face bounded by one edge (in the plane at height z)."""
    return BRepBuilderAPI_MakeFace(BRepBuilderAPI_MakeWire(edge).Wire()).Face()


def ellipse_edge(a, b, z):
    return BRepBuilderAPI_MakeEdge(gp_Elips(gp_Ax2(gp_Pnt(0, 0, z), gp_Dir(0, 0, 1)), a, b)).Edge()


def spline_edge(points, z):
    """A smooth closed B-spline through the points (x, y) at height z."""
    array = HArray1_gp_Pnt(1, len(points))
    for i, (x, y) in enumerate(points):
        array.SetValue(i + 1, gp_Pnt(x, y, z))
    interpolation = GeomAPI_Interpolate(array, True, 1e-7)
    interpolation.Perform()
    return BRepBuilderAPI_MakeEdge(interpolation.Curve()).Edge()


def extruded(outline, height, hole=None):
    """A plate of the outline (a function of z that returns an edge), with a hole of another."""
    plate = BRepPrimAPI_MakePrism(outline_face(outline(0.0), 0.0), gp_Vec(0, 0, height)).Shape()
    if hole is None:
        return plate
    cutter = BRepPrimAPI_MakePrism(outline_face(hole(-1.0), -1.0), gp_Vec(0, 0, height + 2)).Shape()
    return cut(plate, cutter)


def oval():
    return extruded(lambda z: ellipse_edge(12, 8, z), 6, lambda z: ellipse_edge(5, 2, z))


def squircle_points(a, b, n=24, power=4.0):
    """Points of a rounded square |x/a|^p + |y/b|^p = 1 (a squircle), counter-clockwise."""
    points = []
    for k in range(n):
        t = 2 * math.pi * k / n
        c, s = math.cos(t), math.sin(t)
        x = a * math.copysign(abs(c) ** (2 / power), c)
        y = b * math.copysign(abs(s) ** (2 / power), s)
        points.append((x, y))
    return points


def squircle():
    """A plate whose outline is a B-spline through the points of a squircle, with a smaller
    squircle as a hole: the walls are surfaces of extrusion of a B-spline, which
    OpenCASCADE meshes with nodes at different heights on neighbouring facets."""
    return extruded(
        lambda z: spline_edge(squircle_points(14, 10, 28), z),
        6,
        lambda z: spline_edge(squircle_points(6, 4, 20), z),
    )


def open_spline_edge(points, z):
    """An edge along a B-spline through the points (x, y) at height z, from the first to the last."""
    array = HArray1_gp_Pnt(1, len(points))
    for i, (x, y) in enumerate(points):
        array.SetValue(i + 1, gp_Pnt(x, y, z))
    interpolation = GeomAPI_Interpolate(array, False, 1e-7)
    interpolation.Perform()
    return BRepBuilderAPI_MakeEdge(interpolation.Curve()).Edge()


def tab():
    """A plate with three straight sides and a rounded end that is a B-spline (a quarter turn of a
    squircle each side of the middle), tangent to the straight sides: only part of the outline is
    free-form, and the rest of its walls are planes."""
    n, a, b = 12, 8.0, 6.0
    end = []
    for k in range(-n, n + 1):
        t = math.pi / 2 * k / n
        c, s = math.cos(t), math.sin(t)
        end.append((20.0 + a * math.copysign(abs(c) ** 0.5, c), b * math.copysign(abs(s) ** 0.5, s)))
    # `end` runs from (20, -6) round to (20, 6) through (28, 0)

    def outline(z):
        wire = BRepBuilderAPI_MakeWire()
        wire.Add(BRepBuilderAPI_MakeEdge(gp_Pnt(0, -b, z), gp_Pnt(20, -b, z)).Edge())
        wire.Add(open_spline_edge(end, z))
        wire.Add(BRepBuilderAPI_MakeEdge(gp_Pnt(20, b, z), gp_Pnt(0, b, z)).Edge())
        wire.Add(BRepBuilderAPI_MakeEdge(gp_Pnt(0, b, z), gp_Pnt(0, -b, z)).Edge())
        return BRepBuilderAPI_MakeFace(wire.Wire()).Face()

    return BRepPrimAPI_MakePrism(outline(0.0), gp_Vec(0, 0, 6)).Shape()


def dee():
    """A D: half an ellipse that is a B-spline and the straight side between its ends, so that the
    flat faces have two edges only (a spline and a line)."""
    a, b = 12.0, 7.0
    arc = [(a * math.cos(math.pi * k / 24), b * math.sin(math.pi * k / 24)) for k in range(25)]

    def outline(z):
        wire = BRepBuilderAPI_MakeWire()
        wire.Add(open_spline_edge(arc, z))
        wire.Add(BRepBuilderAPI_MakeEdge(gp_Pnt(-a, 0, z), gp_Pnt(a, 0, z)).Edge())
        return BRepBuilderAPI_MakeFace(wire.Wire()).Face()

    return BRepPrimAPI_MakePrism(outline(0.0), gp_Vec(0, 0, 6)).Shape()


def compound(*shapes):
    """The shapes side by side in one compound: several solids that do not touch."""
    builder = BRep_Builder()
    result = TopoDS_Compound()
    builder.MakeCompound(result)
    for shape in shapes:
        builder.Add(result, shape)
    return result


def hollow():
    """A block with one closed cavity (a box inside it): a solid of two shells, the inner one facing
    into the cavity. Volume 24000 - 2240."""
    return cut(box(0, 0, 0, 40, 30, 20), box(10, 8, 6, 20, 14, 8))


def hollow2():
    """Two cavities in one block: a box and a drum."""
    part = cut(box(0, 0, 0, 60, 30, 20), box(8, 8, 6, 14, 14, 8))
    return cut(part, cylinder(42, 15, 6, 6.0, 8.0))


def captive():
    """A pin that is loose in a cylindrical cavity of a block: a solid lying in a void."""
    block = cut(box(0, 0, 0, 40, 40, 30), cylinder(20, 20, 8, 10.0, 14.0))
    return compound(block, cylinder(20, 20, 11, 5.0, 8.0))


def thin():
    """A block with a slit of 0.05 mm inside it."""
    return cut(box(0, 0, 0, 30, 20, 10), box(5, 5, 4.975, 20, 10, 0.05))


def nested():
    """A hollow box in the cavity of a hollow box, and a small block in the cavity of that one."""
    outer = cut(box(0, 0, 0, 50, 50, 40), box(5, 5, 5, 40, 40, 30))
    middle = cut(box(10, 10, 10, 30, 30, 20), box(15, 15, 15, 20, 20, 10))
    return compound(outer, middle, box(20, 20, 18, 10, 10, 4))


def knife():
    """A block with a wedge-shaped cavity: its cross-section is the triangle (0,0) (3,0) (3,0.01),
    extruded 3 mm, so it is nothing at one end and 0.01 mm thick at the other (a knife edge)."""
    outline = BRepBuilderAPI_MakePolygon()
    for x, y in ((8.0, 10.0), (11.0, 10.0), (11.0, 10.01)):
        outline.Add(gp_Pnt(x, y, 8.0))
    outline.Close()
    face = BRepBuilderAPI_MakeFace(outline.Wire()).Face()
    wedge = BRepPrimAPI_MakePrism(face, gp_Vec(0, 0, 3.0)).Shape()
    return cut(box(0, 0, 0, 20, 20, 20), wedge)


PARTS = {
    "bracket": bracket,
    "stepped": stepped,
    "perforated": perforated,
    "gear": gear,
    "offset": offset,
    "tilted": tilted,
    "shaft": shaft,
    "chamfered": chamfered,
    "filleted": filleted,
    "domed": domed,
    "rounded_plate": rounded_plate,
    "chamfered_plate": chamfered_plate,
    "rounded_box": rounded_box,
    "combo": combo,
    "oval": oval,
    "squircle": squircle,
    "tab": tab,
    "dee": dee,
    "tee": tee,
    "blind": blind,
    "slanted": slanted,
    "drilled": drilled,
    "hollow": hollow,
    "hollow2": hollow2,
    "captive": captive,
    "thin": thin,
    "nested": nested,
    "knife": knife,
}


def write_stl(shape, path, linear=0.01, angular=0.1):
    BRepMesh_IncrementalMesh(shape, linear, False, angular, True)
    writer = StlAPI_Writer()
    writer.ASCIIMode = False
    writer.Write(shape, str(path))


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    for name in sys.argv[2:] or PARTS:
        # `part+turned` is the part in a generic position: turned about a skew axis and
        # moved, so that no face is parallel to a coordinate plane and the numbers are
        # as noisy as a part exported from anywhere.
        base, _, how = name.partition("+")
        shape = PARTS[base]()
        if how == "turned":
            turn = gp_Trsf()
            turn.SetRotation(gp_Ax1(gp_Pnt(0, 0, 0), gp_Dir(3, -1, 2)), 1.1)
            move = gp_Trsf()
            move.SetTranslation(gp_Vec(35.0, -20.0, 15.0))
            shape = BRepBuilderAPI_Transform(shape, move.Multiplied(turn), True).Shape()
        elif how:
            sys.exit(f"unknown variant `+{how}` (only `+turned`)")
        write_stl(shape, out / f"{name}.stl")
        raw, clean = surface_kinds(shape), surface_kinds(unified(shape))
        print(
            f"{name}: {raw['plane']} planar faces ({clean['plane']} after merging coplanar "
            f"neighbours), {clean['cylinder']} cylindrical, {clean['other']} other"
        )


if __name__ == "__main__":
    main()
