#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""The database of reference models: one folder of the user, never part of this repository.

A database is any folder (a private git repository cloned into a folder is one). It is given with `--models SPEC` or the
environment variable `SOLIDIFY_MODELS`; SPEC is a folder or a git URL (`https://`, `ssh://`, `git@host:path`, `file://`): a
URL is cloned with `--depth 1`, with the git credentials of the user (this script neither reads nor stores them), into
`$SOLIDIFY_MODELS_CACHE/<hash of the URL>` or `~/.cache/solidify-models/<hash of the URL>`, and `--refresh` updates it.

What is in the folder is found by its extension (links are followed, folders are free, names with a leading dot are skipped):
`.step` and `.stp` are CAD parts (the original, the right answer); `.stl`, `.3mf`, `.obj` and `.ply` are meshes. The identifier
of a file is its path under the folder without the extension, with `/`. A mesh with the same identifier as a CAD part is the
mesh that an exporter wrote for that part (it becomes the `mesh` of the part, and takes its `set` and `unit`; `mesh` in
models.json names another one). A mesh with the tag `of:ID` is a mesh of the part with that identifier too, whatever its name
(a database may hold several qualities of a part): when the part has no mesh of its own name the `mesh` of the part is the one of
them tagged `medium`, else the first by identifier; the meshes tagged `of:ID` keep their own `set` and `unit`.

An optional `models.json` in the folder adds to or corrects what is found:

    {"format": "solidify-models", "version": 1, "models": [
      {"id": "x/y", "file": "x/y.step", "kind": "cad", "unit": "mm", "set": "dev", "sha256": "...", "mesh": "x/y.stl",
       "tags": ["a"]}]}

Only `file` is needed; the rest takes what the extension and the defaults say (`unit` mm, `set` dev, the other half being
`test`: models that no work has been tuned on). `unit` is one of mm, cm, m, in.

    python3 scripts/models_db.py [--models SPEC] [--refresh] list [--kind cad|mesh] [--set dev|test]
    python3 scripts/models_db.py [--models SPEC] [--refresh] check     (sha256 of models.json, missing files, CAD and mesh pairs)
(`--models` and `--refresh` may also come after `list` or `check`.)

