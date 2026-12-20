# `LS-7` `M0` 盘点：References 域表簇（schema / 键语义 / 动态表 / 读缝 / 写缝）

- 状态：**`M0` 盘点完成（docs-only，2026-12-20）**；开关骨架**只有建议、未落代码**（片设计 §6）。
- 基线：`84238e0d91c0c2fb18daa6d9954ec73a36c24a8d`（`master`）。
- **本文件不含新读数**：全部条目来自只读代码核对 + 引用既有证据（逐条给 file:line）。
- `M1`/`M2`/`M3` 未开工；前置 ① 判「未闭」、⑤ 判「部分」（片设计 §2.1）。

> 记号：**已验证** ＝ 有落盘证据且本目录未重跑（引用出处）；**代码已读** ＝ 只核对了实现位置、无行为取证；
> **未验证** ＝ 无任何证据。

## 1 表簇 schema

### 1.1 `FROM REFS`（`FromAdapter.FROM_REFS_TABLE_NAME`，`FromAdapter.java:33`）

| # | 列名 | Field | 宽度 | 编码要点 | 位置 |
|---:|---|---|---|---|---|
| 0 | `Number of Refs` | `IntField` | 4 B | 本列表条数（与 blob 内条数一致） | `FromAdapter.java:35-40`；写入 `RefListV0.java:522-525` |
| 1 | `Ref Data` | `BinaryField` | 变长 | 小列表整段 blob；**NULL = 大列表哨兵** | 同上；`FromAdapterV0.java:61-64` |

- Schema：`version=0`、键名 `From Address`、2 列类型序列 `2,5`（Int,Binary）（`FromAdapter.java:35-40`）。
- 建表：`handle.createTable(FROM_REFS_TABLE_NAME, FROM_REFS_SCHEMA)` —— **不带索引列**（`FromAdapterV0.java:38`）。

### 1.2 `TO REFS`（`ToAdapter.TO_REFS_TABLE_NAME`，`ToAdapter.java:39`）

| # | 列名 | Field | 宽度 | 编码要点 | 位置 |
|---:|---|---|---|---|---|
| 0 | `Number of Refs` | `IntField` | 4 B | 同上 | `ToAdapter.java:41-47` |
| 1 | `Ref Data` | `BinaryField` | 变长 | 同上；NULL = 哨兵 | 同上 |
| 2 | `Ref Level` | `ByteField` | 1 B | 列表内引用等级最大值（初值 -1） | `RefListV0.java:170-178`、`:516-518` |

- Schema：`version=1`、键名 `To Address`、3 列 `2,5,0`（`ToAdapter.java:41-47`）；建表不带索引列（`ToAdapterV1.java:49`）。
- 两语料清单一致：`TO REFS ver=1 key=3 fields=2,5,0`。

### 1.3 `BigRefList_<hex>` / `FromBigRefList_<hex>`（`BigRefListV0`，`BigRefListV0.java:40-54`）

| # | 列名 | Field | 宽度 | 编码要点 | 位置 |
|---:|---|---|---|---|---|
| — | 键 `RefID` | `LongField` | 8 B | `table.getMaxKey()+1`（负数回 0） | `:202-206` |
| 0 | `Address` | `LongField` | 8 B | **索引列**；对端地址键 | `:207`；索引 `:100-101` |
| 1 | `Flags` | `ByteField` | 1 B | `RefListFlagsV0` 位域 | `:208-210` |
| 2 | `Type` | `ByteField` | 1 B | `RefType.getValue()` | `:211` |
| 3 | `OpIndex` | `ByteField` | 1 B | 操作数下标（byte） | `:212` |
| 4 | `SymbolID` | `LongField` | 8 B | 原值（可为 -1） | `:213` |
| 5 | `Offset` | `LongField` | 8 B | offset/shift 值（无则 0） | `:214` |

