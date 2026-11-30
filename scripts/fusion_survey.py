#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""What a report of the Fusion probe 1.4 (`fusion_report.json`) says about ours, the original and the B-spline variant of each part: the survey
and the battery, side by side, with no hand work.

    fusion_survey.py REPORT.json [REPORT2.json ...] [--faces] [--tol 1e-3]

The files of a part are `PART__VARIANT.step` (`ours`, `original`, `nurbs`...; a one-letter prefix `e-` is part of the part's name). It prints:
  1. the matrix of the API: per check and per test, how many ok / api_missing (with the name) / errors / skipped / blocks;
  2. faces by type of surface per variant (count and share of the area): how Fusion reads OUR faces against the original's;
  3. the tangent chains of faces as Fusion sees them: the curved faces that are alone (a chain of 1) against those in a chain of 2 or more, and
     the edges' chain sizes; with `--faces` the faces of ours and of the original paired by place (centroid within `--tol` of the part's size and the
     same area within 1%) and, on the pairs, how often ours is alone where the original is in a chain (the direct measure of `chain_short`) and the type
     of surface that differs;
  4. the physical properties: volume and area of ours against the original, the bodies, shells that are not closed, bodies that are not solid;
  5. the fidelity that Fusion's kernel measured (booleans, interference, the distance in both directions) per variant;
  6. the stability through STEP (export and import again) and the tests: how often each worked per variant, and the seconds of each check.
