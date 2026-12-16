#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of fusion_pairs.py on a small report made here (no Fusion, no OpenCASCADE): the pairing is by the place id in the `why`, a hang counts as a failure, a target that
is not the kit's is caught, and the numbers of the tables are the ones that were put in.

    python3 -m unittest discover -s scripts -p test_fusion_pairs.py     (from the repository root)
"""
import contextlib
import io
import json
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import fusion_pairs as fp  # noqa: E402


def edge(index, why, **tests):
    """An edge record of the report: `tests` {op: 'ok' | 'fail' | 'hang'}."""
    results = {"ok": {"ok": True, "seconds": 0.5}, "fail": {"ok": False, "seconds": 0.2}, "hang": {"ok": False, "hang": True, "seconds": 900.0}}
    return {"id": "e%d" % index, "target": {"found": True, "index": index, "why": why}, "tests": {op: results[r] for op, r in tests.items()}}


def model(name, edges):
    return {"file": name, "sample": {"edges": edges, "faces": [], "bodies": []}, "survey": {}}


# ours fails 2 of the 4 places where the original works (one a hang), nurbs fails 1; the places are in a different order in every file (the id pairs them, not the position)
REPORT = {"status": "completo", "files": [], "hangs": [], "config": {"slow_s": 10}, "api_matrix": {}, "models": [
    model("e-p__ours.step", [edge(1, "c-chain @E1: a", fillet1="fail"), edge(2, "c-chain @E2: b", fillet1="hang"), edge(3, "a-line @E3: c", fillet1="ok"), edge(4, "a-line @E4: d", fillet1="fail")]),
    model("e-p__original.step", [edge(1, "c-chain @E2: b", fillet1="ok"), edge(2, "a-line @E4: d", fillet1="fail"), edge(3, "c-chain @E1: a", fillet1="ok"), edge(4, "a-line @E3: c", fillet1="ok")]),
    model("e-p__nurbs.step", [edge(1, "d-spline @E1: a", fillet1="fail"), edge(2, "d-spline @E2: b", fillet1="ok")]),
]}


class Pairs(unittest.TestCase):
    def test_places_pair_the_files_by_the_id_whatever_the_order_and_the_stratum_is_that_of_ours(self):
        data, ops, noid = fp.places(REPORT)
        self.assertEqual((noid, ops["edges"]), (0, ["fillet1"]))
        self.assertEqual({i: v["ops"]["fillet1"] for i, v in data[("e-p", "original")]["edges"].items()}, {"E1": "ok", "E2": "ok", "E3": "ok", "E4": "fail"})
        rows = fp.pairs_of(data, "e-p", "ours", "original", "edges", "fillet1")
        self.assertEqual(sorted(rows), [("E1", "c-chain", "fail", "ok"), ("E2", "c-chain", "hang", "ok"), ("E3", "a-line", "ok", "ok"), ("E4", "a-line", "fail", "fail")])
        self.assertEqual([fp.pair_class(a, b) for _, _, a, b in sorted(rows)], ["ONLY", "ONLY", "both ok", "both failed"])
        nurbs = fp.pairs_of(data, "e-p", "nurbs", "original", "edges", "fillet1")
        self.assertEqual(sorted((i, s) for i, s, _, _ in nurbs), [("E1", "c-chain"), ("E2", "c-chain")])  # ours' stratum, not the nurbs' own `d-spline`

    def test_a_program_with_any_name_is_read_against_the_original_and_against_the_first(self):
        report = {"models": REPORT["models"][:2] + [model("e-p__old.step", [edge(1, "c-chain @E1: a", fillet1="ok"), edge(2, "c-chain @E2: b", fillet1="fail")])]}
        data, ops, _ = fp.places(report)
        text = fp.pairs_section(data, ops, ["e-p"], ["ours", "old"])
        self.assertIn("old against original", text)
        self.assertIn("old against ours", text)
        self.assertRegex(text.split("old against original")[1], r"c-chain\s+1/2 50%")
        self.assertIn("(no file but the original's)", fp.pairs_section(data, ops, ["e-p"], []))

    def test_every_operation_of_a_place_keeps_its_own_outcome(self):
        two = {"models": [model("e-p__ours.step", [edge(1, "c-chain @E1: a", **{"chamfer0.2": "ok", "fillet1": "fail"})])]}
        data, ops, _ = fp.places(two)
        self.assertEqual(ops["edges"], ["chamfer0.2", "fillet1"])
        self.assertEqual(data[("e-p", "ours")]["edges"]["E1"]["ops"], {"chamfer0.2": "ok", "fillet1": "fail"})

    def test_the_table_counts_a_hang_as_a_failure(self):
        data, ops, _ = fp.places(REPORT)
        text = "\n".join(fp.tables(data, ["e-p"], "edges", "fillet1", "ours", "original"))
        self.assertRegex(text, r"c-chain\s+2/2 100% \[34-100\]\s+0\s+2\s+0\s+0")
        self.assertRegex(text, r"ALL\s+2/4 50% \[15-85\]\s+1\s+2\s+0\s+1")
        self.assertIn("e-p", text.split("per part")[1])

    def test_the_whole_report_prints_and_a_why_that_is_not_the_kits_stops_it(self):
        with tempfile.TemporaryDirectory() as tmp:
            report, kit = os.path.join(tmp, "r.json"), os.path.join(tmp, "targets")
            os.mkdir(kit)
            with open(report, "w") as f:
                json.dump(REPORT, f)
            for m in REPORT["models"]:  # the kit's JSON has the same `why` in the same order as the report
                with open(os.path.join(kit, m["file"][:-5] + ".json"), "w") as f:
                    json.dump({"edges": [{"why": e["target"]["why"]} for e in m["sample"]["edges"]]}, f)
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                self.assertEqual(fp.main([report, "--targets", kit, "--only", "pairs"]), 0)
            self.assertIn("edges fillet1: nurbs against ours", out.getvalue())
            with open(os.path.join(kit, "e-p__ours.json"), "w") as f:  # one place moved: the pairing is off
                json.dump({"edges": [{"why": "c-chain @E2: b"}, {"why": "c-chain @E1: a"}, {"why": "a-line @E3: c"}, {"why": "a-line @E4: d"}]}, f)
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                self.assertEqual(fp.main([report, "--targets", kit]), 2)
            self.assertIn("THE PAIRING IS OFF", out.getvalue())


if __name__ == "__main__":
    unittest.main()
