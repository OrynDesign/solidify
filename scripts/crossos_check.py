#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Do Windows, macOS and Linux write the same STEP file for the same model?

    python3 scripts/crossos_check.py run --bin PATH/solidify --out DIR
    python3 scripts/crossos_check.py inputs --out DIR
    python3 scripts/crossos_check.py compare DIR_REFERENCE DIR [DIR ...]

`run` converts a few small models that this script writes itself (no model of anybody is in the repository): a 24-sided
prism, a part turned about an axis (cylinders, a cone, flat rings), the same with a rounded edge (a torus), and the turned
part again as a 3MF in inches, an OBJ and a PLY, with the command line and writes into DIR the STEP files and
`crossos.json`: for each model the size and the SHA-256 of the file as the program wrote it, but for the time of
`FILE_NAME` (the only thing in the file that changes from one run to the next), the counts of faces, edges and vertices,
and the line the program prints about the deviation. `inputs` only writes the models (into DIR/inputs).

The models are the same bytes on every system: every sine and cosine is a decimal constant, the rest is a product or an
exact negation, the numbers are written as the shortest text of their f32, and the 3MF is a zip with the date and the
compression fixed. `compare` says so too (the SHA-256 of each input must be the same).

`compare` reads the `crossos.json` of two or more folders (made on different systems: the
first is the reference) and says, per model, `identical`, or, where the files differ, how: the same
structure (the same entities, so the same faces) with some other numbers, how many and the largest
difference of a number, absolute and relative, or other entities (the counts of faces, edges and vertices). A file passes
if it is identical, or has the same structure and every number is within the larger of ABS_TOL and REL_TOL times the bigger
number; the exit status is 1 when a file fails.

The question is whether the validation that was done on Linux (the probe in Fusion) holds for the
other systems: the program does its arithmetic with the same IEEE operations everywhere, but
`sin`, `cos`, `atan2` and the like come from the C library of each system.

