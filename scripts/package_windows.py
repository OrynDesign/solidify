#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Builds Solidify for Windows and packs it:

    solidify-<version>-windows-x86_64.zip, with its .sha256
      solidify-<version>-windows-x86_64/
        solidify-gui.exe    the window
        solidify.exe        the command line
        README.txt  LICENSE  NOTICE  THIRD-PARTY-NOTICES.txt

Usage (Python 3.6 or later, standard library only; cargo on the PATH to build):

    python scripts/package_windows.py [--out DIR] [--no-build]
    python scripts/package_windows.py --check-only EXE...      only the checks, on files

The programs are built with `cargo build --release --locked`, with the folders of this machine
(the sources, the cargo home, the home of the user) mapped to `.`, `~/.cargo` and `~`, and are
refused when they still hold the first two or when they need the Visual C++ runtime
(`vcruntime140.dll`, `msvcp140.dll`): `.cargo/config.toml` links the C runtime in, so that the
programs run on a PC without the Redistributable, and this is the proof that it did. (A RUSTFLAGS
in the environment replaces the flags of that file, and the check then fails.)
THIRD-PARTY-NOTICES.txt is written from the licence files of the crates, so `cargo fetch` runs
first (the first time that needs the network). Nothing is published: the zip goes to --out
(default dist/windows, which git ignores), where the folder it was made from stays too.

The package is not signed (the project has no code-signing certificate): the README.txt in the
zip says how to open a program that Windows SmartScreen stops.
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import time
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TRIPLE = "x86_64-pc-windows-msvc"
PROGRAMS = ("solidify-gui.exe", "solidify.exe")
# The runtime of Visual C++ that a program imports when the C runtime is not linked in.
DYNAMIC_CRT = (b"vcruntime140", b"msvcp140")

README = """\
Solidify {version} for Windows (64-bit, Windows 10 or later)

  solidify-gui.exe   the window: drop a model (STL, 3MF, OBJ or PLY) on it, press Convert
  solidify.exe       the command line (solidify.exe --help)

Nothing has to be installed: unzip the folder anywhere and start solidify-gui.exe. The
Visual C++ Redistributable is not needed. The window needs OpenGL 3.3 for the 3D preview (any
graphics driver of the last years; not a remote desktop or a virtual machine without 3D, where
the window says so); solidify.exe needs none of it. The settings are in
%APPDATA%\\Solidify\\settings.txt.

FIRST START. Solidify is free software and its programs are not signed with a certificate (the
project has none), so when you start a program that came from the internet Windows SmartScreen
may say "Windows protected your PC". That is expected. To go on, click "More info", then "Run
anyway".

Windows asks it again for each program of the folder. To avoid that, before you unzip: right-click
the .zip file, choose Properties, tick "Unblock" at the bottom of the General tab and press OK.
Or, in PowerShell, from inside the unzipped folder:  Get-ChildItem -Recurse | Unblock-File

On Windows 11 with Smart App Control turned on, Windows may refuse an unsigned program without
offering "Run anyway": Smart App Control can be switched off in Windows Security > App & browser
control > Smart App Control settings (do that only if you accept to run unsigned programs).

Solidify is free software: you can redistribute it and modify it under the terms of the
GNU General Public License, version 3 or (at your option) any later version. It comes
WITHOUT ANY WARRANTY. See LICENSE and NOTICE; THIRD-PARTY-NOTICES.txt has the licences of
the code and the fonts of other people that are inside the program.

Copyright (c) 2026 Edoardo Guerra. The source code of this version is at
{repository}
"""


def die(message):
    sys.exit("package_windows: " + message)


def manifest(key):
    """A `key = "value"` of the workspace manifest (the first one, as the other scripts read it)."""
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    match = re.search(r'^%s = "([^"]+)"' % key, text, re.MULTILINE)
    if not match:
        die("cannot read %s from Cargo.toml" % key)
    return match.group(1)


def machine_folders():
    """(home of the user, cargo home) of this machine."""
    home = os.path.expanduser("~")
    return home, os.environ.get("CARGO_HOME") or os.path.join(home, ".cargo")


def check_program(path, folders):
    """What is wrong with one program of the package, as a list of sentences."""
    try:
        data = Path(path).read_bytes()
    except OSError as error:
        return ["%s: cannot be read (%s)" % (path, error)]
    if data[:2] != b"MZ":
        return ["%s: not a program (not a Windows executable)" % path]
    problems = []
    low = data.lower()  # file names of the import table and the folders of a build come in any case
    for name in DYNAMIC_CRT:
        if name in low:
            problems.append(
                "%s: needs %s.dll, so the C runtime is not linked in (.cargo/config.toml; "
                "a RUSTFLAGS in the environment replaces it)" % (path, name.decode("ascii"))
            )
    for folder in folders:
        if any(form.lower().encode("utf-8") in low for form in (folder, folder.replace("\\", "/"))):
            problems.append(
                "%s: holds the folder %s of the machine that built it: build with this script, "
                "without --no-build" % (path, folder)
            )
    return problems


