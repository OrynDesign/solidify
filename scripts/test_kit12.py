#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of the join of the rounds of Fusion by position (kit10/join_rounds.py, read by an10.py with `--round`), of the shell table of an10 and of the short kit 12 (kit12/build_kit12.py),
on small reports and kits made here. They need no Fusion and no build server.

    python3 -m unittest discover -s scripts -p test_kit12.py     (from the repository root)
"""
import contextlib
import io
import json
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [os.path.join(HERE, "kit10"), os.path.join(HERE, "kit12")]
import an10  # noqa: E402
import build_chains as bc  # noqa: E402
import build_kit12 as b12  # noqa: E402
import join_rounds as jr  # noqa: E402
import kit_targets as kt  # noqa: E402
import ladder  # noqa: E402

OP = "chamfer0.2"


def kit(tmp, name, places, original=True):
    """A `targets/` folder of a kit and the report of its round: places = [(part, id, label, mid, ours outcome, original outcome, our kind)]. A kit with `original` writes `NAME__original.json` with
    the position of the original's edge (the kits 9 and 11); one without writes it as `orig_mid_mm` of `NAME__ours.json` (the kit 12). The report has `ours` and, with `original`, the original."""
    folder = os.path.join(tmp, name, "targets")
    os.makedirs(folder)
    models = []
    for part in sorted({p[0] for p in places}):
        mine = [p for p in places if p[0] == part]
        for side in ("ours", "original") if original else ("ours",):
            targets = [{"places": [i], "mid_mm": list(mid), "why": "%s @%s: nostro %s, originale arc" % (label, i, kind), **({"orig_mid_mm": list(mid)} if side == "ours" else {})} for _, i, label, mid, _, _, kind in mine]
            with open(os.path.join(folder, "%s__%s.json" % (part, side)), "w", encoding="utf-8") as f:
                json.dump({"edges": targets}, f)
            sample = [{"target": {"found": True, "why": t["why"]}, "tests": {OP: outcome(o if side == "ours" else g)}, "mid_mm": list(t["mid_mm"])} for t, (_, _, _, _, o, g, _) in zip(targets, mine)]
            models.append({"file": "%s__%s.step" % (part, side), "sample": {"edges": sample}})
    return {"finished": name, "status": "completo", "models": models}, folder


def outcome(o):
    return {"skipped": "x"} if o == "skipped" else {"ok": o == "ok", "hang": o == "hang"}


def rounds(*kits):
    return [(n, r, [f]) for n, (r, f) in kits]


