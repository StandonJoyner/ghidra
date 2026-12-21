# `LS-7` 片设计：References 域（`program.database.references`）

> 依据：DA64（L2 = 业务域纵向迁移）、DA67（LS 编号与片内 `M1`/`M2`/`M3`）、DA148（`LS-7` 登记为候选，
> 且须在 `LS-6` 之后；动态表所有权须先裁定）、DA85（L2 单片入口只看「可开关回退 + 不改 `.gbf`」）、
> DA213 §7.1.3（`0x30`/`0x80` Byte 分量键序债务登记为「片外」）、DA214/DA215（native 基线口径、本轮不翻默认）、
> DA216–DA218（`LS-8` 的 `M0` 形态、npp 语料 pin、整文件指纹退出判据）、DA220（native 基线钉正）。
> 模板口径：`docs/programdb/design/l2-slice-function-design.md`（`LS-6` `M0`）§1/§2/§4/§5/§6；
> `docs/programdb/design/l2-slice-relocation-design.md`（`LS-8`）§4.2/§4.3。
>
> **状态（2026-12-22 更新）：`M0` 已完成（docs-only，2026-12-20，基线 `84238e0d`）；`M1` **已关账**
> （DA231，2026-12-22：两语料两腿 oracle/verify 一致、动态表实枚举、哨兵形态计数相同、非退化全量失败集
> `new=0 gone=0`，见 §4.1.1）；`LS-7` 已立项（正式号 `DA231`）；`M2`/`M3` 未开工。**
> 六条进入判据（2026-12-22 状态）：① **已闭（DA231）**、②③ 满足、④ **已闭**（三类清单已落盘、契约 §10.8 **定稿**）、
> ⑤ **已闭（DA231）**、⑥ 已落字。详见 §2.1。
> 本片**不改产品代码、不改 ABI、不改 `.gbf` 布局、不改任何开关默认**；`M1` 只读取证，
> 开关只给建议（§6），不落骨架。
>
> **台账歧义登记（本单不替 owner 裁定）**：① `FromBigRefList_*` 表族在台账里从未被点名（§2.3）；
> ② 动态 `BigRefList_*` 的建表/毁表所有权在 DA148 里明写「须先裁定」（§2.4）；
> ③ DA148 记「事件面 9 类」，其中 4 类是跨域事件（`SYMBOL_ASSOCIATION_*` / `EXTERNAL_ENTRY_*`，§1.4）。
> 三条均不阻断 `M0`（只做文档面）；**DA221 已全部裁定**（见下）。
>
> **owner 已批（DA221，2026-12-20）**：① `FromBigRefList_*` **入片**；② 动态 `BigRefList_*` 所有权选 **A**
> （行下沉内核、建表/毁表留 Java、不扩 ABI）；③ 4 类跨域事件沿用「行写下沉、事件留壳」，
> 并在 `t1-target-spec.md` §9.2.4 统一登记一条 T1 例外（不逐片登记）。

## 0 一句话

References 域的**行存储已经在既有缝里**（`FROM REFS` / `TO REFS` 是 `0x03` 长键 + `[Int, Binary(, Byte)]`，
动态 `BigRefList_<hex>` 是 `0x03` 长键 + 6 列 + `Address` 索引列，索引兄弟 `#0` 是 `0x33`），
没有新缝要开；但本域与既有三片不同之处在于**同一条"引用列表"有两种落盘形态**：

1. **小列表**：`FROM REFS` / `TO REFS` 一行，整张引用列表压成一段 `Ref Data` blob（`RefListV0.encode`）；
2. **大列表**：同一行的 `Ref Data` 置 **NULL 作哨兵**，引用改存进**按地址键动态命名**的表
   `BigRefList_<hex>`（TO 侧）/ `FromBigRefList_<hex>`（FROM 侧），阈值 `BIG_REFLIST_THRESHOLD = 1700`。

所以本片是「**证成片 + 边界片**」：行等价证明不难（行体对内核是原值），难点全在
**blob 编码归属**（留 Java）与**动态表生命周期**（DA221 选 A：行下沉、建毁表留 Java）。三条域内事实必须在 `M1` 之前钉住：

1. **键有三种来源**：`FROM REFS`/`TO REFS` = `AddressMap` 地址长键；`BigRefList_*` = `table.getMaxKey()+1`；
   blob 内的 `symbolID` 是他表引用。内核只能保证「给定键的字节原值往返」（§1.2）。
2. **同一行体有两种语义**：`Ref Data` 非空 = 小列表 blob；`Ref Data` 为 NULL = 大列表哨兵，真数据在动态表
   （`BigRefListV0.java:108-110`、`:460-470`）。内核不得把 NULL 当"空列表"。
3. **动态表是"行操作的一部分"**：追加到 1700 触发建表并改写主行（`RefList.java:94-105`），
   清空时 `deleteAll` + `deleteTable` + 删主行（`BigRefListV0.java:337-343`）。

## 1 范围（三类清单）

### 1.1 表簇（2026-12-20 只读核对 + 既有证据）

行数取 `docs/programdb/evidence/l2-mem/20261209-n8/` 的 `-noanalysis` 基线表清单
（npp `tables.txt` / shell32 `tables.txt`，2026-12-09 快照）。

| 表 | `ver` | 键型 | 列编码（`fields=`） | 行数 npp / shell32 | `reader` | 出处 |
|---|---:|---|---|---:|---|---|
| `FROM REFS` | 0 | `0x03` `LongField`（键名 `From Address`） | `2,5`（Int,Binary） | **32,870 / 73,556** | `ok` / `ok` | `npp-n9/tables.txt:32`；`shell32-n1/tables.txt:33` |
| `TO REFS` | 1 | `0x03` `LongField`（键名 `To Address`） | `2,5,0`（Int,Binary,Byte） | **18,111 / 43,416** | `ok` / `ok` | 同上 `:33` / `:34` |
| `BigRefList_<hex>` | 1 | `0x03` `LongField`（键名 `RefID`） | `3,0,0,0,3,3` | npp **1 张 / 1,707 行**；shell32 **5 张**：2,594 / 2,522 / 2,089 / 1,948 / 1,730 | `ok` / `ok` | 同上 `:99` / `:100,102,104,106,108` |
| `BigRefList_<hex>#0` | 0 | `0x33` `IndexField(Long,Long)` | 无列（索引 backing table） | `rows=-`（快照不读索引行） | `unsupported` / `unsupported`（**该快照早于 LS-4 `M1`**） | 同上 `:100` / `:101,103,105,107,109` |
| `FromBigRefList_<hex>` | 1（同 schema） | `0x03` | `3,0,0,0,3,3` | **两语料 absent**（代码路径存在，见 §2.3）；**DA221 已批入片** | — | 无该行；`BigRefListV0.java:122-125` |

