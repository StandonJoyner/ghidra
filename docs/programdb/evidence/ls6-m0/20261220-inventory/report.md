# `LS-6` `M0` 盘点：Function 域表簇（schema / 键语义 / 读缝 / 索引维护写缝）

- 状态：**`M0` 盘点完成（docs-only 部分，2026-12-20）**；开关骨架**未落**（待 DB 批次 2 合并后）。
- 基线：`d125fc992c1b07b5a0bbae717170ce3ac7307d46`（PR #16 `db46/batch3` 合并提交，DB 批次 2/3 已合入）。
  首次盘点基线为 `f66379a6`；2026-12-20 复检确认本文件引用的代码/证据路径在 `f66379a6..d125fc99` 区间内无改动。
- **本文件不含新读数**：全部条目来自只读代码核对 + 引用既有证据（逐条给 file:line）。
- `M1`/`M2`/`M3` 未开工；前置 ① 仍判「未闭」，⑤ 判「部分」（片设计 §2.1/§2.2）。

> 记号：**已验证** ＝ 有落盘证据且本目录未重跑（引用出处）；**代码已读** ＝ 只核对了实现位置、无行为取证；
> **未验证** ＝ 无任何证据。

## 1 表簇 schema

### 1.1 `Function Data`（`FunctionAdapter.FUNCTIONS_TABLE_NAME`，`FunctionAdapter.java:33`）

| # | 列名 | Field | 宽度 | 编码要点 | 位置 |
|---:|---|---|---|---|---|
| 0 | `Return DataType ID` | `LongField` | 8 B | 返回类型 id 原值 | `FunctionAdapter.java:55-59`；写入 `FunctionAdapterV3.java:117` |
| 1 | `StackPurge` | `IntField` | 4 B | | 同上 |
| 2 | `StackReturnOffset` | `IntField` | 4 B | | 同上 |
| 3 | `StackLocalSize` | `IntField` | 4 B | | 同上 |
| 4 | `Flags` | `ByteField` | 1 B | bit0 varargs / bit1 inline / bit2 no-return / bit3 custom storage / bit4-6 signature source | `FunctionAdapter.java:45-51`、`:98-104` |
| 5 | `Calling Convention ID` | `ByteField` | 1 B | `Calling Conventions`（`LS-5c`，键 `0x00`）行键原值 | `FunctionAdapter.java:42`；写入 `FunctionAdapterV3.java:119-120` |
| 6 | `Return Storage` | `StringField` | 变长，可 null | V3 新增列 | `FunctionAdapter.java:55-59` |

- Schema 常量：`version=3`、键名 `ID`、7 列类型序列 `3,2,2,2,0,0,4`（`FunctionAdapter.java:55-59`）；
  两语料 `tables.txt` 同值（`Function Data	ver=3	...	fields=3,2,2,2,0,0,4`）。
- 建表：`dbHandle.createTable(FUNCTIONS_TABLE_NAME, FUNCTION_SCHEMA)` —— **不带索引列**（`FunctionAdapterV3.java:53`），
  故无索引兄弟（两语料清单各只有一条 `Function Data` 行）。

### 1.2 `Thunk Functions`（`ThunkFunctionAdapter.THUNK_FUNCTIONS_TABLE_NAME`，`:28`）

| # | 列名 | Field | 宽度 | 编码要点 | 位置 |
|---:|---|---|---|---|---|
| 0 | `Linked Function ID` | `LongField` | 8 B | **索引列**；被引用函数的行键原值（= 其 symbolID） | `ThunkFunctionAdapter.java:32-35`；写入 `ThunkFunctionAdapterV0.java:91-94` |

- Schema：`version=0`、键名 `ID`、1 列 `3`（`ThunkFunctionAdapter.java:34-35`）。
- 建表带索引：`createTable(..., new int[] { LINKED_FUNCTION_ID_COL })`（`ThunkFunctionAdapterV0.java:44-45`）
  ⇒ 索引兄弟 `Thunk Functions#0`（`0x33`）。

### 1.3 `Function Tags`（`FunctionTagAdapter.TABLE_NAME`，`:37`）

