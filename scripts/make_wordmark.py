#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Turns the digits of the status pictures into outlines (`scripts/wordmark.json`).

An SVG shown through `<img>` (how GitHub shows a picture) cannot load fonts, so a
number set in a font would come out in whatever font the reader's system has. The
progress bars of the Status section therefore draw their percentage (the digits and the
percent sign) as paths: the outlines of the font the window embeds, Open Sans SemiBold
(SIL Open Font License 1.1, `crates/solidify-gui/assets/fonts/OFL-OpenSans.txt`).

The outlines are committed (`scripts/wordmark.json`), so building the pictures needs
nothing but `scripts/make_status.py`. Run this script only when a digit, or the font,
changes:

    pip install fonttools
    python scripts/make_wordmark.py

Each character of `GLYPHS` is a path of its own in font units with y pointing down and the
baseline at 0, with its advance width, so that a number can be set at run time (letter
after letter by the advance widths of the font; kerning pairs are not applied).
`make_status.py` scales them to the size it needs. (The header of the README is the
official lockup of the brand, `brand/`: its wordmark is not made here.)
"""

import json
import sys
from pathlib import Path

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

ROOT = Path(__file__).resolve().parent.parent
FONTS = ROOT / "crates" / "solidify-gui" / "assets" / "fonts"
OUT = ROOT / "scripts" / "wordmark.json"

# The characters a progress bar needs, in the semibold of the window.
GLYPHS = ("OpenSans-SemiBold-subset.ttf", "0123456789%")


def glyphs(font_file, characters):
    font = TTFont(FONTS / font_file)
    glyph_set = font.getGlyphSet()
    cmap = font.getBestCmap()
    chars = {}
    for ch in characters:
        name = cmap[ord(ch)]
        path = SVGPathPen(glyph_set, ntos=lambda v: str(int(round(v))))
        glyph_set[name].draw(TransformPen(path, (1, 0, 0, -1, 0, 0)))
        chars[ch] = {"advance": font["hmtx"][name][0], "d": path.getCommands()}
    return {
        "font": font_file,
        "units": font["head"].unitsPerEm,
        "cap_height": getattr(font["OS/2"], "sCapHeight", 0),
        "chars": chars,
    }


def main():
    data = {"glyphs": glyphs(*GLYPHS)}
    OUT.write_text(json.dumps(data, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    chars = data["glyphs"]["chars"]
    print(f"glyphs: {len(chars)} characters, {sum(len(c['d']) for c in chars.values())} bytes of path")
    return 0


if __name__ == "__main__":
    sys.exit(main())
