#!/usr/bin/env bash
# LS-5d M2 write-trace runner (writable leg on a throw-away copy).
#
# Produces `write-trace.txt` for the four Settings tables of a stored program
# database. The probe copies the `.gbf` into `$OUT_DIR/work/` first and only ever
# writes to that copy; the corpus database is opened read-only by nothing here
# because it is never opened at all (a byte copy is taken before the handle).
#
# Usage:
#   DB_FILE=/path/to/db.1.gbf OUT_DIR=/path/to/evidence \
#   [CODEC_SWITCH=false] [JAVA_HOME=...] [JDK=...] [PRODUCT_CLASSES=...] [JARS_DIR=...] \
#   [REPO=...] ./run-ls5d-write-trace.sh
#
#   DB_FILE          the `db.1.gbf` of a program database (never modified)
#   OUT_DIR          evidence directory for this leg; receives write-trace.txt,
#                    run.cmd.txt, runner.log, work/ (the mutated copy)
#   CODEC_SWITCH     `ghidra.db.nativeSettingsRowCodec.enabled` for this leg;
#                    default `false` (the M2 baseline leg)
#   JDK              java/javac home; defaults to JAVA_HOME, then the shared
#                    toolchain at /home/trae/toolchain/jdk-25.0.5.1+2
#   PRODUCT_CLASSES  colon list of compiled product module class dirs; default is
#                    every `Ghidra/**/build/classes/java/main` under the repo
#   JARS_DIR         directory tree holding the third-party jars (default: the
#                    Gradle module cache)
#   REPO             repository root (default: the checkout this script lives in)
#
# Exit codes: 0 = trace written; 2 = ENV-GAP (no JDK / no store / no classes);
#             1 = probe failure.
set -euo pipefail

SCRIPT_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
REPO=${REPO:-$(cd "$SCRIPT_DIR/../../../.." && pwd)}
DB_FILE=${DB_FILE:?DB_FILE must point at the db.1.gbf of the stored database}
OUT_DIR=${OUT_DIR:?OUT_DIR must be the evidence directory of this leg}
CODEC_SWITCH=${CODEC_SWITCH:-false}
JDK=${JDK:-${JAVA_HOME:-/home/trae/toolchain/jdk-25.0.5.1+2}}
JARS_DIR=${JARS_DIR:-/home/trae/.gradle/caches/modules-2/files-2.1}

die_env() { echo "ENV-GAP: $*" >&2; exit 2; }

[ -x "$JDK/bin/java" ] || die_env "no JDK at $JDK"
[ -x "$JDK/bin/javac" ] || die_env "no javac at $JDK"
[ -f "$DB_FILE" ] || die_env "no database file: $DB_FILE"
mkdir -p "$OUT_DIR"

TRACE_SRC="$SCRIPT_DIR/SettingsWriteTrace.java"
[ -f "$TRACE_SRC" ] || die_env "missing $TRACE_SRC"

if [ -z "${PRODUCT_CLASSES:-}" ]; then
	PRODUCT_CLASSES=$(find "$REPO/Ghidra" -type d -path '*/build/classes/java/main' | sort |
		paste -sd:)
fi
[ -n "$PRODUCT_CLASSES" ] || die_env "no compiled product classes under $REPO/Ghidra"

JARS=$(find "$JARS_DIR" -name '*.jar' ! -name '*-sources.jar' ! -name '*-javadoc.jar' 2>/dev/null |
	tr '\n' ':')
[ -n "$JARS" ] || die_env "no jars under $JARS_DIR"

mkdir -p "$OUT_DIR/classes"
CP="$PRODUCT_CLASSES:$JARS"
"$JDK/bin/javac" -nowarn -proc:none -encoding UTF-8 -cp "$CP" -d "$OUT_DIR/classes" \
	"$TRACE_SRC" || exit 1

# The M2 baseline leg pins every LS-5d/LS-4 switch OFF (nativeL2IndexRow defaults
# to true in the product and must be pinned explicitly, as in M1).
SWITCHES=(
	-Dghidra.db.nativeBufferMgr.enabled=false
	-Dghidra.db.nativeManaged.enabled=false
	-Dghidra.db.nativeTable.enabled=false
	-Dghidra.db.nativeL2IndexRow.enabled=false
	"-Dghidra.db.nativeSettingsRowCodec.enabled=$CODEC_SWITCH"
)

{
	echo "# LS-5d M2 write-trace run"
	echo "date_utc=$(date -u +%Y-%m-%dT%H:%M:%SZ)"
	echo "repo=$REPO"
	echo "repo_head=$(git -C "$REPO" rev-parse HEAD 2>/dev/null || echo unknown)"
	echo "java=$("$JDK/bin/java" -version 2>&1 | head -1)"
	echo "db_file=$DB_FILE"
	echo "db_bytes=$(stat -c %s "$DB_FILE")"
	echo "db_sha256=$(sha256sum "$DB_FILE" | cut -d' ' -f1)"
	echo "trace_src=$TRACE_SRC"
	echo "trace_src_sha256=$(sha256sum "$TRACE_SRC" | cut -d' ' -f1)"
	echo "codec_switch=$CODEC_SWITCH"
	echo "switches=${SWITCHES[*]}"
	echo "command=$JDK/bin/java ${SWITCHES[*]} -cp $OUT_DIR/classes:$CP ghidra.program.database.data.SettingsWriteTrace $DB_FILE $OUT_DIR"
} > "$OUT_DIR/run.cmd.txt"

"$JDK/bin/java" "${SWITCHES[@]}" -cp "$OUT_DIR/classes:$CP" \
	ghidra.program.database.data.SettingsWriteTrace "$DB_FILE" "$OUT_DIR" 2>&1 |
	tee "$OUT_DIR/runner.log"

echo "trace=$OUT_DIR/write-trace.txt"
wc -l "$OUT_DIR/write-trace.txt"
sha256sum "$OUT_DIR/write-trace.txt"
grep -c '^W1 ' "$OUT_DIR/write-trace.txt" || true
grep -c '^W2 ' "$OUT_DIR/write-trace.txt" || true
grep -c '^W3 ' "$OUT_DIR/write-trace.txt" || true
grep -c '^W4 ' "$OUT_DIR/write-trace.txt" || true
grep -c '^W5 ' "$OUT_DIR/write-trace.txt" || true
grep -c '^W6 ' "$OUT_DIR/write-trace.txt" || true
grep -c '^W7 ' "$OUT_DIR/write-trace.txt" || true
grep -c '^W8 ' "$OUT_DIR/write-trace.txt" || true
