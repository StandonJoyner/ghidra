# write-semantics 14 条疑似缺陷：分诊与最小修法设计

- 输入：`/trae/shared/agv2_71d9804228987618ad97e6bef34805d1fdb15ef9/write-semantics-diff/REPORT.md`（18,099 B）+ `divergences.tsv`（26,697 B，48 行 / 11 列）
- 仓库与基线：`ghidra`，`master 2dca27087c9ec5c10509ed37a06e5459465e8609`（本任务 `git rev-parse HEAD` 同值；`git status --porcelain` 无 tracked 改动）
- 性质：**只读分诊 + 修法设计**。产品 Java/Rust 零改动、未建 PR、未改既有文档、未跑构建/测试。所有结论可由基线源码直接复核。
- 交付：本文件 + [`triage.tsv`](./triage.tsv)（固定 7 列）
- 明细列口径：`id / reachable / severity / group / fix_point / test_plan / notes`

---

## 0 先说三条“前提事实”，否则可达性会被误判

### 0.1 五道开关，默认全关

| 开关 | 定义处 | 默认 | 管住什么 |
|---|---|---|---|
| `ghidra.db.nativeBufferMgr.enabled` | `NativeBufferMgrBackend.java:79`、`:525-534` | **false** | 原生 buffer manager（页/日志平面） |
| `ghidra.db.nativeManaged.enabled` | `NativeTableStorage.java:104` | **false** | 托管 buffer 文件 |
| `ghidra.db.nativeTable.enabled` | `NativeTableStorage.java:100`、`:516-519` | **false** | 表行写路由到内核（三者与运算） |
| `ghidra.db.nativeA13Write.enabled` | `NativeA13Write.java:60`、`:142-143` | **false** | A13 `File Bytes` / `Address Map` 直写 |
| `ghidra.db.nativeDataTypeSignatureRowCodec.enabled` | `DataTypeSignatureNativeRowSwitch.java:47`、`:75-76` | **false** | `Calling Conventions` 字段键直写（D011） |

结论：**默认产品配置下，14 条里的“原生一侧”一条也不会被写到**。本分诊的 `reachable` 一律指“把该条所属开关打开后，现有语料/已关账 Slice 的执行路径是否真的经过它”，这是唯一有意义的读法。

### 0.2 `runStructure` 没有自己的开关，但需要“表开关开”

`MemoryMapDBBase.runStructure` 在 `nativeStructureUnusable` / `manager==0` / `view==null` / **两张表没有原生投影句柄**时直接抛 `UnsupportedOperationException`（`MemoryMapDBBase.java:721-740`），且 C7（DA196）已删除 Java 结构算法。也就是说：

- 表开关关 → `adapter.nativeBlocksTableHandle()` 为 0（`MemoryMapDBAdapter.java:324-335` 的默认实现；V3 侧走 `NativeMemoryView.nativeTableHandle` → `Table.nativeProjectionHandle()`，无原生 storage 时同样是 0，见 `MemoryMapDBAdapterV3Base.java:764-766`、`NativeMemoryView.java:3473-3475`）→ `MemoryMapDBBase.java:736-740` 抛异常。**split/join 不是“静默走 Java”，而是显式失败**。
- 所以 D018 的可达性前提 = 三个表开关同时开。

### 0.3 语料的导入路径**不调用** `Memory.split`

- `npp`（Notepad++ v8.9.8.1）与 `node`（`node.exe` v22.24.0 win-x64）都是 PE（`docs/programdb/decision-log-da153-slices.md:2160-2175`）。
- PE 走 `PeLoader`（`PeLoader.java:60`，`extends AbstractPeDebugLoader`），**不继承** `MzLoader`；导入期唯一的 `memory.split` 在 `MzLoader.adjustSegmentStarts`（`MzLoader.java:106` 调用、`:345` 分裂），PE 路径不进这里。
- 其余导入期 split 调用点是 ELF/Mach-O 专用（`ElfProgramBuilder.java:628`、`:633`，`MachoProgramBuilder.java:355`、`:364`），与本语料无关。

结论：**D016/D017/D018 在“语料导入”这条路上走不到 split**；D018 只能由显式结构操作（`Memory.split/join/convertToInitialized/convertToUninitialized/delete` → `MemoryBlockDBBase.java:1395/1428/1435/1441/1447`）触发。这一点必须写清，否则会把“LS-1 结构路径可达”误当成“导入可达”。

