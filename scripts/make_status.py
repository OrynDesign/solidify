#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Builds the Status section of README.md, its pictures and doc/status.md from
doc/status.json.

The project status (how well each file format is supported, on which systems
Solidify runs, what has been checked and how) lives in ONE file, `doc/status.json`.
This script turns it into

  - the block of `README.md` between `<!-- status:begin -->` and
    `<!-- status:end -->`: the Input, Output and OS tables, each item with a progress
    bar (a percentage) and a short text (a format may list `parts`, such as the surface
    kinds a STEP file carries, each with a level of its own);
  - `doc/status.md`: the verification checks, and the rule that turns a level into a
    percentage, with the criteria of every level;
  - the pictures, drawn here with the standard library only, so they show in a
    private repository and need no service: `doc/status/bar-<percent>-<mode>.svg`
    (the progress bars), `doc/status/dot-<tone>-<mode>.svg` (the dot of a check) and
    the banner at the top of the README, `doc/readme/banner-<mode>.svg`. They are
    drawn by `readme_images.py` with the palette of the window
    (`crates/solidify-gui/src/theme.rs`), the logo and the outlines of
    `scripts/wordmark.json` (made by `scripts/make_wordmark.py`, only needed when
    the words or digits change). The README picks the dark or the light version
    with `<picture>`.

The percentage of an item is the `percent` of its level in `scales` of the data file:
no number is written by hand anywhere else. To change the status: edit
`doc/status.json`, run

    python scripts/make_status.py

and commit the files together. To check that nothing was forgotten (exit status 1
when the README, the page or a picture is out of date, 2 when the data or the README
markers are unusable, 0 when all is well):

    python scripts/make_status.py --check

