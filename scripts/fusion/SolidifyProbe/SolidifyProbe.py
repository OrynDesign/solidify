# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""SolidifyProbe: an Autodesk Fusion script that tries the STEP files of Solidify by itself.

You pick a folder; for every *.step / *.stp in it the script imports the file into a NEW unsaved document, measures it
(faces by surface type, edges, tangent chains), tries on a fixed sample of edges and faces what the maintainer
did by hand (chamfer, fillet, Press/Pull, each undone afterwards), closes the document WITHOUT saving, and writes
fusion_report.json and fusion_report.md (plus fusion_progress.jsonl, one line before every operation).
Nothing of yours is modified or saved and nothing is sent anywhere. Install and run: doc/building.md, "Fusion probe".
If Fusion hangs and is closed, running the script again on the same folders resumes the run (the test that hung is recorded as a block).

Every length of the Fusion API is in centimetres; here everything that is written is in millimetres.
The logic that needs no Fusion (sample, grouping, reports) is in probe_logic.py.
"""
import datetime
import math
import os
import platform
import sys
import time
import traceback
from importlib import reload

import adsk.core
import adsk.fusion

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)
import probe_logic as L  # noqa: E402

try:
    reload(L)  # Fusion keeps imported modules between runs: a second run must see an edited probe_logic.py
except Exception:
    pass

TITLE = "SolidifyProbe"
HEARTBEAT_S = 5.0  # in a long phase (scan, search for the targets) the window and the progress file move at least this often: a window that stays still for minutes is taken for a block
SCRIPT_BUG = "errore dello script, non dei modelli"
SAMPLE_KEY = {"edge": "edges", "body": "bodies", "face": "faces"}  # the lists of a model's `sample`, in the order of the plan
FIRST_COMPARED = 10  # `chains`: the first faces of a known chain that are asked and compared before the others are taken as listed (a Fusion that lists only the neighbours shows it at once)
SCALE_XYZ = (1.25, 1.0, 0.8)  # the product is 1: the volume of a non-uniform scale must stay what it was
PAIR_CHECKS = ("booleans", "interference", "hausdorff")  # the checks that need the twin file in the document; the others see the model alone
MODELING_CHECKS = ("sections", "projection")  # the checks that make a sketch: not in a document that does not allow modelling


# What a mistake of ours looks like in Python. Anything else that Fusion's calls raise (RuntimeError is what the API
# reference and the forums show, but not only that) is Fusion's verdict on the model, and is recorded as such.
SCRIPT_BUG_TYPES = (AttributeError, NameError, TypeError, KeyError, IndexError, ZeroDivisionError, AssertionError, ImportError)


class Cancelled(Exception):
    """The user pressed Cancel in the progress dialog."""


class ScriptError(Exception):
    """Something that is the script's (or the API's) fault, not the model's: the run stops and says so."""


class ModelAbort(Exception):
    """The rest of this model is not worth trying (e.g. it keeps coming back dirty)."""


class SurveyTimeout(Exception):
    """The survey of this model has used its `survey_limit_s`."""


# ---------------------------------------------------------------------------------------------- API names


def _enum_map(owner, pairs):
    """{value: name} for the members of an API enumeration that exist in this version of Fusion."""
    found = {}
    for attr, name in pairs:
        value = getattr(owner, attr, None)
        if value is not None:
            found[value] = name
    return found


SURFACE = _enum_map(
    adsk.core.SurfaceTypes,
    [
        ("PlaneSurfaceType", "piano"),
        ("CylinderSurfaceType", "cilindro"),
        ("ConeSurfaceType", "cono"),
        ("SphereSurfaceType", "sfera"),
        ("TorusSurfaceType", "toro"),
        ("NurbsSurfaceType", "nurbs"),
        ("EllipticalCylinderSurfaceType", "altro"),
        ("EllipticalConeSurfaceType", "altro"),
    ],
)
CURVE = _enum_map(
    adsk.core.Curve3DTypes,
    [
        ("Line3DCurveType", "line"),
        ("Arc3DCurveType", "arc"),
        ("Circle3DCurveType", "circle"),
        ("NurbsCurve3DCurveType", "nurbs"),
        ("Polyline3DCurveType", "polyline"),  # new in the 2024 API: a degree-1 B-spline may come back as this
        ("Ellipse3DCurveType", "other"),
        ("EllipticalArc3DCurveType", "other"),
        ("InfiniteLine3DCurveType", "other"),
    ],
)
HEALTH = _enum_map(
    adsk.fusion.FeatureHealthStates,
    [
        ("HealthyFeatureHealthState", "healthy"),
        ("WarningFeatureHealthState", "warning"),
        ("ErrorFeatureHealthState", "error"),
        ("SuppressedFeatureHealthState", "suppressed"),
        ("RolledBackFeatureHealthState", "rolled_back"),
        ("UnknownFeatureHealthState", "unknown"),
    ],
)
DESIGN_TYPE = _enum_map(adsk.fusion.DesignTypes, [("DirectDesignType", "direct"), ("ParametricDesignType", "parametric")])
# Design.designIntent exists from January 2026 on; a Fusion without it simply gives {}
INTENT = _enum_map(
    getattr(adsk.fusion, "DesignIntentTypes", object),
    [("PartDesignIntentType", "part"), ("AssemblyDesignIntentType", "assembly"), ("HybridDesignIntentType", "hybrid")],
)


def _cast(cls, obj):
    """The object as the more specific class (cast gives None for a wrong class: then the object itself)."""
    try:
        result = cls.cast(obj)
    except Exception:  # not worth stopping for: the caller reads the properties and fails clearly if it matters
        result = None
    return obj if result is None else result


def safe_text(get):
    """str(get()), or 'non disponibile' if it raises: the system data of the report must never stop the run."""
    try:
        return str(get())
    except Exception:
        return "non disponibile"


def system_text():
    # not platform.platform(): on Windows with Python 3.12+ it asks WMI
    return " ".join(safe_text(get) for get in (lambda: sys.platform, platform.release, platform.machine))


def pt_mm(p):
    return [L.cm_to_mm(p.x), L.cm_to_mm(p.y), L.cm_to_mm(p.z)]


def vec(v):
    return [v.x, v.y, v.z]


def last_error(app):
    try:
        code, text = app.getLastError()
        return [code, L.clip(text)]
    except Exception:
        return None


def get_design(doc):
    return adsk.fusion.Design.cast(doc.products.itemByProductType("DesignProductType"))


def read_intent(design):
    try:
        return INTENT.get(design.designIntent, str(design.designIntent))
    except Exception:
        return None  # a Fusion before 2026 has no design intent


def make_parametric(design, info):
    try:
        info.setdefault("design_type_before", DESIGN_TYPE.get(design.designType, str(design.designType)))
        if design.designType != adsk.fusion.DesignTypes.ParametricDesignType:
            design.designType = adsk.fusion.DesignTypes.ParametricDesignType
        info["design_type_after"] = DESIGN_TYPE.get(design.designType, str(design.designType))
        info.pop("design_type_error", None)
    except Exception as ex:
        info["design_type_error"] = L.clip("%s: %s" % (type(ex).__name__, ex))


def ensure_parametric(design, info):
    """The timeline (so that a feature can be undone) exists only in a parametric design: make it one. An assembly design
    (or one that would not become parametric) is given the intent Part, which allows modelling; `info` says what happened
    (design_intent_before/after, intent_error) and, if modelling stays impossible, carries modeling_blocked."""
    make_parametric(design, info)
    info["design_intent_before"] = intent = read_intent(design)
    if intent == "assembly" or ("design_type_error" in info and intent not in (None, "part")):
        try:
            design.designIntent = adsk.fusion.DesignIntentTypes.PartDesignIntentType
        except Exception as ex:
            info["intent_error"] = L.clip("%s: %s" % (type(ex).__name__, ex))
        if "design_type_error" in info:
            make_parametric(design, info)
    info["design_intent_after"] = intent_after = read_intent(design)
    if intent_after == "assembly":
        info["modeling_blocked"] = "intento non modificabile: il documento importato e' un assembly e non permette di modellare (%s)" % (info.get("intent_error") or "il cambio a 'part' non ha effetto")


def components(design):
    root = design.rootComponent
    found, tokens = [root], set()
    try:
        tokens.add(root.entityToken)
        for i in range(design.allComponents.count):
            c = design.allComponents.item(i)
            if c.entityToken not in tokens:
                tokens.add(c.entityToken)
                found.append(c)
    except Exception:
        pass  # a design with only the root component
    return found


def all_bodies(design):
    """[(component index, body index, body)] of every body of the design, native (not proxies in an occurrence)."""
    found = []
    for ci, comp in enumerate(components(design)):
        bodies = comp.bRepBodies
        for bi in range(bodies.count):
            found.append((ci, bi, bodies.item(bi)))
    return found


def measure(body):
    """What must be the same before a test and after its undo (mm, mm2, mm3), or None if the body cannot be read."""
    try:
        return {
            "volume_mm3": L.cm3_to_mm3(body.volume),
            "area_mm2": L.cm2_to_mm2(body.area),
            "solid": bool(body.isSolid),
            "faces": body.faces.count,
            "edges": body.edges.count,
        }
    except Exception:
        return None


def why_unreadable(body):
    """For a body that `measure` could not read: what each of its properties gives, value or error (so a report says WHY)."""
    found = {}
    for name in ("isSolid", "isValid", "volume", "area", "faces", "edges", "vertices", "shells", "lumps"):
        try:
            value = getattr(body, name)
            value = getattr(value, "count", value)  # a collection says how many it holds
            found[name] = value if isinstance(value, (bool, int, float)) else L.clip(str(value))
        except Exception as ex:
            found[name] = L.clip("%s: %s" % (type(ex).__name__, ex))
    return found


def bbox_mm(body):
    box = None
    for name in ("preciseBoundingBox", "boundingBox"):  # the first is the tight one (newer API)
        try:
            box = getattr(body, name)
            if box is not None:
                break
        except Exception:
            box = None
    return None if box is None else {"min": pt_mm(box.minPoint), "max": pt_mm(box.maxPoint)}


def safe_area(face):
    """The area of a face in mm2, or None for a face that Fusion cannot measure (`getEntityArea ... InternalValidationError` on two files of round 9: it took the whole check with it)."""
    try:
        return L.cm2_to_mm2(face.area)
    except Exception:
        return None


def timeline_count(design):
    try:
        return design.timeline.count
    except Exception:
        return None


def rollback_timeline(design, count):
    """Delete whatever a test left in the timeline after the first `count` items (a failed add can leave one)."""
    if count is None:
        return  # a direct design has no timeline
    timeline = design.timeline
    if timeline.count > count:
        timeline.markerPosition = count
        timeline.deleteAllAfterMarker()


def as_list(found):
    """What Fusion gives back (an array, an ObjectCollection, None) as a list."""
    if found is None:
        return []
    return list(found) if isinstance(found, (list, tuple)) else [found.item(i) for i in range(found.count)]


def occurrence_bodies(item):
    """The bodies of an imported object and, if it is an assembly (a STEP with a product inside a product: 3 of the 53 originals of round 9, whose import "brought no bodies"), of its
    child occurrences."""
    found, children = getattr(item, "bRepBodies", None), getattr(item, "childOccurrences", None)
    bodies = [found.item(k) for k in range(found.count)] if found is not None else []
    for k in range(children.count if children is not None else 0):
        bodies += occurrence_bodies(children.item(k))
    return bodies


def geometry_type(geometry):
    """The name of the API class of a surface or curve (`adsk::core::NurbsCurve3D`, `Ellipse3D`...): the `altro` and `nurbs` of the report say what it is. None for no geometry."""
    return getattr(geometry, "objectType", None)


def face_surface_info(surface):
    kind = SURFACE.get(surface.surfaceType, "altro")
    info = {"type": kind, "geometry_type": geometry_type(surface)}
    if kind == "piano":
        info["normal"] = vec(_cast(adsk.core.Plane, surface).normal)  # the battery moves, drafts and splits along it
    elif kind == "cilindro":
        cylinder = _cast(adsk.core.Cylinder, surface)
        info["radius_mm"], info["axis"] = L.cm_to_mm(cylinder.radius), vec(cylinder.axis)
    elif kind == "cono":
        cone = _cast(adsk.core.Cone, surface)
        info["radius_mm"] = L.cm_to_mm(cone.radius)
        info["half_angle_deg"] = math.degrees(cone.halfAngle)
    elif kind == "sfera":
        info["radius_mm"] = L.cm_to_mm(_cast(adsk.core.Sphere, surface).radius)
    elif kind == "toro":
        torus = _cast(adsk.core.Torus, surface)
        info["radius_mm"] = L.cm_to_mm(torus.majorRadius)
        info["tube_radius_mm"] = L.cm_to_mm(torus.minorRadius)
    return info


def curve_info(curve):
    """(class name for the report, name of the API curve, degree of a NURBS curve or None)."""
    if curve is None:  # a degenerate edge (the apex of a cone) has no curve
        return "other", None
    name = CURVE.get(curve.curveType, "other")
    degree = None
    if name == "nurbs":
        degree = _cast(adsk.core.NurbsCurve3D, curve).degree
    return name, degree


# ---------------------------------------------------------------------------------------------- one model in an open document


