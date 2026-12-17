#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Draws the timeline of the Roadmap section of README.md: `doc/roadmap/timeline-light.svg`
and `doc/roadmap/timeline-dark.svg`.

The roadmap is four stages in a row, with no dates: today, the next stage, the one after it
and the last one, eventually. Three themes run through them, each with its own colour of the
window and its own shape, so that the colour is never the only thing that tells them apart:
the model (recognition and the quality of the STEP file), the files (formats and what each
one carries) and the systems (Windows, Linux, macOS). A theme with nothing in a stage leaves
that cell empty.

What the picture says is in `STAGES` below, in ONE place; to change the plan edit it, run

    python scripts/make_roadmap.py

and commit the pictures with it. The README keeps the same words as the `alt` text of the
picture (`alt_text()` writes them), and a test fails when they differ. To check that nothing
was forgotten (exit status 1 when a picture is out of date, 2 when the palette cannot be
read or a phrase does not fit, 0 when all is well):

    python scripts/make_roadmap.py --check

The pictures are drawn with the standard library only, in the look of the Status bars
(`readme_images.py`): the palette of the window read from `crates/solidify-gui/src/theme.rs`, a
card of the popup colour with a hairline edge, and the dark and the light version that the
README chooses with `<picture>`. The text is `<text>`, not outlines: an SVG shown through `<img>`
cannot load a font, so the reader's own font draws it (the stack starts with the font of the
window, Open Sans). The columns are as wide as the longest phrase in them needs plus 15% of
slack, counted with the widths of the table below (for each character the widest of three
common sans-serif fonts), and the generator refuses a phrase that does not fit.

