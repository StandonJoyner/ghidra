# C2-B2 设计（冻结点）

- 批次：C2 内核批 **B2**（读路径 K01 38 条 + 镜像投影 span key K05 2 条 = 40）
- 基线：`master fe9199b9`（B1 合并提交），工作分支 `c2/b2`
- 范围裁定：`c2-232/REPORT.md` §4.1/§4.2 的 B2 行（`gn_mem_route_probe` 读路由四分法、`gn_mem_set_span_lengths`）
- 硬约束：**append-only**；`GN_ABI_VERSION` 仍 `0x0001_0006`；不改既有结构布局/错误码/签名；不动开关默认；不碰 B3/B4、K09/K10/K11/K12
- 头文件：`native/ghidra-native/include/ghidra_native_db.h` 仅在**末尾追加**（W1 独占，追加前以本文件报告）

---

## 1. 为什么要两个符号（现状与缺口）

### 1.1 K01：`-12` 把四种含义并成一个码

`gn_mem_get_into` 对"不能服务"只回答 `-12`（`GN_MEM_NOT_IN_BLOCK`），而 `plan_spans`
内部其实分得清四种原因（`ffi_mem.rs:1393-1497`）：uninitialized span、unrouted span
（= FileBytes 无链窗口）、mapped span 无注册记录、以及 FileBytesLive 无层链记录 /
链偏移超 32 位。Java 壳必须自己重算一遍才知道该"抛哪种产品文案"，于是
`MemoryBlockDBBase.isNativeReadAvailable` / `canRouteToNative` / `indexOfSubBlockAt`
三件套在壳里复制了内核已有的判定（K01 的 25 条路由判定就是这个）。

改 `-12` 的语义会动既有导出，禁止；所以新增一个**只读探测**导出，让内核把
`-12` 的四种含义分开说清楚，壳只做"状态→产品文案"。

### 1.2 K05：key 派生留在 Java 的代价

`pushNativeProjectionKeys` 每个子块调两次 `AddressMapDB.getKey` 再推裸 long
（`gn_mem_set_span_keys`）。triage 建议 `gn_mem_set_span_lengths(..., lengths[])`
让内核用已绑定快照派生 key。

**本批采用更小的形状**（§5 说明理由）：不传 `lengths[]`，内核直接用**已 attach 的
镜像**里的 span 长度 + `gn_mem_bind_sources` 绑定的地址映射快照派生 key。
语义等价（镜像就是 Java `buildNativeImage()` 推上来的同一份长度），但少一个
调用参数、少一个 Java 侧数组构造循环。

> **与 DA123 的边界（本批明确反转一条）**：`ffi_mem.rs:2148-2162` 写着"内核从不派生
> key、`gn_mem_key_*` 不得添加"。本批的 `gn_mem_set_span_projection` 确实在核内派生
> key，故在此显式登记反转，并把边界收窄为：
> 1. 只服务**内存镜像的 initialized 投影**，不新增任何通用 key 导出；
> 2. 派生的**唯一实现**是 `db::address_map::Store::encode_relative(OP_MATCH)`——与
>    Java `nativeGetKey(addr, false)` 走的是同一份内核代码，不是第二套算法；
> 3. `create` 语义仍归 Java：内核只回 `NEEDS_BASE` + 需要基址的子块内偏移，
>    由 Java 用 `AddressMapDB.getKey(addr, true)` 落库并重新绑定快照。
> 反转只到"用同一份快照、同一份 encode 派生投影 key"，不扩散到读写路径。

---

## 2. K01：`gn_mem_route_probe`

### 2.1 ABI 面（头文件末尾追加）

```c
/* C2-B2/K01：读路由探测。返回的是"该走内核还是该走 Java 子块遍历"的判定，
   不读一个字节、不改任何计数。 */
#define GN_MEM_ROUTE_SERVED             0u  /* 区间内 span 都可服务 */
#define GN_MEM_ROUTE_UNINITIALIZED      1u  /* 触到未初始化 span：Java 子块遍历负责 */
#define GN_MEM_ROUTE_MAPPED_UNSUPPORTED 2u  /* mapped span 无注册/侧状态，或 oracle 模式 */
#define GN_MEM_ROUTE_NO_WINDOW          3u  /* FileBytes span 无链窗口（镜像里的 unrouted） */
#define GN_MEM_ROUTE_NOT_SERVED         4u  /* 其余"内核此刻不服务"：Java 兜底 */

int32_t gn_mem_route_probe(gn_handle bm, int32_t block_id, int64_t offset, int64_t len,
                           uint32_t *out_status, int64_t *out_span_end);
```

