# LS-7 `M3` 出口取证工具（产品零改动）

本目录是 `LS-7`（References 域）`M3` 的**出口取证工具**，形态照 `docs/programdb/tools/ls6-m3/` 与
`docs/programdb/tools/ls8-m3/`。**不改产品代码、不改 ABI、不改 `.gbf` 布局、不改任何开关默认**；
复用 `M1`/`M2` 已关账的探针与构造负载、`LS-8` 已跑通的掩码比对，不复制、不放宽它们的判据。

判据原文见 `docs/programdb/design/l2-slice-references-design.md` §4.5（2026-12-23 补，docs-only）。
`§4.2` 仍是 `M1` 出口判据；`M3` 五条覆盖 `LS-6` `M3` 五条并适配本片，「全库掩码」在本片由加项升为条目。

## 文件

| 文件 | 作用 |
|---|---|
| `run-ls7-references-m3-pair.sh` | 每语料两腿编排：干净同源构建对账 → `M2` 构造负载可写趟 → 五入口 trace / 形态计数 / 主表 digest / `#0` digest → 两次 `dbdump --verify` → 跨引擎重开（关行级两开关）→ 跨腿差分对 → 表数对账 → 全库掩码 → `report.md` |
| `run-ls7-m3-nondegradation.sh` | 判据 5：native 口径跑 `:DB:test` + `:SoftwareModeling:test`，按 JUnit XML 判 `643/0/0/30` 与 `1205/0/0/3`、失败集 `new=0 gone=0`；支持 `RECORD=1` / `BASELINE_JSON` |
| `README.md` | 本文件 |

## 用法

```bash
# 判据 0–4，每语料一次（两语料 = 两次调用，同一 EVIDENCE 根）
TAG=npp SOURCE_PROJECT=/path/to/proj PROGRAM=notepad++.exe \
EVIDENCE=/path/to/evidence/20261223-m3 \
HEADLESS=/path/to/ghidra/support/analyzeHeadless DBDUMP=/path/to/dbdump \
DLL=/path/to/libghidra_native_db.so \
DB_JAR=/path/to/ghidra/Ghidra/Framework/DB/build/libs/DB.jar \
./run-ls7-references-m3-pair.sh

# 判据 5（与 pair 同 run；先 RECORD 再 gate）
EVIDENCE=/path/to/evidence/20261223-m3 RECORD=1 ./run-ls7-m3-nondegradation.sh
EVIDENCE=/path/to/evidence/20261223-m3 \
BASELINE_JSON=/path/to/evidence/20261223-m3/nondegradation-baseline.json \
./run-ls7-m3-nondegradation.sh
```

- `SOURCE_PROJECT` 下需已有 `ls7-m1.rep`（`PROJECT_NAME` 可覆盖）与一次 `-noanalysis` 导入。
- 默认 `SCRIPTS=../ls7-m2`（`ReferencesWritePayload.java`）、`PROBE_SCRIPTS=../ls7-m1`、
  `TABLE_SCRIPTS=<repo>/Ghidra/Framework/DB/ghidra_scripts`、`MASK_TOOL=../ls8-m3/full_db_mask_compare.py`。
- 每腿把 `SOURCE_PROJECT` **完整复制**到 `$WORK/<TAG>/<A|B>/`（默认 `build/ls7-m3/<TAG>`）再写；源工程永不写入。
- 两腿差异面只有 `nativeReferenceRowCodec` + `nativeL2IndexRow`；全局 C7 三开关两腿都开。
- 退出码：`0`=全中；`1`=FAIL（任一条不中，**不降级成 warning**）；`3`=ENV-GAP（缺 JDK/Ghidra/`dbdump`/DLL/探针/掩码工具/`DB.jar`）。

## 腿形状（§4.5）

