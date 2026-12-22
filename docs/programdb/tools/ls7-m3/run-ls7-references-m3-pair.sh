#!/usr/bin/env bash
# LS-7 M3 exit pair (per corpus): clean-build reconciliation, constructed-payload
# digest diff pair, cross-engine reopen, table-count reconciliation, no-JVM
# four-layer digest, full-database masked rows. Non-degradation is a separate
# script (run-ls7-m3-nondegradation.sh).
#
# Criteria as ruled in design §4.5 (2026-12-23, docs-only supplement):
#   1. row equivalence + cross-engine: each leg writes its own store with the M2
#      payload, then `FROM REFS` / `TO REFS` / every dynamic main table and every
#      `<dynamic>#0` digest (count/keyfnv/bodyfnv) is byte-identical across legA
#      (Java write) and legB (kernel write). Each leg's own store is then reopened
#      read-only with BOTH row switches OFF (C7 globals stay on) and the main /
#      index digests must match line for line, with the .gbf sha256 unchanged.
#      The five-entry read trace is compared the same way (LEG line and the derived
#      TRACE-FNV line excluded; the FNV is recomputed line by line).
#   2. zero-row / absent fallback + table count: the table set comes from
#      `dbdump --list` (never a hard-coded count). Both legs must list the same
#      number of tables; every Java oracle table must appear with rows= equal to
#      its count=; every dynamic main table and its `#0` sibling must appear with
#      equal row counts. A table that is absent is recorded ABSENT, never folded
#      into count=0.
#   3. no-JVM read: one `dbdump --verify` on main and one on index per leg, both
#      exit 0. The criterion is the four digest layers (table count / row count /
#      key / body), never a whole-file sha or a fixed `bytes` (DA218).
#   4. full-database masked rows: `MASKED-IDENTICAL` under the DA186 Q4=a mask set,
#      reused verbatim from `docs/programdb/tools/ls8-m3/full_db_mask_compare.py`
#      (never copied, never widened). The negative-key table
#      `FromBigRefList_fffffffffffffffe` must be inside the compared set.
#   5. non-degradation: run-ls7-m3-nondegradation.sh, not in this script.
#
# Leg shape (design §4.5): both legs keep `ghidra.db.nativeBufferMgr.enabled`,
# `ghidra.db.nativeManaged.enabled`, `ghidra.db.nativeTable.enabled` = true --
# C7 removed the Java memory runtime, so `nativeMem.enabled=false` throws
# `T1: compatibility mode removed` at construction (MemoryMapDBBase:258-263).
# The only leg delta is `nativeReferenceRowCodec` + `nativeL2IndexRow`.
#
# Clean-build reconciliation (design §4.5, precondition): the DLL handed to both
# legs must be the one the DB module was built against -- its sha256 must equal
# `ghidra.native.kernel.sha256` inside `ghidra_native_build.properties` in
# DB.jar. A stale jar silently disables the native backend (build-id guard), so
# a mismatch is fatal, not a warning.
#
# Contract traps kept from ls6-m3 / ls7-m1 / ls7-m2:
#   * strip the trailing whitespace, then the `INFO  <Script>.java> ` prefix,
#     then the ` (GhidraScript)` suffix; never grep `^DIGEST ` before stripping,
#   * no program.save() inside a script (headless owns the writable pass),
#   * oracle header fields carry key=value tokens only, no spaces,
#   * a missing table is recorded ABSENT, never folded into count=0,
#   * `X#0` is not fetched with `getTable(name + "#0")` (it is always null): the
#     Java side reads indexes through `getIndexedColumns()` + `indexIterator(0)`
#     (`TableRawDigest.java`), the Rust side labels them `X#0` in `--list`,
#   * no `key >= 0` guard anywhere; the negative key is compared as a table-name
#     string, never as a signed number,
#   * one boolean per criterion; no variable feeds two check rows.
#
# Usage:
#   TAG=<npp|node> SOURCE_PROJECT=... PROGRAM=... EVIDENCE=... HEADLESS=... \
#   DBDUMP=... DLL=... ./run-ls7-references-m3-pair.sh
#   EVIDENCE is the per-corpus root (`.../<YYYYMMDD>-m3`); this script writes
#   `legA-$TAG` (java) and `legB-$TAG` (native) under it, so two corpora share it.
#   Optional: SCRIPTS (default ../ls7-m2), PROBE_SCRIPTS (default ../ls7-m1),
#   TABLE_SCRIPTS (default <repo>/Ghidra/Framework/DB/ghidra_scripts),
#   DB_JAR (default <repo>/Ghidra/Framework/DB/build/libs/DB.jar),
#   MASK_TOOL (default ../ls8-m3/full_db_mask_compare.py), PROJECT_NAME (ls7-m1),
#   WORK (build/ls7-m3/$TAG), CORPUS, EXPECT_CORPUS_SHA256.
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
TOOLS=${TOOLS:-$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)}
REPO=${REPO:-$(cd "$TOOLS/../../../.." && pwd)}
SCRIPTS=${SCRIPTS:-$TOOLS/../ls7-m2}
PROBE_SCRIPTS=${PROBE_SCRIPTS:-$TOOLS/../ls7-m1}
TABLE_SCRIPTS=${TABLE_SCRIPTS:-$REPO/Ghidra/Framework/DB/ghidra_scripts}
DB_JAR=${DB_JAR:-$REPO/Ghidra/Framework/DB/build/libs/DB.jar}
MASK_TOOL=${MASK_TOOL:-$TOOLS/../ls8-m3/full_db_mask_compare.py}
PROJECT_NAME=${PROJECT_NAME:-ls7-m1}
WORK=${WORK:-$PWD/build/ls7-m3/$TAG}
CORPUS=${CORPUS:-}
EXPECT_CORPUS_SHA256=${EXPECT_CORPUS_SHA256:-}

MAIN_ANCHORS=("FROM REFS" "TO REFS")
NEG_TABLE="FromBigRefList_fffffffffffffffe"
ROOT="$EVIDENCE"
LEG_A="$ROOT/legA-$TAG"
LEG_B="$ROOT/legB-$TAG"
JAVA_DB=""
NATIVE_DB=""
JAVA_SHA=""
NATIVE_SHA=""
JAR_KERNEL_SHA=""

fatal() { echo "LS7-M3: FAIL $*" >&2; exit 1; }

# ---------------------------------------------------------------- 0) preflight
missing=()
for item in TAG SOURCE_PROJECT PROGRAM EVIDENCE HEADLESS DBDUMP DLL; do
	eval "value=\${$item:-}"
	if [ -z "$value" ]; then
		missing+=("$item（未设置）")
		continue
	fi
	case $item in
		HEADLESS|DBDUMP) [ -x "$value" ] || missing+=("$value（不可执行）") ;;
		DLL) [ -f "$value" ] || missing+=("$value（共享库不存在）") ;;
		SOURCE_PROJECT) [ -d "$value" ] || missing+=("$value（工程目录不存在）") ;;
	esac
done
[ -f "$SCRIPTS/ReferencesWritePayload.java" ] || missing+=("$SCRIPTS/ReferencesWritePayload.java（M2 写腿探针）")
[ -f "$PROBE_SCRIPTS/ReferencesInvariantProbe.java" ] || missing+=("$PROBE_SCRIPTS/ReferencesInvariantProbe.java（M1 探针）")
[ -f "$PROBE_SCRIPTS/ReferencesReadTrace.java" ] || missing+=("$PROBE_SCRIPTS/ReferencesReadTrace.java（M1 trace）")
for script in TableDigest.java TableRawDigest.java; do
	[ -f "$TABLE_SCRIPTS/$script" ] || missing+=("$TABLE_SCRIPTS/$script（Ghidra/Framework/DB/ghidra_scripts）")
