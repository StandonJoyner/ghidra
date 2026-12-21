#!/usr/bin/env bash
# LS-8 M2 write-path pair (ruling 2026-12-21: scope A counters, L1 legs, C2 criteria).
#
# Legs (L1, same shape as M1-B): the three global native switches stay on for both
# legs; the legs differ only in ghidra.db.nativeL2IndexRow.enabled and
# ghidra.db.nativeRelocationRowCodec.enabled. A Java-row leg cannot be built after
# C7 (M1-B proved it over five runs), so M2 does not claim one.
#
# Per leg:
#   1. copy the source project (both legs start byte-identical),
#   2. writable pass: RelocationWritePayload adds the constructed matrix, the
#      program saves, RelocationWiringCounters records the write-pass counters,
#   3. read-only pass on that saved database: RelocationReadTrace + wiring counters
#      + TableDigest (main table) + TableRawDigest -StoredKeys (index),
#   4. dbdump --verify against both oracles.
#
# C2 criteria (all must hold):
#   * both legs' read traces are byte-identical except the LEG line and the derived
#     TRACE-FNV line,
#   * both legs' main and index DIGEST lines are byte-identical,
#   * fallbackWarnings=0 in both passes of both legs (read from the db counter; it is
#     not an LS-8 M2 counter and is not domain-attributed),
#   * index row count == main table row count in every leg.
#
# Usage: TAG=<npp|node> SOURCE_PROJECT=... PROGRAM=... EVIDENCE=... DBDUMP=... \
#        HEADLESS=... DLL=... SCRIPTS=... ./run-ls8-reloc-write-pair.sh
# Exit: 0 = every criterion holds; 1 = FAIL.

set -u

TAG=${TAG:?}
SOURCE_PROJECT=${SOURCE_PROJECT:?}
PROGRAM=${PROGRAM:?}
EVIDENCE=${EVIDENCE:?}
DBDUMP=${DBDUMP:?}
HEADLESS=${HEADLESS:?}
DLL=${DLL:?}
SCRIPTS=${SCRIPTS:?}
PROJECT_NAME=${PROJECT_NAME:-ls8-m2}
WORK=${WORK:-$PWD/build/ls8-m2/$TAG}
TABLES=Relocations

fatal() { echo "LS8-M2: FAIL $*" >&2; exit 1; }

DBDIR="$SOURCE_PROJECT/$PROJECT_NAME.rep/idata/00/~00000000.db"
[ -d "$DBDIR" ] || fatal "saved database directory missing: $DBDIR"
SRC_DB=$(find "$DBDIR" -maxdepth 1 -name '*.gbf' -printf '%T@ %p\n' | sort -n | tail -1 | cut -d' ' -f2-)
[ -n "$SRC_DB" ] || fatal "no .gbf under $DBDIR"
SRC_SHA=$(sha256sum "$SRC_DB" | cut -d' ' -f1)
DLL_SHA=$(sha256sum "$DLL" | cut -d' ' -f1)

set_leg() {
	on=$1
	local sw="-Dghidra.db.nativeBufferMgr.enabled=true -Dghidra.db.nativeManaged.enabled=true -Dghidra.db.nativeTable.enabled=true"
	sw="$sw -Dghidra.db.nativeL2IndexRow.enabled=$on -Dghidra.db.nativeRelocationRowCodec.enabled=$on"
	export GHIDRA_JAVA_OPTIONS="-Xmx6g --enable-native-access=ALL-UNNAMED -Dghidra.db.nativeBufferMgr.dll=$DLL -Dghidra.db.nativeManaged.dll=$DLL -Dghidra.db.nativeTable.dll=$DLL -Dghidra.db.native.buffers.dll=$DLL $sw"
	export GHIDRA_HEADLESS_JAVA_OPTIONS="$GHIDRA_JAVA_OPTIONS"
	export GHIDRA_HEADLESS_MAXMEM=6G
}

