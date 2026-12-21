#!/usr/bin/env python3
"""LS-8 M3 full-database logical row comparison (design §4.1 M3, §4.3).

Compares every table both corpora legs can open, row by row, using
``dbdump --raw``: table presence, row counts, key sets and row bodies. Page
layout and whole-file fingerprints are deliberately NOT compared -- the `.gbf`
has no byte-level determinism (DA218), so the criterion is logical rows.

Masking is exactly the DA186 Q4=a policy already used by
``docs/programdb/tools/ls1-d4-mask-check.ps1``: only the known
non-deterministic fields (wall clock, random fileId/UnID, program id, date
text) are masked; every other byte must match. The ranges are copied verbatim
and must not be widened: a difference outside them is a real finding.

Exit: 0 = MASKED-IDENTICAL, 1 = MASKED-DIFF, 2 = usage / tool error.
"""

import argparse
import subprocess
import sys

# DA186 Q4=a mask ranges, verbatim from ls1-d4-mask-check.ps1. Each callable
# receives the row-body length in bytes and returns [start, end) ranges.
MASK_RULES = {
    "Comment History": lambda n: [(max(0, n - 8), n)],
    "Label History": lambda n: [(max(0, n - 8), n)],
    "Data Type Archive IDs": lambda n: [(max(0, n - 8), n)],
    "Composite Data Types": lambda n: [(max(0, n - 32), max(0, n - 8))],
    "Enumeration Data Types": lambda n: [(max(0, n - 24), n)],
    "Property Table": lambda n: [(min(4, n), max(0, n - 1))],
    "Metadata": lambda n: [(min(20, n), n)],
}


def die(message):
    print(f"ERROR: {message}", file=sys.stderr)
    sys.exit(2)


def run(args):
    proc = subprocess.run(args, capture_output=True, text=True)
    if proc.returncode != 0:
        die(f"{' '.join(args[:3])} failed exit={proc.returncode}: {proc.stderr.strip()}")
    return proc.stdout


def list_tables(dbdump, database):
    """Return {label: (row_count_or_None, reader)} from ``dbdump --list``."""
    tables = {}
    for line in run([dbdump, database, "--list"]).splitlines():
        parts = line.split("\t")
        if len(parts) < 2:
            continue
        label = parts[0]
        meta = {}
        for part in parts[1:]:
            if "=" in part:
                key, value = part.split("=", 1)
                meta[key] = value
        rows = meta.get("rows", "-")
        tables[label] = (int(rows) if rows.isdigit() else None,
                         meta.get("reader", "unsupported"))
    if not tables:
        die(f"dbdump --list produced no table for {database}")
    return tables


def raw_rows(dbdump, database, table, limit):
    """Return {key_hex: body_hex} from ``dbdump --raw``."""
    rows = {}
    for line in run([dbdump, database, "--raw", table, "--limit", str(limit)]).splitlines():
        if not line.startswith("RAW "):
            continue
        rest = line[4:]
        body_at = rest.rfind(" body=")
        key_at = rest.rfind(" key=", 0, body_at)
        if body_at < 0 or key_at < 0:
            die(f"unparseable RAW line for {table}: {line[:120]}")
        rows[rest[key_at + 5:body_at]] = rest[body_at + 6:]
    return rows


def mask_ranges(table, length):
    rule = MASK_RULES.get(table)
    if rule is None:
        return []
    return [(start, end) for start, end in rule(length) if start < end]


