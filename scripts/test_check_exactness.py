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


if __name__ == "__main__":
    unittest.main()