| # | 列名 | Field | 宽度 | 位置 |
|---:|---|---|---|---|
| 0 | `Tag` | `StringField` | 变长 | `FunctionTagAdapterV0.java:30`、`:33-35` |
| 1 | `Comment` | `StringField` | 变长 | `FunctionTagAdapterV0.java:31`、`:33-35` |

- Schema：`version=0`、键名 `ID`、2 列 `4,4`（String,String）。
- 建表**不带索引列**（`FunctionTagAdapterV0.java:138`）⇒ 无索引兄弟。
- **惰性建表**：构造时 `getTable` 拿不到就 `return`（`:53-62`），首次写入才 `createTable`（`:136-141`）。

### 1.4 `Function Tag Map`（`FunctionTagMappingAdapter.TABLE_NAME`，`:33`）

| # | 列名 | Field | 宽度 | 编码要点 | 位置 |
|---:|---|---|---|---|---|
| 0 | `Function ID` | `LongField` | 8 B | **索引列**；函数行键原值 | `FunctionTagMappingAdapterV0.java:34`、`:37-39` |
| 1 | `Tag ID` | `LongField` | 8 B | 标签行键原值 | `FunctionTagMappingAdapterV0.java:35`、`:37-39` |

- Schema：`version=0`、键名 `ID`、2 列 `3,3`；建表带索引列 0（`FunctionTagMappingAdapterV0.java:173`）
  ⇒ 索引兄弟 `Function Tag Map#0`（`0x33`）。
- **惰性建表**：构造时 `getTable` 拿不到就 `return`（`:57-66`），首次写入才 `createTable`（`:171-176`）。

## 2 键形状与两种键来源

### 2.1 键型（`0x03` 形态确认）

| 对象 | 语料清单原文 | 键型 | Rust 声明 | 状态 |
|---|---|---|---|---|
| `Function Data` | `key=3` | `0x03` `LongField` | `KeyOrder::for_key_type(0x03)` = `[(8,true)]`（`native/ghidra-native/src/db/table.rs:104-108`） | **代码已读** + 摘要证据（§3.2） |
| `Thunk Functions` | `key=3` | `0x03` `LongField` | 同上 | **代码已读** |
| `Function Tags` | absent（若建表则 `0x03`） | `0x03` `LongField` | 同上 | **未验证**（语料无表） |
| `Function Tag Map` | absent（若建表则 `0x03`） | `0x03` `LongField` | 同上 | **未验证** |
| `Thunk Functions#0` | `key=51` | `0x33` `IndexField(Long,Long)` | `table.rs:109-113` = `[(8,true),(8,true)]` | **代码已读**；本域未取证 |
| `Function Tag Map#0` | absent | `0x33` | 同上 | **未验证** |

- `key_shape` 判定：`0x03` 走定长 8 B、`0x33` 走定长 16 B（`native/ghidra-native/src/db/btree/fieldkey.rs:96-127`）；
  `reader_can_open` 由它判定（`native_reader.rs:148`）。
- **四表全部是长键 `0x03`**：本片**不碰** `fieldkey` 短键缝，也不碰 `0x00`/`0x04` 非长键分支。

### 2.2 两种键来源（本片特有）

| 表 | 行键 = ? | 证据 |
|---|---|---|
| `Function Data` | **`symbolID`**（函数符号 id） | `FUNCTION_SCHEMA.createRecord(symbolID)`（`FunctionAdapterV3.java:114-121`）；调用方 `FunctionManagerDB.java:162`、`:281` 传 `symbol.getID()` |
| `Thunk Functions` | **`symbolID`**（thunk 函数自身的符号 id） | `THUNK_FUNCTION_SCHEMA.createRecord(thunkFunctionId)`（`ThunkFunctionAdapterV0.java:91-92`）；调用方 `FunctionManagerDB.java:274` 传 `symbol.getID()` |
| `Function Tags` | `Table.getKey()`（表分配器） | `V0_SCHEMA.createRecord(getTable().getKey())`（`FunctionTagAdapterV0.java:91`） |
| `Function Tag Map` | `Table.getKey()`（表分配器） | `SCHEMA.createRecord(t.getKey())`（`FunctionTagMappingAdapterV0.java:99`） |

