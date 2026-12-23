# 原生写路径 vs Java 写路径：语义差比对报告

- 仓库：`ghidra`（team registration83d36ef9b4ddb682210bcefac9c68d7d2b37fb86）
- 基线：`master 2dca27087c9ec5c10509ed37a06e5459465e8609`（本任务开始时 `git rev-parse HEAD` 与该值一致，工作区无改动）
- 方式：纯只读静态比对。未改代码/文档/分支，未跑构建，未跑测试，未写 patch。
- 结论粒度：每一条都给出 `文件:行号`，可直接从基线源码读出；分类只用四个值：**等价 / 有意差异 / 疑似缺陷 / 无法判定**。
- 明细表：[`divergences.tsv`](./divergences.tsv)（48 行，11 列，UTF-8，Tab 分隔）。

## 0. 比对对象与边界

“Java 写路径”指 `Ghidra/Framework/DB` 的 Java B+ 树实现：`Table.putRecord/putLongKeyRecord/putFieldKeyRecord`、`LongKeyRecordNode`/`FixedRecNode`/`VarRecNode`、`Table.deleteRecord/deleteRecords/deleteAll`、`IndexTable`/`FieldIndexTable` 的 Java 维护分支。

“原生写路径”指同一层里绕过 Java 节点、直接落内核的入口，共五类：

1. 路由到 `NativeTableStorage` 的常规写：`Table.putNativeRecord`（`Table.java:1669-1703`）、`deleteNativeRecord`（`Table.java:1868-1892`）、`deleteNativeAll`（`Table.java:1903-1920`）、`deleteRecords(long,long)` 的原生分支（`Table.java:2066-2083`）。
2. 定长字段键写入：`Table.putRecordNativeFieldKey`（`Table.java:1587-1625`）→ `NativeFieldKeyTable`。
3. 索引维护直写：`FieldIndexTable.tryNativeMaintain`（`FieldIndexTable.java:313-346`）→ `NativeFieldKeyTable.put/delete`。
4. A13 行写：`NativeA13Write.appendFileBytes/appendEntry/putEntries`（`NativeA13Write.java:200-342`），内核侧 `file_bytes_row.rs:240`、`engine.rs:3587-3611`。
5. 结构元数据写：`NativeMemoryView.addBlockNative` 与 `MemoryMapDBBase.runStructure` 的 plan→commit→abort（`MemoryMapDBBase.java:720-812`），C11 的 `MemoryMapDBAdapterV3Base` 路径（`MemoryMapDBAdapterV3Base.java:226-289`）。

内核代码基线在 `native/ghidra-native`（持久引擎 `src/db/btree/engine.rs`；lib 引擎 `src/db/table.rs`）。**注意**：`src/db/table.rs` 是 `cfg(test)`/`test-table-engine` 的进程内 BTreeMap 引擎（`ffi_table.rs:10-12` 自己写明），生产路径是 `btree::engine`；本报告以 `engine.rs` 为准，`table.rs` 只在对照 flat 语义时引用。

## 1. 两条已知缺陷在基线的落点

### 1.1 `DBRecord.hasSameSchema` 被复用成原生写准入（缺陷 #1）

事实链：

- `DBRecord.hasSameSchema(Schema)` 首行是实例同一性短路：`if (otherSchema == this.schema) return true;`（`DBRecord.java:140-143`），短路掉列数（`:144-146`）、键类型（`:147`）、列类型（`:150-155`）三项。
- 原生写准入直接调它：`NativeTableStorage.put` 第一行 `if (!record.hasSameSchema(schema)) throw ...`（`NativeTableStorage.java:1433-1437`）；`DBRecordCodec.encode` 三个重载也都调它（`DBRecordCodec.java:79-82`、`:99-102`、`:132-135`）。
- Java 写路径完全不调：`Table.putRecord` 只分派（`Table.java:1542-1560`），`putLongKeyRecord` 明确留着 `// ?? Do we need to validate record against schema`（`Table.java:1715`），`putFieldKeyRecord` 同样（`Table.java:1764`）。

判定与后果：

