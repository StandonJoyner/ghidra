# LS-5c M3 — 五条出口取证（产品接线双腿 / 跨引擎 / 无 JVM）

状态：**NOT RUN LOCALLY**。本沙箱是 Linux，没有 JDK 25、没有 Windows `ghidra_native.dll`、
也没有 `dbdump` 可执行文件，因此本包只交付测试入口与证据文档，所有 rows/digest/verify 结果由
CI native 环境生成，**以 CI 为准**。

基线：M2 已合并进 master `ae92e19df06a12fd590808d3127fa96bab79249b`。本 patch 只新增测试与
证据文档，不改产品行为、不改 M1/M2 实现、不动 ABI/版本号、不改 decision-log。

## 1 逐条结论

| # | 判据（设计 §5） | 本包结论 | 依据 |
|---|---|---|---|
| 1 | 三表构造负载在 Java 腿与内核腿 digest 逐字节同 | **已实现，未跑（无法验证）** | `SignatureClusterProductWiringDiffTest#productWiringLegsAndNoJvmReadAgree` 断 rows/fields/SHA-256/行数/`Call Conv ID` 回指；本地无 JDK/DLL，未执行 |
| 2 | 两语料 0 行只验空表形状 | **已实现，未跑（无法验证）** | `empty-shape-{java,native}.txt` 只比 `version/keyType/fieldTypes/iteratorRows/mirrorCount`，**不声称行等价**；`root` 仅记录不参与比较（缓冲区 id 是分配器状态） |
| 3 | 跨引擎互读：Java 写 native 读、native 写 Java 读，同值 | **已实现，未跑（无法验证）** | native 写 → 关全部 native 开关重开同一 `.gbf`，Java B+ 树读回逐字节同；Java 写 → `dbdump --verify` 同值 |
| 4 | 无 JVM 读三表与 Java oracle 一致 | **现有能力足够，不需要扩 ABI；已接线，未跑（无法验证）** | `dbdump --digest/--verify` 已同时支持长键（`rows`）与短键（`rows_raw`）；`TableRawRowDigest.java` 自述是长键的超集 oracle；见 §4 |
| 5 | 非退化：DB 630/46/30、SM 1187/1/3，失败集与基线一致 | **引用，未复跑（以 CI 为准）** | 数字取自 M2 PR 的 native 全量 run；本 patch 只加 1 个 SM 测试，见 §7 |

第 4 条没有触发停车：现成 `dbdump` 能读三表（长键/短键两条 digest 分支都在
`native_reader::Database::digest()` 里），`TableRawRowDigest.java` 已按同一形状给出 Java oracle，
**没有新增内核导出、没有扩 ABI、没有改键形状语义**。若 CI 上仍失败，那是读取路径的真问题，
不是能力缺口。

## 2 测试入口与它断言什么

`Ghidra/Framework/SoftwareModeling/src/test/java/ghidra/program/database/data/SignatureClusterProductWiringDiffTest.java`

一个用例，两腿同构跑同一份构造负载：

- **Java 腿**：四个开关全关（签名开关 + `nativeTable` / `nativeBufferMgr` / `nativeManaged`）。
  `Calling Conventions` 经 `CallingConventionDBAdapterV0#getCallingConventionId` →
  `Table.putRecord`（M2 的 Java 回退分支）。
- **内核腿**：四个开关全开。同一 adapter 调用 → `Table.putRecordNativeFieldKey` →
  `NativeFieldKeyTable.put`。D1 活性自证：`Table#nativeFieldKeyWriterPutsForTest()` 必须为 3，
  Java 腿必须为 0。
- **负载**：3 个 calling convention（adapter 分配 id 2/3/4）+ 3 条 `Function Definitions`
  （`Call Conv ID` 指向刚分配的 CC 行）+ 3 条 `Function Parameters`（`Parent ID` 指向 FD 行）。
  覆盖 §5 判据 1 的父子与跨表回指，也覆盖停车条件④。
- 每腿把整库 `saveAs` 成落盘 `.gbf`（`build/ls5c-signature/m3/<leg>/`，不入库），随后：
  1. 比较两腿 rows/fields/SHA-256/行数/CC id 序列/回指名；
  2. 关全部 native 开关重开每腿 `.gbf`，用 **Java B+ 树**读回，要求与写时逐字节同（判据 3 的
     “内核写 Java 读”、判据 4 的 Java oracle）；
  3. 用同一批行算 `TableRawRowDigest` 形状的 `DIGEST … count/keyfnv/bodyfnv` 写 oracle
     （带 `# db basename/bytes/sha256/fnv` provenance），再跑
     `dbdump <gbf> --verify <oracle>`，要求 `RESULT: PASS`（判据 4；对 Java 腿即判据 3 的
     “Java 写 native 读”）。
- `dbdump` 取 `-Dls5c.m3.dbdump=<path>`，否则 `native/ghidra-native/target/release/dbdump[.exe]`；
  找不到时先写完证据再 `assumeTrue(false)` 跳过，证据里写明 `SKIPPED`，不会静默通过。

