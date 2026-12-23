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
> `new=0 gone=0`，见 §4.1.1）；`M2` **已关账**（DA235，2026-12-23：W1–W9 接线 + 写腿七条判据 + 内核字段键父项删除修复，
> 见 §4.1.2）；`LS-7` 已立项（正式号 `DA231`）；`M3` **已关账**（DA236，2026-12-23：干净同源 + 五条判据 + 跨引擎重开，
> 见 §4.5.1）⇒ **全片 `M0`–`M3` 结束**。**
> **状态（2026-12-22 补口径单，docs-only）：owner 已裁 `M2` 出口判据（六格 + 反空真值门）、接线点、两腿落盘、
> 拒绝字段、负键表入覆盖、骨架单先于接线单；落字见 §4.4。`M2` 已于 2026-12-23 关账（DA235，见 §4.1.2），`M3` 已于 2026-12-23 关账（DA236，见 §4.5.1）。**
> 六条进入判据（2026-12-22 状态）：① **已闭（DA231）**、②③ 满足、④ **已闭**（三类清单已落盘、契约 §10.8 **定稿**）、
> ⑤ **已闭（DA231）**、⑥ 已落字。详见 §2.1。
> 本片**不改 ABI、不改 `.gbf` 布局、不改任何开关默认**；开关骨架已落（DA234）、`M2` 产品接线已入（DA235），
> 开关默认仍 `false`。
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
| `FromBigRefList_<hex>` | 1（同 schema） | `0x03` | `3,0,0,0,3,3` | **npp absent / `node.exe` 1 张**：`FromBigRefList_fffffffffffffffe`（DA231 实枚举，§4.1.1）；**DA221 已批入片** | — | `BigRefListV0.java:122-125`；§4.1.1 |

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
- **负值地址键是 16 字符 `f` 前缀形态**：`Long.toHexString(-2)` = `fffffffffffffffe`，
  语料实测 `FromBigRefList_fffffffffffffffe`（§4.1.1）。判据只按**字符串精确**比较，
  不得按名字长度、前导零或数值正负推断（识别规则见 §4.4.7）。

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
  （2026-12-20 `grep`）；2026-12-20 快照的两语料清单里**没有** `FromBigRefList_*` 条目。
- 本单的处理：**只登记事实**——代码路径存在、语料未出现、台账未点名；`M1` 取证必须按
  "from 侧动态表存在就先枚举、不存在就记 absent"处理，不得因为台账没写就当作不存在。
  是否把它写进 §4 范围列，由 owner 在立项时定。**DA221 已批：入片**（`STAGE-INDEX.md` §4/§4.1 与本文件 §1.1 已按此登记）。
- **2026-12-22 订正（DA231 实测）**：`node.exe` 语料**存在** 1 张 `FromBigRefList_fffffffffffffffe`（§4.1.1），
  即"两语料 absent"已被实测推翻；`npp` 仍 absent。该表纳入 `M1` 读覆盖（补证）与 `M2` 写覆盖（§4.4.8）。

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
| `M2` | 写路径取证（**行级**）：构造负载双腿（小列表 blob、`Ref Data` NULL 哨兵、≥1700 触发的大列表、删除到空）＋ 行写 + 索引维护写（大列表 `Address` 列）＋ 负键表 `FromBigRefList_fffffffffffffffe` 写覆盖 ＋ 跨引擎互读 ＋ undo/redo strict | `store-manifest.json`、`source-hashes.json`、`wiring-counts.txt`、`report.md` | `M1` 关账 + §2.4 所有权裁定 + 开关骨架单（§4.4.9） | **已关账（DA235，2026-12-23）**：W1–W9 接线（PR #78 `5ebcf40c`，6 文件 +725/−56；W8/W9 经适配器漏斗只计一次）；run `51134786251` 两语料 `RESULT: PASS`：npp `table-set count=6` / node `count=18`（两腿 digest 逐字节相同）、`nativeDecodes=1704`、`rowWrites=1718 rowDeletes=5113 rowReads=1710 javaDecodes=0`、B1–B10 共 28 项 step 全 PASS、逐表 count 两路相等（删空表及 `#0` 为 `ABSENT` 非 0）、8 次 verify `RESULT: PASS`/exit 0、native `fallbackWarnings=0 unsupportedIterators=1`；内核字段键父项删除修复（PR #82 `1d414158`，3 文件 +765/−55）后 `fallbackWarnings` 4→0、digest 不变、`cargo` 678→683；详见 §4.1.2 |
| `M3` | 出口取证：两语料 + 构造负载 digest 差分对、无 JVM 读回、非退化基线复跑 | `evidence/ls7-m0/<YYYYMMDD>-m3/` 全量判据产物（每腿 `verify.txt`/`read-trace.txt`/`rawkey-oracle.txt`/`invariants.txt`/`report.md`；根 `main-digest-diff`/`index-digest-diff`/`read-trace-diff`/`cross-engine`/`table-count`/`full-db-mask`/`kernel-consistency`/`report`） | `M2` 关账 + 第二语料（`node.exe`）基线库（`A12`，DA226） | **已关账（DA236，2026-12-23）**：PR #84 `e19a0538`（4 文件 +1471/−3，§4.5 判据 + `tools/ls7-m3/`）；run `51204098689` 两语料 `RESULT: PASS`：干净同源（`.so`/`DB.jar`/`SM.jar` 与 `ghidra.native.kernel.sha256` 三处一致，`verdict: MATCH`）、`main`/`index`/`invariants`/`read-trace` 全 MATCH（trace 66,343 / 662,646 行）、跨引擎重开四腿 `db-sha` 前后相同、`table-count 104/104` 与 `116/116`、`MASKED-IDENTICAL 104/75` 与 `116/87`（diff 全 0）、8 次 verify exit 0、nondegrade `DB 643/0/0/30`/`SM 1225/0/0/4`（`+15` = PR #78 `ReferenceNativeRowWiringTest` 15 个 `@Test`）、`new=0 gone=0`；详见 §4.5.1 |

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

