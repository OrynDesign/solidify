#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Makes Solidify.app, the macOS application bundle of the window.

    python scripts/make_macos_bundle.py --gui PATH --out DIR [--version X.Y.Z]
    python scripts/make_macos_bundle.py --check Solidify.app

    Solidify.app/
      Contents/
        Info.plist          from crates/solidify-gui/assets/macos/Info.plist.in
        PkgInfo             APPL????
        MacOS/Solidify      the window (the solidify-gui program, copied)
        Resources/solidify.icns   crates/solidify-gui/assets/icons/solidify.icns

The program is called `Solidify` inside the bundle on purpose: the menu bar that winit
makes ("About Solidify", "Hide Solidify", "Quit Solidify") takes its name from the process.
The version is the one of the workspace (Cargo.toml) unless --version says otherwise.

Only the standard library is used, so that the bundle can be checked and made on any
system (the tests of the window read the same Info.plist.in). Signing, the universal
binary, the zip and the notarisation need a Mac: they are in scripts/package-macos.sh.

`--check` looks at a bundle that exists: its Info.plist, the program, the icon.
"""

import argparse
import plistlib
import re
import shutil
import stat
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GUI = ROOT / "crates" / "solidify-gui"
TEMPLATE = GUI / "assets" / "macos" / "Info.plist.in"
ICON = GUI / "assets" / "icons" / "solidify.icns"
BUNDLE = "Solidify.app"
REQUIRED = [
    "CFBundleName",
    "CFBundleIdentifier",
    "CFBundleExecutable",
    "CFBundleIconFile",
    "CFBundlePackageType",
    "CFBundleShortVersionString",
    "CFBundleVersion",
    "LSMinimumSystemVersion",
    "NSHighResolutionCapable",
    "CFBundleDocumentTypes",
]


def workspace_version():
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    match = re.search(r'^version = "([^"]+)"', text, re.MULTILINE)
    if not match:
        sys.exit("cannot read the version from Cargo.toml: pass --version")
    return match.group(1)


def info_plist(version):
    """The text of Info.plist for `version`."""
    text = TEMPLATE.read_text(encoding="utf-8")
    if "@VERSION@" not in text:
        sys.exit(f"{TEMPLATE} has no @VERSION@ to fill in")
    return text.replace("@VERSION@", version)


def check(app):
    """Returns the problems of the bundle at `app`, as a list of sentences."""
    app = Path(app)
    plist_path = app / "Contents" / "Info.plist"
    if not plist_path.is_file():
        return [f"{plist_path} is missing"]
    try:
        plist = plistlib.loads(plist_path.read_bytes())
    except Exception as error:  # a plist that does not parse is the finding
        return [f"{plist_path} does not parse: {error}"]
    problems = [f"Info.plist has no {key}" for key in REQUIRED if key not in plist]
    # Without a document type Finder never offers the program for a model (an empty list
    # is as good as none).
    if "CFBundleDocumentTypes" in plist and not plist["CFBundleDocumentTypes"]:
        problems.append("Info.plist declares no document type")
    # Every document type names the extensions of the files it stands for.
    for document in plist.get("CFBundleDocumentTypes", []):
        if not document.get("CFBundleTypeExtensions"):
            problems.append(f"the document type {document.get('CFBundleTypeName')!r} has no extension")
    if "@VERSION@" in plist_path.read_text(encoding="utf-8"):
        problems.append("Info.plist still has @VERSION@")
    program = app / "Contents" / "MacOS" / str(plist.get("CFBundleExecutable", ""))
    if not program.is_file():
        problems.append(f"the program {program.name!r} is not in Contents/MacOS")
    elif not program.stat().st_mode & stat.S_IXUSR:
        problems.append(f"{program.name} is not executable")
    icon = plist.get("CFBundleIconFile", "")
    icon_path = app / "Contents" / "Resources" / (icon if icon.endswith(".icns") else icon + ".icns")
    if not icon_path.is_file():
        problems.append(f"the icon {icon_path.name} is not in Contents/Resources")
    else:
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        import make_icns

        problems += [f"{icon_path.name}: {p}" for p in make_icns.check_icns(icon_path.read_bytes())]
    return problems


def make(gui, out, version):
    """Writes the bundle into `out` and returns its path."""
    gui = Path(gui)
    if not gui.is_file():
        sys.exit(f"{gui} is not a file: build the program first")
    app = Path(out) / BUNDLE
    if app.exists():
        sys.exit(f"{app} exists already: remove it first")
    macos = app / "Contents" / "MacOS"
    resources = app / "Contents" / "Resources"
    macos.mkdir(parents=True)
    resources.mkdir(parents=True)
    shutil.copyfile(gui, macos / "Solidify")
    (macos / "Solidify").chmod(0o755)
    shutil.copyfile(ICON, resources / "solidify.icns")
    (app / "Contents" / "Info.plist").write_text(info_plist(version), encoding="utf-8")
    (app / "Contents" / "PkgInfo").write_bytes(b"APPL????")
    return app


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--gui", help="the solidify-gui program to put in the bundle")
    parser.add_argument("--out", help="the folder to make Solidify.app in")
    parser.add_argument("--version", help="default: the version of the workspace")
    parser.add_argument("--check", help="only check the bundle at this path")
    args = parser.parse_args()

    if args.check:
        problems = check(args.check)
        for problem in problems:
            print(f"{args.check}: {problem}", file=sys.stderr)
        if not problems:
            types = plistlib.loads((Path(args.check) / "Contents" / "Info.plist").read_bytes())
            names = [d.get("CFBundleTypeName", "?") for d in types.get("CFBundleDocumentTypes", [])]
            print(f"{args.check}: the bundle is well formed (opens: {', '.join(names)})")
        return 1 if problems else 0
    if not (args.gui and args.out):
        parser.error("--gui and --out are needed (or --check)")
    app = make(args.gui, args.out, args.version or workspace_version())
    problems = check(app)
    if problems:
        sys.exit("the bundle came out wrong: " + "; ".join(problems))
    print(f"{app}: made")
    return 0


if __name__ == "__main__":
    sys.exit(main())
