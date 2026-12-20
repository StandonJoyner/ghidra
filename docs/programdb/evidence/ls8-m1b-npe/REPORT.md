# LS-8 M1b：`-process` 打开即 NPE（`MemoryBlockDBBase.refresh:236`）只读归因

基线：master `d51b610f67ea2f98875611a0ed62f35e13d4e321`
方式：**只读**静态归因（代码 + 内核 Rust + 既有文档/证据）。本沙箱无 JDK/Gradle/链接器/native DLL，
未运行任何 Java 测试或 `.so` 构建；所有运行期结论都标了需确认的判据。未建分支、未改产品文件、未 push。

复现配置（用户口径）：`nativeBufferMgr/nativeManaged/nativeTable` 全 `true`，
`nativeL2IndexRow=false`、`nativeRelocationRowCodec=false`，`analyzeHeadless ... -process ... -noanalysis -readOnly`。

---

## 0. 四问结论速览

| # | 问题 | 结论 |
|---|---|---|
| 1 | `subBlockMap.get(key)` 为 null 的确切来源 | **数据面**：`Sub Memory Blocks` 里"Parent ID == 该块键"的行在**当前读取视图**里为 0 条。**不是这两个开关造成的**：这两个开关在本路径上一个都没被读。主因是 C11/结构写路径（`gn_mem_struct_add_block`、`gn_mem_struct_commit`）写行时**丢弃内核返回的新表根**，Java 侧从不调 `Table.updateRootBufferIdFromNative`；子块表在导入期又**没有任何 Java 级写**去顺带同步表根，于是落盘的表根滞后，重开时子块行整体/部分不可见，而块表根被后续 Java 写同步过 → "块可见、子块缺失"。 |
| 2 | `Collections.sort(null)` 是否既有缺陷 | **是，且是上游原样代码**。已与上游 `NationalSecurityAgency/ghidra@master` 对拍：`MemoryMapDBAdapterV3.refreshMemory` 与 `MemoryBlockDB.refresh` 中该处**一字不差、均无 null 防御**。它对"合法 DB"不可达（所有写者都保证长度>0 的块至少有 1 条子块行，内核 `check_coverage` 与 Java `checkRange` 双重兜底）；真实语料只有**库损坏/半写盘**才会踩到。本树因为 1 的根同步缺口，让"半写盘"在**正常导入**后即可出现，所以本批能踩到，但根因不在 `refresh()`。 |
| 3 | 把 `refresh()` 改成 null 容忍是否等价 | **不等价，而且在本次配置下根本救不回来**。`list == null` 时"跳过排序"只把 `subBlocks` 留成 null；`initializeBlocks()`→`pushNativeAddrIndex()` 立刻调 `block.isMapped()`/`isInitialized()`，而这两处是 `subBlocks.get(0)`，异常只是从 `reloadAll:640` 移到 `initializeBlocks:649`。若改成"替换成空表"，打开能过，但块变成"零子块的块"：`getSourceInfos` 返回空、`getTypeBody/isInitializedBody` 抛 `IndexOutOfBounds`、任何字节读走到 `getSubBlock` 抛 `IllegalArgumentException`；**这是把结构性数据丢失伪装成"可打开的程序"**，明确掩盖真实缺失。 |
| 4 | 不改产品代码能否构造 LS-8「Java 读路径腿」 | **在"native 写出的库"上不能**：任何"关掉表层开关再去读它"的腿都会在同一个 NPE 上倒下（表根已滞后，Java B 树与内核读的是同一个坏根）。**能**的最小做法是**换产出方**：用 `nativeTable=false`（buffer 层可保持 native）导入语料，表根由 Java 持有并正确落盘，然后同一份 `.gbf` 跑两腿只读打开。已有先例与现成接缝：`MemoryBlockRecordDiffTest#testEitherEngineReadsTheOthersFile` 证明内核能读 Java 写出的库；单表强制 Java 还可用**既有测试钩子** `Table.setStorageForTest(null)`（`db` 包内可见），零产品代码改动。 |

---

## 1. 现场与调用链

崩溃栈对应的三跳（行号已核对本树）：