- Schema：`version=1`、键名 `RefID`、6 列 `3,0,0,0,3,3`（`:44-47`）；两语料清单同值。
- 建表：`createTable(getTableName(), BIG_REFS_SCHEMA, new int[] { ADDRESS_COL })`（`:100-101`）⇒ 索引兄弟 `#0`。
- **表名**：`(isFrom ? "From" : "") + "BigRefList_" + Long.toHexString(key)`（`:122-125`）⇒ 两个名字族；
  小写十六进制、无前导零、长度随地址键变化。
- **生命周期**：追加触发阈值转换时建表（`RefList.java:94-105`）并把主行 `Ref Data` 置 NULL（`:460-470`）；
  清空时 `table.deleteAll()` + `deleteTable(name)` + `adapter.removeRecord(key)`（`:337-343`）。

## 2 键形状与三种键来源

### 2.1 键型

| 对象 | 语料清单原文 | 键型 | Rust 声明 | 状态 |
|---|---|---|---|---|
| `FROM REFS` | `key=3` | `0x03` `LongField` | `KeyOrder::for_key_type(0x03)` = `[(8,true)]`（`native/ghidra-native/src/db/table.rs:104-108`） | **代码已读** + 清单 `reader=ok` |
| `TO REFS` | `key=3` | `0x03` `LongField` | 同上 | **代码已读** |
| `BigRefList_<hex>` | `key=3` | `0x03` `LongField` | 同上 | **代码已读** |
| `BigRefList_<hex>#0` | `key=51` | `0x33` `IndexField(Long,Long)` | `table.rs:109-113` = `[(8,true),(8,true)]` | **代码已读**；本域未取证 |
| `FromBigRefList_<hex>` | absent | `0x03`（同 schema） | 同上 | **未验证**（代码路径存在，语料未出现） |

- `key_shape`：`0x03` 走定长 8 B、`0x33` 走定长 16 B（`native/ghidra-native/src/db/btree/fieldkey.rs:96-127`）；
  `reader_can_open` 由它判定（`native_reader.rs:148`）。
- 本片**不碰** `fieldkey` 短键缝，也不碰 `0x00`/`0x04` 非长键分支。

### 2.2 三种键来源

| 表/字段 | 键 = ? | 证据 |
|---|---|---|
| `FROM REFS` / `TO REFS` 行键 | `AddressMap` 地址长键：`addrMap.getKey(addr, true)` | `RefListV0.java:86-89`（from）、`:67-70`（to）；查表侧 `getKey(addr, false)`（`ReferenceDBManager.java:1560-1568`） |
| `BigRefList_*` 行键 | `table.getMaxKey() + 1`（负数回 0） | `BigRefListV0.java:202-206` |
| 动态表名 `<hex>` | 该列表自身地址键的十六进制 | `BigRefListV0.java:122-125` |
| `Ref Data` blob 内 `symbolID` | `Symbols` 行键原值 | `RefListV0.java:541-543`、`:553-555` |

> 三种来源都不是 `Table.getKey()`：地址键归地址图（`LS-4`/`UC-C1`），大列表键由 Java 算 `maxKey+1`，
> `symbolID` 是他表键。内核只保证"给定键的字节原值往返"（片设计 §1.2 的 K1/K2）。

### 2.3 行体两形态与哨兵

| 形态 | 主行 `Ref Data` | 真数据位置 | 证据 |
|---|---|---|---|
| 小列表 | 非 NULL（blob） | 主行 | `RefListV0.java:533-560` |
| 大列表 | **NULL** | 动态表 `BigRefList_<hex>` / `FromBigRefList_<hex>` | `FromAdapterV0.java:61-64`；`ToAdapterV1.java:76-79`；`BigRefListV0.java:108-110`、`:460-470` |

- 阈值：`RefList.BIG_REFLIST_THRESHOLD = 1700`（`RefList.java:29`）；触发条件是
  `getNumRefs() + newSpaceRequired >= 1700`（`:96`）⇒ 实测动态表的行数都 ≥ 1700（§3.1）。
- **NULL 不是空列表**：`BigRefListV0` 构造时遇到 `Ref Data != null` 直接抛
  `IllegalArgumentException("Invalid reference record")`（`:108-110`）。

