#!/usr/bin/env bash
# LS-7 M3 criterion 5: non-degradation rerun of the two native-caliber suites.
#
# Anchor (design §4.5, same caliber as LS-6 M3 / DA220):
#   :DB:test                643 / 0 / 0 / 30
#   :SoftwareModeling:test  1205 / 0 / 0 / 3
# (takes / failures / errors / skipped). "以动工前同 run 复跑为准": the LS-7
# pre-work reading was 1210 / 0 / 0 / 4 -- the 5 extra takes are tests that only
# increase `takes`, and the 4th skip is the `dbdump`-not-exposed environment skip
# (once exposed that case PASSes, so 0/0/3 is the equivalent reading). The skip
# counts are checked against the JUnit XML, never against the prose.
#
# Caliber (DA229 §四): native init scripts, one DLL, offline:
#   ./gradlew --offline --console=plain \
#       -I docs/programdb/tools/native-mem.init.gradle \
#       -I docs/programdb/tools/native-table-module.init.gradle \
#       :DB:test :SoftwareModeling:test
#
# Judgement (fatal on any miss, never a warning):
#   * failures == 0 and errors == 0 in both modules,
#   * takes >= the anchor (new tests may only increase the count),
#   * skipped <= anchor + the one allowed environment skip,
#   * failure set new=0 gone=0 against the anchor (empty by default).
# Gradle's exit code is recorded for the report, never used as the verdict: the
# JUnit XML is the evidence (a green build with a silently skipped case is not).
#
# The no-baseline skip list is copied VERBATIM from
# `docs/programdb/tools/ls6-m3/run-ls6-m3-nondegradation.sh` (ANCHOR_SKIPS),
# which was transcribed from the recorded baseline's JUnit XML
# (`nondegradation-baseline.json`, run 51050294492, artifact 17546610150). No
# name here was typed by hand or inferred; if the LS-7 pre-work rerun's XML has
# a different skip set, run once with RECORD=1 and gate with BASELINE_JSON.
#
# "以动工前同 run 复跑为准": run once with RECORD=1 (writes
# `nondegradation-baseline.json` next to the evidence), then gate with
# BASELINE_JSON pointing at that file. Without a baseline file the pinned
# anchors above are used together with the known anchor skip sets below (DB 30 /
# SM 3). The chosen skip list is printed in the log and in the report. The gate
# itself is not relaxed: failure-set new/gone must stay 0, and the only extra
# skip allowed on top of the anchor set is ALLOWED_EXTRA_SKIP (the dbdump
# environment skip).
#
# Usage:
#   EVIDENCE=<.../<YYYYMMDD>-m3> [GRADLEW=./gradlew] [BASELINE_JSON=...] \
#   [DB_ANCHOR=643/0/0/30] [SM_ANCHOR=1205/0/0/3] [RECORD=1] \
#   ./run-ls7-m3-nondegradation.sh
# Exit: 0 = PASS; 1 = FAIL; 3 = ENV-GAP.

set -u

