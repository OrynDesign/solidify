#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of fusion_metrics.py on shapes made here (a box with every edge rounded, a plate with holes, a cylinder with pockets cut in its side,
a prism of many flat faces), each at three sizes and turned: the counts do not change with the size or the turn, a cylinder with many flat
faces around it is found by its fan-out and costs the expected share, a cylinder shorter than the original's is a part of it, and a chain
of chords is counted where a true edge is not. The tests of the faces need OpenCASCADE and skip without it.

    python3 -m unittest discover -s scripts -p test_fusion_metrics.py     (from the repository root)
"""
import contextlib
import io
import json
import math
import os
import sys
import tempfile
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import fusion_classes as fcl  # noqa: E402
import fusion_metrics as fm  # noqa: E402
import test_fusion_classes as tfc  # noqa: E402
import test_kit_targets as tkt  # noqa: E402

if fcl.HAVE_OCC:
    import numpy as np
    from OCP.BRepAdaptor import BRepAdaptor_Curve
    from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
    from OCP.BRepBuilderAPI import BRepBuilderAPI_Transform
    from OCP.BRepFilletAPI import BRepFilletAPI_MakeFillet
    from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox, BRepPrimAPI_MakeCylinder
    from OCP.GeomAbs import GeomAbs_Line
    from OCP.TopAbs import TopAbs_EDGE
    from OCP.TopExp import TopExp_Explorer
    from OCP.TopoDS import TopoDS
    from OCP.gp import gp_Ax1, gp_Ax2, gp_Dir, gp_Pnt, gp_Trsf


def line(sides, ends, away, sharp=False, kind="line"):
    return {"kind": kind, "sides": sides, "ends": ends, "away": [np.array(a, float) for a in away], "sharp": sharp}


def bent(degrees):
    """Two straight rows that meet at vertex 1 and turn by `degrees` there."""
    t = math.radians(degrees)
    return [line((0, 1), [0, 1], [(1, 0, 0), (-1, 0, 0)]), line((0, 2), [1, 2], [(math.cos(t), math.sin(t), 0), (-math.cos(t), -math.sin(t), 0)])]


class Chords(unittest.TestCase):
    @unittest.skipUnless(fcl.HAVE_OCC, "OpenCASCADE is not installed (pip install cadquery-ocp numpy)")
    def test_a_chain_of_straight_edges_that_turn_by_a_few_degrees_is_counted_and_a_corner_a_cut_edge_and_a_circle_are_not(self):
        d = [(math.cos(math.radians(5 * k)), math.sin(math.radians(5 * k)), 0) for k in range(4)]  # four rows, each turned by 5 degrees from the one before
        chain = [line((0, 1), [k, k + 1], [d[k], tuple(-x for x in d[k])]) for k in range(4)]
        self.assertEqual(fm.chord_rows(chain), {0, 1, 2, 3})
        for degrees, chords in ((90.0, set()), (10.5, set()), (9.5, {0, 1}), (0.02, {0, 1}), (0.005, set()), (0.0, set())):
            self.assertEqual(fm.chord_rows(bent(degrees)), chords, degrees)
        circle = bent(5.0)
        circle[1]["kind"] = "circle"
        self.assertEqual(fm.chord_rows(circle), set())


def walk(turns, sides=(0, 1), first=0, ring=False):
    """Straight rows, one after the other between the same two faces, turning by `turns` degrees at each vertex they share (a ring of
    len(turns) rows if `ring`: the last meets the first); the vertices are numbered from `first`."""
    angle, rows = 0.0, []
    for k in range(len(turns) + (not ring)):
        d = np.array([math.cos(math.radians(angle)), math.sin(math.radians(angle)), 0.0])
        rows.append(line(sides, [first + k, first + (k + 1) % len(turns) if ring else first + k + 1], [d, -d]))
        angle += turns[k] if k < len(turns) else 0.0
    return rows


@unittest.skipUnless(fcl.HAVE_OCC, "OpenCASCADE is not installed (pip install cadquery-ocp numpy)")
class Chains(unittest.TestCase):
    def test_a_run_of_straight_edges_between_the_same_two_faces_that_meet_alone_and_turn_a_little_is_one_chain(self):
        self.assertEqual(fm.fusible(walk([5.0, 5.0, 5.0])), ([[0, 1, 2, 3]], []))
        self.assertEqual(fm.fusible(walk([5.0])), ([[0, 1]], []))
        self.assertEqual(fm.fusible(walk([])), ([], []))  # one edge is no chain

    def test_a_third_edge_at_a_vertex_other_faces_a_corner_or_a_straight_joint_cut_the_chain(self):
        for kind in ("line", "circle"):  # another edge at vertex 2, whatever it is: the degree is 3
            third = line((0, 2), [2, 99], [(0, 0, 1), (0, 0, -1)], kind=kind)
            self.assertEqual(fm.fusible(walk([5.0, 5.0, 5.0]) + [third]), ([[0, 1], [2, 3]], []), kind)
        rows = walk([5.0, 5.0, 5.0])
        rows[2]["sides"] = rows[3]["sides"] = (0, 2)  # the last two lie between other faces
        self.assertEqual(fm.fusible(rows), ([[0, 1], [2, 3]], []))
        for degrees in (12.0, 0.005):  # a corner; one straight edge cut in two
            self.assertEqual(fm.fusible(walk([5.0, degrees, 5.0])), ([[0, 1], [2, 3]], []), degrees)
        circle = walk([5.0, 5.0, 5.0])
        circle[1]["kind"] = "circle"
        self.assertEqual(fm.fusible(circle), ([[2, 3]], []))  # only straight edges are pieces

    def test_a_chain_is_one_sharp_target_if_all_its_pieces_are_sharp_and_the_sharp_edges_that_are_no_chord_stay(self):
        rows = walk([5.0, 5.0]) + walk([5.0, 5.0], first=10) + walk([5.0], first=20, sides=(5, 6)) + [line((7, 8), [30, 31], [(0, 0, 1), (0, 0, -1)])]
        for n in range(9):
            rows[n]["sharp"] = n != 4  # the chain of rows 3 to 5 has a piece that is not sharp
        chords, (chains, _) = fm.chord_rows(rows), fm.fusible(rows)
        self.assertEqual((chains, chords), ([[0, 1, 2], [3, 4, 5], [6, 7]], set(range(8))))
        self.assertEqual(fm.one_edge_targets(rows, chords, chains), (1, 3))  # the true edge; and with it the two chains that are sharp

    def test_a_run_that_closes_on_itself_is_a_ring_and_not_a_chain(self):
        self.assertEqual(fm.fusible(walk([9.0] * 40, ring=True)), ([], [list(range(40))]))
        both = walk([9.0] * 40, ring=True) + walk([4.0, 4.0], sides=(3, 4), first=100)
        self.assertEqual(fm.fusible(both), ([[40, 41, 42]], [list(range(40))]))


class Rates(unittest.TestCase):
    def test_every_file_gets_a_name_of_its_own_so_that_the_json_loses_none(self):
        self.assertEqual(fm.labels(["/a/x/m.step", "/a/y/m.step"]), ["x", "y"])  # a bench: NAME/medium.step
        self.assertEqual(fm.labels(["/a/x/m.step", "/a/x/n.step"]), ["m.step", "n.step"])
        self.assertEqual(fm.labels(["/a/x/m.step", "/b/x/m.step"]), ["0:m.step", "1:m.step"])

    def test_the_fan_out_strata_stop_at_4_and_19(self):
        self.assertEqual([fm.fan(n) for n in (0, 4, 5, 19, 20, 99)], ["0-4", "0-4", "5-19", "5-19", "20+", "20+"])

    def test_a_face_takes_the_rate_of_its_class_and_a_cylinder_with_many_flat_faces_the_lower_rate_of_its_fan_out(self):
        row = lambda cls, kind="plane", fan_out=0, blend=False: {"class": cls, "kind": kind, "fan_out": fan_out, "blend": blend}  # noqa: E731
        for r, want in ((row("S"), 0.97), (row("S", blend=True), 0.51), (row("Xs", blend=True), 0.63), (row("Xb"), 0.14), (row("Fa"), 0.20), (row("Ff", blend=True), 0.20),
                        (row("S", "cylinder", 4), 0.97), (row("S", "cylinder", 5), 0.09), (row("S", "cylinder", 19), 0.09), (row("S", "cylinder", 20), 0.20),
                        (row("Fa", "cylinder", 10), 0.09), (row("Xb", "cylinder", 50), 0.14), (row("S", "plane", 50), 0.97)):
            self.assertAlmostEqual(fm.face_rate(r), want, msg=r)


def rounded_box():
    box = BRepPrimAPI_MakeBox(20.0, 14.0, 10.0).Shape()
    fillet = BRepFilletAPI_MakeFillet(box)
    edges = TopExp_Explorer(box, TopAbs_EDGE)
    while edges.More():
        fillet.Add(2.0, TopoDS.Edge(edges.Current()))
        edges.Next()
    fillet.Build()
    return fillet.Shape()


def vertical_rounded():
    """The box of `rounded_box` with only its four vertical edges rounded: the sides are one ring of tangent faces, the top and the bottom stand alone."""
    box = BRepPrimAPI_MakeBox(20.0, 14.0, 10.0).Shape()
    fillet = BRepFilletAPI_MakeFillet(box)
    edges = TopExp_Explorer(box, TopAbs_EDGE)
    while edges.More():
        curve = BRepAdaptor_Curve(TopoDS.Edge(edges.Current()))
        if curve.GetType() == GeomAbs_Line and abs(curve.Line().Direction().Z()) > 0.5:
            fillet.Add(2.0, TopoDS.Edge(edges.Current()))
        edges.Next()
    fillet.Build()
    return fillet.Shape()


def plate():
    shape = BRepPrimAPI_MakeBox(40.0, 30.0, 5.0).Shape()
    for x, y in ((8.0, 8.0), (20.0, 15.0), (32.0, 22.0)):
        shape = BRepAlgoAPI_Cut(shape, BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(x, y, 0.0), gp_Dir(0, 0, 1)), 3.0, 5.0).Shape()).Shape()
    return shape


def pocketed(k):
    """A cylinder of radius 5 and height 10 with `k` pockets cut into its side (4 flat walls of each touch the side, and the 2 caps)."""
    shape = BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape()
    for n in range(k):
        turn = gp_Trsf()
        turn.SetRotation(gp_Ax1(gp_Pnt(0, 0, 0), gp_Dir(0, 0, 1)), 2 * math.pi * (n + 0.5) / k)
        pocket = BRepPrimAPI_MakeBox(gp_Pnt(3.5, -0.4, 4.0), gp_Pnt(6.0, 0.4, 6.0)).Shape()
        shape = BRepAlgoAPI_Cut(shape, BRepBuilderAPI_Transform(pocket, turn, True).Shape()).Shape()
    return shape


SAMPLES = {"rounded box": lambda: (rounded_box(),) * 2, "plate": lambda: (plate(),) * 2, "pocketed 1": lambda: (pocketed(1),) * 2, "prism 60": lambda: (tfc.Shapes.prism(60, 5.0, 10.0),) * 2,
           "cut chain": lambda: (vertical_rounded(), rounded_box())}


@unittest.skipUnless(fcl.HAVE_OCC, "OpenCASCADE is not installed (pip install cadquery-ocp numpy)")
class Metrics(unittest.TestCase):
    def measure(self, folder, ours, original, scale=1.0, turn=0.0):
        paths = [os.path.join(folder, "ours.step"), os.path.join(folder, "original.step")]
        for shape, path in zip((ours, original), paths):
            tkt.write_step(tfc.Shapes.moved(shape, scale, turn), path)
        return fm.measure(*paths, 0.0)

    def test_every_count_is_the_same_at_three_sizes_and_turned(self):
        for name, make in SAMPLES.items():
            seen = []
            for scale in (0.1, 1.0, 10.0):
                for turn in (0.0, 0.64):
                    with tempfile.TemporaryDirectory() as folder:
                        seen.append(self.measure(folder, *make(), scale, turn))
            for s in seen[1:]:
                self.assertEqual(s.keys(), seen[0].keys(), name)
                for k in s:
                    self.assertAlmostEqual(s[k], seen[0][k], msg="%s %s" % (name, k))

    def test_a_box_with_every_edge_rounded_is_s_blend_and_a_plate_with_holes_is_s_and_the_expected_share_is_that_of_the_class(self):
        with tempfile.TemporaryDirectory() as folder:
            rounded = fm.summary(self.measure(folder, rounded_box(), rounded_box()))
            holes = fm.summary(self.measure(folder, plate(), plate()))
        # 6 planes and 12 cylinders; the 8 spheres at the corners are curved faces that no class takes
        self.assertEqual((rounded["n"], rounded["S"], rounded["blend"], rounded["tj3p"], rounded["curved"], rounded["whole"], rounded["fan_0-4"], rounded["sharp"], rounded["chords"]), (18, 18, 18, 18, 20, 20, 20, 0, 0))
        self.assertAlmostEqual(rounded["exp_faces"], 0.51)
        # 6 planes (the faces of the plate), 3 holes; 12 straight edges and 6 circles, all at 90 degrees
        self.assertEqual((holes["n"], holes["S"], holes["blend"], holes["curved"], holes["whole"], holes["lines"], holes["curves"], holes["sharp"], holes["chords"]), (9, 9, 0, 3, 3, 12, 6, 18, 0))
        self.assertAlmostEqual(holes["exp_faces"], 0.97)
        self.assertAlmostEqual(holes["exp_chamfer"], 0.94)
        self.assertAlmostEqual(holes["exp_fillet"], 0.79)

    def test_a_face_is_short_where_the_tangent_chain_of_the_original_has_a_face_that_none_of_ours_stands_on_and_not_where_ours_has_more(self):
        with tempfile.TemporaryDirectory() as folder:
            same = fm.summary(self.measure(folder, rounded_box(), rounded_box()))
            cut = fm.summary(self.measure(folder, vertical_rounded(), rounded_box()))  # 4 sides and 4 corners of a ring, the top and the bottom alone: the original's chain is the 26 faces
            more = fm.summary(self.measure(folder, rounded_box(), vertical_rounded()))  # the faces of the original's ring all have ours
            holes = fm.summary(self.measure(folder, plate(), plate()))  # no tangent joint: every chain is the face alone
        self.assertEqual((same["chain_short"], cut["n"], cut["chain_short"], more["chain_short"], holes["chain_short"]), (0, 10, 10, 0, 0))
        self.assertAlmostEqual(cut["chain_short_share"], 1.0)
        self.assertEqual(same["chain_short_share"], 0.0)

    def test_a_cylinder_with_pockets_in_its_side_is_counted_by_the_flat_faces_around_it_and_costs_its_share(self):
        for k, fan, edges30, exp in ((0, "fan_0-4", 0, 0.97), (1, "fan_5-19", 0, (7 * 0.97 + 0.09) / 8), (8, "fan_20+", 1, (42 * 0.97 + 0.20) / 43)):
            with tempfile.TemporaryDirectory() as folder:
                s = fm.summary(self.measure(folder, pocketed(k), pocketed(k)))
            self.assertEqual((s["curved"], s["cyl"], s[fan], s["edges30"], s["cyl_fan_5p"]), (1, 1, 1, edges30, int(k > 0)), k)
            self.assertAlmostEqual(s["exp_faces"], exp, msg=k)

    def test_a_cylinder_shorter_than_the_one_of_the_original_is_a_part_of_it_and_one_where_the_original_has_none_is_unmatched(self):
        with tempfile.TemporaryDirectory() as folder:
            part = fm.summary(self.measure(folder, BRepPrimAPI_MakeCylinder(5.0, 5.0).Shape(), BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape()))
            whole = fm.summary(self.measure(folder, BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape(), BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape()))
            none = fm.summary(self.measure(folder, BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape(), BRepPrimAPI_MakeBox(10.0, 10.0, 10.0).Shape()))
        self.assertEqual((part["partial"], part["whole"], part["unmatched"]), (1, 0, 0))
        self.assertEqual((whole["partial"], whole["whole"], whole["unmatched"]), (0, 1, 0))
        self.assertEqual((none["partial"], none["whole"], none["unmatched"]), (0, 0, 1))

    def test_the_edges_of_a_prism_that_stands_for_a_cylinder_are_chords_when_they_turn_by_under_ten_degrees_and_a_true_circle_is_none(self):
        for sides, chords in ((60, 120), (40, 80), (30, 0), (12, 0)):
            with tempfile.TemporaryDirectory() as folder:
                s = fm.summary(self.measure(folder, tfc.Shapes.prism(sides, 5.0, 10.0), tfc.Shapes.prism(sides, 5.0, 10.0)))
            self.assertEqual((s["chords"], s["sharp_chords"], s["faces_chord"]), (chords, chords, sides + 2 if chords else 0), sides)  # the edges of the top and the bottom, and every face that has one
            self.assertEqual((s["chains"], s["chain_edges"], s["chains_closed"]), (0, 0, 0))  # every chord lies between the top and a facet of its own: nothing can be merged
            if sides == 60:  # the vertical edges turn by 6 degrees: they are not sharp, and the chords are all the sharp edges
                self.assertEqual(s["sharp"], 120)
                self.assertAlmostEqual(s["exp_chamfer"], 0.47)
        with tempfile.TemporaryDirectory() as folder:
            circle = fm.summary(self.measure(folder, BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape(), BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape()))
        self.assertEqual((circle["chords"], circle["curves"], circle["lines"]), (0, 2, 0))


@unittest.skipUnless(fcl.HAVE_OCC, "OpenCASCADE is not installed (pip install cadquery-ocp numpy)")
class Command(unittest.TestCase):
    def folder(self, root, name, shapes):
        os.makedirs(os.path.join(root, name))
        for part, shape in shapes.items():
            tkt.write_step(shape, os.path.join(root, name, part + ".step"))
        return os.path.join(root, name)

    def run_main(self, *args):
        shown = io.StringIO()
        with contextlib.redirect_stdout(shown), contextlib.redirect_stderr(io.StringIO()), mock.patch.object(sys, "argv", ["fusion_metrics.py", "--min-area", "0", *args]):
            try:
                fm.main()
                status = 0
            except SystemExit as e:
                status = e.code
        return status, shown.getvalue()

    def test_pairs_give_a_table_and_a_json_with_the_totals_and_an_unreadable_file_is_named_and_exits_1_without_losing_the_others(self):
        with tempfile.TemporaryDirectory() as root:
            a, b = self.folder(root, "a", {"box": BRepPrimAPI_MakeBox(10.0, 14.0, 20.0).Shape(), "cyl": pocketed(1)}), os.path.join(root, "bad.step")
            with open(b, "w") as f:
                f.write("not a STEP file")
            out = os.path.join(root, "m.json")
            status, shown = self.run_main("--json", out, "--jobs", "2", *[os.path.join(a, "box.step")] * 2, *[os.path.join(a, "cyl.step")] * 2)
            self.assertEqual(status, 0, shown)
            with open(out, encoding="utf-8") as f:
                data = json.load(f)
            self.assertEqual((data["total"]["n"], data["total"]["curved"], data["files"]["box.step"]["summary"]["n"], data["rates"]["S"]["rate"]), (6 + 7 + 1, 1, 6, 0.97), shown)
            self.assertIn("ALL", shown)
            c = self.folder(root, "c", {"box": BRepPrimAPI_MakeBox(10.0, 14.0, 20.0).Shape()})  # the same file name in another folder: both are kept
            self.run_main("--json", out, *[os.path.join(a, "box.step")] * 2, *[os.path.join(c, "box.step")] * 2)
            with open(out, encoding="utf-8") as f:
                self.assertEqual(sorted(json.load(f)["files"]), ["a", "c"])
            status, shown = self.run_main(b, b, os.path.join(a, "box.step"), os.path.join(a, "box.step"))
            self.assertEqual(status, 1)
            self.assertIn("ERROR", shown)
            self.assertEqual(self.run_main(os.path.join(a, "box.step"))[0], 2)  # an odd number of files

    def test_compare_gives_the_difference_of_every_metric_between_two_folders_and_lists_the_parts_that_changed(self):
        with tempfile.TemporaryDirectory() as root:
            originals = self.folder(root, "orig", {"x": pocketed(1), "y": BRepPrimAPI_MakeBox(10.0, 14.0, 20.0).Shape()})
            old = self.folder(root, "old", {"x": pocketed(1), "y": BRepPrimAPI_MakeBox(10.0, 14.0, 20.0).Shape()})
            new = self.folder(root, "new", {"x": pocketed(0), "y": BRepPrimAPI_MakeBox(10.0, 14.0, 20.0).Shape()})
            status, shown = self.run_main("--compare", old, new, "--originals", originals)
            self.assertEqual(status, 0, shown)
            rows = {r.split()[0]: r.split() for r in shown.splitlines() if r.split() and r.split()[0] in fm.summary({})}
            self.assertEqual(rows["fan_5-19"][-1], "-1")  # the pockets are gone from x
            self.assertEqual(rows["fan_0-4"][-1], "+1")
            self.assertEqual(rows["n"][-1], "-5")  # x loses its 5 flat faces of the pocket
            self.assertIn("points", shown)
            changed = shown.split("parts that changed")[1]
            self.assertIn("x", changed.split()[3:])
            self.assertNotIn("\ny ", changed)


if __name__ == "__main__":
    unittest.main()
