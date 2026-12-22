#!/usr/bin/env bash
# LS-6 M3 exit pair (per corpus): digest diff pair, no-JVM readback, row-level
# cross-engine reopen, full-database masked rows (add-on), non-degradation is a
# separate script.
#
# Criteria as ruled on 2026-12-22 (design §4.2, corrected in this patch):
#   1. row equivalence: `Function Data` main digest (count/keyfnv/bodyfnv) is
#      byte-identical across legA (row switches off) and legB (row switches on);
#      `Thunk Functions` is judged by the corpus' actual row count -- 0 before
#      the payload is EMPTY (shape only, no equivalence claimed), 1 after the
#      payload is the positive case and is compared the same way;
#   2. zero-row / absent fallback: the pre-payload `Thunk Functions` shape
#      (ver / root=-1 / rows=0) is recorded from `dbdump --list`, never folded
#      into a digest; the two tag tables are absent and are recorded ABSENT,
#      with no equivalence claim (they are out of M3 exit scope, D1);
#   3. cross-engine: legB (kernel write) is reopened read-only on the same .gbf
#      with both row switches OFF (C7 globals stay on) and the Java read must be
#      byte-identical; legA (Java write) is verified by `dbdump --verify`;
#   4. no-JVM read: `dbdump --verify` on the same saved .gbf for both oracles
#      (main tables + index sibling), judged by the Rust exit code;
#   5. non-degradation: `run-ls6-m3-nondegradation.sh`, not in this script.
# Add-on (not a §4.2 item): every readable table's logical rows are identical
# across legs under the DA186 Q4=a mask set, reused verbatim from
# `docs/programdb/tools/ls8-m3/full_db_mask_compare.py` (never widened).
#
# Leg shape (ruling B): both legs keep `ghidra.db.nativeBufferMgr.enabled`,
# `ghidra.db.nativeManaged.enabled`, `ghidra.db.nativeTable.enabled` = true --
# C7 removed the Java memory runtime, so `nativeMem.enabled=false` throws
# `T1: compatibility mode removed` at construction (MemoryMapDBBase:258-263).
# The only leg delta is `nativeFunctionRowCodec` + `nativeL2IndexRow`.
#
# Contract traps kept from ls6-m1 / ls6-m2:
#   * headless prefixes every line; strip the prefix first, then the trailing
#     whitespace, then the "(Script)" suffix; never grep '^DIGEST ' in a log,
#   * no program.save() inside a script (headless locks/saves the writable pass),
#   * oracle headers carry key=value tokens only, no spaces in values,
#   * a missing table is recorded ABSENT, never folded into count=0,
#   * no `key >= 0` guard: function row keys are symbol ids and may be negative,
#   * cross-leg comparison excludes the WIRING lines (java is structurally 0)
#     and compares PAYLOAD lines only.
#
# Usage:
#   TAG=<npp|node> SOURCE_PROJECT=... PROGRAM=... EVIDENCE=... HEADLESS=... \
#   DBDUMP=... DLL=... SCRIPTS=<ls6-m2 dir> [TABLE_SCRIPTS=<DB/ghidra_scripts>] \
#   [MASK_TOOL=<ls8-m3/full_db_mask_compare.py>] ./run-ls6-function-m3-pair.sh
#   EVIDENCE is the per-corpus root (`.../<YYYYMMDD>-m3`); this script writes
#   `legA-$TAG` (java) and `legB-$TAG` (native) under it.
#   Optional: CORPUS=<path> EXPECT_CORPUS_SHA256=<hex>
#
# Exit: 0 = every criterion holds; 1 = FAIL (fatal, never a warning); 3 = ENV-GAP.

set -u

TAG=${TAG:-}
SOURCE_PROJECT=${SOURCE_PROJECT:-}
PROGRAM=${PROGRAM:-}
EVIDENCE=${EVIDENCE:-}
HEADLESS=${HEADLESS:-}
DBDUMP=${DBDUMP:-}
DLL=${DLL:-}
SCRIPTS=${SCRIPTS:-}
TABLE_SCRIPTS=${TABLE_SCRIPTS:-$SCRIPTS}
TOOLS=${TOOLS:-$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)}
MASK_TOOL=${MASK_TOOL:-$TOOLS/../ls8-m3/full_db_mask_compare.py}
PROJECT_NAME=${PROJECT_NAME:-ls6-m1}
WORK=${WORK:-$PWD/build/ls6-m3/$TAG}
CORPUS=${CORPUS:-}
EXPECT_CORPUS_SHA256=${EXPECT_CORPUS_SHA256:-}
MAIN_TABLES=("Function Data" "Thunk Functions")
INDEX_TABLE="Thunk Functions"
TAG_TABLES=("Function Tags" "Function Tag Map" "Function Tag Map#0")
ROOT="$EVIDENCE"
LEG_A="$ROOT/legA-$TAG"
LEG_B="$ROOT/legB-$TAG"
JAVA_DB=""
NATIVE_DB=""

fatal() { echo "LS6-M3: FAIL $*" >&2; exit 1; }

