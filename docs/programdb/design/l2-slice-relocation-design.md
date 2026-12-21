# `LS-8` 片设计：Relocation 域（`program.database.reloc`）

> 依据：DA64（L2 = 业务域纵向迁移）、DA67（LS 片内 `M1`/`M2`/`M3`）、DA148（`LS-8` 发号「已立项登记」，
> 六条中 ②③④⑤⑥满足、①满足*，唯一待补项为索引兄弟表复跑取证）、DA207（`LS-4` 仍属部分收口/阻塞）、
> DA210（`A12` 暂不排期，缺 shell32 逐字节对拍基线库与语料）、DA213 §7.1.3（`0x30`/`0x80` 的 Byte 分量
> `KeyOrder` 债务登记为「本片范围外」）、DA214/DA215（native 基线 `630/46/30`、`1189/0/3`，本轮不翻任何默认）、
> DA208/DA209/DA212（ABI 现值 `0x0001_0006`，T2 冻结点 `0x0001_0007`）。
> 模板口径：`docs/programdb/design/l2-slice-datatype-signature-design.md`（LS-5c）§1/§4/§5/§7.1。
>
> **状态：`M0` 已完成并验证（DA216）；`M1` 已关账（DA227，2026-12-21：「`Relocation` 读路径对，两语料」）；`M2` 已关账（DA228，2026-12-21：范围 A「reloc 行写切换 + 计数器」）；`M3` 已关账（DA229，2026-12-21：出口取证两语料 digest 差分对 + 全库掩码行比对 + 两计数断言，见 §4.2.2）——`LS-8` 全片 `M0`–`M3` 关账**：
> 前置 ① 已闭（DA226：第二语料改 `node.exe`；npp 侧 DA218 33/33 PASS），`LS-4` 未片级关闭（§2.4）。
> 交付不改代码、不改 ABI、不改 `.gbf` 布局、不改任何开关默认；`STAGE-INDEX.md` 与 `decision-log*` 只回填状态与
> 片设计路径，**不动**判据、立项与取值范围口径（回填内容见 §6 第 5 项）。

## 0 一句话

`Relocations`（V6 六列，长键 `0x03`）与它的唯一索引兄弟 `Relocations#0`（`0x33`）**都已经在内核表引擎里服务**——
长键行读写走 `NativeTableStorage`，索引读走 `NativeIndexFieldIterator`，索引维护写走 `FieldIndexTable.tryNativeMaintain`。
所以本片的交付**不是**新增下沉代码，而是把「本域已在内核」这件事按片口径**证成并关账**：两语料逐表 digest 差分对、
写路径双腿等价、无 JVM 读回、索引与主表一致；再由 `M3` 出口判据把它钉死。
当前卡点：无。前置 ① 已于 2026-12-21 由 `node.exe` 闭合（DA226），`M1` 已关账（DA227），`M2` 已关账（DA228），`M3` 已关账（DA229）——全片 `M0`–`M3` 关账；残余见 §4.2.2 与 DA229 §七（按域归因未做、掩码未扩、证据只在 artifact）。

## 1 范围与非目标

### 1.1 表簇（2026-12-19 实测）

| 表 | `ver` | 键型 | 列编码（`dbdump --list`） | 行数 npp / shell32 | `reader` | 出处 |
|---|---:|---|---|---:|---|---|
| `Relocations` | 6 | `0x03` `LongField`（键名 `Index`，一up） | `3,0,2,5,5,4` | **13,234 / 36,700** | `ok` / `ok` | `evidence/rust-core/g3/logs/dbdump-list-java-gbf.txt:87`；`evidence/l2-mem/20261209-n8/shell32-n1/tables.txt:82` |
| `Relocations#0` | 0 | `0x33` `IndexField(Long,Long)` 16 B 定长 | 无列（索引 backing table） | **13,234 / 未取证** | `ok` / `unsupported`（该快照早于 LS-4 `M1`） | 同行 `:88`；`.../npp-n9/tables.txt:82`（`key=51`）、`.../shell32-n1/tables.txt:83` |

- 表簇只有这两张：`Relocations` 由 `RelocationDBAdapterV6` 在 `create` 时建表，**只对列 0（`ADDR_COL`）建索引**
  （`RelocationDBAdapterV6.java:65`，`new int[] { ADDR_COL }`），Schema 见 `RelocationDBAdapter.java:66-69`（`version=6`、键名 `Index`、6 列）。
- 行数口径：DA148「两语料 13,234 / 36,700 行 `reader=ok`」与本表一致；`Relocations#0` 在 npp 的行数等于主表行数（1 行 1 索引项），
  shell32 的索引行数**当前无数据**（旧快照 `rows=-`），这是前置 ① 缺口的直接表现。
- npp 的 `Relocations#0` 已有一次 **Java oracle 对拍**：`evidence/ls4-m1/20261210-rawkey-oracle-provenance/report.md:27`
  把 `Relocations#0` 13,234 键列入 34 张非空索引表、90,007 键合计 PASS。但那是 LS-4 `M1` 的合并举证，
  **不是 LS-8 口径的新证据目录**（§2.2）。

### 1.2 读写路径（本片范围）

**读**（全部经索引，不经主表全扫）：

| 入口 | 走向 | 位置 |
|---|---|---|
| `RelocationManager.getRelocations()` | `adapter.iterator()` → `AddressIndexPrimaryKeyIterator(relocTable, ADDR_COL, addrMap, true)` → `KeyToRecordIterator` | `RelocationManager.java:244-253`；`RelocationDBAdapterV6.java:99-102` |
| `getRelocations(AddressSetView)` | `iterator(set)`，同一迭代器带 `getKeyRanges(set,…)` 多区间 | `RelocationManager.java:274-283`；`RelocationDBAdapterV6.java:104-108` |
| `getRelocations(Address)` / `hasRelocation(Address)` | `iterator(addr)`，逐行 `decodeAddress` 比对后 `break` | `RelocationManager.java:206-227`、`:189-203`；`RelocationDBAdapterV6.java:110-114` |
| `getRelocationAddressAfter(Address)` | `iterator(addr)`，返回第一条地址不等于入参的行 | `RelocationManager.java:256-271` |
| `getSize()` | `relocTable.getRecordCount()` | `RelocationManager.java:328-331`；`RelocationDBAdapterV6.java:93-96` |

索引区间由 `AddressIndexPrimaryKeyIterator` 用 `addrMap.getKeyRanges(set, absolute=false, false)` 换算成
`(minKey,maxKey)` 后调 `table.indexKeyIterator(indexCol, min, max, true)`（`AddressIndexPrimaryKeyIterator.java:100-120`；
`Table.java:2644-2657`）——即**走的是 LS-4 `M2` 的有界前向索引路径**，`before=false` 的反向起点不在本域调用面上。

**写**（本域只有一个写点，且 append-only）：

| 入口 | 走向 | 位置 |
|---|---|---|
| `RelocationManager.add(addr, status, type, values, bytes, symbolName)` | `lock.write()` → `adapter.add(...)` → `program.setChanged(RELOCATION_ADDED, null, reloc)` | `RelocationManager.java:147-165` |
| `RelocationManager.add(…, int byteLength, …)`（bytes 为 null 的重载） | 同上，`bytes=null` + `flags` 带长度 | `RelocationManager.java:168-186` |
| `RelocationDBAdapterV6.add` | `relocTable.getKey()`（一up 键）→ `SCHEMA.createRecord(key)` → `putRecord` | `RelocationDBAdapterV6.java:80-91` |

