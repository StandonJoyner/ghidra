# 修复：新建 memory block 时 `Sub Memory Blocks` 新行拿 key=0 覆盖 Header 子行

- 基线：`9cfe953540870f0003ec0cd16b2fe6990fa0ff4e`（干净 master，`git apply --check` 已在此提交上验证）
- 分支：`trae/agent-4c158c4661e0f6a9`（非 detached；工作区另有一个由工具自动产生的 `645eafbf feat: update workspace`，只包含上一轮的 `subs-key/REPORT.md` 等交付文件，产品文件与该提交无关）
- 内容：按已批准方案两半都做，未扩范围。
- 约束：`GN_ABI_VERSION` 仍 `0x0001_0006`；`.gbf` 格式不变；开关默认不变；未碰 `reloc/**`；未动 `MasterTable.flush()`；未用 try/catch 吞冲突。

---

## 0. 交付物

| 文件 | 字节数 | sha256 |
|---|---|---|
| `subs-key-stale-mark.patch` | 27308 | `426a9d0fcf8490ef86a31ff0d735ed2d949b669fa57f801cae19ae5090f45952` |
| `REPORT.md` | 本文件 | 见 `SHA256SUMS.txt` |
| `cargo-test-subs-key.log` | 5644 | `438f0dce1373b1b7c3a85a47f478ad3fe5ac450f054f96a77f7b297a283bf48e` |
| `cargo-test-full.log` | 128154 | `8229c7bdd61270d6f67e4d371dddfd40fc128b6ad70a47a153c3e06e9bee9302` |
| `pre-fix-probe.log` | 10593 | `381fc3f74326bf9eed394927ab8e9bc781db8874e8ac9dd84a68d46f4f63b263` |

`SHA256SUMS.txt` 覆盖本目录全部文件（`sha256sum` 格式）。

---

## 1. 改动清单（Rust / Java 分开）

```
 Ghidra/Framework/DB/src/main/java/db/NativeMemoryView.java      |   18 +
 Ghidra/Framework/DB/src/main/java/db/Table.java                 |   21 +
 .../database/mem/MemoryMapDBAdapterV3Base.java                  |    9 +
 native/ghidra-native/src/db/mem_struct.rs                       |   64 + 14 -
 native/ghidra-native/tests/subs_key_stale_mark_no_jvm.rs        |  581 +
 5 files changed, 693 insertions(+), 14 deletions(-)
```

### Rust（2 个文件）

| 文件 | 行数 | 位置（改后） | 内容 |
|---|---|---|---|
| `native/ghidra-native/src/db/mem_struct.rs` | +64 / -14 | `:67-70` | `use super::ffi_table` 名单补 `gn_table_has`、`gn_table_last_key_in_range`（均为既有导出，无新 ABI） |
| 同上 |  | `:598-650`（新插入 `fn alloc_put_key`，`:610` 起） | 分配“确定空闲”的键：`gn_table_alloc_key` 给出的键用 `gn_table_has` 判占用；空闲直接用，占用则 `gn_table_last_key_in_range(MIN, MAX)` 取树内真实最大键 + 1（溢出/查询失败原样返回 `GN_E_INTERNAL`，不吞） |
| 同上 |  | `:2804-2812` | 块键分配改调 `alloc_put_key(blocks_table)`（显式 `block_key` 分支与既有占用检查不变） |
| 同上 |  | `:2849-2859` | 子键分配改调 `alloc_put_key(subs_table)`（显式 `requested[index]` 分支不变） |
| `native/ghidra-native/tests/subs_key_stale_mark_no_jvm.rs` | +581（新文件） | 全文 | 三例单测，见 §2 |

`alloc_put_key` 只在 **持久化 mark 落后于树** 时多一次树查询；健康库上行为与改前逐字节一致（一次 `alloc_key` + 一次 `has`）。键冲突被确定性消解（树内最大键 + 1 按定义空闲），随后那次 put 的 `note_key_used` 会把 mark 连同 master 记录第 7 列一起抬正。

### Java（3 个文件，静态核对，编译交 CI）

| 文件 | 行数 | 位置（改后） | 内容 |
|---|---|---|---|
| `Ghidra/Framework/DB/src/main/java/db/Table.java` | +21 | `:355-374`（`updateMaxKeyFromNative` 在 `:369`） | 包私有：`if (key > maximumKey) { maximumKey = key; tableRecord.setMaxKey(maximumKey); }`，与既有 `updateRootBufferIdFromNative`（`:348-353`）同形 |
| `Ghidra/Framework/DB/src/main/java/db/NativeMemoryView.java` | +18 | `:3498-3515`（`adoptMaxKeyFromNative` 在 `:3509`） | `public static void adoptMaxKeyFromNative(Table table, long key)`，桥到 `Table` 的包私有方法；`table == null || key < 0` 直接返回（与 `adoptRootFromNative` 同约定） |
| `Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/MemoryMapDBAdapterV3Base.java` | +9 | `:262-270` | `createBlockRowsThroughKernel` 里 `!added.ok()` 早退之后、`memBlockTable.getRecord` 之前：`adoptMaxKeyFromNative(memBlockTable, added.blockId())` + 对每个 `added.subKeys()` 调 `adoptMaxKeyFromNative(subBlockTable, key)` |