Python 3.6 or later, standard library only; the output is the same on every run.
"""

import argparse
import html
import sys
from pathlib import Path

from make_status import _read, _shown, _write
from readme_images import MODES, THEME, StatusError, check_safe, number, paint, read_theme

ROOT = Path(__file__).resolve().parent.parent
FOLDER = ROOT / "doc" / "roadmap"

# --- what the picture says --------------------------------------------------------

# The themes: key, name, what it covers, the colour of the window it takes, its shape.
THEMES = (
    ("model", "The model", "recognition, STEP quality", "accent", "circle"),
    ("files", "The files", "formats, features", "ok", "square"),
    ("systems", "The systems", "Windows, Linux, macOS", "warn", "diamond"),
)

# The stages, left to right: title, a line under it, and the phrases of each theme. Short
# phrases (about 30 characters), at most five to a cell, plain ASCII.
STAGES = (
    (
        "Today (0.1.0)",
        "First release",
        {
            "model": ("Real faces",),
            "files": ("STL in, STEP out",),
            "systems": ("Windows, Linux, macOS",),
        },
    ),
    (
        "Next",
        "Refine the model",
        {
            "model": ("More real faces", "Smaller STEP files", "A second CAD tried"),
        },
    ),
    (
        "Then",
        "More files and systems",
        {
            "files": ("3MF and OBJ done right", "Several objects", "More formats and features"),
            "systems": ("Real Macs, more Linux", "Windows checks"),
        },
    ),
    (
        "Last",
        "Eventually",
        {"files": ("Other export formats",)},
    ),
)

# --- the widths of the text -------------------------------------------------------

FONT = "Open Sans, Segoe UI, Helvetica Neue, Arial, sans-serif"

# Advance widths in thousandths of an em of the printable ASCII characters (space to ~): for
# each character the widest of DejaVu Sans, Liberation Sans (Arial's) and Open Sans, read
# from the font files, regular and semibold-or-bold. No other character is allowed.
_REGULAR = (
    "318 401 460 838 636 950 780 275 390 390 551 838 318 361 318 367 636 636 636 636 636 636 636 636 636 636 337 "
    "337 838 838 838 556 1015 684 686 722 770 667 611 778 752 295 500 667 557 899 753 787 667 787 722 667 611 732 "
    "684 989 685 667 685 390 367 390 838 556 500 613 635 550 635 615 352 635 634 278 278 579 278 974 634 612 635 "
    "635 411 521 392 634 592 818 592 592 525 636 549 636 838"
).split()
_BOLD = (
    "348 456 521 838 696 1002 872 306 457 457 548 838 380 415 380 390 696 696 696 696 696 696 696 696 696 696 400 "
    "400 838 838 838 611 1000 774 762 734 830 683 683 821 837 372 556 775 637 995 837 850 733 850 770 720 682 812 "
    "774 1103 771 724 725 457 390 457 838 556 500 675 716 593 716 678 435 716 712 343 343 665 343 1042 712 687 716 "
    "716 493 595 478 712 652 924 645 652 582 712 550 712 838"
).split()


def text_width(text, size, bold=False):
    """The width of `text` in units at font size `size`, as wide as any of the three fonts."""
    table = _BOLD if bold else _REGULAR
    if not all(" " <= ch <= "~" for ch in text):
        raise StatusError(f"the text {text!r} has a character that is not plain ASCII")
    return sum(int(table[ord(ch) - 32]) for ch in text) * size / 1000


# --- the layout -------------------------------------------------------------------

WIDTH = 860
MARGIN, GAP = 20, 10  # of the card, between the columns
SLACK = 1.15  # every text has at least 15% of room to spare
ITEM, TITLE = 12, 14  # font sizes: a phrase and a note, a stage
INDENT = 16  # the mark of a phrase and the space after it
PITCH = 17  # a row of phrases
AXIS_Y, TITLE_Y, NOTE_Y = 20, 48, 65
LANES_Y, LANE_PAD = 77, 7
LEGEND_GAP = 18  # between the entries of the legend


def validate():
    """Raises StatusError unless every stage is written in the form this file draws."""
    keys = [theme[0] for theme in THEMES]
    for title, _, cells in STAGES:
        unknown = [key for key in cells if key not in keys]
        if unknown:
            raise StatusError(f"stage {title!r}: unknown theme {unknown[0]!r}; the themes are {', '.join(keys)}")
        for items in cells.values():
            if not items or len(items) > 5:
                raise StatusError(f"stage {title!r}: a cell has from 1 to 5 phrases")


def columns():
    """[(x, width)] of the stages: each as wide as its longest text needs, the rest shared."""
    needs = []
    for title, note, cells in STAGES:
        need = max(SLACK * text_width(title, TITLE, True), SLACK * text_width(note, ITEM))
        for items in cells.values():
            for item in items:
                need = max(need, INDENT + SLACK * text_width(item, ITEM))
        needs.append(need)
    room = WIDTH - 2 * MARGIN - GAP * (len(needs) - 1)
    spare = room - sum(needs)
    if spare < 0:
        raise StatusError(
            f"the stages need {number(sum(needs))} units of width and the picture has {room}: shorten a phrase"
        )
    result, x = [], MARGIN
    for need in needs:
        width = need + spare / len(needs)
        result.append((x, width))
        x += width + GAP
    return result


def legend():
    """[(x, bold name, rest)] of the entries of the legend, left to right."""
    entries, x = [], MARGIN
    for _, name, gloss, _, _ in THEMES:
        rest = f": {gloss}"
        entries.append((x, name, rest))
        x += INDENT + SLACK * (text_width(name, ITEM, True) + text_width(rest, ITEM)) + LEGEND_GAP
    if x - LEGEND_GAP > WIDTH - MARGIN:
        raise StatusError("the legend does not fit in the width of the picture: shorten a name")
    return entries


def lanes():
    """[(key, top, rows)] of the themes that have a phrase, top to bottom."""
    result, y = [], LANES_Y
    for key, *_ in THEMES:
        rows = max(len(cells.get(key, ())) for _, _, cells in STAGES)
        if rows:
            result.append((key, y, rows))
            y += rows * PITCH + 2 * LANE_PAD
    return result, y


# --- the words --------------------------------------------------------------------


def alt_text():
    """The picture in words: the `alt` of the README and the `<desc>` of the SVG."""
    names = ", ".join(f"the {key} ({gloss})" for key, _, gloss, _, _ in THEMES)
    parts = [f"Roadmap in four stages, with no dates, and three themes: {names}."]
    for title, note, cells in STAGES:
        parts.append(f"{title}, {note[0].lower() + note[1:]}.")
        for key, *_ in THEMES:
            if key in cells:
                parts.append(f"{key.capitalize()}: {'; '.join(cells[key])}.")
    return " ".join(parts)


# --- the drawing ------------------------------------------------------------------


def _palette(theme, mode):
    palette = theme[mode]
    needed = ("popup", "hairline", "text", "text_soft", "text_faint", "accent", "ok", "warn")
    missing = [name for name in needed if name not in palette]
    if missing:
        raise StatusError(f"the {mode} palette has no usable {', '.join(missing)}")
    return palette


def _mark(shape, cx, cy, colour):
    """A small mark, a circle, a square or a diamond, about 8 units across."""
    fill = paint(colour)
    if shape == "circle":
        return f'<circle cx="{number(cx)}" cy="{number(cy)}" r="4"{fill}/>'
    if shape == "square":
        return f'<rect x="{number(cx - 3.5)}" y="{number(cy - 3.5)}" width="7" height="7" rx="1.2"{fill}/>'
    return f'<path d="M{number(cx - 5)} {number(cy)}l5 -5 5 5 -5 5z"{fill}/>'


def _line(y, colour):
    """A hairline across the card, centred on the half unit so that it is one sharp pixel."""
    return f'<line x1="{MARGIN}" y1="{y + 0.5}" x2="{WIDTH - MARGIN}" y2="{y + 0.5}"{paint(colour, "stroke")}/>'


def timeline_svg(theme, mode):
    """The timeline in one look (`mode` is "dark" or "light")."""
    validate()
    p = _palette(theme, mode)
    radius = theme["radius"]["CONTROL_RADIUS"]
    cols = columns()
    lane_rows, lanes_end = lanes()
    height = lanes_end + 36
    themes = {key: (colour, shape) for key, _, _, colour, shape in THEMES}

    # The card and the axis: a line with an arrow, a filled disc for today, rings for the rest.
    body = [
        f'<rect x=".5" y=".5" width="{WIDTH - 1}" height="{height - 1}" rx="{radius}"{paint(p["popup"])}'
        f'{paint(p["hairline"], "stroke")}/>',
        f'<line x1="{MARGIN}" y1="{AXIS_Y}" x2="{WIDTH - MARGIN - 8}" y2="{AXIS_Y}" stroke-width="2"'
        f'{paint(p["text_faint"], "stroke")}/>',
        f'<path d="M{WIDTH - MARGIN - 10} {AXIS_Y - 5}L{WIDTH - MARGIN} {AXIS_Y}L{WIDTH - MARGIN - 10} {AXIS_Y + 5}z"'
        f'{paint(p["text_faint"])}/>',
    ]
    for index, (x, _) in enumerate(cols):
        cx = number(x + 6)
        if index == 0:
            body.append(f'<circle cx="{cx}" cy="{AXIS_Y}" r="6"{paint(p["accent"])}/>')
        else:
            body.append(
                f'<circle cx="{cx}" cy="{AXIS_Y}" r="5" stroke-width="2"{paint(p["popup"])}'
                f'{paint(p["accent"], "stroke")}/>'
            )

    # The title and the line under it of every stage.
    titles, notes = [], []
    for (x, _), (title, note, _) in zip(cols, STAGES):
        titles.append(f'<text x="{number(x)}" y="{TITLE_Y}">{html.escape(title, quote=False)}</text>')
        notes.append(f'<text x="{number(x)}" y="{NOTE_Y}">{html.escape(note, quote=False)}</text>')
    body.append(f'<g font-size="{TITLE}" font-weight="600"{paint(p["text"])}>' + "".join(titles) + "</g>")
    body.append(f'<g{paint(p["text_soft"])}>' + "".join(notes) + "</g>")

    # The lanes: a hairline above each, the phrases of every stage with the mark of the theme.
    for key, top, rows in lane_rows:
        colour, shape = themes[key]
        body.append(_line(top, p["hairline"]))
        marks, phrases = [], []
        for (x, _), (_, _, cells) in zip(cols, STAGES):
            for row, item in enumerate(cells.get(key, ())):
                baseline = top + LANE_PAD + row * PITCH + 12
                marks.append(_mark(shape, x + 5, baseline - 4, p[colour]))
                phrases.append(f'<text x="{number(x + INDENT)}" y="{baseline}">{html.escape(item, quote=False)}</text>')
        body.append("".join(marks))
        body.append(f'<g{paint(p["text"])}>' + "".join(phrases) + "</g>")

    # The legend: what each mark is.
    body.append(_line(lanes_end, p["hairline"]))
    base = lanes_end + 22
    for (x, name, rest), (_, _, _, colour, shape) in zip(legend(), THEMES):
        body.append(_mark(shape, x + 5, base - 4, p[colour]))
        body.append(
            f'<text x="{number(x + INDENT)}" y="{base}"{paint(p["text_soft"])}>'
            f'<tspan font-weight="600"{paint(p["text"])}>{html.escape(name, quote=False)}</tspan>'
            f"{html.escape(rest, quote=False)}</text>"
        )

    words = html.escape(alt_text(), quote=False)
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{height}" viewBox="0 0 {WIDTH} {height}" '
        f'role="img" aria-label="Roadmap: four stages, no dates" font-family="{FONT}" font-size="{ITEM}">\n'
        f"<title>Roadmap</title>\n<desc>{words}</desc>\n" + "\n".join(body) + "\n</svg>\n"
    )


def picture_file(mode):
    return f"timeline-{mode}.svg"


def expected_images(theme):
    """{file name: SVG text} of the two pictures, each checked to be well-formed, small and
    free of scripts and outside references."""
    images = {picture_file(mode): timeline_svg(theme, mode) for mode in MODES}
    for name, svg in images.items():
        check_safe(name, svg)
    return images


# --- the files --------------------------------------------------------------------


def run(folder=FOLDER, check=False, out=print, theme_path=THEME):
    """Rewrites the pictures in `folder`, or (with `check`) only compares them. Returns how
    many were out of date (without `check` they have just been rewritten or removed)."""
    folder = Path(folder)
    images = expected_images(read_theme(theme_path))
    stale = []  # (path, reason, new text or None to delete)
    for name, svg in sorted(images.items()):
        current, _ = _read(folder / name)
        if current is None:
            stale.append((folder / name, "missing", svg))
        elif current != svg:
            stale.append((folder / name, "out of date", svg))
    if folder.is_dir():
        for path in sorted(folder.glob("*.svg")):
            if path.name not in images:
                stale.append((path, "no longer used", None))

    if check:
        for path, why, _ in stale:
            out(f"{_shown(path)}: {why}")
        if stale:
            out("A picture of the roadmap is out of date: run `python scripts/make_roadmap.py` and commit the result.")
        else:
            out("The pictures of the roadmap are up to date.")
        return len(stale)
    for path, why, svg in stale:
        if svg is None:
            path.unlink()
            out(f"removed {_shown(path)} ({why})")
        else:
            _write(path, svg)
            out(f"wrote {_shown(path)} ({why})")
    if not stale:
        out("Nothing to do: the pictures of the roadmap are up to date.")
    return len(stale)


def main(argv=None):
    parser = argparse.ArgumentParser(description="Draw the timeline of the Roadmap section of README.md.")
    parser.add_argument("--check", action="store_true", help="change nothing; exit 1 if a picture is out of date")
    parser.add_argument("--folder", default=str(FOLDER), help="where the pictures go (default: doc/roadmap)")
    parser.add_argument("--theme", default=str(THEME), help="the palette of the window (theme.rs)")
    args = parser.parse_args(argv)
    try:
        stale = run(args.folder, args.check, theme_path=args.theme)
    except StatusError as error:
        print(f"make_roadmap.py: error: {error}", file=sys.stderr)
        return 2
    # A rewrite that changed something is a success; only --check fails on a difference.
    return 1 if args.check and stale else 0


if __name__ == "__main__":
    sys.exit(main())
