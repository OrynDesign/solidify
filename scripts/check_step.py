#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Runs the checks of one STEP file from a process that has read the file once.

`check_golden.py` runs four scripts on every STEP file (`verify_step.py`, `check_fidelity.py`, `check_exactness.py` and
`probe_edit.py --clean`), and each of them began by reading the file into a shape: the transfer of its entities, a third to a half
of what a check of a big file costs (17 of the 28 seconds of `verify_step.py` on a part of 20,000 faces, 87 of 130 on one of 100,000).
This process reads the file ONCE and then, for each request, forks a child that runs the script as if it were started alone: with
its arguments, its standard output in a file, its own time limit (the child and whatever it forks are killed when it is over) and the
shape as it was read, which the child cannot change in the copy of the parent. What a check measures is what it would measure on
its own, bit for bit (the same code reads the file, the same bytes come out), and the crash or the timeout of one check ends one child.

The protocol: one line of JSON on the standard input for each check, `{"script": "check_fidelity", "argv": [...], "timeout":
seconds, "out": the file for the standard output of the check}`, and one line of JSON back, `{"code": the exit code of the script,
or null when it ran out of time}`. The process ends with its standard input; when it cannot read the file it ends at once.

    venv/bin/python scripts/check_step.py model.step        (`check_golden.py` starts it and talks to it)
"""
import importlib
import json
import os
import signal
import sys
import time

import verify_step as vs

SCRIPTS = ("verify_step", "check_fidelity", "check_exactness", "probe_edit")


def run(job, read_seconds=0.0):
    """The exit code of `job["script"]` run with `job["argv"]` in a child of its own, or None when it has not ended in `job["timeout"]`
    seconds less `read_seconds`, which the reading of the file took: a script alone has its time limit with that reading in it."""
    pid = os.fork()
    if pid == 0:  # the child: the script as it is when it is started alone
        code = 1
        try:
            os.setpgid(0, 0)  # a group of its own, so that the time limit takes what it forks (the chamfers of the probe) with it
            os.dup2(os.open(job["out"], os.O_WRONLY | os.O_CREAT | os.O_TRUNC), 1)
            os.dup2(os.open(os.devnull, os.O_WRONLY), 2)
            module = importlib.import_module(job["script"])
            sys.argv = [module.__file__] + job["argv"]
            try:
                module.main()
                code = 0
            except SystemExit as e:  # what `sys.exit` says: nothing, a code or a text (which a script started alone prints and exits with 1)
                code = 0 if e.code is None else e.code if isinstance(e.code, int) else 1
            sys.stdout.flush()
        finally:
            os._exit(code)
    try:
        os.setpgid(pid, pid)  # the group is there from now on, whichever of us two is first: the limit may be over already
    except OSError:
        pass
    deadline = time.time() + job["timeout"] - read_seconds
    while True:
        done, status = os.waitpid(pid, os.WNOHANG)
        if done:
            return os.WEXITSTATUS(status) if os.WIFEXITED(status) else -os.WTERMSIG(status)
        if time.time() > deadline:
            try:
                os.killpg(pid, signal.SIGKILL)
            except ProcessLookupError:  # it has just ended
                pass
            os.waitpid(pid, 0)
            return None
        time.sleep(0.02)


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    step = sys.argv[1]
    answers = os.fdopen(os.dup(1), "w")  # the answers have this to themselves: the kernel prints on the standard output when it reads a damaged file
    os.dup2(os.open(os.devnull, os.O_WRONLY), 1)
    began = time.time()
    shape = vs.read_shape(step)
    if shape is None:
        sys.exit("FAIL: OpenCASCADE cannot read %s" % step)
    vs.PREREAD[step] = shape
    read_seconds = time.time() - began
    for script in SCRIPTS:  # imported now, once, so that no child has to
        try:
            importlib.import_module(script)
        except Exception:  # an ImportError, or the SyntaxError of a Python that is too old
            pass  # a child that needs it fails as the script would alone
    for line in sys.stdin:
        answers.write(json.dumps({"code": run(json.loads(line), read_seconds)}) + "\n")
        answers.flush()


if __name__ == "__main__":
    main()
