# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""A minimal stand-in for Autodesk Fusion's `adsk` module, only for scripts/test_fusion_probe_flow.py.

It is NOT Fusion and proves nothing about Fusion: it exists to run SolidifyProbe.py from its first line to its last
on a machine without Fusion, so that a misspelt name, a forgotten variable or a wrong flow (a document left open, a
report not written) shows up in a test instead of in the maintainer's afternoon. The names and the way of calling
(centimetres, (ok, value) tuples, RuntimeError for a failure) follow the official API reference; the test
`test_names_exist_in_the_official_stubs` compares every name here with the stubs of Fusion's own `adsk` package.

Members whose name starts with `x_` belong to the fake, not to the API. A body is a block 20 x 20 x 10 mm with a hole
(7 faces, 14 edges), the tests change the rules through `Scenario`.
"""
import math
import os
import sys
import types

CLOCK = {"now": 0.0, "per_feature": 0.0, "per_item": 0.0, "per_find": 0.0}  # the fake clock, and the seconds that adding a feature, reading a face or edge of a collection, and a search by position take on it
STATE = {}


def x_reset(**kw):
    STATE.clear()
    STATE.update({"folder": None, "cancel_after": None, "cancel_reads": 0, "events": 0, "messages": [], "saved": 0, "last_error": (0, ""), "documents": [], "active": None, "scenarios": {}, "feature_calls": [], "reads": {"faces": 0, "edges": 0}, "missing": set(), "distance_cm": 0.001, "measured": []})
    STATE.update(kw)
    CLOCK.update({"now": 0.0, "per_feature": 0.0, "per_item": 0.0, "per_find": 0.0})


class ProcessDied(BaseException):
    """Fusion stopped answering and the maintainer closed it: raised from inside a feature call, it goes through the script's
    `except Exception` and ends the run. Not an Exception on purpose: the script's own handlers must not catch it."""


class Scenario:
    """How a model behaves: `fail(kind, size_mm, curve, length_mm)` gives the error text of a chamfer or fillet that cannot
    be made (or None); `pull_untracked`: Press/Pull changes the body and leaves no feature (the undo cannot work);
    `import_error`: the import raises; `extra_edges`: more degree-1 NURBS edges between planar faces; `attribute_error`:
    the chamfer code raises AttributeError (a mistake of the script, not Fusion's verdict); `error_type`: the class of the
    exception a failing chamfer or fillet raises; `intent`: the design intent of the imported document (a DesignIntentTypes
    value, Part if None) and `intent_fixable`: False if setting it raises; `parametric_error`: switching to a parametric
    design raises; `unreadable_body`: the imported body exists but its volume raises. A feature in an assembly design raises, as in Fusion.
    `delay(kind, size_mm, entity)`: the seconds that this feature takes on the fake clock, besides CLOCK["per_feature"];
    `second_body`: x offset in cm of a copy of the block that is a second body of the document (same tempIds as the first);
    `die(kind, size_mm, entity)`: True makes the call never return: ProcessDied, after `STATE["on_death"]()` (the test saves the
    files as they are at that moment, since a process that dies writes nothing more).
    1.4: `STATE["missing"]` is a set of member names that raise AttributeError on every fake object, as a Fusion without them does;
    `face_chains`: {face index: [indices of its tangent neighbours]} for `tangentiallyConnectedFaces` (each call is counted in `STATE["chain_calls"]`); `assembly`: the file, as a twin, comes
    in as an assembly: an occurrence with no bodies of its own and a child occurrence that has the body; `volume_cm3`: the volume of
    the body (the twin file of a pair gets its own, so that the booleans differ); `fail(kind, ...)` also fails the battery kinds."""

    def __init__(self, fail=None, pull_untracked=False, import_error=None, extra_edges=0, attribute_error=False, health=None, error_type=RuntimeError, intent=None, intent_fixable=True, parametric_error=False, unreadable_body=False, delay=None, die=None, second_body=None, face_chains=None, volume_cm3=None, assembly=False):
        self.face_chains, self.volume_cm3, self.assembly = face_chains or {}, volume_cm3, assembly
        self.unreadable_body, self.delay, self.die, self.second_body = unreadable_body, delay, die, second_body
        self.fail, self.pull_untracked, self.import_error = fail, pull_untracked, import_error
        self.extra_edges, self.attribute_error, self.health, self.error_type = extra_edges, attribute_error, health, error_type
        self.intent, self.intent_fixable, self.parametric_error = intent, intent_fixable, parametric_error


# ---------------------------------------------------------------------------------------------- the model's geometry (cm)


