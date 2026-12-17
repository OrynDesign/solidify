#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Judges a STEP file against the mesh it comes from, in both directions, and says which face is to blame.

The gate judges a result by the distance of the VERTICES of the mesh from its faces (`Deviation:` of the converter,
`check_distance.py`), the volume, the area and the box (`verify_step.py`). A surface can pass through every vertex
and still leave the mesh between them: a B-spline face of `--nurbs` that bulges by 0.3 mm over a strip of facets whose
corners it touches, a face of the wrong family that touches the corners, a face that is not where the mesh is. This
script looks between the corners.

Usage (the interpreter with `cadquery-ocp` and `numpy`, see `doc/building.md`; one file at a time, a light job):

    venv/bin/python scripts/check_fidelity.py model.stl model.step [--unit um|mm|cm|m|in|ft] [--json out.json]
                                               [--all] [--top N] [--deflection MM] [--max-triangles N] [--timing]

and, for a program, `check_fidelity.fidelity(mesh_path, step_path, unit="mm")`: a dict with `verdict` ("PASS" or
"FAIL"), `failed` (the names of the checks that failed), `checks` (each with `ok`, `detail` and the faces to blame,
numbered from 1 as the kernel reads them), one entry per face and the numbers. The STL is read as `verify_step.py`
reads it (binary or ASCII; 3MF: convert to STL first), `--unit` is the unit of the STL and of the STEP file. Exit status
0 on PASS, 1 on FAIL.

What is measured. Every face of the STEP file is tessellated (`BRepMesh`) at a quarter of the uncertainty that the file
declares; its nodes, the middle of each edge of the tessellation and the centre of each triangle, all placed ON the
surface, are the points of the result. The corners, the middle of each edge and the centre of each triangle are the
points of the mesh. Each point of the result is measured against the nearest triangle of the mesh (exact distance, a
bounding-volume tree in numpy: 200,000 points against 50,000 triangles in a few seconds) and each point of the mesh
against the nearest triangle of the tessellation of the result, which says which face owns it.

The checks (their names in the verdict), per face unless said:
  valid         `BRepCheck_Analyzer` (and, when the shape is not valid, which faces).
  family        a torus face that passes through the axis of its torus (its radius there is negative), a face of no area.
  tessellation  a face that the kernel gives no triangles for (it is tried again, alone, at coarser deflections first).
  corners       the corners of the mesh that a face owns are not farther from it than CORNER x the larger of the declared
                uncertainty and CORNER_NOISE units of the noise of the numbers of the mesh, or than CORNER_FACET of the
                longest side of the triangles at the corner, if that is more.
  surface       every point of the face against the mesh: the distance over what is allowed there (the ratio) is 1 at most.
  cover         the same for the points of the mesh against the result (a missing face, a hole, a face that is too small).
  box           no point of a face is beyond the box of the mesh by more than the noise of the numbers, and, where the result
                has curved faces and the face passes `surface` (a face that wanders inside is excused nothing), by more than
                BOX_SAG x the sagitta of the triangle nearest to it: (h / 2) tan(theta / 4) with h the longest side and theta
                the turn at its edges. A result of planes alone is held to the noise (as `verify_step.py` does).
  volume, area  the kernel's against the mesh's, with the limits of `verify_step.py`.

What is allowed at a point is a sum of what can explain the distance, every term a multiple of a size that the data give,
never millimetres: FIT x the residual of the face at the corners it owns (the surface is fitted to them, it does not go
through each), DECLARED x the declared uncertainty, NOISE x the noise of the f32 numbers of the mesh where its largest
coordinate lies, TESS x the deflection of the tessellation, and SAG x the sag of the triangles nearest to the point: how
far a smooth surface through their corners may lie off them, read from the turn of the mesh itself (`mesh_facts`: the
facets of a circle of N segments, of a sphere, of a strip of a cylinder, the rim of a hole). The constants are at the
head of the verdict part, each with the reason for its value; `fidelity(..., fit=, sag=, ...)` tries others.

