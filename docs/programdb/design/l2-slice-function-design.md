# `LS-6` 片设计：Function 域（`program.database.function`）

> 依据：DA64（L2 = 业务域纵向迁移）、DA67（LS 编号与片内 `M1`/`M2`/`M3`）、DA148（`LS-6` 登记为候选，
> 且须在 `LS-7` 之前）、DA85（L2 单片入口只看「可开关回退 + 不改 `.gbf`」）、DA213 §7.1.3（`0x30`/`0x80`
> Byte 分量键序债务登记为「`LS-5c` 范围外」）、DA214/DA215（native 基线口径）、DA219（`M0` 准入补齐；
> 锚点以动工前同 run 复跑为准——现行锚点 DB `643/0/0/30`、SM `1205/0/0/3`；`d125fc99` 的 `638/6/0/30`、
> `1196/0/0/4` 是历史值，保留不覆盖、不再引用；本轮不翻任何默认）、
> DA216/DA217/DA218（`LS-8` 的 M0 形态、npp 语料 pin、整文件指纹退出判据）、
> 入口裁定 `LS5C-M1-ENTRY-ADJUDICATION.md`（sha256 `91b4c63d…b296b`）§5/§6，以及 owner 2026-12-20 的五条裁决。
> 模板口径：`docs/programdb/design/l2-slice-relocation-design.md`（`LS-8`）§1/§2/§3/§4/§5。
>
> **状态（2026-12-22 更新）：`M0` 已关账（DA219 文档面 + PR #22 开关骨架）；`M1` **已关账**
> （DA230，2026-12-22：两语料两腿逐行相等 + 六入口 oracle + 4 份 `dbdump --verify` exit 0 + ⑤ 构造负载两腿全 MATCH，
> 见 §4.1.1）；`M2` **已关账**（DA232，2026-12-22：`Function Data`/`Thunk Functions` 两 symbolID 主表接线 + 子块行键复用修复 +
> D3 三条式，见 §4.1.2）；`M3` **已关账**（DA233，2026-12-22：两语料 digest 差分对 + 跨引擎互读 + 表数对账 +
> 非退化复跑，见 §4.2.1）⇒ **全片 `M0`–`M3` 关账**；`LS-6` 已立项（`DA-待定-ls6`）、分支 `l2/function` 已登记。**
> 六条进入判据：① **已闭（DA230）**、②③ 满足、④ **已闭（契约 §10.7 于 2026-12-21 定稿）**、
> ⑤ **已闭（DA230：两语料立目 digest 对 + 标签两表/thunk 索引构造负载）**、⑥ 已落字。
> 历史口径保留：`node.exe` 的 `LS-8`/`A12` 19 表对拍（DA226）**不折算**为本片 ① 的第二语料腿——该轮 10 张索引表
> `mode=off` 只有 digest 级，**索引表无行腿证据，digest 级不等价于逐键等价**；本片已另行立目复跑。
> 本单**不改产品代码、不改 ABI、不改 `.gbf` 布局、不改任何开关默认**；`M1` 工具层落在
> `docs/programdb/tools/ls6-m1/`，产品零接线；`M2` 已产出产品接线（PR #68），`M3` 已关账（DA233）——全片 `M0`–`M3` 关账。

## 0 一句话

Function 域四表（`Function Data` / `Thunk Functions` / `Function Tags` / `Function Tag Map`）的键型全部是长键
`0x03`，两个索引兄弟是 `0x33`——**它们都落在既有存储缝（`NativeTableStorage` + `DBRecordCodec` +
`NativeIndexFieldIterator` + `FieldIndexTable.tryNativeMaintain`）的覆盖范围内**，没有新缝要开。
所以本片大概率是「**证成片**」而不是「新下沉片」；`M0` 的任务是把准入补齐（片设计、契约草案、逐表盘点、
停车条件、基线钉死步骤），并把与 `LS-3`、`LS-5c` 的边界一次写死。

三条与既有片不同的域内事实，必须在 `M1` 之前钉住：

1. **`Function Data` / `Thunk Functions` 的行键不是表分配器发的，而是 `symbolID`**（§1.2）；
   而 `Function Tags` / `Function Tag Map` 的行键来自 `Table.getKey()`。同一片内**存在两种键来源**。
2. **函数行删除由符号删除驱动**（`FunctionSymbol.delete → doRemoveFunction → table.deleteRecord`，§2.5）。
   按 owner 裁决，本片**不迁移删除级联**，只做行编解码与读路径对齐。
3. **`Function Tags` / `Function Tag Map` 在两语料里都不存在**，但它们是**落盘表**（惰性建表、当前树内没有毁表代码），
   不是「瞬态/非落盘表」——裁定与依据见 §2.4。

## 1 范围（三类清单）

### 1.1 表簇（2026-12-20 只读核对 + 既有证据）

行数取 `docs/programdb/evidence/l2-mem/20261209-n8/` 的 `-noanalysis` 基线表清单（npp `tables.txt` / shell32 `tables.txt`）。

| 表 | `ver` | 键型 | 列编码（`fields=`） | 行数 npp / shell32 | `reader` | 出处 |
|---|---:|---|---|---:|---|---|
| `Function Data` | 3 | `0x03` `LongField`（键名 `ID`） | `3,2,2,2,0,0,4` | **8,351 / 32,134** | `ok` / `ok` | `npp-n9/tables.txt:16`；`shell32-n1/tables.txt:17` |
| `Thunk Functions` | 0 | `0x03` `LongField`（键名 `ID`） | `3` | **0 / 169** | `ok` / `ok` | 同上 `:17` / `:18` |
| `Thunk Functions#0` | 0 | `0x33` `IndexField(Long,Long)` 16 B 定长 | 无列（索引 backing table） | **0（由主表 0 行推得，快照 `rows=-`）/ 未取证（快照 `rows=-`）** | `unsupported` / `unsupported`（**该快照早于 LS-4 `M1`**） | 同上 `:18` / `:19` |
| `Function Tags` | 0 | `0x03` `LongField`（键名 `ID`） | `4,4`（String,String） | **absent / absent**（惰性建表，两语料未建） | — | 无该行；schema `FunctionTagAdapterV0.java:33-35` |
| `Function Tag Map` | 0 | `0x03` `LongField`（键名 `ID`） | `3,3`（Long,Long） | **absent / absent**（惰性建表，两语料未建） | — | 无该行；schema `FunctionTagMappingAdapterV0.java:37-39` |
| `Function Tag Map#0` | 0 | `0x33` `IndexField(Long,Long)` | 无列 | **absent / absent**（随主表惰性建） | — | `FunctionTagMappingAdapterV0.java:173` |

- 两语料表数：npp **100** 张（`0x03`×49、`0x04`×4、`0x00`×1、`0x33`×37、`0x34`×8、`0x36`×1），
  shell32 **108** 张（`0x03`×53、`0x04`×4、`0x00`×1、`0x33`×41、`0x34`×8、`0x36`×1）。
  **Function 域两语料合计只出现 3 个条目**（`Function Data`、`Thunk Functions`、`Thunk Functions#0`）；
  `Function Tags` / `Function Tag Map` / `Function Tag Map#0` 一张都不存在。逐表点名与计数见盘点
  `docs/programdb/evidence/ls6-m0/20261220-inventory/report.md` §3/§4。
- **`Function Data` 没有索引兄弟**：`createTable(FUNCTIONS_TABLE_NAME, FUNCTION_SCHEMA)` 不带索引列
  （`FunctionAdapterV3.java:53`），语料清单也证实（只有一条 `Function Data` 行）。
- **`Function Tags` 没有索引兄弟**：`createTable(TABLE_NAME, V0_SCHEMA)` 不带索引列（`FunctionTagAdapterV0.java:138`）。
- 两个索引兄弟的键族都是 `0x33`（`Thunk Functions#0` 语料实测 `key=51`），**不含 Byte 分量**，
  故 DA213 §7.1.3 的 `0x30`/`0x80` 债务在本片**不触发**（§5.2 停车条件 6 仍保留为适用条件）。

### 1.2 键语义（同类清单①的硬前提）

| 表 | 行键来源 | 证据 | 后果 |
|---|---|---|---|
| `Function Data` | **`symbolID`**：`FUNCTION_SCHEMA.createRecord(symbolID)` | `FunctionAdapterV3.java:114-121`；调用方传 `symbol.getID()`（`FunctionManagerDB.java:162`、`:281`） | 不走 `Table.getKey()`/`allocKey`；键 = 函数符号 id，删除由符号删除驱动 |
| `Thunk Functions` | **`symbolID`**：`THUNK_FUNCTION_SCHEMA.createRecord(thunkFunctionId)`，调用方传 `symbol.getID()` | `ThunkFunctionAdapterV0.java:91-94`；`FunctionManagerDB.java:274` | 同上；价值列 `Linked Function ID` 存的是被引用函数**行键原值** |
| `Function Tags` | `Table.getKey()` | `FunctionTagAdapterV0.java:91` | 表分配器键，与 symbolID 无关 |
| `Function Tag Map` | `Table.getKey()` | `FunctionTagMappingAdapterV0.java:99` | 同上；`Function ID` 列存的是函数**行键原值**（= symbolID） |

> 记法：本片把「函数行键 == 该函数符号 id」记为不变量 **K1**。K1 是领域事实，不是内核可以自行推导的规则——
> 内核只能保证「给定键的字节原值往返」。任何要求内核「按符号分配/校验键」的设计都会触发 §5.2 停车条件 1。

### 1.3 manager / adapter 清单（三类清单①）