headless() { # $1=project-dir $2=logfile $3=readonly(true|false) rest=args
	local proj=$1 log=$2 readonly=$3
	shift 3
	local ro=""
	[ "$readonly" = true ] && ro="-readOnly"
	"$HEADLESS" "$proj" "$PROJECT_NAME" -process "$PROGRAM" -noanalysis $ro \
		-scriptPath "$SCRIPTS" "$@" >"$log" 2>&1
	local rc=$?
	if [ "$rc" -ne 0 ] || grep -qE 'REPORT SCRIPT ERROR|Open failed' "$log"; then
		return 1
	fi
	return 0
}

newest_db() { # $1=project-dir
	find "$1/$PROJECT_NAME.rep/idata/00/~00000000.db" -maxdepth 1 -name '*.gbf' \
		-printf '%T@ %p\n' 2>/dev/null | sort -n | tail -1 | cut -d' ' -f2-
}

run_leg() { # $1=leg $2=native(true|false) $3=dir
	local leg=$1 native=$2 dir=$3
	mkdir -p "$dir/write"
	local proj="$WORK/$leg/project"
	rm -rf "$WORK/$leg"
	mkdir -p "$proj"
	cp -a "$SOURCE_PROJECT"/. "$proj"/ || fatal "$leg leg: project copy failed"
	set_leg "$native"

	# 1. constructed payload write pass (writable: the program saves on exit)
	headless "$proj" "$dir/$leg-write.log" false \
		-postScript RelocationWritePayload.java "$dir/write" \
		-postScript RelocationWiringCounters.java "$dir/write" \
		|| fatal "$leg leg: payload write pass failed (see $dir/$leg-write.log)"
	local payload
	payload=$(find "$dir/write" -maxdepth 1 -name '*.reloc-payload.txt' | head -1)
	[ -n "$payload" ] || fatal "$leg leg: payload write produced no payload file"
	grep -q 'RESULT: PASS' "$payload" || fatal "$leg leg: payload script did not report PASS"
	cp "$payload" "$dir/payload.txt"
	local write_counters
	write_counters=$(find "$dir/write" -maxdepth 1 -name '*.wiring-counts.txt' | head -1)
	[ -n "$write_counters" ] || fatal "$leg leg: write pass produced no wiring counters"
	cp "$write_counters" "$dir/wiring-counts-write.txt"
	grep -qE 'fallbackWarnings=0$' "$dir/wiring-counts-write.txt" \
		|| fatal "$leg leg: fallbackWarnings != 0 in the write pass (see $dir/wiring-counts-write.txt)"

	local database
	database=$(newest_db "$proj")
	[ -n "$database" ] || fatal "$leg leg: no .gbf after the write pass"
	local db_sha; db_sha=$(sha256sum "$database" | cut -d' ' -f1)

	# 2. read-only evidence pass on the same saved database
	local read_dir="$dir/read"
	mkdir -p "$read_dir"
	headless "$proj" "$dir/$leg-read.log" true \
		-postScript RelocationReadTrace.java "$read_dir" \
		-postScript RelocationWiringCounters.java "$read_dir" \
		-postScript TableDigest.java "$TABLES" \
		-postScript TableRawDigest.java storedkeys "$TABLES" \
		|| fatal "$leg leg: read pass failed (see $dir/$leg-read.log)"

	local trace; trace=$(find "$read_dir" -maxdepth 1 -name '*.reloc-trace.txt' | head -1)
	[ -n "$trace" ] || fatal "$leg leg: read trace missing"
	grep -q 'RESULT: PASS' "$trace" || fatal "$leg leg: RelocationReadTrace did not report PASS"
	cp "$trace" "$dir/read-trace.txt"

	local read_counters
	read_counters=$(find "$read_dir" -maxdepth 1 -name '*.wiring-counts.txt' | head -1)
	[ -n "$read_counters" ] || fatal "$leg leg: read pass produced no wiring counters"
	cp "$read_counters" "$dir/wiring-counts-read.txt"
	grep -qE 'fallbackWarnings=0$' "$dir/wiring-counts-read.txt" \
		|| fatal "$leg leg: fallbackWarnings != 0 in the read pass (see $dir/wiring-counts-read.txt)"

	# GhidraScript.println appends " (GhidraScript)" to every headless log line; dbdump's
	# oracle parser rejects a field without '=', so that suffix must go before the line is
	# written into an oracle (same defect the M1-B port fixed, see ls8-m1b/PORT-NOTES.md).
	grep -E 'DIGEST ' "$dir/$leg-read.log" | sed -E 's/.*(DIGEST )/\1/' \
		| sed -E 's/[[:space:]]+$//' | sed -E 's/[[:space:]]+\([A-Za-z]+\)$//' \
		| grep -v '#' >"$dir/main-digest.txt" || true
	grep -E 'DIGEST ' "$dir/$leg-read.log" | sed -E 's/.*(DIGEST )/\1/' \
		| sed -E 's/[[:space:]]+$//' | sed -E 's/[[:space:]]+\([A-Za-z]+\)$//' \
		| grep '#' >"$dir/index-digest.txt" || true
	[ -s "$dir/main-digest.txt" ] || fatal "$leg leg: no main table DIGEST line"
	[ -s "$dir/index-digest.txt" ] || fatal "$leg leg: no index DIGEST line"

	local main_count index_count
	main_count=$(sed -nE "s/^DIGEST ${TABLES} count=([0-9]+) .*/\1/p" "$dir/main-digest.txt" | head -1)
	index_count=$(sed -nE "s/^DIGEST ${TABLES}#[0-9]+ count=([0-9]+) .*/\1/p" "$dir/index-digest.txt" | head -1)
	[ -n "$main_count" ] && [ -n "$index_count" ] || fatal "$leg leg: cannot parse row counts"
	[ "$main_count" = "$index_count" ] \
		|| fatal "$leg leg: index rows ($index_count) != main rows ($main_count)"

	# 3. both oracles through dbdump --verify (Rust decides pass/fail)
	local identity bytes
	identity=$("$DBDUMP" "$database" --identity 2>/dev/null | tr -d '\r' | tail -1)
	[[ "$identity" =~ ^IDENTITY[[:space:]]+basename=[^[:space:]]+[[:space:]]+bytes=([0-9]+)[[:space:]]+fnv=[0-9a-f]{16}$ ]] \
		|| fatal "$leg leg: dbdump --identity did not report a fingerprint: '$identity'"
	bytes=${BASH_REMATCH[1]}

	{
		echo "${identity/IDENTITY /# db } sha256=$db_sha produced=$(date -u +%Y-%m-%dT%H:%M:%SZ) by=run-ls8-reloc-write-pair.sh storedkeys=1 tag=$TAG leg=$leg"
		cat "$dir/index-digest.txt"
	} >"$dir/rawkey-oracle.txt"
	"$DBDUMP" "$database" --verify "$dir/rawkey-oracle.txt" >"$dir/index-verify.out" 2>&1 \
		|| fatal "$leg leg: index verify failed (see $dir/index-verify.out)"

	{
		echo "${identity/IDENTITY /# db } sha256=$db_sha produced=$(date -u +%Y-%m-%dT%H:%M:%SZ) by=run-ls8-reloc-write-pair.sh tag=$TAG leg=$leg"
		cat "$dir/main-digest.txt"
	} >"$dir/main-oracle.txt"
	"$DBDUMP" "$database" --verify "$dir/main-oracle.txt" >"$dir/main-verify.out" 2>&1 \
		|| fatal "$leg leg: main verify failed (see $dir/main-verify.out)"

	{
		echo "tag: $TAG"
		echo "leg: $leg native=$native"
		echo "source-project: $SOURCE_PROJECT"
		echo "source-db-sha256: $SRC_SHA"
		echo "database: $database"
		echo "db-sha256: $db_sha"
		echo "db-bytes: $bytes"
		echo "tables: $TABLES (+ $TABLES#N index)"
		echo "dll-sha256: $DLL_SHA"
		echo "main-rows: $main_count"
		echo "index-rows: $index_count"
		echo "exit: 0"
		echo
		echo '-- main verify --'
		cat "$dir/main-verify.out"
		echo '-- index verify --'
		cat "$dir/index-verify.out"
	} >"$dir/verify.txt"

	python3 - "$leg" "$TAG" "$database" "$bytes" "$db_sha" "$main_count" "$index_count" \
		"$DLL_SHA" >"$dir/store-manifest.json" <<'PY'
import json, sys
leg, tag, db, size, sha, main_count, index_count, dll = sys.argv[1:9]
json.dump({"tag": tag, "leg": leg, "db": db, "bytes": int(size), "sha256": sha,
           "dllSha256": dll, "mainRows": int(main_count), "indexRows": int(index_count),
           "note": "whole-file fingerprint is not a criterion (DA218); it only pairs this run"},
          sys.stdout, indent=2)
print()
PY

	echo "LS8-M2: leg=$leg tag=$TAG main_rows=$main_count index_rows=$index_count db_sha=$db_sha"
}

