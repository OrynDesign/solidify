# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Tests of scripts/collect_feedback.py, on fixtures written here in the shape of the GitHub REST
API and on the reports that the window writes (scripts/fixtures/feedback/, which the tests of
the window read too). Nothing here touches the network.

    python -m unittest discover -s scripts
"""

import csv
import importlib.util
import contextlib
import io
import json
import socket
import tempfile
import unittest
import urllib.error
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
FIXTURES = HERE / "fixtures" / "feedback"

_spec = importlib.util.spec_from_file_location("collect_feedback", str(HERE / "collect_feedback.py"))
cf = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(cf)


def issue(number, title="A title", body="", labels=(), state="open", created="2026-11-13T10:00:00Z", **more):
    value = {
        "number": number,
        "title": title,
        "body": body,
        "state": state,
        "labels": [{"name": name} for name in labels],
        "created_at": created,
        "html_url": "https://github.com/OrynDesign/Solidify/issues/%d" % number,
        "comments": 0,
        "user": {"login": "someone"},
    }
    value.update(more)
    return value


def block(**values):
    lines = ["report-format: 1"] + ["%s: %s" % item for item in values.items()]
    return "<details><summary>Solidify report data</summary>\n\n```solidify-report\n" + "\n".join(lines) + "\n```\n\n</details>\n"


class ParseTests(unittest.TestCase):
    def test_the_report_that_the_window_writes_is_read(self):
        text = (FIXTURES / "problem.md").read_text(encoding="utf-8")
        found = cf.parse_report("[Problem] The bore stays as triangles", text, ["bug"])
        self.assertEqual(found["source"], "block")
        self.assertEqual(
            (found["kind"], found["input"], found["output"], found["os"]),
            ("problem", "stl", "step", "windows"),
        )
        self.assertEqual(found["system"], "Windows 11 Pro 23H2 (build 22631.4460), x86_64")
        self.assertEqual(found["solidify"], "0.1.0 (ab12cd3)")
        self.assertEqual((found["language"], found["surfaces"]), ("it", "aligned"))
        self.assertEqual((found["model_attached"], found["result_attached"]), ("yes", "no"))

    def test_a_report_filed_before_the_rename_is_read(self):
        # The program was called openSTL until 2026-11-19: the fence `openstl-report` and the key
        # `openstl:` of the issues already filed still count, and give the version in the same column.
        text = (FIXTURES / "problem-openstl.md").read_text(encoding="utf-8")
        found = cf.parse_report("[Problem] The bore stays as triangles", text, ["bug"])
        self.assertEqual(found["source"], "block")
        self.assertEqual(
            (found["kind"], found["input"], found["output"], found["os"]),
            ("problem", "stl", "step", "windows"),
        )
        self.assertEqual(found["solidify"], "0.1.0 (ab12cd3)")
        self.assertEqual((found["language"], found["surfaces"]), ("it", "aligned"))
        record = cf.record_of_issue(issue(6, "[Request] Please add DXF input.",
                                          (FIXTURES / "request-openstl.md").read_text(encoding="utf-8")))
        self.assertEqual((record["kind"], record["os"], record["solidify"]), ("request", "macos", "0.1.0"))

    def test_the_details_of_a_report_filed_before_the_rename_are_read(self):
        text = (
            "### Details\n\n- Input file type: STL (ASCII)\n- Output file type: STEP\n"
            "- Operating system: Linux x86_64\n- openSTL: 0.1.0 (ab12cd3)\n"
        )
        found = cf.parse_report("[Problem] It fails", text)
        self.assertEqual(found["source"], "details")
        self.assertEqual((found["input"], found["os"], found["solidify"]), ("stl", "linux", "0.1.0 (ab12cd3)"))

    def test_a_block_with_both_keys_keeps_the_first(self):
        text = "```solidify-report\nkind: feedback\nsolidify: 0.2.0\nopenstl: 0.1.0\n```\n"
        self.assertEqual(cf.parse_report("t", text)["solidify"], "0.2.0")

    def test_a_request_has_no_formats(self):
        text = (FIXTURES / "request.md").read_text(encoding="utf-8")
        record = cf.record_of_issue(issue(5, "[Request] Please add DXF input.", text))
        self.assertEqual((record["kind"], record["input"], record["output"], record["os"]), ("request", "", "", "macos"))
        self.assertEqual(record["system"], "macOS 14.4.1 (23E224), arm64")

    def test_carriage_returns_from_a_web_form_do_not_matter(self):
        text = (FIXTURES / "problem.md").read_text(encoding="utf-8").replace("\n", "\r\n")
        found = cf.parse_report("t", text)
        self.assertEqual((found["kind"], found["input"], found["output"]), ("problem", "stl", "step"))
        self.assertEqual(found["system"], "Windows 11 Pro 23H2 (build 22631.4460), x86_64")

    def test_a_block_edited_by_hand_is_read_too(self):
        # Capitals, spaces, a longer fence, a tilde fence, a name instead of a word.
        text = "```` solidify-report \nKind:  Problem \nINPUT : Binary STL\nOutput:   STEP (AP214)\nOS: Linux\nsystem: Ubuntu 24.04\n````\n"
        found = cf.parse_report("t", text)
        self.assertEqual((found["kind"], found["input"], found["output"], found["os"]), ("problem", "stl", "step", "linux"))
        tilde = "~~~solidify-report\nkind: feedback\nos: windows\n~~~\n"
        self.assertEqual(cf.parse_report("t", tilde)["kind"], "feedback")
        # A fence that is not closed by one as long goes on to the end.
        short = "````solidify-report\nkind: request\n```\nos: macos\n````\n"
        self.assertEqual(cf.parse_report("t", short)["os"], "macos")

    def test_the_first_block_wins_over_one_in_the_text_of_the_person(self):
        text = block(kind="problem", input="stl", output="step", os="windows") + (
            "\n### What happened\n\n```solidify-report\nkind: feedback\ninput: obj\nos: linux\n```\n"
        )
        found = cf.parse_report("t", text)
        self.assertEqual((found["kind"], found["input"], found["os"]), ("problem", "stl", "windows"))

    def test_a_value_with_a_fence_in_it_does_not_end_the_block(self):
        text = block(kind="problem", system="Linux ``` fake: yes", os="linux", input="ply")
        found = cf.parse_report("t", text)
        self.assertEqual((found["system"], found["input"]), ("Linux ``` fake: yes", "ply"))

    def test_without_the_block_the_details_are_read(self):
        text = (
            "### What happened\n\nIt fails.\n\n### Details\n\n- Input file type: 3MF (binary)\n"
            "- Output file type: STEP\n- Operating system: Windows 10 Home 2009 (build 19045.3399), x86_64\n"
            "- Solidify: 0.1.0 (ab12cd3)\n"
        )
        found = cf.parse_report("[Problem] It fails", text)
        self.assertEqual(found["source"], "details")
        self.assertEqual((found["kind"], found["input"], found["output"], found["os"]), ("problem", "3mf", "step", "windows"))
        self.assertEqual(found["solidify"], "0.1.0 (ab12cd3)")

    def test_without_both_the_title_or_the_labels_say_what_it_is(self):
        self.assertEqual(cf.parse_report("[Request] more", "no data")["kind"], "request")
        self.assertEqual(cf.parse_report("[Request] more", "no data")["source"], "title")
        self.assertEqual(cf.parse_report("[feedback] hi", "")["kind"], "feedback")
        by_label = cf.parse_report("crash", "no data", ["bug"])
        self.assertEqual((by_label["kind"], by_label["source"]), ("problem", "labels"))
        self.assertEqual(cf.parse_report("x", "", ["enhancement"])["kind"], "request")
        none = cf.parse_report("A title", "just text", [])
        self.assertEqual((none["kind"], none["source"], none["os"]), ("unknown", "none", "unknown"))

    def test_values_are_normalised_and_unknown_ones_are_other(self):
        for text, expected in [(".stl", "stl"), ("Binary STL", "stl"), ("ASCII stl file", "stl"), ("3MF", "3mf"),
                               ("model.obj", "obj"), ("PLY", "ply"), ("a DXF drawing", "other"), ("", "unknown")]:
            self.assertEqual(cf.normalise_input(text), expected, text)
        for text, expected in [("STEP", "step"), ("stp", "step"), (".step", "step"), ("none", "none"),
                               ("IGES", "other"), ("", "unknown")]:
            self.assertEqual(cf.normalise_output(text), expected, text)
        self.assertEqual(cf.normalise_os("", "Ubuntu 24.04.1 LTS, x86_64"), "linux")
        self.assertEqual(cf.normalise_os("", "macOS 14.4.1 (23E224), arm64"), "macos")
        self.assertEqual(cf.normalise_os("", "Windows 11 Pro"), "windows")
        self.assertEqual(cf.normalise_os("haiku", "Haiku R1"), "haiku")
        self.assertEqual(cf.normalise_os("", ""), "unknown")

    def test_the_text_of_another_language_is_no_problem(self):
        text = block(kind="problem", input="stl", output="step", os="linux") + "\n### What happened\n\n左側の穴が三角形のままです。\n"
        record = cf.record_of_issue(issue(9, "[Problem] 左側の穴が三角形のまま", text))
        self.assertEqual((record["kind"], record["input"]), ("problem", "stl"))
        self.assertEqual(record["title"], "[Problem] 左側の穴が三角形のまま")

    def test_the_templates_are_read_as_the_window_reads_its_own(self):
        for name, kind in (("bug_report.md", "problem"), ("feature_request.md", "request")):
            text = (ROOT / ".github" / "ISSUE_TEMPLATE" / name).read_text(encoding="utf-8")
            body = text.split("---", 2)[2]
            found = cf.parse_report("t", body)
            self.assertEqual((found["source"], found["kind"]), ("block", kind), name)
            self.assertIn("### Details", body)
            # The front matter names the kind of the title and the label.
            self.assertIn('title: "[%s] "' % kind.capitalize(), text)
            self.assertIn("labels: %s" % ("bug" if kind == "problem" else "enhancement"), text)
        config = (ROOT / ".github" / "ISSUE_TEMPLATE" / "config.yml").read_text(encoding="utf-8")
        self.assertIn("blank_issues_enabled: true", config)


class IssueTests(unittest.TestCase):
    def test_a_pull_request_is_skipped_and_a_null_body_is_empty(self):
        self.assertIsNone(cf.record_of_issue(issue(1, pull_request={"url": "x"})))
        record = cf.record_of_issue(issue(2, "A title", None))
        self.assertEqual((record["source"], record["kind"]), ("none", "unknown"))

    def test_the_row_of_an_issue(self):
        text = (FIXTURES / "problem.md").read_text(encoding="utf-8")
        record = cf.record_of_issue(issue(12, "[Problem] The bore", text, ["bug", "os: windows"], comments=3,
                                          created="2026-11-14T08:30:00Z"))
        self.assertEqual(record["number"], 12)
        self.assertEqual(record["created"], "2026-11-14")
        self.assertEqual(record["labels"], "bug, os: windows")
        self.assertEqual(record["comments"], 3)
        self.assertEqual(record["url"], "https://github.com/OrynDesign/Solidify/issues/12")
        closed = cf.record_of_issue(issue(13, state="closed", state_reason="not_planned"))
        self.assertEqual(closed["state"], "closed (not planned)")

    def test_the_shapes_that_gh_writes(self):
        one = issue(1)
        two = issue(2)
        three = issue(3)
        flat = json.dumps([one, two])
        for text in (
            flat,
            json.dumps([one]) + json.dumps([two]),               # --paginate: arrays one after another
            json.dumps([one]) + "\n" + json.dumps([two]) + "\n",
            json.dumps([[one], [two]]),                          # --slurp: an array of arrays
            json.dumps(one) + "\n" + json.dumps(two),            # JSON lines
            "﻿" + flat,
        ):
            self.assertEqual([item["number"] for item in cf.load_json_text(text)], [1, 2], text[:40])
        self.assertEqual(
            [item["number"] for item in cf.load_json_text(json.dumps([[one], [[two]]]) + json.dumps([three]))],
            [1, 2, 3],
        )
        self.assertEqual(cf.load_json_text("  \n"), [])


class OutputTests(unittest.TestCase):
    def sample(self):
        problem = (FIXTURES / "problem.md").read_text(encoding="utf-8")
        return [
            issue(1, "[Problem] The bore, with a \"quote\" and\nnewline | pipe", problem, ["bug"]),
            issue(2, "[Problem] Linux crash", block(kind="problem", input="3mf", output="step", os="linux",
                                                    system="Ubuntu 24.04, x86_64", model_attached="no"), ["bug", "needs-model"]),
            issue(3, "[Request] DXF", (FIXTURES / "request.md").read_text(encoding="utf-8"), ["enhancement"]),
            issue(4, "[Feedback] Nice", block(kind="feedback", os="windows"), ["feedback"]),
            issue(5, "Something without data", "just text"),
            issue(6, "[Problem] Closed one", block(kind="problem", input="stl", output="step", os="windows"),
                  ["bug"], state="closed", state_reason="completed"),
            issue(7, "A pull request", "", pull_request={"url": "x"}),
        ]

    def records(self):
        return [r for r in (cf.record_of_issue(i) for i in self.sample()) if r is not None]

    def test_the_csv_has_the_columns_and_one_row_each_and_survives_quotes_and_newlines(self):
        out = io.StringIO()
        cf.write_csv(self.records(), out)
        text = out.getvalue()
        self.assertTrue(text.startswith("﻿"))
        rows = list(csv.reader(io.StringIO(text.lstrip("﻿"))))
        self.assertEqual(tuple(rows[0]), cf.COLUMNS)
        self.assertEqual(len(rows), 7)  # the header and six issues, the pull request left out
        first = dict(zip(rows[0], rows[1]))
        self.assertEqual(first["title"], "[Problem] The bore, with a \"quote\" and\nnewline | pipe")
        self.assertEqual((first["kind"], first["input"], first["output"], first["os"]), ("problem", "stl", "step", "windows"))

    def test_the_digest_counts_and_lists(self):
        text = cf.digest(self.records(), today="2026-11-20")
        self.assertIn("Generated 2026-11-20 from 6 reports (6 issues, 0 files received).", text)
        self.assertIn("| problem | 2 | 1 | 3 |", text)
        self.assertIn("| request | 1 | 0 | 1 |", text)
        self.assertIn("| feedback | 1 | 0 | 1 |", text)
        self.assertIn("| unknown | 1 | 0 | 1 |", text)
        self.assertIn("| stl | step | 2 |", text)
        self.assertIn("| 3mf | step | 1 |", text)
        self.assertIn("| linux | 1 | 0 | 0 |", text)
        self.assertIn("| windows | 2 | 0 | 1 |", text)
        # The open problems, and no closed one among them.
        problems = text.split("## Open problems")[1].split("## Open requests")[0]
        self.assertIn("#1", problems)
        self.assertIn("#2", problems)
        self.assertNotIn("#6", problems)
        # A pipe in a title does not break the table.
        self.assertIn("newline \\| pipe", text)
        # To triage: the one with no data and no kind label; a problem with no model and no label.
        triage = text.split("## To triage")[1].split("## Not parsed")[0]
        self.assertIn("#5", triage)
        self.assertIn("no report data", triage)
        self.assertNotIn("#2", triage)  # it has `needs-model`
        self.assertNotIn("#4", triage)  # feedback with its data needs nothing
        parsed = text.split("## Not parsed")[1]
        self.assertIn("#5", parsed)
        self.assertNotIn("#1", parsed)

    def test_an_empty_list_says_so(self):
        text = cf.digest([], today="2026-11-20")
        self.assertIn("from 0 reports", text)
        self.assertEqual(text.count("None."), 3)
        self.assertEqual(text.count("Nothing."), 2)

    def test_reports_that_came_by_mail_are_read_from_zips_and_files(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            report = (FIXTURES / "problem.md").read_text(encoding="utf-8")
            with zipfile.ZipFile(str(folder / "one.zip"), "w") as archive:
                archive.writestr("report.md", report)
                archive.writestr("model.stl", b"solid x\n")
            (folder / "two.md").write_text((FIXTURES / "request.md").read_text(encoding="utf-8"), encoding="utf-8")
            (folder / "notes.txt").write_text("ignored", encoding="utf-8")
            (folder / "broken.zip").write_bytes(b"not a zip")
            records = cf.records_of_reports(folder)
        self.assertEqual([r["url"] for r in records], ["one.zip", "two.md"])
        self.assertEqual([(r["kind"], r["state"]) for r in records], [("problem", "received"), ("request", "received")])
        self.assertEqual(records[0]["input"], "stl")
        text = cf.digest(records, today="2026-11-20")
        self.assertIn("2 files received", text)
        self.assertIn("one.zip", text)


class CommandLineTests(unittest.TestCase):
    def run_main(self, argv, **keywords):
        out = io.StringIO()
        status = cf.main(argv, stdout=out, **keywords)
        return status, out.getvalue()

    def test_a_file_gives_a_csv_and_a_digest(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            problem = (FIXTURES / "problem.md").read_text(encoding="utf-8")
            data = [issue(1, "[Problem] The bore", problem, ["bug"]), issue(2, "old", "", created="2026-01-01T00:00:00Z"),
                    issue(3, "closed", block(kind="problem"), state="closed")]
            (folder / "issues.json").write_text(json.dumps(data[:2]) + json.dumps(data[2:]), encoding="utf-8")
            status, printed = self.run_main(
                ["--issues", str(folder / "issues.json"), "--csv", str(folder / "d.csv"), "--md", str(folder / "d.md"),
                 "--since", "2026-06-01"])
            self.assertEqual((status, printed), (0, ""))
            rows = list(csv.reader(io.StringIO((folder / "d.csv").read_text(encoding="utf-8").lstrip("﻿"))))
            self.assertEqual([row[0] for row in rows[1:]], ["1", "3"])  # the old one is left out
            self.assertIn("# Solidify feedback digest", (folder / "d.md").read_text(encoding="utf-8"))
            # Only the open ones.
            status, printed = self.run_main(["--issues", str(folder / "issues.json"), "--state", "open"])
            self.assertEqual(status, 0)
            self.assertIn("from 2 reports", printed)
            status, printed = self.run_main(["--issues", str(folder / "issues.json"), "--state", "closed"])
            self.assertIn("from 1 reports", printed)

    def test_standard_input_and_the_csv_on_the_standard_output(self):
        stdin = io.StringIO(json.dumps([issue(1, "[Request] a", block(kind="request", os="linux"))]))
        status, printed = self.run_main(["--issues", "-", "--csv", "-"], stdin=stdin)
        self.assertEqual(status, 0)
        self.assertTrue(printed.startswith("﻿number,created,state,kind"))
        self.assertNotIn("# Solidify feedback digest", printed)

    def test_a_wrong_date_is_refused(self):
        with self.assertRaises(SystemExit):
            cf.main(["--since", "yesterday"], stdout=io.StringIO())


class FakeResponse(object):
    def __init__(self, data):
        self.data = data

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False

    def read(self):
        return json.dumps(self.data).encode("utf-8")


class ApiTests(unittest.TestCase):
    """The API is read through a fake `urlopen`: nothing here reaches the network."""

    def test_pages_are_followed_until_a_short_one_and_no_token_is_sent(self):
        seen = []
        pages = {1: [issue(n) for n in range(1, 101)], 2: [issue(101)]}

        def opener(request, timeout):
            seen.append(request)
            page = int(request.full_url.rsplit("page=", 1)[1])
            return FakeResponse(pages[page])

        issues = cf.fetch_issues("OrynDesign/Solidify", "all", 10, opener)
        self.assertEqual(len(issues), 101)
        self.assertEqual(len(seen), 2)
        self.assertIn("/repos/OrynDesign/Solidify/issues?state=all&per_page=100&page=1", seen[0].full_url)
        for request in seen:
            names = [name.lower() for name in request.headers]
            self.assertNotIn("authorization", names)
        # The cap on pages.
        full = lambda request, timeout: FakeResponse([issue(1)] * 100)
        self.assertEqual(len(cf.fetch_issues("a/b", "open", 3, full)), 300)

    def test_a_private_repository_and_the_rate_limit_say_what_to_do(self):
        def refuse(code, headers=None):
            def opener(request, timeout):
                raise urllib.error.HTTPError(request.full_url, code, "x", headers or {}, None)
            return opener

        with self.assertRaises(SystemExit) as caught:
            cf.fetch_issues("OrynDesign/Solidify", "all", 1, refuse(404))
        self.assertIn("gh api --paginate repos/OrynDesign/Solidify/issues", str(caught.exception))
        self.assertIn("never uses one", str(caught.exception))
        with self.assertRaises(SystemExit) as caught:
            cf.fetch_issues("a/b", "all", 1, refuse(403, {"X-RateLimit-Reset": "1794388087"}))
        self.assertIn("60 an hour", str(caught.exception))
        self.assertIn("2026-11-11 09:08:07 UTC", str(caught.exception))

    def test_the_api_is_used_only_when_no_file_is_given(self):
        calls = []

        def opener(request, timeout):
            calls.append(request.full_url)
            return FakeResponse([issue(1, "[Request] a", block(kind="request"))])

        with tempfile.TemporaryDirectory() as folder:
            status = cf.main(["--md", str(Path(folder) / "digest.md")], opener=opener, stdout=io.StringIO())
        self.assertEqual((status, len(calls)), (0, 1))


class RawResponse(object):
    """An answer with bytes of its own (not what a GitHub says: a proxy, a login page)."""

    def __init__(self, data):
        self.data = data

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False

    def read(self):
        return self.data


class HostileTextTests(unittest.TestCase):
    """What anybody can write in an issue, and what a shell can do to the file that holds it."""

    def test_a_cell_that_starts_like_a_formula_gets_an_apostrophe(self):
        starts = ["=HYPERLINK(\"http://x\",\"y\")", "+cmd|' /C calc'!A0", "-2+3", "@SUM(1,1)", "\tTAB", "\rCR"]
        records = [cf.record_of_issue(issue(n, title)) for n, title in enumerate(starts, 1)]
        out = io.StringIO()
        cf.write_csv(records, out)
        rows = list(csv.reader(io.StringIO(out.getvalue().lstrip("\ufeff"))))
        titles = [row[cf.COLUMNS.index("title")] for row in rows[1:]]
        for wanted, found in zip(starts, titles):
            self.assertEqual(found, "'" + wanted.replace("\r", "\n"), wanted)
            self.assertNotIn(found[:1], "=+-@\t\r")
        # Every column is looked after, not only the title: the system line, the version, the
        # language and the labels come from the same hands.
        body = block(kind="problem", system="=1+1", solidify="@x", os="+y", language="-z")
        record = cf.record_of_issue(issue(9, "[Problem] a", body, ["=label"]))
        out = io.StringIO()
        cf.write_csv([record], out)
        row = list(csv.reader(io.StringIO(out.getvalue().lstrip("\ufeff"))))[1]
        for column in ("system", "solidify", "language", "labels"):
            self.assertTrue(row[cf.COLUMNS.index(column)].startswith("'"), column)
        # Text that does not start like one is not touched, and a number stays a number.
        plain = cf.record_of_issue(issue(10, "A title with = and - inside", labels=["bug"]))
        out = io.StringIO()
        cf.write_csv([plain], out)
        row = list(csv.reader(io.StringIO(out.getvalue().lstrip("\ufeff"))))[1]
        self.assertEqual((row[0], row[cf.COLUMNS.index("title")]), ("10", "A title with = and - inside"))

    def test_carriage_returns_of_a_web_form_become_line_feeds_in_a_cell(self):
        record = cf.record_of_issue(issue(1, "first\r\nsecond\rthird"))
        out = io.StringIO()
        cf.write_csv([record], out)
        self.assertNotIn("\r", out.getvalue())
        row = list(csv.reader(io.StringIO(out.getvalue().lstrip("\ufeff"))))[1]
        self.assertEqual(row[cf.COLUMNS.index("title")], "first\nsecond\nthird")

    def test_a_file_that_windows_powershell_wrote_is_read(self):
        data = [issue(1, "[Request] caf\u00e9 \u5de6", block(kind="request", os="linux"))]
        text = json.dumps(data, ensure_ascii=False)
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            # `gh api ... > issues.json` in Windows PowerShell 5.1: UTF-16 with a byte order mark.
            (folder / "le.json").write_bytes(text.encode("utf-16"))
            (folder / "be.json").write_bytes(b"\xfe\xff" + text.encode("utf-16-be"))
            (folder / "bom.json").write_bytes(b"\xef\xbb\xbf" + text.encode("utf-8"))
            (folder / "plain.json").write_bytes(text.encode("utf-8"))
            for name in ("le.json", "be.json", "bom.json", "plain.json"):
                args = cf.argparse.Namespace(issues=[str(folder / name)], reports=None, state="all", since=None,
                                             repo="a/b", max_pages=1)
                records = cf.collect(args)
                self.assertEqual([r["title"] for r in records], ["[Request] caf\u00e9 \u5de6"], name)

    def test_a_redirected_standard_output_that_cannot_hold_a_letter_gets_utf8_bytes(self):
        data = [issue(1, "[Problem] \u5de6\u5074 caf\u00e9", block(kind="problem", input="stl", output="step",
                                                                os="linux"))]
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "issues.json"
            path.write_text(json.dumps(data), encoding="utf-8")
            for encoding in ("ascii", "cp1252"):
                raw = io.BytesIO()
                stream = io.TextIOWrapper(raw, encoding=encoding)
                stream.write("before\n")
                self.assertEqual(cf.main(["--issues", str(path)], stdout=stream), 0)
                stream.flush()
                written = raw.getvalue()
                self.assertTrue(written.startswith(b"before\n"), encoding)
                self.assertIn("\u5de6\u5074 caf\u00e9".encode("utf-8"), written, encoding)
                # The same for the CSV on the standard output (its first character is a BOM).
                raw = io.BytesIO()
                stream = io.TextIOWrapper(raw, encoding=encoding)
                self.assertEqual(cf.main(["--issues", str(path), "--csv", "-"], stdout=stream), 0)
                stream.flush()
                self.assertTrue(raw.getvalue().startswith(b"\xef\xbb\xbfnumber,"), encoding)

    def test_what_is_not_text_does_not_break_a_row(self):
        odd = [
            {"number": 1, "title": None, "body": 5, "labels": [{"name": None}, 3, None, "bug"], "state": "open",
             "created_at": 20261113, "comments": None},
            {"number": "7", "title": ["a", "list"], "body": {"x": 1}, "labels": "bug", "state": None},
            {"number": 3, "title": "ok", "body": None, "labels": None},
            {"number": 2.5, "title": True},
            {},
        ]
        records = [cf.record_of_issue(item) for item in odd]
        self.assertTrue(all(record is not None for record in records))
        self.assertEqual(records[0]["labels"], ", 3, , bug")
        self.assertEqual(records[0]["title"], "")
        self.assertEqual(records[1]["number"], "7")
        # They sort and print together (a number that is not a number goes with the rest).
        args = cf.argparse.Namespace(issues=None, reports=None, state="all", since=None)
        out = io.StringIO()
        cf.write_csv(records, out)
        self.assertIn("number,created", out.getvalue())
        cf.digest(records, today="2026-11-20")

    def test_an_answer_of_github_that_is_not_an_issue_is_not_a_report(self):
        for answer in (
            {"message": "API rate limit exceeded for 1.2.3.4.", "documentation_url": "https://docs.github.com"},
            {"message": "Not Found", "status": "404"},
        ):
            with self.assertRaises(SystemExit) as caught:
                cf.load_json_text(json.dumps(answer))
            self.assertIn("not an issue", str(caught.exception))
            self.assertIn(answer["message"][:20], str(caught.exception))
        # An issue that happens to have a message is one (it has a number).
        self.assertEqual(len(cf.load_json_text(json.dumps([issue(1, message="x")]))), 1)


class NetworkTests(unittest.TestCase):
    def test_a_network_that_is_down_or_slow_or_in_the_way_says_so(self):
        def raising(error):
            def opener(request, timeout):
                raise error
            return opener

        for error in (urllib.error.URLError("Name or service not known"), socket.timeout("timed out"),
                      ConnectionResetError("reset")):
            with self.assertRaises(SystemExit) as caught:
                cf.fetch_issues("a/b", "all", 1, raising(error))
            self.assertIn("could not be reached", str(caught.exception))
            self.assertIn("gh api --paginate repos/a/b/issues", str(caught.exception))
        html = lambda request, timeout: RawResponse(b"<html>Sign in</html>")
        with self.assertRaises(SystemExit) as caught:
            cf.fetch_issues("a/b", "all", 1, html)
        self.assertIn("not JSON", str(caught.exception))
        error_object = lambda request, timeout: FakeResponse({"message": "Bad credentials"})
        with self.assertRaises(SystemExit) as caught:
            cf.fetch_issues("a/b", "all", 1, error_object)
        self.assertIn("not a list of issues", str(caught.exception))

    def test_a_403_is_the_limit_only_when_it_says_so(self):
        def refuse(code, headers):
            def opener(request, timeout):
                raise urllib.error.HTTPError(request.full_url, code, "x", headers, None)
            return opener

        def said(code, headers):
            with self.assertRaises(SystemExit) as caught:
                cf.fetch_issues("a/b", "all", 1, refuse(code, headers))
            return str(caught.exception)

        self.assertIn("60 an hour", said(403, {"X-RateLimit-Remaining": "0", "X-RateLimit-Reset": "1794388087"}))
        self.assertIn("60 an hour", said(429, {}))
        other = said(403, {"X-RateLimit-Remaining": "37"})
        self.assertNotIn("60 an hour", other)
        self.assertIn("HTTP 403", other)
        self.assertNotIn("60 an hour", said(403, {}))
        self.assertEqual(said(500, {}), "GitHub answered HTTP 500.")

    def test_a_cap_of_pages_that_may_hide_issues_is_said(self):
        full = lambda request, timeout: FakeResponse([issue(1)] * 100)
        warnings = []
        self.assertEqual(len(cf.fetch_issues("a/b", "all", 3, full, warnings)), 300)
        self.assertEqual(len(warnings), 1)
        self.assertIn("first 300 issues", warnings[0])
        self.assertIn("--max-pages 3", warnings[0])
        # A short page ends it: nothing is hidden, nothing is said.
        short = lambda request, timeout: FakeResponse([issue(1)] * 7)
        warnings = []
        cf.fetch_issues("a/b", "all", 3, short, warnings)
        self.assertEqual(warnings, [])
        # The digest and the standard error carry it.
        args = cf.argparse.Namespace(issues=None, reports=None, state="all", since=None, repo="a/b", max_pages=2)
        records = cf.collect(args, opener=full)
        self.assertEqual(len(records.warnings), 1)
        self.assertIn("**Warning:** Only the first 200 issues", cf.digest(records, today="2026-11-20"))
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            cf.main(["--max-pages", "1"], opener=full, stdout=io.StringIO())
        self.assertIn("Warning: Only the first 100 issues", err.getvalue())


class ReportFileTests(unittest.TestCase):
    def test_a_zip_that_is_too_big_or_locked_and_a_folder_with_a_name_of_a_file_are_left_out(self):
        report = (FIXTURES / "problem.md").read_text(encoding="utf-8")
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            with zipfile.ZipFile(str(folder / "good.zip"), "w") as archive:
                archive.writestr("report.md", report)
            with zipfile.ZipFile(str(folder / "big.zip"), "w", zipfile.ZIP_DEFLATED) as archive:
                archive.writestr("report.md", "x" * 5000)
            with zipfile.ZipFile(str(folder / "locked.zip"), "w") as archive:
                archive.writestr("report.md", report)
            data = bytearray((folder / "locked.zip").read_bytes())
            data[6] |= 1                                  # the local header: encrypted
            data[data.find(b"PK\x01\x02") + 8] |= 1       # the central directory too
            (folder / "locked.zip").write_bytes(bytes(data))
            (folder / "dir.md").mkdir()
            (folder / "dir.zip").mkdir()
            (folder / "huge.md").write_bytes(b"x" * 5000)
            before = cf.MAX_REPORT_BYTES
            cf.MAX_REPORT_BYTES = 3000
            try:
                records = cf.records_of_reports(folder)
            finally:
                cf.MAX_REPORT_BYTES = before
        # The good one; the big zip is not read; the locked one and the folders do not crash it;
        # a file over the limit is read only as far as the limit (and tells nothing).
        names = [r["url"] for r in records]
        self.assertIn("good.zip", names)
        self.assertNotIn("big.zip", names)
        self.assertNotIn("locked.zip", names)
        self.assertNotIn("dir.md", names)
        self.assertNotIn("dir.zip", names)
        self.assertEqual(records[names.index("good.zip")]["kind"], "problem")


class NormaliseTests(unittest.TestCase):
    def test_arch_is_a_system_and_aarch64_is_a_processor(self):
        for system, wanted in (
            ("Arch Linux, x86_64", "linux"),
            ("Arch, x86_64", "linux"),
            ("Manjaro 24, x86_64", "linux"),
            ("Ubuntu 24.04, aarch64", "linux"),
            ("Windows 11 Pro (build 22631.4460), aarch64", "windows"),
            ("macOS 14.4.1 (23E224), aarch64", "macos"),
            ("Something unknown, aarch64", "unknown"),
            ("Apple M1, arm64", "unknown"),
        ):
            self.assertEqual(cf.normalise_os("", system), wanted, system)
        self.assertEqual(cf.normalise_os("linux", ""), "linux")
        self.assertEqual(cf.normalise_os("", ""), "unknown")


class OutputFileTests(unittest.TestCase):
    def prepare(self, folder):
        path = folder / "issues.json"
        path.write_text(json.dumps([issue(1, "[Request] a", block(kind="request", os="linux"))]), encoding="utf-8")
        return path

    def test_an_input_is_never_written_over_and_a_file_that_exists_only_with_force(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            issues = self.prepare(folder)
            original = issues.read_text(encoding="utf-8")
            for flag in ("--csv", "--md"):
                for force in ([], ["--force"]):
                    with self.assertRaises(SystemExit) as caught:
                        cf.main(["--issues", str(issues), flag, str(issues)] + force, stdout=io.StringIO())
                    self.assertIn("is read", str(caught.exception))
                    self.assertEqual(issues.read_text(encoding="utf-8"), original)
            # The same file by another name (a folder and `..`).
            (folder / "sub").mkdir()
            with self.assertRaises(SystemExit):
                cf.main(["--issues", str(issues), "--md", str(folder / "sub" / ".." / "issues.json"), "--force"],
                        stdout=io.StringIO())
            self.assertEqual(issues.read_text(encoding="utf-8"), original)
            # A file that exists is not replaced without --force, and is with it.
            (folder / "d.csv").write_text("precious", encoding="utf-8")
            with self.assertRaises(SystemExit) as caught:
                cf.main(["--issues", str(issues), "--csv", str(folder / "d.csv")], stdout=io.StringIO())
            self.assertIn("--force", str(caught.exception))
            self.assertEqual((folder / "d.csv").read_text(encoding="utf-8"), "precious")
            self.assertEqual(cf.main(["--issues", str(issues), "--csv", str(folder / "d.csv"), "--force"],
                                     stdout=io.StringIO()), 0)
            self.assertIn("number,created", (folder / "d.csv").read_text(encoding="utf-8"))
            # A new file needs nothing; both outputs may not be one file; a folder is no file.
            self.assertEqual(cf.main(["--issues", str(issues), "--md", str(folder / "new.md")], stdout=io.StringIO()), 0)
            with self.assertRaises(SystemExit):
                cf.main(["--issues", str(issues), "--csv", str(folder / "x"), "--md", str(folder / "x")],
                        stdout=io.StringIO())
            with self.assertRaises(SystemExit) as caught:
                cf.main(["--issues", str(issues), "--md", str(folder / "sub"), "--force"], stdout=io.StringIO())
            self.assertIn("folder", str(caught.exception))
            # The standard output is always free.
            self.assertEqual(cf.main(["--issues", str(issues), "--csv", "-"], stdout=io.StringIO()), 0)

    def test_the_digest_is_not_written_into_the_folder_of_reports(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            (folder / "one.md").write_text((FIXTURES / "request.md").read_text(encoding="utf-8"), encoding="utf-8")
            with self.assertRaises(SystemExit) as caught:
                cf.main(["--reports", str(folder), "--md", str(folder / "digest.md")], stdout=io.StringIO())
            self.assertIn("folder of --reports", str(caught.exception))
            self.assertFalse((folder / "digest.md").exists())
            out = folder.parent / (folder.name + "-digest.md")
            try:
                self.assertEqual(cf.main(["--reports", str(folder), "--md", str(out)], stdout=io.StringIO()), 0)
            finally:
                if out.exists():
                    out.unlink()


if __name__ == "__main__":
    unittest.main()
