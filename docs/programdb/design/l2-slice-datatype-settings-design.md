# `LS-5d` 片设计：DataType Settings 四表（`program.database.data`，自 `LS-5` 单列）

> 依据：DA148（`LS-5` 登记）、DA157（`LS-5a` 脊梁立项）、DA167/DA169（`LS-5b` 叶类型）、
> DA170/DA213（`LS-5c` 签名簇，§10.5 明写 Settings 四表不在其义务内）、DA221（Settings 四表单列 `LS-5d`，2026-12-20）、
> DA85（L2 单片入口只看「可开关回退 + 不改 `.gbf`」）、DA158（`nativeL2IndexRow` 已翻默认 `true`）、
> DA214/DA215（native 基线口径、本轮不翻任何默认）、DA216–DA218（`LS-8` `M0`/语料 pin 形态）、
> DA220（native 基线钉正 `641/0/0/30` / `1196/0/0/3`）、DA222（npp 语料 pin 复核）、
> DA226（第二语料改指 `node.exe`、shell32 线 STOP）、`DA-待发号`（本片立项 + `M1` 判据转正 + 契约 §10.9 定稿，2026-12-23）。
> 模板口径：`docs/programdb/design/l2-slice-references-design.md`（`LS-7` `M0`）§1/§2/§4/§5/§6；
> `docs/programdb/design/l2-slice-function-design.md`（`LS-6` `M0`）§1/§2/§6。
>
> **状态：`M0` 准入补齐（docs-only，2026-12-21，基线 `a5998154edffdf3e1d6e6dd5b857da6ac0c8acd1`）
> ＋准入补口径（docs-only，2026-12-23，基线 `2dca27087c9ec5c10509ed37a06e5459465e8609`）。
> `LS-5d` **已立项**（`DA-待发号`，2026-12-23；发号权归后续台账单），`M1` **已闭**（2026-12-24，基线 trace，见 §4.1），`M2a` **已闭**（2026-12-24，读入口接线，见 §4.4），`M2b` **已闭**（2026-12-24，写路径取证，见 §4.5），`M2` **本体未关账**（出口判据已补 §4.2.2，`M2c` 续）。**
> 六条进入判据中 ②③ 满足、⑥ 已落字（`M0`）、④ **已闭**（三类清单已落盘、契约 §10.9 于 2026-12-23 定稿）、
> ① **已闭**（2026-12-24：四表两语料逐表 `keyfnv`/`bodyfnv` 差分对 + 两张 `#0` 在 LS-4 `M1` 之后复跑，
> 见 §4.2.1）；⑤ 已闭（前述 `node.exe` 覆盖）；四表在两语料 `-noanalysis` 口径**全为 0 行**，行等价仍只能由构造负载背；
> 第二语料改指 `node.exe`（DA226 pin），其对四表的覆盖**已于 2026-12-24 实测通过**（`DA-待发号`：`Default Settings` 2 / `Default Settings Names` 1 / `Instance Settings` 122,626 / `Instance Settings Names` 1 / `Data` 707,041，两张 `#0` PRESENT 且行数与主表一致）。详见 §2.1、§2.5。
> 补口径单把 §4.2 由草案转正式判据（逐条给判定式与分母口径）、§3.6 按本片读路径现盘读入口（4 个、缺口 1）、
> 落盘形态改为「每腿独立工程副本 + headless 趟末落盘」（不用 `DBHandle.saveAs`）、契约 §10.9 定稿；
> **⑤ 已闭（2026-12-24，`DA-待发号`）；① 已闭（2026-12-24，见 §4.2.1）；`M1` 已闭（基线 trace）；`M2a` 已闭（读入口接线）；`M2b` 已闭（写路径取证）；`M2` 本体未关账（出口判据已补 §4.2.2，`M2c` 续）**。
> 本单**不改产品代码、不建分支、不推送、不改 ABI、不改 `.gbf` 布局、不改任何开关默认**；
> 开关只给建议（§6），不落骨架。
>
> **本片性质（先读）**：这与 a/b/c 三片不同——四表**没有一行真实语料行**可用来判行等价
> （`-noanalysis` 两语料 0 行），而**全分析**口径下它们却非空（npp **单次读数、非基线** `2 / 1 / 4193 / 1`，§2.2）。
> 所以本片是「**结构片 + 兜底片**」：结构上四表早已在既有缝里（长键 + 一张索引兄弟），
> 取证上必须同时给出「空形状等价」与「构造负载行等价」两套口径，缺一不得宣称通过。
>
> **与 DA215 的关系**：DA215 裁「本轮不翻默认」。本片只回答「**能不能开工**」，
> 不翻任何默认（含本片建议开关与全局三开关），不改事件产生位置；翻默认仍另立单（§5.3 第 9 条）。

## 0 一句话

`LS-5` 的 Settings 一 adapter 管四张表——**两张主表**（`Default Settings` / `Instance Settings`，schema 完全同形）
+ **两张名表**（`Default Settings Names` / `Instance Settings Names`，schema 同形）；主表各带一张 `0x33` 索引兄弟
（`#0`，索引列 `AssociationID`），**名表没有索引兄弟**。四表行编解码当前走 `DBRecordCodec` 通用长键路径，
没有专属内核 codec；本片要证的是「给定键/给定 association 的字节原值往返」，不是 settings 语义。

## 1 范围（三类清单）

### 1.1 表簇（2026-12-21 只读核对 + 既有证据）

行数取两处口径，**不得混用**：
（a）`-noanalysis` 基线 `evidence/l2-mem/20261209-n8/{npp-n9,shell32-n1}/tables.txt`（2026-12-09 快照）；
（b）全分析 `evidence/l1-tables/20261208-0148-table-report-analysis/headless.log`（62 表 / 57 张 `engine=native`）。

| 表 | `ver` | 键型 | 列编码（`fields=`） | 行数 npp / shell32（`-noanalysis`） | 行数 npp（全分析） | `reader` | 出处 |
|---|---:|---|---|---:|---:|---|---|
| `Default Settings` | 1 | `0x03` `LongField`（键名 `SettingsID`） | `3,1,3,4`（Long, Short, Long, String） | **0 / 0**（`root=-1`） | **2** | `ok` | `npp-n9/tables.txt:59`、`shell32-n1/tables.txt:60`；`headless.log:278` |
| `Default Settings Names` | 1 | `0x03` `LongField`（键名 `NameIndex`） | `4`（String） | **0 / 0**（`root=-1`） | **1** | `ok` | 同上 `:61` / `:62`；`headless.log:279` |
| `Instance Settings` | 1 | `0x03` `LongField`（键名 `SettingsID`） | `3,1,3,4`（同 `Default Settings`） | **0 / 0**（`root=-1`） | **4193**（单次读数、非基线） | `ok` | 同上 `:73` / `:74`；`headless.log:290` |
| `Instance Settings Names` | 1 | `0x03` `LongField`（键名 `NameIndex`） | `4`（String） | **0 / 0**（`root=-1`） | **1** | `ok` | 同上 `:75` / `:76`；`headless.log:291` |
| `Default Settings#0` | 0 | `0x33` `IndexField(Long,Long)` | 无列（索引 backing table） | 索引行不读（`rows=-`） | 不在 `TableReport` 口径内 | `unsupported`（**该快照早于 LS-4 `M1`**） | 同上 `:60` / `:61` |
| `Instance Settings#0` | 0 | `0x33` `IndexField(Long,Long)` | 无列（索引 backing table） | 同上 | 同上 | 同上 | 同上 `:74` / `:75` |

- **Schema 原文**（`SettingsDBAdapterV1.java`）：主表 `new Schema(1, "SettingsID", {LongField, ShortField, LongField, StringField},
  {"AssociationID", "Settings Name Index", "Long Value", "String Value"})`（`:43-49`）；名表
  `new Schema(1, "NameIndex", {StringField}, {"Settings Name"})`（`:44`、`:51-53`）。
- **索引兄弟只在主表**：主表 `createTable(tableName, V1_SETTINGS_SCHEMA, new int[] { V1_SETTINGS_ASSOCIATION_ID_COL })`
  （`:66-69`，索引列 = `AssociationID`(0)）⇒ 生成 `<表名>#0`；名表 `createTable(nameTableName, V1_NAME_TABLE_SCHEMA)`
  **不带索引数组**（`:70-71`）⇒ **没有 `#0`**。语料侧同形：每张主表在 `dbdump --list` 里紧跟一条 `key=51`（`0x33`）条目，
  两张名表后面**没有** `key=51` 条目（`npp-n9/tables.txt:59-61`、`:73-75`）。
- **表名派生**：名表名 = `tableName + " Names"`（`:65`）；program DB 的 `tablePrefix` 为 `""`
  （`DataTypeManagerDB.java:245`、`:382`），故落盘名即 `Default Settings` / `Instance Settings`
  （常量 `DataTypeManagerDB.java:104`、`ProgramBasedDataTypeManagerDB.java:44`）。
- **物理条目数**：本片 6 条（4 主 + 2 索引兄弟）；两语料表总数 npp **100** / shell32 **108**
  （`evidence/l2-mem/20261209-n8/SUMMARY.md:38-39`）。
- **名字相同但作用域不同**：`Instance Settings` 只在 program 管理器附加创建，条件是 `addrMap != null`
  （`ProgramBasedDataTypeManagerDB.java:71-76`）——即「有地址图才有实例设置」。
- **archive（`.gdt`）侧不属本片**：`ArchiveDataTypeManagerDB` 以空前缀、非 program-based 构造
  （`:73`），只会有 `Default Settings` + `Default Settings Names` 两张，且本片无 `.gdt` 语料（§1.6 第 9 项）。
- **第二语料口径（2026-12-23）**：上表 `shell32` 列是 2026-12-09 快照的**历史读数**（shell32 线已按 DA226 STOP）；
  本片 `M1` 起第二语料为 **`node.exe`**，其上四表的 `ver`/`root`/`rows` **待实测**（§2.5 第 2 步），
  不得把本表 shell32 数字当 `node.exe` 的预期值，也不得由「program DB 应当有四表」外推。

### 1.2 键语义（同类清单①的硬前提）

