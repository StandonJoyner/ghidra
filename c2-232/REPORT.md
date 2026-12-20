# C2 232 内核批：按调用链聚类与分批建议（只读设计）

- 基线：`master 87ba47e77fcefd43707068671f857ae99137022f`（本工作区 `git rev-parse HEAD` 实测一致）
- 性质：**只读设计**。未改产品代码、未改 `check-thin-shell.ps1` / 豁免表 / Ratchet 基线、未建分支、未 push。
- 输入：`c2-577/REPORT.md`、`c2-577/c2-577-hits.tsv`、`c2-577/c2-604-hits.tsv`、`c2-577/c2-604-577-removed.tsv`、`c2-577/c2h-797-all.log`、`c2-577/c2-live-all.log`；`docs/programdb/tools/c2-gate/README.md`（928/36 口径）。
- 标注：**【实测】**＝本次在给定 TSV/日志上实算，或在工作区源码上实读；**【引用】**＝只从既有文档读取，未复算；**【查不到】**＝没有可核对的数据，未用推断补。

---

## 0. 一句话结论

**232 这个数按报告算术成立，但按同一份 577 TSV 做行级复算是 246；差的 14 条可逐条指认（C2h 删掉的 27 行里有 13 行属 B 桶，B299 没相应减 13；另 1 条是 `isNativeReadAvailable` 的 A/C 判定边界）。**

按调用链聚类后：

1. 246 条里只有 **146 条是 C2 内核语义**；**100 条**应归 LS-2/LS-4/C11（块模型与地址集、FileBytes 生命周期、V3 schema 适配）。
2. **“便宜项”几乎已经被 C7/C11 吃完**：577 账里 15 条“开关/Java 回退分支”有 11 条在 master 上已不存在，剩余 4 条是 V3 建块的失败回退（删了就是把拒绝变成显式失败，属行为变更）。下一步的真实工作是 **DA199 已批的搜索/多字节两个新 ABI**、读路由与 FileBytes 影子的行为收敛，而不是“接线”。
3. 建议 4 批：**B1 搜索+多字节（39）→ B2 读路径（40）→ B3 写/FileBytes（35）→ B4 结构（32）**；B4 先把 3 条 overlay 命名归 LS-2 再开工。四批合计 146，正好等于重归属后的 C2 内核面。
4. `GN_ABI_VERSION` 现行 **`0x0001_0006`**（【实测】`native/ghidra-native/src/lib.rs:64`）；上述新导出全部 append-only、不改既有结构/错误码，按 DA199 先例**不需要 bump**；T2 冻结点按既有登记从 `0x0001_0006` 升 `0x0001_0007`（【引用】`STAGE-INDEX.md:65`）。

---

## 1. 口径校准：232 / 246 / 928

### 1.1 232 的来源与 14 条差额（【实测】）

`c2-577/REPORT.md:141-148` 的算法是：

```text
604 官方分桶 A280/B299/C25
C2h 删除 27 行（pushNativeFileBytesChains 16 + pushNativeMappedSubs 11）
577 = A253(280−27) + B299 + C25
232 = A253 − AdapterV3 R4 21
```

问题在“27 行全部来自 A 桶”这一步。按同一份文档 `C2-debt/CONTRACT.md` §2 的机械判定顺序，对 `c2-604-577-removed.tsv` 逐行复算：

| 604→577 删除的 27 行 | R1 | R2 | R3 | 合计 |
|---|---:|---:|---:|---:|
| A 桶 | 10 | 4 | 0 | **14** |
| B 桶 | 0 | 0 | 13 | **13** |

- 14 条 A = `pushNativeFileBytesChains` 的 R1 6 + R2 3，加 `pushNativeMappedSubs` 的 R1 4 + R2 1。
- 13 条 B = 两个方法里所有 `R3 unqualified NativeMemoryView`（`new NativeMemoryView.FileBytesChain`、`NativeMemoryView.SubSpec[]` 等）。

因此按行级应为：

```text
A = 280 − 14 = 266   （按 C2-debt §2 的证据口径在 577 TSV 上复算得 267；差 1 条是 604 分桶里一条 MB 行落在 A/C 边界）
B = 299 − 13 = 286   （复算 286，与官方 604 的 B299 减 13 一致）
C = 24               （官方 604 为 25；与上面同一条 A/C 边界行）
A − R4 21 = 245~246
```

**结论：232 是旧算术下的标签；行级口径是 246（A=267 时；若按 604 官方 A280 推则 245）。** 本报告后续所有簇计数用 **246**，并逐簇保留规则分布；涉及“232 口径”的地方单独注明。

