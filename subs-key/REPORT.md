# 新建 memory block 时 Sub Memory Blocks 新行拿到 key=0（覆盖 Header 子行）——只读定位 + 改动方案

- 仓库/分支：`/workspace/ghidra-eacz8xpu`，`trae/agent-4c158c4661e0f6a9`（非 detached），基线 `9cfe953540870f0003ec0cd16b2fe6990fa0ff4e`
- 本轮**只读**：没有改产品代码、没有改测试、没有改头文件/ABI、没有碰 `reloc/**`、没有提交/push。仓库工作区在交付时 `git status` 为空。
- 沙箱没有 JDK/Gradle/`cc`：Java 侧只做静态核对（标【静态】）；内核侧用 `cargo`（musl + `rust-lld`）实跑（标【实测】）。
- 本轮唯一写入是 `/tmp` 级别的临时探针测试，跑完已从仓库删除，源码与日志留在本目录：`zz_subs_key_probe.rs.txt`、`probe.log`。

---

## 0. 四问速览

| # | 问题 | 结论 | 证据等级 |
|---|---|---|---|
| ① | 新子行 key 从哪来 | **内核分配**，调用方没有显式给 key：Java 把 `block_key` 写 0、`sub_keys` 写 NULL，内核在写每一行前调用 `gn_table_alloc_key` | 【静态】`NativeMemoryView.java:3841-3844` + `mem_struct.rs:2799-2810` |
| ② | 内核分配器按什么推进 | **不是 MasterTable 的 max key，也不是“Record 传 0 表示请分配”**。是每张表自己的**持久化高水位**：`bind_master` 读 master 表记录第 7 列 → `engine.max_key`；`getKey()` = `max_key + 1`；每次成功 put 由 `note_key_used` 抬高并 `persist_max_key` 写回第 7 列 | 【静态】`engine.rs:3165-3177, 3289-3306, 3316-3326, 3363-3384, 3260-3283` |
| ③ | 为什么这种形状下返回 0 | 该库 `Sub Memory Blocks` 的 master 记录**第 7 列（maxKey）是 `INT64_MIN`**，而树里已有 0..14。`INT64_MIN + 1` 的语义就是 0（`next_key_after`），于是返回 0；`gn_table_put` 是 insert-or-replace，不报重复，直接替换了 key=0 那行。“块表根 2 / 子表分裂过”与键分配**无关**（分配器不看树、不看根），只是同一形状的伴随现象 | 【实测】探针复现出 `block=15 / sub=0 / 9 行 / 15 行 / orphan=[0]`，与 `db.2.gbf` 快照逐项一致 |
| ④ | import 期为什么不出现 | import 走的是**同一条写入口**（C11 kernel add）；不出现是因为那时两张表从**空表**开始，`max_key = INT64_MIN` 时 `getKey()` 返回 0 恰好是**第一个合法键**，之后每次 put 都把内存里的 mark 抬上去，永远不会撞。缺陷不在“分配”，在**落盘的 mark 没人回写正确值**，所以只有重开后才显形 | 【静态】+【实测】探针里“mark 完好”的对照组 sub key = 15、16 行、无孤儿 |

---

## 1. Q1：新子行的 key 到底谁给的

### 1.1 调用方：block_key 写 0、sub_keys 写 NULL

`Ghidra/Framework/DB/src/main/java/db/NativeMemoryView.java:3833-3845`：

```java
ADD_BLOCK_REQ_SIZE.set(req, 0L, ADD_BLOCK_REQ_BYTES);
ADD_BLOCK_REQ_SUB_COUNT.set(req, 0L, subCount);
...
ADD_BLOCK_REQ_BLOCK_KEY.set(req, 0L, 0L);          // :3841  0 = 请内核分配
ADD_BLOCK_REQ_SUB_KEYS.set(req, 0L, MemorySegment.NULL);   // :3842  没有显式 key
ADD_BLOCK_REQ_SUB_KEYS_OUT.set(req, 0L, keyOut);   // :3843  只收结果
ADD_BLOCK_REQ_SUB_KEYS_CAPACITY.set(req, 0L, subCount);    // :3844
```

