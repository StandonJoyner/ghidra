# C2 B1 等价性实测：K06 搜索 / K07 多字节

被测对象：`gn_mem_search_open/step/close`、`gn_mem_get_multibyte`（append-only，头文件 315=315）。
对拍方式：**同一进程、同一内存镜像、同一地址**，一侧跑内核导出，另一侧跑从 Java 逐行转写的规范实现（oracle）。
测例文件：`native/ghidra-native/tests/mem_search_multibyte_no_jvm.rs`（19 例）+ 引擎单测
`native/ghidra-native/src/db/mem_search.rs`（9 例）。日志：`cargo-test-after.txt`。

## 1. oracle 的来源（不是"再写一遍正常逻辑"）

| oracle 函数 | 逐行对应 |
|---|---|
| `java_match` | `MemoryMapDBBase.match`（基线 `:1914-1984`）：短读返回 0、`catch (Exception) { return 0; }`、跳过距离 `-j`、掩码下标用 `off` 而不是 `j+off` |
| `java_find_bytes` | `findBytesBody` 两个重载（`:1781-1891`）：`getAddresses(addr, forward)` 的推进、`endAddr` 截断、`jumpAddr` 跳到集合内第一个 ≥ 目标地址的位置 |
| `java_multibyte` | `getShortsBody/getIntsBody/getLongsBody`：`getBytesBody` 取窗口 → `n / width` 向下取整 → 按端序装配 |

`Image` 是稀疏镜像（缺席地址 = 洞），所以 oracle 的短读、洞、未初始化都与产品语义同形。

## 2. K06 逐例（镜像：A@0x1000 16B、B@0x1010 16B 紧邻、U@0x2000 未初始化、M@0x1030 前 8 字节已初始化+后 8 未初始化、0x1020 是洞）

| 用例 | 断言的两侧结果 |
|---|---|
| `forward_search_finds_the_same_address_as_the_oracle` | 7 个模式（含跨 A/B 块边界的 `FF DE`、命中首字节、命中末字节、不存在）逐个比对命中地址 |
| `backward_search_finds_the_same_address_as_the_oracle` | 5 个模式反向，命中地址一致（反向从不跳过） |
| `masked_search_matches_only_the_masked_bits` | 高半字节掩码命中 0x100A；再给一个"掩掉差异位"的松掩码，两侧同址 |
| `the_skip_rule_walks_the_same_addresses_as_the_oracle` | `budget=1` 时**步数 == oracle 的 match 调用次数**（跳过距离逐次相同）；未命中时多一步 `EXHAUSTED` 探针 |
| `a_budgeted_search_returns_the_same_answer_as_one_big_step` | 大预算 vs `budget=1` 命中地址相同；只有最后一步不是 `BUDGET` |
| `a_window_that_runs_past_the_range_is_not_a_match` | ① 范围被 `end` 截断在 0x101C，窗口仍读得到 → 命中（Java 的 `match` 不看集合范围）；② 候选 0x101F 的窗口跨进洞 → 不命中 |
| `an_uninitialized_block_in_the_range_is_a_non_match` | 范围内整块未初始化 → 走完即 `EXHAUSTED`，不报错 |
| `a_hole_between_ranges_is_jumped_whole` | 两个范围 + 中间洞：命中 0x1010；缺席范围内两侧都为 None |
| `a_range_in_another_space_is_searched_in_that_space` | 两个地址空间（space 7 / space 8，偏移重叠）：只在 space 8 的模式命中 (8,0x12)；两侧都有的 `DE AD` 前向命中 (7,0x1010)、反向命中 (8,0x10) |
| `an_empty_pattern_matches_at_the_first_candidate` | 空模式前向 → 0x1000，反向 → 0x101F |
| `an_empty_candidate_set_is_exhausted_immediately` | 空候选集一步 `EXHAUSTED` |

