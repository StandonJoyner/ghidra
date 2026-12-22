#!/usr/bin/env bash
# LS-7 M2 write leg (design §4.4.1 eight criteria, §4.4.3 W1-W9, §4.4.4
# stages A/B/C, §4.4.5 refusal tokens, §4.4.8 negative key), two legs, per corpus.
#
# Shape follows docs/programdb/tools/ls6-m2/run-ls6-function-writepair.sh (LS-6 M2)
# and docs/programdb/tools/ls7-m1/run-ls7-references-pair.sh (LS-7 M1).
#
# Per leg (java = every switch off, native = reference-row switch on):
#
#   writable pass  one process, one pass, one save at the end of the pass (§4.4.4
#            table):
#     stage A  switch FORCED OFF on both legs. The payload builds the store
#            through the product API: from-side lists at 1699 / 1700 / 1701
#            references, a to-side list at 1700, one reference that stage B
#            moves, and 1700 external entry points so the FROM REFS row keyed
#            -2 pairs with FromBigRefList_fffffffffffffffe. Table creation may
#            not happen in the counted stage: the row codec and the storage
#            shape are fixed when NativeTableStorage is constructed (§4.4.4).
#     stage B  switch restored to the launch value. Row writes / row deletes /
#            delete to empty (W6 -> W7) / removeAllReferencesFrom (W7 deleteAll
#            with rows) / moveAddressRange / the negative-key table's own append
#            and delete. Seven counters are sampled after every step and once
#            more after commit, in this JVM.
#   stage C  read-only. getRecordCount() per declared table, first/last row key
#            of the surviving dynamic tables, `Ref Data` NULL/blob census.
#   read     read-only. TableDigest (main rows), TableRawDigest storedkeys
#            (`<dynamic>#0`), ReferencesInvariantProbe (sentinel shape, K1/K2).
#   verify   dbdump --list (table set + row counts), then one `--verify` on the
#            main oracle and one on the index oracle.
#
# Judgement (fatal on any miss, never downgraded to a warning):
#   1  FROM REFS / TO REFS and every dynamic main table + every `#0` digest is
#      byte identical across legs (and the two table-name sets are equal),
#   2  native leg: nativeDecodes > 0 (kernel-acceptance proxy, §4.4.1),
#   3  rowWrites / rowDeletes equal the declared expectation, per step and in
#      total (ls7-m2-expectations.json owns the expectations),
#   4  every table's post-write count equals the declared value, cross-checked
#      two ways (payload getRecordCount + `dbdump --list rows`); a missing table
#      is recorded ABSENT and is never folded into count=0,
#   5  writeRefused / deleteRefused equal the declared value and every
#      `REFUSE reason=` line of the stage-B log is also in invariants.txt,
#   6  both `dbdump --verify` runs exit 0 on every leg,
#   7  fallbackWarnings = 0 (global db quantity, read only, never written as 0),
#   8  the oracle is reported split into the M1 baseline and the constructed
#      additions (§4.4.1 last row); the non-degradation Gradle suites are NOT
#      run here.
#
# Contract traps honoured (LS-6 / LS-7 M1 lessons):
#   * headless prefixes are stripped before the trailing "(Script)" suffix and
#     nothing is ever anchored at line start before stripping,
#   * `prior=null` / absent values stay null, never an empty collection,
#   * no program.save() inside a script (headless owns the transaction),
#   * oracle header fields never carry spaces,
#   * cross-leg comparison only covers PAYLOAD-equivalent lines and digs, never
#     the counters (java leg is structurally 0),
#   * a missing table is recorded ABSENT, never count=0,
#   * no `key >= 0` guard anywhere; the negative key is compared as a string,
#   * the ref row payload saves at the end of each writable pass; DBHandle.saveAs
#     is never used as the leg mechanism (§4.4.4).
#
# Usage:
#   TAG=<npp|node> SOURCE_PROJECT=... PROGRAM=... EVIDENCE=... HEADLESS=... \
#   DBDUMP=... DLL=... SCRIPTS=<this dir> TABLE_SCRIPTS=<DB ghidra_scripts> \
#   PROBE_SCRIPTS=<docs/programdb/tools/ls7-m1> ./run-ls7-references-writepair.sh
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
TABLE_SCRIPTS=${TABLE_SCRIPTS:?}
PROBE_SCRIPTS=${PROBE_SCRIPTS:?}
PROJECT_NAME=${PROJECT_NAME:-ls7-m1}
SPEC=${SPEC:-$SCRIPTS/ls7-m2-expectations.json}
WORK=${WORK:-$PWD/build/ls7-m2/$TAG}

fatal() { echo "LS7-M2-TOOLS: FAIL $*" >&2; exit 1; }

# ---------------------------------------------------------------- 0) preflight (env-gap)
missing=()
for item in HEADLESS DBDUMP DLL SCRIPTS TABLE_SCRIPTS PROBE_SCRIPTS SOURCE_PROJECT SPEC; do
	eval "value=\${$item:-}"
	[ -n "$value" ] || missing+=("$item（未设置）")
done
[ -x "$HEADLESS" ] || missing+=("$HEADLESS（不可执行）")
[ -x "$DBDUMP" ] || missing+=("$DBDUMP（不可执行；cargo build --release --bin dbdump）")
[ -f "$DLL" ] || missing+=("$DLL（共享库不存在）")
[ -f "$SCRIPTS/ReferencesWritePayload.java" ] || missing+=("$SCRIPTS/ReferencesWritePayload.java（写腿探针）")
[ -f "$SPEC" ] || missing+=("$SPEC（manifest 期望值的唯一来源）")
[ -f "$PROBE_SCRIPTS/ReferencesInvariantProbe.java" ] || missing+=("$PROBE_SCRIPTS/ReferencesInvariantProbe.java（LS-7 M1 探针）")
for script in TableDigest.java TableRawDigest.java; do
	[ -f "$TABLE_SCRIPTS/$script" ] || missing+=("$TABLE_SCRIPTS/$script（Ghidra/Framework/DB/ghidra_scripts）")
done
command -v python3 >/dev/null 2>&1 || missing+=("python3（store-manifest 合并与检查用）")
if [ "${#missing[@]}" -ne 0 ]; then
	echo "LS7-M2-TOOLS: BLOCKED env-gap" >&2
	for item in "${missing[@]}"; do echo "  missing: $item" >&2; done
	exit 3
fi

[ -d "$SOURCE_PROJECT" ] || fatal "source project missing: $SOURCE_PROJECT"
SRC_DBDIR="$SOURCE_PROJECT/$PROJECT_NAME.rep/idata/00/~00000000.db"
[ -d "$SRC_DBDIR" ] || fatal "saved database directory missing: $SRC_DBDIR"
SRC_DB=$(find "$SRC_DBDIR" -maxdepth 1 -name '*.gbf' -printf '%T@ %p\n' 2>/dev/null \
	| sort -n | tail -1 | cut -d' ' -f2-)
[ -n "$SRC_DB" ] || fatal "no .gbf under $SRC_DBDIR"
SRC_SHA=$(sha256sum "$SRC_DB" | cut -d' ' -f1)
DLL_SHA=$(sha256sum "$DLL" | cut -d' ' -f1)

# Baseline row counts come from the untouched source database, so the expected
# post-write counts never depend on a number the payload itself produced.
SRC_LIST=$(mktemp)
"$DBDUMP" "$SRC_DB" --list >"$SRC_LIST" 2>/dev/null \
	|| fatal "dbdump --list failed on the source database $SRC_DB"