done
[ -f "$MASK_TOOL" ] || missing+=("$MASK_TOOL（LS-8 掩码比对，本片条目沿用不扩）")
[ -f "$DB_JAR" ] || missing+=("$DB_JAR（DB.jar；干净同源构建对账需要它）")
command -v python3 >/dev/null 2>&1 || missing+=("python3（掩码比对与 source-hashes）")
if [ "${#missing[@]}" -ne 0 ]; then
	echo "LS7-M3: BLOCKED env-gap" >&2
	for item in "${missing[@]}"; do echo "  missing: $item" >&2; done
	exit 3
fi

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

script_path_all() {
	local list="$SCRIPTS"
	[ "$TABLE_SCRIPTS" = "$SCRIPTS" ] || list="$list;$TABLE_SCRIPTS"
	[ "$PROBE_SCRIPTS" = "$SCRIPTS" ] || [ "$PROBE_SCRIPTS" = "$TABLE_SCRIPTS" ] \
		|| list="$list;$PROBE_SCRIPTS"
	printf '%s' "$list"
}

set_leg() { # $1=row switches on|off
	local on=$1
	local sw="-Dghidra.db.nativeBufferMgr.enabled=true -Dghidra.db.nativeManaged.enabled=true -Dghidra.db.nativeTable.enabled=true"
	sw="$sw -Dghidra.db.nativeL2IndexRow.enabled=$on -Dghidra.db.nativeReferenceRowCodec.enabled=$on"
	export GHIDRA_JAVA_OPTIONS="-Xmx8g --enable-native-access=ALL-UNNAMED -Dghidra.db.nativeBufferMgr.dll=$DLL -Dghidra.db.nativeManaged.dll=$DLL -Dghidra.db.nativeTable.dll=$DLL -Dghidra.db.native.buffers.dll=$DLL $sw"
	export GHIDRA_HEADLESS_JAVA_OPTIONS="$GHIDRA_JAVA_OPTIONS"
	export GHIDRA_HEADLESS_MAXMEM=8G
}

# Every script line in a headless log carries "INFO  <Script>.java> " in front and
# " (GhidraScript)" behind. Strip the trailing whitespace first, then the prefix,
# then the suffix; nothing below anchors on line start before that.
script_lines() { # $1=log
	sed -E 's/[[:space:]]+$//' "$1" \
		| sed -E 's/^.*\.java> //' \
		| sed -E 's/[[:space:]]+\([A-Za-z]+\)$//'
}

digests() { script_lines "$1" | grep -E '^DIGEST ' || true; }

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

