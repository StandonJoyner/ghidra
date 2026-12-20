# DBK-1「24/24 绿」复核报告（只读）

- 基线：`master` `d9fa33dc8e28c991a66fe6742ee549070385d804`
- 日期：2026-12-20
- 边界：只读。未改产品代码、未改测试、未改文档、未动任何开关默认、未提交。
- 环境：**无 JDK / Gradle / 链接器**，本轮未跑 `:DB:test`。按任务约定停在环境门槛，交可直接跑的 CI workflow 规格。

---

## 结论（只回答两件事）

### 1. 这 24 例现在是否全绿？

**记录口径：是；本轮实测：未跑，不能给 PASS/FAIL/SKIP。**

- DA220（`d0665be6`，CI run `50551039309`，head `861bbfcc`）记录：
  - `:DB:test` **641/0/0/30**；
  - 失败集 `gone=46`、`new=0`；
  - DB 的 30 条 skip 是既有跳过，不是失败。
- 46 条基线失败集恰好是：`DBFixedKeyIndexedTableTest=22` + `DBIndexedTableTest=22` + `DBFixedKeySparseIndexedTableTest=1` + `NativeCodeRowCodecTest=1`。两份 failure 文件都是 46 行，逐行一致。
- 本报告下面 22 例逐例出现在该 46 条集合中；`gone=46` 表示这 22 例全部消失（转绿）。
- 另外 2 例（`testEmptyLongKeyIterator`、`testRecordIteratorExtents`）从未出现在失败集。
- `DBIndexedTableTest` 共 24 个 `@Test`，类内无 `@Ignore`、无 `Assume/assumeTrue`；DA220 的 skip 总数仍是 30，不存在“失败改 skip”凑绿。
- 所以在 **DA220 记录口径下，24/24 可逐例判绿**：22 例“gone” + 2 例从未红。

但这不是本轮实测：
- 当前 HEAD `d9fa33dc` 未复跑；
- 本仓库是 shallow / 单提交快照（`git rev-list --count HEAD=1`、`shallow=true`），无法用 `git diff d0665be6..HEAD` 证明代码未变；
- 因此“当前 HEAD 全绿”只能标为**继承 DA220 记录**，不能签字为本轮实测。

### 2. `IndexField(Binary, …)` 的原生能力是否仍然缺？

**仍然缺；“绿”靠 Java 回退，不是靠原生实现。**

- `key_shape(0x35)` 已返回 `Var { pk_len: Some(8) }`，DA201 字面终态的前半已满足；
- 但 `KeyOrder::for_key_type` 没有 `0x35`，落到 `unsigned()`；二进制索引键的比较序（尤其尾部 signed long 主键）仍不对；
- `compare_var_keys` 对值部分仍调用 `compare_string_values`（UTF-16 字符串序），不是 `BinaryField.compareTo` 的逐字节 unsigned 序；
- `NativeIndexFieldIterator.isRoutableKeyType(0x35)` 返回 `false`；
- `FieldIndexTable.refusesUnmappedKeyOrder()` 记 `key_order_unmapped` 后返回 `true`，四个原生入口在**碰内核之前**返回 `null`，由 Java B-tree 作答。

因此：DBK-1 的解除条件（只写“24/24 绿”）按字面已满足；但终态“Var-key family 支持二进制键”**未满足**。这也意味着：即使 24/24 绿，`IndexField(Binary, …)` 的原生读能力仍不能算落地。

---

## 1. 24 例清单与重建依据

### 1.1 记录在哪

- **DBK-1 唯一正式记录**：`docs/programdb/decision-log-da153-slices.md:772-789`（DA201）。
- **DA165 没有 DBK-1 记录**：`docs/programdb/decision-log-da120-152-slices.md:1440` 是 `LS-5a M3 取证关账`，全文件无 `DBK` 字样；DBK 只出现在 `decision-log-da153-slices.md`、`decision-log.md`、`STAGE-INDEX.md`。
- 若你指的是 46 条残项台账，那是 **DA205**：`decision-log-da153-slices.md:871-894`，其中 `DBIndexedTableTest=22`。

### 1.2 重建依据（不是按名字猜）

