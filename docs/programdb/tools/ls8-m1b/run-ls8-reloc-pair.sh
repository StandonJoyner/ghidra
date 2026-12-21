#!/usr/bin/env bash
# LS-8 M1 read-only pair — bash port of docs/programdb/tools/run-ls8-reloc-pair.ps1.
#
# The delivered .ps1 assumes Windows (backslash paths, dbdump.exe, analyzeHeadless.bat,
# `powershell -File verify-rawkey-read.ps1`). This port keeps its control flow and its
# pass/fail rules (dbdump exit codes + byte-identical traces + identical oracles) and
# inlines verify-rawkey-read.ps1 (the index oracle). Deviations are listed in
# PORT-NOTES.md next to this file.
#
# Usage: TAG=<node|npp> SOURCE_PROJECT=... PROGRAM=... EVIDENCE=... \
#        DBDUMP=... HEADLESS=... DLL=... ./run-ls8-reloc-pair.sh
#
# Exit: 0 = both legs PASS and traces/oracles identical; 1 = FAIL.

set -u

TAG=${TAG:?}
SOURCE_PROJECT=${SOURCE_PROJECT:?}
PROGRAM=${PROGRAM:?}
EVIDENCE=${EVIDENCE:?}
DBDUMP=${DBDUMP:?}
HEADLESS=${HEADLESS:?}
DLL=${DLL:?}
PROJECT_NAME=${PROJECT_NAME:-ls8-m1}
SCRIPTS=${SCRIPTS:?}
TABLES=Relocations

fatal() { echo "LS8-PAIR: FAIL $*" >&2; exit 1; }

DBDIR="$SOURCE_PROJECT/$PROJECT_NAME.rep/idata/00/~00000000.db"
[ -d "$DBDIR" ] || fatal "saved database directory missing: $DBDIR"
DATABASE=$(find "$DBDIR" -maxdepth 1 -name '*.gbf' -printf '%T@ %p\n' | sort -n | tail -1 | cut -d' ' -f2-)
[ -n "$DATABASE" ] || fatal "no .gbf under $DBDIR"
DB_SHA=$(sha256sum "$DATABASE" | cut -d' ' -f1)
DLL_SHA=$(sha256sum "$DLL" | cut -d' ' -f1)

