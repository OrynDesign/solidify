#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests for scripts/fetch_models.py without the network: a small HTTP server on 127.0.0.1 plays raw.githubusercontent.com and a
throwaway git repository plays a clone. Run: python -m unittest scripts/test_fetch_models.py (3.6 or later)."""
import hashlib
import http.server
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import fetch_models as ft  # noqa: E402

COMMIT = "a" * 40
FILES = {"one": b"ISO-10303-21;\n" * 50, "two": b"ISO-10303-21;\n" * 80, "three": b"ISO-10303-21;\n" * 20, "one_repo": b"\0" * 84 + b"\1" * 50}


class Handler(http.server.BaseHTTPRequestHandler):
    log = []  # the (path, user agent) of every request, shared by the tests
    override = {}  # id -> bytes to serve instead of FILES[id]; id -> ("redirect", url)

    def do_GET(self):
        Handler.log.append((self.path, self.headers.get("User-Agent")))
        name = self.path.rsplit("/", 1)[-1].split(".")[0].replace("%20", " ")
        data = Handler.override.get(name, FILES.get(name))
        if isinstance(data, tuple):
            self.send_response(302)
            self.send_header("Location", data[1])
            self.end_headers()
        elif data is None:
            self.send_error(404)
        else:
            self.send_response(200)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    def log_message(self, *args):
        pass


def entry(name, data=None, **change):
    data = FILES[name] if data is None else data
    return dict({"id": name, "repo": "org/repo", "commit": COMMIT, "path": "CAD/%s.step" % name, "sha256": hashlib.sha256(data).hexdigest(),
                 "bytes": len(data), "license": "GPL-3.0", "cad": "test"}, **change)


class Fetch(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = http.server.HTTPServer(("127.0.0.1", 0), Handler)
        cls.base = "http://127.0.0.1:%d/" % cls.server.server_address[1]
        threading.Thread(target=cls.server.serve_forever, daemon=True).start()

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()
        cls.server.server_close()

    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="truth-test-")
        self.addCleanup(shutil.rmtree, self.root, True)
        self.dir = os.path.join(self.root, "files")
        self.parts = [entry("one"), entry("two"), entry("three")]
        Handler.log, Handler.override = [], {}

    def fetch(self, parts=None, max_bytes=10 ** 6, **kw):
        return ft.fetch(parts or self.parts, self.dir, self.root, max_bytes, self.base, say=lambda text: None, **kw)

    def names(self):
        return sorted(os.listdir(self.dir))

    def test_fetches_the_missing_ones_once_at_the_commit_with_a_generic_user_agent(self):
        self.assertEqual(self.fetch(), 3)
        self.assertEqual(self.names(), ["one.step", "three.step", "two.step"])
        self.assertEqual({agent for _, agent in Handler.log}, {"solidify-fetch-models"})
        self.assertEqual(Handler.log[0][0], "/org/repo/%s/CAD/one.step" % COMMIT)
        os.remove(os.path.join(self.dir, "two.step"))
        Handler.log = []
        self.assertEqual(self.fetch(), 1)  # the two that are there with the right hash are not fetched again
        self.assertEqual([p for p, _ in Handler.log], ["/org/repo/%s/CAD/two.step" % COMMIT])

    def test_the_stl_of_the_repository_comes_with_its_part(self):
        stl = {"path": "STLs/one_repo.stl", "sha256": hashlib.sha256(FILES["one_repo"]).hexdigest(), "bytes": len(FILES["one_repo"])}
        parts = [entry("one", stl=stl), entry("two")]
        self.assertEqual(self.fetch(parts), 3)
        self.assertEqual(self.names(), ["one.step", "one.stl", "two.step"])  # the mesh is next to its part, as the database pairs them
        self.assertEqual([p for p, _ in Handler.log][1], "/org/repo/%s/STLs/one_repo.stl" % COMMIT)
        Handler.override["one_repo"] = b"x" * len(FILES["one_repo"])
        os.remove(os.path.join(self.dir, "one.stl"))
        with self.assertRaisesRegex(ft.Refused, "one.stl: .* not the file of the manifest"):
            self.fetch(parts)

    def test_a_path_with_a_space_is_quoted(self):
        FILES["a b"] = b"x" * 30
        self.addCleanup(FILES.pop, "a b")
        self.fetch([entry("ab", FILES["a b"], path="CAD/a b.step")])
        self.assertEqual(Handler.log[0][0], "/org/repo/%s/CAD/a%%20b.step" % COMMIT)

    def test_a_download_with_another_hash_is_refused_and_leaves_nothing(self):
        Handler.override["two"] = b"x" * len(FILES["two"])  # the right size, another content
        with self.assertRaisesRegex(ft.Refused, "not the file of the manifest"):
            self.fetch()
        self.assertEqual(self.names(), ["one.step"])  # no `.part` and no part two

    def test_a_download_longer_than_the_list_says_is_cut_and_refused(self):
        Handler.override["one"] = FILES["one"] + b"more"
        with self.assertRaisesRegex(ft.Refused, "more than the"):
            self.fetch()
        self.assertEqual(self.names(), [])

    def test_a_file_that_differs_is_refused_and_kept(self):
        os.makedirs(self.dir)
        with open(os.path.join(self.dir, "one.step"), "wb") as f:
            f.write(b"mine")
        with self.assertRaisesRegex(ft.Refused, "delete it to fetch it again"):
            self.fetch()
        with open(os.path.join(self.dir, "one.step"), "rb") as f:
            self.assertEqual(f.read(), b"mine")
        self.assertEqual(Handler.log, [])

    def test_the_limit_counts_the_whole_root_and_stops_before_fetching(self):
        size = len(FILES["one"]) + len(FILES["two"])
        with self.assertRaisesRegex(ft.Refused, "nothing more is fetched"):
            self.fetch(max_bytes=size)  # one and two fit, three does not
        self.assertEqual(self.names(), ["one.step", "two.step"])
        os.makedirs(os.path.join(self.root, "clone", ".git"))  # a clone beside the folder counts too
        with open(os.path.join(self.root, "clone", ".git", "pack"), "wb") as f:
            f.write(b"0" * 1000)
        Handler.log = []
        with self.assertRaisesRegex(ft.Refused, "nothing more is fetched"):
            self.fetch(max_bytes=size + 999 + len(FILES["three"]))
        self.assertEqual(Handler.log, [])

    def test_a_redirect_to_another_site_is_refused(self):
        Handler.override["one"] = ("redirect", "http://localhost:%d/org/repo/one.step" % self.server.server_address[1])  # same server, other host name
        with self.assertRaisesRegex(ft.Refused, "only raw.githubusercontent.com"):
            self.fetch()
        self.assertEqual(self.names(), [])

    def test_hosts(self):
        self.assertTrue(ft.host_allowed("https://raw.githubusercontent.com/org/repo/c/p.step", ft.BASE_URL))
        for url in ["http://raw.githubusercontent.com/x", "https://github.com/org/repo/raw/c/p.step", "https://evilraw.githubusercontent.com/x",
                    "https://raw.githubusercontent.com.evil.com/x", "https://objects.githubusercontent.com/x", "ftp://raw.githubusercontent.com/x"]:
            self.assertFalse(ft.host_allowed(url, ft.BASE_URL), url)
        self.assertFalse(ft.host_allowed("http://127.0.0.1:1/x", ft.BASE_URL))  # a test server only when it is asked for
        self.assertTrue(ft.host_allowed("http://127.0.0.1:1/x", "http://127.0.0.1:1/"))

    def write_list(self, parts, **change):
        path = os.path.join(self.root, "list.json")
        with open(path, "w") as f:
            json.dump(dict({"format": "solidify-truth", "version": 1, "parts": parts}, **change), f)
        return path

    def test_the_list_is_checked(self):
        self.assertEqual(len(ft.load_list(self.write_list(self.parts))), 3)
        for parts, change, words in [(self.parts, {"format": "other"}, "not a manifest"),
                                     ([entry("one", sha256="abc")], {}, "no full commit"),
                                     ([entry("one", commit="abc")], {}, "no full commit"),
                                     ([entry("one"), entry("one")], {}, "bad or repeated id"),
                                     ([entry("one", id="a/../b")], {}, "bad or repeated id"),
                                     ([entry("one", id="/b")], {}, "bad or repeated id"),
                                     ([entry("one", bytes=0)], {}, "bad size"),
                                     ([entry("one", repo="org")], {}, "bad size or repository"),
                                     ([entry("one", path="../x.step")], {}, "outside its repository or not to a STEP"),
                                     ([entry("one", stl={"path": "a.stl", "sha256": "ab", "bytes": 5})], {}, "bad `stl`"),
                                     ([entry("one", stl={"path": "a.step", "sha256": "0" * 64, "bytes": 5})], {}, "bad `stl`"),
                                     ([entry("one", path="CAD/one.txt")], {}, "not to a STEP or mesh"),
                                     ([entry("one", stl={"path": "../a.stl", "sha256": "0" * 64, "bytes": 5})], {}, "bad `stl`"),
                                     ([{"id": "x"}], {}, "has no repo")]:
            with self.assertRaisesRegex(ft.Refused, words):
                ft.load_list(self.write_list(parts, **change))

    def git(self, *args):
        subprocess.run(["git"] + list(args), cwd=self.clones_repo, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                       env=dict(os.environ, GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@t", GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@t"))

    @unittest.skipUnless(shutil.which("git"), "needs git")
    def test_a_clone_gives_its_files_and_the_network_is_not_used(self):
        self.clones = os.path.join(self.root, "clones")
        self.clones_repo = os.path.join(self.clones, "repo")
        os.makedirs(os.path.join(self.clones_repo, "CAD"))
        self.git("init", "-q")
        for name in ("one", "two"):  # three is not in the clone
            with open(os.path.join(self.clones_repo, "CAD", name + ".step"), "wb") as f:
                f.write(FILES[name])
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "x")
        commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=self.clones_repo).decode().strip()
        parts = [entry(n, commit=commit) for n in ("one", "two", "three")]
        self.assertEqual(self.fetch(parts, clones=self.clones), 3)
        self.assertEqual([p for p, _ in Handler.log], ["/org/repo/%s/CAD/three.step" % commit])  # only the one the clone lacks
        os.remove(os.path.join(self.dir, "three.step"))
        with self.assertRaisesRegex(ft.Refused, "--offline forbids"):
            self.fetch(parts, clones=self.clones, offline=True)
        parts[0] = entry("one", FILES["two"], commit=commit, path="CAD/one.step")  # the clone's file is not the one of the list
        os.remove(os.path.join(self.dir, "one.step"))
        with self.assertRaisesRegex(ft.Refused, "not the file of the manifest"):
            self.fetch(parts, clones=self.clones)

    def run_cli(self, *args):
        p = subprocess.run([sys.executable, os.path.join(HERE, "fetch_models.py")] + list(args), stdout=subprocess.PIPE,
                           stderr=subprocess.STDOUT, universal_newlines=True)
        return p.returncode, p.stdout

    def test_cli_fetches_and_refuses_a_list_over_the_limit(self):
        listing, folder = self.write_list(self.parts), os.path.join(self.root, "out")
        code, out = self.run_cli("--manifest", listing, "--dir", folder, "--base-url", self.base)
        self.assertEqual(code, 0, out)
        self.assertIn("3 parts", out)
        self.assertEqual(sorted(os.listdir(folder)), ["one.step", "three.step", "two.step"])
        code, out = self.run_cli("--manifest", listing, "--dir", folder, "--max-gb", "0.0000001", "--base-url", self.base)
        self.assertEqual(code, 1)
        self.assertIn("over the", out)
        code, out = self.run_cli("--manifest", listing, "--dir", folder, "--only", "nine", "--base-url", self.base)
        self.assertEqual(code, 1)
        self.assertIn("not in the manifest", out)

    def test_cli_has_no_built_in_folder(self):
        code, out = self.run_cli("--manifest", self.write_list(self.parts), "--base-url", self.base)
        self.assertEqual(code, 2)
        self.assertIn("required: --dir", out)
        with open(os.path.join(HERE, "fetch_models.py")) as f:
            self.assertNotIn("/tmp/", f.read())  # no path of a machine in the script

    def test_cli_stops_on_a_network_error(self):
        listing = self.write_list([entry("one"), entry("nine", b"nothing")])  # the server has no part nine
        code, out = self.run_cli("--manifest", listing, "--dir", os.path.join(self.root, "m"), "--base-url", self.base)
        self.assertEqual(code, 1)
        self.assertIn("fetch_models:", out)

    def test_an_id_with_folders_is_a_folder_of_the_database_and_the_extension_is_the_one_of_the_path(self):
        FILES["a b"] = b"x" * 30
        self.addCleanup(FILES.pop, "a b")
        parts = [entry("one", id="group/one", path="CAD/one.STEP"), entry("three", id="three", path="CAD/three.stp"),
                 entry("a b", id="x/y/mesh", path="m/a b.3mf")]
        self.assertEqual(self.fetch(parts), 3)
        found = sorted(os.path.relpath(os.path.join(d, n), self.dir) for d, _, ns in os.walk(self.dir) for n in ns)
        self.assertEqual(found, ["group/one.step", "three.stp", "x/y/mesh.3mf"])
        import models_db
        self.assertEqual([(e.id, e.kind) for e in models_db.discover(self.dir)], [("group/one", "cad"), ("three", "cad"), ("x/y/mesh", "mesh")])


if __name__ == "__main__":
    unittest.main()
