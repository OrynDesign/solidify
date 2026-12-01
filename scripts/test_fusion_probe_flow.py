#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Runs scripts/fusion/SolidifyProbe/SolidifyProbe.py from its first line to its last against scripts/fusion/fake_adsk.py,
a stand-in for Fusion's API (NOT Fusion: it proves the flow and the names, never the behaviour of Fusion). It checks:
the reports and the progress lines, the control, the time limit, Cancel, the models that come back dirty, the mistakes of
the script kept apart from the verdicts of Fusion, no document left open and nothing saved, the same sample every time,
and (optionally, with ADSK_STUBS_DIR) that every API name the script uses exists in Fusion's own `adsk` stubs.

    python3 -m unittest discover -s scripts -p test_fusion_probe_flow.py     (from the repository root)
    ADSK_STUBS_DIR=/path/to/adsk-package/adsk python3 -m unittest scripts/test_fusion_probe_flow.py   (names against the stubs)
"""
import ast
import gc
import glob
import importlib.util
import json
import os
import sys
import shutil
import tempfile
import types
import unittest
import warnings
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
PROBE_DIR = os.path.join(HERE, "fusion", "SolidifyProbe")
sys.path.insert(0, os.path.join(HERE, "fusion"))
sys.path.insert(0, PROBE_DIR)
import fake_adsk as fake  # noqa: E402
import probe_logic as L  # noqa: E402

CIRCLE_MESSAGE = "Impossibile creare il raccordo/lo smusso nelle dimensioni richieste"


def circle_chamfer_fails(kind, size_mm, curve, length_mm):
    return CIRCLE_MESSAGE if kind == "chamfer" and curve == "circle" and size_mm >= 1 else None


class FlowCase(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.steps = os.path.join(self.tmp.name, "step")
        self.out = os.path.join(self.tmp.name, "out")
        os.mkdir(self.steps)
        fake.x_reset()
        fake.install()
        self.addCleanup(fake.uninstall)
        self.addCleanup(lambda: sys.modules.pop("SolidifyProbe", None))
        spec = importlib.util.spec_from_file_location("SolidifyProbe", os.path.join(PROBE_DIR, "SolidifyProbe.py"))
        self.probe = importlib.util.module_from_spec(spec)
        sys.modules["SolidifyProbe"] = self.probe
        spec.loader.exec_module(self.probe)
        self.overrides = {"output_dir": self.out}
        real_load, real_deadline = L.load_config, L.Deadline

        def load(path):
            config, warnings = real_load(path)
            config.update(self.overrides)
            return config, warnings

        patches = [mock.patch.object(L, "load_config", load), mock.patch.object(L, "Deadline", lambda s: real_deadline(s, clock=lambda: fake.CLOCK["now"]))]
        for p in patches:
            p.start()
            self.addCleanup(p.stop)

    def add_models(self, *names):
        for name in names:
            with open(os.path.join(self.steps, name), "wb") as f:
                f.write(b"ISO-10303-21;")
        fake.STATE["folder"] = self.steps

    def go(self, **overrides):
        self.overrides.update(overrides)
        self.probe.run({})

    def report(self):
        with open(os.path.join(self.out, "fusion_report.json"), encoding="utf-8") as f:
            return json.load(f)

    def progress(self):
        with open(os.path.join(self.out, "fusion_progress.jsonl"), encoding="utf-8") as f:
            return [json.loads(line) for line in f if line.strip()]  # a resumed run starts on a new line

    def fake_time(self):
        """The seconds of the tests and the real time of the log on the fake clock (only what a feature adds moves it)."""
        patch = mock.patch.object(self.probe, "time", types.SimpleNamespace(perf_counter=lambda: fake.CLOCK["now"], time=lambda: 1.7e9 + fake.CLOCK["now"]))
        patch.start()
        self.addCleanup(patch.stop)

    def die_when(self, name, die):
        """The first run of `name.step` stops as if Fusion had hung and been closed: when `die(kind, size_mm, entity)` is true the call
        never returns, and the files of the output folder stay as they were at that moment (a dead process writes nothing more)."""
        fake.STATE["scenarios"][name] = fake.Scenario(die=die)
        saved = os.path.join(self.tmp.name, "at-death")

        def freeze():
            shutil.rmtree(saved, ignore_errors=True)
            shutil.copytree(self.out, saved)

        fake.STATE["on_death"] = freeze
        with warnings.catch_warnings():
            warnings.simplefilter("ignore", ResourceWarning)  # the dead run never closed its progress file
            with self.assertRaises(fake.ProcessDied):
                self.probe.run({})
            gc.collect()
        shutil.rmtree(self.out)
        shutil.copytree(saved, self.out)

    def restart_fusion(self):
        """A new Fusion, the same folders and files; the fake clock goes on (the maintainer took his time)."""
        now = fake.CLOCK["now"]
        fake.x_reset(folder=self.steps, scenarios={})
        fake.CLOCK["now"] = now + 5000.0

    def assertClean(self):
        self.assertEqual(fake.STATE["documents"], [], "a document was left open")
        self.assertEqual(fake.STATE["saved"], 0, "the script saved something")


class FullRunTests(FlowCase):
    def run_two_models(self):
        self.add_models("good.step", "bad.step")
        fake.STATE["scenarios"] = {"good.step": fake.Scenario(fail=circle_chamfer_fails), "bad.step": fake.Scenario(import_error="Impossibile leggere il file")}
        self.go()
        return self.report()

    def test_reports_cleanup_and_the_exact_texts(self):
        r = self.run_two_models()
        self.assertClean()
        self.assertEqual((r["schema"], r["schema_version"], r["status"]), ("solidify-fusion-probe", 1, "parziale"))
        self.assertEqual(r["fusion_version"], "2706.1.17-fake")
        self.assertTrue(r["finished"])
        self.assertTrue(r["control"]["ok"])
        self.assertEqual(r["control"]["design_type_before"], "direct")
        self.assertEqual(r["control"]["design_type_after"], "parametric")
        self.assertAlmostEqual(r["control"]["volume_mm3"], r["control"]["expected_volume_mm3"], places=2)
        bad, good = r["models"]  # sorted by name
        self.assertEqual((bad["file"], good["file"]), ("bad.step", "good.step"))
        self.assertEqual(bad["status"], "errore_importazione")
        self.assertEqual(bad["import"]["error"], "RuntimeError: 3 : Impossibile leggere il file")
        self.assertEqual(bad["import"]["last_error"], [3, "Impossibile leggere il file"])
        self.assertEqual(good["status"], "ok")
        imp = good["import"]
        self.assertEqual((imp["bodies"], imp["solids"], imp["units"]), (1, 1, "mm"))
        self.assertAlmostEqual(imp["volume_mm3"], 4000 - 3.141592653589793 * 90, places=3)
        self.assertEqual(imp["bbox_mm"], {"min": [0, 0, 0], "max": [20.0, 20.0, 10.0]})
        geo = good["geometry"]
        self.assertEqual((geo["faces_total"], geo["edges_total"], geo["faces_le3_edges"]), (7, 14, 1))
        self.assertEqual(geo["faces_by_type"]["piano"]["count"], 6)
        self.assertEqual(geo["edges_by_class"], {"segmento": 12, "cerchio": 2})
        self.assertEqual(geo["chains"]["chains"], 14)

    def test_the_sample_and_every_test(self):
        good = self.run_two_models()["models"][1]
        edges, faces = good["sample"]["edges"], good["sample"]["faces"]
        self.assertEqual(sorted(e["class"] for e in edges), ["cerchio"] * 2 + ["segmento"] * 8)
        self.assertEqual(sorted(f["class"] for f in faces), ["cilindro"] + ["piano"] * 4)
        for e in edges:
            self.assertEqual(sorted(e["tests"]), sorted(o["id"] for o in L.edge_ops(L.DEFAULTS)))
            self.assertTrue(all(t["restored"] and not t.get("dirty") for t in e["tests"].values()))
            self.assertEqual(len(e["mid_mm"]), 3)
            self.assertEqual(len(e["faces"]), 2)
            self.assertEqual(e["chain"], 1)
            self.assertAlmostEqual(e["dihedral_deg"], 90.0, places=2)
        circle = next(e for e in edges if e["class"] == "cerchio")
        self.assertEqual(circle["tests"]["chamfer1"]["error"], "3 : " + CIRCLE_MESSAGE)  # the exact text of the verdict
        self.assertEqual(circle["tests"]["chamfer1"]["last_error"], [3, CIRCLE_MESSAGE])
        self.assertFalse(circle["tests"]["chamfer1"]["ok"])
        self.assertTrue(circle["tests"]["chamfer0.2"]["ok"])
        self.assertEqual(circle["tests"]["chamfer0.2"]["health"], "healthy")
        self.assertLess(circle["tests"]["chamfer0.2"]["volume_delta_mm3"], 0)
        self.assertEqual(circle["circle_fit"][0], {"offset_mm": 0.0, "tilt_deg": 0.0, "surface": "piano"})
        self.assertTrue(circle["closed"])
        for f in faces:
            self.assertEqual(sorted(f["tests"]), ["pull+0.1", "pull-0.1"])
            self.assertAlmostEqual(f["tests"]["pull+0.1"]["pull_ratio"], 1.0, places=3)
            self.assertGreater(f["tests"]["pull+0.1"]["volume_delta_mm3"], 0)
            self.assertLess(f["tests"]["pull-0.1"]["volume_delta_mm3"], 0)
        s = good["summary"]
        self.assertEqual((s["tried"], s["planned"], s["not_run"], s["script_errors"], s["dirty"]), (70, 70, 0, 0, 0))
        self.assertEqual(s["by_class"]["cerchio"]["chamfer1"], {"tried": 2, "ok": 0})
        self.assertEqual(s["by_class"]["cerchio"]["chamfer1_single"], {"tried": 2, "ok": 0})
        self.assertEqual(s["top_errors"][0], {"text": "3 : " + CIRCLE_MESSAGE, "count": 4})  # chamfer1 and chamfer1_single, two circles
        self.assertTrue(all(c.get("seconds") is not None for e in edges for c in e["tests"].values()))

    def test_markdown_and_the_summary_window(self):
        self.run_two_models()
        with open(os.path.join(self.out, "fusion_report.md"), encoding="utf-8") as f:
            md = f.read()
        self.assertIn("## good.step - ok", md)
        self.assertIn("| cerchio intero | 0/2 |", md)
        self.assertIn("1. (4 volte)", md)
        self.assertIn("Importazione fallita", md)
        shown = fake.STATE["messages"][-1]
        self.assertIn("SolidifyProbe: parziale", shown)
        self.assertIn("fusion_report.md", shown)
        self.assertIn("fusion_report.json", shown)
        self.assertIn("Modelli: 1 su 2 importati", shown)

    def test_a_progress_line_is_written_before_every_operation(self):
        self.run_two_models()
        lines = self.progress()
        starts = [i for i, ln in enumerate(lines) if ln["event"] == "op_start"]
        self.assertEqual(len(starts), 4 + 70)  # the control's four and the model's 70
        for i in starts:
            self.assertEqual(lines[i + 1]["event"], "op_end")
            self.assertEqual(lines[i + 1]["op"], lines[i]["op"])
        self.assertEqual(lines[0]["event"], "control_start")
        self.assertEqual(lines[-1], dict(lines[-1], event="run_end", status="parziale"))
        times = [ln["t"] for ln in lines]
        self.assertEqual(times, sorted(times))
        self.assertGreater(fake.STATE["events"], 70)  # adsk.doEvents() at intervals

    def test_the_same_sample_on_every_run_and_whatever_order(self):
        self.add_models("good.step")
        self.go()
        first = [(e["id"], e["point_mm"]) for e in self.report()["models"][0]["sample"]["edges"]]
        first_faces = [(f["id"], f["point_mm"]) for f in self.report()["models"][0]["sample"]["faces"]]
        fake.x_reset(folder=self.steps)
        self.go()
        self.assertEqual(first, [(e["id"], e["point_mm"]) for e in self.report()["models"][0]["sample"]["edges"]])
        self.assertEqual(first_faces, [(f["id"], f["point_mm"]) for f in self.report()["models"][0]["sample"]["faces"]])

    def test_round_robin_over_the_classes(self):
        self.add_models("good.step")
        self.go()
        order = [t["target"] for t in self.progress() if t["event"] == "op_start" and t["model"] == "good.step"]
        firsts = []
        for label in order:
            if label.split("#")[0] not in firsts:
                firsts.append(label.split("#")[0])
        self.assertEqual(firsts, ["cerchio", "segmento", "cilindro", "piano"])
        self.assertTrue(all(label.endswith("#1") for label in order[: 6 + 6]))  # the first target of every edge class comes first
        edges = len([1 for label in order if label.split("#")[0] in ("cerchio", "segmento")])
        self.assertTrue(all(label.split("#")[0] in ("cilindro", "piano") for label in order[edges:]))  # then the faces: a Press/Pull that hangs costs the least

    def test_a_chain_and_a_scan_that_skips_edges(self):
        self.add_models("big.step")
        fake.STATE["scenarios"] = {"big.step": fake.Scenario(extra_edges=300)}
        self.go(max_scan_edges=100, edges_per_class=2)
        geo = self.report()["models"][0]["geometry"]
        self.assertEqual(geo["edges_total"], 314)
        self.assertLess(geo["edges_scanned"], geo["edges_total"])
        self.assertIn("scansione di", geo["scan_note"])
        self.assertEqual(self.report()["status"], "completo")


class GeometryTypeTests(FlowCase):
    def test_every_record_of_the_sample_names_the_api_class_of_its_geometry(self):
        self.add_models("good.step")
        fake.STATE["scenarios"] = {"good.step": fake.Scenario(extra_edges=3)}
        self.go()
        sample = self.report()["models"][0]["sample"]
        curve = {"cerchio": "adsk::core::Circle3D", "segmento": "adsk::core::Line3D", "polilinea": "adsk::core::NurbsCurve3D"}
        surface = {"piano": "adsk::core::Plane", "cilindro": "adsk::core::Cylinder"}
        self.assertEqual({e["class"] for e in sample["edges"]}, set(curve))
        for e in sample["edges"]:
            self.assertEqual(e["geometry_type"], curve[e["class"]])
            self.assertEqual([f["geometry_type"] for f in e["faces"]], [surface[f["type"]] for f in e["faces"]])
        self.assertEqual({f["class"] for f in sample["faces"]}, set(surface))
        for f in sample["faces"]:
            self.assertEqual(f["geometry_type"], surface[f["class"]])


class ControlTests(FlowCase):
    def test_a_chamfer_that_fails_on_the_control_block_is_the_scripts_fault(self):
        self.add_models("good.step")
        fake.STATE["control_scenario"] = fake.Scenario(fail=lambda kind, size, curve, length: "boom" if kind == "chamfer" else None)
        self.go()
        r = self.report()
        self.assertEqual(r["status"], "errore_script")
        self.assertEqual(r["models"], [])
        self.assertFalse(r["control"]["ok"])
        self.assertIn("errore dello script, non dei modelli", r["control"]["note"])
        self.assertIn("3 : boom", r["control"]["note"])
        self.assertIn("errore dello script, non dei modelli", fake.STATE["messages"][-1])
        self.assertClean()
        self.assertEqual(self.progress()[-1]["event"], "run_end")
        self.assertTrue(os.path.exists(os.path.join(self.out, "fusion_report.md")))

    def test_a_mistake_of_the_script_in_the_control_stops_it_too(self):
        self.add_models("good.step")
        fake.STATE["control_scenario"] = fake.Scenario(attribute_error=True)
        self.go()
        r = self.report()
        self.assertEqual((r["status"], r["models"]), ("errore_script", []))
        self.assertIn("AttributeError", r["control"]["note"])
        self.assertClean()

    def test_a_control_block_that_does_not_come_back_is_the_scripts_fault(self):
        self.add_models("good.step")
        fake.STATE["control_scenario"] = fake.Scenario(pull_untracked=True)
        self.go()
        r = self.report()
        self.assertEqual(r["status"], "errore_script")
        self.assertIn("non e' tornato com'era", r["control"]["note"])
        self.assertClean()

    def test_a_fillet_that_fails_on_the_control_block_is_switched_off(self):
        self.add_models("good.step")
        fake.STATE["control_scenario"] = fake.Scenario(fail=lambda kind, size, curve, length: "no fillets" if kind == "fillet" else None)
        self.go()
        r = self.report()
        self.assertTrue(r["control"]["ok"])
        self.assertIn("fillet", r["control"]["note"])
        good = r["models"][0]
        self.assertFalse(any(k.startswith("fillet") for e in good["sample"]["edges"] for k in e["tests"]))
        self.assertEqual(good["summary"]["planned"], good["summary"]["tried"])
        self.assertGreater(good["summary"]["tried"], 0)
        self.assertEqual(r["status"], "completo")


class HeartbeatTests(FlowCase):
    """Round 7: a file of 16,599 faces gave minutes of a window that did not change and a progress file that said nothing (the scan, then the
    search for the targets), and the maintainer took a working Fusion for a block. The fake clock moves with the items read and the searches."""

    def test_the_scan_of_a_big_file_changes_the_window_and_writes_a_line_every_few_seconds(self):
        self.fake_time()
        self.add_models("big.step")
        fake.STATE["scenarios"] = {"big.step": fake.Scenario(extra_edges=3000)}
        fake.CLOCK["per_item"] = 0.01  # 30 s of scan, a tick (200 items) is 2 s
        self.go(time_limit_s=3600)
        lines = self.progress()
        beats = [ln for ln in lines if ln["event"] == "scan_progress"]
        self.assertTrue(5 <= len(beats) <= 8, len(beats))  # 30 s at one line every 5 s or a little more: not one per tick
        self.assertEqual([b["edges"] for b in beats], sorted(b["edges"] for b in beats))
        self.assertEqual((beats[-1]["faces"], beats[-1]["faces_of"], beats[-1]["edges_of"], beats[-1]["model"]), (7, 7, 3014, "big.step"))
        texts = [t for t in fake.STATE["texts"] if "scansione" in t]
        self.assertEqual(len(texts), len(beats))
        self.assertTrue(texts[-1].startswith("Modello 1 di 1: big.step, scansione: facce 7 di 7, spigoli "), texts[-1])
        inside = [ln["wall"] for ln in lines[next(i for i, ln in enumerate(lines) if ln["event"] == "scan_start") : next(i for i, ln in enumerate(lines) if ln["event"] == "scan_end") + 1]]
        self.assertLessEqual(max(b - a for a, b in zip(inside, inside[1:])), self.probe.HEARTBEAT_S + 2.5)  # no silence longer than that from the start of the scan to its end
        self.assertEqual(self.report()["status"], "completo")

    def test_a_small_file_writes_no_more_than_the_first_line_of_the_scan(self):
        self.fake_time()
        self.add_models("small.step")
        self.go()
        self.assertEqual([ln["event"] for ln in self.progress()].count("scan_progress"), 1)

    def test_cancel_works_in_the_scan_too(self):
        self.add_models("big.step")
        fake.STATE["scenarios"] = {"big.step": fake.Scenario(extra_edges=3000)}
        fake.STATE["cancel_after"] = 12
        self.go()
        self.assertEqual(self.report()["status"], "interrotto")
        self.assertClean()


class LimitsTests(FlowCase):
    def test_time_limit_cuts_the_model_evenly_and_says_so(self):
        self.add_models("good.step")
        fake.CLOCK["per_feature"] = 10.0
        self.go(time_limit_s=100)
        r = self.report()
        m = r["models"][0]
        self.assertEqual((r["status"], m["status"]), ("parziale", "parziale"))
        self.assertIn("limite di tempo", m["partial_reason"])
        s = m["summary"]
        self.assertEqual(s["tried"], 10)
        self.assertEqual(s["not_run"], 60)
        done = [lbl for t in m["sample"]["edges"] + m["sample"]["faces"] for lbl in [t["id"]] if t["tests"]]
        self.assertEqual(done, ["cerchio#1", "segmento#1"][: len(done)])  # the first targets of the first classes, not one class only
        self.assertTrue(os.path.exists(os.path.join(self.out, "fusion_report.md")))
        self.assertClean()

    def test_a_kit_can_set_the_tests_of_each_file_by_the_prefix_of_its_name(self):
        self.add_models("a-import.step", "b-full.step")
        self.go(files={"a-": {"edges_per_class": 0, "faces_per_class": 0}})
        a, b = self.report()["models"]
        self.assertEqual((a["summary"]["tried"], a["sample"]["edges"], a["sample"]["faces"]), (0, [], []))  # a-: the import only
        self.assertGreater(b["summary"]["tried"], 0)  # b-: the run's own settings
        self.assertClean()

    def test_time_limit_during_the_scan_gives_no_tests_and_no_sample(self):
        self.add_models("good.step")
        self.go(time_limit_s=5)
        fake.x_reset(folder=self.steps)
        fake.CLOCK["now"] = 0.0
        with mock.patch.object(self.probe.Run, "scan_tick", lambda self, deadline: True):
            self.probe.run({})
        m = self.report()["models"][0]
        self.assertEqual(m["status"], "parziale")
        self.assertIn("scansione", m["partial_reason"])
        self.assertEqual(m["sample"]["edges"], [])
        self.assertClean()

    def test_cancel_leaves_a_partial_report_and_closes_everything(self):
        self.add_models("a.step", "b.step")
        fake.STATE["cancel_after"] = 25
        self.go()
        r = self.report()
        self.assertEqual(r["status"], "interrotto")
        self.assertEqual(r["models"][0]["status"], "interrotto")
        self.assertEqual(len(r["models"]), 1)  # b.step was never started
        self.assertGreater(r["models"][0]["summary"]["tried"], 0)
        self.assertIn("interrotto", fake.STATE["messages"][-1])
        self.assertClean()

    def test_no_step_files_and_a_cancelled_folder_dialog(self):
        fake.STATE["folder"] = self.steps
        self.go()
        self.assertIn("Nessun file", fake.STATE["messages"][-1])
        self.assertFalse(os.path.exists(os.path.join(self.out, "fusion_report.json")))
        fake.x_reset()
        self.go()
        self.assertEqual(fake.STATE["messages"], [])  # cancelled: silence


class RobustnessTests(FlowCase):
    def test_a_model_that_comes_back_dirty_is_imported_again_then_given_up(self):
        self.add_models("dirty.step")
        fake.STATE["scenarios"] = {"dirty.step": fake.Scenario(pull_untracked=True)}
        self.go()
        r = self.report()
        m = r["models"][0]
        self.assertEqual(m["status"], "parziale")
        self.assertIn("sporco", m["partial_reason"])
        pulls = [t for f in m["sample"]["faces"] for t in f["tests"].values()]
        self.assertEqual(len(pulls), 4)  # three re-imports allowed, the fourth gives up
        self.assertTrue(all(t["dirty"] and t["restored"] is False for t in pulls))
        self.assertTrue(all(t.get("reopened") for t in pulls[:3]))
        self.assertIn("gave_up", pulls[3])
        self.assertEqual(m["summary"]["dirty"], 4)
        self.assertEqual(sum(len(e["tests"]) for e in m["sample"]["edges"]), 60)  # every edge test comes before the first face
        self.assertEqual(len([ln for ln in self.progress() if ln["event"] == "reopen"]), 4)
        self.assertClean()

    def test_a_mistake_of_the_script_is_kept_apart_from_the_verdicts(self):
        self.add_models("buggy.step")
        fake.STATE["scenarios"] = {"buggy.step": fake.Scenario(attribute_error=True)}
        # the control block is a different document, so the control passes and the models show the mistake
        self.go()
        r = self.report()
        m = r["models"][0]
        chamfers = [t for e in m["sample"]["edges"] for k, t in e["tests"].items() if k.startswith("chamfer")]
        self.assertTrue(chamfers)
        self.assertTrue(all("AttributeError" in t["script_error"] and not t["ok"] and "error" not in t for t in chamfers))
        self.assertEqual(m["summary"]["script_errors"], len(chamfers))
        self.assertEqual(m["summary"]["top_errors"][0]["text"][:14], "AttributeError")
        with open(os.path.join(self.out, "fusion_report.md"), encoding="utf-8") as f:
            self.assertIn("errore dello script, non di Fusion", f.read())
        fillets = [t for e in m["sample"]["edges"] for k, t in e["tests"].items() if k.startswith("fillet")]
        self.assertTrue(all(t["ok"] for t in fillets))  # the other tests were not affected

    def test_whatever_exception_fusion_raises_is_a_verdict_not_a_script_error(self):
        self.add_models("odd.step")
        fake.STATE["scenarios"] = {"odd.step": fake.Scenario(fail=circle_chamfer_fails, error_type=ValueError)}
        self.go()
        circle = next(e for e in self.report()["models"][0]["sample"]["edges"] if e["class"] == "cerchio")
        t = circle["tests"]["chamfer1"]
        self.assertEqual((t["exception"], t["error"], t.get("script_error")), ("ValueError", "3 : " + CIRCLE_MESSAGE, None))
        self.assertEqual(self.report()["models"][0]["summary"]["script_errors"], 0)

    def test_a_body_that_cannot_be_read_says_why_and_is_not_called_empty(self):
        self.add_models("sick.step")
        fake.STATE["scenarios"] = {"sick.step": fake.Scenario(unreadable_body=True)}
        self.go()
        m = self.report()["models"][0]
        self.assertEqual((m["import"]["bodies"], m["import"]["solids"]), (1, 0))
        self.assertIn("RuntimeError", m["import"]["body_list"][0]["unreadable"]["volume"])
        self.assertIn("body_list", m["partial_reason"])
        with open(os.path.join(self.out, "fusion_report.md"), encoding="utf-8") as f:
            self.assertIn("illeggibile", f.read())
        self.assertClean()

    def test_a_feature_in_error_state_is_a_failure_with_its_message(self):
        self.add_models("warn.step")
        fake.STATE["scenarios"] = {"warn.step": fake.Scenario(health=fake.FeatureHealthStates.ErrorFeatureHealthState)}
        self.go()
        t = self.report()["models"][0]["sample"]["edges"][0]["tests"]["chamfer1"]
        self.assertFalse(t["ok"])
        self.assertEqual(t["health"], "error")
        self.assertTrue(t["restored"])

    def test_a_crash_in_the_scan_loses_one_model_not_the_run(self):
        self.add_models("a.step", "b.step")
        real = self.probe.Run.scan_edge
        calls = []

        def broken(self, e, *args):
            calls.append(1)
            if len(calls) == 1:
                raise KeyError("boom")  # not a Fusion failure: a mistake in the script
            return real(self, e, *args)

        with mock.patch.object(self.probe.Run, "scan_edge", broken):
            self.go()
        r = self.report()
        self.assertEqual([m["status"] for m in r["models"]], ["errore_script", "ok"])
        self.assertIn("KeyError", r["models"][0]["script_error"])
        self.assertClean()


class HardeningTests(FlowCase):
    """The first-run risks: the progress window, the system data, the design intent of an imported document. What the fake
    cannot show: whether Fusion really refuses an import under the window, or an intent change (it only raises on request)."""

    def markdown(self):
        with open(os.path.join(self.out, "fusion_report.md"), encoding="utf-8") as f:
            return f.read()

    def test_a_first_import_that_fails_with_the_window_open_is_tried_again_without_it(self):
        self.add_models("a.step", "b.step")
        fake.STATE["import_fails_with_progress"] = True
        self.go()
        r = self.report()
        self.assertEqual([m["status"] for m in r["models"]], ["ok", "ok"])
        self.assertEqual(r["status"], "completo")
        self.assertIn("disattivata perche' l'import falliva", r["progress_note"])
        self.assertIn("progress window blocks", r["models"][0]["import"]["failed_with_progress_window"])
        self.assertIn(r["progress_note"], self.markdown())
        self.assertEqual((fake.STATE["progress_shows"], fake.STATE["progress_open"]), (1, False))  # not shown again for the rest
        self.assertIn("import_retry_without_progress", [ln["event"] for ln in self.progress()])
        self.assertClean()

    def test_the_control_is_made_and_its_document_closed_before_the_window_is_shown(self):
        self.add_models("a.step")
        self.go()
        trace = fake.STATE["trace"]
        self.assertEqual(trace[:3], ["documents.add", "document.close", "progress.show"])  # the control block, then the window, then the models
        self.assertEqual(trace.count("progress.show"), 1)
        fake.x_reset(folder=self.steps, scenarios={})
        fake.STATE["control_scenario"] = fake.Scenario(fail=lambda kind, size, curve, length: "boom" if kind == "chamfer" else None)
        self.go()
        self.assertEqual(self.report()["status"], "errore_script")
        self.assertNotIn("progress.show", fake.STATE["trace"])  # a control that fails never gets as far as the window

    def test_the_window_comes_back_if_the_model_itself_is_the_cause(self):
        self.add_models("a.step", "b.step")
        fake.STATE["scenarios"] = {"a.step": fake.Scenario(import_error="Impossibile leggere il file")}
        self.go()
        r = self.report()
        self.assertEqual([m["status"] for m in r["models"]], ["errore_importazione", "ok"])
        self.assertEqual(r["progress_note"], "")
        self.assertIn("Impossibile leggere", r["models"][0]["import"]["retry_without_progress_error"])
        self.assertEqual(fake.STATE["progress_shows"], 2)  # before the first model, then again after the retry
        self.assertClean()

    def test_the_window_can_be_switched_off_and_a_window_that_cannot_show_does_not_stop_the_run(self):
        self.add_models("a.step")
        self.go(show_progress=False)
        r = self.report()
        self.assertEqual((r["status"], fake.STATE.get("progress_shows", 0)), ("completo", 0))
        self.assertIn("show_progress", r["progress_note"])
        fake.x_reset(folder=self.steps, scenarios={})
        fake.STATE["progress_show_fails"] = True
        self.go(show_progress=True)
        r = self.report()
        self.assertEqual(r["status"], "completo")
        self.assertIn("non disponibile", r["progress_note"])
        self.assertClean()

    def test_system_data_that_cannot_be_read_is_not_available_and_does_not_stop_the_run(self):
        self.add_models("a.step")
        with mock.patch.object(self.probe.platform, "release", side_effect=OSError("wmi")), mock.patch.object(self.probe.platform, "machine", side_effect=OSError("wmi")):
            self.go()
        r = self.report()
        self.assertEqual(r["status"], "completo")
        self.assertEqual(r["os"], sys.platform + " non disponibile non disponibile")
        fake.x_reset(folder=self.steps, scenarios={})
        self.go()
        self.assertTrue(self.report()["os"].startswith(sys.platform))
        self.assertNotIn("non disponibile", self.report()["os"])

    def test_an_assembly_is_made_a_part_and_the_tests_run(self):
        self.add_models("asm.step")
        fake.STATE["scenarios"] = {"asm.step": fake.Scenario(intent=fake.DesignIntentTypes.AssemblyDesignIntentType)}
        self.go()
        m = self.report()["models"][0]
        self.assertEqual((m["import"]["design_intent_before"], m["import"]["design_intent_after"]), ("assembly", "part"))
        self.assertNotIn("modeling_blocked", m["import"])
        self.assertEqual(m["status"], "ok")
        self.assertGreater(m["summary"]["ok"], 0)

    def test_an_assembly_that_stays_one_says_so_instead_of_failing_test_by_test(self):
        self.add_models("asm.step")
        fake.STATE["scenarios"] = {"asm.step": fake.Scenario(intent=fake.DesignIntentTypes.AssemblyDesignIntentType, intent_fixable=False)}
        self.go()
        r = self.report()
        m = r["models"][0]
        self.assertEqual((m["import"]["design_intent_before"], m["import"]["design_intent_after"]), ("assembly", "assembly"))
        self.assertIn("cannot be changed", m["import"]["intent_error"])
        self.assertTrue(m["import"]["modeling_blocked"].startswith("intento non modificabile"))
        self.assertEqual((m["status"], r["status"]), ("parziale", "parziale"))
        self.assertTrue(m["partial_reason"].startswith("intento non modificabile"))
        tests = [t for rec in m["sample"]["edges"] + m["sample"]["faces"] for t in rec["tests"].values()]
        self.assertTrue(tests)
        self.assertTrue(all(t["blocked"] and not t["ok"] and t["error"] == m["import"]["modeling_blocked"] for t in tests))
        self.assertEqual(m["summary"]["top_errors"], [{"text": m["import"]["modeling_blocked"], "count": len(tests)}])
        self.assertEqual(len(fake.STATE["feature_calls"]), 4)  # only the control touched Fusion's features
        self.assertClean()

    def test_the_intent_is_also_corrected_when_the_switch_to_parametric_fails(self):
        self.add_models("hyb.step")
        fake.STATE["scenarios"] = {"hyb.step": fake.Scenario(intent=fake.DesignIntentTypes.HybridDesignIntentType, parametric_error=True)}
        self.go()
        imp = self.report()["models"][0]["import"]
        self.assertEqual((imp["design_intent_before"], imp["design_intent_after"]), ("hybrid", "part"))
        self.assertIn("cannot capture history", imp["design_type_error"])
        self.assertNotIn("modeling_blocked", imp)

    def test_an_assembly_in_the_control_block_is_corrected_too(self):
        self.add_models("a.step")
        fake.STATE["control_scenario"] = fake.Scenario(intent=fake.DesignIntentTypes.AssemblyDesignIntentType)
        self.go()
        r = self.report()
        self.assertTrue(r["control"]["ok"])
        self.assertEqual(r["control"]["design_intent_after"], "part")


CYLINDER_PULL = lambda kind, size, entity: kind == "pull" and size > 0 and entity.x_spec["s"] == "cylinder"


class SlowTests(FlowCase):
    def test_a_slow_face_skips_its_other_tests_and_an_operation_over_its_seconds_skips_the_same_operation(self):
        self.add_models("good.step")
        fake.STATE["scenarios"] = {"good.step": fake.Scenario(delay=lambda kind, size, entity: 20.0 if kind == "pull" and size > 0 else 0.0)}
        self.fake_time()
        self.go(time_limit_s=3600, op_budget_s=50)
        m = self.report()["models"][0]
        faces = {f["id"]: f["tests"] for f in m["sample"]["faces"]}
        self.assertEqual(faces["cilindro#1"]["pull+0.1"]["seconds"], 20.0)
        for face in ("cilindro#1", "piano#1", "piano#2"):  # slow on the first test: the second one is not tried
            self.assertEqual(faces[face]["pull-0.1"], {"skipped": "lenta"})
        # 20 + 20 + 20 s of pull+0.1: over 50, so the fourth face does not try it; pull-0.1 has its own seconds (none) and runs
        self.assertEqual(faces["piano#3"]["pull+0.1"], {"skipped": "tetto di tempo (file, operazione)"})
        self.assertEqual(faces["piano#3"]["pull-0.1"]["ok"], True)
        self.assertEqual(faces["piano#4"]["pull+0.1"], {"skipped": "tetto di tempo (file, operazione)"})
        edges = [t for e in m["sample"]["edges"] for t in e["tests"].values()]
        self.assertEqual((len(edges), any("skipped" in t for t in edges)), (60, False))  # the edge tests are all done, and came first
        s = m["summary"]
        self.assertEqual((s["tried"], s["skipped"], s["not_run"], m["status"]), (60 + 3 + 2, 5, 0, "ok"))
        lines = self.progress()
        ops = [(ln["op"], ln["target"]) for ln in lines if ln["event"] == "op_start" and ln["model"] == "good.step"]
        self.assertEqual(len(ops), 65)
        self.assertTrue(all(label.split("#")[0] in ("cerchio", "segmento") for _, label in ops[:60]))

    def test_slow_s_and_op_budget_s_are_the_kits_to_set_per_file(self):
        self.add_models("a-fast.step", "b-slow.step")
        slow = lambda kind, size, entity: 20.0 if kind == "pull" else 0.0
        fake.STATE["scenarios"] = {"a-fast.step": fake.Scenario(delay=slow), "b-slow.step": fake.Scenario(delay=slow)}
        self.fake_time()
        self.go(time_limit_s=3600, files={"a-": {"slow_s": 30}, "b-": {"op_budget_s": 10}})
        a, b = self.report()["models"]
        self.assertEqual(a["summary"]["skipped"], 0)  # 20 s is not slow when the limit is 30, and 8 x 20 s is not over 240
        self.assertEqual(b["summary"]["skipped"], 8)  # 10 s: the cylinder's second pull (a slow face), the first plane's pull+0.1 and both pulls of the other three planes

    def test_the_fillet_skip_option_asks_the_single_chamfer_first_and_skips_the_fillet_of_a_short_sharp_edge_where_every_chamfer_failed(self):
        self.add_models("a.step")
        fake.STATE["scenarios"] = {"a.step": fake.Scenario(fail=lambda kind, size, curve, length: "no" if kind == "chamfer" else None)}
        self.go(chamfer_mm=[0.2], fillet_mm=[22], pull_mm=[], fillet_skip_after_chamfer_fail=True)  # every edge of the block is shorter than a 22 mm radius and meets at 90 degrees
        edges = self.report()["models"][0]["sample"]["edges"]
        self.assertTrue(edges)
        for e in edges:
            self.assertEqual(list(e["tests"]), ["chamfer0.2", "chamfer0.2_single", "fillet22"])
            self.assertIn("raccordo saltato", e["tests"]["fillet22"]["skipped"])
        self.assertNotIn("fillet", [k for k, _ in fake.STATE["feature_calls"][4:]])  # after the four of the control block
        self.setUp()  # off, as it is by default: the fillets are tried, and the single chamfer comes last as before
        fake.STATE["scenarios"] = {"a.step": fake.Scenario(fail=lambda kind, size, curve, length: "no" if kind == "chamfer" else None)}
        self.add_models("a.step")
        self.go(chamfer_mm=[0.2], fillet_mm=[22], pull_mm=[])
        e = self.report()["models"][0]["sample"]["edges"][0]
        self.assertEqual((list(e["tests"]), e["tests"]["fillet22"]["ok"]), (["chamfer0.2", "fillet22", "chamfer0.2_single"], True))

    def test_a_run_without_slow_tests_is_as_before(self):
        self.add_models("good.step")
        self.go()
        s = self.report()["models"][0]["summary"]
        self.assertEqual((s["skipped"], s["hangs"], s["tried"]), (0, 0, 70))
        self.assertEqual(self.report()["hangs"], [])


class BlockTests(FlowCase):
    """Fusion hangs inside a call and the maintainer closes it: the second run on the same folder resumes."""

    def reference(self):
        """The report of the same two models without any block."""
        self.add_models("a.step", "b.step")
        fake.STATE["scenarios"] = {}
        self.go()
        reference = self.report()
        fake.x_reset(folder=self.steps, scenarios={})
        return reference

    def blocked_run(self, name="a.step"):
        fake.STATE["scenarios"] = {}
        self.fake_time()
        self.die_when(name, CYLINDER_PULL)
        r = self.report()
        self.assertEqual(r["status"], "in_corso")  # what Fusion left: the plan and every test done, and no run_end
        self.assertNotEqual(self.progress()[-1]["event"], "run_end")
        self.assertEqual(self.progress()[-1]["event"], "op_start")
        self.restart_fusion()

    def test_the_second_run_resumes_records_the_block_and_redoes_nothing(self):
        reference = self.reference()
        self.blocked_run()
        self.go()
        r = self.report()
        self.assertEqual(len(fake.STATE["questions"]), 1)  # asked, and yes is the default
        self.assertEqual((r["status"], [m["status"] for m in r["models"]]), ("completo", ["ok", "ok"]))
        self.assertEqual(r["hangs"], [{"model": "a.step", "where": "op_start", "op": "pull+0.1", "target": "cilindro#1", "seconds": 5000.0, "by": "manuale"}])
        a = r["models"][0]
        cyl = next(f for f in a["sample"]["faces"] if f["id"] == "cilindro#1")
        self.assertEqual(cyl["tests"], {"pull+0.1": {"ok": False, "hang": True, "error": L.HANG_TEXT, "seconds": 5000.0}, "pull-0.1": {"skipped": "lenta"}})
        self.assertEqual((a["summary"]["hangs"], a["summary"]["skipped"], a["summary"]["tried"]), (1, 1, 60 + 1 + 8))  # the block counts as tried and failed
        # no test was done twice: the control (4), the four planes of a.step (8) and the 70 of b.step
        self.assertEqual(len(fake.STATE["feature_calls"]), 4 + 8 + 70)
        done = [(ln["model"], ln["op"], ln["target"]) for ln in self.progress() if ln["event"] == "op_start" and ln["model"] in ("a.step", "b.step")]
        self.assertEqual(len(done), len(set(done)))  # the log of both runs: no test started twice
        self.assertEqual([ln["event"] for ln in self.progress()].count("model_resume"), 1)
        resume = next(ln for ln in self.progress() if ln["event"] == "resume")
        self.assertEqual((resume["model"], resume["op"], resume["target"]), ("a.step", "pull+0.1", "cilindro#1"))
        times = [ln["t"] for ln in self.progress()]
        self.assertEqual(times, sorted(times))  # the clock of the log goes on across the two runs
        # the results are those of a run with no block, but for the test that hung and the one skipped after it
        for model, ref in zip(r["models"], reference["models"]):
            for kind in ("edges", "faces"):
                for rec, ref_rec in zip(model["sample"][kind], ref["sample"][kind]):
                    for oid, t in rec["tests"].items():
                        if not (t.get("hang") or t.get("skipped")):
                            self.assertEqual((t["ok"], t.get("error")), (ref_rec["tests"][oid]["ok"], ref_rec["tests"][oid].get("error")), (rec["id"], oid))
        with open(os.path.join(self.out, "fusion_report.md"), encoding="utf-8") as f:
            md = f.read()
        self.assertIn("**BLOCCHI DI FUSION: 1.**", md)
        self.assertIn("prova pull+0.1 su cilindro#1", md)
        self.assertIn("BLOCCHI DI FUSION: 1", fake.STATE["messages"][-1])
        self.assertClean()

    def test_a_test_that_the_report_had_not_written_yet_comes_back_from_the_progress_file(self):
        """The report is written at most every ten times its own cost: the test just before a block was lost in round 9 (12 chamfers of 0.2 mm, at the places of the fillets that blocked)."""
        self.add_models("a.step", "b.step")
        fake.STATE["scenarios"] = {}
        self.fake_time()
        with mock.patch.object(self.probe.Run, "checkpoint_soon", lambda run: None):  # only the end of each target writes
            self.die_when("a.step", lambda kind, size, entity: kind == "pull" and size < 0 and entity.x_spec["s"] == "cylinder")
        cyl = next(f for f in self.report()["models"][0]["sample"]["faces"] if f["id"] == "cilindro#1")
        self.assertEqual(cyl["tests"], {})  # pull+0.1 of the cylinder was done, and the report on disk does not have it
        self.restart_fusion()
        self.go()
        r = self.report()
        cyl = next(f for f in r["models"][0]["sample"]["faces"] if f["id"] == "cilindro#1")
        self.assertTrue(cyl["tests"]["pull+0.1"]["ok"] and cyl["tests"]["pull+0.1"]["restored"])  # back, with its record
        self.assertEqual((cyl["tests"]["pull-0.1"]["hang"], r["recovered_tests"], r["status"]), (True, 1, "completo"))
        self.assertEqual(len([ln for ln in self.progress() if ln["event"] == "op_start" and ln["model"] == "a.step" and ln["target"] == "cilindro#1"]), 2)  # and was not done again

    def test_a_block_is_the_files_own_a_battery_test_that_hung_is_tried_again_in_the_next_file(self):
        self.add_models("a.step", "b.step")
        self.overrides.update(battery=["split_face"], battery_targets=3, pull_mm=[], chamfer_mm=[], fillet_mm=[])
        fake.STATE["scenarios"] = {}
        self.fake_time()
        self.die_when("a.step", lambda kind, size, entity: kind == "split_face")
        self.restart_fusion()
        self.go()
        a, b = self.report()["models"]
        reasons = [t.get("skipped") or ("hang" if t.get("hang") else "ran") for f in a["sample"]["faces"] for t in f["tests"].values()]
        self.assertEqual(sorted(reasons), ["ha bloccato Fusion in un giro precedente su questo file"] * 2 + ["hang"])  # the other two faces of the battery in a.step
        self.assertTrue(all(t.get("ok") for f in b["sample"]["faces"] for t in f["tests"].values()))  # b.step runs every split_face

    def test_no_answers_resume_false_and_a_different_kit_start_again(self):
        self.add_models("a.step", "b.step")
        self.blocked_run()
        fake.STATE["answer"] = fake.DialogResults.DialogNo
        self.go()
        r = self.report()
        self.assertEqual((len(fake.STATE["questions"]), r["hangs"], r["status"]), (1, [], "completo"))
        self.assertEqual(len(fake.STATE["feature_calls"]), 4 + 70 + 70)  # all again
        self.blocked_run()
        self.go(resume=False)  # answered in advance: no question
        self.assertEqual(fake.STATE.get("questions", []), [])
        self.assertEqual((self.report()["hangs"], len(fake.STATE["feature_calls"])), ([], 4 + 70 + 70))
        self.blocked_run()
        self.go(resume=True)
        self.assertEqual((fake.STATE.get("questions", []), len(self.report()["hangs"])), ([], 1))
        self.blocked_run()
        self.add_models("c.step")  # another kit: the report found is not of these files
        self.go()
        self.assertEqual((fake.STATE.get("questions", []), self.report()["hangs"]), ([], []))

    def old_files(self):
        return sorted(os.path.basename(p) for p in glob.glob(os.path.join(self.out, "*.old-*")))

    def test_a_question_closed_with_the_x_resumes(self):
        self.add_models("a.step", "b.step")
        for closed in (fake.DialogResults.DialogCancel, fake.DialogResults.DialogError):  # whatever the window gives back that is not No
            self.blocked_run()
            fake.STATE["answer"] = closed
            self.go()
            self.assertEqual(len(self.report()["hangs"]), 1, closed)
            self.assertEqual(self.old_files(), [])  # resumed: nothing set aside
            fake.x_reset(folder=self.steps, scenarios={})

    def test_a_file_replaced_after_the_block_is_another_kit_and_the_old_report_is_set_aside(self):
        self.add_models("a.step", "b.step")
        self.blocked_run("b.step")  # a.step is finished, b.step is the one in progress
        with open(os.path.join(self.steps, "a.step"), "wb") as f:
            f.write(b"ISO-10303-21; not the file that was there")  # same name, another size
        self.go()
        r = self.report()
        self.assertEqual(fake.STATE.get("questions", []), [])  # no question: not the same kit
        self.assertEqual((r["hangs"], r["status"], len(fake.STATE["feature_calls"])), ([], "completo", 4 + 70 + 70))
        old = self.old_files()
        self.assertEqual([n.split(".old-")[0] for n in old], ["fusion_progress.jsonl", "fusion_report.json", "fusion_report.md"])
        with open(os.path.join(self.out, [n for n in old if n.startswith("fusion_report.json")][0]), encoding="utf-8") as f:
            self.assertEqual(json.load(f)["status"], "in_corso")  # the unfinished report, whole
        self.assertEqual(sorted(r["set_aside"]), old)
        self.assertIn("messa da parte", self.markdown())
        self.assertIn(old[0], fake.STATE["messages"][-1])

    def test_a_file_that_was_not_started_can_change_without_stopping_the_resume(self):
        self.add_models("a.step", "b.step")
        self.blocked_run()  # stopped in a.step: b.step has not been touched
        with open(os.path.join(self.steps, "b.step"), "wb") as f:
            f.write(b"ISO-10303-21; another one")
        self.go()
        self.assertEqual((len(fake.STATE["questions"]), len(self.report()["hangs"]), self.old_files()), (1, 1, []))

    def test_every_way_of_starting_again_over_an_unfinished_report_sets_it_aside(self):
        self.add_models("a.step", "b.step")
        self.blocked_run()
        fake.STATE["answer"] = fake.DialogResults.DialogNo  # the answer No
        self.go()
        self.assertEqual(len(self.old_files()), 3)
        self.blocked_run()
        self.go(resume=False)  # `resume` false
        self.assertEqual(len(self.old_files()), 6)
        self.blocked_run()
        self.go(resume=True)  # resumed: nothing new aside
        self.assertEqual(len(self.old_files()), 6)
        self.go(resume=False)  # a finished report is replaced as always
        self.assertEqual(len(self.old_files()), 6)
        self.assertNotIn("set_aside", self.report())

    def test_the_plan_is_in_the_report_before_the_first_test_and_a_block_in_the_first_test_resumes(self):
        self.add_models("a.step")
        fake.STATE["scenarios"] = {}
        self.fake_time()
        self.die_when("a.step", lambda kind, size, entity: True)  # the very first test never returns
        m = self.report()["models"][0]
        self.assertEqual((m["status"], m["sample"]["planned_tests"]), ("in_corso", 70))
        self.assertEqual((len(m["sample"]["edges"]), len(m["sample"]["faces"])), (10, 5))
        self.assertEqual([t for rec in m["sample"]["edges"] + m["sample"]["faces"] for t in rec["tests"]], [])
        self.restart_fusion()
        self.go()
        r = self.report()
        self.assertEqual([(h["op"], h["target"]) for h in r["hangs"]], [("chamfer1", "cerchio#1")])
        self.assertEqual((r["status"], r["models"][0]["summary"]["hangs"], r["models"][0]["summary"]["skipped"]), ("completo", 1, 5))  # the other five tests of that edge are skipped
        self.assertEqual(len(fake.STATE["feature_calls"]), 4 + 70 - 1 - 5)

    def test_a_stop_outside_a_test_ends_that_model_and_the_run_goes_on(self):
        self.add_models("a.step", "b.step")
        self.blocked_run()
        path = os.path.join(self.out, "fusion_progress.jsonl")
        with open(path, encoding="utf-8") as f:
            lines = f.read().splitlines()
        with open(path, "w", encoding="utf-8") as f:  # the process died in the scan of a second import, not in a test
            f.write("\n".join(lines[:-1] + ['{"t": 99.0, "event": "scan_start", "model": "a.step"}', '{"t": 99.5, "ev']) + "\n")  # and the last line is cut
        self.go()
        r = self.report()
        a, b = r["models"]
        self.assertEqual((a["status"], b["status"], r["status"]), ("parziale", "ok", "parziale"))
        self.assertIn("fuori da una prova (ultimo evento: scan_start)", a["partial_reason"])
        self.assertEqual((r["hangs"][0]["op"], r["hangs"][0]["where"]), (None, "scan_start"))
        self.assertIn("fermo fuori da una prova", self.markdown())
        self.assertClean()

    def markdown(self):
        with open(os.path.join(self.out, "fusion_report.md"), encoding="utf-8") as f:
            return f.read()

    def test_the_outside_control_closes_fusion_and_its_line_gives_the_time(self):
        self.add_models("a.step", "b.step")
        self.blocked_run()
        path = os.path.join(self.out, "fusion_progress.jsonl")
        with open(path, encoding="utf-8") as f:
            wall = json.loads(f.read().splitlines()[-1])["wall"]
        with open(path, "a", encoding="utf-8") as f:
            f.write(json.dumps({"event": "watchdog_kill", "wall": wall + 245.0}) + "\n")
        self.go()
        h = self.report()["hangs"][0]
        self.assertEqual((h["op"], h["seconds"], h["by"]), ("pull+0.1", 245.0, "watchdog"))

    def test_a_second_block_in_the_resumed_run_is_resumed_in_its_turn(self):
        self.add_models("a.step", "b.step")
        self.blocked_run()
        self.die_when("b.step", lambda kind, size, entity: kind == "pull" and size < 0 and entity.x_spec["s"] == "plane")
        self.restart_fusion()
        self.go()
        r = self.report()
        self.assertEqual([(h["model"], h["op"]) for h in r["hangs"]], [("a.step", "pull+0.1"), ("b.step", "pull-0.1")])
        self.assertEqual((r["status"], [m["status"] for m in r["models"]]), ("completo", ["ok", "ok"]))


class TargetTests(FlowCase):
    """The targets of the kit: `targets/NAME.json` beside the config.json, or the file that a `files` entry names."""

    def write_targets(self, rel, faces=(), edges=()):
        path = os.path.join(self.steps, rel)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as f:
            json.dump({"schema": "solidify-probe-targets", "version": 1, "file": "good.step", "frame": "step", "faces": list(faces), "edges": list(edges)}, f)

    FACES = [
        {"point_mm": [3, 3, 10], "kind": "plane", "area_mm2": 300.0, "why": "top face"},
        {"point_mm": [13, 10, 5], "kind": "cylinder", "why": "wall of the hole"},
        {"point_mm": [10, 10, 5], "kind": "plane", "why": "inside the hole: no face there"},
        {"point_mm": [3, 3, 10], "kind": "cone", "why": "a plane where a cone was asked"},
        {"point_mm": [10, -5, 0], "kind": "plane", "why": "turned: Fusion's (10, 0, 5) is on the front face"},
    ]

    def test_the_convention_finds_by_position_in_both_frames_and_counts_what_is_not_found(self):
        self.add_models("good.step", "other.step")
        self.write_targets("targets/good.json", faces=self.FACES)
        self.go()
        good, other = self.report()["models"]
        t = good["targets"]
        self.assertEqual((t["source"], t["path"], t["only"], t["total"], t["found"], t["not_found"], t["notes"]), ("convenzione", "targets/good.json", True, 5, 3, 2, []))
        faces = good["sample"]["faces"]
        self.assertEqual([f["id"] for f in faces], ["bersaglio-faccia#%d" % k for k in range(1, 6)])
        self.assertEqual([f["target"]["found"] for f in faces], [True, True, False, False, True])
        self.assertEqual([f["target"].get("turned") for f in faces], [False, False, None, None, True])
        self.assertEqual((faces[0]["class"], faces[1]["class"], faces[4]["class"]), ("piano", "cilindro", "piano"))
        self.assertEqual(faces[2]["target"]["reason"], "nessuna faccia nel punto")
        self.assertEqual(faces[3]["target"]["reason"], "tipo diverso (trovato: plane)")
        self.assertEqual(faces[3]["tests"], {})  # not found: not tried
        self.assertEqual((faces[0]["target"]["index"], faces[0]["target"]["why"]), (1, "top face"))
        self.assertEqual(sorted(faces[1]["tests"]), ["pull+0.1", "pull-0.1"])
        self.assertEqual(faces[1]["radius_mm"], 3.0)
        self.assertEqual(good["sample"]["edges"], [])  # only the targets: no random sample
        self.assertEqual((good["sample"]["planned_tests"], good["summary"]["tried"], good["status"]), (6, 6, "ok"))
        self.assertEqual(sorted(good["summary"]["by_class"]), ["bersaglio"])
        self.assertNotIn("targets", other)  # a file with no list of its own: the random sample, the report as ever
        self.assertGreater(len(other["sample"]["edges"]), 0)
        md = self.markdown()
        self.assertIn("Bersagli (da convenzione, `targets/good.json`, solo i bersagli): trovati 3 su 5", md)
        self.assertIn("| bersagli del kit |", md)
        self.assertIn("bersagli trovati/totali", md)
        self.assertClean()

    def markdown(self):
        with open(os.path.join(self.out, "fusion_report.md"), encoding="utf-8") as f:
            return f.read()

    def test_the_entry_of_files_can_add_the_random_sample_or_name_another_file(self):
        self.add_models("good.step")
        self.go()
        sampled = next(f for f in self.report()["models"][0]["sample"]["faces"] if f["class"] == "piano")  # a face that the random sample takes
        top = {"point_mm": sampled["point_mm"], "kind": "plane", "why": "a face that is also sampled"}
        fake.x_reset(folder=self.steps)
        self.write_targets("targets/good.json", faces=[top])
        self.go(files={"good": {"targets_only": False}})
        m = self.report()["models"][0]
        self.assertEqual((m["targets"]["only"], m["targets"]["source"]), (False, "convenzione"))
        indexes = [f["index"] for f in m["sample"]["faces"]]
        self.assertEqual(len(indexes), len(set(indexes)))  # no face twice: the target took the place of the sampled one
        self.assertEqual(m["sample"]["faces"][0]["id"], "bersaglio-faccia#1")  # the targets first
        self.assertEqual(len(m["sample"]["faces"]), 1 + 5)  # the target, and the usual sample of four planes and a cylinder without it
        self.assertGreater(len(m["sample"]["edges"]), 0)
        fake.x_reset(folder=self.steps)
        self.write_targets("elsewhere/list.json", faces=[top])
        self.go(files={"good": {"targets": "elsewhere/list.json"}})
        m = self.report()["models"][0]
        self.assertEqual((m["targets"]["source"], m["targets"]["path"], m["targets"]["only"], m["targets"]["found"]), ("config", "elsewhere/list.json", False, 1))  # a named file: the sample too, unless targets_only
        fake.x_reset(folder=self.steps)
        self.go(files={"good": {"targets": "elsewhere/list.json", "targets_only": True}})
        self.assertEqual(self.report()["models"][0]["sample"]["edges"], [])

    def test_a_list_that_is_missing_or_does_not_read_is_said_and_the_random_sample_is_used(self):
        self.add_models("good.step")
        self.go(files={"good": {"targets": "nope.json"}})
        m = self.report()["models"][0]
        self.assertIn("non si legge", m["targets"]["error"])
        self.assertEqual(m["targets"]["only"], False)
        self.assertGreater(len(m["sample"]["edges"]), 0)
        self.assertTrue(any("nope.json" in w for w in self.report()["config_warnings"]))
        self.assertIn("NON USATI", self.markdown())
        os.makedirs(os.path.join(self.steps, "targets"))
        with open(os.path.join(self.steps, "targets", "good.json"), "w", encoding="utf-8") as f:
            f.write("{not json")
        fake.x_reset(folder=self.steps)
        self.go()
        self.assertIn("non si legge", self.report()["models"][0]["targets"]["error"])
        self.assertGreater(len(self.report()["models"][0]["sample"]["edges"]), 0)

    def test_targets_only_without_any_list_is_said_and_samples(self):
        self.add_models("good.step")
        self.go(files={"good": {"targets_only": True}})
        m = self.report()["models"][0]
        self.assertEqual(m["targets"]["error"], "targets_only senza file di bersagli")
        self.assertGreater(len(m["sample"]["edges"]), 0)

    def test_an_edge_target_is_tried_even_where_the_sample_would_not_take_it(self):
        self.add_models("good.step")
        self.write_targets("targets/good.json", edges=[{"mid_mm": [13, 10, 10], "length_mm": 18.85, "kind": "circle", "why": "rim of the hole"}, {"mid_mm": [10, 10, 10], "kind": "line", "why": "nothing there"}])
        self.go()
        m = self.report()["models"][0]
        edge = m["sample"]["edges"][0]
        self.assertEqual((edge["id"], edge["class"], edge["target"]["found"]), ("bersaglio-spigolo#1", "cerchio", True))
        self.assertEqual(sorted(edge["tests"]), sorted(o["id"] for o in L.edge_ops(L.DEFAULTS)))
        self.assertEqual(edge["faces"][0]["type"], "piano")
        self.assertEqual(m["sample"]["edges"][1]["target"]["reason"], "nessuno spigolo nel punto")
        self.assertEqual((m["targets"]["total"], m["targets"]["found"], m["summary"]["tried"]), (2, 1, 6))

    def test_a_target_of_kind_any_is_found_whatever_type_fusion_gives_it_and_the_report_has_both_types(self):
        self.add_models("good.step")
        rim = {"mid_mm": [13, 10, 10], "length_mm": 18.85, "why": "rim of the hole"}
        top = {"point_mm": [3, 3, 10], "why": "top face"}
        self.write_targets("targets/good.json", edges=[dict(rim, kind="bspline"), dict(rim, kind="any"), dict(rim, kind="circle"), {"mid_mm": [10, 10, 10], "kind": "any", "why": "nothing there"}], faces=[dict(top, kind="any"), dict(top, kind="cone")])
        self.go()
        m = self.report()["models"][0]
        edges, faces = m["sample"]["edges"], m["sample"]["faces"]
        self.assertEqual([e["target"]["declared"] for e in edges], ["bspline", "any", "circle", "any"])
        self.assertEqual([e["target"]["found"] for e in edges], [False, True, True, False])
        self.assertEqual(edges[0]["target"]["reason"], "tipo diverso (trovato: circle)")  # a declared kind is as strict as ever
        self.assertEqual((edges[1]["curve"], edges[1]["class"], edges[1]["geometry_type"]), ("circle", "cerchio", "adsk::core::Circle3D"))  # the type found, next to the one declared
        self.assertEqual((edges[3]["target"]["reason"], edges[3]["class"]), ("nessuno spigolo nel punto", "altro"))
        self.assertEqual(sorted(edges[1]["tests"]), sorted(edges[2]["tests"]))  # tried as the explicit one is
        self.assertEqual([(f["target"]["declared"], f["target"]["found"]) for f in faces], [("any", True), ("cone", False)])
        self.assertEqual((faces[0]["class"], faces[0]["geometry_type"]), ("piano", "adsk::core::Plane"))
        self.assertEqual(faces[1]["target"]["reason"], "tipo diverso (trovato: plane)")
        self.assertEqual((m["targets"]["total"], m["targets"]["found"]), (6, 3))

    def test_the_search_by_position_is_asked_in_centimetres(self):
        self.add_models("good.step")
        self.write_targets("targets/good.json", faces=[self.FACES[0]])  # the point is [3, 3, 10] mm
        self.go()
        point, tolerance = fake.STATE["finds"][0]
        self.assertEqual(tuple(round(v, 9) for v in point), (0.3, 0.3, 1.0))  # the API speaks cm
        self.assertAlmostEqual(tolerance, 1e-4 * 3.0, places=12)  # 1e-4 of the diagonal of the 20 x 20 x 10 mm block, 3 cm

    def test_what_the_component_finds_in_another_body_is_not_a_target_of_the_main_one(self):
        self.add_models("good.step")
        fake.STATE["scenarios"] = {"good.step": fake.Scenario(second_body=3.0)}  # a second block 30 mm to the side, with the same tempIds
        self.write_targets("targets/good.json", faces=[{"point_mm": [33, 3, 10], "kind": "plane", "why": "top of the other body"}, {"point_mm": [3, 3, 10], "kind": "plane", "why": "top of the main body"}])
        self.go()
        faces = self.report()["models"][0]["sample"]["faces"]
        self.assertEqual([f["target"]["found"] for f in faces], [False, True])
        self.assertEqual(faces[0]["target"]["reason"], "nessuna faccia nel punto")
        self.assertEqual(faces[1]["index"], 0)

    def test_a_slow_search_says_which_target_it_is_on_before_and_writes_a_line_for_each_after(self):
        self.fake_time()
        self.add_models("good.step")
        self.write_targets("targets/good.json", faces=self.FACES)
        fake.CLOCK["per_find"] = 30.0  # as on a body of 16,599 faces: half a minute for a call; a target not found is searched in both frames
        self.go(time_limit_s=3600)
        lines = self.progress()
        searches = [ln for ln in lines if ln["event"] == "target_search"]
        self.assertEqual([(s["k"], s["of"], s["kind"], s["found"], s["seconds"]) for s in searches], [(1, 5, "face", True, 30.0), (2, 5, "face", True, 30.0), (3, 5, "face", False, 60.0), (4, 5, "face", False, 60.0), (5, 5, "face", True, 60.0)])
        self.assertTrue(all(s["model"] == "good.step" for s in searches))
        steps = [(ln["event"], ln["k"]) for ln in lines if ln["event"].startswith("target_search")]
        self.assertEqual(steps, [(event, k) for k in range(1, 6) for event in ("target_search_start", "target_search")])  # a line BEFORE each search: a Fusion that stops inside it leaves that one last
        self.assertEqual([(ln["kind"], ln["of"]) for ln in lines if ln["event"] == "target_search_start"], [("face", 5)] * 5)
        self.assertEqual([t for t in fake.STATE["texts"] if "cerco" in t], ["Modello 1 di 1: good.step, cerco il bersaglio %d di 5. Non toccare Fusion." % k for k in range(1, 6)])
        walls = [ln["wall"] for ln in lines[next(i for i, ln in enumerate(lines) if ln["event"] == "scan_end") : next(i for i, ln in enumerate(lines) if ln["event"] == "op_start" and ln["model"] == "good.step") + 1]]
        self.assertLessEqual(max(b - a for a, b in zip(walls, walls[1:])), 60.5)  # from the end of the scan to the first test the longest silence is one target
        self.assertEqual(self.report()["models"][0]["status"], "ok")

    def big_body_with_a_target(self):
        self.fake_time()
        self.add_models("big.step")
        fake.STATE["scenarios"] = {"big.step": fake.Scenario(extra_edges=1000)}
        self.write_targets("targets/big.json", edges=[{"mid_mm": [13, 10, 10], "length_mm": 18.85, "kind": "circle", "why": "rim"}])

    def test_the_listing_of_the_edges_of_a_big_body_is_not_silent(self):
        self.big_body_with_a_target()
        fake.CLOCK["per_item"] = 0.05  # 1,000 edges to list: 50 s that were silent
        self.go(time_limit_s=3600, max_scan_edges=100)  # the scan skips most edges (its stride): the listing reads those
        lines = self.progress()
        self.assertGreaterEqual(len([ln for ln in lines if ln["event"] == "target_index"]), 4)
        self.assertTrue(next(ln for ln in lines if ln["event"] == "target_search")["found"])

    def test_the_edges_that_the_scan_has_read_are_not_read_again_for_the_targets(self):
        reads, found = {}, {}
        real = self.probe.Run.resolve_targets

        def counted(run, *args):
            before = fake.STATE["reads"]["edges"]
            result = real(run, *args)
            reads[run.cfg["max_scan_edges"]] = fake.STATE["reads"]["edges"] - before
            return result

        for stride in (20000, 100):  # the scan reads every edge / about one in eleven
            fake.x_reset(folder=None)
            self.big_body_with_a_target()
            with mock.patch.object(self.probe.Run, "resolve_targets", counted):
                self.go(time_limit_s=3600, max_scan_edges=stride)
            edge = self.report()["models"][0]["sample"]["edges"][0]
            found[stride] = (edge["index"], edge["target"]["found"], edge["length_mm"])
        self.assertEqual(found[20000], found[100])  # the same target, the same place in the collection
        self.assertTrue(found[100][1])
        self.assertLess(reads[20000], 10)  # a few reads to find the target again: no listing
        self.assertGreater(reads[100], 900)  # the edges that the stride skipped (about 1,000 of 1,000 + the block's own)

    def test_cancel_is_honoured_while_the_edges_are_listed_and_while_a_target_is_searched(self):
        for phase in ("leggo", "cerco"):  # the words of the window's text at that moment
            fake.x_reset(folder=None)
            self.big_body_with_a_target()
            fake.CLOCK["per_item"] = 0.05
            cancelled = property(lambda window, phase=phase: phase in getattr(window, "x_message", ""))
            with mock.patch.object(fake.ProgressDialog, "wasCancelled", cancelled):
                self.go(time_limit_s=3600, max_scan_edges=100)
            self.assertEqual(self.report()["status"], "interrotto", phase)
            self.assertEqual([ln["event"] for ln in self.progress()].count("target_search"), 0, phase)
            t = self.report()["models"][0]["targets"]
            self.assertEqual((t["total"], t["found"], t["only"]), (1, 0, True), phase)  # said even if the search never got to the end
            self.assertIn("trovati 0 su 1", self.markdown())
            self.assertNotIn("NON USATI", self.markdown())
            self.assertClean()

    def test_a_list_of_one_kind_does_not_read_the_indices_of_the_other_and_the_text_counts_what_is_searched(self):
        reads = {}

        def counted(real):
            def resolve(run, *args):
                before = dict(fake.STATE["reads"])
                result = real(run, *args)
                reads.update({k: fake.STATE["reads"][k] - before[k] for k in before})
                return result

            return resolve

        edges = [{"mid_mm": [13, 10, 10], "length_mm": 18.85, "kind": "circle", "why": "rim"}, {"mid_mm": [13, 10, 0], "length_mm": 18.85, "kind": "any", "why": "the other rim"}]
        for what, kwargs in (("edges", {"edges": edges}), ("faces", {"faces": self.FACES[:2]})):
            fake.x_reset(folder=None)
            self.add_models("good.step")
            self.write_targets("targets/good.json", **kwargs)
            with mock.patch.object(self.probe.Run, "resolve_targets", counted(self.probe.Run.resolve_targets)):
                self.go()
            self.assertEqual((reads["faces"] == 0, reads["edges"] == 0), (what == "edges", what == "faces"), (what, reads))
            self.assertEqual([t for t in fake.STATE["texts"] if "cerco" in t], ["Modello 1 di 1: good.step, cerco il bersaglio %d di 2. Non toccare Fusion." % k for k in (1, 2)])
            self.assertEqual(self.report()["models"][0]["targets"]["found"], 2)

    def test_the_size_asked_is_in_the_target_next_to_the_one_found_and_a_far_one_is_still_taken(self):
        self.add_models("good.step")
        top = {"point_mm": [3, 3, 10], "kind": "plane", "why": "top face"}
        self.write_targets("targets/good.json", faces=[dict(top, area_mm2=5.0), dict(top, area_mm2=None)], edges=[{"mid_mm": [13, 10, 10], "length_mm": 18.85, "kind": "circle", "why": "rim"}, {"mid_mm": [10, 10, 10], "kind": "line", "why": "nothing there"}])
        self.go()
        m = self.report()["models"][0]
        far, none = m["sample"]["faces"]
        self.assertEqual((far["target"]["found"], far["target"]["asked_mm"], none["target"]["asked_mm"]), (True, 5.0, None))
        self.assertGreater(far["area_mm2"], 300)  # 5 asked, about 372 found: the nearest in size is taken and never refused, the report lets the analysis decide
        rim, nothing = m["sample"]["edges"]
        self.assertEqual((rim["target"]["asked_mm"], round(rim["length_mm"], 2)), (18.85, 18.85))
        self.assertEqual((nothing["target"]["found"], nothing["target"]["asked_mm"]), (False, None))
        self.assertNotIn("geometry_type", nothing)  # a target that was not found has no geometry

    def test_a_block_in_the_search_leaves_the_geometry_on_disk_and_the_resume_skips_the_rest_of_the_model(self):
        self.add_models("good.step")
        self.write_targets("targets/good.json", faces=self.FACES)
        saved = os.path.join(self.tmp.name, "at-death")

        def dies(component, *args):
            shutil.copytree(self.out, saved)  # a process that dies writes nothing more: the files as they are now
            raise fake.ProcessDied()

        with mock.patch.object(fake.Component, "findBRepUsingPoint", dies), warnings.catch_warnings():
            warnings.simplefilter("ignore", ResourceWarning)
            with self.assertRaises(fake.ProcessDied):
                self.probe.run({})
            gc.collect()
        shutil.rmtree(self.out)
        shutil.copytree(saved, self.out)
        m = self.report()["models"][0]
        self.assertEqual((m["status"], m["import"]["ok"], m["geometry"]["faces_total"], m["geometry"]["edges_total"]), ("in_corso", True, 7, 14))  # what was read before the search
        self.assertEqual(self.progress()[-1]["event"], "target_search_start")
        self.restart_fusion()
        self.go()
        r = self.report()
        self.assertEqual(len(fake.STATE["questions"]), 1)  # the report on disk is the one of an unfinished run of this kit
        self.assertEqual((r["models"][0]["status"], r["hangs"][0]["op"], r["hangs"][0]["where"]), ("parziale", None, "target_search_start"))
        self.assertIn("fuori da una prova (ultimo evento: target_search_start)", r["models"][0]["partial_reason"])
        self.assertEqual(r["models"][0]["summary"]["tried"], 0)
        self.assertClean()

    def test_when_the_search_by_position_fails_on_every_target_the_model_gets_the_random_sample(self):
        self.add_models("good.step")
        self.write_targets("targets/good.json", faces=self.FACES[:2])

        def broken(self, *args):
            raise AttributeError("no such method")

        with mock.patch.object(fake.Component, "findBRepUsingPoint", broken):
            self.go()
        m = self.report()["models"][0]
        self.assertEqual((m["targets"]["found"], m["targets"]["only"]), (0, False))
        self.assertIn("errore su tutti i bersagli", m["targets"]["notes"][-1])
        self.assertTrue(all("AttributeError" in f["target"]["reason"] for f in m["sample"]["faces"][:2]))
        self.assertGreater(m["summary"]["tried"], 0)  # the random sample was tried: the run was not wasted
        self.assertEqual(len(m["sample"]["edges"]), 10)


# ---------------------------------------------------------------------------------------------- the names of the API

# every member of Fusion's API that SolidifyProbe.py and the fake use: {class: members}; the names marked in NEWER are
# not in the 2020 stubs and were checked on the live reference (help.autodesk.com, November 2026) instead
API_USED = {
    "core.Base": ["objectType"],
    "core.Application": ["get", "userInterface", "importManager", "documents", "activeDocument", "version", "getLastError", "measureManager"],
    "core.MeasureManager": ["measureMinimumDistance"],
    "core.MeasureResults": ["value"],
    "core.UserInterface": ["messageBox", "createFolderDialog", "createProgressDialog"],
    "core.FolderDialog": ["title", "initialDirectory", "showDialog", "folder"],
    "core.ProgressDialog": ["isCancelButtonShown", "show", "hide", "progressValue", "message", "wasCancelled"],
    "core.ImportManager": ["createSTEPImportOptions", "importToNewDocument", "importToTarget2"],
    "core.STEPImportOptions": ["isViewFit"],
    "core.Documents": ["add", "count"],
    "core.Document": ["close", "activate", "products"],
    "core.Products": ["itemByProductType"],
    "core.UnitsManager": ["defaultLengthUnits"],
    "core.ObjectCollection": ["create", "add", "count", "item"],
    "core.ValueInput": ["createByReal"],
    "core.Point3D": ["create", "x", "y", "z", "distanceTo"],
    "core.Vector3D": ["x", "y", "z"],
    "core.BoundingBox3D": ["minPoint", "maxPoint"],
    "core.Curve3D": ["curveType"],
    "core.Circle3D": ["center", "normal"],
    "core.Arc3D": ["center", "normal"],
    "core.NurbsCurve3D": ["degree"],
    "core.CurveEvaluator3D": ["getParameterExtents", "getPointAtParameter", "getEndPoints"],
    "core.Surface": ["surfaceType", "evaluator"],
    "core.Plane": ["origin", "normal"],
    "core.Cylinder": ["origin", "axis", "radius"],
    "core.Cone": ["origin", "axis", "radius", "halfAngle"],
    "core.Sphere": ["radius"],
    "core.Torus": ["majorRadius", "minorRadius"],
    "core.SurfaceEvaluator": ["getNormalAtPoint"],
    "fusion.Design": ["rootComponent", "allComponents", "timeline", "designType", "designIntent", "unitsManager", "exportManager", "createInterferenceInput", "analyzeInterference"],
    "fusion.Components": ["count", "item"],
    "fusion.Component": ["bRepBodies", "features", "sketches", "xYConstructionPlane", "yZConstructionPlane", "xZConstructionPlane", "constructionPlanes", "entityToken", "findBRepUsingPoint"],
    "fusion.ConstructionPlanes": ["createInput", "add"],
    "fusion.ConstructionPlaneInput": ["setByOffset"],
    "fusion.ConstructionPlane": ["geometry"],
    "fusion.BRepBodies": ["count", "item"],
    "fusion.BRepBody": ["faces", "edges", "volume", "area", "isSolid", "isValid", "name", "parentComponent", "preciseBoundingBox", "boundingBox", "shells", "lumps", "vertices", "getPhysicalProperties"],
    "fusion.BRepShells": ["count", "item"],
    "fusion.BRepShell": ["isClosed"],
    "fusion.BRepVertex": ["geometry", "tempId"],
    "fusion.PhysicalProperties": ["volume", "area", "centerOfMass", "accuracy", "getPrincipalMomentsOfInertia"],
    "fusion.TemporaryBRepManager": ["get", "copy", "booleanOperation"],
    "fusion.InterferenceResults": ["count", "item"],
    "fusion.InterferenceResult": ["interferenceBody"],
    "fusion.ExportManager": ["createSTEPExportOptions", "execute"],
    "fusion.Occurrence": ["bRepBodies", "deleteMe", "childOccurrences"],
    "fusion.BRepFaces": ["count", "item"],
    "fusion.BRepFace": ["geometry", "area", "edges", "tempId", "pointOnFace", "centroid", "tangentiallyConnectedFaces"],
    "fusion.BRepEdges": ["count", "item"],
    "fusion.BRepEdge": ["geometry", "length", "tempId", "pointOnEdge", "faces", "evaluator", "tangentiallyConnectedEdges", "isTolerant", "tolerance"],
    "fusion.Timeline": ["count", "item", "markerPosition", "deleteAllAfterMarker"],
    "fusion.TimelineObject": ["name", "healthState", "errorOrWarningMessage"],
    "fusion.Feature": ["deleteMe", "healthState", "errorOrWarningMessage", "name"],
    "fusion.Features": ["chamferFeatures", "filletFeatures", "offsetFacesFeatures", "extrudeFeatures", "shellFeatures", "draftFeatures", "splitFaceFeatures", "splitBodyFeatures", "combineFeatures", "scaleFeatures", "mirrorFeatures"],
    "fusion.ShellFeatures": ["createInput", "add"],
    "fusion.ShellFeatureInput": ["insideThickness"],
    "fusion.DraftFeatures": ["createInput", "add"],
    "fusion.DraftFeatureInput": ["setSingleAngle"],
    "fusion.SplitFaceFeatures": ["createInput", "add"],
    "fusion.SplitBodyFeatures": ["createInput", "add"],
    "fusion.CombineFeatures": ["createInput", "add"],
    "fusion.CombineFeatureInput": ["operation", "isKeepToolBodies"],
    "fusion.ScaleFeatures": ["createInput", "add"],
    "fusion.ScaleFeatureInput": ["setToNonUniform"],
    "fusion.MirrorFeatures": ["createInput", "add"],
    "fusion.ExtrudeFeatureInput": ["setSymmetricExtent"],
    "fusion.ExtrudeFeature": ["bodies"],
    "fusion.ChamferFeatures": ["createInput2", "add"],
    "fusion.ChamferFeatureInput": ["chamferEdgeSets"],
    "fusion.ChamferEdgeSets": ["addEqualDistanceChamferEdgeSet"],
    "fusion.FilletFeatures": ["createInput", "add"],
    "fusion.FilletFeatureInput": ["edgeSetInputs"],
    "fusion.FilletEdgeSetInputs": ["addConstantRadiusEdgeSet"],
    "fusion.OffsetFacesFeatures": ["createInput", "add"],
    "fusion.ExtrudeFeatures": ["addSimple", "createInput", "add"],
    "fusion.Sketches": ["add"],
    "fusion.Sketch": ["sketchCurves", "profiles", "modelToSketchSpace", "intersectWithSketchPlane", "projectCutEdges", "project2", "project"],
    "fusion.SketchCurves": ["sketchLines", "sketchCircles"],
    "fusion.SketchLines": ["addTwoPointRectangle"],
    "fusion.SketchCircles": ["addByCenterRadius"],
    "fusion.Profiles": ["item"],
}
NEWER = {
    ("fusion.Design", "designIntent"),
    ("fusion.BRepBody", "preciseBoundingBox"),
    ("fusion.FilletFeatureInput", "edgeSetInputs"),
    ("fusion.FilletEdgeSetInputs", "addConstantRadiusEdgeSet"),
    ("fusion.OffsetFacesFeatures", "createInput"),
    ("fusion.OffsetFacesFeatures", "add"),
    ("fusion.Sketch", "project2"),  # May 2025 (the reference says so); `project` is the retired name that the script falls back on
}
ENUMS = {
    "core.SurfaceTypes": ["PlaneSurfaceType", "CylinderSurfaceType", "ConeSurfaceType", "SphereSurfaceType", "TorusSurfaceType", "NurbsSurfaceType", "EllipticalCylinderSurfaceType", "EllipticalConeSurfaceType"],
    "core.Curve3DTypes": ["Line3DCurveType", "Arc3DCurveType", "Circle3DCurveType", "NurbsCurve3DCurveType", "Ellipse3DCurveType", "EllipticalArc3DCurveType", "InfiniteLine3DCurveType"],
    "core.DocumentTypes": ["FusionDesignDocumentType"],
    "core.DialogResults": ["DialogOK", "DialogNo"],
    "core.MessageBoxButtonTypes": ["OKButtonType", "YesNoButtonType"],
    "core.MessageBoxIconTypes": ["InformationIconType", "WarningIconType"],
    "fusion.FeatureHealthStates": ["HealthyFeatureHealthState", "WarningFeatureHealthState", "ErrorFeatureHealthState", "SuppressedFeatureHealthState", "RolledBackFeatureHealthState", "UnknownFeatureHealthState"],
    "fusion.DesignTypes": ["DirectDesignType", "ParametricDesignType"],
    "fusion.FeatureOperations": ["NewBodyFeatureOperation", "CutFeatureOperation", "JoinFeatureOperation", "IntersectFeatureOperation"],
    "fusion.CalculationAccuracy": ["HighCalculationAccuracy"],
    "fusion.BooleanTypes": ["DifferenceBooleanType", "IntersectionBooleanType", "UnionBooleanType"],
    "fusion.BRepEntityTypes": ["BRepFaceEntityType", "BRepEdgeEntityType"],
}
ENUMS_NEWER = {("core.Curve3DTypes", "Polyline3DCurveType"), ("fusion.DesignIntentTypes", "PartDesignIntentType"), ("fusion.DesignIntentTypes", "AssemblyDesignIntentType"), ("fusion.DesignIntentTypes", "HybridDesignIntentType")}
# attribute names that are not API: methods of dict, list, str, file and the standard library modules the script imports
PLAIN = {"cast", "strip", "isoformat", "astimezone", "expired", "get", "items", "setdefault", "update", "append", "remove", "add", "join", "split", "replace", "startswith", "endswith", "format", "lower", "write", "close", "flush", "keys", "values", "pop", "extend", "index", "count", "sort"}
STDLIB_ROOTS = ("os", "sys", "time", "math", "platform", "datetime", "traceback")


class NameTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with open(os.path.join(PROBE_DIR, "SolidifyProbe.py"), encoding="utf-8") as f:
            cls.tree = ast.parse(f.read())

    def test_every_attribute_the_script_uses_is_either_listed_here_or_its_own(self):
        listed = {m for members in API_USED.values() for m in members}
        own = set(dir(L))
        own |= {n.name for n in ast.walk(self.tree) if isinstance(n, (ast.FunctionDef, ast.ClassDef))}
        own |= {n.attr for n in ast.walk(self.tree) if isinstance(n, ast.Attribute) and isinstance(n.value, ast.Name) and n.value.id == "self"}
        unknown = set()
        for node in ast.walk(self.tree):
            if not isinstance(node, ast.Attribute):
                continue
            root = node.value
            while isinstance(root, ast.Attribute):
                root = root.value
            if isinstance(root, ast.Name) and root.id in STDLIB_ROOTS + ("L", "adsk"):
                continue  # checked in the tests below
            if node.attr not in listed | own | PLAIN:
                unknown.add(node.attr)
        self.assertEqual(unknown, set(), "API names used by the script and missing from API_USED: check them on the reference, then add them")

    def test_module_level_names_exist(self):
        modules = {"os": os, "sys": sys, "L": L}
        import datetime
        import math
        import platform
        import time
        import traceback

        modules.update(datetime=datetime, math=math, platform=platform, time=time, traceback=traceback)
        for node in ast.walk(self.tree):
            if isinstance(node, ast.Attribute) and isinstance(node.value, ast.Name) and node.value.id in modules:
                self.assertTrue(hasattr(modules[node.value.id], node.attr), "%s.%s" % (node.value.id, node.attr))
            if isinstance(node, ast.Attribute) and isinstance(node.value, ast.Attribute) and isinstance(node.value.value, ast.Name) and node.value.value.id == "os" and node.value.attr == "path":
                self.assertTrue(hasattr(os.path, node.attr), "os.path." + node.attr)
        # adsk.core.X and adsk.fusion.X: the classes and enumerations (members are checked against the fake and the stubs below)
        fake.x_reset()
        adsk, core, fusion = fake.install()
        self.addCleanup(fake.uninstall)
        for node in ast.walk(self.tree):
            if isinstance(node, ast.Attribute) and isinstance(node.value, ast.Attribute) and isinstance(node.value.value, ast.Name) and node.value.value.id == "adsk":
                self.assertTrue(hasattr(adsk.core if node.value.attr == "core" else adsk.fusion, node.attr), "adsk.%s.%s" % (node.value.attr, node.attr))
            if isinstance(node, ast.Attribute) and isinstance(node.value, ast.Name) and node.value.id == "adsk":
                self.assertIn(node.attr, ("core", "fusion", "doEvents"))

    def test_the_fake_has_no_member_that_is_not_listed(self):
        # a name the fake invented would hide a wrong name in the script: every public member must be one the script uses
        listed = {m for members in API_USED.values() for m in members}
        for name, cls in vars(fake).items():
            if isinstance(cls, type) and not name.startswith("_") and name != "Scenario":
                for attr, value in vars(cls).items():
                    if not attr.startswith(("_", "x_")) and attr not in ("cast", "isValid", "create", "get", "save", "saveAs") and not isinstance(value, int):
                        self.assertIn(attr, listed, "%s.%s: a name the fake has and the script does not use" % (name, attr))

    @unittest.skipUnless(os.environ.get("ADSK_STUBS_DIR"), "set ADSK_STUBS_DIR to the folder adsk/ of the `adsk` package (pip download adsk) to check the names")
    def test_names_exist_in_the_official_stubs(self):
        stubs = {}
        for ns in ("core", "fusion"):
            with open(os.path.join(os.environ["ADSK_STUBS_DIR"], ns + ".py"), encoding="utf-8") as f:
                stubs[ns] = ast.parse(f.read())

        def members(ns, name):
            for n in stubs[ns].body:
                if isinstance(n, ast.ClassDef) and n.name == name:
                    found = {m.name for m in n.body if isinstance(m, ast.FunctionDef)} | {t.id for m in n.body if isinstance(m, ast.Assign) for t in m.targets if isinstance(t, ast.Name)}
                    for base in n.bases:  # the members of the base classes count too
                        b = ast.unparse(base).split(".")
                        found |= members(b[0] if len(b) == 2 else ns, b[-1])
                    return found
            return set()

        missing = []
        for qualified, names in API_USED.items():
            ns, name = qualified.split(".")
            have = members(ns, name)
            for m in names:
                if m not in have and (qualified, m) not in NEWER:
                    missing.append("%s.%s" % (qualified, m))
        for qualified, names in ENUMS.items():
            ns, name = qualified.split(".")
            have = members(ns, name)
            missing += ["%s.%s" % (qualified, m) for m in names if m not in have]
        self.assertEqual(missing, [], "not in the stubs (and not marked NEWER): check the live reference")
        for name, cls in vars(fake).items():  # and the fake's own members, against the class of the same name
            if isinstance(cls, type) and not name.startswith("_") and name not in ("Scenario", "Base"):
                for ns in ("core", "fusion"):
                    have = members(ns, name)
                    if have:
                        for attr, value in vars(cls).items():
                            if not attr.startswith(("_", "x_")) and not isinstance(value, int) and attr not in ("cast", "isValid", "create", "get") and attr not in have:
                                self.assertIn((ns + "." + name, attr), NEWER | {("fusion.ChamferFeatures", "add")}, "fake %s.%s is not in the stub of %s" % (name, attr, name))


if __name__ == "__main__":
    unittest.main()