调用点：`MemoryMapDBAdapterV3Base.createBlockRowsThroughKernel`（`MemoryMapDBAdapterV3Base.java:225-280`，调用在 `:248-250`）。
所以**不是** `Table.putRecord` 走 Java 分配，也**不是**调用方显式给 key；是内核在 `gn_mem_struct_add_block` 里逐行分配。

### 1.2 内核：每个子行写之前各分配一次

`native/ghidra-native/src/db/mem_struct.rs:2799-2810`：

```rust
for (index, source) in sub_rows.iter().enumerate() {
    let key = if requested[index] != 0 {
        requested[index]                                   // 显式 key（本路径不会走到）
    } else {
        let mut key = 0i64;
        let rc = unsafe { gn_table_alloc_key(subs_table, &mut key) };   // :2804
        ...
        key
    };
```

块行同理在 `mem_struct.rs:2753-2762`（`gn_table_alloc_key(blocks_table, ...)`）。`requested` 来自 `req.sub_keys`，NULL 时是全长 0 的数组（`mem_struct.rs:2737-2749` 的显式键唯一性/占用检查会被整段跳过）。

---

## 2. Q2：分配器在这张表上按什么推进

调用链（生产构建走持久 B+ 树引擎，`table.rs:1198-1199` 决定；`table.rs:640-642` 的 `BTreeMap` 版只在 `cfg(test)`/`test-table-engine` 下存在，与本缺陷无关）：

| 步 | 位置 | 做什么 |
|---|---|---|
| 1 | `ffi_table.rs:1891-1915` | `gn_table_alloc_key` → `table::alloc_key`（纯读，不改状态） |
| 2 | `btree/engine.rs:3165-3177` | `alloc_key`：先 `refresh_max_key`，再 `next_key_after(engine.max_key)` |
| 3 | `btree/engine.rs:3129-3135` | `next_key_after(MIN) = 0`，否则 `max_key + 1`（与 Java `Table.getKey()` 同语义） |
| 4 | `btree/engine.rs:3260-3283` | **`bind_master` 是 mark 的唯一来源**：按 `(master_root, table_num)` 读 master 表记录，`decode_max_key` 取**第 7 列**，写进 `engine.max_key` |
| 5 | `btree/engine.rs:3289-3306` | `refresh_max_key`：只有 `max_key_dirty`（undo/redo 后 `reset_tables_on_bmgr`，`:438-441`）才重读第 7 列；**解码失败就报错，不会静默退回 MIN** |
| 6 | `btree/engine.rs:3316-3326` | `note_key_used`：put 成功后 `if key > max_key { max_key = key; persist_max_key(...) }` |
| 7 | `btree/engine.rs:3363-3384` | `persist_max_key`：把第 7 列 patch 进 master 记录 body 再 `put` 回去 |

Java 侧同名入口是 `Table.getKey()`（`Table.java:1049-1074`）：有 native storage 就 `storage.allocKey()`（同一个 `gn_table_alloc_key`），否则用 `tableRecord.getMaxKey()`。

**结论**：这张表上“下一个键”完全由 **master 表里该表记录的第 7 列** 决定，**没有任何一步去看树里的真实最大键**，也没有“Record 传 0 表示请分配”的机制（`0` 只是 `INT64_MIN + 1` 的自然结果）。

---

## 3. Q3：为什么恰好返回 0（含实测复现）

### 3.1 直接原因

`Sub Memory Blocks` 树里有 0..14，但该表 master 记录第 7 列是 `INT64_MIN`：

```
next_key_after(INT64_MIN) = 0   →   put(subs_table, 0, body with parent=15)
```

而 `gn_table_put` / btree `put_body_observed_in` 是 **insert-or-replace**（`engine.rs:2219-2228`：命中同键走 `leaf.update`），不会报 `GN_E_DUPLICATE_KEY`。于是 key=0 那行（原 Header 块的子行）被整行覆盖，行数仍是 15。这正是快照里 `orphanBlocks=1`、`parentKeys` 只有 8 个的来源。

### 3.2 实测（内核侧，无 JVM）