src_rows() { # $1=table name -> count, empty when the table is not listed
	awk -F'\t' -v want="$1" '$1 == want { for (i = 2; i <= NF; i++) {
		if (substr($i, 1, 5) == "rows=") print substr($i, 6) } }' "$SRC_LIST"
}
SRC_FROM=$(src_rows "FROM REFS")
SRC_TO=$(src_rows "TO REFS")
[ -n "$SRC_FROM" ] && [ -n "$SRC_TO" ] \
	|| fatal "the source database lists no FROM REFS / TO REFS row count (from='$SRC_FROM' to='$SRC_TO')"

ARGS_SPEC=$(printf '%s' "$SPEC")
SRC_COUNTS="$SRC_FROM,$SRC_TO"

setup_leg() { # $1=native(true|false)
	local on=$1
	local sw="-Dghidra.db.nativeBufferMgr.enabled=true -Dghidra.db.nativeManaged.enabled=true -Dghidra.db.nativeTable.enabled=true"
	sw="$sw -Dghidra.db.nativeL2IndexRow.enabled=$on -Dghidra.db.nativeReferenceRowCodec.enabled=$on"
	export GHIDRA_JAVA_OPTIONS="-Xmx8g --enable-native-access=ALL-UNNAMED -Dghidra.db.nativeBufferMgr.dll=$DLL -Dghidra.db.nativeManaged.dll=$DLL -Dghidra.db.nativeTable.dll=$DLL -Dghidra.db.native.buffers.dll=$DLL $sw"
	export GHIDRA_HEADLESS_JAVA_OPTIONS="$GHIDRA_JAVA_OPTIONS"
	export GHIDRA_HEADLESS_MAXMEM=8G
}

script_path_all() {
	local list="$SCRIPTS"
	[ "$TABLE_SCRIPTS" = "$SCRIPTS" ] || list="$list;$TABLE_SCRIPTS"
	printf '%s;%s' "$list" "$PROBE_SCRIPTS"
}

headless() { # $1=project-dir $2=logfile $3=readonly(true|false) rest=args
	local proj=$1 log=$2 readonly=$3
	shift 3
	local ro=""
	[ "$readonly" = true ] && ro="-readOnly"
	"$HEADLESS" "$proj" "$PROJECT_NAME" -process "$PROGRAM" -noanalysis $ro \
		-scriptPath "$(script_path_all)" "$@" >"$log" 2>&1
	local rc=$?
	if [ "$rc" -ne 0 ] || grep -qE 'REPORT SCRIPT ERROR|Open failed' "$log"; then
		return 1
	fi
	return 0
}

# Every script line in a headless log carries "INFO  <Script>.java> " in front and
# " (GhidraScript)" behind. Strip the trailing whitespace first, then the prefix,
# then the suffix; never anchor on line start before that.
script_lines() { # $1=log
	sed -E 's/[[:space:]]+$//' "$1" \
		| sed -E 's/^.*\.java> //' \
		| sed -E 's/[[:space:]]+\([A-Za-z]+\)$//'
}

digests() { script_lines "$1" | grep -E '^DIGEST ' || true; }

newest_db() { # $1=project-dir
	find "$1/$PROJECT_NAME.rep/idata/00/~00000000.db" -maxdepth 1 -name '*.gbf' \
		-printf '%T@ %p\n' 2>/dev/null | sort -n | tail -1 | cut -d' ' -f2-
}

