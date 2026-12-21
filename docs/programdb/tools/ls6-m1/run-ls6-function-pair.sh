#!/usr/bin/env bash
# LS-6 M1-A: read-only pair (Java leg vs native leg) for the Function domain.
#
# Shape follows docs/programdb/tools/ls8-m1b/run-ls8-reloc-pair.sh (LS-8 M1-B):
# two legs on the same saved database, each leg runs
#   1) FunctionReadTrace.java  -> deterministic return sequence (design §3.3)
#   2) TableRawDigest.java     -> stored keys of the Thunk Functions#0 index
#   3) TableDigest.java        -> Function Data / Thunk Functions main rows
#   4) dbdump --verify         -> same oracles replayed by the native reader
# and then compares the two traces (data lines only) and the two oracles.
#
# Tables: `Function Data` (main), `Thunk Functions` (main), `Thunk Functions#0`
# (index sibling). Tag tables are NOT read here: both corpora have them ABSENT
# and their row equivalence requires a construction load (see the design §2.2
# and README.md); absent only proves "not present".
#
# Usage:
#   TAG=<node|npp> SOURCE_PROJECT=<dir> PROGRAM=<name> EVIDENCE=<dir> \
#   HEADLESS=<support/analyzeHeadless> DBDUMP=<target/release/dbdump> \
#   DLL=<libghidra_native_db.so> SCRIPTS=<this dir> ./run-ls6-function-pair.sh
#
# Exit: 0 = both legs PASS, traces and oracles identical; 1 = FAIL; 3 = ENV-GAP.
# This script changes no product code and no switch default. The Java leg runs
# with the row/index switches off, the native leg with them on; both keep the
# C7 global switches on (without them a program cannot be constructed).

set -u

TAG=${TAG:?}
SOURCE_PROJECT=${SOURCE_PROJECT:?}
PROGRAM=${PROGRAM:?}
EVIDENCE=${EVIDENCE:?}
HEADLESS=${HEADLESS:?}
DBDUMP=${DBDUMP:?}
DLL=${DLL:?}
PROJECT_NAME=${PROJECT_NAME:-ls6-m1}
SCRIPTS=${SCRIPTS:?}
MAIN_TABLES=("Function Data" "Thunk Functions")
INDEX_TABLE="Thunk Functions"

die() { echo "LS6-M1: FAIL $*" >&2; exit 1; }

# ---------------------------------------------------------------- 0) preflight (env-gap)
missing=()
for item in HEADLESS DBDUMP DLL SCRIPTS SOURCE_PROJECT; do
	eval "value=\${$item:-}"
	[ -n "$value" ] || missing+=("$item（未设置）")
done
[ -x "$HEADLESS" ] || missing+=("$HEADLESS（不可执行）")
[ -x "$DBDUMP" ] || missing+=("$DBDUMP（不可执行；cargo build --release --bin dbdump）")
[ -f "$DLL" ] || missing+=("$DLL（共享库不存在）")
[ -f "$SCRIPTS/FunctionReadTrace.java" ] || missing+=("$SCRIPTS/FunctionReadTrace.java（探针）")
[ -f "$SCRIPTS/TableDigest.java" ] || missing+=("$SCRIPTS/TableDigest.java")
[ -f "$SCRIPTS/TableRawDigest.java" ] || missing+=("$SCRIPTS/TableRawDigest.java")
if [ "${#missing[@]}" -ne 0 ]; then
	echo "LS6-M1: BLOCKED env-gap" >&2
	for item in "${missing[@]}"; do echo "  missing: $item" >&2; done
	exit 3
fi

DBDIR="$SOURCE_PROJECT/$PROJECT_NAME.rep/idata/00/~00000000.db"
[ -d "$DBDIR" ] || die "saved database directory missing: $DBDIR"
DATABASE=$(find "$DBDIR" -maxdepth 1 -name '*.gbf' -printf '%T@ %p\n' | sort -n | tail -1 | cut -d' ' -f2-)
[ -n "$DATABASE" ] || die "no .gbf under $DBDIR"
DB_SHA=$(sha256sum "$DATABASE" | cut -d' ' -f1)
DLL_SHA=$(sha256sum "$DLL" | cut -d' ' -f1)

