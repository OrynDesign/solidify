#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""The ladder of the kit 10: small synthetic blocks that ask Fusion, with nothing else in the file, how the chain of a rounded corner has to be written for the chamfer and the fillet to work.

The corner is a quarter of a circle of radius `R`, drawn on the top face of a prism of height `H`: a rounded corner of a block (`convex`) or the rounded inside corner of an L (`concave`).
Four ways to write it, the ones of our files:  `exact`: one arc, the CAD's own;  `chords` N: N straight pieces with the vertices on the circle (what a mesh gives: the joints bend by
90 / N degrees);  `arcs` K: three arcs of 30 degrees whose joints bend by K degrees each (the arcs that our recognition fits one by one; K = 0 is the exact tangent); `lines`: no corner, a straight side of the block written as three pieces whose joints bend by a tiny angle
(0, 0.001 to 0.5 degrees; 0 is a collinear chain: whether Fusion ever chains straight pieces). The target is the top edge of
the MIDDLE piece, tried with the chamfer 0.2 mm on the chain, on the edge alone and with the fillet 1 mm: where the chain of chords stops being one for Fusion (its `chain` of the edge), and
whether the bend toward or away from the material decides, is read in a column of the report, not guessed from the parts.

    ladder.py write OUTDIR      writes every file `k-ladder-FAMILY-TURN-PARAM__ours.step` and its `targets/` JSON (the same ones every time: they do not depend on the program)"""
import json
import math
import os
import sys

R, L, H = 5.0, 15.0, 5.0  # mm: the radius of the corner, the arms of the block, its height (the chamfer 0.2 and the fillet 1 are well inside the faces)
CHORDS = (4, 8, 16, 32, 64, 128, 256)  # pieces of the quarter circle: the bend of a joint is 90 / N: 22.5 down to 0.35 degrees
ARCS = (0, 10, 100, 500, 1000, 2000, 4000)  # the bend of the joints of the three arcs, in thousandths of a degree
TURNS = ("convex", "concave")
ARC_ANGLE = 30.0  # degrees of each of the three arcs
LINES = (0, 1, 10, 50, 100, 500)  # `lines`: three straight pieces of SEG mm along a side of the block, each turned from the one before by this many thousandths of a degree (0: collinear)
SEG = 10.0


def specs():
    """[(family, turn, param)] of the whole ladder: `exact` 0, `chords` N, `arcs` thousandths of a degree."""
    return [(f, t, p) for t in TURNS for f, ps in (("exact", (0,)), ("chords", CHORDS), ("arcs", ARCS), ("lines", LINES)) for p in ps if (f, t, p) != ("lines", "concave", 0)]  # a collinear chain has no turn


def name_of(family, turn, param):
    return "k-ladder-%s-%s-%s" % (family, "straight" if (family, param, turn) == ("lines", 0, "convex") else turn, "x" if family == "exact" else ("n%03d" % param if family == "chords" else "k%04d" % param))


def kink_of(family, param):
    """Degrees that each joint of the chain bends by."""
    return 0.0 if family == "exact" else 90.0 / param if family == "chords" else param / 1000.0  # arcs and lines: thousandths of a degree


def point(angle, r=R):
    return (r * math.cos(math.radians(angle)), r * math.sin(math.radians(angle)))


def pieces(family, param):
    """[("line", P, Q) or ("arc", P, M, Q)] of the convex corner from (R, 0) to (0, R) around the origin (P and Q on the circle, M the middle of an arc)."""
    if family == "exact":
        return [("arc", point(0), point(45), point(90))]
    if family == "chords":
        return [("line", point(j * 90.0 / param), point((j + 1) * 90.0 / param)) for j in range(param)]
    half = ARC_ANGLE / 2 - param / 2000.0  # half the angle of an arc: the chord is the same, a flatter arc leaves a bend of `param` thousandths of a degree at each joint
    out = []
    for j in range(3):
        p, q = point(j * ARC_ANGLE), point((j + 1) * ARC_ANGLE)
        mid = ((p[0] + q[0]) / 2, (p[1] + q[1]) / 2)
        chord = math.dist(p, q)
        sag = chord / 2 * math.tan(math.radians(half) / 2)
        out.append(("arc", p, (mid[0] + sag * mid[0] / math.hypot(*mid), mid[1] + sag * mid[1] / math.hypot(*mid)), q))
    return out


def length_of(piece, family, param):
    if piece[0] == "line":
        return math.dist(piece[1], piece[2])
    if family == "exact":
        return R * math.pi / 2
    half = math.radians(ARC_ANGLE / 2 - param / 2000.0)
    return math.dist(piece[1], piece[3]) / (2 * math.sin(half)) * 2 * half


def lines_path(turn, param):
    """The points of the three straight pieces of a `lines` side: from (0, 0) along x, each piece turned from the last by `param` thousandths of a degree, toward the material (convex) or away."""
    k = math.radians(param / 1000.0) * (1 if turn == "convex" else -1)
    pts = [(0.0, 0.0)]
    for j in range(3):
        pts.append((pts[-1][0] + SEG * math.cos(j * k), pts[-1][1] + SEG * math.sin(j * k)))
    return pts


def lines_outline(turn, param):
    pts = lines_path(turn, param)
    x = pts[-1][0]
    return [("line", a, b) for a, b in zip(pts, pts[1:])] + [("line", pts[-1], (x, 2 * SEG)), ("line", (x, 2 * SEG), (0.0, 2 * SEG)), ("line", (0.0, 2 * SEG), (0.0, 0.0))]


def outline(turn, corner):
    """The closed outline (counterclockwise) of the block, 2D: [("line", P, Q) | ("arc", P, M, Q)]. The concave corner is the convex one reflected through the middle of its chord, so that
    its pieces run from (R, 0) to (0, R) around (R, R)."""
    if turn == "concave":
        flip = lambda p: (R - p[0], R - p[1])  # noqa: E731
        corner = [(c[0],) + tuple(flip(p) for p in reversed(c[1:])) for c in reversed(corner)]
        arms = [(-L, -L), (L, -L), (L, 0.0), (R, 0.0), (0.0, R), (0.0, L), (-L, L)]
    else:
        arms = [(-L, -L), (R, -L), (R, 0.0), (0.0, R), (-L, R)]
    start = arms.index((R, 0.0))
    path = [("line", a, b) for a, b in zip(arms[:start], arms[1:start + 1])] + corner + [("line", a, b) for a, b in zip(arms[start + 1:], arms[start + 2:] + arms[:1])]
    return path


def target_of(turn, family, param):
    """(the middle point of the top edge of the middle piece, its length) in mm."""
    if family == "lines":
        a, b = lines_path(turn, param)[1:3]
        return [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, H], SEG
    corner = pieces(family, param)
    piece = corner[len(corner) // 2]
    mid = ((piece[1][0] + piece[2][0]) / 2, (piece[1][1] + piece[2][1]) / 2) if piece[0] == "line" else piece[2]
    if turn == "concave":
        mid = (R - mid[0], R - mid[1])
    return [mid[0], mid[1], H], length_of(piece, family, param)


def shape_of(turn, family, param):
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge, BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakeWire
    from OCP.BRepPrimAPI import BRepPrimAPI_MakePrism
    from OCP.GC import GC_MakeArcOfCircle
    from OCP.gp import gp_Pnt, gp_Vec

    pnt = lambda p: gp_Pnt(p[0], p[1], 0.0)  # noqa: E731
    wire = BRepBuilderAPI_MakeWire()
    for piece in lines_outline(turn, param) if family == "lines" else outline(turn, pieces(family, param)):
        edge = BRepBuilderAPI_MakeEdge(pnt(piece[1]), pnt(piece[2])) if piece[0] == "line" else BRepBuilderAPI_MakeEdge(GC_MakeArcOfCircle(pnt(piece[1]), pnt(piece[2]), pnt(piece[3])).Value())
        wire.Add(edge.Edge())
    return BRepPrimAPI_MakePrism(BRepBuilderAPI_MakeFace(wire.Wire()).Face(), gp_Vec(0.0, 0.0, H)).Shape()


def write(folder, family, turn, param):
    """Writes the STEP file of a ladder step and its targets file under `folder`/targets/; returns the stem of the name (without `__ours.step`)."""
    from OCP.Message import Message, Message_PrinterOStream
    from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer

    Message.DefaultMessenger_s().RemovePrinters(Message_PrinterOStream.get_type_descriptor_s())  # the writer prints a page of progress for every file
    stem = name_of(family, turn, param)
    writer = STEPControl_Writer()
    writer.Transfer(shape_of(turn, family, param), STEPControl_AsIs)
    if writer.Write("%s/%s__ours.step" % (folder, stem)) != 1:
        raise OSError("cannot write %s" % stem)
    mid, length = target_of(turn, family, param)
    kink = kink_of(family, param)
    target = {"mid_mm": mid, "length_mm": length, "kind": "any", "stratum": "ladder", "places": ["E1"], "why": "ladder @E1: %s %s, piega %g gradi" % (family, turn, kink)}
    os.makedirs(folder + "/targets", exist_ok=True)
    with open("%s/targets/%s__ours.json" % (folder, stem), "w", encoding="utf-8") as f:
        json.dump({"schema": "solidify-probe-targets", "version": 1, "file": "%s__ours.step" % stem, "frame": "step", "faces": [], "edges": [target]}, f, indent=1)
        f.write("\n")
    return stem


if __name__ == "__main__":
    if sys.argv[1:2] != ["write"] or len(sys.argv) != 3:
        sys.exit(__doc__)
    for s in specs():
        write(sys.argv[2], *s)
    print("%d files in %s" % (len(specs()), sys.argv[2]))
