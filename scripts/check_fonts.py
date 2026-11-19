#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Checks that the fonts of the window can draw every text of every language.

The window cannot show a missing glyph as anything but an empty box, and a
translation is easy to write with a character that no font has. This script
rebuilds the font stack of `crates/solidify-gui/src/fonts.rs` for each language
(the Open Sans subset, the Latin font of egui, then the Chinese and Japanese
subsets in the order of the language, then egui's emoji fonts) and looks every
character of the following up in it:

  - the texts of the language, from `src/i18n/langs/<code>.rs`;
  - the names of all languages (the Language submenu of the Settings menu shows
    them whatever the language).

It also insists that the Chinese texts are drawn by the Chinese font and the
Japanese texts by the Japanese one, so that a text is never mixed from both, and
that both weights of Open Sans (Regular and SemiBold) have every non-CJK
character of every table, so that no letter of a text ever comes from another
font than its neighbours (rebuild them with `scripts/make_latin_fonts.py`).

Usage:
    pip install fonttools
    python scripts/check_fonts.py [--egui-fonts DIR]

The fonts of egui are found in the cargo registry, in the version of
`Cargo.lock`, unless `--egui-fonts` names the folder (the `fonts` folder of the
`epaint_default_fonts` crate). Exit status 1 when something cannot be drawn.
"""

import argparse
import os
import re
import sys
import unicodedata
from pathlib import Path

from fontTools.ttLib import TTFont

ROOT = Path(__file__).resolve().parent.parent
GUI = ROOT / "crates" / "solidify-gui"
TABLES = GUI / "src" / "i18n" / "langs"
LANGUAGES = GUI / "src" / "i18n" / "mod.rs"
ASSETS = GUI / "assets" / "fonts"

# `    Id => "text",` in a table; `    Variant: "Name", module;` in the language list.
TEXT = re.compile(r'^\s*\w+ => "(.*)",\s*$', re.MULTILINE)
NAME = re.compile(r'^\s*\w+: "(.*)", (\w+);\s*$', re.MULTILINE)

OPEN_SANS = "OpenSans-Regular-subset"
OPEN_SANS_SEMIBOLD = "OpenSans-SemiBold-subset"
LATIN = "Ubuntu-Light"  # the fallback of egui, behind Open Sans
EMOJI = ["NotoEmoji-Regular", "emoji-icon-font"]
CHINESE = "NotoSansSC-Regular-subset"
JAPANESE = "NotoSansJP-Regular-subset"


def find_egui_fonts(given):
    if given:
        return Path(given)
    lock = (ROOT / "Cargo.lock").read_text(encoding="utf-8")
    version = re.search(r'name = "epaint_default_fonts"\nversion = "([^"]+)"', lock)
    if not version:
        sys.exit("epaint_default_fonts is not in Cargo.lock: pass --egui-fonts")
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    pattern = f"registry/src/*/epaint_default_fonts-{version.group(1)}/fonts"
    found = sorted(cargo_home.glob(pattern))
    if not found:
        sys.exit(
            f"epaint_default_fonts {version.group(1)} is not in {cargo_home}: "
            "run `cargo fetch` or pass --egui-fonts"
        )
    return found[0]


def load_cmaps(egui_fonts):
    paths = {
        OPEN_SANS: ASSETS / f"{OPEN_SANS}.ttf",
        OPEN_SANS_SEMIBOLD: ASSETS / f"{OPEN_SANS_SEMIBOLD}.ttf",
        LATIN: egui_fonts / "Ubuntu-Light.ttf",
        "NotoEmoji-Regular": egui_fonts / "NotoEmoji-Regular.ttf",
        "emoji-icon-font": egui_fonts / "emoji-icon-font.ttf",
        CHINESE: ASSETS / f"{CHINESE}.ttf",
        JAPANESE: ASSETS / f"{JAPANESE}.ttf",
    }
    for path in paths.values():
        if not path.exists():
            sys.exit(f"missing font: {path}")
    return {name: set(TTFont(path).getBestCmap()) for name, path in paths.items()}


def stack(code):
    """The proportional family while language `code` is active (see fonts.rs)."""
    cjk = [JAPANESE, CHINESE] if code == "ja" else [CHINESE, JAPANESE]
    return [OPEN_SANS, LATIN, *cjk, *EMOJI]


def describe(chars):
    return ", ".join(
        f"{c!r} U+{ord(c):04X} {unicodedata.name(c, '?')}" for c in sorted(chars)
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--egui-fonts", help="fonts folder of epaint_default_fonts")
    args = parser.parse_args()
    cmaps = load_cmaps(find_egui_fonts(args.egui_fonts))

    modules = sorted(p.stem for p in TABLES.glob("*.rs") if p.stem != "mod")
    names = NAME.findall(LANGUAGES.read_text(encoding="utf-8"))
    native = {module: name for name, module in names}
    if sorted(native) != modules:
        sys.exit(f"languages listed in mod.rs {sorted(native)} != tables {modules}")

    everywhere = "".join(native.values())
    failed = False

    # Open Sans, both weights, must have every non-CJK character of the texts.
    all_text = everywhere + "".join(
        "".join(TEXT.findall((TABLES / f"{code}.rs").read_text(encoding="utf-8")))
        for code in modules
    )
    latin_wanted = {
        c for c in all_text if not c.isspace() and ord(c) < 0x2E80
    }
    for font in (OPEN_SANS, OPEN_SANS_SEMIBOLD):
        lacking = {c for c in latin_wanted if ord(c) not in cmaps[font]}
        if lacking:
            failed = True
            print(f"{font} lacks: {describe(lacking)}")
            print("  rebuild it with scripts/make_latin_fonts.py")
    for code in modules:
        text = "".join(TEXT.findall((TABLES / f"{code}.rs").read_text(encoding="utf-8")))
        wanted = {c for c in text + everywhere if not c.isspace()}
        drawn = set().union(*(cmaps[font] for font in stack(code)))
        missing = {c for c in wanted if ord(c) not in drawn}

        # The text of a CJK language must come from its own font alone.
        own = {"zh": CHINESE, "ja": JAPANESE}.get(code)
        mixed = set()
        if own:
            mixed = {
                c
                for c in text
                if not c.isspace()
                and ord(c) not in cmaps[OPEN_SANS]
                and ord(c) not in cmaps[LATIN]
                and ord(c) not in cmaps[own]
            }

        if missing or mixed:
            failed = True
            print(f"{code}: FAIL")
            if missing:
                print(f"  no font has: {describe(missing)}")
            if mixed:
                print(f"  not in its own font ({own}): {describe(mixed)}")
        else:
            print(f"{code}: ok ({len(wanted)} characters)")

    if failed:
        sys.exit(1)
    print("every text can be drawn")


if __name__ == "__main__":
    main()
