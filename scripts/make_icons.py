#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Builds the icons of the Solidify window from the logo.

    pip install pillow
    python scripts/make_icons.py [--browser PATH]

Inputs (SVG, three drawings of the same logo, because the mesh on the left face
cannot be read at small sizes):

    doc/logo/solidify-logo.svg                            128 and 256
    crates/solidify-gui/assets/icons/solidify-medium.svg   64
    crates/solidify-gui/assets/icons/solidify-small.svg    16, 20, 24, 32, 40, 48

Outputs, in crates/solidify-gui/assets/icons/:

    solidify.ico      every size above: the icon of the .exe
                     (embedded by build.rs). Up to 48 px the frames are plain
                     32-bit bitmaps, the biggest ones PNG, as Windows expects.
    window-64.rgba   64 x 64 pixels, 4 bytes each (R, G, B, A), no header: the
                     icon of the window, included in the program as it is. It is
                     the small drawing: eframe scales it down to 16 and 32 pixels
                     (title bar, taskbar), where the mesh would be noise.

Each drawing is rendered once at 1024 px with a headless Chromium browser (Edge
or Chrome: the one that comes with Windows is enough) and then scaled down with
Pillow, which keeps the program free of any image or SVG library.
"""

import argparse
import io
import os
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
    sys.exit("No Edge, Chrome or Chromium found: pass its path with --browser")


def rasterize(browser, svg, work):
    """The SVG as a transparent RENDER x RENDER image."""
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


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--browser", help="path of msedge, chrome or chromium")
    args = parser.parse_args()
    browser = find_browser(args.browser)

    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        big = {svg: rasterize(browser, svg, work) for svg in (LARGE, MEDIUM, SMALL)}

    frames = [(s, big[svg].resize((s, s), Image.LANCZOS)) for s, svg in FRAMES]
    ico = build_ico(frames)
    (ICONS / "solidify.ico").write_bytes(ico)
    print(f"solidify.ico: {len(ico)} bytes, sizes {[s for s, _ in frames]}")

    window = big[WINDOW_DRAWING].resize((WINDOW_SIZE, WINDOW_SIZE), Image.LANCZOS)
    (ICONS / "window-64.rgba").write_bytes(window.tobytes("raw", "RGBA"))
    print(f"window-64.rgba: {WINDOW_SIZE * WINDOW_SIZE * 4} bytes")


if __name__ == "__main__":
    main()