探针形状完全照证据：`Header` 块 key=0 + 基础块 1..7，`Sub Memory Blocks` key=0（Header）+ key=1..14（1,3,5,7,9,11,13 各两条）；块表持久 mark=14，子表 mark=`INT64_MIN`（模拟被 Java 刷回的旧值）；然后把两张表在 master 记录的根上重开、绑 master、跑一次 `gn_mem_struct_add_block`。

```
STALE  rc=0 block_id=15 sub_key=0 blocks=9 subs=15
STALE  header_parent_before=0 after=15
STALE  orphan_blocks=[0]
STALE  tree_max_sub_key=14
INTACT rc=0 block_id=15 sub_key=15 blocks=9 subs=16 orphans=[]
```

- `STALE` 组与 `db.2.gbf` 快照**逐项一致**：新块 key=15、新子行 key=0、块表 9 行、子表仍 15 行、块 0 变孤儿、原 key=0 行的 Parent ID 由 0 变成 15。
- `INTACT` 组（同样 15 行、只是 mark=14）完全正常：sub key=15、子表 16 行、无孤儿。

**所以“块表根 2、子块表分裂过”不是触发条件**。分配器不读根、不读树；上一轮 reopen 探针也已经实测过：在 mark 完好时，即使子表发生分裂（`subs_root 3 → 5`、块表根 2 不动）分配照样是 `4097`。分裂只是证明这次写穿过了叶子，与键分配正交。

### 3.3 为什么 mark 会落后于树（真因，【静态】）

内核只把第 7 列写进 **master 记录的缓冲字节**；Java 侧还有一份 `TableRecord` 对象，它的 `maxKey` 只有 Java 自己 `putRecord` 时才会被抬高：

| 位置 | 行为 |
|---|---|
| `Table.java:1648-1682`（`putNativeRecord`） | `if (maximumKey < recKey) { maximumKey = recKey; tableRecord.setMaxKey(...) }` —— **只有 Java 自己写行才抬** |
| `Table.java:348-353`（`updateRootBufferIdFromNative`） | 只采纳根，**没有 maxKey 的对应方法** |
| `Table.java:385-391`（`adjustRecordCountFromNative`） | 只采纳行数，**同样没有 maxKey** |
| `TableRecord.java:228-230` / `244-246` → `DBRecord.java:333-335` | `setRootBufferId` / `setMaxKey` 都会把整条记录置 dirty |
| `MasterTable.java:215-222` + `DBHandle.java:554/872/916/973` | 保存时 `flush()` 对 **dirty 记录整条重写**（`table.putRecord(rec)`） |

子行是**内核独占写入**的：`MemoryMapDBAdapterV3Base.java:634-661`（`createSubBlockRecord`）只在 Java 回退路径才 `putRecord`，C11 内核路径一行都不碰它。于是：

1. import 期这张表的 `TableRecord.maxKey` 一直是建表时的 `INT64_MIN`；
2. 内核 add 写子行 → 采纳新根（`MemoryMapDBAdapterV3Base.java:256` → `:777-779` → `NativeMemoryView.java:3491-3496`）把该 `TableRecord` **置 dirty**；
3. 保存时 `MasterTable.flush()` 把这条 dirty 记录**整条**写回，第 7 列就是那个 `INT64_MIN`，覆盖了内核刚写好的 14；
4. 重开：`Table.java:132` 与 `bind_master` 都读到 `INT64_MIN` → 下一次 add 分配 0。

块表没撞上，是因为块行在 import 里还会被 Java 改写（`MemoryMapDBAdapterV3Base.java:548-555` `updateBlockRecord` → `memBlockTable.putRecord`，用来改名字/权限/注释等），`maximumKey` 因此被抬到过 14，落盘是 14，所以新块拿到 15。

> 证据等级说明：第 1-4 步是【静态】（本沙箱无 JDK，未跑 Java）；“落盘第 7 列 = `INT64_MIN`” 是由【实测】的 `sub_key=0` + `tree_max_sub_key=14` 反推并被探针精确复现的唯一自洽解释；块表 mark=14 的来历属【推断】（历史上有过 8..14 的块行被删、删除不降 mark）。