newest_db() { # $1=project-dir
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

token_of() { # $1=file $2=line regex $3=key
	local line
	line=$(grep -E "$2" "$1" | tail -1)
	printf '%s\n' "$line" | tr ' ' '\n' | sed -nE "s/^$3=(.*)$/\1/p" | tail -1
}

# ------------------------------------------------- 1) clean-build reconciliation
# The DLL the legs use must be the one DB.jar was packaged against. A stale jar
# makes the build-id guard disable the backend silently (DA163 / l0-step5 plan),
# which would make a whole run look "native" while Java did the work.
kernel_check() {
	local entry
	entry=$(python3 - "$DB_JAR" <<'PY'
import sys
import zipfile

value = ""
try:
    with zipfile.ZipFile(sys.argv[1]) as archive:
        text = archive.read("ghidra_native_build.properties").decode("utf-8", "replace")
except (KeyError, OSError, zipfile.BadZipFile):
    text = ""
for line in text.splitlines():
    line = line.strip()
    if line.startswith("ghidra.native.kernel.sha256="):
        value = line.split("=", 1)[1].strip()
        break
print(value)
PY
)
	JAR_KERNEL_SHA=${entry:-ABSENT}
	{
		echo "tag: $TAG"
		echo "caliber: DLL sha256 == ghidra.native.kernel.sha256 inside DB.jar / ghidra_native_build.properties"
		echo "dll: $DLL"
		echo "dll-sha256: $DLL_SHA"
		echo "db-jar: $DB_JAR"
		echo "db-jar-entry: ghidra_native_build.properties"
		echo "db-jar-kernel-sha256: $JAR_KERNEL_SHA"
		echo "verdict: $([ "$DLL_SHA" = "$JAR_KERNEL_SHA" ] && echo MATCH || echo MISMATCH)"
	} >"$ROOT/kernel-consistency-$TAG.txt"
	[ "$DLL_SHA" = "$JAR_KERNEL_SHA" ] \
		|| fatal "kernel sha256 mismatch: DLL=$DLL_SHA DB.jar=$JAR_KERNEL_SHA (stale jar or wrong DLL; rebuild :DB:jar after :DB:processResources)"
	echo "LS7-M3: kernel MATCH dll=$DLL_SHA tag=$TAG"
}

# --------------------------------------------------------------- 2) one leg
run_leg() { # $1=leg(A|B) $2=native(true|false) $3=dir
	local leg=$1 native=$2 dir=$3
	rm -rf "$dir" "$WORK/$TAG/$leg"
	mkdir -p "$dir" "$WORK/$TAG/$leg"
	cp -a "$SOURCE_PROJECT/." "$WORK/$TAG/$leg/" || fatal "$leg leg: project copy failed"
	local proj="$WORK/$TAG/$leg"

	set_leg "$native"
	# Writable pass: the M2 payload (stage A switch-off table creation, stage B
	# row writes/deletes, one save at the end of the pass). The script never
	# calls save() and never uses saveAs (design §4.4.4).
	headless "$proj" "$dir/write.log" false \
		-postScript ReferencesWritePayload.java write "$dir" \
		|| fatal "$leg leg: writable payload pass failed (see $dir/write.log)"
	local stage_a stage_b
	stage_a=$(find "$dir" -maxdepth 1 -name '*.stage-a-manifest.txt' | head -1)
	stage_b=$(find "$dir" -maxdepth 1 -name '*.stage-b-manifest.txt' | head -1)
	[ -n "$stage_a" ] || fatal "$leg leg: stage A wrote no manifest"
	[ -n "$stage_b" ] || fatal "$leg leg: stage B wrote no manifest"
	cp "$stage_a" "$dir/stage-a-manifest.txt"
	cp "$stage_b" "$dir/stage-b-manifest.txt"
	grep -q '^RESULT: PASS stage=A' "$dir/stage-a-manifest.txt" \
		|| fatal "$leg leg: stage A did not report RESULT: PASS"
	grep -q '^RESULT: PASS stage=B' "$dir/stage-b-manifest.txt" \
		|| fatal "$leg leg: stage B did not report RESULT: PASS (see $dir/stage-b-manifest.txt)"

	local db db_sha bytes identity
	db=$(newest_db "$proj")
	[ -n "$db" ] || fatal "$leg leg: no .gbf after the writable pass"
	db_sha=$(sha256sum "$db" | cut -d' ' -f1)
	identity=$("$DBDUMP" "$db" --identity 2>/dev/null | tr -d '\r' | tail -1)
	[[ "$identity" =~ ^IDENTITY[[:space:]]+basename=[^[:space:]]+[[:space:]]+bytes=([0-9]+)[[:space:]]+fnv=[0-9a-f]{16}$ ]] \
		|| fatal "$leg leg: dbdump --identity did not report a fingerprint: '$identity'"
	bytes=${BASH_REMATCH[1]}

	# Table set: the only source of dynamic names. A `#0` sibling never runs the
	# prefix classifier again (`^BigRefList_[0-9a-f]+$` cannot match `...#0`).
	"$DBDUMP" "$db" --list >"$dir/table-list.txt" 2>"$dir/dbdump-list.err" \
		|| fatal "$leg leg: dbdump --list failed (see $dir/dbdump-list.err)"
	local dyn=()
	local name
	while IFS= read -r name; do
		[ -n "$name" ] && dyn+=("$name")
	done < <(awk -F'\t' '$1 ~ /^BigRefList_[0-9a-fA-F]+$/ || $1 ~ /^FromBigRefList_[0-9a-fA-F]+$/ {print $1}' \
		"$dir/table-list.txt" | LC_ALL=C sort)
	[ "${#dyn[@]}" -ne 0 ] \
		|| fatal "$leg leg: no BigRefList_*/FromBigRefList_* table after the payload (the constructed payload always registers at least one)"

	local main_names=("${MAIN_ANCHORS[@]}")
	for name in "${dyn[@]}"; do main_names+=("$name"); done
	printf '%s\n' "${main_names[@]}" >"$dir/digest-names.txt"
	printf '%s\n' "${dyn[@]}" >"$dir/index-names.txt"

	# Five-entry read trace (criterion 1 companion: the leg delta is the LEG line).
	rm -f "$dir"/*.references-trace.txt
	headless "$proj" "$dir/trace.log" true \
		-postScript ReferencesReadTrace.java "$dir" "${main_names[@]}" \
		|| fatal "$leg leg: read trace failed (see $dir/trace.log)"
	local trace
	trace=$(find "$dir" -maxdepth 1 -name '*.references-trace.txt' | head -1)
	[ -n "$trace" ] || fatal "$leg leg: read trace produced no file"
	grep -q 'RESULT: PASS' "$trace" \
		|| fatal "$leg leg: ReferencesReadTrace did not report RESULT: PASS (see $trace)"
	cp "$trace" "$dir/read-trace.txt"

	# Sentinel shape counts (NULL pairing, K1/K2, global counters).
	headless "$proj" "$dir/probe.log" true \
		-postScript ReferencesInvariantProbe.java "${main_names[@]}" \
		|| fatal "$leg leg: invariant probe failed (see $dir/probe.log)"
	script_lines "$dir/probe.log" \
		| grep -E '^(COUNTERS|FORM|LEAK|ORPHAN|DYN|DYNFAMILY|K1|K2|RESULT)' \
		>"$dir/invariants.txt" || true
	grep -q 'RESULT: PASS' "$dir/invariants.txt" \
		|| fatal "$leg leg: invariant probe did not report RESULT: PASS (see $dir/invariants.txt)"

	# Main digests (FROM REFS / TO REFS / every dynamic main table).
	headless "$proj" "$dir/digest.log" true -postScript TableDigest.java "${main_names[@]}" \
		|| fatal "$leg leg: main digest failed (see $dir/digest.log)"
	local main_all main_kept main_empty
	main_all=$(digests "$dir/digest.log")
	[ -n "$main_all" ] || fatal "$leg leg: TableDigest produced no DIGEST line"
	printf '%s\n' "$main_all" | grep -qE '^DIGEST FROM REFS count=[1-9]' \
		|| fatal "$leg leg: FROM REFS digest is absent or empty"
	printf '%s\n' "$main_all" | grep -qE '^DIGEST TO REFS count=[1-9]' \
		|| fatal "$leg leg: TO REFS digest is absent or empty"
	if printf '%s\n' "$main_all" | grep -q 'missing=1'; then
		fatal "$leg leg: a table listed by dbdump --list is unreadable on the Java side (recorded ABSENT, never 0)"
	fi
	main_empty=$(printf '%s\n' "$main_all" | grep -c 'count=0 ' || true)
	main_kept=$(printf '%s\n' "$main_all" | grep -v 'count=0 ' || true)
	printf '%s\n' "$main_kept" >"$dir/main-digests.txt"
	for name in "${main_names[@]}"; do
		printf '%s\n' "$main_all" | grep -qE "^DIGEST ${name} count=" \
			|| fatal "$leg leg: no main digest for $name (ABSENT is never dropped silently)"
	done

	# Index siblings: TableRawDigest reads `getIndexedColumns()` + `indexIterator(0)`
	# and labels the line `<table>#<column>`; never `getTable(name + "#0")`.
	headless "$proj" "$dir/index.log" true \
		-postScript TableRawDigest.java storedkeys "${dyn[@]}" \
		|| fatal "$leg leg: index digest failed (see $dir/index.log)"
	script_lines "$dir/index.log" | grep -q 'RESULT: PASS' \
		|| fatal "$leg leg: TableRawDigest did not report RESULT: PASS (see $dir/index.log)"
	local idx_all idx_kept
	idx_all=$(digests "$dir/index.log")
	[ -n "$idx_all" ] || fatal "$leg leg: TableRawDigest produced no DIGEST line"
	printf '%s\n' "$idx_all" >"$dir/index-digests-all.txt"
	idx_kept=$(printf '%s\n' "$idx_all" | grep -v 'count=0 ' || true)
	printf '%s\n' "$idx_kept" >"$dir/index-digests.txt"
	local main_n idx_n
	for name in "${dyn[@]}"; do
		main_n=$(printf '%s\n' "$main_all" | grep -E "^DIGEST ${name} count=" | head -1 \
			| sed -E 's/.*count=([0-9]+).*/\1/')
		idx_n=$(printf '%s\n' "$idx_all" | grep -E "^DIGEST ${name}#[0-9]+ count=" | head -1 \
			| sed -E 's/.*count=([0-9]+).*/\1/')
		[ -n "$main_n" ] || fatal "$leg leg: no main digest for $name"
		[ -n "$idx_n" ] || fatal "$leg leg: no index digest for $name#0 (ABSENT is never folded into 0)"
		[ "$main_n" = "$idx_n" ] \
			|| fatal "$leg leg: $name rows=$main_n but $name#0 rows=$idx_n"
	done

	# No-JVM readback: main + index oracles on the same saved .gbf, Rust decides.
	local rc_main rc_idx
	{
		echo "${identity/IDENTITY /# db } sha256=$db_sha produced=$(date -u +%Y-%m-%dT%H:%M:%SZ) by=run-ls7-references-m3-pair.sh tag=$TAG leg=$leg tables=FROM_REFS,TO_REFS,dynamic=${#dyn[@]}"
		printf '%s\n' "$main_kept"
	} >"$dir/main-oracle.txt"
	"$DBDUMP" "$db" --verify "$dir/main-oracle.txt" >"$dir/main-verify.out" 2>"$dir/main-verify.err"
	rc_main=$?
	{
		echo "${identity/IDENTITY /# db } sha256=$db_sha produced=$(date -u +%Y-%m-%dT%H:%M:%SZ) by=run-ls7-references-m3-pair.sh storedkeys=1 tag=$TAG leg=$leg"
		printf '%s\n' "$idx_kept"
	} >"$dir/rawkey-oracle.txt"
	if [ -n "$idx_kept" ]; then
		"$DBDUMP" "$db" --verify "$dir/rawkey-oracle.txt" >"$dir/index-verify.out" 2>"$dir/index-verify.err"
		rc_idx=$?
	else
		echo "# EMPTY no dynamic index digest in this run（ABSENT，不折算成 0 行）" >>"$dir/rawkey-oracle.txt"
		: >"$dir/index-verify.out"
		: >"$dir/index-verify.err"
		rc_idx=1
	fi

	local counters fallback form_null form_paired form_orphan
	counters=$(grep -E '^COUNTERS ' "$dir/invariants.txt" | tail -1)
	fallback=$(printf '%s\n' "$counters" | tr ' ' '\n' | sed -nE 's/^fallbackWarnings=(.*)$/\1/p' | tail -1)
	form_null=$(grep -hE '^FORM table=FROM_REFS ' "$dir/invariants.txt" | sed -nE 's/.* null=([0-9]+).*/\1/p')
	form_paired=$(grep -hE '^FORM table=FROM_REFS ' "$dir/invariants.txt" | sed -nE 's/.* paired=([0-9]+).*/\1/p')
	form_orphan=$(grep -hE '^FORM table=FROM_REFS ' "$dir/invariants.txt" | sed -nE 's/.* orphanNull=([0-9]+).*/\1/p')

	{
		echo "tag: $TAG"
		echo "leg: $leg native=$native"
		echo "row-switches: nativeReferenceRowCodec=$native nativeL2IndexRow=$native (C7 globals true, design §4.5)"
		echo "source-project: $SOURCE_PROJECT"
		echo "source-db-sha256: $DB_SHA_SOURCE"
		echo "project: $proj"
		echo "database: $db"
		echo "db-sha256: $db_sha"
		echo "db-bytes: $bytes"
		echo "dll-sha256: $DLL_SHA"
		echo "kernel-sha256: $JAR_KERNEL_SHA（DB.jar 内 ghidra.native.kernel.sha256）"
		echo "corpus: ${CORPUS:--} bytes=$CORPUS_BYTES sha256=${CORPUS_SHA:--}"
		echo "tables: ${main_names[*]} (+ <dynamic>#0 index siblings)"
		echo "dynamic: ${#dyn[@]} [${dyn[*]}]"
		echo "rows: from=$(count_of "$main_all" "FROM REFS") to=$(count_of "$main_all" "TO REFS") kept_main=$(printf '%s\n' "$main_kept" | grep -c .) kept_index=$(printf '%s\n' "$idx_kept" | grep -c . || true) empty_main=$main_empty"
		echo "switch: $([ "$native" = true ] && echo true || echo false)"
		echo "counters: $counters"
		echo "form-from: null=${form_null:-ABSENT} paired=${form_paired:-ABSENT} orphanNull=${form_orphan:-ABSENT}"
		echo "oracle: main_kept=$(printf '%s\n' "$main_kept" | grep -c .) index_kept=$(printf '%s\n' "$idx_kept" | grep -c . || true) dropped_main_empty=$main_empty dropped_index_empty=$(printf '%s\n' "$idx_all" | grep -c 'count=0 ' || true)"
		echo "dbdump: $DBDUMP"
		echo "command: $HEADLESS $proj $PROJECT_NAME -process $PROGRAM -noanalysis -scriptPath $(script_path_all)"
		echo "verify-exit: main=$rc_main index=$rc_idx"
		echo "exit: $((rc_main == 0 && rc_idx == 0 ? 0 : 1))"
		echo
		echo '-- main verify stdout --'
		cat "$dir/main-verify.out"
		echo '-- main verify stderr --'
		cat "$dir/main-verify.err"
		echo '-- index verify stdout --'
		cat "$dir/index-verify.out"
		echo '-- index verify stderr --'
		cat "$dir/index-verify.err"
	} >"$dir/verify.txt"

	[ "$rc_main" -eq 0 ] || fatal "$leg leg: main verify failed exit=$rc_main (see $dir/verify.txt)"
	[ "$rc_idx" -eq 0 ] || fatal "$leg leg: index verify failed exit=$rc_idx (see $dir/verify.txt)"

	python3 - "$leg" "$TAG" "$db" "$bytes" "$db_sha" "$DLL_SHA" "$JAR_KERNEL_SHA" \
		"$dir/table-list.txt" "$dir/main-oracle.txt" "$dir/rawkey-oracle.txt" \
		>"$dir/store-manifest.json" <<'PY'
import json
import sys

leg, tag, db, size, sha, dll, kernel, listing, main_oracle, index_oracle = sys.argv[1:11]
tables = []
with open(listing, encoding="utf-8", errors="replace") as handle:
    for line in handle:
        line = line.rstrip("\n")
        if not line:
            continue
        parts = line.split("\t")
        entry = {"name": parts[0]}
        for field in parts[1:]:
            if "=" in field:
                key, value = field.split("=", 1)
                entry[key] = value
        tables.append(entry)


def digest_names(path):
    names = []
    with open(path, encoding="utf-8", errors="replace") as handle:
        for line in handle:
            if line.startswith("DIGEST "):
                names.append(line[7:].split(" count=", 1)[0])
    return names


json.dump({
    "tag": tag,
    "leg": leg,
    "database": db,
    "bytes": int(size),
    "sha256": sha,
    "dllSha256": dll,
    "kernelSha256": kernel,
    "tableCount": len(tables),
    "tables": tables,
    "mainOracle": digest_names(main_oracle),
    "indexOracle": digest_names(index_oracle),
    "note": "whole-file sha256 pairs this run only; it is not a criterion (DA218)",
}, sys.stdout, indent=2, sort_keys=True)
print()
PY

	{
		echo "HEADLESS=$HEADLESS"
		echo "DBDUMP=$DBDUMP"
		echo "DLL=$DLL"
		echo "DB_JAR=$DB_JAR"
		echo "SCRIPTS=$SCRIPTS"
		echo "PROBE_SCRIPTS=$PROBE_SCRIPTS"
		echo "TABLE_SCRIPTS=$TABLE_SCRIPTS"
		echo "MASK_TOOL=$MASK_TOOL"
		echo "GHIDRA_JAVA_OPTIONS=$GHIDRA_JAVA_OPTIONS"
		echo "write: $HEADLESS $proj $PROJECT_NAME -process $PROGRAM -noanalysis -scriptPath $(script_path_all) -postScript ReferencesWritePayload.java write $dir"
		echo "trace: $HEADLESS $proj $PROJECT_NAME -process $PROGRAM -noanalysis -readOnly -scriptPath $(script_path_all) -postScript ReferencesReadTrace.java $dir ${main_names[*]}"
		echo "probe: $HEADLESS $proj $PROJECT_NAME -process $PROGRAM -noanalysis -readOnly -scriptPath $(script_path_all) -postScript ReferencesInvariantProbe.java ${main_names[*]}"
		echo "digest: $HEADLESS $proj $PROJECT_NAME -process $PROGRAM -noanalysis -readOnly -scriptPath $(script_path_all) -postScript TableDigest.java ${main_names[*]}"
		echo "index: $HEADLESS $proj $PROJECT_NAME -process $PROGRAM -noanalysis -readOnly -scriptPath $(script_path_all) -postScript TableRawDigest.java storedkeys ${dyn[*]}"
		echo "verify-main: $DBDUMP $db --verify $dir/main-oracle.txt"
		echo "verify-index: $DBDUMP $db --verify $dir/rawkey-oracle.txt"
	} >"$dir/$leg.log.cmd"

	if [ "$native" = true ]; then
		NATIVE_DB=$db
		NATIVE_SHA=$db_sha
	else
		JAVA_DB=$db
		JAVA_SHA=$db_sha
	fi
	echo "LS7-M3: leg=$leg tag=$TAG dynamic=${#dyn[@]} main_verify=0 index_verify=0 db_sha=$db_sha"
}

# --------------------------------------------- 3) cross-engine reopen per leg
# Criterion 1, design §4.5: the same saved .gbf is reopened read-only with both
# row switches OFF (C7 globals stay on); the Java read must reproduce the digest
# lines the leg wrote, and the file must not change.
cross_engine() { # $1=leg(A|B)
	local leg=$1 dir proj db before
	if [ "$leg" = A ]; then
		dir="$LEG_A"; proj="$WORK/$TAG/A"; db="$JAVA_DB"; before="$JAVA_SHA"
	else
		dir="$LEG_B"; proj="$WORK/$TAG/B"; db="$NATIVE_DB"; before="$NATIVE_SHA"
	fi
	local names=() dyns=()
	mapfile -t names <"$dir/digest-names.txt"
	mapfile -t dyns <"$dir/index-names.txt"
	set_leg false
	headless "$proj" "$dir/$leg-reopen.log" true -postScript TableDigest.java "${names[@]}" \
		|| fatal "reopen($leg): main digest failed (see $dir/$leg-reopen.log)"
	headless "$proj" "$dir/$leg-reopen-index.log" true \
		-postScript TableRawDigest.java storedkeys "${dyns[@]}" \
		|| fatal "reopen($leg): index digest failed (see $dir/$leg-reopen-index.log)"
	script_lines "$dir/$leg-reopen-index.log" | grep -q 'RESULT: PASS' \
		|| fatal "reopen($leg): TableRawDigest did not report RESULT: PASS"
	digests "$dir/$leg-reopen.log" | grep -v 'count=0 ' >"$dir/reopen-main-digests.txt" || true
	digests "$dir/$leg-reopen-index.log" | grep -v 'count=0 ' >"$dir/reopen-index-digests.txt" || true
	[ -s "$dir/reopen-main-digests.txt" ] || fatal "reopen($leg): no main digest"
	[ -s "$dir/reopen-index-digests.txt" ] || fatal "reopen($leg): no index digest"
	local after same_main=0 same_index=0
	after=$(sha256sum "$db" | cut -d' ' -f1)
	cmp -s <(sort "$dir/main-digests.txt") <(sort "$dir/reopen-main-digests.txt") && same_main=1
	cmp -s <(sort "$dir/index-digests.txt") <(sort "$dir/reopen-index-digests.txt") && same_index=1
	{
		echo "tag: $TAG"
		echo "leg: $leg"
		echo "caliber: reopen read-only on the same .gbf with nativeReferenceRowCodec=false nativeL2IndexRow=false"
		echo "globals: nativeBufferMgr/nativeManaged/nativeTable = true (C7; design §4.5)"
		echo "database: $db"
		echo "db-sha256-before: $before"
		echo "db-sha256-after: $after"
		echo "main-digest: $([ "$same_main" = 1 ] && echo MATCH || echo DIFF)"
		echo "index-digest: $([ "$same_index" = 1 ] && echo MATCH || echo DIFF)"
	} >"$ROOT/cross-engine-leg$leg-$TAG.txt"
	[ "$after" = "$before" ] || fatal "reopen($leg) changed the database ($before -> $after)"
	[ "$same_main" = 1 ] || fatal "cross-engine($leg): main digests differ after reopening with row switches off"
	[ "$same_index" = 1 ] || fatal "cross-engine($leg): index digests differ after reopening with row switches off"
	if [ "$leg" = A ]; then
		CE_MAIN_A=$same_main; CE_INDEX_A=$same_index; CE_SHA_A=1
	else
		CE_MAIN_B=$same_main; CE_INDEX_B=$same_index; CE_SHA_B=1
	fi
	echo "LS7-M3: cross-engine $leg MATCH tag=$TAG"
}

# ------------------------------------------------ 4) table count reconciliation
# Criterion 2: `dbdump --verify` cannot carry the table-count layer (its oracle
# parser rejects count=0 / missing=1), so the layer is reconciled from `--list`.
table_count() {
	"$DBDUMP" "$JAVA_DB" --list >"$ROOT/list-legA-$TAG.txt" 2>/dev/null \
		|| fatal "dbdump --list failed on legA"
	"$DBDUMP" "$NATIVE_DB" --list >"$ROOT/list-legB-$TAG.txt" 2>/dev/null \
		|| fatal "dbdump --list failed on legB"
	: >"$ROOT/table-count-$TAG.txt"
	local a b
	a=$(list_tables "$ROOT/list-legA-$TAG.txt")
	b=$(list_tables "$ROOT/list-legB-$TAG.txt")
	SAME_TABLE_COUNT=0
	[ "$a" = "$b" ] && SAME_TABLE_COUNT=1

	TABLE_ROWS_OK=1
	DYN_IDX_OK=1
	local leg dir list line name count listed
	for leg in A B; do
		if [ "$leg" = A ]; then dir="$LEG_A"; else dir="$LEG_B"; fi
		if [ "$leg" = A ]; then list="$ROOT/list-legA-$TAG.txt"; else list="$ROOT/list-legB-$TAG.txt"; fi
		while IFS= read -r line; do
			[ -n "$line" ] || continue
			name=${line#DIGEST }
			name=${name%% count=*}
			count=$(printf '%s\n' "$line" | sed -E 's/.*count=([0-9]+).*/\1/')
			listed=$(list_field "$list" "$name" rows)
			verdict=MATCH
			[ "$listed" = "$count" ] || { verdict=DIFF; TABLE_ROWS_OK=0; }
			echo "leg$leg: $name oracle=$count list=${listed:-ABSENT} $verdict" >>"$ROOT/table-count-$TAG.txt"
		done < <(cat "$dir/main-digests.txt" "$dir/index-digests.txt")
		# every dynamic main table and its `#0` sibling must be registered, with equal rows
		while IFS= read -r name; do
			[ -n "$name" ] || continue
			local main_rows idx_rows idx_state
			main_rows=$(list_field "$list" "$name" rows)
			idx_rows=$(list_field "$list" "$name#0" rows)
			idx_state=MATCH
			if ! list_has "$list" "$name#0"; then
				idx_state=ABSENT
				DYN_IDX_OK=0
			elif [ "$main_rows" != "$idx_rows" ]; then
				idx_state=DIFF
				DYN_IDX_OK=0
			fi
			echo "leg$leg: $name#0 main=$main_rows index=${idx_rows:-ABSENT} $idx_state" >>"$ROOT/table-count-$TAG.txt"
		done < <(awk -F'\t' '$1 ~ /^BigRefList_[0-9a-fA-F]+$/ || $1 ~ /^FromBigRefList_[0-9a-fA-F]+$/ {print $1}' "$list" \
			| LC_ALL=C sort)
	done

	# Negative key table must be registered on both legs (the payload builds it).
	NEG_PRESENT=1
	for leg in A B; do
		if [ "$leg" = A ]; then list="$ROOT/list-legA-$TAG.txt"; else list="$ROOT/list-legB-$TAG.txt"; fi
		if list_has "$list" "$NEG_TABLE"; then
			echo "leg$leg: $NEG_TABLE rows=$(list_field "$list" "$NEG_TABLE" rows) PRESENT" >>"$ROOT/table-count-$TAG.txt"
		else
			echo "leg$leg: $NEG_TABLE ABSENT（负键表未登记，掩码范围无法成立）" >>"$ROOT/table-count-$TAG.txt"
			NEG_PRESENT=0
		fi
	done

	{
		echo "tag: $TAG"
		echo "caliber: dbdump --list（表数/行数对账；--verify 的 oracle 拒 count=0/missing=1）"
		echo "tables: legA=$a legB=$b"
		echo "table-count: $([ "$SAME_TABLE_COUNT" = 1 ] && echo MATCH || echo DIFF)"
		echo "rows-vs-oracle: $([ "$TABLE_ROWS_OK" = 1 ] && echo MATCH || echo DIFF)"
		echo "dynamic-index-parity: $([ "$DYN_IDX_OK" = 1 ] && echo MATCH || echo DIFF)"
		echo "negative-key-table: $([ "$NEG_PRESENT" = 1 ] && echo PRESENT || echo ABSENT)"
	} >"$ROOT/table-count-summary-$TAG.txt"
	[ "$SAME_TABLE_COUNT" = 1 ] || fatal "table count differs across legs (legA=$a legB=$b)"
	[ "$TABLE_ROWS_OK" = 1 ] || fatal "an oracle table's count differs from dbdump --list rows (see $ROOT/table-count-$TAG.txt)"
	[ "$DYN_IDX_OK" = 1 ] || fatal "a dynamic table's #0 sibling is absent or has a different row count"
	[ "$NEG_PRESENT" = 1 ] || fatal "the negative-key table $NEG_TABLE is not registered on both legs"
	echo "LS7-M3: table-count MATCH tag=$TAG tables=$a dynamic-index MATCH"
}

# ------------------------------------------------------------------- helpers
form_ok() { # $1=invariants file -> 1 when NULL rows are all paired
	awk '/^FORM / {
		present = 1; nulls = -1; paired = -1; orphan = -1; leaked = -1
		for (i = 2; i <= NF; i++) {
			split($i, a, "=")
			if (a[1] == "present") present = a[2]
			else if (a[1] == "null") nulls = a[2]
			else if (a[1] == "paired") paired = a[2]
			else if (a[1] == "orphanNull") orphan = a[2]
			else if (a[1] == "leaked") leaked = a[2]
		}
		if (present == 1 && (orphan != 0 || leaked != 0 || nulls != paired)) bad = 1
	}
	END { exit(bad ? 1 : 0) }' "$1"
}

dyn_ok() { # $1=invariants file -> 1 when every DYN line has orphan=0
	awk '/^DYN / {
		orphan = -1
		for (i = 2; i <= NF; i++) {
			split($i, a, "=")
			if (a[1] == "orphan") orphan = a[2]
		}
		if (orphan != 0) bad = 1
	}
	END { exit(bad ? 1 : 0) }' "$1"
}