def _block_with_hole(extra_edges=0, volume=None):
    faces = [
        {"s": "plane", "n": (0, 0, 1), "o": (0, 0, 1), "area": 4 - math.pi * 0.09, "pt": (0.2, 0.2, 1), "ne": 5},
        {"s": "plane", "n": (0, 0, -1), "o": (0, 0, 0), "area": 4 - math.pi * 0.09, "pt": (0.2, 0.2, 0), "ne": 5},
        {"s": "plane", "n": (0, -1, 0), "o": (0, 0, 0), "area": 2, "pt": (1, 0, 0.5), "ne": 4},
        {"s": "plane", "n": (1, 0, 0), "o": (2, 0, 0), "area": 2, "pt": (2, 1, 0.5), "ne": 4},
        {"s": "plane", "n": (0, 1, 0), "o": (0, 2, 0), "area": 2, "pt": (1, 2, 0.5), "ne": 4},
        {"s": "plane", "n": (-1, 0, 0), "o": (0, 0, 0), "area": 2, "pt": (0, 1, 0.5), "ne": 4},
        {"s": "cylinder", "o": (1, 1, 0), "axis": (0, 0, 1), "r": 0.3, "area": 2 * math.pi * 0.3, "pt": (1.3, 1, 0.5), "ne": 2},
    ]
    edges = []

    def line(a, b, f):
        edges.append({"c": "line", "a": a, "b": b, "len": math.dist(a, b), "pt": tuple((p + q) / 2 for p, q in zip(a, b)), "f": f})

    corners = [(0, 0), (2, 0), (2, 2), (0, 2)]
    for i in range(4):  # top rim: top face with each side; bottom rim; vertical edges
        (x0, y0), (x1, y1) = corners[i], corners[(i + 1) % 4]
        line((x0, y0, 1), (x1, y1, 1), (0, 2 + i))
    for i in range(4):
        (x0, y0), (x1, y1) = corners[i], corners[(i + 1) % 4]
        line((x0, y0, 0), (x1, y1, 0), (1, 2 + i))
    for i in range(4):
        x, y = corners[i]
        line((x, y, 0), (x, y, 1), (2 + i, 2 + (i - 1) % 4))
    for z, f in ((1, (0, 6)), (0, (1, 6))):
        edges.append({"c": "circle", "center": (1, 1, z), "r": 0.3, "len": 2 * math.pi * 0.3, "pt": (1.3, 1, z), "f": f})
    for k in range(extra_edges):
        edges.append({"c": "nurbs", "deg": 1, "len": 1.0 + k * 0.001, "pt": (0.5 + k * 0.001, 0.0, 0.5), "f": (0, 2)})
    return {"faces": faces, "edges": edges, "volume": 4 - math.pi * 0.09 if volume is None else volume, "area": 2 * (4 - math.pi * 0.09) + 8 + 2 * math.pi * 0.3}


def _shifted(data, dx):
    """The same body moved by dx cm along x: only the points that the script reads (pointOnFace, pointOnEdge) and the place where
    the search finds it move; the rest of the geometry stays as it was, which the tests do not look at."""
    return dict(data, faces=[dict(s, pt=(s["pt"][0] + dx,) + tuple(s["pt"][1:]), dx=dx) for s in data["faces"]], edges=[dict(s, pt=(s["pt"][0] + dx,) + tuple(s["pt"][1:]), dx=dx) for s in data["edges"]])


# ---------------------------------------------------------------------------------------------- enums and values


class Base:
    isValid = True

    def __getattribute__(self, name):
        if name in STATE.get("missing", ()):  # a Fusion that does not have this member
            raise AttributeError("'%s' object has no attribute '%s'" % (type(self).__name__, name))
        return object.__getattribute__(self, name)

    @property
    def objectType(self):
        return "adsk::core::" + type(self).__name__  # the namespace (core or fusion) is not told apart: the tests only compare the class names

    @classmethod
    def cast(cls, arg):
        return arg if isinstance(arg, cls) else None


class SurfaceTypes:
    PlaneSurfaceType, CylinderSurfaceType, ConeSurfaceType, SphereSurfaceType, TorusSurfaceType, EllipticalCylinderSurfaceType, EllipticalConeSurfaceType, NurbsSurfaceType = range(8)


class Curve3DTypes:
    Line3DCurveType, Arc3DCurveType, Circle3DCurveType, Ellipse3DCurveType, EllipticalArc3DCurveType, InfiniteLine3DCurveType, NurbsCurve3DCurveType, Polyline3DCurveType = range(8)


class DocumentTypes:
    FusionDesignDocumentType = 0


class DialogResults:
    DialogError, DialogOK, DialogCancel, DialogYes, DialogNo = -1, 0, 1, 2, 3


class MessageBoxButtonTypes:
    OKButtonType, OKCancelButtonType, RetryCancelButtonType, YesNoButtonType = 0, 1, 2, 3


class MessageBoxIconTypes:
    InformationIconType, WarningIconType = 2, 3


class FeatureHealthStates:
    HealthyFeatureHealthState, WarningFeatureHealthState, ErrorFeatureHealthState, SuppressedFeatureHealthState, RolledBackFeatureHealthState, UnknownFeatureHealthState = range(6)


class DesignTypes:
    DirectDesignType, ParametricDesignType = 0, 1


class DesignIntentTypes:
    PartDesignIntentType, AssemblyDesignIntentType, HybridDesignIntentType = 0, 1, 2


class CalculationAccuracy:
    LowCalculationAccuracy, MediumCalculationAccuracy, HighCalculationAccuracy, VeryHighCalculationAccuracy = range(4)


class BooleanTypes:
    DifferenceBooleanType, IntersectionBooleanType, UnionBooleanType = range(3)


class BRepEntityTypes:
    BRepBodyEntityType, BRepFaceEntityType, BRepEdgeEntityType, BRepVertexEntityType = range(4)


class FeatureOperations:
    JoinFeatureOperation, CutFeatureOperation, IntersectFeatureOperation, NewBodyFeatureOperation, NewComponentFeatureOperation = range(5)


class Point3D(Base):
    def __init__(self, x, y, z):
        self.x, self.y, self.z = x, y, z

    @staticmethod
    def create(x, y, z):
        return Point3D(x, y, z)

    def distanceTo(self, point):
        return math.dist((self.x, self.y, self.z), (point.x, point.y, point.z))


class Vector3D(Base):
    def __init__(self, x, y, z):
        self.x, self.y, self.z = x, y, z

    @staticmethod
    def create(x, y, z):
        return Vector3D(x, y, z)


class ValueInput(Base):
    @staticmethod
    def createByReal(value):
        v = ValueInput()
        v.realValue = value
        return v


class ObjectCollection(Base):
    def __init__(self):
        self.items = []

    @staticmethod
    def create():
        return ObjectCollection()

    def add(self, item):
        self.items.append(item)
        return True

    @property
    def count(self):
        return len(self.items)

    def item(self, index):
        return self.items[index]


