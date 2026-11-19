#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.
"""Writes THIRD-PARTY-NOTICES.txt, the licence texts of the code and fonts inside Solidify, and
the table of licences of doc/licensing.md.

The binaries of Solidify contain code of other people (the Rust crates the program is built with)
and fonts. Most of their licences ask for their text, and for the copyright line of their authors,
to travel with the binary. This script reads what Cargo knows (`cargo metadata`), takes the crates
that end up in the program, finds the licence files in the source of each crate (the Cargo
registry, which a build has already downloaded), and writes them once each, with the list of the
crates that carry that text, followed by the licences of the fonts embedded in the window.

Which crates: those reached from the four crates of the workspace through normal dependencies
(`[dependencies]` and the target-specific ones, for the targets that were asked for), leaving out
what only exists at build time (build scripts, procedural macros and what only they need). The
result is an upper bound: it is what Cargo resolves, and a crate whose code is cut out of the
program by a `cfg` is still listed.

Usage (Python 3.6 or later, standard library only):

    python3 scripts/make_third_party_notices.py [--metadata FILE...] [--out FILE] [--table FILE]
                                                [--check]

    --metadata FILE   the output of `cargo metadata --format-version 1 --filter-platform T`, one
                      file for each target T (several files after the one option). Without it the
                      script runs `cargo metadata` itself for the five targets of the project
                      (Windows msvc and gnu, macOS Apple silicon and Intel, Linux), which needs the
                      crates in the registry (a build, or `cargo fetch`, has put them there). On a
                      shared machine run cargo through its wrapper and pass what it wrote here.
    --out FILE        where the notices go (default: dist/THIRD-PARTY-NOTICES.txt, in the folder
                      that Git ignores: the file is made for a package, not committed)
    --table FILE      also write the table of licences for doc/licensing.md (markdown)
    --check           write nothing; exit 1 if --out is not what the script would write now

The text it writes does not change with the date or the machine. The verdicts of the table
follow the license list of the Free Software Foundation (https://www.gnu.org/licenses/license-list.html);
they are a first sort for a lawyer, not legal advice.
"""

import argparse
import glob
import hashlib
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

TARGETS = (
    "x86_64-pc-windows-msvc",
    "x86_64-pc-windows-gnu",
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-unknown-linux-gnu",
)

# The files of a package that are licence texts (case does not matter), and the extra ones of
# crates that keep them somewhere else.
LICENCE_FILE = re.compile(r"^(licen[cs]e|copying|unlicense|notice|copyright)", re.I)
EXTRA_FILES = {"epaint_default_fonts": ["fonts/*.txt"]}

# What a crate embeds without shipping the text for it (said in the notices when the crate is in).
EMBEDDED_NOTES = {
    "sctk-adwaita": (
        "The crate sctk-adwaita (Linux only) embeds the font Cantarell. The crate says that it is\n"
        "under the SIL Open Font License 1.1 and ships no text for it: the licence of the fonts\n"
        "above is the same one, with another copyright line that the crate does not give."
    ),
}

# The fonts of the window itself (their texts are in the repository).
OWN_FONTS = [
    (
        "Open Sans (Regular and SemiBold subsets)",
        "crates/solidify-gui/assets/fonts/OFL-OpenSans.txt",
    ),
    (
        "Noto Sans SC and Noto Sans JP (subsets)",
        "crates/solidify-gui/assets/fonts/OFL.txt",
    ),
]

