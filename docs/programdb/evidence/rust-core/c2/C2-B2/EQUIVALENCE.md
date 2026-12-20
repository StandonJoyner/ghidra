# C2-B2 等价性实测

两侧对拍的口径：**内核（Rust 导出）** 对 **Java 语义的逐行转写 oracle**，逐条断言，不靠"编译通过"。
用例文件 `native/ghidra-native/tests/mem_route_projection_no_jvm.rs`（16 个用例，全绿）。

## 1. K01 路由判定：四分法 + 判决顺序 + 边界

oracle 是 `MemoryBlockDBBase.isNativeReadAvailable`（旧 `:710-722`）与
`canRouteToNative`（旧 `:740-762`）的转写（`java_route`，含"块首闸"与"首个决定性子块"语义）。

| 用例 | 覆盖 | 结果 |
|---|---|---|
| `a_buffer_block_is_served_with_the_whole_range` | 纯 Buffer → `SERVED`；`span_end=offset+len`；`offset>=block_len` → 空 span 集仍 `SERVED` | PASS |
| `an_uninitialized_span_is_reported_at_its_own_offset` | 区间触 hole → `UNINITIALIZED` + `span_end`=hole 起点；贴边窗口（6..10）整窗拒绝；hole 之后恢复 `SERVED` | PASS |
| `an_unrouted_span_is_a_file_bytes_span_without_a_window` | Unrouted → `NO_WINDOW`；只读前半段仍 `SERVED` | PASS |
| `a_mapped_span_without_a_registration_is_mapped_unsupported` | mapped 无注册 → `MAPPED_UNSUPPORTED` | PASS |
| `a_written_file_bytes_layer_needs_its_chain_record` | FileBytesLive 无层链记录 → `NOT_SERVED`；补 `gn_mem_set_file_bytes_chains` 后 → `SERVED` | PASS |
| `the_first_decisive_span_wins_in_offset_order` | `[hole, unrouted, buffer]`：全窗 → `UNINITIALIZED`（不是 `NO_WINDOW`）；从 4 起 → `NO_WINDOW`；从 8 起 → `SERVED` | PASS |
| `the_verdict_matches_the_java_decision_over_a_sweep` | `offset∈[0,20) × len∈[1,8)` 全扫，与 Java oracle 的 `Native`/`WalkUninitialized` 逐一比对 | PASS |
| `a_block_whose_head_is_a_hole_is_routed_per_range` | 块首 gate 仍存在（oracle 说 `BlockHeadGate`）→ 壳在调用 probe 之前 short-circuit，probe 自身按区间判 | PASS |
| `bad_arguments_and_detached_blocks_are_refused` | `-1` 坏句柄；`-2` 负 offset/负 len/未知 flags（已删）/未 attach/空 out | PASS |

## 2. K05 span key：与地址映射 downcall 对拍

oracle 用 `gn_addr_map_encode`（`index_op=OP_MATCH`，即 Java `getKey(addr,false)` 走的同一导出）
在同一份 AMAP 快照上算 key，与被测的投影路径（rank 反查 + 偏移相加 + 高位 `+1`）逐值比对。

| 用例 | 覆盖 | 结果 |
|---|---|---|
| `span_keys_match_the_address_map_downcall` | 单 span：`key_lo/key_hi/off_lo/off_hi/space_id/block_id/perm(=5)` 全字段；`key_hi = key(last)+1` | PASS |
| `every_span_of_a_split_block_gets_its_own_key_range` | 两块 Buffer：每个 span 各自一段 key 区间，`perm=7` | PASS |
| `an_unrouted_span_stays_out_of_the_projection` | Unrouted 不投影（只有 Buffer 段） | PASS |
| `a_boundary_in_an_unbased_key_window_asks_for_a_base` | 基址只在窗口 0：块首在 4 GiB → `NEEDS_BASE` + `need_offset=0`，**不落任何状态**；补基址并重绑后 `STORED`，key 与 downcall 一致 | PASS |
| `no_snapshot_and_unknown_space_ids_have_no_key` | 未绑快照 / 未绑的 space id → `NO_KEY`，不落状态 | PASS |
| `bad_arguments_are_refused_before_anything_is_stored` | `-1` 坏句柄；负 `base_offset`；未 attach；空 out；`size<24` → 全部 `-2` 且不落状态 | PASS |
| `a_second_push_replaces_the_first` | 二次推送覆盖（`off_lo`、`perm` 都变成新的） | PASS |

## 3. Java 侧等价性（静态论证，CI 执行）

| 旧行为 | 新行为 | 等价性 |
|---|---|---|
| `isNativeReadAvailable()`：mgr≠0、块首 initialized/mapped、mapped+oracle→Java、view≠null | `probeRoute` 前两个 `if` **原样保留**这两道块级闸，再判 view/mgr | 同 |
| `canRouteToNative()` 逐子块判"未初始化→Java""FileBytes 无窗口→抛 ISE" | 内核 `UNINITIALIZED`→Java 遍历；`NO_WINDOW`→同一段 ISE 原文案（`routeFailure`） | 同文案、同分支 |
| 路由通过后 `readNative`：`-12`→mapped 抛 / 否则回 `-1` 走遍历 | probe `SERVED`，`readNative` 仍按 `-12` 分叉（mapped 抛、否则 `-1`） | 同 |
| mapped 块镜像 push 失败 → `mappedFailure`；非 mapped → "image unavailable" ISE | `imageFailure()` 两分支同文案 | 同 |
| Java 子块遍历（未初始化 / 无原生运行时） | `walkByte` / `walkInto`，`IOException→checkValid+dbError` 不变 | 同 |
| 投影：`perm` 三元 + 每 span 两个 `getKey(_,true)` + `setBlockAddr` + `setSpanKeys` | 块首/块尾两个 `getKey(_,true)`（create 仍归 Java）+ 重绑快照 + 一次 `setSpanProjection` | 同一组基址落库；key 值相同（同一 `encode_relative`）；`generation` 从两次 +1 变一次 +1（§DESIGN 7.2） |

**CI 上必须看的**（本沙箱无 JDK/Gradle/链接器，均未执行）：

1. `MemoryBlockNativeDifferentialTest`（含 `expectedFileBytesHits == servedFileBytesHits` 的对拍）：
   两道块级闸保留就是为了它不漂。
2. `MemBlockDBTest#testInitializedBlockAcrossSubBlocks`（B1 红修）、`MappedBlockExplicitFailureTest`、
   `MemSliceOracle`（oracle 模式）。
3. `AddressMapDBTest` / `NativeAddressMap*`：`encode_relative(OP_CREATE)` 语义未动，但 K05 现在依赖它。
4. 门禁 `check-thin-shell.ps1` 873，`check-header-exports.ps1` 317=317。

## 4. 未验证（如实标注）

- Java 未编译、未跑单测（只有隔离 `javac` 语法检查：307 条错误全部是 "cannot find symbol /
  package does not exist"，语法/类型形状错误 0 条，见 `javac-syntax.txt`）。
- `.so` 未构建：`cargo test` 用的是 musl 自包含链接（`rust-lld`），与发行 `.so` 的 glibc 链接不同。
- Java 侧对 `gn_mem_route_probe` / `gn_mem_set_span_projection` 的 MethodHandle 描述符未做运行期校验，
  只能靠 CI 的首个调用（`UnsatisfiedLinkError`/`WrongMethodTypeException` 会立刻暴露）。