What it does not see. A surface that differs from the mesh by less than the sag of the facets, however wrong its
family (a sphere of the radius of a torus's tube, where the facets are coarse): the mesh cannot say. A distance beyond
FAR x the size of the mesh is only a lower bound. A result whose corners are all off by the same small amount (within
CORNER x the uncertainty) shows only in the box, the volume and the area, which for a flat part are held to 1e-5.
The measure of an input that is not a closed solid, or of a file with no declared uncertainty, is as good as the
tessellation (deflection 1e-5 of the size of the mesh at least).
"""
import argparse
import json
import math
import re
import sys
import time

import verify_step as vs

try:
    import numpy as np
except ImportError:  # the module stays importable (scripts/test_check_fidelity.py skips what needs numpy)
    np = None
try:
    from OCP.BRep import BRep_Tool
    from OCP.BRepAdaptor import BRepAdaptor_Surface
    from OCP.BRepCheck import BRepCheck_Analyzer
    from OCP.BRepGProp import BRepGProp
    from OCP.BRepMesh import BRepMesh_IncrementalMesh
    from OCP.BRepTools import BRepTools
    from OCP.GProp import GProp_GProps
    from OCP.TopAbs import TopAbs_FACE, TopAbs_SOLID
    from OCP.TopLoc import TopLoc_Location
    from OCP.TopoDS import TopoDS
except ImportError:
    HAVE_OCC = False
else:
    HAVE_OCC = np is not None

TINY = 1e-300


# ---------------------------------------------------------------------------------------------------------------
# Nearest triangle: a bounding-volume tree over the triangles, queried for many points at once with numpy.
# ---------------------------------------------------------------------------------------------------------------
def dot(a, b):
    return np.einsum("ij,ij->i", a, b)


def cross(a, b):
    """`np.cross` of two (m, 3) arrays, with the arithmetic of numpy's (a1 b2 - a2 b1 and so on, so the same bits) and none of its
    bookkeeping: the search makes a hundred million of them."""
    return np.stack([a[:, 1] * b[:, 2] - a[:, 2] * b[:, 1], a[:, 2] * b[:, 0] - a[:, 0] * b[:, 2], a[:, 0] * b[:, 1] - a[:, 1] * b[:, 0]], axis=1)


def point_triangle_d2(p, a, b, c):
    """The squared distance from each point p[i] to the triangle (a[i], b[i], c[i]); all arrays are (m, 3)."""
    ab, bc, ca = b - a, c - b, a - c
    ap, bp, cp = p - a, p - b, p - c
    n = cross(ab, -ca)
    nn = dot(n, n)

    def segment(e, q):  # to the segment that starts where q is measured from and runs by e
        t = np.clip(dot(q, e) / np.maximum(dot(e, e), TINY), 0.0, 1.0)
        d = q - t[:, None] * e
        return dot(d, d)

    edge = np.minimum(np.minimum(segment(ab, ap), segment(bc, bp)), segment(ca, cp))
    inside = (dot(cross(ab, ap), n) >= 0) & (dot(cross(bc, bp), n) >= 0) & (dot(cross(ca, cp), n) >= 0) & (nn > 0)
    plane = dot(ap, n) ** 2 / np.maximum(nn, TINY)
    return np.where(inside, np.minimum(plane, edge), edge)  # a flat or empty triangle is its edges


def box_d2(p, low, high):
    d = np.maximum(np.maximum(low - p, p - high), 0.0)
    return dot(d, d)


PIECES = 3  # the tree searches at most this many times as many pieces as there are triangles


def subdivide(a, b, c):
    """The triangles with the big ones cut into smaller similar ones, so that no box of the tree is large and
    thin (a flat face of a part is a few huge triangles, and the boxes of such triangles hold half the part:
    a search would test hundreds of them for each point). The size of the pieces is the one that gives at most
    PIECES pieces for each triangle on average (the number of pieces of a triangle is the square of how many
    times its longest side holds the size), so that a mesh of triangles of one size is not cut at all.
    Returns the corners of the pieces and the triangle each piece belongs to."""
    longest = np.maximum(np.maximum(np.linalg.norm(b - a, axis=1), np.linalg.norm(c - b, axis=1)), np.linalg.norm(a - c, axis=1))
    pieces = lambda size: np.maximum(np.ceil(longest / size), 1.0)  # a float: the squares of absurd sizes must not overflow
    budget = PIECES * len(a)
    low, high = max(longest.min(), 1e-9 * longest.max(), TINY), max(longest.max(), TINY)  # no piece needs to be smaller than the smallest triangle, or than a billionth of the largest
    if (pieces(low) ** 2).sum() <= budget:
        high = low
    else:  # the smallest size that stays within the budget (the count only falls as the size grows)
        for _ in range(60):
            mid = math.sqrt(low * high)
            low, high = (low, mid) if (pieces(mid) ** 2).sum() <= budget else (mid, high)
    size = high
    k = pieces(size).astype(np.int64)
    parent, pa, pb, pc = [], [], [], []
    for n in np.unique(k):
        which = np.flatnonzero(k == n)
        up = np.array([(i, j) for i in range(n) for j in range(n - i)])  # the piece (i, j), (i + 1, j), (i, j + 1)
        down = np.array([(i, j) for i in range(n) for j in range(n - i - 1)]).reshape(-1, 2)  # (i + 1, j), (i + 1, j + 1), (i, j + 1)
        for base, corners in ((up, ((0, 0), (1, 0), (0, 1))), (down, ((1, 0), (1, 1), (0, 1)))):
            for (di, dj), out in zip(corners, (pa, pb, pc)):
                i, j = (base[:, 0] + di)[None, :, None], (base[:, 1] + dj)[None, :, None]
                out.append((a[which][:, None, :] + (i * (b - a)[which][:, None, :] + j * (c - a)[which][:, None, :]) / n).reshape(-1, 3))
            parent.append(np.repeat(which, len(base)))
    return np.concatenate(pa), np.concatenate(pb), np.concatenate(pc), np.concatenate(parent)


class Tree:
    """Exact nearest-triangle search. A perfect binary tree over the triangles (cut into pieces first, see
    `subdivide`), split at the median of the centroids along the widest axis, built level by level with sorts
    (no Python loop per node); a query first walks down to the nearest leaf for an upper bound, then visits
    only the boxes that bound allows."""

    def __init__(self, a, b, c, leaf=4):
        a, b, c, self.parent = subdivide(a, b, c)
        self.a, self.b, self.c = a, b, c
        n = len(a)
        low, high = np.minimum(np.minimum(a, b), c), np.maximum(np.maximum(a, b), c)
        self.piece_low, self.piece_high = low, high
        centre = (a + b + c) / 3
        self.depth = max(0, int(math.log2(max(n, 1) / leaf)))
        order = np.arange(n)
        bounds = np.array([0, n])
        for _ in range(self.depth):
            starts, stops = bounds[:-1], bounds[1:]
            at = centre[order]
            axis = (np.maximum.reduceat(at, starts) - np.minimum.reduceat(at, starts)).argmax(axis=1)
            segment = np.repeat(np.arange(len(starts)), stops - starts)
            order = order[np.lexsort((at[np.arange(n), axis[segment]], segment))]
            halves = np.empty(2 * len(bounds) - 1, dtype=np.int64)
            halves[0::2], halves[1::2] = bounds, (bounds[:-1] + bounds[1:]) // 2
            bounds = halves
        self.order, self.starts, self.stops = order, bounds[:-1], bounds[1:]
        self.low, self.high = [None] * (self.depth + 1), [None] * (self.depth + 1)
        self.low[-1] = np.minimum.reduceat(low[order], self.starts)
        self.high[-1] = np.maximum.reduceat(high[order], self.starts)
        for k in range(self.depth - 1, -1, -1):
            self.low[k] = np.minimum(self.low[k + 1][0::2], self.low[k + 1][1::2])
            self.high[k] = np.maximum(self.high[k + 1][0::2], self.high[k + 1][1::2])

    def nearest(self, points, chunk=8192, limit=None):
        """(distance, triangle index) of the nearest triangle, for each point. With a `limit`, a point that has no
        triangle within it gets the distance of the nearest triangle of the leaf it walked down to, which is more
        than the limit and no less than the true distance (a search that must go on through every triangle that is
        about as far, as for the points in the middle of a sphere, would take minutes to say that they are far)."""
        points, back = np.unique(points, axis=0, return_inverse=True)  # a point is asked once (a node on the edge of two faces is a point of both: a fifth to two fifths of them)
        distance, triangle = np.empty(len(points)), np.empty(len(points), dtype=np.int64)
        for s in range(0, len(points), chunk):
            d2, t = self._nearest(points[s : s + chunk], math.inf if limit is None else limit * limit)
            distance[s : s + chunk], triangle[s : s + chunk] = np.sqrt(d2), t
        return distance[back.reshape(-1)], triangle[back.reshape(-1)]

    def _leaves(self, p, pi, leaf, bound=None):
        """Every piece of the leaves `leaf` for the points `pi` (sorted): (point, piece, squared distance). With a `bound` (the
        squared distance that each point is known to have to some piece), only the pieces whose own box is within it: the others
        are farther than the bound, so they are neither the nearest nor as near as it (the margin is the one of the boxes)."""
        count = self.stops[leaf] - self.starts[leaf]
        total = int(count.sum())
        at = np.repeat(pi, count)
        within = np.arange(total) - np.repeat(np.cumsum(count) - count, count)
        tri = self.order[np.repeat(self.starts[leaf], count) + within]
        if bound is not None:
            near = box_d2(p[at], self.piece_low[tri], self.piece_high[tri]) <= bound[at] * (1 + 1e-9)
            at, tri = at[near], tri[near]
        return at, tri, point_triangle_d2(p[at], self.a[tri], self.b[tri], self.c[tri])

    def _nearest(self, p, limit2):
        m = len(p)
        leaf = np.zeros(m, dtype=np.int64)
        for level in range(self.depth):  # the nearer child, all the way down (of two boxes that hold the point, the one with the nearer centre)
            side = [2 * leaf, 2 * leaf + 1]
            low, high = [self.low[level + 1][x] for x in side], [self.high[level + 1][x] for x in side]
            box = [box_d2(p, lo, hi) for lo, hi in zip(low, high)]
            middle = [dot(*[(lo + hi) / 2 - p] * 2) for lo, hi in zip(low, high)]
            leaf = np.where((box[0] < box[1]) | ((box[0] == box[1]) & (middle[0] <= middle[1])), side[0], side[1])
        at, tri, d2 = self._leaves(p, np.arange(m), leaf)
        first = np.flatnonzero(np.r_[True, at[1:] != at[:-1]])
        bound = np.minimum.reduceat(d2, first)
        out_d = bound.copy()  # what the walk down found: the answer for a point that has nothing within the limit
        out_t = np.empty(m, dtype=np.int64)
        hit = np.flatnonzero(d2 == np.repeat(bound, np.diff(np.r_[first, len(at)])))
        hit = hit[np.unique(at[hit], return_index=True)[1]]
        out_t[at[hit]] = self.parent[tri[hit]]
        reach = np.minimum(bound, limit2)
        pi, node = np.arange(m), np.zeros(m, dtype=np.int64)
        for level in range(self.depth + 1):
            keep = box_d2(p[pi], self.low[level][node], self.high[level][node]) <= reach[pi] * (1 + 1e-9)
            pi, node = pi[keep], node[keep]
            if level < self.depth:
                pi, node = np.repeat(pi, 2), (2 * node[:, None] + np.array([0, 1])).ravel()
        other = node != leaf[pi]  # the leaf of the walk down was measured whole: the pieces of the others are all that is left
        pi, node = pi[other], node[other]
        at, tri, d2 = self._leaves(p, pi, node, bound) if len(pi) else (pi, node, np.empty(0))
        if len(at):
            first = np.flatnonzero(np.r_[True, at[1:] != at[:-1]])
            best = np.minimum.reduceat(d2, first)
            hit = np.flatnonzero(d2 == np.repeat(best, np.diff(np.r_[first, len(at)])))
            hit = hit[np.unique(at[hit], return_index=True)[1]]
            points = at[first]
            better = best < out_d[points]  # beyond the limit the walk down may have done better than the boxes that were visited
            out_d[points[better]], out_t[at[hit][better]] = best[better], self.parent[tri[hit]][better]
        return out_d, out_t


# ---------------------------------------------------------------------------------------------------------------
# The mesh: corners, welded topology and the sag of its facets.
# ---------------------------------------------------------------------------------------------------------------
CREASE = 1.0  # rad: a turn of the mesh across an edge beyond this is a crease of the model, not a chord (see `mesh_facts`)


def mesh_facts(a, b, c):
    """What the checks need to know about a mesh, from the mesh alone: a dict with `corner` (the welded corners,
    (v, 3)), `edge_a` and `edge_b` (the corner ids of each unique edge), `edge_t` (the one or two triangles that
    share it, (e, 2)), `edge_turn` (the angle between their normals), `longest` (the longest side of each
    triangle), `reach` (the longest side at each corner), `area` and `sag`, the bulge of each triangle:

    how far a smooth surface through the corners of a facet can lie off it, read from the turn of the mesh itself.
    Across each edge the surface turns by the angle between the two normals while the facet is as high as the
    triangle is over that edge (the lower of the two triangles: where a flat face meets a fillet, only the
    narrow facet of the fillet bends), so the bulge towards that edge is height * angle / 8 (a circle of N segments:
    side * (2 pi / N) / 8 = r pi^2 / (2 N^2), the sagitta). The terms of the three edges add up (the bulge of a
    facet on a sphere comes from all its directions; a strip of a cylinder, with two edges that turn and a
    diagonal that does not, gets twice its sagitta, a margin). An edge that turns by more than CREASE is a crease
    of the model and gives nothing here: no exporter chords a smooth surface that coarsely (a hexagon, 1.05 rad
    a side, is the coarsest circle anyone calls round; the usual angular deflection is 0.1 to 0.5 rad).
    A crease that follows a curve (the rim of a hole or a boss) is a chain of edges whose own turn, seen in the
    plane of the face, bulges the same way: the triangles on a crease edge also get length * angle / 8, where the
    angle is how much the chain turns at the end of the edge where it turns least (the chain continues the
    straightest way; at the corner of a box there is no such way, the edges are at a right angle, and nothing
    is added). A facet may be two triangles (the two halves of a strip of a cylinder), so each triangle takes
    the largest sag of itself and the three that touch it."""
    n = len(a)
    flat = np.stack([a, b, c], axis=1).reshape(-1, 3)
    corner, ids = np.unique(flat, axis=0, return_inverse=True)
    ids = ids.reshape(-1, 3)
    cross = np.cross(b - a, c - a)
    length = np.linalg.norm(cross, axis=1)
    unit = cross / np.maximum(length, TINY)[:, None]
    sides = np.stack([np.linalg.norm(b - a, axis=1), np.linalg.norm(c - b, axis=1), np.linalg.norm(a - c, axis=1)], axis=1)
    height = np.where(sides > 0, length[:, None] / np.maximum(sides, TINY), 0.0)
    first, second = ids, ids[:, [1, 2, 0]]
    low, high = np.minimum(first, second).ravel(), np.maximum(first, second).ravel()
    key = low.astype(np.int64) * len(corner) + high
    order = np.argsort(key, kind="stable")
    sorted_key = key[order]
    starts = np.flatnonzero(np.r_[True, sorted_key[1:] != sorted_key[:-1]])
    sizes = np.diff(np.r_[starts, 3 * n])
    one, two = order[starts], order[starts + (sizes > 1)]  # an edge of more than two triangles: the first two
    edge_t = np.stack([one // 3, two // 3], axis=1)
    edge_a, edge_b = low[one], high[one]
    turn = np.where(sizes > 1, np.arccos(np.clip(np.abs(dot(unit[edge_t[:, 0]], unit[edge_t[:, 1]])), 0.0, 1.0)), 0.0)
    smooth = turn < CREASE
    narrow = np.minimum(height[edge_t[:, 0], one % 3], height[edge_t[:, 1], two % 3])  # where a surface turns across an edge, the narrower side bends
    sag = np.zeros(n)
    for t in (0, 1):
        np.add.at(sag, edge_t[:, t], np.where(smooth & (sizes > 1) & ((t == 0) | (edge_t[:, 1] != edge_t[:, 0])), narrow * turn / 8, 0.0))
    # the creases, as chains
    crease = np.flatnonzero(~smooth)
    if len(crease):
        ends = np.concatenate([edge_a[crease], edge_b[crease]])
        away = np.concatenate([corner[edge_b[crease]] - corner[edge_a[crease]], corner[edge_a[crease]] - corner[edge_b[crease]]])
        owner = np.concatenate([crease, crease])
        by_end = np.argsort(ends, kind="stable")
        ends, away, owner = ends[by_end], away[by_end], owner[by_end]
        group = np.flatnonzero(np.r_[True, ends[1:] != ends[:-1]])
        size = np.diff(np.r_[group, len(ends)])
        base = np.repeat(group, size)
        others = np.repeat(size - 1, size)
        at = np.repeat(np.arange(len(ends)), others)
        within = np.arange(others.sum()) - np.repeat(np.cumsum(others) - others, others)
        partner = base[at] + within + (within >= (at - base[at]))
        d, e = away[at], away[partner]
        cosine = -dot(d, e) / np.maximum(np.linalg.norm(d, axis=1) * np.linalg.norm(e, axis=1), TINY)
        bend = np.arccos(np.clip(cosine, -1.0, 1.0))
        straightest = np.full(len(ends), np.inf)
        np.minimum.at(straightest, at, bend)
        worst = np.zeros(len(edge_a))
        np.maximum.at(worst, owner, np.where(straightest < CREASE, straightest, 0.0))
        edge_length = np.linalg.norm(corner[edge_b[crease]] - corner[edge_a[crease]], axis=1)
        extra = np.zeros(len(edge_a))
        extra[crease] = edge_length * worst[crease] / 8
        np.add.at(sag, edge_t[:, 0], extra)
        np.add.at(sag, edge_t[:, 1], np.where(edge_t[:, 1] != edge_t[:, 0], extra, 0.0))
    neighbour = np.full((n, 3), -1, dtype=np.int64)  # the triangle across each edge; the sag of a facet is the largest of its own and its neighbours'
    paired = sizes > 1
    neighbour[edge_t[paired, 0], one[paired] % 3] = edge_t[paired, 1]
    neighbour[edge_t[paired, 1], two[paired] % 3] = edge_t[paired, 0]
    near = np.where(neighbour >= 0, sag[np.maximum(neighbour, 0)], 0.0)
    reach = np.zeros(len(corner))  # the longest side of the triangles at each corner: the resolution of the mesh there
    np.maximum.at(reach, ids.ravel(), np.repeat(sides.max(axis=1), 3))
    return {"corner": corner, "edge_a": edge_a, "edge_b": edge_b, "edge_t": edge_t, "edge_turn": np.where(sizes > 1, turn, 0.0),
            "area": length / 2, "sag": np.maximum(sag, near.max(axis=1)), "longest": sides.max(axis=1), "reach": reach}


# ---------------------------------------------------------------------------------------------------------------
# The result: the STEP file, its declared uncertainty and a tessellation of each face.
# ---------------------------------------------------------------------------------------------------------------
UNCERTAINTY = re.compile(rb"UNCERTAINTY_MEASURE_WITH_UNIT\(\s*LENGTH_MEASURE\(\s*([-+0-9.eE]+)\s*\)")


def declared_uncertainty(path):
    """The uncertainty a STEP file declares for its lengths, in the unit of the file; None when it says none."""
    with open(path, "rb") as f:
        tail = b""
        while chunk := f.read(1 << 22):
            found = UNCERTAINTY.search(tail + chunk)
            if found:
                return float(found.group(1))
            tail = chunk[-512:]
    return None


def read_step(path):
    shape = vs.read_shape(path)
    if shape is None:
        sys.exit(f"FAIL: OpenCASCADE cannot read {path}")
    return shape


ANGULAR = 0.3  # rad: the tessellation turns by at most this between neighbouring facets, whatever the deflection
RETRIES = (4, 16, 64, 256)  # a face that gets no triangles at a deflection is tried again at this many times it


def triangulation_of(face):
    """The nodes (n, 3), the parameters (n, 2) and the triangles (m, 3, from 0) that the tessellation gave a
    face, or None when it gave none."""
    location = TopLoc_Location()
    mesh = BRep_Tool.Triangulation_s(face, location)
    if mesh is None or mesh.NbTriangles() == 0:
        return None
    move = None if location.IsIdentity() else location.Transformation()
    node = []
    for k in range(1, mesh.NbNodes() + 1):
        p = mesh.Node(k) if move is None else mesh.Node(k).Transformed(move)
        node.append((p.X(), p.Y(), p.Z()))
    uv = [(mesh.UVNode(k).X(), mesh.UVNode(k).Y()) for k in range(1, mesh.NbNodes() + 1)] if mesh.HasUVNodes() else [(0.0, 0.0)] * len(node)
    tri = [tuple(x - 1 for x in mesh.Triangle(k).Get()) for k in range(1, mesh.NbTriangles() + 1)]
    return np.array(node, dtype=float), np.array(uv, dtype=float), np.array(tri, dtype=np.int64)


def face_area(face):
    props = GProp_GProps()
    BRepGProp.SurfaceProperties_s(face, props)
    return props.Mass()


def covered(found, exact):
    """The share of the area of a face that its triangles cover (0 for a face with none; the triangles are chords,
    so a good tessellation covers a little less than all)."""
    if found is None:
        return 0.0
    node, _, tri = found
    a, b, c = node[tri[:, 0]], node[tri[:, 1]], node[tri[:, 2]]
    return float(np.linalg.norm(np.cross(b - a, c - a), axis=1).sum() / 2 / max(exact, TINY))


MISSING = 0.05  # a face whose tessellation covers less than 1 - this of its area is tessellated again at a coarser deflection
# (a good one covers a little less than all: the chord error is d / (3 r) of a cylinder of radius r at deflection d, and the
# kernel's own area of a free-form face is a percent or so off)


def tessellate(shape, faces, deflection, max_triangles):
    """Tessellates the shape and returns, as numpy arrays, the nodes of all its faces (`node`, `uv`, `node_face`)
    and their triangles (`tri` on global node ids, `tri_face`), with the deflection that was used for each face
    (`deflection`, 0 for a face that got no triangles, `missing` lists those, `short` those whose triangles cover
    less than they should). It starts at `deflection` and coarsens it, all the faces together, while there are
    more than `max_triangles` triangles (the sampling needs to be as fine as the mesh, not as fine as the declared
    uncertainty of a file that is far more precise than its mesh). The kernel gives up on some faces at a very
    small deflection (no triangles, or triangles that leave a part of the face bare): such a face is tried again,
    alone, at coarser ones."""
    exact = [face_area(face) for face in faces]
    before = math.inf
    while True:
        BRepMesh_IncrementalMesh(shape, deflection, False, ANGULAR, False)  # not in parallel: the server is shared
        found = [triangulation_of(face) for face in faces]
        count = sum(len(f[2]) for f in found if f)
        if count <= max(max_triangles, 1.05 * len(faces)) or count > 0.9 * before:  # nor beyond that: a face has a triangle at least, and a coarser deflection takes no more away
            break
        BRepTools.Clean_s(shape)
        before = count
        deflection *= min(100.0, max(1.5, 1.1 * count / max_triangles))
    used = [deflection if f else 0.0 for f in found]
    share = [covered(f, e) for f, e in zip(found, exact)]
    for i, face in enumerate(faces):
        if share[i] >= 1 - MISSING:
            continue
        best = (found[i], share[i], used[i])
        for factor in RETRIES:
            BRepTools.Clean_s(face)
            BRepMesh_IncrementalMesh(face, deflection * factor, False, ANGULAR, False)
            again = triangulation_of(face)
            if covered(again, exact[i]) > best[1] + MISSING:  # better by a margin: not for the sake of a hair
                best = (again, covered(again, exact[i]), deflection * factor)
            if best[1] >= 1 - MISSING:
                break
        if best[0] is not found[i]:
            found[i], share[i], used[i] = best
        else:  # none of the retries was better: the first tessellation is back (the retries cleaned it)
            BRepTools.Clean_s(face)
            BRepMesh_IncrementalMesh(face, deflection, False, ANGULAR, False)
            found[i] = triangulation_of(face)
    nodes = [f[0] if f else np.zeros((0, 3)) for f in found]
    first = np.cumsum([0] + [len(x) for x in nodes[:-1]])
    return {
        "node": np.concatenate(nodes) if nodes else np.zeros((0, 3)),
        "uv": np.concatenate([f[1] if f else np.zeros((0, 2)) for f in found]),
        "tri": np.concatenate([(f[2] if f else np.zeros((0, 3), dtype=np.int64)) + first[i] for i, f in enumerate(found)]),
        "node_face": np.repeat(np.arange(len(faces)), [len(x) for x in nodes]),
        "tri_face": np.repeat(np.arange(len(faces)), [len(f[2]) if f else 0 for f in found]),
        "deflection": np.array(used),
        "area": np.array(exact),
        "share": np.array(share),
        "missing": [i for i, f in enumerate(found) if f is None],
        "short": [i for i, x in enumerate(share) if found[i] is not None and x < 1 - MISSING],
        "triangles": sum(len(f[2]) for f in found if f),
    }


def surface_kind(face):
    return BRepAdaptor_Surface(face, False).GetType().name.replace("GeomAbs_", "").lower()


def result_samples(t, faces, kinds):
    """The points of the result that are measured, all on the surfaces of the faces: the nodes of the tessellation,
    the middle of each of its edges and the centre of each triangle (the last two are at the parameters midway, so
    that they are on the surface and not on the chord, which lies inside it by the sag of the tessellation).
    Returns (points, face of each point, parameters of each point)."""
    node, uv, tri = t["node"], t["uv"], t["tri"]
    pair = np.concatenate([tri[:, [0, 1]], tri[:, [1, 2]], tri[:, [2, 0]]])
    pair.sort(axis=1)
    pair = np.unique(pair, axis=0)
    points = np.concatenate([node, (node[pair[:, 0]] + node[pair[:, 1]]) / 2, node[tri].mean(axis=1)])
    parameters = np.concatenate([uv, (uv[pair[:, 0]] + uv[pair[:, 1]]) / 2, uv[tri].mean(axis=1)])
    face = np.concatenate([t["node_face"], t["node_face"][pair[:, 0]], t["tri_face"]])
    flat = np.array([kind == "plane" for kind in kinds])
    surfaces = {}
    curved = np.flatnonzero(~flat[face])
    for k in curved[curved >= len(node)]:  # the nodes are on the surface already
        i = int(face[k])
        if i not in surfaces:
            surfaces[i] = BRepAdaptor_Surface(faces[i], False)
        p = surfaces[i].Value(float(parameters[k, 0]), float(parameters[k, 1]))
        points[k] = (p.X(), p.Y(), p.Z())
    return points, face, parameters


MAX_TRIANGLES = 60_000  # about 200,000 samples
FAR = 0.05  # x the size of the mesh: a distance beyond it is only a lower bound of the true one (`Tree.nearest`)
FINEST = 1e-5  # x the size of the mesh: the deflection never starts below it (a file that declares 1e-7 mm would ask the kernel for 2.5e-8, which it refuses, or for millions of triangles)


def mesh_samples(mesh):
    """The points of the mesh that are measured: its corners, the middle of each edge and the centre of each
    triangle, with the sag that each of them may be off the true surface by (a corner is on it: 0)."""
    corner = mesh["corner"]
    middle = (corner[mesh["edge_a"]] + corner[mesh["edge_b"]]) / 2
    centre = (mesh["a"] + mesh["b"] + mesh["c"]) / 3
    sag = np.concatenate([np.zeros(len(corner)), mesh["sag"][mesh["edge_t"]].max(axis=1), mesh["sag"]])
    return np.concatenate([corner, middle, centre]), sag


def read_triangles(path):
    """The triangles of an STL as an (n, 3, 3) float array (a binary file straight from its bytes, which a mesh of
    millions of triangles needs; an ASCII one, or a binary one that says its count wrongly, as `verify_step.py` reads it)."""
    with open(path, "rb") as f:
        data = f.read()
    count = int.from_bytes(data[80:84], "little") if len(data) >= 84 else 0
    if len(data) >= 84 and 84 + 50 * count == len(data) and count:
        record = np.dtype([("normal", "<f4", 3), ("corner", "<f4", (3, 3)), ("attribute", "<u2")])
        return np.frombuffer(data, dtype=record, count=count, offset=84)["corner"].astype(float)
    return np.array(vs.read_binary_stl(path), dtype=float)


def mesh_size(corners):
    """The box, the signed volume and the area of a mesh (the numbers of `verify_step.stl_facts`, in numpy; the volume is
    taken about the middle of the box, where it loses the least to the rounding of far coordinates)."""
    flat = corners.reshape(-1, 3)
    low, high = flat.min(axis=0), flat.max(axis=0)
    a, b, c = (corners[:, k] - (low + high) / 2 for k in range(3))
    return low, high, float(dot(a, np.cross(b, c)).sum() / 6), float(np.linalg.norm(np.cross(b - a, c - a), axis=1).sum() / 2)


def measure(mesh_path, step_path, unit="mm", deflection=None, max_triangles=MAX_TRIANGLES, clock=None):
    """Measures a STEP file against the mesh it comes from, both ways, and returns the numbers (arrays) that
    `judge` turns into a verdict: for every sample of every face the distance to the mesh and the nearest
    triangle; for every sample of the mesh the distance to the result and the face that is nearest."""
    lap = clock or (lambda what: None)
    scale = vs.MM_PER_UNIT[unit]
    corners = read_triangles(mesh_path) * scale
    mesh = mesh_facts(corners[:, 0], corners[:, 1], corners[:, 2])
    mesh.update(a=corners[:, 0], b=corners[:, 1], c=corners[:, 2], triangles=len(corners),
                tlow=corners.min(axis=1), thigh=corners.max(axis=1))  # the box of each triangle
    largest = float(np.abs(corners).max())
    # the noise of the numbers of the mesh (f32) where its largest coordinate lies, as verify_step reads it
    ulp = vs.NOISE_ULPS * vs.f32_spacing(largest / scale) * scale
    low, high, volume, area = mesh_size(corners)
    mesh.update(low=low, high=high, volume=abs(volume), total_area=area)  # in mm: the corners are
    lap("the mesh")
    shape = read_step(step_path)
    u = declared_uncertainty(step_path)
    u = None if u is None else u * scale
    face_map = vs.sub_shapes(shape, TopAbs_FACE)
    faces = [TopoDS.Face(face_map.FindKey(i)) for i in range(1, face_map.Extent() + 1)]
    kinds = [surface_kind(f) for f in faces]
    if not faces:
        sys.exit(f"FAIL: {step_path} has no faces")
    lap("the step file")
    diagonal = float(np.linalg.norm(mesh["high"] - mesh["low"]))
    first = deflection if deflection is not None else max((u or 0.0) / 4, FINEST * diagonal)
    t = tessellate(shape, faces, first, max_triangles)
    lap(f"the tessellation (deflection {first:.2e}, {len(t['tri'])} triangles)")
    points, face, parameters = result_samples(t, faces, kinds)
    far = max(FAR * diagonal, 8 * SAG * float(mesh["sag"].max()))
    tree = Tree(mesh["a"], mesh["b"], mesh["c"])
    d1, t1 = tree.nearest(points, limit=far)
    lap(f"result to mesh ({len(points)} points)")
    q, q_sag = mesh_samples(mesh)
    result = Tree(*(t["node"][t["tri"][:, k]] for k in range(3)))
    d2, t2 = result.nearest(q, limit=far)
    lap(f"mesh to result ({len(q)} points)")
    torus = [None] * len(faces)  # (ring, tube, the smallest radius at which the face passes the axis): negative where the face crosses it
    for i, kind in enumerate(kinds):
        if kind == "torus":
            shape_ = BRepAdaptor_Surface(faces[i], False).Torus()
            ring, tube = shape_.MajorRadius(), shape_.MinorRadius()
            angle = parameters[face == i, 1]
            torus[i] = (ring, tube, float((ring + tube * np.cos(angle)).min()) if len(angle) else ring)
    valid = BRepCheck_Analyzer(shape).IsValid()
    bad = [] if valid else [i for i, f in enumerate(faces) if not BRepCheck_Analyzer(f).IsValid()]
    lap("validity")
    walls = [f for f, k in zip(faces, kinds) if k == "surfaceofextrusion"]
    if walls:  # the kernel's own integral is unreliable for free-form walls: a tessellation of them, as verify_step does
        mass = vs.extrusion_volume(shape, walls, 1e-5 * diagonal)
    else:
        props = GProp_GProps()
        BRepGProp.VolumeProperties_s(shape, props)
        mass = props.Mass()
    props = GProp_GProps()
    BRepGProp.SurfaceProperties_s(shape, props)
    lap("volume and area")
    return {
        "unit": unit, "scale": scale, "u": u, "ulp": ulp, "diagonal": diagonal, "mesh": mesh, "kinds": kinds, "tessellation": t,
        "points": points, "face": face, "d1": d1, "t1": t1, "q": q, "q_sag": q_sag, "d2": d2, "owner": t["tri_face"][t2],
        "vertices": len(mesh["corner"]), "edges": len(mesh["edge_a"]), "valid": valid, "invalid_faces": bad,
        "solids": vs.sub_shapes(shape, TopAbs_SOLID).Extent(), "volume": mass, "area": props.Mass(), "face_area": t["area"],
        "torus": torus,
    }


# ---------------------------------------------------------------------------------------------------------------
# The verdict. Every limit is a multiple of a size that the data give (never millimetres, never a model).
# ---------------------------------------------------------------------------------------------------------------
# How far a point of the result may be from the mesh: the sum of what can explain it.
FIT = 2.0  # x the residual of the face at the mesh corners it owns: the surface is fitted to them, and between two corners it may be as far as they are
DECLARED = 0.25  # x the uncertainty the file declares, which Solidify sets at four times the largest distance of a corner from its surfaces
SAG = 2.0  # x the sag of the nearest triangles (`mesh_facts`): a smooth surface through the corners bulges out of the facets, and the estimate is exact for a circle and a hair under for a sphere
TESS = 1.0  # x the deflection of the tessellation of the face: the points of the mesh are compared with its chords, which lie inside the surface by that much
NOISE = 1.0  # x the noise of the f32 numbers of the mesh at its largest coordinate (`verify_step.NOISE_ULPS` units in the last place)
FIT_QUANTILE = 1.0  # the residual of a face is this share of its corners' distances, from the nearest (0) to the farthest (1)
CORNER = 8.0  # x the larger of the declared uncertainty and CORNER_NOISE units of noise, or CORNER_FACET of a facet if that is more: no corner of the mesh may be farther than that from the face that owns it (and the residual that widens what a face is allowed stops there)
CORNER_FACET = 0.05  # x the longest side of the triangles at a corner: a result that passes within a twentieth of a facet of a corner is faithful at the resolution of the mesh
# (a thin organic part has free-form walls 0.01 of a facet off two of its corners, which the converter, measuring to the whole surface and not to the trimmed face, calls 5e-5 mm)
CORNER_NOISE = 16.0  # the corners of a mesh scatter about their surfaces by the noise of its numbers, multiplied where surfaces meet at a shallow angle: 7 units at most on the valid files measured
BOX_SAG = 1.5  # a point of a face that passes the samples may be beyond the box of the mesh by this x the sagitta of the nearest triangle, (h / 2) tan(theta / 4): the chord of a facet on a circle (the coordinator's rule)
P999 = 99.9


def per_face(face, values, count, how):
    """`how` (np.maximum, ...) of `values` for each face of `face` (an array of face indices), 0 where a face has none."""
    out = np.zeros(count)
    how.at(out, face, values)
    return out


def quantile_per_face(face, values, count, q):
    """The q-quantile (nearest rank) of `values` over each face, 0 where a face has none."""
    out = np.zeros(count)
    if not len(face):
        return out
    order = np.lexsort((values, face))
    face, values = face[order], values[order]
    first = np.searchsorted(face, np.arange(count), side="left")
    last = np.searchsorted(face, np.arange(count), side="right")
    has = last > first
    out[has] = values[first[has] + np.floor(q * (last[has] - first[has] - 1)).astype(np.int64)]
    return out


def judge(m, fit=FIT, declared=DECLARED, sag=SAG, tess=TESS, noise=NOISE, fit_quantile=FIT_QUANTILE, box_sag=BOX_SAG, corner=CORNER):
    """The verdict on a measurement (`measure`): per face and for the file, with the coefficients as arguments
    so that they can be tried on measurements already made."""
    kinds, t, mesh = m["kinds"], m["tessellation"], m["mesh"]
    count = len(kinds)
    nv, ne = m["vertices"], m["edges"]
    u = m["u"] or 0.0
    face, d1, owner, d2 = m["face"], m["d1"], m["owner"], m["d2"]
    deflection = t["deflection"]
    floor = declared * u + noise * m["ulp"]
    # how far the corners that a face owns are from it (from its tessellation, which is off the surface by the deflection)
    cap = np.maximum(corner * max(u, CORNER_NOISE * m["ulp"]), CORNER_FACET * mesh["reach"])
    chord = tess * deflection[owner[:nv]]
    corner_ratio = per_face(owner[:nv], np.maximum(d2[:nv] - chord, 0.0) / cap, count, np.maximum)
    corners_bad = corner_ratio > 1.0
    residual = quantile_per_face(owner[:nv], np.minimum(d2[:nv], cap + chord), count, fit_quantile)
    allow1 = fit * residual[face] + floor + sag * mesh["sag"][m["t1"]] + tess * deflection[face]
    ratio1 = m["d1"] / allow1
    allow2 = fit * residual[owner[nv:]] + floor + sag * m["q_sag"][nv:] + tess * deflection[owner[nv:]]
    ratio2 = d2[nv:] / allow2
    face_ratio1 = per_face(face, ratio1, count, np.maximum)
    face_ratio2 = per_face(owner[nv:], ratio2, count, np.maximum)
    samples = np.bincount(face, minlength=count)
    # the box: how far each point of the result is beyond the box of the mesh (the corner of a plane, the rim of a boss, the bulge of a patch)
    over = np.maximum(m["points"] - mesh["high"], mesh["low"] - m["points"]).max(axis=1)
    box_noise = vs.box_tolerance([*mesh["low"], *mesh["high"]], None, m["scale"])
    # what the facets allow: the sagitta of the triangles nearest to the point, over the edges that are inside the patch of a face
    centre = owner[nv + ne :]
    edge_t = mesh["edge_t"]
    inside = (centre[edge_t[:, 0]] == centre[edge_t[:, 1]]) & (edge_t[:, 0] != edge_t[:, 1]) & (mesh["edge_turn"] < CREASE)
    turn = np.zeros(len(centre))
    for k in (0, 1):
        np.maximum.at(turn, edge_t[inside, k], mesh["edge_turn"][inside])
    chord_box = np.maximum(mesh["longest"] / 2 * np.tan(turn / 4), mesh["sag"])
    passes = per_face(face, ratio1, count, np.maximum) <= 1.0  # a face that wanders inside is excused nothing
    curved = any(kind != "plane" for kind in kinds)  # a result of planes alone has the corners of the mesh: its faces may be off by the noise and no more
    allowed = box_noise + np.where(passes[face] & curved, box_sag * chord_box[m["t1"]], 0.0)
    stick = per_face(face, over, count, np.maximum).clip(0.0)
    box_bad = per_face(face, over - allowed, count, np.maximum) > 0
    box_tolerance = per_face(face, np.where(over > box_noise, allowed, 0.0), count, np.maximum) + box_noise * (stick <= box_noise)
    # the faces
    family = np.zeros(count, dtype=bool)
    for i, torus in enumerate(m["torus"]):
        family[i] = torus is not None and torus[2] < -m["ulp"]  # the face passes through the axis of its torus: its radius there is negative
    family |= m["face_area"] <= 0
    bad = np.zeros(count, dtype=bool)
    bad[m["invalid_faces"]] = True
    flags = {
        "valid": bad,
        "family": family,
        "tessellation": np.isin(np.arange(count), t["missing"]),
        "corners": corners_bad,
        "surface": face_ratio1 > 1.0,
        "cover": face_ratio2 > 1.0,
        "box": box_bad,
    }
    return {
        "residual": residual, "ratio1": face_ratio1, "ratio2": face_ratio2, "samples": samples, "stick": stick, "box_tolerance": box_tolerance,
        "sagitta": per_face(centre, chord_box, count, np.maximum), "flags": flags, "r1": ratio1, "r2": ratio2, "box_noise": box_noise,
        "corner_ratio": corner_ratio,
    }


CHECKS = ("valid", "family", "tessellation", "corners", "surface", "cover", "box", "volume", "area")


def fidelity(mesh_path, step_path, unit="mm", deflection=None, max_triangles=MAX_TRIANGLES, clock=None, **coefficients):
    """Judges a STEP file against the mesh it comes from. `mesh_path` is an STL (binary or ASCII), `unit` its unit (as
    in `verify_step.py`; the file is read in the same one). Returns a dict: `verdict` ("PASS" or "FAIL"), `failed`
    (the names of the checks that failed), `checks` (for each of CHECKS: `ok`, `detail`, `faces`: the ids, from 1, of
    the faces to blame), `faces` (one entry per face: kind, area, samples, the distance of its samples from the mesh
    and the ratio to what is allowed there, the same for the points of the mesh it owns, how far it sticks out
    of the box, flags) and `numbers`. `coefficients` replace the module's FIT, DECLARED, SAG, TESS, NOISE, FIT_QUANTILE,
    BOX_SAG and CORNER (for trying others on one measurement: the defaults are the verdict)."""
    stages = []
    last = [time.time()]

    def lap(what):
        now = time.time()
        stages.append((what, round(now - last[0], 2)))
        if clock:
            clock(what, now - last[0])
        last[0] = now

    m = measure(mesh_path, step_path, unit, deflection, max_triangles, lap)
    j = judge(m, **coefficients)
    return report_of(m, j, mesh_path, step_path, stages)


def report_of(m, j, mesh_path, step_path, stages=()):
    kinds, t, mesh = m["kinds"], m["tessellation"], m["mesh"]
    count = len(kinds)
    nv, ne = m["vertices"], m["edges"]
    face = m["face"]
    p999 = quantile_per_face(face, m["d1"], count, 0.999)
    mean = per_face(face, m["d1"], count, np.add) / np.maximum(j["samples"], 1)
    peak = per_face(face, m["d1"], count, np.maximum)
    names = {k: np.flatnonzero(v) for k, v in j["flags"].items()}
    faces = []
    for i in range(count):
        flags = [k for k, v in j["flags"].items() if v[i]]
        faces.append({
            "id": i + 1, "kind": kinds[i], "area": float(t["area"][i]), "samples": int(j["samples"][i]),
            "distance": {"max": float(peak[i]), "p999": float(p999[i]), "mean": float(mean[i])},
            "ratio": float(j["ratio1"][i]), "cover_ratio": float(j["ratio2"][i]), "residual": float(j["residual"][i]),
            "stick": float(j["stick"][i]), "stick_allowed": float(j["box_tolerance"][i]), "flags": flags,
        })
    # the volume and the area, as verify_step judges them (the kernel's against the mesh's)
    curved = any(k != "plane" for k in kinds)
    limit = vs.size_limit(curved)
    rel_volume = abs(m["volume"] - mesh["volume"]) / mesh["volume"]
    rel_area = abs(m["area"] - mesh["total_area"]) / mesh["total_area"]
    checks = {}

    def check(name, ok, detail, blame=()):
        checks[name] = {"ok": bool(ok), "detail": detail, "faces": [int(i) + 1 for i in blame]}

    check("valid", m["valid"], "BRepCheck_Analyzer" + ("" if m["valid"] else f": {len(m['invalid_faces'])} faces are not valid"), m["invalid_faces"])
    check("family", not names["family"].size, "no torus face crosses the axis of its torus, no face has no area"
          if not names["family"].size else f"{names['family'].size} faces: a torus face that crosses the axis of its torus, or a face of no area", names["family"])
    check("tessellation", not names["tessellation"].size, "every face has triangles" if not names["tessellation"].size
          else f"{names['tessellation'].size} faces got no triangles from the kernel", names["tessellation"])
    peak = int(np.argmax(j["corner_ratio"])) if count else 0
    check("corners", not names["corners"].size, f"the farthest corner of the mesh from the face that owns it is {j['corner_ratio'][peak]:.3g} of what is allowed"
          f" (face {peak + 1}, {kinds[peak]})" if count else "no faces", names["corners"])
    worst = int(np.argmax(j["ratio1"])) if count else 0
    check("surface", not names["surface"].size, f"worst ratio {j['ratio1'].max():.3g} of the distance from the mesh to what is allowed there"
          f" (face {worst + 1}, {kinds[worst]})" if count else "no faces", names["surface"])
    worst = int(np.argmax(j["ratio2"])) if count else 0
    check("cover", not names["cover"].size, f"worst ratio {j['ratio2'].max():.3g} of the distance of the mesh from the result to what is allowed"
          f" (face {worst + 1}, {kinds[worst]})" if count else "no faces", names["cover"])
    worst = int(np.argmax(j["stick"] / np.maximum(j["box_tolerance"], 1e-300))) if count else 0
    check("box", not names["box"].size, f"worst: face {worst + 1} ({kinds[worst]}) sticks out of the box of the mesh by {j['stick'][worst]:.2e} mm"
          f" (allowed {j['box_tolerance'][worst]:.2e})", names["box"])
    check("volume", rel_volume < limit, f"{m['volume']:.6f} mm3 vs {mesh['volume']:.6f} (relative {rel_volume:.1e}, limit {limit:.0e})")
    check("area", rel_area < limit, f"{m['area']:.6f} mm2 vs {mesh['total_area']:.6f} (relative {rel_area:.1e}, limit {limit:.0e})")
    failed = [name for name in CHECKS if not checks[name]["ok"]]
    covered = mesh["area"][j["r2"][ne:] <= 1.0].sum() / max(mesh["area"].sum(), TINY)
    numbers = {
        "faces": count, "mesh_triangles": mesh["triangles"], "samples": int(len(face)), "mesh_samples": int(len(m["d2"])),
        "uncertainty": m["u"], "noise": m["ulp"], "deflection": float(t["deflection"].max()) if count else 0.0,
        "tessellation_triangles": t["triangles"], "tessellation_short": len(t["short"]), "solids": m["solids"], "vertex_distance_max": float(m["d2"][:nv].max()),
        "mesh_area_covered": float(covered), "volume_relative": float(rel_volume), "area_relative": float(rel_area),
    }
    return {"format": "solidify-fidelity", "version": 1, "mesh": mesh_path, "step": step_path, "unit": m["unit"],
            "verdict": "FAIL" if failed else "PASS", "failed": failed, "checks": checks, "numbers": numbers, "faces": faces,
            "timing": [{"stage": s, "seconds": x} for s, x in stages]}


def format_report(res, top=12, everything=False):
    """The text of the verdict: one line per check, the faces to blame and the numbers."""
    n = res["numbers"]
    lines = [f"{res['step']} against {res['mesh']}: {n['faces']} faces, {n['mesh_triangles']} triangles, {n['samples']} points of the result, "
             f"{n['mesh_samples']} of the mesh (deflection {n['deflection']:.1e} mm, declared uncertainty "
             f"{'none' if n['uncertainty'] is None else format(n['uncertainty'], '.1e')} mm)"]
    for name in CHECKS:
        c = res["checks"][name]
        blame = ""
        if c["faces"]:
            blame = " [faces " + ", ".join(map(str, c["faces"][:12])) + (f" and {len(c['faces']) - 12} more" if len(c["faces"]) > 12 else "") + "]"
        lines.append(f"  [{'ok' if c['ok'] else 'FAIL'}] {name}: {c['detail']}{blame}")
    lines.append(f"  mesh area covered by the result: {100 * n['mesh_area_covered']:.2f} %; largest distance of a corner of the mesh from the result: "
                 f"{n['vertex_distance_max']:.2e} mm")
    shown = [f for f in res["faces"] if f["flags"]] if not everything else res["faces"]
    if not shown:
        shown = sorted(res["faces"], key=lambda f: -max(f["ratio"], f["cover_ratio"]))[: min(top, 3)]
        title = "  worst faces (none fails):"
    else:
        shown = sorted(shown, key=lambda f: -max(f["ratio"], f["cover_ratio"], f["stick"] / max(f["stick_allowed"], 1e-300)))
        title = "  faces to blame:" if not everything else "  all faces:"
    lines.append(title)
    lines.append("    face kind              area mm2   points  max mm     ratio  cover   residual  sticks out (allowed)  fails")
    for f in shown[: len(shown) if everything else top]:
        lines.append(f"    {f['id']:5d} {f['kind']:<16s} {f['area']:9.3g} {f['samples']:7d}  {f['distance']['max']:.2e}  {f['ratio']:6.3g}  {f['cover_ratio']:5.3g}  "
                     f"{f['residual']:.2e}  {f['stick']:.1e} ({f['stick_allowed']:.1e})   {','.join(f['flags'])}")
    if not everything and len(shown) > top:
        lines.append(f"    ... and {len(shown) - top} more (--all lists every face; --json has them)")
    if any(f["flags"] and f["kind"] == "bsplinesurface" for f in res["faces"]):
        lines.append("  note: a face on a B-spline surface that fails is information, not yet a verdict (the facets cannot say whether a smooth surface"
                     " through their corners should leave them by that much); the gate does not stop on it for `--nurbs`")
    lines.append(res["verdict"] if res["verdict"] == "PASS" else "FAILED: " + ", ".join(res["failed"]))
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("stl")
    parser.add_argument("step")
    parser.add_argument("--unit", default="mm", choices=vs.MM_PER_UNIT, help="the unit of the STL and of the STEP file, as in verify_step.py")
    parser.add_argument("--deflection", type=float, help="the deflection (mm) of the tessellation of the result (default: a quarter of the declared uncertainty)")
    parser.add_argument("--max-triangles", type=int, default=MAX_TRIANGLES, help="coarsen the tessellation of the result beyond this many triangles")
    parser.add_argument("--json", metavar="FILE", help="also write the result as JSON (every face, every number)")
    parser.add_argument("--top", type=int, default=12, help="how many faces to list (default 12)")
    parser.add_argument("--all", action="store_true", help="list every face")
    parser.add_argument("--timing", action="store_true", help="print on stderr how long each stage takes")
    args = parser.parse_args()
    if not HAVE_OCC:
        sys.exit("FAIL: OpenCASCADE and numpy are not installed here (python3 -m venv venv && venv/bin/pip install cadquery-ocp numpy)")
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(line_buffering=True)
    start = time.time()
    res = fidelity(args.stl, args.step, args.unit, args.deflection, args.max_triangles,
                   clock=(lambda what, took: print(f"  [time] {what}: {took:.1f} s (total {time.time() - start:.1f} s)", file=sys.stderr, flush=True))
                   if args.timing else None)
    print(format_report(res, args.top, args.all))
    if args.json:
        with open(args.json, "w") as f:
            json.dump(res, f, indent=1)
            f.write("\n")
    sys.exit(0 if res["verdict"] == "PASS" else 1)


if __name__ == "__main__":
    main()
