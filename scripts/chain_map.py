#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Is the tangent chain of our file as long as the CAD's? An indicator with no Fusion in it, for every sharp edge of the original.

    chain_map.py ORIGINAL.step OURS.step [ORIGINAL2.step OURS2.step ...] [--json FILE]
    chain_map.py --kit DIR [--variant ours] [--json FILE]       the `NAME__original.step` and `NAME__VARIANT.step` pairs of a folder
    chain_map.py --compare OLD.json NEW.json

Fusion chains the edges that continue one another (`tangentiallyConnectedEdges`): the chain that Fusion gave for ours had the same number of edges as this
proxy in 704 of the 773 places of the round 14 (the proxy: edges that meet at a vertex and leave it within `FUSION` degrees of opposite directions, 0.2: Fusion
keeps a chain of arcs at 0.1 degrees and cuts it at 0.3, measured on 16 plates). The chamfer of the chain worked at 95% of the places where our chain was as
long as the CAD's and at 61% where it was shorter (round 14), so the share of places whose chain is as long is the number to watch for a change of the program.
A place is a sharp edge of the original (20 degrees or more between its faces, 2 mm or more long: the edges the probe tries); ours is the longest edge of ours
that has it as twin (`kit_targets.twins`), and the chain of each is measured by LENGTH, not by the number of edges (ours has chords where the CAD has an arc).

For each place: `same` (ours is at least 99% as long as the CAD's chain), `shorter`, or `none` (no edge of ours there). For the shorter, the curved faces of the original along its chain and what ours has under each (`lost`: the face is flat facets in ours, with its area under 5, under
25 or 25 mm2 and more; `part`: curved and flat pieces; `whole`: all curved), the worst of them. And the joints of ours: two sharp edges that meet within 5 degrees of
a continuation, in bands of the bend, with how many are tangent in the CAD (the twins of the two edges continue each other within 0.05 degrees).
`--compare` prints the totals of two runs and the places that moved, with a WORSE line (and exit status 1) where the shorter chains or the joints tangent in the CAD that ours bends over 0.1 degrees are more than before. Needs OpenCASCADE and numpy (the interpreter with `cadquery-ocp`); exit status 0 otherwise."""
import argparse
import collections
import json
import math
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import fusion_classes as fcl  # noqa: E402
import kit_targets as kt  # noqa: E402

FUSION = 0.2  # degrees: Fusion keeps a chain through 0.1 degrees of non-tangency and cuts it at 0.3 (16 plates, round 14)
EXACT = 0.05  # degrees: the CAD's own joints are exact to this: a CAD edge continues another if it leaves within it (half of Fusion's)
LONG = 0.99  # share: ours is as long as the CAD's chain if it is this share of it (a chord of a chain is not an edge of the CAD: lengths, not counts)
BANDS = ((0.0, 1e-5), (1e-5, 1e-3), (1e-3, 0.05), (0.05, 0.1), (0.1, 0.3), (0.3, 1.0), (1.0, 5.0))  # degrees of bend of a joint
MIN_EDGE = 2.0  # mm: the probe's `min_edge_mm`, the shortest edge that it chamfers
AREAS = (5.0, 25.0)  # mm2: the CAD faces lost are small (a pocket's chamfer), middle or large, as the faces that others are asked to find


def bend(a, b):
    """Degrees between the directions of two edges that leave a vertex (the `away` vectors of `kit_targets.edge_rows`): 0 where they continue one another."""
    return math.degrees(math.acos(max(-1.0, min(1.0, float(-a @ b)))))


def at_vertex(rows):
    """{vertex: [(row, end)]} for the sharp edges of `rows`."""
    found = collections.defaultdict(list)
    for n, r in enumerate(rows):
        if r["sharp"]:
            for end, v in enumerate(r["ends"]):
                found[v].append((n, end))
    return found


def chain(rows, at, start, theta):
    """The set of sharp rows that continue `start`'s within `theta` degrees at each vertex, through the chain."""
    seen, todo = {start}, [start]
    while todo:
        n = todo.pop()
        for end, v in enumerate(rows[n]["ends"]):
            for m, e in at[v]:
                if m not in seen and bend(rows[n]["away"][end], rows[m]["away"][e]) < theta:
                    seen.add(m)
                    todo.append(m)
    return seen


def length(rows, group):
    return sum(rows[n]["length"] for n in group)


