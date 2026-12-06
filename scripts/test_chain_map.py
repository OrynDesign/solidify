#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of chain_map.py on shapes made here: a plate with one corner rounded (a line, an arc and a line that continue one another) against itself, against the
same plate whose arc is twelve flat facets, and against the plate whose arc leaves the second line a tenth of a degree and half a degree off the tangent, at
three sizes and turned. They need OpenCASCADE and skip without it (`compare` does not).

    python3 -m unittest discover -s scripts -p test_chain_map.py     (from the repository root)
"""
import math
import os
import sys
import tempfile
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import chain_map as cm  # noqa: E402
import fusion_classes as fcl  # noqa: E402
import test_fusion_classes as tfc  # noqa: E402

if fcl.HAVE_OCC:
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge, BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakeWire
    from OCP.BRepPrimAPI import BRepPrimAPI_MakePrism
    from OCP.GC import GC_MakeArcOfCircle
    from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer
    from OCP.gp import gp_Pnt, gp_Vec

SIDE, ROUND, HEIGHT = 20.0, 5.0, 4.0  # the plate is SIDE by SIDE by HEIGHT, its corner at (SIDE, SIDE) rounded by ROUND
FACETS = 12  # straight sides for the arc of ours: the sag of a side (0.01 of ROUND) is under the 1e-3 of the diagonal by which ours is found at a place of the CAD


def plate(facets=0, off=0.0):
    """The plate with the corner rounded: the arc is an arc (`facets` = 0) or `facets` straight sides with their corners on it; its end at the second line is
    turned `off` degrees about the centre, so the joint of the arc with that line is `off` degrees from the tangent."""
    centre, end = SIDE - ROUND, 90.0 + off
    at = lambda degrees: gp_Pnt(centre + ROUND * math.cos(math.radians(degrees)), centre + ROUND * math.sin(math.radians(degrees)), 0.0)  # noqa: E731
    line = lambda a, b: BRepBuilderAPI_MakeEdge(a, b).Edge()  # noqa: E731
    corners = [gp_Pnt(0, 0, 0), gp_Pnt(SIDE, 0, 0), gp_Pnt(0, SIDE, 0)]
    wire = BRepBuilderAPI_MakeWire()
    edges = [line(corners[0], corners[1]), line(corners[1], at(0))]
    if facets:
        ring = [at(end * k / facets) for k in range(facets + 1)]
        edges += [line(a, b) for a, b in zip(ring, ring[1:])]
    else:
        edges.append(BRepBuilderAPI_MakeEdge(GC_MakeArcOfCircle(at(0), at(end / 2), at(end)).Value()).Edge())
    for edge in edges + [line(at(end), corners[2]), line(corners[2], corners[0])]:
        wire.Add(edge)
    return BRepPrimAPI_MakePrism(BRepBuilderAPI_MakeFace(wire.Wire()).Face(), gp_Vec(0, 0, HEIGHT)).Shape()


def run(ours, original, scale=1.0, turn=0.0):
    """The places and joints of `ours` against `original`, both at `scale` times their size and turned."""
    with tempfile.TemporaryDirectory() as folder:
        paths = []
        for name, shape in (("original", original), ("ours", ours)):
            path = os.path.join(folder, name + ".step")
            writer = STEPControl_Writer()
            writer.Transfer(tfc.Shapes.moved(shape, scale, turn), STEPControl_AsIs)
            assert writer.Write(path) == 1
            paths.append(path)
        with mock.patch.object(cm, "MIN_EDGE", 2.0 * scale):  # the probe's 2 mm is a length: a plate at a tenth of the size has no edge that long
            return cm.places(*paths)


@unittest.skipUnless(fcl.HAVE_OCC, "needs OpenCASCADE")
class Chains(unittest.TestCase):
    def states(self, found):
        return [p["state"] for p in found]

    def test_a_plate_against_itself_has_every_chain_as_long_as_the_cads_at_any_size_and_turn(self):
        for scale in (0.1, 1.0, 10.0):
            found, joints = run(plate(), plate(), scale, 0.7)
            self.assertTrue(found)
            self.assertEqual(set(self.states(found)), {"same"}, "at %g times the size" % scale)
            self.assertTrue(joints and all(j["bend"] < 1e-3 for j in joints), joints)

    def test_a_plate_whose_arc_is_flat_facets_has_a_shorter_chain_and_says_the_cad_face_is_lost(self):
        for scale in (0.1, 1.0, 10.0):
            found, joints = run(plate(FACETS), plate(), scale, 0.7)
            shorter = [p for p in found if p["state"] == "shorter"]
            # the two lines and the arc, at the top and at the bottom of the plate: the chain of each is cut at the first facet (7.5 degrees)
            self.assertEqual(len(shorter), 6, "at %g times the size: %s" % (scale, self.states(found)))
            # the face of the CAD is a cylinder of 31 mm2 at the size of the plate: 0.3 mm2 at a tenth of it, 3,100 at ten times
            self.assertEqual({p["why"] for p in shorter}, {"lost <5 mm2" if scale < 0.5 else "lost >=25 mm2"}, scale)
            # and the joint of each line with the first or last facet is 3.75 degrees from the tangent of the CAD, at each end of the top and the bottom arc
            self.assertEqual(sum(j["tangent"] and j["bend"] > 0.1 for j in joints), 4)

    def test_a_joint_a_tenth_of_a_degree_off_the_tangent_keeps_the_chain_and_half_a_degree_cuts_it(self):
        keep, _ = run(plate(off=0.1), plate())
        cut, joints = run(plate(off=0.5), plate())  # the CAD's twins of the edges at the joint are further than the place allows: `tangent` is not asked
        self.assertEqual(set(self.states(keep)), {"same"})
        self.assertGreater(self.states(cut).count("shorter"), 0)
        self.assertTrue(any(0.3 < j["bend"] < 0.7 for j in joints), joints)


class Compare(unittest.TestCase):
    @staticmethod
    def one(state, bend=0.0):
        return {"part.step": {"places": [{"mid": [0, 0, 0], "state": state}], "joints": [{"bend": bend, "tangent": True, "short": False}]}}

    def test_more_shorter_chains_or_more_joints_bent_over_a_tenth_of_a_degree_is_worse_and_the_same_or_fewer_is_not(self):
        text, worse = cm.compare(self.one("same"), self.one("shorter"))
        self.assertTrue(worse)
        self.assertIn("WORSE: chains shorter than the CAD's 0 -> 1", text)
        text, worse = cm.compare(self.one("same"), self.one("same", 0.2))
        self.assertTrue(worse)
        self.assertIn("WORSE: joints tangent in the CAD bent over 0.1 degrees 0 -> 1", text)
        self.assertFalse(cm.compare(self.one("shorter", 0.2), self.one("same"))[1])
        self.assertFalse(cm.compare(self.one("same"), self.one("same"))[1])


if __name__ == "__main__":
    unittest.main()