## 3 两语料表数 / 行数

### 3.1 表数与行数（`-noanalysis` 基线，2026-12-09 快照）

出处：`docs/programdb/evidence/l2-mem/20261209-n8/{npp-n9,shell32-n1}/tables.txt`。

| 表 | npp（`tables.txt:行`） | shell32（`tables.txt:行`） |
|---|---|---|
| `FROM REFS` | **32,870 行**，`ver=0`、`root=600`、`key=3`、`reader=ok`（`:32`） | **73,556 行**，`ver=0`、`root=565`、`reader=ok`（`:33`） |
| `TO REFS` | **18,111 行**，`ver=1`、`root=598`、`reader=ok`（`:33`） | **43,416 行**，`ver=1`、`root=567`、`reader=ok`（`:34`） |
| `BigRefList_20000000003fcfa0` | **1,707 行**，`ver=1`、`root=1115`、`reader=ok`（`:99`） | — |
| `BigRefList_<hex>#0`（同表） | `root=1118`、`rows=-`、`reader=unsupported`（`:100`） | — |
| `BigRefList_20000000005fdaec` | — | **2,594 行**，`root=1111`（`:100`） |
| `BigRefList_20000000006e5ad8` | — | **2,522 行**，`root=1166`（`:102`） |
| `BigRefList_2000000000233d50` | — | **2,089 行**，`root=1233`（`:104`） |
| `BigRefList_20000000006e5bac` | — | **1,948 行**，`root=1352`（`:106`） |
| `BigRefList_20000000006e5ae0` | — | **1,730 行**，`root=1458`（`:108`） |
| 各 `#0` 索引兄弟 | 1 个，`key=51`、`rows=-`、`reader=unsupported`（`:100`） | 5 个，`key=51`、`rows=-`、`reader=unsupported`（`:101,103,105,107,109`） |
| `FromBigRefList_*` | **absent** | **absent** |

合计（只算三类主表）：

| 语料 | `FROM REFS` | `TO REFS` | `BigRefList_*` | 合计 | DA148 记 |
|---|---:|---:|---:|---:|---|
| npp | 32,870 | 18,111 | 1,707 | **52,688** | 「52k」 |
| shell32 | 73,556 | 43,416 | 10,883（2,594+2,522+2,089+1,948+1,730） | **127,855** | 「128k」 |

- References 域在两语料合计 **4 / 12 个条目**（npp：`FROM`、`TO`、1×`BigRefList` + 1×`#0`；
  shell32：`FROM`、`TO`、5×`BigRefList` + 5×`#0`）。
- 两语料表总数：npp **100**、shell32 **108**（分布见 `evidence/ls6-m0/20261220-inventory/report.md` §3.1，
  同一快照）。
- **`#0` 的 `reader=unsupported` 是 LS-4 `M1` 之前的口径**（当时 `reader_can_open` 要求 `key_type==3`），
  **不得当作现状**；`M1` 必须复跑。

## 4 索引 backing tables 清单

| 主表 | 索引列 | 索引兄弟 | 键型 | 建表位置 | 语料状态 |
|---|---|---|---|---|---|
| `FROM REFS` | 无 | **无** | — | `FromAdapterV0.java:38`（无 `new int[]`） | 两语料各 1 条 |
| `TO REFS` | 无 | **无** | — | `ToAdapterV1.java:49`（无 `new int[]`） | 两语料各 1 条 |
| `BigRefList_<hex>` | 0 `Address` | `BigRefList_<hex>#0` | `0x33` | `BigRefListV0.java:100-101` | npp 1、shell32 5；`#0` 快照 `reader=unsupported` |
| `FromBigRefList_<hex>` | 0 `Address` | `FromBigRefList_<hex>#0` | `0x33` | 同上（同代码路径） | 两语料 absent |

- 索引读触发点：`BigRefListV0.getRef(Address,int)` → `table.findRecords(addrField, ADDRESS_COL)`
  （`BigRefListV0.java:310-318`）。