def compare_rows(table, java_rows, native_rows):
    """Return (diff_rows, masked_rows, unmasked_rows, len_diff, unmasked_offsets)."""
    diff_rows = masked_rows = unmasked_rows = len_diff = 0
    unmasked_offsets = set()
    for key in sorted(set(java_rows) | set(native_rows)):
        if key not in java_rows or key not in native_rows:
            len_diff += 1
            continue
        java_body = java_rows[key]
        native_body = native_rows[key]
        if len(java_body) != len(native_body):
            len_diff += 1
            continue
        ranges = mask_ranges(table, len(java_body) // 2)
        row_diff = row_unmasked = False
        for offset in range(0, len(java_body), 2):
            if java_body[offset:offset + 2] == native_body[offset:offset + 2]:
                continue
            row_diff = True
            byte_index = offset // 2
            if not any(start <= byte_index < end for start, end in ranges):
                row_unmasked = True
                unmasked_offsets.add(byte_index)
        if row_diff:
            diff_rows += 1
            if row_unmasked:
                unmasked_rows += 1
            else:
                masked_rows += 1
    return diff_rows, masked_rows, unmasked_rows, len_diff, unmasked_offsets


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dbdump", required=True)
    parser.add_argument("--java", required=True, help="java-leg .gbf")
    parser.add_argument("--native", required=True, help="native-leg .gbf")
    parser.add_argument("--out", required=True)
    parser.add_argument("--tables", default="",
                        help="optional comma list; default is every readable table")
    parser.add_argument("--limit-pad", type=int, default=16)
    args = parser.parse_args()

    java_tables = list_tables(args.dbdump, args.java)
    native_tables = list_tables(args.dbdump, args.native)
    wanted = [t.strip() for t in args.tables.split(",") if t.strip()] or sorted(java_tables)

    lines = []
    presence_diff = rowcount_diff = unsupported = compared = 0
    total_diff = total_masked = total_unmasked = total_len = 0

    only_java = sorted(set(java_tables) - set(native_tables))
    only_native = sorted(set(native_tables) - set(java_tables))
    for table in only_java:
        lines.append(f"ONLY-JAVA   {table}")
        presence_diff += 1
    for table in only_native:
        lines.append(f"ONLY-NATIVE {table}")
        presence_diff += 1

    for table in wanted:
        if table not in java_tables or table not in native_tables:
            continue  # already reported as a presence difference
        java_rows, java_reader = java_tables[table]
        native_rows, native_reader = native_tables[table]
        if java_reader != "ok" or native_reader != "ok":
            if java_reader != native_reader:
                lines.append(f"READER-DIFF {table} java={java_reader} native={native_reader}")
                presence_diff += 1
            else:
                lines.append(f"UNSUPPORTED {table} reader={java_reader}")
                unsupported += 1
            continue
        if java_rows != native_rows:
            lines.append(f"ROWCOUNT-DIFF {table} java={java_rows} native={native_rows}")
            rowcount_diff += 1
            continue
        if not java_rows:
            lines.append(f"EMPTY       {table}")
            continue
        limit = max(java_rows, native_rows) + args.limit_pad
        diff, masked, unmasked, len_diff, offsets = compare_rows(
            table,
            raw_rows(args.dbdump, args.java, table, limit),
            raw_rows(args.dbdump, args.native, table, limit),
        )
        compared += 1
        total_diff += diff
        total_masked += masked
        total_unmasked += unmasked
        total_len += len_diff
        shown = ",".join(str(o) for o in sorted(offsets)[:40]) or "-"
        lines.append(
            f"TABLE {table} rows={java_rows} diffRows={diff} maskedRows={masked} "
            f"unmaskedRows={unmasked} lenDiff={len_diff} unmaskedByteOffsets=[{shown}]"
        )

    result = "MASKED-IDENTICAL"
    if total_unmasked or total_len or presence_diff or rowcount_diff:
        result = "MASKED-DIFF"
    summary = (
        f"RESULT: {result} tables={len(java_tables)} compared={compared} "
        f"unsupported={unsupported} diffRows={total_diff} maskedRows={total_masked} "
        f"unmaskedRows={total_unmasked} lenDiff={total_len} "
        f"presenceDiff={presence_diff} rowCountDiff={rowcount_diff}"
    )
    lines.append(summary)
    with open(args.out, "w", encoding="utf-8", newline="\n") as handle:
        handle.write("\n".join(lines) + "\n")
    for line in lines:
        print(line)
    return 0 if result == "MASKED-IDENTICAL" else 1


if __name__ == "__main__":
    sys.exit(main())
