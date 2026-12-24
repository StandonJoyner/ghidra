#!/usr/bin/env python3
"""LS-5d M2c verdict calculator (design §4.2.2 D1-D6).

Reads the committed text artifacts under an evidence root and writes
`m2c-summary.txt` + `m2c-verdict.json` next to the corpus directories. It never
reads `.gbf` files or raw traces, so the committed evidence is enough to
recompute the matrix.

Unit counts (design §4.2.2): D1 16, D2 8, D3 8, D4 24, D5 4, D6 2.
"""

import json
import os
import re
import sys

TABLES = ["Default Settings", "Default Settings Names",
          "Instance Settings", "Instance Settings Names"]
MAIN = ["Default Settings", "Instance Settings"]
NAMES = ["Default Settings Names", "Instance Settings Names"]
DIGEST_RE = re.compile(r"^DIGEST (\S.*?) count=(\d+) keyfnv=([0-9a-f]+) bodyfnv=([0-9a-f]+)$")
MULTISET_RE = re.compile(r"^MULTISET (.+?) a_count=(\d+) b_count=(\d+) a_fnv=(\S+) b_fnv=(\S+) equal=(\d+)$")
COUNTER_NAMES = ["rowReads", "nativeDecodes", "javaDecodes", "fullScans", "rowWrites",
                 "rowDeletes", "nameWrites", "bulkClears", "rangeDeletes"]
BASELINES = {
    "npp": {
        "write-lines": 59,
        "write-sha256": "c456bf3f3b3f1f014887dae9957aa5990bf0714f5f1cf8051852eb900b99790b",
        "read-lines": 44533,
        "read-sha256": "a160f07fa1013d8c8e80254fdb1c2943eb7a3405c335696192f27d576bb2b844",
    },
    "node": {
        "write-lines": 59,
        "write-sha256": "7c0a10286efcf4972515fd36108434258287a478cf06b6803bbdd086eaad6638",
        "read-lines": 245277,
        "read-sha256": "dc0028c3f595c64796e29e963d93afbbeec9b4254c916523acd1a945cd8e6527",
    },
}


def read(path):
    with open(path, "r", encoding="utf-8") as f:
        return f.read()


def digests(path):
    """label -> (count, keyfnv, bodyfnv); last line wins."""
    out = {}
    if not os.path.isfile(path):
        return out
    for line in read(path).splitlines():
        m = DIGEST_RE.match(line.strip())
        if m:
            out[m.group(1)] = (int(m.group(2)), m.group(3), m.group(4))
    return out


def multiset(path):
    out = {}
    if not os.path.isfile(path):
        return out
    for line in read(path).splitlines():
        m = MULTISET_RE.match(line.strip())
        if m:
            out[m.group(1)] = m.group(6) == "1"
    return out


def logkey(path, prefix):
    out = []
    if not os.path.isfile(path):
        return out
    for line in read(path).splitlines():
        if line.startswith(prefix):
            out.append(line)
    return out


def same_rows(a, b):
    if not (os.path.isfile(a) and os.path.isfile(b)):
        return False
    return read(a) == read(b)