ROOT="$EVIDENCE/$TAG"
JAVA_DIR="$ROOT/java"
NATIVE_DIR="$ROOT/native"
mkdir -p "$JAVA_DIR" "$NATIVE_DIR"

run_leg java false "$JAVA_DIR"
run_leg native true "$NATIVE_DIR"

# --- C2 comparisons ---------------------------------------------------------
# Trace: line 1 is LEG (the only allowed data delta); TRACE-FNV is derived from the
# lines the probe emits and is excluded as the second allowed delta.
tail -n +2 "$JAVA_DIR/read-trace.txt" | grep -v '^TRACE-FNV ' >"$ROOT/java-trace-cmp.txt"
tail -n +2 "$NATIVE_DIR/read-trace.txt" | grep -v '^TRACE-FNV ' >"$ROOT/native-trace-cmp.txt"
JAVA_LINES=$(grep -c . "$ROOT/java-trace-cmp.txt" || true)
NATIVE_LINES=$(grep -c . "$ROOT/native-trace-cmp.txt" || true)
if cmp -s "$ROOT/java-trace-cmp.txt" "$ROOT/native-trace-cmp.txt"; then
	echo "read-trace: MATCH lines=$JAVA_LINES (LEG and TRACE-FNV excluded)" >"$ROOT/read-trace-diff.txt"
	SAME_TRACE=1