# --------------------------------------------------------- main sequence
DBDIR="$SOURCE_PROJECT/$PROJECT_NAME.rep/idata/00/~00000000.db"
[ -d "$DBDIR" ] || fatal "saved database directory missing: $DBDIR"
SRC_DB=$(find "$DBDIR" -maxdepth 1 -name '*.gbf' -printf '%T@ %p\n' 2>/dev/null | sort -n | tail -1 | cut -d' ' -f2-)
[ -n "$SRC_DB" ] || fatal "no .gbf under $DBDIR"
DB_SHA_SOURCE=$(sha256sum "$SRC_DB" | cut -d' ' -f1)
"$DBDUMP" "$SRC_DB" --list >"$ROOT/list-source-$TAG.txt" 2>/dev/null \
	|| fatal "dbdump --list failed on the source database"

kernel_check
run_leg A false "$LEG_A"
run_leg B true "$LEG_B"
cross_engine A
cross_engine B

# --- criterion 1: digest diff pair (main + index) ---------------------------
SAME_MAIN=0
SAME_INDEX=0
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

# --- criterion 1 companion: read trace (LEG + derived TRACE-FNV excluded) ----
tail -n +2 "$LEG_A/read-trace.txt" >"$ROOT/legA-trace-body-$TAG.txt"
tail -n +2 "$LEG_B/read-trace.txt" >"$ROOT/legB-trace-body-$TAG.txt"
grep -v '^TRACE-FNV ' "$ROOT/legA-trace-body-$TAG.txt" >"$ROOT/legA-trace-cmp-$TAG.txt" || true
grep -v '^TRACE-FNV ' "$ROOT/legB-trace-body-$TAG.txt" >"$ROOT/legB-trace-cmp-$TAG.txt" || true
TRACE_A_LINES=$(grep -c . "$ROOT/legA-trace-cmp-$TAG.txt" || true)
TRACE_B_LINES=$(grep -c . "$ROOT/legB-trace-cmp-$TAG.txt" || true)
SAME_TRACE=0
if cmp -s "$ROOT/legA-trace-cmp-$TAG.txt" "$ROOT/legB-trace-cmp-$TAG.txt"; then
	echo "read-trace: MATCH lines legA=$TRACE_A_LINES legB=$TRACE_B_LINES (LEG/TRACE-FNV excluded)" \
		>"$ROOT/read-trace-diff-$TAG.txt"
	SAME_TRACE=1