| 表 | 行键来源 | 证据 | 后果 |
|---|---|---|---|
| 两张主表 | **`Table.getKey()`**：`maxKey+1`，空表返回 `0`（native 存储时走 `storage.allocKey()`） | `SettingsDBAdapterV1.java:99`；`db/Table.java:1049-1074` | 键由壳侧取，内核只保证原值往返；**不得**引第二分配器 |
| 两张名表 | **`Math.max(1, Table.getKey())`**，再 `(short)` 截断 | `SettingsDBAdapterV1.java:195`、`:202-203` | 首个名索引恒为 **1**（不是 0）；键空间 `1..32766` |
| 名索引上限 | `key == Short.MAX_VALUE` 即抛 `IOException("Too many settings names defined")` | `:196-199` | 32767 被拒 ⇒ 合法上限 **32766**；构造负载不必覆盖上限，但判据不得写成「无上限」 |
| 名表行生命周期 | **只增不删**：`removeSettingsRecord` 只删主表行，名表无删除路径 | `:122-124`、`:127-140` | 删主行后名表行留存；名索引**不复用**（不是 `Table` 的「删除不回收」那么简单，是被设计成永删） |
| 主表 `AssociationID` | **三源混合**：① `datatype_id`（数据类型设置）；② **组件行键**（组件设置，同一张 `Default Settings`）；③ **`AddressMap` 地址长键**（实例设置） | ① `DataTypeSettingsDB.java:196-209`；② `DataTypeComponentDB.java:529/538/547/554`；③ `ProgramBasedDataTypeManagerDB.java:329-331`、`:292` | 内核**不得解释**该列（不解高位种类、不解地址编码），也不得加唯一性/存在性校验 |
| 名表 `Settings Name` | setting storage key 字符串原值（`SettingsDefinition.getStorageKey()`） | `DataTypeManagerDB.java:562`、`:646`、`:664` | 只存原值；字符串等价、大小写、去除空白（`StringUtils.isBlank/trim`，`SettingsDBAdapterV1.java:273`）留壳侧 |

> 记法：本片把「主表键 = `Table.getKey()`」记为 **K1**，把「名索引 = `max(1, getKey())` 且 `1..32766`、只增不删」记为 **K2**。
> K1/K2 都是领域事实，不是内核可推导的规则；要求内核「自己分配主键」或「压缩/复用名索引」的设计一律触发 §5.3 停车条件 2/3。

### 1.3 manager / adapter 清单（三类清单①）

| # | 组件 | 职责（本片相关部分） | 位置 |
|---:|---|---|---|
| A1 | `SettingsDBAdapter`（抽象） | `getAdapter` 版本分派（`CREATE` / `IMMUTABLE` / `UPDATE` / `UPGRADE`）、V0→V1 升级编排 | `SettingsDBAdapter.java:34`、`:59-88`、`:90-98`、`:100-155` |
| A2 | `SettingsDBAdapterV1` | 四表 schema、行 create/update/remove、名索引 intern、区间删 | `SettingsDBAdapterV1.java:33-319`（`:96-106`、`:187-211`、`:269-290`、`:309-317`） |
| A3 | `SettingsDBAdapterV0` | 旧库只读适配（名在行内 `String`、含已废弃 `Byte Value` 列），读时翻译成 V1 形状 | `SettingsDBAdapterV0.java:33-67`、`:42-49`、`:197-213` |
| A4 | `DataTypeManagerDB` | `Default Settings` 适配器持有 + `settingsCache(200)` + `getSetting`/`updateSettingsRecord`/`clearSetting`/`clearAllSettings`/`getSettingsNames` + 删除级联 | 字段 `:117`、`:145`；初始化 `:382`；API `:559-643`；级联 `:2635`；缓存失效 `:3498-3499` |
| A5 | `ProgramBasedDataTypeManagerDB` | `Instance Settings` 适配器（`addrMap != null` 才建）+ `instanceSettingsCache(200)` + 地址键换算 + `moveAddressRange` 改 association 键 | `:44`、`:46-47`、`:71-76`、`:175-227`、`:228-283`、`:285-345` |
| A6 | `DataTypeSettingsDB` / `DataTypeComponentDB`（内部 `Settings` 实现） | 调用方：数据类型 settings 用 `datatype_id`、组件 settings 用组件行键作 association | `DataTypeSettingsDB.java:196-209`、`:232-234`；`DataTypeComponentDB.java:529-585` |
| A7 | `SettingDB` | 单条设置的 Java 值包装（Long/String 二选一） | `SettingDB.java:41-60` |
| A8 | `SettingsCache<K>` | 以 `(association, name)` 为键的固定容量缓存（各 200） | `SettingsCache.java:23-31`、`:46-58` |

### 1.4 事件 / undo 面（三类清单②）

| # | 事件 | 触发点 | 备注 |
|---:|---|---|---|
| E1 | `ProgramEvent.DATA_TYPE_SETTING_CHANGED`（按地址） | `ProgramDataTypeManager.java:87-90` | 实例设置变更 |
| E1 | `ProgramEvent.DATA_TYPE_SETTING_CHANGED`（按类型） | `ProgramDataTypeManager.java:177-184` | 数据类型/组件设置变更 |

- 事件面只有**一类、两个发出点**（与 `LS-6` 的 11 类、`LS-7` 的 9 类不同），且两个点都在 Java 翻译层；
  本片沿用「行写下沉、事件留壳」，与 a/b/c、`LS-6`、`LS-7`、`LS-8` 的**同一已知偏差**，留待 T2 统一收口（不新增第三种做法）。
- **无独立 undo 单元**：四表的行写/删都落在调用方事务内；`moveAddressRange` 是唯一会「改 association 键」的编排
  （`ProgramBasedDataTypeManagerDB.java:244-267`，先把行搬进 scratchpad 表、改键、再写回），仍留 Java。
- `M2` 必须用 DA214 的 **strict 形态**（undo 与 redo 之间不读中间态）验证 `Table`/索引句柄跨 undo/redo 可用。

### 1.5 记录编码面（三类清单③）

| 表 | 列 | 编码要点 |
|---|---|---|
| 两张主表 | `AssociationID`(long) / `Settings Name Index`(**short**) / `Long Value`(long) / `String Value`(string) | 四列都是「原值」；`null` 字符串合法（`strValue` 为空/空白时被规范化为 `null`，`SettingsDBAdapterV1.java:273`）；`Long Value` 在字符串设置里写 `-1`（`DataTypeSettingsDB.java:206`、`DataTypeComponentDB.java:554`） |
| 两张名表 | `Settings Name`(string) | 行键即名索引；同一 name 全局只 interning 一次（`:187-211`） |
| 索引兄弟 `#0` | `IndexField(Long,Long)` = (association 列值, 主行键) | 读走 `NativeIndexFieldIterator`（`ghidra.db.nativeL2IndexRow`，**默认 `true`**，DA158），维护写走 `FieldIndexTable.tryNativeMaintain`；本片**不新增索引语义** |

`SettingDB` 的 Long/String 二选一、`SettingsDefinition` 注册表、建议值集合（`previouslyUsedSettingsValuesMap`，
`DataTypeManagerDB.java:148`、`:643-666`）都不进 `db.Record`，内核义务到此为止。

### 1.6 非目标（「不含」栏）

**本片不含（出片）**：

1. **settings 语义面**：`SettingsDefinition` 注册与 `getStorageKey` 规范化、`SettingDB` 值包装、建议值缓存、
   `checkSetting` 校验（`ProgramBasedDataTypeManagerDB.java:347-360` 一带）留壳侧。
2. **缓存面**：`settingsCache(200)` / `instanceSettingsCache(200)` / 名索引内存 map（`initNameMaps`，`:171-185`）
   与三处失效点（`:3498-3499`、`ProgramBasedDataTypeManagerDB.java:81-86`）留壳侧。
3. **删除级联编排**：`deleteDataTypeRecord → settingsAdapter.removeAllSettingsRecords(dataTypeID)`
   （`DataTypeManagerDB.java:2635`）、组件 settings 显式清理（`DataTypeComponentDB.java:580-583`）、
   `moveAddressRange` 改键（`:228-283`）**留 Java**；内核只提供行级 `deleteRecord` 原语。
4. **V0 旧库升级路径**：`SettingsDBAdapter.upgrade`（`SettingsDBAdapter.java:100-155`，tmp `DBHandle` +
   `deleteTable` + 重建）与 `_SharedTable` 类旧读法留 Java；本片只对 **V1** 形状落 codec。
5. **事件 1 类**（§1.4）：类型、顺序、参数与发出位置不变，仍由壳侧发。
6. **`.gbf` 布局、schema 版本、列序、列类型、`GN_ABI_VERSION`（现值 `0x0001_0006`）、任何开关默认值**。
7. **`DataTypeManager` 版本表**（key=4 `StringField`，`DBStringMap` 管理）：仍归 §10.3 不变量第 5 条，不在本片。
8. **`Properties` 表 / Program properties**：同为 settings 语义但键型 `0x04`、属 `program.database` 别域
   （语料 `npp-n9/tables.txt:77` 一条 `key=4` 条目），本片不碰。
9. **archive（`.gdt`）侧同名两表**：`ArchiveDataTypeManagerDB` 只建 `Default Settings` + `Default Settings Names`
   且无本片语料，出片。
10. **merge/diff/Transformer**：`DataTypeMerger` 等合并语义出片。

## 2 现状与入口条件

### 2.1 六条判据现状（`STAGE-INDEX.md` §3）

