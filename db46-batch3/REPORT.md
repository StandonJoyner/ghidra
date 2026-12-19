# DB46 批次 3 交付报告（`0x37` 键序门控）

- 基线：批次 2 tip `7c52e5ef1d43bed547030af330019f359386324b`（本次从远端 `--depth=1` 取到该提交后新建分支）
- 分支：`db46/batch3`（基于基线新建，非 detached HEAD）
- tip：`0704fa0aeffbc59694a3a6f802a4ed06bb5193a3`
- 未 push、未合 master、未改全局 git 配置、未整快照覆盖
- 取数依据：批次 2 报告 `/trae/shared/agv2_b1c825bb5f69603613df9ac18fdb9add0043814d/db46-batch2/REPORT.md`、
  旧 46 条原文 `/trae/shared/agv2_b1c825bb5f69603613df9ac18fdb9add0043814d/db46/failures.tsv`
- run 50519633610 的 XML 本次仍取不到（`gh` 未登录；`api.github.com/rate_limit` 显示 core 60 配额
  `remaining: 0`），所以 §4 的逐条判定是**代码路径静态取证**，不是逐条实测，见 §6。

---

## 0. 摘要（先看这里）

1. **改动就一处逻辑**：把 `0x37`（`IndexField(FixedField10, Long)`）加进
   `NativeIndexFieldIterator.isRoutableKeyType` 的不可路由集合，形态与批次 1 的 `0x35` 完全一致
   ——不可路由时四个入口先调 `refusesUnmappedKeyOrder()` → `recordUnsupported(columnId(),
   "key_order_unmapped")` → 回落 Java。
2. **测试同步**：`routingTableMatchesTheReportedShapes` 钉住 `0x37` 的编码与不可路由；
   新增 `fixedValueLongKeyRefusesAllFourEntryPoints`，用一张 0x37 表一次覆盖四个入口（+4 次拒绝）。
3. **按你的要求停在一处**：23 条里的 **`:891` `testRecordIteratorDelete` 不在任何 0x37 门控路径上**，
   门控不可能改变它的结果（§4.1 给了逐行调用链）。所以**不能承诺 23→3**，静态推演的预期是
   **DB 23→4**（19 条解掉、`:891` 留着），其余口径 `new=0`、SM `1196/0/0/4` 不变。
   没有为了凑数去动 RC-3 的 delete 回落、没有碰 RC-4、没有扩到写侧。
4. 约束全部遵守：内核零改动、`GN_ABI_VERSION` 未动、批次 1 的 `0x35/0x7x` 与批次 2 的 RC-2 折返原样保留、
   头文件未动、不需要重建 `.so`。

---

## 1. 改动清单

| 文件 | 行数 | 说明 |
|---|---|---|
| `Ghidra/Framework/DB/src/main/java/db/NativeIndexFieldIterator.java` | +10/-3 | `isRoutableKeyType` 增加 `type == 0x37`；`isRoutableKeyType` 的 javadoc 从「Two shapes」改成「Three shapes」并补 0x37 的内核行为 |
| `Ghidra/Framework/DB/src/main/java/db/FieldIndexTable.java` | +3/-2 | **仅注释**：`refusesUnmappedKeyOrder` 的 javadoc 补上 0x37（逻辑未动） |
| `Ghidra/Framework/DB/src/test/java/db/NativeIndexRowRoutingTest.java` | +94/-5 | 路由表用例补 0x37；新增 0x37 四入口用例 + 一个建表 helper；类注释同步 |

`git diff --stat 7c52e5ef db46/batch3`：**3 files changed, 101 insertions(+), 10 deletions(-)**

唯一的行为改动：

```java
public static boolean isRoutableKeyType(byte keyType) {
	int type = keyType & 0xff;
	if (type == 0x35 || type == 0x37) {   // 批次 3 加入 0x37
		return false;
	}
	return type < 0x70 || type > 0x76;
}
```

---

## 2. `0x37` 为什么必须门控（与批次 1 同源）

1. **内核没有 0x37 的键序**：`native/ghidra-native/src/db/table.rs:94-155` 的 `KeyOrder::for_key_type`
   只映射 `0x00/0x03/0x30-0x36/0x80-0x84`，`0x37` 落进 `_ => Self::unsigned()`
   （空 component 表 → 整把 key 按无符号字节比）。