- **D001/D002/D004 疑似缺陷**。写准入是否生效取决于“记录是不是用表 schema 这个实例造的”，而不是记录内容；同一个 `putRecord` 调用，Java 后端静默接受、原生后端拒绝（或反之）。这正是“导入成功、重开后写入才崩”的机制：导入阶段表还是 Java 后端，重开后表被选中原生后端，下一次写才触发准入。
- **D003 无法判定**：两个同名重载 `hasSameSchema(DBRecord)`（精确 `getClass()`，`DBRecord.java:114-125`）与 `hasSameSchema(Schema)`（`getFieldType()` 相等 + `isAssignableFrom`，`:140-157`、`:171-174`）对“同一 schema”给出不同答案；仓库里查不到“写准入该用哪一个”的落字。
- **D007 有意差异**：定长叶子 Java 侧不校验体长（`FixedRecNode.java:133-156`），内核校验（`engine.rs:2573-2576`）。但当前唯一写入口下不可达，因为同实例短路/Schema 重载已先保证同 schema；作为结构性差异保留。

### 1.2 `maxKey` 回灌与 `MasterTable.flush()` 覆盖（缺陷 #2）

事实链：

- 键分配双方一致：Java `getKey()` = `maxKey==Long.MIN_VALUE?0:maxKey+1`（`Table.java:1088-1090`），内核 `next_key_after` 同式（`engine.rs:3520-3526`），`alloc_key` 是纯读（`engine.rs:3556-3568`）。
- **列 7 有两个写者**：内核每次抬高 maxKey 直接改写绑定的 master 记录列 7 并持久化（`engine.rs:3707-3717`、`:3754-3775`）；Java 侧把 maxKey 存在 `TableRecord` 的 `DBRecord` 里，提交时 `MasterTable.flush()` 把脏 master 记录整条写回（`MasterTable.java:215-222`、`DBHandle.java:552-559`）。
- master 表本身不走原生：`NativeTableStorage.isWhitelisted` 按 schema 实例等于 `TableRecord.getTableRecordSchema()` 直接排除（`NativeTableStorage.java:613-618`）。于是内核和 Java 各自用自己的引擎写同一棵 master 树。
- 常规路由写有回灌：`putNativeRecord` 在写后 `if (maximumKey < recKey) { ... tableRecord.setMaxKey(...) }`（`Table.java:1695-1698`），会令 master 记录变脏并带上新值，**这条路径暂时自洽**。
- 但直写 seam 只有根回灌、没有 maxKey 回灌：
  - A13 File Bytes：`appendFileBytes` 调 `adoptRoot`（`NativeA13Write.java:335`、`:397-401`），返回内核分配的键（`:340`），全程没有 `adoptMaxKeyFromNative`。内核侧 `put_body_with_allocated_key` 已持久化列 7（`engine.rs:3587-3611`）。
  - A13 Address Map：`appendEntry/putEntries` 同样只 `adoptRoot`（`NativeA13Write.java:217`、`:253`）。
  - 结构操作：`runStructure` 只 `adapter.adoptRowRootsFromNative`（`MemoryMapDBBase.java:792-797`），键池来自 `adapter.nextNativeBlockKey()/nextNativeSubKey()`（`:755-764`、`MemoryMapDBAdapterV3Base.java:802-809`，底层就是 `Table.getKey()`），**没有 adoptMaxKey**。
  - 对照：C11 `addBlockNative` 已修，显式 adopt 两表 maxKey（`MemoryMapDBAdapterV3Base.java:262-270`），注释写明“不 adopt 会被旧值盖回”。

判定与后果：

- **D015 疑似缺陷**（列 7 权威不明）、**D016/D017/D018 疑似缺陷**（具体未回灌入口）。触发条件统一为：直写路径抬高内核 maxKey → 该 master 记录因根回灌变脏 → 提交时 `MasterTable.flush()` 用 Java 内存旧值整条覆盖列 7 → 重开 `bindMaster` 读回旧值（`engine.rs:3651-3674`）→ `getKey()` 重新从旧值+1 分配，与内核已写行相撞。
- **D018 与用户描述的“新子行复用 key=0 覆盖原 Header 子行”同型**：SPLIT 在 plan 阶段用 `Table.getKey()` 取到新 block/sub 键，commit 用这些键写行；Java 只回灌根。回灌根只有在根确实变化时才把 master 记录弄脏（`Table.java:348-353`），因此触发条件是“split/join 产生新键且行表根随之变化”。C11 的 addBlock 已按同一模式修好，说明修复模式存在但未推广到 `runStructure`。
- **D019 等价（已修样本）**；**D020 疑似缺陷**：`Table.getMaxKey()` 只读 Java 镜像（`Table.java:1061-1063`），上述直写后对外可见值与 `getKey()` 的实际依据不一致。
- **D036 无法判定**：内核 `bind_master` 只记录一次 `master_root`（`engine.rs:3651-3674`），`persist_max_key` 只检查“自己这次重写没有移动根”（`:3768-3773`），不感知 Java flush 已移动的根；master 表 flush 是否会分裂/移根，缺落字与证据。