| # | 判据 | 现状 | 判定 | 依据 |
|---|---|---|---|---|
| ① | 存储侧先就位 + 差分/一致性证据 | **已闭（2026-12-24，`DA-待发号`）**：四表两语料 `reader=ok`；四表两语料逐表 `keyfnv`/`bodyfnv` 差分对已入（§4.2.1）；两张 `#0` 在 LS-4 `M1` **之后**复跑，`PRESENT`/`reader=ok`、无 `ABSENT`；四次 `dbdump --verify` exit 0 `RESULT: PASS`。全分析口径四表已 `engine=native`（`headless.log:278-279,290-291`） | **已闭** | §2.2、§3.3、§4.2.1 |
| ② | `L1′` 删除前提（可开关回退、不改 `.gbf`） | 可开关回退；全局三开关已具备；本片不改 `.gbf` | **满足** | DA85；`NativeTableStorage.java:516-519` |
| ③ | 门禁有结论（G6 回归护栏） | G6 沿用 DA65 PASS；锚点**以 `M1` 动工前复跑为准**（DA220 口径 DB `641/0/0/30`、SM `1196/0/0/3`） | **满足** | DA65、DA220 |
| ④ | 片内三类清单齐备 | ① 本文件 §1.3、② §1.4、③ §1.5 **已落盘**；契约 §10.9 **定稿（2026-12-23）** | **已闭** | 本文件；契约 §10.9 |
| ⑤ | 大语料判据可用（两语料、**同库两腿 + 跨进程归一化**、n≥8 容忍） | **已闭（2026-12-24，`DA-待发号`）**：`node.exe`（DA226 pin）覆盖通过——`Default Settings` 2 / `Default Settings Names` 1 / `Instance Settings` 122,626 / `Instance Settings Names` 1 / `Data` 707,041，两张 `#0` PRESENT 且行数与主表一致；同库两腿 digest 全 MATCH（主表 4 + 索引 2），两次 `dbdump --verify` exit 0 `RESULT: PASS`；npp 两次导入按 `AssociationID` 排序后 22,254 行逐元组相同（结构字段与另三表原始行亦相同）。**跨进程导入不逐字节可复现**，比较改按 `AssociationID` 排序的归一化元组（§2.2 末、§4.2） | **已闭** | §1.1、§2.2、§2.5、§4.2 |
| ⑥ | 回滚与停车条件写明 | 本文件 §5.3/§5.4 数值化 | **满足（本单落字）** | 本文件 |

⇒ **`M1` 已闭（2026-12-24，`DA-待发号`）**：①⑤ 均已闭，基线 trace 已落（§4.1 `M1` 行）；`M2a` 已闭（读入口接线，§4.4）；`M2b` 已闭（写路径取证，§4.5）；`M2` 本体未关账（`M2c` 续）。

### 2.2 既有证据（**不是** `LS-5d` 立目，口径也不同）

| 来源 | 语料/口径 | 内容 | 判定 |
|---|---|---|---|
| `evidence/l1-tables/20261208-0148-table-report-analysis/` | npp **全分析**、原生三开关（与 `design/l2-slice-references-design.md` §2.2 对同一证据的登记同口径）、`TableReport` | 62 表 / 57 张 `engine=native`；四表 `engine=native`，`rows=2 / 1 / 4193 / 1`（**单次读数、非基线**；`headless.log:278-279`、`:290-291`；`tables.json` 同值） | **存在性证据**：说明「缝已覆盖本域」；**不是** `-noanalysis` 口径、无 digest、非本片立目 |
| `evidence/l2-mem/20261209-n8/{npp-n9,shell32-n1}/tables.txt` | 两语料 `-noanalysis` | 四表 `ver=1`、`key=3`、`rows=0`、`root=-1`；两张主表各带一条 `key=51` 兄弟条目，两张名表**无** | **已验证（清单）**；无 digest |
| `evidence/l2-mem/20261209-n8/*/summary.txt` | 两语料 `-noanalysis` ON/OFF 对拍 | 只含 `ADDRESS MAP` / `File Bytes`（`tables=2`） | **不含 Settings** |

⇒ 结论：**「四表已在内核服务」有存在性证据，「行等价」没有任何本片证据**；这正是 ① 的缺口。
另一条必须写死的口径事实：**全分析单次读数（4193 行）`Instance Settings` 不能拿来当行等价判据**
（全分析不可判，DA27 §4、DA90；且该轮语料版本未 pin）。

### 2.3 与相邻片的边界

| 邻片 | 交界点 | 本片立场 |
|---|---|---|
| `LS-5a`（脊梁） | 同一个 `DataTypeManagerDB` 类：adapter 初始化（`:310-422`，Settings 在 `:382`）与删除级联（`:2635`）都在脊梁类里 | **不重开 a 的 M3 结论**；本片只碰四表行编解码；级联编排留 Java（§1.6 第 3 项） |
| `LS-5b`（叶类型） | 六张叶表 | 无交集；不共享表、不共享键 |
| `LS-5c`（签名簇） | §10.5 第 3 条停车条件明写「动 Settings 四表 ⇒ 停」，且 §10.5 范围声明 `Settings` 归属未定 | §10.9 承接该「归属未定」，c 的条款与结论不变 |
| `LS-3`（Symbols） | `Symbols` 的 `V6_SYMBOL_DATATYPE_COL` 是另一个 `datatype_id` 持有者 | 无交集：本片不读不写 Symbols，也不经 Symbols 解析 association |
| `LS-4`（索引/`FileBytes`） | ① `Instance Settings` 的 `AssociationID` = `AddressMap` 地址长键（K1 依赖，`ProgramBasedDataTypeManagerDB.java:329`）；② 索引兄弟 `#0` 的读能力（`0x33`）由 LS-4 `M1` 交付 | 键归地址图、索引读写沿用既有缝；`#0` 复跑取证归本片 `M1` |
| `LS-2`（Code） | `Data` 侧 `clearAllSettings`（`DataDB.java:714-716`）→ 实例设置按数据地址清 | 行归本片、调用编排归 `LS-2`/壳；不改 `Data` 表 |
| `LS-6`/`LS-7` | 无写路径依赖、无共享表 | 无排序依赖：本片不被 `LS-6`/`LS-7` 阻塞，也不阻塞它们 |
| `DataTypeManager` 版本表 | key=4 `StringField` | 出片（§1.6 第 7 项） |

### 2.4 台账口径（只登记，不改判）

- `STAGE-INDEX.md` §4 第 4 行的 19 张物理主表口径里，Settings 计 **4 张**（含两张 `* Names` 伴随表，
  `design/l2-slice-datatype-design.md:29-32`）。**本片按 4 主 + 2 索引兄弟 = 6 条物理条目**取证，
  不改 19 张的计数口径。
- 「4 张表」在台账里从未拆到「主表 2 + 名表 2、且名表无索引兄弟」这一层；本文件 §1.1 首次按代码与语料双向核实。
- 本片**不新增编号体系**（`STAGE-INDEX.md` §2 引用规则 3 无触发）。

### 2.5 `M1` 开工前还差哪几步（本单后现状）

| # | 差什么 | 归属 | 本单后状态 |
|---:|---|---|---|
| 1 | ① 闭：本片立目的四表两语料逐表 digest 对 + 两张 `#0` 在 LS-4 `M1` **之后**的 `dbdump` 复跑（或 owner 书面「预演许可」） | 本片 + owner | **已闭（2026-12-24，`DA-待发号`）**：run `51395194203` / artifact `ls5d-m0-digest-pair-evidence`，四腿 `report.md` 在 `docs/programdb/evidence/ls5d-m0/20261224-{npp,node}/{java,native}/`；两张 `#0` 复跑 PRESENT/`reader=ok`、无 `ABSENT`，四次 verify exit 0；读数见 §4.2.1 |
| 2 | 第二语料 `node.exe` 对四表的存在性与 `rows` 实测（§5.5 第 1 项） | `M1` 首步 | **已测（2026-12-24，`DA-待发号`）**：`Default Settings` 2 / `Default Settings Names` 1 / `Instance Settings` 122,626 / `Instance Settings Names` 1 / `Data` 707,041，两张 `#0` PRESENT 且行数与主表一致；同库两腿 digest 全 MATCH、两次 verify exit 0 |
| 3 | 开关骨架落代码（`ghidra.db.nativeSettingsRowCodec.enabled`，默认 `false`、零产品调用点、单测） | 实施单（另立） | **已落（PR #89 `6a8ef52b`）**：`SettingsNativeRowSwitch` 默认 `false`、零产品调用点、单测 `SettingsNativeRowSwitchTest` 10 例 |
| 4 | 非退化锚点按动工前复跑重钉（不得写死 `641/1196`） | `M1` 动工前 | **已重钉（run `51415871569` / PR #92 `7d4366ed`）**：DB `645/0/0/30`（54 类）、SM `1236/0/0/4`（140 类），`new=0 gone=0`，skipped 30/4 未变；增量＝PR #88 `DirectWriteMaxKeyTest` 2 + `DirectWriteMaxKeyStructureTest` 1 + PR #89 `SettingsNativeRowSwitchTest` 10；**历史 DB `643`/SM `1225` 与 DA220 `641`/`1196` 只作历史参考、不作判据** |

- 判据转正（§4.2）与契约 §10.9 定稿已由本单完成，**不在这四步内**。
- 第 2 步是硬前置：`node.exe` 四表覆盖不足时，`M1` 必须把缺口写进证据（`ABSENT` 不折 0），
  不得用 npp 单语料外推；「npp + 构造负载两腿」只承担行等价与空形状，**不承担语料覆盖**（§4.2 `C1`/`C3`）。
- **2026-12-24 补（`DA-待发号`）**：第 1、2 步均已闭（① 见 §4.2.1；`node.exe` 覆盖见上）。另定口径：
  跨进程导入**不是逐字节可复现**（差异仅在 `Instance Settings` col0 `AssociationID` 与行键 `SettingsID` 的配对顺序，
  取值集合相同，22,254 个），比较一律改「**同库两腿逐字节 + 跨进程按 `AssociationID` 排序归一化**」；`4193` 只作**单次读数、非基线**引用。

## 3 读取路径

### 3.1 主表行读（按 association 稀疏点查）