| # | 组件 | 职责（本片相关部分） | 位置 |
|---:|---|---|---|
| A1 | `FunctionManagerDB` | 函数创建/删除编排、thunk 创建、事件发出、`DbCache` 失效 | `FunctionManagerDB.java:162-167`、`:274-287`、`:384-434`、`:792-802` |
| A2 | `FunctionAdapterV3` | `Function Data` 行 CRUD（create/get/update/delete/iterate） | `FunctionAdapterV3.java:53`、`:90-91`、`:101-107`、`:114-121`、`:124-127` |
| A3 | `ThunkFunctionAdapterV0` | `Thunk Functions` 行 CRUD + 索引迭代 | `ThunkFunctionAdapterV0.java:44-45`、`:65-72`、`:81-94` |
| A4 | `FunctionTagManagerDB` | 标签增删改、事件发出、`tagCountCache` | `FunctionTagManagerDB.java:69-73`、`:121-143`、`:208`、`:287` |
| A5 | `FunctionTagAdapterV0` | `Function Tags` 惰性建表 + 行 CRUD + `dbRestored` 刷新 | `FunctionTagAdapterV0.java:37`、`:51`、`:66-141`、`:143-146` |
| A6 | `FunctionTagMappingAdapterV0` | `Function Tag Map` 惰性建表 + 行 CRUD + 索引 | `FunctionTagMappingAdapterV0.java:41`、`:55`、`:95-113`、`:171-181` |
| A7 | `FunctionSymbol` | 函数符号删除的总入口（本片**不迁**，§1.6） | `FunctionSymbol.java:92-98` |
| A8 | `FunctionDB` | 函数体/参数/标签应用等语义层（本片只登记事件面） | `FunctionDB.java:1565`、`:1596` |

### 1.4 事件 / undo 面（三类清单②）

**函数侧**（全部在 `FunctionManagerDB`）：

| # | 事件 | 触发点 | 备注 |
|---:|---|---|---|
| E1 | `ProgramEvent.FUNCTION_ADDED`（外部函数） | `:167`（`setObjChanged`，带地址与 `Function`） | 创建外部/重复外部函数后 |
| E2 | `ProgramEvent.FUNCTION_ADDED`（普通函数） | `:287` | 创建函数后 |
| E3 | `ProgramEvent.FUNCTION_CHANGED` + `FunctionChangeRecord(THUNK_CHANGED)` | `:344` | 变成 thunk 后（单发，不展开） |
| E4 | `ProgramEvent.FUNCTION_REMOVED` | `:427`（带 `body`） | 删除函数后 |
| E5 | `ProgramEvent.FUNCTION_CHANGED` + `FunctionChangeRecord(changeType)` | `:792`（`functionChanged`），thunk 逐条 `:799` | `FunctionChangeType` 八值：`PURGE_CHANGED` / `INLINE_CHANGED` / `NO_RETURN_CHANGED` / `CALL_FIXUP_CHANGED` / `RETURN_TYPE_CHANGED` / `PARAMETERS_CHANGED` / `THUNK_CHANGED` / `UNSPECIFIED`（`FunctionChangeRecord.java:24-33`） |
| E6 | `ProgramEvent.FUNCTION_BODY_CHANGED` | `:950` | 函数体变化后 |

**标签侧**：

| # | 事件 | 触发点 |
|---:|---|---|
| E7 | `ProgramEvent.FUNCTION_TAG_CREATED` | `FunctionTagManagerDB.java:134` |
| E8 | `ProgramEvent.FUNCTION_TAG_CHANGED`（带 old/new） | `FunctionTagManagerDB.java:208` |
| E9 | `ProgramEvent.FUNCTION_TAG_DELETED` | `FunctionTagManagerDB.java:287` |
| E10 | `ProgramEvent.FUNCTION_TAG_APPLIED` | `FunctionDB.java:1565` |
| E11 | `ProgramEvent.FUNCTION_TAG_UNAPPLIED` | `FunctionDB.java:1596` |

事件类型定义：`ProgramEvent.java:122-126`。

**裁定（沿用 a/b/c 与 `LS-8` 先例）**：本片 `M2` **只下沉行写，事件仍由壳侧发出**；这是与契约 §10 共同不变量 2
（DA174 订正后「事件产生/类型/顺序/参数归 Rust」）的**同一已知偏差**，登记后留待 T2 统一收口，不新增第三种做法。

**undo/redo**：`Function Data` / `Thunk Functions` 的行写与删除都在调用方事务内；`M2` 必须用 DA214 的 **strict 形态**
（undo 与 redo 之间不读中间态）验证 `Table`/索引句柄跨 undo/redo 仍可用。

### 1.5 记录编码面（三类清单③）

| 表 | 列 | 编码要点 |
|---|---|---|
| `Function Data` | `Return DataType ID`(long) / `StackPurge`(int) / `StackReturnOffset`(int) / `StackLocalSize`(int) / `Flags`(byte) / `Calling Convention ID`(byte) / `Return Storage`(String) | `Fields` 位域：bit0 varargs、bit1 inline、bit2 no-return、bit3 custom storage、bit4-6 signature source（`FunctionAdapter.java:45-51`、`:98-104`）；`Calling Convention ID` 是**跨表引用列**（指向 `Calling Conventions` 行键，归 `LS-5c`），本片只保证原值往返 |
| `Thunk Functions` | `Linked Function ID`(long) | 被引用函数的**行键原值**（= 其 symbolID）；不解析、不反查 |
| `Function Tags` | `Tag`(String) / `Comment`(String) | 原值往返，不规范化 |
| `Function Tag Map` | `Function ID`(long) / `Tag ID`(long) | 两个都是**他表行键原值**；不校验存在性（与 §10.7 不变量第 2 条同口径） |

`Address` / `DataType` 对象**不进** `db.Record`（`Function Data` 无 `Address` 列；函数入口地址由 `Symbols` 承担，归 `LS-3`）。

### 1.6 非目标（「不含」栏）

**本片不含（出片）**：

1. **删除级联迁移（owner 裁决 3）**：`FunctionSymbol.delete → FunctionManagerDB.doRemoveFunction → adapter.removeFunctionRecord`
   的**编排**（含 thunk 行清理、标签映射清理、参数清理、`namespaceMgr.removeBody`、事件顺序）**留 Java**，本片不迁。
   `LS-6` 只做「行编解码 + 读路径对齐」；`table.deleteRecord` 的行级原语属既有存储缝，`M2` 只验证**行级**删除 +
   undo/redo 可读，**不验证**「符号没了、函数行还在」这类跨域事务可见性（归 `LS-3`，见 §2.5）。
2. **与 `LS-3` 重叠的表**：`Symbols` / `Label History` / `Range Map - SCOPE ADDRESSES` / `Variable Storage` / `Equates`
   / `Equate References` 归 `LS-3`，不在本片（`STAGE-INDEX.md:204`）。
3. **`LS-5c` 三表**：`Function Definitions` / `Function Parameters` / `Calling Conventions` 归 `LS-5c`（已关账 DA213）；
   本片只在需要时**读**它们的行键，不写、不迁。
4. **函数体与地址**：函数体的反汇编/`Listing` 归 `LS-2`；函数入口地址的编码归 `LS-4`/`LS-3`。
5. **参数/局部变量语义**：`Variable Storage`、`ParameterDB`、`FunctionVariables` 的语义与缓存不在本片。
6. **标签 UI/缓存语义**：`FunctionTagManagerDB` 的 `tagCountCache`、`DbCache<FunctionTagDB>` 失效策略、标签颜色/属性
   只登记不改；`FunctionTagFieldLocation` 的显示层出片。
7. **V0–V2 升级路径**：`FunctionAdapterV0/V1/V2`、`findReadOnlyAdapter`、`upgrade`（`FunctionAdapter.java:106-140`）留 Java。
8. **`.gbf` 布局、schema 版本、列序、`GN_ABI_VERSION`、任何开关默认值**。
9. **merge/diff**：`FunctionTagMerger`、`FunctionTagListingMerger` 等合并语义出片。

## 2 现状与入口条件

### 2.1 六条判据现状（`STAGE-INDEX.md` §3）

| # | 判据 | 现状 | 判定 | 依据 |
|---|---|---|---|---|
| ① | 存储侧先就位 + 差分/一致性证据 | 主表两语料 `reader=ok`、行数 8,351/64,891；**已按本片立目复跑**（2026-12-22，DA230：npp/node 两语料两腿 trace 33,414/33,414、259,574/259,574，比较行 33,412/33,412、259,572/259,572 全 `MATCH`，`oracle MATCH digests=1`，4 份 `dbdump --verify` exit 0） | **已闭（2026-12-22，DA230）** | §2.2；§4.1.1；盘点 §3/§4 |
| ② | `L1′` 删除前提（可开关回退、不改 `.gbf`） | 可开关回退；全局三开关已具备；本片不改 `.gbf` | **满足** | DA85；`NativeTableStorage.java:516-519` |
| ③ | 门禁有结论（G6 回归护栏） | G6 沿用 DA65 PASS；锚点以动工前同 run 复跑为准（现行锚点 DB `643/0/0/30`、SM `1205/0/0/3`；`d125fc99` 的 `638/6/0/30`/`1196/0/0/4` 为历史值，不再引用） | **满足** | DA65、DA214、DA215、DA219、DA220、DA232 |
| ④ | 片内三类清单齐备 | ① 本文件 §1.3、② §1.4、③ §1.5 **已落盘**；契约 §10.7 已于 2026-12-21 **定稿**（去「草案」、补索引表逐键证据要求） | **满足（2026-12-21 定稿）** | 本文件；契约 §10.7 |
| ⑤ | 大语料判据可用（两语料、确定性/顺序敏感可分、n≥8 容忍） | `Function Data` 两语料均有行（8,351 / 64,891）；`Thunk Functions` 两语料 0 行按 **EMPTY**（不作行等价）；`Function Tags`/`Function Tag Map` 两语料 **absent** ⇒ 已由**构造负载**背（2026-12-22，DA230：负载后 `Function Tags` 2、`Function Tag Map` 3、`Function Tag Map#0` 3、`Thunk Functions#0` 1，四项两腿全 `MATCH`） | **已闭（2026-12-22，DA230）** | §2.2、§4.1.1、§4.2 |
| ⑥ | 回滚与停车条件写明 | 本文件 §5.2/§5.3 数值化 | **满足（本单落字）** | 本文件 |

> 与 DA148 的差异：DA148 只写「① 部分 … ④ 部分 … ⑤ 部分 … ⑥ 部分」。本单不改变判据口径，只把**每一条的
> 具体缺口与证据指针**写清；④ 的三类清单已齐，剩下的只是契约草案定稿，故记「部分闭」。