---

## 1 可达性：逐条判定（行号级）

判定词汇：`yes` = 当前执行路径必然经过该代码点；`cond` = 需要特定开关/操作/数据形状；`no` = 当前无调用面。

| id | 关键代码点 | 上游调用链（行号） | 语料 / 已关账 Slice | 判定 |
|---|---|---|---|---|
| D001 | `Table.java:1542-1560`、`:1710-1752`（Java 不校验）；`NativeTableStorage.java:1433-1437`（原生校验） | `Table.putRecord`→`putNativeRecord`(`:1669`)→`storage.put`(`:1433`) | LS-1/2b/3/6/7/8 全部走这条；**但“不匹配的记录”没有构造面** | `cond`（检查点 yes，缺陷分支 no） |
| D002 | `DBRecord.java:141-143` 实例短路；`:1435` 准入复用它 | 同上 | 每次原生 put 都执行 | `yes` |
| D004 | `DBRecord.java:144-146`；`NativeTableStorage.java:1435` | 同上 | 需“跨 schema 实例”的记录 | `cond`（缺陷分支 no） |
| D005 | `DBRecord.java:147`、`:44-49`、`:85-90` | 同上 | 构造期即被 `DBRecord` 构造器/`setKey(Field)` 挡死 | `no` |
| D011 | `Table.java:1587-1625`→`NativeFieldKeyTable.java:176`→`engine.rs:1781-1782` | `CallingConventionDBAdapterV0.java:167-173`（不 catch） | LS-5c 已关账；需“超内联容量”的 CC 体 | `cond`（开关 + 超长体） |
| D015 | `MasterTable.java:215-222` + `DBHandle.java:552-561` 覆盖列 7 | 内核 `engine.rs:3754-3775` 直接写同一列 | 任一 G1 直写 + 保存 | `cond`（表开关） |
| D016 | `FileBytesAdapterV0.java:89-94`→`NativeA13Write.java:283-341`（只在 `:335` adoptRoot） | `FileBytes.createFileBytes` | 导入期确实建 File Bytes（`plans/2026-12-10-ls4-m2-write-path.md:64` 记 `fileBytesCreate=22`），但 A13 开关默认关（`evidence/ls4-a13/20261218-closeout/report.md:38,65`） | `cond`（A13 开关） |
| D017 | `AddressMapDBAdapterV1.java:168`、`:181`→`NativeA13Write.java:200-263`（`:217`、`:253` adoptRoot） | `setEntries` / `addBaseAddress` | 同上 | `cond`（A13 开关） |
| D018 | `MemoryMapDBBase.java:755-764`（键来自 `adapter.nextNativeBlockKey()`）→`MemoryMapDBAdapterV3Base.java:802-809`→`Table.java:1070-1095`；commit 写行 `:792-797` 只 adopt 根 | `MemoryBlockDBBase.java:1395/1428/1435/1441/1447` | LS-1 结构路径（C7/DA196）覆盖 split/join；**导入路径不 split**（§0.3） | `cond`（表开关 + 一次结构操作） |
| D020 | `Table.java:1061-1063`（只读 Java 镜像） | 产品消费者：`VariableStorageDBAdapterV2.java:60`、`BigRefListV0.java:228`、`SharedRangeMapDB.java:224`、`:263`——**都不是 G1 直写表** | 仅 API/测试可见 | `cond` |
| D027 | `NativeIndexFieldIterator.java:157-159`、`:223-225`；自增点 `FieldIndexTable.java:206/340/518/807/917`、`NativeFallbackFieldIterator.java:207` | C11 回落 `MemoryMapDBAdapterV3Base.java:257-260` **不计数** | 需一次 C11 回落 | `cond` |
| D034 | `Table.java:348-353`（只有它被直写 seam 普遍调用）/`:369-374`/`:389-391`/`:406-412` | 直写 seam 全部只调第一个 | A13/结构写后 | `cond` |
| D038 | `Table.java:1544`（路由写有事务检查）；`NativeA13Write.java:200-341`、`MemoryMapDBBase.java:720-740` **无** | — | 导入/分析都在 ProgramDB 事务内（否则 `Table.putRecord` 先抛 `NoTransactionException`） | `no`（当前无事务外调用面） |
| D044 | `Table.java:2066-2082`（原生分支）vs `:2090-2159`（Java 分支）；`nativeAnyKeyAtOrBefore` `:1953-1962` | `AddressRecordDeleter.java:55`→`CodeManager.java:812-814`、`SymbolDatabaseAdapterV6.java:232`、`:253` | 需“区间内零命中但存在更小键” | `cond`（且返回值当前无人用） |