| 步 | 动作 | 位置 |
|---:|---|---|
| 1 | `associationId` 已由调用方给好（`datatype_id` / 组件行键 / 地址键，§1.2） | `DataTypeSettingsDB.java:173`；`DataTypeComponentDB.java:529`；`ProgramBasedDataTypeManagerDB.java:292` |
| 2 | `SettingsCache` 查缓存（200 容量） | `DataTypeManagerDB.java:145`、`:602`；`ProgramBasedDataTypeManagerDB.java:47` |
| 3 | miss → `settingsAdapter.getSettingsRecord(assoc, name)`：先 `getNameIndex(name)`（名表内存 map），再 `findRecords(assoc, AssociationID 列)` 走索引 | `SettingsDBAdapterV1.java:247-259`、`:232-239`、`:109-112` |
| 4 | 索引 `findRecords` 走 `#0`（`NativeIndexFieldIterator`） | `FieldIndexTable.java:280`、`:313`；`NativeIndexFieldIterator.java:57`、`:78-80`（默认 `true`，DA158） |
| 5 | 命中后 `getSettingsRecord(settingsID)` → `Table.getRecord`（三开关同开时走内核 `NativeTableStorage`） | `:242-244`；`NativeTableStorage.java:516-519` |

### 3.2 迭代与区间

- 全表迭代：`settingsTable.iterator()`（主键序 = `SettingsID` 升序），`SettingsDBAdapterV1.java:297-300`。
- 区间迭代：`settingsTable.indexIterator(AssociationID, min, max, true)`（`:302-307`，索引序）。
- 区间删：`indexKeyIterator` + 逐条 `deleteRecord`（`:309-317`，`DataTypeManagerDB.delete(min,max,monitor)` 用）。
- `addAllValues`（建议值收集）是**全表扫描 + 名索引过滤**（`:153-169`），不是索引查询；取证时不得当点查。

### 3.3 索引兄弟 `#0`（`0x33`）

- 触发点：`getSettingsKeys(associationId)` → `findRecords(new LongField(associationId), 0)`
  （`SettingsDBAdapterV1.java:109-112`），M2 的写侧维护走 `FieldIndexTable.tryNativeMaintain`（`:313`）。
- 快照里 `#0` 是 `reader=unsupported`，那是 **LS-4 `M1` 之前**的 `reader_can_open` 口径（当时要求 `key_type==3`），
  **不得当作现状**；`M1` 必须用 LS-4 `M1` 之后的 `dbdump` 复跑并给 `rows`/键摘要。
- Name 表**没有** `#0`，因此「每表都有索引兄弟」的直觉在本片是错的（§1.1）。

### 3.4 名表查找（内存 map）

- `initNameMaps()` 首次调用时**全表扫描**名表，建 `nameIndexMap` / `nameStringMap` 两个 `HashMap`
  （`SettingsDBAdapterV1.java:171-185`），此后 `getNameIndex` 走内存（`:232-239`）；
  失效只在 `invalidateNameCache()`（`:220-224`，被 `DataTypeManagerDB.java:3499` /
  `ProgramBasedDataTypeManagerDB.java:84` 调用）。
- 后果：名表的**行写入**是「读全表 → 分配索引 → 写一行」；`M2` 的等价判据必须包含
  「新增 name 后名表行数/键/值三同 + 两腿内存 map 等价」，不能只看主表。

### 3.5 无 JVM 读

- `dbdump --list`：枚举（主表与两张 `#0` 都在，索引条目 `key=51`）；
- `dbdump --digest <表名>`：`count`/`keyfnv`/`bodyfnv`；
- `dbdump --verify`：对 oracle 判定，以退出码表达（与 `LS-5c`/`LS-7`/`LS-8` 同口径）。

### 3.6 读入口枚举（本片现盘；`M1` trace 的对象）

§4.1 原写「五类读入口」但全文未定义。按本节 §3.1–§3.4 的**本片读路径**逐项盘点，Table 级只读入口为 **4 个**；
§3.5 是 oracle 工具、不是 Java 读入口。**设计只列 4 个，缺口为 1**——不凑数，也不拿 `LS-6`/`LS-7` 的枚举顶替。

| # | 入口名 | 返回序列字段 | 对应代码行号 |
|---:|---|---|---|
| `R1` | `Table.findRecords(Field, int)`（索引点查；主表列 0） | 主键数组 `Field[]`，长度=命中行数；顺序不作判据（trace 侧先排序） | `SettingsDBAdapterV1.java:109-112`（`getSettingsKeys`）；`Table.java:2356-2364` |
| `R2` | `Table.getRecord(long)`（主键点读） | 单条 `DBRecord`：`AssociationID` long / `Settings Name Index` short / `Long Value` long / `String Value` string | `SettingsDBAdapterV1.java:242-244`；`Table.java:1283-1300` |
| `R3` | `Table.iterator()`（主键升序全表） | `RecordIterator`，逐行 `DBRecord`（字段同 `R2`）；名表为 `Settings Name` string | 主表 `:297-300`；名表 `:171-185`；`Table.java:2769-2781` |
| `R4` | `Table.indexIterator(int, Field, Field, boolean)`（索引区间） | `RecordIterator`，索引序（列 0 升序）；区间 `[min,max]`、`atStart=true` | `SettingsDBAdapterV1.java:302-307`；`Table.java:2503-2513` |

- **入口→表标识映射**：索引承载的 `R1`/`R4` 记 `<主表>#0`；行读的 `R2`/`R3` 记表名。两张名表无索引，`R1`/`R4` 记 `ABSENT reason=no-indexed-column`（不折 0）；名表 `R2` 无生产调用点（`initNameMaps` 只迭代建内存 map、之后全走内存），记 `ABSENT reason=no-production-caller`。
- **trace 三列口径**：`table`＝四表名（行内空格换 `_`）或 `<主表>#0`；`entry`＝`R1`–`R4`（本表编号，不用 `LS-6`/`LS-7` 编号）；`caller`＝`migrated` 或 `nonMigrated.<名字>`。
- **`caller` 矩阵与计数面**：`migrated`＝`getSettingsKeys`（读侧）/`getSettingsRecord(long)`/`getRecords()`/`getRecords(min,max)`；`nonMigrated.addAllValues`＝主表 `iterator()` 一条 `R3`；`nonMigrated.initNameMaps`＝名表 `iterator()` 一条 `R3`；删路径复用同一 `findRecords`/`getRecord` 入口，序列与 `migrated` 逐字节相同、**不重复出数据行**。`rowReads` 只计真正触表那次（缓存命中不计）；`addAllValues` 全表扫描单列 `fullScans`（`M2` 再扩）。

**写入口编号 `W1`–`W8`**（**原由 `M2b` 工具自定，此处转为正式**；`bulkClears`/`rangeDeletes` 为**调用级**计数，其覆盖的每行另计 `rowDeletes`）：

| 编号 | 语义 | 落点（`SettingsDBAdapterV1.java`） | 口径 |
|---|---|---|---|
| `W1` | `createSettingsRecord` | `createSettingsRecord` → `settingsTable.putRecord` | `rowWrites` |
| `W2` | `updateSettingsRecord(DBRecord)`（整记录重写） | 同名方法 → `putRecord` | `rowWrites` |
| `W3` | `updateSettingsRecord(long,String,String,long)`（值更新；miss 走新建） | 同名方法；miss 分支落 `W1` 同一处 | `rowWrites` |
| `W4` | `removeSettingsRecord(long)` | 同名方法 → `deleteRecord(settingsID)` | `rowDeletes` |
| `W5` | `removeSettingsRecord(long,String)` | 同名方法 → `deleteRecord(key)` | `rowDeletes` |
| `W6` | `removeAllSettingsRecords(long)` | 取键 + 逐条委托 `W5` | `bulkClears`（每行另计 `rowDeletes`） |
| `W7` | `delete(long,long,TaskMonitor)`（区间删） | 经 `#0` 的 `indexKeyIterator` + 逐条 `deleteRecord` | `rangeDeletes`（每行另计 `rowDeletes`） |
| `W8` | 名表 intern 行（`assignNameIndexValue` 内 `putRecord`，**观测不是调用**） | `assignNameIndexValue` | `nameWrites` |

- **不计入口**：`Table.indexKeyIterator`（`:311-312`）只服务区间删（写删路径，`M2`）；`getNameIndex`/`getSettingName`
  （`:232-239`、`:213-218`）读内存 map、不触表；§3.5 的 `dbdump` 是 oracle 工具。
- **缺口 1**：若 `M1` 确需第 5 个入口，必须由 owner 先在片设计里定义（名/字段/行号），**不得在工具内自加断言**。
- trace 排除行：首行 `LEG` 与派生 `TRACE-FNV` 行排除，FNV 由脚本逐行重算（既有口径，`DA230` §七、`DA231` §六）。

## 4 里程碑 `M0`–`M3`

### 4.1 阶段、交付物与依赖