run_leg() { # $1=leg $2=native(true|false) $3=dir
	local leg=$1 native=$2 dir=$3
	rm -rf "$dir"
	mkdir -p "$dir"
	rm -rf "$WORK/$leg"
	mkdir -p "$WORK/$leg"
	cp -a "$SOURCE_PROJECT/." "$WORK/$leg/" || fatal "$leg leg: project copy failed"
	local proj="$WORK/$leg"

	# ------------------------------------------ writable pass: stage A then stage B
	# One process, one writable pass, one save at the end of the pass (§4.4.4
	# table). The payload forces the switch off for stage A and restores the
	# launch value for stage B, because the storage form is fixed at
	# NativeTableStorage construction and the two stages must each run under one
	# consistent switch state.
	setup_leg "$native"
	headless "$proj" "$dir/write.log" false \
		-postScript ReferencesWritePayload.java write "$dir" \
		|| fatal "$leg leg: writable pass failed (see $dir/write.log)"
	local stage_a stage_b
	stage_a=$(find "$dir" -maxdepth 1 -name '*.stage-a-manifest.txt' | head -1)
	stage_b=$(find "$dir" -maxdepth 1 -name '*.stage-b-manifest.txt' | head -1)
	[ -n "$stage_a" ] || fatal "$leg leg: stage A wrote no manifest"
	[ -n "$stage_b" ] || fatal "$leg leg: stage B wrote no manifest"
	cp "$stage_a" "$dir/stage-a-manifest.txt"
	cp "$stage_b" "$dir/stage-b-manifest.txt"
	grep -q '^RESULT: PASS stage=A' "$dir/stage-a-manifest.txt" \
		|| fatal "$leg leg: stage A did not report RESULT: PASS"
	grep -q '^ZERO stage=A sevenCountersAllZero=true' "$dir/stage-a-manifest.txt" \
		|| fatal "$leg leg: stage A is switch-off but a counter moved"
	grep -q '^RESULT: PASS stage=B' "$dir/stage-b-manifest.txt" \
		|| fatal "$leg leg: stage B did not report RESULT: PASS (see $dir/stage-b-manifest.txt)"
	grep -q '^AFTER-COMMIT same=true' "$dir/stage-b-manifest.txt" \
		|| fatal "$leg leg: counters moved after commit"

	local db
	db=$(newest_db "$proj")
	[ -n "$db" ] || fatal "$leg leg: no .gbf after the writable passes"
	local db_sha bytes identity
	db_sha=$(sha256sum "$db" | cut -d' ' -f1)
	identity=$("$DBDUMP" "$db" --identity 2>/dev/null | tr -d '\r' | tail -1)
	[[ "$identity" =~ ^IDENTITY[[:space:]]+basename=[^[:space:]]+[[:space:]]+bytes=([0-9]+)[[:space:]]+fnv=[0-9a-f]{16}$ ]] \
		|| fatal "$leg leg: dbdump --identity did not report a fingerprint: '$identity'"
	bytes=${BASH_REMATCH[1]}

	# ---------------------------------------------------------- table set (dbdump --list)
	"$DBDUMP" "$db" --list >"$dir/table-list.txt" 2>"$dir/dbdump-list.err" \
		|| fatal "$leg leg: dbdump --list failed (see $dir/dbdump-list.err)"
	local dyn=()
	while IFS= read -r name; do
		[ -n "$name" ] && dyn+=("$name")
	done < <(awk -F'\t' '$1 ~ /^BigRefList_[0-9a-f]+$/ || $1 ~ /^FromBigRefList_[0-9a-f]+$/ {print $1}' \
		"$dir/table-list.txt" | LC_ALL=C sort)

	# ---------------------------------------------------------- stage C (counts, read-only)
	headless "$proj" "$dir/stage-c.log" true \
		-postScript ReferencesWritePayload.java read "$dir" \
		|| fatal "$leg leg: stage C failed (see $dir/stage-c.log)"
	local stage_c
	stage_c=$(find "$dir" -maxdepth 1 -name '*.stage-c-manifest.txt' | head -1)
	[ -n "$stage_c" ] || fatal "$leg leg: stage C wrote no manifest"
	cp "$stage_c" "$dir/stage-c-manifest.txt"
	grep -q '^RESULT: PASS stage=C' "$dir/stage-c-manifest.txt" \
		|| fatal "$leg leg: stage C did not report RESULT: PASS"

	# ---------------------------------------------------------- main digests
	local main_names=("FROM REFS" "TO REFS")
	local name
	if [ "${#dyn[@]}" -ne 0 ]; then
		for name in "${dyn[@]}"; do main_names+=("$name"); done
	fi
	headless "$proj" "$dir/digest.log" true -postScript TableDigest.java "${main_names[@]}" \
		|| fatal "$leg leg: main digest failed (see $dir/digest.log)"
	local main_all main_kept main_empty
	main_all=$(digests "$dir/digest.log")
	[ -n "$main_all" ] || fatal "$leg leg: TableDigest produced no DIGEST line"
	printf '%s\n' "$main_all" | grep -q '^DIGEST FROM REFS count=' \
		|| fatal "$leg leg: FROM REFS digest is absent"
	printf '%s\n' "$main_all" | grep -q '^DIGEST TO REFS count=' \
		|| fatal "$leg leg: TO REFS digest is absent"
	if printf '%s\n' "$main_all" | grep -q 'missing=1'; then
		fatal "$leg leg: a listed table is unreadable on the Java side (recorded ABSENT, never 0)"
	fi
	main_empty=$(printf '%s\n' "$main_all" | grep -c 'count=0 ' || true)
	main_kept=$(printf '%s\n' "$main_all" | grep -v 'count=0 ' || true)
	[ -n "$main_kept" ] || fatal "$leg leg: every main digest is empty"
	printf '%s\n' "$main_kept" >"$dir/main-digests.txt"

	# ---------------------------------------------------------- index digests (`#0`)
	local idx_all="" idx_kept="" idx_empty=0 idx_state=NONE
	if [ "${#dyn[@]}" -ne 0 ]; then
		headless "$proj" "$dir/index.log" true \
			-postScript TableRawDigest.java storedkeys "${dyn[@]}" \
			|| fatal "$leg leg: index digest failed (see $dir/index.log)"
		script_lines "$dir/index.log" | grep -q 'RESULT: PASS' \
			|| fatal "$leg leg: TableRawDigest did not report RESULT: PASS"
		idx_all=$(digests "$dir/index.log")
		[ -n "$idx_all" ] || fatal "$leg leg: TableRawDigest produced no DIGEST line"
		idx_empty=$(printf '%s\n' "$idx_all" | grep -c 'count=0 ' || true)
		idx_kept=$(printf '%s\n' "$idx_all" | grep -v 'count=0 ' || true)
		printf '%s\n' "$idx_kept" >"$dir/index-digests.txt"
		idx_state=VERIFIED
	fi

	# criterion: index rows == main rows for every dynamic table
	local main_n idx_n
	for name in "${dyn[@]:-}"; do
		[ -n "$name" ] || continue
		main_n=$(printf '%s\n' "$main_all" | grep -E "^DIGEST ${name} count=" | head -1 \
			| sed -E 's/.*count=([0-9]+).*/\1/')
		idx_n=$(printf '%s\n' "$idx_all" | grep -E "^DIGEST ${name}#[0-9]+ count=" | head -1 \
			| sed -E 's/.*count=([0-9]+).*/\1/')
		[ -n "$main_n" ] && [ -n "$idx_n" ] \
			|| fatal "$leg leg: cannot read both digests for $name / $name#0"
		[ "$main_n" = "$idx_n" ] \
			|| fatal "$leg leg: $name rows=$main_n but $name#0 rows=$idx_n"
	done

	# ---------------------------------------------------------- sentinel shape (LS-7 M1 probe)
	local probe_args=("FROM REFS" "TO REFS")
	if [ "${#dyn[@]}" -ne 0 ]; then
		for name in "${dyn[@]}"; do probe_args+=("$name"); done
	fi
	headless "$proj" "$dir/probe.log" true \
		-postScript ReferencesInvariantProbe.java "${probe_args[@]}" \
		|| fatal "$leg leg: invariant probe failed (see $dir/probe.log)"
	script_lines "$dir/probe.log" \
		| grep -E '^(COUNTERS|FORM|LEAK|ORPHAN|DYN|DYNFAMILY|K1|K2|RESULT)' \
		>"$dir/probe-lines.txt" || true
	grep -q 'RESULT: PASS' "$dir/probe-lines.txt" \
		|| fatal "$leg leg: invariant probe did not report RESULT: PASS (see $dir/probe.log)"
	# §4.4.5: every `REFUSE reason=` line of the stage log also lands in
	# invariants.txt. The product prints them; this harness copies them.
	script_lines "$dir/write.log" | grep -E '^REFUSE reason=' >"$dir/refuse-lines.txt" || true
	{
		cat "$dir/probe-lines.txt"
		cat "$dir/refuse-lines.txt"
	} >"$dir/invariants.txt"

	# ---------------------------------------------------------- oracles + no-JVM read
	{
		echo "${identity/IDENTITY /# db } sha256=$db_sha produced=$(date -u +%Y-%m-%dT%H:%M:%SZ) by=run-ls7-references-writepair.sh tag=$TAG leg=$leg tables=FROM_REFS,TO_REFS"
		printf '%s\n' "$main_kept"
	} >"$dir/main-oracle.txt"
	"$DBDUMP" "$db" --verify "$dir/main-oracle.txt" >"$dir/main-verify.out" 2>"$dir/main-verify.err"
	local rc_main=$?

	local rc_idx=0
	if [ -n "$idx_kept" ]; then
		{
			echo "${identity/IDENTITY /# db } sha256=$db_sha produced=$(date -u +%Y-%m-%dT%H:%M:%SZ) by=run-ls7-references-writepair.sh storedkeys=1 tag=$TAG leg=$leg"
			printf '%s\n' "$idx_kept"
		} >"$dir/index-oracle.txt"
		"$DBDUMP" "$db" --verify "$dir/index-oracle.txt" >"$dir/index-verify.out" 2>"$dir/index-verify.err"
		rc_idx=$?
	else
		echo "# EMPTY no dynamic table in this run（ABSENT，不折算成 0 行）" >"$dir/index-oracle.txt"
		: >"$dir/index-verify.out"
		: >"$dir/index-verify.err"
		idx_state=ABSENT
	fi

	# ---------------------------------------------------------- wiring-counts / store-manifest / checks
	{
		echo "tag: $TAG"
		echo "leg: $leg native=$native"
		echo "stage-a: $(grep -E '^WIRING stage=A switch=' "$dir/stage-a-manifest.txt" | tail -1)"
		echo "stage-a: $(grep -E '^ZERO stage=A ' "$dir/stage-a-manifest.txt" | tail -1)"
		echo "stage-b: $(grep -E '^WIRING stage=B switch=' "$dir/stage-b-manifest.txt" | tail -1)"
		echo "stage-b: $(grep -E '^WIRING stage=B globals ' "$dir/stage-b-manifest.txt" | tail -1)"
		echo "stage-b: $(grep -E '^REFUSE-COUNT ' "$dir/stage-b-manifest.txt" | tail -1)"
		grep -E '^STEP |^UNIFORM |^TOTAL |^AFTER-COMMIT ' "$dir/stage-b-manifest.txt"
	} >"$dir/wiring-counts.txt"

	python3 - "$ARGS_SPEC" "$dir" "$TAG" "$leg" "$native" "$PROGRAM" "$db" "$db_sha" "$bytes" \
		"$DLL" "$DLL_SHA" "$PROJECT_NAME" "$SRC_SHA" "$SRC_COUNTS" \
		>"$dir/checks.stdout" 2>"$dir/checks.stderr" <<'PY'
import json
import os
import re
import sys

(spec_path, directory, tag, leg, native, program, database, db_sha, db_bytes,
 dll, dll_sha, project, src_sha, src_counts) = sys.argv[1:15]

SPEC = json.load(open(spec_path, encoding='utf-8'))
MODEL = SPEC['model']
checks = []
fails = 0


def check(name, ok, detail):
    global fails
    if not ok:
        fails += 1
    checks.append('CHECK %s %s %s' % (name, 'PASS' if ok else 'FAIL', detail))


def lines(name):
    path = os.path.join(directory, name)
    if not os.path.isfile(path):
        return []
    with open(path, encoding='utf-8', errors='replace') as handle:
        return [line.rstrip('\n') for line in handle if line.strip()]


def kv(text):
    out = {}
    for field in text.split():
        if '=' in field:
            key, value = field.split('=', 1)
            out[key] = value
    return out


def as_int(value):
    try:
        return int(value)
    except (TypeError, ValueError):
        return None


def name_of(line):
    at = line.find(' name=')
    return line[at + len(' name='):] if at >= 0 else None


def by_prefix(rows, prefix):
    out = {}
    names = {}
    for line in rows:
        if line.startswith(prefix):
            fields = kv(line)
            key = fields.get('id') or fields.get('slot') or fields.get('table')
            out[key] = fields
            names[key] = name_of(line)
    return out, names


stage_a, _ = by_prefix(lines('stage-a-manifest.txt'), 'BOUNDARY ')
stage_a_base, _ = by_prefix(lines('stage-a-manifest.txt'), 'BASE ')
stage_b, _ = by_prefix(lines('stage-b-manifest.txt'), 'STEP ')
uniform, _ = by_prefix(lines('stage-b-manifest.txt'), 'UNIFORM ')
stage_c, stage_c_names = by_prefix(lines('stage-c-manifest.txt'), 'COUNT ')
constructed = sorted({name_of(line) for line in lines('stage-a-manifest.txt')
                      if line.startswith('CONSTRUCTED ') and name_of(line)})
total_line = [line for line in lines('stage-b-manifest.txt') if line.startswith('TOTAL ')]
refuse_line = [line for line in lines('stage-b-manifest.txt')
               if line.startswith('REFUSE-COUNT ')]
switch_line = [line for line in lines('stage-b-manifest.txt')
               if line.startswith('WIRING stage=B switch=')]

# ---------------------------------------------------------------- model terms
# Every expectation below is derived, then checked against the measurement. The
# only measured input is the source store's own state read before any write:
# FROM REFS / TO REFS row counts and the FROM REFS row at key -2 (the external
# entry list). Nothing here is "the number the payload happened to produce".
src = dict(zip(('FROM REFS', 'TO REFS'), [int(x) for x in src_counts.split(',')]))
base_key = {}
for line in lines('stage-a-manifest.txt'):
    if line.startswith('BASE key='):
        base_key = kv(line)
key_present = as_int(base_key.get('present'))
neg_refs = as_int(base_key.get('refs'))
neg_rows_before = as_int(base_key.get('dynRows'))
neg_row_new = (int(MODEL['stage_a_neg_key_row_if_absent'])
               if key_present == 0 else 0)
stage_a_from = int(MODEL['stage_a_from_rows_fixed']) + neg_row_new
stage_a_to = int(MODEL['stage_a_to_rows_fixed'])
from_rows_final = stage_a_from + int(MODEL['stage_b_from_rows_delta'])
to_rows_final = stage_a_to + int(MODEL['stage_b_to_rows_delta'])
neg_rows_final = (None if neg_refs is None
                  else neg_refs + int(MODEL['neg_key_appended_refs']))

check('stage-a-baseline-key',
      key_present in (0, 1) and (key_present == 0 or neg_refs is not None),
      'present=%s refs=%s dynRows=%s rowNew=%s' %
      (base_key.get('present'), base_key.get('refs'), base_key.get('dynRows'),
       base_key.get('rowNew')))
check('stage-a-baseline-rownew',
      as_int(base_key.get('rowNew')) == (1 if key_present == 0 else 0),
      'rowNew=%s present=%s' % (base_key.get('rowNew'), base_key.get('present')))

# ---------------------------------------------------------------- stage A model
after_a, _ = by_prefix(lines('stage-a-manifest.txt'), 'AFTER-A ')
for table, expected in (('FROM REFS', stage_a_from), ('TO REFS', stage_a_to)):
    row = after_a.get(table.replace(' ', '_'))
    delta = as_int(row.get('delta')) if row else None
    total = as_int(row.get('rows')) if row else None
    ok = (delta == expected and as_int(row.get('model')) == expected and
          row.get('match') == '1' and total == src[table] + expected)
    check('stage-a-delta-%s' % table.replace(' ', '_'), ok,
          'source=%d+model=%d expect_total=%d delta=%s total=%s model=%s match=%s' %
          (src[table], expected, src[table] + expected, delta, total,
           row.get('model') if row else None, row.get('match') if row else None))

acct = kv([line for line in lines('stage-a-manifest.txt') if line.startswith('ACCT ')][-1]) \
    if [line for line in lines('stage-a-manifest.txt') if line.startswith('ACCT ')] else {}
check('stage-a-acct',
      bool(acct) and as_int(acct.get('acctMatches')) == 1 and
      as_int(acct.get('from_model')) == stage_a_from and
      as_int(acct.get('to_model')) == stage_a_to and
      as_int(acct.get('negRowNew')) == neg_row_new,
      'from_delta=%s from_model=%s to_delta=%s to_model=%s negRowNew=%s acctMatches=%s' %
      (acct.get('from_delta'), acct.get('from_model'), acct.get('to_delta'),
       acct.get('to_model'), acct.get('negRowNew'), acct.get('acctMatches')))

got_anchors = {}
for line in lines('stage-a-manifest.txt'):
    if line.startswith('ANCHOR '):
        fields = kv(line)
        got_anchors[fields.get('slot')] = fields
for want in SPEC['stage_a_anchors']:
    got = got_anchors.get(want['slot'])
    # The direction is asserted, not assumed: a to-side slot counted with
    # getReferencesFrom() also reads 0, so refs-only would accept the wrong
    # getter whenever the expected value happened to be 0.
    ok = (got is not None and as_int(got.get('refs')) == int(want['refs']) and
          got.get('dir') == want['dir'] and got.get('match') == '1')
    check('stage-a-anchor-%s' % want['slot'], ok,
          'refs=%s expected=%s dir=%s want=%s match=%s' %
          (got.get('refs') if got else None, want['refs'], got.get('dir') if got else None,
           want['dir'], got.get('match') if got else None))

merge_lines = [line for line in lines('stage-a-manifest.txt') if line.startswith('MERGE ')]
merge = kv(merge_lines[-1]) if merge_lines else {}
check('stage-a-merge',
      bool(merge) and as_int(merge.get('mismatches')) == 0 and
      as_int(merge.get('n')) == int(MODEL['to_side_froms']),
      'n=%s eachRefs=%s mismatches=%s firstBad=%s' %
      (merge.get('n'), merge.get('eachRefs'), merge.get('mismatches'), merge.get('firstBad')))

for want in SPEC['stage_a_shape']:
    slot = want['slot']
    row = stage_a.get(slot)
    if row is None:
        check('stage-a-boundary-%s' % slot, False, 'BOUNDARY line missing')
        continue
    refs = want['refs']
    if isinstance(refs, str):
        refs = (neg_rows_final if neg_rows_final is not None else -1)
    ok = (as_int(row.get('converted')) == int(want['converted']) and
          as_int(row.get('refs')) == refs)
    if int(want['converted']) == 1:
        ok = (ok and row.get('table') == 'PRESENT' and row.get('mainRowNull') == '1' and
              as_int(row.get('rows')) == refs)
    else:
        ok = ok and row.get('table') == 'ABSENT' and row.get('mainRowNull') == '0'
    check('stage-a-boundary-%s' % slot, ok,
          'refs=%s/%s converted=%s table=%s rows=%s mainRowNull=%s' %
          (row.get('refs'), refs, row.get('converted'), row.get('table'), row.get('rows'),
           row.get('mainRowNull')))

got_idx = {}
for line in lines('stage-a-manifest.txt'):
    if line.startswith('IDX '):
        fields = kv(line)
        got_idx[fields.get('slot')] = fields
for want in SPEC['stage_a_indices']:
    got = got_idx.get(want['slot'])
    if got is None:
        check('stage-a-idx-%s' % want['slot'], False, 'IDX line missing')
        continue
    if int(want['present']) == 1:
        ok = (got.get('state') != 'ABSENT' and got.get('paired') == '1' and
              got.get('columns') == '0' and as_int(got.get('entries')) is not None and
              as_int(got.get('entries')) == as_int(got.get('rows')))
    else:
        ok = got.get('state') == 'ABSENT'
    check('stage-a-idx-%s' % want['slot'], ok,
          'state=%s columns=%s entries=%s rows=%s paired=%s expectPresent=%s' %
          (got.get('state', 'PRESENT'), got.get('columns'), got.get('entries'),
           got.get('rows'), got.get('paired'), want['present']))

shape_lines = [line for line in lines('stage-a-manifest.txt') if line.startswith('SHAPE ')]
shape = kv(shape_lines[-1]) if shape_lines else {}
# Three layer gates, each reading only its own flag. They must not share a
# variable: one defect then turns several CHECK lines red and the failing layer
# is no longer identifiable from the failure count alone.
check('stage-a-anchors', shape.get('anchorMatches') == 'true',
      'anchorMatches=%s acctMatches=%s shapeMatches=%s' %
      (shape.get('anchorMatches'), shape.get('acctMatches'), shape.get('shapeMatches')))
check('stage-a-shape', shape.get('shapeMatches') == 'true',
      'shapeMatches=%s indicesPaired=%s anchorMatches=%s acctMatches=%s' %
      (shape.get('shapeMatches'), shape.get('indicesPaired'), shape.get('anchorMatches'),
       shape.get('acctMatches')))

# ---------------------------------------------------------------- stage B steps
declared = {step['id']: step for step in SPEC['steps']}
native_leg = native == 'true'
for step_id, want in declared.items():
    got = stage_b.get(step_id)
    if got is None:
        check('step-%s' % step_id, False, 'STEP line missing')
        continue
    if native_leg:
        expected = {field: int(want[field])
                    for field in ('writes', 'deletes', 'writeRefused', 'deleteRefused')}
        label = 'declared'
    else:
        # Switch-off leg: the delta is structurally 0, so the declared value is
        # recorded but not asserted (§4.4.4 "开关关腿自证七格全 0").
        expected = {field: 0
                    for field in ('writes', 'deletes', 'writeRefused', 'deleteRefused')}
        label = 'switch-off-zero'
    ok = all(int(got.get(field, '-1')) == expected[field] for field in expected)
    check('step-%s' % step_id, ok,
          '%s writes=%s/%s deletes=%s/%s writeRefused=%s/%s deleteRefused=%s/%s' %
          (label, got.get('writes'), expected['writes'], got.get('deletes'),
           expected['deletes'], got.get('writeRefused'), expected['writeRefused'],
           got.get('deleteRefused'), expected['deleteRefused']))

want_uniform = declared['B6']['uniform']
got_uniform = uniform.get('B6', {})
uniform_fields = ('n', 'stepWrites', 'stepDeletes', 'lastWrites', 'lastDeletes')
expected_uniform = {field: (int(want_uniform[field]) if native_leg
                            else (int(want_uniform['n']) if field == 'n' else 0))
                    for field in uniform_fields}
ok = (got_uniform.get('uniform') == 'true' and
      all(int(got_uniform.get(field, '-1')) == expected_uniform[field]
          for field in uniform_fields))
check('step-B6-uniform', ok,
      ' '.join('%s=%s/%s' % (field, got_uniform.get(field), expected_uniform[field])
               for field in uniform_fields))

if total_line:
    got = kv(total_line[-1])
    if native_leg:
        declared_total = [('rowWrites', int(SPEC['totals']['writes'])),
                          ('rowDeletes', int(SPEC['totals']['deletes']))]
    else:
        declared_total = [(field, 0) for field in
                          ('rowWrites', 'rowDeletes', 'rowReads', 'nativeDecodes',
                           'javaDecodes', 'writeRefused', 'deleteRefused')]
    ok = all(int(got.get(field, '-1')) == value for field, value in declared_total)
    check('total-rowWrites-rowDeletes', ok,
          ' '.join('%s=%s/%s' % (field, got.get(field), value)
                   for field, value in declared_total))
else:
    check('total-rowWrites-rowDeletes', False, 'TOTAL line missing')

if refuse_line:
    got = kv(refuse_line[-1])
    ok = all(int(got.get(field, '-1')) == int(SPEC['totals'][field])
             for field in ('writeRefused', 'deleteRefused'))
    refused_lines = len(lines('refuse-lines.txt'))
    ok = ok and refused_lines == (int(got.get('writeRefused', '0')) +
                                  int(got.get('deleteRefused', '0')))
    check('refusals-match-declaration', ok,
          'writeRefused=%s deleteRefused=%s REFUSE-lines=%d' %
          (got.get('writeRefused'), got.get('deleteRefused'), refused_lines))
else:
    check('refusals-match-declaration', False, 'REFUSE-COUNT line missing')

if switch_line:
    got = kv(switch_line[-1])
    check('switch-state', got.get('switch') == ('true' if native == 'true' else 'false'),
          'switch=%s expected=%s' % (got.get('switch'), 'true' if native == 'true' else 'false'))
else:
    check('switch-state', False, 'WIRING switch line missing')

if not native_leg:
    total = kv(total_line[-1]) if total_line else {}
    zeros = all(total.get(field) == '0' for field in
                ('rowWrites', 'rowDeletes', 'rowReads', 'nativeDecodes', 'javaDecodes',
                 'writeRefused', 'deleteRefused'))
    check('java-leg-seven-counters-zero', zeros,
          ' '.join('%s=%s' % (field, total.get(field)) for field in
                   ('rowWrites', 'rowDeletes', 'rowReads', 'nativeDecodes', 'javaDecodes',
                    'writeRefused', 'deleteRefused')))
else:
    total = kv(total_line[-1]) if total_line else {}
    check('native-decodes-positive', int(total.get('nativeDecodes', '-1')) > 0,
          'nativeDecodes=%s' % total.get('nativeDecodes'))

# ---------------------------------------------------------------- post-write counts
listing = {}
for line in lines('table-list.txt'):
    parts = line.split('\t')
    if not parts or not parts[0]:
        continue
    rows = None
    for field in parts[1:]:
        if field.startswith('rows='):
            value = field[5:]
            rows = int(value) if value.isdigit() else None
    listing[parts[0]] = rows

count_rows = {}
for slot, row in stage_c.items():
    count_rows[slot] = row

counts_manifest = []
for want in SPEC['tables']:
    slot = want['slot']
    got = count_rows.get(slot)
    mode = want['count']['mode']
    if got is None:
        check('count-%s' % slot, False, 'COUNT line missing')
        continue
    name = stage_c_names.get(slot)
    state = got.get('state')
    listed = listing.get(name)
    payload_rows = as_int(got.get('rows')) if state == 'PRESENT' else None
    if mode == 'absent':
        expected = 'ABSENT'
        ok = state == 'ABSENT' and listed is None
    else:
        if mode == 'absolute':
            expected = int(want['count']['value'])
        elif mode == 'computed':
            expected = src[want['count']['source']] + int(
                {'from_rows_final': from_rows_final,
                 'to_rows_final': to_rows_final}[want['count']['term']])
        elif mode == 'neg_baseline':
            expected = (None if neg_refs is None
                        else neg_refs + int(want['count']['appended']))
        else:
            expected = None
        ok = (state == 'PRESENT' and payload_rows is not None and payload_rows == expected
              and listed == expected)
        if want['kind'] == 'index' and state == 'PRESENT':
            ok = (ok and got.get('columns') == '0' and
                  as_int(got.get('mainRows')) == payload_rows)
    detail = 'expect=%s payload=%s dbdump-list=%s' % (
        expected, got.get('rows') if state == 'PRESENT' else 'ABSENT',
        'ABSENT' if listed is None else listed)
    if want['kind'] == 'index':
        detail += ' mainRows=%s columns=%s' % (got.get('mainRows'), got.get('columns'))
    check('count-%s' % slot, ok, '%s %s' % (name, detail))
    counts_manifest.append({
        'slot': slot,
        'table': name,
        'kind': want['kind'],
        'expect_count': expected,
        'note': want.get('note'),
        'sentinel': want.get('sentinel'),
        'actual': {
            'getRecordCount': payload_rows if state == 'PRESENT' else 'ABSENT',
            'dbdump_list_rows': ('ABSENT' if name is None or listed is None else listed),
            'state': state,
            'index_main_rows': as_int(got.get('mainRows')),
            'index_columns': got.get('columns'),
        },
    })

# ---------------------------------------------------------------- manifest
manifest = {
    'tool': 'ls7-m2',
    'tag': tag,
    'leg': leg,
    'native': native == 'true',
    'program': program,
    'project': project,
    'database': database,
    'db_sha256': db_sha,
    'db_bytes': int(db_bytes),
    'source_db_sha256': src_sha,
    'dll': dll,
    'dll_sha256': dll_sha,
    'caliber': SPEC['caliber'],
    'scratch': SPEC['scratch'],
    'switches': {
        'ghidra.db.nativeBufferMgr.enabled': 'true',
        'ghidra.db.nativeManaged.enabled': 'true',
        'ghidra.db.nativeTable.enabled': 'true',
        'ghidra.db.nativeL2IndexRow.enabled': 'true' if native == 'true' else 'false',
        'ghidra.db.nativeReferenceRowCodec.enabled': 'true' if native == 'true' else 'false',
    },
    'derived_model': {
        'source_rows': {'FROM REFS': src['FROM REFS'], 'TO REFS': src['TO REFS']},
        'neg_key_present': key_present,
        'neg_key_refs_baseline': neg_refs,
        'neg_key_dyn_rows_baseline': neg_rows_before,
        'neg_key_row_new': neg_row_new,
        'stage_a_from_rows': stage_a_from,
        'stage_a_to_rows': stage_a_to,
        'stage_a_measured': {'from_delta': as_int(acct.get('from_delta')),
                             'to_delta': as_int(acct.get('to_delta'))},
        'from_rows_final': from_rows_final,
        'to_rows_final': to_rows_final,
        'neg_rows_final': neg_rows_final,
        'index_entries_are_counted_through': 'Table.getIndexedColumns()/indexIterator(0)',
    },
    'operations': [],
    'counts': counts_manifest,
    'totals': {
        'declared': {'rowWrites': SPEC['totals']['writes'],
                     'rowDeletes': SPEC['totals']['deletes'],
                     'writeRefused': SPEC['totals']['writeRefused'],
                     'deleteRefused': SPEC['totals']['deleteRefused']},
        'actual': kv(total_line[-1]) if total_line else {},
    },
    'refusals': {
        'declared': {'writeRefused': SPEC['totals']['writeRefused'],
                     'deleteRefused': SPEC['totals']['deleteRefused'],
                     'reason': 'none'},
        'actual': kv(refuse_line[-1]) if refuse_line else {},
        'refuse_lines': len(lines('refuse-lines.txt')),
    },
}

for step_id, want in declared.items():
    got = stage_b.get(step_id, {})
    manifest['operations'].append({
        'id': step_id,
        'op': want['op'],
        'api': want['api'],
        'wiring': want['wiring'],
        'target_tables': want['tables'],
        'expect': {'rowWrites': want['writes'], 'rowDeletes': want['deletes'],
                   'writeRefused': want['writeRefused'],
                   'deleteRefused': want['deleteRefused'],
                   'refuseReason': want['refuseReason']},
        'actual': {'rowWrites': int(got['writes']) if 'writes' in got else None,
                   'rowDeletes': int(got['deletes']) if 'deletes' in got else None,
                   'writeRefused': int(got['writeRefused']) if 'writeRefused' in got else None,
                   'deleteRefused': int(got['deleteRefused'])
                   if 'deleteRefused' in got else None},
    })

manifest['constructed_tables'] = constructed

with open(os.path.join(directory, 'store-manifest.json'), 'w', encoding='utf-8') as handle:
    json.dump(manifest, handle, ensure_ascii=False, indent=1, sort_keys=True)
    handle.write('\n')

with open(os.path.join(directory, 'checks.txt'), 'w', encoding='utf-8') as handle:
    for line in checks:
        handle.write(line + '\n')
    handle.write('RESULT: %s checks=%d fails=%d\n'
                 % ('PASS' if fails == 0 else 'FAIL', len(checks), fails))
PY
[ -s "$dir/checks.txt" ] || { cat "$dir/checks.stderr" >&2; fatal "$leg leg: checks.txt not written"; }
[ -s "$dir/store-manifest.json" ] || fatal "$leg leg: store-manifest.json not written"

	{
		echo "tag: $TAG"
		echo "leg: $leg native=$native"
		echo "source-project: $SOURCE_PROJECT"
		echo "source-db-sha256: $SRC_SHA"
		echo "database: $db"
		echo "db-sha256: $db_sha"
		echo "db-bytes: $bytes"
		echo "dll-sha256: $DLL_SHA"
		echo "tables: FROM REFS, TO REFS, ${#dyn[@]} dynamic main table(s), their #0 siblings"
		echo "switch: $([ "$native" = true ] && echo true || echo false)"
		echo "verify-exit: main=$rc_main index=$rc_idx"
		echo "index-verify: $idx_state"
		echo "oracle kept: main=$(printf '%s\n' "$main_kept" | grep -c .) index=$(printf '%s\n' "$idx_kept" | grep -c . || true)"
		echo "oracle dropped: main_empty=$main_empty index_empty=$idx_empty"
		echo
		echo '-- checks (declared expectations) --'
		cat "$dir/checks.txt"
		echo '-- main verify stdout --'
		cat "$dir/main-verify.out"
		echo '-- main verify stderr --'
		cat "$dir/main-verify.err"
		echo '-- index verify stdout --'
		cat "$dir/index-verify.out"
		echo '-- index verify stderr --'
		cat "$dir/index-verify.err"
	} >"$dir/verify.txt"

	python3 - "$dir/source-hashes.json" "$SCRIPTS" "$SCRIPTS/ls7-m2-expectations.json" \
		"$PROBE_SCRIPTS" "$HEADLESS" "$DBDUMP" "$DLL" "$db" <<'PY'
import hashlib
import json
import os
import sys

out, scripts, spec, probe_scripts, headless, dbdump, dll, database = sys.argv[1:9]
files = {}
for path in (os.path.join(scripts, 'ReferencesWritePayload.java'),
             os.path.join(scripts, 'run-ls7-references-writepair.sh'),
             os.path.join(scripts, 'ls7-m2-expectations.json'),
             os.path.join(scripts, 'README.md'),
             os.path.join(probe_scripts, 'ReferencesInvariantProbe.java')):
    try:
        with open(path, 'rb') as handle:
            files[os.path.basename(path)] = hashlib.sha256(handle.read()).hexdigest()
    except OSError:
        files[os.path.basename(path)] = 'ABSENT'
for label, path in (('headless', headless), ('dbdump', dbdump), ('dll', dll),
                    ('database', database)):
    try:
        with open(path, 'rb') as handle:
            files[label] = hashlib.sha256(handle.read()).hexdigest()
    except OSError as error:
        files[label] = 'ERROR ' + error.strerror
with open(out, 'w', encoding='utf-8') as handle:
    json.dump(files, handle, ensure_ascii=False, indent=1, sort_keys=True)
    handle.write('\n')
PY
	[ -s "$dir/source-hashes.json" ] || fatal "$leg leg: source-hashes.json not written"

	grep -q '^RESULT: PASS' "$dir/checks.txt" \
		|| fatal "$leg leg: declared expectations not met (see $dir/checks.txt)"
	grep -qE 'fallbackWarnings=0( |$)' "$dir/stage-b-manifest.txt" \
		|| fatal "$leg leg: fallbackWarnings is not 0 (global quantity, see $dir/stage-b-manifest.txt)"
	[ "$rc_main" -eq 0 ] || fatal "$leg leg: main verify failed exit=$rc_main (see $dir/verify.txt)"
	[ "$rc_idx" -eq 0 ] || fatal "$leg leg: index verify failed exit=$rc_idx (see $dir/verify.txt)"

	echo "LS7-M2-TOOLS: leg=$leg tag=$TAG switch=$([ "$native" = true ] && echo true || echo false) dynamic=${#dyn[@]} main_verify=0 index_verify=$idx_state db_sha=$db_sha"
}

