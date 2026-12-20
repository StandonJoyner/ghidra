#!/usr/bin/env bash
# LS-6 npp 腿：逐表 digest 差分对编排（Java 读路径 vs native 读路径）。
#
# 状态：**本脚本未在本沙箱执行**。沙箱缺 JDK / 链接器 / npp 语料 / .gbf 库，
#       缺件原文见同目录 env-probe.txt；脚本在具备下列前提的环境（例如 CI）可直接复跑。
#
# 前提：
#   1) JDK 25 + Ghidra 发行版（support/analyzeHeadless 可执行）。
#   2) dbdump：在 <repo>/native/ghidra-native 下 `cargo build --release --bin dbdump`
#      产出的 target/release/dbdump（构建需要 C 链接器）。
#   3) 语料 npp v8.9.8.1：notepad++.exe，8,546,288 B，
#      sha256 c52c9ed2ec6d0b5b3f243b29f2124f98db56b6ba92bb42a9af2665709464b3cf（DA218 pin）。
#
# 用法：
#   GHIDRA_HOME=/path/to/ghidra_dist CORPUS=/path/to/notepad++.exe \
#   DBDUMP=/path/to/dbdump ./run-ls6-npp-pair.sh
#
# 产物（默认落在 build/ls6-npp/work/，与 §4.3 的每腿交付对齐）：
#   java-digest.txt / java-rows.txt / import.log      Java 腿
#   native-list.txt / native-digest.txt / native-rows.txt  native 腿
#   verify-oracle.txt / verify.txt                    dbdump --verify（判定在 Rust，退出码）
#   pair-diff.txt                                     ls6_pair_diff.py 的逐表判定
#
# 退出码：0=PASS  1=FAIL（证据不等价或行数漂移）  3=ENV-GAP（缺件，未跑）
# 本脚本不改产品代码、不改任何开关默认：Java 腿用默认（全 Java）引擎导入，
# native 腿只读同一个 .gbf。

set -u

REPO=$(cd "$(dirname "$0")/../.." && pwd)
SCRIPTS="$REPO/Ghidra/Framework/DB/ghidra_scripts"
DIFF_TOOL="$REPO/build/ls6-npp/ls6_pair_diff.py"
WORK=${WORK:-$REPO/build/ls6-npp/work}

CORPUS_BYTES=8546288
CORPUS_SHA=c52c9ed2ec6d0b5b3f243b29f2124f98db56b6ba92bb42a9af2665709464b3cf

# LS-6 片内六张表（四主表 + 两个索引兄弟）
LS6_TABLES=("Function Data" "Thunk Functions" "Thunk Functions#0" "Function Tags" "Function Tag Map" "Function Tag Map#0")
LS6_ONLY="Function Data,Thunk Functions,Thunk Functions#0,Function Tags,Function Tag Map,Function Tag Map#0"

die() { echo "LS6-NPP: FAIL $*" >&2; exit 1; }

# ---------------------------------------------------------------- 0) 预检
missing=()
for tool in java python3 sha256sum find sort tail grep; do
	command -v "$tool" >/dev/null 2>&1 || missing+=("$tool (PATH)")
done
if [ -z "${GHIDRA_HOME:-}" ]; then
	missing+=("GHIDRA_HOME（Ghidra 发行版根目录）")
elif [ ! -x "$GHIDRA_HOME/support/analyzeHeadless" ]; then
	missing+=("$GHIDRA_HOME/support/analyzeHeadless（不可执行）")
fi
if [ -z "${CORPUS:-}" ]; then
	missing+=("CORPUS（npp v8.9.8.1 notepad++.exe 路径）")
elif [ ! -f "$CORPUS" ]; then
	missing+=("$CORPUS（文件不存在）")
fi
if [ -z "${DBDUMP:-}" ]; then
	missing+=("DBDUMP（native 读路径二进制；cargo build --release --bin dbdump）")
elif [ ! -x "$DBDUMP" ]; then
	missing+=("$DBDUMP（不可执行；先 cargo build --release --bin dbdump）")
fi
[ -f "$DIFF_TOOL" ] || missing+=("$DIFF_TOOL（差分脚本）")

if [ "${#missing[@]}" -ne 0 ]; then
	echo "LS6-NPP: BLOCKED env-gap" >&2
	for item in "${missing[@]}"; do echo "  missing: $item" >&2; done
	exit 3
fi

