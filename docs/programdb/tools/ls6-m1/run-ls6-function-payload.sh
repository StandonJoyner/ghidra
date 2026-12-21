#!/usr/bin/env bash
# LS-6 M1 construction load (design section 2.2 / criterion 5), two legs.
#
# Both corpora carry `Function Tags` / `Function Tag Map` as ABSENT and
# `Thunk Functions` with zero rows; absent/empty proves "not present", never row
# equivalence. This runner builds a marked payload and then reads it back with
# both legs:
#
#   per leg:
#     1. copy the source project (the import itself is never written),
#     2. writable pass: FunctionPayload.java creates two marked function tags,
#        their mappings, and one thunk relation through the public API
#        (Function.setThunkedFunction -> ThunkFunctions row + #0 index row),
#        then the program saves,
#     3. read-only pass: FunctionReadTrace.java (six entries still PASS),
#        TableDigest.java for the two tag tables,
#        TableRawDigest.java storedkeys for `Function Tag Map` and
#        `Thunk Functions` (the two #0 index siblings),
#     4. dbdump --verify against each oracle.
#
# Criteria (all must hold, exit 1 otherwise):
#   * the constructed rows exist on BOTH legs: `Function Tags` count=2,
#     `Function Tag Map` and `Function Tag Map#0` count>0 and equal,
#     `Thunk Functions#0` count=1 (the positive index case),
#   * every digest line is byte-identical between the two legs, and so is the
#     payload manifest,
#   * every `dbdump --verify` exits 0 on both legs,
#   * the six read entries still report RESULT: PASS on both legs and the two
#     read traces are byte-identical apart from LEG / TRACE-FNV.
#
# Usage: TAG=<npp|node> SOURCE_PROJECT=... PROGRAM=... EVIDENCE=... DBDUMP=... \
#        HEADLESS=... DLL=... SCRIPTS=... ./run-ls6-function-payload.sh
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
PROJECT_NAME=${PROJECT_NAME:-ls6-m1}
WORK=${WORK:-$PWD/build/ls6-m1-payload/$TAG}
TAG_TABLES=("Function Tags" "Function Tag Map")
INDEX_TABLES=("Function Tag Map" "Thunk Functions")

fatal() { echo "LS6-M1-PAYLOAD: FAIL $*" >&2; exit 1; }

missing=()
for item in HEADLESS DBDUMP DLL SCRIPTS SOURCE_PROJECT; do
	eval "value=\${$item:-}"
	[ -n "$value" ] || missing+=("$item（未设置）")
done
[ -x "$HEADLESS" ] || missing+=("$HEADLESS（不可执行）")
[ -x "$DBDUMP" ] || missing+=("$DBDUMP（不可执行）")
[ -f "$DLL" ] || missing+=("$DLL（共享库不存在）")
for script in FunctionPayload.java FunctionReadTrace.java TableDigest.java TableRawDigest.java; do
	[ -f "$SCRIPTS/$script" ] || missing+=("$SCRIPTS/$script")
done
if [ "${#missing[@]}" -ne 0 ]; then
	echo "LS6-M1-PAYLOAD: BLOCKED env-gap" >&2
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

# DIGEST lines only, headless prefix and trailing "(Script)" stripped. Never
# anchored at the line start: a headless log prefixes every script line.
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