---

## 4. Q4：import 期为什么没有出现

两条都对，但主因是第二条：

1. **同一条写入口**：import 建块也走 `createUninitializedBlock` / `createInitializedBlock` → `createBlockRowsThroughKernel`（`MemoryMapDBAdapterV3Base.java:410-435, 307-359`），不是另一条写入口。
2. **键空间恰好没冲突**：import 时两张表都是空表，`max_key = INT64_MIN`，`getKey()` 返回 0 正是**第一个合法键**；之后每写一行 `note_key_used` 就把内存 mark 抬一行，0,1,2,… 依次分配，**进程内不可能撞**。缺陷只存在于“落盘的 mark”，而 import 期没有任何一次分配会去读落盘值；重开后才第一次读它，于是第一次重开后的第一次 add 就撞在 0 上。

---

## 5. 根因归纳

```
真因：内核写的行 key 没有回灌到 Java 的 TableRecord.maxKey
      → 保存时 MasterTable.flush() 用 stale maxKey 整条覆盖 master 记录第 7 列
      → 重开后该表 mark = INT64_MIN
      → getKey() = 0
      → add_block 把它当新键直接 put（put 是 insert-or-replace）
      → 覆盖 key=0 的子行 → 块 0 变孤儿 → 重开 NPE（LS-6 M2 同族第三例）

次因（使真因造成数据破坏而不是报错）：C11 对“分配出来的 key”不做占用检查，
      put 的 insert-or-replace 语义把“键冲突”变成“静默覆盖”。
```

与 #40 的关系：#40 补的是“根回传/采纳”（`updateRootBufferIdFromNative`），本条是同一族里**另一个没有被采纳的列**——maxKey。同一张“内核写了、壳没收到”的清单里，recordCount 也缺（本路径没有调用 `adjustRecordCountFromNative`），属相邻缺口，见 §8。

---

## 6. 改动方案（本轮不落补丁，待确认）

### 6.1 Rust 侧（最小改动，1 个产品文件 + 1 个新测试文件）

**文件 A：`native/ghidra-native/src/db/mem_struct.rs`**

| # | 位置（当前行号） | 改动 | 规模 |
|---|---|---|---|
| A1 | `:67-70` `use super::ffi_table::{...}` | 名单里补 `gn_table_has`、`gn_table_last_key_in_range`（两者都是既有导出，**不加新 ABI**） | 改 1 行 |
| A2 | `:596` 之后（`put_body` 与 `delete_body` 之间） | 新增私有辅助 `alloc_put_key(table) -> Result<i64, i32>`：先 `gn_table_alloc_key`；`gn_table_has` 说该键空闲就直接用；被占用说明持久化 mark 落后于树，则用 `gn_table_last_key_in_range(MIN, MAX)` 取树内真实最大键 + 1（溢出报错）。**一次树查询，无重试循环** | 插入约 26 行 |
| A3 | `:2750-2762`（块键分配） | `final_key` 的 `else` 分支改调 `alloc_put_key(blocks_table)`；显式 key 的占用检查（`:2729-2735`）保持原样 | 13 行 → 约 6 行 |
| A4 | `:2799-2810`（子键分配） | `else` 分支改调 `alloc_put_key(subs_table)`；`requested[index] != 0` 分支原样 | 12 行 → 约 6 行 |

提案形状（示意，未落盘）：

