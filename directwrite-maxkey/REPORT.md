# G1 直写 seam 采纳内核 maxKey：S0 修复报告（D015 / D016 / D017 / D018，含 D020 读侧）

- 仓库：`ghidra`；基线 `master 2dca27087c9ec5c10509ed37a06e5459465e8609`（本工作树 `git rev-parse HEAD` 同值）
- 工作树/分支：`/workspace/ghidra-9omelgo5`，`trae/agent-0226cff75081332d`（正常分支，非 detached）
- 输入分诊：`/trae/shared/agv2_71d9804228987618ad97e6bef34805d1fdb15ef9/write-semantics-triage/REPORT.md`（29,621 B，sha256 `c88822c2eba99b8af627dba725bd15cc3ebd5ffbbe27b8b540f06fd03fb90039`）+ `triage.tsv`
- 性质：产品代码 + 测试改动；未建 PR、未跑 CI、未改 ABI、未改 `.gbf` 布局、未碰 `reloc/**`
- 结论：按分诊的 G1 形态落地 **1 套修法、4 处调用点、2 个转发方法**，复用已绑定的 `gn_table_key_state`，**未新增任何导出**。`MasterTable.flush()`、开关默认值、`.gbf` 布局均未改动。

---

## 1 修法形态（无新 ABI）

原则与 DA232 一致：`MasterTable.flush()` 不动，让 Java 镜像去追平内核**已经持久化**的列 7；不改变“谁后写谁赢”，只把“Java 总是采纳内核的值”变成直写 seam 的收尾动作。