2. **后果一：同一索引值内的行序错**。Java 侧 `IndexField.compareTo`（`IndexField.java:222-229`）
   的尾部主键走 `LongField.compareTo`（有符号），内核按无符号 —— 正负主键混在一组时顺序不同。
3. **后果二：上下界反转，整段扫成空**。`NativeIndexFieldIterator.bounds`（`NativeIndexFieldIterator.java:283-291`）
   用 `primaryKey.getMinValue()`/`getMaxValue()` 造界：`Long.MIN_VALUE` 编码 `80 00 …`、
   `Long.MAX_VALUE` 编码 `7f ff …`，在无符号序里前者**大于**后者，于是
   `lower = v‖80…`、`upper = v‖7f…`。内核 `FieldIter::forward_verdict`
   （`native/ghidra-native/src/db/btree/field_iter.rs:310-322`）从 `lower` 起扫、遇到第一条
   `key > upper` 立即 `Stop` —— 因为下界已高于上界，第一条就停，**点查与区间整段为空**。
   这正是 `DBIndexedTableTest` 里 `findRecords`/`update` 那些方法在 0x37 列上必然红的原因
   （数据是随机 long 主键，正负都有）。
4. **对照 `0x77`**（FixedField10 主键 + FixedField10 列）：两侧都无符号，方向一致，所以批次 1 把它留在路由内、
   本批也没动它。

门控落点（四个入口各一处，本批未增删）：

| 入口 | 门控位置 | 触发它的公开 API |
|---|---|---|
| `findPrimaryKeysNative` | `FieldIndexTable.java:156` | `findRecords(value, col)` |
| `nativeIndexIterator` | `FieldIndexTable.java:470` | `indexFieldIterator(col)` |
| `nativeSingleValueKeyIterator` | `FieldIndexTable.java:765` | `indexKeyIteratorBefore/After(col, v)` |
| `nativePrimaryKeyIterator` | `FieldIndexTable.java:878` | `indexIterator(col, v, v, atStart)` |

`refusesUnmappedKeyOrder()`（`FieldIndexTable.java:433-439`）在碰内核之前计数并返回 true，
所以拒绝时 `servedRows()`/`pointQueries()` 都不涨。

---

## 3. 测试改动

### 3.1 `routingTableMatchesTheReportedShapes`（同步更新）

```java
assertEquals("IndexField(FixedField10, Long) is the 0x37 shape", 0x37,
	IndexField.getIndexFieldType(FixedField10.INSTANCE, LongField.INSTANCE) & 0xff);
assertFalse("0x37 orders the trailing long unsigned on the kernel, signed on Java",
	NativeIndexFieldIterator.isRoutableKeyType((byte) 0x37));
```

原有的 `0x35` / `0x70-0x76` 断言与「保持路由」白名单（`0x30-0x34/0x36/0x80-0x82/0x84/0x77`）原样未放宽。

### 3.2 新增 `fixedValueLongKeyRefusesAllFourEntryPoints`（0x37 四入口覆盖）

一张表覆盖四个入口：`DBTestUtils.createLongKeyTable(dbh, name, SINGLE_FIXED, true, false)`
= long 主键 + 一个 `FixedField10` 索引列 = 索引键 `0x37`（数据：值 5 出现三次，另有 1、7）。

| 断言 | 内容 |
|---|---|
| Java oracle | 开关关闭时：`findRecords(5)` = `[1000,1001,1004]`；`indexFieldIterator(0)` 去重后 = `[1,5,7]`；且这一轮 `unsupportedIterators()` 不涨 |
| 四入口各一次 | `findRecords` / `indexIterator(0,5,5,true)` / `indexKeyIteratorBefore(0,5)` / `indexFieldIterator(0)` 逐条等于 oracle，且总计 `unsupported + 4` |
| 没碰内核 | `servedRows()`、`pointQueries()` 在开/关两轮之间不变 |
| 归因可见 | `unsupportedBreakdown()` 含 `fix37routes#0 reason=key_order_unmapped` |