class BoundingBox3D(Base):
    def __init__(self, lo, hi):
        self.minPoint, self.maxPoint = Point3D(*lo), Point3D(*hi)


# ---------------------------------------------------------------------------------------------- curves and surfaces


class Curve3D(Base):
    @property
    def evaluator(self):
        return CurveEvaluator3D(self)


class Circle3D(Curve3D):
    def __init__(self, spec):
        self.curveType, self.center, self.normal, self.radius, self.x_spec = Curve3DTypes.Circle3DCurveType, Point3D(*spec["center"]), Vector3D(0, 0, 1), spec["r"], spec


class Arc3D(Circle3D):
    pass


class Line3D(Curve3D):
    def __init__(self, spec):
        self.curveType, self.startPoint, self.endPoint, self.x_spec = Curve3DTypes.Line3DCurveType, Point3D(*spec["a"]), Point3D(*spec["b"]), spec


class NurbsCurve3D(Curve3D):
    def __init__(self, spec):
        self.curveType, self.degree, self.x_spec = Curve3DTypes.NurbsCurve3DCurveType, spec["deg"], spec


class CurveEvaluator3D(Base):
    def __init__(self, curve):
        self.x_spec = curve.x_spec

    def getParameterExtents(self):
        return True, 0.0, 1.0

    def getPointAtParameter(self, parameter):
        s = self.x_spec
        if s["c"] == "line":
            return True, Point3D(*(a + parameter * (b - a) for a, b in zip(s["a"], s["b"])))
        if s["c"] == "circle":
            cx, cy, cz = s["center"]
            return True, Point3D(cx + s["r"] * math.cos(2 * math.pi * parameter), cy + s["r"] * math.sin(2 * math.pi * parameter), cz)
        return True, Point3D(*s["pt"])

    def getEndPoints(self):
        s = self.x_spec
        if s["c"] == "line":
            return True, Point3D(*s["a"]), Point3D(*s["b"])
        return True, Point3D(*s["pt"]), Point3D(*s["pt"])


class Surface(Base):
    @property
    def evaluator(self):
        return SurfaceEvaluator(self)


class Plane(Surface):
    def __init__(self, spec):
        self.surfaceType, self.origin, self.normal = SurfaceTypes.PlaneSurfaceType, Point3D(*spec["o"]), Vector3D(*spec["n"])


class Cylinder(Surface):
    def __init__(self, spec):
        self.surfaceType, self.origin, self.axis, self.radius = SurfaceTypes.CylinderSurfaceType, Point3D(*spec["o"]), Vector3D(*spec["axis"]), spec["r"]


class Cone(Surface):
    pass


class Sphere(Surface):
    pass


class Torus(Surface):
    pass


class SurfaceEvaluator(Base):
    def __init__(self, surface):
        self.x_surface = surface

    def getNormalAtPoint(self, point):
        s = self.x_surface
        if isinstance(s, Plane):
            return True, Vector3D(s.normal.x, s.normal.y, s.normal.z)
        return True, Vector3D(point.x - s.origin.x, point.y - s.origin.y, 0.0)


# ---------------------------------------------------------------------------------------------- the document


class BRepFace(Base):
    def __init__(self, body, index):
        self.x_body, self.x_index, self.x_spec = body, index, body.x_data["faces"][index]
        self.tempId = index + 1
        self.pointOnFace = self.centroid = Point3D(*self.x_spec["pt"])

    @property
    def area(self):
        if self.x_index in STATE.get("area_fails", ()):  # `STATE["area_fails"]`: indices of faces that Fusion cannot measure (round 9: getEntityArea ... InternalValidationError)
            raise RuntimeError("2 : InternalValidationError : Ns::ASMInterface::getEntityArea((ENTITY*)asmFace, res, achieved_precision)")
        return self.x_spec["area"]

    @property
    def geometry(self):
        return Plane(self.x_spec) if self.x_spec["s"] == "plane" else Cylinder(self.x_spec)

    @property
    def tangentiallyConnectedFaces(self):
        STATE["chain_calls"] = STATE.get("chain_calls", 0) + 1
        return _List([BRepFace(self.x_body, j) for j in self.x_body.x_doc.x_scenario.face_chains.get(self.x_index, [])])

    @property
    def edges(self):
        return _Count(self.x_spec["ne"])


class _Count:
    def __init__(self, n):
        self.count = n


class BRepEdge(Base):
    def __init__(self, body, index):
        self.x_body, self.x_index, self.x_spec = body, index, body.x_data["edges"][index]
        self.tempId = index + 1
        self.length = self.x_spec["len"]
        self.pointOnEdge = Point3D(*self.x_spec["pt"])
        self.isTolerant, self.tolerance = False, 0.0

    @property
    def geometry(self):
        c = self.x_spec["c"]
        return {"line": Line3D, "circle": Circle3D, "nurbs": NurbsCurve3D}[c](self.x_spec)

    @property
    def evaluator(self):
        return CurveEvaluator3D(self.geometry)

    @property
    def faces(self):
        return _List([BRepFace(self.x_body, i) for i in self.x_spec["f"]])

    @property
    def tangentiallyConnectedEdges(self):
        c = ObjectCollection()
        c.add(self)
        return c


class _List:
    def __init__(self, items):
        self.items = items

    @property
    def count(self):
        return len(self.items)

    def item(self, i):
        return self.items[i]


class BRepFaces(_List):
    def __init__(self, body):
        self.x_body = body

    @property
    def count(self):
        return len(self.x_body.x_data["faces"]) + self.x_body.x_doc.x_delta("faces")

    def item(self, i):
        CLOCK["now"] += CLOCK["per_item"]
        STATE["reads"]["faces"] += 1
        return BRepFace(self.x_body, min(i, len(self.x_body.x_data["faces"]) - 1))


