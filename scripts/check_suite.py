#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""The automatic check of a result, with OpenCASCADE: converts the models of a database and judges every result.

    venv/bin/python scripts/check_suite.py --models FOLDER_OR_GIT_URL --bin target/release/solidify
        [--nurbs] [--only GLOB ...] [--set dev|test] [--qualities medium,fine] [--tolerances FILE] [--json OUT] [--jobs N]
        [--work DIR] [--refresh]

`--models` is a models database (`doc/models.md`, `models_db.py`; `$SOLIDIFY_MODELS` is the default): a folder, or a git URL of
a private repository, with CAD parts (`.step`: the right answer) and meshes (`.stl` ...). The repository holds no model: make
a small database of parts of our own with `make_starter_db.py`. For every mesh the program converts it and OpenCASCADE judges
the STEP file against the mesh, each check PASS, FAIL, INFO (said, not judged) or SKIP (said why):

  convert    the program ends with status 0 and writes a file (a program that refuses a model fails the check).
  read       OpenCASCADE reads the file; valid  the shape is valid (BRepCheck_Analyzer, and the faces of check_fidelity).
  solids     the solids of the file, and voids  its cavities, are those of the mesh (its pieces, told by the sign of
             their volume: a mesh facing out is a solid, one facing in a cavity; the tags `solids=N` and `voids=N` (`:` instead of
             `=` is accepted too) of the model in models.json say otherwise).
  surfaces   every face lies on a plane, a cylinder, a cone, a sphere, a torus, a free-form wall or a B-spline surface.
  box        the box, volume and area  of the result are those of the mesh, within `volume_area_*` and `box_*`.
  distance   the vertices of the mesh are no farther from the faces than the program says (its `Deviation:` line) or the file
             declares (its uncertainty), the larger of the two, measured by OpenCASCADE on a sample of the vertices.
  declared   the declared uncertainty and the claimed deviation are under a share of the diagonal (default mode only).
  fidelity   `check_fidelity.py`: faces and mesh in both directions, family of the surfaces, corners, the box (INFO with
             `--nurbs`, where it is not yet a judge of B-spline faces).
  truth      only for a CAD part: the share of its true faces that the result has again (`truth_bench.py`: the same
             surface to a thousandth of the diagonal and one degree, an area within 10%) is at least `truth_min_recovered`.

A CAD part is judged on the meshes that belong to it: the mesh with its identifier or named by `mesh` in models.json, and the
meshes tagged `of:ID` (the starter database has three qualities of each part); with none, it is meshed here, at each of
`--qualities` (the qualities of `truth_bench.py`: coarse, medium, fine). A mesh that is put on the part first, so that it need
not be in its frame. The tolerances are in `scripts/tolerances.json`, each with the reason for its value; `--tolerances FILE`
replaces the ones it names (a number, or {"value": ...}). Every limit is a share of a size the data give.

