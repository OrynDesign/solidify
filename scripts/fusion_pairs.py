#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""One command to read the report of the complete Fusion run (the kit 9): the tests of the edges and the faces of OURS, of the B-spline variants (`nurbs`, `blends`) and of
the CAD ORIGINAL, paired by place, plus the survey, the battery, the blocks and the slow tests.

    fusion_pairs.py REPORT.json [--targets KIT/targets] [--only pairs|survey|battery|slow]

A target of the kit has its place in its `why`: `STRATUM @E12: ...` (an edge) or `STRATUM @F3: ...` (a face; one target may hold several places, `@F3 @F9`): every file
of a part has the target at the same place with the same `@id`, and the report keeps the `why`. So the pairing is by content, not by position; `--targets` also
checks, for every target, that the `why` in the report is the kit's own at the index the report gives it (the report numbers the targets from 1), and stops with status 2
and no tables if one is not.

For each variant against the original (and against ours for the B-spline variants): pairs where both have a result (a hang counts as a failure), how many only the
variant fails (= a defect of ours: the original works there) with the 95% Wilson interval, per stratum (that of ours at the place) and per part; and, for ours, the
number of the rounds of before (edges: round 8, faces: round 7), the same criterion. Then the survey (`fusion_survey.py`: what Fusion calls our faces, the tangent
chains, the physical properties, the fidelity measured by Fusion, the round trip through STEP), the battery (each operation per variant: ok of tried, seconds), and the
hangs and the slow tests per file and per operation. Exit status 0; 2 if a report cannot be read or the pairing is off."""
import argparse
import collections
import json
import math
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fusion_survey as fs  # noqa: E402

PLACE = re.compile(r"@([FE]\d+)")
DONE = ("ok", "fail", "hang")  # the results that make a pair; a hang counts as a failure
VARIANTS = ("ours", "nurbs", "blends")
# what ours did against the original in the earlier rounds with the same criterion: stratum -> (pairs where only ours failed, pairs)
REF = {"edges": {"chamfer0.2": {"a-line": (0, 76), "b-arc": (1, 78), "c-chain": (49, 86), "d-spline": (12, 54), "e-blend": (11, 73), "f-other": (0, 62), "ALL": (73, 429)},
                 "chamfer0.2_single": {"a-line": (0, 76), "b-arc": (0, 78), "c-chain": (45, 75), "d-spline": (6, 54), "e-blend": (1, 72), "f-other": (0, 62), "ALL": (52, 417)},
                 "fillet1": {"a-line": (0, 76), "b-arc": (2, 78), "c-chain": (38, 86), "d-spline": (14, 54), "e-blend": (7, 73), "f-other": (0, 62), "ALL": (61, 429)}},
       "faces": {"pull+0.1": {"Xb": (27, 83), "Xs": (4, 37), "S-blend": (6, 78), "S-plain": (0, 9), "curved 0-4": (0, 22), "curved 5-19": (6, 24), "curved 20+": (0, 10),
                              "plane by curved": (8, 49), "Fa": (4, 24), "near": (9, 25), "Fm": (0, 24), "ALL": (64, 385)}}}
REF_NAME = {"edges": "round 8", "faces": "round 7"}


def wilson(k, n, z=1.96):
    if n == 0:
        return (0.0, 1.0)
    p, d = k / n, 1 + z * z / n
    c, h = (p + z * z / (2 * n)) / d, z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / d
    return (max(0.0, c - h), min(1.0, c + h))


def fmt(k, n):
    if n == 0:
        return "-"
    lo, hi = wilson(k, n)
    return "%d/%d %.0f%% [%.0f-%.0f]" % (k, n, 100.0 * k / n, 100 * lo, 100 * hi)


def outcome(rec, op):
    """'ok' | 'fail' | 'hang' | 'skipped' | 'notfound' | 'unfit' for the test `op` on a record of the report."""
    t, r = rec.get("target") or {}, (rec.get("tests") or {}).get(op)
    return ("notfound" if not t.get("found", True) else "unfit" if t.get("unfit") else "skipped" if r is None or "skipped" in r else "hang" if r.get("hang") else "ok" if r.get("ok") else "fail")


def places(report):
    """({(part, variant): {kind: {id: {"stratum", "ops": {op: outcome}}}}}, the ops of each kind, the targets whose `why` has no id): the targets of every model by place."""
    found, ops, noid = collections.defaultdict(lambda: {"edges": {}, "faces": {}}), {"edges": set(), "faces": set()}, 0
    for m in report["models"]:
        key = fs.split(m["file"])
        for kind in ("edges", "faces"):
            for rec in m.get("sample", {}).get(kind, []):
                tests = set(rec.get("tests") or {})
                ops[kind] |= tests
                why = (rec.get("target") or {}).get("why") or ""
                ids = PLACE.findall(why)
                noid += bool(rec.get("target")) and not ids
                for i in ids:
                    found[key][kind][i] = {"stratum": why.split(" @")[0], "ops": {}, "rec": rec}
    for m in report["models"]:
        key = fs.split(m["file"])
        for kind in ("edges", "faces"):
            for i, v in found[key][kind].items():
                rec = v.pop("rec", None) or {}  # popped once: popping inside the comprehension left every operation but the first as `skipped`
                v["ops"] = {op: outcome(rec, op) for op in sorted(ops[kind])}
    return found, {k: sorted(v) for k, v in ops.items()}, noid


def check_pairing(report, folder):
    """[(file, kind, index)] of the targets whose `why` in the report is not the kit's at index - 1 (`folder` = the kit's `targets/`)."""
    bad = []
    for m in report["models"]:
        path = os.path.join(folder, os.path.splitext(m["file"])[0] + ".json")
        if not os.path.exists(path):
            continue
        with open(path, encoding="utf-8") as f:
            kit = json.load(f)
        for kind in ("edges", "faces"):
            for rec in m.get("sample", {}).get(kind, []):
                t = rec.get("target") or {}
                k = t.get("index")
                if k is None:
                    continue
                want = kit.get(kind, [])[k - 1]["why"] if 1 <= k <= len(kit.get(kind, [])) else None
                if want is None or (t.get("why") or "") != (want if len(want) <= 200 else want[:197] + "..."):
                    bad.append((m["file"], kind, k))
    return bad


def pair_class(a, b):
    return "both ok" if a == b == "ok" else "ONLY" if b == "ok" else "ref only" if a == "ok" else "both failed"


def pairs_of(data, part, variant, other, kind, op):
    """[(id, stratum, result of variant, result of other)] of a part: the places that both files have, the stratum that of ours at the place (the variant's own where ours has none)."""
    mine, theirs, ours = data.get((part, variant), {}).get(kind, {}), data.get((part, other), {}).get(kind, {}), data.get((part, "ours"), {}).get(kind, {})
    return [(i, (ours.get(i) or v)["stratum"], v["ops"].get(op), theirs[i]["ops"].get(op)) for i, v in mine.items() if i in theirs]


def tables(data, parts, kind, op, variant, other, ref=None):
    rows = [r for p in parts for r in [(p,) + x for x in pairs_of(data, p, variant, other, kind, op)] if r[3] in DONE and r[4] in DONE]
    allv = [(p, i, s, a) for p in parts for i, s, a, _ in pairs_of(data, p, variant, other, kind, op)]
    out = ["", "%s %s: %s against %s, at the same places (pairs where both have a result; ONLY = %s fails and %s works there)" % (kind, op, variant, other, variant, other),
           "%-18s %-24s %5s %6s %8s %7s   %s" % ("stratum", "pairs: ONLY failed / pairs", "both", "ONLY", other[:8] + " only", "both", "%s (%s)" % ("ours against the original in " + REF_NAME[kind], "same criterion") if ref else ""),
           "%-18s %-24s %5s %6s %8s %7s" % ("", "", "ok", "", "", "failed")]
    for s in sorted({r[2] for r in rows}) + ["ALL"]:
        sel = [r for r in rows if s in ("ALL", r[2])]
        c = collections.Counter(pair_class(r[3], r[4]) for r in sel)
        rate = sum(1 for r in allv if s in ("ALL", r[2]) and r[3] in DONE), sum(1 for r in allv if s in ("ALL", r[2]) and r[3] == "ok")
        out.append("%-18s %-24s %5d %6d %8d %7d   %s" % (s, fmt(c["ONLY"], len(sel)), c["both ok"], c["ONLY"], c["ref only"], c["both failed"], fmt(*ref[s]) if ref and s in ref else ("(%s works on %s of its %s)" % (variant, rate[1], rate[0]) if s == "ALL" else "")))
    by = collections.defaultdict(collections.Counter)
    for r in rows:
        by[r[0]][pair_class(r[3], r[4])] += 1
    out.append("per part: both ok / ONLY / %s only / both failed" % other)
    out += ["  %-46s %4d %4d %4d %4d" % (p, c["both ok"], c["ONLY"], c["ref only"], c["both failed"]) for p, c in sorted(by.items(), key=lambda kv: (-kv[1]["ONLY"], kv[0]))]
    return out


PRIMARY = ("chamfer", "fillet", "pull")  # the operations of edges and faces whose pairs are read in full; the battery's are in `battery_section`


def pairs_section(data, ops, parts):
    out = ["A. PAIRS BY PLACE (the id of the place is in the `why` of the target of every file)"]
    for kind in ("edges", "faces"):
        for op in (o for o in ops[kind] if o.startswith(PRIMARY)):
            if not any(v["ops"].get(op) in DONE for d in data.values() for v in d[kind].values()):
                continue
            for variant in VARIANTS:
                if any(variant == k[1] for k in data):
                    out += tables(data, parts, kind, op, variant, "original", REF.get(kind, {}).get(op) if variant == "ours" else None)
            for variant in VARIANTS[1:]:
                if any(variant == k[1] for k in data):
                    out += tables(data, parts, kind, op, variant, "ours")
    out.append("(round 8, chamfer0.2 by part, pairs where only ours failed: part-27 22 of 40, part-33 15 of 25, part-36 8 of 19, part-45 1 of 11)")
    return "\n".join(out)


def stats(values):
    v = sorted(values)
    return "-" if not v else "%.1f/%.1f/%.1f" % (v[len(v) // 2], v[min(len(v) - 1, int(0.95 * len(v)))], v[-1])


def tests_of(report):
    """[(file, variant, kind, op, test, why)] of every test of every record of the report (edges, faces, bodies)."""
    out = []
    for m in report["models"]:
        for kind in ("edges", "faces", "bodies"):
            for rec in m.get("sample", {}).get(kind, []):
                out += [(m["file"], fs.split(m["file"])[1], kind, op, t, (rec.get("target") or {}).get("why", "")) for op, t in (rec.get("tests") or {}).items()]
    return out


def body_results(report):
    """{(part, variant): {op: outcome}} of the tests on the body of each file (scale, mirror, split, combine)."""
    out = {}
    for m in report["models"]:
        for rec in m.get("sample", {}).get("bodies", [])[:1]:
            out[fs.split(m["file"])] = {op: outcome({"target": {}, "tests": rec["tests"]}, op) for op in rec.get("tests", {})}
    return out


def battery_section(report, data, ops, parts, variants):
    cells, secs = collections.defaultdict(collections.Counter), collections.defaultdict(list)
    for f, v, kind, op, t, _ in tests_of(report):
        if not op.startswith(PRIMARY):
            cells[op][v, fs.L.status_of(t)] += 1
            secs[op].append(t.get("seconds") or 0)
    rows = [[op] + ["%d/%d" % (c[v, "ok"], sum(n for (vv, st), n in c.items() if vv == v and st != "skipped")) if any(vv == v for vv, _ in c) else "-" for v in variants] + [stats(secs[op])] for op, c in sorted(cells.items())]
    out = ["C. BATTERY (ok / tried per variant; seconds p50/p95/max)", fs.table(rows, ["operation"] + variants + ["seconds"]) if rows else "(no battery in this report)"]
    body, pair_rows = body_results(report), []
    for op in [o for o in ops["faces"] if not o.startswith(PRIMARY)] + sorted({o for r in body.values() for o in r}):
        for v in VARIANTS:
            if op in ops["faces"]:
                c = collections.Counter(pair_class(a, b) for p in parts for _, _, a, b in pairs_of(data, p, v, "original", "faces", op) if a in DONE and b in DONE)
            else:
                c = collections.Counter(pair_class(body[p, v][op], body[p, "original"][op]) for p in parts if (p, v) in body and (p, "original") in body and body[p, v].get(op) in DONE and body[p, "original"].get(op) in DONE)
            if sum(c.values()):
                pair_rows.append([op, v, c["both ok"], c["ONLY"], c["ref only"], c["both failed"]])
    if pair_rows:
        out += ["against the original at the same place (faces) or in the same part (body): ONLY = the variant fails where the original works", fs.table(pair_rows, ["operation", "variant", "both ok", "ONLY", "orig only", "both failed"])]
    return "\n".join(out)


def slow_section(report, variants):
    slow_s = float((report.get("config") or {}).get("slow_s", 10))
    all_tests = tests_of(report)
    out = ["D. BLOCKS AND SLOW TESTS (slow = more than %g s)" % slow_s, "blocks of Fusion: %d" % len(report.get("hangs", []))]
    out += ["  %s  %s  %s  by %s  %s s" % (h.get("model"), h.get("op") or h.get("where"), h.get("target"), h.get("by"), h.get("seconds")) for h in report.get("hangs", [])]
    per = collections.defaultdict(list)
    for f, v, kind, op, t, _ in all_tests:
        per[op].append(t.get("seconds") or 0)
    out.append("seconds per operation (p50/p95/max), and the tests over the limit:")
    out += ["  %-22s n=%-5d %s   slow %d" % (op, len(s), stats(s), sum(1 for x in s if x > slow_s)) for op, s in sorted(per.items())]
    by_file = collections.Counter(f for f, v, kind, op, t, _ in all_tests if (t.get("seconds") or 0) > slow_s)
    out.append("slow tests per file: " + (", ".join("%s %d" % kv for kv in by_file.most_common(10)) or "none"))
    out.append("the 10 slowest:")
    out += ["  %7.1f s  %-46s %-16s %s" % (t.get("seconds") or 0, f, op, why[:70]) for f, v, kind, op, t, why in sorted(all_tests, key=lambda x: -(x[4].get("seconds") or 0))[:10]]
    skipped = collections.Counter(f for f, v, kind, op, t, _ in all_tests if "skipped" in t)
    out.append("tests left out as slow (`skipped`): %d, in %d files" % (sum(skipped.values()), len(skipped)))
    return "\n".join(out)


def fidelity_summary(found, variants):
    """One line per variant over its files: the distance from our body to the original's (the Fusion kernel's own measure of the points sampled), in mm, and the share of the original's volume that the
    intersection of the two bodies is: median over the files of the p50 and of the p95, the largest maximum, and the lowest share."""
    rows = []
    for v in (x for x in variants if x != "original"):
        d, share, n = collections.defaultdict(list), [], 0
        for part, variant, m in found:
            h, b = fs.data(m, "hausdorff"), fs.data(m, "booleans")
            twin = next((o for p, x, o in found if p == part and x == "original"), None)
            vol = ((fs.data(twin, "physical") or {}).get("bodies") or [{}])[0].get("volume_mm3") if twin else None
            if variant != v or not (h or b):
                continue
            n += 1
            for way in ("ours_to_original", "original_to_ours"):
                for q in ("p50", "p95", "max"):
                    if h and h.get(way, {}).get(q) is not None:
                        d[way, q].append(h[way][q])
            if b and vol and b.get("intersection_mm3") is not None:
                share.append(b["intersection_mm3"] / vol)
        med = lambda xs: "-" if not xs else "%.4g" % sorted(xs)[len(xs) // 2]  # noqa: E731
        rows.append([v, n] + [med(d[w, q]) if q != "max" else ("-" if not d[w, q] else "%.4g" % max(d[w, q])) for w in ("ours_to_original", "original_to_ours") for q in ("p50", "p95", "max")]
                    + ["-" if not share else "%.5f" % min(share)])
    return "5b. FIDELITY per variant (median of the p50 and the p95 over the files, the largest max; mm)\n" + fs.table(rows, ["variant", "files", "->orig p50", "p95", "max", "orig-> p50", "p95", "max", "lowest intersection share"])


def survey_section(reports, found, variants):
    out = [fs.matrix(reports), fs.face_types(found, variants), fs.chains(found, variants), fs.face_pairs(found, 1e-3), fs.physical(found), fs.fidelity(found), fidelity_summary(found, variants), fs.operations(found, variants)]
    return "B. SURVEY (fusion_survey.py)\n\n" + "\n\n".join(out)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("report")
    ap.add_argument("--targets", help="the kit's targets/ folder: checks the pairing of every target against the kit's JSON")
    ap.add_argument("--only", choices=("pairs", "survey", "battery", "slow"))
    a = ap.parse_args(argv)
    try:
        reports, found = fs.load([a.report])
    except (OSError, ValueError, KeyError) as ex:
        print("cannot read the report: %s" % ex, file=sys.stderr)
        return 2
    report = reports[0]
    if a.targets:
        bad = check_pairing(report, a.targets)
        if bad:
            print("THE PAIRING IS OFF: %d targets whose `why` in the report is not the kit's at index - 1 (first: %s). No tables." % (len(bad), bad[0]))
            return 2
    data, ops, noid = places(report)
    variants = sorted({v for _, v, _ in found}, key=lambda v: (v != "ours", v != "original", v))
    parts = sorted({p for p, _ in data})
    head = "report %s, status %s, %d models of %d files, %d blocks; %d parts, variants %s%s" % (report.get("finished") or report.get("started"), report.get("status"), len(report["models"]), len(report.get("files", [])),
                                                                                              len(report.get("hangs", [])), len(parts), ", ".join(variants),
                                                                                              "; %d targets without a place id (the report is not of the kit 9)" % noid if noid else "")
    sections = {"pairs": lambda: pairs_section(data, ops, parts), "survey": lambda: survey_section(reports, found, variants), "battery": lambda: battery_section(report, data, ops, parts, variants), "slow": lambda: slow_section(report, variants)}
    print(head + "\n\n" + "\n\n".join(sections[k]() for k in sections if a.only in (None, k)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
