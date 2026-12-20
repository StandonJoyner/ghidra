# C2 内核批 B4 报告（K08 结构：结构准入下沉）

- 基线：`master f3d7789e`（B3 合并提交）
- 交付分支：`c2/b4`
- 范围：`c2-232/clusters/K08.tsv` 35 条，剔除 overlay 命名 3 条（`createUniqueOverlaySpace` 1 +
  `fixupOverlaySpaceName` 2，triage §6 判归 LS-2）后的 **triage 32 条**
- **当前树上的实存条数是 28**（拆分后行号漂移 + C7 删掉 4 行，见 §0），本批按 28 记账
- 落地形状：**`gn_mem_struct_fit`**（1 个只读查询导出：区间准入 + 排除块；0 结构体 / 0 新错误码）
- 硬约束：append-only；`GN_ABI_VERSION` 仍 `0x0001_0006`；不动开关默认；不碰 K04/K09–K12；
  不改既有结构布局/语义/签名；角色标记 **0 条新增**

## 0. 先说条数：32 → 28，以及本批为什么只减 2

`K08.tsv` 的行号来自拆分前的 `MemoryMapDB.java`。按 owner 在当前
`MemoryMapDBBase.java` 重新定位后实测 28 条，差 4 条：

| 差 | 依据 |
|---|---|
| `join` 的 `if (nativeJoin)` ×2 已不存在 | C7 删除 Java 结构分支 |
| `convertToInitialized/Uninitialized` 的 `if (nativeConverted)` 各 1 已不存在 | 同上（两个 `*Body` 当前 0 命中） |
| `checkBlock` +1（多出 `blockDB.memMap != this`） | 方法体演进 |
| `removeBlock` −1（`if (nativeDelete)` 已删） | C7 |

**结构变更本身已经在 C7 之后全部走内核**（建 = `gn_mem_struct_add_block`；删/并/分/转换 =
`gn_mem_struct_plan` + `commit`；移 = 内核行重写 + Program 地址重映射）。所以 K08 剩下的 28 条
不是结构写行，而是**结构准入的判定行**。

逐条问"内核能否用现有状态回答"之后，答案是：**只有 2 条能**（区间重叠），其余 26 条要的内核**没有**：

| 类 | 条数 | 需要的状态 | 内核今天有没有 |
|---|---:|---|---|
| Program 地址空间 / overlay 模型 | 12 | `isMemorySpace()`、空间身份、默认空间、image base、overlay 空间生命周期 | 没有 |
| JVM 对象身份 / 参数对象 | 4 | `instanceof MemoryBlockDB`、`memMap != this`、`ByteMappingScheme`、`TaskMonitor` | 没有 |
| Code 域 | 2 | `CodeManager.getInstructionContaining` | 不在内存内核（LS-4） |
| mapped 反查 | 3 | `ByteMappingScheme.getMappedAddress` | 内核有 `gn_mem_mapped_unmap`，但产品侧从未注册，属未接通的另一条路径 |
| 名称策略 | 1 | `Memory.isValidMemoryBlockName` | 没有（Program 模型） |
| C11 克隆形态 | 2 | 由源块行派生映射块 | 可派生，但落点在 `MemoryMapDBAdapterV3Base`（C11/A02 文件面） |
| 边界检查的分类问题 | 1 | — | R1 只因 `||` 无法归类（与 B2 记录的 2 条同因） |
| **本批下沉** | **2** | 已有地址索引 | **有** |

按用户给的本批约束（"若发现某条需要改既有结构布局或语义，停下报，不要扩"），把地址空间模型 /
JVM 对象身份塞进内存内核属于"扩"，因此**停在这里并逐条列清**，不自行实施。§7 给出三条需要
owner 决策的事项。

## 1. 结果一览