```rust
/// 分配一个确定空闲的键。`gn_table_alloc_key` 是 Java `Table.getKey()`
/// （持久化 mark + 1）；当壳侧 master 记录的第 7 列落后于树时它会指到
/// 一个已占用的行，而 put 是 insert-or-replace，会把那行替换掉。这里
/// 改成向树要真实最大键 + 1；随后那次 put 的 `note_key_used` 会把
/// mark 连同第 7 列一起抬正。
fn alloc_put_key(table: u64) -> Result<i64, i32> {
    let mut key = 0i64;
    let rc = unsafe { gn_table_alloc_key(table, &mut key) };
    if rc != GN_OK {
        return Err(rc);
    }
    let mut found = 0u8;
    let rc = unsafe { gn_table_has(table, key, &mut found) };
    if rc != GN_OK {
        return Err(rc);
    }
    if found == 0 {
        return Ok(key);
    }
    let mut last = 0i64;
    let mut any = 0u8;
    let rc = unsafe { gn_table_last_key_in_range(table, i64::MIN, i64::MAX, &mut last, &mut any) };
    if rc != GN_OK {
        return Err(rc);
    }
    match (any, last.checked_add(1)) {
        (0, _) => Ok(key),                    // 不可能：占用的键必然在树里
        (_, Some(next)) => Ok(next),
        (_, None) => Err(set_err("record key space exhausted", GN_E_INTERNAL)),
    }
}
```

要点/取舍：

- **不在 `gn_table_alloc_key` 里改**：那是 Java `Table.getKey()` 的 ABI，语义是“纯读的 peek”，让它扫树会改变所有调用方（FileBytes、结构写、壳侧）的语义与成本；修在“写入口不该覆盖既有行”这一层最小。
- **不用 `put_body_with_allocated_key`（W2 FileBytes 用的原子 peek+put）**：它只把冲突报成 `GN_E_DUPLICATE_KEY`，不修正 mark。在这份已坏的库上会让 add 失败、回退到 Java 行写入器，而 Java 回退走的 `subBlockTable.getKey()`（`MemoryMapDBAdapterV3Base.java:647/650`）读的仍是同一个 `INT64_MIN`，照样写 0 —— 只是把覆盖从内核挪到 Java。
- **没有 try/catch、没有吞冲突**：冲突被确定性消解（树内最大键 + 1 按定义空闲），查询/溢出失败一律原样返回错误码，不回退、不猜测。
- 不改结构体、不加导出、不改错误码、**`GN_ABI_VERSION` 保持 `0x0001_0006`**、不动 `.gbf`、不动开关默认、不碰 `reloc/**`、不动头文件。

**文件 B（新增测试）：`native/ghidra-native/tests/subs_key_stale_mark_no_jvm.rs`**

形状照“已有 11 块 × 2 子行的健康表上新建一块并写子行”，并按证据收敛成 8 块 / 15 子行（Header + 7 基础块）：

1. `stale_sub_mark_does_not_overwrite_row_zero`
   - 种子：块 key 0..7、子 key 0..14（parent 0 + 1,3,5,7,9,11,13 各两条）；块表 mark=14、子表 mark=`INT64_MIN`（用重写 master 记录 body 的方式模拟 Java flush，与 `probe.log` 同法）；
   - 断言：`rc == GN_OK`；`block_id == 15`；`sub_key == 15`（**新分配，不是 0**）；子表 `record_count == 16`；key=0 的 body **逐字节等于**新建前的 body（parent 仍为 0）；`orphan_blocks()` 为空；树内最大键 = 15。
2. `intact_sub_mark_keeps_working`（对照，锁住不回归）
   - 同形状、子表 mark=14 → `15/15`、16 行、无孤儿。
3. `stale_block_mark_does_not_overwrite_a_block_row`
   - 块表 mark=`INT64_MIN` 而块 0..7 存在 → 新块 key=8，块 0 行不被覆盖（覆盖 A3 的块键分支）。

运行命令（本沙箱实测可用，`cc` 缺失时的走法）：

```
CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
  cargo test --offline --target x86_64-unknown-linux-musl --test subs_key_stale_mark_no_jvm
```

### 6.2 Java 侧配合（需要你批准；不做则“每次都靠内核修”，落盘 mark 永远不愈合）

Rust 侧改完，本缺陷的**数据破坏**不再发生；但 master 记录第 7 列仍会在每次保存时被 stale `TableRecord` 刷回 `INT64_MIN`，只是每次 add 都靠内核从树里重算。要真正愈合落盘状态，还需补上“内核写的键回灌壳侧”这一环（与 #40 的根采纳完全对称）：

