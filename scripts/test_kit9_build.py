#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of the small decisions of kit9/build_kit9.py that do not need OpenCASCADE or a build server: the seed of a part, the order of the faces for the battery,
and the hash of a STEP file that ignores its header.

    python3 -m unittest discover -s scripts -p test_kit9_build.py     (from the repository root)
"""
import json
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

    def test_the_print_beds_and_any_part_named_bed_or_plate_are_left_out(self):
        for name in ("part-10", "part-07", "vu-some-plate", "bed-holder", "vu-x-plates-clip"):
            self.assertTrue(bk.BED.search(name), name)
        for name in ("part-39", "part-20", "vu-embedded-clip", "vu-templated-mount"):
            self.assertFalse(bk.BED.search(name), name)

    def test_the_variants_are_in_the_kit_only_for_the_parts_chosen_for_them(self):
        with tempfile.TemporaryDirectory() as tmp:
            conv = []
            for mode, body in (("ours", "#1=A;"), ("nurbs", "#1=B;"), ("blends", "#1=C;")):
                conv.append(os.path.join(tmp, mode))
                os.makedirs(os.path.join(conv[-1], mode))
                for part in (bk.VARIANT_PARTS[0], "vu-other"):
                    with open(os.path.join(conv[-1], mode, part + ".step"), "w") as f:
                        f.write("ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n%s\nENDSEC;\n" % body)
            self.assertEqual(sorted(bk.part_files(conv, bk.VARIANT_PARTS[0])), ["blends", "nurbs", "original", "ours"])
            self.assertEqual(sorted(bk.part_files(conv, "vu-other")), ["original", "ours"])

    def test_the_stratum_c_chain_is_the_originals_and_ours_keeps_its_own_as_ours_stratum(self):
        entry = lambda mid, stratum: {"stratum": stratum, "original": {"mid": mid}}  # noqa: E731
        known = [(1.0, 2.0, 3.0)]
        self.assertEqual([(e["stratum"], e["ours_stratum"]) for e in (bk.relabel(entry(m, s), known) for m, s in (((1.0, 2.0, 3.0), "d-spline"), ((1.0, 2.0, 3.0), "c-chain"), ((9.0, 9.0, 9.0), "d-spline"), ((9.0, 9.0, 9.0), "c-chain")))],
                         [("c-chain", "d-spline"), ("c-chain", "c-chain"), ("d-spline", "d-spline"), ("c-chain", "c-chain")])  # the place stays a place when ours cures it; ours alone keeps `c-chain`

    def test_the_places_of_a_kit_are_its_c_chain_edges_of_the_original_and_the_highest_id_of_any(self):
        with tempfile.TemporaryDirectory() as tmp:
            os.makedirs(tmp + "/targets")
            edges = [{"places": ["E1"], "stratum": "c-chain", "mid_mm": [1.0, 2.0, 3.0]}, {"places": ["E9"], "stratum": "d-spline", "mid_mm": [4.0, 5.0, 6.0]}]
            with open(tmp + "/targets/p__original.json", "w", encoding="utf-8") as f:
                json.dump({"edges": edges}, f)
            self.assertEqual(bk.prior_places(tmp, "p"), ({"E1": [1.0, 2.0, 3.0]}, 9))
            self.assertEqual(bk.prior_places(tmp, "q"), ({}, 0))


if __name__ == "__main__":
    unittest.main()
