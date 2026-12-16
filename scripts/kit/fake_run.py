#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Runs the probe on a KIT folder against the stand-in for Fusion (`scripts/fusion/fake_adsk.py`): a rehearsal that validates `config.json` and the targets files
(every one is read, found or not), counts the tests per file, and writes a synthetic `fusion_report.json` to read with fusion_pairs.py.
It is NOT Fusion: the files are empty placeholders and every target is moved onto a face or an edge of the stand-in's block (20 x 20 x 10 mm, 7 faces, 14 edges,
cycling), keeping its `why`, kind and size, so that the tests of the real kit are planned as they will be; the outcomes come from scenarios by variant
(original: only the fillets of the hole fail; ours: the circle fails and the 1 mm Press/Pull; nurbs: the fillet of the circle fails; blends: as ours).
usage: fake_run.py KIT OUT_DIR [--only SUBSTRING[,SUBSTRING...]]   (OUT_DIR is new: STEP placeholders, targets and the report)"""
import argparse
import importlib.util
import json
import os
import shutil
import sys

SCRIPTS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PROBE_DIR = os.path.join(SCRIPTS, "fusion", "SolidifyProbe")
sys.path.insert(0, os.path.join(SCRIPTS, "fusion"))
sys.path.insert(0, PROBE_DIR)
import fake_adsk as fake  # noqa: E402
import probe_logic as L  # noqa: E402
from unittest import mock  # noqa: E402

FACES = [(2, 2, 10), (2, 2, 0), (10, 0, 5), (20, 10, 5), (10, 20, 5), (0, 10, 5), (13, 10, 5)]
EDGES = [(10, 0, 10), (20, 10, 10), (10, 20, 10), (0, 10, 10), (10, 0, 0), (20, 10, 0), (10, 20, 0), (0, 10, 0), (0, 0, 5), (20, 0, 5), (20, 20, 5), (0, 20, 5), (13, 10, 10), (13, 10, 0)]


def scenario(name):
    variant = os.path.splitext(name)[0].rsplit("__", 1)[-1]

    def fail(kind, size_mm, curve, length_mm):
        if variant == "original":
            return "Impossibile creare il raccordo" if kind == "fillet" and curve == "circle" else None
        if variant == "nurbs":
            return "Impossibile creare il raccordo" if kind == "fillet" and curve == "circle" else None
        if curve == "circle" or (kind == "pull" and size_mm >= 1):
            return "Impossibile creare il raccordo"
        return None

    return fake.Scenario(fail=fail)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("kit")
    ap.add_argument("out")
    ap.add_argument("--only", default="", help="only the files whose name has one of these texts (comma separated): the probe rewrites its report after every file, so a big kit is slow")
    a = ap.parse_args()
    if os.path.exists(a.out):
        sys.exit("%s exists: a new folder" % a.out)
    steps, out = os.path.join(a.out, "steps"), os.path.join(a.out, "report")
    os.makedirs(os.path.join(steps, "targets"))
    names = sorted(n for n in os.listdir(a.kit) if n.endswith(".step") and any(t in n for t in a.only.split(",")))
    for n in names:
        with open(os.path.join(steps, n), "wb") as f:
            f.write(b"ISO-10303-21;")
        src = os.path.join(a.kit, "targets", n[:-5] + ".json")
        if os.path.exists(src):
            with open(src, encoding="utf-8") as f:
                d = json.load(f)
            for k, t in enumerate(d["faces"]):
                t["point_mm"], t["kind"] = list(FACES[k % len(FACES)]), "any"
            for k, t in enumerate(d["edges"]):
                t["mid_mm"], t["kind"] = list(EDGES[k % len(EDGES)]), "any"
                t.pop("length_mm", None)
            with open(os.path.join(steps, "targets", n[:-5] + ".json"), "w", encoding="utf-8") as f:
                json.dump(d, f)
    shutil.copyfile(os.path.join(a.kit, "config.json"), os.path.join(steps, "config.json"))
    fake.x_reset(folder=steps, scenarios={n: scenario(n) for n in names})
    fake.install()
    spec = importlib.util.spec_from_file_location("SolidifyProbe", os.path.join(PROBE_DIR, "SolidifyProbe.py"))
    probe = importlib.util.module_from_spec(spec)
    sys.modules["SolidifyProbe"] = probe
    spec.loader.exec_module(probe)
    real_load, real_deadline = L.load_config, L.Deadline

    def load(path):
        config, warnings = real_load(path)
        config.update(output_dir=out, input_dir=steps, resume=False)
        return config, warnings

    with mock.patch.object(L, "load_config", load), mock.patch.object(L, "Deadline", lambda s: real_deadline(s, clock=lambda: fake.CLOCK["now"])):
        probe.run({})
    with open(os.path.join(out, "fusion_report.json"), encoding="utf-8") as f:
        report = json.load(f)
    tests = sum(len(r.get("tests", {})) for m in report["models"] for k in ("edges", "faces", "bodies") for r in m["sample"].get(k, []))
    print("%d models, %d tests, %d warnings: %s" % (len(report["models"]), tests, len(report.get("warnings", [])), "; ".join(report.get("warnings", []))[:300]))


if __name__ == "__main__":
    main()
