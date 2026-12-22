# LS-7（references）M2 产品接线

> **基线**：`master` @ `3f41875f73bb03ce411a51ced04532b724e37e47`（工作树只有本单 5 个文件改动，未提交、未建分支、未建 PR、未跑 CI）。
> **唯一口径来源**：`docs/programdb/design/l2-slice-references-design.md` §4.4（:334–503）。本单逐条照做，未加判据、未扩计数格、未改 §4.4 已定的字段名与 token。
> 前置：PR #75（§4.4 补口径）、PR #76（`ReferenceNativeRowSwitch` 七格 + DA234）、PR #77（M1.1 负键探针，`orphan=0`）均已在基线内。

## 0 结论摘要

| # | 项 | 结果 |
|---:|---|---|
| 1 | 七格接线 | **已落**：`rowWrites`/`rowDeletes`/`rowReads`/`nativeDecodes`/`javaDecodes`/`writeRefused`/`deleteRefused` 全部有产品调用点（W1–W9 + `#0` 读面） |
| 2 | 计数时序 | `rowWrites`/`rowDeletes` 只在 `putRecord`/`deleteRecord` **返回之后**计；拒绝只捕 `IOException`，计后原样 `throw e`；运行期异常上抛、不入计数 |
| 3 | 拒绝口径 | 常量取自骨架（`REFUSE_STORAGE_IO="storage-io"`、`REFUSE_NULL_SENTINEL_NO_DYNTABLE="null-sentinel-no-dyntable"`），日志 `REFUSE reason=<token>` 由产品打印；`invariants.txt`/stage 日志落盘属取证脚本（本单不改 M1 工具） |
| 4 | NULL 语义 | native 写路径**不碰** `Ref Data`：NULL 原样写出；主行 NULL 无对应动态表时显式拒绝 + `writeRefused` + 抛 `IOException` |
| 5 | 动态表名 | 不写死：名字由 `BigRefListV0.tableName(key,isFrom)` 用**精确前缀常量** + `Long.toHexString(key)` 位模式生成；全文件无 `key >= 0` 判据 |
| 6 | `#0` 分流 | 索引读走 `nativeDecodes`/`javaDecodes`；`maintenanceWrites`/`fallbackWarnings` 未新增、未写 0 |
| 7 | `forSchema` | **未碰**（本类里本就不存在分类器，照 LS-6 D6 另单） |
| 8 | 默认值 | 仍为 `false`；关时每个调用点都是原调用（先判 `isEnabled()` 再原样执行） |
| 9 | 单测 | 已补 9 个用例；**无 JDK，未编译、未运行**（仅 javalang 语法解析 + 括号/宽度/`git diff --check` 静态自检，见 §6） |
| 10 | `git apply --check` | 干净 `3f41875f` 导出树上**通过**（exit 0），且实应用后 5 个文件与本工作树逐字节相同（§1.2） |

## 1 交付物与校验值

### 1.1 文件

| 文件 | 字节 | sha256 |
|---|---:|---|
| `01-ls7-m2-wiring.patch` | 38484 | `30f3374fca4dbb36266a9d180b76b92eb9f98eefd1a1262fbfe7e389bd809ad8` |
| `REPORT.md` | 见 `SHA256SUMS.txt` | 见 `SHA256SUMS.txt` |

（`SHA256SUMS.txt` 覆盖本目录三个文件；本报告不内嵌自身哈希，避免写入后自我失效——同 §7.1 口径。）

### 1.2 `git apply --check` 原文（干净 `3f41875f` 导出树，`/tmp/ls7verify`）

```
正在检查补丁 Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/references/BigRefListV0.java...
正在检查补丁 Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/references/FromAdapterV0.java...
正在检查补丁 Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/references/ReferenceNativeRowSwitch.java...
正在检查补丁 Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/references/ToAdapterV1.java...
正在检查补丁 Ghidra/Framework/SoftwareModeling/src/test/java/ghidra/program/database/references/ReferenceNativeRowWiringTest.java...
check_exit=0
```

