# C2-B3 契约（append-only，`GN_ABI_VERSION` 不动）

头文件：`native/ghidra-native/include/ghidra_native_db.h`（B2 段之后、`static_assert` 块之前追加）
实现：`native/ghidra-native/src/db/ffi_mem.rs`（文件末尾追加 `C2-B3` 段）

## 1. 导出面

```c
/* K07 遗留：单元素多字节写 */
GN_API int32_t gn_mem_put_multibyte(gn_handle bm, uint32_t space_id, int64_t start_offset,
                                    uint32_t width, uint32_t big_endian, uint64_t value,
                                    GnCrossReadResult *result);

/* K02：单块写拒绝探针 */
#define GN_MEM_WRITE_PROBE_OK            0u
#define GN_MEM_WRITE_PROBE_UNINITIALIZED 1u
#define GN_MEM_WRITE_PROBE_MAPPED        2u
#define GN_MEM_WRITE_PROBE_NOT_SERVED    3u
GN_API int32_t gn_mem_write_probe(gn_handle bm, int32_t block_id, int64_t offset, int64_t len,
                                  uint32_t *out_status);
```

- **无新结构体**：写侧结果复用 `GnCrossReadResult`（32B/8），探针用 `uint32_t*`。
  因此本批没有新增 `_Static_assert`（既有断言块未改）。
- `check-header-exports.ps1`：`declarations=317 exports=317` → **`319=319`**（`RESULT PASS`）。
- 既有导出、既有结构、既有错误码（`-1/-2/-12/-13/-101`…）**均未改**。
- `GN_ABI_VERSION` 仍 `0x0001_0006`（未 bump）。

## 2. `gn_mem_put_multibyte`

| 项 | 契约 |
|---|---|
| 输入 | `width ∈ {2,4,8}`（`1` 走 `gn_mem_put_bytes_at`）；`big_endian ∈ {0,1}`；`value` 为元素值，调用方符号扩展为 64 位，内核取低 `width` 字节 |
| 装配 | `value.to_le_bytes()[..width]` 是元素（与主机端序无关），`big_endian==1` 时反转 |
| 写入 | 直接调用 `cross_write_checked`（= `gn_mem_put_bytes_at` 的同一份循环）：地址索引 → 块 → 下一地址；跨块、贴洞、未初始化 span、mapped 未注册、FileBytes 无层链记录、链不可达、部分写前缀、每块 `GN_EV_MEM_BYTES_CHANGED`，全部与该导出逐字节一致 |
| 输出 | `result->count` = 实际写入字节数（0..width）；`result->status` = `GN_CROSS_WRITE_*`（0/1/2/3/4）；`result->end_addr` = 循环停下地址；`reserved` 清零 |
| 返回 | `0` 循环跑过（读 `result`）；`-1` 坏句柄；`-2` 宽/端序/result 指针非法；`-101` panic |
| 前提 | 无节点/游标；句柄须为 `gn_bmgr_open` 的 `gn_handle` |
| 线程 | 与既有 mem 导出同一注册表锁；`cross_write_checked` 内部再走 `with_bm` 的每句柄锁 |

## 3. `gn_mem_write_probe`

| 项 | 契约 |
|---|---|
| 前提 | 块镜像已 attach（壳先 push 再写）。未 attach → `-2` |
| 输入 | `offset>=0`、`len>=0`；解析用与写相同的钳位，`offset>=block_len` → 空 span 集 |
| 判定顺序 | ① 窗内含 `Uninitialized` span → `UNINITIALIZED`；② 块**首个** sub-block 是 `BitMapped`/`ByteMapped` → `MAPPED`；③ `plan_write_prefix` 拒绝或可写前缀短于解析长度 → `NOT_SERVED`；④ 其余 → `OK` |
| 语义 | 只判定：不写字节、不动 `NATIVE_SERVED_WRITES` 类计数、不动 generation、不打开链 |
| 输出 | `*out_status = GN_MEM_WRITE_PROBE_*` |
| 返回 | 任一判定都是 `0`；`-1` 坏句柄；`-2` 参数非法/未 attach；`-101` panic |
| 线程 | 取注册表锁两次（先读镜像事实、释放后再 `plan_write_prefix`），锁不重入、无嵌套 |

`MAPPED` 用"块首 span"而非"窗内 span"，是为了与旧壳 `isMappedBody()` 的文案选择一致
（DESIGN §5.3）；`route_probe` 的 `MAPPED_UNSUPPORTED` 才按窗内 span 判。

## 4. Java 侧绑定（参数个数三方一致）

| 符号 | C 原型 | `FunctionDescriptor` | `invokeExact` |
|---|---|---|---|
| `gn_mem_put_multibyte` | 7 | `LONG,INT,LONG,INT,INT,LONG,ADDRESS` | 7 |
| `gn_mem_write_probe` | 5 | `LONG,INT,LONG,LONG,ADDRESS` | 5 |

（B2 首轮 CI 因 `FunctionDescriptor` 多一个 `JAVA_INT` 红过：四处个数必须同源核对。）

## 5. 未改动的契约

- `gn_mem_put_into` / `gn_mem_put_bytes_at` 的错误码、部分写窗口、事件时机；
- `FileBytes` 影子重建与变更通知（`refreshFileBytesAfterNativeWrite` / `fileBytesModified`）
  的调用时机、参数、次数——K04 整体未下沉（DESIGN §0）。
