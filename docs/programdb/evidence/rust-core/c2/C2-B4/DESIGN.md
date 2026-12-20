# C2 B4（K08 结构）设计冻结

- 基线：`master f3d7789e`（B3 合并提交）；分支 `c2/b4`
- 范围：`c2-232/clusters/K08.tsv` 35 条剔除 overlay 命名 3 条（`createUniqueOverlaySpace` 1 +
  `fixupOverlaySpaceName` 2，triage §6 判归 LS-2）× triage 目标 32 条
- 冻结形状：**1 个新导出 `gn_mem_struct_fit`**（只读查询，0 个新结构体，0 个新错误码，
  `GN_ABI_VERSION` 仍 `0x0001_0006`）
- 不变量：append-only；不动开关默认；不碰 K04/K09–K12；不改既有结构布局/语义/签名

---

## 0. 先校准条数：triage 32 条在当前树上是 28 条

`K08.tsv` 的行号取自拆分前的 `MemoryMapDB.java`。当前树已拆成
`MemoryMapDB.java`（500 行）+ `MemoryMapDBBase.java`（3174 行），按 owner 重新定位后的
**实存 28 条**（`check-thin-shell.ps1 -Mode Full -JsonOut` 实测，逐条见 REPORT §4）：

| 差 | triage 32 | 当前 28 | 原因 |
|---|---:|---:|---|
| `join` 的 `if (nativeJoin)` ×2 | 3 | 1 | C7 删除 Java 结构分支后这两行已不存在 |
| `convertToInitialized` / `convertToUninitialized` 的 `if (nativeConverted)` | 2 | 0 | 同上（`convertToInitializedBody` 当前 0 命中） |
| `checkBlock` | 1 | 2 | 方法体多了一条 `blockDB.memMap != (MemoryMapDB) this` 的身份闸 |
| `removeBlock` | 2 | 1 | `if (nativeDelete)` 已被 C7 删除 |

净差 `-2 -2 +1 -1 = -4`。**本批按 28 条记账，不按 32 虚报。**

---

## 1. 为什么只加一个导出：K08 里只有一处判定属于内核域

结构变更本身（建/删/移/并/转换）已经在 C7 之后全部走内核：

| 操作 | 现状 | 位置 |
|---|---|---|
| 建 | 内核优先 `gn_mem_struct_add_block`（C11/A02），Java 仅保留内核不可用时的行写入兜底 | `MemoryMapDBAdapterV3Base.createBlockRowsThroughKernel` |
| 删 / 并 / 分 / 转换 | `gn_mem_struct_plan` + `commit` + `reload_from_tables` | `MemoryMapDBBase.runStructure` |
| 移 | 行重写在内核（A13 row write），地址/代码重映射是 Program 模型 | `MemoryBlockDBBase.setStartAddress` + `moveBlockBody` |

所以 K08 剩下的 28 条**不是**结构写行，而是**结构准入的判定行**。逐条过一遍
"内核能否用现有状态回答"，只有一处是内核自己的状态能答的：

> 一段地址区间是否与已有块重叠。

内核已经有这份状态：`gn_mem_set_addr_index` 每次结构变更后被壳整表替换
（`MemoryMapDBBase.initializeBlocks` → `pushNativeAddrIndex`，块号/space/offset/length/perm/flags），
且推送时拒绝重叠（`mem_addr_index.rs` 的 `overlapping` 校验）。查它不需要新状态、不读表、不写任何东西。

其余 26 条判定需要的状态内核**没有**，且补上就是扩语义（§6 逐条）：

- Program 地址空间模型：`isMemorySpace()`、空间身份、默认空间、image base、overlay 空间生命周期；
- JVM 对象身份：`block instanceof MemoryBlockDB`、`blockDB.memMap != this`；
- Java 侧参数对象：`ByteMappingScheme.isOneToOneMapping()`、`TaskMonitor`；
- Code 域：`CodeManager.getInstructionContaining`（LS-4）；
- mapped 反查：`ByteMappingScheme.getMappedAddress`（内核有反查入口 `gn_mem_mapped_unmap`，
  但产品侧从未调用 `gn_mem_mapped_register`，依赖它就是引入一条未接通的产品路径，见 §7）。

---

## 2. 导出契约

```c
#define GN_MEM_FIT_OK        0u   /* 区间自由（或该空间没有任何块） */
#define GN_MEM_FIT_OVERLAP   1u   /* 区间与空间内某个已登记块共享至少一个地址 */
#define GN_MEM_FIT_NO_INDEX  2u   /* 该 manager 没有地址索引，答不了 */

GN_API int32_t gn_mem_struct_fit(gn_handle bm, uint32_t space_id,
                                 int64_t start_offset, int64_t end_offset,
                                 int32_t exclude_block_id,
                                 uint32_t *out_status);
```

