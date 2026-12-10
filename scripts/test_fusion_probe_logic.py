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
import time
import unittest
from unittest import mock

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

    def test_the_manifest_has_the_version_of_the_script(self):
        with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "fusion", "SolidifyProbe", "SolidifyProbe.manifest"), encoding="utf-8") as f:
            self.assertEqual(json.load(f)["version"], L.SCRIPT_VERSION)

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

    def test_the_shell_tests_say_the_chain_that_the_call_takes(self):
        shell = lambda **c: [(o["id"], o["tangent"]) for o in L.face_ops(dict(L.DEFAULTS, battery=["shell"], shell_mm=[0.5, 1], **c)) if o["kind"] == "shell"]
        self.assertEqual(shell(), [("shell0.5", True), ("shell1", True)])  # the default: the ids of 1.5 and the call it makes (the chain goes with the face)
        self.assertEqual(shell(shell_chain=[True, False]), [("shell0.5", True), ("shell0.5_single", False), ("shell1", True), ("shell1_single", False)])
        self.assertEqual(L._check("shell_chain", [False, True]), [True, False])
        self.assertEqual(L._check("shell_chain", False), [False])
        for bad in ([], ["x"], [1], None):
            with self.assertRaises(ValueError):
                L._check("shell_chain", bad)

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


class AtomicWriteTests(unittest.TestCase):
    def test_a_write_that_dies_before_the_rename_leaves_the_old_file_whole(self):
        class Died(BaseException):
            pass

        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "r.json")
            L.atomic_write(path, "one")
            with mock.patch.object(os, "replace", side_effect=Died), self.assertRaises(Died):  # the process dies between the temporary file and the rename
                L.atomic_write(path, "two")
            with open(path, encoding="utf-8") as f:
                self.assertEqual(f.read(), "one")  # the report of before is whole
            with open(path + ".tmp", encoding="utf-8") as f:
                self.assertEqual(f.read(), "two")

    def test_a_rename_that_fails_for_a_moment_is_tried_again_and_then_the_error_stays(self):
        real, calls, waits = os.replace, [], []

        def flaky(source, target):
            calls.append(1)
            if len(calls) < 3:
                raise PermissionError("a preview has the file")
            return real(source, target)

        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "r.json")
            with mock.patch.object(os, "replace", flaky):
                L.atomic_write(path, "x", sleep=waits.append)
            with open(path, encoding="utf-8") as f:
                self.assertEqual((len(calls), waits, f.read()), (3, [0.2, 0.2], "x"))
            with mock.patch.object(os, "replace", side_effect=PermissionError("in use")) as stuck, self.assertRaises(PermissionError):
                L.atomic_write(path, "y", sleep=waits.append)
            self.assertEqual(stuck.call_count, 3)  # three tries, then the error (the run records it and goes on)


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


class NewKeysTests(unittest.TestCase):
    def test_slow_resume_and_targets_keys(self):
        config, warnings = L.load_config(None)
        self.assertEqual((config["slow_s"], config["op_budget_s"], config["resume"], config["targets"], config["targets_only"]), (10, 240, None, "", None))
        with tempfile.TemporaryDirectory() as d:
            files = {"a-": {"slow_s": 30, "resume": False, "targets": "t/a.json", "targets_only": True}}
            config, warnings = L.load_config(write(d, "config.json", json.dumps({"resume": True, "slow_s": 0, "slow_max": 3, "targets_only": None, "files": files})))
            self.assertEqual((config["resume"], config["slow_s"], config["op_budget_s"], config["targets_only"]), (True, 10, 240, None))
            self.assertEqual(len(warnings), 3)  # slow_s 0, slow_max (gone in 1.5: an unknown key, as it is in a kit made for 1.4) and a resume that is not for one file
            self.assertEqual(config["files"]["a-"], {"slow_s": 30, "targets": "t/a.json", "targets_only": True})
            self.assertEqual(L.config_for_file(config, "a-x.step")["slow_s"], 30)
            config, warnings = L.load_config(write(d, "null.json", json.dumps({"resume": None})))
            self.assertEqual((config["resume"], warnings), (None, []))
            config, warnings = L.load_config(write(d, "bad.json", json.dumps({"resume": "yes"})))
            self.assertEqual((config["resume"], len(warnings)), (None, 1))