EVIDENCE=${EVIDENCE:-}
GRADLEW=${GRADLEW:-$PWD/gradlew}
INIT_MEM=${INIT_MEM:-docs/programdb/tools/native-mem.init.gradle}
INIT_TABLE=${INIT_TABLE:-docs/programdb/tools/native-table-module.init.gradle}
DB_ANCHOR=${DB_ANCHOR:-643/0/0/30}
SM_ANCHOR=${SM_ANCHOR:-1205/0/0/3}
BASELINE_JSON=${BASELINE_JSON:-}
RECORD=${RECORD:-0}
DB_RESULTS=${DB_RESULTS:-Ghidra/Framework/DB/build/test-results/test}
SM_RESULTS=${SM_RESULTS:-Ghidra/Framework/SoftwareModeling/build/test-results/test}
# Environment skip that may appear on top of the anchor (dbdump not built).
ALLOWED_EXTRA_SKIP=${ALLOWED_EXTRA_SKIP:-SignatureClusterProductWiringDiffTest#productWiringLegsAndNoJvmReadAgree}
LOG="$EVIDENCE/nondegradation-gradle.log"
OBS="$EVIDENCE/nondegradation-observed.json"
REPORT="$EVIDENCE/nondegradation-report.md"
ANCHOR_FILE="$EVIDENCE/nondegradation-baseline.json"

fatal() { echo "LS7-M3-NONDEG: FAIL $*" >&2; exit 1; }

missing=()
[ -n "$EVIDENCE" ] || missing+=("EVIDENCE（未设置）")
[ -x "$GRADLEW" ] || missing+=("$GRADLEW（不可执行）")
[ -f "$INIT_MEM" ] || missing+=("$INIT_MEM")
[ -f "$INIT_TABLE" ] || missing+=("$INIT_TABLE")
if [ -n "$BASELINE_JSON" ] && [ ! -f "$BASELINE_JSON" ]; then
	missing+=("$BASELINE_JSON（基线文件不存在）")
fi
if [ "${#missing[@]}" -ne 0 ]; then
	echo "LS7-M3-NONDEG: BLOCKED env-gap" >&2
	for item in "${missing[@]}"; do echo "  missing: $item" >&2; done
	exit 3
fi
mkdir -p "$EVIDENCE"

echo "LS7-M3-NONDEG: running :DB:test :SoftwareModeling:test（native caliber, offline）"
"$GRADLEW" --offline --console=plain -I "$INIT_MEM" -I "$INIT_TABLE" \
	:DB:test :SoftwareModeling:test >"$LOG" 2>&1
GRADLE_RC=$?
echo "LS7-M3-NONDEG: gradle exit=$GRADLE_RC（只作记录，判定看 JUnit XML）"

python3 - "$DB_RESULTS" "$SM_RESULTS" "$OBS" <<'PY'
import glob, json, os, sys
import xml.etree.ElementTree as ET

db_dir, sm_dir, out = sys.argv[1:4]


def scan(directory):
    totals = {"tests": 0, "failures": 0, "errors": 0, "skipped": 0}
    failed, skipped, files = [], [], 0
    for path in sorted(glob.glob(os.path.join(directory, "TEST-*.xml"))):
        files += 1
        try:
            root = ET.parse(path).getroot()
        except ET.ParseError as exc:
            raise SystemExit(f"ERROR: cannot parse {path}: {exc}")
        suites = [root] if root.tag == "testsuite" else root.findall("testsuite")
        for suite in suites:
            for key in totals:
                totals[key] += int(suite.get(key, "0") or 0)
            for case in suite.findall("testcase"):
                name = f"{case.get('classname', '?')}#{case.get('name', '?')}"
                if case.find("failure") is not None or case.find("error") is not None:
                    failed.append(name)
                elif case.find("skipped") is not None:
                    skipped.append(name)
    return {
        "dir": directory,
        "files": files,
        "tests": totals["tests"],
        "failures": totals["failures"],
        "errors": totals["errors"],
        "skipped": totals["skipped"],
        "failureSet": sorted(set(failed)),
        "skippedSet": sorted(set(skipped)),
    }


observed = {"db": scan(db_dir), "sm": scan(sm_dir)}
for key in ("db", "sm"):
    if observed[key]["files"] == 0:
        raise SystemExit(f"ERROR: no TEST-*.xml under {observed[key]['dir']}（测试没跑或结果目录不对）")
with open(out, "w", encoding="utf-8", newline="\n") as handle:
    json.dump(observed, handle, indent=2, sort_keys=True)
    handle.write("\n")
for key in ("db", "sm"):
    part = observed[key]
    print(f"observed {key}: tests={part['tests']} failures={part['failures']} "
          f"errors={part['errors']} skipped={part['skipped']} files={part['files']}")
PY
[ $? -eq 0 ] || fatal "cannot read the JUnit XML（见 $OBS）"

if [ "$RECORD" = "1" ]; then
	cp "$OBS" "$ANCHOR_FILE"
	echo "LS7-M3-NONDEG: baseline recorded -> $ANCHOR_FILE"
	echo "LS7-M3-NONDEG: RESULT PASS (record mode; no gate applied)"
	exit 0
fi

BASELINE_ARG=${BASELINE_JSON:-none}
if [ -z "$BASELINE_JSON" ]; then
	echo "LS7-M3-NONDEG: skip 名单=锚点内置名单（DB 30 / SM 3；逐字转写自 run 51050294492 的 JUnit XML）"
else
	echo "LS7-M3-NONDEG: skip 名单=基线文件 $BASELINE_JSON"
fi
python3 - "$OBS" "$BASELINE_ARG" "$DB_ANCHOR" "$SM_ANCHOR" "$ALLOWED_EXTRA_SKIP" "$REPORT" <<'PY'
import json, sys

obs_path, baseline_path, db_anchor, sm_anchor, allowed_extra, report_path = sys.argv[1:7]

# Known skip sets for the no-baseline path: copied verbatim from
# docs/programdb/tools/ls6-m3/run-ls6-m3-nondegradation.sh, which transcribed
# them from the 20261222-m3 recorded baseline (run 51050294492, artifact
# 17546610150). The 4th SM skip there is
# SignatureClusterProductWiringDiffTest#productWiringLegsAndNoJvmReadAgree,
# carried by ALLOWED_EXTRA_SKIP and therefore not repeated here.
ANCHOR_SKIPS = {
    "db": [
        "db.NativeAddressMapTest#closedHandleIsRejected",
        "db.NativeAddressMapTest#imageBaseShiftIsAppliedOnDecode",
        "db.NativeAddressMapTest#memoryRelocatableAndAbsolute",
        "db.NativeAddressMapTest#missingBaseMatchesJavaInvalidKey",
        "db.NativeAddressMapTest#noAddressAndExtFrom",
        "db.NativeAddressMapTest#nonMemoryKeyRangeUsesTypeEncoding",
        "db.NativeAddressMapTest#rangeCrossingSegmentBoundarySplits",
        "db.NativeAddressMapTest#registerAndStackGoldens",
        "db.NativeAddressMapTest#secondSegmentUsesItsBaseIndex",
        "db.NativeAddressMapTest#singleSegmentKeyRange",
        "db.NativeAddressMapTest#variableExternalAndHashGoldens",
        "db.NativeCodeViewIsolationTest#aSecondBindingDoesNotTakeOverTheFirstView",
        "db.NativeCodeViewTest#bindRejectsAJavaTable",
        "db.NativeCodeViewTest#cursorsWalkMultiRangesWithoutDuplicates",
        "db.NativeCodeViewTest#failedDowncallDoesNotCountAsCompleted",
        "db.NativeCodeViewTest#missingKeyReportsFoundFalse",
        "db.NativeCodeViewTest#oldHandlesFailLoudlyAfterResetNativeStorage",
        "db.NativeCodeViewTest#pointAndBoundaryReads",
        "db.NativeCodeViewTest#pointReadCrossesTheBoundaryExactlyOnce",
        "db.NativeCodeViewTest#staleSnapshotIsReportedByBothFacades",
        "db.NativeCodeViewTest#variableBlobsAndNulls",
        "db.NativeCodeViewTest#variableCursorsBatchAndRetrySmallBuffers",
        "db.NativeTablePersistenceTest#javaAndNativeExchangePersistedFixedTables",
        "db.NativeTablePersistenceTest#javaAndNativeExchangePersistedVariableSparseTables",
        "db.NativeTablePersistenceTest#nativeReloadReopensStorageWithoutPins",
        "db.NativeTablePersistenceTest#nativeTransactionsUndoRedoSaveAndSaveAsInvalidateCursors",
        "db.NativeTablePersistenceTest#productionFfmCursorContractUsesPersistentTree",
        "db.TableStorageRoutingTest#testResetNativeStoragesOnlyWhenHandleChanges",
        "db.TableStorageRoutingTest#testSaveAsKeepsStorageWhenNativeHandleIsUnchanged",
        "db.TableStorageRoutingTest#testUnsupportedSchemaFallsBack",
    ],
    "sm": [
        "ghidra.app.plugin.assembler.sleigh.dsPIC30FAssemblyTest#testAssemble_clr_b_W4",
        "ghidra.app.plugin.assembler.sleigh.x86AssemblyTest#testAssemble_ADD_ECX_mEBX_n0x8m",
        "ghidra.util.charset.CharsetInfoManagerTest#generateCharsetInfoFile",
    ],
}


def parse_anchor(text):
    parts = text.split("/")
    if len(parts) != 4 or not all(p.isdigit() for p in parts):
        raise SystemExit(f"ERROR: anchor must be takes/failures/errors/skipped: {text}")
    takes, failures, errors, skipped = (int(p) for p in parts)
    return {
        "tests": takes, "failures": failures, "errors": errors, "skipped": skipped,
        "failureSet": [], "skippedSet": [],
    }


anchors = {"db": parse_anchor(db_anchor), "sm": parse_anchor(sm_anchor)}
if baseline_path != "none":
    with open(baseline_path, encoding="utf-8") as handle:
        loaded = json.load(handle)
    for key in ("db", "sm"):
        anchors[key] = loaded[key]
    skip_mode = f"基线文件 {baseline_path}"
else:
    for key, label in (("db", "DB"), ("sm", "SM")):
        known = ANCHOR_SKIPS[key]
        if len(known) != anchors[key]["skipped"]:
            raise SystemExit(
                f"ERROR: 内置 {label} skip 名单 {len(known)} 条与锚点 skipped="
                f"{anchors[key]['skipped']} 不一致；请改用 BASELINE_JSON")
        anchors[key]["skippedSet"] = list(known)
    skip_mode = "锚点数字 + 内置已知 skip 名单（DB 30 / SM 3；run 51050294492 基线，逐字转写）"

with open(obs_path, encoding="utf-8") as handle:
    observed = json.load(handle)

allowed = {allowed_extra} if allowed_extra else set()


def is_allowed(name):
    """The JUnit XML carries the fully-qualified class name; the allow list may be short."""
    return any(name == pattern or name.endswith("." + pattern) for pattern in allowed)


lines = ["# LS-7 M3 非退化复跑（判据 5）", ""]
lines.append(f"- skip 名单：{skip_mode}")
lines.append("- 锚点：`:DB:test` 643/0/0/30；`:SoftwareModeling:test` 1205/0/0/3（最近实测 1210/0/0/4，多出的 4 个 skip 只允许下列环境 skip）")
lines.append("")
lines.append("| 套件 | 实测 tests/failures/errors/skipped | 锚点 | 失败集 new/gone |")
lines.append("|---|---|---|---|")
ok = True
for key, label in (("db", ":DB:test"), ("sm", ":SoftwareModeling:test")):
    got, anchor = observed[key], anchors[key]
    new = sorted(set(got["failureSet"]) - set(anchor["failureSet"]))
    gone = sorted(set(anchor["failureSet"]) - set(got["failureSet"]))
    extra_skips = sorted(set(got["skippedSet"]) - set(anchor["skippedSet"]))
    unruly_skips = [name for name in extra_skips if not is_allowed(name)]
    allowed_skips = len(extra_skips) - len(unruly_skips)
    verdict = []
    if got["failures"] != 0:
        verdict.append(f"failures={got['failures']}")
    if got["errors"] != 0:
        verdict.append(f"errors={got['errors']}")
    if got["tests"] < anchor["tests"]:
        verdict.append(f"tests={got['tests']} < anchor {anchor['tests']}")
    if got["skipped"] > anchor["skipped"] + allowed_skips:
        verdict.append(f"skipped={got['skipped']} > anchor {anchor['skipped']} + allowed {allowed_skips}")
    if unruly_skips:
        verdict.append("unexpected skips: " + ", ".join(unruly_skips[:5]))
    if new or gone:
        verdict.append(f"failure-set new={len(new)} gone={len(gone)}")
    if verdict:
        ok = False
    lines.append(
        f"| {label} | {got['tests']} / {got['failures']} / {got['errors']} / {got['skipped']} "
        f"| {anchor['tests']}/{anchor['failures']}/{anchor['errors']}/{anchor['skipped']} "
        f"| {len(new)} / {len(gone)} |"
    )
    if verdict:
        lines.append(f"| {label} 判定 | FAIL: {'; '.join(verdict)} | | |")
    else:
        lines.append(f"| {label} 判定 | PASS | | |")
    if extra_skips:
        lines.append(f"| {label} 额外 skip | {', '.join(extra_skips)} | | |")
lines += [
    "",
    "- 口径：`native-mem.init.gradle` + `native-table-module.init.gradle`，`:DB:test` 与 `:SoftwareModeling:test`。",
    "- 判定只看 JUnit XML（Gradle exit 只作记录）；`dbdump` 未暴露造成的环境 skip 记 1 条，暴露后该例 PASS，等价 `0/0/3`。",
    "- 历史值 `638/6/0/30`（`d125fc99`，DA219）不用于本判据。",
    "",
    f"RESULT: {'PASS' if ok else 'FAIL'}",
]
with open(report_path, "w", encoding="utf-8", newline="\n") as handle:
    handle.write("\n".join(lines) + "\n")
print("\n".join(lines))
sys.exit(0 if ok else 1)
PY
VERDICT_RC=$?
{
	echo "gradle-exit: $GRADLE_RC"
	echo "gates: DB_ANCHOR=$DB_ANCHOR SM_ANCHOR=$SM_ANCHOR baseline=${BASELINE_JSON:-pinned} allowed-extra-skip=$ALLOWED_EXTRA_SKIP"
} >>"$REPORT"
[ "$VERDICT_RC" -eq 0 ] || fatal "non-degradation gate failed（见 $REPORT）"
echo "LS7-M3-NONDEG: PASS（见 $REPORT）"