mkdir -p "$WORK"
echo "LS6-NPP: repo=$REPO work=$WORK" | tee "$WORK/run-header.txt"
{
	echo "corpus=$CORPUS"
	echo "corpus_bytes=$(stat -c %s "$CORPUS" 2>/dev/null || stat -f %z "$CORPUS")"
	echo "corpus_sha256=$(sha256sum "$CORPUS" | cut -d' ' -f1)"
	echo "dbdump=$DBDUMP"
	echo "dbdump_sha256=$(sha256sum "$DBDUMP" | cut -d' ' -f1)"
	echo "ghidra_home=$GHIDRA_HOME"
	echo "git_head=$(git -C "$REPO" rev-parse HEAD 2>/dev/null || echo unknown)"
} | tee -a "$WORK/run-header.txt"

# ---------------------------------------------------------------- 1) 语料 pin
bytes=$(stat -c %s "$CORPUS" 2>/dev/null || stat -f %z "$CORPUS")
sha=$(sha256sum "$CORPUS" | cut -d' ' -f1)
[ "$bytes" = "$CORPUS_BYTES" ] || die "corpus bytes=$bytes != pinned $CORPUS_BYTES"
[ "$sha" = "$CORPUS_SHA" ] || die "corpus sha256=$sha != pinned $CORPUS_SHA"

# ---------------------------------------------------------------- 2) Java 腿
PROJ="$WORK/npp-proj"
PROGRAM=notepad++.exe
rm -rf "$PROJ"
# SCRATCH HARNESS FIX (not in the delivered script): DefaultProjectManager.createProject()
# throws "Directory not found: <project location>" when the project location does not exist,
# so the directory has to be recreated after the rm -rf above.
mkdir -p "$PROJ"
"$GHIDRA_HOME/support/analyzeHeadless" "$PROJ" ls6npp \
	-import "$CORPUS" -noanalysis -scriptPath "$SCRIPTS" \
	-postScript TableDigest.java "Function Data" "Thunk Functions" "Function Tags" "Function Tag Map" \
	-postScript TableRawDigest.java "Thunk Functions" storedkeys \
	-postScript SymbolRowDump.java "Function Data" 100000 \
	>"$WORK/java-leg-raw.txt" 2>&1
java_rc=$?
echo "java-leg exit=$java_rc" >>"$WORK/java-leg-raw.txt"
[ "$java_rc" -eq 0 ] || die "analyzeHeadless exit=$java_rc（见 $WORK/java-leg-raw.txt）"

# headless 的日志前缀各版本不同：保留证据行；一行都留不下时保留原文并显式告警。
# SCRATCH HARNESS FIX (not in the delivered script): this build logs every script println as
# "INFO  <Script>.java> <line> (GhidraScript)", so the anchored greps below never match.
# Normalise the "INFO  " prefix, the "<Script>.java> " tag and the trailing " (GhidraScript)"
# suffix first, then filter.
sed -E -e 's/^([A-Z]{4,5}[[:space:]]+)?([A-Za-z0-9_.$]+\.java> )?//' \
	-e 's/[[:space:]]+$//' \
	-e 's/[[:space:]]+\([A-Za-z0-9_.$]+\)$//' \
	"$WORK/java-leg-raw.txt" >"$WORK/java-leg-norm.txt"
grep -E '^(DIGEST|ABSENT|NOINDEX|ERROR|RESULT|ROW|SCHEMA|# )' "$WORK/java-leg-norm.txt" >"$WORK/java-digest.txt" || true
grep -E '^ROW ' "$WORK/java-digest.txt" >"$WORK/java-rows.txt" || true
if ! grep -qE '^(DIGEST|ABSENT) ' "$WORK/java-digest.txt"; then
	cp "$WORK/java-leg-raw.txt" "$WORK/java-digest.txt"
	echo "LS6-NPP: WARN java 腿没有可识别的证据行，已保留原文；判定会以 NO_LEG 失败" | tee -a "$WORK/java-digest.txt"
fi

GBF=$(find "$PROJ" -name 'db.*.gbf' 2>/dev/null | sort | tail -1)
[ -n "$GBF" ] || die "在 $PROJ 下没找到 db.*.gbf"
echo "database=$GBF" | tee -a "$WORK/run-header.txt"