run_leg() { # $1=leg $2=native(true|false) $3=dir
	local leg=$1 native=$2 dir=$3
	mkdir -p "$dir"
	rm -rf "$WORK/$leg"
	mkdir -p "$WORK/$leg"
	cp -a "$SOURCE_PROJECT/." "$WORK/$leg/"
	local proj="$WORK/$leg"
	set_leg "$native"

	# 1) writable pass: construct, then the program saves (headless saves on exit)
	headless "$proj" "$dir/$leg-payload.log" false -postScript FunctionPayload.java "$dir" \
		|| fatal "$leg leg: payload pass failed (see $dir/$leg-payload.log)"
	local manifest
	manifest=$(find "$dir" -maxdepth 1 -name '*.payload-manifest.txt' | head -1)
	[ -n "$manifest" ] || fatal "$leg leg: no payload manifest"
	grep -q '^RESULT: PASS' "$manifest" \
		|| fatal "$leg leg: payload did not report RESULT: PASS"
	cp "$manifest" "$dir/payload-manifest.txt"

	local db
	db=$(db_of "$proj")
	[ -n "$db" ] || fatal "$leg leg: no .gbf after the payload pass"
	local db_sha
	db_sha=$(sha256sum "$db" | cut -d' ' -f1)

	# 2) read-only pass: six entries, then the constructed tables
	headless "$proj" "$dir/$leg-trace.log" true -postScript FunctionReadTrace.java "$dir" \
		|| fatal "$leg leg: trace pass failed (see $dir/$leg-trace.log)"
	local trace
	trace=$(find "$dir" -maxdepth 1 -name '*.function-trace.txt' | head -1)
	[ -n "$trace" ] || fatal "$leg leg: no read-trace file"
	grep -q 'RESULT: PASS' "$trace" \
		|| fatal "$leg leg: FunctionReadTrace did not report RESULT: PASS"
	cp "$trace" "$dir/read-trace.txt"

	headless "$proj" "$dir/$leg-tag-digest.log" true -postScript TableDigest.java "${TAG_TABLES[@]}" \
		|| fatal "$leg leg: tag digest failed (see $dir/$leg-tag-digest.log)"
	local tag_all
	tag_all=$(digest_lines "$dir/$leg-tag-digest.log")
	[ -n "$tag_all" ] || fatal "$leg leg: TableDigest produced no DIGEST line for the tag tables"
	local tags_n map_n
	tags_n=$(count_of "$tag_all" "Function Tags")
	map_n=$(count_of "$tag_all" "Function Tag Map")
	[ "${tags_n:-0}" = "2" ] || fatal "$leg leg: Function Tags count=${tags_n:-none}, expected 2 (constructed)"
	[ "${map_n:-0}" -gt 0 ] 2>/dev/null || fatal "$leg leg: Function Tag Map count=${map_n:-none}, expected > 0"

	local idx_all=""
	local table
	for table in "${INDEX_TABLES[@]}"; do
		local log="$dir/$leg-index-$(echo "$table" | tr ' ' '-').log"
		headless "$proj" "$log" true -postScript TableRawDigest.java storedkeys "$table" \
			|| fatal "$leg leg: index digest failed for $table (see $log)"
		local one
		one=$(digest_lines "$log")
		[ -n "$one" ] || fatal "$leg leg: TableRawDigest produced no DIGEST line for $table"
		idx_all="$idx_all$one"$'\n'
	done
	local mapidx_n thunk_n
	mapidx_n=$(count_of "$idx_all" "Function Tag Map#0")
	thunk_n=$(count_of "$idx_all" "Thunk Functions#0")
	[ "${mapidx_n:-0}" -gt 0 ] 2>/dev/null || fatal "$leg leg: Function Tag Map#0 count=${mapidx_n:-none}, expected > 0"
	[ "${mapidx_n:-0}" = "${map_n:-x}" ] || fatal "$leg leg: Function Tag Map#0 count=$mapidx_n != main count=$map_n"
	[ "${thunk_n:-0}" = "1" ] || fatal "$leg leg: Thunk Functions#0 count=${thunk_n:-none}, expected 1 (thunk positive case)"

	# 3) dbdump --verify against each oracle
	local identity bytes
	identity=$("$DBDUMP" "$db" --identity 2>/dev/null | tr -d '\r' | tail -1)
	[[ "$identity" =~ ^IDENTITY[[:space:]]+basename=[^[:space:]]+[[:space:]]+bytes=([0-9]+)[[:space:]]+fnv=[0-9a-f]{16}$ ]] \
		|| fatal "$leg leg: dbdump --identity did not report a fingerprint: '$identity'"
	bytes=${BASH_REMATCH[1]}

	local rc_tag=0 rc_map=0 rc_thunk=0
	{
		echo "${identity/IDENTITY /# db } sha256=$db_sha produced=$(date -u +%Y-%m-%dT%H:%M:%SZ) by=run-ls6-function-payload.sh tag=$TAG leg=$leg tables=Function_Tags,Function_Tag_Map"
		printf '%s\n' "$tag_all"
	} >"$dir/tag-oracle.txt"
	"$DBDUMP" "$db" --verify "$dir/tag-oracle.txt" >"$dir/tag-verify.out" 2>"$dir/tag-verify.err"
	rc_tag=$?

	printf '%s\n' "$idx_all" | grep -E '^DIGEST Function Tag Map#0 ' >"$dir/tagmap-oracle-body.txt"
	printf '%s\n' "$idx_all" | grep -E '^DIGEST Thunk Functions#0 ' >"$dir/thunk-oracle-body.txt"
	{
		echo "${identity/IDENTITY /# db } sha256=$db_sha produced=$(date -u +%Y-%m-%dT%H:%M:%SZ) by=run-ls6-function-payload.sh tag=$TAG leg=$leg storedkeys=1 table=Function_Tag_Map#0"
		cat "$dir/tagmap-oracle-body.txt"
	} >"$dir/tagmap-oracle.txt"
	{
		echo "${identity/IDENTITY /# db } sha256=$db_sha produced=$(date -u +%Y-%m-%dT%H:%M:%SZ) by=run-ls6-function-payload.sh tag=$TAG leg=$leg storedkeys=1 table=Thunk_Functions#0"
		cat "$dir/thunk-oracle-body.txt"
	} >"$dir/thunk-oracle.txt"
	"$DBDUMP" "$db" --verify "$dir/tagmap-oracle.txt" >"$dir/tagmap-verify.out" 2>"$dir/tagmap-verify.err"
	rc_map=$?
	"$DBDUMP" "$db" --verify "$dir/thunk-oracle.txt" >"$dir/thunk-verify.out" 2>"$dir/thunk-verify.err"
	rc_thunk=$?

	{
		echo "tag: $TAG"
		echo "leg: $leg native=$native"
		echo "project: $proj"
		echo "database: $db"
		echo "db-sha256: $db_sha"
		echo "db-bytes: $bytes"
		echo "dll-sha256: $DLL_SHA"
		echo "constructed: Function Tags=$tags_n Function Tag Map=$map_n Function Tag Map#0=$mapidx_n Thunk Functions#0=$thunk_n"
		echo "verify-exit: tags=$rc_tag tagmap-index=$rc_map thunk-index=$rc_thunk"
		echo
		echo "-- tags stdout --"
		cat "$dir/tag-verify.out"
		echo "-- tags stderr --"
		cat "$dir/tag-verify.err"
		echo "-- tag map#0 stdout --"
		cat "$dir/tagmap-verify.out"
		echo "-- tag map#0 stderr --"
		cat "$dir/tagmap-verify.err"
		echo "-- thunk#0 stdout --"
		cat "$dir/thunk-verify.out"
		echo "-- thunk#0 stderr --"
		cat "$dir/thunk-verify.err"
	} >"$dir/verify.txt"

	[ "$rc_tag" -eq 0 ] || fatal "$leg leg: tag table verify failed exit=$rc_tag (see $dir/verify.txt)"
	[ "$rc_map" -eq 0 ] || fatal "$leg leg: Function Tag Map#0 verify failed exit=$rc_map (see $dir/verify.txt)"
	[ "$rc_thunk" -eq 0 ] || fatal "$leg leg: Thunk Functions#0 verify failed exit=$rc_thunk (see $dir/verify.txt)"

	printf '%s\n' "$tag_all" >"$dir/tag-digests.txt"
	printf '%s\n' "$idx_all" | grep -v '^$' >"$dir/index-digests.txt"
	echo "LS6-M1-PAYLOAD: leg=$leg tag=$TAG tags=$tags_n map=$map_n map_index=$mapidx_n thunk_index=$thunk_n verify=0,0,0 db_sha=$db_sha"
}

