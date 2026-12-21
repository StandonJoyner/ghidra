#!/usr/bin/env bash
# LS-7 M1: read-only pair (Java leg vs native leg) for the References domain.
#
# Shape follows docs/programdb/tools/ls6-m1/run-ls6-function-pair.sh (LS-6 M1) and
# docs/programdb/tools/ls8-m1b/run-ls8-reloc-pair.sh (LS-8 M1-B): two legs on the same
# saved database, each leg runs
#   1) ReferencesReadTrace.java     -> the five read entries (design §3.1-§3.4)
#   2) ReferencesInvariantProbe.java-> sentinel shape counts, K1/K2, fallbackWarnings
#   3) TableDigest.java             -> FROM REFS / TO REFS / every dynamic main table
#   4) TableRawDigest.java          -> stored keys of every `<dynamic>#0` index sibling
#   5) dbdump --verify              -> the same oracles replayed by the native reader
# and then compares the two traces, the two invariant reports and the two oracles.
#
# The table list is derived, never hard-coded: `dbdump --list` on this database decides
# which `BigRefList_<hex>` / `FromBigRefList_<hex>` tables exist (npp 1 and node 7 are
# expectations only). A family the import does not register is reported `ABSENT`, never
# folded into a zero-row equivalence claim.
#
# Usage:
#   TAG=<node|npp> SOURCE_PROJECT=<dir> PROGRAM=<name> EVIDENCE=<dir> \
#   HEADLESS=<support/analyzeHeadless> DBDUMP=<target/release/dbdump> \
#   DLL=<libghidra_native_db.so> SCRIPTS=<this dir> ./run-ls7-references-pair.sh
#
# Exit: 0 = both legs PASS and traces/oracles/invariants identical; 1 = FAIL (any leg
# fails, a digest or shape count differs, a verify returns non-zero); 3 = ENV-GAP.
#
# This script changes no product code and no switch default. Both legs keep the C7 global
# switches on (without them a program cannot be constructed); the Java leg pins
# `nativeL2IndexRow=false`, the native leg `true`. `ghidra.db.nativeReferenceRowCodec.enabled`
# is recorded as *requested* only: the product switch does not exist yet (design §6), so
# main-table row reads are the same implementation in both legs and row equivalence is
# carried by TableDigest vs dbdump, not by the leg difference.

set -u

TAG=${TAG:?}
SOURCE_PROJECT=${SOURCE_PROJECT:?}
PROGRAM=${PROGRAM:?}
EVIDENCE=${EVIDENCE:?}
HEADLESS=${HEADLESS:?}
DBDUMP=${DBDUMP:?}
DLL=${DLL:?}
SCRIPTS=${SCRIPTS:?}
PROJECT_NAME=${PROJECT_NAME:-ls7-m1}
CORPUS=${CORPUS:-$TAG}
MAIN=("FROM REFS" "TO REFS")

die() { echo "LS7-M1: FAIL $*" >&2; exit 1; }
note() { echo "LS7-M1: $*"; }

# ---------------------------------------------------------------- 0) preflight (env-gap)
missing=()
for item in HEADLESS DBDUMP DLL SCRIPTS SOURCE_PROJECT; do
	eval "value=\${$item:-}"
	[ -n "$value" ] || missing+=("$item（未设置）")
done
[ -x "$HEADLESS" ] || missing+=("$HEADLESS（不可执行）")
[ -x "$DBDUMP" ] || missing+=("$DBDUMP（不可执行；cargo build --release --bin dbdump）")
[ -f "$DLL" ] || missing+=("$DLL（共享库不存在）")
[ -f "$SCRIPTS/ReferencesReadTrace.java" ] || missing+=("$SCRIPTS/ReferencesReadTrace.java（探针）")
[ -f "$SCRIPTS/ReferencesInvariantProbe.java" ] || missing+=("$SCRIPTS/ReferencesInvariantProbe.java")
[ -f "$SCRIPTS/TableDigest.java" ] || missing+=("$SCRIPTS/TableDigest.java")
[ -f "$SCRIPTS/TableRawDigest.java" ] || missing+=("$SCRIPTS/TableRawDigest.java")
if [ "${#missing[@]}" -ne 0 ]; then
	echo "LS7-M1: BLOCKED env-gap" >&2
	for item in "${missing[@]}"; do echo "  missing: $item" >&2; done
	exit 3
