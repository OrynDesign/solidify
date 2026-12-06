#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Joins the rounds of Fusion on the SAME places, found by POSITION: a place is the ORIGINAL CAD's edge, identified by the middle point of that edge in the CAD's frame (the ids `@E12` and the
stratum of a target change from kit to kit: an edge that ours has made one B-spline leaves `c-chain`, and the number of a place is only good inside one kit).

    join_rounds.py --round NAME=REPORT:TARGETS[:TARGETS] ... [--control NAME] [--stratum c-chain|all]

`--round`: a round, in the order of the rounds, with the report and the kit's `targets/` folder (more than one when the kit has the ids of another: the kit 10 has only ours and the ids of the
kit 9, so `r10=REPORT10:KIT10/targets:KIT9/targets`). The position of a place is the `mid_mm` of the `__original.json` target, or the `orig_mid_mm` of the `__ours.json` one (the kit 12 on). Two places
of a part are the same if their middle points are less than `SAME` apart. `--control`: the round whose original is taken as the original of every round (the round with the originals of every
place: a kit that has only ours has none); by default the first round that has the place with its original. A place counts if its label is `--stratum` in ANY of the rounds (default `c-chain`), is
in ALL the rounds with ours, and the original works there (`ok`) in the round that gives the original: the places that matter are the ones where the CAD works.