else
	diff -u "$ROOT/legA-trace-cmp-$TAG.txt" "$ROOT/legB-trace-cmp-$TAG.txt" \
		>"$ROOT/read-trace-diff-$TAG.txt" || true
fi

python3 - "$LEG_A/read-trace.txt" "$LEG_B/read-trace.txt" >"$ROOT/trace-fnv-$TAG.txt" <<'PY'
import sys

FNV_OFFSET = 0xcbf29ce484222325
FNV_PRIME = 0x100000001b3
MASK = 0xffffffffffffffff


def fnv(state, text):
    for byte in text.encode("utf-8"):
        state = ((state ^ byte) * FNV_PRIME) & MASK
    return ((state ^ 0x0a) * FNV_PRIME) & MASK


def scan(path):
    printed = None
    no_derived = FNV_OFFSET
    data_only = FNV_OFFSET
    rows = 0
    with open(path, encoding="utf-8", newline="\n") as handle:
        for raw in handle:
            line = raw[:-1] if raw.endswith("\n") else raw
            rows += 1
            if line.startswith("TRACE-FNV "):
                printed = line.split(" ", 1)[1].strip()
                continue
            if line.startswith("RESULT"):
                continue
            no_derived = fnv(no_derived, line)
            if not line.startswith("LEG"):
                data_only = fnv(data_only, line)
    return printed, no_derived, data_only, rows


