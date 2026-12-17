#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of kit/build_kit.py: the small decisions (names, programs, the draw of places, the estimate) with no kernel, and a whole kit from a database that the
test writes (a plate with a hole and rounded corners, a block with a step, a long bar), with a stand-in for the program that copies a file; they need OpenCASCADE
and skip without it.

    python3 -m unittest discover -s scripts -p test_build_kit.py     (from the repository root)
"""
import contextlib
import hashlib
import io
import json
import os
import random
import stat
import sys
import tempfile
import unittest
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(HERE, "kit"))
import build_kit as bk  # noqa: E402
import fusion_classes as fcl  # noqa: E402

if fcl.HAVE_OCC:
    from OCP.BRep import BRep_Tool
    from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
    from OCP.BRepFilletAPI import BRepFilletAPI_MakeFillet
    from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox, BRepPrimAPI_MakeCylinder
    from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer
    from OCP.TopAbs import TopAbs_EDGE
    from OCP.TopExp import TopExp, TopExp_Explorer
    from OCP.TopoDS import TopoDS
    from OCP.gp import gp_Ax2, gp_Dir, gp_Pnt

# a program that the test stands in for: it copies the STEP file named like the mesh (from the folder ROLE of $FAKE_STEPS), or fails when the name has `bad`
FAKE = """#!{python}
import os, shutil, sys
mesh, out = sys.argv[2], sys.argv[sys.argv.index("-o") + 1]
stem = os.path.splitext(os.path.basename(mesh))[0]
if "bad" in stem:
    sys.exit("cannot convert " + stem)
