#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of fusion_classes.py, of `fusion_compare.py --kit` and of `class_shares.py`: the rule of the three classes, and the classes of
the faces of two shapes made here (a regular polygon prism against the cylinder it stands for; a cylinder with a cone over it that leaves
it by a chosen angle), at three sizes and turned, which need OpenCASCADE and skip without it.

    python3 -m unittest discover -s scripts -p test_fusion_classes.py     (from the repository root)
"""
import contextlib
import io
import math
import os
import sys
import tempfile
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import class_shares as cs  # noqa: E402
import fusion_classes as fcl  # noqa: E402
import fusion_compare as fc  # noqa: E402

if fcl.HAVE_OCC:
    from OCP.BRepAlgoAPI import BRepAlgoAPI_Fuse
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakePolygon, BRepBuilderAPI_NurbsConvert, BRepBuilderAPI_Transform
    from OCP.BRepPrimAPI import BRepPrimAPI_MakeCone, BRepPrimAPI_MakeCylinder, BRepPrimAPI_MakePrism, BRepPrimAPI_MakeRevol
    from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer
    from OCP.gp import gp_Ax1, gp_Ax2, gp_Dir, gp_Pnt, gp_Trsf, gp_Vec


def facts(**changes):
    return dict({"kind": "plane", "facet": None, "facet_neighbours": 0, "facet_kinds": [], "worst_joint": 0.0, "curved_near": False}, **changes)


class Rule(unittest.TestCase):
    def test_a_facet_or_a_face_next_to_one_is_f_whatever_else_is_near(self):
        self.assertEqual(fcl.classify(facts(facet=True)), "F")
        self.assertEqual(fcl.classify(facts(facet_neighbours=1)), "F")
        self.assertEqual(fcl.classify(facts(facet_neighbours=3, curved_near=True, worst_joint=0.3)), "F")

    def test_a_joint_off_by_the_limit_makes_x_only_with_a_cone_torus_or_sphere_near(self):
        self.assertEqual(fcl.classify(facts(curved_near=True, worst_joint=fcl.EXACT * 2)), "X")
        self.assertEqual(fcl.classify(facts(curved_near=True, worst_joint=fcl.EXACT)), "X")
        self.assertEqual(fcl.classify(facts(curved_near=True, worst_joint=fcl.EXACT / 2)), "S")
        # planes and cylinders alone: a joint off by 0.045 degrees did no harm (496 of 496 on a part-41)
        self.assertEqual(fcl.classify(facts(curved_near=False, worst_joint=0.045)), "S")

    def test_the_facets_are_of_a_cylinder_torus_cone_or_sphere_or_free_form_or_both(self):
        self.assertEqual(fcl.family(facts(facet="cylinder", facet_kinds=["cylinder"])), "a")
        self.assertEqual(fcl.family(facts(facet_neighbours=2, facet_kinds=["cone", "torus"])), "a")
        self.assertEqual(fcl.family(facts(facet_neighbours=1, facet_kinds=["bspline"])), "f")
        self.assertEqual(fcl.family(facts(facet="none", facet_kinds=["none"])), "f")  # nothing of the original there
        self.assertEqual(fcl.family(facts(facet_neighbours=2, facet_kinds=["bspline", "cylinder"])), "m")

    def test_without_an_original_nothing_is_a_facet(self):
        self.assertEqual(fcl.classify(facts(facet=None, curved_near=True, worst_joint=0.01)), "X")
        self.assertEqual(fcl.classify(facts(facet=None)), "S")


@unittest.skipUnless(fcl.HAVE_OCC, "OpenCASCADE is not installed (pip install cadquery-ocp numpy)")
class Shapes(unittest.TestCase):
    @staticmethod
    def moved(shape, scale, turn):
        """The shape at `scale` times its size, turned by `turn` radians about a slanted axis and shifted: the classes are angles."""
        move, spin = gp_Trsf(), gp_Trsf()
        move.SetScale(gp_Pnt(0, 0, 0), scale)
        spin.SetRotation(gp_Ax1(gp_Pnt(1, 2, 3), gp_Dir(1, 2, 2)), turn)
        spin.Multiply(move)
        shift = gp_Trsf()
        shift.SetTranslation(gp_Vec(7 * scale, -3 * scale, 11 * scale))
        shift.Multiply(spin)
        return BRepBuilderAPI_Transform(shape, shift, True).Shape()

    @staticmethod
    def prism(sides, radius, height):
        """A regular polygon of `sides` sides in the plane z = 0, raised to `height`: flat faces standing for a cylinder."""
        wire = BRepBuilderAPI_MakePolygon()
        for k in range(sides):
            wire.Add(gp_Pnt(radius * math.cos(2 * math.pi * k / sides), radius * math.sin(2 * math.pi * k / sides), 0.0))
        wire.Close()
        return BRepPrimAPI_MakePrism(BRepBuilderAPI_MakeFace(wire.Wire()).Face(), gp_Vec(0, 0, height)).Shape()

    @staticmethod
    def spindle(degrees):
        """A cylinder of radius 5 and height 10 with a cone over it that leaves its top circle `degrees` off the cylinder."""
        wire = BRepBuilderAPI_MakePolygon()
        for p in ((0, 0, 0), (5, 0, 0), (5, 0, 10), (5 + 10 * math.tan(math.radians(degrees)), 0, 20), (0, 0, 20)):
            wire.Add(gp_Pnt(*p))
        wire.Close()
        return BRepPrimAPI_MakeRevol(BRepBuilderAPI_MakeFace(wire.Wire()).Face(), gp_Ax1(gp_Pnt(0, 0, 0), gp_Dir(0, 0, 1))).Shape()

    @staticmethod
    def capped(degrees):
        """The same, a true cone over a cylinder (`spindle` makes the cone a cylinder or a surface of revolution under a hundredth of a degree)."""
        cylinder = BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape()
        cone = BRepPrimAPI_MakeCone(gp_Ax2(gp_Pnt(0, 0, 10), gp_Dir(0, 0, 1)), 5.0, 5.0 + 10 * math.tan(math.radians(degrees)), 10.0).Shape()
        return BRepAlgoAPI_Fuse(cylinder, cone).Shape()

    @staticmethod
    def frame(side, width):
        """A flat square ring of `side` by `side` with a hole that leaves `width` all round: the middle of its area is in the hole."""
        def square(half, sign):
            wire = BRepBuilderAPI_MakePolygon()
            for x, y in ((-half, -half), (half, -half), (half, half), (-half, half))[::sign]:
                wire.Add(gp_Pnt(x, y, 0.0))
            wire.Close()
            return wire.Wire()
        made = BRepBuilderAPI_MakeFace(square(side / 2, 1))
        made.Add(square(side / 2 - width, -1))
        return made.Face()

    @staticmethod
    def face_of(step, kind, neighbours=None):
        for i in range(len(step.faces)):
            if step.kind(i) == kind and (neighbours is None or len(step.neighbours(i)) == neighbours):
                return i
        raise AssertionError("no %s face with %s neighbours" % (kind, neighbours))

    def test_the_cap_of_a_prism_is_f_against_the_cylinder_it_stands_for_and_a_facet_is_f_itself(self):
        for scale in (0.1, 1.0, 10.0):
            for turn in (0.0, 0.64):
                ours = fcl.Step(self.moved(self.prism(24, 5.0, 10.0), scale, turn))
                original = fcl.Step(self.moved(BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape(), scale, turn))
                cap = ours.facts(self.face_of(ours, "plane", 24), original)
                self.assertEqual((cap["facet"], cap["facet_neighbours"], fcl.classify(cap), fcl.family(cap)), (None, 24, "F", "a"), (scale, turn))
                facet = ours.facts(self.face_of(ours, "plane", 4), original)
                self.assertEqual((facet["facet"], fcl.classify(facet), fcl.family(facet)), ("cylinder", "F", "a"), (scale, turn))

    def test_the_facets_of_a_prism_are_free_form_where_the_original_is_all_b_splines(self):
        ours = fcl.Step(self.prism(24, 5.0, 10.0))
        original = fcl.Step(BRepBuilderAPI_NurbsConvert(BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape(), True).Shape())
        self.assertEqual({original.kind(i) for i in range(len(original.faces))}, {"bspline"})
        facet = ours.facts(self.face_of(ours, "plane", 4), original)
        self.assertEqual((fcl.classify(facet), fcl.family(facet), facet["facet"]), ("F", "f", "bspline"))

    def test_a_point_inside_a_thin_ring_is_found_though_no_point_of_a_grid_of_its_parameters_is_on_it(self):
        for scale in (0.1, 1.0, 10.0):
            for turn in (0.0, 0.64):
                ring = fcl.Step(self.moved(self.frame(10.0, 0.05), scale, turn))
                point = ring.inside(0)
                self.assertIsNotNone(point, (scale, turn))
                self.assertLess(ring.locate(point)[1], 1e-9 * scale, (scale, turn))  # on the ring, not in the hole

    def test_a_shape_against_itself_has_no_facet_and_the_cap_of_a_cylinder_is_s(self):
        cylinder = fcl.Step(BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape())
        for i in range(len(cylinder.faces)):
            self.assertEqual(fcl.classify(cylinder.facts(i, cylinder)), "S")

    def test_a_cylinder_that_a_cone_leaves_by_a_hundredth_of_a_degree_is_x_by_a_millionth_s_and_by_three_degrees_s(self):
        for scale in (0.1, 1.0, 10.0):
            for turn in (0.0, 0.64):
                for degrees, expected in ((0.01, "X"), (0.5, "X"), (1e-7, "S"), (3.0, "S")):
                    step = fcl.Step(self.moved(self.spindle(degrees), scale, turn))
                    f = step.facts(self.face_of(step, "cylinder"))
                    self.assertEqual(fcl.classify(f), expected, (scale, turn, degrees, f))
                    if expected == "X":
                        self.assertAlmostEqual(f["worst_joint"], degrees, delta=degrees * 1e-3)

    def write(self, shape, path):
        writer = STEPControl_Writer()
        writer.Transfer(shape, STEPControl_AsIs)
        self.assertEqual(writer.Write(path), 1)

    def test_a_kit_with_a_prism_and_its_cylinder_gives_the_classes_of_the_probed_faces_and_of_the_part(self):
        with tempfile.TemporaryDirectory() as kit:
            self.write(self.prism(24, 5.0, 10.0), os.path.join(kit, "part__ours.step"))
            self.write(BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape(), os.path.join(kit, "part__original.step"))
            ours = fcl.Step.read(os.path.join(kit, "part__ours.step"))
            cap, facet = self.face_of(ours, "plane", 24), self.face_of(ours, "plane", 4)

            def probed(i, fail):
                point = ours.inside(i)
                tests = {"pull+0.1": {"ok": not fail, "error": "3 : x // ASM_REBL_GRAPH_FAILED - y" if fail else None}}
                return {"class": "piano", "point_mm": point, "area_mm2": ours.area(i), "edges": 4, "tests": tests}

            hung = probed(cap, False)  # a test that hung Fusion is a failure of its own code, one that was skipped is not counted
            hung["tests"] = {"pull+0.1": {"ok": False, "hang": True}, "pull-0.1": {"skipped": "lenta"}}
            report = {"config": {}, "models": [{"file": "part__ours.step", "sample": {"edges": [], "faces": [probed(cap, True), probed(facet, False), hung]}},
                                              {"file": "lone__ours.step", "sample": {"edges": [], "faces": []}}]}
            self.write(self.prism(24, 5.0, 10.0), os.path.join(kit, "part__ours-nurbs.step"))  # a variant of ours has the original of its part
            report["models"].append({"file": "part__ours-nurbs.step", "sample": {"edges": [], "faces": [probed(cap, False)]}})
            tests, population, missing, probed = fc.classes(report, kit)
            self.assertEqual(sorted((t[2], t[3], t[4]) for t in tests), [("Fa", False, "ASM_REBL_GRAPH_FAILED"), ("Fa", False, "HANG"), ("Fa", True, None), ("Fa", True, None)])
            self.assertEqual(sorted(population), ["part__ours-nurbs.step", "part__ours.step"])
            self.assertEqual(population["part__ours.step"].count(("plane", "Fa")), 26)  # the two caps and the 24 facets, all of 4 mm2 and over
            self.assertEqual(missing, ["lone__ours.step"])
            text = fc.render_classes(tests, population, missing)
            self.assertIn("Fa ours", text)
            self.assertIn("ASM_REBL_GRAPH_FAILED", text)
            self.assertIn("lone__ours.step", text)
            # the smallest face counted is the user's: nothing is left over 100 mm2 (a facet is 13, a cap 78)
            self.assertEqual(fc.classes(report, kit, min_area=100.0)[1]["part__ours.step"], [])

    def test_class_shares_counts_a_prism_against_its_cylinder_as_all_fa_and_a_cylinder_against_itself_as_all_s(self):
        with tempfile.TemporaryDirectory() as folder:
            prism, cylinder = os.path.join(folder, "prism.step"), os.path.join(folder, "cylinder.step")
            self.write(self.prism(24, 5.0, 10.0), prism)
            self.write(BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape(), cylinder)
            rows, faces = cs.shares(prism, cylinder, 4.0)
            self.assertEqual((faces, [r[0] for r in rows].count("Fa"), len(rows)), (26, 26, 26))  # the two caps and the 24 facets
            rows, faces = cs.shares(cylinder, cylinder, 4.0)
            self.assertEqual((faces, [r[0] for r in rows].count("S"), len(rows)), (3, 3, 3))
            out = io.StringIO()
            with contextlib.redirect_stdout(out), mock.patch.object(sys, "argv", ["class_shares.py", prism, cylinder, cylinder, cylinder]):
                cs.main()
            lines = out.getvalue().splitlines()
            # expected: 26 faces at 19% and 3 at 91%, and both together (26 * 0.19 + 3 * 0.91) / 29
            self.assertEqual([line.split()[-2] for line in lines[1:]], ["19%", "91%", "26%"], lines)
            self.assertTrue(lines[3].startswith("ALL"), lines)

    def test_a_cylinder_that_a_cone_leaves_by_half_a_hundredth_of_a_degree_is_a_small_x_and_by_five_hundredths_a_bad_one(self):
        # the fifth round: Press/Pull worked on 73% of the faces whose worst joint was under 0.01 degrees, on 12% from there up
        for scale in (0.1, 1.0, 10.0):
            for turn in (0.0, 0.64):
                for degrees, label, expected, bad in ((0.005, "Xs", "73%", 0), (0.05, "Xb", "12%", 3)):
                    with tempfile.TemporaryDirectory() as folder:
                        path = os.path.join(folder, "spindle.step")
                        self.write(self.moved(self.capped(degrees), scale, turn), path)
                        rows, _ = cs.shares(path, path, 0.0)
                        self.assertEqual(sorted(r[1] for r in rows), ["cylinder", "plane", "plane"], (scale, turn, degrees))
                        self.assertEqual([r[0] for r in rows], [label] * 3, (scale, turn, degrees))
                        out = io.StringIO()
                        with contextlib.redirect_stdout(out), mock.patch.object(sys, "argv", ["class_shares.py", path, path, "--min-area", "0", "--list", "Xb"]):
                            cs.main()
                        lines = out.getvalue().splitlines()
                        fields = lines[1].split()
                        self.assertEqual((fields[3], fields[4], fields[-2], fields[-1]), ("0", "3", expected, str(bad)), (lines, scale, turn, degrees))  # S, X (both kinds), expected, Xb
                        self.assertEqual(len(lines) - 2, bad, lines)  # the faces `--list Xb` names

    def test_a_point_that_fusion_gives_for_a_file_that_says_y_is_up_is_turned_back(self):
        step = fcl.Step(BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape())
        top = [i for i in range(len(step.faces)) if step.kind(i) == "plane" and abs(step.inside(i)[2] - 10.0) < 1e-9][0]
        self.assertEqual(fc.find(step, [0.0, 0.0, 10.0]), top)  # as it is
        self.assertEqual(fc.find(step, [0.0, 10.0, 0.0]), top)  # x, z, -y
        self.assertIsNone(fc.find(step, [50.0, 50.0, 50.0]))


def probe(at, area, **tests):
    return {"class": "piano", "point_mm": at, "area_mm2": area, "edges": 4, "tests": {name: {"ok": ok} for name, ok in tests.items()}}


class Variants(unittest.TestCase):
    def test_the_faces_of_a_variant_are_counted_by_the_class_they_had_in_ours_and_what_the_variant_did_to_them(self):
        ours = [(probe([0, 0, 0], 20.0, **{"pull+0.1": False, "pull-0.1": False}), "Fa"),  # next to facets: fails
                (probe([5, 0, 0], 30.0, **{"pull+0.1": True}), "S"),
                (probe([9, 9, 9], 10.0, **{"pull+0.1": True}), "X")]  # no counterpart in the variant
        variant = [probe([0, 0, 0.1], 20.0, **{"pull+0.1": True, "pull-0.1": False}),  # the patch rescued one of the two
                   probe([5, 0, 0], 30.0, **{"pull+0.1": False}),  # and hurt a face that worked
                   probe([5, 0, 0.1], 31.0, **{"pull+0.1": True, "pull-0.1": True}),  # a second face of the same place: counted for the tests ours has
                   probe([40, 40, 40], 10.0, **{"pull+0.1": True})]  # nothing of ours there
        probed = {"part__ours.step": ours, "part__ours-nurbs.step": [(f, "S") for f in variant], "lonely__ours-nurbs.step": [(variant[0], "S")]}
        out = fc.variants(probed)
        self.assertEqual(sorted(out), ["part__ours-nurbs.step"])  # a variant with no base in the report is left out
        self.assertEqual(out["part__ours-nurbs.step"]["F"], {"both ok": 0, "only ours failed": 1, "only the variant failed": 0, "both failed": 1})
        self.assertEqual(out["part__ours-nurbs.step"]["S"], {"both ok": 1, "only ours failed": 0, "only the variant failed": 1, "both failed": 0})
        self.assertNotIn("X", out["part__ours-nurbs.step"])
        self.assertIn("only the variant failed", fc.render_classes([], {}, [], out))


if __name__ == "__main__":
    unittest.main()