> 这条差异是本片与 `LS-5c`/`LS-8` 最大的结构差别：`Function Data` **不走 `Table.getKey()`/`allocKey`**。
> 内核只能保证「给定键的字节原值往返」，不得为这两张表引入键分配（片设计 §5.2 停车条件 4）。

## 3 两语料表数 / 行数 / digest

### 3.1 表数与行数（`-noanalysis` 基线，2026-12-09 快照）

出处：`docs/programdb/evidence/l2-mem/20261209-n8/{npp-n9,shell32-n1}/tables.txt`。

| 表 | npp（`tables.txt:行`） | shell32（`tables.txt:行`） |
|---|---|---|
| `Function Data` | **8,351 行**，`ver=3`、`root=746`、`key=3`、`reader=ok`（`:16`） | **32,134 行**，`ver=3`、`root=639`、`key=3`、`reader=ok`（`:17`） |
| `Thunk Functions` | **0 行**，`ver=0`、`root=-1`、`reader=ok`（`:17`） | **169 行**，`ver=0`、`root=1783`、`reader=ok`（`:18`） |
| `Thunk Functions#0` | `key=51`、`root=-1`、`rows=-`、`reader=unsupported`（`:18`） | `key=51`、`root=1784`、`rows=-`、`reader=unsupported`（`:19`） |
| `Function Tags` | **absent** | **absent** |
| `Function Tag Map` | **absent** | **absent** |
| `Function Tag Map#0` | **absent** | **absent** |

表总数与键型分布（同一快照，`awk` 计数）：

| 语料 | 表数 | `key=3` | `key=51` | `key=52` | `key=54` | `key=4` | `key=0` |
|---|---:|---:|---:|---:|---:|---:|---:|
| npp | **100** | 49 | 37 | 8 | 1 | 4 | 1 |
| shell32 | **108** | 53 | 41 | 8 | 1 | 4 | 1 |

- Function 域在两语料合计只占 **3 个条目**（`Function Data` ×1、`Thunk Functions` ×2：主表 + 索引兄弟）。
- `Thunk Functions#0` 的 `reader=unsupported` 是 LS-4 `M1` **之前**的口径（`reader_can_open` 当时要求
  `key_type==3`），**不得当作现状**；`M1` 必须复跑。

### 3.2 既有 digest（不是 `LS-6` 立目，口径也不同）

| 来源 | 语料/口径 | 表 | 行数 | `keyfnv` / `bodyfnv` | 判定 |
|---|---|---|---:|---|---|
| `evidence/l1-tables/20261208-0224-table-report-scale/` | npp **全分析**库（118 表 / 768,624 行） | `Function Data` | **9,423** | `85e5d615f7c91aae` / `e4d32a3c767b325d`（Java=Rust） | **已验证**，但**不是** `-noanalysis` 口径、也不是 `LS-6` 立目 |
| `evidence/l2-mem/20261209-n8/*/summary.txt` | npp/shell32 `-noanalysis` ON/OFF 对拍 | —（只含 `ADDRESS MAP` / `File Bytes`，`tables=2`） | — | — | **不含 Function 域** |

⇒ `Function Data` 的 `-noanalysis`（8,351 / 32,134 行）**没有 digest**；`Thunk Functions` 两语料
（0 / 169 行）**没有 digest**。这是前置 ① / ⑤ 的直接缺口（片设计 §2.2 G1）。

## 4 索引 backing tables 清单

| 主表 | 索引列 | 索引兄弟 | 键型 | 建表位置 | 语料状态 |
|---|---|---|---|---|---|
| `Function Data` | 无 | **无** | — | `FunctionAdapterV3.java:53`（无 `new int[]`） | 两语料清单各 1 条 `Function Data` |
| `Thunk Functions` | 0 `Linked Function ID` | `Thunk Functions#0` | `0x33` | `ThunkFunctionAdapterV0.java:44-45` | npp `root=-1`、shell32 `root=1784`；两者 `reader=unsupported`（过期快照） |
| `Function Tags` | 无 | **无** | — | `FunctionTagAdapterV0.java:138`（无 `new int[]`） | 两语料 absent |
| `Function Tag Map` | 0 `Function ID` | `Function Tag Map#0` | `0x33` | `FunctionTagMappingAdapterV0.java:173` | 两语料 absent（随主表惰性建） |