class TargetFileTests(unittest.TestCase):
    def targets(self, d, **parts):
        data = dict({"schema": "solidify-probe-targets", "version": 1, "file": "a.step", "frame": "step", "faces": [], "edges": []}, **parts)
        return write(d, "t.json", json.dumps(data))

    def test_the_faces_and_edges_of_a_list(self):
        with tempfile.TemporaryDirectory() as d:
            path = self.targets(d, faces=[{"point_mm": [1, 2, 3], "kind": "plane", "area_mm2": 12.3, "why": "S -> Xs"}, {"point_mm": [1, 2, 3], "kind": "cylinder"}], edges=[{"mid_mm": [4, 5, 6], "length_mm": 4.2, "kind": "line"}])
            found, notes = L.load_targets(path)
        self.assertEqual(notes, [])
        self.assertEqual(found["faces"], [{"point_mm": [1.0, 2.0, 3.0], "kind": "plane", "area_mm2": 12.3, "why": "S -> Xs"}, {"point_mm": [1.0, 2.0, 3.0], "kind": "cylinder", "area_mm2": None, "why": ""}])
        self.assertEqual(found["edges"], [{"point_mm": [4.0, 5.0, 6.0], "kind": "line", "length_mm": 4.2, "why": ""}])  # the point of an edge is its `mid_mm`

    def test_the_kinds_that_kit_targets_writes_are_all_accepted(self):
        faces = [{"point_mm": [0, 0, 0], "kind": k} for k in ("plane", "cylinder", "cone", "torus", "sphere", "bspline", "other", "any")]
        edges = [{"mid_mm": [0, 0, 0], "kind": k} for k in ("line", "circle", "arc", "bspline", "other", "any")]
        with tempfile.TemporaryDirectory() as d:
            found, notes = L.load_targets(self.targets(d, faces=faces, edges=edges))
        self.assertEqual((len(found["faces"]), len(found["edges"]), notes), (8, 6, []))
        self.assertEqual([L.FACE_KIND_OF.get(n, "other") for n in ("piano", "cilindro", "cono", "toro", "sfera", "nurbs", "altro")], ["plane", "cylinder", "cone", "torus", "sphere", "bspline", "other"])
        self.assertEqual([L.EDGE_KIND_OF.get(n, "other") for n in ("line", "circle", "arc", "nurbs", "polyline", "other")], ["line", "circle", "arc", "bspline", "bspline", "other"])
        self.assertEqual({L.CLASS_OF_KIND[k] for k in ("bspline", "other")}, {"nurbs", "altro"})
        self.assertEqual(L.CLASS_OF_KIND["any"], "altro")  # a target of kind any that is not found has no type to give its class

    def test_a_bad_entry_is_left_out_and_said_and_a_bad_file_raises(self):
        with tempfile.TemporaryDirectory() as d:
            bad = [{"point_mm": [1, 2], "kind": "plane"}, {"point_mm": [1, 2, 3], "kind": "disc"}, {"point_mm": [1, 2, 3], "kind": "plane", "area_mm2": -1}, "x", {"point_mm": [1, 2, 3], "kind": "plane"}]
            found, notes = L.load_targets(self.targets(d, faces=bad))
            self.assertEqual((len(found["faces"]), len(notes)), (1, 4))
            for text in ("{not json", json.dumps({"schema": "other", "version": 1}), json.dumps({"schema": L.TARGETS_SCHEMA, "version": 2}), json.dumps({"schema": L.TARGETS_SCHEMA, "version": 1, "frame": "fusion"}), "[]"):
                with self.assertRaises(ValueError):
                    L.load_targets(write(d, "x.json", text))
            with self.assertRaises(ValueError):
                L.load_targets(os.path.join(d, "missing.json"))

    def test_where_the_list_of_a_file_is(self):
        with tempfile.TemporaryDirectory() as d:
            os.mkdir(os.path.join(d, "targets"))
            write(os.path.join(d, "targets"), "a.json", "{}")
            self.assertEqual(L.targets_path("a.step", L.DEFAULTS, d), ("targets/a.json", "convenzione"))
            self.assertEqual(L.targets_path("a__ours.STP", L.DEFAULTS, d), (None, None))  # no list for this file
            self.assertEqual(L.targets_path("a.step", dict(L.DEFAULTS, targets="x/y.json"), d), ("x/y.json", "config"))  # the entry of `files` wins

    def test_a_target_that_has_nothing_to_try(self):
        self.assertTrue(L.testable({"id": "piano#1"}))
        self.assertTrue(L.testable({"target": {"found": True}}))
        self.assertFalse(L.testable({"target": {"found": False}}))
        self.assertFalse(L.testable({"target": {"found": True, "unfit": "cucitura"}}))


