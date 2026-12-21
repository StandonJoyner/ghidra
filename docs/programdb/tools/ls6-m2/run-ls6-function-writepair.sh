#!/usr/bin/env bash
# LS-6 M2 write leg (rulings D1-D5, 2026-12-22), two legs, per corpus.
#
# Scope (D1): only the two symbolID-keyed tables are wired --
# `Function Data` (FunctionAdapterV3) and `Thunk Functions`
# (ThunkFunctionAdapterV0) plus its `Thunk Functions#0` index. Tag adapters are
# not wired in M2 and are not touched here.
#
# Per leg (java = switches off, native = switches on):
#   1. copy the source project (the import itself is never written),
#   2. writable pass: FunctionWritePayload.java builds the M2 payload on a
#      scratch block (flags combinations, signature source, calling convention,
#      return type, thunk create x2 + clear x1, one row delete) and samples
#      FunctionManagerDB.nativeRowWiringCounts() plus the db globals in the same
#      JVM; headless saves the program at the end of the pass (DA230 section 6
#      deviation 1: no DBHandle.saveAs, no script-side save),
#   3. read-only pass: TableDigest.java for the two main tables,
#      TableRawDigest.java storedkeys for `Thunk Functions#0`,
#   4. dbdump --verify against both oracles (2 per leg, 4 per corpus).
#
# Judgement (D3, fatal on any miss -- never downgraded to a warning):
#   (1) both legs' main-table and #0 digests are byte identical,
#   (2) native leg: rowWrites>0 and writeRefused=0 and deleteRefused=0 and
#       fallbackWarnings=0; java leg records N/A (DA230 section 1.1: its
#       counters are structurally 0, an empty truth, not evidence),
#   (3) index rows == main rows and all four dbdump --verify exit 0.
#
# Contract traps avoided (ls6-m1 lessons + this slice):
#   * headless line prefixes are stripped BEFORE the trailing "(Script)" suffix,
#   * no anchored '^DIGEST ' grep on the headless log,
#   * the manifest records the thunk-clear prior value as `null` when it is null
#     (the getThunkFunctionIds contract allows null and is never treated as []),
#   * no program.save() inside a script (headless owns the transaction/lock),
#   * oracle header fields never carry spaces (table names use underscores),
#   * comparisons exclude the `LEG` line and the derived TRACE-FNV: this runner
#     emits neither, and the PAYLOAD-only manifest diff excludes the counters,
#   * a missing table is recorded ABSENT, never folded into count=0,
#   * guards use existence / equality only, never `key >= 0` (function row keys
#     are symbol ids and may be negative).
#
# Usage:
#   TAG=<npp|node> SOURCE_PROJECT=... PROGRAM=... EVIDENCE=... HEADLESS=... \
#   DBDUMP=... DLL=... SCRIPTS=<this dir> [TABLE_SCRIPTS=<ghidra_scripts dir>] \
#   ./run-ls6-function-writepair.sh
#
# Exit: 0 = every criterion holds; 1 = FAIL; 3 = ENV-GAP.

set -u

TAG=${TAG:?}
SOURCE_PROJECT=${SOURCE_PROJECT:?}
PROGRAM=${PROGRAM:?}
EVIDENCE=${EVIDENCE:?}
HEADLESS=${HEADLESS:?}
DBDUMP=${DBDUMP:?}
DLL=${DLL:?}
SCRIPTS=${SCRIPTS:?}
TABLE_SCRIPTS=${TABLE_SCRIPTS:-$SCRIPTS}
PROJECT_NAME=${PROJECT_NAME:-ls6-m1}
WORK=${WORK:-$PWD/build/ls6-m2/$TAG}
MAIN_TABLES=("Function Data" "Thunk Functions")
INDEX_TABLE="Thunk Functions"

fatal() { echo "LS6-M2-TOOLS: FAIL $*" >&2; exit 1; }

# ---------------------------------------------------------------- 0) preflight (env-gap)
missing=()
for item in HEADLESS DBDUMP DLL SCRIPTS SOURCE_PROJECT; do
	eval "value=\${$item:-}"
	[ -n "$value" ] || missing+=("$item（未设置）")
