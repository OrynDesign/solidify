#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Collects the reports that came in about Solidify and sums them up.

The window of the Help menu writes a report (see doc/design/feedback-design.md): a block that this
script reads, the person's text and some details, and the person files it as a GitHub issue.
This script reads the issues and writes

  - a CSV (one row per report: kind, input and output format, system, version, ...), and
  - a Markdown digest: counts by kind, by format and by system, the open problems, requests and
    feedback, what is left to triage and what could not be read.

Where the reports come from (any number of them together):

  - the GitHub REST API, `GET /repos/<repo>/issues`, for a PUBLIC repository and without any
    token (60 requests an hour). **No token is ever asked for, read or stored.** While the
    repository is private, save the issues with the GitHub command line (which has its own
    login) and read the file:

        gh api --paginate repos/OrynDesign/Solidify/issues -f state=all > issues.json
        python scripts/collect_feedback.py --issues issues.json --md digest.md --csv digest.csv

  - `--issues FILE` (several times; `-` is the standard input): JSON saved with `gh api`: one
    array, several arrays one after another (what `--paginate` writes) or an array of arrays
    (what `--slurp` writes);
  - `--reports DIR`: a folder of zip files and `.md` files that came by e-mail (`report.md` is read
    from each zip).

The files that `gh api` writes with `>` in Windows PowerShell 5.1 are UTF-16 with a byte order mark:
they are read as they are (any other shell writes UTF-8). The CSV and the digest are written only
to a file that does not exist yet, or to one that exists when `--force` is given, and never over an
input file (`--issues`) or into the folder of `--reports`; a spreadsheet cannot run what a title says
(a cell that starts with `=`, `+`, `-` or `@` gets an apostrophe).

How a report is read, in this order: the first fenced block `solidify-report` (`key: value`
lines), else the lines `- Input file type: ...`, `- Output file type: ...`, `- Operating system:
...` and `- Solidify: ...` of the details, else the prefix of the title (`[Problem]`,
`[Request]`, `[Feedback]`), else the labels (`bug`, `enhancement`, `feedback`); an issue that
none of them explains is listed as "not parsed". Pull requests are skipped. Standard library
only, Python 3.6 or later.

