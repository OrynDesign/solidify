#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Writes a binary or ASCII STL as an OBJ file, to try the OBJ reader of Solidify.

It is an independent writer: whatever it makes, the Rust reader has to understand
it. This is a development tool, not part of the program.

Usage:    python scripts/make_obj.py model.stl out.obj [options]

  --quads         join pairs of triangles that share an edge and lie in ONE plane (to f32
                  noise) into quads, some of them concave (the diagonal of a triangle pair
                  is not always the one that stays inside), as CAD systems write flat
                  faces; curved surfaces keep their triangles, because the other diagonal
                  of a quad that is not flat is a different mesh
  --negative      write the corners of the faces as negative, relative indices
  --normals       write a normal for each corner and the `v//vn` form of a corner
  --texture       write texture coordinates and the `v/vt/vn` form of a corner
  --colours       write `v x y z r g b`, the colour that some exporters add
  --split         write every corner as a vertex of its own (as a file does that has a
                  different normal for each corner): the reader has to weld them
  --groups N      start a new `g` group every N faces
  --crlf          end the lines with CR LF
  --continuation  break each face line over two lines with a backslash
  --objects N     write N objects (`o`), each a copy of the part side by side (N > 1
                  makes a file of several objects: `solidify convert --objects` says
                  what is written)

Then:     solidify convert out.obj
          python scripts/verify_step.py model.stl out.step      (same units, same size)
"""
import argparse
import struct
import sys
from collections import defaultdict

import numpy as np


def read_stl(path):
    """The triangles of an STL as an (n, 3, 3) float32 array."""
    data = open(path, "rb").read()
    if len(data) >= 84:
        count = struct.unpack_from("<I", data, 80)[0]
        if 84 + 50 * count == len(data):
            raw = np.frombuffer(data, dtype=np.uint8, count=50 * count, offset=84).reshape(count, 50)
            return raw[:, 12:48].copy().view("<f4").reshape(count, 3, 3).astype(np.float32)
    import re

    numbers = re.findall(rb"vertex\s+(\S+)\s+(\S+)\s+(\S+)", data)
    flat = np.array([[float(c) for c in row] for row in numbers], dtype=np.float32)
    return flat.reshape(-1, 3, 3)


def decimal(value):
    """The shortest decimal that reads back as the same float32."""
    return np.format_float_positional(np.float32(value), unique=True, trim="-")


def faces_of(triangles, indices, quads):
    """The faces as lists of vertex indices (0-based): triangles, or quads where two
    neighbouring triangles lie in one plane."""
    faces = [list(map(int, t)) for t in indices]
    if not quads:
        return faces
    normals = []
    for t in triangles.astype(np.float64):
        n = np.cross(t[1] - t[0], t[2] - t[0])
        length = np.linalg.norm(n)
        normals.append(n / length if length > 0 else n)
    by_edge = defaultdict(list)
    for k, (a, b, c) in enumerate(indices):
        for u, v in ((a, b), (b, c), (c, a)):
            by_edge[(u, v)].append(k)
    used = set()
    out = []
    for k, (a, b, c) in enumerate(indices):
        if k in used:
            continue
        used.add(k)
        merged = None
        for u, v, apex in ((a, b, c), (b, c, a), (c, a, b)):
            # The neighbour runs along the same edge the other way round.
            for j in by_edge.get((v, u), []):
                if j in used or float(np.dot(normals[k], normals[j])) < 1 - 1e-10:
                    continue
                other = [x for x in indices[j] if x not in (u, v)]
                if len(other) != 1:
                    continue
                # Triangle k is (u, v, apex) and j is (v, u, other): the quad runs
                # u -> other -> v -> apex.
                merged = (j, [int(u), int(other[0]), int(v), int(apex)])
                break
            if merged:
                break
        if merged:
            used.add(merged[0])
            out.append(merged[1])
        else:
            out.append([int(a), int(b), int(c)])
    return out


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("stl")
    parser.add_argument("out")
    parser.add_argument("--quads", action="store_true")
    parser.add_argument("--negative", action="store_true")
    parser.add_argument("--normals", action="store_true")
    parser.add_argument("--texture", action="store_true")
    parser.add_argument("--colours", action="store_true")
    parser.add_argument("--split", action="store_true")
    parser.add_argument("--groups", type=int, default=0)
    parser.add_argument("--crlf", action="store_true")
    parser.add_argument("--continuation", action="store_true")
    parser.add_argument("--objects", type=int, default=1)
    args = parser.parse_args()

    triangles = read_stl(args.stl)
    vertices, inverse = np.unique(triangles.reshape(-1, 3), axis=0, return_inverse=True)
    indices = inverse.reshape(-1, 3)
    faces = faces_of(triangles, indices, args.quads)
    size = float(np.ptp(triangles[:, :, 0])) + 10.0
    end = "\r\n" if args.crlf else "\n"

    lines = ["# written by make_obj.py", "mtllib part.mtl"]
    if args.normals or args.texture:
        lines.append("vn 0 0 1")
    if args.texture:
        lines.append("vt 0 0")
    written = 0  # vertices written so far, over all objects
    for k in range(args.objects):
        lines.append(f"o part{k}")
        lines.append("usemtl steel")
        lines.append("s off")
        shift = np.float32(k * size)
        first = written
        if args.split:
            # One vertex per corner of each face.
            positions = [vertices[corner] for face in faces for corner in face]
        else:
            positions = list(vertices)
        for p in positions:
            x, y, z = (decimal(p[0] + shift), decimal(p[1]), decimal(p[2]))
            colour = " 0.8 0.8 0.9" if args.colours else ""
            lines.append(f"v {x} {y} {z}{colour}")
        written += len(positions)
        cursor = 0
        for n, face in enumerate(faces):
            if args.groups and n % args.groups == 0:
                lines.append(f"g group{n // args.groups}")
            words = []
            for corner in face:
                if args.split:
                    index = first + cursor + 1
                    cursor += 1
                else:
                    index = first + corner + 1
                if args.negative:
                    index -= written + 1  # relative to the vertices defined so far
                if args.texture:
                    words.append(f"{index}/1/1")
                elif args.normals:
                    words.append(f"{index}//1")
                else:
                    words.append(str(index))
            if args.continuation and len(words) > 2:
                lines.append("f " + " ".join(words[:2]) + " \\")
                lines.append("  " + " ".join(words[2:]))
            else:
                lines.append("f " + " ".join(words))
    with open(args.out, "w", newline="") as f:
        f.write(end.join(lines) + end)
    counts = {}
    for face in faces:
        counts[len(face)] = counts.get(len(face), 0) + 1
    print(f"{args.out}: {len(faces)} faces {dict(sorted(counts.items()))}, {written} vertices, {args.objects} object(s)")


if __name__ == "__main__":
    sys.exit(main())