results = {}
for leg, path in (("legA", sys.argv[1]), ("legB", sys.argv[2])):
    printed, no_derived, data_only, rows = scan(path)
    results[leg] = (printed, no_derived, data_only, rows)
    print("TRACE-FNV %s lines=%d printed=%s no_derived=%016x data_only=%016x"
          % (leg, rows, printed, no_derived, data_only))

ok = True
for leg, (printed, no_derived, data_only, _rows) in results.items():
    if printed is None:
        print("TRACE-FNV %s ERROR no TRACE-FNV line" % leg)
        ok = False
    elif printed not in ("%016x" % no_derived, "%016x" % data_only):
        print("TRACE-FNV %s ERROR printed value is not reproduced by the recomputation" % leg)
        ok = False

if results["legA"][2] == results["legB"][2]:
    print("TRACE-FNV data-only MATCH fnv=%016x" % results["legA"][2])
else:
    print("TRACE-FNV data-only DIFF legA=%016x legB=%016x"
          % (results["legA"][2], results["legB"][2]))
    ok = False

sys.exit(0 if ok else 1)
PY
FNV_RC=$?
SAME_FNV=0
[ "$FNV_RC" -eq 0 ] && SAME_FNV=1
cat "$ROOT/trace-fnv-$TAG.txt"