class BRepEdges(BRepFaces):
    @property
    def count(self):
        return len(self.x_body.x_data["edges"]) + self.x_body.x_doc.x_delta("edges")

    def item(self, i):
        CLOCK["now"] += CLOCK["per_item"]
        STATE["reads"]["edges"] += 1
        return BRepEdge(self.x_body, min(i, len(self.x_body.x_data["edges"]) - 1))


_BOX = (2.0, 2.0, 1.0)  # cm: the block of the fake


def _on_face(spec, p, tol):
    p = (p[0] - spec.get("dx", 0.0),) + tuple(p[1:])
    x, y, z = p
    inside = all(-tol <= v <= m + tol for v, m in zip(p, _BOX))
    if spec["s"] == "cylinder":
        return inside and abs(math.hypot(x - spec["o"][0], y - spec["o"][1]) - spec["r"]) <= tol
    on_plane = abs(sum(n * (v - o) for n, v, o in zip(spec["n"], p, spec["o"]))) <= tol
    return on_plane and inside and not (spec["n"][2] != 0 and math.hypot(x - 1, y - 1) < 0.3 - tol)  # the hole is not part of the top and bottom faces


def _on_edge(spec, p, tol):
    p = (p[0] - spec.get("dx", 0.0),) + tuple(p[1:])
    if spec["c"] == "line":
        a, b = spec["a"], spec["b"]
        ab = [q - r for q, r in zip(b, a)]
        t = max(0.0, min(1.0, sum((v - r) * d for v, r, d in zip(p, a, ab)) / sum(d * d for d in ab)))
        return math.dist(p, [r + t * d for r, d in zip(a, ab)]) <= tol
    if spec["c"] == "circle":
        return abs(math.hypot(p[0] - spec["center"][0], p[1] - spec["center"][1]) - spec["r"]) <= tol and abs(p[2] - spec["center"][2]) <= tol
    return math.dist(p, spec["pt"]) <= tol


class BRepBody(Base):
    def __init__(self, doc, component, data):
        self.x_doc, self.x_data, self.parentComponent, self.name, self.isSolid = doc, data, component, "Body1", True

    @property
    def volume(self):
        if self.x_doc.x_scenario.unreadable_body:
            raise RuntimeError("3 : the body has no valid shell")
        return self.x_data["volume"] + self.x_doc.x_delta("volume")

    @property
    def area(self):
        return self.x_data["area"]

    @property
    def faces(self):
        return BRepFaces(self)

    @property
    def edges(self):
        return BRepEdges(self)

    @property
    def preciseBoundingBox(self):
        return BoundingBox3D((0, 0, 0), (2, 2, 1))

    @property
    def shells(self):
        return _List([BRepShell()])

    @property
    def lumps(self):
        return _List([object()])

    @property
    def vertices(self):
        return _List([BRepVertex(x, y, z) for x in (0, 2) for y in (0, 2) for z in (0, 1)])

    def getPhysicalProperties(self, accuracy=CalculationAccuracy.LowCalculationAccuracy):
        return PhysicalProperties(self.volume, self.area, accuracy)


class BRepShell(Base):
    isClosed = True


class BRepVertex(Base):
    def __init__(self, x, y, z):
        self.geometry, self.tempId = Point3D(x, y, z), int(x * 100 + y * 10 + z)


class PhysicalProperties(Base):
    def __init__(self, volume, area, accuracy):
        self.volume, self.area, self.accuracy, self.centerOfMass = volume, area, accuracy, Point3D(1, 1, 0.5)

    def getPrincipalMomentsOfInertia(self):
        return True, 1.0, 2.0, 3.0


class BRepBodies(_List):
    def __init__(self, component):
        self.x_component = component

    @property
    def count(self):
        return len(self.x_component.x_doc.x_bodies) + self.x_component.x_doc.x_delta("bodies")

    def item(self, i):
        bodies = self.x_component.x_doc.x_bodies
        return BRepBody(self.x_component.x_doc, self.x_component, bodies[min(i, len(bodies) - 1)])


class Feature(Base):
    def __init__(self, doc, kind, dvol, dfaces, dedges, health, message, dbodies=0):
        self.x_doc, self.x_kind, self.x_delta = doc, kind, {"volume": dvol, "faces": dfaces, "edges": dedges, "bodies": dbodies}
        self.name, self.healthState, self.errorOrWarningMessage = kind + "1", health, message

    def deleteMe(self):
        if self in self.x_doc.x_features:
            self.x_doc.x_features.remove(self)
        return True


class _FeatureCollection(Base):
    def __init__(self, component, kind):
        self.x_component, self.x_kind = component, kind

    def x_apply(self, scenario, volume_cm3, dfaces, dedges, curve="", length_mm=0.0, size_mm=0.0, entity=None, kind=None, dbodies=0):
        doc = self.x_component.x_doc
        kind = kind or self.x_kind
        STATE["feature_calls"].append((kind, size_mm))
        CLOCK["now"] += CLOCK["per_feature"] + (scenario.delay(kind, size_mm, entity) if scenario.delay else 0.0)
        if scenario.die and scenario.die(kind, size_mm, entity):
            STATE["on_death"]()
            raise ProcessDied()
        if doc.x_design.designIntent == DesignIntentTypes.AssemblyDesignIntentType:
            STATE["last_error"] = (3, "modelling is not allowed in an assembly design")
            raise RuntimeError("3 : modelling is not allowed in an assembly design")
        if scenario.attribute_error and self.x_kind == "chamfer":
            raise AttributeError("'NoneType' object has no attribute 'chamferEdgeSets'")
        message = scenario.fail(kind, size_mm, curve, length_mm) if scenario.fail and kind != "pull" else None
        if message:
            STATE["last_error"] = (3, message)
            raise scenario.error_type("3 : " + message)
        feature = (ExtrudeFeature if kind in ("hole", "box") else Feature)(doc, kind, volume_cm3, dfaces, dedges, scenario.health if scenario.health is not None else FeatureHealthStates.HealthyFeatureHealthState, "", dbodies)
        if kind == "pull" and scenario.pull_untracked:
            doc.x_untracked.append(feature)  # changes the body, and nothing in the timeline can take it back
            return None
        doc.x_features.append(feature)
        return feature


