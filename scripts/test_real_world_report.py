#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests for scripts/real_world_report.py, with a fake `solidify` (a small Python script) so that
no build is needed. Run: python -m unittest scripts/test_real_world_report.py (3.6 or later)."""
import json
import os
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import real_world_report as rwr  # noqa: E402

FAKE = r'''#!/usr/bin/env python3
import json, sys
args = sys.argv[1:]
model = args[1]
if "refused" in model:
    sys.stderr.write("error: this model cannot be exported as a solid yet:\n  - 1 of 2 shells face inwards\n")
    sys.exit(1)
if args[0] == "info":
    out = args[args.index("--report") + 1]
    faces = [
        {"kind": "plane", "triangles": 40},
        {"kind": "plane", "triangles": 2},
        {"kind": "plane", "triangles": 2},
        {"kind": "cylinder", "triangles": 30},
        {"kind": "leftover", "triangles": 1},
    ]
    kinds = {k: {"faces": sum(1 for f in faces if f["kind"] == k), "triangles": 0} for k in
             ("plane", "cylinder", "cone", "torus", "sphere", "free-form", "leftover")}
    kinds["leftover"]["triangles"] = 1
    data = {"model": {"triangles": 75}, "totals": {"faces": 5, "kinds": kinds, "patches": 1},
            "deviation": {"max": 1e-5, "p99": 5e-6}, "faces": faces}
    json.dump(data, open(out, "w"))
else:
    out = args[args.index("-o") + 1]
    open(out, "wb").write(b"x" * 4096)
'''


class RealWorldReport(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="rwr-test-")
        self.binary = os.path.join(self.dir, "solidify")
        with open(self.binary, "w") as f:
            f.write(FAKE)
        os.chmod(self.binary, os.stat(self.binary).st_mode | stat.S_IEXEC)
        for name in ("good.stl", "refused.3mf"):
            with open(os.path.join(self.dir, name), "wb") as f:
                f.write(b"0" * 10)

    def tearDown(self):
        shutil.rmtree(self.dir, ignore_errors=True)

    def test_measure_counts_pairs_and_leftovers(self):
        row = rwr.measure(self.binary, "good", os.path.join(self.dir, "good.stl"), step=True)
        self.assertEqual(row["status"], "ok")
        self.assertEqual(row["faces"], 5)
        self.assertEqual(row["pairs"], 2)
        self.assertEqual(row["leftover"], 1)
        self.assertEqual(row["bad"], 3)
        self.assertEqual(row["step_bytes"], 4096)
        # 40 + 30 triangles of 75 are in real faces (the pairs and the leftover are not)
        self.assertAlmostEqual(row["recognised_share"], 93.3, places=1)

    def test_a_refused_model_keeps_its_reason(self):
        row = rwr.measure(self.binary, "refused", os.path.join(self.dir, "refused.3mf"), step=False)
        self.assertEqual(row["status"], "refused")
        self.assertIn("1 of 2 shells face inwards", row["reason"])

    def test_command_line_writes_json_and_compares(self):
        first = os.path.join(self.dir, "first.json")
        cmd = [sys.executable, os.path.join(HERE, "real_world_report.py"), "--bin", self.binary,
               os.path.join(self.dir, "good.stl"), os.path.join(self.dir, "refused.3mf")]
        out = subprocess.check_output(cmd + ["--json", first], stderr=subprocess.DEVNULL).decode()
        self.assertIn("REFUSED", out)
        self.assertIn("1 refused", out)
        with open(first) as f:
            data = json.load(f)
        self.assertEqual([r["model"] for r in data["models"]], ["good.stl", "refused.3mf"])
        data["models"][0]["faces"] += 4
        with open(first, "w") as f:
            json.dump(data, f)
        out = subprocess.check_output(cmd + ["--compare", first], stderr=subprocess.DEVNULL).decode()
        self.assertIn("(-4)", out)

    def test_the_models_are_those_of_the_database_by_half_and_none_is_code_2(self):
        db = os.path.join(self.dir, "db")
        os.makedirs(os.path.join(db, "sub"))
        for name in ("sub/good.stl", "refused.3mf", "part.step"):
            with open(os.path.join(db, name), "wb") as f:
                f.write(b"0" * 10)
        with open(os.path.join(db, "models.json"), "w") as f:
            json.dump({"format": "solidify-models", "version": 1, "models": [{"file": "refused.3mf", "set": "test"}]}, f)
        env = {k: v for k, v in os.environ.items() if k != "SOLIDIFY_MODELS"}
        cmd = [sys.executable, os.path.join(HERE, "real_world_report.py"), "--bin", self.binary]
        out = subprocess.check_output(cmd + ["--models", db, "--json", os.path.join(self.dir, "db.json")], stderr=subprocess.DEVNULL, env=env).decode()
        with open(os.path.join(self.dir, "db.json")) as f:
            self.assertEqual([r["model"] for r in json.load(f)["models"]], ["refused", "sub/good"])  # the meshes, by identifier; the STEP part is not one
        out = subprocess.check_output(cmd + ["--set", "test"], stderr=subprocess.DEVNULL, env=dict(env, SOLIDIFY_MODELS=db)).decode()
        self.assertIn("refused", out.splitlines()[1])
        self.assertNotIn("good", out)
        proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env)
        self.assertEqual(proc.returncode, 2)
        self.assertIn("No models database", proc.stderr.decode())

    def test_missing_binary_is_a_clear_error(self):
        proc = subprocess.Popen([sys.executable, os.path.join(HERE, "real_world_report.py"), "--bin",
                                 os.path.join(self.dir, "nope")], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        _, err = proc.communicate()
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("no solidify binary", err.decode())


if __name__ == "__main__":
    unittest.main()
