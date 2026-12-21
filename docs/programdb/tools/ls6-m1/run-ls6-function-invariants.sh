#!/usr/bin/env bash
# LS-6 M1 additional invariants (design section 4.2, last paragraph):
#
#   "fallbackWarnings=0; Thunk Functions#0 and Function Tag Map#0 index rows ==
#    main rows; Function Data / Thunk Functions keys do NOT contain record numbers
#    newly allocated by the kernel (K1, section 1.2)."
#
# Measured per corpus, per leg (java / native), and in two phases:
#   before -> the imported project as it is (tag tables absent, thunk table empty)
#   after  -> an independent copy with the construction load applied
#
# Per phase/leg: FunctionInvariantProbe (fallbackWarnings + K1 raw-key check),
# TableDigest on the four main tables, TableRawDigest storedkeys on the two index
# siblings. The runner only collects and tabulates; a violated invariant is
# reported with its actual value and makes the run exit 1.
#
# Usage: TAG=<npp|node> SOURCE_PROJECT=... PROGRAM=... EVIDENCE=... DBDUMP=... \
#        HEADLESS=... DLL=... SCRIPTS=... ./run-ls6-function-invariants.sh
# Exit: 0 = all three invariants hold; 1 = violated (values in report.md); 3 = ENV-GAP.

set -u

TAG=${TAG:?}
SOURCE_PROJECT=${SOURCE_PROJECT:?}
PROGRAM=${PROGRAM:?}
EVIDENCE=${EVIDENCE:?}
HEADLESS=${HEADLESS:?}
DBDUMP=${DBDUMP:?}
DLL=${DLL:?}
SCRIPTS=${SCRIPTS:?}
PROJECT_NAME=${PROJECT_NAME:-ls6-m1}
WORK=${WORK:-$PWD/build/ls6-m1-invariants/$TAG}
MAIN_TABLES=("Function Data" "Thunk Functions" "Function Tags" "Function Tag Map")
INDEX_TABLES=("Thunk Functions" "Function Tag Map")

fatal() { echo "LS6-M1-INV: FAIL $*" >&2; exit 1; }

missing=()
for item in HEADLESS DBDUMP DLL SCRIPTS SOURCE_PROJECT; do
	eval "value=\${$item:-}"
	[ -n "$value" ] || missing+=("$item（未设置）")
done
[ -x "$HEADLESS" ] || missing+=("$HEADLESS（不可执行）")
[ -x "$DBDUMP" ] || missing+=("$DBDUMP（不可执行）")
[ -f "$DLL" ] || missing+=("$DLL（共享库不存在）")
for script in FunctionInvariantProbe.java FunctionPayload.java TableDigest.java TableRawDigest.java; do
	[ -f "$SCRIPTS/$script" ] || missing+=("$SCRIPTS/$script")
done
if [ "${#missing[@]}" -ne 0 ]; then
	echo "LS6-M1-INV: BLOCKED env-gap" >&2
	for item in "${missing[@]}"; do echo "  missing: $item" >&2; done
	exit 3
fi
[ -d "$SOURCE_PROJECT" ] || fatal "source project missing: $SOURCE_PROJECT"
DLL_SHA=$(sha256sum "$DLL" | cut -d' ' -f1)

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
		-scriptPath "$SCRIPTS" "$@" >"$log" 2>&1
	local rc=$?
	if [ "$rc" -ne 0 ] || grep -qE 'REPORT SCRIPT ERROR|Open failed' "$log"; then
		return 1
	fi
	return 0
}

digest_lines() { # never anchored: headless prefixes every script line
	grep -E 'DIGEST ' "$1" \
		| sed -E 's/.*(DIGEST )/\1/' \
		| sed -E 's/[[:space:]]+$//' \
		| sed -E 's/[[:space:]]+\([A-Za-z]+\)$//'
}

count_of() { # $1=digest text $2=table (main) ; empty when absent/missing
	printf '%s\n' "$1" | grep -E "^DIGEST ${2} count=" | head -1 | sed -E 's/.*count=([0-9]+).*/\1/'
}

index_count_of() { # $1=digest text $2=table -> count of <table>#0, ABSENT when absent
	local line
	line=$(printf '%s\n' "$1" | grep -E "^DIGEST ${2}#[0-9]+ count=" | head -1)
	if [ -n "$line" ]; then
		printf '%s\n' "$line" | sed -E 's/.*count=([0-9]+).*/\1/'
	elif printf '%s\n' "$1" | grep -qE "^ABSENT ${2}\$"; then
		printf 'ABSENT'
	else
		printf 'ABSENT'
	fi
}