> 为什么不能直接把 B299 当不变：27 行删除后 `MemoryBlockDB` 的未豁免从 159（604：A88+B65+C6）降到 132（577：A75+B52+C5，本次复算）。**A −13、B −13、C −1**，合计 −27；与删除清单复算的 A14/B13 差 1 条，落在 A/C 边界。`REPORT.md` 的“B 不变”假设与 `C2-debt` 自己的 B 桶明细（`pushNativeFileBytesChains` 8、`pushNativeMappedSubs` 6）互相矛盾，是本次差额的根因。

### 1.2 现行分母不是这条线的分母（【引用】+【实测】）

- 现行门禁：`unexempted=928 / files=36`，Ratchet `baseline=573`（键数，非命中数）——【引用】`docs/programdb/tools/c2-gate/README.md` §1、§4.3；本次未复跑脚本。
- **【实测】**解析 `c2-live-all.log`：928 条命中，其中 C2 家族 9 个文件 **625 条**，其余 **303 条**在 C2 文件族之外（`NativeEventDispatcher` 70、`MemoryMapDBAdapter` 31、`FileBytesAdapterV0` 27、`MemoryMapDBAdapterV0` 24、`FileBytesAdapter` 21、`MemoryMapDBAdapterV2` 17、子块类等）。303 不与 232 重叠，不能相减。
- **【实测】**当前 master 的 `MemoryMapDBAdapterV3Base.java` 有 R4 **22** 条（比 577 多 `ADDRESS_MAP_TABLE_NAME`），不是 21。若按现行树重算“−R4”，减数应是 22；本报告仍按 owner 已定的 21 做 232/246 口径，避免把新常量混进来。

### 1.3 577 行号与 master 行号不能混用（【实测】）

C2h 之后 `MemoryMapDB` / `MemoryBlockDB` / `AdapterV3` 已拆成 `*Base/*Wire/*Handle`，且 C7/C11 改了结构：

- 577 账里的 `setBytesJava`（2）、`putBytesJava`（1）、`nativeJoin` 分支（2）、`nativeDelete` 分支（1）、`nativeConverted` 分支（2）、`nativeRowCodec` 开关门（1）、V3 `isMappedOracleForTests` 门（2）在 master 上**已不存在**（【实测】`grep` 全树无这些符号/分支）。
- 因此簇表里“代表性命中”同时给 **577 行（账）** 与 **master 行（现状）**；二者不是同一行号，不能互抄。

---

## 2. 12 个调用链簇（合计 246）

> 计数为 577-A−R4 的行级结果，逐簇明细见 `clusters/K01.tsv`…`K12.tsv` 与 `c2-232-A-minus-R4.tsv`。“现行同簇读数”是从 `c2-live-all.log` 把当前同名/同族 owner 原始命中求和，**未重新分桶、含 B 类与新增面**，只作工作量上界，不是可减数。