# --- invariants: shape counts compared, counters leg-attributed --------------
grep -vE '^(COUNTERS|RESULT)' "$LEG_A/invariants.txt" >"$ROOT/legA-invariants-cmp-$TAG.txt" || true
grep -vE '^(COUNTERS|RESULT)' "$LEG_B/invariants.txt" >"$ROOT/legB-invariants-cmp-$TAG.txt" || true
SAME_FORM=0
if cmp -s "$ROOT/legA-invariants-cmp-$TAG.txt" "$ROOT/legB-invariants-cmp-$TAG.txt"; then
	echo "invariants: MATCH lines=$(grep -c . "$ROOT/legA-invariants-cmp-$TAG.txt" || true)" \
		>"$ROOT/invariants-diff-$TAG.txt"
	SAME_FORM=1
else
	diff -u "$ROOT/legA-invariants-cmp-$TAG.txt" "$ROOT/legB-invariants-cmp-$TAG.txt" \
		>"$ROOT/invariants-diff-$TAG.txt" || true
fi

NULLPAIR_OK=1
form_ok "$LEG_A/invariants.txt" || NULLPAIR_OK=0
form_ok "$LEG_B/invariants.txt" || NULLPAIR_OK=0
dyn_ok "$LEG_A/invariants.txt" || NULLPAIR_OK=0
dyn_ok "$LEG_B/invariants.txt" || NULLPAIR_OK=0

FALLBACK_OK=1
for dir in "$LEG_A" "$LEG_B"; do
	value=$(grep -hE '^COUNTERS ' "$dir/invariants.txt" | tail -1 \
		| tr ' ' '\n' | sed -nE 's/^fallbackWarnings=(.*)$/\1/p' | tail -1)
	[ "$value" = "0" ] || FALLBACK_OK=0
done

table_count

# --- criterion 4: full-database masked rows (DA186 Q4=a, 7 groups) ----------
MASK_OUT="$ROOT/full-db-mask-$TAG.txt"
MASK_RC=0
python3 "$MASK_TOOL" --dbdump "$DBDUMP" --java "$JAVA_DB" --native "$NATIVE_DB" \
	--out "$MASK_OUT" || MASK_RC=$?