### 1.1 需要展开的五条

**D002（`yes`，但后果为零）**——`hasSameSchema(Schema)` 的实例短路（`DBRecord.java:141-143`）确实在每次原生 put 上生效；但“短路”只在**表的 schema 实例与记录的 schema 实例相同**时成立。这个条件只在“建表那一会话”成立：`Table` 构造取 `tableRecord.getSchema()`（`Table.java:127`），而重开时 `TableRecord.parseSchema` 会 `new Schema(...)`（`TableRecord.java:172-179`）造新实例。所以重开后短路失效、完整检查会跑。也就是说：**该缺陷的“跳过检查”并不比“检查通过”更宽松**，因为记录只可能由它自己的 schema 构造——`new DBRecord(` 全仓只有一处（`Schema.java:530`，`this`），键类型在构造器里就被校验（`DBRecord.java:44-49`）。判定：可达、但无可观察后果。

**D001/D004/D005（缺陷分支 `no`）**——三者都要求“某调用方用 A 表的 schema 造记录，再写进 B 表”。`DBRecord.schema` 是 `final`（`DBRecord.java:30`），唯一构造入口 `Schema.createRecord`（`Schema.java:530`）绑定自身；`setKey(Field)` 要求同类（`DBRecord.java:85-90`）。产品代码里查不到这种跨表写（`hasSameSchema` 的其余调用点都是**读**判定：`InstructionDB.java:135`、`DataDB.java:116`、`CodeManager.java:3754`）。判定：**当前无调用面**，只能由外部脚本/插件构造。

**D011（`cond`）**——`putRecordNativeFieldKey` 先编码再写（`Table.java:1605-1613`），内核拒绝内联放不下的字段键体（`engine.rs:1781-1782`）；调用方 `CallingConventionDBAdapterV0.java:167-173` 只对“返回 false”回落 Java，对异常不 catch。CC 名在 npp/node 里都很短，所以语料看不到。

**D034（`cond`）**——`putNativeRecord` 自己会 `++modCount` 并写回 root/maxKey/count（`Table.java:1670`、`:1691-1702`），但直写 seam 只 adopt 根。`getRecordCount()` 对原生表直接问内核（`Table.java:1016-1032`），所以“计数漂移”对外被掩盖；真正残留的是 `modCount` 不动对**活跃 Java 迭代器**的影响。

**D044（`cond`，且返回值无消费者）**——Java 分支只有“真的删了”才置 `result=true`（`Table.java:2109`、`:2134`、`:2154`）；原生分支在“一条没删”时改判 `nativeAnyKeyAtOrBefore(storage,endKey)`（`:2075-2081`），即“存在任意键 ≤ endKey”。`keys={1}` 删 `[100,200]`：Java 走 `getKeyIndex(100)=-2 → index=1`，`lastIndex=0`，循环不执行，最终 `return false`（`:2092-2123`）；原生返回 `true`。但现有消费者全部忽略返回值（`CodeManager.java:812-814` 只取副作用；`SymbolDatabaseAdapterV6.java:232/253` 不看返回；`DatabaseTableUtils.java:150` 同样忽略），所以只是 API 语义不一致。

---

## 2 后果分级（落盘错误 → 返回值/计数 → 指标 → 准入加固）

| 级别 | 含义 | 条目 | 排序理由 |
|---|---|---|---|
| **S0** | 能造成**落盘数据错误**（键复用 → 行被覆盖） | **D018**、**D016**、**D017**、**D015**（同组根因；D017 键由调用方给出，复用风险低于 D016） | `gn_table_put` 是 insert-or-replace（`mem_struct.rs:577-596`），重复键**不报错**，旧行被静默覆盖 |
| **S1** | 合法操作被拒 / 返回值或计数不一致 | **D011**、**D038**、**D034**、**D020**、**D044** | 不改落盘内容，改“能不能做/报什么” |
| **S2** | 只影响指标可信度 | **D027** | 计数器覆盖面不足；另有一个内存侧计数器已恒 0（`MemoryMapDBBase.java:469-478`） |
| **S3** | 准入/防护缺口，当前无现存后果 | **D002**、**D001**、**D004**、**D005** | 缺陷分支无构造面；属加固 + 契约缺口 |