树来源：`git archive 3f41875f73bb03ce411a51ced04532b724e37e47 | tar -x -C /tmp/ls7verify`（无 `.git`，非仓库目录，`git apply --check` 独立校验）。
追加验证：在同一导出树上 `git apply` 实应用后，5 个文件与本工作树 `cmp` **逐字节相同**（5/5 `same`）。

### 1.3 改动文件与行数（产品/测试分开）

| 分类 | 文件 | +/− |
|---|---|---:|
| 产品 | `.../references/BigRefListV0.java` | +144 / −11 |
| 产品 | `.../references/FromAdapterV0.java` | +83 / −3 |
| 产品 | `.../references/ToAdapterV1.java` | +83 / −3 |
| 产品 | `.../references/ReferenceNativeRowSwitch.java` | +11 / −9（**仅类 javadoc**，无代码/接口/语义改动） |
| **产品小计** | 4 文件 | **+321 / −26** |
| 测试 | `.../src/test/.../references/ReferenceNativeRowWiringTest.java` | +324 / −30 |
| **测试小计** | 1 文件 | **+324 / −30** |
| **合计** | 5 文件 | **+645 / −56** |

改后文件 sha256（工作树即补丁应用结果）：

| 文件 | sha256 | 行数 |
|---|---|---:|
| `BigRefListV0.java` | `5450510401181d6d01e422791b82e0f3708c2cafbe974ee19bdfcd383b74da5a` | 663 |
| `FromAdapterV0.java` | `cd07e9378d1772d760a78eaa07604a464723aafe461536895365e0b637f1d960` | 203 |
| `ToAdapterV1.java` | `7d87f958f190188edce12061d9fb573b3f3002072bed18e5cf125e8defb809e1` | 288 |
| `ReferenceNativeRowSwitch.java` | `8e18455272953ddacebaf22e554453f675a30267e986b80e8f76c7d73af0c8a2` | 229 |
| `ReferenceNativeRowWiringTest.java` | `84146153f06e22dc77ce735bb6ff8376740443031b6d46e3c754ae5eb9108631` | 554 |

## 2 接线清单（逐条对 §4.4.3 W1–W9 与 §4.4.2 读面）

| # | 写面（§4.4.3） | 落点 | 改动 | 计数 |
|---|---|---|---|---|
| W1 | 小列表（FROM）写 | `FromAdapterV0.createRecord` / `putRecord` | 两者都改走私有 `putRowRecord` | `rowWrites` / `writeRefused` |
| W2 | 小列表（FROM）删 | `FromAdapterV0.removeRecord` | 改走 `deleteRowRecord` | `rowDeletes` / `deleteRefused` |
| W3 | 小列表（TO）写 | `ToAdapterV1.createRecord` / `putRecord` | 同 W1（`putRowRecord`） | 同 W1 |
| W4 | 小列表（TO）删 | `ToAdapterV1.removeRecord` | 同 W2（`deleteRowRecord`） | 同 W2 |
| W5 | 大列表追加 | `BigRefListV0.appendRef` | `table.putRecord` → `putRefRecord` | `rowWrites`（含 `Address` 列索引维护，不另计） |
| W6 | 大列表删单行 | `BigRefListV0.removeRef` | `table.deleteRecord(id)` → `deleteRefRecord(id)` | `rowDeletes` |
| W7 | 大列表清空 | `BigRefListV0.removeAll` | 拆出 `deleteAllRows()` + `deleteDynamicTable()` | `rowDeletes`（**只记行删**）；`deleteTable` 只作拒绝通道 |
| W8 | 小列表行体更新 | `RefListV0.updateRecord` | **未加代码**：经 `adapter.putRecord` 天然落 W1/W3 | 同上（不自设编排层计数器） |
| W9 | 小列表清空 | `RefListV0.removeAll` | **未加代码**：经 `adapter.removeRecord` 天然落 W2/W4 | 同上 |

