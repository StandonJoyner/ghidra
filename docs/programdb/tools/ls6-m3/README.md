# LS-6 `M3` 出口取证工具（产品零改动）

本目录是 `LS-6`（Function 域）`M3` 的**出口取证工具**，形态照 `docs/programdb/tools/ls8-m3/`。
**不改产品代码、不改 ABI（`0x0001_0006`）、不改 `.gbf` 布局、不改任何开关默认**；复用 `M1`/`M2` 已关账的探针与
`LS-8` 已跑通的掩码比对，不复制、不修改它们的判据。

## 2026-12-22 裁定的口径（与本次 patch 的设计订正一致）

| # | 裁定 | 落点 |
|---|---|---|
| A | 退役 `§4.2-1` 的「`Thunk Functions` shell32 169 行」：第二语料已由 DA226 定为 `node.exe`、shell32 记 STOP。改为「按语料实际行数判：负载前 0 行记 **EMPTY**（只验空表形状，不作行等价），负载后 1 行作**正例**」 | 本脚本 `# --- 1) pre-payload shape` 与主表/索引 digest 比对 |
| B | 「关全部 native 开关」钉死为**行级两开关** `nativeFunctionRowCodec` + `nativeL2IndexRow`；C7 三个全局开关（`nativeBufferMgr` / `nativeManaged` / `nativeTable`）**恒 true**，不得关（`nativeMem.enabled=false` 构造期直接 `T1: compatibility mode removed`，`MemoryMapDBBase.java:258-263`）。依据：DA226 §一.2 + `ls6-m1`/`ls6-m2` 既有脚本口径 | `set_leg()` 与 `# --- 3) cross-engine reopen` |
| C | `M3` **不建标签负载**：`D1` 已定标签两表未接、`M2` 没背这件事，`M3` 也不为凑判据去接。标签两表**不在本片 `M3` 出口内**，随 `D1` 另单，登记为遗留，**不写通过** | `before-shape-$TAG.txt` 的 `tag-table:` 行（只记 ABSENT/PRESENT，不作等价） |
| D | 非退化基线钉 **`:DB:test` 643/0/0/30**、**`:SoftwareModeling:test` 1205/0/0/3**（第 4 个 skip 是 `dbdump` 未暴露造成的环境 skip，暴露后该例 PASS ⇒ 等价 `0/0/3`）；`638/6/0/30`（`d125fc99`，DA219）是历史值，不用于本判据。「动工前同 run 复跑为准」，失败集 `new=0 gone=0` | `run-ls6-m3-nondegradation.sh`（`RECORD=1` 先落基线，再 gate） |
| 加项 | 「全库逐字节」沿用 `LS-8` 形态作**本片加项**，掩码逐字沿用 DA186 Q4=a 的 7 组（`ls8-m3/full_db_mask_compare.py`，**不复制、不放宽**）；它**不是**设计 `§4.2` 条目，也不能替代判据 4 的四层 digest | `run-ls6-function-m3-pair.sh` 的 `full-db-mask-$TAG.txt` |

## 文件

| 文件 | 作用 |
|---|---|
| `run-ls6-function-m3-pair.sh` | 每语料两腿编排：负载前空表/缺表形状 → 可写趟（复用 `ls6-m2/FunctionWritePayload.java`）→ 只读 digest（主表 + `#0` 索引）→ 两次 `dbdump --verify` → 跨引擎重开（行开关关）→ 跨腿 digest/PAYLOAD 差分对 → 表数对账 → 全库掩码（加项）→ 报告 |
| `run-ls6-m3-nondegradation.sh` | 判据 5：native 口径跑 `:DB:test` + `:SoftwareModeling:test`，按 JUnit XML 判 643/0/0/30 与 1205/0/0/3、失败集 `new=0 gone=0` |
| `README.md` | 本文件 |

## 用法

