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
SCRIPT_VERSION = "1.6"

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
    "op_budget_s": 240,  # per file and per operation: the seconds (blocks not counted) after which the same operation is skipped in that file; it replaces `slow_max` of 1.4, which cut a whole file after 3 slow tests
    "resume": None,  # an interrupted run of the same kit in the output folder: true resumes, false starts again, null (the default) asks
    "targets": "",  # per file (`files`): the targets file, relative to the folder of the STEP files; empty: `targets/NAME.json` if it exists
    "targets_only": None,  # per file: true tests only the targets; null: true if the targets come from `targets/NAME.json`, else false
    "survey": [],  # the checks that only read the model (SURVEY_CHECKS), each of its own: none is the 1.3 run
    "survey_limit_s": 900,  # per model: the survey is cut at this (a check that Fusion does not return from is the watch's, `slow_s` does not reach it)
    "chains_limit_s": 300,  # per file: the check `chains` stops here and keeps what it has, said as `partial` (Fusion's own call cannot be interrupted: a single call that takes longer is the watch's)
    "chains_check_every": 20,  # `chains`: a face of a chain that an earlier list already gave is not asked (the list is the whole chain: 10,000 faces of round 9); every this-many-th is asked and compared; 0 asks all
    "survey_sample": 8,  # faces projected on a sketch by the check `projection`
    "hausdorff_points": 200,  # points of each body measured against the other by `hausdorff` (vertices and points of faces spread by area)
    "pair": "",  # per file (`files`): the file of the same part to import next to this one for the checks that need two (the original CAD), relative to the kit
    "battery": [],  # the operations of the battery (BATTERY), each on a sample of the targets (the faces) or on the whole body
    "battery_targets": 8,  # faces of the plan that get the battery of faces
    "battery_big_faces": 5000,  # a body with more faces than this gets `battery_targets_big` of them: a new operation may block Fusion and the bigger the file the later
    "battery_targets_big": 2,
    "shell_mm": [0.5],  # wall of the shell that removes the face (mm)
    "shell_chain": [True],  # the shell takes the tangent chain of the face with it (true: the call of 1.5); false is the test of the face alone, `shell0.5_single`; both: both tests
    "draft_deg": [2],  # draft angle on a face, pulled along the world axis most parallel to the face (degrees)
    "move_mm": [1, -1],  # distance that a flat face is moved along its normal (mm)
    "battery_v2": False,  # shell and draft with the calls of 1.5 (not tried in Fusion); the 1.4 ones failed on the original too and are not run; `move_face` is never run (parametric design moves bodies only)
    "fillet_skip_after_chamfer_fail": False,  # a fillet on an edge shorter than its radius, sharper than 60 degrees, where every chamfer failed, is skipped (and the single chamfer comes before the fillet)
    "files": {},  # {name prefix: {key: value}}: settings of the files whose name starts with the prefix (a kit that mixes tests)
}

