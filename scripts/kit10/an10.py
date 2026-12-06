#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""The analyser of the report of the kit 10 (or of the kit 9, filtered to the `c-chain` places): did our file work in Fusion where the CAD original works?

    an10.py REPORT.json [--originals REPORT9.json] [--before REPORT_BEFORE.json] [--targets KIT/targets] [--stratum c-chain|all] [--round NAME=REPORT:TARGETS ...] [--control NAME]

THE INDICATOR, for each operation (`chamfer0.2` on the tangent chain, `chamfer0.2_single` on the edge alone, `fillet1`): the places where the original works and ours works too, over the
places where the original works (a hang counts as a failure; a test left out, `skipped`, is counted apart: the fillet that the probe skips where both chamfers failed would have mostly
failed, so `fillet1` also gives the bound that counts them as failures), with the 95% Wilson interval; for the whole report, for each part and for each type of OUR edge at the place
(`nostro line` = a chord, `arc`, `bspline`: the `why` of the target). Then Fusion's own chain at the place (`chain` of the record: the edges `tangentiallyConnectedEdges` gives) of ours
against that of the original, with the indicator for each case.

`--originals` (a kit without `__original` files: Fusion gives the same answer on the same file, 193 of 193 chamfers at the round 9): the original's outcome and chain of each place from that report (the round 9).

`--before` (another report of this kit, or the round 9): the same places in both (the id `@E12` of the `why`), the transitions of OUR file operation by operation, failed to worked and worked
to failed, where the original works in both; and the control, the original itself in the two reports (the same file, the same place: it must give the same). The pairing is checked: the original's
edge of a place must be at the same point in both reports, else it stops with status 2 and no tables; `--targets` also checks, as `fusion_pairs.py` does, that the `why` of the report is the
kit's own at the index the report gives it.