`0x35` 的入口用例（`allFourEntryPointsRefuseTheKeyOrder`）保持「3 个 0x35 入口 + 1 个 0x72 入口」的原样，
本批未改、未放宽——0x37 的定长索引列没有 0x35 那种「变长列令 `indexFieldIterator` 本身不可用」的限制，
所以 +4 可以全落在同一种键型上。

---

## 4. 20 条的覆盖判定（逐条报，含 §4.1 的例外）

| 类别（DBIndexedTableTest） | 条数 | 实际走的入口 | 是否被本批门控解掉 |
|---|---|---|---|
| iterate `:465/:470/:480` 边界断言 | 7 | `indexIteratorAfter/Before(col, v)` → `nativeSingleValueKeyIterator` | **是** |
| `findRecords` `:165` | 6 | `findRecords(v, col)` → `findPrimaryKeysNative` | **是** |
| `update` `:350/:359` | 6 | `indexIteratorBefore/After(col, v)` → `nativeSingleValueKeyIterator` | **是** |
| `testRecordIteratorDelete` `:891` | 1 | `Table.indexIterator(int)` → Java `PrimaryKeyIterator` | **否，见 §4.1** |

19 + 1 = 20 ✔；加上 RC-3 只读 2 条（`DBFixedKey…:972`、`DBIndexed…:980`）与 RC-4 一致性 1 条（`:1230`），
与批次 2 实测的 23 条拆分一致。

### 4.1 `:891` 取证（停下报告，不硬凑）

**结论：这条不在任何 0x37 门控路径上，本批改动不可能让它转绿。**

失败点（`DBIndexedTableTest.java:891`，`deleteIteratedRecords` 前向删除循环内的行序断言）：

```java
888	RecordIterator iter = table.indexIterator(testColIx);
889	int recIx = 0;
890	while (iter.hasNext()) {
891		assertEquals(recs[recIx++], iter.next());   // ← 失败行
892		assertTrue(iter.delete());
```

这条链逐层都是 Java，没有任何 `isRoutableKeyType` / `refusesUnmappedKeyOrder` 调用：

```
DBIndexedTableTest:888            Table.indexIterator(int)
Table.java:2393-2400              → new KeyToRecordIterator(this, indexTable.keyIterator())
FieldIndexTable.java:743-746      keyIterator()  → new PrimaryKeyIterator()        // 纯 Java
FieldIndexTable.java:938-941      PrimaryKeyIterator() → indexTable.fieldKeyIterator()  // Java B-tree
FieldIndexTable.java:1061-1068    next()   → key.getPrimaryKey()
FieldIndexTable.java:1082-1088    delete() → primaryTable.deleteRecord(primaryKey)
```

这段循环里唯一会碰内核的是删记录时触发的索引维护 `deleteEntry` → `tryNativeMaintain`
（`FieldIndexTable.java:288-298`、`313-332`），而写侧白名单是
`0x30,0x31,0x32,0x33,0x34,0x36,0x80,0x81,0x82,0x84`（`FieldIndexTable.java:343-346`），**不含 0x37**。
也就是说：**即便失败列就是 0x37 那一列，这段循环里也一行原生代码都不会跑**，读侧门控开与关对它完全等价。

两点旁证，排除「空扫/缺行」的解释：

- 旧 46 条的原文（`failures.tsv` 第 40 行）是
  `expected:<{key:LongField: 0x1a4}> but was:<{key:LongField: 0x94}>`，即两侧都是**已存在的行**、
  只是**行序**不符；不是我们的「整段空扫」形态。
- 若索引里残留了已删行的条，`KeyToRecordIterator.next()`（`KeyToRecordIterator.java:61-70`）会
  返回 `null`，断言消息会是 `but was:<null>`，与实测不符。

因此 `:891` 与本批的 0x37 读侧门控**不同源**。按你的要求我停在这里，没有为此改动任何东西
（没有做 RC-3 的 delete 回落、没有碰 RC-4、没有动写侧/内核）。可以留作候选的两个方向，都不在本批范围：

1. 写侧 `0x34`（`IndexField(String, Long)`）的索引维护写序与 Java `StringField.compareTo`
   在边界上是否一致（走内核 btree 写，Java 读）；
2. 原生索引维护在遍历途中改根（`indexTable.updateRootBufferIdFromNative(newRoot)`，
   `FieldIndexTable.java:321`）是否让正在使用的 Java B-tree 迭代器失效。

