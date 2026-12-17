#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Writes synthetic 3MF packages in the style of the programs that write 3MF files for 3D
printing, to try the 3MF reader of Solidify against what a slicer does and not only against what
we write ourselves. A development tool, not part of the program. Python 3.6 or later, standard
library only.

The layouts follow real files (the only real one we have seen is a file written by Bambu Studio; the
others are written from the public sources and documentation of the programs and are NOT checked
against a real file: see the list at the end). What matters to a reader is in the packages: where the mesh is, how objects
refer to each other (components, the production extension's `p:path`), the transform of the
build item, the metadata files that say which part of an object is a modifier or a cut, and the
many things that must simply be ignored (thumbnails, settings, colours).

Usage:
    python scripts/make_3mf_slicers.py OUT_DIR [--case NAME ...] [--stl MODEL.stl]
    python scripts/make_3mf_slicers.py --list
    python scripts/make_3mf_slicers.py OUT_DIR --check path/to/solidify     # run `solidify info` on each

Without `--stl` the part is a small L-shaped bracket (one closed shell, 20 triangles). With
`--stl` any binary or ASCII STL is the part (the slicers store a mesh of its own, near its own
origin, and the item says where it stands: so does this script). `--check` writes the packages
in OUT_DIR, runs `info` on each one and compares what it prints with what each case promises:
"read" (the part comes out whole, with its bounding box), "read, notice" (read, with a word about
what was left out), "objects" (several objects, each the part, listed by `info`), "shells" (one object of
several shells) or "refuse" (an error that names the cause). Exit status 1 if any differs.

Cases (see `CASES`):
  bambu                the layout of the real Bambu Studio file: everything in 3D/3dmodel.model, the
                       mesh in one object, a second object that only holds a component, the
                       translation in the build item, `paint_color` on triangles, settings files
  bambu-production     the same with the production extension (`p:path`, `p:UUID`, the mesh in
                       3D/Objects/object_1.model, a `.rels` for it), as newer Bambu Studio and
                       OrcaSlicer write it
  bambu-modifier       an object with a second part of the kind `modifier_part` (left out)
  bambu-negative       an object with a `negative_part` (a cut the slicer applies: refused)
  bambu-copies         two items in the build (two copies, or two plates): two objects
  bambu-unprintable    a second item with printable="0" (left out)
  prusa                PrusaSlicer: one mesh, Slic3r_PE*.config, `slic3rpe:` metadata
  prusa-modifier       a volume of the kind ParameterModifier in the same mesh (left out)
  prusa-negative       a NegativeVolume in the same mesh (refused)
  prusa-instances      two instances of the object: two items (two objects)
  cura                 Cura: the mesh in its own Y-up frame and a rotation to Z-up in the item
  mirrored             a build transform with a negative determinant (the winding is turned back)
  nested               components of components, one level of them mirrored
  reused               one mesh used by two components of one object (one object of two shells)

Not checked against a real file: every case but `bambu` (the exporters' code and documentation were
read, no real 3MF of them was). The slicers' own settings files are written with a few keys only.
"""
import argparse
import json
import os
import re
import struct
import subprocess
import sys
import zipfile
import zlib

CORE = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02"
PRODUCTION = "http://schemas.microsoft.com/3dmanufacturing/production/2015/06"
BAMBU_NS = "http://schemas.bambulab.com/package/2021"
PRUSA_NS = "http://schemas.slic3r.org/3mf/2017/06"
CURA_NS = "http://software.ultimaker.com/xml/cura/3mf/2015/10"
REL_MODEL = "http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"
REL_THUMB = "http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail"

IDENTITY = [1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0]


# ----------------------------------------------------------------------------------------------
# Shapes: lists of triangles ((x, y, z) x 3), counter-clockwise seen from outside.
# ----------------------------------------------------------------------------------------------


def prism(polygon, z0, z1):
    """The prism of a polygon (counter-clockwise, star-shaped from its first corner), between
    two heights: a cap fanned from the first corner at each end and a quad on every side."""
    n = len(polygon)
    out = []
    for i in range(1, n - 1):
        out.append(((*polygon[0], z0), (*polygon[i + 1], z0), (*polygon[i], z0)))
        out.append(((*polygon[0], z1), (*polygon[i], z1), (*polygon[i + 1], z1)))
    for i in range(n):
        a, b = polygon[i], polygon[(i + 1) % n]
        out.append(((*a, z0), (*b, z0), (*b, z1)))
        out.append(((*a, z0), (*b, z1), (*a, z1)))
    return out


def box(x0, y0, z0, x1, y1, z1):
    """A box: 12 triangles."""
    return prism([(x0, y0), (x1, y0), (x1, y1), (x0, y1)], z0, z1)


def bracket():
    """An L-shaped bracket, 20 x 20 x 6 with 8 wide arms, centred on the origin in x and y:
    one closed shell of 20 triangles."""
    corners = [(-10, -10), (10, -10), (10, -2), (-2, -2), (-2, 10), (-10, 10)]
    return prism(corners, -3, 3)


def signed_volume(triangles):
    """The volume by the divergence theorem: positive when the triangles face outwards."""
    total = 0.0
    for a, b, c in triangles:
        total += (
            a[0] * (b[1] * c[2] - b[2] * c[1])
            - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0])
        )
    return total / 6.0


def read_stl(path):
    """The triangles of a binary or ASCII STL."""
    with open(path, "rb") as f:
        data = f.read()
    if len(data) >= 84:
        count = struct.unpack_from("<I", data, 80)[0]
        if 84 + 50 * count == len(data):
            out = []
            for i in range(count):
                v = struct.unpack_from("<12f", data, 84 + 50 * i)
                out.append((tuple(v[3:6]), tuple(v[6:9]), tuple(v[9:12])))
            return out
    numbers = re.findall(rb"vertex\s+(\S+)\s+(\S+)\s+(\S+)", data)
    corners = [tuple(float(c) for c in row) for row in numbers]
    return [tuple(corners[i : i + 3]) for i in range(0, len(corners) - 2, 3)]


def centred(triangles):
    """The same triangles moved so that the middle of their box in x and y is the origin and the
    lowest point is at z = 0 (what a slicer does with a part it places on the bed)."""
    xs = [p[0] for t in triangles for p in t]
    ys = [p[1] for t in triangles for p in t]
    zs = [p[2] for t in triangles for p in t]
    cx, cy, z0 = (min(xs) + max(xs)) / 2, (min(ys) + max(ys)) / 2, min(zs)
    return [tuple((p[0] - cx, p[1] - cy, p[2] - z0) for p in t) for t in triangles]


def apply(m, point):
    """Where the 3MF transform `m` (twelve numbers, rows of a matrix applied to a row vector)
    takes `point`."""
    x, y, z = point
    return (
        x * m[0] + y * m[3] + z * m[6] + m[9],
        x * m[1] + y * m[4] + z * m[7] + m[10],
        x * m[2] + y * m[5] + z * m[8] + m[11],
    )


def det(m):
    return m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6]) + m[2] * (
        m[3] * m[7] - m[4] * m[6]
    )


def then(first, second):
    """The transform that does `first` and then `second`."""
    out = [0.0] * 12
    for row in range(4):
        for col in range(3):
            total = sum(first[3 * row + k] * second[3 * k + col] for k in range(3))
            if row == 3:
                total += second[9 + col]
            out[3 * row + col] = total
    return out


def placed(triangles, m):
    """The triangles where the transform `m` puts them; a mirror turns the winding round."""
    flip = det(m) < 0
    out = []
    for a, b, c in triangles:
        a, b, c = apply(m, a), apply(m, b), apply(m, c)
        out.append((a, c, b) if flip else (a, b, c))
    return out


def extent(triangles):
    """The size of the box of the triangles, rounded to 4 decimals."""
    return tuple(
        round(max(p[i] for t in triangles for p in t) - min(p[i] for t in triangles for p in t), 4)
        for i in range(3)
    )


# ----------------------------------------------------------------------------------------------
# Pieces of packages.
# ----------------------------------------------------------------------------------------------


def number(value):
    """A coordinate as a slicer writes it: nine significant digits."""
    text = "%.9g" % value
    return "0" if text == "-0" else text


def text(numbers):
    return " ".join(repr(float(n)) if n != int(n) else str(int(n)) for n in numbers)


def mesh_xml(triangles, attribute="", indent=""):
    """A `<mesh>` with shared vertices (`attribute` goes on every triangle)."""
    index = {}
    vertices = []
    faces = []
    for triangle in triangles:
        corner = []
        for p in triangle:
            key = tuple(number(c) for c in p)
            if key not in index:
                index[key] = len(vertices)
                vertices.append(key)
            corner.append(index[key])
        faces.append(corner)
    out = [indent + "<mesh>", indent + " <vertices>"]
    for x, y, z in vertices:
        out.append(indent + f'  <vertex x="{x}" y="{y}" z="{z}"/>')
    out.append(indent + " </vertices>")
    out.append(indent + " <triangles>")
    for a, b, c in faces:
        out.append(indent + f'  <triangle v1="{a}" v2="{b}" v3="{c}"{attribute}/>')
    out.append(indent + " </triangles>")
    out.append(indent + "</mesh>")
    return "\n".join(out)


def uuid(kind, n):
    """A made-up but well-formed UUID, the same every time."""
    return "%08x-61cb-4c03-9d28-80fed5dfa1dc" % (kind * 65536 + n)


def png():
    """A 1 x 1 PNG (the thumbnails of the slicers are pictures of the plate; the reader never
    looks at them)."""

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(b"\x00\x80\x80\x80"))
        + chunk(b"IEND", b"")
    )


def relationships(entries):
    body = "".join(
        f'<Relationship Target="{target}" Id="rel-{i + 1}" Type="{kind}"/>\n'
        for i, (target, kind) in enumerate(entries)
    )
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">\n'
        + body
        + "</Relationships>"
    )


def content_types(png_files=False):
    extra = ' <Default Extension="png" ContentType="image/png"/>\n' if png_files else ""
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">\n'
        ' <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>\n'
        ' <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>\n'
        + extra
        + "</Types>"
    )


# ----------------------------------------------------------------------------------------------
# The styles. Each returns the package as {name: bytes or str} for a part (a list of triangles)
# and the item transform that stands it somewhere on the bed.
# ----------------------------------------------------------------------------------------------

STAND = [1, 0, 0, 0, 1, 0, 0, 0, 1, 128, 128, 20.1057301]


def bambu_files(part, with_production=False, extra_parts=(), items=None, unprintable=()):
    """Bambu Studio and OrcaSlicer. `extra_parts` are (subtype, triangles) of further parts of
    the one object. The first mesh object holds the part; each further part is one more mesh
    object, and the object that the build places holds a component for each (that is how the
    slicers write an object of several parts: the `part id` of the settings file is the id of its
    mesh object)."""
    header = (
        f'<model unit="millimeter" xml:lang="en-US" xmlns="{CORE}" xmlns:BambuStudio="{BAMBU_NS}"'
        + (f' xmlns:p="{PRODUCTION}" requiredextensions="p"' if with_production else "")
        + ">\n"
        ' <metadata name="Application">BambuStudio-01.09.03.50</metadata>\n'
        ' <metadata name="BambuStudio:3mfVersion">1</metadata>\n'
        ' <metadata name="Copyright"></metadata>\n'
        ' <metadata name="CreationDate">2024-07-31</metadata>\n'
        ' <metadata name="Description"></metadata>\n'
        ' <metadata name="Designer"></metadata>\n'
        ' <metadata name="License"></metadata>\n'
        ' <metadata name="ModificationDate">2024-07-31</metadata>\n'
        ' <metadata name="Origin"></metadata>\n'
        ' <metadata name="Title"></metadata>\n'
    )
    all_parts = [("normal_part", part)] + list(extra_parts)
    meshes = list(range(1, len(all_parts) + 1))
    holder = len(all_parts) + 1
    files = {}

    def mesh_object(object_id, triangles, indent):
        uid = f' p:UUID="{uuid(1, object_id)}"' if with_production else ""
        return (
            f'{indent}<object id="{object_id}"{uid} type="model">\n'
            + mesh_xml(triangles, ' paint_color="8"' if not with_production else "", indent + " ")
            + f"\n{indent}</object>\n"
        )

    # The object that the build places: one component per part.
    components = ""
    for k, mesh_id in enumerate(meshes):
        path = ' p:path="/3D/Objects/object_1.model"' if with_production else ""
        uid = f' p:UUID="{uuid(2, mesh_id)}"' if with_production else ""
        shift = "1.90734863e-06 0 0" if k == 0 else "0 0 0"
        components += (
            f'   <component{path} objectid="{mesh_id}"{uid} transform="1 0 0 0 1 0 0 0 1 {shift}"/>\n'
        )
    holder_uid = f' p:UUID="{uuid(3, holder)}"' if with_production else ""
    holder_xml = (
        f'  <object id="{holder}"{holder_uid} type="model">\n   <components>\n'
        + components
        + "   </components>\n  </object>\n"
    )
    build_items = items if items is not None else [(holder, STAND)]
    build = " <build" + (f' p:UUID="{uuid(4, 1)}"' if with_production else "") + ">\n"
    for k, (object_id, transform) in enumerate(build_items):
        uid = f' p:UUID="{uuid(5, k + 1)}"' if with_production else ""
        printable = "0" if k in unprintable else "1"
        build += (
            f'  <item objectid="{object_id}"{uid} transform="{text(transform)}" printable="{printable}"/>\n'
        )
    build += " </build>\n"

    if with_production:
        # The meshes are in a model of their own; the root has only the object that places them.
        # (Newer Bambu Studio keeps every mesh object of the plate in that one file.)
        meshes_xml = "".join(
            mesh_object(mesh_id, triangles, "  ")
            for mesh_id, (_, triangles) in zip(meshes, all_parts)
        )
        files["3D/Objects/object_1.model"] = (
            header + " <resources>\n" + meshes_xml + " </resources>\n <build/>\n</model>\n"
        )
        files["3D/3dmodel.model"] = header + " <resources>\n" + holder_xml + " </resources>\n" + build + "</model>\n"
        files["3D/_rels/3dmodel.model.rels"] = relationships(
            [("/3D/Objects/object_1.model", REL_MODEL)]
        )
    else:
        meshes_xml = "".join(
            mesh_object(mesh_id, triangles, "  ")
            for mesh_id, (_, triangles) in zip(meshes, all_parts)
        )
        files["3D/3dmodel.model"] = (
            header + " <resources>\n" + meshes_xml + holder_xml + " </resources>\n" + build + "</model>\n"
        )

    parts_xml = ""
    for mesh_id, (subtype, _) in zip(meshes, all_parts):
        parts_xml += (
            f'    <part id="{mesh_id}" subtype="{subtype}">\n'
            '      <metadata key="name" value="part.stl"/>\n'
            '      <metadata key="matrix" value="1 0 0 1.9073486328125e-06 0 1 0 0 0 0 1 0 0 0 0 1"/>\n'
            '      <metadata key="source_file" value="part.stl"/>\n'
            '      <metadata key="source_object_id" value="0"/>\n'
            f'      <metadata key="source_volume_id" value="{mesh_id - 1}"/>\n'
            '      <mesh_stat edges_fixed="0" degenerate_facets="0" facets_removed="0" facets_reversed="0" backwards_edges="0"/>\n'
            "    </part>\n"
        )
    files["Metadata/model_settings.config"] = (
        '<?xml version="1.0" encoding="UTF-8"?>\n<config>\n'
        f'  <object id="{holder}">\n'
        '    <metadata key="name" value="part.stl"/>\n'
        '    <metadata key="extruder" value="1"/>\n'
        + parts_xml
        + "  </object>\n  <plate>\n"
        '    <metadata key="plater_id" value="1"/>\n'
        '    <metadata key="plater_name" value=""/>\n'
        '    <metadata key="locked" value="false"/>\n'
        '    <metadata key="thumbnail_file" value="Metadata/plate_1.png"/>\n'
        "    <model_instance>\n"
        f'      <metadata key="object_id" value="{holder}"/>\n'
        '      <metadata key="instance_id" value="0"/>\n'
        '      <metadata key="identify_id" value="646"/>\n'
        "    </model_instance>\n  </plate>\n</config>\n"
    )
    files["Metadata/project_settings.config"] = json.dumps(
        {"layer_height": "0.2", "printer_model": "Bambu Lab X1 Carbon", "filament_type": ["PLA"]}
    )
    files["Metadata/slice_info.config"] = (
        '<?xml version="1.0" encoding="UTF-8"?>\n<config>\n  <header>\n'
        '    <header_item key="X-BBL-Client-Type" value="slicer"/>\n'
        '    <header_item key="X-BBL-Client-Version" value="01.09.03.50"/>\n  </header>\n</config>\n'
    )
    files["Metadata/cut_information.xml"] = (
        '<?xml version="1.0" encoding="utf-8"?>\n<objects>\n <object id="1">\n'
        '  <cut_id id="0" check_sum="1" connectors_cnt="0"/>\n </object>\n</objects>\n'
    )
    files["Metadata/plate_1.json"] = json.dumps({"bbox_all": [0, 0, 1, 1], "version": 2})
    for name in ("plate_1.png", "plate_1_small.png", "top_1.png", "pick_1.png"):
        files["Metadata/" + name] = png()
    files["_rels/.rels"] = relationships(
        [
            ("/3D/3dmodel.model", REL_MODEL),
            ("/Metadata/plate_1.png", REL_THUMB),
            ("/Metadata/plate_1.png", BAMBU_NS + "/cover-thumbnail-middle"),
            ("/Metadata/plate_1_small.png", BAMBU_NS + "/cover-thumbnail-small"),
        ]
    )
    files["[Content_Types].xml"] = content_types(png_files=True)
    return files


def prusa_files(part, volumes=(), items=None):
    """PrusaSlicer: one mesh per object that holds all the volumes one after the other (the
    parts of the object, then its modifiers...), and `Slic3r_PE_model.config` that gives each
    volume its range of triangles and its kind. `volumes` are (kind, triangles) of the volumes
    that come after the part."""
    everything = [("ModelPart", part)] + list(volumes)
    triangles = []
    ranges = []
    for kind, shape in everything:
        ranges.append((kind, len(triangles), len(triangles) + len(shape) - 1))
        triangles += shape
    items = items if items is not None else [STAND]
    build = "".join(
        f'  <item objectid="1" transform="{text(t)}" printable="1"/>\n' for t in items
    )
    model = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        f'<model unit="millimeter" xml:lang="en-US" xmlns="{CORE}" xmlns:slic3rpe="{PRUSA_NS}">\n'
        ' <metadata name="slic3rpe:Version3mf">1</metadata>\n'
        ' <metadata name="Title">part</metadata>\n'
        ' <metadata name="Designer"></metadata>\n'
        ' <metadata name="Description">part</metadata>\n'
        ' <metadata name="Copyright"></metadata>\n'
        ' <metadata name="LicenseTerms"></metadata>\n'
        ' <metadata name="Rating"></metadata>\n'
        ' <metadata name="CreationDate">2024-07-31</metadata>\n'
        ' <metadata name="ModificationDate">2024-07-31</metadata>\n'
        ' <metadata name="Application">PrusaSlicer-2.7.1</metadata>\n'
        ' <resources>\n  <object id="1" type="model">\n'
        + mesh_xml(triangles, "", "   ")
        + "\n  </object>\n </resources>\n <build>\n"
        + build
        + " </build>\n</model>\n"
    )
    volumes_xml = ""
    for kind, first, last in ranges:
        volumes_xml += (
            f'  <volume firstid="{first}" lastid="{last}">\n'
            '   <metadata type="volume" key="name" value="part.stl"/>\n'
            f'   <metadata type="volume" key="volume_type" value="{kind}"/>\n'
            '   <metadata type="volume" key="matrix" value="1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1"/>\n'
            '   <metadata type="volume" key="source_file" value="part.stl"/>\n'
            '   <metadata type="volume" key="source_object_id" value="0"/>\n'
            '   <metadata type="volume" key="source_volume_id" value="0"/>\n'
            '   <mesh edges_fixed="0" degenerate_facets="0" facets_removed="0" facets_reversed="0" backwards_edges="0"/>\n'
            "  </volume>\n"
        )
    files = {
        "[Content_Types].xml": content_types(png_files=True),
        "_rels/.rels": relationships(
            [("/3D/3dmodel.model", REL_MODEL), ("/Metadata/thumbnail.png", REL_THUMB)]
        ),
        "3D/3dmodel.model": model,
        "Metadata/Slic3r_PE.config": "; layer_height = 0.2\n; perimeters = 2\n; infill_density = 15%\n",
        "Metadata/Slic3r_PE_model.config": (
            '<?xml version="1.0" encoding="UTF-8"?>\n<config>\n'
            f' <object id="1" instances_count="{len(items)}">\n'
            '  <metadata type="object" key="name" value="part.stl"/>\n'
            + volumes_xml
            + " </object>\n</config>\n"
        ),
        "Metadata/thumbnail.png": png(),
    }
    return files


def cura_files(part):
    """Cura: the mesh is in Cura's frame (y up, so the height of the part is in y), and the item
    turns it a quarter about x into the frame of 3MF (z up) and moves it to the bed."""
    yup = [(x, z, -y) for x, y, z in (p for t in part for p in t)]
    triangles = [tuple(yup[i : i + 3]) for i in range(0, len(yup), 3)]
    # (x, y, z) in Cura's frame -> (x, -z, y) in 3MF: the rows of the matrix are what x, y and z
    # of Cura's frame contribute to x, y and z of 3MF.
    turn = [1, 0, 0, 0, 0, 1, 0, -1, 0, 105, 105, 0]
    model = (
        "<?xml version='1.0' encoding='UTF-8'?>\n"
        f'<model xmlns="{CORE}" xmlns:cura="{CURA_NS}" unit="millimeter" xml:lang="en-US">\n'
        ' <metadata name="Application">Cura</metadata>\n'
        ' <resources>\n  <object id="1" name="part" type="model">\n'
        + mesh_xml(triangles, "", "   ")
        + "\n  </object>\n </resources>\n <build>\n"
        f'  <item objectid="1" transform="{text(turn)}"/>\n'
        " </build>\n</model>\n"
    )
    return {
        "[Content_Types].xml": content_types(),
        "_rels/.rels": relationships([("/3D/3dmodel.model", REL_MODEL)]),
        "3D/3dmodel.model": model,
        "Cura/preferences.cfg": "[general]\nversion = 7\n",
        "Cura/machine_settings.global.cfg": "[general]\nname = printer\n",
    }


def plain_files(part, resources, build):
    model = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        f'<model unit="millimeter" xml:lang="en-US" xmlns="{CORE}">\n'
        ' <metadata name="Application">make_3mf_slicers.py</metadata>\n'
        f" <resources>\n{resources} </resources>\n <build>\n{build} </build>\n</model>\n"
    )
    return {
        "[Content_Types].xml": content_types(),
        "_rels/.rels": relationships([("/3D/3dmodel.model", REL_MODEL)]),
        "3D/3dmodel.model": model,
    }


# ----------------------------------------------------------------------------------------------
# The cases: how to write each, and what a reader must do with it.
# ----------------------------------------------------------------------------------------------


class Case:
    """`result` is "read", "read, notice", "objects", "shells" or "refuse"; `placed` is the transform
    that stands the part where the build puts it (a mirror among them); `message` is a word that the
    refusal must contain, or the number of objects of an "objects" case."""

    def __init__(self, name, files, placed_by, result, message=None, note=None):
        self.name = name
        self.files = files
        self.placed_by = placed_by
        self.result = result
        self.message = message
        self.note = note


def make_cases(part):
    cases = {}
    modifier_box = box(-3, -3, -1, 3, 3, 9)
    cut_box = box(-3, -3, -1, 3, 3, 9)

    cases["bambu"] = Case("bambu", bambu_files(part), STAND, "read")
    cases["bambu-production"] = Case(
        "bambu-production", bambu_files(part, with_production=True), STAND, "read"
    )
    cases["bambu-modifier"] = Case(
        "bambu-modifier",
        bambu_files(part, extra_parts=[("modifier_part", modifier_box)]),
        STAND,
        "read, notice",
        note="left out",
    )
    cases["bambu-negative"] = Case(
        "bambu-negative",
        bambu_files(part, extra_parts=[("negative_part", cut_box)]),
        STAND,
        "refuse",
        message="negative",
    )
    copy = list(STAND)
    copy[9] += 40
    cases["bambu-copies"] = Case(
        "bambu-copies",
        bambu_files(part, items=[(2, STAND), (2, copy)]),
        STAND,
        "objects",
        message="2",
    )
    cases["bambu-unprintable"] = Case(
        "bambu-unprintable",
        bambu_files(part, items=[(2, STAND), (2, copy)], unprintable=(1,)),
        STAND,
        "read, notice",
        note="left out",
    )
    cases["prusa"] = Case("prusa", prusa_files(part), STAND, "read")
    cases["prusa-modifier"] = Case(
        "prusa-modifier",
        prusa_files(part, volumes=[("ParameterModifier", modifier_box)]),
        STAND,
        "read, notice",
        note="left out",
    )
    cases["prusa-negative"] = Case(
        "prusa-negative",
        prusa_files(part, volumes=[("NegativeVolume", cut_box)]),
        STAND,
        "refuse",
        message="negative",
    )
    cases["prusa-instances"] = Case(
        "prusa-instances", prusa_files(part, items=[STAND, copy]), STAND, "objects", message="2"
    )
    # Written y-up and turned back by the item, the part stands where it was built, moved by the
    # translation of the item.
    cases["cura"] = Case("cura", cura_files(part), [1, 0, 0, 0, 1, 0, 0, 0, 1, 105, 105, 0], "read")

    mirror = [-1, 0, 0, 0, 1, 0, 0, 0, 1, 60, 70, 80]
    resources = f'  <object id="1" type="model">\n{mesh_xml(part, "", "   ")}\n  </object>\n'
    cases["mirrored"] = Case(
        "mirrored",
        plain_files(part, resources, f'  <item objectid="1" transform="{text(mirror)}"/>\n'),
        mirror,
        "read",
    )

    # An object of two levels of components: a quarter turn about z at the outer one, a mirror in
    # x at the inner one, and the item moves the whole.
    turn_z = [0, 1, 0, -1, 0, 0, 0, 0, 1, 5, 0, 0]
    mirror_x = [-1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0]
    stand = [1, 0, 0, 0, 1, 0, 0, 0, 1, 30, 40, 50]
    resources = (
        f'  <object id="1" type="model">\n{mesh_xml(part, "", "   ")}\n  </object>\n'
        f'  <object id="2" type="model"><components><component objectid="1" transform="{text(mirror_x)}"/></components></object>\n'
        f'  <object id="3" type="model"><components><component objectid="2" transform="{text(turn_z)}"/></components></object>\n'
    )
    nested = then(then(mirror_x, turn_z), stand)
    cases["nested"] = Case(
        "nested",
        plain_files(part, resources, f'  <item objectid="3" transform="{text(stand)}"/>\n'),
        nested,
        "read",
    )

    resources = (
        f'  <object id="1" type="model">\n{mesh_xml(part, "", "   ")}\n  </object>\n'
        '  <object id="2" type="model"><components>'
        '<component objectid="1"/>'
        '<component objectid="1" transform="1 0 0 0 1 0 0 0 1 40 0 0"/>'
        "</components></object>\n"
    )
    cases["reused"] = Case(
        "reused",
        plain_files(part, resources, '  <item objectid="2"/>\n'),
        IDENTITY,
        "shells",
    )
    return cases


# ----------------------------------------------------------------------------------------------
# Writing and checking.
# ----------------------------------------------------------------------------------------------


def write_package(path, files):
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as package:
        # `[Content_Types].xml` first, as the programs write it.
        order = sorted(files, key=lambda name: (name != "[Content_Types].xml", name))
        for name in order:
            data = files[name]
            package.writestr(name, data.encode("utf-8") if isinstance(data, str) else data)


def expected_extent(case, part):
    """The bounding box that `info` must print for a case that is read."""
    return extent(placed(part, case.placed_by))


def check(binary, out_dir, cases, part):
    """Runs `info` on every case and compares. Returns the number of cases that differ."""
    wrong = 0
    for case in cases:
        path = os.path.join(out_dir, case.name + ".3mf")
        run = subprocess.run(
            [binary, "info", path],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            universal_newlines=True,
        )
        # The name of the file is in the first line: a word of the message must not be found in it.
        out = run.stdout.replace(path, "<file>")
        problems = []
        if case.result == "refuse":
            if run.returncode == 0:
                problems.append("it was read, a refusal was expected")
            if case.message and case.message not in out:
                problems.append(f"the message lacks {case.message!r}")
        elif case.result == "objects":
            count = int(case.message)
            want = expected_extent(case, part)
            boxes = re.findall(r"Bounding box\s*:\s*(\S+) x (\S+) x (\S+)", out)
            if run.returncode != 0:
                problems.append("it was refused: " + out.strip().splitlines()[-1][:120])
            elif f"Object        : {count} of {count}" not in out:
                problems.append(f"it does not list {count} objects")
            elif len(boxes) != count or any(
                abs(float(a) - b) > 1e-3 for box_ in boxes for a, b in zip(box_, want)
            ):
                problems.append(f"bounding boxes {boxes}, expected {count} of {want}")
            elif out.count("Verdict: valid closed solid.") != count:
                problems.append("an object is not a valid closed solid")
        elif case.result == "shells":
            if run.returncode != 0:
                problems.append("it was refused: " + out.strip().splitlines()[-1][:120])
            elif "Object        :" in out or "Shells        : 2" not in out:
                problems.append("it is not one object of two shells")
            elif f"Triangles     : {2 * len(part)}" not in out or "Verdict: valid closed solid." not in out:
                problems.append("it is not a valid closed solid of two parts")
        else:
            if run.returncode != 0:
                problems.append("it was refused: " + out.strip().splitlines()[-1][:120])
            else:
                want = expected_extent(case, part)
                found = re.search(r"Bounding box\s*:\s*(\S+) x (\S+) x (\S+)", out)
                got = tuple(float(w) for w in found.groups()) if found else ()
                if len(got) != 3 or any(abs(a - b) > 1e-3 for a, b in zip(got, want)):
                    problems.append(f"bounding box {got}, expected {want}")
                triangles = len(part)
                if f"Triangles     : {triangles}" not in out:
                    problems.append(f"the triangles are not {triangles}")
                if "Verdict: valid closed solid." not in out:
                    problems.append("it is not a valid closed solid")
                if case.note and case.note not in out:
                    problems.append(f"no notice with {case.note!r}")
        status = "differs" if problems else "ok"
        wrong += bool(problems)
        print(f"{case.name:20s} {case.result:13s} {status}" + ("  " + "; ".join(problems) if problems else ""))
    return wrong


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("out_dir", nargs="?")
    parser.add_argument("--case", action="append", help="only this case (more than once)")
    parser.add_argument("--stl", help="the part, instead of the L-shaped bracket")
    parser.add_argument("--list", action="store_true")
    parser.add_argument("--check", metavar="SOLIDIFY", help="run `solidify info` on each package")
    args = parser.parse_args()

    part = centred(read_stl(args.stl)) if args.stl else bracket()
    cases = make_cases(part)
    if args.list:
        for case in cases.values():
            print(f"{case.name:20s} {case.result}")
        return 0
    if not args.out_dir:
        parser.error("OUT_DIR is needed")
    chosen = [cases[name] for name in (args.case or cases)]
    os.makedirs(args.out_dir, exist_ok=True)
    for case in chosen:
        write_package(os.path.join(args.out_dir, case.name + ".3mf"), case.files)
    print(f"{len(chosen)} packages in {args.out_dir}")
    if args.check:
        return 1 if check(args.check, args.out_dir, chosen, part) else 0
    return 0


if __name__ == "__main__":
    sys.exit(main())
