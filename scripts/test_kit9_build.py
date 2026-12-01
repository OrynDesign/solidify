#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of the small decisions of kit9/build_kit9.py that do not need OpenCASCADE or a build server: the seed of a part, the order of the faces for the battery,
and the hash of a STEP file that ignores its header.

    python3 -m unittest discover -s scripts -p test_kit9_build.py     (from the repository root)
"""
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "kit9"))
import build_kit9 as bk  # noqa: E402


class Decisions(unittest.TestCase):
    def test_the_seed_of_a_part_depends_on_the_part_the_seed_and_the_stream_only(self):
        self.assertEqual(bk.part_seed(9, "p"), bk.part_seed(9, "p"))
        self.assertEqual(len({bk.part_seed(9, "p"), bk.part_seed(9, "q"), bk.part_seed(8, "p"), bk.part_seed(9, "p", 1)}), 4)

    def test_the_faces_for_the_battery_are_the_flat_ones_first_one_of_each_stratum_in_turn(self):
        face = lambda i, kind, stratum: {"id": i, "own_kind": kind, "stratum": stratum}  # noqa: E731
        faces = [face(1, "cylinder", "S"), face(2, "plane", "Xb"), face(3, "plane", "Xb"), face(4, "plane", "S"), face(5, "plane", "F"), face(6, "bspline", "bs")]
        self.assertEqual([f["id"] for f in bk.mixed(faces)], [2, 4, 5, 3, 1, 6])

    def test_a_step_file_is_the_same_whatever_its_header_says(self):
        with tempfile.TemporaryDirectory() as tmp:
            paths = []
            for name, header, body in (("a", "x.step 10:00", "#1=A;"), ("b", "y.step 11:00", "#1=A;"), ("c", "x.step 10:00", "#1=B;")):
                paths.append(os.path.join(tmp, name))
                with open(paths[-1], "w") as f:
                    f.write("ISO-10303-21;\nHEADER;\nFILE_NAME('%s');\nENDSEC;\nDATA;\n%s\nENDSEC;\n" % (header, body))
            a, b, c = (bk.body_sha(p) for p in paths)
            self.assertEqual(a, b)
            self.assertNotEqual(a, c)


if __name__ == "__main__":
    unittest.main()
