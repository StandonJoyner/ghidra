# C11 `gn_mem_struct_add_block` request/result struct 实施证据

日期：2026-12-18
状态：**代码/单测已改；本地可跑的 Rust 编译检查通过；测试与 Java 构建未跑（沙箱缺链接器/JDK）**
规格：`/trae/shared/agv2_71d9804228987618ad97e6bef34805d1fdb15ef9/c11-struct/spec.md`
规格 sha256：`3e12f7ed4bc2b0bf9a83fc0b001ddfa3c808af29a2b27c0675f3c1741edb323a`
基线：master `24efd3acefbf1b1f07820e830686eba9999d178f`

## 1. 改动文件

| 文件 | 改动 |
|---|---|
| `native/ghidra-native/src/db/mem_struct.rs` | 新增 `GnMemAddBlockReq`/`GnMemAddBlockRes` 与 `const`/`offset_of!` 断言；新 3 参导出只做解包/校验/结果回填，业务逻辑留在 `add_block_impl`；删除旧 12 参与 `#[allow(clippy::too_many_arguments)]` |
| `native/ghidra-native/include/ghidra_native_db.h` | 新增两个 size-versioned 结构体；`_Static_assert`/`static_assert` 校验大小与关键偏移；替换导出声明与语义注释（容量、错误码、版本策略） |
| `Ghidra/Framework/DB/src/main/java/db/NativeMemoryView.java` | `MemoryLayout.structLayout` + `VarHandle`（无裸偏移）；静态初始化偏移/大小断言；FFM 描述符改 `(JAVA_INT, JAVA_LONG, ADDRESS, ADDRESS)`；`addBlockNative` 组包 req/res；`AddBlock` 形态不变 |
| `native/ghidra-native/tests/c11_add_block_no_jvm.rs` | helper 改新签名；按规格测试矩阵补齐容量、size、空指针、坏句柄、表不匹配、未来 size、回滚结果回填 |
| `docs/programdb/evidence/rust-core/m5/CONTRACT.md` | 新增「2026-12-18 C11 request/result struct」接口段；旧「改造暂缓」标注被取代 |
| `docs/programdb/evidence/c11-struct/report.md` | 本文件 |

未改：`GN_ABI_VERSION`（仍 `0x0001_0006`）、`docs/programdb/decision-log*`（DA212 由协调者合并后补）、A13 相关代码、`putBlockRow`/`putSubRow` 裸偏移。

## 2. 布局（三方同值）

request `gn_mem_add_block_req`：88 字节 / align 8

| offset | 字段 |
|---:|---|
| 0 | `uint32_t size` |
| 4 | `int32_t sub_count` |
| 8 | `uint64_t blocks_table` |
| 16 | `uint64_t subs_table` |
| 24 | `uint64_t addr_map_table` |
| 32 | `gn_handle addr_map` |
| 40 | `const gn_mem_block_row_v3 *row` |
| 48 | `const gn_mem_sub_row_v3 *subs` |
| 56 | `int64_t block_key` |
| 64 | `const int64_t *sub_keys` |
| 72 | `int64_t *sub_keys_out` |
| 80 | `uint32_t sub_keys_capacity` |
| 84 | `uint32_t reserved` |

result `gn_mem_add_block_res`：16 字节 / align 8

| offset | 字段 |
|---:|---|
| 0 | `uint32_t size` |
| 4 | `int32_t block_id` |
| 8 | `uint32_t sub_count` |
| 12 | `uint32_t reserved` |

断言位置：

- Rust：`mem_struct.rs` 的 `const _: () = { assert!(size_of...); assert!(offset_of!...); }`。
- C：`ghidra_native_db.h` 结构体后 `_Static_assert`（C++ 路径 `static_assert`）。
- Java：`NativeMemoryView` 的 `static {}` → `checkAddBlockRequestLayout()` / `checkAddBlockResultLayout()`，不匹配抛 `ExceptionInInitializerError`。

## 3. 语义与错误码