```bash
# 判据 1–4 + 加项，每语料一次（两语料 = 两次调用，同一 EVIDENCE 根）
TAG=npp SOURCE_PROJECT=/path/to/proj PROGRAM=notepad++.exe \
EVIDENCE=/path/to/evidence/20261222-m3 \
HEADLESS=/path/to/ghidra/support/analyzeHeadless DBDUMP=/path/to/dbdump \
DLL=/path/to/libghidra_native_db.so \
SCRIPTS=/path/to/ghidra/docs/programdb/tools/ls6-m2 \
TABLE_SCRIPTS=/path/to/ghidra/Ghidra/Framework/DB/ghidra_scripts \
CORPUS=/path/to/notepad++.exe EXPECT_CORPUS_SHA256=<pin> \
./run-ls6-function-m3-pair.sh

# 判据 5（与 pair 同 run；先 RECORD 再 gate）
EVIDENCE=/path/to/evidence/20261222-m3 RECORD=1 ./run-ls6-m3-nondegradation.sh
EVIDENCE=/path/to/evidence/20261222-m3 \
BASELINE_JSON=/path/to/evidence/20261222-m3/nondegradation-baseline.json \
./run-ls6-m3-nondegradation.sh
```

- `SOURCE_PROJECT` 下需已有 `ls6-m1.rep`（`PROJECT_NAME` 可覆盖）与一次 `-noanalysis` 导入。
- 每腿把 `SOURCE_PROJECT` **完整复制**到 `$WORK/<TAG>/<A|B>/`（默认 `build/ls6-m3/$TAG`）再写；源工程永不写入。
- 两腿差异面只有 `nativeFunctionRowCodec` + `nativeL2IndexRow`；全局 C7 三开关两腿都开。
- 退出码：`0`=全中；`1`=FAIL（任一条不中，**不降级成 warning**）；`3`=ENV-GAP（缺 JDK/Ghidra/`dbdump`/DLL/探针/掩码工具）。

## 判据映射（`§4.2` 五条 + 加项）

| # | 判据（订正后原文） | 工具落点 | 不中后果 |
|---|---|---|---|
| 1 | 行等价：`Function Data` 主表 digest 两腿逐字节同；`Thunk Functions` 按语料实际行数判（负载前 0 行 EMPTY、负载后 1 行正例）；构造负载腿同 | `main-digest-diff-$TAG.txt`、`index-digest-diff-$TAG.txt`、`payload-diff-$TAG.txt` | fatal |
| 2 | 零行/缺表兜底：负载前 `Thunk Functions` 只验空表形状（`ver`/`root=-1`/`rows=0`）；标签两表 absent 只证「不存在」 | `before-shape-$TAG.txt`（`dbdump --list`） | 形状不符 fatal；标签只记 ABSENT，不作等价、不算失败 |
| 3 | 跨引擎互读：内核写 → 关两行级开关重开同一 `.gbf`，Java 读回逐字节同；Java 写 → `dbdump --verify` 同值 | `cross-engine-$TAG.txt` + `legB/reopen-*-digests.txt` + `legA/*-verify.out` | fatal |
| 4 | 无 JVM 读：`dbdump --verify` 对同一落盘库与 Java oracle 一致（四层 digest）；主表 `TableDigest.java`、索引兄弟 `TableRawDigest.java -StoredKeys` | 每腿 `main-oracle.txt` / `index-oracle.txt` / `*-verify.{out,err}` / `verify.txt` | `--verify` 非 0 即 fatal |
| 5 | 非退化：native 口径 643/0/0/30、1205/0/0/3，失败集 `new=0 gone=0` | `run-ls6-m3-nondegradation.sh` + `nondegradation-report.md` | fatal |
| 加项 | 全库逐字节（DA186 Q4=a 掩码，沿用不扩） | `full-db-mask-$TAG.txt` | 非 `MASKED-IDENTICAL` 即 fatal |

**「表数」层的落地口径**：`dbdump --verify` 的 oracle 只装 `DIGEST` 行，解析器拒绝 `missing=1`、比较器拒绝 `count=0`
（`native_reader.rs:840-844`、`:932-939`），所以「表数」不由 `--verify` 承担，改由 `dbdump --list` 与 Java oracle 对账：
两腿表数相等，且 oracle 里的每张表在 `--list` 里的 `rows=` 等于 oracle 的 `count=`（`table-count-$TAG.txt`，不中即 fatal）。

## 腿形状（裁定 B）

| 腿 | `nativeFunctionRowCodec` | `nativeL2IndexRow` | C7 三全局开关 |
|---|---|---|---|
| `legA-<tag>`（java 写） | `false` | `false` | 恒 `true` |
| `legB-<tag>`（内核写） | `true` | `true` | 恒 `true` |
| `legB` 重开（跨引擎） | `false` | `false` | 恒 `true` |

`nativeMem.enabled=false` 会在构造期抛 `T1: compatibility mode removed`，故**不存在**「全关的 Java 引擎腿」；
`§3.7` 的纯 Java 回退句已随本 patch 订正（见片设计）。