# What is known of each licence: (rank, reason). Rank 0 is clearly compatible with
# GPL-3.0-or-later, 1 is unclear (for the lawyer), 2 is incompatible.
OK, UNCLEAR, NOT_OK = 0, 1, 2
VERDICT_NAME = {OK: "compatible", UNCLEAR: "unclear", NOT_OK: "incompatible"}
ATOMS = {
    "MIT": (OK, "permissive (Expat/X11 type); the FSF lists it as compatible with the GPL"),
    "Apache-2.0": (
        OK,
        "the FSF lists it as compatible with GPL version 3 (not with version 2): fine for "
        "GPL-3.0-or-later",
    ),
    "Apache-2.0 WITH LLVM-exception": (OK, "Apache-2.0 with an exception for compiled code"),
    "BSD-2-Clause": (OK, "permissive; the FSF lists it as compatible with the GPL"),
    "BSD-3-Clause": (OK, "permissive; the FSF lists it as compatible with the GPL"),
    "ISC": (OK, "permissive; the FSF lists it as compatible with the GPL"),
    "Zlib": (OK, "permissive; the FSF lists it as compatible with the GPL"),
    "BSL-1.0": (OK, "Boost licence: permissive; the FSF lists it as compatible with the GPL"),
    "Unicode-3.0": (
        OK,
        "Unicode licence v3, for data and code: permissive, compatible with all versions of the "
        "GPL (the FSF)",
    ),
    "Unlicense": (OK, "public domain dedication; the FSF lists it as compatible with the GPL"),
    "CC0-1.0": (
        OK,
        "public domain dedication; the FSF lists it as compatible with the GPL, and notes that for "
        "software it grants no patent licence",
    ),
    "0BSD": (OK, "permissive, no conditions"),
    "OFL-1.1": (
        UNCLEAR,
        "SIL Open Font License 1.1, a licence for fonts (the FSF: a free copyleft licence for "
        "fonts, no statement on the GPL); fonts may be embedded in software of any licence if "
        "the fonts stay under the OFL",
    ),
    "Ubuntu-font-1.0": (
        UNCLEAR,
        "Ubuntu Font Licence 1.0: fonts may be bundled and embedded but must stay under this "
        "licence; the FSF list does not cover it",
    ),
    "GPL-2.0-only": (
        NOT_OK,
        "GPL version 2 only is not compatible with GPL version 3 (usable here only when the "
        "crate offers another licence with OR)",
    ),
}


def tokens(expression):
    return re.findall(r"\(|\)|[A-Za-z0-9.+\-]+|/", expression)


def parse(expression):
    """An SPDX expression as a tree: ("atom", name), ("or", [..]) or ("and", [..]). The old
    `A/B` of crates.io means `A OR B`."""
    toks = tokens(expression.replace("/", " / "))
    pos = [0]

    def peek():
        return toks[pos[0]] if pos[0] < len(toks) else None

    def take():
        pos[0] += 1
        return toks[pos[0] - 1]

    def atom():
        tok = take()
        if tok == "(":
            node = alternatives()
            take()  # ")"
            return node
        name = tok
        if peek() == "WITH":
            take()
            name += " WITH " + take()
        return ("atom", name)

    def conjunction():
        parts = [atom()]
        while peek() == "AND":
            take()
            parts.append(atom())
        return parts[0] if len(parts) == 1 else ("and", parts)

    def alternatives():
        parts = [conjunction()]
        while peek() in ("OR", "/"):
            take()
            parts.append(conjunction())
        return parts[0] if len(parts) == 1 else ("or", parts)

    return alternatives()


def judge(node):
    """(rank, used under, reasons) for a tree: an OR takes the best option (and says which), an
    AND the worst of its parts."""
    kind = node[0]
    if kind == "atom":
        rank, why = ATOMS.get(node[1], (UNCLEAR, "a licence this script does not know"))
        return rank, node[1], [(node[1], why)]
    results = [judge(part) for part in node[1]]
    if kind == "or":
        best = min(range(len(results)), key=lambda i: (results[i][0], i))
        rank, used, _ = results[best]
        reasons = []
        for r in results:
            reasons.extend(r[2])
        return rank, used, reasons
    rank = max(r[0] for r in results)
    used = " AND ".join(r[1] for r in results)
    reasons = []
    for r in results:
        reasons.extend(r[2])
    return rank, used, reasons


def load_metadata(paths):
    out = []
    for path in paths:
        with open(path, encoding="utf-8") as f:
            out.append((os.path.splitext(os.path.basename(path))[0], json.load(f)))
    return out