| 腿 | `nativeReferenceRowCodec` | `nativeL2IndexRow` | C7 三全局开关 |
|---|---|---|---|
| `legA-<tag>`（Java 写） | `false` | `false` | 恒 `true` |
| `legB-<tag>`（内核写） | `true` | `true` | 恒 `true` |
| 跨引擎重开（每腿） | `false` | `false` | 恒 `true` |

`nativeMem.enabled=false` 会在构造期抛 `T1: compatibility mode removed`，故**不存在**「全关的 Java 引擎腿」。
构造负载沿用 `M2` 的 `ReferencesWritePayload.java`：stage A 强制关、建动态表；stage B 恢复启动值、行写/行删；
一次可写趟、趟末由 headless 落盘；脚本内不 `save()`、不用 `saveAs`。

## 判据映射（§4.5 五条 + 附加不变量）

| # | 判据 | 工具落点 | 不中后果 |
|---|---|---|---|
| 0 | 干净同源构建：DLL sha256 == `DB.jar` 内 `ghidra.native.kernel.sha256` | `kernel-consistency-<tag>.txt` | fatal |
| 1 | 行等价 + 跨引擎重开：两腿主表/`#0` digest 逐字节同；同一落盘库关行级两开关重开后 digest 逐条 `MATCH`、库 sha 不变；trace 排除 `LEG`/`TRACE-FNV` 后逐行同 | `main-digest-diff-<tag>.txt`、`index-digest-diff-<tag>.txt`、`cross-engine-leg{A,B}-<tag>.txt`、`read-trace-diff-<tag>.txt`、`trace-fnv-<tag>.txt` | fatal |
| 2 | 零行/缺表兜底 + 表数对账：两腿表数相等；每张表 `--list rows=` == oracle `count=`；每张动态主表及其 `#0` 行数相等；缺表记 `ABSENT` | `table-count-<tag>.txt`、`table-count-summary-<tag>.txt` | fatal |
| 3 | 无 JVM 读：每腿 main/index 各一次 `dbdump --verify`，两次 `exit 0`（四层 digest，不用整文件 sha） | 每腿 `verify.txt`、`main-oracle.txt`、`rawkey-oracle.txt` | `--verify` 非 0 即 fatal |
| 4 | 全库掩码：`MASKED-IDENTICAL`，只套 DA186 Q4=a 的 7 组既有掩码 | `full-db-mask-<tag>.txt` | 非 `MASKED-IDENTICAL` 即 fatal |
| 5 | 非退化：`:DB:test 643/0/0/30`、`:SoftwareModeling:test 1205/0/0/3`（最近 1210/0/0/4，锚点 + 一条允许 skip），失败集 `new=0 gone=0` | `run-ls7-m3-nondegradation.sh` + `nondegradation-report.md` | fatal |
| 附加 | `fallbackWarnings=0`；`Ref Data` NULL 主行 `null==paired`、`orphanNull=0` 且两腿相同；负键表在掩码范围内 | `invariants.txt`、`negative-key-mask-<tag>.txt` | fatal |

**「表数」层的落地口径**：`dbdump --verify` 的 oracle 只装 `DIGEST` 行，解析器拒绝 `missing=1`、比较器拒绝
`count=0`，所以「表数」不由 `--verify` 承担，改由 `dbdump --list` 与 Java oracle 对账（两腿表数相等，
oracle 每表 `count=` == `--list` 的 `rows=`，动态表 `#0` 行数 == 主表）。

## 已预先避掉的坑（`ls6-m1`/`ls6-m2`/`ls7-m1`/`ls7-m2` 教训）

1. **日志前缀/后缀**：先删尾随空白，再剥 `INFO  <Script>.java> ` 前缀，最后剥 ` (GhidraScript)` 后缀；
   锚定 `^DIGEST ` 只在这之后做（日志原文行首是前缀）。
