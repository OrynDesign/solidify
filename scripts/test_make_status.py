#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of make_status.py and readme_images.py (standard library only).

    python -m unittest discover -s scripts        (from the repository root)
    python scripts/test_make_status.py
"""

import contextlib
import io
import json
import re
import tempfile
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path

import make_status as ms
import readme_images as ri

NS = "{http://www.w3.org/2000/svg}"


def sample():
    """A small valid data set: three levels in every scale."""
    return {
        "as_of": "today",
        "formats": [
            {"name": "STL", "direction": "in", "detail": "binary", "level": "fusion", "today": "Closed."},
            {
                "name": "STEP",
                "direction": "out",
                "level": "basic",
                "parts": [
                    {"name": "Planes", "level": "fusion", "today": "Flat."},
                    {"name": "Curves", "level": "planned"},
                ],
            },
        ],
        "systems": [
            {
                "name": "Windows",
                "cli": {"level": "runs", "note": "Built."},
                "window": {"level": "runs"},
            },
            {"name": "macOS", "cli": {"level": "none"}, "window": {"level": "none"}},
        ],
        "checks": [
            {"name": "Tests", "state": "done", "how": "cargo test"},
            {"name": "Fonts", "state": "partly", "how": "Some."},
            {"name": "Clean PC", "state": "not-yet"},
            {"name": "Second CAD", "state": "not-yet"},
        ],
        "scales": {
            "format": {
                "about": "About formats.",
                "levels": [
                    {"key": "planned", "name": "planned", "percent": 0, "means": "No code."},
                    {"key": "basic", "name": "reads", "name_out": "writes", "percent": 30, "means": "Basic."},
                    {"key": "fusion", "name": "verified in Fusion", "percent": 90, "means": "Opened."},
                ],
            },
            "system": {
                "about": "About systems.",
                "levels": [
                    {"key": "none", "name": "none", "percent": 0, "means": "Nothing."},
                    {"key": "built", "name": "built", "percent": 30, "means": "Builds."},
                    {"key": "runs", "name": "runs", "percent": 60, "means": "Runs."},
                ],
            },
            "check": {
                "about": "About checks.",
                "levels": [
                    {"key": "not-yet", "name": "not yet", "tone": "muted", "means": "Not done."},
                    {"key": "partly", "name": "partly", "tone": "warn", "means": "In part."},
                    {"key": "done", "name": "done", "tone": "ok", "means": "Done."},
                ],
            },
        },
    }


def readme(extra=""):
    return f"# Title\n\nIntro.\n\n{ms.BEGIN}\nold block\n{ms.END}\n\n## Goal\n{extra}\nText.\n"


class Workspace:
    """A temporary folder with a data file, a README and a folder for the pictures."""

    def __init__(self, data=None, text=None):
        self.dir = tempfile.TemporaryDirectory()
        self.root = Path(self.dir.name)
        self.data_path = self.root / "doc" / "status.json"
        self.readme_path = self.root / "README.md"
        self.images = self.root / "doc"
        self.badges = self.images / "status"
        self.page = self.images / "status.md"
        self.data_path.parent.mkdir()
        self.set_data(data or sample())
        self.readme_path.write_bytes((text or readme()).encode("utf-8"))

    def set_data(self, data):
        self.data_path.write_text(json.dumps(data), encoding="utf-8")

    def run(self, check=False):
        lines = []
        count = ms.run(self.data_path, self.readme_path, self.images, check, out=lines.append)
        return count, lines

    def main(self, *extra):
        argv = ["--data", str(self.data_path), "--readme", str(self.readme_path), "--images", str(self.images)]
        err = io.StringIO()
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(err):
            code = ms.main(argv + list(extra))
        return code, err.getvalue()

    def cleanup(self):
        self.dir.cleanup()


class ValidationTests(unittest.TestCase):
    def problems(self, edit):
        data = sample()
        edit(data)
        return ms.validate(data)

    def test_the_sample_is_valid(self):
        self.assertEqual(ms.validate(sample()), [])

    def test_an_unknown_level_is_reported_where_it_is(self):
        errors = self.problems(lambda d: d["formats"][1].update(level="nope"))
        self.assertEqual(len(errors), 1)
        self.assertIn("formats[1].level", errors[0])
        self.assertIn("'nope'", errors[0])
        self.assertIn("planned, basic, fusion", errors[0])

    def test_unknown_levels_of_systems_and_checks_are_reported(self):
        errors = self.problems(lambda d: d["systems"][0]["window"].update(level="x"))
        self.assertIn("systems[0].window.level", errors[0])
        errors = self.problems(lambda d: d["checks"][2].update(state="x"))
        self.assertIn("checks[2].state", errors[0])

    def test_a_typo_in_a_key_is_an_error(self):
        errors = self.problems(lambda d: d["formats"][0].update(levl="fusion"))
        self.assertTrue(any("unknown key 'levl'" in e for e in errors))

    def test_a_missing_key_is_an_error(self):
        errors = self.problems(lambda d: d.pop("as_of"))
        self.assertTrue(any("missing 'as_of'" in e for e in errors))

    def test_the_direction_is_in_or_out(self):
        errors = self.problems(lambda d: d["formats"][0].update(direction="both"))
        self.assertTrue(any("direction" in e for e in errors))

    def test_a_format_cannot_be_listed_twice(self):
        errors = self.problems(lambda d: d["formats"].append(dict(d["formats"][0])))
        self.assertTrue(any("listed twice" in e for e in errors))
        # the same name in the other direction is another entry
        self.assertEqual(self.problems(lambda d: d["formats"].append(dict(d["formats"][0], direction="out"))), [])

    def test_the_parts_of_a_format_have_levels_of_their_own(self):
        errors = self.problems(lambda d: d["formats"][1]["parts"][0].update(level="nope"))
        self.assertEqual(len(errors), 1)
        self.assertIn("formats[1].parts[0].level", errors[0])
        errors = self.problems(lambda d: d["formats"][1]["parts"].append({"name": "Planes", "level": "basic"}))
        self.assertTrue(any("Planes is listed twice" in e for e in errors))
        errors = self.problems(lambda d: d["formats"][1].update(parts=[]))
        self.assertTrue(any("formats[1].parts" in e for e in errors))
        errors = self.problems(lambda d: d["formats"][1]["parts"][1].update(percent=3))
        self.assertTrue(any("unknown key 'percent'" in e for e in errors))
        errors = self.problems(lambda d: d["formats"][1]["parts"][1].pop("level"))
        self.assertTrue(any("missing 'level'" in e for e in errors))

    def test_a_level_needs_a_percentage_that_rises(self):
        def level(d, scale, index, **change):
            d["scales"][scale]["levels"][index].update(change)

        for bad in (101, -1, 30.5, "30", True):
            errors = self.problems(lambda d: level(d, "format", 1, percent=bad))
            self.assertTrue(any("scales.format.levels[1].percent" in e for e in errors), bad)
        errors = self.problems(lambda d: level(d, "system", 2, percent=30))
        self.assertTrue(any("must be above the level before it (30)" in e for e in errors))
        errors = self.problems(lambda d: d["scales"]["system"]["levels"][0].pop("percent"))
        self.assertTrue(any("missing 'percent'" in e for e in errors))

    def test_a_check_level_has_a_known_tone_and_no_percentage(self):
        errors = self.problems(lambda d: d["scales"]["check"]["levels"][0].update(tone="red"))
        self.assertTrue(any("tone" in e for e in errors))
        errors = self.problems(lambda d: d["scales"]["check"]["levels"][0].update(percent=5))
        self.assertTrue(any("unknown key 'percent'" in e for e in errors))

    def test_texts_are_one_line(self):
        errors = self.problems(lambda d: d["checks"][0].update(how="two\nlines"))
        self.assertTrue(any("checks[0].how" in e for e in errors))

    def test_a_scale_needs_two_levels_and_unique_keys(self):
        def short(d):
            d["scales"]["check"]["levels"] = d["scales"]["check"]["levels"][:1]

        self.assertTrue(any("at least two" in e for e in self.problems(short)))

        def twice(d):
            d["scales"]["system"]["levels"][1]["key"] = "none"

        self.assertTrue(any("used twice" in e for e in self.problems(twice)))

    def test_the_data_must_be_an_object(self):
        self.assertTrue(ms.validate([]))

    def test_load_reports_unreadable_and_broken_files(self):
        ws = Workspace()
        self.addCleanup(ws.cleanup)
        with self.assertRaises(ms.StatusError) as caught:
            ms.load(ws.root / "missing.json")
        self.assertIn("cannot read", str(caught.exception))
        ws.data_path.write_text("{ not json", encoding="utf-8")
        with self.assertRaises(ms.StatusError) as caught:
            ms.load(ws.data_path)
        self.assertIn("not valid JSON", str(caught.exception))

    def test_load_lists_every_problem(self):
        ws = Workspace()
        self.addCleanup(ws.cleanup)
        data = sample()
        data["formats"][0]["level"] = "nope"
        data["checks"][0]["state"] = "nope"
        ws.set_data(data)
        with self.assertRaises(ms.StatusError) as caught:
            ms.load(ws.data_path)
        self.assertIn("2 problem(s)", str(caught.exception))


class BlockTests(unittest.TestCase):
    def block(self, data=None):
        return ms.render_block(data or sample(), "doc/status", "doc/status.md")

    def test_it_is_delimited_and_stable(self):
        block = self.block()
        self.assertTrue(block.startswith(ms.BEGIN + "\n"))
        self.assertTrue(block.endswith(ms.END + "\n"))
        self.assertEqual(block, self.block())
        self.assertNotIn("\r", block)

    def test_the_three_subsections_are_input_output_and_os(self):
        block = self.block()
        self.assertEqual(re.findall(r"^### (.*)$", block, re.M), ["Input", "Output", "OS"])
        input_part, rest = block.split("### Output")
        output_part, os_part = rest.split("### OS")
        self.assertIn("**STL**", input_part)
        self.assertNotIn("**STEP**", input_part)
        self.assertIn("**STEP**", output_part)
        self.assertNotIn("**STL**", output_part)
        self.assertIn("**Windows**", os_part)
        self.assertIn("**macOS**", os_part)

    def test_a_format_row_has_its_bar_level_and_text(self):
        row = [line for line in self.block().split("\n") if line.startswith("| **STL**")][0]
        self.assertIn("| **STL** (binary) |", row)
        self.assertIn('srcset="doc/status/bar-90-dark.svg"', row)
        self.assertIn('src="doc/status/bar-90-light.svg"', row)
        self.assertIn('alt="STL input: 90%"', row)
        self.assertIn("<b>verified in Fusion</b>: Closed.", row)

    def test_an_output_format_uses_the_wording_for_output(self):
        block = self.block()
        self.assertIn('alt="STEP output: 30%"', block)
        self.assertIn("<b>writes</b>", block)
        self.assertNotIn("<b>reads</b>", block)
        data = sample()
        data["formats"].append({"name": "OBJ", "direction": "in", "level": "basic"})
        self.assertIn("<b>reads</b>", self.block(data))

    def test_the_parts_of_a_format_are_rows_under_it_with_their_own_percentage(self):
        rows = [line for line in self.block().split("\n") if line.startswith("| ")]
        names = [row.split(" |")[0] for row in rows]
        self.assertEqual(names[names.index("| **STEP**") :][:3], ["| **STEP**", "| &emsp;Planes", "| &emsp;Curves"])
        planes = [row for row in rows if row.startswith("| &emsp;Planes")][0]
        self.assertIn('alt="STEP output, Planes: 90%"', planes)
        self.assertIn("<b>verified in Fusion</b>: Flat.", planes)
        self.assertIn("bar-90-light.svg", planes)
        curves = [row for row in rows if row.startswith("| &emsp;Curves")][0]
        self.assertIn('alt="STEP output, Curves: 0%"', curves)
        self.assertIn("<b>planned</b>", curves)
        # the format itself keeps its own level
        self.assertIn('alt="STEP output: 30%"', self.block())

    def test_a_part_is_one_entry_and_follows_the_scale(self):
        data = sample()
        data["formats"][1]["parts"].append({"name": "Fillets", "level": "basic"})
        data["scales"]["format"]["levels"][1]["percent"] = 45
        block = self.block(data)
        self.assertIn('alt="STEP output, Fillets: 45%"', block)
        self.assertIn('alt="STEP output: 45%"', block)
        self.assertEqual(ms.validate(data), [])

    def test_adding_a_format_is_one_entry(self):
        data = sample()
        before = self.block(data)
        data["formats"].append({"name": "OBJ", "direction": "in", "detail": "Wavefront", "level": "planned"})
        after = self.block(data)
        self.assertNotIn("OBJ", before)
        row = [line for line in after.split("\n") if line.startswith("| **OBJ**")][0]
        self.assertIn("| **OBJ** (Wavefront) |", row)
        self.assertIn('alt="OBJ input: 0%"', row)
        self.assertIn("bar-0-light.svg", row)
        self.assertEqual(ms.validate(data), [])

    def test_the_percentage_is_the_one_of_the_level_and_of_nothing_else(self):
        data = sample()
        data["scales"]["format"]["levels"][2]["percent"] = 75
        block = self.block(data)
        self.assertIn('alt="STL input: 75%"', block)
        self.assertIn("bar-75-light.svg", block)
        self.assertNotIn("90%", block)
        # every percentage that is written is the one of a level of a scale
        allowed = {0, 30, 75, 60}  # the percentages of the levels of the scales
        self.assertLessEqual({int(n) for n in re.findall(r"(\d+)%", block)}, allowed)

    def test_a_system_cell_has_the_bar_the_level_and_the_note(self):
        row = [line for line in self.block().split("\n") if line.startswith("| **Windows**")][0]
        self.assertIn('alt="Windows command line: 60%"', row)
        self.assertIn("<sub><b>runs</b>: Built.</sub>", row)
        self.assertIn('alt="Windows window: 60%"', row)
        self.assertIn("<sub><b>runs</b></sub>", row)

    def test_the_verification_summary_counts_the_states(self):
        self.assertIn("**Verification: 1 of 4 checks done**, 1 partly, 2 not yet.", self.block())
        data = sample()
        data["checks"] = [{"name": "A", "state": "done"}]
        self.assertIn("**Verification: 1 of 1 checks done**.", self.block(data))

    def test_it_points_to_the_status_page(self):
        self.assertIn("[status page](doc/status.md)", self.block())
        self.assertIn("[status in detail](doc/status.md)", self.block())

    def test_a_pipe_or_a_quote_does_not_break_a_row(self):
        data = sample()
        data["formats"][0]["today"] = "a | b"
        data["formats"][0]["name"] = 'A"B'
        row = [line for line in self.block(data).split("\n") if line.startswith("| **A")][0]
        self.assertIn("a \\| b", row)
        self.assertIn('alt="A&quot;B input: 90%"', row)

    def test_every_picture_is_one_that_is_drawn(self):
        data = sample()
        files = set(ms.expected_images(data, ri.read_theme()))
        self.assertTrue(files)
        used = set(re.findall(r'(?:src|srcset)="doc/(status/[^"]+\.svg)"', self.block(data)))
        self.assertTrue(used)
        self.assertLessEqual(used, files)


class PageTests(unittest.TestCase):
    def page(self, data=None):
        return ms.render_page(data or sample(), "status", "../README.md")

    def test_it_is_stable_and_links_back(self):
        page = self.page()
        self.assertEqual(page, self.page())
        self.assertIn("[README](../README.md#status)", page)
        self.assertNotIn("\r", page)

    def test_it_lists_the_checks_with_their_dot(self):
        page = self.page()
        self.assertIn("**Verification: 1 of 4 checks done**, 1 partly, 2 not yet.", page)
        row = [line for line in page.split("\n") if line.startswith("| Fonts")][0]
        self.assertIn('srcset="status/dot-warn-dark.svg"', row)
        self.assertIn('src="status/dot-warn-light.svg"', row)
        self.assertIn("</picture> partly |", row)
        self.assertIn("| Some. |", row)

    def test_it_gives_the_rule_and_every_level_with_its_percentage(self):
        page = self.page()
        self.assertIn("`percent` of the level in `scales`", page)
        self.assertIn("| 0% | planned | No code. |", page)
        self.assertIn("| 30% | reads / writes | Basic. |", page)
        self.assertIn("| 90% | verified in Fusion | Opened. |", page)
        self.assertIn("| 60% | runs | Runs. |", page)
        self.assertIn("In part. |", page)
        self.assertIn("About formats.", page)


class ReplaceBlockTests(unittest.TestCase):
    def test_replaces_only_the_block(self):
        new = ms.replace_block(readme(), "NEW\n")
        self.assertEqual(new, "# Title\n\nIntro.\n\nNEW\n\n## Goal\n\nText.\n")

    def test_a_rendered_block_replaces_itself(self):
        block = ms.render_block(sample(), "doc/status", "doc/status.md")
        once = ms.replace_block(readme(), block)
        self.assertEqual(ms.replace_block(once, block), once)

    def test_the_markers_are_needed_once_and_in_order(self):
        for text in ("no markers\n", readme() + ms.BEGIN + "\n", ms.BEGIN + "\n" + ms.BEGIN + "\n" + ms.END + "\n"):
            with self.assertRaises(ms.StatusError):
                ms.replace_block(text, "x\n")
        with self.assertRaises(ms.StatusError) as caught:
            ms.replace_block(ms.END + "\n" + ms.BEGIN + "\n", "x\n")
        self.assertIn("before", str(caught.exception))


THEME_SOURCE = """
const BRAND_BLUE: Color32 = rgb(0x3D6CF0);
pub const HERO_RADIUS: u8 = 28;
pub const CONTROL_RADIUS: u8 = 10;
pub const INSPECTOR_RADIUS: u8 = 20;