class _EdgeInput(Base):
    def __init__(self):
        self.edges, self.size_cm = None, 0.0

    @property
    def chamferEdgeSets(self):
        return self

    @property
    def edgeSetInputs(self):
        return self

    def addEqualDistanceChamferEdgeSet(self, edges, distance, isTangentChain):
        self.edges, self.size_cm = edges, distance.realValue
        return True

    def addConstantRadiusEdgeSet(self, entities, radius, isTangentChain):
        self.edges, self.size_cm = entities, radius.realValue
        return self


class ChamferFeatures(_FeatureCollection):
    def createInput2(self):
        return _EdgeInput()

    def add(self, feature_input):
        edge = feature_input.edges.item(0)
        mm = feature_input.size_cm * 10
        return self.x_apply(self.x_component.x_doc.x_scenario, -0.5 * feature_input.size_cm**2 * edge.length, 1, 2, edge.x_spec["c"], edge.length * 10, mm, edge)


class FilletFeatures(_FeatureCollection):
    def createInput(self):
        return _EdgeInput()

    def add(self, feature_input):
        edge = feature_input.edges.item(0)
        mm = feature_input.size_cm * 10
        return self.x_apply(self.x_component.x_doc.x_scenario, -(1 - math.pi / 4) * feature_input.size_cm**2 * edge.length, 1, 2, edge.x_spec["c"], edge.length * 10, mm, edge)


class OffsetFacesFeatures(_FeatureCollection):
    def createInput(self, faces, distance):
        i = _EdgeInput()
        i.edges, i.size_cm = _List(list(faces)), distance.realValue
        return i

    def add(self, feature_input):
        face = feature_input.edges.item(0)
        return self.x_apply(self.x_component.x_doc.x_scenario, face.area * feature_input.size_cm, 0, 0, size_mm=feature_input.size_cm * 10, entity=face)


class ExtrudeFeature(Feature):
    @property
    def bodies(self):
        return _List([self.x_doc.x_root.bRepBodies.item(0)])


class _Input(Base):
    """The input of a battery feature or of an extrusion: it keeps what the script gives it and says yes to what is set."""

    def __init__(self, kind, *args):
        self.x_kind, self.x_args = kind, args

    def setSingleAngle(self, isSymmetric, angle):
        return True

    def setToNonUniform(self, xScale, yScale, zScale):
        self.x_scale = (xScale.realValue, yScale.realValue, zScale.realValue)
        return True

    def setSymmetricExtent(self, distance, isFullLength):
        return True


# kind: (volume change in cm3 as a fraction of the body's, faces, edges, bodies): what the fake says that each operation of the battery does
_BATTERY = {"shell": (-0.3, 1, 4, 0), "draft": (0.0, 0, 0, 0), "split_face": (0.0, 1, 1, 0), "hole": (-0.05, 2, 2, 0), "scale": (0.0, 0, 0, 0), "mirror": (0.0, 0, 0, 1), "split_body": (-0.5, 0, 0, 1), "box": (0.0, 0, 0, 0), "combine_cut": (-0.2, 2, 4, 0), "combine_join": (0.15, 2, 4, 0), "combine_intersect": (-0.8, 2, 4, 0)}


class _BatteryFeatures(_FeatureCollection):
    def createInput(self, *args):
        if self.x_kind == "shell":  # the tangent chain flag of each call
            STATE.setdefault("shells", []).append(args[1])
        if self.x_kind == "draft":  # (the face's normal, the pull plane's normal): a draft whose two are parallel is refused by Fusion
            STATE.setdefault("drafts", []).append((args[0][0].x_spec["n"], (args[1].geometry.normal.x, args[1].geometry.normal.y, args[1].geometry.normal.z)))
        return _Input(self.x_kind, *args)

    def createInput2(self, *args):
        return _Input(self.x_kind, *args)

    def add(self, feature_input):
        kind = self.x_kind
        if kind == "combine":
            kind = {FeatureOperations.CutFeatureOperation: "combine_cut", FeatureOperations.JoinFeatureOperation: "combine_join", FeatureOperations.IntersectFeatureOperation: "combine_intersect"}[feature_input.operation]
        fraction, dfaces, dedges, dbodies = _BATTERY[kind]
        doc = self.x_component.x_doc
        return self.x_apply(doc.x_scenario, fraction * doc.x_bodies[0]["volume"], dfaces, dedges, kind=kind, dbodies=dbodies)


class ExtrudeFeatures(Base):
    def __init__(self, component):
        self.x_component = component

    def addSimple(self, profile, distance, operation):
        doc = self.x_component.x_doc
        if operation == FeatureOperations.NewBodyFeatureOperation:
            doc.x_bodies = [{"faces": [], "edges": [], "volume": 4.0, "area": 16.0}]
        else:
            doc.x_bodies = [_block_with_hole()]
        return Feature(doc, "extrude", 0.0, 0, 0, FeatureHealthStates.HealthyFeatureHealthState, "")

    def createInput(self, profile, operation):
        feature_input = _Input("extrude", profile, operation)
        feature_input.operation = operation
        return feature_input

    def add(self, feature_input):
        kind = "box" if feature_input.operation == FeatureOperations.NewBodyFeatureOperation else "hole"
        return _BatteryFeatures(self.x_component, kind).add(feature_input)


