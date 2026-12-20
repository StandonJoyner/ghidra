# C2-B2 契约（append-only，`GN_ABI_VERSION` 不动）

头文件：`native/ghidra-native/include/ghidra_native_db.h`（末尾追加）
实现：`native/ghidra-native/src/db/ffi_mem.rs`

## 1. 导出面

```c
#define GN_MEM_ROUTE_SERVED             0u
#define GN_MEM_ROUTE_UNINITIALIZED      1u
#define GN_MEM_ROUTE_MAPPED_UNSUPPORTED 2u
#define GN_MEM_ROUTE_NO_WINDOW          3u
#define GN_MEM_ROUTE_NOT_SERVED         4u

int32_t gn_mem_route_probe(gn_handle bm, int32_t block_id, int64_t offset, int64_t len,
                           uint32_t *out_status, int64_t *out_span_end);

#define GN_MEM_SPAN_STORED      0u
#define GN_MEM_SPAN_NEEDS_BASE  1u
#define GN_MEM_SPAN_NO_KEY      2u
#define GN_MEM_SPAN_SIZE       24u

typedef struct gn_mem_span_res {   /* 24 bytes, 8-byte aligned */
    uint32_t size;        /* 0  */
    uint32_t status;      /* 4  */
    int64_t  need_offset; /* 8  */
    int64_t  reserved;    /* 16 */
} gn_mem_span_res;

int32_t gn_mem_set_span_projection(gn_handle bm, int32_t block_id, uint32_t space_id,
                                   int64_t base_offset, uint32_t can_read, uint32_t can_write,
                                   uint32_t can_execute, gn_mem_span_res *out);
```

- 结构体 1 个（`gn_mem_span_res`），`_Static_assert`（C11）与 `static_assert`（C++）各 4 条：
  `sizeof==24`、`status@4`、`need_offset@8`、`reserved@16`。
- `check-header-exports.ps1`：`declarations=315 exports=315` → **`317=317`**（`RESULT PASS`）。
- 既有导出、既有结构（`GnMemSub`、`GnMemSources`、`GnMemInitSeg`、`GnMemFileBytesChain` 等）、
  既有错误码（`-1/-2/-12/-13/-101/-102`…）**均未改**。
- `GN_ABI_VERSION` 仍 `0x0001_0006`。

## 2. `gn_mem_route_probe`

| 项 | 契约 |
|---|---|
| 前提 | 块镜像已 attach（壳先 push 再 probe）。未 attach → `-2` |
| 输入 | `offset>=0`、`len>=0`；解析用与所有读相同的钳位，`offset>=block_len` → 空 span 集 → `SERVED` |
| 判定 | 区间内 span 按块内偏移升序，**第一个决定性命中** | 
| 语义 | 只判定，不读字节、不动计数、不动 generation |
| 输出 | `*out_status = GN_MEM_ROUTE_*`；`*out_span_end` = 可服务前缀末端（`SERVED` 时 `offset+len`，否则决定性命中 span 的 `block_offset`） |
| 返回 | 任一判定都是 `0`（判定是结果不是错误）；`-1` 坏句柄；`-2` 参数非法/未 attach；`-101` panic |
| 生命周期 | 无游标、无句柄、无状态：attach/reload/detach 之间随手可调 |
| 线程 | 与既有 mem 导出同一把注册表锁；不回调壳、不取第二把锁 |

判定明细：

| span 种类 / 条件 | 状态 |
|---|---|
| `Uninitialized` | `UNINITIALIZED` |
| `Unrouted`（FileBytes 无链窗口的 tiling 标记） | `NO_WINDOW` |
| `BitMapped`/`ByteMapped` 无覆盖注册记录 | `MAPPED_UNSUPPORTED` |
| `FileBytesLive` 无覆盖层链记录 | `NOT_SERVED` |
| 链在 attach 时记为 unavailable（`-13` 来源） | `NOT_SERVED` |
| 非 mapped span 的 `chain_offset` 超 `i32`（`-12` 来源） | `NOT_SERVED` |
| `Buffer` / `FileBytes` / 覆盖良好的 mapped，且全部通过 | `SERVED` |

## 3. `gn_mem_set_span_projection`

| 项 | 契约 |
|---|---|
| 前提 | 块镜像已 attach（`-2` 否则）；`gn_mem_bind_sources` 已绑定快照 |
| 派生 | 镜像第 i 个 entry（块内偏移 `bo`、长 `n`）：`key_lo = key(base+bo)`，`key_hi = key(base+bo+n-1)+1`；`key` 走 `address_map::Store::encode_relative(OP_CREATE)`（与 `AddressMapDB.getKey(addr, true)` 同一实现；内核只探测、不创建） |
| perm | `can_read?1 | can_write?2 | can_execute?4`（入参按 0/1 取值，`min(1)` 归一） |
| 原子性 | 全有或全无：`STORED` 时写 `block_addr` + `span_keys` 并 `generation+1`；`NEEDS_BASE`/`NO_KEY` 不落任何状态 |
| `NEEDS_BASE` | `need_offset` 给出需要基址的边界（块内偏移）；壳用 `AddressMapDB.getKey(addr,true)` 落库、重绑快照后可再推 |
| `NO_KEY` | 地址不可编码 / 快照或 rank 缺失 / key 区间为空或反序 / `key+1` 溢出：整块不投影 |
| 返回 | 两种业务结果都是 `0`；`-1` 坏句柄；`-2` 参数非法/未 attach/`size<24`；`-101` panic |
| 生命周期 | 无游标；attach/reload 会清空该块的 `span_keys`/`block_addr`（既有行为） |

## 4. 与 DA123 的边界

`ffi_mem.rs` 里"内核从不派生 key"的注释由本批显式反转一条，边界写在 DESIGN §1.2 与
`gn_mem_set_span_projection` 的头文件注释里：只服务内存镜像的 initialized 投影；只用
`address_map::Store::encode_relative`（同一份代码）；`create` 仍归 Java。