### 4.1.2 `M2` 结果（2026-12-23，DA235，已关账）

`M2` 期间入库 PR #75–#82（补口径 `96c2ba81`、开关骨架 `83b6eb0a`、`M1.1` 探针负键修复 `3f41875f`、接线 `5ebcf40c`、写腿工具 `9c9e64ab`、工具根因修复 `b0636431`/`2053cc25`、内核父项删除 `1d414158`）。`M1.1` 补证 run `51086343993`：node `DYN name=FromBigRefList_fffffffffffffffe rows=7629 first=0 last=0x1dcc gaps=0 pairedNullRows=1 orphan=0`（修前 `orphan=1`），npp 修前/修后 `invariants` 逐字节相同（java `0b603ee9…`、native `53d8e37d…`），两语料 `FORM` 与 DA231 一致。

| 项 | npp | node |
|---|---|---|
| table-set | `count=6`（main 5 + index 3 条 digest） | `count=18` |
| nativeDecodes | 1704 | 1704 |
| 写/删/读 | `rowWrites=1718 rowDeletes=5113 rowReads=1710 javaDecodes=0` | 同 |
| B1–B10 | 28 项 step 全 PASS；`B6` 1700 写 3403 删、`B7` 0 写 1702 删 | 同 |
| 逐表 count 两路 | 全部相等；删空表 `…31000020`/`…31000030` 及 `#0` 均 `ABSENT` | 同 |
| `count-dyn_neg` | 1701 | 9329 |
| verify | 8 次 `RESULT: PASS`、exit 0（`index-verify: VERIFIED`） | — |
| fallback | native `fallbackWarnings=0 unsupportedIterators=1` | 同 |
| 非退化分母（判据 5） | `main 4+1=5 / index 2+1=3 / entries=8` | `main 10+1=11 / index 8+1=9 / entries=20` |

- 拒绝两格 `writeRefused=0 deleteRefused=0`、`REFUSE-lines=0`，标「空真值，不作通过证据」。
- 内核修复：`LS-7` 首次把索引树删到只剩根叶，native 两语料 `fallbackWarnings=4`，四条 `gn_table_delete_fieldkey failed: error -4: field-key leaf removal pending`；`-4` 是 `GN_E_ILLEGAL_ARG`，但触发点是 `engine.rs:2097-2101` 的 `remaining==0 && !path.is_empty()`（注释自述 `need parent entry removal (deleteEntry) -- next batch`），是**内核未实现的父项删除分支**，不是入参非法、与零列索引无关。修后 `fallbackWarnings` 4→0、digest 与第三轮完全一致、`cargo` 678→683、`cargo fmt --check` OK。
- 机制类事实见 DA235 §六；残余见 DA235 §七（拒绝两格空真值、`storage-io` 无故障注入缝、按域归因未做、`M3` 未开工、证据仅在 artifact）。

### 4.2 `M1` 出口判据

> 六条自 2026-12-22 起为 `M1` 出口判据（owner 裁定，`DA-待定-ls7`）；①⑤ 由 `M1` 首轮两语料两腿闭证，不另设「npp 预演」前置轮。

1. **行等价（主表）**：`FROM REFS` / `TO REFS` 两语料 `count`/`keyfnv`/`bodyfnv` 在 Java 腿与内核腿逐字节同
   （主表用 `TableDigest.java` vs `dbdump --digest`）。
2. **行等价（大列表）**：每张 `BigRefList_<hex>` / `FromBigRefList_<hex>` 主表同判；表名按 `dbdump --list`
   的实际出现枚举，**不得**写死 npp 的 1 张、shell32 的 5 张或 `node.exe` 的 7 张 + 1 张 `FromBigRefList_*`（DA226）。
3. **索引兄弟**：每张 `BigRefList_<hex>#0` / `FromBigRefList_<hex>#0` 用 `TableRawDigest.java -StoredKeys`
   vs `dbdump --verify`；键多重集 == 主表 `Address` 列编码值多重集；索引行数 == 主表行数。
4. **哨兵形态**：`Ref Data` 为 NULL 的主行必须落在"有对应动态表"一侧；`Ref Data` 非空的主行不得有同名动态表
   （转换的一段窗口除外，`M1` 只读不产生窗口）。判据是两腿**形态计数**相同，不是单看行数。
5. **无 JVM 读**：`dbdump --verify` 对**同一落盘库**出摘要并与 Java oracle 一致；判据是四层 digest
   （表数 / 行数 / 逐键 / 逐体），**不用整文件 sha 或固定 `bytes`**（DA218：`.gbf` 无字节级确定性）。
6. **非退化**：native 口径 `:DB:test` **641/0/0/30**、`:SoftwareModeling:test` **1196/0/0/3**
   （`84238e0d` 口径，DA220；**以 `M1` 动工前复跑为准**），失败集 `new=0 gone=0`。