| # | 文件 / 方法 | 改动 | 为什么必须改 |
|---|---|---|---|
| J1 | `Ghidra/Framework/DB/src/main/java/db/Table.java`，`updateRootBufferIdFromNative`（`:348-353`）之后 | 新增包私有 `void updateMaxKeyFromNative(long key)`：`if (key > maximumKey) { maximumKey = key; tableRecord.setMaxKey(key); }` | `putNativeRecord`（`:1674-1677`）是唯一抬 mark 的地方，内核写的行绕过了它；不加这个，`TableRecord` 永远是旧的 |
| J2 | `Ghidra/Framework/DB/src/main/java/db/NativeMemoryView.java`，`adoptRootFromNative`（`:3491-3496`）之后 | 新增 `public static void adoptMaxKeyFromNative(Table table, long key)`，桥到 J1 | 适配器在另一个包，`Table` 的 setter 是包私有的；与现有 `adoptRootFromNative` 同因同形 |
| J3 | `Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/MemoryMapDBAdapterV3Base.java`，`createBlockRowsThroughKernel` 内 `:261`（`if (!added.ok())` 块之后）与 `:262` 之间 | 成功后 `adoptMaxKeyFromNative(memBlockTable, added.blockId())`，并对 `added.subKeys()` 的最大值 `adoptMaxKeyFromNative(subBlockTable, max)` | 让 `TableRecord` 在 `MasterTable.flush()` 之前拿到真实键，落盘不再回退；同时让 Java 回退路径的 `subBlockTable.getKey()` 也安全 |

不改 `MasterTable.flush()`（它整条重写 dirty 记录是上游语义，不是缺陷），只补“把内核事实告诉 `TableRecord`”这一环。

---

## 7. 约束核对

| 约束 | 状态 |
|---|---|
| 不动 ABI 版本 | 方案不新增/不改导出与结构体，`GN_ABI_VERSION` 保持 `0x0001_0006`（`src/lib.rs:70`） |
| 不改 `.gbf` 格式 | 只改“键怎么选”，行编码与块格式不动 |
| 不动开关默认 | 不涉及任何开关 |
| 不碰 `reloc/**` | 不涉及 |
| 不用 try/catch 吞键冲突 | 冲突由“树内最大键 + 1”确定性消解；失败路径原样返回错误码，无静默回退 |
| 最小改动、不顺手重构 | 产品改动仅 `mem_struct.rs` 1 个文件、2 个分配点 + 1 个私有辅助；Java 侧 3 处新增方法/调用，不改既有方法语义 |
| 文件归属 | `mem_struct.rs` 属 LS-1 C11（A02）文件，不在我的 W1/W2/W3b 名单内；按你的指派动这里，先在报告里标出，等你确认 |

---

## 8. 待你确认 / 相邻缺口（不在本轮范围）

1. **是否批准 Java 侧 J1-J3**：只做 Rust 侧能满足“不覆盖、新键、无孤儿”，但落盘 maxKey 不会自愈；两者都做才闭环。
2. **已坏的库（`db.2.gbf`）**：修好后下一次 add 会被内核修到 15 并写入第 7 列，但已丢失的 Header 子行不会自己回来（块 0 仍是孤儿），重开仍会在 `MemoryBlockDBBase.refresh:236` 崩。要不要另开一条“孤儿块行修复”的口子，需要你和架构师定。
3. **相邻缺口（只记录，不建议本轮扩）**：`createBlockRowsThroughKernel` 也没有调用 `adjustRecordCountFromNative`，master 记录的 recordCount 同样会被 flush 成旧值；结构写（`gn_mem_struct_commit`）与 FileBytes 创建是否共用同一套“mark 可能落后”的假设，值得另立证据项。

---

## 9. 附：本轮实测记录

同目录：

- `probe.log`：内核侧探针原始输出（`STALE`/`INTACT` 两组）。
- `zz_subs_key_probe.rs.txt`：探针源码（临时文件，已从仓库删除；形状与断言见 §3.2）。

既有闸门基线（同一构建、同一 musl 目标）：`cargo test --test c11_add_block_no_jvm` → **18 passed**，说明现有用例都建立在“mark 完好”的前提上（种子 master 的 maxKey 固定为 4096），所以从未覆盖本次形状。
