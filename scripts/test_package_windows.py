#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of scripts/package_windows.py that run on any system (standard library only).

    python -m unittest discover -s scripts        (from the repository root)
    python scripts/test_package_windows.py

The script needs Windows to build; with --no-build it only packs programs that exist. Here they
are files that look enough like programs for its checks (the start of an executable, the names
in an import table), and `cargo` is a stand-in that answers a project with no crates. What this
cannot say: that a real build gives programs that pass the checks (the first run on Windows does).
"""

import hashlib
import os
import re
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "package_windows.py"
sys.path.insert(0, str(ROOT / "scripts"))
import package_windows  # noqa: E402

GOOD = b"MZ" + b"\0" * 62 + b"KERNEL32.dll\0ntdll.dll\0api-ms-win-core-synch-l1-2-0.dll\0"
VERSION = re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(encoding="utf-8"), re.MULTILINE).group(1)
NAME = "solidify-%s-windows-x86_64" % VERSION


class Checks(unittest.TestCase):
    def check(self, data, folders=("D:\\a\\Solidify\\Solidify", "C:\\Users\\runner\\.cargo")):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "solidify.exe"
            path.write_bytes(data)
            return package_windows.check_program(path, folders)

    def test_a_program_that_needs_only_windows_is_accepted(self):
        self.assertEqual(self.check(GOOD), [])

    def test_the_visual_cpp_runtime_in_the_imports_is_refused_in_any_case(self):
        for name in (b"VCRUNTIME140.dll", b"vcruntime140_1.dll", b"MSVCP140.dll"):
            with self.subTest(name=name):
                problems = self.check(GOOD + name + b"\0")
                self.assertEqual(len(problems), 1, problems)
                self.assertIn("C runtime is not linked in", problems[0])

    def test_the_folders_of_the_build_machine_are_refused_with_either_slash_and_any_case(self):
        for held in (b"D:\\a\\Solidify\\Solidify\\crates\\x.rs", b"d:/a/solidify/solidify/crates/x.rs"):
            with self.subTest(held=held):
                problems = self.check(GOOD + held)
                self.assertEqual(len(problems), 1, problems)
                self.assertIn("holds the folder", problems[0])
        self.assertEqual(len(self.check(GOOD + b"C:/Users/runner/.cargo/registry")), 1)

    def test_a_file_that_is_no_program_or_is_missing_is_refused(self):
        self.assertIn("not a Windows executable", self.check(b"hello")[0])
        self.assertIn("cannot be read", package_windows.check_program("no-such-file.exe", [])[0])


def stand_in_cargo(folder):
    """A `cargo` that answers `cargo metadata` as a project with no crates does, and fails it when
    STAND_IN_NO_METADATA is set; `cargo fetch` does nothing."""
    path = Path(folder) / "cargo"
    path.write_text(
        "#!/bin/sh\n"
        'if [ "$1" = metadata ]; then\n'
        '  [ -z "$STAND_IN_NO_METADATA" ] || exit 1\n'
        "  echo '{\"packages\": [], \"workspace_members\": [], \"resolve\": {\"nodes\": []}}'\n"
        "fi\n",
        encoding="utf-8",
    )
    path.chmod(0o755)
    return path


@unittest.skipUnless(os.name == "posix", "the stand-in for cargo is a shell script")
class PackageScript(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.work = Path(self._tmp.name)
        self.cargo = stand_in_cargo(self.work)
        self.release = self.work / "target" / "release"
        self.release.mkdir(parents=True)
        for program in package_windows.PROGRAMS:
            (self.release / program).write_bytes(GOOD + program.encode("ascii"))

    def package(self, out="out", extra=(), no_metadata=""):
        env = dict(os.environ)
        env.update(CARGO=str(self.cargo), CARGO_TARGET_DIR=str(self.work / "target"), SOURCE_DATE_EPOCH="1767225600")
        env["STAND_IN_NO_METADATA"] = no_metadata
        done = subprocess.run(
            [sys.executable, str(SCRIPT), "--no-build", "--out", str(self.work / out)] + list(extra),
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            universal_newlines=True,
        )
        return done, self.work / out

    def test_the_zip_holds_the_programs_the_texts_and_the_notices(self):
        done, out = self.package()
        self.assertEqual(done.returncode, 0, done.stdout)
        with zipfile.ZipFile(str(out / (NAME + ".zip"))) as z:
            names = sorted(z.namelist())
            readme = z.read(NAME + "/README.txt").decode("utf-8")
            notices = z.read(NAME + "/THIRD-PARTY-NOTICES.txt").decode("utf-8")
        self.assertEqual(
            names,
            sorted(
                NAME + "/" + n
                for n in ("LICENSE", "NOTICE", "README.txt", "THIRD-PARTY-NOTICES.txt", "solidify-gui.exe", "solidify.exe")
            ),
        )
        self.assertTrue(notices.startswith("THIRD-PARTY NOTICES OF Solidify"), notices[:80])
        self.assertIn("SmartScreen", readme)
        self.assertIn('click "More info", then "Run anyway"', " ".join(readme.split()))
        self.assertIn(VERSION, readme)
        self.assertIn("THIRD-PARTY-NOTICES.txt", readme)
        self.assertIn("WITHOUT ANY WARRANTY", readme)
        self.assertNotIn("\n", readme.replace("\r\n", ""), "the README must end its lines with CRLF")

    def test_the_sha256_file_is_in_the_format_of_sha256sum_and_is_the_hash_of_the_zip(self):
        done, out = self.package()
        self.assertEqual(done.returncode, 0, done.stdout)
        digest = hashlib.sha256((out / (NAME + ".zip")).read_bytes()).hexdigest()
        self.assertEqual((out / (NAME + ".zip.sha256")).read_text(encoding="ascii"), "%s  %s.zip\n" % (digest, NAME))

    def test_the_same_programs_give_the_same_zip(self):
        first, out_a = self.package("a")
        second, out_b = self.package("b")
        self.assertEqual((first.returncode, second.returncode), (0, 0), first.stdout + second.stdout)
        self.assertEqual((out_a / (NAME + ".zip")).read_bytes(), (out_b / (NAME + ".zip")).read_bytes())

    def test_a_program_that_needs_the_visual_cpp_runtime_makes_no_package(self):
        (self.release / "solidify-gui.exe").write_bytes(GOOD + b"VCRUNTIME140.dll\0")
        done, out = self.package()
        self.assertNotEqual(done.returncode, 0, done.stdout)
        self.assertIn("C runtime is not linked in", done.stdout)
        self.assertEqual(list(out.glob("*")) if out.exists() else [], [])

    def test_a_program_that_holds_the_folder_of_the_sources_makes_no_package(self):
        (self.release / "solidify.exe").write_bytes(GOOD + str(ROOT / "crates").encode("utf-8"))
        done, out = self.package()
        self.assertNotEqual(done.returncode, 0, done.stdout)
        self.assertIn("holds the folder", done.stdout)
        self.assertEqual(list(out.glob("*")) if out.exists() else [], [])

    def test_no_package_is_made_when_the_notices_cannot_be_written_and_nothing_is_left_in_the_way(self):
        done, out = self.package(no_metadata="1")
        self.assertNotEqual(done.returncode, 0, done.stdout)
        self.assertIn("THIRD-PARTY-NOTICES.txt", done.stdout)
        self.assertEqual(list(out.glob("*")), [], "a half made package was left")
        again, _ = self.package()
        self.assertEqual(again.returncode, 0, again.stdout)

    def test_a_finished_package_is_never_replaced_or_removed_by_a_later_run(self):
        done, out = self.package()
        self.assertEqual(done.returncode, 0, done.stdout)
        before = sorted(str(p.relative_to(out)) for p in out.rglob("*"))
        again, _ = self.package()
        self.assertNotEqual(again.returncode, 0, again.stdout)
        self.assertIn("exists already", again.stdout)
        self.assertEqual(sorted(str(p.relative_to(out)) for p in out.rglob("*")), before)

    def test_check_only_judges_files_and_builds_nothing(self):
        good, _ = self.package(extra=["--check-only", str(self.release / "solidify.exe")])
        self.assertEqual(good.returncode, 0, good.stdout)
        (self.release / "bad.exe").write_bytes(GOOD + b"msvcp140.dll\0")
        bad, _ = self.package(extra=["--check-only", str(self.release / "bad.exe")])
        self.assertEqual(bad.returncode, 1, bad.stdout)

    def test_the_help_says_how_to_use_the_script(self):
        done = subprocess.run(
            [sys.executable, str(SCRIPT), "--help"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, universal_newlines=True
        )
        self.assertEqual(done.returncode, 0, done.stdout)
        for option in ("--out", "--no-build", "--check-only"):
            self.assertIn(option, done.stdout)


if __name__ == "__main__":
    unittest.main()