- 索引写：主表行走 `NativeTableStorage.put` 后，索引项由 `FieldIndexTable.tryNativeMaintain` 维护
  （`FieldIndexTable.java:310-355`）；`0x33` 已 routed。
- 本片索引兄弟都是 `0x33`（Long,Long），**不含 Byte 分量** ⇒ DA213 §7.1.3 的 `0x30`/`0x80` 债务不触发。

## 5 既有 digest（**不是** `LS-7` 立目）

| 来源 | 语料/口径 | 表 | 行数 | `keyfnv` / `bodyfnv` | 判定 |
|---|---|---|---:|---|---|
| `evidence/l1-tables/20261208-0224-table-report-scale/` | npp **全分析**库（45,072,384 B），native 三开关同开 | `FROM REFS` | **128,286** | `6b35b2dad826c172` / `be2ee3ab555a5dfb`（Java=Rust） | **已验证（digest 对）**；但口径是全分析、不是 `LS-7` 立目 |
| 同上 | 同上 | `TO REFS` | **55,199** | — | **无 digest**（`dbdump-digest.txt` 只含 10 张点名表） |
| 同上 | 同上 | 6×`BigRefList_*` | 2,122 / 1,708 / 3,470 / 2,383 / 4,055 / 3,471（合计 17,209） | — | **无 digest**；`#0` 全 `reader=unsupported`（LS-4 `M1` 前） |
| `evidence/l1-tables/20261208-0148-table-report-analysis/` | npp 全分析、`TableReport` | `FROM REFS` / `TO REFS` / 6×`BigRefList_*` | 同上一行 | — | **已验证（引擎归属）**：`engine=native`（62 表 / 57 native） |
| `evidence/l2-mem/20261209-n8/*/summary.txt` | 两语料 `-noanalysis` ON/OFF | —（只含 `ADDRESS MAP` / `File Bytes`，`tables=2`） | — | — | **不含 References 域** |

⇒ 直接缺口：`FROM REFS`/`TO REFS` 的 **`-noanalysis`** digest 对没有；`BigRefList_*` 主表与 `#0` 的 digest 没有；
`FromBigRefList_*` 全无证据。这是前置 ① / ⑤ 的缺口（片设计 §2.2）。

## 6 读缝 / 写缝（逐项）

### 6.1 读

| # | 缝 | 作用 | 位置 | 状态 |
|---:|---|---|---|---|
| R1 | `DbCache<RefList>`（100） | 地址键 → 列表对象 | `ReferenceDBManager.java:60-61`、`:79-80`、`:1560-1568` | **代码已读** |
| R2 | `Table.getRecord(long)` | 主行点查（长键） | `FromAdapterV0.java:58-67`；`ToAdapterV1.java:73-82` | **代码已读**；`FROM REFS` 有全分析摘要（§5） |
| R3 | `AddressKeyIterator` → `Table.longKeyIterator` | 地址键序迭代（含界/起点/探针） | `AddressKeyIterator.java:167`、`:179`、`:191`、`:204`；`Table.java:2878-2889` | **代码已读** |
| R4 | `NativeIndexFieldIterator`（`0x33`） | `BigRefList_*#0` 的 `Address` 列查找 | `NativeIndexFieldIterator.java:53`、`:74`；`FieldIndexTable.java:437-455` | **代码已读**；本域未取证 |
| R5 | `table.iterator()` | 大列表引用枚举（`RefID` 序） | `BigRefListV0.java:294`、`:321-323`、`:493` | **代码已读** |
| R6 | `getDBHandle().getTable(name)` | 动态表按名打开 | `BigRefListV0.java:111-115` | **代码已读** |
| R7 | `dbdump --list/--digest/--verify` | 无 JVM 取证入口 | `native/ghidra-native/src/dbdump.rs:33-40`；`native_reader.rs:148`、`:355`、`:453` | **已验证**（§5 的摘要由它产出） |

### 6.2 写

