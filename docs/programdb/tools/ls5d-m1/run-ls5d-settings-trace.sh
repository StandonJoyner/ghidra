#!/usr/bin/env bash
# LS-5d M1 read-trace runner (read-only leg).
#
# Produces `read-trace.txt` for the four Settings tables of a stored program
# database, with the five LS-5d/LS-4 switches pinned OFF. It never writes to the
# database: `SettingsReadTrace` opens the `.gbf` through `db.DBHandle(File)`, which
# is `LocalBufferFile(file, readOnly=true)`.
#
# Usage:
#   DB_FILE=/path/to/db.1.gbf OUT_DIR=/path/to/evidence \
#   [JAVA_HOME=...] [JDK=...] [MODULE_CLASSES=...] [JARS_DIR=...] [REPO=...] \
#   ./run-ls5d-settings-trace.sh
#
#   DB_FILE          the `db.1.gbf` of a program database (never modified)
#   OUT_DIR          evidence directory for this leg; receives read-trace.txt,
#                    run.cmd.txt, runner.log
#   JDK              java/javac home; defaults to JAVA_HOME, then to the shared
#                    toolchain at /home/trae/toolchain/jdk-25.0.5.1+2
#   MODULE_CLASSES   prebuilt `Utility`+`Generic`+`DB` class output
#                    (default: $OUT_DIR/../classes-modules)
#   JARS_DIR         directory tree holding the third-party jars used to compile
#                    the DB module (default: the Gradle module cache)
#   REPO             repository root (default: the checkout this script lives in)
#
# Exit codes: 0 = trace written; 2 = ENV-GAP (no JDK / no store / no sources);
#             1 = trace tool failure.
set -euo pipefail

SCRIPT_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
REPO=${REPO:-$(cd "$SCRIPT_DIR/../../../.." && pwd)}
DB_FILE=${DB_FILE:?DB_FILE must point at the db.1.gbf of the stored database}
OUT_DIR=${OUT_DIR:?OUT_DIR must be the evidence directory of this leg}
JDK=${JDK:-${JAVA_HOME:-/home/trae/toolchain/jdk-25.0.5.1+2}}
MODULE_CLASSES=${MODULE_CLASSES:-$(cd "$OUT_DIR/.." && pwd)/classes-modules}
JARS_DIR=${JARS_DIR:-/home/trae/.gradle/caches/modules-2/files-2.1}

die_env() { echo "ENV-GAP: $*" >&2; exit 2; }

[ -x "$JDK/bin/java" ] || die_env "no JDK at $JDK"
[ -x "$JDK/bin/javac" ] || die_env "no javac at $JDK"
[ -f "$DB_FILE" ] || die_env "no database file: $DB_FILE"
mkdir -p "$OUT_DIR"

TRACE_SRC="$SCRIPT_DIR/SettingsReadTrace.java"
[ -f "$TRACE_SRC" ] || die_env "missing $TRACE_SRC"

JARS=$(find "$JARS_DIR" -name '*.jar' ! -name '*-sources.jar' ! -name '*-javadoc.jar' 2>/dev/null |
	tr '\n' ':')
[ -n "$JARS" ] || die_env "no jars under $JARS_DIR"

# The three base modules the `db` entry points need. Compiled once per evidence
# root into MODULE_CLASSES; never part of the product tree.
if [ ! -d "$MODULE_CLASSES/db" ]; then
	find "$REPO/Ghidra/Framework/Utility/src/main/java" \
		"$REPO/Ghidra/Framework/Generic/src/main/java" \
		"$REPO/Ghidra/Framework/DB/src/main/java" -name '*.java' > "$OUT_DIR/module-sources.txt"
	mkdir -p "$MODULE_CLASSES"
	"$JDK/bin/javac" -nowarn -proc:none -encoding UTF-8 -cp "$JARS" -d "$MODULE_CLASSES" \
		@"$OUT_DIR/module-sources.txt" || die_env "module compile failed"
fi

mkdir -p "$OUT_DIR/classes"
CP="$MODULE_CLASSES:$JARS"
"$JDK/bin/javac" -nowarn -proc:none -encoding UTF-8 -cp "$CP" -d "$OUT_DIR/classes" \
	"$TRACE_SRC" || exit 1

# The switch-off baseline: every LS-5d/LS-4 switch pinned OFF (nativeL2IndexRow
# defaults to true in the product, so it must be pinned explicitly).
SWITCHES=(
	-Dghidra.db.nativeBufferMgr.enabled=false
	-Dghidra.db.nativeManaged.enabled=false
	-Dghidra.db.nativeTable.enabled=false
	-Dghidra.db.nativeL2IndexRow.enabled=false
	-Dghidra.db.nativeSettingsRowCodec.enabled=false
)

{
	echo "# LS-5d M1 read-trace run"
	echo "date_utc=$(date -u +%Y-%m-%dT%H:%M:%SZ)"
	echo "repo=$REPO"
	echo "repo_head=$(git -C "$REPO" rev-parse HEAD 2>/dev/null || echo unknown)"
	echo "java=$("$JDK/bin/java" -version 2>&1 | head -1)"
	echo "db_file=$DB_FILE"
	echo "db_bytes=$(stat -c %s "$DB_FILE")"
	echo "db_sha256=$(sha256sum "$DB_FILE" | cut -d' ' -f1)"
	echo "trace_src=$TRACE_SRC"
	echo "trace_src_sha256=$(sha256sum "$TRACE_SRC" | cut -d' ' -f1)"
	echo "switches=${SWITCHES[*]}"
	echo "command=$JDK/bin/java ${SWITCHES[*]} -cp $OUT_DIR/classes:$CP SettingsReadTrace $DB_FILE $OUT_DIR"
} > "$OUT_DIR/run.cmd.txt"

"$JDK/bin/java" "${SWITCHES[@]}" -cp "$OUT_DIR/classes:$CP" SettingsReadTrace "$DB_FILE" \
	"$OUT_DIR" 2>&1 | tee "$OUT_DIR/runner.log"

echo "trace=$OUT_DIR/read-trace.txt"
wc -l "$OUT_DIR/read-trace.txt"
sha256sum "$OUT_DIR/read-trace.txt"
grep -c '^R1 ' "$OUT_DIR/read-trace.txt" || true
grep -c '^R2 ' "$OUT_DIR/read-trace.txt" || true
grep -c '^R3 ' "$OUT_DIR/read-trace.txt" || true
grep -c '^R4 ' "$OUT_DIR/read-trace.txt" || true
