#!/usr/bin/env bash
# LS-5d M2c runner: constructed payload, digest pairs, cross-engine reads,
# undo/redo self-check and the switch-off baseline re-run (design §4.2.2 D1-D6).
#
# This script only *produces* artifacts and raw readings. The PASS/FAIL matrix is
# computed by compare_ls5d_m2c.py from those artifacts.
#
# Usage:
#   WORK=/home/trae/ls5d-m2c-evidence EVIDENCE=docs/programdb/evidence/ls5d-m0/20261224-m2c \
#   DB_NPP=.../npp/store/db.1.gbf DB_NODE=.../node/store/db.1.gbf \
#   DBDUMP=.../dbdump DLL=.../libghidra_native.so ./run-ls5d-m2c.sh
#
# Exit codes: 0 = artifacts written; 2 = ENV-GAP; 1 = probe/trace failure.
set -uo pipefail

SCRIPT_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
REPO=${REPO:-$(cd "$SCRIPT_DIR/../../../.." && pwd)}
WORK=${WORK:?WORK must be the scratch/artifact root (not committed)}
EVIDENCE=${EVIDENCE:?EVIDENCE must be the in-repo evidence root}
DB_NPP=${DB_NPP:?DB_NPP must point at the npp db.1.gbf}
DB_NODE=${DB_NODE:?DB_NODE must point at the node db.1.gbf}
JDK=${JDK:-${JAVA_HOME:-/home/trae/toolchain/jdk-25.0.5.1+2}}
JARS_DIR=${JARS_DIR:-/home/trae/.gradle/caches/modules-2/files-2.1}
DBDUMP=${DBDUMP:?DBDUMP must point at the built dbdump binary}
DLL=${DLL:?DLL must point at the built libghidra_native.so}

die_env() { echo "ENV-GAP: $*" >&2; exit 2; }

[ -x "$JDK/bin/java" ] || die_env "no JDK at $JDK"
[ -x "$JDK/bin/javac" ] || die_env "no javac at $JDK"
[ -f "$DB_NPP" ] || die_env "no npp database: $DB_NPP"
[ -f "$DB_NODE" ] || die_env "no node database: $DB_NODE"
[ -x "$DBDUMP" ] || die_env "no dbdump: $DBDUMP"
[ -f "$DLL" ] || die_env "no native library: $DLL"

PRODUCT_CLASSES=$(find "$REPO/Ghidra" -type d -path '*/build/classes/java/main' | sort |
	paste -sd:)
[ -n "$PRODUCT_CLASSES" ] || die_env "no compiled product classes under $REPO/Ghidra"
JARS=$(find "$JARS_DIR" -name '*.jar' ! -name '*-sources.jar' ! -name '*-javadoc.jar' 2>/dev/null |
	tr '\n' ':')
[ -n "$JARS" ] || die_env "no jars under $JARS_DIR"

mkdir -p "$WORK/classes" "$WORK/res" "$EVIDENCE"
# Build-id resource: the runtime guards hash the loaded library and compare it
# with this classpath resource. Both are build artifacts and never committed.
echo "ghidra.native.kernel.sha256=$(sha256sum "$DLL" | cut -d' ' -f1)" \
	> "$WORK/res/ghidra_native_build.properties"

PROBE_SRC="$SCRIPT_DIR/SettingsM2cPayload.java"
[ -f "$PROBE_SRC" ] || die_env "missing $PROBE_SRC"
"$JDK/bin/javac" -nowarn -proc:none -encoding UTF-8 -cp "$PRODUCT_CLASSES:$JARS" \
	-d "$WORK/classes" "$PROBE_SRC" || exit 1

CP="$WORK/res:$WORK/classes:$PRODUCT_CLASSES:$JARS"

