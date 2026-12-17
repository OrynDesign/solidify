#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of check_suite.py and make_starter_db.py. Without OpenCASCADE: the tolerances, the pieces of a mesh (solids and
cavities), the choice of jobs and the table. With it: the whole run against a FAKE converter, a script that rewrites the
box of the mesh with OpenCASCADE, so that what is tested is the suite and not the program: the right converter must pass
every check, one that scales by 1.01 must fail the volume, the area and the box, one that refuses or writes rubbish must
fail where it should; and two parts of the starter database are written (the same bytes twice) and read.

    python3 scripts/test_check_suite.py          (the tests that need OpenCASCADE are skipped where it is not installed)
    venv/bin/python scripts/test_check_suite.py
"""
import contextlib
import io
import json
import os
import pathlib
import shutil
import stat
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check_suite as cs  # noqa: E402
import models_db  # noqa: E402
from test_verify_step import cube_triangles, write_ascii_stl, write_binary_stl  # noqa: E402

# A converter that is not the program: it reads the STL, takes its box and writes that box as a STEP file with OpenCASCADE,
# scaled by FAKE_SCALE, in the way of `solidify convert` (the same arguments, the same lines of output).
FAKE = """\
#!{python}
import os, sys
sys.path.insert(0, {here!r})
import verify_step as vs
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox
from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer
from OCP.gp import gp_Pnt
args = sys.argv[1:]
if os.environ.get("FAKE_REFUSE"):
    print("refused: not a solid")
    sys.exit(1)
src, dst = args[1], args[args.index("-o") + 1]
lo, hi, _, _ = vs.stl_facts(vs.read_binary_stl(src))
k = float(os.environ.get("FAKE_SCALE", "1"))
if os.environ.get("FAKE_RUBBISH"):
    open(dst, "w").write("this is not a STEP file")
else:
    box = BRepPrimAPI_MakeBox(gp_Pnt(*[v * k for v in lo]), *[(h - l) * k for l, h in zip(lo, hi)]).Shape()
    writer = STEPControl_Writer()
    writer.Transfer(box, STEPControl_AsIs)
    writer.Write(dst)
