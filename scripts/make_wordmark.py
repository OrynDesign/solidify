#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Turns the words of the README pictures into outlines (`scripts/wordmark.json`).

An SVG shown through `<img>` (how GitHub shows a picture) cannot load fonts, so
a word set in a font would come out in whatever font the reader's system has. The
pictures therefore draw "Solidify" and the tagline of the window (the banner) and
the digits and the percent sign (the progress bars) as paths: the outlines of the
very fonts the window embeds, Open Sans SemiBold and Regular (SIL Open Font
License 1.1, `crates/solidify-gui/assets/fonts/OFL-OpenSans.txt`).

The outlines are committed (`scripts/wordmark.json`), so building the banner needs
nothing but `scripts/make_status.py`. Run this script only when a word, or the
font, changes:

    pip install fonttools
    python scripts/make_wordmark.py

Each word is one path in font units with y pointing down and the baseline at 0,
placed letter after letter by the advance widths of the font (kerning pairs are
not applied); each character of `GLYPHS` is a path of its own with its advance
width, so that a number can be set at run time. `make_status.py` scales them to
the size it needs.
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

# name -> (font file, text). The text of the tagline is `Msg::Subtitle` of the window
# in English (`crates/solidify-gui/src/i18n/langs/en.rs`).
WORDS = {
    "name": ("OpenSans-SemiBold-subset.ttf", "Solidify"),
    "subtitle": ("OpenSans-Regular-subset.ttf", "mesh to CAD converter"),
}


def outline(font_file, text):
    font = TTFont(FONTS / font_file)
    glyphs = font.getGlyphSet()
    cmap = font.getBestCmap()
    hmtx = font["hmtx"]
    path = SVGPathPen(glyphs, ntos=lambda v: str(int(round(v))))
    x = 0
    for ch in text:
        name = cmap[ord(ch)]
        # y is flipped so that the path is in SVG's orientation
        glyphs[name].draw(TransformPen(path, (1, 0, 0, -1, x, 0)))
        x += hmtx[name][0]
    return {
        "text": text,
        "font": font_file,
        "units": font["head"].unitsPerEm,
        "advance": x,
        "ascender": font["hhea"].ascent,
        "x_height": getattr(font["OS/2"], "sxHeight", 0),
        "cap_height": getattr(font["OS/2"], "sCapHeight", 0),
        "d": path.getCommands(),
    }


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
    data = {name: outline(font, text) for name, (font, text) in WORDS.items()}
    data["glyphs"] = glyphs(*GLYPHS)
    OUT.write_text(json.dumps(data, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    for name, word in data.items():
        if "chars" in word:
            print(f"{name}: {len(word['chars'])} characters, {sum(len(c['d']) for c in word['chars'].values())} bytes of path")
        else:
            print(f"{name}: {word['text']!r}, {len(word['d'])} bytes of path, advance {word['advance']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