# The three legs of design §4.2.2 (fixed).
SWITCHOFF=(
	-Dghidra.db.nativeBufferMgr.enabled=false
	-Dghidra.db.nativeManaged.enabled=false
	-Dghidra.db.nativeTable.enabled=false
	-Dghidra.db.nativeL2IndexRow.enabled=false
	-Dghidra.db.nativeSettingsRowCodec.enabled=false
)
PROD=(
	-Dghidra.db.nativeBufferMgr.enabled=true
	-Dghidra.db.nativeManaged.enabled=true
	-Dghidra.db.nativeTable.enabled=true
	-Dghidra.db.nativeL2IndexRow.enabled=true
	"-Dghidra.db.nativeBufferMgr.dll=$DLL"
	"-Dghidra.db.nativeTable.dll=$DLL"
)
LABELS="Default Settings,Default Settings Names,Instance Settings,Instance Settings Names,Default Settings#0,Instance Settings#0"

leg_switches() {
	local leg=$1
	case "$leg" in
		switchoff) printf '%s\n' "${SWITCHOFF[@]}" ;;
		java) printf '%s\n' "${PROD[@]}" -Dghidra.db.nativeSettingsRowCodec.enabled=false ;;
		native) printf '%s\n' "${PROD[@]}" -Dghidra.db.nativeSettingsRowCodec.enabled=true ;;
		*) die_env "unknown leg $leg" ;;
	esac
}

db_for_tag() {
	case "$1" in
		npp) echo "$DB_NPP" ;;
		node) echo "$DB_NODE" ;;
		*) die_env "unknown tag $1" ;;
	esac
}

run_java() {
	local legs_leg=$1
	shift
	mapfile -t SW < <(leg_switches "$legs_leg")
	"$JDK/bin/java" "${SW[@]}" -cp "$CP" ghidra.program.database.data.SettingsM2cPayload "$@"
}

