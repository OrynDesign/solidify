#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests for scripts/check_invariance.py, with a fake `solidify` and a fake `verify_step.py` (small Python scripts) so
that neither a build nor OpenCASCADE is needed. Run: python -m unittest scripts/test_check_invariance.py (needs numpy)."""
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

try:
    import numpy as np
except ImportError:
    np = None

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check_invariance as ci  # noqa: E402

# A converter that is not invariant on purpose: it reads the STL, and a part with a coordinate over BIG gets three
# times the faces (a limit in absolute units); WORSE=1 makes it write one more face everywhere (a "new" binary).
FAKE_SOLIDIFY = r'''#!/usr/bin/env python3
import os, struct, sys
args = sys.argv[1:]
step = args[args.index("-o") + 1]
data = open(args[1], "rb").read()
n = struct.unpack("<I", data[80:84])[0]
v = [struct.unpack("<12f", data[84 + 50 * i:84 + 50 * i + 48])[3:] for i in range(n)]
low = [min(t[j] for t in v) for j in range(9)]
high = [max(t[j] for t in v) for j in range(9)]
diag = sum((max(high[k::3]) - min(low[k::3])) ** 2 for k in range(3)) ** 0.5
big = max(abs(c) for t in v for c in t)
faces = n // 2 * (3 if big > float(os.environ.get("FAKE_BIG", "100")) else 1) + int(os.environ.get("FAKE_WORSE", "0"))
open(step, "w").write("DATA;\n#20=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(%r),#17,'d','d');\n" % (diag * 1e-4))
print("Read x.stl: %d triangles, closed solid" % n)
solids = "2 solid(s) and 1 void(s)" if os.environ.get("FAKE_VOIDS") else "1 solid(s)"
print("Wrote r.step: %s, %d faces (3 planar), 40 edges, 20 vertices, 1.0 KB" % (solids, faces))
print("Deviation: %.3e mm at most, 1.0e-5 mm on average (distance from the vertices of the STL to the result)." % (diag * 1e-5))
if os.environ.get("FAKE_REFUSE") and diag > float(os.environ["FAKE_REFUSE"]):
    print("error: too big"); sys.exit(1)
'''

FAKE_VERIFY = r'''#!/usr/bin/env python3
import os, sys
print("  [ok] valid shape: BRepCheck_Analyzer")
if os.environ.get("FAKE_VERIFY_FAIL"):
    print("  [FAIL] volume: made to fail"); sys.exit(1)
'''


def script(folder, name, text):
    path = os.path.join(folder, name)
    with open(path, "w") as f:
        f.write(text)
    os.chmod(path, os.stat(path).st_mode | stat.S_IEXEC)
    return path


def box_mesh(size):
    """A block of `size` as 12 triangles (a closed solid)."""
    c = np.array([[x, y, z] for x in (0, 1) for y in (0, 1) for z in (0, 1)], dtype=np.float64) * size
    quads = [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)]
    return np.array([c[list(t)] for q in quads for t in ((q[0], q[1], q[2]), (q[0], q[2], q[3]))])


@unittest.skipUnless(np, "needs numpy")
class Pieces(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="invariance-test-")
        self.addCleanup(shutil.rmtree, self.dir, True)

    def test_stl_binary_ascii_and_3mf_read_back(self):
        mesh = box_mesh(10.0)
        binary = os.path.join(self.dir, "b.stl")
        ci.write_stl(binary, mesh)
        np.testing.assert_allclose(ci.read_mesh(binary), mesh, atol=1e-6)
        ascii_ = os.path.join(self.dir, "a.stl")
        with open(ascii_, "w") as f:
            f.write("solid x\n" + "".join("facet normal 0 0 0\nouter loop\n" + "".join("vertex %r %r %r\n" % tuple(map(float, v)) for v in t) +
                                         "endloop\nendfacet\n" for t in mesh) + "endsolid x\n")
        np.testing.assert_allclose(ci.read_mesh(ascii_), mesh)
        model = ('<model><resources><object id="1"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/>'
                 '<vertex x="0" y="1" z="0"/></vertices><triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object>'
                 '</resources><build><item objectid="1" transform="1 0 0 0 1 0 0 0 1 10 20 30"/></build></model>')
        path = os.path.join(self.dir, "m.3mf")
        with zipfile.ZipFile(path, "w") as z:
            z.writestr("3D/3dmodel.model", model)
        np.testing.assert_allclose(ci.read_mesh(path)[0, 1], (11, 20, 30))

    def test_a_text_stl_has_a_bin_variant_and_a_binary_one_has_not(self):
        mesh = box_mesh(10.0)
        text, binary = os.path.join(self.dir, "t.stl"), os.path.join(self.dir, "b.stl")
        with open(text, "w") as f:
            f.write("solid x\n" + "".join("facet normal 0 0 0\nouter loop\n" + "".join("vertex %r %r %r\n" % tuple(map(float, v)) for v in t) +
                                         "endloop\nendfacet\n" for t in mesh) + "endsolid x\n")
        ci.write_stl(binary, mesh)
        self.assertEqual((ci.is_text(text), ci.is_text(binary)), (True, False))
        self.assertEqual([v[0] for v in ci.variants(mesh, 0.0, True)][:3], ["orig", "bin", "rot1"])
        self.assertNotIn("bin", [v[0] for v in ci.variants(mesh, 0.0)])

    def test_rotation_is_rigid_and_scales_and_shift_are_what_they_say(self):
        r = ci.rotation((23, 41, 67))
        np.testing.assert_allclose(r @ r.T, np.eye(3), atol=1e-12)
        self.assertAlmostEqual(np.linalg.det(r), 1.0)
        mesh = box_mesh(10.0) + 5.0
        found = {name: (t, s, p) for name, t, s, p in ci.variants(mesh, 0.0)}
        self.assertEqual(list(found), ["orig", "rot1", "rot2", "x0.1", "x10", "x25.4", "shift"])  # no rotq without a lattice
        edge = lambda t: np.linalg.norm(t[:, 1] - t[:, 0], axis=1)  # noqa: E731
        np.testing.assert_allclose(edge(found["rot2"][0]), edge(mesh))
        np.testing.assert_allclose(found["x25.4"][0], mesh * 25.4)
        self.assertEqual((found["x10"][1], found["shift"][2], found["rot1"][2]), (10.0, True, False))
        np.testing.assert_allclose(np.linalg.norm(found["shift"][0][0, 0] - mesh[0, 0]), 10 * ci.diagonal(mesh))
        self.assertGreater(np.abs(found["rot1"][0] - mesh).max(), 1.0)  # it is really turned

    def test_lattice_is_found_and_the_turned_part_is_rounded_to_it(self):
        rng = np.random.RandomState(1)
        raw = rng.uniform(-50, 50, size=(300, 3, 3))
        self.assertEqual(ci.lattice(raw), 0.0)  # f32 numbers that nothing rounded
        rounded = np.round(raw / 1e-3) * 1e-3
        self.assertEqual(ci.lattice(rounded), 1e-3)
        found = {name: t for name, t, _, _ in ci.variants(rounded, 1e-3)}
        self.assertEqual(list(found)[-4:], ["x0.1q", "x10q", "x25.4q", "shift"])
        self.assertIn("rotq", found)
        np.testing.assert_allclose(found["x10q"], np.round(rounded * 10 / 1e-2) * 1e-2, atol=1e-9)  # on the lattice of a hundredth
        np.testing.assert_allclose(np.round(found["rotq"] / 1e-3) * 1e-3, found["rotq"], atol=1e-9)
        self.assertEqual(ci.lattice(np.round(raw / 5.0) * 5.0), 0.0)  # a design grid coarser than 1e-4 of the part is no rounding


class Judging(unittest.TestCase):
    def test_ratios_anomalies_and_worse(self):
        row = lambda variant, faces, scale=1.0, position=False, **k: dict(  # noqa: E731
            model="m", bin="b", variant=variant, scale=scale, position=position, status="ok", faces=faces, step_bytes=faces * 10,
            dev_max=1e-4 * scale, uncertainty=1e-3 * scale, **k)
        rows = [row("orig", 100), row("rot1", 105), row("x10", 300, 10.0), row("shift", 300, position=True)]
        ci.ratios(rows)
        self.assertEqual([r["faces_ratio"] for r in rows], [1.0, 1.05, 3.0, 3.0])
        self.assertEqual(rows[2]["dev_max_ratio"], 1.0)  # the deviation is per unit of scale: 10 times the size, 10 times the deviation
        self.assertEqual([ci.anomaly(r, (0.9, 1.1)) for r in rows], [False, False, True, False])  # the shift is listed apart
        old = row("orig", 100)
        self.assertEqual(ci.worse(dict(old), old), [])
        self.assertEqual(ci.worse(dict(old, faces=90), old), [])
        self.assertEqual(ci.worse(dict(old, faces=101, occ_failed=["volume"]), old), ["faces 100 -> 101", "occ: volume"])
        self.assertEqual(ci.worse(dict(old, occ_failed=["volume"]), dict(old, occ_failed=["volume"])), [])
        self.assertTrue(ci.worse(dict(status="refused", reason="open"), old)[0].startswith("REFUSED"))


@unittest.skipUnless(np, "needs numpy")
class Runs(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="invariance-test-")
        self.addCleanup(shutil.rmtree, self.dir, True)
        self.tmp = os.path.join(self.dir, "tmp")
        os.mkdir(self.tmp)
        self.solidify = script(self.dir, "solidify", FAKE_SOLIDIFY)
        self.verify = script(self.dir, "verify_step.py", FAKE_VERIFY)
        self.model = os.path.join(self.dir, "part.stl")
        ci.write_stl(self.model, box_mesh(30.0))  # the turned part stays under the limit of the fake, x10 and the shift go over

    def run_tool(self, *args, **env):
        p = subprocess.run([sys.executable, os.path.join(HERE, "check_invariance.py")] + list(args), stdout=subprocess.PIPE,
                           stderr=subprocess.PIPE, universal_newlines=True, env=dict(os.environ, TMPDIR=self.tmp, **env))
        return p.returncode, p.stdout

    def test_a_defect_of_scale_is_an_anomaly_and_nothing_stays_behind(self):
        out_json = os.path.join(self.dir, "o.json")
        code, out = self.run_tool("--bin", "fake=" + self.solidify, "--verify", self.verify, "--out", out_json, self.model, FAKE_BIG="100")
        self.assertEqual(code, 1, out)
        self.assertIn("ANOMALY part.stl x10 [fake]: faces 18, 3.00 of the original", out)
        self.assertIn("ANOMALY part.stl x25.4 [fake]", out)
        self.assertNotIn("ANOMALY part.stl rot", out)
        self.assertNotIn("ANOMALY part.stl x0.1", out)
        self.assertNotIn("ANOMALY part.stl shift", out)  # over the limit as well, but the shift is a known gap: listed apart
        self.assertIn("POSITION part.stl shift [fake]: faces 18, 3.00 of the original (not counted)", out)
        self.assertIn("anomalies: 2 of 5 copies; far from the origin, outside the band and not counted: 1 of 1", out)
        self.assertIn("position", out)
        with open(out_json) as f:
            data = json.load(f)
        rows = {r["variant"]: r for r in data["rows"]}
        self.assertEqual((data["format"], rows["orig"]["faces"], rows["rot1"]["faces"], rows["x10"]["faces_ratio"], rows["orig"]["occ_ok"]),
                         ("solidify-invariance", 6, 6, 3.0, True))
        self.assertAlmostEqual(rows["x25.4"]["uncertainty"] / 25.4, rows["orig"]["uncertainty"], places=6)
        self.assertEqual(os.listdir(self.tmp), [])  # the variants and the STEP files are gone

    def test_solids_voids_and_kinds_are_read_from_the_wrote_line(self):
        out_json = os.path.join(self.dir, "o.json")
        code, out = self.run_tool("--bin", "fake=" + self.solidify, "--no-verify", "--only", "orig", "--out", out_json, self.model, FAKE_VOIDS="1")
        with open(out_json) as f:
            row = json.load(f)["rows"][0]
        self.assertEqual((row["solids"], row["voids"], row["faces"], row["kinds"]), (2, 1, 6, "3 planar"))

    def test_an_invariant_converter_passes_and_only_takes_the_named_variants(self):
        code, out = self.run_tool("--bin", "fake=" + self.solidify, "--only", "rot1,x10", "--no-verify", self.model, FAKE_BIG="1e9")
        self.assertEqual(code, 0, out)
        self.assertEqual([l.split()[1] for l in out.splitlines()[2:-1]], ["orig", "rot1", "x10"])  # the last line is the count

    def test_an_unknown_variant_is_refused(self):
        code, out = self.run_tool("--bin", "fake=" + self.solidify, "--only", "x11", self.model)
        self.assertNotEqual(code, 0)
        self.assertEqual(os.listdir(self.tmp), [])

    def test_two_binaries_the_second_one_worse(self):
        old, new = "old=" + self.solidify, "new=" + script(self.dir, "solidify-new", FAKE_SOLIDIFY.replace('"FAKE_WORSE", "0"', '"FAKE_WORSE", "1"'))
        code, out = self.run_tool("--bin", old, "--bin", new, "--verify", self.verify, "--only", "rot1", self.model)
        self.assertEqual(code, 1, out)
        self.assertIn("WORSE part.stl rot1 [new]: faces 6 -> 7", out)
        code, out = self.run_tool("--bin", old, "--bin", "same=" + self.solidify, "--verify", self.verify, "--only", "rot1", self.model)
        self.assertEqual(code, 0, out)
        self.assertNotIn("WORSE", out)

    def test_a_binary_that_refuses_the_first_copy_does_not_stop_the_comparison(self):
        always = script(self.dir, "solidify-refuses", FAKE_SOLIDIFY.replace('os.environ.get("FAKE_REFUSE")', '"1"').replace('float(os.environ["FAKE_REFUSE"])', "0"))
        code, out = self.run_tool("--bin", "old=" + always, "--bin", "new=" + self.solidify, "--no-verify", "--only", "rot1", self.model)
        self.assertEqual(code, 0, out)  # the rows of the first binary have no faces: nothing to compare, nothing worse
        self.assertIn("REFUSED part.stl rot1: error: too big", out)
        self.assertIn("part.stl rot1 [new]: faces None -> 6", out)

    def test_a_failure_of_opencascade_and_a_refusal_are_shown(self):
        code, out = self.run_tool("--bin", "fake=" + self.solidify, "--verify", self.verify, "--only", "x10", self.model, FAKE_VERIFY_FAIL="1")
        self.assertIn("FAIL volume", out)
        code, out = self.run_tool("--bin", "fake=" + self.solidify, "--no-verify", "--only", "x10", self.model, FAKE_REFUSE="1")
        self.assertIn("REFUSED part.stl x10: error: too big", out)
        self.assertEqual(code, 0, out)  # no faces, no ratio, no anomaly: the table says it


if __name__ == "__main__":
    unittest.main()