### 2.1 语义

1. **闭区间** `[start_offset, end_offset]`，两侧都含。壳侧 `end` 来自
   `Address.addNoWrap(size - 1)`，所以内核不做地址加法，也就不存在有符号/无符号回绕。
2. **空间序**：比较按 `GnMemBlockDesc.flags` bit2（调用方声明的 signed-space 事实），
   取该空间第一条块的事实；空间里没有块时直接 `OK`（空空间不可能重叠，序也观察不到）。
3. **排除项**：`exclude_block_id >= 0` 时跳过该块。创建传 `-1`；移动传被移动块的 id，
   等价于壳侧原来的 `set.delete(block.getStart(), block.getEnd())`。
   未知 id 不排除任何块（与"集合里没有这个块"同义）。
4. **重叠判定**：`!（end < block.base || start > block.hi()）`，`block.hi()` 由
   `base + length - 1` 在同一序下算出；相邻不重叠（`[a, b]` 与 `[b+1, c]` 为自由）。
5. **只读**：不写行、不开关链、不碰镜像、不发事件、**不动地址索引代际**（测试
   `fit_is_read_only` 用 `gn_mem_addr_index_generation` 断言）。

### 2.2 判定顺序与错误码

| 顺序 | 条件 | 返回 |
|---:|---|---|
| 1 | 句柄不是活的 buffer manager | `-100`（`GN_E_BAD_HANDLE`，结构族约定） |
| 2 | `out_status` 为 NULL 或未 4 字节对齐 | `-2`（`GN_MEM_ILLEGAL_ARG`） |
| 3 | `start_offset > end_offset`（按该空间序） | `-2`，且**不写** `out_status` |
| 4 | 无索引 | `0`，`*out_status = GN_MEM_FIT_NO_INDEX` |
| 5 | 否则 | `0`，`*out_status = OK/OVERLAP` |

`NO_INDEX` 是状态而不是错误，因为壳自己就记着索引在不在（`nativeAddrIndexGeneration`），
由它按 C7 的"缺运行时即显式失败"处理；内核不替壳决定产品文案。

---

## 3. Java 落点（两处，判定搬走、文案不动）

### 3.1 `MemoryMapDBBase.checkRange`（创建路径的准入）

```java
Address end = start.addNoWrap(size - 1);
if (space == program.getAddressFactory().getDefaultAddressSpace()) { ... image base ... }
int fit = getNativeView().structFit(getNativeBufferMgrHandleBody(), space.getSpaceID(),
    start.getOffset(), end.getOffset(), -1);
if (fit == FIT_OVERLAP) {
    throw new MemoryConflictException(
        "Part of range (" + start + ", " + end + ") already exists in memory.");
}
if (fit != FIT_OK) {
    throw new IllegalStateException(
        "T1: structure admission has no native address index (fit " + fit + ")");
}
```

- 判定顺序不变：空间检查 → size==0 → `addNoWrap`（`AddressOverflowException`）→ image base →
  **重叠**。重叠仍抛 `MemoryConflictException`，文案逐字不变。
- `NO_INDEX` 分支在正常产品运行时不可达（构造期 `requireNativeMemRuntime` 已要求视图与管理器，
  且 `initializeBlocks` 会推索引）；真出现时按 C7 显式失败，不落回 Java `AddressSet`。
- 壳常量 `FIT_OK/FIT_OVERLAP/FIT_NO_INDEX` 与 `WRITE_*` 同理：线协议留在壳里，
  文案是策略。这样也不必在壳里引用 `NativeMemoryView.GN_MEM_*`（那是 R3+R7 命中）。

### 3.2 `MemoryMapDBBase.moveBlockBody`（移动路径的准入）

```java
Address newEndAddr = newStartAddr.addNoWrap(block.getSize() - 1);
int fit = getNativeView().structFit(getNativeBufferMgrHandleBody(),
    newStartAddr.getAddressSpace().getSpaceID(), newStartAddr.getOffset(),
    newEndAddr.getOffset(), (int) block.getID());
if (fit == FIT_OVERLAP) { throw new MemoryConflictException("Block move conflicts ..."); }
if (fit != FIT_OK) { throw new IllegalStateException(...); }
```

删除的两行是纯 Java 副本：

```java
AddressSet set = new AddressSet(allAddrSet); // could be slow
set.delete(block.getStart(), block.getEnd());
```

### 3.3 绑定

