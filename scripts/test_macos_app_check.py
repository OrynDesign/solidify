#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of macos_app_check.py (standard library only; they run where there is a POSIX shell, `pgrep` and `pkill`).

    python3 scripts/test_macos_app_check.py

The tools of the Mac (`open`, `fs_usage`, `cat`, `screencapture`, `osascript`, `sudo`) are replaced by
stand-ins that behave as the real ones are believed to, and the program is a shell script that "reads" the
files it is given or told of. What this proves is the logic of the script (what it starts, waits for and
reports, and that it survives a tool that is missing); what the real tools do on a Mac is for the runner.
"""

import contextlib
import io
import json
import os
import shutil
import stat
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import macos_app_check as mac

STUBS = {
    "sudo": '[ "$1" = -n ] && shift\nexec "$@"\n',
    # fs_usage: shows the file that the program writes its "system calls" to; stopped by `pkill -x fs_usage`.
    "fs_usage": 'tail -n 0 -F "$FAKE_FS" &\ntrap \'kill $!; exit 0\' TERM INT\nwait\n',
    # cat: what fs_usage must show to prove that it works (a file opened); the stand-in writes that line itself.
    "cat": 'echo "00:00:00.000 open F=3 (R_____) $1 0.000010 cat.77" >> "$FAKE_FS"\n',
    # open [--env K=V] [--stdout F --stderr F] -a APP [files]: a running program is told of the files
    # (the spool file); a program that is not running is started with them, unless it was told not to
    # install its handler (the Apple event is then not taken).
    "open": """\
out=/dev/null; err=/dev/null
while [ $# -gt 0 ]; do
  case "$1" in
    --env) export "$2"; shift 2 ;;
    --stdout) out=$2; shift 2 ;;
    --stderr) err=$2; shift 2 ;;
    -a) app=$2; shift 2; break ;;
    *) shift ;;
  esac
done
if pgrep -x Solidify > /dev/null; then
  for f in "$@"; do echo "$f" >> "$FAKE_SPOOL"; done
  exit 0
fi
[ "${SOLIDIFY_NO_OPEN_EVENTS:-}" = 1 ] && set --
"$app/Contents/MacOS/Solidify" "$@" > "$out" 2> "$err" &
""",
    "screencapture": "printf '\\211PNG\\r\\n\\032\\nxx' > \"$2\"\n",
    "osascript": """\
case "$*" in
  *CGWindowList*) echo '[{"owner":"Solidify","title":"","layer":0,"onscreen":true,"bounds":{"X":0,"Y":0,"Width":9,"Height":9}}]' ;;
  *UniformType*) echo 'stl = public.standard-tesselated-geometry-format; 3mf = dyn.x' ;;
  *quit*) pkill -x Solidify ;;
esac
""",
    "xattr": "exit 0\n",
    "spctl": "echo 'assessments enabled'\n",
}
# The program: it "opens" what it is given on its command line, and what it is told of afterwards.
PROGRAM = """\
took() { echo "00:00:00.000 open F=5 (R_____) $1 0.000050 Solidify.1234" >> "$FAKE_FS"; }
for f in "$@"; do took "$f"; done
i=0
while [ $i -lt 300 ]; do
  if [ -s "$FAKE_SPOOL" ]; then while read f; do took "$f"; done < "$FAKE_SPOOL"; : > "$FAKE_SPOOL"; fi
  sleep 0.2; i=$((i + 1))
