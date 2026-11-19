#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Makes the lockups of `brand/` from the ones the brand publishes, without their third line.

    python scripts/make_lockups.py UPSTREAM_LIGHT.svg UPSTREAM_DARK.svg [--out-dir brand]
    python scripts/make_lockups.py --check UPSTREAM_LIGHT.svg UPSTREAM_DARK.svg

The program is called only "Solidify" (the maintainer's order of 2026-11-19), and the official
lockups (`solidify-lockup-light.svg` and `solidify-lockup-dark.svg`; `brand/README.md` says where
they come from) carry a line under the wordmark that says who made it, set as outlines. The files
in `brand/` are those lockups with that line taken out. Each is made from its upstream file by
exactly these steps, and nothing else of the file changes (the mark, the gradients, the wordmark
and its two diamonds stay byte for byte):

 1. the upstream file must be the one this script was written for (its git blob id is checked);
 2. the line is found by its structure, the last element of the file: a `<path>` filled with
    one flat colour, the body-text colour of the brand (`#565B63` on the light lockup, `#869196`
    on the dark one), after the wordmark (a `<path>` filled with the gradient `ink`) and its two
    diamonds (two `<polygon>` filled with `ogh`); it is deleted;
 3. the wordmark and the diamonds, which sat above the line, are put inside
    `<g transform="translate(0 10.4)">`: moved down by 10.4 units, so that the middle of the
    letters (their capitals and their descender together) is the middle of the mark;
 4. the title and the `aria-label` (each exactly once) become "Solidify";
 5. the box is cropped to what is drawn, with a unit of margin: `viewBox="22 29 641 192"` (the
    upstream box is `0 0 695 250`, and `width` and `height` follow it).

`--check` writes nothing: it fails when a file of `--out-dir` is not what the upstream file
gives. `brand/solidify-mark.svg` is not touched: it is copied as it is.

Python 3.6 or later, standard library only.
"""

import argparse
import hashlib
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BRAND = ROOT / "brand"

# The upstream files this script knows (git blob id -> the name of the file it makes) and the
# colour of the line under the wordmark in each.
UPSTREAM = {
    "c7158cbdb5654fae3bd3fc57df2592aa5d29ac38": ("solidify-lockup-light.svg", "#565B63"),
    "983f57f6488d49edcc43f48d2ad9dbe1f6ee3fb3": ("solidify-lockup-dark.svg", "#869196"),
}

WORD_SHIFT = "10.4"
OLD_BOX = 'width="695" height="250" viewBox="0 0 695 250"'
NEW_BOX = 'width="641" height="192" viewBox="22 29 641 192"'


class LockupError(Exception):
    """The upstream file is not the one the steps were written for."""


def git_blob_id(data):
    """The id git gives a file: SHA-1 of "blob <size>\\0" and the bytes."""
    return hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest()


def derive(svg, line_colour):
    """The lockup `svg` without the line under the wordmark, by the steps of the docstring."""
    word = r'<path d="[^"]+" fill="url\(#ink\)"/>'
    diamond = r'<polygon points="[^"]+" fill="url\(#ogh\)"/>'
    line = r'<path d="[^"]+" fill="%s"/>' % re.escape(line_colour)
    found = re.findall("(%s)(%s)(%s)(%s)" % (word, diamond, diamond, line), svg)
    if len(found) != 1 or svg.count('fill="%s"' % line_colour) != 1:
        raise LockupError("the wordmark, its two diamonds and the line are not where they were")
    path, first, second, tagline = found[0]
    out = svg.replace(
        path + first + second + tagline,
        f'<g transform="translate(0 {WORD_SHIFT})">{path}{first}{second}</g>',
    )
    out, titles = re.subn(r"<title>[^<]*</title>", "<title>Solidify</title>", out)
    out, labels = re.subn(r'aria-label="[^"]*"', 'aria-label="Solidify"', out)
    if (titles, labels) != (1, 1):
        raise LockupError("the title and the label are not where they were")
    if svg.count(OLD_BOX) != 1:
        raise LockupError("the box is not where it was")
    return out.replace(OLD_BOX, NEW_BOX)


def make(path):
    """(the name of the file to write, its text) for the upstream file `path`."""
    data = Path(path).read_bytes()
    known = UPSTREAM.get(git_blob_id(data))
    if known is None:
        raise LockupError(
            f"{path}: not an upstream lockup this script knows (git blob {git_blob_id(data)}): "
            "look at the new file, and update UPSTREAM and the steps if it is the next version"
        )
    name, colour = known
    return name, derive(data.decode("utf-8"), colour)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("files", nargs="+", type=Path, help="the upstream lockups, light and dark")
    parser.add_argument("--out-dir", type=Path, default=BRAND, help="where the files go (default: brand/)")
    parser.add_argument("--check", action="store_true", help="write nothing; fail if a file is not what the upstream gives")
    args = parser.parse_args(argv)
    status = 0
    for path in args.files:
        try:
            name, text = make(path)
        except (LockupError, OSError) as error:
            print(f"make_lockups.py: {error}", file=sys.stderr)
            return 2
        target = args.out_dir / name
        if args.check:
            current = target.read_bytes() if target.is_file() else None
            same = current == text.encode("utf-8")
            print(f"{target}: {'as the upstream file gives it' if same else 'NOT what the upstream file gives'}")
            status = status or (0 if same else 1)
        else:
            target.write_bytes(text.encode("utf-8"))
            print(f"{target}: {len(text)} bytes, SHA-256 {hashlib.sha256(text.encode('utf-8')).hexdigest()}")
    return status


if __name__ == "__main__":
    sys.exit(main())