ROOT="$EVIDENCE/$TAG"
JAVA_DIR="$ROOT/java"
NATIVE_DIR="$ROOT/native"
mkdir -p "$JAVA_DIR" "$NATIVE_DIR"

run_leg java false "$JAVA_DIR"
run_leg native true "$NATIVE_DIR"

# ---- cross-leg comparison -------------------------------------------------
SAME_MAIN=0; SAME_INDEX=0; SAME_INV=0; SAME_TABLES=0
if cmp -s "$JAVA_DIR/main-digests.txt" "$NATIVE_DIR/main-digests.txt"; then
	echo "main-digest: MATCH" >"$ROOT/main-digest-diff.txt"
	SAME_MAIN=1
else
	diff -u "$JAVA_DIR/main-digests.txt" "$NATIVE_DIR/main-digests.txt" \
		>"$ROOT/main-digest-diff.txt" || true
fi
if [ -s "$JAVA_DIR/index-digests.txt" ] || [ -s "$NATIVE_DIR/index-digests.txt" ]; then
	if cmp -s "$JAVA_DIR/index-digests.txt" "$NATIVE_DIR/index-digests.txt"; then
		echo "index-digest: MATCH" >"$ROOT/index-digest-diff.txt"
		SAME_INDEX=1
	else
		diff -u "$JAVA_DIR/index-digests.txt" "$NATIVE_DIR/index-digests.txt" \
			>"$ROOT/index-digest-diff.txt" || true
	fi