done
"""


def script(path, body):
    path.write_text("#!/bin/sh\n" + body, encoding="utf-8")
    path.chmod(path.stat().st_mode | stat.S_IXUSR)


@unittest.skipUnless(os.name == "posix" and shutil.which("pgrep") and shutil.which("pkill"), "needs a POSIX shell, pgrep and pkill")
class AppCheck(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.addCleanup(mac.close_everything)
        self.work = Path(self._tmp.name)
        bin_dir = self.work / "bin"
        bin_dir.mkdir()
        for name, body in STUBS.items():
            script(bin_dir / name, body)
        self.app = self.work / "Solidify.app"
        (self.app / "Contents" / "MacOS").mkdir(parents=True)
        script(self.app / "Contents" / "MacOS" / "Solidify", PROGRAM)
        self.model = self.work / "model.stl"
        self.model.write_bytes(b"solid")
        (self.work / "fs").touch()
        (self.work / "spool").touch()
        patches = [
            mock.patch.dict(
                os.environ,
                {"PATH": str(bin_dir) + os.pathsep + os.environ["PATH"], "FAKE_FS": str(self.work / "fs"), "FAKE_SPOOL": str(self.work / "spool")},
            ),
            mock.patch.object(mac, "POLL", 0.2),
            mock.patch.object(mac, "READY", 3.0),
            mock.patch.object(mac, "SETTLE", 0.5),
            mock.patch.object(mac, "LAUNCH", 0.5),
        ]
        for patch in patches:
            patch.start()
            self.addCleanup(patch.stop)

    def check(self, *extra):
        argv = ["macos_app_check.py", "--app", str(self.app), "--model", str(self.model), "--out", str(self.work / "out"), "--wait", "4"]
        with mock.patch.object(sys, "argv", argv + list(extra)), contextlib.redirect_stdout(io.StringIO()) as out:
            status = mac.main()
        report = json.loads((self.work / "out" / "report-check.json").read_text(encoding="utf-8"))
        return status, {row["tag"]: row for row in report["experiments"]}, out.getvalue()

    def test_the_file_is_read_by_the_path_by_a_cold_start_and_by_a_warm_one_but_not_without_the_handler(self):
        status, rows, summary = self.check("--quarantine", "--repeat", "2")
        self.assertEqual(status, 0, summary)
        self.assertGreaterEqual(rows["A2"]["read_lines"], 1, rows["A2"])  # tried twice: A and A2
        self.assertTrue(rows["S"]["alive"], rows["S"])
        self.assertTrue(rows["S"]["fs_usage_ready"].startswith("yes"), rows["S"])
        self.assertIn("quit_by_apple_event", rows["S"])
        for tag in ("P", "A", "W"):
            self.assertGreaterEqual(rows[tag]["read_lines"], 1, rows[tag])
            self.assertTrue(rows[tag]["fs_usage_saw_the_program"])
        # The control that gives the others their meaning: alive, watched, and it read nothing.
        self.assertEqual((rows["N"]["alive"], rows["N"]["read_lines"], rows["N"]["fs_usage_saw_the_program"]), (True, 0, False))
        self.assertTrue(rows["A"]["windows"][0]["onscreen"])
        self.assertEqual((rows["A"]["event_lines"], rows["A"]["alerts"]), (0, 0))
        self.assertTrue(rows["A"]["screenshot"].startswith("check-A.png"), rows["A"]["screenshot"])
        for key in ("xattr_set", "alive_while_quarantined", "alive_after_xattr"):
            self.assertIn(key, rows["Q"])
        self.assertIn("READ the model", summary)
        # Each run reads a copy of the model with a name of its own.
        names = {rows[tag]["first_line"].split()[-3].rsplit("/", 1)[-1] for tag in ("P", "A", "W")}
        self.assertEqual(names, {"probe-check-P.stl", "probe-check-A.stl", "probe-check-W.stl"})
        # A tool that is missing (no `sw_vers` here) is a sentence in the report, not the end of the check.
        facts = json.loads((self.work / "out" / "report-check.json").read_text(encoding="utf-8"))["facts"]
        self.assertIn("cannot run sw_vers", facts["sw_vers"])

    def test_a_program_that_never_runs_is_reported_and_the_report_is_still_written(self):
        script(self.app / "Contents" / "MacOS" / "Solidify", "exit 1\n")
        status, rows, summary = self.check("--only", "S,P")
        self.assertEqual(status, 1, summary)
        self.assertEqual(sorted(rows), ["P", "S"])  # only the experiments that were asked for
        self.assertFalse(rows["S"]["alive"])
        self.assertIn("program not running", summary)

    def test_an_fs_usage_that_does_not_work_is_said_and_the_check_goes_on(self):
        script(self.work / "bin" / "fs_usage", "echo 'fs_usage: not permitted'\nexit 1\n")
        status, rows, summary = self.check("--only", "P")
        self.assertEqual(status, 0, summary)
        self.assertTrue(rows["P"]["alive"], rows["P"])
        self.assertTrue(rows["P"]["fs_usage_ready"].startswith("NO"), rows["P"])
        self.assertIn("not permitted", rows["P"]["fs_usage_ready"])
        self.assertIn("no evidence either way", summary)

    def test_only_an_open_of_the_file_by_the_program_itself_is_a_read(self):
        fs = mac.FsUsage(self.work / "lines")
        fs.log.write(
            b"00:00:00.100 stat64 /tmp/probe-A.stl 0.000010 Solidify.7\n"
            b"00:00:00.200 open F=5 (R_____) /tmp/probe-B.stl 0.000040 Solidify.7\n"
            b"00:00:00.300 open F=6 (R_____) /tmp/probe-A.stl 0.000040 mdworker.8\n"
            b"00:00:00.400 open F=7 (R_________V___) /tmp/probe-C.stl 0.000040 Solidify.7\n"
        )
        self.assertEqual(fs.evidence("probe-A.stl"), (0, "", 1, True, 0))
        self.assertEqual(fs.evidence("probe-B.stl")[0::3], (1, True))
        # An open only to watch the file (what AppKit does to a document nobody took) is not a read.
        self.assertEqual(fs.evidence("probe-C.stl"), (0, "", 0, True, 1))
        fs.stop()

    def test_an_open_only_to_watch_the_file_and_a_dialog_are_not_a_read(self):
        check = mac.Check(self.app, self.model, self.work / "out", "x", 1)
        up = {"tag": "A", "alive": True, "fs_usage_ready": "yes (after 1 s)", "fs_usage_saw_the_program": True, "stat_lines": 10}
        watched = check.verdict(dict(up, read_lines=0, event_lines=1, alerts=1))
        self.assertIn("NOT read", watched)
        self.assertIn("dialog", watched)
        self.assertEqual(check.verdict(dict(up, read_lines=1, event_lines=0, alerts=0)), "READ the model (1 lines)")
        self.assertEqual(mac.alerts([{"layer": 0, "onscreen": True}, {"layer": 8, "onscreen": True}, {"layer": 8, "onscreen": False}]), 1)
        self.assertEqual(mac.alerts("unavailable (1): no"), 0)


if __name__ == "__main__":
    unittest.main()