判据 2 的空表形状就在同一用例里：建表后、写行前记录三表形状，只比形状，不产生任何行等价结论。

## 3 与 §7.1.4「临时工程」裁定的偏差（须知情）

§7.1.4 裁定 M3 判据 1/3/4 用**临时工程 + analyzeHeadless**，理由是“同一份落盘 `.gbf` 被 Java 与
`dbdump` 共读”。本包按用户“基于 M1c 的 `SignatureClusterRecordDiffTest` 扩展”的指示，改成
JUnit 内 `DBHandle` 直接 `saveAs` 出**真实落盘 `.gbf`**，再被 Java 与 `dbdump` 共读：

- 满足裁定的实质理由（落盘、共读、非内存库）；不满足的是“工程副本 + headless 脚本”的外壳。
- 换来的是单条命令、无工程副本、无 `analyzeHeadless` 依赖，且能复用 M1c 的 rows/fields 形态。
- 若要求严格按 §7.1.4 的工程形态复跑，需另写 `MakeSignatureCorpus.java` 与 PS1 驱动；本包未做，
  请裁定是否补。

另有一处刻意的夹具收紧：`Function Definitions` 的 `Source Data Type ID` / `Source Sync Time` /
`Last Change Time` 在 fixture 里钉成常量。产品 `DataTypeManagerDB.addDataType` 走
`UniversalIdGenerator.nextID()` 与 `System.currentTimeMillis()`（`DataTypeManagerDB.java:2909-2917`、
`FunctionDefinitionDBAdapterV2.java:106-112`），两次跑必然不同，跨腿逐字节比较无从谈起。钉常量
是让比较有意义的唯一办法，**不改变写路径**；堵住的是“同工具两次运行”的噪声，不是被测行为。

## 4 第 4 条的能力核对（为什么不算扩 ABI）

- `dbdump --digest a,b,c`：`native_reader::Database::digest()` 对 `key_type==LONG` 走
  `rows()`（键按 8 字节大端入哈希），其它键型走 `rows_raw()`（节点键字节原样入哈希）
  （`native_reader.rs:453-483`），三表都在覆盖内。
- `dbdump --verify`：解析 `DIGEST` oracle，逐表比 count/keyfnv/bodyfnv，空表、缺表、坏行直接 FAIL
  （`native_reader.rs:816-1040`）。
- Java oracle：`TableRawRowDigest.java` 的 `fnvKey` 对 `LongField`/`ByteField` 取
  `getBinaryData()`（`LongField` 即 8 字节大端，`LongField.java:174-178`），body 按列
  “4 字节长度 + 字节”入哈希，与 Rust `hash_body()` 同形状；脚本头注释自述是长键表的超集 oracle
  （`TableRawRowDigest.java:17-40`）。测试内复刻同一形状，是因为该脚本是 `GhidraScript`，只能在
  Program 里跑。
- M0 已用同一对工具证明 `Calling Conventions`（短键）可读（`run-ls5c-rawtable-pair.ps1`）；长键
  两表是既有的 `rows()` 路径，本包只是第一次把三表放进同一份 oracle。

## 5 载荷与边界

- 三表：`Function Definitions`（3 行，键 1/2/3）、`Function Parameters`（3 行，键 1/2/3，
  父 1/1/2）、`Calling Conventions`（3 行，键 2/3/4，名 `ls5c_cdecl`/`ls5c_stdcall`/`ls5c_fastcall`）。
- 两表用 `db.createTable(name, schema)` 建（无二级索引，与 M1c 同）；产品里 FD 的 `0x33` 索引表
  是独立表，不在本片三表内，digest 也不含。
- **0xff 键不由产品路径产生**：`CallingConventionDBAdapterV0.removeFirstAvailableKey` 只分配到
  `Byte.MAX_VALUE`（`:89-102`），产品永远写不出 `0xff`。有符号键序仍由 M0 与 M1c 覆盖
  （设计 §6 风险 3）。本包不额外插 `0xff` 行，避免把夹具写路径混进产品接线证据。
- M1 边界不覆盖：type-6 满叶分裂未实现、变长记录超约 1014 字节被拒；本负载每表 3 条短名，
  body 远低于上限。

## 6 CI 运行命令（Windows，与基线同口径）

```powershell
# 1) 内核 DLL 与 dbdump（dbdump 由同一次 cargo build 产出）
cargo build --release --manifest-path native/ghidra-native/Cargo.toml
New-Item -ItemType Directory -Force Ghidra/Framework/DB/build/os/win_x86_64 | Out-Null
Copy-Item native/ghidra-native/target/release/ghidra_native.dll `
  Ghidra/Framework/DB/build/os/win_x86_64/ghidra_native.dll -Force

# 2) 只跑 M3；两个 init 脚本必须同时挂（native-mem 写 build-id 并设 DLL 路径，
#    native-table-module 打开 table engine 与模块 DLL）
.\gradlew.bat :SoftwareModeling:test `
  --tests "ghidra.program.database.data.SignatureClusterProductWiringDiffTest" `
  -I docs/programdb/tools/native-mem.init.gradle `
  -I docs/programdb/tools/native-table-module.init.gradle
```