```
MemoryMapDBBase.reloadAll                     MemoryMapDBBase.java:637-645
  └─ fileBytesAdapter.refresh()               :639        （不碰子块行，已排除）
  └─ adapter.refreshMemory()                  :640
       └─ getSubBlockMap()                    MemoryMapDBAdapterV3Base.java:139
       └─ new MemoryBlockDB(this, record, subBlockMap.get(key))
                                              :158        ← 本栈这一跳（blockMap 里没有该键）
            └─ MemoryBlockDBBase.<init>       MemoryBlockDBBase.java:132-141
                 └─ refresh(record, list)     :140 → :219-240
                      └─ Collections.sort(list)  :236  ← NPE
```

关键事实：本栈走的是 `refreshMemory` 的 **else 分支**（新建块对象），说明这是**打开时的首轮**加载
（`memoryBlocks` 为空，`blockMap` 必然 miss），不是进程内的二次刷新。因此触发条件只有一条：

> 在这一刻，`memBlockTable` 能枚举到某个块行，而 `subBlockTable` 里**没有任何一行的 Parent ID 等于该块键**。

`subBlockMap` 的构造只有一处，且**只读子块表**：

```java
// MemoryMapDBAdapterV3Base.java:681-693
private Map<Long, List<SubMemoryBlock>> getSubBlockMap() throws IOException {
    List<SubMemoryBlock> subBlocks = new ArrayList<>(subBlockTable.getRecordCount());
    NativeMemoryView view = nativeRowCodec();
    RecordIterator it = subBlockTable.iterator();
    while (it.hasNext()) {
        DBRecord record = it.next();
        if (view != null) {
            verifySubBlockRow(view, record);
        }
        subBlocks.add(createSubBlock(record));
    }
    return subBlocks.stream().collect(Collectors.groupingBy(SubMemoryBlock::getParentBlockID));
}
```

`getParentBlockID()` 就是子块行第 0 列（`SubMemoryBlock.java:52-54`）。所以 `get(key)==null` ⟺ 该键下 0 行，
不存在"下标算错/映射错位"的中间态。

---

## 2. Q1：为 null 的确切来源

### 2.1 先把两个开关排除

| 开关 | 唯一读取点 | 对内存表/子块表的影响 |
|---|---|---|
| `ghidra.db.nativeRelocationRowCodec.enabled` | `RelocationNativeRowSwitch.isEnabled()`（`RelocationNativeRowSwitch.java:75-77`）；`forSchema()` `:85-90` | **零**。在 `src/main` 全树 grep，`RelocationNativeRowSwitch` 只出现在自己的文件里，**没有任何产品调用方**；文件头 `:30-40` 自述"M0 ships the switch and the schema classifier only / enabling the property changes no behaviour"。 |
| `ghidra.db.nativeL2IndexRow.enabled` | `NativeIndexFieldIterator.isEnabled()`（`NativeIndexFieldIterator.java:78-80`），被 `FieldIndexTable` 的 5 处读写入口消费（`FieldIndexTable.java:153,349,481,773,889`） | **只**决定索引 backing table 的键流/维护由内核还是 Java B 树服务。内存块表/子块表**都没有二级索引**，`getSubBlockMap()` 也不经过任何索引，走的是一次表扫描 `subBlockTable.iterator()`。 |

结论：这两个开关**没有改变本次栈上的任何代码分支，也没有改变子块表的行内容**。它们只改变了你这次
"腿"的其余表层路由；崩溃本身与开关取值无因果。真正"随腿变化"的是**打开时读到的表根**（见 2.2）。

### 2.2 主因：写侧表根回写缺口（本树特有）

内核的行写路径和 Java 的 `Table` 对象是两套根记账，必须显式对齐；`Table` 自己把这条规矩写成了注释：

```java
// Table.java:341-353
/**
 * Adopt a root buffer id published by a native write that bypassed this
 * table object (field-key index maintenance, DA134): the kernel tree
 * may have split and minted a new root, and the persisted record must
 * agree so reopen and Java-side reads find the same tree.
 */
void updateRootBufferIdFromNative(int newRootBufferId) { ... }
```