ROOT="$EVIDENCE/$TAG"
JAVA_DIR="$ROOT/java"
NATIVE_DIR="$ROOT/native"
mkdir -p "$JAVA_DIR" "$NATIVE_DIR"

run_leg java false "$JAVA_DIR"
run_leg native true "$NATIVE_DIR"

# ---- cross-leg comparison -------------------------------------------------
SAME_TAGS=0; SAME_INDEX=0; SAME_PAYLOAD=0; SAME_TRACE=0
if cmp -s "$JAVA_DIR/tag-digests.txt" "$NATIVE_DIR/tag-digests.txt"; then
	echo "tag-digest: MATCH" >"$ROOT/tag-digest-diff.txt"
	SAME_TAGS=1
else
	diff -u "$JAVA_DIR/tag-digests.txt" "$NATIVE_DIR/tag-digests.txt" >"$ROOT/tag-digest-diff.txt" || true
fi
if cmp -s "$JAVA_DIR/index-digests.txt" "$NATIVE_DIR/index-digests.txt"; then
	echo "index-digest: MATCH" >"$ROOT/index-digest-diff.txt"
	SAME_INDEX=1
else
	diff -u "$JAVA_DIR/index-digests.txt" "$NATIVE_DIR/index-digests.txt" >"$ROOT/index-digest-diff.txt" || true