`NativeMemoryView.structFit(long manager, int spaceId, long startOffset, long endOffset,
int excludeBlockId)`：`MethodHandle` + `NativeDll.bind` + `invokeExact`，
`FunctionDescriptor` 6 个参数 `(JAVA_LONG, JAVA_INT, JAVA_LONG, JAVA_LONG, JAVA_INT, ADDRESS) -> JAVA_INT`，
与 C 原型逐位对齐（B2 的教训：原型/描述符/调用点三处参数个数必须一致）。
内核拒绝时抛 `IllegalStateException`，不返回"看起来像 OK"的值。

---

### 3.4 前提：索引必须已推（测试 seam 的修正）

`checkRange` 现在完全依赖内核索引，因此**没有索引就是显式失败**（不是回退）。产品构造器
`MemoryMapDBBase(handle, addrMap, openMode, ...)` 在末尾 `initializeBlocks()`（装块表 + 推索引），
所以产品路径满足前提；但测试 seam `init(adapter, fileBytesAdapter)` 原来只调 `pushNativeAddrIndex()`，
而该方法在 `blocks == null` 时直接返回 —— 测试构造器从不装块表，于是 `init` 之后壳**没有索引**：

- 旧 `checkRange` 走 `allAddrSet.intersects`，而该 seam 下 `allAddrSet` 是空集，所以"永远不重叠"；
- 若不改，本批会让第一次创建直接 `FIT_NO_INDEX` 失败（`MemBlockDBTest` 等 37+ 用例），
  且 C8 的 reopen 用例（`reopened.getBlock`）本来就需要 init 之后能按地址找块。

因此 `init` 改为 `initializeBlocks()`：与产品构造器留下的状态一致（多装块表、多推一次索引）。
新鲜库 = 空块表 + 空索引（与旧空集同结论）；reopen 库 = 按行装块（比旧的空集更准）。
这是本批唯一一处"非判定行"的壳改动，写在这里是为了让审阅者能单独核它。

## 4. 等价性（口径见 EQUIVALENCE.md）

| 输入 | 旧 Java | 新内核 |
|---|---|---|
| `[a,b]` 与已有块完全不相交 | 不抛 | `FIT_OK` → 不抛 |
| 与任一块共享一个地址 | 抛 `MemoryConflictException` | `FIT_OVERLAP` → 抛同一异常、同一文案 |
| 与相邻块首尾相接（`b+1 == block.base`） | 不抛 | `FIT_OK` |
| 移动：目标区间就是自己 | `set.delete` 后不抛 | `exclude_block_id` → `FIT_OK` |
| 移动：目标区间压到邻居 | 抛 | `FIT_OVERLAP` |
| 空间内没有块 / 空间不存在 | 不抛 | `FIT_OK` |

前提是"索引 == 块表"：索引在 `initializeBlocks()` 里由 `blocks` 整表重建，而
`addToAllAddressSet/removeFromAllAddressSet` 与 `initializeBlocks()` 在每条创建/删除路径上成对出现
（`createX` 尾部、`removeBlockBody`、`reloadAll`），所以判定时两者同代。

---

## 5. 本批**不**改的东西

- 不改任何既有导出（`gn_mem_struct_plan/commit/abort/add_block` 原样），不 bump ABI；
- 不改 `checkRange` 的其余 4 个判定（空间模型）、`checkBlockSize`（边界）、`join` 的交换顺序；
- 不改创建/移动/删除的行写入时机、事件顺序、`program.moveAddressRange`；
- 不新增 exemption 登记行，不刷新 Ratchet 基线。

## 6. 26 条留在壳里的判定（逐条原因见 REPORT §4）

一句话分类：**20 条是 Program 地址空间/对象身份/参数对象/Code 域语义，4 条需要内核没有的新状态
（overlay 位、空间身份、image base、JVM 对象），2 条是 mapped 反查依赖未接通的产品路径**。
把这些搬进内核＝给内存内核加地址空间模型，属"扩"，按本批约束停下报告，不自行实施。

## 7. 明确未做（交 owner 决策）

1. **mapped 反查（`getMappedRange` 2 条 + `getMappedIntersection` 1 条）**：内核已有
   `gn_mem_mapped_unmap`，但产品侧从未调用 `gn_mem_mapped_register`；要用它必须先接通 C5 的
   mapped 注册，属另一条产品路径，不在 B4。
2. **`createBlockBody` 的映射克隆（2 条）**：可由内核从源块行派生，但落点在
   `MemoryMapDBAdapterV3Base.createBlock`（C11/A02 文件面），需要 C11 owner 同意扩展
   `gn_mem_struct_add_block` 的克隆形态；本批不跨文件面动。
3. **`checkBlockSize` 的 `newSize < 0 || newSize > MAX_BINARY_SIZE`（1 条）**：纯边界检查，
   R1 只因 `||` 无法归类（与 B2 记录的 2 条同因），归"门禁规则校准（c2-gate 方案 A）"。