- `req.size < 88` / `res.size < 16` → `-4`；`res.size < 16` 时结果字段完全不写。
- `req.size > 88` / `res.size > 16`：只读/只写已知前缀，尾部忽略/不动。
- `req.reserved != 0` → `-4`。
- `sub_count > sub_keys_capacity` → `-9`，在编码、`scan_table`、写行、投影、事件之前；`res.block_id=-1`、`res.sub_count=所需数量`。
- `sub_count > 0` 且 `subs == NULL` 或 `sub_keys_out == NULL` → `-4`；`sub_keys == NULL` 合法（全部由内核分配）。
- `block_key < 0` / 显式块键占用 / 子键重复或占用 → `-4`。
- `row.length <= 0`、覆盖缺口、非法 sub kind → `-14`；非法 sub kind 发生在块行写入后，仍走现有 undo 回滚。
- 缺 Address Map base → `-4`（不发明 base）。
- 坏 `bm` → 沿用共享 `with_bm` 结果（`bm=0`/disposed tombstone 为 `-100`；`gn_bmgr_close` 未 dispose 时共享契约给 `-3`，本导出不 remap，见 §6 冲突记录）。
- 回滚删除失败 → `-101`（保持现状）。
- 结果：除 `req==NULL`/`res==NULL`/`res.size<16` 外，进入可写点后一律先写 `block_id=-1, sub_count=0`；成功写最终 `block_id` 与实际写入数。

## 4. 测试矩阵落地（`tests/c11_add_block_no_jvm.rs`）

| 规格项 | 测试 |
|---|---|
| 成功（分配键）、parent 重写、字节一致 | `c11_add_block_writes_byte_identical_rows_and_rewrites_parent` |
| 显式键 / 混合键 | `c11_add_block_uses_kernel_and_explicit_keys_on_every_path` |
| 容量恰好 | `c11_add_block_accepts_an_exact_output_capacity` |
| 容量差 1（`-9`、所需数量、零副作用） | `c11_add_block_rejects_a_short_output_capacity_before_writing` |
| `req.size=87` / `res.size=15` | `c11_add_block_rejects_undersized_structures_without_writing` |
| 空指针（req/res/row/subs/sub_keys_out；`sub_keys=NULL` 合法） | `c11_add_block_rejects_bad_arguments_without_side_effects` |
| 坏句柄（`bm=0` / disposed） | `c11_add_block_rejects_a_bad_handle_without_writing` |
| 表句柄不匹配（Address Map 换行表） | `c11_add_block_rejects_mismatched_table_handles_before_writing` |
| 非法 sub kind 回滚 + 结果失败闭合 | `c11_add_block_rolls_back_a_partial_write` |
| 未来 size（req 96 / res 24，尾部忽略/不动） | `c11_add_block_ignores_fields_beyond_the_known_sizes` |
| 事件 / 投影 / Address Map / 缺 base / 占用或重复键 | 原 C11 用例保持 |

## 5. 实际执行的命令与结果

均在 `native/ghidra-native` 下执行：

| 命令 | 结果 |
|---|---|
| `cargo fmt --all --check` | exit 0，无输出 |
| `cargo check --all-targets --offline` | exit 0，`Finished dev profile`（仅仓库既有 warning） |
| `cargo test --offline --test c11_add_block_no_jvm` | **失败于链接**：`error: linker \`cc\` not found`（沙箱无链接器，测试未运行） |
| `which cc gcc ld` | 均无输出（不存在） |
| `which java javac` | 均无输出（无 JDK；§8 修复时临时下载 JDK 25 仅做独立 VarHandle 探针） |
| `which pwsh gradle` | 均无输出（无 pwsh/Gradle） |

**未跑/未验证**：

- `cargo test --offline --lib`、`cargo test --offline --test c11_add_block_no_jvm`（缺链接器）。
- Java 编译与 `:DB:test` / `:SoftwareModeling:test`（缺 JDK/Gradle）。
- `check-header-exports`、`proxygen --check`、`thin-shell` Ratchet（缺 pwsh/JDK）。
- 预期：导出符号名不变，declarations/exports 计数应与基线一致（同名声明的参数变化不增加导出数）；以 CI 实际读数为准。

## 6. 规格与 master 的冲突记录