class ModelCtx:
    """The open document of one model and the way back to its main body, edges and faces after each undo
    (the references of Fusion's B-Rep objects are not promised to survive a change of the model)."""

    def __init__(self, name, doc, design, main, reopen):
        self.name, self.doc, self.design, self.main, self.reopen_fn = name, doc, design, main, reopen
        self.reopens = 0
        self.blocked = None  # why no feature can be made in this document (an assembly that stays an assembly)
        self.pair = None  # the twin file imported next to the model for the checks that need two: {"body", "occurrences"} or the exception that the import gave
        self.survey = None  # the survey record of the model (`model["survey"]`)

    def body(self):
        ci, bi = self.main
        try:
            body = components(self.design)[ci].bRepBodies.item(bi)
            return body if body is not None and body.isValid else None
        except Exception:
            return None

    def edge(self, body, ref):
        edges = body.edges
        try:
            if ref["index"] < edges.count:
                e = edges.item(ref["index"])
                if L.same_place(ref["length_mm"], ref["point_mm"], L.cm_to_mm(e.length), pt_mm(e.pointOnEdge)):
                    return e
        except Exception:
            pass
        candidates = []
        for i in range(edges.count):  # the order changed: find it again by length and place
            e = edges.item(i)
            length = L.cm_to_mm(e.length)
            if abs(length - ref["length_mm"]) <= 1e-3:
                candidates.append((i, length, pt_mm(e.pointOnEdge)))
        found = L.find_again(ref["length_mm"], ref["point_mm"], candidates)
        return None if found is None else edges.item(found)

    def face(self, body, ref):
        faces = body.faces

        def same(f):
            return abs(L.cm2_to_mm2(f.area) - ref["area_mm2"]) <= 1e-4 * ref["area_mm2"] + 1e-6 and math.dist(pt_mm(f.pointOnFace), ref["point_mm"]) <= 1e-3

        try:
            if ref["index"] < faces.count and same(faces.item(ref["index"])):
                return faces.item(ref["index"])
        except Exception:
            pass
        for i in range(faces.count):
            if same(faces.item(i)):
                return faces.item(i)
        return None


# ---------------------------------------------------------------------------------------------- the run