- 两语料表数：npp **100** 张、shell32 **108** 张（分布见 `evidence/ls6-m0/.../report.md` §3.1）。
  References 域在两语料合计 **4 / 12 个条目**（`FROM REFS`、`TO REFS`、每张 `BigRefList_*` 及其 `#0`）。
- 行数合计（仅上表三类主表）：npp **52,688**（32,870 + 18,111 + 1,707）、
  shell32 **127,855**（73,556 + 43,416 + 10,883）——即 DA148「FROM/TO 两语料 52k/128k 行」的算术来源。
- **`FROM REFS` / `TO REFS` 没有索引兄弟**：两张表都用 `createTable(name, schema)` 建，不带索引列
  （`FromAdapterV0.java:38`、`ToAdapterV1.java:49`）。
- **`BigRefList_*` 有 1 个索引兄弟 `#0`**：`createTable(getTableName(), BIG_REFS_SCHEMA, new int[] { ADDRESS_COL })`
  （`BigRefListV0.java:100-101`），键族 `0x33`、不含 Byte 分量 ⇒ DA213 §7.1.3 的 `0x30`/`0x80` 债务
  **本片不触发**（§5.3 停车条件 5 仍保留为适用条件）。
- **动态表名不带补齐**：`Long.toHexString(key)`（小写、无前导零），见 `BigRefListV0.java:124`；
  实测名如 `BigRefList_20000000003fcfa0`（21 字符）。名字长度随地址键变化，**不能按固定名枚举**。

### 1.2 键语义（同类清单①的硬前提）

| 表 | 行键来源 | 证据 | 后果 |
|---|---|---|---|
| `FROM REFS` | `AddressMap` 地址长键：`addrMap.getKey(fromAddr, true)`（可分配） | `RefListV0.java:86-89`（`createNew`）；查表用 `getKey(from, false)`（不分配）`ReferenceDBManager.java:1560-1563` | 键归地址图（`LS-4`/`UC-C1` 的缝），不走 `Table.getKey()`/`allocKey` |
| `TO REFS` | 同上，只是 `toAddr` | `RefListV0.java:67-70`；`ReferenceDBManager.java:1565-1568` | 同上 |
| `BigRefList_<hex>` / `FromBigRefList_<hex>` | **`table.getMaxKey() + 1`**，负数回 0 | `BigRefListV0.java:202-206` | 由 Java 侧算好传入；**不是** `Table.getKey()`，内核不得改写/重编号 |
| 表名里的 `<hex>` | 该列表自身地址键的十六进制 | `BigRefListV0.java:122-125` | 表名 ↔ 地址键一一对应；改名/重编号 = 破坏格式 |
| blob 内 `symbolID` | 他表（`Symbols`）行键 | `RefListV0.java:541-543`、`:553-555` | 只存原值，不反查、不校验存在性 |

> 记法：本片把「`FROM REFS`/`TO REFS` 的键 = 地址图的地址键」记为不变量 **K1**；把「大列表行键 = `maxKey+1`」记为 **K2**。
> 二者都是领域事实，不是内核可自行推导的规则；任何要求内核「按地址分配键」或「按 symbolID 分配键」的设计
> 都会触发 §5.3 停车条件 2。

### 1.3 manager / adapter 清单（三类清单①）

| # | 组件 | 职责（本片相关部分） | 位置 |
|---:|---|---|---|
| A1 | `ReferenceDBManager` | 增删改编排、`fromCache`/`toCache`（各 100）、事件发出、变量引用缓存 | `ReferenceDBManager.java:79-80`、`:337-418`、`:1560-1568`、`:1618-1660` |
| A2 | `FromAdapter` / `FromAdapterV0` | `FROM REFS` schema 与行 CRUD、`from` 侧迭代 | `FromAdapter.java:33-40`；`FromAdapterV0.java:33-123` |
| A3 | `ToAdapter` / `ToAdapterV1` | `TO REFS` schema（多 `Ref Level` 列）与行 CRUD | `ToAdapter.java:39-47`；`ToAdapterV1.java:38-150` |
| A4 | `RefList` / `RefListV0` | 小列表 blob 编解码、行体更新 | `RefList.java:27-105`；`RefListV0.java:42-44`、`:522-560` |
| A5 | `BigRefListV0` | 动态表建/读/删、一行一引用 | `BigRefListV0.java:40-125`、`:196-216`、`:306-343`、`:319-323`、`:460-470` |
| A6 | `RefListFlagsV0` | blob 内 flags 位域（primary/offset/hasSymbolID/shift/source） | `RefListFlagsV0.java:27-124` |
| A7 | `_SharedTable` 只读适配器 | 旧库（升级前）读路径 | `FromAdapterSharedTable.java`、`ToAdapterSharedTable.java`；`FromAdapter.java:69-78` |
| A8 | `OldStackRefDBAdpater` | 旧 `Stack References` 表（仅 `OpenMode.UPGRADE`） | `OldStackRefDBAdpater.java:31-36`、`:95-103` |
| A9 | `MemReferenceDB` / `OffsetReferenceDB` / `ShiftedReferenceDB` / `StackReferenceDB` / `ExternalReferenceDB` / `EntryPointReferenceDB` | 语义层对象（行解码后才存在） | 各文件；本片**不迁**（§1.6） |

### 1.4 事件 / undo 面（三类清单②）

DA148 记「事件面 9 类最宽」，按代码逐条落位（全部在 `ReferenceDBManager`）：

| # | 事件 | 触发点 | 域归属 |
|---:|---|---|---|
| E1 | `ProgramEvent.REFERENCE_ADDED` | `:1627` | 引用（本片） |
| E2 | `ProgramEvent.REFERENCE_REMOVED` | `:1635` | 引用（本片） |
| E3 | `ProgramEvent.REFERENCE_TYPE_CHANGED` | `:1643` | 引用（本片） |
| E4 | `ProgramEvent.REFERNCE_PRIMARY_SET`（原拼写如此） | `:1652` | 引用（本片） |
| E5 | `ProgramEvent.REFERENCE_PRIMARY_REMOVED` | `:1656` | 引用（本片） |
| E6 | `ProgramEvent.SYMBOL_ASSOCIATION_ADDED` | `:1241` | **跨域**：符号关联（`LS-3`） |
| E7 | `ProgramEvent.SYMBOL_ASSOCIATION_REMOVED` | `:1250` | **跨域**：符号关联（`LS-3`） |
| E8 | `ProgramEvent.EXTERNAL_ENTRY_ADDED` | `:1553` | **跨域**：外部入口（`ExternalManagerDB`） |
| E9 | `ProgramEvent.EXTERNAL_ENTRY_REMOVED` | `:1557` | **跨域**：外部入口 |