A13 写路径（Address Map / FileBytes）照做了：`NativeA13Write.adoptRoot`（`NativeA13Write.java:397-399`）
在每次内核写后把 root 写回 `TableRecord`。**C11 与结构写没有做**：

- 内核 `gn_mem_struct_add_block` 的返回结构体只有 `block_id` / `sub_count`
  （`ghidra_native_db.h:2816-2821`，16 字节），**没有 root 字段**；
- 内核里的行写 helper 把 `gn_table_put` 返回的新根**直接丢掉**：

```rust
// native/ghidra-native/src/db/mem_struct.rs:553-566
fn put_body(table: u64, key: i64, body: &[u8]) -> i32 {
    let mut root = -1i32;
    let mut inserted = 0u8;
    unsafe {
        gn_table_put(table, key, body.as_ptr(), body.len() as i32, &mut root, &mut inserted)
    }
}
```

  `add_block_impl` 的块行写（`mem_struct.rs:2651-2659`）、子块行写（`:2662-2690`）都走这个 helper；
  失败回滚 `rollback_rows`（`:2468-2477`）同样只调 `gn_table_delete` 并**忽略返回的 root 与返回码**。
- Java 薄壳 `createBlockRowsThroughKernel`（`MemoryMapDBAdapterV3Base.java:225-274`）只回读
  `blockId/subKeys`（`:256-269`），**从不调用 `Table.updateRootBufferIdFromNative`**。
- 结构写同理：`runStructure`（`MemoryMapDBBase.java:720-807`）→ `structPlan/structCommit`，结果
  `StructCommit(status,newBlockId)`（`NativeMemoryView.java:3483-3488`）也没有 root；
  SPLIT/JOIN/TO_INITIALIZED（`MemoryBlockDBBase.java:1429/1436/1441`）写行后同样不回写根。

而 `Table` 打开时只认 `TableRecord` 里的根：

```java
// Table.java:130,155-170
rootBufferId = tableRecord.getRootBufferId();
...
nativeStorage = NativeTableStorage.tryOpen(this, db.getBufferMgr(), rootBufferId, schema);
```

保存时 `MasterTable.flush()` 把 `TableRecord`（含根列）当普通主表行写回（`MasterTable.java:215-222`）。
于是：**只要一次成功的 C11/结构写把内核树根往前推了一格，而该表之后再没有一次 Java 级
`putRecord/deleteRecord`，落盘的表根就是旧的**。旧根指向的是旧树快照：写入新根之后的行，重开时
看不见（若旧根为 `-1`，则整张表都看不见）。

### 2.3 为什么恰好是"块可见、子块不可见"

这不是巧合，是两条表的写-根不对称：

| 表 | 导入/分析期有没有 Java 级写（会顺带同步根） | 落盘表根 |
|---|---|---|
| `Memory Blocks` | **有**。装载器普遍在建块后设权限/名字/注释：`setFlagBit`→`updateBlockRecord`（`MemoryBlockDBBase.java:632-654`）、`setNameBody`（`:339-356`）、`setCommentBody`（`:364-376`）→ `MemoryMapDBAdapterV3Base.updateBlockRecord`（`:543-549`）→ `Table.putRecord` → 根同步（`Table.java:1670-1673`） | 通常是最新 |
| `Sub Memory Blocks` | **没有**。`createSubBlockRecord` 只在 Java 回退路径用（C11 命中时直接 return，`:334-338`）；`updateSubBlockRecord` 只由 split/setLength/setParent 触发（`SubMemoryBlock.java:164-168,293-298`；四类子块的 `setLength` 等） | 停在 C11 最后一次推根之前 |

`MemoryBlockRecordDiffTest` 之所以没暴露它：它的 workload 显式做了 `setName/setComment/split`
（`MemoryBlockRecordDiffTest.java:385-409`），split 会对子块行逐条 `putRecord`，正好把子块表根补同步了；
`testEitherEngineReadsTheOthersFile`（`:198-214`）也是在这个已同步的库上读的。
**纯导入（只 C11 建块、不 split/不改子块）没有这个补同步**。

### 2.4 同症状的第二来源（次要）