| 阶段 | 内容 | 交付物 | 依赖 | 状态 |
|---|---|---|---|---|
| `M0` | 准入补齐：四表盘点（§1）、六条判据现状（§2.1）、既有证据与缺口（§2.2）、边界（§2.3）、读取路径（§3）、边界/停车/回滚（§5）、契约 §10.9 草案、开关建议（§6） | ① 本文件；② 契约 §10.9 草案；③ `STAGE-INDEX` `LS-5d` 行与 §4.1 更新块；④ `DA-待定-ls5d`；⑤ 开关**建议**（不落代码） | 无（只读） | **本单完成（docs-only，2026-12-21）** |
| `M1` | 只读取证：两语料逐表「空形状等价」+ 两张 `#0` 键摘要 + 构造负载（非空四表）读回 digest 对 + **四类读入口**返回序列 trace（§3.6；原写「五类」缺 1；trace 三列 `table`/`entry`/`caller` 见 §3.6 末） | 每语料/每腿 `verify.txt`、`rawkey-oracle.txt`、`read-trace.txt`（由 `docs/programdb/tools/ls5d-m1/SettingsReadTrace.java` + `run-ls5d-settings-trace.sh` 产出；无 headless 发行包时走 `db.DBHandle(File)` 只读直开 `.gbf`）、`report.md`、`store-manifest.json`、`source-hashes.json`、`*.log.cmd`（并集） | ①⑤ 已闭（§2.5 第 1–2 步）；npp pin v8.9.8.1 + `node.exe` pin（DA226）；`dbdump`；JDK 25；开关骨架已落（PR #89） | **已闭（2026-12-24，`DA-待发号`）**：基线 trace npp 44,533 行（sha `a160f07f…2b844`）、node 245,277 行（`dc0028c3…8e6527`），两次独立重跑 sha 相同；`RESULT: PASS tables=4 present=4 absent=0`、`R2-END count=rows delta=0`、`R1-END entries=rows errors=0`；`TRACE-FNV` npp `028afaa82eae5563`、node `d1144cd9a7ec0204`；名表 R1/R2/R4 全 `ABSENT`（no-production-caller），R3 仅 `nonMigrated.initNameMaps` |
| `M2a` | **读入口接线（行级，先于 `M2`）**：`R1` `findRecords`／`R2` `getRecord(long)`／`R3` `iterator()`／`R4` `indexIterator` 四入口在 adapter 调用点接开关（`LS-8` 先例）；名表 `R1`/`R4` `no-indexed-column`、`R2` `no-production-caller`，统一 no-op；计数 `rowReads`/`nativeDecodes`/`javaDecodes`/`fullScans`（`M0` 类扩 `recordFullScan()` + `fullScans()`）；删除路径走 `getSettingsKeysForDeletion`/`getSettingsRecordForDeletion` 默认委托、`V0` 不计数；`initNameMaps` 不计数 | `SettingsNativeRowWiringTest`（新增 +317）、`SettingsNativeRowSwitchTest`（+13/−3）、`wiring-counts.txt` | `M1` 关账；开关骨架（PR #89） | **已闭（2026-12-24，`DA-待发号`）**：PR #95（head `f9c7b424` / 合并 `32488bd8`，7 文件 +495/−33）；四入口接线落 adapter 调用点；关态等价 `ghidra.program.database.data.*` 关/开两态均 214/0/0/1（唯一 skip 与本开关无关）；见 §4.4 |
| `M2b` | **写路径取证（工具 + 关态基线 + 单开态计数）**：四表写/删入口清单（表级 14 / 编排 19）+ `write-trace` 关态基线 + 单开态 `COUNTERS`；**只加计数与取证，不改任何写语义** | `docs/programdb/tools/ls5d-m2/`（README、`SettingsWriteTrace.java`、`run-ls5d-write-trace.sh`）+ `docs/programdb/evidence/ls5d-m2/`（report、write-surface、gaps、npp/node report） | `M2a` 关账；开关骨架 | **已闭（2026-12-24，`DA-待发号`）**：PR #97（head `dd8cd10b` / 合并 `37673153`，11 文件 +1406/−16）；关态 npp/node 各 **59 行**、两次重跑同 sha、九项计数全 **0**；单开态两表合计 `rowWrites=16 rowDeletes=12 nameWrites=6 bulkClears=2 rangeDeletes=2`；**`M2` 本体未关账**（`M2c` 续：构造负载 digest 对、跨引擎互读、undo/redo strict） |
| `M2` | 写路径取证（**行级**）：构造负载双腿（名索引 intern 1→2、同 association 多 name、跨 association 同 name、`null`/空串/`Long.MIN`/`-1`、区间删、批量清空）+ 行写 + 索引维护写 + 跨引擎互读 + undo/redo strict；**只加计数与取证，不改任何写语义** | ① 四表写/删入口清单（枚举生产代码全部调用点）② 写/删计数（在 `M0` 类扩，仅开关开时累加、关态零影响）③ `write-trace` 基线（形态照 `M1` 的 `read-trace`）④ 关态等价证据 ⑤ 构造负载两腿 digest 对（§4.2.2 `D1`）；另 `store-manifest.json`、`source-hashes.json`、`wiring-counts.txt`、`report.md` | `M2a` 关账 + `M1` 关账 + 开关骨架 | **未开工**（出口判据已补：§4.2.2；仍未关账） |
| `M3` | 出口取证：两语料 + 无 JVM 读回、非退化基线复跑；**引用 `M2` 的构造负载 digest 对（§4.2.2 `D1`），不重做** | `evidence/ls5d-m0/<YYYYMMDD>-m3/` 全量判据产物 | `M2` 关账 + 第二语料 `node.exe` 基线库（`A12`，DA226） | **未开工** |

### 4.2 `M1` 出口判据（2026-12-23 转正；原「草案，不作开工授权」字样作废）

> 六条自 2026-12-23 起为本片 `M1` **出口判据**（`DA-待发号`）。转正只改效力、判定式与分母口径，
> **不改六条意图**。判据各自**独立布尔** `C1`…`C6`：互不继承、不合并、不用一条的真值掩盖另一条；
> 六条全 `true` 才允许 `M1` 关账，任一 `false` 或 `N/A-ABSENT` 记 FAIL 并停。
> `ABSENT`＝该语料/该腿**没有这张表**，一律**不折成 `count=0`**；`EMPTY`＝表存在且 0 行，只证空形状。
>
> **跨进程口径（2026-12-24，`DA-待发号`）**：两次独立导入**不保证逐字节相同**（`Instance Settings` 的
> `AssociationID` 与行键 `SettingsID` 配对顺序随分析期创建顺序变化，取值集合不变）；`C1` 的结构字段比较、
> `C2`/`C3` 的 digest 比较均为**同库两腿**，跨进程只按 `AssociationID` 排序后的**归一化元组**比较。
> `4193` 只作**单次读数、非基线**。

1. **`C1` 空形状等价**。判定式：∀ 语料 ∈ {`npp`,`node`}、∀ 表 ∈ 四表，
   `ver=1` ∧ `root=-1` ∧ `rows=0`（`dbdump --list` 原文行），且两语料逐表三项相等。
   分母＝4 表 × 2 语料 = **8 个 (语料,表) 单元**；单元 `ABSENT` 记 FAIL（不折 0）。
   结论只能写「空形状一致」，**不得**表述为「行等价通过」（§5.2 风险 1）。
2. **`C2` 索引兄弟**。判定式三条同时成立：
   (a) `count(<主表>#0) == count(<主表>)`；
   (b) **多重集相等**——`SORT(A)` 与 `SORT(B)` 逐元素相等：比较字段＝`AssociationID` 的 64 位原值
   （主表列 0，编码值 `LongField.getBinaryData()`，8 字节大端）；`A` 取自 `Table.iterator()`（§3.6 `R3`），
   `B` 取自 `Table.indexIterator(0, Long.MIN_VALUE, Long.MAX_VALUE, true)`（§3.6 `R4`，即经 `#0` 回来）；**排序键＝按无符号 64 位整数升序**
   （`Long.compareUnsigned`；等价于 8 字节大端无符号字典序），等值元素次序任意；两侧长度不等即不等；
   (c) `count`/`keyfnv`/`bodyfnv` 两腿逐字节同（Java `TableRawDigest` vs Rust `dbdump --digest`）。
   **工具参数按仓内实际写**：`TableRawDigest` 没有 `-StoredKeys` 开关，实参是位置式小写 token `storedkeys`
   （`TableRawDigest.java:179`；`keys<n>` 见 `:173`；用法串见 `:190`），传参是**主表名**（`#0` 由脚本按
   `getIndexedColumns()` 派生，`:214-221`、`:239-240`）。表不存在时脚本输出 `ABSENT <name>` 并计入 `absent=`
   （`:210`），**不折 0、不算错误**。
   分母＝2 张 `#0` × 2 语料 = **4 个单元**；0 行时 (a)(b) 真空真，只记 `count=0`，**不作行等价证据**。
3. **`C3` 构造负载行等价（硬门）**。落盘形态：**每腿独立工程副本 + 可写趟由 headless 趟末落盘**，
   **不用 `DBHandle.saveAs`**（理由：`-process` 级读腿打不开独立 `.gbf`；脚本内 `save()` 与 headless
   事务锁冲突——`DA230` §六 偏差 1、§七 ③）。判定式：每腿在自己的工程副本上写负载后落盘，四表 `count>0`；
   两腿逐表 `count`/`keyfnv`/`bodyfnv` 逐字节相等；构造数据带 `LS5D-M1-CONSTRUCTED` 标记，不混入语料统计。
   分母＝4 表 × 2 腿 = **8 个单元/语料**（两语料各做一遍）；缺一腿记 `no_leg` ⇒ FAIL。负载形状见 §4.3。
4. **`C4` 名索引语义**。判定式：负载首个 name 索引 == **1**（K2）；删主行后名表 `count/keyfnv/bodyfnv`
   **不变**（只增不删）；两腿名表 digest 同。分母＝2 张名表 × 2 腿 × 2 语料 = **8 个单元**。
5. **`C5` 无 JVM 读**。判定式：每腿在**同一落盘库**上对 main / index 各跑一次 `dbdump --verify`，两次都
   `exit 0`；判据是**四层 digest**——表数（`--list` 对账）/ 行数（`count`）/ 逐键（`keyfnv`）/ 逐体（`bodyfnv`），
   **不用整文件 sha 或固定 `bytes`**（DA218：`.gbf` 无字节级确定性）。分母＝2 次 verify × 2 腿 × 2 语料 = **8 次**；
   oracle 只收实际存在且有行的表，缺表/空表在 `verify.txt` 记 `ABSENT`/`EMPTY`，不入 oracle、不折 0。
6. **`C6` 非退化**。判定式：native 口径 `:DB:test` 与 `:SoftwareModeling:test` 复跑，`failures=errors=0`、
   失败集 `new=0 gone=0`，新测试只增加 `takes`；**锚点以动工前同 run 复跑为准**（不得写死历史值；
   HEAD 记录为 DB `643/0/0/30`、SM `1225/0/0/4`，`641/1196` 只作 `DA220` 历史口径）。分母＝两个套件，
   各自独立布尔；`skipped` 记名不折入 `failures`。

附加不变量（非出口判据，但 `M1`/`M2` 必查）：`fallbackWarnings=0`；`#0` 的 `unsupportedIterators` 不因本片增加；
`addAllValues` 的全表扫描次数不因本片增加（它不是索引路径）。

### 4.2.1 `LS-5d` ① 读数（run `51395194203`，四腿 digest 对）

证据：run `51395194203` / artifact `ls5d-m0-digest-pair-evidence`，基线 `84d73f80`；证据分支 `docs/ls5d-m0-evidence`（PR #90），四腿 `report.md` 在 `docs/programdb/evidence/ls5d-m0/20261224-{npp,node}/{java,native}/`。每格为 **`keyfnv` / `bodyfnv`**（两腿同值）。