measure() { # $1=phase $2=leg $3=native $4=project
	local phase=$1 leg=$2 native=$3 proj=$4
	local dir="$ROOT/$phase/$leg"
	mkdir -p "$dir"
	set_leg "$native"

	headless "$proj" "$dir/$leg-probe.log" true -postScript FunctionInvariantProbe.java \
		|| fatal "$phase/$leg: invariant probe failed (see $dir/$leg-probe.log)"
	local counters k1_fd k1_th load
	counters=$(grep -E 'COUNTERS ' "$dir/$leg-probe.log" | sed -E 's/.*(COUNTERS )/\1/' | tail -1)
	[ -n "$counters" ] || fatal "$phase/$leg: probe printed no COUNTERS line"
	k1_fd=$(grep -E '^K1 table=Function_Data ' <(sed -E 's/.*> //' "$dir/$leg-probe.log") | tail -1)
	k1_th=$(grep -E '^K1 table=Thunk_Functions ' <(sed -E 's/.*> //' "$dir/$leg-probe.log") | tail -1)
	load=$(grep -E 'RESULT: ' <(sed -E 's/.*> //' "$dir/$leg-probe.log") | tail -1)
	[ -n "$k1_fd" ] || fatal "$phase/$leg: probe printed no K1 line for Function Data"
	grep -q 'RESULT: PASS' <<<"$load" || true

	headless "$proj" "$dir/$leg-main.log" true -postScript TableDigest.java "${MAIN_TABLES[@]}" \
		|| fatal "$phase/$leg: main digest failed (see $dir/$leg-main.log)"
	local main_all idx_all=""
	main_all=$(digest_lines "$dir/$leg-main.log")
	[ -n "$main_all" ] || fatal "$phase/$leg: TableDigest produced no DIGEST line"

	local table
	for table in "${INDEX_TABLES[@]}"; do
		local log="$dir/$leg-index-$(echo "$table" | tr ' ' '-').log"
		headless "$proj" "$log" true -postScript TableRawDigest.java storedkeys "$table" \
			|| fatal "$phase/$leg: index digest failed for $table (see $log)"
		local one
		one=$(digest_lines "$log")
		local absent
		# 'INFO  TableRawDigest.java> ABSENT Function Tag Map (GhidraScript)' -> strip both
		# the headless prefix and the trailing script marker before matching
		absent=$(sed -E 's/.*> //' "$log" | sed -E 's/[[:space:]]+$//' \
			| sed -E 's/[[:space:]]+\([A-Za-z]+\)$//' | grep -cE "^ABSENT ${table}\$" || true)
		[ -n "$one" ] || [ "$absent" -gt 0 ] \
			|| fatal "$phase/$leg: neither DIGEST nor ABSENT for $table"
		idx_all="$idx_all$one"$'\n'
		if [ "$absent" -gt 0 ] && [ -z "$one" ]; then
			idx_all="$idx_all"$'ABSENT '"$table"$'\n'
		fi
	done

	local fw fd th tags map mapidx thidx k1_th_hits k1_fd_hits
	fw=$(sed -E 's/.*fallbackWarnings=([0-9]+).*/\1/' <<<"$counters")
	fd=$(count_of "$main_all" "Function Data")
	th=$(count_of "$main_all" "Thunk Functions")
	tags=$(count_of "$main_all" "Function Tags")
	map=$(count_of "$main_all" "Function Tag Map")
	thidx=$(index_count_of "$idx_all" "Thunk Functions")
	mapidx=$(index_count_of "$idx_all" "Function Tag Map")
	k1_fd_hits=$(sed -E 's/.* hits=([0-9]+).*/\1/' <<<"$k1_fd")
	k1_th_hits=$(sed -E 's/.* hits=([0-9]+).*/\1/' <<<"$k1_th")

	{
		echo "phase: $phase"
		echo "leg: $leg native=$native"
		echo "project: $proj"
		echo "dll-sha256: $DLL_SHA"
		echo "counters: $counters"
		echo "k1: $k1_fd"
		echo "k1: $k1_th"
		echo "rows: Function Data=${fd:-ABSENT} Thunk Functions=${th:-ABSENT} Thunk Functions#0=$thidx Function Tags=${tags:-ABSENT} Function Tag Map=${map:-ABSENT} Function Tag Map#0=$mapidx"
		echo "load: $load"
	} >"$dir/invariants.txt"

	printf '%s|%s|%s|%s|%s|%s|%s|%s|%s|%s\n' "$phase" "$leg" "${fw:-none}" "${fd:-ABSENT}" \
		"${th:-ABSENT}" "$thidx" "${map:-ABSENT}" "$mapidx" "$((k1_fd_hits + k1_th_hits))" "$load" \
		>>"$ROOT/rows.txt"
	echo "LS6-M1-INV: $phase/$leg fallbackWarnings=${fw:-none} thunk=${th:-ABSENT}/$thidx tagmap=${map:-ABSENT}/$mapidx k1hits=$((k1_fd_hits + k1_th_hits))"
}