fi

DBDIR="$SOURCE_PROJECT/$PROJECT_NAME.rep/idata/00/~00000000.db"
[ -d "$DBDIR" ] || die "saved database directory missing: $DBDIR"
DATABASE=$(find "$DBDIR" -maxdepth 1 -name '*.gbf' -printf '%T@ %p\n' | sort -n | tail -1 | cut -d' ' -f2-)
[ -n "$DATABASE" ] || die "no .gbf under $DBDIR"
DB_SHA=$(sha256sum "$DATABASE" | cut -d' ' -f1)
DLL_SHA=$(sha256sum "$DLL" | cut -d' ' -f1)
GIT_HEAD=$(git -C "$SCRIPTS" rev-parse HEAD 2>/dev/null || echo none)

ROOT="$EVIDENCE/$TAG"
mkdir -p "$ROOT"
LIST="$ROOT/table-list.txt"
"$DBDUMP" "$DATABASE" --list >"$LIST" 2>"$ROOT/dbdump-list.err" \
	|| die "dbdump --list failed (see $ROOT/dbdump-list.err)"

# Dynamic tables: only names the master table actually registers, sorted for determinism.
DYN=()
while IFS= read -r name; do
	[ -n "$name" ] && DYN+=("$name")
done < <(awk -F'\t' '$1 ~ /^BigRefList_[0-9a-fA-F]+$/ || $1 ~ /^FromBigRefList_[0-9a-fA-F]+$/ {print $1}' \
	"$LIST" | LC_ALL=C sort)
if [ "${#DYN[@]}" -ne 0 ]; then
	for name in "${DYN[@]}"; do
		MAIN+=("$name")
	done
fi
note "tag=$TAG dynamic=${#DYN[@]} tables=${#MAIN[@]}"

# ---------------------------------------------------------------- helpers
set_leg() {
	local on=$1
	local sw="-Dghidra.db.nativeBufferMgr.enabled=true -Dghidra.db.nativeManaged.enabled=true -Dghidra.db.nativeTable.enabled=true"
	sw="$sw -Dghidra.db.nativeL2IndexRow.enabled=$on -Dghidra.db.nativeReferenceRowCodec.enabled=$on"
	export GHIDRA_JAVA_OPTIONS="-Xmx6g --enable-native-access=ALL-UNNAMED -Dghidra.db.nativeBufferMgr.dll=$DLL -Dghidra.db.nativeManaged.dll=$DLL -Dghidra.db.nativeTable.dll=$DLL -Dghidra.db.native.buffers.dll=$DLL $sw"
	export GHIDRA_HEADLESS_JAVA_OPTIONS="$GHIDRA_JAVA_OPTIONS"
	export GHIDRA_HEADLESS_MAXMEM=6G
}

# Every script line in a headless log carries "INFO  <Script>.java> " in front and
# " (GhidraScript)" behind. Nothing below anchors on line start before stripping both.
script_lines() { # $1=log
	sed -E 's/[[:space:]]+$//' "$1" \
		| sed -E 's/^.*\.java> //' \
		| sed -E 's/[[:space:]]+\([A-Za-z]+\)$//'
}

digests() { # $1=log
	script_lines "$1" | grep -E '^DIGEST ' || true
}

