#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""What the Fusion report says about each failed edit of our file that the original STEP of the same part survives.

The kits of the Fusion probe hold, for every part, `NAME__original.step` (the CAD's own file) and `NAME__ours.step` (what
Solidify made of a mesh of it), and the report (`fusion_report.json`) lists for each file the edges and faces that were chamfered,
filleted, pushed or pulled and what happened. The question is not the rate of each file but the DIFFERENCE: where we fail and the
original does not, and why. This script pairs the samples of the two files by place (the middle of an edge, the point of a face:
the same part is in the same position in both files) and, for every test, counts

* the pairs where both worked, where only ours failed, where only the original failed, where both failed (a limit of Fusion: the
  true part has it too, and nothing in our file can mend it);
* for the pairs where only ours failed, what differs: for an edge, the tangent chain that the kernel takes with it (`chain`: the
  number of edges, longer or shorter than in the original means that a face along the chain is not the one of the original); for a
  face, whether it is a loose triangle (three edges or fewer) or has many more edges than the original (ten or more: its edge
  runs against loose triangles);
* the failures of ours that have no counterpart in the sample of the original (the samples are small and random).

Usage:          python3 scripts/fusion_compare.py fusion_report.json [--tolerance MM] [--many-edges N]
The stdlib only. Exit status 0, whatever the numbers are (it measures, it does not judge).
"""
import argparse
import json
import math
import sys

ORIGINAL, OURS = "__original", "__ours"


def place(item):
    """Where an edge or a face of the sample is, in the units of the report (mm): the middle of the edge or the point of the face."""
    return item.get("mid_mm") or item["point_mm"]


def partner(item, others, tolerance):
    """The item of `others` at the same place as `item` (and the same size, for the same edge or face), or None."""
    same_size = lambda a, b: abs(a - b) <= 0.05 * max(a, b) + 0.05  # noqa: E731  (a few percent: the meshes of the two are not the same)
    for other in others:
        if math.dist(place(item), place(other)) > tolerance:
            continue
        size = "area_mm2" if "area_mm2" in item else "length_mm"
        if size in item and size in other and same_size(item[size], other[size]):
            return other
    return None


def why(kind, ours, original, many_edges):
    """What differs between a face or an edge of ours that failed and the one of the original that did not."""
    if kind == "edges":
        if ours.get("chain") != original.get("chain"):
            return "chain %s edges against %s" % (ours.get("chain"), original.get("chain"))
        return "same chain"
    if ours["edges"] <= 3:
        return "a loose triangle (%d edges)" % ours["edges"]
    if ours["edges"] >= many_edges and ours["edges"] > original["edges"] + 1:
        return "%d edges against %d" % (ours["edges"], original["edges"])
    return "same kind of face"


def compare(report, tolerance=0.02, many_edges=10):
    """{(kind, test): counts} and the list of the failures of ours, from a report (the dict of `fusion_report.json`)."""
    models = {m["file"]: m for m in report["models"]}
    table, ours_only, alone = {}, [], []
    for name, model in models.items():
        if OURS not in name or name.replace(OURS, ORIGINAL) not in models:
            continue
        other = models[name.replace(OURS, ORIGINAL)]
        for kind in ("edges", "faces"):
            for item in model["sample"][kind]:
                twin = partner(item, other["sample"][kind], tolerance)
                for test, result in item["tests"].items():
                    if test.endswith("_single"):
                        continue
                    row = table.setdefault((kind, test), {"both ok": 0, "only ours failed": 0, "only the original failed": 0, "both failed": 0, "ours failed, no pair": 0})
                    if twin is None or test not in twin["tests"]:
                        row["ours failed, no pair"] += not result["ok"]
                        if not result["ok"]:
                            alone.append((name, kind, item["class"], test))
                        continue
                    ok_here, ok_there = result["ok"], twin["tests"][test]["ok"]
                    row["both ok" if ok_here and ok_there else "both failed" if not ok_here and not ok_there else "only ours failed" if ok_there else "only the original failed"] += 1
                    if ok_there and not ok_here:
                        ours_only.append((name, kind, item["class"], test, why(kind, item, twin, many_edges)))
    return table, ours_only, alone


def render(table, ours_only, alone):
    lines = ["pairs of the same edge or face in both files, by test:", "%-16s %8s %16s %26s %12s %20s" % ("test", "both ok", "only ours failed", "only the original failed", "both failed", "ours failed, no pair")]
    for (kind, test), row in sorted(table.items()):
        lines.append("%-16s %8d %16d %26d %12d %20d" % ("%s %s" % (kind[:-1], test), *row.values()))
    reasons = {}
    for _, kind, _, test, reason in ours_only:
        reasons[(kind, reason)] = reasons.get((kind, reason), 0) + 1
    lines.append("")
    lines.append("what differs where only ours failed (%d tests):" % len(ours_only))
    for (kind, reason), count in sorted(reasons.items(), key=lambda kv: -kv[1]):
        lines.append("  %3d  %s: %s" % (count, kind[:-1], reason))
    lines.append("")
    lines.append("failures of ours with no counterpart in the sample of the original: %d" % len(alone))
    return "\n".join(lines)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("report", help="fusion_report.json")
    ap.add_argument("--tolerance", type=float, default=0.02, help="mm: two items at most this far apart are the same (default 0.02)")
    ap.add_argument("--many-edges", type=int, default=10, help="a face with this many edges or more, and more than the original, is told apart (default 10)")
    a = ap.parse_args()
    with open(a.report, encoding="utf-8") as f:
        report = json.load(f)
    if "models" not in report:
        sys.exit("%s is no report of the Fusion probe (no `models`)" % a.report)
    print(render(*compare(report, a.tolerance, a.many_edges)))


if __name__ == "__main__":
    main()