# the checks of the survey in the order they run: the most precious first, so that a block loses the least (`booleans`, `interference`, `hausdorff` need `pair`)
SURVEY_CHECKS = ("census", "chains", "physical", "booleans", "interference", "hausdorff", "roundtrip", "sections", "projection")
BATTERY_FACE = ("shell", "draft", "split_face", "hole", "move_face")  # on a face of the plan
BATTERY_BODY = ("scale", "mirror", "split_body", "combine_cut", "combine_join", "combine_intersect")  # on the main body
BATTERY = BATTERY_FACE + BATTERY_BODY
PLANE_ONLY = ("shell", "draft", "hole", "move_face")  # a cylinder has no single normal to remove, draft, drill or move along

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
    "op_budget_s": ("num", 5, 86400),
    "resume": ("bool",),
    "targets": ("str",),
    "targets_only": ("bool",),
    "survey": ("names", SURVEY_CHECKS),
    "survey_limit_s": ("num", 5, 86400),
    "survey_sample": ("int", 0, 200),
    "chains_limit_s": ("num", 5, 86400),
    "chains_check_every": ("int", 0, 100000),
    "hausdorff_points": ("int", 0, 100000),
    "pair": ("str",),
    "battery": ("names", BATTERY),
    "battery_targets": ("int", 0, 200),
    "battery_big_faces": ("int", 0, 10000000),
    "battery_targets_big": ("int", 0, 200),
    "shell_mm": ("list", 0.001, 100),
    "shell_chain": ("bools",),
    "draft_deg": ("list", 0.01, 45),
    "move_mm": ("list", 0.001, 100),
    "battery_v2": ("bool",),
    "fillet_skip_after_chamfer_fail": ("bool",),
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
    if kind == "names":  # a list of names of `spec[1]`, kept in the order of `spec[1]` (the order the checks run in)
        names = value if isinstance(value, list) else [value]
        if not all(n in spec[1] for n in names):
            raise ValueError("deve essere un elenco di nomi tra: " + ", ".join(spec[1]))
        return [n for n in spec[1] if n in names]
    if kind == "bool":
        if not isinstance(value, bool):
            raise ValueError("deve essere true o false")
        return value
    if kind == "bools":  # a list of true and false, kept in that order (true first)
        values = value if isinstance(value, list) else [value]
        if not values or not all(isinstance(v, bool) for v in values):
            raise ValueError("deve essere true, false o un elenco dei due")
        return [v for v in (True, False) if v in values]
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


def skip_reason(model_recs, rec, op, slow_s, op_budget_s):
    """Why the test `op` of the target `rec` is not tried, or None. The tests of the other targets are in `model_recs`: another test of the same
    target already slow ("lenta"); or the same operation has already used `op_budget_s` seconds in this file ("tetto di tempo"). The budget is
    per (file, operation), so a slow operation does not cut the others and an original and ours get the same seconds; a block is not counted
    (its seconds include the wait for a person)."""
    if any(is_slow(t, slow_s) for t in rec["tests"].values()):
        return "lenta"
    if sum((t.get("seconds") or 0) for r in model_recs for oid, t in r["tests"].items() if oid == op["id"] and not t.get("hang")) >= op_budget_s:
        return "tetto di tempo (file, operazione)"
    return None


def retired(op, config):
    """Why a test of the battery is not tried at all, or None: `move_face` cannot exist in a parametric design (the API's move takes bodies only there: 123 of 123
    failed in round 9, on the original too) and the 1.4 calls of `shell` and `draft` failed on the original as well (4 of 19, 13 of 35); `battery_v2` runs the 1.5 calls."""
    if op["kind"] == "move_face":
        return "non esiste in un progetto parametrico: l'API sposta solo corpi"
    if op["kind"] in ("shell", "draft") and not config["battery_v2"]:
        return "chiamata della 1.4 che falliva anche sull'originale: `battery_v2` la riaccende"
    return None


def fillet_skip(rec, op, config):
    """Why the fillet `op` of the edge `rec` is not tried (`fillet_skip_after_chamfer_fail`), or None: every chamfer tried on this edge failed, the edge is shorter than the
    radius and sharper than 60 degrees. Round 9: 14 of the 17 fillets that blocked or took over 10 s, 25 of 1,196 that worked (the chamfer 0.2 and the single chamfer, same
    edge, were known); a calibration on 17 events, so off unless asked. 60: the slow ones were at 70 degrees and over; shorter than the radius: they were 0.25 to 0.66 mm for 1 mm."""
    if not config["fillet_skip_after_chamfer_fail"] or op["kind"] != "fillet":
        return None
    chamfers = [t for oid, t in rec["tests"].items() if oid.startswith("chamfer") and not t.get("skipped")]
    if chamfers and not any(t.get("ok") for t in chamfers) and rec.get("length_mm", math.inf) < op["size_mm"] and (rec.get("dihedral_deg") or 0) >= 60:
        return "raccordo saltato: smussi falliti, spigolo piu' corto del raggio e angolo vivo"
    return None


