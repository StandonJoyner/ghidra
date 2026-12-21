# 缺陷修复报告：原生表写拒绝 `BinaryCodedField`（`DBRecord schema mismatch`）

- 基线：master `2d755dab7e7b26994807c943357f08a442b13344`
- 分支：`fix/schema-mismatch-reloc`（基于基线新建，非 detached HEAD）
- tip：`ef9b9aedca1afdd51a5be184e3d12ad3e2d2874d`
- 上游对照：`NationalSecurityAgency/ghidra` master = `795a611813042edadcb77ecf783d031cae70b24d`（2026-12-21 取）
- 交付物：`schema-mismatch.patch`、`schema-mismatch.bundle`（前置 `2d755dab`，仅 3.4 KB）、本报告、`SHA256SUMS.txt`、`evidence/`
- 未 push、未合 master、未改全局 git 配置、未整快照覆盖

---

## 0. 摘要（先看这里）

1. **语义**：`hasSameSchema` 的精确类比较**是有意为之**，而且上游一字不差（`Field.java`、`DBRecord.java`、`BinaryCodedField.java` 与上游逐字节相同）；上游 `RelocationDBAdapterV6.add` 也确实写 `BinaryCodedField`。上游之所以没炸，是因为**上游没有任何"写前校验"**：`hasSameSchema` 只被用来校验"从库里读出来的记录"，而解码记录由 `Schema.newField()` 生成，类必然精确相等。fork 把同一函数复用成原生写的准入检查，才把"schema 声明基类、adapter 写子类"这个设计内用法误杀。所以**要修的是兼容判定，不是 adapter 的字段类型**。
2. **修法**：选 (a)。把 `DBRecord.hasSameSchema(Schema)` 的列判定从"精确类相等"改成"**编码字段类型相同 + 实参类可赋给声明类**"。两个条件都必要：只看 `instanceof BinaryField` 会把 `FixedField10`（同为 `BinaryField` 子类，但类型码 0x07、无长度前缀）放进来。
3. **测试**：新增两个原生用例——原生 `put` 接受 `BinaryCodedField` 写入 `BinaryField` 列并逐字节回读；不同编码（`FixedField10`）仍被拒绝，证明放宽不是空壳。表侧/记录侧刻意用**两个** schema 实例，否则 `hasSameSchema` 的实例短路会让用例在修复前也假绿。
4. **范围**：2 个文件（1 个主代码 + 1 个测试）。Java 表路径、ABI/头文件、开关默认、Rust 内核均未动。门禁扫描集合**不包含**这两个文件，`unexempted` 857 静态不可能变化；但本沙箱没有 `pwsh`，门禁**未执行**（见 §7）。

---

## 1. 故障链复核（逐点核实，不照抄）