S0 的机制链（三处证据，缺一不可）：

1. 内核写行时把列 7 抬高并**立刻持久化**：`engine.rs:3707-3717`（`note_key_used`）→ `:3754-3775`（`persist_max_key`）。
2. Java 侧把 maxKey 缓存在 `TableRecord` 的 `DBRecord` 里（`Table.java:132`、`TableRecord.java:236-246`），直写 seam 不回灌。
3. 提交时 `MasterTable.flush()` 把**整条脏 master 记录**写回（`MasterTable.java:215-222`，由 `DBHandle.java:552-554` 调用），列 7 回到旧值；重开 `bind_master` 读列 7（`engine.rs:3651-3674`）→ 下一个键撞上已存在行。

`adoptRoot` 是“把记录弄脏”的扳机（`Table.java:348-353` `if (rootBufferId != newRootBufferId)`）；C11 建块已经按同一模式修好（`MemoryMapDBAdapterV3Base.java:256-270`，注释 `:262-266` 明说“不 adopt 会被旧值盖回”），LS-6 `M2` 的 DA232 就是这条链的现场记录（`decision-log-da153-slices.md:2808-2820`：`Sub Memory Blocks key=0` 的 Parent ID 被改成 15，Header 子行被覆盖）。

---

## 3 同一根因合并

| 组 | 成员 | 一句话根因 | 修法数量 |
|---|---|---|---|
| **G1** | D015、D016、D017、D018、D020 | **直写 seam 只 `adoptRoot` 不 `adoptMaxKey`**；列 7 有 Java/内核两个写者，Java 镜像是落后的一方 | **1 套修法，4 处调用点 + 2 个转发方法**（不是 5 次改动） |
| G2 | D034 | 直写 seam 不维护 `modCount`/`recordCount`（`adopt` 四件套只做了一件） | 1 套 |
| G3 | D001、D002、D004、D005 | 写准入把 `hasSameSchema(Schema)` 当校验门，而它自带实例短路、Java 侧又完全没有 | 1 套（+ D003 需要一份落字） |
| G4 | D038 | 直写 seam 不做 `checkTransaction` | 1 套 |
| G5 | D044 | 原生区间删除的“无命中”返回值另造了一套语义 | 1 套（删 7 行） |
| G6 | D027 | `fallbackWarnings` 只覆盖索引维护回退 | 1 套 |
| G7 | D011 | 字段键写“内联放不下”走异常而不是回落 | 1 套 |

G1 为什么必须一次做完：D015 不是独立代码点，它是“列 7 归谁”的表述；D020 是它的读侧症状（`getMaxKey()` 读镜像）。只修 D016/D017/D018 而不同时把 G1 做成“写后一律回灌内核已持久化的值”，四处仍会各自漂。

---

## 4 最小修法设计（只设计，不实现）

统一原则（对齐 DA232 的既有裁定，`decision-log-da153-slices.md:2819`）：**`MasterTable.flush()` 不动，ABI 不动，Java 镜像去追平内核已经落盘的值**。这样“列 7 的权威”就由“谁后写谁赢”变成“Java 总是采纳内核的值”，不需要新增架构裁定。

### G1（D015/D016/D017/D018/D020）

**改动点**

