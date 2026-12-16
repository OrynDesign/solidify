#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of make_roadmap.py (standard library only).

    python -m unittest discover -s scripts        (from the repository root)
    python scripts/test_make_roadmap.py
"""

import contextlib
import io
import re
import tempfile
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path
from unittest import mock

import make_roadmap as mr
import readme_images as ri

NS = "{http://www.w3.org/2000/svg}"
README = mr.ROOT / "README.md"


def luminance(colour):
    """WCAG 2.x relative luminance of `#rrggbb`."""
    linear = []
    for i in (1, 3, 5):
        c = int(colour[i : i + 2], 16) / 255
        linear.append(c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4)
    return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]


def contrast(a, b):
    high, low = sorted((luminance(a), luminance(b)), reverse=True)
    return (high + 0.05) / (low + 0.05)


def inherited(element, name, parents):
    """The value of an attribute on `element` or on the nearest ancestor that has it."""
    while element is not None:
        if element.get(name) is not None:
            return element.get(name)
        element = parents.get(element)
    return None


def texts(root):
    """[(x, y, content, estimated width, fill)] of every `<text>`, a bold `<tspan>` counted bold."""
    parents = {child: parent for parent in root.iter() for child in parent}
    found = []
    for element in root.iter(NS + "text"):
        size = float(inherited(element, "font-size", parents))
        bold = inherited(element, "font-weight", parents) == "600"
        content = element.text or ""
        width = mr.text_width(content, size, bold)
        for part in element:
            part_bold = bold or part.get("font-weight") == "600"
            content += (part.text or "") + (part.tail or "")
            width += mr.text_width(part.text or "", size, part_bold) + mr.text_width(part.tail or "", size, bold)
        found.append((float(element.get("x")), float(element.get("y")), content, width, inherited(element, "fill", parents)))
    return found


def phrases():
    return [item for _, _, cells in mr.STAGES for items in cells.values() for item in items]


def with_stages(stages):
    return mock.patch.object(mr, "STAGES", stages)


class DataTests(unittest.TestCase):
    def cell(self, stage, theme):
        return mr.STAGES[stage][2].get(theme, ())

    def test_the_plan_is_four_stages_in_the_order_of_the_maintainer(self):
        self.assertEqual([title.split()[0] for title, _, _ in mr.STAGES], ["Today", "Next", "Then", "Last"])
        # Refine what exists, then 3MF, OBJ, several objects and the systems, export last.
        self.assertTrue(self.cell(1, "model"))
        self.assertFalse(self.cell(1, "files") or self.cell(1, "systems"))
        then = " ".join(self.cell(2, "files"))
        for word in ("3MF", "OBJ", "Several objects", "formats"):
            self.assertIn(word, then)
        systems = " ".join(self.cell(2, "systems"))
        for system in ("Macs", "Linux", "Windows"):
            self.assertIn(system, systems)
        export = [p for p in phrases() if "xport" in p]
        self.assertEqual(export, list(self.cell(3, "files")))
        self.assertFalse(self.cell(3, "model") or self.cell(3, "systems"))

    def test_a_theme_may_have_nothing_in_a_stage(self):
        self.assertFalse(self.cell(2, "model"))

    def test_phrases_are_short_plain_ascii_and_a_cell_has_at_most_five(self):
        for title, _, cells in mr.STAGES:
            for items in cells.values():
                self.assertTrue(1 <= len(items) <= 5, title)
        for phrase in phrases():
            self.assertLessEqual(len(phrase), 34, phrase)
            self.assertTrue(all(ord(c) < 128 for c in phrase), phrase)
            self.assertNotRegex(phrase, r'["&<>]')

    def test_every_theme_has_its_own_colour_and_its_own_shape(self):
        self.assertEqual(len({colour for _, _, _, colour, _ in mr.THEMES}), 3)
        self.assertEqual(len({shape for _, _, _, _, shape in mr.THEMES}), 3)

    def test_a_stage_with_an_unknown_theme_or_a_bad_cell_is_refused(self):
        for stages, text in (
            ((("Now", "x", {"colours": ("a",)}),), "unknown theme"),
            ((("Now", "x", {"model": ()}),), "1 to 5"),
            ((("Now", "x", {"model": ("a",) * 6}),), "1 to 5"),
        ):
            with with_stages(stages):
                with self.assertRaises(ri.StatusError) as caught:
                    mr.validate()
            self.assertIn(text, str(caught.exception))

    def test_a_phrase_that_does_not_fit_is_refused_and_so_is_a_character_without_a_width(self):
        long = "A phrase that is far too long to sit in one column of the picture"
        with with_stages((("Now", "x", {"model": (long,)}),) * 4):
            with self.assertRaises(ri.StatusError) as caught:
                mr.columns()
        self.assertIn("shorten a phrase", str(caught.exception))
        for text in ("caf\u00e9", "a\tb"):
            with self.assertRaises(ri.StatusError):
                mr.text_width(text, 12)

    def test_the_words_of_the_picture_carry_every_stage_and_phrase(self):
        words = mr.alt_text()
        for title, note, _ in mr.STAGES:
            self.assertIn(title, words)
            self.assertIn(note[0].lower() + note[1:], words)
        for phrase in phrases():
            self.assertIn(phrase, words)
        self.assertIn("no dates", words)
        for key, _, gloss, _, _ in mr.THEMES:
            self.assertIn(f"the {key} ({gloss})", words)


class WidthTests(unittest.TestCase):
    def test_the_widths_follow_the_font(self):
        self.assertEqual(mr.text_width("", 12), 0)
        self.assertLess(mr.text_width("iiii", 12), mr.text_width("MMMM", 12))
        self.assertGreater(mr.text_width("Roadmap", 12, bold=True), mr.text_width("Roadmap", 12))
        self.assertAlmostEqual(mr.text_width("Roadmap", 24), 2 * mr.text_width("Roadmap", 12))

    def test_the_table_has_a_width_for_every_printable_character(self):
        self.assertEqual((len(mr._REGULAR), len(mr._BOLD)), (95, 95))
        # The widest font of three, so no lowercase letter is narrower than 0.27 em or wider than 1 em.
        for table in (mr._REGULAR, mr._BOLD):
            self.assertTrue(all(250 <= int(w) <= 1200 for w in table))


class PictureTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.theme = ri.read_theme()
        cls.svg = {mode: mr.timeline_svg(cls.theme, mode) for mode in ri.MODES}
        cls.root = {mode: ET.fromstring(svg) for mode, svg in cls.svg.items()}

    def test_both_looks_are_safe_well_formed_and_of_one_size(self):
        sizes = set()
        for mode in ri.MODES:
            ri.check_safe(mode, self.svg[mode])
            root = self.root[mode]
            sizes.add((root.get("width"), root.get("height"), root.get("viewBox")))
            self.assertEqual(root.get("role"), "img")
            self.assertTrue(root.get("aria-label"))
        self.assertEqual(len(sizes), 1)
        width, height, _ = sizes.pop()
        self.assertEqual(width, "860")
        self.assertLess(int(height), 460)
        self.assertNotEqual(self.svg["dark"], self.svg["light"])

    def test_it_has_a_title_a_description_and_the_text_is_text_of_the_font_stack(self):
        for mode in ri.MODES:
            svg, root = self.svg[mode], self.root[mode]
            self.assertEqual(root.find(NS + "title").text, "Roadmap")
            self.assertEqual(root.find(NS + "desc").text, mr.alt_text())
            self.assertEqual(root.get("font-family"), mr.FONT)
            for forbidden in ("textLength", "foreignObject", "filter", "<style", "<image"):
                self.assertNotIn(forbidden, svg)

    def test_it_uses_only_colours_of_the_palette_of_the_window(self):
        for mode in ri.MODES:
            palette = {value[0] for name, value in self.theme[mode].items() if name in
                       ("popup", "hairline", "text", "text_soft", "text_faint", "accent", "ok", "warn")}
            used = set()
            for element in self.root[mode].iter():
                used |= {element.get(name) for name in ("fill", "stroke") if element.get(name)}
            self.assertTrue(used <= palette, used - palette)

    def test_text_reads_on_the_card_and_marks_and_lines_show_on_it(self):
        for mode in ri.MODES:
            card = self.theme[mode]["popup"][0]
            for _, _, content, _, fill in texts(self.root[mode]):
                self.assertGreaterEqual(contrast(fill, card), 4.5, f"{mode}: {content}")
            for part in self.root[mode].iter(NS + "tspan"):
                self.assertGreaterEqual(contrast(part.get("fill"), card), 4.5, f"{mode}: {part.text}")
            for key in ("accent", "ok", "warn", "text_faint"):
                self.assertGreaterEqual(contrast(self.theme[mode][key][0], card), 3, f"{mode}: {key}")

    def test_every_phrase_is_drawn_once_with_the_mark_of_its_theme(self):
        shapes = {"circle": "circle", "square": "rect", "diamond": "path"}
        for mode in ri.MODES:
            drawn = [content for _, y, content, _, _ in texts(self.root[mode]) if y > mr.LANES_Y]
            for key, name, gloss, colour, shape in mr.THEMES:
                items = [item for _, _, cells in mr.STAGES for item in cells.get(key, ())]
                self.assertEqual([d for d in drawn if d in items], items, key)
                fill = self.theme[mode][colour][0]
                marks = [
                    e for e in self.root[mode].iter(NS + shapes[shape])
                    if e.get("fill") == fill and self.mark_y(e) > mr.LANES_Y
                ]
                # One for every phrase and one in the legend; other shapes never take the colour.
                self.assertEqual(len(marks), len(items) + 1, key)
                other = [e for tag in set(shapes.values()) - {shapes[shape]} for e in self.root[mode].iter(NS + tag)
                         if e.get("fill") == fill and self.mark_y(e) > mr.LANES_Y]
                self.assertEqual(other, [], key)
            for _, name, gloss, _, _ in mr.THEMES:  # the legend says what the marks are
                self.assertIn(f"{name}: {gloss}", drawn)

    @staticmethod
    def mark_y(element):
        if element.tag == NS + "circle":
            return float(element.get("cy"))
        if element.tag == NS + "rect":
            return float(element.get("y"))
        return float(element.get("d").split()[1].split("l")[0])

    def test_no_text_leaves_its_box_with_15_percent_to_spare_and_none_touches_another(self):
        for mode in ri.MODES:
            rows = {}
            for x, y, content, width, _ in texts(self.root[mode]):
                rows.setdefault(y, []).append((x, width, content))
            for y, row in rows.items():
                row.sort()
                lead = 0 if y in (mr.TITLE_Y, mr.NOTE_Y) else mr.INDENT  # the mark before the next text
                for (x, width, content), (next_x, _, next_content) in zip(row, row[1:]):
                    self.assertLessEqual(x + mr.SLACK * width, next_x - lead, f"{mode}: {content} / {next_content}")
                x, width, content = row[-1]
                self.assertLessEqual(x + mr.SLACK * width, mr.WIDTH - mr.MARGIN, f"{mode}: {content}")

    def test_the_stages_follow_one_another_along_the_axis_in_the_order_of_the_plan(self):
        for mode in ri.MODES:
            titles = [(x, content) for x, y, content, _, _ in texts(self.root[mode]) if y == mr.TITLE_Y]
            self.assertEqual([content for _, content in sorted(titles)], [title for title, _, _ in mr.STAGES])


class RunTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name) / "doc" / "roadmap"

    def run_(self, check=False):
        lines = []
        return mr.run(self.folder, check, out=lines.append), lines

    def main(self, *args):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = mr.main(["--folder", str(self.folder)] + list(args))
        return code, err.getvalue()

    def test_a_first_run_writes_both_pictures_and_a_second_changes_nothing(self):
        count, lines = self.run_()
        self.assertEqual(count, 2)
        self.assertEqual(sorted(p.name for p in self.folder.iterdir()), ["timeline-dark.svg", "timeline-light.svg"])
        before = {p.name: p.read_bytes() for p in self.folder.iterdir()}
        count, lines = self.run_()
        self.assertEqual(count, 0)
        self.assertIn("Nothing to do", lines[0])
        self.assertEqual({p.name: p.read_bytes() for p in self.folder.iterdir()}, before)

    def test_check_fails_before_and_passes_after_and_writes_nothing(self):
        count, lines = self.run_(check=True)
        self.assertEqual(count, 2)
        self.assertFalse(self.folder.exists())
        self.assertIn("make_roadmap.py", lines[-1])
        self.run_()
        count, lines = self.run_(check=True)
        self.assertEqual((count, len(lines)), (0, 1))

    def test_an_edited_or_missing_picture_is_found_and_restored(self):
        self.run_()
        light = self.folder / "timeline-light.svg"
        good = light.read_bytes()
        light.write_bytes(good.replace(b"Next", b"Soon"))
        self.assertEqual(self.run_(check=True)[0], 1)
        self.run_()
        self.assertEqual(light.read_bytes(), good)
        light.unlink()
        self.assertEqual(self.run_()[0], 1)
        self.assertEqual(light.read_bytes(), good)

    def test_a_picture_that_is_no_longer_used_is_removed_and_other_files_are_left_alone(self):
        self.run_()
        (self.folder / "old.svg").write_text("<svg/>", encoding="utf-8")
        (self.folder / "notes.txt").write_text("keep", encoding="utf-8")
        self.assertEqual(self.run_(check=True)[0], 1)
        self.assertEqual(self.run_()[0], 1)
        self.assertEqual(sorted(p.name for p in self.folder.iterdir()), ["notes.txt", "timeline-dark.svg", "timeline-light.svg"])

    def test_exit_codes(self):
        self.assertEqual(self.main("--check")[0], 1)
        self.assertEqual(self.main()[0], 0)
        self.assertEqual(self.main("--check")[0], 0)

    def test_a_palette_that_cannot_be_read_is_exit_2_with_a_message(self):
        code, err = self.main("--theme", str(self.folder / "no-such-theme.rs"))
        self.assertEqual(code, 2)
        self.assertIn("make_roadmap.py: error", err)

    def test_a_phrase_that_does_not_fit_is_exit_2_and_writes_nothing(self):
        with with_stages((("Now", "x", {"model": ("A phrase that is far too long to sit in one column of it",)}),) * 4):
            code, err = self.main()
        self.assertEqual(code, 2)
        self.assertIn("shorten a phrase", err)
        self.assertFalse(self.folder.exists())


class CommittedRoadmapTests(unittest.TestCase):
    """The files of the repository itself."""

    @classmethod
    def setUpClass(cls):
        text = README.read_text(encoding="utf-8")
        cls.readme = text
        start = text.index("\n## Roadmap\n") + 1
        cls.section = text[start : text.find("\n## ", start + 4) + 1]

    def test_the_pictures_are_up_to_date(self):
        lines = []
        self.assertEqual(mr.run(check=True, out=lines.append), 0, "\n".join(lines))

    def test_the_readme_has_one_short_roadmap_section_with_the_picture(self):
        self.assertEqual(len(re.findall(r"^## Roadmap$", self.readme, re.M)), 1)
        self.assertLessEqual(len(self.section.strip().splitlines()), 14)
        self.assertIn("(doc/roadmap.md#roadmap)", self.section)
        self.assertIn('srcset="doc/roadmap/timeline-dark.svg"', self.section)
        self.assertIn('src="doc/roadmap/timeline-light.svg"', self.section)
        self.assertIn("(prefers-color-scheme: dark)", self.section)
        for name in (mr.picture_file(mode) for mode in ri.MODES):
            self.assertTrue((mr.FOLDER / name).is_file(), name)

    def test_the_alt_text_of_the_readme_is_the_picture_in_words(self):
        found = re.search(r'<img[^>]* alt="([^"]*)"', self.section)
        self.assertTrue(found)
        self.assertEqual(found.group(1), mr.alt_text())

    def test_the_roadmap_page_has_the_section_the_readme_points_to(self):
        page = (mr.ROOT / "doc" / "roadmap.md").read_text(encoding="utf-8")
        self.assertRegex(page, r"(?m)^## Roadmap$")

    def test_the_pages_that_list_the_scripts_name_this_one(self):
        for page in ("doc/building.md", "doc/visual-identity.md"):
            self.assertIn("make_roadmap.py", (mr.ROOT / page).read_text(encoding="utf-8"), page)


if __name__ == "__main__":
    unittest.main()