class Join(unittest.TestCase):
    def test_a_place_is_found_again_by_the_position_of_the_original_whatever_its_id_and_label(self):
        with tempfile.TemporaryDirectory() as tmp:
            a = kit(tmp, "a", [("e-p", "E1", "c-chain", (1.0, 2.0, 3.0), "fail", "ok", "line"), ("e-p", "E2", "c-chain", (9.0, 9.0, 9.0), "ok", "ok", "arc")])
            b = kit(tmp, "b", [("a-p", "E7", "d-spline", (1.0, 2.0, 3.0), "ok", "ok", "bspline")])  # the same edge of the CAD: another group, id and label (ours made it one B-spline)
            text = jr.section(rounds(("r1", a), ("r2", b)))
        self.assertIn("1 places in all the rounds of 2 in some", text)  # E2 has no place in r2
        self.assertIn("r1 -> r2: FAILED -> WORKED 1", text)
        self.assertRegex(text, r"bspline\s+1\s+0\s+1")  # by the type of our edge in the last round: the place, then ours ok in r1 and r2

    def test_two_places_of_a_part_are_one_if_less_than_the_limit_apart_and_never_one_if_in_the_same_round(self):
        with tempfile.TemporaryDirectory() as tmp:
            near = (1.0 + 0.9 * jr.SAME, 0.0, 0.0)
            far = (1.0 + 3 * jr.SAME, 0.0, 0.0)
            a = kit(tmp, "a", [("p", "E1", "c-chain", (1.0, 0.0, 0.0), "ok", "ok", "line"), ("p", "E2", "c-chain", near, "fail", "ok", "line")])
            b = kit(tmp, "b", [("p", "E1", "c-chain", near, "ok", "ok", "line")])
            c = kit(tmp, "c", [("p", "E1", "c-chain", far, "ok", "ok", "line")])
            merged = jr.merge([(n, jr.load(r, [f])) for n, (r, f) in (("a", a), ("b", b))])
            self.assertEqual([sorted(p["rounds"]) for p in merged], [["a"], ["a", "b"]])  # the two of a are two places though near: the one of b joins the nearest
            self.assertEqual(len(jr.merge([(n, jr.load(r, [f])) for n, (r, f) in (("a", a), ("c", c))])), 3)

    def test_the_transitions_and_a_test_left_out_is_not_a_failure(self):
        with tempfile.TemporaryDirectory() as tmp:
            at = [("p", "E%d" % n, "c-chain", (float(n), 0.0, 0.0), o, "ok", "line") for n, o in enumerate(("fail", "ok", "ok", "fail", "skipped", "hang"), 1)]
            bt = [("p", "E%d" % n, "c-chain", (float(n), 0.0, 0.0), o, "ok", "line") for n, o in enumerate(("ok", "fail", "ok", "fail", "ok", "ok"), 1)]
            text = jr.section(rounds(("r1", kit(tmp, "a", at)), ("r2", kit(tmp, "b", bt))))
        self.assertRegex(text, r"r1\s+ok 2  failed 2  hang 1  left out 1")
        self.assertIn("r1 -> r2: FAILED -> WORKED 2, WORKED -> FAILED 1, failed 1, left out 1, worked 1", text)  # the hang of r1 that works in r2 is a failure that works; the skipped one is left out

    def test_only_the_places_where_the_original_works_count_and_a_round_without_originals_takes_the_control(self):
        with tempfile.TemporaryDirectory() as tmp:
            full = kit(tmp, "full", [("p", "E1", "c-chain", (1.0, 0.0, 0.0), "fail", "ok", "line"), ("p", "E2", "c-chain", (2.0, 0.0, 0.0), "fail", "fail", "line"), ("p", "E3", "c-chain", (3.0, 0.0, 0.0), "ok", "ok", "line")])
            ours_only = kit(tmp, "ours", [("p", "E1", "c-chain", (1.0, 0.0, 0.0), "ok", None, "line"), ("p", "E2", "c-chain", (2.0, 0.0, 0.0), "ok", None, "line"), ("p", "E3", "c-chain", (3.0, 0.0, 0.0), "ok", None, "line")], original=False)
            text = jr.section(rounds(("full", full), ("now", ours_only)), control="full")
        self.assertIn("2 places where the original works", text)  # E2: the original fails in the control
        self.assertIn("full -> now: FAILED -> WORKED 1, worked 1", text)
        self.assertIn("control: the original gives the same outcome in 0 of 0 places", text)  # `now` has no original of its own: nothing to compare

    def test_the_control_is_checked_where_two_rounds_have_the_original(self):
        with tempfile.TemporaryDirectory() as tmp:
            a = kit(tmp, "a", [("p", "E1", "c-chain", (1.0, 0.0, 0.0), "ok", "ok", "line"), ("p", "E2", "c-chain", (2.0, 0.0, 0.0), "ok", "ok", "line")])
            b = kit(tmp, "b", [("p", "E1", "c-chain", (1.0, 0.0, 0.0), "ok", "ok", "line"), ("p", "E2", "c-chain", (2.0, 0.0, 0.0), "ok", "fail", "line")])  # the same file, the same place, another answer
            text = jr.section(rounds(("r1", a), ("r2", b)), control="r1")
        self.assertIn("control: the original gives the same outcome in 1 of 2 places", text)

    def test_the_label_decides_in_any_round_and_all_takes_every_place(self):
        with tempfile.TemporaryDirectory() as tmp:
            a = kit(tmp, "a", [("p", "E1", "d-spline", (1.0, 0.0, 0.0), "fail", "ok", "bspline")])
            b = kit(tmp, "b", [("p", "E5", "d-spline", (1.0, 0.0, 0.0), "ok", "ok", "bspline")])
            self.assertIn("0 places in all the rounds", jr.section(rounds(("r1", a), ("r2", b))))
            self.assertIn("1 places in all the rounds", jr.section(rounds(("r1", a), ("r2", b)), stratum="all"))

    def test_the_kit_10_takes_the_positions_of_the_kit_whose_ids_it_keeps(self):
        with tempfile.TemporaryDirectory() as tmp:
            k9 = kit(tmp, "k9", [("p", "E1", "c-chain", (1.0, 0.0, 0.0), "fail", "ok", "line")])
            k10, _ = kit(tmp, "k10", [("p", "E1", "c-chain", (5.0, 5.0, 5.0), "ok", None, "line")], original=False)  # its own targets say the place is elsewhere in ours: the positions are the kit 9's
            for name in os.listdir(os.path.join(tmp, "k10", "targets")):  # a kit 10 has no position of its own
                path = os.path.join(tmp, "k10", "targets", name)
                with open(path, encoding="utf-8") as f:
                    d = json.load(f)
                for t in d["edges"]:
                    t.pop("orig_mid_mm")
                with open(path, "w", encoding="utf-8") as f:
                    json.dump(d, f)
            text = jr.section([("r9", k9[0], [k9[1]]), ("r10", k10, [os.path.join(tmp, "k10", "targets"), k9[1]])])
        self.assertIn("r9 -> r10: FAILED -> WORKED 1", text)


