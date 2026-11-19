#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of make_icons.py and make_icns.py (they need Pillow, and the drawing of an SVG needs
rsvg-convert: a test that needs it is skipped where it is missing).

    python -m unittest discover -s scripts -p test_make_icons.py
"""

import re
import shutil
import struct
import tempfile
import unittest
import xml.dom.minidom
from pathlib import Path

try:
    from PIL import Image
except ImportError:  # the script itself says so; the tests are skipped
    raise unittest.SkipTest("Pillow is not installed")

import make_icns
import make_icons

ROOT = make_icons.ROOT
MARK = ROOT / "brand" / "solidify-mark.svg"
RSVG = shutil.which("rsvg-convert")


def gradient(stops, t):
    """The colour of a gradient with `stops` ([(offset, (r, g, b))]) at `t`, as a renderer draws it."""
    t = max(0.0, min(1.0, t))
    for (o0, c0), (o1, c1) in zip(stops, stops[1:]):
        if t <= o1:
            f = (t - o0) / (o1 - o0)
            return tuple(a + (b - a) * f for a, b in zip(c0, c1))
    return stops[-1][1]


# `ogl`, the gradient of the first S (userSpaceOnUse, from (240, 200) to (700, 800)).
OGL = [(0.0, (0x98, 0xE2, 0xFF)), (0.45, (0x1A, 0xBF, 0xFF)), (1.0, (0x3A, 0x63, 0xFF))]


def ogl_at(x, y):
    """The colour of the first S at (x, y) of the group that the mark translates by (-23, -23)."""
    dx, dy = 700 - 240, 800 - 200
    return gradient(OGL, ((x - 240) * dx + (y - 200) * dy) / (dx * dx + dy * dy))


class Drawings(unittest.TestCase):
    def test_the_drawings_in_the_repository_are_the_ones_derived_from_the_mark(self):
        for path, text in make_icons.drawings().items():
            self.assertEqual(path.read_text(encoding="utf-8"), text, str(path.relative_to(ROOT)))

    def test_the_large_drawing_is_the_mark_itself(self):
        self.assertEqual(make_icons.LARGE.read_bytes(), MARK.read_bytes())

    def test_the_small_ones_are_well_formed_pictures_with_the_marks_own_paths_and_colours(self):
        mark = MARK.read_text(encoding="utf-8")
        for path, text in make_icons.drawings().items():
            xml.dom.minidom.parseString(text.encode("utf-8"))
            for forbidden in ("<script", "<text", "href", "http:"):
                self.assertNotIn(forbidden, text.replace('xmlns="http://www.w3.org/2000/svg"', ""), path.name)
            self.assertIn("<title>Solidify</title>", text)
            self.assertIn('viewBox="-24 -24 1048 1048"', text)
        for name in (make_icons.SMALL, make_icons.MEDIUM):
            text = make_icons.drawings()[name]
            # The tile, the two S and their gradients are the mark's, byte for byte (the edges of
            # the mesh of the medium drawing are in a group of their own).
            shapes = re.sub(r'<g clip-path="url\(#gh\)">.*?</g>', "", text, flags=re.S)
            paths = re.findall(r'<path d="([^"]{900,})"', shapes)
            # The tile twice, the second S twice, the first S, and the clip path of the medium one.
            self.assertEqual(len(paths), 5 if name == make_icons.SMALL else 6, name.name)
            for d in paths:
                self.assertIn(d, mark, name.name)
            for stop in re.findall(r'<stop [^>]*/>', text):
                self.assertIn(stop, mark, name.name)

    def test_the_small_drawing_has_no_mesh_and_the_medium_one_only_its_long_edges(self):
        drawn = make_icons.drawings()
        small, medium = drawn[make_icons.SMALL], drawn[make_icons.MEDIUM]
        self.assertNotIn("<polygon", small)
        self.assertNotIn("clip-path", small)
        self.assertNotIn("<polygon", medium)
        self.assertIn('clip-path="url(#gh)"', medium)
        # 176 edges in the mark; the medium drawing keeps those of 80 units or more.
        edges = make_icons._edges(MARK.read_text(encoding="utf-8"))
        self.assertEqual(len(edges), 176)
        kept = re.search(r'<g clip-path="url\(#gh\)"><path d="([^"]+)"', medium).group(1).count("M")
        long_ones = [
            e for e in edges
            if (float(e[0][0]) - float(e[1][0])) ** 2 + (float(e[0][1]) - float(e[1][1])) ** 2 >= 80.0 ** 2
        ]
        self.assertEqual(kept, len(long_ones))
        self.assertTrue(0 < kept < len(edges))
        self.assertLess(len(small), len(medium))

    def test_a_mark_that_changed_shape_is_refused_with_a_message(self):
        broken = MARK.read_text(encoding="utf-8").replace('fill="url(#ogl)"', 'fill="url(#other)"')
        with self.assertRaises(SystemExit) as caught:
            make_icons.simplified(broken, 18)
        self.assertIn("changed shape", str(caught.exception))

    def test_the_small_and_medium_drawings_are_derived_from_a_mark_without_editing_it(self):
        with tempfile.TemporaryDirectory() as folder:
            copy = Path(folder) / "mark.svg"
            copy.write_bytes(MARK.read_bytes())
            self.assertEqual(make_icons.drawings(copy), make_icons.drawings())


class IconFiles(unittest.TestCase):
    def frames(self, colour=(0, 0, 0, 255)):
        return [(size, Image.new("RGBA", (size, size), colour)) for size, _ in make_icons.FRAMES]

    def test_an_icon_that_is_built_checks_out_and_a_damaged_one_does_not(self):
        data = make_icons.build_ico(self.frames())
        self.assertEqual(make_icons.check_ico(data), [])
        sizes = [struct.unpack("<B", data[6 + 16 * i : 7 + 16 * i])[0] or 256 for i in range(9)]
        self.assertEqual(sizes, [16, 20, 24, 32, 40, 48, 64, 128, 256])
        self.assertTrue(make_icons.check_ico(data[:40]))
        self.assertTrue(make_icons.check_ico(b"not an icon"))
        bad = bytearray(data)
        bad[4] = 8  # eight frames are declared, nine are there
        self.assertTrue(make_icons.check_ico(bytes(bad)))

    def test_up_to_48_pixels_the_frames_are_bitmaps_and_from_64_they_are_png(self):
        data = make_icons.build_ico(self.frames())
        for i, (size, _) in enumerate(make_icons.FRAMES):
            _, _, _, _, _, bits, length, offset = struct.unpack("<BBBBHHII", data[6 + 16 * i : 22 + 16 * i])
            blob = data[offset : offset + length]
            self.assertEqual(bits, 32)
            self.assertEqual(blob[:8] == b"\x89PNG\r\n\x1a\n", size > 48, size)

    def test_the_icon_and_the_window_icon_in_the_repository_are_what_they_must_be(self):
        icons = make_icons.ICONS
        self.assertEqual(make_icons.check_ico((icons / "solidify.ico").read_bytes()), [])
        window = (icons / "window-64.rgba").read_bytes()
        self.assertEqual(len(window), 64 * 64 * 4)
        image = Image.frombytes("RGBA", (64, 64), window)
        self.assertEqual(image.getpixel((0, 0))[3], 0, "the corner of the tile is transparent")
        self.assertEqual(image.getpixel((32, 32))[3], 255, "the middle is opaque")

    def test_the_macos_icon_in_the_repository_is_well_formed_and_on_apples_grid(self):
        data = (make_icons.ICONS / "solidify.icns").read_bytes()
        self.assertEqual(make_icns.check_icns(data), [])
        # The tile of the drawing is 999.9 of 1048 units; it must be 824 of the 1024 of the square.
        self.assertAlmostEqual(make_icns.FILL * 999.9 / 1048, 824 / 1024, delta=0.005)


@unittest.skipUnless(RSVG, "rsvg-convert is not installed")
class Rendering(unittest.TestCase):
    def render(self, svg):
        with tempfile.TemporaryDirectory() as folder:
            return make_icons.rasterize_rsvg(RSVG, svg, Path(folder))

    def test_the_large_drawing_is_drawn_with_its_colours_where_the_mark_puts_them(self):
        image = self.render(make_icons.LARGE)
        self.assertEqual(image.size, (1024, 1024))
        self.assertEqual(image.getpixel((2, 2))[3], 0, "outside the tile it is transparent")
        scale = 1024 / 1048

        def at(x, y):
            """The pixel of a point of the group (the mark translates it by -23, in a box that starts at -24)."""
            return image.getpixel((round((x - 23 + 24) * scale), round((y - 23 + 24) * scale)))

        # The middle of the top bar of the first S, and of its bottom bar: the gradient `ogl`.
        for x, y in ((527, 280), (470, 720), (655, 500)):
            want = ogl_at(x, y)
            got = at(x, y)[:3]
            for g, w in zip(got, want):
                self.assertAlmostEqual(g, w, delta=8, msg=f"({x}, {y}): {got} against {tuple(round(c) for c in want)}")
            self.assertEqual(at(x, y)[3], 255)

    def test_the_small_drawing_and_the_large_one_show_the_same_s(self):
        large, small = self.render(make_icons.LARGE), self.render(make_icons.SMALL)
        # Where the first S is, the two agree (the mesh and the outline are elsewhere).
        scale = 1024 / 1048
        for x, y in ((527, 280), (470, 720), (655, 500), (300, 390)):
            p = (round((x - 23 + 24) * scale), round((y - 23 + 24) * scale))
            for a, b in zip(large.getpixel(p), small.getpixel(p)):
                self.assertAlmostEqual(a, b, delta=3)


if __name__ == "__main__":
    unittest.main()
