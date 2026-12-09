#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Builds the kit 9 for the Fusion probe 1.4 (the complete test: D1 B-spline blends, D2 faces after units/cones/walls, D3 chains, D4 fidelity, D5 battery).
Called by build_final.sh (venv python); nothing is deleted: every output goes to a new folder.

  build_kit9.py build OUTDIR BIN_DEFAULT BIN_NURBS BIN_BLENDS [--only PART,PART] [--seed N]    the kit (needs the conversions of convert9.sh)
  build_kit9.py rows SIDE STEP ORIGINAL OUT_JSON CENSUS      (one job of `build`, run under `validate`) faces, edges and B-spline faces of one file
  build_kit9.py targets PLAN.json                            (one job of `build`) the target files of one part

PLACES: a face or an edge of the part, with an id (`@F12`, `@E7`) that is in the `why` of EVERY file's target at that place (the report keeps the `why`), so
that the analysis pairs ours / nurbs / blends / original by the id. Faces: the census strata of ours (kit 7), plus B-spline faces of each variant (the patches of
`--nurbs`, the tubes of `--blends`); each other file gets the face that is at the same point. Edges: the strata of the kit 8 drawn on ours; the original gets its
edge at the place (`orig`), a variant the edge it has there if any."""
import argparse
import collections
import hashlib
import json
import math
import os
import random
import re
import shutil
import subprocess
import sys

# The layout of the build server (the meshes, the CAD originals, the programs, the job wrappers); KIT9_ROOT and KIT9_WORK (the cache and the outputs) move it.
R = os.environ.get("KIT9_ROOT", "/tmp/solidify-work")
K9 = os.environ.get("KIT9_WORK", R + "/scratch/kit9")
HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPTS = os.path.dirname(HERE)
PY, VALIDATE = sys.executable, R + "/bin/validate"  # every step is a one-core `validate` job
sys.path.insert(0, SCRIPTS)
import fusion_classes as fcl  # noqa: E402
import kit_targets as kt  # noqa: E402

WORK, TRUTH = R + "/scratch/truth/work", R + "/models/truth/files"
PARTS_E = (  # the 29 parts of the kit 8 (28 of the census of the round 7 and part-14), `PART__ours` / `PART__original` of its kit
    "part-08",
    "part-09",
    "part-01",
    "part-46",
    "part-03",
    "part-04",
    "part-45",
    "part-05",
    "part-07",
    "part-21",
    "part-35",
    "part-36",
    "part-29",
    "part-42",
    "part-41",
    "part-20",
    "part-33",
    "part-27",
    "part-44",
    "part-28",
    "part-16",
    "part-14",
    "part-19",
    "part-22",
    "part-25",
    "part-39",
    "part-40",
    "part-17",
    "part-34",
)
FIRST = ("part-27", "part-33", "part-35")  # a-: the defects of the round 8 and a part with a tube
RISKY = ("part-45", "part-22", "part-38", "part-43")  # y-: fillets of 1 mm on chains of chords block Fusion (rounds 7 and 8), and 12 of the 14 blocks of the report 17 were in the last three (files of 7 and 15 times the faces of the CAD): last but the bed, so that a block stops only the end of a run
BED = re.compile(r"(^|-)(bed|plate)s?(-|$)")  # the print beds (`part-10`, `part-07`: the maintainer's order of 3/12) and any other part named bed or plate: heavy and of no interest
# the variants `--nurbs` and `--blends` (they do not improve the chains: round 11) are in the kit for these parts only. From the kit 17: the four parts of at most 3,000 faces under `--nurbs` where the
# program of 7/12 (the retry of `corners`) removes most loose pieces under free faces (pieces under the free faces, before -> after: 1,537 -> 704, 1,726 -> 1,398, 470 -> 228, 453 -> 271); two of them are not
# in `PARTS_E` and enter through their variant, and one is of more than `MAX_EDGES` faces in ours: it has no census, its places are the B-spline faces of its variant (`bs-nurbs`)
# and `part-23`, the part of the kit 16 whose `--nurbs` changes most with the retry (414 -> 300 faces; the other three by at most 16) and that Fusion measured in the report 16: the like-for-like of the retry
VARIANT_PARTS = ("part-38", "part-43", "part-01", "part-46", "part-23")
# the kits whose `c-chain` places stay places whatever ours has made of them (a chain that the program writes as one edge is the success to see, not a place to lose)
EARLIER_KITS = (R + "/scratch/kit9/final-final/kit", R + "/scratch/kit9/final-big1/kit")
FINE = ("part-21-fine",)  # f-: the fine mesh of a part where the tubes take 63% of the faces (3,345 faces, 1,238 with `--blends`)
BATTERY_PARTS = ("part-27", "part-33", "part-45", "part-35", "part-29",
                 "part-14", "part-28", "part-18")
MAX_FACES_OURS, MAX_CENSUS, MAX_EDGES = 20000, 3500, 5000  # a part of more faces than the first is left out (the part-30: 35,557 faces and one tube)
# THE DRAWS ARE PER PART (the seed of a part is a hash of the part and the seed): a part whose files do not change gets the same targets in every run, whatever the others do. A defect part (`FIRST`) gets FIRST_FACTOR times the quotas.
EDGE_QUOTA = {"c-chain": 15, "d-spline": 6, "e-blend": 5, "f-other": 5, "a-line": 3, "b-arc": 3}  # edges of each stratum for a part (the chains and the splines are the questions of the round 8)
BIG = os.environ.get("KIT9_BIG") == "1"  # the big kit (1/12): EVERY c-chain place of a part (the question of the week), more of the other strata, no cap per file
if BIG:
    EDGE_QUOTA = {"c-chain": 100000, "d-spline": 12, "e-blend": 10, "f-other": 8, "a-line": 6, "b-arc": 6}
# the fillet of 1 mm on these two edges of part-22 blocked Fusion in the rounds 9, 10a and 10 every time (110 to 160 s and a restart by hand each): left out of the big kit
HANG_EDGES = {"part-22": ((22.656945911576084, 8.852751432213536, 6.008125856088958), (15.32518152586545, 3.270929940437791, 7.146249516042339))}
# The 14 blocks of Fusion of the report 17 (every one closed by hand: a block stops a run until somebody is there): 10 were on B-spline places of the `--nurbs` variants (and on the faces of ours at the same points), which a kit
# without that variant has no more; the other four are left out of every file of their part by the point of the CAD (edges: the middle of the edge of the original; faces: the face of ours at the point and every face
# within HANG_NEAR_MM of it): a chamfer of 0.2 mm on a straight edge of part-21, the same on the chain of 45 chords of part-22, a pull of 1 mm on the plane of 990 mm2 of part-43 (a joint of 0.8 degrees)
# and on a plane of 4.6 mm2 of the fine mesh of part-21 (a joint of 0.4 degrees)
HANG_CAD_EDGES = {"part-21": ((-3.117436, 13.7, -0.4),), "part-22": ((21.382185, 8.864612, 8.971002),)}
HANG_FACES = {"part-43": ((0.00045, -0.011187, 12.0),), "part-21-fine": ((-12.555329, 1.7, -0.65),)}
HANG_NEAR_MM = 1.5
# The two slots of variants of a kit: `__nurbs` (`--nurbs`) and `__blends` (`--blends`) of the parts of `VARIANT_PARTS`, or, with `KIT9_SIDE2` / `KIT9_SIDE3` (and `KIT9_FLAG2` / `KIT9_FLAG3` in convert9.sh, empty for the
# normal mode), ANOTHER PROGRAM to compare with ours under the label that the env gives (`__v3x`): its default conversion, where it differs from ours. `KIT9_NO_SIDE2=1`, `KIT9_NO_SIDE3=1` (`KIT9_NO_BLENDS=1`) leave
# a slot out; `KIT9_VARIANTS_ON_ALL=1` gives the variants to every part, not only to `VARIANT_PARTS`; `KIT9_NEW_PARTS=1` adds the parts of the corpus that no kit had (`n-`, run after the others).
SIDE2, SIDE3 = os.environ.get("KIT9_SIDE2", "nurbs"), os.environ.get("KIT9_SIDE3", "blends")
OFF = {SIDE2: os.environ.get("KIT9_NO_SIDE2") == "1", SIDE3: os.environ.get("KIT9_NO_SIDE3") == "1" or os.environ.get("KIT9_NO_BLENDS") == "1"}
VARIANTS_ON_ALL, NEW_PARTS = os.environ.get("KIT9_VARIANTS_ON_ALL") == "1", os.environ.get("KIT9_NEW_PARTS") == "1"
CENSUS = {"xs": 2, "s_blend": 3, "s_plain": 1, "curved": 1, "f": 4, "per_file": 40}  # faces for a part: every Xb, these of the other strata of `census --strata` (kit 7)
FIRST_FACTOR, EDGE_PER_FILE, BS_PER_FILE, BS_MIN_AREA = 3, 100000 if BIG else 60, 20, 0.5  # the B-spline faces of the variants are strips of 1 to 2 mm2: the probe's 4 mm2 would leave out every tube
FIXED = ("plane", "cylinder", "cone", "torus", "sphere")  # a face of another kind is declared `any`: Fusion may give a B-spline back as something else
SIDES = ("ours", SIDE2, SIDE3, "original")


def body_sha(path):
    """sha1 of a STEP file without its header (the file name and the time are in it)."""
    with open(path, "rb") as f:
        data = f.read()
    return hashlib.sha1(data.split(b"\nDATA;", 1)[-1]).hexdigest()


def bin_sha(path):
    with open(path, "rb") as f:
        return hashlib.sha1(f.read()).hexdigest()[:12]


def clip(text, n=200):
    return text if len(text) <= n else text[: n - 3] + "..."


# ------------------------------------------------------------------------------------------------ rows: one file of a part, cached

def slim_row(r):
    return {"kind": r["kind"], "length": r["length"], "mid": [float(x) for x in r["mid"]]}


def slim(e):
    return {"stratum": e["stratum"], "pieces": e["pieces"], "chain_mm": e["chain_mm"], "sides": e["sides"], "blend": e["blend"], "orig": e["orig"],
            "ours": slim_row(e["ours"]), "original": slim_row(e["original"])}


def rows_job(side, path, original, out, census):
    """Faces (census), edges (twins of the original) and B-spline faces of one file of a part, written to `out`."""
    res = {"side": side, "faces": None, "edges": None, "bs": [], "n_faces": 0, "skips": {}}
    if census == "1":
        res["faces"], res["n_faces"] = kt.classify_file(path, original, 4.0, MAX_CENSUS)
    entries, skips, n = kt.classify_edges(path, original, 2.0, MAX_EDGES)
    res["n_faces"] = res["n_faces"] or n
    if entries is not None:
        res["edges"], res["skips"] = [slim(e) for e in entries], dict(skips)
    step = fcl.Step.read(path)
    for i in range(len(step.faces)):
        if step.kind(i) == "bspline" and step.area(i) >= BS_MIN_AREA:
            p = step.inside(i)
            if p is not None and kt.on(step, i, p):
                res["bs"].append({"index": i, "point": list(p), "area": step.area(i)})
    res["n_faces"] = len(step.faces)
    with open(out, "w", encoding="utf-8") as f:
        json.dump(res, f, default=float)


def cached_rows(side, path, original, census):
    key = hashlib.sha1((body_sha(path) + body_sha(original) + census + "v2").encode()).hexdigest()[:20]
    out = "%s/cache/rows/%s.json" % (K9, key)
    if not os.path.exists(out):
        os.makedirs(os.path.dirname(out), exist_ok=True)
        tmp = out[:-5] + ".tmp.json"
        subprocess.run([VALIDATE, PY, os.path.join(HERE, "build_kit9.py"), "rows", side, path, original, tmp, census], check=True)
        os.replace(tmp, out)
    with open(out, encoding="utf-8") as f:
        return json.load(f)


# ------------------------------------------------------------------------------------------------ targets: the files of one part

def relabel(e, known):
    """The entry `e` of `classify_edges` with the stratum that the ORIGINAL gives: `c-chain` if its edge is at a middle point of `known` (the edges of the original on a tangent chain with a curved face, and the
    `c-chain` places of the earlier kits), whatever ours has made of it; `ours_stratum` is the stratum as ours has it today (the old way: `c-chain` only where ours is a chain of several edges)."""
    chain = e["stratum"] != "c-chain" and any(math.dist(m, e["original"]["mid"]) <= 1e-6 for m in known)
    return dict(e, stratum="c-chain" if chain else e["stratum"], ours_stratum=e["stratum"])


def prior_places(kit, name):
    """({id: middle point of the edge of the original} of the `c-chain` places of the kit for the file `name` (`NAME` without the side), the highest id of ANY place of the file), ({}, 0) if the kit has no such file."""
    path = os.path.join(kit, "targets", name + "__original.json")
    if not os.path.exists(path):
        return {}, 0
    with open(path, encoding="utf-8") as f:
        edges = json.load(f).get("edges", [])
    return {t["places"][0]: t["mid_mm"] for t in edges if t.get("stratum") == "c-chain" and t.get("places")}, max((int(t["places"][0][1:]) for t in edges if t.get("places")), default=0)


def find(step, point):
    """(face, a point inside it) of `step` at `point`, or None: the face must be at the place (`NEAR` of the diagonal) and the point on it by the probe's rule."""
    i, d = step.locate(point)
    if i is None or d > kt.NEAR * step.diagonal:
        return None
    q = step.inside(i)
    return (i, q) if q is not None and kt.on(step, i, q) else None