| 文件:行号 | 改法 |
|---|---|
| `Table.java`（`updateMaxKeyFromNative` `:369-374` 旁边，新增包内方法） | 新增 `void syncMaxKeyFromNative() throws IOException`：`TableStorage s = getNativeStorage(); if (s instanceof NativeTableStorage n) { long[] st = n.keyState(); updateMaxKeyFromNative(st[0]); }`（`getNativeStorage()` 本身已声明 `IOException`）。`updateMaxKeyFromNative` 已有 `if (key > maximumKey)` 守卫，天然幂等 |
| `NativeMemoryView.java:3509-3514`（已有桥） | 加一个重载 `public static void syncMaxKeyFromNative(Table table)` → 转调上一条；供 `mem` 包使用（`updateMaxKeyFromNative` 是包内可见） |
| `NativeA13Write.java:335-340`（`appendFileBytes`） | `check(rc, ...)` 成功后、`return outKey` 前：`table.updateMaxKeyFromNative(outKey.get(JAVA_LONG,0))` |
| `NativeA13Write.java:253-255`（`appendEntry`） | `check` 后 `table.updateMaxKeyFromNative(key)`（key 即 `outKey`，见 `:251-255`） |
| `NativeA13Write.java:217-218`（`putEntries`） | `check` 后 `if (names.length > 0) table.updateMaxKeyFromNative(names.length - 1)`（内核按 0..n-1 稠密写，`AddressMapDBAdapterV1.java:155-168`） |
| `MemoryMapDBBase.java:797-800`（`runStructure` commit 后） | 在 `adoptRowRootsFromNative(...)`（`:797`）之后、`if (!commit.ok())`（`:798`）**之后**，对两张表各调一次 `NativeMemoryView.syncMaxKeyFromNative(memBlockTable / subBlockTable)`。放在 ok 之后即可：拒绝时内核没抬 mark，`key_state` 返回旧值，调用是 no-op；若要求“半途失败也回灌”，可移到 `:798` 之前（与 adoptRoot 同位置，语义是“以内核当下状态为准”） |
| 可选加固（不属最小集） | `mem_struct.rs:2108-2154` 的 `commit_plan` 对“新键”加一次占用拒绝（复用 `alloc_put_key` 的检查思路，返回 `GN_E_DUPLICATE_KEY`），把“静默覆盖”降级为“显式失败” |

**为什么不会破坏既有判据**

- 采纳的值 = 内核**已经写进列 7** 的值（`persist_max_key`），所以 `flush` 之后 master 行的字节与“内核写完那一刻”一致，而不是引入新值。
- `updateMaxKeyFromNative` 只在“更大”时改并置脏（`:370-372`）；内核拒绝/回滚时不变，等于 no-op。
- 不新增 ABI：`gn_table_key_state` 早已绑定（`NativeTableStorage.java:1119-1131`、`:2194`），A13 的 `out_key`/`out_root` 也早已存在。
- 唯一需要复核的既有判据：master 行会不会因为“从脏变不脏/从不脏变脏”而出现在 digest 里。DA232 已在 C11 路径做过同样的事且两语料 digest 全 MATCH，可作为先例；本轮测试计划里仍要求显式比对 master 行逐字段。

**需要什么测试**

1. Java（需 JVM + DLL + 三开关）：`createFileBytes` → 断言 `table.getMaxKey() == key`；`endTransaction(true)` → 关库重开 → 再 `createFileBytes`，断言键递增且不抛 `IllegalStateException`，断言 `表列7 == gn_table_key_state.max`。
2. Java（同前置）：建块 → `split` → 断言 `Memory Blocks`/`Sub Memory Blocks` 两表 `getMaxKey()` 均等于内核 `key_state.max`；保存重开 → 再 split → 断言子块总数与 `parent id` 无覆盖（对齐 DA232 的 `blocks/subs/parentKeys/orphanBlocks` 四项口径）。
3. Java：`appendBaseAddress` / `setEntries` 后断言 `getMaxKey()`（对应 D020）。
4. Rust（无 JVM 可做）：`commit_plan` 用“已占用的显式键”提交，钉住当前 insert-or-replace 行为；若采纳可选加固，则改为断言 `GN_E_DUPLICATE_KEY`。
5. 回归：npp/node 现有关账判据（main/index/payload digest）重跑；若 master 行出现差异，逐字段确认**只有列 7 被抬正**。

### G2（D034）

**改动点**：`MemoryMapDBBase.java:797` 之后对两张表各调 `noteNativeWrite()`（经 `NativeMemoryView` 加一个同型转发）；`NativeA13Write.java:335`（File Bytes）、`:217`/`:253`（Address Map）各调一次 `noteNativeWrite()`。只动 `modCount`，**不动** `recordCount`（计数改由 `getRecordCount()` 问内核）。

**不改**：`adjustRecordCountFromNative`。理由：`getRecordCount()` 对原生表已改问内核（`Table.java:1016-1032`），计数对外正确；而写回列 6 会改 master 行字节，属于“会动既有 digest”的改动，应单独立项，不进最小集。

**为什么安全**：`noteNativeWrite()` 只 `++modCount`（`Table.java:389-391`），不落盘；迭代器只会在需要时多 re-seek 一次。