## 2. 六个语义面

### 2.1 写准入校验（D001–D012）

| 事实 | 位置 | 判定 |
|---|---|---|
| Java 长键/字段键 put 不做 schema 校验 | `Table.java:1710-1752`、`:1759-1799` | 疑似缺陷（D001） |
| 原生 put 用 `hasSameSchema`，首行实例短路 | `DBRecord.java:140-143`、`NativeTableStorage.java:1435` | 疑似缺陷（D002） |
| 两个同名 `hasSameSchema` 语义不同 | `DBRecord.java:114-125` vs `:140-157` | 无法判定（D003） |
| 列数：原生查、Java 不查 | `DBRecord.java:144-146` | 疑似缺陷（D004） |
| 键类型：原生精确类比较，Java 只取 long | `DBRecord.java:147`、`LongKeyRecordNode.java:316`、`ByteField.java:171` | 疑似缺陷（D005） |
| `setField` 只比编码类型，允许 BinaryCodedField | `DBRecord.java:202-208`、`:171-174` | 等价（D006） |
| 定长体长度：Java 不查，内核查 | `FixedRecNode.java:133-156`、`engine.rs:2573-2576` | 有意差异（D007） |
| 变长/链式体：两侧都支持 | `VarRecNode.java:284-305`、`leaf_var.rs:224-240` | 等价（D008） |
| 字段长度上限：Java 无上限，内核 i32 | `StringField.java:104-113`、`leaf_var.rs:224-226` | 有意差异（D009） |
| 稀疏列/null：同一份 Java 编解码 | `SparseRecord.java:27-94`、`DBRecordCodec.java:242-264` | 等价（D010） |
| 字段键写入拒绝大/间接体，且不回退 | `engine.rs:1781-1782`、`CallingConventionDBAdapterV0.java:167-173` | 疑似缺陷（D011） |
| 字段键原生写拒绝带索引表 | `Table.java:1598-1601` | 有意差异（D012） |

补充：内核打开表时把 `field_types` 只当句柄元数据保存（`engine.rs:705-727`），**不用它校验行体**；行体校验只有定长长度一项（`:2573-2576`）和字段键形态（`:1693`、`:1706`）。因此“变长体结构是否合法”在原生侧不比 Java 更严，俩边都依赖 Java 编解码。

### 2.2 键分配（D013–D022）

- 分配器与公式：两侧都是“高水位+1、纯读、不预留”（`Table.java:1088-1090`、`engine.rs:3520-3526`、`:3556-3568`）。**等价**（D013）。
- 抬高时机：成功 put 时抬，替换也抬，删除不降，`deleteAll` 才重置（`Table.java:1695-1698`、`engine.rs:3707-3717`、`:3112-3199`、`:3636-3645`）。**等价**（D014/D021/D022）。
- 回灌/持久化时机：路由写走 Java 镜像 + flush；内核走 `persist_max_key`。**双写者**（D015）。
- 直写 seam：A13 File Bytes/Address Map、结构 SPLIT 三条未回灌，C11 addBlock 已回灌（`NativeA13Write.java:335`、`MemoryMapDBBase.java:797`、`MemoryMapDBAdapterV3Base.java:267-269`）。前三条 **疑似缺陷**（D016/D017/D018），第四条 **等价**（D019）。
- 删除后不复用；`deleteAll` 后从 0 重新开始，两侧一致（D021/D022）。

### 2.3 索引维护（D023–D029）