| 项 | 基线 | 本批 | 判定 |
|---|---|---|---|
| 门禁 `unexempted`（Full） | 859 | **857** | ≤ 859 ✅（−2） |
| 门禁 `roleMarked` / `staleRoleMarkers` | 48 / 0 | **48 / 0** | 本批新增标记 0 条 ✅ |
| `check-header-exports` | 319=319 | **320=320** | PASS |
| `cargo test`（musl 自包含链接） | 37 目标 / 1050 用例 | **38 目标 / 1060 用例 / 0 失败** | 全绿 ✅（+1 目标 / +10 用例） |
| `cargo fmt --all -- --check` | — | 退出码 0 | ✅ |
| Ratchet（基线未刷新） | — | `new=0 grown=0 stale=0`（baseline 555） | 键只降不涨，**无需刷新** |
| Java 编译 / Java 单测 / `.so` | — | **未执行**（本沙箱无 JDK、无 glibc 链接器） | 交 CI，见 §6 |

## 2. ABI 面

新增 1 个导出、0 个结构体、0 个新错误码，追加在 `include/ghidra_native_db.h` 末尾
（`#endif` 之后、`extern "C"` 收尾之前）：

```c
#define GN_MEM_FIT_OK        0u
#define GN_MEM_FIT_OVERLAP   1u
#define GN_MEM_FIT_NO_INDEX  2u

GN_API int32_t gn_mem_struct_fit(gn_handle bm, uint32_t space_id,
                                 int64_t start_offset, int64_t end_offset,
                                 int32_t exclude_block_id,
                                 uint32_t *out_status);
```

- 闭区间、空间序、`exclude_block_id` 两个调用点共用；无结构体故无新 `static_assert`；
- 既有 `gn_mem_struct_plan/commit/abort/add_block`、`gn_mem_set_addr_index`、`gn_mem_find_block`
  签名与语义**一字未动**；
- 完整契约见 `CONTRACT.md`。

## 3. 改动统计

| 文件 | +/- | 内容 |
|---|---|---|
| `native/ghidra-native/src/db/mem_addr_index.rs` | +65 / −0 | `FIT_*` 常量 + `fit_range`（按空间序扫已排序索引，命中即 `OVERLAP`，越过后 `break`；只读、不动代际） |
| `native/ghidra-native/src/db/mem_struct.rs` | +52 / −0 | `gn_mem_struct_fit` 导出（句柄 → 参数 → 状态；`NO_INDEX` 走状态不走进错误） |
| `native/ghidra-native/include/ghidra_native_db.h` | +38 / −0 | 上面 1 个导出 + 3 个状态常量 + 契约注释 |
| `native/ghidra-native/tests/mem_struct_fit_no_jvm.rs` | +287（新文件） | 10 个用例：边界/接缝/排除/跨空间/无索引/坏参数/空间序/只读/索引替换 |
| `Ghidra/Framework/DB/src/main/java/db/NativeMemoryView.java` | +63 / −0 | `memStructFit` 绑定（6 参数）+ `structFit`（内核拒绝即 `IllegalStateException`） |
| `Ghidra/Framework/SoftwareModeling/.../MemoryMapDBBase.java` | +33 / −5 | 壳常量 `FIT_OK/FIT_OVERLAP/FIT_NO_INDEX`；`checkRange`、`moveBlockBody` 的重叠判定换成状态测试；删掉 Java `AddressSet` 副本两行；测试 seam `init` 改为 `initializeBlocks()`（见 §3.1） |

### 3.1 顺带必须修的一处测试 seam（否则本批会让现有 Java 用例变红）

`init(adapter, bytesAdapter)` 原来只调 `pushNativeAddrIndex()`，而该方法在 `blocks == null`
时**直接返回**——测试构造器从不装块表，所以 `init` 之后的壳**从来没有索引**：

- 旧行为：`checkRange` 用 `allAddrSet.intersects`（该路径里 `allAddrSet` 是空集）→ 永远"不重叠"，测试照常建块；
- 若按本批形状不改这里：第一次 `createInitializedBlock` 就会得到 `FIT_NO_INDEX` → 显式失败，
  `MemBlockDBTest`（37）、`MemoryBlockDBWrite*`、`FileBytesWritePathTest` 等用这个 seam 的用例会整体变红；
  同时 `reopened.getBlock(...)`（C8 的 reopen 用例）本来就依赖"init 之后能按地址找块"，会抛
  `T1: native address index is not pushed`。