Python 3.6 or later, standard library only. The output is the same on every run
(no dates, no clock), so `--check` can be used by a hook or a workflow later.
"""

import argparse
import html
import json
import os
import re
import sys
from pathlib import Path

from readme_images import (
    BAR_H, BAR_W, LOGO, MODES, THEME, TONES, WORDMARK, StatusError, banners, bar_file, bar_svg,
    check_safe, dot_file, dot_svg, read_theme,
)

ROOT = Path(__file__).resolve().parent.parent
DATA = ROOT / "doc" / "status.json"
README = ROOT / "README.md"
# The folder that holds the pictures (`readme/`: the banner, `status/`: bars and dots)
# and the page `status.md`.
IMAGES = ROOT / "doc"
FOLDERS = ("readme", "status")
PAGE = "status.md"

BEGIN = "<!-- status:begin -->"
END = "<!-- status:end -->"

KEY = re.compile(r"^[a-z0-9]+(-[a-z0-9]+)*$")
DIRECTIONS = ("in", "out")
SCALES = ("format", "system", "check")


# --- the data -----------------------------------------------------------------


def _object(value, where, required, optional, errors):
    """True if `value` is an object with exactly the allowed keys."""
    if not isinstance(value, dict):
        errors.append(f"{where}: must be an object")
        return False
    for key in required:
        if key not in value:
            errors.append(f"{where}: missing '{key}'")
    for key in value:
        if key not in required and key not in optional:
            errors.append(f"{where}: unknown key '{key}'")
    return True


def _text(obj, key, where, errors):
    """Checks a one-line text field if it is there."""
    if key not in obj:
        return
    value = obj[key]
    if not isinstance(value, str) or not value.strip():
        errors.append(f"{where}.{key}: must be a non-empty text")
    elif any(ord(c) < 32 for c in value):
        errors.append(f"{where}.{key}: must be one line (no line breaks or tabs)")


def _validate_scale(name, scale, errors):
    """Checks one scale; returns its level keys. The levels of the format and system
    scales carry the percentage of the item, those of the check scale a tone."""
    where = f"scales.{name}"
    if not _object(scale, where, ("about", "levels"), (), errors):
        return []
    _text(scale, "about", where, errors)
    levels = scale.get("levels")
    if not isinstance(levels, list) or len(levels) < 2:
        errors.append(f"{where}.levels: must be a list of at least two levels")
        return []
    extra = "tone" if name == "check" else "percent"
    optional = ("name_out",) if name == "format" else ()
    keys, last = [], -1
    for i, level in enumerate(levels):
        here = f"{where}.levels[{i}]"
        if not _object(level, here, ("key", "name", "means", extra), optional, errors):
            continue
        for field in ("key", "name", "name_out", "means"):
            _text(level, field, here, errors)
        key = level.get("key")
        if isinstance(key, str):
            if not KEY.match(key):
                errors.append(f"{here}.key: use lower-case letters, digits and hyphens")
            if key in keys:
                errors.append(f"{here}.key: '{key}' is used twice in this scale")
            keys.append(key)
        if name == "check":
            if level.get("tone") not in TONES:
                errors.append(f"{here}.tone: must be one of {', '.join(TONES)}")
        else:
            percent = level.get("percent")
            if isinstance(percent, bool) or not isinstance(percent, int) or not 0 <= percent <= 100:
                errors.append(f"{here}.percent: must be a whole number from 0 to 100")
            elif percent <= last:
                errors.append(f"{here}.percent: {percent} must be above the level before it ({last})")
            else:
                last = percent
    return keys


def _validate_parts(parts, where, level_of, errors):
    """The parts of a format (the surface kinds a STEP file carries): each has a level of
    its own in the format scale, so its percentage follows the same rule."""
    if parts is None:
        return
    if not isinstance(parts, list) or not parts:
        errors.append(f"{where}: must be a list with at least one entry")
        return
    seen = set()
    for i, part in enumerate(parts):
        here = f"{where}[{i}]"
        if not _object(part, here, ("name", "level"), ("today",), errors):
            continue
        for field in ("name", "today"):
            _text(part, field, here, errors)
        level_of(part, "level", "format", here)
        if part.get("name") in seen:
            errors.append(f"{here}: {part.get('name')} is listed twice")
        seen.add(part.get("name"))


def validate(data):
    """Returns the list of problems found in the data (empty when it is usable)."""
    errors = []
    if not _object(data, "status", ("as_of", "formats", "systems", "checks", "scales"), ("_help",), errors):
        return errors
    _text(data, "as_of", "status", errors)

    scales = data.get("scales")
    keys = {}
    if _object(scales, "scales", SCALES, (), errors):
        for name in SCALES:
            keys[name] = _validate_scale(name, scales[name], errors)

    def level_of(obj, field, scale, where):
        key = obj.get(field)
        if key is not None and key not in keys.get(scale, []) and keys.get(scale):
            errors.append(f"{where}.{field}: '{key}' is not in scales.{scale}: {', '.join(keys[scale])}")

    def listed(name):
        items = data.get(name)
        if not isinstance(items, list) or (name != "checks" and not items):
            what = "a list" if name == "checks" else "a list with at least one entry"
            errors.append(f"{name}: must be {what}")
            return []
        return items

    seen = set()
    for i, item in enumerate(listed("formats")):
        where = f"formats[{i}]"
        if not _object(item, where, ("name", "direction", "level"), ("detail", "today", "parts"), errors):
            continue
        for field in ("name", "detail", "today"):
            _text(item, field, where, errors)
        _validate_parts(item.get("parts"), f"{where}.parts", level_of, errors)
        if item.get("direction") not in DIRECTIONS:
            errors.append(f"{where}.direction: must be 'in' or 'out'")
        level_of(item, "level", "format", where)
        ident = (str(item.get("name")), str(item.get("direction")))
        if ident in seen:
            errors.append(f"{where}: {ident[0]} ({ident[1]}) is listed twice")
        seen.add(ident)

    seen = set()
    for i, item in enumerate(listed("systems")):
        where = f"systems[{i}]"
        if not _object(item, where, ("name", "cli", "window"), (), errors):
            continue
        _text(item, "name", where, errors)
        if item.get("name") in seen:
            errors.append(f"{where}: {item.get('name')} is listed twice")
        seen.add(item.get("name"))
        for face in ("cli", "window"):
            if _object(item.get(face), f"{where}.{face}", ("level",), ("note",), errors):
                _text(item[face], "note", f"{where}.{face}", errors)
                level_of(item[face], "level", "system", f"{where}.{face}")

    for i, item in enumerate(listed("checks")):
        where = f"checks[{i}]"
        if _object(item, where, ("name", "state"), ("how",), errors):
            for field in ("name", "how"):
                _text(item, field, where, errors)
            level_of(item, "state", "check", where)
    return errors


def load(path):
    """Reads and validates the data file."""
    try:
        text = Path(path).read_text(encoding="utf-8")
    except OSError as error:
        raise StatusError(f"cannot read {path}: {error}")
    try:
        data = json.loads(text)
    except ValueError as error:
        raise StatusError(f"{path} is not valid JSON: {error}")
    errors = validate(data)
    if errors:
        raise StatusError(f"{path} has {len(errors)} problem(s):\n  " + "\n  ".join(errors))
    return data


# --- the pictures -------------------------------------------------------------


def _levels(data, scale):
    return data["scales"][scale]["levels"]


def _by_key(levels):
    return {level["key"]: (index, level) for index, level in enumerate(levels)}


def level_name(level, direction=None):
    """The name of a level; an output format may have a name of its own (writes)."""
    return level.get("name_out", level["name"]) if direction == "out" else level["name"]


def percents(data):
    """Every percentage the scales give: the progress bars that are needed."""
    found = {level["percent"] for scale in ("format", "system") for level in _levels(data, scale)}
    return sorted(found)


def expected_images(data, theme, logo=LOGO, wordmark=WORDMARK):
    """{"folder/file.svg": SVG text} for every picture the README and the status page
    use; each is checked to be well-formed, small and free of scripts and outside
    references."""
    images = {}
    for mode in MODES:
        for percent in percents(data):
            images[f"status/{bar_file(percent, mode)}"] = bar_svg(percent, theme, mode, wordmark)
        for tone in TONES:
            images[f"status/{dot_file(tone, mode)}"] = dot_svg(tone, theme, mode)
    images.update({f"readme/{file}": svg for file, svg in banners(theme, logo, wordmark).items()})
    for name, svg in images.items():
        check_safe(name, svg)
    return images


# --- the README block and the page -------------------------------------------


def _cell(text):
    return text.replace("|", "\\|")


def _picture(prefix, make_file, alt, size=None):
    """An `<img>` in a `<picture>` that picks the dark or the light file (relative
    paths, nothing external)."""
    box = f' width="{size[0]}" height="{size[1]}"' if size else ""
    return (
        f'<picture><source media="(prefers-color-scheme: dark)" srcset="{prefix}/{make_file("dark")}">'
        f'<img src="{prefix}/{make_file("light")}" alt="{html.escape(alt)}"{box}></picture>'
    )


def _bar(prefix, percent, alt):
    return _picture(prefix, lambda mode: bar_file(percent, mode), alt, (BAR_W, BAR_H))


def _dot(prefix, tone):
    return _picture(prefix, lambda mode: dot_file(tone, mode), "", (14, 14))


def _rows(data, direction, prefix):
    """The table of the formats that go `direction` ("in" or "out"): the bar, the name of
    the level and what it means today share one cell, so that the bar has room."""
    levels = _by_key(_levels(data, "format"))
    out = ["| Format | Support |", "|---|---|"]
    for item in data["formats"]:
        if item["direction"] != direction:
            continue
        _, level = levels[item["level"]]
        kind = "input" if direction == "in" else "output"
        label = f"**{item['name']}**" + (f" ({item['detail']})" if "detail" in item else "")
        alt = f"{item['name']} {kind}: {level['percent']}%"
        out.append(_row(prefix, label, alt, level, direction, item.get("today")))
        for part in item.get("parts", []):
            _, kind_level = levels[part["level"]]
            alt = f"{item['name']} {kind}, {part['name']}: {kind_level['percent']}%"
            out.append(_row(prefix, "&emsp;" + part["name"], alt, kind_level, direction, part.get("today")))
    return out


def _row(prefix, label, alt, level, direction, today):
    support = f"{_bar(prefix, level['percent'], alt)}<br><b>{level_name(level, direction)}</b>"
    if today:
        support += f": {today}"
    return f"| {_cell(label)} | {_cell(support)} |"


def _systems(data, prefix):
    levels = _by_key(_levels(data, "system"))
    out = ["| System | Command line | Window |", "|---|---|---|"]
    for item in data["systems"]:
        cells = []
        for face, what in (("cli", "command line"), ("window", "window")):
            entry = item[face]
            _, level = levels[entry["level"]]
            cell = _bar(prefix, level["percent"], f"{item['name']} {what}: {level['percent']}%")
            cell += f"<br><sub><b>{level['name']}</b>" + (f": {entry['note']}" if "note" in entry else "") + "</sub>"
            cells.append(_cell(cell))
        out.append(f"| **{_cell(item['name'])}** | {cells[0]} | {cells[1]} |")
    return out


def _summary(checks, by_key):
    """"Verification: 5 of 8 checks done, 1 partly, 2 not yet" (the last state of the
    scale counts as done)."""
    states = list(by_key)
    counts = {key: 0 for key in states}
    for item in checks:
        counts[item["state"]] += 1
    top = states[-1]
    rest = ", ".join(
        f"{counts[key]} {by_key[key][1]['name']}" for key in reversed(states[:-1]) if counts[key]
    )
    text = f"**Verification: {counts[top]} of {len(checks)} checks {by_key[top][1]['name']}**"
    return text + (f", {rest}." if rest else ".")


def render_block(data, prefix, page):
    """The README block, markers included, as text with `\\n` line ends. `prefix` is the
    path of the folder of the pictures as the README writes it (`doc/status`), `page`
    the path of the status page."""
    checks = _by_key(_levels(data, "check"))
    out = [
        BEGIN,
        "<!-- Generated by `scripts/make_status.py` from `doc/status.json`: "
        "edit the data file, not this block. -->",
        "",
        f"*As of {data['as_of']}. Each bar is the score of the item as a percentage, taken from its "
        "level; the rule is on the [status page](" + page + ").*",
    ]
    for direction, title in (("in", "Input"), ("out", "Output")):
        if any(item["direction"] == direction for item in data["formats"]):
            out += ["", f"### {title}", ""] + _rows(data, direction, prefix)
    out += ["", "### OS", ""] + _systems(data, prefix)
    out += ["", f"{_summary(data['checks'], checks)} The checks, and how the percentages are given: "
            f"[status in detail]({page}).", END]
    return "\n".join(out) + "\n"


def render_page(data, prefix, readme):
    """`doc/status.md`: the verification checks and the rule behind the percentages.
    `prefix` is the path of the folder of the pictures as the page writes it, `readme`
    the path of the README."""
    checks = _by_key(_levels(data, "check"))
    out = [
        "<!-- Generated by `scripts/make_status.py` from `doc/status.json`: "
        "edit the data file, not this page. -->",
        "# Status in detail",
        "",
        f"As of {data['as_of']}. The summary, with a bar for every item, is in the "
        f"[README]({readme}#status).",
        "",
        "## Verification",
        "",
        _summary(data["checks"], checks),
        "",
        "| Check | State | How, where and by whom |",
        "|---|---|---|",
    ]
    for item in data["checks"]:
        _, state = checks[item["state"]]
        cell = f"{_dot(prefix, state['tone'])} {state['name']}"
        out.append(f"| {_cell(item['name'])} | {_cell(cell)} | {_cell(item.get('how', ''))} |")

    scales = data["scales"]
    out += [
        "",
        "## How the percentages are given",
        "",
        "The percentage of an item is the one of its level: `percent` of the level in `scales` of "
        "[`doc/status.json`](status.json). It is not written anywhere else; to use other steps, "
        "change that table and run `python scripts/make_status.py`.",
        "",
        f"**File formats.** {scales['format']['about']}",
        "",
        "| Percent | Level | What it takes |",
        "|---|---|---|",
    ]
    for level in scales["format"]["levels"]:
        name = " / ".join(dict.fromkeys([level["name"], level.get("name_out", level["name"])]))
        out.append(f"| {level['percent']}% | {_cell(name)} | {_cell(level['means'])} |")
    out += ["", f"**Systems.** {scales['system']['about']}", ""]
    out += ["| Percent | Level | What it takes |", "|---|---|---|"]
    for level in scales["system"]["levels"]:
        out.append(f"| {level['percent']}% | {_cell(level['name'])} | {_cell(level['means'])} |")
    out += ["", f"**Checks.** {scales['check']['about']}", "", "| State | Meaning |", "|---|---|"]
    for level in scales["check"]["levels"]:
        out.append(f"| {_cell(_dot(prefix, level['tone']) + ' ' + level['name'])} | {_cell(level['means'])} |")
    out += [
        "",
        "To change a score, edit [`doc/status.json`](status.json) and run "
        "`python scripts/make_status.py`; with `--check` the script fails when the README, "
        "this page or a picture is out of date.",
    ]
    return "\n".join(out) + "\n"


def replace_block(readme, block):
    """`readme` with the text from the begin marker to the end marker replaced by `block`."""
    begin = [m.start() for m in re.finditer(re.escape(BEGIN), readme)]
    end = [m.end() for m in re.finditer(re.escape(END), readme)]
    if len(begin) != 1 or len(end) != 1:
        raise StatusError(
            f"README.md must have exactly one {BEGIN} and one {END} line "
            f"(found {len(begin)} and {len(end)}): add them where the block should go"
        )
    if end[0] < begin[0]:
        raise StatusError(f"in README.md {END} comes before {BEGIN}")
    after = readme[end[0] :]
    after = after[1:] if after.startswith("\n") else after
    return readme[: begin[0]] + block + after


# --- the files ----------------------------------------------------------------


def _read(path):
    """The text of a file and its line ending ('\\n' when it has none or the file is new)."""
    try:
        raw = path.read_bytes().decode("utf-8")
    except FileNotFoundError:
        return None, "\n"
    return raw.replace("\r\n", "\n"), "\r\n" if "\r\n" in raw else "\n"


def _write(path, text, newline="\n"):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(text.replace("\n", newline).encode("utf-8"))


def _relative(start, target):
    """The path to `target` as a link written in a file in the folder `start`."""
    return Path(os.path.relpath(str(target), str(start))).as_posix()


def prefix_of(readme_path, images_dir):
    """How the README names the folder of the pictures: relative, with slashes."""
    try:
        relative = Path(images_dir).resolve().relative_to(Path(readme_path).resolve().parent)
    except ValueError:
        raise StatusError(f"the folder of the pictures {images_dir} must be inside the folder of {readme_path}")
    return relative.as_posix()


def run(data_path=DATA, readme_path=README, images_dir=IMAGES, check=False, out=print,
        theme_path=THEME, logo_path=LOGO, wordmark_path=WORDMARK):
    """Rewrites the README block, the status page and the pictures, or (with `check`)
    only compares them. Returns how many files were out of date (without `check` they
    have just been rewritten or removed)."""
    data = load(data_path)
    readme_path, images_dir = Path(readme_path), Path(images_dir)
    images = expected_images(data, read_theme(theme_path), logo_path, wordmark_path)

    stale = []  # (path, reason, new text or None to delete, newline)
    text, newline = _read(readme_path)
    if text is None:
        raise StatusError(f"cannot read {readme_path}")
    prefix = prefix_of(readme_path, images_dir)
    block = render_block(data, prefix + "/status", f"{prefix}/{PAGE}")
    new_text = replace_block(text, block)
    if new_text != text:
        stale.append((readme_path, "the status block is out of date", new_text, newline))
    page_path = images_dir / PAGE
    page = render_page(data, "status", _relative(images_dir, readme_path))
    current, _ = _read(page_path)
    if current is None:
        stale.append((page_path, "missing", page, "\n"))
    elif current != page:
        stale.append((page_path, "out of date", page, "\n"))
    for file, svg in sorted(images.items()):
        current, _ = _read(images_dir / file)
        if current is None:
            stale.append((images_dir / file, "missing", svg, "\n"))
        elif current != svg:
            stale.append((images_dir / file, "out of date", svg, "\n"))
    for folder in FOLDERS:
        if (images_dir / folder).is_dir():
            for path in sorted((images_dir / folder).glob("*.svg")):
                if f"{folder}/{path.name}" not in images:
                    stale.append((path, "no longer used", None, "\n"))

    if check:
        for path, why, _, _ in stale:
            out(f"{_shown(path)}: {why}")
        if stale:
            out("The README, the status page or a picture is out of date: "
                "run `python scripts/make_status.py` and commit the result.")
        else:
            out("The status block, the status page and the pictures are up to date.")
        return len(stale)

    for path, why, content, newline in stale:
        if content is None:
            path.unlink()
            out(f"removed {_shown(path)} ({why})")
        else:
            _write(path, content, newline)
            out(f"wrote {_shown(path)} ({why})")
    if not stale:
        out("Nothing to do: the status block, the status page and the pictures are up to date.")
    return len(stale)


def _shown(path):
    try:
        return Path(path).resolve().relative_to(ROOT).as_posix()
    except ValueError:
        return str(path)


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Render the Status section of README.md, doc/status.md and the pictures "
        "of the README from doc/status.json and the palette of the window."
    )
    parser.add_argument(
        "--check", action="store_true", help="change nothing; exit 1 if something is out of date"
    )
    parser.add_argument("--data", default=str(DATA), help="the data file (default: doc/status.json)")
    parser.add_argument("--readme", default=str(README), help="the README to update (default: README.md)")
    parser.add_argument(
        "--images", default=str(IMAGES), help="the folder with readme/, status/ and status.md (default: doc)"
    )
    parser.add_argument("--theme", default=str(THEME), help="the palette of the window (theme.rs)")
    args = parser.parse_args(argv)
    try:
        stale = run(args.data, args.readme, args.images, args.check, theme_path=args.theme)
    except StatusError as error:
        print(f"make_status.py: error: {error}", file=sys.stderr)
        return 2
    # A rewrite that changed something is a success; only --check fails on a difference.
    return 1 if args.check and stale else 0


if __name__ == "__main__":
    sys.exit(main())