附加不变量（非出口判据，但 `M1`/`M2` 必查）：`fallbackWarnings=0`；`FROM REFS` 表里
`Address.EXT_FROM_ADDRESS` 键那几行走 `EntryPointReferenceDB` 语义但**行体不做特殊处理**；
`BigRefList_*#0` 的 `unsupportedIterators` 不因本片增加；负键表的键判据不得出现 `key>=0` 假设、
不得用 `-1` 作无效哨兵（§4.4.8）。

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

### 4.4 `M2` 出口判据与接线口径（2026-12-22 补口径单，docs-only）

> owner 裁定（2026-12-22）：`M2` 照 `LS-6` `M2` 形态取六格计数、单列 `deleteRefused`、负键表入覆盖、
> 骨架单先于接线单。本节只写义务与判据，**不写产品代码**；实现落点在 §4.4.2。

#### 4.4.1 `M2` 出口判据（八条 + 反空真值门三条并行）

两语料（npp / `node.exe`）、两腿（`java` / `native`），以下全部满足才算 `M2` 关账：

| # | 判据 | 判定式 | 分母/口径 |
|---:|---|---|---|
| 1 | 主表行等价 | `FROM REFS` / `TO REFS` 的 `count`/`keyfnv`/`bodyfnv` 两腿逐字节同 | 两语料全部行 |
| 2 | 大列表主表行等价 | 每张 `BigRefList_<hex>` / `FromBigRefList_<hex>` 主表同判 | 表集合由 `dbdump --list` 派生（含负键表） |
| 3 | 索引兄弟一致 | 每张 `#0` 的 `-StoredKeys` 摘要两腿同；**索引行数 == 主表行数** | 同第 2 条表集合 |
| 4 | 内核接收 | `nativeDecodes > 0` | `#0` 索引读的 decode 分流（§4.4.2） |
| 5 | 计数匹配 manifest | `rowWrites` == manifest 期望次数、`rowDeletes` == manifest 期望次数、`writeRefused = 0`、`deleteRefused = 0` | 期望值由 `store-manifest.json` 声明 |
| 6 | 载荷期望行数断言 | 写后主表与每张 `#0` 的 `count` **等于** manifest 声明值 | 逐表，不是只看 `>0` |
| 7 | 回退告警 | `fallbackWarnings = 0` | 读 DA230 全局实测值，不在本域写 0 |
| 8 | 无 JVM 读 | 每腿 main / index 各一次 `dbdump --verify`，**两次都 `exit 0`** | oracle 条目＝`M1` 基线 4（npp）/ 18（node）条 + 构造负载新增；报告里**两者分列** |

计数口径：

- **六格**（`LS-6` `M2` 同集）：`rowWrites` / `rowReads` / `nativeDecodes` / `javaDecodes` /
  `writeRefused` / `deleteRefused`（`l2-slice-function-design.md:413`）。
- **`rowDeletes`**：作为对 `LS-6` 六格裁定的**刻意偏离**保留（owner 已认）。理由：**反空真值需要成功删除计数**。
  `LS-6` 原文是「a successful delete has no counter of its own（the ruling fixes the set at six）」
  （`FunctionNativeRowSwitch.java` 计数注释），本片只破这一格、不扩展到其它量。
- **`maintenanceWrites` / `fallbackWarnings`**：沿用 DA230 全局口径——只读、**不按域归因**、
  **不以本域名义写 0**（`l2-slice-relocation-design.md:287` 先例）；判据 7 读的是全局实测值。
- **java 腿**：六格与 `rowDeletes` 一律记 **`N/A`（结构性 0，不作证据）**，不得写成 `0` 当 PASS 依据
  （DA230 §一：java 腿 `fallbackWarnings=0` 是空真值）。

**manifest 口径（判据 5/6 的分母来源）**：`store-manifest.json` 必须声明——① 每张表（含每张 `#0`）写后的
**期望 `count`**；② 构造负载的**期望 `rowWrites` 次数**与**期望 `rowDeletes` 次数**。
判据 5/6 与 manifest 逐项比对，缺项即判据不成立（不得用 `>0` 顶替）。

**反空真值门＝判据 4 + 5 + 6 三条并行**，缺一不成立：

1. **内核接收**（`nativeDecodes > 0`）——`rowWrites` 只证适配器写了，`LS-6` 注释明写它
   「**NOT** the kernel-acceptance counter」；不新增 db 侧访问器（`LS-8` 已裁不取 package-private），
   故用 `#0` 索引读的 decode 分流作内核侧活体信号。
2. **计数对齐**（判据 5）——校验"动作次数对不对"，不是"有没有动作"。
3. **行数落地**（判据 6）——校验"接住了多少"，不是"有没有动作"；这是堵空真值的主判据。

> `M1` 已踩过 `servedRows=0` 使 `fallbackWarnings=0` 成为空真值（§4.1.1）：两腿都跑过、内核没接住、
> 计数全 0 也相等。故**仅 `>0` 不构成门**。

**`undo/redo strict` 未纳入本片 `M2` 出口判据**（照 `LS-6` 先例：`l2-slice-function-design.md:456`
「undo/redo strict 未纳入」），留 `M3` 或另单；§4.1 `M2` 行的任务措辞不改，但不得据此判 `M2` PASS/FAIL。

#### 4.4.2 接线点（开关、计数、暴露）

- **开关与计数落点**：`ghidra.program.database.references.ReferenceNativeRowSwitch`，package-private final
  class，镜像 `FunctionNativeRowSwitch`（`LS-6`）与 `RelocationNativeRowSwitch`（`LS-8`）形态：
  `ENABLED_PROP` + `forSchema(Schema)` + 六格 `AtomicLong` + `rowDeletes` + `countersText()`。