class Features(Base):
    def __init__(self, component):
        self.chamferFeatures = ChamferFeatures(component, "chamfer")
        self.filletFeatures = FilletFeatures(component, "fillet")
        self.offsetFacesFeatures = OffsetFacesFeatures(component, "pull")
        self.extrudeFeatures = ExtrudeFeatures(component)
        for name, kind in (("shellFeatures", "shell"), ("draftFeatures", "draft"), ("splitFaceFeatures", "split_face"), ("splitBodyFeatures", "split_body"), ("combineFeatures", "combine"), ("scaleFeatures", "scale"), ("mirrorFeatures", "mirror")):
            setattr(self, name, _BatteryFeatures(component, kind))


class _Profiles:
    def item(self, i):
        return object()


class _SketchCurves:
    def __init__(self):
        self.sketchLines = self.sketchCircles = self

    def addTwoPointRectangle(self, a, b):
        return None

    def addByCenterRadius(self, center, radius):
        return None


class SketchLine(Base):
    pass


class SketchCircle(Base):
    pass


class Sketch(Base):
    def __init__(self):
        self.sketchCurves, self.profiles = _SketchCurves(), _Profiles()

    def modelToSketchSpace(self, modelCoordinate):
        return modelCoordinate

    def intersectWithSketchPlane(self, entities):
        return [SketchLine(), SketchLine(), SketchLine(), SketchLine(), SketchCircle()]  # a block with a hole, cut across

    def projectCutEdges(self, body):
        c = ObjectCollection()
        for e in (SketchLine(), SketchLine(), SketchLine(), SketchLine(), SketchCircle()):
            c.add(e)
        return c

    def project2(self, entities, isLinked):
        return [SketchCircle(), SketchCircle()]  # the two rims of the hole

    def project(self, entity):
        return [SketchCircle(), SketchCircle()]


class Sketches(Base):
    def add(self, plane, occurrenceForCreation=None):
        return Sketch()


class ConstructionPlane(Base):
    def __init__(self, origin, normal):
        self.geometry = _PlaneGeometry(origin, normal)


class _PlaneGeometry(Plane):
    def __init__(self, origin, normal):
        self.surfaceType, self.origin, self.normal = SurfaceTypes.PlaneSurfaceType, Point3D(*origin), Vector3D(*normal)


class ConstructionPlanes(Base):
    def __init__(self, component):
        self.x_component = component

    def createInput(self, occurrence=None):
        return _PlaneInput()

    def add(self, plane_input):
        doc = self.x_component.x_doc
        doc.x_features.append(Feature(doc, "plane", 0.0, 0, 0, FeatureHealthStates.HealthyFeatureHealthState, ""))
        n = plane_input.base.geometry.normal
        return ConstructionPlane(tuple(c * plane_input.offset for c in (n.x, n.y, n.z)), (n.x, n.y, n.z))


class _PlaneInput(Base):
    def setByOffset(self, planarEntity, offset):
        self.base, self.offset = planarEntity, offset.realValue
        return True


class Component(Base):
    def __init__(self, doc):
        self.x_doc, self.entityToken, self.features, self.sketches, self.xYConstructionPlane = doc, "root", Features(self), Sketches(), ConstructionPlane((0, 0, 0), (0, 0, 1))
        self.yZConstructionPlane, self.xZConstructionPlane, self.constructionPlanes = ConstructionPlane((0, 0, 0), (1, 0, 0)), ConstructionPlane((0, 0, 0), (0, -1, 0)), ConstructionPlanes(self)

    def findBRepUsingPoint(self, point, entityType, proximityTolerance=-1.0, visibleEntitiesOnly=False):
        """The faces or edges of every body of the component at the point (cm) within the tolerance."""
        tol = proximityTolerance if proximityTolerance > 0 else 1e-4
        p = (point.x, point.y, point.z)
        STATE.setdefault("finds", []).append((p, proximityTolerance))  # what the script asked, in cm: a test looks at the units
        CLOCK["now"] += CLOCK["per_find"]
        found = ObjectCollection()
        for data in self.x_doc.x_bodies:
            body = BRepBody(self.x_doc, self, data)
            if entityType == BRepEntityTypes.BRepFaceEntityType:
                for i, spec in enumerate(data["faces"]):
                    if _on_face(spec, p, tol):
                        found.add(BRepFace(body, i))
            else:
                for i, spec in enumerate(data["edges"]):
                    if _on_edge(spec, p, tol):
                        found.add(BRepEdge(body, i))
        return found

    @property
    def bRepBodies(self):
        return BRepBodies(self)


class Components(_List):
    def __init__(self, doc):
        self.x_doc = doc

    @property
    def count(self):
        return 1  # Fusion may or may not list the root here: the script must not count its bodies twice

    def item(self, i):
        return self.x_doc.x_root


class TimelineObject(Base):
    def __init__(self, feature):
        self.name, self.healthState, self.errorOrWarningMessage = feature.name, feature.healthState, feature.errorOrWarningMessage


class Timeline(Base):
    def __init__(self, doc):
        self.x_doc = doc

    @property
    def count(self):
        return len(self.x_doc.x_features)

    @property
    def markerPosition(self):
        return self.x_marker

    @markerPosition.setter
    def markerPosition(self, value):
        self.x_marker = value

    def item(self, i):
        return TimelineObject(self.x_doc.x_features[i])

    def deleteAllAfterMarker(self):
        del self.x_doc.x_features[self.x_marker :]
        return True


class _Units:
    defaultLengthUnits = "mm"