**测试**：Java —— 在 `Memory Blocks` 上开迭代器 → 做一次 split → 断言 `modCount` 变化且迭代不跳行（对照重开后的行集合）；断言 `getRecordCount()` 等于 `iterator()` 计数。

### G3（D001/D002/D004/D005）

**改动点**

| 文件:行号 | 改法 |
|---|---|
| `DBRecord.java:140-143` | 删除实例短路，让 `hasSameSchema(Schema)` 恒走 `:144-155` 三项检查。对“同实例”的记录，三项检查恒真（列数/键类/列类型都由该 schema 决定，`acceptsColumnValue` `:171-174` 允许子类），因此**行为不变**，只是不再有“因为同一个对象所以跳过”的语义漏洞 |
| `DBRecord.java:108-125` 与 `:127-157` | 两个同名方法补 javadoc 钉死语义：`hasSameSchema(DBRecord)` = 精确类比较（读类型判定用，`InstructionDB.java:135`/`DataDB.java:116`/`CodeManager.java:3754` 保持不动）；`hasSameSchema(Schema)` = 写准入用。这就是 D003 缺的那份落字 |
| `NativeTableStorage.java:1435`、`DBRecordCodec.java:80/100/134` | 不改代码；短路删除后它们自动变为“真检查” |
| `Table.java:1710-1752`、`:1759-1799` | **建议改但需 owner 裁定**：在两处入口加同一句 `if (!record.hasSameSchema(schema)) throw new IOException(...)`，让 Java 路径与原生路径对同一输入给同一答案（D001 的字面诉求）。风险是“以前能写进去的跨 schema 记录现在会被拒”，属对外行为收紧 |

**为什么不破坏既有判据**：前三行是零行为变更的加固（同 schema 记录必然通过）；第四行是唯一有外部可见影响的点，必须由 owner 裁定后再做——本轮只出设计。

**测试**：`DBRecord` 单测矩阵——同实例 / 等价新实例 / 少一列 / 键类不同 / `BinaryCodedField` 进 `BinaryField` 列；断言 `hasSameSchema(Schema)` 在“等价新实例”上返回 true、在“少一列/键类不同”上返回 false；再对两个后端跑同一组记录，断言接受/拒绝一致（若采纳第四行）。

### G4（D038）

**改动点**：`NativeA13Write.java:200`（`putEntries`）、`:242`（`appendEntry`）、`:283`（`appendFileBytes`）各加首行 `table.getDBHandle().checkTransaction();`（`Table.getDBHandle()` `:425-427` 已存在）；`MemoryMapDBBase.java:720` 首行加 `dbHandle.checkTransaction();`（`dbHandle` 字段在类内可见）。

**为什么安全**：产品调用点都在 ProgramDB 事务内（导入/分析由事务包裹；`Table.putRecord` 的 `checkTransaction` `:1544` 是同一前提的既有证明）。现有 A13 测试都显式 `startTransaction`（`FileBytesA13CreateTest.java:113-114`、`:148-150`、`:350`），不会被新守卫打断。

**测试**：Java —— 事务外调 `appendFileBytes`/`runStructure` 断言抛 `NoTransactionException`；事务内同调用成功。

### G5（D044）

**改动点**：`Table.java:2075-2081` 删除 `if (!result) { result = nativeAnyKeyAtOrBefore(storage, endKey); }` 整段，直接 `return result;`；`nativeAnyKeyAtOrBefore`（`:1953-1962`）随之无引用，一并删除。

**为什么安全**：Java 分支的 `result=true` 只出现在真的删除之后（`:2109`、`:2134`、`:2154`），所以原生分支的“零命中补 true”本就是错的；删掉后两后端语义一致。现有消费者全部忽略返回值（见 §1.1），因此没有下游需要迁移。

**测试**：Java + 开关 —— 长键原生表插 `key=1`，`deleteRecords(100,200)` 断言 `false`，并与 Java 后端同场景对照；再补“部分命中”“全部命中”“空表”三例。

### G6（D027）

**改动点**：新开一个独立计数器（例如 `NativeWriteCounters` 里加 `structFallback`，与 `fallbackWarnings` 分开），在 `MemoryMapDBAdapterV3Base.java:228-246`（view/snapshot 不可用返回 null）与 `:257-260`（内核拒绝后回落 Java）各 `+1`。