# ---------------------------------------------------------------- 0) preflight
missing=()
for item in TAG SOURCE_PROJECT PROGRAM EVIDENCE HEADLESS DBDUMP DLL SCRIPTS; do
	eval "value=\${$item:-}"
	if [ -z "$value" ]; then
		missing+=("$item（未设置）")
		continue
	fi
	case $item in
		HEADLESS|DBDUMP) [ -x "$value" ] || missing+=("$value（不可执行）") ;;
		DLL) [ -f "$value" ] || missing+=("$value（共享库不存在）") ;;
		SOURCE_PROJECT) [ -d "$value" ] || missing+=("$value（工程目录不存在）") ;;
		SCRIPTS) [ -d "$value" ] || missing+=("$value（探针目录不存在）") ;;
	esac
done
if [ -d "$SCRIPTS" ] && [ ! -f "$SCRIPTS/FunctionWritePayload.java" ]; then
	missing+=("$SCRIPTS/FunctionWritePayload.java（M2 写腿探针）")
fi
for script in TableDigest.java TableRawDigest.java; do
	[ -f "$TABLE_SCRIPTS/$script" ] || missing+=("$TABLE_SCRIPTS/$script（Ghidra/Framework/DB/ghidra_scripts）")
done
[ -f "$MASK_TOOL" ] || missing+=("$MASK_TOOL（LS-8 掩码比对，本片加项沿用不扩）")
if [ "${#missing[@]}" -ne 0 ]; then
	echo "LS6-M3: BLOCKED env-gap" >&2
	for item in "${missing[@]}"; do echo "  missing: $item" >&2; done
	exit 3
fi

[ -d "$SOURCE_PROJECT" ] || fatal "source project missing: $SOURCE_PROJECT"
DLL_SHA=$(sha256sum "$DLL" | cut -d' ' -f1)
mkdir -p "$LEG_A" "$LEG_B"

if [ -n "$EXPECT_CORPUS_SHA256" ]; then
	[ -f "$CORPUS" ] || fatal "CORPUS=$CORPUS is not a file, cannot check the pin"
	CORPUS_SHA=$(sha256sum "$CORPUS" | cut -d' ' -f1)
	[ "$CORPUS_SHA" = "$EXPECT_CORPUS_SHA256" ] \
		|| fatal "corpus sha256=$CORPUS_SHA != expected $EXPECT_CORPUS_SHA256"
else
	CORPUS_SHA=""
fi
if [ -n "$CORPUS" ] && [ -f "$CORPUS" ]; then
	CORPUS_BYTES=$(stat -c %s "$CORPUS")
	CORPUS_SHA=${CORPUS_SHA:-$(sha256sum "$CORPUS" | cut -d' ' -f1)}
else
	CORPUS_BYTES="-"
fi

script_path() {
	if [ "$SCRIPTS" = "$TABLE_SCRIPTS" ]; then
		printf '%s' "$SCRIPTS"
	else
		printf '%s;%s' "$SCRIPTS" "$TABLE_SCRIPTS"
	fi
}

set_leg() { # $1=row switches on|off
	local on=$1
	local sw="-Dghidra.db.nativeBufferMgr.enabled=true -Dghidra.db.nativeManaged.enabled=true -Dghidra.db.nativeTable.enabled=true"
	sw="$sw -Dghidra.db.nativeL2IndexRow.enabled=$on -Dghidra.db.nativeFunctionRowCodec.enabled=$on"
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
		-scriptPath "$(script_path)" "$@" >"$log" 2>&1
	local rc=$?
	if [ "$rc" -ne 0 ] || grep -qE 'REPORT SCRIPT ERROR|Open failed' "$log"; then
		return 1
	fi
	return 0
}

digest_lines() {
	grep -E 'DIGEST ' "$1" \
		| sed -E 's/.*(DIGEST )/\1/' \
		| sed -E 's/[[:space:]]+$//' \
		| sed -E 's/[[:space:]]+\([A-Za-z]+\)$//'
}

db_of() { # $1=project-dir
	find "$1/$PROJECT_NAME.rep/idata/00/~00000000.db" -maxdepth 1 -name '*.gbf' \
		-printf '%T@ %p\n' 2>/dev/null | sort -n | tail -1 | cut -d' ' -f2-
}

list_field() { # $1=list file $2=table $3=key -> value
	awk -F'\t' -v n="$2" -v key="$3" '
		$1 == n {
			for (i = 2; i <= NF; i++) {
				eq = index($i, "=")
				if (eq > 1 && substr($i, 1, eq - 1) == key) {
					print substr($i, eq + 1)
					exit
				}
			}
		}' "$1"
}

list_has() { # $1=list file $2=table
	awk -F'\t' -v n="$2" '$1 == n { found = 1 } END { exit(found ? 0 : 1) }' "$1"
}

list_tables() { grep -c . "$1" || true; }

count_of() { # $1=digest text $2=table
	printf '%s\n' "$1" | grep -E "^DIGEST ${2} " | head -1 | sed -E 's/.*count=([0-9]+).*/\1/'
}

token_of() { # $1=manifest $2=line regex $3=key
	local line
	line=$(grep -E "$2" "$1" | tail -1)
	printf '%s\n' "$line" | tr ' ' '\n' | sed -nE "s/^$3=(.*)$/\1/p" | tail -1
}

read_counter() { # $1=manifest $2=key; non-zero when absent or not decimal
	local value
	value=$(token_of "$1" '^WIRING counters ' "$2")
	[ -n "$value" ] || value=$(token_of "$1" '^WIRING globals ' "$2")
	[ -n "$value" ] || return 1
	case $value in
		''|*[!0-9]*) return 1 ;;
	esac
	printf '%s' "$value"
}

