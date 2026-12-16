#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of scripts/package-macos.sh that run on any system with bash (standard library only).

    python -m unittest discover -s scripts        (from the repository root)
    python scripts/test_package_macos.py

The script needs a Mac: `lipo`, `otool`, `codesign`, `ditto` and `shasum` of Apple. Here they
are replaced by stand-ins that print what the real ones print (the layout of `otool -L` for a
program that holds two architectures is the reason for this file), so the script runs from
its first line to its last. What this cannot say: that the real tools accept the arguments
(the signature, the zip and the deployment target need a Mac to be judged) and that the
shell is the bash 3.2 and the BSD tools of macOS.
"""

import os
import re
import stat
import subprocess
import tempfile
import unittest
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "package-macos.sh"
TARGETS = ("aarch64-apple-darwin", "x86_64-apple-darwin")

# Stand-ins for the tools of the Mac. A program that `lipo -create` joined starts with FAT.
STUBS = {
    "uname": 'echo Darwin\n',
    # `cargo metadata` (which scripts/make_third_party_notices.py runs) answers a project with no
    # crates, or fails when STAND_IN_NO_METADATA is set.
    "cargo": """\
echo "cargo stand-in: $*" >&2
if [ "$1" = metadata ]; then
  [ -z "$STAND_IN_NO_METADATA" ] || exit 1
  echo '{"packages": [], "workspace_members": [], "resolve": {"nodes": []}}'
fi
""",
    "codesign": 'echo "codesign stand-in: $*" >&2\n',
    # `shasum -a 256 FILE` (no sha256sum: a Mac has not got it).
    "shasum": '"$STAND_IN_PYTHON" -c \'import hashlib, sys; print(hashlib.sha256(open(sys.argv[1], "rb").read()).hexdigest() + "  " + sys.argv[1])\' "$3"\n',
    "lipo": """\
case "$1" in
  -create) shift; [ "$1" = -output ] || exit 1; out=$2; shift 2
           { echo FAT; for f in "$@"; do echo "slice $f"; done; } > "$out"; chmod +x "$out" ;;
  -archs) if head -n 1 "$2" | grep -q '^FAT'; then echo "x86_64 arm64"; else echo arm64; fi ;;
  *) echo "lipo stand-in: $*" >&2; exit 1 ;;
esac
""",
    # What the real otool prints: a program with one architecture has a header line
    # "file:" and then one line per library; a program with several has a header line
    # "file (architecture arm64):" before the libraries of each of them.
    "otool": """\
f=${!#}
fat=no; head -n 1 "$f" | grep -q '^FAT' && fat=yes
libraries() {
  printf '\\t/usr/lib/libSystem.B.dylib (compatibility version 1.0.0, current version 1336.0.0)\\n'
  printf '\\t/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit (compatibility version 45.0.0, current version 2487.0.0)\\n'
  [ -z "$STAND_IN_EXTRA_LIBRARY" ] || printf '\\t%s (compatibility version 1.0.0, current version 1.0.0)\\n' "$STAND_IN_EXTRA_LIBRARY"
}
case "$1" in
  -L) if [ $fat = yes ]; then
        for arch in x86_64 arm64; do echo "$f (architecture $arch):"; libraries; done
      else
        echo "$f:"; libraries
      fi ;;
  -l) n=1; [ $fat = yes ] && n=2
      for i in $(seq $n); do
        printf 'Load command 9\\n      cmd LC_BUILD_VERSION\\n  cmdsize 32\\n platform 1\\n    minos %s\\n      sdk 14.2\\n' "${STAND_IN_MINOS:-11.0}"
      done ;;
esac
""",
    "ditto": """\
src=${@: -2:1}; dest=${@: -1}
cd "$(dirname "$src")" && "$STAND_IN_PYTHON" -c '
import os, sys, zipfile
with zipfile.ZipFile(sys.argv[2], "w") as z:
    for root, _, files in os.walk(os.path.basename(sys.argv[1])):
        for name in files:
            z.write(os.path.join(root, name))