- 两个索引兄弟都**不含 Byte 分量** ⇒ DA213 §7.1.3 的 `0x30`/`0x80` 键序债务在本片**不触发**。
- 索引维护写走 `FieldIndexTable.tryNativeMaintain`（`0x33` 已 routed，`FieldIndexTable.java:310-355`）；
  索引读走 `NativeIndexFieldIterator`（属性 `ghidra.db.nativeL2IndexRow.enabled`，默认 true，`:53`、`:74`）。

## 5 非长键表与「瞬态」表清单

### 5.1 语料里的非长键表（本片**不含**）

| 键型 | 表数（npp / shell32） | 代表表 | 归属 |
|---|---|---|---|
| `0x00` `ByteField` | 1 / 1 | `Calling Conventions` | `LS-5c`（已关账 DA213） |
| `0x04` `StringField` | 4 / 4 | `Program` / `DataTypeManager` / `Properties` / `Property Table` | L1 版本表 / `LS-5a` 只读对拍口径 |
| `0x34` 变长索引 | 8 / 8 | 若干 `#n` 索引兄弟 | `LS-4`（两侧同拒变长索引） |
| `0x36` | 1 / 1 | `Symbols` 类索引 | `LS-4` / `LS-3` |

⇒ 本片四表**没有一张**非长键表；`Function Data` 的 `Flags` / `Calling Convention ID` 虽是 `ByteField` 列，
但**不是键**，不影响键形状。

### 5.2 「瞬态/非落盘」判定（片设计 §2.4 的证据底稿）

| 检查项 | 结论 | 证据 |
|---|---|---|
| 构造时是否一定建表 | **否**（惰性）：`getTable` 返回 null 就 `return`，等首次写入再 `createTable` | `FunctionTagAdapterV0.java:53-62`、`:136-141`；`FunctionTagMappingAdapterV0.java:57-66`、`:171-176` |
| 建表后是否落盘 | **是**：`dbHandle.createTable` 写表目录与 `.gbf`，与其他表同构 | 同上 |
| 是否有毁表代码 | **没有**：两 adapter 无 `deleteTable`；`FunctionTagManagerDB` 只 `cache.delete(tag.getId())`（`:285`）；`tableDeleted`/`dbClosed` 空实现（`FunctionTagAdapterV0.java:148-154`、`FunctionTagMappingAdapterV0.java:183-189`）；全仓 `deleteTable` 调用点无这两张表名 | 只读核对 |
| 注释「destroyed when possible」 | **当前树内无实现**，只描述历史/设计意图 | `FunctionTagAdapterV0.java:44-51`；`FunctionTagMappingAdapterV0.java:48-55` |
| 「瞬态」的实际含义 | **句柄**生命周期：`dbRestored` 时重取 `table`，避免 stale `Table` | `FunctionTagAdapterV0.java:143-146`；`FunctionTagMappingAdapterV0.java:178-181` |

⇒ 定性：**惰性建表、建后落盘的普通长键表**，不是「非落盘表」；两语料 absent 的原因是工程从未创建函数标签。
片设计据此裁定「留在本片 + 构造负载兜底」（§2.4）。

## 6 读缝 / 写缝（逐项）

### 6.1 读

