#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests for scripts/fetch_corpus.py without the network: a small HTTP server on 127.0.0.1 plays Hugging Face.
Run: python -m unittest scripts/test_fetch_corpus.py (3.6 or later)."""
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
import fetch_corpus as fc  # noqa: E402

FILES = {1: b"solid one\n" * 50, 2: b"solid two\n" * 80, 3: b"solid three\n" * 20}


class Handler(http.server.BaseHTTPRequestHandler):
    log = []  # the (path, user agent) of every request, shared by the tests
    override = {}  # id -> bytes to serve instead of FILES[id]; id -> ("redirect", url)

    def do_GET(self):
        name = self.path.rsplit("/", 1)[-1]
        Handler.log.append((name, self.headers.get("User-Agent")))
        i = int(name.split(".")[0])
        data = Handler.override.get(i, FILES.get(i))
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


def entry(i, data=None, **change):
    data = FILES[i] if data is None else data
    return dict({"id": i, "name": "model %d" % i, "author": "a", "license": "CC0", "kind": "mechanical", "set": "dev", "bytes": len(data), "triangles": 12,
                 "sha256": hashlib.sha256(data).hexdigest()}, **change)


class Fetch(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = http.server.HTTPServer(("127.0.0.1", 0), Handler)
        cls.base = "http://127.0.0.1:%d/raw/" % cls.server.server_address[1]
        threading.Thread(target=cls.server.serve_forever, daemon=True).start()

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()
        cls.server.server_close()

    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="fetch-test-")
        self.addCleanup(shutil.rmtree, self.dir, True)
        self.models = [entry(1), entry(2), entry(3)]
        Handler.log, Handler.override = [], {}

    def fetch(self, models=None, max_bytes=10 ** 6):
        return fc.fetch(models or self.models, self.dir, max_bytes, self.base, say=lambda text: None)

    def names(self):
        return sorted(os.listdir(self.dir))

    def test_fetches_the_missing_ones_once_with_a_generic_user_agent(self):
        self.assertEqual(self.fetch(), 3)
        self.assertEqual(self.names(), ["1.stl", "2.stl", "3.stl"])
        self.assertEqual({agent for _, agent in Handler.log}, {"solidify-corpus-fetch"})
        os.remove(os.path.join(self.dir, "2.stl"))
        Handler.log = []
        self.assertEqual(self.fetch(), 1)  # the two that are there with the right hash are not downloaded again
        self.assertEqual([n for n, _ in Handler.log], ["2.stl"])

    def test_a_download_with_another_hash_is_refused_and_leaves_nothing(self):
        Handler.override[2] = b"x" * len(FILES[2])  # the right size, another content
        with self.assertRaisesRegex(fc.Refused, "not the file of the list"):
            self.fetch()
        self.assertEqual(self.names(), ["1.stl"])  # no `.part` and no model 2

    def test_a_download_longer_than_the_list_says_is_cut_and_refused(self):
        Handler.override[1] = FILES[1] + b"more"
        with self.assertRaisesRegex(fc.Refused, "more than the"):
            self.fetch()
        self.assertEqual(self.names(), [])

    def test_a_file_that_differs_is_refused_and_kept(self):
        with open(os.path.join(self.dir, "1.stl"), "wb") as f:
            f.write(b"mine")
        with self.assertRaisesRegex(fc.Refused, "delete it to fetch it again"):
            self.fetch()
        with open(os.path.join(self.dir, "1.stl"), "rb") as f:
            self.assertEqual(f.read(), b"mine")
        self.assertEqual(Handler.log, [])

    def test_the_byte_limit_stops_before_the_download(self):
        size = len(FILES[1]) + len(FILES[2])
        with self.assertRaisesRegex(fc.Refused, "nothing more is downloaded"):
            self.fetch(max_bytes=size)  # models 1 and 2 fit, 3 does not
        self.assertEqual(self.names(), ["1.stl", "2.stl"])
        self.assertEqual([n for n, _ in Handler.log], ["1.stl", "2.stl"])

    def test_a_full_folder_takes_nothing(self):
        with open(os.path.join(self.dir, "other.bin"), "wb") as f:
            f.write(b"0" * 1000)
        with self.assertRaisesRegex(fc.Refused, "nothing more is downloaded"):
            self.fetch(max_bytes=1000 + len(FILES[1]) - 1)
        self.assertEqual(Handler.log, [])

    def test_a_redirect_to_another_site_is_refused(self):
        Handler.override[1] = ("redirect", "http://localhost:%d/raw/1.stl" % self.server.server_address[1])  # same server, other host name
        with self.assertRaisesRegex(fc.Refused, "only huggingface.co and hf.co"):
            self.fetch()
        self.assertEqual(self.names(), [])

    def test_hosts(self):
        ok = ["https://huggingface.co/datasets/x", "https://us.aws.cdn.hf.co/xet/abc?x=1", "https://cdn-lfs.huggingface.co/a"]
        bad = ["http://huggingface.co/x", "https://evilhuggingface.co/x", "https://huggingface.co.evil.com/x", "https://example.com/x",
               "https://hf.co.example.org/x", "ftp://huggingface.co/x"]
        for url in ok:
            self.assertTrue(fc.host_allowed(url, fc.BASE_URL), url)
        for url in bad:
            self.assertFalse(fc.host_allowed(url, fc.BASE_URL), url)
        self.assertFalse(fc.host_allowed("http://127.0.0.1:1/x", fc.BASE_URL))  # a test server only when it is asked for
        self.assertTrue(fc.host_allowed("http://127.0.0.1:1/x", "http://127.0.0.1:1/raw/"))

    def write_list(self, models, **change):
        path = os.path.join(self.dir, "list.json")
        with open(path, "w") as f:
            json.dump(dict({"format": "solidify-corpus", "version": 1, "models": models}, **change), f)
        return path

    def test_the_list_is_checked(self):
        self.assertEqual(len(fc.load_list(self.write_list(self.models))), 3)
        for models, change, words in [(self.models, {"format": "other"}, "not a corpus list"),
                                      ([entry(1, sha256="abc")], {}, "no SHA-256"),
                                      ([entry(1), entry(1)], {}, "bad or repeated id"),
                                      ([entry(1, bytes=0)], {}, "bad or repeated id"),
                                      ([entry(1, set="all")], {}, "not dev or test"),
                                      ([{"id": 1}], {}, "has no name")]:
            with self.assertRaisesRegex(fc.Refused, words):
                fc.load_list(self.write_list(models, **change))

    def run_cli(self, *args):
        p = subprocess.run([sys.executable, os.path.join(HERE, "fetch_corpus.py")] + list(args), stdout=subprocess.PIPE,
                           stderr=subprocess.STDOUT, universal_newlines=True)
        return p.returncode, p.stdout

    def test_cli_fetches_and_refuses_a_list_over_the_limit(self):
        listing, folder = self.write_list(self.models), os.path.join(self.dir, "models")
        code, out = self.run_cli("--list", listing, "--dir", folder, "--base-url", self.base)
        self.assertEqual(code, 0, out)
        self.assertIn("3 models", out)
        self.assertEqual(sorted(os.listdir(folder)), ["1.stl", "2.stl", "3.stl"])
        code, out = self.run_cli("--list", listing, "--dir", folder, "--max-mb", "0.0001", "--base-url", self.base)
        self.assertEqual(code, 1)
        self.assertIn("over the", out)

    def test_cli_stops_on_a_network_error(self):
        listing = self.write_list([entry(1), entry(9, b"nothing")])  # the server has no model 9
        code, out = self.run_cli("--list", listing, "--dir", os.path.join(self.dir, "m"), "--base-url", self.base)
        self.assertEqual(code, 1)
        self.assertIn("fetch_corpus:", out)

    def test_the_list_of_the_repository(self):
        models = fc.load_list(os.path.join(HERE, "corpus.json"))
        self.assertGreaterEqual(sum(m["set"] == "test" for m in models), 30)  # a test model that moves to dev is replaced by a new one
        self.assertLessEqual(sum(m["bytes"] for m in models), 80 * 10 ** 6)
        self.assertTrue(all(1000 <= m["triangles"] <= 60000 for m in models))
        self.assertEqual(len({m["id"] for m in models}), len(models))
        self.assertEqual(len({m["thing"] for m in models}), len(models))  # one model per source object
        kinds = {}
        for m in models:
            kinds.setdefault(m["kind"], []).append(m["set"])
        self.assertEqual(set(kinds), {"mechanical", "organic", "prismatic", "thin", "defective"})
        for halves in kinds.values():
            self.assertGreaterEqual(min(halves.count("dev"), halves.count("test")), 3)  # every half has at least three of every kind


if __name__ == "__main__":
    unittest.main()