For `chamfer0.2` (the chain), `chamfer0.2_single` and `fillet1`: the places, ours `ok / failed / hang / left out` in each round (`skipped`, `notfound` and `unfit` are left out, never failures), the
transitions between consecutive rounds (`FAILED -> WORKED`, `WORKED -> FAILED`, the places that stay), by part and by the type of OUR edge in the last round, and the check of the control: the
places where two rounds both have the original, and in how many it gives the same outcome (it is the same file at the same place: it must be all of them). Exit status 0; 2 if a round cannot be read."""
import argparse
import collections
import json
import math
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import fusion_pairs as fp  # noqa: E402
import fusion_survey as fs  # noqa: E402

OPS = ("chamfer0.2", "chamfer0.2_single", "fillet1")
SAME = 0.05  # mm: the middle point of the same CAD edge is the same to 1e-6 in every kit; two different edges of 2 mm or more do not have their middle points this close
LEFT_OUT = ("skipped", "notfound", "unfit")


def kind_of(why, word):
    """The kind that the `why` of a target says for `word` (`nostro` = ours, `originale`): `c-chain @E1: nostro line (catena di 7), originale arc` gives `line` and `arc`."""
    m = re.search(r"%s (\w+)" % word, why)
    return m.group(1) if m else "?"


def collect(report):
    """{(part, variant): {id: {"why", "stratum", "ops": {op: outcome}, "chain", "mid"}}} for the edge targets of a report."""
    out = collections.defaultdict(dict)
    for m in report["models"]:
        for rec in m.get("sample", {}).get("edges", []):
            why = (rec.get("target") or {}).get("why") or ""
            for i in fp.PLACE.findall(why):
                out[fs.split(m["file"])][i] = {"why": why, "stratum": why.split(" @")[0], "ops": {op: fp.outcome(rec, op) for op in rec.get("tests") or {}},
                                               "chain": rec.get("chain"), "mid": rec.get("mid_mm")}
    return out


def part_of(name):
    """The part without the group prefix of the kit (`a-`, `b-`, `e-`, `f-`, `y-`, `z-`: `build_kit9.name_of`): a part keeps its name from kit to kit, its group does not. The experiments (`x-`) are other files."""
    return re.sub(r"^[abefyz]-", "", name)


def positions(folders):
    """{(part, id): the middle point of the original's edge} of the places of the kits' `targets/` folders (the first folder that has a place wins)."""
    out = {}
    for folder in folders:
        for name in sorted(os.listdir(folder)):
            if not name.endswith((".json")) or "__" not in name:
                continue
            part, variant = fs.split(name)
            with open(os.path.join(folder, name), encoding="utf-8") as f:
                for t in json.load(f).get("edges", []):
                    mid = t["mid_mm"] if variant == "original" else t.get("orig_mid_mm")
                    for i in t.get("places", []) if mid else []:
                        out.setdefault((part_of(part), i), tuple(mid))
    return out


def read(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def load(report, folders):
    """{(part, mid): {variant: record}} of a round: every place of the report whose original's position the targets say."""
    mids, out = positions(folders), {}
    for (part, variant), d in collect(report).items():
        for i, rec in d.items():
            if (part_of(part), i) in mids:
                out.setdefault((part_of(part), mids[part_of(part), i]), {})[variant] = rec
    return out


def merge(rounds):
    """[{"part", "mid", "rounds": {name: {variant: record}}}] of the places of the rounds ([(name, load())]): the same part and the middle points less than `SAME` apart are one place."""
    places = []
    for name, data in rounds:
        for (part, mid), recs in data.items():
            near = [p for p in places if p["part"] == part and name not in p["rounds"] and math.dist(p["mid"], mid) < SAME]
            hit = min(near, key=lambda p: math.dist(p["mid"], mid), default=None)
            if hit is None:
                places.append({"part": part, "mid": mid, "rounds": {}})
                hit = places[-1]
            hit["rounds"][name] = recs
    return places


def original_of(place, op, control):
    """The outcome of the original at the place: the control round's, else the first round that has it."""
    order = [control] if control else []
    for name in order + [n for n in place["rounds"] if n != control]:
        rec = place["rounds"].get(name, {}).get("original")
        if rec and op in rec["ops"]:
            return rec["ops"][op]
    return None


def common(places, names, stratum):
    """The places that have ours in every round and the label `stratum` in any round (any label with 'all')."""
    return [p for p in places if all("ours" in p["rounds"].get(n, {}) for n in names)
            and (stratum == "all" or any(v["stratum"] == stratum for r in p["rounds"].values() for v in r.values()))]


def tally(outcomes):
    c = collections.Counter("ok" if o == "ok" else "failed" if o == "fail" else "hang" if o == "hang" else "left out" for o in outcomes)
    return "ok %d  failed %d  hang %d  left out %d" % (c["ok"], c["failed"], c["hang"], c["left out"])


def step(a, b):
    """The move of one place between two rounds: `FAILED -> WORKED`, `WORKED -> FAILED`, `worked`, `failed` (a hang is a failure); `left out` if either was not tried."""
    if a in LEFT_OUT or b in LEFT_OUT or a is None or b is None:
        return "left out"
    return "FAILED -> WORKED" if a != "ok" and b == "ok" else "WORKED -> FAILED" if a == "ok" and b != "ok" else "worked" if a == "ok" else "failed"


def section(rounds, control=None, stratum="c-chain"):
    """The tables of the join of `rounds` ([(name, report dict, [targets folders])]): see the docstring of the module."""
    names = [n for n, _, _ in rounds]
    places = merge([(n, load(r, f)) for n, r, f in rounds])
    sel = common(places, names, stratum)
    out = ["JOIN OF THE ROUNDS %s on the same places (the original's edge by position; label %s in any round): %d places in all the rounds of %d in some" % (", ".join(names), stratum, len(sel), len(places))]
    for op in OPS:
        works = [p for p in sel if original_of(p, op, control) == "ok"]
        if not works and not any(op in v["ops"] for p in sel for r in p["rounds"].values() for v in r.values()):
            continue
        ours = lambda p, n: p["rounds"][n]["ours"]["ops"].get(op)  # noqa: E731
        out += ["", "%s: %d places where the original works" % (op, len(works))]
        out += ["  %-6s %s   %s" % (n, tally(ours(p, n) for p in works), fp.fmt(sum(1 for p in works if ours(p, n) == "ok"), sum(1 for p in works if ours(p, n) not in LEFT_OUT))) for n in names]
        for a, b in zip(names, names[1:]):
            c = collections.Counter(step(ours(p, a), ours(p, b)) for p in works)
            out.append("  %s -> %s: %s" % (a, b, ", ".join("%s %d" % kv for kv in sorted(c.items()))))
        for title, key in (("part", lambda p: p["part"]), ("our edge in %s" % names[-1], lambda p: kind_of(p["rounds"][names[-1]]["ours"]["why"], "nostro"))):
            group = collections.defaultdict(list)
            for p in works:
                group[key(p)].append(p)
            out.append("  by %s (places, then ours ok in each round):" % title)
            out += ["    %-46s %3d   %s" % (k, len(v), "  ".join("%3d" % sum(1 for p in v if ours(p, n) == "ok") for n in names)) for k, v in sorted(group.items(), key=lambda kv: (-len(kv[1]), kv[0]))]
        both = [(p, [r["original"]["ops"].get(op) for r in p["rounds"].values() if "original" in r and r["original"]["ops"].get(op) in fp.DONE]) for p in sel]
        both = [o for p, o in both if len(o) > 1]
        out.append("  control: the original gives the same outcome in %d of %d places that two rounds both have" % (sum(1 for o in both if len(set(o)) == 1), len(both)))
    return "\n".join(out)


def parse(spec):
    """`NAME=REPORT:TARGETS[:TARGETS]` -> (name, report dict, [folders])."""
    name, _, rest = spec.partition("=")
    path, *folders = rest.split(":")
    if not name or not folders:
        raise ValueError("a round is NAME=REPORT.json:TARGETS_FOLDER (got %r)" % spec)
    return name, read(path), folders


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--round", action="append", required=True, metavar="NAME=REPORT:TARGETS[:TARGETS]")
    ap.add_argument("--control", help="the round whose original is the original of every round")
    ap.add_argument("--stratum", default="c-chain", help="the label of the places (the `why` of the target; `all` for every place, default c-chain)")
    a = ap.parse_args(argv)
    try:
        rounds = [parse(s) for s in a.round]
    except (OSError, ValueError) as ex:
        print("cannot read the rounds: %s" % ex, file=sys.stderr)
        return 2
    print(section(rounds, a.control, a.stratum))
    return 0


if __name__ == "__main__":
    sys.exit(main())