| # | 项 | 位置 | 状态 |
|---:|---|---|---|
| W1 | 小列表行写：`createRecord(key)` → `Number of Refs`/`Ref Data` → `putRecord` | `RefListV0.java:100-110`、`:522-531` | **代码已读** |
| W2 | blob 追加（纯内存拼接后整行回写） | `RefListV0.java:169-189`、`:533-560` | **代码已读**（留 Java） |
| W3 | 行删：`table.deleteRecord(key)` | `FromAdapterV0.java:94-97`；`ToAdapterV1.java:111-114` | **代码已读** |
| W4 | 大列表转换：`checkRefListSize` → 建表 → 重写主行为 NULL | `RefList.java:94-105`；`BigRefListV0.java:92-102`、`:460-470` | **代码已读**（所有权待裁定） |
| W5 | 大列表行写：`maxKey+1` 键 + 6 列 | `BigRefListV0.java:196-215` | **代码已读** |
| W6 | 大列表清空：`deleteAll` + `deleteTable` + 删主行 | `BigRefListV0.java:337-343` | **代码已读**（所有权待裁定） |
| W7 | 索引维护写（`Address` 列） | `FieldIndexTable.java:310-334` | **代码已读** |
| W8 | 索引句柄跨 undo/redo（DA214） | `Table`/`IndexTable` native reset 路径；DA214 | **已验证**（`UnionDBIndexHandleUndoRedoTest` 红→绿；SM `1189/0/3`，DA214 时点） |

## 7 逐表 digest 差分对做法（`M1`/`M3` 的执行口径）

### 7.1 工具与分工

| 层 | 工具 | 用途 | 现状 |
|---|---|---|---|
| 主表（长键） | `Ghidra/Framework/DB/ghidra_scripts/TableDigest.java` | 每行 key 8 B 大端 + 每列 4 B 大端长度（`-1`=null）+ 值字节，FNV-1a 64 | 已有 |
| 索引兄弟 | `Ghidra/Framework/DB/ghidra_scripts/TableRawDigest.java` **`-StoredKeys`** | 按 `IndexField.write` 的存储编码序列化键（4 B 前缀 + 值 + pk） | 已有（DA218 定稿 `storedkeys` 模式） |
| 无 JVM 侧 | `dbdump --list` / `--digest` / `--verify` | 出 `count`/`keyfnv`/`bodyfnv`，`--verify` 对 oracle 判定并以退出码表达 | 已有 |
| 构造负载 | `DBHandle.saveAs` 产真实落盘 `.gbf`（`LS-5c` M3 先例） | 触发 ≥1700 转换、from/to 两侧、删除到空 | 形态已有，`LS-7` 脚本未写 |
| 编排 | 照 `docs/programdb/tools/run-ls5c-rawtable-pair.ps1` / `run-l2-baseline-pair.ps1` | 复制工程 → 写负载 → 取最新 `.gbf` → Java oracle → `dbdump --verify` | `LS-7` 脚本 `run-ls7-references-pair.ps1` **未写**（`M1` 交付） |

### 7.2 逐表做法

| 表 | npp | shell32 | 兜底 |
|---|---|---|---|
| `FROM REFS` | 主锚点：`-noanalysis` 库 `TableDigest.java 'FROM REFS'` vs `dbdump --digest 'FROM REFS'`；32,870 行（pin 后复跑） | 同判 73,556 行（pin 后） | 不需要 |
| `TO REFS` | 18,111 行同判 | 43,416 行同判 | 不需要 |
| `BigRefList_<hex>` | **按 `dbdump --list` 实际出现枚举**（本快照 1 张 / 1,707 行） | 同（本快照 5 张 / 10,883 行） | 若 pin 后语料不再产出大列表，用构造负载补（≥1700 条） |
| `BigRefList_<hex>#0` | 索引键：`TableRawDigest.java -StoredKeys` vs `dbdump --verify`；键多重集 == 主表 `Address` 列编码值多重集 | 同（5 张） | 同上 |
| `FromBigRefList_<hex>` | absent ⇒ 记"不存在" | absent ⇒ 同 | 构造负载：from 侧 1 个地址写 ≥1700 条引用 |
| 哨兵形态 | 统计 `Ref Data IS NULL` 的主行数，与动态表张数配对比较 | 同 | 构造负载显式覆盖"刚好 1700"边界（1699 / 1700 / 1701） |