def recover_tests(report, events):
    """The tests that the report lost to a block: it is written at most every ten times its own cost, the line `op_end` of every test carries its record (`rec`) and its
    target. Puts back, in the model in progress, the tests that its lines have and the report does not; returns how many."""
    model = next((m for m in reversed(report["models"]) if m.get("status") == "in_corso"), None)
    if model is None:
        return 0
    found = {r["id"]: r for kind in ("edges", "faces", "bodies") for r in model.get("sample", {}).get(kind, [])}
    n = 0
    for e in events:
        rec = found.get(e.get("target")) if e.get("event") == "op_end" and e.get("model") == model["file"] and isinstance(e.get("rec"), dict) else None
        if rec is not None and e.get("op") not in rec["tests"]:
            rec["tests"][e["op"]] = e["rec"]
            n += 1
    return n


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
    "op" and "target" (None unless the last thing was the start of a test or a sign of life of a check of the survey), "seconds" (from that start to the line of the outside
    control, `watchdog_kill`, or else to `now`: then it includes the wait), "by" ("watchdog" or "manuale")}."""
    model = next((m for m in reversed(report["models"]) if m.get("status") == "in_corso"), None)
    if model is None:
        return None
    tail, kill = list(events), None
    while tail and tail[-1].get("event") == "watchdog_kill":
        kill = tail.pop()
    last = tail[-1] if tail else {}
    stop = {"model": model["file"], "where": last.get("event"), "op": None, "target": None, "seconds": None, "by": "watchdog" if kill else "manuale"}
    if last.get("event") in ("op_start", "survey_progress") and last.get("model") == model["file"] and last.get("op"):  # a line of the survey's loop names its check: a block there is that check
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
    "corpo": "corpo intero (batteria)",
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
    if ch:  # the single chamfer comes before the first fillet if `fillet_skip_after_chamfer_fail` needs its answer
        order.insert(1 if config["fillet_skip_after_chamfer_fail"] else len(order), ("chamfer", ch[0], False))
    return [{"id": op_id(k, s, t), "kind": k, "size_mm": s, "tangent": t} for k, s, t in order]


def face_ops(config):
    """The tests of one face: Press/Pull, then the battery's (`shell`, `draft`, `split_face`, `hole`, `move_face`) that the config asks for."""
    ops = [{"id": op_id("pull", d), "kind": "pull", "size_mm": d, "tangent": False} for d in config["pull_mm"]]
    on = config["battery"]
    ops += [{"id": op_id("shell", t, chain), "kind": "shell", "size_mm": t, "tangent": chain} for t in config["shell_mm"] for chain in config["shell_chain"] if "shell" in on]
    ops += [{"id": "draft%g" % a, "kind": "draft", "deg": a, "tangent": False} for a in config["draft_deg"] if "draft" in on]
    ops += [{"id": k, "kind": k, "tangent": False} for k in ("split_face", "hole") if k in on]
    return ops + [{"id": "move_face%+g" % d, "kind": "move_face", "size_mm": d, "tangent": False} for d in config["move_mm"] if "move_face" in on]


def body_ops(config):
    """The tests of the body as a whole (once for the model): the battery's `scale`, `mirror`, `split_body` and the three `combine_*`."""
    return [{"id": k, "kind": k, "tangent": False} for k in BATTERY_BODY if k in config["battery"]]


def applies(op, rec):
    """False for a battery test that makes no sense on this face: those of PLANE_ONLY on anything but a plane."""
    return op["kind"] not in PLANE_ONLY or rec.get("class") == "piano"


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


# ---------------------------------------------------------------------------------------------- the survey: pure parts

_MISSING = re.compile(r"'([\w.:]+)' object has no attribute '(\w+)'")


def api_missing(ex):
    """'BRepFace.tangentiallyConnectedFaces' for the AttributeError of a name that this Fusion does not have (the class without its namespace), else None."""
    m = _MISSING.search(str(ex)) if isinstance(ex, AttributeError) else None
    return None if m is None else "%s.%s" % (re.split(r"[.:]+", m.group(1))[-1], m.group(2))