def mixed(faces):
    """The faces in the order for the probe's battery (the first `battery_targets` faces of a file): the flat ones first, one of each stratum in turn, then the others the same way."""
    out = []
    for group in ([t for t in faces if t["own_kind"] == "plane"], [t for t in faces if t["own_kind"] != "plane"]):
        queues = collections.OrderedDict()
        for t in group:
            queues.setdefault(t["stratum"], []).append(t)
        while any(queues.values()):
            out += [q.pop(0) for q in queues.values() if q]
    return out


def targets_job(plan_path):
    with open(plan_path, encoding="utf-8") as f:
        plan = json.load(f)
    steps = {s: fcl.Step.read(p) for s, p in plan["paths"].items()}
    for side, step in steps.items():
        faces, by_face = [], {}
        for f in plan["faces"]:
            hit = (f["source"][1], f["point"]) if f["source"][0] == side else find(step, f["point"])
            if hit is None:
                continue
            i, q = hit
            if i in by_face:
                by_face[i]["places"].append(f["id"])
                continue
            kind = step.kind(i)
            by_face[i] = {"point_mm": [float(x) for x in q], "kind": kind if kind in FIXED else "any", "area_mm2": step.area(i), "stratum": f["stratum"], "places": [f["id"]],
                          "own_kind": kind, "detail": f["detail"]}
            faces.append(by_face[i])
        faces = mixed(faces)
        for t in faces:
            t["why"] = clip("%s %s: %s" % (t["stratum"], " ".join("@" + p for p in t["places"]), t.pop("detail")))
        edges = []
        for e in plan["edges"]:
            entry = e["entry"] if side in ("ours", "original") else e["variants"].get(side)
            if entry is None:
                continue
            t = kt.edge_targets_of([entry], "original" if side == "original" else "ours")[0]
            t["why"] = clip(t["why"].replace(": ", " @%s: " % e["id"], 1))
            t["places"], t["ours_stratum"] = [e["id"]], e["entry"].get("ours_stratum", e["entry"]["stratum"])
            edges.append(t)
        kt.write("%s/%s__%s.json" % (plan["out"], plan["name"], side), "%s__%s.step" % (plan["name"], side), faces, edges)