ROOT="$EVIDENCE/$TAG"
mkdir -p "$ROOT"
: >"$ROOT/rows.txt"

# before: the import as it is
measure before java false "$SOURCE_PROJECT"
measure before native true "$SOURCE_PROJECT"

# after: independent copy with the construction load
rm -rf "$WORK"; mkdir -p "$WORK"
cp -a "$SOURCE_PROJECT/." "$WORK/"
set_leg true
headless "$WORK" "$ROOT/after-payload.log" false -postScript FunctionPayload.java "$ROOT" \
	|| fatal "after: payload pass failed (see $ROOT/after-payload.log)"
measure after java false "$WORK"
measure after native true "$WORK"

# ---------------------------------------------------------------- verdict
violations=0
bad=""
while IFS='|' read -r phase leg fw fd th thidx map mapidx k1 load; do
	[ "$fw" = "none" ] && { violations=$((violations + 1)); bad="$bad fallbackWarnings($phase/$leg)=none"; }
	[ "$fw" = "none" ] || [ "$fw" = "0" ] || { violations=$((violations + 1)); bad="$bad fallbackWarnings($phase/$leg)=$fw"; }
	if [ "$th" = "ABSENT" ] || [ "$thidx" = "ABSENT" ]; then
		[ "$th" = "$thidx" ] || { violations=$((violations + 1)); bad="$bad thunk-rows($phase/$leg)=$th/$thidx"; }
	else
		[ "$th" = "$thidx" ] || { violations=$((violations + 1)); bad="$bad thunk-rows($phase/$leg)=$th/$thidx"; }
	fi
	if [ "$map" = "ABSENT" ] || [ "$mapidx" = "ABSENT" ]; then
		[ "$map" = "$mapidx" ] || { violations=$((violations + 1)); bad="$bad tagmap-rows($phase/$leg)=$map/$mapidx"; }
	else
		[ "$map" = "$mapidx" ] || { violations=$((violations + 1)); bad="$bad tagmap-rows($phase/$leg)=$map/$mapidx"; }
	fi
	[ "$k1" = "0" ] || { violations=$((violations + 1)); bad="$bad k1Hits($phase/$leg)=$k1"; }
done <"$ROOT/rows.txt"

{
	echo "# LS-6 M1 additional invariants (design section 4.2)"
	echo
	echo "tag: $TAG"
	echo "program: $PROGRAM"
	echo "dll-sha256: $DLL_SHA"
	echo
	echo "| phase | leg | fallbackWarnings | Function Data | Thunk Functions | Thunk Functions#0 | Function Tag Map | Function Tag Map#0 | K1 hits |"
	echo "|---|---|---|---|---|---|---|---|---|"
	while IFS='|' read -r phase leg fw fd th thidx map mapidx k1 load; do
		printf '| %s | %s | %s | %s | %s | %s | %s | %s | %s |\n' \
			"$phase" "$leg" "$fw" "$fd" "$th" "$thidx" "$map" "$mapidx" "$k1"
	done <"$ROOT/rows.txt"
	echo
	echo "- fallbackWarnings: read from NativeIndexFieldIterator (global DB counter, not domain-attributed); 0 in every phase/leg is the criterion."
	echo "- index rows == main rows: Thunk Functions#0 vs Thunk Functions, Function Tag Map#0 vs Function Tag Map."
	echo "- K1: raw record keys of Function Data / Thunk Functions, each key must resolve to a function whose symbol id equals the key and to a symbol of that id; hits = withoutFunction + withoutSymbol + symbolMismatch."
	echo
	echo "RESULT: $([ "$violations" -eq 0 ] && echo PASS || echo "FAIL ($violations)")"
	[ -n "$bad" ] && echo "violations:$bad"
} >"$ROOT/report.md"

cat "$ROOT/report.md"
[ "$violations" -eq 0 ] || fatal "invariant violation(s):$bad"
echo "LS6-M1-INV: PASS tag=$TAG"