# ---------------------------------------------------------------- payload legs
for tag in npp node; do
	for leg in java native; do
		OUT="$WORK/$tag/$leg"
		rm -rf "$OUT"
		mkdir -p "$OUT/baseline" "$OUT/undoredo" "$OUT/switchoff-read"

		run_java "$leg" write "$leg" "$tag" "$OUT/baseline" baseline > "$OUT/baseline/stdout.txt" 2>&1 ||
			{ echo "FAIL write baseline $tag/$leg"; exit 1; }
		run_java "$leg" write "$leg" "$tag" "$OUT/undoredo" undoredo > "$OUT/undoredo/stdout.txt" 2>&1 ||
			{ echo "FAIL write undoredo $tag/$leg"; exit 1; }

		# D5: two dbdump readings per stored .gbf, immediately after the save.
		for pair in "baseline/payload.gbf:baseline" "undoredo/payload-baseline.gbf:undoredo-baseline" \
			"undoredo/payload-final.gbf:undoredo-final"; do
			file=${pair%%:*}
			name=${pair##*:}
			"$DBDUMP" "$OUT/$file" --list > "$OUT/$name-list.txt" 2>&1
			"$DBDUMP" "$OUT/$file" --digest "$LABELS" 2>&1 | grep '^DIGEST' > "$OUT/$name-digest-1.txt"
			"$DBDUMP" "$OUT/$file" --digest "$LABELS" 2>&1 | grep '^DIGEST' > "$OUT/$name-digest-2.txt"
		done

		# switch-off Java read-back (D4 direction A on the native leg; D2/D3 on both).
		run_java switchoff read "$OUT/baseline/payload.gbf" "$OUT/switchoff-read/read" \
			> "$OUT/switchoff-read/stdout.txt" 2>&1 ||
			{ echo "FAIL read $tag/$leg"; exit 1; }

		if [ "$leg" = java ]; then
			# D4 direction B: the Java in-JVM digest is the oracle for dbdump --verify.
			grep '^DIGEST' "$OUT/baseline/payload.log" > "$OUT/oracle.txt"
			"$DBDUMP" "$OUT/baseline/payload.gbf" --verify "$OUT/oracle.txt" > "$OUT/verify.txt" 2>&1
			echo "$?" > "$OUT/verify.exit"
		fi

		{
			echo "{"
			echo "  \"constructed\": true,"
			echo "  \"payload-version\": \"ls5d-m2c-1\","
			echo "  \"leg\": \"$leg\","
			echo "  \"corpus\": \"$tag\","
			echo "  \"database\": \"payload.gbf\","
			echo "  \"db-bytes\": $(stat -c %s "$OUT/baseline/payload.gbf"),"
			echo "  \"db-sha256\": \"$(sha256sum "$OUT/baseline/payload.gbf" | cut -d' ' -f1)\","
			echo "  \"payload-shapes\": \"d1-d8\""
			echo "}"
		} > "$OUT/store-manifest.json"
	done
done

# ------------------------------------------------------- D6 switch-off traces
MODULE_CLASSES="$WORK/classes-modules"
for tag in npp node; do
	DB=$(db_for_tag "$tag")
	TR="$WORK/trace-$tag"
	rm -rf "$TR"
	mkdir -p "$TR"
	DB_FILE="$DB" OUT_DIR="$TR/write" CODEC_SWITCH=false REPO="$REPO" JDK="$JDK" \
		PRODUCT_CLASSES="$PRODUCT_CLASSES" JARS_DIR="$JARS_DIR" \
		"$REPO/docs/programdb/tools/ls5d-m2/run-ls5d-write-trace.sh" \
		> "$TR/write-runner.out" 2>&1 || { echo "FAIL write-trace $tag"; exit 1; }
	DB_FILE="$DB" OUT_DIR="$TR/read" MODULE_CLASSES="$MODULE_CLASSES" REPO="$REPO" JDK="$JDK" \
		JARS_DIR="$JARS_DIR" "$REPO/docs/programdb/tools/ls5d-m1/run-ls5d-settings-trace.sh" \
		> "$TR/read-runner.out" 2>&1 || { echo "FAIL read-trace $tag"; exit 1; }
done

# ------------------------------------------------------- copy text evidence in
for tag in npp node; do
	for leg in java native; do
		SRC="$WORK/$tag/$leg"
		DST="$EVIDENCE/$tag/$leg"
		rm -rf "$DST"
		mkdir -p "$DST"
		cp "$SRC/store-manifest.json" "$DST/"
		cp "$SRC/baseline/payload.log" "$DST/baseline-payload.log"
		cp "$SRC/"*digest-*.txt "$DST/"
		cp "$SRC/baseline/rows-"*.txt "$DST/" 2>/dev/null || true
		cp "$SRC/undoredo/payload.log" "$DST/undoredo-payload.log"
		cp "$SRC/switchoff-read/read-digest.txt" "$DST/switchoff-read-digest.txt"
		cp "$SRC/switchoff-read/read-rows-"*.txt "$DST/" 2>/dev/null || true
		[ -f "$SRC/oracle.txt" ] && cp "$SRC/oracle.txt" "$DST/oracle.txt"
		[ -f "$SRC/verify.txt" ] && cp "$SRC/verify.txt" "$DST/verify.txt"
		[ -f "$SRC/verify.exit" ] && cp "$SRC/verify.exit" "$DST/verify.exit"
	done
	mkdir -p "$EVIDENCE/$tag/switchoff"
	# Raw traces stay in $WORK (M2b/DA230); only their sha256 and the counter
	# lines enter the repository.
	{
		echo "write-trace-lines=$(wc -l < "$WORK/trace-$tag/write/write-trace.txt")"
		echo "write-trace-sha256=$(sha256sum "$WORK/trace-$tag/write/write-trace.txt" | cut -d' ' -f1)"
		echo "read-trace-lines=$(wc -l < "$WORK/trace-$tag/read/read-trace.txt")"
		echo "read-trace-sha256=$(sha256sum "$WORK/trace-$tag/read/read-trace.txt" | cut -d' ' -f1)"
	} > "$EVIDENCE/$tag/switchoff/trace-sha256.txt"
	grep '^COUNTERS' "$WORK/trace-$tag/write/runner.log" > "$EVIDENCE/$tag/switchoff/counters.txt" 2>/dev/null || true
	grep -E '^LEG |^RESULT' "$WORK/trace-$tag/write/write-trace.txt" > "$EVIDENCE/$tag/switchoff/write-head-tail.txt" 2>/dev/null || true
	grep -E '^LEG |^RESULT' "$WORK/trace-$tag/read/read-trace.txt" > "$EVIDENCE/$tag/switchoff/read-head-tail.txt" 2>/dev/null || true
done

echo "ARTIFACTS: $WORK"
echo "EVIDENCE:  $EVIDENCE"