`spec.md` §6 第 7 项写「`bm=0`/关闭句柄 → `-100`」。master 的共享 `with_bm` 契约区分三态：

- `bm=0` / 已 `gn_bmgr_dispose` 的 tombstone → `GN_E_BAD_HANDLE (-100)`；
- `gn_bmgr_close` 已关闭但尚未 dispose → `GN_E_CLOSED (-3)`。

本单未改共享 `with_bm`，也未把 `-3` remap 成 `-100`（那会改变既有 ABI 语义、超出 C11 范围）。测试用 `bm=0` 与 `gn_bmgr_dispose` 后的句柄覆盖 `-100`；`gn_bmgr_close` 路径保持 `-3` 并在测试注释与本文件记录。若要求 `gn_bmgr_close` 也报 `-100`，需要协调者另立规格/裁定。

另：§6 第 8 项「blocks_table/subs_table/addr_map_table 互换」中，互换两张行表在现有 `put_body` 语义下可能把行写进各自正确的表而成功；因此测试只覆盖可在写前观察且 golden 稳定的 `addr_map_table` 换错（空表无 base → `-4`，零写入），与改造前一致。

## 7. 边界确认

- `GN_ABI_VERSION` 未改。
- `docs/programdb/decision-log*` 未改（DA212 待协调者合并后补）。
- A13 / `NativeA13Write` / W3b 未触碰。
- `putBlockRow`/`putSubRow` 的既有裸偏移未重写。
- 未 push、未建远程分支、未改全局 git 配置。

## 8. PR #5 `mem-regression` 回归修复（2026-12-18）

现象：CI `mem-regression` 151 例中 17 例失败，全部 `java.lang.invoke.WrongMethodTypeException`；基线 `24efd3ac` 为 151/0/0/0。

根因（文件 + 行号）：

- `Ghidra/Framework/DB/src/main/java/db/NativeMemoryView.java` 的 `addBlockNative` 中，req/res 的 15 个 `VarHandle.set/get` 调用只传了 `(segment, value)`。
- JDK 24+ 起，`MemoryLayout` 派生的 VarHandle 访问模式类型带一个前导 `long` 偏移坐标：`(MemorySegment, long, carrier)`（`get` 为 `(MemorySegment, long)carrier`）。实测 JDK 25.0.5.1+2：
  `ADD_BLOCK_REQ_SIZE.accessModeType(SET) = (MemorySegment,long,int)void`。
- 因此 `vh.set(req, value)` 与 `(MemorySegment,int)void` 不匹配，运行时抛 `WrongMethodTypeException`。该异常不是 `IllegalStateException`，不会被 `addBlockNative` 的兜底 catch 吞掉，直接冒泡到测试的建块步骤。仓库内既有正确用法可对照：`ghidra/pty/unix/UnixErr.java:51` 与 `ghidra/pty/windows/Win32Err.java:69` 都是 `ERRNO.get(cs, 0)`，带前导 `0` 偏移坐标。
- 影响面：所有走 `MemoryMapDBAdapterV3Base.createBlockRowsThroughKernel` → `addBlockNative` 的建块路径（`createInitializedBlock`/`createUninitializedBlock`/mapped 建块等）。17 个失败用例正是这些在 `open()`/测试体内建块的用例；不建块的 134 例不受影响。

修复：所有 req/res VarHandle 访问改为 `set(segment, 0L, value)` / `get(segment, 0L)`（结构体基址 0），并在调用处加注释说明该坐标。未改布局、签名、Rust 侧或 ABI。

验证（可复现的最小探针，JDK 25.0.5.1+2，目录 `/tmp/vh`）：

- 复刻 88/16 布局 + 全部 15 个 VarHandle，旧调用形式复现
  `WrongMethodTypeException: cannot convert MethodHandle(VarHandle,MemorySegment,long,int)void to (VarHandle,MemorySegment,int)void`。
- 加 `0L` 后：13 个 req set、res size set、2 个 res get 全部通过；`block_id@4`、`sub_count@8` 与 VarHandle 读值一致。
- 该探针只验证 FFM 布局/VarHandle 语义；完整 Gradle 测试套件仍未在本地运行（见 §5）。
