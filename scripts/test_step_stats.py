#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests for scripts/step_stats.py on small STEP files written by hand.
Run: python -m unittest scripts/test_step_stats.py (3.6 or later)."""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import step_stats as ss  # noqa: E402

HEADER = "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('x'),'2;1');\nENDSEC;\nDATA;\n"
TRAILER = "ENDSEC;\nEND-ISO-10303-21;\n"

# Three chains point, direction, vector, line: the second chain repeats the first one with its own
# numbers, the third is written parent first (a forward reference, as the writer of Solidify does).
CHAINS = (
    "#1=CARTESIAN_POINT('',(0.,0.,0.));\n"
    "#2=DIRECTION('',(0.,0.,1.));\n"
    "#3=DIRECTION('',(0.,0.,1.));\n"
    "#4=VECTOR('',#2,1.);\n"
    "#5=VECTOR('',#3,1.);\n"
    "#6=LINE('',#1,#4);\n"
    "#7=LINE('',#1,#5);\n"
    "#8=LINE('',#1,#9);\n"
    "#9=VECTOR('',#10,1.);\n"
    "#10=DIRECTION('',(0.,0.,1.));\n"
    "#11=DIRECTION('',(0.,1.,0.));\n"
)


def write(directory, data, name="part.step", header=HEADER):
    path = os.path.join(directory, name)
    with open(path, "w") as f:
        f.write(header + data + TRAILER)
    return path


class StepStats(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="step-stats-test-")

    def tearDown(self):
        shutil.rmtree(self.dir, ignore_errors=True)

    def analyse(self, data, **kwargs):
        return ss.analyse(write(self.dir, data), **kwargs)

    def test_digit_sums(self):
        self.assertEqual(ss.digit_sum(1, 9), 9)
        self.assertEqual(ss.digit_sum(1, 120), 9 + 90 * 2 + 21 * 3)
        self.assertEqual(ss.digit_sum(95, 105), 5 * 2 + 6 * 3)
        self.assertEqual(ss.digit_sum(7, 6), 0)

    def test_counts_bytes_and_the_parts_of_the_file_add_up(self):
        path = write(self.dir, CHAINS)
        stats = ss.analyse(path)
        self.assertEqual(stats["entities"], 11)
        self.assertEqual(stats["file_bytes"], os.path.getsize(path))
        self.assertEqual(
            stats["header_bytes"] + stats["data_bytes"] + stats["trailer_bytes"], stats["file_bytes"]
        )
        self.assertEqual(sum(t["bytes"] for t in stats["types"].values()), stats["data_bytes"])
        self.assertEqual(stats["types"]["DIRECTION"]["count"], 4)
        self.assertEqual(stats["types"]["VECTOR"]["count"], 3)
        self.assertEqual(stats["types"]["LINE"]["count"], 3)
        self.assertEqual(stats["faces"], 0)
        self.assertIsNone(stats["bytes_per_face"])

    def test_the_bytes_of_one_entity_are_told_apart(self):
        stats = self.analyse("#12=CARTESIAN_POINT('',(1.5,-2.,0.25));\n")
        t = stats["types"]["CARTESIAN_POINT"]
        self.assertEqual(t["bytes"], len("#12=CARTESIAN_POINT('',(1.5,-2.,0.25));\n"))
        self.assertEqual(t["numbers"], 4)  # `#12=`
        self.assertEqual(t["names"], len("CARTESIAN_POINT"))
        self.assertEqual((t["reals"], t["real_bytes"]), (3, 3 + 3 + 4))
        self.assertEqual((t["references"], t["reference_bytes"]), (0, 0))
        self.assertEqual(t["text_bytes"], 2)
        self.assertEqual(t["space_bytes"], 1)  # the line break
        comp = stats["composition"]
        self.assertEqual(sum(comp.values()), stats["data_bytes"])
        self.assertEqual(stats["empty_names"], 1)

    def test_identical_entities_and_what_sharing_makes_identical(self):
        stats = self.analyse(CHAINS)
        # as written, only the three directions that spell (0,0,1) repeat
        self.assertEqual(stats["identical"]["DIRECTION"]["repeats"], 2)
        self.assertEqual(stats["identical"]["VECTOR"]["repeats"], 0)
        self.assertEqual(stats["identical"]["LINE"]["repeats"], 0)
        # once the directions are one, so are the vectors, and so are the lines (the third chain is
        # written parent first: its references are resolved after the first pass)
        shared = stats["sharing"]["types"]
        self.assertEqual(shared["DIRECTION"]["removable"], 2)
        self.assertEqual(shared["VECTOR"]["removable"], 2)
        self.assertEqual(shared["LINE"]["removable"], 2)
        self.assertEqual(shared["CARTESIAN_POINT"]["removable"], 0)
        self.assertEqual(stats["sharing"]["removable"], 6)
        self.assertEqual(stats["sharing"]["unresolved"], 0)
        removed = [3, 5, 7, 8, 9, 10]  # the entities of CHAINS that a writer would not write again
        lines = CHAINS.splitlines(True)
        self.assertEqual(stats["sharing"]["bytes"], sum(len(lines[i - 1]) for i in removed))

    def test_sharing_can_be_left_out(self):
        stats = self.analyse(CHAINS, sharing=False)
        self.assertNotIn("sharing", stats)
        self.assertEqual(stats["identical"]["DIRECTION"]["repeats"], 2)

    def test_topological_entities_are_never_counted_as_repeats(self):
        data = "#1=VERTEX_POINT('',#3);\n#2=VERTEX_POINT('',#3);\n#3=CARTESIAN_POINT('',(1.,2.,3.));\n"
        stats = self.analyse(data)
        self.assertNotIn("VERTEX_POINT", stats["identical"])
        self.assertNotIn("VERTEX_POINT", stats["sharing"]["types"])
        self.assertEqual(stats["sharing"]["removable"], 0)

    def test_a_dangling_reference_is_reported_and_stops_the_passes(self):
        stats = self.analyse("#1=VECTOR('',#99,1.);\n#2=DIRECTION('',(0.,0.,1.));\n")
        self.assertEqual(stats["sharing"]["unresolved"], 1)

    def test_text_holds_semicolons_hashes_and_numbers_that_are_not_syntax(self):
        data = "#5=PRODUCT('a;b #7 1.5','x''y','',(#6));\n#6=PRODUCT_CONTEXT('',#5,'mechanical');\n"
        stats = self.analyse(data)
        self.assertEqual(stats["entities"], 2)
        product = stats["types"]["PRODUCT"]
        self.assertEqual((product["references"], product["reals"]), (1, 0))
        self.assertEqual(product["text_bytes"], len("'a;b #7 1.5'") + len("'x''y'") + 2)
        self.assertEqual(stats["empty_names"], 2)

    def test_wrapped_lists_and_complex_entities_count_their_line_breaks(self):
        data = (
            "#1=CLOSED_SHELL('',(#2,#3,\n  #4,#5));\n"
            "#6=(LENGTH_UNIT() NAMED_UNIT(*)\n  SI_UNIT(.MILLI.,.METRE.));\n"
        )
        stats = self.analyse(data)
        self.assertEqual(stats["entities"], 2)
        self.assertIn(ss.COMPLEX.decode(), stats["types"])
        self.assertEqual(stats["statements"], 2)
        self.assertEqual(stats["line_breaks"], 2 + 2)  # one before each entity, one inside each
        self.assertEqual(stats["types"]["CLOSED_SHELL"]["references"], 4)
        # the indentation of the wrapped line is white space, but not a line break
        self.assertGreaterEqual(stats["composition"]["spaces"], 2 + 2 + 2 + 1)

    def test_faces_and_bytes_per_face(self):
        data = "#1=ADVANCED_FACE('',(#2),#3,.T.);\n#4=ADVANCED_FACE('',(#5),#3,.F.);\n"
        stats = self.analyse(data)
        self.assertEqual(stats["faces"], 2)
        self.assertAlmostEqual(stats["bytes_per_face"], stats["file_bytes"] / 2.0)
        self.assertAlmostEqual(stats["entities_per_face"], 1.0)

    def test_decimals_are_counted_and_the_savings_follow_from_them(self):
        data = (
            "#1=CARTESIAN_POINT('',(1.5,-2.,0.123456789012));\n"
            "#2=DIRECTION('',(0.,0.1234567890123,-1.5E-9));\n"
        )
        stats = self.analyse(data)
        point = stats["decimals"]["CARTESIAN_POINT"]["histogram"]
        self.assertEqual(point, {"0": 1, "1": 1, "12": 1})
        direction = stats["decimals"]["DIRECTION"]
        self.assertEqual(direction["histogram"], {"0": 1, "13": 1})
        self.assertEqual(direction["exponents"], 1)
        self.assertEqual(ss.decimals_saving(point, 8), 4)
        self.assertEqual(ss.decimals_saving(point, 12), 0)

    def test_the_uncertainty_of_the_file_sets_the_digits_of_the_points(self):
        data = (
            "#20=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-5),#17,\n  'distance_accuracy_value','x');\n"
            "#21=CARTESIAN_POINT('',(0.123456789012,0.5,0.25));\n"
        )
        stats = self.analyse(data)
        self.assertEqual(stats["uncertainty"], 1e-5)
        names = [e["what"] for e in stats["estimates"]]
        rounding = [e for e in stats["estimates"] if e["what"].startswith("points rounded to 8 decimals")]
        self.assertEqual(len(rounding), 1, names)
        self.assertEqual(rounding[0]["bytes"], 4)

    def test_numbering_by_popularity_shortens_the_references(self):
        # 100 entities, one referred to 50 times and the others once. Numbered most referred-to first,
        # the popular one is #1 (2 bytes a reference: `#1`) and the others are #2 to #100 (8 with one
        # digit, 90 with two, 1 with three): 50 * 2 + 99 + (8 + 180 + 3)
        counts = [50] + [1] * 99
        self.assertEqual(ss.reference_bytes_by_popularity(counts), 50 * 2 + 99 + 8 + 180 + 3)
        # numbered the other way round it would cost more: #1 to #99 for the others, #100 for it
        self.assertLess(ss.reference_bytes_by_popularity(counts), 50 * 4 + 99 + 9 + 180)
        self.assertEqual(ss.reference_bytes_by_popularity([]), 0)

    def test_the_report_and_the_json_of_the_command_line(self):
        path = write(self.dir, CHAINS)
        out = os.path.join(self.dir, "stats.json")
        text = subprocess.check_output(
            [sys.executable, os.path.join(HERE, "step_stats.py"), path, "--json", out, "--top", "3"]
        ).decode("utf-8")
        for heading in ("BYTES BY ENTITY TYPE", "WHAT THE BYTES OF DATA ARE MADE OF", "REPEATED ENTITIES",
                        "DECIMALS OF THE NUMBERS", "WHAT SIMPLE SAVINGS"):
            self.assertIn(heading, text)
        self.assertIn("writing each geometric entity once removes 6 entities", text)
        with open(out) as f:
            data = json.load(f)
        self.assertEqual(data["entities"], 11)
        self.assertEqual(data["path"], path)

    def test_a_file_without_data_is_refused(self):
        path = os.path.join(self.dir, "no.step")
        with open(path, "w") as f:
            f.write("ISO-10303-21;\nHEADER;\nENDSEC;\n")
        with self.assertRaises(ValueError):
            ss.analyse(path)


if __name__ == "__main__":
    unittest.main()
