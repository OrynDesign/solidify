#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of probe_edit.py: the isolation of an attempt (a result, a timeout, a crash), and, when OpenCASCADE
is installed, a block with a hole that a 1 mm chamfer must pass and a 20 mm chamfer must fail, and the count of
clean edges: all of them on the block, none on a plate whose outline is a chain of eight edges.

    venv/bin/python -m unittest discover -s scripts -p test_probe_edit.py     (from the repository root)
"""
import os
import sys
import tempfile
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import probe_edit as pe  # noqa: E402  (importable without OpenCASCADE)


@unittest.skipUnless(hasattr(os, "fork"), "needs fork")
class IsolatedTests(unittest.TestCase):
    def test_result_timeout_and_crash(self):
        self.assertTrue(pe.isolated(lambda: {"ok": True}, 5)["ok"])
        slow = pe.isolated(lambda: time.sleep(5) or {"ok": True}, 0.3)
        self.assertFalse(slow["ok"])
        self.assertIn("timeout", slow["reason"])
        self.assertIn("crash", pe.isolated(lambda: os._exit(1), 5)["reason"])


@unittest.skipUnless(pe.HAVE_OCC and hasattr(os, "fork"), "needs OpenCASCADE and fork")
class BlockWithHoleTests(unittest.TestCase):
    def test_chamfer_that_works_and_one_that_cannot(self):
        from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
        from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox, BRepPrimAPI_MakeCylinder
        from OCP.gp import gp_Ax2, gp_Dir, gp_Pnt
        from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer

        block = BRepPrimAPI_MakeBox(20, 20, 10).Shape()
        hole = BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(10, 10, -1), gp_Dir(0, 0, 1)), 3, 12).Shape()
        shape = BRepAlgoAPI_Cut(block, hole).Shape()
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "block.step")
            writer = STEPControl_Writer()
            writer.Transfer(shape, STEPControl_AsIs)
            writer.Write(path)
            report = pe.probe(path, sizes=(1.0, 20.0), ops=("chamfer",), per_kind=0, timeout=60)
        by_test = report["summary"]["by_test"]
        self.assertEqual(by_test["chamfer1"]["ok"], by_test["chamfer1"]["tried"])  # every edge, hole rims included
        self.assertGreaterEqual(report["summary"]["by_kind"]["circle"]["chamfer1"]["tried"], 2)
        self.assertEqual(by_test["chamfer20"]["ok"], 0)  # 20 mm does not fit in a block 10 mm thick
        self.assertTrue(all(f["test"] == "chamfer20" for f in report["summary"]["failed"]))


def write_step(shape, path):
    from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer

    writer = STEPControl_Writer()
    writer.Transfer(shape, STEPControl_AsIs)
    writer.Write(path)


@unittest.skipUnless(pe.HAVE_OCC and hasattr(os, "fork"), "needs OpenCASCADE and fork")
class CleanEdgesTests(unittest.TestCase):
    def count(self, shape):
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "part.step")
            write_step(shape, path)
            return pe.clean_edges(path, timeout=60)["summary"]

    def test_block_is_clean_and_rounded_plate_is_not(self):
        from OCP.BRepFilletAPI import BRepFilletAPI_MakeFillet
        from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox
        from OCP.BRepAdaptor import BRepAdaptor_Curve
        from OCP.TopAbs import TopAbs_EDGE
        from OCP.TopoDS import TopoDS

        block = BRepPrimAPI_MakeBox(20, 20, 10).Shape()
        clean = self.count(block)
        self.assertEqual((clean["candidates"], clean["clean"]), (12, 12))
        maker = BRepFilletAPI_MakeFillet(block)
        edges = pe.sub_shapes(block, TopAbs_EDGE)
        for i in range(1, edges.Extent() + 1):
            edge = TopoDS.Edge(edges.FindKey(i))
            curve = BRepAdaptor_Curve(edge)
            if curve.GetType().name.endswith("Line") and abs(curve.Line().Direction().Z()) > 0.99:
                maker.Add(3.0, edge)
        plate = self.count(maker.Shape())
        self.assertEqual((plate["candidates"], plate["clean"]), (16, 0))  # the two outlines: four lines and four arcs each
        self.assertEqual(plate["chain_edges"]["6-10"], 16)


if __name__ == "__main__":
    unittest.main()