# ------------------------------------------------------- 1) pre-payload shape
# Criterion 2: shape only, from `dbdump --list` (no JVM, no digest). The corpus'
# actual row count decides: 0 is EMPTY, anything else is recorded POSITIVE-pre
# and is judged by the post-payload digest, which includes those rows.
SRC_DB=$(db_of "$SOURCE_PROJECT")
[ -n "$SRC_DB" ] || fatal "no .gbf under $SOURCE_PROJECT/$PROJECT_NAME.rep/idata/00/~00000000.db"
SRC_SHA=$(sha256sum "$SRC_DB" | cut -d' ' -f1)
"$DBDUMP" "$SRC_DB" --list >"$ROOT/list-source-$TAG.txt" 2>/dev/null \
	|| fatal "dbdump --list failed on the source database"
[ -s "$ROOT/list-source-$TAG.txt" ] || fatal "dbdump --list produced no table for the source database"

{
	echo "tag: $TAG"
	echo "database: $SRC_DB"
	echo "db-sha256: $SRC_SHA"
	echo "source: pre-payload import（本脚本只读，不写源工程）"
	for name in "${MAIN_TABLES[@]}" "$INDEX_TABLE#0" "${TAG_TABLES[@]}"; do
		if ! list_has "$ROOT/list-source-$TAG.txt" "$name"; then
			echo "table: $name ABSENT"
			continue
		fi
		echo "table: $name ver=$(list_field "$ROOT/list-source-$TAG.txt" "$name" ver) root=$(list_field "$ROOT/list-source-$TAG.txt" "$name" root) rows=$(list_field "$ROOT/list-source-$TAG.txt" "$name" rows) reader=$(list_field "$ROOT/list-source-$TAG.txt" "$name" reader)"
	done
} >"$ROOT/before-shape-$TAG.txt"

PRE_FUNC_ROWS=$(list_field "$ROOT/list-source-$TAG.txt" "Function Data" rows)
PRE_THUNK_ROWS=$(list_field "$ROOT/list-source-$TAG.txt" "Thunk Functions" rows)
PRE_THUNK_ROOT=$(list_field "$ROOT/list-source-$TAG.txt" "Thunk Functions" root)
[ -n "$PRE_FUNC_ROWS" ] && [ "$PRE_FUNC_ROWS" != "-" ] || fatal "Function Data is unreadable before the payload"
[ -n "$PRE_THUNK_ROWS" ] && [ "$PRE_THUNK_ROWS" != "-" ] || fatal "Thunk Functions is unreadable before the payload"
case $PRE_FUNC_ROWS in
	''|*[!0-9]*) fatal "Function Data rows=$PRE_FUNC_ROWS is not decimal" ;;
esac
case $PRE_THUNK_ROWS in
	''|*[!0-9]*) fatal "Thunk Functions rows=$PRE_THUNK_ROWS is not decimal" ;;
esac
[ "$PRE_FUNC_ROWS" -gt 0 ] || fatal "Function Data rows=0: the criterion-1 main table is empty"

if [ "$PRE_THUNK_ROWS" -eq 0 ]; then
	[ "$PRE_THUNK_ROOT" = "-1" ] \
		|| fatal "Thunk Functions rows=0 but root=$PRE_THUNK_ROOT, expected root=-1 (empty-table shape)"
	echo "shape: Thunk Functions EMPTY ver=0 root=-1 rows=0 -> shape only, no row equivalence" \
		>>"$ROOT/before-shape-$TAG.txt"
	THUNK_PRE_VERDICT="EMPTY"
else
	echo "shape: Thunk Functions POSITIVE-PRE rows=$PRE_THUNK_ROWS -> judged by the post-payload digest" \
		>>"$ROOT/before-shape-$TAG.txt"
	THUNK_PRE_VERDICT="POSITIVE-PRE"
fi
for name in "${TAG_TABLES[@]}"; do
	if list_has "$ROOT/list-source-$TAG.txt" "$name"; then
		echo "tag-table: $name PRESENT（不在 M3 出口内，随 D1 另单，不作等价）" \
			>>"$ROOT/before-shape-$TAG.txt"
	else
		echo "tag-table: $name ABSENT（只证不存在；不作行等价，M3 不建标签负载）" \
			>>"$ROOT/before-shape-$TAG.txt"
	fi
done