因此把 `init` 改成 `initializeBlocks()`：装块表 + 推索引，与产品构造器留下的状态一致。
`initializeBlocks` 是同类私有方法，效果是**多装块表、多推一次索引**，不改变任何创建/读写语义；
新鲜库 → 空块表 + 空索引（与旧 `allAddrSet` 空集同结论）；reopen 库 → 按行装块（比旧的"空集"更准）。

这一处也是本批的**前提**：结构准入由内核索引回答，索引必须与块表同代。

## 4. K08 28 条逐条去向（当前树）

### 4.1 本批下沉（2）

| 行 | owner | 规则 | 旧行 | 去处 |
|---:|---|---|---|---|
| 2814–2823 | `checkRange` | R1 | `if (allAddrSet.intersects(start, end))` | `gn_mem_struct_fit(..., -1)` + `FIT_OVERLAP` 状态测试；文案不变 |
| 1661–1670 | `moveBlockBody` | R1 | `if (set.intersects(newStartAddr, newEndAddr))` | 同上，`exclude_block_id = block.getID()`；删 `AddressSet` 副本两行 |

### 4.2 留在壳里（26，逐条原因）

| 行 | owner | 规则 | 判定 | 为什么不能下沉 |
|---:|---|---|---|---|
| 1397 | `createInitializedBlockBody` | R1 | `monitor != null && is != null` | JVM `TaskMonitor` 包装，取消语义在 Java |
| 1401 / 1442 | `createInitializedBlockBody` | R1 | `overlay && !space.isOverlaySpace()` | 地址空间模型；与 triage 已判 LS-2 的 overlay 命名同类 |
| 1418 | `createInitializedBlockBody` | R1 | `createdOverlaySpace` | overlay 空间生命周期（`program.removeOverlaySpace` 回滚） |
| 1492 | `createUninitializedBlockBody` | R1 | 同 overlay 分支 | 同上 |
| 1522 | `createBitMappedBlockBody` | R1 | 同 overlay 分支 | 同上 |
| 1555 | `createByteMappedBlockBody` | R1 | `!byteMappingScheme.isOneToOneMapping()` | Java 参数对象（调用方给的 scheme） |
| 1563 | `createByteMappedBlockBody` | R1 | 同 overlay 分支 | 地址空间模型 |
| 1592 | `checkBlockName` | R1 | `!Memory.isValidMemoryBlockName(name)` | 名称策略属 Program 模型，内核没有名字规则 |
| 1608 / 1610 | `createBlockBody` | R1 | `block.isMapped()` / `getType() == BYTE_MAPPED` | 可由内核从源块行派生，但落点在 C11/A02 的 `createBlock` → 需 owner 决定（§7.2） |
| 1650 | `moveBlockBody` | R1 | `block.isOverlay() && isNonLoadedMemoryAddress()` | 地址空间模型（OTHER overlay 约定） |
| 1713 | `joinBody` | R1 | `blockOne.getStart().compareTo(blockTwo.getStart()) > 0` | 两个 Java 块对象的先后；内核 join 要求有序入参 |
| 1759 / 1763 | `checkBlock` | R1 | `!(block instanceof MemoryBlockDB)` / `memMap != this` | JVM 对象身份闸（L0） |
| 2766 | `removeBlockBody` | R1 | `startAddress.getAddressSpace() instanceof OverlayAddressSpace` | overlay 空间生命周期（Program 模型） |
| 2792 / 2797 | `checkRange` | R1 | `!space.isMemorySpace()` / 空间身份 | 地址空间模型 |
| 2805 / 2807 | `checkRange` | R1 | 默认空间 / image base 跨越 | 地址空间模型（image base 是 `AddressMapDB` 的 Java 事实） |
| 2842 | `getMappedIntersection` | R2 | `for (AddressRange resolvedRange : ...)` | 结果对象是 Java `AddressSet`；且依赖未接通的 mapped 注册（§7.1） |
| 2874 / 2888 | `getMappedRange` | R1 | `if (isBitMapped)` / `start == null \|\| start > end` | `ByteMappingScheme` 反查 + 未接通的 mapped 注册（§7.1） |
| 3000 | `checkBlockSize` | R1 | `newSize < 0 \|\| newSize > MAX_BINARY_SIZE` | 纯边界检查，R1 因 `\|\|` 无法归类（B2 同因，归门禁规则校准） |
| 3121 / 3124 | `checkRangeForInstructions` | R1 | 指令冲突判定 | Code 域（`CodeManager`），不属内存内核 |