`--round` (repeated, in order), `--control`: the join of the rounds by the POSITION of the original's edge (`join_rounds.py`, which says how), this report being the last round `now` (its `--targets` give
the positions): the ids and the strata of the places change from kit to kit, the edge of the CAD does not. THE SHELL (`shell0.5` on a face, the faces of the kit's battery): ours ok of tried by part and
the pairs at the same face as the original (the original from `--originals` where the kit has none), with the pairs where only ours fails. Exit status 0; 2 if a report cannot be read or the pairing is off."""
import argparse
import collections
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import fusion_pairs as fp  # noqa: E402
import fusion_survey as fs  # noqa: E402
import join_rounds as jr  # noqa: E402
from join_rounds import OPS, collect, kind_of, read  # noqa: E402,F401  (reading a report and the order of the operations: the join's, one place for them)

LADDER = re.compile(r"k-ladder-(exact|chords|arcs|lines)-(convex|concave|straight)-(x|n\d+|k\d+)$")  # the name of a file of the ladder (ladder.py)
SAME_POINT = 1e-4  # mm: the original's edge of a place is at the same point in two reports of the same file (Fusion reads it back the same)


def pairs(data, stratum):
    """[(part, id, ours, original)] for the places that both files of a part have, of the stratum (every one with 'all')."""
    return [(p, i, o, data[p, "original"][i]) for (p, v), d in sorted(data.items()) if v == "ours" and (p, "original") in data
            for i, o in sorted(d.items(), key=lambda kv: int(kv[0][1:])) if i in data[p, "original"] and stratum in ("all", o["stratum"])]


def ops_of(rows):
    seen = {op for _, _, o, g in rows for op in list(o["ops"]) + list(g["ops"])}
    return [op for op in OPS if op in seen] + sorted(op for op in seen if op not in OPS and op.startswith(("chamfer", "fillet")))


def count(rows, op, key=lambda r: "ALL"):
    """{group: [both work, only the original works, left out (ours skipped), of the places where the original works]}: ours is DONE (a hang is a failure) or `skipped`."""
    out = collections.defaultdict(lambda: [0, 0, 0])
    for r in rows:
        a, b = r[2]["ops"].get(op), r[3]["ops"].get(op)
        if b != "ok":
            continue
        c = out[key(r)]
        if a == "skipped":
            c[2] += 1
        elif a in fp.DONE:
            c[0] += a == "ok"
            c[1] += a != "ok"
    return out


def line(c):
    ok, no, skipped = c
    return "%s%s" % (fp.fmt(ok, ok + no), ("   (+%d skipped: if all failed %s)" % (skipped, fp.fmt(ok, ok + no + skipped))) if skipped else "")


def indicator(rows):
    out = ["A. THE INDICATOR: places where the original works and ours works too / places where the original works (%d places with both files)" % len(rows)]
    for op in ops_of(rows):
        out.append("")
        out.append("%s: %s" % (op, line(count(rows, op)["ALL"])))
        for title, key in (("part", lambda r: r[0]), ("our edge at the place", lambda r: kind_of(r[2]["why"], "nostro"))):
            c = count(rows, op, key)
            out += ["  by %s:" % title] + ["    %-46s %s" % (k, line(v)) for k, v in sorted(c.items(), key=lambda kv: (-sum(kv[1]), kv[0]))]
    return "\n".join(out)


def chains(rows):
    """Fusion's chain at the place, ours against the original's, with the indicator of the first operation of each case."""
    cases = collections.defaultdict(list)
    for r in rows:
        a, b = r[2]["chain"], r[3]["chain"]
        if a is not None and b is not None:
            cases["ours shorter" if a < b else "equal" if a == b else "ours longer"].append(r)
    if not cases:
        return "B. FUSION'S CHAIN AT THE PLACE: the report has no `chain` of the edges"
    op = ops_of(rows)[0]
    out = ["B. FUSION'S CHAIN AT THE PLACE (`chain` of the record, ours against the original's), %s where the original works:" % op]
    for k in ("ours shorter", "equal", "ours longer"):
        if k in cases:
            out.append("  %-14s %4d places   %s" % (k, len(cases[k]), line(count(cases[k], op)["ALL"])))
    one = [r for r in rows if r[2]["chain"] == 1]
    out.append("  ours is a chain of 1 (Fusion does not chain it): %d of %d places" % (len(one), sum(1 for r in rows if r[2]["chain"] is not None)))
    return "\n".join(out)


def ladder(data):
    """The ladder (ladder.py): for each synthetic corner, how it is written and by how many degrees the joints of its chain bend, what Fusion did on the middle piece (the three tests) and the
    chain that Fusion makes of it; the answer to where Fusion stops seeing a chain of chords or arcs and to whether the way the chain bends decides. '' without a ladder in the report."""
    rows = []
    for (part, variant), d in data.items():
        m = LADDER.match(part)
        if m and variant == "ours" and "E1" in d:
            family, turn, param = m.groups()
            kink = 0.0 if param == "x" else 90.0 / int(param[1:]) if param[0] == "n" else int(param[1:]) / 1000.0
            ops = d["E1"]["ops"]
            rows.append((turn, family, kink, [ops.get(op, "-") for op in OPS], d["E1"]["chain"]))
    if not rows:
        return ""
    rows.sort(key=lambda r: (r[0], ("exact", "arcs", "lines", "chords").index(r[1]), r[2]))
    return "D. THE LADDER (a rounded corner of radius 5 mm, the middle piece of its chain; the bend of the joints in degrees)\n" + fs.table([[t, f, "%g" % k] + o + ["-" if c is None else c] for t, f, k, o, c in rows],
                                                                                                                                      ["corner", "written as", "bend"] + list(OPS) + ["Fusion's chain"])


def check_pairs(before, after, rows):
    """[(part, id)] of the shared places whose original's edge is not at the same point in the two reports (Fusion reads back the same file at the same place)."""
    bad = []
    for p, i, o, g in rows:
        old = before.get((p, "original"), {}).get(i)
        if old and old["mid"] and g["mid"] and max(abs(x - y) for x, y in zip(old["mid"], g["mid"])) > SAME_POINT:
            bad.append((p, i))
    return bad


def transitions(before, data, stratum):
    """The same places in the two reports: our file operation by operation (where the original works in both), and the control, the original in both."""
    old, new = pairs(before, stratum), pairs(data, stratum)
    shared = {(p, i): (o, g) for p, i, o, g in old}
    rows = [(p, i, shared[p, i], (o, g)) for p, i, o, g in new if (p, i) in shared]
    out = ["C. BEFORE / AFTER on the same places: %d places in both (before %d, after %d)" % (len(rows), len(old), len(new))]
    for op in ops_of(new):
        t, per = collections.Counter(), collections.defaultdict(collections.Counter)
        for p, i, (bo, bg), (ao, ag) in rows:
            if bg["ops"].get(op) == ag["ops"].get(op) == "ok":  # the original works in both reports: the place can tell
                a, b = bo["ops"].get(op), ao["ops"].get(op)
                if a in fp.DONE and b in fp.DONE:
                    k = "worked -> worked" if a == b == "ok" else "FAILED -> WORKED" if b == "ok" else "WORKED -> FAILED" if a == "ok" else "failed -> failed"
                    t[k] += 1
                    per[p][k] += 1
                else:
                    t["left out (skipped)"] += 1
        both = [(bg["ops"].get(op), ag["ops"].get(op)) for _, _, (_, bg), (_, ag) in rows if bg["ops"].get(op) in fp.DONE and ag["ops"].get(op) in fp.DONE]
        out += ["", "%s: %s   (control, the original: %d of %d places give the same)" % (op, ", ".join("%s %d" % kv for kv in sorted(t.items())) or "no place", sum(1 for x, y in both if x == y), len(both))]
        out += ["    %-46s FAILED -> WORKED %d, WORKED -> FAILED %d" % (p, c["FAILED -> WORKED"], c["WORKED -> FAILED"]) for p, c in sorted(per.items()) if c["FAILED -> WORKED"] or c["WORKED -> FAILED"]]
    return "\n".join(out)


def shell(faces):
    """The shell (`shell0.5`: the face is removed and the body hollowed) of ours against the original at the same face (`faces`: `fusion_pairs.places` of the report, the original's faces completed from
    another report), by part: ours ok of tried, then the pairs (both tried) both ok / ONLY ours fails / only the original fails / both fail. '' if the report has no test of the shell."""
    rows, total = [], collections.Counter()
    for op in sorted({op for d in faces.values() for r in d["faces"].values() for op in r["ops"] if op.startswith("shell")}):
        for (part, variant), d in sorted(faces.items()):
            tried = {i: r["ops"][op] for i, r in d["faces"].items() if variant == "ours" and r["ops"].get(op) in fp.DONE}
            theirs = faces.get((part, "original"), {"faces": {}})["faces"]
            c = collections.Counter(fp.pair_class(o, theirs[i]["ops"].get(op)) for i, o in tried.items() if i in theirs and theirs[i]["ops"].get(op) in fp.DONE)
            if tried:
                rows.append([op, part, "%d/%d" % (sum(o == "ok" for o in tried.values()), len(tried)), sum(c.values()), c["both ok"], c["ONLY"], c["ref only"], c["both failed"]])
                total.update(c, ok=sum(o == "ok" for o in tried.values()), tried=len(tried))
    if not rows:
        return ""
    n = sum(total[k] for k in ("both ok", "ONLY", "ref only", "both failed"))
    rows.append(["ALL", "", "%d/%d" % (total["ok"], total["tried"]), n, total["both ok"], total["ONLY"], total["ref only"], total["both failed"]])
    return ("E. THE SHELL: ours ok of tried per part, and at the same faces as the original (pairs where both were tried; ONLY = ours fails where the original works): ONLY %s\n" % fp.fmt(total["ONLY"], n)
            + fs.table(rows, ["test", "part", "ours ok", "pairs", "both ok", "ONLY", "orig only", "both failed"]))


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("report")
    ap.add_argument("--originals", help="a report that has the `__original` files of the places (the round 9), for a kit that has only ours")
    ap.add_argument("--round", action="append", default=[], metavar="NAME=REPORT:TARGETS[:TARGETS]", help="a round before this report, for the join by position (`join_rounds.py`); this report is the round `now`")
    ap.add_argument("--control", help="the round of `--round` whose original is the original of every round")
    ap.add_argument("--before")
    ap.add_argument("--targets", help="the kit's targets/ folder: checks the pairing of every target against the kit's JSON")
    ap.add_argument("--stratum", default="c-chain", help="the places of this stratum (the label of the why); `all` for every place (default c-chain)")
    a = ap.parse_args(argv)
    if a.round and not a.targets:
        ap.error("--round needs --targets: the kit's folder gives the position of the places of this report")
    try:
        reports = [read(p) for p in (a.report, a.before) if p]
        originals = read(a.originals) if a.originals else {"models": []}
        rounds = [jr.parse(s) for s in a.round]
    except (OSError, ValueError) as ex:
        print("cannot read the report: %s" % ex, file=sys.stderr)
        return 2
    if a.targets:
        bad = fp.check_pairing(reports[0], a.targets)
        if bad:
            print("THE PAIRING IS OFF: %d targets whose `why` in the report is not the kit's at index - 1 (first: %s). No tables." % (len(bad), bad[0]))
            return 2
    data = collect(reports[0])
    faces = fp.places(reports[0])[0]
    for (part, variant), d in fp.places(originals)[0].items():  # the faces of the original in the other report, for the shell
        if variant == "original" and (part, "ours") in faces and (part, "original") not in faces:
            faces[part, "original"] = {"faces": {i: d["faces"][i] for i in faces[part, "ours"]["faces"] if i in d["faces"]}}
    for (part, variant), d in collect(originals).items():  # the places of ours that the report has: the original's record of the other report
        if variant == "original" and (part, "ours") in data and (part, "original") not in data:
            data[part, "original"] = {i: d[i] for i in data[part, "ours"] if i in d}
    off = [(p, i) for p, i, o, g in pairs(data, "all") if o["stratum"] != g["stratum"]]
    if off:
        print("THE PAIRING IS OFF: %d places whose original has another stratum in its `why` than ours (first: %s %s): the id of a place is not the same place in the two files. No tables." % (len(off), *off[0]))
        return 2
    rows = pairs(data, a.stratum)
    head = "report %s, status %s, %d models; %d places of the stratum %s with both files (%d places of ours without an original)" % (
        reports[0].get("finished") or reports[0].get("started"), reports[0].get("status"), len(reports[0]["models"]), len(rows), a.stratum, sum(len(d) for (p, v), d in data.items() if v == "ours") - len(pairs(data, "all")))
    sections = [indicator(rows), chains(rows)]
    if a.before:
        before = collect(reports[1])
        shared = [(p, i, o, g) for p, i, o, g in rows if i in before.get((p, "ours"), {}) and i in before.get((p, "original"), {})]
        bad = check_pairs(before, data, shared)
        if bad:
            print("THE PAIRING IS OFF: %d places whose original's edge is not at the same point in the two reports (first: %s %s). No tables." % (len(bad), *bad[0]))
            return 2
        sections.append(transitions(before, data, a.stratum))
    if rounds:
        sections.append(jr.section(rounds + [("now", reports[0], [a.targets])], a.control, a.stratum))
    print(head + "\n\n" + "\n\n".join(x for x in sections + [shell(faces), ladder(data)] if x))
    return 0


if __name__ == "__main__":
    sys.exit(main())