class Design(Base):
    def __init__(self, doc):
        self.x_doc = doc
        scenario = doc.x_scenario
        self._type, self._intent, self.unitsManager = DesignTypes.DirectDesignType, DesignIntentTypes.PartDesignIntentType if scenario.intent is None else scenario.intent, _Units()
        self.rootComponent, self.allComponents = doc.x_root, Components(doc)

    @property
    def designType(self):
        return self._type

    @designType.setter
    def designType(self, value):
        if value == DesignTypes.ParametricDesignType and self.x_doc.x_scenario.parametric_error:
            raise RuntimeError("3 : the design cannot capture history")
        self._type = value

    @property
    def designIntent(self):
        return self._intent

    @designIntent.setter
    def designIntent(self, value):
        if not self.x_doc.x_scenario.intent_fixable:
            raise RuntimeError("3 : the design intent cannot be changed")
        self._intent = value

    @property
    def timeline(self):
        if self.designType != DesignTypes.ParametricDesignType:
            raise RuntimeError("no timeline in a direct design")
        return doc_timeline(self.x_doc)

    @property
    def exportManager(self):
        return ExportManager(self.x_doc)

    def createInterferenceInput(self, entities):
        return _Input("interference", entities)

    def analyzeInterference(self, input):
        if STATE.get("interference_none"):  # round 9: None for 24 of 48 pairs, where the boolean intersection of the same two bodies fails
            return None
        volumes = [min(input.x_args[0].item(i).volume for i in range(input.x_args[0].count))]
        return InterferenceResults([InterferenceResult(TempBody(v, 6)) for v in volumes])


class InterferenceResult(Base):
    def __init__(self, body):
        self.interferenceBody = body


class InterferenceResults(_List):
    pass


class TempBody(Base):
    """A temporary body (TemporaryBRepManager): a volume, an area, and the counts that the checks read."""

    def __init__(self, volume, faces, area=1.0):
        self.volume, self.area, self.faces, self.lumps = volume, area, _Count(faces), _Count(1)


class TemporaryBRepManager(Base):
    @staticmethod
    def get():
        return TemporaryBRepManager()

    def copy(self, body):
        return TempBody(body.volume, body.faces.count, body.area)

    def booleanOperation(self, targetBody, toolBody, booleanType):
        a, b = targetBody.volume, toolBody.volume
        targetBody.volume = {BooleanTypes.IntersectionBooleanType: min(a, b), BooleanTypes.DifferenceBooleanType: max(a - b, 0.0), BooleanTypes.UnionBooleanType: max(a, b)}[booleanType]
        return True


class ExportManager(Base):
    def __init__(self, doc):
        self.x_doc = doc

    def createSTEPExportOptions(self, filename, geometry=None):
        return _Input("export", filename)

    def execute(self, exportOptions):
        STATE.setdefault("exports", []).append(len(self.x_doc.x_features))  # what the export carries away: the features that the document has when it runs
        if STATE.get("export_fails"):
            return False
        with open(exportOptions.x_args[0], "wb") as f:
            f.write(b"ISO-10303-21;")
        return True


class MeasureResults(Base):
    def __init__(self, value):
        self.value = value


class MeasureManager(Base):
    def measureMinimumDistance(self, geometryOne, geometryTwo):
        STATE["measured"].append((type(geometryOne).__name__, type(geometryTwo).__name__))
        return MeasureResults(STATE["distance_cm"])


class Occurrence(Base):
    def __init__(self, doc, bodies, children=()):
        self.x_doc, self.bRepBodies, self.childOccurrences, self.x_feature = doc, _List(bodies), _List(list(children)), Feature(doc, "import", 0.0, 0, 0, FeatureHealthStates.HealthyFeatureHealthState, "")
        doc.x_features.append(self.x_feature)

    def deleteMe(self):
        self.x_feature.deleteMe()
        return True


def doc_timeline(doc):
    if not hasattr(doc, "x_timeline"):
        doc.x_timeline = Timeline(doc)
    return doc.x_timeline


class _Products:
    def __init__(self, design):
        self.x_design = design

    def itemByProductType(self, name):
        return self.x_design if name == "DesignProductType" else None


class Document(Base):
    def __init__(self, name, scenario, data):
        self.name, self.x_scenario, self.x_features, self.x_untracked, self.x_closed = name, scenario, [], [], False
        self.x_bodies = [data] if data else []
        self.x_root = Component(self)
        self.x_design = Design(self)
        self.products = _Products(self.x_design)
        self.isModified = False

    def x_delta(self, key):
        return sum(f.x_delta[key] for f in self.x_features + self.x_untracked)

    def close(self, saveChanges):
        if saveChanges:
            STATE["saved"] += 1
        self.x_closed = True
        STATE.setdefault("trace", []).append("document.close")
        STATE["documents"].remove(self)
        STATE["active"] = STATE["documents"][-1] if STATE["documents"] else None
        return True

    def activate(self):
        STATE["active"] = self
        return True

    def save(self, description):
        STATE["saved"] += 1  # the script must never get here

    def saveAs(self, *args):
        STATE["saved"] += 1


class Documents(Base):
    @property
    def count(self):
        return len(STATE["documents"])

    def item(self, i):
        return STATE["documents"][i]

    def add(self, documentType, visible=True, options=None):
        STATE.setdefault("trace", []).append("documents.add")
        doc = Document("Untitled", STATE.get("control_scenario") or Scenario(), None)
        STATE["documents"].append(doc)
        STATE["active"] = doc
        return doc


class STEPImportOptions(Base):
    def __init__(self, filename):
        self.filename, self.isViewFit = filename, True


