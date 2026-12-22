# LS-4 W3b：字段键 B+tree 父项删除缺失分支

基线：`master 2053cc254e75db845c65707a5d0f3ad32f416129`（工作分支 `trae/agent-9b3809264d54f355`，非 detached HEAD）。
补丁：`fieldkey-delete.patch`（41,967 字节，sha256 `cec92d781cb8e495b04e723348929b16533e5de40a713f6e354836d743324075`）。

## 实现内容

1. `engine.rs`
   - `FieldkeyTxn` 新增 `deleted: Vec<i32>` 簿记与 `delete(id)`：先把 id 从 `dirty` 剔除，提交时先把镜像清释放（解锁）再调用既有 `Bm::delete_buffer` 物理释放；`abort` 只清空该列表，磁盘上的节点保持原样。原来 `commit` 里"逐 loaded 清释放"的循环改成"释放所有剩余镜像"，覆盖已删节点。
   - 空非根叶的父项删除：`removeLeaf` 语义。先修好前/后叶的 `prev/next` 链接并 stage，再标记本叶删除；根叶为空时 `root = -1`（旧根叶缓冲区也被释放，不再留下孤儿页）。
   - 新增 `fieldkey_delete_child`：按分隔键精确找到父项索引；两子根折叠（返回幸存子树并把旧根标记删除）；否则删条目、`index == 0` 时沿祖先重写最小键；非根父项再进入平衡。
   - 新增 `fieldkey_balance_child`：Java `balanceChild` 语义。右兄弟优先（最右子用左兄弟）；两节点条目能装进左节点就合并、删除右节点并递归 `delete_child(rightKey)`；否则在两端都至少保留两个子的可行切分里选最均衡的一个重分配，并改写父项中右子的分隔键。
   - 半满判定按两族各自的 Java 规则：定长 interior 用 `count <= maxKeyCount / 2`；变长 interior 用 `getFreeSpace() >= 4 * ((len - 6) / 8)`（`VarKeyInteriorNode.getMaxKeyLength`）。
   - interior 的删条目/合并/重分配统一用 `build_var_interior` / `build_fixed_interior` 从 `(separator, child)` 重建，变长分隔键长度变化无需特判；重建失败（`Full`/`Corrupt`）一律显式 `GN_E_INTERNAL`，不做"假成功"。

2. `fieldnode.rs`
   - 新增 `var_interior_free_space`（Java `VarKeyInteriorNode.getFreeSpace`）供半满判定使用，7 行。

3. `tests.rs`
   - 原 `deleting_rows_in_ascending_order_keeps_order_and_separators` 末尾改为新行为：删空最左叶后该叶被摘除，其余 999 行仍可遍历且有序（不再断言 `-4` / "leaf removal pending"）。
   - `check_tree` 的升序断言改为按表自身键序比较（`compare_var_keys`），因为变长键带 4 字节长度前缀，原始字节序不等于树序；定长键仍走字节序。
   - 新增 5 条测试：
     1. `deleting_a_three_leaf_tree_to_empty_keeps_every_step_consistent` —— 200 行三叶以上树降序删到空，每删一步校验集合/顺序/分隔符/游标一致；剩 50 行时关表重开再校验，最后根变 `-1` 且重开为空（对应 LS-7 M2 B6 形状）。
     2. `emptying_a_leaf_collapses_a_two_child_root` —— 两叶树从左叶删空触发根收缩：幸存叶成为新根（type 4），旧根缓冲区已释放；随后删空到 `root == -1`。
     3. `merging_and_redistributing_keeps_order_and_counts` —— 300 条 60–95 字节变长索引键（树深 3 层）乱序删除到底，每 20 步校验键序/条目数/分隔符/游标；中途关表重开再续删。实测该用例触发 17 次重分配（临时插桩确认后已移除插桩）。
     4. `fixed_key_tree_deletes_to_empty` —— `0x32` 定长键（type 5 interior / type 7 leaf）300 行逐叶删到空。
     5. `deleting_a_missing_key_reports_false` —— 空表与深树中删不存在键均返回 `Ok((root, false))`，树不变。

## 改动文件与行数

```
 native/ghidra-native/src/db/btree/engine.rs    | 427 +  36 -
 native/ghidra-native/src/db/btree/fieldnode.rs |   7 +   0 -
 native/ghidra-native/src/db/btree/tests.rs     | 331 +  19 -
 3 files changed, 765 insertions(+), 55 deletions(-)
```

未改动：`lib.rs`、`include/`、`GN_ABI_VERSION`（仍 `0x0001_0006`）、Java、`.gbf` 格式、任何开关默认值。`git status` 只显示上述 3 个文件。

## 验证

### `git apply --check`（对 `git archive HEAD` 的纯净基线树）

```
$ cd /tmp/fk-baseline   # git archive HEAD native/ghidra-native/src/db/btree | tar -x
$ git apply --check /trae/shared/.../fieldkey-delete.patch
$ echo $?
0
---stdout---
(空)
---stderr---
(空)
```

另对仓库索引（基线状态）验证：

```
$ git apply --check --cached /trae/shared/.../fieldkey-delete.patch
cached_check_exit=0
```

### `cargo fmt --check`

```
$ cargo fmt --check && echo FMT_OK
FMT_OK
```

### `cargo test --offline`

沙箱没有 `cc`（基线默认目标直接失败：`error: linker 'cc' not found`），因此测试在已安装的 `x86_64-unknown-linux-musl` 目标上用工具链自带 `rust-lld` 链接运行：

```
$ RUSTFLAGS="-C linker=rust-lld" cargo test --offline --target x86_64-unknown-linux-musl
```

原文（全部 40 个目标，0 FAILED）：

```
running 683 tests
test result: ok. 683 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.97s
running 0 tests
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
running 1 test
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
running 4 tests
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
running 18 tests
test result: ok. 18 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
running 7 tests
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
running 38 tests
test result: ok. 38 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
running 2 tests
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
running 9 tests
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
running 6 tests
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
running 1 test
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
running 4 tests
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
running 1 test
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
running 8 tests
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
running 27 tests
test result: ok. 27 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
running 3 tests
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
running 24 tests
test result: ok. 24 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
running 14 tests
test result: ok. 14 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
running 13 tests
test result: ok. 13 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.36s
running 11 tests
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
running 9 tests
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
running 24 tests
test result: ok. 24 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
running 17 tests
test result: ok. 17 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
running 1 test
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
running 16 tests
test result: ok. 16 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
running 5 tests
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
running 1 test
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
running 19 tests
test result: ok. 19 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
running 10 tests
test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
running 27 tests
test result: ok. 27 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
running 14 tests
test result: ok. 14 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
running 11 tests
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
running 11 tests
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s
running 10 tests
test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s
running 1 test
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
running 3 tests
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
running 9 tests
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s
running 1 test
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s
running 9 tests
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
running 0 tests
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

（lib 测试由基线 678 增至 683：新增 5 条，拒绝路径旧断言改为成功路径。）

## 未验证 / 交接

- Java 侧测试与 `.so` 构建未运行（沙箱无 JDK/Gradle/`cc`），如实标注未验证。
- 已知边界：变长 interior 的祖先分隔键若"变长到当前节点剩余空间装不下"，Java `keyChanged` 会分裂 interior；本批次不做该分裂，显式返回 `GN_E_INTERNAL`（不静默、不假成功）。正常删除路径（`index == 0` 后新 `key[0]` 就是原 `key[1]`）不触发。
- CI 四项（含 Java/`buildGhidra` 等）由接收会话执行。
- 未建 PR；补丁只含 `native/ghidra-native/src/db/btree/` 下三个文件。