1. **现行测试树**：`Ghidra/Framework/DB/src/test/java/db/DBIndexedTableTest.java` 有 24 个 `@Test`，无 `@Ignore`、无 `Assume`。
2. **历史实际运行 XML**：`docs/programdb/evidence/l1-btree/g6/dbtest-correctness-regression/native-results/TEST-db.DBIndexedTableTest.xml` 的 `<testcase>` 恰好 24 个，且与现行 24 个方法名集合完全相等。
3. **22 例失败名单（三份独立落盘、逐例同名）**：
   - `docs/programdb/evidence/rust-core/ls1/d8/logs/post-d8-dbindexedtable-failing-cases.txt`（22 行）
   - `docs/programdb/evidence/rust-core/m5/db-full/failures-baseline-827c7dcc.txt`（`DBIndexedTableTest#` 22 行）
   - `docs/programdb/evidence/rust-core/m5/db-full/failures-r2-final.txt`（`DBIndexedTableTest#` 22 行）
4. **24 − 22 的补集**恰为两例：`testEmptyLongKeyIterator`、`testRecordIteratorExtents`；与 DA201 §三“两例通过原因未逐例核对”点名的两例一致。

> 说明：DA201 只给了“22 例名单文件”，没有给 24 例全名单；24 例全名单是由上述 XML/测试树补集重建的。**不是按方法名猜**。

### 1.3 逐例表

| # | 方法 | 行 | schema | DA201/D8 | DA220 推导 | 本轮实测 | 依据 |
|---:|---|---:|---|---|---|---|---|
| 1 | `testEmptyLongKeyIterator` | 173 | `ALL_TYPES` | PASS | PASS | NOT_RUN(no JDK/Gradle) | 不在 22 例失败集；:174 建 0 条记录，无索引行可读 |
| 2 | `testFindRecordsSmallVLR` | 211 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 在 DA201/D8 与 M5 两份 22 例失败集中同名；DA220 记 gone=46/new=0，逐例消失 |
| 3 | `testFindRecordsBigVLR` | 216 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |
| 4 | `testFindStoredRecordsSmallVLR` | 221 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |
| 5 | `testFindStoredRecordsEmptyVLR` | 226 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |
| 6 | `testFindStoredRecordsNullVLR` | 231 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |
| 7 | `testFindStoredRecordsBigVLR` | 236 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |
| 8 | `testRandomRecordIterator` | 1092 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |
| 9 | `testForwardRecordIterator` | 1097 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |
| 10 | `testBackwardRecordIterator` | 1102 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |
| 11 | `testStoredRandomRecordIterator` | 1107 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |
| 12 | `testStoredForwardRecordIterator` | 1112 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |
| 13 | `testStoredBackwardRecordIterator` | 1117 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |
| 14 | `testRandomUpdateRecordIterator` | 1122 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |
| 15 | `testForwardUpdateRecordIterator` | 1127 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |
| 16 | `testBackwardUpdateRecordIterator` | 1132 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |
| 17 | `testStoredUpdateRandomRecordIterator` | 1137 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |
| 18 | `testStoredUpdateForwardRecordIterator` | 1142 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |
| 19 | `testStoredUpdateBackwardRecordIterator` | 1147 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |
| 20 | `testRandomRecordIteratorUndoRedo` | 1152 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |
| 21 | `testRecordIteratorExtents` | 1157 | `SINGLE_SHORT` | PASS | PASS | NOT_RUN(no JDK/Gradle) | 不在 22 例失败集；:1160 用 SINGLE_SHORT，索引键 0x31 可路由 |
| 22 | `testRecordIteratorDelete` | 1201 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 在 DA201/D8 与 M5 两份 22 例失败集中同名；DA220 记 gone=46/new=0，逐例消失 |
| 23 | `testIndexFieldIteratorDelete` | 1211 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |
| 24 | `testConsistencyAndIndexRebuild` | 1221 | `ALL_TYPES` | FAIL | PASS | NOT_RUN(no JDK/Gradle) | 同上 |

机器可读版本：[`24-cases.tsv`](24-cases.tsv)。

---

## 2. 为什么 22 例会碰 `0x35`

