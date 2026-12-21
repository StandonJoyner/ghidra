#!/usr/bin/env bash
# Bash port of docs/programdb/tools/run-ls1-reopen-roots.ps1 (Linux CI shape).
# Import once with every native switch on, then reopen the saved program twice:
#   reopen-all-on   : every switch on
#   reopen-two-off  : nativeL2IndexRow + nativeRelocationRowCodec off
# A leg passes when the program opens (the probe reaches its MEMROW line), no block
# row is missing its sub-block rows (orphanBlocks=0), and blocks/subs equal the
# import-time counts.
set -uo pipefail

: "${DIST:?DIST=<unpacked distribution dir>}"
: "${DLL:?DLL=<path to ghidra_native.dll>}"
: "${CORPUS:?CORPUS=<path to corpus file>}"
EVIDENCE=${EVIDENCE:-$PWD/build/ls1-reopen/evidence}
PROJECT_DIR=${PROJECT_DIR:-$PWD/build/ls1-reopen/proj}
PROJECT_NAME=${PROJECT_NAME:-reopen}
PROGRAM_NAME=${PROGRAM_NAME:-$(basename "$CORPUS")}

HEADLESS="$DIST/support/analyzeHeadless"
SCRIPTS="$DIST/Ghidra/Framework/DB/ghidra_scripts"
mkdir -p "$EVIDENCE" "$PROJECT_DIR"

COMMON="-Xmx4g --enable-native-access=ALL-UNNAMED -Dghidra.db.nativeBufferMgr.dll=$DLL -Dghidra.db.nativeManaged.dll=$DLL -Dghidra.db.nativeTable.dll=$DLL -Dghidra.native.kernel.dll=$DLL -Dghidra.db.nativeBufferMgr.enabled=true -Dghidra.db.nativeManaged.enabled=true -Dghidra.db.nativeTable.enabled=true"
ALL_ON="$COMMON -Dghidra.db.nativeL2IndexRow.enabled=true -Dghidra.db.nativeRelocationRowCodec.enabled=true"
TWO_OFF="$COMMON -Dghidra.db.nativeL2IndexRow.enabled=false -Dghidra.db.nativeRelocationRowCodec.enabled=false"

declare -A LEG_EXIT LEG_LINE

run_leg() { # $1=name $2=options $3...=headless args
	local name=$1 options=$2
	shift 2
	local log="$EVIDENCE/$name.txt"
	echo "== $name"
	GHIDRA_JAVA_OPTIONS="$options" GHIDRA_HEADLESS_JAVA_OPTIONS="$options" \
		GHIDRA_HEADLESS_MAXMEM=4G \
		"$HEADLESS" "$@" >"$log" 2>&1
	LEG_EXIT[$name]=$?
	local line
	# the probe's println reaches the log behind Ghidra's "INFO  MemRowCounts.java> " prefix
	line=$(grep -m1 -oE 'MEMROW blocks=[0-9]+ subs=[0-9]+[^)]*' "$log")
	if [ -n "$line" ]; then
		LEG_LINE[$name]=$line
		echo "   $line"
	else
		echo "   no MEMROW line (exit ${LEG_EXIT[$name]}); see $log"
	fi
}

rm -rf "$PROJECT_DIR/$PROJECT_NAME.rep" "$PROJECT_DIR/$PROJECT_NAME.gpr"

POST=(-scriptPath "$SCRIPTS" -postScript MemRowCounts.java)

run_leg import "$ALL_ON" "$PROJECT_DIR" "$PROJECT_NAME" -import "$CORPUS" -noanalysis "${POST[@]}"
run_leg reopen-all-on "$ALL_ON" "$PROJECT_DIR" "$PROJECT_NAME" -process "$PROGRAM_NAME" -noanalysis -readOnly "${POST[@]}"
run_leg reopen-two-off "$TWO_OFF" "$PROJECT_DIR" "$PROJECT_NAME" -process "$PROGRAM_NAME" -noanalysis -readOnly "${POST[@]}"

count() { # $1=line $2=field
	sed -n "s/.*[ ]$2=\([0-9]*\).*/\1/p" <<<"$1"
}

SUMMARY="$EVIDENCE/summary.txt"
: >"$SUMMARY"
{
	echo "corpus=$CORPUS"
	echo "program=$PROGRAM_NAME"
	for name in import reopen-all-on reopen-two-off; do
		echo "$name: exit=${LEG_EXIT[$name]:-none} :: ${LEG_LINE[$name]:-no MEMROW}"
	done
} >>"$SUMMARY"

failures=""
imp=${LEG_LINE[import]:-}
imp_blocks=$(count "$imp" blocks)
imp_subs=$(count "$imp" subs)
for name in reopen-all-on reopen-two-off; do
	line=${LEG_LINE[$name]:-}
	[ "${LEG_EXIT[$name]:-1}" -eq 0 ] || failures="$failures$name exit=${LEG_EXIT[$name]:-none}; "
	[ -n "$line" ] || { failures="$failures$name no-MEMROW; "; continue; }
	orphan=$(count "$line" orphanBlocks)
	blocks=$(count "$line" blocks)
	subs=$(count "$line" subs)
	[ "$orphan" = 0 ] || failures="$failures$name orphanBlocks=$orphan; "
	[ "$blocks" = "$imp_blocks" ] || failures="$failures$name blocks $blocks != import $imp_blocks; "
	[ "$subs" = "$imp_subs" ] || failures="$failures$name subs $subs != import $imp_subs; "
done

if [ -n "$failures" ]; then
	echo "RESULT FAIL: ${failures%; }" | tee -a "$SUMMARY"
	exit 1
fi
echo "RESULT PASS: both reopens opened, orphanBlocks=0, counts matched the import" | tee -a "$SUMMARY"
