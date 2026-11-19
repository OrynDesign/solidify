#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Builds the icons of the Solidify window from the brand mark.

    pip install pillow
    python scripts/make_icons.py [--renderer {browser,rsvg}] [--browser PATH] [--rsvg PATH]
    python scripts/make_icons.py --check

Input: `brand/solidify-mark.svg`, the mark exactly as the brand publishes it (never edited
here). The mesh behind the S cannot be read at small sizes, so the script derives three
drawings of the same mark and writes them, from the most to the least detailed:

    doc/logo/solidify-logo.svg                              the mark itself: 128 and 256 pixels
                                                            (also the scalable icon of Linux)
    crates/solidify-gui/assets/icons/solidify-medium.svg   64 pixels: the second S (the one the
                                                            mesh is in) as a wash, a light
                                                            outline and the long edges of the mesh
    crates/solidify-gui/assets/icons/solidify-small.svg    16, 20, 24, 32, 40, 48 pixels: the same
                                                            without the mesh, a heavier outline

Nothing in them is redrawn or recoloured: they are the paths and the gradients of the mark, with
the 113 triangles dropped or kept as plain edges and the outline of the second S made thicker.

Outputs, in crates/solidify-gui/assets/icons/:

    solidify.ico     every size above: the icon of the .exe
                     (embedded by build.rs). Up to 48 px the frames are plain
                     32-bit bitmaps, the biggest ones PNG, as Windows expects.
    window-64.rgba   64 x 64 pixels, 4 bytes each (R, G, B, A), no header: the
                     icon of the window, included in the program as it is. It is
                     the small drawing: eframe scales it down to 16 and 32 pixels
                     (title bar, taskbar), where the mesh would be noise.

Each drawing is rendered once at 1024 px and then scaled down with Pillow, which keeps the
program free of any image or SVG library. The renderer is chosen with `--renderer`:

    browser   (the default) a headless Chromium: Edge, which comes with Windows, or Chrome
    rsvg      rsvg-convert (librsvg: `apt install librsvg2-bin`, `brew install librsvg`)

The icons committed with the program were rendered with rsvg-convert 2.42.7 on Linux (the
server that made them has no browser); the browser draws the same pictures with a little
different anti-aliasing.