- **结构提交后的半写**：SPLIT 在核心里写"新块行 + 重挂子块行"，若中途失败且回滚也因同一个根问题没落到
  持久树（`rollback_rows` 忽略返回码），会留下"新块行存在、子块仍挂旧父键"的形状。
- **损坏/合并库**：任何外部造成的块行/子块行不成对。
- 需要**排除**的两个想法：
  - "内核成功写了一个零子块的块"——不可能：`add_block_impl` 在写第一行之前就
    `check_coverage(0, row.length, &ordered)`，空子块表直接 `bad_row`（`mem_struct.rs:1627-1633`）。
  - "零长度块"——不可能：`checkRange` 对 `size==0` 直接抛（`MemoryMapDBBase.java:2805-2807`）。

### 2.5 一次运行即可定案的判据（建议，未执行）

在**同一进程**里、导入结束（保存前）采样，再重开采样：

1. 保存前：`handle.getTable("Sub Memory Blocks")` 迭代计数 `N`，并记录该表 `getRootBufferIdForNative()`；
2. `saveAs` 后重开（任一开关组合）：同表迭代计数 `N'`、根 `R'`；
3. 判定：
   - `N' == N` 且 `getSubBlockMap` 仍缺键 → 是父键不匹配（本树写侧会重写 parent_id，应排除）；
   - `N' < N`（尤其 `N'==0`）而块表行数正常 → **确认 2.2 的表根滞后**（这也是唯一能解释"块在、子块不在"的机制）；
   - `N' == N` 且不缺键 → 与本次现象不符，转查 2.4 的损坏路径。
   另可用 `dbdump --list` 对同一 `.gbf` 复核：它会按同一份 master `TableRecord` 打开，
   若它同样报 `Sub Memory Blocks` 行数远小于块表，则"子块行不可达"成立。

---

## 3. Q2：`Collections.sort(null)` 是不是既有产品缺陷

### 3.1 与上游逐字对拍（已做）

上游 `MemoryMapDBAdapterV3.refreshMemory`（`NationalSecurityAgency/ghidra@master`）：

```java
Map<Long, List<SubMemoryBlock>> subBlockMap = getSubBlockMap();
...
if (block != null) {
    block.refresh(record, subBlockMap.get(key));
}
else {
    block = new MemoryBlockDB(this, record, subBlockMap.get(key));
}
```

上游 `MemoryBlockDB.refresh`：

```java
lastSubBlock = null;
Collections.sort(list);
subBlocks = list;
```

两处都**没有 null 判断**，与本树 `MemoryMapDBAdapterV3Base.java:155,158`、`MemoryBlockDBBase.java:236`
完全一致（本树只是把类拆成 Base/代理并加了 `verifyBlockRow` 等旁路，refresh 语义未动）。所以：

> **这是既有产品缺陷（上游同形），不是本批开关引入的。**

### 3.2 触发条件的静态路径

唯一触发式：`Memory Blocks` 某行存在 ∧ 该行键在 `Sub Memory Blocks` 中无子行。到 `refresh` 的入口只有两条：

1. `MemoryMapDBBase.reloadAll:640` → `refreshMemory` → `new MemoryBlockDB`（`AdapterV3Base:158`）：
   打开/重载时，`blockMap` 为空，任何缺子块行都必炸。
2. `MemoryMapDBBase:802` → `refreshMemory` → `block.refresh(record, null)`（`AdapterV3Base:155`）：
   内核结构提交后的进程内刷新，同一条件同样必炸。

合法写者为什么不会制造该条件（静态核对）：

- Java 建块：先写子块行再写块行（`AdapterV3Base:340-352, 389-401, 418-428, 485-496, 518-528`），
  中断只会留"孤儿子块行"，不会留"无子块的块行"。
- 内核 C11：先校验覆盖率（空子块直接拒），再块行、再子块行，失败回滚（`mem_struct.rs:2554-2569, 2651-2690`）。
- 唯一"块行先于子行"的 Java 作者 `createBlockBody`（`AdapterV3Base:438-454`）在生产路径已不再被
  split 调用（split 走 `runStructure`）；它现在只经生成代理 `MemoryMapDBAdapterV3Wire.createBlockBody:20`
  暴露给测试面。