- **没有删除/更新入口**：`RelocationManager.deleteAddressRange` / `moveAddressRange` 是空实现（`:347-356`），
  `RelocationIterator.remove()` 抛 `UnsupportedOperationException`（`:321-326`），适配器基类也没有 delete 抽象方法
  （`RelocationDBAdapter.java:205-252`）。因此本片写路径＝**只增**，不涉及删除传播、不涉及 A13 的 delete 侧。
- 导入期写量真实：两语料 `-noanalysis` 基线即有 13,234 / 36,700 行（DA148「与 DA109 的 1 行正相反」）。
  写者除 loader（`ElfProgramBuilder.java:1119`、`UnixAoutProgramLoader.java:408`、`pef/RelocationState.java:218`）外，
  还有分析期写者 `MingwRelocationAnalyzer.java:577,778,925`——**全分析口径的行数会高于 `-noanalysis` 基线**，
  判据必须写明用哪一种口径（本片一律 `-noanalysis`，与既有片一致）。

### 1.3 索引与 `0x30`/`0x80` 的 Byte 分量（承接 DA213 债务）

- 本簇的索引兄弟是 **`0x33`**（`IndexField(Long,Long)`：索引列 `Address` 是 `LongField`，主键是 `LongField`），
  **没有 Byte 分量**。两语料的表清单里也不存在 `0x30`/`0x80` 键型的表
  （npp：`0x03`×49、`0x04`×4、`0x00`×1、`0x33`×37、`0x34`×8、`0x36`×1＝100；shell32：`0x03`×53、`0x04`×4、`0x00`×1、`0x33`×41、`0x34`×8、`0x36`×1＝108，
  逐表点名见 §1.1 两个 `tables.txt` / `dbdump-list` 文件）。
- 但 DA213 §7.1.3 登记的债务对**任何 Byte 索引列**成立：Java `IndexField.compareTo` 把分量比较委托给
  `ByteField.compareTo`（有符号，`IndexField.java:222-229`、`ByteField.java:132-143`、`:145-153`），
  而 Rust 把 `0x30`（`IndexField(Byte,Long)`）与 `0x80`（Legacy 同形）声明为**无符号** byte
  （`native/ghidra-native/src/db/table.rs:113-117`、`:129-133`）。
- 对本片的约束（M1/M2 执行，本单不改代码）：
  1. **不得**对 `0x30`/`0x80` 索引启用带界的索引定位（`indexKeyIterator(min,max,…)`）当作已等价；
     该族当前只允许无界叶链顺序读，或先按 DA213 口径把 `KeyOrder` 改有符号再启用。
  2. 本片**不修**这条债务（DA213 已裁定「本片范围外、M1 只登记不修」），也不借 `LS-8` 夹带。
  3. 若将来出现「`Relocations` 的索引列改为 Byte（例如有人给 `Status` 建索引）」或语料里出现 `0x30`/`0x80`
     的 `Relocations#*`，M1 判据立即停在这个债务上（§5.2 停车条件 6），不得按 `0x33` 的结论外推。

### 1.4 非目标（明确出片）

1. **V1–V5 → V6 升级路径**：`findReadOnlyAdapter` / `upgrade`（删表重建 + 用 `oldAddrMap` 解码）/
   `preV6DataMigrationUpgrade`（`domainObjectReady`，`currentRevision < RELOCATION_STATUS_ADDED_VERSION=26`，
   `ProgramDB.java:149`）全部留 Java。升级期要读 Memory 现网字节与 FileBytes 原字节来判定 status/length
   （`RelocationDBAdapter.java:268-393`），是语义重写，不是行编解码。
2. **地址键算术**：`addrMap.getKey(addr, true)` / `decodeAddress` / `getKeyRanges` 留 Java（契约 §10.1「内核不得」第 4 条；
   `RelocationDBAdapterV6.java:84`、`RelocationManager.java:230`）。
3. **原字节来源语义**：`getOriginalBytes` 逐字节走 `memory.getAddressSourceInfo(addr).getOriginalValue()`
   （`RelocationManager.java:115-144`），属 `LS-1` 内存域与其 FileBytes/原字节链债务，不在本片。
4. **`isRelocatable()`**：读 `Program.PROGRAM_INFO` 选项 `RELOCATABLE_PROP_NAME`（`RelocationManager.java:334-345`），
   属 properties 面（DA148 判「并入 `LS-2` 消费面」），本片只读不改。
5. **事件面改造**：见 §3.6，本片不改事件产生位置。
6. **分析器逻辑**：`MingwRelocationAnalyzer` 等判定「哪些位置该写 reloc」的语义不在本片。
7. `.gbf` 布局、schema 版本、列序、`GN_ABI_VERSION`、任何开关默认值。

## 2 现状与入口条件

### 2.1 六条判据现状（`STAGE-INDEX.md` §3）

| # | 判据 | 现状 | 依据 |
|---|---|---|---|
| ① | 存储侧先就位 | **已闭（2026-12-21，DA226/DA227）**：npp 33/33（DA218）；第二语料 `node.exe` 19 表全 MATCH | §2.2 |
| ② | `L1′` 删除前提 | 满足（DA85 放宽口径：可开关回退、不改 `.gbf` 布局） | DA85、DA148 |
| ③ | 门禁有结论 | 满足（G6 回归护栏，DA65 PASS） | DA65、DA148 |
| ④ | 片内三类清单 | 满足（本文件 §1.2/§3 逐条到 file:line；单表 + 单事件） | 本文件 |
| ⑤ | 大语料判据可用 | 满足（13,234 / 36,700 行 `reader=ok`；两语料均非零行） | §1.1 |
| ⑥ | 回滚与停车条件 | 满足（§5.2/§5.3 数值化） | 本文件 |

与 DA148 的差异只有一处：DA148 写「①满足*（唯一待补项：索引兄弟表 LS-4 补齐后复跑 dbdump 取证）」，
本文件按取证事实把它改判为**未闭**（npp 有 LS-4 口径的合并举证、缺 LS-8 立目；shell32 零证据）。
这是**判据描述收紧，不是口径变更**：DA148 原文的「*」条件本来就要求「须新证据目录举证」（DA148 §四）。

### 2.2 前置 ① 的真实缺口