- `DBTestUtils.ALL_TYPES = 10`（`DBTestUtils.java:44`）。
- 字段：Boolean, Byte, Int, Short, Long, String, Binary, Fixed10（`:61-62`）。
- 索引列：`{2,3,4,5,6,7}` = Int, Short, Long, String, Binary, Fixed10（`:65-67`）。
- `createLongKeyTable(..., createIndex=true)` 调 `getAllowedIndexColumns`（`:143-148`）；`Field.canIndex` 排除 Boolean/Byte（`Field.java:559-567`），所以索引列正好含 Binary。
- 索引键类型 = `(primary<<4)|indexed`（`IndexField.java:270-280`）；Long 主键 + Binary 索引 = **`0x35`**。
- 22 例都用 `ALL_TYPES`：`DBIndexedTableTest.java:154, 875/878, 901/904, 943/946, 995/998, 1093-1153, 1202/1205, 1212/1215, 1223`。
- 两例例外：
  - `testEmptyLongKeyIterator`：`:174` 建 0 条记录，没有索引行可读；
  - `testRecordIteratorExtents`：`:1160` 用 `SINGLE_SHORT`，索引键 `0x31`，可路由。

---

## 3. 本轮实测状态（为什么不给 PASS/FAIL/SKIP）

环境探测见 [`env-probe.txt`](env-probe.txt)：

- `java` / `javac` / `jshell` / `gradle` / `mvn` 全部 `NOT FOUND`；
- `JAVA_HOME` 未设置，`/usr/lib/jvm` 不存在；
- `./gradlew --version` 直接报 `JAVA_HOME is not set and no 'java' command could be found`（exit 1）；
- `cc` / `gcc` / `clang` / `ld` / `make` / `cmake` 全部 `NOT FOUND`；虽有 `rustc/cargo` 与 `rust-lld`，但系统缺 `crt1.o` / `crti.o` / `libc.so`，无法链接 Rust 测试二进制。

因此：**未编译 Java、未跑 `:DB:test`、未跑 `cargo test`**。报告中的 `NOT_RUN` 就是事实，不伪造任何数字。

---

## 4. `0x35` 走 Java 回退的静态证据

开关：

- `NativeIndexFieldIterator.java:57-58`：`ENABLED_PROPERTY = "ghidra.db.nativeL2IndexRow.enabled"`；
- 同文件 `:78-80`：`isEnabled()` 默认 `"true"`。

门控链：

1. `NativeIndexFieldIterator.java:113-119`：`isRoutableKeyType(byte)` 对 `0x35` 和 `0x37` 返回 `false`，对 `0x70..0x76` 返回 `false`。
2. `FieldIndexTable.java:447-453`：`refusesUnmappedKeyOrder()` 在不可路由时执行 `recordUnsupported(columnId(), "key_order_unmapped")` 并返回 `true`。
3. 四个原生入口在入口处统一调用它，返回 `null`（整段回 Java）：
   - `findPrimaryKeysNative` `:152-158`
   - `nativePrimaryKeyIterator` `:480-486`
   - `nativeSingleValueKeyIterator` `:776-785`
   - `nativeIndexIterator` `:888-894`
4. `NativeIndexFieldIterator.java:193-208`：`recordUnsupported` 只累加计数；`unsupportedBreakdown()` 输出 `REASON ...` / `COLUMN <表名>#<列> reason=...`。

已有回归用例直接钉住该语义：

- `NativeIndexRowRoutingTest.java:49-50` 明确：**门控发生在碰内核之前，本类不依赖内核 DLL**；
- `:127-157` `binaryIndexPointQueryStaysOnJava`：`unsupported +1`、`servedRows` 不增、`pointQueries` 不增、breakdown 含 `key_order_unmapped` 与 `<表>#0 reason=key_order_unmapped`；
- `:179-207` `allFourEntryPointsRefuseTheKeyOrder`：四个入口共 `+4`；
- `:297-299`：`0x37` 的 breakdown 含 `fix37routes#0 reason=key_order_unmapped`。

关键含义：**0x35 的“绿”不是内核读出来的**。`FieldIndexTable` 在打开 kernel table 之前就返回 `null`；即使 `.so` 缺失、build-id 不匹配、raw cursor 不可用，0x35 也会走同一条 Java 回退。因此，只用“24/24 绿”不能证明原生能力。

---

## 5. 原生能力为什么仍然缺

### 5.1 `key_shape` 这一半已满足

- `fieldkey.rs:96-127`：
  - `key_type == STRING || key_type == BINARY` → `Var { pk_len: None }`；
  - `indexed == STRING || indexed == BINARY` → `Var { pk_len: Some(primary_length) }`。
- `fieldkey.rs:305-316` 的单测 `key_shape_maps_every_supported_key_byte` 明确断言：
  - `key_shape(0x35) == Ok(KeyShape::Var { pk_len: Some(8) })`。