拒绝/句柄面（`search_refusals_are_explicit`、`a_cursor_belongs_to_one_handle_and_one_thread`）：
NULL `out_cursor`、未知 flag 位、NULL pattern 且 `len>0`、`reserved!=0`、`lo>hi`、坏句柄 → 分别为 `-2/-2/-2/-2/-2/-1`；
`budget=0` → `-2`；未知游标 → `-2`；重复 `close` → `0`；关闭后 `step` → `-2`；跨 `bm`/跨线程 → `-2`。

## 3. K07 逐例

| 用例 | 断言 |
|---|---|
| `multibyte_matches_the_java_assembly_in_both_endiannesses` | `width∈{2,4,8}` × 端序 × `count∈{1,2,4}` 共 18 组：`status`、元素数、**每个元素的数值**与 Java 装配逐个相等 |
| `multibyte_agrees_with_the_java_short_read_rounding` | 5 组跨块/边界起点（0x100A 起、0x101F 起）：`status`、向下取整后的元素数、数值一致；0x101F 读 2 字节 → 0 条（Java 的 `n < width` 分支） |
| `multibyte_reports_the_cross_read_status` | 洞 → status 1 / 0 条；未初始化块首 → status 1（C7 既有跨块读行为，本导出原样复用）；混合块 → status 4 且已服务前缀解码成 4 个 short，与 oracle 数值一致 |
| `a_long_across_adjacent_initialized_sub_blocks_is_served` | 照 `MemBlockDBTest#testInitializedBlockAcrossSubBlocks` 的形状：100 字节 initialized 块切成 16 字节子块，`getLong` 等价窗（offset 15、8 字节）跨子块 0→1，`get_bytes_at` 与 `get_multibyte` 都必须服务（count 8 / 1 元素，值为 0x0101…） |
| `every_width_crosses_an_initialized_sub_block_boundary` | 同一跨界窗在 width 2/4/8（4 shorts / 2 ints / 1 long）以及块内后一个边界（offset 31）各一条，全部 0 状态、条数与值正确 |
| `multibyte_refusals_are_explicit` | 坏句柄 `-1`；`width=3`、`big_endian=2`、`out_cap` 不足、NULL `res`、NULL `out`、未对齐 `out` → `-2`；`count=0` → `0` 且不写内存 |

## 4. 结论与边界

- 两侧在**命中地址、扫描步数、跳过计数、元素值、短读条数、错误码**上逐例一致。
- **红转绿（B1 补丁）**：`MemBlockDBTest#testInitializedBlockAcrossSubBlocks` 首读就 `getLong(15)`，该块此前从未被读过，
  K07 绑定漏了 `getBytesBody` 的"每次读先把窗口内块镜像推给内核"，于是内核手上没有该块镜像 → 内部错。
  修在外壳（`ensureMultibyteImages`），内核未改一行；上面两条 Rust 用例锁死"跨相邻 initialized 子块"这个形状本身。
- **评审中修掉的一个真实缺陷**：多 space 候选集里，跳过落出当前 space 末尾时，原实现把携带的偏移与下一个 space 的范围偏移比较，
  会把整个后续 space 漏掉；现按 `AddressSet` 的"先 space 后 offset"顺序，直接落到下一个 space 的近端。
  单测 `a_jump_past_a_space_boundary_lands_on_the_next_space` 与集成例 `a_range_in_another_space_is_searched_in_that_space` 锁死。
- 已知边界（均在代码注释与 REPORT 里写明）：偏移按 `u64` 位型比较（有符号地址空间不在本导出范围，`findBytes` 是 Memory API）；`masks.length != bytes.length` 的非法入参由原来的"被 `match` 吞掉的 AIOOBE → 永远不命中"改为显式 `IllegalStateException`（这是**有意的收紧**，见 REPORT §5）。
- 未验证部分：Java 侧没有 JDK 25/Gradle，未编译、未跑 `MemoryManagerTest`；`cargo test` 的 1016 例是 Rust 侧证据，不能替代 Java 单测。