`MasterTable.flush()` 未改。它整条重写 dirty 记录是上游语义；缺的是“把内核分配的键告诉 `TableRecord`”这一环，现在补上了。

---

## 2. 测试（新增三例）

`native/ghidra-native/tests/subs_key_stale_mark_no_jvm.rs`，形状照证据：`Header` 块 key=0 + 基础块 1..7，子行 key=0（Header）+ 1..14（1,3,5,7,9,11,13 各两条），块表 mark=14。

| 用例 | 预置 | 断言 |
|---|---|---|
| `stale_sub_mark_does_not_overwrite_row_zero` | 子表 mark = `INT64_MIN`（模拟 Java `MasterTable.flush` 把旧值写回） | `rc == GN_OK`；`block_id == 15`；`sub_key == 15`（新分配，不是 0）；块表 9 行、子表 **16** 行；key=0 行 **逐字节不变**（Parent ID 仍为 0）；新子行 parent=15；`orphanBlocks == 0`；树内最大子键 = 15 |
| `intact_sub_mark_still_allocates_the_next_key` | 子表 mark = 14（内核自己持久化的值） | `15/15`、16 行、row 0 不变、无孤儿（锁住“健康库行为不回归”） |
| `stale_block_mark_does_not_overwrite_a_block_row` | 块表 mark = `INT64_MIN` | 新块键 = **8**（树内最大块键 7 + 1）；key=0 块行逐字节不变；子键 15；9/16 行；无孤儿；树内最大块键 = 8 |

---

## 3. `cargo test` 原文

### 3.1 新用例（本机实跑，`CARGO_TERM_COLOR=never`）

命令：

```
CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
  cargo test --offline --target x86_64-unknown-linux-musl --test subs_key_stale_mark_no_jvm
```

输出（完整见 `cargo-test-subs-key.log`）：

```
running 3 tests
test stale_block_mark_does_not_overwrite_a_block_row ... ok
test intact_sub_mark_still_allocates_the_next_key ... ok
test stale_sub_mark_does_not_overwrite_row_zero ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
```

### 3.2 全量（同一命令去掉 `--test`，完整见 `cargo-test-full.log`）

40 个测试目标全部 `ok`，无 `FAILED`、无 `failures:`：

```
     Running unittests src/lib.rs
test result: ok. 678 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.68s
     Running tests/abi_declarations.rs
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
     Running tests/c11_add_block_no_jvm.rs
test result: ok. 18 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
     Running tests/mem_struct_no_jvm.rs
test result: ok. 27 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
     Running tests/mem_rows_no_jvm.rs
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
     Running tests/table_persistent_engine.rs
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s
     Running tests/subs_key_stale_mark_no_jvm.rs
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
...
（其余 33 个目标均为 test result: ok，逐条见 cargo-test-full.log）
```

### 3.3 修复前对照（负向证据）

`pre-fix-probe.log`（改前同形状探针，旧代码）：`block_id=15 sub_key=0 ... orphan_blocks=[0] tree_max_sub_key=14`；修复后同形状为 `sub_key=15 / 16 行 / 无孤儿`。

---

## 4. `git apply --check` 原文（干净 `9cfe9535` 的临时 worktree）

```
$ git worktree add --detach /tmp/subs-key-verify 9cfe953540870f0003ec0cd16b2fe6990fa0ff4e
HEAD 现在位于 9cfe9535 Merge pull request #69 from StandonJoyner/docs/ls6-m2-writepair-tools
$ git rev-parse HEAD
9cfe953540870f0003ec0cd16b2fe6990fa0ff4e
$ git apply --check -v /trae/shared/.../subs-key-fix/subs-key-stale-mark.patch
正在检查补丁 Ghidra/Framework/DB/src/main/java/db/NativeMemoryView.java...
正在检查补丁 Ghidra/Framework/DB/src/main/java/db/Table.java...
正在检查补丁 Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/MemoryMapDBAdapterV3Base.java...
正在检查补丁 native/ghidra-native/src/db/mem_struct.rs...
正在检查补丁 native/ghidra-native/tests/subs_key_stale_mark_no_jvm.rs...
$ echo $?
0
```