static LIGHT: Palette = Palette {
    stage_top: rgb(0xFAFAFB),
    stage_bottom: rgb(0xDEE0E4),
    glass_stroke: rgba(0x14161A, 26),
    shadow: Color32::from_black_alpha(30),
    popup: rgb(0xFFFFFF),
    field: rgb(0xE6E8EB),
    canvas: rgb(0xF1F2F4),
    hairline: rgba(0x14161A, 28),
    text: rgb(0x17181B),
    text_soft: rgb(0x50545B),
    text_faint: rgb(0x666A72),
    accent: BRAND_BLUE,
    accent_soft: rgba(0x3D6CF0, 34),
    on_accent: rgb(0xFFFFFF),
    model: [0.50, 0.54, 0.62],
    ok: rgb(0x1F9D55),
    warn: rgb(0xD9731A),
};

static DARK: Palette = Palette {
    stage_top: rgb(0x2B2D32),
    stage_bottom: rgb(0x101113),
    glass_stroke: rgba(0xFFFFFF, 28),
    popup: rgb(0x2A2C31),
    field: rgb(0x2D2F34),
    canvas: rgb(0x17181B),
    hairline: rgba(0xFFFFFF, 30),
    text: rgb(0xECEDEF),
    text_soft: rgb(0xA9ACB3),
    text_faint: rgb(0x8F9299),
    accent: BRAND_BLUE,
    accent_soft: rgba(0x3D6CF0, 44),
    on_accent: rgb(0xFFFFFF),
    ok: rgb(0x4CC27F),
    warn: rgb(0xFFA45C),
};
"""


def theme_file(source=THEME_SOURCE):
    folder = tempfile.TemporaryDirectory()
    path = Path(folder.name) / "theme.rs"
    path.write_text(source, encoding="utf-8")
    return folder, path


class ThemeTests(unittest.TestCase):
    def test_the_colours_and_radii_are_read_from_the_source(self):
        folder, path = theme_file()
        self.addCleanup(folder.cleanup)
        theme = ri.read_theme(path)
        self.assertEqual(theme["dark"]["accent"], ("#3d6cf0", 1.0))
        self.assertEqual(theme["light"]["accent"], ("#3d6cf0", 1.0))
        self.assertEqual(theme["dark"]["stage_top"], ("#2b2d32", 1.0))
        self.assertEqual(theme["light"]["text"], ("#17181b", 1.0))
        colour, opacity = theme["dark"]["glass_stroke"]
        self.assertEqual(colour, "#ffffff")
        self.assertAlmostEqual(opacity, 28 / 255)
        self.assertEqual(theme["radius"], {"HERO_RADIUS": 28, "CONTROL_RADIUS": 10, "INSPECTOR_RADIUS": 20})

    def test_a_palette_that_is_missing_or_incomplete_is_refused(self):
        for source, text in (
            ("nothing", "no `static DARK"),
            (THEME_SOURCE.replace("    text: rgb(0xECEDEF),\n", ""), "no usable text"),
            (THEME_SOURCE.replace("pub const HERO_RADIUS: u8 = 28;", ""), "HERO_RADIUS"),
        ):
            folder, path = theme_file(source)
            self.addCleanup(folder.cleanup)
            with self.assertRaises(ms.StatusError) as caught:
                ri.read_theme(path)
            self.assertIn(text, str(caught.exception))

    def test_the_real_theme_of_the_window_is_readable(self):
        theme = ri.read_theme()
        for mode in ri.MODES:
            for name in ri.COLORS:
                self.assertRegex(theme[mode][name][0], "^#[0-9a-f]{6}$")
        self.assertEqual(theme["dark"]["accent"][0], theme["light"]["accent"][0])  # the one brand colour
        self.assertGreater(theme["radius"]["HERO_RADIUS"], theme["radius"]["CONTROL_RADIUS"])


class PictureTests(unittest.TestCase):
    def test_the_banner_comes_in_two_modes_with_the_colours_of_the_window(self):
        theme = ri.read_theme()
        banners = ri.banners(theme)
        self.assertEqual(sorted(banners), ["banner-dark.svg", "banner-light.svg"])
        for mode in ri.MODES:
            svg = banners[f"banner-{mode}.svg"]
            ri.check_safe(mode, svg)
            for name in ("stage_top", "stage_bottom", "text", "accent"):
                self.assertIn(theme[mode][name][0], svg, f"{mode} {name}")
            self.assertIn('<path transform="translate(', svg)  # the words are outlines, not text
            self.assertNotIn("<text", svg)
            self.assertNotIn("font-family", svg)
            self.assertIn("vbg", svg)  # the logo is in it
        self.assertNotEqual(banners["banner-dark.svg"], banners["banner-light.svg"])

    def test_the_banner_follows_the_palette_it_is_given(self):
        folder, path = theme_file(THEME_SOURCE.replace("0x3D6CF0)", "0x112233)", 1))
        self.addCleanup(folder.cleanup)
        svg = ri.banners(ri.read_theme(path))["banner-dark.svg"]
        self.assertIn("#112233", svg)

    def test_the_banner_is_small_and_always_the_same(self):
        theme = ri.read_theme()
        first = ri.banners(theme)
        self.assertEqual(first, ri.banners(theme))
        for name, svg in first.items():
            self.assertLess(len(svg.encode("utf-8")), 24 * 1024, name)

    def fill_of(self, svg, colour):
        """The width of the rectangle painted `colour` (the filled part of a bar)."""
        root = ET.fromstring(svg)
        widths = [float(r.get("width")) for r in root.iter(NS + "rect") if r.get("fill") == colour]
        return widths[0] if widths else 0.0

    def test_a_bar_fills_the_share_of_its_percentage_in_the_accent_of_the_window(self):
        theme = ri.read_theme()
        for mode in ri.MODES:
            accent = theme[mode]["accent"][0]
            widths = {p: self.fill_of(ri.bar_svg(p, theme, mode), accent) for p in (0, 20, 50, 80, 100)}
            self.assertEqual(widths[0], 0.0)
            self.assertAlmostEqual(widths[100], 118.0)
            for percent in (20, 50, 80):
                self.assertAlmostEqual(widths[percent], 118 * percent / 100, places=1)

    def test_a_bar_is_a_picture_of_the_window_colours_with_the_number_as_outlines(self):
        theme = ri.read_theme()
        for mode in ri.MODES:
            svg = ri.bar_svg(80, theme, mode)
            ri.check_safe("bar", svg)
            root = ET.fromstring(svg)
            self.assertEqual((root.get("width"), root.get("height")), ("190", "24"))
            self.assertEqual(root.get("aria-label"), "80%")
            self.assertIn(theme[mode]["popup"][0], svg)  # the card
            self.assertNotIn("<text", svg)
            self.assertLess(len(svg), 4096)
        self.assertNotEqual(ri.bar_svg(80, theme, "dark"), ri.bar_svg(80, theme, "light"))

    def test_a_number_the_font_has_no_outline_for_is_refused(self):
        wordmark = {"glyphs": {"units": 2048, "chars": {"0": {"advance": 1, "d": "M0 0"}}}}
        with self.assertRaises(ms.StatusError):
            ri._number(wordmark, "7%", 13, 0, 0, ("#000000", 1.0))

    def test_a_dot_takes_the_colour_of_its_tone_in_the_window(self):
        theme = ri.read_theme()
        for mode in ri.MODES:
            for tone, name in ri.TONES.items():
                svg = ri.dot_svg(tone, theme, mode)
                ri.check_safe(tone, svg)
                self.assertIn(theme[mode][name][0], svg)

    def test_the_pictures_are_one_per_percentage_tone_and_mode(self):
        files = set(ms.expected_images(sample(), ri.read_theme()))
        self.assertEqual(
            files,
            {
                "status/bar-%d-%s.svg" % (p, m) for p in (0, 30, 60, 90) for m in ri.MODES
            }
            | {"status/dot-%s-%s.svg" % (t, m) for t in ri.TONES for m in ri.MODES}
            | {"readme/banner-dark.svg", "readme/banner-light.svg"},
        )

    def test_unsafe_pictures_are_refused(self):
        good = '<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><rect width="1" height="1"/></svg>'
        self.assertEqual(ri.check_safe("good", good), good)
        for bad, why in (
            ("<svg", "not well-formed"),
            (good.replace("<rect", "<script>alert(1)</script><rect"), "<script"),
            (good.replace("<rect", '<image href="x.png"/><rect'), "<image"),
            (good.replace("<rect", '<a href="https://example.org"><rect'), "<a"),
            (good.replace('width="1" height="1"><rect', 'width="1" height="1" onload="x()"><rect'), "on[a-z]+="),
            (good.replace('<rect width="1"', '<rect style="fill:url(https://example.org/x)" width="1"'), "url"),
            (good.replace("<rect", "<!-- https://example.org --><rect"), "https?:"),
            (good.replace("<rect", "<!-- " + "x" * ri.MAX_SIZE + " --><rect"), "larger"),
        ):
            with self.assertRaises(ms.StatusError, msg=why):
                ri.check_safe("bad", bad)

    def test_a_local_reference_is_allowed(self):
        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><defs>'
            '<linearGradient id="g"/></defs><rect width="1" height="1" fill="url(#g)"/></svg>'
        )
        ri.check_safe("local", svg)


class RunTests(unittest.TestCase):
    def setUp(self):
        self.ws = Workspace()
        self.addCleanup(self.ws.cleanup)

    def count_of_files(self):
        """The README, the page and every picture."""
        return 2 + len(ms.expected_images(sample(), ri.read_theme()))

    def test_a_first_run_writes_the_block_the_page_and_every_picture(self):
        count, lines = self.ws.run()
        self.assertEqual(count, self.count_of_files())
        text = self.ws.readme_path.read_text(encoding="utf-8")
        self.assertIn("### Input", text)
        self.assertNotIn("old block", text)
        self.assertIn("## Goal", text)
        self.assertIn("# Status in detail", self.ws.page.read_text(encoding="utf-8"))
        self.assertEqual(len(list(self.ws.badges.glob("*.svg"))), 8 + 6)
        self.assertEqual(
            sorted(p.name for p in (self.ws.images / "readme").glob("*.svg")),
            ["banner-dark.svg", "banner-light.svg"],
        )

    def test_a_second_run_changes_nothing(self):
        self.ws.run()
        files = [self.ws.readme_path, self.ws.page, *self.ws.images.glob("*/*.svg")]
        before = {p: p.read_bytes() for p in files}
        count, lines = self.ws.run()
        self.assertEqual(count, 0)
        self.assertIn("Nothing to do", lines[-1])
        self.assertEqual(before, {p: p.read_bytes() for p in before})

    def test_check_fails_before_and_passes_after_and_writes_nothing(self):
        count, lines = self.ws.run(check=True)
        self.assertGreater(count, 0)
        self.assertIn("README.md", "\n".join(lines).replace("\\", "/"))
        self.assertIn("make_status.py", lines[-1])
        self.assertFalse(self.ws.badges.exists())
        self.assertFalse(self.ws.page.exists())
        self.assertFalse((self.ws.images / "readme").exists())
        self.assertIn("old block", self.ws.readme_path.read_text(encoding="utf-8"))
        self.ws.run()
        count, lines = self.ws.run(check=True)
        self.assertEqual(count, 0)
        self.assertIn("up to date", lines[-1])

    def test_changing_the_data_makes_the_check_fail_until_the_script_runs(self):
        self.ws.run()
        data = sample()
        data["formats"][1]["level"] = "fusion"  # 30% -> 90%: the bar exists already
        self.ws.set_data(data)
        count, lines = self.ws.run(check=True)
        self.assertEqual(count, 1, lines)  # the README only
        self.ws.run()
        self.assertEqual(self.ws.run(check=True)[0], 0)
        self.assertIn('alt="STEP output: 90%"', self.ws.readme_path.read_text(encoding="utf-8"))

    def test_changing_a_percentage_in_the_scale_moves_the_pictures_and_the_text(self):
        self.ws.run()
        data = sample()
        data["scales"]["format"]["levels"][2]["percent"] = 85
        self.ws.set_data(data)
        count, lines = self.ws.run(check=True)
        self.assertEqual(count, 6, lines)  # README, page, two new bars, two bars no longer used
        self.ws.run()
        self.assertTrue((self.ws.badges / "bar-85-dark.svg").exists())
        self.assertFalse((self.ws.badges / "bar-90-dark.svg").exists())
        self.assertIn("| 85% | verified in Fusion |", self.ws.page.read_text(encoding="utf-8"))

    def test_the_page_is_checked_too(self):
        self.ws.run()
        self.ws.page.write_text("edited\n", encoding="utf-8")
        count, lines = self.ws.run(check=True)
        self.assertEqual(count, 1)
        self.assertIn("status.md", "\n".join(lines))
        self.ws.run()
        self.assertIn("# Status in detail", self.ws.page.read_text(encoding="utf-8"))

    def test_a_missing_or_edited_picture_is_found_and_restored(self):
        self.ws.run()
        (self.ws.badges / "dot-ok-dark.svg").unlink()
        (self.ws.badges / "bar-60-light.svg").write_text("<svg/>", encoding="utf-8")
        (self.ws.images / "readme" / "banner-dark.svg").write_text("<svg/>", encoding="utf-8")
        count, lines = self.ws.run(check=True)
        self.assertEqual(count, 3, lines)
        self.ws.run()
        self.assertEqual(self.ws.run(check=True)[0], 0)

    def test_a_picture_that_is_no_longer_used_is_found_and_removed(self):
        self.ws.run()
        stale = self.ws.badges / "format-9-old.svg"
        stale.write_text("<svg/>", encoding="utf-8")
        count, lines = self.ws.run(check=True)
        self.assertEqual(count, 1)
        self.assertIn("no longer used", "\n".join(lines))
        self.ws.run()
        self.assertFalse(stale.exists())

    def test_other_files_in_the_folders_are_left_alone(self):
        self.ws.run()
        other = self.ws.badges / "notes.txt"
        other.write_text("keep", encoding="utf-8")
        self.ws.run()
        self.assertTrue(other.exists())

    def test_crlf_line_endings_of_the_readme_are_kept(self):
        self.ws.readme_path.write_bytes(readme().replace("\n", "\r\n").encode("utf-8"))
        self.ws.run()
        raw = self.ws.readme_path.read_bytes()
        self.assertNotIn(b"\n", raw.replace(b"\r\n", b""))
        self.assertIn(b"### Input", raw)
        self.assertEqual(self.ws.run(check=True)[0], 0)

    def test_the_folder_of_the_pictures_must_be_next_to_the_readme(self):
        with self.assertRaises(ms.StatusError):
            ms.run(self.ws.data_path, self.ws.readme_path, Path(tempfile.gettempdir()) / "elsewhere", True)

    def test_the_paths_in_the_readme_and_the_page_are_relative_with_slashes(self):
        self.ws.run()
        text = self.ws.readme_path.read_text(encoding="utf-8")
        self.assertIn('srcset="doc/status/bar-90-dark.svg"', text)
        self.assertIn("(doc/status.md)", text)
        self.assertNotIn("doc\\status", text)
        page = self.ws.page.read_text(encoding="utf-8")
        self.assertIn('srcset="status/dot-ok-dark.svg"', page)
        self.assertIn("(../README.md#status)", page)


class CommandLineTests(unittest.TestCase):
    def setUp(self):
        self.ws = Workspace()
        self.addCleanup(self.ws.cleanup)

    def test_exit_codes(self):
        self.assertEqual(self.ws.main("--check")[0], 1)  # out of date
        self.assertEqual(self.ws.main()[0], 0)  # rewrites
        self.assertEqual(self.ws.main("--check")[0], 0)  # up to date

    def test_unusable_data_is_exit_2_with_a_message(self):
        data = sample()
        data["formats"][0]["level"] = "nope"
        self.ws.set_data(data)
        code, err = self.ws.main("--check")
        self.assertEqual(code, 2)
        self.assertIn("formats[0].level", err)

    def test_a_readme_without_markers_is_exit_2(self):
        self.ws.readme_path.write_text("# Title\n", encoding="utf-8")
        code, err = self.ws.main()
        self.assertEqual(code, 2)
        self.assertIn(ms.BEGIN, err)


@unittest.skipUnless(
    ms.DATA.exists() and ms.BEGIN in ms.README.read_text(encoding="utf-8"),
    "the status data and the README block are not in this checkout",
)
class CommittedStatusTests(unittest.TestCase):
    """The files of the repository itself."""

    def test_the_data_is_valid(self):
        self.assertEqual(ms.validate(json.loads(ms.DATA.read_text(encoding="utf-8"))), [])

    def test_the_step_rows_are_in_the_data_and_none_is_typed_in_the_readme(self):
        data = ms.load(ms.DATA)
        step = [f for f in data["formats"] if f["direction"] == "out"][0]
        self.assertGreaterEqual(len(step["parts"]), 6)
        text = ms.README.read_text(encoding="utf-8")
        block = text[text.index(ms.BEGIN) : text.index(ms.END)]
        for part in step["parts"]:
            self.assertIn("&emsp;" + part["name"], block)
        levels = {level["percent"] for scale in ("format", "system") for level in data["scales"][scale]["levels"]}
        self.assertLessEqual({int(n) for n in re.findall(r"alt=\"[^\"]*: (\d+)%\"", block)}, levels)

    def test_every_picture_and_page_the_readme_points_to_exists(self):
        text = ms.README.read_text(encoding="utf-8")
        paths = set(re.findall(r'(?:src|srcset)="([^"]+\.svg)"', text))
        paths |= set(re.findall(r"\]\(([^)\s#]+\.(?:svg|md))[^)\s]*\)", text))
        self.assertTrue(paths)
        for path in paths:
            self.assertTrue((ms.ROOT / path).is_file(), path)

    def test_the_readme_has_the_sections_the_maintainer_asked_for(self):
        text = ms.README.read_text(encoding="utf-8")
        status = text[text.index("\n## Status") :]
        status = status[: status.index("\n## ", 5)]
        self.assertEqual(re.findall(r"^### (.*)$", status, re.M), ["Input", "Output", "OS"])

    def test_the_readme_block_the_page_and_the_pictures_are_up_to_date(self):
        lines = []
        count = ms.run(check=True, out=lines.append)
        self.assertEqual(count, 0, "\n".join(lines))


if __name__ == "__main__":
    unittest.main()