def run_metadata():
    out = []
    cargo = os.environ.get("CARGO", "cargo")
    for target in TARGETS:
        done = subprocess.run(
            [cargo, "metadata", "--format-version", "1", "--filter-platform", target],
            cwd=ROOT,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        if done.returncode != 0:
            raise SystemExit(
                "cargo metadata for %s failed (are the crates in the registry? try `cargo fetch`):\n%s"
                % (target, done.stderr.decode("utf-8", "replace"))
            )
        out.append((target, json.loads(done.stdout.decode("utf-8"))))
    return out


def shipped(metadata):
    """The packages that end up in the program for some target, by id, and for each the
    targets that have it. Build-time crates and procedural macros are left out."""
    packages = {}
    where = {}
    for label, meta in metadata:
        by_id = {p["id"]: p for p in meta["packages"]}
        packages.update(by_id)
        members = set(meta["workspace_members"])
        nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}

        def procedural(pid):
            return any("proc-macro" in t["kind"] for t in by_id[pid]["targets"])

        seen = set()
        todo = list(members)
        while todo:
            pid = todo.pop()
            if pid in seen:
                continue
            seen.add(pid)
            for dep in nodes[pid]["deps"]:
                normal = any(k["kind"] is None for k in dep["dep_kinds"])
                if normal and not procedural(dep["pkg"]):
                    todo.append(dep["pkg"])
        for pid in seen - members:
            where.setdefault(pid, []).append(label)
    return {pid: packages[pid] for pid in where}, where


def label(package):
    return "%s %s" % (package["name"], package["version"])


def licence_files(package):
    directory = os.path.dirname(package["manifest_path"])
    if not os.path.isdir(directory):
        raise SystemExit("the source of %s is not on this machine: %s" % (label(package), directory))
    found = []
    for name in sorted(os.listdir(directory)):
        path = os.path.join(directory, name)
        if LICENCE_FILE.match(name) and os.path.isfile(path):
            found.append(path)
    for pattern in EXTRA_FILES.get(package["name"], []):
        found.extend(sorted(glob.glob(os.path.join(directory, pattern))))
    return found


def normal_text(path):
    with open(path, "rb") as f:
        text = f.read().decode("utf-8", "replace")
    lines = [line.rstrip() for line in text.replace("\r\n", "\n").replace("\r", "\n").split("\n")]
    while lines and not lines[-1]:
        lines.pop()
    while lines and not lines[0]:
        lines.pop(0)
    return "\n".join(lines) + "\n"


def wrap(items, width=100, indent="  "):
    lines, line = [], indent
    for item in items:
        piece = item + ", "
        if len(line) + len(piece) > width and line.strip():
            lines.append(line.rstrip())
            line = indent
        line += piece
    lines.append(line.rstrip().rstrip(","))
    return "\n".join(lines)