set_leg() {
	local on=$1
	local sw="-Dghidra.db.nativeBufferMgr.enabled=true -Dghidra.db.nativeManaged.enabled=true -Dghidra.db.nativeTable.enabled=true"
	sw="$sw -Dghidra.db.nativeL2IndexRow.enabled=$on -Dghidra.db.nativeFunctionRowCodec.enabled=$on"
	export GHIDRA_JAVA_OPTIONS="-Xmx6g --enable-native-access=ALL-UNNAMED -Dghidra.db.nativeBufferMgr.dll=$DLL -Dghidra.db.nativeManaged.dll=$DLL -Dghidra.db.nativeTable.dll=$DLL -Dghidra.db.native.buffers.dll=$DLL $sw"
	export GHIDRA_HEADLESS_JAVA_OPTIONS="$GHIDRA_JAVA_OPTIONS"
	export GHIDRA_HEADLESS_MAXMEM=6G
}

headless() { # $1=logfile, rest=args
	local log=$1
	shift
	"$HEADLESS" "$SOURCE_PROJECT" "$PROJECT_NAME" -process "$PROGRAM" -noanalysis -readOnly \
		-scriptPath "$SCRIPTS" "$@" >"$log" 2>&1
	local rc=$?
	if [ "$rc" -ne 0 ] || grep -qE 'REPORT SCRIPT ERROR|Open failed' "$log"; then
		return 1
	fi
	return 0
}

# DIGEST lines only, trailing "(Script)" stripped; `count=0`/`missing=1` entries are
# dropped from the oracle because dbdump --verify rejects them (they are recorded
# as EMPTY/ABSENT in the leg summary instead of being counted as equivalence).
digest_lines() {
	# Not anchored: a headless log prefixes every script line with "INFO  <Script>.java> ",
	# and the sed below is what strips it. An anchored '^DIGEST ' matches nothing.
	grep -E 'DIGEST ' "$1" \
		| sed -E 's/.*(DIGEST )/\1/' \
		| sed -E 's/[[:space:]]+$//' \
		| sed -E 's/[[:space:]]+\([A-Za-z]+\)$//'
}

