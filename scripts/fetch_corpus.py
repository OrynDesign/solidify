#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Downloads the models of the test corpus (`scripts/corpus.json`, about 40 real models of the public mesh data set) into
one folder that can be deleted, and checks each of them against the SHA-256 of the list. The models are never part
of the repository: the list holds only the id, the name, the author, the license, the size, the triangles and the hash.

Usage (the stdlib only, Python 3.6 or later):

    python3 scripts/fetch_corpus.py [--dir FOLDER] [--max-mb 80]

The default folder is `/tmp/solidify-work/models/corpus/`; the model `<id>` is the file `<id>.stl` there. A model that
is there and has the right hash is left alone (so a second run downloads nothing); a missing one is fetched, one at
a time, from `huggingface.co` (its redirects may lead only to `huggingface.co` and `hf.co`, the CDN of the same
site) with the generic `User-Agent: solidify-corpus-fetch`. A file with another hash is refused: a download is read
into `<id>.stl.part` and renamed only when its size and hash are those of the list, otherwise it is removed; a file
already in the folder with another hash is reported and kept (delete it to fetch it again). The folder may hold at
most `--max-mb` MB (default 80, every file counted): a run that would pass it stops before downloading. The first
error stops the run (exit 1); what was already checked stays. `--list FILE` reads another list and `--base-url URL`
another server (tests). Delete the folder when the day is over.
"""
import argparse
import hashlib
import json
import os
import re
import sys
import urllib.error
import urllib.parse
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
DEFAULT_DIR = "/tmp/solidify-work/models/corpus"
BASE_URL = "https://huggingface.co/datasets/public-mesh/public-mesh/resolve/main/raw_meshes/"
USER_AGENT = "solidify-corpus-fetch"
KEYS = ("id", "name", "author", "license", "kind", "set", "bytes", "triangles", "sha256")


class Refused(Exception):
    """A download or a list that must not be used: the message says why."""


def load_list(path):
    """The models of a corpus list, after checking each entry (ids are unique, hashes are 64 hex digits)."""
    with open(path) as f:
        data = json.load(f)
    if data.get("format") != "solidify-corpus":
        raise Refused("%s is not a corpus list (format solidify-corpus)" % path)
    seen = set()
    for m in data["models"]:
        missing = [k for k in KEYS if k not in m]
        if missing:
            raise Refused("%s: model %s has no %s" % (path, m.get("id"), ", ".join(missing)))
        if not (isinstance(m["id"], int) and isinstance(m["bytes"], int) and m["bytes"] > 0) or m["id"] in seen:
            raise Refused("%s: model %s has a bad or repeated id or a bad size" % (path, m["id"]))
        if m["set"] not in ("dev", "test"):
            raise Refused("%s: model %s is in the set %r, not dev or test" % (path, m["id"], m["set"]))
        if not re.fullmatch("[0-9a-f]{64}", m["sha256"]):
            raise Refused("%s: model %s has no SHA-256 (64 hex digits)" % (path, m["id"]))
        seen.add(m["id"])
    return data["models"]


def sha256_of(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def folder_bytes(folder):
    return sum(os.path.getsize(os.path.join(folder, n)) for n in os.listdir(folder) if os.path.isfile(os.path.join(folder, n)))


def host_allowed(url, base):
    """Only https hosts of Hugging Face (huggingface.co, hf.co and their subdomains), or the host of a `--base-url`."""
    parts = urllib.parse.urlsplit(url)
    host = (parts.hostname or "").lower()
    if parts.scheme == "https" and any(host == d or host.endswith("." + d) for d in ("huggingface.co", "hf.co")):
        return True
    return base != BASE_URL and (parts.scheme, parts.netloc) == urllib.parse.urlsplit(base)[:2]


class SameSiteOnly(urllib.request.HTTPRedirectHandler):
    def __init__(self, base):
        self.base = base

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        if not host_allowed(newurl, self.base):
            raise Refused("redirected to %s: only huggingface.co and hf.co are allowed" % newurl)
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def download(model, dest, base):
    """Reads `<base><id>.stl` into dest + '.part' (never more bytes than the list says) and renames it when it matches."""
    url = "%s%d.stl" % (base, model["id"])
    if not host_allowed(url, base):
        raise Refused("%s: only huggingface.co is allowed" % url)
    opener = urllib.request.build_opener(SameSiteOnly(base))
    part, got, digest = dest + ".part", 0, hashlib.sha256()
    try:
        with opener.open(urllib.request.Request(url, headers={"User-Agent": USER_AGENT}), timeout=120) as response, open(part, "wb") as f:
            for block in iter(lambda: response.read(1 << 16), b""):
                got += len(block)
                if got > model["bytes"]:
                    raise Refused("%d: more than the %d bytes of the list, refused" % (model["id"], model["bytes"]))
                digest.update(block)
                f.write(block)
        if got != model["bytes"] or digest.hexdigest() != model["sha256"]:
            raise Refused("%d: %d bytes, sha256 %s: not the file of the list (%d bytes), refused" % (model["id"], got, digest.hexdigest()[:12], model["bytes"]))
        os.replace(part, dest)
    finally:
        if os.path.exists(part):
            os.remove(part)


def fetch(models, folder, max_bytes, base=BASE_URL, say=print):
    """Makes the folder hold every model of the list. Returns the number of models downloaded."""
    os.makedirs(folder, exist_ok=True)
    fetched = 0
    for m in models:
        dest = os.path.join(folder, "%d.stl" % m["id"])
        if os.path.exists(dest):
            if os.path.getsize(dest) != m["bytes"] or sha256_of(dest) != m["sha256"]:
                raise Refused("%s is not the file of the list (%d bytes, sha256 %s): delete it to fetch it again" % (dest, m["bytes"], m["sha256"][:12]))
            continue
        if folder_bytes(folder) + m["bytes"] > max_bytes:
            raise Refused("%s would hold more than %.0f MB with %d.stl: nothing more is downloaded" % (folder, max_bytes / 1e6, m["id"]))
        say("fetching %d.stl (%d bytes)" % (m["id"], m["bytes"]))
        download(m, dest, base)
        fetched += 1
    return fetched


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--dir", default=DEFAULT_DIR, help="the folder of the models (default %s)" % DEFAULT_DIR)
    ap.add_argument("--list", default=os.path.join(HERE, "corpus.json"), help="the corpus list (default scripts/corpus.json)")
    ap.add_argument("--max-mb", type=float, default=80.0, help="most MB the folder may hold (default 80)")
    ap.add_argument("--base-url", default=BASE_URL, help="the server, for tests (default Hugging Face)")
    a = ap.parse_args()
    try:
        models = load_list(a.list)
        if sum(m["bytes"] for m in models) > a.max_mb * 1e6:
            raise Refused("the list holds %.1f MB, over the %.0f MB limit" % (sum(m["bytes"] for m in models) / 1e6, a.max_mb))
        fetched = fetch(models, a.dir, a.max_mb * 1e6, a.base_url)
    except (Refused, urllib.error.URLError, OSError) as e:
        sys.exit("fetch_corpus: %s" % e)
    print("%d models in %s (%d downloaded now, %.1f MB in the folder)" % (len(models), a.dir, fetched, folder_bytes(a.dir) / 1e6))


if __name__ == "__main__":
    main()
