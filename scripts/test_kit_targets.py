#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of kit_targets.py on shapes made here (a box, a cylinder that a cone leaves by 0.005 and by 0.05 degrees, a prism against the
cylinder it stands for), at three sizes and turned: they need OpenCASCADE and skip without it.

    python3 -m unittest discover -s scripts -p test_kit_targets.py     (from the repository root)
"""
import collections
import contextlib
import io
import json
import os
import sys
import tempfile
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import fusion_classes as fcl  # noqa: E402
import kit_targets as kt  # noqa: E402
import test_fusion_classes as tfc  # noqa: E402

if fcl.HAVE_OCC:
    import numpy as np
    from OCP.BRep import BRep_Tool
    from OCP.BRepAdaptor import BRepAdaptor_Curve
    from OCP.BRepBuilderAPI import BRepBuilderAPI_Copy, BRepBuilderAPI_NurbsConvert
    from OCP.BRepFilletAPI import BRepFilletAPI_MakeFillet
    from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox, BRepPrimAPI_MakeCylinder
    from OCP.BRepTools import BRepTools_ReShape
    from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer
    from OCP.TopAbs import TopAbs_EDGE
    from OCP.TopExp import TopExp_Explorer
    from OCP.TopoDS import TopoDS, TopoDS_Compound
    from OCP.BRep import BRep_Builder
    from OCP.BRepBuilderAPI import BRepBuilderAPI_Transform
    from OCP.gp import gp_Ax1, gp_Dir, gp_Pnt, gp_Trsf, gp_Vec

PARTS = {  # name: (ours, original): the classes that follow are S x6, Xs x3, Xb x3, Fa x26 (the two caps and 24 facets)
    "box": lambda: (BRepPrimAPI_MakeBox(10.0, 14.0, 20.0).Shape(),) * 2,
    "xs": lambda: (tfc.Shapes.capped(0.005),) * 2,
    "xb": lambda: (tfc.Shapes.capped(0.05),) * 2,
    "facets": lambda: (tfc.Shapes.prism(24, 5.0, 10.0), BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape()),
}


def compound(*shapes):
    whole, builder = TopoDS_Compound(), BRep_Builder()
    builder.MakeCompound(whole)
    for shape in shapes:
        builder.Add(whole, shape)
    return whole


def apart(shape, dx):
    move = gp_Trsf()
    move.SetTranslation(gp_Vec(dx, 0, 0))
    return BRepBuilderAPI_Transform(shape, move, True).Shape()


def write_step(shape, path):
    writer = STEPControl_Writer()
    writer.Transfer(shape, STEPControl_AsIs)
    assert writer.Write(path) == 1


def blend_mix():
    """A box with all its edges rounded (the planes and the cylinders have tangent joints and a sphere near: S blend corners, 6 + 12) and,
    far from it, the cylinder that a cone leaves by 0.005 degrees (Xs x3)."""
    box = BRepPrimAPI_MakeBox(20.0, 14.0, 10.0).Shape()
    fillet = BRepFilletAPI_MakeFillet(box)
    edges = TopExp_Explorer(box, TopAbs_EDGE)
    while edges.More():
        fillet.Add(2.0, TopoDS.Edge(edges.Current()))
        edges.Next()
    fillet.Build()
    both = compound(fillet.Shape(), apart(tfc.Shapes.capped(0.005), 100))
    return both, both


def mixed():
    """One file with three solids far apart: Xb x3 (a cylinder a cone leaves by 0.05 degrees), S x6 (a box) and Fa x26 (a prism against its cylinder)."""
    ours = compound(tfc.Shapes.capped(0.05), apart(BRepPrimAPI_MakeBox(10.0, 14.0, 20.0).Shape(), 100), apart(tfc.Shapes.prism(24, 5.0, 10.0), 200))
    original = compound(tfc.Shapes.capped(0.05), apart(BRepPrimAPI_MakeBox(10.0, 14.0, 20.0).Shape(), 100), apart(BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape(), 200))
    return ours, original


@unittest.skipUnless(fcl.HAVE_OCC, "OpenCASCADE is not installed (pip install cadquery-ocp numpy)")
class Census(unittest.TestCase):
    def kit(self, folder, scale=1.0, turn=0.0, parts=PARTS):
        """The pairs `NAME__ours.step ORIGINAL` of `parts` in `folder`, at `scale` and turned: the list of the arguments."""
        args = []
        for name, make in parts.items():
            for shape, path in zip(make(), (os.path.join(folder, name + "__ours.step"), os.path.join(folder, name + "__original.step"))):
                write_step(tfc.Shapes.moved(shape, scale, turn), path)
            args += [os.path.join(folder, name + "__ours.step"), os.path.join(folder, name + "__original.step")]
        return args

    def run_census(self, args, out, *more):
        shown = io.StringIO()
        with contextlib.redirect_stdout(shown), mock.patch.object(sys, "argv", ["kit_targets.py", "census", "--out", out, "--min-area", "0", *more, *args]):
            kt.main()
        targets = {}
        for name in sorted(n for n in os.listdir(out) if n.endswith(".json")):
            with open(os.path.join(out, name), encoding="utf-8") as f:
                targets[name] = json.load(f)
        return targets, shown.getvalue()

    @staticmethod
    def classes(targets):
        return collections.Counter(kt.bucket(t["class"]) for data in targets.values() for t in data["faces"])

    def test_every_xb_face_and_the_quota_of_each_other_class_are_drawn_each_point_on_a_face_of_its_kind_in_its_own_file(self):
        with tempfile.TemporaryDirectory() as folder:
            args = self.kit(folder)
            targets, shown = self.run_census(args, os.path.join(folder, "t"), "--xs", "2", "--s", "4", "--f", "5", "--per-file", "4")
            self.assertEqual(self.classes(targets), {"Xb": 3, "Xs": 2, "S": 4, "F": 4}, shown)  # F: the cap of a file, 4, is under the 5 asked for
            self.assertEqual(sorted(targets), ["box__ours.json", "facets__ours.json", "xb__ours.json", "xs__ours.json"], shown)
            for name, data in targets.items():
                self.assertEqual((data["schema"], data["version"], data["frame"], data["file"], data["edges"]), ("solidify-probe-targets", 1, "step", name.replace(".json", ".step"), []))
                step = fcl.Step.read(os.path.join(folder, data["file"]))
                for t in data["faces"]:
                    i = kt.fc.find(step, t["point_mm"])
                    self.assertIsNotNone(i, (name, t))
                    self.assertEqual(step.kind(i), t["kind"])
                    self.assertAlmostEqual(step.area(i), t["area_mm2"], delta=1e-9 * t["area_mm2"])
                    self.assertTrue(t["why"].startswith(t["class"]), t)
                    self.assertEqual(sorted(t), ["area_mm2", "blend", "class", "facet_kind", "fan_out", "joint_deg", "kind", "orig_area_mm2", "orig_kind", "point_mm", "stratum", "tangent_joints", "why"])
            self.assertIn("3 of 3", shown)  # all of the Xb

    def test_the_same_seed_gives_the_same_list_and_another_seed_another_one(self):
        with tempfile.TemporaryDirectory() as folder:
            args = self.kit(folder)
            a, _ = self.run_census(args, os.path.join(folder, "a"), "--xs", "2", "--s", "4", "--f", "4", "--seed", "7")
            b, _ = self.run_census(args, os.path.join(folder, "b"), "--xs", "2", "--s", "4", "--f", "4", "--seed", "7")
            c, _ = self.run_census(args, os.path.join(folder, "c"), "--xs", "2", "--s", "4", "--f", "4", "--seed", "8")
            self.assertEqual(a, b)
            self.assertNotEqual(a, c)

    def test_the_same_faces_are_drawn_at_three_sizes_and_turned(self):
        seen = []
        for scale in (0.1, 1.0, 10.0):
            for turn in (0.0, 0.64):
                with tempfile.TemporaryDirectory() as folder:
                    targets, _ = self.run_census(self.kit(folder, scale, turn), os.path.join(folder, "t"), "--xs", "2", "--s", "4", "--f", "4")
                    seen.append(sorted((n, t["class"], t["kind"], round(t["area_mm2"] / scale**2, 6)) for n, data in targets.items() for t in data["faces"]))
        self.assertEqual(len(seen[0]), 13)
        self.assertTrue(all(s == seen[0] for s in seen), seen)

    def test_with_same_files_s_and_f_come_only_from_the_files_that_have_x_faces_as_many_s_as_x_and_half_as_many_f_and_the_table_is_written(self):
        parts = dict(PARTS, mixed=mixed)
        for scale, turn in ((0.1, 0.64), (1.0, 0.0), (10.0, 0.64)):
            with tempfile.TemporaryDirectory() as folder:
                targets, shown = self.run_census(self.kit(folder, scale, turn, parts), os.path.join(folder, "t"), "--same-files", "--s", "99", "--f", "99")
                self.assertEqual(sorted(targets), ["mixed__ours.json", "xb__ours.json", "xs__ours.json"], shown)  # the box and the prism have no X face
                self.assertEqual(self.classes(targets), {"Xb": 6, "Xs": 3, "S": 6, "F": 3}, shown)  # mixed: 3 Xb, then 6 S (as many as X, 6 at least), 3 F (half of the X, 3 at least)
                self.assertEqual(self.classes({"mixed": targets["mixed__ours.json"]}), {"Xb": 3, "S": 6, "F": 3})
                with open(os.path.join(folder, "t", "census.out"), encoding="utf-8") as f:
                    self.assertEqual(f.read(), shown)
        with tempfile.TemporaryDirectory() as folder:  # the per-file cap comes before the proportion: 3 X, room for 4 of the 6 S
            targets, _ = self.run_census(self.kit(folder, parts=parts), os.path.join(folder, "t"), "--same-files", "--per-file", "7")
            self.assertEqual(self.classes({"mixed": targets["mixed__ours.json"]}), {"Xb": 3, "S": 4})

    def test_the_strata_draw_every_xb_the_xs_where_there_are_blend_corners_all_of_them_a_control_of_s_curved_faces_by_fan_out_and_f_by_subtype(self):
        parts = dict(PARTS, mixed=mixed, blend_mix=blend_mix, cylinder=lambda: (BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape(),) * 2)
        want = {"Xb": 6, "Xs": 3, "S-blend": 18, "S-plain": 6, "curved 0-4": 2, "plane by curved": 2, "Fa": 48, "near": 4}  # the second cylinder, and a cap with it, is the one of the Xs file, not an Xs drawn: no blend corner there
        signatures = []
        for scale, turn in ((0.1, 0.64), (1.0, 0.0), (10.0, 0.64)):
            with tempfile.TemporaryDirectory() as folder:
                targets, shown = self.run_census(self.kit(folder, scale, turn, parts), os.path.join(folder, "t"), "--strata")
                got = collections.Counter(t["stratum"] for data in targets.values() for t in data["faces"])
                self.assertEqual(got, want, shown)
                with open(os.path.join(folder, "t", "census.out"), encoding="utf-8") as f:
                    self.assertEqual(f.read(), shown)
                for name, data in targets.items():
                    step = fcl.Step.read(os.path.join(folder, data["file"]))
                    for t in data["faces"]:
                        self.assertIsNotNone(kt.fc.find(step, t["point_mm"]), (name, t))
                    if name == "cylinder__ours.json":  # the cylinder (fan-out 2: the two caps) and one cap
                        self.assertEqual(sorted((t["kind"], t["fan_out"], t["stratum"]) for t in data["faces"]), [("cylinder", 2, "curved 0-4"), ("plane", 0, "plane by curved")])
                        self.assertEqual(next(t for t in data["faces"] if t["kind"] == "plane")["parent_fan_out"], 2)
                        self.assertTrue(all(t["orig_kind"] == t["kind"] and abs(t["orig_area_mm2"] - t["area_mm2"]) < 1e-9 * t["area_mm2"] for t in data["faces"]))  # the same face whole in the original
                    if name == "facets__ours.json":
                        self.assertEqual({(t["stratum"], t["facet_kind"]) for t in data["faces"]}, {("Fa", "cylinder"), ("near", "")})
                signatures.append(sorted((n, t["stratum"], t["kind"], round(t["area_mm2"] / scale**2, 6)) for n, data in targets.items() for t in data["faces"]))
        self.assertTrue(all(sig == signatures[0] for sig in signatures))

    def test_the_strata_keep_to_their_quotas_the_file_cap_and_the_fan_out_limits(self):
        def row(i, kind="cylinder", fan_out=3, cls="S", blend=False, subtype="", planes=()):
            return {"class": cls, "kind": kind, "area": 5.0, "point": (i, 0, 0), "why": "", "blend": blend, "tangent": 0, "joint": 0.0, "index": i, "fan_out": fan_out,
                    "planes": list(planes), "facet_kind": "", "subtype": subtype or cls, "orig_kind": "", "orig_area": 0.0}
        # 30 cylinders of each fan-out stratum (3, 10, 40 flat neighbours), each with 2 flat neighbours of its own (indices 1000 and up)
        cylinders = [row(i + 100 * k, fan_out=fo, planes=(1000 + 2 * (i + 30 * k), 1001 + 2 * (i + 30 * k))) for k, fo in enumerate((3, 10, 40)) for i in range(30)]
        planes = [row(1000 + n, kind="plane", fan_out=1) for n in range(180)]
        facets = [row(2000 + n, kind="plane", cls="Fa", subtype=sub) for n, sub in enumerate(["Fa"] * 30 + ["near"] * 30 + ["Ff"] * 3)]
        blends = [row(3000 + n, kind="plane", blend=True) for n in range(12)] + [row(4000 + n, kind="plane") for n in range(15)]  # S: 12 blend corners, 15 that are not
        planes += blends
        chosen = kt.draw_strata({"big": cylinders + planes + facets}, 40, 5, 10, 25, 20, 200, 3)["big"]
        self.assertEqual(sum(1 for r in chosen if r["stratum"] == "S-blend"), 5)  # the quota of blend corners, of the 12
        self.assertTrue(all(r["blend"] for r in chosen if r["stratum"] == "S-blend"))
        self.assertEqual(sum(1 for r in chosen if r["stratum"] == "S-plain"), 0)  # the control comes from the files that have an X face: none here
        got = collections.Counter(r["stratum"] for r in chosen)
        self.assertEqual((got["curved 0-4"], got["curved 5-19"], got["curved 20+"], got["plane by curved"]), (25, 25, 25, 75))
        self.assertEqual((got["Fa"], got["near"], got["Ff"]), (9, 8, 3))  # 20 in turn from Fa, near, Ff (3 there are), Fm (none): 9, 8, 3
        self.assertEqual([r["fan_out"] for r in chosen if r["stratum"] == "curved 5-19"], [10] * 25)
        self.assertEqual(len({r["index"] for r in chosen}), len(chosen))  # no face twice
        self.assertTrue(all(r["parent_fan_out"] in (3, 10, 40) for r in chosen if r["stratum"] == "plane by curved"))
        capped = kt.draw_strata({"big": cylinders + planes + facets}, 40, 5, 10, 25, 20, 50, 3)["big"]
        self.assertEqual(len(capped), 50)  # the cap of a file
        again = kt.draw_strata({"big": cylinders + planes + facets}, 40, 5, 10, 25, 20, 50, 3)["big"]
        self.assertEqual([r["index"] for r in capped], [r["index"] for r in again])  # the same seed, the same list

    def test_a_file_of_more_faces_than_the_limit_is_left_out_and_named(self):
        with tempfile.TemporaryDirectory() as folder:
            targets, shown = self.run_census(self.kit(folder), os.path.join(folder, "t"), "--max-faces", "10", "--f", "9")
            self.assertEqual(sorted(targets), ["box__ours.json", "xb__ours.json", "xs__ours.json"])
            self.assertIn("left out, more than 10 faces: facets__ours.step (26)", shown)

    def test_with_same_files_the_s_faces_that_are_blend_corners_come_first(self):
        row = lambda c, blend: {"class": c, "kind": "plane", "area": 1.0, "point": (0, 0, 0), "why": "", "blend": blend}  # noqa: E731
        rows = [row("Xs", True)] + [row("S", False)] * 9 + [row("S", True)] * 2 + [row("Fa", False)] * 5
        for seed in range(20):
            chosen = kt.draw({"a": rows, "none": [row("S", True)] * 4}, {"Xb": None, "Xs": 5, "S": 99, "F": 99}, 60, seed, same_files=True)["a"]
            self.assertEqual([r["class"] for r in chosen], ["Xs"] + ["S"] * 6 + ["Fa"] * 3)  # as many S as X, 6 at least; half as many F, 3 at least
            self.assertEqual(sum(r["blend"] for r in chosen if r["class"] == "S"), 2)  # both of the blend corners, then four of the nine others

    def test_a_small_file_is_likelier_to_be_drawn_than_a_big_one(self):
        small = [{"class": "S", "kind": "plane", "area": 1.0, "point": (0, 0, 0), "why": "", "blend": False}] * 3
        big = small * 30
        quota = {"Xb": None, "Xs": 0, "S": 3, "F": 0}
        first = collections.Counter()
        for seed in range(200):
            chosen = kt.draw({"small": small, "big": big}, quota, 60, seed)
            first["small"] += len(chosen["small"])
        self.assertGreater(first["small"], 200 * 3 * 0.85)  # three of the three faces of the small file in most of the draws, though it has 3 of 93


@unittest.skipUnless(fcl.HAVE_OCC, "OpenCASCADE is not installed (pip install cadquery-ocp numpy)")
class Paired(unittest.TestCase):
    """A box of 20 by 14 by 10 with its four vertical edges rounded (r 2): the top, the bottom, four sides and four cylinders. A copy of it
    with the axis of one cylinder (the corner +x +y) turned by a thousandth of a degree, or its radius moved, or the face taken out."""

    @staticmethod
    def rounded_box():
        box = BRepPrimAPI_MakeBox(20.0, 14.0, 10.0).Shape()
        fillet, edges = BRepFilletAPI_MakeFillet(box), TopExp_Explorer(box, TopAbs_EDGE)
        while edges.More():
            edge = TopoDS.Edge(edges.Current())
            if abs(abs(BRepAdaptor_Curve(edge).Line().Direction().Z()) - 1.0) < 1e-9:
                fillet.Add(2.0, edge)
            edges.Next()
        fillet.Build()
        return fillet.Shape()

    @staticmethod
    def names(shape):
        """{face index: name} of the faces of a rounded box before it is moved: top, bottom, x+ x- y+ y-, c++ c+- c-+ c--."""
        step, names = fcl.Step(shape), {}
        for i in range(len(step.faces)):
            x, y, z = step.inside(i)
            if step.kind(i) == "plane":
                names[i] = "top" if abs(z - 10) < 1e-9 else "bottom" if abs(z) < 1e-9 else "x+" if abs(x - 20) < 1e-9 else "x-" if abs(x) < 1e-9 else "y+" if abs(y - 14) < 1e-9 else "y-"
            else:
                names[i] = "c" + ("+" if x > 10 else "-") + ("+" if y > 7 else "-")
        return names

    @staticmethod
    def changed(shape, what):
        """A deep copy of the shape with the cylinder c++ changed by `what` ("tilt", "radius") or taken out ("out")."""
        copy = BRepBuilderAPI_Copy(shape, True).Shape()
        step = fcl.Step(copy)
        i = next(n for n in range(len(step.faces)) if step.kind(n) == "cylinder" and step.inside(n)[0] > 10 and step.inside(n)[1] > 7)
        if what == "out":
            cut = BRepTools_ReShape()
            cut.Remove(step.faces[i])
            return cut.Apply(copy)
        surface = BRep_Tool.Surface_s(step.faces[i])
        if what == "tilt":  # about a horizontal axis through the cylinder's own, slanted to both x and y so that both its joints turn
            surface.Rotate(gp_Ax1(gp_Pnt(18, 12, 5), gp_Dir(1, -1, 0)), 1e-3 * 3.141592653589793 / 180)
        else:
            surface.SetRadius(surface.Radius() + 1e-3)
        return copy

    def moved(self, shape, scale, turn):
        return tfc.Shapes.moved(shape, scale, turn)

    def test_a_cylinder_that_is_tilted_by_a_thousandth_of_a_degree_is_a_target_with_every_face_that_sees_the_joints_it_moved(self):
        base = self.rounded_box()
        names = self.names(base)
        for scale in (0.1, 1.0, 10.0):
            for turn in (0.0, 0.64):
                old, new = (fcl.Step(self.moved(s, scale, turn)) for s in (base, self.changed(base, "tilt")))
                found = kt.face_targets(old, new, old, 0.0)
                self.assertEqual(sorted(names[t["new"]] for t in found), ["bottom", "c++", "c+-", "c-+", "top", "x+", "y+"], (scale, turn))
                reasons = {names[t["new"]]: {b for b, _ in t["reasons"]} for t in found}
                self.assertEqual(reasons["c++"], {"superficie", "giunto"})
                self.assertTrue(all(reasons[n] == {"giunto"} for n in reasons if n != "c++"), reasons)
                self.assertTrue(all(t["old"] == t["new"] for t in found))  # the same face in both files
                self.assertIn("asse girato", [text for b, text in next(t for t in found if names[t["new"]] == "c++")["reasons"] if b == "superficie"][0])
        for scale in (0.1, 1.0, 10.0):  # the same shape against itself: nothing
            same = fcl.Step(self.moved(base, scale, 0.64))
            self.assertEqual(kt.face_targets(same, same, same, 0.0), [])

    def test_a_cylinder_whose_radius_moved_is_alone_and_a_face_that_is_gone_is_a_target_of_the_old_file_only(self):
        base = self.rounded_box()
        names = self.names(base)
        for scale in (0.1, 1.0, 10.0):
            for turn in (0.0, 0.64):
                old = fcl.Step(self.moved(base, scale, turn))
                found = kt.face_targets(old, fcl.Step(self.moved(self.changed(base, "radius"), scale, turn)), old, 0.0)
                self.assertEqual([(names[t["new"]], [b for b, _ in t["reasons"]]) for t in found], [("c++", ["superficie"])], (scale, turn))
                self.assertIn("raggio mosso", found[0]["reasons"][0][1])
                found = kt.face_targets(old, fcl.Step(self.moved(self.changed(base, "out"), scale, turn)), old, 0.0)
                self.assertEqual([(t["new"], names[t["old"]], t["reasons"]) for t in found], [(None, "c++", [("faccia tolta", "faccia tolta")])], (scale, turn))
                found = kt.face_targets(fcl.Step(self.moved(self.changed(base, "out"), scale, turn)), old, old, 0.0)  # the other way round: a new face
                self.assertEqual([(names[t["new"]], t["old"], t["reasons"]) for t in found], [("c++", None, [("faccia nuova", "faccia nuova")])], (scale, turn))

    def test_an_edge_is_a_target_along_a_tangent_chain_with_a_face_that_changed_or_with_one_at_each_end_and_not_otherwise(self):
        def row(first, last, away, sharp=True, length=5.0):
            return {"sides": (90 + first, 90 + last), "ends": [first, last], "away": [np.array(a, float) for a in away], "sharp": sharp, "length": length}
        # edges 0, 1 continue each other at vertex 1 (the second leaves it the way the first arrives); edge 2 meets them there at a right angle
        rows = [row(0, 1, [(1, 0, 0), (-1, 0, 0)]), row(1, 2, [(1, 0, 0), (-1, 0, 0)]), row(1, 3, [(0, 1, 0), (0, -1, 0)]),
                row(4, 5, [(1, 0, 0), (-1, 0, 0)]), row(6, 7, [(1, 0, 0), (-1, 0, 0)], sharp=False), row(8, 9, [(1, 0, 0), (-1, 0, 0)], length=1.0)]
        self.assertEqual(len({c for c in kt.chains(rows)[:2]}), 1)
        self.assertEqual(len(set(kt.chains(rows)[:3])), 2)
        vertices = {v: set() for v in range(10)}
        vertices[4], vertices[5] = {50}, {51}
        got = lambda scored: {t["row"]: t["reasons"][0][0] for t in kt.edge_targets(rows, vertices, scored, 2.0)}  # noqa: E731
        self.assertEqual(got({}), {})
        self.assertEqual(got({90: (0.3, "x")}), {0: "catena", 1: "catena"})  # a side of edge 0 changed: its chain, not the edge at the right angle
        self.assertEqual(got({92: (0.3, "x")}), {1: "catena", 0: "catena"} | {})  # a side of edge 1 (face 92, whose index is 90 + 2): the same chain
        self.assertEqual(got({50: (0.2, "x"), 51: (0.4, "y")}), {3: "capi"})  # a face at each end of edge 3 and no more
        self.assertEqual(got({50: (0.2, "x")}), {})  # at one end only
        self.assertEqual(got({96: (0.2, "x"), 97: (0.2, "x"), 98: (0.2, "x"), 99: (0.2, "x")}), {})  # a side of a smooth edge, a short one: no target

    def test_a_straight_edge_written_as_a_b_spline_is_a_line_and_a_curved_one_is_not(self):
        box = fcl.Step(BRepBuilderAPI_NurbsConvert(BRepPrimAPI_MakeBox(20.0, 14.0, 10.0).Shape(), True).Shape())
        self.assertEqual({r["kind"] for r in kt.edge_rows(box)[0]}, {"line"})  # all B-spline curves of degree 1 as OpenCASCADE reads them
        rounded = fcl.Step(BRepBuilderAPI_NurbsConvert(self.rounded_box(), True).Shape())
        self.assertEqual(collections.Counter(r["kind"] for r in kt.edge_rows(rounded)[0]), {"line": 16, "bspline": 8})  # the 8 arcs of the rounded corners (r 2) are curves
        plain = fcl.Step(self.rounded_box())
        self.assertEqual(collections.Counter(r["kind"] for r in kt.edge_rows(plain)[0]), {"line": 16, "arc": 8})

    def test_the_tilted_box_gives_the_two_rims_as_targets_and_the_two_files_have_the_same_places_each_on_its_own_faces_and_edges(self):
        base = self.rounded_box()
        for scale, turn in ((1.0, 0.0), (0.1, 0.64), (10.0, 0.64)):
            with tempfile.TemporaryDirectory() as folder:
                paths = {name: os.path.join(folder, name + ".step") for name in ("old", "new", "original")}
                write_step(self.moved(base, scale, turn), paths["old"])
                write_step(self.moved(base, scale, turn), paths["original"])
                write_step(self.moved(self.changed(base, "tilt"), scale, turn), paths["new"])
                shown = io.StringIO()
                with contextlib.redirect_stdout(shown), mock.patch.object(sys, "argv", ["kit_targets.py", paths["old"], paths["new"], paths["original"], "--out", folder, "--min-area", "0", "--min-edge", str(2 * scale)]):
                    kt.main()
                with open(os.path.join(folder, "old.json"), encoding="utf-8") as f, open(os.path.join(folder, "new.json"), encoding="utf-8") as g:
                    old, new = json.load(f), json.load(g)
                self.assertEqual((old["file"], new["file"], old["schema"], old["frame"]), ("old.step", "new.step", "solidify-probe-targets", "step"))
                self.assertEqual((len(old["faces"]), len(old["edges"])), (7, 16), shown.getvalue())  # the 7 faces that see the tilt; the 8 edges of the top rim and of the bottom one
                for key in ("faces", "edges"):
                    self.assertEqual([(t["kind"], t["why"]) for t in old[key]], [(t["kind"], t["why"]) for t in new[key]])
                    self.assertEqual(len(old[key]), len(new[key]))
                for data, name in ((old, "old"), (new, "new")):
                    step = fcl.Step.read(paths[name])
                    for t in data["faces"]:
                        i = kt.fc.find(step, t["point_mm"])
                        self.assertIsNotNone(i)
                        self.assertEqual(step.kind(i), t["kind"])
                    for t in data["edges"]:
                        self.assertIsNotNone(next((r for r in kt.edge_rows(step)[0] if np.linalg.norm(np.array(r["mid"]) - t["mid_mm"]) <= 1e-9 * scale and r["kind"] == t["kind"]), None), t)
                self.assertEqual(sum(1 for a, b in zip(old["faces"], new["faces"]) if a["point_mm"] == b["point_mm"]), 7)  # the same point in both: it is on both faces
                # --max keeps the biggest changes (ties: in the order found) and says how many it left out
                with contextlib.redirect_stdout(shown), mock.patch.object(sys, "argv", ["kit_targets.py", paths["old"], paths["new"], paths["original"], "--out", folder, "--min-area", "0", "--min-edge", str(2 * scale), "--max", "2", "3"]):
                    kt.main()
                self.assertIn("5 left out by --max", shown.getvalue())
                self.assertIn("13 left out by --max", shown.getvalue())
                with open(os.path.join(folder, "new.json"), encoding="utf-8") as f:
                    self.assertEqual((len(json.load(f)["faces"])), 2)


if __name__ == "__main__":
    unittest.main()