# --------------------------------------------------------------- 2) one leg
run_leg() { # $1=leg(A|B) $2=native(true|false) $3=dir
	local leg=$1 native=$2 dir=$3
	mkdir -p "$dir"
	rm -rf "$WORK/$TAG/$leg"
	mkdir -p "$WORK/$TAG"
	cp -a "$SOURCE_PROJECT/." "$WORK/$TAG/$leg/" || fatal "$leg: project copy failed"
	local proj="$WORK/$TAG/$leg"
	set_leg "$native"

	# 1) writable pass: the M2 payload probe, headless saves at pass end
	headless "$proj" "$dir/$leg-payload.log" false -postScript FunctionWritePayload.java "$dir" \
		|| fatal "$leg leg: payload pass failed (see $dir/$leg-payload.log)"
	local manifest
	manifest=$(find "$dir" -maxdepth 1 -name '*.write-manifest.txt' | head -1)
	[ -n "$manifest" ] || fatal "$leg leg: no write manifest"
	grep -q '^RESULT: PASS' "$manifest" || fatal "$leg leg: payload did not report RESULT: PASS"
	cp "$manifest" "$dir/write-manifest.txt"
	grep -E '^PAYLOAD' "$manifest" >"$dir/payload-only.txt"

	local db db_sha bytes identity
	db=$(db_of "$proj")
	[ -n "$db" ] || fatal "$leg leg: no .gbf after the payload pass"
	db_sha=$(sha256sum "$db" | cut -d' ' -f1)
	identity=$("$DBDUMP" "$db" --identity 2>/dev/null | tr -d '\r' | tail -1)
	[[ "$identity" =~ ^IDENTITY[[:space:]]+basename=[^[:space:]]+[[:space:]]+bytes=([0-9]+)[[:space:]]+fnv=[0-9a-f]{16}$ ]] \
		|| fatal "$leg leg: dbdump --identity did not report a fingerprint: '$identity'"
	bytes=${BASH_REMATCH[1]}

	# 2) read pass on the saved database (leg switches as configured)
	headless "$proj" "$dir/$leg-digest.log" true -postScript TableDigest.java \
		"$(IFS=,; echo "${MAIN_TABLES[*]}")" \
		|| fatal "$leg leg: main digest failed (see $dir/$leg-digest.log)"
	local main_all
	main_all=$(digest_lines "$dir/$leg-digest.log")
	[ -n "$main_all" ] || fatal "$leg leg: TableDigest produced no DIGEST line"
	headless "$proj" "$dir/$leg-index.log" true -postScript TableRawDigest.java storedkeys "$INDEX_TABLE" \
		|| fatal "$leg leg: index digest failed (see $dir/$leg-index.log)"
	local idx_all
	idx_all=$(digest_lines "$dir/$leg-index.log")
	grep -q 'RESULT: PASS' "$dir/$leg-index.log" \
		|| fatal "$leg leg: TableRawDigest did not report RESULT: PASS"

	local func_n thunk_n idx_n
	func_n=$(count_of "$main_all" "Function Data")
	thunk_n=$(count_of "$main_all" "Thunk Functions")
	idx_n=$(count_of "$idx_all" "Thunk Functions#0")
	[ -n "$func_n" ] || fatal "$leg leg: Function Data digest missing"
	[ -n "$thunk_n" ] || fatal "$leg leg: Thunk Functions digest missing"
	[ -n "$idx_n" ] || fatal "$leg leg: Thunk Functions#0 digest missing (ABSENT is never folded into 0)"
	[ "$func_n" -gt 0 ] 2>/dev/null || fatal "$leg leg: Function Data count=$func_n after the payload"
	[ "$thunk_n" -eq "$((PRE_THUNK_ROWS + 1))" ] \
		|| fatal "$leg leg: Thunk Functions count=$thunk_n, expected pre=$PRE_THUNK_ROWS + 1 payload row"
	# Criterion 1 (positive case) needs both main tables and the index sibling.
	printf '%s\n' "$main_all" | grep -q '^DIGEST Function Data ' \
		|| fatal "$leg leg: Function Data digest missing (criterion-1 main table)"
	printf '%s\n' "$main_all" | grep -q '^DIGEST Thunk Functions ' \
		|| fatal "$leg leg: Thunk Functions digest missing (criterion-1 positive case)"
	printf '%s\n' "$main_all" >"$dir/main-digests.txt"
	printf '%s\n' "$idx_all" | grep -E '^DIGEST Thunk Functions#0 ' >"$dir/index-digests.txt"
	[ -s "$dir/index-digests.txt" ] || fatal "$leg leg: empty index digest file"
	# Recorded, not gated: index rows == main rows is a §4.2 M1/M2 invariant, not
	# an M3 exit criterion. A mismatch is printed as INFO and carried in the report.
	local index_parity="INFO index_rows=$idx_n main_rows=$thunk_n"
	[ "$idx_n" = "$thunk_n" ] || index_parity="INFO-MISMATCH index_rows=$idx_n main_rows=$thunk_n"

	# 3) counters sampled in the writable pass (precondition, same caliber as M2)
	local switch_state rw wr dr fw ui verdict
	switch_state=$(token_of "$manifest" '^WIRING switch=' 'switch')
	rw=$(read_counter "$manifest" rowWrites) || fatal "$leg leg: no decimal rowWrites in the manifest"
	wr=$(read_counter "$manifest" writeRefused) || fatal "$leg leg: no decimal writeRefused"
	dr=$(read_counter "$manifest" deleteRefused) || fatal "$leg leg: no decimal deleteRefused"
	fw=$(read_counter "$manifest" fallbackWarnings) || fatal "$leg leg: no decimal fallbackWarnings"
	ui=$(token_of "$manifest" '^WIRING globals ' 'unsupportedIterators')
	[ -n "$switch_state" ] || fatal "$leg leg: no WIRING switch line"
	if [ "$native" = true ]; then
		[ "$switch_state" = "true" ] || fatal "$leg leg: switch=$switch_state on the native leg"
		[ "$rw" -gt 0 ] 2>/dev/null || fatal "$leg leg: rowWrites=$rw, expected > 0 (kernel write precondition)"
		[ "$wr" = "0" ] || fatal "$leg leg: writeRefused=$wr, expected 0"
		[ "$dr" = "0" ] || fatal "$leg leg: deleteRefused=$dr, expected 0"
		[ "$fw" = "0" ] || fatal "$leg leg: fallbackWarnings=$fw on the native leg, expected 0"
		verdict="native: rowWrites=$rw writeRefused=0 deleteRefused=0 fallbackWarnings=0 PASS (precondition)"
	else
		[ "$switch_state" = "false" ] || fatal "$leg leg: switch=$switch_state on the java leg"
		[ "$rw" = "0" ] && [ "$wr" = "0" ] && [ "$dr" = "0" ] \
			|| fatal "$leg leg: row switches off but counters moved (rowWrites=$rw writeRefused=$wr deleteRefused=$dr)"
		verdict="java: N/A (row switches off; counters structurally 0, DA230 §一.1)"
	fi

	# 4) no-JVM readback: main oracle + index oracle, Rust decides the verdict
	local rc_main rc_idx
	{
		echo "${identity/IDENTITY /# db } sha256=$db_sha produced=$(date -u +%Y-%m-%dT%H:%M:%SZ) by=run-ls6-function-m3-pair.sh tag=$TAG leg=$leg tables=Function_Data,Thunk_Functions"
		cat "$dir/main-digests.txt"
	} >"$dir/main-oracle.txt"
	"$DBDUMP" "$db" --verify "$dir/main-oracle.txt" >"$dir/main-verify.out" 2>"$dir/main-verify.err"
	rc_main=$?
	{
		echo "${identity/IDENTITY /# db } sha256=$db_sha produced=$(date -u +%Y-%m-%dT%H:%M:%SZ) by=run-ls6-function-m3-pair.sh tag=$TAG leg=$leg storedkeys=1 table=Thunk_Functions#0"
		cat "$dir/index-digests.txt"
	} >"$dir/index-oracle.txt"
	"$DBDUMP" "$db" --verify "$dir/index-oracle.txt" >"$dir/index-verify.out" 2>"$dir/index-verify.err"
	rc_idx=$?

	{
		echo "tag: $TAG"
		echo "leg: $leg native=$native"
		echo "row-switches: nativeFunctionRowCodec=$native nativeL2IndexRow=$native (C7 globals true, ruling B)"
		echo "source-project: $SOURCE_PROJECT"
		echo "source-db-sha256: $SRC_SHA"
		echo "project: $proj"
		echo "database: $db"
		echo "db-sha256: $db_sha"
		echo "db-bytes: $bytes"
		echo "dll-sha256: $DLL_SHA"
		echo "corpus: ${CORPUS:--} bytes=$CORPUS_BYTES sha256=${CORPUS_SHA:--}"
		echo "tables: Function Data, Thunk Functions, Thunk Functions#0"
		echo "rows: function_data=$func_n thunk_main=$thunk_n thunk_index=$idx_n pre_thunk=$PRE_THUNK_ROWS"
		echo "pre-payload-thunk: $THUNK_PRE_VERDICT"
		echo "switch: $switch_state"
		echo "counters: rowWrites=$rw writeRefused=$wr deleteRefused=$dr"
		echo "globals: fallbackWarnings=$fw unsupportedIterators=$ui"
		echo "index-parity: $index_parity"
		echo "verdict: $verdict"
		echo "oracle: main_kept=$(grep -c . "$dir/main-digests.txt") index_kept=$(grep -c . "$dir/index-digests.txt") dropped=0"
		echo "dbdump: $DBDUMP"
		echo "command: $HEADLESS $proj $PROJECT_NAME -process $PROGRAM -noanalysis -scriptPath $(script_path)"
		echo "verify-exit: main=$rc_main index=$rc_idx"
		echo "exit: $((rc_main == 0 && rc_idx == 0 ? 0 : 1))"
		echo
		echo '-- main stdout --'
		cat "$dir/main-verify.out"
		echo '-- main stderr --'
		cat "$dir/main-verify.err"
		echo '-- index stdout --'
		cat "$dir/index-verify.out"
		echo '-- index stderr --'
		cat "$dir/index-verify.err"
	} >"$dir/verify.txt"

	[ "$rc_main" -eq 0 ] || fatal "$leg leg: main verify failed exit=$rc_main (see $dir/verify.txt)"
	[ "$rc_idx" -eq 0 ] || fatal "$leg leg: index verify failed exit=$rc_idx (see $dir/verify.txt)"

	python3 - "$leg" "$TAG" "$db" "$bytes" "$db_sha" "$func_n" "$thunk_n" "$idx_n" "$DLL_SHA" \
		>"$dir/store-manifest.json" <<'PY'
import json, sys
leg, tag, db, size, sha, func_n, thunk_n, idx_n, dll = sys.argv[1:10]
json.dump({"tag": tag, "leg": leg, "db": db, "bytes": int(size), "sha256": sha,
           "dllSha256": dll, "functionDataRows": int(func_n),
           "thunkMainRows": int(thunk_n), "thunkIndexRows": int(idx_n),
           "note": "whole-file sha256 pairs this run only; it is not a criterion (DA218)"},
          sys.stdout, indent=2)
print()
PY

	{
		echo "HEADLESS=$HEADLESS"
		echo "DBDUMP=$DBDUMP"
		echo "DLL=$DLL"
		echo "SCRIPTS=$SCRIPTS"
		echo "TABLE_SCRIPTS=$TABLE_SCRIPTS"
		echo "MASK_TOOL=$MASK_TOOL"
		echo "GHIDRA_JAVA_OPTIONS=$GHIDRA_JAVA_OPTIONS"
		echo "write: $HEADLESS $proj $PROJECT_NAME -process $PROGRAM -noanalysis -scriptPath $(script_path) -postScript FunctionWritePayload.java $dir"
		echo "read-main: $HEADLESS $proj $PROJECT_NAME -process $PROGRAM -noanalysis -readOnly -scriptPath $(script_path) -postScript TableDigest.java $(IFS=,; echo "${MAIN_TABLES[*]}")"
		echo "read-index: $HEADLESS $proj $PROJECT_NAME -process $PROGRAM -noanalysis -readOnly -scriptPath $(script_path) -postScript TableRawDigest.java storedkeys $INDEX_TABLE"
		echo "verify-main: $DBDUMP $db --verify $dir/main-oracle.txt"
		echo "verify-index: $DBDUMP $db --verify $dir/index-oracle.txt"
	} >"$dir/$leg.log.cmd"

	if [ "$native" = true ]; then
		NATIVE_DB=$db
		NATIVE_SHA=$db_sha
	else
		JAVA_DB=$db
		JAVA_SHA=$db_sha
	fi
	echo "LS6-M3: leg=$leg tag=$TAG func=$func_n thunk=$thunk_n index=$idx_n verify=0,0 db_sha=$db_sha"
}

