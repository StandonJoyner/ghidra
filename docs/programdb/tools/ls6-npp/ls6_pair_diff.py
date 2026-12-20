#!/usr/bin/env python3
"""LS-6 npp 腿：逐表 digest 差分对判定（Java 读路径 vs native 读路径）。

它只做一件事：把两条读路径产出的证据按表对齐、逐项比对、给判定和退出码。
它不生成也不推算任何 digest —— 两侧 digest 必须由各自的读路径真实产出：

  Java 腿（有 JVM）：
    TableDigest.java    -> "DIGEST <name> count= keyfnv= bodyfnv="（长键主表；缺表打印 missing=1）
    TableRawDigest.java -> "DIGEST <name>#<col> ..." 及 "ABSENT <name>"（-StoredKeys 口径，索引兄弟表）
    SymbolRowDump.java  -> "ROW <name> key=<十进制> c0=<hex|null> c1=..."（逐行，--limit 调到 >= 行数）
  native 腿（无 JVM，cargo 构建的 dbdump）：
    dbdump --digest a,b,c   -> "DIGEST <name> count= keyfnv= bodyfnv="
    dbdump --list           -> "<name>\\tver=\\troot=\\tkey=0x..\\tfields=..\\trows=..\\treader=.."
    dbdump --tables <name>  -> "<name>\\t<十进制 key>\\t<col hex>|<col hex>|..."（仅长键表，且空表会报错）

判定口径（与片设计 §4.2/§4.3、DA218/DA219 一致）：
  * MATCH  ：两侧都有该表，count 相等且 >0，keyfnv、bodyfnv 逐位相等 —— 这是唯一的「行等价」证据。
  * EMPTY  ：两侧 count 都是 0 且 digest 相等 —— 只证明「空表形状一致」，**不作行编解码证据**
             （dbdump --verify 同样拒绝 count=0 的 oracle 条目）。
  * ABSENT ：两侧都报「没有这张表」—— 只证明「不存在」，**不得声称行等价**。
  * DIFF   ：count/keyfnv/bodyfnv 任一不等，或一侧读到 error。
  * PRESENCE_DIFF：一侧有表、另一侧没有（表集不等价）。
  * NO_LEG ：请求的表在一侧没有任何证据行（证据缺口，不是等价）。
  * 行腿（可选）：两侧都给了逐行 dump 时，按 key 对齐，逐列字节全等才算 rows_compared 成立；
                  只给一侧 = 证据不全，判 FAIL（reason=row-leg-one-sided）。

退出码：0 = RESULT: PASS（至少 1 张 MATCH、0 DIFF/PRESENCE_DIFF/NO_LEG/EXPECT_DRIFT、行腿无差异）；
        1 = RESULT: FAIL；2 = 用法/解析错误。
用法见 --help。
"""

import argparse
import re
import sys

FNV_OFFSET = 0xCBF29CE484222325

DIGEST_RE = re.compile(
    r"^DIGEST (?P<name>.+?) count=(?P<count>\d+) "
    r"keyfnv=(?P<keyfnv>[0-9a-fA-F]+) bodyfnv=(?P<bodyfnv>[0-9a-fA-F]+)$"
)
MISSING_RE = re.compile(r"^DIGEST (?P<name>.+?) missing=1$")
ERROR_RE = re.compile(r'^DIGEST (?P<name>.+?) error="(?P<detail>.*)"$')
ABSENT_RE = re.compile(r"^ABSENT (?P<name>.+)$")
NOINDEX_RE = re.compile(r"^NOINDEX (?P<name>.+)$")
SCRIPT_ERROR_RE = re.compile(r"^ERROR (?P<detail>.+)$")

LIST_RE = re.compile(
    r"^(?P<name>.+?)\tver=(?P<ver>-?\d+)\troot=(?P<root>-?\d+)\tkey=0x(?P<key>[0-9a-fA-F]+)"
    r"\tfields=(?P<fields>[0-9,]*)\trows=(?P<rows>-|\d+)\treader=(?P<reader>\w+)$"
)