class AnalyserReadsTheJoin(unittest.TestCase):
    def run_an(self, report, *argv):
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "now.json")
            with open(path, "w", encoding="utf-8") as f:
                json.dump(report, f)
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                code = an10.main([path] + list(argv))
        return code, out.getvalue()

    def test_round_adds_the_join_with_this_report_as_the_last_round(self):
        with tempfile.TemporaryDirectory() as tmp:
            old = kit(tmp, "old", [("p", "E1", "c-chain", (1.0, 0.0, 0.0), "fail", "ok", "line")])
            now = kit(tmp, "now", [("p", "E4", "c-chain", (1.0, 0.0, 0.0), "ok", None, "line")], original=False)
            with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False, dir=tmp) as f:
                json.dump(old[0], f)
            code, text = self.run_an(now[0], "--targets", now[1], "--round", "old=%s:%s" % (f.name, old[1]), "--control", "old")
        self.assertEqual(code, 0)
        self.assertIn("old -> now: FAILED -> WORKED 1", text)

    def test_round_without_the_targets_of_this_report_is_refused(self):
        with self.assertRaises(SystemExit):
            with contextlib.redirect_stderr(io.StringIO()):
                self.run_an({"models": []}, "--round", "a=b.json:c")


def faces(places):
    """{(part, variant): {"faces": {id: {"ops": {...}}}}}, the shape of `fusion_pairs.places`: places = [(part, variant, id, shell outcome)]."""
    out = {}
    for part, variant, i, o in places:
        out.setdefault((part, variant), {"faces": {}})["faces"][i] = {"stratum": "S", "ops": {"shell0.5": o}}
    return out


class Shell(unittest.TestCase):
    def test_the_shell_is_ours_ok_of_tried_and_the_pairs_where_only_ours_fails(self):
        text = an10.shell(faces([("p", "ours", "F1", "fail"), ("p", "ours", "F2", "ok"), ("p", "ours", "F3", "fail"), ("p", "ours", "F4", "skipped"), ("p", "ours", "F5", "ok"),
                                 ("p", "original", "F1", "ok"), ("p", "original", "F2", "ok"), ("p", "original", "F3", "fail"), ("p", "original", "F4", "ok"),
                                 ("q", "ours", "F1", "fail")]))  # q has no original: tried, no pair
        self.assertRegex(text, r"shell0.5\s+p\s+2/4\s+3\s+1\s+1\s+0\s+1")  # F1 ONLY, F2 both ok, F3 both failed (F4 skipped, F5 has no original)
        self.assertRegex(text, r"shell0.5\s+q\s+0/1\s+0")
        self.assertRegex(text, r"ALL\s+2/5\s+3")
        self.assertIn("ONLY 1/3", text)

    def test_a_report_without_the_shell_has_no_table(self):
        self.assertEqual(an10.shell({("p", "ours"): {"faces": {"F1": {"ops": {"pull+0.1": "ok"}}}}}), "")


def entry(orig, mid, stratum):
    return {"orig": orig, "stratum": stratum, "original": {"mid": mid, "kind": "arc", "length": 5.0}, "ours": {"mid": mid, "kind": "line", "length": 1.0}, "pieces": 1, "chain_mm": 5.0, "sides": ["cylinder", "plane"], "blend": False}


