#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""The geometry behind `fusion_compare.py --kit`: why Fusion's Press/Pull works on one flat or cylindrical face of our STEP file
and fails on another.

In the fourth round of the Fusion probe (14 parts, 732 Press/Pull of +-0.1 mm on 366 faces, the program of 24/11/2026) three
classes told the faces apart, and once they were known nothing else did (the shortest edge, the loose triangles, the number of
edges and the curved neighbours added nothing to a logistic regression):

* `F` the face is a FACET (a flat piece of what is a cylinder, torus or cone in the original) or touches one: 19% worked
  (cylinders 3%, planes 22%); `family` tells the facets of a cylinder, torus, cone or sphere from those of a free-form face;
* `X` within two faces of it a joint that should be tangent (the normals of the two faces differ by less than `TANGENT` along
  their edge) is off by `EXACT` or more, and a cone, torus, sphere or free-form face is within two faces too (the corner of a
  chamfer and a fillet, a vertex blend): 65% worked (cylinders 38%). Without such a face a joint off by 0.045 degrees did no harm
  (496 of 496 on a part-41);
* `S` neither: 97% worked (the original files of the same parts: 83%, Fusion's own limit at fillets and tori).

A face is a facet where the original, at the same place, has a face of another kind: the file `NAME__original.step` is next to
`NAME__ours.step` in the kit. The classes take no length: the thresholds are angles.

Needs OpenCASCADE and numpy (`venv/bin/pip install cadquery-ocp numpy`, `doc/building.md`); `classify` and the constants do not.
"""
import math

TANGENT = 1.0  # degrees: faces whose normals differ by less along an edge are one tangent chain to a CAD kernel (a fillet, a blend)
EXACT = 1e-5  # degrees: Press/Pull worked on every face whose tangent joints were this exact; above it, at corners with cones, tori or spheres, on 65%
BAD = 0.01  # degrees: of the faces with a joint off by `EXACT` or more, Press/Pull worked on 73% (148 of 204) where the worst was under this and on 12% (11 of 92) from it up (fifth round)
CURVED = ("cone", "torus", "sphere", "bspline", "other")  # kinds that make a corner a blend, which the kernel takes apart to move a face
FREE_FORM = {"bspline", "other", "none"}  # the kinds of face of the original that no cylinder, torus, cone or sphere describes ("none": no face there)

try:
    import numpy as np
    from OCP.BRep import BRep_Tool
    from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
    from OCP.BRepBndLib import BRepBndLib
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
    from OCP.BRepClass import BRepClass_FaceClassifier
    from OCP.BRepExtrema import BRepExtrema_DistShapeShape
    from OCP.BRepGProp import BRepGProp
    from OCP.BRepLProp import BRepLProp_SLProps
    from OCP.BRepMesh import BRepMesh_IncrementalMesh
    from OCP.Bnd import Bnd_Box
    from OCP.GProp import GProp_GProps
    from OCP.GeomAPI import GeomAPI_ProjectPointOnSurf
    from OCP.GeomAbs import GeomAbs_BSplineSurface, GeomAbs_Cone, GeomAbs_Cylinder, GeomAbs_Plane, GeomAbs_Sphere, GeomAbs_Torus
    from OCP.STEPControl import STEPControl_Reader
    from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_IN, TopAbs_REVERSED
    from OCP.TopExp import TopExp
    from OCP.TopLoc import TopLoc_Location
    from OCP.TopoDS import TopoDS
    from OCP.gp import gp_Pnt, gp_Pnt2d

    try:  # OpenCASCADE 8 (cadquery-ocp 8) keeps the indexed maps of shapes in `collections`
        from OCP.TopTools import TopTools_IndexedDataMapOfShapeListOfShape as AncestorMap
        from OCP.TopTools import TopTools_IndexedMapOfShape as ShapeMap
    except ImportError:
        from OCP.collections import IndexedDataMap_TopoDS_Shape_List_TopoDS_Shape_TopTools_ShapeMapHasher as AncestorMap
        from OCP.collections import IndexedMap_TopoDS_Shape_TopTools_ShapeMapHasher as ShapeMap
    HAVE_OCC = True
except ImportError:  # `classify` and the tests of it need no kernel
    HAVE_OCC = False

SURFACES = {}
if HAVE_OCC:
    SURFACES = {GeomAbs_Plane: "plane", GeomAbs_Cylinder: "cylinder", GeomAbs_Cone: "cone", GeomAbs_Torus: "torus", GeomAbs_Sphere: "sphere", GeomAbs_BSplineSurface: "bspline"}


def classify(facts):
    """`F`, `X` or `S` from the facts of `Step.facts`."""
    if facts["facet"] or facts["facet_neighbours"]:
        return "F"
    return "X" if facts["curved_near"] and facts["worst_joint"] >= EXACT else "S"


def family(facts):
    """What the facets of a face of class `F` are in the original: `a` (cylinders, tori, cones, spheres: what the recognition can still
    find), `f` (free-form faces, or nothing there: what only a B-spline surface can follow) or `m` (both)."""
    kinds = set(facts["facet_kinds"])
    return "f" if kinds <= FREE_FORM else "a" if not kinds & FREE_FORM else "m"


class Step:
    """A shape read with OpenCASCADE: its faces, which of them share an edge, where each one is and what is around it."""

    def __init__(self, shape):
        self.shape = shape
        faces = ShapeMap()
        TopExp.MapShapes_s(shape, TopAbs_FACE, faces)
        self.faces = [TopoDS.Face(faces.FindKey(n)) for n in range(1, faces.Extent() + 1)]
        self._index = faces
        self._ancestors = AncestorMap()
        TopExp.MapShapesAndAncestors_s(shape, TopAbs_EDGE, TopAbs_FACE, self._ancestors)
        box = Bnd_Box()
        BRepBndLib.Add_s(shape, box, False)
        self.diagonal = math.dist(box.CornerMin().Coord(), box.CornerMax().Coord())
        self._boxes = np.zeros((len(self.faces), 6))
        for i, face in enumerate(self.faces):
            one = Bnd_Box()
            BRepBndLib.Add_s(face, one, False)
            self._boxes[i] = list(one.CornerMin().Coord()) + list(one.CornerMax().Coord())
        self._memo = {}

    @classmethod
    def read(cls, path):
        reader = STEPControl_Reader()
        if reader.ReadFile(path) != 1:
            raise ValueError("%s: OpenCASCADE cannot read it" % path)
        reader.TransferRoots()
        return cls(reader.OneShape())

    def kind(self, i):
        return SURFACES.get(BRepAdaptor_Surface(self.faces[i], False).GetType(), "other")

    def area(self, i):
        props = GProp_GProps()
        BRepGProp.SurfaceProperties_s(self.faces[i], props)
        return props.Mass()

    def neighbours(self, i):
        """{face: the first edge it shares with face i}; a seam, which a face shares with itself, is no neighbour."""
        if ("n", i) not in self._memo:
            found = {}
            edges = ShapeMap()
            TopExp.MapShapes_s(self.faces[i], TopAbs_EDGE, edges)
            for n in range(1, edges.Extent() + 1):
                edge = TopoDS.Edge(edges.FindKey(n))
                for other in self._ancestors.FindFromKey(edge) if self._ancestors.Contains(edge) else ():
                    j = self._index.FindIndex(other) - 1
                    if j != i:
                        found.setdefault(j, edge)
            self._memo[("n", i)] = found
        return self._memo[("n", i)]

    def edges(self):
        """[(edge, i, j)] for every edge between two different faces i < j (a seam, a free edge and a degenerate edge are none)."""
        found = []
        for n in range(1, self._ancestors.Extent() + 1):
            edge = TopoDS.Edge(self._ancestors.FindKey(n))
            sides = sorted({self._index.FindIndex(f) - 1 for f in self._ancestors.FindFromIndex(n)})
            if len(sides) == 2 and not BRep_Tool.Degenerated_s(edge):
                found.append((edge, *sides))
        return found

    def normal(self, i, point):
        """The outward normal of face i at the point of it nearest to `point`."""
        face = self.faces[i]
        u, v = GeomAPI_ProjectPointOnSurf(gp_Pnt(*point), BRep_Tool.Surface_s(face)).LowerDistanceParameters()
        n = BRepLProp_SLProps(BRepAdaptor_Surface(face, True), u, v, 1, 1e-9).Normal()
        sign = -1.0 if face.Orientation() == TopAbs_REVERSED else 1.0
        return sign * np.array([n.X(), n.Y(), n.Z()])

    def joint(self, i, j):
        """Degrees between the outward normals of faces i and j in the middle of the first edge they share (0 where they are
        tangent, 90 at the corner of a box), or None where a normal is not defined there."""
        key = ("j",) + tuple(sorted((i, j)))
        if key not in self._memo:
            curve = BRepAdaptor_Curve(self.neighbours(i)[j])
            p = curve.Value(0.5 * (curve.FirstParameter() + curve.LastParameter()))
            try:
                dot = float(self.normal(i, (p.X(), p.Y(), p.Z())) @ self.normal(j, (p.X(), p.Y(), p.Z())))
                self._memo[key] = math.degrees(math.acos(max(-1.0, min(1.0, dot))))
            except Exception:  # a pole or a degenerate point of a surface
                self._memo[key] = None
        return self._memo[key]

    def inside(self, i):
        """A point of face i well inside it: the centre of its area if the face holds it, else the first of a grid of its
        parameter box that it does, else (a thin ring, a plate full of holes: no point of the grid is on it) the middle of the
        first triangle of its mesh."""
        if ("p", i) not in self._memo:
            face = self.faces[i]
            surface, adaptor = BRep_Tool.Surface_s(face), BRepAdaptor_Surface(face, True)
            props = GProp_GProps()
            BRepGProp.SurfaceProperties_s(face, props)
            found = None
            projection = GeomAPI_ProjectPointOnSurf(props.CentreOfMass(), surface)
            if projection.NbPoints():
                found = projection.LowerDistanceParameters()
                if BRepClass_FaceClassifier(face, gp_Pnt2d(*found), 1e-9).State() != TopAbs_IN:
                    found = None
            u0, u1, v0, v1 = adaptor.FirstUParameter(), adaptor.LastUParameter(), adaptor.FirstVParameter(), adaptor.LastVParameter()
            for a in (0.5, 0.25, 0.75, 0.125, 0.375, 0.625, 0.875):
                for b in (0.5, 0.25, 0.75, 0.125, 0.375, 0.625, 0.875):
                    if found is None and all(abs(x) < 1e8 for x in (u0, u1, v0, v1)):
                        uv = (u0 + a * (u1 - u0), v0 + b * (v1 - v0))
                        if BRepClass_FaceClassifier(face, gp_Pnt2d(*uv), 1e-9).State() == TopAbs_IN:
                            found = uv
            p = surface.Value(*found) if found else None
            if p is None:
                BRepMesh_IncrementalMesh(face, 0.05 * self.diagonal).Perform()
                mesh = BRep_Tool.Triangulation_s(face, TopLoc_Location())
                if mesh is not None and mesh.NbTriangles():
                    nodes = [mesh.Node(n) for n in mesh.Triangle(1).Get()]
                    p = gp_Pnt(*(sum(getattr(n, axis)() for n in nodes) / 3 for axis in "XYZ"))
            self._memo[("p", i)] = None if p is None else (p.X(), p.Y(), p.Z())
        return self._memo[("p", i)]

    def locate(self, point):
        """(face, distance) of the face nearest to `point`: the boxes of the faces first, then the exact distance to the few
        faces whose box is within `tolerance` of it (the box is widened until one is)."""
        p = np.array(point)
        vertex = BRepBuilderAPI_MakeVertex(gp_Pnt(*point)).Vertex()
        for tolerance in (1e-4, 1e-3, 1e-2, 1e-1):
            slack = tolerance * self.diagonal
            near = np.nonzero(np.all(self._boxes[:, :3] - slack <= p, axis=1) & np.all(self._boxes[:, 3:] + slack >= p, axis=1))[0]
            measured = []
            for j in near:
                d = BRepExtrema_DistShapeShape(vertex, self.faces[j])
                if d.IsDone():
                    measured.append((d.Value(), int(j)))
            if measured:
                return min(measured)[1], min(measured)[0]
        return None, None

    def facts(self, i, original=None):
        """What `classify` needs about face i: `facet` (the kind of the face of the original where this one is, if another; None
        without an original or where it is the same), `facet_neighbours` (the flat faces around it that are facets), `worst_joint` (the largest angle,
        in degrees, below `TANGENT` among the joints of the face and of its neighbours), `curved_near` (a cone, torus, sphere or
        free-form face among the neighbours and theirs) and `facet_kinds` (what the facets of the face and its neighbours are in the original)."""
        around = self.neighbours(i)
        second = [(j, m) for j in around for m in self.neighbours(j) if m != i]
        angles = [self.joint(i, j) for j in around] + [self.joint(j, m) for j, m in second]
        tangent = [a for a in angles if a is not None and a < TANGENT]
        facts = {"kind": self.kind(i), "facet": None, "facet_neighbours": 0, "facet_kinds": [], "worst_joint": max(tangent, default=0.0),
                 "curved_near": any(self.kind(f) in CURVED for f in set(around) | {m for _, m in second})}
        if original is not None:
            of = [(j, self.facet_of(j, original)) for j in around if self.kind(j) == "plane"]
            facts["facet"] = self.facet_of(i, original)
            facts["facet_neighbours"] = sum(1 for _, k in of if k)
            facts["facet_kinds"] = sorted({k for k in [facts["facet"]] + [k for _, k in of] if k})
        return facts

    def facet_of(self, i, original):
        """The kind of the face of the original at the middle of face i if it is not the kind of face i (`none` where the original has
        no face there): face i is a facet of it. None where face i is a face of the original's own kind."""
        if ("f", i) not in self._memo:
            point = self.inside(i)
            twin, _ = original.locate(point) if point else (None, None)
            kind = "none" if twin is None else original.kind(twin)
            self._memo[("f", i)] = None if kind == self.kind(i) else kind
        return self._memo[("f", i)]