`--check` writes nothing and needs no renderer: it fails when a drawing in the repository is
not what this script derives from the mark (the mark was replaced and the drawings were not
made again), or when an icon file is malformed (`check_ico`).
"""

import argparse
import io
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

try:
    from PIL import Image
except ImportError:
    sys.exit("This script needs Pillow: pip install pillow")

ROOT = Path(__file__).resolve().parent.parent
MARK = ROOT / "brand" / "solidify-mark.svg"
ICONS = ROOT / "crates" / "solidify-gui" / "assets" / "icons"
LARGE = ROOT / "doc" / "logo" / "solidify-logo.svg"
MEDIUM = ICONS / "solidify-medium.svg"
SMALL = ICONS / "solidify-small.svg"

RENDER = 1024
# (size, drawing) of every frame of the .ico, smallest first.
FRAMES = (
    [(s, SMALL) for s in (16, 20, 24, 32, 40, 48)]
    + [(s, MEDIUM) for s in (64,)]
    + [(s, LARGE) for s in (128, 256)]
)
# Frames up to this size are stored as bitmaps, bigger ones as PNG.
BITMAP_MAX = 48
WINDOW_SIZE, WINDOW_DRAWING = 64, SMALL

# --- the drawings derived from the mark -----------------------------------------

# How much of the second S is left, and the width of its Mist outline (6 in the mark), in the
# units of the mark's 1048 x 1048 box; the edges of the mesh kept in the medium drawing are the
# ones at least this long and are drawn this wide.
WASH = "0.6"
SMALL_OUTLINE = 18
MEDIUM_OUTLINE = 12
MEDIUM_WIRE_LENGTH = 80.0
MEDIUM_WIRE_WIDTH = 10


def _cut(svg, pattern, what):
    """The first group of `pattern` in `svg`, or a message that says the mark changed shape."""
    found = re.search(pattern, svg, re.S)
    if not found:
        raise SystemExit(f"{MARK.name}: no {what}: the mark changed shape, update make_icons.py")
    return found.group(1)


def _edges(svg):
    """The edges of the mesh of the mark, each once, as pairs of the points as written (so
    that no number is reformatted), in a fixed order."""
    found = set()
    for points in re.findall(r'<polygon points="([^"]+)"[^>]*stroke="#98E2FF"', svg):
        corners = [tuple(p.split(",")) for p in points.split()]
        for i in range(3):
            found.add(tuple(sorted((corners[i], corners[(i + 1) % 3]), key=lambda c: (float(c[0]), float(c[1])))))
    return sorted(found, key=lambda e: (float(e[0][0]), float(e[0][1]), float(e[1][0]), float(e[1][1])))


def simplified(svg, outline, wires=None):
    """A drawing of the mark `svg` for small sizes: the tile, the second S as a wash of its own
    gradient with the Mist outline `outline` wide, and the first S on top. With `wires`
    (minimum length, width) the edges of the mesh that long or longer are drawn inside the
    second S, as the mark clips them."""
    head = _cut(svg, r"(<svg[^>]*>)", "svg element")
    tile = _cut(svg, r'<path d="([^"]+)" fill="url\(#sheen\)"/>', "tile")
    ghost = _cut(svg, r'<clipPath id="gh"><path d="([^"]+)"/></clipPath>', "second S")
    solid = _cut(svg, r'<path d="([^"]+)" fill="url\(#ogl\)"/>', "first S")
    shift = _cut(svg, r'<g transform="(translate\([^)]+\))">', "group transform")
    ids = ["sheen", "rim", "ogu", "ogl"] + (["gh"] if wires else [])
    defs = [
        re.search(r'<(radialGradient|linearGradient|clipPath) id="%s".*?</\1>' % name, svg, re.S)
        for name in ids
    ]
    if not all(defs):
        raise SystemExit(f"{MARK.name}: a gradient is missing: the mark changed shape, update make_icons.py")
    out = [head, "<title>Solidify</title>", "<defs>"] + [d.group(0) for d in defs] + ["</defs>"]
    out.append(f'<path d="{tile}" fill="url(#sheen)"/>')
    out.append(f'<path d="{tile}" fill="none" stroke="url(#rim)" stroke-width="9"/>')
    out.append(f'<g transform="{shift}">')
    out.append(f'<path d="{ghost}" fill="url(#ogu)" fill-opacity="{WASH}"/>')
    if wires:
        longest, width = wires
        kept = [
            e
            for e in _edges(svg)
            if (float(e[0][0]) - float(e[1][0])) ** 2 + (float(e[0][1]) - float(e[1][1])) ** 2 >= longest**2
        ]
        path = "".join(f"M{a[0]} {a[1]}L{b[0]} {b[1]}" for a, b in kept)
        out.append(
            '<g clip-path="url(#gh)">'
            f'<path d="{path}" fill="none" stroke="#98E2FF" stroke-width="{width}" '
            'stroke-opacity="0.95" stroke-linejoin="round"/></g>'
        )
    out.append(
        f'<path d="{ghost}" fill="none" stroke="#98E2FF" stroke-width="{outline}" '
        'stroke-opacity="0.9" stroke-linejoin="round"/>'
    )
    out.append(f'<path d="{solid}" fill="url(#ogl)"/>')
    out.append("</g>")
    out.append("</svg>")
    return "\n".join(out) + "\n"


def drawings(mark=MARK):
    """{path: text} of the three drawings, derived from the mark."""
    svg = Path(mark).read_text(encoding="utf-8")
    return {
        LARGE: svg,
        MEDIUM: simplified(svg, MEDIUM_OUTLINE, (MEDIUM_WIRE_LENGTH, MEDIUM_WIRE_WIDTH)),
        SMALL: simplified(svg, SMALL_OUTLINE),
    }


# --- rendering --------------------------------------------------------------------


def find_browser(given):
    if given:
        return given
    candidates = [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    ]
    for name in ("msedge", "chrome", "google-chrome", "chromium", "chromium-browser"):
        found = shutil.which(name)
        if found:
            candidates.insert(0, found)
    for path in candidates:
        if os.path.exists(path):
            return path
    sys.exit("No Edge, Chrome or Chromium found: pass its path with --browser, or use --renderer rsvg")


def find_rsvg(given):
    found = given or shutil.which("rsvg-convert")
    if not found:
        sys.exit("No rsvg-convert on the PATH: install librsvg, pass its path with --rsvg, or use --renderer browser")
    return found


def rasterize(browser, svg, work):
    """The SVG as a transparent RENDER x RENDER image, drawn by a headless browser."""
    html = work / (svg.stem + ".html")
    png = work / (svg.stem + ".png")
    html.write_text(
        '<!doctype html><html><body style="margin:0;background:transparent">'
        f'<img src="{svg.as_uri()}" width="{RENDER}" height="{RENDER}" '
        'style="display:block"></body></html>',
        encoding="utf-8",
    )
    subprocess.run(
        [
            browser,
            "--headless=new",
            "--disable-gpu",
            "--hide-scrollbars",
            "--force-device-scale-factor=1",
            f"--window-size={RENDER},{RENDER}",
            "--default-background-color=00000000",
            f"--screenshot={png}",
            html.as_uri(),
        ],
        check=True,
        capture_output=True,
        timeout=120,
    )
    image = Image.open(png).convert("RGBA")
    if image.size != (RENDER, RENDER):
        sys.exit(f"{svg.name}: the browser drew {image.size}, not {RENDER} x {RENDER}")
    return image


def rasterize_rsvg(rsvg, svg, work):
    """The same, drawn by rsvg-convert."""
    png = work / (svg.stem + ".png")
    subprocess.run(
        [rsvg, "-w", str(RENDER), "-h", str(RENDER), "-o", str(png), str(svg)],
        check=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        timeout=120,
    )
    image = Image.open(png).convert("RGBA")
    if image.size != (RENDER, RENDER):
        sys.exit(f"{svg.name}: rsvg-convert drew {image.size}, not {RENDER} x {RENDER}")
    return image


def bitmap_frame(image):
    """An icon frame as a 32-bit bitmap (DIB), the format of Windows before PNG."""
    w, h = image.size
    pixels = image.tobytes("raw", "BGRA")
    rows = [pixels[y * w * 4 : (y + 1) * w * 4] for y in range(h)]
    colour = b"".join(reversed(rows))  # bottom-up
    mask = bytes(((w + 31) // 32) * 4 * h)  # all zero: the alpha channel decides
    header = struct.pack(
        "<IiiHHIIiiII", 40, w, h * 2, 1, 32, 0, len(colour) + len(mask), 0, 0, 0, 0
    )
    return header + colour + mask


def png_frame(image):
    out = io.BytesIO()
    image.save(out, "PNG", optimize=True)
    return out.getvalue()


def build_ico(frames):
    """frames: list of (size, image). Returns the bytes of the .ico file."""
    data = [
        bitmap_frame(img) if size <= BITMAP_MAX else png_frame(img)
        for size, img in frames
    ]
    offset = 6 + 16 * len(frames)
    out = [struct.pack("<HHH", 0, 1, len(frames))]
    for (size, _), blob in zip(frames, data):
        out.append(
            struct.pack(
                "<BBBBHHII",
                size % 256,  # 0 means 256
                size % 256,
                0,
                0,
                1,
                32,
                len(blob),
                offset,
            )
        )
        offset += len(blob)
    return b"".join(out) + b"".join(data)


def check_ico(data):
    """Returns the problems of an .ico file made by `build_ico`, as a list of sentences."""
    wanted = [size for size, _ in FRAMES]
    if len(data) < 6 or struct.unpack("<HHH", data[:6])[:2] != (0, 1):
        return ["it is not an icon file"]
    count = struct.unpack("<H", data[4:6])[0]
    if count != len(wanted):
        return [f"it has {count} frames, not {len(wanted)}"]
    if len(data) < 6 + 16 * count:
        return ["its directory is cut short"]
    problems = []
    for i, size in enumerate(wanted):
        entry = data[6 + 16 * i : 22 + 16 * i]
        width, height, _, _, planes, bits, length, offset = struct.unpack("<BBBBHHII", entry)
        if (width or 256, height or 256) != (size, size):
            problems.append(f"frame {i} says {width or 256} x {height or 256}, not {size}")
        blob = data[offset : offset + length]
        if len(blob) != length:
            problems.append(f"frame {i} runs past the end of the file")
        elif size <= BITMAP_MAX:
            header = struct.unpack("<IiiHH", blob[:16])
            if header != (40, size, size * 2, 1, 32):
                problems.append(f"frame {i} is not a {size} x {size} 32-bit bitmap")
        elif blob[:8] != b"\x89PNG\r\n\x1a\n" or struct.unpack(">II", blob[16:24]) != (size, size):
            problems.append(f"frame {i} is not a {size} x {size} PNG")
    return problems


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument(
        "--renderer",
        choices=("browser", "rsvg"),
        default="browser",
        help="what draws the SVG files: a headless browser (the default) or rsvg-convert",
    )
    parser.add_argument("--browser", help="path of msedge, chrome or chromium (--renderer browser)")
    parser.add_argument("--rsvg", help="path of rsvg-convert (--renderer rsvg)")
    parser.add_argument(
        "--check",
        action="store_true",
        help="write nothing: fail if a drawing is not the one derived from the mark or an icon is malformed",
    )
    args = parser.parse_args()

    wanted = drawings()
    if args.check:
        problems = []
        for path, text in wanted.items():
            if not path.is_file() or path.read_text(encoding="utf-8") != text:
                problems.append(f"{path.relative_to(ROOT).as_posix()} is not what {MARK.name} gives")
        icon = ICONS / "solidify.ico"
        if icon.is_file():
            problems += [f"{icon.name}: {p}" for p in check_ico(icon.read_bytes())]
        window = ICONS / "window-64.rgba"
        if window.is_file() and window.stat().st_size != WINDOW_SIZE * WINDOW_SIZE * 4:
            problems.append(f"{window.name} is not {WINDOW_SIZE} x {WINDOW_SIZE} x 4 bytes")
        for problem in problems:
            print(problem, file=sys.stderr)
        if not problems:
            print("the drawings are the ones derived from the mark and the icons are well formed")
        return 1 if problems else 0

    for path, text in wanted.items():
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(text.encode("utf-8"))
        print(f"{path.relative_to(ROOT).as_posix()}: {len(text)} bytes")

    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        if args.renderer == "rsvg":
            rsvg = find_rsvg(args.rsvg)
            big = {svg: rasterize_rsvg(rsvg, svg, work) for svg in (LARGE, MEDIUM, SMALL)}
        else:
            browser = find_browser(args.browser)
            big = {svg: rasterize(browser, svg, work) for svg in (LARGE, MEDIUM, SMALL)}

    frames = [(s, big[svg].resize((s, s), Image.LANCZOS)) for s, svg in FRAMES]
    ico = build_ico(frames)
    (ICONS / "solidify.ico").write_bytes(ico)
    print(f"solidify.ico: {len(ico)} bytes, sizes {[s for s, _ in frames]}")

    window = big[WINDOW_DRAWING].resize((WINDOW_SIZE, WINDOW_SIZE), Image.LANCZOS)
    (ICONS / "window-64.rgba").write_bytes(window.tobytes("raw", "RGBA"))
    print(f"window-64.rgba: {WINDOW_SIZE * WINDOW_SIZE * 4} bytes")
    return 0


if __name__ == "__main__":
    sys.exit(main())