**为什么安全**：不改 `fallbackWarnings` 的定义与自增点，不动既有读数；新指标从 0 起算。同时在 javadoc 里写明“`fallbackWarnings` 只覆盖索引维护；内存侧 `getMemFallbackWarnings` 自 C7 起恒 0（`MemoryMapDBBase.java:469-478`）”，把“指标覆盖面”这件事钉住（这本身是 D027 的一半诉求）。

**测试**：Java —— 让内核拒绝一次 C11 建块，断言新计数器 +1 且 `fallbackWarnings` 不变。

### G7（D011）

**改动点**：`Table.java:1613` 的 `writer.put(keyBytes, body)` 捕获“内联放不下/间接体”这一类内核错误码，转成 `return false`（走 `:1610-1611` 已有的回落语义），而不是抛 `IOException`。错误码映射在 `NativeFieldKeyTable.java:304` 的 `check` 附近按“可回落 / 不可回落”两分类。

**为什么安全**：回落后走 Java `putFieldKeyRecord`，行字节与开关关时一致（A13/LS-5c 的“开关关 = 今天的行为”口径）；不可回落的错误仍抛，不吞错。

**测试**：`CallingConventionDBAdapterV0` 单测——超长名字 + 开关开 → 成功且走 Java；开关关 → 字节一致；可回落/不可回落两类错误各一例。

---

## 5 最小复现（排前 3：D018、D016、D015）

### R1 — D018（结构 split 后重开 → 新子行复用旧键覆盖）

需要 **JVM + 内核 DLL + 三表开关**（`nativeBufferMgr` / `nativeManaged` / `nativeTable`）。无 JVM 只能验内核侧一半。

1. 建 Program，`-Dghidra.db.nativeBufferMgr.enabled=true -Dghidra.db.nativeManaged.enabled=true -Dghidra.db.nativeTable.enabled=true`。
2. **同一个事务里**做两件事（顺序不能换，这是让 master 记录变脏的关键）：
   - `memory.createInitializedBlock("A", addr, 0x1000, ...)`：走 C11，`adoptRowRootsFromNative` 与 `adoptMaxKeyFromNative`（`MemoryMapDBAdapterV3Base.java:256-270`）把记录置脏；
   - `memory.split(blockA, addr.add(0x800))`：`runStructure` 只 adopt 根（`MemoryMapDBBase.java:797`），内核把列 7 抬高并持久化（`engine.rs:3707-3717`），Java 镜像仍停在建块时的值。
3. `endTransaction(true)` → `MasterTable.flush()` 用建块时的旧值盖回列 7（`MasterTable.java:215-222`）。
4. 关库、重开；此时 `bind_master` 读到的 `max` 比 split 已写出的块键小（`engine.rs:3651-3674`）。
5. `startTransaction` → 再 `split` 一次（或在同一块上加子块）：新键 = 旧 max+1，正好是第 2 步 split 已经占用的键；`put_body` 是 insert-or-replace（`mem_struct.rs:577-596`、commit 写行 `:2108-2154`），**不报错**。
6. 断言：`Sub Memory Blocks` 子行总数 = 旧数 + 新增数、`parentKeys` 无孤儿、`key=0` 的 Parent ID 未被改写（DA232 口径：`blocks/subs/parentKeys/orphanBlocks`）；出现孤儿或 Header 子行 Parent ID 变化即复现。
7. 对照：把第 2 步换成“两次 C11 建块”（走已修的 `alloc_put_key` + adopt）→ 不出现；证明差异只来自 `runStructure` 的缺 adopt。

无 JVM 的内核侧一半：Rust 测试里手工把 master 记录列 7 改成 `i64::MIN` 后 `bind_master`，再 `alloc_key` → 得到 0；对已存在 `key=0` 的行 `gn_table_put` → 不报错、`inserted=false`（即覆盖），与 `mem_struct.rs:577-596` 一致。

### R2 — D016（File Bytes 建行后重开 → 键复用）

需要 **JVM + DLL + 三表开关 + `ghidra.db.nativeA13Write.enabled=true`**。