class Places(unittest.TestCase):
    def test_an_edge_of_the_original_that_is_a_place_for_another_reason_is_a_new_place_whatever_ours_has_made_of_it(self):
        prior = {"E3": [1.0, 2.0, 3.0]}
        entries = [entry(0, [1.0, 2.0, 3.0], "d-spline"), entry(1, [4.0, 0.0, 0.0], "a-line"), entry(2, [5.0, 0.0, 0.0], "b-arc"), entry(3, [6.0, 0.0, 0.0], "c-chain")]
        found, lost = bc.pick_places(entries, prior, top=9, known=[[4.0, 0.0, 0.0]])
        self.assertEqual([(i, e["stratum"], e["ours_stratum"]) for i, e in found], [("E3", "c-chain", "d-spline"), ("E10", "c-chain", "a-line"), ("E11", "c-chain", "c-chain")])  # b-arc is no place
        self.assertEqual(lost, [])

    def test_a_place_without_the_original_outcome_in_the_control_round_is_left_out(self):
        control = {("p", (1.0, 0.0, 0.0)): {"ours": {}, "original": {}}, ("p", (2.0, 0.0, 0.0)): {"ours": {}}, ("q", (3.0, 0.0, 0.0)): {"original": {}}}
        places = [("E1", entry(0, [1.0, 0.0, 0.0], "c-chain")), ("E2", entry(1, [2.0, 0.0, 0.0], "c-chain")), ("E3", entry(2, [3.0, 0.0, 0.0], "c-chain"))]
        self.assertEqual([i for i, _ in b12.controlled(places, "p", control)], ["E1"])  # E2: only ours there; E3: the original's outcome is of another part

    def test_the_config_is_valid_for_the_probe_surveys_the_chains_everywhere_and_asks_for_the_shell_only(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "config.json")
            with open(path, "w", encoding="utf-8") as f:
                json.dump(b12.make_config(["a__ours", "b__ours"]), f)
            config, warnings = b12.pl.load_config(path)
        self.assertEqual(warnings, [])
        self.assertEqual((config["battery"], config["battery_targets"], config["battery_v2"], config["pull_mm"], config["targets_only"]), (["shell"], 8, True, [], True))
        self.assertIn("chains", b12.pl.config_for_file(config, "b__ours.step")["survey"])


class FromTheOriginal(unittest.TestCase):
    def test_the_chain_edges_are_the_curved_edges_of_a_tangent_chain_and_a_straight_side_has_none(self):
        for spec, count in ((("exact", "convex", 0), 2), (("arcs", "convex", 0), 6), (("lines", "convex", 0), 0)):
            with self.subTest(spec=spec), tempfile.TemporaryDirectory() as tmp:
                stem = ladder.write(tmp, *spec)
                self.assertEqual(len(kt.chain_edges("%s/%s__ours.step" % (tmp, stem))), count)  # the arc of the top and of the bottom of the corner (a line of the chain has two planes)
                self.assertEqual(kt.chain_edges("%s/%s__ours.step" % (tmp, stem), 1e6), [])  # none is a million mm long

    def test_the_faces_of_the_shell_are_the_planes_of_the_first_faces_of_the_baseline_found_at_their_point(self):
        import fusion_classes as fcl
        with tempfile.TemporaryDirectory() as tmp:
            stem = ladder.write(tmp, "exact", "convex", 0)
            step = fcl.Step.read("%s/%s__ours.step" % (tmp, stem))
            planes = [i for i in range(len(step.faces)) if step.kind(i) == "plane"]
            cyl = next(i for i in range(len(step.faces)) if step.kind(i) == "cylinder")
            face = lambda i, kind, why: {"point_mm": list(step.inside(i)), "kind": kind, "area_mm2": 1.0, "why": why}  # noqa: E731
            faces = [face(planes[0], "plane", "Xb @F1: x"), face(planes[1], "plane", "bs-nurbs @F2: a face of a variant"), face(cyl, "cylinder", "S @F3: x"), face(planes[2], "plane", "S @F4: x")]
            os.makedirs(tmp + "/base/targets")
            with open(tmp + "/base/targets/n__ours.json", "w", encoding="utf-8") as f:
                json.dump({"faces": faces}, f)
            got = b12.shell_faces(step, tmp + "/base", "n", 5)
            self.assertEqual([t["why"] for t in got], ["Xb @F1: x", "S @F4: x"])  # not the face of a variant, not the cylinder; the id of the place stays in the why
            self.assertEqual(len(b12.shell_faces(step, tmp + "/base", "n", 1)), 1)


if __name__ == "__main__":
    unittest.main()