- **暴露**：`ReferenceDBManager.nativeRowWiringCounts()`（public static，镜像 `FunctionManagerDB.java:370-371`、
  `RelocationManager.java:68-69`），**不进** `ReferenceManager` 接口、**无产品调用点**，只给 headless 取证脚本读。
- **读侧接点**：`BigRefListV0.getRef(Address,int)` 的 `table.findRecords(...)`（`BigRefListV0.java:309-318`）
  计 `rowReads`，并按 `NativeIndexFieldIterator.isEnabled()`（`NativeIndexFieldIterator.java:78`）分到
  `nativeDecodes` / `javaDecodes`（与 `RelocationDBAdapterV6.java:123` 同法）；`BigRefListV0.getRefs()`
  （`:321-323`）的全表扫描只计 `rowReads`，**不得**猜进 decode 桶（`FunctionNativeRowSwitch` 注释同款约束）。
- **写/删接点**：§4.4.3 的 W1–W9；`ReferenceDBManager.delete`/`removeReference`（`:1783`/`:1135`）只在
  其落到 W2/W4/W6/W7 时被计数，不另设编排层计数器。
- **不得**新增跨模块访问器去读 `db.NativeTableStorage` 的私有计数（`LS-6`/`LS-8` 同裁定）。
- **`#0` 归属**：本域不新增"按域维护写"计数器；`maintenanceWrites` / `fallbackWarnings` 按 DA230 全局口径只读。

#### 4.4.3 写路径盘点（`M2` 必补：§3 只有读路径）

| # | 写面 | 方法（本基线行号） | 落盘动作 | 计数 |
|---:|---|---|---|---|
| W1 | 小列表（FROM）写 | `FromAdapterV0.createRecord`（`:74-82`）/ `putRecord`（`:90-92`） | `table.putRecord` | `rowWrites` / `writeRefused` |
| W2 | 小列表（FROM）删 | `FromAdapterV0.removeRecord`（`:95-97`） | `table.deleteRecord(key)` | `rowDeletes` / `deleteRefused` |
| W3 | 小列表（TO）写 | `ToAdapterV1.createRecord`（`:91-100`）/ `putRecord`（`:107-109`） | `table.putRecord` | 同 W1 |
| W4 | 小列表（TO）删 | `ToAdapterV1.removeRecord`（`:112-114`） | `table.deleteRecord(key)` | 同 W2 |
| W5 | 大列表追加 | `BigRefListV0.appendRef`（`:193-216`）；键 `maxKey+1`、负则 0（`:203-205`） | `table.putRecord` + `Address` 列索引维护 | `rowWrites` |
| W6 | 大列表删单行 | `BigRefListV0.removeRef`（`:345-355`） | `table.deleteRecord(id)`；空表转 W7 | `rowDeletes` |
| W7 | 大列表清空 | `BigRefListV0.removeAll`（`:336-343`） | `table.deleteAll()` + `DBHandle.deleteTable` + 删主行 | `rowDeletes`（**只记行删**；毁表留 Java） |
| W8 | 小列表行体更新 | `RefListV0.updateRecord`（`:522`） | 重编码 blob 后 `putRecord` | `rowWrites` |
| W9 | 小列表清空 | `RefListV0.removeAll`（`:292`） | 删主行 | `rowDeletes` |

> W7 的 `deleteTable` 属"建/毁表留 Java"（§2.4 选 A）：native 腿只记行删、不记毁表。
> 拒绝按**存储调用次数**计（`deleteAll` 抛一次算一次、`deleteTable` 抛一次算一次），
> 不按逻辑删除数合并，避免同一次清空重复计数。

#### 4.4.4 两腿构造与落盘（写死，不得用 `saveAs`）

- **腿形态**：**每腿独立工程副本 + 可写趟末落盘**。禁止 `DBHandle.saveAs` 作为腿落盘手段
  （`LS-6` 已证 `-process` 级读腿打不开独立 `.gbf`：`l2-slice-function-design.md:436`、DA230 §六）。
  `saveAs` API 本身存在（`DBHandle.java:999`），但**腿形态不由它决定**。
- **同进程顺序**（一条腿内）：

  | 阶段 | 开关状态 | 动作 | 产物 |
  |---|---|---|---|
  | A | 关（Java 路径） | 建动态表（1699/1700/1701 边界、from 侧一、to 侧一）、写初始主行 | 工程副本 |
  | B | 开（native 行写） | 行写 / 行删 / 索引维护写 | **可写趟末落盘** |
  | C | 两态都跑 | 读回 + digest + `dbdump --verify` | 证据 |

  **固定原因**：行 codec 与表存储形态在 `NativeTableStorage` **构造期**定型
  （`NativeTableStorage.java:501` 的 `forSchema` 在构造函数内），同一存储对象存活期内翻开关不可靠；
  建表与行写必须落在两个开关状态一致的阶段。阶段 A 的建表**不得**为了省事直接用 native 行写顶替。
- **落盘点**：每腿在阶段 B 结束（可写趟末）落一次盘，阶段 C 只读；不得边写边读同库判 digest。
- **两腿之间不共享库**：两腿各自 `.gbf` 字节可以不同（`LS-8` `M2` 实测两腿 FNV/sha 不同，
  `l2-slice-relocation-design.md:289`）；跨腿只比 digest 与计数，不比库文件。契约:855 的"同一 `.gbf`"
  指**同一条腿的落盘库被两引擎共读**，不是两腿共享一个库。