- 结构体：**无**（不新增 `#[repr(C)]` 结构；两个 out 标量）。
- 返回值：`GN_OK(0)` 表示"判定已写入 out"；`-1` 坏句柄；`-2` 参数非法/镜像未 attach；
  `-101` panic。
- `out_span_end`：可服务前缀的块内末端；`SERVED` 时等于 `offset+len`，
  否则等于第一个决定性命中 span 的 `block_offset`。供诊断与后续前缀读，本批 Java 不用。

### 2.2 判定顺序（与 Java 旧实现逐条对齐）

镜像里 `[offset, offset+len)` 解析出的 span 按**块内偏移升序**逐个看，**第一个决定性
span 决定状态**（对齐旧 `canRouteToNative` 的单循环首次命中语义）：

| span 种类 | 状态 |
|---|---|
| `Uninitialized` | `UNINITIALIZED` |
| `Unrouted`（= `buildNativeImage` 给 FileBytes 无窗口打的 tiling 标记） | `NO_WINDOW` |
| `BitMapped`/`ByteMapped`，且无覆盖它的 mapped 注册记录 | `MAPPED_UNSUPPORTED` |
| `FileBytesLive`，且无覆盖它的层链记录 | `NOT_SERVED` |
| 其余（`Buffer`/`FileBytes`/覆盖良好的 mapped） | 继续看下一个 span |

全部 span 通过后，再按 `plan_spans` 的其余两条拒绝条件复判（这两条旧实现是
"路由通过 → 读了才 -12 → 回落 Java"，所以这里报 `NOT_SERVED` 而不是 `SERVED`）：

| 条件 | 状态 |
|---|---|
| span 的链在 attach 时被记为 unavailable（`-13` 的来源） | `NOT_SERVED` |
| 非 mapped span 的 `chain_offset` 超出 `i32`（`-12` 的来源） | `NOT_SERVED` |

> **不改判定结果**：旧实现块级的两道闸（首子块既非 initialized 也非 mapped → Java 遍历；
> mapped 块 + 测试树 oracle → Java 遍历）**原样保留在壳里**，在调用 probe 之前short-circuit
> （`probeRoute` 前两个 `if`）。原因：`MemoryBlockNativeDifferentialTest` 的 oracle 与
> `fileBytesHits` 计数就是按这两道闸算的，改成按区间判定会让它的期望值失配，而那不是本批
> 要动的语义。

### 2.3 生命周期

- **无游标、无状态**：一次调用一次判定，不持有句柄，`attach/reload/detach` 后无需清理。
- 前提：镜像必须已 attach（Java 壳在探测前 `pushNativeImage`）；未 attach 回 `-2`，
  Java 视为"无原生"走遍历。
-  `attach/reload` 之间调用是安全的：镜像要么是旧版要么是新版，判定按调用时刻的镜像算。

### 2.4 Java 调用点

| 位置 | 改动 |
|---|---|
| `MemoryBlockDBBase.probeRoute(offset,len)`（新增） | 块级两道旧闸 → view/mgr 解析 → `pushNativeImage` → mapped 源镜像 → `view.routeProbe(...)` |
| `getByteBody` | `probeRoute` 状态分发；`SERVED` 读内核；`MAPPED_UNSUPPORTED`/`NO_WINDOW` 抛原文案；其余走 Java 子块 |
| `getBytesBody` | 同上；`len==0` 提前返回 0；走 Java 时原 `while` 循环搬进 `walkInto`（行为不变） |
| `readNative` | 只剩 `getInto` + `nativeOutcome` + 失败文案；`-12`（GAP）依旧回 `-1` 让调用方走 Java（mapped 块仍抛显式失败） |
| `imageFailure`（新增） | 镜像 push 失败的产品文案（mapped → `mappedFailure`，其余 → 原文的 "image unavailable" ISE），与旧 `readNative` 一致 |
| `isNativeReadAvailable` / `canRouteToNative` | **删除**（判定进内核） |
| `indexOfSubBlockAt` | **保留**（`getSubBlock` 的二分缓存仍在用，属纯 Java 簿记） |

---

## 3. K05：`gn_mem_set_span_projection`

### 3.1 ABI 面（头文件末尾追加）