| 簇 | 调用链 | 条数 | 规则分布 | 代表性命中（577 账 → master 现状） | 现行 native API | 现在走的路径（C7 后） | 现行同簇读数（上界） |
|---|---|---:|---|---|---|---|---:|
| **K01** | 读路由 + 单块读 | **38** | R1 24 / R2 4 / R7 10 | `MemoryBlockDB.java:595` `if (isNativeReadAvailable() && canRouteToNative(offset,1))` → `MemoryBlockDBBase.java:645`；`:624` getBytes → `:665`；`:693` canRouteToNative → `:740`；`:757` readNative → `:804` | **有** `gn_mem_get_into`（`view.getInto`，`:825`）；**无** 路由探测 | 先试内核 `getInto`；`-12` 时落 **Java 子块遍历**（`getBytesBody` `:686-690`，uninitialized 语义）；路由判定 `isNativeReadAvailable`/`canRouteToNative`/`indexOfSubBlockAt` 全在 Java | 59 |
| **K02** | 单块写 + 写前校验 | **14** | R1 11 / R2 3 | `MemoryBlockDB.java:857/863/888` storeSingleBlockNative → `MemoryBlockDBBase.java:896`；`MemoryMapDB.java:874` checkMemoryWrite → `MemoryMapDBBase.java:913` | **有** `gn_mem_put_into`（`:921`）；**无** 写权限/重叠校验导出（属产品语义） | `putInto`；`-12` 时按 `touchesUninitialized`/`isMapped` 分四种错误文案，**无 Java 重写**（C2e/C7）；`checkMemoryWrite*` 纯 Java | 28 |
| **K03** | 跨块写编排 | **11** | R1 8 / R2 3 | `MemoryMapDB.java:2406` setBytes 参数校验 → `MemoryMapDBBase.java:2368`；`:2568` prepareNativeWrite 循环 → `:2472` | **有** `gn_mem_put_bytes_at`（`:2401`）+ `gn_mem_addr_index_generation`（`:2393`）；**无** 批量“预热镜像”导出 | `setBytesBody` → `prepareNativeWrite`（Java 逐块 `ensureNativeImage`）→ `putBytesAt` → 状态分派 → `refreshFileBytesAfterNativeWrite`；`setBytesJava` 已删 | 16 |
| **K04** | FileBytes 影子 / 生命周期 | **17** | R1 11 / R2 6 | `MemoryMapDB.java:247` fileBytesModified → `MemoryMapDBBase.java:258`；`:267-300` refreshFileBytesAfterNativeWrite → `:278/:301`；`:1388` checkFileBytesRange → `:1438` | **部分有** `gn_mem_file_bytes_hits`（只计数，`NativeMemoryView.java:1473`）；**无** 回读内核写后节点表的导出 | 内核写后，Java 用行数据重建 FileBytes 视图（`fileBytesAdapter.refreshFileBytesAfterNativeWrite`），因为 `FileBytes` 缓存 Java 节点表。这是**真实 Java 影子**，不是纯计数 | 17 |
| **K05** | 镜像投影 span key | **2** | R1 1 / R2 1 | `MemoryBlockDB.java:1040` perm 计算 / `:1042` key 循环 → `MemoryBlockDBBase.java:1059` | **有** `gn_mem_set_block_addr` + `gn_mem_set_span_keys`（`:1073-1075`）；**无** 内核侧 key 派生 | attach/reload 后 Java 用 `AddressMapDB.getKey` 逐子块算 `[key(lo), key(hi)+1)` 再推；内核只存排序后的 long | 23 |
| **K06** | 字节搜索 | **21** | R1 11 / R2 10 | `MemoryMapDB.java:1755-1843` findBytes → `MemoryMapDBBase.java:1781/:1828`；`:1881-1935` match → `:1914` | **无**（DA199 已批 `gn_mem_search_open/step/close`，未实现） | 纯 Java：遍历 loaded/initialized 地址集，逐地址 `getBytesBody` 后做字节/掩码比较；`-i` 跳过优化也在 Java | 21 |
| **K07** | 多字节 / 字节序 | **18** | R1 9 / R2 9 | `MemoryMapDB.java:2204/2220` getShorts、`:2271/2287` getInts、`:2338/2354` getLongs、`:2614/2633/2653` setShort/Int/Long → `MemoryMapDBBase.java:2172-2347`、`:2507-2562` | **无**（DA199 已批 `gn_mem_get_multibyte`，未实现） | Java 先 `getBytesBody` 取字节，再按 `defaultEndian`/显式端序循环组装；setter 反向先 Java 打包再 `setBytesBody` | 18 |
| **K08** | 结构变更（建/删/移/并/转换/叠加空间） | **35** | R1 32 / R2 3 | `MemoryMapDB.java:1317-1362` createInitializedBlock → `MemoryMapDBBase.java:1280/:1362`；`:1646/1652` join → `:1675` + `:689 runStructure`；`:2795` removeBlock → `:2671`；`:1699/1728` convertTo* → `:1736/:1758`；`:2826-2846` checkRange → `:2722` | **有** `gn_mem_struct_plan/commit/abort`、`gn_mem_rebuild_from_tables`、`gn_mem_struct_add_block`；**无** overlay/地址空间创建（属 LS-2/Program 模型） | `join/split/delete/initializeBlock/uninitializeBlock` 全部走 `runStructure`（plan→commit→rebuild→`adapter.refreshMemory`→`initializeBlocks`→事件）；建块走 V3 `createBlockRowsThroughKernel` → `add_block`，失败回 Java 行写；overlay 命名/范围校验仍是 Java | 60 |
| **K09** | 块注册表 / 地址索引 / 全址集 | **22** | R1 14 / R2 8 | `MemoryMapDB.java:1215` getBlockById / `:977` getBlock / `:3163` `<class>` 派生集 → `MemoryMapDBBase.java:1010/:1069/:1100`、`:3071-3073`；索引推送 `:638` | **有** `gn_mem_set_addr_index` / `gn_mem_find_block` / `gn_mem_addr_set_ranges` / `gn_mem_addr_index_generation` / `gn_mem_invalidate_cache`；**部分有** `gn_mem_initialized_segments` | `pushNativeAddrIndex` 用 Java 块列表构 descriptor、排序后 `setAddrIndex`；`resolveBlockNative` 用 `findBlock`；但 `getBlockById`/`getBlock(name)`/`getBlocks` 仍遍历 Java `blocks`；`initialized/loaded/external/execute` 四个派生地址集仍在 Java（loaded/external/execute 无导出） | 52 |
| **K10** | 块模型 / 权限 / 簿记 | **42** | R1 20 / R5 19 / R2 3 | `MemoryBlockDB.java:337` setRead / `:561` setFlagBit → `MemoryBlockDBBase.java:610`；`:2938` toString / `:2956` equals → `MemoryMapDBBase.java:2837/:2855`；字段 19 条（MM 9 + MB 10） | **无**（也不应有：块模型/FLAGS 列是表门面语义） | `DBRecord FLAGS_COL` 读改写 → `adapter.updateBlockRecord`（`db.Table`）；字段是 Java 模型状态。**不属于 C2 内核面** | 109 |
| **K11** | 事件地址解码 | **1** | R1 1 | `MemoryMapDB.java:1208` `return space == null ? null : ...` → `MemoryMapDBBase.java:1252` | **有** `NativeMemoryView.decodeEventAddress` 静态解码 + `gn_mem_event_detail` | Java 包一层静态解码 + `AddressFactory` 查空间；唯一 1 条是 null 检查。**LS-4 事件面邻接** | 4 |
| **K12** | V3 适配器（非 R4） | **25** | R1 11 / R2 6 / R3 1 / R5 7 | `MemoryMapDBAdapterV3.java:211` createBlock → `MemoryMapDBAdapterV3Base.java:356`；`:182/197` createInitializedBlock → `:301`；`:395/:418` verify* → `:573/:596`；`:500` getSubBlockMap → `:685`；`:526` createSubBlock → `:711` | **有** `gn_mem_struct_add_block`、`gn_mem_encode/decode_block_row_v3`、`gn_mem_encode/decode_sub_row_v3`；**无**（也不需要）schema 常量导出 | 建块在 Java 造 `DBBuffer`+`DecodedSubRow`，调 `add_block`；`null`/拒绝时回 Java 行写（`createMemoryBlockRecord`/`createSubBlockRecord`/`Table.putRecord`）；`verify*` 用内核 decode 后与行比对。**R4 21 已归 C11/A02** | 48 |
|  | **合计** | **246** | R1 153 / R2 56 / R3 1 / R5 26 / R7 10（另有 R4 21 不计） |  |  |  | 455（未分桶） |