#### 4.4.5 拒绝字段与捕获通道

- **字段**：`writeRefused`、`deleteRefused`（名字照 `LS-6`：`l2-slice-function-design.md:413`/`:446`），
  与六格同处一个类（§4.4.2）。
- **只捕存储层声明的拒绝通道**：即适配器方法声明抛出的 `java.io.IOException`
  （`FromAdapterV0`/`ToAdapterV1` 的 `createRecord`/`putRecord`/`removeRecord`，以及
  `BigRefListV0` 内部 `table.putRecord`/`deleteRecord` 的 `throws IOException`）。
- **处理**：计数后**原样重抛**（`LS-6` `putRecordCounted` 形态，`FunctionAdapterV3.java:115-127`；
  删侧 `:90-103`），**不得吞掉**、不得转成 return 值。
- **不计的**：运行期异常（`NullPointerException`、`IllegalStateException`、`IllegalArgumentException`、
  `ClassCastException` 等）与产品语义错误一律**上抛、不入计数**；`UnsupportedOperationException`
  只在显式声明为拒绝通道的位置计入（本片当前无此位置，后续新增须在本节补行）。
- **`deleteRefused` 必须单列**：本域有 7 处 delete/remove 调用面（W2/W4/W6/W7/W9 与
  `ReferenceDBManager.delete`/`removeReference`，`:1783`/`:1135`），**不得照搬** `LS-8` 的
  "本域无 delete 调用面、`deleteRefused=0` 恒真"（`l2-slice-relocation-design.md:318`）。
- **拒绝明细**：拒绝点额外输出一行 `REFUSE reason=<...>`，**同时进 `invariants.txt` 与 stage 日志**
  （两处都写，owner 裁定 2026-12-22）；不并入 `wiring-counts.txt` 的六格。
- **`reason` 取值集合（2026-12-22 定名，owner 裁定）**：`storage-io`（存储层 `IOException`，写/删同用）/
  `null-sentinel-no-dyntable`（`Ref Data = NULL` 无对应动态表，§4.4.6）。**新增取值必须先同步这一行**，
  产品侧常量只从该集合取值，不得散落裸字符串。

#### 4.4.6 `Ref Data` 的 NULL 写侧语义

- **透传**：native 行写接到 `Ref Data = NULL` 时**必须原样透传**（写 NULL；不写空 blob、不写 0 长度）；
  内核不得把 NULL 归一成空列表（§0 事实 2、契约不变量 3）。
- **配对检查**：主行 `Ref Data = NULL` 时**必须存在对应动态表**（表名 = 该主行地址键的十六进制，§4.4.7）；
  不存在则**显式拒绝并记账**：记 `writeRefused` + 输出 `REFUSE reason=null-sentinel-no-dyntable`
  （取值集合见 §4.4.5），并抛 `IOException`（适配器已声明），不得静默写。
- **非 NULL 侧**：`Ref Data` 非空时不得有同名动态表（§4.2 判据 4）；该项是读侧形态判据，写侧不做该检查。
- **窗口**：建表（阶段 A）先于写 NULL 主行（阶段 B），顺序见 §4.4.4；不得出现"主行先 NULL、动态表后建"
  的中间态（该中间态读回会抛 `IOException`，`BigRefListV0.java:112-114`）。

#### 4.4.7 动态表名与 `#0` 兄弟的识别规则

- **两个前缀常量**：`BigRefList_`、`FromBigRefList_`，**精确前缀**匹配；禁止
  `contains("BigRefList")` 之类宽松匹配（§6 已建议，本节升为判据）。
- **`#0` 兄弟**：名字 = 主表名 + `#0`（由 `createTable(name, BIG_REFS_SCHEMA, new int[] { ADDRESS_COL })`
  生成，`BigRefListV0.java:100-101`）。识别必须"主表已按前缀 + 6 列命中"且"名字精确等于主表名 + `#0`"；
  **不得**让 `#0` 兄弟自己再走一遍前缀分类（否则会把 `BigRefList_x#0` 当主表）。
- **负值键形态**：表名后缀是 `Long.toHexString(key)` 的**位模式**，负值为 16 字符、以 `f` 开头
  （`-2` → `fffffffffffffffe`）。比较一律**字符串精确**；禁止按长度、前导零、数值正负推断，
  禁止把 `parseUnsignedLong` 的结果再拿去参与 `>= 0` 判据。
- **枚举**：表集合必须由 `dbdump --list` 派生（继承 §4.2 第 2 条），`M2` 不得写死张数。

#### 4.4.8 负键守卫条款（硬性）

- **覆盖**：`FromBigRefList_fffffffffffffffe` 进 **`M1.1` 补证**（不重开 `M1`：DA231 关账不动，补证单独一单）
  与 `M2` 写覆盖。
- **禁止的写法**：任何键判据不得用 `key >= 0` 表示"有效"；不得用 `-1` 作"无效"哨兵
  （`ffffffffffffffff` 是合法地址键）；不得把 `Long.parseUnsignedLong` 的返回值当非负数用。
- **已登记缺陷**：`M1` 探针 `ReferencesInvariantProbe.java` 的 `partnerKey = -1` 初值（`:197`/`:202`）
  与 `partnerKey >= 0` 守卫（`:224`）是**工具缺陷**，导致该表被判 `orphan=1`（§4.1.1 第三处偏差）。
  owner 已授权按工具缺陷**单列 PR** 修复；**本补口径单与后续 `M2` 补口径单均不得动该代码**。