### 2.2 前置 ① 与 ⑤ 的真实缺口

| 缺口 | 事实 | 出处 |
|---|---|---|
| G1：无 `LS-6` 立目的 digest 差分对 | 既有 `evidence/l2-mem/20261209-n8/*/summary.txt` 只覆盖 `ADDRESS MAP` / `File Bytes` 两张表（`tables=2`），**不含 Function 域**；`Function Data` 唯一的 digest 证据是全分析库 9,423 行（Java=Rust，`keyfnv=85e5d615f7c91aae` / `bodyfnv=e4d32a3c767b325d`），语料口径与 `-noanalysis`（8,351 行）不同、且不是 `LS-6` 立目 | `npp-n9/summary.txt:3-6`；`evidence/l1-tables/20261208-0224-table-report-scale/analysis.md:28` |
| G2：`Thunk Functions#0` 证据过期 | 两语料清单都是 `key=51` + `reader=unsupported` + `rows=-`，该快照早于 LS-4 `M1`（`reader_can_open` 改由 `key_shape` 判定） | `npp-n9/tables.txt:18`；`shell32-n1/tables.txt:19` |
| G3：npp 侧 `Thunk Functions` 零行 | 主表 `root=-1`、`rows=0`，索引兄弟 `root=-1`；零行不能证明行编解码 | `npp-n9/tables.txt:17-18` |
| G4：第二语料 pin | 原 shell32 只记 `bytes=8306176`、版本与 sha256 未 pin（`A12`，DA210 搁置）；**已由 `node.exe` 替代并 pin（DA226：zip 35,732,120 B / `4263b6f7…e3366`，exe 87,428,936 B / `f691be79…ca825`，与官方 `SHASUMS256.txt` 一致）** | `shell32-n1/summary.txt:1`；DA210；DA226 |
| G5：标签两表两语料 absent | `Function Tags` / `Function Tag Map` 在 npp/shell32 清单里都不存在（惰性建表），行等价只能靠构造负载 | 盘点 §4；§2.4 |

⇒ ① **仍判未闭**：npp 单侧可先做预演（`Function Data` 8,351 行是主锚点），但**不得关账**；
第二语料（`node.exe`）未按本片立目取证时只能记「未取证」，与 `LS-8` 现状同形。

> **2026-12-20 DA222 回填（npp 腿闭、① 整条仍未闭）**：在 npp v8.9.8.1（exe 8,546,288 B /
> `c52c9ed2…b3cf`，与 DA218 pin 一致）上跑 `LS-6` 立目的逐表差分对——CI run `50604385648` **PASS**、
> pair 退出码 **0**、artifact `ls6-npp-pair` **10,752,001 B**：
> - `Function Data`：两腿（Java / native）各 **8,351 行**，`keyfnv=34bf8c80711cc210`、
>   `bodyfnv=c4853941df22c443` 两侧相同，逐行 `compared=8351` / **`diffs=0`**；`dbdump --verify` **PASS**。
> - `Thunk Functions` / `Thunk Functions#0`：两腿各 **0 行**（**EMPTY**，按契约 §10.7 证据口径第 2 条
>   只验空表形状，不作行等价证据）。
> - `Function Tags` / `Function Tag Map` / `Function Tag Map#0`：两腿均 **absent**（§2.4 的惰性建表未触发）。
> - SUMMARY：`tables=6 match=1 empty=2 absent=3 diff=0 presence_diff=0 no_leg=0`；
>   产物 `.gbf` 20,250,624 B / `c0b9e2ed…d95f`。
>
> 缺口对账：**G1 只在 npp 侧关闭**（shell32 仍无 `LS-6` 立目 digest 对）、**G2 关闭**（`Thunk Functions#0`
> 已按 `0x33` 复跑，0 行 EMPTY）；**G3 保持**（npp 零行，不作行等价证据）、**G4 保持**（shell32 未 pin）、
> **G5 保持**（标签两表 absent，待构造负载）。⇒ ① **只闭 npp 腿，整条仍判未闭**；`LS-6` 不立项、`M1` 不开工。

> **2026-12-21 DA226 回填（第二语料换为 `node.exe`）**：`LS-8` 的 `A12` 线以 Node.js v22.24.0 win-x64 的
> `node.exe` 替代 shell32 作第二语料（run `50663181408` success、artifact `a12-digest-pair` 3,429,490 B）：
> 19 表全 MATCH（`rows_compared=173323`、`row_diffs=0`、`RESULT: PASS`），其中 `Function Data` **64,891** 行；
> `dbdump --verify` **25 PASS / 0 FAIL**。**该轮是读路径对，且不是 `LS-6` 立目复跑** ⇒ G4 由「shell32 未 pin」
> 改记为「第二语料＝`node.exe`，待本片立目复跑」；**① 判定不变**（上面 G1–G5 与 DA222 段保留为历史）。

> **2026-12-21 裁定（① 不折算，owner）：`LS-8`/`A12` 的 `node.exe` 19 表对拍不得作为 `LS-6` ①
> 的第二语料腿，必须本片立目复跑。** 依据：该轮行腿只覆盖 9 张长键表，**10 张索引表 `mode=off`
> 只有 digest 级**（DA226 §一），而本片 ① 的判据恰恰落在 `Thunk Functions#0` 这类**索引入口**上——
> **索引表无行腿证据，digest 级不等价于逐键等价**。复跑口径：主表 `TableDigest.java`、索引兄弟
> `TableRawDigest.java -StoredKeys`、同库两腿 `dbdump --verify`（工具 `docs/programdb/tools/ls6-m1/`）。
> 复跑前 ① 判未闭、`M1` 不得关账；**不再保留「能否折算」的口子**，后续任何「折算」提案须另立单重裁。

> **2026-12-21 落字（⑤ 的构造负载口径）**：npp `Thunk Functions` 0 行按 **EMPTY** 处理——只证空表形状
> （`ver=0`、`root=-1`、`rows=0`），**不作行等价证据**；`Function Tags` / `Function Tag Map` 两语料
> **absent**，absent 只证「不存在」，行等价必须由**构造负载**背：`DBHandle.saveAs` 落盘 → 双腿
> `TableDigest.java`（主表）/ `TableRawDigest.java -StoredKeys`（`Function Tag Map#0`）→ `dbdump --verify`。
> ⑤ 的闭条件 = 「两语料立目 digest 对」+「标签两表构造负载腿」，缺一不闭。


### 2.3 ① 未闭时能做什么、必须等什么

| 里程碑（DA67 口径） | ① 未闭时能否开工 | 硬依赖 | 说明 |
|---|---|---|---|
| `M0` 盘点 / 设计 / 契约定稿 | **已完成**（DA219；§10.7 于 2026-12-21 定稿） | 无（只读代码与既有证据） | 本文件 + 盘点 + 定稿 §10.7 + 停车条件；不改存储路径 |
| `M1-A` 工具层（产品零接线） | **可以**（2026-12-21 批准） | 无（只写取证脚本与只读探针） | `docs/programdb/tools/ls6-m1/`；只出工具，不出证据、不关账、不接线产品 |
| `M1` 只读路径（npp 单语料预演） | **已由 DA222 完成**（8,351 行 MATCH、`diffs=0`），不能关账 | npp 语料 pin（v8.9.8.1）+ `dbdump` + JDK 25 | 只写「npp 已判」，不得推及第二语料（`node.exe`，DA226）；`M1` 关账仍要求两语料 |
| `M1` 关账（双语料） | **不可以** | ① 双语料**立目**闭（第二语料必须复跑，**不折算**）+ ⑤ 构造负载 | 判据 ⑤ 的双语料口径 |
| `M2` 写路径（行级） | **不可以** | ① 闭 + `M1` 关账 | 写后读回必须在与判据同口径的语料上判；删除只做**行级**（§1.6） |
| `M3` 出口取证 | **不可以** | `M2` 关账 + 第二语料（`node.exe`）基线库（`A12`，DA226） | 出口含两语料 digest 差分对与构造负载；基线库不存在即无法出数 |

一句话：**`M0` 已关、`M1-A` 只做工具、`M1` 的 npp 预演已由 DA222 出数，`M1` 关账与 `M2`/`M3` 必须等 ①**。
任何「`M1` 已合入」都不得替代 ① 或记为该片完成（`STAGE-INDEX.md:121-122`）。

> **2026-12-22 DA230 回填：① ⑤ 已闭、`M1` 已关账**（两语料立目复跑两腿逐行 `MATCH`、六入口 `RESULT: PASS`、
> 4 份 `dbdump --verify` exit 0、⑤ 构造负载四项两腿全 `MATCH`；计数口径「native 腿归因、java 腿结构性 0」见 DA230 §一）。
> 本节准入判断保留为历史，`M2` 的硬依赖已满足、但 `M2` 尚未开工。

### 2.4 裁定：`Function Tags` / `Function Tag Map` 留在本片（owner 裁决 4）

**裁定：留在本片；但它们不是「瞬态/非落盘表」，而是「惰性建表、建后落盘」的普通长键表。**

依据（只读核对，逐条给位置）：

1. **惰性建表**：两适配器构造时 `dbHandle.getTable(...)` 拿不到就 `return`（不建表），首次写入时
   `getTable()` 才 `dbHandle.createTable(...)`（`FunctionTagAdapterV0.java:53-62`、`:136-141`；
   `FunctionTagMappingAdapterV0.java:57-66`、`:171-176`）。
2. **建后落盘**：`createTable` 写的是 `DBHandle` 的表目录与 `.gbf`，与任何其他表同构；两语料里没有这两张表，
   只是因为这两个工程从未创建过函数标签（不是表被销毁）。
