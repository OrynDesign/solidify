#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""What decides whether Fusion can edit our STEP file, measured on the file and its original alone, WITHOUT running Fusion.

The rounds 4 to 6 of the Fusion probe (`doc/design/rounds-design.md`) showed what predicts a failed Press/Pull, chamfer or fillet: the
structure around the face (tangent joints with a blend near it), a curved face with many flat faces around it, a curved face found
for less than the whole of the original's, and a straight edge written as a chain of chords. This script gives all of them, for each pair
`OURS.step ORIGINAL.step` and in total, so that a change of the program is judged by them and not only by how many true faces it finds.

    venv/bin/python scripts/fusion_metrics.py [--json FILE] [--min-area 4] [--jobs N] OURS1.step ORIG1.step OURS2.step ORIG2.step ...
    venv/bin/python scripts/fusion_metrics.py --compare OLD_DIR NEW_DIR --originals ORIG_DIR [--jobs N]    (`NAME.step` in each folder)

Per file (the flat and cylindrical faces of `--min-area` mm2 and over, as the probe takes them, are the `n` faces; the curved faces
are the cylinders, cones, tori and spheres of the same size):
* `S Xs Xb F` the classes of `fusion_classes.py` (`F` = Fa + Ff + Fm); `blend` how many of them are blend corners (2 or more tangent
  joints with the neighbours, under `fusion_classes.TANGENT`, and a cone, torus, sphere or free-form face within two faces: the
  structure that the kernel takes apart to move a face); `tj01 tj2 tj3p` the faces with 0-1, 2, 3 or more tangent joints;
* `fan_0-4 fan_5-19 fan_20+` the curved faces by the flat faces that touch them (`cyl_fan_5p`: the cylinders with 5 or more),
  `edges30` those with 30 or more edges;
* `partial` the curved faces whose area is under 0.9 of the area of the face of the original of the same kind at the same place,
  `whole` the others that have such a face there, `unmatched` those without one;
* `lines`, `curves` (circle, arc, ellipse, B-spline: true curves) and `chords` the straight edges between two faces that are pieces of a
  chain (straight edges that meet and turn by `CHORD` degrees: a curve written as chords; kitdata's rule, on which the shares of `RATES`
  rest), `faces_chord` the `n` faces with at least one chord, `sharp` the edges that the probe chamfers (20 degrees or more) and
  `sharp_chords` those of them; `chains` the FUSIBLE chains (maximal runs of straight edges between the SAME two faces, with no third edge
  at the vertices between them and a turn of `CHORD` degrees there: what a smooth edge can take the place of, since faces that differ
  cannot be merged), `chain_edges` the edges in them, `chains_closed` the runs that close on themselves (not counted as chains: a ring has
  no end to put a curve between), `sharp_true` the sharp edges that are no chord (what the probe tries as one true edge) and
  `sharp_true_after` the same if every chain became one edge (a chain is sharp if all its pieces are);
* `chain_short` and `chain_short_share` (of `n`): the faces whose tangent chain (the faces joined to it by joints under `fusion_classes.EXACT`,
  which the kernel moves together) lacks a face of the chain of the original's face at the same place. Round 7 of the probe, over the faces
  where the original works: ours failed on 30 of 76 with a chain short of the original's and on 0 of 54 with a whole one. It needs the
  original and no Fusion; a face with no face of the original within `kit_targets.NEAR` of it is not counted;
* `exp_faces`, `exp_chamfer`, `exp_fillet`: the EXPECTED share of Press/Pull, of the 0.2 mm chamfer and of the 1 mm fillet that would
  work in Fusion. It is an ESTIMATE from the shares that the probe measured (`RATES`, with the source of each), not a measurement.
  Faces: the rate of the class of the face (S without blend, S blend, Xs, Xb, F) and, for a cylinder with 5 or more flat faces around
  it, the rate of its fan-out if that is lower (the two overlap: the cylinders with many flat faces are mostly F, and the rates are
  measured on classes and fan-out apart, so the lower of the two is taken, not their product; on the 987 faces of rounds 4-6 that this was
  made from this rule has a log-loss of 0.407, the class alone 0.408, the fan-out taken for every cylinder 0.478). Edges: of the
  sharp ones, the rate of a chord or of any other.