| 侧 | 事实 | 出处 |
|---|---|---|
| npp | `Relocations#0` `key=0x33`、`rows=13234`、`reader=ok`；并有 Java oracle 逐键对拍 PASS（34 张索引表合计 90,007 键） | `evidence/rust-core/g3/logs/dbdump-list-java-gbf.txt:88`；`evidence/ls4-m1/20261210-rawkey-oracle-provenance/report.md:21,27` |
| npp（缺口部分） | 上述对拍是 LS-4 `M1` 的合并举证，表清单横跨 34 张索引表；DA148 要求「新证据目录」按 LS-8 立目，**原缺** | DA148 §四 |
| npp（缺口已补，2026-12-19） | 在**正确语料 v8.9.8.1** 上按 LS-8 立目对拍（run `50505702741`）：旧 oracle 口径 **27 PASS / 6 FAIL**（同为六张 `0x34`，根因是 `TableRawDigest` 用裸 `StringField` 字节、与生产 `IndexField` 的存储编码「4 B 前缀 + 值 + pk」不一致）；修正后 **33/33 PASS**，`RESULT: PASS tables=22 digests=34 absent=0`，`KEYFNV_B_VS_A_READER` **33/33**，`0x33` 两表仍 **MATCH** | DA218；工具 PR #13（`dc59d232`） |
| 内容对齐（v8.9.8.1） | `Relocations#0` **13,234**、`Symbols#0` **11,484**、`Comment History#0` **4,399**；`BigRefList_20000000003fcfa0` 存在且 **1,707 键**；22 基名 → **34 张索引表**，`Symbols#9` 0 行丢弃 | DA218（run `50505702741`） |
| 语料 pin | **v8.9.8.1**：分发包 zip `beddf554…f414`（与官方 checksums 一致），exe **8,546,288 B** / `c52c9ed2…b3cf`；`Relocations` 13,234 行与参考语料一致 | DA218 |
| 语料版本（历史） | 前一轮 CI 误用 **v8.9.9.1**（8,594,928 B、13,388 行）得出 32/32；该轮已由 v8.9.8.1 取代，**154 行差额未归因** | DA217、DA218 |
| shell32 | 只有 LS-4 `M1` **之前**的快照：`Relocations#0` 与 `key=51` 行 `rows=-`、`reader=unsupported`；M1 之后的 shell32 表清单/对拍**没有** | `evidence/l2-mem/20261209-n8/shell32-n1/tables.txt:83` |
| 为什么补不了 | `A12`＝shell32 逐字节对拍，因缺 shell32.dll、按 L2 pair 口径重生成的基线库与 Windows 构建环境，**暂不排期**（2026-12-18 裁定） | DA210 §一/§二 |
| 第二语料（2026-12-21，DA226） | 改 pin `node.exe`（Node.js v22.24.0 win-x64，exe 87,428,936 B / `f691be79…ca825`）；run `50663181408` **19 表全 MATCH**、`rows_compared=173323`/`row_diffs=0`、`dbdump --verify` 25 PASS/0 FAIL，`Relocations` **83,064** 行 | DA226 |

⇒ ① **已闭（2026-12-21，DA226）**：shell32 线 STOP，第二语料改 `node.exe`（19 表全 MATCH，`Relocations` 83,064 行）；npp 侧按 LS-8 立目 33/33（DA218）。据此 `M1` 于 DA227 关账。下文「未闭」表述与 §2.3 表格为 DA218 时点判据，保留作历史。

### 2.3 前置 ① 未闭时能做什么、必须等什么

| 里程碑（DA67 口径） | ① 未闭时能否开工 | 硬依赖 | 说明 |
|---|---|---|---|
| **`M0` 盘点 / 骨架** | **可以** | 无（只读现有库与清单） | 产物＝本文件 §1/§3 的台账 + 开关骨架 + 证据目录与脚本形态；不改存储路径选择，不需要 shell32 |
| **`M1` 只读路径（npp 单语料预演）** | **可以开工，不能关账** | npp 侧按 LS-8 立目复跑 | 只写「npp 已判」，不得推及 shell32；`M1` 关账仍要求两语料 |
| **`M1` 关账（双语料）** | **不可以** | ① 双语料闭 | 判据 ⑤ 的双语料口径（§4.2） |
| **`M2` 写路径** | **不可以** | ① 闭 + `M1` 关账 + 键分配现状 | 写后读回必须在与判据同口径的语料上判；`Table.getKey()` 的 native 分配（`Table.java:1011-1036`→`gn_table_alloc_key`）可用，但**不得依赖 A13 的 delete 侧**（§2.4） |
| **`M3` 逐字节对拍** | **不可以** | `M2` 关账 + shell32 基线库（`A12`） | 出口含全库逐字节（掩码口径，DA186 Q4=a）与两语料 digest 差分对；shell32 库不存在即无法出数 |
| **`M3` 无 JVM 读回（npp 单项）** | 可提前做（作为 `M3` 子项预演） | npp 库 + `dbdump` | 只有 npp 时只能算子项证据，不计 `M3` 出口 |

一句话：**`M0` 全做、`M1` 只能做 npp 预演，`M2`/`M3` 必须等**。任何「`M1` 已合入」都不得替代 ① 或记为该片完成（`STAGE-INDEX.md:121-122`）。

> 订正（2026-12-21，DA226/DA227）：① 已由 `node.exe` 闭合，`M1` 已关账；上表「`M1` 关账 不可以」与本段「一句话」为 DA218 时点判据，保留作历史。

### 2.4 `LS-4` 未片级关闭的影响

- `LS-4` 的**读侧** `M3` 已于 2026-12-11 收口（DA110：`ADDRESS MAP` 17 行 / `File Bytes` 1 行无 JVM 读出与 Java 逐位相同）。
- 未闭的是**写侧**：`A13` 属「部分收口/阻塞」（DA207），`W3b`（删除下沉）未启动（DA210）。
- 对本片的实际影响只有两条：
  1. `M2` 的 `relocTable.getKey()` 依赖 A13/G1 的 `allocKey` 与 master 第 7 列 `maxKey` 定序——**现状可用**，但 A13 的
     「删除不释放链」问题与本片无关（`Relocations` 无删除入口）。
  2. `Relocations#0` 的索引维护写在 undo/redo 后仍可用，依赖 DA214 的 `releaseNativeHandles` 修复（`Table` 三条 reset 路径）；
     本片 `M2` 验收必须含「undo → redo → 不读中间态 → 点查仍有行」的 strict 形态（DA214 §一 的反例）。
- 结论：`LS-4` 未片级关闭**不构成** `M1` 前置；但它把 `M2` 的键分配/索引句柄两项标成「以 A13 现状为准、不得外推」。

## 3 设计

### 3.1 表 schema 与键形状

`Relocations`（`RelocationDBAdapter.java:45-69`）：

| # | 列名 | Field | 宽度 | 语义要点 |
|---:|---|---|---|---|
| 0 | `Address` | `LongField` | 8 B，有符号 | **索引列**；值是 `addrMap.getKey(addr, true)` 的编码地址键（算术留 Java） |
| 1 | `Status` | `ByteField` | 1 B | 低 3 位＝`Status` 枚举值（0..6：`UNKNOWN`/`SKIPPED`/`UNSUPPORTED`/`FAILURE`/`PARTIAL`/`APPLIED`/`APPLIED_OTHER`，`Relocation.java:29-73`）；bit3–6＝可选 byte 长度（0..31）；bit7 未用（`RelocationDBAdapter.java:52-62`） |
| 2 | `Type` | `IntField` | 4 B | 重定位类型；`0` 与 `APPLIED_OTHER` 的搭配是既有语义（`:308,:320`） |
| 3 | `Values` | `BinaryField` | 变长 | `BinaryCodedField(long[])`（`:87`、`:139-140`） |
| 4 | `Bytes` | `BinaryField` | 变长，**可 null** | null ⇒ 原字节改为从 FileBytes/Memory 取（类注释 `RelocationDBAdapterV6.java:31-46`） |
| 5 | `Symbol Name` | `StringField` | 变长，可 null | 原值往返，不规范化 |