def main(root):
    units = []

    def unit(criterion, tag, leg, name, ok, detail):
        units.append({"criterion": criterion, "corpus": tag, "leg": leg,
                      "unit": name, "pass": bool(ok), "detail": detail})

    for tag in ("npp", "node"):
        base = os.path.join(root, tag)
        # ---------------- D1: two legs, four tables ----------------
        jd = digests(os.path.join(base, "java", "baseline-digest-1.txt"))
        nd = digests(os.path.join(base, "native", "baseline-digest-1.txt"))
        for table in TABLES:
            a = jd.get(table)
            b = nd.get(table)
            ok = a is not None and b is not None and a == b and a[0] > 0
            for leg in ("java", "native"):
                unit("D1", tag, leg, table, ok,
                     "java=%s native=%s" % (a, b))

        # ---------------- D2: two #0 siblings per leg ----------------
        for leg in ("java", "native"):
            legdir = os.path.join(base, leg)
            dd = digests(os.path.join(legdir, "baseline-digest-1.txt"))
            ms = multiset(os.path.join(legdir, "switchoff-read-digest.txt"))
            for table in MAIN:
                idx = table + "#0"
                main_c = dd.get(table, (None,))[0]
                idx_c = dd.get(idx, (None,))[0]
                other = "native" if leg == "java" else "java"
                od = digests(os.path.join(base, other, "baseline-digest-1.txt"))
                ok = (main_c is not None and idx_c is not None and main_c == idx_c
                      and ms.get(table) is True and dd.get(idx) == od.get(idx))
                unit("D2", tag, leg, idx, ok,
                     "main=%s index=%s multiset=%s cross-leg=%s" %
                     (main_c, idx_c, ms.get(table), dd.get(idx) == od.get(idx)))

        # ---------------- D3: name tables ----------------
        for leg in ("java", "native"):
            legdir = os.path.join(base, leg)
            dd = digests(os.path.join(legdir, "baseline-digest-1.txt"))
            plog = os.path.join(legdir, "baseline-payload.log")
            first = logkey(plog, "NAME-FIRST")
            stable = logkey(plog, "NAMES-STABLE")
            other = "native" if leg == "java" else "java"
            od = digests(os.path.join(base, other, "baseline-digest-1.txt"))
            for table in NAMES:
                tok = table.replace(" ", "_")
                main_tok = table[:-len(" Names")].replace(" ", "_")
                first_ok = any((" %s:index=1" % main_tok) in line for line in first)
                stable_ok = any(("main=%s " % main_tok) in line and line.endswith("equal=true")
                                for line in stable)
                ok = first_ok and stable_ok and dd.get(table) == od.get(table)
                unit("D3", tag, leg, table, ok,
                     "first-index-1=%s digest-stable=%s cross-leg=%s" %
                     (first_ok, stable_ok, dd.get(table) == od.get(table)))

        # ---------------- D4: 6 labels x 2 directions ----------------
        nlog = os.path.join(base, "native", "baseline-payload.log")
        injvm = {}
        if os.path.isfile(nlog):
            for line in read(nlog).splitlines():
                m = DIGEST_RE.match(line.strip())
                if m:
                    injvm[m.group(1)] = (int(m.group(2)), m.group(3), m.group(4))
        sout = digests(os.path.join(base, "native", "switchoff-read-digest.txt"))
        for label in TABLES + ["Default Settings#0", "Instance Settings#0"]:
            rows_ok = True
            if "#0" not in label:
                tok = label.replace(" ", "_")
                rows_ok = same_rows(os.path.join(base, "native", "rows-%s.txt" % tok),
                                    os.path.join(base, "native", "read-rows-%s.txt" % tok))
            else:
                tok = label.split("#")[0].replace(" ", "_")
                rows_ok = same_rows(os.path.join(base, "native", "rows-%s-idx0.txt" % tok),
                                    os.path.join(base, "native", "read-rows-%s-idx0.txt" % tok))
            ok = injvm.get(label) is not None and injvm.get(label) == sout.get(label) and rows_ok
            unit("D4-A", tag, "native", label, ok,
                 "in-jvm=%s switchoff-read=%s rows=%s" %
                 (injvm.get(label), sout.get(label), rows_ok))

        vexit = os.path.join(base, "java", "verify.exit")
        vtxt = os.path.join(base, "java", "verify.txt")
        exit_ok = os.path.isfile(vexit) and read(vexit).strip() == "0"
        text = read(vtxt) if os.path.isfile(vtxt) else ""
        passes = re.findall(r"^VERIFY (.+?) PASS count=\d+$", text, re.M)
        result_ok = "RESULT: PASS" in text
        for label in TABLES + ["Default Settings#0", "Instance Settings#0"]:
            ok = exit_ok and result_ok and label in passes
            unit("D4-B", tag, "java", label, ok,
                 "exit0=%s result-pass=%s verify=%s" % (exit_ok, result_ok, label in passes))

        # ---------------- D5: undo/redo per leg ----------------
        for leg in ("java", "native"):
            legdir = os.path.join(base, leg)
            b1 = digests(os.path.join(legdir, "undoredo-baseline-digest-1.txt"))
            b2 = digests(os.path.join(legdir, "undoredo-baseline-digest-2.txt"))
            f1 = digests(os.path.join(legdir, "undoredo-final-digest-1.txt"))
            f2 = digests(os.path.join(legdir, "undoredo-final-digest-2.txt"))
            labels = set(b1) | set(f1)
            undo_log = os.path.join(legdir, "undoredo-payload.log")
            undid = os.path.isfile(undo_log) and "UNDO true REDO true" in read(undo_log)
            ok = (len(labels) == 6 and b1 == f1 == b2 == f2 and undid)
            unit("D5", tag, leg, "undo-redo+2x-digest", ok,
                 "undo-redo=%s baseline==final=%s self-consistent=%s" %
                 (undid, b1 == f1, b2 == f2 and f1 == f2))

        # ---------------- D6: switch-off traces ----------------
        tfile = os.path.join(base, "switchoff", "trace-sha256.txt")
        cfile = os.path.join(base, "switchoff", "counters.txt")
        info = {}
        if os.path.isfile(tfile):
            for line in read(tfile).splitlines():
                if "=" in line:
                    k, v = line.split("=", 1)
                    info[k.strip()] = v.strip()
        base_info = BASELINES[tag]
        trace_ok = (info.get("write-trace-lines") == str(base_info["write-lines"])
                    and info.get("write-trace-sha256") == base_info["write-sha256"]
                    and info.get("read-trace-lines") == str(base_info["read-lines"])
                    and info.get("read-trace-sha256") == base_info["read-sha256"])
        zeros = True
        nlines = 0
        if os.path.isfile(cfile):
            for line in read(cfile).splitlines():
                if not line.startswith("COUNTERS"):
                    continue
                nlines += 1
                for name in COUNTER_NAMES:
                    m = re.search(r"\b%s=(\d+)" % name, line)
                    if not m or m.group(1) != "0":
                        zeros = False
        ok = trace_ok and zeros and nlines > 0
        unit("D6", tag, "switchoff", "traces+zero-counters", ok,
             "trace-baseline=%s counters-zero=%s counter-lines=%d" %
             (trace_ok, zeros, nlines))

    totals = {}
    for u in units:
        t = totals.setdefault(u["criterion"], {"total": 0, "pass": 0})
        t["total"] += 1
        t["pass"] += 1 if u["pass"] else 0

    expected = {"D1": 16, "D2": 8, "D3": 8, "D4-A": 12, "D4-B": 12, "D5": 4, "D6": 2}
    lines = []
    all_ok = True
    for crit in ("D1", "D2", "D3", "D4-A", "D4-B", "D5", "D6"):
        t = totals.get(crit, {"total": 0, "pass": 0})
        crit_ok = t["total"] == expected[crit] and t["pass"] == t["total"]
        all_ok = all_ok and crit_ok
        name = "D4" if crit.startswith("D4") else crit
        lines.append("%s %s pass=%d/%d expected=%d" %
                     ("PASS" if crit_ok else "FAIL", crit, t["pass"], t["total"],
                      expected[crit]))
    d4_pass = sum(1 for u in units if u["criterion"].startswith("D4") and u["pass"])
    d4_total = sum(1 for u in units if u["criterion"].startswith("D4"))
    # D4 is one criterion with 24 units; rewrite the two rows as a single one.
    lines = [l for l in lines if not l.startswith(("PASS D4-A", "FAIL D4-A",
                                                   "PASS D4-B", "FAIL D4-B"))]
    lines.insert(3, "%s D4 pass=%d/%d expected=24" %
                 ("PASS" if d4_pass == 24 and d4_total == 24 else "FAIL", d4_pass, d4_total))
    lines.append("M2 %s" % ("PASS" if all_ok else "FAIL"))

    verdict = {"all-pass": all_ok, "criteria": totals, "units": units}
    with open(os.path.join(root, "m2c-verdict.json"), "w", encoding="utf-8") as f:
        json.dump(verdict, f, indent=2, sort_keys=True)
    with open(os.path.join(root, "m2c-summary.txt"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 0 if all_ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1] if len(sys.argv) > 1 else "."))