- `EXTERNAL_ENTRY_*` 的载体仍是 `FROM REFS`：外部入口引用以 `Address.EXT_FROM_ADDRESS` 为 from 键
  （`:1487`、`:1531`、`:1547`），所以"行归本片、事件归别域"本身就是现状。
- **裁定（沿用 a/b/c、`LS-6`、`LS-8` 先例）**：本片 `M2` **只下沉行写，9 类事件仍由壳侧发出**；
  这是与契约 §10 共同不变量 2（DA174 订正后「事件产生/类型/顺序/参数归 Rust」）的**同一已知偏差**，
  留待 T2 统一收口，不新增第三种做法。
- **undo/redo**：行写/删都在调用方事务内；`M2` 必须用 DA214 的 **strict 形态**
  （undo 与 redo 之间不读中间态）验证 `Table`/索引句柄跨 undo/redo 仍可用。

### 1.5 记录编码面（三类清单③）

| 形态 | 列/字段 | 编码要点 |
|---|---|---|
| 小列表（`FROM REFS`） | `Number of Refs`(int) / `Ref Data`(binary) | blob = 每条引用 `11 B` 起：8 B 对端地址键（BE）+ 1 B flags + 1 B `RefType.getValue()` + 1 B opIndex；`symbolID >= 0` 时 +8 B；offset/shift 引用 +8 B（`RefListV0.java:42-44`、`:533-560`） |
| 小列表（`TO REFS`） | 同上 + `Ref Level`(byte) | `Ref Level` = 该 TO 列表内引用等级最大值（初值 -1，`RefListV0.java:170-178`、`:516-518`） |
| 大列表（`BigRefList_*`） | `Address`(long) / `Flags`(byte) / `Type`(byte) / `OpIndex`(byte) / `SymbolID`(long) / `Offset`(long) | 一引用一行；`Address` = 对端地址键；`RefID` 键 = `maxKey+1`；`Address` 列有索引（`BigRefListV0.java:44-54`、`:202-215`） |
| 哨兵 | `Ref Data` = NULL | 表示"本地址键的引用在动态表里"，不是"空列表"（`FromAdapterV0.java:61-64`；`BigRefListV0.java:108-110`、`:460-470`） |

`Address` / `DataType` 等对象**不进** `db.Record`：地址一律以 `AddressMap` 的长键编码进 blob 或 `Address` 列。
内核义务到此为止——**blob 的位域、`RefType` 数值、flags 语义都不解析**（§1.6 第 1 项）。

### 1.6 非目标（「不含」栏）

**本片不含（出片）**：

1. **blob 编解码**：`RefListV0.encode`/`decode`（`:533-613`）与 `RefListFlagsV0` 位域语义留 Java；
   内核只存/取 `Ref Data` 原字节，不得按位解释、不得重组。
2. **动态表生命周期**：1700 阈值的建表/改写主行（`RefList.java:94-105`）、清空时的 `deleteAll` + `deleteTable`
   （`BigRefListV0.java:337-343`）**按 DA221 选 A 留 Java**（§2.4），`M1` 只读、不建表。
3. **`Reference` 对象族与语义层**：`MemReferenceDB` 及 offset/shift/stack/external/entry-point 子类、
   `RefTypeFactory`、符号解析、`isExternalBlockAddress` 等留壳侧。
4. **变量引用 API**：`getReferencedVariable`、`getReferencesTo(Variable)`、`variablesCache`（`:49`、`:660-711`）
   属 `LS-6`（FunctionManager）+ `LS-3`（Variable Storage/Symbols）的交界，本片不迁。
5. **旧表与升级路径**：`Stack References`（`OldStackRefDBAdpater`）、`Memory References`（升级时删除，`:122-125`）、
   `FromAdapterV0/V1` 的 `upgrade`/`_SharedTable` 只读适配器（`FromAdapter.java:69-127`、`ToAdapter.java:76-134`）留 Java。
6. **事件 9 类**（§1.4）：类型、顺序、参数与发出位置不变，仍由壳侧发。
7. **`.gbf` 布局、schema 版本、列序、列类型、`GN_ABI_VERSION`（现值 `0x0001_0006`）、任何开关默认值**。
8. **merge/diff**：`ReferenceMerger` 等合并语义出片。
9. **`FROM REFS` 之外的"引用镜像"语义**：`Symbols` 侧别名/关联信息归 `LS-3`，`Data`/`Instructions` 的
   操作数引用列归 `LS-2`。

## 2 现状与入口条件

### 2.1 六条判据现状（`STAGE-INDEX.md` §3）

| # | 判据 | 现状 | 判定 | 依据 |
|---|---|---|---|---|
| ① | 存储侧先就位 + 差分/一致性证据 | `FROM REFS`/`TO REFS`/`BigRefList_*` 两语料 `reader=ok`；三开关全开时它们已在 `engine=native`（§2.2）；`M1` 首轮两语料两腿立目取证已完成（`FROM REFS`/`TO REFS` 两语料 count/keyfnv/bodyfnv 两腿逐字节同；动态表实枚举 npp 1 / node 8 逐表同判；`#0` 行数==主表、verify exit 0；`oracle: MATCH`） | **已闭（DA231，2026-12-22）** | §2.2；盘点 §2/§3；§4.1 `M1`；§4.1.1 |
| ② | `L1′` 删除前提（可开关回退、不改 `.gbf`） | 可开关回退；全局三开关已具备；本片不改 `.gbf` | **满足** | DA85；`NativeTableStorage.java:516-519` |
| ③ | 门禁有结论（G6 回归护栏） | G6 沿用 DA65 PASS；锚点**以 `M1` 动工前复跑为准**（`84238e0d` 口径 DB `641/0/0/30`、SM `1196/0/0/3`，DA220） | **满足** | DA65、DA220 |
| ④ | 片内三类清单齐备 | ① 本文件 §1.3、② §1.4、③ §1.5 **已落盘**；契约 §10.8 **已于 2026-12-22 定稿** | **已闭（2026-12-22）** | 本文件；契约 §10.8 |
| ⑤ | 大语料判据可用（两语料、确定性/顺序敏感可分、n≥8 容忍） | 两语料均有行（快照合计 52,688 / 127,855）；第二语料＝`node.exe`（DA226）；`M1` 首轮按 `dbdump --list` 实枚举动态表（npp 1 张 / node 8 张 = 7 `BigRefList_*` + `FromBigRefList_fffffffffffffffe`），两语料两腿逐表 digest/索引/形态计数取证完成；四层 digest oracle 条目 npp 4 / node 18，verify 全 exit 0；非退化 native 口径 DB 643/0/0/30、SM 1205/0/0/4（暴露 dbdump 重跑单测 PASS ⇒ 等价 1205/0/0/3），失败集 `new=0 gone=0` | **已闭（DA231，2026-12-22）** | §1.1、§2.2；§4.1 `M1`；§4.1.1 |
| ⑥ | 回滚与停车条件写明 | 本文件 §5.3/§5.4 数值化 | **满足** | 本文件 |

