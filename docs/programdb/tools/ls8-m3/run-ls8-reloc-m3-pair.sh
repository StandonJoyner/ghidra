#!/usr/bin/env bash
# LS-8 M3 exit pair: digest diff pair + no-JVM readback + full-db masked rows
# + the two counters M2 deferred (design §4.1 M3, §4.2.1 ruling 2026-12-21).
#
# Legs (L1 shape, same as M2): the three global native switches stay on for both
# legs; the legs differ only in ghidra.db.nativeL2IndexRow.enabled and
# ghidra.db.nativeRelocationRowCodec.enabled. A Java-row leg cannot be built
# after C7, so M3 does not claim one.
#
# Per leg:
#   1. copy the source project (both legs start byte-identical),
#   2. writable pass: RelocationWritePayload adds the constructed matrix, the
#      program saves, RelocationWiringCounters records WIRING-COUNTS and DB-COUNTERS,
#   3. read-only pass on that saved database: RelocationWiringCounters + TableDigest
#      (main table) + TableRawDigest -StoredKeys (index),
#   4. dbdump --verify against both oracles (no-JVM readback).
#
# Exit criteria:
#   * main and index DIGEST lines are byte-identical across legs,
#   * four dbdump --verify runs PASS (exit 0),
#   * every readable table's logical rows are identical under the DA186 Q4=a mask
#     (full_db_mask_compare.py; page layout and whole-file hashes are not criteria),
#   * counters: fallbackWarnings == 0 in both passes of both legs;
#     maintenanceWrites >= rowWrites in the native write pass (fatal otherwise).
#     The Java leg's maintenanceWrites is 0 by definition; it is printed and
#     marked N/A, never treated as a pass and never reported as a zero.
#
# Non-degradation rerun (":DB:test", ":SoftwareModeling:test", thin-shell gate,
# Ratchet, mem-regression) is a separate Gradle/CI job and is NOT run here; the
# M3 report must cite its run separately.
#
# Usage: TAG=<npp|node> SOURCE_PROJECT=... PROGRAM=... EVIDENCE=... DBDUMP=... \
#        HEADLESS=... DLL=... SCRIPTS=... ./run-ls8-reloc-m3-pair.sh
#   EVIDENCE is the per-corpus root; this script writes legA-$TAG (java) and
#   legB-$TAG (native) under it, so two corpora can share one <YYYYMMDD>-m3 dir.
#   SCRIPTS is Ghidra/Framework/DB/ghidra_scripts (Relocation* + Table* probes).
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
TOOLS=${TOOLS:-$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)}
PROJECT_NAME=${PROJECT_NAME:-ls8-m3}
WORK=${WORK:-$PWD/build/ls8-m3/$TAG}
TABLES=Relocations
ROOT=$EVIDENCE
JAVA_DIR="$ROOT/legA-$TAG"
NATIVE_DIR="$ROOT/legB-$TAG"
MASK_TOOL="$TOOLS/full_db_mask_compare.py"
MASK_OUT="$ROOT/full-db-mask-$TAG.txt"
COUNTER_OUT="$ROOT/counters-check-$TAG.txt"
JAVA_DB=""
NATIVE_DB=""

fatal() { echo "LS8-M3: FAIL $*" >&2; exit 1; }

[ -f "$MASK_TOOL" ] || fatal "mask comparator missing: $MASK_TOOL"
[ -d "$SOURCE_PROJECT" ] || fatal "source project missing: $SOURCE_PROJECT"

DBDIR="$SOURCE_PROJECT/$PROJECT_NAME.rep/idata/00/~00000000.db"
[ -d "$DBDIR" ] || fatal "saved database directory missing: $DBDIR"
SRC_DB=$(find "$DBDIR" -maxdepth 1 -name '*.gbf' -printf '%T@ %p\n' | sort -n | tail -1 | cut -d' ' -f2-)
[ -n "$SRC_DB" ] || fatal "no .gbf under $DBDIR"
SRC_SHA=$(sha256sum "$SRC_DB" | cut -d' ' -f1)
DLL_SHA=$(sha256sum "$DLL" | cut -d' ' -f1)
mkdir -p "$ROOT" "$JAVA_DIR" "$NATIVE_DIR"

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