同 worktree 里 `git apply` 后直接跑新用例，证明补丁自包含：

```
apply ok
running 3 tests
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
```

验证完的临时 worktree 已删除（`git worktree remove --force`），主仓库仍为 `trae/agent-4c158c4661e0f6a9`，未留 detached HEAD。

---

## 5. Java 静态核对（本环境无 JDK，未编译）

| 项 | 结果 |
|---|---|
| `Table.updateMaxKeyFromNative` 可见性 | **包私有**，与调用方 `NativeMemoryView` 同为 `db` 包 → 合法 |
| `Table` 字段 | `private long maximumKey;`（`Table.java:46`）、`private TableRecord tableRecord;`（`:125` 之前声明）→ 方法内访问合法 |
| `TableRecord.setMaxKey(long)` | `db` 包私有（`TableRecord.java:244-246`）→ 由同包 `Table` 调用合法 |
| `NativeMemoryView` 包/类型 | `db.NativeMemoryView`；`public final class` → `public static` 桥方法可跨包调用合法 |
| 调用方 import | `MemoryMapDBAdapterV3Base.java:24 import db.*;` → `NativeMemoryView`、`Table` 均可见；该类原本就用 `NativeMemoryView.AddBlock` / `NativeMemoryView.nativeTableHandle` |
| `AddBlock` 形状 | `public record AddBlock(int status, int blockId, long[] subKeys, int blocksRoot, int subsRoot)`（`NativeMemoryView.java:3781`）→ `blockId()` 为 `int`，实参拓宽为 `long` 合法；`subKeys()` 为 `long[]`，`for (long key : ...)` 合法 |
| 插入位置 | `:257-261` `if (!added.ok()) { ... return null; }` 早退之后、`:262` 取 `blockRecord` 之前 → 只在成功后采纳；失败路径不受影响 |
| 异常/签名 | 新增方法均不抛受检异常；未改任何既有方法签名、未增删 import、未改字段可见性 |
| 括号/缩进 | 三个文件均为整方法插入或语句块插入，Tab 缩进与原文件一致；花括号成对（`Table.java:369-374`、`NativeMemoryView.java:3509-3514`、`V3Base:262-270`） |
| 与 `MasterTable.flush()` 的关系 | 未改 flush；采纳后该 `TableRecord` 第 7 列与行一致，flush 写回的就是正确值 |

编译/测试仍以 CI 为准（本沙箱无 JDK/Gradle）。

---

## 6. 边界核对

| 约束 | 证据 |
|---|---|
| ABI `0x0001_0006` 不变 | `git diff HEAD -- native/ghidra-native/src/lib.rs native/ghidra-native/include` 为空；`src/lib.rs:70` 未改 |
| 不加新导出 | 只调用既有 `gn_table_has`（`ffi_table.rs:815`）、`gn_table_last_key_in_range`（`:1538`）、`gn_table_alloc_key`（`:1891`） |
| `.gbf` 格式不变 | 只改“键怎么选”，行编码、块格式、快照格式未动 |
| 开关默认不变 | 未改任何开关/默认值 |
| 不碰 `reloc/**` | `git status` 无 `reloc` 路径 |
| 不吞键冲突 | 冲突由树内最大键 + 1 确定性消解；查询失败/键空间耗尽返回 `GN_E_INTERNAL`；无 `catch_unwind`、无重试循环 |
| 不动 `MasterTable.flush()` | 该文件不在补丁里 |
| 最小改动 | Rust 1 个产品文件（2 个分配点 + 1 个私有辅助）+ 1 个新测试；Java 3 处纯新增 |

---

## 7. 已知边界（不在本次范围）

1. 已经损坏的库（如 `db.2.gbf`）里被覆盖掉的 Header 子行不会自愈：修复后下一次 add 会安全地分配新键并把第 7 列抬正，但块 0 仍是孤儿，重开仍会在 `MemoryBlockDBBase.refresh:236` 崩。要不要另开“孤儿块行修复”口子需另行立项。
2. `createBlockRowsThroughKernel` 仍未调用 `adjustRecordCountFromNative`，master 记录的行数同样存在会被 flush 成旧值的相邻缺口；本次未动。
3. 结构写（`gn_mem_struct_commit`）与 FileBytes 创建的键池由壳侧用 `Table.getKey()` 分配，是否也存在“mark 落后”的暴露面，建议另立证据项；本次未扩。

---

## 8. 复现

```
# 内核侧（本沙箱可跑）
cd native/ghidra-native
CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
  cargo test --offline --target x86_64-unknown-linux-musl --test subs_key_stale_mark_no_jvm

# 补丁
cd <干净 9cfe9535 checkout>
git apply --check subs-key-stale-mark.patch
git apply subs-key-stale-mark.patch
```
