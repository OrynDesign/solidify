#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests for scripts/models_db.py on folders of empty files written by the test (the discovery reads the extension, not the file).
Run: python3 scripts/test_models_db.py (3.6 or later)."""
import contextlib
import hashlib
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import models_db as md  # noqa: E402

CLEAN_ENV = {"SOLIDIFY_MODELS": "", "SOLIDIFY_MODELS_CACHE": ""}


class Base(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, str(self.tmp), True)
        self.root = self.tmp / "db"
        patcher = mock.patch.dict(os.environ, CLEAN_ENV)
        patcher.start()
        self.addCleanup(patcher.stop)

    def touch(self, *names, **kw):
        for name in names:
            p = self.root / name
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_bytes(kw.get("data", b""))

    def models_json(self, models):
        (self.root / "models.json").write_text(json.dumps({"format": "solidify-models", "version": 1, "models": models}))

    def run_main(self, *argv):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            try:
                code = md.main(list(argv))
            except SystemExit as e:
                code = e.code
        return code, out.getvalue(), err.getvalue()


class Discover(Base):
    def test_extensions_and_ids(self):
        self.touch("a.step", "b/c.STP", "b/c.STL", "d.3mf", "e/f/g.obj", "h.ply", "note.txt", "x.stl.bak", ".hid/z.stl", "._r.stl",
                   ".git/y.step")
        got = [(e.id, e.kind) for e in md.discover(self.root)]
        self.assertEqual(got, [("a", "cad"), ("b/c", "cad"), ("b/c", "mesh"), ("d", "mesh"), ("e/f/g", "mesh"), ("h", "mesh")])

    def test_pair_defaults_and_inheritance(self):
        self.touch("p/a.step", "p/a.stl", "p/a.3mf", "lone.stl")
        by = {(e.id, e.kind): e for e in md.discover(self.root)}
        self.assertEqual(by["p/a", "cad"].mesh, self.root / "p/a.stl")  # .stl before .3mf when both are there
        self.assertIsNone(by["p/a", "mesh"].mesh)
        self.assertEqual((by["lone", "mesh"].unit, by["lone", "mesh"].set, by["lone", "mesh"].sha256), ("mm", "dev", None))

    def test_a_mesh_tagged_of_a_part_is_a_mesh_of_the_part(self):
        self.touch("a.step", "a.coarse.stl", "a.medium.stl", "a.fine.stl", "b.step", "b.stl", "b.fine.stl", "c.step", "c.x.stl", "c.y.stl", "d.step", "d.fine.stl", "d.own.stl")
        self.models_json([{"file": "a.coarse.stl", "tags": ["of:a", "coarse"], "set": "test"}, {"file": "a.fine.stl", "tags": ["of:a", "fine"]},
                          {"file": "a.medium.stl", "tags": ["of:a", "medium"]}, {"file": "b.fine.stl", "tags": ["of:b", "fine"]},
                          {"file": "c.y.stl", "tags": ["of:c"]}, {"file": "c.x.stl", "tags": ["of:c"]},
                          {"file": "d.fine.stl", "tags": ["of:d"]}, {"file": "d.step", "mesh": "d.own.stl"}])
        by = {(e.id, e.kind): e for e in md.discover(self.root)}
        self.assertEqual(by["a", "cad"].mesh, self.root / "a.medium.stl")  # the one tagged medium
        self.assertEqual(by["b", "cad"].mesh, self.root / "b.stl")  # the mesh of its own name comes first
        self.assertEqual(by["c", "cad"].mesh, self.root / "c.x.stl")  # none medium: the first by identifier
        self.assertEqual(by["d", "cad"].mesh, self.root / "d.own.stl")  # the mesh named in models.json comes first of all
        self.assertEqual(by["a.coarse", "mesh"].set, "test")  # a mesh of the part keeps its own half
        code, out, _ = self.run_main("--models", str(self.root), "check")
        self.assertIn("4 CAD parts, 9 meshes, 4 CAD parts with a mesh", out)
        self.assertNotIn("NOTE", out)

    def test_links_are_followed_and_loops_stop(self):
        self.touch("real/a.step")
        outside = self.tmp / "outside"
        outside.mkdir()
        (outside / "o.stl").write_bytes(b"")
        try:
            os.symlink(str(outside), str(self.root / "linked"))
            os.symlink(str(self.root / "real" / "a.step"), str(self.root / "alias.step"))
            os.symlink(str(self.root), str(self.root / "real" / "loop"))
        except (OSError, NotImplementedError):
            self.skipTest("no symbolic links here")
        ids = sorted(e.id for e in md.discover(self.root))
        self.assertEqual(ids, ["alias", "linked/o", "real/a"])

    def test_models_json_adds_and_corrects(self):
        self.touch("a.step", "a.stl", "b.step", "odd.dat", "m/x.stl")
        self.models_json([
            {"file": "a.step", "unit": "in", "set": "test", "tags": ["fillet", 3]},
            {"id": "weird", "file": "odd.dat", "kind": "mesh", "unit": "cm"},
            {"file": "m/x.stl", "set": "test"},
            {"file": "b.step", "mesh": "a.stl"},
        ])
        by = {(e.id, e.kind): e for e in md.discover(self.root)}
        a = by["a", "cad"]
        self.assertEqual((a.unit, a.set, a.tags), ("in", "test", ("fillet", "3")))
        self.assertEqual(by["a", "mesh"].set, "test")  # the mesh of a part follows the part
        self.assertEqual(by["a", "mesh"].unit, "in")
        self.assertEqual((by["weird", "mesh"].path, by["weird", "mesh"].unit), (self.root / "odd.dat", "cm"))
        self.assertEqual(by["b", "cad"].mesh, self.root / "a.stl")
        self.assertEqual(by["m/x", "mesh"].set, "test")

    def test_models_json_rejects_what_is_wrong(self):
        self.touch("a.step")
        for bad in ([{"file": "../a.step"}], [{"file": "/etc/hosts", "kind": "cad"}], [{"file": "a.step", "unit": "ft"}],
                    [{"file": "a.step", "set": "x"}], [{"file": "a.dat"}], [{"file": "a.step", "mesh": "../b.stl"}], ["a.step"]):
            self.models_json(bad)
            with self.assertRaises(md.ModelsError, msg=bad):
                md.discover(self.root)
        (self.root / "models.json").write_text('{"format": "other", "version": 1, "models": []}')
        with self.assertRaises(md.ModelsError):
            md.discover(self.root)
        (self.root / "models.json").write_text("{")
        with self.assertRaises(md.ModelsError):
            md.discover(self.root)


class Select(Base):
    def test_select(self):
        self.touch("a.step", "dir/b.step", "dir/b.stl", "c.stl")
        self.models_json([{"file": "c.stl", "set": "test"}])
        es = md.discover(self.root)
        ids = lambda xs: [(e.id, e.kind) for e in xs]
        self.assertEqual(len(md.select(es)), 4)
        self.assertEqual(ids(md.select(es, "b")), [("dir/b", "cad"), ("dir/b", "mesh")])
        self.assertEqual(ids(md.select(es, ["dir/*"], kind="mesh")), [("dir/b", "mesh")])
        self.assertEqual(ids(md.select(es, ["a", "c"])), [("a", "cad"), ("c", "mesh")])
        self.assertEqual(ids(md.select(es, set_="test")), [("c", "mesh")])
        self.assertEqual(md.select(es, "nope"), [])


class Resolve(Base):
    def test_no_database(self):
        self.assertIsNone(md.resolve())
        code, out, err = self.run_main("list")
        self.assertEqual(code, 2)
        self.assertIn("No models database: give --models FOLDER_OR_GIT_URL or set SOLIDIFY_MODELS (see doc/models.md)", err)
        with self.assertRaises(SystemExit) as cm, contextlib.redirect_stderr(io.StringIO()):
            md.require()
        self.assertEqual(cm.exception.code, 2)

    def test_folder_argument_environment_and_missing_folder(self):
        self.touch("a.step")
        self.assertEqual(md.resolve(str(self.root)), self.root)
        with mock.patch.dict(os.environ, {"SOLIDIFY_MODELS": str(self.root)}):
            self.assertEqual(md.resolve(), self.root)
            self.assertEqual(md.require(), self.root)
            self.assertEqual(self.run_main("list")[1].split("\t")[:2], ["a", "cad"])
            other = self.tmp / "other"
            other.mkdir()
            self.assertEqual(md.resolve(str(other)), other)  # the argument wins over the variable
        with self.assertRaises(md.ModelsError):
            md.resolve(str(self.tmp / "nothing"))
        code, out, err = self.run_main("--models", str(self.tmp / "nothing"), "list")
        self.assertEqual(code, 2)
        self.assertIn("models folder not found", err)

    def test_git_url_clone_and_refresh(self):
        repo = self.tmp / "remote"
        repo.mkdir()
        git = ("git", "-c", "user.name=t", "-c", "user.email=t@example.org", "-C", str(repo))
        try:
            subprocess.check_call(git + ("init", "-q"))
            (repo / "a.step").write_bytes(b"")
            subprocess.check_call(git + ("add", "."))
            subprocess.check_call(git + ("commit", "-q", "-m", "one"))
        except (OSError, subprocess.CalledProcessError):
            self.skipTest("no git here")
        url = repo.as_uri()
        cache = self.tmp / "cache"
        with mock.patch.dict(os.environ, {"SOLIDIFY_MODELS_CACHE": str(cache)}):
            root = md.resolve(url)
            self.assertEqual(root.parent, cache)
            self.assertEqual([e.id for e in md.discover(root)], ["a"])
            self.assertEqual(md.resolve(url), root)
            (repo / "b.stl").write_bytes(b"")
            subprocess.check_call(git + ("add", "."))
            subprocess.check_call(git + ("commit", "-q", "-m", "two"))
            self.assertEqual([e.id for e in md.discover(md.resolve(url))], ["a"])  # no refresh: the clone is kept as it is
            self.assertEqual([e.id for e in md.discover(md.resolve(url, refresh=True))], ["a", "b"])
            self.assertEqual(md.require(url), root)
            self.assertEqual(self.run_main("list", "--models", url, "--refresh")[1].count("\n"), 2)  # the URL after the command, as before it
            self.assertEqual(self.run_main("--models", url, "check")[0], 0)
            with self.assertRaises(md.ModelsError):
                md.resolve((self.tmp / "none").as_uri())


class Commands(Base):
    def test_list(self):
        self.touch("a.step", "a.stl", "b.stl")
        self.models_json([{"file": "b.stl", "set": "test", "unit": "cm"}])
        code, out, _ = self.run_main("--models", str(self.root), "list")
        self.assertEqual(code, 0)
        self.assertEqual(out.splitlines(), ["a\tcad\tdev\tmm\ta.step\ta.stl", "a\tmesh\tdev\tmm\ta.stl\t-",
                                            "b\tmesh\ttest\tcm\tb.stl\t-"])
        self.assertEqual(self.run_main("--models", str(self.root), "list", "--kind", "cad", "--set", "dev")[1].count("\n"), 1)
        self.assertEqual(self.run_main("--models", str(self.root), "list", "--set", "test")[1].count("\n"), 1)

    def test_check_sha256_missing_and_pairs(self):
        self.touch("a.step", "a.stl", "b.step", data=b"abc")
        good = hashlib.sha256(b"abc").hexdigest()
        self.models_json([{"file": "a.step", "sha256": good.upper()}, {"file": "b.step", "sha256": "0" * 64},
                          {"file": "gone.stl", "kind": "mesh"}, {"file": "b.step", "sha256": "0" * 64, "mesh": "gone.3mf"}])
        code, out, _ = self.run_main("--models", str(self.root), "check")
        self.assertEqual(code, 1)
        self.assertIn("SHA256 b (cad)", out)
        self.assertNotIn("SHA256 a ", out)
        self.assertIn("MISSING file gone (mesh)", out)
        self.assertIn("MISSING mesh b (cad)", out)
        self.assertIn("2 CAD parts, 2 meshes, 2 CAD parts with a mesh, 3 problems", out)
        self.assertNotIn("NOTE", out)

    def test_check_clean(self):
        self.touch("a.step", "a.stl", data=b"abc")
        self.models_json([{"file": "a.step", "sha256": hashlib.sha256(b"abc").hexdigest()}])
        code, out, _ = self.run_main("--models", str(self.root), "check")
        self.assertEqual((code, out), (0, "1 CAD parts, 1 meshes, 1 CAD parts with a mesh, 0 problems\n"))

    def test_the_database_may_be_given_after_the_command_too(self):
        self.touch("a.step", "b.stl")
        other = self.tmp / "other"
        (other / "x").mkdir(parents=True)
        (other / "x" / "z.stl").write_bytes(b"")
        first = self.run_main("--models", str(self.root), "list")[1]
        self.assertEqual(self.run_main("list", "--models", str(self.root))[1], first)
        self.assertEqual(self.run_main("list", "--models", str(self.root), "--kind", "mesh")[1].split("\t")[0], "b")
        self.assertEqual(self.run_main("check", "--models", str(self.root))[0], 0)
        self.assertEqual(self.run_main("list", "--refresh", "--models", str(self.root))[1], first)
        self.assertEqual(self.run_main("--models", str(self.root), "list", "--models", str(other))[1].split("\t")[0], "x/z")  # the last one is taken
        with mock.patch.dict(os.environ, {"SOLIDIFY_MODELS": str(other)}):
            self.assertEqual(self.run_main("list")[1].split("\t")[0], "x/z")  # none given: the variable
            self.assertEqual(self.run_main("list", "--models", str(self.root))[1], first)
        code, _, err = self.run_main("list")
        self.assertEqual(code, 2)

    def test_command_line_start(self):
        self.touch("a.step")
        done = subprocess.run([sys.executable, os.path.join(HERE, "models_db.py"), "--models", str(self.root), "list"],
                              stdout=subprocess.PIPE, universal_newlines=True)
        self.assertEqual((done.returncode, done.stdout.split("\t")[0]), (0, "a"))
        done = subprocess.run([sys.executable, os.path.join(HERE, "models_db.py"), "list"], stderr=subprocess.PIPE,
                              universal_newlines=True, env={k: v for k, v in os.environ.items() if k != "SOLIDIFY_MODELS"})
        self.assertEqual(done.returncode, 2)
        self.assertIn("No models database", done.stderr)


if __name__ == "__main__":
    unittest.main()
