#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of crossos_check.py (standard library only). The converter is a stand-in script that writes a
small STEP file with the time in it, so that what is looked at is the script, not the program.

    python3 scripts/test_crossos_check.py
"""

import contextlib
import io
import os
import stat
import struct
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

import crossos_check as cc

FAKE = """\
#!{python}
import os, sys
args = sys.argv[1:]
if args[0] == "--version":
    print("solidify 0.1.0")
    sys.exit(0)
dst = args[args.index("-o") + 1]
faces = int(os.environ.get("FAKE_FACES", "3"))
body = "".join("#%d=ADVANCED_FACE('',(#1),#2,.T.);\\n" % (100 + i) for i in range(faces))
open(dst, "w").write(
    "ISO-10303-21;\\nHEADER;\\nFILE_NAME('x.step','%s',\\n  ('Solidify'),(''),'Solidify 0.1.0','Solidify 0.1.0','');\\n"
    "FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));\\nENDSEC;\\nDATA;\\n"
    "#12=CARTESIAN_POINT('',(%s,0.,0.));\\n%s#9=EDGE_CURVE('',#1,#2,#3,.T.);\\n#8=VERTEX_POINT('',#12);\\nENDSEC;\\n"
    % (os.environ.get("FAKE_TIME", "2026-12-16T08:00:00"), "5." if args[1].endswith(".3mf") else os.environ.get("FAKE_X", "5."), body)
)
print("Wrote %s: 1 solid(s), %d faces, 1 edges, 1 vertices, 1 KB" % (dst, faces))
print("Deviation: 0 mm at most.")
"""


@unittest.skipUnless(os.name == "posix", "the stand-in converter is a script with a shebang line")
class Check(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.work = Path(self._tmp.name)
        self.exe = self.work / "solidify"
        self.exe.write_text(FAKE.replace("{python}", sys.executable), encoding="utf-8")
        self.exe.chmod(self.exe.stat().st_mode | stat.S_IXUSR)

    def run_check(self, folder, **env):
        args = mock.Mock(bin=str(self.exe), out=str(self.work / folder))
        with mock.patch.dict(os.environ, env), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(cc.run(args), 0)
        return self.work / folder

    def compare(self, *folders):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            status = cc.compare(mock.Mock(folders=[str(f) for f in folders]))
        return status, out.getvalue()

    def test_a_run_writes_every_model_and_keeps_a_copy_of_each_result(self):
        folder = self.run_check("a")
        report = cc.json.loads((folder / "crossos.json").read_text(encoding="utf-8"))
        self.assertEqual(sorted(report["models"]), sorted(Path(n).stem for n in cc.models()))
        for name in cc.models():
            self.assertTrue((folder / "inputs" / name).is_file())
            self.assertTrue((folder / (Path(name).stem + ".step")).is_file())
        self.assertEqual(report["models"]["turned"]["faces"], 3)
        self.assertEqual(report["models"]["turned"]["deviation"], "Deviation: 0 mm at most.")

    def test_the_time_of_the_header_is_not_in_the_hash_but_a_number_is(self):
        a = self.run_check("a", FAKE_TIME="2026-12-16T08:00:00")
        b = self.run_check("b", FAKE_TIME="2027-01-01T23:59:59")
        status, text = self.compare(a, b)
        self.assertEqual(status, 0, text)
        self.assertIn("ALL IDENTICAL", text)
        self.assertEqual(text.count("identical"), len(cc.models()))  # one line per model

    def test_numbers_that_differ_a_little_pass_and_are_measured(self):
        a = self.run_check("a")
        b = self.run_check("b", FAKE_X="5.000000001")
        status, text = self.compare(a, b)
        self.assertEqual(status, 0, text)
        self.assertIn("same structure, 1 of 3 numbers differ: largest difference 1e-09 (relative 2e-10)", text)
        self.assertIn("%d models: same structure, largest difference 1e-09 (relative 2e-10), within the threshold" % (len(cc.models())), text)
        self.assertNotIn("ALL IDENTICAL", text)

    def test_numbers_that_differ_a_lot_fail(self):
        a = self.run_check("a")
        b = self.run_check("b", FAKE_X="5.5")
        status, text = self.compare(a, b)
        self.assertEqual(status, 1, text)
        self.assertIn("same structure, 1 of 3 numbers differ: largest difference 0.5 (relative 0.0909); 1 of them beyond the threshold", text)
        self.assertIn("file(s) differ from the reference in structure or beyond the threshold", text)

    def test_the_threshold_is_the_larger_of_an_absolute_and_a_relative_one(self):
        self.assertTrue(cc.close(0.0, cc.ABS_TOL / 2))  # small numbers: the absolute one
        self.assertFalse(cc.close(0.0, cc.ABS_TOL * 2))
        self.assertTrue(cc.close(1e6, 1e6 * (1 + cc.REL_TOL / 2)))  # big numbers: the relative one
        self.assertFalse(cc.close(1e6, 1e6 * (1 + cc.REL_TOL * 2)))
        self.assertTrue(2.8e-6 <= cc.ABS_TOL and 4.3e-5 <= cc.REL_TOL)  # what Linux and Windows differed by

    def test_other_entities_are_counted(self):
        a = self.run_check("a")
        b = self.run_check("b", FAKE_FACES="5")
        status, text = self.compare(a, b)
        self.assertEqual(status, 1, text)
        self.assertIn("other entities: faces 3/5", text)

    def test_a_copy_that_is_not_in_the_folder_is_said_and_is_not_an_error(self):
        a = self.run_check("a")
        b = self.run_check("b", FAKE_X="5.000000001")
        (b / "turned.step").unlink()
        status, text = self.compare(a, b)
        self.assertEqual(status, 1, text)
        self.assertIn("not in the folder", text)

    def test_a_model_that_is_another_file_is_not_compared(self):
        a = self.run_check("a")
        b = self.run_check("b")
        report = cc.json.loads((b / "crossos.json").read_text(encoding="utf-8"))
        report["models"]["prism"]["input_sha256"] = "0" * 64  # another file than the reference's
        (b / "crossos.json").write_text(cc.json.dumps(report), encoding="utf-8")
        status, text = self.compare(a, b)
        self.assertEqual(status, 1, text)
        self.assertIn("the model itself is another file here", text)

    def test_the_prism_is_a_closed_solid_and_always_the_same(self):
        data = cc.prism()
        self.assertEqual(data, cc.prism())
        (count,) = struct.unpack("<I", data[80:84])
        self.assertEqual(len(data), 84 + 50 * count)
        edges = {}
        for i in range(count):
            at = 84 + 50 * i + 12
            corners = [struct.unpack("<3f", data[at + 12 * k : at + 12 * k + 12]) for k in range(3)]
            for k in range(3):
                edge = (corners[k], corners[(k + 1) % 3])
                edges[edge] = edges.get(edge, 0) + 1
        # Closed and consistently turned: every edge once in each direction.
        for (p, q), n in edges.items():
            self.assertEqual((n, edges.get((q, p))), (1, 1), (p, q))

    def test_the_turned_parts_are_closed_solids_that_face_out_and_every_format_has_the_same_triangles(self):
        for profile in (cc.TURNED, cc.ROUNDED):
            triangles = cc.revolve(profile)
            volume = sum((a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6 for a, b, c in triangles)
            self.assertGreater(volume, 0)  # facing out
            edges = {}
            for t in triangles:
                for k in range(3):
                    edge = (t[k], t[(k + 1) % 3])
                    edges[edge] = edges.get(edge, 0) + 1
            for (p, q), n in edges.items():
                self.assertEqual((n, edges.get((q, p))), (1, 1), (p, q))
        vertices, faces = cc.indexed(cc.revolve(cc.TURNED))
        self.assertIn(("v %s %s %s" % tuple(map(cc.num, vertices[5]))).encode(), cc.obj(cc.revolve(cc.TURNED)))
        self.assertIn(b"element face %d" % len(faces), cc.ply(cc.revolve(cc.TURNED)))

    def test_the_models_are_the_same_bytes_every_time_and_the_3mf_is_a_zip_with_a_unit(self):
        self.assertEqual(cc.models(), cc.models())
        with zipfile.ZipFile(io.BytesIO(cc.models()["turned-inch.3mf"])) as z:
            self.assertEqual(z.namelist(), ["[Content_Types].xml", "_rels/.rels", "3D/3dmodel.model"])
            self.assertIn('unit="inch"', z.read("3D/3dmodel.model").decode())

    def test_the_3mf_is_the_same_bytes_on_every_system(self):
        # zipfile writes the system that made an entry (0 on Windows, 3 elsewhere) into the file
        with mock.patch.object(sys, "platform", "win32"):
            on_windows = cc.models()["turned-inch.3mf"]
        with mock.patch.object(sys, "platform", "linux"):
            on_linux = cc.models()["turned-inch.3mf"]
        self.assertEqual(on_windows, on_linux)

    def test_the_inputs_can_be_written_alone(self):
        folder = self.work / "only"
        with mock.patch.object(sys, "argv", ["crossos_check.py", "inputs", "--out", str(folder)]), contextlib.redirect_stdout(io.StringIO()) as printed:
            self.assertEqual(cc.main(), 0)
        self.assertEqual(sorted(p.name for p in folder.iterdir()), sorted(cc.models()))
        self.assertEqual(sorted(printed.getvalue().split()), sorted(cc.models()))

    def test_the_numbers_of_a_step_file_are_told_from_the_names_and_the_entities(self):
        skeleton, numbers = cc.split("#12=CARTESIAN_POINT('x 1.5',(5.,-0.25,1.E15));\n#13=AXIS2_PLACEMENT_3D('',#12,#4,#5);")
        self.assertEqual(numbers, ["5.", "-0.25", "1.E15"])
        self.assertIn("AXIS2_PLACEMENT_3D", skeleton)
        self.assertIn("#12", skeleton)


if __name__ == "__main__":
    unittest.main()