# ------------------------------------------------------------------------------------------------ the kit

def part_files(conv, part):
    """{side: path} of the files of a part that the kit has: ours and original always, and for a part of `VARIANT_PARTS` nurbs where its geometry differs from ours, blends where it differs from both."""
    paths = {"ours": "%s/ours/%s.step" % (conv[0], part), "original": "%s/%s.step" % (TRUTH, part[:-5] if part.endswith("-fine") else part)}
    shas = {"ours": body_sha(paths["ours"])}
    for side, d in ((SIDE2, conv[1]), (SIDE3, conv[2])) if VARIANTS_ON_ALL or part in VARIANT_PARTS else ():
        if OFF[side]:
            continue
        p = "%s/%s/%s.step" % (d, side, part)
        s = body_sha(p)
        if s not in shas.values():
            paths[side], shas[side] = p, s
    return paths


def name_of(part):
    return ("a" if part in FIRST else "f" if part in FINE else "y" if part in RISKY else "e" if part in PARTS_E or part in VARIANT_PARTS else "n") + "-" + part


def candidate_parts(conv, only):
    """The 29 parts of the kit 8 (without the beds), the fine mesh and every part of `VARIANT_PARTS` that has a variant file (a slot differs from ours), without the ones of more than `MAX_FACES_OURS` faces; with
    `KIT9_NEW_PARTS=1` every other part of the corpus too (`n-`)."""
    base = [p for p in PARTS_E if not BED.search(p)] + list(FINE)
    tubes = [p for p in sorted(os.listdir(WORK)) if p not in base and not BED.search(p) and (NEW_PARTS or (p in VARIANT_PARTS and len(part_files(conv, p)) > 2))]
    out, left = [], []
    for p in base + tubes:
        n = int(subprocess.run(["grep", "-c", "ADVANCED_FACE", "%s/ours/%s.step" % (conv[0], p)], capture_output=True, text=True).stdout or 0)
        (left if n > MAX_FACES_OURS else out).append(p)
    return [p for p in out if not only or p in only], left