Exit status 0; 2 if a report cannot be read.
"""
import argparse
import collections
import json
import math
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "fusion", "SolidifyProbe"))
import probe_logic as L  # noqa: E402  (stdlib only)

TYPES = ("piano", "cilindro", "cono", "sfera", "toro", "nurbs", "altro")


def split(name):
    """(part, variant) of `PART__VARIANT.step`: the variant is '' for a file with no `__`."""
    stem = os.path.splitext(name)[0]
    return tuple(stem.rsplit("__", 1)) if "__" in stem else (stem, "")


def load(paths):
    """[(part, variant, model)] of every model of the reports, and the reports."""
    reports, found = [], []
    for path in paths:
        with open(path, encoding="utf-8") as f:
            report = json.load(f)
        reports.append(report)
        for m in report["models"]:
            found.append(split(m["file"]) + (m,))
    return reports, found


def data(model, check):
    c = model.get("survey", {}).get(check, {})
    return c.get("data") if c.get("status") == "ok" else None


def pct(a, b):
    return "-" if not b else "%.1f%%" % (100.0 * a / b)


def table(rows, header):
    widths = [max(len(str(r[i])) for r in [header] + rows) for i in range(len(header))]
    return "\n".join("  ".join(str(c).ljust(w) for c, w in zip(r, widths)).rstrip() for r in [header] + rows)


def matrix(reports):
    merged = {"models": [m for r in reports for m in r["models"]]}
    rows = []
    for k, v in L.api_matrix(merged).items():
        rows.append([k, v["ok"], ", ".join("%s (%d)" % kv for kv in v["api_missing"].items()) or "-", v["error"], v["skipped"], v["hang"], (v.get("example") or "-")[:60]])
    return "1. MATRICE DELLE API\n" + (table(rows, ["controllo", "ok", "api_missing", "errori", "saltati", "blocchi", "esempio"]) if rows else "(nessun controllo)")


def face_types(found, variants):
    total = {v: collections.Counter() for v in variants}
    area = {v: collections.Counter() for v in variants}
    for part, variant, m in found:
        c = data(m, "census")
        if c:
            for kind, cell in c["faces"]["types"].items():
                total[variant][kind] += cell["count"]
                area[variant][kind] += cell["area_mm2"]
    kinds = [k for k in TYPES if any(total[v][k] for v in variants)] + sorted({k for v in variants for k in total[v]} - set(TYPES))
    rows = [[k] + ["%d (%s)" % (total[v][k], pct(area[v][k], sum(area[v].values()))) for v in variants] for k in kinds]
    rows.append(["total"] + [sum(total[v].values()) for v in variants])
    return "2. FACCE PER TIPO DI SUPERFICIE, conteggio (quota dell'area)\n" + table(rows, ["tipo"] + variants)


def chains(found, variants):
    rows = []
    for v in variants:
        iso = chained = parts = 0
        sizes, edge = collections.Counter(), collections.Counter()
        for part, variant, m in found:
            c = data(m, "chains")
            if c and variant == v:
                parts += 1
                iso, chained = iso + c["curved_isolated"], chained + c["curved_chained"]
                sizes.update(c["components"]["chains_by_size"])
                edge.update(c["edges"]["chains_by_size"])
        rows.append([v, parts, iso, chained, pct(iso, iso + chained), " ".join("%s:%d" % kv for kv in sizes.items() if kv[1]) or "-", " ".join("%s:%d" % kv for kv in edge.items() if kv[1]) or "-"])
    return "3. CATENE TANGENTI come le vede Fusion\n" + table(rows, ["variante", "file", "curve sole", "curve in catena", "sole %", "catene di facce per dimensione", "catene di spigoli per dimensione"])


def match_faces(ours, original, tol_rel):
    """[(row of ours, row of the original)] paired by place: the centroids within `tol_rel` of the size of the part (the box of the centroids) and areas within 1%,
    one to one (the nearest wins); the faces that have no twin (a facet of ours where the original has one curved face) stay out."""
    pts = [r[5:8] for r in ours + original]
    size = max([max(p[i] for p in pts) - min(p[i] for p in pts) for i in range(3)] or [0.0]) or 1.0
    tol = tol_rel * size
    grid = collections.defaultdict(list)
    for j, r in enumerate(original):
        grid[tuple(int(math.floor(c / tol)) for c in r[5:8])].append(j)

    def near(r):
        cell = tuple(int(math.floor(c / tol)) for c in r[5:8])
        best = None
        for dx in (-1, 0, 1):
            for dy in (-1, 0, 1):
                for dz in (-1, 0, 1):
                    for j in grid.get((cell[0] + dx, cell[1] + dy, cell[2] + dz), ()):
                        o = original[j]
                        d = math.dist(r[5:8], o[5:8])
                        if d <= tol and abs(r[4] - o[4]) <= 0.01 * max(r[4], o[4]) + 1e-6 and (best is None or d < best[0]):
                            best = (d, j)
        return best

    pairs, taken = [], {}
    for i, r in enumerate(ours):
        b = near(r)
        if b is not None and (b[1] not in taken or taken[b[1]][0] > b[0]):
            taken[b[1]] = (b[0], i)
    return [(ours[i], original[j]) for j, (_, i) in sorted(taken.items())]


def face_pairs(found, tol):
    out = ["   faccia per faccia (nostra e originale accoppiate per posizione, tolleranza %g della dimensione del pezzo):" % tol]
    pairs_total = collections.Counter()
    for part, variant, m in found:
        if variant == "original":
            continue
        twin = next((o for p, v, o in found if p == part and v == "original"), None)
        a, b = data(m, "chains"), data(twin, "chains") if twin else None
        if not a or not b:
            continue
        pairs = match_faces(a["rows"], b["rows"], tol)
        c = collections.Counter()
        for r, o in pairs:
            curved = o[3] != "piano"
            c["paired"] += 1
            c["same type"] += r[3] == o[3]
            c["curved pairs"] += curved
            c["curved: ours alone, original in a chain"] += curved and r[1] == 1 and o[1] > 1
            c["curved: ours in a chain, original alone"] += curved and r[1] > 1 and o[1] == 1
            c["curved: same chain size"] += curved and r[1] == o[1]
        c["ours faces"], c["original faces"] = len(a["rows"]), len(b["rows"])
        pairs_total.update(c)
        out.append("   %s %s: %s" % (part, variant, ", ".join("%s %d" % kv for kv in c.items())))
    out.append("   totale: " + (", ".join("%s %d" % kv for kv in pairs_total.items()) or "(nessuna coppia con le catene)"))
    return "\n".join(out)


def physical(found):
    rows = []
    for part, variant, m in found:
        p = data(m, "physical")
        if not p:
            continue
        twin = next((o for q, v, o in found if q == part and v == "original"), None)
        t = data(twin, "physical") if twin and variant != "original" else None
        b = p["bodies"][0] if p["bodies"] else {}
        rel = lambda k: "-" if not (t and t["bodies"] and t["bodies"][0].get(k)) else "%+.3f%%" % (100.0 * (b.get(k, 0) - t["bodies"][0][k]) / t["bodies"][0][k])
        defects = [x for x in ("bodies>1" if len(p["bodies"]) > 1 else "", "not solid" if not b.get("solid", True) else "", "open shell" if b.get("shells") != b.get("closed_shells") else "", "lumps>1" if (b.get("lumps") or 1) > 1 else "") if x]
        rows.append([part, variant, len(p["bodies"]), "%.3f" % b.get("volume_mm3", 0), rel("volume_mm3"), "%.3f" % b.get("area_mm2", 0), rel("area_mm2"), ",".join(defects) or "-"])
    return "4. PROPRIETA' FISICHE (corpo principale; scarto rispetto all'originale)\n" + (table(rows, ["parte", "variante", "corpi", "volume mm3", "vs orig", "area mm2", "vs orig", "difetti"]) if rows else "(nessun dato)")


def fidelity(found):
    rows = []
    for part, variant, m in found:
        b, h, i = data(m, "booleans"), data(m, "hausdorff"), data(m, "interference")
        if not (b or h or i):
            continue
        f = lambda x: "-" if x is None else "%.4g" % x
        rows.append([part, variant, f(b and b.get("mean_out_mm")), f(b and b.get("mean_in_mm")), f(b and b.get("intersection_mm3")), f(i and i.get("volume_mm3")), "/".join(f(h and h.get("ours_to_original", {}).get(q)) for q in ("p50", "p95", "max")), "/".join(f(h and h.get("original_to_ours", {}).get(q)) for q in ("p50", "p95", "max")), f(h and h.get("min_mm")), "-" if not b else b.get("frame_ok")])
    return "5. FEDELTA misurata dal nucleo di Fusion (mm; p50/p95/max)\n" + (table(rows, ["parte", "variante", "fuori medio", "dentro medio", "intersezione mm3", "interferenza mm3", "nostro->orig", "orig->nostro", "dist min", "stesso riferimento"]) if rows else "(nessuna coppia)")


def operations(found, variants):
    cells = collections.defaultdict(lambda: collections.Counter())
    seconds = collections.Counter()
    for part, variant, m in found:
        for k, c in m.get("survey", {}).items():
            cells[k][variant, c.get("status")] += 1
            seconds[k] += c.get("seconds") or 0
        s = m.get("sample", {})
        for rec in s.get("edges", []) + s.get("faces", []) + s.get("bodies", []):
            for oid, t in rec.get("tests", {}).items():
                cells[oid][variant, L.status_of(t)] += 1
                seconds[oid] += t.get("seconds") or 0
    rows = []
    for k, c in cells.items():
        row = [k]
        for v in variants:
            ok, tried = c[v, "ok"], sum(n for (vv, st), n in c.items() if vv == v and st not in ("skipped",))
            row.append("%d/%d" % (ok, tried) if tried else "-")
        rows.append(row + ["%.0f" % seconds[k]])
    trips = [(p, v, data(m, "roundtrip")) for p, v, m in found if data(m, "roundtrip")]
    changed = sum(1 for p, v, r in trips if r["faces"][0] != r["faces"][1] or r["edges"][0] != r["edges"][1])
    worst = max([r["volume_rel"] or 0.0 for p, v, r in trips] or [0.0])
    head = "6. ANDATA E RITORNO STEP: %d file, %d cambiano il numero di facce o di spigoli, scarto di volume massimo %.3g\n   PROVE E CONTROLLI riusciti/provati per variante, e secondi totali\n" % (len(trips), changed, worst)
    return head + (table(rows, ["controllo"] + variants + ["secondi"]) if rows else "(nessuna prova)")


def main(argv=None):
    ap = argparse.ArgumentParser(description="the survey and the battery of the Fusion probe, ours against the original and the B-spline variant")
    ap.add_argument("reports", nargs="+", help="fusion_report.json (more than one: their models are put together)")
    ap.add_argument("--faces", action="store_true", help="also pair the faces of ours and of the original by place and compare their chains")
    ap.add_argument("--tol", type=float, default=1e-3, help="with --faces: the distance of two centroids that make a pair, as a fraction of the size of the part (default 1e-3)")
    a = ap.parse_args(argv)
    try:
        reports, found = load(a.reports)
    except (OSError, ValueError, KeyError) as ex:
        print("cannot read a report: %s" % ex, file=sys.stderr)
        return 2
    variants = sorted({v for _, v, _ in found}, key=lambda v: (v != "ours", v != "original", v))
    parts = sorted({p for p, _, _ in found})
    out = ["%d reports, %d parts, %d models, variants: %s" % (len(reports), len(parts), len(found), ", ".join(variants) or "-"), matrix(reports), face_types(found, variants), chains(found, variants)]
    if a.faces:
        out.append(face_pairs(found, a.tol))
    out += [physical(found), fidelity(found), operations(found, variants)]
    print("\n\n".join(out))
    return 0


if __name__ == "__main__":
    sys.exit(main())