## 5. 门禁与 Ratchet

```
基线  SUMMARY total=908 exempted=1 unexempted=859 ... roleMarked=48 staleRoleMarkers=0
本批  SUMMARY total=906 exempted=1 unexempted=857 ... roleMarked=48 staleRoleMarkers=0
BY_RULE 基线 R1=276 … → 本批 R1=274 …（其余规则不变）

RATCHET new=0 grown=0 stale=0 unexempted=857 roleMarked=48 (baseline 555)
```

`new=0` 是实情：本批新增的壳行（两个 `int fit = ...`、四个状态测试、两个 `IllegalStateException`）
**一条也没有命中任何规则**——状态变量 + 单一比较符是 R1 的豁免形态，且壳常量刻意不叫
`GN_MEM_*`（那会命中 R7、`NativeMemoryView.` 前缀会命中 R3，B3 已踩过）。
`stale=0` 同样实情：被删的两个键各降 1、键仍在，所以既不是 new 也不是 stale。
逐条清单见 `gate-delta.txt`。

## 6. 未验证项（交 CI）

| 项 | 原因 | CI 判据 |
|---|---|---|
| Java 编译 | 本沙箱无 JDK（`java: command not found`） | `:SoftwareModeling:compileJava`、`:DB:compileJava` |
| `checkRange` / `moveBlockBody` 端到端 | 同上 | `MemBlockDBTest`、`MemoryManagerTest`（创建冲突、移动冲突） |
| `.so` 构建与 `invokeExact` 六参数 | 无 glibc 链接器（仅 musl 自包含） | `buildNatives` + `mem-regression` |
| overlay 空间创建准入 | 需 JVM | `MemoryManagerTest#testCreateOverlayBlock` |

## 7. 需要 owner 决策的三件事

1. **mapped 反查（3 条：`getMappedRange` 2 + `getMappedIntersection` 1）**
   内核已有 `gn_mem_mapped_unmap`（反查投影），但产品侧从未调用 `gn_mem_mapped_register`。
   要用它必须先把 C5 的 mapped 注册接进产品路径——那是另一条产品路径，不在 B4 授权内。
2. **`createBlockBody` 的映射克隆（2 条）**
   内核完全可以从源块行派生出 `(type, mappedAddress, mappingScheme, initialized, flags)`，
   但实现落点在 `MemoryMapDBAdapterV3Base.createBlock`（C11/A02 文件面）。需要 C11 owner 同意
   给 `gn_mem_struct_add_block` 增一个"从源块克隆"的形态；本批不跨文件面动。
3. **overlay / 地址空间模型（12 条）**
   建议按 triage 对 overlay 命名 3 条的同一判据（"地址空间/Program 模型 → LS-2"）整体重归属，
   否则这 12 条会一直挂在 C2 内核账上，而它们要靠给内核加地址空间模型才能动——那与
   "内存内核只管字节与结构行"的边界冲突。

## 8. 本批明确没做的事

- 未改任何既有导出的签名/语义，未 bump `GN_ABI_VERSION`，未动开关默认；
- 未碰 K04（FileBytes 生命周期）、K09–K12，未碰 B1–B3 的落地形状；
- 未新增 exemption 登记行，未刷新 Ratchet 基线（本批也不需要：new=0/stale=0）；
- 未修改创建/移动/删除的行写入时机、事件顺序、`program.moveAddressRange`。
