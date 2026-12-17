#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of truth_bench.py. The verdicts are tried on numbers (no kernel); with OpenCASCADE (and VTK, which comes with it), a
small part built here (a block with a through hole, a chamfer on the rim of the hole and a rounded edge) is compared with
itself (everything is recovered, whatever the scale, the turn or the place), with a copy whose hole is a prism of 48 sides
(the hole wall is 48 planes, the rim a chain of 48 edges, and a chamfer on one of them is a part of the chamfer), and with a
copy whose rim is not chamfered; the whole run is made with a stand-in for `solidify` that hands back a STEP file.

    venv/bin/python -m unittest discover -s scripts -p test_truth_bench.py     (from the repository root)
"""
import argparse
import json
import math
import os
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import truth_bench as tb  # noqa: E402  (importable without OpenCASCADE)


def read_json(path):
    with open(path) as f:
        return json.load(f)


def face(share, kind="plane", area=100.0, triangle=False):
    return {"share": share, "kind": kind, "area": area, "triangle": triangle}


class FaceVerdicts(unittest.TestCase):
    def test_one_clean_face_of_the_same_kind(self):
        self.assertEqual(tb.decide_face("cylinder", 100.0, [face(0.99, "cylinder", 104.0)], True, 1, False), ("recovered", 1))
        self.assertEqual(tb.decide_face("cylinder", 100.0, [face(0.99, "cylinder", 104.0)], False, 1, False), ("params", 1))
        self.assertEqual(tb.decide_face("cylinder", 100.0, [face(0.99, "freeform", 104.0)], True, 1, False), ("wrong_type", 1))

    def test_a_border_where_two_faces_are_tangent_is_not_a_loss(self):
        # the points along the border are nearest to either face: 20% of them, and the face of the result is still the face
        self.assertEqual(tb.decide_face("cylinder", 100.0, [face(0.8, "cylinder", 99.0), face(0.2, "plane", 5000.0)], True, 1, False), ("recovered", 1))

    def test_a_face_of_the_result_that_is_also_over_the_neighbours_is_merged(self):
        self.assertEqual(tb.decide_face("plane", 100.0, [face(0.99, "plane", 400.0)], True, 0, False)[0], "merged")
        self.assertEqual(tb.decide_face("plane", 100.0, [face(0.99, "plane", 130.0)], True, 1, False), ("merged", 1))  # too large
        self.assertEqual(tb.decide_face("plane", 100.0, [face(0.6, "plane", 100.0), face(0.3, "plane", 900.0)], True, 1, False)[0], "merged")

    def test_a_face_in_pieces(self):
        tris = [face(0.2, "plane", 20.0, True) for _ in range(5)]
        self.assertEqual(tb.decide_face("cylinder", 100.0, tris, False, 40, False), ("triangles", 40))
        halves = [face(0.5, "cylinder", 50.0), face(0.5, "cylinder", 50.0)]
        self.assertEqual(tb.decide_face("cylinder", 100.0, halves, False, 2, False), ("split_same", 2))
        mixed = [face(0.5, "plane", 50.0), face(0.5, "cone", 50.0)]
        self.assertEqual(tb.decide_face("cylinder", 100.0, mixed, False, 2, False), ("split_other", 2))
        self.assertEqual(tb.decide_face("cylinder", 100.0, [face(0.7, "cylinder", 70.0), face(0.3, "plane", 30.0)], True, 2, False)[0], "split_other")  # a big piece is not the face

    def test_nothing_near_is_missing(self):
        self.assertEqual(tb.decide_face("plane", 100.0, [], False, 0, False), ("missing", 0))
        self.assertEqual(tb.decide_face("plane", 100.0, [face(1.0)], True, 1, True), ("missing", 0))


class EdgeVerdicts(unittest.TestCase):
    lengths = {1: 10.0, 2: 5.0, 3: 5.0, 4: 30.0}

    def test_verdicts(self):
        near = lambda ids, d=0.0: ([d] * len(ids), ids)  # noqa: E731
        self.assertEqual(tb.decide_edge(*near([1] * 8), self.lengths, 10.0, 0.1, 1), ("unique", 1))
        self.assertEqual(tb.decide_edge(*near([2, 2, 2, 3, 3, 3]), self.lengths, 10.0, 0.1, 2), ("chain", 2))
        self.assertEqual(tb.decide_edge(*near([2, 2, 2, 3, 3, 3]), self.lengths, 10.0, 0.1, 7), ("chain", 7))  # pieces too short to be hit
        self.assertEqual(tb.decide_edge(*near([4] * 8), self.lengths, 10.0, 0.1, 0), ("merged", 1))
        self.assertEqual(tb.decide_edge(*near([1] * 8, 5.0), self.lengths, 10.0, 0.1, 0), ("absent", 0))
        self.assertEqual(tb.decide_edge([0.0] * 4 + [5.0] * 4, [1] * 8, self.lengths, 10.0, 0.1, 1), ("partial", 0))

    def test_what_became_of_a_chamfer(self):
        ok = lambda mm: {"ok": True, "chain_mm": mm}  # noqa: E731
        bad = {"ok": False, "chain_mm": None}
        self.assertEqual(tb.retention(ok(40.0), ok(40.0)), "kept")
        self.assertEqual(tb.retention(ok(40.0), ok(5.0)), "partial")
        self.assertEqual(tb.retention(ok(40.0), bad), "failed")
        self.assertEqual(tb.retention(ok(40.0), dict(bad, reason="timeout after 20 s")), "timeout")
        self.assertEqual(tb.retention(bad, ok(3.0)), "gained")
        self.assertEqual(tb.retention(bad, bad), "neither")


class Helpers(unittest.TestCase):
    def test_geometry(self):
        self.assertAlmostEqual(tb.angle([1, 0, 0], [0, 1, 0]), 90.0)
        self.assertAlmostEqual(tb.acute([0, 0, 1], [0, 0, -1]), 0.0)  # an axis has no sign
        self.assertAlmostEqual(tb.line_distance([3, 4, 9], [0, 0, 0], [0, 0, 2]), 5.0)
        self.assertAlmostEqual(tb.sample_counts({1: 90.0, 2: 10.0}, 100, 20)[1], 90)
        self.assertEqual(tb.sample_counts({1: 99.0, 2: 1.0}, 100, 20)[2], 20)


@unittest.skipUnless(tb.HAVE_OCC, "needs OpenCASCADE, numpy and VTK")
class Arguments(unittest.TestCase):
    def test_no_path_is_built_in_and_a_missing_one_is_named(self):
        def refused(*args):  # argparse stops with status 2 before anything is read
            p = subprocess.run([sys.executable, os.path.join(HERE, "truth_bench.py")] + list(args), stdout=subprocess.PIPE,
                               stderr=subprocess.STDOUT, universal_newlines=True)
            self.assertEqual(p.returncode, 2, p.stdout)
            return p.stdout
        self.assertIn("required: --bin, --work", refused("run"))
        self.assertIn("required: --work", refused("report"))
        self.assertIn("No models database: give --models", refused("features"))  # no database: code 2, as every script of the suite
        self.assertIn("No models database: give --models", refused("run", "--bin", "x", "--work", "y"))
        with open(os.path.join(HERE, "truth_bench.py")) as f:
            self.assertNotIn("/tmp/", f.read())  # no path of a machine in the script


class DatabaseParts(unittest.TestCase):
    """What the benchmark takes from the database and from the head of a STEP file (no kernel)."""

    def test_the_parts_are_the_cad_entries_with_their_mesh_and_the_selection_is_by_identifier_pattern_and_half(self):
        with tempfile.TemporaryDirectory() as folder:
            for name in ("a/one.step", "a/one.stl", "a/two.stp", "b/three.step", "b/loose.stl"):
                os.makedirs(os.path.join(folder, os.path.dirname(name)), exist_ok=True)
                open(os.path.join(folder, name), "wb").close()
            with open(os.path.join(folder, "models.json"), "w") as f:
                json.dump({"format": "solidify-models", "version": 1, "models": [{"file": "b/three.step", "set": "test"}]}, f)
            ns = lambda **k: argparse.Namespace(models=folder, refresh=False, set=None, parts=None, **k)  # noqa: E731
            parts = tb.database_parts(ns())
            self.assertEqual([p["id"] for p in parts], ["a/one", "a/two", "b/three"])  # CAD parts only: a mesh alone is not a part
            self.assertEqual([bool(p["mesh"]) for p in parts], [True, False, False])
            self.assertEqual([p["id"] for p in tb.database_parts(argparse.Namespace(models=folder, refresh=False, set=None, parts=["a/*"]))], ["a/one", "a/two"])
            self.assertEqual([p["id"] for p in tb.database_parts(argparse.Namespace(models=folder, refresh=False, set="test", parts=None))], ["b/three"])
            with self.assertRaises(SystemExit):
                tb.database_parts(argparse.Namespace(models=folder, refresh=False, set=None, parts=["nothing"]))

    def test_the_program_that_wrote_a_step_file_is_read_from_its_head(self):
        with tempfile.TemporaryDirectory() as folder:
            def head(text):
                path = os.path.join(folder, "x.step")
                with open(path, "w") as f:
                    f.write("ISO-10303-21;\nHEADER;\nFILE_NAME('x','',(''),(''),%s,'');\nENDSEC;\nDATA;\n" % text)
                return tb.cad_program(path)
            self.assertEqual(head("'ST-DEVELOPER v19.2','Autodesk Translation Framework v11.17'"), "Autodesk Fusion")
            self.assertEqual(head("'','SolidWorks 2020'"), "SolidWorks")
            self.assertEqual(head("'',''"), "unknown")


@unittest.skipUnless(tb.HAVE_OCC, "needs numpy")
class FreeFormTable(unittest.TestCase):
    def test_the_table_of_free_form_faces(self):
        face = lambda to_true, mesh, to_mesh, raw="BSplineSurface": {"face": 1, "raw": raw, "area": 10.0, "n": 64, "n_mesh": 90, "to_true": to_true,  # noqa: E731
                                                                  "mesh_to_true": mesh, "to_mesh": to_mesh}
        cases = [{"mode": "nurbs", "quality": "coarse", "freeform": [face([0.001, 0.002, 0.004], [0.02, 0.03, 0.04], [0.02, 0.03, 0.04]),
                                                                    face([0.03, 0.04, 0.05], [0.01, 0.02, 0.02], [0.01, 0.02, 0.02]),
                                                                    face([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0])]}]  # the third: a plane, no sagitta to compare with
        cell = tb.tally_freeform(cases)["nurbs"]["coarse"]["BSplineSurface"]
        self.assertEqual((cell["faces"], cell["closer"], len(cell["ratios"])), (3, 1, 2))  # the first is nearer the truth than the mesh, the second is not
        self.assertAlmostEqual(cell["max_to_true"], 0.05)
        text = "\n".join(tb.render_freeform(tb.tally_freeform(cases), ["nurbs"]))
        self.assertIn("BSplineSurface", text)
        self.assertIn("1/2", text)


@unittest.skipUnless(tb.HAVE_OCC, "needs OpenCASCADE, numpy and VTK")
class WithKernel(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.dir = tempfile.TemporaryDirectory()
        cls.truth_step = cls.write("truth", cls.part())

    @classmethod
    def tearDownClass(cls):
        cls.dir.cleanup()

    @staticmethod
    def part(sides=0, chamfered=True, scale=1.0, turn=0.0):
        """A block 30 x 20 x 8 with its vertical edge at the origin rounded (r 2), a hole of r 4 through it (a circle, or a prism
        of `sides` sides) and a chamfer of 1 mm on the upper rim of the hole."""
        from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
        from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakePolygon, BRepBuilderAPI_Transform
        from OCP.BRepFilletAPI import BRepFilletAPI_MakeChamfer, BRepFilletAPI_MakeFillet
        from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox, BRepPrimAPI_MakeCylinder, BRepPrimAPI_MakePrism
        from OCP.gp import gp_Ax1, gp_Ax2, gp_Dir, gp_Pnt, gp_Trsf, gp_Vec
        block = BRepPrimAPI_MakeBox(gp_Pnt(0, 0, 0), 30, 20, 8).Shape()
        rounding = BRepFilletAPI_MakeFillet(block)
        edges = tb.pe.sub_shapes(block, tb.TopAbs_EDGE)
        for i in range(1, edges.Extent() + 1):
            edge = tb.TopoDS.Edge(edges.FindKey(i))
            curve = tb.BRepAdaptor_Curve(edge)
            a, b = curve.Value(curve.FirstParameter()), curve.Value(curve.LastParameter())
            if abs(a.X()) < 1e-9 and abs(a.Y()) < 1e-9 and abs(b.X()) < 1e-9 and abs(b.Y()) < 1e-9:
                rounding.Add(2.0, edge)
        block = rounding.Shape()
        if sides:
            wire = BRepBuilderAPI_MakePolygon()
            for k in range(sides):
                wire.Add(gp_Pnt(15 + 4 * math.cos(2 * math.pi * k / sides), 10 + 4 * math.sin(2 * math.pi * k / sides), -1))
            wire.Close()
            hole = BRepPrimAPI_MakePrism(BRepBuilderAPI_MakeFace(wire.Wire()).Face(), gp_Vec(0, 0, 10)).Shape()
        else:
            hole = BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(15, 10, -1), gp_Dir(0, 0, 1)), 4, 10).Shape()
        part = BRepAlgoAPI_Cut(block, hole).Shape()
        if chamfered:
            rim = tb.pe.sub_shapes(part, tb.TopAbs_EDGE)
            maker = BRepFilletAPI_MakeChamfer(part)
            for i in range(1, rim.Extent() + 1):
                edge = tb.TopoDS.Edge(rim.FindKey(i))
                curve = tb.BRepAdaptor_Curve(edge)
                if abs(curve.Value(curve.FirstParameter()).Z() - 8) < 1e-9 and abs(curve.Value(curve.LastParameter()).Z() - 8) < 1e-9 \
                        and abs(curve.Value(curve.FirstParameter()).X() - 15) < 4.5 and abs(curve.Value(curve.FirstParameter()).Y() - 10) < 4.5:
                    maker.Add(1.0, edge)
            part = maker.Shape()
        move = gp_Trsf()
        move.SetRotation(gp_Ax1(gp_Pnt(0, 0, 0), gp_Dir(1, 2, 3)), turn)
        scaled = gp_Trsf()
        scaled.SetScale(gp_Pnt(0, 0, 0), scale)
        return BRepBuilderAPI_Transform(part, move.Multiplied(scaled), True).Shape()

    @classmethod
    def write(cls, name, shape):
        from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer
        path = os.path.join(cls.dir.name, name + ".step")
        writer = STEPControl_Writer()
        writer.Transfer(shape, STEPControl_AsIs)
        writer.Write(path)
        return path

    def compare(self, truth_path, result_path, chosen=(), **kw):
        truth = tb.load_truth(truth_path)
        tol = tb.LEN_TOL * truth["diag"]
        wanted = tb.edges_to_try(truth)
        cache = {tb.edge_key(truth, i): tb.chamfer_tests(truth["shape"], truth["maps"], i, 30) for i in chosen}
        return truth, wanted, tb.compare_case(truth, result_path, tol, wanted, list(chosen), cache, {}, argparse.Namespace(attempt_timeout=30))

    def counts(self, rows):
        out = {}
        for r in rows:
            out[r["verdict"]] = out.get(r["verdict"], 0) + 1
        return out

    def test_what_the_faces_of_the_part_are(self):
        truth = tb.load_truth(self.truth_step)
        classes = sorted(f["class"] for f in truth["faces"])
        self.assertEqual(classes.count("hole"), 1)  # the wall of the hole: a concave cylinder that goes all the way round
        self.assertEqual(classes.count("cone-in"), 1)  # the chamfer of its rim
        self.assertEqual(classes.count("fillet-cyl"), 1)  # the rounded edge, tangent to two planes
        self.assertEqual(classes.count("plane"), 6)
        self.assertEqual(truth["solids"], 1)

    def test_a_part_written_as_free_form_surfaces_is_still_made_of_planes_cylinders_and_cones(self):
        from OCP.BRepBuilderAPI import BRepBuilderAPI_NurbsConvert
        path = self.write("nurbs", BRepBuilderAPI_NurbsConvert(self.part(), True).Shape())
        truth = tb.load_truth(path)
        self.assertEqual({f["raw"] for f in truth["faces"]}, {"BSplineSurface"})  # as the file has them
        self.assertEqual(sorted(f["class"] for f in truth["faces"]), sorted(f["class"] for f in tb.load_truth(self.truth_step)["faces"]))
        self.assertTrue(all(f["canonical"] for f in truth["faces"]))
        hole = next(f for f in truth["faces"] if f["class"] == "hole")
        self.assertAlmostEqual(math.degrees(hole["extent"]), 360.0, delta=0.5)
        self.assertAlmostEqual(hole["params"]["r"], 4.0, places=6)
        _, _, case = self.compare(path, self.truth_step)  # the analytic part is what the result should be
        self.assertEqual(self.counts(case["faces"]), {"recovered": 9})
        _, _, case = self.compare(self.truth_step, path)  # and a result written as B-splines is not: its faces are of another kind
        self.assertEqual(self.counts(case["faces"]), {"wrong_type": 9})

    def test_a_part_compared_with_itself_is_recovered_whatever_the_scale_the_turn_or_the_place(self):
        for scale, turn in ((1.0, 0.0), (0.1, 0.0), (10.0, 0.0), (1.0, 0.9), (1.0, 2.3)):
            path = self.write("same", self.part(scale=scale, turn=turn))
            _, wanted, case = self.compare(path, path)
            self.assertEqual(self.counts(case["faces"]), {"recovered": 9}, (scale, turn))
            self.assertEqual({e["verdict"] for e in case["edges"]}, {"unique"}, (scale, turn))
            self.assertEqual(len(case["edges"]), len(wanted))
            self.assertTrue(case["result"]["valid"])
            self.assertAlmostEqual(case["result"]["volume_ratio"], 1.0, 4)

    def test_a_hole_that_is_a_prism_is_a_hole_wall_in_pieces_and_a_chain_of_edges(self):
        result = self.write("prism", self.part(sides=48))
        truth, _, case = self.compare(self.truth_step, result)
        by_class = {f["class"]: f for f in case["faces"]}
        self.assertEqual(by_class["hole"]["verdict"], "split_other")
        self.assertGreaterEqual(by_class["hole"]["k"], 48)
        self.assertEqual(by_class["plane"]["verdict"], "recovered")
        self.assertEqual(by_class["fillet-cyl"]["verdict"], "recovered")
        circles = [e for e in case["edges"] if e["kind"] == "circle" and "hole" in e["classes"]]
        self.assertTrue(circles)
        self.assertTrue(all(e["verdict"] == "chain" and e["k"] >= 48 for e in circles), circles)
        self.assertTrue(all("line" in e["result_kinds"] for e in circles))

    def test_a_rim_that_is_not_chamfered_leaves_the_chamfer_missing(self):
        result = self.write("plain", self.part(chamfered=False))
        _, _, case = self.compare(self.truth_step, result)
        by_class = {f["class"]: f for f in case["faces"]}
        self.assertIn(by_class["cone-in"]["verdict"], ("missing", "merged"))
        self.assertEqual(by_class["hole"]["verdict"], "merged" if by_class["hole"]["verdict"] == "merged" else "recovered")

    @unittest.skipUnless(hasattr(os, "fork"), "needs fork")
    def test_a_chamfer_on_one_edge_of_a_chain_is_a_part_of_the_chamfer(self):
        truth = tb.load_truth(self.truth_step)
        circles = sorted(i for i, e in tb.edges_to_try(truth).items() if e["kind"] == "circle" and "plane" in e["classes"] and "cone-in" in e["classes"])
        self.assertTrue(circles)
        _, _, same = self.compare(self.truth_step, self.truth_step, circles[:1])
        self.assertEqual(same["chamfer"][0]["sizes"]["1"]["status"], "kept")
        result = self.write("prism2", self.part(sides=48, chamfered=False))
        _, _, case = self.compare(self.truth_step, result, circles[:1])
        status = case["chamfer"][0]["sizes"]["1"]["status"]
        self.assertIn(status, ("partial", "failed"))  # a piece of the rim, or none: never the whole of it

    def test_a_free_form_face_is_measured_against_the_truth_and_against_the_mesh(self):
        from OCP.BRepBuilderAPI import BRepBuilderAPI_NurbsConvert
        mesh = self.part()
        tb.mesh_shape(mesh, 0.2, 0.5)  # a coarse mesh (the part is 37 mm across)
        stl = os.path.join(tempfile.mkdtemp(dir=self.dir.name), "coarse.stl")
        tb.write_stl(mesh, stl)
        result = self.write("exact-bsplines", BRepBuilderAPI_NurbsConvert(self.part(), True).Shape())  # the part, every face a B-spline: on the true surfaces
        truth = tb.load_truth(self.truth_step)
        case = tb.compare_case(truth, result, tb.LEN_TOL * truth["diag"], tb.edges_to_try(truth), [], {}, {}, argparse.Namespace(attempt_timeout=30), stl)
        faces = case["freeform"]
        self.assertEqual(len(faces), 9)  # every face of the result is free-form here
        self.assertTrue(all(f["raw"] == "BSplineSurface" and f["n"] >= 64 for f in faces))
        self.assertLess(max(f["to_true"][2] for f in faces), 1e-3)  # they are on the truth (to the fineness of the reference mesh)
        curved = [f for f in faces if f["mesh_to_true"] and f["mesh_to_true"][0] > 0.005]  # the faces where the mesh is off the surface
        self.assertEqual(len(curved), 3)  # the hole, its chamfer and the rounded edge
        for f in curved:
            self.assertLess(f["to_true"][0], 0.05 * f["mesh_to_true"][0])  # nearer the truth than the mesh by far
            self.assertGreater(f["to_mesh"][2], 0.005)  # and away from the mesh between its corners
        planes = [f for f in faces if f["mesh_to_true"] and f["mesh_to_true"][0] < 1e-4]
        self.assertEqual(len(planes), 6)  # a plane is on the mesh: nothing to compare with
        nothing = tb.compare_case(truth, result, tb.LEN_TOL * truth["diag"], tb.edges_to_try(truth), [], {}, {}, argparse.Namespace(attempt_timeout=30))
        self.assertNotIn("freeform", nothing)  # without the STL there is no comparison

    def test_the_mesh_of_the_database_is_put_on_the_part_and_compared_in_its_own_frame(self):
        from OCP.BRepBuilderAPI import BRepBuilderAPI_Transform
        from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox
        from OCP.gp import gp_Ax1, gp_Dir, gp_Pnt, gp_Trsf, gp_Vec
        folder = tempfile.mkdtemp(dir=self.dir.name)
        files = os.path.join(folder, "files")
        os.makedirs(files)
        shutil.copy(self.truth_step, os.path.join(files, "p2.step"))
        part = {"id": "a/p2", "path": os.path.join(files, "p2.step"), "mesh": os.path.join(files, "p2.stl")}  # the id has a folder: the work folder must stay flat
        turn, shift = gp_Trsf(), gp_Trsf()
        turn.SetRotation(gp_Ax1(gp_Pnt(0, 0, 0), gp_Dir(0.3, 0.5, 1.0)), 2.0)  # the part as the mesh of the database has it: turned about a skew axis and moved
        shift.SetTranslation(gp_Vec(120.0, -40.0, 15.0))
        moved = BRepBuilderAPI_Transform(self.part(), shift.Multiplied(turn), True).Shape()
        tb.mesh_shape(moved, 1e-3, 0.3)
        tb.write_stl(moved, part["mesh"])
        moved_step = self.write("moved", moved)
        fake = os.path.join(folder, "solidify")
        with open(fake, "w") as f:  # `solidify convert IN -o OUT --overwrite`: hands back the STEP file of the part where the STL has it
            f.write('#!/bin/sh\ncp "%s" "$4"\necho "Wrote $4: 1 solid(s), 9 faces (6 planar)"\n' % moved_step)
        os.chmod(fake, os.stat(fake).st_mode | stat.S_IXUSR)
        args = argparse.Namespace(work=os.path.join(folder, "work"), bin=fake, qualities=["repo"], modes=["default"], chamfer=0,
                                  timeout=60, attempt_timeout=30, force=False, max_triangles=10 ** 6)
        tb.run_part(part, args, say=lambda text: None)
        case = read_json(os.path.join(args.work, "a__p2", "repo-default.json"))
        self.assertEqual((case["part"], case["cad"]), ("a/p2", "unknown"))
        self.assertLess(case["registration"]["rms_over_diagonal"], tb.FIT)
        self.assertEqual(self.counts(case["faces"]), {"recovered": 9})
        self.assertTrue(all(f["tri"] is None for f in case["faces"]))  # the triangles of the mesh on a face are not known for an STL we did not make
        tb.mesh_shape(self.part(), 1e-3, 0.3)  # an STL that is another part is refused, and the case says so
        other = BRepPrimAPI_MakeBox(gp_Pnt(0, 0, 0), 55, 20, 6).Shape()
        tb.mesh_shape(other, 1e-3, 0.3)
        tb.write_stl(other, part["mesh"])
        args.force = True
        tb.run_part(part, args, say=lambda text: None)
        self.assertIn("the mesh is not on the part", read_json(os.path.join(args.work, "a__p2", "repo-default.json"))["error"])

    def test_a_whole_run_with_a_stand_in_for_the_converter(self):
        folder = tempfile.mkdtemp(dir=self.dir.name)
        files = os.path.join(folder, "files")
        os.makedirs(files)
        with open(self.truth_step, "rb") as a, open(os.path.join(files, "p1.step"), "wb") as b:
            b.write(a.read())
        part = {"id": "p1", "path": os.path.join(files, "p1.step"), "mesh": None}
        fake = os.path.join(folder, "solidify")
        with open(fake, "w") as f:  # `solidify convert IN -o OUT --overwrite`: hands back the true STEP file
            f.write('#!/bin/sh\ncp "%s" "$4"\necho "Wrote $4: 1 solid(s), 9 faces (6 planar)"\n' % self.truth_step)
        os.chmod(fake, os.stat(fake).st_mode | stat.S_IXUSR)
        work = os.path.join(folder, "work")
        args = argparse.Namespace(work=work, bin=fake, qualities=["coarse", "fine"], modes=["default"], chamfer=1, timeout=60,
                                  attempt_timeout=30, force=False, max_triangles=10 ** 6)
        said = []
        tb.run_part(part, args, say=said.append)
        self.assertEqual(sorted(n for n in os.listdir(os.path.join(work, "p1")) if n.endswith(".json")), ["coarse-default.json", "fine-default.json", "true.json"])
        coarse, fine = (read_json(os.path.join(work, "p1", "%s-default.json" % q)) for q in ("coarse", "fine"))
        self.assertEqual(coarse["convert"]["faces"], 9)
        self.assertEqual(self.counts(fine["faces"]), {"recovered": 9})
        self.assertGreater(fine["stl_triangles"], coarse["stl_triangles"])  # a finer mesh has more triangles
        again = []
        tb.run_part(part, args, say=again.append)  # what is there is not made again
        self.assertEqual(again, [])
        out = []
        tb.report(work, os.path.join(folder, "baseline.json"), 3, say=out.append)
        self.assertTrue(any(line.startswith("hole") and "100%" in line for line in out))
        data = read_json(os.path.join(folder, "baseline.json"))
        self.assertEqual(data["format"], "solidify-truth-baseline")
        self.assertEqual(data["cases"], 2)
        self.assertEqual(data["worst"]["default"], [])  # everything is recovered
        other = os.path.join(folder, "solidify-other")  # a mode may be made by another converter, and `nurbs-...` is `--nurbs`
        with open(other, "w") as f:
            f.write('#!/bin/sh\ncp "%s" "$4"\necho "$@" > "$4.arguments"\necho "Wrote $4: 1 solid(s), 9 faces (6 planar)"\n' % self.truth_step)
        os.chmod(other, os.stat(other).st_mode | stat.S_IXUSR)
        args.max_triangles, args.force, args.qualities, args.modes, args.mode_bin = 10 ** 6, False, ["coarse"], ["nurbs-x"], {"nurbs-x": other}
        tb.run_part(part, args, say=lambda text: None)
        made = read_json(os.path.join(work, "p1", "coarse-nurbs-x.json"))
        self.assertEqual(made["binary"], other)
        with open(os.path.join(work, "p1", "coarse-nurbs-x.step.arguments")) as f:
            self.assertIn("--nurbs", f.read())
        args.modes, args.mode_bin = ["blends"], {"blends": other}
        tb.run_part(part, args, say=lambda text: None)
        with open(os.path.join(work, "p1", "coarse-blends.step.arguments")) as f:
            self.assertIn("--blends", f.read())
        args.max_triangles, args.force, args.qualities, args.modes, args.mode_bin = 10, True, ["coarse", "fine"], ["default"], {}
        # a mesh of more triangles than the limit is not converted: the case says so
        tb.run_part(part, args, say=lambda text: None)
        self.assertIn("not run: ", read_json(os.path.join(work, "p1", "coarse-default.json"))["error"])


if __name__ == "__main__":
    unittest.main()
