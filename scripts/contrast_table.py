#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""The contrast of the pairs of colours that the window draws one on the other, as a Markdown table.

    python scripts/contrast_table.py                 print the table
    python scripts/contrast_table.py --check FILE    fail if the table in FILE is not what is printed
    python scripts/contrast_table.py --write FILE    put the table in FILE

The palette is read from `crates/solidify-gui/src/theme.rs` (through `readme_images.read_theme`
and a few patterns for the model colour), and every pair is measured the way the tests of
`theme.rs` measure it (WCAG 2.x: the relative luminance of the colours in sRGB, a translucent
colour first laid over what is behind it in the same colour space as the window blends). The tests
of `theme.rs` are what fails when a pair is too weak; this script writes down what the numbers
are, for `doc/visual-identity.md`, whose table sits between

    <!-- contrast:begin -->  and  <!-- contrast:end -->

and is checked by `scripts/test_contrast_table.py`, so that a change of the palette cannot leave
the note behind. Python 3.6 or later, standard library only.
"""

import argparse
import re
import sys
from pathlib import Path

from readme_images import THEME, read_theme

ROOT = Path(__file__).resolve().parent.parent
NOTE = ROOT / "doc" / "visual-identity.md"
BEGIN = "<!-- contrast:begin -->"
END = "<!-- contrast:end -->"

# The limits (WCAG 2.x): text, faint text, and marks, lines and the edge of a control.
BODY, FAINT, GRAPHIC = 4.5, 3.0, 3.0
INK = (0x0A, 0x0A, 0x09)
WHITE = (255, 255, 255)
# How much of the pill is left under a press, and how much of its colour a busy button keeps.
PRESSED, BUSY = 0.14, 0.75


def channels(colour):
    """(r, g, b) of a (#rrggbb, opacity) pair of `read_theme`."""
    value = colour[0]
    return tuple(int(value[i : i + 2], 16) for i in (1, 3, 5))


def over(top, alpha, under):
    """`top` with opacity `alpha` laid over `under`, channel by channel in gamma space."""
    return tuple(round(t * alpha + u * (1.0 - alpha)) for t, u in zip(top, under))


def luminance(rgb):
    def linear(byte):
        c = byte / 255.0
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4

    r, g, b = (linear(c) for c in rgb)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(a, b):
    la, lb = luminance(a), luminance(b)
    return (max(la, lb) + 0.05) / (min(la, lb) + 0.05)


def palettes(path=THEME):
    """{"dark": {...}, "light": {...}}: every colour of the palette as (r, g, b, opacity) except
    `model`, which is (r, g, b) of 0 to 255 from its channels of 0 to 1."""
    theme = read_theme(path)
    source = Path(path).read_text(encoding="utf-8")
    found = {}
    for mode in ("dark", "light"):
        palette = {name: channels(colour) + (colour[1],) for name, colour in theme[mode].items()}
        block = re.search(r"static %s: Palette = Palette \{(.*?)\n\};" % mode.upper(), source, re.S).group(1)
        model = re.search(r"^\s+model: \[([0-9.]+), ([0-9.]+), ([0-9.]+)\],\s*$", block, re.M)
        palette["model"] = tuple(round(float(c) * 255) for c in model.groups())
        found[mode] = palette
    return found


def surfaces(p):
    """{name: (r, g, b)} of what text and marks sit on, as it looks on the screen."""
    rgb = lambda name: p[name][:3]
    glass, alpha = rgb("glass"), p["glass"][3]
    glass_top = over(glass, alpha, rgb("stage_top"))
    wash, wash_alpha = rgb("accent_soft"), p["accent_soft"][3]
    shadow = tuple(round(c * 0.30) for c in p["model"])
    return {
        "canvas": rgb("canvas"),
        "glass over the top of the stage": glass_top,
        "glass over the bottom of the stage": over(glass, alpha, rgb("stage_bottom")),
        "glass over the model": over(glass, alpha, p["model"]),
        "glass over the model in shadow": over(glass, alpha, shadow),
        "popup": rgb("popup"),
        "field": rgb("field"),
        "field under the pointer": rgb("field_hover"),
        "glass with the wash of the accent": over(wash, wash_alpha, glass_top),
        "popup with the wash of the accent": over(wash, wash_alpha, rgb("popup")),
    }


def panels(p):
    """The surfaces of a panel, a card or a menu: where a status line, a link or the main button is."""
    return {
        name: colour
        for name, colour in surfaces(p).items()
        if (name.startswith("glass over the") and not name.endswith("shadow")) or name == "popup"
    }


def weakest(colour, under):
    """(the lowest contrast of `colour` on the surfaces `under`, the name of that surface)."""
    return min((contrast(colour, rgb), name) for name, rgb in under.items())


def mark(disc):
    """The mark of an icon on a disc: Ink or white, whichever contrasts more (`theme::mark_on`)."""
    return INK if contrast(INK, disc) >= contrast(WHITE, disc) else WHITE


def measure(p):
    """[(what, ratio, where, limit)] for one palette: the weakest case of each kind of pair."""
    rgb = lambda name: p[name][:3]
    every, cards = surfaces(p), panels(p)
    rows = []
    for tone, limit in (("text", BODY), ("text_soft", BODY), ("text_faint", FAINT)):
        ratio, where = weakest(rgb(tone), every)
        rows.append((tone, ratio, where, limit))
    for tone in ("ok", "warn", "error"):
        under = dict(cards, canvas=rgb("canvas"))
        ratio, where = weakest(rgb(tone), under)
        rows.append((f"{tone} as text", ratio, where, BODY))
    for tone in ("ok", "warn", "error"):
        disc = rgb(tone)
        rows.append((f"the mark on {tone}", contrast(mark(disc), disc), "its own disc", GRAPHIC))
    ratio, where = weakest(rgb("accent"), every)
    rows.append(("accent as a line, a ring, the knob", ratio, where, GRAPHIC))
    rows.append(("accent as a link", contrast(rgb("accent"), rgb("popup")), "popup", BODY))
    rows.append(("on_accent on accent", contrast(rgb("on_accent"), rgb("accent")), "the highlighted row, the knob", BODY))
    rows.append(("text on the selection", contrast(rgb("text"), rgb("selection")), "selected text", BODY))
    pressed = lambda c: tuple(round(x * (1.0 - PRESSED)) for x in c)
    fills = [rgb("button"), rgb("button_hover"), pressed(rgb("button")), pressed(rgb("button_hover"))]
    ratio, where = min((contrast(rgb("on_button"), f), "the label of the main button, at rest, hovered, pressed") for f in fills)
    rows.append(("main button label", ratio, where, BODY))
    busy = min(contrast(rgb("on_button"), over(rgb("button"), BUSY, under)) for under in cards.values())
    rows.append(("main button label while busy", busy, "the button over a panel", BODY))
    ratio, where = weakest(rgb("button_edge"), cards)
    rows.append(("edge of the main button", ratio, where, GRAPHIC))
    stage = (rgb("stage_top"), rgb("stage_bottom"))
    lit, dark = p["model"], tuple(round(c * 0.30) for c in p["model"])
    rows.append(("the model, lit", min(contrast(lit, s) for s in stage), "the ends of the stage", GRAPHIC))
    rows.append(("the model, in shadow", min(contrast(dark, s) for s in stage), "the ends of the stage", 1.5))
    return rows


def hexes(p):
    def hx(rgb):
        return "#%02X%02X%02X" % tuple(rgb)

    return [(name, hx(rgb)) for name, rgb in surfaces(p).items()]


def table(path=THEME):
    """The Markdown of the note: the surfaces and the weakest case of every kind of pair."""
    found = palettes(path)
    out = ["| Pair (the weakest case) | Limit | Dark | Light |", "|---|---|---|---|"]
    dark, light = measure(found["dark"]), measure(found["light"])
    for (what, a, where_a, limit), (_, b, where_b, _) in zip(dark, light):
        out.append(f"| {what} | {limit:g} | **{a:.2f}** ({where_a}) | **{b:.2f}** ({where_b}) |")
    out += ["", "| Surface | Dark | Light |", "|---|---|---|"]
    for (name, a), (_, b) in zip(hexes(found["dark"]), hexes(found["light"])):
        out.append(f"| {name} | `{a}` | `{b}` |")
    return "\n".join(out)


def block(text):
    """(start, end) of what lies between the markers of `text`."""
    start, end = text.find(BEGIN), text.find(END)
    if start < 0 or end < start:
        raise SystemExit(f"the note needs {BEGIN} and then {END}")
    return start + len(BEGIN), end


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--check", type=Path, metavar="FILE", help="fail if the table in FILE is out of date")
    parser.add_argument("--write", type=Path, metavar="FILE", help="put the table in FILE")
    parser.add_argument("--theme", type=Path, default=THEME, help="the palette (theme.rs)")
    args = parser.parse_args(argv)
    printed = "\n" + table(args.theme) + "\n"
    if args.check or args.write:
        path = args.check or args.write
        text = path.read_text(encoding="utf-8")
        start, end = block(text)
        if args.check:
            if text[start:end] != printed:
                print(f"{path}: the contrast table is out of date: run `python scripts/contrast_table.py --write {path}`", file=sys.stderr)
                return 1
            print(f"{path}: the contrast table is up to date")
            return 0
        path.write_bytes((text[:start] + printed + text[end:]).encode("utf-8"))
        print(f"{path}: contrast table written")
        return 0
    print(table(args.theme))
    return 0


if __name__ == "__main__":
    sys.exit(main())