| # | 断言 | 核实结果与位置 |
|---|---|---|
| 1 | `Values` 列在 schema 里声明为 `BinaryField` | ✅ [RelocationDBAdapter.java](file:///workspace/ghidra-me708rx6/Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/reloc/RelocationDBAdapter.java#L66-L69)：`VALUE_COL = 3`，schema 第 4 个字段是 `BinaryField.INSTANCE` |
| 2 | adapter 写入时塞子类 `BinaryCodedField` | ✅ [RelocationDBAdapterV6.java](file:///workspace/ghidra-me708rx6/Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/reloc/RelocationDBAdapterV6.java#L80-L91)：`:87` `r.setField(VALUE_COL, new BinaryCodedField(values))` |
| 3 | `hasSameSchema` 用 `isSameType` 比精确类 | ✅ 基线 [DBRecord.java](file:///workspace/ghidra-me708rx6/Ghidra/Framework/DB/src/main/java/db/DBRecord.java#L134-L151) 列循环 `:146` → [Field.java](file:///workspace/ghidra-me708rx6/Ghidra/Framework/DB/src/main/java/db/Field.java#L322-L324) `field.getClass() == getClass()` |
| 4 | 原生入口拒绝 | ✅ [NativeTableStorage.java](file:///workspace/ghidra-me708rx6/Ghidra/Framework/DB/src/main/java/db/NativeTableStorage.java#L1435-L1437) 抛 `DBRecord schema mismatch`。**补充**：紧接着调用的 `DBRecordCodec.encode` 在 `:80-82` 还会再查一次，所以只在 facade 上放行只会把异常换到 codec 那一行 |
| 5 | Java 表路径不做这个检查 | ✅ [Table.java](file:///workspace/ghidra-me708rx6/Ghidra/Framework/DB/src/main/java/db/Table.java#L1521-L1545) `putRecord` 只分派 `putNativeRecord` / `putLongKeyRecord` / `putFieldKeyRecord`，后两者没有记录级 schema 校验（只读 grep 复核） |
| 6 | 为什么导入 83064 行成功、重开后 `add` 才撞 | ✅ 两层原因，均已核实：(1) 原生后端只在 [Table.selectNativeStorage](file:///workspace/ghidra-me708rx6/Ghidra/Framework/DB/src/main/java/db/Table.java#L157-L203) 选中 `NativeTableStorage` 时生效（三开关 + 原生 BufferMgr + DLL + schema 白名单），没选中就走 Java 路径、不校验；(2) 更关键的是 `hasSameSchema` 的第一行是**实例同一性短路** `if (otherSchema == this.schema) return true`（[DBRecord.java:141](file:///workspace/ghidra-me708rx6/Ghidra/Framework/DB/src/main/java/db/DBRecord.java#L140-L143)）。建表时 [TableRecord](file:///workspace/ghidra-me708rx6/Ghidra/Framework/DB/src/main/java/db/TableRecord.java#L68-L69) 直接保存调用方传入的 `Schema` 实例，所以同一进程内导入时 `SCHEMA == 表的 schema`，**比较根本没跑**；重开后 [TableRecord](file:///workspace/ghidra-me708rx6/Ghidra/Framework/DB/src/main/java/db/TableRecord.java#L89-L90) 由主表记录 `parseSchema` **重建**一个新实例，短路失效、逐列精确比才执行，于是同一份数据在导入时能写、重开后写就抛。这也解释了为什么这个缺陷"只在重开后出现" |

两条独立佐证"schema 声明基类 + 写入子类"是设计内用法，而不是 adapter 用错类型：

- [DBRecord.setField](file:///workspace/ghidra-me708rx6/Ghidra/Framework/DB/src/main/java/db/DBRecord.java#L202-L207) 自己只比较 `getFieldType()` 数值，**从不比较类**——数据库对"列兼容"的定义本来就是类型码。
- [BinaryCodedField](file:///workspace/ghidra-me708rx6/Ghidra/Framework/DB/src/main/java/db/BinaryCodedField.java#L27-L33) 的类注释：`Allows various non-database supported data types to be encoded within a BinaryField ... so that the use of a BinaryField within a table can always relate to this class`。

---

## 2. 上游对照（回答"精确比是不是有意为之"）

取上游 `NationalSecurityAgency/ghidra` master `795a611813042edadcb77ecf783d031cae70b24d`（2026-12-21，raw 内容按 sha 固定）：

| 文件 | 结论 |
|---|---|
| `Ghidra/Framework/DB/src/main/java/db/Field.java` | 基线版本与之**逐字节相同**，`isSameType` 同样是 `getClass() == getClass()` |
| `Ghidra/Framework/DB/src/main/java/db/DBRecord.java` | 基线版本与之**逐字节相同**，`hasSameSchema` 同样精确比 |
| `Ghidra/Framework/DB/src/main/java/db/BinaryCodedField.java` | **逐字节相同** |
| `.../reloc/RelocationDBAdapter.java` | 同一声明：`:68` `BinaryField.INSTANCE`，`:139-140` 读回时 `new BinaryCodedField((BinaryField) rec.getFieldValue(VALUE_COL))` |
| `.../reloc/RelocationDBAdapterV6.java` | `add()` 与本地**逐行相同**（`:87` 写 `BinaryCodedField`）；本地只多了 LS-8 M2 计数器（不选路、只计数），逐行 diff 见 `evidence/upstream-compare.txt` |

**因此结论是：**

- 上游也精确比、上游 adapter 也传子类；上游不出问题**不是**因为比较有意放宽，而是因为**上游没有在写路径上调用 `hasSameSchema`**。上游的调用者（`DataDB`、`InstructionDB`、`CodeManager`）校验的是刚解码出来的记录，那些记录由 schema 的 `newField()` 生成，精确类必然相等。
- 本 fork 新增的 `NativeTableStorage` / `DBRecordCodec` / 三个行 codec 把同一个函数当成了"调用方构造的记录"的写前门。此时"精确类"就从"安全的一致性检查"变成了"过严的准入"。
- 所以正确动作是**放宽兼容类型判定**（让"实参类型可被 schema 声明类型接受"通过，真正的类型错配仍拒绝），**而不是**改 adapter 的字段类型——后者会把设计内用法改掉，还要重证编码等价（§3.2）。

---

## 3. 修法选择

### 3.1 采用 (a)：放宽 `hasSameSchema` 的列兼容判定

改动只在 [DBRecord.hasSameSchema(Schema)](file:///workspace/ghidra-me708rx6/Ghidra/Framework/DB/src/main/java/db/DBRecord.java#L140-L174)：

```java
private static boolean acceptsColumnValue(Field declared, Field value) {
	return declared.getFieldType() == value.getFieldType() &&
		declared.getClass().isAssignableFrom(value.getClass());
}
```

为什么是**两个条件**、而且方向是 `declared.isAssignableFrom(value)`：

1. **类型码必须相同**：`FixedField extends BinaryField`，`FixedField10` 的类型码是 `0x07`（固定 10 字节、写时**没有**长度前缀），`BinaryField` 是 `0x05`（有长度前缀）。只写 `value instanceof BinaryField` 会把这个"同族不同编码"的值放进来，随后按 `BinaryField` 解析 → 数据错乱。所以 `(a)` 的"兼容类型"必须带上类型码相等，这是"放宽但不放空"的关键。
2. **方向不能反**：声明 `BinaryCodedField`、记录里放 `BinaryField` 时，读侧会按声明类型强转成 coded 再去解 `getLongArray()`，必须拒绝。`declared.isAssignableFrom(value.getClass())` 正好表达"读侧的任何上转/强转都安全"。
3. **落点在 `DBRecord`**：`NativeTableStorage.put`、`DBRecordCodec.encode`、`NativeCodeRowCodec`、`NativeDataTypeRowCodec`、`NativeDataTypeLeafRowCodec` 全部复用这一处。只改 facade 等于把 `DBRecord schema mismatch` 换成 codec 的同类异常。
4. **没有改 `Field.isSameType`**：它还被主键校验（`DBRecord.java:47`、`:147`）、索引键/值配对（`IndexField.java:151`、`:247-253`，`LegacyIndexField.java:54`）、`AddressRangeMapDB` 的建表一致性（`:984`）以及 Boolean/Byte 拒绝（`Field.java:566`）使用。全局放宽会削弱这些与写路径无关的精确性检查。
5. **没有改 `hasSameSchema(DBRecord otherRec)`**：产品代码里没有调用点（只有定义），写路径也不用它；保持"两条记录逐列同类"的旧语义，避免扩大变更面。

### 3.2 为什么不选 (b)：让 adapter 写 `BinaryField`

- **要重证字节等价，代价是把编码逻辑复制一份**：`new BinaryCodedField(long[])` 的布局是 `[coded 数据类型标签 LONG_ARRAY=5][null 标志][8×N 大端 long]`（`BinaryCodedField.java:184-198` + `BinaryDataBuffer`；注意这个首字节是 coded 数据类型，不是 DB 的字段类型码）。改成 `BinaryField(byte[])` 就得在 adapter 里手工复刻这段编码；一旦漂移，写进去的是**看起来合法但语义错误**的 `Values`，83064 行会静默损坏，而读回/升级路径仍按 coded 解码，错误不会立刻暴露。这比放宽一个谓词的风险高得多。
- **只改 V6.add 会与同族写入分叉**：`RelocationDBAdapterV2.add`（`:98`）与 v6 升级路径（`RelocationDBAdapter.java:139-140`）都用 coded 编码；只让 V6 写"普通 BinaryField"，新写行与历史行/升级行的构造方式就不一致。
- **治标不治本**：`FileBytesAdapterV0`（`:41-43` 声明 `BinaryField`，`:106-107` 写 `BinaryCodedField`）和 `ObjectStorageAdapterDB`（`:101-311` 多处）是同一模式。FileBytes 正在 A13 W2 的下沉范围内，一旦这些表走原生写，同一个 `IOException` 会再次出现。改 `hasSameSchema` 一次覆盖全部；改 adapter 只覆盖一处。
- **语义上也不该让调用方迁就门禁**：见 §1 的两条佐证（`setField` 只比类型码、`BinaryCodedField` 的类注释）。

---

## 4. 改动清单

| 文件 | 行数 | 说明 |
|---|---|---|
| `Ghidra/Framework/DB/src/main/java/db/DBRecord.java` | +24/-1 | `hasSameSchema(Schema)` 的列判定改为 `acceptsColumnValue`（类型码相同 + 声明类可接收实参类），补 javadoc；主键/列数判定不变 |
| `Ghidra/Framework/DB/src/test/java/db/NativeTableStorageTest.java` | +102/-0 | 新增 `CODED_TABLE_SCHEMA`/`CODED_RECORD_SCHEMA`（两个实例，复现重开路径）与两个原生用例 |

`git diff --stat 2d755dab..HEAD`：**2 files changed, 126 insertions(+), 1 deletion(-)**。

核心 diff：

```java
 		Field[] otherFields = otherSchema.getFields();
 		for (int i = 0; i < fieldValues.length; i++) {
-			if (!fieldValues[i].isSameType(otherFields[i])) {
+			if (!acceptsColumnValue(otherFields[i], fieldValues[i])) {
 				return false;
 			}
 		}
 		return true;
 	}
 
+	private static boolean acceptsColumnValue(Field declared, Field value) {
+		return declared.getFieldType() == value.getFieldType() &&
+			declared.getClass().isAssignableFrom(value.getClass());
+	}
```

没有改 `Field.java`、`Table.java`、`NativeTableStorage.java`、`RelocationDBAdapter*`、任何 Rust/头文件/`.so`。

---

## 5. 回归测试

两个用例都在 [NativeTableStorageTest.java](file:///workspace/ghidra-me708rx6/Ghidra/Framework/DB/src/test/java/db/NativeTableStorageTest.java#L221-L289)，使用与 `Relocations` 同形的 schema（`LongField` 主键 + `IntField` + `BinaryField` 列）。

**为什么要两个 schema 实例**：表侧用 `CODED_TABLE_SCHEMA`、记录侧用 `CODED_RECORD_SCHEMA`（编码布局相同、对象不同）。`hasSameSchema` 对"同一个实例"直接短路返回 true，如果用同一个实例，修复前的代码也会通过，用例就是假绿；用两个实例才让逐列比较真正执行，等价于重开时 `parseSchema` 重建 schema 的那条路径——修复前 `testPutAcceptsCodedValueInDeclaredBinaryColumn` 的第一条断言就红（`hasSameSchema` 返回 false），修复后全绿。

1. **`testPutAcceptsCodedValueInDeclaredBinaryColumn`**
   - 构造 `new BinaryCodedField(long[] { 0x1122334455667788, -2, 0, Long.MIN_VALUE })`，`setField` 进 `BinaryField` 列；
   - 先断言 `record.hasSameSchema(CODED_TABLE_SCHEMA)` 为 true（这一条在修复前为 false，即本缺陷）；
   - `NativeTableStorage.put` 必须插入成功（修复前这里抛 `IOException: DBRecord schema mismatch`）；
   - `get` 回读：payload 与写入的 `getBinaryData()` **逐字节相等**，`new BinaryCodedField((BinaryField) 回读值).getLongArray()` 与原 `long[]` 相等（覆盖真实读路径的包装方式）。
2. **`testPutStillRejectsDifferentEncodingInBinaryColumn`**
   - 用 `FixedField10` 列（`FixedField → BinaryField`，但类型码 0x07）构造记录，喂给 `BinaryField` 列的原生表；
   - 断言 `hasSameSchema` 为 `false`、`put` 抛 `DBRecord schema mismatch`、且表里没有该行。
   - 这条专门证明"放宽没变成空壳"：如果判定退化成 `instanceof BinaryField`，这个用例会红。

运行命令（需 test-table-engine 的 DLL）：

```bash
# 1) 测试引擎
cd native/ghidra-native
cargo build --release --features test-table-engine --target-dir target-l1table

# 2) 原生表用例（这两个新用例在这里）
./gradlew :DB:test --tests 'db.NativeTableStorageTest' \
  -I docs/programdb/tools/native-table.init.gradle --console=plain

# 3) 默认 DB 套件（无原生 DLL 时这两个用例按 Assume 跳过，不得出现失败）
./gradlew :DB:test --console=plain
```

**现状说明**：本沙箱没有 JDK/Gradle/链接器，以上 Java 编译与单测**未执行**（§7）。另外，仓库现有 4 个 PR workflow 里没有跑 `:DB:test` 的作业（`base-tests` 只跑指定 Base 类，`mem-regression` 只跑 `ghidra.program.database.mem.*`），这两个用例需要由 CI/父任务用上面的命令显式跑一次，不能假设现有门禁会自动覆盖。

---

## 6. 约束核对

| 约束 | 状态 |
|---|---|
| 不动 Java 表路径行为 | ✅ `Table.java` 零 diff；Java 写路径本来就不校验，语义不变 |
| 不动 ABI | ✅ `native/`、导出头文件、`.so`、`GN_ABI_VERSION` 零 diff（本次没有 Rust 改动，也不需要重建 `.so`） |
| 不动开关默认 | ✅ 未改任何 `System.getProperty` 默认值；缺陷只在 `ghidra.db.nativeTable.*` 打开时出现 |
| 门禁 `unexempted` 保持 857 | ✅ 静态确定：现行 857 的口径见 `docs/programdb/tools/c2-gate/README.md:30`（DA225，36 文件）。`check-thin-shell.ps1` 的扫描集合是 mem 包目录 + 3 个桥接文件（+ `Table.java` 仅 R8），**不包含** `DBRecord.java`/`NativeTableStorageTest.java`（`evidence/gate-scan-set.txt` 有逐文件判定）；新增的 `acceptsColumnValue` 是 `private static`，没有新增 public/protected 符号。⚠️ 没有 `pwsh`，门禁本身未执行（§7） |
| 文件边界 | ✅ 只碰 DB 模块的 1 个主代码 + 1 个测试；未碰 Rust 文件、未碰另一名工程师的写入侧文件 |
| 不 force / 不快照覆盖 / 不改全局配置 | ✅ 本地分支提交，提交时用 `-c user.name/-c user.email` 临时指定身份 |

---

## 7. 未验证事项（如实标注）

- **Java 编译**：沙箱无 JDK（`javac`/`java` 均不存在），故未编译。改动已按现有调用点逐行复核：`Field.getFieldType()` 是包内可见方法（`Field.java:342`），`DBRecord` 同包可直接调用；测试里的 `BinaryCodedField(BinaryField)`、`FixedField10(byte[])`、`TableStorage.PutResult.inserted`、`storage.has()` 都是现有测试已在用的 API。
- **单测**：未执行，交 CI（命令见 §5）。
- **`.so` 构建**：无 Rust 改动，未构建、也不需要。
- **门禁**：无 `pwsh`，未执行；`unexempted 857` 是**静态论证**（扫描集合不含改动文件），不是实测数字。请 CI 跑一次 `check-thin-shell.ps1 -Mode Ratchet` 复核。

---

## 8. 复现与合并建议

```bash
git checkout 2d755dab7e7b26994807c943357f08a442b13344
git am schema-mismatch.patch          # 或先 git bundle verify / fetch
#   bundle 需要基线对象：git bundle verify schema-mismatch.bundle
```

- 合并 allowlist（按文件）：`Ghidra/Framework/DB/src/main/java/db/DBRecord.java`、`Ghidra/Framework/DB/src/test/java/db/NativeTableStorageTest.java`。
- 回滚：revert `ef9b9aed` 即回到"原生写拒绝子类"的旧行为（缺陷复现）。

## 9. 证据文件

- `evidence/chain.txt`：故障链逐点的源码摘录（含行号）。
- `evidence/upstream-compare.txt`：固定 sha 的上游文件、逐字节相同结论、上游 adapter 写入片段、本地 V6 与上游的 diff（仅计数器）。
- `evidence/test-commands.txt`：本报告 §5 的命令副本。