def check_status(ex):
    """The matrix of the API: what an exception of a check says. ('api_missing', name) | ('error', text)."""
    name = api_missing(ex)
    return ("api_missing", name) if name else ("error", clip("%s: %s" % (type(ex).__name__, ex)))


def components(ids, links):
    """Size of the connected component of each id (union-find): `links` are (id, id) pairs, a chain that Fusion gives as lists of neighbours
    is one component however it lists them (`tangentiallyConnectedFaces` may be the neighbours only or the whole chain)."""
    parent = {i: i for i in ids}

    def find(i):
        while parent[i] != i:
            parent[i] = parent[parent[i]]
            i = parent[i]
        return i

    for a, b in links:
        if a in parent and b in parent:
            parent[find(a)] = find(b)
    count = {}
    for i in ids:
        count[find(i)] = count.get(find(i), 0) + 1
    return {i: count[find(i)] for i in ids}


def pick_by_area(areas, k):
    """Indices of at most `k` different faces spread by area: the cumulative area cut in `k` equal parts, the face that holds the middle of each
    part (systematic sampling: a face of twice the area is twice as likely and the same input gives the same pick)."""
    total = sum(areas)
    if k <= 0 or total <= 0:
        return []
    picked, acc, want = [], 0.0, 0
    for i, a in enumerate(areas):
        acc += a
        while want < k and (want + 0.5) * total / k <= acc:
            if not picked or picked[-1] != i:
                picked.append(i)
            want += 1
    return picked


def percentiles(values, points=(50, 95, 100)):
    """{"p50": .., "p95": .., "max": ..} of a list (nearest rank, no interpolation: a value that was measured); {} for an empty list."""
    v = sorted(values)
    if not v:
        return {}
    return {("max" if p == 100 else "p%d" % p): v[min(len(v) - 1, max(0, math.ceil(p / 100.0 * len(v)) - 1))] for p in points}


def type_census(rows, total_area):
    """Faces by type from rows (index, kind, area_mm2): {"types": {kind: {"count", "area_mm2"}}, "smallest": the 20 smallest [area, kind, index],
    "slivers": faces smaller than a fraction of the body's area (scale-free thresholds)}."""
    types = {}
    for _, kind, area in rows:
        cell = types.setdefault(kind, {"count": 0, "area_mm2": 0.0})
        cell["count"] += 1
        cell["area_mm2"] += area
    small = sorted(rows, key=lambda r: (r[2], r[0]))[:20]
    return {
        "types": types,
        "smallest": [[round(a, 6), k, i] for i, k, a in small],
        "slivers": {"%g" % f: sum(1 for _, _, a in rows if a < f * total_area) for f in (1e-6, 1e-5, 1e-4, 1e-3)},
    }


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
    sample = model.get("sample", {})
    for rec in sample.get("edges", []) + sample.get("faces", []) + sample.get("bodies", []):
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
        "api_matrix": {},  # what each check and each battery test gave over the run: `api_matrix`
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


def status_of(t):
    """'ok' | 'api_missing' | 'error' | 'skipped' | 'hang' of a test of the sample or of a check of the survey."""
    if t.get("skipped") or t.get("status") == "skipped":
        return "skipped"
    if t.get("hang") or t.get("status") == "hang":
        return "hang"
    if t.get("api_missing") or t.get("status") == "api_missing":
        return "api_missing"
    return "ok" if t.get("ok") or t.get("status") == "ok" else "error"


def api_matrix(report):
    """{id: {"ok", "error", "skipped", "hang", "api_missing": {name: how many}, "example"}} over all the models, for each check of the survey and
    each test of the sample: the matrix of the API of THIS Fusion (what exists, what fails and how), the first thing to read in a first run."""
    out = {}
    for m in report["models"]:
        s = m.get("sample", {})
        found = list(m.get("survey", {}).items()) + [(oid, t) for r in s.get("edges", []) + s.get("faces", []) + s.get("bodies", []) for oid, t in r.get("tests", {}).items()]
        for oid, t in found:
            cell = out.setdefault(oid, {"ok": 0, "error": 0, "skipped": 0, "hang": 0, "api_missing": {}})
            state = status_of(t)
            if state == "api_missing":
                name = t.get("api_missing") or "?"
                cell["api_missing"][name] = cell["api_missing"].get(name, 0) + 1
            else:
                cell[state] += 1
            if state in ("error", "api_missing") and "example" not in cell:
                cell["example"] = clip(t.get("error") or t.get("message") or t.get("script_error") or "", 160)
    return out