With `--compare` it prints the totals of both folders and their difference, then the parts that changed (the gate of a change of the
program: the expected shares and the counts of the curved faces and chords should not get worse). `--json FILE` writes everything.
Needs OpenCASCADE and numpy (`doc/building.md`). Exit status 1 if a file could not be read.
"""
import argparse
import collections
import json
import math
import multiprocessing
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fusion_classes as fcl  # noqa: E402
import kit_targets as kt  # noqa: E402

if fcl.HAVE_OCC:
    from OCP.TopAbs import TopAbs_EDGE
    from OCP.TopExp import TopExp

CURVED = ("cylinder", "cone", "torus", "sphere")
WHOLE = 0.9  # share of the area of the original's face: a curved face with less is a part of it (kitdata, 27/11: 0.9 to 1.1 whole, Press/Pull 52%; under 0.9 in part, 4%)
CHORD = (fcl.BAD, 10.0)  # degrees: a chord chain turns by at least a joint that Fusion calls bad and under a corner (kitdata's definition: 0.01-10)
MANY_EDGES = 30  # shortcut: an absolute count (the coordinator's; Fusion froze on a cylinder of 59 edges in round 6), upgrade to a share of the file's edges if a finer mesh makes it meaningless

# The shares of Press/Pull and of the edge tests that worked in Fusion, from the probe's rounds 4-6 (kitdata, 27/11/2026): rate, source. Our own files;
# the original CAD files score higher (S blend 65%, Xs 69%, Xb 33%) and are not used. The intervals are Wilson 95%.
RATES = {
    "S": (0.97, "S without blend: 640 of 658 tests [96-98]"),
    "S-blend": (0.51, "S with blend: 36 of 70 [40-63]"),
    "Xs": (0.63, "joint off by 1e-5 to 0.01 degrees: 204 of 322 [58-68]"),
    "Xb": (0.14, "joint off by 0.01 degrees or more: 21 of 154 [9-20]"),
    "F": (0.20, "facet of a curved face or next to one: 149 of 739 [17-23]"),
    "5-19": (0.09, "cylinder with 5-19 flat faces around: 12 of 140 [5-14] (0-4: 366 of 586, 62%: the class says it)"),
    "20+": (0.20, "cylinder with 20 or more: 2 of 10 (too few: a rate of F)"),
    "chamfer-chord": (0.47, "sharp straight edge written as chords, chamfer 0.2 mm: 38 of 81 [36-58]"),
    "chamfer-true": (0.94, "any other sharp edge, chamfer 0.2 mm: 177 of 188 [90-97]"),
    "fillet-chord": (0.38, "sharp straight edge written as chords, fillet 1 mm: [28-49]"),
    "fillet-true": (0.79, "any other sharp edge, fillet 1 mm: [72-84]"),
}


def rate(name):
    return RATES[name][0]


def fan(planes):
    """The stratum of `kit_targets.FAN_OUT` (`0-4`, `5-19`, `20+`) of a curved face with `planes` flat faces around it."""
    return next("%d-%d" % (lo, hi) if hi < 10**9 else "%d+" % lo for lo, hi in kt.FAN_OUT if lo <= planes <= hi)


def face_rate(r):
    """The expected share of Press/Pull for a row of `kit_targets.classify_file`."""
    label = kt.bucket(r["class"])
    p = rate("S-blend" if label == "S" and r["blend"] else "F" if label[0] == "F" else label)
    if r["kind"] == "cylinder" and fan(r["fan_out"]) in RATES:  # `0-4` has no rate of its own: the class says it
        p = min(p, rate(fan(r["fan_out"])))
    return p


def turn(a, b):
    """Degrees by which a path turns where two edges meet, from the directions in which they leave the vertex (0: straight on)."""
    return math.degrees(math.acos(max(-1.0, min(1.0, float(-a @ b)))))


def chord_rows(rows):
    """The indices of the rows of `kit_targets.edge_rows` that are chords: a straight row that, at one of its ends, meets another straight
    one and turns by `CHORD` degrees (under the lower limit it is one straight edge cut in two, over the upper a corner). The two need not
    lie between the same two faces: the chords of a circle that a prism of flat facets stands for each have a facet of their own."""
    at = collections.defaultdict(list)
    for n, r in enumerate(rows):
        if r["kind"] == "line":
            for v, t in zip(r["ends"], r["away"]):
                at[v].append((n, t))
    found = set()
    for items in at.values():
        for x, (m, tm) in enumerate(items):
            for n, tn in items[x + 1:]:
                if m != n and CHORD[0] <= turn(tm, tn) <= CHORD[1]:
                    found |= {m, n}
    return found


def fusible(rows):
    """([chain], [ring]) of the rows of `kit_targets.edge_rows`: the maximal runs of straight rows between the SAME two faces that meet at
    vertices with no third edge and turn by `CHORD` degrees there (what one smooth edge can take the place of: faces that differ cannot be
    merged), each a list of row indices; a ring is a run that closes on itself. shortcut: the edges that `edge_rows` leaves out (a pole of a
    surface) do not count at a vertex, upgrade if a run is found to be joined across one."""
    degree = collections.Counter(v for r in rows for v in r["ends"])
    at = collections.defaultdict(list)
    for n, r in enumerate(rows):
        if r["kind"] == "line":
            for v, t in zip(r["ends"], r["away"]):
                if degree[v] == 2:
                    at[v].append((n, t))
    root = list(range(len(rows)))

    def find(x):
        while root[x] != x:
            root[x] = root[root[x]]
            x = root[x]
        return x

    joints = []
    for items in at.values():
        if len(items) == 2 and items[0][0] != items[1][0]:
            (m, tm), (n, tn) = items
            if rows[m]["sides"] == rows[n]["sides"] and CHORD[0] <= turn(tm, tn) <= CHORD[1]:
                joints.append((m, n))
                root[find(m)] = find(n)
    members, links = collections.defaultdict(set), collections.Counter()
    for m, n in joints:
        members[find(m)] |= {m, n}
        links[find(m)] += 1
    runs = [(sorted(rs), links[k] == len(rs)) for k, rs in members.items()]
    return [rs for rs, closed in runs if not closed], [rs for rs, closed in runs if closed]


def one_edge_targets(rows, chords, chains):
    """(now, after): the sharp rows that are no chord, and the same if every chain became ONE edge (sharp if all its pieces are)."""
    now = sum(1 for n, r in enumerate(rows) if r["sharp"] and n not in chords)
    return now, now + sum(all(rows[n]["sharp"] for n in ch) for ch in chains)


def chain(step, i, memo):
    """The faces joined to face i by joints under `fcl.EXACT` degrees, i included (a frozenset; `memo` keeps it for each face of it). The limit is the
    classes' own: Press/Pull worked on every face whose tangent joints were this exact, and the kernel moves tangent faces together."""
    if i not in memo:
        seen, stack = {i}, [i]
        while stack:
            a = stack.pop()
            for n in step.neighbours(a):
                if n not in seen and (angle := step.joint(a, n)) is not None and angle < fcl.EXACT:
                    seen.add(n)
                    stack.append(n)
        memo.update(dict.fromkeys(seen, frozenset(seen)))
    return memo[i]