- **在该 PR 合入前**：负键表的形态计数结论一律记 `BLOCKED:probe-guard`，不得引用、不得计入 `M2` 判据；
  DA231 的 `M1` 关账结论对负键表记"未覆盖"，由 `M1.1` 补证补齐，**不推翻** `M1` 其余结论、也不重开 `M1`。
- **行键事实**：负键表的**行键**仍走 `maxKey+1`、负则 0（`BigRefListV0.java:203-205`，§1.2 K2），
  故其行键从 0 起；接线不得假设行键 > 0 或严格等于 `maxKey+1`。

#### 4.4.9 骨架单与接线单的顺序（写死）

1. **骨架单（先）**：`ReferenceNativeRowSwitch` 开关（默认 `false`）+ 六格 + `rowDeletes` 计数 +
   **零产品调用点** + 单测（正/反例、默认关、不依赖 DLL），形态照 `LS-6` `M0`（`FunctionNativeRowSwitch`）。
   落在 `ghidra.program.database.references`，不碰 `db` 模块、不扩 ABI。
2. **接线单（后）**：只在 §4.4.3 的 W1–W9 与 §4.4.2 的读面加调用点；不改计数接口、不改开关语义、不翻默认。
3. 两单**不得合并**，也不得在骨架单里顺手接线（`LS-6` `M0` 形态）。翻默认另立单（DA215）。

### 4.5 `M3` 出口判据（2026-12-23 补判据单，docs-only）

> 本片 §4.2 是 `M1` 出口判据，`M3` 按 `LS-6` 先例单独落字（`l2-slice-function-design.md:458-485`）。以下
> 五条覆盖 `LS-6` `M3` 五条（行等价 / 零行缺表兜底 / 跨引擎互读 / 无 JVM 读 / 非退化）并适配本片；
> 「全库掩码」在 `LS-6` 是加项，本片按 owner 要求升为第 4 条。两语料（npp / `node.exe`）、两腿
> （`legA-<tag>`＝Java 写、`legB-<tag>`＝内核写）全部满足才算 `M3` 关账。本节只写判据与取证口径，
> **不写产品代码、不改 ABI、不改 `.gbf` 布局、不改任何开关默认**。

**腿形态（写死）**：两腿都保持 C7 三全局开关 `ghidra.db.nativeBufferMgr.enabled` /
`ghidra.db.nativeManaged.enabled` / `ghidra.db.nativeTable.enabled` = `true`（关掉会在构造期抛
`T1: compatibility mode removed`，`DA226` §一.2）；腿间唯一差异是行级两开关
`ghidra.db.nativeReferenceRowCodec.enabled` + `ghidra.db.nativeL2IndexRow.enabled`（`legA` 关、`legB` 开）。
构造负载沿用 `M2` 已关账的 `docs/programdb/tools/ls7-m2/ReferencesWritePayload.java`
（stage A 建表、stage B 行写/行删、趟末由 headless 落盘）；`M3` 不另建负载、脚本内不 `save()`、不用 `saveAs`。

| # | 判据（覆盖 `LS-6` `M3` 的哪条） | 判定式 | 工具落点 |
|---:|---|---|---|
| 1 | 行等价 + 跨引擎重开（`LS-6` #1 + #3） | 两腿主表与每张 `#0` 的 `count`/`keyfnv`/`bodyfnv` 逐字节同；同一落盘库关行级两开关重开后 digest 逐条 `MATCH`，库 sha256 不变 | `main-digest-diff-<tag>.txt`、`index-digest-diff-<tag>.txt`、`cross-engine-leg{A,B}-<tag>.txt`、`read-trace-diff-<tag>.txt` |
| 2 | 零行/缺表兜底 + 表数对账（`LS-6` #2 + #4 表数层） | 两腿表数相等；Java oracle 每表在 `dbdump --list` 存在且 `rows=` 等于 oracle `count=`；每张动态主表及其 `#0` 同时出现且行数相等；缺表记 `ABSENT` 不折 0 | `table-count-<tag>.txt`、`table-count-summary-<tag>.txt` |
| 3 | 无 JVM 读（`LS-6` #4） | 同一落盘库每腿 main / index 各一次 `dbdump --verify`，两次都 `exit 0`；四层 digest 不用整文件 sha | 每腿 `verify.txt`、`main-oracle.txt`、`rawkey-oracle.txt` |
| 4 | 全库掩码比对（`LS-6` 加项，本片升为条目） | 两腿库逐表逐行按 DA186 Q4=a 的 7 组既有掩码比对，必须 `MASKED-IDENTICAL`；掩码不复制、不放宽 | `full-db-mask-<tag>.txt` |
| 5 | 非退化（`LS-6` #5） | native 口径 `:DB:test` `643/0/0/30`、`:SoftwareModeling:test` 以动工前同 run 复跑为准；失败集 `new=0 gone=0` | `run-ls7-m3-nondegradation.sh`、`nondegradation-report.md` |

1. **行等价 + 跨引擎重开**：`legA`/`legB` 各在**自己的落盘库**上出主表（`FROM REFS` / `TO REFS` /
   每张 `BigRefList_<hex>` / `FromBigRefList_<hex>`）与每张 `<动态表>#0` 的 `count`/`keyfnv`/`bodyfnv`，
   两腿 digest 行集合逐字节相同（表集合由 `dbdump --list` 派生，不写死张数）。然后对**同一条腿的同一
   落盘库**关闭行级两开关（全局三开关保持 `true`）只读重开，主表与 `#0` 的 digest 与关闭前逐条 `MATCH`，
   重开前后库 sha256 不变。两腿各做一次：`legB` 是「内核写 → Java 读回」的正例，`legA` 是重复读的自洽对照。
   读入口 trace 同判：首行 `LEG` 与派生 `TRACE-FNV` 行**排除**，FNV 由脚本逐行重算覆盖，其余数据行逐字节相同。