W8/W9 不另加代码的理由：§4.4.2 明写 `ReferenceDBManager.delete`/`removeReference`「**不另设编排层计数器**」；W8/W9 的落盘动作就是 W1/W3 与 W2/W4 的适配器调用，再计一次即重复计数。回写主行（`BigRefListV0.updateRecord`）同理，按 W1/W3 计。

| 读面（§4.4.2） | 落点 | 计数 |
|---|---|---|
| `#0` 索引读 | `BigRefListV0.getRef(Address,int)` 的 `table.findRecords(addrField, ADDRESS_COL)` | `rowReads` +1，并 `recordIndexDecode(NativeIndexFieldIterator.isEnabled())` 分流 |
| 全表扫描 | `BigRefListV0.getRefs()` | `rowReads` +1，**不进** decode 桶 |

`deleteRefused` 单列，未并入 `writeRefused`（§4.4.5：本域有 7 处 delete/remove 调用面）。

## 3 计数模型（写死给 manifest 用）

开关开时，一次操作对七格的增量（`N/A` 指 java 腿结构性 0，照 §4.4.1 记 `N/A` 不记 `0`）：

| 操作 | rowWrites | rowDeletes | rowReads | native/javaDecodes |
|---|---:|---:|---:|---|
| 新增一条内存引用（from 与 to 各一新列表） | +2（W1+W3） | 0 | 0 | 0 |
| `delete(ref)`（两侧列表各删到空） | 0 | +2（W2+W4） | 0 | 0 |
| 大列表 `appendRef` | +2（W5 + 主行 W1/W3） | 0 | 0 | 0 |
| 大列表 `removeRef`（删后仍非空） | +1（主行计数回写） | +1（W6） | 0 | 0 |
| 大列表 `removeRef`（删到空） | 0 | +2（W6 + 主行 W2/W4；W7 的 `deleteAll` 此时删 0 行，**不计**） | 0 | 0 |
| 大列表 `removeAll`（表非空） | +1（主行计数回写，若有） | +2（W7 `deleteAll` 一次 + 主行） | 0 | 0 |
| 小列表 `removeAll`（W9） | 0 | +1（主行） | 0 | 0 |
| `BigRefListV0.getRef(...)` | 0 | 0 | +1 | +1（按索引流开关分桶） |
| `BigRefListV0.getRefs()` | 0 | 0 | +1 | 0 |

`rowDeletes` 的两条细则（须与 manifest 对齐，均写进代码注释）：

1. **只记真删掉的行**：`Table.deleteRecord` 返回 `false`（行本就不存在）不计；`deleteAll` 用调用前的 `getRecordCount()` 判，删 0 行不计——这正是 §4.4.3「避免同一次清空重复计数」。
2. **毁表不计行删**（`deleteTable` 属「建/毁表留 Java」，§2.4 选 A）；但它的 `IOException` 仍按「存储调用次数」计 `deleteRefused`（§4.4.3 尾注）。

TO 侧 `removeRef` 非末行可能触发 `findHighestRefLevel` → 其内部走 `getRefs()`，会额外 +1 `rowReads`；这是「全表扫描计 rowReads」的直接后果，属预期，manifest 若要精确对齐请按此计入。

## 4 拒绝通道

- **常量**：只有 `ReferenceNativeRowSwitch.REFUSE_STORAGE_IO = "storage-io"` 与 `REFUSE_NULL_SENTINEL_NO_DYNTABLE = "null-sentinel-no-dyntable"`（取值集合 = §4.4.5 定名集合，产品侧不散落裸字符串）。
- **捕获面**：只 `catch (IOException)`；命中即 `recordWriteRefused(...)`/`recordDeleteRefused(...)` 后 `throw e`（原对象、不包装、不转返回值）。`NullPointerException`/`IllegalStateException`/`IllegalArgumentException`/`ClassCastException` 等运行期异常**不捕获**，直接上抛、不入计数。
- **日志**：拒绝时打印一行 `REFUSE reason=<token>`（由骨架的 `printRefusal` 统一输出到 stdout，写/删共用一个格式）。
- **`invariants.txt` 与 stage 日志**：本单只保证**产品侧产出该行**；两处落盘是 M2 取证脚本的义务（owner 2026-12-22 裁定，§4.4.5），而 M2 取证脚本不在本单范围，且 `docs/programdb/tools/ls7-m1/*` 按边界**不得修改**（该脚本目前把探针 stdout 直接写 `invariants.txt`，见 `run-ls7-references-pair.sh:160-165`，M2 脚本可沿用同一收口）。**这一点接线层只给一半，如实标注。**