- 键：`LongField`（`0x03`），键名 `Index`，值由 `Table.getKey()` 一up 分配（`RelocationDBAdapterV6.java:82`）。
- 索引：仅列 0 → `Relocations#0`（`0x33`，16 B 定长键＝8 B 地址键 + 8 B 主键）。
- 结论：**键形状是「长键 + Long 索引」，不需要 `fieldkey` 缝，也不需要 `FkMode::FixedVar`**（那是 `Calling Conventions` 那类
  单字节键 + 变长记录的形态，见 LS-5c §7.1.1）。

### 3.2 复用哪条既有缝（不新增）

| 面 | 现成缝 | 判定 | 依据 |
|---|---|---|---|
| 主表行读 | `NativeTableStorage`（`DBRecordCodec`：长键 + 列类型 0..7 白名单） | **复用**；`Relocations` 列 `3,0,2,5,5,4` 全在白名单内 | `NativeTableStorage.java:610-617`；`DBRecordCodec.java:242-268` |
| 主表行写 | `NativeTableStorage.put` + `Table.getKey()`→`allocKey()` | **复用**（＝「内核行写」，body 仍由 Java `DBRecordCodec` 编） | `NativeTableStorage.java:1470-1490`、`:1076-1089`；措辞按 DA213 §二.1 校正 |
| 索引读 | `NativeIndexFieldIterator`（属性 `ghidra.db.nativeL2IndexRow.enabled`，**默认 true**，DA158） | **复用**；`0x33` 在支持族内，有界前向可用 | `NativeIndexFieldIterator.java:53,74`；`FieldIndexTable.java:437-455` |
| 索引维护写 | `FieldIndexTable.tryNativeMaintain` → `NativeFieldKeyTable.put/delete`（空体索引项） | **复用**；`0x33` 在 routed 列表内 | `FieldIndexTable.java:310-334` |
| `fieldkey` 定宽键缝（`gn_table_put_fieldkey` / `FkMode::Fixed`/`FixedVar`） | LS-3 / LS-5c `M1` | **不用**：本表主键是 `0x03` 长键，不是短键 | LS-5c §7.1.1 |
| 原始键遍历（`gn_table_raw_iter_*`、`TableRawDigest.java`） | LS-4 `M1`/`M2` | **只用于取证**，不进产品路径 | 契约 §10.1 第 6/7 条 |

即：**`M1`/`M2` 在存储层面没有新缝要开**；本片的产出是「缝已在，证成它」。若 `M1` 实测出现不等价，
那是缺陷或边界问题（§5.1 风险 4），不是缺能力——这一点必须在证据报告里分清。

### 3.3 Java 侧接线点（若 `M0` 选方案 A）

1. **写**：唯一接点是 `RelocationDBAdapterV6.add`（`RelocationDBAdapterV6.java:80-91`）。开关只做**分类与计数**，
   不改变 `getKey()`/`putRecord` 走哪条存储（存储选择在 `NativeTableStorage` 内由全局三开关决定）。
2. **读**：`RelocationDBAdapterV6.iterator(...)` 三个重载（`:99-114`），迭代器本身不改；开关只用于「本域是否计为
   native 服务」与 `fallbackWarnings` 归因。
3. **规模/计数**：`getRecordCount`（`:93-96`）与 `RelocationManager.getSize`（`:328-331`）沿用；不新增导出。
4. **事件**：`RelocationManager.java:157` / `:178`（见 §3.6）。
5. **开关骨架形态**：照 `DataTypeSignatureNativeRowSwitch`（`Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/data/DataTypeSignatureNativeRowSwitch.java`）
   写一个 `RelocationNativeRowSwitch`：`isEnabled()` 读属性、`forSchema(Schema)` 按「键名 `Index` + 6 列
   `[Long,Byte,Int,Binary,Binary,String]` + 列名 `[Address,Status,Type,Values,Bytes,Symbol Name]`」精确认表（避免把别的同形表算进来）。

### 3.4 ABI 与 `GN_ABI_VERSION`

- **不新增导出、不改任何既有签名**：本片读用 `gn_table_open/get/iter_*`、`gn_table_raw_iter_*`，写用
  `gn_table_put`/`gn_table_alloc_key`，索引维护用 `gn_table_put_fieldkey`/删除项——全部既有。
- `GN_ABI_VERSION` **保持 `0x0001_0006`**（DA208/DA209/DA212 现状；`0x0001_0007` 是 T2 冻结点，不是现值）。
- 不改 `.gbf` 字节布局（契约 §10 共同不变量 1）；关开关后产物必须能被纯 Java 引擎直接打开。
- 若 `M1`/`M2` 实测需要新导出或新键形状语义 → 触发停车条件 2（§5.2），**不得**顺手扩面。

### 3.5 开关命名与默认值（含选项，交用户裁定）

- **方案 A（推荐，与 a/b/c 同形）**：`ghidra.db.nativeRelocationRowCodec.enabled`，**默认 `false`**。
  - 语义＝**域分类/取证门**，不改变存储路径选择（DA213 §二.1 的 A2 裁定同形）。
  - 单独翻它**零行为变化**：真正走内核还要全局三开关同开（`NativeTableStorage.isRequested()` 要求
    `nativeTable`+`nativeBufferMgr`+`nativeManaged` 同时为 true，`NativeTableStorage.java:516-519`；DA215 §一.1）。
  - 与 `nativeDataTypeRowCodec`/`nativeDataTypeLeafRowCodec`/`nativeDataTypeSignatureRowCodec` **互不牵连**。
  - 翻默认**另立单**（DA215：本轮不翻任何默认）。
- **方案 B**：不设域开关，直接用全局三开关 + 证据立目。代价：没有片级「关→回退」自证钩子，
  与 a/b/c 的取证形态不一致，`M1` 的 `fallbackWarnings=0` 无法按域归因。
- **方案 C（不推荐）**：域开关直接决定存储路径（开关关强制回 Java B+ 树）。理由：与「关闭时行为与现状完全一致」冲突，
  且会引入第二个路径选择器（DA213 §二.1 已就 A1 给出同一结论）。
- 本文件按 **A** 写判据；若用户选 B，§4 的「开关双腿」改为「全局三开关双腿」，其余判据不变。

### 3.6 事件与事务 / undo

**裁定（2026-12-19，用户）：行写下沉、事件留壳——跟随 `LS-5a`/`LS-5b`/`LS-5c` 先例，不为 Relocation 破例。**

- 事件：`ProgramEvent.RELOCATION_ADDED`（`ProgramEvent.java:151`），在 `add` 成功路径上发**一次**，
  参数是 `Relocation` 对象（`RelocationManager.java:157`、`:178`；源码注释「full change support is missing」）。
  本片 `M2` **只下沉行写**，事件仍由壳侧 `program.setChanged` 发出（与 LS-5c `M2` 的 B1 形态一致）。