1. 打开空库，`FileBytes.createFileBytes("a", 0, 16, ...)` → 记返回键 `k0`（`NativeA13Write.appendFileBytes` 的 `outKey`）。
2. **同事务内**断言 `table.getMaxKey() == k0`（当前应为 `Long.MIN_VALUE`，即失败点）。
3. `endTransaction(true)` → 关库 → 重开。
4. 再 `createFileBytes("b", 16, 16, ...)`：
   - A13 仍开：内核 `put_body_with_allocated_key` 的 `lookup_body(0)` 命中（`engine.rs:3597-3600`）→ 抛 `IllegalStateException`（`gn_fb_append_row` 的 `-12`）。
   - A13 已关但表开关仍开：`table.getKey()` → `allocKey` → 0（`NativeTableStorage.java:1076-1089`）→ `putRecord` → `putNativeRecord` → `storage.put` 的 insert-or-replace → **静默替换** `k0` 行（`PutResult.found=true`，不抛）。
5. 断言：重开后 `File Bytes` 行数 = 1（应为 2）、`k0` 行的 `Filename` 是否被改成 `"b"`。
6. 对照：把第 2 步的 `getMaxKey()` 断言行修好（G1）后，第 4 步得 `k0+1`，行数 2。

### R3 — D015（列 7 被 flush 盖回；与 R1/R2 同一次实验的“落盘层”观察）

需要同上（用 R1 或 R2 任一条跑一次即可）。

1. 在 R1 第 3 步之后、`endTransaction(true)` 之前，读三处：内核 `gn_table_key_state` 的 `max`、`Table.getMaxKey()`、master 记录列 7（经 `TableRecord` / 原生 reader）。
2. `endTransaction(true)`（触发 `DBHandle.java:552-554` → `MasterTable.flush()`）。
3. 再读 master 记录列 7：断言它**等于第 1 步的 `Table.getMaxKey()`**（旧值），而不是内核 `key_state.max` —— 这就是“Java 覆盖内核”的直接证据。
4. 关库重开 → `bind_master` 读回的 `max` 等于旧值（`engine.rs:3651-3674`）→ 下一步分配即撞键。

本复现只观测、不改语义；修好 G1 后第 3 步两侧应相等。

---

## 6 “查不到 / 缺落字”清单（不许拿“设计可能就是这样”放过）

| 项 | 缺什么 | 影响哪条 |
|---|---|---|
| 列 7 的权威裁定 | 只有 DA232 的**散文**（`decision-log-da153-slices.md:2819`“`MasterTable.flush()` 未动”），契约里没有“Java 镜像必须追平内核持久值”的条款 | D015（修法依据） |
| `hasSameSchema` 两个重载各管什么 | 无任何落字；`D003` 因此判“无法判定” | D001/D002/D004/D005 |
| Java 写路径是否也要做准入校验 | 无落字；只在 `Table.java:1715`、`:1764` 留了 `// ?? Do we need to validate record against schema` | D001（G3 第 4 行） |
| “直写 seam 是否必须在事务内” | 无落字；A13/结构入口都没有 `checkTransaction`，也没写“由上层保证” | D038 |
| `fallbackWarnings` 的定义域 | 无落字说明它只覆盖索引维护；内存侧同名指标自 C7 恒 0（`MemoryMapDBBase.java:469-478`） | D027 |
| npp/node 导入期结构操作计数 | 仓库里没有“导入期 split/join 次数”的证据（只有块数/子块数），所以 D018 的“导入可达”只能判**否**，不能判“是” | D018 |
| 字段键内联容量上限 | Java 侧没有该常量，只有内核拒绝（`engine.rs:1781-1782`）；G7 的预检查因此只能靠错误码分类 | D011 |

---

## 7 交付物校验

| 文件 | 字节数 | sha256 |
|---|---:|---|
| `triage.tsv` | **7,890** | `ce53fd6a8c1ab388c174c254481ce2eb600c337838414849ea2ff41c18c10854` |
| `REPORT.md`（第 1–261 行，即本节之前） | **28,899** | `bd331cbff20a81b4e0fe2d1f444208a2b6a008a24d12ff70c67ba39d1a06b4c9` |

全文件（含本节）的字节数与 sha256 写在交付消息里——本节一旦写入自身哈希就会失效，故按“截至本节之前的正文”给出可复核值。

复核命令：

```bash
cd /trae/shared/agv2_71d9804228987618ad97e6bef34805d1fdb15ef9/write-semantics-triage
wc -c triage.tsv REPORT.md
sha256sum triage.tsv REPORT.md
head -n 261 REPORT.md | wc -c
head -n 261 REPORT.md | sha256sum
```