# ------------------------------------------------- 3) cross-engine reopen (legB)
# Criterion 3, ruling B: the kernel-written .gbf is reopened read-only with both
# row switches OFF (globals stay on) and the Java read must be byte-identical.
cross_engine() {
	local dir="$LEG_B" proj="$WORK/$TAG/B"
	set_leg false
	headless "$proj" "$dir/B-reopen.log" true -postScript TableDigest.java \
		"$(IFS=,; echo "${MAIN_TABLES[*]}")" \
		|| fatal "reopen: main digest failed (see $dir/B-reopen.log)"
	headless "$proj" "$dir/B-reopen-index.log" true -postScript TableRawDigest.java storedkeys "$INDEX_TABLE" \
		|| fatal "reopen: index digest failed (see $dir/B-reopen-index.log)"
	grep -q 'RESULT: PASS' "$dir/B-reopen-index.log" \
		|| fatal "reopen: TableRawDigest did not report RESULT: PASS"
	local main reopen_main idx reopen_idx reopen_sha
	main=$(digest_lines "$dir/B-digest.log" | grep -v '#')
	reopen_main=$(digest_lines "$dir/B-reopen.log")
	printf '%s\n' "$reopen_main" | grep -v '#' >"$dir/reopen-main-digests.txt"
	idx=$(digest_lines "$dir/B-index.log" | grep '#')
	reopen_idx=$(digest_lines "$dir/B-reopen-index.log" | grep '#')
	printf '%s\n' "$reopen_idx" >"$dir/reopen-index-digests.txt"
	reopen_sha=$(sha256sum "$NATIVE_DB" | cut -d' ' -f1)
	local same_main=0 same_index=0
	cmp -s <(printf '%s\n' "$main" | sort) <(sort "$dir/reopen-main-digests.txt") && same_main=1
	cmp -s <(printf '%s\n' "$idx" | sort) <(sort "$dir/reopen-index-digests.txt") && same_index=1
	{
		echo "tag: $TAG"
		echo "caliber: legB kernel write -> reopen read-only, nativeFunctionRowCodec=false nativeL2IndexRow=false"
		echo "globals: nativeBufferMgr/nativeManaged/nativeTable = true (C7; ruling B)"
		echo "database: $NATIVE_DB"
		echo "db-sha256-before: $NATIVE_SHA"
		echo "db-sha256-after: $reopen_sha"
		echo "main-digest: $([ "$same_main" = 1 ] && echo MATCH || echo DIFF)"
		echo "index-digest: $([ "$same_index" = 1 ] && echo MATCH || echo DIFF)"
	} >"$ROOT/cross-engine-$TAG.txt"
	[ "$reopen_sha" = "$NATIVE_SHA" ] || fatal "reopen changed the database ($NATIVE_SHA -> $reopen_sha)"
	[ "$same_main" = 1 ] || fatal "cross-engine: main digests differ after reopening with row switches off"
	[ "$same_index" = 1 ] || fatal "cross-engine: index digests differ after reopening with row switches off"
	echo "LS6-M3: cross-engine MATCH tag=$TAG (reopen with row switches off, globals on)"
}