set_leg() {
	on=$1
	# M1-B original shape, now provably runnable. The earlier Collections.sort(null) NPE was a
	# structure root left bad by the pre-fix DLL -- run 50688603039 reopened a healthy database
	# with these two switches off (orphanBlocks=0, counts equal to the import) -- not the
	# switches themselves.
	# nativeBufferMgr / nativeManaged / nativeTable stay on for both legs: C7 removed the Java
	# memory engine, so with the Java memory planes a program cannot even be constructed
	# (BufferMgr.getNativeHandle()==0 -> MemoryMapDBBase.requireNativeMemRuntime); with
	# nativeManaged=false L0 refuses LocalManagedBufferFile and falls back, which zeroes the
	# handle again. The legs therefore differ only in the two LS-8 read layers under test.
	local sw="-Dghidra.db.nativeBufferMgr.enabled=true -Dghidra.db.nativeManaged.enabled=true -Dghidra.db.nativeTable.enabled=true"
	sw="$sw -Dghidra.db.nativeL2IndexRow.enabled=$on -Dghidra.db.nativeRelocationRowCodec.enabled=$on"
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

run_leg() { # $1=leg $2=true|false(native) $3=dir
	local leg=$1 native=$2 dir=$3
	mkdir -p "$dir"
	rm -f "$dir"/*.reloc-trace.txt
	set_leg "$native"

	headless "$dir/$leg-trace.log" -postScript RelocationReadTrace.java "$dir" \
		|| fatal "$leg leg: headless failed (see $dir/$leg-trace.log)"
	local trace
	trace=$(find "$dir" -maxdepth 1 -name '*.reloc-trace.txt' | head -1)
	[ -n "$trace" ] || fatal "$leg leg produced no read-trace file"
	# The probe's RESULT line goes to the trace file only (write() in RelocationReadTrace),
	# never to stdout. The delivered ps1 looks for it in the captured stdout, so its check can
	# never pass; read it from the trace file instead. Same predicate, working source.
	if ! grep -q 'RESULT: PASS' "$trace" && ! grep -q 'RESULT: PASS' "$dir/$leg-trace.log"; then
		fatal "$leg leg: RelocationReadTrace did not report RESULT: PASS (see $trace)"
	fi
	cp "$trace" "$dir/read-trace.txt"

	# index oracle (verify-rawkey-read.ps1 -StoredKeys, inlined)
	local db_before db_after
	db_before=$(sha256sum "$DATABASE" | cut -d' ' -f1)
	headless "$dir/$leg-index.log" -postScript TableRawDigest.java storedkeys "$TABLES" \
		|| fatal "$leg leg: index headless failed (see $dir/$leg-index.log)"
	grep -q 'RESULT: PASS' "$dir/$leg-index.log" \
		|| fatal "$leg leg: TableRawDigest did not report RESULT: PASS (see $dir/$leg-index.log)"
	db_after=$(sha256sum "$DATABASE" | cut -d' ' -f1)
	[ "$db_after" = "$db_before" ] \
		|| fatal "$leg leg: the Java pass rewrote $DATABASE ($db_before -> $db_after)"
	local idx_digests
	idx_digests=$(grep -E 'DIGEST ' "$dir/$leg-index.log" | sed -E 's/.*(DIGEST )/\1/' | sed -E 's/[[:space:]]+$//' | sed -E 's/[[:space:]]+\([A-Za-z]+\)$//')
	[ -n "$idx_digests" ] || fatal "$leg leg: TableRawDigest produced no DIGEST line"
	local kept; kept=$(printf '%s\n' "$idx_digests" | grep -v 'count=0 ' || true)
	[ -n "$kept" ] || fatal "$leg leg: every index digest has count=0"
	local identity bytes
	identity=$("$DBDUMP" "$DATABASE" --identity 2>/dev/null | tr -d '\r' | tail -1)
	# bash's ERE has no \S; use POSIX classes so the fingerprint line really matches
	[[ "$identity" =~ ^IDENTITY[[:space:]]+basename=[^[:space:]]+[[:space:]]+bytes=([0-9]+)[[:space:]]+fnv=[0-9a-f]{16}$ ]] \
		|| fatal "$leg leg: dbdump --identity did not report a fingerprint: '$identity'"
	bytes=${BASH_REMATCH[1]}
	{
		echo "${identity/IDENTITY /# db } sha256=$DB_SHA produced=$(date -u +%Y-%m-%dT%H:%M:%SZ) by=run-ls8-reloc-pair.sh storedkeys=1 tag=$TAG leg=$leg"
		printf '%s\n' "$kept"
	} >"$dir/rawkey-oracle.txt"
	"$DBDUMP" "$DATABASE" --verify "$dir/rawkey-oracle.txt" >"$dir/index-verify.out" 2>"$dir/index-verify.err"
	local idx_rc=$?
	grep -q "$DB_SHA" "$dir/index-verify.out" \
		|| fatal "$leg leg: dbdump did not report the oracle's db sha256 ($DB_SHA); see index-verify.out"
	[ "$idx_rc" -eq 0 ] || fatal "$leg leg: index verify failed exit=$idx_rc (see $dir/index-verify.out)"

	# main table digest from the same JVM, then dbdump --verify against it
	headless "$dir/$leg-digest.log" -postScript TableDigest.java "$TABLES" \
		|| fatal "$leg leg: main digest headless failed (see $dir/$leg-digest.log)"
	local digest_lines
	digest_lines=$(grep -E 'DIGEST ' "$dir/$leg-digest.log" | sed -E 's/.*(DIGEST )/\1/' | sed -E 's/[[:space:]]+$//' | sed -E 's/[[:space:]]+\([A-Za-z]+\)$//')
	[ -n "$digest_lines" ] || fatal "$leg leg: TableDigest produced no DIGEST line"
	{
		echo "${identity/IDENTITY /# db } sha256=$DB_SHA produced=$(date -u +%Y-%m-%dT%H:%M:%SZ) by=run-ls8-reloc-pair.sh tag=$TAG leg=$leg"
		printf '%s\n' "$digest_lines"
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
		echo "tables: $TABLES (+ $TABLES#N index)"
		echo "dll-sha256: $DLL_SHA"
		echo "oracle digests: $(printf '%s\n' "$digest_lines" | grep -c .) kept"
		echo "exit: $main_rc"
		echo
		echo '-- stdout --'
		cat "$dir/main-verify.out"
		echo '-- stderr --'
		cat "$dir/main-verify.err"
		echo '-- index leg --'
		cat "$dir/index-verify.out"
	} >"$dir/verify.txt"
	[ "$main_rc" -eq 0 ] || fatal "$leg leg: main table verify failed exit=$main_rc (see $dir/verify.txt)"
	echo "LS8-PAIR: leg=$leg tag=$TAG main_verify=0 index_verify=0 db_sha=$DB_SHA"
}

ROOT="$EVIDENCE/$TAG"
JAVA_DIR="$ROOT/java"
NATIVE_DIR="$ROOT/native"
mkdir -p "$JAVA_DIR" "$NATIVE_DIR"

run_leg java false "$JAVA_DIR"
run_leg native true "$NATIVE_DIR"

# traces: line 1 (LEG) is the only allowed data delta; compare the text, order sensitive.
# TRACE-FNV is a derived self-check: RelocationReadTrace hashes the lines it emits, so while
# LEG was part of that hash the two legs necessarily printed different TRACE-FNV values even
# though every data line was identical. It is therefore excluded from the comparison and
# covered by an independent per-line recomputation below (see PORT-NOTES.md, criterion note).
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

# coverage for the excluded line: recompute FNV-1a over the trace text, order sensitive.
# no_derived  = every line except RESULT/TRACE-FNV (what the probe hashed while LEG was included)
# data_only   = additionally excluding LEG (the only line the legs may differ in); this value
#               must agree across legs, and the printed TRACE-FNV must reproduce as one of the two.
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

grep -E '^DIGEST ' "$JAVA_DIR/rawkey-oracle.txt" >"$ROOT/java-oracle-digests.txt"
grep -E '^DIGEST ' "$NATIVE_DIR/rawkey-oracle.txt" >"$ROOT/native-oracle-digests.txt"
if cmp -s "$ROOT/java-oracle-digests.txt" "$ROOT/native-oracle-digests.txt"; then
	echo "oracle: MATCH digests=$(grep -c . "$ROOT/java-oracle-digests.txt")" >"$ROOT/oracle-diff.txt"
	SAME_ORACLE=1
else
	diff -u "$ROOT/java-oracle-digests.txt" "$ROOT/native-oracle-digests.txt" >"$ROOT/oracle-diff.txt" || true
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
	echo "index-verify: java=0 native=0"
	echo "RESULT: $([ "$SAME_TRACE" = 1 ] && [ "$SAME_FNV" = 1 ] && [ "$SAME_ORACLE" = 1 ] && echo PASS || echo FAIL)"
} >"$ROOT/report.md"
cat "$ROOT/report.md"

[ "$SAME_TRACE" = 1 ] || fatal "read traces differ; see $ROOT/read-trace-diff.txt"
[ "$SAME_FNV" = 1 ] || fatal "trace FNV coverage failed; see $ROOT/trace-fnv.txt"
[ "$SAME_ORACLE" = 1 ] || fatal "rawkey oracles differ; see $ROOT/oracle-diff.txt"
echo "LS-8 M1 pair PASS tag=$TAG size java=$JAVA_LINES native=$NATIVE_LINES"
