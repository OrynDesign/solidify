# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""The look of the pictures of the README's Status section: their colours and the SVG files
drawn with them.

GitHub removes CSS and scripts from a README, so the look of the project page can
only come from pictures. They are SVG files committed in `doc/status/`, drawn here, with
the standard library only, from

  - the palette of the window, read from `crates/solidify-gui/src/theme.rs` (the dark
    and the light `Palette` and the corner radius of the controls), so that the page
    and the tool keep one set of colours;
  - the outlines of the digits and of the percent sign, `scripts/wordmark.json` (an SVG
    shown through `<img>` cannot load a font; see `scripts/make_wordmark.py`).

The pictures are the progress bars of the Status section (the percentage is drawn with
the digits of `scripts/wordmark.json`) and the dots that mark a check as done, partly
done or not yet. Every one comes in a dark and a light version, which the README chooses
with `<picture>` and `prefers-color-scheme`. Each carries its own opaque background where
it has text, so it stays readable if the page and the picture disagree about the theme.
`scripts/make_status.py` writes the pictures and checks them (`--check`).

The header of the README is not drawn here: it is the official lockup of the brand,
`brand/solidify-lockup-light.svg` and `brand/solidify-lockup-dark.svg`, as published.
"""

import json
import re
import xml.dom.minidom
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
THEME = ROOT / "crates" / "solidify-gui" / "src" / "theme.rs"
WORDMARK = ROOT / "scripts" / "wordmark.json"

MODES = ("dark", "light")

# What the pictures take from the palette of the window.
COLORS = ("popup", "hairline", "text", "text_faint", "accent", "ok", "warn")
# The tone of a check state and the colour of the window it takes.
TONES = {"ok": "ok", "warn": "warn", "muted": "text_faint"}
RADII = ("CONTROL_RADIUS",)


class StatusError(Exception):
    """The data, the README or a source of the pictures cannot be used."""


# --- the palette of the window --------------------------------------------------


def _hex(value):
    return "#{:06x}".format(int(value, 16))


def _colour(expression, names):
    """(#rrggbb, opacity) of a Rust colour expression of theme.rs, or None."""
    expression = expression.strip()
    found = re.fullmatch(r"rgb\((0x[0-9A-Fa-f]{6})\)", expression)
    if found:
        return _hex(found.group(1)), 1.0
    found = re.fullmatch(r"rgba\((0x[0-9A-Fa-f]{6}),\s*(\d+)\)", expression)
    if found:
        return _hex(found.group(1)), int(found.group(2)) / 255
    found = re.fullmatch(r"Color32::from_black_alpha\((\d+)\)", expression)
    if found:
        return "#000000", int(found.group(1)) / 255
    return names.get(expression)


def read_theme(path=THEME):
    """The colours of the two palettes and the radii, from `theme.rs`:
    {"dark": {name: (#rrggbb, opacity)}, "light": {...}, "radius": {name: points}}."""
    try:
        source = Path(path).read_text(encoding="utf-8")
    except OSError as error:
        raise StatusError(f"cannot read {path}: {error}")
    names = {}
    for found in re.finditer(r"^const (\w+): Color32 = ([^;]+);", source, re.M):
        colour = _colour(found.group(2), names)
        if colour:
            names[found.group(1)] = colour
    theme = {"radius": {}}
    for mode in MODES:
        block = re.search(r"static %s: Palette = Palette \{(.*?)\n\};" % mode.upper(), source, re.S)
        if not block:
            raise StatusError(f"{path}: no `static {mode.upper()}: Palette` found")
        palette = {}
        for field in re.finditer(r"^\s+(\w+): (.+),\s*$", block.group(1), re.M):
            colour = _colour(field.group(2), names)
            if colour:
                palette[field.group(1)] = colour
        missing = [name for name in COLORS if name not in palette]
        if missing:
            raise StatusError(f"{path}: the {mode} palette has no usable {', '.join(missing)}")
        theme[mode] = palette
    for name in RADII:
        found = re.search(r"pub const %s: u8 = (\d+);" % name, source)
        if not found:
            raise StatusError(f"{path}: no `pub const {name}: u8` found")
        theme["radius"][name] = int(found.group(1))
    return theme


def paint(colour, attribute="fill"):
    """` fill="#rrggbb" fill-opacity=".5"` for a (colour, opacity) pair."""
    value, opacity = colour
    text = f' {attribute}="{value}"'
    if opacity < 0.999:
        text += f' {attribute}-opacity="{number(opacity, 2)}"'
    return text


def number(value, places=1):
    return f"{value:.{places}f}".rstrip("0").rstrip(".") or "0"


# --- safety ---------------------------------------------------------------------

_FORBIDDEN = (
    r"<script", r"<image", r"<use\b", r"<foreignObject", r"<a\b", r"xlink:href", r"\bhref=",
    r"@import", r"javascript:", r"\bon[a-z]+=", r"url\(\s*['\"]?(?!#)", r"https?:",
)
MAX_SIZE = 32 * 1024


def check_safe(name, svg):
    """Raises StatusError unless `svg` is well-formed, small, and has no script and no
    reference to anything outside itself (the xmlns declaration is the only address)."""
    try:
        xml.dom.minidom.parseString(svg.encode("utf-8"))
    except Exception as error:  # xml.parsers.expat.ExpatError
        raise StatusError(f"{name} is not well-formed XML: {error}")
    body = svg.replace('xmlns="http://www.w3.org/2000/svg"', "")
    for pattern in _FORBIDDEN:
        if re.search(pattern, body, re.I):
            raise StatusError(f"{name} contains something a README picture must not ({pattern})")
    if len(svg.encode("utf-8")) > MAX_SIZE:
        raise StatusError(f"{name} is larger than {MAX_SIZE} bytes")
    return svg


def _load_wordmark(path=WORDMARK):
    try:
        return json.loads(Path(path).read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        raise StatusError(f"cannot read the digits of the bars, {path}: {error}")


# --- the progress bars and the dots -----------------------------------------------

BAR_W, BAR_H = 190, 24


def bar_file(percent, mode):
    return f"bar-{percent}-{mode}.svg"


def dot_file(tone, mode):
    return f"dot-{tone}-{mode}.svg"


def _number(wordmark, text, size, x, baseline, colour):
    """`text` (digits and "%") as the outlines of the semibold of the window."""
    glyphs = wordmark["glyphs"]
    scale = size / glyphs["units"]
    paths, advance = [], 0
    for ch in text:
        glyph = glyphs["chars"].get(ch)
        if glyph is None:
            raise StatusError(f"scripts/wordmark.json has no outline for {ch!r}: run scripts/make_wordmark.py")
        paths.append(f'<path transform="translate({advance} 0)" d="{glyph["d"]}"/>')
        advance += glyph["advance"]
    return (
        f'<g transform="translate({number(x)} {number(baseline)}) scale({number(scale, 5)})"'
        f"{paint(colour)}>" + "".join(paths) + "</g>"
    )


def bar_svg(percent, theme, mode, wordmark=WORDMARK):
    """A progress bar like the controls of the window: a rounded card of the popup
    colour, a track, the accent filling `percent` of it, and the number."""
    p, radius = theme[mode], min(theme["radius"]["CONTROL_RADIUS"], BAR_H // 2)
    track_x, track_y, track_w, track_h = 10, 9, 118, 6
    fill = track_w * percent / 100
    shapes = (
        f'<rect x=".5" y=".5" width="{BAR_W - 1}" height="{BAR_H - 1}" rx="{radius}"{paint(p["popup"])}'
        f'{paint(p["hairline"], "stroke")}/>'
        f'<rect x="{track_x}" y="{track_y}" width="{track_w}" height="{track_h}" rx="3"{paint(p["hairline"])}/>'
    )
    if percent:
        shapes += (
            f'<rect x="{track_x}" y="{track_y}" width="{number(fill)}" height="{track_h}" rx="3"'
            f'{paint(p["accent"])}/>'
        )
    shapes += _number(_load_wordmark(wordmark), f"{percent}%", 13, 140, 17, p["text" if percent else "text_faint"])
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{BAR_W}" height="{BAR_H}" '
        f'viewBox="0 0 {BAR_W} {BAR_H}" role="img" aria-label="{percent}%">\n'
        f"<title>{percent}%</title>\n{shapes}\n</svg>\n"
    )


def dot_svg(tone, theme, mode):
    """A round dot in the colour the window uses for ok, warnings and what is quiet."""
    colour = theme[mode][TONES[tone]]
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 14 14" '
        'role="img" aria-label="">\n'
        f'<circle cx="7" cy="7" r="5"{paint(colour)}/>\n</svg>\n'
    )