因此对**完好语料**：不可达；对**损坏库/半写盘**：可踩；对本树**正常导入的 native 库**：因 2.2 可踩。
"真实语料也可能踩到"的正确表述是：**上游真实语料只在库损坏时踩；本树把"损坏"变成了写路径的正常产物**。

---

## 4. Q3：把 `refresh()` 做成 null 容忍，等价吗

### 4.1 两种改法

**改法 A（字面"跳过排序"）**

```java
if (list != null) {
    Collections.sort(list);
}
subBlocks = list;          // null 原样保留
```

**改法 B（替换成空表）**

```java
subBlocks = (list != null) ? list : Collections.emptyList();
```

### 4.2 行为差异（逐条，按代码事实）

| 观察点 | 改法 A | 改法 B |
|---|---|---|
| 打开能否过 | **仍然崩**，只是换位置：`reloadAll:640` → `initializeBlocks:649` → `pushNativeAddrIndex:684-691` 调 `block.isMapped()/isInitialized()`，二者是 `subBlocks.get(0)`（`MemoryBlockDBBase.java:558-560`、`553-555`）→ NPE。若 `manager==0`（表层开关全关）则 `pushNativeAddrIndex` 在 `:674-676` 提前 return，崩溃推迟到第一次 `getTypeBody/getSourceInfos` | 打开能过（native manager 非 0 时 `isMapped` 改为 `IndexOutOfBoundsException`；manager 为 0 时能过） |
| 块对象语义 | 无 | 块"存在但零子块"：`getSize` 仍取行里的长度；`getSourceInfosBody` 返回空表（`:1467-1470`）；`getTypeBody`（`:657-659`）抛 `IndexOutOfBounds` |
| 字节读 | 无 | `getSubBlock` → `findBlock(0, -1, off)` → `IllegalArgumentException("address or offset out of bounds")`（`:1299-1313`）；native 镜像 `buildNativeImage` 产出空 spec（`:1178-1194`），内核对该块所有读一律拒绝/回退 |
| 地址索引 | 无 | `pushNativeAddrIndex` 会把该块（长度、权限、flags）登记进内核地址索引——**一个没有内容的块被当成正常块发布** |
| 是否等价 | 否（延迟崩溃） | 否（把结构性丢失伪装成可打开） |

### 4.3 结论

- **改法 A 连"打开"都救不了**（本配置下），所以"list==null 时跳过排序"不是可用的容忍。
- **改法 B 会让打开成功，但明确掩盖真实数据缺失**：`refreshMemory` 的 null 正是"子块行丢了"的唯一信号；
  吞掉它以后，症状从一条清晰的加载期栈变成"某些块读不了/类型查询抛 IOOBE"，排查成本更高，
  且 `-noanalysis -readOnly` 这类只遍历块/地址的场景会**看起来完全正常**。
- 若坚持在 `refresh()` 做防御，唯一不撒谎的写法是**失败要响**：`throw new IOException("block <key> has no sub-block rows ...")`
  （把 NPE 换成带块键的可诊断错误），而不是继续。此路仍是改产品代码，且不解决 2.2 的写侧缺口。
- 根因修复应落在写侧（回写表根），不在 `refresh()`；`refresh()` 最多加"带块键的显式失败"。

---

## 5. Q4：不改产品代码，能不能构造 LS-8「Java 读路径腿」

### 5.1 先看现有开关能给你什么

`run-ls8-reloc-pair.ps1:16-20,92-105` 的两腿是：

- java 腿：`nativeBufferMgr/nativeManaged/nativeTable/nativeL2IndexRow/nativeRelocationRowCodec` 全 `false`；
- native 腿：全 `true`；两腿都以 `-process -noanalysis -readOnly` 打开**同一份已保存的库**（`:81`）。

对 `Relocations`（LS-8 对象）而言：

- `nativeRelocationRowCodec` **不选路径**（见 2.1，无调用方）；
- `nativeL2IndexRow` 只切"索引行由谁服务"（`Relocations#0` 这类 `0x33` 索引流），主表行仍由
  `NativeTableStorage` 服务（`NativeTableStorage` 选择条件在 `:60-76`；`Relocations` 的 schema 在
  白名单内）。所以"只关 `nativeL2IndexRow`"得到的不是 Java 腿，而是**"索引 Java + 主表 native"的混合腿**；