JAVA_ROW_RE = re.compile(r"^ROW (?P<name>.+?) key=(?P<key>-?\d+)(?P<cols>(?: c\d+=\S+)*)$")
JAVA_COL_RE = re.compile(r" c(?P<idx>\d+)=(?P<val>\S+)")
NATIVE_ROW_RE = re.compile(r"^(?P<name>[^\t]+)\t(?P<key>-?\d+)\t(?P<cols>.*)$")

NULLS = {"null", "stringfield:null", "binaryfield:null", "StringField: null", "BinaryField: null"}


def is_null(token):
    return token.strip().lower().replace(" ", "") in {
        "null",
        "stringfield:null",
        "binaryfield:null",
    }


def hex16(value):
    return f"{value:016x}"


class Side:
    """一条腿的解析结果。"""

    def __init__(self, label):
        self.label = label
        self.digests = {}   # name -> dict(count, keyfnv, bodyfnv)
        self.absent = set()
        self.errors = {}    # name -> detail
        self.notes = []
        self.list_rows = {}  # name -> dict(ver, root, key, fields, rows, reader)
        self.rows = {}       # name -> {key: [col token or None]}

    def has_any(self, name):
        return (
            name in self.digests
            or name in self.absent
            or name in self.errors
            or name in self.list_rows
        )


def parse_digest_leg(path, side):
    with open(path, "r", encoding="utf-8", errors="replace") as handle:
        for raw in handle:
            line = raw.rstrip("\n")
            if not line.strip() or line.startswith("#"):
                continue
            match = DIGEST_RE.match(line)
            if match:
                side.digests[match.group("name")] = {
                    "count": int(match.group("count")),
                    "keyfnv": int(match.group("keyfnv"), 16),
                    "bodyfnv": int(match.group("bodyfnv"), 16),
                }
                continue
            match = MISSING_RE.match(line)
            if match:
                side.absent.add(match.group("name"))
                continue
            match = ERROR_RE.match(line)
            if match:
                detail = match.group("detail")
                # dbdump 对「库里没有这张表」报的是硬错误（exit 1），不是 digest；
                # 这类原文是 "the master table has no [readable] <name> table"，按缺表证据记。
                if "has no" in detail and detail.rstrip('"').endswith("table"):
                    side.absent.add(match.group("name"))
                else:
                    side.errors[match.group("name")] = detail
                continue
            match = ABSENT_RE.match(line)
            if match:
                side.absent.add(match.group("name"))
                continue
            match = NOINDEX_RE.match(line)
            if match:
                side.errors[match.group("name")] = "NOINDEX (no indexed column)"
                continue
            match = SCRIPT_ERROR_RE.match(line)
            if match:
                side.notes.append("script error: " + match.group("detail"))
                continue
            # RESULT:/KEY/其它行不参与判定
    return side


def parse_list_leg(path, side):
    with open(path, "r", encoding="utf-8", errors="replace") as handle:
        for raw in handle:
            line = raw.rstrip("\n")
            if not line.strip() or line.startswith("#"):
                continue
            match = LIST_RE.match(line)
            if match:
                side.list_rows[match.group("name")] = {
                    "ver": int(match.group("ver")),
                    "root": int(match.group("root")),
                    "key": match.group("key").lower(),
                    "fields": match.group("fields"),
                    "rows": None if match.group("rows") == "-" else int(match.group("rows")),
                    "reader": match.group("reader"),
                }
    return side


def parse_java_rows(path, side):
    with open(path, "r", encoding="utf-8", errors="replace") as handle:
        for raw in handle:
            line = raw.rstrip("\n")
            if not line.startswith("ROW "):
                continue
            match = JAVA_ROW_RE.match(line)
            if not match:
                side.notes.append("unparsed java row: " + line[:120])
                continue
            name = match.group("name")
            if "missing=1" in line:
                side.absent.add(name)
                continue
            key = int(match.group("key"))
            cols = []
            for col in JAVA_COL_RE.finditer(match.group("cols")):
                value = col.group("val")
                cols.append(None if is_null(value) else value.lower())
            side.rows.setdefault(name, {})[key] = cols
    return side