| 类型 | 位置（补丁后） | 内容 |
|---|---|---|
| 转发 1 | [Table.java](file:///workspace/ghidra-9omelgo5/Ghidra/Framework/DB/src/main/java/db/Table.java#L376-L401) `:396` | 新增包内 `void syncMaxKeyFromNative() throws IOException`：`getNativeStorage()` 是 `NativeTableStorage` 时读 `keyState()[0]` 并 `updateMaxKeyFromNative`（后者已有 `if (key > maximumKey)`，天然幂等） |
| 转发 2 | [NativeMemoryView.java](file:///workspace/ghidra-9omelgo5/Ghidra/Framework/DB/src/main/java/db/NativeMemoryView.java#L3516-L3532) `:3528` | `public static void syncMaxKeyFromNative(Table)`，供 `mem` 包跨包调用（`Table` 的同名方法是包内可见） |
| 调用点 A | [NativeA13Write.java](file:///workspace/ghidra-9omelgo5/Ghidra/Framework/DB/src/main/java/db/NativeA13Write.java#L219-L225) `:223` | `putEntries`：`check` 成功后 `if (names.length > 0) table.updateMaxKeyFromNative(names.length - 1)` |
| 调用点 B | [NativeA13Write.java](file:///workspace/ghidra-9omelgo5/Ghidra/Framework/DB/src/main/java/db/NativeA13Write.java#L259-L267) `:266` | `appendEntry`：`check` 后采纳内核回报的 `out_key` |
| 调用点 C | [NativeA13Write.java](file:///workspace/ghidra-9omelgo5/Ghidra/Framework/DB/src/main/java/db/NativeA13Write.java#L349-L357) `:356` | `appendFileBytes`：`check` + `inserted==1` 后采纳内核回报的 `out_key` |
| 调用点 D | [MemoryMapDBBase.java](file:///workspace/ghidra-9omelgo5/Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/MemoryMapDBBase.java#L797-L809) `:805` | `runStructure`：在 `adoptRowRootsFromNative` 之后、`if (!commit.ok())` **之前**调 `adapter.adoptRowMaxKeysFromNative()` |
| D 的实现 | [MemoryMapDBAdapter.java](file:///workspace/ghidra-9omelgo5/Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/MemoryMapDBAdapter.java#L358-L367) `:364` + [MemoryMapDBAdapterV3Base.java](file:///workspace/ghidra-9omelgo5/Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/MemoryMapDBAdapterV3Base.java#L791-L810) `:806` | 默认 no-op；V3 覆盖为对两张 row 表各调一次 `NativeMemoryView.syncMaxKeyFromNative` |

关于“第 4 处调用点为什么多一个适配器方法”：`MemoryMapDBBase` 不持有 `Memory Blocks` / `Sub Memory Blocks` 两张 `Table`（它们由适配器持有，`runStructure` 取句柄也走 `adapter.nativeBlocksTableHandle()`），因此跨包调用必须像既有的 `adoptRowRootsFromNative`（`MemoryMapDBAdapter.java:354`、`V3Base.java:786`）一样，在适配器上加一个同型转发。它是 **Java 内部包私有方法，不是 ABI 导出**；内核导出集合与头文件均未改。

内核侧只调用既有 `gn_table_key_state`（`NativeTableStorage.java:1119-1131`，绑定在 `:2194`），A13 的 `out_key` / `out_root` 也早已存在（T2 追加的 minor 6）。实现过程中**没有发现必须新增导出的情况**。

---

## 2 逐处采纳时机与理由

| 调用点 | 采纳什么值 | 时机 | 理由 |
|---|---|---|---|
| `appendFileBytes`（D016） | 内核 `out_key` | `check` 成功 + `inserted==1` 之后 | 单行 put；`gn_fb_append_row` 先在 `max+1` 上做存在性检查（`engine.rs:3597-3600`），-12 时一行也没写，没有可采纳的新键；成功时 `note_key_used` 已把列 7 抬到 `out_key`（`engine.rs:3707-3717`），采纳回报值即精确值 |
| `appendEntry`（D017） | 内核 `out_key` | `check` 之后 | 同上；-15/-12/-4 都不落行 |
| `putEntries`（D017） | `names.length - 1` | `check` 之后，且 `n>0` | 内核按 `0..n-1` 稠密写、每个 put 都抬 mark，最后一次 put 持久化 `n-1`（`addr_map_write.rs:251-290`）。`-13`（表非空）在任何写之前返回，`-4/-14` 在首写之前校验，都不采纳。**失败路径故意不采纳调用方算出的 `n-1`**：批写后回滚的情形里内核 mark 不会降，但被回滚的键没有行，镜像“落后”不会撞行；反过来若在失败路径采纳 `n-1`，镜像会跑到内核持久值前面，反而制造假间隙。回滚失败会以 `-101` 冒泡为 `IOException`（显式失败，不吞） |
| `runStructure`（D018） | 两表各自的 `key_state().max` | 根采纳之后、`commit.ok()` **之前** | 选“涉及根变更处统一采纳”而不是“写成功后”：commit 逐行 `put_body`（`mem_struct.rs:2108-2154`）→ `note_key_used` → `persist_max_key`，**半途失败的 commit 也已经把某张表的 mark 抬过并落盘**，而根采纳已经让 master 记录变脏；若等 `ok()` 之后才补，flush 就会在“部分提交”后写回旧 mark，重开即撞键（正是本条的 S0 形态）。放在 ok 之前与既有注释同源（`:793-796`“commit stopped half way … must name the tree the tables are on”）。干净拒绝时 `key_state` 返回入口值，`updateMaxKeyFromNative` 是 no-op |

`MemoryMapDBBase` 侧没有引入新的 `Table` 引用，也没有改 `runStructure` 的异常语义：`adoptRowMaxKeysFromNative` 抛 `IOException` 时按既有失败路径外抛（不 catch、不吞）。

---

## 3 D015 与 D020

- **D015**（列 7 被 flush 盖回）没有独立代码点，本修法即其修法：四处直写后镜像 = 内核持久值，`MasterTable.flush()` 写回的字节因此等于“内核写完那一刻”的值。`MasterTable.java:215-222`、`DBHandle.java:552-555` 一行未动。
- **D020**（`getMaxKey()` 读镜像）是同一根因的读侧：`Table.getMaxKey()`（`Table.java:1088`）仍只读 `TableRecord`，没有改；镜像被采纳后它与内核一致。

---

## 4 测试

### 4.1 Rust（无 JVM，已运行）

新增 [directwrite_maxkey_stale_no_jvm.rs](file:///workspace/ghidra-9omelgo5/native/ghidra-native/tests/directwrite_maxkey_stale_no_jvm.rs)（671 行），形态照 `tests/subs_key_stale_mark_no_jvm.rs`：真实持久化 master 表 → 内核写行并持久化列 7 → 模拟 `MasterTable.flush()` 写回旧值 → 关表、按 master 记录的根重开并 `gn_table_bind_master` → 再写。

命令（本沙箱无 `cc`，沿用上次的 musl target + rust-lld）：

```bash
cd native/ghidra-native
CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
  cargo test --offline --target x86_64-unknown-linux-musl
```

单文件原文：

```
running 3 tests
test file_bytes_create_after_a_stale_mark_refuses_but_raw_put_replaces ... ok
test stale_marks_make_the_next_structure_write_replace_rows ... ok
test intact_marks_make_the_next_structure_write_append ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
```

全量原文（同一命令，退出码 0；完整日志见 `cargo-test-offline.log`）：

```
suites=41 passed=1075 failed=0 ignored=0
```

三个用例各自钉住什么：

1. `stale_marks_make_the_next_structure_write_replace_rows`（D018 内核半）：flush 把 blocks/subs 列 7 写回 7/7，而 8/8 两行存在；重开后 `gn_table_key_state` 回报 `(7,8)`，`gn_table_alloc_key` 给出 8，`gn_table_has` 证明该键被占用；`gn_mem_struct_plan` + `gn_mem_struct_commit_roots` 以该键做 SPLIT **返回 GN_OK**，块/子行数不变（9/9），键 8 上的旧行被 `BASE_1.split` 覆盖。
2. `intact_marks_make_the_next_structure_write_append`（对照）：同样的负载、flush 写回内核值 8/8 → 分配 9/9，行数 10/10，8 号行逐字节存活。
3. `file_bytes_create_after_a_stale_mark_refuses_but_raw_put_replaces`（D016 内核半）：脏 mark 重开后，A13 路径 `gn_fb_append_row` 以 **-12** 拒绝且不写（行 0 逐字节不变、计数 1）；同一键上直接 `gn_table_put` 返回 GN_OK 且 `inserted=0`，行被静默替换 —— 这正是“A13 关、表开关开”时 Java `getKey()+putRecord` 会走到的 `storage.put`。

需要说清的一点：**这三个 Rust 用例在未修的基线上同样通过**。修法在 Java 壳里（内核不改），所以 Rust 侧只能钉住“内核的既有契约”——列 7 由内核持久化、结构 commit 对已占用显式键不拒绝、File Bytes 创建对撞键报 -12。会因缺修而失败的回归在 Java 单测（下节），其断言点就是“直写后镜像 == 内核 mark”和“重开后第二次写取 `mark+1`”。

### 4.2 Java（**未编译、未运行**：本沙箱无 JDK/JVM）

- [DirectWriteMaxKeyTest.java](file:///workspace/ghidra-9omelgo5/Ghidra/Framework/DB/src/test/java/db/DirectWriteMaxKeyTest.java)（`db` 包，277 行）——D016/D015/D017/D020：
  - `testFileBytesCreateKeepsThePersistedMarkAcrossAFlushAndReopen`：`NativeA13Write.appendFileBytes` 后立刻断言 `table.getMaxKey() == key` 且 `== keyState().max`；`endTransaction(true)`（内部 `MasterTable.flush()`）后断言 master 记录列 7（经 `MasterTable.getTableRecords()` 的 `TableRecord.getMaxKey()`）**等于内核 `keyState().max`**；`saveAs`+关库+重开后断言 `getMaxKey()==key`、`getKey()==key+1`、再建一行得到 `key+1` 且行数 2、原行 `Filename` 仍为 `a.bin`。
  - `testAddressMapBatchAndAppendAdoptTheirKeys`：`putEntries` 后镜像 == 1（== 内核 mark），`appendEntry` 后 == 2；commit 后 master 列 7 == 2 == 内核 mark；重开后 `getKey()==3`、行数 3、2 号行 `ov_2`。
- [DirectWriteMaxKeyStructureTest.java](file:///workspace/ghidra-9omelgo5/Ghidra/Framework/SoftwareModeling/src/test/java/ghidra/program/database/mem/DirectWriteMaxKeyStructureTest.java)（`ghidra.program.database.mem` 包，265 行）——D018（形态照 `MemoryBlockRecordDiffTest`）：
  - **同一事务**内 `createInitializedBlock`（C11 已采纳键）+ `split`（`runStructure`），断言 `blocks.getKey()-1 == blocks.getMaxKey()`、`subs.getKey()-1 == subs.getMaxKey()`（镜像已追平内核）；
  - `commit()`（触发 flush）后 `resetNativeStorage()`——与重开等价：句柄丢弃、下次 `getKey()` 重新 `bind_master` 读列 7；断言 `blocks.getKey() == secondKey+1`、两表镜像 == 持久 mark；
  - 再 `split` 一次：断言块行/子行各 **+1**（不是替换）、第一次 split 的块行与子行都还在、所有子行的 `Parent ID` 都能在块表找到（DA232 的 orphan 口径）。

API 对照（逐个人工核对，非编译）：`Table.getStorageForTest()`、`NativeTableStorage.keyState()`、`DBHandle.getMasterTable()`、`MasterTable.getTableRecords()`、`TableRecord.getTableNum()/getMaxKey()`、`NativeA13Write.isAvailable()/get()/appendFileBytes`、`DBTestUtils.getBufferFileManager`、`MemoryMapDBAdapterV3.V3_SUB_PARENT_ID_COL`、`MemoryMapDB(handle, addrMap, true, lock)` / `memory.init(adapter, new FileBytesAdapterV0(handle, true))`、`Table.resetNativeStorage()`（包外经反射，测试类内注释已说明）。另对 8 个改动/新增 Java 文件做了去注释/去字符串后的括号配平检查（`{}`/`()`/`[]` 全部相等），**但这不等于编译通过**。

运行前置（与既有测试一致）：`-I docs/programdb/tools/native-table.init.gradle`（三表开关 + 测试 DLL 路径 + build-id 资源）；A13 测试另需 `-Dghidra.db.nativeA13Write.enabled=true`（测试自己在 `@Before` 设置，并在 `NativeA13Write.isAvailable()` 为假时 `assumeTrue` 跳过）。

---

## 5 与分诊最小复现的对应

| 分诊条目 | 本交付 |
|---|---|
| R1 / D018（同事务建块 + split 制造脏 master → 重开 → 再 split） | Java `DirectWriteMaxKeyStructureTest`（真实 ProgramDB/DBHandle；重开用 `resetNativeStorage` 等价模拟）＋ Rust 用例 1/2（持久化 master、真重开、plan/commit） |
| R2 / D016（File Bytes 建行 → 重开 → 再建） | Java `testFileBytesCreateKeepsThePersistedMarkAcrossAFlushAndReopen`（真实 `saveAs`+重开）＋ Rust 用例 3（A13 路 -12、A13 关路静默替换） |
| R3 / D015（flush 前后列 7 与 `key_state`） | Java `DirectWriteMaxKeyTest` 两处 `masterMaxKey == kernelMaxKey` 断言；Rust 用例 1 的 `key_state==(7,8)` 观测 |

---

## 6 “不许做”的逐项确认

- `MasterTable.flush()` 未改（`git diff` 不含 `MasterTable.java` / `DBHandle.java`）。
- 未改任何开关默认值（`NativeA13Write.java:60/142-143`、`NativeTableStorage.java:100/104` 等一行未动）。
- 未动 `.gbf` 布局、未动 `reloc/**`、未改头文件（`native/ghidra-native/include/**` 无改动）。
- 未碰 S1–S3 条目：D011、D038、D034、D044、D027 的代码点均未改动（`Table.java` 只新增了 `syncMaxKeyFromNative`，未动 `modCount`/`recordCount`/`putFields`/`deleteRecords`）。
- 未用 try/catch 吞冲突：新增方法把 `IOException` 原样外抛；`putEntries` 的批量拒绝仍走 `check` 的类型化异常。

---

## 7 未做与需 owner 知晓的边界

1. **未实现分诊里的“可选加固”**（`commit_plan` 对新键做占用检查、返回 `GN_E_DUPLICATE_KEY`，`mem_struct.rs:2108-2154`）。它不属最小集，且会把“静默覆盖”变成“显式失败”，改变结构提交的既有错误面。现状是：本次修法让壳不再走到撞键，但内核仍保留 insert-or-replace 语义（Rust 用例 1 就是为钉住这一点）。是否降级为显式失败，需另立条目裁定。
2. `putEntries` 的“批写后回滚”边角：回滚删除不会降内核 mark，本文按分诊选择“成功才采纳”。被回滚的键没有行，故不构成 S0；若将来要求失败路径也追平内核 mark，应改用 `syncMaxKeyFromNative()`（读 `key_state`），而不是采纳 `n-1`。
3. Java 测试**未编译、未运行**（无 JDK/Gradle/链接器）。Rust 侧只验证了内核对齐，不覆盖 Java 壳的采纳分支。
4. 结构测试用 `resetNativeStorage()` 代替真正关库重开（同一 handle），因为 `MemoryMapDB` 的“saveAs + 重开 ProgramDB”harness 在无 JDK 环境下无法验证；真正的 `saveAs`+重开在 D016 的 `db` 单测里已覆盖。若评审要求 D018 也走真实 saveAs，需要补一个 `ProgramDB` 级重开辅助（未做，避免在无法编译的环境里写大段未验证 harness）。
5. 回归判据（npp/node main/index/payload digest）本轮未跑：无 JVM 无法生成 `.gbf`。按设计，master 行的差异应只有“列 7 被抬正”，这一点由 Java 单测的逐字段断言承担。

---

## 8 交付校验

目录：`/trae/shared/agv2_b1c825bb5f69603613df9ac18fdb9add0043814d/directwrite-maxkey/`

| 文件 | 字节 | sha256 |
|---|---:|---|
| `directwrite-maxkey.patch` | 54,285 | `1754a0210dfbee9f85529c820b582fe0d9e6b862ffdf50162242f4b3d6c0a15c` |
| `REPORT.md` | 本文件（自哈希不入正文，见 `SHA256SUMS.txt`） | 见 `SHA256SUMS.txt` |
| `cargo-test-offline.log` | 152,496 | `07cce2c1eb959c4db23753b7bab6a4416fd342acac451a7ab732d84845017bc8` |
| `SHA256SUMS.txt` | — | 覆盖前三项（`sha256sum -c` 可复核） |

补丁规模（`git apply --stat`，2 删 1315 增，共 9 个文件）：

```
 .../DB/src/main/java/db/NativeA13Write.java        |   21 +
 .../DB/src/main/java/db/NativeMemoryView.java      |   18 +
 Ghidra/Framework/DB/src/main/java/db/Table.java    |   27 +
 .../DB/src/test/java/db/DirectWriteMaxKeyTest.java |  277 +
 .../program/database/mem/MemoryMapDBAdapter.java   |   10 +
 .../database/mem/MemoryMapDBAdapterV3Base.java     |   20 +
 .../program/database/mem/MemoryMapDBBase.java      |    8 +
 .../mem/DirectWriteMaxKeyStructureTest.java        |  265 +
 .../tests/directwrite_maxkey_stale_no_jvm.rs       |  671 +
 9 files changed, 1315 insertions(+), 2 deletions(-)
```

干净基线上的 `git apply --check` 原文（基线 = 从 `HEAD`（`2dca2708`）`git archive` 解出的空目录，未应用任何改动；`LC_ALL=C`）：

```
Checking patch Ghidra/Framework/DB/src/main/java/db/NativeA13Write.java...
Checking patch Ghidra/Framework/DB/src/main/java/db/NativeMemoryView.java...
Checking patch Ghidra/Framework/DB/src/main/java/db/Table.java...
Checking patch Ghidra/Framework/DB/src/test/java/db/DirectWriteMaxKeyTest.java...
Checking patch Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/MemoryMapDBAdapter.java...
Checking patch Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/MemoryMapDBAdapterV3Base.java...
Checking patch Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/MemoryMapDBBase.java...
Checking patch Ghidra/Framework/SoftwareModeling/src/test/java/ghidra/program/database/mem/DirectWriteMaxKeyStructureTest.java...
Checking patch native/ghidra-native/tests/directwrite_maxkey_stale_no_jvm.rs...
exit=0
```

逐文件行数（`git apply --numstat`）：

```
19	2	Ghidra/Framework/DB/src/main/java/db/NativeA13Write.java
18	0	Ghidra/Framework/DB/src/main/java/db/NativeMemoryView.java
27	0	Ghidra/Framework/DB/src/main/java/db/Table.java
277	0	Ghidra/Framework/DB/src/test/java/db/DirectWriteMaxKeyTest.java
10	0	Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/MemoryMapDBAdapter.java
20	0	Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/MemoryMapDBAdapterV3Base.java
8	0	Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/MemoryMapDBBase.java
265	0	Ghidra/Framework/SoftwareModeling/src/test/java/ghidra/program/database/mem/DirectWriteMaxKeyStructureTest.java
671	0	native/ghidra-native/tests/directwrite_maxkey_stale_no_jvm.rs
```

---

## 9 复核命令

```bash
# 1) 干净基线上应用检查
mkdir -p /tmp/cleanbase && rm -rf /tmp/cleanbase/* 
git -C /workspace/ghidra-9omelgo5 archive HEAD | tar -x -C /tmp/cleanbase
cd /tmp/cleanbase
LC_ALL=C git apply --check --verbose \
  /trae/shared/agv2_b1c825bb5f69603613df9ac18fdb9add0043814d/directwrite-maxkey/directwrite-maxkey.patch

# 2) Rust 全量（无 cc 的沙箱）
cd /workspace/ghidra-9omelgo5/native/ghidra-native
CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
  cargo test --offline --target x86_64-unknown-linux-musl

# 3) 交付校验
cd /trae/shared/agv2_b1c825bb5f69603613df9ac18fdb9add0043814d/directwrite-maxkey
sha256sum -c SHA256SUMS.txt
```