Exit status 0 when nothing fails, 1 when a check fails, 2 with no database or no OpenCASCADE. The comparison with an earlier
run (`nothing is WORSE`) is `check_golden.py`'s; this is the verdict on one run alone. `--json` writes every row and check.
Python 3.6 or later; OpenCASCADE (`cadquery-ocp`) and numpy are needed, as for the scripts it calls.
"""
import argparse
import concurrent.futures
import json
import math
import os
import random
import re
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import models_db  # noqa: E402
import verify_step as vs  # noqa: E402

try:
    import check_distance as cd
    import check_fidelity as cf
    import truth_bench as tb
    from OCP.BRepAdaptor import BRepAdaptor_Surface
    from OCP.BRepBndLib import BRepBndLib
    from OCP.Bnd import Bnd_Box
    from OCP.BRepCheck import BRepCheck_Analyzer
    from OCP.BRepGProp import BRepGProp
    from OCP.GeomAbs import GeomAbs_BSplineSurface, GeomAbs_Cone, GeomAbs_Cylinder, GeomAbs_Plane, GeomAbs_Sphere, GeomAbs_SurfaceOfExtrusion, GeomAbs_Torus
    from OCP.GProp import GProp_GProps
    from OCP.TopAbs import TopAbs_FACE, TopAbs_SHELL, TopAbs_SOLID
    from OCP.TopoDS import TopoDS
    import numpy as np
except (ImportError, SyntaxError):  # (the scripts it calls need Python 3.8) the helpers below (tolerances, shells, the table) work without it: scripts/test_check_suite.py
    HAVE_OCC = False
else:
    HAVE_OCC = vs.HAVE_OCC and cd.HAVE_OCC and cf.HAVE_OCC and tb.HAVE_OCC

TOLERANCES = os.path.join(HERE, "tolerances.json")
COLUMNS = ("convert", "read", "valid", "solids", "voids", "surfaces", "box", "volume", "area", "distance", "declared", "fidelity", "truth")
MEASURES = COLUMNS[6:]  # the checks that compare the result with the mesh; the ones before it are about the file and its structure
DEVIATION = re.compile(r"^Deviation: (\S+) (\w+) at most", re.M)


def load_tolerances(extra=None):
    """{name: value}: tolerances.json, with the names of the file `extra` laid over it (a number or {"value": number})."""
    values, known = {}, None
    for path in [TOLERANCES] + ([extra] if extra else []):
        with open(path) as f:
            doc = json.load(f)
        if doc.get("format") != "solidify-tolerances" or doc.get("version") != 1 or not isinstance(doc.get("tolerances"), dict):
            sys.exit('%s: not a {"format": "solidify-tolerances", "version": 1, "tolerances": {...}} file' % path)
        for name, v in doc["tolerances"].items():
            if known is not None and name not in known:
                sys.exit("%s: %s is not a tolerance (see %s)" % (path, name, TOLERANCES))
            values[name] = v["value"] if isinstance(v, dict) else v
        known = set(values)
    return values


def row(name, status, detail=""):
    return {"name": name, "status": status, "detail": detail}


def shells(triangles):
    """(solids, voids) of a mesh: its pieces (triangles that share an edge), told by the sign of their volume. A piece that faces
    out is a solid, one that faces in is a cavity; a piece with no volume (collapsed triangles) is neither."""
    ids, parent, edge_of = {}, [], {}

    def find(i):
        while parent[i] != i:
            parent[i] = parent[parent[i]]
            i = parent[i]
        return i

    for n, t in enumerate(triangles):
        parent.append(n)
        corner = [ids.setdefault(p, len(ids)) for p in t]
        for a, b in ((0, 1), (1, 2), (2, 0)):
            first = edge_of.setdefault((min(corner[a], corner[b]), max(corner[a], corner[b])), n)
            if first != n:
                parent[find(n)] = find(first)
    volume = {}
    for n, (a, b, c) in enumerate(triangles):
        v = (a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6
        volume[find(n)] = volume.get(find(n), 0.0) + v
    big = max((abs(v) for v in volume.values()), default=0.0)
    return sum(v > 1e-9 * big for v in volume.values()), sum(v < -1e-9 * big for v in volume.values())


def box_tolerance(want, curved_scale, unit, T):
    """verify_step.box_tolerance with the numbers of the tolerances file."""
    largest = max(abs(w) for w in want)
    tolerance = max(T["box_absolute_floor_mm"] + T["box_relative_floor"] * largest, T["noise_ulps"] * vs.f32_spacing(largest / unit) * unit)
    return tolerance + (0.0 if curved_scale is None else T["box_curved_sagitta"] * curved_scale)


def survey(shape):
    """The faces of a shape: ({kind: faces}, the size of the largest curved face (it sets the box tolerance; None with no curved
    face), how many faces lie on no known surface). The sizes are those of verify_step.py."""
    face_map = vs.sub_shapes(shape, TopAbs_FACE)
    found, other, scale = {}, 0, None
    kinds = {GeomAbs_Plane: "plane", GeomAbs_Cylinder: "cylinder", GeomAbs_Cone: "cone", GeomAbs_Torus: "torus", GeomAbs_Sphere: "sphere",
             GeomAbs_SurfaceOfExtrusion: "extrusion", GeomAbs_BSplineSurface: "bspline"}
    for i in range(1, face_map.Extent() + 1):
        face = TopoDS.Face(face_map.FindKey(i))
        s = BRepAdaptor_Surface(face, False)
        kind = kinds.get(s.GetType())
        if kind is None:
            other += 1
            continue
        found.setdefault(kind, []).append(face)
        if kind == "plane":
            continue
        if kind == "cylinder":
            size = s.Cylinder().Radius()
        elif kind == "cone":
            size = s.Cone().RefRadius() + 1.0
        elif kind == "torus":
            size = s.Torus().MajorRadius() + s.Torus().MinorRadius()
        elif kind == "sphere":
            size = s.Sphere().Radius()
        else:  # a free-form face: half the diagonal of its box
            box = Bnd_Box()
            BRepBndLib.Add_s(face, box)
            low, high = box.CornerMin(), box.CornerMax()
            size = math.dist((low.X(), low.Y(), low.Z()), (high.X(), high.Y(), high.Z())) / 2
        scale = size if scale is None else max(scale, size)
    return found, scale, other


def convert(binary, mesh, step, unit, nurbs, timeout):
    """(status of the program or None, what it printed, seconds): `solidify convert MESH -o STEP`."""
    command = [binary, "convert", mesh, "-o", step, "--overwrite"] + (["--nurbs"] if nurbs else [])
    if unit != "mm" or mesh.lower().endswith(".stl"):
        command += ["--unit", unit]
    start = time.time()
    try:
        done = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, universal_newlines=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        return None, "timeout after %g s" % timeout, time.time() - start
    except OSError as e:
        return None, str(e), time.time() - start
    return done.returncode, done.stdout, time.time() - start


def claimed_deviation(printed):
    """The largest deviation that the program says, in mm (it prints it in the unit of the model), or None."""
    found = DEVIATION.search(printed)
    return float(found.group(1)) * vs.MM_PER_UNIT.get(found.group(2), 1.0) if found else None


def judge(mesh, step, unit, printed, nurbs, expect, T):
    """The rows of the checks of a STEP file against its STL (binary or ASCII), in the order of COLUMNS (without convert and truth)."""
    out = []
    shape = vs.read_shape(step)
    if shape is None:
        return [row("read", "FAIL", "OpenCASCADE cannot read the file")]
    vs.PREREAD[step] = shape  # the checks below read it once
    out.append(row("read", "PASS"))
    scale = vs.MM_PER_UNIT[unit]
    triangles = vs.read_binary_stl(mesh)
    lo, hi, volume, area = vs.stl_facts(triangles)
    want_solids, want_voids = shells(triangles)
    solids = vs.sub_shapes(shape, TopAbs_SOLID).Extent()
    voids = sum(vs.count(solid, TopAbs_SHELL) - 1 for solid in vs.unique(shape, TopAbs_SOLID))
    for name, got, wanted in (("solids", solids, expect[0] if expect[0] is not None else want_solids), ("voids", voids, expect[1] if expect[1] is not None else want_voids)):
        out.append(row(name, "PASS" if got == wanted else "FAIL", "%d (the mesh has %d)" % (got, wanted)))
    faces, curved_scale, other = survey(shape)
    out.append(row("surfaces", "PASS" if not other else "FAIL", ", ".join("%d %s" % (len(v), k) for k, v in sorted(faces.items())) + (", %d on no known surface" % other if other else "")))
    curved = any(k != "plane" for k in faces)
    every = [f for v in faces.values() for f in v]
    got = vs.shape_box(shape, every if "bspline" in faces else [], faces.get("bspline", []))
    wanted = [v * scale for v in (*lo, *hi)]
    allowed = box_tolerance(wanted, curved_scale if curved else None, scale, T)
    worst = max(abs(g - w) for g, w in zip(got, wanted))
    out.append(row("box", "PASS" if worst <= allowed else "FAIL", "worst difference %.2e mm (allowed %.1e)" % (worst, allowed)))
    limit = T["volume_area_curved"] if curved else T["volume_area_planar"]
    if "extrusion" in faces:  # the kernel's integral is unreliable for free-form walls: a tessellation of them, as verify_step does
        mass = vs.extrusion_volume(shape, faces["extrusion"], 1e-5 * math.dist(got[:3], got[3:]))
    else:
        props = GProp_GProps()
        BRepGProp.VolumeProperties_s(shape, props)
        mass = props.Mass()
    props = GProp_GProps()
    BRepGProp.SurfaceProperties_s(shape, props)
    for name, got_value, wanted_value in (("volume", mass, abs(volume) * scale ** 3), ("area", props.Mass(), area * scale ** 2)):
        rel = abs(got_value - wanted_value) / wanted_value
        out.append(row(name, "PASS" if rel < limit else "FAIL", "relative %.1e (limit %.0e)" % (rel, limit)))
    out.append(distance(shape, step, triangles, scale, printed, T))
    diagonal = math.dist(got[:3], got[3:])
    claimed, declared = claimed_deviation(printed), cf.declared_uncertainty(step)
    declared = None if declared is None else declared * scale
    if nurbs:
        out.append(row("declared", "INFO", "uncertainty %s mm, deviation claimed %s mm (no ceiling for the opt-in mode)" % (declared, claimed)))
    else:
        ceiling = T["declared_ceiling_of_diagonal"] * diagonal
        over = [n for n, v in (("uncertainty", declared), ("deviation", claimed)) if v is not None and v > ceiling]
        out.append(row("declared", "FAIL" if over else "PASS", "uncertainty %.1e mm, deviation claimed %.1e mm, ceiling %.1e mm%s" % (
            declared or 0.0, claimed or 0.0, ceiling, "; over it: " + ", ".join(over) if over else "")))
    try:
        res = cf.fidelity(mesh, step, unit, fit=T["fidelity_fit"], declared=T["fidelity_declared"], sag=T["fidelity_sag"], tess=T["fidelity_tess"],
                          noise=T["fidelity_noise"], fit_quantile=T["fidelity_fit_quantile"], box_sag=T["fidelity_box_sag"], corner=T["fidelity_corner"])
    except Exception as e:  # a shape the check cannot measure is a row, not the end of the run
        out.append(row("fidelity", "FAIL", "%s: %s" % (type(e).__name__, e)))
        return out
    failed = [n for n in res["failed"] if n not in ("volume", "area")]  # judged above, with the limits of the tolerances file
    out.append(row("valid", "FAIL" if "valid" in failed else "PASS", res["checks"]["valid"]["detail"]))
    failed = [n for n in failed if n != "valid"]
    def said(n):  # the faces the check blames: its worst line can name another face than the ones that fail
        faces = res["checks"][n]["faces"]
        return "%s %s%s" % (n, res["checks"][n]["detail"], " [faces %s%s]" % (",".join(map(str, faces[:5])), ",..." if len(faces) > 5 else "") if faces else "")
    detail = ("failed: " + ", ".join(failed) + "; " if failed else "") + "; ".join(said(n) for n in failed[:2] or ("surface", "cover"))
    out.append(row("fidelity", ("INFO" if nurbs else "FAIL") if failed else "PASS", detail))
    return out


def distance(shape, step, triangles, scale, printed, T):
    """The vertices of the mesh against the faces of the result: the largest distance, measured here, must not be larger than
    the larger of the two numbers that the program publishes about itself, the deviation it prints and the uncertainty that the
    file declares, by more than the slack. (`check_distance.py` holds it to the first alone; the program says that its line is
    not the distance that OpenCASCADE measures, it can be smaller on a saddle edge, while the uncertainty is four times its
    deviation.) `fidelity` judges the corners of the mesh against the uncertainty, with the noise of the mesh allowed."""
    vertices = sorted({tuple(c * scale for c in p) for t in triangles for p in t})
    if T["distance_max_vertices"] and len(vertices) > T["distance_max_vertices"]:
        random.Random(1).shuffle(vertices)
        vertices = vertices[: int(T["distance_max_vertices"])]
    found = cd.measure(shape, vertices, T["distance_margin_mm"], T["distance_budget_s"])
    peak = max(r[0] for r in found) if found else 0.0
    claimed, declared = claimed_deviation(printed), cf.declared_uncertainty(step)
    declared = None if declared is None else declared * scale
    says = [v for v in (claimed, declared) if v is not None]
    say = "largest %.2e mm over %d vertices; the program says %s, the file declares %s" % (
        peak, len(found), "nothing" if claimed is None else "%.2e" % claimed, "nothing" if declared is None else "%.2e" % declared)
    if not says:
        return row("distance", "SKIP", say + ": nothing to hold it to")
    liar = peak > max(says) + T["distance_claim_slack_mm"]
    return row("distance", "FAIL" if liar else "PASS", say + ("; farther than anything the program says" if liar else ""))


def threshold(T, labels):
    """`truth_min_recovered` for a mesh: the entry of its quality (the first of its labels that the table names), else `other`."""
    table = T["truth_min_recovered"]
    if not isinstance(table, dict):
        return table
    return next((table[l] for l in labels if l in table), table["other"])


def truth_row(truth, mesh, step, T, labels):
    """The row `truth`: the share of the true faces that the STEP file has again (truth_bench.py), with the edges said."""
    case = tb.compare_case(truth, step, tb.LEN_TOL * truth["diag"], tb.pick_edges(truth, 0)[0], [], {}, {}, None, mesh)
    faces = case["faces"]
    count = {}
    for f in faces:
        count[f["verdict"]] = count.get(f["verdict"], 0) + 1
    share = count.get("recovered", 0) / max(len(faces), 1)
    least = threshold(T, labels)
    detail = "%d of %d true faces recovered (%.0f%%, at least %.0f%%)%s" % (count.get("recovered", 0), len(faces), 100 * share, 100 * least, "".join(
        ", %d %s" % (n, v) for v, n in sorted(count.items()) if v != "recovered"))
    return row("truth", "PASS" if share >= least else "FAIL", detail)


def one_mesh(label, mesh, unit, binary, work, nurbs, expect, T, truth=None, labels=()):
    """The rows of one mesh: converted, then judged; `truth` (a truth_bench part) adds the comparison with the CAD part."""
    start = time.time()
    step = os.path.join(work, label.replace("/", "__").replace("@", "__") + ".step")
    code, printed, seconds = convert(binary, mesh, step, unit, nurbs, T["convert_timeout_s"])
    if code != 0 or not os.path.isfile(step):
        return {"id": label, "mesh": mesh, "checks": [row("convert", "FAIL", "status %s: %s" % (code, " | ".join(printed.strip().splitlines()[-2:])))], "seconds": round(time.time() - start, 2)}
    found = re.search(r"(\d+) solid\(s\)(?: and \d+ void\(s\))?, (\d+) faces", printed)
    checks = [row("convert", "PASS", "%s faces, %.1f s" % (found.group(2) if found else "?", seconds))]
    if mesh.lower().endswith(".stl"):
        try:
            checks += judge(mesh, step, unit, printed, nurbs, expect, T)
        finally:
            vs.PREREAD.pop(step, None)  # the shape of a file is not kept for the next one
    else:  # shortcut: the reference of the checks is an STL; other formats are converted and read only, convert them to STL to judge them
        shape = vs.read_shape(step)
        valid = shape is not None and BRepCheck_Analyzer(shape).IsValid()
        checks += [row("read", "PASS" if shape is not None else "FAIL"), row("valid", "PASS" if valid else "FAIL"),
                   row("box", "SKIP", "the reference mesh is not an STL")]
    if truth is not None and checks[1]["status"] == "PASS":
        try:
            checks.append(truth_row(truth, mesh, step, T, labels))
        except Exception as e:
            checks.append(row("truth", "FAIL", "%s: %s" % (type(e).__name__, e)))
    if set(labels) & set(T["informational_qualities"]):
        for c in checks:
            if c["status"] == "FAIL" and c["name"] in MEASURES:
                c["status"], c["detail"] = "INFO", c["detail"] + " (said, not judged: the mesh is too coarse for its limits)"
    return {"id": label, "mesh": mesh, "checks": checks, "seconds": round(time.time() - start, 2)}


def same_place(rotation, shift, diag):
    return np.allclose(rotation, np.eye(3), atol=1e-9) and float(np.abs(shift).max()) < 1e-9 * diag


def cad_job(job):
    """All the rows of a CAD part: on each mesh that belongs to it, or on the ones made from it here."""
    T, work = job["tolerances"], job["work"]
    rows = []
    truth = tb.load_truth(job["cad"])
    meshes = [(m["label"], m["path"], m["unit"], m["labels"], False) for m in job["meshes"]]
    for q in () if meshes else job["qualities"]:
        linear, angular = tb.QUALITIES[q]
        path = os.path.join(work, "%s.%s.stl" % (job["id"].replace("/", "__"), q))
        tb.mesh_shape(truth["shape"], linear * truth["diag"], angular)
        tb.write_stl(truth["shape"], path)
        meshes.append(("%s@%s" % (job["id"], q), path, "mm", (q,), True))
    for label, path, unit, labels, derived in meshes:
        part = truth
        try:
            rotation, shift, rms, _ = (None, None, 0.0, 0.0) if derived else tb.register(tb.read_binary_stl(path), truth)
            if rms > tb.FIT * truth["diag"]:
                part = None
            elif not derived and not same_place(rotation, shift, truth["diag"]):
                part = tb.load_truth(job["cad"], tb.trsf_of(rotation.T, -rotation.T @ shift))
        except tb.Refused:
            part = None  # an ASCII STL, or one that register cannot read: judged as a mesh alone
        r = one_mesh(label, path, unit, job["bin"], work, job["nurbs"], job["expect"], T, part, labels)
        if part is None:
            r["checks"].append(row("truth", "SKIP", "the mesh is not on the part (or is not a binary STL)"))
        r["of"] = job["id"]
        rows.append(r)
    return rows


def mesh_job(job):
    return [one_mesh(job["id"], job["mesh"], job["unit"], job["bin"], job["work"], job["nurbs"], job["expect"], job["tolerances"], None, job["labels"])]


def run_job(job):
    """The rows of a job; a crash is a row (ERROR), never the end of the run."""
    try:
        return cad_job(job) if job["cad"] else mesh_job(job)
    except Exception as e:  # noqa: BLE001
        return [{"id": job["id"], "mesh": job.get("mesh") or job["cad"], "checks": [row("convert", "FAIL", "%s: %s" % (type(e).__name__, e))], "seconds": 0.0}]


def expectation(tags):
    """(solids, voids) from the tags `solids=N` and `voids=N` of a model (the form `check_golden.py` reads; `solids:N` is accepted
    too), None where it says nothing."""
    found = {}
    for t in tags:
        key, _, number = t.replace("=", ":", 1).partition(":")
        if key in ("solids", "voids") and number.isdigit():
            found[key] = int(number)
    return found.get("solids"), found.get("voids")


def jobs_of(entries, patterns, which, a, T, work):
    """The jobs: a CAD part with the meshes that belong to it, and the meshes that belong to none."""
    cad = [e for e in entries if e.kind == "cad"]
    meshes = [e for e in entries if e.kind == "mesh"]
    owner = {}
    for e in meshes:
        of = [t[3:] for t in e.tags if t.startswith("of:")]
        owner[e.path] = next((c.id for c in cad if c.id in of or c.mesh == e.path), None)
    picked = {e.id for e in models_db.select(entries, patterns, set_=which)} if patterns or which else {e.id for e in entries}
    jobs = []
    for c in cad:
        mine = [e for e in meshes if owner[e.path] == c.id]
        if c.id in picked or any(e.id in picked for e in mine):
            jobs.append(dict(id=c.id, cad=str(c.path), mesh=None, meshes=[dict(label=e.id, path=str(e.path), unit=e.unit, labels=list(e.tags)) for e in mine],
                             qualities=a.qualities, expect=expectation(c.tags), bin=a.bin, work=work, nurbs=a.nurbs, tolerances=T))
    for e in meshes:
        if owner[e.path] is None and e.id in picked:
            jobs.append(dict(id=e.id, cad=None, mesh=str(e.path), unit=e.unit, labels=list(e.tags), expect=expectation(e.tags), bin=a.bin, work=work, nurbs=a.nurbs, tolerances=T))
    return jobs


def verdict(rows):
    """FAIL when a check of a row fails, else PASS."""
    return "FAIL" if any(c["status"] == "FAIL" for r in rows for c in r["checks"]) else "PASS"


def table(rows):
    """One line per mesh with a mark for each check (. PASS, F FAIL, i INFO, - SKIP or not made), then what failed."""
    mark = {"PASS": ".", "FAIL": "F", "INFO": "i", "SKIP": "-"}
    width = max([len(r["id"]) for r in rows] + [4])
    lines = ["%-*s  %s  seconds" % (width, "mesh", " ".join(c[:3] for c in COLUMNS))]
    for r in rows:
        by = {c["name"]: c["status"] for c in r["checks"]}
        lines.append("%-*s  %s  %7.1f  %s" % (width, r["id"], " ".join("%-3s" % mark.get(by.get(c), "-") for c in COLUMNS), r["seconds"],
                                              "FAIL" if "FAIL" in by.values() else "PASS"))
    for r in rows:
        for c in r["checks"]:
            if c["status"] == "FAIL":
                lines.append("  FAIL %s %s: %s" % (r["id"], c["name"], c["detail"]))
    return "\n".join(lines)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    models_db.add_arguments(ap)
    ap.add_argument("--bin", required=True, metavar="SOLIDIFY", help="the program: a built `solidify`")
    ap.add_argument("--nurbs", action="store_true", help="the opt-in mode (`convert --nurbs`)")
    ap.add_argument("--only", nargs="+", metavar="GLOB", help="only the models whose identifier matches one of these")
    ap.add_argument("--set", choices=("dev", "test"), dest="which", help="only the models of this half")
    ap.add_argument("--qualities", default="medium", help="the meshes made from a CAD part that has none (default medium; coarse, medium, fine)")
    ap.add_argument("--tolerances", metavar="FILE", help="tolerances that replace the ones of scripts/tolerances.json")
    ap.add_argument("--json", metavar="OUT", help="write every row and check")
    ap.add_argument("--jobs", type=int, default=1, help="models checked at a time (default 1)")
    ap.add_argument("--work", metavar="DIR", help="where the STEP files are written and kept (default: a temporary folder, removed at the end)")
    a = ap.parse_args(argv)
    if not HAVE_OCC:
        print("OpenCASCADE and numpy are not installed here (python3 -m venv venv && venv/bin/pip install cadquery-ocp numpy)", file=sys.stderr)
        return 2
    a.qualities = [q for q in a.qualities.split(",") if q]
    bad = [q for q in a.qualities if q not in tb.QUALITIES]
    if bad:
        ap.error("--qualities: %s is not one of %s" % (", ".join(bad), ", ".join(tb.QUALITIES)))
    if not os.path.isfile(a.bin) or not os.access(a.bin, os.X_OK):
        ap.error("--bin: %s is not a program" % a.bin)
    a.bin = os.path.abspath(a.bin)
    T = load_tolerances(a.tolerances)
    root, entries = models_db.load(a.models, a.refresh)
    work = os.path.abspath(a.work) if a.work else tempfile.mkdtemp(prefix="check-suite-")
    os.makedirs(work, exist_ok=True)
    try:
        jobs = jobs_of(entries, a.only, a.which, a, T, work)
        if not jobs:
            print("nothing to check in %s (%d models)" % (root, len(entries)), file=sys.stderr)
            return 2
        if a.jobs > 1:
            with concurrent.futures.ProcessPoolExecutor(max_workers=a.jobs) as pool:
                done = list(pool.map(run_job, jobs))
        else:
            done = [run_job(j) for j in jobs]
        rows = [r for part in done for r in part]
    finally:
        if not a.work:
            shutil.rmtree(work, ignore_errors=True)
    print(table(rows))
    result = verdict(rows)
    print("%s: %d meshes of %s, %d failing" % (result, len(rows), root, sum(verdict([r]) == "FAIL" for r in rows)))
    if a.json:
        with open(a.json, "w") as f:
            json.dump({"format": "solidify-check-suite", "version": 1, "bin": a.bin, "models": str(root), "nurbs": a.nurbs, "verdict": result,
                       "tolerances": T, "rows": rows}, f, indent=1)
            f.write("\n")
    return 1 if result == "FAIL" else 0


if __name__ == "__main__":
    sys.exit(main())