2. **`null` 契约**：`Ref Data` 为 NULL 记 `rd=null`，不是空串；缺表记 `ABSENT`，**不折算成 `count=0`**。
3. **脚本内不 `save()`**：headless 持事务/锁，落盘由可写趟结束时代劳。
4. **oracle 头不带空格**：`tables=FROM_REFS,TO_REFS,dynamic=<n>`、`storedkeys=1`。
5. **trace 比较**：首行 `LEG` 与派生 `TRACE-FNV` 排除，FNV 由 Python 逐行重算覆盖（两值都要能复现）。
6. **`X#0` 的取法**：Java 侧不取 `getTable(name + "#0")`（恒 null）；索引兄弟走 `TableRawDigest.java`
   的 `getIndexedColumns()` + `indexIterator(0)`，Rust 侧由 `dbdump --list` 的 `X#0` 标签出行数。
7. **负键**：全程按表名（位模式字符串）比较，无 `key >= 0` 守卫、不用 `-1` 作无效哨兵；
   `FromBigRefList_fffffffffffffffe` 必须在 `--list` 与掩码输出里出现。
8. **独立布尔**：表数、行数、动态 `#0` 齐套、形态计数、掩码、跨引擎、trace、fallback 各一个布尔，
   不共用一个变量喂多条检查行。

## 产物（`$EVIDENCE` = `<YYYYMMDD>-m3/`）

- 每腿 `legA-<tag>/`、`legB-<tag>/`：`stage-a|b-manifest.txt`、`read-trace.txt`、`invariants.txt`、
  `main-digests.txt`、`index-digests.txt`、`index-digests-all.txt`、`main-oracle.txt` +
  `main-verify.{out,err}`、`rawkey-oracle.txt` + `index-verify.{out,err}`、`verify.txt`、
  `reopen-main-digests.txt`、`reopen-index-digests.txt`、`store-manifest.json`、`source-hashes.json`、
  `report.md`、`*.log.cmd`、`table-list.txt`。
- 根：`kernel-consistency-<tag>.txt`、`list-{source,legA,legB}-<tag>.txt`、`main-digest-diff-<tag>.txt`、
  `index-digest-diff-<tag>.txt`、`read-trace-diff-<tag>.txt`、`trace-fnv-<tag>.txt`、
  `invariants-diff-<tag>.txt`、`cross-engine-leg{A,B}-<tag>.txt`、`table-count-<tag>.txt`、
  `table-count-summary-<tag>.txt`、`full-db-mask-<tag>.txt`、`negative-key-mask-<tag>.txt`、
  `report-<tag>.md`、`source-hashes-<tag>.json`。
- `.gbf`、`project/`、`corpus/` 是可再生捕获，落 `build/ls7-m3/<tag>/`，**不入库**
  （`docs/programdb/evidence/README.md:9-18`、`.gitignore:97-113`）。

## 与设计字面的差异（如实登记）

1. **不用 `DBHandle.saveAs`**：沿用 `M1`/`M2` 的「每腿独立工程副本 + headless 在可写趟末落盘」。
2. **跨引擎不是「全关开关」**：按 §4.5 只关行级两开关；C7 已删 Java 内存 runtime，全关打不开。
3. **全库掩码是条目不是加项**：掩码集合从 `ls8-m3/full_db_mask_compare.py` 直接引用（其 sha256 记入
   `source-hashes-*.json`），不复制以免两处漂移、不放宽。
4. **判据 3 的「表数」层用 `--list` 对账**，理由见上；`--verify` 的四层 digest 仍是主判据。
5. **`undo/redo strict` 未纳入**：`M2` 残余（DA235 §七），`M3` 出口判据未列，不在本工具内静默略过。
6. **非退化不在 pair 内跑**：由 `run-ls7-m3-nondegradation.sh` 单独出数；Gradle 退出码只作记录。

## 本沙箱的限制

本环境无 JDK 25 / Gradle / `dbdump` / Ghidra 发行树，**未跑真库**：两个脚本只做 `bash -n`、
内嵌 Python `ast.parse`、以及桩件端到端冒烟（桩件不入库，覆盖各 fatal 分支的退出码）。
真实数字以 CI 的 `pair` + `nondegradation` 两个 job 为准。