规则合计校验（【实测】）：38+14+11+17+2+21+18+35+22+42+1+25 = **246**。

---

## 3. 便宜项：已被现有 downcall 覆盖、只剩 Java 接线/门控的行

**结论：便宜类总共 15 条，其中 11 条在 master 上已经消失，真正还能“排最前”的只有 4 条，而且这 4 条要 owner 先选 fail-fast。** 这是本次最重要的负向结论——不要把 232 当成“接一下线就掉一半”。

| 编号 | 行（577 账） | 条数 | 现有 downcall | 现状 |
|---|---|---:|---|---|
| P0-a | `V3:377` `nativeRowCodec` 的 `if (!memMap.isNativeMemSwitchOn())` | 1 | `gn_mem_encode/decode_*_row_v3` | **已消失**：master `nativeRowCodec()` 只 `tryLoad`（`V3Base:564`） |
| P0-b | `V3:213`、`V3:325` `if (!MemoryMapDB.isMappedOracleForTests())` | 2 | `gn_mem_struct_add_block` / mapped 记录 | **已消失**：master 的 `createBlock`/`createByteMappedBlock` 不再有该门（`V3Base:356-372`） |
| P0-c | `MM:1646`、`MM:1652` `if (nativeJoin)` | 2 | `gn_mem_struct_plan/commit`（JOIN） | **已消失**：`joinBody` 直接 `memBlock1.join()` → `runStructure`（`:1695`） |
| P0-d | `MM:2795` `if (nativeDelete)` | 1 | `gn_mem_struct_*`（REMOVE） | **已消失**：`MemoryBlockDBBase.delete()` 直接 `runStructure`（`:1316-1319`） |
| P0-e | `MM:1699`、`MM:1728` `if (nativeConverted)` | 2 | `gn_mem_struct_*`（TO_INITIALIZED / TO_UNINITIALIZED） | **已消失**：`initializeBlock/uninitializeBlock` 直接 `runStructure`（`:1356-1371`） |
| P0-f | `MM:2504`、`MM:2526` `setBytesJava` 循环；`MB:1222` `putBytesJava` 循环 | 3 | `gn_mem_put_bytes_at` / `gn_mem_put_into` | **已消失**：master 全树无 `setBytesJava`/`putBytesJava` |
| P0-g | `V3:182`、`V3:197`、`V3:500`、`V3:526` Java 行写回退（`createMemoryBlockRecord`/`createSubBlockRecord`/`createSubBlock`/`getSubBlockMap`） | 4 | `gn_mem_struct_add_block` 已接（`V3Base:248`） | **仍在**，但其中 2 条是构造 kernel 入参的必要循环（buffer/row），2 条是 `createBlockBody`（split/clone 形状，`add_block` 明确无法表达，见 `V3Base:431-436`）。**可删的只有“失败回退”语义，删了就是把拒绝变成显式失败**，属行为变更，不是零风险接线 |

**可立即动刀（0 新 ABI、不改行为）的净条数：0。**
**需要 owner 选“fail-fast 还是保留回退”的：最多 4 条（P0-g）。** 建议这 4 条不单独开批，并入 K12 的重归属讨论；如果 owner 选择 fail-fast，可以和 K12 一起做，但不能算进 C2 内核批的“减少”。