# ------------------------------------------------ 4) table count reconciliation
# Criterion 4's "table count" layer cannot be carried by `dbdump --verify`: its
# oracle only holds DIGEST lines and the parser refuses count=0/missing=1. The
# layer is reconciled here from `dbdump --list`: leg table counts equal, and for
# every table in the Java oracle the list's rows= equals the oracle count.
table_count() {
	"$DBDUMP" "$JAVA_DB" --list >"$ROOT/list-legA-$TAG.txt" 2>/dev/null || fatal "dbdump --list failed on legA"
	"$DBDUMP" "$NATIVE_DB" --list >"$ROOT/list-legB-$TAG.txt" 2>/dev/null || fatal "dbdump --list failed on legB"
	local a b
	a=$(list_tables "$ROOT/list-legA-$TAG.txt")
	b=$(list_tables "$ROOT/list-legB-$TAG.txt")
	{
		echo "tag: $TAG"
		echo "caliber: dbdump --list（深 表数/行数 对账；不用 --verify，其 oracle 拒绝 count=0/missing=1）"
		echo "tables: legA=$a legB=$b"
		echo "table-count: $([ "$a" = "$b" ] && echo MATCH || echo DIFF)"
	} >"$ROOT/table-count-$TAG.txt"
	[ "$a" = "$b" ] || fatal "table count differs across legs (legA=$a legB=$b)"

	local leg dir db name count listed verdict
	for leg in A B; do
		if [ "$leg" = A ]; then dir="$LEG_A"; db="$JAVA_DB"; else dir="$LEG_B"; db="$NATIVE_DB"; fi
		for name in "${MAIN_TABLES[@]}" "$INDEX_TABLE#0"; do
			count=$(grep -hE "^DIGEST ${name} " "$dir/main-digests.txt" "$dir/index-digests.txt" 2>/dev/null \
				| head -1 | sed -E 's/.*count=([0-9]+).*/\1/')
			[ -n "$count" ] || fatal "leg$leg: no oracle count for $name"
			if [ "$leg" = A ]; then
				listed=$(list_field "$ROOT/list-legA-$TAG.txt" "$name" rows)
			else
				listed=$(list_field "$ROOT/list-legB-$TAG.txt" "$name" rows)
			fi
			verdict="MATCH"
			[ "$listed" = "$count" ] || verdict="DIFF"
			echo "leg$leg: $name oracle=$count list=$listed $verdict" >>"$ROOT/table-count-$TAG.txt"
			[ "$verdict" = "MATCH" ] \
				|| fatal "leg$leg: $name oracle=$count but dbdump --list rows=$listed"
		done
	done
	echo "LS6-M3: table-count MATCH tag=$TAG tables=$a"
}

