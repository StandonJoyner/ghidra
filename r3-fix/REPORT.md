# R3 修复报告（选项 A：纯 Java 索引句柄失效接线）

- 基线：master `96b58d727b85b8bdbf143162e1dc504034cc743d`
- 分支：`r3-fix-index-handles`（本地，非 detached HEAD）
- 提交：`11207d37 fix(db): release native index handles on table storage reset (R3)`
- 范围：只改 Java；未改 native / ABI / `GN_ABI_VERSION`；未做选项 B/C；未 push、未开 PR。

## 1. 根因复核

`ROOT-CAUSE.md`（sha256 `f808450166…b494e`）结论：native undo 将表句柄 root 置 `-1`，`gn_bmgr_redo`
不恢复；`FieldIndexTable` 仅按 root id 复用缓存的点查句柄（`nativePointQueryTable` /
`nativePointQueryRoot`），redo 把 root id 恢复成与缓存相同的值，于是复用 root=`-1` 的旧句柄，
索引点查静默返回空。`FieldIndexTable.releaseNativeHandles()` 早已存在但全仓无调用者。

因此修复点必须落在“表 native 存储被重置/关闭”的既有路径上，且要能覆盖 `DBHandle.reloadTables()`
对存活主表调用的 `resetNativeStorage()`——此时旧 `IndexTable` 仍挂在 `Table.secondaryIndexes` 里，
在该方法内释放即可让下一次点查按新 root 重新开句柄。

## 2. 改动文件与调用点

| 文件 | 改动 |
| --- | --- |
| `Ghidra/Framework/DB/src/main/java/db/IndexTable.java` | 新增包内 no-op `void releaseNativeHandles()`（L172-185），作为基类默认实现；不改既有导出语义。 |
| `Ghidra/Framework/DB/src/main/java/db/FieldIndexTable.java` | 给既有 `releaseNativeHandles()` 加 `@Override`（L374-378），方法体仍为 `closeNativeWriter(); closeNativePointQueryTable();`。 |
| `Ghidra/Framework/DB/src/main/java/db/Table.java` | 新增私有 helper `releaseNativeIndexHandles()`（L213-229），遍历 `secondaryIndexes.getKeys()` 并逐列调用索引的 `releaseNativeHandles()`；在 3 处存储重置路径接线：`resetNativeStorage()` L242、`closeStorage()` L263、`invalidate()` L426，均位于 `closeNativeFieldKeyWriter()` 之后、`storage.close()` 之前。 |
| `Ghidra/Framework/SoftwareModeling/src/test/java/ghidra/program/database/data/UnionDBIndexHandleUndoRedoTest.java` | 新增回归测试（见 §3）。 |

### 可见性 / 调用点改动面说明（按要求先说明）

- `IndexTable` 与 `FieldIndexTable` 均在 `db` 包内，新增/覆盖方法的可见性为 package-private，
  与 `FieldIndexTable.releaseNativeHandles()` 原签名一致；未放宽任何 public/protected 可见性。
- `Table` 侧只新增了 `private` helper，未改 `Table`、`DBHandle` 的既有方法与调用点，未改
  `DBHandle.reloadTables()`，也未新增跨包访问。
- 唯一“新调用者”是 `Table` 内部 3 处存储重置路径，属于选项 A 的最小接线，不涉及 codec 或索引重写。

## 3. 回归测试

- 测试类：`UnionDBIndexHandleUndoRedoTest`（`extends AbstractGenericTest`，放在 SoftwareModeling
  既有测试目录 `ghidra/program/database/data/`，与 `UnionDBTest` 同级）。
- 测试方法：`testComponentIndexAfterUndoRedoWithoutIntermediateRead`
- 序列（严格复刻，undo 与 redo 之间不读 `union`）：
  1. 建 `TestUnion`，加 field1(byte) / Comment2(word) / field3(dword) / field4(byte) / struct_1(11 字节) = 5 个组件；
  2. `union.delete(Sets.newHashSet(2, 4))` → 3 个组件（删掉 field3 与 struct_1）；
  3. `endTransaction(txId, true)` 提交整个事务；
  4. `canUndo()` 后 `undo()`，紧接着 `canRedo()` 后 `redo()`，**中间不触碰 `union`**；
  5. `startTransaction("Continue Test")` 新事务后读：`getLength()==2`、`getNumComponents()==3`、
     `getDefinedComponents()` 长度为 3，并校验 field1 / Comment2 / field4 与 `comps[2].getOrdinal()==2`。

选择该序列的原因：若在 undo 与 redo 之间读取，detached union 记录会被标记删除，随后走内存组件列表
而不碰索引，形成“假通过”；本测试刻意避免该中间读，确保组件数只能来自 ParentId 二级索引点查。
Length 来自 UNION 主记录（不受索引影响，故 bug 表现恰为 Length=2、组件=0），因此同时断言两者可区分
“主表正常、索引空”的失效形态。

## 4. 预期红绿

- **native bufferMgr 单开**（`-Dghidra.db.nativeBufferMgr.enabled=true`，仅跑本测试类）：
  - 修复前（仅回退本 patch 的 `Table` 3 处接线）：`union.getNumComponents()` 在 redo 后为 0，
    `assertEquals(3, union.getNumComponents())` 红；`getDefinedComponents()` 长度为 0，相关断言红。
  - 修复后：3 个组件全部读回，断言全绿。
- **纯 Java**（不开 native bufferMgr）：两态皆绿（Java 索引无 native 句柄，`IndexTable.releaseNativeHandles()`
  为 no-op），用于保证接线不改变既有语义。

## 5. 本地验证状态

- 本沙箱无 JDK / Gradle / 链接器：**未执行** Java 编译与测试，红绿结论以上述分析与 CI 为准；
  未运行 cargo（本任务不涉及 Rust）。
- 已做的静态校验：
  - 人工核对同包可见性、`secondaryIndexes.getKeys()`/`get(int)`、`canUndo/canRedo/undo/redo`、
    `TransientDataTypeManager.getDataStore()` 均存在且签名匹配；
  - 括号平衡检查通过；新增测试行宽 ≤ 92（≤100）；
  - patch 在 `96b58d72` 的 clean 导出树上 `git apply --check` 通过（`APPLY_CHECK_OK`）。

## 6. 交付物

| 文件 | sha256 |
| --- | --- |
| `r3-fix.patch` | `e3b53a410d5ae8c4b8d80b6f4f8f4eab1c4f8cf0ec610745bdb27fccccc4a1a8` |
| `REPORT.md` | 自引用会改变哈希，故由交付回执给出 |

- patch 为 `git diff 96b58d72..11207d37`，diff-only，可直接 `git apply`。
- 未 push、未开 PR。