3. **「destroyed when possible」在当前树内没有实现**：适配器注释写了「created only when necessary, and destroyed
   when possible」（`FunctionTagAdapterV0.java:44-51`、`FunctionTagMappingAdapterV0.java:48-55`），但全仓核对
   **没有任何一处删除这两张表**：`FunctionTagAdapter` / `FunctionTagMappingAdapter` 没有 `deleteTable`，
   `FunctionTagManagerDB` 只做缓存 `cache.delete(...)`（`:285`），`FunctionTagMappingAdapterV0` 的
   `tableDeleted/dbClosed` 是空实现（`:183-194`）；全仓 `deleteTable` 调用点里没有 `"Function Tags"` / `"Function Tag Map"`。
4. **「瞬态」指的是句柄生命周期，不是存储生命周期**：`Table` 对象可能因 `dbRestored` 失效，故适配器监听
   `DBHandle` 并在 `dbRestored` 时重取 `table`（`FunctionTagAdapterV0.java:143-146`；
   `FunctionTagMappingAdapterV0.java:178-181`）。这是**句柄刷新**问题，不是「不落盘」。

⇒ 结论：两张表**按普通长键表对待**，落进 `NativeTableStorage` 覆盖范围；`M1`/`M3` 的行等价只能靠**构造负载**
（先把表建出来再写行），零行/缺表只验「不存在或空表形状」。若 `M1` 实测发现「毁表」路径确实存在（例如某个
merge/restore 分支删表），按 §5.2 停车条件 2 立即停并重裁，不擅自扩面。

### 2.5 与 `LS-3` 的边界（owner 裁决 3）

| 面 | 归属 | 边界写法 |
|---|---|---|
| 函数行键 = `symbolID`（K1） | 领域事实，两片共享 | `LS-3` 拥有符号 id 的分配与回收；`LS-6` 只按「给定键的字节原值」读写行 |
| 符号删除 → 函数行删除 | **`LS-3` 的 `Symbols` 删除 + Java 侧的 `FunctionSymbol.delete` 编排** | `LS-6` **不迁编排**、不定义事务可见性口径；`M2` 只验行级 `deleteRecord` + undo/redo 可读 |
| `Function Data` 行删除的存储原语（`table.deleteRecord`） | 既有存储缝（`Table.java:1748-1765`、`:1809`） | 可用，但**不把「级联顺序等价」写进本片出口判据** |
| 函数入口地址 / 函数体 | `LS-3`（`Symbols`）/ `LS-2`（`Listing`） | 本片不读、不写 |

**明确不做**：不在本片新增「符号与函数行同事务」的断言；不在本片修 `LS-3` 的删除级联缺陷。
若后续要求「跨域删除可见性」等价，另立单元（不得夹带）。

### 2.6 与 `LS-5c` 的边界

- `Function Data.Calling Convention ID` 是**跨表引用列**，被引用方 `Calling Conventions` 归 `LS-5c`（已关账 DA213，
  且其键是 `0x00` ByteField）。本片**只存原值、不解析**：`0x00` → `__stdcall` 之类的规范化仍在
  `CallingConventionDBAdapterV0`（`LS-5c` §10.5 范围第 3 条）。
- 构造负载若要造「有调用约定的函数行」，应直接写 `Calling Convention ID` 的字节原值，**不得**依赖 `LS-5c` 的 adapter 语义。
- 两片不共享开关：`LS-5c` 用 `ghidra.db.nativeDataTypeSignatureRowCodec.enabled`，本片用
  `ghidra.db.nativeFunctionRowCodec.enabled`（§3.8），互不牵连。

## 3 设计

### 3.1 表 schema 与键形状

`Function Data`（`FunctionAdapter.java:55-59`，`version=3`、键名 `ID`）：

| # | 列名 | Field | 宽度 | 语义要点 |
|---:|---|---|---|---|
| 0 | `Return DataType ID` | `LongField` | 8 B | 返回类型 `datatype_id`（原值；解析归 DataType 域） |
| 1 | `StackPurge` | `IntField` | 4 B | `Function.UNKNOWN_STACK_DEPTH_CHANGE` 等 |
| 2 | `StackReturnOffset` | `IntField` | 4 B | |
| 3 | `StackLocalSize` | `IntField` | 4 B | |
| 4 | `Flags` | `ByteField` | 1 B | 位域见 §1.5 |
| 5 | `Calling Convention ID` | `ByteField` | 1 B | `Calling Conventions` 行键原值（`LS-5c`） |
| 6 | `Return Storage` | `StringField` | 变长，可 null | V3 新增列 |

`Thunk Functions`（`ThunkFunctionAdapter.java:34-35`，`version=0`、键名 `ID`）：列 0 `Linked Function ID` `LongField`。

`Function Tags`（`FunctionTagAdapterV0.java:33-35`，`version=0`、键名 `ID`）：列 0 `Tag` `StringField`、列 1 `Comment` `StringField`。

`Function Tag Map`（`FunctionTagMappingAdapterV0.java:37-39`，`version=0`、键名 `ID`）：列 0 `Function ID` `LongField`、
列 1 `Tag ID` `LongField`；索引列 0 → `Function Tag Map#0`（`:173`）。

键形状：

| 对象 | 键型 | 形状 | Rust 声明 | 状态 |
|---|---|---|---|---|
| 四张主表 | `0x03` `LongField` | 8 B 有符号 | `KeyOrder::for_key_type(0x03)` = `[(8,true)]`（`native/ghidra-native/src/db/table.rs:104-108`） | 代码已读；`0x03` 已有 Java↔Rust 摘要相等证据（`Function Data` 9,423 行） |
| `Thunk Functions#0` / `Function Tag Map#0` | `0x33` `IndexField(Long,Long)` | 16 B 定长（8+8，两段有符号） | `table.rs:109-113` | 代码已读；`0x33` 有 LS-4/`LS-8` 证据，但 `Thunk Functions#0` 本域**未取证** |

### 3.2 复用哪条既有缝（不新增）

| 面 | 现成缝 | 判定 | 依据 |
|---|---|---|---|
| 主表行读 | `NativeTableStorage` + `DBRecordCodec`（长键 + 列类型 0..7 白名单 + 稀疏列 <128） | **复用**；四表列型 `3,2,2,2,0,0,4` / `3` / `4,4` / `3,3` 全在白名单内 | `NativeTableStorage.java:613-618`；`DBRecordCodec.java:242-268` |
| 主表行写 | `NativeTableStorage.put`（body 仍由 Java `DBRecordCodec` 编） | **复用** | `NativeTableStorage.java:546-549` |
| 主表行删 | `Table.deleteRecord` → `deleteNativeRecord` → `storage.delete` | **复用**（行级；不做级联编排） | `Table.java:1748-1765`、`:1809-1836` |
| 键分配 | `Table.getKey()` → `allocKey()`（**仅标签两表用**；函数两表用 symbolID） | **复用**，且不得给函数两表引入分配器 | `Table.java:1011-1036`；`NativeTableStorage.java:1076-1089` |
| 索引读 | `NativeIndexFieldIterator`（`ghidra.db.nativeL2IndexRow.enabled`，默认 true，DA158） | **复用**；`0x33` 在支持族内，有界前向可用 | `db/NativeIndexFieldIterator.java:53`、`:74`；`FieldIndexTable.java:437-455` |
| 索引维护写 | `FieldIndexTable.tryNativeMaintain` → `NativeFieldKeyTable.put/delete`（空体索引项） | **复用**；`0x33` 已 routed | `FieldIndexTable.java:310-355` |
| `fieldkey` 定宽键缝（`gn_table_put_fieldkey` / `FkMode::FixedVar`） | `LS-3` / `LS-5c` `M1` | **不用**：本片四表全是 `0x03` 长键 + `0x33` 索引，不碰单字节键 | `LS-5c` §7.1.1 |
| 原始键遍历（`gn_table_raw_iter_*`、`TableRawDigest.java`） | `LS-4` `M1`/`M2` | **只用于取证**，不进产品路径 | 契约 §10.1 第 6/7 条 |

即：**`M1`/`M2` 在存储层面没有新缝要开**。若实测出现不等价，那是缺陷或边界问题（§5.1 风险 4），不是缺能力。

### 3.3 读路径接点

| 入口 | 走向 | 位置 |
|---|---|---|
| `FunctionManagerDB.getFunction(long)` / `getFunctionAt` | `DbCache` → `FunctionFactory.instantiate` → `adapter.getFunctionRecord(key)` | `FunctionManagerDB.java:1318`；`:1313-1324` |
| 全表遍历 | `adapter.iterateFunctionRecords()` → `table.iterator()` | `FunctionAdapterV3.java:124-127` |
| `getFunctionCount()` | `adapter.getRecordCount()` → `table.getRecordCount()` | `FunctionManagerDB.java:356-358` |
| thunk 按被引用函数查 | `table.indexIterator(LINKED_FUNCTION_ID_COL, field, field, true)` | `ThunkFunctionAdapterV0.java:70-73` |
| 标签映射按函数查 | `table.indexIterator(V0_FUNCTION_ID_COL, value, value, true)` | `FunctionTagMappingAdapterV0.java:80-92` |
| 标签全表 | `table.iterator()`（`table==null` 时返回 `EmptyRecordIterator`） | `FunctionTagAdapterV0.java:107-113` |

读路径的域内特征：**函数域的主读入口都按行键点查或全表扫，不按二级索引扫函数行**；唯一走索引的是
thunk 反查与标签映射反查，两者都是 `0x33` 有界前向（`atStart=true`），不涉及 `before=false` 的反向起点。

### 3.4 写路径接点

| 写点 | 走向 | 位置 |
|---|---|---|
| 创建函数行 | `createFunctionRecord(symbolID, …)` → `createRecord` → `putRecord` | `FunctionAdapterV3.java:114-121` |
| 更新函数行 | `updateFunctionRecord(rec)` → `table.putRecord` | `FunctionAdapterV3.java:101-107` |
| 删除函数行 | `removeFunctionRecord(key)` → `table.deleteRecord` | `FunctionAdapterV3.java:90-91`（**调用方是 `doRemoveFunction`，编排不迁**） |
| 创建/删除 thunk 行 | `createThunkRecord` / `removeThunkRecord` / `updateThunkRecord` | `ThunkFunctionAdapterV0.java:81-94` |
| 标签增删改 | `createTagRecord` / `removeTagRecord` / `updateRecord` | `FunctionTagAdapterV0.java:84-105`、`:131-134` |
| 标签映射增删 | `createFunctionTagRecord` / `removeFunctionTagRecord`（两个重载） | `FunctionTagMappingAdapterV0.java:96-105`、`:107-113`、`:119-137` |

