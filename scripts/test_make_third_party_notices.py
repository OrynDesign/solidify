#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.
"""Tests for scripts/make_third_party_notices.py on small hand-made `cargo metadata` data and
crate folders in a temporary directory (no cargo, no registry).
Run: python -m unittest discover -s scripts (3.6 or later)."""
import io
import json
import os
import shutil
import sys
import tempfile
import unittest
from contextlib import redirect_stdout

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import make_third_party_notices as m  # noqa: E402


def rank(expression):
    return m.judge(m.parse(expression))[:2]


class Licences(unittest.TestCase):
    def test_an_or_takes_the_best_option_and_says_which(self):
        self.assertEqual(rank("MIT OR Apache-2.0"), (m.OK, "MIT"))
        self.assertEqual(rank("Apache-2.0 OR GPL-2.0-only"), (m.OK, "Apache-2.0"))
        self.assertEqual(rank("GPL-2.0-only OR Apache-2.0"), (m.OK, "Apache-2.0"))
        self.assertEqual(rank("Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT")[0], m.OK)

    def test_the_old_slash_means_or(self):
        self.assertEqual(rank("MIT/Apache-2.0"), (m.OK, "MIT"))
        self.assertEqual(rank("MIT / Apache-2.0"), (m.OK, "MIT"))

    def test_an_and_takes_the_worst_part(self):
        self.assertEqual(rank("(MIT OR Apache-2.0) AND Unicode-3.0"), (m.OK, "MIT AND Unicode-3.0"))
        self.assertEqual(rank("(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0")[0], m.UNCLEAR)
        self.assertEqual(rank("MIT AND GPL-2.0-only")[0], m.NOT_OK)

    def test_a_licence_that_only_allows_gpl_2_is_not_compatible(self):
        self.assertEqual(rank("GPL-2.0-only")[0], m.NOT_OK)

    def test_an_unknown_licence_is_unclear_not_compatible(self):
        self.assertEqual(rank("LicenseRef-something")[0], m.UNCLEAR)
        self.assertEqual(rank("MIT OR LicenseRef-something"), (m.OK, "MIT"))

    def test_every_known_licence_has_a_reason(self):
        for atom, (kind, why) in m.ATOMS.items():
            self.assertIn(kind, (m.OK, m.UNCLEAR, m.NOT_OK))
            self.assertTrue(why, atom)


def package(name, version, licence, directory, kinds=("lib",), authors=()):
    return {
        "id": "registry+x#%s@%s" % (name, version),
        "name": name,
        "version": version,
        "license": licence,
        "authors": list(authors),
        "manifest_path": os.path.join(directory, "Cargo.toml"),
        "targets": [{"kind": list(kinds)}],
    }


def node(package_id, deps):
    """deps: (id, kind) with kind None for a normal dependency."""
    return {
        "id": package_id,
        "deps": [{"pkg": dep, "dep_kinds": [{"kind": kind}]} for dep, kind in deps],
    }


