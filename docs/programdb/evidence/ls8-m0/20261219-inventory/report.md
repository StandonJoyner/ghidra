# `LS-8` `M0` 盘点：Relocation 表簇（schema / 键 / 读缝 / 索引维护写缝）

状态：**M0 盘点完成（docs-only 部分）**；开关骨架已落（`RelocationNativeRowSwitch`，默认关、只分类）。
基线 `2ee65f48074413f92ee0bb9a581cfc9ee1f11821`（master，含片设计 `ab78e86b` 与台账 `2ee65f48`）。
**本文件不含新读数**：全部条目来自只读代码核对 + 引用既有证据（逐条给 file:line）。
`M1`/`M2`/`M3` 未开工；前置 ① 仍为「未闭（半闭）」（设计 §2.2）。

> 记号：**已验证** ＝ 有落盘证据且本目录未重跑（引用出处）；**代码已读** ＝ 只核对了实现位置、无行为取证；
> **未验证** ＝ 无任何证据。

## 1 表簇 schema

`Relocations`（唯一主表，`RelocationDBAdapter.TABLE_NAME`，`RelocationDBAdapter.java:64`）：

| # | 列名 | Field | 宽度 | 编码要点 | 位置 |
|---:|---|---|---|---|---|
| 0 | `Address` | `LongField` | 8 B 有符号 | **索引列**；值＝`addrMap.getKey(addr, true)` | `RelocationDBAdapter.java:45,66-69`；写入 `RelocationDBAdapterV6.java:84` |
| 1 | `Status` | `ByteField` | 1 B | 低 3 位＝`Status` 值（0..6）；bit3–6＝可选长度（0..31）；bit7 未用 | `RelocationDBAdapter.java:46,52-62,168-199` |
| 2 | `Type` | `IntField` | 4 B | 重定位类型 | `:47`，写入 `RelocationDBAdapterV6.java:86` |
| 3 | `Values` | `BinaryField` | 变长 | `BinaryCodedField(long[])` | `:48`，写入 `:87` |
| 4 | `Bytes` | `BinaryField` | 变长，可 null | null ⇒ 原字节从 FileBytes/Memory 取 | `:49`，写入 `:88` |
| 5 | `Symbol Name` | `StringField` | 变长，可 null | 原值往返 | `:50`，写入 `:89` |

- Schema 常量：`version=6`、键名 `Index`、6 列类型序列 `3,0,2,5,5,4`（`RelocationDBAdapter.java:66-69`）；
  两语料 `dbdump --list` 实测同值（`evidence/rust-core/g3/logs/dbdump-list-java-gbf.txt:87`）。
- 建表与索引：`handle.createTable(TABLE_NAME, SCHEMA, new int[] { ADDR_COL })` ⇒ **只对列 0 建索引**
  （`RelocationDBAdapterV6.java:65`）。
- 旧版本适配器 V1–V5 与 `NoTable` 只存在于**升级/只读打开**路径（`RelocationDBAdapter.java:71-121`），出片（设计 §1.4）。

## 2 键形状

| 对象 | 键型 | 形状 | Rust 声明 | 状态 |
|---|---|---|---|---|
| `Relocations` | `0x03` `LongField` | 8 B 有符号 | `KeyOrder::for_key_type(0x03)` = `[(8,true)]`（`native/ghidra-native/src/db/table.rs:103-107`） | **代码已读** |
| `Relocations#0` | `0x33` `IndexField(Long,Long)` | 16 B 定长＝8 B 索引值 + 8 B 主键，两段均有符号 | `table.rs:108-112` | **代码已读** |

- 键分配：`Table.getKey()` → native 时 `storage.allocKey()`（`db/Table.java:1011-1036`；`NativeTableStorage.java:1076-1089`）。
- `key_shape` 判定：`0x03`/`0x33` 均走定长分支（`native/ghidra-native/src/db/btree/fieldkey.rs:96-127`）。
- 债务（不属本片）：`0x30`/`0x80`（`IndexField(Byte,Long)` / Legacy 同形）Rust 声明无符号 byte，Java 为有符号
  （`table.rs:113-117`、`:129-133`；`db/IndexField.java:222-229`、`db/ByteField.java:132-143`）——DA213 §7.1.3 已登记，
  本簇**不触发**（两语料无该键型表，设计 §1.3）。

## 3 两语料行数

| 表 | npp | shell32 | 证据 |
|---|---:|---:|---|
| `Relocations` | **13,234**（`ver=6`、`reader=ok`） | **36,700**（`ver=6`、`reader=ok`） | `evidence/rust-core/g3/logs/dbdump-list-java-gbf.txt:87`；`evidence/l2-mem/20261209-n8/shell32-n1/tables.txt:82` |
| `Relocations#0` | **13,234**（`key=0x33`、`reader=ok`） | **无数据**（M1 前快照 `rows=-`、`reader=unsupported`） | 同上 `:88`；`.../shell32-n1/tables.txt:83` |

