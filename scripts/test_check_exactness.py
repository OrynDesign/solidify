#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests for the arithmetic of scripts/check_exactness.py (the summary, the spacing of the sample, the angle of a joint), which
needs no OpenCASCADE. Run: python -m unittest scripts/test_check_exactness.py (3.6 or later)."""
import math
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check_exactness as ce  # noqa: E402
import verify_step as vs  # noqa: E402


def direction(degrees):
    """The unit direction in the plane at an angle from the x axis."""
    return (math.cos(math.radians(degrees)), math.sin(math.radians(degrees)), 0.0)


class Numbers(unittest.TestCase):
    def test_the_summary_counts_what_is_beyond_the_limit_and_the_joints_over_a_thousandth_of_a_degree(self):
        s = ce.summary([0.0, 5e-7, 2e-6, 4e-5], [0.0, 5e-4, 2e-3, 0.3], 1e-6)
        self.assertEqual((s["corners"], s["off_share"], s["off_max"]), (4, 0.5, 4e-5))
        self.assertEqual((s["joints"], s["joints_over"], s["joint_max"]), (4, 2, 0.3))
        # the same numbers at any size of the part (the limit is the user's): nothing is hidden in the unit
        self.assertEqual(ce.summary([1e-3, 5e-4], [], 1e-3)["off_share"], 0.0)
        self.assertEqual(ce.summary([1e-3, 5e-4], [], 1e-4)["off_share"], 1.0)

    def test_an_empty_file_says_nothing_and_does_not_divide_by_zero(self):
        s = ce.summary([], [])
        self.assertEqual((s["corners"], s["off_share"], s["off_max"], s["joints"], s["joint_max"]), (0, 0.0, 0.0, 0, 0.0))
        t = ce.tangent_summary([])
        self.assertEqual((t["tangent"], t["tangent_over"], t["tangent_max"], t["tangent_kinds"]), (0, 0, 0.0, {}))

    def test_tangent_faces_are_counted_by_the_angle_between_their_normals_and_by_the_kinds_of_their_surfaces(self):
        angles = [("cyl-pln", 0.0), ("cyl-pln", 2e-6), ("cyl-pln", 7e-3), ("con-pln", 4e-5), ("sph-cyl", 0.9)]
        t = ce.tangent_summary(angles)
        self.assertEqual((t["tangent"], t["tangent_over"], t["tangent_max"]), (5, 3, 0.9))
        self.assertEqual(t["tangent_kinds"]["cyl-pln"], [3, 1, 7e-3])
        self.assertEqual(t["tangent_kinds"]["con-pln"], [1, 1, 4e-5])
        # the limit is the user's: nothing is hidden in the unit
        self.assertEqual(ce.tangent_summary(angles, 1.0)["tangent_over"], 0)
        self.assertEqual(ce.tangent_summary(angles, 1e-9)["tangent_over"], 4)

    def test_a_sample_is_evenly_spaced_and_never_longer_than_asked(self):
        self.assertEqual(ce.spread([1, 2, 3], 5), [1, 2, 3])
        picked = ce.spread(list(range(100)), 10)
        self.assertEqual(picked, list(range(0, 100, 10)))
        self.assertEqual(len(ce.spread(list(range(1001)), 7)), 7)

    def test_two_edges_that_leave_a_corner_in_opposite_directions_are_a_joint_by_the_angle_off_straight(self):
        for turn in (0.0, 37.0, 211.0):  # the chain lies at any angle
            first = direction(turn)
            self.assertAlmostEqual(ce.joint_angle(first, direction(turn + 180.0)), 0.0, places=9)
            self.assertAlmostEqual(ce.joint_angle(first, direction(turn + 180.0 + 0.2)), 0.2, places=9)
            self.assertAlmostEqual(ce.joint_angle(first, direction(turn + 180.0 - 0.3)), 0.3, places=9)
            # past half a degree, or leaving the same way, it is a corner and no chain
            self.assertIsNone(ce.joint_angle(first, direction(turn + 180.0 + 0.6)))
            self.assertIsNone(ce.joint_angle(first, direction(turn + 90.0)))
            self.assertIsNone(ce.joint_angle(first, first))


@unittest.skipUnless(ce.HAVE_OCC, "needs OpenCASCADE")
class WithKernel(unittest.TestCase):
    def block(self, rounded=0):
        """A block of 20 x 20 x 10 with the first `rounded` of its straight vertical edges rounded to a radius of 3."""
        from OCP.BRepAdaptor import BRepAdaptor_Curve
        from OCP.BRepFilletAPI import BRepFilletAPI_MakeFillet
        from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox
        from OCP.TopoDS import TopoDS
        from OCP.TopExp import TopExp
        from OCP.TopAbs import TopAbs_EDGE

        block = BRepPrimAPI_MakeBox(20, 20, 10).Shape()
        if not rounded:
            return block
        maker = BRepFilletAPI_MakeFillet(block)
        edges = vs.sub_shapes(block, TopAbs_EDGE)
        for i in range(1, edges.Extent() + 1):
            curve = BRepAdaptor_Curve(TopoDS.Edge(edges.FindKey(i)))
            if rounded and abs(curve.Line().Direction().Z()) > 0.99:
                maker.Add(3.0, TopoDS.Edge(edges.FindKey(i)))
                rounded -= 1
        return maker.Shape()

    def test_a_list_of_shapes_is_read_whole_and_in_order_and_is_left_as_it_was(self):
        from OCP.TopAbs import TopAbs_FACE, TopAbs_VERTEX
        from OCP.TopExp import TopExp

        around = ce.AncestorMap()
        TopExp.MapShapesAndAncestors_s(self.block(), TopAbs_VERTEX, TopAbs_FACE, around)
        for i in range(1, around.Extent() + 1):
            faces = around.FindFromIndex(i)
            size = len(faces)
            self.assertEqual([hash(f) for f in ce.items(faces)], [hash(f) for f in faces])
            self.assertEqual((len(faces), len(ce.items(faces))), (size, size))  # the list of the map is not emptied by the reading of it

    def test_an_adaptor_is_made_once_for_each_shape(self):
        from OCP.TopAbs import TopAbs_FACE
        from OCP.TopoDS import TopoDS

        faces = vs.sub_shapes(self.block(), TopAbs_FACE)
        made, cache = [], {}
        for i in list(range(1, faces.Extent() + 1)) * 2:
            ce.cached(cache, TopoDS.Face(faces.FindKey(i)), made.append)
        self.assertEqual(len(made), faces.Extent())

    def test_the_numbers_of_a_block_with_rounded_edges(self):
        import tempfile
        from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer

        for rounded in (0, 2):
            with tempfile.TemporaryDirectory() as folder:
                path = os.path.join(folder, "block.step")
                writer = STEPControl_Writer()
                writer.Transfer(self.block(rounded), STEPControl_AsIs)
                writer.Write(path)
                r = ce.measure(path, 1e-6, 20000)
            # a rounded edge is a cylinder between two planes: two more corners, two joints at each end, two tangent edges
            self.assertEqual((r["vertices"], r["corners"], r["joints"], r["tangent"]), (8 + 2 * rounded, 48 + 12 * rounded, 4 * rounded, 2 * rounded))
            self.assertEqual((r["joints_over"], r["tangent_over"], r["off_share"]), (0, 0, 0.0))  # the kernel made them exact


if __name__ == "__main__":
    unittest.main()