def notices(metadata):
    crates, where = shipped(metadata)
    texts = {}  # hash -> [text, [labels]]
    without = []
    for pid in sorted(crates, key=lambda i: (crates[i]["name"], crates[i]["version"])):
        package = crates[pid]
        files = licence_files(package)
        if not files:
            without.append(package)
        for path in files:
            text = normal_text(path)
            key = hashlib.sha256(text.encode("utf-8")).hexdigest()
            entry = texts.setdefault(key, [text, []])
            if label(package) not in entry[1]:
                entry[1].append(label(package))
    fonts = []
    for name, rel in OWN_FONTS:
        fonts.append((name, normal_text(os.path.join(ROOT, rel))))

    rule = "=" * 78
    out = []
    out.append("THIRD-PARTY NOTICES OF Solidify")
    out.append("")
    out.append(
        "Solidify is free software under the GNU General Public License, version 3 or (at your\n"
        "option) any later version (see LICENSE and NOTICE). The program contains code and fonts\n"
        "of other people, under the licences below. Each text is given once, with the crates\n"
        "that carry it; where a crate offers a choice of licences, the texts of all the options\n"
        "are given. The models in samples/ are not part of the program and are not listed."
    )
    out.append("")
    out.append("%d crates, from the dependency graph of %d targets: %s." % (
        len(crates), len(metadata), ", ".join(l for l, _ in metadata)))
    out.append("")
    out.append(rule)
    out.append("FONTS EMBEDDED IN THE WINDOW")
    out.append(rule)
    for name, text in fonts:
        out.append("")
        out.append(name)
        out.append("-" * len(name))
        out.append(text.rstrip("\n"))
    out.append("")
    out.append(
        "The fonts of the egui toolkit (Ubuntu Light, Hack, Noto Emoji, emoji-icon-font) are in the\n"
        "crate epaint_default_fonts, whose texts are below."
    )
    for package in crates.values():
        if package["name"] in EMBEDDED_NOTES:
            out.append("")
            out.append(EMBEDDED_NOTES[package["name"]])
    if without:
        out.append("")
        out.append(rule)
        out.append("CRATES THAT SHIP NO LICENCE FILE")
        out.append(rule)
        out.append("")
        out.append(
            "The package of these crates holds no licence text; the licence is the one that\n"
            "their Cargo.toml names, and the copyright is their authors'."
        )
        for package in without:
            authors = ", ".join(package.get("authors") or []) or "no author named"
            out.append("")
            out.append("%s: %s (%s)" % (label(package), package.get("license") or "no licence named", authors))
    for text, names in sorted(texts.values(), key=lambda e: (-len(e[1]), e[0])):
        out.append("")
        out.append(rule)
        out.append("The licence text carried by %d crate%s:" % (len(names), "" if len(names) == 1 else "s"))
        out.append(wrap(sorted(names)))
        out.append(rule)
        out.append("")
        out.append(text.rstrip("\n"))
    out.append("")
    return "\n".join(out)


def table(metadata):
    """The markdown table of licences for doc/licensing.md: one row for each licence expression,
    with the verdict, the reason and the crates."""
    crates, where = shipped(metadata)
    rows = {}
    for package in crates.values():
        rows.setdefault(package.get("license") or "(none)", []).append(label(package))
    out = [
        "| Licence expression | Crates | Verdict | Used under, and why | The crates |",
        "|---|---|---|---|---|",
    ]
    order = []
    for expression, names in rows.items():
        node = parse(expression) if expression != "(none)" else ("atom", "(none)")
        rank, used, reasons = judge(node)
        order.append((-rank, -len(names), expression, names, rank, used, reasons))
    for _, _, expression, names, rank, used, reasons in sorted(order):
        seen = []
        unused = []
        for atom, why in reasons:
            if atom in used.split(" AND "):
                if why not in seen:
                    seen.append(why)
            elif atom not in unused:
                unused.append(atom)
        if unused:
            seen.append("options not used: " + ", ".join(unused))
        out.append(
            "| `%s` | %d | **%s** | %s: %s | %s |"
            % (
                expression,
                len(names),
                VERDICT_NAME[rank],
                used,
                "; ".join(seen),
                ", ".join(sorted(names)),
            )
        )
    return "\n".join(out) + "\n"


def main(argv=None):
    parser = argparse.ArgumentParser(description="Write THIRD-PARTY-NOTICES.txt (see the top of the script).")
    parser.add_argument("--metadata", nargs="+", default=[], metavar="FILE")
    parser.add_argument("--out", default=os.path.join(ROOT, "dist", "THIRD-PARTY-NOTICES.txt"))
    parser.add_argument("--table", metavar="FILE")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args(argv)
    metadata = load_metadata(args.metadata) if args.metadata else run_metadata()
    text = notices(metadata)
    if args.check:
        try:
            with open(args.out, encoding="utf-8") as f:
                same = f.read() == text
        except OSError:
            same = False
        print("%s is %s" % (args.out, "up to date" if same else "not what the script writes now"))
        return 0 if same else 1
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    with open(args.out, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)
    print("wrote %s (%d bytes)" % (args.out, len(text.encode("utf-8"))))
    if args.table:
        with open(args.table, "w", encoding="utf-8", newline="\n") as f:
            f.write(table(metadata))
        print("wrote %s" % args.table)
    return 0


if __name__ == "__main__":
    sys.exit(main())