' "$src" "$dest"
""",
}


def has_bash():
    try:
        return subprocess.call(["bash", "-c", "true"]) == 0
    except OSError:
        return False


@unittest.skipUnless(os.name == "posix" and has_bash(), "needs bash")
class PackageScript(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.work = Path(self._tmp.name)
        stubs = self.work / "stubs"
        stubs.mkdir()
        for name, body in STUBS.items():
            path = stubs / name
            path.write_text("#!/bin/bash\n" + body, encoding="utf-8")
            path.chmod(path.stat().st_mode | stat.S_IXUSR)
        # The programs that `cargo build --release --target ...` would have made.
        self.target_dir = self.work / "target"
        for target in TARGETS:
            release = self.target_dir / target / "release"
            release.mkdir(parents=True)
            for program in ("solidify", "solidify-gui"):
                (release / program).write_text(f"#!/bin/sh\necho {program} {target}\n", encoding="utf-8")
                (release / program).chmod(0o755)

    def package(self, arch, extra_library="", no_metadata="", minos=""):
        env = dict(os.environ)
        env["PATH"] = f"{self.work / 'stubs'}{os.pathsep}{env['PATH']}"
        env["CARGO_TARGET_DIR"] = str(self.target_dir)
        env["STAND_IN_PYTHON"] = os.environ.get("PYTHON", "python3")
        env["STAND_IN_EXTRA_LIBRARY"] = extra_library
        env["STAND_IN_NO_METADATA"] = no_metadata
        env["STAND_IN_MINOS"] = minos
        out = self.work / f"out-{arch}"
        done = subprocess.run(
            ["bash", str(SCRIPT), "--no-build", "--arch", arch, "--out", str(out)],
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            universal_newlines=True,
        )
        return done, out

    def version(self):
        text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
        return re.search(r'^version = "([^"]+)"', text, re.MULTILINE).group(1)

    def assert_package_made(self, arch, done, out):
        self.assertEqual(done.returncode, 0, done.stdout)
        name = f"solidify-{self.version()}-macos-{arch}"
        archive = out / f"{name}.zip"
        self.assertTrue(archive.is_file(), done.stdout)
        self.assertTrue((out / f"{name}.zip.sha256").is_file(), done.stdout)
        with zipfile.ZipFile(archive) as z:
            names = set(z.namelist())
        for part in (
            "Solidify.app/Contents/Info.plist",
            "Solidify.app/Contents/MacOS/Solidify",
            "Solidify.app/Contents/Resources/solidify.icns",
            "bin/solidify",
            "LICENSE",
            "NOTICE",
            "THIRD-PARTY-NOTICES.txt",
            "README.txt",
        ):
            self.assertIn(f"{name}/{part}", names)

    def test_the_readme_gives_the_licence_and_says_where_the_source_is(self):
        done, out = self.package("arm64")
        self.assertEqual(done.returncode, 0, done.stdout)
        repository = re.search(
            r'^repository = "([^"]+)"', (ROOT / "Cargo.toml").read_text(encoding="utf-8"), re.MULTILINE
        ).group(1)
        with zipfile.ZipFile(out / f"solidify-{self.version()}-macos-arm64.zip") as z:
            readme = z.read(f"solidify-{self.version()}-macos-arm64/README.txt").decode("utf-8")
        self.assertIn("GNU General Public License", readme)
        self.assertIn("WITHOUT ANY WARRANTY", readme)
        self.assertIn(repository, readme)
        self.assertNotIn("Apache", readme)
        self.assertIn("THIRD-PARTY-NOTICES.txt", readme)

    def test_the_third_party_notices_are_in_the_zip_and_hold_the_licences_of_the_fonts(self):
        done, out = self.package("arm64")
        self.assertEqual(done.returncode, 0, done.stdout)
        with zipfile.ZipFile(out / f"solidify-{self.version()}-macos-arm64.zip") as z:
            notices = z.read(f"solidify-{self.version()}-macos-arm64/THIRD-PARTY-NOTICES.txt").decode("utf-8")
        self.assertTrue(notices.startswith("THIRD-PARTY NOTICES OF Solidify"), notices[:80])
        self.assertIn("SIL OPEN FONT LICENSE", notices.upper())

    def test_no_package_is_made_when_the_notices_cannot_be_written(self):
        # A package without the licence texts that its binaries need is not one to hand out;
        # and the next try is not refused for the folder of this one.
        done, out = self.package("arm64", no_metadata="1")
        self.assertNotEqual(done.returncode, 0, done.stdout)
        self.assertIn("THIRD-PARTY-NOTICES.txt", done.stdout)
        self.assertFalse(list(out.glob("*.zip")), "a package was made without the notices")
        self.assertEqual([p.name for p in out.glob("solidify-*")], [])

    def test_the_help_is_the_comment_at_the_top_of_the_script(self):
        done = subprocess.run(
            ["bash", str(SCRIPT), "--help"],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            universal_newlines=True,
        )
        self.assertEqual(done.returncode, 0, done.stdout)
        lines = done.stdout.splitlines()
        self.assertEqual(lines[0], "Builds Solidify for macOS and packs it:")
        self.assertIn("Usage:", lines)
        self.assertTrue(lines[-1].startswith("for --notarize"), lines[-1])
        self.assertFalse([line for line in lines if line.startswith("#")], "a comment mark was left")

    def test_a_package_for_one_architecture_is_made(self):
        done, out = self.package("arm64")
        self.assert_package_made("arm64", done, out)
        self.assertIn("solidify-gui: arm64", done.stdout)

    def test_the_universal_package_is_made_from_the_two_programs(self):
        # The default of the script, and what a user is meant to download. `otool -L`
        # prints a header line for each architecture of a universal program: it is not a
        # library, and the check of the libraries must not take it for one.
        done, out = self.package("universal")
        self.assert_package_made("universal", done, out)
        self.assertIn("solidify-gui: x86_64 arm64", done.stdout)
        self.assertNotIn("only the system's libraries", done.stdout)

    def test_a_library_that_is_not_the_systems_is_still_refused(self):
        # The check must keep what it is for, in a program of one architecture and in
        # a universal one.
        for arch in ("arm64", "universal"):
            with self.subTest(arch=arch):
                done, out = self.package(arch, extra_library="/opt/homebrew/lib/libglfw.3.dylib")
                self.assertNotEqual(done.returncode, 0, done.stdout)
                self.assertIn(
                    "links to /opt/homebrew/lib/libglfw.3.dylib: only the system's libraries are allowed",
                    done.stdout,
                )
                self.assertFalse(list(out.glob("*.zip")), "a package was made of a program that links to a Homebrew library")

    def test_a_slice_built_for_another_macos_than_the_asked_one_is_refused(self):
        # Both architectures must say 11.0 (the variable of the script), or the file would run on
        # fewer Macs than Info.plist promises (the Intel default of rustc is 10.12).
        for arch in ("arm64", "universal"):
            with self.subTest(arch=arch):
                done, out = self.package(arch, minos="10.12")
                self.assertNotEqual(done.returncode, 0, done.stdout)
                self.assertIn("built for macOS 10.12, not 11.0", done.stdout)
                self.assertFalse(list(out.glob("*.zip")), "a package was made of a program built for another macOS")

    def test_a_run_that_fails_leaves_nothing_in_the_way_of_the_next_one(self):
        # The first run on a real Mac is the one most likely to stop half way (a tool that
        # is missing, a library that is not the system's). The folder it was making must not
        # make the next try refuse to start.
        done, out = self.package("arm64", extra_library="/opt/homebrew/lib/libglfw.3.dylib")
        self.assertNotEqual(done.returncode, 0, done.stdout)
        self.assertEqual([p.name for p in out.glob("solidify-*")], [], "the folder of a failed run was left")
        done, out = self.package("arm64")
        self.assert_package_made("arm64", done, out)

    def test_a_finished_package_is_never_replaced_or_removed_by_a_later_run(self):
        done, out = self.package("arm64")
        self.assert_package_made("arm64", done, out)
        before = sorted(str(p.relative_to(out)) for p in out.rglob("*"))
        again, _ = self.package("arm64")
        self.assertNotEqual(again.returncode, 0, again.stdout)
        self.assertIn("exists already", again.stdout)
        self.assertEqual(sorted(str(p.relative_to(out)) for p in out.rglob("*")), before)


if __name__ == "__main__":
    unittest.main()