shutil.copyfile(os.path.join(os.environ["FAKE_STEPS"], "{role}", stem + ".step"), out)
"""


def write_step(shape, path):
    writer = STEPControl_Writer()
    writer.Transfer(shape, STEPControl_AsIs)
    assert writer.Write(path) == 1


def plate(length=40.0, width=30.0, fillet=3.0):
    """A plate with a through hole and its four vertical edges rounded (`fillet` 0: sharp corners)."""
    box = BRepPrimAPI_MakeBox(length, width, 8.0).Shape()
    hole = BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(length / 2, width / 2, -1), gp_Dir(0, 0, 1)), 5.0, 10.0).Shape()
    shape = BRepAlgoAPI_Cut(box, hole).Shape()
    if fillet:
        maker = BRepFilletAPI_MakeFillet(shape)
        explorer = TopExp_Explorer(shape, TopAbs_EDGE)
        while explorer.More():
            edge = TopoDS.Edge(explorer.Current())
            a, b = BRep_Tool.Pnt_s(TopExp.FirstVertex_s(edge)), BRep_Tool.Pnt_s(TopExp.LastVertex_s(edge))
            if abs(a.X() - b.X()) < 1e-9 and abs(a.Y() - b.Y()) < 1e-9 and a.X() in (0.0, length) and a.Y() in (0.0, width):  # a vertical edge of the outline
                maker.Add(fillet, edge)
            explorer.Next()
        shape = maker.Shape()
    return shape


def block(length=30.0):
    """A block with a step cut out of one corner."""
    shape = BRepPrimAPI_MakeBox(length, 20.0, 10.0).Shape()
    return BRepAlgoAPI_Cut(shape, BRepPrimAPI_MakeBox(gp_Pnt(length / 2, 0, 5), 20.0, 20.0, 10.0).Shape()).Shape()


class Pure(unittest.TestCase):
    def test_a_part_name_has_no_separator_of_the_probe_and_no_slash(self):
        self.assertEqual(bk.part_name("sub/part_b__x"), "sub-part-b-x")
        self.assertEqual(bk.part_name("a b.c"), "a-b.c")
        self.assertNotIn("__", bk.part_name("a__b___c"))

    def test_programs_are_roles_that_exist_and_are_not_the_cad(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "prog")
            with open(path, "w") as f:
                f.write("#!/bin/sh\n")
            os.chmod(path, stat.S_IRWXU)
            self.assertEqual(bk.parse_programs(["ours=" + path, "old2=" + path]), [("ours", path), ("old2", path)])
            for bad in ("ours", "Ours=" + path, "original=" + path, "x=" + os.path.join(d, "missing"), "ours=" + path + "," + path):
                with self.assertRaises(SystemExit, msg=bad):
                    bk.parse_programs([bad])
            with self.assertRaises(SystemExit):
                bk.parse_programs(["ours=" + path, "ours=" + path])

    def test_the_floors_of_a_small_part_are_the_probes_and_a_big_part_scales_them_with_its_diagonal(self):
        self.assertEqual(bk.scaled(50.0), (4.0, 2.0))
        area, edge = bk.scaled(2000.0)
        self.assertAlmostEqual(area, 400.0)
        self.assertAlmostEqual(edge, 20.0)

    def test_a_cap_cuts_every_label_evenly_and_the_same_seed_gives_the_same_draw(self):
        items = [("a", i) for i in range(10)] + [("b", i) for i in range(2)] + [("c", 0)]
        first = bk.spread(items, lambda x: x[0], 6, random.Random("x:1"))
        self.assertEqual(sorted(k for k, _ in first), ["a", "a", "a", "b", "b", "c"])
        self.assertEqual(first, bk.spread(items, lambda x: x[0], 6, random.Random("x:1")))
        self.assertEqual(len(bk.spread(items, lambda x: x[0], 99, random.Random(1))), 13)
        self.assertEqual(bk.spread([], lambda x: x, 5, random.Random(1)), [])

    def test_the_tests_of_a_file_are_the_chamfers_and_fillets_of_each_edge_and_the_pulls_of_each_face(self):
        self.assertEqual(bk.trials_of(4, 10, bk.CONFIG), 10 * 3 + 4 * 4)
        self.assertEqual(bk.trials_of(1, 1, dict(bk.CONFIG, chamfer_mm=[1, 0.2], fillet_mm=[], pull_mm=[1])), 4 + 1)

    def test_a_zip_of_the_same_folder_is_the_same_file(self):
        with tempfile.TemporaryDirectory() as d:
            kit = os.path.join(d, "kit")
            os.makedirs(os.path.join(kit, "targets"))
            for name in ("config.json", os.path.join("targets", "a.json")):
                with open(os.path.join(kit, name), "w") as f:
                    f.write(name)
            digests = []
            for _ in range(2):
                bk.write_zip(kit)
                with open(kit + ".zip", "rb") as f:
                    digests.append(hashlib.sha256(f.read()).hexdigest())
                os.utime(os.path.join(kit, "config.json"), (1, 1))
            self.assertEqual(digests[0], digests[1])
            with zipfile.ZipFile(kit + ".zip") as z:
                self.assertEqual(z.namelist(), ["kit/config.json", "kit/targets/a.json"])


@unittest.skipUnless(fcl.HAVE_OCC, "needs OpenCASCADE")
class Kit(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = self.tmp.name
        self.db = os.path.join(self.root, "db")
        os.makedirs(os.path.join(self.db, "sub"))
        for name, shape in (("part-a", plate()), ("sub/part-b", block()), ("bar-long", BRepPrimAPI_MakeBox(400.0, 10.0, 10.0).Shape()), ("part-bad", plate(fillet=0))):
            write_step(shape, os.path.join(self.db, name + ".step"))
        # what the two programs write: `ours` the CAD itself, `old` a plate without its rounded corners (part-b the same as ours)
        self.fake = os.path.join(self.root, "fake")
        for role in ("ours", "old"):
            os.makedirs(os.path.join(self.fake, role))
        for role, parts in (("ours", {"part-a": plate(), "sub-part-b": block()}), ("old", {"part-a": plate(fillet=0), "sub-part-b": block()})):
            for stem, shape in parts.items():
                write_step(shape, os.path.join(self.fake, role, stem + ".step"))
        self.programs = {}
        for role in ("ours", "old"):
            path = os.path.join(self.root, "prog-" + role)
            with open(path, "w") as f:
                f.write(FAKE.format(python=sys.executable, role=role))
            os.chmod(path, stat.S_IRWXU)
            self.programs[role] = path
        with open(os.path.join(self.root, "prog-new"), "w") as f:  # a program with another name that writes what `ours` does
            f.write(FAKE.format(python=sys.executable, role="ours"))
        os.chmod(os.path.join(self.root, "prog-new"), stat.S_IRWXU)
        self.programs["new"] = os.path.join(self.root, "prog-new")
        os.environ["FAKE_STEPS"] = self.fake

    def tearDown(self):
        os.environ.pop("FAKE_STEPS", None)
        self.tmp.cleanup()

    def build(self, name, *more, programs=("ours", "old")):
        out = os.path.join(self.root, name)
        argv = ["--models", self.db, "--out", out] + sum((["--program", "%s=%s" % (r, self.programs[r])] for r in programs), []) + list(more)
        log = io.StringIO()
        with contextlib.redirect_stdout(log):
            code = bk.main(argv)
        return code, out, log.getvalue()

    def read(self, out, name):
        with open(os.path.join(out, name), encoding="utf-8") as f:
            return json.load(f)

    def test_a_kit_has_the_cad_and_a_file_per_program_at_the_same_places_with_what_the_probe_needs_and_is_checked(self):
        code, out, log = self.build("kit", "--exclude", "part-bad")
        self.assertEqual(code, 0, log)
        steps = ["%s__%s.step" % (p, r) for p in ("part-a", "sub-part-b") for r in ("old", "original", "ours")]
        self.assertEqual(sorted(os.listdir(out)), sorted(["KIT.md", "config.json", "manifest.json", "targets"] + steps))
        manifest = self.read(out, "manifest.json")
        self.assertEqual([p["part"] for p in manifest["parts"]], ["part-a", "sub-part-b"])
        self.assertEqual(manifest["left_out"], [{"id": "bar-long", "reason": "400 mm long, over --max-extent-mm"}])
        self.assertEqual(sorted(manifest["programs"]), ["old", "ours"])
        a = {r: f for r, f in manifest["parts"][0]["files"].items()}
        self.assertEqual((a["original"]["faces"], a["original"]["edges"]), (a["ours"]["faces"], a["ours"]["edges"]))  # the same places in the CAD and in the file of the first program
        self.assertGreater(a["ours"]["edges"], a["old"]["edges"])  # `old` has no rounded corners: it has no edge where ours has them
        self.assertGreater(a["old"]["edges"], 0)
        for p in manifest["parts"]:
            for f in p["files"].values():
                with open(os.path.join(out, f["file"]), "rb") as fh:
                    self.assertEqual(hashlib.sha256(fh.read()).hexdigest(), f["sha256"])
                targets = self.read(out, f["targets"])
                self.assertEqual((len(targets["faces"]), len(targets["edges"])), (f["faces"], f["edges"]))
                self.assertEqual(targets["file"], f["file"])
        ours, original = self.read(out, "targets/part-a__ours.json"), self.read(out, "targets/part-a__original.json")
        self.assertEqual([t["why"] for t in ours["faces"]], [t["why"] for t in original["faces"]])  # the id of a place is the same in both files
        self.assertEqual([t["why"] for t in ours["edges"]], [t["why"] for t in original["edges"]])
        self.assertTrue(all("@E" in t["why"] for t in ours["edges"]) and all("@F" in t["why"] for t in ours["faces"]))
        self.assertEqual(self.read(out, "config.json")["files"], {})
        self.assertEqual(bk.pl.load_config(os.path.join(out, "config.json"))[1], [])  # the probe takes every key and value as they are
        for p in manifest["parts"]:
            for f in p["files"].values():
                self.assertEqual(bk.pl.load_targets(os.path.join(out, f["targets"]))[1], [])
        with open(os.path.join(out, "KIT.md"), encoding="utf-8") as f:
            text = f.read()
        self.assertIn("6 STEP files of 2 parts", text)
        self.assertIn("| `bar-long` | 400 mm long, over --max-extent-mm |", text)

    def test_the_same_inputs_give_the_same_kit_and_another_seed_or_a_smaller_cap_another(self):
        _, one, _ = self.build("one", "--exclude", "part-bad", "bar-long")
        _, two, _ = self.build("two", "--exclude", "part-bad", "bar-long")
        _, few, _ = self.build("few", "--exclude", "part-bad", "bar-long", "--max-places", "6")
        for name in sorted(os.listdir(one)):
            if name != "targets":
                with open(os.path.join(one, name), "rb") as f1, open(os.path.join(two, name), "rb") as f2:
                    self.assertEqual(f1.read(), f2.read(), name)
        for name in sorted(os.listdir(os.path.join(one, "targets"))):
            with open(os.path.join(one, "targets", name), "rb") as f1, open(os.path.join(two, "targets", name), "rb") as f2:
                self.assertEqual(f1.read(), f2.read(), name)
        places = lambda out: sum(f["faces"] + f["edges"] for p in self.read(out, "manifest.json")["parts"] for f in p["files"].values())  # noqa: E731
        self.assertLess(places(few), places(one))
        self.assertLessEqual(max(f["faces"] + f["edges"] for p in self.read(few, "manifest.json")["parts"] for r, f in p["files"].items() if r == "ours"), 6)

    def test_the_first_program_decides_the_places_whatever_its_name_and_a_single_program_makes_a_kit_of_the_cad_and_one_file(self):
        code, out, log = self.build("kit", "--exclude", "part-bad", "bar-long", programs=("new",))
        self.assertEqual(code, 0, log)
        self.assertEqual(sorted(n for n in os.listdir(os.path.join(out, "targets")) if n.startswith("part-a")), ["part-a__new.json", "part-a__original.json"])
        self.assertEqual(sorted(self.read(out, "manifest.json")["programs"]), ["new"])

    def test_a_program_that_fails_leaves_the_part_out_and_says_why_and_a_kit_with_no_part_is_a_failure(self):
        code, out, log = self.build("kit", "--exclude", "bar-long", "sub/part-b", "part-a")
        self.assertEqual(code, 1)
        self.assertIn("the kit has no file", log)
        self.assertEqual(self.read(out, "manifest.json")["left_out"][0]["id"], "part-bad")
        self.assertIn("ended with status", self.read(out, "manifest.json")["left_out"][0]["reason"])

    def test_a_mesh_of_the_database_is_used_with_its_unit_and_a_part_without_one_is_meshed_from_the_cad(self):
        with open(os.path.join(self.db, "part-a.stl"), "wb") as f:
            f.write(b"\0" * 84)
        _, out, _ = self.build("kit", "--parts", "part-a", "sub/part-b", "--exclude", "part-bad", "bar-long")
        parts = {p["part"]: p for p in self.read(out, "manifest.json")["parts"]}
        self.assertEqual(parts["part-a"]["mesh"], "database")  # its mesh has the part's id: the stand-in copies the STEP named after it, whatever the bytes
        self.assertTrue(parts["sub-part-b"]["mesh"].startswith("CAD meshed at medium"))

    def test_a_folder_that_is_not_empty_and_a_missing_database_are_refused(self):
        os.makedirs(os.path.join(self.root, "full"))
        with open(os.path.join(self.root, "full", "x"), "w") as f:
            f.write("x")
        with self.assertRaises(SystemExit) as ex, contextlib.redirect_stderr(io.StringIO()):
            bk.main(["--models", self.db, "--out", os.path.join(self.root, "full"), "--program", "ours=" + self.programs["ours"]])
        self.assertIn("not empty", str(ex.exception))
        saved = os.environ.pop("SOLIDIFY_MODELS", None)
        try:
            with self.assertRaises(SystemExit) as ex, contextlib.redirect_stderr(io.StringIO()):
                bk.main(["--out", os.path.join(self.root, "new"), "--program", "ours=" + self.programs["ours"]])
            self.assertEqual(ex.exception.code, 2)
        finally:
            if saved is not None:
                os.environ["SOLIDIFY_MODELS"] = saved

    def test_a_target_off_its_edge_is_a_problem_of_the_check(self):
        code, out, _ = self.build("kit", "--exclude", "part-bad", "bar-long")
        self.assertEqual(code, 0)
        path = os.path.join(out, "targets", "part-a__ours.json")
        data = self.read(out, "targets/part-a__ours.json")
        data["edges"][0]["mid_mm"] = [v + 7.0 for v in data["edges"][0]["mid_mm"]]
        with open(path, "w") as f:
            json.dump(data, f)
        manifest = self.read(out, "manifest.json")
        with contextlib.redirect_stdout(io.StringIO()):  # its lines would stay in the buffer of this process for a child that another test forks
            problems, _, _ = bk.check(out, manifest, type("A", (), {"max_mb": 190})())
        self.assertTrue(any("edge targets" in p for p in problems), problems)


if __name__ == "__main__":
    unittest.main()