def measure(ours, original, min_area):
    """The counters of one pair (see the top of the file), a dict of numbers that add up over pairs."""
    rows, faces = kt.classify_file(ours, original, min_area, 10**9)
    step, orig = fcl.Step.read(ours), fcl.Step.read(original)  # the faces of both reads are in the same order
    c = collections.Counter(faces=faces, n=len(rows), chain_short=0)
    for r in rows:
        label = kt.bucket(r["class"])
        c[r["class"]] += 1
        c["blend_" + label] += r["blend"]
        c["tj01" if r["tangent"] < 2 else "tj2" if r["tangent"] == 2 else "tj3p"] += 1
        c["exp_faces"] += face_rate(r)
    for i in range(len(step.faces)):
        if step.kind(i) not in CURVED or step.area(i) < min_area:
            continue
        planes = sum(1 for j in step.neighbours(i) if step.kind(j) == "plane")
        edges = fcl.ShapeMap()
        TopExp.MapShapes_s(step.faces[i], TopAbs_EDGE, edges)
        point = step.inside(i)
        twin, distance = orig.locate(point) if point else (None, None)
        same = twin is not None and distance <= kt.NEAR * orig.diagonal and orig.kind(twin) == step.kind(i)
        c["curved"] += 1
        c["fan_" + fan(planes)] += 1
        c["edges30"] += edges.Extent() >= MANY_EDGES
        c["unmatched" if not same else "partial" if step.area(i) < WHOLE * orig.area(twin) else "whole"] += 1
        if step.kind(i) == "cylinder":
            c["cyl"] += 1
            c["cyl_fan_5p"] += planes >= 5
    ours_chain, orig_chain, twins, images = {}, {}, {}, {}

    def image(k):  # the face of the original at the middle of face k of ours, None if none is that near
        if k not in twins:
            point = step.inside(k)
            j, distance = orig.locate(point) if point else (None, None)
            twins[k] = j if j is not None and distance <= kt.NEAR * orig.diagonal else None
        return twins[k]

    for r in rows:  # short: a face of the original's chain has no face of ours standing on it
        mine, j = chain(step, r["index"], ours_chain), image(r["index"])
        if j is not None:
            if min(mine) not in images:
                images[min(mine)] = {image(k) for k in mine}  # one set for the whole chain, not for each face of it
            c["chain_short"] += not chain(orig, j, orig_chain) <= images[min(mine)]
    edge_list, _ = kt.edge_rows(step)
    chords, with_chord = chord_rows(edge_list), set()
    for n, e in enumerate(edge_list):
        c["lines" if e["kind"] == "line" else "curves"] += 1
        if n in chords:
            c["chords"] += 1
            with_chord |= set(e["sides"])
        if e["sharp"]:
            kind = "chord" if n in chords else "true"
            c["sharp"] += 1
            c["sharp_chords"] += n in chords
            c["exp_chamfer"] += rate("chamfer-" + kind)
            c["exp_fillet"] += rate("fillet-" + kind)
    c["faces_chord"] = sum(1 for r in rows if r["index"] in with_chord)
    chains, rings = fusible(edge_list)
    c["chains"], c["chain_edges"], c["chains_closed"] = len(chains), sum(len(ch) for ch in chains), len(rings)
    c["sharp_true"], c["sharp_true_after"] = one_edge_targets(edge_list, chords, chains)
    return dict(c)