| 表 | npp `rows` | npp `keyfnv`/`bodyfnv` | node `rows` | node `keyfnv`/`bodyfnv` |
|---|---:|---|---:|---|
| `Default Settings` | 2 | `88201eb960ff62b2` / `1da274efee8465ea` | 2 | 同 npp |
| `Default Settings Names` | 1 | `a8c7f732281a3812` / `ade6ff3bbd0a55ba` | 1 | 同 npp |
| `Instance Settings` | 22,254 | `17b33660257c078a` / `281928da411eb090` | 122,626 | `578563073e233272` / `1bc5ee42e64b5951` |
| `Instance Settings Names` | 1 | `a8c7f732281a3812` / `72338b330af13583` | 1 | 同 npp |
| `Default Settings#0` | 2 | `5757a8d7e22bdcd1` / `cbf29ce484222325` | 2 | 同 npp |
| `Instance Settings#0` | 22,254 | `4a320a62cfd62b03` / `cbf29ce484222325` | 122,626 | `8d5f4cefe6db7d72` / `cbf29ce484222325` |

按 §4.2 口径登记（C3/C4/C6 不在 ① 范围，不写通过）：

| 判据 | 读数 | 登记结论 |
|---|---|---|
| `C1` 空形状 | 本轮非 `-noanalysis` 口径（四表有行），`ver`/`root` 未在本轮采样 | N/A；`C1` 仍由 `-noanalysis` 轮承担 |
| `C2(a)` 索引兄弟 count | `Default Settings#0` == 主表 2；`Instance Settings#0` == 主表 22,254 / 122,626 | 通过 |
| `C2(b)` 多重集 | npp `Default Settings` 2/2 FNV `0c8d932fb3e41d1e`、`Instance Settings` 22,254/22,254 FNV `f4dff31bf8ec9e50`；node 前者 2/2 同 FNV、后者 122,626/122,626 FNV `faec84924757c46d`；两语料 `MULTISET-RESULT PASS` | 通过 |
| `C2(c)` 两腿 digest | 见上表（两腿同值） | 通过 |
| `C3` 构造负载 | 不在 ① 范围（`M1` 项） | N/A |
| `C4` 名索引语义 | 不在 ① 范围（`M1`/`M2` 项） | N/A |
| `C5` 无 JVM 读 | 四次 `dbdump --verify` exit 0 `RESULT: PASS`；`#0` 复跑 npp 2 / 22,254、node 2 / 122,626，均 PRESENT / `reader=ok`，无 `ABSENT` | 通过 |
| `C6` 非退化 | 本轮未跑（`M2` 出口） | N/A |

- **① 全闭而非 `PROVISIONAL` 的依据**：`LS-4` `M1` 只读路径已验收（`STAGE-INDEX.md:49`；`design/l2-slice-code.md:31`），本轮 `#0` 复跑在其之后且 `reader=ok`，无需 owner 预演许可。
- **旁证（支撑已记机制事实）**：同一 `node` 语料、同一构建下，本轮 `Instance Settings` `bodyfnv` **`1bc5ee42e64b5951`**、`Instance Settings#0` `keyfnv` **`8d5f4cefe6db7d72`**，与 ⑤ 的 **`051fe48fb19dfed9`** / **`0b8dd0b0ac7d40ce`** 不同，而主表 `keyfnv` 两次同为 **`578563073e233272`**——主表键集合稳定，变化的是行体（`AssociationID` 与行键的配对顺序），与「跨进程不逐字节可复现」一致。

### 4.2.2 `M2` 出口判据（2026-12-24 补写；`M2` 仍未关账）

**性质**：`M2` 的独立判定集，**不改** §4.2 `C1`–`C6` 的 `M1` 文本与标题；`C2`/`C3`/`C4` 的判定式与归一化口径被复用，`C5` 的 `verify` 并入 `D4`。

**腿（三条，写死）**：

| 腿 | 五开关取值 | 用途 |
|---|---|---|
| `switchoff` | 全 `false`（含 `nativeL2IndexRow=false`、`nativeSettingsRowCodec=false`） | 关态等价；互读时作 Java 读回腿 |
| `java` | `nativeSettingsRowCodec=false`，其余照生产默认（`nativeBufferMgr`/`nativeManaged`/`nativeTable`/`nativeL2IndexRow` 均 `true`） | 写腿（Java 侧） |
| `native` | `nativeSettingsRowCodec=true`，其余同 `java` | 写腿（原生侧） |

| 判据 | 判定式 | 分母 | 容差 |
|---|---|---|---|
| `D1` 构造负载两腿 digest 对（**归属 `M2`**） | 每语料两写腿各自独立工程副本，写 §4.3 ①–⑧ 后落盘；四表 `count>0`；两腿逐表 `count`/`keyfnv`/`bodyfnv` 相等 | 4 表 × 2 腿 × 2 语料 = **16 单元** | 0（逐字节） |
| `D2` 索引兄弟一致（`C2` 口径） | `count(<主表>#0)==count(<主表>)`；多重集按 `AssociationID` 排序后逐元素相等；两腿 `count`/`keyfnv`/`bodyfnv` 同 | 2 张 `#0` × 2 腿 × 2 语料 = **8 单元** | 0 |
| `D3` 名索引语义（`C4` 口径） | 首个 name 索引 == `1`；删主行后名表 digest 不变；两腿名表 digest 同 | 2 张名表 × 2 腿 × 2 语料 = **8 单元** | 0 |
| `D4` 跨引擎互读 | 分母＝(4 表 + 2 张 `#0`) × 2 方向 × 2 语料 = **24 单元**。方向 A：`native` 写 → `switchoff` 重开 → Java 逐行逐字段读回；方向 B：`java` 写 → `dbdump --verify` 读回。比较＝逐行逐字段等值 + 两腿 digest 一致；方向 B 另需 `exit 0` / `RESULT: PASS` | 24 单元 | 0 |
| `D5` `undo/redo strict`（收紧后单点） | 每语料每写腿 1 轮：写负载落盘（基线 digest）→ undo（**不读中间态**）→ redo → 落盘 → digest 与基线一致 | 2 腿 × 2 语料 = **4 轮** | 0 |
| `D6` 关态等价与计数 | `switchoff` 腿九项计数全 `0`；`read-trace`/`write-trace` 与 `M2b` 关态基线逐字节同 | 2 语料 | 0 |

- **标记承载（`Q4`）**：不往 schema 加列；构造负载库用**独立 `.gbf`**（`build/ls5d-m0/<tag>/m2c-<leg>.gbf`）+ manifest 字段 `constructed=true` / `payload-version` / `leg` / `corpus` / `db-sha256` 标识。
- **互读工具（`Q6`/`Q7`）**：方向 A 用 Java `TableRawDigest` 逐表 + `#0` 逐行；方向 B 用 `dbdump --verify` 四层 digest。`switchoff` 已含 `nativeL2IndexRow=false` 与 `nativeSettingsRowCodec=false`，即「关全部 native 开关」。
- **`undo/redo` 形态（`Q8`）**：**放弃 undo 单独状态的 digest**（undo 栈不落盘、in-JVM 读违反 strict），只留 redo 后落盘单点；形态取 `LS-6`/`LS-7` 先例（`l2-slice-function-design.md`「undo/redo strict 未纳入」、`l2-slice-references-design.md:403-404` 同语），本片由 owner 收紧为单点比较。
- **归属（`Q2`）**：`D1` 归 `M2`；`M3` 只做「两语料 + 无 JVM 读回 + 非退化复跑」，**引用 `D1` 结果、不重做**（§4.1 `M3` 行已改）。
- **证据目录（`Q9`）**：`evidence/ls5d-m0/<YYYYMMDD>-m2c/<leg>/`，artifact `ls5d-m2-pair`（`D1`–`D3`、`D5`）与 `ls5d-m2-interop`（`D4`）；命名沿用 `LS-6`/`LS-7` 的 `*-pair` 先例（DA233、DA236）。
- **`D1`–`D6` 全 PASS** 才可判 `M2` 关账；任一 FAIL 或 `no_leg` ⇒ FAIL。非退化复跑不在 `M2`（归 `M3`）；无先例且未被 owner 裁定的项一律移出 `M2` 关账，记入残余。

### 4.3 证据落盘口径

- 目录：`docs/programdb/evidence/ls5d-m0/<YYYYMMDD>-<tag>/<leg>/`，`<tag>`=`npp|node`（第二语料 `node.exe`，DA226），`<leg>`=`java|native|switchoff|switchon`，分两组：
  `M3` 用 `<YYYYMMDD>-m3/`，按 `legA-<tag>/`、`legB-<tag>/` 分腿（沿用 `evidence/ls5b-leaf-digest/20261214-m3/`）。
  - **取证基线组** `switchoff`/`switchon`：除 `nativeSettingsRowCodec` 外五个开关全 `false`；`switchoff` 为 codec=`false`（读/写 trace 基线），`switchon` 为 codec=`true`（`M2b` 写 trace 用），两者数据行逐字节相同、仅 `COUNTERS` 不同。
  - **判据组** `java`/`native`：除 `nativeSettingsRowCodec` 外全照生产默认（含 `nativeL2IndexRow=true`）；`java` 为 codec=`false`，`native` 为 codec=`true`；`M2c` 的 `D1`–`D6` 写腿用这一组。
  - 两组内部各自只差 `nativeSettingsRowCodec` 一个开关，保证归因不被其它开关污染。
- 每腿必交：`verify.txt`（provenance 头：tag / source-project / database / db-sha256 / db-bytes / corpus /
  tables / dbdump / command / oracle kept+dropped / exit）、`report.md`（PASS/FAIL + 差异）、
  `read-trace.txt`（工具与执行形态见 §4.1；`switchoff` 腿的基线 trace）、
  `write-trace.txt`（工具 `docs/programdb/tools/ls5d-m2/`；`switchon` 腿只读 `COUNTERS`）、
  `store-manifest.json`、`source-hashes.json`、`*.log.cmd`。