- 主表 npp 另有 **Java↔Rust 摘要相等**证据：13,234 行、`keyfnv=d4a33e7b33752052`、`bodyfnv=88430f44443028d6`，
  两腿同值（`evidence/l1-tables/20261208-0224-table-report-scale/analysis.md:11-19,32`；全分析库、118 表/768,624 行）。
- 索引兄弟 npp 另有 **Java 原始键 oracle** 证据：`Relocations#0` 13,234 键列入 34 张非空索引表、90,007 键合计 PASS
  （`evidence/ls4-m1/20261210-rawkey-oracle-provenance/report.md:16-27`）。
- shell32 索引兄弟**零证据**＝前置 ① 的缺口（`A12` 搁置，DA210）。

## 4 读缝（逐项）

| # | 缝 | 作用 | 位置 | 状态 |
|---:|---|---|---|---|
| R1 | `NativeTableStorage` | 长键主表行读（`get`/迭代），body 由 `DBRecordCodec` 编解码 | `Ghidra/Framework/DB/src/main/java/db/NativeTableStorage.java:516-527`（三开关 `isRequested`）、`:610-617`（白名单＝`DBRecordCodec.isSupported`） | **代码已读**；有跨表证据（`Relocations` 摘要 Java↔Rust 相等，§3） |
| R2 | `DBRecordCodec.isSupported` | 白名单判定：长键 + 列类型 0..7 + 稀疏列 < 128 | `db/DBRecordCodec.java:242-268` | **代码已读**；`Relocations` 列型 `3,0,2,5,5,4` 全在白名单内 ⇒ 结构性满足 |
| R3 | `NativeIndexFieldIterator` | 索引 backing table 的有界/无界键流（`0x33` 支持；`0x34` 变长与 `startField` 回 Java） | `db/NativeIndexFieldIterator.java:53`（属性名）、`:74`（默认 `true`）；`db/FieldIndexTable.java:437-455`（门槛与两类回退计数） | **代码已读**；`0x33` 有界前向已有 LS-4 `M2`/索引流证据（片设计引用） |
| R4 | `AddressIndexPrimaryKeyIterator` | 地址→键区间换算 + `indexKeyIterator(min,max,true)`；`absolute=false` 只收标准/可重定位编码 | `ghidra/program/database/map/AddressIndexPrimaryKeyIterator.java:100-120`；`db/Table.java:2644-2657` | **代码已读**；本域三个重载均传 `atStart=true`（`RelocationDBAdapterV6.java:99-114`）⇒ 只有前向 |
| R5 | `KeyToRecordIterator` | 索引键流 → 按主键取行 | `db/KeyToRecordIterator.java` | **代码已读** |
| R6 | `dbdump --list/--digest/--verify` | 无 JVM 取证入口 | `native/ghidra-native/src/dbdump.rs:33-40`；`native_reader.rs:148`（`reader_can_open`）、`:355`（`rows_raw`）、`:453`（`digest`） | **已验证**（§3 的两条证据即由它产出） |

## 5 索引维护写缝与 `0x33` routed 状态

| # | 项 | 位置 | 状态 |
|---:|---|---|---|
| W1 | `FieldIndexTable.addEntry` / `deleteEntry` 先试内核，失败再走 Java | `db/FieldIndexTable.java:285-296`（delete）、`:296-296` 邻近 add | **代码已读** |
| W2 | `tryNativeMaintain`：写空体索引项、回写 `updateRootBufferIdFromNative`、失败记 `recordFallback` 并保留 Java | `db/FieldIndexTable.java:310-334` | **代码已读** |
| W3 | `nativeWriter()` 的 routed 键型列表：`0x30,0x31,0x32,0x33,0x34,0x36,0x80,0x81,0x82,0x84` ⇒ **`0x33` 已 routed** | `db/FieldIndexTable.java:337-355` | **代码已读**（`0x33` 在列，走 `NativeFieldKeyTable.put/delete` 空体路径） |
| W4 | 开关前提：`NativeIndexFieldIterator.isEnabled()`（`ghidra.db.nativeL2IndexRow.enabled`，默认 `true`） | `db/NativeIndexFieldIterator.java:53,74`；`FieldIndexTable.java:332-336` | **代码已读** |
| W5 | 索引句柄跨 undo/redo 释放（`releaseNativeHandles`，三条 reset 路径） | DA214；`db/Table.java` native reset 路径 | **已验证**（DA214，`UnionDBBindIndexHandleUndoRedoTest` 红→绿；SM `1189/0/3`） |

> 与主表写不同源：主表行走 `NativeTableStorage.put`（W6），索引项走 W2 的空体路径；两者失败语义不同（设计 §5.1 风险 4）。

## 6 写路径与事件（本片唯一写点）