**决定性检查（需要一次 native 运行或 XML，本沙箱做不到，见 §6）**：
`DBIndexedTableTest` 在 `-Dghidra.db.nativeL2IndexRow.enabled=false` 下若 `testRecordIteratorDelete` 仍红，
就直接证明它与原生读路径无关；若绿，则需要按 `colIx` 二分（2/3/4/5 是写侧路由列，6/7 是纯 Java 列）
并把 0x37 门控开/关各跑一遍看 `:891` 是否变化。

---

## 5. 预期 native 结果（含未验证声明）

| 项 | 批次 2 实测 | 本批预期 |
|---|---|---|
| DB failures | 23 | **4**（19 解掉 + `:891` 留着；见 §4.1，**不是 23→3**） |
| DB new failures | 0 | 0 |
| SM | `1196/0/0/4` | 不变（未碰 SoftwareModeling） |
| `key_order_unmapped` | 含 0x35/0x7x | 新增 0x37 列的拒绝计数（`col#…` 明细里可见） |

要走到 23→3，需要另开一个写侧批次处理 `:891`；本批没有扩到写侧。

---

## 6. 本沙箱真跑过的证据 / 未验证项（不谎报）

| 项 | 结果 |
|---|---|
| `java` / `javac` / `gradle` | **不存在**（`/usr/lib/jvm` 无、`java: command not found`）→ **Java 未编译、`:DB:test` 未跑** |
| 内核 DLL / native 测试 | 沙箱无构建链，**未跑** |
| `cargo check --offline`（`native/ghidra-native`） | `Finished dev profile`（本批未改 Rust，只证明基线可编译；17 条 warning 为既有） |
| `git diff --check` | 通过 |
| `git symbolic-ref -q HEAD` | `refs/heads/db46/batch3`（非 detached） |
| patch 前向应用 | 以 `git archive 7c52e5ef` 展开的干净树为工作树，`git apply --check -p1` 通过；apply 后三个文件与分支**逐字节相同**（`cmp` 全 OK） |
| `git bundle verify` | 通过：`refs/heads/db46/batch3 → 0704fa0a`，**需要基线 `7c52e5ef`**（thin bundle，1 提交） |
| 签名核对（静态，未编译） | `IndexField.getIndexFieldType(Field,Field)`（包内 static）、`DBRecord.setField(int,Field)`、`Table.indexIterator(int,Field,Field,boolean)`、`Table.indexKeyIteratorBefore(int,Field)`、`Table.indexFieldIterator(int)`、`DBTestUtils.createLongKeyTable(...,SINGLE_FIXED,...)`、`FixedField10.INSTANCE`/`LongField.INSTANCE` 均存在且可见 |

---

## 7. 交付物

目录：`/trae/shared/agv2_b1c825bb5f69603613df9ac18fdb9add0043814d/db46-batch3/`

| 文件 | 说明 |
|---|---|
| `db46-batch3.patch` | `git format-patch`，基线 `7c52e5ef`，3 文件 |
| `db46-batch3.bundle` | thin bundle：`7c52e5ef..db46/batch3`（tip `0704fa0a`），需已有基线 |
| `REPORT.md` | 本文件 |
| `SHA256SUMS.txt` | 上述文件的 sha256 |

sha256（完整，`sha256sum -c SHA256SUMS.txt` 已自检通过）：

| 文件 | sha256 |
|---|---|
| `db46-batch3.patch` | `b7d0651ffe22175bd9f30f25e92178a7eebbea526fc47e86f09ea68cddcfe2cd` |
| `db46-batch3.bundle` | `0c25f40301ccacf186da5623ce50a535bc2b936bd4373a77665c9e14e827c1aa` |
| `REPORT.md` | 见同目录 `SHA256SUMS.txt`（本文件改动会改自身哈希，故不在此硬编码） |

复现：

```bash
git checkout -b db46/batch3 7c52e5ef1d43bed547030af330019f359386324b
git am /path/to/db46-batch3.patch          # 或 git fetch <bundle> db46/batch3
```

回滚：`git revert 0704fa0a`（或丢弃分支）。改动全在 DB 模块 Java 读侧 + 测试，无数据格式、无导出符号、无 ABI 影响。
