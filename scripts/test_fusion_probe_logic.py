#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of scripts/fusion/SolidifyProbe/probe_logic.py, the part of the Fusion probe that needs no Fusion: configuration,
the deterministic sample, the arithmetic, the progress lines and the two reports.

    python3 -m unittest discover -s scripts -p test_fusion_probe_logic.py     (from the repository root)
"""
import json
import math
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "fusion", "SolidifyProbe"))
import probe_logic as L  # noqa: E402


def write(folder, name, text):
    path = os.path.join(folder, name)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)
    return path


class ConfigTests(unittest.TestCase):
    def test_defaults_without_a_file(self):
        config, warnings = L.load_config(None)
        self.assertEqual(config, L.DEFAULTS)
        self.assertEqual(warnings, [])
        config["chamfer_mm"].append(9)  # the defaults are copied, not shared
        self.assertEqual(L.DEFAULTS["chamfer_mm"], [1, 0.2, 0.05])

    def test_the_shipped_config_is_valid_and_equals_the_defaults(self):
        config, warnings = L.load_config(os.path.join(HERE, "fusion", "SolidifyProbe", "config.json"))
        self.assertEqual(warnings, [])
        for key, value in config.items():
            self.assertEqual(value, L.DEFAULTS[key], key)

    def test_the_config_in_the_folder_of_the_files_wins(self):
        with tempfile.TemporaryDirectory() as d, tempfile.TemporaryDirectory() as k:
            beside = write(d, "config.json", json.dumps({"time_limit_s": 30}))
            config, warnings = L.load_config_for(k, beside)  # no file in the kit: the one beside the script
            self.assertEqual((config["time_limit_s"], warnings), (30, []))
            write(k, "config.json", json.dumps({"edges_per_class": 0, "time_limit_s": 600}))
            config, warnings = L.load_config_for(k, beside)  # the kit's, whole: not merged with the other
            self.assertEqual((config["edges_per_class"], config["time_limit_s"]), (0, 600))
            self.assertEqual(len(warnings), 1)

    def test_a_kit_that_mixes_tests_sets_them_by_the_prefix_of_the_file_name(self):
        files = {"a-": {"edges_per_class": 0, "faces_per_class": 0}, "a-long": {"time_limit_s": 600}, "b-": {"faces_per_class": 200, "show_progress": False, "nope": 1, "pull_mm": [0]}}
        with tempfile.TemporaryDirectory() as d:
            config, warnings = L.load_config(write(d, "config.json", json.dumps({"edges_per_class": 8, "files": files})))
        self.assertEqual(len(warnings), 3)  # show_progress, nope and pull_mm [0] are left out
        self.assertEqual(config["files"]["b-"], {"faces_per_class": 200})
        run = lambda name: L.config_for_file(config, name)
        self.assertEqual((run("c-x.step")["edges_per_class"], run("c-x.step")["faces_per_class"]), (8, 4))  # no prefix: the run's own
        self.assertEqual((run("a-x.step")["edges_per_class"], run("a-x.step")["faces_per_class"]), (0, 0))
        self.assertEqual((run("a-long.step")["time_limit_s"], run("a-long.step")["edges_per_class"]), (600, 8))  # the longest prefix only
        self.assertEqual(run("b-1.step")["faces_per_class"], 200)
        self.assertEqual(config["faces_per_class"], 4)  # the run's config is not changed

    def test_show_progress_is_a_boolean(self):
        with tempfile.TemporaryDirectory() as d:
            config, warnings = L.load_config(write(d, "a.json", json.dumps({"show_progress": False})))
            self.assertEqual((config["show_progress"], warnings), (False, []))
            config, warnings = L.load_config(write(d, "b.json", json.dumps({"show_progress": "no"})))
        self.assertEqual(config["show_progress"], True)
        self.assertEqual(len(warnings), 1)

    def test_overrides_and_warnings(self):
        with tempfile.TemporaryDirectory() as d:
            path = write(d, "config.json", json.dumps({"_note": "x", "time_limit_s": 30, "chamfer_mm": 2, "edges_per_class": 3.5, "pull_mm": [0], "fillet_mm": True, "nope": 1, "min_angle_deg": 91, "input_dir": "~/x"}))
            config, warnings = L.load_config(path)
        self.assertEqual(config["time_limit_s"], 30)
        self.assertEqual(config["chamfer_mm"], [2])  # one number is a list of one
        self.assertEqual(config["edges_per_class"], 8)  # 3.5 is no count
        self.assertEqual(config["pull_mm"], [0.1, -0.1])  # 0 is no distance
        self.assertEqual(config["fillet_mm"], [1, 0.2])  # a boolean is no number
        self.assertEqual(config["min_angle_deg"], 20.0)
        self.assertNotIn("~", config["input_dir"])
        self.assertEqual(len(warnings), 5)
        self.assertTrue(any("nope" in w for w in warnings))
        self.assertFalse(any("_note" in w for w in warnings))

    def test_damaged_file_gives_the_defaults_and_a_warning(self):
        with tempfile.TemporaryDirectory() as d:
            for text in ("{not json", "[1, 2]"):
                config, warnings = L.load_config(write(d, "config.json", text))
                self.assertEqual(config, L.DEFAULTS)
                self.assertEqual(len(warnings), 1)

    def test_byte_order_mark_is_accepted(self):
        # Windows Notepad writes one
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "config.json")
            with open(path, "wb") as f:
                f.write(b"\xef\xbb\xbf" + json.dumps({"time_limit_s": 45}).encode())
            self.assertEqual(L.load_config(path)[0]["time_limit_s"], 45)

    def test_step_files_sorted_without_case_and_not_recursive(self):
        with tempfile.TemporaryDirectory() as d:
            for name in ("b.STEP", "A.step", "c.stp", "d.txt", "e.step.bak"):
                write(d, name, "x")
            os.mkdir(os.path.join(d, "sub.step"))
            write(os.path.join(d, "sub.step"), "inner.step", "x")
            self.assertEqual([os.path.basename(f) for f in L.list_step_files(d)], ["A.step", "b.STEP", "c.stp"])


class OperationTests(unittest.TestCase):
    def test_ids_and_order_of_the_edge_tests(self):
        ids = [o["id"] for o in L.edge_ops(L.DEFAULTS)]
        self.assertEqual(ids, ["chamfer1", "fillet1", "chamfer0.2", "fillet0.2", "chamfer0.05", "chamfer1_single"])
        ops = {o["id"]: o for o in L.edge_ops(L.DEFAULTS)}
        self.assertFalse(ops["chamfer1_single"]["tangent"])
        self.assertTrue(all(o["tangent"] for o in L.edge_ops(L.DEFAULTS) if o["id"] != "chamfer1_single"))

    def test_face_tests_and_odd_configurations(self):
        self.assertEqual([o["id"] for o in L.face_ops(L.DEFAULTS)], ["pull+0.1", "pull-0.1"])
        self.assertEqual([o["id"] for o in L.edge_ops(dict(L.DEFAULTS, fillet_mm=[], chamfer_mm=[0.5]))], ["chamfer0.5", "chamfer0.5_single"])
        self.assertEqual(L.edge_ops(dict(L.DEFAULTS, fillet_mm=[], chamfer_mm=[])), [])

    def test_units(self):
        self.assertEqual(L.cm_to_mm(0.1), 1.0)
        self.assertEqual(L.mm_to_cm(1.0), 0.1)
        self.assertAlmostEqual(L.cm2_to_mm2(2.0), 200.0)
        self.assertAlmostEqual(L.cm3_to_mm3(1.0), 1000.0)
        # the control block: 20 x 20 x 10 mm, hole of radius 3 mm, is 3717.26 mm3 and 3.71726 cm3
        v_cm3 = 2.0 * 2.0 * 1.0 - math.pi * 0.3 * 0.3 * 1.0
        self.assertAlmostEqual(L.cm3_to_mm3(v_cm3), 4000 - math.pi * 90, places=6)

    def test_edge_classes(self):
        self.assertEqual([L.edge_class(*a) for a in (("circle",), ("arc",), ("line",), ("nurbs", 3), ("nurbs", 1), ("polyline",), ("other",))], ["cerchio", "arco", "segmento", "nurbs", "polilinea", "polilinea", "altro"])


class SampleTests(unittest.TestCase):
    ITEMS = [{"p": [float(i), (i * 7) % 5 + 0.5, -i / 3.0], "len": 2.0 + i / 7.0} for i in range(60)]

    def key(self, it):
        return L.edge_key(it["p"], it["len"])

    def test_same_sample_whatever_the_order_and_every_time(self):
        a = L.sample_order(self.ITEMS, self.key)
        b = L.sample_order(list(reversed(self.ITEMS)), self.key)
        self.assertEqual([self.key(x) for x in a], [self.key(x) for x in b])
        self.assertEqual(sorted(self.key(x) for x in a), sorted(self.key(x) for x in self.ITEMS))
        self.assertEqual([self.key(x) for x in a[:5]], [self.key(x) for x in L.sample_order(self.ITEMS, self.key)[:5]])
        self.assertNotEqual([self.key(x) for x in a], [self.key(x) for x in self.ITEMS])  # scattered, not in the given order

    def test_golden_first_keys(self):
        # a change of this order would silently change which edges the maintainer's runs test: it must be deliberate
        first = [self.key(x) for x in L.sample_order(self.ITEMS, self.key)[:3]]
        self.assertEqual(first, ["48.000,1.500,-16.000,8.857", "28.000,1.500,-9.333,6.000", "36.000,2.500,-12.000,7.143"])

    def test_identical_keys_keep_the_given_order(self):
        twin = [{"p": [1.0, 2.0, 3.0], "len": 5.0, "n": n} for n in range(4)]
        self.assertEqual([x["n"] for x in L.sample_order(twin, self.key)], [0, 1, 2, 3])

    def test_dihedral(self):
        self.assertAlmostEqual(L.dihedral_deviation_deg((0, 0, 1), (1, 0, 0)), 90.0)
        self.assertAlmostEqual(L.dihedral_deviation_deg((0, 0, 1), (0, 0, -1)), 0.0)  # a flat join, normals opposite
        self.assertAlmostEqual(L.dihedral_deviation_deg((0, 0, 1), (0, math.sin(0.5), math.cos(0.5))), math.degrees(0.5))
        self.assertIsNone(L.dihedral_deviation_deg((0, 0, 0), (1, 0, 0)))

    def test_circle_fit(self):
        ideal = L.circle_fit((5, 5, 10), (0, 0, 1), (0, 0, 10), (0, 0, 1), True)
        self.assertEqual(ideal, {"offset_mm": 0.0, "tilt_deg": 0.0})
        off = L.circle_fit((5, 5, 10.004), (0, 0, 1), (0, 0, 10), (0, 0, -1), True)
        self.assertAlmostEqual(off["offset_mm"], 0.004, places=7)
        tilted = L.circle_fit((5, 5, 10), (math.sin(0.001), 0, math.cos(0.001)), (0, 0, 10), (0, 0, 1), True)
        self.assertAlmostEqual(tilted["tilt_deg"], math.degrees(0.001), places=5)
        # on a cylinder of axis z through (1, 1): a circle centred on the axis at any height is on it
        self.assertEqual(L.circle_fit((1, 1, 7), (0, 0, 1), (1, 1, 0), (0, 0, 1), False)["offset_mm"], 0.0)
        self.assertAlmostEqual(L.circle_fit((1.5, 1, 7), (0, 0, 1), (1, 1, 0), (0, 0, 1), False)["offset_mm"], 0.5)
        self.assertIsNone(L.circle_fit((0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 1), True))

    def test_finding_an_edge_again(self):
        ref = (10.0, [1.0, 2.0, 3.0])
        self.assertTrue(L.same_place(*ref, 10.0004, [1.0, 2.0004, 3.0]))
        self.assertFalse(L.same_place(*ref, 10.01, [1.0, 2.0, 3.0]))
        self.assertFalse(L.same_place(*ref, 10.0, [1.0, 2.1, 3.0]))
        candidates = [(0, 5.0, [1.0, 2.0, 3.0]), (1, 10.0, [9.0, 9.0, 9.0]), (2, 10.0, [1.0, 2.0, 3.0004]), (3, 10.0, [1.0, 2.0, 3.0001])]
        self.assertEqual(L.find_again(*ref, candidates), 3)  # the nearest of the two that fit
        self.assertIsNone(L.find_again(*ref, candidates[:2]))


class StatisticsTests(unittest.TestCase):
    def test_chain_histogram(self):
        h = L.chain_histogram([1, 1, 2, 3, 3, 7, 40, 150])
        self.assertEqual(h["chains"], 8)
        self.assertEqual(h["edges"], 207)
        self.assertEqual(h["longest"], 150)
        self.assertEqual(h["chains_by_size"], {"1": 2, "2": 1, "3": 2, "4-9": 1, "10-99": 1, "100+": 1})
        self.assertEqual(h["edges_by_chain_size"]["100+"], 150)
        self.assertEqual(h["edges_in_chains_over_3_pct"], round(100.0 * 197 / 207, 1))
        self.assertEqual(L.chain_histogram([])["longest"], 0)

    def test_errors_are_counted_as_one_when_only_the_numbers_differ(self):
        texts = ["3 : Chamfer12 failed at 0.05", "3 : Chamfer13 failed at 0.2", "RuntimeError: boom", "3 : Chamfer14  failed at 1", "other", "other"]
        top = L.top_errors(texts, 3)
        self.assertEqual(top[0], ("3 : Chamfer12 failed at 0.05", 3))
        self.assertEqual(top[1], ("other", 2))
        self.assertEqual(top[2], ("RuntimeError: boom", 1))
        self.assertEqual(L.top_errors([], 3), [])
        self.assertEqual(L.normalize_error(None), "")

    def test_clip(self):
        self.assertEqual(L.clip("abc", 10), "abc")
        self.assertEqual(len(L.clip("x" * 1000, 50)), 50)

    def test_restored(self):
        before = {"volume_mm3": 3717.26, "area_mm2": 2000.0, "solid": True, "faces": 7, "edges": 15}
        self.assertTrue(L.volume_restored(before, dict(before)))
        self.assertTrue(L.volume_restored(before, dict(before, volume_mm3=3717.26 + 1e-6)))
        self.assertFalse(L.volume_restored(before, dict(before, volume_mm3=3717.0)))
        self.assertFalse(L.volume_restored(before, dict(before, faces=8)))  # volume alone is too coarse for a 0.05 mm chamfer
        self.assertFalse(L.volume_restored(before, dict(before, solid=False)))
        self.assertFalse(L.volume_restored(before, None))
        self.assertFalse(L.volume_restored(None, before))

    def test_pull_ratio(self):
        self.assertEqual(L.pull_ratio(37.17, 371.7, 0.1), 1.0)
        self.assertEqual(L.pull_ratio(-37.17, 371.7, -0.1), 1.0)
        self.assertIsNone(L.pull_ratio(None, 100.0, 0.1))
        self.assertIsNone(L.pull_ratio(1.0, 0.0, 0.1))


def test_model(file="model-g.step", ok=True):
    def test(ok_, err=None, **extra):
        t = {"ok": ok_, "seconds": 0.2}
        if err:
            t["error"] = err
        t.update(extra)
        return t

    edges = [
        {"id": "cerchio#1", "class": "cerchio", "tests": {"chamfer1": test(False, "3 : Cannot create at size 1"), "fillet1": test(True)}},
        {"id": "cerchio#2", "class": "cerchio", "tests": {"chamfer1": test(False, "3 : Cannot create at size 2"), "fillet1": test(True, dirty=True)}},
        {"id": "segmento#1", "class": "segmento", "tests": {"chamfer1": test(True), "fillet1": test(False, "boom", script_error="AttributeError")}},
    ]
    faces = [{"id": "cilindro#1", "class": "cilindro", "tests": {"pull+0.1": test(True), "pull-0.1": test(True)}}]
    return {
        "file": file,
        "bytes": 1234,
        "status": "ok" if ok else "errore_importazione",
        "partial_reason": None,
        "import": {"ok": True, "seconds": 3.21, "bodies": 1, "solids": 1, "volume_mm3": 1302.0, "area_mm2": 900.0, "bbox_mm": {"min": [0, 0, 0], "max": [20, 20, 10]}, "units": "mm", "warnings": ["Base1: warning x"]}
        if ok
        else {"ok": False, "seconds": 0.5, "error": "RuntimeError: 3 : bad file", "last_error": [3, "bad"]},
        "geometry": {"faces_total": 76, "edges_total": 150, "faces_by_type": {"piano": {"count": 56, "area_mm2": 1.0}, "cilindro": {"count": 13, "area_mm2": 2.0}}, "faces_le3_edges": 4, "edges_by_class": {"segmento": 120, "cerchio": 30}, "chains": L.chain_histogram([1, 1, 3, 12]), "scan_note": ""},
        "sample": {"edges": edges, "faces": faces, "skipped": {}, "planned_tests": 14},
    }


class SummaryTests(unittest.TestCase):
    def test_summary_counts_tried_ok_errors_and_not_run(self):
        s = L.summarize_model(test_model())
        self.assertEqual(s["by_class"]["cerchio"]["chamfer1"], {"tried": 2, "ok": 0})
        self.assertEqual(s["by_class"]["cerchio"]["fillet1"], {"tried": 2, "ok": 2})
        self.assertEqual(s["by_class"]["cilindro"]["pull+0.1"], {"tried": 1, "ok": 1})
        self.assertEqual((s["tried"], s["ok"], s["planned"], s["not_run"]), (8, 5, 14, 6))
        self.assertEqual((s["script_errors"], s["dirty"]), (1, 1))
        self.assertEqual(s["top_errors"][0], {"text": "3 : Cannot create at size 1", "count": 2})

    def test_status(self):
        report = {"models": [test_model(), test_model("b.step", ok=False)]}
        self.assertEqual(L.report_status({"models": [test_model()]}), ("completo", ""))
        status, note = L.report_status(report)
        self.assertEqual(status, "parziale")
        self.assertIn("b.step", note)
        self.assertEqual(L.report_status(report, cancelled=True)[0], "interrotto")
        self.assertEqual(L.report_status(report, script_error="x", cancelled=True), ("errore_script", "x"))


class InfrastructureTests(unittest.TestCase):
    def test_deadline_with_a_fake_clock(self):
        now = [100.0]
        d = L.Deadline(120, clock=lambda: now[0])
        self.assertFalse(d.expired())
        now[0] = 219.9
        self.assertFalse(d.expired())
        now[0] = 220.0
        self.assertTrue(d.expired())

    def test_progress_lines_are_on_disk_before_the_log_is_closed(self):
        with tempfile.TemporaryDirectory() as d:
            now = [10.0]
            log = L.ProgressLog(os.path.join(d, "p.jsonl"), clock=lambda: now[0])
            now[0] = 12.5
            log.write("op_start", model="é.step", op="chamfer1", target="cerchio#1")
            with open(os.path.join(d, "p.jsonl"), encoding="utf-8") as f:  # read while still open: the line must be there
                line = json.loads(f.readline())
            self.assertEqual(line, {"t": 2.5, "event": "op_start", "model": "é.step", "op": "chamfer1", "target": "cerchio#1"})
            log.close()

    def test_atomic_write_replaces_whole(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "r.json")
            L.atomic_write(path, "one")
            L.atomic_write(path, "two\n")
            with open(path, encoding="utf-8") as f:
                self.assertEqual(f.read(), "two\n")
            self.assertEqual(os.listdir(d), ["r.json"])


class ReportTests(unittest.TestCase):
    def make(self):
        config, warnings = L.load_config(None)
        report = L.new_report(config, warnings + ["una nota"], "2706.1.17", "Windows-11", "3.12.0", "C:/step", "C:/out", ["C:/step/model-g.step", "C:/step/b.step"], "2026-11-23T10:00:00+01:00")
        report["models"] = [test_model(), test_model("b.step", ok=False)]
        report["control"] = {"ok": True, "note": "smusso e foro ok"}
        report["status"], report["status_note"] = L.report_status(report)
        for m in report["models"]:
            m["summary"] = L.summarize_model(m)
        return report

    def test_json_is_valid_and_carries_the_header(self):
        data = json.loads(L.render_json(self.make()))
        self.assertEqual((data["schema"], data["schema_version"]), ("solidify-fusion-probe", 1))
        self.assertEqual(data["fusion_version"], "2706.1.17")
        self.assertEqual(data["os"], "Windows-11")
        self.assertEqual(data["started"], "2026-11-23T10:00:00+01:00")
        self.assertEqual(data["files"], ["model-g.step", "b.step"])

    def test_markdown_has_a_table_per_model_and_the_errors(self):
        text = L.render_markdown(self.make())
        self.assertIn("**Stato: parziale**", text)
        self.assertIn("## model-g.step - ok", text)
        self.assertIn("| cerchio intero | 0/2 | 2/2 |", text)  # chamfer1 and fillet1 of the circles
        self.assertIn("| faccia cilindrica | 1/1 | 1/1 |", text)
        self.assertIn("1. (2 volte) `3 : Cannot create at size 1`", text)
        self.assertIn("Importazione fallita", text)
        self.assertIn("RuntimeError: 3 : bad file", text)
        self.assertIn("ATTENZIONE: 1 prove sono finite con un errore dello script", text)
        self.assertIn("Prove non eseguite per il limite di tempo: 6 su 14", text)
        self.assertIn("Avviso di configurazione: una nota", text)

    def test_markdown_while_a_model_is_running_and_with_no_models(self):
        report = self.make()
        report["models"] = [{"file": "x.step", "status": "in_corso", "import": {}, "geometry": {}, "sample": {"edges": [], "faces": [], "planned_tests": 0}}]
        text = L.render_markdown(report)
        self.assertIn("in corso", text)
        report["models"] = []
        self.assertIn("# Rapporto SolidifyProbe", L.render_markdown(report))

    def test_pipes_and_newlines_in_error_texts_do_not_break_a_table(self):
        self.assertEqual(L._md_text("a|b\nc"), "a/b c")

    def test_a_big_run_stays_small(self):
        # 7 models, 5 edge classes x 8 edges x 6 tests with a long error text each, 8 faces x 2: the brief asks for a few MB at most
        report = self.make()
        model = test_model()
        err = "RuntimeError: 3 : " + "x" * 700
        tests = {o["id"]: {"ok": False, "seconds": 0.123, "error": L.clip(err), "last_error": [3, L.clip(err)], "health": "error", "volume_delta_mm3": -0.0123, "body_valid_after": True, "restored": True} for o in L.edge_ops(L.DEFAULTS)}
        face = {"faces": [{"type": "piano", "area_mm2": 123.456, "edges": 4}] * 2, "mid_mm": [1.0, 2.0, 3.0], "point_mm": [1.0, 2.0, 3.0], "length_mm": 5.0, "index": 3, "chain": 1, "dihedral_deg": 90.0, "circle_fit": [{}, {}]}
        model["sample"]["edges"] = [dict(face, id="c#%d" % i, **{"class": "cerchio", "tests": dict(tests)}) for i in range(40)]
        report["models"] = [json.loads(json.dumps(model)) for _ in range(7)]
        self.assertLess(len(L.render_json(report)), 3 * 1024 * 1024)
        self.assertLess(len(L.render_markdown(report)), 100 * 1024)


if __name__ == "__main__":
    unittest.main()
