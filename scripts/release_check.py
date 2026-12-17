#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""The checks of a release, for the workflows .github/workflows/ci.yml and release.yml and for a person.

    python3 scripts/release_check.py release [--require-new]
    python3 scripts/release_check.py package [--run] [--commit HASH] ARCHIVE...
    python3 scripts/release_check.py no-models

`no-models`: fails when a file of the repository (`git ls-files`) has the extension of a model (stl, step, stp, 3mf, obj,
ply, iges, igs, in any case): the repository holds no model of anybody, a database of models is a folder of the user.

`release`: what a merge into main does with the version of the workspace (Cargo.toml). Its release is
the tag `v<version>`. When that tag, a release or a draft release is on GitHub already (`git ls-remote`
and `gh release list` say) there is nothing to release and it prints `new=false` (`--require-new`
exits with status 1 instead). Otherwise it prints `new=true`, `version=`, `tag=`, `prerelease=` (a
suffix, `0.2.0-rc1`, makes a pre-release) and `notes=` (doc/releases/<version>.md if it exists) for
$GITHUB_OUTPUT. A release (no suffix) is refused when its notes are missing or have a placeholder (`[[`
on a line) and when the temporary CI-log code is still in .github (its script, the marked blocks of the
workflows). For a pre-release the notes are a warning on stderr (stdout goes to $GITHUB_OUTPUT) and the
temporary code is not looked at. It needs `git` with an `origin` and `gh` logged in (GH_TOKEN and GH_REPO
on a runner); GitHub shows a draft only to a token that can write.

`package`: each ARCHIVE is a package of package_windows.py, package-linux.sh or package-macos.sh
(solidify-<version>-<windows|linux|macos>-<arch>.zip or .tar.gz, with its .sha256 beside it).
It checks that the hash is the one in the .sha256, that the archive is one folder with the files of
its system, and that everything says the version of the workspace: the README, the Info.plist
of the app, the version resource of the .exe, and the window, which must hold the commit it was
built from (HASH, default: HEAD) without `-dirty` (build.rs writes `unknown` when it cannot tell).
`--run` also starts the command line of the package (it must be one this machine can run):
`--version` and the conversion of a cube, whose STEP file must name the same version.

