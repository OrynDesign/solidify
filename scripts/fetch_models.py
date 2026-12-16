#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Fetches the files of a manifest of yours into your models database (see `models_db.py`), checking each against the SHA-256 of
the manifest. The repository holds no manifest and no model: the manifest is a file of your own, kept with your database. It lists the
files that an open repository holds at a fixed commit: the repository, the commit, the path, the licence, the size and the hash of each,
never the data. A part may also name `stl`, a mesh that the repository holds for it (same commit, same keys but the licence): it is
fetched next to the part under the same name with its own extension, which is how the database pairs a part with its mesh.

The manifest (`{"format": "solidify-truth", "version": 1, "parts": [...]}`), one entry per part:
`{"id": "folder/name", "repo": "ORG/REPO", "commit": 40 hex digits, "path": "path/in/the/repo.step", "sha256": 64 hex digits,
"bytes": N, "license": "...", "stl": {"path": "...", "sha256": "...", "bytes": N}}` (`license` and `stl` are optional, other keys are kept
and ignored). The file is written as `<id><extension of the path>` under `--dir`, so the identifier of the database is the `id`.

Usage (the stdlib only, Python 3.6 or later; `git` for `--clones`):

    python3 scripts/fetch_models.py --manifest FILE --dir FOLDER [--root FOLDER] [--max-gb 5] [--clones FOLDER] [--only ID ...]