print("Wrote %s: 1 solid(s), 6 faces (6 planar), 12 edges, 8 vertices, 1 KB" % dst)
print("Deviation: 0 mm at most, 0 mm on average (distance from the vertices of the STL to the result).")
"""


class Pieces(unittest.TestCase):
    def test_a_cube_is_a_solid(self):
        self.assertEqual(cs.shells(cube_triangles()), (1, 0))

    def test_a_cube_inside_out_is_a_cavity(self):
        self.assertEqual(cs.shells(cube_triangles(inside_out=True)), (0, 1))

    def test_a_cavity_in_a_block_and_a_second_block(self):
        block = cube_triangles(10, 10, 10)
        cavity = cube_triangles(2, 2, 2, inside_out=True, at=(4, 4, 4))
        other = cube_triangles(3, 3, 3, at=(20, 0, 0))
        self.assertEqual(cs.shells(block + cavity + other), (2, 1))

    def test_two_cubes_that_touch_at_a_corner_are_two_solids(self):
        self.assertEqual(cs.shells(cube_triangles() + cube_triangles(at=(1, 1, 1))), (2, 0))

    def test_collapsed_triangles_are_nothing(self):
        flat = [((0, 0, 0), (1, 0, 0), (2, 0, 0))]
        self.assertEqual(cs.shells(cube_triangles() + flat), (1, 0))

    def test_tags_override_what_the_mesh_says(self):
        self.assertEqual(cs.expectation(("of:a", "solids:3", "voids:1")), (3, 1))
        self.assertEqual(cs.expectation(("of:a", "solids=3", "voids=1")), (3, 1))
        self.assertEqual(cs.expectation(("solids=2", "x")), (2, None))
        self.assertEqual(cs.expectation(("medium",)), (None, None))


class Tolerances(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="check-suite-test-")
        self.addCleanup(shutil.rmtree, self.dir, True)

    def write(self, doc):
        path = os.path.join(self.dir, "t.json")
        with open(path, "w") as f:
            json.dump(doc, f)
        return path

    def test_the_file_of_the_repository_has_a_reason_for_every_number(self):
        with open(cs.TOLERANCES) as f:
            doc = json.load(f)
        for name, v in doc["tolerances"].items():
            self.assertTrue(v.get("why"), name)
        self.assertEqual(set(cs.load_tolerances()), set(doc["tolerances"]))

    def test_a_file_replaces_the_names_it_gives(self):
        T = cs.load_tolerances(self.write({"format": "solidify-tolerances", "version": 1, "tolerances": {"volume_area_curved": 5e-3, "noise_ulps": {"value": 4}}}))
        self.assertEqual((T["volume_area_curved"], T["noise_ulps"]), (5e-3, 4))
        self.assertEqual(T["volume_area_planar"], cs.load_tolerances()["volume_area_planar"])

    def test_a_name_that_is_not_a_tolerance_is_refused(self):
        with self.assertRaises(SystemExit):
            cs.load_tolerances(self.write({"format": "solidify-tolerances", "version": 1, "tolerances": {"volume_area_curvd": 1}}))

    def test_a_file_of_another_format_is_refused(self):
        with self.assertRaises(SystemExit):
            cs.load_tolerances(self.write({"tolerances": {}}))

    def test_the_deviation_the_program_says_is_in_mm(self):
        self.assertAlmostEqual(cs.claimed_deviation("Deviation: 2e-3 mm at most, 1e-3 mm on average"), 2e-3)
        self.assertAlmostEqual(cs.claimed_deviation("Deviation: 1e-3 in at most, 1e-4 in on average"), 0.0254)
        self.assertIsNone(cs.claimed_deviation("nothing here"))

    def test_the_threshold_of_the_truth_follows_the_quality(self):
        T = {"truth_min_recovered": {"coarse": 0.5, "fine": 0.9, "other": 0.7}}
        self.assertEqual(cs.threshold(T, ("x", "fine")), 0.9)
        self.assertEqual(cs.threshold(T, ("x",)), 0.7)
        self.assertEqual(cs.threshold({"truth_min_recovered": 0.3}, ("fine",)), 0.3)


class Jobs(unittest.TestCase):
    class Args:
        qualities, bin, nurbs = ["medium"], "solidify", False

    def entries(self):
        E = models_db.Entry
        p = lambda n: pathlib.Path("/db/" + n)
        return [E("a", "cad", p("a.step"), p("a.stl"), "mm", "dev", None, ()), E("a", "mesh", p("a.stl"), None, "mm", "dev", None, ()),
                E("a.fine", "mesh", p("a.fine.stl"), None, "mm", "dev", None, ("of:a", "fine")),
                E("b", "cad", p("b.step"), None, "mm", "test", None, ("solids:2",)), E("c", "mesh", p("c.stl"), None, "in", "dev", None, ())]

    def test_meshes_go_with_their_part_and_the_rest_alone(self):
        jobs = cs.jobs_of(self.entries(), None, None, self.Args, {}, "/w")
        self.assertEqual([(j["id"], j["cad"] is not None, [m["label"] for m in j["meshes"]]) for j in jobs if j["cad"]],
                         [("a", True, ["a", "a.fine"]), ("b", True, [])])
        self.assertEqual([(j["id"], j["unit"]) for j in jobs if not j["cad"]], [("c", "in")])

    def test_only_and_set_choose(self):
        jobs = cs.jobs_of(self.entries(), ["a.fine"], None, self.Args, {}, "/w")
        self.assertEqual([j["id"] for j in jobs], ["a"])  # a mesh that belongs to a part brings the part
        self.assertEqual([j["id"] for j in cs.jobs_of(self.entries(), None, "test", self.Args, {}, "/w")], ["b"])

    def test_the_table_marks_each_check(self):
        rows = [{"id": "m", "seconds": 1.0, "checks": [cs.row("convert", "PASS"), cs.row("volume", "FAIL", "1e-2"), cs.row("fidelity", "INFO", "x")]}]
        text = cs.table(rows)
        self.assertIn("FAIL m volume: 1e-2", text)
        self.assertEqual(cs.verdict(rows), "FAIL")
        self.assertEqual(cs.verdict([{"checks": [cs.row("a", "SKIP")]}]), "PASS")


@unittest.skipUnless(cs.HAVE_OCC, "needs OpenCASCADE, numpy and VTK")
class EndToEnd(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.dir = tempfile.mkdtemp(prefix="check-suite-test-")
        cls.fake = os.path.join(cls.dir, "fake-solidify")
        with open(cls.fake, "w") as f:
            f.write(FAKE.format(python=sys.executable, here=HERE))
        os.chmod(cls.fake, os.stat(cls.fake).st_mode | stat.S_IXUSR)
        cls.db = os.path.join(cls.dir, "db")
        os.makedirs(cls.db)
        write_binary_stl(os.path.join(cls.db, "part-a.stl"), cube_triangles(10, 20, 30, at=(5, 6, 7)))
        write_ascii_stl(os.path.join(cls.db, "part-b.stl"), cube_triangles(4, 4, 4))

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.dir, True)

    def run_suite(self, *extra, **env):
        old = {k: os.environ.get(k) for k in env}
        os.environ.update(env)
        out = io.StringIO()
        try:
            with contextlib.redirect_stdout(out):
                code = cs.main(["--models", self.db, "--bin", self.fake, "--json", os.path.join(self.dir, "r.json")] + list(extra))
        finally:
            for k, v in old.items():
                os.environ.pop(k, None) if v is None else os.environ.__setitem__(k, v)
        with open(os.path.join(self.dir, "r.json")) as f:
            return code, out.getvalue(), {r["id"]: {c["name"]: c["status"] for c in r["checks"]} for r in json.load(f)["rows"]}

    def test_a_right_result_passes_every_check(self):
        code, text, rows = self.run_suite()
        self.assertEqual(code, 0, text)
        self.assertEqual(set(rows["part-a"].values()), {"PASS"}, text)
        self.assertEqual(rows["part-b"]["fidelity"], "PASS", text)

    def test_a_result_scaled_by_one_percent_fails_the_size(self):
        code, text, rows = self.run_suite("--only", "part-a", FAKE_SCALE="1.01")
        self.assertEqual(code, 1)
        for name in ("volume", "area", "box", "distance"):
            self.assertEqual(rows["part-a"][name], "FAIL", text)
        self.assertEqual(rows["part-a"]["solids"], "PASS")

    def test_a_tolerance_that_is_loosened_lets_it_pass(self):
        path = os.path.join(self.dir, "loose.json")
        with open(path, "w") as f:
            json.dump({"format": "solidify-tolerances", "version": 1, "tolerances": {"volume_area_planar": 0.1, "box_relative_floor": 0.1}}, f)
        code, text, rows = self.run_suite("--only", "part-a", "--tolerances", path, FAKE_SCALE="1.01")
        self.assertEqual((rows["part-a"]["volume"], rows["part-a"]["box"]), ("PASS", "PASS"), text)

    def test_a_program_that_refuses_fails_the_conversion(self):
        code, text, rows = self.run_suite("--only", "part-a", FAKE_REFUSE="1")
        self.assertEqual((code, rows["part-a"]), (1, {"convert": "FAIL"}), text)

    def test_a_file_that_is_not_a_step_fails_the_reading(self):
        code, text, rows = self.run_suite("--only", "part-a", FAKE_RUBBISH="1")
        self.assertEqual((code, rows["part-a"]["read"]), (1, "FAIL"), text)

    def test_a_coarse_mesh_is_judged_on_its_structure_and_the_rest_is_information(self):
        db = os.path.join(self.dir, "tagged")
        os.makedirs(db)
        write_binary_stl(os.path.join(db, "part-d.stl"), cube_triangles(10, 20, 30))
        with open(os.path.join(db, "models.json"), "w") as f:
            json.dump({"format": "solidify-models", "version": 1, "models": [{"file": "part-d.stl", "kind": "mesh", "tags": ["coarse"]}]}, f)
        out = io.StringIO()
        old = os.environ.get("FAKE_SCALE")
        os.environ["FAKE_SCALE"] = "1.01"
        try:
            with contextlib.redirect_stdout(out):
                code = cs.main(["--models", db, "--bin", self.fake, "--json", os.path.join(self.dir, "t.json")])
        finally:
            os.environ.pop("FAKE_SCALE") if old is None else os.environ.__setitem__("FAKE_SCALE", old)
        with open(os.path.join(self.dir, "t.json")) as f:
            checks = {c["name"]: c["status"] for c in json.load(f)["rows"][0]["checks"]}
        self.assertEqual((code, checks["volume"], checks["box"], checks["solids"]), (0, "INFO", "INFO", "PASS"), out.getvalue())

    def test_a_cad_part_is_meshed_converted_and_compared_with_the_truth(self):
        from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox
        from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer
        from OCP.gp import gp_Pnt
        db = os.path.join(self.dir, "cad")
        os.makedirs(db)
        writer = STEPControl_Writer()
        writer.Transfer(BRepPrimAPI_MakeBox(gp_Pnt(1, 2, 3), 10, 20, 30).Shape(), STEPControl_AsIs)
        writer.Write(os.path.join(db, "part-c.step"))
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = cs.main(["--models", db, "--bin", self.fake, "--json", os.path.join(self.dir, "c.json")])
        with open(os.path.join(self.dir, "c.json")) as f:
            checks = json.load(f)["rows"][0]["checks"]
        self.assertEqual(code, 0, out.getvalue())
        truth = [c for c in checks if c["name"] == "truth"][0]
        self.assertEqual(truth["status"], "PASS")
        self.assertIn("6 of 6 true faces recovered", truth["detail"])


@unittest.skipUnless(cs.HAVE_OCC, "needs OpenCASCADE, numpy and VTK")
class StarterDatabase(unittest.TestCase):
    def test_two_parts_make_the_same_files_twice_and_a_database(self):
        import make_starter_db as ms
        hashes = []
        for n in range(2):
            folder = tempfile.mkdtemp(prefix="starter-test-")
            self.addCleanup(shutil.rmtree, folder, True)
            with contextlib.redirect_stdout(io.StringIO()):
                ms.make(folder, ["plate-holes", "cavity"])
            hashes.append({f: models_db.sha256_file(os.path.join(folder, f)) for f in sorted(os.listdir(folder))})
        self.assertEqual(hashes[0], hashes[1])
        self.assertEqual(len(hashes[0]), 2 * 4 + 1)
        root, entries = models_db.load(folder)
        self.assertEqual(sorted((e.id, e.kind) for e in entries if e.id.startswith("cavity")),
                         [("cavity", "cad"), ("cavity.coarse", "mesh"), ("cavity.fine", "mesh"), ("cavity.medium", "mesh")])
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(models_db.check(root, entries), 0)  # every sha256 of models.json is the file's
        triangles = cs.vs.read_binary_stl(os.path.join(folder, "cavity.fine.stl"))
        self.assertEqual(cs.shells(triangles), (1, 1))  # a block and its cavity



class StarterList(unittest.TestCase):
    def test_the_list_needs_no_kernel(self):
        import make_starter_db as ms
        self.assertGreaterEqual(len(ms.PARTS), 12)


if __name__ == "__main__":
    unittest.main()