def pieces_under(ours, original):
    """{face of the original: the kinds of the faces of ours that lie on it} by a point inside each face of ours."""
    under = collections.defaultdict(list)
    for i in range(len(ours.faces)):
        point = ours.inside(i)
        face = original.locate(point)[0] if point else None
        if face is not None:
            under[face].append(ours.kind(i))
    return under


def lost(original, under, chain_edges, rows):
    """How ours has the curved faces of the original along the edges of its chain: 'lost <5 mm2' (the area class) where all the pieces of a face are flat, 'part' where
    some are curved and some flat, 'whole' where all are curved, 'none' where no piece of ours is on it; the first of them in that order that the chain has."""
    found = []
    for k in chain_edges:
        for face in rows[k]["sides"]:
            if original.kind(face) == "plane":
                continue
            pieces = under.get(face, [])
            curved = sum(kind != "plane" for kind in pieces)
            if not pieces:
                found.append("none")
            elif not curved:
                area = original.area(face)
                found.append("lost <%g mm2" % AREAS[0] if area < AREAS[0] else "lost <%g mm2" % AREAS[1] if area < AREAS[1] else "lost >=%g mm2" % AREAS[1])
            else:
                found.append("part" if curved < len(pieces) else "whole")
    for first in ("lost <%g mm2" % AREAS[0], "lost <%g mm2" % AREAS[1], "lost >=%g mm2" % AREAS[1], "part", "whole", "none"):
        if first in found:
            return first
    return "plane"  # the chain is all between flat faces of the CAD: ours is shorter for a joint of its own


def places(original_path, ours_path):
    """([place], [joint]) of one pair of files: a place per sharp edge of the original that is 2 mm or more long."""
    original, ours = fcl.Step.read(original_path), fcl.Step.read(ours_path)
    rg, ro = kt.edge_rows(original)[0], kt.edge_rows(ours)[0]
    ag, ao, bo = at_vertex(rg), at_vertex(ro), kt.edge_boxes(ro)
    twin = kt.twins(ro, rg, kt.NEAR * original.diagonal)
    ours_of = collections.defaultdict(list)
    for n, m in twin.items():
        ours_of[m].append(n)
    under, found = None, []
    for m, r in enumerate(rg):
        if not r["sharp"] or r["length"] < MIN_EDGE:
            continue
        cad = chain(rg, ag, m, EXACT)
        place = {"mid": [round(x, 4) for x in r["mid"]], "cad": round(length(rg, cad), 4), "edges": len(cad), "ours": 0.0, "state": "none"}
        # ours has the edge as twins, or as one longer edge that passes through its middle (two half circles of the CAD are one circle of ours)
        mine = ours_of[m] or [n for n in kt.edges_at(ro, bo, r["mid"], kt.NEAR * original.diagonal) if ro[n]["sharp"]]
        if mine:
            n = max(mine, key=lambda k: ro[k]["length"])
            reach = chain(ro, ao, n, FUSION)
            place["ours"] = round(length(ro, reach), 4)
            place["state"] = "same" if place["ours"] >= LONG * place["cad"] else "shorter"
            if place["state"] == "shorter":
                under = under or pieces_under(ours, original)
                place["why"] = lost(original, under, cad, rg)
        found.append(place)
    joints = []
    for v, items in ao.items():
        for x, (a, ea) in enumerate(items):
            for b, eb in items[x + 1:]:
                angle = bend(ro[a]["away"][ea], ro[b]["away"][eb])
                if a != b and angle < BANDS[-1][1]:
                    ta, tb = twin.get(a), twin.get(b)
                    ends = set(rg[ta]["ends"]) & set(rg[tb]["ends"]) if ta is not None and tb is not None and ta != tb else set()
                    tangent = any(bend(rg[ta]["away"][rg[ta]["ends"].index(w)], rg[tb]["away"][rg[tb]["ends"].index(w)]) < EXACT for w in ends)
                    joints.append({"bend": round(angle, 6), "tangent": tangent, "short": min(ro[a]["length"], ro[b]["length"]) < 1.0})
    return found, joints