```c
/* C2-B2/K05：用已绑定地址映射快照 + 已 attach 镜像的 span 长度，派生并推送
   本块的 initialized 投影（照旧是 best-effort：状态由 out 说明，壳吞掉）。 */
#define GN_MEM_SPAN_STORED      0u  /* 已存储：block_addr + span_keys，generation+1 */
#define GN_MEM_SPAN_NEEDS_BASE  1u  /* 某个边界所在的 4GiB key 窗口没有基址：未存储 */
#define GN_MEM_SPAN_NO_KEY      2u  /* 该地址不可编码（INVALID_ADDRESS_KEY）：未存储 */
#define GN_MEM_SPAN_SIZE       24u  /* sizeof(gn_mem_span_res) */

typedef struct gn_mem_span_res {
    uint32_t size;        /* offset 0；调用方填 24，内核校验 >= 24 */
    uint32_t status;      /* offset 4；GN_MEM_SPAN_* */
    int64_t  need_offset; /* offset 8；NEEDS_BASE 时为需要基址的子块内偏移 */
    int64_t  reserved;    /* offset 16；保留 0 */
} gn_mem_span_res;

int32_t gn_mem_set_span_projection(gn_handle bm, int32_t block_id, uint32_t space_id,
                                   int64_t base_offset, uint32_t can_read, uint32_t can_write,
                                   uint32_t can_execute, gn_mem_span_res *out);
```

- `can_read/can_write/can_execute`：Java 侧 `isReadBody/isWriteBody/isExecuteBody()`
  三个布尔，内核合成 `perm = read?1|write?2|execute?4`（合法 0..7，否则 `-2`）。
  这样做是为了把壳里那行 `(isReadBody() ? 1 : 0) | ...` 三元彻底移出，
  不必在壳里再写一份位编码（K05 第 1 条命中）。
- **不传 `lengths[]`**：长度取自已 attach 的镜像（见 §5）。
- `perm`/`space_id`/`base_offset` 校验与 `gn_mem_set_block_addr` 一致
  （`perm<=7`、`base_offset>=0`）；`base_offset` 是该块首字节的**空间偏移**。
- 既有 `gn_mem_set_block_addr` / `gn_mem_set_span_keys` **原样保留**（append-only），
  本批之后 Java 不再调用它们。

### 3.2 派生算法（与 Java `pushNativeProjectionKeys` 逐条对齐）

对镜像里第 i 个 entry（块内偏移 `bo`、长度 `n`）：

```
lo_off = base_offset + bo
hi_off = base_offset + bo + n - 1
key_lo = encode_relative(desc(space_rank, lo_off), OP_CREATE)
key_hi = encode_relative(desc(space_rank, hi_off), OP_CREATE) + 1
```

- `desc(rank, off)` = `{ rank, type_: 该 space 的类型, offset: off, flags: 0, namespace: 0 }`；
  `encode_relative` 对内存类 space 走 `encode_memory_relative`，与 Java
  `nativeGetKey(addr, create)`（`gn_addr_map_encode`）**同一函数**。
- 用 `OP_CREATE` 而不是 `OP_MATCH`：Java 走的是 `getKey(addr, true)`，缺基址时
  `OP_MATCH` 只会答"不可编码"，`OP_CREATE` 才答 `NeedCreate`；基址存在时两者 key 相同。
  内核只**探测**，从不创建（`NeedCreate` 原样上报）。
- `space_rank`：在 `gn_mem_bind_sources` 绑定的 `space_ids[]` 里反查 `space_id` 的位置；
  找不到 → `NO_KEY`（壳侧就是"该地址不可编码"的旧行为：吞掉、整块不进投影）。
- `encode_relative` 结果：`Key(k)` → 用；`NeedCreate` → `NEEDS_BASE` + `need_offset=bo`，
  **整块不存储**；`Invalid`/`IllegalClass` → `NO_KEY`，整块不存储。
- 全部成功才写 `block_addr` + `span_keys`，并把 `generation` 加一（与旧路径一致，
  旧路径是两次推送各加一，这里是合并成一次加一；`generation` 只是"投影变了"的信号，
  §7 记录这个计数变化）。

### 3.3 `NEEDS_BASE` 的处理（create 仍归 Java）

基址是 4 GiB 对齐窗口（`AddressMapDB.BASE_MASK = ~0xFFFF_FFFF`），所以块首/块尾两个
`getKey(_, true)` 覆盖了绝大多数块的**全部** span 边界。壳侧顺序：

```java
AddressMap addrMap = authorityMemMap.getAddressMap();
addrMap.getKey(startAddress, true);                    // 首字节窗口落库（create 归 Java）
addrMap.getKey(startAddress.add(length - 1), true);    // 末字节窗口落库
NativeImageSources.bind((MemoryBlockDB) this, mgr);    // 基址可能有新增 → 重新绑定快照
view.setSpanProjection(mgr, blockId, space, base, isReadBody(), isWriteBody(), isExecuteBody());
```