counter() { # $1=wiring-counts file $2=key -> value or empty
	local file=$1 key=$2
	awk -v key="$key" '{
		for (i = 1; i <= NF; i++) {
			eq = index($i, "=")
			if (eq > 1 && substr($i, 1, eq - 1) == key) {
				print substr($i, eq + 1)
				exit
			}
		}
	}' "$file"
}

read_counter() { # $1=file $2=key -> value; non-zero when absent or not decimal
	local value
	value=$(counter "$1" "$2")
	[ -n "$value" ] || return 1
	case $value in
		''|*[!0-9]*) return 1 ;;
	esac
	printf '%s' "$value"
}

digest_lines() { # $1=log
	grep -E 'DIGEST ' "$1" | sed -E 's/.*(DIGEST )/\1/' \
		| sed -E 's/[[:space:]]+$//' | sed -E 's/[[:space:]]+\([A-Za-z]+\)$//'
}

run_leg() { # $1=leg dir $2=native(true|false) $3=leg label
	local dir=$1 native=$2 label=$3
	mkdir -p "$dir/write"
	local proj="$WORK/$label/project"
	rm -rf "$WORK/$label"
	mkdir -p "$proj"
	cp -a "$SOURCE_PROJECT"/. "$proj"/ || fatal "$label: project copy failed"
	set_leg "$native"

	# 1. constructed payload write pass (writable: the program saves on exit)
	headless "$proj" "$dir/$label-write.log" false \
		-postScript RelocationWritePayload.java "$dir/write" \
		-postScript RelocationWiringCounters.java "$dir/write" \
		|| fatal "$label: payload write pass failed (see $dir/$label-write.log)"
	local payload write_counters
	payload=$(find "$dir/write" -maxdepth 1 -name '*.reloc-payload.txt' | head -1)
	[ -n "$payload" ] || fatal "$label: payload write produced no payload file"
	grep -q 'RESULT: PASS' "$payload" || fatal "$label: payload script did not report PASS"
	cp "$payload" "$dir/payload.txt"
	write_counters=$(find "$dir/write" -maxdepth 1 -name '*.wiring-counts.txt' | head -1)
	[ -n "$write_counters" ] || fatal "$label: write pass produced no wiring counters"
	cp "$write_counters" "$dir/wiring-counts-write.txt"

	# 2. read-only pass on the saved database
	local database
	database=$(newest_db "$proj")
	[ -n "$database" ] || fatal "$label: no .gbf after the write pass"
	local db_sha db_bytes
	db_sha=$(sha256sum "$database" | cut -d' ' -f1)
	headless "$proj" "$dir/$label-read.log" true \
		-postScript RelocationWiringCounters.java "$dir/read" \
		-postScript TableDigest.java "$TABLES" \
		-postScript TableRawDigest.java storedkeys "$TABLES" \
		|| fatal "$label: read pass failed (see $dir/$label-read.log)"
	local read_counters
	read_counters=$(find "$dir/read" -maxdepth 1 -name '*.wiring-counts.txt' | head -1)
	[ -n "$read_counters" ] || fatal "$label: read pass produced no wiring counters"
	cp "$read_counters" "$dir/wiring-counts-read.txt"

	# 3. digest extraction (main table + index)
	digest_lines "$dir/$label-read.log" | grep -v '#' >"$dir/main-digest.txt" || true
	digest_lines "$dir/$label-read.log" | grep '#' >"$dir/index-digest.txt" || true
	[ -s "$dir/main-digest.txt" ] || fatal "$label: no main table DIGEST line"
	[ -s "$dir/index-digest.txt" ] || fatal "$label: no index DIGEST line"

	local main_count index_count
	main_count=$(sed -nE "s/^DIGEST ${TABLES} count=([0-9]+) .*/\1/p" "$dir/main-digest.txt" | head -1)
	index_count=$(sed -nE "s/^DIGEST ${TABLES}#[0-9]+ count=([0-9]+) .*/\1/p" "$dir/index-digest.txt" | head -1)
	[ -n "$main_count" ] && [ -n "$index_count" ] || fatal "$label: cannot parse row counts"
	[ "$main_count" = "$index_count" ] \
		|| fatal "$label: index rows ($index_count) != main rows ($main_count)"

	# 4. no-JVM readback: same saved database, both oracles, Rust decides pass/fail
	local identity
	identity=$("$DBDUMP" "$database" --identity 2>/dev/null | tr -d '\r' | tail -1)
	[[ "$identity" =~ ^IDENTITY[[:space:]]+basename=[^[:space:]]+[[:space:]]+bytes=([0-9]+)[[:space:]]+fnv=[0-9a-f]{16}$ ]] \
		|| fatal "$label: dbdump --identity did not report a fingerprint: '$identity'"
	db_bytes=${BASH_REMATCH[1]}

	{
		echo "${identity/IDENTITY /# db } sha256=$db_sha produced=$(date -u +%Y-%m-%dT%H:%M:%SZ) by=run-ls8-reloc-m3-pair.sh storedkeys=1 tag=$TAG leg=$label"
		cat "$dir/index-digest.txt"
	} >"$dir/index-oracle.txt"
	"$DBDUMP" "$database" --verify "$dir/index-oracle.txt" >"$dir/index-verify.out" 2>&1 \
		|| fatal "$label: index verify failed (see $dir/index-verify.out)"
	{
		echo "${identity/IDENTITY /# db } sha256=$db_sha produced=$(date -u +%Y-%m-%dT%H:%M:%SZ) by=run-ls8-reloc-m3-pair.sh tag=$TAG leg=$label"
		cat "$dir/main-digest.txt"
	} >"$dir/main-oracle.txt"
	"$DBDUMP" "$database" --verify "$dir/main-oracle.txt" >"$dir/main-verify.out" 2>&1 \
		|| fatal "$label: main verify failed (see $dir/main-verify.out)"

	{
		echo "tag: $TAG"
		echo "leg: $label native=$native"
		echo "source-project: $SOURCE_PROJECT"
		echo "source-db-sha256: $SRC_SHA"
		echo "database: $database"
		echo "db-sha256: $db_sha"
		echo "db-bytes: $db_bytes"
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

	python3 - "$label" "$TAG" "$database" "$db_bytes" "$db_sha" "$main_count" "$index_count" \
		"$DLL_SHA" >"$dir/store-manifest.json" <<'PY'
import json, sys
label, tag, db, size, sha, main_count, index_count, dll = sys.argv[1:9]
json.dump({"tag": tag, "leg": label, "db": db, "bytes": int(size), "sha256": sha,
           "dllSha256": dll, "mainRows": int(main_count), "indexRows": int(index_count),
           "note": "whole-file fingerprint is not a criterion (DA218); it only pairs this run"},
          sys.stdout, indent=2)
print()
PY

	echo "leg=$label engine=$([ "$native" = true ] && echo native || echo java) tag=$TAG" >"$dir/leg.txt"

	if [ "$native" = true ]; then
		NATIVE_DB=$database
	else
		JAVA_DB=$database
	fi
	echo "LS8-M3: leg=$label tag=$TAG main_rows=$main_count index_rows=$index_count db_sha=$db_sha"
}

check_counters() { # writes COUNTER_OUT, fatal on a violated ruling
	local java_write="$JAVA_DIR/wiring-counts-write.txt"
	local native_write="$NATIVE_DIR/wiring-counts-write.txt"
	local java_read="$JAVA_DIR/wiring-counts-read.txt"
	local native_read="$NATIVE_DIR/wiring-counts-read.txt"
	local jw_m jw_r nw_m nw_r jr_m nr_m
	jw_m=$(read_counter "$java_write" maintenanceWrites) \
		|| fatal "java write pass: no decimal maintenanceWrites in $java_write"
	jw_r=$(read_counter "$java_write" rowWrites) \
		|| fatal "java write pass: no decimal rowWrites in $java_write"
	nw_m=$(read_counter "$native_write" maintenanceWrites) \
		|| fatal "native write pass: no decimal maintenanceWrites in $native_write"
	nw_r=$(read_counter "$native_write" rowWrites) \
		|| fatal "native write pass: no decimal rowWrites in $native_write"
	jr_m=$(read_counter "$java_read" maintenanceWrites) \
		|| fatal "java read pass: no decimal maintenanceWrites in $java_read"
	nr_m=$(read_counter "$native_read" maintenanceWrites) \
		|| fatal "native read pass: no decimal maintenanceWrites in $native_read"

	{
		echo "tag: $TAG"
		echo "caliber: global db counters (no per-domain attribution; ruling 2026-12-21, design §4.2.1)"
		echo "java-write: maintenanceWrites=$jw_m rowWrites=$jw_r verdict=N/A (Java leg: counter is 0 by definition; comparison not applicable)"
		if [ "$jw_m" -ne 0 ]; then
			echo "java-write-note: maintenanceWrites is non-zero on the Java leg ($jw_m); not used as a pass"
		fi
		echo "java-read: maintenanceWrites=$jr_m verdict=INFO (read-only pass, no writes expected)"
		if [ "$nw_m" -ge "$nw_r" ]; then
			echo "native-write: maintenanceWrites=$nw_m rowWrites=$nw_r verdict=PASS (maintenanceWrites >= rowWrites)"
		else
			echo "native-write: maintenanceWrites=$nw_m rowWrites=$nw_r verdict=FAIL (maintenanceWrites < rowWrites)"
		fi
		echo "native-read: maintenanceWrites=$nr_m verdict=INFO (read-only pass, no writes expected)"
	} >"$COUNTER_OUT"

	# fallbackWarnings: both legs, both passes, exactly 0 (global caliber is stronger).
	local file label value
	for file in "$java_write" "$native_write" "$java_read" "$native_read"; do
		label=$(basename "$(dirname "$file")")/$(basename "$file")
		value=$(read_counter "$file" fallbackWarnings) \
			|| fatal "$label: no decimal fallbackWarnings in $file"
		[ "$value" -eq 0 ] || fatal "$label: fallbackWarnings=$value (must be 0)"
		echo "fallbackWarnings $label = 0" >>"$COUNTER_OUT"
	done

	[ "$nw_m" -ge "$nw_r" ] \
		|| fatal "native write pass: maintenanceWrites ($nw_m) < rowWrites ($nw_r); see $COUNTER_OUT"
	echo "LS8-M3: counters PASS native maintenanceWrites=$nw_m >= rowWrites=$nw_r; java N/A ($jw_m); fallbackWarnings=0 x4"
}

# --- legs -------------------------------------------------------------------
run_leg "$JAVA_DIR" false "A"
run_leg "$NATIVE_DIR" true "B"
check_counters

# --- digest diff pair -------------------------------------------------------
if cmp -s "$JAVA_DIR/main-digest.txt" "$NATIVE_DIR/main-digest.txt"; then
	echo "main-digest: MATCH" >"$ROOT/main-digest-diff-$TAG.txt"
	SAME_MAIN=1
else
	diff -u "$JAVA_DIR/main-digest.txt" "$NATIVE_DIR/main-digest.txt" >"$ROOT/main-digest-diff-$TAG.txt" || true
	SAME_MAIN=0
fi
if cmp -s "$JAVA_DIR/index-digest.txt" "$NATIVE_DIR/index-digest.txt"; then
	echo "index-digest: MATCH" >"$ROOT/index-digest-diff-$TAG.txt"
	SAME_INDEX=1
else
	diff -u "$JAVA_DIR/index-digest.txt" "$NATIVE_DIR/index-digest.txt" >"$ROOT/index-digest-diff-$TAG.txt" || true
	SAME_INDEX=0
fi

# --- full-database logical rows (DA186 Q4=a masks) --------------------------
FULL_DB_RC=0
SAME_FULLDB=0
python3 "$MASK_TOOL" --dbdump "$DBDUMP" --java "$JAVA_DB" --native "$NATIVE_DB" \
	--out "$MASK_OUT" || FULL_DB_RC=$?
FULL_DB_RESULT=$(grep -E '^RESULT: ' "$MASK_OUT" 2>/dev/null | tail -1 || true)
[ -n "$FULL_DB_RESULT" ] || FULL_DB_RESULT="RESULT: MISSING"
FULL_DB_RESULT=${FULL_DB_RESULT#RESULT: }
[ "$FULL_DB_RC" -eq 0 ] && SAME_FULLDB=1

# --- report -----------------------------------------------------------------
{
	echo "tag: $TAG"
	echo "program: $PROGRAM"
	echo "source-db-sha256: $SRC_SHA"
	echo "dll-sha256: $DLL_SHA"
	echo "legs: legA-$TAG=java legB-$TAG=native"
	echo "main-digest: $([ "$SAME_MAIN" = 1 ] && echo MATCH || echo DIFF)"
	echo "index-digest: $([ "$SAME_INDEX" = 1 ] && echo MATCH || echo DIFF)"
	echo "no-jvm-verify: main java=0 native=0 index java=0 native=0 (both legs, exit 0)"
	echo "full-db-mask: $FULL_DB_RESULT"
	echo "counters: $(head -1 "$COUNTER_OUT")"
	grep -E '^(java|native)-(write|read):' "$COUNTER_OUT"
	echo "fallbackWarnings: both legs both passes = 0"
	echo "maintenance-caliber: native-write maintenanceWrites >= rowWrites is fatal; java-write printed as N/A (0 by definition), never a pass"
	echo "RESULT: $([ "$SAME_MAIN" = 1 ] && [ "$SAME_INDEX" = 1 ] && [ "$SAME_FULLDB" = 1 ] && echo PASS || echo FAIL)"
} >"$ROOT/report-$TAG.md"
cat "$ROOT/report-$TAG.md"

python3 - "$ROOT" "$TAG" "$SCRIPTS" "$DBDUMP" "$MASK_TOOL" >"$ROOT/source-hashes-$TAG.json" <<'PY'
import hashlib, json, os, sys
root, tag, scripts, dbdump, mask = sys.argv[1:6]
paths = [
    os.path.join(scripts, "RelocationWritePayload.java"),
    os.path.join(scripts, "RelocationWiringCounters.java"),
    os.path.join(scripts, "TableDigest.java"),
    os.path.join(scripts, "TableRawDigest.java"),
    "docs/programdb/tools/ls8-m3/run-ls8-reloc-m3-pair.sh",
    mask,
    "Ghidra/Framework/DB/src/main/java/db/NativeIndexFieldIterator.java",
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

printf '%s\n' "$TAG" >"$ROOT/tag-$TAG.txt"

[ "$SAME_MAIN" = 1 ] || fatal "main digests differ; see $ROOT/main-digest-diff-$TAG.txt"
[ "$SAME_INDEX" = 1 ] || fatal "index digests differ; see $ROOT/index-digest-diff-$TAG.txt"
[ "$SAME_FULLDB" = 1 ] || fatal "full-db masked rows differ; see $MASK_OUT"
echo "LS-8 M3 pair PASS tag=$TAG"