2. **零行/缺表兜底 + 表数对账**：表集合一律由 `dbdump --list` 实枚举（`BigRefList_` / `FromBigRefList_`
   两个精确前缀，`#0` 兄弟不再走前缀分类）；两腿表数相等。Java oracle 里的每张表必须在 `--list` 中，
   且 `--list rows=` 等于 oracle `count=`；每张动态主表及其 `#0` 必须同时登记、`rows(#0) == rows(主表)`。
   负载删到空或本就不存在的表记 `ABSENT`，**不折算成 `count=0`**。`dbdump --verify` 的 oracle 解析器拒
   `count=0` 与 `missing=1`（`native_reader.rs:840-844`、`:932-939`），故「表数」层只能由 `--list` 承担。

3. **无 JVM 读**：每腿在**同一落盘库**上对 main / index 各跑一次 `dbdump --verify`，两次都 `exit 0`
   （判定在 Rust 退出码，脚本不按文本判 PASS/FAIL）。判据是四层 digest——**表数**（判据 2 的 `--list`
   对账）/ **行数**（oracle `count=`）/ **逐键**（`keyfnv`）/ **逐体**（`bodyfnv`）——**不用整文件 sha
   或固定 `bytes`**（`.gbf` 无字节级确定性，DA218）。主表用 `TableDigest.java`，索引兄弟用
   `TableRawDigest.java storedkeys`；缺表/空表不进 oracle，在 `verify.txt` 记 `ABSENT`/`EMPTY`。

4. **全库掩码比对**：两腿落盘库按 DA186 Q4=a 的 7 组既有掩码（`Comment History` / `Label History` /
   `Data Type Archive IDs` / `Composite Data Types` / `Enumeration Data Types` / `Property Table` /
   `Metadata`）逐表逐行比对，结果必须 `MASKED-IDENTICAL`。工具直接引用
   `docs/programdb/tools/ls8-m3/full_db_mask_compare.py`（**不复制、不放宽掩码**）；这条是本片条目，
   不能替代判据 3 的四层 digest。

5. **非退化**：native 口径 `:DB:test` **643/0/0/30**、`:SoftwareModeling:test` 以 `M3` 动工前同 run
   复跑为准（最近实测 **1210/0/0/4**；锚点 **1205/0/0/3** 加一条允许 skip——`dbdump` 未暴露造成的
   环境 skip，暴露后该例 PASS ⇒ 等价 `0/0/3`）；失败集 `new=0 gone=0`，新测试只增加 `takes`。
   工具 `docs/programdb/tools/ls7-m3/run-ls7-m3-nondegradation.sh` 按本条落：支持 `RECORD=1` 先落基线、
   `BASELINE_JSON` 门禁；不传基线时用锚点 + 内置 skip 名单（名单逐字取自真实 run 的 JUnit XML，
   **不手编**）。Gradle 退出码只作记录，判定只看 JUnit XML。

**附加不变量（非出口判据，但 `M3` 必查）**：

- `fallbackWarnings=0`（全局量，只读、不按域归因、不以本域名义写 0）；
- `Ref Data` 为 NULL 的主行必须落在「有对应动态表」一侧：`FORM` 的 `null == paired` 且 `orphanNull=0`，
  该形态计数两腿逐字节相同；动态表的 `DYN … pairedNullRows=1 orphan=0` 同判；
- 负键表 `FromBigRefList_fffffffffffffffe` 必须在掩码比对范围内且不被漏枚举；表名按位模式**字符串精确**
  比较，行键判据不得出现 `key >= 0` 假设、不得用 `-1` 作无效哨兵（§4.4.8）。

**落盘与判定**：目录按 §4.3（`<YYYYMMDD>-m3/` 下 `legA-<tag>/`、`legB-<tag>/`）；每腿交
`verify.txt`（provenance 头）/`read-trace.txt`/`rawkey-oracle.txt`/`invariants.txt`/`report.md`/
`store-manifest.json`/`source-hashes.json`/`*.log.cmd`，根交判据 1–4 的差分/对账文件与 `report-<tag>.md`。
每条判据各用一个**独立布尔**，不共用一个变量喂多条检查行；任一不中即 `FAIL`（不降级成 warning）。
`legA`/`legB` 的 `.gbf` 字节可以不同，跨腿只比 digest/形态计数/掩码逻辑行，不比库文件（§4.4.4 末条）。

### 4.5.1 `M3` 结果（2026-12-23，DA236，已关账）

`M3` 入库 PR #84（`e19a0538`，4 文件 +1471/−3：§4.5 判据 +72/−3、`tools/ls7-m3/` pair 978 行 / nondeg 306 行 / README 115 行）。run `51204098689` 两语料 `RESULT: PASS`，四份腿报告也全 PASS。