class Run:
    def __init__(self, app, ui, config, config_warnings, input_dir, output_dir, files, resume=None, aside=()):
        """`resume`: (report, progress events) of an unfinished run of the same kit in `output_dir` (`L.find_unfinished`): this run
        goes on with it: what is done is not done again, the test that Fusion did not return from is recorded as a block.
        `aside`: the names that an unfinished report in the folder was renamed to (`L.set_aside`), said in the report."""
        self.app, self.ui, self.cfg = app, ui, config
        self.input_dir, self.output_dir = input_dir, output_dir
        self.files = files
        self.json_path = os.path.join(output_dir, "fusion_report.json")
        self.md_path = os.path.join(output_dir, "fusion_report.md")
        log_path = os.path.join(output_dir, "fusion_progress.jsonl")
        started = datetime.datetime.now().astimezone().isoformat(timespec="seconds")
        self.stop = None  # where the run that is resumed stopped (`L.interruption`)
        if resume is None:
            self.log = L.ProgressLog(log_path, wall=time.time)
            self.report = L.new_report(config, config_warnings, safe_text(lambda: app.version), system_text(), sys.version.split()[0], input_dir, output_dir, files, started)
            if aside:
                self.report["set_aside"] = list(aside)
        else:
            self.report, events = resume
            recovered = L.recover_tests(self.report, events)
            if recovered:
                self.report["recovered_tests"] = self.report.get("recovered_tests", 0) + recovered
            self.stop = L.interruption(self.report, events, time.time())
            offset = max([e["t"] for e in events if isinstance(e.get("t"), (int, float))] or [0.0])
            self.log = L.ProgressLog(log_path, wall=time.time, append=True, offset=offset)
            self.report.update(config=config, config_warnings=config_warnings, status="in_corso", status_note="", finished=None, fusion_version=safe_text(lambda: app.version), os=system_text(), python=sys.version.split()[0])
            self.report.setdefault("resumes", []).append(started)
            self.report.setdefault("hangs", [])
            if self.stop is not None:
                self.report["hangs"].append(dict(self.stop))
            self.log.write("resume", **(self.stop or {}))  # also tells the outside control that the run is alive again
        self.done = {m["file"] for m in self.report["models"] if m["status"] != "in_corso"}  # of the run that is resumed
        self.partial = {m["file"]: m for m in self.report["models"] if m["status"] == "in_corso"}
        self.progress = None
        self.first_import_done = False
        self.open_docs = []
        self.unavailable = set()  # kinds of test that the control found unusable ("chamfer", "fillet", "pull")
        self.write_errors = []
        self.next_checkpoint = 0.0
        self.last_beat = float("-inf")
        self.where = (0, "")  # (index, file name) of the model in progress: the text of the window
        self.edge_index = {}  # tempId -> index of the edges of the main body that the scan has read: the targets do not read them twice
        self.battery_cap = 0  # faces of the plan that get the battery of faces (`battery_targets`, fewer on a big body)
        self.check_op = None  # `check:NAME` of the check of the survey in progress

    # --- reports and progress

    def checkpoint(self):
        for m in self.report["models"]:
            m["summary"] = L.summarize_model(m)
        self.report["api_matrix"] = L.api_matrix(self.report)
        for path, render in ((self.json_path, L.render_json), (self.md_path, L.render_markdown)):
            try:
                L.atomic_write(path, render(self.report))
            except Exception as ex:  # a full disk must not stop the tests; the progress file is still being written
                self.write_errors.append("%s: %s" % (os.path.basename(path), ex))

    def checkpoint_soon(self):
        """After a test: the report on disk, so that a block loses nothing, but no more often than ten times its own cost (a long run's
        report is megabytes: that is a few seconds at most)."""
        if time.perf_counter() >= self.next_checkpoint:
            started = time.perf_counter()
            self.checkpoint()
            self.next_checkpoint = time.perf_counter() + 10 * (time.perf_counter() - started)

    def open_progress(self):
        """Show the progress window. If Fusion refuses it the run goes on without (no Cancel button), and the report says so."""
        try:
            dialog = self.ui.createProgressDialog()
            dialog.isCancelButtonShown = True
            dialog.show(TITLE, "Controllo dello script riuscito, ora %d modelli. Non toccare Fusion durante la prova: con un modello grande puo' sembrare bloccato per qualche minuto, aspettare." % len(self.files), 0, 1000, 0)
            self.progress = dialog
        except Exception as ex:
            self.progress = None
            self.report["progress_note"] = L.clip("Finestra di avanzamento non disponibile (%s: %s): niente pulsante Annulla." % (type(ex).__name__, ex))

    def import_without_progress(self, path, model):
        """The first import of the run failed with the progress window open. Close the window and try once more: if that works
        the window was the cause, so the rest of the run goes on without it (and the report says it); if not, the model
        itself is bad and the window comes back."""
        failed = model["import"]
        self.log.write("import_retry_without_progress", model=model["file"])
        try:
            self.progress.hide()
        except Exception:
            pass
        self.progress = None
        retry = {}
        doc, design = self.import_model(path, retry)
        if doc is None:
            failed["retry_without_progress_error"] = retry.get("error")
            self.open_progress()
            return None, None
        retry["failed_with_progress_window"] = failed.get("error")
        model["import"] = retry
        self.report["progress_note"] = "Finestra di avanzamento disattivata perche' l'import falliva: il primo import e' fallito con la finestra aperta (%s) ed e' riuscito senza. Niente pulsante Annulla per il resto della prova." % L.clip(failed.get("error") or "", 200)
        return doc, design

    def check_cancel(self):
        adsk.doEvents()
        if self.progress is not None and self.progress.wasCancelled:
            raise Cancelled()

    def set_progress(self, model_index, fraction, text):
        if self.progress is None:
            return
        try:
            total = max(1, len(self.files))
            self.progress.progressValue = int(1000 * (model_index + min(1.0, max(0.0, fraction))) / total)
            self.progress.message = text
        except Exception:
            pass  # the dialog is cosmetic

    def status(self, text):
        """The window says what the model in progress is doing, and Fusion gets the chance to repaint it (and the user to press Cancel)."""
        index, name = self.where
        self.set_progress(index, 0.0, "Modello %d di %d: %s, %s. Non toccare Fusion." % (index + 1, len(self.files), name, text))
        self.check_cancel()

    def beat(self, event, text, **fields):
        """A sign of life from a long phase: `status(text)` and a line `event` in the progress file, at most every HEARTBEAT_S seconds (the writes cost)."""
        now = time.perf_counter()
        if now - self.last_beat >= HEARTBEAT_S:
            self.last_beat = now
            self.status(text)
            self.log.write(event, model=self.where[1], **fields)

    # --- the whole run

    def execute(self):
        cancelled, script_error = False, None
        original = None
        try:
            original = self.app.activeDocument
        except Exception:
            pass
        self.checkpoint()
        try:
            self.control()  # before the progress window: a document made under a modal window is a risk of its own
            if self.cfg["show_progress"]:
                self.open_progress()
            else:
                self.report["progress_note"] = "Finestra di avanzamento disattivata da config.json (show_progress): niente pulsante Annulla."
            base = self.cfg
            for index, path in enumerate(self.files):
                self.check_cancel()
                name = os.path.basename(path)
                if name in self.done:
                    continue  # finished before the block that this run resumes
                self.cfg = L.config_for_file(base, name)
                self.process_model(index, path, self.partial.get(name))
            self.cfg = base
        except Cancelled:
            cancelled = True
        except ScriptError as ex:
            script_error = str(ex)
        except Exception:
            script_error = "%s: %s" % (SCRIPT_BUG, L.clip(traceback.format_exc(), 3000))
        finally:
            for doc in list(self.open_docs):
                self.close_doc(doc)
            if self.progress is not None:
                try:
                    self.progress.hide()
                except Exception:
                    pass
            if original is not None:
                try:
                    original.activate()
                except Exception:
                    pass
        status, note = L.report_status(self.report, cancelled, script_error)
        self.report["status"], self.report["status_note"] = status, note
        self.report["finished"] = datetime.datetime.now().astimezone().isoformat(timespec="seconds")
        self.log.write("run_end", status=status)
        self.checkpoint()
        self.log.close()
        return status

    def summary_text(self):
        r = self.report
        models = r["models"]
        imported = sum(1 for m in models if m.get("import", {}).get("ok"))
        tried = sum(m.get("summary", {}).get("tried", 0) for m in models)
        ok = sum(m.get("summary", {}).get("ok", 0) for m in models)
        lines = ["SolidifyProbe: %s." % r["status"]]
        if r["status_note"]:
            lines.append(r["status_note"])
        if r["status"] == "errore_script":
            lines.append("Questo e' un " + SCRIPT_BUG + ": mandare comunque il rapporto.")
        if r.get("set_aside"):
            lines += ["", "Una prova interrotta che stava nella cartella e' stata messa da parte: " + ", ".join(r["set_aside"])]
        if r.get("hangs"):
            lines += ["", "BLOCCHI DI FUSION: %d (dettaglio in cima al rapporto .md)." % len(r["hangs"])]
        bad = L.uninformative(r)
        if bad:
            lines += ["", "Prove NON INFORMATIVE (falliscono su piu' del 30% degli originali): " + ", ".join(oid for oid, _, _ in bad)]
        missing = sorted({name for cell in r.get("api_matrix", {}).values() for name in cell["api_missing"]})
        if missing:
            lines += ["", "Nomi dell'API che questo Fusion non ha (la matrice e' in cima al rapporto .md): " + ", ".join(missing)]
        lines += [
            "",
            "Modelli: %d su %d importati." % (imported, len(r["files"])),
            "Prove riuscite: %d su %d." % (ok, tried),
            "",
            "Rapporto (mandare questi due file):",
            self.md_path,
            self.json_path,
        ]
        if self.write_errors:
            lines += ["", "ATTENZIONE, scrittura non riuscita: " + "; ".join(self.write_errors)]
        return "\n".join(lines)

    # --- documents

    def close_doc(self, doc):
        try:
            doc.close(False)  # False: whatever changed is lost, nothing is saved
        except Exception:
            pass
        if doc in self.open_docs:
            self.open_docs.remove(doc)

    def import_model(self, path, info):
        """Import `path` into a new unsaved document. (doc, design) or (None, None) with the error in `info`."""
        count = self.app.documents.count
        started = time.perf_counter()
        doc = None
        try:
            options = self.app.importManager.createSTEPImportOptions(path)
            if options is None:
                raise RuntimeError("createSTEPImportOptions ha restituito None")
            options.isViewFit = False
            doc = self.app.importManager.importToNewDocument(options)
            if doc is None:
                raise RuntimeError("importToNewDocument ha restituito None")
        except Exception as ex:
            info["error"] = L.clip("%s: %s" % (type(ex).__name__, ex))
            info["last_error"] = last_error(self.app)
            if self.app.documents.count > count:  # a half-made document must not stay open
                try:
                    self.app.activeDocument.close(False)
                except Exception:
                    pass
            doc = None
        info["seconds"] = round(time.perf_counter() - started, 3)
        info["ok"] = doc is not None
        if doc is None:
            return None, None
        self.open_docs.append(doc)
        design = get_design(doc)
        if design is None:
            info["ok"], info["error"] = False, "il documento importato non ha un progetto (Design)"
            self.close_doc(doc)
            return None, None
        return doc, design

    # --- control

    def control(self):
        """Before any model: build a block with a cylindrical hole with the API, and try on it a 1 mm chamfer of the hole's
        rim, a 0.2 mm fillet and Press/Pull. The chamfer must work (else the script is wrong, not the models); a fillet
        or a Press/Pull that does not work is switched off for the models and said in the report."""
        ctl = {"ok": False, "note": "", "steps": []}
        self.report["control"] = ctl
        self.log.write("control_start")
        doc = None
        try:
            doc = self.app.documents.add(adsk.core.DocumentTypes.FusionDesignDocumentType)
            self.open_docs.append(doc)
            design = get_design(doc)
            ensure_parametric(design, ctl)
            self.build_block(design)
            ctx = ModelCtx("control", doc, design, (0, 0), None)
            body = ctx.body()
            before = measure(body)
            expected = 20.0 * 20.0 * 10.0 - math.pi * 3.0 * 3.0 * 10.0  # mm3: 20 x 20 x 10 block, hole of radius 3
            ctl["volume_mm3"], ctl["expected_volume_mm3"] = before["volume_mm3"], round(expected, 3)
            if abs(before["volume_mm3"] - expected) > 0.005 * expected:
                raise ScriptError("%s: il blocco di controllo ha volume %.3f mm3 invece di %.3f (conversione cm/mm?)." % (SCRIPT_BUG, before["volume_mm3"], expected))
            targets = self.control_targets(body)
            plan = [
                ("chamfer", {"id": "chamfer1", "kind": "chamfer", "size_mm": 1.0, "tangent": True}, targets["circle"]),
                ("fillet", {"id": "fillet0.2", "kind": "fillet", "size_mm": 0.2, "tangent": True}, targets["circle"]),
                ("pull", {"id": "pull+0.1", "kind": "pull", "size_mm": 0.1, "tangent": False}, targets["plane"]),
                ("pull", {"id": "pull+0.1", "kind": "pull", "size_mm": 0.1, "tangent": False}, targets["cylinder"]),
            ]
            for kind, op, target in plan:
                rec = self.trial(ctx, op, target)
                step = {"op": op["id"], "target": target["label"], "ok": rec["ok"] and rec.get("restored", False), "error": rec.get("error") or rec.get("script_error")}
                if kind == "pull" and rec.get("pull_ratio") is not None:
                    step["pull_ratio"] = rec["pull_ratio"]
                ctl["steps"].append(step)
                if not step["ok"]:
                    if kind == "chamfer":
                        raise ScriptError(
                            "%s: lo smusso da 1 mm sul foro del blocco di controllo non riesce (%s). Il blocco e' fatto dallo script: i modelli non c'entrano."
                            % (SCRIPT_BUG, step["error"] or "restituisce errore")
                        )
                    self.unavailable.add(kind)
            ctl["ok"] = True
            ctl["note"] = "smusso e foro ok" + ("; NON utilizzabili e saltati nei modelli: " + ", ".join(sorted(self.unavailable)) if self.unavailable else "; raccordo e premi/tira ok")
        except ScriptError as ex:
            ctl["note"] = str(ex)
            raise
        except Cancelled:
            raise
        except Exception as ex:
            ctl["note"] = "%s: %s: %s" % (SCRIPT_BUG, type(ex).__name__, L.clip(str(ex)))
            raise ScriptError(ctl["note"] + "\n" + L.clip(traceback.format_exc(), 2000))
        finally:
            self.log.write("control_end", ok=ctl["ok"])
            self.checkpoint()
            if doc is not None:
                self.close_doc(doc)

    def build_block(self, design):
        """A block 20 x 20 x 10 mm with a hole of radius 3 mm along z at its centre: two sketches on the XY plane."""
        root = design.rootComponent
        sketch = root.sketches.add(root.xYConstructionPlane)
        sketch.sketchCurves.sketchLines.addTwoPointRectangle(adsk.core.Point3D.create(0, 0, 0), adsk.core.Point3D.create(2, 2, 0))
        root.features.extrudeFeatures.addSimple(sketch.profiles.item(0), adsk.core.ValueInput.createByReal(1.0), adsk.fusion.FeatureOperations.NewBodyFeatureOperation)
        hole = root.sketches.add(root.xYConstructionPlane)
        hole.sketchCurves.sketchCircles.addByCenterRadius(adsk.core.Point3D.create(1, 1, 0), 0.3)
        root.features.extrudeFeatures.addSimple(hole.profiles.item(0), adsk.core.ValueInput.createByReal(1.0), adsk.fusion.FeatureOperations.CutFeatureOperation)

    def control_targets(self, body):
        targets = {}
        for wanted in ("circle", "arc"):  # a rim that Fusion lists as arcs would do as well
            for i in range(body.edges.count):
                e = body.edges.item(i)
                if "circle" not in targets and CURVE.get(e.geometry.curveType) == wanted:
                    targets["circle"] = self.edge_target(e, i, "cerchio", "controllo: bordo del foro")
        for i in range(body.faces.count):
            f = body.faces.item(i)
            kind = SURFACE.get(f.geometry.surfaceType)
            if kind == "cilindro" and "cylinder" not in targets:
                targets["cylinder"] = self.face_target(f, i, "cilindro", "controllo: parete del foro")
            if kind == "piano" and "plane" not in targets:
                targets["plane"] = self.face_target(f, i, "piano", "controllo: faccia piana")
        for key in ("circle", "cylinder", "plane"):
            if key not in targets:
                raise ScriptError("%s: nel blocco di controllo manca: %s." % (SCRIPT_BUG, key))
        return targets

    # --- one model

    def process_model(self, index, path, resumed=None):
        """One model, from its import to the close of its document. `resumed`: the report of a model that a block interrupted: it is
        imported again (the first import stays in the report) and goes on with the first test that the report does not have."""
        name = os.path.basename(path)
        self.where = (index, name)
        model = resumed or {"file": name, "bytes": os.path.getsize(path), "status": "in_corso", "partial_reason": None, "import": {}, "geometry": {}, "survey": {}, "sample": {"edges": [], "faces": [], "bodies": [], "skipped": {}, "planned_tests": 0}}
        model.setdefault("survey", {})
        model["sample"].setdefault("bodies", [])  # a report of 1.3 that is resumed has neither
        if resumed is None:
            self.report["models"].append(model)
            self.log.write("model_start", model=name, index=index + 1, of=len(self.files))
        else:
            self.log.write("model_resume", model=name, index=index + 1, of=len(self.files))
        self.set_progress(index, 0.0, "Modello %d di %d: %s (importazione)" % (index + 1, len(self.files), name))
        self.checkpoint()
        ctx = doc = None
        try:
            survey_stop = resumed is not None and self.stop is not None and str(self.stop["op"]).startswith("check:")  # Fusion stopped in a check of the survey: the check is the block, the rest goes on
            plan_exists = resumed is not None and bool(model["sample"]["planned_tests"])
            if resumed is not None and (self.stop is None or self.stop["op"] is None or not (plan_exists or survey_stop)):
                # the process stopped in the import, the scan or between two tests: importing again could stop it again, so the model ends here
                raise ModelAbort("blocco: Fusion si e' fermato fuori da una prova (ultimo evento: %s): il resto del modello e' saltato" % (self.stop or {}).get("where"))
            self.log.write("import_start", model=name)
            first, self.first_import_done = not self.first_import_done, True
            again = {}  # a resumed model: the second import is only the way back to the model
            doc, design = self.import_model(path, again if resumed else model["import"])
            if doc is None and first and self.progress is not None and resumed is None:
                doc, design = self.import_without_progress(path, model)
            info = again if resumed else model["import"]
            self.log.write("import_end", model=name, ok=info["ok"], seconds=info["seconds"])
            if doc is None:
                if resumed is not None:
                    raise ModelAbort("il modello non si riapre dopo il blocco: il resto e' saltato")
                model["status"] = "errore_importazione"
                return
            ensure_parametric(design, {} if resumed else model["import"])
            if resumed is None:
                self.describe_import(design, model["import"])
            main = self.pick_main(design)
            if main is None:
                empty = not model["import"]["bodies"]
                model["status"], model["partial_reason"] = "parziale", "il documento non contiene corpi" if empty else "i corpi importati non si leggono (vedi body_list)"
                return
            ctx = ModelCtx(name, doc, design, main, lambda: self.reopen(ctx, path))
            ctx.blocked = model["import"].get("modeling_blocked")
            if survey_stop:
                hung = self.stop["op"][len("check:") :]
                model["survey"][hung] = {"status": "hang", "error": L.HANG_TEXT, "seconds": self.stop["seconds"]}
            if not plan_exists:
                self.survey(ctx, model)  # first of all: what Fusion makes of the model, with no operation, so that a block further on does not lose it
            deadline = L.Deadline(self.cfg["time_limit_s"])  # from here on: the scan and the tests
            if not plan_exists:
                targets = self.scan_and_sample(ctx, model, deadline)
                self.checkpoint()  # the plan is on disk before the first test: a run that Fusion stops can resume from it
            else:
                targets = self.resume_plan(model)
            if model["status"] == "in_corso":
                self.run_tests(ctx, model, targets, deadline, index)
            if model["status"] == "in_corso" and ctx.blocked:
                model["status"], model["partial_reason"] = "parziale", ctx.blocked
            if model["status"] == "in_corso":
                model["status"] = "ok"
        except Cancelled:
            model["status"] = "interrotto"
            raise
        except ModelAbort as ex:
            model["status"], model["partial_reason"] = "parziale", str(ex)
        except Exception:
            model["status"] = "errore_script"
            model["script_error"] = L.clip(traceback.format_exc(), 3000)
        finally:
            if doc is not None:
                self.close_doc(ctx.doc if ctx is not None else doc)
            self.log.write("model_end", model=name, status=model["status"])
            self.checkpoint()

    def target_of(self, kind, rec):
        """The way the tests reach the edge or face of a record of the sample (its position, to find it again after each undo)."""
        if kind == "edge":
            ref = {"index": rec["index"], "length_mm": rec["length_mm"], "point_mm": rec["point_mm"]}
        elif kind == "body":
            ref = {}
        else:
            ref = {"index": rec["index"], "area_mm2": rec["area_mm2"], "point_mm": rec["point_mm"]}
        return {"type": kind, "label": rec["id"], "ref": ref, "record": rec}

    def resume_plan(self, model):
        """The targets of a model that a block interrupted, in the order of its plan, from the report (it is the only place that has
        the plan); the test that Fusion did not return from is recorded as a block: no result, and the face is slow for the others."""
        self.set_battery_cap(model)
        targets = [self.target_of(kind, rec) for kind in ("edge", "body", "face") for rec in model["sample"][SAMPLE_KEY[kind]] if L.testable(rec)]
        for t in targets:
            if t["label"] == self.stop["target"] and self.stop["op"] not in t["record"]["tests"]:
                t["record"]["tests"][self.stop["op"]] = {"ok": False, "hang": True, "error": L.HANG_TEXT, "seconds": self.stop["seconds"]}
        return targets

    def describe_import(self, design, info):
        """The data of the import: bodies, solid or not, volume, area, box, units, warnings."""
        bodies = all_bodies(design)
        info["bodies"] = len(bodies)
        info["body_list"] = []
        volume = area = 0.0
        solids = 0
        low = high = None
        for ci, bi, body in bodies:
            m = measure(body)
            if m is None:
                if len(info["body_list"]) < 20:
                    info["body_list"].append({"name": getattr(body, "name", None), "unreadable": why_unreadable(body)})
                info["last_error"] = last_error(self.app)
                continue
            volume, area = volume + m["volume_mm3"], area + m["area_mm2"]
            solids += 1 if m["solid"] else 0
            box = bbox_mm(body)
            if box:
                low = box["min"] if low is None else [min(a, b) for a, b in zip(low, box["min"])]
                high = box["max"] if high is None else [max(a, b) for a, b in zip(high, box["max"])]
            if len(info["body_list"]) < 20:
                info["body_list"].append({"name": body.name, "solid": m["solid"], "volume_mm3": m["volume_mm3"], "area_mm2": m["area_mm2"], "faces": m["faces"], "edges": m["edges"]})
        info["solids"] = solids
        info["volume_mm3"], info["area_mm2"] = volume, area
        info["bbox_mm"] = {"min": low, "max": high} if low is not None else None
        try:
            info["units"] = design.unitsManager.defaultLengthUnits
        except Exception:
            info["units"] = None
        # Fusion's API has no channel for the import warnings; what it gives is the health of the timeline
        info["warnings"] = []
        try:
            timeline = design.timeline
            info["timeline_items"] = [timeline.item(i).name for i in range(min(timeline.count, 10))]  # what the import left in the history
            for i in range(min(timeline.count, 200)):
                item = timeline.item(i)
                state = HEALTH.get(item.healthState, "unknown")
                if state not in ("healthy", "suppressed"):
                    info["warnings"].append(L.clip("%s: %s %s" % (item.name, state, item.errorOrWarningMessage or "")))
        except Exception:
            pass

    def pick_main(self, design):
        """The body the tests run on: the solid with the most faces (else the body with the most faces)."""
        best = None
        for ci, bi, body in all_bodies(design):
            m = measure(body)
            if m is None:
                continue
            key = (m["solid"], m["faces"])
            if best is None or key > best[0]:
                best = (key, (ci, bi))
        return None if best is None else best[1]

    def reopen(self, ctx, path):
        """The model came back from a test different from before: close it (nothing saved) and import it again."""
        ctx.reopens += 1
        self.log.write("reopen", model=ctx.name, count=ctx.reopens)
        if ctx.reopens > self.cfg["max_reopens"]:
            raise ModelAbort("il modello torna sporco dopo le prove (riaperto %d volte): il resto e' saltato" % self.cfg["max_reopens"])
        self.close_doc(ctx.doc)
        doc, design = self.import_model(path, {})
        if doc is None:
            raise ModelAbort("il modello non si riapre dopo una prova che lo aveva sporcato")
        ensure_parametric(design, {})
        ctx.doc, ctx.design = doc, design

    # --- scan

    def scan_and_sample(self, ctx, model, deadline):
        """Count faces and edges of every body (and the tangent chains), and choose the sample on the main body. Returns the
        targets in the order they will be tried: round robin over the classes, so that a time limit cuts them evenly."""
        cfg = self.cfg
        self.log.write("scan_start", model=ctx.name)
        geo = model["geometry"]
        geo.update({"faces_total": 0, "faces_scanned": 0, "faces_by_type": {}, "faces_le3_edges": 0, "edges_total": 0, "edges_scanned": 0, "edges_by_class": {}, "unreadable": 0})
        chain_sizes, chain_of = [], {}
        pool_e = {c: [] for c in L.EDGE_CLASSES}
        pool_f = {c: [] for c in L.FACE_CLASSES}
        self.scan_ticks, self.scan_geo, cut = 0, geo, False
        self.edge_index = {}
        for ci, bi, body in all_bodies(ctx.design):
            if cut:
                break
            is_main = (ci, bi) == ctx.main
            faces, edges = body.faces, body.edges
            geo["faces_total"] += faces.count
            geo["edges_total"] += edges.count
            for i in range(0, faces.count, max(1, -(-faces.count // cfg["max_scan_faces"]))):
                if self.scan_tick(deadline):
                    cut = True
                    break
                try:
                    self.scan_face(faces.item(i), i, is_main, geo, pool_f)
                except SCRIPT_BUG_TYPES:
                    raise
                except Exception:  # a face Fusion cannot read: counted, not fatal
                    geo["unreadable"] += 1
            seen = set()
            for i in range(0, edges.count, max(1, -(-edges.count // cfg["max_scan_edges"]))):
                if cut or self.scan_tick(deadline):
                    cut = True
                    break
                try:
                    self.scan_edge(edges.item(i), i, is_main, geo, pool_e, chain_sizes, chain_of, seen)
                except SCRIPT_BUG_TYPES:
                    raise
                except Exception:
                    geo["unreadable"] += 1
        geo["chains"] = L.chain_histogram(chain_sizes)
        notes = []
        if geo["faces_scanned"] < geo["faces_total"] or geo["edges_scanned"] < geo["edges_total"]:
            notes.append("scansione di %d facce su %d e di %d spigoli su %d" % (geo["faces_scanned"], geo["faces_total"], geo["edges_scanned"], geo["edges_total"]))
        if geo["unreadable"]:
            notes.append("%d facce o spigoli non leggibili" % geo["unreadable"])
        if cut:
            notes.append("scansione interrotta dal limite di tempo: nessuna prova, il campione sarebbe diverso da una volta all'altra")
            model["status"], model["partial_reason"] = "parziale", "limite di tempo (%d s) nella scansione" % cfg["time_limit_s"]
        geo["scan_note"] = "; ".join(notes)
        body = ctx.body()
        geo["main_body"] = {"index": list(ctx.main), "name": body.name if body else None, "measure": measure(body) if body else None}
        self.log.write("scan_end", model=ctx.name, faces=geo["faces_total"], edges=geo["edges_total"])
        if cut:
            return []
        self.checkpoint()  # the geometry read so far is on disk before the search for the targets, which can be slow enough to be stopped
        return self.choose_sample(ctx, model, body, pool_e, pool_f, chain_of)

    def scan_tick(self, deadline):
        """Every 200 items of the scan: a sign of life (`beat`), let Fusion breathe, honour Cancel, and say whether the time limit has passed."""
        self.scan_ticks += 1
        if self.scan_ticks % 200 == 1:
            g = self.scan_geo
            self.beat("scan_progress", "scansione: facce %d di %d, spigoli %d di %d" % (g["faces_scanned"], g["faces_total"], g["edges_scanned"], g["edges_total"]), faces=g["faces_scanned"], faces_of=g["faces_total"], edges=g["edges_scanned"], edges_of=g["edges_total"])
            self.check_cancel()
            return deadline.expired()
        return False

    def scan_face(self, f, i, is_main, geo, pool_f):
        surface = f.geometry
        kind = SURFACE.get(surface.surfaceType, "altro") if surface is not None else "altro"
        area = L.cm2_to_mm2(f.area)
        n_edges = f.edges.count
        cell = geo["faces_by_type"].setdefault(kind, {"count": 0, "area_mm2": 0.0})
        cell["count"] += 1
        cell["area_mm2"] += area
        geo["faces_scanned"] += 1
        if n_edges <= 3:
            geo["faces_le3_edges"] += 1
        if is_main and kind in pool_f and area >= self.cfg["min_face_mm2"]:
            pool_f[kind].append({"index": i, "area_mm2": area, "edges": n_edges, "point_mm": pt_mm(f.pointOnFace)})

    def scan_edge(self, e, i, is_main, geo, pool_e, chain_sizes, chain_of, seen):
        tid = e.tempId
        if is_main:
            self.edge_index[tid] = i
        kind, degree = curve_info(e.geometry)
        cls = L.edge_class(kind, degree)
        geo["edges_by_class"][cls] = geo["edges_by_class"].get(cls, 0) + 1
        geo["edges_scanned"] += 1
        if tid not in seen:  # one call per chain: the chain brings along the other edges it contains
            chain = e.tangentiallyConnectedEdges
            size = chain.count if chain is not None else 1
            chain_sizes.append(size)
            members = [tid] + ([_cast(adsk.fusion.BRepEdge, chain.item(j)).tempId for j in range(size)] if chain is not None else [])
            for t in members:
                seen.add(t)
                if is_main:
                    chain_of[t] = size
        length = L.cm_to_mm(e.length)
        if is_main and cls in pool_e and length >= self.cfg["min_edge_mm"]:
            pool_e[cls].append({"index": i, "length_mm": length, "point_mm": pt_mm(e.pointOnEdge), "tid": tid, "curve": kind, "degree": degree})

    def edge_target(self, e, index, cls, label):
        return {"type": "edge", "label": label, "ref": {"index": index, "length_mm": L.cm_to_mm(e.length), "point_mm": pt_mm(e.pointOnEdge)}, "class": cls}

    def face_target(self, f, index, cls, label):
        return {"type": "face", "label": label, "ref": {"index": index, "area_mm2": L.cm2_to_mm2(f.area), "point_mm": pt_mm(f.pointOnFace)}, "class": cls}

    def choose_sample(self, ctx, model, body, pool_e, pool_f, chain_of):
        """The sample and the plan: the targets of the kit, then the random sample (round robin over the classes, so that a time limit cuts
        evenly), edges before faces (a Fusion that hangs does it on Press/Pull: let it cost the least)."""
        cfg = self.cfg
        sample, skipped = model["sample"], model["sample"]["skipped"]
        self.set_battery_cap(model)
        fixed_e, fixed_f, only = self.resolve_targets(ctx, model, body, chain_of)
        used_e, used_f = {r["index"] for r in fixed_e}, {r["index"] for r in fixed_f}  # a target is not sampled twice
        per_e, per_f = [], []
        for cls in () if only else L.EDGE_CLASSES:
            picked = []
            ordered = L.sample_order(pool_e[cls], lambda c: L.edge_key(c["point_mm"], c["length_mm"]))
            for cand in ordered[: cfg["max_candidates_per_class"]]:
                if len(picked) >= cfg["edges_per_class"]:
                    break
                if cand["index"] in used_e:
                    continue
                record, reason = self.describe_edge(ctx, body, cand, cls, chain_of, "%s#%d" % (cls, len(picked) + 1))
                if record is None:
                    skipped[cls + ": " + reason] = skipped.get(cls + ": " + reason, 0) + 1
                else:
                    picked.append(record)
            per_e.append(picked)
        for cls in () if only or not self.ops_for("face") else L.FACE_CLASSES:
            picked = []
            for cand in [c for c in L.sample_order(pool_f[cls], lambda c: L.edge_key(c["point_mm"], c["area_mm2"])) if c["index"] not in used_f][: cfg["faces_per_class"]]:
                f = body.faces.item(cand["index"])
                info = face_surface_info(f.geometry)
                rec = {"id": "%s#%d" % (cls, len(picked) + 1), "class": cls, "geometry_type": info["geometry_type"], "index": cand["index"], "point_mm": cand["point_mm"], "area_mm2": cand["area_mm2"], "edges": cand["edges"], "tests": {}}
                rec.update({k: info[k] for k in ("radius_mm", "normal", "axis") if k in info})
                picked.append(rec)
            per_f.append(picked)
        targets = []
        for kind, fixed, per_class in (("edge", fixed_e, per_e), ("body", [], []), ("face", fixed_f, per_f)):
            ordered = list(fixed)
            for k in range(max([len(p) for p in per_class] + [0])):  # the first of each class, then the second of each...
                ordered += [picked[k] for picked in per_class if k < len(picked)]
            if kind == "body" and self.ops_for("body"):
                ordered = [{"id": "corpo", "class": "corpo", "tests": {}}]  # the operations of the whole body, once, after the edges and before the faces (Press/Pull blocks the most)
            for rec in ordered:
                sample[SAMPLE_KEY[kind]].append(rec)
                if L.testable(rec):
                    targets.append(self.target_of(kind, rec))
        sample["planned_tests"] = sum(len(ops) for _, _, ops in self.plan(targets))
        return targets

    # --- the targets of the kit

    def resolve_targets(self, ctx, model, body, chain_of):
        """The targets of this model (the file of `L.targets_path`) found in its body: ([edge records], [face records], only). What was
        asked and found goes in model["targets"]. A targets file that is missing or does not read is said in the report and the model gets
        the random sample; so does a model where the search by position fails with an error on every target (the API, not the model)."""
        cfg, name = self.cfg, ctx.name
        rel, source = L.targets_path(name, cfg, self.input_dir)
        if rel is None:
            if cfg["targets_only"]:
                model["targets"] = {"source": "config", "path": "-", "only": False, "error": "targets_only senza file di bersagli"}
            return [], [], False
        info = model["targets"] = {"source": source, "path": rel, "only": False}
        try:
            asked, notes = L.load_targets(os.path.join(self.input_dir, rel))
        except ValueError as ex:
            info["error"] = L.clip(str(ex))
            self.report["config_warnings"].append("%s: bersagli %s non usati, campione a caso: %s" % (name, rel, info["error"]))
            return [], [], False
        only = cfg["targets_only"] if cfg["targets_only"] is not None else source == "convenzione"
        box = bbox_mm(body)
        tol_cm = L.mm_to_cm(1e-4 * math.dist(box["min"], box["max"])) if box else -1.0  # the point is on the face within 1e-4 of the diagonal (the kit's notes)
        found, errors, total = {"edge": [], "face": []}, 0, 0
        wanted = sum(len(asked[kind + "s"]) for kind in found if self.ops_for(kind))
        info.update(only=only, total=wanted, found=0)  # what the report says if Cancel stops the search: how far it got
        for kind in ("edge", "face"):
            if not self.ops_for(kind) or not asked[kind + "s"]:  # the indices of thousands of faces are not read for a list of edges
                continue
            collection = body.edges if kind == "edge" else body.faces
            index_of = dict(self.edge_index) if kind == "edge" else {}
            read = set(index_of.values())  # a tempId costs ~11 ms on a big file: only the edges that the scan skipped (its stride) are read now
            todo = [i for i in range(collection.count) if i not in read]
            for n, i in enumerate(todo):  # thousands of calls on a big file: a sign of life from time to time
                index_of[collection.item(i).tempId] = i
                if n % 200 == 0:
                    self.beat("target_index", "bersagli: leggo %s %d di %d" % ("gli spigoli" if kind == "edge" else "le facce", n, len(todo)), kind=kind, done=n, of=len(todo))
            for k, want in enumerate(asked[kind + "s"], 1):
                total += 1
                rec_id = "bersaglio-%s#%d" % ("spigolo" if kind == "edge" else "faccia", k)
                self.status("cerco il bersaglio %d di %d" % (total, wanted))  # each search is one or two slow calls: say which, before it
                self.log.write("target_search_start", model=name, kind=kind, k=total, of=wanted)  # a Fusion that stops inside the search leaves this as the last line
                started = time.perf_counter()
                try:
                    entity, turned, why = self.find_at(body, collection, index_of, want, kind, tol_cm)
                    rec = None if entity is None else self.target_record(ctx, body, entity, index_of[entity.tempId], kind, rec_id, chain_of)
                except Exception as ex:
                    rec, why, errors = None, "errore: %s: %s" % (type(ex).__name__, L.clip(str(ex), 200)), errors + 1
                if rec is None:
                    rec = {"id": rec_id, "class": L.CLASS_OF_KIND[want["kind"]], "index": None, "point_mm": want["point_mm"], "tests": {}, "target": {"found": False, "reason": why}}
                    rec.update({"length_mm": want["length_mm"], "mid_mm": want["point_mm"]} if kind == "edge" else {"area_mm2": want["area_mm2"]})
                else:
                    rec["target"] = dict(rec.get("target", {}), found=True, turned=turned)
                rec["target"].update(index=k, why=want["why"], declared=want["kind"], asked_mm=want["length_mm" if kind == "edge" else "area_mm2"])  # the size asked (mm or mm2), next to the one found: the nearest is taken, never refused
                found[kind].append(rec)
                info["found"] += rec["target"]["found"]
                self.log.write("target_search", model=name, kind=kind, k=total, of=wanted, seconds=round(time.perf_counter() - started, 3), found=rec["target"]["found"])
        if only and total and errors == total:
            only = False
            notes.append("la ricerca per posizione ha dato errore su tutti i bersagli: campione a caso")
        n_found = sum(1 for recs in found.values() for r in recs if r["target"]["found"])
        info.update(only=only, total=total, found=n_found, not_found=total - n_found, notes=notes)
        return found["edge"], found["face"], only

    def find_at(self, body, collection, index_of, want, kind, tol_cm):
        """The face (or edge) of `body` at the point of a target and of its kind (any kind for "any"), tried in the frame of the file and turned the way
        Fusion turns a file whose axis up is Y (x, y, z of the file are x, z, -y in Fusion): (entity, turned, why not). The search is
        the component's, so what it finds in another body is left out: a tempId is only unique within its body, hence the check
        that the entity of the main body with that tempId is in the same place."""
        is_edge = kind == "edge"
        entity_type = adsk.fusion.BRepEntityTypes.BRepEdgeEntityType if is_edge else adsk.fusion.BRepEntityTypes.BRepFaceEntityType
        x, y, z = want["point_mm"]
        size = want["length_mm" if is_edge else "area_mm2"]
        actual = (lambda e: L.cm_to_mm(e.length)) if is_edge else (lambda e: L.cm2_to_mm2(e.area))
        place = (lambda e: pt_mm(e.pointOnEdge)) if is_edge else (lambda e: pt_mm(e.pointOnFace))
        other_kinds = set()
        for turned, p in enumerate(([x, y, z], [x, z, -y])):
            hits = body.parentComponent.findBRepUsingPoint(adsk.core.Point3D.create(*[L.mm_to_cm(v) for v in p]), entity_type, tol_cm, False)  # False: not only what is visible
            right = []
            for i in range(hits.count if hits is not None else 0):
                e = _cast(adsk.fusion.BRepEdge if is_edge else adsk.fusion.BRepFace, hits.item(i))
                mine = collection.item(index_of[e.tempId]) if e.tempId in index_of else None
                if mine is None or abs(actual(mine) - actual(e)) > 1e-4 * actual(e) + 1e-6 or math.dist(place(mine), place(e)) > 1e-3:
                    continue
                name = curve_info(e.geometry)[0] if is_edge else SURFACE.get(e.geometry.surfaceType, "altro")
                found_kind = (L.EDGE_KIND_OF if is_edge else L.FACE_KIND_OF).get(name, "other")
                if want["kind"] in ("any", found_kind):
                    right.append(e)
                else:
                    other_kinds.add(found_kind)
            if right:  # on a joint of several: the one nearest in size
                return min(right, key=lambda e: abs(actual(e) - size) if size else 0.0), bool(turned), ""
        if other_kinds:
            return None, False, "tipo diverso (trovato: %s)" % ", ".join(sorted(other_kinds))
        return None, False, "nessuno spigolo nel punto" if is_edge else "nessuna faccia nel punto"

    def target_record(self, ctx, body, e, index, kind, rec_id, chain_of):
        """The record of the sample for a target found as `e` (the entity number `index` of the main body), like the random sample's, so that the
        tools that pair by position work on it. An edge that cannot take the test (one face, a seam) is `unfit`, said and not tried."""
        if kind == "face":
            info = face_surface_info(e.geometry)
            rec = {"id": rec_id, "class": SURFACE.get(e.geometry.surfaceType, "altro"), "geometry_type": info["geometry_type"], "index": index, "point_mm": pt_mm(e.pointOnFace), "area_mm2": L.cm2_to_mm2(e.area), "edges": e.edges.count, "tests": {}}
            rec.update({k: info[k] for k in ("radius_mm", "normal", "axis") if k in info})
            return rec
        name, degree = curve_info(e.geometry)
        cls = L.edge_class(name, degree)
        cand = {"index": index, "length_mm": L.cm_to_mm(e.length), "point_mm": pt_mm(e.pointOnEdge), "tid": e.tempId, "curve": name, "degree": degree}
        rec, reason = self.describe_edge(ctx, body, cand, cls, chain_of, rec_id, strict=False)
        if rec is None:
            rec = {"id": rec_id, "class": cls, "curve": name, "geometry_type": geometry_type(e.geometry), "index": index, "point_mm": cand["point_mm"], "length_mm": cand["length_mm"], "tests": {}, "target": {"unfit": reason}}
        return rec

    def describe_edge(self, ctx, body, cand, cls, chain_of, label, strict=True):
        """The record of a candidate edge (where it is, its faces, its chain) or (None, why it is not a good test). `strict` False (an edge
        that the kit asked for) keeps the edges whose faces are nearly tangent or are not planes: those are the point of some targets."""
        cfg = self.cfg
        e = ctx.edge(body, {"index": cand["index"], "length_mm": cand["length_mm"], "point_mm": cand["point_mm"]})
        if e is None:
            return None, "non ritrovato"
        faces = e.faces
        if faces.count != 2:
            return None, "non ha due facce"
        f1, f2 = faces.item(0), faces.item(1)
        if f1.tempId == f2.tempId:
            return None, "cucitura (una faccia sola)"
        evaluator = e.evaluator
        ok, p0, p1 = evaluator.getParameterExtents()
        if not ok:
            return None, "curva non valutabile"
        ok, mid = evaluator.getPointAtParameter((p0 + p1) / 2.0)
        if not ok:
            return None, "curva non valutabile"
        surfaces = [f1.geometry, f2.geometry]
        ok1, n1 = surfaces[0].evaluator.getNormalAtPoint(mid)
        ok2, n2 = surfaces[1].evaluator.getNormalAtPoint(mid)
        dev = L.dihedral_deviation_deg(vec(n1), vec(n2)) if ok1 and ok2 else None
        if strict and (dev is None or dev < cfg["min_angle_deg"]):
            return None, "facce quasi tangenti (angolo sotto %g gradi)" % cfg["min_angle_deg"]
        infos = [face_surface_info(s) for s in surfaces]
        if strict and cls in ("segmento", "polilinea") and not all(i["type"] == "piano" for i in infos):
            return None, "non sta tra due facce piane"
        ok, start, end = evaluator.getEndPoints()
        record = {
            "id": label,
            "class": cls,
            "curve": cand["curve"],
            "geometry_type": geometry_type(e.geometry),
            "degree": cand["degree"],
            "index": cand["index"],
            "point_mm": cand["point_mm"],
            "length_mm": cand["length_mm"],
            "mid_mm": pt_mm(mid),
            "closed": bool(ok and start.distanceTo(end) < 1e-6),
            "tolerant": bool(e.isTolerant),
            "tolerance_mm": L.cm_to_mm(e.tolerance) if e.isTolerant else 0.0,
            "chain": chain_of.get(cand["tid"]),
            "dihedral_deg": None if dev is None else round(dev, 3),
            "faces": [dict(info, area_mm2=L.cm2_to_mm2(f.area), edges=f.edges.count) for info, f in zip(infos, (f1, f2))],
            "tests": {},
        }
        if cls in ("cerchio", "arco"):
            record["circle_fit"] = self.fit_of(e, surfaces, infos)
        return record, ""

    def fit_of(self, e, surfaces, infos):
        circle = _cast(adsk.core.Circle3D if CURVE.get(e.geometry.curveType) == "circle" else adsk.core.Arc3D, e.geometry)
        center, normal = pt_mm(circle.center), vec(circle.normal)
        fits = []
        for surface, info in zip(surfaces, infos):
            kind = info["type"]
            if kind == "piano":
                plane = _cast(adsk.core.Plane, surface)
                fit = L.circle_fit(center, normal, pt_mm(plane.origin), vec(plane.normal), True)
            elif kind in ("cilindro", "cono"):
                shape = _cast(adsk.core.Cylinder if kind == "cilindro" else adsk.core.Cone, surface)
                fit = L.circle_fit(center, normal, pt_mm(shape.origin), vec(shape.axis), False)
            else:
                fit = None
            fits.append(dict(fit, surface=kind) if fit else {"surface": kind})
        return fits

    # --- the survey: checks that read the model (a sketch or the twin file that they bring in is taken back), each of its own

    def blocked_ops(self, name):
        """The ids of the checks (`check:NAME`) and of the battery tests that Fusion did not return from in THIS FILE (the report's `hangs`): they are not tried again there. A block
        in one file is not a reason to skip the same check in the others (in round 9 one block of `chains` took the check off 74 files)."""
        return {h["op"] for h in self.report.get("hangs", []) if h.get("op") and h.get("model") == name}

    def survey(self, ctx, model):
        """The checks of `survey` in the config that the model does not have yet (a run that resumes has them), in the order of L.SURVEY_CHECKS. Each check
        is its own try (`run_check`): what Fusion has and does not have, and what it says, is the result. The twin file and whatever a check
        left in the timeline are taken back at the end; a model that does not come back as it was is imported again."""
        todo = [c for c in self.cfg["survey"] if c not in model["survey"]]
        if not todo:
            return
        ctx.survey = model["survey"]
        deadline = L.Deadline(self.cfg["survey_limit_s"])
        count, before = timeline_count(ctx.design), measure(ctx.body())
        for name in todo:
            model["survey"][name] = self.run_check(ctx, name, deadline)
            self.checkpoint_soon()
        self.drop_pair(ctx)
        try:
            rollback_timeline(ctx.design, count)
        except Exception:  # the check that comes next finds the model dirty and imports it again
            pass
        again = ctx.body()
        if before is not None and not L.volume_restored(before, measure(again) if again is not None else None):
            self.make_clean(ctx, {})
        self.checkpoint()

    def run_check(self, ctx, name, deadline):
        """One check: {"status": "ok" | "api_missing" | "error" | "skipped" | "hang", "seconds", "data" or "api_missing" (the name that this Fusion lacks) or "error"}.
        A line `op_start` with `check:NAME` is written before, so that a block is found where it was."""
        op, rec = "check:" + name, {}
        if op in self.blocked_ops(ctx.name):
            return {"status": "skipped", "skipped": "ha bloccato Fusion in un giro precedente su questo file"}
        if name in PAIR_CHECKS and not self.cfg["pair"]:
            return {"status": "skipped", "skipped": "nessun file gemello (`pair`)"}
        if ctx.blocked and name in MODELING_CHECKS:
            return {"status": "error", "error": ctx.blocked}
        if deadline.expired():
            return {"status": "skipped", "skipped": "limite di tempo del survey (%d s)" % self.cfg["survey_limit_s"]}
        if name not in PAIR_CHECKS:
            self.drop_pair(ctx)  # the twin file is in the document only for the checks that need it (the export of `roundtrip` would carry it away)
        self.log.write("op_start", model=ctx.name, op=op, target="corpo")
        self.check_op = op
        self.status("survey, controllo %s" % name)  # the window says it before a call that may be long (and Cancel is honoured)
        count = timeline_count(ctx.design)
        started = time.perf_counter()
        try:
            rec = {"status": "ok", "data": getattr(self, "check_" + name)(ctx, deadline)}
        except (Cancelled, ModelAbort, ScriptError):
            raise
        except Exception as ex:  # Fusion's verdict or a name that this Fusion lacks: both are the result
            state, detail = L.check_status(ex)
            rec = {"status": state, ("api_missing" if state == "api_missing" else "error"): detail, "last_error": last_error(self.app)}
            if isinstance(ex, SCRIPT_BUG_TYPES) and state == "error":
                rec["script_error"] = L.clip(traceback.format_exc(), 1500)
        rec["seconds"] = round(time.perf_counter() - started, 3)
        try:
            if name not in PAIR_CHECKS:  # these three share the twin file, which `drop_pair` takes out
                rollback_timeline(ctx.design, count)
        except Exception as ex:
            rec["undo_note"] = L.clip("timeline: %s: %s" % (type(ex).__name__, ex))
        self.log.write("op_end", model=ctx.name, op=op, ok=rec["status"] == "ok", seconds=rec["seconds"], status=rec["status"], **({"api_missing": rec["api_missing"]} if "api_missing" in rec else {}))  # the matrix of the API is in the progress file too
        return rec

    def tick(self, deadline, what, i, n):
        """In a loop over all the faces or edges: every 200 items a sign of life (window and progress line), Cancel, and the survey's time limit."""
        if i % 200 == 0:
            self.beat("survey_progress", "survey, %s: %d di %d" % (what, i, n), op=self.check_op, target="corpo", what=what, done=i, of=n)  # `op` and `target`: the line says which check a block is in
            self.check_cancel()
            if deadline.expired():
                raise SurveyTimeout("limite di tempo del survey (%d s) a %d di %d (%s)" % (self.cfg["survey_limit_s"], i, n, what))

    def safely(self, info, key, get):
        """info[key] = get(), or info["errors"][key] = the reason: a part of a check that Fusion cannot give does not take the rest with it."""
        try:
            info[key] = get()
        except (Cancelled, ModelAbort, ScriptError):
            raise
        except Exception as ex:
            state, detail = L.check_status(ex)
            info.setdefault("errors", {})[key] = ("api_missing: " if state == "api_missing" else "") + detail

    def check_census(self, ctx, deadline):
        """Every face by type of surface and of API class, every edge by type of curve; the 20 smallest of each, the slivers by fraction of the body's area."""
        body = ctx.body()
        faces, edges = body.faces, body.edges
        rows, geom, unmeasured = [], {}, 0
        for i in range(faces.count):
            self.tick(deadline, "tipi di faccia", i, faces.count)
            f = faces.item(i)
            surface = f.geometry
            kind = SURFACE.get(surface.surfaceType, "altro") if surface is not None else "altro"
            name = geometry_type(surface)
            geom[name] = geom.get(name, 0) + 1
            area = safe_area(f)
            if area is None:
                unmeasured += 1
                continue
            rows.append((i, kind, area))
        total = sum(r[2] for r in rows)
        types, degrees, small = {}, {}, []
        for i in range(edges.count):
            self.tick(deadline, "tipi di spigolo", i, edges.count)
            e = edges.item(i)
            kind, degree = curve_info(e.geometry)
            length = L.cm_to_mm(e.length)
            cell = types.setdefault(kind, {"count": 0, "length_mm": 0.0})
            cell["count"] += 1
            cell["length_mm"] += length
            if degree is not None:
                degrees[str(degree)] = degrees.get(str(degree), 0) + 1
            small.append((length, kind, i))
        small.sort()
        return {
            "faces_total": faces.count,
            "edges_total": edges.count,
            "area_mm2": total,
            "faces": dict(L.type_census(rows, total), geometry_types=geom, unmeasured=unmeasured),  # faces whose area Fusion would not give: counted, left out of the areas
            "edges": {"types": types, "nurbs_degrees": degrees, "smallest": [[round(a, 6), k, i] for a, k, i in small[:20]]},
        }

    def check_chains(self, ctx, deadline):
        """The tangent chains as Fusion sees them, for ALL the faces (BRepFace.tangentiallyConnectedFaces: its list is kept raw, and the chain is the connected component of the
        faces that the lists join) and for all the edges (once per chain), no operation. `rows`: [face index, chain size, raw list size, type, area mm2, centroid x y z mm]: what lets
        ours and the original be paired face by face by place. Fusion's list is the WHOLE chain of the face, itself left out (all 10,000 faces of round 9: raw size = chain size - 1), and
        asking it costs by the size of the chain, for every face of it: 286 s on a file of 2,036 faces. So a face of a chain that an earlier list already gave is not asked (its raw size is
        the chain's less one), but every `chains_check_every`-th is asked for its count and compared; one that differs is `mismatch` and from there every face is asked. After `chains_limit_s`
        the check keeps what it has (`partial` says how far it got). `calls`: how many faces were asked, inferred, compared, and how many differed."""
        body = ctx.body()
        faces, edges = body.faces, body.edges
        every, limit, partial = self.cfg["chains_check_every"], L.Deadline(self.cfg["chains_limit_s"]), ""
        meta, links, raw, known = [], [], {}, {}  # known: tempId -> size of the chain that a list gave for it
        calls = {"asked": 0, "inferred": 0, "compared": 0, "mismatch": 0}
        for i in range(faces.count):
            self.tick(deadline, "catene di facce", i, faces.count)
            if limit.expired():
                partial = "limite di tempo chains_limit_s (%g s): facce %d di %d, spigoli 0 di %d" % (self.cfg["chains_limit_s"], i, faces.count, edges.count)
                break
            f = faces.item(i)
            tid = f.tempId
            size = known.get(tid)
            if size and every and i % every and calls["compared"] >= FIRST_COMPARED:
                k = size - 1  # inferred: the list of an earlier face of the chain was the whole chain
                calls["inferred"] += 1
            else:
                near = f.tangentiallyConnectedFaces
                k = near.count if near is not None else 0
                calls["asked" if not size else "compared"] += 1
                if not (size and every and k == size - 1):  # a known chain that the count confirms: nothing to read
                    if size and every:
                        calls["mismatch"] += 1
                        every = 0  # the lists are not whole chains: ask every face, as 1.4 did
                    members = [_cast(adsk.fusion.BRepFace, near.item(j)).tempId for j in range(k)] if near is not None else []
                    links += [(tid, t) for t in members]
                    for t in members + [tid]:
                        known[t] = k + 1
            raw[str(k)] = raw.get(str(k), 0) + 1
            surface = f.geometry
            kind = SURFACE.get(surface.surfaceType, "altro") if surface is not None else "altro"
            meta.append((i, tid, k, kind, safe_area(f) or 0.0, pt_mm(f.centroid)))
        size = L.components(list({m[1] for m in meta} | {t for _, t in links}), links)  # the faces that a list names but the loop did not reach count in the chain
        by_type, rows = {}, []
        for i, tid, k, kind, area, c in meta:
            cell = by_type.setdefault(kind, {"isolated": 0, "chained": 0})
            cell["isolated" if size[tid] == 1 else "chained"] += 1
            rows.append([i, size[tid], k, kind, round(area, 4)] + [round(v, 4) for v in c])
        counts, sizes = {}, []
        for tid in (m[1] for m in meta):
            counts[size[tid]] = counts.get(size[tid], 0) + 1
        for v, c in counts.items():
            sizes += [v] * (c // v)  # a chain of v faces is v values of `size`
        seen, edge_sizes = set(), []
        for i in range(0 if partial else edges.count):
            self.tick(deadline, "catene di spigoli", i, edges.count)
            if limit.expired():
                partial = "limite di tempo chains_limit_s (%g s): facce %d di %d, spigoli %d di %d" % (self.cfg["chains_limit_s"], faces.count, faces.count, i, edges.count)
                break
            e = edges.item(i)
            if e.tempId in seen:
                continue
            chain = e.tangentiallyConnectedEdges
            n = chain.count if chain is not None else 1
            edge_sizes.append(n)
            seen.update([e.tempId] + [_cast(adsk.fusion.BRepEdge, chain.item(j)).tempId for j in range(n)])
        curved = [v for k, v in by_type.items() if k != "piano"]
        out = {
            "faces_total": faces.count,
            "components": L.chain_histogram(sizes),
            "raw": raw,
            "by_type": by_type,
            "curved_isolated": sum(v["isolated"] for v in curved),
            "curved_chained": sum(v["chained"] for v in curved),
            "edges": L.chain_histogram(edge_sizes),
            "calls": calls,
            "rows": rows[: self.cfg["max_scan_faces"]],
        }
        if partial:
            out["partial"] = partial
        return out

    def check_physical(self, ctx, deadline):
        """Volume, area, centre of mass and principal moments of every body with the high accuracy (+-0.1%), next to what the body itself says, and its health:
        solid, valid, shells (and how many are closed), lumps, vertices. More than one body, or a shell that is not closed, is a defect of the file."""
        out = []
        for n, (ci, bi, body) in enumerate(all_bodies(ctx.design)):
            if n >= 20:
                break
            info = {"component": ci, "index": bi, "name": body.name, "solid": bool(body.isSolid), "valid": bool(body.isValid), "faces": body.faces.count, "edges": body.edges.count}
            self.safely(info, "body_volume_mm3", lambda: L.cm3_to_mm3(body.volume))
            self.safely(info, "body_area_mm2", lambda: L.cm2_to_mm2(body.area))
            props = body.getPhysicalProperties(adsk.fusion.CalculationAccuracy.HighCalculationAccuracy)
            info.update(volume_mm3=L.cm3_to_mm3(props.volume), area_mm2=L.cm2_to_mm2(props.area), center_mm=pt_mm(props.centerOfMass), accuracy=str(props.accuracy))
            self.safely(info, "principal_moments_kgcm2", lambda: list(props.getPrincipalMomentsOfInertia()[1:]))
            self.safely(info, "shells", lambda: body.shells.count)
            self.safely(info, "closed_shells", lambda: sum(1 for k in range(body.shells.count) if body.shells.item(k).isClosed))
            self.safely(info, "lumps", lambda: body.lumps.count)
            self.safely(info, "vertices", lambda: body.vertices.count)
            out.append(info)
        return {"bodies": out}

    def ensure_pair(self, ctx):
        """The twin file (config `pair`: the original CAD of the part) next to the model, in the same document, with its body as Fusion gives it: {"body", "occurrences"}.
        Imported once for the three checks that need it; what the import gives is the entry `pair_import` of the survey (the exception is kept: the other checks do not try again)."""
        if isinstance(ctx.pair, Exception):
            raise ctx.pair
        if ctx.pair is not None:
            return ctx.pair
        started = time.perf_counter()
        count = timeline_count(ctx.design)
        try:
            path = os.path.join(self.input_dir, self.cfg["pair"])
            if not os.path.isfile(path):
                raise RuntimeError("il file gemello non c'e': %s" % path)
            options = self.app.importManager.createSTEPImportOptions(path)
            options.isViewFit = False
            imported = self.app.importManager.importToTarget2(options, ctx.design.rootComponent)
            if imported is None or imported.count == 0:
                raise RuntimeError("importToTarget2 non ha restituito nulla")
            items = [imported.item(i) for i in range(imported.count)]
            bodies = []
            for item in items:
                bodies += occurrence_bodies(item) if hasattr(item, "bRepBodies") else [_cast(adsk.fusion.BRepBody, item)]
            if not bodies:
                raise RuntimeError("l'importazione non ha portato corpi")
            body = max(bodies, key=lambda b: b.faces.count)
            ctx.pair = {"body": body, "occurrences": items, "timeline": count}
            ctx.survey["pair_import"] = {"status": "ok", "seconds": round(time.perf_counter() - started, 3), "data": {"objects": len(items), "bodies": len(bodies), "faces": body.faces.count, "volume_mm3": L.cm3_to_mm3(body.volume)}}
        except (Cancelled, ModelAbort, ScriptError):
            raise
        except Exception as ex:
            state, detail = L.check_status(ex)
            ctx.survey["pair_import"] = {"status": state, ("api_missing" if state == "api_missing" else "error"): detail, "seconds": round(time.perf_counter() - started, 3)}
            ctx.pair = ex
            raise
        return ctx.pair

    def drop_pair(self, ctx):
        """The twin file out of the document: its occurrences deleted and the timeline taken back to what it was before the import."""
        pair = ctx.pair
        if not isinstance(pair, dict):
            return
        ctx.pair = None
        for occurrence in pair["occurrences"]:
            try:
                occurrence.deleteMe()
            except Exception:
                pass
        try:
            rollback_timeline(ctx.design, pair["timeline"])
        except Exception:  # the end of the survey finds the model dirty and imports it again
            pass

    def check_booleans(self, ctx, deadline):
        """The fidelity measured by the kernel of Fusion: ours and the original as temporary copies (nothing in the document), the volume of the intersection and of the
        two differences. The hypothesis: the two files are in the same frame (the STEP of ours is made on the original; the mean deviations mean something only if
        `bbox_shift_mm` is small). mean_out = volume of (ours - original) over our area: the mean distance by which ours stands out of the original; mean_in the other way."""
        ours, original = ctx.body(), self.ensure_pair(ctx)["body"]
        manager = adsk.fusion.TemporaryBRepManager.get()
        a, b = manager.copy(ours), manager.copy(original)

        def result(kind, target, tool):
            body = manager.copy(target)
            if not manager.booleanOperation(body, tool, kind):
                return {"error": "booleanOperation ha restituito False"}
            return {"volume_mm3": L.cm3_to_mm3(body.volume), "faces": body.faces.count, "lumps": body.lumps.count}

        out = {"ours_mm3": L.cm3_to_mm3(a.volume), "original_mm3": L.cm3_to_mm3(b.volume), "ours_area_mm2": L.cm2_to_mm2(a.area), "original_area_mm2": L.cm2_to_mm2(b.area)}
        for key, kind, target, tool in (("intersection", adsk.fusion.BooleanTypes.IntersectionBooleanType, a, b), ("ours_minus_original", adsk.fusion.BooleanTypes.DifferenceBooleanType, a, b), ("original_minus_ours", adsk.fusion.BooleanTypes.DifferenceBooleanType, b, a)):
            self.safely(out, key, lambda: result(kind, target, tool))
            if isinstance(out.get(key), dict) and "volume_mm3" in out[key]:
                out[key + "_mm3"] = out[key]["volume_mm3"]
        if "ours_minus_original_mm3" in out and out["ours_area_mm2"]:
            out["mean_out_mm"] = out["ours_minus_original_mm3"] / out["ours_area_mm2"]
        if "original_minus_ours_mm3" in out and out["original_area_mm2"]:
            out["mean_in_mm"] = out["original_minus_ours_mm3"] / out["original_area_mm2"]
        box_a, box_b = bbox_mm(ours), bbox_mm(original)
        if box_a and box_b:
            out["bbox_shift_mm"] = max(abs(x - y) for key in ("min", "max") for x, y in zip(box_a[key], box_b[key]))
            out["frame_ok"] = out["bbox_shift_mm"] <= 1e-3 * math.dist(box_a["min"], box_a["max"])
        return out

    def check_interference(self, ctx, deadline):
        """Design.analyzeInterference between ours and the original: the volumes of the overlap as Fusion makes them (transient bodies)."""
        original = self.ensure_pair(ctx)["body"]
        entities = adsk.core.ObjectCollection.create()
        entities.add(ctx.body())
        entities.add(original)
        feature_input = ctx.design.createInterferenceInput(entities)
        if feature_input is None:
            raise RuntimeError("createInterferenceInput ha restituito None")
        results = ctx.design.analyzeInterference(feature_input)
        if results is None:  # round 9: 24 of 48; in 22 of them the boolean intersection of the same two bodies failed (near-coincident faces): Fusion's answer, not a mistake of the call
            return {"no_result": True, "count": None, "volume_mm3": None}
        volumes = [L.cm3_to_mm3(results.item(i).interferenceBody.volume) for i in range(results.count)]
        return {"count": results.count, "volume_mm3": sum(volumes), "volumes_mm3": volumes[:20]}

    def sample_points(self, body, n, deadline):
        """At most `n` places on the body to measure from: its vertices (the places where a wrong face shows first) for a half of them and a point of faces spread by area for the rest."""
        vertices, faces = body.vertices, body.faces
        picked = [vertices.item(i) for i in L.sample_order(list(range(vertices.count)), lambda i: "v%d" % i)[: n // 2]]
        areas = []
        for i in range(faces.count):
            self.tick(deadline, "aree delle facce", i, faces.count)
            areas.append(safe_area(faces.item(i)) or 0.0)  # an unmeasurable face counts for nothing
        return picked + [faces.item(i).pointOnFace for i in L.pick_by_area(areas, n - len(picked))]

    def check_hausdorff(self, ctx, deadline):
        """The distance between the two bodies that Fusion measures (MeasureManager.measureMinimumDistance, point to body, on real bodies only): from `hausdorff_points`
        places of ours to the original and from as many of the original to ours, p50/p95/max in mm: the two one-sided distances of the Hausdorff distance, sampled.
        `centroid_to_ours_mm` says how Fusion reads a point inside a solid: 0 means that it measures to the solid and a place that is inside the other body reads 0 (only the
        deviations that stand out are seen); more than 0 means that it measures to the surface. Also `min_mm`, the distance between the two bodies (0 if they overlap)."""
        ours, original = ctx.body(), self.ensure_pair(ctx)["body"]
        measure_manager = self.app.measureManager
        out = {}
        for key, source, target in (("ours_to_original", ours, original), ("original_to_ours", original, ours)):
            places = self.sample_points(source, self.cfg["hausdorff_points"], deadline)
            values = []
            for i, place in enumerate(places):
                self.tick(deadline, "distanze " + key, i, len(places))
                values.append(L.cm_to_mm(measure_manager.measureMinimumDistance(place, target).value))
            out[key] = dict(L.percentiles(values), n=len(values))
        self.safely(out, "min_mm", lambda: L.cm_to_mm(measure_manager.measureMinimumDistance(ours, original).value))
        self.safely(out, "centroid_to_ours_mm", lambda: L.cm_to_mm(measure_manager.measureMinimumDistance(ours.getPhysicalProperties().centerOfMass, ours).value))
        return out

    def check_roundtrip(self, ctx, deadline):
        """Export the model to STEP with ExportManager, import the file again in a new document and compare: faces, edges, volume and area (the stability of the file through Fusion)."""
        path = os.path.join(self.output_dir, "roundtrip-%s" % ctx.name)
        manager = ctx.design.exportManager
        options = manager.createSTEPExportOptions(path, ctx.design.rootComponent)
        if options is None:
            raise RuntimeError("createSTEPExportOptions ha restituito None")
        started = time.perf_counter()
        if not manager.execute(options):
            raise RuntimeError("execute ha restituito False")
        out = {"export_s": round(time.perf_counter() - started, 3), "step_bytes": os.path.getsize(path)}
        info, doc = {}, None
        try:
            doc, design = self.import_model(path, info)
            if doc is None:
                raise RuntimeError("la reimportazione non riesce: %s" % info.get("error"))
            main = self.pick_main(design)
            again = components(design)[main[0]].bRepBodies.item(main[1]) if main else None
            a, b = measure(ctx.body()), measure(again) if again is not None else None
            if a is None or b is None:
                raise RuntimeError("il corpo reimportato non si legge")
            out.update(import_s=info["seconds"], bodies=[len(all_bodies(ctx.design)), len(all_bodies(design))], faces=[a["faces"], b["faces"]], edges=[a["edges"], b["edges"]], volume_mm3=[a["volume_mm3"], b["volume_mm3"]], area_mm2=[a["area_mm2"], b["area_mm2"]])
            out["volume_rel"] = abs(b["volume_mm3"] - a["volume_mm3"]) / a["volume_mm3"] if a["volume_mm3"] else None
        finally:
            if doc is not None:
                self.close_doc(doc)
            try:
                ctx.doc.activate()
                os.remove(path)
            except Exception:
                pass
        return out

    def offset_plane(self, comp, base, offset_cm):
        """A construction plane offset from `base` by `offset_cm` along its normal."""
        planes = comp.constructionPlanes
        plane_input = planes.createInput()
        if plane_input is None:
            raise RuntimeError("constructionPlanes.createInput ha restituito None")
        if not plane_input.setByOffset(base, adsk.core.ValueInput.createByReal(offset_cm)):
            raise RuntimeError("setByOffset ha restituito False")
        plane = planes.add(plane_input)
        if plane is None:
            raise RuntimeError("constructionPlanes.add ha restituito None")
        return plane

    def plane_through(self, comp, axis, point_mm):
        """The construction plane normal to the world axis `axis` (0 x, 1 y, 2 z) through a point (mm): the base plane of that axis offset by the distance of the point along ITS normal (the sign of the base planes is Fusion's)."""
        base = (comp.yZConstructionPlane, comp.xZConstructionPlane, comp.xYConstructionPlane)[axis]
        plane = _cast(adsk.core.Plane, base.geometry)
        offset = sum(n * (L.mm_to_cm(p) - o) for n, p, o in zip(vec(plane.normal), point_mm, (plane.origin.x, plane.origin.y, plane.origin.z)))
        return base if abs(offset) < 1e-9 else self.offset_plane(comp, base, offset)

    def check_sections(self, ctx, deadline):
        """The section of the body by each of the three planes through the middle of its box: how many sketch curves of which type Fusion makes of it (a circle of the original is one
        circle; of ours, how many arcs or segments?). The sketch is taken back."""
        body = ctx.body()
        comp, box = body.parentComponent, bbox_mm(body)
        middle = [(a + b) / 2 for a, b in zip(box["min"], box["max"])]
        planes = []
        for axis, name in enumerate("XYZ"):  # the plane normal to x is the YZ plane
            self.tick(deadline, "sezione " + name, 0, 1)
            sketch = comp.sketches.add(self.plane_through(comp, axis, middle))
            try:
                found, api = as_list(sketch.intersectWithSketchPlane([body])), "intersectWithSketchPlane"
            except AttributeError:  # an older Fusion: the older name of the same thing
                found, api = as_list(sketch.projectCutEdges(body)), "projectCutEdges"
            types = {}
            for e in found:
                types[e.objectType] = types.get(e.objectType, 0) + 1
            planes.append({"axis": name, "offset_mm": middle[axis], "entities": len(found), "types": types, "api": api})
        return {"planes": planes}

    def check_projection(self, ctx, deadline):
        """A sample of `survey_sample` curved faces (the same ones every run) projected on a sketch of the XY plane: how many sketch curves of which type each gives. The sketch is taken back."""
        body = ctx.body()
        comp, faces = body.parentComponent, body.faces
        pool = []
        for i in range(faces.count):
            self.tick(deadline, "facce da proiettare", i, faces.count)
            f = faces.item(i)
            surface = f.geometry
            kind = SURFACE.get(surface.surfaceType, "altro") if surface is not None else "altro"
            area = safe_area(f)
            if kind != "piano" and area is not None and area >= self.cfg["min_face_mm2"]:
                pool.append((i, kind, area, pt_mm(f.pointOnFace)))
        picks = L.sample_order(pool, lambda c: L.edge_key(c[3], c[2]))[: self.cfg["survey_sample"]]
        sketch, out = comp.sketches.add(comp.xYConstructionPlane), []
        for i, kind, area, _ in picks:
            rec = {"index": i, "type": kind, "area_mm2": area}
            try:
                try:
                    found, rec["api"] = as_list(sketch.project2([faces.item(i)], False)), "project2"
                except AttributeError:  # a Fusion from before May 2025: the older name
                    found, rec["api"] = as_list(sketch.project(faces.item(i))), "project"
                rec["entities"], rec["types"] = len(found), {}
                for e in found:
                    rec["types"][e.objectType] = rec["types"].get(e.objectType, 0) + 1
            except (Cancelled, ModelAbort, ScriptError):
                raise
            except Exception as ex:  # one face that Fusion cannot project does not take the others
                rec["entities"], rec["error"] = 0, L.check_status(ex)[1]
            out.append(rec)
        return {"faces": out}

    # --- the tests

    def set_battery_cap(self, model):
        """How many faces of the plan get the battery of faces: `battery_targets`, or `battery_targets_big` for a body of more than `battery_big_faces` faces."""
        faces = model.get("geometry", {}).get("faces_total", 0)
        self.battery_cap = self.cfg["battery_targets"] if faces <= self.cfg["battery_big_faces"] else self.cfg["battery_targets_big"]

    def ops_for(self, target_type, rec=None, rank=0):
        """The tests of an edge, a face or the body, without the kinds that the control found unusable. A face gets the battery only if it is among the first `battery_cap`
        faces of the plan (`rank`) and the test makes sense on its surface (`rec`); asked without a face (is there any test for faces?) the answer is the whole list."""
        if target_type == "edge":
            ops = L.edge_ops(self.cfg)
        elif target_type == "body":
            ops = L.body_ops(self.cfg)
        else:
            ops = [o for o in L.face_ops(self.cfg) if o["kind"] == "pull" or (rank < self.battery_cap and (rec is None or L.applies(o, rec)))]
        return [o for o in ops if o["kind"] not in self.unavailable]

    def run_tests(self, ctx, model, targets, deadline, index):
        """The tests of the plan, in order. A test that the report already has (a run that resumes) is not done again; a slow face
        (`slow_s`), an operation over its time (`op_budget_s`) or one that is not worth a try (`L.retired`, `L.fillet_skip`) leaves the tests as {"skipped": ...}. The report is saved after every test."""
        cfg = self.cfg
        recs = model["sample"]["edges"] + model["sample"]["bodies"] + model["sample"]["faces"]
        planned = max(1, model["sample"]["planned_tests"])
        done = sum(len(t["record"]["tests"]) for t in targets)
        blocked = self.blocked_ops(ctx.name)
        for target, _, ops in self.plan(targets):
            tests = target["record"]["tests"]
            for op in ops:
                if op["id"] in tests:
                    continue
                why_not = L.retired(op, cfg) or L.skip_reason(recs, target["record"], op, cfg["slow_s"], cfg["op_budget_s"]) or L.fillet_skip(target["record"], op, cfg)
                if why_not is None and op["kind"] in L.BATTERY and op["id"] in blocked:
                    why_not = "ha bloccato Fusion in un giro precedente su questo file"
                if why_not:
                    tests[op["id"]] = {"skipped": why_not}
                    done += 1
                    continue
                if deadline.expired():
                    model["status"], model["partial_reason"] = "parziale", "limite di tempo (%d s): prove saltate" % cfg["time_limit_s"]
                    return
                self.set_progress(index, done / float(planned), "Modello %d di %d: %s, prova %d di %d. Non toccare Fusion." % (index + 1, len(self.files), ctx.name, done + 1, planned))
                rec = self.trial(ctx, op, target)
                tests[op["id"]] = rec
                done += 1
                self.checkpoint_soon()
                if "gave_up" in rec:
                    raise ModelAbort(rec["gave_up"])
            self.checkpoint()

    def plan(self, targets):
        """[(target, rank among the faces, its tests)] in the order of the plan."""
        faces, out = 0, []
        for t in targets:
            rank = faces if t["type"] == "face" else 0
            faces += t["type"] == "face"
            out.append((t, rank, self.ops_for(t["type"], t["record"], rank)))
        return out

    def make_feature(self, body, entity, op):
        """The feature of the test, added at the end of the timeline. Raises RuntimeError (Fusion's way) if it cannot."""
        features = body.parentComponent.features
        if op["kind"] in L.BATTERY:
            return self.make_battery(body, entity, op)
        value = adsk.core.ValueInput.createByReal(L.mm_to_cm(op["size_mm"]))
        if op["kind"] == "pull":
            collection = features.offsetFacesFeatures
            feature_input = collection.createInput([entity], value)  # a positive distance goes along the face normal
            if feature_input is None:
                raise RuntimeError("offsetFacesFeatures.createInput ha restituito None")
            return collection.add(feature_input)
        edges = adsk.core.ObjectCollection.create()
        edges.add(entity)
        if op["kind"] == "chamfer":
            collection = features.chamferFeatures
            feature_input = collection.createInput2()
            if feature_input is None:
                raise RuntimeError("chamferFeatures.createInput2 ha restituito None")
            if not feature_input.chamferEdgeSets.addEqualDistanceChamferEdgeSet(edges, value, op["tangent"]):
                raise RuntimeError("addEqualDistanceChamferEdgeSet ha restituito False")
            return collection.add(feature_input)
        collection = features.filletFeatures
        feature_input = collection.createInput()
        if feature_input is None:
            raise RuntimeError("filletFeatures.createInput ha restituito None")
        if feature_input.edgeSetInputs.addConstantRadiusEdgeSet(edges, value, op["tangent"]) is None:
            raise RuntimeError("addConstantRadiusEdgeSet ha restituito None")
        return collection.add(feature_input)

    def make_battery(self, body, entity, op):
        """The operations of the battery (config `battery`), each on its own: `entity` is a face of the plan or, for the operations of the whole body, the body. Whatever they build besides the feature
        (planes, sketches, a box) stays in the timeline for `trial` to take back. Raises RuntimeError if Fusion says no, AttributeError if this Fusion lacks the name."""
        comp = body.parentComponent
        features, kind = comp.features, op["kind"]
        value = lambda mm: adsk.core.ValueInput.createByReal(L.mm_to_cm(mm))
        one = adsk.core.ObjectCollection.create()
        one.add(entity)

        def need(result, what):
            if not result:
                raise RuntimeError("%s ha restituito %s" % (what, result))
            return result

        if kind == "shell":  # the face is taken off and the wall grows inside; 1.5: the tangent chain goes with the face, 1.6: unless the config says false (`shell_chain`; the window's and the API's default is true; the API sample and 1.4 say False: 4 of 19 on the original, ASM_LOP_TWK_NO_VERT)
            feature_input = need(features.shellFeatures.createInput(one, op["tangent"]), "shellFeatures.createInput")
            feature_input.insideThickness = value(op["size_mm"])
            return features.shellFeatures.add(feature_input)
        if kind == "draft":  # 1.5: the pull direction is the world axis along which the face's normal has the least component, i.e. the one most parallel to the face (the API: the face must not be parallel to the pull plane; 1.4 always took z: 13 of 35 on the original). Not tried in Fusion
            normal = face_surface_info(entity.geometry)["normal"]
            plane = (comp.yZConstructionPlane, comp.xZConstructionPlane, comp.xYConstructionPlane)[min(range(3), key=lambda i: abs(normal[i]))]
            feature_input = need(features.draftFeatures.createInput([entity], plane, True), "draftFeatures.createInput")  # a list, as the API sample passes it
            need(feature_input.setSingleAngle(False, adsk.core.ValueInput.createByReal(math.radians(op["deg"]))), "setSingleAngle")
            return features.draftFeatures.add(feature_input)
        if kind == "split_face":  # a plane normal to the world axis that the face's normal (or the cylinder's axis) is least along, through the face's point: it cuts across the face
            info = face_surface_info(entity.geometry)
            direction = info.get("normal") or info.get("axis") or [0, 0, 1]
            axis = min(range(3), key=lambda i: abs(direction[i])) if "normal" in info else max(range(3), key=lambda i: abs(direction[i]))
            plane = self.plane_through(comp, axis, pt_mm(entity.pointOnFace))
            feature_input = need(features.splitFaceFeatures.createInput(one, plane, True), "splitFaceFeatures.createInput")
            return features.splitFaceFeatures.add(feature_input)
        if kind == "hole":  # a circle of a fifth of the face's own radius at its point, cut through (both ways from the face: the side with no material cuts nothing)
            sketch = comp.sketches.add(entity)
            sketch.sketchCurves.sketchCircles.addByCenterRadius(sketch.modelToSketchSpace(entity.pointOnFace), 0.2 * math.sqrt(entity.area / math.pi))
            box = bbox_mm(body)
            extrude = need(features.extrudeFeatures.createInput(need(sketch.profiles.item(0), "profiles.item"), adsk.fusion.FeatureOperations.CutFeatureOperation), "extrudeFeatures.createInput")
            need(extrude.setSymmetricExtent(value(2 * math.dist(box["min"], box["max"])), True), "setSymmetricExtent")
            return features.extrudeFeatures.add(extrude)
        if kind == "scale":  # the factors multiply to 1: what must stay is the volume
            feature_input = need(features.scaleFeatures.createInput(one, body.vertices.item(0), adsk.core.ValueInput.createByReal(1.0)), "scaleFeatures.createInput")
            need(feature_input.setToNonUniform(*[adsk.core.ValueInput.createByReal(f) for f in SCALE_XYZ]), "setToNonUniform")
            return features.scaleFeatures.add(feature_input)
        if kind == "mirror":
            feature_input = need(features.mirrorFeatures.createInput(one, comp.yZConstructionPlane), "mirrorFeatures.createInput")
            return features.mirrorFeatures.add(feature_input)
        box = bbox_mm(body)
        middle = [(a + b) / 2 for a, b in zip(box["min"], box["max"])]
        if kind == "split_body":
            feature_input = need(features.splitBodyFeatures.createInput(body, self.plane_through(comp, 0, middle), True), "splitBodyFeatures.createInput")
            return features.splitBodyFeatures.add(feature_input)
        # combine_cut, combine_join, combine_intersect: a column through the middle of the body (a fifth of the diagonal to each side, longer than the body), made as a new body
        diag = math.dist(box["min"], box["max"])
        sketch = comp.sketches.add(self.plane_through(comp, 2, middle))
        half = L.mm_to_cm(0.2 * diag)
        sketch.sketchCurves.sketchLines.addTwoPointRectangle(adsk.core.Point3D.create(L.mm_to_cm(middle[0]) - half, L.mm_to_cm(middle[1]) - half, 0), adsk.core.Point3D.create(L.mm_to_cm(middle[0]) + half, L.mm_to_cm(middle[1]) + half, 0))
        extrude = need(features.extrudeFeatures.createInput(need(sketch.profiles.item(0), "profiles.item"), adsk.fusion.FeatureOperations.NewBodyFeatureOperation), "extrudeFeatures.createInput")
        need(extrude.setSymmetricExtent(value(2 * diag), True), "setSymmetricExtent")
        tool = adsk.core.ObjectCollection.create()
        tool.add(need(features.extrudeFeatures.add(extrude).bodies.item(0), "extrude.bodies"))
        feature_input = need(features.combineFeatures.createInput(body, tool), "combineFeatures.createInput")
        feature_input.operation = {"combine_cut": adsk.fusion.FeatureOperations.CutFeatureOperation, "combine_join": adsk.fusion.FeatureOperations.JoinFeatureOperation, "combine_intersect": adsk.fusion.FeatureOperations.IntersectFeatureOperation}[kind]
        feature_input.isKeepToolBodies = False
        return features.combineFeatures.add(feature_input)

    def trial(self, ctx, op, target):
        """One test on one edge or face: the feature, what Fusion said, the volume change, then the undo and the proof that
        the model is as before (else: the model is dirty and is imported again). The progress line is written BEFORE."""
        rec = {"ok": False}
        self.log.write("op_start", model=ctx.name, op=op["id"], target=target["label"])
        self.check_cancel()
        if ctx.blocked:  # said once in clear instead of the same Fusion error on every test
            rec.update({"error": ctx.blocked, "blocked": True})
            self.log.write("op_end", model=ctx.name, op=op["id"], ok=False)
            return rec
        design = ctx.design
        body = ctx.body()
        entity = None
        try:
            if body is not None:
                entity = body if target["type"] == "body" else ctx.edge(body, target["ref"]) if target["type"] == "edge" else ctx.face(body, target["ref"])
        except Exception:
            entity = None  # handled below as "not found"
        before = measure(body) if body is not None else None
        if entity is None or before is None:
            rec.update({"error": "bersaglio o corpo non ritrovato prima della prova", "dirty": True})
            try:
                self.make_clean(ctx, rec)
            except ModelAbort as ex:
                rec["gave_up"] = str(ex)
            self.log.write("op_end", model=ctx.name, op=op["id"], ok=False)
            return rec
        count = timeline_count(design)
        feature = None
        started = time.perf_counter()
        try:
            feature = self.make_feature(body, entity, op)
            if feature is None:
                rec["error"] = "la creazione ha restituito None (nessuna feature)"
                rec["last_error"] = last_error(self.app)
        except SCRIPT_BUG_TYPES as ex:  # a mistake of the script, kept apart from the verdicts; but a battery test that names something this Fusion lacks is the matrix of the API
            name = L.api_missing(ex) if op["kind"] in L.BATTERY else None
            if name:
                rec["api_missing"], rec["error"] = name, "api_missing: " + name
            else:
                rec["script_error"] = L.clip("%s: %s\n%s" % (type(ex).__name__, ex, traceback.format_exc()), 1500)
        except Exception as ex:  # Fusion's verdict: the text is what we are after
            rec["error"] = L.clip(str(ex))
            rec["exception"] = type(ex).__name__
            rec["last_error"] = last_error(self.app)
        rec["seconds"] = round(time.perf_counter() - started, 3)
        if feature is not None:
            try:
                rec["health"] = HEALTH.get(feature.healthState, "unknown")
                if feature.errorOrWarningMessage:
                    rec["message"] = L.clip(feature.errorOrWarningMessage)
            except Exception as ex:
                rec["health"] = "illeggibile: %s" % ex
            body_after = ctx.body()
            after = measure(body_after) if body_after is not None else None
            if after is not None:
                rec["body_valid_after"] = after["solid"] == before["solid"] and (after["volume_mm3"] > 0 or not after["solid"])
                rec["volume_delta_mm3"] = round(after["volume_mm3"] - before["volume_mm3"], 6)
                if op["kind"] in L.BATTERY:  # what the battery changed, for the analysis: the counts, the number of bodies, and the volume ratio of the body (a scale must keep it at 1)
                    rec.update(faces_after=after["faces"], edges_after=after["edges"], bodies_after=len(all_bodies(design)), volume_ratio=round(after["volume_mm3"] / before["volume_mm3"], 6) if before["volume_mm3"] else None)
                if op["kind"] == "pull":
                    rec["pull_ratio"] = L.pull_ratio(rec["volume_delta_mm3"], target["ref"]["area_mm2"], op["size_mm"])
            else:
                rec["body_valid_after"] = False
            rec["ok"] = rec["health"] != "error" and rec["body_valid_after"]
            if rec["health"] == "error":
                rec["error"] = rec.get("message") or "feature in stato di errore"
            elif not rec["body_valid_after"]:
                rec["error"] = "il corpo non e' valido dopo la prova"
            try:
                feature.deleteMe()
            except Exception as ex:
                rec["undo_note"] = L.clip("deleteMe: %s: %s" % (type(ex).__name__, ex))
        try:
            rollback_timeline(design, count)
        except Exception as ex:
            rec["undo_note"] = L.clip((rec.get("undo_note", "") + " timeline: %s: %s" % (type(ex).__name__, ex)).strip())
        again = ctx.body()
        rec["restored"] = L.volume_restored(before, measure(again) if again is not None else None)
        if not rec["restored"]:
            rec["dirty"] = True
            try:
                self.make_clean(ctx, rec)
            except ModelAbort as ex:  # the test is recorded; run_tests stops the model
                rec["gave_up"] = str(ex)
        self.log.write("op_end", model=ctx.name, op=op["id"], target=target["label"], ok=rec["ok"], seconds=rec["seconds"], rec=rec, **({"api_missing": rec["api_missing"]} if "api_missing" in rec else {}))  # `rec`: what a block would lose from the report, `L.recover_tests` puts it back
        return rec

    def make_clean(self, ctx, rec):
        """The undo did not bring the model back: import it again (never for the control, whose fault would be the script's)."""
        if ctx.reopen_fn is None:
            raise ScriptError("%s: dopo una prova sul blocco di controllo il blocco non e' tornato com'era (%s)." % (SCRIPT_BUG, rec.get("undo_note") or rec.get("error") or "nessun dettaglio"))
        ctx.reopen_fn()
        rec["reopened"] = True


# ---------------------------------------------------------------------------------------------- entry point


def choose_input(ui, config, warnings):
    folder = config["input_dir"]
    if folder and os.path.isdir(folder):
        return folder
    if folder:
        warnings.append("config.json: la cartella '%s' non esiste: chiedo quale usare" % folder)
    dialog = ui.createFolderDialog()
    dialog.title = "SolidifyProbe: scegli la cartella con i file STEP"
    dialog.initialDirectory = os.path.expanduser("~")
    if dialog.showDialog() != adsk.core.DialogResults.DialogOK:
        return None
    return dialog.folder


def ask_resume(ui, config, unfinished):
    """True to resume the unfinished run of this kit that lies in the report folder: the `resume` of config.json answers in advance,
    else a yes/no question with yes as the default (the first button)."""
    if config["resume"] is not None:
        return config["resume"]
    report, events = unfinished
    stop = L.interruption(report, events, time.time()) or {}
    done = sum(1 for m in report["models"] if m["status"] != "in_corso")
    text = "Nella cartella del rapporto c'e' una prova interrotta di questi stessi file (finiti %d modelli su %d; si era fermata su %s, %s).\n\nRiprendere la prova interrotta?\n\nSi': riprende da dove si era fermata e non rifa quello che e' gia' fatto.\nNo: ricomincia da capo e mette da parte il rapporto vecchio (nomi .old-data)." % (done, len(report["files"]), stop.get("model", "-"), stop.get("op") or stop.get("where") or "-")
    try:
        answer = ui.messageBox(text, TITLE, adsk.core.MessageBoxButtonTypes.YesNoButtonType, adsk.core.MessageBoxIconTypes.InformationIconType)
    except Exception:  # shortcut: a question that cannot be asked is answered yes (nothing is lost by resuming), no way to ask again
        return True
    return answer != adsk.core.DialogResults.DialogNo


def run(context):
    app = ui = None
    try:
        app = adsk.core.Application.get()
        ui = app.userInterface
        config, warnings = L.load_config(os.path.join(HERE, "config.json"))
        input_dir = choose_input(ui, config, warnings)
        if input_dir is None:
            return
        if os.path.isfile(os.path.join(input_dir, "config.json")):  # a kit brings its own settings
            config, warnings = L.load_config_for(input_dir, os.path.join(HERE, "config.json"))
        files = L.list_step_files(input_dir)
        if not files:
            ui.messageBox("Nessun file .step o .stp nella cartella:\n" + input_dir, TITLE)
            return
        output_dir = config["output_dir"] or L.default_output_dir()
        try:
            os.makedirs(output_dir, exist_ok=True)
        except OSError as ex:
            ui.messageBox("Non riesco a creare la cartella del rapporto:\n%s\n%s" % (output_dir, ex), TITLE)
            return
        unfinished = L.find_unfinished(output_dir, input_dir, files)
        resume = unfinished if unfinished and ask_resume(ui, config, unfinished) else None
        probe = Run(app, ui, config, warnings, input_dir, output_dir, files, resume, [] if resume else L.set_aside(output_dir, time.time()))
        status = probe.execute()
        icon = adsk.core.MessageBoxIconTypes.InformationIconType if status == "completo" else adsk.core.MessageBoxIconTypes.WarningIconType
        ui.messageBox(probe.summary_text(), TITLE, adsk.core.MessageBoxButtonTypes.OKButtonType, icon)
    except Exception:
        if ui:
            ui.messageBox("%s (SolidifyProbe):\n\n%s" % (SCRIPT_BUG, traceback.format_exc()), TITLE)
