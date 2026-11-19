#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Builds the icon of the macOS app bundle, solidify.icns, from the logo.

    python scripts/make_icns.py [--out FILE] [--rsvg PATH | --browser PATH]
    python scripts/make_icns.py --check FILE

Inputs: the same three drawings of the logo as `make_icons.py`: the brand mark and the two
simplified ones that it derives from it (the mesh behind the S cannot be read at small sizes):

    brand/solidify-mark.svg                               128 pixels and more
    crates/solidify-gui/assets/icons/solidify-medium.svg   64
    crates/solidify-gui/assets/icons/solidify-small.svg    16 and 32

Output: crates/solidify-gui/assets/icons/solidify.icns (or --out): an ICNS file whose
elements are PNG images, which every macOS since 10.7 reads: the 16 to 512 point sizes
that Finder, the Dock and the app switcher use, at 1x and 2x (so up to 1024 pixels).

    type  pixels            type  pixels
    icp4     16             ic11     32  (16 @2x)
    icp5     32             ic12     64  (32 @2x)
    icp6     64             ic13    256  (128 @2x)
    ic07    128             ic14    512  (256 @2x)
    ic08    256
    ic09    512
    ic10   1024

From 64 pixels up the tile of the logo is 80% of the square (the grid that Apple's icons
keep to, 824 of 1024, so that the icon is not bigger than its neighbours in the Dock; the
drawing has a margin of its own, so the whole drawing is drawn in 84%); the small ones use
the whole square. The renderer is `rsvg-convert` (librsvg: `apt install
librsvg2-bin`, `brew install librsvg`), else a headless Chromium (Edge or Chrome), the way
`make_icons.py` does it. Both need Pillow (`pip install pillow`) to centre the logo.

`--check FILE` reads an ICNS file back and checks its header, its elements and the size of
every image: it is what the tests of the window do too (`src/macos.rs`).
"""

import argparse
import io
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ICONS = ROOT / "crates" / "solidify-gui" / "assets" / "icons"
LARGE = ROOT / "brand" / "solidify-mark.svg"
MEDIUM = ICONS / "solidify-medium.svg"
SMALL = ICONS / "solidify-small.svg"

# (element type, pixels), in the order they are written.
ELEMENTS = [
    ("icp4", 16),
    ("icp5", 32),
    ("icp6", 64),
    ("ic07", 128),
    ("ic08", 256),
    ("ic09", 512),
    ("ic10", 1024),
    ("ic11", 32),
    ("ic12", 64),
    ("ic13", 256),
    ("ic14", 512),
]
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
# The part of the square the drawing fills from 64 pixels up: the tile is 999.9 of the 1048
# units of the drawing, and it must be 824 of the 1024 of the square (Apple's grid).
FILL = 0.84


def drawing(pixels):
    """The drawing of the logo that reads best at this size."""
    if pixels <= 32:
        return SMALL
    return MEDIUM if pixels <= 64 else LARGE


def inner(pixels):
    """The side of the logo inside a square of `pixels`."""
    return pixels if pixels <= 32 else round(pixels * FILL)


def pad(logo, pixels):
    """`logo` (a Pillow image of side inner(pixels)) centred in a transparent square, as
    PNG bytes."""
    from PIL import Image

    canvas = Image.new("RGBA", (pixels, pixels), (0, 0, 0, 0))
    margin = (pixels - logo.size[0]) // 2
    canvas.paste(logo, (margin, margin), logo)
    out = io.BytesIO()
    canvas.save(out, "PNG")
    return out.getvalue()


def render_rsvg(rsvg, pixels):
    """The logo at `pixels` as PNG bytes, drawn by rsvg-convert."""
    from PIL import Image

    side = inner(pixels)
    with tempfile.TemporaryDirectory() as work:
        png = Path(work) / "logo.png"
        subprocess.run(
            [rsvg, "-w", str(side), "-h", str(side), "-o", str(png), str(drawing(pixels))],
            check=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=120,
        )
        return pad(Image.open(png).convert("RGBA"), pixels)


def render_browser(browser, pixels, cache):
    """The same, drawn by a headless Chromium through make_icons.py."""
    from PIL import Image

    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import make_icons

    svg = drawing(pixels)
    if svg not in cache:
        with tempfile.TemporaryDirectory() as work:
            cache[svg] = make_icons.rasterize(browser, svg, Path(work))
    side = inner(pixels)
    return pad(cache[svg].resize((side, side), Image.LANCZOS), pixels)


def build_icns(images):
    """An ICNS file from {pixels: PNG bytes}."""
    body = b""
    for kind, pixels in ELEMENTS:
        data = images[pixels]
        body += kind.encode("ascii") + struct.pack(">I", 8 + len(data)) + data
    return b"icns" + struct.pack(">I", 8 + len(body)) + body


def check_icns(data):
    """Returns the problems of an ICNS file, as a list of sentences."""
    problems = []
    if data[:4] != b"icns":
        return ["it does not start with 'icns'"]
    if struct.unpack(">I", data[4:8])[0] != len(data):
        problems.append("the length in the header is not the size of the file")
    wanted = dict(ELEMENTS)
    found = []
    at = 8
    while at + 8 <= len(data):
        kind = data[at : at + 4].decode("ascii", "replace")
        length = struct.unpack(">I", data[at + 4 : at + 8])[0]
        if length < 8 or at + length > len(data):
            problems.append(f"the element at byte {at} has a wrong length")
            break
        png = data[at + 8 : at + length]
        if kind not in wanted:
            problems.append(f"unknown element {kind}")
        elif png[:8] != PNG_SIGNATURE or png[12:16] != b"IHDR":
            problems.append(f"{kind} is not a PNG")
        else:
            size = struct.unpack(">II", png[16:24])
            if size != (wanted[kind], wanted[kind]):
                problems.append(f"{kind} is {size[0]} x {size[1]}, not {wanted[kind]}")
        found.append(kind)
        at += length
    for kind in wanted:
        if kind not in found:
            problems.append(f"{kind} is missing")
    return problems


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--out", type=Path, default=ICONS / "solidify.icns")
    parser.add_argument("--rsvg", help="path of rsvg-convert")
    parser.add_argument("--browser", help="path of msedge, chrome or chromium")
    parser.add_argument("--check", type=Path, help="only check this ICNS file")
    args = parser.parse_args()

    if args.check:
        problems = check_icns(args.check.read_bytes())
        for problem in problems:
            print(f"{args.check}: {problem}", file=sys.stderr)
        if not problems:
            print(f"{args.check}: {len(ELEMENTS)} elements, all well formed")
        return 1 if problems else 0

    rsvg = args.rsvg or (None if args.browser else shutil.which("rsvg-convert"))
    if rsvg is None and not args.browser:
        sys.exit("No rsvg-convert on the PATH: install librsvg, or pass --browser PATH")
    images, cache = {}, {}
    for _, pixels in ELEMENTS:
        if pixels not in images:
            images[pixels] = (
                render_rsvg(rsvg, pixels)
                if rsvg
                else render_browser(args.browser, pixels, cache)
            )
    icns = build_icns(images)
    problems = check_icns(icns)
    if problems:
        sys.exit("the icon came out wrong: " + "; ".join(problems))
    args.out.write_bytes(icns)
    print(f"{args.out}: {len(icns) / 1024:.0f} KiB")
    return 0


if __name__ == "__main__":
    sys.exit(main())