else
	diff -u "$ROOT/java-trace-cmp.txt" "$ROOT/native-trace-cmp.txt" >"$ROOT/read-trace-diff.txt" || true
	SAME_TRACE=0
fi

if cmp -s "$JAVA_DIR/main-digest.txt" "$NATIVE_DIR/main-digest.txt"; then
	echo "main-digest: MATCH" >"$ROOT/main-digest-diff.txt"
	SAME_MAIN=1
else
	diff -u "$JAVA_DIR/main-digest.txt" "$NATIVE_DIR/main-digest.txt" >"$ROOT/main-digest-diff.txt" || true
	SAME_MAIN=0
fi

if cmp -s "$JAVA_DIR/index-digest.txt" "$NATIVE_DIR/index-digest.txt"; then
	echo "index-digest: MATCH" >"$ROOT/index-digest-diff.txt"
	SAME_INDEX=1
else
	diff -u "$JAVA_DIR/index-digest.txt" "$NATIVE_DIR/index-digest.txt" >"$ROOT/index-digest-diff.txt" || true
	SAME_INDEX=0
fi

# payload: line 1 is "LEG requested <five switches>" and therefore differs by construction;
# the rows themselves (POOL / PAYLOAD / PAYLOAD-END / PAYLOAD-SIZE / RESULT) must be byte
# identical, which is what this compares.
tail -n +2 "$JAVA_DIR/payload.txt" >"$ROOT/java-payload-cmp.txt"
tail -n +2 "$NATIVE_DIR/payload.txt" >"$ROOT/native-payload-cmp.txt"
if cmp -s "$ROOT/java-payload-cmp.txt" "$ROOT/native-payload-cmp.txt"; then
	echo "payload: MATCH (LEG line excluded)" >"$ROOT/payload-diff.txt"
	SAME_PAYLOAD=1