### 7.3 判定与落盘

1. **判定在 Rust**：`dbdump --verify` 退出码；脚本不按文本判 PASS/FAIL（`run-ls5c-rawtable-pair.ps1:20-27`）。
2. **同库同腿**：Java oracle 与 `dbdump` 必须读**同一个** `.gbf`（`store-manifest.json` 记 bytes/FNV/SHA，仅作配对标识，
   不作门禁——DA218 已裁定 `.gbf` 无字节级确定性）。
3. **0 行/缺表不冒充通过**：报告必须分列"空表形状"、"absent"与"行等价"三种结论；
   `FromBigRefList_*` absent 只能记"不存在"，**不得**写"行等价 PASS"。
4. **动态表名不作硬编码**：判据里的表名列表由 `dbdump --list` 派生；报告须贴出实际名字清单。
5. 目录与 provenance 头按片设计 §4.3。

## 8 验证状态总表

| 结论 | 状态 | 依据 |
|---|---|---|
| 三族 schema / 列型 / 键名 / 版本 | **代码已读** | §1 |
| `FROM REFS`/`TO REFS` 两语料 `reader=ok`、行数 | **已验证** | §3.1 两清单 |
| `BigRefList_*` 两语料存在性/行数（1 张 / 5 张） | **已验证** | §3.1 |
| `FROM REFS` Java↔Rust 行摘要相等 | **已验证（全分析库 128,286 行）** | §5 |
| `FROM REFS`/`TO REFS` `-noanalysis` digest 差分对 | **未验证** | §5 |
| `BigRefList_*` 主表 digest | **未验证** | 无证据 |
| `BigRefList_*#0` `reader=ok` + 键摘要 | **未验证**（只有 LS-4 `M1` 前 `unsupported` 快照） | §3.1、§4 |
| `FromBigRefList_*` 存在性 | **未验证**（两语料 absent；代码路径在 `:122-125`） | §2.1、§3.1 |
| `Ref Data` NULL 哨兵与动态表配对形态 | **未验证** | §2.3 |
| 写路径（小列表/大列表/转换/删表）等价 | **未验证** | `M2` 才做 |
| 键来源（K1 地址键 / K2 `maxKey+1`） | **代码已读** | §2.2 |
| 事件 9 类位置（含 4 类跨域） | **代码已读** | 片设计 §1.4 |
| 开关骨架与单测 | **未落（只有建议）** | 片设计 §6 |
| `0x30`/`0x80` Byte 分量界读 | **未验证且本片不触发** | DA213 §7.1.3；片设计 §5.3 第 5 条 |

## 9 未跑项 / 未取证

1. `cargo build --release` / `dbdump` 构建：未跑（本单无 Rust 改动）。
2. `dbdump --list/--digest/--verify`：未跑（需 npp/shell32 落盘库与 `dbdump`）。
3. `analyzeHeadless` + JDK 25 跑 `TableDigest.java` / `TableRawDigest.java`：未跑。
4. `:DB:test` / `:SoftwareModeling:test`：未跑（`M1` 动工前按片设计 §7.2 重钉）。
5. 开关骨架与单测：未写、未跑（本单 docs-only）。
6. **语料 pin**：npp 已 pin v8.9.8.1（exe 8,546,288 B / `C52C9ED2…B3CF`，DA218）；
   **shell32 只知 `bytes=8306176`，版本与 sha256 未 pin ⇒ 未取证**；2026-12-09 快照所用 npp 版本未单独 pin。
7. `FromBigRefList_*` 的真实落盘形态（表名、表序、`#0` 是否同建）：未取证。
8. 动态表所有权（片设计 §2.4 的 A/B/C）：未裁定，未实施。
