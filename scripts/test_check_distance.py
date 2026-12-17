#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of check_distance.py: the percentile and the verdict, and, when OpenCASCADE and numpy are installed, a cube
STL against the STEP of the same cube (distance 0) and against that cube moved 0.5 mm (four vertices 0.5 mm away).

    venv/bin/python -m unittest discover -s scripts -p test_check_distance.py     (from the repository root)
"""
import json
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check_distance as cd  # noqa: E402  (importable without OpenCASCADE)
from test_verify_step import cube_triangles, write_binary_stl  # noqa: E402


class Helpers(unittest.TestCase):
    def test_percentile_and_verdict(self):
        values = [float(i) for i in range(1, 101)]
        self.assertEqual((cd.percentile(values, 50), cd.percentile(values, 99), cd.percentile(values, 100)), (50.0, 99.0, 100.0))
        self.assertEqual(cd.percentile([7.0], 95), 7.0)
        self.assertTrue(cd.judge(1e-4, 1e-4, 1e-6))
        self.assertTrue(cd.judge(1.0000005e-4, 1e-4, 1e-6))  # inside the slack
        self.assertFalse(cd.judge(2e-4, 1e-4, 1e-6))  # the converter claims less than measured


@unittest.skipUnless(cd.HAVE_OCC, "needs OpenCASCADE and numpy")
class CubeTests(unittest.TestCase):
    def run_check(self, folder, move, claimed_max):
        from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox
        from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer
        from OCP.gp import gp_Pnt

        stl, step, report, out = (os.path.join(folder, n) for n in ("cube.stl", "cube.step", "report.json", "out.json"))
        write_binary_stl(stl, cube_triangles())
        writer = STEPControl_Writer()
        writer.Transfer(BRepPrimAPI_MakeBox(gp_Pnt(move, 0, 0), 1, 1, 1).Shape(), STEPControl_AsIs)
        writer.Write(step)
        with open(report, "w") as f:
            json.dump({"deviation": {"vertices": 8, "max": claimed_max, "mean": 0.0, "p95": 0.0, "p99": 0.0}}, f)
        code = subprocess.run([sys.executable, os.path.join(HERE, "check_distance.py"), stl, step, "--report", report, "--json", out],
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE).returncode
        with open(out) as f:
            return code, json.load(f)

    def test_same_cube_and_moved_cube(self):
        with tempfile.TemporaryDirectory() as folder:
            code, result = self.run_check(folder, 0.0, 1e-3)
            self.assertEqual(code, 0)
            self.assertLess(result["max"], 1e-9)
            self.assertEqual(result["measured"], 8)
            code, result = self.run_check(folder, 0.5, 0.1)  # four vertices are 0.5 mm from the moved cube, it claims 0.1
            self.assertEqual(code, 1)
            self.assertAlmostEqual(result["max"], 0.5, places=6)
            self.assertAlmostEqual(result["mean"], 0.25, places=6)
            self.assertFalse(result["claim_holds"])


if __name__ == "__main__":
    unittest.main()
