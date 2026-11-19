#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Where the bytes of a STEP file (ISO 10303-21) go, and how much of them could be written once.

A converter's STEP file weighs what its entities weigh: this script reads one file and says, for
the DATA section, how many entities and bytes each entity type takes, what the bytes are made of
(entity numbers, type names, references, real numbers, text, line breaks and spaces), how many
entities repeat another one, and what a few simple ways of writing the same file smaller would
save. It is a measuring tool for the work on the size of the files that `solidify convert` writes
(a face costs about 800 bytes: see `samples/real-world/README.md`), and it reads any STEP file.

Usage (Python 3.6 or later, standard library only):

    python scripts/step_stats.py part.step                   # the report
    python scripts/step_stats.py part.step --top 25          # more entity types in the first table
    python scripts/step_stats.py part.step --json part.json  # also keep every number as JSON
    python scripts/step_stats.py a.step b.step               # one report after the other

The file is memory-mapped and read statement by statement: nothing of it is kept but a few counters
and, for the sharing estimate, one 4-byte slot per entity number and one hash per distinct
geometric entity (a 150 MB file of 4 million entities needs a few hundred MB of memory, and about
two minutes). Run it through the team's `hv.sh` wrapper on the big ones.

What is measured
- Bytes and entities by type, bytes per face (the file's size over its ADVANCED_FACEs), and the
  composition of the DATA section: `#12=` definitions, type names, `#12` references, real numbers,
  text (`''` names and the like), white space (line breaks, indentation of wrapped lists), and the
  rest (brackets, commas, `.T.`, `*`, `$`, integers).
- Sharing. "Identical" entities have the same type and the same parameters as written. "After
  sharing" repeats the comparison with every reference replaced by the entity it would then point to
  (two VECTORs that point to two identical DIRECTIONs are identical once the DIRECTIONs are one), until
  nothing changes: this is what writing each geometric entity (CARTESIAN_POINT, DIRECTION, VECTOR,
  LINE, CIRCLE, AXIS2_PLACEMENT_3D, PLANE, the surfaces and the B-splines) once would remove. The
  topological entities (vertices, edges, loops, faces, shells) are never counted as repeats.
- The digits of the numbers of CARTESIAN_POINT and DIRECTION: how many decimals each uses, and what
  would go if they were rounded to fewer.
- The estimates of the last table are each measured alone on this file and do not add up (sharing
  makes some references and numbers disappear that a trimming would also have trimmed).
"""
import argparse
import array
import collections
import json
import math
import mmap
import os
import re
import sys

# One statement of the DATA section: `#12 = NAME(...)` up to the `;` that is not inside a text.
STATEMENT = re.compile(rb"\s*#([0-9]+)\s*=\s*([^;']*(?:'[^']*'[^;']*)*);")
REFERENCE = re.compile(rb"#([0-9]+)")
REAL = re.compile(rb"[-+]?(?:[0-9]+\.[0-9]*|\.[0-9]+)(?:[Ee][-+]?[0-9]+)?")
TEXT = re.compile(rb"'[^']*(?:''[^']*)*'")
UNCERTAINTY = re.compile(rb"LENGTH_MEASURE\(([^)]*)\)")
WHITESPACE = b" \t\r\n"

# The geometric entities that a writer can share: they carry no identity of their own.
SHAREABLE = frozenset(
    [
        b"CARTESIAN_POINT",
        b"DIRECTION",
        b"VECTOR",
        b"LINE",
        b"CIRCLE",
        b"AXIS2_PLACEMENT_3D",
        b"PLANE",
        b"CYLINDRICAL_SURFACE",
        b"CONICAL_SURFACE",
        b"TOROIDAL_SURFACE",
        b"SPHERICAL_SURFACE",
        b"B_SPLINE_CURVE_WITH_KNOTS",
        b"SURFACE_OF_LINEAR_EXTRUSION",
    ]
)
FACES = (b"ADVANCED_FACE", b"FACE_SURFACE")
COMPLEX = b"(complex entity)"
MAX_PASSES = 12

# The columns of the counters of one entity type.
COUNT, BYTES, NUMBERS, NAMES, REFS, REF_BYTES, REALS, REAL_BYTES, TEXTS, SPACES, LINES = range(11)
COLUMNS = 11
# What the bytes of the DATA section are made of, in the order of the report.
KINDS = (
    ("entity numbers (`#12=`)", NUMBERS),
    ("type names", NAMES),
    ("references (`#12`)", REF_BYTES),
    ("real numbers", REAL_BYTES),
    ("text (`''` and the like)", TEXTS),
    ("line breaks and spaces", SPACES),
)


def digits_of(n):
    return len(str(n))


def digit_sum(first, last):
    """The sum of the number of digits of the integers first..last (both included)."""
    total, low, width = 0, 1, 1
    while low <= last:
        high = low * 10 - 1
        a, b = max(first, low), min(last, high)
        if a <= b:
            total += (b - a + 1) * width
        low, width = low * 10, width + 1
    return total


def reference_bytes_by_popularity(counts):
    """The bytes of all the references if the entity numbers went from 1 up in the order of how many
    times each is referred to (the most referred to first). `counts` is a list of the number of
    references to every entity, one item per entity. A permutation of the numbers leaves the
    definitions (`#12=`) as they are and changes only the references."""
    by_count = collections.Counter(counts)
    rank, total = 0, 0
    for count in sorted(by_count, reverse=True):
        group = by_count[count]
        total += count * (group + digit_sum(rank + 1, rank + group))
        rank += group
    return total


class Sharing(object):
    """Which entity would stand for each geometric entity if identical ones were written once."""

    def __init__(self):
        self.canonical = array.array("I")  # 0: the entity itself
        self.resolved = bytearray()
        self.seen = {}  # hash of (type, parameters with canonical references) -> entity number
        self.pending = []  # file offsets of statements that wait for a reference to be resolved
        self.removed = collections.Counter()  # type -> entities that repeat another one
        self.removed_bytes = collections.Counter()
        self.unresolved = 0

    def grow(self, n):
        if n >= len(self.resolved):
            more = max(n + 1 - len(self.resolved), len(self.resolved) // 2 + 1024)
            self.resolved.extend(bytes(more))
            self.canonical.extend(array.array("I", [0]) * more)

    def mark(self, sid):
        """An entity that is never shared stands for itself."""
        self.grow(sid)
        self.resolved[sid] = 1

    def ready(self, ids):
        n = len(self.resolved)
        for i in ids:
            if i >= n or not self.resolved[i]:
                return False
        return True

    def resolve(self, sid, name, text, ids, size):
        """Decides what `sid` is once its references are known; `text` is the statement without
        white space."""
        self.grow(sid)
        canonical = self.canonical
        if ids:
            text = REFERENCE.sub(lambda m: b"#%d" % (canonical[int(m.group(1))] or int(m.group(1))), text)
        key = hash(text)
        first = self.seen.setdefault(key, sid)
        if first != sid:
            canonical[sid] = first
            self.removed[name] += 1
            self.removed_bytes[name] += size
        self.resolved[sid] = 1

    def finish(self, mm):
        """Resolves what waited for a later definition: one level of references per pass."""
        for _ in range(MAX_PASSES):
            if not self.pending:
                break
            waiting = []
            for offset in self.pending:
                m = STATEMENT.match(mm, offset)
                body = m.group(2)
                ids = [int(r) for r in REFERENCE.findall(body)]
                if self.ready(ids):
                    name = body[: body.find(b"(")].strip()
                    self.resolve(int(m.group(1)), name, body.translate(None, WHITESPACE), ids, m.end() - m.start())
                else:
                    waiting.append(offset)
            if len(waiting) == len(self.pending):
                break
            self.pending = waiting
        self.unresolved = len(self.pending)


def parse_uncertainty(body):
    m = UNCERTAINTY.search(body)
    if m is None:
        return None
    try:
        return float(m.group(1))
    except ValueError:
        return None


def analyse(path, sharing=True):
    """Reads a STEP file and returns every measurement as a dictionary (see `report` for the text)."""
    with open(path, "rb") as f:
        size = os.fstat(f.fileno()).st_size
        if size == 0:
            raise ValueError("%s is empty" % path)
        mm = mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ)
        try:
            return scan(mm, size, sharing)
        finally:
            mm.close()


def scan(mm, size, sharing=True):
    start = mm.find(b"DATA;")
    if start < 0:
        raise ValueError("no DATA section")
    start += len(b"DATA;")
    types = {}
    refcount = array.array("I")
    defined = bytearray()
    share = Sharing()
    identical = set()
    identical_removed = collections.Counter()
    identical_bytes = collections.Counter()
    decimals = {b"CARTESIAN_POINT": collections.Counter(), b"DIRECTION": collections.Counter()}
    exponents = collections.Counter()
    empty_names = 0
    uncertainty = None
    statements = 0
    pos = start
    while True:
        m = STATEMENT.match(mm, pos)
        if m is None:
            break
        pos = m.end()
        statements += 1
        whole = m.group()
        sid = int(m.group(1))
        body = m.group(2)
        at = body.find(b"(")
        name = body[:at].strip() if at > 0 else COMPLEX
        size_of = len(whole)
        text = body.translate(None, WHITESPACE)

        row = types.get(name)
        if row is None:
            row = types[name] = [0] * COLUMNS
        row[COUNT] += 1
        row[BYTES] += size_of
        row[NUMBERS] += digits_of(sid) + 2
        row[NAMES] += len(name) if name is not COMPLEX else 0
        row[SPACES] += size_of - len(whole.translate(None, WHITESPACE))
        row[LINES] += whole.count(b"\n")

        # Text first: a name may hold a `#` or digits that are not references or numbers.
        plain = body
        if b"'" in body:
            texts = TEXT.findall(body)
            row[TEXTS] += sum(map(len, texts))
            empty_names += sum(1 for t in texts if len(t) == 2)
            if any(len(t) > 2 for t in texts):
                plain = TEXT.sub(b"", body)
        refs = REFERENCE.findall(plain)
        if refs:
            row[REFS] += len(refs)
            row[REF_BYTES] += sum(map(len, refs)) + len(refs)
            ids = [int(r) for r in refs]
            top = max(ids)
            if top >= len(refcount):
                refcount.extend(array.array("I", [0]) * (top + 1 - len(refcount) + 4096))
            for i in ids:
                refcount[i] += 1
        else:
            ids = ()
        reals = REAL.findall(plain)
        if reals:
            row[REALS] += len(reals)
            row[REAL_BYTES] += sum(map(len, reals))
            histogram = decimals.get(name)
            if histogram is not None:
                for r in reals:
                    dot = r.find(b".")
                    if b"E" in r or b"e" in r:
                        exponents[name] += 1
                    else:
                        histogram[len(r) - dot - 1] += 1
        if sid >= len(defined):
            defined.extend(bytes(max(sid + 1 - len(defined), len(defined) // 2 + 1024)))
        defined[sid] = 1

        if uncertainty is None and name == b"UNCERTAINTY_MEASURE_WITH_UNIT":
            uncertainty = parse_uncertainty(body)

        if name in SHAREABLE:
            lit = hash(text)
            if lit in identical:
                identical_removed[name] += 1
                identical_bytes[name] += size_of
            else:
                identical.add(lit)
            if sharing:
                if share.ready(ids):
                    share.resolve(sid, name, text, ids, size_of)
                else:
                    share.pending.append(m.start())
        elif sharing:
            share.mark(sid)

    if sharing:
        share.finish(mm)

    entities = sum(r[COUNT] for r in types.values())
    data_bytes = sum(r[BYTES] for r in types.values())
    faces = sum(types[f][COUNT] for f in FACES if f in types)
    totals = [sum(r[c] for r in types.values()) for c in range(COLUMNS)]
    if len(refcount) < len(defined):
        refcount.extend(array.array("I", [0]) * (len(defined) - len(refcount)))
    counts = [refcount[i] for i in range(len(defined)) if defined[i]]
    out = {
        "file_bytes": size,
        "header_bytes": start,
        "data_bytes": data_bytes,
        "trailer_bytes": size - pos,
        "entities": entities,
        "statements": statements,
        "faces": faces,
        "bytes_per_face": (size / float(faces)) if faces else None,
        "data_bytes_per_face": (data_bytes / float(faces)) if faces else None,
        "entities_per_face": (entities / float(faces)) if faces else None,
        "uncertainty": uncertainty,
        "types": {
            n.decode("ascii", "replace"): {
                "count": r[COUNT],
                "bytes": r[BYTES],
                "numbers": r[NUMBERS],
                "names": r[NAMES],
                "references": r[REFS],
                "reference_bytes": r[REF_BYTES],
                "reals": r[REALS],
                "real_bytes": r[REAL_BYTES],
                "text_bytes": r[TEXTS],
                "space_bytes": r[SPACES],
                "lines": r[LINES],
            }
            for n, r in types.items()
        },
        "composition": {
            "entity_numbers": totals[NUMBERS],
            "type_names": totals[NAMES],
            "references": totals[REF_BYTES],
            "reals": totals[REAL_BYTES],
            "text": totals[TEXTS],
            "spaces": totals[SPACES],
            "other": data_bytes
            - totals[NUMBERS]
            - totals[NAMES]
            - totals[REF_BYTES]
            - totals[REAL_BYTES]
            - totals[TEXTS]
            - totals[SPACES],
        },
        "line_breaks": totals[LINES],
        "empty_names": empty_names,
        "identical": {
            n.decode("ascii"): {
                "count": types[n][COUNT],
                "repeats": identical_removed[n],
                "bytes": identical_bytes[n],
            }
            for n in sorted(SHAREABLE)
            if n in types
        },
        "decimals": {
            n.decode("ascii"): {"histogram": {str(k): v for k, v in sorted(h.items())}, "exponents": exponents[n]}
            for n, h in decimals.items()
        },
        "reference_bytes_by_popularity": reference_bytes_by_popularity(counts) if counts else 0,
    }
    if sharing:
        out["sharing"] = {
            "unresolved": share.unresolved,
            "types": {
                n.decode("ascii"): {
                    "count": types[n][COUNT],
                    "removable": share.removed[n],
                    "bytes": share.removed_bytes[n],
                }
                for n in sorted(SHAREABLE)
                if n in types
            },
            "removable": sum(share.removed.values()),
            "bytes": sum(share.removed_bytes.values()),
        }
    out["estimates"] = estimates(out)
    return out


def decimals_saving(histogram, keep):
    """The bytes a list of numbers loses when it is rounded to `keep` decimals (at least: a number
    that ends in zeros after the rounding loses more)."""
    return sum(count * (int(k) - keep) for k, count in histogram.items() if int(k) > keep)


def estimates(stats):
    """The bytes that each simple saving would take out of the file, each measured alone."""
    out = []
    sharing = stats.get("sharing")
    if sharing:
        out.append(("share identical geometric entities", sharing["bytes"], "safe: the file says the same"))
    current = stats["composition"]["references"]
    popular = stats["reference_bytes_by_popularity"]
    if popular and popular < current:
        out.append(
            ("number the most referred-to entities first", current - popular, "safe: only the numbers change")
        )
    u = stats["uncertainty"]
    point = stats["decimals"]["CARTESIAN_POINT"]["histogram"] if "CARTESIAN_POINT" in stats["decimals"] else {}
    if u and point:
        keep = max(0, int(math.ceil(-math.log10(1e-3 * u))))
        out.append(
            (
                "points rounded to %d decimals (1e-3 of the uncertainty %.1e)" % (keep, u),
                decimals_saving(point, keep),
                "a rounding of the positions: tested against the old file",
            )
        )
    direction = stats["decimals"]["DIRECTION"]["histogram"] if "DIRECTION" in stats["decimals"] else {}
    if direction:
        out.append(
            (
                "directions rounded to 9 decimals",
                decimals_saving(direction, 9),
                "NOT lossless to 1e-12: a decision, shown for information",
            )
        )
    breaks = stats["statements"]
    out.append(("no line break between entities", breaks, "layout: one entity per line is what readers expect"))
    wraps = stats["line_breaks"] - breaks
    if wraps > 0:
        wrapping = stats["composition"]["spaces"] - breaks
        out.append(("no wrapping inside long lists", wrapping, "layout: breaks and indentation"))
    return [{"what": w, "bytes": b, "note": n} for w, b, n in sorted(out, key=lambda e: -e[1])]


def pct(part, whole):
    return "%5.1f%%" % (100.0 * part / whole) if whole else "   n/a"


def table(rows, widths, aligns):
    lines = []
    for row in rows:
        cells = []
        for i, cell in enumerate(row):
            cells.append(cell.ljust(widths[i]) if aligns[i] == "l" else cell.rjust(widths[i]))
        lines.append("  " + "  ".join(cells).rstrip())
    return lines


def report(stats, path, top=15):
    """The text of a report."""
    size, data, faces = stats["file_bytes"], stats["data_bytes"], stats["faces"]
    out = []
    out.append("%s" % path)
    out.append(
        "  %s bytes: header %s + DATA %s + trailer %s; %s entities, %s faces"
        % (
            format(size, ","),
            format(stats["header_bytes"], ","),
            format(data, ","),
            format(stats["trailer_bytes"], ","),
            format(stats["entities"], ","),
            format(faces, ","),
        )
    )
    if faces:
        out.append(
            "  per face: %.1f bytes (file), %.1f bytes (DATA), %.1f entities"
            % (stats["bytes_per_face"], stats["data_bytes_per_face"], stats["entities_per_face"])
        )
    out.append("")
    ranked = sorted(stats["types"].items(), key=lambda kv: -kv[1]["bytes"])
    out.append("BYTES BY ENTITY TYPE (the %d biggest of %d)" % (min(top, len(ranked)), len(ranked)))
    rows = [["type", "count", "bytes", "share", "avg", "per face"]]
    for name, t in ranked[:top]:
        rows.append(
            [
                name,
                format(t["count"], ","),
                format(t["bytes"], ","),
                pct(t["bytes"], data),
                "%.0f" % (t["bytes"] / float(t["count"])),
                "%.2f" % (t["count"] / float(faces)) if faces else "",
            ]
        )
    out.extend(table(rows, [max(len(r[i]) for r in rows) for i in range(6)], "lrrrrr"))
    rest = ranked[top:]
    if rest:
        out.append("  (%d more types: %s bytes, %s)" % (len(rest), format(sum(t["bytes"] for _, t in rest), ","),
                                                         pct(sum(t["bytes"] for _, t in rest), data).strip()))
    out.append("")

    comp = stats["composition"]
    out.append("WHAT THE BYTES OF DATA ARE MADE OF")
    rows = []
    for label, key in (
        ("entity numbers (`#12=`)", "entity_numbers"),
        ("type names", "type_names"),
        ("references (`#12`)", "references"),
        ("real numbers", "reals"),
        ("text (`''` and the like)", "text"),
        ("line breaks and spaces", "spaces"),
        ("brackets, commas, flags, integers", "other"),
    ):
        rows.append([label, format(comp[key], ","), pct(comp[key], data)])
    out.extend(table(rows, [max(len(r[i]) for r in rows) for i in range(3)], "lrr"))
    breaks = stats["statements"]
    out.append(
        "  %s line breaks: %s end an entity, %s are inside long lists; %s names are empty"
        % (format(stats["line_breaks"], ","), format(breaks, ","), format(stats["line_breaks"] - breaks, ","),
           format(stats["empty_names"], ","))
    )
    out.append("")

    out.append("REPEATED ENTITIES")
    sharing = stats.get("sharing")
    head = ["type", "count", "identical as written", "after sharing", "bytes", "share of DATA"]
    rows = [head]
    for name, t in sorted(stats["identical"].items(), key=lambda kv: -(kv[1]["bytes"])):
        s = sharing["types"][name] if sharing else None
        rows.append(
            [
                name,
                format(t["count"], ","),
                format(t["repeats"], ","),
                format(s["removable"], ",") if s else "-",
                format(s["bytes"], ",") if s else format(t["bytes"], ","),
                pct(s["bytes"] if s else t["bytes"], data),
            ]
        )
    out.extend(table(rows, [max(len(r[i]) for r in rows) for i in range(6)], "lrrrrr"))
    if sharing:
        out.append(
            "  writing each geometric entity once removes %s entities and %s bytes (%s of DATA)%s"
            % (
                format(sharing["removable"], ","),
                format(sharing["bytes"], ","),
                pct(sharing["bytes"], data).strip(),
                "" if not sharing["unresolved"] else "; %d not compared (dangling references)" % sharing["unresolved"],
            )
        )
    out.append("")

    out.append("DECIMALS OF THE NUMBERS (digits after the point, 0 means `1.`)")
    for name, h in stats["decimals"].items():
        hist = h["histogram"]
        total = sum(hist.values())
        if not total:
            continue
        mean = sum(int(k) * v for k, v in hist.items()) / float(total)
        ordered = sorted(hist.items(), key=lambda kv: int(kv[0]))
        cells = "  ".join("%s:%s" % (k, pct(v, total).strip()) for k, v in ordered)
        exponent = "" if not h["exponents"] else ", %d with an exponent" % h["exponents"]
        out.append("  %s: %s numbers, %.1f decimals on average%s" % (name, format(total, ","), mean, exponent))
        out.append("    " + cells)
    out.append("")

    out.append("WHAT SIMPLE SAVINGS WOULD TAKE OUT OF THE FILE (each alone, not additive)")
    rows = [["saving", "bytes", "of the file", "note"]]
    for e in stats["estimates"]:
        rows.append([e["what"], format(e["bytes"], ","), pct(e["bytes"], size), e["note"]])
    out.extend(table(rows, [max(len(r[i]) for r in rows) for i in range(4)], "lrrl"))
    return "\n".join(out)


def main():
    parser = argparse.ArgumentParser(description="Where the bytes of a STEP file go.")
    parser.add_argument("files", nargs="+", help="STEP files to measure")
    parser.add_argument("--top", type=int, default=15, help="entity types shown in the first table (default 15)")
    parser.add_argument("--json", metavar="FILE", help="write every number as JSON (a list for several files)")
    parser.add_argument("--no-sharing", action="store_true", help="skip the estimate of sharing (faster, less memory)")
    args = parser.parse_args()
    results = []
    for path in args.files:
        if not os.path.isfile(path):
            sys.exit("not a file: %s" % path)
        stats = analyse(path, sharing=not args.no_sharing)
        stats["path"] = path
        results.append(stats)
        print(report(stats, path, args.top))
        print()
        sys.stdout.flush()
    if args.json:
        with open(args.json, "w") as f:
            json.dump(results[0] if len(results) == 1 else results, f, indent=1, sort_keys=True)
            f.write("\n")


if __name__ == "__main__":
    main()