- 触发点：Java `insertedRecord/updatedRecord/deletedRecord`（`Table.java:628-670`、`LongKeyRecordNode.java:314-355`）与原生 observer 顺序一致（`Table.java:1674-1689`、`TableStorage.java:154-158`）。**等价**（D023/D024）。
- 原子 observer：内核导出 `gn_table_put_observed`（`ffi_table.rs:678-706`），但 Java 侧未绑定（全仓 grep 无引用），原生仍用默认 `get()+put()` 两步。语义在 `DBHandle` 锁下等价，属**设计意图未落地**（D023 备注）。
- 失败处理：`FieldIndexTable.tryNativeMaintain` 捕获异常、计数、回落 Java（`FieldIndexTable.java:339-345`）。**有意差异**（D025）；部分是异常前内核可能已移动根，回落的根同步**无法判定**（D026）。
- `fallbackWarnings` 覆盖：只在 `tryNativeMaintain` catch（`:340`）、`NativeFallbackFieldIterator.java:207` 和若干 `recordUnsupported` 分支；**A13/结构直写完全不计数**（D027）。
- 无维护路径：A13 与结构直写不经 `Table` 回调，也不自维护索引（D028）。这些表是否可能带二级索引，仓库里查不到落字，判 **无法判定**，不直接判缺陷。
- 字段键原生写显式拒绝带索引表（D029）。

### 2.4 根与结构元数据（D030–D037）

- 根回灌：路由 put（`Table.java:1691-1694`）、字段键 put（`:1615-1618`）、索引维护（`FieldIndexTable.java:320-325`）、直写 seam（`NativeA13Write.java:397-401`、`MemoryMapDBBase.java:797`、`MemoryMapDBAdapterV3Base.java:786-789`）都在做。**等价**（D030–D033）。
- `adopt*FromNative` 家族：`updateRootBufferIdFromNative`（`Table.java:348-353`）、`updateMaxKeyFromNative`（`:369-374`）、`noteNativeWrite`（`:389-391`）、`adjustRecordCountFromNative`（`:406-412`）。直写 seam 普遍只调第一个；后三个只在 C11 addBlock / FieldIndexTable 调用（D034）。**疑似缺陷**：活跃 Java 迭代器可能因 `modCount` 未动跳过相邻行（与 DB46 batch 5 同类），master recordCount 漂移。
- undo/redo：`tableRecordChanged` 重读 root/count/maxKey（`:458-474`），`reloadTables` 对所有存活表 `resetNativeStorage`（`DBHandle.java:1128-1156`）；内核 `reset_tables_on_bmgr` 置 `max_key_dirty`（`engine.rs:418-443`）。**等价**（D035）。
- master 根与内核绑定：**无法判定**（D036）。
- 空表根 = -1：两侧一致（D037）。

### 2.5 事务与回滚（D038–D042）

- 事务前置：`Table` 路由写都 `db.checkTransaction()`（`Table.java:1544`、`:1809`、`:928`；`DBHandle.java:422-440`）；**直写 seam 本层不检查**（`NativeA13Write.java:283-342`、`MemoryMapDBBase.java:720-740`）。**疑似缺陷**（D038）：直写可在无 Java 事务下落页，直到下一次 checkpoint 被静默提交。
- undo 粒度：以 Java 事务 checkpoint 为界，`bufferMgr.undo(false)` + `reloadTables`（`DBHandle.java:541-573`、`:673-687`）；内核行写落在同一 native buffer 管理器的页/日志，`gn_bmgr` 统一回退。**等价**（D039）。
- 结构操作：plan 只读、commit 写两表并回根、任何退出 `finally structAbort`（`MemoryMapDBBase.java:790-811`、`NativeMemoryView.java:3574-3635`）。**有意差异**（D040）：这是 Java 事务内部新加的两阶段边界，commit 半途失败会先 adopt 根再抛。
- 批量写：`adoptRoot` 在 `check` 前执行（`NativeA13Write.java:397-401`），失败批也把根对齐到回滚后状态。**有意差异**（D041）。
- pin：提交/回滚前 `flushNativePins()`（`DBHandle.java:547-551`），会话模式可设 pin limit（`NativeTableStorage.java:671-703`）。**无法判定**（D042），缺“所有直写都成对释放”的落字。

### 2.6 删除（D043–D048）