def uninformative(report, limit=0.3, least=5):
    """[(test id, failed, tried)] of the tests of the battery that fail on more than `limit` of the ORIGINALS (the files that a `pair` names: the original CAD is the control, so a test
    that it fails measures the call and not our file), over at least `least` tries (below that the share says nothing)."""
    originals = {c["pair"] for c in report["config"].get("files", {}).values() if c.get("pair")}
    count = {}
    for m in report["models"]:
        s = m.get("sample", {})
        for r in (s.get("edges", []) + s.get("faces", []) + s.get("bodies", [])) if m["file"] in originals else []:
            for oid, t in r.get("tests", {}).items():
                if not oid.startswith(("chamfer", "fillet", "pull")) and not t.get("skipped") and not t.get("hang"):
                    c = count.setdefault(oid, [0, 0])
                    c[0] += not t.get("ok")
                    c[1] += 1
    return [(oid, f, n) for oid, (f, n) in count.items() if n >= least and f > limit * n]


def survey_lines(survey):
    """The survey of one model for a person: one line for the status of each check, one for what it measured."""
    out = []
    if not survey:
        return out
    out.append("Survey: " + "; ".join("%s %s%s" % (k, v.get("status"), (" %.1f s" % v["seconds"]) if isinstance(v.get("seconds"), (int, float)) else "") for k, v in survey.items()) + ".")
    for k, v in survey.items():
        if v.get("status") != "ok":
            out.append("- `%s`: %s" % (k, _md_text(v.get("api_missing") or v.get("error") or v.get("skipped") or v.get("status"))))
    d = lambda k: survey.get(k, {}).get("data") or {}
    c, ch, ph = d("census"), d("chains"), d("physical")
    if c:
        out.append("- tipi di faccia: " + ", ".join("%s %d" % (t, v["count"]) for t, v in c["faces"]["types"].items()) + "; facce sotto una frazione dell'area (1e-6, 1e-5, 1e-4, 1e-3): " + "/".join(str(n) for n in c["faces"]["slivers"].values()) + ". Spigoli: " + ", ".join("%s %d" % (t, v["count"]) for t, v in c["edges"]["types"].items()) + ".")
    if ch:
        h = ch["components"]
        if ch.get("partial"):
            out.append("- catene: PARZIALE, %s" % ch["partial"])
        out.append("- catene tangenti di facce (le liste dei vicini di Fusion unite in catene; catene per numero di facce): %s; facce curve isolate %s, in catena %s; elenco grezzo di Fusion (vicini per faccia): %s. Catene di spigoli: %s." % (", ".join("%s: %d" % (k, v) for k, v in h["chains_by_size"].items() if v), ch["curved_isolated"], ch["curved_chained"], ", ".join("%s: %d" % (k, v) for k, v in sorted(ch["raw"].items(), key=lambda kv: int(kv[0]))[:8]), ", ".join("%s: %d" % (k, v) for k, v in ch["edges"]["chains_by_size"].items() if v)))
    for b in ph.get("bodies", []):
        out.append("- corpo `%s`: volume %s mm3 (corpo %s), area %s mm2, solido %s, valido %s, shell %s (chiusi %s), lump %s." % (_md_text(str(b.get("name"))), _n(b.get("volume_mm3")), _n(b.get("body_volume_mm3")), _n(b.get("area_mm2")), b.get("solid"), b.get("valid"), b.get("shells"), b.get("closed_shells"), b.get("lumps")))
    bo = d("booleans")
    if bo:
        out.append("- booleane con l'originale: ours %s mm3, originale %s mm3, intersezione %s, ours-orig %s, orig-ours %s; deviazione media fuori %s mm, dentro %s mm; origine dei due corpi: scarto %s mm." % tuple(_n(bo.get(k)) for k in ("ours_mm3", "original_mm3", "intersection_mm3", "ours_minus_original_mm3", "original_minus_ours_mm3", "mean_out_mm", "mean_in_mm", "bbox_shift_mm")))
    if d("interference"):
        out.append("- interferenza: nessun risultato (Fusion restituisce None: nelle prove del giro 9 e' quando l'intersezione booleana delle stesse due parti fallisce)." if d("interference").get("no_result") else "- interferenza: %s volumi, totale %s mm3." % (d("interference").get("count"), _n(d("interference").get("volume_mm3"))))
    hd = d("hausdorff")
    if hd:
        side = lambda k: "/".join(_n(hd.get(k, {}).get(q)) for q in ("p50", "p95", "max"))
        out.append("- distanza misurata da Fusion (mm), p50/p95/max: nostro verso originale %s, originale verso nostro %s; distanza minima tra i corpi %s." % (side("ours_to_original"), side("original_to_ours"), _n(hd.get("min_mm"))))
    rt = d("roundtrip")
    if rt:
        out.append("- andata e ritorno STEP: facce %s -> %s, spigoli %s -> %s, volume %s -> %s mm3." % (rt["faces"][0], rt["faces"][1], rt["edges"][0], rt["edges"][1], _n(rt["volume_mm3"][0]), _n(rt["volume_mm3"][1])))
    se = d("sections")
    if se:
        out.append("- sezioni (piani per il baricentro): " + "; ".join("%s: %d curve (%s)" % (p["axis"], p["entities"], ", ".join("%s %d" % (t.split("::")[-1], n) for t, n in p["types"].items()) or "-") for p in se["planes"]) + ".")
    pr = d("projection")
    if pr:
        out.append("- proiezione di facce su uno sketch: " + "; ".join("%s %d curve" % (f["type"], f["entities"]) for f in pr["faces"]) + ".")
    return out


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
    matrix = {k: v for k, v in (report.get("api_matrix") or {}).items() if not k.startswith(("chamfer", "fillet", "pull"))}
    if matrix:
        w("")
        w("## Matrice delle API (controlli del survey e prove della batteria, su tutti i modelli)")
        w("")
        w("| controllo | riusciti | api_missing | errori | saltati | blocchi | esempio |")
        w("|---|---|---|---|---|---|---|")
        for k, v in matrix.items():
            w("| %s | %d | %s | %d | %d | %d | %s |" % (k, v["ok"], ", ".join("%s (%d)" % kv for kv in v["api_missing"].items()) or "-", v["error"], v["skipped"], v["hang"], _md_text(v.get("example", "")) or "-"))
    for oid, failed, tried in uninformative(report):
        w("")
        w("Prova NON INFORMATIVA: `%s` fallisce su %d di %d degli originali (piu' del 30%%): la chiamata e' sbagliata o la prova non si applica, non misura il nostro file." % (oid, failed, tried))
    models = report["models"]
    if models:
        ops_e = [o["id"] for o in edge_ops(report["config"])]
        ops_f = [o["id"] for o in face_ops(report["config"])]
        ops_b = [o["id"] for o in body_ops(report["config"])]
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
            if m.get("survey"):
                w("")
                for line in survey_lines(m["survey"]):
                    w(line)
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
            if ops_b and "corpo" in by_class:
                w("")
                w("| corpo intero | " + " | ".join(ops_b) + " |")
                w("|---|" + "---|" * len(ops_b))
                w("| %s | " % CLASS_LABEL["corpo"] + " | ".join(_cell(by_class, "corpo", o) for o in ops_b) + " |")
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
                w("Prove saltate (`skipped`: lente, oltre i secondi dell'operazione, non informative o raccordo saltato): %d. Vedi `slow_s` e `op_budget_s` in config.json." % s["skipped"])
            if s.get("not_run"):
                w("")
                w("Prove non eseguite per il limite di tempo: %d su %d." % (s["not_run"], s["planned"]))
    w("")
    return "\n".join(out)