class SlowAndBlockTests(unittest.TestCase):
    OP_PULL, OP_EDGE = {"kind": "pull"}, {"kind": "chamfer"}

    def test_is_slow(self):
        self.assertFalse(L.is_slow({"ok": True, "seconds": 10.0}, 10))
        self.assertTrue(L.is_slow({"ok": True, "seconds": 10.1}, 10))
        self.assertTrue(L.is_slow({"ok": False, "hang": True, "seconds": None}, 10))
        self.assertFalse(L.is_slow({"skipped": "lenta"}, 10))

    def test_the_rule_by_target_and_by_operation(self):
        fast, slow = {"seconds": 0.2}, {"seconds": 15.0}
        mine = {"tests": {"a": slow}}
        self.assertEqual(L.skip_reason([mine], mine, self.OP_EDGE, 10, 240), "lenta")  # the same target, whatever the test
        other = {"tests": {"a": fast}}
        spent = [{"tests": {"pull+0.1": {"seconds": 150.0}}}, {"tests": {"pull+0.1": {"seconds": 100.0}, "pull-0.1": {"seconds": 5.0}}}, {"tests": {"pull+0.1": {"hang": True, "seconds": 9999.0}}}]
        op = {"id": "pull+0.1", "kind": "pull"}
        self.assertEqual(L.skip_reason(spent + [other], other, op, 10, 240), "tetto di tempo (file, operazione)")  # 250 s of the same operation in the file
        self.assertIsNone(L.skip_reason(spent + [other], other, op, 10, 300))  # the block is not counted: it is the wait of a person
        self.assertIsNone(L.skip_reason(spent + [other], other, {"id": "pull-0.1", "kind": "pull"}, 10, 240))  # another operation has its own seconds: a slow one does not cut the others

    def test_tests_that_do_not_inform_are_not_run(self):
        config = dict(L.DEFAULTS)
        self.assertIn("parametrico", L.retired({"kind": "move_face"}, dict(config, battery_v2=True)))  # never: the API moves bodies only
        for kind in ("shell", "draft"):
            self.assertIn("battery_v2", L.retired({"kind": kind}, config))
            self.assertIsNone(L.retired({"kind": kind}, dict(config, battery_v2=True)))
        self.assertIsNone(L.retired({"kind": "split_face"}, config))

    def test_the_fillet_skip_needs_every_chamfer_failed_a_short_sharp_edge_and_the_option(self):
        on = dict(L.DEFAULTS, fillet_skip_after_chamfer_fail=True)
        fillet = {"kind": "fillet", "size_mm": 1}
        edge = lambda tests, length=0.5, dihedral=90.0: {"tests": tests, "length_mm": length, "dihedral_deg": dihedral}
        failed = {"chamfer0.2": {"ok": False}, "chamfer0.2_single": {"ok": False}}
        self.assertIn("raccordo saltato", L.fillet_skip(edge(failed), fillet, on))
        self.assertIsNone(L.fillet_skip(edge(failed), fillet, L.DEFAULTS))  # off by default
        self.assertIsNone(L.fillet_skip(edge(dict(failed, **{"chamfer0.2_single": {"ok": True}})), fillet, on))  # one chamfer worked
        self.assertIsNone(L.fillet_skip(edge({}), fillet, on))  # no chamfer tried: nothing is known
        self.assertIsNone(L.fillet_skip(edge(failed, length=1.5), fillet, on))  # longer than the radius
        self.assertIsNone(L.fillet_skip(edge(failed, dihedral=40.0), fillet, on))  # not sharp
        self.assertIsNone(L.fillet_skip(edge(failed), {"kind": "chamfer", "size_mm": 1}, on))
        ids = lambda cfg: [o["id"] for o in L.edge_ops(cfg)]
        self.assertEqual(ids(dict(L.DEFAULTS, chamfer_mm=[0.2], fillet_mm=[1])), ["chamfer0.2", "fillet1", "chamfer0.2_single"])
        self.assertEqual(ids(dict(on, chamfer_mm=[0.2], fillet_mm=[1])), ["chamfer0.2", "chamfer0.2_single", "fillet1"])  # the single one answers before the fillet

    def test_a_block_loses_nothing_that_the_progress_file_has(self):
        report = {"models": [{"file": "a.step", "status": "ok", "sample": {"edges": [{"id": "e#1", "tests": {}}]}}, {"file": "b.step", "status": "in_corso", "sample": {"edges": [{"id": "e#1", "tests": {"chamfer0.2": {"ok": True}}}], "faces": [], "bodies": []}}]}
        events = [{"event": "op_end", "model": "b.step", "op": "chamfer0.2", "target": "e#1", "rec": {"ok": False}}, {"event": "op_end", "model": "b.step", "op": "fillet1", "target": "e#1", "rec": {"ok": False, "error": "x"}}, {"event": "op_end", "model": "a.step", "op": "fillet1", "target": "e#1", "rec": {"ok": True}}, {"event": "op_end", "model": "b.step", "op": "fillet1", "target": "e#9", "rec": {}}, {"event": "op_end", "model": "b.step", "op": "pull+1", "target": "e#1"}]
        self.assertEqual(L.recover_tests(report, events), 1)  # only the fillet of the model in progress: the chamfer was there, the others are of another model, another target, or have no record
        self.assertEqual(report["models"][1]["sample"]["edges"][0]["tests"], {"chamfer0.2": {"ok": True}, "fillet1": {"ok": False, "error": "x"}})

    def test_a_test_that_fails_on_the_originals_is_said_not_to_inform(self):
        ok, bad = {"ok": True}, {"ok": False}
        rec = lambda tests: {"tests": tests}
        original = {"file": "a__original.step", "status": "ok", "sample": {"faces": [rec({"shell0.5": bad, "draft2": ok, "pull+0.1": bad}) for _ in range(5)] + [rec({"draft2": bad})]}}
        ours = {"file": "a__ours.step", "status": "ok", "sample": {"faces": [rec({"shell0.5": bad}) for _ in range(9)]}}
        report = L.new_report(dict(L.DEFAULTS, files={"a__ours": {"pair": "a__original.step"}}), [], "v", "os", "py", "i", "o", ["a__original.step", "a__ours.step"], "now")
        report["models"] = [original, ours]
        self.assertEqual(L.uninformative(report), [("shell0.5", 5, 5)])  # draft2 fails 1 of 6 (17%); pull is not of the battery; ours is not the control
        self.assertIn("Prova NON INFORMATIVA: `shell0.5` fallisce su 5 di 5", L.render_markdown(report))

    def test_the_progress_log_goes_on_across_a_block_and_keeps_the_time(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "p.jsonl")
            now = [100.0]
            log = L.ProgressLog(path, clock=lambda: now[0], wall=lambda: 1700000000.04)
            now[0] = 105.0
            log.write("op_start", model="a.step", op="pull+0.1", target="cilindro#1")
            log.file.write('{"t": 6, "ev')  # the process died in the middle of a line
            log.close()
            now[0] = 9000.0  # a new process: the clock starts somewhere else
            log = L.ProgressLog(path, clock=lambda: now[0], wall=lambda: 1700000999.0, append=True, offset=5.0)
            log.write("model_resume", model="a.step")
            log.close()
            events = L.read_log(path)
        self.assertEqual([e["event"] for e in events], ["op_start", "model_resume"])  # the cut line is dropped, the new one is not glued to it
        self.assertEqual((events[0]["t"], events[0]["wall"], events[1]["t"], events[1]["wall"]), (5.0, 1700000000.0, 5.0, 1700000999.0))
        self.assertEqual(L.read_log(os.path.join(d, "none.jsonl")), [])

    def report(self, status="in_corso", files=("a.step", "b.step"), models=("ok", "in_corso")):
        config, warnings = L.load_config(None)
        report = L.new_report(config, warnings, "x", "y", "3", "C:/kit", "C:/out", ["C:/kit/" + f for f in files], "t")
        report["status"] = status
        report["models"] = [{"file": f, "bytes": 5 + 2 * i, "status": st, "sample": {"edges": [], "faces": [], "planned_tests": 0}} for i, (f, st) in enumerate(zip(files, models))]
        return report

    def test_an_unfinished_run_of_the_same_kit(self):
        with tempfile.TemporaryDirectory() as d, tempfile.TemporaryDirectory() as kit:
            files = [write(kit, "a.step", "12345"), write(kit, "b.step", "1234567")]  # the sizes that report() gives its models

            def put(report):
                write(d, "fusion_report.json", json.dumps(report))

            self.assertIsNone(L.find_unfinished(d, "C:/kit", files))  # nothing there
            put(self.report())
            write(d, "fusion_progress.jsonl", '{"t": 1, "event": "model_start"}\n')
            report, events = L.find_unfinished(d, "C:/kit", files)
            self.assertEqual((report["status"], [e["event"] for e in events]), ("in_corso", ["model_start"]))
            self.assertIsNotNone(L.find_unfinished(d, "C:/kit/", files))  # the same folder spelt another way
            self.assertIsNone(L.find_unfinished(d, "C:/other", files))
            self.assertIsNone(L.find_unfinished(d, "C:/kit", files[:1]))  # not the same files
            write(kit, "b.step", "12345678")  # a file with the name of one of the report, replaced after the block: another kit
            self.assertIsNone(L.find_unfinished(d, "C:/kit", files))
            write(kit, "b.step", "1234567")
            self.assertIsNotNone(L.find_unfinished(d, "C:/kit", files))
            os.remove(files[1])  # a file that is gone
            self.assertIsNone(L.find_unfinished(d, "C:/kit", files))
            write(kit, "b.step", "1234567")
            put(self.report(status="completo"))
            self.assertIsNone(L.find_unfinished(d, "C:/kit", files))
            put(dict(self.report(), models=[]))  # it stopped in the control: nothing to resume
            self.assertIsNone(L.find_unfinished(d, "C:/kit", files))
            put(dict(self.report(), schema="other"))
            self.assertIsNone(L.find_unfinished(d, "C:/kit", files))
            write(d, "fusion_report.json", "{cut")
            self.assertIsNone(L.find_unfinished(d, "C:/kit", files))

    def test_a_report_that_did_not_finish_is_set_aside_and_not_wiped(self):
        stamp = time.strftime("%Y%m%d-%H%M%S", time.localtime(1700000000))
        with tempfile.TemporaryDirectory() as d:
            self.assertEqual(L.set_aside(d, 1700000000), [])  # nothing there
            write(d, "fusion_report.json", json.dumps(self.report()))
            write(d, "fusion_report.md", "md")
            write(d, "fusion_progress.jsonl", "log\n")
            moved = L.set_aside(d, 1700000000)
            self.assertEqual(moved, [n + ".old-" + stamp for n in ("fusion_report.json", "fusion_report.md", "fusion_progress.jsonl")])
            self.assertEqual(sorted(os.listdir(d)), sorted(moved))
            with open(os.path.join(d, "fusion_report.md.old-" + stamp), encoding="utf-8") as f:
                self.assertEqual(f.read(), "md")
            write(d, "fusion_report.json", json.dumps(self.report()))  # another one in the same second: the first set is not overwritten
            write(d, "fusion_progress.jsonl", "second\n")
            again = L.set_aside(d, 1700000000)
            self.assertEqual(again, ["fusion_report.json.old-%s-2" % stamp, "fusion_progress.jsonl.old-%s-2" % stamp])
            with open(os.path.join(d, "fusion_progress.jsonl.old-" + stamp), encoding="utf-8") as f:
                self.assertEqual(f.read(), "log\n")
            write(d, "fusion_report.json", json.dumps(self.report(status="completo")))  # a finished report is replaced as ever
            self.assertEqual(L.set_aside(d, 1700000001), [])
            write(d, "fusion_report.json", "{cut")  # and one that does not read is left alone
            self.assertEqual(L.set_aside(d, 1700000001), [])
            self.assertTrue(os.path.exists(os.path.join(d, "fusion_report.json")))

    def test_where_an_unfinished_run_stopped(self):
        report = self.report()
        start = {"t": 9.0, "wall": 1000.0, "event": "op_start", "model": "b.step", "op": "pull+0.1", "target": "cilindro#2"}
        self.assertEqual(L.interruption(report, [{"event": "scan_end"}, start], 1500.0), {"model": "b.step", "where": "op_start", "op": "pull+0.1", "target": "cilindro#2", "seconds": 500.0, "by": "manuale"})
        kill = {"event": "watchdog_kill", "wall": 1245.0}
        stop = L.interruption(report, [start, kill], 99999.0)  # the outside control closed Fusion at 1245: that is when the test ended
        self.assertEqual((stop["op"], stop["seconds"], stop["by"]), ("pull+0.1", 245.0, "watchdog"))
        stop = L.interruption(report, [start, {"event": "op_end", "model": "b.step"}, {"event": "scan_start", "model": "b.step"}], 1500.0)
        self.assertEqual((stop["op"], stop["where"], stop["seconds"]), (None, "scan_start", None))  # stopped somewhere else
        self.assertEqual(L.interruption(report, [], 1.0)["where"], None)
        self.assertIsNone(L.interruption(self.report(models=("ok", "ok")), [start], 1500.0))  # between two models
        self.assertIsNone(L.interruption(report, [dict(start, model="a.step")], 1500.0)["op"])  # the last test is not of the model in progress