def parse_native_rows(path, side):
    with open(path, "r", encoding="utf-8", errors="replace") as handle:
        for raw in handle:
            line = raw.rstrip("\n")
            match = NATIVE_ROW_RE.match(line)
            if not match:
                continue
            name = match.group("name")
            key = int(match.group("key"))
            tokens = match.group("cols").split("|")
            if tokens and tokens[-1] == "":
                tokens.pop()
            cols = [None if is_null(token) else token.lower() for token in tokens]
            side.rows.setdefault(name, {})[key] = cols
    return side


def read_expect(path):
    expected = {}
    with open(path, "r", encoding="utf-8", errors="replace") as handle:
        for raw in handle:
            line = raw.strip()
            if not line or line.startswith("#"):
                continue
            parts = line.split("\t") if "\t" in line else line.split()
            if len(parts) < 2:
                raise SystemExit(f"expect-file 行格式应为 '<name>\\t<count>': {line}")
            expected[parts[0]] = int(parts[1])
    return expected


def compare_rows(table, java_side, native_side, out, max_diffs, stats):
    java_rows = java_side.rows.get(table)
    native_rows = native_side.rows.get(table)
    if java_rows is None and native_rows is None:
        return "off", 0, []
    if java_rows is None or native_rows is None:
        return "one-sided", 0, []

    diffs = []
    compared = 0
    for key in sorted(set(java_rows) | set(native_rows)):
        left = java_rows.get(key)
        right = native_rows.get(key)
        if left is None:
            diffs.append(f"only_native key={key}")
            continue
        if right is None:
            diffs.append(f"only_java key={key}")
            continue
        compared += 1
        if len(left) != len(right):
            diffs.append(f"key={key} cols java={len(left)} native={len(right)}")
            continue
        for index, (lval, rval) in enumerate(zip(left, right)):
            if lval != rval:
                diffs.append(
                    f"key={key} c{index} java={'-' if lval is None else lval} "
                    f"native={'-' if rval is None else rval}"
                )
    stats["rows_compared"] += compared
    stats["row_diffs"] += len(diffs)
    for line in diffs[:max_diffs]:
        out.append(f"DIFFROW {table} {line}")
    if len(diffs) > max_diffs:
        out.append(f"DIFFROW {table} ... ({len(diffs) - max_diffs} more)")
    return "compared", compared, diffs