## 5 `Ref Data` 的 NULL 语义与动态表名

- **透传**：`putRowRecord` 只做「是否有配对表」的判定，从不 `setBinaryData`、从不把 `null` 换成 `new byte[0]`；NULL 由 `table.putRecord` 原样落盘。单测 `testNullRefDataIsPassedThroughNotTreatedAsEmpty` 直接读主行断言 `binary == null`。
- **配对检查（§4.4.6）**：主行 `Ref Data == null` 且 `handle.getTable(tableName(key,isFrom)) == null` ⇒ `writeRefused` + `REFUSE_NULL_SENTINEL_NO_DYNTABLE` + `throw new IOException("Ref Data is NULL but the paired table <name> does not exist")`。检查发生在 `table.putRecord` **之前**，因此拒绝时不留半行。
- **名字来源（§4.4.7/§4.4.8）**：`BigRefListV0.tableName(long key, boolean isFrom)` = 精确前缀常量（`"FromBigRefList_"` / `"BigRefList_"`）+ `Long.toHexString(key)`。负键天然是 16 位 `f` 位模式（`-2` → `fffffffffffffffe`），**无** `key >= 0`、**无** `parseUnsignedLong`、**无**长度/前导零推断；`contains("BigRefList")` 之类宽松匹配在代码与新增注释里都不存在（只有注释在说「不要这么写」）。
- **`#0` 兄弟**：产品接线**不做表名分类**，`#0` 由 `createTable(name, BIG_REFS_SCHEMA, new int[]{ADDRESS_COL})` 在库内生成、由取证侧按「主表名 + 精确 `#0` 后缀」识别；本单不触碰该规则。

## 6 单测

`ReferenceNativeRowWiringTest`（同包，沿用原骨架形态；计数是进程级，全部用 delta）：

| 用例 | 覆盖要求 |
|---|---|
| `testSwitchDefaultsOffAndLeavesEveryCounterUntouched` | 默认关 / 七格不动（骨架保留） |
| `testSwitchOnCountsEveryCell` | 七格逐格 +1；两 token 共用一个 `writeRefused`（骨架保留） |
| `testSuccessfulDeleteMovesRowDeletesOnly` | 成功删除只进 `rowDeletes`（骨架保留） |
| `testSwitchOffLeavesTheWiredCallSitesInert` | **新增**：关时跑小列表增删 + 大列表追加/删除，七格零增量 |
| `testSwitchOnCountsSmallListWritesAndDeletes` | **新增**：开时 +2 写 / +2 删，删不入 `deleteRefused` |
| `testBigListAppendCountsRowWritesAndClearCountsRowDeletes` | **新增**：W5 +2；W6 +1；删到空 +2（W7 删 0 行不重复计） |
| `testIndexDecodeSplitFollowsTheIndexStreamSwitch` | **新增**：`#0` 读按 `nativeL2IndexRow` 分桶；全表扫描只动 `rowReads` |
| `testBothRefusalTokensCountOnceInWriteRefused` | **新增**：两个 token 各记一次 `writeRefused`；`deleteRefused` 单列 |
| `testNullSentinelWithoutDynamicTableIsRefused` | **新增**：FROM/TO 两侧 NULL 无配对表 ⇒ 记一次 + 抛 `IOException` + 不留行 |
| `testNegativeKeyWithItsTableIsNotAnOrphan` | **新增**：`-2` 名字等于 `FromBigRefList_fffffffffffffffe`；有表即不判孤儿、正常计 `rowWrites` |
| `testNullRefDataIsPassedThroughNotTreatedAsEmpty` | **新增**：主行 `Ref Data` 落盘仍为 `null`，`count=1`，配对表存在 |
| `testEnablingTheSwitchChangesNoRowData` | **改**：同一内容「开时写」与「关时写」的主行文本逐字节相同；原「无产品调用点」断言（骨架期的空真值）改为「已接线，写会 +2」 |

