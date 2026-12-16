#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""What a Mac does with Solidify.app, tried on a runner of GitHub Actions (nobody of the project has a Mac).

    python3 scripts/macos_app_check.py --app PATH/Solidify.app --model FILE.stl --out DIR [--label NAME]

It looks at the bundle (`plutil`, `codesign`, how Launch Services registered the document types, what
the system calls the four extensions) and starts the program in five ways, each time on a copy of the
model with a name of its own, so that the evidence is about that run only:

  S  `open -a Solidify.app`: does the window come up (the process lives, a window exists, a screenshot)?
  P  the program started by its path with the model as an argument: the control of the method.
  A  `open -a Solidify.app model.stl` with the program closed: the file arrives as an Apple event
     during the launch (what a double click in Finder does). The thing to learn.
  N  the same with SOLIDIFY_NO_OPEN_EVENTS=1 (the program does not install its handler): must NOT read it.
  W  the program open, then `open -a Solidify.app model.stl`: the file arrives while the window is up.
  Q  (with --quarantine) the app marked as downloaded: does the system stop it, and does `xattr -dr` free it?

The evidence that the model was taken is `fs_usage` (the system calls of the process Solidify that name the
model; it needs `sudo`, which the runners have). An `open` is a read, except one that is "to watch only" (the
flag V of fs_usage): that is what AppKit does to a document that nothing in the program took, and it then
shows "The document could not be opened" in a window of its own, which the report counts too. The screenshot
and the windows are what a person would see. The program has no log of its own and is not asked to write
one. Nothing here fails because of what
the Mac does (a runner may have no GPU and may not allow screenshots): the report says it. The exit status
is 1 when the program never ran (S and P both dead) and 2 when this script itself broke.