- 得到真正 Java 主表读，只能关 `nativeTable`。此时**只要库是 native 写出的，就会命中 2.2 的坏根**：
  Java B 树与内核读的是同一个 `TableRecord` 根，没有谁更"宽容"。

**所以：在"native 写出的库"上，任何 Java 腿都不可构造（会被同一个 NPE 挡在打开阶段），这不是 LS-8 的存储缝问题，而是 LS-3/LS-1 写侧的根同步缺口外溢。**

### 5.2 可行的最小构造（零产品代码改动，推荐）

**换产出方：让语料库由 Java 持有表根，再两腿只读。**

1. 用 `nativeTable=false`（`nativeBufferMgr/nativeManaged` 可保持 `true`）导入语料。此时
   `nativeTableHandle(table)` 返回 0（`Table.nativeProjectionHandle` 仅对 `NativeTableStorage` 返回句柄，
   `Table.java:281-286`），`createBlockRowsThroughKernel` 在 `AdapterV3Base:236-238` 直接 return null，
   全部行由 Java 写者落盘，根由 `Table.putRecord` 维护（`Table.java:1670-1673`）——**根一定是正确的**。
2. 两腿只读打开**同一份 `.gbf`**：
   - 腿 J：`nativeTable=false/nativeL2IndexRow=false/nativeRelocationRowCodec=false`；
   - 腿 N：`nativeTable=true/nativeL2IndexRow=true/nativeRelocationRowCodec=true`。
3. 先例与合法性：`MemoryBlockRecordDiffTest#testEitherEngineReadsTheOthersFile`（`:198-214`）已经证明
   内核读 Java 写出的库与 Java 自读逐行一致；内核打开外来根是明确支持的能力
   （`design/l2-slice-memory-design.md:394`：`gn_table_open` 传入 `root_buffer_id` 时按根节点首字节定族）。
4. 取证脚本不用改：`RelocationReadTrace.java` 第 1 行就是 `LEG requested ...`（`:76-81`），两腿其余行
   必须逐字节相同，末行 `TRACE-FNV` 即闸门。

代价与口径：这是"**Java 写、两路读**"，不是"native 写、Java 读"。若 LS-8 判据必须后者，则**被 2.2 阻塞**，
必须先修写侧（给 C11/结构写补 `out_root` 并 `adoptRoot`，ABI 为 append-only 即可，不动既有导出语义）。

### 5.3 如果判据必须走 `RelocationTable` 公共 API 的单表强制 Java

- **既有测试接缝**：`Table.setStorageForTest(TableStorage)`（`Table.java:300-307`，包内可见）传 `null`
  即 `storageSelected=true, nativeStorage=null`，之后该表所有读写走 Java B+ 树。它存在于 **`db` 包**，
  业务测试在 `ghidra.program.database.reloc` 调不到；但测试树可以新增一个 `db` 包的测试类/helper，
  在拿到 `Relocations` 的 `Table` 后强制 Java，再经 `program.getRelocationTable()` 走五个读入口。
  **零产品代码**，只是"测试用现有钩子"，且只影响被指定的表对象。
- **仍受 5.1 前置约束**：库必须是 Java 写根的那份，否则打开阶段就 NPE。

### 5.4 如果允许改产品（备选，不推荐先行）

- 在 `RelocationDBAdapter` 内加**测试用**强制 Java 分支（`Boolean.getBoolean` + 默认 off，且断言无产品调用方）：
  最小、可审计，但严格来说不是"行为中性"（新增分支进产品代码）。且主表行源在 `Table`/`NativeTableStorage`
  层，adapter 层要绕过它仍需 `setStorageForTest` 之类的存储级钩子，收益不如 5.2/5.3。