**未运行**：本执行环境无 JDK（`java`/`javac` 均 `command not found`，`/usr/lib/jvm` 不存在），`gradle :SoftwareModeling:test` 无法启动。故：

- **没有**编译证据、**没有**测试通过证据，本报告不声称单测 PASS；
- 已做的替代静态自检：5 个文件 `javalang` 语法解析全部 `OK`（仅语法，不含类型解析）；括号/圆括号增量均为 0（去注释去字符串后）；新增行无 >100 列；`git diff --check` 干净（exit 0）。
- 类型层面的人工核对见 §7 的 API 对照表，但**不能替代 `javac`**。

## 7 Java 结构自检与 API 对照

### 7.1 结构

| 文件 | `{}` 差 | `()` 差 | javalang | >100 列新增行 |
|---|---:|---:|---|---:|
| `BigRefListV0.java` | 0 | 0 | OK（31 方法） | 0（唯一的 102 列行 `:106` 是基线原有） |
| `FromAdapterV0.java` | 0 | 0 | OK（14 方法） | 0 |
| `ToAdapterV1.java` | 0 | 0 | OK（15 方法） | 0 |
| `ReferenceNativeRowSwitch.java` | 0 | 0 | OK（16 方法） | 0 |
| `ReferenceNativeRowWiringTest.java` | 0 | 0 | OK（23 方法） | 0 |

### 7.2 API 对照（新增调用 → 声明处，基线行号）

| 新调用 | 声明 | 基线位置 |
|---|---|---|
| `Table.putRecord(DBRecord)` | `public void putRecord(DBRecord) throws IOException` | `db/Table.java:1542` |
| `Table.deleteRecord(long)` / `(Field)` | `throws IOException`，返回 `boolean` | `db/Table.java:1807` / `:2001` |
| `Table.deleteAll()` | `throws IOException` | `db/Table.java:926` |
| `Table.findRecords(Field,int)` | 返回 `Field[]`（非迭代器，故改为先取数组再计数） | `db/Table.java:2329` |
| `Table.getRecordCount()` / `getName()` | `int` / `String` | `db/Table.java:1016` / `:998` |
| `DBHandle.getTable(String)` | `Table`（可能 `null`） | `db/DBHandle.java:1177` |
| `DBHandle.deleteTable(String)` | `throws IOException` | `db/DBHandle.java:1264` |
| `DBHandle.createTable(String,Schema,int[])` | `throws IOException`（测试造负键表用） | `db/DBHandle.java:1215` |
| `DBRecord.getBinaryData(int)` / `getKey()` | `byte[]`（NULL 返回 `null`） / `long` | `db/DBRecord.java:414` / `:96` |
| `NativeIndexFieldIterator.isEnabled()` | `public static boolean` | `db/NativeIndexFieldIterator.java:78` |
| `ReferenceNativeRowSwitch.recordRowWrite/recordRowDelete/recordRowRead/recordIndexDecode/recordWriteRefused/recordDeleteRefused` + 两个 `REFUSE_*` 常量 | 骨架既有，**签名/语义未改** | `ReferenceNativeRowSwitch.java:45-186` |
| `ReferenceDBManager.nativeRowWiringCounts()` | 骨架既有 `public static`，**本单未改** | `ReferenceDBManager.java:118` |

## 8 自检：判据 4 + 5 + 6 由什么保证

先给结论：**4 有一半、5 有一半、6 完全给不了**——全部如实说，不硬凑。

