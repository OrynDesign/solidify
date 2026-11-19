#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of make_macos_bundle.py (standard library only; they run on any system).

    python -m unittest discover -s scripts        (from the repository root)
    python scripts/test_make_macos_bundle.py

The tests of the window read the same `Info.plist.in` (`src/macos.rs`); these ones read the
bundle that the script makes from it, and what `--check` says of a bundle that is broken.
"""

import plistlib
import shutil
import stat
import tempfile
import unittest
from pathlib import Path

import make_macos_bundle as mb


class Bundle(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.work = Path(self._tmp.name)
        # Any file will do for the program: only its name and its mode are looked at.
        self.gui = self.work / "solidify-gui"
        self.gui.write_bytes(b"not a Mach-O file")
        self.app = mb.make(self.gui, self.work / "out", "1.2.3")

    def plist(self):
        return plistlib.loads((self.app / "Contents" / "Info.plist").read_bytes())

    def write_plist(self, edit):
        data = self.plist()
        edit(data)
        (self.app / "Contents" / "Info.plist").write_bytes(plistlib.dumps(data))

    def test_the_bundle_that_is_made_is_well_formed(self):
        self.assertEqual(mb.check(self.app), [])
        plist = self.plist()
        self.assertEqual(plist["CFBundleShortVersionString"], "1.2.3")
        self.assertEqual(plist["CFBundleVersion"], "1.2.3")
        self.assertEqual(plist["CFBundleExecutable"], "Solidify")
        self.assertEqual((self.app / "Contents" / "PkgInfo").read_bytes(), b"APPL????")
        program = self.app / "Contents" / "MacOS" / "Solidify"
        self.assertTrue(program.stat().st_mode & stat.S_IXUSR)

    def test_every_extension_the_program_reads_is_in_the_bundle(self):
        extensions = {e for d in self.plist()["CFBundleDocumentTypes"] for e in d["CFBundleTypeExtensions"]}
        self.assertEqual(extensions, {"stl", "3mf", "obj", "ply"})

    def test_a_bundle_that_is_made_twice_in_one_place_is_refused(self):
        with self.assertRaises(SystemExit):
            mb.make(self.gui, self.work / "out", "1.2.3")

    def test_the_check_names_what_is_missing(self):
        icon = self.app / "Contents" / "Resources" / "solidify.icns"
        program = self.app / "Contents" / "MacOS" / "Solidify"
        broken = {
            "is not executable": lambda: program.chmod(0o644),
            "is not in Contents/MacOS": lambda: program.unlink(),
            "is not in Contents/Resources": lambda: icon.unlink(),
            "the length in the header": lambda: icon.write_bytes(icon.read_bytes()[:1000]),
            "has no CFBundleIdentifier": lambda: self.write_plist(lambda d: d.pop("CFBundleIdentifier")),
            "has no CFBundleDocumentTypes": lambda: self.write_plist(lambda d: d.pop("CFBundleDocumentTypes")),
            "has no extension": lambda: self.write_plist(
                lambda d: d["CFBundleDocumentTypes"][0].pop("CFBundleTypeExtensions")
            ),
            "no document type": lambda: self.write_plist(lambda d: d.update(CFBundleDocumentTypes=[])),
            "still has @VERSION@": lambda: (self.app / "Contents" / "Info.plist").write_text(
                (self.app / "Contents" / "Info.plist").read_text().replace("1.2.3", "@VERSION@", 1)
            ),
        }
        good = self.work / "good.app"
        shutil.copytree(self.app, good)
        for expected, damage in broken.items():
            with self.subTest(expected):
                shutil.rmtree(self.app)
                shutil.copytree(good, self.app)
                damage()
                problems = " | ".join(mb.check(self.app))
                self.assertTrue(problems, "a broken bundle passed")
                self.assertIn(expected, problems)

    def test_a_missing_bundle_is_a_problem_not_an_exception(self):
        self.assertTrue(mb.check(self.work / "none.app"))


if __name__ == "__main__":
    unittest.main()