MASK_RESULT=$(grep -E '^RESULT: ' "$MASK_OUT" 2>/dev/null | tail -1 || true)
[ -n "$MASK_RESULT" ] || MASK_RESULT="RESULT: MISSING"
MASK_RESULT=${MASK_RESULT#RESULT: }
SAME_FULLDB=0
[ "$MASK_RC" -eq 0 ] && SAME_FULLDB=1

# The negative-key table must be inside the compared set, not skipped by
# enumeration (mask tool skips nothing silently, but a missing list entry would
# make the claim vacuous).
NEG_IN_MASK=0
if [ "$NEG_PRESENT" = 1 ] \
	&& grep -qE "^TABLE ${NEG_TABLE} |^EMPTY +${NEG_TABLE}$" "$MASK_OUT" 2>/dev/null \
	&& ! grep -qE "^(ONLY-JAVA|ONLY-NATIVE) +${NEG_TABLE}$" "$MASK_OUT" 2>/dev/null; then
	NEG_IN_MASK=1
fi
{
	echo "negative-key-table: $NEG_TABLE"
	echo "in-list: $([ "$NEG_PRESENT" = 1 ] && echo both-legs || echo missing)"
	echo "in-mask-scope: $([ "$NEG_IN_MASK" = 1 ] && echo yes || echo no)"
	mask_line=$(grep -E "^(TABLE ${NEG_TABLE} |EMPTY +${NEG_TABLE}\$)" "$MASK_OUT" 2>/dev/null | head -1)
	echo "mask-line: $mask_line"
} >"$ROOT/negative-key-mask-$TAG.txt"

# --- source hashes ----------------------------------------------------------
python3 - "$TOOLS" "$SCRIPTS" "$PROBE_SCRIPTS" "$TABLE_SCRIPTS" "$DBDUMP" "$MASK_TOOL" "$DB_JAR" "$ROOT" "$TAG" <<'PY'
import hashlib
import json
import os
import sys

tools, scripts, probes, table_scripts, dbdump, mask, db_jar, root, tag = sys.argv[1:10]
paths = [
    os.path.join(tools, "run-ls7-references-m3-pair.sh"),
    os.path.join(tools, "run-ls7-m3-nondegradation.sh"),
    os.path.join(tools, "README.md"),
    os.path.join(scripts, "ReferencesWritePayload.java"),
    os.path.join(probes, "ReferencesInvariantProbe.java"),
    os.path.join(probes, "ReferencesReadTrace.java"),
    os.path.join(table_scripts, "TableDigest.java"),
    os.path.join(table_scripts, "TableRawDigest.java"),
    mask,
    "docs/programdb/design/l2-slice-references-design.md",
    dbdump,
    db_jar,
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
out["dbJar"] = sha(db_jar)
text = json.dumps(out, indent=2, sort_keys=True) + "\n"
for target in (os.path.join(root, "source-hashes-%s.json" % tag),
               os.path.join(root, "legA-%s" % tag, "source-hashes.json"),
               os.path.join(root, "legB-%s" % tag, "source-hashes.json")):
    os.makedirs(os.path.dirname(target), exist_ok=True)
    with open(target, "w", encoding="utf-8", newline="\n") as handle:
        handle.write(text)
PY

# --- per-leg report + root report ------------------------------------------
leg_report() { # $1=leg dir $2=label
	local dir=$1 label=$2
	{
		echo "# LS-7 M3 leg $label ($TAG)"
		echo
		sed -nE 's/^(tag|leg|row-switches|database|db-sha256|db-bytes|dll-sha256|kernel-sha256|corpus|tables|dynamic|rows|switch|counters|form-from|oracle|verify-exit|exit): /\1: /p' \
			"$dir/verify.txt"
		echo
		echo "- 主表 digest 跨腿: $([ "$SAME_MAIN" = 1 ] && echo MATCH || echo DIFF)"
		echo "- 索引 digest 跨腿: $([ "$SAME_INDEX" = 1 ] && echo MATCH || echo DIFF)"
		echo "- read-trace 跨腿（LEG/TRACE-FNV 排除）: $([ "$SAME_TRACE" = 1 ] && echo MATCH || echo DIFF)"
		echo "- 本腿跨引擎重开 main/index: $(sed -nE 's/^main-digest: //p' "$ROOT/cross-engine-$label-$TAG.txt") / $(sed -nE 's/^index-digest: //p' "$ROOT/cross-engine-$label-$TAG.txt")"
		echo "- 表数对账: $(sed -nE 's/^table-count: //p' "$ROOT/table-count-summary-$TAG.txt")；行数对账 $(sed -nE 's/^rows-vs-oracle: //p' "$ROOT/table-count-summary-$TAG.txt")"
		echo "- 全库掩码: $MASK_RESULT"
		echo "- fallbackWarnings=0: $([ "$FALLBACK_OK" = 1 ] && echo yes || echo no)"
		echo
		echo "RESULT: $([ "$SAME_MAIN" = 1 ] && [ "$SAME_INDEX" = 1 ] && [ "$SAME_TRACE" = 1 ] && [ "$SAME_FNV" = 1 ] && [ "$SAME_FORM" = 1 ] && [ "$NULLPAIR_OK" = 1 ] && [ "$FALLBACK_OK" = 1 ] && [ "$SAME_TABLE_COUNT" = 1 ] && [ "$TABLE_ROWS_OK" = 1 ] && [ "$DYN_IDX_OK" = 1 ] && [ "$NEG_IN_MASK" = 1 ] && [ "$SAME_FULLDB" = 1 ] && [ "$CE_MAIN_A" = 1 ] && [ "$CE_INDEX_A" = 1 ] && [ "$CE_MAIN_B" = 1 ] && [ "$CE_INDEX_B" = 1 ] && echo PASS || echo FAIL)"
	} >"$dir/report.md"
}

leg_report "$LEG_A" legA
leg_report "$LEG_B" legB

ALL_OK=1
for flag in SAME_MAIN SAME_INDEX SAME_TRACE SAME_FNV SAME_FORM NULLPAIR_OK FALLBACK_OK \
	CE_MAIN_A CE_INDEX_A CE_MAIN_B CE_INDEX_B SAME_TABLE_COUNT TABLE_ROWS_OK DYN_IDX_OK \
	NEG_IN_MASK SAME_FULLDB; do
	eval "[ \"\${$flag:-0}\" = 1 ]" || ALL_OK=0
done

{
	echo "# LS-7 M3 exit pair ($TAG)"
	echo
	echo "tag: $TAG"
	echo "program: $PROGRAM"
	echo "corpus: ${CORPUS:--} bytes=$CORPUS_BYTES sha256=${CORPUS_SHA:--}"
	echo "source-db-sha256: $DB_SHA_SOURCE"
	echo "dll-sha256: $DLL_SHA"
	echo "kernel-sha256: $JAR_KERNEL_SHA（DB.jar 内 ghidra.native.kernel.sha256）"
	echo "legs: legA-$TAG=java(row switches off) legB-$TAG=native(row switches on); C7 globals true on both"
	echo
	echo "| 判据 | 结果 |"
	echo "|---|---|"
	echo "| 0 干净同源构建（DLL == DB.jar kernel sha256） | $(sed -nE 's/^verdict: //p' "$ROOT/kernel-consistency-$TAG.txt") |"
	echo "| 1a 主表 digest 跨腿（FROM/TO/dynamic） | $([ "$SAME_MAIN" = 1 ] && echo MATCH || echo DIFF) |"
	echo "| 1b 索引 digest 跨腿（每张 #0） | $([ "$SAME_INDEX" = 1 ] && echo MATCH || echo DIFF) |"
	echo "| 1c read-trace（LEG/TRACE-FNV 排除 + 逐行重算） | $([ "$SAME_TRACE" = 1 ] && echo "MATCH lines A=$TRACE_A_LINES B=$TRACE_B_LINES" || echo DIFF)；FNV $([ "$SAME_FNV" = 1 ] && echo MATCH || echo DIFF) |"
	echo "| 1d 跨引擎重开 legA main/index | $(sed -nE 's/^main-digest: //p' "$ROOT/cross-engine-legA-$TAG.txt") / $(sed -nE 's/^index-digest: //p' "$ROOT/cross-engine-legA-$TAG.txt") |"
	echo "| 1d 跨引擎重开 legB main/index | $(sed -nE 's/^main-digest: //p' "$ROOT/cross-engine-legB-$TAG.txt") / $(sed -nE 's/^index-digest: //p' "$ROOT/cross-engine-legB-$TAG.txt") |"
	echo "| 2a 表数对账（legA vs legB） | $(sed -nE 's/^table-count: //p' "$ROOT/table-count-summary-$TAG.txt") |"
	echo "| 2b oracle count vs --list rows | $(sed -nE 's/^rows-vs-oracle: //p' "$ROOT/table-count-summary-$TAG.txt") |"
	echo "| 2c 动态表 #0 行数==主表 | $(sed -nE 's/^dynamic-index-parity: //p' "$ROOT/table-count-summary-$TAG.txt") |"
	echo "| 3 无 JVM 读 dbdump --verify（四层 digest） | main 0/0 index 0/0（两腿四次，退出码见 verify.txt） |"
	echo "| 4 全库掩码（DA186 Q4=a 七组，沿用不扩） | $MASK_RESULT |"
	echo "| 5 非退化 | 由 run-ls7-m3-nondegradation.sh 单独出数，本脚本不跑 Gradle |"
	echo
	echo "- 附加不变量：fallbackWarnings=0 $([ "$FALLBACK_OK" = 1 ] && echo PASS || echo FAIL)；NULL 主行配对形态 $([ "$NULLPAIR_OK" = 1 ] && echo PASS || echo FAIL)；形态计数两腿 $([ "$SAME_FORM" = 1 ] && echo MATCH || echo DIFF)"
	echo "- 负键表 $NEG_TABLE：登记 $([ "$NEG_PRESENT" = 1 ] && echo PRESENT || echo ABSENT)、掩码范围 $([ "$NEG_IN_MASK" = 1 ] && echo IN || echo OUT)"
	echo "- index-parity（每张动态表 #0 行数==主表，已并入 2c）：$(sed -nE 's/^dynamic-index-parity: //p' "$ROOT/table-count-summary-$TAG.txt")"
	echo
	echo "RESULT: $([ "$ALL_OK" = 1 ] && echo PASS || echo FAIL)"
} >"$ROOT/report-$TAG.md"
cat "$ROOT/report-$TAG.md"

[ "$SAME_MAIN" = 1 ] || fatal "cross-leg main digests differ; see $ROOT/main-digest-diff-$TAG.txt"
[ "$SAME_INDEX" = 1 ] || fatal "cross-leg index digests differ; see $ROOT/index-digest-diff-$TAG.txt"
[ "$SAME_TRACE" = 1 ] || fatal "read traces differ; see $ROOT/read-trace-diff-$TAG.txt"
[ "$SAME_FNV" = 1 ] || fatal "trace FNV coverage failed; see $ROOT/trace-fnv-$TAG.txt"
[ "$SAME_FORM" = 1 ] || fatal "sentinel shape counts differ; see $ROOT/invariants-diff-$TAG.txt"
[ "$NULLPAIR_OK" = 1 ] || fatal "a Ref Data NULL main row is not paired with its dynamic table (see invariants.txt)"
[ "$FALLBACK_OK" = 1 ] || fatal "fallbackWarnings != 0 (see verify.txt)"
[ "$NEG_IN_MASK" = 1 ] || fatal "the negative-key table is outside the mask comparison (see negative-key-mask-$TAG.txt)"
[ "$SAME_FULLDB" = 1 ] || fatal "full-db masked rows differ; see $MASK_OUT"
echo "LS-7 M3 pair PASS tag=$TAG"
