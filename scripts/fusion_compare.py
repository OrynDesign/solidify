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

With `--kit DIR` (the folder of the STEP files that the report is about, with OpenCASCADE: `fusion_classes.py`) it adds the CLASS of every
face that Press/Pull was tried on in the files that have an original beside them: `F` (the face is a facet of a curved face of the
original, or touches one), `X` (a joint that should be tangent is off by 1e-5 degrees or more with a cone, torus or sphere within two
faces) or `S` (neither): how many of each worked, the Fusion codes of the failures by class, and for every part how many of its faces
are in each class and what it would gain if the faces of one class worked as the `S` ones do.

Usage:          python3 scripts/fusion_compare.py fusion_report.json [--tolerance MM] [--many-edges N] [--kit DIR [--min-area MM2]]
The stdlib only (with `--kit`: the interpreter with `cadquery-ocp` and numpy). Exit status 0, whatever the numbers are (it measures,
it does not judge).
"""
import argparse
import json
import math
import os
import re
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
    """{(kind, test): counts} and the list of the failures of ours, from a report (the dict of `fusion_report.json`). A test that the probe
    skipped (`{"skipped": ...}`, no `ok`) is left out; one that hung Fusion (`"hang": true`) is a failure, counted as such and in the column `blocked`."""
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
                    if test.endswith("_single") or "ok" not in result:
                        continue
                    row = table.setdefault((kind, test), {"both ok": 0, "only ours failed": 0, "only the original failed": 0, "both failed": 0, "ours failed, no pair": 0, "blocked": 0})
                    there = twin["tests"].get(test, {}) if twin is not None else {}
                    row["blocked"] += bool(result.get("hang") or there.get("hang"))
                    if "ok" not in there:
                        row["ours failed, no pair"] += not result["ok"]
                        if not result["ok"]:
                            alone.append((name, kind, item["class"], test))
                        continue
                    ok_here, ok_there = result["ok"], there["ok"]
                    row["both ok" if ok_here and ok_there else "both failed" if not ok_here and not ok_there else "only ours failed" if ok_there else "only the original failed"] += 1
                    if ok_there and not ok_here:
                        ours_only.append((name, kind, item["class"], test, why(kind, item, twin, many_edges)))
    return table, ours_only, alone


def render(table, ours_only, alone):
    lines = ["pairs of the same edge or face in both files, by test (blocked: a test that hung Fusion, in the other columns too):",
             "%-16s %8s %16s %26s %12s %20s %8s" % ("test", "both ok", "only ours failed", "only the original failed", "both failed", "ours failed, no pair", "blocked")]
    for (kind, test), row in sorted(table.items()):
        lines.append("%-16s %8d %16d %26d %12d %20d %8d" % ("%s %s" % (kind[:-1], test), *row.values()))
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


VARIANT_NAME = re.compile(r"(.*__ours)-[^.]*\.step$")  # a variant of ours: its base is NAME__ours.step
OURS_NAME = re.compile(r"(.*)__ours(?:-[^.]*)?\.step$")  # NAME__ours.step and NAME__ours-VARIANT.step: a variant of ours has the original of NAME
KINDS = {"cylinder": "cilindro", "plane": "piano"}  # the kind of a face in a STEP file (`fusion_classes.py`) and in the report


def config_for_file(config, name):
    """The settings of a file: those of the report's `config`, over-ridden by the longest prefix of its `files` that the name starts
    with (what SolidifyProbe did when it chose the sample)."""
    best = max((p for p in config.get("files", {}) if name.startswith(p)), key=len, default=None)
    return config if best is None else dict(config, **config["files"][best])


def error_code(text):
    found = re.search(r"ASM_[A-Z0-9_]+", text or "")
    return found.group(0) if found else "other"


def find(step, point):
    """The face of `step` at a point of the report (mm), or None. Fusion turns a file that says Y is up (x, y, z of the file are
    x, z, -y in Fusion), so the point is tried as it is and turned back."""
    for p in (point, [point[0], -point[2], point[1]]):
        i, distance = step.locate(p)
        if i is not None and distance <= 1e-4 * step.diagonal:  # a fraction of the part, whatever its size
            return i
    return None


def classes(report, kit, min_area=None):
    """The class (`fusion_classes.py`) of the faces of the probe in the files of `kit` that have their original beside them:
    `tests`, one (file, kind of face, class, worked, Fusion code) per test (the class is S, X, Fa, Ff or Fm: `fusion_classes.family`) of a probed face of a `NAME__ours.step` (or
    `NAME__ours-VARIANT.step`, which has the original of NAME) or a `NAME__original.step`; `population`, for every file of ours, the (kind, class) of each of its flat and cylindrical faces of
    `min_area` mm2 and over (the limit the probe used for the file unless given); `missing`, the files with no original beside them.
    A face of the original is `X` or `S`: nothing in it is a facet."""
    import fusion_classes as fcl

    def label(facts):  # S, X, or F with the family of the facets: Fa (cylinders, tori, cones, spheres), Ff (free-form), Fm (both)
        c = fcl.classify(facts)
        return c + (fcl.family(facts) if c == "F" else "")

    tests, population, missing, probed = [], {}, [], {}
    for model in report["models"]:
        name = model["file"]
        made = OURS_NAME.match(name)
        if not made and not name.endswith(ORIGINAL + ".step"):
            continue
        ours = made is not None
        paths = [os.path.join(kit, name), os.path.join(kit, made.group(1) + ORIGINAL + ".step" if ours else name)]
        if not all(os.path.exists(path) for path in paths):
            missing.append(name)
            continue
        step, original = fcl.Step.read(paths[0]), fcl.Step.read(paths[1]) if ours else None
        for face in model["sample"]["faces"]:
            i = find(step, face["point_mm"])
            if i is not None:
                c = label(step.facts(i, original))
                probed.setdefault(name, []).append((face, c))
                tests += [(name, face["class"], c, t["ok"], None if t["ok"] else "HANG" if t.get("hang") else error_code(t.get("error"))) for t in face["tests"].values() if "ok" in t]
        if ours:
            smallest = min_area if min_area is not None else config_for_file(report.get("config", {}), name).get("min_face_mm2", 4.0)
            population[name] = [(step.kind(i), label(step.facts(i, original))) for i in range(len(step.faces))
                                if step.kind(i) in KINDS and step.area(i) >= smallest]
    return tests, population, missing, probed


OUTCOMES = {(True, True): "both ok", (True, False): "only ours failed", (False, True): "only the variant failed", (False, False): "both failed"}  # (variant, ours)


def variants(probed, tolerance=0.5):
    """For every `NAME__ours-VARIANT.step` with a `NAME__ours.step` in `probed`: the tests of the faces that are at the same place in
    both (the face of ours that `partner` finds for a face of the variant), counted by the class that the face had in ours as
    {file: {class: {outcome: n}}}: what the variant did to the faces whose neighbours it changed. The place is the point that Fusion
    gives for the face, which moves a little with its outline: `tolerance` (mm) is wide."""
    out = {}
    for name, faces in probed.items():
        made = VARIANT_NAME.match(name)
        if not made or made.group(1) + ".step" not in probed:
            continue
        base = probed[made.group(1) + ".step"]
        rows = out.setdefault(name, {})
        for face, _ in faces:
            twin = partner(face, [f for f, _ in base], tolerance)
            if twin is not None:
                kind = next(c for f, c in base if f is twin)[0]
                for test, result in face["tests"].items():
                    if "ok" in result and "ok" in twin["tests"].get(test, {}):
                        row = rows.setdefault(kind, dict.fromkeys(OUTCOMES.values(), 0))
                        row[OUTCOMES[result["ok"], twin["tests"][test]["ok"]]] += 1
    return out


def render_classes(tests, population, missing, compared=None):
    def worked(sel):
        ok = sum(1 for t in sel if t[3])
        return "%d/%d %3.0f%%" % (ok, len(sel), 100.0 * ok / len(sel)) if sel else "-"

    compared, ours = compared or {}, [t for t in tests if OURS in t[0]]
    groups = (("S", "S"), ("X", "X"), ("F", "F"), ("Fa", "  Fa"), ("Ff", "  Ff"), ("Fm", "  Fm"))  # F is Fa, Ff and Fm together
    lines = ["Press/Pull by the class of the face (S: neither of the others; X: a joint that should be tangent is off by 1e-5 degrees or more,"
             " with a cone, torus or sphere near; F: a facet, or next to one: Fa of a cylinder, torus, cone or sphere, Ff of a free-form face,"
             " Fm of both), tests that worked:", "%-14s %-14s %-14s %-14s" % ("", "cylinders", "planes", "both")]
    for who, group in (("ours", ours), ("original", [t for t in tests if OURS not in t[0]])):
        for c, text in groups:
            sel = [t for t in group if t[2].startswith(c)] if len(c) == 1 else [t for t in group if t[2] == c]
            if sel:
                lines.append("%-14s %-14s %-14s %-14s" % ("%s %s" % (text, who), *[worked([t for t in sel if t[1] == k]) for k in KINDS.values()], worked(sel)))
    rate = {}  # the share of the tests of ours that worked, by kind of face and class: what a face of that class is given below
    for kind in KINDS.values():
        for c in "SXF":
            sel = [t for t in ours if t[1] == kind and t[2].startswith(c)]
            rate[kind, c] = sum(1 for t in sel if t[3]) / len(sel) if sel else 0.0
    codes = {}
    for t in ours:
        if not t[3]:
            by = codes.setdefault(t[4], {})
            by[t[2][0]] = by.get(t[2][0], 0) + 1
    lines += ["", "failures of ours by Fusion code and class:"]
    lines += ["  %-34s %3d  %s" % (code, sum(by.values()), "  ".join("%s %d" % (c, by[c]) for c in "SXF" if c in by)) for code, by in sorted(codes.items(), key=lambda kv: -sum(kv[1].values()))]
    lines += ["", "by part: the faces it has of the size the probe takes and the share of them in each class, the tests that worked, what its faces would get at the rate"
              " that their class had over all the parts (expected), and what that would rise by if the X faces, or the F faces, worked as the S ones do:",
              "%-32s %5s %5s %5s %5s %5s %5s  %-8s %8s %8s %8s" % ("part", "faces", "S", "X", "Fa", "Ff", "Fm", "tests", "expected", "X as S", "F as S")]
    for name, faces in sorted(population.items()):
        if faces:
            n = len(faces)
            got = lambda c: sum(rate[KINDS[k], c] for k, label in faces if label[0] == c) / n  # noqa: E731
            lift = lambda c: sum(rate[KINDS[k], "S"] - rate[KINDS[k], c] for k, label in faces if label[0] == c) / n  # noqa: E731
            mine = [t for t in ours if t[0] == name]
            lines.append("%-32s %5d %s  %-8s %7.0f%% %+7.0f%% %+7.0f%%" % (
                name.replace(OURS + ".step", ""), n, " ".join("%4.0f%%" % (100.0 * sum(1 for _, label in faces if label == c) / n) for c in ("S", "X", "Fa", "Ff", "Fm")),
                "%d/%d" % (sum(1 for t in mine if t[3]), len(mine)), 100 * (got("S") + got("X") + got("F")), 100 * lift("X"), 100 * lift("F")))
    if missing:
        lines += ["", "not classified (no original beside it, or no file in the kit): %s" % ", ".join(missing)]
    for name, rows in sorted(compared.items()):
        lines += ["", "%s against %s, the tests of the faces at the same place by the class they had in ours:" % (name, VARIANT_NAME.match(name).group(1) + ".step"),
                  "  %-6s %8s %24s %16s %12s" % ("class", "both ok", "only the variant failed", "only ours failed", "both failed")]
        lines += ["  %-6s %8d %24d %16d %12d" % (c, *rows[c].values()) for c in "SXF" if c in rows]
    return "\n".join(lines)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("report", help="fusion_report.json")
    ap.add_argument("--tolerance", type=float, default=0.02, help="mm: two items at most this far apart are the same (default 0.02)")
    ap.add_argument("--many-edges", type=int, default=10, help="a face with this many edges or more, and more than the original, is told apart (default 10)")
    ap.add_argument("--kit", help="the folder of the STEP files that the report is about: adds the class (S, X, F) of every face of Press/Pull")
    ap.add_argument("--min-area", type=float, help="mm2: the smallest face counted in the population of a part with --kit (default: the limit the probe used for the file)")
    a = ap.parse_args()
    with open(a.report, encoding="utf-8") as f:
        report = json.load(f)
    if "models" not in report:
        sys.exit("%s is no report of the Fusion probe (no `models`)" % a.report)
    print(render(*compare(report, a.tolerance, a.many_edges)))
    if a.kit:
        try:
            import fusion_classes
        except ImportError:
            fusion_classes = None
        if fusion_classes is None or not fusion_classes.HAVE_OCC:
            sys.exit("--kit needs OpenCASCADE and numpy: venv/bin/pip install cadquery-ocp numpy (doc/building.md)")
        print()
        tests, population, missing, probed = classes(report, a.kit, a.min_area)
        print(render_classes(tests, population, missing, variants(probed)))


if __name__ == "__main__":
    main()