done
[ -x "$HEADLESS" ] || missing+=("$HEADLESS（不可执行）")
[ -x "$DBDUMP" ] || missing+=("$DBDUMP（不可执行；cargo build --release --bin dbdump）")
[ -f "$DLL" ] || missing+=("$DLL（共享库不存在）")
[ -f "$SCRIPTS/FunctionWritePayload.java" ] || missing+=("$SCRIPTS/FunctionWritePayload.java（写腿探针）")
for script in TableDigest.java TableRawDigest.java; do
	[ -f "$TABLE_SCRIPTS/$script" ] || missing+=("$TABLE_SCRIPTS/$script（Ghidra/Framework/DB/ghidra_scripts）")
done
if [ "${#missing[@]}" -ne 0 ]; then
	echo "LS6-M2-TOOLS: BLOCKED env-gap" >&2
	for item in "${missing[@]}"; do echo "  missing: $item" >&2; done
	exit 3
fi

[ -d "$SOURCE_PROJECT" ] || fatal "source project missing: $SOURCE_PROJECT"
DLL_SHA=$(sha256sum "$DLL" | cut -d' ' -f1)

script_path() {
	if [ "$SCRIPTS" = "$TABLE_SCRIPTS" ]; then
		printf '%s' "$SCRIPTS"
	else
		printf '%s;%s' "$SCRIPTS" "$TABLE_SCRIPTS"
	fi
}

