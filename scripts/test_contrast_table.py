#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of contrast_table.py (standard library only, Python 3.6 or later).

The contrast maths is written twice, here in Python and in the tests of `theme.rs`: each is a
check on the other, and the limits are the same. The note `doc/visual-identity.md` must hold
the table that the script prints from the palette of the window.

    python3 -m unittest discover -s scripts -p test_contrast_table.py
"""

import contextlib
import io
import tempfile
import unittest
from pathlib import Path

import contrast_table as ct

THEME_RS = ct.THEME


class Maths(unittest.TestCase):
    def test_the_ratios_are_wcag_ratios(self):
        self.assertAlmostEqual(ct.contrast((0, 0, 0), (255, 255, 255)), 21.0, places=9)
        self.assertAlmostEqual(ct.contrast((9, 9, 9), (9, 9, 9)), 1.0, places=9)
        # The figures the brand file gives for its own tokens (BRAND.md).
        cyan, deep, ink_blue, ink = (0x1A, 0xBF, 0xFF), (0x14, 0x95, 0xC7), (0x11, 0x7E, 0xA8), (0x0A, 0x0A, 0x09)
        self.assertAlmostEqual(ct.contrast(cyan, ct.WHITE), 2.1, delta=0.05)
        self.assertAlmostEqual(ct.contrast(deep, ct.WHITE), 3.4, delta=0.05)
        self.assertAlmostEqual(ct.contrast(ink_blue, ct.WHITE), 4.6, delta=0.05)
        self.assertAlmostEqual(ct.contrast(ink, cyan), 9.4, delta=0.05)

    def test_a_translucent_colour_is_laid_over_what_is_behind_it(self):
        self.assertEqual(ct.over((255, 255, 255), 0.5, (0, 0, 0)), (128, 128, 128))
        self.assertEqual(ct.over((10, 20, 30), 1.0, (200, 200, 200)), (10, 20, 30))
        self.assertEqual(ct.over((10, 20, 30), 0.0, (200, 200, 200)), (200, 200, 200))

    def test_a_mark_is_ink_on_a_light_disc_and_white_on_a_dark_one(self):
        self.assertEqual(ct.mark((0x1A, 0xBF, 0xFF)), ct.INK)
        self.assertEqual(ct.mark((0x11, 0x7E, 0xA8)), ct.WHITE)


class Palette(unittest.TestCase):
    def test_the_two_palettes_are_read_with_the_colour_of_the_model(self):
        found = ct.palettes()
        for mode in ("dark", "light"):
            palette = found[mode]
            for name in ("canvas", "stage_top", "stage_bottom", "glass", "popup", "field", "field_hover",
                         "text", "text_soft", "text_faint", "accent", "accent_soft", "on_accent",
                         "selection", "button", "button_hover", "on_button", "button_edge",
                         "ok", "warn", "error", "model"):
                self.assertIn(name, palette, f"{mode}: {name}")
            self.assertEqual(len(palette["model"]), 3)
        # The stage is the page gradient of the brand (BRAND.md).
        self.assertEqual(found["dark"]["stage_top"][:3], (0x0E, 0x13, 0x15))
        self.assertEqual(found["dark"]["stage_bottom"][:3], (0x03, 0x05, 0x06))
        self.assertEqual(found["light"]["stage_top"][:3], (0xFF, 0xFF, 0xFF))
        self.assertEqual(found["light"]["stage_bottom"][:3], (0xE1, 0xF7, 0xFF))

    def test_every_pair_of_the_window_meets_its_limit_in_both_looks(self):
        for mode, palette in ct.palettes().items():
            for what, ratio, where, limit in ct.measure(palette):
                self.assertGreaterEqual(ratio, limit, f"{mode}: {what} on {where} is {ratio:.2f} : 1")

    def test_the_pairs_do_not_pass_by_accident(self):
        # A palette with one text too faint is caught.
        palette = dict(ct.palettes()["dark"])
        palette["text_faint"] = (0x30, 0x38, 0x3A, 1.0)
        failing = [what for what, ratio, _, limit in ct.measure(palette) if ratio < limit]
        self.assertEqual(failing, ["text_faint"])


class Note(unittest.TestCase):
    def test_the_note_has_the_table_that_the_script_prints(self):
        with contextlib.redirect_stderr(io.StringIO()) as err, contextlib.redirect_stdout(io.StringIO()):
            status = ct.main(["--check", str(ct.NOTE)])
        self.assertEqual(status, 0, err.getvalue())

    def test_check_and_write_work_on_a_copy(self):
        with tempfile.TemporaryDirectory() as folder:
            note = Path(folder) / "note.md"
            note.write_text(f"before\n{ct.BEGIN}\nold\n{ct.END}\nafter\n", encoding="utf-8")

            def run(*arguments):
                with contextlib.redirect_stderr(io.StringIO()), contextlib.redirect_stdout(io.StringIO()):
                    return ct.main(list(arguments))

            self.assertEqual(run("--check", str(note)), 1)
            self.assertEqual(run("--write", str(note)), 0)
            self.assertEqual(run("--check", str(note)), 0)
            text = note.read_text(encoding="utf-8")
            self.assertTrue(text.startswith("before\n") and text.endswith("after\n"))
            self.assertIn("| text |", text)
            note.write_text(text.replace("| text |", "| text! |"), encoding="utf-8")
            self.assertEqual(run("--check", str(note)), 1)

    def test_a_note_without_the_markers_stops_the_script(self):
        with tempfile.TemporaryDirectory() as folder:
            note = Path(folder) / "note.md"
            note.write_text("no markers\n", encoding="utf-8")
            with self.assertRaises(SystemExit):
                with contextlib.redirect_stderr(io.StringIO()):
                    ct.main(["--check", str(note)])


if __name__ == "__main__":
    unittest.main()