⇒ 2026-12-22 立项，`M1` 首轮两语料两腿闭证（不设「npp 预演」前置轮），④ 已闭，`M1` 于 2026-12-22 已关账（DA231）；
§2.4 动态表所有权已由 DA221 裁定为 A。

### 2.2 既有证据（**不是** `LS-7` 立目，口径也不同）

| 来源 | 语料/口径 | 内容 | 判定 |
|---|---|---|---|
| `evidence/l1-tables/20261208-0148-table-report-analysis/` | npp **全分析**、**三个原生开关全开**、`TableReport` | 62 表 / 57 张 `engine=native`；`FROM REFS` **128,286**、`TO REFS` **55,199** 均 `engine=native`；6 张 `BigRefList_*` 也 `native`（索引兄弟未列引擎） | **已验证**：说明"缝已覆盖本域"，但**不是** `-noanalysis` 口径、不是 `LS-7` 立目 |
| `evidence/l1-tables/20261208-0224-table-report-scale/` | 同一 npp 全分析库（45,072,384 B） | `dbdump` 与 Java `TableDigest.java` 的 **`FROM REFS` digest 对**：`count=128286 keyfnv=6b35b2dad826c172 bodyfnv=be2ee3ab555a5dfb` 两腿相同（`dbdump-digest.txt:10` vs `java-digest.txt:65`）；`TO REFS` 55,199 **无 digest**；6 张 `BigRefList_*` 合计 17,209 行 **无 digest** | **已验证（仅 FROM REFS）**；口径是全分析，且 oracle 只点了 10 张表 |
| `evidence/l2-mem/20261209-n8/{npp-n9,shell32-n1}/tables.txt` | 两语料 `-noanalysis` | 行数与 `reader` 见 §1.1 | **已验证（清单）**；无 digest |
| `evidence/l2-mem/20261209-n8/*/summary.txt` | 两语料 `-noanalysis` ON/OFF 对拍 | 只含 `ADDRESS MAP` / `File Bytes`（`tables=2`） | **不含 References 域** |

⇒ 结论：**"行已在内核服务"有存在性证据，"行等价"没有 `LS-7` 立目的证据**；这正是 ① 的缺口。

### 2.3 台账缺口：`FromBigRefList_*` 从未被点名

- 代码里 from 侧动态表名是 `"From" + "BigRefList_" + hex(key)`（`BigRefListV0.java:122-125`），
  与 to 侧的 `BigRefList_<hex>` 是两个名字族。
- `STAGE-INDEX.md` §4 第 6 行与 §4.1 `LS-7` 行都只写 `BigRefList_*`；全 `docs/` **零命中** `FromBigRefList`
  （2026-12-20 `grep`），两语料清单里也**没有任何** `FromBigRefList_*` 条目。
- 本单的处理：**只登记事实**——代码路径存在、语料未出现、台账未点名；`M1` 取证必须按
  "from 侧动态表存在就先枚举、不存在就记 absent"处理，不得因为台账没写就当作不存在。
  是否把它写进 §4 范围列，由 owner 在立项时定。**DA221 已批：入片**（`STAGE-INDEX.md` §4/§4.1 与本文件 §1.1 已按此登记）。

### 2.4 动态表所有权：已裁定选 A（DA221；选项表保留）

DA148 明写 `LS-7` 的「动态 BigRefList 所有权须先裁定」，本单只把选项与影响列清：

| 选项 | 内容 | 影响 | 风险 |
|---|---|---|---|
| **A** | 行归内核；**建表/毁表/名字生成/哨兵改写留 Java** | 最小改动；`M2` 只覆盖"已存在表的行写" | 大列表转换那一刻仍是 Java 写路径；"由谁写这一行"在转换前后不同源 |
| **B** | 建表/毁表也下沉内核 | 需要内核暴露"按名建/毁表 + 表名派生"能力 | 与契约 §10 共同不变量 1（不改 `.gbf` 布局）与 3（不引第二写者）边界最近；ABI 必然扩张 |
| **C** | `BigRefList_*` 整族出片，本片只做 `FROM REFS`/`TO REFS` | 范围最小、可先关账 | 大列表语料（npp 1 张 1,707 行、shell32 5 张 10,883 行）留在 Java，等价结论不覆盖 |

**裁定（DA221，owner 已批）：选 A。** 行下沉内核；建表/毁表/名字生成/哨兵改写留 Java；不扩 ABI。

**执行口径（DA221 选 A）**：`M2` 只下沉**已存在**动态表的行写，不下沉建/毁表；`M1` 只读（不触发建表）；
`M3` 的「行等价」结论必须显式标注覆盖到哪一形态（小列表 / 大列表 / 两者）。

### 2.5 与 `LS-6` 的排序依赖

- `ReferenceDBManager` 的写路径与读语义都调 `FunctionManager`：
  `addStackReference` → `getFunctionContaining`（`:454`）、`getReferencedVariable`（`:663`）、
  `getReferencesTo(Variable)`（`:679`）。
- DA148 据此把 `LS-7` 排在 `LS-6` 之后。**排序已满足**：`LS-6` 的 `M0`/`M1` 已于 2026-12-22 关账（DA230），
  §5.3 停车条件 7 不再构成阻塞；`LS-7` `M1` 于同日开工（`DA-待定-ls7`）。

## 3 读取路径

### 3.1 主表行读（稀疏点查）

