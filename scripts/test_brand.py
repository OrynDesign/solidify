#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of the brand files in `brand/` and of `make_lockups.py` (standard library only,
Python 3.6 or later).

The mark is a verbatim copy of the file the brand publishes; the two lockups are the published
ones without the line under the wordmark, made by `scripts/make_lockups.py`. The table of
`brand/README.md` (the git blob id of the upstream file and the SHA-256 of the file here) is
checked against the files, and the files are checked to hold no script, no text to be rendered
by a font, no reference to anything outside themselves and nothing that says who made them.

    python3 -m unittest discover -s scripts -p test_brand.py
"""

import contextlib
import hashlib
import io
import re
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import make_lockups

ROOT = Path(__file__).resolve().parent.parent
BRAND = ROOT / "brand"
MARK = "solidify-mark.svg"
LOCKUPS = ("solidify-lockup-light.svg", "solidify-lockup-dark.svg")
FILES = (MARK,) + LOCKUPS

# What a picture that is shown through <img> must not contain: it is data, not a program.
FORBIDDEN = (
    r"<script", r"<image", r"<use\b", r"<foreignObject", r"<a\b", r"href", r"@import",
    r"javascript:", r"\bon[a-z]+=", r"https?:", r"<style", r"<text", r"font-family",
)


def git_blob_id(data):
    """The id git gives a file: SHA-1 of "blob <size>\\0" and the bytes."""
    return hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest()


def readme_table():
    """{file name: (git blob id of the upstream file, SHA-256 of the file here)} from the
    provenance table of brand/README.md."""
    text = (BRAND / "README.md").read_text(encoding="utf-8")
    rows = re.findall(r"^\| `(solidify-[a-z-]+\.svg)` \| `([0-9a-f]{40})` \| `([0-9a-f]{64})` \|$", text, re.M)
    return {name: (blob, sha) for name, blob, sha in rows}


def read(name):
    return (BRAND / name).read_text(encoding="utf-8")


class BrandFiles(unittest.TestCase):
    def test_the_readme_lists_every_file_once(self):
        self.assertEqual(sorted(readme_table()), sorted(FILES))

    def test_the_mark_is_the_upstream_file_unchanged(self):
        blob, sha = readme_table()[MARK]
        data = (BRAND / MARK).read_bytes()
        self.assertEqual(git_blob_id(data), blob, "git blob id")
        self.assertEqual(hashlib.sha256(data).hexdigest(), sha, "SHA-256")

    def test_the_lockups_are_the_ones_the_readme_says_and_come_from_the_upstream_files_it_names(self):
        table = readme_table()
        upstream = {name: blob for blob, (name, _) in make_lockups.UPSTREAM.items()}
        for name in LOCKUPS:
            blob, sha = table[name]
            self.assertEqual(hashlib.sha256((BRAND / name).read_bytes()).hexdigest(), sha, f"{name}: SHA-256")
            self.assertEqual(upstream[name], blob, f"{name}: the upstream file the script knows")

    def test_the_files_use_lf_line_ends_and_end_with_a_newline(self):
        for name in FILES:
            data = (BRAND / name).read_bytes()
            self.assertNotIn(b"\r", data, name)
            self.assertTrue(data.endswith(b"</svg>\n"), name)

    def test_the_files_are_pictures_only(self):
        for name in FILES:
            body = read(name).replace('xmlns="http://www.w3.org/2000/svg"', "")
            for pattern in FORBIDDEN:
                self.assertIsNone(re.search(pattern, body, re.I), f"{name} has {pattern}")

    def test_nothing_in_the_files_says_who_made_them(self):
        for name in FILES:
            self.assertNotIn("oryn", read(name).lower(), name)

    def test_the_logo_in_the_docs_is_a_copy_of_the_mark(self):
        # It is the scalable icon of Linux and the source of the large icon sizes.
        self.assertEqual((ROOT / "doc" / "logo" / "solidify-logo.svg").read_bytes(), (BRAND / MARK).read_bytes())

    def test_the_mark_is_what_the_window_draws(self):
        # The numbers that `logo.rs` is built on (it has tests of its own that read the file).
        svg = read(MARK)
        self.assertEqual(svg.count("<polygon"), 226)
        self.assertIn('viewBox="-24 -24 1048 1048"', svg)
        for colour in ("#1ABFFF", "#3A63FF", "#98E2FF", "#5E6066"):
            self.assertIn(colour, svg)


class Lockups(unittest.TestCase):
    def test_a_lockup_has_the_wordmark_and_its_diamonds_and_no_line_under_them(self):
        for name in LOCKUPS:
            svg = read(name)
            self.assertEqual(svg.count('fill="url(#ink)"'), 1, name)
            self.assertEqual(svg.count('<polygon points="') - 226, 2, name)
            for colour in ("#565B63", "#869196"):
                self.assertNotIn(f'fill="{colour}"', svg, name)
            # Six paths in the mark (one of them a clip path) and the wordmark: seven, not eight.
            self.assertEqual(svg.count("<path "), 7, name)
            # The wordmark and the diamonds are the last things in the file, moved together.
            self.assertRegex(
                svg,
                r'<g transform="translate\(0 %s\)"><path d="[^"]+" fill="url\(#ink\)"/>'
                r'<polygon [^>]+ fill="url\(#ogh\)"/><polygon [^>]+ fill="url\(#ogh\)"/></g>\n</svg>\n$'
                % re.escape(make_lockups.WORD_SHIFT),
            )

    def test_the_title_the_label_and_the_box_say_only_solidify_and_fit_the_drawing(self):
        for name in LOCKUPS:
            svg = read(name)
            self.assertEqual(re.findall(r"<title>(.*?)</title>", svg), ["Solidify"], name)
            self.assertIn('role="img" aria-label="Solidify">', svg, name)
            self.assertIn(make_lockups.NEW_BOX, svg, name)
            self.assertNotIn(make_lockups.OLD_BOX, svg, name)

    def test_the_mark_and_its_gradients_in_a_lockup_are_the_marks_own(self):
        mark = read(MARK)
        body = mark[mark.index("</defs>\n") + len("</defs>\n") : mark.rindex("\n</svg>")]
        defs = mark[mark.index("<defs>\n") + len("<defs>\n") : mark.index("\n</defs>")].split("\n")
        for name in LOCKUPS:
            svg = read(name)
            self.assertIn('<g transform="translate(24 30) scale(0.19)">' + "".join(body.split("\n")) + "</g>", svg, name)
            for line in defs:
                self.assertIn(line, svg, name)

    def test_the_wordmark_has_the_heading_colours_of_the_brand(self):
        stops = {
            "solidify-lockup-light.svg": ("#0A0A09", "#34373D"),
            "solidify-lockup-dark.svg": ("#FFFFFF", "#B0B8BC"),
        }
        for name, (top, bottom) in stops.items():
            self.assertIn(
                '<linearGradient id="ink" x1="0" y1="0" x2="0" y2="1">'
                f'<stop offset="0" stop-color="{top}"/><stop offset="1" stop-color="{bottom}"/></linearGradient>',
                read(name),
                name,
            )

    def test_the_two_lockups_differ_only_in_the_colours_of_the_wordmark(self):
        light, dark = (read(name) for name in LOCKUPS)
        ink = re.compile(r'<linearGradient id="ink".*?</linearGradient>')
        self.assertNotEqual(light, dark)
        self.assertEqual(ink.sub("", light), ink.sub("", dark))


def upstream_like(line_colour="#565B63"):
    """A small file with the structure that `make_lockups.derive` expects of an upstream lockup."""
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" ' + make_lockups.OLD_BOX + ' role="img" '
        'aria-label="Solidify, by someone">\n<title>Solidify, by someone</title>\n<defs>\n'
        '<linearGradient id="ink"><stop offset="0" stop-color="#000"/></linearGradient>\n</defs>\n'
        '<g transform="translate(24 30) scale(0.19)"><path d="M0 0" fill="url(#sheen)"/></g>\n'
        '<path d="M1 1Z" fill="url(#ink)"/><polygon points="1,1 2,2 3,1" fill="url(#ogh)"/>'
        '<polygon points="4,4 5,5 6,4" fill="url(#ogh)"/>'
        f'<path d="M9 9Z" fill="{line_colour}"/>\n</svg>\n'
    )


class Derivation(unittest.TestCase):
    def test_the_line_goes_the_wordmark_moves_and_the_names_and_the_box_change(self):
        out = make_lockups.derive(upstream_like(), "#565B63")
        self.assertNotIn("#565B63", out)
        self.assertNotIn("someone", out)
        self.assertIn(make_lockups.NEW_BOX, out)
        self.assertIn("<title>Solidify</title>", out)
        self.assertIn(
            '<g transform="translate(0 10.4)"><path d="M1 1Z" fill="url(#ink)"/>'
            '<polygon points="1,1 2,2 3,1" fill="url(#ogh)"/>'
            '<polygon points="4,4 5,5 6,4" fill="url(#ogh)"/></g>\n</svg>\n',
            out,
        )
        # Everything before the wordmark is the upstream file's, byte for byte.
        upstream = upstream_like()
        cut = upstream.index('<path d="M1 1Z"')
        self.assertEqual(
            out[out.index("<defs>") : out.index('<g transform="translate(0 10.4)">')],
            upstream[upstream.index("<defs>") : cut],
        )

    def test_a_file_that_is_not_shaped_like_the_upstream_one_is_refused(self):
        good = upstream_like()
        for broken, why in (
            (good.replace('fill="#565B63"', 'fill="#123456"'), "the line has another colour"),
            (good.replace('fill="url(#ink)"', 'fill="url(#other)"'), "no wordmark"),
            (good.replace('<polygon points="4,4 5,5 6,4" fill="url(#ogh)"/>', ""), "one diamond"),
            (good.replace("<title>Solidify, by someone</title>", ""), "no title"),
            (good.replace(' role="img"', ' role="img" aria-label="again"'), "two labels"),
            (good.replace(make_lockups.OLD_BOX, 'width="1" height="1"'), "the box is not where it was"),
            (good + good, "two lines"),
        ):
            with self.assertRaises(make_lockups.LockupError, msg=why):
                make_lockups.derive(broken, "#565B63")

    def test_only_the_known_upstream_files_are_made(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "solidify-lockup-light.svg"
            path.write_text(upstream_like(), encoding="utf-8")
            with self.assertRaises(make_lockups.LockupError) as caught:
                make_lockups.make(path)
            self.assertIn("not an upstream lockup", str(caught.exception))
            known = {git_blob_id(path.read_bytes()): ("solidify-lockup-light.svg", "#565B63")}
            with mock.patch.dict(make_lockups.UPSTREAM, known):
                name, text = make_lockups.make(path)
            self.assertEqual(name, "solidify-lockup-light.svg")
            self.assertIn("<title>Solidify</title>", text)

    def test_the_script_writes_the_files_and_checks_them(self):
        with tempfile.TemporaryDirectory() as folder:
            source = Path(folder) / "up.svg"
            source.write_text(upstream_like(), encoding="utf-8")
            out = Path(folder) / "out"
            out.mkdir()
            known = {git_blob_id(source.read_bytes()): ("solidify-lockup-light.svg", "#565B63")}

            def run(*arguments):
                with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                    return make_lockups.main(list(arguments))

            with mock.patch.dict(make_lockups.UPSTREAM, known):
                self.assertEqual(run(str(source), "--out-dir", str(out)), 0)
                made = (out / "solidify-lockup-light.svg").read_text(encoding="utf-8")
                self.assertNotIn("someone", made)
                self.assertEqual(run("--check", str(source), "--out-dir", str(out)), 0)
                (out / "solidify-lockup-light.svg").write_text(made + " ", encoding="utf-8")
                self.assertEqual(run("--check", str(source), "--out-dir", str(out)), 1)
            # A file the script does not know stops it with a message, not a stack trace.
            self.assertEqual(run(str(source), "--out-dir", str(out)), 2)


if __name__ == "__main__":
    unittest.main()