The program was called openSTL until 2026-11-19: the reports filed before the rename use the fence
`openstl-report`, the key `openstl:` and the detail line `- openSTL: ...`. They are read as well, and
the version they give is reported in the `solidify` column.
"""

import argparse
import csv
import datetime
import io
import json
import os
import re
import sys
import urllib.error
import urllib.request
import zipfile
from collections import Counter, OrderedDict
from pathlib import Path

DEFAULT_REPO = "OrynDesign/Solidify"
API = "https://api.github.com/repos/{repo}/issues?state={state}&per_page=100&page={page}"

KINDS = ("problem", "request", "feedback")
KIND_LABELS = {"bug": "problem", "enhancement": "request", "feedback": "feedback", "question": "feedback"}
TITLE_PREFIXES = (("[problem]", "problem"), ("[bug]", "problem"), ("[request]", "request"),
                  ("[feature]", "request"), ("[feedback]", "feedback"))

FENCE_OPEN = re.compile(r"^\s*(`{3,}|~{3,})\s*(?:solidify|openstl)-report\s*$", re.IGNORECASE)
FENCE_CLOSE = re.compile(r"^\s*(`{3,}|~{3,})\s*$")
BULLET = re.compile(
    r"^\s*[-*]\s*(input file type|output file type|operating system|solidify|openstl)\s*:\s*(\S.*)$",
    re.IGNORECASE)
# `openstl` is the name of the program before 2026-11-19: the reports already filed carry it.
BULLET_KEYS = {"input file type": "input", "output file type": "output",
               "operating system": "system", "solidify": "solidify", "openstl": "solidify"}
# The same for the keys of the block.
KEY_ALIASES = {"openstl": "solidify"}

MAX_REPORT_BYTES = 1000000

COLUMNS = ("number", "created", "state", "kind", "input", "output", "os", "system", "solidify", "language",
           "surfaces", "model_attached", "result_attached", "labels", "comments", "title", "url")


# --- reading one report -------------------------------------------------------------------------

def parse_block(text):
    """The `key: value` lines of the first `solidify-report` block of `text`, or None."""
    lines = text.replace("\r\n", "\n").replace("\r", "\n").split("\n")
    for start, line in enumerate(lines):
        opening = FENCE_OPEN.match(line)
        if not opening:
            continue
        fence = opening.group(1)
        values = OrderedDict()
        for inner in lines[start + 1:]:
            closing = FENCE_CLOSE.match(inner)
            # The closing fence is a line of its own, of the same character and as long.
            if closing and closing.group(1)[0] == fence[0] and len(closing.group(1)) >= len(fence):
                break
            if ":" not in inner:
                continue
            key, value = inner.split(":", 1)
            key = key.strip().lower()
            key = KEY_ALIASES.get(key, key)
            if key and key not in values:
                values[key] = value.strip()
        return values
    return None


def parse_details(text):
    """The bullets of the details section: input, output, system and solidify."""
    values = OrderedDict()
    for line in text.replace("\r\n", "\n").replace("\r", "\n").split("\n"):
        found = BULLET.match(line)
        if found:
            values.setdefault(BULLET_KEYS[found.group(1).lower()], found.group(2).strip())
    return values


def normalise_input(value):
    word = (value or "").strip().lower()
    if not word:
        return "unknown"
    for name in ("stl", "3mf", "obj", "ply"):
        if re.search(r"(^|[^a-z0-9])\.?%s($|[^a-z0-9])" % name, word):
            return name
    return "other"


def normalise_output(value):
    word = (value or "").strip().lower()
    if not word:
        return "unknown"
    if re.search(r"(^|[^a-z0-9])\.?(step|stp)($|[^a-z0-9])", word):
        return "step"
    if word in ("none", "-", "no", "n/a"):
        return "none"
    return "other"


def normalise_os(os_key, system):
    word = (os_key or "").strip().lower()
    for known in ("windows", "macos", "linux"):
        if word == known:
            return known
    text = (system or word).lower()
    if "windows" in text:
        return "windows"
    if "macos" in text or "mac os" in text or "os x" in text or "darwin" in text:
        return "macos"
    # Whole words: `arch` is Arch Linux, and `aarch64` is a processor (of Windows and macOS too).
    if "linux" in text or any(re.search(r"(^|[^a-z0-9])%s($|[^a-z0-9])" % name, text) for name in (
            "ubuntu", "debian", "fedora", "arch", "alma", "almalinux", "rocky", "centos", "suse", "opensuse",
            "mint", "nixos", "alpine", "manjaro", "gentoo", "rhel")):
        return "linux"
    return word if word else "unknown"


def kind_of(block, title, labels):
    word = ((block or {}).get("kind") or "").strip().lower()
    if word in KINDS:
        return word, "block"
    lowered = (title or "").strip().lower()
    for prefix, kind in TITLE_PREFIXES:
        if lowered.startswith(prefix):
            return kind, "title"
    for label in labels:
        if label.lower() in KIND_LABELS:
            return KIND_LABELS[label.lower()], "labels"
    return "unknown", "none"


def parse_report(title, body, labels=()):
    """What a report says: a dict with kind, input, output, os, system, solidify, ... and
    `source`, which of the ways of reading it worked ("block", "details", "title", "labels", "none")."""
    block = parse_block(body or "")
    source = "block"
    if block is None:
        block = parse_details(body or "")
        source = "details" if block else None
    kind, kind_source = kind_of(block, title, labels)
    if source is None:
        # Neither the block nor the details: what the title or the labels say, or nothing.
        source = kind_source
    system = block.get("system", "")
    return {
        "kind": kind,
        "input": normalise_input(block.get("input")) if kind in ("problem", "unknown") else "",
        "output": normalise_output(block.get("output")) if kind in ("problem", "unknown") else "",
        "os": normalise_os(block.get("os"), system),
        "system": system,
        "solidify": block.get("solidify", ""),
        "language": block.get("language", ""),
        "surfaces": block.get("surfaces", ""),
        "model_attached": block.get("model_attached", ""),
        "result_attached": block.get("result_attached", ""),
        "source": source,
    }


class Collected(list):
    """The rows, and `warnings`: what the reader has to say about them (the issues that were not all
    read, for one)."""

    def __init__(self, records=()):
        super(Collected, self).__init__(records)
        self.warnings = []


# --- reading the issues -------------------------------------------------------------------------

def read_text_file(path):
    """The text of a file saved by `gh api` in any shell: Windows PowerShell 5.1 writes UTF-16 with a
    byte order mark when output is redirected with `>`, other shells write UTF-8 (with or without one)."""
    data = Path(path).read_bytes()
    if data.startswith((b"\xff\xfe", b"\xfe\xff")):
        return data.decode("utf-16")
    return data.decode("utf-8-sig")


def load_json_text(text):
    """Every issue (a dict) in `text`: one array, several arrays one after another, an array
    of arrays, or JSON lines."""
    decoder = json.JSONDecoder()
    items = []
    position = 0
    text = text.lstrip("\ufeff")
    while True:
        while position < len(text) and text[position].isspace():
            position += 1
        if position >= len(text):
            break
        value, position = decoder.raw_decode(text, position)
        stack = [value]
        while stack:
            current = stack.pop(0)
            if isinstance(current, list):
                stack = list(current) + stack
            elif isinstance(current, dict):
                if "message" in current and "number" not in current:
                    raise SystemExit("The input holds an answer of GitHub that is not an issue (%s). "
                                     "Run the command that saves the issues again." % str(current["message"])[:100])
                items.append(current)
    return items


def text_of(value):
    """`value` as text: what is not text (a number, a list) is written out, nothing is ''."""
    return value if isinstance(value, str) else ("" if value is None else str(value))


def record_of_issue(issue):
    """The row for an issue of the REST API, or None for a pull request."""
    if "pull_request" in issue:
        return None
    raw_labels = issue.get("labels")
    labels = [str((label.get("name") if isinstance(label, dict) else label) or "")
              for label in (raw_labels if isinstance(raw_labels, list) else [])]
    title = text_of(issue.get("title"))
    report = parse_report(title, text_of(issue.get("body")), labels)
    state = issue.get("state") or ""
    if issue.get("state_reason") == "not_planned":
        state = "closed (not planned)"
    record = OrderedDict()
    number = issue.get("number", "")
    record["number"] = number if isinstance(number, int) else text_of(number)
    record["created"] = text_of(issue.get("created_at"))[:10]
    record["state"] = state
    record["kind"] = report["kind"]
    for key in ("input", "output", "os", "system", "solidify", "language", "surfaces",
                "model_attached", "result_attached"):
        record[key] = report[key]
    record["labels"] = ", ".join(labels)
    record["comments"] = issue.get("comments", 0)
    record["title"] = title
    record["url"] = issue.get("html_url", "")
    record["source"] = report["source"]
    return record


def records_of_reports(folder):
    """Rows for the zip and `.md` files of `folder` (reports that came by e-mail)."""
    records = []
    for path in sorted(Path(folder).iterdir()):
        text = None
        if path.suffix.lower() == ".zip":
            try:
                with zipfile.ZipFile(str(path)) as archive:
                    names = [name for name in archive.namelist() if name.lower().endswith("report.md")]
                    if names and archive.getinfo(names[0]).file_size <= MAX_REPORT_BYTES:
                        text = archive.read(names[0]).decode("utf-8", "replace")
            except (zipfile.BadZipFile, OSError, RuntimeError, NotImplementedError, EOFError):
                text = None
        elif path.suffix.lower() == ".md" and path.is_file():
            text = path.read_bytes()[:MAX_REPORT_BYTES].decode("utf-8", "replace")
        if text is None:
            continue
        stamp = datetime.datetime.fromtimestamp(path.stat().st_mtime, datetime.timezone.utc).strftime("%Y-%m-%d")
        first = next((line.strip() for line in text.splitlines()
                      if line.strip() and not line.startswith(("<", "`", "#"))
                      and ":" not in line[:20]), "")
        report = parse_report(first, text, [])
        record = OrderedDict()
        record["number"] = ""
        record["created"] = stamp
        record["state"] = "received"
        record["kind"] = report["kind"]
        for key in ("input", "output", "os", "system", "solidify", "language", "surfaces",
                    "model_attached", "result_attached"):
            record[key] = report[key]
        record["labels"] = ""
        record["comments"] = 0
        record["title"] = first
        record["url"] = path.name
        record["source"] = report["source"]
        records.append(record)
    return records


def fetch_issues(repo, state="all", max_pages=10, opener=None, warnings=None):
    """The issues of a public repository from the REST API, without a token. `opener` is
    `urllib.request.urlopen` unless a test gives another. If `max_pages` full pages were read and
    there may be more, a warning is added to `warnings` (or written to the standard error)."""
    opener = opener or urllib.request.urlopen
    issues = []
    for page in range(1, max_pages + 1):
        request = urllib.request.Request(
            API.format(repo=repo, state=state, page=page),
            headers={"Accept": "application/vnd.github+json", "User-Agent": "solidify-collect-feedback"})
        try:
            with opener(request, timeout=30) as response:
                data = response.read()
            batch = json.loads(data.decode("utf-8"))
        except urllib.error.HTTPError as error:
            raise SystemExit(api_refusal(repo, error))
        except (urllib.error.URLError, OSError) as error:
            raise SystemExit(
                "GitHub could not be reached (%s). Check the network, or save the issues with the GitHub "
                "command line and read the file:\n  gh api --paginate repos/%s/issues -f state=all > issues.json\n"
                "  python scripts/collect_feedback.py --issues issues.json" % (getattr(error, "reason", error), repo))
        except ValueError:
            raise SystemExit("GitHub answered something that is not JSON (is a proxy or a login page in the way?).")
        if not isinstance(batch, list):
            raise SystemExit("GitHub answered something that is not a list of issues: %s" % str(batch)[:100])
        issues.extend(batch)
        if len(batch) < 100:
            break
    else:
        message = ("Only the first %d issues were read (--max-pages %d): the repository may hold more. "
                   "Raise --max-pages to read them." % (len(issues), max_pages))
        if warnings is not None:
            warnings.append(message)
        else:
            sys.stderr.write(message + "\n")
    return issues


def api_refusal(repo, error):
    """What to say when GitHub answers with an HTTP error."""
    headers = error.headers or {}
    if error.code == 404:
        return ("The repository %s was not found: it is private, or it does not exist. A private\n"
                "repository cannot be read without a token, and this script never uses one. Save\n"
                "the issues with the GitHub command line and read the file:\n"
                "  gh api --paginate repos/%s/issues -f state=all > issues.json\n"
                "  python scripts/collect_feedback.py --issues issues.json" % (repo, repo))
    remaining = headers.get("X-RateLimit-Remaining")
    reset = headers.get("X-RateLimit-Reset")
    # 429 is the limit; a 403 is the limit only when GitHub says that nothing is left.
    if error.code == 429 or (error.code == 403 and (remaining == "0" or (remaining is None and reset))):
        when = ""
        if reset and reset.isdigit():
            when = " It resets at %s UTC." % datetime.datetime.fromtimestamp(
                int(reset), datetime.timezone.utc).strftime("%Y-%m-%d %H:%M:%S")
        return ("GitHub refused (HTTP %d): the limit of requests without a token "
                "(60 an hour) is reached.%s" % (error.code, when))
    if error.code == 403:
        return ("GitHub refused (HTTP 403) although the limit of requests is not reached: the repository may "
                "not be public, or GitHub is blocking this address. Save the issues with the GitHub command "
                "line and read the file (see --help).")
    return "GitHub answered HTTP %d." % error.code


# --- the output ---------------------------------------------------------------------------------

FORMULA_START = ("=", "+", "-", "@", "\t", "\r")


def csv_safe(value):
    """A cell that a spreadsheet will not take for a formula. The text of an issue is written by
    anybody: a title like `=HYPERLINK(...)` or `@SUM(...)` would run when the CSV is opened in Excel,
    so a text that starts with one of `= + - @`, a tab or a carriage return gets an apostrophe."""
    if isinstance(value, str):
        # Looked at as it was written (a carriage return in front is one of the ways in), then
        # the carriage returns become line feeds: a cell is not a place for them.
        if value.startswith(FORMULA_START):
            value = "'" + value
        value = value.replace("\r\n", "\n").replace("\r", "\n")
    return value


def write_csv(records, handle):
    handle.write("\ufeff")
    writer = csv.writer(handle, lineterminator="\n")
    writer.writerow(COLUMNS)
    for record in records:
        writer.writerow([csv_safe(record[column]) for column in COLUMNS])


def cell(value):
    """A value in a Markdown table: no pipe, no newline."""
    return str(value).replace("|", "\\|").replace("\n", " ").replace("\r", " ").strip()


def table(headers, rows):
    lines = ["| " + " | ".join(headers) + " |", "|" + "---|" * len(headers)]
    for row in rows:
        lines.append("| " + " | ".join(cell(value) for value in row) + " |")
    return lines


def is_open(record):
    return record["state"] in ("open", "received")


def to_triage(record):
    """Why an open report needs a person to look at it (a list, empty when nothing)."""
    reasons = []
    if not is_open(record):
        return reasons
    labels = [label.strip().lower() for label in record["labels"].split(",") if label.strip()]
    if not any(label in KIND_LABELS for label in labels) and record["state"] == "open":
        reasons.append("no kind label")
    if record["source"] in ("none", "labels", "title"):
        reasons.append("no report data")
    if record["kind"] == "problem" and record["model_attached"].lower() != "yes" and "needs-model" not in labels \
            and "has-model" not in labels:
        reasons.append("a problem with no model: ask for one")
    return reasons


def digest(records, today=None):
    today = today or datetime.date.today().isoformat()
    out = ["# Solidify feedback digest", ""]
    issues = [record for record in records if record["state"] != "received"]
    received = len(records) - len(issues)
    out.append("Generated %s from %d reports (%d issues, %d files received)." % (
        today, len(records), len(issues), received))
    out.append("")
    for warning in getattr(records, "warnings", ()):
        out.append("**Warning:** " + warning)
        out.append("")

    out.append("## By kind")
    out.append("")
    rows = []
    for kind in KINDS + ("unknown",):
        subset = [record for record in records if record["kind"] == kind]
        if subset or kind != "unknown":
            rows.append((kind, sum(1 for r in subset if is_open(r)), sum(1 for r in subset if not is_open(r)), len(subset)))
    out.extend(table(("kind", "open", "closed", "total"), rows))
    out.append("")

    problems = [record for record in records if record["kind"] == "problem"]
    out.append("## Problems by input and output format")
    out.append("")
    counts = Counter((r["input"], r["output"]) for r in problems)
    out.extend(table(("input", "output", "reports"), [(i, o, n) for (i, o), n in sorted(counts.items())]
                     or [("-", "-", 0)]))
    out.append("")

    out.append("## By operating system")
    out.append("")
    systems = sorted(set(record["os"] for record in records))
    rows = [(name,) + tuple(sum(1 for r in records if r["os"] == name and r["kind"] == kind) for kind in KINDS)
            for name in systems]
    out.extend(table(("system", "problems", "requests", "feedback"), rows or [("-", 0, 0, 0)]))
    out.append("")

    for title, kind in (("Open problems", "problem"), ("Open requests", "request"), ("Open feedback", "feedback")):
        out.append("## " + title)
        out.append("")
        subset = sorted((r for r in records if r["kind"] == kind and is_open(r)), key=lambda r: r["created"])
        rows = []
        for r in subset:
            number = ("#%s" % r["number"]) if r["number"] != "" else r["url"]
            formats = "%s -> %s" % (r["input"], r["output"]) if kind == "problem" else ""
            rows.append((number, r["created"], r["system"] or r["os"], formats, r["title"]))
        out.extend(table(("report", "date", "system", "formats", "title"), rows) if rows else ["None."])
        out.append("")

    out.append("## To triage")
    out.append("")
    lines = []
    for record in records:
        reasons = to_triage(record)
        if reasons:
            number = ("#%s" % record["number"]) if record["number"] != "" else record["url"]
            lines.append("- %s %s: %s" % (number, record["title"].replace("\n", " "), "; ".join(reasons)))
    out.extend(lines or ["Nothing."])
    out.append("")

    out.append("## Not parsed")
    out.append("")
    lines = []
    for record in records:
        if record["source"] == "none":
            number = ("#%s" % record["number"]) if record["number"] != "" else record["url"]
            lines.append("- %s %s %s" % (number, record["title"].replace("\n", " "), record["url"]))
    out.extend(lines or ["Nothing."])
    out.append("")
    return "\n".join(out)


# --- the command line ---------------------------------------------------------------------------

def collect(args, opener=None, stdin=None):
    """The records for the options in `args`, a `Collected` list (with its `warnings`)."""
    warnings = []
    items = []
    for name in args.issues or []:
        if name == "-":
            items.extend(load_json_text((stdin or sys.stdin).read()))
        else:
            items.extend(load_json_text(read_text_file(name)))
    use_api = not args.issues and not args.reports
    if use_api:
        items.extend(fetch_issues(args.repo, args.state, args.max_pages, opener, warnings))
    records = [record for record in (record_of_issue(item) for item in items) if record is not None]
    if args.reports:
        records.extend(records_of_reports(args.reports))
    if args.state != "all":
        records = [r for r in records if (r["state"].startswith("closed") if args.state == "closed" else is_open(r))]
    if args.since:
        records = [r for r in records if r["created"] >= args.since]
    # The newest first among equals is the order of the API; keep numbers ascending for a diff.
    records.sort(key=lambda r: (r["number"] == "", r["number"] if isinstance(r["number"], int) else 0, r["url"]))
    collected = Collected(records)
    collected.warnings = warnings
    return collected


def emit(stream, text):
    """Writes `text`; a standard output with a code page that lacks a letter of a title (Windows, when
    the output is redirected) gets UTF-8 bytes instead of an exception."""
    try:
        stream.write(text)
    except UnicodeEncodeError:
        stream.flush()
        stream.buffer.write(text.encode("utf-8"))
        stream.buffer.flush()


def real(path):
    return os.path.realpath(str(path))


def check_outputs(args):
    """Refuses (with a message) to write over an input file, into the folder of `--reports` (the digest
    would be read as a report the next time), twice to the same file, or over a file that exists
    when `--force` was not given."""
    inputs = set(real(name) for name in (args.issues or []) if name != "-")
    outputs = []
    for name in (args.csv, args.md):
        if name and name != "-":
            outputs.append(name)
    if len(outputs) == 2 and real(outputs[0]) == real(outputs[1]):
        raise SystemExit("--csv and --md name the same file: %s" % outputs[0])
    for name in outputs:
        target = real(name)
        if target in inputs:
            raise SystemExit("%s is a file that is read (--issues): it is not overwritten. Name another file." % name)
        if args.reports and os.path.dirname(target) == real(args.reports):
            raise SystemExit("%s is in the folder of --reports: it would be read as a report next time. "
                             "Write it somewhere else." % name)
        if os.path.isdir(target):
            raise SystemExit("%s is a folder." % name)
        if os.path.exists(target) and not args.force:
            raise SystemExit("%s exists: nothing was written. Give --force to replace it." % name)


def main(argv=None, opener=None, stdin=None, stdout=None):
    parser = argparse.ArgumentParser(description="Sums up the reports that came in about Solidify.")
    parser.add_argument("--repo", default=DEFAULT_REPO, help="owner/name (default %(default)s)")
    parser.add_argument("--issues", action="append", metavar="FILE",
                        help="issues saved with `gh api` (several times; - is the standard input)")
    parser.add_argument("--reports", metavar="DIR", help="a folder of zip and .md reports that came by e-mail")
    parser.add_argument("--state", choices=("all", "open", "closed"), default="all")
    parser.add_argument("--since", metavar="YYYY-MM-DD", help="only reports created on or after this date")
    parser.add_argument("--max-pages", type=int, default=10, help="pages of 100 issues to read from the API")
    parser.add_argument("--csv", metavar="FILE", help="write the CSV here (- is the standard output)")
    parser.add_argument("--md", metavar="FILE", help="write the Markdown digest here (default: the standard output)")
    parser.add_argument("--force", action="store_true",
                        help="replace --csv and --md files that exist (an input file is never replaced)")
    args = parser.parse_args(argv)
    if args.since:
        try:
            datetime.datetime.strptime(args.since, "%Y-%m-%d")
        except ValueError:
            parser.error("--since wants a date like 2026-11-13")
    stdout = stdout or sys.stdout
    # Before anything is read or fetched: a mistake in a name costs nothing.
    check_outputs(args)
    records = collect(args, opener, stdin)
    for warning in records.warnings:
        sys.stderr.write("Warning: %s\n" % warning)

    if args.csv:
        if args.csv == "-":
            buffer = io.StringIO()
            write_csv(records, buffer)
            emit(stdout, buffer.getvalue())
        else:
            with io.open(args.csv, "w", encoding="utf-8", newline="") as handle:
                write_csv(records, handle)
    text = digest(records)
    if args.md:
        with io.open(args.md, "w", encoding="utf-8", newline="") as handle:
            handle.write(text)
    elif args.csv != "-":
        emit(stdout, text + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