CMDLOG=""
headless() { # $1=logfile, rest=args
	local log=$1
	shift
	printf '%s %s %s -process %s -noanalysis -readOnly -scriptPath %s %s\n' \
		"$HEADLESS" "$SOURCE_PROJECT" "$PROJECT_NAME" "$PROGRAM" "$SCRIPTS" "$*" >>"$CMDLOG"
	"$HEADLESS" "$SOURCE_PROJECT" "$PROJECT_NAME" -process "$PROGRAM" -noanalysis -readOnly \
		-scriptPath "$SCRIPTS" "$@" >"$log" 2>&1
	local rc=$?
	if [ "$rc" -ne 0 ] || grep -qE 'REPORT SCRIPT ERROR|Open failed' "$log"; then
		return 1
	fi
	return 0
}

identity_line() {
	local identity
	identity=$("$DBDUMP" "$DATABASE" --identity 2>/dev/null | tr -d '\r' | tail -1)
	[[ "$identity" =~ ^IDENTITY[[:space:]]+basename=[^[:space:]]+[[:space:]]+bytes=([0-9]+)[[:space:]]+fnv=[0-9a-f]{16}$ ]] \
		|| die "dbdump --identity did not report a fingerprint: '$identity'"
	printf '%s\n' "$identity"
}

