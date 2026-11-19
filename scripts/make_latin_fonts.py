#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Builds the two small Latin, Greek and Cyrillic fonts that the window embeds.

The window is drawn with Open Sans (SIL Open Font License 1.1, no reserved font
name; the licence text is crates/solidify-gui/assets/fonts/OFL-OpenSans.txt): a
humanist sans-serif close in spirit to Segoe UI that exists, as the same files,
on every platform. The source is the variable font that Google Fonts serves,
ofl/opensans/OpenSans[wdth,wght].ttf in https://github.com/google/fonts. It is
cut down to the characters the 17 languages of the window use, then fixed at
two weights: Regular (wght=400) and SemiBold (wght=600, titles and the main
button). Kerning is kept, hinting is dropped (egui does not use it).

Characters: every non-CJK character of the tables in src/i18n/langs and of the
language names, printable ASCII and the Latin-1 supplement (for file names), and
a few typographic marks. Chinese and Japanese characters come from the CJK fonts
(scripts/make_cjk_fonts.py); a character this font lacks falls back to the
fonts of egui, so a rare letter in a file name is still drawn.

Usage:
    pip install fonttools
    python scripts/make_latin_fonts.py --open-sans "OpenSans[wdth,wght].ttf"

Run it again, followed by scripts/check_fonts.py, whenever the texts of the
window change.
"""

import argparse
import os
import sys
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # make_cjk_fonts.py, beside this file
from make_cjk_fonts import LANGUAGES, NAME, OUT, TABLES, TEXT, cut  # noqa: E402

# From here up come the CJK fonts' characters (Han, kana, full-width forms).
CJK_START = 0x2E80
EXTRA = "–—‘’“”•…"
WEIGHTS = {"Regular": 400, "SemiBold": 600}


def characters():
    """The characters this font has to draw (without spaces other than ' ')."""
    chars = set(EXTRA) | set("Solidify")
    for path in TABLES.glob("*.rs"):
        if path.stem != "mod":
            chars |= set("".join(TEXT.findall(path.read_text(encoding="utf-8"))))
    names = NAME.findall(LANGUAGES.read_text(encoding="utf-8"))
    chars |= set("".join(name for name, _ in names))
    chars |= {chr(c) for c in range(0x20, 0x7F)} | {chr(c) for c in range(0xA0, 0x100)}
    return sorted(c for c in chars if ord(c) < CJK_START and (not c.isspace() or c == " "))


def build(source, wanted, style, weight):
    # The source is variable: normal width, and the weight of this style.
    font = cut(source, wanted, "Open Sans", ["kern", "mark", "mkmk"], ["BASE", "DSIG", "vhea", "vmtx"],
               {"wdth": 100, "wght": weight})
    destination = OUT / f"OpenSans-{style}-subset.ttf"
    destination.parent.mkdir(parents=True, exist_ok=True)
    font.save(destination)
    print(
        f"{destination.name}: {len(wanted)} characters, "
        f"'{font['name'].getBestFullName()}', weight class {font['OS/2'].usWeightClass}, "
        f"{destination.stat().st_size / 1024:.1f} KiB"
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--open-sans", required=True, type=Path, help="OpenSans[wdth,wght].ttf")
    args = parser.parse_args()
    wanted = characters()
    for style, weight in WEIGHTS.items():
        build(args.open_sans, wanted, style, weight)


if __name__ == "__main__":
    main()
