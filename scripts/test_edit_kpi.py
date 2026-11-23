#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of edit_kpi.py. Without OpenCASCADE: the sample, the classes, the tallies and the residual, the pool of processes (with a fake
that does no geometry: every edge once, the same numbers for 1 and 3 workers, a crash tried again, a crash twice counted as lost) and the
uncertainty read from a STEP file. With it: a plate with rounded corners and two holes (every edge goes through a 1 mm chamfer and none
through a 20 mm one, by class), a prism whose ends are triangles (the class `triangle`), the same plate moved, turned about a skew axis
and scaled by 0.1 and 10 with the sizes scaled with it (the same numbers by class), a bar of two boxes fused (the union takes the faces back
to six, valid, the same volume), and the pool at 1 and 2 workers on a real file.

    venv/bin/python -m unittest discover -s scripts -p test_edit_kpi.py     (from the repository root)
"""
import math
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import edit_kpi as ek  # noqa: E402  (importable without OpenCASCADE)

OCC = ek.pe.HAVE_OCC and hasattr(os, "fork")


def result(ok, done=None, fixable=False, w=1.0, length=1.0, reason="not done (the kernel gives no reason)"):
    done = ok if done is None else done
    out = {"ok": ok, "done": done, "w": w, "length": length}
    if fixable:
        out["fixable"] = True
    if not ok:
        out["reason"] = reason
    return out


def record(edge, ok, nb="plane-plane", kind="line", widths=(5.0, 5.0), chain=None, length=10.0):
    return {"edge": edge, "kind": kind, "nb": nb, "length": length, "w": 1.0, "faces": [{"width": widths[0]}, {"width": widths[1]}],
            "chain": chain or {"ok": True, "edges": 1, "triangles": 0, "classes": {"plane": 2}, "min_width": min(widths)},
            "tests": {"chamfer1": result(ok)}}


class PureTests(unittest.TestCase):
    def test_sample_is_deterministic_nested_and_depends_on_the_seed(self):
        rows = [(i, "line", None) for i in range(200)]
        small, big = ek.pick(rows, 10, 1), ek.pick(rows, 30, 1)
        self.assertEqual(small, ek.pick(rows, 10, 1))
        self.assertTrue(set(small) <= set(big))
        self.assertNotEqual(small, ek.pick(rows, 10, 2))
        self.assertEqual(ek.pick(rows, 0, 1), rows)  # 0 = all of them, in edge order
        self.assertEqual(len(ek.pick(rows[:5], 10, 1)), 5)

    def test_classes_and_reasons(self):
        self.assertEqual(ek.neighbours("cylinder", "plane"), "plane-cylinder")
        self.assertEqual(ek.neighbours("torus", "cone"), "cone-torus")
        self.assertEqual(ek.neighbours("plane", "triangle"), "triangle")
        self.assertEqual(ek.neighbours("triangle", "triangle"), "triangle")
        self.assertEqual(ek.reason_key("timeout after 30 s"), ek.reason_key("timeout after 60.5 s"))
        self.assertNotEqual(ek.reason_key("not done"), ek.reason_key("timeout after 30 s"))
        self.assertEqual(ek.quartiles([1, 2, 3, 4, 5]), (2.0, 3.0, 4.0))
        self.assertIsNone(ek.quartiles([]))

    def test_tally_counts_and_the_three_rates(self):
        rows = [result(True, w=1.0, length=10), result(False, done=True, fixable=True, w=0.5, length=30),
                result(False, done=True, w=0.5, length=10), result(False, w=1.0, length=50)]
        t = ek.tally(rows)
        self.assertEqual((t["tried"], t["ok"], t["invalid"], t["fixable"], t["failed"]), (4, 1, 2, 1, 1))
        self.assertEqual(t["pct"], 25.0)
        self.assertEqual(t["chain_pct"], round(100 * 1.0 / 3.0, 1))  # every chain once: 1 of 3
        self.assertEqual(t["length_pct"], 10.0)  # 10 mm of 100
        self.assertIsNone(ek.tally([])["pct"])

    def test_residual_goes_from_triangles_to_thin_faces_to_chains(self):
        chain = lambda **kw: dict({"ok": True, "edges": 1, "triangles": 0, "classes": {"plane": 2}, "min_width": 5.0, "end_classes": {}, "end_min_width": None}, **kw)  # noqa: E731
        self.assertEqual(ek.residual(record(1, False, nb="triangle"), 1.0), ek.RESIDUALS[0])
        self.assertEqual(ek.residual(record(1, False, chain=chain(classes={"plane": 1, "triangle": 2})), 1.0), ek.RESIDUALS[1])
        self.assertEqual(ek.residual(record(1, False, chain=chain(end_classes={"triangle": 1})), 1.0), ek.RESIDUALS[1])  # a triangle at a vertex
        self.assertEqual(ek.residual(record(1, False, widths=(0.5, 5.0)), 1.0), ek.RESIDUALS[2])  # narrower than the chamfer
        self.assertEqual(ek.residual(record(1, False, widths=(1.9, 5.0)), 1.0), ek.RESIDUALS[2])  # but not as wide as twice the chamfer
        self.assertEqual(ek.residual(record(1, False, chain=chain(min_width=0.5)), 1.0), ek.RESIDUALS[2])  # narrow along the chain
        self.assertEqual(ek.residual(record(1, False, chain=chain(end_min_width=1.5)), 1.0), ek.RESIDUALS[2])  # narrow at a vertex of the chain
        self.assertEqual(ek.residual(record(1, False, chain=chain(end_min_width=2.5)), 1.0), ek.RESIDUALS[4])
        self.assertEqual(ek.residual(record(1, False, chain=chain(edges=7)), 1.0), ek.RESIDUALS[3])
        self.assertEqual(ek.residual(record(1, False), 1.0), ek.RESIDUALS[4])
        self.assertEqual(ek.residual(record(1, False, widths=(0.5, 5.0)), 0.2), ek.RESIDUALS[4])  # the same face holds a 0.2 mm chamfer

    def test_summary_by_class_with_lost_edges_left_out(self):
        dirty = {"ok": True, "edges": 1, "triangles": 2, "classes": {"triangle": 2}, "min_width": 5.0}
        records = [record(1, True), record(2, False, nb="triangle", kind="polyline", chain=dirty), record(3, False, nb="triangle", kind="polyline", chain=dirty),
                   record(4, True, nb="plane-cylinder", kind="circle"), {"edge": 5, "kind": "line", "nb": "plane-plane", "length": 1, "w": 1, "faces": [], "tests": None}]
        s = ek.summarize(records, ["chamfer1"], 1.0)
        self.assertEqual((s["tried"], s["lost"]), (4, 1))
        self.assertEqual((s["all"]["chamfer1"]["tried"], s["all"]["chamfer1"]["ok"]), (4, 2))
        self.assertEqual(s["by_neighbours"]["triangle"]["chamfer1"]["ok"], 0)
        self.assertEqual(s["by_neighbours"]["plane-cylinder"]["chamfer1"]["pct"], 100.0)
        self.assertEqual(s["by_kind"]["polyline"]["chamfer1"]["tried"], 2)
        self.assertEqual(s["failures"]["chamfer1"], {"not done (the kernel gives no reason)": 2})
        self.assertEqual(s["residual"]["by_category"], {ek.RESIDUALS[0]: 2})
        self.assertEqual(s["all"]["clean"]["ok"], 2)  # the two with a chain of one edge and no triangle along it

    def test_uncertainty_is_read_from_the_file(self):
        with tempfile.TemporaryDirectory() as folder:
            for name, text, expected in (("one", "#20=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(0.0025),#17,\n  'distance_accuracy_value','x');", 0.0025),
                                         ("two", "#9=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#1,'a','b');\n"
                                                 "#20=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(8.6E-03),#17,'a','b');", 0.0086),
                                         ("none", "#1=CARTESIAN_POINT('',(0.,0.,0.));", None)):
                path = os.path.join(folder, name + ".step")
                with open(path, "w") as f:
                    f.write(text)
                self.assertEqual(ek.declared_uncertainty(path), expected)


# A fake of the geometry: the prepare of a job gives 7 edges, the chunk of some edges says every odd edge goes through.
CRASH_ONCE = []  # a file name: the chunk that holds edge 3 dies when the file does not exist yet, then writes it


def fake_work(item):
    if item["kind"] == "prepare":
        records = [{"edge": i, "kind": "line", "nb": "plane-plane", "length": 1.0 + i, "bend": 90.0, "faces": [{"width": 5.0}, {"width": 5.0}]} for i in range(1, 8)]
        return {"meta": {"faces": 10, "edges": 30, "valid": True, "uncertainty": None, "candidates": 7, "candidate_edges": list(range(1, 8)), "by_kind": {"line": 7}},
                "path": item["job"]["file"], "records": records}
    edges = [r["edge"] for r in item["records"]]
    if 3 in edges and CRASH_ONCE and (CRASH_ONCE[0] == "always" or not os.path.exists(CRASH_ONCE[0])):
        if CRASH_ONCE[0] != "always":
            open(CRASH_ONCE[0], "w").close()
        os._exit(1)
    return {"edges": [{"edge": e, "chain": {"ok": True, "members": [e], "edges": 1, "triangles": 0, "classes": {"plane": 2}, "min_width": 5.0},
                       "tests": {"chamfer1": {"ok": e % 2 == 1, "done": e % 2 == 1, **({} if e % 2 else {"reason": "not done"})}}} for e in edges]}


@unittest.skipUnless(hasattr(os, "fork"), "needs fork")
class PoolTests(unittest.TestCase):
    def options(self, workers):
        o = ek.options(["a.step", "b.step", "--workers", str(workers), "--sizes", "1", "--quiet"])
        o.workdir = None
        return o

    def test_pool_runs_every_item_once_and_calls_back_for_more(self):
        seen = []

        def on_done(item, res):
            seen.append((item["n"], res["twice"]))
            return [{"n": item["n"] + 10}] if item["n"] < 3 else []

        for workers in (1, 3):
            seen.clear()
            ek.run_pool([{"n": i} for i in range(6)], lambda item: {"twice": 2 * item["n"]}, workers, on_done)
            self.assertEqual(sorted(seen), sorted([(i, 2 * i) for i in range(6)] + [(i + 10, 2 * i + 20) for i in range(3)]))

    def test_pool_reports_a_crash_and_an_exception_as_results(self):
        out = {}
        work = lambda item: os._exit(1) if item["n"] == 1 else {"x": 1 // (item["n"] - 2)}  # noqa: E731
        ek.run_pool([{"n": i} for i in range(4)], work, 2, lambda item, res: out.update({item["n"]: res}) or [])
        self.assertIn("crash", out[1]["error"])
        self.assertIn("ZeroDivisionError", out[2]["error"])
        self.assertEqual(out[3], {"x": 1})

    def run_fake(self, workers):
        runs = ek.measure(["a.step", "b.step"], self.options(workers), work=fake_work)
        self.assertEqual([r["file"] for r in runs], ["a.step", "b.step"])
        return runs

    def test_the_report_does_not_depend_on_the_number_of_workers(self):
        del CRASH_ONCE[:]
        one, three = self.run_fake(1), self.run_fake(3)
        for run in one + three:
            self.assertEqual([r["edge"] for r in run["records"]], list(range(1, 8)))  # every edge once
            self.assertEqual((run["summary"]["tried"], run["summary"]["all"]["chamfer1"]["ok"]), (7, 4))
        self.assertEqual([r["summary"] for r in one], [r["summary"] for r in three])

    def test_a_crash_is_tried_again_and_two_are_lost(self):
        with tempfile.TemporaryDirectory() as folder:
            CRASH_ONCE[:] = [os.path.join(folder, "died")]
            for run in self.run_fake(2):
                self.assertEqual(run["summary"]["lost"], 0)  # the second try gave the numbers
            CRASH_ONCE[:] = ["always"]
            for run in self.run_fake(2):
                self.assertGreaterEqual(run["summary"]["lost"], 1)  # the chunk with edge 3 never answered: its edges are lost, not failed
                self.assertEqual(run["summary"]["tried"] + run["summary"]["lost"], 7)
            del CRASH_ONCE[:]


def write_step(shape, path):
    from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer

    writer = STEPControl_Writer()
    writer.Transfer(shape, STEPControl_AsIs)
    writer.Write(path)


def plate():
    """A 40 x 30 x 12 plate with the vertical edges rounded (r 2) and two through holes (r 3 and r 5)."""
    from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
    from OCP.BRepFilletAPI import BRepFilletAPI_MakeFillet
    from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox, BRepPrimAPI_MakeCylinder
    from OCP.gp import gp_Ax2, gp_Dir, gp_Pnt

    block = BRepPrimAPI_MakeBox(40, 30, 12).Shape()
    maker = BRepFilletAPI_MakeFillet(block)
    edges = ek.pe.sub_shapes(block, ek.TopAbs_EDGE)
    for i in range(1, edges.Extent() + 1):
        edge = ek.TopoDS.Edge(edges.FindKey(i))
        curve = ek.BRepAdaptor_Curve(edge)
        if curve.GetType().name.endswith("Line") and abs(curve.Line().Direction().Z()) > 0.99:
            maker.Add(2.0, edge)
    shape = maker.Shape()
    for x, r in ((10, 3), (28, 5)):
        shape = BRepAlgoAPI_Cut(shape, BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(x, 15, -1), gp_Dir(0, 0, 1)), r, 14).Shape()).Shape()
    return shape


def moved(shape, scale=1.0, turn=0.0, shift=(0, 0, 0)):
    from OCP.BRepBuilderAPI import BRepBuilderAPI_Transform
    from OCP.gp import gp_Ax1, gp_Dir, gp_Pnt, gp_Trsf, gp_Vec

    out = BRepBuilderAPI_Transform(shape, _scaling(scale), True).Shape()
    if turn:
        rotation = gp_Trsf()
        rotation.SetRotation(gp_Ax1(gp_Pnt(3, -2, 5), gp_Dir(1, 2, 3)), turn)  # a skew axis
        out = BRepBuilderAPI_Transform(out, rotation, True).Shape()
    translation = gp_Trsf()
    translation.SetTranslation(gp_Vec(*shift))
    return BRepBuilderAPI_Transform(out, translation, True).Shape()


def _scaling(scale):
    from OCP.gp import gp_Pnt, gp_Trsf

    t = gp_Trsf()
    t.SetScale(gp_Pnt(0, 0, 0), scale)
    return t


def numbers(run):
    """What must not depend on where the part sits, how it is turned or its scale: faces, candidates, and tried/ok for every class and test."""
    s = run["summary"]
    pairs = lambda counts: [(c["tried"], c["ok"]) for c in counts.values()]  # noqa: E731  (by position: the names of the tests carry the sizes)
    return {"faces": run["meta"]["faces"], "candidates": run["meta"]["candidates"], "all": pairs(s["all"]),
            "kind": {k: pairs(v) for k, v in s["by_kind"].items()}, "nb": {k: pairs(v) for k, v in s["by_neighbours"].items()}}


@unittest.skipUnless(OCC, "needs OpenCASCADE and fork")
class PlateTests(unittest.TestCase):
    def measure(self, shape, sizes=(1.0, 20.0), min_length=2.0, workers=2, extra=()):
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "part.step")
            write_step(shape, path)
            o = ek.options([path, "--workers", str(workers), "--sizes", ",".join(repr(s) for s in sizes), "--min-length", repr(min_length), "--timeout", "60", "--quiet", *extra])
            o.workdir = folder
            self.o = o
            return ek.measure([path], o)

    def test_every_edge_of_the_plate_takes_1mm_and_none_takes_20mm(self):
        (run,) = self.measure(plate())
        s = run["summary"]
        self.assertTrue(run["meta"]["valid"])
        self.assertEqual(run["meta"]["candidates"], 20)  # two outlines of 4 lines and 4 arcs, four rims of holes (the seams have one face)
        self.assertEqual(run["meta"]["by_kind"], {"circle": 4 + 8, "line": 8})
        self.assertEqual((s["all"]["chamfer1"]["tried"], s["all"]["chamfer1"]["ok"]), (20, 20))
        self.assertEqual(s["all"]["chamfer20"]["ok"], 0)  # 20 mm does not fit in a plate 12 mm thick
        self.assertEqual(s["all"]["clean"]["tried"], 20)
        self.assertEqual(sorted(s["by_neighbours"]), ["plane-cylinder", "plane-plane"])
        self.assertEqual(s["by_kind"]["circle"]["chamfer1"]["pct"], 100.0)
        self.assertEqual(s["failures"]["chamfer1"], {})
        self.assertEqual(s["residual"]["failed"], 0)

    def test_numbers_do_not_change_when_the_part_is_moved_turned_or_scaled(self):
        base = numbers(self.measure(plate())[0])
        for scale in (0.1, 10.0):
            (run,) = self.measure(moved(plate(), scale, 0.7, (1e3 * scale, -2e3 * scale, 5e2 * scale)), sizes=(1.0 * scale, 20.0 * scale), min_length=2.0 * scale)
            self.assertEqual(numbers(run), base, "scale %g" % scale)
        self.assertEqual(numbers(self.measure(moved(plate(), 1.0, 2.1, (0.5, 0.25, -7)))[0]), base)  # turned about a skew axis, moved

    def test_the_chain_knows_the_narrow_face_at_its_end(self):
        from OCP.BRepFilletAPI import BRepFilletAPI_MakeChamfer
        from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox

        block = BRepPrimAPI_MakeBox(20, 20, 10).Shape()
        maker = BRepFilletAPI_MakeChamfer(block)
        edges = ek.pe.sub_shapes(block, ek.TopAbs_EDGE)
        for i in range(1, edges.Extent() + 1):
            curve = ek.BRepAdaptor_Curve(ek.TopoDS.Edge(edges.FindKey(i)))
            if curve.GetType().name.endswith("Line") and abs(curve.Line().Direction().Z()) > 0.99 and curve.Value(0).X() < 1 and curve.Value(0).Y() < 1:
                maker.Add(0.3, ek.TopoDS.Edge(edges.FindKey(i)))  # the vertical edge at the origin: a strip 0.42 mm wide
        (run,) = self.measure(maker.Shape(), sizes=(1.0,))
        ends = sorted(r["chain"]["end_min_width"] for r in run["records"] if r["chain"].get("end_min_width") is not None)
        self.assertLess(ends[0], 0.5)  # the edges that end on the strip see it
        self.assertGreater(ends[-1], 5.0)  # the others see only big faces
        self.assertEqual(sum(1 for w in ends if w < 0.5), 4)  # two edges of the top outline and two of the bottom one meet the strip

    def test_the_fillet_is_measured_as_well_when_asked(self):
        from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox

        (run,) = self.measure(BRepPrimAPI_MakeBox(20, 20, 10).Shape(), sizes=(1.0,), extra=("--ops", "chamfer,fillet"))
        counts = run["summary"]["all"]
        self.assertEqual([(counts[t]["tried"], counts[t]["ok"]) for t in ("chamfer1", "fillet1")], [(12, 12), (12, 12)])

    def test_the_pool_gives_the_same_numbers_with_one_worker_and_two(self):
        self.assertEqual(numbers(self.measure(plate(), workers=1)[0]), numbers(self.measure(plate(), workers=2)[0]))

    def test_the_ends_of_a_prism_are_triangles(self):
        from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakePolygon
        from OCP.BRepPrimAPI import BRepPrimAPI_MakePrism
        from OCP.gp import gp_Pnt, gp_Vec

        polygon = BRepBuilderAPI_MakePolygon(gp_Pnt(0, 0, 0), gp_Pnt(20, 0, 0), gp_Pnt(10, 17, 0), True)
        prism = BRepPrimAPI_MakePrism(BRepBuilderAPI_MakeFace(polygon.Wire()).Face(), gp_Vec(0, 0, 15)).Shape()
        (run,) = self.measure(prism, sizes=(1.0,))
        classes = sorted(r["nb"] for r in run["records"])
        self.assertEqual(classes, ["plane-plane"] * 3 + ["triangle"] * 6)  # the three sides meet in plane-plane edges, the ends in triangle ones
        self.assertEqual(run["summary"]["residual"]["failed"], 0)

    def test_the_union_of_a_bar_in_two_parts_gives_back_its_six_faces(self):
        from OCP.BRepAlgoAPI import BRepAlgoAPI_Fuse
        from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox
        from OCP.gp import gp_Pnt

        bar = BRepAlgoAPI_Fuse(BRepPrimAPI_MakeBox(20, 10, 10).Shape(), BRepPrimAPI_MakeBox(gp_Pnt(20, 0, 0), 20, 10, 10).Shape()).Shape()
        plain, union = self.measure(bar, sizes=(1.0,), extra=("--unify", "--unify-tol", "1", "--unify-angle", "1e-3"))
        self.assertEqual((plain["meta"]["faces"], union["meta"]["faces"]), (10, 6))
        info = union["meta"]["unify"]
        self.assertTrue(info["valid"] and info["kept"])
        self.assertLess(abs(info["volume_rel"]), 1e-9)
        self.assertEqual(union["summary"]["all"]["chamfer1"]["pct"], 100.0)
        self.assertIn("faces plane-plane", ek.render(plain))
        text = ek.render(union)
        self.assertIn("union: 10 -> 6 faces", text)
        self.assertIn("all, every chain once", text)
        table = ek.render_summary([plain, union], self.o)
        self.assertIn("as is", table)
        self.assertIn("unify 1x 0.001", table)


if __name__ == "__main__":
    unittest.main()