- **已知偏差（与 a/b/c 同一偏差，非本片新增）**：契约 §10 共同不变量 2 经 DA174 订正后要求
  「事件产生规则、类型、顺序与参数归 Rust」，本片沿用「行写下沉 + 事件留壳」与该条不符。
  处置：**按 a/b/c 先例登记为同一偏差，留待 T2 统一收口**；不新增第三种做法（既不在本片下沉事件产生，
  也不为 reloc 单造事件通道）；本片不改事件类型、顺序、参数与发出位置。
- 事务：`add` 在 `lock.write()` 内（`:149`、`:170`），`Table.putRecord` 与索引维护同属调用方事务；
  `M2` 验收须含 undo/redo 往返（DA214 strict 形态）。

## 4 里程碑 `M0`–`M3`

### 4.1 阶段、交付物与依赖

| 阶段 | 内容 | 交付物 | 依赖 | 状态 |
|---|---|---|---|---|
| `M0` | 盘点与骨架：表/列/键/索引/事件/调用点台账（本文件 §1/§3），现状证据清单（npp 有、shell32 缺），开关骨架（若选 A），证据目录与脚本形态 | ① 本设计；② `RelocationNativeRowSwitch`（默认关、只分类计数）；③ `docs/programdb/evidence/ls8-reloc/README` 级落盘约定与 `run-ls8-reloc-pair.ps1` 骨架（照 `run-ls5c-rawtable-pair.ps1` 形态） | 无 | **已完成并验证（DA216）**：开关默认关、产品零调用点、7 单测 7/7 |
| `M1` | 只读路径取证：两语料（先 npp）`dbdump --digest Relocations,Relocations#0` vs Java oracle（主表 `TableDigest.java`、索引列 `TableRawDigest.java -StoredKeys`）+ `dbdump --verify`（同文件两腿）+ 五个读入口的返回序列 trace | 每语料/每腿 `verify.txt`、`rawkey-oracle.txt`、`read-trace.txt`、`report.md` | ① 闭（§2.2）；npp 可先预演 | **已关账（DA227，2026-12-21）**：npp 33/33（DA218）；第二语料 `node.exe` 19 表全 MATCH；`M1-B` 两腿 trace 0 差异、data-only FNV 两腿同，`Relocations` 13,234（npp）/ 83,064（node），详见 §4.1.1 |
| `M2` | 写路径取证：构造负载双腿（`status` 0..6 × `Bytes` null/非 null × `Values` 0/1/3 元素 × 同址多行），行写 + 索引维护，跨引擎互读，undo/redo strict | `store-manifest.json`、`source-hashes.json`、`wiring-counts.txt`（`rowWrites`/`maintenanceWrites`/`fallbackWarnings`）、`report.md` | `M1` 关账；`A13` 现状（只用 `allocKey`，不依赖 delete） | **已关账（DA228，2026-12-21）**：「范围 A：reloc 行写切换 + 计数器」，计数在 `RelocationNativeRowSwitch`；C2 run `50718186783` 两语料 trace 差异 0、索引行数==主表行数 83,109 / 13,279、`fallbackWarnings=0`、4 个 oracle `dbdump --verify` 全 PASS；`maintenanceWrites`/`fallbackWarnings` 记 "deferred to M3"，详见 §4.1.2 |
| `M3` | 出口取证：两语料 + 构造负载 digest 差分对、无 JVM 读回、全库逐字节（掩码口径）、非退化基线复跑 | 目录 `evidence/ls8-reloc/<YYYYMMDD>-m3/` 全量判据产物 | `M2` 关账 + 第二语料基线库（`node.exe`；`A12` 已完成，DA226） | **已关账（DA229，2026-12-21）**：出口 runner `docs/programdb/tools/ls8-m3/run-ls8-reloc-m3-pair.sh` + `full_db_mask_compare.py` 随 PR #48 入库（5 文件 +602/−4，产品 Java/Rust 0 改动）；run `50734276216` 两语料 digest 全 MATCH、4 次 `dbdump --verify` 全 PASS（`count=83109` / `13279` ×2 腿）、全库掩码 `MASKED-IDENTICAL`（114/85 与 100/71）、`maintenanceWrites=171 >= rowWrites=45`（native 腿）、`fallbackWarnings` 4 条全 0；非退化 `db-native 643/0/0/30`、`sm-native 1205/0/0/4`，详见 §4.2.2 |

### 4.1.1 `M1` 结果（2026-12-21，DA227，已关账）

`M1-A` 取证工具三件先落地（PR #39，merge `d51b610f`；978 行，只读取证、产品零接线），`M1-B` 再跑两语料两腿（run `50697031791`）：

| 项 | npp（v8.9.8.1） | `node.exe`（v22.24.0 win-x64） |
|---|---|---|
| trace 行数 | 46,320 | 290,666 |
| 排除 `TRACE-FNV` 后差异 | 0 | 0 |
| `Relocations#0` | `count=13234` `keyfnv=28b61b734d36fe2d` `bodyfnv=cbf29ce484222325` | `count=83064` `keyfnv=75a1baf87e22da9a`（trace 原文） |
| `SIZE` | `n=13234 full=13234 setfull=13234 sethalf=6618 points=13224` | `n=83064 full=83064 setfull=83064 sethalf=41533 points=82995` |
| verify | 两次 `exit 0` | 两次 `exit 0` |
| data-only FNV（两腿同） | `2c8fef0f01515150` | `27533773718cf345` |

- 两腿库与内核同源：npp `db` sha256 `f937365e…bc9497`（20,250,624 B）；node `db` sha256 `994562a9…f20d59`（170,672,128 B）；`dll` 均为 `5b9a6a27…e1da125`、`abi=0x10006`。
- **根同步修复（#40，merge `693e0171`）是 `M1-B` 的前提**：C11/结构写此前丢弃内核 `gn_table_put` 返回的新表根（ABI 结果结构无 root 字段），薄壳从不调 `updateRootBufferIdFromNative`，导致落盘「块表根新、子块表根旧」；关掉 `nativeL2IndexRow` 或 `nativeRelocationRowCodec` 后 `-process` 在 `Collections.sort(null)` 处 NPE。修复为 `gn_mem_add_block_res` 16→32 B 尾部追加 `out_root[2]`、新增 `gn_mem_struct_commit_roots`、壳侧 `adoptRootFromNative`；`GN_ABI_VERSION` 仍 `0x10006`。`node.exe` 重导后三次重开逐字段相同（`blocks=8 subs=13 parentKeys=8 orphanBlocks=0 blocksRoot=5355 subsRoot=5356`，`ERROR|Exception`=0）。**旧 DLL 写坏的 `.gbf` 坏根已落盘，改代码救不回来，只能重导。**
- 工具口径：PR #41（merge `828efdd9`）把 `RelocationReadTrace` 的 `traceFnv` 排除 `LEG` 行（+4/−1，trace 内容未动）；补前两腿 `TRACE-FNV` 必然不等，补后相等。
- 判据结论：两语料 trace 0 差异 + data-only FNV 两腿同 ⇒ `Relocation` 读路径对，`M1` 关账。写路径不在本阶段（`M2`）。
- 交付脚本三处缺陷（踩坑记录，详见 DA227 第六节）：① 假设「五开关全 false 的 Java 腿」存在（C7 后不存在）；② `Skip 1` 只跳过 `LEG`、未跳过派生 `TRACE-FNV`，原平台永远不可能 PASS；③ 另有若干移植偏差记在 `PORT-NOTES`。

