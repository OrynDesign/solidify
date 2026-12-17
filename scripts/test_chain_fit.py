#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of chain_fit.py on shapes made here (a prism of 64 sides against the cylinder it stands for, a prism on 64 points of an ellipse against
the elliptic cylinder, a pair of equal files), at three sizes and turned: they need OpenCASCADE and skip without it.

    python3 -m unittest discover -s scripts -p test_chain_fit.py     (from the repository root)
"""
import math
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import chain_fit as cf  # noqa: E402
import fusion_classes as fcl  # noqa: E402
import test_fusion_classes as tfc  # noqa: E402
import test_kit_targets as tkt  # noqa: E402

if fcl.HAVE_OCC:
    import numpy as np
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge, BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakePolygon, BRepBuilderAPI_MakeWire
    from OCP.BRepPrimAPI import BRepPrimAPI_MakeCylinder, BRepPrimAPI_MakePrism
    from OCP.gp import gp_Ax2, gp_Dir, gp_Elips, gp_Pnt, gp_Vec

SIDES = 64  # a facet of the prism is off its circle by R(1 - cos(pi / 64)) = 0.0012 R, under the 1e-3 of the diagonal that `kit_targets.twins` allows


def prism(points, height):
    wire = BRepBuilderAPI_MakePolygon()
    for p in points:
        wire.Add(gp_Pnt(*p, 0.0))
    wire.Close()
    return BRepPrimAPI_MakePrism(BRepBuilderAPI_MakeFace(wire.Wire()).Face(), gp_Vec(0, 0, height)).Shape()


def ring(a, b):
    return [(a * math.cos(2 * math.pi * k / SIDES), b * math.sin(2 * math.pi * k / SIDES)) for k in range(SIDES)]


def elliptic_cylinder(a, b, height):
    edge = BRepBuilderAPI_MakeEdge(gp_Elips(gp_Ax2(gp_Pnt(0, 0, 0), gp_Dir(0, 0, 1)), a, b)).Edge()
    return BRepPrimAPI_MakePrism(BRepBuilderAPI_MakeFace(BRepBuilderAPI_MakeWire(edge).Wire()).Face(), gp_Vec(0, 0, height)).Shape()


PAIRS = {
    "circle": lambda: (prism(ring(5.0, 5.0), 10.0), BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape()),
    "ellipse": lambda: (prism(ring(5.0, 3.0), 10.0), elliptic_cylinder(5.0, 3.0, 10.0)),
}


@unittest.skipUnless(fcl.HAVE_OCC, "OpenCASCADE is not installed (pip install cadquery-ocp numpy)")
class Chains(unittest.TestCase):
    def measure(self, name, scale, turn):
        """The rows of chain_fit for the pair `name` at `scale` and turned."""
        with tempfile.TemporaryDirectory() as folder:
            paths = []
            for shape, side in zip(PAIRS[name](), ("ours", "original")):
                paths.append(os.path.join(folder, "%s__%s.step" % (name, side)))
                tkt.write_step(tfc.Shapes.moved(shape, scale, turn), paths[-1])
            ours, original = fcl.Step.read(paths[0]), fcl.Step.read(paths[1])
            rows, orows, found = cf.chains_of(ours, original, 2.0 * scale)
            vertices, U = cf.vertex_points(ours), 1e-2 * scale  # what a file of ours might declare: a tenth of the sagitta of a facet (0.012 R), here
            return [cf.describe(ours, original, rows, orows, ch, vertices, U) for ch in found]

    def test_the_two_rings_of_a_prism_are_the_circle_of_the_cylinder_at_three_sizes_and_turned(self):
        for scale, turn in ((0.1, 0.64), (1.0, 0.0), (10.0, 0.64)):
            chains = self.measure("circle", scale, turn)
            self.assertEqual([(c["pieces"], c["closed"], c["simple"], c["orig"]["kind"], c["verdict"]) for c in chains], [(SIDES, True, True, "circle", "circle")] * 2)
            for c in chains:
                self.assertAlmostEqual(c["circle_par"]["radius"] / scale, 5.0, delta=1e-6)
                self.assertLess(c["circle"] / scale, 1e-6)
                self.assertLess(c["circle_dev"] / scale, 1e-6)  # the fitted circle lies on the true edge
                self.assertGreater(c["line"] / scale, 4.0)  # a ring is not a line
                self.assertLess(max(c["vertex_noise"]) / scale, 1e-6)  # the vertices are on the true edge
                self.assertEqual([(f["orig"]["kind"], f["ours"]) for f in c["families"] if f["facets"] > 2], [("cylinder", [("plane", SIDES)])])

    def test_the_facets_of_a_cylinder_are_an_extrusion_along_the_axis_of_its_circle(self):
        c = self.measure("circle", 1.0, 0.64)[0]
        wall = next(f for f in c["families"] if f["orig"]["kind"] == "cylinder")
        self.assertLess(wall["extrusion_dev_deg"], 1e-6)  # every normal is perpendicular to the axis
        self.assertLess(wall["revolution_sin"], 1e-6)  # the small circle of the normals is a great circle: no cone
        axis = np.array(c["circle_par"]["axis"])
        self.assertAlmostEqual(abs(float(np.array(wall["extrusion_dir"]) @ axis)), 1.0, delta=1e-9)  # along the axis of the circle

    def test_a_prism_on_an_ellipse_is_an_ellipse_and_no_circle_at_three_sizes_and_turned(self):
        for scale, turn in ((0.1, 0.64), (1.0, 0.0), (10.0, 0.64)):
            chains = self.measure("ellipse", scale, turn)
            self.assertEqual([(c["pieces"], c["orig"]["kind"], c["verdict"]) for c in chains], [(SIDES, "ellipse", "ellipse")] * 2)
            for c in chains:
                self.assertAlmostEqual(c["ellipse_par"]["major"] / scale, 5.0, delta=1e-5)
                self.assertAlmostEqual(c["ellipse_par"]["minor"] / scale, 3.0, delta=1e-5)
                self.assertLess(c["ellipse"] / scale, 1e-5)
                self.assertGreater(c["circle"] / scale, 0.1)  # the circle is off by the difference of the axes
                self.assertLess(c["ellipse_dev"] / scale, 1e-5)



class Verdict(unittest.TestCase):
    ROW = {"vertices": 10, "U": 1.0, "line": 5.0, "circle": 0.5, "ellipse": 0.1, "spline": 0.1, "spline_controls": 4}

    def test_the_simplest_curve_within_the_uncertainty_wins(self):
        for change, want in (({}, "circle"), ({"line": 0.5}, "line"), ({"circle": 2.0}, "ellipse"), ({"circle": 2.0, "ellipse": 2.0}, "spline"), ({"circle": 2.0, "ellipse": 2.0, "spline": 2.0}, "none"),
                             ({"ellipse": None, "circle": 2.0}, "spline")):
            self.assertEqual(cf.verdict(dict(self.ROW, **change)), want, change)

    def test_a_fit_with_no_number_left_over_explains_nothing(self):
        self.assertEqual(cf.verdict(dict(self.ROW, vertices=3)), "unconstrained")  # three points are always on a circle
        self.assertEqual(cf.verdict(dict(self.ROW, vertices=4, circle=2.0)), "unconstrained")  # four coplanar points are always on a conic
        self.assertEqual(cf.verdict(dict(self.ROW, vertices=5, circle=2.0)), "ellipse")
        self.assertEqual(cf.verdict(dict(self.ROW, circle=2.0, ellipse=2.0, spline_controls=7)), "unconstrained")  # 2 * 10 - 3 * 7 < 0


@unittest.skipUnless(fcl.HAVE_OCC, "OpenCASCADE is not installed (pip install cadquery-ocp numpy)")
class Corners(unittest.TestCase):
    ANGLES = np.linspace(0.3, 2.9, 17) if fcl.HAVE_OCC else None

    def ring(self, radius, height, a=1.0, b=1.0):
        return np.c_[a * radius * np.cos(self.ANGLES), b * radius * np.sin(self.ANGLES), np.full(len(self.ANGLES), height)]

    def test_corners_on_a_cone_or_a_cylinder_about_the_axis_are_a_revolution_with_its_half_angle(self):
        axis, centre = np.array([0.0, 0.0, 1.0]), np.zeros(3)
        cone = np.vstack([self.ring(3.0 + h * math.tan(math.radians(20.0)), h) for h in (0.0, 2.0, 4.0)])
        dev, angle = cf.revolution_dev(cone, centre, axis)
        self.assertLess(dev, 1e-12)
        self.assertAlmostEqual(angle, 20.0, delta=1e-9)
        dev, angle = cf.revolution_dev(np.vstack([self.ring(3.0, h) for h in (0.0, 2.0, 4.0)]), centre, axis)
        self.assertLess(dev, 1e-12)
        self.assertAlmostEqual(angle, 0.0, delta=1e-9)

    def test_corners_of_an_extrusion_of_an_ellipse_flatten_to_it_and_those_of_a_cone_do_not(self):
        direction = np.array([0.2, 0.3, 0.93])
        direction /= np.linalg.norm(direction)
        wall = np.vstack([self.ring(1.0, 0.0, 5.0, 3.0) + h * direction for h in (0.0, 2.0, 4.0)])
        self.assertLess(cf.extrusion_dev(wall, direction), 1e-6)
        cone = np.vstack([self.ring(3.0 + h * math.tan(math.radians(20.0)), h) for h in (0.0, 2.0, 4.0)])
        self.assertGreater(cf.extrusion_dev(cone, np.array([0.0, 0.0, 1.0])), 0.05)  # concentric circles of three radii: no single ellipse

    def test_four_nearly_collinear_points_are_a_circle_of_a_large_radius_and_no_crash(self):
        points = np.array([(0.0, 0.0, 0.0), (1.0, 1e-3, 0.0), (2.0, 1e-3, 0.0), (3.0, 0.0, 0.0)])
        r, _ = cf.fit_line(points)
        self.assertLess(r.max(), 1e-3)
        r, par = cf.fit_circle(points)
        self.assertLess(r.max(), 1e-3)
        self.assertGreater(par["radius"], 100.0)


if __name__ == "__main__":
    unittest.main()