else
	echo "index-digest: MATCH (no dynamic table in either leg; recorded, not folded)" \
		>"$ROOT/index-digest-diff.txt"
	SAME_INDEX=1
fi

# Sentinel shape counts only: COUNTERS and RESULT are leg-attributed (the Java
# leg is structurally 0 on the native-only counters, DA230 §一.1).
grep -vE '^(COUNTERS|RESULT)' "$JAVA_DIR/invariants.txt" >"$ROOT/java-invariants-cmp.txt" || true
grep -vE '^(COUNTERS|RESULT)' "$NATIVE_DIR/invariants.txt" >"$ROOT/native-invariants-cmp.txt" || true
if cmp -s "$ROOT/java-invariants-cmp.txt" "$ROOT/native-invariants-cmp.txt"; then
	echo "invariants: MATCH lines=$(grep -c . "$ROOT/java-invariants-cmp.txt" || true)" \
		>"$ROOT/invariants-diff.txt"
	SAME_INV=1
else
	diff -u "$ROOT/java-invariants-cmp.txt" "$ROOT/native-invariants-cmp.txt" \
		>"$ROOT/invariants-diff.txt" || true
fi

# The two legs must agree on which dynamic tables exist: otherwise the digest
# comparison above could pass while the two stores differ in shape.
awk -F'\t' '$1 ~ /^BigRefList_|^FromBigRefList_/ {print $1}' "$JAVA_DIR/table-list.txt" \
	| LC_ALL=C sort >"$ROOT/java-dynamic-tables.txt"
