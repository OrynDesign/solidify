#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.
"""Checks, or adds, the licence header at the top of the source files of Solidify.

Every file of ours that can carry a comment starts with three lines, in the comment
syntax of its language:

    Copyright (c) 2026 Edoardo Guerra
    SPDX-License-Identifier: GPL-3.0-or-later
    Additional terms (GPLv3 section 7): see the file NOTICE.

The first line says whose work it is, the second names the licence, and the third is the
notice that section 7 of the GPL asks for where a copyright holder adds terms: it says where
to find them (the file NOTICE).

The list of files is `git ls-files` (so `target/`, untracked and ignored files are never
looked at). Each tracked file is of one of three kinds, decided by `classify`:

  * it takes the header (Rust, Python, shell, PowerShell, cmd, TOML, YAML);
  * it is left alone, for a reason that the tables below give (a format with no comments,
    a binary, a third-party or generated file, a licence text);
  * it is not classified: a file type nobody decided about. `--check` fails on it, so a
    new kind of file is never forgotten; add it to one of the tables.

Usage (Python 3.6 or later, standard library only):

    python3 scripts/license_headers.py --check [--root DIR]    exit 1 and a list if a file lacks it
    python3 scripts/license_headers.py --apply [--root DIR]    add the header where it is missing

`--apply` can be run again and again: a file that has the header is not touched, and a file
that has only the first two lines (the header of the first version of this script) gets the
third one. It keeps a shebang line, a Python encoding line and a byte order mark first, and the line ending of
the file (CRLF stays CRLF); the header is followed by an empty line. A file that has some
other copyright or SPDX line near its top is reported and left alone. `--check` also
refuses a non-ASCII byte in a `.ps1` file: Windows PowerShell 5.1 reads a file without a
byte order mark in the ANSI code page.

The header is a comment, so it changes no behaviour. The one place that reads the top of a
file is the `--help` of `package-linux.sh` and `package-macos.sh`, which print the first
comment block: they skip the header.
"""

import argparse
import os
import re
import subprocess
import sys

COPYRIGHT = "Copyright (c) 2026 Edoardo Guerra"
SPDX = "SPDX-License-Identifier: GPL-3.0-or-later"
TERMS = "Additional terms (GPLv3 section 7): see the file NOTICE."
HEADER = (COPYRIGHT, SPDX, TERMS)

# How the language writes a line comment.
PREFIX = {"slash": "// ", "hash": "# ", "rem": "REM "}

# Files that take the header, by extension.
STYLE_BY_EXTENSION = {
    ".rs": "slash",
    ".py": "hash",
    ".sh": "hash",
    ".ps1": "hash",
    ".toml": "hash",
    ".yml": "hash",
    ".cmd": "rem",
}

# Files left alone, by extension, with the reason.
SKIP_BY_EXTENSION = {
    ".md": "a document: the copyright lives in the source code and in the About window",
    ".txt": "a plain text file (the licence texts of the fonts, which are third-party)",
    ".json": "JSON has no comments",
    ".manifest": "JSON has no comments (the manifest of the Fusion script)",
    ".svg": (
        "an image: the logo and icon artwork (input of scripts/make_icons.py) or a picture "
        "that scripts/make_status.py and scripts/readme_images.py generate"
    ),
    ".ico": "an image (binary)",
    ".icns": "an image (binary)",
    ".rgba": "an image (binary)",
    ".ttf": "a font (binary, third-party: SIL OFL 1.1)",
    ".stl": "a model (data); the models in samples/ are third-party",
    ".3mf": "a model (data); the models in samples/ are third-party",
    ".lock": "Cargo.lock, written by Cargo",
    ".in": "Info.plist.in: XML, its copyright is NSHumanReadableCopyright",
}

# Files left alone, by exact path or by name (no path), with the reason.
SKIP_BY_PATH = {
    "crates/solidify-gui/assets/linux/solidify.desktop": (
        "the desktop entry is embedded with include_str! and installed on the user's "
        "machine, and the format has no copyright field"
    ),
}
SKIP_BY_NAME = {
    "LICENSE": "the text of the GNU GPL v3, verbatim",
    "NOTICE": "a legal notice, not code",
    "SHA256SUMS": "checksums of the sample models (data)",
    ".gitignore": "a list of patterns, no creative content",
    ".gitattributes": "a list of patterns, no creative content",
}

# How many lines at the top of a file are searched for the header.
TOP = 12

CODING = re.compile(r"^[ \t\f]*#.*?coding[:=][ \t]*[-\w.]+")


def classify(path):
    """Returns ("header", style), ("skip", reason) or ("unclassified", None) for a
    path relative to the root, written with forward slashes."""
    if path in SKIP_BY_PATH:
        return ("skip", SKIP_BY_PATH[path])
    name = path.rsplit("/", 1)[-1]
    if name in SKIP_BY_NAME:
        return ("skip", SKIP_BY_NAME[name])
    extension = os.path.splitext(name)[1].lower()
    if extension in STYLE_BY_EXTENSION:
        return ("header", STYLE_BY_EXTENSION[extension])
    if extension in SKIP_BY_EXTENSION:
        return ("skip", SKIP_BY_EXTENSION[extension])
    return ("unclassified", None)