| 判据 | 接线层给什么 | 接线层给不了什么 |
|---:|---|---|
| **4 内核接收**（`nativeDecodes > 0`） | 给**计数器**：`BigRefListV0.getRef` 每次索引读必 +1 `rowReads`，并按 `NativeIndexFieldIterator.isEnabled()` 决定进 `nativeDecodes` 还是 `javaDecodes`，所以「有没有向内核要过索引流」是可观测、可复现的 | 给不了「内核**真的服务了**」。真正的内核侧活体信号是 `db.NativeIndexFieldIterator` 的 `servedRows`，package-private，§4.4.2 已裁定**不新增跨模块访问器**。故 `nativeDecodes>0` 只证明「请求侧发生了」，是否真解码要另看 `dbdump --verify` 与内核计数（M3/取证侧）。**这是设计接受的代理口径，不是接线补齐的** |
| **5 计数匹配 manifest** | 给**确定的口径**：§3 的计数模型表（每操作对七格的增量）+ 「计数发生在存储调用返回之后」+ 「只记真删掉的行」，manifest 可以按此写期望值并逐项比对 | 给不了判定本身：**本单没有 manifest、没有跑腿**；`rowWrites == 期望` 只能在 M2 取证执行时成立，接线层只能保证「同一操作每次都产出同一个数」 |
| **6 写后逐表 count == manifest** | 给**写路径不打折**：不重建表、不重编号、不把 NULL 归一成空列表、不吞拒绝（否则 count 会假性对齐） | **完全给不了**。逐表 `count` 必须由取证脚本（`dbdump --list` 枚举 → 写后读回）与 manifest 比对；本单既不产 manifest 也不跑库 |

判据 7（`fallbackWarnings=0`）本域**只读** DA230 全局实测值：接线层既没有该计数器、也不写 0（七格里无此格）。

## 9 边界确认（明确未动）

- ABI `0x0001_0006`：**未动**（无 `native/` 改动、无导出变更、无 `GN_ABI_VERSION`）。
- `.gbf` 布局 / schema 版本 / 列序 / 列类型：**未动**（`BIG_REFS_SCHEMA`、`FROM_REFS_SCHEMA`、`TO_REFS_SCHEMA` 原样，仅把前者与 `ADDRESS_COL` 的可见性由 `private` 放宽到包内，供单测用同一份 schema 造负键表）。
- `reloc/**`：**未动**。
- M1/M1.1 工具与已关账判据（`docs/programdb/tools/ls7-m1/**`、`ReferencesInvariantProbe`、DA231 结论）：**未动**。
- `forSchema`：**未碰**（本类无分类器；分类器另单，照 LS-6 D6）。
- 开关默认值：仍 `false`（`isEnabled()` 的 `System.getProperty(..., "false")` 原样）。
- `maintenanceWrites` / `fallbackWarnings`：未新增、未按域归因、未写 0。

## 10 风险与留给下一单的事

1. **`storage-io` 拒绝无法在单测里注入**：本环境既无 JDK，也没有故障注入缝（`Table` 的 `putRecord/deleteRecord` 不提供可替换的失败点；`db.checkTransaction()` 抛的是运行期异常，不是 `IOException`）。单测覆盖了「token → 计数」与「null-sentinel 经真实产品路径拒绝后原样抛出」，`storage-io` 的 `catch → 计数 → rethrow` 目前**只有代码审阅**证据（与 LS-6/LS-8 同状态）。若要补，建议另立「存储故障注入缝」单，不在本单扩范围。
2. **W7 的 `rowDeletes` 粒度已在代码注释与本报告 §3 写死**（`deleteAll` 一次+仅当删到行），manifest 必须按同一口径写，否则判据 5 会假性不符。
3. **TO 侧 `removeRef` 的隐性读**（`findHighestRefLevel` → `getRefs()` → +1 `rowReads`）已注明，写 manifest 时不要按「只有 getRef 才计读」来算。
4. **java 腿七格一律记 `N/A`**（§4.4.1），本单不产腿数据；M2 取证脚本不得把 java 腿的 `0` 当 PASS 依据。
5. **未跑** `:DB:test` / `:SoftwareModeling:test`（无 JDK），基线钉死步骤（§7.2）留给有 JDK 的执行环境。
