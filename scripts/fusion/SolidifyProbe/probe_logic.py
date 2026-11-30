# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""The part of SolidifyProbe that needs no Autodesk Fusion: configuration, deterministic choice of the sample,
grouping of the results, progress lines, and the two reports (JSON and Markdown).

There is no `import adsk` here on purpose: scripts/test_fusion_probe_logic.py runs all of it on any machine.
Everything is in millimetres (the Fusion API speaks centimetres; the conversions are the four functions below,
and only SolidifyProbe.py calls them).
"""
import io
import json
import math
import os
import re
import time
import zlib

SCHEMA = "solidify-fusion-probe"
SCHEMA_VERSION = 1
SCRIPT_VERSION = "1.3"

# ---------------------------------------------------------------------------------------------- units


def cm_to_mm(x):
    return x * 10.0


def cm2_to_mm2(x):
    return x * 100.0


def cm3_to_mm3(x):
    return x * 1000.0


def mm_to_cm(x):
    return x / 10.0


# ---------------------------------------------------------------------------------------------- configuration

DEFAULTS = {
    "input_dir": "",  # empty: ask with a folder dialog
    "output_dir": "",  # empty: ~/SolidifyProbe
    "show_progress": True,  # false: no progress window (and no Cancel button), for a Fusion that refuses it
    "time_limit_s": 120,  # per model, from the end of the import (the scan counts, the import does not)
    "edges_per_class": 8,
    "faces_per_class": 4,
    "chamfer_mm": [1, 0.2, 0.05],
    "fillet_mm": [1, 0.2],
    "pull_mm": [0.1, -0.1],
    "min_edge_mm": 2.0,  # shorter edges are not sampled (a 1 mm chamfer on them says nothing)
    "min_angle_deg": 20.0,  # edges whose faces bend less are the inside of a curved surface, not an edge to chamfer
    "min_face_mm2": 4.0,
    "max_candidates_per_class": 60,  # how many edges of a class are looked at to find the sample
    "max_scan_edges": 20000,
    "max_scan_faces": 20000,
    "max_reopens": 3,  # how many times a model may be re-imported because a test left it dirty
    "slow_s": 10,  # a test that takes longer is slow: the other tests on the same face or edge are skipped (Fusion may hang on the next)
    "slow_max": 3,  # slow tests in a model after which the Press/Pull still to do in it are skipped (the edge tests come first and stay)
    "resume": None,  # an interrupted run of the same kit in the output folder: true resumes, false starts again, null (the default) asks
    "targets": "",  # per file (`files`): the targets file, relative to the folder of the STEP files; empty: `targets/NAME.json` if it exists
    "targets_only": None,  # per file: true tests only the targets; null: true if the targets come from `targets/NAME.json`, else false
    "files": {},  # {name prefix: {key: value}}: settings of the files whose name starts with the prefix (a kit that mixes tests)
}

# key: (kind, low, high); a "list" holds numbers whose absolute value lies in [low, high]
_SPEC = {
    "input_dir": ("str",),
    "output_dir": ("str",),
    "show_progress": ("bool",),
    "time_limit_s": ("num", 5, 3600),
    "edges_per_class": ("int", 0, 200),
    "faces_per_class": ("int", 0, 200),
    "chamfer_mm": ("list", 0.001, 100),
    "fillet_mm": ("list", 0.001, 100),
    "pull_mm": ("list", 0.001, 100),
    "min_edge_mm": ("num", 0, 10000),
    "min_angle_deg": ("num", 0, 90),
    "min_face_mm2": ("num", 0, 1000000),
    "max_candidates_per_class": ("int", 1, 10000),
    "max_scan_edges": ("int", 100, 1000000),
    "max_scan_faces": ("int", 100, 1000000),
    "max_reopens": ("int", 0, 50),
    "slow_s": ("num", 0.5, 3600),
    "slow_max": ("int", 1, 1000),
    "resume": ("bool",),
    "targets": ("str",),
    "targets_only": ("bool",),
}
_NULLABLE = ("resume", "targets_only")  # null is a value of its own: "ask" and "decide by where the targets come from"


def _is_number(v):
    return isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v)


def _check(key, value):
    if value is None and key in _NULLABLE:
        return None
    spec = _SPEC[key]
    kind = spec[0]
    if kind == "str":
        if not isinstance(value, str):
            raise ValueError("deve essere un testo")
        return value.strip()
    if kind == "bool":
        if not isinstance(value, bool):
            raise ValueError("deve essere true o false")
        return value
    if kind in ("num", "int"):
        if not _is_number(value) or (kind == "int" and int(value) != value):
            raise ValueError("deve essere un numero" + (" intero" if kind == "int" else ""))
        if not spec[1] <= value <= spec[2]:
            raise ValueError("deve stare tra %g e %g" % (spec[1], spec[2]))
        return int(value) if kind == "int" else value
    values = value if isinstance(value, list) else [value]
    if not all(_is_number(v) and spec[1] <= abs(v) <= spec[2] for v in values):
        raise ValueError("deve essere un elenco di numeri (in valore assoluto tra %g e %g)" % (spec[1], spec[2]))
    return list(values)


_NOT_PER_FILE = ("input_dir", "output_dir", "show_progress", "resume")


def _overrides(files, warnings):
    """The checked `files` of a config: {prefix: {key: value}}; a bad key or value is a warning and is left out."""
    out = {}
    for prefix, keys in (files if isinstance(files, dict) else {}).items():
        out[prefix] = {}
        for key, value in (keys if isinstance(keys, dict) else {}).items():
            try:
                if key not in _SPEC or key in _NOT_PER_FILE:
                    raise ValueError("no vale per un solo file")
                out[prefix][key] = _check(key, value)
            except ValueError as ex:
                warnings.append("config.json: files/%s/%s %s (ignorata)" % (prefix, key, ex))
    return out


def config_for_file(config, name):
    """`config` with the settings of the longest prefix in its `files` that the file name starts with (else `config` itself)."""
    best = max((p for p in config["files"] if name.startswith(p)), key=len, default=None)
    return config if best is None else dict(config, **config["files"][best])


def load_config(path):
    """(config, warnings): the defaults, overridden by the keys of the JSON file at `path` that make sense.
    A missing file is fine; a bad key or value is a warning and the default stays."""
    config = json.loads(json.dumps(DEFAULTS))
    warnings = []
    data = None
    if path and os.path.isfile(path):
        try:
            with io.open(path, encoding="utf-8-sig") as f:
                data = json.load(f)
            if not isinstance(data, dict):
                raise ValueError("non e' un oggetto JSON")
        except Exception as ex:  # a damaged config must not stop the run
            warnings.append("config.json non letto (%s): valori predefiniti" % ex)
            data = None
    for key, value in (data or {}).items():
        if key.startswith("_"):
            continue  # "_note" and the like
        if key == "files":
            config["files"] = _overrides(value, warnings)
            continue
        if key not in DEFAULTS:
            warnings.append("config.json: chiave sconosciuta '%s' (ignorata)" % key)
            continue
        try:
            config[key] = _check(key, value)
        except ValueError as ex:
            warnings.append("config.json: '%s' %s (resta %r)" % (key, ex, DEFAULTS[key]))
    for key in ("input_dir", "output_dir"):
        if config[key]:
            config[key] = os.path.expanduser(config[key])
    return config, warnings


def load_config_for(folder, path):
    """Like `load_config`, but a `config.json` inside `folder` (the one with the STEP files) replaces the one at `path`: a kit brings its own settings."""
    local = os.path.join(folder, "config.json")
    if not os.path.isfile(local):
        return load_config(path)
    config, warnings = load_config(local)
    return config, ["config.json della cartella dei file usato al posto di quello dello script"] + warnings


def default_output_dir():
    return os.path.join(os.path.expanduser("~"), "SolidifyProbe")


def list_step_files(folder):
    """The STEP files directly in `folder` (not in its subfolders), sorted by name without regard to case."""
    names = [n for n in os.listdir(folder) if n.lower().endswith((".step", ".stp")) and os.path.isfile(os.path.join(folder, n))]
    return [os.path.join(folder, n) for n in sorted(names, key=lambda n: (n.lower(), n))]


# ---------------------------------------------------------------------------------------------- targets

TARGETS_SCHEMA = "solidify-probe-targets"
# "any": the entity at the point whatever type Fusion gives it (it turns a B-spline that is a conic arc into an arc, an ellipse...); the report keeps both types
FACE_KINDS = ("plane", "cylinder", "cone", "torus", "sphere", "bspline", "other", "any")  # kit_targets.py writes "bspline" for a free-form face
EDGE_KINDS = ("line", "circle", "arc", "bspline", "other", "any")
# the names of the probe (surface and curve types of Fusion) -> the `kind` of a targets file; anything else is "other"
FACE_KIND_OF = {"piano": "plane", "cilindro": "cylinder", "cono": "cone", "toro": "torus", "sfera": "sphere", "nurbs": "bspline"}
EDGE_KIND_OF = {"line": "line", "circle": "circle", "arc": "arc", "nurbs": "bspline", "polyline": "bspline"}
CLASS_OF_KIND = {"plane": "piano", "cylinder": "cilindro", "cone": "cono", "torus": "toro", "sphere": "sfera", "other": "altro", "line": "segmento", "circle": "cerchio", "arc": "arco", "bspline": "nurbs", "any": "altro"}


def targets_path(name, cfg, input_dir):
    """(path relative to the folder of the STEP files, source) of the targets of a model: the file that its `files` entry names
    ("config"), else `targets/NAME.json` if it exists there ("convenzione"), else (None, None)."""
    if cfg["targets"]:
        return cfg["targets"], "config"
    rel = "targets/" + os.path.splitext(name)[0] + ".json"
    return (rel, "convenzione") if os.path.isfile(os.path.join(input_dir, rel)) else (None, None)


def _point(value):
    return isinstance(value, list) and len(value) == 3 and all(_is_number(v) for v in value)


def load_targets(path):
    """({"faces": [...], "edges": [...]}, notes) of a targets file (the format is in doc/building.md, "Fusion probe"); every entry is
    {"point_mm", "kind", "area_mm2" or "length_mm" (or None), "why"}. Raises ValueError with the reason if the file cannot be used
    at all; an entry that is not valid is left out and noted."""
    try:
        with io.open(path, encoding="utf-8-sig") as f:
            data = json.load(f)
    except (OSError, ValueError) as ex:
        raise ValueError("non si legge (%s)" % ex)
    if not isinstance(data, dict) or data.get("schema") != TARGETS_SCHEMA or data.get("version") != 1:
        raise ValueError("non e' un file di bersagli (schema %s, versione 1)" % TARGETS_SCHEMA)
    if data.get("frame", "step") != "step":
        raise ValueError("le coordinate non sono quelle del file STEP (frame %r)" % data["frame"])
    found, notes = {"faces": [], "edges": []}, []
    for key, point_key, kinds, size_key in (("faces", "point_mm", FACE_KINDS, "area_mm2"), ("edges", "mid_mm", EDGE_KINDS, "length_mm")):
        entries = data.get(key, [])
        if not isinstance(entries, list):
            notes.append("%s non e' un elenco (ignorato)" % key)
            continue
        for i, e in enumerate(entries):
            size = e.get(size_key) if isinstance(e, dict) else None
            if not (isinstance(e, dict) and _point(e.get(point_key)) and e.get("kind") in kinds and (size is None or (_is_number(size) and size > 0))):
                notes.append("%s[%d] non valido (ignorato)" % (key, i))
                continue
            found[key].append({"point_mm": [float(v) for v in e[point_key]], "kind": e["kind"], size_key: size, "why": clip(str(e.get("why", "")), 200)})
    return found, notes[:5]


def testable(rec):
    """False for a target that has nothing to try: not found, or found on an edge that cannot take the test."""
    t = rec.get("target")
    return not t or (t.get("found") and not t.get("unfit"))


# ---------------------------------------------------------------------------------------------- slow tests and blocks

HANG_TEXT = "Fusion non ha risposto (blocco): chiuso a mano o dal controllo esterno"


def is_slow(test, slow_s):
    """A test that hung, or took longer than `slow_s` seconds (a skipped one took none)."""
    return bool(test.get("hang")) or (test.get("seconds") or 0) > slow_s


def skip_reason(model_recs, rec, op, slow_s, slow_max):
    """Why the test `op` of the target `rec` is not tried, or None. The tests of the other targets are in `model_recs`: another test
    of the same target already slow ("lenta"); `slow_max` slow tests in the model and a Press/Pull to do ("modello lento")."""
    if any(is_slow(t, slow_s) for t in rec["tests"].values()):
        return "lenta"
    if op["kind"] == "pull" and sum(is_slow(t, slow_s) for r in model_recs for t in r["tests"].values()) >= slow_max:
        return "modello lento"
    return None


def read_log(path):
    """The events of a progress file in order; a line that does not parse (the last one, cut by a crash) is left out."""
    events = []
    try:
        with io.open(path, encoding="utf-8", errors="replace") as f:
            for line in f:
                try:
                    event = json.loads(line)
                except ValueError:
                    continue
                if isinstance(event, dict):
                    events.append(event)
    except OSError:
        pass
    return events


def find_unfinished(output_dir, input_dir, files):
    """(report, events) of a run of this kit that did not finish and lies in `output_dir`, else None: the report says `in_corso`,
    has models, and was made for the same folder and the same files, each of the size it had then (a file replaced after the block
    by another of the same name would mix old results and new)."""
    names = [os.path.basename(f) for f in files]
    try:
        with io.open(os.path.join(output_dir, "fusion_report.json"), encoding="utf-8") as f:
            report = json.load(f)
        sizes = {os.path.basename(f): os.path.getsize(f) for f in files}
    except (OSError, ValueError):
        return None
    if not isinstance(report, dict):
        return None
    where = lambda path: os.path.normcase(os.path.normpath(str(path)))
    if not (report.get("schema") == SCHEMA and report.get("status") == "in_corso" and report.get("models") and report.get("files") == names and where(report.get("input_dir", "")) == where(input_dir)):
        return None
    if any(m.get("bytes") != sizes.get(m.get("file")) for m in report["models"]):
        return None
    return report, read_log(os.path.join(output_dir, "fusion_progress.jsonl"))


def set_aside(output_dir, now):
    """A new run over the report of a run that did not finish (another kit, `resume` false, the answer No) must not wipe it: the
    report, its markdown and its progress file are renamed to `NAME.old-YYYYMMDD-HHMMSS` (a number after it if that is taken).
    Returns the new names, or a note for a file that would not move; [] if the folder holds no unfinished report."""
    try:
        with io.open(os.path.join(output_dir, "fusion_report.json"), encoding="utf-8") as f:
            report = json.load(f)
    except (OSError, ValueError):
        return []
    if not isinstance(report, dict) or report.get("status") != "in_corso":
        return []
    paths = [p for p in (os.path.join(output_dir, n) for n in ("fusion_report.json", "fusion_report.md", "fusion_progress.jsonl")) if os.path.exists(p)]
    suffix, k = ".old-" + time.strftime("%Y%m%d-%H%M%S", time.localtime(now)), 1
    while any(os.path.exists(p + suffix) for p in paths):
        k += 1
        suffix = ".old-%s-%d" % (time.strftime("%Y%m%d-%H%M%S", time.localtime(now)), k)
    moved = []
    for path in paths:
        try:
            os.replace(path, path + suffix)
            moved.append(os.path.basename(path) + suffix)
        except OSError as ex:  # the new run will write over it: say so
            moved.append("%s: NON spostato (%s)" % (os.path.basename(path), ex))
    return moved


def interruption(report, events, now):
    """Where an unfinished run stopped, for the model that was in progress (None if none was): {"model", "where" (the last event),
    "op" and "target" (None unless the last thing was the start of a test), "seconds" (from that start to the line of the outside
    control, `watchdog_kill`, or else to `now`: then it includes the wait), "by" ("watchdog" or "manuale")}."""
    model = next((m for m in reversed(report["models"]) if m.get("status") == "in_corso"), None)
    if model is None:
        return None
    tail, kill = list(events), None
    while tail and tail[-1].get("event") == "watchdog_kill":
        kill = tail.pop()
    last = tail[-1] if tail else {}
    stop = {"model": model["file"], "where": last.get("event"), "op": None, "target": None, "seconds": None, "by": "watchdog" if kill else "manuale"}
    if last.get("event") == "op_start" and last.get("model") == model["file"]:
        stop.update(op=last.get("op"), target=last.get("target"))
        end = kill.get("wall") if kill else now
        if isinstance(end, (int, float)) and isinstance(last.get("wall"), (int, float)):
            stop["seconds"] = round(max(0.0, end - last["wall"]), 1)
    return stop


# ---------------------------------------------------------------------------------------------- operations

EDGE_CLASSES = ("cerchio", "arco", "segmento", "nurbs", "polilinea")
FACE_CLASSES = ("cilindro", "piano")
CLASS_LABEL = {
    "cerchio": "cerchio intero",
    "arco": "arco",
    "segmento": "segmento tra facce piane",
    "nurbs": "curva NURBS",
    "polilinea": "polilinea (NURBS di grado 1)",
    "cilindro": "faccia cilindrica",
    "piano": "faccia piana",
    "bersaglio": "bersagli del kit",
}


def op_id(kind, size, tangent=True):
    """chamfer1, fillet0.2, chamfer1_single (without the tangent chain), pull+0.1, pull-0.1."""
    if kind == "pull":
        return "pull%+g" % size
    return "%s%g%s" % (kind, size, "" if tangent else "_single")


def edge_ops(config):
    """The tests of one edge, in the order they are tried (chamfer and fillet alternate, so that a model cut short
    by the time limit still has the 1 mm ones): [{"id", "kind", "size_mm", "tangent"}]."""
    ch, fi = config["chamfer_mm"], config["fillet_mm"]
    order = []
    for i in range(max(len(ch), len(fi))):
        if i < len(ch):
            order.append(("chamfer", ch[i], True))
        if i < len(fi):
            order.append(("fillet", fi[i], True))
    if ch:
        order.append(("chamfer", ch[0], False))
    return [{"id": op_id(k, s, t), "kind": k, "size_mm": s, "tangent": t} for k, s, t in order]


def face_ops(config):
    return [{"id": op_id("pull", d), "kind": "pull", "size_mm": d, "tangent": False} for d in config["pull_mm"]]


# ---------------------------------------------------------------------------------------------- classification and sample


def edge_class(curve, degree=None):
    """The class of an edge from the name of its curve ('line', 'arc', 'circle', 'nurbs', 'polyline', other) and,
    for a NURBS curve, its degree."""
    if curve == "circle":
        return "cerchio"
    if curve == "arc":
        return "arco"
    if curve == "line":
        return "segmento"
    if curve == "polyline" or (curve == "nurbs" and degree == 1):
        return "polilinea"
    if curve == "nurbs":
        return "nurbs"
    return "altro"


def edge_key(point_mm, length_mm):
    return "%.3f,%.3f,%.3f,%.3f" % (point_mm[0], point_mm[1], point_mm[2], length_mm)


def sample_order(items, key_of):
    """The items in a fixed, scattered order that depends only on their key (CRC32 of the key text): the same
    model gives the same sample on every run, whatever order Fusion lists the edges in, and no random numbers."""
    keyed = [(zlib.crc32(key_of(it).encode("utf-8")) & 0xFFFFFFFF, key_of(it), n, it) for n, it in enumerate(items)]
    return [it for _, _, _, it in sorted(keyed, key=lambda t: t[:3])]


def dihedral_deviation_deg(n1, n2):
    """The angle between the lines of two face normals, 0 to 90 degrees (0 is a flat or smooth join, 90 a corner)."""
    dot = sum(a * b for a, b in zip(n1, n2))
    norm = math.sqrt(sum(a * a for a in n1)) * math.sqrt(sum(b * b for b in n2))
    if norm == 0:
        return None
    angle = math.degrees(math.acos(max(-1.0, min(1.0, dot / norm))))
    return min(angle, 180.0 - angle)


def circle_fit(center, normal, origin, axis, plane):
    """How a circle sits on the face next to it, in mm and degrees: the distance of its centre from the plane (or
    from the axis of the cylinder or cone) and the angle between its axis and the plane's normal (or the axis).
    Both are 0 when the circle lies on the surface as a CAD would have made it (hypothesis H2 of the notes)."""
    off = [c - o for c, o in zip(center, origin)]
    la = math.sqrt(sum(a * a for a in axis))
    ln = math.sqrt(sum(a * a for a in normal))
    if la == 0 or ln == 0:
        return None
    u = [a / la for a in axis]
    along = sum(a * b for a, b in zip(off, u))
    if plane:
        dist = abs(along)
    else:
        dist = math.sqrt(max(0.0, sum(a * a for a in off) - along * along))
    cos = abs(sum(a * b for a, b in zip(normal, u))) / ln
    tilt = math.degrees(math.acos(max(-1.0, min(1.0, cos))))
    return {"offset_mm": round(dist, 7), "tilt_deg": round(tilt, 6)}


def same_place(ref_length, ref_point, length, point, tol_mm=1e-3):
    """True if an edge of this length with this sample point is the one the reference describes."""
    return abs(length - ref_length) <= tol_mm and math.dist(point, ref_point) <= tol_mm


def find_again(ref_length, ref_point, candidates, tol_mm=1e-3):
    """Among candidates [(index, length_mm, point_mm)] the index of the one `same_place` as the reference
    (the nearest if several), or None. Used when the model came back from a rollback with another order."""
    best, best_d = None, None
    for index, length, point in candidates:
        if abs(length - ref_length) <= tol_mm:
            d = math.dist(point, ref_point)
            if d <= tol_mm and (best_d is None or d < best_d):
                best, best_d = index, d
    return best


# ---------------------------------------------------------------------------------------------- statistics

_BINS = (("1", 1, 1), ("2", 2, 2), ("3", 3, 3), ("4-9", 4, 9), ("10-99", 10, 99), ("100+", 100, None))


def chain_histogram(chain_sizes):
    """chain_sizes: the size of every tangent chain, once each. The count of chains and of edges in each bin of size
    (1, 2, 3, 4-9, 10-99, 100+), the longest chain, and the share of edges in a chain of more than 3 (a chain
    that Fusion's chamfer would take whole, and that the notes call 'not clean')."""
    chains = {name: 0 for name, _, _ in _BINS}
    edges = dict(chains)
    for size in chain_sizes:
        for name, low, high in _BINS:
            if size >= low and (high is None or size <= high):
                chains[name] += 1
                edges[name] += size
                break
    total = sum(chain_sizes)
    long_edges = sum(s for s in chain_sizes if s > 3)
    return {
        "chains": len(chain_sizes),
        "edges": total,
        "longest": max(chain_sizes) if chain_sizes else 0,
        "chains_by_size": chains,
        "edges_by_chain_size": edges,
        "edges_in_chains_over_3_pct": round(100.0 * long_edges / total, 1) if total else 0.0,
    }


def normalize_error(text):
    """The text of an error with its numbers and spaces flattened, to count the same error as one."""
    return re.sub(r"\s+", " ", re.sub(r"\d+(?:\.\d+)?", "#", text or "")).strip()


def clip(text, n=600):
    text = text if isinstance(text, str) else str(text)
    return text if len(text) <= n else text[: n - 3] + "..."


def top_errors(texts, n=3):
    """[(example text, how many)] of the n most frequent errors, equal ones counted after `normalize_error`."""
    counts, first = {}, {}
    for text in texts:
        k = normalize_error(text)
        counts[k] = counts.get(k, 0) + 1
        first.setdefault(k, text)
    ranked = sorted(counts.items(), key=lambda kv: (-kv[1], kv[0]))
    return [(first[k], c) for k, c in ranked[:n]]


def volume_restored(before, after, rel=1e-6, abs_mm3=1e-6):
    """True if the measure of the body after the undo is the one before: the same number of faces and edges and the
    same volume and area (the counts catch what the volume is too coarse for)."""
    if before is None or after is None:
        return False
    if before["faces"] != after["faces"] or before["edges"] != after["edges"] or before["solid"] != after["solid"]:
        return False
    for key in ("volume_mm3", "area_mm2"):
        if abs(after[key] - before[key]) > rel * abs(before[key]) + abs_mm3:
            return False
    return True


def pull_ratio(delta_mm3, area_mm2, distance_mm):
    """How much of the volume that a push/pull of `distance_mm` on a face of `area_mm2` should add (area times
    distance) was actually added: about 1 for a flat face, whatever the sign convention."""
    expected = area_mm2 * distance_mm
    return None if expected == 0 or delta_mm3 is None else round(delta_mm3 / expected, 4)


def tests_of(record):
    return record.get("tests", {})


def summarize_model(model):
    """From the sampled edges and faces of a model: by class and operation how many were tried and how many worked,
    the 3 most frequent error texts, and the counts that say how far the run got. A skipped test (a slow face) is neither tried nor
    not run; the targets of the kit are one class of their own, "bersaglio", so that they do not mix with the random sample."""
    by_class = {}
    errors = []
    tried = ok = script_errors = dirty = hangs = skipped = 0
    for rec in model.get("sample", {}).get("edges", []) + model.get("sample", {}).get("faces", []):
        cell = by_class.setdefault("bersaglio" if rec.get("target") else rec["class"], {})
        for oid, t in tests_of(rec).items():
            if t.get("skipped"):
                skipped += 1
                continue
            c = cell.setdefault(oid, {"tried": 0, "ok": 0})
            c["tried"] += 1
            tried += 1
            if t.get("script_error"):
                script_errors += 1
            if t.get("dirty"):
                dirty += 1
            if t.get("hang"):
                hangs += 1
            if t.get("ok"):
                c["ok"] += 1
                ok += 1
            else:
                errors.append(t.get("error") or t.get("message") or t.get("script_error") or "(nessun testo)")
    planned = model.get("sample", {}).get("planned_tests", 0)
    return {
        "by_class": by_class,
        "tried": tried,
        "ok": ok,
        "planned": planned,
        "not_run": max(0, planned - tried - skipped),
        "skipped": skipped,
        "hangs": hangs,
        "script_errors": script_errors,
        "dirty": dirty,
        "top_errors": [{"text": t, "count": c} for t, c in top_errors(errors)],
    }


# ---------------------------------------------------------------------------------------------- time, progress, files


class Deadline:
    """A time limit on a clock that tests can fake."""

    def __init__(self, seconds, clock=time.monotonic):
        self.clock, self.end = clock, clock() + seconds

    def expired(self):
        return self.clock() >= self.end


class ProgressLog:
    """JSON lines, one per event, flushed at once: after a crash or a hang the last line says what Fusion was doing."""

    def __init__(self, path, clock=time.monotonic, wall=None, append=False, offset=0.0):
        """`wall` (a clock of real time, e.g. time.time) adds the key "wall" to every line: the outside control and a resumed run
        measure a block with it. `append`: go on with the file of an interrupted run, its `t` going on from `offset`."""
        self.clock, self.wall, self.start = clock, wall, clock() - offset
        self.file = io.open(path, "a" if append else "w", encoding="utf-8")
        if append:
            self.file.write("\n")  # the last line of a run that died may be cut: do not glue the first of ours to it

    def write(self, event, **fields):
        line = {"t": round(self.clock() - self.start, 3), "event": event}
        if self.wall:
            line["wall"] = round(self.wall(), 1)
        line.update(fields)
        self.file.write(json.dumps(line, ensure_ascii=False) + "\n")
        self.file.flush()

    def close(self):
        self.file.close()


def atomic_write(path, text, tries=3, wait=0.2, sleep=time.sleep):
    """Write the file whole or not at all (the old report stays if the process dies in the middle). On Windows the rename can fail
    for a moment (a preview, the antivirus, a sync client has the file): `tries` times with `wait` seconds between, then the error."""
    tmp = path + ".tmp"
    with io.open(tmp, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)
    for attempt in range(tries):
        try:
            os.replace(tmp, path)
            return
        except OSError:
            if attempt == tries - 1:
                raise
            sleep(wait)


# ---------------------------------------------------------------------------------------------- reports


def new_report(config, config_warnings, fusion_version, os_name, python_version, input_dir, output_dir, files, started):
    return {
        "schema": SCHEMA,
        "schema_version": SCHEMA_VERSION,
        "script_version": SCRIPT_VERSION,
        "started": started,
        "finished": None,
        "status": "in_corso",
        "status_note": "",
        "fusion_version": fusion_version,
        "os": os_name,
        "python": python_version,
        "units": "lunghezze in mm, aree in mm2, volumi in mm3 (l'API di Fusion usa i cm: lo script converte)",
        "input_dir": input_dir,
        "output_dir": output_dir,
        "files": [os.path.basename(f) for f in files],
        "config": config,
        "config_warnings": config_warnings,
        "control": None,
        "progress_note": "",  # why the progress window is off, if it is
        "hangs": [],  # the tests that Fusion did not return from, found when the run resumed: {"model", "op", "target", "seconds", "by"}
        "models": [],
    }


def report_status(report, cancelled=False, script_error=None):
    """'completo', 'parziale' (a model cut short or failed to import), 'interrotto' (the user cancelled) or
    'errore_script' (the control failed or the script itself broke), with a note that says why."""
    if script_error:
        return "errore_script", script_error
    if cancelled:
        return "interrotto", "interrotto dall'utente: il rapporto contiene quello che era finito"
    notes = []
    for m in report["models"]:
        if m.get("status") not in ("ok",):
            notes.append("%s: %s" % (m["file"], m.get("status")))
    return ("completo", "") if not notes else ("parziale", "; ".join(notes))


def render_json(report):
    return json.dumps(report, ensure_ascii=False, indent=1) + "\n"


def _n(x, digits=3):
    if x is None:
        return "-"
    if isinstance(x, float):
        return ("%." + str(digits) + "f") % x
    return str(x)


def _cell(by_class, cls, oid):
    c = by_class.get(cls, {}).get(oid)
    return "-" if not c else "%d/%d" % (c["ok"], c["tried"])


def _md_text(text):
    return clip(text, 160).replace("|", "/").replace("\n", " ")


def render_markdown(report):
    """A page for a person: how the run went, one line per model, and per model a table of tried/worked by edge class and
    operation, the faces by type and the 3 most frequent errors."""
    out = []
    w = out.append
    w("# Rapporto SolidifyProbe")
    w("")
    w("Fusion %s, %s, %s. Lunghezze in mm. Script %s, schema %d." % (report["fusion_version"], report["os"], report["started"], report["script_version"], report["schema_version"]))
    w("")
    w("**Stato: %s**%s" % (report["status"], (" - " + clip(report["status_note"], 400)) if report["status_note"] else ""))
    if report.get("progress_note"):
        w("")
        w(report["progress_note"])
    if report.get("set_aside"):
        w("")
        w("Una prova interrotta che stava in questa cartella e' stata messa da parte, non cancellata: " + ", ".join("`%s`" % n for n in report["set_aside"]) + ".")
    if report.get("hangs"):
        w("")
        w("**BLOCCHI DI FUSION: %d.** Fusion non ha risposto durante una prova e la corsa e' stata ripresa (la prova rimasta a meta' e' un risultato `hang`; il tempo e' fino alla chiusura di Fusion, o fino alla ripresa se e' stato chiuso a mano):" % len(report["hangs"]))
        for h in report["hangs"]:
            w("- `%s`: %s" % (h["model"], ("prova %s su %s, %s s, %s" % (h["op"], h["target"], _n(h.get("seconds"), 0), h.get("by"))) if h.get("op") else "fermo fuori da una prova (ultimo evento: %s), il resto del modello e' saltato" % h.get("where")))
    ctl = report.get("control")
    if ctl:
        w("")
        w("Controllo dello script (blocco con foro, prima dei modelli): **%s**. %s" % ("riuscito" if ctl.get("ok") else "FALLITO", clip(ctl.get("note", ""), 400)))
    for warn in report.get("config_warnings", []):
        w("")
        w("Avviso di configurazione: " + warn)
    models = report["models"]
    if models:
        ops_e = [o["id"] for o in edge_ops(report["config"])]
        ops_f = [o["id"] for o in face_ops(report["config"])]
        w("")
        w("## Riepilogo")
        w("")
        with_targets = any(m.get("targets") for m in models)  # the column exists only for a kit with targets
        w("| modello | importazione | corpi | volume mm3 | facce | spigoli | prove riuscite/provate | non eseguite | errori dello script |" + (" bersagli trovati/totali |" if with_targets else ""))
        w("|---|---|---|---|---|---|---|---|---|" + ("---|" if with_targets else ""))
        for m in models:
            imp, geo, s = m.get("import", {}), m.get("geometry", {}), m.get("summary", {})
            t = m.get("targets") or {}
            w(
                "| %s | %s | %s | %s | %s | %s | %s | %s | %s |%s"
                % (
                    m["file"],
                    ("ok %.1f s" % imp["seconds"] if imp.get("ok") else "ERRORE") if imp else "in corso",
                    _n(imp.get("bodies")),
                    _n(imp.get("volume_mm3")),
                    _n(geo.get("faces_total")),
                    _n(geo.get("edges_total")),
                    "%s/%s" % (s.get("ok", 0), s.get("tried", 0)),
                    s.get("not_run", 0),
                    s.get("script_errors", 0),
                    (" %s/%s |" % (t.get("found", "-"), t.get("total", "-"))) if with_targets else "",
                )
            )
        for m in models:
            imp, geo, s = m.get("import", {}), m.get("geometry", {}), m.get("summary", {})
            w("")
            w("## %s - %s" % (m["file"], m["status"] + (": " + m["partial_reason"] if m.get("partial_reason") else "")))
            w("")
            if not imp:
                w("In corso quando il rapporto e' stato scritto.")
                continue
            if not imp.get("ok"):
                w("Importazione fallita (%.1f s): `%s`" % (imp.get("seconds", 0), _md_text(imp.get("error") or "")))
                if imp.get("last_error"):
                    w("")
                    w("getLastError: `%s`" % _md_text(str(imp["last_error"])))
                continue
            box = imp.get("bbox_mm")
            w(
                "Importato in %.1f s, unita' del documento %s. Corpi %s (solidi %s), volume %s mm3, area %s mm2%s."
                % (imp["seconds"], imp.get("units", "?"), imp.get("bodies"), imp.get("solids"), _n(imp.get("volume_mm3")), _n(imp.get("area_mm2")), (", ingombro %s x %s x %s mm" % tuple(_n(b - a, 2) for a, b in zip(box["min"], box["max"]))) if box else "")
            )
            for b in imp.get("body_list", []):
                if b.get("unreadable"):
                    w("")
                    w("Corpo `%s` illeggibile: %s. getLastError: %s." % (_md_text(str(b["name"])), "; ".join("%s = %s" % (k, _md_text(str(v))) for k, v in b["unreadable"].items()), _md_text(str(imp.get("last_error")))))
            if imp.get("warnings"):
                w("")
                w("Avvisi dopo l'importazione: " + "; ".join(_md_text(x) for x in imp["warnings"][:5]))
            by_type = geo.get("faces_by_type", {})
            w("")
            w("Facce: %s. Facce con 3 spigoli o meno: %s. Spigoli: %s." % (", ".join("%s %d" % (k, v["count"]) for k, v in by_type.items()) or "-", _n(geo.get("faces_le3_edges")), ", ".join("%s %d" % (k, v) for k, v in geo.get("edges_by_class", {}).items()) or "-"))
            ch = geo.get("chains")
            if ch:
                w("")
                w("Catene tangenti di spigoli (numero di catene per lunghezza): %s; la piu' lunga %d; spigoli in catene di piu' di 3: %s%%." % (", ".join("%s: %d" % (k, v) for k, v in ch["chains_by_size"].items() if v), ch["longest"], ch["edges_in_chains_over_3_pct"]))
            if geo.get("scan_note"):
                w("")
                w("Nota: " + geo["scan_note"])
            t = m.get("targets")
            if t:
                w("")
                w(
                    "Bersagli (da %s, `%s`%s): %s%s"
                    % (t["source"], t["path"], ", solo i bersagli" if t.get("only") else ", piu' il campione a caso", ("trovati %d su %d" % (t["found"], t["total"])) if "found" in t else "NON USATI: " + _md_text(t.get("error", "")), ("; " + _md_text("; ".join(t["notes"]))) if t.get("notes") else "")
                )
            by_class = s.get("by_class", {})
            if by_class:
                w("")
                w("Prove riuscite/provate. Smussi e raccordi sono sulla catena tangente intera, `_single` solo sullo spigolo.")
                w("")
                w("| classe | " + " | ".join(ops_e) + " |")
                w("|---|" + "---|" * len(ops_e))
                for cls in EDGE_CLASSES + ("bersaglio",):
                    if cls in by_class and (cls != "bersaglio" or any(o in by_class[cls] for o in ops_e)):
                        w("| %s | " % CLASS_LABEL[cls] + " | ".join(_cell(by_class, cls, o) for o in ops_e) + " |")
                if any(c in by_class for c in FACE_CLASSES) or any(o in by_class.get("bersaglio", {}) for o in ops_f):
                    w("")
                    w("| facce (premi/tira) | " + " | ".join(ops_f) + " |")
                    w("|---|" + "---|" * len(ops_f))
                    for cls in FACE_CLASSES + ("bersaglio",):
                        if cls in by_class and (cls != "bersaglio" or any(o in by_class[cls] for o in ops_f)):
                            w("| %s | " % CLASS_LABEL[cls] + " | ".join(_cell(by_class, cls, o) for o in ops_f) + " |")
            if s.get("top_errors"):
                w("")
                w("Errori piu' frequenti:")
                for i, e in enumerate(s["top_errors"], 1):
                    w("%d. (%d volte) `%s`" % (i, e["count"], _md_text(e["text"])))
            if s.get("dirty"):
                w("")
                w("Attenzione: %d prove hanno lasciato il modello sporco (volume non tornato quello di prima)." % s["dirty"])
            if s.get("script_errors"):
                w("")
                w("ATTENZIONE: %d prove sono finite con un errore dello script, non di Fusion: vedere il JSON." % s["script_errors"])
            if s.get("hangs"):
                w("")
                w("Prove senza risposta di Fusion (blocco): %d." % s["hangs"])
            if s.get("skipped"):
                w("")
                w("Prove saltate perche' lente (`skipped`): %d. Vedi `slow_s` e `slow_max` in config.json." % s["skipped"])
            if s.get("not_run"):
                w("")
                w("Prove non eseguite per il limite di tempo: %d su %d." % (s["not_run"], s["planned"]))
    w("")
    return "\n".join(out)
