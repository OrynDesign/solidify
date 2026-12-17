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
import json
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


class ReleaseInfo(unittest.TestCase):
    def info(self, version, notes=None, github=None):
        """The lines for the release of `version`, with `notes` as the text of its notes (None: no file) and `github` as the
        files of the .github folder, {name: text} (None: it is not looked at)."""
        with tempfile.TemporaryDirectory() as tmp:
            tmp, folder = Path(tmp), None
            if notes is not None:
                (tmp / (version + ".md")).write_text(notes, encoding="utf-8")
            if github is not None:
                folder = tmp / ".github"
                folder.mkdir()
                for name, text in github.items():
                    (folder / name).parent.mkdir(parents=True, exist_ok=True)
                    (folder / name).write_text(text, encoding="utf-8")
            return release_check.release_info(version, tmp, folder)

    def warned(self, version, notes, actions=False, github=None):
        """The lines for `version` and what was said on stderr, as inside GitHub Actions (`actions`) or on a computer."""
        said = io.StringIO()
        with mock.patch.dict(os.environ, {"GITHUB_ACTIONS": "true" if actions else ""}), contextlib.redirect_stderr(said):
            return self.info(version, notes, github), said.getvalue()

    def test_a_version_without_a_suffix_is_a_release_and_its_tag_is_v_and_the_version(self):
        self.assertEqual(
            self.info("0.1.0", notes="notes"),
            ["version=0.1.0", "tag=v0.1.0", "prerelease=false", "notes=doc/releases/0.1.0.md"],
        )

    def test_a_suffix_makes_a_prerelease_with_the_notes_of_that_version(self):
        self.assertEqual(
            self.info("0.2.0-rc1", notes="notes"),
            ["version=0.2.0-rc1", "tag=v0.2.0-rc1", "prerelease=true", "notes=doc/releases/0.2.0-rc1.md"],
        )

    def test_a_version_that_is_not_major_minor_patch_with_a_suffix_is_refused(self):
        for version in ("0.1", "v0.1.0", "0.1.0-", "0.1.0 rc1", "0.1.0/../x", "0.1.0-rc1+build", ""):
            with self.subTest(version=version), self.assertRaises(SystemExit):
                self.info(version)

    def test_a_release_is_refused_while_the_notes_have_placeholders(self):
        with self.assertRaises(SystemExit) as refused:
            self.warned("0.1.0", "# 0.1.0\n[[TODO]]\ntext\nmore [[X]] and [[Y]]\n")
        self.assertIn("line(s) 2, 4", str(refused.exception))

    def test_a_prerelease_only_warns_and_notes_without_placeholders_say_nothing(self):
        lines, said = self.warned("0.2.0-rc1", "[[TODO]]\n")
        self.assertEqual(lines[3], "notes=doc/releases/0.2.0-rc1.md")  # the draft keeps its text
        self.assertIn("line(s) 1", said)
        done = self.warned("0.1.0", "[a link](x) and [b] [c]\n")
        self.assertEqual(done[1], "")

    def test_a_release_is_refused_without_the_notes(self):
        with self.assertRaises(SystemExit) as refused:
            self.warned("0.1.0", None)
        self.assertIn("doc/releases/0.1.0.md does not exist", str(refused.exception))

    def test_a_prerelease_without_the_notes_only_warns(self):
        lines, said = self.warned("0.2.0-rc1", None)
        self.assertEqual(lines[3], "notes=")
        self.assertIn("does not exist", said)

    def test_the_warning_is_an_annotation_inside_github_actions(self):
        self.assertTrue(self.warned("0.2.0-rc1", "[[X]]\n", actions=True)[1].startswith("::warning::"))
        self.assertTrue(self.warned("0.2.0-rc1", "[[X]]\n")[1].startswith("warning: "))

    def test_a_release_is_refused_while_the_temporary_ci_log_code_is_in_the_repository(self):
        marked = {"workflows/ci.yml": "name: ci\n# %s\n" % release_check.TEMP_MARK}
        for github, named in (({"ci-log.sh": "#!/bin/bash\n"}, ".github/ci-log.sh"), (marked, ".github/workflows/ci.yml")):
            with self.subTest(named=named):
                with self.assertRaises(SystemExit) as refused:
                    self.warned("0.1.0", "notes", github=github)
                self.assertIn(named, str(refused.exception))
        clean = {"workflows/ci.yml": "name: ci\n", "ISSUE_TEMPLATE/bug.md": "text\n"}
        self.assertEqual(self.warned("0.1.0", "notes", github=clean)[0][2], "prerelease=false")

    def test_a_prerelease_does_not_look_at_the_temporary_code(self):
        github = {"ci-log.sh": "text\n", "workflows/ci.yml": "# %s\n" % release_check.TEMP_MARK}
        lines = ["version=0.2.0-rc1", "tag=v0.2.0-rc1", "prerelease=true", "notes=doc/releases/0.2.0-rc1.md"]
        self.assertEqual(self.warned("0.2.0-rc1", "notes", github=github), (lines, ""))


