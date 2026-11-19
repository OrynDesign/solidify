#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Writes a binary or ASCII STL as a PLY file, to try the PLY reader of Solidify.

It is an independent writer (numpy and plain Python): whatever it makes, the Rust
reader has to understand it. This is a development tool, not part of the program.

Usage:    python scripts/make_ply.py model.stl out.ply [options]

  --format F       ascii, le (binary little-endian, the default) or be (binary big-endian)
  --double         write the coordinates as `double` instead of `float`
  --count TYPE     the type of the corner count of a face (default uchar)
  --index TYPE     the type of the corner numbers (default int); any of char uchar short
                   ushort int uint, or int8 uint8 int16 uint16 int32 uint32
  --quads          join pairs of triangles that lie in ONE plane (to f32 noise) into quads,
                   some of them concave, as scanners and CAD systems write flat faces
  --extras         add what a program may add and Solidify does not want: normals, colours,
                   a confidence value in the vertices; flags and texture coordinates in
                   the faces
  --split          write every corner as a vertex of its own, to be welded
  --faces-first    write the face element before the vertex element
  --comments       add `comment` and `obj_info` lines, and a header that ends its lines
                   with CR LF

Then:     solidify convert out.ply
          python scripts/verify_step.py model.stl out.step      (same units, same size)
"""
import argparse
import os
import struct
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # make_obj.py, beside this file
from make_obj import faces_of, read_stl  # noqa: E402

STRUCT = {
    "char": "b", "int8": "b", "uchar": "B", "uint8": "B", "short": "h", "int16": "h",
    "ushort": "H", "uint16": "H", "int": "i", "int32": "i", "uint": "I", "uint32": "I",
    "float": "f", "float32": "f", "double": "d", "float64": "d",
}


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("stl")
    parser.add_argument("out")
    parser.add_argument("--format", default="le", choices=("ascii", "le", "be"))
    parser.add_argument("--double", action="store_true")
    parser.add_argument("--count", default="uchar", choices=[k for k in STRUCT if k not in ("float", "float32", "double", "float64")])
    parser.add_argument("--index", default="int", choices=[k for k in STRUCT if k not in ("float", "float32", "double", "float64")])
    parser.add_argument("--quads", action="store_true")
    parser.add_argument("--extras", action="store_true")
    parser.add_argument("--split", action="store_true")
    parser.add_argument("--faces-first", action="store_true")
    parser.add_argument("--comments", action="store_true")
    args = parser.parse_args()

    triangles = read_stl(args.stl)
    vertices, inverse = np.unique(triangles.reshape(-1, 3), axis=0, return_inverse=True)
    indices = inverse.reshape(-1, 3)
    faces = faces_of(triangles, indices, args.quads)
    if args.split:
        positions = np.array([vertices[c] for face in faces for c in face])
        cursor = 0
        renumbered = []
        for face in faces:
            renumbered.append(list(range(cursor, cursor + len(face))))
            cursor += len(face)
        faces = renumbered
    else:
        positions = vertices

    coord = "double" if args.double else "float"
    big = args.format == "be"
    order = ">" if big else "<"
    nl = "\r\n" if args.comments else "\n"

    vertex_props = [(coord, "x"), (coord, "y"), (coord, "z")]
    if args.extras:
        vertex_props += [("float", "nx"), ("float", "ny"), ("float", "nz")]
        vertex_props += [("uchar", c) for c in ("red", "green", "blue", "alpha")]
        vertex_props += [("double", "confidence")]
    face_props = []
    if args.extras:
        face_props.append(("scalar", "uchar", "flags"))
    face_props.append(("list", args.count, args.index, "vertex_indices"))
    if args.extras:
        face_props.append(("list", "uchar", "float", "texcoord"))

    header = ["ply", f"format {'ascii' if args.format == 'ascii' else 'binary_' + ('big' if big else 'little') + '_endian'} 1.0"]
    if args.comments:
        header += ["comment written by make_ply.py", "obj_info the part, unit unknown"]
    vertex_header = [f"element vertex {len(positions)}"] + [f"property {t} {n}" for t, n in vertex_props]
    face_header = [f"element face {len(faces)}"]
    for p in face_props:
        face_header.append(f"property {p[1]} {p[2]}" if p[0] == "scalar" else f"property list {p[1]} {p[2]} {p[3]}")
    blocks = [face_header, vertex_header] if args.faces_first else [vertex_header, face_header]
    for block in blocks:
        header += block
    header.append("end_header")
    head = (nl.join(header) + nl).encode("ascii")

    def vertex_values(p):
        values = [float(p[0]), float(p[1]), float(p[2])]
        if args.extras:
            values += [0.0, 0.0, 1.0, 200, 100, 50, 255, 0.5]
        return values

    def face_values(face):
        out = []
        if args.extras:
            out.append(("uchar", 7))
        out.append((args.count, len(face)))
        out += [(args.index, c) for c in face]
        if args.extras:
            out.append(("uchar", 3))
            out += [("float", v) for v in (0.0, 0.5, 1.0)]
        return out

    kinds = [t for t, _ in vertex_props]
    if args.format == "ascii":
        lines_v = []
        for p in positions:
            vals = vertex_values(p)
            words = []
            for kind, value in zip(kinds, vals):
                if kind in ("float", "float32"):
                    words.append(np.format_float_positional(np.float32(value), unique=True, trim="-"))
                elif kind in ("double", "float64"):
                    # the float32 value as a double, so the same part comes out
                    words.append(np.format_float_positional(np.float32(value), unique=True, trim="-") if value == float(np.float32(value)) else repr(value))
                else:
                    words.append(str(int(value)))
            lines_v.append(" ".join(words))
        lines_f = [" ".join(str(v if k not in ("float", "float32") else v) for k, v in face_values(f)) for f in faces]
        data_v, data_f = nl.join(lines_v) + nl, nl.join(lines_f) + nl
        data = (data_f + data_v if args.faces_first else data_v + data_f).encode("ascii")
    else:
        buf_v = bytearray()
        for p in positions:
            for kind, value in zip(kinds, vertex_values(p)):
                code = STRUCT[kind]
                buf_v += struct.pack(order + code, float(value) if code in "fd" else int(value))
        buf_f = bytearray()
        for f in faces:
            for kind, value in face_values(f):
                code = STRUCT[kind]
                buf_f += struct.pack(order + code, float(value) if code in "fd" else int(value))
        data = bytes(buf_f + buf_v if args.faces_first else buf_v + buf_f)

    with open(args.out, "wb") as f:
        f.write(head + data)
    counts = {}
    for face in faces:
        counts[len(face)] = counts.get(len(face), 0) + 1
    print(f"{args.out}: {len(faces)} faces {dict(sorted(counts.items()))}, {len(positions)} vertices, {args.format}")


if __name__ == "__main__":
    sys.exit(main())