| 项 | npp | node |
|---|---|---|
| 干净同源 | `.so` `a0e35f15…0ba8` / `DB.jar` `16b57b72…7a23` / `SM.jar` `9977a2c7…daca`；`ghidra.native.kernel.sha256` 三处一致，`verdict: MATCH` | 同 |
| main / index / invariants / read-trace | 全 MATCH；invariants 12 行；trace 66,343 行，`TRACE-FNV data-only` `7cff9e5dcd4865fe` | 全 MATCH；invariants 24 行；trace 662,646 行，`1ab84bd6e0295dc3` |
| 跨引擎重开（判据 1d） | legA `00caa2a9…5351` / legB `eb521709…fd49`，`db-sha` 前后相同，digest MATCH | legA `71263248…9c28` / legB `74d55a6e…61e3`，同 |
| table-count（判据 2） | 104/104；动态表 3 主 + 3 索引；`FromBigRefList_…fffe` PRESENT 1701 | 116/116；9 主 + 9 索引；PRESENT 9329 |
| 全库掩码（判据 4） | `MASKED-IDENTICAL tables=104 compared=75`，`diffRows=maskedRows=unmaskedRows=lenDiff=0` | `tables=116 compared=87`，全 0 |
| verify（判据 3） | 8 次 `exit 0`、`RESULT: PASS`，四层 digest，未用整文件 sha | — |
| 非退化（判据 5） | DB `643/0/0/30`、SM `1225/0/0/4`，两套 `new=0 gone=0` | — |
| 附加 | `fallbackWarnings=0`、`orphanNull=leaked=k1Unmapped=0`、NULL `FROM 1/1`/`TO 2/2`、负键表 `both-legs`/`in-mask-scope: yes`/`diffRows=0` | `FROM 1/1`/`TO 8/8`，其余同 |

- `SM` 例数 `1225` 相对锚点 `1210` 的 **`+15`** 正是 PR #78 新增的 `ReferenceNativeRowWiringTest` **15 个 `@Test`**，不是漂移。
- `B6`/`B7` 仍内核路径：`nativeDecodes=1701`、`javaDecodes=0`、`TOTAL rowWrites=1718 rowDeletes=5113`。
- 门禁：`cargo` 683、`unexempted=858`、`baseline=555`、`declarations/exports=321/321`。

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
4. `FromBigRefList_*` 是否存在——**已取证（DA231）**：`node.exe` 1 张 `FromBigRefList_fffffffffffffffe`、
   npp absent（§4.1.1）；该表的 `M1` 读覆盖因探针守卫缺陷尚未成立，由 **`M1.1` 补证**补齐
   （工具 PR 合入后单独一单，不重开 `M1`，§4.4.8）。
5. `Ref Data` NULL 哨兵与动态表的形态计数——未跑。
6. 写路径（小列表 blob 追加、大列表转换、清空删表）等价——`M2` 才做。
7. 构造负载形态——**已定（§4.4.1/§4.4.4）**：1699/1700/1701 边界、from 侧一个、to 侧一个、
   删除到空（建了再删到空）、负键表一张。
8. 升级库（`Stack References`、`Memory References`、`_SharedTable` 旧库）在本片开关下的可读性——本片出片，未测。
9. 事件 9 类在 native 行写下是否逐条同序——`M2` 才做（本片不改事件）。
10. 第二语料（`node.exe`）的 References 域表清单与行数——DA226 的 19 表对拍按 `LS-8`/`A12` 口径，不构成本片表清单复核，未测。
11. 开关骨架与单测——**已授权先落骨架单、后接线单（§4.4.9）**；本单仍是 docs-only，未落代码。
12. 负键表行键从 0 起（`BigRefListV0.java:203-205`）在 `M2` 写腿的实际表现——未验证（§4.4.8）。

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
- **顺序（owner 裁定 2026-12-22，写死）**：骨架单先、接线单后。骨架单＝开关（默认 `false`）+ 六格计数
  + `rowDeletes` + **零产品调用点** + 单测；接线单另开，只加调用点、不改计数接口、不翻默认；两单不得合并（§4.4.9）。
- **落点**：`ghidra.program.database.references.ReferenceNativeRowSwitch`（package-private final class，
  镜像 `FunctionNativeRowSwitch` / `RelocationNativeRowSwitch`），`countersText()` 经
  `ReferenceDBManager.nativeRowWiringCounts()`（public static，镜像 `FunctionManagerDB.java:370-371`、
  `RelocationManager.java:68-69`）暴露给探针（§4.4.2）。
- **`#0` 归属**：`maintenanceWrites` / `fallbackWarnings` 沿用 DA230 全局口径（只读、不按域归因、不写 0）；
  `#0` 的索引行读走 `nativeDecodes` / `javaDecodes` 分流；本域不新增"按域维护写"计数器（§4.4.2）。

## 7 交付形态、基线钉死与复检清单

### 7.1 本单交付形态

- **docs-only 补丁**，基线 `84238e0d91c0c2fb18daa6d9954ec73a36c24a8d`（`master`）；`git apply --check` 通过。
  **不建分支、不推送、不改产品代码、不动工作树**。
- 目标文件与性质：新增本文件与盘点 `evidence/ls7-m0/20261220-inventory/report.md`；
  修改 `rust-core-boundary-contract.md`（追加 §10.8 草案）、`STAGE-INDEX.md`（`LS-7` 两处状态回填）、
  `decision-log-da153-slices.md`（`DA-待定-ls7` 条目）、`decision-log.md`（未发号条目索引）。
- **本节不内嵌任何文件哈希**：哈希由交付目录的 `SHA256SUMS` 给出，避免写入后自我失效。
- **DA 号**：本补口径单**不发号**，文档内只标「待发号」；`STAGE-INDEX.md` 与 `decision-log*-.md` 的回填
  **与开关骨架单一并做**（owner 裁定 2026-12-22，避免 docs 单与骨架单各发一号）。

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