def without_hang_faces(part, v):
    """The census rows of ours of a part without the faces at the places of `HANG_FACES` (blocks of Fusion): the face of ours at the point of the CAD and every face of ours within `HANG_NEAR_MM` of it."""
    pts = HANG_FACES.get(part, ())
    rows = v["rows"]["ours"]["faces"]
    if not pts or not rows:
        return rows
    step = fcl.Step.read(v["paths"]["ours"])
    bad = {step.locate(p)[0] for p in pts}
    return [r for r in rows if r["index"] not in bad and all(math.dist(r["point"], p) > HANG_NEAR_MM for p in pts)]


def part_seed(seed, part, k=0):
    """The seed of the draws of a part: a hash of the part, so that no other part changes it."""
    return int(hashlib.sha1(("%d:%s:%d" % (seed, part, k)).encode()).hexdigest()[:8], 16)


def build(a):
    conv = [os.path.join(K9, "cache/conv", bin_sha(b)) for b in (a.bin_default, a.bin_nurbs, a.bin_blends)]
    parts, left = candidate_parts(conv, set(a.only.split(",")) if a.only else None)
    out = os.path.abspath(a.outdir)
    if os.path.exists(out):
        sys.exit("%s exists: a new folder every time" % out)
    os.makedirs(out + "/kit/targets")
    info = {"parts": {}, "left_out": left}
    rows = {}
    for part in parts:
        paths = part_files(conv, part)
        big = int(subprocess.run(["grep", "-c", "ADVANCED_FACE", paths["ours"]], capture_output=True, text=True).stdout or 0) > MAX_EDGES
        res = {side: cached_rows(side, p, paths["original"], "1" if side == "ours" and not big else "0") for side, p in paths.items() if side != "original"}
        rows[part] = {"paths": paths, "rows": res, "big": big}
        print("rows %-40s %s" % (part, " ".join("%s:%d faces" % (s, r["n_faces"]) for s, r in res.items())), flush=True)
    pseed = lambda part, k=0: part_seed(a.seed, part, k)  # noqa: E731
    drawn, drawn_edges = {}, {}
    for part, v in rows.items():
        f = FIRST_FACTOR if part in FIRST else 1
        faces_of = without_hang_faces(part, v)
        if faces_of:
            c = {k: n * f for k, n in CENSUS.items()}
            drawn.update(kt.draw_strata({part: faces_of}, c["xs"], c["s_blend"], c["s_plain"], c["curved"], c["f"], c["per_file"], pseed(part)))
        if v["rows"]["ours"]["edges"]:
            known = kt.chain_edges(v["paths"]["original"]) + [m for kit in EARLIER_KITS for m in prior_places(kit, name_of(part))[0].values()]
            for r in v["rows"].values():  # the stratum `c-chain` is the original's, in every file of the part (a variant's twin of an edge is the same place)
                if r.get("edges"):
                    r["edges"] = [relabel(e, known) for e in r["edges"]]
            near = lambda p, q, tol: max(abs(a - b) for a, b in zip(p, q)) < tol  # noqa: E731
            edges_of = [e for e in v["rows"]["ours"]["edges"] if not any(near(e["ours"]["mid"], m, 1e-3) for m in HANG_EDGES.get(part, ()))
                        and not any(near(e["original"]["mid"], m, 1e-2) for m in HANG_CAD_EDGES.get(part, ()))]
            drawn_edges.update(kt.draw_edges({part: edges_of}, {k: n * f for k, n in EDGE_QUOTA.items()}, EDGE_PER_FILE, pseed(part)))
    totals = collections.Counter()
    for part, v in sorted(rows.items(), key=lambda kv: name_of(kv[0])):
        name = name_of(part)
        faces, edges = [], []
        for r in drawn.get(part, []):
            faces.append({"id": "F%d" % (len(faces) + 1), "stratum": r["stratum"], "source": ["ours", r["index"]], "point": r["point"], "detail": r["why"]})
        for side in (SIDE2, SIDE3):
            pool = list(v["rows"].get(side, {}).get("bs", []))
            random.Random(pseed(part, 1)).shuffle(pool)
            for r in pool[:BS_PER_FILE]:
                faces.append({"id": "F%d" % (len(faces) + 1), "stratum": "bs-" + side, "source": [side, r["index"]], "point": r["point"], "detail": "faccia B-spline di %s, %.1f mm2" % (side, r["area"])})
        for e in drawn_edges.get(part, []):
            variants = {}
            for side in (SIDE2, SIDE3):
                twin = [x for x in (v["rows"].get(side, {}).get("edges") or []) if x["orig"] == e["orig"]]
                if twin:
                    variants[side] = twin[0]
            edges.append({"id": "E%d" % (len(edges) + 1), "entry": e, "variants": variants})
        if not faces and not edges:  # no place (a part of more than MAX_EDGES faces with no B-spline face): nothing to test, and the survey alone is not worth three big files
            info["left_out"].append(part)
            continue
        plan = {"name": name, "out": out + "/kit/targets", "paths": v["paths"], "faces": faces, "edges": edges}
        plan_path = "%s/plan-%s.json" % (out, name)
        with open(plan_path, "w", encoding="utf-8") as f:
            json.dump(plan, f, default=float)
        subprocess.run([VALIDATE, PY, os.path.join(HERE, "build_kit9.py"), "targets", plan_path], check=True)
        for side, p in v["paths"].items():
            shutil.copyfile(p, "%s/kit/%s__%s.step" % (out, name, side))
        info["parts"][name] = {"sides": sorted(v["paths"]), "faces": len(faces), "edges": len(edges), "big": v["big"], "n_faces": {s: r["n_faces"] for s, r in v["rows"].items()},
                               "strata": dict(collections.Counter([f["stratum"] for f in faces] + [e["entry"]["stratum"] for e in edges]))}
        totals.update(faces=len(faces), edges=len(edges))
        print("targets %-44s faces %3d edges %3d  files %s" % (name, len(faces), len(edges), " ".join(sorted(v["paths"]))), flush=True)
    with open(out + "/info.json", "w", encoding="utf-8") as f:
        json.dump(info, f, indent=1)
    print("places: %d faces, %d edges in %d parts" % (totals["faces"], totals["edges"], len(rows)))


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    b = sub.add_parser("build")
    b.add_argument("outdir")
    b.add_argument("bin_default")
    b.add_argument("bin_nurbs")
    b.add_argument("bin_blends")
    b.add_argument("--only")
    b.add_argument("--seed", type=int, default=9)
    r = sub.add_parser("rows")
    for x in ("side", "step", "original", "out", "census"):
        r.add_argument(x)
    t = sub.add_parser("targets")
    t.add_argument("plan")
    a = ap.parse_args()
    if a.cmd == "build":
        build(a)
    elif a.cmd == "rows":
        rows_job(a.side, a.step, a.original, a.out, a.census)
    else:
        targets_job(a.plan)


if __name__ == "__main__":
    main()
