#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of fusion_compare.py on a small report made by hand: the pairing by place (at the same place, one tenth of a
millimetre off, a different size), the four outcomes of a pair, the reasons where only ours failed (a chain of another length, a
loose triangle, an edge that runs against many more edges) and the failures with no pair.

    python3 -m unittest discover -s scripts -p test_fusion_compare.py     (from the repository root)
"""
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import fusion_compare as fc  # noqa: E402


def edge(at, length, chain, **tests):
    return {"class": "segmento", "mid_mm": at, "point_mm": at, "length_mm": length, "chain": chain,
            "tests": {name: {"ok": ok} for name, ok in tests.items()}}


def face(at, area, edges, **tests):
    return {"class": "piano", "point_mm": at, "area_mm2": area, "edges": edges,
            "tests": {name: {"ok": ok} for name, ok in tests.items()}}


def model(name, edges, faces):
    return {"file": name, "sample": {"edges": edges, "faces": faces}}


REPORT = {"models": [
    model("part__original.step", [
        edge([1, 2, 3], 10.0, 54, fillet1=True, chamfer1=False),
        edge([5, 5, 5], 4.0, 1, fillet1=True),
        edge([9, 9, 9], 4.0, 1, fillet1=False),
    ], [
        face([0, 0, 0], 20.0, 4, **{"pull+0.1": True}),
        face([7, 0, 0], 30.0, 5, **{"pull+0.1": True}),
        face([0, 7, 0], 12.0, 4, **{"pull+0.1": False}),
    ]),
    model("part__ours.step", [
        edge([1, 2, 3.01], 10.1, 52, fillet1=False, chamfer1=False),  # the same edge, its chain is two edges shorter
        edge([5, 5, 5], 4.0, 1, fillet1=True),
        edge([50, 50, 50], 4.0, 1, fillet1=False),  # nothing of the original there
    ], [
        face([0, 0, 0.05], 20.2, 3, **{"pull+0.1": False}),  # a loose triangle where the original has a face
        face([7, 0, 0], 30.0, 14, **{"pull+0.1": False}),  # the edges of the face run against loose triangles
        face([0, 7, 0], 12.0, 4, **{"pull+0.1": False}),  # the original fails here too
        face([30, 30, 30], 12.0, 4, **{"pull+0.1": False}),
    ]),
    model("lonely__ours.step", [edge([1, 1, 1], 5.0, 1, fillet1=False)], []),  # no original to pair with: left out
]}


class FusionCompare(unittest.TestCase):
    def setUp(self):
        self.table, self.ours_only, self.alone = fc.compare(REPORT, tolerance=0.1)

    def test_a_pair_is_the_same_place_and_the_same_size(self):
        a = edge([0, 0, 0], 10.0, 1, fillet1=True)
        self.assertIsNotNone(fc.partner(a, [edge([0, 0, 0.01], 10.2, 1)], 0.1))
        self.assertIsNone(fc.partner(a, [edge([0, 0, 0.5], 10.0, 1)], 0.1))  # a hundredth of a millimetre is the same place, half a millimetre is not
        self.assertIsNone(fc.partner(a, [edge([0, 0, 0], 20.0, 1)], 0.1))  # another edge through the same point

    def test_the_four_outcomes_are_counted_by_test(self):
        fillet = self.table[("edges", "fillet1")]
        self.assertEqual((fillet["both ok"], fillet["only ours failed"], fillet["both failed"], fillet["ours failed, no pair"]), (1, 1, 0, 1))
        self.assertEqual(self.table[("edges", "chamfer1")]["both failed"], 1)
        pull = self.table[("faces", "pull+0.1")]
        self.assertEqual((pull["only ours failed"] + pull["both failed"], pull["ours failed, no pair"]), (3, 1))
        self.assertEqual(pull["both failed"], 1)

    def test_the_reason_is_what_differs(self):
        reasons = sorted(r for _, _, _, _, r in self.ours_only)
        self.assertEqual(reasons, ["14 edges against 5", "a loose triangle (3 edges)", "chain 52 edges against 54"])

    def test_a_file_with_no_original_is_left_out_and_the_failures_without_a_pair_are_listed(self):
        self.assertEqual(sorted((n, k) for n, k, _, _ in self.alone), [("part__ours.step", "edges"), ("part__ours.step", "faces")])
        self.assertNotIn("lonely__ours.step", [n for n, *_ in self.ours_only + self.alone])

    def test_the_text_says_it_all(self):
        text = fc.render(self.table, self.ours_only, self.alone)
        self.assertIn("what differs where only ours failed (3 tests)", text)
        self.assertIn("chain 52 edges against 54", text)

    def test_a_skipped_test_is_left_out_and_a_hang_is_a_failure_counted_apart_in_the_pairs_and_the_variants(self):
        skipped, hang = {"skipped": "lenta"}, {"ok": False, "hang": True, "error": "Fusion non risponde"}
        report = {"models": [
            model("p__original.step", [edge([0, 0, 0], 10.0, 1, fillet1=True), edge([5, 0, 0], 10.0, 1, fillet1=True)], [face([0, 0, 0], 20.0, 4, **{"pull+0.1": True})]),
            model("p__ours.step", [edge([0, 0, 0], 10.0, 1, fillet1=True, chamfer1=True), edge([5, 0, 0], 10.0, 1, fillet1=False)], [face([0, 0, 0], 20.0, 4, **{"pull+0.1": True})]),
        ]}
        ours = report["models"][1]["sample"]
        ours["edges"][0]["tests"]["chamfer1"] = skipped  # skipped on ours: no result
        report["models"][0]["sample"]["edges"][1]["tests"]["chamfer1"] = skipped  # skipped on the original: ours has no pair for it
        ours["edges"][1]["tests"]["chamfer1"] = hang  # a hang of ours, the original skipped: a failure with no pair, and a block
        ours["faces"][0]["tests"]["pull-0.1"] = skipped
        ours["faces"][0]["tests"]["pull+0.2"] = hang  # no counterpart in the original
        table, ours_only, alone = fc.compare(report, tolerance=0.1)
        self.assertNotIn(("faces", "pull-0.1"), table)
        self.assertEqual({k: v for k, v in table[("edges", "chamfer1")].items() if v}, {"ours failed, no pair": 1, "blocked": 1})
        self.assertEqual({k: v for k, v in table[("faces", "pull+0.2")].items() if v}, {"ours failed, no pair": 1, "blocked": 1})
        self.assertEqual(table[("edges", "fillet1")]["blocked"], 0)
        self.assertEqual(table[("edges", "fillet1")]["only ours failed"], 1)
        self.assertEqual([t[3] for t in alone], ["chamfer1", "pull+0.2"])
        text = fc.render(table, ours_only, alone)
        self.assertIn("blocked", text)
        # a hang against a hang is a pair that both failed, and a block
        report["models"][0]["sample"]["edges"][1]["tests"]["chamfer1"] = hang
        table, _, _ = fc.compare(report, tolerance=0.1)
        self.assertEqual({k: v for k, v in table[("edges", "chamfer1")].items() if v}, {"both failed": 1, "blocked": 1})
        # the faces of a variant: a skipped test of either is not a pair
        base = [(face([0, 0, 0], 20.0, 4, **{"pull+0.1": True, "pull-0.1": True}), "S")]
        variant = [face([0, 0, 0.1], 20.0, 4, **{"pull+0.1": False, "pull-0.1": False})]
        variant[0]["tests"]["pull-0.1"] = skipped
        out = fc.variants({"part__ours.step": base, "part__ours-nurbs.step": [(variant[0], "S")]})
        self.assertEqual(out["part__ours-nurbs.step"]["S"], {"both ok": 0, "only ours failed": 0, "only the variant failed": 1, "both failed": 0})

    def test_the_code_of_a_failure_is_the_asm_word_of_the_text_and_the_settings_of_a_file_are_those_of_its_longest_prefix(self):
        self.assertEqual(fc.error_code("3 : Raccordo3 / Calcolo non riuscito. // ASM_REBL_REMOVE_FAILED -   Impossibile"), "ASM_REBL_REMOVE_FAILED")
        self.assertEqual(fc.error_code("il corpo non e' valido dopo la prova"), "other")
        self.assertEqual(fc.error_code(None), "other")
        config = {"min_face_mm2": 4.0, "files": {"e-": {"min_face_mm2": 1.0}, "e-census-": {"min_face_mm2": 0.5}}}
        self.assertEqual(fc.config_for_file(config, "e-census-05.step")["min_face_mm2"], 0.5)
        self.assertEqual(fc.config_for_file(config, "e-other.step")["min_face_mm2"], 1.0)
        self.assertEqual(fc.config_for_file(config, "d-part__ours.step")["min_face_mm2"], 4.0)
        self.assertEqual(fc.config_for_file({"min_face_mm2": 4.0}, "x.step")["min_face_mm2"], 4.0)


if __name__ == "__main__":
    unittest.main()