fi
if cmp -s "$JAVA_DIR/payload-manifest.txt" "$NATIVE_DIR/payload-manifest.txt"; then
	echo "payload-manifest: MATCH" >"$ROOT/payload-diff.txt"
	SAME_PAYLOAD=1
else
	diff -u "$JAVA_DIR/payload-manifest.txt" "$NATIVE_DIR/payload-manifest.txt" >"$ROOT/payload-diff.txt" || true
fi

# line 1 (LEG requested ...) is the only allowed data delta; TRACE-FNV is a derived
# self-check. Both are excluded, exactly as in run-ls6-function-pair.sh.
tail -n +2 "$JAVA_DIR/read-trace.txt" | grep -v '^TRACE-FNV ' >"$ROOT/java-trace-cmp.txt"
tail -n +2 "$NATIVE_DIR/read-trace.txt" | grep -v '^TRACE-FNV ' >"$ROOT/native-trace-cmp.txt"
if cmp -s "$ROOT/java-trace-cmp.txt" "$ROOT/native-trace-cmp.txt"; then
	echo "read-trace: MATCH (six entries, LEG and TRACE-FNV excluded)" >"$ROOT/read-trace-diff.txt"
	SAME_TRACE=1
else
	diff -u "$ROOT/java-trace-cmp.txt" "$ROOT/native-trace-cmp.txt" >"$ROOT/read-trace-diff.txt" || true
fi

java_line=$(grep -E '^RESULT: PASS' "$JAVA_DIR/read-trace.txt" | tail -1)
native_line=$(grep -E '^RESULT: PASS' "$NATIVE_DIR/read-trace.txt" | tail -1)

{
	echo "# LS-6 M1 construction load (criterion 5)"
	echo
	echo "tag: $TAG"
	echo "program: $PROGRAM"
	echo "dll-sha256: $DLL_SHA"
	echo
	echo "| leg | database sha256 | tags | tag map | tag map#0 | thunk#0 | verify exits |"
	echo "|---|---|---|---|---|---|---|"
	for leg in java native; do
		dir="$ROOT/$leg"
		printf '| %s | %s | %s | %s | %s | %s | tags=%s tagmap=%s thunk=%s |\n' \
			"$leg" \
			"$(sed -nE 's/^db-sha256: //p' "$dir/verify.txt")" \
			"$(sed -nE 's/^constructed: Function Tags=([0-9]+).*/\1/p' "$dir/verify.txt")" \
			"$(sed -nE 's/^constructed: .*Function Tag Map=([0-9]+) .*/\1/p' "$dir/verify.txt")" \
			"$(sed -nE 's/^constructed: .*Function Tag Map#0=([0-9]+) .*/\1/p' "$dir/verify.txt")" \
			"$(sed -nE 's/^constructed: .*Thunk Functions#0=([0-9]+).*/\1/p' "$dir/verify.txt")" \
			"$(sed -nE 's/^verify-exit: tags=([0-9]+) .*/\1/p' "$dir/verify.txt")" \
			"$(sed -nE 's/^verify-exit: .*tagmap-index=([0-9]+) .*/\1/p' "$dir/verify.txt")" \
			"$(sed -nE 's/^verify-exit: .*thunk-index=([0-9]+).*/\1/p' "$dir/verify.txt")"
	done
	echo
	echo "- tag-digest: $([ $SAME_TAGS = 1 ] && echo MATCH || echo DIFF)"
	echo "- index-digest: $([ $SAME_INDEX = 1 ] && echo MATCH || echo DIFF)"
	echo "- payload-manifest: $([ $SAME_PAYLOAD = 1 ] && echo MATCH || echo DIFF)"
	echo "- read-trace (six entries): $([ $SAME_TRACE = 1 ] && echo MATCH || echo DIFF)"
	echo "- java RESULT: $java_line"
	echo "- native RESULT: $native_line"
	echo
	echo "RESULT: $([ $SAME_TAGS = 1 ] && [ $SAME_INDEX = 1 ] && [ $SAME_PAYLOAD = 1 ] && [ $SAME_TRACE = 1 ] && echo PASS || echo FAIL)"
} >"$ROOT/report.md"

cat "$ROOT/report.md"
[ "$SAME_TAGS" = 1 ] && [ "$SAME_INDEX" = 1 ] && [ "$SAME_PAYLOAD" = 1 ] && [ "$SAME_TRACE" = 1 ] \
	|| fatal "cross-leg comparison failed (see $ROOT/*-diff.txt)"
echo "LS6-M1-PAYLOAD: PASS tag=$TAG (constructed tags/mappings/thunk identical on both legs)"