- 这是 Rust 单测源码；本沙箱无链接器，**未执行**，只作静态引用。

### 5.2 `KeyOrder` 没有 `0x35`（核心缺口）

- `table.rs:94-155` `KeyOrder::for_key_type` 只列：
  `0x00, 0x03, 0x30, 0x31, 0x32, 0x33, 0x34|0x84, 0x36, 0x80, 0x81, 0x82`；
  没有 `0x35`，也没有 `0x37` 和 `0x70..0x76`；默认 `_ => Self::unsigned()`（`:153`）。
- 所以即使 `key_shape` 接受 `0x35`，内核会按无符号字节序比较 `[len][binary][long pk]`，尾部 signed long 主键序与 Java 不一致。

### 5.3 Var-key 比较器本身不是二进制语义

- `fieldkey.rs:266-292` `compare_var_keys` 对值部分调用 `compare_string_values`；
- `fieldkey.rs:233-260` `compare_string_values` 按 UTF-16 code unit 比较，先尝试 UTF-8 解码，解码失败才退回 bytewise；
- Java 侧 `BinaryField.compareTo`（`BinaryField.java:146-171`）是逐字节 unsigned、再比长度；
- 所以“Var-key family 支持二进制键”这一半并未实现：它复用的是 String 比较器。对合法 UTF-8 的二进制负载，UTF-16 序与逐字节序会分叉。
- `NativeIndexFieldIterator.java:91-101` 的 javadoc 也自述：Binary index values compare by `BinaryField.compareTo` on Java, bytewise on the kernel；`0x35` 没有 kernel key order，四个入口整体拒绝。

### 5.4 对 DBK-1 的直接判断

- 旁证：`decision-log-da153-slices.md:907-928`（2026-12-18 复核更正）已明确写“DA201 归因需重做”，理由正是 `key_shape` 在 `:96-127` 已支持 `0x35`、单测 `:314` 断言 `Var{Some(8)}`，与旧 `-4 unsupported key type` 归因相反。本条复核与之一致：真正缺的是 `KeyOrder` / 二进制比较，不是 `key_shape`。
- 解除条件只写“24/24 绿”：按字面满足。
- 终态“`key_shape` 返回 `Var{pk_len:Some(8)}` 且 Var-key family 支持二进制键”：只完成前半。
- 结论：**24/24 绿 = 门控回退换来的绿；`IndexField(Binary, …)` 的原生能力仍然缺。**

---

## 6. 可直接跑的 CI workflow 规格

文件：[`ci-dbk1-verify.yml`](ci-dbk1-verify.yml)（放到 `.github/workflows/dbk1-verify.yml`，`workflow_dispatch` 触发）。

### 6.1 Job 步骤

1. `actions/checkout@v4`，`ref: d9fa33dc8e28c991a66fe6742ee549070385d804`（钉死基线）。
2. `actions/setup-java@v4`：temurin，JDK 25。
3. `dtolnay/rust-toolchain@stable`。
4. `cd native/ghidra-native && CARGO_TARGET_DIR=build/rust-target cargo build --release`。
5. 把 `libghidra_native.so` 软链到 `Ghidra/Framework/DB/build/os/win_x86_64/ghidra_native.dll`（与 `base-tests.yml` / `thin-shell-gate.yml` 相同），并记录 `.so` sha256。
6. `./gradlew -I gradle/support/fetchDependencies.gradle -DhideDownloadProgress -DnoEclipse`。
7. 写 `build/dbk1/index.init.gradle`，显式 `systemProperty 'ghidra.db.nativeL2IndexRow.enabled', 'true'`，并打开测试事件输出。
8. 跑 24 例：
   ```
   ./gradlew -I docs/programdb/tools/native-mem.init.gradle \
             -I build/dbk1/index.init.gradle \
             :DB:test --tests 'db.DBIndexedTableTest' --console=plain
   ```
9. 解析 `Ghidra/Framework/DB/build/test-results/test/TEST-db.DBIndexedTableTest.xml`：
   - 断言 `tests=24, failures=0, errors=0, skipped=0`；
   - 断言 24 个 expected 方法名集合完全一致；
   - 逐例打印 `PASS/FAIL/ERROR/SKIP`（这就是“实际跑出来的逐例表”）。