def git(*args):
    subprocess.run(["git"] + list(args), check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


class ReleaseCommand(unittest.TestCase):
    """`release_check.py release` as the workflows run it: in a clone of a scratch repository (its `origin`, where the tags
    are) with a stand-in for `gh` that prints what the test says GitHub holds."""

    def setUp(self):
        if os.name != "posix":
            self.skipTest("the stand-in for gh is a shell script")
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        tmp = Path(self._tmp.name)
        self.origin, self.root, self.bin = tmp / "origin.git", tmp / "work", tmp / "bin"
        git("init", "-q", "--bare", str(self.origin))
        git("init", "-q", str(self.root))
        git("-C", str(self.root), "remote", "add", "origin", str(self.origin))
        (self.root / "scripts").mkdir()
        shutil.copy(str(ROOT / "scripts" / "release_check.py"), str(self.root / "scripts"))
        (self.root / "doc" / "releases").mkdir(parents=True)
        self.version("0.1.0", "ready\n")
        self.bin.mkdir()
        gh = self.bin / "gh"
        gh.write_text('#!/bin/sh\nprintf \'%s\' "$FAKE_GH_JSON"\n[ "${FAKE_GH_STATUS:-0}" = 0 ] || { echo "gh: not logged in" >&2; exit 1; }\n')
        gh.chmod(0o755)

    def version(self, version, notes=None):
        """The version of the workspace, and its notes (None: no file)."""
        (self.root / "Cargo.toml").write_text('[workspace.package]\nversion = "%s"\n' % version, encoding="utf-8")
        if notes is not None:
            (self.root / "doc" / "releases" / (version + ".md")).write_text(notes, encoding="utf-8")

    def tag(self, name):
        """A tag `name` on origin."""
        blob = subprocess.check_output(["git", "-C", str(self.origin), "hash-object", "-w", "--stdin"], input=b"x").decode().strip()
        git("-C", str(self.origin), "update-ref", "refs/tags/" + name, blob)

    def run_release(self, *args, releases=(), gh_fails=False, actions=False):
        env = dict(
            os.environ,
            PATH=str(self.bin) + os.pathsep + os.environ["PATH"],
            FAKE_GH_JSON=json.dumps([{"tagName": t, "isDraft": draft} for t, draft in releases]),
            FAKE_GH_STATUS="1" if gh_fails else "0",
            GITHUB_ACTIONS="true" if actions else "",
        )
        return subprocess.run(
            [sys.executable, str(self.root / "scripts" / "release_check.py"), "release"] + list(args),
            cwd=str(self.root), env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, universal_newlines=True,
        )

    NEW = "new=true\nversion=0.1.0\ntag=v0.1.0\nprerelease=false\nnotes=doc/releases/0.1.0.md\n"
    NOTHING = "new=false\nversion=0.1.0\ntag=v0.1.0\n"

    def test_a_version_that_has_nothing_on_github_is_a_new_release(self):
        done = self.run_release()
        self.assertEqual((done.returncode, done.stdout, done.stderr), (0, self.NEW, ""))

    def test_the_tags_and_releases_of_other_versions_do_not_count(self):
        self.tag("v0.0.9")
        done = self.run_release(releases=[("v0.0.9", False), ("v0.1.1", True)])
        self.assertEqual((done.returncode, done.stdout), (0, self.NEW))

    def nothing_to_release(self, what, **found):
        done = self.run_release(**found)
        self.assertEqual((done.returncode, done.stdout), (0, self.NOTHING))
        self.assertIn("v0.1.0 has %s already" % what, done.stderr)

    def test_a_tag_of_the_version_means_there_is_nothing_to_release(self):
        self.tag("v0.1.0")
        self.nothing_to_release("a tag")

    def test_a_release_of_the_version_means_there_is_nothing_to_release(self):
        self.nothing_to_release("a release", releases=[("v0.1.0", False)])

    def test_a_draft_of_the_version_means_there_is_nothing_to_release(self):
        self.nothing_to_release("a draft release", releases=[("v0.1.0", True)])

    def test_a_tag_and_a_draft_are_both_said_and_the_notice_is_an_annotation_inside_github_actions(self):
        self.tag("v0.1.0")
        done = self.run_release(releases=[("v0.1.0", True)], actions=True)
        self.assertEqual(done.stdout, self.NOTHING)
        self.assertTrue(done.stderr.startswith("::notice::v0.1.0 has a tag and a draft release already"), done.stderr)

    def test_a_version_that_is_released_is_not_judged_by_its_notes(self):
        self.version("0.1.0", "[[TODO]]\n")
        self.assertEqual(self.run_release(releases=[("v0.1.0", False)]).stdout, self.NOTHING)

    def test_a_new_release_with_a_placeholder_in_its_notes_fails_and_prints_nothing_for_github_output(self):
        self.version("0.1.0", "[[TODO]]\n")
        done = self.run_release()
        self.assertEqual((done.returncode, done.stdout), (1, ""))
        self.assertIn("line(s) 1", done.stderr)

    def test_a_new_release_without_notes_fails_and_a_prerelease_only_warns(self):
        (self.root / "doc" / "releases" / "0.1.0.md").unlink()
        done = self.run_release()
        self.assertEqual((done.returncode, done.stdout), (1, ""))
        self.assertIn("doc/releases/0.1.0.md does not exist", done.stderr)
        self.version("0.2.0-rc1")
        done = self.run_release()
        self.assertEqual(done.returncode, 0)
        self.assertEqual(done.stdout, "new=true\nversion=0.2.0-rc1\ntag=v0.2.0-rc1\nprerelease=true\nnotes=\n")
        self.assertIn("does not exist", done.stderr)

    def test_the_temporary_code_stops_a_release_and_not_a_prerelease(self):
        (self.root / ".github").mkdir()
        (self.root / ".github" / "ci-log.sh").write_text("#!/bin/bash\n", encoding="utf-8")
        done = self.run_release()
        self.assertEqual((done.returncode, done.stdout), (1, ""))
        self.assertIn("ci-log.sh", done.stderr)
        self.version("0.2.0-rc1")
        self.assertEqual(self.run_release().returncode, 0)

    def test_require_new_fails_when_there_is_a_release_or_a_draft_and_passes_when_there_is_none(self):
        done = self.run_release("--require-new", releases=[("v0.1.0", True)])
        self.assertEqual((done.returncode, done.stdout), (1, ""))
        self.assertIn("v0.1.0 has a draft release already: nothing to make", done.stderr)
        done = self.run_release("--require-new")
        self.assertEqual((done.returncode, done.stdout), (0, self.NEW))

    def test_a_look_that_fails_is_never_taken_for_nothing_there(self):
        done = self.run_release(gh_fails=True)
        self.assertEqual((done.returncode, done.stdout), (1, ""))
        self.assertIn("`gh release list` failed", done.stderr)
        git("-C", str(self.root), "remote", "remove", "origin")
        done = self.run_release()
        self.assertEqual((done.returncode, done.stdout), (1, ""))
        self.assertIn("`git ls-remote --tags` failed", done.stderr)

    def test_the_line_of_the_workflow_fails_the_step_and_keeps_github_output_clean_when_the_release_is_not_ready(self):
        output = Path(self._tmp.name) / "github_output"
        line = 'python3 "%s" release | tee -a "%s"' % (self.root / "scripts" / "release_check.py", output)
        env = dict(os.environ, PATH=str(self.bin) + os.pathsep + os.environ["PATH"], FAKE_GH_JSON="[]")

        def step():
            return subprocess.run(
                ["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", line],
                cwd=str(self.root), env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, universal_newlines=True,
            )

        self.assertEqual(step().returncode, 0)
        self.assertEqual(output.read_text(encoding="utf-8"), self.NEW)
        self.version("0.1.0", "[[TODO]]\n")
        output.unlink()
        done = step()
        self.assertNotEqual(done.returncode, 0)
        self.assertFalse(output.exists() and output.read_text(encoding="utf-8"))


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


class NoModels(unittest.TestCase):
    """`no-models` looks at the files that git tracks, whatever the case of their extension."""

    def repository(self, names):
        folder = Path(tempfile.mkdtemp(prefix="no-models-test-"))
        self.addCleanup(shutil.rmtree, str(folder), True)
        subprocess.run(["git", "init", "-q", str(folder)], check=True)
        for name in names:
            (folder / name).parent.mkdir(parents=True, exist_ok=True)
            (folder / name).write_bytes(b"x")
        subprocess.run(["git", "add", "-A"], cwd=str(folder), check=True)
        return folder

    def test_a_repository_without_models_passes(self):
        folder = self.repository(["README.md", "scripts/make.py", "docs/model.txt", "stl", "a.stl.txt"])
        self.assertEqual(release_check.model_files(folder), [])

    def test_every_extension_of_a_model_is_found_in_any_case(self):
        names = ["a.stl", "b.STEP", "c.stp", "d.3MF", "x/y.Obj", "z.ply", "e.iges", "f.IGS"]
        self.assertEqual(release_check.model_files(self.repository(names + ["keep.md"])), sorted(names))

    def test_a_model_that_git_does_not_track_is_not_a_problem(self):
        folder = self.repository(["README.md"])
        (folder / "local.stl").write_bytes(b"x")  # not added: a user's file in the working folder
        self.assertEqual(release_check.model_files(folder), [])

    def test_the_command_fails_and_names_the_file(self):
        with mock.patch.object(release_check, "model_files", return_value=["a/b.stl"]), contextlib.redirect_stderr(io.StringIO()) as said:
            with contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(release_check.main(["no-models"]), 1)
        self.assertIn("a/b.stl is a model file", said.getvalue())
        with mock.patch.object(release_check, "model_files", return_value=[]), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(release_check.main(["no-models"]), 0)


if __name__ == "__main__":
    unittest.main()
