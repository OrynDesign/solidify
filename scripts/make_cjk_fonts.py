#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Builds the two small CJK fonts that the window embeds.

egui brings fonts for Latin, Greek and Cyrillic but none for Chinese or
Japanese, and a complete CJK font weighs 10-20 MB. Solidify therefore embeds
Noto Sans SC and Noto Sans JP cut down to the characters its Chinese and
Japanese texts use (about 220 each, tens of kilobytes).

The sources are the variable fonts of Noto Sans SC and Noto Sans JP, under the
SIL Open Font License 1.1 (the same fonts that Google Fonts serves; the
license text is crates/solidify-gui/assets/fonts/OFL.txt). Each is cut down to
the characters first, then fixed at the Regular weight (wght=400).

Usage:
    pip install fonttools
    python scripts/make_cjk_fonts.py --sc NotoSansSC-VF.ttf --jp NotoSansJP-VF.ttf

Run it again, followed by scripts/check_fonts.py, whenever the Chinese or the
Japanese texts change.
"""

import argparse
import re
import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

ROOT = Path(__file__).resolve().parent.parent
GUI = ROOT / "crates" / "solidify-gui"
TABLES = GUI / "src" / "i18n" / "langs"
LANGUAGES = GUI / "src" / "i18n" / "mod.rs"
OUT = GUI / "assets" / "fonts"

# Rust sources: `    Id => "text",` in a table, `    Variant: "Name", module;` in the list.
TEXT = re.compile(r'^\s*\w+ => "(.*)",\s*$', re.MULTILINE)
NAME = re.compile(r'^\s*\w+: "(.*)", (\w+);\s*$', re.MULTILINE)


def table_text(code):
    """All the texts of the table of language `code`."""
    source = (TABLES / f"{code}.rs").read_text(encoding="utf-8")
    return "".join(TEXT.findall(source))


def native_name(code):
    """The name of language `code` in itself, as the selector shows it."""
    source = LANGUAGES.read_text(encoding="utf-8")
    return next(name for name, module in NAME.findall(source) if module == code)


def characters(code):
    """What the font of language `code` has to draw: its texts and its name.

    ASCII is left out: the Latin font of egui draws it, and comes first.
    """
    return sorted({c for c in table_text(code) + native_name(code) if ord(c) > 0x7F})


def cut(source, wanted, family, features, dropped, axes):
    """The variable font `source` cut down to the characters `wanted` and fixed at `axes`.

    Also used by make_latin_fonts.py. Stops when the font has no glyph for a character.
    """
    font = TTFont(source)

    options = subset.Options()
    options.layout_features = features
    options.hinting = False
    options.notdef_outline = True
    options.glyph_names = False
    options.name_IDs = [0, 1, 2, 3, 4, 5, 6, 13, 14, 16, 17]  # keep copyright and license
    options.name_languages = [0x409]
    options.drop_tables += dropped
    subsetter = subset.Subsetter(options)
    subsetter.populate(unicodes=[ord(c) for c in wanted])
    subsetter.subset(font)

    # The sources are variable fonts whose default is not the weight we want.
    font = instancer.instantiateVariableFont(font, axes, inplace=False, updateFontNames=True)
    if "STAT" in font:
        del font["STAT"]

    cmap = font.getBestCmap()
    missing = [c for c in wanted if ord(c) not in cmap]
    if missing:
        sys.exit(f"{family} has no glyph for: {''.join(missing)}")
    return font


def build(source, wanted, family, destination):
    # No shaping: egui draws one character at a time.
    font = cut(source, wanted, family, [], ["BASE", "DSIG", "GDEF", "GPOS", "GSUB", "vhea", "vmtx"],
               {"wght": 400})
    names = font["name"]
    print(
        f"{destination.name}: {len(wanted)} characters, {family} "
        f"'{names.getBestFullName()}', weight class {font['OS/2'].usWeightClass}"
    )
    destination.parent.mkdir(parents=True, exist_ok=True)
    font.save(destination)
    print(f"  {destination.stat().st_size / 1024:.1f} KiB")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--sc", required=True, type=Path, help="NotoSansSC variable font")
    parser.add_argument("--jp", required=True, type=Path, help="NotoSansJP variable font")
    args = parser.parse_args()

    build(args.sc, characters("zh"), "Noto Sans SC", OUT / "NotoSansSC-Regular-subset.ttf")
    build(args.jp, characters("ja"), "Noto Sans JP", OUT / "NotoSansJP-Regular-subset.ttf")


if __name__ == "__main__":
    main()
