#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests for scripts/make_3mf_slicers.py. Run from the repository root:

    python -m unittest discover -s scripts          (Python 3.6 or later, standard library only)

Set SOLIDIFY to the path of the `solidify` program to run the command line over every package too
(`python scripts/make_3mf_slicers.py OUT_DIR --check $SOLIDIFY` does the same by hand).
"""
import os
import subprocess
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ET
import zipfile
from collections import Counter

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import make_3mf_slicers as m  # noqa: E402

CORE = "{" + m.CORE + "}"


def edges(triangles):
    """Every directed edge of the triangles, as a pair of rounded corners."""
    key = lambda p: tuple(round(c, 6) for c in p)  # noqa: E731
    out = Counter()
    for a, b, c in triangles:
        for u, v in ((a, b), (b, c), (c, a)):
            out[(key(u), key(v))] += 1
    return out


def is_closed(triangles):
    """Every edge is used once in each direction: closed, manifold and consistently oriented."""
    found = edges(triangles)
    return all(n == 1 and found.get((v, u)) == 1 for (u, v), n in found.items())


class Shapes(unittest.TestCase):
    def test_the_shapes_are_closed_and_face_outwards(self):
        for name, shape, volume in (
            ("box", m.box(0, 0, 0, 2, 3, 4), 24.0),
            ("bracket", m.bracket(), 1536.0),
        ):
            self.assertTrue(is_closed(shape), name)
            self.assertAlmostEqual(m.signed_volume(shape), volume, msg=name)

    def test_the_bracket_has_twenty_triangles_in_one_shell(self):
        self.assertEqual(len(m.bracket()), 20)
        self.assertEqual(m.extent(m.bracket()), (20, 20, 6))

    def test_an_stl_is_read_back_and_centred(self):
        import struct

        shape = m.box(10, 20, 5, 14, 26, 9)
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "box.stl")
            with open(path, "wb") as f:
                f.write(b"test".ljust(80, b"\0") + struct.pack("<I", len(shape)))
                for t in shape:
                    f.write(struct.pack("<12fH", 0, 0, 0, *[c for p in t for c in p], 0))
            read = m.read_stl(path)
        self.assertEqual(len(read), 12)
        moved = m.centred(read)
        self.assertEqual(m.extent(moved), (4, 6, 4))
        self.assertEqual(min(p[2] for t in moved for p in t), 0)
        self.assertAlmostEqual(min(p[0] for t in moved for p in t), -2)


class Transforms(unittest.TestCase):
    def test_a_transform_moves_a_point_by_the_rows_of_the_matrix(self):
        scale_and_move = [2, 0, 0, 0, 1, 0, 0, 0, 1, 10, 20, 30]
        self.assertEqual(m.apply(scale_and_move, (1, 1, 1)), (12, 21, 31))
        turn = [0, 1, 0, -1, 0, 0, 0, 0, 1, 0, 0, 0]
        self.assertEqual(m.apply(turn, (1, 0, 0)), (0, 1, 0))
        self.assertEqual(m.det(turn), 1)

    def test_composition_does_the_first_transform_first(self):
        turn = [0, 1, 0, -1, 0, 0, 0, 0, 1, 0, 0, 0]
        shift = [1, 0, 0, 0, 1, 0, 0, 0, 1, 5, 0, 0]
        self.assertEqual(m.apply(m.then(turn, shift), (1, 0, 0)), (5, 1, 0))
        self.assertEqual(m.apply(m.then(shift, turn), (1, 0, 0)), (0, 6, 0))

    def test_a_mirror_turns_the_winding_round_and_the_volume_stays_positive(self):
        mirror = [-1, 0, 0, 0, 1, 0, 0, 0, 1, 3, 0, 0]
        shape = m.box(0, 0, 0, 2, 2, 2)
        self.assertLess(m.det(mirror), 0)
        moved = m.placed(shape, mirror)
        self.assertTrue(is_closed(moved))
        self.assertAlmostEqual(m.signed_volume(moved), 8.0)


def parse(files, name):
    data = files[name]
    return ET.fromstring(data if isinstance(data, bytes) else data.encode("utf-8"))


class Packages(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.part = m.bracket()
        cls.cases = m.make_cases(cls.part)

    def test_there_is_a_case_for_each_style_and_every_outcome(self):
        names = set(self.cases)
        for wanted in ("bambu", "bambu-production", "prusa", "cura", "mirrored", "nested"):
            self.assertIn(wanted, names)
        results = {case.result for case in self.cases.values()}
        self.assertEqual(results, {"read", "read, notice", "objects", "shells", "refuse"})

    def test_every_package_is_a_zip_whose_xml_parts_are_well_formed(self):
        with tempfile.TemporaryDirectory() as folder:
            for name, case in self.cases.items():
                path = os.path.join(folder, name + ".3mf")
                m.write_package(path, case.files)
                with zipfile.ZipFile(path) as package:
                    self.assertIsNone(package.testzip(), name)
                    names = package.namelist()
                    self.assertEqual(names[0], "[Content_Types].xml", name)
                    for part in names:
                        if part.endswith((".model", ".rels", ".xml", ".config")) and not part.endswith(
                            "project_settings.config"
                        ):
                            if part.endswith(".config") and name.startswith("prusa") and "Slic3r_PE.config" in part:
                                continue
                            ET.fromstring(package.read(part))

    def test_the_relationships_point_at_parts_that_are_there(self):
        for name, case in self.cases.items():
            rels = parse(case.files, "_rels/.rels")
            targets = [r.get("Target") for r in rels if r.get("Type") == m.REL_MODEL]
            self.assertEqual(len(targets), 1, name)
            self.assertIn(targets[0].lstrip("/"), case.files, name)

    def test_bambu_parts_are_components_and_the_settings_name_them_by_the_same_ids(self):
        case = self.cases["bambu-modifier"]
        model = parse(case.files, "3D/3dmodel.model")
        objects = {o.get("id"): o for o in model.iter(CORE + "object")}
        holder = [o for o in objects.values() if o.find(CORE + "components") is not None]
        self.assertEqual(len(holder), 1)
        components = [c.get("objectid") for c in holder[0].iter(CORE + "component")]
        settings = parse(case.files, "Metadata/model_settings.config")
        object_ids = [o.get("id") for o in settings.findall("object")]
        part_ids = [p.get("id") for p in settings.iter("part")]
        self.assertEqual(object_ids, [holder[0].get("id")])
        self.assertEqual(sorted(part_ids), sorted(components))
        subtypes = sorted(p.get("subtype") for p in settings.iter("part"))
        self.assertEqual(subtypes, ["modifier_part", "normal_part"])
        # The item places the object that holds the components.
        item = next(model.iter(CORE + "item"))
        self.assertEqual(item.get("objectid"), holder[0].get("id"))
        self.assertEqual(item.get("printable"), "1")

    def test_the_production_layout_keeps_the_meshes_in_a_file_of_their_own(self):
        case = self.cases["bambu-production"]
        self.assertIn("3D/Objects/object_1.model", case.files)
        self.assertIn("3D/_rels/3dmodel.model.rels", case.files)
        root = parse(case.files, "3D/3dmodel.model")
        self.assertEqual(list(root.iter(CORE + "mesh")), [], "no mesh in the root model")
        self.assertIn("requiredextensions", root.attrib)
        component = next(root.iter(CORE + "component"))
        self.assertEqual(component.get("{" + m.PRODUCTION + "}path"), "/3D/Objects/object_1.model")
        self.assertEqual(len(list(parse(case.files, "3D/Objects/object_1.model").iter(CORE + "triangle"))), 20)

    def test_prusa_volumes_partition_the_triangles_of_the_one_mesh(self):
        case = self.cases["prusa-modifier"]
        model = parse(case.files, "3D/3dmodel.model")
        triangles = list(model.iter(CORE + "triangle"))
        config = parse(case.files, "Metadata/Slic3r_PE_model.config")
        volumes = list(config.iter("volume"))
        ranges = [(int(v.get("firstid")), int(v.get("lastid"))) for v in volumes]
        self.assertEqual(ranges[0][0], 0)
        self.assertEqual(ranges[-1][1], len(triangles) - 1)
        self.assertEqual([b[0] - a[1] for a, b in zip(ranges, ranges[1:])], [1] * (len(ranges) - 1))
        kinds = [
            next(
                x.get("value")
                for x in v.iter("metadata")
                if x.get("key") == "volume_type"
            )
            for v in volumes
        ]
        self.assertEqual(kinds, ["ModelPart", "ParameterModifier"])

    def test_cura_keeps_the_height_in_y_and_stands_the_part_up_in_the_item(self):
        case = self.cases["cura"]
        model = parse(case.files, "3D/3dmodel.model")
        vertices = [
            tuple(float(v.get(a)) for a in "xyz") for v in model.iter(CORE + "vertex")
        ]
        # The part is 6 high (z from -3 to 3): in Cura's frame that is y.
        ys = [v[1] for v in vertices]
        self.assertEqual((min(ys), max(ys)), (-3, 3))
        item = next(model.iter(CORE + "item"))
        transform = [float(n) for n in item.get("transform").split()]
        self.assertEqual(len(transform), 12)
        self.assertEqual(m.det(transform), 1)
        # What the item makes of the stored mesh is the part moved by (105, 105, 0).
        stood = [m.apply(transform, v) for v in vertices]
        wanted = {tuple(round(c, 6) for c in (x + 105, y + 105, z)) for t in self.part for (x, y, z) in t}
        self.assertEqual({tuple(round(c, 6) for c in p) for p in stood}, wanted)

    def test_the_cases_that_are_refused_say_what_the_message_must_name(self):
        for name, case in self.cases.items():
            if case.result == "refuse":
                self.assertTrue(case.message, name)

    def test_every_case_that_is_read_is_a_closed_solid_where_the_build_puts_it(self):
        for name, case in self.cases.items():
            if case.result != "refuse":
                moved = m.placed(self.part, case.placed_by)
                self.assertTrue(is_closed(moved), name)
                self.assertGreater(m.signed_volume(moved), 0, name)

    def test_the_mesh_is_written_with_shared_vertices_and_nine_digits(self):
        model = parse(self.cases["prusa"].files, "3D/3dmodel.model")
        vertices = list(model.iter(CORE + "vertex"))
        self.assertEqual(len(vertices), 12)
        self.assertEqual(len(list(model.iter(CORE + "triangle"))), 20)
        self.assertEqual(m.number(1 / 3), "0.333333333")
        self.assertEqual(m.number(-0.0), "0")
        self.assertEqual(m.number(128), "128")


@unittest.skipUnless(os.environ.get("SOLIDIFY"), "set SOLIDIFY to the path of the solidify program")
class CommandLine(unittest.TestCase):
    def test_the_program_does_with_every_package_what_the_case_promises(self):
        part = m.bracket()
        cases = m.make_cases(part)
        with tempfile.TemporaryDirectory() as folder:
            for case in cases.values():
                m.write_package(os.path.join(folder, case.name + ".3mf"), case.files)
            wrong = m.check(os.environ["SOLIDIFY"], folder, list(cases.values()), part)
        self.assertEqual(wrong, 0)


if __name__ == "__main__":
    unittest.main()