> 其余看起来像“接线”的行（`readNative`/`storeSingleBlockNative`/`setBytes`/`prepareNativeWrite` 的 `isMapped`/`touchesUninitialized`/`GN_MEM_*` 分支）都已经是**错误码映射与四种错误文案**；downcall 已经接了，删行只会改变异常类型/文案，属于门禁口径问题，应走 `c2-gate/README.md` 的方案 A（规则校准），不是 Rust 开发批次。

---

## 4. 需要新 ABI 的簇

### 4.1 汇总

| 簇 | 条数 | 需要什么形状的调用 | 为什么现有接口不够 | `GN_ABI_VERSION` |
|---|---:|---|---|---|
| **K06** 搜索 | 21 | `gn_mem_search_open/step/close`（游标 + 预算步进 + 跳过计数） | `gn_mem_get_bytes_at` 是“拉字节”，不能表达内核侧模式扫描、早停、`-i` 跳过；Java 代理体又不许循环（R2/H1） | 不改；append-only（DA199 已裁） |
| **K07** 多字节 | 18 | `gn_mem_get_multibyte(width=2/4/8, big_endian, count)` | 现有只有按块 `get_into` 的字节流；端序组装在 Java，属内核解码语义 | 不改；append-only（DA199 已裁） |
| **K01** 读路由 | 38（其中路由判定 25） | `gn_mem_route_probe(block_id, offset, len) → status + span_end` | `get_into` 的 `-12` 把 uninitialized / mapped 缺状态 / FileBytes 无窗口 / unrouted 四种情况并成一个码；Java 必须先知道是哪一种，才能决定“Java 兜底”还是“显式失败”，并给出四种产品文案 | 不改；新符号，append-only |
| **K05** span key | 2 | `gn_mem_set_span_lengths(block_id, space, base, lengths[])`，内核用已绑定的地址映射快照派生 key | `gn_mem_set_span_keys` 只收裸 long；key 是 `AddressMapDB` 语义，Java 独占。内核在 `add_block` 已经拿到 snapshot，具备派生条件 | 不改；append-only |
| **K04** FileBytes 影子 | 17（其中 C2 相关 10） | 写结果带回 changed chain ids，或 `gn_mem_file_bytes_changed(since_gen, out_ids)` | `gn_mem_file_bytes_hits` 只给计数；Java 的 `FileBytes` 节点表缓存没有回读入口 | 不改；append-only；**但建议先归 LS-2** |

### 4.2 建议的符号形状（供 T2 一次说清）

```c
/* K06：DA199 已批，未实现。flags bit0 = forward。out_skipped 供 TaskMonitor。 */
int32_t gn_mem_search_open(gn_handle bm, uint32_t space_id, int64_t start, int64_t end,
                           const uint8_t *pattern, const uint8_t *mask, uint32_t len,
                           uint32_t flags, uint64_t *out_cursor);
int32_t gn_mem_search_step(gn_handle bm, uint64_t cursor, uint32_t budget,
                           int64_t *out_addr, uint32_t *out_skipped, uint32_t *out_status);
int32_t gn_mem_search_close(gn_handle bm, uint64_t cursor);

/* K07：DA199 已批，未实现。短读不补零，out_count 为实际条数。 */
int32_t gn_mem_get_multibyte(gn_handle bm, int32_t block_id, int64_t offset,
                             uint32_t width, uint32_t big_endian, uint32_t count,
                             void *out, int64_t out_cap, int64_t *out_count);

/* K01：把 -12 的四种含义分开；span_end 是本次可服务区间的末端。 */
int32_t gn_mem_route_probe(gn_handle bm, int32_t block_id, int64_t offset, int64_t len,
                           uint32_t *out_status, int64_t *out_span_end);

/* K05：内核用 bind_sources 的地址映射快照派生 key，Java 只给长度。 */
int32_t gn_mem_set_span_lengths(gn_handle bm, int32_t block_id, uint32_t space_id,
                                int64_t base_offset, const int64_t *lengths, uint32_t count);

/* K04：写后回读变更链；若只要 C2 写路径，可推迟到 LS-2。 */
int32_t gn_mem_file_bytes_changed(gn_handle bm, uint64_t since_gen,
                                  int64_t *out_chain_ids, uint32_t cap,
                                  uint32_t *out_total);
```

### 4.3 对 `GN_ABI_VERSION` 冻结计划的影响（一次说清）

