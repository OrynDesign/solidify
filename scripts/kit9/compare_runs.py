#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""compare_runs.py RUN_A RUN_B: whether two runs of build_final.sh (folders final-<tag>) have the same layout: the same STEP files, the same targets, except for the parts that the
binaries changed (a part is changed if any of its STEP files differs by more than its header). Prints the differences and the verdict; exit status 1 if one is unexplained."""
import glob
import hashlib
import json
import os
import sys


def sha(path):
    with open(path, "rb") as f:
        return hashlib.sha1(f.read().split(b"\nDATA;", 1)[-1]).hexdigest()


def part(name):
    return name.rsplit("__", 1)[0]


def load(run):
    kit = os.path.join(run, "kit")
    steps = {os.path.basename(p): sha(p) for p in glob.glob(kit + "/*.step")}
    whys = {}
    for p in glob.glob(kit + "/targets/*.json"):
        with open(p, encoding="utf-8") as f:
            d = json.load(f)
        whys[os.path.basename(p)[:-5] + ".step"] = ([t["why"] for t in d["faces"]], [t["why"] for t in d["edges"]])
    with open(kit + "/config.json", encoding="utf-8") as f:
        cfg = json.load(f)
    return steps, whys, cfg


a, b = sys.argv[1:3]
(sa, wa, ca), (sb, wb, cb) = load(a), load(b)
changed_parts = {part(n) for n in set(sa) | set(sb) if sa.get(n) != sb.get(n)}
print("files: %d in A, %d in B; only A: %s; only B: %s" % (len(sa), len(sb), sorted(set(sa) - set(sb)) or "-", sorted(set(sb) - set(sa)) or "-"))
print("files with other geometry (the binaries changed them): %s" % (sorted(n for n in set(sa) & set(sb) if sa[n] != sb[n]) or "none"))
unexplained = []
for n in sorted(set(wa) & set(wb)):
    if wa[n] != wb[n] and part(n) not in changed_parts:
        unexplained.append(n)
print("files with other targets: %d, of them in a part that no binary changed: %d %s" % (sum(1 for n in set(wa) & set(wb) if wa[n] != wb[n]), len(unexplained), unexplained[:5]))
same_cfg = ca == cb or {k: v for k, v in ca.items() if k != "files"} == {k: v for k, v in cb.items() if k != "files"}
print("config.json: %s" % ("same keys and values (apart from the per-file entries)" if same_cfg else "DIFFERENT"))
fa, fb = ca.get("files", {}), cb.get("files", {})
print("per-file entries: %d against %d; different in files that no binary changed: %s" % (len(fa), len(fb), sorted(k for k in set(fa) & set(fb) if fa[k] != fb[k] and part(k + ".step") not in changed_parts)[:5] or "none"))
bad = unexplained or sa.keys() ^ sb.keys() and not changed_parts or not same_cfg
print("VERDICT: %s" % ("DIFFERENT IN A WAY THE BINARIES DO NOT EXPLAIN" if bad else "same layout (differences, if any, are in the parts that the binaries changed)"))
sys.exit(1 if bad else 0)
