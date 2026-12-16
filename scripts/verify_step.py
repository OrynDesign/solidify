#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Checks a STEP file written by Solidify with OpenCASCADE, against its STL.

OpenCASCADE (the kernel behind FreeCAD and many CAD tools) is an independent
reader: if it accepts the file as a valid solid with the same size as the
STL, the file is sound. This is a development tool, not part of the program.

Setup (once):   python3 -m venv venv && venv/bin/pip install cadquery-ocp
Usage:          venv/bin/python scripts/verify_step.py model.stl model.step [--unit um|mm|cm|m|in|ft]
                                                         [--solids N] [--voids N] [--faces N] [--cylinders N]
                                                         [--cones N] [--tori N] [--spheres N] [--extrusions N]
                                                         [--bsplines N] [--splines N] [--aligned] [--timing]

Checks: the STEP is read without errors; it holds the expected number of solids
(and of cavities, the shells of a solid beyond its outer one, when --voids is given;
and of faces, when --faces is given) and only planes, cylinders, cones, tori,
spheres, free-form walls and faces on B-spline surfaces (their numbers are checked when --cylinders,
--cones, --tori, --spheres, --extrusions or --bsplines is given, and their sizes are listed); the shape is valid for OpenCASCADE; its bounding box, volume and area match
the STL (the box to the noise of f32 numbers where the largest coordinate of the model lies, 2 units
in the last place there (1.2e-4 mm for a part 600 mm from the origin), and never less than 1.5e-7 of
that coordinate; volume and area to 1e-5 relative; the volume of a solid with cavities is its outer
shell's minus theirs, which is what the signed volume of the mesh adds up to). OpenCASCADE reads a
cavity whichever way its shell was written (it turns the shells of the voids by itself), so it cannot
judge the orientation convention of the `BREP_WITH_VOIDS` that the file has: that is judged by the
independent reader of the test suite (`step/testkit.rs`). With curved faces the match is looser, because
a true cylinder (or sphere, cone, torus, free-form wall) is rounder than the facets of the mesh it was
recognised on, whose corners lie on it: volume and area to 1e-3, the box by the sagitta of a facet of
0.1 radian (the usual angular deflection of an exporter), 0.00125 of the largest radius.

What the 1e-3 is: the CHORD ERROR. A circle meshed in N segments has less area than the circle by
2 pi^2 / (3 N^2): 1e-3 at 80 segments, 1e-2 at 25. A model with many recognised curved faces on a
coarse mesh is therefore near the limit (a boat-shaped part with many curved faces is at 9.9e-4) and the true surfaces may
legitimately differ from the facets by more. A failure of the volume or the area on such a model must
be looked at (how many facets round each curved face, the deviation of the vertices in the face
report, a radius that is a little off moves the volume as well), never ignored and never loosened to
make it pass.

The volume of a shape with free-form walls (surfaces of
extrusion over a B-spline) is that of a tessellation of those walls within 1e-5 of the size
of the shape (the other faces are integrated exactly), because OpenCASCADE's own integral is
off by up to 1e-2 for the walls. A
vertex of the mesh is written as the shortest decimal of its f32 coordinates, so
round design values such as 25.4 come out exact; a corner of several merged planar
faces is the exact intersection of their planes. It also reports how many faces
have holes or more than four edges, which is what merging triangles produced.
Exit status 0 when everything passes.

Big files. A result of 200,000 faces is judged in a few minutes and a few GB: the topology is
counted with OpenCASCADE's own maps (`TopExp.MapShapes`), the faces are visited once, the volume,
the area, the box and the validity are the aggregate calls of the kernel (`BRepGProp`,
`BRepBndLib`, `BRepCheck_Analyzer`), nothing runs in parallel (the server is shared), and the
STEP reader is released as soon as it has made the shape. The one comparison that grows with the
square of the number of faces, how exactly the directions of the faces are parallel or
perpendicular (`--aligned`), is done exactly up to `MAX_PAIRS` pairs of distinct directions
(about 31,000 directions) and is then **skipped, and says so** ("skipped (too big: ...)"), as it
is when millions of pairs are almost aligned (`MAX_CLOSE_PAIRS`): in a model made of thousands
of loose triangles that comparison means nothing anyway, because the normals of the loose
triangles are at every angle, and some pair of them is always within 1e-4 of perpendicular. `--timing` prints, on stderr, the
time of each stage and the peak memory.
"""
import argparse
import gc
import math
import re
import struct
import sys
import time

try:
    from OCP.Bnd import Bnd_Box
    from OCP.BRep import BRep_Builder, BRep_Tool
    from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
    from OCP.BRepBndLib import BRepBndLib
    from OCP.BRepCheck import BRepCheck_Analyzer
    from OCP.BRepGProp import BRepGProp
    from OCP.BRepMesh import BRepMesh_IncrementalMesh
    from OCP.BRepTools import BRepTools
    from OCP.GeomAbs import (
        GeomAbs_BezierCurve,
        GeomAbs_BSplineCurve,
        GeomAbs_BSplineSurface,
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
    from OCP.TopLoc import TopLoc_Location
    from OCP.STEPControl import STEPControl_Reader
    from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_SHELL, TopAbs_SOLID, TopAbs_VERTEX, TopAbs_WIRE
    from OCP.TopExp import TopExp, TopExp_Explorer
    from OCP.TopoDS import TopoDS, TopoDS_Compound

    try:  # the kernel's TopTools_IndexedMapOfShape: OpenCASCADE 8 (cadquery-ocp 8) keeps it in `collections`
        from OCP.TopTools import TopTools_IndexedMapOfShape as ShapeMap
    except ImportError:
        from OCP.collections import IndexedMap_TopoDS_Shape_TopTools_ShapeMapHasher as ShapeMap
except ImportError:  # the helpers below work without OpenCASCADE (scripts/test_verify_step.py)
    HAVE_OCC = False
else:
    HAVE_OCC = True

MM_PER_UNIT = {"um": 0.001, "mm": 1.0, "cm": 10.0, "m": 1000.0, "in": 25.4, "ft": 304.8}

# Two directions are "meant" to be parallel or perpendicular when the smaller of the sine of the
# angle between them and the cosine of it is below this.
RELATION_LIMIT = 1e-4
# The most pairs of directions that are compared (exactly). The number of pairs grows with the square
# of the number of distinct directions: 5e8 is about 31,000 directions, 4 seconds for random ones
# with numpy (7 ns a pair). Above it the comparison is skipped and the output says so.
MAX_PAIRS = 500_000_000
# Without numpy only a few pairs are affordable (pure Python, about 3 microseconds each).
MAX_PAIRS_WITHOUT_NUMPY = 2_000_000
# The pairs that numpy cannot rule out (close to parallel or to perpendicular) are measured one by one
# in Python, 3 microseconds each: random directions leave 1 pair in 10,000, but a set in which many
# normals are almost on an axis would leave millions, and thousands of nearly parallel normals would
# take hours, so beyond this many (15 s) the comparison is skipped as well.
MAX_CLOSE_PAIRS = 5_000_000
# Up to this many pairs the plain double loop is used (it is what the checks were written with).
PLAIN_PAIRS = 200_000
# One block of the comparison holds about this many numbers (8 bytes each).
BLOCK = 4_000_000
# A curved face is listed (its radius, axis...) for each of the first so many of its kind; the rest is counted.
LISTED = 200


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


def f32_spacing(value):
    """The distance from `value` to the next f32 number: the unit in the last place of an f32 of that
    size (2^-23 at 1, 2^-14 at 604). Rounding a number to an f32 is off by half of it at most."""
    if value == 0:
        return 2.0**-149  # the smallest f32
    return math.ldexp(1.0, math.frexp(abs(value))[1] - 24)


# Numbers that were rounded to f32 where the largest coordinate of the model lies carry the noise of
# this many units in the last place: the STL holds the f32, the file holds the decimal of the plane or
# the corner that was fitted to them (the same idea as `precision::noise_bound` in the converter).
NOISE_ULPS = 2


def box_tolerance(want, curved_scale=None, unit=1.0):
    """How far the box of the result may be from the box of the STL, in mm. `want` is the box of the
    STL in mm, `unit` the mm of one unit of the STL. The noise of f32 numbers at the largest coordinate
    (NOISE_ULPS units in the last place there: 1.2e-4 mm at 604 mm, where 1.5e-7 of the value, 9.1e-5,
    was too strict for a part 600 mm from the origin), and never less than 1.5e-7 of that coordinate, which is all that a
    model near the origin needs (the file holds the round decimal 25.4 where the STL holds the nearest
    f32, 25.3999996); with curved faces also the sagitta of a facet of 0.1 radian, 0.00125 of the
    largest radius (`curved_scale`, None without curved faces)."""
    largest = max(abs(w) for w in want)
    noise = NOISE_ULPS * f32_spacing(largest / unit) * unit
    tolerance = max(1e-9 + 1.5e-7 * largest, noise)
    if curved_scale is not None:
        tolerance += 0.00125 * curved_scale
    return tolerance


def size_limit(has_curved):
    """The relative difference allowed for the volume and the area. Without curved faces the result is
    made of the planes of the mesh and 1e-5 is the noise of its f32 numbers. With curved faces the 1e-3
    is room for the CHORD ERROR: a true cylinder, sphere, cone, torus or free-form wall is rounder than
    the facets of the mesh it was recognised on, whose corners lie on it. A circle meshed in N segments
    has less area than the circle by 2 pi^2 / (3 N^2): 1e-3 at 80 segments, 1e-2 at 25; its perimeter, so
    the side of a prism, by a quarter of that. The more curved faces a model has, and the coarser its
    mesh, the nearer to the limit it is (a boat-shaped part: 9.9e-4); a model whose true surfaces differ from
    its facets by more is not wrong for that, but a failure on a model with many recognised curved
    faces must be looked at (the number of facets round each face, the deviation of the vertices, a
    radius that is a little off moves the volume as much), never ignored and never loosened to pass."""
    return 1e-3 if has_curved else 1e-5


def departure(a, b):
    """How far two directions are from parallel or perpendicular: the smaller of the sine of the
    angle between them and the cosine of it."""
    dot = abs(sum(x * y for x, y in zip(a, b)))
    # The cross product itself: sqrt(1 - dot^2) cannot see below 1.5e-8.
    cross = math.sqrt(
        (a[1] * b[2] - a[2] * b[1]) ** 2 + (a[2] * b[0] - a[0] * b[2]) ** 2 + (a[0] * b[1] - a[1] * b[0]) ** 2
    )
    return min(cross, dot)


_numpy = False  # not looked for yet


def numpy_module():
    """numpy, imported the first time a comparison is big enough to need it (the small ones are
    made pair by pair, as the checks always were, and a run should not pay for the import: 0.1 s);
    None when it is not installed."""
    global _numpy
    if _numpy is False:
        try:
            import numpy
        except ImportError:
            numpy = None
        _numpy = numpy
    return _numpy


class TooBig(Exception):
    """A comparison that has too many pairs to be made (the text says how many, and the limit)."""


def _close_pairs(first, second):
    """The index pairs (i, j) of `first` and `second` (or of `first` with itself, each pair once, when
    `second` is None) whose directions may be within RELATION_LIMIT of parallel or perpendicular: found
    with numpy, block by block, with a margin for rounding (the departure of each is then computed by
    `departure`, so a pair that is not that close is dropped there, and none is missed here)."""
    numpy = numpy_module()
    a = numpy.array(first, dtype=float)
    b = a if second is None else numpy.array(second, dtype=float)
    rows = max(1, BLOCK // max(len(b), 1))
    for start in range(0, len(a), rows):
        stop = min(len(a), start + rows)
        first_column = start if second is None else 0  # the lower triangle was seen by earlier rows
        dots = numpy.abs(a[start:stop] @ b[first_column:].T)
        # perpendicular: |a.b| < 1e-4; parallel: |a x b| < 1e-4, that is |a.b| > 1 - 5e-9
        close = (dots < RELATION_LIMIT + 1e-9) | (dots > 1 - 1e-8)
        i, j = numpy.nonzero(close)
        i += start
        j += first_column
        if second is None:
            keep = j > i
            i, j = i[keep], j[keep]
        yield from zip(i.tolist(), j.tolist())


def _every_pair(first, second):
    """Every pair, one by one: the double loop the checks were written with."""
    for i, a in enumerate(first):
        for b in first[i + 1 :] if second is None else second:
            if b is not a:
                yield a, b


def worst_departure(first, second=None):
    """The largest `departure` below RELATION_LIMIT among the pairs of `first` (each pair once) or,
    when `second` is given, among every a of `first` with every b of `second` that is not `a` itself.
    0.0 when no pair is that close. Exact: small sets are compared pair by pair, large ones are
    narrowed down with numpy and every pair that survives is measured by `departure`.
    Raises TooBig when there are more pairs than MAX_PAIRS (MAX_PAIRS_WITHOUT_NUMPY without numpy)."""
    n = len(first)
    pairs = n * (n - 1) // 2 if second is None else n * len(second)
    fast = pairs > PLAIN_PAIRS and numpy_module() is not None
    if pairs > PLAIN_PAIRS:
        limit = MAX_PAIRS if fast else MAX_PAIRS_WITHOUT_NUMPY
        if pairs > limit:
            missing = "" if fast else " and numpy is not installed"
            raise TooBig(f"{pairs:,} pairs of directions{missing}; at most {limit:,}")
    if not fast:
        candidates = _every_pair(first, second)
    else:
        other = first if second is None else second
        candidates = ((first[i], other[j]) for i, j in _close_pairs(first, second) if other[j] is not first[i])
    worst = 0.0
    measured = 0
    for a, b in candidates:
        measured += 1
        if measured > MAX_CLOSE_PAIRS and pairs > PLAIN_PAIRS:
            raise TooBig(f"more than {MAX_CLOSE_PAIRS:,} pairs of directions are close to parallel or perpendicular")
        off = departure(a, b)
        if off < RELATION_LIMIT:
            worst = max(worst, off)
    return worst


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


def sub_shapes(shape, kind):
    """The distinct sub-shapes of a kind, in the order the explorer meets them, as a kernel map: one
    call counts them all (the map's `Extent()`), and `FindKey(i)` gives the i-th (from 1)."""
    found = ShapeMap()
    TopExp.MapShapes_s(shape, kind, found)
    return found


def compound_of(shapes):
    """The shapes (faces here) as one compound, each with the orientation it has in `shapes`."""
    builder = BRep_Builder()
    compound = TopoDS_Compound()
    builder.MakeCompound(compound)
    for item in shapes:
        builder.Add(compound, item)
    return compound


# The tessellation (mm) that measures the box of the faces on B-spline surfaces (`shape_box`).
BSPLINE_BOX_DEFLECTION = 0.004


def shape_box(shape, faces, bsplines, deflection=BSPLINE_BOX_DEFLECTION):
    """The box of a shape, [xmin, ymin, zmin, xmax, ymax, zmax] in mm. A face on a B-spline surface that has no
    PCURVE (the way `solidify convert --nurbs` writes them) gets from the kernel's exact box the box of the whole
    UV rectangle of its surface, which sticks out of the face, by up to a millimetre or more (a false protrusion
    beyond the STL's box). These faces, `bsplines`, are measured from the nodes of a tessellation instead (they lie
    on the face, so the box can fall short of the true one by the sagitta of a facet, at most `deflection`, and
    never goes beyond it); every other face, from `faces` (all the faces of the shape), by the exact box as before.
    The tessellation is removed again: the volume of the shape must not use it."""
    box = Bnd_Box()
    if not bsplines:
        BRepBndLib.AddOptimal_s(shape, box, False, False)
    else:
        skip = {hash(face) for face in bsplines}
        BRepBndLib.AddOptimal_s(compound_of([face for face in faces if hash(face) not in skip]), box, False, False)
        patches = compound_of(bsplines)
        BRepMesh_IncrementalMesh(patches, deflection, False, 0.5, False)  # not in parallel: the server is shared
        for face in bsplines:
            location = TopLoc_Location()
            mesh = BRep_Tool.Triangulation_s(TopoDS.Face(face), location)
            if mesh is None:  # not tessellated: the exact box of that face, as before
                BRepBndLib.AddOptimal_s(face, box, False, False)
                continue
            transformation = location.Transformation()
            for i in range(1, mesh.NbNodes() + 1):
                box.Add(mesh.Node(i).Transformed(transformation))
        BRepTools.Clean_s(patches)
    low, high = box.CornerMin(), box.CornerMax()
    return [low.X(), low.Y(), low.Z(), high.X(), high.Y(), high.Z()]


def extrusion_volume(shape, walls, deflection):
    """The volume of a shape with free-form walls (surfaces of extrusion over a B-spline): the walls
    from a tessellation within `deflection` (OpenCASCADE's own integral is unreliable for a surface of
    extrusion with hundreds of poles, off by 1e-3 to 1e-2 of the volume; the facets of a mesh this fine
    are off by far less), every other face by the kernel's exact integral. Only the walls are meshed
    and the kernel is asked once, for the whole shape, to use a triangulation where a face has one:
    the volume of the parts of a shape cannot be added (each call measures from the average of the
    corners of what it is given, which is a different point each time, and only the sum over a closed
    shell does not depend on it)."""
    BRepMesh_IncrementalMesh(compound_of(walls), deflection, False, 0.05, False)  # not in parallel: the server is shared
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, props, False, False, True)  # a triangulation where there is one
    return props.Mass()


PREREAD = {}  # STEP path -> its shape, for a process that runs several checks of one file (`check_step.py`) and reads it once


def read_shape(path):
    """The shape of a STEP file, or None when OpenCASCADE cannot read it. Reading it (the transfer of the entities of the file into
    a shape) is a third to a half of what the checks of a big file cost, so a process that runs them all reads it once (PREREAD)."""
    if path in PREREAD:
        return PREREAD[path]
    reader = STEPControl_Reader()
    if reader.ReadFile(path) != IFSelect_RetDone:
        return None
    reader.TransferRoots()
    return reader.OneShape()


def peak_memory_mb():
    """The most memory this process has used so far, in MB (None where the system does not say)."""
    try:
        import resource
    except ImportError:  # Windows
        return None
    peak = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    return peak / (1024 * 1024 if sys.platform == "darwin" else 1024)  # bytes on macOS, KB on Linux


def peak_address_space_mb():
    """The largest address space this process has had, in MB: what `ulimit -v` (hv.sh) counts, and it
    is more than the memory in use (None where the system does not say; Linux has it)."""
    try:
        with open("/proc/self/status") as status:
            for line in status:
                if line.startswith("VmPeak:"):
                    return int(line.split()[1]) / 1024
    except (OSError, ValueError, IndexError):
        pass
    return None


class Clock:
    """With --timing: how long each stage took and the peak memory so far, on stderr (the lines of
    the verdict on stdout stay what the callers read)."""

    def __init__(self, enabled):
        self.enabled = enabled
        self.first = self.last = time.time()

    def lap(self, stage):
        if not self.enabled:
            return
        now = time.time()
        memory, space = peak_memory_mb(), peak_address_space_mb()
        shown = "" if memory is None else f", peak memory {memory:,.0f} MB"
        shown += "" if space is None else f" (address space {space:,.0f} MB)"
        print(f"  [time] {stage}: {now - self.last:.1f} s (total {now - self.first:.1f} s{shown})", file=sys.stderr, flush=True)
        self.last = now


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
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
    parser.add_argument("--bsplines", type=int, help="expected number of faces on B-spline surfaces")
    parser.add_argument("--splines", type=int, help="expected number of B-spline edges (the polylines are not counted)")
    parser.add_argument(
        "--aligned",
        action="store_true",
        help="require the normals of the planes and the axes of the surfaces to be exactly "
        "parallel or perpendicular to one another (1e-11: the file has twelve decimals) where "
        "they are meant to be (within 1e-4)",
    )
    parser.add_argument(
        "--timing",
        action="store_true",
        help="print on stderr how long each stage takes and the peak memory (for big files)",
    )
    args = parser.parse_args()
    if not HAVE_OCC:
        sys.exit("FAIL: OpenCASCADE is not installed here (python3 -m venv venv && venv/bin/pip install cadquery-ocp)")
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(line_buffering=True)  # the lines of a long run appear as they are made
    clock = Clock(args.timing)

    shape = read_shape(args.step)
    if shape is None:
        sys.exit(f"FAIL: OpenCASCADE cannot read {args.step}")
    gc.collect()  # the model of the file (millions of entities for a big one) is no longer needed
    clock.lap("read the STEP file")

    lo, hi, volume, area = stl_facts(read_binary_stl(args.stl))
    scale = MM_PER_UNIT[args.unit]  # OpenCASCADE reports millimetres
    failures = []
    skipped = []
    clock.lap("read the STL")

    def check(label, ok, detail):
        print(f"  [{'ok' if ok else 'FAIL'}] {label}: {detail}")
        if not ok:
            failures.append(label)

    def skip(label, why):
        print(f"  [skipped] {label}: skipped (too big: {why})")
        skipped.append(label)

    face_map, edge_map = sub_shapes(shape, TopAbs_FACE), sub_shapes(shape, TopAbs_EDGE)
    solids, faces = sub_shapes(shape, TopAbs_SOLID).Extent(), face_map.Extent()
    edges, vertices = edge_map.Extent(), sub_shapes(shape, TopAbs_VERTEX).Extent()
    print(f"{args.step}: {solids} solid(s), {faces} faces, {edges} edges, {vertices} vertices")
    check("solids", solids == args.solids, f"{solids} (expected {args.solids})")
    if args.voids is not None:
        voids = sum(count(solid, TopAbs_SHELL) - 1 for solid in unique(shape, TopAbs_SOLID))
        check("voids", voids == args.voids, f"{voids} (expected {args.voids})")
    if args.faces is not None:
        check("faces", faces == args.faces, f"{faces} (expected {args.faces})")
    clock.lap("count the sub-shapes")
    edge_kinds = {}
    polylines = 0
    for i in range(1, edges + 1):
        curve = BRepAdaptor_Curve(TopoDS.Edge(edge_map.FindKey(i)))
        kind = curve.GetType()
        if kind == GeomAbs_BSplineCurve and curve.Degree() == 1:
            polylines += 1  # a POLYLINE of the file (the straight edge of the compact entities), read as a B-spline
        else:
            edge_kinds[kind] = edge_kinds.get(kind, 0) + 1
    splines = edge_kinds.get(GeomAbs_BSplineCurve, 0) + edge_kinds.get(GeomAbs_BezierCurve, 0)
    print(
        f"  edges: {edge_kinds.get(GeomAbs_Line, 0)} lines, {polylines} polylines, "
        f"{edge_kinds.get(GeomAbs_Circle, 0)} circles, {splines} B-splines, "
        f"{edges - polylines - sum(edge_kinds.get(k, 0) for k in (GeomAbs_Line, GeomAbs_Circle)) - splines} other"
    )
    if args.splines is not None:
        check("B-spline edges", splines == args.splines, f"{splines} (expected {args.splines})")
    clock.lap("the kinds of the edges")

    # One pass over the faces: the kind of surface, how many wires and edges, and the direction of the
    # plane or the axis of the surface (distinct ones to 13 decimals; the last face that rounds to a
    # direction gives it).
    planes = other = holed = big = 0
    by_kind = {name: [] for name in ("cylinders", "cones", "tori", "spheres", "extrusions", "bsplines")}
    direction_of = {}
    extrusion_of = {}
    edges_of_face = ShapeMap()
    for i in range(1, faces + 1):
        face = TopoDS.Face(face_map.FindKey(i))
        wires = count(face, TopAbs_WIRE)
        holed += wires > 1
        if wires > 1:
            big += 1
        else:
            edges_of_face.Clear()
            TopExp.MapShapes_s(face, TopAbs_EDGE, edges_of_face)
            big += edges_of_face.Extent() > 4
        surface = BRepAdaptor_Surface(face, False)  # the surface alone: its bounds are not needed
        kind = surface.GetType()
        if kind == GeomAbs_Plane:
            planes += 1
            d = surface.Plane().Axis().Direction()
        elif kind == GeomAbs_Cylinder:
            by_kind["cylinders"].append(face)
            d = surface.Cylinder().Axis().Direction()
        elif kind == GeomAbs_Cone:
            by_kind["cones"].append(face)
            d = surface.Cone().Axis().Direction()
        elif kind == GeomAbs_Torus:
            by_kind["tori"].append(face)
            d = surface.Torus().Axis().Direction()
        elif kind == GeomAbs_Sphere:
            by_kind["spheres"].append(face)
            continue
        elif kind == GeomAbs_BSplineSurface:
            by_kind["bsplines"].append(face)
            continue
        elif kind == GeomAbs_SurfaceOfExtrusion:
            by_kind["extrusions"].append(face)
            d = surface.Direction()
            t = (d.X(), d.Y(), d.Z())
            extrusion_of[tuple(round(x, 13) for x in t)] = t
            continue
        else:
            other += 1
            continue
        t = (d.X(), d.Y(), d.Z())
        direction_of[tuple(round(x, 13) for x in t)] = t
    print(f"  faces with a hole: {holed}; with a hole or more than four edges: {big}")
    clock.lap("one pass over the faces")
    check("valid shape", BRepCheck_Analyzer(shape).IsValid(), "BRepCheck_Analyzer")
    clock.lap("BRepCheck_Analyzer")

    curved = [face for faces_of_kind in by_kind.values() for face in faces_of_kind]
    summary = ", ".join(f"{len(v)} {k}" for k, v in by_kind.items() if v)
    check("surfaces", other == 0, f"{planes} planes, {summary or 'no curved faces'}, {other} other")
    for name in by_kind:
        expected = getattr(args, name)
        if expected is not None:
            check(name, len(by_kind[name]) == expected, f"{len(by_kind[name])} (expected {expected})")

    def scale_of(face):
        """A length that says how big a curved face is (for the box tolerance)."""
        surface = BRepAdaptor_Surface(face, False)
        kind = surface.GetType()
        if kind == GeomAbs_Cylinder:
            return surface.Cylinder().Radius()
        if kind == GeomAbs_Cone:
            return surface.Cone().RefRadius() + 1.0
        if kind == GeomAbs_Torus:
            return surface.Torus().MajorRadius() + surface.Torus().MinorRadius()
        if kind in (GeomAbs_SurfaceOfExtrusion, GeomAbs_BSplineSurface):
            box = Bnd_Box()
            BRepBndLib.Add_s(face, box)
            low, high = box.CornerMin(), box.CornerMax()
            return math.dist((low.X(), low.Y(), low.Z()), (high.X(), high.Y(), high.Z())) / 2
        return surface.Sphere().Radius()

    def listed(name, faces_of_kind, describe):
        """One line for each of the first LISTED faces of a kind, and how many more there are."""
        for face in faces_of_kind[:LISTED]:
            print(describe(face))
        if len(faces_of_kind) > LISTED:
            print(f"    ... and {len(faces_of_kind) - LISTED} more {name} (not listed)")

    def cylinder_line(face):
        c = BRepAdaptor_Surface(face, False).Cylinder()
        a, o = c.Axis().Direction(), c.Location()
        return (
            f"    cylinder r={c.Radius():.6g} axis=({a.X():.3g}, {a.Y():.3g}, {a.Z():.3g}) "
            f"through ({o.X():.6g}, {o.Y():.6g}, {o.Z():.6g})"
        )

    def cone_line(face):
        c = BRepAdaptor_Surface(face, False).Cone()
        return f"    cone half angle {math.degrees(c.SemiAngle()):.6g} deg, r={c.RefRadius():.6g} at its placement"

    def torus_line(face):
        t = BRepAdaptor_Surface(face, False).Torus()
        return f"    torus R={t.MajorRadius():.6g} r={t.MinorRadius():.6g}"

    def sphere_line(face):
        return f"    sphere r={BRepAdaptor_Surface(face, False).Sphere().Radius():.6g}"

    def wall_line(face):
        d = BRepAdaptor_Surface(face, False).Direction()
        return f"    free-form wall along ({d.X():.3g}, {d.Y():.3g}, {d.Z():.3g})"

    listed("cylinders", by_kind["cylinders"], cylinder_line)
    listed("cones", by_kind["cones"], cone_line)
    listed("tori", by_kind["tori"], torus_line)
    listed("spheres", by_kind["spheres"], sphere_line)
    def bspline_line(face):
        s = BRepAdaptor_Surface(face, False)
        return f"    B-spline surface of {s.NbUPoles()} by {s.NbVPoles()} control points, degrees {s.UDegree()} and {s.VDegree()}"

    listed("free-form walls", by_kind["extrusions"], wall_line)
    listed("B-spline faces", by_kind["bsplines"], bspline_line)

    # How exactly the faces that are meant to be parallel or perpendicular are so: for
    # every pair of normals of planes and axes of curved faces, the smaller of the sine of
    # the angle between them and the cosine of it (pairs at any other angle, 1e-4 or more
    # from both, are not meant to be anything).
    # The axes of free-form walls (surfaces of extrusion) are left as fitted, on purpose (the
    # converter does not align them: `regular.rs`), so they are judged apart, at 1e-6.
    directions = list(direction_of.values())
    extrusions = list(extrusion_of.values())
    try:
        worst_relation = worst_departure(directions)
    except TooBig as why:
        worst_relation = None
        print(f"  directions: {len(directions)}; worst departure from parallel or perpendicular: skipped (too big: {why})")
        if args.aligned:
            skip("aligned", str(why))
    else:
        print(f"  directions: {len(directions)}; worst departure from parallel or perpendicular {worst_relation:.2e}")
    worst_extrusion = 0.0
    try:
        worst_extrusion = worst_departure(extrusions, directions + extrusions)
    except TooBig as why:
        worst_extrusion = None
        print(f"  free-form wall axes: {len(extrusions)}; worst departure: skipped (too big: {why}) (left as fitted)")
        if args.aligned:
            skip("free-form axes", str(why))
    else:
        if extrusions:
            print(f"  free-form wall axes: {len(extrusions)}; worst departure {worst_extrusion:.2e} (left as fitted)")
    if args.aligned:
        if worst_relation is not None:
            check("aligned", worst_relation < 1e-11, f"{worst_relation:.2e}")
        if extrusions and worst_extrusion is not None:
            check("free-form axes", worst_extrusion < 1e-6, f"{worst_extrusion:.2e}")
    clock.lap("the faces and their directions")

    got = shape_box(shape, [face_map.FindKey(i) for i in range(1, faces + 1)] if by_kind["bsplines"] else [], by_kind["bsplines"])
    want = [v * scale for v in (*lo, *hi)]
    tolerance = box_tolerance(want, max(scale_of(f) for f in curved) if curved else None, scale)
    worst = max(abs(g - w) for g, w in zip(got, want))
    check(
        "bounding box",
        worst <= tolerance,
        f"worst difference {worst:.2e} mm (allowed {tolerance:.1e}); box {[round(g, 6) for g in got]}",
    )
    clock.lap("the bounding box")

    how = ""
    if by_kind["extrusions"]:
        mass = extrusion_volume(shape, by_kind["extrusions"], 1e-5 * math.dist(got[:3], got[3:]))
        how = " (fine tessellation: the integral is unreliable for free-form walls)"
    else:
        props = GProp_GProps()
        BRepGProp.VolumeProperties_s(shape, props)
        mass = props.Mass()
    # A model turned inside out has a negative signed volume; Solidify turns it around.
    wanted = abs(volume) * scale**3
    rel = abs(mass - wanted) / wanted
    limit = size_limit(bool(curved))
    check("volume", rel < limit, f"{mass:.6f} mm3 vs {wanted:.6f} (relative {rel:.1e}){how}")
    clock.lap("the volume")
    props = GProp_GProps()
    BRepGProp.SurfaceProperties_s(shape, props)
    wanted = area * scale**2
    rel = abs(props.Mass() - wanted) / wanted
    check("area", rel < limit, f"{props.Mass():.6f} mm2 vs {wanted:.6f} (relative {rel:.1e})")
    clock.lap("the area")

    if skipped:
        print(f"  skipped (too big): {', '.join(skipped)}")
    print("PASS" if not failures else f"FAILED: {', '.join(failures)}")
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
