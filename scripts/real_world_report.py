#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Measure how well Solidify recognises the faces of the mesh models of a database (`models_db.py`: a folder of your own, or a
private git repository, never part of this repository).

For each model this script runs
`solidify info --report` (the same recognition as the export, without writing the STEP file) and,
with `--step`, `solidify convert` as well to learn the size of the STEP file, then prints one
table: faces by kind, the triangles that no surface took, the planar faces that have only two
triangles (the facets of a curved surface, see below), the size of the STEP file, the time and
the memory. It writes the same numbers as JSON (`--json`) and compares them with an earlier run
(`--compare`), so that a change to the recognition or to the writer is judged by numbers.

Why "pairs": a real flat area (a wall, a base) has dozens of triangles. A planar face of exactly
two triangles is almost always one quad facet of a tessellated curved surface (a fillet, a bore,
a free-form wall) that the recognition did not take as a curved surface. Together with the
leftover triangles (faces of a single triangle) the pairs are what is left to recognise:
`bad = pairs + leftover faces`. Lower is better; nothing else about a model should get worse
(the faces count, the largest deviation, the time and the size are in the table too).

Usage (run from the repository, build the release CLI first; Python 3.6 or later, standard
library only):

    python scripts/real_world_report.py --models FOLDER_OR_GIT_URL   # every mesh of the database ($SOLIDIFY_MODELS does as well)
    python scripts/real_world_report.py --step                # also convert, to measure the STEP size
    python scripts/real_world_report.py --json now.json       # keep the numbers
    python scripts/real_world_report.py --compare base.json   # show what changed since base.json
    python scripts/real_world_report.py a.stl b.3mf           # only these files (no database needed)
    python scripts/real_world_report.py --set test            # the half `test` of models.json (default: every model)

The binary is `--bin FILE`, else the environment variable SOLIDIFY, else `target/release/solidify`
(the cargo wrapper of the team uses another target folder: pass `--bin`). A model that cannot be
converted is listed with its reason. The STEP file of `--step` is written to a temporary folder
and removed by the script as soon as its size is known (one file at a time: a large model makes
a file of 150 MB). Models are run one after the other and never in parallel.
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import models_db  # noqa: E402

KINDS = ("plane", "cylinder", "cone", "torus", "sphere", "free-form", "leftover")
TIMEOUT = 900  # seconds, per run


def repo_root():
    here = os.path.dirname(os.path.abspath(__file__))
    return os.path.dirname(here)


def find_models(args):
    """The (name, path) of the models to measure: the files given, else the meshes of the database (exit 2 when there is none)."""
    if args.models_files:
        return [(os.path.basename(p), os.path.abspath(p)) for p in args.models_files]
    _, entries = models_db.load(args.models, args.refresh)
    return [(e.id, str(e.path)) for e in models_db.select(entries, kind="mesh", set_=args.set)]


def run(cmd, workdir):
    """Run cmd with its output in files (no pipe to fill up); return (status, seconds, max_rss_mb,
    text) with the text of stdout and stderr."""
    out_path = os.path.join(workdir, "stdout.txt")
    err_path = os.path.join(workdir, "stderr.txt")
    start = time.time()
    with open(out_path, "wb") as out, open(err_path, "wb") as err:
        proc = subprocess.Popen(cmd, stdout=out, stderr=err)
        deadline = start + TIMEOUT
        status = None
        usage = None
        while True:
            pid, st, ru = os.wait4(proc.pid, os.WNOHANG)
            if pid:
                status = st
                usage = ru
                break
            if time.time() > deadline:
                proc.kill()
                _, st, ru = os.wait4(proc.pid, 0)
                status, usage = -1, ru
                break
            time.sleep(0.02)
    seconds = time.time() - start
    # The module-level Popen object would reap the child again: tell it that it is done.
    proc.returncode = 0
    with open(out_path, "rb") as f:
        text = f.read().decode("utf-8", "replace")
    with open(err_path, "rb") as f:
        text += f.read().decode("utf-8", "replace")
    code = -1 if status == -1 else (os.WEXITSTATUS(status) if os.WIFEXITED(status) else 128)
    return code, seconds, usage.ru_maxrss / 1024.0, text


def refusal_reason(text):
    lines = [l.rstrip() for l in text.splitlines()]
    for i, line in enumerate(lines):
        if line.startswith("error:"):
            reason = [line[len("error:"):].strip()]
            for follow in lines[i + 1:]:
                if follow.startswith("  - "):
                    reason.append(follow[4:].strip())
                else:
                    break
            return " ".join(reason)[:300]
    return (lines[-1] if lines else "no output")[:300]