### 4.1.2 `M2` 结果（2026-12-21，DA228，已关账）

`M2`（reloc 行写切换 + 计数器，范围 A）合入 `master`（merge `2d755dab`）。C2 判据跑在 schema 修复（#45，`5cccbb8b`）与交付脚本修复（#46，`49782b91`）之后，run `50718186783`（artifact `ls8-m2-pair` 17,615,657 B）：

| 项 | npp（v8.9.8.1） | `node.exe`（v22.24.0 win-x64） |
|---|---|---|
| trace 行数 / 比较行 | 46,432 / 46,430 | 290,778 / 290,776 |
| 差异 | 0 | 0 |
| 索引行数 == 主表行数 | 13,279 | 83,109 |
| db 体积 | 20,250,624 B | 170,672,128 B |

- `fallbackWarnings=0`（写读两趟、两腿全 0）；`maintenanceWrites`/`fallbackWarnings` 在 `wiring-counts.txt` 标 "deferred to M3"，按裁定**不写 0**（两处出处不同，不换算）。
- 4 个 oracle（每腿 main + index）`dbdump --verify` 全部 `RESULT: PASS` 且 `exit 0`。
- 两腿 fnv/sha256 **不同**（leg 各自落盘）；digest 比较排除 `LEG` 与派生 `TRACE-FNV` 后**逐字节相等**。
- 期间两处修复：schema 校验（#45：`Values` 列 `BinaryField` vs 子类 `BinaryCodedField`，`Field.isSameType` 精确类比拒绝，`hasSameSchema` 实例同一性短路 ⇒ 导入成功、重开后写入才崩）、交付脚本三处（#46：`currentProgram.startTransaction`、`sed -E` 剥 ` (GhidraScript)`、`tail -n +2` 跳 `LEG`）。`testStalePageMidPageContinuesAtNeighbour` 在扁平内存引擎下必失败，登记为**既有失败**（需 full 引擎或 `native-table-real.init.gradle`）。详见 DA228 §二/§四/§五。

### 4.2 验收判据（`M3` 出口，五条）

1. **行等价**：两语料 `Relocations` 主表 digest（`count`/`keyfnv`/`bodyfnv`）在 Java 腿与内核腿**逐字节同**；
   构造负载腿同（覆盖 `Bytes` null/非 null 两形态）。
2. **索引一致**：`Relocations#0` 的键多重集 == 主表 `ADDR_COL` 编码值的多重集；索引行数 == 主表行数。
   **现行判据（`node.exe`，2026-12-21，DA226；`M1` 起沿用）**：`Relocations` **83,064**；run `50663181408` 的 19 表全 MATCH
   （`rows_compared=173323`、`row_diffs=0`、`RESULT: PASS`），`dbdump --verify` **25 PASS / 0 FAIL**，
   `.gbf` 170,672,128 B / `f0003351…b260`、内核 ABI `0x10006` ACTIVE；同轮锚点 `Symbols#0` **79,543**、
   `Comment History#0` **8,886**、`Function Data` **64,891**（分别供 `LS-3`/`LS-2b`/`LS-6` 引用）。
   **历史判据（13,234 / 11,484 / 4,399 那组，DA218；保留不改）**：随 shell32 线 STOP 一并退为历史，
   **不再作 `M1` 现行判据**；口径提醒：本轮行腿只覆盖 9 张长键表，10 张索引表 `mode=off` 仅到 digest 级。
   `dbdump --verify` 的索引摘要仍须与 Java oracle 一致。
3. **跨引擎互读**：内核写 → 关全部 native 开关重开同一 `.gbf`，Java B+ 树读回逐字节同；Java 写 → `dbdump --verify` 同值。
4. **无 JVM 读**：`dbdump --verify` 对**同一落盘库**出摘要并与 Java oracle 一致；判据是**表数 / 行数 / 逐键 `keyfnv` /
   逐体 `bodyfnv`** 四层 digest，**不再使用整文件 sha/FNV 作门禁**（DA218：`.gbf` 无字节级确定性，见 §4.3 指纹条）；
   整文件指纹只作同一次运行内两腿配对的标识。
5. **非退化（native 口径，与基线同口径对比）**：
   - `:DB:test` **takes 641 / failures 0 / errors 0 / skipped 30**；
   - `:SoftwareModeling:test` **1196 / 0 / 0 / 3**；
   - 失败集 **`new=0 gone=0`**（DA220：DB 46 条残项已归零；历史构成为 `DBFixedKeyIndexedTableTest` 22 + `DBIndexedTableTest` 22 +
     `DBFixedKeySparseIndexedTableTest#testFixedKeySparseIndex` 1 + `NativeCodeRowCodecTest#rollbackUndoRedoStayReadableThroughBothPaths` 1，
     SM 0 条、`UnionDBTest#testDeleteMany` 已由 DA214 修绿；旧读数 630/46/30、1189/0/3 作历史保留，DA221 订正）；
   - 口径：`cargo build --release` + 模块 `ghidra_native.dll` + `native-mem.init.gradle` + `native-table-module.init.gradle`；
     **换口径须先重钉基线**（DA213 §五、DA214 §五、DA215 §二）。
   - 裸口径（无 DLL）读数不作基线（失败集为环境缺失）。

附加不变量（非出口判据，但 `M1`/`M2` 必查）：`fallbackWarnings=0`；`deleteRefused=0`（本域无 delete 调用面）；
`unsupportedIterators` 不因 `0x33` 增加；`M2` 的 `maintenanceWrites` ≥ 写入行数（索引项逐条落）。

### 4.2.1 `M3` 两个计数的口径（2026-12-21 裁定）

`M2` 把 `maintenanceWrites`/`fallbackWarnings` 记为 "deferred to M3"（§4.1.2、DA228 §一/§七）。`M3` 按下列五条收：

1. **全局口径，不做按域归因。** 两者保持 `db.NativeIndexFieldIterator` 的全局静态量；§4.2 的两条不变量在全局口径下成立且更强
   （全局 `fallbackWarnings=0` 必然蕴含本域 0）。按域归因是实现层的额外收益，**不属 `M3` 出口**，记为残余。
2. **`maintenanceWrites` 判据只在 native 腿生效**，分母用适配器的 `rowWrites`（`M2` 已举证的同一个量），要求
   `maintenanceWrites >= rowWrites`，不满足即 fatal。Java 腿该值按定义为 0，**不作为失败**，但证据逐次打印并在台账写明
   「Java 腿 `maintenanceWrites` 恒 0，比较不适用」，不得用 0 冒充通过。
3. **`fallbackWarnings` 保持全局、6 个落点全计**（现状不改），`M3` 只断言两腿全程 `== 0`。消费期
   `NativeFallbackFieldIterator:207` 的回退天然被全局计数覆盖；适配器前后差值方案（会漏掉该落点）**不采用**。
