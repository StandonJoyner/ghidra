# DB46 批次 1 测试修正（产品代码不动）

- 基线（修正前）：`db46/batch1@02d8adb6`
- 修正提交：`a1e1e0aefb45f312df9ffa39dcfa4db4862eb317`（分支 `db46/batch1`，非 detached HEAD）
- 范围：**只改测试**，产品代码 `FieldIndexTable.java` / `NativeIndexFieldIterator.java` 与 `NativeCodeRowCodecTest.java` 一字未动
- 未 push、未合并

## 1. 根因（为什么原用例走不到 +4）

原 `allFourEntryPointsRefuseTheBinaryIndex` 在 0x35 表（`BinaryField` 索引列）上调了
`Table.indexFieldIterator(0)`。`BinaryField` 是**变长字段**（`BinaryField.isVariableLength()==true`），
而纯 Java 实现 `FieldIndexTable.IndexFieldIterator` 的两个构造器都对变长索引列直接拒绝：

```java
if (primaryTable.getSchema().getField(indexColumn).isVariableLength()) {
    throw new UnsupportedOperationException(
        "Due to potential truncation issues, operation not permitted on variable length fields");
}
```

位置：`FieldIndexTable.java:542-545`（三参构造器）与 `FieldIndexTable.java:591-594`（四参构造器）。
即该 API 在 0x35 上**纯 Java 也不可用**，异常发生在 `+4` 断言之前，用例中断——与原生门控无关，是测试自己选错了 API。

## 2. 改动（单文件）

`Ghidra/Framework/DB/src/test/java/db/NativeIndexRowRoutingTest.java`：**+31 / −16**，现 314 行。

| 项 | 修正前 | 修正后 |
|---|---|---|
| 用例名 | `allFourEntryPointsRefuseTheBinaryIndex` | `allFourEntryPointsRefuseTheKeyOrder` |
| 0x35 表（`bin35routes`） | `findRecords`、`indexFieldIterator(0)`、`indexIterator(0,v,v,true)`、`indexKeyIteratorBefore(0,v)` | `findRecords`、`indexIterator(0,v,v,true)`、`indexKeyIteratorBefore(0,v)`（去掉非法的 `indexFieldIterator`） |
| 0x72 表（`fix72routes`，固定长键） | 无 | 新增，用 `indexFieldIterator(0)` 覆盖 `nativeIndexIterator` |
| 断言 | 关闭 +0、打开 +4、结果对齐 | 不变：关闭 +0、打开 +4、结果逐条对齐 |

四个入口与键型的对应（已写进用例 javadoc，报告同一份口径）：

| 产品入口 | 公开调用 | 键型 | 表 |
|---|---|---|---|
| `findPrimaryKeysNative` | `findRecords(probe, 0)` | `0x35` | `bin35routes` |
| `nativePrimaryKeyIterator` | `indexIterator(0, v, v, true)` | `0x35` | `bin35routes` |
| `nativeSingleValueKeyIterator` | `indexKeyIteratorBefore(0, v)` | `0x35` | `bin35routes` |
| `nativeIndexIterator` | `indexFieldIterator(0)` | **`0x72`** | `fix72routes` |

0x35 上能触发 `nativeIndexIterator` 的公开调用只有三个 `indexIterator(...)`/`indexFieldIterator(...)` 重载，它们的 Java 回退都会撞上上面的变长拒绝，因此按任务第 3 条改用固定长键覆盖；`0x72`（`IndexField(Int, FixedField10)`）同样是不可路由键型、同样计 `key_order_unmapped`，不存在"硬造"。

三条 0x35 调用为何合法（已逐条查过 Java 回退）：

- `findRecords` → `FieldIndexTable.findPrimaryKeys` 直接走 `indexTable.fieldKeyIterator(indexField)`，无截断拒绝；
- `indexIterator(0,v,v,true)` → `PrimaryKeyIterator(min,max,start,pk,after)`（`FieldIndexTable.java:967-996`），无截断拒绝，截断情形由 `indexValueOutOfRange` 兜底；
- `indexKeyIteratorBefore(0,v)` → `PrimaryKeyIterator(startValue, after)`，同上。

## 3. 断言清单（修正后）