测试自己设四个开关，无需额外 `-D`；可用
`-Dls5c.m3.evidenceDir=<绝对路径>`、`-Dls5c.m3.workDir=<绝对路径>`、
`-Dls5c.m3.dbdump=<dbdump.exe 绝对路径>` 覆盖默认落点（默认从 `user.dir` 向上找 `settings.gradle`
定位仓库根）。

## 7 证据文件

运行后写入 `docs/programdb/evidence/ls5c-signature/20261219-m3/`（PASS/FAIL 都写，红跑留证）：

| 文件 | 内容 |
|---|---|
| `rows-java.txt` / `rows-native.txt` | `table|keyHex|bodyHex`（body 为 `DBRecordCodec.encode` 的规范字节） |
| `fields-java.txt` / `fields-native.txt` | 可读字段行 |
| `digest-java.txt` / `digest-native.txt` | 行流 SHA-256 + 总行数 |
| `empty-shape-java.txt` / `empty-shape-native.txt` | 三表空表形状（含 `root` 记录，比较时去掉） |
| `oracle-java.txt` / `oracle-native.txt` | `# db …` provenance + 三表 `DIGEST` 行 |
| `nojvm-java.txt` / `nojvm-native.txt` | `dbdump --verify` 的 exit 与完整输出 |
| `summary.txt` | PASS/FAIL、开关、行数、digest、CC id、D1 计数、三条口径注记 |

静态文件：`store-manifest.json`（负载定义与期望行数，无 `.gbf`）、`source-hashes.json`。
`.gbf` 只在 `build/ls5c-signature/m3/` 下生成，已被 `.gitignore` 忽略，不入库。

## 8 基线影响（重要）

- `:DB:test` 不变（本 patch 未加 DB 测试）。
- `:SoftwareModeling:test` **+1 test**：
  - native 口径（`dbdump` 已构建）：takes 1187 → **1188**，failures 1，errors 0，skipped 3；
  - 裸口径：takes 1116 → **1117**，failures 82，errors 0，skipped 21 → **22**（native 门未过即跳过）。
- 判据 5 引用的 630/46/30 与 1187/1/3 是 **M2 PR 的 native 全量 run**，不受本 patch 影响；但本
  patch 合入后下一次全量对拍必须用新口径（按 §5“换构建/init/run 口径须先重钉基线”的同类规则，
  新增用例也应先重钉 takes/skipped），不能直接拿 1187 当基线判非退化。
- 引用数字可自洽核对（本次静态清点）：DB 626 → 630 = +4，正好是
  `NativeFieldKeyRowWiringTest` 的 4 个 `@Test`；SM 1176 → 1187 = +11，正好是
  `DataTypeSignatureNativeRowSwitchTest` 7（M1）+ `SignatureClusterRecordDiffTest` 1（M1c）+
  `SignatureClusterNativeRowWiringTest` 3（M2）。failures/skipped 未变，说明新增用例没带来新红。
- 失败集预期不变：DB 46 = `DBFixedKeyIndexedTableTest` 22 + `DBIndexedTableTest` 22 +
  `DBFixedKeySparseIndexedTableTest#testFixedKeySparseIndex` 1 +
  `NativeCodeRowCodecTest#rollbackUndoRedoStayReadableThroughBothPaths` 1；SM 1 =
  `UnionDBTest#testDeleteMany`。

## 9 未跑项与已知风险（CI 上的可能红点）

本地一律未跑：无 JDK 25、无 Windows DLL、无 `dbdump`。以下三点是本包**要证**的东西，不是已知通过项：

1. **Java B+ 树读内核写的长键树**：判据 3 的强口径。若 Java `LongKeyRecordNode` 读不了内核写出的
   长键叶，`readSaved` 会失败，证据会红。M2 只在 `Calling Conventions`（短键）上证过这条
   （`NativeFieldKeyRowWiringTest#switchOffKeepsNativeRowsAndJavaContinues`）。
2. **native 管理下的 `saveAs` 产物能被 `dbdump`（`gn_bmgr_open`）直接打开**：判据 4 的前提。
   M0 只验证过 Java 写出的 `.gbf`。
3. **`Table.getRecordCount()` 空表口径**：空表形状包含 `mirrorCount`，两腿必须一致（M2 C1 记账）。

任一处红都按真实缺陷报，不换成“替代指标”。若第 1 条红且判定为 Java 读侧缺口，需另开单（本片
不改产品读路径）。

## 10 未改动清单

- 产品代码：`CallingConventionDBAdapterV0`、`Table.putRecordNativeFieldKey`、
  `DataTypeSignatureNativeRowSwitch`、`NativeFieldKeyTable`、`NativeTableStorage` 全部未改。
- 内核：`gn_table_*` 导出、`ffi_table.rs`、`engine.rs`、`dbdump.rs`、`native_reader.rs` 未改；无新增导出。
- M1c 测试与证据：`20261219-m1c/*` 未改（测试文件哈希见 `source-hashes.json`）。
- 版本号、`.gbf` 布局、开关默认值、decision-log：未改。
