# C2-B3 等价性实测

两侧对拍口径：**内核（Rust 导出）** 对 **Java 语义的逐行转写 oracle**，逐条断言，
不靠"编译通过"。用例文件 `native/ghidra-native/tests/mem_write_probe_multibyte_no_jvm.rs`
（14 个用例，全绿；`cargo test` 全套 37 个测试目标 / 1050 用例 / 0 失败）。

## 1. K07：`gn_mem_put_multibyte` 对 `DataConverter`

oracle 是 `BigEndianDataConverter`/`LittleEndianDataConverter.getBytes(value, buf)` 的转写
（`oracle_bytes`：按 `width` 取符号扩展值的字节，大端从高位移出）。读回走
`gn_mem_get_into`（壳 `getBytes` 的同一条读路径），因此"写进去的字节"与"读出来的字节"
是两条独立实现。

| 用例 | 覆盖 | 结果 |
|---|---|---|
| `m0_both_exports_link_and_the_widths_are_the_ones_java_writes` | 两个符号可链接；状态词表 0/1/2/4 与探针 0/1/2/3 | PASS |
| `m1_every_width_and_byte_order_stores_the_converter_bytes` | `width∈{2,4,8} × big_endian∈{0,1}` = 6 组，写后读回与 oracle 逐字节相同 | PASS |
| `m2_negative_values_are_the_twos_complement_bytes_the_converter_produced` | `-1` 在三种宽度/两种端序下都是全 `0xff`；`0x11112233` 的 2 字节元素只落低两位（不溢出到 width 之外） | PASS |
| `m3_an_element_that_straddles_a_block_seam_is_written_on_both_sides` | 4 字节元素写在两块接缝（106）：`count=4`、`status=OK`，两侧各落 2 字节，其余字节不变 | PASS |
| `m4_a_window_with_no_block_is_no_bytes_and_writes_nothing` | 地址无块 → `status=NO_BYTES`、`count=0`、邻近块不变 | PASS |
| `m5_an_uninitialized_span_stops_the_element_at_its_first_byte` | 跨 hole 的元素在 hole 首字节停：`UNINITIALIZED` + `count=2`，hole 后段保持原值；元素整段落在 hole 内 → `count=0` | PASS |
| `m6_argument_gates_run_before_anything_is_stored` | `width∈{0,1,3,5,16}`、`big_endian∈{2,MAX}`、空 result → `-2` 且 result 保持哨兵；坏句柄优先于坏宽度 → `-1`；块字节不变 | PASS |

`width=1` 无对应用例：按契约它不是本导出的宽度（`setByte` 走 `gn_mem_put_bytes_at`），
测试断言的是"1 被拒绝"。

## 2. K02：`gn_mem_write_probe` 对旧壳的两问

oracle 是 `MemoryBlockDBBase.touchesUninitialized`（`start >= end` 提前退出 + 首字节
重叠即真）与 `isMappedBody()`（`subBlocks.get(0)` 的种类）的转写。

| 用例 | 覆盖 | 结果 |
|---|---|---|
| `p1_a_fully_writable_window_is_ok` | 纯 Buffer 多窗口 → `OK`；hole 两侧的 Buffer 段 → `OK`；`offset>=block_len` 与 `len=0` → `OK`（读/写同一钳位） | PASS |
| `p2_an_uninitialized_span_in_the_window_is_uninitialized` | 与 hole 有任何重叠（含 1..3、3..6 这种贴边）→ `UNINITIALIZED`；整窗覆盖 → `UNINITIALIZED` | PASS |
| `p3_a_mapped_block_head_is_mapped_even_for_a_window_that_misses_it` | 块首 mapped：`(0,8)`、`(6,2)`、`(8,4)` 全部 `MAPPED`（旧壳按块首判，与窗口无关） | PASS |
| `p4_an_unrouted_span_is_not_served` | Unrouted 段 → `NOT_SERVED`；同块 Buffer 段 → `OK` | PASS |
| `p5_uninitialized_wins_over_the_other_refusals` | 窗内同时有 hole 与其它拒绝面时仍是 `UNINITIALIZED`（旧壳先问 `touchesUninitialized`） | PASS |
| `p6_argument_gates` | `-1` 坏句柄；空 out、负 offset、负 len、未 attach 块 → `-2` | PASS |
| `p7_the_probe_is_read_only` | 对全部 5 块扫一遍判定后，所有块的全部字节未变（探针不写、不动镜像） | PASS |

## 3. Java 侧等价性（静态论证，CI 执行）

| 旧行为 | 新行为 | 等价性 |
|---|---|---|
| `setShortBody(addr,v,be)`：`DataConverter.getBytes` → `setBytesBody(addr,buf,0,2)` | `setElementBody(addr,v,2,be)` → `gn_mem_put_multibyte` | 元素字节由内核按 `element_bytes` 装配：`to_le_bytes()[..width]` 即转换器的低字节，`be==1` 时反转；随后走**同一** `cross_write_checked` 循环。§1 已逐字节对拍 |
| 三条 `if (isBigEndian)` 选择转换器 | `boolean` 直传内核 | 门禁 3 条消失；`defaultEndian == BIG_ENDIAN`（本文件既有惯用法）保留默认端序语义 |
| `setBytesBody` 内联的运行时闸 + 状态 `switch` | `beginNativeWrite` + `finishWrite` | 闸的三条判定与顺序未变；`switch` 的四个分支改成对 `verdict` 局部变量的 `if` 链，文案逐字保留（`Address ... does not exist in memory` / `Attempted to write to an uninitialized block` / `not served ...` / `failed with status N`），计数 `nativeCrossWrites` 的递增位置未变 |
| `-12` 分支：`touchesUninitialized` 走壳子块表 + `isMappedBody()` | `view.writeProbe(mgr,blockId,offset,len)` 的判定 | 优先级相同（未初始化 > mapped > 其余）；`mappedFailure("write", count)` 仍传 `-12`，异常文案逐字不变 |
| `case NativeMemoryView.GN_CROSS_WRITE_*` 四个标签 | 壳常量 `WRITE_OK/WRITE_NO_BYTES/WRITE_NOT_SERVED/WRITE_UNINITIALIZED` | 值取自头文件（0/1/2/4），wire 未变 |

**已知偏差（无）**：本批没有改变任何一次写的字节落点、拒绝条件或事件时机。
跨块写的部分写前缀语义、`FileBytes` 影子重建时机均为原样。

## 4. 未覆盖 / 交 CI

| 项 | 原因 |
|---|---|
| Java 编译与 Java 单测（`mem` 套件、slice oracle） | 本沙箱无 JDK（`java: command not found`） |
| `.so` 构建与 JVM 内 `invokeExact` 服装配 | 无 glibc 链接器；`cargo test` 走 musl 自包含链接 |
| `MemoryMapDB.setShort/Int/Long` 端到端字节回读 | 需 JVM + 原生库；由 CI 的 `mem-regression` 覆盖 |
