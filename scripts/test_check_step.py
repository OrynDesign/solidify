#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of check_step.py (the process that reads a STEP file once and runs the checks of it, each in a child) and of
`verify_step.read_shape` that it primes. With OpenCASCADE: a block with a hole and a boss and its mesh, each of the four checks
asked of the process gives the very same output as the script started alone, a check that runs out of time ends and the next one
runs, and a file that cannot be read ends the process at once.

    venv/bin/python -m unittest discover -s scripts -p test_check_step.py     (from the repository root)
"""
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import types
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check_fidelity as cf  # noqa: E402
import check_step  # noqa: E402
import verify_step as vs  # noqa: E402

if vs.HAVE_OCC and cf.HAVE_OCC:
    from test_check_fidelity import part, write_step, write_stl  # noqa: E402


class Preread(unittest.TestCase):
    def test_a_file_that_a_process_has_read_is_not_read_again(self):
        shape = object()
        vs.PREREAD["part.step"] = shape
        try:
            self.assertIs(vs.read_shape("part.step"), shape)  # no file of that name: nothing is read
        finally:
            del vs.PREREAD["part.step"]


@unittest.skipUnless(hasattr(os, "fork"), "needs fork")
class Children(unittest.TestCase):
    """What a check ends with, as `run` tells it: the exit code that the script alone would have, `None` after the time limit."""

    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="check-step-children-")
        self.addCleanup(shutil.rmtree, self.dir, True)

    def run_fake(self, main, timeout=30):
        """(what `run` returns, what the child wrote on its standard output) for a script whose `main` is the function."""
        module = types.ModuleType("fake_check")
        module.__file__, module.main = "fake_check.py", main
        sys.modules["fake_check"] = module
        self.addCleanup(sys.modules.pop, "fake_check", None)
        out = os.path.join(self.dir, "out")
        code = check_step.run({"script": "fake_check", "argv": ["x"], "timeout": timeout, "out": out})
        with open(out) as f:
            return code, f.read()

    def test_the_code_of_the_child_is_the_code_of_the_script_alone(self):
        def with_a_text():
            print("said")
            sys.exit("FAIL: nothing to read")  # a script alone prints the text on stderr and exits with 1

        self.assertEqual(self.run_fake(lambda: None), (0, ""))
        self.assertEqual(self.run_fake(lambda: sys.exit(3)), (3, ""))
        self.assertEqual(self.run_fake(lambda: sys.exit(None)), (0, ""))
        self.assertEqual(self.run_fake(with_a_text), (1, "said\n"))
        self.assertEqual(self.run_fake(lambda: 1 / 0), (1, ""))  # an exception: the 1 of a script that fails

    def test_a_child_that_crashes_is_the_signal_and_what_it_had_written_stays(self):
        def crash():
            print("before", flush=True)
            os.kill(os.getpid(), signal.SIGSEGV)

        self.assertEqual(self.run_fake(crash), (-signal.SIGSEGV, "before\n"))  # the negative signal, as a program started alone gives it

    def test_the_time_that_the_reading_of_the_file_took_is_taken_off_the_time_limit(self):
        started = time.time()
        out = os.path.join(self.dir, "late")
        job = {"script": "fake_check", "argv": [], "timeout": 5, "out": out}
        module = types.ModuleType("fake_check")
        module.__file__, module.main = "fake_check.py", lambda: time.sleep(2)
        sys.modules["fake_check"] = module
        self.addCleanup(sys.modules.pop, "fake_check", None)
        self.assertEqual(check_step.run(job, read_seconds=0.0), 0)  # two seconds of work in five
        self.assertIsNone(check_step.run(job, read_seconds=4.0))  # a reading of four, as if the script had read the file itself: one is left
        self.assertLess(time.time() - started, 8)

    def test_a_child_that_runs_out_of_time_is_none_and_what_it_started_goes_with_it(self):
        pids = os.path.join(self.dir, "pid")

        def hang():
            with open(pids, "w") as f:
                f.write(str(subprocess.Popen(["sleep", "60"]).pid))  # the probe forks the chamfers: they must not outlive it
            time.sleep(60)

        started = time.time()
        self.assertEqual(self.run_fake(hang, timeout=0.5)[0], None)
        self.assertLess(time.time() - started, 20)
        with open(pids) as f:
            pid = int(f.read())
        for _ in range(100):  # the kill is delivered, the zombie is the parent's to reap: it is not there for long
            try:
                os.kill(pid, 0)
            except ProcessLookupError:
                break
            time.sleep(0.05)
        else:
            self.fail("the child of the check is still running")


@unittest.skipUnless(vs.HAVE_OCC and cf.HAVE_OCC and hasattr(os, "fork"), "needs OpenCASCADE, numpy and fork")
class Server(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory(prefix="check-step-test-")
        cls.stl, cls.step = (os.path.join(cls.folder.name, "part." + e) for e in ("stl", "step"))
        write_stl(part(), cls.stl)
        write_step(part(), cls.step)

    @classmethod
    def tearDownClass(cls):
        cls.folder.cleanup()

    def start(self, step=None):
        return subprocess.Popen([sys.executable, os.path.join(HERE, "check_step.py"), step or self.step], stdin=subprocess.PIPE,
                                stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, universal_newlines=True)

    def ask(self, process, script, argv, name, timeout=120):
        out = os.path.join(self.folder.name, name + ".out")
        process.stdin.write(json.dumps({"script": script, "argv": argv, "timeout": timeout, "out": out}) + "\n")
        process.stdin.flush()
        code = json.loads(process.stdout.readline())["code"]
        if code is None:  # killed: it may not have opened its file yet
            return code, ""
        with open(out) as f:
            return code, f.read()

    def stop(self, process):
        process.stdin.close()
        self.assertEqual(process.wait(30), 0)  # it ends with its standard input
        process.stdout.close()

    def alone(self, script, argv):
        p = subprocess.run([sys.executable, os.path.join(HERE, script + ".py")] + argv, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                           universal_newlines=True)
        return p.returncode, p.stdout

    def test_each_check_gives_what_its_script_started_alone_gives(self):
        json_of = lambda name: os.path.join(self.folder.name, name)  # noqa: E731
        checks = (("verify_step", [self.stl, self.step, "--solids", "1", "--voids", "0"], None),
                  ("check_fidelity", [self.stl, self.step, "--json", None], "fidelity.json"),
                  ("check_exactness", [self.step, "--json", None], "exactness.json"),
                  ("probe_edit", [self.step, "--clean", "--json", None], "clean.json"))
        process = self.start()
        for script, argv, written in checks:
            results = []
            for tag in ("shared", "alone"):
                args = [json_of(tag + "-" + written) if x is None else x for x in argv]
                results.append((self.ask(process, script, args, tag + script) if tag == "shared" else self.alone(script, args), args))
            (shared, shared_args), (alone, alone_args) = results
            self.assertEqual(shared[0], alone[0], script)
            # the words are the same but for the name of the file that the numbers were written to
            self.assertEqual(shared[1].replace(shared_args[-1], "FILE"), alone[1].replace(alone_args[-1], "FILE"), script)
            if written:
                with open(shared_args[-1]) as f, open(alone_args[-1]) as g:
                    a, b = json.load(f), json.load(g)
                for data in (a, b):
                    data.pop("timing", None)  # seconds
                    data.pop("step", None), data.pop("mesh", None), data.pop("file", None)
                self.assertEqual(a, b, script)
        self.stop(process)

    def test_a_check_that_runs_out_of_time_ends_and_the_next_one_runs(self):
        process = self.start()
        started = time.time()
        code, _ = self.ask(process, "check_fidelity", [self.stl, self.step, "--json", os.path.join(self.folder.name, "late.json")], "late", timeout=0.01)
        self.assertIsNone(code)
        self.assertLess(time.time() - started, 30)
        code, out = self.ask(process, "verify_step", [self.stl, self.step], "next")
        self.assertEqual((code, out.splitlines()[-1]), (0, "PASS"))
        self.stop(process)

    def test_a_check_that_exits_with_a_text_or_a_code_ends_as_a_script_alone_does(self):
        process = self.start()
        for argv in ([self.stl, os.path.join(self.folder.name, "missing.step")], ["--no-such-option"]):  # sys.exit("FAIL: ..."), argparse's 2
            self.assertEqual(self.ask(process, "verify_step", argv, "bad")[0], self.alone("verify_step", argv)[0])
        self.stop(process)

    def test_a_file_that_cannot_be_read_ends_the_process_at_once(self):
        bad = os.path.join(self.folder.name, "bad.step")
        with open(bad, "w") as f:
            f.write("not a STEP file\n")
        process = self.start(bad)
        self.assertNotEqual(process.wait(60), 0)
        process.stdin.close()
        process.stdout.close()


if __name__ == "__main__":
    unittest.main()
