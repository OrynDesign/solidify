#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of the kit 10 (kit10/build_chains.py: the places and their ids, the config, the estimate) and of its analyser (kit10/an10.py: the indicator, the chain table, the before and after and
the stop on a pairing that is off), on small reports made here. They need no Fusion and no build server (the builder is imported, not run).

    python3 -m unittest discover -s scripts -p test_kit10.py     (from the repository root)
"""
import contextlib
import io
import json
import math
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "kit10"))
import an10  # noqa: E402
import build_chains as bc  # noqa: E402
import ladder  # noqa: E402


def entry(orig, mid, stratum="c-chain"):
    return {"orig": orig, "stratum": stratum, "original": {"mid": mid, "kind": "arc", "length": 5.0}, "ours": {"mid": mid, "kind": "line", "length": 1.0}, "pieces": 5, "chain_mm": 5.0, "sides": ["cylinder", "plane"], "blend": False}


class Places(unittest.TestCase):
    def test_a_place_of_the_baseline_keeps_its_id_even_when_ours_has_changed_it(self):
        prior = {"E3": [1.0, 2.0, 3.0], "E7": [4.0, 5.0, 6.0]}
        found, lost = bc.pick_places([entry(0, [1.0, 2.0, 3.0], "d-spline"), entry(1, [9.0, 9.0, 9.0]), entry(2, [9.5, 9.0, 9.0], "a-line")], prior, top=20)
        self.assertEqual([(i, e["stratum"], e["ours_stratum"]) for i, e in found], [("E3", "c-chain", "d-spline"), ("E21", "c-chain", "c-chain")])  # the new place after the highest id of ANY place of the baseline; a-line is no place
        self.assertEqual(lost, ["E7"])  # the baseline's place that the file no longer has

    def test_the_baseline_gives_its_places_and_the_highest_id_of_any_stratum(self):
        with tempfile.TemporaryDirectory() as tmp:
            os.makedirs(tmp + "/targets")
            edges = [{"places": ["E1"], "stratum": "c-chain", "mid_mm": [1.0, 2.0, 3.0]}, {"places": ["E9"], "stratum": "d-spline", "mid_mm": [4.0, 5.0, 6.0]}]
            with open(tmp + "/targets/p__original.json", "w", encoding="utf-8") as f:
                json.dump({"edges": edges}, f)
            self.assertEqual(bc.prior_places(tmp, "p"), ({"E1": [1.0, 2.0, 3.0]}, 9))
            self.assertEqual(bc.prior_places(tmp, "q"), ({}, 0))

    def test_the_ids_are_in_numeric_order_and_never_repeat(self):
        found, _ = bc.pick_places([entry(n, [float(n), 0.0, 0.0]) for n in range(12)], {})
        self.assertEqual([i for i, _ in found], ["E%d" % n for n in range(1, 13)])

    def test_the_why_of_a_target_has_the_place_in_the_format_of_the_kit_9(self):
        found, _ = bc.pick_places([entry(0, [1.0, 2.0, 3.0])], {"E5": [1.0, 2.0, 3.0]})
        t = bc.targets_of(found, "original")[0]
        self.assertEqual(t["why"], "c-chain @E5: nostro line (catena di 5), originale arc")
        self.assertEqual(t["places"], ["E5"])


class Config(unittest.TestCase):
    def test_the_config_is_valid_for_the_probe_and_asks_only_for_the_targets(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "config.json")
            with open(path, "w", encoding="utf-8") as f:
                json.dump(bc.make_config(["a__ours", "a__original", "b__ours"], {"a__ours", "a__original"}), f)
            config, warnings = bc.pl.load_config(path)
        self.assertEqual(warnings, [])
        self.assertEqual((config["pull_mm"], config["battery"], config["targets_only"], config["chamfer_mm"], config["fillet_mm"]), ([], [], True, [0.2], [1]))
        self.assertEqual(sorted(config["files"]), ["a__original", "a__ours"])
        self.assertIn("chains", config["files"]["a__ours"]["survey"])
        self.assertNotIn("chains", config["survey"])

    def test_the_estimate_counts_the_targets_the_chains_and_the_blocks(self):
        base, total = bc.estimate({"a__ours": (100, 1000)}, set())
        self.assertAlmostEqual(base, 0.7 + 2.2 + 1.0 + 3.4 + 0.02 + 76.0)
        self.assertGreater(total, base)
        self.assertAlmostEqual(bc.estimate({"a__ours": (100, 1000)}, {"a__ours"})[0] - base, 1.7)


class Ladder(unittest.TestCase):
    def test_the_ladder_has_every_way_of_writing_the_corner_once_for_each_turn(self):
        names = [ladder.name_of(*s) for s in ladder.specs()]
        self.assertEqual(len(names), len(set(names)))
        self.assertEqual(len(names), 2 * (1 + len(ladder.CHORDS) + len(ladder.ARCS) + len(ladder.LINES)) - 1)  # a collinear chain has no convex and concave
        self.assertTrue(all(an10.LADDER.match(n) for n in names))

    def test_each_step_is_a_solid_whose_target_is_the_middle_edge_and_its_joints_bend_as_said(self):
        import fusion_classes as fcl
        import kit_targets as kt
        from OCP.BRepCheck import BRepCheck_Analyzer
        for spec in (("chords", "convex", 16), ("arcs", "concave", 2000), ("exact", "convex", 0), ("lines", "convex", 10), ("lines", "concave", 500)):
            with self.subTest(spec=spec), tempfile.TemporaryDirectory() as tmp:
                stem = ladder.write(tmp, *spec)
                step = fcl.Step.read("%s/%s__ours.step" % (tmp, stem))
                self.assertTrue(BRepCheck_Analyzer(step.shape).IsValid())
                with open("%s/targets/%s__ours.json" % (tmp, stem), encoding="utf-8") as f:
                    target = json.load(f)["edges"][0]
                rows = kt.edge_rows(step)[0]
                near = kt.edges_at(rows, kt.edge_boxes(rows), target["mid_mm"], 1e-6)
                self.assertEqual(len(near), 1)
                row = rows[next(iter(near))]
                self.assertAlmostEqual(row["length"], target["length_mm"], places=6)
                self.assertTrue(row["sharp"])  # 90 degrees between the top face and the wall
                bends = [math.degrees(math.acos(max(-1.0, min(1.0, float(-row["away"][end] @ o["away"][o["ends"].index(v)]))))) for end, v in enumerate(row["ends"])
                         for o in rows if o is not row and o["sharp"] and v in o["ends"] and spec[0] != "exact"]
                self.assertEqual(len(bends), 0 if spec[0] == "exact" else 2)
                for b in bends:
                    self.assertAlmostEqual(b, ladder.kink_of(spec[0], spec[2]), places=3)


class Intermediate(unittest.TestCase):
    def test_the_config_of_the_kit_10a_surveys_everything_tests_only_the_ladder_and_runs_the_battery_on_two_parts(self):
        stems = ["e-part_42__ours", "e-part_42__original"]
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "config.json")
            with open(path, "w", encoding="utf-8") as f:
                json.dump(bc.make_config_10a(stems), f)
            config, warnings = bc.pl.load_config(path)
        self.assertEqual(warnings, [])
        self.assertEqual((config["survey"], config["pull_mm"], config["edges_per_class"], config["faces_per_class"], config["battery_v2"]), (["census", "chains", "physical"], [], 0, 0, True))
        self.assertEqual(bc.pl.config_for_file(config, "k-ladder-arcs-convex-k0500__ours.step")["survey"], ["chains"])
        self.assertEqual(bc.pl.config_for_file(config, stems[1] + ".step")["battery"], ["shell", "draft", "split_face", "hole"])
        self.assertEqual(bc.pl.config_for_file(config, "a-part_27__ours.step")["battery"], [])  # no battery elsewhere

    def test_the_estimate_of_the_kit_10a_grows_with_the_faces_the_ladder_and_the_battery(self):
        base, total = bc.estimate_10a({"a": 1000}, 0, 0)
        self.assertAlmostEqual(base, 0.7 + 2.2 + 1.0 + 1.7 + 0.02)
        self.assertGreater(bc.estimate_10a({"a": 1000}, 10, 0)[0], base)
        self.assertAlmostEqual(bc.estimate_10a({"a": 1000}, 0, 5)[0] - base, 18.0)
        self.assertAlmostEqual(total - base, 540)  # the block: the budget of 240 s and a restart of 300 s


def record(why, chain, mid, **tests):
    """A record of an edge target of a report: `tests` are `op=outcome` (ok, fail, hang, skipped)."""
    result = {op: ({"skipped": "x"} if o == "skipped" else {"ok": o == "ok", "hang": o == "hang"}) for op, o in tests.items()}
    return {"target": {"found": True, "why": why}, "chain": chain, "mid_mm": mid, "tests": result}


def report(places, finished="t"):
    """{part: {id: (ours tests, original tests, ours chain, original chain, ours kind)}} -> a report with the two files of each part."""
    models = []
    for part, ids in places.items():
        for side in ("ours", "original"):
            sample = []
            for i, (o, g, co, cg, kind) in ids.items():
                why = "c-chain @%s: nostro %s (catena di 4), originale arc" % (i, kind)
                sample.append(record(why, co if side == "ours" else cg, [float(i[1:]), 0.0, 0.0], **(o if side == "ours" else g)))
            models.append({"file": "%s__%s.step" % (part, side), "sample": {"edges": sample}})
    return {"finished": finished, "status": "completo", "models": models}


OK, FAIL = {"chamfer0.2": "ok"}, {"chamfer0.2": "fail"}


class Analyser(unittest.TestCase):
    def run_an(self, *argv, reports=()):
        with tempfile.TemporaryDirectory() as tmp:
            paths = []
            for n, r in enumerate(reports):
                paths.append(os.path.join(tmp, "r%d.json" % n))
                with open(paths[-1], "w", encoding="utf-8") as f:
                    json.dump(r, f)
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                code = an10.main(paths[:1] + [x for pair in zip(argv, paths[1:]) for x in pair])
        return code, out.getvalue()

    def test_the_indicator_is_ours_ok_over_the_places_where_the_original_works(self):
        r = report({"p": {"E1": (OK, OK, 1, 4, "line"), "E2": (FAIL, OK, 1, 4, "line"), "E3": (FAIL, OK, 5, 5, "arc"), "E4": (OK, FAIL, 1, 1, "line"), "E5": ({"chamfer0.2": "hang"}, OK, 1, 4, "line"),
                        "E6": ({"chamfer0.2": "skipped"}, OK, 1, 4, "line")}})
        code, text = self.run_an(reports=[r])
        self.assertEqual(code, 0)
        self.assertIn("chamfer0.2: 1/4 25%", text)  # E1 works; E2, E3 and the hang fail; E4 is no place (the original fails) and E6 is left out
        self.assertIn("(+1 skipped: if all failed 1/5 20%", text)
        self.assertRegex(text, r"line\s+1/3 33%")
        self.assertRegex(text, r"arc\s+0/1 0%")

    def test_the_chain_table_compares_fusion_chains_of_ours_and_the_original(self):
        r = report({"p": {"E1": (OK, OK, 1, 4, "line"), "E2": (FAIL, OK, 1, 4, "line"), "E3": (OK, OK, 4, 4, "arc")}})
        text = self.run_an(reports=[r])[1]
        self.assertRegex(text, r"ours shorter\s+2 places\s+1/2")
        self.assertRegex(text, r"equal\s+1 places\s+1/1")

    def test_before_and_after_count_the_transitions_on_the_same_places(self):
        before = report({"p": {"E1": (FAIL, OK, 1, 4, "line"), "E2": (OK, OK, 1, 4, "line"), "E3": (FAIL, OK, 1, 4, "line"), "E4": (FAIL, FAIL, 1, 4, "line")}})
        after = report({"p": {"E1": (OK, OK, 4, 4, "bspline"), "E2": (FAIL, OK, 1, 4, "line"), "E3": (FAIL, OK, 1, 4, "line"), "E4": (OK, FAIL, 1, 4, "line"), "E9": (OK, OK, 1, 4, "line")}})
        code, text = self.run_an("--before", reports=[after, before])
        self.assertEqual(code, 0)
        self.assertIn("4 places in both", text)  # E9 is new, E4 has no original that works
        self.assertIn("FAILED -> WORKED 1", text)
        self.assertIn("WORKED -> FAILED 1", text)
        self.assertIn("failed -> failed 1", text)
        self.assertIn("control, the original: 4 of 4 places give the same", text)

    def test_the_ladder_table_gives_the_bend_the_tests_and_fusions_chain_of_each_corner(self):
        r = {"finished": "t", "status": "completo", "models": []}
        for name, chain, outcome in (("k-ladder-chords-convex-n016", 1, "fail"), ("k-ladder-arcs-concave-k0500", 5, "ok")):
            why = "ladder @E1: x"
            r["models"].append({"file": name + "__ours.step", "sample": {"edges": [record(why, chain, [0, 0, 0], **{"chamfer0.2": outcome, "chamfer0.2_single": "fail", "fillet1": "ok"})]}})
        text = self.run_an(reports=[r])[1]
        self.assertRegex(text, r"convex\s+chords\s+5.625\s+fail\s+fail\s+ok\s+1")
        self.assertRegex(text, r"concave\s+arcs\s+0.5\s+ok\s+fail\s+ok\s+5")

    def test_the_originals_of_another_report_complete_a_kit_that_has_only_ours(self):
        places = {"p": {"E1": (OK, OK, 1, 4, "line"), "E2": (FAIL, OK, 1, 4, "line")}}
        full = report(places)
        ours_only = {"finished": "t", "status": "completo", "models": [m for m in report(places)["models"] if m["file"].endswith("__ours.step")]}
        self.assertIn("0 places of the stratum c-chain with both files", self.run_an(reports=[ours_only])[1])
        code, text = self.run_an("--originals", reports=[ours_only, full])
        self.assertEqual(code, 0)
        self.assertIn("chamfer0.2: 1/2 50%", text)

    def test_an_id_that_is_another_place_in_the_original_stops_with_status_2(self):
        r = report({"p": {"E1": (OK, OK, 1, 4, "line")}})
        for m in r["models"]:
            if m["file"].endswith("__original.step"):
                m["sample"]["edges"][0]["target"]["why"] = "d-spline @E1: nostro line (catena di 4), originale arc"  # the E1 of another stratum: ids that two kits use for two places
        code, text = self.run_an(reports=[r])
        self.assertEqual(code, 2)
        self.assertIn("THE PAIRING IS OFF", text)

    def test_a_pairing_that_is_off_stops_with_status_2_and_no_tables(self):
        before = report({"p": {"E1": (OK, OK, 1, 4, "line")}})
        after = report({"p": {"E1": (OK, OK, 1, 4, "line")}})
        for m in after["models"]:
            if m["file"].endswith("__original.step"):
                m["sample"]["edges"][0]["mid_mm"] = [5.0, 5.0, 5.0]  # the original's edge of the place E1 is elsewhere: the places are shifted
        code, text = self.run_an("--before", reports=[after, before])
        self.assertEqual(code, 2)
        self.assertIn("THE PAIRING IS OFF", text)
        self.assertNotIn("INDICATOR", text)


if __name__ == "__main__":
    unittest.main()