awk -F'\t' '$1 ~ /^BigRefList_|^FromBigRefList_/ {print $1}' "$NATIVE_DIR/table-list.txt" \
	| LC_ALL=C sort >"$ROOT/native-dynamic-tables.txt"
if cmp -s "$ROOT/java-dynamic-tables.txt" "$ROOT/native-dynamic-tables.txt"; then
	echo "table-set: MATCH count=$(grep -c . "$ROOT/java-dynamic-tables.txt" || true)" \
		>"$ROOT/table-set-diff.txt"
	SAME_TABLES=1
else
	diff -u "$ROOT/java-dynamic-tables.txt" "$ROOT/native-dynamic-tables.txt" \
		>"$ROOT/table-set-diff.txt" || true
fi

# Oracle denominators: M1 baseline vs constructed additions (§4.4.1 last row).
python3 - "$JAVA_DIR" "$NATIVE_DIR" "$ROOT" <<'PY'
import json
import os
import sys

java_dir, native_dir, root = sys.argv[1:4]
rows = []
for label, directory in (('java', java_dir), ('native', native_dir)):
    manifest = json.load(open(os.path.join(directory, 'store-manifest.json'), encoding='utf-8'))
    constructed = set(manifest.get('constructed_tables') or [])
    entries = []
    for oracle in ('main-oracle.txt', 'index-oracle.txt'):
        path = os.path.join(directory, oracle)
        if not os.path.isfile(path):
            continue
        kind = 'main' if oracle.startswith('main') else 'index'
        for line in open(path, encoding='utf-8'):
            line = line.strip()
            if not line.startswith('DIGEST '):
                continue
            rest = line[len('DIGEST '):]
            at = rest.find(' count=')
            name = rest[:at] if at > 0 else rest
            base = name[:-2] if name.endswith('#0') else name
            entries.append((kind, name, base in constructed))
    baseline_main = sum(1 for kind, _n, built in entries if kind == 'main' and not built)
    built_main = sum(1 for kind, _n, built in entries if kind == 'main' and built)
    baseline_index = sum(1 for kind, _n, built in entries if kind == 'index' and not built)
    built_index = sum(1 for kind, _n, built in entries if kind == 'index' and built)
    rows.append((label, baseline_main, built_main, baseline_index, built_index))