### 3.5 索引维护写

- `Thunk Functions#0`：建表时声明索引列 0（`ThunkFunctionAdapterV0.java:44-45`）。写 thunk 行时由
  `Table.putRecord` 的索引维护路径落空体索引项；**开关门控与主表同源**（`FieldIndexTable.java:310-334`）。
- `Function Tag Map#0`：建表时声明索引列 0（`FunctionTagMappingAdapterV0.java:173`）。同上。
- `Function Data` / `Function Tags` **无索引兄弟**，不产生索引维护写。

风险：主表行写与索引项写**不同源**（前者 `NativeTableStorage.put`，后者 `tryNativeMaintain` 的空体路径），
任一侧失败只记计数并回退该条（`FieldIndexTable.java:310-330`）。`M2` 必须断言「索引行数 == 主表行数」且
`fallbackWarnings=0`，否则不能宣称写路径等价（同 `LS-8` §5.1 风险 4）。

> **订正（2026-12-22，`M2` 准入裁定）**：上一句的 `fallbackWarnings=0` **只对 native 腿成立**。按 `DA230` §一.1，
> java 腿没有 `NativeIndexFieldIterator`，其 `fallbackWarnings=0` 是结构性空真值，**不作证据、不算失败**；
> `M2` 报告按此口径复述，不把 java 腿的 0 当断言。正文其余不动；`maintenanceWrites`/`fallbackWarnings`
> 仍属 `db` 层全局量，**只读、不按域归因、不互相折抵**。

### 3.6 事件与事务（沿用先例）

- 行写下沉、**事件留壳**（§1.4 裁定）；事件类型、顺序、参数在本片不改。
- `M2` 的事务形态：所有写点在 `lock.write()` 内（`FunctionManagerDB.java:162` 附近、`FunctionTagManagerDB.java:123`），
  `putRecord`/`deleteRecord` 与索引维护同属调用方事务。
- undo/redo：`M2` 用 strict 形态（undo 与 redo 之间不读）验证行与索引句柄；DA214 的 `releaseNativeHandles` 是前置。

### 3.7 ABI 与 `GN_ABI_VERSION`

- **不新增导出、不改任何既有签名**：读用 `gn_table_open/get/iter_*`、`gn_table_raw_iter_*`；
  写用 `gn_table_put`、`gn_table_alloc_key`、表删除入口；索引维护用既有空体索引项路径。
- `GN_ABI_VERSION` **保持 `0x0001_0006`**（DA208/DA209/DA212 现状；`0x0001_0007` 是 T2 冻结点，不是现值）。
- 不改 `.gbf` 字节布局（契约 §10 共同不变量 1）；回退面是**行级开关**（`nativeFunctionRowCodec` / `nativeL2IndexRow`）——
  C7 已删 Java 内存 runtime，`ghidra.db.nativeMem.enabled=false` 在构造期直接抛 `T1: compatibility mode removed`
  （`MemoryMapDBBase.java:258-263`；`DA226` §一.2），所以「关全部 native 开关后由纯 Java 引擎直接打开」不再是可执行口径
  （2026-12-22 订正）。回退后行仍由同一内核存储 + Java 解码，`M3` 判据 3 要求读回逐字节同。
- 若 `M1`/`M2` 实测需要新导出或新键形状语义 → 触发 §5.2 停车条件 1/2，**不得**顺手扩面。

### 3.8 开关命名、默认值与骨架落点

- **名字（owner 裁决 5）**：`ghidra.db.nativeFunctionRowCodec.enabled`，**默认 `false`**。
- 语义：与 `LS-8` 的 `ghidra.db.nativeRelocationRowCodec.enabled`、`LS-5c` 的
  `ghidra.db.nativeDataTypeSignatureRowCodec.enabled` 同形——**域分类/取证门，不是第二存储路径选择器**。
  单独开它零行为变化；真正走内核仍要全局三开关同开（`NativeTableStorage.java:516-519`；DA215 §一.1）。
- **骨架已落**（PR #22，`0e1ad113`；`FunctionNativeRowSwitch` + `FunctionNativeRowSwitchTest`，产品零调用点）：
  落地形态只有 `ENABLED_PROP` 与 `isEnabled()`（默认 `false`、trim 后解析、非布尔值按 `false`），单测 4 例。
  **设计原列的 `forSchema(Schema)` 精确认表未随该 PR 落地**（代码内无该方法），属 M0 的规格/实现差额，
  本订正单只登记、不补实现；若 `M2` 需要 `forSchema`，按 §5.2 停车条件另立单，不夹带。
- 骨架（后续 `M2` 若需补 `forSchema`）应照 `RelocationNativeRowSwitch` / `DataTypeSignatureNativeRowSwitch`：
  1. `isEnabled()` 读属性，默认 `false`（已落）；
  2. `forSchema(Schema)` 精确认表：`Function Data` 按「键名 `ID` + 7 列
     `[Long,Int,Int,Int,Byte,Byte,String]` + 列名序列」匹配；`Thunk Functions` 按「键名 `ID` + 1 列 `Long` +
     列名 `Linked Function ID`」匹配；`Function Tags` 按「`ID` + `[String,String]` + `[Tag,Comment]`」；
     `Function Tag Map` 按「`ID` + `[Long,Long]` + `[Function ID,Tag ID]`」；
  3. **零产品调用点**：M0 只交付分类器与单测（正/反例、默认关、不依赖 DLL）；
  4. 翻默认**另立单**（DA215：本轮不翻任何默认）。

## 4 里程碑 `M0`–`M3`

### 4.1 阶段、交付物与依赖

| 阶段 | 内容 | 交付物 | 依赖 | 状态 |
|---|---|---|---|---|
| `M0` | 准入补齐：四表盘点（§1）、六条判据现状（§2.1）、边界裁定（§2.4/§2.5/§2.6）、停车与回滚（§5）、契约 §10.7 草案、开关骨架设计（§3.8）、基线钉死步骤（§6.2） | ① 本文件；② 盘点 `evidence/ls6-m0/20261220-inventory/report.md`；③ 契约 §10.7 草案；④ `STAGE-INDEX` 与 DA 回填；⑤ 开关骨架（**待批次 2 合并后落**） | 无（只读） | **已完成（docs-only 2026-12-20，DA219；开关骨架 PR #22 已落）** |
| `M1-A` | 工具层（产品零接线）：`run-ls6-function-pair.sh` 两腿编排（trace → 索引 oracle → 主表 digest → `dbdump --verify` → trace/oracle 比对）+ `FunctionReadTrace.java` 覆盖 §3.3 六个读入口；只做 `bash -n` / `py_compile` 级静态校验 | `docs/programdb/tools/ls6-m1/` 下的脚本、探针与 README | 无（不跑语料；不接线产品） | **已完成（2026-12-21，`DA-待定-ls6`；未跑语料）** |
| `M1` | 只读路径取证：npp 先跑 `dbdump --digest Function Data` vs Java `TableDigest.java`；`Thunk Functions` 空表形状 + 索引兄弟 `TableRawDigest.java -StoredKeys` 复跑；`Function Tags`/`Function Tag Map` 构造负载建表后读回 | 每语料/每腿 `verify.txt`、`rawkey-oracle.txt`、`read-trace.txt`、`report.md` | ① 双语料**立目**闭（第二语料不折算）；语料 pin；`dbdump`；JDK 25 | **已关账（DA230，2026-12-22）**：两语料两腿 trace 33,414/33,414、259,574/259,574，比较行 33,412/33,412、259,572/259,572 全 `MATCH`；六入口 `RESULT: PASS`（npp `count=8351` / node `count=64891`）；4 份 `dbdump --verify` exit 0；⑤ 构造负载四项两腿全 `MATCH`，详见 §4.1.1 |
| `M2` | 写路径取证（**行级**）：构造负载双腿（`Flags` 八位组合、`Return Storage` null/非 null、`Calling Convention ID` 0/2/255、thunk 正反向、标签+映射增删）、索引维护写、跨引擎互读、undo/redo strict | `store-manifest.json`、`source-hashes.json`、`wiring-counts.txt`、`report.md` | `M1` 关账 | **已关账（DA232，2026-12-22）**：只接 `Function Data`/`Thunk Functions` 两 symbolID 主表（标签两表未接，D1 另单；`forSchema` 未碰，D6）；D3 三条式两语料全 `MATCH`（`Function Data` 8,359/64,899），native 腿 `rowWrites=29 rowReads=20 nativeDecodes=20 javaDecodes=0 writeRefused=0 deleteRefused=0`、`fallbackWarnings=0`、`unsupportedIterators=1`、`thunk_main=1 thunk_index=1`、8 次 verify exit 0；子块行键复用修复（PR #70）见 §4.1.2 |
| `M3` | 出口取证：两语料 + 构造负载 digest 差分对、无 JVM 读回、非退化基线复跑 | `evidence/ls6-m0/<YYYYMMDD>-m3/` 全量判据产物 | `M2` 关账 + 第二语料（`node.exe`）基线库（`A12`，DA226） | **已关账（DA233，2026-12-22）**：PR #72 `b9b65c0e`（4 文件 +1041/−17，取证工具 + 设计订正）、PR #73 `38e38761`（2 文件 +171/−12，payload 返回类型 + 锚点/skip 名单）；取真跑 run `51064354380` 两语料 `MASKED-IDENTICAL`（npp `tables=100 compared=74` / node `tables=114 compared=88`，`diffRows=12 maskedRows=12 lenDiff=0`），`main-digest`/`index-digest`/`payload` 全 MATCH（`Function Data` 8,359/64,899），`table-count MATCH` 且逐表 oracle == `--list`，8 次 verify exit 0，nondegrade `:DB:test 643/0/0/30`、`:SoftwareModeling:test 1210/0/0/4`、`new=0 gone=0`，详见 §4.2.1 |