## 产物（`$EVIDENCE` = `<YYYYMMDD>-m3/`）

- 每腿 `legA-<tag>/`、`legB-<tag>/`：`write-manifest.txt`、`payload-only.txt`、`main-digests.txt`、`index-digests.txt`、
  `main-oracle.txt` + `main-verify.{out,err}`、`index-oracle.txt` + `index-verify.{out,err}`、`verify.txt`、
  `store-manifest.json`、`source-hashes.json`、`report.md`、`*.log.cmd`、`*-payload.log` / `*-digest.log` / `*-index.log`；
  腿 B 另有 `B-reopen.log`、`B-reopen-index.log`、`reopen-main-digests.txt`、`reopen-index-digests.txt`。
- 根：`before-shape-<tag>.txt`、`main-digest-diff-<tag>.txt`、`index-digest-diff-<tag>.txt`、`payload-diff-<tag>.txt`、
  `cross-engine-<tag>.txt`、`table-count-<tag>.txt`、`full-db-mask-<tag>.txt`、`list-source|legA|legB-<tag>.txt`、
  `report-<tag>.md`、`source-hashes-<tag>.json`。
- `.gbf`、`project/`、`corpus/` 是可再生捕获，落 `build/ls6-m3/<tag>/`，**不入库**（`evidence/README.md:9-18`、`.gitignore:97-113`）。

`verify.txt` 带 provenance 头：`tag / leg / row-switches / source-project / source-db-sha256 / project / database /
db-sha256 / db-bytes / dll-sha256 / corpus / tables / rows / pre-payload-thunk / switch / counters / globals /
index-parity / verdict / oracle / dbdump / command / verify-exit / exit`。

## 工具契约坑（`ls6-m1`/`ls6-m2` 七条照留）

1. **headless 前缀**：先剥 `INFO  <Script>.java> ` 前缀，再剥尾部空白，最后剥 `(Script)` 后缀；**不要**行首锚定 `^DIGEST `。
2. **`null` 契约**：`prior=null` 不是空串、不是 `[]`；比较不合并写法（本工具只比 `PAYLOAD` 行）。
3. **脚本内不 `save`**：headless 持事务/锁，落盘由可写趟结束时代劳。
4. **oracle 头不带空格**：表名写成 `Function_Data,Thunk_Functions`、`table=Thunk_Functions#0`。
5. **跨腿比较排除 `WIRING`**：java 腿计数结构性为 0，只比 `PAYLOAD` 行。
6. **缺表记 `ABSENT`**：不折算成 `count=0`；`count=0` 只验空表形状。
7. **不用 `key >= 0` 守卫**：函数行键 = `symbolID`，可为负；本工具一律存在性/相等性判定。
8. **（本片新增）单行判据来源**：`Thunk Functions` 的期望行数 = 负载前实测行数 + 1（`M2` 负载建两条 thunk、清一条），
   不是硬编码常量；语料实际行数变了也能判。

## 与设计字面的差异（如实登记）

1. **不用 `DBHandle.saveAs`**：沿用 `M1`/`M2` 的「每腿独立工程副本 + headless 在可写趟末落盘」（`DA230` §六 偏差 1）。
2. **跨引擎不是「全关开关」**：按裁定 B 只关行级两开关；C7 已删 Java 内存runtime，全关打不开（`DA226` §一.2）。
3. **不做标签构造负载**：按裁定 C，标签两表随 `D1` 另单，本工具不写、不判等价。
4. **全库掩码是加项**：不作为 `§4.2` 条目，掩码集合从 `ls8-m3/full_db_mask_compare.py` 直接引用（其 sha256 记入
   `source-hashes-*.json`），不复制以免两处漂移、不放宽。
5. **判据 4 的「表数」层用 `--list` 对账**，理由见上；`--verify` 的四层 digest 仍是主判据。
6. **undo/redo strict 未纳入**：`M2` 残余（`DA232` §八），`M3` 出口判据未列，不在本工具内静默略过。

## 本沙箱的限制

本环境无 JDK 25 / Gradle / `dbdump` / Ghidra 发行树，**未跑真库**：两个脚本只做 `bash -n`、内嵌 Python `ast.parse`、
Java API 签名对照与桩件端到端冒烟（桩件不入库）。真实数字以 CI 的 `pair` + `nondegradation` 两个 job 为准。