set_leg() {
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

# DIGEST lines only. Order matters: strip the headless prefix first, then the
# trailing whitespace, then the "(Script)" suffix. Never anchored at line start:
# a headless log prefixes every script line.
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

count_of() { # $1=digest text  $2=table prefix
	printf '%s\n' "$1" | grep -E "^DIGEST ${2}( |#)" | head -1 | sed -E 's/.*count=([0-9]+).*/\1/'
}

token_of() { # $1=manifest  $2=prefixed line regex  $3=key
	local line
	line=$(grep -E "$2" "$1" | tail -1)
	printf '%s\n' "$line" | tr ' ' '\n' | sed -nE "s/^$3=(.*)$/\1/p" | tail -1
}

run_leg() { # $1=leg $2=native(true|false) $3=dir
	local leg=$1 native=$2 dir=$3
	mkdir -p "$dir"
	rm -rf "$WORK/$leg"
	mkdir -p "$WORK/$leg"
	cp -a "$SOURCE_PROJECT/." "$WORK/$leg/"
	local proj="$WORK/$leg"
	set_leg "$native"

	# 1) writable pass: payload + counters, then headless saves on exit
	headless "$proj" "$dir/$leg-payload.log" false -postScript FunctionWritePayload.java "$dir" \
		|| fatal "$leg leg: payload pass failed (see $dir/$leg-payload.log)"
	local manifest
	manifest=$(find "$dir" -maxdepth 1 -name '*.write-manifest.txt' | head -1)
	[ -n "$manifest" ] || fatal "$leg leg: no write manifest"
	grep -q '^RESULT: PASS' "$manifest" \
		|| fatal "$leg leg: payload did not report RESULT: PASS"
	cp "$manifest" "$dir/write-manifest.txt"
	grep -E '^PAYLOAD' "$manifest" >"$dir/payload-only.txt"

	local db
	db=$(db_of "$proj")
	[ -n "$db" ] || fatal "$leg leg: no .gbf after the payload pass"
	local db_sha bytes identity
	db_sha=$(sha256sum "$db" | cut -d' ' -f1)
	identity=$("$DBDUMP" "$db" --identity 2>/dev/null | tr -d '\r' | tail -1)
	[[ "$identity" =~ ^IDENTITY[[:space:]]+basename=[^[:space:]]+[[:space:]]+bytes=([0-9]+)[[:space:]]+fnv=[0-9a-f]{16}$ ]] \
		|| fatal "$leg leg: dbdump --identity did not report a fingerprint: '$identity'"
	bytes=${BASH_REMATCH[1]}

	# 2) read-only pass: main tables, then the #0 index
	headless "$proj" "$dir/$leg-digest.log" true -postScript TableDigest.java "${MAIN_TABLES[@]}" \
		|| fatal "$leg leg: main digest failed (see $dir/$leg-digest.log)"
	local main_all main_kept
	main_all=$(digest_lines "$dir/$leg-digest.log")
	[ -n "$main_all" ] || fatal "$leg leg: TableDigest produced no DIGEST line"
	printf '%s\n' "$main_all" | grep -q '^DIGEST Function Data ' \
		|| fatal "$leg leg: Function Data digest missing (main criterion table)"
	printf '%s\n' "$main_all" | grep -q '^DIGEST Thunk Functions ' \
		|| fatal "$leg leg: Thunk Functions digest missing"
	if printf '%s\n' "$main_all" | grep -qE '^DIGEST (Function Data|Thunk Functions) .*missing=1'; then
		fatal "$leg leg: a main table is ABSENT after the payload (recorded ABSENT, never folded into 0)"
	fi
	main_kept=$(printf '%s\n' "$main_all" | grep -v 'count=0 ' | grep -v 'missing=1' || true)
	[ -n "$main_kept" ] || fatal "$leg leg: every main table digest is EMPTY/missing"
	printf '%s\n' "$main_kept" >"$dir/main-digests.txt"

	headless "$proj" "$dir/$leg-index.log" true -postScript TableRawDigest.java storedkeys "$INDEX_TABLE" \
		|| fatal "$leg leg: index digest failed (see $dir/$leg-index.log)"
	local idx_all idx_kept thunk_n idx_n
	idx_all=$(digest_lines "$dir/$leg-index.log")
	[ -n "$idx_all" ] || fatal "$leg leg: TableRawDigest produced no DIGEST line"
	if printf '%s\n' "$idx_all" | grep -qE '^DIGEST Thunk Functions#0 .*missing=1'; then
		fatal "$leg leg: Thunk Functions#0 is ABSENT (recorded ABSENT, never folded into 0)"
	fi
	idx_kept=$(printf '%s\n' "$idx_all" | grep -v 'missing=1' || true)
	[ -n "$idx_kept" ] || fatal "$leg leg: no Thunk Functions#0 digest"
	printf '%s\n' "$idx_kept" >"$dir/index-digests.txt"
	thunk_n=$(count_of "$main_kept" "Thunk Functions")
	idx_n=$(count_of "$idx_kept" "Thunk Functions#0")
	[ -n "$thunk_n" ] && [ -n "$idx_n" ] || fatal "$leg leg: could not read Thunk Functions / #0 counts"
	# criterion 3a: index rows == main rows
	[ "$idx_n" = "$thunk_n" ] \
		|| fatal "$leg leg: Thunk Functions#0 count=$idx_n != main count=$thunk_n"
	[ "$idx_n" -gt 0 ] 2>/dev/null \
		|| fatal "$leg leg: Thunk Functions#0 count=$idx_n, expected > 0 (positive index case)"

	# 3) counters (sampled inside the writable pass) and D3 criterion 2
	local switch_state rw rr nd jd wr dr fw ui verdict
	switch_state=$(token_of "$manifest" '^WIRING switch=' 'switch')
	rw=$(token_of "$manifest" '^WIRING counters ' 'rowWrites')
	rr=$(token_of "$manifest" '^WIRING counters ' 'rowReads')
	nd=$(token_of "$manifest" '^WIRING counters ' 'nativeDecodes')
	jd=$(token_of "$manifest" '^WIRING counters ' 'javaDecodes')
	wr=$(token_of "$manifest" '^WIRING counters ' 'writeRefused')
	dr=$(token_of "$manifest" '^WIRING counters ' 'deleteRefused')
	fw=$(token_of "$manifest" '^WIRING globals ' 'fallbackWarnings')
	ui=$(token_of "$manifest" '^WIRING globals ' 'unsupportedIterators')
	[ -n "$switch_state" ] && [ -n "$rw" ] && [ -n "$wr" ] && [ -n "$dr" ] && [ -n "$fw" ] \
		|| fatal "$leg leg: the manifest carries no WIRING counters line (switch=$switch_state)"

	if [ "$native" = true ]; then
		[ "$switch_state" = "true" ] || fatal "$leg leg: switch=$switch_state on the native leg"
		[ "$rw" -gt 0 ] 2>/dev/null || fatal "$leg leg: rowWrites=${rw}, expected > 0 (D3-2 precondition)"
		[ "$wr" = "0" ] || fatal "$leg leg: writeRefused=${wr}, expected 0 (D3-2)"
		[ "$dr" = "0" ] || fatal "$leg leg: deleteRefused=${dr}, expected 0 (D3-2)"
		[ "$fw" = "0" ] || fatal "$leg leg: fallbackWarnings=${fw}, expected 0 on the native leg (D3-2)"
		verdict="native: rowWrites=$rw writeRefused=0 deleteRefused=0 fallbackWarnings=0 PASS"
	else
		[ "$switch_state" = "false" ] || fatal "$leg leg: switch=$switch_state on the java leg"
		[ "$rw" = "0" ] && [ "$wr" = "0" ] && [ "$dr" = "0" ] \
			|| fatal "$leg leg: switch off but counters moved (rowWrites=$rw writeRefused=$wr deleteRefused=$dr)"
		verdict="java: N/A (switch off; counters structurally 0, DA230 1.1)"
	fi

	# 4) dbdump --verify: main oracle + index oracle
	local rc_main=0 rc_idx=0
	{
		echo "${identity/IDENTITY /# db } sha256=$db_sha produced=$(date -u +%Y-%m-%dT%H:%M:%SZ) by=run-ls6-function-writepair.sh tag=$TAG leg=$leg tables=Function_Data,Thunk_Functions"
		printf '%s\n' "$main_kept"
	} >"$dir/main-oracle.txt"
	"$DBDUMP" "$db" --verify "$dir/main-oracle.txt" >"$dir/main-verify.out" 2>"$dir/main-verify.err"
	rc_main=$?

	{
		echo "${identity/IDENTITY /# db } sha256=$db_sha produced=$(date -u +%Y-%m-%dT%H:%M:%SZ) by=run-ls6-function-writepair.sh tag=$TAG leg=$leg storedkeys=1 table=Thunk_Functions#0"
		printf '%s\n' "$idx_kept"
	} >"$dir/index-oracle.txt"
	"$DBDUMP" "$db" --verify "$dir/index-oracle.txt" >"$dir/index-verify.out" 2>"$dir/index-verify.err"
	rc_idx=$?

	{
		echo "tag: $TAG"
		echo "leg: $leg native=$native"
		echo "project: $proj"
		echo "database: $db"
		echo "db-sha256: $db_sha"
		echo "db-bytes: $bytes"
		echo "dll-sha256: $DLL_SHA"
		echo "tables: Function Data, Thunk Functions, Thunk Functions#0"
		echo "rows: function_data=$(count_of "$main_kept" "Function Data") thunk_main=$thunk_n thunk_index=$idx_n"
		echo "switch: $switch_state"
		echo "counters: rowWrites=$rw rowReads=$rr nativeDecodes=$nd javaDecodes=$jd writeRefused=$wr deleteRefused=$dr"
		echo "globals: fallbackWarnings=$fw unsupportedIterators=$ui"
		echo "verdict: $verdict"
		echo "verify-exit: main=$rc_main index=$rc_idx"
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

	echo "LS6-M2-TOOLS: leg=$leg tag=$TAG thunk_main=$thunk_n thunk_index=$idx_n verify=0,0 db_sha=$db_sha"
}

ROOT="$EVIDENCE/$TAG"
JAVA_DIR="$ROOT/java"
NATIVE_DIR="$ROOT/native"
mkdir -p "$JAVA_DIR" "$NATIVE_DIR"

run_leg java false "$JAVA_DIR"
run_leg native true "$NATIVE_DIR"

# ---- cross-leg comparison -------------------------------------------------
SAME_MAIN=0; SAME_INDEX=0; SAME_PAYLOAD=0
if cmp -s "$JAVA_DIR/main-digests.txt" "$NATIVE_DIR/main-digests.txt"; then
	echo "main-digest: MATCH" >"$ROOT/main-digest-diff.txt"
	SAME_MAIN=1
else
	diff -u "$JAVA_DIR/main-digests.txt" "$NATIVE_DIR/main-digests.txt" >"$ROOT/main-digest-diff.txt" || true
fi
if cmp -s "$JAVA_DIR/index-digests.txt" "$NATIVE_DIR/index-digests.txt"; then
	echo "index-digest: MATCH" >"$ROOT/index-digest-diff.txt"
	SAME_INDEX=1
else
	diff -u "$JAVA_DIR/index-digests.txt" "$NATIVE_DIR/index-digests.txt" >"$ROOT/index-digest-diff.txt" || true
fi
# PAYLOAD lines only: the WIRING lines differ by design (java is structurally 0).
if cmp -s "$JAVA_DIR/payload-only.txt" "$NATIVE_DIR/payload-only.txt"; then
	echo "payload: MATCH (PAYLOAD lines only; WIRING excluded)" >"$ROOT/payload-diff.txt"
	SAME_PAYLOAD=1
else
	diff -u "$JAVA_DIR/payload-only.txt" "$NATIVE_DIR/payload-only.txt" >"$ROOT/payload-diff.txt" || true
fi

verify_zeros=$(grep -h '^verify-exit: ' "$JAVA_DIR/verify.txt" "$NATIVE_DIR/verify.txt" \
	| grep -c 'main=0 index=0' || true)

{
	echo "# LS-6 M2 write leg (D1-D5)"
	echo
	echo "tag: $TAG"
	echo "program: $PROGRAM"
	echo "dll-sha256: $DLL_SHA"
	echo
	echo "| leg | switch | rowWrites | writeRefused | deleteRefused | fallbackWarnings | thunk main/index | verify exits |"
	echo "|---|---|---|---|---|---|---|---|"
	for leg in java native; do
		dir="$ROOT/$leg"
		printf '| %s | %s | %s | %s | %s | %s | %s/%s | %s |\n' \
			"$leg" \
			"$(sed -nE 's/^switch: //p' "$dir/verify.txt")" \
			"$(sed -nE 's/^counters: rowWrites=([0-9]+).*/\1/p' "$dir/verify.txt")" \
			"$(sed -nE 's/^counters: .*writeRefused=([0-9]+) .*/\1/p' "$dir/verify.txt")" \
			"$(sed -nE 's/^counters: .*deleteRefused=([0-9]+).*/\1/p' "$dir/verify.txt")" \
			"$(sed -nE 's/^globals: fallbackWarnings=([0-9]+).*/\1/p' "$dir/verify.txt")" \
			"$(sed -nE 's/^rows: .*thunk_main=([0-9]+) .*/\1/p' "$dir/verify.txt")" \
			"$(sed -nE 's/^rows: .*thunk_index=([0-9]+).*/\1/p' "$dir/verify.txt")" \
			"$(sed -nE 's/^verify-exit: main=([0-9]+) index=([0-9]+)/main=\1 index=\2/p' "$dir/verify.txt")"
	done
	echo
	echo "- D3-(1) main digests: $([ $SAME_MAIN = 1 ] && echo MATCH || echo DIFF)"
	echo "- D3-(1) #0 index digests: $([ $SAME_INDEX = 1 ] && echo MATCH || echo DIFF)"
	echo "- payload (PAYLOAD lines only): $([ $SAME_PAYLOAD = 1 ] && echo MATCH || echo DIFF)"
	echo "- D3-(2) native counters: $(sed -nE 's/^verdict: //p' "$NATIVE_DIR/verify.txt")"
	echo "- D3-(2) java counters: $(sed -nE 's/^verdict: //p' "$JAVA_DIR/verify.txt")"
	echo "- D3-(3) index == main and four dbdump --verify exit 0: legs with both verifies at 0 = $verify_zeros/2"
	echo
	echo "RESULT: $([ $SAME_MAIN = 1 ] && [ $SAME_INDEX = 1 ] && [ $SAME_PAYLOAD = 1 ] && [ "$verify_zeros" = 2 ] && echo PASS || echo FAIL)"
} >"$ROOT/report.md"

cat "$ROOT/report.md"

[ "$SAME_MAIN" = 1 ] || fatal "cross-leg main digests differ (see $ROOT/main-digest-diff.txt)"
[ "$SAME_INDEX" = 1 ] || fatal "cross-leg #0 digests differ (see $ROOT/index-digest-diff.txt)"
[ "$SAME_PAYLOAD" = 1 ] || fatal "payload manifests differ (see $ROOT/payload-diff.txt)"
[ "$verify_zeros" = 2 ] || fatal "dbdump --verify did not exit 0 on every oracle (see $ROOT/*/verify.txt)"
echo "LS6-M2-TOOLS: PASS tag=$TAG (both legs identical; native counters PASS; four verifies exit 0)"