Python 3.6 or later, standard library only. Exit status 1 and one line per problem on stderr.
"""

import argparse
import hashlib
import json
import os
import plistlib
import re
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VERSION = re.compile(r"^(\d+\.\d+\.\d+)(?:-([0-9A-Za-z][0-9A-Za-z.-]*))?$")
NAME = re.compile(r"^solidify-(?P<version>.+?)-(?P<system>windows|linux|macos)-(?P<arch>[0-9a-z_]+)\.(?:zip|tar\.gz)$")
# The window and the command line of each system, in the folder of the package.
PROGRAMS = {
    "windows": ("solidify-gui.exe", "solidify.exe"),
    "linux": ("bin/solidify-gui", "bin/solidify"),
    "macos": ("Solidify.app/Contents/MacOS/Solidify", "bin/solidify"),
}
TEXTS = ("LICENSE", "NOTICE", "THIRD-PARTY-NOTICES.txt", "README.txt")
# The marker of the blocks of the temporary CI-log code, joined at run time: the delivery looks for the whole text
# in .github and scripts (compiled files too), and this file must not be found.
TEMP_MARK = "-".join(("TEMP ci", "logs"))
# A cube, as the facets of an ASCII STL (outward normals), for the conversion of `--run`.
CUBE = """solid cube
{}endsolid cube
"""
TRIANGLES = (
    "000 010 110", "000 110 100", "001 101 111", "001 111 011", "000 100 101", "000 101 001",
    "010 011 111", "010 111 110", "000 001 011", "000 011 010", "100 110 111", "100 111 101",
)


# The extensions of a file that holds a model (a mesh or a CAD file), in lower case.
MODEL_EXTENSIONS = (".stl", ".step", ".stp", ".3mf", ".obj", ".ply", ".iges", ".igs")


def model_files(root):
    """The files tracked by git under `root` that have the extension of a model."""
    out = subprocess.run(["git", "ls-files", "-z"], cwd=str(root), stdout=subprocess.PIPE, check=True).stdout
    names = out.decode("utf-8", "surrogateescape").split("\0")
    return sorted(n for n in names if n and os.path.splitext(n)[1].lower() in MODEL_EXTENSIONS)


def workspace_version():
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    return re.search(r'^version = "([^"]+)"', text, re.MULTILINE).group(1)


def warn(text, kind="warning"):
    """A warning on stderr (stdout of `release` is for $GITHUB_OUTPUT), an annotation of the run inside GitHub Actions."""
    print(("::%s::" % kind if os.environ.get("GITHUB_ACTIONS") == "true" else kind + ": ") + text, file=sys.stderr)


def placeholder_lines(text):
    """The numbers of the lines that hold `[[`: a placeholder of the notes that nobody filled in."""
    return [number for number, line in enumerate(text.splitlines(), 1) if "[[" in line]


def temp_left(github):
    """What is left of the temporary CI-log code in the .github folder: its script and the workflows with its marker."""
    github = Path(github)
    left = [".github/ci-log.sh"] if (github / "ci-log.sh").is_file() else []
    workflows = github / "workflows"
    for path in sorted(workflows.iterdir()) if workflows.is_dir() else []:
        if path.suffix in (".yml", ".yaml") and TEMP_MARK in path.read_text(encoding="utf-8", errors="replace"):
            left.append(".github/workflows/" + path.name)
    return left


def release_info(version, notes_folder, github_folder=None):
    """The `key=value` lines for the release that `version` would make, or SystemExit when `version` is not
    <major>.<minor>.<patch> with an optional -<suffix>, or is a release (no suffix) that is not ready: no notes,
    placeholders in them, the temporary CI-log code still in `github_folder`. A suffix makes a pre-release: its notes
    are only a warning and the temporary code is not looked at."""
    match = VERSION.match(version)
    if not match:
        sys.exit("the version %r of Cargo.toml is not <major>.<minor>.<patch> or <major>.<minor>.<patch>-<suffix>" % version)
    suffix = match.group(2)
    notes = Path(notes_folder) / (version + ".md")
    name = "doc/releases/%s.md" % version
    problems = []
    if not notes.is_file():
        problems.append("%s does not exist (without it the draft gets the text that GitHub writes from the commits)" % name)
    else:
        todo = placeholder_lines(notes.read_text(encoding="utf-8", errors="replace"))
        if todo:
            problems.append("%s has placeholders ([[...]]) on line(s) %s" % (name, ", ".join(map(str, todo))))
    if suffix is None:
        left = temp_left(github_folder) if github_folder is not None else []
        if left:
            problems.append("the temporary CI-log code is still in the repository (%s)" % ", ".join(left))
        if problems:
            sys.exit("the release v%s is not ready:\n  %s" % (version, "\n  ".join(problems)))
    else:
        for problem in problems:
            warn(problem)
    return [
        "version=" + version,
        "tag=v" + version,
        "prerelease=" + ("true" if suffix else "false"),
        "notes=" + (name if notes.is_file() else ""),
    ]


def ask(command):
    """What a command prints, or SystemExit with what it said when it fails: a look that failed is never taken for
    'nothing there'."""
    try:
        done = subprocess.run(
            command, cwd=str(ROOT), stdout=subprocess.PIPE, stderr=subprocess.PIPE, universal_newlines=True
        )
    except OSError as error:
        sys.exit("cannot run %s: %s" % (command[0], error))
    if done.returncode != 0:
        sys.exit("`%s` failed: %s" % (" ".join(command[:3]), done.stderr.strip() or "status %d" % done.returncode))
    return done.stdout


def existing(tag):
    """What GitHub has for `tag` already, as words: a tag, a release, a draft release (an empty list: nothing). A draft
    has no tag until it is published, and GitHub shows it only to a token that can write."""
    found = []
    if ask(["git", "ls-remote", "--tags", "origin", "refs/tags/" + tag]).strip():
        found.append("a tag")
    for entry in json.loads(ask(["gh", "release", "list", "--limit", "1000", "--json", "tagName,isDraft"]) or "[]"):
        if entry["tagName"] == tag:
            found.append("a draft release" if entry["isDraft"] else "a release")
    return found


def release(version, require_new):
    """The lines of `release`: `new=false` when the version has been released or drafted already, else `new=true` and
    the lines of release_info (SystemExit when the release is not ready, or with `require_new` when it is not new)."""
    tag = "v" + version
    found = existing(tag)
    if found:
        said = "%s has %s already" % (tag, " and ".join(found))
        if require_new:
            sys.exit(said + ": nothing to make (to make a draft again, delete the old one in Releases)")
        warn(said + ", so there is nothing to release (a new release needs a new version in Cargo.toml)", "notice")
        return ["new=false", "version=" + version, "tag=" + tag]
    return ["new=true"] + release_info(version, ROOT / "doc" / "releases", ROOT / ".github")


def resource_string(data, key):
    """A string of the version resource of a Windows program (`ProductVersion`), or None.
    shortcut: finds the UTF-16 text in the file, not the resource in the tree of the executable;
    a program with two version resources would answer with the first."""
    match = re.search(re.escape(key.encode("utf-16-le")) + rb"\0\0(?:\0\0)?((?:[^\0]\0)+)\0\0", data)
    return match.group(1).decode("utf-16-le") if match else None


def unpack(archive, folder):
    if archive.name.endswith(".zip"):
        with zipfile.ZipFile(str(archive)) as z:
            z.extractall(str(folder))
    else:
        with tarfile.open(str(archive)) as t:
            t.extractall(str(folder), **({"filter": "data"} if hasattr(tarfile, "data_filter") else {}))


def run_cli(cli, version, tmp):
    """What the command line of the package says and writes, as a list of problems."""
    stl = tmp / "cube.stl"
    facets = "".join(
        "facet normal 0 0 0\nouter loop\n%sendloop\nendfacet\n" % "".join("vertex %s %s %s\n" % tuple(v) for v in t.split())
        for t in TRIANGLES
    )
    stl.write_text(CUBE.format(facets), encoding="ascii")
    step = tmp / "cube.step"
    try:
        said = subprocess.check_output([str(cli), "--version"], universal_newlines=True).strip()
        subprocess.check_output([str(cli), "convert", str(stl), "-o", str(step)], stderr=subprocess.STDOUT)
        header = step.read_text(encoding="utf-8", errors="replace")[:2000]
    except (OSError, subprocess.CalledProcessError) as error:
        return ["%s does not run: %s" % (cli.name, error)]
    problems = []
    if said != "solidify " + version:
        problems.append("`%s --version` says %r, not 'solidify %s'" % (cli.name, said, version))
    if header.count("'Solidify %s'" % version) != 2:
        problems.append("the STEP file does not name 'Solidify %s' twice in its header" % version)
    return problems


def check_package(archive, version, commit, run):
    """What is wrong with one package, as a list of sentences."""
    archive = Path(archive)
    if not archive.is_file():
        return ["%s: no such file" % archive]
    named = NAME.match(archive.name)
    if not named:
        return ["%s: not the name of a package (solidify-<version>-<windows|linux|macos>-<arch>.zip or .tar.gz)" % archive.name]
    problems, system = [], named.group("system")
    if named.group("version") != version:
        problems.append("%s: the name says %s, Cargo.toml says %s" % (archive.name, named.group("version"), version))
    sidecar = archive.with_name(archive.name + ".sha256")
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    if not sidecar.is_file():
        problems.append("%s is missing" % sidecar.name)
    elif sidecar.read_text(encoding="ascii", errors="replace").split()[:1] != [digest]:
        problems.append("%s does not hold the sha256 of %s" % (sidecar.name, archive.name))
    stem = re.sub(r"\.(zip|tar\.gz)$", "", archive.name)
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        unpack(archive, tmp)
        # ditto may add __MACOSX (the metadata of the Mac), which unzip and Finder do not show as a folder of the package
        if sorted(p.name for p in tmp.iterdir() if p.name != "__MACOSX") != [stem]:
            return problems + ["%s must hold one folder, %s" % (archive.name, stem)]
        top = tmp / stem
        plist = ("Solidify.app/Contents/Info.plist",) if system == "macos" else ()
        missing = [name for name in TEXTS + PROGRAMS[system] + plist if not (top / name).is_file()]
        if missing:
            return problems + ["%s: missing %s" % (archive.name, ", ".join(missing))]
        gui, cli = (top / name for name in PROGRAMS[system])
        readme = (top / "README.txt").read_text(encoding="utf-8", errors="replace")
        if version not in readme:
            problems.append("README.txt does not say %s" % version)
        notices = (top / "THIRD-PARTY-NOTICES.txt").read_text(encoding="utf-8", errors="replace")
        if not notices.startswith("THIRD-PARTY NOTICES OF Solidify") or "The licence text carried by" not in notices:
            problems.append("THIRD-PARTY-NOTICES.txt is not the file that make_third_party_notices.py writes")
        data = gui.read_bytes()
        if commit and commit.encode("ascii") not in data:
            problems.append("%s does not hold the commit %s: it was not built from this checkout" % (gui.name, commit))
        if commit and (commit + "-dirty").encode("ascii") in data:
            problems.append("%s was built from a tree with changes (%s-dirty)" % (gui.name, commit))
        if system == "windows":
            for key in ("ProductVersion", "FileVersion"):
                found = resource_string(data, key)
                if found is None or not (found == version or found.startswith(version + ".")):
                    problems.append("%s: the %s of the file properties is %r, not %s" % (gui.name, key, found, version))
        if system == "macos":
            info = plistlib.loads((top / plist[0]).read_bytes())
            for key in ("CFBundleShortVersionString", "CFBundleVersion"):
                if info.get(key) != version:
                    problems.append("Info.plist: %s is %r, not %s" % (key, info.get(key), version))
        if run:
            if os.name != "nt":  # unzip does not keep the permission bits
                cli.chmod(0o755)
            problems += run_cli(cli, version, tmp)
    return problems


def head_commit():
    """The short hash of HEAD as build.rs writes it, or None when git cannot say."""
    try:
        done = subprocess.Popen(
            ["git", "rev-parse", "--short", "HEAD"], cwd=str(ROOT), stdout=subprocess.PIPE, stderr=subprocess.PIPE
        )
    except OSError:
        return None
    out = done.communicate()[0].decode("ascii", "replace").strip()
    return out if done.returncode == 0 and out else None


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = parser.add_subparsers(dest="what")
    sub.required = True  # the keyword needs Python 3.7
    sub.add_parser("release").add_argument("--require-new", action="store_true")
    package = sub.add_parser("package")
    package.add_argument("archives", nargs="+")
    package.add_argument("--run", action="store_true")
    package.add_argument("--commit", help="the commit the window was built from (default: HEAD)")
    sub.add_parser("no-models")
    args = parser.parse_args(argv)
    if args.what == "no-models":
        found = model_files(ROOT)
        for name in found:
            print("%s is a model file: the repository holds none (a database of models is a folder of the user)" % name, file=sys.stderr)
        print("no model file in the repository" if not found else "%d model file(s) in the repository" % len(found))
        return 1 if found else 0

    version = workspace_version()
    if args.what == "release":
        print("\n".join(release(version, args.require_new)))
        return 0
    commit = args.commit or head_commit()
    problems = []
    for archive in args.archives:
        found = check_package(archive, version, commit, args.run)
        problems += found
        print("%s: %s" % (archive, "%d problem(s)" % len(found) if found else "ok (version %s)" % version))
    for problem in problems:
        print(problem, file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