# ---------------------------------------------------------------- 3) native 腿
"$DBDUMP" "$GBF" --list >"$WORK/native-list.txt" 2>"$WORK/native-list.err.txt"
list_rc=$?
[ "$list_rc" -eq 0 ] || die "dbdump --list exit=$list_rc（见 native-list.err.txt）"

# 逐表一次 --digest：库里的缺表/reader 不支持会以 exit 1 报错，这里如实记成 error= 行，
# 交给差分脚本按「缺表 / 读失败」分类，而不是让整条腿一起夭折。
: >"$WORK/native-digest.txt"
for table in "${LS6_TABLES[@]}"; do
	out=$("$DBDUMP" "$GBF" --digest "$table" 2>&1)
	rc=$?
	if [ "$rc" -eq 0 ]; then
		printf '%s\n' "$out" >>"$WORK/native-digest.txt"
	else
		msg=$(printf '%s' "$out" | tr '\n' ' ' | cut -c1-300)
		printf '%s\n' "DIGEST $table error=\"dbdump exit=$rc: $msg\"" >>"$WORK/native-digest.txt"
	fi
done

# 逐行腿：--tables 只支持长键表且空表会报错，故逐表调用并容忍失败（失败即该表逐行腿缺省）。
: >"$WORK/native-rows.txt"
: >"$WORK/native-rows.err.txt"
for table in "Function Data" "Thunk Functions"; do
	if ! "$DBDUMP" "$GBF" --tables "$table" >>"$WORK/native-rows.txt" 2>>"$WORK/native-rows.err.txt"; then
		echo "LS6-NPP: WARN dbdump --tables '$table' 失败（空表或非长键），该表逐行腿缺省" >&2
	fi
done

# ---------------------------------------------------------------- 4) 逐表差分 + verify oracle
printf 'Function Data\t8351\nThunk Functions\t0\nThunk Functions#0\t0\n' >"$WORK/expect.txt"
diff_args=(
	--java-digest "$WORK/java-digest.txt"
	--native-digest "$WORK/native-digest.txt"
	--native-list "$WORK/native-list.txt"
	--only "$LS6_ONLY"
	--expect-file "$WORK/expect.txt"
	--max-diffs 20
	--out "$WORK/pair-diff.txt"
	--emit-verify-oracle "$WORK/verify-oracle.txt"
)
[ -s "$WORK/java-rows.txt" ] && diff_args+=(--java-rows "$WORK/java-rows.txt")
[ -s "$WORK/native-rows.txt" ] && diff_args+=(--native-rows "$WORK/native-rows.txt")
python3 "$DIFF_TOOL" "${diff_args[@]}"
pair_rc=$?
kept=$(grep -c '^DIGEST ' "$WORK/verify-oracle.txt" || true)
total=$(grep -c '^DIGEST ' "$WORK/java-digest.txt" || true)

# ---------------------------------------------------------------- 5) dbdump --verify（判定在 Rust）
# --verify 拒绝 count=0 与缺表条目，故 oracle 只取 Java 腿里 count>0 的表（由差分脚本生成）。
{
	echo "# LS-6 npp 腿 verify（provenance）"
	echo "# tag=npp"
	echo "# source-project=$PROJ"
	echo "# database=$GBF"
	echo "# db-bytes=$(stat -c %s "$GBF" 2>/dev/null || stat -f %z "$GBF")"
	echo "# db-sha256=$(sha256sum "$GBF" | cut -d' ' -f1)"
	echo "# corpus=$CORPUS"
	echo "# corpus-bytes=$bytes"
	echo "# corpus-sha256=$sha"
	echo "# tables=Function Data,Thunk Functions,Thunk Functions#0"
	echo "# dbdump=$DBDUMP"
	echo "# command=$DBDUMP <db> --verify $WORK/verify-oracle.txt"
	echo "# oracle kept=$kept dropped=$((total - kept))（count=0 与缺表条目由差分脚本单独记为 EMPTY/ABSENT）"
} >"$WORK/verify.txt"
"$DBDUMP" "$GBF" --verify "$WORK/verify-oracle.txt" >>"$WORK/verify.txt" 2>&1
verify_rc=$?
echo "# exit=$verify_rc" >>"$WORK/verify.txt"

echo "LS6-NPP: verify_rc=$verify_rc pair_rc=$pair_rc（证据：$WORK）"
if [ "$verify_rc" -ne 0 ] || [ "$pair_rc" -ne 0 ]; then
	exit 1
fi
exit 0
