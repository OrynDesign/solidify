#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Writes a binary or ASCII STL as a 3MF file, to try the 3MF reader of Solidify.

The package is made with Python's `zipfile` and `xml`-free string building, so it is
an independent writer: whatever it makes, the Rust reader has to understand it. This
is a development tool, not part of the program.

Usage:    python scripts/make_3mf.py model.stl out.3mf [options]

  --unit NAME         micron, millimeter (default), centimeter, meter, inch or foot
  --scale S           scale the object by S in the build transform
  --move X Y Z        move it by (X, Y, Z) in the build transform
  --mirror            mirror it in x (a transform with a negative determinant)
  --objects N         place N copies of the object side by side (N > 1 makes a file
                      that Solidify must refuse)
  --layout plain      one model file (default), the layout of Fusion and most tools
  --layout production the root model has only components that point, with the
                      production extension (`p:path`), into `3D/Objects/object_1.model`,
                      as Bambu Studio and OrcaSlicer write it
  --support           add a second object of type `support` to the build (left out,
                      with a warning)
  --reference REF.stl write the object as the build places it, as an STL, to compare
                      the STEP file with (`verify_step.py REF.stl out.step --unit ...`);
                      the transform is applied here in float64 with numpy, apart from
                      the Rust code, and a mirror turns the triangles round

Then:     solidify convert out.3mf
          python scripts/verify_step.py REF.stl out.step --unit in   (the unit given above)