| 步 | 动作 | 位置 |
|---:|---|---|
| 1 | `addrMap.getKey(addr, false)`（不分配） | `ReferenceDBManager.java:1560-1563`、`:1565-1568` |
| 2 | `DbCache<RefList>`（容量 100）查缓存 | `:60-61`、`:79-80` |
| 3 | miss → `adapter.getRefList(...)` → `table.getRecord(key)` | `FromAdapterV0.java:58-67`；`ToAdapterV1.java:73-82` |
| 4 | `table.getRecord` 走 `NativeTableStorage`（三开关同开时），否则 Java B+ 树 | `Table.java` 的 `getRecord`；`NativeTableStorage.java:516-519` |
| 5 | `Ref Data != null` → `RefListV0` 就地解码；`== null` → `BigRefListV0`（再 `getTable(name)`） | `FromAdapterV0.java:61-64`；`BigRefListV0.java:104-120` |

### 3.2 迭代（原键序）

- `FROM REFS`/`TO REFS` 的地址迭代：`AddressKeyIterator` → `Table.longKeyIterator(min,max,start)`
  （`AddressKeyIterator.java:167`、`:179`、`:191`、`:204`；`Table.java:2878-2889`）→
  原生时 `NativeLongKeyIterator`，Java 时 `LongKeyIterator`。
- `BigRefList_*` 的引用迭代：`table.iterator()`（主键序 = `RefID` 升序，即插入序），见
  `BigRefListV0.java:294`、`:321-323`、`:493`。

### 3.3 索引兄弟 `#0`（`0x33`）

- 触发点：`BigRefListV0.getRef(Address refAddress, int opIndex)` 用
  `table.findRecords(new LongField(addrMap.getKey(refAddress, false)), ADDRESS_COL)`
  （`BigRefListV0.java:310-318`）→ 走 `Address` 列索引，即 `#0` backing table。
- 读实现：`NativeIndexFieldIterator`（属性 `ghidra.db.nativeL2IndexRow.enabled`，默认 `true`，
  `NativeIndexFieldIterator.java:53`、`:74`；`FieldIndexTable.java:437-455`）。
- 该快照里 `#0` 是 `reader=unsupported`，是 **LS-4 `M1` 之前**的口径（`reader_can_open` 当时要求 `key_type==3`），
  **不得当作现状**；`M1` 必须用 LS-4 `M1` 之后的 `reader_can_open` 复跑并给 `rows`/digest。

### 3.4 大列表（动态表）

- 主行 `Ref Data` 为 NULL 时，读路径转 `program.getDBHandle().getTable(name)`（`BigRefListV0.java:111-115`）；
  表不存在直接抛 `IOException`（`:112-114`）。
- 行内 `Address` 列存"对端地址键"：from 侧存 toAddr，to 侧存 fromAddr（`:207`、`:233-234`）。

### 3.5 无 JVM 读

- `dbdump --list`：枚举表（动态表按名出现，可直接看到 `BigRefList_<hex>`）；
- `dbdump --digest <表名>`：`count`/`keyfnv`/`bodyfnv`；
- `dbdump --verify`：对 oracle 判定，以退出码表达（与 `LS-5c`/`LS-8` 同口径）。

## 4 里程碑 `M0`–`M3`

### 4.1 阶段、交付物与依赖

| 阶段 | 内容 | 交付物 | 依赖 | 状态 |
|---|---|---|---|---|
| `M0` | 准入补齐：三族表盘点（§1）、六条判据现状（§2.1）、既有证据与缺口（§2.2）、台账缺口（§2.3）、动态表所有权选项（§2.4）、读取路径（§3）、边界与停车（§5）、契约 §10.8 草案、开关建议（§6） | ① 本文件；② 盘点 `evidence/ls7-m0/20261220-inventory/report.md`；③ 契约 §10.8 草案；④ `STAGE-INDEX` 与 DA 回填；⑤ 开关**建议**（不落代码） | 无（只读） | **本单完成（docs-only，2026-12-20）** |
| `M1` | 只读路径取证：两语料（先 npp）逐表 digest 差分对 + `BigRefList_*#0` 键摘要 + 五个读入口返回序列 trace（**五个读入口**：R2 `Table.getRecord(long)`、R3 `AddressKeyIterator`、R4 `Table.findRecords`→`NativeIndexFieldIterator`、R5 `Table.iterator()`、R6 `DBHandle.getTable(name)`；R1 `DbCache` 是实现细节、R7 `dbdump` 是 oracle 工具，均不算入口，某入口对某表族不可达时记 `ABSENT reason=...`，不硬凑五项） | 每语料/每腿 `verify.txt`、`rawkey-oracle.txt`、`read-trace.txt`、`report.md`、`invariants.txt`、`store-manifest.json`、`source-hashes.json`、`*.log.cmd` | ①⑤ **由本轮两语料两腿闭证**（不设前置轮）；npp pin v8.9.8.1 + 第二语料 `node.exe`（DA226）；`dbdump`；JDK 25 | **已关账（DA231，2026-12-22）**：两语料两腿 read-trace npp 54421/54421、node 650733/650733 `MATCH`（`TRACE-FNV` `116b24c88dd89000`/`fd97d24cbdefc79c`）；动态表实枚举 npp 1 / node 8；`#0` 行数==主表、verify exit 0；`oracle: MATCH`；非退化失败集 `new=0 gone=0`，详见 §4.1.1 |
| `M2` | 写路径取证（**行级**）：构造负载双腿（小列表 blob、`Ref Data` NULL 哨兵、≥1700 触发的大列表、删除到空）＋ 行写 + 索引维护写（大列表 `Address` 列）＋ 跨引擎互读 ＋ undo/redo strict | `store-manifest.json`、`source-hashes.json`、`wiring-counts.txt`、`report.md` | `M1` 关账 + §2.4 所有权裁定 | **未开工** |
| `M3` | 出口取证：两语料 + 构造负载 digest 差分对、无 JVM 读回、非退化基线复跑 | `evidence/ls7-m0/<YYYYMMDD>-m3/` 全量判据产物 | `M2` 关账 + 第二语料（`node.exe`）基线库（`A12`，DA226） | **未开工** |

### 4.1.1 `M1` 结果（2026-12-22，DA231，已关账）

两语料两腿取证跑在 PR #65（`5295313e`）与 #66（`795e89fc`）之后的 `master` `795e89fc`；证据在
`build/ls7-m1/evidence/{npp,node}/{java,native}/`，未入仓。