- **trace 工具自带 Java 侧解码器**（不改产品）：脚本内用 `dbHandle.getTable("Relocations")` 直接按
  `RelocationDBAdapter` 的 6 列（Address/Status/Type/Values/Bytes/Symbol Name，见
  `evidence/ls8-m0/20261219-inventory/report.md` §1）手工解码并与 native 腿对拍。这与既有
  `TableDigest`/`TableRawDigest`（同报告 I3/I4）同构，是**零产品改动**的 Java oracle；缺点是行级而非
  `RelocationTable` 返回序列级。

**推荐顺序**：5.2（整体读路径对拍）→ 5.3（需要 API 级时用 `setStorageForTest`）→ 5.4 的脚本解码（补充行级 oracle）→ 5.4 的产品分支（最后手段）。

---

## 6. 未验证项（如实标注）

1. 本沙箱**无 JDK 25/Gradle**：未跑 `:SoftwareModeling:test`，未执行 `RelocationNativeRowSwitchTest`，
   未跑 `analyzeHeadless`，未构建 `ghidra_native.dll`。结论均为静态。
2. 未对真实 `.gbf` 做 2.5 的采样（无 I1/I6）。因此 2.2 的"表根滞后"是**与全部代码事实一致的唯一机制**，
   但仍需 2.5 那一次采样或一次 nativeTable on/off 导入对比来钉死。
3. 上游对拍用的是 `NationalSecurityAgency/ghidra@master` 的 `MemoryMapDBAdapterV3.java` 与
   `MemoryBlockDB.java`（本树对应文件已拆为 Base+代理）；只核对了 `refresh`/`refreshMemory` 两段，
   未做整文件 diff。
4. 未验证"装载器是否总会在导入期至少对 `Memory Blocks` 触发一次 Java 写"；这决定 2.3 里"块表根是最新"
   在前述语料上是否成立（若一次都没有，重开应是"零块"而不是本 NPE）。这是 2.5 判据的一部分。

---

## 附录 A：关键引用索引

| 主题 | 位置 |
|---|---|
| NPE 现场 | `MemoryBlockDBBase.java:140`、`:219-240`（`:236`）；`MemoryMapDBAdapterV3Base.java:139,155,158`；`MemoryMapDBBase.java:637-645`（`:640`） |
| 子块映射来源 | `MemoryMapDBAdapterV3Base.java:681-693`；`SubMemoryBlock.java:52-54` |
| 两个开关 | `RelocationNativeRowSwitch.java:30-40,47-77`（无产品调用方）；`NativeIndexFieldIterator.java:53-57,78-80`；`FieldIndexTable.java:153,349,481,773,889` |
| C11 写行 | `MemoryMapDBAdapterV3Base.java:225-274`（`:236-238,248-250,256-269`） |
| 结构写行 | `MemoryMapDBBase.java:720-807`；`MemoryBlockDBBase.java:1429,1436,1441`；`NativeMemoryView.java:3483-3488` |
| 内核丢根 | `native/ghidra-native/src/db/mem_struct.rs:553-566`（put_body）、`:2468-2477`（rollback）、`:2541-2720`（add_block_impl）、`:2651-2690`（块行→子行） |
| ABI 无 root | `native/ghidra-native/include/ghidra_native_db.h:2816-2821` |
| 根回写规矩 | `Table.java:130,155-188,281-286,300-307,341-353,1670-1673`；`MasterTable.java:215-222`；`NativeA13Write.java:397-399` |
| 崩溃下一跳 | `MemoryMapDBBase.java:648-658,669-706`；`MemoryBlockDBBase.java:553-560,657-659,1178-1194,1299-1326,1467-1470` |
| 零长度/空子块被拒 | `MemoryMapDBBase.java:2805-2807`；`mem_struct.rs:1627-1633` |
| 交叉读先例 | `MemoryBlockRecordDiffTest.java:198-214,385-409` |
| 两腿脚本 | `docs/programdb/tools/run-ls8-reloc-pair.ps1:16-20,81,92-105`；`Ghidra/Framework/DB/ghidra_scripts/RelocationReadTrace.java:76-81` |
| 外来根支持 | `docs/programdb/design/l2-slice-memory-design.md:394` |
| LS-8 读缝盘点 | `docs/programdb/evidence/ls8-m0/20261219-inventory/report.md` §4–§6 |