def summary(name, found, joints):
    count = collections.Counter(p["state"] for p in found)
    out = ["%s: %d places (sharp edges of the original, %g mm or more): chain as long as the CAD's %d, shorter %d, no edge of ours %d" % (
        name, len(found), MIN_EDGE, count["same"], count["shorter"], count["none"])]
    why = collections.Counter(p["why"] for p in found if p["state"] == "shorter")
    out += ["    shorter, what ours has of the curved CAD faces along the chain: " + ", ".join("%s %d" % kv for kv in sorted(why.items()))] if why else []
    tangent = [j for j in joints if j["tangent"]]
    for floor in (0.05, 0.1, 0.3):
        over = [j for j in tangent if j["bend"] > floor]
        out.append("    joints tangent in the CAD but bent over %g degrees in ours: %d (%d with an edge under 1 mm)" % (floor, len(over), sum(j["short"] for j in over)))
    out.append("    bands of the bend of all %d joints: " % len(joints) + ", ".join("%g-%g: %d" % (lo, hi, sum(lo <= j["bend"] < hi for j in joints)) for lo, hi in BANDS))
    return "\n".join(out)


def totals(run):
    """(places as long as the CAD's, shorter, joints tangent in the CAD and bent over 0.1 degrees in ours) over all the parts of a run."""
    every = [p["state"] for part in run.values() for p in part["places"]]
    return every.count("same"), every.count("shorter"), sum(j["tangent"] and j["bend"] > 0.1 for part in run.values() for j in part["joints"])


def compare(old, new):
    """(text, worse): the totals of two runs, the places of the parts that both have by the middle of the CAD edge (how many moved from a state to another), and WORSE
    lines where the chains that are shorter than the CAD's, or the joints tangent in the CAD that ours bends over 0.1 degrees, are more than before."""
    key = lambda name, p: (name, tuple(p["mid"]))  # noqa: E731
    a = {key(n, p): p["state"] for n, part in old.items() for p in part["places"]}
    b = {key(n, p): p["state"] for n, part in new.items() for p in part["places"]}
    moves = collections.Counter((a[k], b[k]) for k in a if k in b and a[k] != b[k])
    (s0, h0, j0), (s1, h1, j1) = totals(old), totals(new)
    out = ["places with a chain as long as the CAD's: %d -> %d, shorter: %d -> %d, joints tangent in the CAD bent over 0.1 degrees in ours: %d -> %d" % (s0, s1, h0, h1, j0, j1),
           "same places in both: %d; moved: %s" % (sum(k in b for k in a), ", ".join("%s -> %s %d" % (x, y, n) for (x, y), n in sorted(moves.items())) or "none")]
    for name, then, now in (("chains shorter than the CAD's", h0, h1), ("joints tangent in the CAD bent over 0.1 degrees", j0, j1)):
        if now > then:
            out.append("WORSE: %s %d -> %d" % (name, then, now))
    return "\n".join(out), len(out) > 2


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("files", nargs="*", help="ORIGINAL.step OURS.step pairs")
    ap.add_argument("--json", help="write the places and joints of every pair here")
    ap.add_argument("--kit", help="a folder of NAME__original.step and NAME__VARIANT.step files")
    ap.add_argument("--variant", default="ours")
    ap.add_argument("--compare", nargs=2, metavar=("OLD.json", "NEW.json"))
    a = ap.parse_args(argv)
    if a.compare:
        loaded = []
        for path in a.compare:
            with open(path, encoding="utf-8") as f:
                loaded.append(json.load(f))
        text, worse = compare(*loaded)
        print(text)
        return int(worse)
    if a.kit:
        a.files = [os.path.join(a.kit, "%s__%s.step" % (name[:-len("__original.step")], v)) for name in sorted(os.listdir(a.kit)) if name.endswith("__original.step")
                   for v in ("original", a.variant) if os.path.exists(os.path.join(a.kit, "%s__%s.step" % (name[:-len("__original.step")], a.variant)))]
    if len(a.files) % 2 or not a.files:
        ap.error("pairs of ORIGINAL.step OURS.step")
    result, every, joints = {}, [], []
    for original, ours in zip(a.files[::2], a.files[1::2]):
        found, js = places(original, ours)
        result[os.path.basename(ours)] = {"places": found, "joints": js}
        print(summary(os.path.basename(ours), found, js), flush=True)
        every += found
        joints += js
    if len(result) > 1:
        print(summary("ALL", every, joints))
    if a.json:
        with open(a.json, "w", encoding="utf-8") as f:
            json.dump(result, f)
    return 0


if __name__ == "__main__":
    sys.exit(main())