4. **机制 A**：直接读现有 `public static` 访问器（`NativeIndexFieldIterator.maintenanceWrites()`/`fallbackWarnings()`，
   `NativeIndexFieldIterator.java:145,157`），**不改 `db` 层、不新增 public API、ABI 不动**。**不并入**
   `RelocationNativeRowSwitch.countersText()`：`M2` 的 `WIRING-COUNTS` 行与 `RelocationNativeRowSwitchTest` 中「不含这两项」
   的断言保持原样。证据走 `RelocationWiringCounters` 既有的独立 `DB-COUNTERS` 行；新断言只在 `M3` runner
   `docs/programdb/tools/ls8-m3/run-ls8-reloc-m3-pair.sh`，**不改** `M2` 的 `run-ls8-reloc-write-pair.sh` 及其正则。
5. **边界**：两个计数是 `M3` 的出口子项，不是前置补丁。**不重跑** `M2` 写路径对、不补造 `M2` 证据入仓；
   `M3` 自己的 digest 差分对顺带产出 `DB-COUNTERS` 即为举证。

### 4.2.2 `M3` 结果（2026-12-21，DA229，已关账）

`M3` 出口取证跑在 PR #48 head（merge 后 `master` 为 `6993cdce`；runner + 掩码比对工具入库，5 文件 +602/−4，**产品 Java/Rust 0 改动**）。run `50734276216` success，两个 job `pair` + `nondegradation`；证据**只在 artifact** `ls8-m3-pair` / `ls8-m3-nondegradation`，未入仓。

| 项 | node（`node.exe` v22.24.0 win-x64） | npp（v8.9.8.1） |
|---|---|---|
| pair 退出码 | `pair_exit_node=0` | `pair_exit_npp=0` |
| main / index digest | MATCH / MATCH | MATCH / MATCH |
| `dbdump --verify`（4 次） | 全 PASS，`Relocations` / `Relocations#0` 各 `count=83109` ×2 腿，exit 0 | 全 PASS，各 `count=13279` ×2 腿，exit 0 |
| 全库掩码比对 | `MASKED-IDENTICAL tables=114 compared=85 unsupported=0 diffRows=0` | `MASKED-IDENTICAL tables=100 compared=71 unsupported=0 diffRows=0`（其余字段同为 0） |
| native 写腿计数 | `maintenanceWrites=171 >= rowWrites=45`（PASS） | 同 |
| Java 写腿计数 | `maintenanceWrites=0 rowWrites=0 verdict=N/A` | 同 |
| `fallbackWarnings`（写/读 × 两腿） | 4 条全 0 | 4 条全 0 |
| 整库指纹（**不作判据**） | 170,672,128 B（fnv `2297545e517eb0ea` / `ed69c0fd7582a825`） | 20,250,624 B（`41b3a3713430a070` / `6b07120b5383597c`） |

- 行数 83,109 / 13,279 = 语料基线 83,064 / 13,234 + 构造负载 45。
- 判据读数：行等价（判据 1）与索引一致（判据 2）由两腿 main/index digest 差分对（全 MATCH）与 4 次 `dbdump --verify` 落定；无 JVM 读回（判据 4）由 `dbdump --verify` 对同一落盘库出摘要；另加全库掩码行比对（`MASKED-IDENTICAL`）。非退化（判据 5）：`db-native 643/0/0/30`（53 类）、`sm-native 1205/0/0/4`（136 类），均 exit 0。DB 相对锚点 641/0/0/30 的 +2 即 schema 修复（#45）新增两例；SM 相对 1196/0/0/3 的 +9 已逐类对上（`RelocationNativeRowWiringTest` +4、`FunctionNativeRowSwitchTest` +4、`RelocationNativeRowSwitchTest` 7→8），+1 skip 为 `SignatureClusterProductWiringDiffTest#productWiringLegsAndNoJvmReadAgree`（该 job 不构建 `dbdump`，`Assume` 跳过）。
- 计数口径按 §4.2.1：全局、不按域归因；`maintenanceWrites >= rowWrites` 只在 native 腿生效，Java 腿记 `N/A`；`fallbackWarnings` 6 个落点全计、断言全程 0；机制不动（不改 `db` 层、不新增 public API、ABI 不动），证据走既有 `DB-COUNTERS` 行，`WIRING-COUNTS` 与 `RelocationNativeRowSwitchTest` 的「不含这两项」断言保持原样。
- 门禁读数：`declarations=321 exports=321`；`SUMMARY total=906 exempted=1 roleMarked=48 unexempted=857 r8PublicOracle=0 unclassified=0 files=36 registerEntries=4 staleEntries=3 staleRoleMarkers=0`；`RATCHET new=0 grown=0 stale=0 unexempted=857 baseline=555`；`mem-regression` 151/0/0/0（22 类）。
- 残余：按域归因未做；掩码只套 DA186 Q4=a 的 7 组、未扩；证据只在 artifact。详见 DA229 §七。

### 4.3 证据落盘口径（沿用 `evidence/ls5c-signature` 形态）

- 目录：`docs/programdb/evidence/ls8-reloc/<YYYYMMDD>-<tag>/<leg>/`，`<tag>`=`npp|shell32`，`<leg>`=`java|native`；
  `M3` 用 `<YYYYMMDD>-m3/`，下按 `legA-<tag>/`、`legB-<tag>/` 分腿（沿用 `evidence/ls5b-leaf-digest/20261214-m3/`）。
- 每腿必交：`verify.txt`（带 provenance 头：tag / source-project / database / db-sha256 / db-bytes / corpus / tables /
  dbdump / command / oracle kept+dropped / exit）、`report.md`（PASS/FAIL + 差异）、`store-manifest.json`
  （库文件名、bytes、FNV-1a64、SHA256、表行数）、`source-hashes.json`（脚本/Java/Rust 源哈希）、`*.log.cmd`。
- 只交判据产物与溯源；`.gbf`、`project/`、`corpus/` 是可再生捕获，落 `build/ls8-reloc/<tag>/`，**不入库**
  （`docs/programdb/evidence/README.md:9-18`、`.gitignore:97-113`）。
- **库指纹口径（DA218 定稿，取代 DA217 的过渡写法）**：`.gbf` **没有字节级确定性**——同一语料三次重建字节数相同但内容不同。
  本轮 `19,890,176 B / 43d46f57… / ABCE02A3…`，参考 `19,922,944 B / f6c7a05c… / A432278C…`，**差 −32,768 B**。
  ⇒ `M1`/`M3` 判据**改为表数 / 行数 / 逐键 `keyfnv` / 逐体 `bodyfnv` digest**，**不再用整文件 sha 或固定 `bytes` 做门禁**；
  `store-manifest.json` 照记整文件指纹，但标注「非判据、仅同次运行配对用」。
- 判定在 Rust（`dbdump --verify` 的退出码），脚本不按文本判 PASS/FAIL（`run-ls5c-rawtable-pair.ps1:20-27` 的既有约定）。

## 5 风险、停车、回滚、未验证

### 5.1 风险

1. **`A12` 未完成导致的残留风险（单列）**：shell32 的 `Relocations#0`（以及全库索引兄弟）在 LS-4 `M1` 之后
   **从未有过表清单或对拍**，唯一数据点是 M1 之前的 `reader=unsupported`。后果：① 无法闭，`M1` 的双语料判据、
   `M2` 的写路径双腿、`M3` 的全库逐字节全部停在 npp 单语料；「壳侧/内核在 shell32 上等价」这一结论**完全无证据**。
   该缺口不能由 npp 结果外推，也不能用「LS-4 M1 的 npp 90,007 键」代替（不同语料、不同库）。
   **订正（2026-12-21，DA226/DA227）**：第二语料改 `node.exe` 后 ① 已闭、`M1` 已关账；本条保留为 shell32 线的历史风险，不再作为现行卡点。