else
	diff -u "$ROOT/java-payload-cmp.txt" "$ROOT/native-payload-cmp.txt" >"$ROOT/payload-diff.txt" || true
	SAME_PAYLOAD=0
fi

{
	echo "tag: $TAG"
	echo "program: $PROGRAM"
	echo "source-db-sha256: $SRC_SHA"
	echo "dll-sha256: $DLL_SHA"
	echo "read-trace: $([ "$SAME_TRACE" = 1 ] && echo "MATCH (lines java=$JAVA_LINES native=$NATIVE_LINES)" || echo "DIFF")"
	echo "payload: $([ "$SAME_PAYLOAD" = 1 ] && echo MATCH || echo DIFF)"
	echo "main-digest: $([ "$SAME_MAIN" = 1 ] && echo MATCH || echo DIFF)"
	echo "index-digest: $([ "$SAME_INDEX" = 1 ] && echo MATCH || echo DIFF)"
	echo "wiring-counts: java $(grep '^WIRING-COUNTS ' "$JAVA_DIR/wiring-counts-read.txt")"
	echo "wiring-counts: native $(grep '^WIRING-COUNTS ' "$NATIVE_DIR/wiring-counts-read.txt")"
	echo "wiring-counts-write: java $(grep '^WIRING-COUNTS ' "$JAVA_DIR/wiring-counts-write.txt")"
	echo "wiring-counts-write: native $(grep '^WIRING-COUNTS ' "$NATIVE_DIR/wiring-counts-write.txt")"
	echo "fallbackWarnings: both legs both passes = 0"
	echo "index-rows-equal-main-rows: checked per leg (verify.txt)"
	echo "RESULT: $([ "$SAME_TRACE" = 1 ] && [ "$SAME_MAIN" = 1 ] && [ "$SAME_INDEX" = 1 ] && [ "$SAME_PAYLOAD" = 1 ] && echo PASS || echo FAIL)"
} >"$ROOT/report.md"
cat "$ROOT/report.md"

python3 - "$ROOT" "$SCRIPTS" "$DBDUMP" >"$ROOT/source-hashes.json" <<'PY'
import hashlib, json, os, sys
root, scripts, dbdump = sys.argv[1:4]
paths = [
    os.path.join(scripts, "RelocationWritePayload.java"),
    os.path.join(scripts, "RelocationWiringCounters.java"),
    os.path.join(scripts, "RelocationReadTrace.java"),
    os.path.join(scripts, "TableDigest.java"),
    os.path.join(scripts, "TableRawDigest.java"),
    "docs/programdb/tools/ls8-m2/run-ls8-reloc-write-pair.sh",
    "Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/reloc/RelocationNativeRowSwitch.java",
    "Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/reloc/RelocationDBAdapterV6.java",
    "Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/reloc/RelocationManager.java",
]
def sha(path):
    try:
        with open(path, "rb") as handle:
            return hashlib.sha256(handle.read()).hexdigest()
    except OSError:
        return "absent"
out = {p: sha(p) for p in paths}
out["dbdump"] = sha(dbdump)
json.dump(out, sys.stdout, indent=2, sort_keys=True)
print()
PY

printf '%s\n' "$TAG" >"$ROOT/tag.txt"

[ "$SAME_TRACE" = 1 ] || fatal "read traces differ; see $ROOT/read-trace-diff.txt"
[ "$SAME_PAYLOAD" = 1 ] || fatal "payload rows differ; see $ROOT/payload-diff.txt"
[ "$SAME_MAIN" = 1 ] || fatal "main digests differ; see $ROOT/main-digest-diff.txt"
[ "$SAME_INDEX" = 1 ] || fatal "index digests differ; see $ROOT/index-digest-diff.txt"
echo "LS-8 M2 write pair PASS tag=$TAG lines=$JAVA_LINES"