- `NEEDS_BASE` 只在"块跨过 3 个以上 4 GiB key 窗口"（块长 > 8 GiB 且中间窗口无基址）
  时出现；此时投影整块跳过（best-effort，读路径不受影响），§7 记为已知边界。
- `addrMap.getKey` 抛出的 `RuntimeException`（零长块的 `add(-1)` 等）照旧被
  `pushNativeProjectionKeys` 的 `catch` 吞掉 → 该块不进投影，与旧行为相同。

### 3.4 Java 调用点

`MemoryBlockDBBase.pushNativeProjectionKeys(view, mgr, blockId)`：删除 `perm` 三元与
key 循环，改为上面 4 行；其余（调用点、时机、`synchronized` 锁序、best-effort 吞异常）
不变。锁序不变：块锁 → `AddressMapDB` 锁（旧代码同样在块锁内调 `getKey`）。

---

## 4. ABI 与头文件

- 新增 1 个结构体（`gn_mem_span_res`，24B/8）+ **2** 个导出；
- 新增 8 个常量（5 个 `GN_MEM_ROUTE_*` + 3 个 `GN_MEM_SPAN_*`，`GN_MEM_SPAN_SIZE` 为结构大小宏）；
- 不改任何既有结构布局、既有导出签名、既有错误码；`GN_ABI_VERSION` 不动（`0x0001_0006`）；
- `check-header-exports.ps1` 期望声明数/导出数由 **315=315 → 317=317**（`_Static_assert` 同步）。

## 5. 与 triage 建议的偏差（本批只这一处）

| 项 | triage | 本批 | 理由 |
|---|---|---|---|
| K05 入参 | `gn_mem_set_span_lengths(block_id, space, base, lengths[])` | `gn_mem_set_span_projection(block_id, space, base, read, write, execute, out)` | `lengths[]` 与镜像里 `sub_blocks()[i].byte_len` 是同一份数据（Java 就是用 `subs[i].byteLen()` 构造它），传进来只会多一个 Java 数组构造循环（R2）。去掉后 Java 只剩一次调用；`read/write/execute` 三个布尔替代 `perm`，把壳里的三元也去掉。语义、顺序、原子性、best-effort 全部不变。 |
| K01 返回 | `status + span_end` | 同 | 按建议实现；`span_end` 本批只作诊断（判定语义只需要 status）。 |

## 6. 验收口径

1. **两侧对拍**（Rust 侧直接对内核）：路由四分法四种输入 × 前向/反向边界；span 长度
   与 key 边界（含 `NEEDS_BASE`、`NO_KEY`、跨 4 GiB 窗口）；`NOT_SERVED` 的两条
   `plan_spans` 复判条件。
2. **Java 参考实现对拍**：用例内用 Java 语义逐行转写的 oracle（`AddressMapDB.getKey`
   的 key 编码、子块遍历的判定顺序）比对内核输出，逐条断言。
3. **不回归**：`cargo test` 全绿（基线 28 suites / 979 passed / 0 failed）。
4. **门禁**：`check-thin-shell.ps1` Full 模式 `unexempted <= 892`，逐行给出 K01/K05 的
   增减清单；`cursor-driver` 角色标记**只落本批新增行**（逐条清单）。
5. **头文件**：`check-header-exports.ps1` 317=317。
6. Java 编译/单测、`.so` 构建：**本沙箱无 JDK/Gradle/链接器**，交 CI（§8 写明 CI 该看哪些）。

## 7. 已知边界（全部有意，且都不改变可观察结果）

1. **镜像 attach 时机提前**：探测前必须 attach，所以"首子块是 hole 但块是 mapped/initialized"
   的块在第一次读时建镜像（旧实现只在真要走内核时才建）。块级两道闸保留，判定结果不变。
2. **投影 generation**：旧路径 `set_block_addr` + `set_span_keys` 各 +1，新路径 +1。
   只影响快照对比的复发次数，不影响内容。
3. **>8 GiB 块跨 3 个以上 key 窗口**：投影整块跳过（§3.3），读路径不受影响。
4. **`plan_spans` 的两条拒绝条件**（链 unavailable / chain_offset 超 i32）现在由 probe
   报 `NOT_SERVED`，Java 照旧回落子块遍历——与旧 `-12 → 返回 -1 → 遍历` 等价。
5. **基址创建从"逐 span 边界"变成"块首/块尾两点"**：同一 4 GiB key 窗口内的 span 边界
   共用基址，所以落库的基址集合与旧实现相同（除非块跨 3 个以上窗口）。