lines = ['# oracle denominators: LS-7 M1 baseline vs constructed additions (design 4.4.1)']
ok = True
for label, bm, cm, bi, ci in rows:
    lines.append('%s: main baseline=%d constructed=%d total=%d; index baseline=%d '
                 'constructed=%d total=%d; entries=%d'
                 % (label, bm, cm, bm + cm, bi, ci, bi + ci, bm + cm + bi + ci))
    if bm < 2:
        ok = False
with open(os.path.join(root, 'oracle-denominator.txt'), 'w', encoding='utf-8') as handle:
    handle.write('\n'.join(lines) + '\n')
sys.exit(0 if ok else 1)
PY
DENOM_RC=$?
SAME_DENOM=1
[ "$DENOM_RC" -eq 0 ] || SAME_DENOM=0

CHECKS_OK=0
if grep -q '^RESULT: PASS' "$JAVA_DIR/checks.txt" 2>/dev/null \
	&& grep -q '^RESULT: PASS' "$NATIVE_DIR/checks.txt" 2>/dev/null; then
	CHECKS_OK=1
fi
VERIFY_ZEROS=$(grep -h '^verify-exit: ' "$JAVA_DIR/verify.txt" "$NATIVE_DIR/verify.txt" \
	| grep -c 'main=0 index=0' || true)