Standard library only; Python 3.6 or later.
"""

import argparse
import hashlib
import io
import json
import platform
import re
import struct
import subprocess
import sys
import time
import zipfile
from pathlib import Path

# `FILE_NAME('name.step','2026-12-16T08:13:06',` is the only line that depends on the time.
TIMESTAMP = re.compile(rb"(FILE_NAME\('(?:[^']|'')*',')\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(')")
ENTITY = re.compile(r"#\d+\s*=\s*([A-Z][A-Z0-9_]*)\s*\(")
# An entity number, a text, or a number: only the last is compared as a number.
TOKEN = re.compile(r"(#\d+)|('(?:[^']|'')*')|((?<![A-Za-z_0-9.])[-+]?(?:\d+\.\d*|\.\d+|\d+)(?:[Ee][-+]?\d+)?)")
NO_TIME = rb"\g<1>1970-01-01T00:00:00\g<2>"
# The systems take `sin`, `cos`, `atan2` and the like from their own C libraries, so the last digits of some numbers differ:
# at most 2.8e-06 apart, 4.3e-05 relative, between Linux and Windows on six models (16 December). Two numbers are the same if
# they are within the larger of these two (the relative one of the bigger number): about five times those.
ABS_TOL = 1e-5
REL_TOL = 2e-4
THRESHOLD = "the larger of %g and %g times the bigger number" % (ABS_TOL, REL_TOL)


def prism():
    """A closed binary STL, a 24-sided prism of radius 5 and height 10, whose numbers do not
    depend on the C library of the system that writes it: the sines and cosines of the multiples
    of 15 degrees are decimal constants, and the rest is exact negation and swapping."""
    first = [
        (1.0, 0.0),
        (0.9659258262890683, 0.25881904510252074),
        (0.8660254037844387, 0.5),
        (0.7071067811865476, 0.7071067811865476),
        (0.5, 0.8660254037844387),
        (0.25881904510252074, 0.9659258262890683),
    ]
    rim = []
    for k in range(24):
        c, s = first[k % 6]
        c, s = [(c, s), (-s, c), (-c, -s), (s, -c)][k // 6]
        rim.append((5.0 * c, 5.0 * s))
    triangles = []
    for k in range(24):
        (x0, y0), (x1, y1) = rim[k], rim[(k + 1) % 24]
        b0, b1, t0, t1 = (x0, y0, 0.0), (x1, y1, 0.0), (x0, y0, 10.0), (x1, y1, 10.0)
        triangles += [(b0, b1, t1), (b0, t1, t0), ((0.0, 0.0, 0.0), b1, b0), ((0.0, 0.0, 10.0), t0, t1)]
    data = bytearray(80) + struct.pack("<I", len(triangles))
    for triangle in triangles:
        data += struct.pack("<3f", 0.0, 0.0, 0.0)
        for vertex in triangle:
            data += struct.pack("<3f", *vertex)
        data += b"\0\0"
    return bytes(data)


# The sine and cosine of 0, 15, ..., 90 degrees as decimal constants: no C library is asked for a sine, so the models are the
# same bytes on every system. The other quadrants are exact negations and swaps (`point`).
CIRCLE = [
    (1.0, 0.0),
    (0.9659258262890683, 0.25881904510252074),
    (0.8660254037844387, 0.5),
    (0.7071067811865476, 0.7071067811865476),
    (0.5, 0.8660254037844387),
    (0.25881904510252074, 0.9659258262890683),
    (0.0, 1.0),
]
SEGMENTS = 24  # sides of a turned part: 15 degrees each


def point(radius, k):
    """The point of radius `radius` at the angle of 15 degrees times k, in the plane z = 0 (the multiplications are IEEE)."""
    c, s = CIRCLE[k % 6]
    c, s = [(c, s), (-s, c), (-c, -s), (s, -c)][k // 6 % 4]
    return radius * c, radius * s


def revolve(profile):
    """The triangles of the closed solid that the polygon `profile` ((radius, z), counter-clockwise, radius > 0) makes when it is
    turned about the z axis, outward normals."""
    triangles = []
    for (r0, z0), (r1, z1) in zip(profile, profile[1:] + profile[:1]):
        for k in range(SEGMENTS):
            (x0, y0), (x1, y1) = point(r0, k), point(r0, k + 1)
            (u0, v0), (u1, v1) = point(r1, k), point(r1, k + 1)
            a, b, c, d = (x0, y0, z0), (u0, v0, z1), (u1, v1, z1), (x1, y1, z0)
            triangles += [(a, c, b), (a, d, c)]
    return triangles


# A bushing: a cylinder, a cone, a cylinder, flat rings and a bore.
TURNED = [(3.0, 0.0), (8.0, 0.0), (8.0, 6.0), (5.0, 10.0), (5.0, 12.0), (3.0, 12.0)]
# A bushing with its top edge rounded by 3: a quarter of a torus.
ROUNDED = [(3.0, 0.0), (8.0, 0.0), (8.0, 5.0)] + [(5.0 + 3.0 * c, 5.0 + 3.0 * s) for c, s in CIRCLE[1:]] + [(3.0, 8.0)]


def f32(x):
    return struct.unpack("<f", struct.pack("<f", x))[0]


def indexed(triangles):
    """(vertices, faces): the corners as f32 in the order they first appear, and the triangles as three indices."""
    vertices, faces, at = [], [], {}
    for t in triangles:
        face = []
        for p in t:
            q = tuple(f32(c) for c in p)
            if q not in at:
                at[q] = len(vertices)
                vertices.append(q)
            face.append(at[q])
        faces.append(face)
    return vertices, faces


def num(x):
    return "%.9g" % x


def stl(triangles):
    data = bytearray(80) + struct.pack("<I", len(triangles))
    for t in triangles:
        data += struct.pack("<3f", 0.0, 0.0, 0.0) + b"".join(struct.pack("<3f", *p) for p in t) + b"\0\0"
    return bytes(data)


def obj(triangles):
    vertices, faces = indexed(triangles)
    lines = ["v %s %s %s" % tuple(map(num, v)) for v in vertices] + ["f %d %d %d" % tuple(i + 1 for i in f) for f in faces]
    return ("\n".join(lines) + "\n").encode("ascii")


def ply(triangles):
    vertices, faces = indexed(triangles)
    head = "ply\nformat ascii 1.0\nelement vertex %d\nproperty float x\nproperty float y\nproperty float z\n" % len(vertices)
    head += "element face %d\nproperty list uchar int vertex_indices\nend_header\n" % len(faces)
    lines = ["%s %s %s" % tuple(map(num, v)) for v in vertices] + ["3 %d %d %d" % tuple(f) for f in faces]
    return (head + "\n".join(lines) + "\n").encode("ascii")


def three_mf(triangles, unit):
    """A 3MF package of one object in `unit`; stored, with the date and the system of the entries fixed, so the bytes do not depend on the system."""
    vertices, faces = indexed(triangles)
    core = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02"
    model = '<?xml version="1.0" encoding="UTF-8"?>\n<model unit="%s" xml:lang="en-US" xmlns="%s"><resources><object id="1" type="model"><mesh><vertices>' % (unit, core)
    model += "".join('<vertex x="%s" y="%s" z="%s"/>' % tuple(map(num, v)) for v in vertices) + "</vertices><triangles>"
    model += "".join('<triangle v1="%d" v2="%d" v3="%d"/>' % tuple(f) for f in faces)
    model += '</triangles></mesh></object></resources><build><item objectid="1"/></build></model>\n'
    types = ('<?xml version="1.0" encoding="UTF-8"?>\n<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
             '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
             '<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>')
    rels = ('<?xml version="1.0" encoding="UTF-8"?>\n<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>')
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w", zipfile.ZIP_STORED) as z:
        for name, text in (("[Content_Types].xml", types), ("_rels/.rels", rels), ("3D/3dmodel.model", model)):
            info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.compress_type, info.external_attr, info.create_system = zipfile.ZIP_STORED, 0o644 << 16, 3
            z.writestr(info, text.encode("utf-8"))
    return buffer.getvalue()


def models():
    """{file name: bytes}: the models that `run` converts. No file of anybody: all of them are made here."""
    turned, rounded = revolve(TURNED), revolve(ROUNDED)
    return {
        "prism.stl": prism(),
        "turned.stl": stl(turned),
        "rounded.stl": stl(rounded),
        "turned-inch.3mf": three_mf(turned, "inch"),
        "turned-obj.obj": obj(turned),
        "rounded-ply.ply": ply(rounded),
    }


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def normal_hash(data):
    """The SHA-256 of a STEP file (bytes) with the time of FILE_NAME set to a fixed one."""
    return sha256(TIMESTAMP.sub(NO_TIME, data, count=1))


def counts(text):
    """The numbers of faces, edges and vertices in the text of a STEP file."""
    found = {}
    for kind in ENTITY.findall(text):
        found[kind] = found.get(kind, 0) + 1
    return {
        "faces": found.get("ADVANCED_FACE", 0),
        "edges": found.get("EDGE_CURVE", 0),
        "vertices": found.get("VERTEX_POINT", 0),
    }


def run_one(exe, source, step):
    """Converts `source` into `step`; returns (what the program printed, seconds)."""
    started = time.time()
    done = subprocess.run(
        [str(exe), "convert", str(source), "-o", str(step), "--overwrite"],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        encoding="utf-8",
        errors="replace",
        timeout=900,
    )
    if done.returncode != 0:
        raise RuntimeError("exit status %d: %s" % (done.returncode, done.stdout.strip()[-300:]))
    return done.stdout, time.time() - started


def summarise(name, source, exe, out):
    """The entry of `crossos.json` for one model."""
    step = out / (Path(name).stem + ".step")
    printed, seconds = run_one(exe, source, step)
    data = step.read_bytes()
    wrote = re.search(r"^Wrote .*?: (.*)$", printed, re.MULTILINE)
    deviation = re.search(r"^Deviation: .*$", printed, re.MULTILINE)
    entry = {
        "input_sha256": sha256(source.read_bytes()),
        "size": len(data),
        "sha256": normal_hash(data),
        "wrote": wrote.group(1) if wrote else "",
        "deviation": deviation.group(0) if deviation else "",
        "seconds": round(seconds, 2),
        "step": step.name,
    }
    entry.update(counts(data.decode("ascii", "replace")))
    return entry


def write_inputs(folder):
    """Writes the models into `folder` (made if it is not there); their names."""
    folder.mkdir(parents=True, exist_ok=True)
    made = models()
    for name, data in made.items():
        (folder / name).write_bytes(data)
    return list(made)


def run(args):
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    args.bin = str(Path(args.bin).resolve())  # a relative path with slashes is not found by every system
    done = {}
    failed = 0
    for name in write_inputs(out / "inputs"):
        try:
            done[Path(name).stem] = summarise(name, out / "inputs" / name, args.bin, out)
        except (OSError, RuntimeError, subprocess.SubprocessError) as error:
            done[Path(name).stem] = {"error": str(error)}
            failed += 1
        print("%-28s %s" % (Path(name).stem, describe(done[Path(name).stem])))
    version = subprocess.run(
        [str(args.bin), "--version"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, encoding="utf-8", errors="replace"
    ).stdout.strip()
    report = {
        "platform": "%s-%s" % (platform.system().lower(), platform.machine().lower()),
        "version": version,
        "models": done,
    }
    (out / "crossos.json").write_text(json.dumps(report, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    print("%s, %s: %s" % (report["platform"], version, "%d failed" % failed if failed else "all converted"))
    return 1 if failed else 0


def describe(entry):
    if "error" in entry:
        return "FAILED " + entry["error"]
    return "%9d bytes  %s  %d faces, %d edges, %d vertices" % (
        entry["size"],
        entry["sha256"][:16],
        entry["faces"],
        entry["edges"],
        entry["vertices"],
    )


def split(text):
    """(the text with every number replaced by a mark, the numbers) of a STEP file."""
    numbers = []

    def keep(match):
        if match.group(3) is None:
            return match.group(0)
        numbers.append(match.group(3))
        return "\0"

    return TOKEN.sub(keep, text), numbers


def close(x, y):
    """Whether two numbers of a STEP file are the same one but for rounding."""
    return abs(x - y) <= max(ABS_TOL, REL_TOL * max(abs(x), abs(y)))


def how_they_differ(a, b):
    """(whether two STEP files (their folders and entries) pass, a sentence on how they differ, the largest
    difference of a number: absolute, relative)."""
    if not (a["step"] and b["step"]):
        return False, "differ (no copy of the file was kept to look closer)", 0.0, 0.0
    if not all((folder / entry["step"]).is_file() for folder, entry in (a["at"], b["at"])):
        return False, "differ (a copy of the file is not in the folder, so it was not looked at closer)", 0.0, 0.0
    text_a, text_b = [(folder / entry["step"]).read_text(encoding="ascii", errors="replace") for folder, entry in (a["at"], b["at"])]
    skeleton_a, numbers_a = split(text_a.split("DATA;", 1)[-1])
    skeleton_b, numbers_b = split(text_b.split("DATA;", 1)[-1])
    if skeleton_a != skeleton_b:
        ca, cb = counts(text_a), counts(text_b)
        return False, "other entities: faces %d/%d, edges %d/%d, vertices %d/%d" % (
            ca["faces"], cb["faces"], ca["edges"], cb["edges"], ca["vertices"], cb["vertices"],
        ), 0.0, 0.0
    worst_abs = worst_rel = 0.0
    changed = beyond = 0
    for x, y in zip(numbers_a, numbers_b):
        if x != y:
            changed += 1
            fx, fy = float(x), float(y)
            worst_abs = max(worst_abs, abs(fx - fy))
            worst_rel = max(worst_rel, abs(fx - fy) / max(abs(fx), abs(fy), 1e-300))
            beyond += not close(fx, fy)
    sentence = "same structure, %d of %d numbers differ: largest difference %.3g (relative %.3g)" % (
        changed, len(numbers_a), worst_abs, worst_rel,
    )
    if beyond:
        return False, "%s; %d of them beyond the threshold" % (sentence, beyond), worst_abs, worst_rel
    return True, sentence, worst_abs, worst_rel


def compare(args):
    folders = [Path(d) for d in args.folders]
    reports = [json.loads((d / "crossos.json").read_text(encoding="utf-8")) for d in folders]
    names = [r["platform"] for r in reports]
    print("reference: %s (%s)" % (names[0], reports[0]["version"]))
    different = inexact = 0
    worst_abs = worst_rel = 0.0
    for model in sorted(reports[0]["models"]):
        ref = dict(reports[0]["models"][model], at=(folders[0], reports[0]["models"][model]))
        print("%s: %d bytes, %d faces" % (model, ref.get("size", 0), ref.get("faces", 0)))
        for folder, report in list(zip(folders, reports))[1:]:
            other = report["models"].get(model, {"error": "not in the report"})
            if "error" in ref or "error" in other:
                verdict, different = "FAILED to convert: %s" % (ref.get("error") or other["error"]), different + 1
            elif ref["input_sha256"] != other["input_sha256"]:
                verdict, different = "the model itself is another file here (a checkout that changed it?)", different + 1
            elif ref["sha256"] == other["sha256"]:
                verdict = "identical"
            else:
                passes, verdict, this_abs, this_rel = how_they_differ(ref, dict(other, at=(folder, other)))
                inexact, different = inexact + 1, different + (not passes)
                worst_abs, worst_rel = max(worst_abs, this_abs), max(worst_rel, this_rel)
            print("  %-16s %s" % (report["platform"], verdict))
    if different:
        print(
            "%d file(s) differ from the reference in structure or beyond the threshold (%s); largest difference %.3g (relative %.3g)"
            % (different, THRESHOLD, worst_abs, worst_rel)
        )
    elif inexact:
        print(
            "%d models: same structure, largest difference %.3g (relative %.3g), within the threshold (%s)"
            % (len(reports[0]["models"]), worst_abs, worst_rel, THRESHOLD)
        )
    else:
        print("ALL IDENTICAL")
    return 1 if different else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    commands = parser.add_subparsers(dest="command")
    one = commands.add_parser("run", help="convert the models and write crossos.json")
    one.add_argument("--bin", required=True, help="the solidify command line")
    one.add_argument("--out", required=True, help="the folder for the results")
    commands.add_parser("inputs", help="write the models only").add_argument("--out", required=True, help="the folder for the models")
    two = commands.add_parser(
        "compare",
        help="compare folders made by `run` on different systems",
        description="Compare folders made by `run` on different systems (the first is the reference). A file passes if it is "
        "identical, or has the same structure (the same entities, so the same faces, edges and vertices) and every number is "
        "within %s; it fails if the structure differs or a number is beyond that. For each file that is not identical it prints "
        "how many numbers differ and the largest difference, absolute and relative. Exit status 1 if a file fails." % THRESHOLD,
    )
    two.add_argument("folders", nargs="+", help="the reference first, then the others")
    args = parser.parse_args()
    if args.command == "run":
        return run(args)
    if args.command == "inputs":
        print("\n".join(write_inputs(Path(args.out))))
        return 0
    if args.command == "compare":
        return compare(args)
    parser.error("run or compare")


if __name__ == "__main__":
    sys.exit(main())