There is no built-in folder: `--manifest` and `--dir` are required. A part that is there with the right hash is left alone (a second
run fetches nothing). A missing one is taken, one at a time, from the local clone `<clones>/<repository name>` if there is one that holds
the commit (`git show COMMIT:path`, with the network forbidden to git: a partial clone never fetches a blob behind our back), else from
`raw.githubusercontent.com` at the commit of the manifest, with the generic `User-Agent: solidify-fetch-models` (the only host allowed,
redirects included). Nothing is cloned. A file with another hash is refused: it is read into `<file>.part` and renamed only when its size
and hash are those of the manifest, otherwise removed; a file already in the folder with another hash is reported and kept (delete it to
fetch it again). Everything under `--root` (default: `--dir`; give the folder that holds `--dir` and the clones to count the clones too)
may be at most `--max-gb` GB (default 5, every file counted): a run that would pass it stops before fetching. The first error stops the
run (exit 1); what was already checked stays. `--base-url URL` names another server (tests), `--offline` forbids the network.
"""
import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request

BASE_URL = "https://raw.githubusercontent.com/"
HOST = "raw.githubusercontent.com"
USER_AGENT = "solidify-fetch-models"
KEYS = ("id", "repo", "commit", "path", "sha256", "bytes")
CAD_EXT, MESH_EXT = (".step", ".stp"), (".stl", ".3mf", ".obj", ".ply")  # as models_db.py finds them


class Refused(Exception):
    """A download or a manifest that must not be used: the message says why."""


def load_list(path):
    """The parts of a manifest, after checking each entry (unique ids, 40-digit commits, 64-digit hashes, `ORG/REPO`, files of the
    kinds the database knows)."""
    with open(path) as f:
        data = json.load(f)
    if data.get("format") != "solidify-truth" or not isinstance(data.get("parts"), list):
        raise Refused("%s is not a manifest (format solidify-truth, a list of parts)" % path)
    seen = set()
    for p in data["parts"]:
        missing = [k for k in KEYS if k not in p]
        if missing:
            raise Refused("%s: part %s has no %s" % (path, p.get("id"), ", ".join(missing)))
        if not re.fullmatch(r"[A-Za-z0-9_.-]+(/[A-Za-z0-9_.-]+)*", str(p["id"])) or p["id"] in seen or any(set(x) == {"."} for x in p["id"].split("/")):
            raise Refused("%s: part %s has a bad or repeated id" % (path, p["id"]))
        if not (isinstance(p["bytes"], int) and p["bytes"] > 0) or not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", p["repo"]):
            raise Refused("%s: part %s has a bad size or repository" % (path, p["id"]))
        if not re.fullmatch("[0-9a-f]{40}", p["commit"]) or not re.fullmatch("[0-9a-f]{64}", p["sha256"]):
            raise Refused("%s: part %s has no full commit (40 hex digits) or no SHA-256 (64 hex digits)" % (path, p["id"]))
        if p["path"].startswith("/") or ".." in p["path"].split("/") or not p["path"].lower().endswith(CAD_EXT + MESH_EXT):
            raise Refused("%s: part %s has a path outside its repository or not to a STEP or mesh file" % (path, p["id"]))
        stl = p.get("stl")
        if stl is not None and not (isinstance(stl, dict) and isinstance(stl.get("bytes"), int) and stl["bytes"] > 0
                                    and re.fullmatch("[0-9a-f]{64}", str(stl.get("sha256"))) and str(stl.get("path", "")).lower().endswith(MESH_EXT)
                                    and not stl["path"].startswith("/") and ".." not in stl["path"].split("/")):
            raise Refused("%s: part %s has a bad `stl` (a path to a mesh file inside the repository, its bytes and its SHA-256)" % (path, p["id"]))
        seen.add(p["id"])
    return data["parts"]


def sha256_of(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def tree_bytes(folder):
    """Every file under the folder, the subfolders (and the `.git` of the clones) included."""
    total = 0
    for here, _, names in os.walk(folder):
        for n in names:
            try:
                total += os.lstat(os.path.join(here, n)).st_size
            except OSError:
                pass
    return total


def host_allowed(url, base):
    """Only https `raw.githubusercontent.com`, or the host of a `--base-url` (tests)."""
    parts = urllib.parse.urlsplit(url)
    if parts.scheme == "https" and (parts.hostname or "").lower() == HOST:
        return True
    return base != BASE_URL and (parts.scheme, parts.netloc) == urllib.parse.urlsplit(base)[:2]


class SameSiteOnly(urllib.request.HTTPRedirectHandler):
    def __init__(self, base):
        self.base = base

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        if not host_allowed(newurl, self.base):
            raise Refused("redirected to %s: only %s is allowed" % (newurl, HOST))
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def url_of(part, base):
    return "%s%s/%s/%s" % (base, part["repo"], part["commit"], urllib.parse.quote(part["path"]))


def finish(part, tmp, dest, got, digest):
    """Renames the file read into `tmp` when it is the file of the manifest; removes it otherwise."""
    if got != part["bytes"] or digest != part["sha256"]:
        raise Refused("%s: %d bytes, sha256 %s: not the file of the manifest (%d bytes), refused" % (part["name"], got, digest[:12], part["bytes"]))
    os.replace(tmp, dest)


def download(part, dest, base):
    """Reads the file into dest + '.part' (never more bytes than the manifest says) and renames it when it matches."""
    url = url_of(part, base)
    if not host_allowed(url, base):
        raise Refused("%s: only %s is allowed" % (url, HOST))
    opener = urllib.request.build_opener(SameSiteOnly(base))
    tmp, got, digest = dest + ".part", 0, hashlib.sha256()
    try:
        with opener.open(urllib.request.Request(url, headers={"User-Agent": USER_AGENT}), timeout=120) as response, open(tmp, "wb") as f:
            for block in iter(lambda: response.read(1 << 16), b""):
                got += len(block)
                if got > part["bytes"]:
                    raise Refused("%s: more than the %d bytes of the manifest, refused" % (part["name"], part["bytes"]))
                digest.update(block)
                f.write(block)
        finish(part, tmp, dest, got, digest.hexdigest())
    finally:
        if os.path.exists(tmp):
            os.remove(tmp)


def from_clone(part, dest, clones):
    """Takes the file from `<clones>/<repository name>` (`git show COMMIT:path`, no network). False if the clone, the commit or
    the blob is not there (a partial clone has some blobs only): the caller goes to the network."""
    clone = os.path.join(clones, part["repo"].split("/")[1])
    if not os.path.isdir(clone):
        return False
    env = dict(os.environ, GIT_ALLOW_PROTOCOL="none", GIT_TERMINAL_PROMPT="0")  # a missing blob must fail, not be fetched
    tmp, digest, got = dest + ".part", hashlib.sha256(), 0
    try:
        with open(tmp, "wb") as f, subprocess.Popen(["git", "-C", clone, "show", "%s:%s" % (part["commit"], part["path"])],
                                                    stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=env) as git:
            for block in iter(lambda: git.stdout.read(1 << 16), b""):
                got += len(block)
                if got > part["bytes"]:
                    git.kill()
                    raise Refused("%s: the clone holds more than the %d bytes of the manifest, refused" % (part["name"], part["bytes"]))
                digest.update(block)
                f.write(block)
        if git.returncode != 0:
            return False
        finish(part, tmp, dest, got, digest.hexdigest())
        return True
    finally:
        if os.path.exists(tmp):
            os.remove(tmp)


def files_of(parts):
    """What to fetch for each part: its file as `<id><extension>` and, if it names one, its mesh as `<id><extension of the mesh>`.
    Each is a dict with the keys `fetch` and `from_clone` use (id, repo, commit, path, sha256, bytes) and the `name` of the file."""
    for p in parts:
        yield dict(p, name=p["id"] + os.path.splitext(p["path"])[1].lower())
        if p.get("stl"):
            yield dict(p, name=p["id"] + os.path.splitext(p["stl"]["path"])[1].lower(), path=p["stl"]["path"], sha256=p["stl"]["sha256"], bytes=p["stl"]["bytes"])


def fetch(parts, folder, root, max_bytes, base=BASE_URL, clones=None, offline=False, say=print):
    """Makes the folder hold every part of the manifest (and the mesh for those that name one). Returns the number
    of files fetched now."""
    os.makedirs(folder, exist_ok=True)
    fetched = 0
    for p in files_of(parts):
        dest = os.path.join(folder, *p["name"].split("/"))
        if os.path.exists(dest):
            if os.path.getsize(dest) != p["bytes"] or sha256_of(dest) != p["sha256"]:
                raise Refused("%s is not the file of the manifest (%d bytes, sha256 %s): delete it to fetch it again" % (dest, p["bytes"], p["sha256"][:12]))
            continue
        if tree_bytes(root) + p["bytes"] > max_bytes:
            raise Refused("%s would hold more than %.1f GB with %s: nothing more is fetched" % (root, max_bytes / 1e9, p["name"]))
        say("fetching %s (%d bytes)" % (p["name"], p["bytes"]))
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        if clones and from_clone(p, dest, clones):
            fetched += 1
        elif offline:
            raise Refused("%s is in no clone and --offline forbids the network" % p["name"])
        else:
            download(p, dest, base)
            fetched += 1
    return fetched


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--manifest", required=True, metavar="FILE", help="your manifest of the files to fetch")
    ap.add_argument("--dir", required=True, metavar="FOLDER", help="the folder of the parts, your database (created if it is not there)")
    ap.add_argument("--root", metavar="FOLDER", help="the folder whose whole content is limited by --max-gb (default: --dir)")
    ap.add_argument("--max-gb", type=float, default=5.0, help="most GB the root may hold (default 5)")
    ap.add_argument("--clones", metavar="FOLDER", help="take the files from the clones `FOLDER/<repository name>` when they hold them")
    ap.add_argument("--only", nargs="+", metavar="ID", help="only these parts")
    ap.add_argument("--base-url", default=BASE_URL, help="the server, for tests (default raw.githubusercontent.com)")
    ap.add_argument("--offline", action="store_true", help="never use the network")
    a = ap.parse_args()
    folder = a.dir
    root = a.root or folder
    try:
        parts = load_list(a.manifest)
        if a.only:
            unknown = sorted(set(a.only) - {p["id"] for p in parts})
            if unknown:
                raise Refused("not in the manifest: %s" % ", ".join(unknown))
            parts = [p for p in parts if p["id"] in a.only]
        total = sum(p["bytes"] for p in files_of(parts))
        if total > a.max_gb * 1e9:
            raise Refused("the manifest holds %.2f GB, over the %.1f GB limit" % (total / 1e9, a.max_gb))
        fetched = fetch(parts, folder, root, a.max_gb * 1e9, a.base_url, a.clones, a.offline)
    except (Refused, urllib.error.URLError, OSError) as e:
        sys.exit("fetch_models: %s" % e)
    print("%d parts in %s (%d files fetched now, %.1f MB in the folder, %.2f GB under %s)" % (
        len(parts), folder, fetched, tree_bytes(folder) / 1e6, tree_bytes(root) / 1e9, root))


if __name__ == "__main__":
    main()