run_leg() { # $1=leg $2=true|false(native) $3=dir
	local leg=$1 native=$2 dir=$3
	mkdir -p "$dir"
	rm -f "$dir"/*.function-trace.txt
	set_leg "$native"

	headless "$dir/$leg-trace.log" -postScript FunctionReadTrace.java "$dir" \
		|| die "$leg leg: headless failed (see $dir/$leg-trace.log)"
	local trace
	trace=$(find "$dir" -maxdepth 1 -name '*.function-trace.txt' | head -1)
	[ -n "$trace" ] || die "$leg leg produced no read-trace file"
	grep -q 'RESULT: PASS' "$trace" \
		|| die "$leg leg: FunctionReadTrace did not report RESULT: PASS (see $trace)"
	# getFunctionCount() must agree with the full sweep; a mismatch means the two
	# read entries disagree and the trace cannot be used as equivalence evidence.
	awk '/^COUNT /{
		split($2, a, "="); split($3, b, "=");
		if (a[2] != b[2]) { print "COUNT-MISMATCH n=" a[2] " iterated=" b[2]; exit 1 }
	}' "$trace" || die "$leg leg: COUNT vs FULL sweep disagree (see $trace)"
	cp "$trace" "$dir/read-trace.txt"

	# index oracle: stored keys of the index sibling (Thunk Functions#0)
	local db_before db_after
	db_before=$(sha256sum "$DATABASE" | cut -d' ' -f1)
	headless "$dir/$leg-index.log" -postScript TableRawDigest.java storedkeys "$INDEX_TABLE" \
		|| die "$leg leg: index headless failed (see $dir/$leg-index.log)"
	grep -q 'RESULT: PASS' "$dir/$leg-index.log" \
		|| die "$leg leg: TableRawDigest did not report RESULT: PASS (see $dir/$leg-index.log)"
	db_after=$(sha256sum "$DATABASE" | cut -d' ' -f1)
	[ "$db_after" = "$db_before" ] \
		|| die "$leg leg: the Java pass rewrote $DATABASE ($db_before -> $db_after)"
	local idx_all idx_kept idx_empty
	idx_all=$(digest_lines "$dir/$leg-index.log")
	idx_kept=$(printf '%s\n' "$idx_all" | grep -v 'count=0 ' | grep -v 'missing=1' || true)
	idx_empty=$(printf '%s\n' "$idx_all" | grep -cE 'count=0 |missing=1' || true)
	[ -n "$idx_all" ] || die "$leg leg: TableRawDigest produced no DIGEST line"

	local identity bytes
	identity=$("$DBDUMP" "$DATABASE" --identity 2>/dev/null | tr -d '\r' | tail -1)
	[[ "$identity" =~ ^IDENTITY[[:space:]]+basename=[^[:space:]]+[[:space:]]+bytes=([0-9]+)[[:space:]]+fnv=[0-9a-f]{16}$ ]] \
		|| die "$leg leg: dbdump --identity did not report a fingerprint: '$identity'"
	bytes=${BASH_REMATCH[1]}

	local idx_rc=0 idx_state=VERIFIED
	{
		echo "${identity/IDENTITY /# db } sha256=$DB_SHA produced=$(date -u +%Y-%m-%dT%H:%M:%SZ) by=run-ls6-function-pair.sh storedkeys=1 tag=$TAG leg=$leg"
		if [ -n "$idx_kept" ]; then
			printf '%s\n' "$idx_kept"
		else
			echo "# EMPTY $INDEX_TABLE#0（count=0 / missing，按 EMPTY 记，不作行等价）"
		fi
	} >"$dir/rawkey-oracle.txt"
	if [ -n "$idx_kept" ]; then
		"$DBDUMP" "$DATABASE" --verify "$dir/rawkey-oracle.txt" >"$dir/index-verify.out" 2>"$dir/index-verify.err"
		idx_rc=$?
		grep -q "$DB_SHA" "$dir/index-verify.out" \
			|| die "$leg leg: dbdump did not report the oracle's db sha256 ($DB_SHA); see index-verify.out"
		[ "$idx_rc" -eq 0 ] || die "$leg leg: index verify failed exit=$idx_rc (see $dir/index-verify.out)"
	else
		: >"$dir/index-verify.out"
		: >"$dir/index-verify.err"
		idx_state=EMPTY
	fi

	# main table digest from the same JVM, then dbdump --verify against it
	headless "$dir/$leg-digest.log" -postScript TableDigest.java "${MAIN_TABLES[@]}" \
		|| die "$leg leg: main digest headless failed (see $dir/$leg-digest.log)"
	local main_all main_kept main_empty
	main_all=$(digest_lines "$dir/$leg-digest.log")
	[ -n "$main_all" ] || die "$leg leg: TableDigest produced no DIGEST line"
	main_kept=$(printf '%s\n' "$main_all" | grep -v 'count=0 ' | grep -v 'missing=1' || true)
	main_empty=$(printf '%s\n' "$main_all" | grep -cE 'count=0 |missing=1' || true)
	[ -n "$main_kept" ] || die "$leg leg: every main table digest is EMPTY/missing"
	printf '%s\n' "$main_kept" | grep -q '^DIGEST Function Data ' \
		|| die "$leg leg: Function Data digest missing (main criterion table)"
	{
		echo "${identity/IDENTITY /# db } sha256=$DB_SHA produced=$(date -u +%Y-%m-%dT%H:%M:%SZ) by=run-ls6-function-pair.sh tag=$TAG leg=$leg"
		printf '%s\n' "$main_kept"
	} >"$dir/main-oracle.txt"
	"$DBDUMP" "$DATABASE" --verify "$dir/main-oracle.txt" >"$dir/main-verify.out" 2>"$dir/main-verify.err"
	local main_rc=$?
	{
		echo "tag: $TAG"
		echo "leg: $leg native=$native"
		echo "source-project: $SOURCE_PROJECT"
		echo "database: $DATABASE"
		echo "db-sha256: $DB_SHA"
		echo "db-bytes: $bytes"
		echo "tables: ${MAIN_TABLES[*]} (+ $INDEX_TABLE#0 index)"
		echo "dll-sha256: $DLL_SHA"
		echo "oracle digests: main_kept=$(printf '%s\n' "$main_kept" | grep -c .) main_empty=$main_empty index_kept=$(printf '%s\n' "$idx_kept" | grep -c . || true) index_empty=$idx_empty"
		echo "index-verify: $idx_state (exit=$idx_rc)"
		echo "exit: $main_rc"
		echo
		echo '-- stdout --'
		cat "$dir/main-verify.out"
		echo '-- stderr --'
		cat "$dir/main-verify.err"
		echo '-- index leg --'
		cat "$dir/index-verify.out"
	} >"$dir/verify.txt"
	[ "$main_rc" -eq 0 ] || die "$leg leg: main table verify failed exit=$main_rc (see $dir/verify.txt)"
	echo "LS6-M1: leg=$leg tag=$TAG main_verify=0 index_verify=$idx_state db_sha=$DB_SHA"
}

ROOT="$EVIDENCE/$TAG"
JAVA_DIR="$ROOT/java"
NATIVE_DIR="$ROOT/native"
mkdir -p "$JAVA_DIR" "$NATIVE_DIR"

run_leg java false "$JAVA_DIR"
run_leg native true "$NATIVE_DIR"

# traces: line 1 (LEG) is the only allowed data delta; compare the text, order sensitive.
# TRACE-FNV is a derived self-check, excluded from the comparison and covered by an
# independent per-line recomputation below.
tail -n +2 "$JAVA_DIR/read-trace.txt" >"$ROOT/java-trace-body.txt"
tail -n +2 "$NATIVE_DIR/read-trace.txt" >"$ROOT/native-trace-body.txt"
grep -v '^TRACE-FNV ' "$ROOT/java-trace-body.txt" >"$ROOT/java-trace-cmp.txt"
grep -v '^TRACE-FNV ' "$ROOT/native-trace-body.txt" >"$ROOT/native-trace-cmp.txt"
JAVA_LINES=$(grep -c . "$ROOT/java-trace-cmp.txt" || true)
NATIVE_LINES=$(grep -c . "$ROOT/native-trace-cmp.txt" || true)
if cmp -s "$ROOT/java-trace-cmp.txt" "$ROOT/native-trace-cmp.txt"; then
	echo "read-trace: MATCH lines=$JAVA_LINES (TRACE-FNV excluded)" >"$ROOT/read-trace-diff.txt"
	SAME_TRACE=1
else
	diff -u "$ROOT/java-trace-cmp.txt" "$ROOT/native-trace-cmp.txt" >"$ROOT/read-trace-diff.txt" || true
	SAME_TRACE=0
fi
TRACE_DIFFS=$(grep -cE '^[+-][^+-]' "$ROOT/read-trace-diff.txt" || true)

# FNV-1a recomputation over the trace text (order sensitive), same as LS-8 M1-B:
# no_derived excludes RESULT/TRACE-FNV, data_only additionally excludes LEG; the
# printed TRACE-FNV must reproduce as one of the two and data_only must agree.
python3 - "$JAVA_DIR/read-trace.txt" "$NATIVE_DIR/read-trace.txt" >"$ROOT/trace-fnv.txt" <<'PY'
import sys

FNV_OFFSET = 0xcbf29ce484222325
FNV_PRIME = 0x100000001b3
MASK = 0xffffffffffffffff


def fnv(state, text):
	for byte in text.encode('utf-8'):
		state = ((state ^ byte) * FNV_PRIME) & MASK
	return ((state ^ 0x0a) * FNV_PRIME) & MASK


def scan(path):
	printed = None
	no_derived = FNV_OFFSET
	data_only = FNV_OFFSET
	rows = 0
	with open(path, encoding='utf-8', newline='\n') as handle:
		for raw in handle:
			line = raw[:-1] if raw.endswith('\n') else raw
			rows += 1
			if line.startswith('TRACE-FNV '):
				printed = line.split(' ', 1)[1].strip()
				continue
			if line.startswith('RESULT'):
				continue
			no_derived = fnv(no_derived, line)
			if not line.startswith('LEG'):
				data_only = fnv(data_only, line)
	return printed, no_derived, data_only, rows


results = {}
for leg, path in (('java', sys.argv[1]), ('native', sys.argv[2])):
	printed, no_derived, data_only, rows = scan(path)
	results[leg] = (printed, no_derived, data_only, rows)
	print('TRACE-FNV %s lines=%d printed=%s no_derived=%016x data_only=%016x'
		% (leg, rows, printed, no_derived, data_only))

ok = True
for leg, (printed, no_derived, data_only, _rows) in results.items():
	if printed is None:
		print('TRACE-FNV %s ERROR no TRACE-FNV line' % leg)
		ok = False
	elif printed not in ('%016x' % no_derived, '%016x' % data_only):
		print('TRACE-FNV %s ERROR printed value is not reproduced by the recomputation' % leg)
		ok = False

if results['java'][2] == results['native'][2]:
	print('TRACE-FNV data-only MATCH fnv=%016x' % results['java'][2])
else:
	print('TRACE-FNV data-only DIFF java=%016x native=%016x'
		% (results['java'][2], results['native'][2]))
	ok = False

sys.exit(0 if ok else 1)
PY
FNV_RC=$?
SAME_FNV=1
[ "$FNV_RC" -eq 0 ] || SAME_FNV=0
cat "$ROOT/trace-fnv.txt"

grep -E '^DIGEST ' "$JAVA_DIR/rawkey-oracle.txt" >"$ROOT/java-oracle-digests.txt" || true
grep -E '^DIGEST ' "$NATIVE_DIR/rawkey-oracle.txt" >"$ROOT/native-oracle-digests.txt" || true
cat "$ROOT/java-oracle-digests.txt" >"$ROOT/java-all-oracle-digests.txt"
grep -E '^DIGEST ' "$JAVA_DIR/main-oracle.txt" >>"$ROOT/java-all-oracle-digests.txt" || true
cat "$ROOT/native-oracle-digests.txt" >"$ROOT/native-all-oracle-digests.txt"
grep -E '^DIGEST ' "$NATIVE_DIR/main-oracle.txt" >>"$ROOT/native-all-oracle-digests.txt" || true
if cmp -s "$ROOT/java-all-oracle-digests.txt" "$ROOT/native-all-oracle-digests.txt"; then
	echo "oracle: MATCH digests=$(grep -c . "$ROOT/java-all-oracle-digests.txt")" >"$ROOT/oracle-diff.txt"
	SAME_ORACLE=1
else
	diff -u "$ROOT/java-all-oracle-digests.txt" "$ROOT/native-all-oracle-digests.txt" >"$ROOT/oracle-diff.txt" || true
	SAME_ORACLE=0
fi
ORACLE_DIFFS=$(grep -cE '^[+-][^+-]' "$ROOT/oracle-diff.txt" || true)

{
	echo "tag: $TAG"
	echo "database: $DATABASE"
	echo "db-sha256: $DB_SHA"
	echo "dll-sha256: $DLL_SHA"
	echo "read-trace: $([ "$SAME_TRACE" = 1 ] && echo "MATCH (size java=$JAVA_LINES native=$NATIVE_LINES, TRACE-FNV excluded)" || echo "DIFF lines java=$JAVA_LINES native=$NATIVE_LINES diffs=$TRACE_DIFFS")"
	echo "trace-fnv: $(grep -E 'data-only (MATCH|DIFF)' "$ROOT/trace-fnv.txt" || echo 'missing')"
	echo "rawkey-oracle: $([ "$SAME_ORACLE" = 1 ] && echo MATCH || echo "DIFF diffs=$ORACLE_DIFFS")"
	echo "main-verify: java=0 native=0"
	echo "index-verify: $(grep -h '^index-verify:' "$JAVA_DIR/verify.txt" "$NATIVE_DIR/verify.txt" | tr '\n' ' ')"
	echo "RESULT: $([ "$SAME_TRACE" = 1 ] && [ "$SAME_FNV" = 1 ] && [ "$SAME_ORACLE" = 1 ] && echo PASS || echo FAIL)"
} >"$ROOT/report.md"
cat "$ROOT/report.md"

[ "$SAME_TRACE" = 1 ] || die "read traces differ; see $ROOT/read-trace-diff.txt"
[ "$SAME_FNV" = 1 ] || die "trace FNV coverage failed; see $ROOT/trace-fnv.txt"
[ "$SAME_ORACLE" = 1 ] || die "rawkey oracles differ; see $ROOT/oracle-diff.txt"
echo "LS-6 M1 pair PASS tag=$TAG size java=$JAVA_LINES native=$NATIVE_LINES"