"""
import argparse
import re
import struct
import sys
import zipfile

import numpy as np

CORE = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02"
PRODUCTION = "http://schemas.microsoft.com/3dmanufacturing/production/2015/06"
UNITS = ("micron", "millimeter", "centimeter", "meter", "inch", "foot")


def read_stl(path):
    """The triangles of an STL as an (n, 3, 3) float32 array."""
    data = open(path, "rb").read()
    if len(data) >= 84:
        count = struct.unpack_from("<I", data, 80)[0]
        if 84 + 50 * count == len(data):
            raw = np.frombuffer(data, dtype=np.uint8, count=50 * count, offset=84).reshape(count, 50)
            floats = raw[:, 12:48].copy().view("<f4").reshape(count, 3, 3)
            return floats.astype(np.float32)
    numbers = re.findall(rb"vertex\s+(\S+)\s+(\S+)\s+(\S+)", data)
    flat = np.array([[float(c) for c in row] for row in numbers], dtype=np.float32)
    return flat.reshape(-1, 3, 3)


def write_stl(path, triangles):
    with open(path, "wb") as f:
        f.write(b"make_3mf reference".ljust(80, b"\0"))
        f.write(struct.pack("<I", len(triangles)))
        for t in triangles:
            f.write(struct.pack("<3f", 0, 0, 0))
            f.write(struct.pack("<9f", *np.asarray(t, dtype=np.float32).reshape(-1)))
            f.write(b"\0\0")


def decimal(value):
    """The shortest decimal that reads back as the same float32."""
    return np.format_float_positional(np.float32(value), unique=True, trim="-")


def mesh_xml(triangles):
    flat = triangles.reshape(-1, 3)
    vertices, inverse = np.unique(flat, axis=0, return_inverse=True)
    indices = inverse.reshape(-1, 3)
    out = ["<mesh><vertices>"]
    for x, y, z in vertices:
        out.append(f'<vertex x="{decimal(x)}" y="{decimal(y)}" z="{decimal(z)}"/>')
    out.append("</vertices><triangles>")
    for a, b, c in indices:
        out.append(f'<triangle v1="{a}" v2="{b}" v3="{c}"/>')
    out.append("</triangles></mesh>")
    return "".join(out)


def matrix(scale, move, mirror):
    """The twelve numbers of a 3MF transform: scale (and mirror), then move."""
    sx = -scale if mirror else scale
    return [sx, 0, 0, 0, scale, 0, 0, 0, scale, *move]


def text(numbers):
    return " ".join(repr(float(n)) for n in numbers)


def apply(m, triangles):
    """The triangles moved by the transform, in float64, as float32 (the winding is
    turned round when the transform is a mirror)."""
    m = np.array(m, dtype=np.float64)
    linear, shift = m[:9].reshape(3, 3), m[9:]
    moved = triangles.astype(np.float64) @ linear + shift
    if np.linalg.det(linear) < 0:
        moved = moved[:, [0, 2, 1], :]
    return moved.astype(np.float32)


def model(unit, resources, build, extensions=""):
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        f'<model unit="{unit}" xml:lang="en-US" xmlns="{CORE}" xmlns:p="{PRODUCTION}"{extensions}>\n'
        '<metadata name="Application">make_3mf.py</metadata>\n'
        f"<resources>{resources}</resources>\n<build>{build}</build>\n</model>\n"
    )


CONTENT_TYPES = (
    '<?xml version="1.0" encoding="UTF-8"?>\n'
    '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
    '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
    '<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>'
    "</Types>"
)


def relationships(*targets):
    body = "".join(
        f'<Relationship Target="{target}" Id="rel{i}" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>'
        for i, target in enumerate(targets)
    )
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        f'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{body}</Relationships>'
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("stl")
    parser.add_argument("out")
    parser.add_argument("--unit", default="millimeter", choices=UNITS)
    parser.add_argument("--scale", type=float, default=1.0)
    parser.add_argument("--move", type=float, nargs=3, default=[0.0, 0.0, 0.0])
    parser.add_argument("--mirror", action="store_true")
    parser.add_argument("--objects", type=int, default=1)
    parser.add_argument("--layout", default="plain", choices=("plain", "production"))
    parser.add_argument("--support", action="store_true")
    parser.add_argument("--reference")
    args = parser.parse_args()

    triangles = read_stl(args.stl)
    base = matrix(args.scale, args.move, args.mirror)
    if args.reference:
        write_stl(args.reference, apply(base, triangles))

    # Copies side by side along x, far enough apart not to matter.
    size = float(np.ptp(triangles[:, :, 0])) * abs(args.scale) + 10.0
    placed = []
    for k in range(args.objects):
        m = list(base)
        m[9] += k * size
        placed.append(m)

    mesh = mesh_xml(triangles)
    support = (
        f'<object id="9" type="support">{mesh_xml(triangles)}</object>' if args.support else ""
    )
    support_item = '<item objectid="9"/>' if args.support else ""
    if args.layout == "plain":
        resources = f'<object id="1" type="model">{mesh}</object>{support}'
        items = "".join(f'<item objectid="1" transform="{text(m)}"/>' for m in placed)
        root = model(args.unit, resources, items + support_item)
        parts = {"3D/3dmodel.model": root}
        extra = {}
    else:
        resources = (
            '<object id="2" type="model"><components>'
            '<component p:path="/3D/Objects/object_1.model" objectid="1" '
            'transform="1 0 0 0 1 0 0 0 1 0 0 0"/></components></object>' + support
        )
        items = "".join(f'<item objectid="2" transform="{text(m)}" printable="1"/>' for m in placed)
        root = model(args.unit, resources, items + support_item, ' requiredextensions="p"')
        part = model(args.unit, f'<object id="1" type="model">{mesh}</object>', "")
        parts = {"3D/3dmodel.model": root, "3D/Objects/object_1.model": part}
        extra = {"3D/_rels/3dmodel.model.rels": relationships("/3D/Objects/object_1.model")}

    with zipfile.ZipFile(args.out, "w", zipfile.ZIP_DEFLATED) as package:
        package.writestr("[Content_Types].xml", CONTENT_TYPES)
        package.writestr("_rels/.rels", relationships("/3D/3dmodel.model"))
        for name, content in {**parts, **extra}.items():
            package.writestr(name, content)
    print(f"{args.out}: {len(triangles)} triangles, unit {args.unit}, {args.objects} object(s), layout {args.layout}")


if __name__ == "__main__":
    sys.exit(main())
