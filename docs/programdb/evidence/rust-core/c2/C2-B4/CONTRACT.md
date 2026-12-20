# C2 B4 ABI 契约（append-only）

- 新增导出：**1**（`gn_mem_struct_fit`）
- 新增结构体：**0**
- 新增错误码：**0**（复用 `-100` / `-2`，状态走 `uint32_t`）
- `GN_ABI_VERSION`：**未改**，仍 `0x0001_0006`
- 既有导出：`gn_mem_struct_plan` / `_commit` / `_abort` / `_add_block` / `gn_mem_set_addr_index` /
  `gn_mem_find_block` / `gn_mem_addr_set_ranges` / `gn_mem_addr_index_generation` **签名与语义均未动**

## 1. 声明（`native/ghidra-native/include/ghidra_native_db.h:3304`）

```c
#define GN_MEM_FIT_OK        0u
#define GN_MEM_FIT_OVERLAP   1u
#define GN_MEM_FIT_NO_INDEX  2u

GN_API int32_t gn_mem_struct_fit(gn_handle bm, uint32_t space_id,
                                 int64_t start_offset, int64_t end_offset,
                                 int32_t exclude_block_id,
                                 uint32_t *out_status);
```

无结构体 ⇒ 无新增 `_Static_assert` / `static_assert`。

## 2. 参数

| 序号 | 名称 | 类型 | 说明 |
|---:|---|---|---|
| 1 | `bm` | `gn_handle`（u64） | 完整 buffer-manager 句柄，与 `gn_mem_set_addr_index` 同一个 |
| 2 | `space_id` | `uint32_t` | `Address.getAddressSpace().getSpaceID()` |
| 3 | `start_offset` | `int64_t` | 区间首地址偏移（含） |
| 4 | `end_offset` | `int64_t` | 区间末地址偏移（含），壳由 `addNoWrap(size-1)` 得出 |
| 5 | `exclude_block_id` | `int32_t` | 要忽略的块 id；创建传 `-1`，移动传被移动块 id |
| 6 | `out_status` | `uint32_t *` | 输出 `GN_MEM_FIT_*`；必须非 NULL 且 4 字节对齐 |

## 3. 返回

| 返回 | 含义 | 是否写 `*out_status` |
|---|---|---|
| `0` | 查询完成（结论在 `*out_status`） | 是 |
| `-2` | `out_status` NULL/未对齐，或 `start_offset > end_offset`（该空间序） | 否 |
| `-100` | 句柄不是活的 buffer manager（结构族约定，未压平成 mem 读族的 `-1`） | 否 |
| `-101` | 内核 panic（FFI 边界兜底） | 否 |

## 4. 状态

| 值 | 名称 | 含义 |
|---:|---|---|
| 0 | `GN_MEM_FIT_OK` | 区间与该空间任何已登记块都不重叠；空间没有块也返回它 |
| 1 | `GN_MEM_FIT_OVERLAP` | 与某个已登记块（排除项除外）至少共享一个地址 |
| 2 | `GN_MEM_FIT_NO_INDEX` | 该 manager 从未推送地址索引，答不了；壳按 C7 显式失败 |

## 5. 契约要点

1. **只读**：不写行/链/镜像/事件，不改索引代际。可与读路径任意交错。
2. **闭区间**：`[start_offset, end_offset]`，相邻不重叠。
3. **空间序**：按 `GnMemBlockDesc.flags` bit2，取该空间第一条块的事实；空间无块时不观察序。
4. **排除语义**：`exclude_block_id` 命中即跳过该块；未知 id 不排除任何块。
5. **索引权威**：答案只依赖 `gn_mem_set_addr_index` / `gn_mem_struct_add_block` 建立的索引；
   壳必须保持"结构与索引同代"（`initializeBlocks` 后判定）。
6. **线程**：无新增锁顺序；`fit_range` 只取索引注册表的互斥量，且不与 `with_bm` 的
   每句柄锁嵌套（句柄校验在进入索引前完成并释放）。