def measure(binary, name, model, step):
    entry = {"model": name, "bytes": os.path.getsize(model)}
    work = tempfile.mkdtemp(prefix="solidify-rwr-")
    try:
        report = os.path.join(work, "report.json")
        code, secs, rss, text = run([binary, "info", model, "--report", report], work)
        entry["seconds"] = round(secs, 2)
        entry["rss_mb"] = round(rss, 1)
        if code != 0 or not os.path.exists(report):
            entry["status"] = "refused"
            entry["reason"] = refusal_reason(text)
            return entry
        with open(report, "r") as f:
            data = json.load(f)
        faces = data["faces"]
        totals = data["totals"]
        kinds = totals["kinds"]
        entry["status"] = "ok"
        entry["triangles"] = data["model"]["triangles"]
        entry["faces"] = totals["faces"]
        for kind in KINDS:
            entry[kind] = kinds[kind]["faces"]
        entry["leftover_triangles"] = kinds["leftover"]["triangles"]
        entry["patches"] = totals.get("patches", 0)
        entry["pairs"] = sum(1 for face in faces if face["kind"] == "plane" and face["triangles"] == 2)
        entry["bad"] = entry["pairs"] + entry["leftover"]
        covered = sum(face["triangles"] for face in faces
                      if face["kind"] not in ("leftover",) and not (face["kind"] == "plane" and face["triangles"] <= 2))
        entry["recognised_share"] = round(100.0 * covered / max(1, entry["triangles"]), 1)
        entry["deviation_max"] = data["deviation"]["max"]
        entry["deviation_p99"] = data["deviation"]["p99"]
        if step:
            target = os.path.join(work, "result.step")
            code, secs, rss, text = run([binary, "convert", model, "-o", target, "--overwrite"], work)
            entry["convert_seconds"] = round(secs, 2)
            entry["convert_rss_mb"] = round(rss, 1)
            if code == 0 and os.path.exists(target):
                entry["step_bytes"] = os.path.getsize(target)
                os.remove(target)
            else:
                entry["step_error"] = refusal_reason(text)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    return entry


def mb(n):
    return "%.1f" % (n / 1048576.0)


def table(rows, base):
    head = ["model", "tri", "faces", "plane", "cyl", "cone", "torus", "sph", "free", "left", "pairs", "bad", "recog%",
            "STEP MB", "s", "RSS MB"]
    lines = []
    for r in rows:
        if r["status"] != "ok":
            lines.append([r["model"], "REFUSED: " + r.get("reason", "")] + [""] * (len(head) - 2))
            continue
        b = base.get(r["model"]) if base else None

        def num(key, lower_is_better=True):
            text = str(r[key])
            if b and b.get("status") == "ok" and key in b and b[key] != r[key]:
                delta = r[key] - b[key]
                text += " (%+d)" % delta
            return text

        step = mb(r["step_bytes"]) if "step_bytes" in r else "-"
        if b and "step_bytes" in r and "step_bytes" in b and b["step_bytes"] != r["step_bytes"]:
            step += " (%+.1f)" % ((r["step_bytes"] - b["step_bytes"]) / 1048576.0)
        lines.append([r["model"], str(r["triangles"]), num("faces"), num("plane"), num("cylinder"), num("cone"),
                      num("torus"), num("sphere"), num("free-form"), num("leftover"), num("pairs"), num("bad"),
                      "%.1f" % r["recognised_share"], step, "%.1f" % r["seconds"], "%.0f" % r["rss_mb"]])
    shown = [l for l in lines if not (len(l) > 1 and l[1].startswith("REFUSED"))]
    widths = [max(len(head[i]), max([len(l[i]) for l in shown] or [0])) for i in range(len(head))]
    out = ["  ".join(head[i].ljust(widths[i]) if i == 0 else head[i].rjust(widths[i]) for i in range(len(head)))]
    for l in lines:
        if len(l) > 1 and l[1].startswith("REFUSED"):
            out.append(l[0].ljust(widths[0]) + "  " + l[1])
        else:
            out.append("  ".join(l[i].ljust(widths[i]) if i == 0 else l[i].rjust(widths[i]) for i in range(len(head))))
    return "\n".join(out)


def main():
    parser = argparse.ArgumentParser(description="Measure the recognition of faces on the mesh models of a database.")
    parser.add_argument("models_files", nargs="*", metavar="FILE", help="files to measure (default: the meshes of the database)")
    models_db.add_arguments(parser)
    parser.add_argument("--set", choices=("dev", "test"), help="only the models of this half of models.json (default: all)")
    parser.add_argument("--bin", help="the solidify binary (default: $SOLIDIFY or target/release/solidify)")
    parser.add_argument("--step", action="store_true", help="also convert, to measure the size of the STEP file")
    parser.add_argument("--json", metavar="FILE", help="write the numbers as JSON")
    parser.add_argument("--compare", metavar="FILE", help="show the change since an earlier --json file")
    args = parser.parse_args()

    binary = args.bin or os.environ.get("SOLIDIFY") or os.path.join(repo_root(), "target", "release", "solidify")
    if not os.path.isfile(binary):
        sys.exit("no solidify binary at %s: build it (cargo build --release -p solidify-cli) or pass --bin" % binary)
    models = find_models(args)
    base = {}
    if args.compare:
        with open(args.compare, "r") as f:
            base = {r["model"]: r for r in json.load(f)["models"]}

    rows = []
    for name, model in models:
        if not os.path.isfile(model):
            sys.exit("not a file: %s" % model)
        rows.append(measure(binary, name, model, args.step))
        sys.stderr.write("  measured %s\n" % rows[-1]["model"])
        sys.stderr.flush()

    print(table(rows, base))
    ok = [r for r in rows if r["status"] == "ok"]
    print()
    print("total over %d models: %d faces, %d bad (pairs + leftover faces), %d refused%s" % (
        len(ok), sum(r["faces"] for r in ok), sum(r["bad"] for r in ok), len(rows) - len(ok),
        "" if not args.step else ", STEP %.1f MB" % (sum(r.get("step_bytes", 0) for r in ok) / 1048576.0)))
    print("pairs = planar faces of exactly two triangles (facets of curved surfaces not recognised); "
          "left = faces of a single triangle; bad = pairs + left; recog% = triangles in real faces")
    if args.json:
        with open(args.json, "w") as f:
            json.dump({"binary": binary, "models": rows}, f, indent=1)
            f.write("\n")


if __name__ == "__main__":
    main()