| 项 | npp | node（`node.exe`） |
|---|---|---|
| 动态表实枚举（`dbdump --list`） | **1 张**：`BigRefList_20000000003fcfa0` | **8 张**：7 张 `BigRefList_*` + `FromBigRefList_fffffffffffffffe` |
| `FROM REFS` count / keyfnv / bodyfnv | 32870 / `2cd1456fed1c7446` / `f82629b345735a2` | 396333 / `ea8752f74d5dbc77` / `c8346cb42540cdd2` |
| `TO REFS` count / keyfnv / bodyfnv | 18111 / `3f1970d58e41b7d1` / `9f08e5fb32f269a5` | 188331 / `5baae8e3f83d1b40` / `69141e068bb66f4e` |
| 动态主表 digest（两腿逐表同） | 1 张：1707 / `5cd27938b9abf84a` / `536171264f5c3a7c` | 8 张：count 3714 / 7281 / 1962 / 3335 / 1919 / 2855 / 4302 / 7629（详见 DA231 §三） |
| `#0` 行数==主表 / `IDXSET` | 1 张：1707/1707，`equal=1` | 8 张：3714/3714、7281/7281、1962/1962、3335/3335、1919/1919、2855/2855、4302/4302、7629/7629，`equal=1` |
| `dbdump --verify` / oracle 条目 | 4 个 oracle digest 条目（main 3 + index 1），4 份 verify 全 `exit=0` | 18 个 oracle digest 条目（main 10 + index 8），4 份 verify 全 `exit=0` |
| read-trace（两腿） | `MATCH` lines=54421，`TRACE-FNV=116b24c88dd89000` | `MATCH` lines=650733，`TRACE-FNV=fd97d24cbdefc79c` |
| 哨兵形态（两腿相同） | FROM null=0 paired=0；TO null=1 paired=1；`BigRefList_20000000003fcfa0` pairedNullRows=1 orphan=0；`orphanNull=0 leaked=0` | FROM null=1 paired=1；TO null=7 paired=7；7 张 `BigRefList_*` 各 pairedNullRows=1 orphan=0；`orphanNull=0 leaked=0` |
| 计数（native 腿） | probe `pointQueries=18 maintenanceWrites=126 unsupportedIterators=1 servedRows=0 fallbackWarnings=0`；trace `pointQueries=1726` | probe 同；trace `pointQueries=33023` |
| 非退化全量（native 口径） | DB 643/0/0/30；SM 1205/0/0/4（全量首跑；暴露 dbdump 后单测 PASS ⇒ 等价 1205/0/0/3）；失败集 `new=0 gone=0` | 同 |

- **如实标注**：`ghidra.db.nativeReferenceRowCodec.enabled` 目前没有产品开关，两腿都传该 `-D` 也不起作用；两腿真实差异面＝索引读路径（`nativeL2IndexRow` java=false / native=true）与读入口序列；主表行等价由 `TableDigest`(Java) 对 `dbdump --verify`(Rust) 承担，**不称「两套实现逐行等价」**。
- **三处偏差**（详见 DA231 §五）：`nativeReferenceRowCodec` 无产品开关；native 腿 `servedRows=0` 故 `fallbackWarnings=0` 只记不作证据；probe 对负键表 `FromBigRefList_fffffffffffffffe` 的 `orphan=1` 属 `partnerKey>=0` 守卫瑕疵，FORM 计数 `paired=1 orphanNull=0` 一致。
- **机制类工具契约事实**（详见 DA231 §六）：headless 日志前缀/后缀须在归一化阶段剥（先删尾随空格再剥后缀，否则 ` (GhidraScript)` 带进 oracle 字段）；负键表键守卫不能用 `>=0`。

### 4.2 `M1` 出口判据

> 六条自 2026-12-22 起为 `M1` 出口判据（owner 裁定，`DA-待定-ls7`）；①⑤ 由 `M1` 首轮两语料两腿闭证，不另设「npp 预演」前置轮。

1. **行等价（主表）**：`FROM REFS` / `TO REFS` 两语料 `count`/`keyfnv`/`bodyfnv` 在 Java 腿与内核腿逐字节同
   （主表用 `TableDigest.java` vs `dbdump --digest`）。
2. **行等价（大列表）**：每张 `BigRefList_<hex>` 主表同判；表名按 `dbdump --list` 的实际出现枚举，
   **不得**写死 npp 的 1 张、shell32 的 5 张或 `node.exe` 的 7 张（DA226）。
3. **索引兄弟**：每张 `BigRefList_<hex>#0` 用 `TableRawDigest.java -StoredKeys` vs `dbdump --verify`；
   键多重集 == 主表 `Address` 列编码值多重集；索引行数 == 主表行数。
4. **哨兵形态**：`Ref Data` 为 NULL 的主行必须落在"有对应动态表"一侧；`Ref Data` 非空的主行不得有同名动态表
   （转换的一段窗口除外，`M1` 只读不产生窗口）。判据是两腿**形态计数**相同，不是单看行数。
5. **无 JVM 读**：`dbdump --verify` 对**同一落盘库**出摘要并与 Java oracle 一致；判据是四层 digest
   （表数 / 行数 / 逐键 / 逐体），**不用整文件 sha 或固定 `bytes`**（DA218：`.gbf` 无字节级确定性）。
6. **非退化**：native 口径 `:DB:test` **641/0/0/30**、`:SoftwareModeling:test` **1196/0/0/3**
   （`84238e0d` 口径，DA220；**以 `M1` 动工前复跑为准**），失败集 `new=0 gone=0`。

附加不变量（非出口判据，但 `M1`/`M2` 必查）：`fallbackWarnings=0`；`FROM REFS` 表里
`Address.EXT_FROM_ADDRESS` 键那几行走 `EntryPointReferenceDB` 语义但**行体不做特殊处理**；
`BigRefList_*#0` 的 `unsupportedIterators` 不因本片增加。

### 4.3 证据落盘口径

- 目录：`docs/programdb/evidence/ls7-m0/<YYYYMMDD>-<tag>/<leg>/`，`<tag>`=`npp|node|shell32`，`<leg>`=`java|native`；
  `M3` 用 `<YYYYMMDD>-m3/`，按 `legA-<tag>/`、`legB-<tag>/` 分腿（沿用 `evidence/ls5b-leaf-digest/20261214-m3/`）。
- 每腿必交（§4.1 与本节**取并集**，不二选一）：`verify.txt`（provenance 头：tag / source-project / database /
  db-sha256 / db-bytes / corpus / tables / dbdump / command / oracle kept+dropped / exit）、
  `read-trace.txt`、`rawkey-oracle.txt`、`invariants.txt`、`report.md`（PASS/FAIL + 差异）、
  `store-manifest.json`、`source-hashes.json`、`*.log.cmd`。