class BlockReportTests(unittest.TestCase):
    def test_the_summary_counts_skipped_blocks_and_targets_apart_from_the_sample(self):
        model = test_model()
        model["sample"]["faces"].append({"id": "bersaglio-faccia#1", "class": "piano", "target": {"found": True}, "tests": {"pull+0.1": {"ok": False, "hang": True, "error": L.HANG_TEXT, "seconds": 9.0}, "pull-0.1": {"skipped": "lenta"}}})
        model["sample"]["faces"].append({"id": "bersaglio-faccia#2", "class": "piano", "target": {"found": False, "reason": "x"}, "tests": {}})
        model["sample"]["planned_tests"] = 16
        s = L.summarize_model(model)
        self.assertEqual((s["tried"], s["ok"], s["hangs"], s["skipped"], s["not_run"]), (9, 5, 1, 1, 6))
        self.assertEqual(s["by_class"]["bersaglio"], {"pull+0.1": {"tried": 1, "ok": 0}})
        self.assertNotIn("piano", s["by_class"])
        self.assertEqual(s["top_errors"][0], {"text": "3 : Cannot create at size 1", "count": 2})

    def test_markdown_says_the_blocks_at_the_top_and_the_targets_of_a_model(self):
        report = ReportTests.make(ReportTests())
        report["hangs"] = [{"model": "model-g.step", "where": "op_start", "op": "pull+0.1", "target": "cilindro#2", "seconds": 1081.0, "by": "watchdog"}, {"model": "b.step", "where": "scan_start", "op": None, "target": None, "seconds": None, "by": "manuale"}]
        m = report["models"][0]
        m["targets"] = {"source": "convenzione", "path": "targets/model-g.json", "only": True, "total": 3, "found": 2, "not_found": 1, "notes": []}
        m["sample"]["faces"][0]["target"] = {"found": True}
        m["sample"]["faces"][0]["tests"]["pull+0.1"] = {"ok": False, "hang": True, "error": L.HANG_TEXT, "seconds": 1081.0}
        m["sample"]["faces"][0]["tests"]["pull-0.1"] = {"skipped": "lenta"}
        m["summary"] = L.summarize_model(m)
        text = L.render_markdown(report)
        top, rest = text.split("## Riepilogo")[0], text.split("## Riepilogo")[1]
        self.assertIn("**BLOCCHI DI FUSION: 2.**", top)  # before the table of the models: it must be seen
        self.assertIn("- `model-g.step`: prova pull+0.1 su cilindro#2, 1081 s, watchdog", top)
        self.assertIn("fermo fuori da una prova (ultimo evento: scan_start)", top)
        self.assertIn("bersagli trovati/totali |", rest)
        self.assertIn("Bersagli (da convenzione, `targets/model-g.json`, solo i bersagli): trovati 2 su 3", rest)
        self.assertIn("Prove senza risposta di Fusion (blocco): 1.", rest)
        self.assertIn("Prove saltate (`skipped`: lente", rest)
        self.assertNotIn("BLOCCHI", L.render_markdown(ReportTests.make(ReportTests())))  # a run without blocks reads as before
        self.assertNotIn("bersagli", L.render_markdown(ReportTests.make(ReportTests())))


if __name__ == "__main__":
    unittest.main()