### 4.1.1 `M1` 结果（2026-12-22，DA230，已关账）

两语料两腿取证跑在 PR #50–#63 之后的 `master` `cbda4fe8`；证据只在 artifact `ls6-m1-pair` / `ls6-m1-payload`，未入仓。

| 项 | npp | node（`node.exe`） |
|---|---|---|
| trace 行数（两腿） | 33,414 / 33,414 | 259,574 / 259,574 |
| 比较行（两腿） | 33,412 / 33,412 | 259,572 / 259,572 |
| 逐行判定 | `MATCH` | `MATCH` |
| `TRACE-FNV` 逐行重算（`no_derived` / `data_only`） | 两语料一致 | 同 |
| oracle | `MATCH digests=1` | `MATCH digests=1` |
| `dbdump --verify` | 4 份全 `exit: 0`（两语料各 2 份） | — |
| 六入口（⑤ 负载后，两腿 `RESULT: PASS`） | `count=8351 full=8351 points=8351 thunks=8351 tags=8351 tagtable=2` | `count=64891 … tagtable=2` |
| ⑤ 负载后行数 | `Function Tags` 2 / `Function Tag Map` 3 / `Function Tag Map#0` 3 / `Thunk Functions#0` 1 | 同（四项两腿全 `MATCH`） |
| 索引兄弟 == 主表（负载后） | 1/1、3/3 | 同 |
| 计数（native 腿） | `servedRows=10843 pointQueries=18 maintenanceWrites=126 fallbackWarnings=0` | `servedRows=79120 pointQueries=18 maintenanceWrites=126 fallbackWarnings=0` |

- **计数口径（DA230 §一）**：`fallbackWarnings` 按「native 腿归因、java 腿结构性 0」记——`NativeIndexFieldIterator` 只在 native L2 index row 开关打开时才构造，java 腿没有 native 迭代器，`servedRows`/`pointQueries`/`maintenanceWrites` 必然为 0；`fallbackWarnings` 的 0 是空真值，不作证据、不算失败。两语料 native 腿 `unsupportedIterators=1` 为明确拒绝并记账，不并入 `fallbackWarnings`。
- **⑤ 构造负载（run `50807690074`）**：负载前 `Thunk Functions` 0 / `#0` 0（两语料两腿同），`Function Tags`/`Function Tag Map` 与 `Function Tag Map#0` 为 **ABSENT**（不折算成 0）；负载后 tag-digest / index-digest / payload-manifest / read-trace 四项两腿全 `MATCH`，每腿 3 次 `dbdump --verify` 全 `exit: 0`，构造数据带 `LS6M1-CONSTRUCTED` 标记。
- **K1**：`Function Data` 8,351 / 64,891 行、`Thunk Functions` 1 行（负载后），`hits=0`；键全落在符号 id 空间且等于函数自身符号 id，非稠密 `1..N`。
- **三处偏差**（照实记，详见 DA230 §六）：设计写 `DBHandle.saveAs`，实际「每腿独立工程副本 + 可写趟末落盘」（`-process` 级读腿打不开独立 `.gbf`）；索引腿走 `TableRawDigest storedkeys` + `dbdump --verify`（与 `LS-8` 同法）；§3.3 第 2 行 `adapter.iterateFunctionRecords()` 产品无调用点且 adapter 包私有，trace 走公开入口 `FunctionManager.getFunctions(true)`，`table.iterator()` 缝隙由 `TableDigest` 覆盖。

### 4.1.2 `M2` 结果（2026-12-22，DA232，已关账）

`M2` 依次入库 PR #68（`149a0dba`，6 文件 +519/−18）、PR #69（`9cfe9535`，3 文件 +750/−0）、PR #70（`c408e63d`，5 文件 +693/−14）。范围只接 `Function Data` / `Thunk Functions` 两条 symbolID 主表；标签两表未接（D1 另单）、`forSchema` 未碰（D6）。

| 项 | npp | node |
|---|---|---|
| `Function Data` 行数 | 8,359 | 64,899 |
| main-digest / index-digest / payload | `MATCH` / `MATCH` / `MATCH` | 同 |
| native 腿写计数 | `rowWrites=29 rowReads=20 nativeDecodes=20 javaDecodes=0 writeRefused=0 deleteRefused=0` | 同 |
| `fallbackWarnings` / `unsupportedIterators` | 0 / 1 | 同 |
| 索引行数 == 主表 | `thunk_main=1 thunk_index=1` | 同 |
| `dbdump --verify` | 8 次全 `exit 0`（两语料合计） | — |
| 子块行键（修后） | `blocks=9 subs=16 parentKeys=9 orphanBlocks=0` | `blocks=9 subs=14 parentKeys=9 orphanBlocks=0` |

- 修前 npp/java 腿重开崩 `Collections.sort(null)`，落盘快照 `blocks=9 subs=15 parentKeys=8 orphanBlocks=1`、`Sub Memory Blocks key=0` 的 Parent ID 已被改成 15（Header 子行被覆盖）；修后 `key=0` 的 Parent ID 仍为 0、新块 `key=15` 子行 `key=15`。node 导入基线 13 子行（非 15）。
- 根因链与修复见 DA232 §四：内核按 master 第 7 列 `maxKey` 分配 → 该列落盘为 `INT64_MIN` → `INT64_MIN+1=0` → `gn_table_put` insert-or-replace 覆盖 `key=0`；修法 Rust `alloc_put_key` + Java `Table.updateMaxKeyFromNative` / `NativeMemoryView.adoptMaxKeyFromNative` / `MemoryMapDBAdapterV3Base`，`MasterTable.flush()` 未动、ABI 未 bump。
- 单测：`FunctionNativeRowWiringTest` 5/0/0/0（独立 job，非 CI 过滤漏跑）；Rust 新增 3 例全过；`cargo test` 678 lib 无 FAILED。
- 门禁：`unexempted` 857 → **858**（新增 `createBlockRowsThroughKernel` 的 R2 计数 1→2，经 `-RefreshBaseline` 刷新 `thin-shell-baseline.json`；`entryCount=555` 未变、`grown=0`）；`baseline=555`；`mem-regression` 151/0/0/0。
- 已知边界与机制类契约事实见 DA232 §八、§七（已坏库不自愈、`recordCount` 相邻缺口未动、`Calling Convention ID` 原始值不可经公开 API 钉死、undo/redo strict 未纳入；jar 与 `.so` build-id 必须同源、键守卫不能用 `>=0` 且分配键不能假定未占用）。

### 4.2 验收判据（`M3` 出口，五条）

1. **行等价**：`Function Data` 两语料主表 digest（`count`/`keyfnv`/`bodyfnv`）在 Java 腿与内核腿逐字节同；
   `Thunk Functions` **按语料实际行数判**——负载前 0 行记 **EMPTY**（只验空表形状，不作行等价），负载后 1 行作 **正例**，
   按同一 digest 口径比对；构造负载腿同。
   **（2026-12-22 订正：原句「`Thunk Functions` shell32 169 行同判」退役——第二语料已由 DA226 定为 `node.exe`、
   shell32 记 STOP，本片不再要求 shell32 腿；`Function Tags` / `Function Tag Map` 的增删与映射移出本判据，见第 2 条。）**
2. **零行/缺表兜底**：两语料 `Thunk Functions` 负载前 0 行只验空表形状（`ver`/`root=-1`/`rows=0`）；
   两语料 `Function Tags` / `Function Tag Map` **absent** 只验「不存在」，**不得声称行等价**。
   **（2026-12-22 订正：标签两表不在本片 `M3` 出口内——`M2` 按 `D1` 未接标签适配器、其构造负载也没有标签行，
   原句「行编解码由 §4.1 `M2` 的构造负载背」不成立；改随 `D1` 另单，登记为遗留，不写通过。）**
3. **跨引擎互读**：内核写 → **关行级两开关**（`nativeFunctionRowCodec` / `nativeL2IndexRow`）重开同一 `.gbf`，
   Java 读回与内核腿 digest 逐字节同；Java 写 → `dbdump --verify` 同值。
   **（2026-12-22 订正：原句「关全部 native 开关」不可执行——C7 已删 Java 内存 runtime，
   `ghidra.db.nativeMem.enabled=false` 构造期直接抛 `T1: compatibility mode removed`（`DA226` §一.2），
   `M1`/`M2` 既有脚本同样保持 C7 三全局开关为 true；依据：`DA226` §一.2 + `ls6-m1`/`ls6-m2` 脚本口径。）**
4. **无 JVM 读**：`dbdump --verify` 对**同一落盘库**出摘要并与 Java oracle 一致；判据是「表数 / 行数 / 逐键 `keyfnv` /
   逐体 `bodyfnv`」四层 digest，**不用整文件 sha/固定 `bytes` 作门禁**（DA218：`.gbf` 无字节级确定性）。
   主表用 `TableDigest.java`；索引兄弟用 `TableRawDigest.java -StoredKeys`。
   **「表数」层的落地（2026-12-22）**：`--verify` 的 oracle 只装 `DIGEST` 行，解析器拒 `missing=1`、比较器拒 `count=0`，
   故「表数」改由 `dbdump --list` 与 Java oracle 对账（两腿表数相等，且 oracle 每表的 `count` 等于 `--list` 的 `rows`）。
   **加项（非本五条）**：全库逐字节按 DA186 Q4=a 的 7 组掩码比对（工具沿用 `tools/ls8-m3/full_db_mask_compare.py`，
   掩码集合不复制、不放宽），作为本片加项单列，不能替代本条的四层 digest。
5. **非退化**：native 口径 `:DB:test` **643/0/0/30**、`:SoftwareModeling:test` **1205/0/0/3**（第 4 个 skip 是
   `dbdump` 未暴露造成的环境 skip，暴露后该例 PASS ⇒ 等价 `0/0/3`）；**以动工前同 run 复跑为准**，
   失败集 `new=0 gone=0`，新测试只增加 `takes`。
   **（2026-12-22 订正：`638/6/0/30`、`1196/0/0/4` 是 `d125fc99`/DA219 的历史读数，已被 DA220 的 native 残项归零取代，
   仅作历史保留、不再作现行判据；工具 `tools/ls6-m3/run-ls6-m3-nondegradation.sh` 按本条落。）**

