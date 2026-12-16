#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Writes the starter models database: parts of our own, each with the right answer.

The repository holds no model of anybody (see doc/models.md); this script makes a small database from nothing, so that
the checks of the suite (`check_suite.py`) can be tried by anyone. Every part is built here with OpenCASCADE (the
generators of `make_parts.py` and a few more), written as a STEP file (the answer: its faces are the truth) and meshed
at three qualities as binary STL files (the input of the program). The folder it makes is a models database in the
sense of `models_db.py`: STEP files are the parts, STL files the meshes, `models.json` says which mesh is which part
(tag `of:PART`) and holds the sha256 of every file.

Deterministic: the same files, byte for byte, on every run with the same OpenCASCADE (the time of the STEP header is set
to a fixed one, the meshes are made in one thread); the sha256 of every file is printed and written in `models.json`.

Setup (once):   python3 -m venv venv && venv/bin/pip install cadquery-ocp numpy
Usage:          venv/bin/python scripts/make_starter_db.py DIR [--only GLOB ...]
                venv/bin/python scripts/make_starter_db.py --list
Then:           venv/bin/python scripts/check_suite.py --models DIR --bin target/release/solidify

The parts (what each is there to try): plate-holes (a plate with six through holes), pins-bushings (stepped pins, a bore
and a sideways hole), countersunk (cones), fillets (cylindrical and toroidal blends), chamfers (planar bevels and cone
corners), ring (a torus), cap (a spherical cap), t-slot (a T-shaped slot), thin-wall (a tube with a wall of 0.8 mm),
revolved (a solid of revolution), free-form (walls on B-splines), cavity (a closed void inside a block), three-solids
(three solids that do not touch), domed (a hemispherical end and a box with every edge rounded) and bracket (a plate
with rounded corners, a boss, holes and a bore).
"""
import argparse
import fnmatch
import hashlib
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

try:
    import make_parts as mp
    from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakePolygon
    from OCP.BRepMesh import BRepMesh_IncrementalMesh
    from OCP.BRepPrimAPI import BRepPrimAPI_MakeCone, BRepPrimAPI_MakeRevol, BRepPrimAPI_MakeSphere, BRepPrimAPI_MakeTorus
    from OCP.BRepTools import BRepTools
    from OCP.Message import Message, Message_PrinterOStream
    from OCP.StlAPI import StlAPI_Writer
    from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer
    from OCP.gp import gp_Ax1, gp_Ax2, gp_Dir, gp_Pnt
    import truth_bench as tb
except ImportError:  # `--list` and the helpers below work without OpenCASCADE (scripts/test_make_starter_db.py)
    HAVE_OCC = False
else:
    HAVE_OCC = True
    Message.DefaultMessenger_s().RemovePrinters(Message_PrinterOStream.get_type_descriptor_s())  # the statistics that the STEP writer prints for every part

# What changes in a STEP file from one run to the next: the time of FILE_NAME, and the count of the files that the process
# has written (`Open CASCADE STEP translator 8.0 3`, in the name of the product).
TIMESTAMP = re.compile(rb"(FILE_NAME\('(?:[^']|'')*',')\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(')")
TRANSLATOR = re.compile(rb"(STEP translator [\d.]+ )\d+")


def plate_holes():
    part = mp.box(0, 0, 0, 60, 40, 6)
    for x in (12, 30, 48):
        for y in (12, 28):
            part = mp.cut(part, mp.cylinder(x, y, -1, 3.0, 8))
    return part


def ring():
    return BRepPrimAPI_MakeTorus(gp_Ax2(gp_Pnt(0, 0, 0), gp_Dir(0, 0, 1)), 12.0, 3.0).Shape()


def cap():
    ball = BRepPrimAPI_MakeSphere(gp_Pnt(0, 0, 0), 15.0).Shape()
    return BRepAlgoAPI_Common(ball, mp.box(-20, -20, 8, 40, 40, 20)).Shape()  # the part of the ball above z = 8


def t_slot():
    slot = mp.fuse(mp.box(-1, 8, 6, 62, 14, 6), mp.box(-1, 13, 11, 62, 4, 10))  # the head of the T, and its stem out through the top
    return mp.cut(mp.box(0, 0, 0, 60, 30, 20), slot)


def thin_wall():
    return mp.cut(mp.cylinder(0, 0, 0, 10.0, 20.0), mp.cylinder(0, 0, -1, 9.2, 22.0))


def revolved():
    """A profile of straight segments turned about z: a cylinder, a cone, a step and a flat top."""
    points = [(6, 0), (12, 0), (12, 10), (8, 18), (8, 26), (6, 26)]
    polygon = BRepBuilderAPI_MakePolygon()
    for r, z in points:
        polygon.Add(gp_Pnt(r, 0, z))
    polygon.Close()
    face = BRepBuilderAPI_MakeFace(polygon.Wire()).Face()
    return BRepPrimAPI_MakeRevol(face, gp_Ax1(gp_Pnt(0, 0, 0), gp_Dir(0, 0, 1))).Shape()


def three_solids():
    cone = BRepPrimAPI_MakeCone(gp_Ax2(gp_Pnt(60, 8, 0), gp_Dir(0, 0, 1)), 8.0, 3.0, 12.0).Shape()
    return mp.compound(mp.box(0, 0, 0, 20, 15, 10), mp.cylinder(35, 8, 0, 6.0, 14.0), cone)


# name -> (builder, what it is there to try); the order is the order of the database
PARTS = {
    "plate-holes": plate_holes,
    "pins-bushings": lambda: mp.shaft(),
    "countersunk": lambda: mp.chamfered(),
    "fillets": lambda: mp.filleted(),
    "chamfers": lambda: mp.chamfered_plate(),
    "ring": ring,
    "cap": cap,
    "t-slot": t_slot,
    "thin-wall": thin_wall,
    "revolved": revolved,
    "free-form": lambda: mp.squircle(),
    "cavity": lambda: mp.hollow(),
    "three-solids": three_solids,
    "domed": lambda: mp.domed(),
    "bracket": lambda: mp.bracket(),
}


def sha256(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def write_step(shape, path):
    writer = STEPControl_Writer()
    writer.Transfer(shape, STEPControl_AsIs)
    writer.Write(path)
    with open(path, "rb") as f:
        data = f.read()
    with open(path, "wb") as f:
        f.write(TRANSLATOR.sub(rb"\g<1>1", TIMESTAMP.sub(rb"\g<1>1970-01-01T00:00:00\g<2>", data, count=1)))


def write_mesh(shape, path, linear, angular):
    """The shape meshed and written as a binary STL; `linear` is a fraction of the diagonal of its box (as truth_bench.py)."""
    BRepTools.Clean_s(shape)
    BRepMesh_IncrementalMesh(shape, linear * tb.diagonal(shape), False, angular, False)  # not in parallel: the order of the triangles is the same every run
    writer = StlAPI_Writer()
    writer.ASCIIMode = False
    if not writer.Write(shape, path):
        sys.exit("cannot write " + path)


def make(out, names):
    os.makedirs(out, exist_ok=True)
    models = []
    for name in names:
        shape = PARTS[name]()
        step = os.path.join(out, name + ".step")
        write_step(shape, step)
        models.append({"id": name, "file": name + ".step", "kind": "cad", "unit": "mm", "set": "dev", "sha256": sha256(step)})
        print("%s  %s.step" % (models[-1]["sha256"], name))
        for quality, (linear, angular) in tb.QUALITIES.items():
            mesh = "%s.%s.stl" % (name, quality)
            write_mesh(shape, os.path.join(out, mesh), linear, angular)
            models.append({"id": "%s.%s" % (name, quality), "file": mesh, "kind": "mesh", "unit": "mm", "set": "dev",
                           "sha256": sha256(os.path.join(out, mesh)), "tags": ["of:" + name, quality]})
            print("%s  %s" % (models[-1]["sha256"], mesh))
    with open(os.path.join(out, "models.json"), "w") as f:
        json.dump({"format": "solidify-models", "version": 1, "models": models}, f, indent=1)
        f.write("\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("dir", nargs="?", help="the folder to write the database in (made if missing)")
    parser.add_argument("--only", nargs="+", metavar="GLOB", help="only the parts whose name matches one of these")
    parser.add_argument("--list", action="store_true", help="list the parts, write nothing")
    args = parser.parse_args()
    names = [n for n in PARTS if not args.only or any(fnmatch.fnmatch(n, g) for g in args.only)]
    if args.list:
        print("\n".join(names))
        return 0
    if not args.dir:
        parser.error("give the folder to write the database in (or --list)")
    if not names:
        parser.error("no part matches --only")
    if not HAVE_OCC:
        sys.exit("OpenCASCADE is not installed here (python3 -m venv venv && venv/bin/pip install cadquery-ocp numpy)")
    make(args.dir, names)
    return 0


if __name__ == "__main__":
    sys.exit(main())
