#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Does the same part give the same result wherever it sits, however it is turned and in whatever unit?

Solidify must work for any model, not for the ones it was tuned on. This script takes the same part in several rigid
variants and converts each with `solidify convert` (the default mode, one conversion at a time):

  orig     the file as it is (an STL; a 3MF goes through the STL of its mesh, like all the variants)
  bin      only for an STL written as text: the same numbers as a binary f32 file (the variants below are all binary f32)
  rot1     turned by 23, 41, 67 degrees about the centre of its box, rot2: by -110, 17, 205 (written as f32, as an exporter does)
  rotq     only for a file whose numbers lie on a lattice (`precision.rs::lattice_step`): rot1 rounded to the same step
  x0.1     the coordinates times 0.1, x10: times 10, x25.4: times 25.4 (a change of unit; the unit stays mm)
  x10q     only for a file on a lattice (also x0.1q, x25.4q): the product rounded to the scaled step, as a re-export would
  shift    moved ten diagonals away from the origin (a known gap: a group of its own, POSITION lines and a count, never an anomaly)

A part that is recognised as it is must give the same faces in every variant (the sizes in the same units as the
original once divided by the scale). Per variant: the faces and the STEP bytes, the largest deviation and the uncertainty
that the STEP declares (both divided by the scale, so that a defect shows as a ratio away from 1), the verdict of
OpenCASCADE (`verify_step.py`, with the number of solids that the converter says it wrote) and their ratios to the original.
A variant whose faces are outside `--band` (0.9 to 1.1 by default) of the original's is an ANOMALY; the exit status is 1
when there is one. With several `--bin NAME=PATH` (an old and a new binary) every binary is measured and `WORSE` lines say
what a later one makes worse than the first (faces, bytes, deviation, uncertainty, a new check of OpenCASCADE failing).