附加不变量（非出口判据，但 `M1`/`M2` 必查）：`fallbackWarnings=0`；`Thunk Functions#0` 与 `Function Tag Map#0`
的索引行数 == 主表行数；`Function Data` / `Thunk Functions` 的键**不出现**由内核新分配的记录号（K1，§1.2）。

### 4.2.1 `M3` 结果（2026-12-22，DA233，已关账）

`M3` 依次入库 PR #72（`b9b65c0e`，4 文件 +1041/−17：取证工具 + 设计订正 + README）、PR #73（`38e38761`，2 文件 +171/−12：payload 返回类型 + nondegradation 锚点/skip 名单）。首跑 run `51050294492` 五条全过但加项 `MASKED-DIFF`（`diffRows=13 maskedRows=13 unmaskedRows=0 lenDiff=2`）；归因后修 payload 与脚本，取真跑 run `51064354380`。

| 项 | npp | node |
|---|---|---|
| `Function Data` 行数 | 8,359 | 64,899 |
| main-digest / index-digest / payload | `MATCH` ×3 | 同 |
| cross-engine（关行级两开关、全局三开关开） | `MATCH` | 同 |
| table-count（逐表 oracle == `--list`） | `MATCH tables=100` | `MATCH tables=114` |
| 全库掩码（加项） | `MASKED-IDENTICAL tables=100 compared=74 diffRows=12 maskedRows=12 lenDiff=0` | `MASKED-IDENTICAL tables=114 compared=88 diffRows=12 maskedRows=12 lenDiff=0` |
| `dbdump --verify` | 8 次全 `exit 0`（两语料合计） | — |
| nondegrade（套件级） | `:DB:test` 643/0/0/30 | `:SoftwareModeling:test` 1210/0/0/4（锚点 1205/0/0/3） |
| `bodyfnv` 变化（口径） | `f5489d0b…` → `14cd5014…` | `f5d1a867…` → `346d082f…` |

- 非退化失败集 `new=0 gone=0`；额外 skip 仅 `SignatureClusterProductWiringDiffTest#productWiringLegsAndNoJvmReadAgree`。
- 首跑差异归因：`Composite Data Types#8` 是零列索引表（键 `0x33=IndexField(Long,Long)` 定长 16B），工具 `lenDiff` 数的是**单边键**而非字节；`#3`（Category 索引）`lenDiff=0` 证明主键与 Category 相同，变的是列 8 `Source Data Type ID`（落在掩码窗口 `[n-32,n-8)` 内）；实际原因是 `M2` 写腿新建 `LS6M2-RET` 走 `UniversalIdGenerator.nextID()` 每 JVM 随机，属「掩码字段经由索引键泄漏」，与 `maxKey`/`alloc_put_key` 无关。
- 修复：payload 不新建 datatype，16B 返回值改用既有 `IMAGE_RESOURCE_DATA_ENTRY`（两腿 `satisfied=true`，manifest `unid` npp `3453bc161fe13deb` / node `3453bc1c35017ca9`，同语料两腿逐字相同）；nondegradation 脚本不传基线时按「锚点数字 + 内置已知 skip 名单（DB 30 / SM 3）」判定，传基线仍按基线。
- `bodyfnv` 变化原因是返回类型从自建结构体换成既有类型，**两腿始终相同**，不因该变化放宽判据。
- 门禁：`unexempted=858`（未再变）、`baseline=555`、`declarations/exports=321/321`、mem 151/0/0/0、Rust 678 passed。机制类契约事实见 DA233 §九；残余见 DA233 §十一（标签两表随 D1 另单、undo/redo strict 未纳入、掩码只套既有 7 组、证据只在 artifact）。

### 4.3 证据落盘口径

- 目录：`docs/programdb/evidence/ls6-m0/<YYYYMMDD>-<tag>/<leg>/`，`<tag>`=`npp|node`（shell32 已随 DA226 记 STOP，不再作语料）、`<leg>`=`java|native`；
  `M3` 用 `<YYYYMMDD>-m3/`，按 `legA-<tag>/`、`legB-<tag>/` 分腿（沿用 `evidence/ls5b-leaf-digest/20261214-m3/`）。
- 每腿必交：`verify.txt`（带 provenance 头：tag / source-project / database / db-sha256 / db-bytes / corpus /
  tables / dbdump / command / oracle kept+dropped / exit）、`report.md`（PASS/FAIL + 差异）、`store-manifest.json`、
  `source-hashes.json`、`*.log.cmd`。
- `.gbf`、`project/`、`corpus/` 是可再生捕获，落 `build/ls6-m0/<tag>/`，**不入库**
  （`docs/programdb/evidence/README.md:9-18`、`.gitignore:97-113`）。
- 判定在 Rust（`dbdump --verify` 的退出码），脚本不按文本判 PASS/FAIL（`run-ls5c-rawtable-pair.ps1:20-27` 既有约定）。

## 5 风险、停车、回滚、未验证

### 5.1 风险

1. **K1（键 = symbolID）被误当成「表分配器键」**：若 `M1` 用 `Table.getKey()` 的语义去理解 `Function Data`，
   会把「键由符号 id 决定」误判为「键可分配」，进而在 `M2` 引入第二个键分配器。规避：§1.2 写死不变量，
   `M2` 断言「写入键 == 符号 id」。
2. **删除级联被顺手迁进本片**：`doRemoveFunction` 调了 thunk 清理、标签清理、参数清理、`namespaceMgr.removeBody`，
   是一个跨域编排（§2.5）。规避：§1.6 出片栏 + §5.2 停车条件 3。
3. **标签两表的「瞬态」误解**：若按「非落盘表」处理，会漏掉 `Function Tag Map#0` 的索引维护写与惰性建表路径。
   规避：§2.4 的裁定与依据；`M2` 构造负载必须覆盖「表不存在 → 首次写入建表 → 索引项落盘」。
4. **索引与主表两条写路径不同源**：见 §3.5 风险，`M2` 必须断言索引行数 == 主表行数。
5. **`Thunk Functions#0` 只有过期快照**：`reader=unsupported` 是 LS-4 `M1` 之前的口径，不能当现状。
   `M1` 必须用 LS-4 `M1` 之后的 `reader_can_open`（`key_shape`）复跑，并给 `rows`/digest。
6. **第二语料 pin**：shell32 只记 `bytes=8306176`、版本与 sha256 未 pin；现由 `node.exe` 替代并 pin（DA226：exe 87,428,936 B / `f691be79…ca825`）。仍未按本片立目复跑，不能声称「两语料等价」。
7. **`0x30`/`0x80` Byte 分量债务**（DA213 §7.1.3）：本片两索引兄弟都是 `0x33`，不触发；但若将来给
   `Function Data.Flags`（ByteField）或 `Function Data.Calling Convention ID`（ByteField）建索引，
   会立刻落在该债务上——届时不得把带界定位当作已等价（§5.2 停车条件 6）。
8. **函数行数随分析漂移**：`-noanalysis` 8,351 行 vs 全分析 9,423 行（npp）。判据一律 `-noanalysis`，
   跨口径不可直接比。

### 5.2 停车条件

1. 需要改 `.gbf` 字节布局、schema 版本、列序或列类型 ⇒ 停。
2. 需要新增内核导出、改既有导出签名或 bump `GN_ABI_VERSION`（含「顺手扩键形状语义」）⇒ 停。
3. 需要把 `FunctionSymbol.delete → doRemoveFunction` 的删除编排、thunk/标签/参数清理或事件顺序迁进内核 ⇒ 停（§1.6、§2.5）。
4. 需要给 `Function Data` / `Thunk Functions` 引入内核键分配或键校验（违反 K1）⇒ 停，另立内核单元。
5. 实测发现 `Function Tags` / `Function Tag Map` 的建表/毁表/句柄刷新无法在既有 `Table` 生命周期内等价 ⇒ 停，重裁是否出片（§2.4）。
6. 遇到 `0x30`/`0x80` 的 Byte 索引分量时，不得把带界索引定位当作已等价；要么先按 DA213 口径把 `KeyOrder` 改有符号，
   要么只做无界叶链顺序读。
7. 第二语料（`node.exe`，DA226）未按本片立目复跑，却要求「双语料通过」⇒ 停并报数，不得用 npp 单语料外推。
8. 需要翻任何开关默认（含 `nativeFunctionRowCodec`、全局三开关）⇒ 停，另立单（DA215）。
9. 任何要求改事件产生位置以「配合」本片的方案 ⇒ 停（§3.6 已裁定「行写下沉、事件留壳」，偏差留待 T2）。

### 5.3 回滚

- 回退＝**测试树内对拍回退**：关掉本片开关（§3.8）或全局三开关，Java 路径产出对照产物（契约 §10 前言注，DA172）。
- 关闭时字节不变：不改 `.gbf` 布局、不改 schema、不改列类型，产物仍可被纯 Java 引擎直接打开。
- 回退自证：`M1`/`M2` 各留「开关关」腿的 `-noanalysis` 基线与 `dbdump --digest`（与开工前逐字节同）。

### 5.4 未验证项（截至 2026-12-21 订正单）

1. `Function Data` 在两语料 `-noanalysis` 上的**立目** digest 差分对——npp 已跑（DA222，8,351 行 MATCH）；
   第二语料（`node.exe`，基线 64,891 行）**未按本片立目复跑**，且 `A12` 对拍**不折算**。
2. `Thunk Functions#0` 在 LS-4 `M1` 之后的可读性与逐键 digest——npp 已复跑为 0 行 EMPTY；
   `node.exe` 侧未按本片立目取证（`A12` 索引表 `mode=off` 无行腿）。