10. 写并运行 `db.Dbk1BreakdownProbeTest`（源码由 workflow heredoc 生成到 `build/dbk1/probe-src`，不碰 tracked 源码）：
    - **正控**：`0x33`（`IndexField(Long,Long)`）点查必须让 `pointQueries` 增长；否则说明原生 DLL 未生效，24/24 绿是 vacuous。
    - **0x35**：`unsupportedDelta=1`、`servedRowsDelta=0`、`pointQueriesDelta=0`、`fallbackWarningsDelta=0`，breakdown 含 `REASON key_order_unmapped` 与 `dbk1bin#0 reason=key_order_unmapped`。
11. 上传 artifact：两份 JUnit XML、两份 Gradle 日志、`native.sha256`、`ghidra_native_build.properties`。

### 6.2 开关

- `ghidra.db.nativeL2IndexRow.enabled=true`（显式钉，虽然默认已 true）；
- `docs/programdb/tools/native-mem.init.gradle` 负责：
  - `ghidra.db.nativeBufferMgr.enabled=true`
  - `ghidra.db.nativeManaged.enabled=true`
  - `ghidra.db.nativeMem.enabled=true`
  - 指向 module DLL，并把其 sha256 写入 `build/resources/main/ghidra_native_build.properties`，过 build-id guard。
- 不启用 `ghidra.db.nativeTable.enabled`：0x35 的 raw-key cursor 走 buffer manager，D8/DA201 的 native 口径也是 `native-mem.init.gradle`。

### 6.3 要抓的日志行

- Gradle 测试事件：`PASSED/FAILED/SKIPPED db.DBIndexedTableTest#<method>`。
- JUnit XML：`TEST-db.DBIndexedTableTest.xml` 的 24 个 `<testcase>`（逐例状态以 XML 为准）。
- Probe：
  - `DBK1_IS_ROUTABLE_0x35=false`
  - `DBK1_POSITIVE_CONTROL_POINT_QUERIES_DELTA=<n>`（必须 ≥1）
  - `DBK1_UNSUPPORTED_DELTA=1`
  - `DBK1_SERVED_ROWS_DELTA=0`
  - `DBK1_POINT_QUERIES_DELTA=0`
  - `DBK1_FALLBACK_WARNINGS_DELTA=0`
  - `REASON key_order_unmapped count=<n>`
  - `dbk1bin#0 reason=key_order_unmapped count=<n>`

> 注意：`NativeIndexRowRoutingTest` 自己声明“不依赖内核 DLL”，所以它只能证明门控计数，不能证明原生路径活着。正控（0x33）是必须的；没有正控，24/24 绿可能是 DLL 缺失导致的整段 Java 回退。

---

## 7. 证据文件

| 文件 | 内容 |
|---|---|
| `REPORT.md` | 本报告 |
| `24-cases.tsv` | 24 例逐例表：方法、行号、schema、DA201 态、DA220 推导态、本轮实测、依据 |
| `static-evidence.txt` | 全部静态引用（文件:行号）与判断链 |
| `env-probe.txt` | 本沙箱环境探测原始输出（无 JDK/Gradle/链接器） |
| `ci-dbk1-verify.yml` | 可直接跑的 GitHub Actions workflow（含 24 例解析 + 0x35 正控/计数探针） |
| `ci-probe/Dbk1BreakdownProbeTest.java` | 探针源码（与 workflow heredoc 同内容，便于审阅） |
| `SHA256SUMS` | 上述文件（不含自身）的 sha256 |

---

## 8. 未决

1. **当前 HEAD 的 24 例逐例 PASS/FAIL/SKIP 仍缺**：本沙箱无 JDK/Gradle，必须由 CI workflow 实跑；跑完把 `24-cases.tsv` 的 `local_run` 列替换为实际值。
2. **DBK-1 终态未闭**：若要真正下沉 `IndexField(Binary, …)`，需要：
   - `KeyOrder::for_key_type` 增加 `0x35`（`var_pk: Some((8, true))` 或等价）；
   - 二进制值比较改为 `BinaryField.compareTo` 语义（逐字节 unsigned + 长度），不能复用 `compare_string_values`；
   - 增加先红后绿用例，再移除 `isRoutableKeyType` 对 `0x35` 的拒绝。
3. **台账建议**：把 DA220 的 641/0/0/30 与 `gone=46` 作为“24/24 绿”的记录证据保留；但在 DBK-1 终态补齐前，不应把“`IndexField(Binary, …)` 原生能力已落地”写进任何完成声明。