- **trace 首尾行固定字段**：首行 `LEG requested ...` 记五开关请求值（`nativeBufferMgr`/`nativeManaged`/`nativeTable`/`nativeL2IndexRow`/`nativeSettingsRowCodec`）；尾行 `RESULT ... tables/present/absent`，另出 `TRACE-FNV` 派生行（比较时排除，脚本按 `no_derived`/`data_only` 逐行重算）。
- **写侧 `caller` 口径**：`migrated`＝计数面覆盖的 adapter 写入口（`W1`–`W8`，见 §3.6 末）；`nonMigrated.<名字>`＝不计数面（`V0` 升级重写、建表、`RecordIterator.delete()` 直删）；`write-trace` 首行同为 `LEG requested ...`，尾行 `RESULT ... tables/present/absent` 并附 `COUNTERS ...`（`LEG`/`RESULT`/`TRACE-FNV` 比较时排除）。
- **trace 边界**：**不含** digest/oracle、不做行等价断言、不采样 `NativeIndexFieldIterator` 计数（`C2(c)`/`C5` 归 M0 ① 与 `M2`）。
- **原始 trace 落盘**：本轮在 `/home/trae/ls5d-m1-evidence/20261224-{npp,node}/`，仓库只存报告与 sha256（同 `DA230` 残余「证据只在 artifact」）。
- **构造负载形状（本片硬门，`M1`/`M2` 共用，①–⑧）**：
  ① ≥2 个 setting name（名索引 1、2，覆盖 interning 命中与新增两条路）；
  ② 同一 association 下 ≥2 个 name；③ 两个 association 共用同一 name（跨行同索引）；
  ④ `Long Value` 覆盖 `0` / `-1` / `Long.MIN_VALUE`；⑤ `String Value` 覆盖 `null` / 空串 / 非空（含前后空白，验证 `trim` 在壳侧）；
  ⑥ `Default Settings` 与 `Instance Settings` 两份都非空（后者的 association 用地址键）；
  ⑦ 区间删一次（`delete(min,max,monitor)`）后两腿名表行数不变；
  ⑧ 批量清空一次（`removeAllSettingsRecords(association)`，`bulkClears` ≥ `1`，该 association 行清零、名表行数不变）。
- `.gbf`、`project/`、`corpus/` 是可再生捕获，落 `build/ls5d-m0/<tag>/`，**不入库**
  （`docs/programdb/evidence/README.md:9-18`、`.gitignore:97-113`）。
- 判定在 Rust（`dbdump --verify` 退出码），脚本不按文本判 PASS/FAIL（与 `run-ls5c-rawtable-pair.ps1:20-27` 同口径）。
- **落盘形态（写死）**：每腿独立工程副本、可写趟由 headless 在趟末落盘；**不用 `DBHandle.saveAs`、脚本内不 `save()`**
  （`DA230` §六 偏差 1、§七 ③）；判据意图（各腿从**已落盘**数据读回）不变。

### 4.4 `M2a` 读入口接线（已闭）与计数口径裁定

**范围**：只接**读入口**，不改写路径；`M2`（写/删取证）定义见 §4.1，不因本节改动。

- **接线点**：`R1` `findRecords`／`R2` `getRecord(long)`／`R3` `iterator()`／`R4` `indexIterator` 四入口在 **adapter 调用点**接开关（`LS-8` 先例：`SettingsDBAdapterV1.java`），不在 `Table` 层改写。
- **名表 no-op**：两张名表无索引，`R1`/`R4` 记 `no-indexed-column`；名表 `R2` 无生产调用点，记 `no-production-caller`；统一 no-op，不折 0、不报错。
- **`caller` 标签**：沿用 §3.6 末三列口径（`migrated` / `nonMigrated.addAllValues` / `nonMigrated.initNameMaps`）。
- **`fullScans` 口径**：`M0` 类扩 `recordFullScan()` + `fullScans()`；`addAllValues` 全表扫描**单列** `fullScans`，不计入 `rowReads`。
- **删除路径**：改走 `getSettingsKeysForDeletion`/`getSettingsRecordForDeletion` 默认委托，`V0` **不计数**；`initNameMaps` **不计数**。
- **关态等价**：`ghidra.program.database.data.*` 关/开两态均 **214/0/0/1**（唯一 skip 与本开关无关）；骨架 **20/0/0/0**；`:DB:test` **645/0/0/30**（零增量）、`:SoftwareModeling:test` **1246/0/0/4**（1236+10，classes 140→141）。

**两条口径裁定**（`rowReads` 保留、但必须标注来源类别）：

1. `getRecords()`/`getRecords(min,max)` **无纯读生产调用点**——分别在 `V0` 升级路径与 `moveAddressRange` 写编排里被调用；两者**仍计入 `rowReads`**，report/文档标 `upgrade` / `write-orchestration`；`M3` 若要纯读口径，再拆非计数重载。
2. `updateSettingsRecord` 的**写前查找**经 `R1`/`R2` 计入 `rowReads`，report/文档标 `write-precheck`；不另立计数。

**门禁（PR #95）**：`cargo fmt --check` exit 0、`cargo test --offline --lib` **683 passed**、`declarations=321 exports=321`、ScopeA PASS、Ratchet `new=0 grown=0 stale=0 unexempted=858 baseline=555`、proxygen `files=3 drift=0 determinism=identical`、mem-regression **152/0/0/0**（23 类）。

### 4.5 `M2b` 写路径取证（已闭）与已知缺口

- **写面清单**：表级 **14** 条 / 编排 **19** 条（`docs/programdb/evidence/ls5d-m2/20261224-write-surface.md`）；名表零删除（只增不删），`V0` 整类只读、`upgrade` 出片不计。
- **关态基线**：`write-trace` npp/node 各 **59 行**——npp sha `c456bf3f…790b`、`TRACE-FNV a72a69fd…`；node sha `7c0a1028…6638`、`TRACE-FNV 5b573356…`；两腿 `RESULT: PASS tables=4 present=4 absent=0`；**两次重跑同 sha**；关态九项计数全 **0**。
- **单开态计数**：两表合计 `rowWrites=16 rowDeletes=12 nameWrites=6 bulkClears=2 rangeDeletes=2`；`:DB:test` **645/0/0/30**（零增量）、`:SoftwareModeling:test` **1246→1248**（+2 本单用例，类数 141 不变）。
- **已知缺口（未解决）**：`ProgramBasedDataTypeManagerDB.moveAddressRange` 的搬移删除走 **`RecordIterator.delete()` 直删**，绕过 adapter，`rowDeletes` **不可见**（写面清单 #21）。**`M3` 前必须处置**：补 adapter 钩子，或在判据里明确划界（记 `nonMigrated.recordIteratorDelete` 并不计入 `rowDeletes`）。本单**不写成已解决**。
- **`M2` 本体未关账**：构造负载双腿 digest 对、跨引擎互读、undo/redo strict 仍缺，留 `M2c`。

## 5 边界、风险与停车

### 5.1 边界汇总

见 §2.3。补充三条本片自限：

1. 本片**不把 `LS-5` 标完成**；a/b/c 的关账状态与本片无耦合（a 已关账、b 已关账、c 已关账，均只差翻默认）。
2. 本片**不改 `STAGE-INDEX` §4 第 4 行的 19 张表口径**，只回填 `LS-5d` 行与 §4.1 更新块。
3. 本片**不触碰** `LS-8`/`LS-6`/`LS-7` 的台账条目与历史 DA 正文。

### 5.2 风险

1. **把「0 行」当「表不存在」或当「等价已过」**：四表是 `CREATE` 时即建（`DataTypeManagerDB.java:310-422`），
   `root=-1 rows=0` 是空 BTree 形状，不是缺表。规避：§1.1 明写、§4.2 判据 1 只认「空形状等价」。
2. **拿全分析单次读数（4193 行）当判据**：全分析不可判（DA27 §4、DA90），且该轮语料未 pin。规避：§2.2 结论、§5.3 停车条件 6。
3. **名索引被当普通 `maxKey+1`**：K2 有 `max(1,…)`、`(short)` 截断与 32766 上限。规避：§1.2、停车条件 2。
4. **给名表「顺手加删除」**：现状是只增不删（`:122-124`），一旦补删除就改了 `.gbf` 语义。规避：§1.6 第 3 项、停车条件 3。
5. **内核解释 `AssociationID`**：该列三源混合（`datatype_id` / 组件行键 / 地址键），且 `datatype_id` 高位种类
   与组件行键数值上可重合。规避：§1.2 末行、停车条件 4。
6. **`#0` 的 `unsupported` 快照被当现状**：那是 LS-4 `M1` 之前的 `reader_can_open` 口径。规避：§3.3；`M1` 必须复跑。
7. **把 archive 侧两表拉进范围**：`ArchiveDataTypeManagerDB` 只建 Default+Names 且无 `.gdt` 语料。规避：§1.6 第 9 项。
8. **改动缓存失效点造成「读旧值」假绿**：`settingsCache` / `instanceSettingsCache` / 名索引 map 三处失效点若被挪动，
   会静默读到旧值。规避：缓存留壳（§1.6 第 2 项），`M2` 审计 `invalidateNameCache` 调用点不减少。
9. **第二语料四表覆盖未测**：`node.exe` 已按 DA226 pin，但四表是否存在、`rows` 是否 >0 **未实测**；
   「program DB 应当有四表」不是证据，不得由代码事实或 npp 单语料外推（§5.5 第 1 项、§2.5 第 2 步）。

### 5.3 停车条件

1. 需要改 `.gbf` 字节布局、schema 版本、列序或列类型，或需非 append-only 扩 ABI ⇒ 停。
2. 需要为四表引入内核主键分配/键校验（违反 K1）⇒ 停，另立内核单元。
3. 需要内核做名称 intern/去重、名索引压缩/复用/删除，或动 32766 上限（违反 K2）⇒ 停。
4. 需要内核解释 `AssociationID`（`datatype_id` 高位解码、地址键编解码）或校验其存在性/唯一性 ⇒ 停。
5. 需要把删除级联（`removeAllSettingsRecords`、组件 settings 清理、`moveAddressRange` 改键）迁进内核 ⇒ 停。
6. 两语料四表 0 行却要求「双语料行等价通过」而不接受构造负载兜底 ⇒ 停并报数（不得用全分析读数外推）。
7. `node.exe` 对四表覆盖不足（表不存在或 `rows=0`）却要求「双语料行等价通过」，或以 npp 单语料 /
   构造负载两腿冒充两语料 ⇒ 停并报数（构造负载只承担行等价与空形状，不承担语料覆盖）。