def main(argv):
    parser = argparse.ArgumentParser(
        description="LS-6 逐表 digest 差分对判定（Java 读路径 vs native 读路径）"
    )
    parser.add_argument("--java-digest", required=True, help="TableDigest.java + TableRawDigest.java 的 stdout")
    parser.add_argument("--native-digest", required=True, help="dbdump --digest 的 stdout")
    parser.add_argument("--native-list", help="dbdump --list 的 stdout（用于缺表/空表/键形状佐证）")
    parser.add_argument("--java-rows", help="SymbolRowDump.java 的 stdout（逐行键+列字节）")
    parser.add_argument("--native-rows", help="dbdump --tables 的 stdout（逐行键+列字节）")
    parser.add_argument("--only", help="只判这些表，逗号分隔（默认：两条 digest 腿里出现过的表）")
    parser.add_argument("--expect-file", help="pinned 行数基线：每行 '<name>\\t<count>'")
    parser.add_argument("--max-diffs", type=int, default=10, help="每表最多列多少条 DIFFROW（默认 10）")
    parser.add_argument("--out", help="把判定行同时写进这个文件")
    parser.add_argument(
        "--emit-verify-oracle",
        help="把 count>0 的 Java digest 行写成 dbdump --verify 的 oracle（缺表/count=0 会被排除，"
        "因为 --verify 明确拒绝这两类条目）",
    )
    args = parser.parse_args(argv)

    java_side = parse_digest_leg(args.java_digest, Side("java"))
    native_side = parse_digest_leg(args.native_digest, Side("native"))
    if args.native_list:
        parse_list_leg(args.native_list, native_side)
    if args.java_rows:
        parse_java_rows(args.java_rows, java_side)
    if args.native_rows:
        parse_native_rows(args.native_rows, native_side)

    if args.only:
        tables = [name.strip() for name in args.only.split(",") if name.strip()]
    else:
        tables = []
        for side in (java_side, native_side):
            for name in list(side.digests) + sorted(side.absent) + list(side.errors):
                if name not in tables:
                    tables.append(name)
    if not tables:
        print("RESULT: FAIL reason=no-tables-in-legs")
        return 2

    expected = read_expect(args.expect_file) if args.expect_file else {}

    if args.emit_verify_oracle:
        kept = []
        dropped = []
        for name, digest in java_side.digests.items():
            line = (
                f"DIGEST {name} count={digest['count']} keyfnv={hex16(digest['keyfnv'])} "
                f"bodyfnv={hex16(digest['bodyfnv'])}"
            )
            if digest["count"] > 0:
                kept.append(line)
            else:
                dropped.append(name)
        with open(args.emit_verify_oracle, "w", encoding="utf-8") as handle:
            handle.write("# LS-6 dbdump --verify oracle：只含 count>0 的表\n")
            handle.write("# dropped(count=0): " + (", ".join(dropped) if dropped else "none") + "\n")
            for line in kept:
                handle.write(line + "\n")
        print(
            f"oracle kept={len(kept)} dropped={len(dropped)}"
            + (f" dropped_names={','.join(dropped)}" if dropped else ""),
            file=sys.stderr,
        )

    out = [
        "# ls6_pair_diff — LS-6 逐表 digest 差分对",
        "# 判据: MATCH=两侧 count>0 且 count/keyfnv/bodyfnv 全等；EMPTY/ABSENT 只记形状，不作行等价证据",
        f"# tables={len(tables)}",
    ]
    stats = {"rows_compared": 0, "row_diffs": 0}
    reasons = []
    counts = {"MATCH": 0, "EMPTY": 0, "ABSENT": 0, "DIFF": 0, "PRESENCE_DIFF": 0, "NO_LEG": 0}

    def java_absent_evidence(name):
        """Java 腿的「没有这张表」证据。

        `#<col>` 索引兄弟不在 DBHandle 的表名表里，Java 侧只能通过主表断言；
        故主表被判 absent 时，其索引兄弟的 absent 是**派生**的，来源单独标出。
        """
        if name in java_side.absent:
            return True, "explicit"
        base = name.split("#")[0] if "#" in name else None
        if base and base in java_side.absent and base not in java_side.digests:
            return True, "derived_from_" + base
        return False, ""

    def native_absent_evidence(name):
        if args.native_list:
            return (name not in native_side.list_rows), "list"
        return (name in native_side.absent), "digest"

    for table in tables:
        jd = java_side.digests.get(table)
        nd = native_side.digests.get(table)
        jerr = java_side.errors.get(table)
        nerr = native_side.errors.get(table)
        jpresent = jd is not None or jerr is not None
        npresent = nd is not None or nerr is not None
        jabsent, jwhy = java_absent_evidence(table)
        nabsent, nwhy = native_absent_evidence(table)

        verdict = None
        if jpresent and npresent:
            if jerr or nerr:
                verdict = "DIFF"
            elif (
                jd["count"] != nd["count"]
                or jd["keyfnv"] != nd["keyfnv"]
                or jd["bodyfnv"] != nd["bodyfnv"]
            ):
                verdict = "DIFF"
            elif jd["count"] == 0:
                verdict = "EMPTY"
            else:
                verdict = "MATCH"
        elif not jpresent and not npresent:
            verdict = "ABSENT" if (jabsent and nabsent) else "NO_LEG"
        else:
            verdict = "PRESENCE_DIFF"

        counts[verdict] += 1

        def fmt(side_digest, field):
            return "-" if side_digest is None else str(side_digest[field])

        def fmt_hex(side_digest, field):
            return "-" if side_digest is None else hex16(side_digest[field])

        out.append(
            "TABLE {name} java={jstate} native={nstate} "
            "count_java={jc} count_native={nc} keyfnv_java={jk} keyfnv_native={nk} "
            "bodyfnv_java={jb} bodyfnv_native={nb} verdict={verdict}".format(
                name=table,
                jstate="digest" if jd else ("error" if jerr else ("absent" if jabsent else "missing")),
                nstate="digest" if nd else ("error" if nerr else ("absent" if nabsent else "missing")),
                jc=fmt(jd, "count"),
                nc=fmt(nd, "count"),
                jk=fmt_hex(jd, "keyfnv"),
                nk=fmt_hex(nd, "keyfnv"),
                jb=fmt_hex(jd, "bodyfnv"),
                nb=fmt_hex(nd, "bodyfnv"),
                verdict=verdict,
            )
        )

        if verdict == "DIFF":
            if jerr:
                reasons.append(f"{table}: java error={jerr}")
            if nerr:
                reasons.append(f"{table}: native error={nerr}")
            if jd and nd:
                if jd["count"] != nd["count"]:
                    reasons.append(f"{table}: count java={jd['count']} native={nd['count']}")
                if jd["keyfnv"] != nd["keyfnv"]:
                    reasons.append(
                        f"{table}: keyfnv java={hex16(jd['keyfnv'])} native={hex16(nd['keyfnv'])}"
                    )
                if jd["bodyfnv"] != nd["bodyfnv"]:
                    reasons.append(
                        f"{table}: bodyfnv java={hex16(jd['bodyfnv'])} native={hex16(nd['bodyfnv'])}"
                    )
        elif verdict == "PRESENCE_DIFF":
            reasons.append(
                f"{table}: presence java={'present' if jpresent else 'absent'} "
                f"native={'present' if npresent else 'absent'}"
            )
        elif verdict == "ABSENT":
            out.append(f"ABSENT {table} java={jwhy} native={nwhy}")
        elif verdict == "NO_LEG":
            reasons.append(
                f"{table}: no digest from java={'yes' if jd else 'no'} native={'yes' if nd else 'no'}"
            )

        mode, compared, row_diffs = compare_rows(
            table, java_side, native_side, out, args.max_diffs, stats
        )
        if mode == "compared":
            out.append(f"ROWS {table} mode=compared compared={compared} diffs={len(row_diffs)}")
            if row_diffs:
                reasons.append(f"{table}: row diffs={len(row_diffs)}")
            if jd is not None and compared != jd["count"]:
                out.append(
                    f"ROWS {table} coverage=partial compared={compared} count={jd['count']}"
                )
                reasons.append(
                    f"{table}: row coverage compared={compared} count={jd['count']} "
                    "(逐行腿未覆盖全表时不得声称逐行等价)"
                )
        elif mode == "one-sided":
            out.append(f"ROWS {table} mode=one-sided diffs=na")
            reasons.append(f"{table}: row-leg-one-sided")
        else:
            out.append(f"ROWS {table} mode=off diffs=na")

        if table in expected:
            actual = jd["count"] if jd else (nd["count"] if nd else None)
            if actual != expected[table]:
                reasons.append(f"{table}: expect count={expected[table]} actual={actual}")
                out.append(f"EXPECT {table} pinned={expected[table]} actual={actual} drift=1")

    failed = bool(reasons) or counts["MATCH"] == 0
    out.append(
        "SUMMARY tables={tables} match={match} empty={empty} absent={absent} diff={diff} "
        "presence_diff={presence_diff} no_leg={no_leg} rows_compared={rows_compared} "
        "row_diffs={row_diffs} expect_drift={drift}".format(
            tables=len(tables),
            match=counts["MATCH"],
            empty=counts["EMPTY"],
            absent=counts["ABSENT"],
            diff=counts["DIFF"],
            presence_diff=counts["PRESENCE_DIFF"],
            no_leg=counts["NO_LEG"],
            rows_compared=stats["rows_compared"],
            row_diffs=stats["row_diffs"],
            drift=sum(1 for reason in reasons if ": expect count=" in reason),
        )
    )
    for reason in reasons:
        out.append("REASON " + reason)
    if not reasons and counts["MATCH"] == 0:
        out.append("REASON no table produced a substantive MATCH (count>0)")
    out.append(
        "JUDGE match_requires=count_equal_and_positive_and_keyfnv_bodyfnv_equal "
        "empty_proves_nothing=1 absent_proves_nothing=1"
    )
    out.append("RESULT: " + ("FAIL" if failed else "PASS"))

    text = "\n".join(out) + "\n"
    sys.stdout.write(text)
    if args.out:
        with open(args.out, "w", encoding="utf-8") as handle:
            handle.write(text)
    return 1 if failed else 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except SystemExit:
        raise
    except Exception as exc:  # 解析失败必须是显式的，不能静默 PASS
        print(f"RESULT: FAIL reason=diff-error {exc}")
        sys.exit(2)
