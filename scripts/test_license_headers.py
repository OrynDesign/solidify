#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
"""Tests for scripts/license_headers.py: where the header goes, that it is added once,
what is left alone, and a run over a throw-away git repository.
Run: python -m unittest discover -s scripts (3.6 or later)."""
import io
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import license_headers as lh  # noqa: E402

C = "Copyright (c) 2026 Edoardo Guerra"
S = "SPDX-License-Identifier: GPL-3.0-or-later"


class Placement(unittest.TestCase):
    def test_rust_header_comes_before_inner_docs_and_attributes(self):
        text = "//! Docs of the module.\n#![forbid(unsafe_code)]\n\nfn main() {}\n"
        out = lh.with_header(text, "slash")
        self.assertEqual(out, "// %s\n// %s\n\n%s" % (C, S, text))

    def test_the_header_is_followed_by_one_empty_line_not_two(self):
        out = lh.with_header("\nfn a() {}\n", "slash")
        self.assertEqual(out, "// %s\n// %s\n\nfn a() {}\n" % (C, S))

    def test_a_shebang_stays_the_first_line(self):
        out = lh.with_header('#!/usr/bin/env bash\n# Does a thing.\nset -eu\n', "hash")
        self.assertEqual(out.splitlines()[:5], ["#!/usr/bin/env bash", "# " + C, "# " + S, "", "# Does a thing."])

    def test_a_python_encoding_line_stays_in_the_first_two_lines(self):
        out = lh.with_header('#!/usr/bin/env python3\n# -*- coding: utf-8 -*-\n"""Doc."""\n', "hash", True)
        self.assertEqual(out.splitlines()[:3], ["#!/usr/bin/env python3", "# -*- coding: utf-8 -*-", "# " + C])
        out = lh.with_header('# coding=latin-1\nx = 1\n', "hash", True)
        self.assertEqual(out.splitlines()[:2], ["# coding=latin-1", "# " + C])

    def test_a_python_docstring_is_still_the_docstring(self):
        out = lh.with_header('"""Doc."""\nx = 1\n', "hash", True)
        namespace = {}
        exec(compile(out, "f.py", "exec"), namespace)
        self.assertEqual(namespace["__doc__"], "Doc.")

    def test_cmd_uses_rem(self):
        out = lh.with_header("@echo off\r\necho hi\r\n", "rem")
        self.assertEqual(out, "REM %s\r\nREM %s\r\n\r\n@echo off\r\necho hi\r\n" % (C, S))

    def test_the_line_ending_is_kept(self):
        out = lh.with_header("a\r\nb\r\n", "hash")
        self.assertNotIn("\n", out.replace("\r\n", ""))
        self.assertTrue(out.endswith("a\r\nb\r\n"))

    def test_no_final_newline_stays_without_one(self):
        self.assertTrue(lh.with_header("x = 1", "hash").endswith("\n\nx = 1"))

    def test_a_byte_order_mark_stays_first(self):
        out = lh.with_header("﻿[package]\n", "hash")
        self.assertTrue(out.startswith("﻿# " + C))

    def test_an_empty_file_gets_just_the_header(self):
        self.assertEqual(lh.with_header("", "slash"), "// %s\n// %s\n" % (C, S))

    def test_the_header_is_ascii(self):
        for style in lh.PREFIX:
            for line in lh.header_lines(style):
                line.encode("ascii")