1. 开关关闭一轮：四条调用全部走 Java，`unsupportedIterators()` **+0**；
2. 打开开关：四条结果分别与开关关闭时的 Java 结果逐条相等（`assertArrayEquals` / `assertEquals`）；
3. `unsupportedIterators()` **+4**（四个入口各一次）；
4. 另一条用例 `binaryIndexPointQueryStaysOnJava` 继续单独钉 `findRecords` 的 `+1`、`servedRows`/`pointQueries` 不增长、`unsupportedBreakdown()` 含 `key_order_unmapped` 与 `#0 reason=key_order_unmapped`。

## 4. 预计 5 条测试结果

| # | 用例 | 预期 | 依据 |
|---|---|---|---|
| 1 | `NativeIndexRowRoutingTest#routingTableMatchesTheReportedShapes` | PASS | 纯函数断言，无表无 DLL |
| 2 | `NativeIndexRowRoutingTest#binaryIndexPointQueryStaysOnJava` | PASS | 0x35 点查，Java oracle 已是既有通过路径 |
| 3 | `NativeIndexRowRoutingTest#allFourEntryPointsRefuseTheKeyOrder` | PASS | 0x35 三条合法调用 + 0x72 的 `indexFieldIterator`，`+4` |
| 4 | `NativeIndexRowRoutingTest#fixedKeyIndexStaysOnJava` | PASS | 0x72 点查 + 扫描，`+2` |
| 5 | `NativeCodeRowCodecTest#projectionViewRequiresItsOwnSwitch` | PASS | 只读开关，不需要 DLL |

前 4 条不依赖内核 DLL（门控在碰内核之前）；第 5 条只读系统属性。

## 5. 验证（本沙箱实际做过的）

| 项 | 结果 |
|---|---|
| `git diff --check` | 通过 |
| 分支状态 | `refs/heads/db46/batch1` → `a1e1e0ae`，工作区除交付目录 `db46-batch1-fix/` 外干净 |
| patch 前向应用 | 以 `02d8adb6` 的 `src/test/java/db` 快照为工作树，`git apply --check -p1` 通过；实际 apply 后与分支内容**逐字节一致** |
| `git bundle verify` | 通过：含 `db46/batch1 → a1e1e0ae`，需要 `02d8adb6`（thin bundle，只含 1 个提交） |
| Java 编译 / 测试 | **未验证**：本沙箱无 JDK/Gradle（`javac/java/gradle` 不存在，`/usr/lib/jvm` 为空），以 CI 为准 |

## 6. 交付物（sha256）

目录：`/trae/shared/agv2_b1c825bb5f69603613df9ac18fdb9add0043814d/db46-batch1-fix/`

```
763d77e37c4743ebc6fc53f26a83e666f6675ed19cc39b35f578b053c12f3f1f  db46-batch1-fix.patch   (4588 B)
c3b88bc02e9d8e66bc871b13b0480b7310ffb4b6004f0cf65a1504d1dfed1508  db46-batch1-fix.bundle  (2399 B)
```

- patch 只含 1 个文件（`NativeIndexRowRoutingTest.java`），基线 `02d8adb6`。
- 应用顺序：先 `db46-batch1.patch`（基线 `21153790`），再本 patch；或直接 `git fetch <bundle> db46/batch1` 拿 `a1e1e0ae`。

## 7. 留给评审的两点（不改产品，仅备注）

1. **0x35 的 `indexFieldIterator` 计数归因**：批次 1 把键序门控放在 `variable_length` 之前，因此
   `Table.indexFieldIterator(0)`（0x35 表）现在的拒绝归因由 `variable_length` 变成
   `key_order_unmapped`，随后抛的仍是同一个 `UnsupportedOperationException`——对外行为（抛异常）
   未变，只是计数口径变了。若希望这类"本来就不可用"的 API 仍归 `variable_length`，可在后续批次把
   `isVariableLength()` 判定提前到键序门控之前；本批按规格未动。
2. **精确计数断言**：`+4`/`+2` 依赖"一次公开调用 = 一次入口判定"（`KeyToRecordIterator` 不重建
   key 迭代器，已核对）。若 CI 出现偏大，属断言过紧，不是产品缺陷。