def build():
    if sys.platform != "win32":
        die("run this on Windows (x86_64), or use --no-build on programs that were built there")
    home, cargo_home = machine_folders()
    # The last mapping that matches wins, so the narrowest comes last.
    flags = [
        "--remap-path-prefix=%s=~" % home,
        "--remap-path-prefix=%s=~/.cargo" % cargo_home,
        "--remap-path-prefix=%s=." % ROOT,
    ]
    # `--config` adds these to the rustflags of .cargo/config.toml (the static C runtime); RUSTFLAGS
    # or CARGO_ENCODED_RUSTFLAGS would replace them, and the folders (and the runtime) are checked below.
    config = "target.%s.rustflags=[%s]" % (TRIPLE, ", ".join(json.dumps(flag) for flag in flags))
    command = [os.environ.get("CARGO", "cargo"), "build", "--release", "--locked"]
    command += ["-p", "solidify-cli", "-p", "solidify-gui", "--config", config]
    if subprocess.call(command, cwd=str(ROOT)) != 0:
        die("the build failed (see above)")


def write_notices(destination):
    if subprocess.call([os.environ.get("CARGO", "cargo"), "fetch", "--locked"], cwd=str(ROOT)) != 0:
        die("cargo fetch failed (see above): the licence files of the crates are needed")
    script = str(ROOT / "scripts" / "make_third_party_notices.py")
    if subprocess.call([sys.executable, script, "--out", str(destination)]) != 0:
        die("cannot write THIRD-PARTY-NOTICES.txt (see above); the programs are built, so --no-build tries again")


def commit_time():
    """The time of the files in the zip: SOURCE_DATE_EPOCH, else the last commit, else now."""
    if os.environ.get("SOURCE_DATE_EPOCH"):
        return int(os.environ["SOURCE_DATE_EPOCH"])
    done = subprocess.Popen(
        ["git", "log", "-1", "--format=%ct"], cwd=str(ROOT), stdout=subprocess.PIPE, stderr=subprocess.PIPE
    )
    try:
        text = done.communicate()[0].decode("ascii").strip()
    except UnicodeDecodeError:
        text = ""
    return int(text) if done.returncode == 0 and text.isdigit() else int(time.time())


def make_zip(stage, archive, epoch):
    """The zip, with the folder of the package at its top, the files in name order and one time for
    all of them, so that the same files give the same bytes."""
    date_time = time.gmtime(max(epoch, 315532800))[:6]  # a zip holds no date before 1980
    with zipfile.ZipFile(str(archive), "w", zipfile.ZIP_DEFLATED) as z:
        for path in sorted(p for p in stage.rglob("*") if p.is_file()):
            info = zipfile.ZipInfo("%s/%s" % (stage.name, path.relative_to(stage).as_posix()), date_time)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.create_system = 3  # the same on every host
            info.external_attr = (0o755 if path.suffix == ".exe" else 0o644) << 16
            z.writestr(info, path.read_bytes())


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--out", default=str(ROOT / "dist" / "windows"), help="where the zip goes")
    parser.add_argument("--no-build", action="store_true", help="pack the programs that cargo built")
    parser.add_argument("--check-only", nargs="+", metavar="EXE", help="only the checks, on these files")
    args = parser.parse_args(argv)

    folders = [str(ROOT), machine_folders()[1]]
    if args.check_only:
        problems = [p for exe in args.check_only for p in check_program(exe, folders)]
        print("\n".join(problems) if problems else "the programs are well formed")
        return 1 if problems else 0

    version, repository = manifest("version"), manifest("repository")
    name = "solidify-%s-windows-x86_64" % version
    out = Path(args.out)
    stage, archive = out / name, out / (name + ".zip")
    for path in (stage, archive):
        if path.exists():
            die("%s exists already: remove it first" % path)
    if not args.no_build:
        build()
    target = Path(os.environ.get("CARGO_TARGET_DIR") or ROOT / "target") / "release"
    programs = [target / program for program in PROGRAMS]
    print("Checking the programs:")
    problems = [p for program in programs for p in check_program(program, folders)]
    if problems:
        die("\n".join(problems))

    # A run that stops half way takes away what it made, so that the next try is not refused for it.
    finished = False
    try:
        out.mkdir(parents=True, exist_ok=True)
        stage.mkdir()
        for program in programs:
            shutil.copyfile(str(program), str(stage / program.name))
        for text in ("LICENSE", "NOTICE"):
            shutil.copyfile(str(ROOT / text), str(stage / text))
        write_notices(stage / "THIRD-PARTY-NOTICES.txt")
        readme = README.format(version=version, repository=repository)
        (stage / "README.txt").write_bytes(readme.replace("\n", "\r\n").encode("utf-8"))
        make_zip(stage, archive, commit_time())
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        (out / (archive.name + ".sha256")).write_bytes(("%s  %s\n" % (digest, archive.name)).encode("ascii"))
        finished = True
    finally:
        if not finished:
            shutil.rmtree(str(stage), ignore_errors=True)
            if archive.exists():
                archive.unlink()
    print("Wrote %s\n%s  %s" % (archive, digest, archive.name))
    return 0


if __name__ == "__main__":
    sys.exit(main())