| # | 缝 | 作用 | 位置 | 状态 |
|---:|---|---|---|---|
| R1 | `NativeTableStorage` | 长键主表行读（`get`/迭代） | `Ghidra/Framework/DB/src/main/java/db/NativeTableStorage.java:516-527`（三开关）、`:613-618`（白名单） | **代码已读**；`Function Data` 有跨表摘要证据（§3.2，全分析库） |
| R2 | `DBRecordCodec.isSupported` | 长键 + 列类型 0..7 + 稀疏列 <128 | `db/DBRecordCodec.java:242-268` | **代码已读**；四表列型全在白名单内 |
| R3 | `NativeIndexFieldIterator` | `0x33` 有界/无界键流 | `db/NativeIndexFieldIterator.java:53`、`:74`；`db/FieldIndexTable.java:437-455` | **代码已读**；本域 `0x33` 未取证 |
| R4 | `Table.indexIterator` | thunk 反查、标签映射反查；`atStart=true` | `ThunkFunctionAdapterV0.java:70-73`；`FunctionTagMappingAdapterV0.java:80-92` | **代码已读** |
| R5 | `dbdump --list/--digest/--verify` | 无 JVM 取证入口 | `native/ghidra-native/src/dbdump.rs:33-40`；`native_reader.rs:148`、`:355`、`:453` | **已验证**（§3.2 的摘要由它产出） |

### 6.2 写

| # | 项 | 位置 | 状态 |
|---:|---|---|---|
| W1 | `Function Data` 行写：`createRecord` → `setXxx` → `putRecord` | `FunctionAdapterV3.java:114-121` | **代码已读** |
| W2 | `Function Data` 行更新：`putRecord` | `FunctionAdapterV3.java:101-107` | **代码已读** |
| W3 | `Function Data` 行删：`table.deleteRecord` | `FunctionAdapterV3.java:90-91`；调用方 `FunctionManagerDB.java:424`（**编排不迁**） | **代码已读** |
| W4 | 原生行删路径：`Table.deleteRecord` → `deleteNativeRecord` → `storage.delete` | `db/Table.java:1748-1765`、`:1809-1836` | **代码已读** |
| W5 | `Thunk Functions` 写/删/更新 | `ThunkFunctionAdapterV0.java:81-94` | **代码已读** |
| W6 | 标签与映射写/删 | `FunctionTagAdapterV0.java:84-105`、`:131-134`；`FunctionTagMappingAdapterV0.java:96-113` | **代码已读** |
| W7 | 索引维护写：`tryNativeMaintain`（空体索引项） | `db/FieldIndexTable.java:310-334` | **代码已读** |
| W8 | 索引句柄跨 undo/redo 释放（DA214） | `db/Table.java` 的 native reset 路径；DA214 | **已验证**（`UnionDBIndexHandleUndoRedoTest` 红→绿；SM `1189/0/3`） |

## 7 逐表 digest 差分对做法（`M1`/`M3` 的执行口径）

### 7.1 工具与分工

| 层 | 工具 | 用途 | 现状 |
|---|---|---|---|
| 主表（长键） | `Ghidra/Framework/DB/ghidra_scripts/TableDigest.java` | 每行 key 8 B 大端 + 每列 4 B 大端长度（`-1`=null）+ 值字节，FNV-1a 64 | 已有 |
| 索引兄弟 | `Ghidra/Framework/DB/ghidra_scripts/TableRawDigest.java` **`-StoredKeys`** | 按 `IndexField.write` 的存储编码序列化键（4 B 前缀 + 值 + pk）；无 `-StoredKeys` 时退回历史组合口径 | 已有（DA218 定稿 `storedkeys` 模式） |
| 无 JVM 侧 | `dbdump --list` / `--digest` / `--verify` | 出 `count`/`keyfnv`/`bodyfnv`，`--verify` 对 oracle 判定并以退出码表达 | 已有 |
| 构造负载 | `DBHandle.saveAs` 产真实落盘 `.gbf`（`LS-5c` M3 先例） | 两语料 absent/零行的表只能靠构造 | 形态已有，`LS-6` 脚本未写 |
| 编排 | 照 `docs/programdb/tools/run-ls5c-rawtable-pair.ps1` / `run-l2-baseline-pair.ps1` | 复制工程 → 写负载 → 取最新 `.gbf` → Java oracle → `dbdump --verify` | `LS-6` 脚本 `run-ls6-function-pair.ps1` **未写**（`M1` 交付） |

### 7.2 逐表做法