def header_lines(style):
    return [PREFIX[style] + text for text in HEADER]


def split_lines(text):
    """The lines of the text without their line ends, and the line end the file uses."""
    eol = "\r\n" if "\r\n" in text else "\n"
    lines = text.split(eol)
    if lines and lines[-1] == "":
        lines.pop()  # the text ended with a line end
        ended = True
    else:
        ended = False
    return lines, eol, ended


def find(lines, wanted):
    """The index at which the lines `wanted` are, one after the other, near the top, or None."""
    top = lines[:TOP]
    for i in range(len(top) - len(wanted) + 1):
        if top[i : i + len(wanted)] == wanted:
            return i
    return None


def state(text, style):
    """"present" (the three lines, one after the other, near the top), "incomplete" (the
    first two, without the third), "absent" (none of them) or "foreign" (a copyright or SPDX
    line that is not ours, or only some of ours)."""
    lines = split_lines(text.lstrip("\ufeff"))[0]
    wanted = header_lines(style)
    if find(lines, wanted) is not None:
        return "present"
    if find(lines, wanted[:2]) is not None:
        return "incomplete"
    for line in lines[:TOP]:
        if "SPDX-License-Identifier" in line or "Copyright (c)" in line or "Copyright (C)" in line:
            return "foreign"
    return "absent"


def insertion_point(lines, style, is_python):
    """The index of the line before which the header goes: after a shebang and, for
    Python, after an encoding line (PEP 263 allows it on the first two lines)."""
    at = 0
    if lines and lines[0].startswith("#!"):
        at = 1
    if is_python:
        for i in range(min(2, len(lines))):
            if CODING.match(lines[i]):
                at = max(at, i + 1)
    return at


def with_header(text, style, is_python=False):
    """The text with the header added at the top, or completed with its third line; the text
    itself if it has it."""
    found = state(text, style)
    if found == "present":
        return text
    bom = "\ufeff" if text.startswith("\ufeff") else ""
    lines, eol, ended = split_lines(text[len(bom):])
    if found == "incomplete":
        at = find(lines, header_lines(style)[:2]) + 2
        lines.insert(at, header_lines(style)[2])
        return bom + eol.join(lines) + (eol if ended else "")
    at = insertion_point(lines, style, is_python)
    block = header_lines(style)
    if at < len(lines) and lines[at].strip() != "":
        block.append("")  # an empty line between the header and what follows
    lines[at:at] = block
    return bom + eol.join(lines) + (eol if ended else "")


def tracked_files(root):
    done = subprocess.run(
        ["git", "-C", root, "ls-files", "-z"], stdout=subprocess.PIPE, stderr=subprocess.PIPE
    )
    if done.returncode != 0:
        raise OSError(done.stderr.decode("utf-8", "replace").strip() or "git ls-files failed")
    names = done.stdout.decode("utf-8").split("\0")
    return sorted(n for n in names if n)


def read(path):
    with open(path, "rb") as f:
        return f.read().decode("utf-8")


def write(path, text):
    with open(path, "wb") as f:
        f.write(text.encode("utf-8"))


def run(root, apply):
    """Looks at every tracked file. Returns (problems, counts): the problems as lines
    to print, and how many files had, got, or skipped the header."""
    problems = []
    counts = {"have": 0, "added": 0, "skipped": 0}
    for path in tracked_files(root):
        full = os.path.join(root, path)
        if not os.path.isfile(full):
            continue  # tracked but deleted in this working tree
        kind, what = classify(path)
        if kind == "skip":
            counts["skipped"] += 1
            continue
        if kind == "unclassified":
            problems.append("not classified (add it to a table of the script): " + path)
            continue
        try:
            text = read(full)
        except UnicodeDecodeError:
            problems.append("not UTF-8: " + path)
            continue
        if path.lower().endswith(".ps1") and any(ord(c) > 127 for c in text):
            problems.append("not ASCII (Windows PowerShell 5.1 needs it): " + path)
            continue
        found = state(text, what)
        if found == "present":
            counts["have"] += 1
        elif found == "foreign":
            problems.append("another copyright or SPDX line is at the top: " + path)
        elif apply:
            write(full, with_header(text, what, path.lower().endswith(".py")))
            counts["added"] += 1
            print(("completed: " if found == "incomplete" else "added: ") + path)
        elif found == "incomplete":
            problems.append("the header lacks the line about NOTICE: " + path)
        else:
            problems.append("no header: " + path)
    return problems, counts


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Check or add the licence header of the source files (see the top of the script)."
    )
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", action="store_true", help="list the files without the header; exit 1 if any")
    mode.add_argument("--apply", action="store_true", help="add the header where it is missing")
    parser.add_argument(
        "--root",
        default=os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
        help="the git working tree (default: the repository of this script)",
    )
    args = parser.parse_args(argv)
    try:
        problems, counts = run(args.root, args.apply)
    except OSError as error:
        print("license_headers: cannot list the files of %s: %s" % (args.root, error), file=sys.stderr)
        return 2
    for line in problems:
        print(line)
    print(
        "%d file(s) have the header, %d added or completed, %d left alone on purpose, %d problem(s)"
        % (counts["have"], counts["added"], counts["skipped"], len(problems))
    )
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