- `.gbf`、`project/`、`corpus/` 是可再生捕获，落 `build/ls7-m0/<tag>/`，**不入库**
  （`docs/programdb/evidence/README.md:9-18`、`.gitignore:97-113`）。
- 判定在 Rust（`dbdump --verify` 退出码），脚本不按文本判 PASS/FAIL（`run-ls5c-rawtable-pair.ps1:20-27`）。

## 5 边界、风险与停车

### 5.1 与相邻片的交界

| 邻片 | 交界点 | 本片立场 |
|---|---|---|
| `LS-6`（Function） | 写路径调 `FunctionManager`（`:454`/`:663`/`:679`）；变量引用 API | **排序前置**：`LS-6` 先行；变量引用 API 出片（§1.6 第 4 项） |
| `LS-3`（Symbols） | blob 内 `symbolID`；`SYMBOL_ASSOCIATION_*` 事件；`Symbols` 行 | 只存原值；不反查、不校验；事件留壳（§1.4） |
| `LS-4`（索引/`FileBytes`） | `AddressMap` 地址键（K1）；`0x33` 索引读（`#0`）；地址迭代器 | 键归地址图；索引读写沿用既有缝；`#0` 复跑取证归本片 `M1` |
| `LS-1`（Memory） | `EXTERNAL` 块判定（`isExternalBlockAddress`）、`EXT_FROM_ADDRESS` 行 | 语义留 `LS-1`/壳侧；本片只碰行体 |
| `LS-2`（Code） | `Data`/`Instructions` 的操作数引用列、`Listing` 的引用查询 | 出片；本片不碰 code 表 |
| `LS-8`（Reloc） | 同为「地址键 + 索引兄弟」形态，可复用其 `M0`/`M1` 模板与 `-StoredKeys` 口径 | 复用模板，不合并范围 |
| `ExternalManagerDB` | `EXTERNAL_ENTRY_*` 事件与外部名空间 | 事件与语义出片 |

### 5.2 风险

1. **把 `Ref Data = NULL` 当空列表**：会导致大列表主行被写成"空"，真引用留在动态表里永久失联。
   规避：§0 事实 2、§1.5 哨兵行、§4.2 判据 4 的形态计数。
2. **动态表名写死/按固定名枚举**：npp 1 张、shell32 5 张、`node.exe` 7 张（DA226），名字含地址键、长度可变（§1.1）。
   规避：按 `dbdump --list` 实际出现枚举；判据只对"实际出现的表"判。
3. **键被内核重编号**：K1/K2 都是"给定键原值往返"，一旦内核自行分配，`AddressMap` 与动态表名会错位。
   规避：§1.2、§5.3 停车条件 2。
4. **blob 被内核解析/重组**：flags 位域、`RefType` 数值、opIndex 都是有符号/位域细节，误解码会静默改行体。
   规避：§1.6 第 1 项、§5.3 停车条件 3。
5. **`#0` 的 `unsupported` 快照被当现状**：那是 LS-4 `M1` 之前的 `reader_can_open` 口径。
   规避：§3.3；`M1` 必须复跑。
6. **第二语料 pin**：shell32 只记 `bytes=8306176`、版本与 sha256 未 pin；现由 `node.exe` 替代并 pin（DA226：exe 87,428,936 B / `f691be79…ca825`）。仍未按本片立目复跑，不能声称"两语料等价"（§5.5 第 1 项）。
7. **`0x30`/`0x80` Byte 分量债务**（DA213 §7.1.3）：本片 `#0` 是 `0x33`（Long,Long），不触发；
   但若将来给 `Flags`/`OpIndex`（Byte）建索引，会立刻落在该债务上（§5.3 停车条件 5）。
8. **事件跨域**：9 类里 4 类不属于本域；按事件归属拆片会与 `LS-3` 撞车。规避：§1.4 裁定"行下山、事件留壳"。

### 5.3 停车条件

1. 需要改 `.gbf` 字节布局、schema 版本、列序或列类型 ⇒ 停。
2. 需要给 `FROM REFS`/`TO REFS` 引入内核键分配/键校验，或给 `BigRefList_*` 重编号（违反 K1/K2）⇒ 停，另立内核单元。
3. 需要内核解析/重组 `Ref Data` blob 或 flags 位域 ⇒ 停（§1.6 第 1 项）。
4. **动态表所有权（§2.4）未裁定就要下沉建/毁表** ⇒ 停。
5. 遇到 `0x30`/`0x80` 的 Byte 索引分量时，不得把带界定位当作已等价（DA213 §7.1.3）；
   要么先按该口径改 `KeyOrder`，要么只做无界叶链顺序读。
6. 第二语料（`node.exe`，DA226）未按本片立目复跑，却要求"双语料通过" ⇒ 停并报数，不得用 npp 单语料外推。
7. `LS-6` 未关账就先开 `LS-7` `M1` ⇒ 停（DA148 的排序依赖）。
8. 需要新增内核导出、改既有导出签名或 bump `GN_ABI_VERSION`（含"顺手扩键形状语义"）⇒ 停。
9. 需要翻任何开关默认（含本片开关、全局三开关）⇒ 停，另立单（DA215）。

### 5.4 回滚

- 回退＝**测试树内对拍回退**：关掉本片开关（§6）或全局三开关，Java 路径产出对照产物（契约 §10 前言注，DA172）。
- 关闭时字节不变：不改 `.gbf` 布局、不改 schema、不改列类型，产物仍可被纯 Java 引擎打开。
- 回退自证：`M1`/`M2` 各留"开关关"腿的 `-noanalysis` 基线与 `dbdump --digest`（与开工前逐字节同）。

### 5.5 未验证项（截至本单）

> 2026-12-22 回填：第 2–5、10 项由 `M1` 首轮两语料两腿正面取证（工具 `docs/programdb/tools/ls7-m1/`），
> 第 1 项语料 pin 已定；第 6–9 项仍属 `M2`/`M3`，第 11 项待骨架单。

1. **语料 pin**：npp 已 pin v8.9.8.1（exe **8,546,288 B** / sha256 `C52C9ED2…B3CF`，DA218/DA214 引用）；
   **第二语料已由 shell32 改为 `node.exe`**（Node.js **v22.24.0 win-x64**：zip **35,732,120 B** /
   sha256 `4263b6f7…e3366`，exe **87,428,936 B** / `f691be79…ca825`，均与官方 `SHASUMS256.txt` 一致；DA226）；
   shell32 只知 `bytes=8306176`，按 STOP 处理、不再作第二语料。2026-12-09 快照所用 npp 版本未单独 pin，
   故 §1.1 的行数只能作"快照读数"，`M1` 必须在 pin 后复跑。
