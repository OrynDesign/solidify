#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""The class of every flat and cylindrical face of our STEP file, the way Fusion's Press/Pull sees it, WITHOUT running Fusion.

For each pair `OURS.step ORIGINAL.step` (the original is the CAD's own file of the same part, as your models database holds it, see `models_db.py`) it prints how
many faces of `--min-area` mm2 and over are `S` (neither of the others), `X` (a joint that should be tangent is off by 1e-5 degrees or more with
a cone, torus or sphere near) or `F` (a facet of a curved face of the original, or next to one: `Fa` of cylinders, tori, cones, spheres, `Ff` of
free-form faces, `Fm` of both), and the share of Press/Pull tests that the fifth round of the Fusion probe (2026-11-25/26) says each class
survives (S 91%, F 19%, and X 73% where the worst tangent joint is under a hundredth of a degree, `Xs`, and 12% from there up, `Xb`) applied to
those counts: `expected`. The column `X` counts both kinds of X and `Xb`, the last column, the bad ones. It is the fastest proxy for what Fusion
will do with a file: a change of the program that lowers the F share and the bad X share of the faces raises `expected`. With `--list F` (or `Xb`,
`Xs`, `X` for both, `S`) it names the faces of that class (kind, area, place).

    venv/bin/python scripts/class_shares.py OURS.step ORIGINAL.step [OURS2.step ORIGINAL2.step ...] [--min-area 4] [--list F]

The module `fusion_classes.py` beside it does the work (OpenCASCADE and numpy: `venv/bin/pip install cadquery-ocp numpy`, doc/building.md).
Exit status 0.
"""
import argparse
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fusion_classes as fcl  # noqa: E402

KINDS = ("plane", "cylinder")  # the faces the probe pulls
RATE = {"S": 0.91, "Xs": 0.73, "Xb": 0.12, "F": 0.19}  # fifth round of the probe, 14 parts and the census: share of the Press/Pull tests that worked, by class


def label(facts):
    """`S`, `Xs` (the worst tangent joint is under `fusion_classes.BAD`), `Xb` (from it up) or `Fa`, `Ff`, `Fm`."""
    c = fcl.classify(facts)
    if c == "X":
        return "Xb" if facts["worst_joint"] >= fcl.BAD else "Xs"
    return c + (fcl.family(facts) if c == "F" else "")


def shares(ours_path, original_path, min_area):
    step, original = fcl.Step.read(ours_path), fcl.Step.read(original_path)
    rows = []
    for i in range(len(step.faces)):
        if step.kind(i) in KINDS and step.area(i) >= min_area:
            rows.append((label(step.facts(i, original)), step.kind(i), step.area(i), step.inside(i)))
    return rows, len(step.faces)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("files", nargs="+", help="OURS.step ORIGINAL.step, in pairs")
    ap.add_argument("--min-area", type=float, default=4.0, help="mm2: the smallest face counted (the probe's limit, 4)")
    ap.add_argument("--list", choices=("S", "X", "Xs", "Xb", "F"), help="list the faces of this class too (X: both kinds)")
    a = ap.parse_args()
    if len(a.files) % 2:
        ap.error("the files go in pairs: OURS.step ORIGINAL.step")
    if not fcl.HAVE_OCC:
        sys.exit("class_shares.py needs OpenCASCADE and numpy: venv/bin/pip install cadquery-ocp numpy (doc/building.md)")
    total = {k: 0 for k in ("S", "Xs", "Xb", "Fa", "Ff", "Fm")}
    print("%-44s %6s %5s %5s %5s %5s %5s %5s  %8s %5s" % ("file", "faces", "n", "S", "X", "Fa", "Ff", "Fm", "expected", "Xb"))
    for ours, orig in zip(a.files[::2], a.files[1::2]):
        rows, faces = shares(ours, orig, a.min_area)
        c = {k: sum(1 for r in rows if r[0] == k) for k in total}
        for k in total:
            total[k] += c[k]
        n = len(rows)
        expected = sum(RATE[r[0] if r[0][0] == "X" else r[0][0]] for r in rows) / n if n else 0
        print("%-44s %6d %5d %5d %5d %5d %5d %5d  %7.0f%% %5d" % (os.path.basename(ours)[:44], faces, n, c["S"], c["Xs"] + c["Xb"], c["Fa"], c["Ff"], c["Fm"], 100 * expected, c["Xb"]))
        if a.list:
            for cls, kind, area, point in sorted(rows, key=lambda r: -r[2]):
                if cls.startswith(a.list):
                    print("    %-3s %-9s %9.2f mm2 at %s" % (cls, kind, area, "(%.2f, %.2f, %.2f)" % point if point else "?"))
    n = sum(total.values())
    if n and len(a.files) > 2:
        print("%-44s %6s %5d %5d %5d %5d %5d %5d  %7.0f%% %5d" % ("ALL", "", n, total["S"], total["Xs"] + total["Xb"], total["Fa"], total["Ff"], total["Fm"],
              100 * (RATE["S"] * total["S"] + RATE["Xs"] * total["Xs"] + RATE["Xb"] * total["Xb"] + RATE["F"] * (total["Fa"] + total["Ff"] + total["Fm"])) / n, total["Xb"]))


if __name__ == "__main__":
    main()
