#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""The survey, the battery and the fidelity checks of the Fusion probe 1.4, run from its first line to its last against the stand-in
scripts/fusion/fake_adsk.py (NOT Fusion: it proves the flow, the names and the records, never what Fusion does). The matrix of the API
(ok / api_missing / error per check), a block inside a check, the time limit of the survey, the twin file of a pair, and the pure parts
(`probe_logic.py`): the census, the chains by connected component, the sample by area, the percentiles.

    python3 -m unittest discover -s scripts -p test_fusion_probe_survey.py     (from the repository root)
"""
import contextlib
import gc
import io
import json
import os
import shutil
import sys
import tempfile
import unittest
import warnings
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import test_fusion_probe_flow as base  # noqa: E402
import fusion_survey as fs  # noqa: E402
import kit_targets as kt  # noqa: E402

fake, L = base.fake, base.L
ALL_SURVEY = ["census", "chains", "physical", "roundtrip", "sections", "projection"]  # what needs no twin file
ALL_BATTERY = list(L.BATTERY)


class SurveyCase(base.FlowCase):
    def run_one(self, **config):
        self.add_models("a.step")
        self.go(**config)
        return self.report()["models"][0]

    def events(self):
        return [(ln["event"], ln.get("op")) for ln in self.progress()]

    def markdown(self):
        with open(os.path.join(self.out, "fusion_report.md"), encoding="utf-8") as f:
            return f.read()


class SurveyTests(SurveyCase):
    def test_the_survey_goes_first_and_every_check_says_what_it_found(self):
        fake.STATE["scenarios"] = {"a.step": fake.Scenario(face_chains={2: [3], 3: [2, 4], 4: [3]})}  # three side faces in a chain
        m = self.run_one(survey=ALL_SURVEY + ["booleans"])
        s = m["survey"]
        self.assertEqual({k: v["status"] for k, v in s.items()}, dict.fromkeys(ALL_SURVEY, "ok") | {"booleans": "skipped"})
        self.assertIn("pair", s["booleans"]["skipped"])
        census = s["census"]["data"]
        self.assertEqual((census["faces_total"], census["edges_total"]), (7, 14))
        self.assertEqual({k: v["count"] for k, v in census["faces"]["types"].items()}, {"piano": 6, "cilindro": 1})
        self.assertEqual(census["faces"]["geometry_types"], {"adsk::core::Plane": 6, "adsk::core::Cylinder": 1})
        self.assertEqual({k: v["count"] for k, v in census["edges"]["types"].items()}, {"line": 12, "circle": 2})
        self.assertEqual(len(census["faces"]["smallest"]), 7)
        self.assertEqual(census["faces"]["smallest"][0][1:], ["cilindro", 6])  # the cylinder, 18.8 mm2, is the smallest
        chains = s["chains"]["data"]
        self.assertEqual(chains["components"]["chains"], 5)  # four faces alone and a chain of three
        self.assertEqual(chains["components"]["chains_by_size"]["3"], 1)
        self.assertEqual(chains["raw"], {"0": 4, "1": 2, "2": 1})  # what Fusion lists is kept raw, next to the chain that the lists make
        self.assertEqual((chains["curved_isolated"], chains["curved_chained"]), (1, 0))
        self.assertEqual(chains["edges"]["chains"], 14)
        self.assertEqual([r[1] for r in chains["rows"]], [1, 1, 3, 3, 3, 1, 1])
        self.assertEqual(len(chains["rows"][0]), 8)  # index, size, raw, type, area, centroid
        physical = s["physical"]["data"]["bodies"][0]
        self.assertAlmostEqual(physical["volume_mm3"], 4000 - 3.141592653589793 * 90, places=3)
        self.assertEqual((physical["solid"], physical["valid"], physical["shells"], physical["closed_shells"], physical["lumps"]), (True, True, 1, 1, 1))
        self.assertEqual(physical["principal_moments_kgcm2"], [1.0, 2.0, 3.0])
        trip = s["roundtrip"]["data"]
        self.assertEqual((trip["faces"], trip["edges"], trip["volume_rel"]), ([7, 7], [14, 14], 0.0))
        self.assertFalse([f for f in os.listdir(self.out) if f.startswith("roundtrip")])  # the file of the trip is removed
        sections = s["sections"]["data"]["planes"]
        self.assertEqual([(p["axis"], p["entities"], p["api"]) for p in sections], [("X", 5, "intersectWithSketchPlane"), ("Y", 5, "intersectWithSketchPlane"), ("Z", 5, "intersectWithSketchPlane")])
        self.assertEqual(sections[0]["types"], {"adsk::core::SketchLine": 4, "adsk::core::SketchCircle": 1})
        self.assertEqual([round(p["offset_mm"], 3) for p in sections], [10.0, 10.0, 5.0])  # the middle of the box
        projection = s["projection"]["data"]["faces"]
        self.assertEqual([(f["type"], f["entities"], f["api"]) for f in projection], [("cilindro", 2, "project2")])
        events = self.events()
        self.assertLess(events.index(("op_start", "check:census")), events.index(("scan_start", None)))  # before the scan and the tests
        self.assertNotIn("reopen", [e for e, _ in events])  # every check gave the model back as it was
        self.assertTrue(all(s[k]["seconds"] >= 0 for k in ALL_SURVEY))
        self.assertClean()

    def test_a_name_that_this_fusion_lacks_is_api_missing_and_the_other_checks_go_on(self):
        fake.STATE["missing"] = {"tangentiallyConnectedFaces", "intersectWithSketchPlane", "project2"}
        r = self.run_one(survey=ALL_SURVEY)
        s = r["survey"]
        self.assertEqual((s["chains"]["status"], s["chains"]["api_missing"]), ("api_missing", "BRepFace.tangentiallyConnectedFaces"))
        self.assertEqual({k: s[k]["status"] for k in ("census", "physical", "roundtrip", "sections", "projection")}, dict.fromkeys(("census", "physical", "roundtrip", "sections", "projection"), "ok"))
        self.assertEqual({p["api"] for p in s["sections"]["data"]["planes"]}, {"projectCutEdges"})  # the older name of the same thing
        self.assertEqual(s["projection"]["data"]["faces"][0]["api"], "project")
        ends = {(ln["op"], ln["api_missing"]) for ln in self.progress() if ln["event"] == "op_end" and "api_missing" in ln}
        self.assertEqual(ends, {("check:chains", "BRepFace.tangentiallyConnectedFaces")})  # the progress file has the matrix too
        matrix = self.report()["api_matrix"]
        self.assertEqual(matrix["chains"]["api_missing"], {"BRepFace.tangentiallyConnectedFaces": 1})
        self.assertEqual(matrix["census"]["ok"], 1)
        with open(os.path.join(self.out, "fusion_report.md"), encoding="utf-8") as f:
            md = f.read()
        self.assertIn("Nomi dell'API che questo Fusion non ha (la matrice e' in cima al rapporto .md): BRepFace.tangentiallyConnectedFaces\n", fake.STATE["messages"][-1])  # the window at the end says it too
        self.assertIn("## Matrice delle API", md)
        self.assertIn("| chains | 0 | BRepFace.tangentiallyConnectedFaces (1) | 0 | 0 | 0 |", md)
        self.assertIn("Survey: census ok", md)
        self.assertIn("- `chains`: BRepFace.tangentiallyConnectedFaces", md)
        self.assertClean()

    def test_an_error_is_an_error_with_the_text_and_not_a_script_bug(self):
        fake.STATE["scenarios"] = {"a.step": fake.Scenario()}
        with mock.patch.object(fake.BRepBody, "getPhysicalProperties", side_effect=RuntimeError("3 : the body has no valid shell")):
            r = self.run_one(survey=["physical", "census"])
        self.assertEqual((r["survey"]["physical"]["status"], r["survey"]["physical"]["error"]), ("error", "RuntimeError: 3 : the body has no valid shell"))
        self.assertEqual(r["survey"]["census"]["status"], "ok")
        self.assertNotIn("script_error", r["survey"]["physical"])
        self.assertEqual(self.report()["status"], "completo")

    def test_the_survey_is_off_unless_asked_for_and_does_not_touch_the_tests(self):
        r = self.run_one()
        self.assertEqual(r["survey"], {})
        self.assertNotIn("check:census", [op for _, op in self.events()])
        self.assertEqual((r["summary"]["tried"], r["summary"]["planned"]), (70, 70))

    def test_the_time_limit_of_the_survey_cuts_it_and_the_tests_still_have_their_own(self):
        fake.CLOCK["per_item"] = 1.0
        r = self.run_one(survey=["census", "chains", "sections"], survey_limit_s=5, time_limit_s=10**6)
        s = r["survey"]
        self.assertEqual(s["census"]["status"], "error")
        self.assertIn("limite di tempo del survey", s["census"]["error"])
        self.assertEqual((s["chains"]["status"], s["sections"]["status"]), ("skipped", "skipped"))
        self.assertGreater(r["summary"]["tried"], 0)  # the model is not cut for it


class ChainsTests(SurveyCase):
    """1.5: a face of a chain that an earlier list already gave is not asked; the numbers are those of asking every face."""
    WHOLE = {2: [3, 4, 5], 3: [2, 4, 5], 4: [2, 3, 5], 5: [2, 3, 4]}  # Fusion's lists in round 9: the whole chain of the face, the face itself left out

    def chains(self, scenario, **config):
        fake.STATE["scenarios"] = {"a.step": scenario}
        fake.STATE["chain_calls"] = 0
        return self.run_one(survey=["chains"], edges_per_class=0, faces_per_class=0, **config)["survey"]["chains"]["data"]

    def test_the_known_faces_of_a_chain_are_not_asked_and_the_numbers_are_the_same(self):
        with mock.patch.object(self.probe, "FIRST_COMPARED", 1):
            fast = self.chains(fake.Scenario(face_chains=self.WHOLE), chains_check_every=3)
            asked = fake.STATE["chain_calls"]
            self.setUp()
            full = self.chains(fake.Scenario(face_chains=self.WHOLE), chains_check_every=0)
        self.assertEqual((asked, fake.STATE["chain_calls"]), (5, 7))  # faces 0, 1, 2 (the chain), 3 (every 3rd: compared) and 6; the 1.4 way asks all seven
        self.assertEqual(fast["calls"], {"asked": 4, "inferred": 2, "compared": 1, "mismatch": 0})
        self.assertEqual(fast["raw"], {"0": 3, "3": 4})
        self.assertNotIn("partial", fast)
        for key in ("components", "raw", "by_type", "rows", "edges"):
            self.assertEqual(fast[key], full[key], key)

    def test_a_fusion_that_lists_only_the_neighbours_is_found_out_and_every_face_is_asked(self):
        with mock.patch.object(self.probe, "FIRST_COMPARED", 1):
            data = self.chains(fake.Scenario(face_chains={2: [3], 3: [2, 4], 4: [3]}), chains_check_every=1000)
        self.assertEqual(data["calls"]["mismatch"], 1)
        self.assertEqual((data["raw"], data["components"]["chains_by_size"]["3"]), ({"0": 4, "1": 2, "2": 1}, 1))  # as the 1.4 gave

    def test_the_time_limit_keeps_what_was_read_and_says_how_far_it_got(self):
        fake.CLOCK["per_item"] = 2.0
        data = self.chains(fake.Scenario(face_chains=self.WHOLE), chains_limit_s=5, time_limit_s=10**6)
        self.assertIn("facce 3 di 7, spigoli 0 di 14", data["partial"])
        self.assertEqual(len(data["rows"]), 3)
        self.assertEqual(self.report()["models"][0]["survey"]["chains"]["status"], "ok")  # a partial result, not an error
        self.assertIn("catene: PARZIALE", self.markdown())


class SurveyHeartbeatTests(SurveyCase):
    """A check over every face of a big file is a long call loop: the window and the progress file move (round 7 took a working Fusion for a block), and Cancel works."""

    def big(self):
        self.fake_time()
        self.add_models("big.step")
        fake.STATE["scenarios"] = {"big.step": fake.Scenario(extra_edges=3000)}
        fake.CLOCK["per_item"] = 0.01  # 30 s of reading, a tick (200 items) is 2 s

    def test_a_line_that_names_the_check_every_few_seconds(self):
        self.big()
        self.go(survey=["census"], time_limit_s=3600, survey_limit_s=3600)
        beats = [ln for ln in self.progress() if ln["event"] == "survey_progress"]
        self.assertTrue(4 <= len(beats) <= 9, len(beats))
        self.assertEqual({(b["op"], b["target"], b["model"]) for b in beats}, {("check:census", "corpo", "big.step")})  # `interruption` finds a block in the loop by it
        self.assertEqual([b["done"] for b in beats if b["what"] == "tipi di spigolo"], sorted(b["done"] for b in beats if b["what"] == "tipi di spigolo"))
        self.assertTrue(any(t.startswith("Modello 1 di 1: big.step, survey, tipi di spigolo: ") for t in fake.STATE["texts"]))
        self.assertEqual(self.report()["status"], "completo")

    def test_cancel_works_in_the_survey(self):
        self.big()
        fake.STATE["cancel_after"] = 14
        self.go(survey=["census", "chains"], time_limit_s=3600, survey_limit_s=3600)
        events = [e for e, _ in self.events()]
        self.assertEqual(self.report()["models"][0]["status"], "interrotto")
        self.assertIn(("op_start", "check:census"), self.events())
        self.assertNotIn("scan_start", events)
        self.assertClean()


class PairTests(SurveyCase):
    def twin(self, **scenario):
        self.add_models("a.step", "twin.step")
        fake.STATE["scenarios"] = {"twin.step": fake.Scenario(**scenario)}
        self.go(survey=["booleans", "interference", "hausdorff"], files={"a": {"pair": "twin.step", "edges_per_class": 0, "faces_per_class": 0}, "twin": {"edges_per_class": 0, "faces_per_class": 0}})
        return self.report()["models"][0]["survey"]

    def test_booleans_interference_and_the_distance_that_fusion_measures(self):
        fake.STATE["distance_cm"] = 0.002
        s = self.twin(volume_cm3=3.0)  # the original is smaller than ours: ours stands out by 717 mm3
        self.assertEqual({k: v["status"] for k, v in s.items()}, {"pair_import": "ok", "booleans": "ok", "interference": "ok", "hausdorff": "ok"})
        b = s["booleans"]["data"]
        self.assertAlmostEqual(b["intersection_mm3"], 3000.0, places=3)
        self.assertAlmostEqual(b["ours_minus_original_mm3"], 4000 - 3.141592653589793 * 90 - 3000, places=3)
        self.assertEqual(b["original_minus_ours_mm3"], 0.0)
        self.assertAlmostEqual(b["mean_out_mm"], b["ours_minus_original_mm3"] / b["ours_area_mm2"], places=9)
        self.assertEqual((b["mean_in_mm"], b["bbox_shift_mm"], b["frame_ok"]), (0.0, 0.0, True))
        self.assertEqual(s["interference"]["data"]["count"], 1)
        self.assertAlmostEqual(s["interference"]["data"]["volume_mm3"], 3000.0, places=3)
        h = s["hausdorff"]["data"]
        self.assertEqual((h["ours_to_original"]["p50"], h["original_to_ours"]["max"], h["min_mm"]), (0.02, 0.02, 0.02))  # 0.002 cm
        self.assertEqual(h["ours_to_original"]["n"], 8 + 7)  # the eight vertices and a point of each of the seven faces
        kinds = {k for k in fake.STATE["measured"]}
        self.assertIn(("BRepVertex", "BRepBody"), kinds)  # a vertex of the real body against the other real body
        self.assertIn(("Point3D", "BRepBody"), kinds)
        self.assertIn(("BRepBody", "BRepBody"), kinds)
        self.assertNotIn("reopen", [e for e, _ in self.events()])  # the twin was taken out again
        self.assertEqual(self.report()["models"][1]["survey"]["booleans"]["status"], "skipped")  # the twin has no twin
        self.assertClean()

    def test_a_twin_that_is_an_assembly_has_its_body_in_a_child_occurrence(self):
        s = self.twin(assembly=True)  # 3 of the 53 originals of round 9: "l'importazione non ha portato corpi"
        self.assertEqual((s["pair_import"]["status"], s["pair_import"]["data"]["bodies"], s["booleans"]["status"]), ("ok", 1, "ok"))
        self.assertNotIn("reopen", [e for e, _ in self.events()])

    def test_interference_that_fusion_answers_with_none_is_a_result_of_its_own(self):
        fake.STATE["interference_none"] = True
        s = self.twin()
        self.assertEqual((s["interference"]["status"], s["interference"]["data"]), ("ok", {"no_result": True, "count": None, "volume_mm3": None}))
        self.assertIn("interferenza: nessun risultato", self.markdown())

    def test_a_face_whose_area_fusion_will_not_give_is_counted_and_does_not_stop_the_checks(self):
        fake.STATE["area_fails"] = {1}
        s = self.twin()  # the checks that need the twin: the distances sample the faces by area
        self.assertEqual(s["hausdorff"]["status"], "ok")
        self.setUp()
        fake.STATE["area_fails"] = {1}
        s = self.run_one(survey=["census", "chains", "projection"], edges_per_class=0, faces_per_class=0)["survey"]
        self.assertEqual([s[k]["status"] for k in ("census", "chains", "projection")], ["ok"] * 3)
        self.assertEqual(s["census"]["data"]["faces"]["unmeasured"], 1)
        self.assertEqual(s["census"]["data"]["faces_total"], 7)

    def test_the_twin_is_out_of_the_document_before_the_export_and_before_the_next_model(self):
        self.add_models("a.step", "twin.step")
        self.go(survey=["booleans", "roundtrip"], files={"a": {"pair": "twin.step", "edges_per_class": 0, "faces_per_class": 0}})
        s = self.report()["models"][0]["survey"]
        self.assertEqual((s["booleans"]["status"], s["roundtrip"]["status"]), ("ok", "ok"))
        self.assertEqual(fake.STATE["exports"], [0, 0])  # nothing in the timeline when the model was exported (a twin would be a feature): twin.step has its own round trip

    def test_the_hausdorff_points_are_a_setting(self):
        self.add_models("a.step", "twin.step")
        self.go(survey=["hausdorff"], hausdorff_points=6, files={"a": {"pair": "twin.step", "edges_per_class": 0, "faces_per_class": 0}})
        h = self.report()["models"][0]["survey"]["hausdorff"]["data"]
        self.assertEqual(h["ours_to_original"]["n"], 6)
        self.assertEqual(h["ours_to_original"]["p95"], 0.01)

    def test_a_twin_that_is_missing_or_a_name_that_this_fusion_lacks_is_the_answer_of_every_check_that_needs_it(self):
        self.add_models("a.step")
        self.go(survey=["booleans", "hausdorff"], files={"a": {"pair": "nope.step", "edges_per_class": 0, "faces_per_class": 0}})
        s = self.report()["models"][0]["survey"]
        self.assertEqual(s["pair_import"]["status"], "error")
        self.assertIn("nope.step", s["booleans"]["error"])
        self.assertEqual(s["hausdorff"]["status"], "error")
        self.assertEqual(len([e for e, o in self.events() if o == "check:booleans"]), 2)  # the start and the end, and the import was not tried again by the second check
        fake.x_reset(folder=self.steps)
        fake.STATE["missing"] = {"importToTarget2"}
        self.add_models("twin.step")
        self.go(survey=["interference"], files={"a": {"pair": "twin.step", "edges_per_class": 0, "faces_per_class": 0}})
        s = self.report()["models"][0]["survey"]
        self.assertEqual((s["pair_import"]["status"], s["pair_import"]["api_missing"], s["interference"]["status"]), ("api_missing", "ImportManager.importToTarget2", "api_missing"))


class BatteryTests(SurveyCase):
    def battery(self, **config):
        return self.run_one(battery=ALL_BATTERY, **{"battery_v2": True, **config})

    def test_every_operation_on_its_targets_and_taken_back(self):
        m = self.battery(battery_targets=3)
        faces = m["sample"]["faces"]
        self.assertEqual([f["id"] for f in faces], ["cilindro#1", "piano#1", "piano#2", "piano#3", "piano#4"])
        plane_ops = ["pull+0.1", "pull-0.1", "shell0.5", "draft2", "split_face", "hole", "move_face+1", "move_face-1"]
        self.assertEqual(sorted(faces[1]["tests"]), sorted(plane_ops))  # the battery is for the first 3 faces of the plan
        self.assertEqual(sorted(faces[2]["tests"]), sorted(plane_ops))
        self.assertEqual(sorted(faces[0]["tests"]), ["pull+0.1", "pull-0.1", "split_face"])  # shell, draft, hole and move are for planes
        self.assertEqual(sorted(faces[3]["tests"]), ["pull+0.1", "pull-0.1"])
        body = m["sample"]["bodies"][0]
        self.assertEqual((body["id"], body["class"]), ("corpo", "corpo"))
        self.assertEqual(sorted(body["tests"]), sorted(L.BATTERY_BODY))
        for rec in faces + [body]:
            for oid, t in rec["tests"].items():
                if oid.startswith("move_face"):  # never run: the API moves bodies only in a parametric design
                    self.assertIn("parametrico", t["skipped"])
                    continue
                self.assertTrue(t["ok"] and t["restored"] and not t.get("dirty"), (rec["id"], oid, t))
        t = body["tests"]
        self.assertEqual(t["scale"]["volume_ratio"], 1.0)  # the factors multiply to 1
        self.assertEqual((t["mirror"]["bodies_after"], t["split_body"]["bodies_after"]), (2, 2))
        self.assertEqual([t[k]["volume_ratio"] for k in ("split_body", "combine_cut", "combine_join", "combine_intersect")], [0.5, 0.8, 1.15, 0.2])
        self.assertEqual(faces[1]["tests"]["shell0.5"]["faces_after"], 8)
        self.assertEqual(faces[1]["tests"]["hole"]["faces_after"], 9)
        calls = [k for k, _ in fake.STATE["feature_calls"]]
        self.assertEqual((calls.count("shell"), calls.count("hole"), calls.count("box"), calls.count("combine_cut")), (2, 2, 3, 1))  # the box of each combine is made by an extrusion
        s = m["summary"]
        self.assertEqual((s["tried"] + s["skipped"], s["skipped"], s["script_errors"], s["dirty"]), (s["planned"], 4, 0, 0))  # the four move_face tests of the two planes
        self.assertEqual(s["planned"], 70 + 6 + 1 + 2 * 6)  # the 70 of 1.3, the body's six, the cylinder's split, six new tests on each of the two planes
        self.assertEqual(s["by_class"]["corpo"]["combine_cut"], {"tried": 1, "ok": 1})
        with open(os.path.join(self.out, "fusion_report.md"), encoding="utf-8") as f:
            md = f.read()
        self.assertIn("| corpo intero (batteria) |", md)
        self.assertIn("shell0.5", md)
        self.assertClean()

    def test_the_shell_takes_the_tangent_chain_with_the_face_unless_the_config_asks_for_the_face_alone(self):
        self.battery(battery_targets=3)
        self.assertEqual(fake.STATE["shells"], [True, True])  # the call of 1.5 as it was before `shell_chain` existed: the two planes of the sample
        self.setUp()
        m = self.battery(battery_targets=3, shell_chain=[True, False])
        self.assertEqual(fake.STATE["shells"], [True, False, True, False])
        self.assertEqual({k for k in m["sample"]["faces"][1]["tests"] if k.startswith("shell")}, {"shell0.5", "shell0.5_single"})

    def test_a_big_body_gets_the_battery_on_fewer_faces(self):
        m = self.battery(battery_targets=4, battery_big_faces=3, battery_targets_big=1)
        with_battery = [f["id"] for f in m["sample"]["faces"] if "shell0.5" in f["tests"] or "split_face" in f["tests"]]
        self.assertEqual(with_battery, ["cilindro#1"])  # the first face of the plan: a cylinder, which only splits

    def test_battery_off_is_the_old_run(self):
        m = self.run_one()
        self.assertEqual(m["sample"]["bodies"], [])
        self.assertEqual(sorted(m["sample"]["faces"][1]["tests"]), ["pull+0.1", "pull-0.1"])

    def test_a_refusal_of_fusion_is_the_verdict_and_a_missing_name_is_api_missing(self):
        fake.STATE["scenarios"] = {"a.step": fake.Scenario(fail=lambda kind, size, curve, length: "Impossibile creare il guscio" if kind == "shell" else None)}
        fake.STATE["missing"] = {"splitBodyFeatures", "combineFeatures"}
        m = self.battery(battery_targets=2)
        shell = m["sample"]["faces"][1]["tests"]["shell0.5"]
        self.assertEqual((shell["ok"], shell["error"], shell["restored"]), (False, "3 : Impossibile creare il guscio", True))
        body = m["sample"]["bodies"][0]["tests"]
        self.assertEqual((body["split_body"]["api_missing"], body["split_body"]["error"]), ("Features.splitBodyFeatures", "api_missing: Features.splitBodyFeatures"))
        self.assertEqual({body[k]["api_missing"] for k in ("combine_cut", "combine_join", "combine_intersect")}, {"Features.combineFeatures"})
        self.assertNotIn("script_error", body["split_body"])
        self.assertTrue(body["mirror"]["ok"])  # the rest of the battery goes on
        self.assertEqual(m["summary"]["script_errors"], 0)
        self.assertIn(("split_body", "Features.splitBodyFeatures"), {(ln["op"], ln["api_missing"]) for ln in self.progress() if ln["event"] == "op_end" and "api_missing" in ln})
        matrix = self.report()["api_matrix"]
        self.assertEqual(matrix["split_body"]["api_missing"], {"Features.splitBodyFeatures": 1})
        self.assertEqual((matrix["shell0.5"]["ok"], matrix["shell0.5"]["error"]), (0, 1))
        self.assertEqual(matrix["shell0.5"]["example"], "3 : Impossibile creare il guscio")

    def test_shell_and_draft_of_1_4_are_not_run_unless_battery_v2_and_the_draft_pulls_along_the_axis_of_the_face(self):
        m = self.run_one(battery=["shell", "draft"], battery_targets=3, pull_mm=[], chamfer_mm=[], fillet_mm=[])
        for f in m["sample"]["faces"]:
            self.assertTrue(all("battery_v2" in t["skipped"] for t in f["tests"].values()), f["tests"])
        self.assertNotIn("shell", [k for k, _ in fake.STATE["feature_calls"]])
        self.setUp()
        m = self.run_one(battery=["draft"], battery_v2=True, battery_targets=5, pull_mm=[], chamfer_mm=[], fillet_mm=[])
        self.assertEqual([f["tests"]["draft2"]["ok"] for f in m["sample"]["faces"] if "draft2" in f["tests"]], [True] * 4)  # the four planes
        self.assertTrue(fake.STATE["drafts"])
        for face_normal, pull in fake.STATE["drafts"]:
            self.assertEqual(sum(a * b for a, b in zip(face_normal, pull)), 0)  # 1.4 always pulled along z: the top and the bottom could not be drafted

    def test_an_operation_that_has_used_its_seconds_is_skipped_in_that_file_only(self):
        self.add_models("a.step", "b.step")
        slow_split = lambda kind, size, entity: 20.0 if kind == "split_face" else 0.0
        fake.STATE["scenarios"] = {"a.step": fake.Scenario(delay=slow_split), "b.step": fake.Scenario(delay=slow_split)}
        self.fake_time()
        self.go(battery=["split_face"], battery_targets=3, slow_s=100, op_budget_s=30, time_limit_s=10**6, files={"b": {"op_budget_s": 100}})
        a, b = self.report()["models"]
        splits = lambda m: [(f["id"], f["tests"]["split_face"].get("skipped", "ran")) for f in m["sample"]["faces"] if "split_face" in f["tests"]]
        self.assertEqual(splits(a), [("cilindro#1", "ran"), ("piano#1", "ran"), ("piano#2", "tetto di tempo (file, operazione)")])  # 20 s, 40 s: over 30
        self.assertEqual({t for _, t in splits(b)}, {"ran"})  # the budget is the file's own
        self.assertEqual(a["sample"]["faces"][0]["tests"]["pull+0.1"].get("skipped"), None)  # the other operations are not cut


class BlockInTheBatteryAndTheSurveyTests(SurveyCase):
    def die_inside(self, cls, attr):
        """Fusion stops answering inside `cls.attr`: the files of the output folder stay as they were at that moment."""
        saved = os.path.join(self.tmp.name, "at-death")

        def freeze():
            shutil.rmtree(saved, ignore_errors=True)
            shutil.copytree(self.out, saved)

        fake.STATE["on_death"] = freeze

        def dies(*args, **kwargs):
            freeze()
            raise fake.ProcessDied()

        with mock.patch.object(cls, attr, dies), warnings.catch_warnings():
            warnings.simplefilter("ignore", ResourceWarning)
            with self.assertRaises(fake.ProcessDied):
                self.probe.run({})
            gc.collect()
        shutil.rmtree(self.out)
        shutil.copytree(saved, self.out)

    def test_a_block_in_a_check_is_that_check_and_the_resume_goes_on_with_the_rest_and_tries_it_again_in_the_next_model(self):
        self.add_models("a.step", "b.step")
        self.fake_time()
        self.overrides.update(survey=ALL_SURVEY, edges_per_class=1, faces_per_class=1)
        self.die_inside(fake.Sketch, "intersectWithSketchPlane")
        self.assertEqual(self.report()["status"], "in_corso")
        self.restart_fusion()
        self.go()
        r = self.report()
        a, b = r["models"]
        self.assertEqual(r["hangs"][0]["op"], "check:sections")
        self.assertEqual(a["survey"]["sections"]["status"], "hang")
        self.assertEqual([a["survey"][k]["status"] for k in ("census", "chains", "physical", "roundtrip", "projection")], ["ok"] * 5)
        self.assertEqual((a["status"], b["status"], r["status"]), ("ok", "ok", "completo"))
        self.assertGreater(a["summary"]["tried"], 0)  # the model went on to its scan and its tests
        self.assertEqual(b["survey"]["sections"]["status"], "ok")  # a block is the file's: one hang of `chains` took the check off 74 files in round 9
        self.assertEqual(b["survey"]["census"]["status"], "ok")
        starts = [ln["op"] for ln in self.progress() if ln["event"] == "op_start" and ln["model"] == "a.step" and ln["op"].startswith("check:")]
        self.assertEqual(len(starts), len(set(starts)))  # no check started twice
        self.assertEqual(r["api_matrix"]["sections"]["hang"], 1)
        self.assertClean()

    def test_a_block_in_a_battery_test_skips_that_test_on_the_other_faces_and_goes_on(self):
        self.add_models("a.step")
        self.fake_time()
        self.overrides.update(battery=["shell", "draft"], battery_v2=True, battery_targets=3, pull_mm=[], chamfer_mm=[], fillet_mm=[])
        self.die_when("a.step", lambda kind, size, entity: kind == "shell")
        self.restart_fusion()
        self.go()
        r = self.report()
        faces = r["models"][0]["sample"]["faces"]
        hung = [f["id"] for f in faces if f["tests"].get("shell0.5", {}).get("hang")]
        self.assertEqual(len(hung), 1)
        skipped = [f["id"] for f in faces if f["tests"].get("shell0.5", {}).get("skipped") == "ha bloccato Fusion in un giro precedente su questo file"]
        self.assertEqual(len(skipped), 1)  # the other face of the battery: not tried
        draft = [f["tests"].get("draft2") for f in faces if f["id"] in skipped]
        self.assertTrue(draft[0]["ok"])  # the other tests of the battery are
        self.assertEqual(r["status"], "completo")
        self.assertClean()


class ConfigAndLogicTests(unittest.TestCase):
    def test_survey_and_battery_are_lists_of_names_kept_in_the_order_they_run(self):
        config, warnings_ = L.load_config(None)
        self.assertEqual((config["survey"], config["battery"], config["pair"]), ([], [], ""))
        import json
        import tempfile

        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "config.json")
            with open(path, "w", encoding="utf-8") as f:
                json.dump({"survey": ["projection", "census", "chains"], "battery": "hole", "pair": " x__original.step ", "draft_deg": [2, 5], "files": {"a": {"survey": ["nope"], "battery_targets": 3}}}, f)
            config, warnings_ = L.load_config(path)
        self.assertEqual(config["survey"], ["census", "chains", "projection"])  # the order of L.SURVEY_CHECKS
        self.assertEqual((config["battery"], config["pair"], config["draft_deg"]), (["hole"], "x__original.step", [2, 5]))
        self.assertEqual(config["files"]["a"], {"battery_targets": 3})
        self.assertEqual(len(warnings_), 1)
        self.assertIn("survey", warnings_[0])

    def test_a_block_in_the_loop_of_a_check_is_found_by_its_sign_of_life(self):
        report = {"models": [{"file": "a.step", "status": "in_corso"}]}
        events = [{"event": "survey_progress", "wall": 1000.0, "model": "a.step", "op": "check:chains", "target": "corpo", "what": "catene di facce"}]
        stop = L.interruption(report, events, 1300.0)
        self.assertEqual((stop["op"], stop["target"], stop["seconds"], stop["by"]), ("check:chains", "corpo", 300.0, "manuale"))
        self.assertIsNone(L.interruption(report, [{"event": "scan_progress", "wall": 1000.0, "model": "a.step"}], 1300.0)["op"])  # a scan's line says no test

    def test_the_operations_of_the_battery(self):
        config = dict(L.DEFAULTS, battery=list(L.BATTERY), shell_mm=[0.5, 1], draft_deg=[2], move_mm=[1])
        self.assertEqual([o["id"] for o in L.face_ops(config)], ["pull+0.1", "pull-0.1", "shell0.5", "shell1", "draft2", "split_face", "hole", "move_face+1"])
        self.assertEqual([o["id"] for o in L.body_ops(config)], list(L.BATTERY_BODY))
        self.assertEqual(L.body_ops(L.DEFAULTS), [])
        cyl, plane = {"class": "cilindro"}, {"class": "piano"}
        self.assertEqual([o["id"] for o in L.face_ops(config) if L.applies(o, cyl)], ["pull+0.1", "pull-0.1", "shell0.5", "shell1", "draft2", "split_face", "hole", "move_face+1"][:2] + ["split_face"])
        self.assertTrue(all(L.applies(o, plane) for o in L.face_ops(config)))

    def test_api_missing_names_the_class_without_its_namespace(self):
        self.assertEqual(L.api_missing(AttributeError("'adsk.fusion.BRepFace' object has no attribute 'foo'")), "BRepFace.foo")
        self.assertEqual(L.api_missing(AttributeError("'BRepFace' object has no attribute 'foo'")), "BRepFace.foo")
        self.assertIsNone(L.api_missing(RuntimeError("'BRepFace' object has no attribute 'foo'")))
        self.assertIsNone(L.api_missing(AttributeError("something else")))
        self.assertEqual(L.check_status(AttributeError("'X' object has no attribute 'y'")), ("api_missing", "X.y"))
        self.assertEqual(L.check_status(RuntimeError("3 : no")), ("error", "RuntimeError: 3 : no"))

    def test_chains_are_the_connected_components_however_fusion_lists_them(self):
        ids = [1, 2, 3, 4, 5, 6]
        neighbours = L.components(ids, [(1, 2), (2, 3), (5, 6)])  # one lists the neighbours...
        whole = L.components(ids, [(1, 2), (1, 3), (2, 1), (2, 3), (3, 1), (3, 2), (6, 5)])  # ...the other the whole chain from each face
        self.assertEqual(neighbours, {1: 3, 2: 3, 3: 3, 4: 1, 5: 2, 6: 2})
        self.assertEqual(neighbours, whole)
        self.assertEqual(L.components([1], [(1, 9)]), {1: 1})  # a neighbour that is not a face of the body is left out

    def test_a_pick_by_area_is_spread_by_area_and_the_same_every_time(self):
        areas = [100.0, 1.0, 1.0, 1.0, 97.0]
        self.assertEqual(L.pick_by_area(areas, 2), [0, 4])
        self.assertEqual(L.pick_by_area(areas, 100), [0, 1, 3, 4])  # never the same face twice, and a face of 1 in 200 may fall between the 100 middles
        self.assertEqual(L.pick_by_area(areas, 4), L.pick_by_area(areas, 4))
        self.assertEqual(L.pick_by_area([], 3), [])
        self.assertEqual(L.pick_by_area([0.0, 0.0], 3), [])

    def test_percentiles_are_measured_values(self):
        self.assertEqual(L.percentiles([5, 1, 3, 2, 4]), {"p50": 3, "p95": 5, "max": 5})
        self.assertEqual(L.percentiles(list(range(1, 101)), (50, 95, 100)), {"p50": 50, "p95": 95, "max": 100})
        self.assertEqual(L.percentiles([7]), {"p50": 7, "p95": 7, "max": 7})
        self.assertEqual(L.percentiles([]), {})

    def test_the_census_by_type_with_scale_free_slivers(self):
        rows = [(0, "piano", 1000.0), (1, "piano", 0.5), (2, "cilindro", 0.0005), (3, "cilindro", 50.0)]
        c = L.type_census(rows, 1050.5)
        self.assertEqual({k: v["count"] for k, v in c["types"].items()}, {"piano": 2, "cilindro": 2})
        self.assertEqual(c["smallest"][0], [0.0005, "cilindro", 2])
        self.assertEqual(c["slivers"], {"1e-06": 1, "1e-05": 1, "0.0001": 1, "0.001": 2})  # fractions of the body's area: the same shape at any scale has the same counts
        scaled = L.type_census([(i, k, a * 100) for i, k, a in rows], 1050.5 * 100)
        self.assertEqual(scaled["slivers"], c["slivers"])


class AnalyzerTests(SurveyCase):
    """`fusion_survey.py` on the report of a run of the fake over a part in two variants and a part with a twin: the tables, the pairing by place and the exit status."""

    def report_of_a_kit(self):
        self.add_models("p__original.step", "p__ours.step", "p__nurbs.step")
        fake.STATE["scenarios"] = {
            "p__original.step": fake.Scenario(face_chains={5: [6], 6: [5]}),  # the original: the cylinder is in a chain with a plane
            "p__ours.step": fake.Scenario(volume_cm3=3.0),  # ours: the cylinder alone, a smaller volume
            "p__nurbs.step": fake.Scenario(face_chains={5: [6], 6: [5]}),
        }
        self.go(survey=ALL_SURVEY + ["booleans", "interference", "hausdorff"], battery=["shell", "scale"], battery_targets=1, edges_per_class=1, faces_per_class=1, files={"p__ours": {"pair": "p__original.step"}, "p__nurbs": {"pair": "p__original.step"}})
        return os.path.join(self.out, "fusion_report.json")

    def run_analyzer(self, *args):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            status = fs.main(list(args))
        return status, out.getvalue()

    def test_the_tables_of_a_kit(self):
        status, text = self.run_analyzer(self.report_of_a_kit(), "--faces")
        self.assertEqual(status, 0)
        self.assertIn("1 reports, 1 parts, 3 models, variants: ours, original, nurbs", text)
        self.assertRegex(text, r"(?m)^booleans +2 ")  # the matrix has a row for every check
        self.assertRegex(text, r"(?m)^piano +6 \(\d+\.\d%\) +6 \(\d+\.\d%\) +6")  # faces by type, the three variants
        self.assertRegex(text, r"(?m)^ours +1 +1 +0 +100\.0%")  # our cylinder is alone...
        self.assertRegex(text, r"(?m)^original +1 +0 +1 +0\.0%")  # ...the original's is in a chain: what `chain_short` counts
        self.assertIn("p ours: paired 7, same type 7, curved pairs 1, curved: ours alone, original in a chain 1,", text)
        self.assertIn("p nurbs: paired 7, same type 7, curved pairs 1, curved: ours alone, original in a chain 0,", text)
        self.assertRegex(text, r"p nurbs: .*curved: same chain size 1,")  # the variant that agrees with the original
        self.assertRegex(text, r"(?m)^p +ours +1 +3000\.000 +-19\.29\d%")  # 3.0 cm3 against the original's 3.717
        self.assertRegex(text, r"(?m)^p +ours +.*True$")  # same frame
        self.assertIn("6. ANDATA E RITORNO STEP: 3 file, 0 cambiano", text)
        self.assertRegex(text, r"(?m)^scale +\d+/\d+ +\d+/\d+ +\d+/\d+ ")  # a battery test per variant

    def test_a_report_that_cannot_be_read_is_exit_2(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "r.json")
            with open(path, "w") as f:
                f.write("{")
            err = io.StringIO()
            with contextlib.redirect_stderr(err):
                self.assertEqual(fs.main([path]), 2)
            self.assertIn("cannot read", err.getvalue())

    def test_pairing_by_place_leaves_out_a_face_that_has_no_twin(self):
        row = lambda i, size, kind, x: [i, size, 0, kind, 10.0, x, 0.0, 0.0]
        ours = [row(0, 1, "piano", 0.0), row(1, 1, "piano", 5.0), row(2, 1, "piano", 9.9999)]
        original = [row(0, 1, "cilindro", 0.0), row(1, 1, "piano", 9.9999), row(2, 1, "piano", 100.0)]
        pairs = fs.match_faces(ours, original, 1e-3)
        self.assertEqual([(a[0], b[0]) for a, b in pairs], [(0, 0), (2, 1)])  # the middle face has no twin within 1e-3 of the size (100 mm)


class KitConfigTests(unittest.TestCase):
    """`kit_targets.py config`: the config.json of a kit for the probe 1.4, read back by the probe's own validation."""

    def make_kit(self, d):
        for name, size in (("e-a__original.step", 40), ("e-a__ours.step", 30), ("e-a__nurbs.step", 35), ("e-b__original.step", 400), ("e-b__ours.step", 300), ("e-c__ours.step", 5000), ("lone.step", 5)):
            with open(os.path.join(d, name), "wb") as f:
                f.write(b"x" * size)
        os.makedirs(os.path.join(d, "targets"))
        for name in ("e-a__ours", "e-b__ours"):
            with open(os.path.join(d, "targets", name + ".json"), "w") as f:
                f.write("{}")
        with open(os.path.join(d, "config.json"), "w", encoding="utf-8") as f:
            json.dump({"chamfer_mm": [0.2], "fillet_mm": [1], "pull_mm": [], "min_edge_mm": 3, "files": {"e-b__ours": {"slow_s": 30}}}, f)

    def build(self, d, profile, **extra):
        args = [d, "--profile", profile] + [x for k, v in extra.items() for x in ("--" + k, str(v))]
        with mock.patch.object(sys, "argv", ["kit_targets.py", "config"] + args), contextlib.redirect_stdout(io.StringIO()):
            kt.main()
        return L.load_config(os.path.join(extra.get("out", d), "config.json"))

    def test_survey_all_and_full_are_written_in_the_kit_and_the_probe_reads_them_without_a_warning(self):
        with tempfile.TemporaryDirectory() as d:
            self.make_kit(d)
            config, warnings_ = self.build(d, "survey-all")
            self.assertEqual(warnings_, [])
            self.assertEqual((config["survey"], config["battery"], config["pull_mm"], config["edges_per_class"]), (list(L.SURVEY_CHECKS), [], [], 0))
            self.assertEqual((config["min_edge_mm"], config["chamfer_mm"]), (3, []))  # the kit's own settings stay where the profile says nothing; survey-all has no operation
            self.assertEqual(config["files"]["e-a__ours"], {"pair": "e-a__original.step"})
            self.assertEqual(config["files"]["e-a__nurbs"], {"pair": "e-a__original.step"})  # every variant pairs with the original
            self.assertEqual(config["files"]["e-b__ours"], {"slow_s": 30, "pair": "e-b__original.step"})  # an entry that the kit had is kept
            self.assertEqual(set(config["files"]), {"e-a__ours", "e-a__nurbs", "e-b__ours"})  # no original, no twin (e-c has none), no lone file
            config, warnings_ = self.build(d, "full")  # over the config.json that the first call wrote
            self.assertEqual((warnings_, config["battery"], config["battery_targets_big"], config["chamfer_mm"]), ([], list(L.BATTERY), 2, []))
            self.assertEqual((config["pull_mm"], config["targets_only"], config["edges_per_class"], config["faces_per_class"]), ([0.1, -0.1, 1, -1], False, 0, 4))  # offsets of 0.1 and 1 mm; faces at random for the battery  # the survey-all of the first call is the config that this one starts from

    def test_smoke_copies_the_smallest_parts_with_their_targets_and_turns_everything_on(self):
        with tempfile.TemporaryDirectory() as d, tempfile.TemporaryDirectory() as parent:
            self.make_kit(d)
            out = os.path.join(parent, "smoke")
            config, warnings_ = self.build(d, "smoke", out=out, parts=2)
            self.assertEqual(warnings_, [])
            self.assertEqual(sorted(f for f in os.listdir(out) if f.endswith(".step")), ["e-a__nurbs.step", "e-a__original.step", "e-a__ours.step", "lone.step"])  # lone (5 bytes) and e-a (105): e-b and e-c are bigger
            self.assertEqual(os.listdir(os.path.join(out, "targets")), ["e-a__ours.json"])
            self.assertEqual((config["survey"], config["battery"]), (list(L.SURVEY_CHECKS), list(L.BATTERY)))
            self.assertEqual((config["files"]["e-a__ours"], config["files"]["e-a__nurbs"]), ({"pair": "e-a__original.step"}, {"pair": "e-a__original.step"}))
            with self.assertRaises(SystemExit):  # a folder that has files is never written over
                self.build(d, "smoke", out=out)
            with self.assertRaises(SystemExit):
                self.build(d, "full", out=out)  # --out is for smoke
            with self.assertRaises(SystemExit):
                self.build(d, "smoke")  # and smoke needs it


if __name__ == "__main__":
    unittest.main()
