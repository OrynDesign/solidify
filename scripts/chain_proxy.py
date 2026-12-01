#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""An offline predictor of what Fusion does with our tangent chains (strata `c-chain`: several sharp edges of ours where the CAD original has one), fitted
to the rounds 9 and 10 of the probe, with what it predicts and what it does not (`doc/design/rounds-design.md`, "Why the chains fail in Fusion").

    chain_proxy.py obs   --report REPORT.json --kit KIT [--originals KIT] --round N --out OBS.json
    chain_proxy.py fit   OBS.json [OBS.json ...] [--op chamfer0.2] [--train-rounds 9] [--model MODEL.json]
    chain_proxy.py apply --model MODEL.json [--model MODEL2.json] --originals DIR [--before DIR] OURS_DIR [OURS_DIR2 ...]

`obs` measures, in OUR step file and in the CAD's at the same place (`kit_targets.twins`), the features of every c-chain place the report tried
(`features`: our curve a chord, an arc or a spline, in how many pieces and whether they close; whether the faces beside the chain are ONE face of the kind of
the original's or a fan of loose facets; the narrowest face against the size of the operation; the bends of the joints; the CAD's own tangent chain of edges, and whether it is a ring;
the original's edge and faces free-form) and
joins them to what Fusion did (ours works where the original works: the places of the report where the original works, a hang is a failure, a skipped test is left out).
`fit` grows a small tree on the places (`grow`: at most `DEPTH` questions, a leaf holds `LEAF` places at least), prints its classes with the places, the successes and the Wilson
95% interval, and validates it leave-one-part-out (`lopo`: every part is predicted by a tree grown on the others) against the rate of all the others (the base rate: the answer a
predictor that knows nothing gives), by the difference between the successes expected and observed per part and in total, the Brier score and the area under the ROC curve.
`--train-rounds` fits on those rounds only (the places of the others are still predicted: how the round 9 foresees the round 10). `apply` gives, for the files of a folder (`NAME.step` or `NAME__ours.step`, the CAD's `NAME.step` or `NAME__original.step` in `--originals`),
the c-chain places, the successes expected and the classes of each part: the indicator of a program that has no round of Fusion yet; with `--before` (the folder of the program before) the places are
those of that folder and the change is the expected successes now minus then at the SAME places (the original's edge), however many pieces they are now.

A size is a multiple of the size of the operation (`SIZE_OF`: the chamfer or the fillet of the op), so the tree's widths are unit-free in the sense that the operation is: the same part at ten times the
size is another test for Fusion's chamfer of 0.2 mm, and the narrow faces of it are not narrow. Needs OpenCASCADE and numpy for `obs` and `apply`; `fit` needs numpy only."""
import argparse
import collections
import json
import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fusion_classes as fcl  # noqa: E402
import fusion_pairs as fp  # noqa: E402
import kit_targets as kt  # noqa: E402

OPS = ("chamfer0.2", "chamfer0.2_single", "fillet1")
SIZE_OF = {"chamfer0.2": 0.2, "chamfer0.2_single": 0.2, "fillet1": 1.0}  # mm: the size of the operation of the probe's kit, the unit of a width
DEPTH, LEAF = 3, 12  # questions on the way to a leaf, places in a leaf: with 365 places (240 distinct), 8 leaves of 12 or more are as many as the data tell apart; `fit` prints the other depths
FREE = {"bspline", "other"}  # kinds of curve or face of the original that no line, circle, cylinder, cone, torus or sphere describes (the 63 free-form places)
UNITS = ("w_target",)  # the feature in mm, which the tree reads in units of the operation
FEATURES = ("chords", "arcs", "target_line", "target_arc", "pieces", "closed", "loose_sides", "orig_chain", "orig_ring", "orig_free_edge", "orig_free_face", "w_target", "kink_max", "dihedral")


def ang(a, b):
    return math.degrees(math.acos(max(-1.0, min(1.0, float(a @ b)))))


def groups(step, orig, min_edge=0.0):
    """[(m, ns, rows, orows, tangent)] of every place: the original's sharp edge `m`, our sharp edges `ns` that make it up (their lengths add up to its, as in `kit_targets.classify_edges`)
    and `tangent`, the original's sharp edges of the tangent chain that `m` is in.
    A c-chain place is one with two or more pieces; after a change of the program a place of the round before may be one piece (a spline), and is still the place."""
    rows, orows = kt.edge_rows(step)[0], kt.edge_rows(orig)[0]
    near = kt.NEAR * orig.diagonal
    by = collections.defaultdict(list)
    for n, m in kt.twins(rows, orows, near).items():
        by[m].append(n)
    root, found = kt.chains(orows), []
    for m, ns in sorted(by.items()):
        total = sum(rows[n]["length"] for n in ns)
        if abs(total - orows[m]["length"]) <= kt.SIZE * max(total, orows[m]["length"]) + near and total >= min_edge:
            found.append((m, ns, rows, orows, [k for k, r in enumerate(orows) if r["sharp"] and root[k] == root[m]]))
    return found


def features(step, orig, place):
    """The measurable features of one c-chain place, no Fusion in them (all numbers; booleans are 0/1; the width in mm)."""
    m, ns, rows, orows, tangent = place
    at = collections.defaultdict(list)
    for n in ns:
        for end, v in enumerate(rows[n]["ends"]):
            at[v].append((n, end))
    kinks = [ang(rows[a]["away"][ea], -rows[b]["away"][eb]) for (a, ea), (b, eb) in (x for x in at.values() if len(x) == 2)]
    target = max(ns, key=lambda n: rows[n]["length"])
    faces = sorted({f for n in ns for f in rows[n]["sides"]})
    facet = {f: step.facet_of(f, orig) is not None for f in faces}
    on = {}
    for f in faces:  # the face of the original where each of ours is
        p = step.inside(f)
        on[f] = orig.locate(p)[0] if p else None
    loose = 0
    for s in orows[m]["sides"]:  # a side of the CAD edge is clean when ONE face of ours lies on it and it is not a facet of a face of another kind
        here = [f for f in faces if on[f] == s]
        loose += not (len(here) == 1 and not facet[here[0]])
    wide = {}
    for n in ns:
        for f in rows[n]["sides"]:
            wide[f] = min(wide.get(f, math.inf), step.area(f) / rows[n]["length"])  # area over length: the width a chamfer takes its 0.2 mm of
    ends = collections.Counter(v for k in tangent for v in orows[k]["ends"])
    mid = rows[target]["mid"]
    i, j = rows[target]["sides"]
    return {
        "chords": sum(rows[n]["kind"] == "line" for n in ns) / len(ns), "arcs": sum(rows[n]["kind"] in ("arc", "circle") for n in ns) / len(ns),
        "target_line": int(rows[target]["kind"] == "line"), "target_arc": int(rows[target]["kind"] in ("arc", "circle")),
        "pieces": len(ns), "closed": int(all(len(x) == 2 for x in at.values())), "loose_sides": loose,
        "w_target": min(wide[f] for f in rows[target]["sides"]), "kink_max": max(kinks, default=0.0), "dihedral": ang(step.normal(i, mid), step.normal(j, mid)),
        "orig_chain": len(tangent), "orig_ring": int(len(tangent) > 1 and all(c == 2 for c in ends.values())),  # the CAD's own chain of edges, and whether it closes on itself (a ring)
        "orig_free_edge": int(orows[m]["kind"] in FREE), "orig_free_face": int(any(orig.kind(f) in FREE for f in orows[m]["sides"])),
    }


def observations(report, kit, originals, rnd, orig_report=None, parts=None):
    """[{round, part, place, ours, orig: {op: outcome}, **features}] for the c-chain places of the report of the round `rnd`, whose edge targets are those of `kit/targets`
    (`orig_report`: the report that has the CAD's own outcomes, when this one has none: Fusion gives the same answer on the same file)."""
    data = fp.places(report)[0]
    odata = fp.places(orig_report)[0] if orig_report else data
    out = []
    for (part, variant), d in sorted(data.items()):
        if variant != "ours" or (parts and part not in parts):
            continue
        ours_path = os.path.join(kit, "%s__ours.step" % part)
        orig_path = os.path.join(originals or kit, "%s__original.step" % part)
        with open(os.path.join(kit, "targets", "%s__ours.json" % part), encoding="utf-8") as f:
            targets = json.load(f)["edges"]
        step, orig = fcl.Step.read(ours_path), fcl.Step.read(orig_path)
        places = groups(step, orig)
        if not places:
            continue
        rows = places[0][2]
        twin_of = {n: p for p in places for n in p[1]}
        boxes = kt.edge_boxes(rows)
        original = odata.get((part, "original"), {}).get("edges", {})
        for t in targets:
            ids = fp.PLACE.findall(t.get("why") or "")
            if not ids or not t["why"].startswith("c-chain"):
                continue
            found = kt.edges_at(rows, boxes, t["mid_mm"], kt.ON * step.diagonal)
            n = min(found, key=found.get) if found else None
            if n not in twin_of or ids[0] not in d["edges"]:
                continue
            row = {"round": rnd, "part": part, "place": ids[0], "ours": d["edges"][ids[0]]["ops"], "orig": (original.get(ids[0]) or {}).get("ops", {})}
            row.update(features(step, orig, twin_of[n]))
            out.append(row)
    return out


def scaled(r, op):
    """The row with its width in units of the size of the operation (0.2 mm for the chamfers, 1 mm for the fillet): what Fusion's operation sees is the width over its own size."""
    return {**r, **{f: r[f] / SIZE_OF[op] for f in UNITS}}


def usable(rows, op):
    """[(row, y)]: the places where the original works and ours was tried (a hang is a failure; `skipped`, `notfound` and `unfit` are left out), the rows in units of the operation."""
    return [(scaled(r, op), int(r["ours"].get(op) == "ok")) for r in rows if r["orig"].get(op) == "ok" and r["ours"].get(op) in ("ok", "fail", "hang")]


def distinct(pairs):
    """The pairs without the repeats: a part has about two geometries in three (the same corner on every pillar, the same place in both rounds) and a geometry has one outcome, so a tree grown on
    the repeats counts one fate many times and is surer than the data are (`about 120 distinct geometries` of the 190 places of the round 9)."""
    return list({(r["part"],) + tuple(r[f] for f in FEATURES): (r, y) for r, y in reversed(pairs)}.values())


def gini(k, n):
    return 0.0 if n == 0 else 2.0 * (k / n) * (1 - k / n)


def grow(xs, ys, depth=DEPTH, leaf=LEAF):
    """A tree: {"n", "k"} for a leaf, {"f", "t", "lo", "hi", "n", "k"} for a question `feature <= t` (the split of the least weighted Gini that leaves `leaf` places on each side)."""
    n, k = len(ys), sum(ys)
    best = None
    if depth > 0 and n >= 2 * leaf and 0 < k < n:
        for f in FEATURES:
            ordered, below = sorted(zip((x[f] for x in xs), ys)), 0
            for i in range(1, n):  # the question `f <= t` between the places i - 1 and i of the order (a prefix sum of the successes)
                below += ordered[i - 1][1]
                a, b = ordered[i - 1][0], ordered[i][0]
                if a < b and leaf <= i <= n - leaf:
                    score = i * gini(below, i) + (n - i) * gini(k - below, n - i)
                    if score < n * gini(k, n) - 1e-9 and (best is None or score < best[0] - 1e-12):
                        best = (score, f, (a + b) / 2)
    if best is None:
        return {"n": n, "k": k}
    _, f, t = best
    lo = [(x, y) for x, y in zip(xs, ys) if x[f] <= t]
    hi = [(x, y) for x, y in zip(xs, ys) if x[f] > t]
    return {"f": f, "t": t, "n": n, "k": k, "lo": grow(*zip(*lo), depth - 1, leaf), "hi": grow(*zip(*hi), depth - 1, leaf)}


def leaf_of(tree, x, path=()):
    if "f" not in tree:
        return tree, path
    up = x[tree["f"]] > tree["t"]
    return leaf_of(tree["hi" if up else "lo"], x, path + ("%s %s %.4g" % (tree["f"], ">" if up else "<=", tree["t"]),))


def rate(leaf):
    """Laplace's rate of a leaf (never 0 or 1: a leaf of 12 failures is not a proof of a certain failure)."""
    return (leaf["k"] + 1.0) / (leaf["n"] + 2.0)


def classes(tree):
    """[(question path, n, k)] of the leaves, in order."""
    found = []

    def walk(t, path):
        if "f" not in t:
            found.append((" and ".join(path) or "all places", t["n"], t["k"]))
        else:
            walk(t["lo"], path + ["%s <= %.4g" % (t["f"], t["t"])])
            walk(t["hi"], path + ["%s > %.4g" % (t["f"], t["t"])])
    walk(tree, [])
    return found


def auc(scores, ys):
    """The area under the ROC curve (ties half): the chance that a place that worked has a higher rate than one that did not (0.5 = knows nothing)."""
    pos, neg = [s for s, y in zip(scores, ys) if y], [s for s, y in zip(scores, ys) if not y]
    return None if not pos or not neg else sum((p > q) + 0.5 * (p == q) for p in pos for q in neg) / (len(pos) * len(neg))


def lopo(rows, op, train_rounds=None, depth=DEPTH, leaf=LEAF):
    """[(row, y, predicted, base)]: every place predicted by a tree grown on the places of the OTHER parts (of `train_rounds` if given); base = their rate."""
    pairs = usable(rows, op)
    out = []
    for part in sorted({r["part"] for r, _ in pairs}):
        train = distinct([(r, y) for r, y in pairs if r["part"] != part and (train_rounds is None or r["round"] in train_rounds)])
        tree = grow([r for r, _ in train], [y for _, y in train], depth, leaf)
        base = rate({"n": len(train), "k": sum(y for _, y in train)})
        out += [(r, y, rate(leaf_of(tree, r)[0]), base) for r, y in pairs if r["part"] == part]
    return out


def validation(rows, op, train_rounds=None):
    """The text of the leave-one-part-out validation."""
    got = lopo(rows, op, train_rounds)
    ys = [y for _, y, _, _ in got]
    out = ["leave-one-part-out, %s%s: %d places in %d parts, %d worked" % (op, "" if train_rounds is None else " (grown on the rounds %s)" % ",".join(map(str, train_rounds)), len(got), len({r["part"] for r, _, _, _ in got}), sum(ys))]
    for name, pick in (("tree", 2), ("base rate", 3)):
        s = [g[pick] for g in got]
        out.append("  %-9s expected %6.1f of %d observed %d   Brier %.4f   AUC %s   mean absolute error per part %.2f" % (
            name, sum(s), len(ys), sum(ys), sum((p - y) ** 2 for p, y in zip(s, ys)) / len(ys),
            "-" if auc(s, ys) is None else "%.3f" % auc(s, ys),
            sum(abs(sum(g[pick] - g[1] for g in got if g[0]["part"] == p)) for p in {g[0]["part"] for g in got}) / len({g[0]["part"] for g in got})))
    out.append("  per part (places, observed, expected by the tree, by the base rate):")
    for p in sorted({g[0]["part"] for g in got}):
        mine = [g for g in got if g[0]["part"] == p]
        out.append("    %-44s %3d %3d %6.1f %6.1f" % (p, len(mine), sum(g[1] for g in mine), sum(g[2] for g in mine), sum(g[3] for g in mine)))
    by = {(g[0]["round"], g[0]["part"], g[0]["place"]): g for g in got}
    both = [(by[9, p, i], by[10, p, i]) for (rnd, p, i) in sorted(by) if rnd == 10 and (9, p, i) in by]
    if both:  # the places of both rounds: the change of the indicator that the program of the round 10 made, observed and foreseen (the same part never in the tree that predicts it)
        out.append("  same places in the rounds 9 and 10 (%d): worked %d then, %d now (%+d); the tree expects %.1f then, %.1f now (%+.1f); the base rate %+.1f" % (
            len(both), sum(a[1] for a, _ in both), sum(b[1] for _, b in both), sum(b[1] - a[1] for a, b in both), sum(a[2] for a, _ in both), sum(b[2] for _, b in both),
            sum(b[2] - a[2] for a, b in both), sum(b[3] - a[3] for a, b in both)))
    return "\n".join(out), got


def show(tree, pairs):
    """The classes of the tree: the distinct places it was grown on, and all the places of `pairs` that fall in each (successes of n, with the Wilson 95% interval)."""
    seen = collections.defaultdict(lambda: [0, 0])
    for r, y in pairs:
        c = seen[" and ".join(leaf_of(tree, r)[1]) or "all places"]
        c[0], c[1] = c[0] + y, c[1] + 1
    return "\n".join("  %-72s distinct %3d  %s" % (path, n, fp.fmt(*seen[path])) for path, n, _ in classes(tree))


def cmd_fit(a):
    rows = [r for path in a.obs for r in json.load(open(path, encoding="utf-8"))]
    pairs = usable(rows, a.op)
    train = distinct([(r, y) for r, y in pairs if a.train_rounds is None or r["round"] in a.train_rounds])
    tree = grow([r for r, _ in train], [y for _, y in train])
    print("%s: the places where the original works and ours was tried: %d (%d worked, %s), %d distinct" % (a.op, len(pairs), sum(y for _, y in pairs), fp.fmt(sum(y for _, y in pairs), len(pairs)), len(distinct(pairs))))
    print("classes grown on the %d distinct places (the width in units of the operation):\n%s" % (len(train), show(tree, pairs)))
    text, got = validation(rows, a.op, a.train_rounds)
    print(text)
    print("  depth and leaf (the first is the one above; an answer that holds only at one is not one):")
    for depth, leaf in ((DEPTH, LEAF), (1, LEAF), (2, LEAF), (2, 2 * LEAF), (DEPTH, 2 * LEAF), (DEPTH + 1, LEAF)):
        g = lopo(rows, a.op, a.train_rounds, depth, leaf)
        print("    depth %d leaf %2d  Brier %.4f (base %.4f)  AUC %.3f" % (depth, leaf, *(sum((x[k] - x[1]) ** 2 for x in g) / len(g) for k in (2, 3)), auc([x[2] for x in g], [x[1] for x in g])))
    if a.model:
        with open(a.model, "w", encoding="utf-8") as f:
            json.dump({"op": a.op, "tree": tree}, f)
    return 0


def cmd_obs(a):
    with open(a.report, encoding="utf-8") as f:
        report = json.load(f)
    orig_report = json.load(open(a.orig_report, encoding="utf-8")) if a.orig_report else None
    out = observations(report, a.kit, a.originals, a.round, orig_report, a.parts)
    with open(a.out, "w", encoding="utf-8") as f:
        json.dump(out, f)
    print("%d c-chain places measured in %d parts" % (len(out), len({r["part"] for r in out})))
    return 0


def stem_of(path):
    return os.path.basename(path)[:-len(".step")].split("__")[0]


def original_of(folder, stem):
    for name in ("%s__original.step" % stem, "%s.step" % stem):
        if os.path.exists(os.path.join(folder, name)):
            return os.path.join(folder, name)
    return None


def expected(models, folder, orig, stem, min_edge, only=None):
    """{m: [(rate, class) for each model]} for the c-chain places of the file of `stem` in `folder` (only the original's edges `only` if given, whatever their pieces)."""
    path = os.path.join(folder, "%s__ours.step" % stem)
    path = path if os.path.exists(path) else os.path.join(folder, "%s.step" % stem)
    step = fcl.Step.read(path)
    found = {}
    for place in groups(step, orig, min_edge):
        if place[0] in only if only is not None else len(place[1]) > 1:
            f = features(step, orig, place)
            found[place[0]] = [(rate(leaf), " and ".join(path) or "all places") for m in models for leaf, path in [leaf_of(m["tree"], scaled(f, m["op"]))]]
    return found


def cmd_apply(a):
    """The successes expected at the c-chain places of every file of each folder `ours`, a line per part and folder as soon as it is done (the places of `--before`'s files, if given, in both: the change of the indicator)."""
    models = [json.load(open(p, encoding="utf-8")) for p in a.model]
    stems = sorted({stem_of(n) for n in os.listdir(a.ours[0]) if n.endswith(".step") and not n.endswith("__original.step") and original_of(a.originals, stem_of(n))} & set(a.parts or [stem_of(n) for n in os.listdir(a.ours[0])]))
    total = {d: [0] + [0.0] * (2 * len(models)) for d in a.ours}
    cell = (lambda e, b: "%8.1f %8.1f %+8.1f   " % (e, b, e - b)) if a.before else (lambda e, b: "%8.1f %8s %8s   " % (e, "-", "-"))
    print("expected successes (now, before, change) per operation; the classes are the first model's\n%-24s %-36s %6s %s  classes (places)" % ("folder", "part", "places", "".join("%-29s" % m["op"] for m in models)), flush=True)
    for stem in stems:
        orig = fcl.Step.read(original_of(a.originals, stem))
        before = expected(models, a.before, orig, stem, a.min_edge_mm) if a.before else None
        for d in a.ours:
            now = expected(models, d, orig, stem, a.min_edge_mm, None if before is None else set(before))
            sums = [(sum(v[i][0] for v in now.values()), sum(before[m][i][0] for m in now if m in before) if before else 0.0) for i in range(len(models))]
            total[d][0] += len(now)
            for i, (e, b) in enumerate(sums):
                total[d][1 + 2 * i], total[d][2 + 2 * i] = total[d][1 + 2 * i] + e, total[d][2 + 2 * i] + b
            count = collections.Counter(v[0][1] for v in now.values())
            print("%-24s %-36s %6d %s  %s" % (os.path.basename(d.rstrip("/"))[:24], stem[:36], len(now), "".join(cell(e, b) for e, b in sums),
                                              "; ".join("%s (%d)" % kv for kv in sorted(count.items(), key=lambda kv: -kv[1])[:2])), flush=True)
    for d, t in total.items():
        print("%-24s %-36s %6d %s" % (os.path.basename(d.rstrip("/"))[:24], "TOTAL", t[0], "".join(cell(t[1 + 2 * i], t[2 + 2 * i]) for i in range(len(models)))), flush=True)
    return 0


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    s = p.add_subparsers(dest="cmd", required=True)
    o = s.add_parser("obs")
    o.add_argument("--report", required=True)
    o.add_argument("--kit", required=True)
    o.add_argument("--originals")
    o.add_argument("--orig-report")
    o.add_argument("--parts", nargs="+")
    o.add_argument("--round", type=int, required=True)
    o.add_argument("--out", required=True)
    f = s.add_parser("fit")
    f.add_argument("obs", nargs="+")
    f.add_argument("--op", default="chamfer0.2", choices=OPS)
    f.add_argument("--train-rounds", type=int, nargs="+")
    f.add_argument("--model")
    r = s.add_parser("apply")
    r.add_argument("--model", action="append", required=True)  # one per operation: `fit --model`
    r.add_argument("--min-edge-mm", type=float, default=2.0)  # the probe's smallest edge (`kit_targets.py edges`)
    r.add_argument("--originals", required=True)
    r.add_argument("--before")
    r.add_argument("--parts", nargs="+")  # only these (the parts that a program changed: the others change nothing)
    r.add_argument("ours", nargs="+")
    a = p.parse_args(argv)
    return {"obs": cmd_obs, "fit": cmd_fit, "apply": cmd_apply}[a.cmd](a)


if __name__ == "__main__":
    sys.exit(main())
