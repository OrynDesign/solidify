#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of fusion_pieces.py on shapes made here (a cylinder against the prism that stands for it, a square against a grid of sewn triangles, a
box with a square hole against itself), each at three sizes and turned: the pieces, the heaps and the faces in them do not change with the size or
the turn, a face with a hole is counted under its own true face, and `--compare` says WORSE exactly where the numbers went up. They need
OpenCASCADE and skip without it.

    python3 -m unittest discover -s scripts -p test_fusion_pieces.py     (from the repository root)
"""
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
import fusion_pieces as fp  # noqa: E402
import test_fusion_classes as tfc  # noqa: E402

if fcl.HAVE_OCC:
    from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakePolygon, BRepBuilderAPI_Sewing
    from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox, BRepPrimAPI_MakeCylinder
    from OCP.IFSelect import IFSelect_RetDone
    from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer
    from OCP.gp import gp_Pnt


def polygon_face(points):
    wire = BRepBuilderAPI_MakePolygon()
    for p in points:
        wire.Add(gp_Pnt(*p))
    wire.Close()
    return BRepBuilderAPI_MakeFace(wire.Wire()).Face()


def square(side=10.0):
    return polygon_face([(0, 0, 0), (side, 0, 0), (side, side, 0), (0, side, 0)])


def triangle_grid(n, side=10.0):
    """The square of `square` as a shell of 2 n n triangles that share their edges: what a mesh is."""
    sewing = BRepBuilderAPI_Sewing(1e-6 * side)
    for i in range(n):
        for j in range(n):
            p = lambda a, b: (side * a / n, side * b / n, 0.0)  # noqa: E731
            sewing.Add(polygon_face([p(i, j), p(i + 1, j), p(i + 1, j + 1)]))
            sewing.Add(polygon_face([p(i, j), p(i + 1, j + 1), p(i, j + 1)]))
    sewing.Perform()
    return sewing.SewedShape()


def measure(original, ours, scale=1.0, turn=0.0):
    move = lambda s: fcl.Step(tfc.Shapes.moved(s, scale, turn))  # noqa: E731
    return fp.measure(move(original), move(ours))


@unittest.skipUnless(fcl.HAVE_OCC, "OpenCASCADE is not installed (pip install cadquery-ocp numpy)")
class Pieces(unittest.TestCase):
    def test_a_cylinder_against_its_prism_is_one_true_face_in_24_pieces_whatever_the_size_and_the_turn(self):
        for scale in (0.1, 1.0, 10.0):
            for turn in (0.0, 0.64):
                m = measure(BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape(), tfc.Shapes.prism(24, 5.0, 10.0), scale, turn)
                self.assertEqual((m["faces"], m["true_faces"], m["excess"], m["broken"], m["empty"]), (26, 3, 23, 1, 0), (scale, turn))
                self.assertEqual({k: (t["faces"], t["pieces"], t["broken"]) for k, t in m["types"].items() if t["faces"]},
                                 {"plane": (2, 2, 0), "cylinder": (1, 24, 1)}, (scale, turn))
                self.assertEqual((m["tiny"], m["heaps"], m["heap_faces"]), (0, 0, 0))  # the facets have 4 edges
                self.assertEqual([w["pieces"] for w in m["worst"]], [24])

    def test_a_grid_of_triangles_is_a_heap_from_20_faces_and_crumbs_below_whatever_the_size_and_the_turn(self):
        for scale in (0.1, 1.0, 10.0):
            for turn in (0.0, 0.64):
                m = measure(square(), triangle_grid(4), scale, turn)  # 32 triangles
                self.assertEqual((m["true_faces"], m["excess"], m["tiny"], m["heaps"], m["heap_faces"], m["loose"]), (1, 31, 32, 1, 32, 0), (scale, turn))
                heap = m["heaps_list"][0]
                self.assertEqual((heap["faces"], heap["true_faces"], heap["under"][0]["kind"], heap["under"][0]["pieces"]), (32, 1, "plane", 32))
                self.assertAlmostEqual(heap["under"][0]["area"], 100.0 * scale**2, delta=1e-6 * scale**2)
                if turn == 0.0:  # the size is the diagonal of the box along the axes, which a turn changes
                    self.assertAlmostEqual(heap["size"], 10.0 * 2**0.5 * scale, delta=1e-4 * scale)
                m = measure(square(), triangle_grid(3), scale, turn)  # 18 triangles: under the limit
                self.assertEqual((m["excess"], m["tiny"], m["heaps"], m["heap_faces"], m["loose"]), (17, 18, 0, 0, 18), (scale, turn))

    def test_a_face_with_a_hole_is_counted_under_itself_not_under_the_wall_of_the_hole_its_centre_of_mass_is_nearest_to(self):
        plate = BRepAlgoAPI_Cut(BRepPrimAPI_MakeBox(gp_Pnt(-10, -10, 0), 20, 20, 2).Shape(), BRepPrimAPI_MakeBox(gp_Pnt(-6, -6, -1), 12, 12, 4).Shape()).Shape()
        for scale in (0.1, 10.0):
            m = measure(plate, plate, scale, 0.64)
            self.assertEqual((m["faces"], m["excess"], m["broken"], m["empty"], m["unplaced"]), (10, 0, 0, 0, 0), scale)

    def test_the_nearest_true_face_is_the_one_step_locate_finds_on_the_faces_of_a_prism_a_grid_and_a_plate_with_a_hole(self):
        plate = BRepAlgoAPI_Cut(BRepPrimAPI_MakeBox(gp_Pnt(-10, -10, 0), 20, 20, 2).Shape(), BRepPrimAPI_MakeBox(gp_Pnt(-6, -6, -1), 12, 12, 4).Shape()).Shape()
        for original, ours in ((BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape(), tfc.Shapes.prism(24, 5.0, 10.0)), (square(), triangle_grid(3)), (plate, plate)):
            original, ours = fcl.Step(original), fcl.Step(ours)
            points = [ours.inside(i) for i in range(len(ours.faces))]
            self.assertEqual([fp.nearest(original, p, {}) for p in points], [original.locate(p)[0] for p in points])

    def write(self, shape, path):
        writer = STEPControl_Writer()
        writer.Transfer(shape, STEPControl_AsIs)
        self.assertEqual(writer.Write(path), IFSelect_RetDone)

    def run_main(self, *args):
        out = io.StringIO()
        with mock.patch.object(sys, "argv", ["fusion_pieces.py", *args]), contextlib.redirect_stdout(out):
            code = fp.main()
        return code, out.getvalue()

    def test_a_kit_is_measured_part_by_part_and_compare_says_worse_where_the_pieces_or_the_heaps_went_up_and_only_there(self):
        with tempfile.TemporaryDirectory() as d:
            for run, n in (("old", 4), ("new", 5)):
                kit = os.path.join(d, run)
                os.mkdir(kit)
                self.write(square(), os.path.join(kit, "grid__original.step"))
                self.write(triangle_grid(n), os.path.join(kit, "grid__ours.step"))
                self.write(BRepPrimAPI_MakeCylinder(5.0, 10.0).Shape(), os.path.join(kit, "can__original.step"))
                self.write(tfc.Shapes.prism(24, 5.0, 10.0), os.path.join(kit, "can__ours.step"))
                self.write(square(), os.path.join(kit, "lonely__ours.step"))  # no original: left out
                code, text = self.run_main("--kit", kit, "--json", os.path.join(d, run + ".json"))
                self.assertEqual(code, 0)
                self.assertIn("grid", text)
                self.assertNotIn("lonely", text)
            old, new = (os.path.join(d, r + ".json") for r in ("old", "new"))
            with open(old, encoding="utf-8") as f:
                self.assertEqual(sorted(json.load(f)["parts"]), ["can", "grid"])
            code, text = self.run_main("--compare", old, new)  # the grid went from 32 to 50 triangles
            self.assertEqual(code, 1, text)
            self.assertEqual([l.split()[0] for l in text.splitlines() if l.endswith("WORSE")], ["grid"])
            code, text = self.run_main("--compare", new, old)
            self.assertEqual((code, "WORSE" in text), (0, False), text)

    def test_two_folders_of_name_step_give_the_numbers_of_the_pair_and_leave_out_a_file_the_other_folder_lacks(self):
        with tempfile.TemporaryDirectory() as d:
            for folder in ("ours", "originals"):
                os.mkdir(os.path.join(d, folder))
            self.write(square(), os.path.join(d, "originals", "grid.step"))
            self.write(triangle_grid(4), os.path.join(d, "ours", "grid.step"))
            self.write(square(), os.path.join(d, "ours", "lonely.step"))
            code, text = self.run_main("--dir", os.path.join(d, "ours"), "--originals", os.path.join(d, "originals"), "--json", os.path.join(d, "out.json"))
            with open(os.path.join(d, "out.json"), encoding="utf-8") as f:
                parts = json.load(f)["parts"]
            self.assertEqual((code, sorted(parts), parts["grid"]["excess"], parts["grid"]["heap_faces"]), (0, ["grid"], 31, 32))

    def test_one_pair_prints_the_report_and_a_file_that_cannot_be_read_is_an_error_not_a_crash(self):
        with tempfile.TemporaryDirectory() as d:
            self.write(square(), os.path.join(d, "a.step"))
            self.write(triangle_grid(4), os.path.join(d, "b.step"))
            code, text = self.run_main(os.path.join(d, "a.step"), os.path.join(d, "b.step"))
            self.assertEqual(code, 0)
            self.assertIn("heaps of triangles (3 edges or fewer, joined by edges): 1 holding 32 faces", text)
            code, text = self.run_main(os.path.join(d, "a.step"), os.path.join(d, "missing.step"))
            self.assertEqual((code, text.startswith("ERROR")), (1, True))


if __name__ == "__main__":
    unittest.main()