def summary(c):
    """The numbers of one file or of the total, from counters: counts, and the three expected shares (0 to 1)."""
    g = lambda k: c.get(k, 0)  # noqa: E731
    s = {"faces": g("faces"), "n": g("n"), "S": g("S"), "Xs": g("Xs"), "Xb": g("Xb"), "F": g("Fa") + g("Ff") + g("Fm"), "Fa": g("Fa"), "Ff": g("Ff"), "Fm": g("Fm"),
         "blend": sum(g("blend_" + k) for k in ("S", "Xs", "Xb", "F")), "blend_S": g("blend_S"), "blend_Xs": g("blend_Xs"), "blend_Xb": g("blend_Xb"), "blend_F": g("blend_F"),
         "tj01": g("tj01"), "tj2": g("tj2"), "tj3p": g("tj3p"),
         "curved": g("curved"), "fan_0-4": g("fan_0-4"), "fan_5-19": g("fan_5-19"), "fan_20+": g("fan_20+"), "cyl": g("cyl"), "cyl_fan_5p": g("cyl_fan_5p"), "edges30": g("edges30"),
         "partial": g("partial"), "whole": g("whole"), "unmatched": g("unmatched"),
         "lines": g("lines"), "curves": g("curves"), "chords": g("chords"), "faces_chord": g("faces_chord"), "sharp": g("sharp"), "sharp_chords": g("sharp_chords"),
         "chains": g("chains"), "chain_edges": g("chain_edges"), "chains_closed": g("chains_closed"), "sharp_true": g("sharp_true"), "sharp_true_after": g("sharp_true_after")}
    s["exp_faces"] = g("exp_faces") / g("n") if g("n") else 0.0
    s["exp_chamfer"] = g("exp_chamfer") / g("sharp") if g("sharp") else 0.0
    s["exp_fillet"] = g("exp_fillet") / g("sharp") if g("sharp") else 0.0
    s["chain_short"] = g("chain_short")
    s["chain_short_share"] = g("chain_short") / g("n") if g("n") else 0.0
    return s


