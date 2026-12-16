#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of scripts/release_check.py (standard library only).

    python -m unittest discover -s scripts        (from the repository root)
    python scripts/test_release_check.py

The packages here are made by the test with files that look enough like the real ones for the
checks (the commit in the window, the version resource of an .exe, the Info.plist); the command
line of a package is a shell script that says what the real one says. What this cannot say: that
the packages of the three scripts have exactly this layout once built (the first run of the
workflow does), and how the real programs behave.
"""

import contextlib
import hashlib
import io
import os
import plistlib
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))
import release_check  # noqa: E402

COMMIT = "4a3e41b"
VERSION = release_check.workspace_version()
CLI = """#!/bin/sh
case "$1" in
  --version) echo "solidify {version}" ;;
  convert) while [ $# -gt 0 ]; do [ "$1" = -o ] && out=$2; shift; done
           printf "ISO-10303-21;\\nHEADER;\\nFILE_NAME('x','t',('Solidify'),(''),'Solidify {version}','Solidify {version}','');\\n" > "$out" ;;
esac
"""


def version_resource(key, value):
    """The String structure of a version resource, as the resource compiler writes it."""
    name = key.encode("utf-16-le") + b"\0\0"
    text = value.encode("utf-16-le") + b"\0\0"
    body = struct.pack("<HHH", 6 + len(name) + len(text), len(value) + 1, 1) + name
    return body + b"\0" * (-len(body) % 4) + text


def make_package(folder, system, version=VERSION, kind=None, **changes):
    """Writes a package (and its .sha256) of `system` into `folder`; `changes` break one thing:
    readme_version, commit (in the window), dirty, exe_version, plist_version, sha, notices,
    missing, cli_version, name_version. Returns the path of the archive."""
    kind = kind or ("tar.gz" if system == "linux" else "zip")
    stem = "solidify-%s-%s-%s" % (changes.get("name_version", version), system, {"windows": "x86_64", "linux": "x86_64", "macos": "universal"}[system])
    commit = changes.get("commit", COMMIT)
    window = b"\x7fELF" + b"0.1.0 " + commit.encode() + (b"-dirty" if changes.get("dirty") else b"")
    if system == "windows":
        shown = changes.get("exe_version", version)
        window = b"MZ" + window + version_resource("ProductVersion", shown) + version_resource("FileVersion", shown)
    files = {
        "LICENSE": b"licence",
        "NOTICE": b"notice",
        "README.txt": ("Solidify %s for %s\n" % (changes.get("readme_version", version), system)).encode(),
        "THIRD-PARTY-NOTICES.txt": (
            changes.get("notices", "THIRD-PARTY NOTICES OF Solidify\nThe licence text carried by 3 crates:\n")
        ).encode(),
    }
    layout = release_check.PROGRAMS[system]
    files[layout[0]] = window
    files[layout[1]] = CLI.format(version=changes.get("cli_version", version)).encode()
    if system == "macos":
        plist = {"CFBundleShortVersionString": changes.get("plist_version", version), "CFBundleVersion": version}
        files["Solidify.app/Contents/Info.plist"] = plistlib.dumps(plist)
    if changes.get("missing"):
        del files[changes["missing"]]
    archive = Path(folder) / (stem + "." + kind)
    if kind == "zip":
        with zipfile.ZipFile(str(archive), "w") as z:
            for name, data in files.items():
                z.writestr("%s/%s" % (stem, name), data)  # the permission bits are lost, as with ditto and unzip
    else:
        with tarfile.open(str(archive), "w:gz") as t:
            for name, data in files.items():
                info = tarfile.TarInfo("%s/%s" % (stem, name))
                info.size, info.mode = len(data), 0o755 if name.startswith("bin/") else 0o644
                t.addfile(info, io.BytesIO(data))
    digest = changes.get("sha", hashlib.sha256(archive.read_bytes()).hexdigest())
    archive.with_name(archive.name + ".sha256").write_text("%s  %s\n" % (digest, archive.name), encoding="ascii")
    return archive


class TagInfo(unittest.TestCase):
    def info(self, tag, notes=None, github=None):
        """The lines for `tag` as if the version of the workspace were 0.1.0, with `notes` as the text of the notes of 0.1.0
        (None: no file) and `github` as the files of the .github folder, {name: text} (None: it is not looked at)."""
        with tempfile.TemporaryDirectory() as tmp:
            tmp, folder = Path(tmp), None
            if notes is not None:
                (tmp / "0.1.0.md").write_text(notes, encoding="utf-8")
            if github is not None:
                folder = tmp / ".github"
                folder.mkdir()
                for name, text in github.items():
                    (folder / name).parent.mkdir(parents=True, exist_ok=True)
                    (folder / name).write_text(text, encoding="utf-8")
            return release_check.tag_info(tag, "0.1.0", tmp, folder)

    def warned(self, tag, notes, actions=False, github=None):
        """The lines for `tag` and what was said on stderr, as inside GitHub Actions (`actions`) or on a computer."""
        said = io.StringIO()
        with mock.patch.dict(os.environ, {"GITHUB_ACTIONS": "true" if actions else ""}), contextlib.redirect_stderr(said):
            return self.info(tag, notes, github), said.getvalue()

    def tree(self, tmp, notes):
        """A copy of the script in a folder with the files it reads (the folder is its ROOT): the function that runs `tag TAG` there."""
        tmp = Path(tmp)
        (tmp / "scripts").mkdir()
        shutil.copy(str(ROOT / "scripts" / "release_check.py"), str(tmp / "scripts"))
        (tmp / "Cargo.toml").write_text('[workspace.package]\nversion = "0.1.0"\n', encoding="utf-8")
        (tmp / "doc" / "releases").mkdir(parents=True)
        (tmp / "doc" / "releases" / "0.1.0.md").write_text(notes, encoding="utf-8")

        def run(tag):
            return subprocess.run(
                [sys.executable, str(tmp / "scripts" / "release_check.py"), "tag", tag],
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, universal_newlines=True,
            )

        return run

    def test_a_tag_of_the_version_of_the_workspace_is_a_release(self):
        self.assertEqual(self.info("v0.1.0", notes="notes"), ["version=0.1.0", "prerelease=false", "notes=doc/releases/0.1.0.md"])

    def test_a_suffix_makes_a_prerelease_of_the_same_version(self):
        self.assertEqual(self.info("v0.1.0-rc1", notes="notes")[:2], ["version=0.1.0", "prerelease=true"])

    def test_a_trial_run_has_no_tag(self):
        self.assertEqual(self.info(None, notes="notes"), ["version=0.1.0", "prerelease=false", "notes=doc/releases/0.1.0.md"])

    def test_the_notes_are_the_file_of_the_version_when_it_exists(self):
        self.assertEqual(self.info("v0.1.0-rc1", notes="notes")[2], "notes=doc/releases/0.1.0.md")

    def test_another_version_or_a_name_that_is_no_tag_is_refused(self):
        for tag in ("v0.1.1", "v0.2.0-rc1", "0.1.0", "v0.1", "v0.1.0-", "vfoo.bar.baz", "v0.1.0 rc1", "v0.1.0/../x"):
            with self.subTest(tag=tag), self.assertRaises(SystemExit):
                self.info(tag)

    def test_the_tag_of_a_release_is_refused_while_the_notes_have_placeholders(self):
        with self.assertRaises(SystemExit) as refused:
            self.warned("v0.1.0", "# 0.1.0\n[[TODO]]\ntext\nmore [[X]] and [[Y]]\n")
        self.assertIn("line(s) 2, 4", str(refused.exception))

    def test_a_prerelease_and_a_trial_run_only_warn_and_notes_without_placeholders_say_nothing(self):
        for tag in ("v0.1.0-rc1", None):
            with self.subTest(tag=tag):
                lines, said = self.warned(tag, "[[TODO]]\n")
                self.assertEqual(lines[2], "notes=doc/releases/0.1.0.md")  # the draft keeps its text
                self.assertIn("line(s) 1", said)
        done = self.warned("v0.1.0", "[a link](x) and [b] [c]\n")
        self.assertEqual(done, (["version=0.1.0", "prerelease=false", "notes=doc/releases/0.1.0.md"], ""))

    def test_the_tag_of_a_release_is_refused_without_the_notes(self):
        with self.assertRaises(SystemExit) as refused:
            self.warned("v0.1.0", None)
        self.assertIn("doc/releases/0.1.0.md does not exist", str(refused.exception))

    def test_a_prerelease_and_a_trial_run_without_the_notes_only_warn(self):
        for tag in ("v0.1.0-rc1", None):
            with self.subTest(tag=tag):
                lines, said = self.warned(tag, None)
                self.assertEqual(lines[2], "notes=")
                self.assertIn("does not exist", said)

    def test_the_warning_is_an_annotation_inside_github_actions(self):
        self.assertTrue(self.warned("v0.1.0-rc1", "[[X]]\n", actions=True)[1].startswith("::warning::"))
        self.assertTrue(self.warned("v0.1.0-rc1", "[[X]]\n")[1].startswith("warning: "))

    def test_the_tag_of_a_release_is_refused_while_the_temporary_ci_log_code_is_in_the_repository(self):
        marked = {"workflows/ci.yml": "name: ci\n# %s\n" % release_check.TEMP_MARK}
        for github, named in (({"ci-log.sh": "#!/bin/bash\n"}, ".github/ci-log.sh"), (marked, ".github/workflows/ci.yml")):
            with self.subTest(named=named):
                with self.assertRaises(SystemExit) as refused:
                    self.warned("v0.1.0", "notes", github=github)
                self.assertIn(named, str(refused.exception))
        clean = {"workflows/ci.yml": "name: ci\n", "ISSUE_TEMPLATE/bug.md": "text\n"}
        self.assertEqual(self.warned("v0.1.0", "notes", github=clean)[0][1], "prerelease=false")

    def test_a_prerelease_and_a_trial_run_do_not_look_at_the_temporary_code(self):
        github = {"ci-log.sh": "text\n", "workflows/ci.yml": "# %s\n" % release_check.TEMP_MARK}
        for tag in ("v0.1.0-rc1", None):
            with self.subTest(tag=tag):
                lines = ["version=0.1.0", "prerelease=%s" % ("true" if tag else "false"), "notes=doc/releases/0.1.0.md"]
                self.assertEqual(self.warned(tag, "notes", github=github), (lines, ""))

    def test_the_script_keeps_the_warning_out_of_the_lines_for_github_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            run = self.tree(tmp, "[[TODO]]\n")
            done = run("v0.1.0-rc1")
            self.assertEqual((done.returncode, done.stdout), (0, "version=0.1.0\nprerelease=true\nnotes=doc/releases/0.1.0.md\n"))
            self.assertIn("line(s) 1", done.stderr)
            done = run("v0.1.0")
            self.assertEqual((done.returncode, done.stdout), (1, ""))
            self.assertIn("line(s) 1", done.stderr)

    def test_the_script_refuses_the_tag_of_a_release_while_the_temporary_code_is_there(self):
        with tempfile.TemporaryDirectory() as tmp:
            run = self.tree(tmp, "ready\n")
            (Path(tmp) / ".github").mkdir()
            script = Path(tmp) / ".github" / "ci-log.sh"
            script.write_text("#!/bin/bash\n", encoding="utf-8")
            done = run("v0.1.0")
            self.assertEqual((done.returncode, done.stdout), (1, ""))
            self.assertIn("ci-log.sh", done.stderr)
            done = run("v0.1.0-rc1")
            self.assertEqual((done.returncode, done.stderr), (0, ""))
            script.unlink()
            self.assertEqual(run("v0.1.0").returncode, 0)


        done = subprocess.run(
            [sys.executable, str(ROOT / "scripts" / "release_check.py"), "tag", "v%s-rc2" % VERSION],
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, universal_newlines=True,
        )
        self.assertEqual(done.returncode, 0, done.stdout)
        self.assertIn("version=%s\nprerelease=true\n" % VERSION, done.stdout)


class ResourceString(unittest.TestCase):
    def test_the_version_is_read_from_the_resource_with_and_without_padding(self):
        for value in ("0.1.0", "0.1.0.0", "1.22.333"):
            with self.subTest(value=value):
                blob = b"MZ" + b"\0" * 40 + version_resource("ProductVersion", value) + b"\xff" * 8
                self.assertEqual(release_check.resource_string(blob, "ProductVersion"), value)

    def test_no_resource_gives_none(self):
        self.assertIsNone(release_check.resource_string(b"MZ" + b"\0" * 100, "ProductVersion"))


class Packages(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.folder = Path(self._tmp.name)

    def problems(self, system, run=False, **changes):
        archive = make_package(self.folder, system, **changes)
        found = release_check.check_package(archive, VERSION, COMMIT, run)
        archive.unlink()
        return found

    def test_a_package_of_each_system_with_the_right_version_passes(self):
        for system in ("windows", "linux", "macos"):
            with self.subTest(system=system):
                self.assertEqual(self.problems(system), [])

    def test_a_missing_file_is_named(self):
        found = self.problems("linux", missing="THIRD-PARTY-NOTICES.txt")
        self.assertEqual(len(found), 1)
        self.assertIn("missing THIRD-PARTY-NOTICES.txt", found[0])

    def test_a_readme_that_says_another_version_is_refused(self):
        self.assertIn("README.txt does not say", self.problems("windows", readme_version="0.0.9")[0])

    def test_a_name_with_another_version_is_refused(self):
        self.assertIn("the name says 0.0.9", self.problems("macos", name_version="0.0.9")[0])

    def test_a_stub_of_the_notices_is_refused(self):
        self.assertIn("THIRD-PARTY-NOTICES.txt is not the file", self.problems("linux", notices="empty")[0])

    def test_a_hash_that_is_not_the_one_of_the_archive_is_refused(self):
        self.assertIn("does not hold the sha256", self.problems("linux", sha="0" * 64)[0])

    def test_a_window_built_without_the_commit_or_from_a_dirty_tree_is_refused(self):
        self.assertIn("does not hold the commit", self.problems("linux", commit="unknown")[0])
        self.assertIn("-dirty", self.problems("windows", dirty=True)[0])

    def test_the_file_properties_of_the_exe_must_say_the_version(self):
        found = self.problems("windows", exe_version="0.0.9")
        self.assertEqual(len(found), 2, found)
        self.assertIn("ProductVersion of the file properties is '0.0.9'", found[0])

    def test_the_info_plist_must_say_the_version(self):
        self.assertIn("CFBundleShortVersionString is '0.0.9'", self.problems("macos", plist_version="0.0.9")[0])

    def test_the_command_line_must_say_the_version_and_write_it_in_the_step_file(self):
        if os.name != "posix":
            self.skipTest("the command line of the test is a shell script")
        for system in ("linux", "macos"):
            with self.subTest(system=system):
                self.assertEqual(self.problems(system, run=True), [])
                found = self.problems(system, run=True, cli_version="0.0.9")
                self.assertEqual(len(found), 2, found)
                self.assertIn("says 'solidify 0.0.9', not 'solidify %s'" % VERSION, found[0])

    def test_the_script_judges_archives_and_exits_with_the_result(self):
        script = str(ROOT / "scripts" / "release_check.py")
        good = make_package(self.folder, "linux")
        bad = make_package(self.folder, "windows", readme_version="0.0.9")
        done = subprocess.run(
            [sys.executable, script, "package", "--commit", COMMIT, str(good)],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, universal_newlines=True,
        )
        self.assertEqual(done.returncode, 0, done.stderr)
        done = subprocess.run(
            [sys.executable, script, "package", "--commit", COMMIT, str(good), str(bad)],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, universal_newlines=True,
        )
        self.assertEqual(done.returncode, 1)
        self.assertIn("README.txt does not say", done.stderr)


if __name__ == "__main__":
    unittest.main()