class Crates(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="notices-")
        self.addCleanup(shutil.rmtree, self.dir, True)

    def crate(self, name, files=None):
        directory = os.path.join(self.dir, name)
        os.makedirs(directory, exist_ok=True)
        for rel, text in (files or {}).items():
            path = os.path.join(directory, rel)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "wb") as f:
                f.write(text.encode("utf-8"))
        return directory

    def metadata(self):
        """The workspace crate `app` needs `mit` and `apache`; `app` has `gen` (a build
        dependency) and `derive` (a procedural macro) that need `helper`; `mit` needs `leaf`."""
        mit = package("mit", "1.0.0", "MIT", self.crate(
            "mit", {"LICENSE-MIT": "MIT text\nCopyright A\n", "README.md": "not a licence"}))
        apache = package("apache", "2.0.0", "Apache-2.0", self.crate(
            "apache", {"LICENSE": "Apache text\n", "NOTICE": "Notice of apache\n"}))
        leaf = package("leaf", "0.1.0", "MIT", self.crate(
            "leaf", {"LICENSE.txt": "MIT text\r\nCopyright A   \r\n\r\n"}))
        bare = package("bare", "0.2.0", "MIT OR Apache-2.0", self.crate("bare"), authors=["Somebody"])
        gen = package("gen", "1.0.0", "GPL-3.0-only", self.crate("gen", {"LICENSE": "gen"}))
        derive = package("derive", "1.0.0", "MIT", self.crate("derive", {"LICENSE": "derive"}),
                         kinds=("proc-macro",))
        helper = package("helper", "1.0.0", "MIT", self.crate("helper", {"LICENSE": "helper"}))
        app = package("app", "0.1.0", "GPL-3.0-or-later", self.crate("app"))
        ids = {p["name"]: p["id"] for p in (mit, apache, leaf, bare, gen, derive, helper, app)}
        nodes = [
            node(ids["app"], [(ids["mit"], None), (ids["apache"], None), (ids["bare"], None),
                              (ids["gen"], "build"), (ids["derive"], None)]),
            node(ids["mit"], [(ids["leaf"], None)]),
            node(ids["derive"], [(ids["helper"], None)]),
            node(ids["gen"], [(ids["helper"], None)]),
            node(ids["apache"], []), node(ids["leaf"], []), node(ids["bare"], []),
            node(ids["helper"], []),
        ]
        return [("test-target", {
            "packages": [mit, apache, leaf, bare, gen, derive, helper, app],
            "workspace_members": [ids["app"]],
            "resolve": {"nodes": nodes},
        })]

    def test_only_what_is_linked_into_the_program_is_listed(self):
        crates, where = m.shipped(self.metadata())
        names = sorted(p["name"] for p in crates.values())
        # Not the workspace crate, not a build dependency, not a procedural macro or what only
        # it needs.
        self.assertEqual(names, ["apache", "bare", "leaf", "mit"])
        self.assertTrue(all(w == ["test-target"] for w in where.values()))

    def test_a_licence_text_is_given_once_with_the_crates_that_carry_it(self):
        saved = m.OWN_FONTS
        m.OWN_FONTS = []
        self.addCleanup(setattr, m, "OWN_FONTS", saved)
        text = m.notices(self.metadata())
        # `mit` and `leaf` have the same text (one with CRLF and spaces at the ends of lines).
        self.assertEqual(text.count("MIT text"), 1)
        self.assertIn("The licence text carried by 2 crates:\n  leaf 0.1.0, mit 1.0.0", text)
        # The notice file of an Apache crate is reproduced next to its licence.
        self.assertIn("Notice of apache", text)
        self.assertIn("Apache text", text)
        # Something that is no licence file is not.
        self.assertNotIn("not a licence", text)
        # A crate with no licence file is listed with its licence and its authors.
        self.assertIn("bare 0.2.0: MIT OR Apache-2.0 (Somebody)", text)
        # What is not linked is not there.
        for left_out in ("derive", "helper", "gen"):
            self.assertNotIn("\n" + left_out, text)

    def test_the_fonts_of_the_window_are_in_the_notices(self):
        text = m.notices(self.metadata())
        self.assertIn("Open Sans", text)
        self.assertIn("SIL OPEN FONT LICENSE", text)

    def test_a_note_about_an_embedded_font_comes_with_the_crate_that_embeds_it(self):
        meta = self.metadata()
        self.assertNotIn("Cantarell", m.notices(meta))
        pkg = package("sctk-adwaita", "0.10.1", "MIT", self.crate("sctk-adwaita", {"LICENSE": "sctk"}))
        meta[0][1]["packages"].append(pkg)
        app_id = meta[0][1]["workspace_members"][0]
        for n in meta[0][1]["resolve"]["nodes"]:
            if n["id"] == app_id:
                n["deps"].append({"pkg": pkg["id"], "dep_kinds": [{"kind": None}]})
        meta[0][1]["resolve"]["nodes"].append(node(pkg["id"], []))
        self.assertIn("embeds the font Cantarell", m.notices(meta))

    def test_the_text_does_not_change_between_runs(self):
        self.assertEqual(m.notices(self.metadata()), m.notices(self.metadata()))

    def test_the_licence_files_of_a_crate_that_keeps_them_in_another_folder(self):
        directory = self.crate("epaint_default_fonts", {"fonts/UFL.txt": "ufl", "fonts/a.ttf": "x"})
        pkg = package("epaint_default_fonts", "0.1.0", "MIT", directory)
        found = [os.path.basename(p) for p in m.licence_files(pkg)]
        self.assertEqual(found, ["UFL.txt"])

    def test_the_table_has_a_row_for_each_expression_with_a_verdict(self):
        rows = m.table(self.metadata()).splitlines()
        self.assertTrue(rows[0].startswith("| Licence expression"))
        body = "\n".join(rows[2:])
        self.assertIn("| `MIT` | 2 | **compatible** |", body)
        self.assertIn("| `Apache-2.0` | 1 | **compatible** |", body)
        self.assertIn("| `MIT OR Apache-2.0` | 1 | **compatible** |", body)
        self.assertIn("leaf 0.1.0, mit 1.0.0", body)

    def test_a_missing_source_stops_the_script_with_a_message(self):
        meta = self.metadata()
        shutil.rmtree(os.path.join(self.dir, "mit"))
        with self.assertRaises(SystemExit) as caught:
            m.notices(meta)
        self.assertIn("mit 1.0.0", str(caught.exception))

    def test_check_says_whether_the_file_is_what_the_script_writes(self):
        saved = m.OWN_FONTS
        m.OWN_FONTS = []
        self.addCleanup(setattr, m, "OWN_FONTS", saved)
        meta_path = os.path.join(self.dir, "meta.json")
        with open(meta_path, "w") as f:
            json.dump(self.metadata()[0][1], f)
        out = os.path.join(self.dir, "sub", "NOTICES.txt")

        def run(*extra):
            with redirect_stdout(io.StringIO()):
                return m.main(["--metadata", meta_path, "--out", out] + list(extra))

        self.assertEqual(run("--check"), 1)  # no file yet
        self.assertEqual(run(), 0)  # writes it (and the folder)
        self.assertEqual(run("--check"), 0)
        with open(out, "a") as f:
            f.write("changed\n")
        self.assertEqual(run("--check"), 1)


if __name__ == "__main__":
    unittest.main()