def labels(paths):
    """A name for each file that no other has: its own, else the folder it is in (a bench has NAME/medium.step), else its place in the list."""
    for names in ([os.path.basename(p) for p in paths], [os.path.basename(os.path.dirname(os.path.abspath(p))) for p in paths]):
        if len(set(names)) == len(names):
            return names
    return ["%d:%s" % (n, os.path.basename(p)) for n, p in enumerate(paths)]


def add(counters):
    total = collections.Counter()
    for c in counters:
        total.update(c)
    return dict(total)


def work(args):
    try:
        return measure(*args)
    except Exception as e:  # one unreadable file must not lose the others
        return {"error": "%s: %s" % (type(e).__name__, e)}


def run(pairs, min_area, jobs):
    """[counters or {"error"}] for the (ours, original) pairs, `jobs` at a time, one process for each pair."""
    tasks = [(o, g, min_area) for o, g in pairs]
    if jobs <= 1:
        return [work(t) for t in tasks]
    with multiprocessing.get_context("fork").Pool(jobs, maxtasksperchild=1) as pool:
        return pool.map(work, tasks, chunksize=1)


COLUMNS = ("faces", "n", "S", "Xs", "Xb", "F", "blend", "curved", "fan_5-19", "fan_20+", "cyl_fan_5p", "edges30", "partial", "unmatched", "chords", "faces_chord", "sharp", "sharp_chords", "chains", "chain_edges", "chains_closed", "sharp_true", "sharp_true_after", "chain_short")
SHARES = ("exp_faces", "exp_chamfer", "exp_fillet", "chain_short_share")
HEADS = {"exp_faces": "e:faces", "exp_chamfer": "e:chamfer", "exp_fillet": "e:fillet", "chain_short_share": "c:short"}  # the short name of a share in a table


def line(name, s):
    return "%-44s" % name[:44] + "".join(" %*d" % (max(len(k), 5), s[k]) for k in COLUMNS) + "".join("  %5.1f%%" % (100 * s[k]) for k in SHARES)


def table(names, counters):
    print("%-44s" % "file" + "".join(" %*s" % (max(len(k), 5), k) for k in COLUMNS) + "".join("  %6s" % HEADS[k] for k in SHARES))
    good = [c for c in counters if "error" not in c]
    for name, c in zip(names, counters):
        print(line(name, summary(c)) if "error" not in c else "%-44s ERROR %s" % (name[:44], c["error"]))
    if len(good) > 1:
        print(line("ALL", summary(add(good))))