FALLBACK_JAVA=$(grep -hE '^stage-b: WIRING stage=B globals ' "$JAVA_DIR/wiring-counts.txt" \
	| sed -E 's/.*fallbackWarnings=([0-9]+).*/\1/')
FALLBACK_NATIVE=$(grep -hE '^stage-b: WIRING stage=B globals ' "$NATIVE_DIR/wiring-counts.txt" \
	| sed -E 's/.*fallbackWarnings=([0-9]+).*/\1/')
REFUSE_JAVA=$(grep -c . "$JAVA_DIR/refuse-lines.txt" || true)
REFUSE_NATIVE=$(grep -c . "$NATIVE_DIR/refuse-lines.txt" || true)
REFUSE_CHECK_JAVA=$(grep -h '^CHECK refusals-match-declaration' "$JAVA_DIR/checks.txt" \
	| sed -E 's/^CHECK refusals-match-declaration //')
REFUSE_CHECK_NATIVE=$(grep -h '^CHECK refusals-match-declaration' "$NATIVE_DIR/checks.txt" \
	| sed -E 's/^CHECK refusals-match-declaration //')

{
	echo "# LS-7 M2 write leg（References 域，产品零改动）"
	echo
	echo "tag: $TAG"
	echo "program: $PROGRAM"
	echo "source-db-sha256: $SRC_SHA"
	echo "dll-sha256: $DLL_SHA"
	echo "legs: java=<switches off> native=<ghidra.db.nativeReferenceRowCodec.enabled=true>"
	echo "source-rows: FROM REFS=$SRC_FROM TO REFS=$SRC_TO（取自未改动的源库）"
	echo
	echo "| 判据（§4.4.1） | 结果 |"
	echo "|---|---|"
	echo "| 1 主表 + 大列表 digest 两腿逐字节同 | main=$([ "$SAME_MAIN" = 1 ] && echo MATCH || echo DIFF)；index=$([ "$SAME_INDEX" = 1 ] && echo MATCH || echo DIFF)；表集=$([ "$SAME_TABLES" = 1 ] && echo MATCH || echo DIFF) |"
	echo "| 2 native 腿 nativeDecodes > 0 | $(grep -h '^CHECK native-decodes-positive' "$NATIVE_DIR/checks.txt" | sed -E 's/^CHECK native-decodes-positive //') |"
	echo "| 3 rowWrites/rowDeletes == manifest 期望（逐操作 + 合计） | $(grep -hE '^CHECK (step-|total-)' "$JAVA_DIR/checks.txt" "$NATIVE_DIR/checks.txt" | grep -c ' PASS ' || true) 项 PASS / $(grep -hE '^CHECK (step-|total-)' "$JAVA_DIR/checks.txt" "$NATIVE_DIR/checks.txt" | grep -c ' FAIL ' || true) 项 FAIL |"
	echo "| 4 写后逐表 count == manifest 声明（两路对） | $(grep -h '^CHECK count-' "$JAVA_DIR/checks.txt" "$NATIVE_DIR/checks.txt" | grep -c ' PASS ' || true) 项 PASS / $(grep -h '^CHECK count-' "$JAVA_DIR/checks.txt" "$NATIVE_DIR/checks.txt" | grep -c ' FAIL ' || true) 项 FAIL |"
	echo "| 5 writeRefused/deleteRefused == 期望 且 REFUSE 行双写 | java: $REFUSE_CHECK_JAVA；native: $REFUSE_CHECK_NATIVE |"
	echo "| 6 每腿 main/index 两次 dbdump --verify exit 0 | $VERIFY_ZEROS/2 腿 |"
	echo "| 7 fallbackWarnings = 0 | java=$FALLBACK_JAVA（结构性 0，不作证据）；native=$FALLBACK_NATIVE |"
	echo "| 8 非退化分母（M1 基线 + 构造新增，分列） | $(grep -hE '^(java|native): ' "$ROOT/oracle-denominator.txt" | tr '\n' ' ') |"
	echo
	echo "switch-off self-proof: $(grep -h '^stage-a: ZERO' "$JAVA_DIR/wiring-counts.txt" "$NATIVE_DIR/wiring-counts.txt" | tr '\n' ' ')"
	echo "java-leg counters: $(grep -h '^stage-b: WIRING stage=B switch=' "$JAVA_DIR/wiring-counts.txt" | sed -E 's/.*counters //')"
	echo "native-leg counters: $(grep -h '^stage-b: WIRING stage=B switch=' "$NATIVE_DIR/wiring-counts.txt" | sed -E 's/.*counters //')"
	echo "probe invariants: $([ "$SAME_INV" = 1 ] && echo "MATCH lines=$(grep -c . "$ROOT/java-invariants-cmp.txt" || true)" || echo DIFF)"
	echo "REFUSE lines: java=$REFUSE_JAVA native=$REFUSE_NATIVE（期望 0，两处都写：stage 日志 + invariants.txt）"
	echo "non-degradation: not-run-by-this-script（:DB:test / :SoftwareModeling:test 由 CI 另跑，片设计 §7.2）"
	echo
	echo "RESULT: $([ "$SAME_MAIN" = 1 ] && [ "$SAME_INDEX" = 1 ] && [ "$SAME_TABLES" = 1 ] && [ "$SAME_INV" = 1 ] && [ "$SAME_DENOM" = 1 ] && [ "$CHECKS_OK" = 1 ] && [ "$VERIFY_ZEROS" = 2 ] && echo PASS || echo FAIL)"
} >"$ROOT/report.md"

cat "$ROOT/report.md"

[ "$CHECKS_OK" = 1 ] || fatal "a declared expectation failed; see $JAVA_DIR/checks.txt and $NATIVE_DIR/checks.txt"
[ "$SAME_MAIN" = 1 ] || fatal "cross-leg main digests differ (see $ROOT/main-digest-diff.txt)"
[ "$SAME_INDEX" = 1 ] || fatal "cross-leg #0 digests differ (see $ROOT/index-digest-diff.txt)"
[ "$SAME_TABLES" = 1 ] || fatal "the two legs do not register the same dynamic tables (see $ROOT/table-set-diff.txt)"
[ "$SAME_INV" = 1 ] || fatal "sentinel shape counts differ (see $ROOT/invariants-diff.txt)"
[ "$SAME_DENOM" = 1 ] || fatal "oracle denominators are incomplete (see $ROOT/oracle-denominator.txt)"
[ "$VERIFY_ZEROS" = 2 ] || fatal "dbdump --verify did not exit 0 on every oracle (see $ROOT/*/verify.txt)"
echo "LS7-M2-TOOLS: PASS tag=$TAG (both legs identical; declared counts/deletes match; four verifies exit 0)"