- 单条删除：root<0 返回 false、非长键表抛 IllegalArgumentException、删空 root=-1；两侧一致（`Table.java:1807-1855`、`:1868-1892`、`engine.rs:3159-3185`、`:3258-3262`）。**等价**（D043）。
- **区间删除返回值疑似缺陷（D044）**：原生在“区间内一条未删”时返回 `nativeAnyKeyAtOrBefore(storage,endKey)`（`Table.java:2080`），实现是查 `[Long.MIN, endKey]` 是否有键（`:1953-1962`）。表中只有 key=1、调用 `deleteRecords(100,200)` 时，Java 走 `putLongKeyRecord` 对应节点返回 false（`Table.java:2092-2123`），原生返回 true。调用方用返回值判断“范围是否已处理”会得到相反结论。最小复现：原生长键表插入 key=1 后调 `deleteRecords(100,200)`，开关前后对比。
- 字段键区间删除无原生分支（`Table.java:2197-2316`），但字段键表本身不会被选中原生 storage（`DBRecordCodec.isSupported` 要求 `useLongKeyNodes`，`DBRecordCodec.java:242-245`），只有 `putRecordNativeFieldKey` 一个写 seam。**有意差异**（D045）。
- `recordCount`：Java 用 `nodeMgr.releaseNodes()` 增量（`Table.java:1844-1852`）；原生 clamp 到 0（`:1884-1890`）。**有意差异（有副作用）**（D046）。
- `deleteAll`：Java 整树 `rootNode.delete()` + 索引 `deleteAll`（`:926-960`）；原生逐键删 + 重置 + `clearKeys`（`:1903-1920`）。最终状态**等价**（D047）。
- `deleteTable`：先删索引、`deleteAll`、`deleteTableRecord` 要求 root<0（`DBHandle.java:1264-1281`、`MasterTable.java:111-134`）；原生 `deleteAll` 满足前置。**等价**（D048）。

## 3. 统计

| 判定 | 条数 |
|---|---|
| 等价 | 20 |
| 有意差异 | 9 |
| 疑似缺陷 | 14 |
| 无法判定 | 5 |
| 合计 | 48 |

疑似缺陷按面分布：写准入 5（D001/D002/D004/D005/D011）、键分配 5（D015/D016/D017/D018/D020）、索引维护 1（D027）、根与结构元数据 1（D034）、事务 1（D038）、删除 1（D044）。

## 4. 无法判定与“查不到”清单

| 项 | 卡在哪 |
|---|---|
| D003 两个 `hasSameSchema` 该用哪个 | 缺写准入判据的落字；两个重载都在产品代码里可达 |
| D026 内核字段键写失败是否已落页 | 缺失败路径原子性说明与故障注入点；代码只保证异常前不回填 root |
| D028 直写表是否可能带二级索引 | `createTable(...,indexedColumns)` 调用点未见这些表，但没有“这些表永不建索引”的设计落字 |
| D036 master 根移动是否会通知内核 | 缺“Java flush 移动 master 根后内核如何重绑”的说明；master 行数少，无法从代码证明可达 |
| D042 原生 pin 是否全部成对释放 | 只有 `flushNativePins` 与 pin limit 的注释，缺逐入口清单 |

## 5. 复核方法与限制

- 所有行号取自基线工作区源码，直接 `Read` 即可复核；未依赖运行结果。
- 分类是静态判读：`疑似缺陷` 表示“两侧行为由代码可证明不同，且差异会造成可观察后果”，不等于已复现；tsv 的 `min_repro` 列给出最小复现思路，未执行。
- 已知盲区：`NativeDataTypeRowCodec`/`NativeDataTypeLeafRowCodec`/`NativeCodeRowCodec`（DataType/Code 专用编解码）只核到入口与错误映射，未逐字段比对；结构元数据（`mem_struct.rs` 的计划/提交细节）只核到 Java 侧调用边界与 maxKey/root 回灌，未展开内核行编码；这两块若需要，应单独立项。
- 与两条已知缺陷的关系：缺陷 #1 的机制（D001/D002）与缺陷 #2 的机制（D015/D018）都在基线仍可读出；D019 证明 #2 的修复模式已存在于 C11 addBlock 路径，但未覆盖 `runStructure` 的 SPLIT 与 A13 两条直写。