class Idempotence(unittest.TestCase):
    CASES = [
        ("slash", "//! Doc.\nfn f() {}\n", False),
        ("hash", "#!/bin/sh\nset -eu\n", False),
        ("hash", '#!/usr/bin/env python3\n"""Doc."""\n', True),
        ("hash", "[package]\nname = \"x\"\n", False),
        ("rem", "@echo off\r\n", False),
        ("slash", "", False),
    ]

    def test_a_second_run_changes_nothing(self):
        for style, text, py in self.CASES:
            once = lh.with_header(text, style, py)
            self.assertEqual(lh.with_header(once, style, py), once, text)
            self.assertEqual(lh.state(once, style), "present")

    def test_the_state_of_a_file(self):
        self.assertEqual(lh.state("fn a() {}\n", "slash"), "absent")
        self.assertEqual(lh.state("// %s\n// %s\n" % (C, S), "slash"), "present")
        # one of the two lines, another year, another licence, another comment style
        self.assertEqual(lh.state("// %s\nfn a() {}\n" % C, "slash"), "foreign")
        self.assertEqual(lh.state("// Copyright (c) 2025 Edoardo Guerra\n// %s\n" % S, "slash"), "foreign")
        self.assertEqual(lh.state("// %s\n// SPDX-License-Identifier: MIT\n" % C, "slash"), "foreign")
        self.assertEqual(lh.state("# %s\n# %s\n" % (C, S), "slash"), "foreign")

    def test_the_header_is_looked_for_only_near_the_top(self):
        text = "\n".join(["// x"] * 20) + "\n// %s\n// %s\n" % (C, S)
        self.assertEqual(lh.state(text, "slash"), "absent")


class Classification(unittest.TestCase):
    def test_the_languages_that_take_the_header(self):
        for path, style in [
            ("crates/openstl-core/src/lib.rs", "slash"),
            ("crates/openstl-gui/build.rs", "slash"),
            ("scripts/make_parts.py", "hash"),
            ("scripts/package-linux.sh", "hash"),
            ("scripts/setup-windows.ps1", "hash"),
            ("scripts/setup-windows.cmd", "rem"),
            ("Cargo.toml", "hash"),
            (".cargo/config.toml", "hash"),
            (".github/ISSUE_TEMPLATE/config.yml", "hash"),
        ]:
            self.assertEqual(lh.classify(path), ("header", style), path)

    def test_what_is_left_alone_has_a_reason(self):
        for path in [
            "LICENSE",
            "NOTICE",
            "Cargo.lock",
            "README.md",
            "doc/status.json",
            "doc/logo/openstl-logo.svg",
            "samples/real-world/model-a.stl",
            "samples/real-world/model-e.STL",
            "samples/real-world/SHA256SUMS",
            "crates/openstl-gui/assets/fonts/OFL.txt",
            "crates/openstl-gui/assets/fonts/OpenSans-Regular-subset.ttf",
            "crates/openstl-gui/assets/icons/openstl.ico",
            "crates/openstl-gui/assets/macos/Info.plist.in",
            "crates/openstl-gui/assets/linux/openstl.desktop",
            ".gitignore",
            ".gitattributes",
        ]:
            kind, reason = lh.classify(path)
            self.assertEqual(kind, "skip", path)
            self.assertTrue(reason, path)

    def test_a_file_type_nobody_decided_about_is_not_classified(self):
        self.assertEqual(lh.classify("tools/run.lua"), ("unclassified", None))
        self.assertEqual(lh.classify("Makefile"), ("unclassified", None))

    def test_every_table_entry_is_well_formed(self):
        for extension, style in lh.STYLE_BY_EXTENSION.items():
            self.assertTrue(extension.startswith("."))
            self.assertIn(style, lh.PREFIX)
        for table in (lh.SKIP_BY_EXTENSION, lh.SKIP_BY_PATH, lh.SKIP_BY_NAME):
            for key, reason in table.items():
                self.assertTrue(reason, key)
        for extension in lh.SKIP_BY_EXTENSION:
            self.assertNotIn(extension, lh.STYLE_BY_EXTENSION)


def git(directory, *args):
    subprocess.check_call(
        ["git", "-c", "user.name=t", "-c", "user.email=t@example.org", "-C", directory] + list(args),
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )


class Repository(unittest.TestCase):
    """The whole script, on a git repository made in a temporary folder."""

    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="license-headers-")
        self.addCleanup(shutil.rmtree, self.dir, True)
        try:
            git(self.dir, "init", "-q")
        except (OSError, subprocess.CalledProcessError):
            self.skipTest("git is not available")

    def put(self, name, data, track=True):
        path = os.path.join(self.dir, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "wb") as f:
            f.write(data)
        if track:
            git(self.dir, "add", name)
        return path

    def run_main(self, *args):
        out = io.StringIO()
        with redirect_stdout(out):
            code = lh.main(list(args) + ["--root", self.dir])
        return code, out.getvalue()

    def test_check_lists_the_files_without_the_header_and_apply_fixes_them(self):
        self.put("src/lib.rs", b"//! Doc.\nfn f() {}\n")
        self.put("run.sh", b"#!/bin/sh\necho hi\n")
        self.put("data.json", b"{}\n")
        self.put("LICENSE", b"text\n")
        self.put("target/x.rs", b"fn ignored() {}\n", track=False)
        code, out = self.run_main("--check")
        self.assertEqual(code, 1)
        self.assertIn("no header: src/lib.rs", out)
        self.assertIn("no header: run.sh", out)
        self.assertNotIn("data.json", out)
        self.assertNotIn("target", out)
        code, out = self.run_main("--apply")
        self.assertEqual(code, 0, out)
        code, out = self.run_main("--check")
        self.assertEqual(code, 0, out)
        self.assertIn("2 file(s) have the header", out)
        with open(os.path.join(self.dir, "run.sh"), "rb") as f:
            self.assertEqual(f.read().decode().splitlines()[:3], ["#!/bin/sh", "# " + C, "# " + S])
        with open(os.path.join(self.dir, "target", "x.rs")) as f:
            self.assertEqual(f.read(), "fn ignored() {}\n")

    def test_apply_twice_changes_nothing(self):
        path = self.put("a.py", b'"""Doc."""\n')
        self.run_main("--apply")
        with open(path, "rb") as f:
            first = f.read()
        code, out = self.run_main("--apply")
        self.assertEqual(code, 0)
        self.assertNotIn("added:", out)
        with open(path, "rb") as f:
            self.assertEqual(f.read(), first)

    def test_a_file_type_that_is_not_classified_fails_the_check(self):
        self.put("tools/run.lua", b"print(1)\n")
        code, out = self.run_main("--check")
        self.assertEqual(code, 1)
        self.assertIn("not classified", out)

    def test_another_licence_line_is_reported_and_not_touched(self):
        path = self.put("x.rs", b"// SPDX-License-Identifier: MIT\nfn f() {}\n")
        code, out = self.run_main("--apply")
        self.assertEqual(code, 1)
        self.assertIn("another copyright or SPDX line", out)
        with open(path, "rb") as f:
            self.assertEqual(f.read(), b"// SPDX-License-Identifier: MIT\nfn f() {}\n")

    def test_a_powershell_file_must_stay_ascii(self):
        self.put("s.ps1", "# café\r\n".encode("utf-8"))
        code, out = self.run_main("--check")
        self.assertEqual(code, 1)
        self.assertIn("not ASCII", out)

    def test_a_crlf_script_keeps_its_line_ends(self):
        path = self.put("s.cmd", b"@echo off\r\necho hi\r\n")
        self.run_main("--apply")
        with open(path, "rb") as f:
            data = f.read()
        self.assertEqual(data.count(b"\n"), data.count(b"\r\n"))
        self.assertTrue(data.startswith(b"REM Copyright"))

    def test_not_a_repository_is_an_error(self):
        empty = tempfile.mkdtemp(prefix="license-headers-none-")
        self.addCleanup(shutil.rmtree, empty, True)
        out, err = io.StringIO(), io.StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            code = lh.main(["--check", "--root", os.path.join(empty, "missing")])
        self.assertEqual(code, 2)
        self.assertIn("cannot list the files", err.getvalue())


if __name__ == "__main__":
    unittest.main()