Writes into --out: `report-LABEL.md` and `.json`, the screenshots, the logs of each run.
Standard library only; Python 3.6 or later.
"""

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time
import traceback
import uuid
from pathlib import Path

PROCESS = "Solidify"
POLL = 1.0  # seconds between two looks (the test makes the four of them shorter)
READY = 10.0  # how long fs_usage has to show that it sees the files that are opened, before the program is started
SETTLE = 3.0  # for a window to draw, or a program to answer a quit
LAUNCH = 8.0  # for the system to stop a program or let it start
CHILDREN = []  # the programs this script started itself (to be reaped: a zombie still has its name)
# What the program does to a file it takes: it opens it. A look at the path (`stat`) alone is not a read.
OPENS = re.compile(r"\b(open|open_nocancel|openat|openat_nocancel)\b")
LOOKS = re.compile(r"\b(stat64?|lstat64?|getattrlist|access)\b")
# fs_usage prints the flags of an open as `F=4 (R_________V___)`. V is "to watch the file only" (O_EVTONLY). On macOS 15
# and 26 a cold `open -a` of the first build did exactly that and showed a dialog, and loaded nothing; the opens of
# the program itself (Rust sets O_CLOEXEC, X) never have it.
EVENT_ONLY = re.compile(r"\bF=\d+\s+\(\w*V\w*\)")
LSREGISTER = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"

# The windows (of the programs for which `which` is true) as JSON. Window titles need the permission to
# record the screen; owner, layer and bounds do not.
JXA_WINDOWS = """
ObjC.import('CoreGraphics');
var list = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionAll, $.kCGNullWindowID)));
JSON.stringify(list.filter(function (w) { return %s; }).map(function (w) {
  return {owner: w.kCGWindowOwnerName, title: w.kCGWindowName || '', layer: w.kCGWindowLayer, onscreen: !!w.kCGWindowIsOnscreen, bounds: w.kCGWindowBounds};
}));
"""
OURS = "w.kCGWindowOwnerName === 'Solidify'"
OTHERS = "w.kCGWindowOwnerName !== 'Solidify' && w.kCGWindowIsOnscreen && w.kCGWindowLayer > 0"
JXA_TYPES = """
ObjC.import('UniformTypeIdentifiers');
function kind(e) { try { return $.UTType.typeWithFilenameExtension(e).identifier.js; } catch (x) { return 'error: ' + x; } }
['stl', '3mf', 'obj', 'ply'].map(function (e) { return e + ' = ' + kind(e); }).join('; ');
"""


def sh(command, timeout=60):
    """(exit status, what it printed): never raises; 127 when the tool is not there, 124 on a timeout."""
    try:
        done = subprocess.run(
            command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, encoding="utf-8", errors="replace", timeout=timeout
        )
        return done.returncode, done.stdout
    except OSError as error:
        return 127, "cannot run %s: %s" % (command[0], error)
    except subprocess.TimeoutExpired as error:
        out = error.stdout.decode("utf-8", "replace") if isinstance(error.stdout, bytes) else (error.stdout or "")
        return 124, "timed out after %s s: %s" % (timeout, out)


def tail(text, lines=12):
    return "\n".join(text.strip().splitlines()[-lines:])


def alive():
    """The process numbers of the program that run (a process that ended and is not yet reaped does not)."""
    status, out = sh(["pgrep", "-x", PROCESS])
    pids = [int(word) for word in out.split() if word.isdigit()] if status == 0 else []
    return [pid for pid in pids if not sh(["ps", "-o", "stat=", "-p", str(pid)])[1].strip().startswith("Z")]


def close_everything():
    """Ends the program (politely, then not) and waits for it to be gone."""
    sh(["pkill", "-x", PROCESS])
    for _ in range(10):
        for child in CHILDREN:
            child.poll()
        if not alive():
            return
        time.sleep(0.5)
    sh(["pkill", "-9", "-x", PROCESS])
    time.sleep(1)


def windows(which=OURS):
    """The windows as a list, or a sentence on why they could not be had."""
    status, out = sh(["osascript", "-l", "JavaScript", "-e", JXA_WINDOWS % which], timeout=30)
    try:
        return json.loads(out.strip().splitlines()[-1])
    except (ValueError, IndexError):
        return "unavailable (%d): %s" % (status, tail(out, 3))


def alerts(found):
    """How many of the windows (the list `windows()` gives) are above the normal layer and on the screen: a dialog."""
    return len([w for w in found if w.get("layer", 0) > 0 and w.get("onscreen")]) if isinstance(found, list) else 0


class FsUsage:
    """`fs_usage` on the process Solidify (and on `cat`, for the proof that it works), in the background, into a file."""

    def __init__(self, path):
        self.path = path
        self.process = None
        self.pump = None
        self.ready = False
        self.started_after = 0.0
        self.log = open(str(path), "wb", buffering=0)  # written as it comes: the file is read while fs_usage runs

    def start(self, probe):
        """Starts it, and waits until it is seen to work: `cat` opens `probe` and fs_usage must say so."""
        try:
            import fcntl
            import pty
            import struct
            import termios

            # To a file or a pipe fs_usage writes in blocks, which arrive too late; to a terminal, line by line.
            master, slave = pty.openpty()
            fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 50, 500, 0, 0))  # wide: no line is cut
            self.process = subprocess.Popen(
                ["sudo", "-n", "fs_usage", "-w", "-f", "filesys", PROCESS, "cat"],
                stdin=subprocess.DEVNULL,
                stdout=slave,
                stderr=slave,
                close_fds=True,
            )
            os.close(slave)
            self.pump = threading.Thread(target=self._pump, args=(master,), daemon=True)
            self.pump.start()
        except (OSError, ImportError) as error:
            self.log.write(("cannot start fs_usage: %s\n" % error).encode("utf-8"))
        began = time.time()
        while not self.ready and time.time() - began < READY:
            sh(["cat", str(probe)])
            time.sleep(0.5)
            self.ready = any(re.search(r"\bcat\.\d+\s*$", line) and probe.name in line for line in self.lines())
        self.started_after = round(time.time() - began, 1)

    def _pump(self, master):
        try:
            while True:
                data = os.read(master, 65536)
                if not data:
                    break
                self.log.write(data)
        except (OSError, ValueError):  # the other end is gone (EIO), or the file was closed
            pass
        finally:
            os.close(master)

    def stop(self):
        """Never raises: it runs when everything else is over."""
        sh(["sudo", "-n", "pkill", "-x", "fs_usage"])
        if self.process:
            try:
                self.process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                sh(["sudo", "-n", "pkill", "-9", "-x", "fs_usage"])
        if self.pump:
            self.pump.join(timeout=5)
        self.log.close()

    def lines(self):
        return self.path.read_text(encoding="utf-8", errors="replace").splitlines()

    def evidence(self, name):
        """(the opens of the file `name` by the program that are reads, the first one, the lines that only look at it,
        whether fs_usage saw the program at all, the opens that only watch it)."""
        lines = self.lines()
        ours = [line for line in lines if re.search(PROCESS + r"\.\d+\s*$", line)]
        named = [line for line in ours if name in line]
        opened = [line for line in named if OPENS.search(line)]
        watched = [line for line in opened if EVENT_ONLY.search(line)]
        reads = [line for line in opened if line not in watched]
        return len(reads), (reads[0].strip() if reads else ""), len([line for line in named if LOOKS.search(line)]), bool(ours), len(watched)


class Check:
    def __init__(self, app, model, out, label, wait):
        self.app, self.model, self.out, self.label, self.wait = Path(app), Path(model), Path(out), label, wait
        self.out.mkdir(parents=True, exist_ok=True)
        self.rows = []
        self.facts = {}

    def executable(self):
        return self.app / "Contents" / "MacOS" / PROCESS

    def shot(self, name):
        path = self.out / ("%s-%s.png" % (self.label, name))
        status, out = sh(["screencapture", "-x", str(path)], timeout=30)
        size = path.stat().st_size if path.is_file() else 0
        return "%s (%d bytes)" % (path.name, size) if size else "none (%d): %s" % (status, tail(out, 2))

    def open(self, files=(), env=(), redirect=None, timeout=60):
        """`open -a Solidify.app FILES`, with variables and the output of the program in files when `open` can."""
        extra = []
        for item in env:
            extra += ["--env", item]
        if redirect:
            extra += ["--stdout", str(redirect[0]), "--stderr", str(redirect[1])]
        names = [str(f) for f in files]
        status, out = sh(["open"] + extra + ["-a", str(self.app)] + names, timeout=timeout)
        if status != 0 and extra:  # an `open` without those options
            status, out = sh(["open", "-a", str(self.app)] + names, timeout=timeout)
            out = "(without --env and --stdout) " + out
        return "open exit status %d %s" % (status, out.strip())

    def run_by_path(self, model, redirect):
        with open(str(redirect[0]), "w") as out, open(str(redirect[1]), "w") as err:
            child = subprocess.Popen([str(self.executable()), str(model)], stdout=out, stderr=err)
        CHILDREN.append(child)
        return "pid %d" % child.pid

    def experiment(self, tag, what, start, with_model=True, full_wait=False, after=None):
        """Runs `start(model_copy, (stdout_file, stderr_file))` and records what could be seen."""
        row = {"tag": tag, "what": what}
        self.rows.append(row)
        close_everything()
        copy = self.out / ("probe-%s-%s%s" % (self.label, tag, self.model.suffix))
        shutil.copyfile(str(self.model), str(copy))
        redirect = (self.out / ("%s-%s.stdout" % (self.label, tag)), self.out / ("%s-%s.stderr" % (self.label, tag)))
        for path in redirect:
            path.touch()  # `open --stdout` wants a file that is there
        fs = FsUsage(self.out / ("%s-%s.fs_usage" % (self.label, tag)))
        fs.start(copy)
        row["fs_usage_ready"] = (
            "yes (after %s s)" % fs.started_after if fs.ready else "NO, it did not show a file opened in %s s: %s" % (READY, tail(fs.path.read_text(encoding="utf-8", errors="replace"), 4) or "it printed nothing")
        )
        try:
            row["start"] = start(copy, redirect)
            deadline = time.time() + (self.wait if with_model else min(self.wait, 12))
            while time.time() < deadline:
                time.sleep(POLL)
                if with_model and not full_wait:
                    seen = fs.evidence(copy.name)
                    if seen[0] or seen[4]:  # opened to be read, or only to be watched
                        break
            time.sleep(SETTLE)  # let the window draw
            row["alive"] = bool(alive())
            row["read_lines"], row["first_line"], row["stat_lines"], row["fs_usage_saw_the_program"], row["event_lines"] = fs.evidence(copy.name)
            row["windows"] = windows()
            row["alerts"] = alerts(row["windows"])
            row["screenshot"] = self.shot(tag)
            row["process"] = sh(["ps", "-o", "pid,etime,stat,command", "-p", ",".join(map(str, alive())) or "0"])[1].strip()
            if after:
                after(row)
        except Exception:  # the report must come out whatever happened
            row["error"] = traceback.format_exc()
        finally:
            fs.stop()
            for path in redirect:
                if path.is_file() and path.stat().st_size:
                    row[path.suffix[1:]] = tail(path.read_text(encoding="utf-8", errors="replace"), 30)
            close_everything()

    # --- the experiments ---------------------------------------------------------------------

    def smoke(self):
        def quit_politely(row):
            status, out = sh(["osascript", "-e", 'tell application "Solidify" to quit'], timeout=20)
            time.sleep(SETTLE)
            row["quit_by_apple_event"] = "%s (osascript %d: %s)" % ("gone" if not alive() else "still running", status, tail(out, 2))

        self.experiment("S", "open -a Solidify.app, no file", lambda copy, redirect: self.open((), (), redirect), False, after=quit_politely)

    def by_path(self):
        self.experiment("P", "the program started by its path with the model as argument (control)", self.run_by_path)

    def cold(self, n=1):
        """A, and A2, A3... when it is tried more than once (one try could be luck)."""
        self.experiment("A" if n == 1 else "A%d" % n, "closed, open -a Solidify.app model", lambda copy, redirect: self.open([copy], (), redirect))

    def cold_without_handler(self):
        self.experiment(
            "N",
            "closed, open -a with SOLIDIFY_NO_OPEN_EVENTS=1 (control: must not read it)",
            lambda copy, redirect: self.open([copy], ["SOLIDIFY_NO_OPEN_EVENTS=1"], redirect),
            full_wait=True,
        )

    def warm(self):
        def start(copy, redirect):
            first = self.open((), (), redirect)
            for _ in range(10):  # until the window is up
                time.sleep(POLL)
                up = windows()
                if isinstance(up, list) and up:
                    break
            return first + "; then " + self.open([copy])

        self.experiment("W", "open, then open -a Solidify.app model", start)

    def quarantine(self):
        row = {"tag": "Q", "what": "the app marked as downloaded"}
        self.rows.append(row)
        close_everything()
        stamp = "0083;%x;Safari;%s" % (int(time.time()), str(uuid.uuid4()).upper())
        row["xattr_set"] = sh(["xattr", "-w", "com.apple.quarantine", stamp, str(self.app)])[1].strip() or "ok"
        row["spctl_status"] = sh(["spctl", "--status"])[1].strip()
        row["spctl_assess"] = tail(sh(["spctl", "--assess", "--type", "execute", "--verbose=4", str(self.app)])[1], 4)
        row["open"] = self.open(timeout=15)  # the system's dialog holds `open` until somebody answers it
        time.sleep(LAUNCH)
        row["alive_while_quarantined"] = bool(alive())
        row["screenshot"] = self.shot("Q")
        row["windows_of_other_programs"] = windows(OTHERS)
        sh(["pkill", "-x", "CoreServicesUIAgent"])  # its dialog would stay over the screenshots of the runs that follow (a runner is thrown away)
        close_everything()
        row["xattr_removed"] = sh(["xattr", "-dr", "com.apple.quarantine", str(self.app)])[1].strip() or "ok"
        row["open_after"] = self.open()
        time.sleep(LAUNCH)
        row["alive_after_xattr"] = bool(alive())
        close_everything()

    # --- the bundle and the system -----------------------------------------------------------

    def inspect(self):
        facts = self.facts
        facts["sw_vers"] = sh(["sw_vers"])[1].strip()
        facts["machine"] = sh(["uname", "-m"])[1].strip() + "; " + sh(["sysctl", "-n", "machdep.cpu.brand_string"])[1].strip()
        facts["session"] = "launchctl managername: " + sh(["launchctl", "managername"])[1].strip()
        facts["sip"] = sh(["csrutil", "status"])[1].strip()
        facts["gatekeeper"] = sh(["spctl", "--status"])[1].strip()
        facts["displays"] = tail(sh(["system_profiler", "SPDisplaysDataType"], timeout=90)[1], 25)
        facts["plutil"] = sh(["plutil", "-lint", str(self.app / "Contents" / "Info.plist")])[1].strip()
        facts["codesign"] = tail(sh(["codesign", "-dvvv", str(self.app)])[1], 14)
        facts["codesign_verify"] = sh(["codesign", "--verify", "--deep", "--strict", "--verbose=2", str(self.app)])[1].strip()
        facts["lipo"] = sh(["lipo", "-archs", str(self.executable())])[1].strip()
        facts["build_version"] = tail(sh(["vtool", "-show-build", str(self.executable())])[1], 8)
        facts["libraries"] = sh(["otool", "-L", str(self.executable())])[1].strip()
        facts["extensions_to_types"] = sh(["osascript", "-l", "JavaScript", "-e", JXA_TYPES], timeout=30)[1].strip()
        sh([LSREGISTER, "-f", str(self.app)])
        status, dump = sh([LSREGISTER, "-dump"], timeout=180)
        lines = dump.splitlines()
        at = next((i for i, line in enumerate(lines) if "org.solidify.solidify" in line), None)
        facts["lsregister"] = "\n".join(lines[max(0, at - 5) : at + 70]) if at is not None else "not found (%d): %s" % (status, tail(dump, 3))

    def finish(self):
        """What the system wrote down about the program: its unified log (long, kept apart) and crash reports."""
        status, log = sh(
            ["log", "show", "--last", "15m", "--style", "compact", "--predicate",
             'process == "Solidify" OR (process == "launchservicesd" AND eventMessage CONTAINS "Solidify")'],
            timeout=180,
        )
        (self.out / ("%s-unified.log" % self.label)).write_text(log[-3000000:], encoding="utf-8")
        self.facts["unified_log"] = "%d lines (%s-unified.log)" % (len(log.splitlines()), self.label)
        reports = Path.home() / "Library" / "Logs" / "DiagnosticReports"
        crashes = sorted(reports.glob("Solidify*")) if reports.is_dir() else []
        for crash in crashes[:5]:
            shutil.copyfile(str(crash), str(self.out / crash.name))
        self.facts["crash_reports"] = [c.name for c in crashes] or "none"

    # --- the report --------------------------------------------------------------------------

    def verdict(self, row):
        if "error" in row:
            return "script error"
        dialog = "; the program shows a dialog (see the screenshot)" if row.get("alerts") else ""
        if row.get("read_lines"):
            return "READ the model (%d lines)%s" % (row["read_lines"], dialog)
        if row.get("alive") is None:
            return "not run"
        if not row["alive"]:
            return "program not running"
        if row["tag"] == "S":
            return "alive, window: %s%s" % ("yes" if isinstance(row["windows"], list) and row["windows"] else row["windows"] or "none", dialog)
        if row.get("event_lines"):
            return "NOT read: the file was only opened to watch it (%d lines), which is what AppKit does when nothing in the program took it%s" % (row["event_lines"], dialog)
        if not row.get("fs_usage_ready", "").startswith("yes"):
            return "alive, no read seen, but fs_usage was not working: no evidence either way"
        return "alive, no read seen" + ("" if row.get("fs_usage_saw_the_program") else " (fs_usage works and saw no call of the program)") + (
            " (it only looked at the path %d times)" % row["stat_lines"] if row.get("stat_lines") else ""
        ) + dialog

    def write(self):
        data = {"label": self.label, "app": str(self.app), "facts": self.facts, "experiments": self.rows}
        (self.out / ("report-%s.json" % self.label)).write_text(json.dumps(data, indent=1, sort_keys=True) + "\n", encoding="utf-8")
        summary = ["# macOS check `%s`" % self.label, "", "| | what | result |", "|---|---|---|"]
        summary += ["| %s | %s | %s |" % (r["tag"], r["what"], self.verdict(r)) for r in self.rows if r["tag"] != "Q"]
        body = []
        for row in self.rows:
            body += ["", "## %s: %s" % (row["tag"], row["what"]), "```", json.dumps(row, indent=1, sort_keys=True), "```"]
        body += ["", "## System and bundle"]
        body += ["### %s\n```\n%s\n```" % (key, value) for key, value in sorted(self.facts.items())]
        (self.out / ("report-%s.md" % self.label)).write_text("\n".join(summary + body) + "\n", encoding="utf-8")
        print("\n".join(summary))

    def dead(self):
        """True when the program never ran, neither by `open` nor by its path."""
        return all(not r.get("alive") and not r.get("read_lines") for r in self.rows if r["tag"] in ("S", "P"))


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--app", required=True)
    parser.add_argument("--model", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--label", default="check")
    parser.add_argument("--wait", type=float, default=25, help="seconds to wait for the program in each experiment")
    parser.add_argument("--only", default="S,P,A,N,W", help="which of the experiments S,P,A,N,W to run (the letters, separated by commas)")
    parser.add_argument("--repeat", type=int, default=1, help="how many times the cold start A is tried")
    parser.add_argument("--quarantine", action="store_true", help="also the test of the downloaded copy (once)")
    parser.add_argument("--no-inspect", action="store_true", help="not the look at the bundle and the system (done once)")
    parser.add_argument("--no-log", action="store_true", help="not the unified log and the crash reports at the end (slow)")
    args = parser.parse_args()
    check = Check(args.app, args.model, args.out, args.label, args.wait)
    try:
        if not args.no_inspect:
            try:
                check.inspect()
            except Exception:  # the experiments are what matters
                check.facts["inspect_error"] = traceback.format_exc()
        steps = {
            "S": check.smoke,
            "P": check.by_path,
            "A": lambda: [check.cold(n) for n in range(1, args.repeat + 1)],
            "N": check.cold_without_handler,
            "W": check.warm,
        }
        for letter in args.only.split(","):
            try:
                steps[letter.strip().upper()]()
            except Exception:
                check.rows.append({"tag": letter, "what": "script error", "error": traceback.format_exc()})
        if args.quarantine:
            try:
                check.quarantine()
            except Exception:
                check.rows.append({"tag": "Q", "what": "script error", "error": traceback.format_exc()})
        if not args.no_log:
            try:
                check.finish()
            except Exception:
                check.facts["finish_error"] = traceback.format_exc()
    except Exception:
        check.facts["script_error"] = traceback.format_exc()
        return 2
    finally:
        close_everything()
        check.write()
    return 1 if check.dead() else 0


if __name__ == "__main__":
    sys.exit(main())