- 现行版本 **`0x0001_0006`**（【实测】`lib.rs:64`；`lib.rs:146` 的自测断言也是 `0x0001_0006`；头文件 `:2758` 明写 stays `0x0001_0006`）。
- 上述 5 组符号全部是 **append-only**：不改 `GnMemSub`/`GnMemFileBytesChain`/`GnMemMappedSub`/`gn_mem_add_block_req/res` 的任何布局，不重编号错误码，不改既有签名。按 DA192/DA199 先例，**不 bump**。
- T2 冻结点的既有策略是 `0x0001_0006` → **`0x0001_0007`**（【引用】`STAGE-INDEX.md:65`：“2026-12-18：T2 前 ABI 清理已落（DA208/DA209），冻结点版本策略 `0x0001_0006`→`0x0001_0007`”）。所以正确说法是：**新增符号不改变冻结计划；冻结时仍一次性升到 `0x0001_0007`。**
- 需要同步的三处（不是 ABI 语义变更，但会红）：
  1. `native/ghidra-native/include/ghidra_native_db.h` 加声明；
  2. `docs/programdb/tools/check-header-exports.ps1` 的声明/导出一致性（本报告未复跑，【引用】历史读数为 308=308）；
  3. 若 owner 选择显式 bump，`lib.rs:146` 的断言与头文件注释、`STAGE-INDEX.md` 的版本行必须同改。
- 游标生命周期必须写进契约：绑定调用线程（DA200：同步调用方线程、无 Rust worker），`attach/reload/detach` 与 `close` 的先后、重复 `close`、跨线程 `step` 的返回码；否则 T2 换进程形态时会出现悬空游标。

---

## 5. 分批建议（按“风险 × 可测性”排序）

> 前提：所有批次都**不改开关默认**。`ghidra.db.nativeMem.enabled=false` 在 C7 之后会直接抛 `UnsupportedOperationException`（【实测】`MemoryMapDBBase.java:227-233`），所以“开关关/开对拍”已不可用；验证改用 **MemSliceOracle 快照 + 行级 diff + 现有单测**。这正是“能在不翻开关默认的前提下验证”的答案：**能，但不是靠开关，而是靠快照/行 diff。**

### B1：搜索 + 多字节（K06 21 + K07 18 = 39）

| 项 | 内容 |
|---|---|
| 预期 unexempted 减少 | **39**（577 账行级；现行同簇读数也是 39，无新增面） |
| 先行条件 | DA199 的 `cursor-driver` 门禁角色先落地（否则新代码被 R2 判红）；`gn_mem_search_*`/`gn_mem_get_multibyte` 实现 |
| 现有测试 | `MemoryManagerTest#testFindBytes8051`、`#testGetShort/#testGetInt/#testGetLong`（`Features/Base/src/test.slow`，39 条里 4 条相关）；`MemBlockDBTest` 47；`NativeMemoryViewTest` 14 |
| 需新增 | `native/ghidra-native/tests/mem_search_no_jvm.rs`（前向/反向/掩码/预算/取消/跨块/溢出）、`mem_multibyte_no_jvm.rs`（2/4/8、BE/LE、短读不补零）；Java `MemorySearchNativeTest` + 与 Java 参考实现对拍 |
| 失败面 | 反向搜索、`-i` 跳过值、掩码半字节、跨块边界、uninitialized 段、地址溢出、短读条数取整（`n/2`、`n/4`、`n/8`） |
| 不翻开关可验证 | **能**：新导出是纯函数式，测试直接比 Java 参考实现与内核输出；不依赖开关 |
| 风险 | 中低：新符号、不动既有布局；但游标取消语义是新契约，必须一次写清 |

### B2：读路径（K01 38 + K05 2 = 40）

| 项 | 内容 |
|---|---|
| 预期 unexempted 减少 | **40**（K01 38 + K05 2；K01 的 25 条路由判定是主体） |
| 现有测试 | `MemoryBlockNativeReadTest` 14、`MappedBlockExplicitFailureTest` 9、`MemBlockDBTest` 47、`FileBytesWritePathTest` 7、cargo `mem_crossblock_read_no_jvm` 24、`mem_mapped_read_write` 17 |
| 需新增 | `gn_mem_route_probe` 的红绿各一组（四种 status）；`getByte/getBytes` 在 uninitialized / mapped / FileBytes 无窗口 / unrouted 四种输入的文案回归 |
| 失败面 | `-12` 的四分法一旦错，会把“uninitialized 抛异常”变成“返回 0”或反之；mapped oracle 测试路径；FileBytes 窗口；跨块短读 |
| 不翻开关可验证 | **能**：`MemoryBlockNativeReadTest` 已经是显式断言，不依赖开关；再用 MemSliceOracle 逐块 sha256 对拍 |
| 风险 | 中：读是热路径，错误文案是产品行为；建议先加 probe 导出，Java 只改判定不改文案 |

### B3：写 / FileBytes 影子（K02 14 + K03 11 + K04 的 C2 部分 10 = 35）