run_leg() { # $1=leg $2=true|false(native) $3=dir
	local leg=$1 native=$2 dir=$3
	mkdir -p "$dir"
	CMDLOG="$dir/headless-$leg.log.cmd"
	: >"$CMDLOG"
	set_leg "$native"
	rm -f "$dir"/*.references-trace.txt

	# 1) five read entries
	headless "$dir/$leg-trace.log" -postScript ReferencesReadTrace.java "$dir" "${MAIN[@]}" \
		|| die "$leg leg: read trace failed (see $dir/$leg-trace.log)"
	local trace
	trace=$(find "$dir" -maxdepth 1 -name '*.references-trace.txt' | head -1)
	[ -n "$trace" ] || die "$leg leg produced no read-trace file"
	grep -q 'RESULT: PASS' "$trace" \
		|| die "$leg leg: ReferencesReadTrace did not report RESULT: PASS (see $trace)"
	cp "$trace" "$dir/read-trace.txt"

	# 2) invariants (shape counts, K1/K2, counters)
	headless "$dir/$leg-probe.log" -postScript ReferencesInvariantProbe.java "${MAIN[@]}" \
		|| die "$leg leg: invariant probe failed (see $dir/$leg-probe.log)"
	script_lines "$dir/$leg-probe.log" | grep -E '^(COUNTERS|FORM|LEAK|ORPHAN|DYN|DYNFAMILY|K1|K2|RESULT)' \
		>"$dir/invariants.txt" || true
	grep -q 'RESULT: PASS' "$dir/invariants.txt" \
		|| die "$leg leg: invariant probe did not report RESULT: PASS (see $dir/invariants.txt)"
	local counters
	counters=$(grep -E '^COUNTERS ' "$dir/invariants.txt" | tail -1)
	[ -n "$counters" ] || die "$leg leg: probe printed no COUNTERS line"

	# 3) main tables (FROM REFS / TO REFS / every dynamic main table)
	headless "$dir/$leg-digest.log" -postScript TableDigest.java "${MAIN[@]}" \
		|| die "$leg leg: main digest failed (see $dir/$leg-digest.log)"
	local main_all main_kept missing_main
	main_all=$(digests "$dir/$leg-digest.log")
	[ -n "$main_all" ] || die "$leg leg: TableDigest produced no DIGEST line"
	# The two anchor tables must exist and have rows; checked first so an import without
	# references is reported as such, not as a "listed but unopenable" divergence.
	printf '%s\n' "$main_all" | grep -qE '^DIGEST FROM REFS count=[1-9]' \
		|| die "$leg leg: FROM REFS digest is absent or empty"
	printf '%s\n' "$main_all" | grep -qE '^DIGEST TO REFS count=[1-9]' \
		|| die "$leg leg: TO REFS digest is absent or empty"
	# A dynamic table that `dbdump --list` registered but Java cannot open is a divergence,
	# not an absent table: stop instead of dropping it from the oracle.
	missing_main=$(printf '%s\n' "$main_all" | grep -c 'missing=1' || true)
	[ "$missing_main" -eq 0 ] || die "$leg leg: $missing_main listed table(s) missing on the Java side"
	local main_empty
	main_kept=$(printf '%s\n' "$main_all" | grep -v 'count=0 ' || true)
	main_empty=$(printf '%s\n' "$main_all" | grep -c 'count=0 ' || true)

	# 4) index siblings (`<dynamic>#0`), stored-key encoding, only for existing big lists
	local idx_all="" idx_kept="" idx_empty=0 idx_state=NONE
	if [ "${#DYN[@]}" -ne 0 ]; then
		headless "$dir/$leg-index.log" -postScript TableRawDigest.java storedkeys "${DYN[@]}" \
			|| die "$leg leg: index digest failed (see $dir/$leg-index.log)"
		grep -q 'RESULT: PASS' <(script_lines "$dir/$leg-index.log") \
			|| die "$leg leg: TableRawDigest did not report RESULT: PASS (see $dir/$leg-index.log)"
		idx_all=$(digests "$dir/$leg-index.log")
		[ -n "$idx_all" ] || die "$leg leg: TableRawDigest produced no DIGEST line"
		idx_kept=$(printf '%s\n' "$idx_all" | grep -v 'count=0 ' || true)
		idx_empty=$(printf '%s\n' "$idx_all" | grep -c 'count=0 ' || true)
		idx_state=VERIFIED
	fi

	# criterion 3: index rows == main rows for every dynamic table
	local name main_count idx_count
	if [ "${#DYN[@]}" -ne 0 ]; then
		for name in "${DYN[@]}"; do
			main_count=$(printf '%s\n' "$main_all" | grep -E "^DIGEST ${name} count=" | head -1 \
				| sed -E 's/.*count=([0-9]+).*/\1/')
			idx_count=$(printf '%s\n' "$idx_all" | grep -E "^DIGEST ${name}#[0-9]+ count=" | head -1 \
				| sed -E 's/.*count=([0-9]+).*/\1/')
			[ -n "$main_count" ] || die "$leg leg: no main digest for $name"
			[ -n "$idx_count" ] || die "$leg leg: no index digest for $name#0"
			[ "$main_count" = "$idx_count" ] \
				|| die "$leg leg: $name rows=$main_count but $name#0 rows=$idx_count"
		done
	fi

	# 5) db provenance + oracles + verify (the Rust reader judges)
	local identity bytes
	identity=$(identity_line)
	bytes=${identity#*bytes=}
	bytes=${bytes%% *}

	printf '# db %s sha256=%s produced=%s by=run-ls7-references-pair.sh tag=%s leg=%s\n' \
		"${identity#IDENTITY }" "$DB_SHA" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$TAG" "$leg" \
		>"$dir/main-oracle.txt"
	printf '%s\n' "$main_kept" >>"$dir/main-oracle.txt"
	"$DBDUMP" "$DATABASE" --verify "$dir/main-oracle.txt" >"$dir/main-verify.out" 2>"$dir/main-verify.err"
	local main_rc=$?
	grep -q "$DB_SHA" "$dir/main-verify.out" \
		|| die "$leg leg: dbdump did not echo the oracle's db sha256 ($DB_SHA); see main-verify.out"

	local idx_rc=0
	printf '# db %s sha256=%s produced=%s by=run-ls7-references-pair.sh storedkeys=1 tag=%s leg=%s\n' \
		"${identity#IDENTITY }" "$DB_SHA" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$TAG" "$leg" \
		>"$dir/rawkey-oracle.txt"
	if [ -n "$idx_kept" ]; then
		printf '%s\n' "$idx_kept" >>"$dir/rawkey-oracle.txt"
		"$DBDUMP" "$DATABASE" --verify "$dir/rawkey-oracle.txt" >"$dir/index-verify.out" 2>"$dir/index-verify.err"
		idx_rc=$?
	else
		echo "# EMPTY no dynamic table in this corpus（ABSENT，不折算成 0 行）" >>"$dir/rawkey-oracle.txt"
		: >"$dir/index-verify.out"
		: >"$dir/index-verify.err"
		idx_state=ABSENT
	fi

	{
		echo "tag: $TAG"
		echo "leg: $leg native=$native"
		echo "source-project: $SOURCE_PROJECT"
		echo "database: $DATABASE"
		echo "db-sha256: $DB_SHA"
		echo "db-bytes: $bytes"
		echo "corpus: $CORPUS"
		echo "tables: ${MAIN[*]} (+ <dynamic>#0 index siblings)"
		echo "dbdump: $DBDUMP"
		echo "command: $dir/headless-$leg.log.cmd"
		echo "oracle kept: main=$(printf '%s\n' "$main_kept" | grep -c .) index=$(printf '%s\n' "$idx_kept" | grep -c . || true)"
		echo "oracle dropped: main_empty=$main_empty index_empty=$idx_empty"
		echo "counters: $counters"
		echo "index-verify: $idx_state (exit=$idx_rc)"
		echo "exit: $main_rc"
		echo
		echo '-- main verify stdout --'
		cat "$dir/main-verify.out"
		echo '-- main verify stderr --'
		cat "$dir/main-verify.err"
		echo '-- index verify stdout --'
		cat "$dir/index-verify.out"
	} >"$dir/verify.txt"

	[ "$main_rc" -eq 0 ] || die "$leg leg: main table verify failed exit=$main_rc (see $dir/verify.txt)"
	[ "$idx_rc" -eq 0 ] || die "$leg leg: index verify failed exit=$idx_rc (see $dir/verify.txt)"

	python3 - "$dir/store-manifest.json" "$TAG" "$leg" "$native" "$DATABASE" "$DB_SHA" "$bytes" \
		"$DLL" "$DLL_SHA" "$PROGRAM" "$GIT_HEAD" "$LIST" <<'PY'
import json
import sys

out, tag, leg, native, database, sha, size, dll, dll_sha, program, head, listing = sys.argv[1:13]
tables = []
with open(listing, encoding='utf-8', errors='replace') as handle:
	for line in handle:
		line = line.rstrip('\n')
		if not line:
			continue
		parts = line.split('\t')
		entry = {'name': parts[0]}
		for field in parts[1:]:
			if '=' in field:
				key, value = field.split('=', 1)
				entry[key] = value
		tables.append(entry)
manifest = {
	'tag': tag,
	'leg': leg,
	'nativeL2IndexRow': native,
	'program': program,
	'database': database,
	'db_sha256': sha,
	'db_bytes': int(size),
	'dll': dll,
	'dll_sha256': dll_sha,
	'git_head': head,
	'switches': {
		'ghidra.db.nativeBufferMgr.enabled': 'true',
		'ghidra.db.nativeManaged.enabled': 'true',
		'ghidra.db.nativeTable.enabled': 'true',
		'ghidra.db.nativeL2IndexRow.enabled': native,
		'ghidra.db.nativeReferenceRowCodec.enabled': native + ' (requested; product switch not landed, design §6)',
	},
	'table_count': len(tables),
	'tables': tables,
}
with open(out, 'w', encoding='utf-8') as handle:
	json.dump(manifest, handle, ensure_ascii=False, indent=1, sort_keys=True)
	handle.write('\n')
PY
	[ -s "$dir/store-manifest.json" ] || die "$leg leg: store-manifest.json not written"

	python3 - "$dir/source-hashes.json" "$SCRIPTS" "$HEADLESS" "$DBDUMP" "$DLL" "$DATABASE" "$GIT_HEAD" <<'PY'
import hashlib
import json
import os
import sys

out, scripts, headless, dbdump, dll, database, head = sys.argv[1:8]
files = {}
for path in (os.path.join(scripts, name) for name in
		('ReferencesReadTrace.java', 'ReferencesInvariantProbe.java',
		 'run-ls7-references-pair.sh', 'README.md', 'TableDigest.java', 'TableRawDigest.java')):
	if os.path.isfile(path):
		with open(path, 'rb') as handle:
			files[os.path.basename(path)] = hashlib.sha256(handle.read()).hexdigest()
	else:
		files[os.path.basename(path)] = 'ABSENT'
for label, path in (('headless', headless), ('dbdump', dbdump), ('dll', dll), ('database', database)):
	try:
		with open(path, 'rb') as handle:
			files[label] = hashlib.sha256(handle.read()).hexdigest()
	except OSError as error:
		files[label] = 'ERROR ' + error.strerror
with open(out, 'w', encoding='utf-8') as handle:
	json.dump({'git_head': head, 'sha256': files}, handle, ensure_ascii=False, indent=1, sort_keys=True)
	handle.write('\n')
PY
	[ -s "$dir/source-hashes.json" ] || die "$leg leg: source-hashes.json not written"

	echo "LS7-M1: leg=$leg tag=$TAG main_verify=0 index_verify=$idx_state db_sha=$DB_SHA"
}

JAVA_DIR="$ROOT/java"
NATIVE_DIR="$ROOT/native"
mkdir -p "$JAVA_DIR" "$NATIVE_DIR"

run_leg java false "$JAVA_DIR"
run_leg native true "$NATIVE_DIR"

# ---------------------------------------------------------------- comparisons
# Traces: line 1 (LEG) is the only allowed data delta; TRACE-FNV is derived and excluded,
# then recomputed line by line below.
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

# Invariants: shape counts only. COUNTERS and RESULT are leg-attributed (DA230: the Java
# leg is structurally 0 on native-only counters), so they are recorded per leg, not compared.
grep -vE '^(COUNTERS|RESULT)' "$JAVA_DIR/invariants.txt" >"$ROOT/java-invariants-cmp.txt" || true
grep -vE '^(COUNTERS|RESULT)' "$NATIVE_DIR/invariants.txt" >"$ROOT/native-invariants-cmp.txt" || true
if cmp -s "$ROOT/java-invariants-cmp.txt" "$ROOT/native-invariants-cmp.txt"; then
	echo "invariants: MATCH lines=$(grep -c . "$ROOT/java-invariants-cmp.txt" || true)" \
		>"$ROOT/invariants-diff.txt"
	SAME_INV=1
else
	diff -u "$ROOT/java-invariants-cmp.txt" "$ROOT/native-invariants-cmp.txt" \
		>"$ROOT/invariants-diff.txt" || true
	SAME_INV=0
fi
INV_DIFFS=$(grep -cE '^[+-][^+-]' "$ROOT/invariants-diff.txt" || true)

grep -E '^DIGEST ' "$JAVA_DIR/main-oracle.txt" >"$ROOT/java-all-oracle-digests.txt" || true
grep -E '^DIGEST ' "$JAVA_DIR/rawkey-oracle.txt" >>"$ROOT/java-all-oracle-digests.txt" || true
grep -E '^DIGEST ' "$NATIVE_DIR/main-oracle.txt" >"$ROOT/native-all-oracle-digests.txt" || true
grep -E '^DIGEST ' "$NATIVE_DIR/rawkey-oracle.txt" >>"$ROOT/native-all-oracle-digests.txt" || true
if cmp -s "$ROOT/java-all-oracle-digests.txt" "$ROOT/native-all-oracle-digests.txt"; then
	echo "oracle: MATCH digests=$(grep -c . "$ROOT/java-all-oracle-digests.txt")" >"$ROOT/oracle-diff.txt"
	SAME_ORACLE=1
else
	diff -u "$ROOT/java-all-oracle-digests.txt" "$ROOT/native-all-oracle-digests.txt" >"$ROOT/oracle-diff.txt" || true
	SAME_ORACLE=0
fi
ORACLE_DIFFS=$(grep -cE '^[+-][^+-]' "$ROOT/oracle-diff.txt" || true)

FORMS=$(grep -hE '^FORM ' "$ROOT/java-invariants-cmp.txt" | tr '\n' ' ')
{
	echo "# LS-7 M1 read-path pair（References 域，product 零接线）"
	echo
	echo "tag: $TAG"
	echo "program: $PROGRAM"
	echo "database: $DATABASE"
	echo "db-sha256: $DB_SHA"
	echo "dll-sha256: $DLL_SHA"
	echo "dynamic-tables: ${DYN[*]:-none}（按 \`dbdump --list\` 实枚举，共 ${#DYN[@]} 张）"
	echo "switches: nativeBufferMgr/Managed/Table=true（两腿）；nativeL2IndexRow java=false native=true；nativeReferenceRowCodec=requested-only（产品开关未落地，片设计 §6）"
	echo
	echo "| 判据 | 结果 |"
	echo "|---|---|"
	echo "| 1/2 主表+大列表 digest（Java \`TableDigest\` vs \`dbdump --verify\`） | java exit=0 / native exit=0 |"
	echo "| 3 索引兄弟 \`#0\`（\`TableRawDigest storedkeys\` vs \`dbdump --verify\`）+ 行数==主表 | java/native 逐表相等，verify exit=0，见 verify.txt |"
	echo "| 4 哨兵形态计数（两腿） | $([ "$SAME_INV" = 1 ] && echo "MATCH $FORMS" || echo "DIFF diffs=$INV_DIFFS") |"
	echo "| 5 无 JVM 读（\`dbdump --verify\` 四层 digest） | 4 份 oracle 全 exit=0（每腿 main + index） |"
	echo "| 6 非退化基线 | 不在本脚本内：按片设计 §7.2 由 CI 另跑 \`:DB:test\` / \`:SoftwareModeling:test\` |"
	echo
	echo "read-trace: $([ "$SAME_TRACE" = 1 ] && echo "MATCH lines java=$JAVA_LINES native=$NATIVE_LINES（TRACE-FNV 排除）" || echo "DIFF lines java=$JAVA_LINES native=$NATIVE_LINES diffs=$TRACE_DIFFS")"
	echo "trace-fnv: $(grep -E 'data-only (MATCH|DIFF)' "$ROOT/trace-fnv.txt" || echo missing)"
	echo "invariants: $([ "$SAME_INV" = 1 ] && echo "MATCH（COUNTERS/RESULT 按腿归因，不参与比较）" || echo "DIFF diffs=$INV_DIFFS")"
	echo "oracle: $([ "$SAME_ORACLE" = 1 ] && echo MATCH || echo "DIFF diffs=$ORACLE_DIFFS")"
	echo "counters(java): $(grep -h '^COUNTERS ' "$JAVA_DIR/invariants.txt" | tail -1)"
	echo "counters(native): $(grep -h '^COUNTERS ' "$NATIVE_DIR/invariants.txt" | tail -1)"
	echo
	echo "RESULT: $([ "$SAME_TRACE" = 1 ] && [ "$SAME_FNV" = 1 ] && [ "$SAME_INV" = 1 ] && [ "$SAME_ORACLE" = 1 ] && echo PASS || echo FAIL)"
} >"$ROOT/report.md"
cat "$ROOT/report.md"

[ "$SAME_TRACE" = 1 ] || die "read traces differ; see $ROOT/read-trace-diff.txt（首轮不等即停，不进入接线类工作）"
[ "$SAME_FNV" = 1 ] || die "trace FNV coverage failed; see $ROOT/trace-fnv.txt"
[ "$SAME_INV" = 1 ] || die "sentinel shape counts differ; see $ROOT/invariants-diff.txt"
[ "$SAME_ORACLE" = 1 ] || die "oracles differ; see $ROOT/oracle-diff.txt"
echo "LS-7 M1 pair PASS tag=$TAG dynamic=${#DYN[@]} size java=$JAVA_LINES native=$NATIVE_LINES"
