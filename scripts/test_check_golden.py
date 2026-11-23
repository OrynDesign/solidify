#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests for scripts/check_golden.py, with a fake `solidify` and a fake `verify_step.py` (small Python scripts) so
that neither a build nor OpenCASCADE is needed. Run: python -m unittest scripts/test_check_golden.py (3.6 or later)."""
import json
import os
import shutil
import stat
import struct
import subprocess
import sys
import tempfile
import unittest
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check_golden as cg  # noqa: E402

FAKE_SOLIDIFY = r'''#!/usr/bin/env python3
import json, sys
args = sys.argv[1:]
step = args[args.index("-o") + 1]
open(step, "w").write("DATA;\n#20=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(0.002),#17,'d','d');\n")
if "--report" not in args:  # --nurbs: no report, the numbers are in what is printed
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
import os, sys
print("%s: 1 solid(s), 13 faces" % sys.argv[2])
failing = [f for f in os.environ.get("FAKE_VERIFY_FAIL", "").split(",") if f]
print("  [ok] valid shape: BRepCheck_Analyzer")
for f in failing:
    print("  [FAIL] %s: made to fail" % f)
sys.exit(1 if failing else 0)
'''


def script(folder, name, text):
    path = os.path.join(folder, name)
    with open(path, "w") as f:
        f.write(text)
    os.chmod(path, os.stat(path).st_mode | stat.S_IEXEC)
    return path


class SelectAndCompare(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="golden-test-")
        self.addCleanup(shutil.rmtree, self.dir, True)

    def test_only_takes_parts_of_names(self):
        for name in ("model-g.stl", "model-d.stl", "model-f.stl", "notes.txt"):
            open(os.path.join(self.dir, name), "w").close()
        names = lambda only: [os.path.basename(p) for p in cg.select_models(self.dir, only)]  # noqa: E731
        self.assertEqual(names(None), ["model-d.stl", "model-g.stl", "model-f.stl"])
        self.assertEqual(names("model G, model F"), ["model-g.stl", "model-f.stl"])
        with self.assertRaises(SystemExit):
            names("model C")

    def test_worse(self):
        old = {"status": "ok", "faces": 100, "step_bytes": 1000, "deviation_max": 1e-3, "uncertainty": 1e-2,
               "leftover_triangles": 5, "recognised_pct": 80.0, "occ": {"verify_ok": True, "failed": []}}
        self.assertEqual(cg.worse(dict(old), old), [])
        self.assertEqual(cg.worse(dict(old, faces=99, recognised_pct=90.0), old), [])
        found = cg.worse(dict(old, faces=101, recognised_pct=79.0, occ={"verify_ok": False, "failed": ["volume"]}), old)
        self.assertEqual(len(found), 3)
        self.assertTrue(found[0].startswith("faces 100 -> 101") and found[-1] == "occ: volume")
        self.assertTrue(cg.worse({"status": "refused", "reason": "open shell"}, old)[0].startswith("REFUSED"))
        self.assertEqual(cg.worse({"status": "refused"}, {"status": "refused"}), [])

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
        p = subprocess.run([sys.executable, os.path.join(HERE, "check_golden.py")] + list(args), stdout=subprocess.PIPE,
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
        data["models"][0]["faces"] = 12  # the earlier run had fewer faces: this one got worse
        with open(base, "w") as f:
            json.dump(data, f)
        code, out = self.run_gate("--out", os.path.join(self.dir, "now.json"), "--compare", base, *common)
        self.assertEqual(code, 1)
        self.assertIn("WORSE part.stl: faces 12 -> 13", out)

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


if __name__ == "__main__":
    unittest.main()