3. `Function Tags` / `Function Tag Map` 的惰性建表在 `.gbf` 里的实际表序与 schema 字节——未跑（两语料 absent，须构造负载）。
4. 写路径（行写 + 索引维护）在 Function 域上的等价——未跑（`M2` 才做）。
5. 构造负载形态（`Flags` 位组合分布、`Return Storage` null 比例、同址多函数、thunk 环）——由 `M2` 定。
6. 升级库（V0–V2 `Function Data`）在本片开关下的可读性——本片出片，未测。
7. 事件序列（E1–E11）在 native 行写下是否逐条同序——`M2` 才做（本片不改事件）。
8. 第二语料（`node.exe`）的 `Function Data` / `Thunk Functions` 表清单与行数——DA226 的 19 表对拍按 `LS-8`/`A12` 口径，不构成本片表清单复核，未测。
9. 开关骨架与单测——**已落**（PR #22，`FunctionNativeRowSwitch` + `FunctionNativeRowSwitchTest`；产品零调用点）。
10. `M1-A` 工具（`run-ls6-function-pair.sh` + `FunctionReadTrace.java`）——**未跑语料**，只做 `bash -n` / `py_compile` 静态校验。

## 6 交付形态、基线钉死与批次 2 串行

### 6.1 本单交付形态

- **docs-only 补丁**，基线 `d125fc992c1b07b5a0bbae717170ce3ac7307d46`（= PR #16 `db46/batch3` 合并提交，DB 批次 2/3 已合入，`master` 同一提交）；
  `git apply --check` 通过（首次交付基线为 `f66379a6`，本版已 rebase 复检）。**不建分支、不推送、不改产品代码**。
- 目标文件与性质：新增本文件与盘点 `evidence/ls6-m0/20261220-inventory/report.md`；
  修改 `rust-core-boundary-contract.md`（追加 §10.7 草案）、`STAGE-INDEX.md`（`LS-6` 两处状态回填）、
  `decision-log-da153-slices.md`（`DA219` 条目）、`decision-log.md`（全局索引增行）。
- **本节不内嵌任何文件哈希**：哈希由交付目录的 `MANIFEST.sha256` 给出，避免写入后自我失效。

### 6.2 基线钉死步骤（**等 DB 批次 2 合并后在干净 master 上跑**）

> 批次 2（RC-2）正在另一会话进行，本工作区没有它的 diff/分支/PR。合并后 master 会前进，
> 因此本单**不钉最终基线**，只给出步骤与判定口径（与 DA213 §五、DA214 §五、DA215 §二完全同口径）。

1. **确认基线**：`git fetch` → 在 `master` 上确认批次 2/3 的合并提交（本次为 `d125fc99`，PR #16），记录 commit 与 PR 号；确认工作树干净。
2. **构建内核**：`native/ghidra-native` 下 `cargo build --release`，暂存 `ghidra_native.dll`（版本/哈希写入证据头）。
3. **挂原生口径**：JVM 侧挂 `native-mem.init.gradle` 与 `native-table-module.init.gradle`
   （`docs/programdb/tools/`），不混用裸口径。
4. **跑两套件**：`:DB:test` 与 `:SoftwareModeling:test`，记录 `takes/failures/errors/skipped` 与**失败集名单**。
5. **比对锚点**：以动工前同 run 复跑为准；现行锚点 `:DB:test` **643/0/0/30**、`:SoftwareModeling:test` **1205/0/0/3**
   （takes/failures/errors/skipped；第 4 个 skip 是 `dbdump` 未暴露的环境 skip，暴露后 PASS ⇒ 等价 `0/0/3`）。
   `d125fc99` 的 `638/6/0/30`、`1196/0/0/4`（DA219）是历史值，保留不覆盖、不再引用。失败集 **`new=0 gone=0`**，
   新测试只增加 `takes`。若复跑数字变化 ⇒ **先重钉基线**，再跑 `LS-6` 的 digest，禁止把批次的测试变化误记成 `LS-6` 的退化。
6. **pin 语料**：npp 沿用 `LS-8` 已 pin 的 **v8.9.8.1**（exe 8,546,288 B / `c52c9ed2…b3cf`，DA218）；
   第二语料用 **`node.exe`**（Node.js **v22.24.0 win-x64**：zip 35,732,120 B / `4263b6f7…e3366`，
   exe 87,428,936 B / `f691be79…ca825`，均与官方 `SHASUMS256.txt` 一致，DA226）；shell32 线已 STOP，不再作第二语料。
7. **跑 `LS-6` 取证**：npp 先跑（`Function Data` 为主锚点，`Thunk Functions` 空表形状 + 索引兄弟复跑），
   第二语料（`node.exe`）可用再跑；证据目录与头形态按 §4.3。
8. **文档复检**：按 §6.3 清单逐项复检后合入文档补丁；DA 号在 master 发（批次 2 可能已占用 DA219+）。

### 6.3 批次 2/3 合并后的复检记录与后续复检清单

**2026-12-20 rebase 复检（`f66379a6` → `d125fc99`）**：六个目标文件在该区间内**均无改动**
（逐文件 `git diff --quiet` 确认），原 6 个逐文件补丁与全量补丁在新基线上 `git apply --check` **全部通过**；
只需按批次 2/3 后的实测数字更新锚点（本节下表与 §2.1 ③、§4.2 第 5 条、§6.2 第 5 步已改），文档正文无需重写。

**2026-12-20 DB46 收口后重钉（`d125fc99` → `d0665be6`）**：DB 46 条 native 残项已由批次 1–6（PR #14–#20）归零（DA220），
native 口径实测 `:DB:test` **641/0/0/30**、`:SoftwareModeling:test` **1196/0/0/3**（run `50551039309`，head `861bbfcc`）。
下表「基线锚点」行已改；`638/6/0/30`、`1196/0/0/4` 是 DA219 时点（`d125fc99`）的历史记录。
**2026-12-22 订正（裁定 D）**：`M3` 动工前的最新实测钉为 DB **`643/0/0/30`**、SM **`1205/0/0/3`**
（第 4 个 skip 为 `dbdump` 未暴露的环境 skip，等价 `0/0/3`）；§0、§2.1 ③、§4.2 第 5 条、§5.4-5 与本表已同步改为
现行锚点，历史值只在本段留档、**不再引用**。

**2026-12-20 `LS-6` ① npp 腿复检（DA222，基线 `0326d493`）**：按 §6.2 第 6/7 步在 npp v8.9.8.1 上跑
`LS-6` 立目差分对，逐表读数见 §2.2 末回填段（`Function Data` 8,351 行两腿同、`compared=8351`/`diffs=0`；
`Thunk Functions` 两腿 0 行 EMPTY；标签三表 absent；SUMMARY `tables=6 match=1 empty=2 absent=3 diff=0`）。
产物 `.gbf` **20,250,624 B** / `c0b9e2ed4c74289f364980c301301a14b74032fca44052a9d8fd91b33e10495f`，
`dbdump` 二进制 sha256 `5b9904732178b8d679b63e109d857a11373cd3f987cf8d990cf39c8cc24f928f`。
§6.2 第 5 步的两套件锚点本单**未复跑**，仍以 DA220 的 `641/0/0/30` / `1196/0/0/3` 为准；
① 只闭 npp 腿，shell32 腿与 ⑤ 未闭（G4/G5 保持），**`M1` 仍不开工**。

| 文件 | 复检点 | 冲突风险 |
|---|---|---|
| `docs/programdb/STAGE-INDEX.md` | `§4` 第 5 行「前置」列、`§4.1``LS-6` 行；批次 2/3 **未改**这两处（本次已复检）。若后续批次改动同一单元格，以合并后 master 为准重放本单文字 | **中**（同文件不同行） |
| `docs/programdb/rust-core-boundary-contract.md` | §10.7 追加位置（§10.6 末尾之后）；批次 2/3 **未改**该文件（本次已复检）。若后续批次改了 §5 或 §10.x 编号顺序，重新定位插入点 | 低 |
| `docs/programdb/decision-log-da153-slices.md` | 追加位置在文件末尾；若后续批次已在尾部追加条目，本单条目排在其后，**编号已发为 `DA219`** | **中**（尾部追加） |
| `docs/programdb/decision-log.md` | 全局索引表末行；同上 | 低 |
| `docs/programdb/design/l2-slice-function-design.md` | 新增文件；若批次 2 意外引入同名文件则停止并报冲突 | 低 |
| `docs/programdb/evidence/ls6-m0/20261220-inventory/report.md` | 新增文件 | 低 |
| 基线锚点 | **以动工前同 run 复跑为准**；现行锚点 DB `643/0/0/30`、SM `1205/0/0/3`（2026-12-22 裁定 D 钉；第 4 个 SM skip 为 `dbdump` 环境 skip，等价 `0/0/3`）。历史：`d0665be6` 时点 DB `641/0/0/30`、SM `1196/0/0/3`（DA220）；`d125fc99` 时点 DB `638/6/0/30`、SM `1196/0/0/4`（DA219）。复跑数字若变化，**必须重钉**后再引用 | **高（数字会变）** |

### 6.4 待裁定

1. **`LS-6` 是否立项**：**已裁定——立项**（`DA-待定-ls6`，2026-12-21，master 合入时统一发号）；`M0` 已关账（DA219）。
2. **worktree/分支名**：分支已登记为 **`l2/function`**（`STAGE-INDEX.md` §6.1）；worktree 物理路径由 owner 指派。
   本单 A 以 `docs/ls6-m1-admission` 分支提交（docs-only），B 以 `ls6/m1a-tools` 分支叠在其上（产品零接线）。
3. **`LS-5c` 文档债（2026-12-20 已订正）**：契约 §5 的 `LS-5c` 行已随 DA219 §八 改为「已关账（DA213，PR #6–#9）」；
   本轮独立 docs-only 单（同基线 `84238e0d`）订正了剩余两处——契约 **§10.5 正文**原写「`M1`/`M2`/`M3` 未开工」，
   改为已关账（签名开关仍默认关、翻默认另立单）；`LS-5c` 片设计 §5 的旧基线读数（626/46/30、1176/1/3）
   改为「以 `M1` 动工前复跑为准」并旁记 `84238e0d` 口径 DB `641/0/0/30`、SM `1196/0/0/3`。本项关闭。