From another script (Python 3.6 or later, standard library only): `root, entries = models_db.load(args.models, args.refresh)`
after `models_db.add_arguments(parser)`, or `require`, `resolve`, `discover` and `select` one by one. With no database
`require` and `load` end the process with code 2 and the message in `NO_DB`.
"""
import argparse
import collections
import fnmatch
import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

CAD_EXT = (".step", ".stp")
MESH_EXT = (".stl", ".3mf", ".obj", ".ply")  # also the order in which one of two meshes with the same identifier is taken
UNITS_MM = {"mm": 1.0, "cm": 10.0, "m": 1000.0, "in": 25.4}  # millimetres in one unit
NO_DB = "No models database: give --models FOLDER_OR_GIT_URL or set SOLIDIFY_MODELS (see doc/models.md)"
URL = re.compile(r"^(?:(?:https?|ssh|git|file)://|[\w.-]+@[\w.-]+:)")

Entry = collections.namedtuple("Entry", "id kind path mesh unit set sha256 tags")


class ModelsError(Exception):
    """The database cannot be used: a folder that is not there, a git failure, a models.json that is wrong."""


def add_arguments(parser, after_command=False):
    """`--models` and `--refresh` on `parser`; on a sub-parser (`after_command`) what is not given leaves what the main parser read."""
    keep = {"default": argparse.SUPPRESS} if after_command else {}
    parser.add_argument("--models", metavar="SPEC", help="folder or git URL of the database (default: $SOLIDIFY_MODELS)", **keep)
    parser.add_argument("--refresh", action="store_true", help="update the clone of a git URL", **keep)


def _git(*args):
    try:
        done = subprocess.run(("git",) + args, stderr=subprocess.PIPE, universal_newlines=True)
    except OSError as e:
        raise ModelsError("git cannot be run: %s" % e)
    if done.returncode:  # git asks for a password on the terminal, not on stderr, so a capture hides no prompt
        raise ModelsError("git %s failed: %s" % (args[0] if args[0] != "-C" else args[2], done.stderr.strip()))


def resolve(spec=None, refresh=False):
    """The folder of the database, or None when none is given (neither SPEC nor $SOLIDIFY_MODELS)."""
    spec = spec or os.environ.get("SOLIDIFY_MODELS")
    if not spec:
        return None
    if URL.match(spec):
        cache = os.environ.get("SOLIDIFY_MODELS_CACHE") or os.path.join(os.path.expanduser("~"), ".cache", "solidify-models")
        dest = Path(cache) / hashlib.sha256(spec.encode("utf-8")).hexdigest()[:16]
        if (dest / ".git").is_dir():
            if refresh:
                _git("-C", str(dest), "fetch", "--quiet", "--depth", "1", "origin", "HEAD")
                _git("-C", str(dest), "reset", "--quiet", "--hard", "FETCH_HEAD")
        else:
            dest.parent.mkdir(parents=True, exist_ok=True)
            _git("clone", "--quiet", "--depth", "1", "--", spec, str(dest))
        return dest
    root = Path(spec).expanduser()
    if not root.is_dir():
        raise ModelsError("models folder not found: %s" % root)
    return root


def require(spec=None, refresh=False):
    """`resolve`, but with no database (or an unusable one) it prints the message and ends the process with code 2."""
    try:
        root = resolve(spec, refresh)
    except ModelsError as e:
        print(e, file=sys.stderr)
        raise SystemExit(2)
    if root is None:
        print(NO_DB, file=sys.stderr)
        raise SystemExit(2)
    return root


def load(spec=None, refresh=False):
    """`(root, entries)` of the database; process end with code 2 as `require` when there is none or `models.json` is wrong."""
    root = require(spec, refresh)
    try:
        return root, discover(root)
    except ModelsError as e:
        print(e, file=sys.stderr)
        raise SystemExit(2)


def sha256_file(path):
    h = hashlib.sha256()
    with open(str(path), "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def _walk(root):
    seen = set()  # shortcut: a folder reached through two links is read once (it also stops a link loop), no better need yet
    for dirpath, dirs, files in os.walk(str(root), followlinks=True):
        real = os.path.realpath(dirpath)
        if real in seen:
            dirs[:] = []
            continue
        seen.add(real)
        dirs[:] = sorted(d for d in dirs if not d.startswith("."))
        for name in sorted(files):
            if not name.startswith("."):
                yield Path(dirpath) / name


def _kind_of(path):
    ext = path.suffix.lower()
    return "cad" if ext in CAD_EXT else "mesh" if ext in MESH_EXT else None


def _records(root):
    f = root / "models.json"
    if not f.is_file():
        return []
    try:
        doc = json.loads(f.read_text(encoding="utf-8"))
    except ValueError as e:
        raise ModelsError("%s: %s" % (f, e))
    if not (isinstance(doc, dict) and doc.get("format") == "solidify-models" and doc.get("version") == 1
            and isinstance(doc.get("models"), list)):
        raise ModelsError('%s: not a {"format": "solidify-models", "version": 1, "models": [...]} file' % f)
    return doc["models"]


def _rel(root, value, what):
    """A path of models.json as a path under `root`: relative and without `..` (the folder can come from a clone)."""
    if not isinstance(value, str) or not value or os.path.isabs(value) or ".." in re.split(r"[\\/]", value):
        raise ModelsError("models.json: %s must be a relative path under the folder without '..', got %r" % (what, value))
    return root / value


def discover(root):
    """The entries of the folder `root`, sorted by identifier and kind: what the extensions say, then what models.json says."""
    root = Path(root)
    ents = {}  # path -> fields
    parts = [p for p in _walk(root) if _kind_of(p)]
    for p in sorted(parts, key=lambda p: (p.relative_to(root).with_suffix("").as_posix(), (CAD_EXT + MESH_EXT).index(p.suffix.lower()))):
        ents[p] = dict(id=p.relative_to(root).with_suffix("").as_posix(), kind=_kind_of(p), path=p, mesh=None, unit="mm",
                       set="dev", sha256=None, tags=())
    explicit, mesh_of = set(), {}
    for rec in _records(root):
        if not isinstance(rec, dict):
            raise ModelsError("models.json: a model must be an object, got %r" % (rec,))
        p = _rel(root, rec.get("file"), "file")
        kind = rec.get("kind") or _kind_of(p)
        if kind not in ("cad", "mesh"):
            raise ModelsError("models.json: %s: give kind cad or mesh" % rec["file"])
        e = ents.setdefault(p, dict(id=p.relative_to(root).with_suffix("").as_posix(), kind=kind, path=p, mesh=None, unit="mm",
                                    set="dev", sha256=None, tags=()))
        e["kind"] = kind
        for key in ("id", "unit", "set", "sha256", "tags"):
            if key in rec:
                e[key] = rec[key]
        if e["unit"] not in UNITS_MM:
            raise ModelsError("models.json: %s: unit %r is not one of %s" % (rec["file"], e["unit"], ", ".join(UNITS_MM)))
        if e["set"] not in ("dev", "test"):
            raise ModelsError("models.json: %s: set %r is not dev or test" % (rec["file"], e["set"]))
        e["sha256"] = e["sha256"].lower() if e["sha256"] else None
        e["tags"] = tuple(str(t) for t in e["tags"])
        explicit.add(p)
        if rec.get("mesh"):
            mesh_of[p] = _rel(root, rec["mesh"], "mesh")
    meshes, of = {}, {}  # the meshes by identifier, and by the part that their tag `of:ID` names
    for e in ents.values():
        if e["kind"] == "mesh":
            meshes.setdefault(e["id"], e)
            for t in e["tags"]:
                if t.startswith("of:"):
                    of.setdefault(t[3:], []).append(e)
    for p, e in ents.items():
        if e["kind"] == "cad":
            m = mesh_of.get(p)
            if m is None and e["id"] in meshes:  # the mesh with the id of a part is of its half and unit, unless models.json lists it
                m = meshes[e["id"]]["path"]
                if m not in explicit:
                    ents[m].update(set=e["set"], unit=e["unit"])
            if m is None and e["id"] in of:
                m = min(of[e["id"]], key=lambda x: ("medium" not in x["tags"], x["id"]))["path"]
            e["mesh"] = m
    return sorted((Entry(**e) for e in ents.values()), key=lambda e: (e.id, e.kind))


def select(entries, patterns=None, kind=None, set_=None):
    """The entries whose identifier, or last part of it, matches one of the glob `patterns`, of that kind and that set."""
    if isinstance(patterns, str):
        patterns = [patterns]
    match = lambda e: any(fnmatch.fnmatchcase(e.id, p) or fnmatch.fnmatchcase(e.id.rsplit("/", 1)[-1], p) for p in patterns)
    return [e for e in entries if (not patterns or match(e)) and kind in (None, e.kind) and set_ in (None, e.set)]


def check(root, entries):
    """Prints what is wrong (missing file, sha256 that differs) and the pairs; the number of problems."""
    bad = 0
    for e in entries:
        for what, p in (("file", e.path), ("mesh", e.mesh)):
            if p is not None and not p.is_file():
                print("MISSING %s %s (%s): %s" % (what, e.id, e.kind, p.relative_to(root)))
                bad += 1
        if e.sha256 and e.path.is_file() and sha256_file(e.path) != e.sha256:
            print("SHA256 %s (%s): %s differs from models.json" % (e.id, e.kind, e.path.relative_to(root)))
            bad += 1
    cad = [e for e in entries if e.kind == "cad"]
    paired = [e for e in cad if e.mesh]
    print("%d CAD parts, %d meshes, %d CAD parts with a mesh, %d problems" % (len(cad), len(entries) - len(cad), len(paired), bad))
    for e in cad:
        if not e.mesh:
            print("NOTE CAD part without a mesh: %s" % e.id)
    return bad


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    add_arguments(ap)
    sub = ap.add_subparsers(dest="cmd")
    ls = sub.add_parser("list", help="the entries: id, kind, set, unit, file, mesh (tab separated)")
    add_arguments(ls, True)
    ls.add_argument("--kind", choices=("cad", "mesh"))
    ls.add_argument("--set", choices=("dev", "test"))
    add_arguments(sub.add_parser("check", help="sha256 of models.json, missing files, CAD and mesh pairs"), True)
    args = ap.parse_args(argv)
    if args.cmd is None:
        ap.error("give list or check")
    root, entries = load(args.models, args.refresh)
    if args.cmd == "check":
        return 1 if check(root, entries) else 0
    rel = lambda p: p.relative_to(root).as_posix() if p else "-"
    for e in select(entries, kind=args.kind, set_=args.set):
        print("\t".join((e.id, e.kind, e.set, e.unit, rel(e.path), rel(e.mesh))))
    return 0


if __name__ == "__main__":
    sys.exit(main())
