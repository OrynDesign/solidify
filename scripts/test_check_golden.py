#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests for scripts/check_golden.py, with a fake `solidify` and a fake `verify_step.py` (small Python scripts) so
that neither a build nor OpenCASCADE is needed (the class `SharedReading` runs the real checks on a block, through `check_step.py`
and alone, and skips without OpenCASCADE). Run: python -m unittest scripts/test_check_golden.py (3.6 or later)."""
import json
import os
import shutil
import stat
import struct
import subprocess
import sys
import tempfile
import threading
import types
import unittest
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check_golden as cg  # noqa: E402

FAKE_SOLIDIFY = r'''#!/usr/bin/env python3
import json, sys
import os, time
args = sys.argv[1:]
step = args[args.index("-o") + 1]
name = os.path.basename(args[1])
if name in os.environ.get("FAKE_REFUSE", "").split(","):
    print("error: not a closed solid\n  - open edges")
    sys.exit(1)
if name in os.environ.get("FAKE_HANG", "").split(","):
    time.sleep(60)
open(step, "w").write("DATA;\n#20=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(0.002),#17,'d','d');\n")
if "--report" not in args:  # --nurbs: no report, the numbers are in what is printed
    if name in os.environ.get("FAKE_GARBAGE", "").split(","):
        print("something else")
        sys.exit(0)
    print("Read x.stl: 100 triangles, closed solid")
    print("Wrote r.step: 1 solid(s), 13 faces (3 planar, 1 B-spline), 40 edges, 20 vertices, 1.0 KB")
    print("Deviation: 1.0e-4 mm at most, 1.0e-5 mm on average (distance from the vertices of the STL to the result).")
    sys.exit(0)
report = args[args.index("--report") + 1]
kinds = {k: {"faces": 0, "triangles": 0} for k in ("plane", "cylinder", "cone", "torus", "sphere", "free-form", "leftover")}
kinds["plane"] = {"faces": 3, "triangles": 90}
kinds["leftover"] = {"faces": 10, "triangles": 10}
json.dump({"model": {"triangles": 100}, "totals": {"faces": 13, "kinds": kinds}, "deviation": {"max": 1e-4, "p99": 5e-5, "mean": 1e-5},
           "faces": [{"kind": "plane", "triangles": 88}, {"kind": "plane", "triangles": 2}, {"kind": "leftover", "triangles": 1}]},
          open(report, "w"))
'''

FAKE_VERIFY = r'''#!/usr/bin/env python3
import os, sys, time
if os.path.basename(sys.argv[1]) in os.environ.get("FAKE_VERIFY_HANG", "").split(","):
    time.sleep(60)
print("%s: 1 solid(s), 13 faces" % sys.argv[2])
failing = [f for f in os.environ.get("FAKE_VERIFY_FAIL", "").split(",") if f]
print("  [ok] valid shape: BRepCheck_Analyzer")
for f in failing:
    print("  [FAIL] %s: made to fail" % f)
sys.exit(1 if failing else 0)
'''


FAKE_FIDELITY = r'''#!/usr/bin/env python3
import json, os, sys
out = sys.argv[sys.argv.index("--json") + 1]
if os.environ.get("FAKE_FIDELITY_CRASH"):
    sys.exit(2)  # no file written
failing = [f for f in os.environ.get("FAKE_FIDELITY_FAIL", "").split(",") if f]
json.dump({"format": "solidify-fidelity", "version": 1, "verdict": "FAIL" if failing else "PASS", "failed": failing,
           "faces": [{"ratio": 0.4}, {"ratio": 25.0 if failing else 0.1}]}, open(out, "w"))
sys.exit(1 if failing else 0)
'''

FAKE_EXACTNESS = r'''#!/usr/bin/env python3
import json, os, sys
if os.environ.get("FAKE_EXACTNESS_CRASH"):
    sys.exit(2)  # no file written
off = float(os.environ.get("FAKE_EXACTNESS_OFF", "0.01"))
json.dump({"format": "solidify-exactness", "version": 1, "corners": 100, "off_share": off, "off_max": 3e-6, "joints": 12,
           "joints_over": 2 if off > 0.5 else 0, "joint_max": 0.3 if off > 0.5 else 1e-5, "tangent": 20,
           "tangent_over": 7 if off > 0.5 else 0}, open(sys.argv[sys.argv.index("--json") + 1], "w"))
'''


# a verifier that takes a while and says when it starts and ends and in which folder, for the tests of `--jobs`
FAKE_VERIFY_LOGGED = r'''#!/usr/bin/env python3
import os, sys, time
with open(os.environ["FAKE_LOG"], "a") as log:
    log.write("start %s %r %s\n" % (os.path.basename(sys.argv[1]), time.time(), os.path.dirname(sys.argv[2])))
time.sleep(0.4)
with open(os.environ["FAKE_LOG"], "a") as log:
    log.write("end %s %r %s\n" % (os.path.basename(sys.argv[1]), time.time(), os.path.dirname(sys.argv[2])))
print("%s: 1 solid(s), 13 faces" % sys.argv[2])
print("  [ok] valid shape: BRepCheck_Analyzer")
'''


def script(folder, name, text):
    path = os.path.join(folder, name)
    with open(path, "w") as f:
        f.write(text)
    os.chmod(path, os.stat(path).st_mode | stat.S_IEXEC)
    return path


class SharedReading(unittest.TestCase):
    """The four checks of a STEP file through the process that reads it once (`check_step.py`) and alone, on a block with a hole."""

    def setUp(self):
        try:
            from test_check_fidelity import part, write_step, write_stl
        except (ImportError, SyntaxError):  # no OpenCASCADE or numpy, or a Python older than the checks (3.8)
            self.skipTest("needs OpenCASCADE and numpy")
        self.dir = tempfile.mkdtemp(prefix="golden-shared-test-")
        self.addCleanup(shutil.rmtree, self.dir, True)
        self.stl, self.step = os.path.join(self.dir, "part.stl"), os.path.join(self.dir, "r.step")
        write_stl(part(), self.stl)
        write_step(part(), self.step)
        self.a = types.SimpleNamespace(python=sys.executable, timeout=None, no_fidelity=False, no_exactness=False,
                                       verify=os.path.join(HERE, "verify_step.py"), fidelity=os.path.join(HERE, "check_fidelity.py"),
                                       exactness=os.path.join(HERE, "check_exactness.py"))

    def checks(self, shared):
        return (cg.verify(self.a, self.stl, self.step, 1, 0, shared), cg.fidelity(self.a, self.stl, self.step, shared),
                cg.exactness(self.a, self.step, shared), cg.clean_edges(self.a, self.step, self.dir, "", shared))

    def test_the_four_checks_give_the_same_numbers_from_one_process_that_reads_the_file_once_and_alone(self):
        shared = cg.SharedRead(sys.executable, self.step)
        try:
            together = self.checks(shared)
            first = shared.process
            self.assertIsNone(first.poll())  # one process for the four, still there
            self.checks(shared)
            self.assertIs(shared.process, first)
        finally:
            shared.close()
        self.assertIsNone(shared.process)  # and gone with the model
        self.assertTrue(together[0]["verify_ok"] and together[1]["ok"] and together[2]["corners"] > 0 and together[3]["candidates"] > 0)
        self.assertEqual(together, self.checks(None))

    def test_the_rows_of_a_check_that_runs_out_of_time_or_of_a_file_that_cannot_be_read_are_the_rows_it_always_gave(self):
        for how in ("time", "file"):
            if how == "time":
                self.a.timeout = 0.01  # the checks are killed long before they have done anything
                step = self.step
            else:
                self.a.timeout = None
                with open(self.step, "rb") as f:
                    data = f.read()
                step = os.path.join(self.dir, "cut.step")
                with open(step, "wb") as f:
                    f.write(data[: len(data) // 3])  # the file stops in the middle of its entities
            self.step, kept = step, self.step
            shared = cg.SharedRead(sys.executable, step)
            try:
                together = self.checks(shared)
            finally:
                shared.close()
            self.assertEqual(together, self.checks(None), how)
            self.assertFalse(together[0]["verify_ok"], how)
            self.assertEqual(together[1]["ok"], False, how)
            if how == "time":
                self.assertEqual(together, ({"verify_ok": False, "valid_shape": False, "failed": ["timeout"], "summary": "", "checks": {}},
                                            {"ok": False, "failed": ["timeout"], "worst_ratio": None}, None, None))
            self.step = kept

    def test_a_check_that_is_not_ours_is_run_alone_and_a_process_that_is_gone_gives_the_checks_back(self):
        shared = cg.SharedRead(sys.executable, self.step)
        self.assertIsNone(shared.run([sys.executable, os.path.join(self.dir, "fake_verify.py"), self.stl, self.step], 5))
        self.assertIsNone(shared.process)  # not even started for it
        shared.run([sys.executable, self.a.verify, self.stl, self.step], 120)
        shared.process.kill()
        shared.process.wait()
        self.assertEqual(self.checks(shared), self.checks(None))  # the checks run alone, as before
        self.assertIs(shared.process, False)
        shared.close()


class SelectAndCompare(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="golden-test-")
        self.addCleanup(shutil.rmtree, self.dir, True)

    def test_only_takes_parts_of_names(self):
        items = [cg.Item(n, "/x/" + n, "dev", ()) for n in ("a/part-one", "b/part-two", "other")]
        names = lambda only: [i.name for i in cg.pick(items, only, "here")]  # noqa: E731
        self.assertEqual(names(None), ["a/part-one", "b/part-two", "other"])
        self.assertEqual(names("ONE, other"), ["a/part-one", "other"])
        with self.assertRaises(SystemExit):
            names("missing")

    def test_tags_tell_what_a_model_needs(self):
        tags = ("solids=3", "clean=circle", "nurbs", "voids=1")
        self.assertEqual((cg.tag_value(tags, "solids"), cg.tag_value(tags, "voids"), cg.tag_value(tags, "clean"), cg.tag_value(tags, "nurbs")),
                         ("3", "1", "circle", True))
        self.assertEqual((cg.tag_value((), "solids", 1), cg.tag_value(("solid",), "solids", 1)), (1, 1))

    def test_the_clean_edge_count_is_asked_for_by_a_tag(self):
        curved = {"faces": 4000, "cylinder": 0, "cone": 0, "torus": 1, "sphere": 0}
        flat = dict(curved, torus=0)
        a = types.SimpleNamespace(no_clean=False)
        kinds = lambda tags, entry, a=a: cg.clean_kinds(a, cg.Item("m", "/x", "dev", tags), entry)  # noqa: E731
        self.assertEqual((kinds((), curved), kinds(("clean",), flat), kinds(("clean",), curved)), (None, "", ""))  # no tag: no count
        self.assertEqual((kinds(("clean=circle",), curved), kinds(("clean=circle",), flat)), ("circle", None))  # circles only, and for a curved face
        self.assertIsNone(kinds(("clean",), curved, types.SimpleNamespace(no_clean=True)))

    def test_worse_by_the_rule_of_the_band(self):
        old = {"status": "ok", "faces": 100, "step_bytes": 1000, "deviation_max": 1e-3, "uncertainty": 1e-2, "diagonal": 100.0,
               "occ": {"verify_ok": True, "failed": []}}
        self.assertEqual(cg.worse(dict(old), old), [])
        self.assertEqual(cg.worse(dict(old, faces=10, step_bytes=1), old), [])  # fewer: as much as they like
        self.assertEqual(cg.worse(dict(old, faces=110, step_bytes=1100), old), [])  # up by 10%: inside the band
        found = cg.worse(dict(old, faces=111, step_bytes=1111, occ={"verify_ok": False, "failed": ["volume"]}), old)
        self.assertEqual(len(found), 3)
        self.assertTrue(found[0].startswith("faces 100 -> 111") and found[1].startswith("step_bytes") and found[-1] == "occ: volume")
        self.assertEqual(cg.worse(dict(old, deviation_max=2e-2, uncertainty=2e-2), old), [])  # larger, still under 3e-4 of 100: not judged
        self.assertTrue(cg.worse({"status": "refused", "reason": "open shell"}, old)[0].startswith("REFUSED"))
        self.assertEqual(cg.worse({"status": "refused"}, {"status": "refused"}), [])

    def test_the_ceiling_is_a_share_of_the_diagonal_and_a_failure_only_when_new(self):
        old = {"status": "ok", "faces": 100, "step_bytes": 1000, "deviation_max": 1e-3, "uncertainty": 1e-2, "diagonal": 100.0,
               "occ": {"verify_ok": True, "failed": []}}  # the ceiling of this model is 3e-2
        over = dict(old, uncertainty=3.1e-2, deviation_max=4e-2)
        found = cg.worse(over, old)
        self.assertEqual(len(found), 2)
        self.assertTrue(found[0].startswith("uncertainty 3.10e-02 is above 3e-04 of the diagonal (3.00e-02)") and found[1].startswith("deviation_max"))
        self.assertEqual(cg.worse(over, old, ceiling=False), [])  # `--nurbs`: reported, not judged
        self.assertEqual(cg.known(over, old), [])
        both = dict(old, uncertainty=5e-2)  # above the ceiling before as well: not new
        self.assertEqual(cg.worse(dict(both, uncertainty=9e-2), both), [])
        self.assertEqual(cg.known(dict(both, uncertainty=9e-2), both), ["uncertainty above the ceiling"])
        small = dict(old, diagonal=1.0)  # a part of 1 mm: the same numbers are far above 3e-4
        self.assertEqual(len(cg.worse(dict(small, uncertainty=1e-3), dict(small, uncertainty=1e-4))), 1)
        self.assertEqual(cg.worse(dict(old, diagonal=None, uncertainty=9.0), old), [])  # no diagonal (unreadable file): no ceiling

    def test_the_median_of_the_faces_is_judged_from_twenty_models_on(self):
        self.assertEqual(cg.median_verdict([]), (None, False))
        line, bad = cg.median_verdict([1.0] * 10 + [1.2] * 11)  # 21 models, the median is 1.2
        self.assertTrue(bad)
        self.assertIn("21 models: median 1.200", line)
        self.assertIn("11 rise by more than 5%", line)
        self.assertIn("WORSE", line)
        line, bad = cg.median_verdict([0.5] * 11 + [3.0] * 10)  # the mean is high, the median is below 1: right
        self.assertFalse(bad)
        self.assertIn("median 0.500", line)
        line, bad = cg.median_verdict([1.5] * 19)  # 19 models: printed, not judged
        self.assertFalse(bad)
        self.assertNotIn("WORSE", line)
        old = {"a": {"status": "ok", "faces": 10}, "b": {"status": "ok", "faces": 0}, "c": {"status": "refused"}}
        rows = [{"model": "a", "status": "ok", "faces": 15}, {"model": "b", "status": "ok", "faces": 5}, {"model": "c", "status": "ok", "faces": 5},
                {"model": "d", "status": "ok", "faces": 5}]
        self.assertEqual(cg.faces_ratios(rows, old), [1.5])  # only the models that were measured in both runs

    def test_the_diagonal_of_a_model_from_a_binary_or_an_ascii_stl(self):
        binary, text, garbage = (os.path.join(self.dir, n) for n in ("b.stl", "t.stl", "g.stl"))
        with open(binary, "wb") as f:
            f.write(b"x".ljust(80, b" ") + struct.pack("<I", 1) + struct.pack("<12fH", 0, 0, 1, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0))
        with open(text, "w") as f:
            f.write("solid x\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 3 0 0\nvertex 0 4 0\nendloop\nendfacet\nendsolid x\n")
        with open(garbage, "wb") as f:
            f.write(b"model 11")
        self.assertAlmostEqual(cg.model_diagonal(binary), 5.0)
        self.assertAlmostEqual(cg.model_diagonal(text), 5.0)
        self.assertIsNone(cg.model_diagonal(garbage))
        self.assertIsNone(cg.model_diagonal(os.path.join(self.dir, "missing.stl")))

    def test_three_mf_is_moved_by_its_transforms(self):
        model = ('<model><resources><object id="1"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/>'
                 '<vertex x="0" y="1" z="0"/></vertices><triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object>'
                 '<object id="2"><components><component objectid="1" transform="1 0 0 0 1 0 0 0 1 1 0 0"/></components></object>'
                 '</resources><build><item objectid="2" transform="1 0 0 0 1 0 0 0 1 10 20 30"/></build></model>')
        path, stl = os.path.join(self.dir, "m.3mf"), os.path.join(self.dir, "m.stl")
        with zipfile.ZipFile(path, "w") as z:
            z.writestr("3D/3dmodel.model", model)
        cg.three_mf_to_stl(path, stl)
        with open(stl, "rb") as f:
            data = f.read()
        self.assertEqual(struct.unpack("<I", data[80:84])[0], 1)
        self.assertEqual(struct.unpack("<12f", data[84:132])[3:6], (11.0, 20.0, 30.0))  # the first vertex

    def run_gate(self, *args, **env):
        args = list(args) if "--fidelity" in args else ["--no-fidelity"] + list(args)  # the fake files are no STEP: only the tests of fidelity run it
        args = args if "--exactness" in args else ["--no-exactness"] + args  # ...and of exactness
        p = subprocess.run([sys.executable, os.path.join(HERE, "check_golden.py")] + args, stdout=subprocess.PIPE,
                           stderr=subprocess.STDOUT, universal_newlines=True, env=dict(os.environ, **env))
        return p.returncode, p.stdout

    def test_run_then_compare_with_itself_and_with_a_better_file(self):
        solidify = script(self.dir, "solidify", FAKE_SOLIDIFY)
        verify = script(self.dir, "verify_step.py", FAKE_VERIFY)
        model = os.path.join(self.dir, "part.stl")
        open(model, "wb").close()
        base = os.path.join(self.dir, "base.json")
        common = ["--bin", solidify, "--verify", verify, "--no-clean", model]
        code, out = self.run_gate("--out", base, *common)
        self.assertEqual(code, 0, out)
        with open(base) as f:
            entry = json.load(f)["models"][0]
        self.assertEqual((entry["faces"], entry["loose_pct"], entry["recognised_pct"], entry["uncertainty"], entry["occ"]["verify_ok"]),
                         (13, 10.0, 88.0, 0.002, True))
        self.assertEqual(entry["occ"]["checks"], {"valid shape": "ok: BRepCheck_Analyzer"})  # the line of each check is kept
        code, out = self.run_gate("--out", os.path.join(self.dir, "now.json"), "--compare", base, *common)
        self.assertEqual(code, 0, out)
        self.assertIn("ok    part.stl", out)
        with open(base) as f:
            data = json.load(f)
        data["models"][0]["faces"] = 12  # the earlier run had fewer faces, by 8%: inside the band
        with open(base, "w") as f:
            json.dump(data, f)
        code, out = self.run_gate("--out", os.path.join(self.dir, "now.json"), "--compare", base, *common)
        self.assertEqual(code, 0, out)
        self.assertIn("faces now over faces before, 1 models: median 1.083", out)
        data["models"][0]["faces"] = 11  # 13 over 11 is 18% up: worse
        with open(base, "w") as f:
            json.dump(data, f)
        code, out = self.run_gate("--out", os.path.join(self.dir, "now.json"), "--compare", base, *common)
        self.assertEqual(code, 1)
        self.assertIn("WORSE part.stl: faces 11 -> 13 (more than 10% up)", out)

    def test_the_ceiling_in_a_run_and_not_in_the_nurbs_mode(self):
        solidify = script(self.dir, "solidify", FAKE_SOLIDIFY)
        verify = script(self.dir, "verify_step.py", FAKE_VERIFY)
        model = os.path.join(self.dir, "part.stl")
        with open(model, "wb") as f:  # a diagonal of 5: the ceiling is 1.5e-3, the fake declares 2e-3
            f.write(b"x".ljust(80, b" ") + struct.pack("<I", 1) + struct.pack("<12fH", 0, 0, 1, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0))
        base = os.path.join(self.dir, "base.json")
        common = ["--bin", solidify, "--verify", verify, "--no-clean", model]
        self.assertEqual(self.run_gate("--out", base, *common)[0], 0)
        with open(base) as f:
            data = json.load(f)
        self.assertAlmostEqual(data["models"][0]["diagonal"], 5.0)
        code, out = self.run_gate("--out", os.path.join(self.dir, "now.json"), "--compare", base, *common)
        self.assertEqual(code, 0, out)  # above the ceiling in the baseline too: known
        self.assertIn("known part.stl: uncertainty above the ceiling", out)
        data["models"][0]["uncertainty"] = 1e-3  # under it before, over it now: worse
        with open(base, "w") as f:
            json.dump(data, f)
        code, out = self.run_gate("--out", os.path.join(self.dir, "now.json"), "--compare", base, *common)
        self.assertEqual(code, 1, out)
        self.assertIn("WORSE part.stl: uncertainty 2.00e-03 is above 3e-04 of the diagonal (1.50e-03)", out)

    def test_fidelity_is_one_check_more_in_the_default_mode_and_information_with_nurbs(self):
        solidify = script(self.dir, "solidify", FAKE_SOLIDIFY)
        verify = script(self.dir, "verify_step.py", FAKE_VERIFY)
        fidelity = script(self.dir, "check_fidelity.py", FAKE_FIDELITY)
        model = os.path.join(self.dir, "part.stl")
        open(model, "wb").close()
        clean, bad, now = (os.path.join(self.dir, n) for n in ("clean.json", "bad.json", "now.json"))
        common = ["--bin", solidify, "--verify", verify, "--fidelity", fidelity, "--no-clean", model]
        self.assertEqual(self.run_gate("--out", clean, *common)[0], 0)
        with open(clean) as f:
            self.assertEqual(json.load(f)["models"][0]["fidelity"], {"ok": True, "failed": [], "worst_ratio": 0.4})
        code, out = self.run_gate("--out", now, "--compare", clean, *common, FAKE_FIDELITY_FAIL="surface")
        self.assertEqual(code, 1, out)  # a new failure of the default mode is worse
        self.assertIn("WORSE part.stl: occ: fidelity", out)
        self.assertEqual(self.run_gate("--out", bad, *common, FAKE_FIDELITY_FAIL="surface")[0], 0)
        code, out = self.run_gate("--out", now, "--compare", bad, *common, FAKE_FIDELITY_FAIL="surface")
        self.assertEqual(code, 0, out)  # failed in the baseline already: known
        self.assertIn("known part.stl: occ fidelity", out)
        # --nurbs: what it finds is in the file and the table, and decides nothing
        nclean, nbad = os.path.join(self.dir, "nclean.json"), os.path.join(self.dir, "nbad.json")
        ncommon = ["--nurbs"] + common
        self.assertEqual(self.run_gate("--out", nclean, *ncommon)[0], 0)
        code, out = self.run_gate("--out", nbad, "--compare", nclean, *ncommon, FAKE_FIDELITY_FAIL="surface")
        self.assertEqual(code, 0, out)
        self.assertIn("fidelity, information: worst ratio 25.0", out)
        with open(nbad) as f:
            self.assertEqual(json.load(f)["models"][0]["fidelity"]["ok"], False)
        code, out = self.run_gate("--out", now, "--compare", nclean, *ncommon, FAKE_FIDELITY_CRASH="1")  # it did not run: said, not a crash
        self.assertEqual(code, 0, out)
        self.assertIn("fidelity, information: not run", out)
        code, out = self.run_gate("--out", now, "--compare", clean, *common, FAKE_FIDELITY_CRASH="1")  # and in the default mode it is a failure
        self.assertEqual(code, 1, out)
        self.assertIn("WORSE part.stl: occ: fidelity", out)

    def test_exactness_is_information_in_the_row_and_the_table_and_never_makes_a_run_worse(self):
        solidify = script(self.dir, "solidify", FAKE_SOLIDIFY)
        verify = script(self.dir, "verify_step.py", FAKE_VERIFY)
        exactness = script(self.dir, "check_exactness.py", FAKE_EXACTNESS)
        model = os.path.join(self.dir, "part.stl")
        open(model, "wb").close()
        clean, bad, now = (os.path.join(self.dir, n) for n in ("clean.json", "bad.json", "now.json"))
        common = ["--bin", solidify, "--verify", verify, "--exactness", exactness, "--no-clean", model]
        code, out = self.run_gate("--out", clean, *common)
        self.assertEqual(code, 0, out)
        self.assertIn("off%/joint", out)
        self.assertIn("1.0/1e-05/0", out)  # 1% of the corners off, the largest joint 1e-5 degrees, no tangent faces apart
        with open(clean) as f:
            row = json.load(f)["models"][0]
        self.assertEqual((row["exactness"]["off_share"], row["exactness"]["joints_over"]), (0.01, 0))
        # a file that is far less exact than the baseline is no worse: it is information
        self.assertEqual(self.run_gate("--out", bad, *common, FAKE_EXACTNESS_OFF="0.9")[0], 0)
        code, out = self.run_gate("--out", now, "--compare", clean, *common, FAKE_EXACTNESS_OFF="0.9")
        self.assertEqual(code, 0, out)
        self.assertNotIn("WORSE", out)
        self.assertIn("90.0/3e-01/7", out)
        # a run that did not measure it, or whose script crashed, has none, and is no worse for that
        code, out = self.run_gate("--out", now, "--compare", clean, *common, FAKE_EXACTNESS_CRASH="1")
        self.assertEqual(code, 0, out)
        with open(now) as f:
            self.assertIsNone(json.load(f)["models"][0]["exactness"])
        code, out = self.run_gate("--out", now, "--compare", clean, "--bin", solidify, "--verify", verify, "--no-clean", model)
        self.assertEqual(code, 0, out)
        with open(now) as f:
            self.assertIsNone(json.load(f)["models"][0]["exactness"])

    def test_a_bounding_box_failure_of_nurbs_is_excused_only_where_fidelity_passes_the_faces(self):
        solidify = script(self.dir, "solidify", FAKE_SOLIDIFY)
        verify = script(self.dir, "verify_step.py", FAKE_VERIFY)
        fidelity = script(self.dir, "check_fidelity.py", FAKE_FIDELITY)
        model = os.path.join(self.dir, "part.stl")
        open(model, "wb").close()
        base, now = os.path.join(self.dir, "nurbs.json"), os.path.join(self.dir, "now.json")
        common = ["--nurbs", "--bin", solidify, "--verify", verify, "--fidelity", fidelity, "--no-clean", model]
        self.assertEqual(self.run_gate("--out", base, *common)[0], 0)
        code, out = self.run_gate("--out", now, "--compare", base, *common, FAKE_VERIFY_FAIL="bounding box")
        self.assertEqual(code, 0, out)  # only the box, and the faces pass: ok, with a note
        self.assertIn("PASS (box by fidelity)", out)
        code, out = self.run_gate("--out", now, "--compare", base, *common, FAKE_VERIFY_FAIL="bounding box", FAKE_FIDELITY_FAIL="surface")
        self.assertEqual(code, 1, out)  # a face that wanders inside gets no excuse
        self.assertIn("WORSE part.stl: occ: bounding box", out)
        code, out = self.run_gate("--out", now, "--compare", base, *common, FAKE_VERIFY_FAIL="bounding box,volume")
        self.assertEqual(code, 1, out)  # nor does a failure that is more than the box
        self.assertIn("occ: bounding box, volume", out)

    def test_nurbs_mode_reads_the_output_and_marks_known_failures(self):
        solidify = script(self.dir, "solidify", FAKE_SOLIDIFY)
        verify = script(self.dir, "verify_step.py", FAKE_VERIFY)
        model = os.path.join(self.dir, "part.stl")
        open(model, "wb").close()
        base, now = os.path.join(self.dir, "nurbs.json"), os.path.join(self.dir, "now.json")
        common = ["--nurbs", "--bin", solidify, "--verify", verify, "--no-clean", model]
        code, out = self.run_gate("--out", base, *common, FAKE_VERIFY_FAIL="volume")  # the earlier run already fails the volume
        self.assertEqual(code, 0, out)
        with open(base) as f:
            entry = json.load(f)["models"][0]
        self.assertEqual((entry["mode"], entry["triangles"], entry["faces"], entry["plane"], entry["bspline"], entry["leftover"],
                          entry["loose_pct"], entry["deviation_max"], entry["recognised_pct"]),
                         ("nurbs", 100, 13, 3, 1, 9, 9.0, 1e-4, None))
        code, out = self.run_gate("--out", now, "--compare", base, *common, FAKE_VERIFY_FAIL="volume")
        self.assertEqual(code, 0, out)  # the same failure: known, not worse
        self.assertIn("known part.stl: occ volume", out)
        code, out = self.run_gate("--out", now, "--compare", base, *common, FAKE_VERIFY_FAIL="volume,bounding box")
        self.assertEqual(code, 1, out)  # a new failure is worse, the old one stays known
        self.assertIn("WORSE part.stl: occ: bounding box", out)
        self.assertIn("known part.stl: occ volume", out)
        code, out = self.run_gate("--out", now, "--compare", base, "--bin", solidify, "--verify", verify, "--no-clean", model)
        self.assertNotEqual(code, 0)  # a baseline of the nurbs mode is not for a run of the default mode
        self.assertIn("not a baseline of the default mode", out)


class Database(unittest.TestCase):
    """The models of a database (`--models`), with a models.json of halves and tags, the fake converter and verifier."""

    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="golden-db-test-")
        self.addCleanup(shutil.rmtree, self.dir, True)
        self.folder = os.path.join(self.dir, "models")
        os.mkdir(self.folder)
        records = []
        for i, half, tags in ((11, "dev", ["a"]), (22, "test", ["b"]), (33, "test", ["a", "nurbs"]), (44, "dev", [])):
            with open(os.path.join(self.folder, "%d.stl" % i), "wb") as f:
                f.write(b"model %d" % i)
            records.append({"file": "%d.stl" % i, "set": half, "tags": tags})
        with open(os.path.join(self.folder, "notes.txt"), "w") as f:
            f.write("not a model")
        with open(os.path.join(self.folder, "models.json"), "w") as f:
            json.dump({"format": "solidify-models", "version": 1, "models": records}, f)
        self.solidify = script(self.dir, "solidify", FAKE_SOLIDIFY)
        self.verify = script(self.dir, "verify_step.py", FAKE_VERIFY)
        self.common = ["--models", self.folder, "--set", "all", "--bin", self.solidify, "--verify", self.verify, "--no-clean"]

    def run_gate(self, *args, cwd=None, **env):
        args = list(args) if "--fidelity" in args else ["--no-fidelity"] + list(args)  # the fake files are no STEP: only the tests of fidelity run it
        args = args if "--exactness" in args else ["--no-exactness"] + args  # ...and of exactness
        p = subprocess.run([sys.executable, os.path.join(HERE, "check_golden.py")] + args, stdout=subprocess.PIPE, cwd=cwd,
                           stderr=subprocess.STDOUT, universal_newlines=True, env=dict({k: v for k, v in os.environ.items() if k != "SOLIDIFY_MODELS"}, **env))
        return p.returncode, p.stdout

    def rows(self, path):
        with open(path) as f:
            data = json.load(f)
        return data, {r["model"]: r for r in data["models"]}

    def test_measures_every_model_and_compares_with_a_baseline(self):
        base = os.path.join(self.dir, "base.json")
        code, out = self.run_gate("--out", base, *self.common)
        self.assertEqual(code, 0, out)
        data, rows = self.rows(base)
        self.assertEqual((data["half"], sorted(rows), rows["22"]["tags"], rows["22"]["set"], rows["22"]["faces"], rows["22"]["occ"]["verify_ok"]),
                         ("all", ["11", "22", "33", "44"], ["b"], "test", 13, True))
        code, out = self.run_gate("--out", os.path.join(self.dir, "now.json"), "--compare", base, *self.common)
        self.assertEqual(code, 0, out)
        self.assertEqual(out.count("ok    "), 4)
        code, out = self.run_gate("--out", os.path.join(self.dir, "dev.json"), "--compare", base, *self.common, "--set", "dev")  # the half of a whole baseline
        self.assertEqual(code, 0, out)
        self.assertEqual(out.count("ok    "), 2)
        code, out = self.run_gate("--out", os.path.join(self.dir, "now.json"), "--compare", base, "--bin", self.solidify, "--verify", self.verify,
                                  "--no-clean", os.path.join(self.folder, "11.stl"))  # a file on the command line is a model of its own name: not in the baseline
        self.assertEqual(code, 0, out)
        self.assertNotIn("ok    ", out)

    def together(self, jobs, *more):
        """(the rows without their seconds, the models of the table in order, the most checks that were running at once, the folders used)."""
        log, out_json = os.path.join(self.dir, "log-%s%s" % (jobs, "".join(more))), os.path.join(self.dir, "j%s.json" % jobs)
        verify = script(self.dir, "verify_logged.py", FAKE_VERIFY_LOGGED)
        common = ["--models", self.folder, "--set", "all", "--bin", self.solidify, "--verify", verify, "--no-clean"]
        code, out = self.run_gate("--out", out_json, "--jobs", str(jobs), *(common + list(more)), FAKE_REFUSE="11.stl", FAKE_LOG=log)
        self.assertEqual(code, 0, out)
        data, _ = self.rows(out_json)
        for row in data["models"]:
            row.pop("seconds")
        with open(log) as f:
            events = sorted((float(l.split()[2]), 1 if l.startswith("start") else -1, l.split()[3]) for l in f.read().splitlines())
        running = peak = 0
        for _, step, _ in events:
            running += step
            peak = max(peak, running)
        table = [l.split()[0] for l in out.splitlines() if l.split() and l.split()[0] in ("11", "22", "33", "44")]
        return data["models"], table, peak, {folder for _, _, folder in events}

    def test_jobs_measure_models_at_a_time_in_folders_of_their_own_and_give_the_rows_of_one_job_in_the_same_order(self):
        one_rows, one_table, one_peak, _ = self.together(1)
        rows, table, peak, folders = self.together(3)
        self.assertEqual(one_peak, 1)
        self.assertGreaterEqual(peak, 2)  # they did run together
        self.assertEqual((rows, table), (one_rows, one_table))  # the same numbers in the order of the models, a refusal as a row too
        self.assertEqual((table, len(folders)), (["22", "33", "44", "11"], 3))  # the refused one, at the end, has no checks and no folder
        self.assertTrue(not any(os.path.exists(f) for f in folders))

    def test_what_the_checks_may_need_together_is_limited_by_the_memory_budget(self):
        _, _, peak, _ = self.together(4, "--memory-gb", "0.6")  # each of the fake models needs 0.5 GB: no two fit
        self.assertEqual(peak, 1)
        self.assertEqual(self.together(4, "--memory-gb", "1.2")[2], 2)  # two fit

    def test_the_memory_a_model_needs_grows_with_its_step_file_and_a_big_one_runs_alone(self):
        self.assertAlmostEqual(cg.check_memory(0), 0.5)
        self.assertAlmostEqual(cg.check_memory(47 << 20), 5.8, delta=0.4)  # a part of 47 MB of STEP: 5.5 GB measured
        memory = cg.Memory(10)
        memory.hold(6)
        waiting = threading.Thread(target=lambda: (memory.hold(6), memory.leave(6)))
        waiting.start()
        waiting.join(0.3)
        self.assertTrue(waiting.is_alive())  # 6 and 6 do not fit under 10
        memory.leave(6)
        waiting.join(5)
        self.assertFalse(waiting.is_alive())
        memory.hold(50)  # nothing else is held: a model that needs more than the limit runs, alone
        memory.leave(50)
        self.assertEqual(memory.used, 0)

    def test_a_model_that_fails_is_a_row_and_the_others_are_measured(self):
        base, now = os.path.join(self.dir, "base.json"), os.path.join(self.dir, "now.json")
        self.assertEqual(self.run_gate("--out", base, *self.common)[0], 0)
        code, out = self.run_gate("--out", now, "--timeout", "3", "--compare", base, *self.common, FAKE_REFUSE="11.stl", FAKE_HANG="22.stl",
                                  FAKE_VERIFY_HANG="33.stl")
        self.assertEqual(code, 1, out)
        _, rows = self.rows(now)
        self.assertEqual([rows[m]["status"] for m in ("11", "22", "33")], ["refused", "timeout", "ok"])
        self.assertEqual(rows["11"]["reason"], "not a closed solid open edges")
        self.assertEqual(rows["33"]["occ"]["failed"], ["timeout"])  # a check that does not end is a failed check, with its numbers kept
        self.assertEqual(rows["33"]["faces"], 13)
        self.assertIn("WORSE 11: REFUSED: not a closed solid", out)
        self.assertIn("WORSE 22: TIMEOUT: no result in 3 s", out)
        self.assertIn("WORSE 33: occ: timeout", out)
        self.assertIn("REFUSED not a closed solid", out)  # the table

    def test_an_unreadable_answer_in_the_nurbs_mode_is_an_error_row(self):
        now = os.path.join(self.dir, "now.json")
        code, out = self.run_gate("--out", now, "--nurbs", *self.common, "--only", "11,22,33", FAKE_GARBAGE="22.stl")
        self.assertEqual(code, 0, out)
        _, rows = self.rows(now)
        self.assertEqual([rows[m]["status"] for m in ("11", "22", "33")], ["ok", "error", "ok"])
        self.assertIn("something else", rows["22"]["reason"])
        self.assertEqual(rows["11"]["mode"], "nurbs")

    def test_nurbs_takes_the_models_with_the_tag_when_some_have_it_and_all_when_none_has(self):
        now = os.path.join(self.dir, "now.json")
        self.assertEqual(self.run_gate("--out", now, "--nurbs", *self.common)[0], 0)
        self.assertEqual(sorted(self.rows(now)[1]), ["33"])
        self.assertEqual(self.run_gate("--out", now, "--nurbs", *self.common, "--only", "11,22")[0], 0)  # --only names them
        self.assertEqual(sorted(self.rows(now)[1]), ["11", "22"])
        os.remove(os.path.join(self.folder, "models.json"))
        self.assertEqual(self.run_gate("--out", now, "--nurbs", *self.common)[0], 0)
        self.assertEqual(sorted(self.rows(now)[1]), ["11", "22", "33", "44"])

    def test_solids_and_voids_of_a_model_are_those_of_its_tags(self):
        log = os.path.join(self.dir, "args.log")
        verify = script(self.dir, "verify_args.py", "#!/usr/bin/env python3\nimport os, sys\nopen(os.environ['FAKE_LOG'], 'a').write(' '.join(sys.argv[3:]) + '\\n')\n"
                        "print('  [ok] valid shape: BRepCheck_Analyzer')\n")
        with open(os.path.join(self.folder, "models.json"), "w") as f:
            json.dump({"format": "solidify-models", "version": 1, "models": [{"file": "11.stl", "tags": ["solids=3", "voids=1"]}]}, f)
        code, out = self.run_gate("--out", os.path.join(self.dir, "now.json"), "--models", self.folder, "--bin", self.solidify, "--verify", verify, "--no-clean",
                                  "--only", "11,22", FAKE_LOG=log)
        self.assertEqual(code, 0, out)
        with open(log) as f:
            self.assertEqual(sorted(f.read().splitlines()), ["--solids 1 --voids 0", "--solids 3 --voids 1"])

    def test_without_out_nothing_is_written_and_the_run_says_so(self):
        base, here = os.path.join(self.dir, "base.json"), os.path.join(self.dir, "cwd")
        os.mkdir(here)
        self.assertEqual(self.run_gate("--out", base, *self.common)[0], 0)
        code, out = self.run_gate("--compare", base, *self.common, cwd=here)
        self.assertEqual(code, 0, out)
        self.assertIn("no --out: the rows are not kept", out)
        self.assertEqual(os.listdir(here), [])  # no golden.json beside the user

    def test_without_a_database_it_stops_with_code_2_and_says_how_to_give_one(self):
        code, out = self.run_gate("--out", os.path.join(self.dir, "now.json"), "--bin", self.solidify)
        self.assertEqual(code, 2)
        self.assertIn("No models database: give --models FOLDER_OR_GIT_URL or set SOLIDIFY_MODELS", out)
        self.assertFalse(os.path.exists(os.path.join(self.dir, "now.json")))
        code, out = self.run_gate("--out", os.path.join(self.dir, "now.json"), "--bin", self.solidify, "--verify", self.verify, "--no-clean", FAKE_X="1",
                                  SOLIDIFY_MODELS=self.folder, *["--only", "44"])  # the variable names the database
        self.assertEqual(code, 0, out)

    def test_only_takes_parts_of_ids_and_an_empty_half_is_said(self):
        code, out = self.run_gate("--out", os.path.join(self.dir, "now.json"), *self.common, "--only", "nothing")
        self.assertNotEqual(code, 0)
        self.assertIn("--only nothing: no model of the database has that in its name", out)
        os.remove(os.path.join(self.folder, "models.json"))  # every model is dev then
        code, out = self.run_gate("--out", os.path.join(self.dir, "now.json"), *self.common[:2], "--set", "test", *self.common[4:])
        self.assertNotEqual(code, 0)
        self.assertIn("for the half test", out)

    def test_a_half_is_what_models_json_says_and_the_default_is_dev(self):
        out_dev = os.path.join(self.dir, "dev.json")
        code, out = self.run_gate("--out", out_dev, "--models", self.folder, "--bin", self.solidify, "--verify", self.verify, "--no-clean")
        self.assertEqual(code, 0, out)
        data, rows = self.rows(out_dev)
        self.assertEqual((data["half"], sorted(rows)), ("dev", ["11", "44"]))
        out_test = os.path.join(self.dir, "test.json")
        self.assertEqual(self.run_gate("--out", out_test, "--models", self.folder, "--bin", self.solidify, "--verify", self.verify, "--no-clean", "--set", "test")[0], 0)
        self.assertEqual(sorted(self.rows(out_test)[1]), ["22", "33"])

if __name__ == "__main__":
    unittest.main()