def compare(a):
    old, new = ({n[:-5]: os.path.join(d, n) for n in os.listdir(d) if n.endswith(".step")} for d in (a.compare[0], a.compare[1]))
    parts = sorted(set(old) & set(new))
    for name in sorted(set(old) ^ set(new)):
        print("only in one folder, left out: %s" % name, file=sys.stderr)
    pairs = [(f[p], os.path.join(a.originals, p + ".step")) for p in parts for f in (old, new)]
    done = run(pairs, a.min_area, a.jobs)
    before, after = done[0::2], done[1::2]
    ok = [k for k, (b, n) in enumerate(zip(before, after)) if "error" not in b and "error" not in n]
    for k in set(range(len(parts))) - set(ok):
        print("ERROR %s: %s" % (parts[k], (before[k] if "error" in before[k] else after[k])["error"]), file=sys.stderr)
    sb, sa = summary(add(before[k] for k in ok)), summary(add(after[k] for k in ok))
    print("old: %s\nnew: %s\n%d parts in both, measured:" % (*a.compare, len(ok)))
    print("%-26s %12s %12s %12s" % ("", "old", "new", "difference"))
    for k in sb:
        pc = k in SHARES
        print("%-26s %12s %12s %12s" % (k, "%.2f%%" % (100 * sb[k]) if pc else sb[k], "%.2f%%" % (100 * sa[k]) if pc else sa[k], "%+.2f points" % (100 * (sa[k] - sb[k])) if pc else "%+d" % (sa[k] - sb[k])))
    print("\nparts that changed (difference new - old):")
    print("%-44s" % "part" + "".join(" %*s" % (max(len(k), 5), k) for k in COLUMNS[2:]) + "".join("  %6s" % HEADS[k] for k in SHARES))
    for k in ok:
        x, y = summary(before[k]), summary(after[k])
        if any(x[m] != y[m] for m in x):
            print("%-44s" % parts[k][:44] + "".join(" %+*d" % (max(len(m), 5) - 1, y[m] - x[m]) for m in COLUMNS[2:]) + "".join("  %+5.1f " % (100 * (y[m] - x[m])) for m in SHARES))
    if a.json:
        write_json(a.json, [parts[k] for k in ok], [after[k] for k in ok], a, {"old": sb, "new": sa})
    return len(ok) == len(parts)


def write_json(path, names, counters, a, extra=None):
    good = [(n, c) for n, c in zip(names, counters) if "error" not in c]
    data = {"min_area": a.min_area, "rates": {k: {"rate": v[0], "source": v[1]} for k, v in RATES.items()},
            "files": {n: {"counters": c, "summary": summary(c)} for n, c in good}, "errors": {n: c["error"] for n, c in zip(names, counters) if "error" in c},
            "total": summary(add(c for _, c in good))}
    data.update(extra or {})
    with open(path, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=1)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("files", nargs="*", help="OURS.step ORIGINAL.step, in pairs")
    ap.add_argument("--min-area", type=float, default=4.0, help="mm2: the smallest face counted (the probe's limit, 4)")
    ap.add_argument("--jobs", type=int, default=1, help="pairs measured at the same time, one process each")
    ap.add_argument("--json", help="write the counters, the summaries and the rates with their sources here")
    ap.add_argument("--compare", nargs=2, metavar=("OLD_DIR", "NEW_DIR"), help="folders of NAME.step: the metrics of both and their difference")
    ap.add_argument("--originals", help="with --compare: the folder of the originals, NAME.step")
    a = ap.parse_args()
    if bool(a.compare) != bool(a.originals) or bool(a.compare) == bool(a.files) or len(a.files) % 2:
        ap.error("either pairs OURS.step ORIGINAL.step, or --compare OLD_DIR NEW_DIR --originals DIR")
    if not fcl.HAVE_OCC:
        sys.exit("fusion_metrics.py needs OpenCASCADE and numpy: venv/bin/pip install cadquery-ocp numpy (doc/building.md)")
    if a.compare:
        sys.exit(0 if compare(a) else 1)
    names = labels(a.files[::2])
    counters = run(list(zip(a.files[::2], a.files[1::2])), a.min_area, a.jobs)
    table(names, counters)
    if a.json:
        write_json(a.json, names, counters, a)
    sys.exit(1 if any("error" in c for c in counters) else 0)


if __name__ == "__main__":
    main()