2. `FROM REFS`/`TO REFS` 的 `-noanalysis` digest 差分对——未跑（全分析口径只有 `FROM REFS`，§2.2）。
3. `BigRefList_*` 主表与 `#0` 的 digest / 键摘要——未跑。
4. `FromBigRefList_*` 是否存在——两语料 absent，代码路径未取证（§2.3）。
5. `Ref Data` NULL 哨兵与动态表的形态计数——未跑。
6. 写路径（小列表 blob 追加、大列表转换、清空删表）等价——`M2` 才做。
7. 构造负载形态（≥1700 触发阈值、from/to 两侧各一、删除到空）——由 `M2` 定。
8. 升级库（`Stack References`、`Memory References`、`_SharedTable` 旧库）在本片开关下的可读性——本片出片，未测。
9. 事件 9 类在 native 行写下是否逐条同序——`M2` 才做（本片不改事件）。
10. 第二语料（`node.exe`）的 References 域表清单与行数——DA226 的 19 表对拍按 `LS-8`/`A12` 口径，不构成本片表清单复核，未测。
11. 开关骨架与单测——本单未落（§6，只给建议）。

## 6 开关骨架建议（**本单不落代码**）

> 本单是 docs-only；以下只是给后续实施单的规格建议，**不改任何产品代码**。

- **名字**：`ghidra.db.nativeReferenceRowCodec.enabled`，**默认 `false`**。
- 语义：与 `LS-8` 的 `ghidra.db.nativeRelocationRowCodec.enabled`、`LS-6` 的
  `ghidra.db.nativeFunctionRowCodec.enabled`、`LS-5c` 的 `ghidra.db.nativeDataTypeSignatureRowCodec.enabled` 同形——
  **域分类/取证门，不是第二存储路径选择器**。单独开它零行为变化；真正走内核仍要全局三开关同开
  （`NativeTableStorage.java:516-519`；DA215 §一）。
- 分类器 `forSchema(Schema)` 建议（精确匹配，不做前缀"猜测"以外的推断）：
  1. `FROM REFS`：键名 `From Address` + 2 列 `[Int, Binary]` + 列名 `[Number of Refs, Ref Data]` + `ver=0`；
  2. `TO REFS`：键名 `To Address` + 3 列 `[Int, Binary, Byte]` + 列名 `[Number of Refs, Ref Data, Ref Level]` + `ver=1`；
  3. `BigRefList_*` / `FromBigRefList_*`：**按前缀**识别动态表名（两种前缀都收），再核 6 列
     `[Long, Byte, Byte, Byte, Long, Long]` + 列名 `[Address, Flags, Type, OpIndex, SymbolID, Offset]` + `ver=1`；
     前缀必须显式写成两张常量，**不得**用 `contains("BigRefList")` 之类的宽松匹配（会误收 `FromBigRefList_*` 之外的名字）。
- **零产品调用点**：骨架单只交付分类器与单测（正/反例、默认关、不依赖 DLL）。
- 翻默认**另立单**（DA215：本轮不翻任何默认）。
- 骨架**落点与时机**：须在 `LS-6` `M0` 骨架（`FunctionNativeRowSwitch`，已随 PR #22 落地）之后、
  且 §2.4 裁定之后提交；本单不落。

## 7 交付形态、基线钉死与复检清单

### 7.1 本单交付形态

- **docs-only 补丁**，基线 `84238e0d91c0c2fb18daa6d9954ec73a36c24a8d`（`master`）；`git apply --check` 通过。
  **不建分支、不推送、不改产品代码、不动工作树**。
- 目标文件与性质：新增本文件与盘点 `evidence/ls7-m0/20261220-inventory/report.md`；
  修改 `rust-core-boundary-contract.md`（追加 §10.8 草案）、`STAGE-INDEX.md`（`LS-7` 两处状态回填）、
  `decision-log-da153-slices.md`（`DA-待定-ls7` 条目）、`decision-log.md`（未发号条目索引）。
- **本节不内嵌任何文件哈希**：哈希由交付目录的 `SHA256SUMS` 给出，避免写入后自我失效。

### 7.2 基线钉死步骤（`M1` 动工前在干净 master 上跑）

1. **确认基线**：`git fetch` → 在 `master` 上确认当前提交（本单为 `84238e0d`），记录 commit；确认工作树干净。
2. **构建内核**：`native/ghidra-native` 下 `cargo build --release`，暂存 `ghidra_native.dll`（版本/哈希写入证据头）。
3. **挂原生口径**：JVM 侧挂 `native-mem.init.gradle` 与 `native-table-module.init.gradle`
   （`docs/programdb/tools/`），不混用裸口径。
4. **跑两套件**：`:DB:test` 与 `:SoftwareModeling:test`，记录 `takes/failures/errors/skipped` 与**失败集名单**。
5. **比对锚点**：以 `M1` 动工前复跑为准；`84238e0d` 口径实测 `:DB:test` **641/0/0/30**、
   `:SoftwareModeling:test` **1196/0/0/3**（DA220）。失败集 **`new=0 gone=0`**，新测试只增加 `takes`。
   若复跑数字变化 ⇒ **先重钉基线**，再跑 `LS-7` 的 digest，禁止把批次的测试变化误记成 `LS-7` 的退化。
6. **pin 语料**：npp 沿用 `LS-8` 已 pin 的 **v8.9.8.1**（exe 8,546,288 B / `C52C9ED2…B3CF`，DA218）；
   第二语料用 **`node.exe`**（Node.js **v22.24.0 win-x64**：zip 35,732,120 B / `4263b6f7…e3366`，
   exe 87,428,936 B / `f691be79…ca825`，均与官方 `SHASUMS256.txt` 一致，DA226）；shell32 线已 STOP，不再作第二语料。
7. **跑 `LS-7` 取证**：npp 先跑（`FROM REFS`/`TO REFS` 为主锚点，`BigRefList_*` 按实际出现枚举 + `#0` 复跑），
   第二语料（`node.exe`）可用再跑；证据目录与头形态按 §4.3。
8. **文档复检**：`STAGE-INDEX` 的 §4 第 6 行与 §4.1 `LS-7` 行、契约 §10.8 追加位置（§10.7 末尾之后）、
   `decision-log-da153-slices.md` 尾部（若已有新条目则排在其后）、`decision-log.md` 的未发号条目标段。
   DA 号在 master 发（本单用 `DA-待定-ls7`；当前最大正式号 `DA220`，首个空闲 `DA221`）。