# --------------------------------------------------------- main sequence
run_leg A false "$LEG_A"
run_leg B true "$LEG_B"
cross_engine

# --- criterion 1: digest diff pair (main + index) ---------------------------
SAME_MAIN=0; SAME_INDEX=0; SAME_PAYLOAD=0
if cmp -s "$LEG_A/main-digests.txt" "$LEG_B/main-digests.txt"; then
	echo "main-digest: MATCH" >"$ROOT/main-digest-diff-$TAG.txt"
	SAME_MAIN=1
else
	diff -u "$LEG_A/main-digests.txt" "$LEG_B/main-digests.txt" >"$ROOT/main-digest-diff-$TAG.txt" || true
fi
if cmp -s "$LEG_A/index-digests.txt" "$LEG_B/index-digests.txt"; then
	echo "index-digest: MATCH" >"$ROOT/index-digest-diff-$TAG.txt"
	SAME_INDEX=1
else
	diff -u "$LEG_A/index-digests.txt" "$LEG_B/index-digests.txt" >"$ROOT/index-digest-diff-$TAG.txt" || true
fi
# PAYLOAD lines only: the WIRING lines differ by design (java is structurally 0).
if cmp -s "$LEG_A/payload-only.txt" "$LEG_B/payload-only.txt"; then
	echo "payload: MATCH (PAYLOAD lines only; WIRING excluded)" >"$ROOT/payload-diff-$TAG.txt"
	SAME_PAYLOAD=1
else
	diff -u "$LEG_A/payload-only.txt" "$LEG_B/payload-only.txt" >"$ROOT/payload-diff-$TAG.txt" || true
fi

table_count

# --- add-on: full-database masked rows (not a §4.2 item) --------------------
MASK_OUT="$ROOT/full-db-mask-$TAG.txt"
MASK_RC=0
python3 "$MASK_TOOL" --dbdump "$DBDUMP" --java "$JAVA_DB" --native "$NATIVE_DB" \
	--out "$MASK_OUT" || MASK_RC=$?