| 表 | npp | shell32 | 兜底 |
|---|---|---|---|
| `Function Data` | 主锚点：`-noanalysis` 库 `TableDigest.java 'Function Data'` vs `dbdump --digest 'Function Data'`；8,351 行 | 同判 32,134 行（语料 pin 后） | 不需要 |
| `Thunk Functions` | **0 行** ⇒ 只验空表形状（`ver=0`、`root=-1`、`rows=0`） | 169 行 digest 差分对 | 若 shell32 不可用，构造负载补行 |
| `Thunk Functions#0` | 主表 0 行 ⇒ 索引应为 0 行（快照 `rows=-`，非读得） | 169 行索引键：`TableRawDigest.java -StoredKeys` vs `dbdump --verify` | — |
| `Function Tags` | absent ⇒ 只验「不存在」 | absent ⇒ 同 | 构造负载：建表 + 写 `Tag`/`Comment`（含空串与 null 对照），双腿 digest |
| `Function Tag Map` | absent ⇒ 只验「不存在」 | absent ⇒ 同 | 构造负载：`Function ID` 指向既有函数行键、`Tag ID` 指向标签行键；含同一函数多标签、删除映射 |
| `Function Tag Map#0` | absent | absent | 构造负载后索引键 vs 主表 `Function ID` 多重集 |

### 7.3 判定与落盘

1. **判定在 Rust**：`dbdump --verify` 退出码；脚本不按文本判 PASS/FAIL（`run-ls5c-rawtable-pair.ps1:20-27`）。
2. **同库同腿**：Java oracle 与 `dbdump` 必须读**同一个** `.gbf`（`store-manifest.json` 记 bytes/FNV/SHA，仅作配对标识，
   不作门禁——DA218 已裁定 `.gbf` 无字节级确定性）。
3. **0 行/缺表不冒充通过**：报告必须分列 `count=0` 的「空表形状」结论与 absent 的「缺表」结论，**不得**写「行等价 PASS」。
4. 目录与 provenance 头按片设计 §4.3。

## 8 验证状态总表

| 结论 | 状态 | 依据 |
|---|---|---|
| 四表 schema / 列型 / 键名 | **代码已读** | §1 |
| `Function Data` 两语料 `reader=ok`、8,351 / 32,134 行 | **已验证** | §3.1 两清单 |
| `Function Data` Java↔Rust 行摘要相等 | **已验证（全分析库 9,423 行）** | §3.2 |
| `Function Data` `-noanalysis` digest 差分对 | **未验证** | §3.2 |
| `Thunk Functions` 两语料行数（0 / 169） | **已验证** | §3.1 |
| `Thunk Functions` 行摘要相等 | **未验证** | 无证据 |
| `Thunk Functions#0` `reader=ok` + 键摘要 | **未验证**（只有 LS-4 `M1` 前 `unsupported` 快照） | §3.1、§4 |
| `Function Tags` / `Function Tag Map` 落盘形态 | **未验证**（两语料 absent） | §5.2 |
| 写路径（行写 + 索引维护）等价 | **未验证** | `M2` 才做 |
| 键 = symbolID（K1） | **代码已读** | §2.2 |
| 删除级联（符号 → 函数行） | **代码已读，本片不迁** | `FunctionSymbol.java:96`；片设计 §2.5 |
| 开关骨架与单测 | **未落（本单不改代码）** | 片设计 §3.8 |
| `0x30`/`0x80` Byte 分量界读 | **未验证且本片不触发** | DA213 §7.1.3；片设计 §5.2 第 6 条 |

## 9 未跑项

1. `cargo build --release` / `dbdump` 构建：未跑（无 Rust 改动）。
2. `dbdump --list/--digest/--verify`：未跑（需 npp/shell32 落盘库与 `dbdump`）。
3. `analyzeHeadless` + JDK 25 跑 `TableDigest.java` / `TableRawDigest.java`：未跑。
4. `:DB:test` / `:SoftwareModeling:test`：未跑（等批次 2 合并后按片设计 §6.2 重钉）。
5. 开关骨架与 `FunctionNativeRowSwitchTest`：未写、未跑（本单 docs-only）。
6. shell32 语料版本/sha256 pin：未取得（`A12` 搁置）。
