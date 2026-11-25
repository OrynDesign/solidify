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
import importlib.util
import json
import os
import sys
import tempfile
import unittest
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
            return [json.loads(line) for line in f]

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
        self.assertTrue(all(label.endswith("#1") for label in order[: 6 + 6 + 2 + 2]))  # the first target of every class comes first

    def test_a_chain_and_a_scan_that_skips_edges(self):
        self.add_models("big.step")
        fake.STATE["scenarios"] = {"big.step": fake.Scenario(extra_edges=300)}
        self.go(max_scan_edges=100, edges_per_class=2)
        geo = self.report()["models"][0]["geometry"]
        self.assertEqual(geo["edges_total"], 314)
        self.assertLess(geo["edges_scanned"], geo["edges_total"])
        self.assertIn("scansione di", geo["scan_note"])
        self.assertEqual(self.report()["status"], "completo")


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
        self.assertEqual(sum(len(e["tests"]) for e in m["sample"]["edges"]), 12)  # cerchio#1 and segmento#1 came before the first face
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


# ---------------------------------------------------------------------------------------------- the names of the API

# every member of Fusion's API that SolidifyProbe.py and the fake use: {class: members}; the names marked in NEWER are
# not in the 2020 stubs and were checked on the live reference (help.autodesk.com, November 2026) instead
API_USED = {
    "core.Application": ["get", "userInterface", "importManager", "documents", "activeDocument", "version", "getLastError"],
    "core.UserInterface": ["messageBox", "createFolderDialog", "createProgressDialog"],
    "core.FolderDialog": ["title", "initialDirectory", "showDialog", "folder"],
    "core.ProgressDialog": ["isCancelButtonShown", "show", "hide", "progressValue", "message", "wasCancelled"],
    "core.ImportManager": ["createSTEPImportOptions", "importToNewDocument"],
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
    "fusion.Design": ["rootComponent", "allComponents", "timeline", "designType", "designIntent", "unitsManager"],
    "fusion.Components": ["count", "item"],
    "fusion.Component": ["bRepBodies", "features", "sketches", "xYConstructionPlane", "entityToken"],
    "fusion.BRepBodies": ["count", "item"],
    "fusion.BRepBody": ["faces", "edges", "volume", "area", "isSolid", "isValid", "name", "parentComponent", "preciseBoundingBox", "boundingBox"],
    "fusion.BRepFaces": ["count", "item"],
    "fusion.BRepFace": ["geometry", "area", "edges", "tempId", "pointOnFace"],
    "fusion.BRepEdges": ["count", "item"],
    "fusion.BRepEdge": ["geometry", "length", "tempId", "pointOnEdge", "faces", "evaluator", "tangentiallyConnectedEdges", "isTolerant", "tolerance"],
    "fusion.Timeline": ["count", "item", "markerPosition", "deleteAllAfterMarker"],
    "fusion.TimelineObject": ["name", "healthState", "errorOrWarningMessage"],
    "fusion.Feature": ["deleteMe", "healthState", "errorOrWarningMessage", "name"],
    "fusion.Features": ["chamferFeatures", "filletFeatures", "offsetFacesFeatures", "extrudeFeatures"],
    "fusion.ChamferFeatures": ["createInput2", "add"],
    "fusion.ChamferFeatureInput": ["chamferEdgeSets"],
    "fusion.ChamferEdgeSets": ["addEqualDistanceChamferEdgeSet"],
    "fusion.FilletFeatures": ["createInput", "add"],
    "fusion.FilletFeatureInput": ["edgeSetInputs"],
    "fusion.FilletEdgeSetInputs": ["addConstantRadiusEdgeSet"],
    "fusion.OffsetFacesFeatures": ["createInput", "add"],
    "fusion.ExtrudeFeatures": ["addSimple"],
    "fusion.Sketches": ["add"],
    "fusion.Sketch": ["sketchCurves", "profiles"],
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
}
ENUMS = {
    "core.SurfaceTypes": ["PlaneSurfaceType", "CylinderSurfaceType", "ConeSurfaceType", "SphereSurfaceType", "TorusSurfaceType", "NurbsSurfaceType", "EllipticalCylinderSurfaceType", "EllipticalConeSurfaceType"],
    "core.Curve3DTypes": ["Line3DCurveType", "Arc3DCurveType", "Circle3DCurveType", "NurbsCurve3DCurveType", "Ellipse3DCurveType", "EllipticalArc3DCurveType", "InfiniteLine3DCurveType"],
    "core.DocumentTypes": ["FusionDesignDocumentType"],
    "core.DialogResults": ["DialogOK"],
    "core.MessageBoxButtonTypes": ["OKButtonType"],
    "core.MessageBoxIconTypes": ["InformationIconType", "WarningIconType"],
    "fusion.FeatureHealthStates": ["HealthyFeatureHealthState", "WarningFeatureHealthState", "ErrorFeatureHealthState", "SuppressedFeatureHealthState", "RolledBackFeatureHealthState", "UnknownFeatureHealthState"],
    "fusion.DesignTypes": ["DirectDesignType", "ParametricDesignType"],
    "fusion.FeatureOperations": ["NewBodyFeatureOperation", "CutFeatureOperation"],
}
ENUMS_NEWER = {("core.Curve3DTypes", "Polyline3DCurveType"), ("fusion.DesignIntentTypes", "PartDesignIntentType"), ("fusion.DesignIntentTypes", "AssemblyDesignIntentType"), ("fusion.DesignIntentTypes", "HybridDesignIntentType")}
# attribute names that are not API: methods of dict, list, str, file and the standard library modules the script imports
PLAIN = {"cast", "strip", "isoformat", "astimezone", "expired", "get", "items", "setdefault", "update", "append", "remove", "add", "join", "split", "replace", "startswith", "endswith", "format", "lower", "write", "close", "flush", "keys", "values", "pop", "extend", "index", "count"}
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