| # | 项 | 位置 | 状态 |
|---:|---|---|---|
| W6 | 主表行写：`getKey()` → `createRecord` → `putRecord` | `RelocationDBAdapterV6.java:80-91` | **代码已读**；`reloc` 侧无逐表写对拍证据（未验证） |
| W7 | 唯一写入口（两个重载）+ `lock.write()` | `RelocationManager.java:147-165`、`:168-186` | **代码已读** |
| W8 | 事件 `ProgramEvent.RELOCATION_ADDED`（每次 add 一次，参数 `Relocation`） | `RelocationManager.java:157,178`；`ProgramEvent.java:151` | **代码已读**；归属裁定＝行写下沉、事件留壳（设计 §3.6） |
| W9 | 无删除/更新入口（`deleteAddressRange`/`moveAddressRange` 空实现、`remove()` 抛异常） | `RelocationManager.java:321-326,347-356`；`RelocationDBAdapter.java:205-252` | **代码已读** |
| W10 | 键分配 `getKey()` → `allocKey()` | `db/Table.java:1011-1036`；`NativeTableStorage.java:1076-1089` | **代码已读**；`A13` 现状＝部分收口（DA207），仅用 alloc、不依赖 delete |

## 7 验证状态总表

| 结论 | 状态 | 依据 |
|---|---|---|
| 主表 `reader=ok`、13,234 / 36,700 行 | **已验证** | §3 两条清单 |
| 主表 Java↔Rust 行摘要相等（13,234） | **已验证**（全分析库） | `evidence/l1-tables/20261208-0224-table-report-scale/analysis.md:32` |
| `Relocations#0` `reader=ok`、13,234 键 Java oracle PASS | **已验证**（npp） | `evidence/ls4-m1/20261210-rawkey-oracle-provenance/report.md:27` |
| `Relocations#0`（shell32） | **未验证** | 仅 M1 前 `unsupported` 快照；`A12` 搁置 |
| 写路径（行写 + 索引维护）在 reloc 上的等价 | **未验证** | 无逐表写对拍；`M2` 才做 |
| 开关骨架默认关、只分类 | **本次新增（单测已写、未跑）** | §8 |
| `0x30`/`0x80` Byte 分量界读 | **未验证且本片不修** | DA213 §7.1.3；设计 §1.3 |

## 8 `M1` npp 预演就绪表（本盘点的直接用途）

`M1` 判据（设计 §4.2 第 1/2/4 条）在 npp 上需要下列输入：

| # | 输入 | 用途 | 就绪 | 说明 / 获取 |
|---:|---|---|---|---|
| I1 | npp `-noanalysis` 基线库 `db.1.gbf` | 被读对象 | **否**（可再生捕获，不入库） | 由 `run-l2-baseline-pair.ps1` 重建；可用 LS-4 `M1` 时钉死的指纹校验：`bytes=19922944`、`fnv=f6c7a05c990238c5`、`sha256=A432278C8E74B93C146DC91F552324ED03AB2DB7CA90AEB3A6F31E8E09A8A4EF`（`evidence/ls4-m1/20261210-rawkey-oracle-provenance/report.md:12-15`） |
| I2 | `dbdump` release 可执行 | 出 `--digest`/`--verify` | **否** | `cargo build --release`（本沙箱有 `cargo`，未构建；`native/ghidra-native/target/release/dbdump` 不存在） |
| I3 | Java oracle `TableDigest.java`（主表） | 主表 key/body 摘要 | **是** | `Ghidra/Framework/DB/ghidra_scripts/TableDigest.java` |
| I4 | Java oracle `TableRawDigest.java`（索引列复合键） | `Relocations#0` 键摘要 | **是** | 同目录；LS-4 `M1` 已用它产出 90,007 键 oracle |
| I5 | 对拍脚本 `verify-rawkey-read.ps1` / `run-l2-baseline-pair.ps1` | 编排 + oracle 头 + 库指纹校验 | **是** | `docs/programdb/tools/` |
| I6 | `analyzeHeadless` + JDK 25 | 跑 I3/I4 | **否** | 需 `prepdev`/`buildGhidra` 生成 + JDK 25；本沙箱无 JDK |
| I7 | 语料 `notepad++.exe`（8,546,288 B） | 重建 I1 | **否**（需现场提供） | 既有证据记 sha256 `C52C9ED2…B3CF`（`evidence/l1-tables/.../analysis.md:9`） |
| I8 | 证据目录 + provenance 头形态 | 落盘 | **是** | 设计 §4.3；`run-ls5c-rawtable-pair.ps1:121-124` 的 oracle 头生成器可复用 |

**结论**：npp 预演的**判据面与工具面已就绪**（I3/I4/I5/I8），缺的是**执行面**（I1/I2/I6/I7：库、二进制、JDK、语料）。
即 `M1` npp 预演在 CI/Windows native 环境可一次跑通；在本沙箱不可执行。`M1` 关账仍要求 shell32（前置 ①）。

## 9 未跑项

1. `:SoftwareModeling:test` 未跑（本沙箱无 JDK 25）；`RelocationNativeRowSwitchTest` 8 个用例**未执行**。
2. `cargo build --release` / `dbdump` 构建未跑（无 Rust 改动，故未触发 `fmt`/`check`；见交付报告）。
3. `dbdump --list/--digest/--verify` 未跑（无 I1/I2）。
4. `ip` / `checkstyle` / 全量构建未跑。