8. 需要把 `Properties` / `DataTypeManager` 版本表 / `Program` properties 拉进本片范围 ⇒ 停，另立单元。
9. 任何要求翻开关默认（含本片开关与全局三开关）、或改事件产生位置以「配合」本片的设计 ⇒ 停（DA215；§1.4）。
10. 需要为 `Instance Settings` 引入「地址键由内核按地址重新分配」的能力 ⇒ 停（键归地址图，`LS-4`）。

### 5.4 回滚

- 回退＝**测试树内对拍回退**：关掉本片开关（§6）或全局三开关，Java 路径产出对照产物（契约 §10 前言注，DA172）。
- 关闭时字节不变：不改 `.gbf` 布局、不改 schema、不改列类型，产物仍可被纯 Java 引擎打开（共同不变量 1）。
- 回退自证：`M1`/`M2` 各留「开关关」腿的 `-noanalysis` 基线与 `dbdump --digest`（四表 + 两 `#0`），与开工前逐字节同。

### 5.5 未验证项（截至本单）

1. **语料 pin**：npp 沿用 v8.9.8.1（exe **8,546,288 B** / sha256 `c52c9ed2…b3cf`，DA218/DA222）；
   第二语料改指 **`node.exe`**（Node.js v22.24.0 win-x64，zip 35,732,120 B / `4263b6f7…e3366`、
   exe **87,428,936 B** / `f691be79…ca825`，与官方 `SHASUMS256.txt` 一致，DA226）；
   **`node.exe` 对四表的存在性与 `rows` 未实测**（`M1` 首步，§2.5 第 2 步）；2026-12-09 快照所用 npp 版本
   未单独 pin，故 §1.1 的 `-noanalysis` 行数只能作「快照读数」，`M1` 必须在 pin 后复跑。
2. **`LS-5d` 立目的逐表 digest 差分对**：四表未跑（唯一非空读数是全分析口径，§2.2）。
3. **两张 `#0` 的行数与键摘要**：未跑；快照 `reader=unsupported` 早于 LS-4 `M1`。
4. **名索引上限 32766**：代码有护栏（`:196-199`），实际未达；构造负载只覆盖 1–2，未测上限行为。
5. **组件 settings 删除后的残留行**：`DataTypeComponentDB.clearAllSettings` 只有显式 API，
   组件删除是否连带清理未取证（`[未知]`；本片不改，仅登记）。
6. **全分析单次读数（4193 行）`Instance Settings` 的 association 分布**：是否全为地址键、是否有 `0`/负键未统计。
7. **V0 旧库升级路径**（`SettingsDBAdapter.upgrade`）在本片开关下的可读性：出片，未测。
8. **事件 1 类在 native 行写下是否逐条同序**：`M2` 才做（本片不改事件）。
9. **开关骨架与单测**：本单未落（§6，只给建议）。
10. **`.gdt` 侧同名两表**：无本片语料，未测。

## 6 开关骨架建议（**本单不落代码**）

> 本单是 docs-only；以下只是给后续实施单的规格建议，**不改任何产品代码**。

- **名字**：`ghidra.db.nativeSettingsRowCodec.enabled`，**默认 `false`**。
- **命名理由**（为什么不叫 `nativeDataTypeSettingsRowCodec`）：
  1. 覆盖面是「**Settings 表族**」= 两张 `Default`/`Instance` 主表 + 两张 `Names` 名表，其中 `Instance Settings`
     的 association 是**地址键**、不属 DataType 行；名字带 `DataType` 会把「实例设置」读成越界；
  2. `DataType` 前缀在既有开关里已被 a/b/c 三个子开关占用（`nativeDataTypeRowCodec` / `nativeDataTypeLeafRowCodec` /
     `nativeDataTypeSignatureRowCodec`）；`LS-5d` 虽归属 `LS-5` 但**独立取号、独立回退**，叫第四个 `DataType*` 会误导为 a/b/c 的延续；
  3. `Settings` 正是 adapter 与表族的原名词（`SettingsDBAdapter`），与 `nativeFunctionRowCodec` / `nativeRelocationRowCodec`
     的「域名词 + RowCodec」构词一致（`<domain>RowCodec`）；
  4. 名字**不承担范围声明**：是否覆盖 `Properties`/`DataTypeManager` 版本表由**精确 schema 分类器**决定，不由名字前缀猜测。
- 语义：与 `LS-6`/`LS-7`/`LS-8` 的域开关同形——**域分类/取证门，不是第二存储路径选择器**。
  单独开它零行为变化；真正走内核仍要全局三开关同开（`NativeTableStorage.java:516-519`；DA215 §一）。
- 分类器 `forSchema(Schema)` 建议（精确匹配，**只按 schema，不按表名**）：
  1. `DT_SETTINGS`：`ver=1` + 键名 `SettingsID` + 4 列 `[Long, Short, Long, String]` + 列名
     `[AssociationID, Settings Name Index, Long Value, String Value]`；
     **两张主表同形，分类器不区分 Default/Instance**（`forSchema` 拿不到表名，也不该按名分派）。
  2. `DT_SETTINGS_NAMES`：`ver=1` + 键名 `NameIndex` + 1 列 `[String]` + 列名 `[Settings Name]`；
     两张名表同形，同样不区分。
  3. 负例必须显式拒绝：`Properties`（key=4）、`DataTypeManager`（key=4 StringField 键）、
     以及任何 `ver != 1` 的同名列形状（V0 旧表）。
- **零产品调用点**：骨架单只交付分类器与单测（正/反例、默认关、不依赖 DLL）。
- 翻默认**另立单**（DA215：本轮不翻任何默认）。
- 骨架**落点与时机**：须在 `NativeTableStorage` 的既有 codec 选择链（`:491-505`）之后追加一个 `dtSettingsRowCodec` 字段，
  并由实施单提交；本单不落。

## 7 交付形态、基线钉死与复检清单

### 7.1 本单交付形态

- **docs-only 补丁**。`M0` 基线 `a5998154edffdf3e1d6e6dd5b857da6ac0c8acd1`；**本单基线
  `2dca27087c9ec5c10509ed37a06e5459465e8609`（`master`）**；`git apply --check` 通过。
  **不建分支、不推送、不改产品代码、不动工作树**。
- 目标文件与性质（本单）：本文件（状态、§2.1、§2.5、§3.6、§4.1 `M1` 行、§4.2 转正、§4.3、§5.2/§5.3/§5.5、§7）、
  `rust-core-boundary-contract.md`（§10.9 草案 → 定稿）、`STAGE-INDEX.md`（§2 `LS-5` 行、§4.1 `LS-5d` 行、§4.1 更新块）、
  `decision-log-da153-slices.md`（`DA-待发号` 条目）、`decision-log.md`（索引行 + 未发号条目段 9 → 10 条）。
- **本节不内嵌任何文件哈希**：哈希由交付目录的 `SHA256SUMS` 给出，避免写入后自我失效。

### 7.2 基线钉死步骤（`M1` 动工前在干净 master 上跑）

1. **确认基线**：`git fetch` → 在 `master` 上确认当前提交（本单为 `a5998154`），记录 commit；确认工作树干净。
2. **构建内核**：`native/ghidra-native` 下 `cargo build --release`，暂存 `ghidra_native.dll`（版本/哈希写入证据头）。
3. **挂原生口径**：JVM 侧挂 `native-mem.init.gradle` 与 `native-table-module.init.gradle`（`docs/programdb/tools/`），
   不混用裸口径。
4. **跑两套件**：`:DB:test` 与 `:SoftwareModeling:test`，记录 `takes/failures/errors/skipped` 与**失败集名单**。
5. **比对锚点**：以 `M1` 动工前复跑为准；**本轮已重钉（run `51415871569` / PR #92 `7d4366ed`）**：`:DB:test` **645/0/0/30**（54 类）、`:SoftwareModeling:test` **1236/0/0/4**（140 类），失败集 **`new=0 gone=0`**，skipped 30/4 未变；增量＝PR #88 `DirectWriteMaxKeyTest` 2 + `DirectWriteMaxKeyStructureTest` 1 + PR #89 `SettingsNativeRowSwitchTest` 10。**历史 DB `643`/SM `1225` 与 DA220 `641`/`1196` 只作历史参考、不作判据**；若再变化 ⇒ 先重钉基线，再跑 `LS-5d` 的 digest。
6. **pin 语料**：npp 沿用 **v8.9.8.1**（exe 8,546,288 B / `c52c9ed2…b3cf`，DA218/DA222）；
   第二语料 **`node.exe`**（v22.24.0 win-x64，exe 87,428,936 B / `f691be79…ca825`，DA226）；
   `M1` **首步先实测** node 对四表的覆盖（表是否存在、`rows` 是否 >0），不足则如实记缺口并停（§5.3 第 7 条）。
7. **跑 `LS-5d` 取证**：四表按 §4.2 判据 1（空形状）+ 判据 2（`#0`）+ 判据 3–4（构造负载）执行；
   全分析口径读数只作抽样参考、不进判据。
8. **文档复检**：`STAGE-INDEX` §4.1 `LS-5d` 行与 §4.1 更新块、契约 §10.9 追加位置（§10.8 末尾之后）、
   `decision-log-da153-slices.md` 尾部（若已有新条目则排在其后）、`decision-log.md` 的未发号条目标段。
   DA 号在 master 发：**本片条目一律写 `DA-待发号`**（旧条目 `DA-待定-ls5d` 保留原样，不改历史正文）；
   收号自检（2026-12-23，`2dca2708`）：最大正式号 `DA236`、首个可用 `DA237`（已被两张未发号单建议
   `DA237`/`DA238` 占用），本单建议 **`DA239`**；**发号权归后续台账单**。