2. **可判性口径**：本片只用 `-noanalysis` 基线判等价（与既有片一致）；全分析会因 `MingwRelocationAnalyzer`
   等写者产生更多行，行数不可直接比。若要覆盖分析期写路径，须另立「写流量探针」并以事件序列判，不得混用。
3. **`Bytes` 列 null 的语义不在行里**：V6 设计上，null 表示「原字节从 FileBytes 取」，取数逻辑在
   `RelocationManager.getOriginalBytes`（`RelocationManager.java:115-144`，逐字节 `getAddressSourceInfo`）。
   行等价**不覆盖**这段语义；它属 `LS-1` 内存域，且 `LS-1` 仍有 D2–D8 残余（DA185/DA190）。本片只登记，不承接。
4. **索引与主表两条写路径不同源**：主表行走 `NativeTableStorage.put`，索引项走 `FieldIndexTable.tryNativeMaintain`
   （空体 `NativeFieldKeyTable.put`）。任何一侧失败都只记计数并回退该条（`FieldIndexTable.java:310-330`），
   可能留下「行写了、索引项没写」的不一致。`M2` 必须显式断言「索引行数 == 主表行数」且 `fallbackWarnings=0`，
   否则不能宣称写路径等价。
5. **undo/redo 后的索引句柄**：DA214 已修 `UnionDBTest#testDeleteMany`（索引句柄跨 undo/redo 失效），
   但 reloc 的读全靠索引；`M2` 必须用 strict 形态（undo 与 redo 之间不读）验证，否则会得到假通过（DA214 §一）。
6. **反向起点仍回 Java**：`before=false`（反向定位）在 `NativeIndexFieldIterator` 侧记 `start_field` 后回 Java
   （`FieldIndexTable.java:450`）。本域调用面只用 `atStart=true`（`RelocationDBAdapterV6.java:100-114`），
   故当前不受影响；若未来新增反向入口，须重判。
7. **`0x30`/`0x80` Byte 分量债务**（§1.3）：本簇不触发，但任何「给 Byte 列建索引」的 schema 变更都会把它变成阻塞项。

### 5.2 停车条件

1. 需要改 `.gbf` 字节布局、schema 版本、列序或列类型 ⇒ 停。
2. 需要新增内核导出、改既有导出签名或 bump `GN_ABI_VERSION` ⇒ 停（含「顺手扩键形状语义」）。
3. 需要动 V1–V5 升级路径（`upgrade`/`preV6DataMigrationUpgrade`/`RELOCATION_STATUS_ADDED_VERSION` 判定）⇒ 停。
4. 需要把 `Address` 编解码、`Relocation` 对象语义、或 `getOriginalBytes` 的原字节取数搬进内核 ⇒ 停（出片）。
5. 需要翻任何开关默认（含 `nativeRelocationRowCodec`、全局三开关）⇒ 停，另立单（DA215）。
6. 需要把 `0x30`/`0x80` 索引的带界定位当作已等价 ⇒ 停（DA213 债务未修）。
7. shell32 索引兄弟在 `A12` 完成前仍无法取证，却要求「双语料通过」⇒ 停并报数，不得用 npp 单语料外推。
8. 任何要求改事件产生位置以「配合」本片的方案 ⇒ 停（§3.6 已裁定「行写下沉、事件留壳」，偏差留待 T2）。

### 5.3 回滚

- 回退＝**测试树内对拍回退**：关掉本片开关（方案 A）或全局三开关，Java 路径产出对照产物（契约 §10 前言注，DA172）。
- 关闭时字节不变：不改 `.gbf` 布局、不改 schema、不改列类型，产物仍可被纯 Java 引擎直接打开（§10 共同不变量 1）。
- 回退自证：`M1`/`M2` 各留「开关关」腿的 `-noanalysis` 基线与 `dbdump --digest`（与开工前逐字节同）。

### 5.4 未验证项（截至本单）

1. shell32 `Relocations` / `Relocations#0` 的 `M1` 后表清单与对拍（shell32 线 STOP；第二语料改 `node.exe` 后已由 DA226/DA227 覆盖，本条保留为历史）。
2. 构造负载形态（`Values` 元素个数分布、`Bytes` null 与非 null 的混合比例、同址多行的顺序语义）——由 `M2` 定。
3. 升级库（V1–V5）在本片开关下的可读性——本片不出片，未测。
4. `MingwRelocationAnalyzer` 分析期写路径的行数/事件序列——未测。
5. `M3` 全库逐字节（掩码墙钟/随机 fileId/程序 id/日期文本，DA186 Q4=a）在 reloc 表上的具体差异归因——未测。
6. `0x30`/`0x80` 索引族的带界定位（§1.3）——未测，且本片不修。
7. 语料版本：已 pin **v8.9.8.1**（13,234 行，与参考一致）；前一轮 v8.9.9.1（13,388 行）的 **154 行差额未归因**——已不影响判据，但差额来源仍未查明（DA218）。
8. `base-tests` 429 按基础设施问题登记（DA217），未计入本片判据；其与本片的因果关系未验证。
9. `M1` 门禁的期望值目前依赖脚本内的语料相关固定串：本轮 scratch gate 因沿用旧语料期望而**假红**（非缺陷）。后续门禁应按语料动态推导期望（DA218），该改造**未做**。

## 6 待裁定（本单不改口径，交用户/协调者）

1. **`0x30`/`0x80` 的 Byte 分量（已裁定 2026-12-19：按实测处理，范围不变）**：实测两语料 `Relocations#0` 是 `0x33`，
   两语料表清单里也没有 `0x30`/`0x80` 键型的表（§1.1、§1.3）。故 §1.3 的写法与 §5.2 停车条件 6 保持原样，
   `0x30`/`0x80` 只作为「DA213 债务的适用条件」登记，**不并入本片范围**、不新增判据。
2. **事件归属（已裁定 2026-12-19）**：选 (a)——行写下沉、事件留壳，按 a/b/c 先例登记为**同一已知偏差**，
   留待 T2 统一收口，不新增第三种做法。落字见 §3.6。
3. **开关方案 A/B/C**（§3.5）：本文件按 A 写判据；选 B 需把「开关双腿」改述为「全局三开关双腿」。
4. **DA148 的顺序**：DA148 原文是「① 满足后写片设计开工 `M1`」；本单按用户裁定**先落片设计、`M1` 仍等 ①**。
   这不改 DA148 的 `M1` 开工口径，只把「片设计成文」与「① 关闭」解耦。
5. **台账回填（本单已做，docs-only）**：`STAGE-INDEX.md` 的 `LS-8` 行已回填「片设计已落（文件路径）、`M0` 可做、
   `M1` 仅 npp 预演、`M2`/`M3` 等 ① 闭且 `M3` 需 shell32 基线库」，DA148 条目已追加状态注（片设计已落、① 未闭）；
   两处只回填状态与路径，不改 DA148 的立项与判据口径。