MASK_RESULT=$(grep -E '^RESULT: ' "$MASK_OUT" 2>/dev/null | tail -1 || true)
[ -n "$MASK_RESULT" ] || MASK_RESULT="RESULT: MISSING"
MASK_RESULT=${MASK_RESULT#RESULT: }
SAME_FULLDB=0
[ "$MASK_RC" -eq 0 ] && SAME_FULLDB=1

# --- source hashes ---------------------------------------------------------
python3 - "$TOOLS" "$SCRIPTS" "$TABLE_SCRIPTS" "$DBDUMP" "$MASK_TOOL" "$ROOT" "$TAG" <<'PY' >/dev/null
import hashlib, json, os, sys
tools, scripts, table_scripts, dbdump, mask, root, tag = sys.argv[1:8]
paths = [
    os.path.join(scripts, "FunctionWritePayload.java"),
    os.path.join(table_scripts, "TableDigest.java"),
    os.path.join(table_scripts, "TableRawDigest.java"),
    os.path.join(tools, "run-ls6-function-m3-pair.sh"),
    os.path.join(tools, "run-ls6-m3-nondegradation.sh"),
    os.path.join(tools, "README.md"),
    mask,
    "docs/programdb/design/l2-slice-function-design.md",
    dbdump,
]
def sha(path):
    try:
        with open(path, "rb") as handle:
            return hashlib.sha256(handle.read()).hexdigest()
    except OSError:
        return "absent"
out = {p: sha(p) for p in paths}
out["dbdump"] = sha(dbdump)
out["maskTool"] = sha(mask)
text = json.dumps(out, indent=2, sort_keys=True) + "\n"
for target in (os.path.join(root, "source-hashes-%s.json" % tag),
               os.path.join(root, "legA-%s" % tag, "source-hashes.json"),
               os.path.join(root, "legB-%s" % tag, "source-hashes.json")):
    os.makedirs(os.path.dirname(target), exist_ok=True)
    with open(target, "w", encoding="utf-8", newline="\n") as handle:
        handle.write(text)
print(text)
PY

# --- per-leg report + root report ------------------------------------------
leg_report() { # $1=leg dir $2=label
	local dir=$1 label=$2
	{
		echo "# LS-6 M3 leg $label ($TAG)"
		echo
		sed -nE 's/^(tag|leg|row-switches|database|db-sha256|db-bytes|corpus|rows|pre-payload-thunk|switch|counters|globals|index-parity|verdict|oracle|verify-exit|exit): /\1: /p' \
			"$dir/verify.txt"
		echo
		echo "- main-digest vs the other leg: $([ "$SAME_MAIN" = 1 ] && echo MATCH || echo DIFF)"
		echo "- index-digest vs the other leg: $([ "$SAME_INDEX" = 1 ] && echo MATCH || echo DIFF)"
		echo "- payload manifest (PAYLOAD lines): $([ "$SAME_PAYLOAD" = 1 ] && echo MATCH || echo DIFF)"
		echo "- full-db masked rows (add-on): $MASK_RESULT"
		echo "- cross-engine reopen (legB): $(sed -nE 's/^main-digest: //p' "$ROOT/cross-engine-$TAG.txt")"
		echo
		echo "RESULT: $([ "$SAME_MAIN" = 1 ] && [ "$SAME_INDEX" = 1 ] && [ "$SAME_PAYLOAD" = 1 ] && [ "$SAME_FULLDB" = 1 ] && echo PASS || echo FAIL)"
	} >"$dir/report.md"
}
leg_report "$LEG_A" legA
leg_report "$LEG_B" legB

{
	echo "# LS-6 M3 exit pair ($TAG)"
	echo
	echo "tag: $TAG"
	echo "program: $PROGRAM"
	echo "corpus: ${CORPUS:--} bytes=$CORPUS_BYTES sha256=${CORPUS_SHA:--}"
	echo "source-db-sha256: $SRC_SHA"
	echo "dll-sha256: $DLL_SHA"
	echo "legs: legA-$TAG=java(row switches off) legB-$TAG=native(row switches on); C7 globals true on both"
	echo
	echo "| item | verdict |"
	echo "|---|---|"
	echo "| 1 row equivalence: main digest | $([ "$SAME_MAIN" = 1 ] && echo MATCH || echo DIFF) |"
	echo "| 1 row equivalence: Thunk Functions#0 index digest | $([ "$SAME_INDEX" = 1 ] && echo MATCH || echo DIFF) |"
	echo "| 1 constructed payload manifest (PAYLOAD lines) | $([ "$SAME_PAYLOAD" = 1 ] && echo MATCH || echo DIFF) |"
	echo "| 2 pre-payload Thunk Functions shape | $THUNK_PRE_VERDICT（shape from dbdump --list, no digest） |"
	echo "| 2 tag tables | ABSENT 只证不存在（M3 不建标签负载，随 D1 另单；不作等价） |"
	echo "| 3 cross-engine reopen (row switches off) | $(sed -nE 's/^main-digest: //p' "$ROOT/cross-engine-$TAG.txt") |"
	echo "| 4 no-JVM dbdump --verify | main 0/0 index 0/0（两腿四次，退出码见 verify.txt） |"
	echo "| 4 table count / rows reconciliation | $(sed -nE 's/^table-count: //p' "$ROOT/table-count-$TAG.txt") |"
	echo "| add-on full-db masked rows（非 §4.2 条目） | $MASK_RESULT |"
	echo
	echo '- 5 non-degradation: 由 `run-ls6-m3-nondegradation.sh` 单独出数，本脚本不跑 Gradle'
	echo "- index-parity (recorded, not gated): $(sed -nE 's/^index-parity: //p' "$LEG_B/verify.txt")"
	echo
	echo "RESULT: $([ "$SAME_MAIN" = 1 ] && [ "$SAME_INDEX" = 1 ] && [ "$SAME_PAYLOAD" = 1 ] && [ "$SAME_FULLDB" = 1 ] && echo PASS || echo FAIL)"
} >"$ROOT/report-$TAG.md"
cat "$ROOT/report-$TAG.md"

[ "$SAME_MAIN" = 1 ] || fatal "cross-leg main digests differ; see $ROOT/main-digest-diff-$TAG.txt"
[ "$SAME_INDEX" = 1 ] || fatal "cross-leg index digests differ; see $ROOT/index-digest-diff-$TAG.txt"
[ "$SAME_PAYLOAD" = 1 ] || fatal "payload manifests differ; see $ROOT/payload-diff-$TAG.txt"
[ "$SAME_FULLDB" = 1 ] || fatal "full-db masked rows differ; see $MASK_OUT"
echo "LS-6 M3 pair PASS tag=$TAG"