| 项 | 内容 |
|---|---|
| 预期 unexempted 减少 | **35**（K04 另 7 条归 LS-2，不计） |
| 现有测试 | `FileBytesWritePathTest` 7、cargo `mem_crossblock_write` 14、`mem_file_bytes_layered` 11、`mem_file_bytes_live` 9、`MemoryEventDispatchNativeTest` 7、`MemoryBlockRecordDiffTest`、`MemBlockDBTest` 47 |
| 需新增 | 写后 FileBytes 节点表的行级比对（`MemoryBlockRecordDiffTest` 扩到 layered chain）；`gn_mem_file_bytes_changed` 的 C 测；短写前缀 + 事件顺序回归 |
| 失败面 | 短写前缀（`GN_CROSS_WRITE_OK` 带 gap）、mapped 写拒绝码、FileBytes 影子节点表、事件顺序、`prepareNativeWrite` 的“先校验后写”严格性 |
| 不翻开关可验证 | **能**：`FileBytesWritePathTest` 已是双 map 对拍（现在两边都走原生，比较的是字节/计数，不是开关）；再加行级 diff |
| 风险 | 高：写路径 + FileBytes 生命周期 + 事件三者耦合；建议 K04 的 C2 部分单独切一刀再合 |

### B4：结构（K08 的 C2 部分 32）

| 项 | 内容 |
|---|---|
| 预期 unexempted 减少 | **32**（K08 35 减去 overlay 命名 3 条归 LS-2） |
| 现有测试 | `MemoryMapStructureNativeTest` 6、cargo `c11_add_block_no_jvm` 16、`mem_struct_no_jvm` 26、`MemBlockDBTest` 47、`MemoryManagerTest` 39（slow）、`MemoryEventDispatchNativeTest` 7 |
| 需新增 | 结构操作的 id/key 稳定性回归（join 后 block id、split 的 key、rebuild 后的行）；overlay 块测试已有 `MemoryManagerTest#testCreateOverlayBlock` |
| 失败面 | block id/key 复用、mirror rebuild、事件地址、overlay 空间、地址集失效（`addrSetViews`） |
| 不翻开关可验证 | **能**：`runStructure` 已无 Java 分支（C7），测试只走原生；对拍用行 diff + 事件断言 |
| 风险 | 最高：一次结构操作会改多张表、多个事件、多个缓存；必须最后做，且先把 3 条 overlay 命名移出 |

### 批次与簇的账

```text
B1 39 + B2 40 + B3 35 + B4 32 = 146  = 246 − 100（重归属）
重归属：K10 42 + K11 1 + K09 22 + K04 7 + K08 3 + K12 25 = 100
若按旧标签 232 记账：146 − 14 = 132（差额仍是 §1.1 的 14 条，不随批次消失）
```

---

## 6. 哪些簇不该算 C2

> 下面这些**不是** 928 里那 303 条（303 条在 C2 文件族之外）；它们是 C2 文件里的行，但语义归属是 LS-2/LS-4/C11。把它们留在 232 会把 C2 内核账算大。

| 簇/子项 | 条数 | 应收归 | 依据 |
|---|---:|---|---|
| **K10** 块模型/权限/字段/toString/equals | **42** | **LS-2**（表门面 / 块模型） | 全是 `DBRecord FLAGS_COL` 读写、Java 字段、`toString/equals`；没有任何 native 内存语义，也没有对应导出（也不该有） |
| **K09** 块注册表/派生地址集（不含索引推送） | **22** | **LS-2**（地址集 / Program 模型） | `getBlockById/getBlock/getBlocks/<class>` 遍历 Java 块列表；`initialized/loaded/external/execute` 派生集属程序模型。真正 C2 的 `pushNativeAddrIndex` 是 master 新增面，不在 577 的 232 里 |
| **K04** FileBytes 生命周期（checkFileBytesRange/getLayeredFileBytes/inUse/deleteFileBytes） | **7** | **LS-2 / LS-4**（FileBytes 行） | 这四个方法只碰 `FileBytesAdapter` 与行，不碰内核读路径；C2 相关的是 `refreshFileBytesAfterNativeWrite`（10 条） |
| **K08** overlay 命名（createUniqueOverlaySpace/fixupOverlaySpaceName） | **3** | **LS-2**（地址空间/Program 模型） | `ProgramAddressFactory.createOverlaySpace` 与字符串规范化，是程序模型语义 |
| **K11** 事件地址解码 | **1** | **LS-4**（事件） | 只包 `NativeMemoryView.decodeEventAddress` 静态解码 |
| **K12** V3 适配器 | **25** | **C11/A02**（schema/行编解码） | owner 已在 `DA202:798` 把 R4 21 + R5 7 归 C11/A02；剩余 R1/R2 是行写回退与校验，属 schema 适配，不是 C2 内存语义 |
| 合计 | **100** |  |  |