Usage (numpy, and the interpreter with `cadquery-ocp` for the verdict, see `doc/building.md`; on a shared machine put the
team's `heavy` wrapper in front, the conversions of big models are slow). Files are made in the temporary folder
(`TMPDIR`) and removed as soon as a variant is measured:

    venv/bin/python scripts/check_invariance.py model.stl ...                      # target/release/solidify
    venv/bin/python scripts/check_invariance.py --bin old=A --bin new=B model.stl   # two binaries side by side
    venv/bin/python scripts/check_invariance.py --only orig,x10 --no-verify --out now.json model.stl

`--only` takes variant names, `--flags "--nurbs"` more options for the converter, `--timeout` seconds per conversion
and per verdict (900). `--out FILE` writes the rows as JSON (`"format": "solidify-invariance"`).
"""
import argparse
import json
import os
import re
import struct
import subprocess
import sys
import tempfile
import zipfile

os.environ.setdefault("OPENBLAS_NUM_THREADS", "1")  # a shared machine: one thread for the matrix products
os.environ.setdefault("OMP_NUM_THREADS", "1")
try:
    import numpy as np
except ImportError:  # `ratios`, `anomaly` and `worse` stay importable (scripts/test_check_invariance.py)
    np = None

HERE = os.path.dirname(os.path.abspath(__file__))
STL = np and np.dtype([("n", "<f4", 3), ("v", "<f4", (3, 3)), ("a", "<u2")])
ROTATIONS = {"rot1": (23, 41, 67), "rot2": (-110, 17, 205)}  # degrees about X, Y, Z; none is a multiple of 90
SCALES = {"x0.1": 0.1, "x10": 10.0, "x25.4": 25.4}
SHIFT = (6.0, -4.5, 3.0)  # direction of the move away from the origin, in diagonals of the part (ten of them)
# precision.rs::lattice_step: the steps tried (coarsest first), how much coarser than the f32 spacing, how much
# finer than the diagonal, and the share of numbers allowed off the lattice
LATTICE_STEPS = (1e-1, 5e-2, 2e-2, 1e-2, 5e-3, 2e-3, 1e-3, 5e-4, 2e-4, 1e-4, 5e-5, 2e-5, 1e-5)
LATTICE_COARSER, LATTICE_FINER_THAN, LATTICE_MISSES = 8.0, 1e-4, 1e-3
WROTE = re.compile(r"^Wrote .*?: (\d+) solid\(s\)(?: and (\d+) void\(s\))?, (\d+) faces(?: \((.*?)\))?, \d+ edges", re.M)
DEVIATION = re.compile(r"^Deviation: (\S+) mm at most", re.M)
UNCERTAINTY = re.compile(rb"UNCERTAINTY_MEASURE_WITH_UNIT\(LENGTH_MEASURE\(([^)]*)\)")


def read_mesh(path):
    """The triangles of an STL (binary or ASCII) or of a 3MF (one object, moved by its transforms), as float64 (n, 3, 3)."""
    if path.lower().endswith(".3mf"):
        text = zipfile.ZipFile(path).read("3D/3dmodel.model").decode()
        vertices = np.array(re.findall(r'<vertex x="([^"]+)" y="([^"]+)" z="([^"]+)"', text), dtype=np.float64)
        triangles = np.array(re.findall(r'<triangle v1="(\d+)" v2="(\d+)" v3="(\d+)"', text), dtype=np.int64)
        for transform in re.findall(r'<(?:component|item)[^>]*transform="([^"]+)"', text):  # shortcut: translations only
            vertices += np.array(transform.split()[9:12], dtype=np.float64)
        return vertices[triangles]
    with open(path, "rb") as f:
        data = f.read()
    if len(data) >= 84 and 84 + 50 * struct.unpack("<I", data[80:84])[0] == len(data):
        return np.frombuffer(data, dtype=STL, count=(len(data) - 84) // 50, offset=84)["v"].astype(np.float64)
    words = re.findall(r"vertex\s+(\S+)\s+(\S+)\s+(\S+)", data.decode("latin-1"))
    return np.array(words, dtype=np.float64).reshape(-1, 3, 3)


def is_text(path):
    """True for an STL written as text (its digits are what the converter reads; every variant is a binary f32 file)."""
    with open(path, "rb") as f:
        data = f.read()
    return path.lower().endswith(".stl") and not (len(data) >= 84 and 84 + 50 * struct.unpack("<I", data[80:84])[0] == len(data))


def write_stl(path, triangles):
    """A binary STL (f32) with the normals computed."""
    out = np.zeros(len(triangles), dtype=STL)
    normal = np.cross(triangles[:, 1] - triangles[:, 0], triangles[:, 2] - triangles[:, 0])
    length = np.linalg.norm(normal, axis=1, keepdims=True)
    out["n"], out["v"] = (normal / np.where(length == 0, 1, length)).astype(np.float32), triangles.astype(np.float32)
    with open(path, "wb") as f:
        f.write(b"check_invariance".ljust(80, b" ") + struct.pack("<I", len(triangles)) + out.tobytes())


def rotation(degrees):
    """The matrix of a turn by `degrees` about X, then Y, then Z."""
    a, b, c = np.radians(degrees)
    rx = np.array([[1, 0, 0], [0, np.cos(a), -np.sin(a)], [0, np.sin(a), np.cos(a)]])
    ry = np.array([[np.cos(b), 0, np.sin(b)], [0, 1, 0], [-np.sin(b), 0, np.cos(b)]])
    rz = np.array([[np.cos(c), -np.sin(c), 0], [np.sin(c), np.cos(c), 0], [0, 0, 1]])
    return rz @ ry @ rx


def diagonal(triangles):
    flat = triangles.reshape(-1, 3)
    return float(np.linalg.norm(flat.max(0) - flat.min(0)))


def lattice(triangles):
    """The step the coordinates were rounded to, or 0.0 (the idea of `precision.rs::lattice_step`, on the f32 numbers)."""
    c = triangles.reshape(-1).astype(np.float32)
    coarsest = float(np.spacing(np.float32(np.abs(c).max()))) if len(c) else 0.0
    for step in LATTICE_STEPS:
        if step < LATTICE_COARSER * coarsest:
            break
        on = (np.round(c.astype(np.float64) / step) * step).astype(np.float32) == c
        if 1 - on.mean() <= LATTICE_MISSES:
            return 0.0 if step > LATTICE_FINER_THAN * diagonal(triangles) else step
    return 0.0


def variants(triangles, step, text=False):
    """(name, triangles, scale, position) of every variant, the original first; `step` is the lattice of the original and
    `text` says that the original is a text file (`bin`: the same numbers as a binary f32 file)."""
    flat = triangles.reshape(-1, 3)
    centre = (flat.min(0) + flat.max(0)) / 2
    turned = {name: (triangles - centre) @ rotation(angles).T + centre for name, angles in ROTATIONS.items()}
    found = [("orig", triangles, 1.0, False)] + [("bin", triangles, 1.0, False)] * text + [(name, t, 1.0, False) for name, t in turned.items()]
    if step:  # what an exporter writes: the turned part rounded to the step it used
        found.append(("rotq", np.round(turned["rot1"] / step) * step, 1.0, False))
    found += [(name, triangles * s, s, False) for name, s in SCALES.items()]
    if step:  # the part exported again in the other unit: rounded to the scaled step (a product in f32 is off the scaled lattice)
        found += [(name + "q", np.round(triangles * s / (step * s)) * (step * s), s, False) for name, s in SCALES.items()]
    move = np.array(SHIFT) / np.linalg.norm(SHIFT) * 10 * diagonal(triangles)
    return found + [("shift", triangles + move, 1.0, True)]


def execute(cmd, timeout):
    """(exit code or None when it timed out, the output of the command)."""
    try:
        p = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, universal_newlines=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        return None, "timed out after %d s" % timeout
    return p.returncode, p.stdout


def measure(a, binary, stl, work):
    """The numbers of one conversion of `stl` by `binary` (the STEP is made in `work`)."""
    step = os.path.join(work, "o.step")
    code, text = execute([binary, "convert", stl, "-o", step, "--overwrite"] + a.flags, a.timeout)
    wrote, deviation = WROTE.search(text), DEVIATION.search(text)
    if code != 0 or not wrote or not os.path.exists(step):
        return {"status": "refused", "reason": next((l for l in text.splitlines() if l.startswith("error:")), (text.strip().splitlines() or ["no output"])[-1])[:200]}
    with open(step, "rb") as f:
        found = UNCERTAINTY.search(f.read(4096))  # the context entities are at the head of the DATA section
    row = {"status": "ok", "solids": int(wrote.group(1)), "voids": int(wrote.group(2) or 0), "faces": int(wrote.group(3)),
           "kinds": wrote.group(4), "step_bytes": os.path.getsize(step),
           "dev_max": float(deviation.group(1)) if deviation else None, "uncertainty": float(found.group(1)) if found else None}
    if not a.no_verify:
        code, text = execute([a.python, a.verify, stl, step, "--solids", str(row["solids"]), "--voids", str(row["voids"])], a.timeout)
        row["occ_ok"], row["occ_failed"] = code == 0, re.findall(r"\[FAIL\] ([^:]+):", text) or ([] if code == 0 else ["not valid"])
    return row


def ratios(rows):
    """Adds to every row its ratios to the original of the same model and binary (deviation and uncertainty per unit of scale)."""
    base = {(r["model"], r["bin"]): r for r in rows if r["variant"] == "orig"}
    for r in rows:
        o = base.get((r["model"], r["bin"]))
        for key in ("faces", "step_bytes", "dev_max", "uncertainty"):
            scale = r["scale"] if key in ("dev_max", "uncertainty") else 1.0
            ok = r["status"] == "ok" and o and o["status"] == "ok" and o[key] and r[key] is not None
            r[key + "_ratio"] = r[key] / scale / o[key] if ok else None


def anomaly(r, band):
    """True for a variant that is not the original and has the faces of the original times a ratio outside `band`."""
    return r["variant"] != "orig" and not r["position"] and r["faces_ratio"] is not None and not band[0] <= r["faces_ratio"] <= band[1]


def worse(new, old):
    """What got worse in `new` than in `old` (the rows of one model and variant); a check that failed in `old` is not new."""
    if old["status"] != "ok":
        return []
    if new["status"] != "ok":
        return ["REFUSED: " + new["reason"]]
    found = ["%s %s -> %s" % (k, old[k], new[k]) for k in ("faces", "step_bytes", "dev_max", "uncertainty")
             if None not in (new[k], old[k]) and new[k] > old[k] * (1 + 1e-9)]
    fresh = sorted(set(new.get("occ_failed", [])) - set(old.get("occ_failed", [])))
    return found + (["occ: " + ", ".join(fresh)] if fresh else [])


def table(rows):
    cell = lambda v, form: "-" if v is None else form % v  # noqa: E731
    lines, refused = [["model", "variant", "faces", "f/orig", "bytes", "b/orig", "dev/s", "d/orig", "uncert/s", "u/orig", "occ", ""]], []
    for r in rows:
        if r["status"] != "ok":
            refused.append("REFUSED %s %s: %s" % (r["model"], r["variant"], r["reason"]))
            continue
        s = r["scale"]
        occ = "-" if "occ_ok" not in r else "PASS" if r["occ_ok"] else "FAIL " + ",".join(r["occ_failed"])
        lines.append([r["model"], r["variant"], r["faces"], cell(r["faces_ratio"], "%.2f"), r["step_bytes"], cell(r["step_bytes_ratio"], "%.2f"),
                      cell(r["dev_max"] and r["dev_max"] / s, "%.2e"), cell(r["dev_max_ratio"], "%.2f"),
                      cell(r["uncertainty"] and r["uncertainty"] / s, "%.2e"), cell(r["uncertainty_ratio"], "%.2f"), occ,
                      "ANOMALY" if r.get("anomaly") else "position" if r["position"] else ""])
    widths = [max(len(str(l[i])) for l in lines if len(l) > i) for i in range(len(lines[0]))]
    return "\n".join(["  ".join(str(c).ljust(widths[i]) if i < 2 else str(c).rjust(widths[i]) for i, c in enumerate(l)) for l in lines] + refused)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("models", nargs="+", help="STL or 3MF files")
    ap.add_argument("--bin", action="append", metavar="[NAME=]PATH", help="a solidify binary, repeatable (default: SOLIDIFY or target/release/solidify)")
    ap.add_argument("--only", metavar="VARIANTS", help="comma-separated variant names (orig, bin, rot1, rot2, rotq, x0.1, x10, x25.4, x0.1q, x10q, x25.4q, shift)")
    ap.add_argument("--band", default="0.9,1.1", metavar="LOW,HIGH", help="faces ratio to the original that is no anomaly (default 0.9,1.1)")
    ap.add_argument("--flags", default="", help="more options for `solidify convert`, e.g. '--nurbs'")
    ap.add_argument("--timeout", type=int, default=900, help="seconds per conversion and per verdict (default 900)")
    ap.add_argument("--no-verify", action="store_true", help="skip OpenCASCADE")
    ap.add_argument("--python", default=sys.executable, help="the interpreter with cadquery-ocp for verify_step.py")
    ap.add_argument("--verify", default=os.path.join(HERE, "verify_step.py"))
    ap.add_argument("--out", metavar="JSON", help="write the rows here")
    a = ap.parse_args()
    if np is None:
        sys.exit("numpy is not installed here (venv/bin/pip install numpy)")
    a.flags, band = a.flags.split(), tuple(float(x) for x in a.band.split(","))
    binaries = [(b.split("=", 1) if "=" in b else [os.path.basename(b), b]) for b in a.bin or
                [os.environ.get("SOLIDIFY") or os.path.join(os.path.dirname(HERE), "target", "release", "solidify")]]
    for name, path in binaries:
        if not os.path.isfile(path):
            sys.exit("no solidify binary at %s: build it or pass --bin" % path)
    keep = set(a.only.split(",")) | {"orig"} if a.only else None
    unknown = (keep or set()) - ({"orig", "bin", "rotq", "shift"} | set(ROTATIONS) | set(SCALES) | {n + "q" for n in SCALES})
    if unknown:
        sys.exit("--only: no variant called %s" % ", ".join(sorted(unknown)))
    rows = []
    for model in a.models:
        mesh = read_mesh(model)
        step = lattice(mesh)
        sys.stderr.write("# %s: %d triangles, diagonal %.4g, lattice %s\n" % (os.path.basename(model), len(mesh), diagonal(mesh), step or "none"))
        for variant, triangles, scale, position in variants(mesh, step, is_text(model)):
            if keep and variant not in keep:
                continue
            with tempfile.TemporaryDirectory(prefix="solidify-invariance-") as work:
                stl = model if variant == "orig" and model.lower().endswith(".stl") else os.path.join(work, "v.stl")
                if stl != model:
                    write_stl(stl, triangles)
                for name, path in binaries:
                    rows.append(dict(model=os.path.basename(model), variant=variant, scale=scale, position=position, bin=name,
                                     triangles=len(mesh), lattice=step, **measure(a, path, stl, work)))
            sys.stderr.write("  measured %s %s\n" % (os.path.basename(model), variant))
    ratios(rows)
    for r in rows:
        r["anomaly"] = anomaly(r, band)
    for name, _ in binaries:
        print("== %s" % name)
        print(table([r for r in rows if r["bin"] == name]))
    bad = False
    if len(binaries) > 1:
        first = {(r["model"], r["variant"]): r for r in rows if r["bin"] == binaries[0][0]}
        for r in rows:
            old = first[(r["model"], r["variant"])]
            if r["bin"] != binaries[0][0]:
                found = worse(r, old)
                bad = bad or bool(found)
                if found or r.get("faces") != old.get("faces"):  # a row that was refused has no faces
                    print("%s %s %s [%s]: faces %s -> %s%s" % ("WORSE" if found else "ok   ", r["model"], r["variant"], r["bin"], old.get("faces"),
                                                              r.get("faces"), ("; " + "; ".join(found)) if found else ""))
    if a.out:
        with open(a.out, "w") as f:
            json.dump({"format": "solidify-invariance", "version": 1, "band": band, "binaries": dict(binaries), "rows": rows}, f, indent=1)
            f.write("\n")
    odd = [r for r in rows if r["anomaly"]]
    for r in odd:
        print("ANOMALY %s %s [%s]: faces %s, %.2f of the original" % (r["model"], r["variant"], r["bin"], r["faces"], r["faces_ratio"]))
    # the copies far from the origin are a group of their own: the noise of the numbers there is real, and the limits that follow
    # the largest coordinate follow it, so they are told apart and never counted with the anomalies of the normal copies
    far = [r for r in rows if r["status"] == "ok" and r["position"] and r["faces_ratio"] is not None]
    for r in far:
        if not band[0] <= r["faces_ratio"] <= band[1]:
            print("POSITION %s %s [%s]: faces %s, %.2f of the original (not counted)" % (r["model"], r["variant"], r["bin"], r["faces"], r["faces_ratio"]))
    normal = [r for r in rows if r["status"] == "ok" and not r["position"] and r["variant"] != "orig" and r["faces_ratio"] is not None]
    print("anomalies: %d of %d copies; far from the origin, outside the band and not counted: %d of %d"
          % (len(odd), len(normal), sum(1 for r in far if not band[0] <= r["faces_ratio"] <= band[1]), len(far)))
    sys.exit(1 if odd or bad else 0)


if __name__ == "__main__":
    main()