class ImportManager(Base):
    def createSTEPImportOptions(self, filename):
        return STEPImportOptions(filename)

    def importToTarget2(self, importOptions, target):
        """The file next to the model in the same document, as an occurrence with its own body (a block with the volume that the scenario of the file says)."""
        name = os.path.basename(importOptions.filename)
        scenario = STATE["scenarios"].get(name, Scenario())
        if scenario.import_error:
            STATE["last_error"] = (3, scenario.import_error)
            raise RuntimeError("3 : " + scenario.import_error)
        doc = target.x_doc
        body = BRepBody(doc, target, _block_with_hole(scenario.extra_edges, scenario.volume_cm3))
        c = ObjectCollection()
        c.add(Occurrence(doc, [], [Occurrence(doc, [body])]) if scenario.assembly else Occurrence(doc, [body]))
        return c

    def importToNewDocument(self, importOptions):
        name = os.path.basename(importOptions.filename)
        scenario = STATE["scenarios"].get(name, Scenario())
        if STATE.get("import_fails_with_progress") and STATE.get("progress_open"):
            STATE["last_error"] = (3, "the progress window blocks the import")
            raise RuntimeError("3 : the progress window blocks the import")
        if scenario.import_error:
            STATE["last_error"] = (3, scenario.import_error)
            raise RuntimeError("3 : " + scenario.import_error)
        doc = Document(name, scenario, _block_with_hole(scenario.extra_edges, scenario.volume_cm3))
        if scenario.second_body:
            doc.x_bodies.append(_shifted(_block_with_hole(scenario.extra_edges), scenario.second_body))
        STATE["documents"].append(doc)
        STATE["active"] = doc
        return doc


class FolderDialog(Base):
    title = initialDirectory = ""

    def showDialog(self):
        self.folder = STATE["folder"] or ""
        return DialogResults.DialogOK if STATE["folder"] else DialogResults.DialogCancel


class ProgressDialog(Base):
    isCancelButtonShown = False

    @property
    def message(self):
        return self.x_message

    @message.setter
    def message(self, value):
        self.x_message = value
        STATE.setdefault("texts", []).append(value)  # every text the window showed, in order

    def show(self, title, message, minimumValue, maximumValue, delay):
        if STATE.get("progress_show_fails"):
            raise RuntimeError("3 : cannot show the progress dialog")
        STATE.setdefault("trace", []).append("progress.show")
        STATE["progress_open"] = True
        STATE["progress_shows"] = STATE.get("progress_shows", 0) + 1
        return True

    def hide(self):
        STATE["progress_open"] = False
        return True

    @property
    def wasCancelled(self):
        STATE["cancel_reads"] += 1
        return STATE["cancel_after"] is not None and STATE["cancel_reads"] > STATE["cancel_after"]


class UserInterface(Base):
    def messageBox(self, text, title="", buttons=0, icon=0):
        STATE["messages"].append(text)
        if buttons == MessageBoxButtonTypes.YesNoButtonType:
            STATE.setdefault("questions", []).append(text)
            return STATE.get("answer", DialogResults.DialogYes)  # a test sets STATE["answer"] to No
        return DialogResults.DialogOK

    def createFolderDialog(self):
        return FolderDialog()

    def createProgressDialog(self):
        return ProgressDialog()


class Application(Base):
    version = "2706.1.17-fake"
    x_instance = None

    def __init__(self):
        self.userInterface, self.importManager, self.documents, self.measureManager = UserInterface(), ImportManager(), Documents(), MeasureManager()

    @staticmethod
    def get():
        if Application.x_instance is None:
            Application.x_instance = Application()
        return Application.x_instance

    @property
    def activeDocument(self):
        return STATE["active"]

    def getLastError(self):
        return STATE["last_error"]


# ---------------------------------------------------------------------------------------------- the module


def install():
    """Put fake `adsk`, `adsk.core` and `adsk.fusion` in sys.modules; returns the three."""
    adsk = types.ModuleType("adsk")
    core, fusion = types.ModuleType("adsk.core"), types.ModuleType("adsk.fusion")
    here = sys.modules[__name__]
    for name in ("Application", "SurfaceTypes", "Curve3DTypes", "DocumentTypes", "DialogResults", "MessageBoxButtonTypes", "MessageBoxIconTypes", "Point3D", "Vector3D", "ValueInput", "ObjectCollection", "BoundingBox3D", "Circle3D", "Arc3D", "Line3D", "NurbsCurve3D", "Plane", "Cylinder", "Cone", "Sphere", "Torus", "CurveEvaluator3D", "SurfaceEvaluator", "UserInterface", "FolderDialog", "ProgressDialog", "ImportManager", "STEPImportOptions", "Documents", "Document", "Curve3D", "Surface", "Base", "MeasureManager", "MeasureResults"):
        setattr(core, name, getattr(here, name))
    for name in ("FeatureHealthStates", "DesignTypes", "DesignIntentTypes", "FeatureOperations", "BRepEntityTypes", "Design", "Component", "Components", "BRepBody", "BRepBodies", "BRepFace", "BRepFaces", "BRepEdge", "BRepEdges", "Feature", "Features", "ChamferFeatures", "FilletFeatures", "OffsetFacesFeatures", "ExtrudeFeatures", "Timeline", "TimelineObject", "Sketch", "Sketches", "CalculationAccuracy", "BooleanTypes", "BRepShell", "BRepVertex", "PhysicalProperties", "TemporaryBRepManager", "ExportManager", "InterferenceResult", "InterferenceResults", "Occurrence", "ConstructionPlane", "ConstructionPlanes", "ExtrudeFeature", "SketchLine", "SketchCircle"):
        setattr(fusion, name, getattr(here, name))
    adsk.core, adsk.fusion = core, fusion
    adsk.doEvents = lambda: STATE.__setitem__("events", STATE["events"] + 1)
    adsk.autoTerminate = lambda value=None: True
    adsk.terminate = lambda: None
    sys.modules.update({"adsk": adsk, "adsk.core": core, "adsk.fusion": fusion})
    return adsk, core, fusion


def uninstall():
    for name in ("adsk", "adsk.core", "adsk.fusion"):
        sys.modules.pop(name, None)
    Application.x_instance = None