**重归属后的 C2 内核面 = 246 − 100 = 146。** 这与 `DA202:799` 的要求一致：A 桶剩余语义必须登记到 C2i–C2m 或 C11/A3，“无登记项才是阻断”。本报告的 12 簇可以直接作为 C2i–C2m 的登记骨架。

---

## 7. 查不到 / 未复算

1. **577 的原始逐条日志仍不在 master**；本报告用的是 `c2-577-hits.tsv`（上一单的重建件），不是原始证据。
2. **当前 master 的 A/B/C 没有重新行级分桶**。本报告只对 577 TSV 复算；928 的 A/B/C 未做，避免把 303 条 LS-2/LS-4 面混进来。§1.1 的 ±1 边界（一条 MB 行在 A/C 之间）没有追到唯一一行，**未用推断值填**。
3. **`T2` 冻结的具体日期/条目未查到**：只查到版本策略 `0x0001_0006`→`0x0001_0007`（`STAGE-INDEX.md:65`），没有“T2 冻结单”的发号与日期。
4. **`check-header-exports.ps1` 的现行对数未复跑**；本报告只引用历史 308=308，不自称实测。新增符号后该数必然变化，须在落地批里重跑。
5. **“现行同簇读数”是原始命中求和**，含 B 类与新增方法，不是可减数；真正的批次 delta 必须在每个批次前后各跑一次门禁才能确认。

---

## 8. 复现与交付物

### 8.1 复算命令（只读，不改仓库）

```bash
cd <shared>/c2-232

# 1) 交付物完整性（本报告写完后生成 SHA256SUMS）
sha256sum -c SHA256SUMS

# 2) 簇计数合计必须为 246；逐条表应为 表头 + 246 行
awk -F'\t' 'NR>1 && $1!="TOTAL"{n+=$3} END{print "cluster rows =", n}' cluster-counts.tsv
wc -l < c2-232-A-minus-R4.tsv    # 247

# 3) 577 的 A/B/C 行级复算（C2-debt/CONTRACT.md §2 的判定顺序）
python3 - <<'PY'
import csv, re, collections
rows = list(csv.DictReader(open('../c2-577/c2-577-hits.tsv'), delimiter='\t'))
C = re.compile(r'nativeMemEnabled|nativeMemSwitchText|nativeMemSwitchOn|sampleNativeMemSwitch|'
               r'isNativeMemSwitchOn|mappedOracleForTests|isMappedOracleForTests|structureOracle')
B = re.compile(r'NativeMemoryView|GN_MEM_|GN_CROSS_|gn_mem|nativeFaultCode|nativeUnusable|'
               r'nativeCrossWriteUnusable|nativeCrossReadUnusable|nativeViewResolved|nativeImage|'
               r'getNativeView|getNativeBufferMgrHandle')
Bown = {'getNativeFaultCode','nativeOutcome','mappedFailure','latchNativeUnusable','getNativeView'}
Cown = {'isNativeWritePath','dispatchNativeEvents'}
def ev(t):
    m = re.match(r'^R\d (.*?) :: ', t)
    return m.group(1) if m else ''
def bucket(r):
    f, e, o, w = r['file'], ev(r['text']), r['owner'], r['text']
    if f == 'NativeMemoryView.java': return 'B'
    if f == 'MemoryMapDBAdapterV3.java': return 'A'
    if C.search(e) or o in Cown: return 'C'
    if r['rule'] == 'R3' and ('import db.' in w or 'unqualified ' in w): return 'B'
    if B.search(e) or o in Bown: return 'B'
    return 'A'
for r in rows: r['b'] = bucket(r)
print(collections.Counter(r['b'] for r in rows))            # A267 B286 C24 = 577
a = [r for r in rows if r['b'] == 'A']
print('A', len(a), 'R4', sum(r['rule'] == 'R4' for r in a),
      'A-R4', len(a) - sum(r['rule'] == 'R4' for r in a))  # A267 R4 21 A-R4 246
PY
```

> 簇归属的完整 owner 映射体现在 `c2-232-A-minus-R4.tsv` 的 `cluster` 列；逐簇文件是把该列按 `K01`…`K12` 切开后的同源拷贝。

### 8.2 交付物清单与 sha256

见同目录 `SHA256SUMS`。文件：

| 文件 | 内容 |
|---|---|
| `REPORT.md` | 本报告 |
| `cluster-counts.tsv` | 12 簇计数与规则分布 |
| `c2-232-A-minus-R4.tsv` | 246 行逐条（含 `cluster` 列） |
| `clusters/K01.tsv` … `clusters/K12.tsv` | 每簇逐条命中（file/line/rule/owner/role/text） |

> 行号说明：`clusters/*.tsv` 的 `line` 是 **C2h 树 `c907167636`** 的行号（与 `c2-577-hits.tsv` 同源）；master 对应位置在 §2 表的“→ master”列给出，不能互抄。
