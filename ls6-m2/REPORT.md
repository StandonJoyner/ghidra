# `LS-6` `M2` 产品接线（范围 D1：两张 `symbolID` 主表）交付报告

- 交付基线：`master` `738d37ff043a90a8badd562ea9f9fb74b3e31dda`
- 交付形态：**产品代码 patch**（开关接线 + 计数器 + 一个接线单测 + 一处设计订正注），无工具层、无 DA 条目。
- 本环境无 JDK/Gradle/Rust，**未编译、未跑测试、未跑 CI**；只做静态校验（Java 括号/字符串扫描 + API 签名逐条对照仓库源码 + 补丁往返字节比对）。

---

## 1 交付物

| 文件 | 字节 | sha256 |
|---|---:|---|
| `ls6-m2-product-wiring.patch` | **27,091** | `3b67b0503ecfd5260a71ba2a670e4ca65aee6b5df733f5bf1e8fa11dd1f41ad2` |
| `REPORT.md`（本文件） | 见 `SHA256SUMS.txt` | 见 `SHA256SUMS.txt` |

目录：`/trae/shared/agv2_71d9804228987618ad97e6bef34805d1fdb15ef9/ls6-m2/`

## 2 `git apply --check` 原文（在**精确** `738d37ff` 干净工作树上）

验证方式：`git worktree add --detach /tmp/ls6m2-base 738d37ff`（该树 `git status --porcelain` 为 0 行），再执行
`git apply --check -v ls6-m2-product-wiring.patch`；执行后已 `git worktree remove`，主仓未被切走。

```
$ git -C /tmp/ls6m2-base rev-parse HEAD
738d37ff043a90a8badd562ea9f9fb74b3e31dda
$ git -C /tmp/ls6m2-base status --porcelain | wc -l
0
$ git -C /tmp/ls6m2-base apply --check -v ls6-m2-product-wiring.patch
正在检查补丁 Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/function/FunctionAdapterV3.java...
正在检查补丁 Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/function/FunctionManagerDB.java...
正在检查补丁 Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/function/FunctionNativeRowSwitch.java...
正在检查补丁 Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/function/ThunkFunctionAdapterV0.java...
正在检查补丁 Ghidra/Framework/SoftwareModeling/src/test/java/ghidra/program/database/function/FunctionNativeRowWiringTest.java...
正在检查补丁 docs/programdb/design/l2-slice-function-design.md...
$ echo $?
0
```

**往返字节比对**（补丁保真度）：在该树上 `git apply` 后再与工作树逐文件 `cmp`，六个文件全部 `SAME`。

## 3 改动文件与行数

| 文件 | 增 | 删 |
|---|---:|---:|
| `Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/function/FunctionNativeRowSwitch.java` | 129 | 9 |
| `Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/function/FunctionAdapterV3.java` | 48 | 4 |
| `Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/function/ThunkFunctionAdapterV0.java` | 56 | 5 |
| `Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/function/FunctionManagerDB.java` | 19 | 0 |
| `Ghidra/Framework/SoftwareModeling/src/test/java/ghidra/program/database/function/FunctionNativeRowWiringTest.java`（新增 262 行） | 262 | 0 |
| `docs/programdb/design/l2-slice-function-design.md` | 5 | 0 |
| **合计 6 文件** | **519** | **18** |

未改 ABI：`native/` 零改动，`GN_ABI_VERSION` 仍为 `0x0001_0006`；未改 `.gbf` 布局、schema、列序、列型；
未改任何开关默认（`nativeFunctionRowCodec` 仍默认 `false`，全局三开关与 `nativeL2IndexRow` 默认未动）。

## 4 接线点清单（开关 → 方法）

门控统一为 `FunctionNativeRowSwitch.isEnabled()`；**不引入 `forSchema` 分类器**（D6），因为每个适配器本身就是域边界，无需"精确认表"。

| 开关/计数 | 接到的方法（行） | 计数时机 |
|---|---|---|
| `rowWrites` | `FunctionAdapterV3.createFunctionRecord`（`:150`）→ `putRecordCounted`（`:115`） | `table.putRecord` **返回后** |
| `rowWrites` | `FunctionAdapterV3.updateFunctionRecord`（`:142`）→ `putRecordCounted` | 同上 |
| `rowWrites` | `ThunkFunctionAdapterV0.createThunkRecord`（`:118`）→ `putRecordCounted`（`:134`） | 同上 |
| `rowWrites` | `ThunkFunctionAdapterV0.updateThunkRecord`（`:113`）→ `putRecordCounted` | 同上 |
| `writeRefused` | 上述四个写点的 `catch (IOException)` | 抛前先记账，**随后原样 rethrow** |
| `deleteRefused` | `FunctionAdapterV3.removeFunctionRecord`（`:90`） | `table.deleteRecord` 抛 `IOException` 时记账并 rethrow |
| `deleteRefused` | `ThunkFunctionAdapterV0.removeThunkRecord`（`:97`） | 同上 |
| `rowReads` | `FunctionAdapterV3.iterateFunctionRecords`（`:165`） | `table.iterator()` 建成后 |
| `rowReads` | `ThunkFunctionAdapterV0.iterateThunkRecords()`（`:65`） | 同上 |
| `rowReads` + `nativeDecodes`/`javaDecodes` | `ThunkFunctionAdapterV0.iterateThunkRecords(long)`（`:76`） | 建成后计数；解码侧按 `NativeIndexFieldIterator.isEnabled()` 分流（`Thunk Functions#0` 是 `0x33`，在内核支持族内） |
| 六项汇总 | `FunctionManagerDB.nativeRowWiringCounts()`（`:370`，`public static`，**不在任何接口上**、无产品调用点） | 证据钩子，供 `M2` 写腿脚本打印 `WIRING-COUNTS` |
| 单测 | `FunctionNativeRowWiringTest`（新增，5 例） | 开关关全零、开关开写读计数、成功删除不计数、解码分流、开开关不改行数据 |

**未接（按 D1/D6）**：`FunctionTagAdapterV0`、`FunctionTagMappingAdapterV0`（标签两表）；`FunctionNativeRowSwitch.forSchema`（独立小单）。

## 5 计数口径（按 D2/D3/D5 + DA230）

- 六项固定集合：`rowWrites` / `rowReads` / `nativeDecodes` / `javaDecodes` / `writeRefused` / `deleteRefused`；
  `countersText()` 输出一行确定序 `key=value`。
- **成功删除没有计数项**：集合是六项，删除只计「被拒」侧；单测 `testSuccessfulDeleteMovesNoCounter` 断言这一点，避免把删除伪装成写。
- **全表扫只进 `rowReads`**：`table.iterator()` 的行由 `db.NativeTableStorage` 服务，本模块没有公开判定，
  故**不猜测**进 `nativeDecodes`/`javaDecodes`（避免虚构数字）；解码分流只在 `Thunk Functions#0` 这条索引读上成立。
- **`fallbackWarnings` 只读、不并入**：它是 `db.NativeIndexFieldIterator` 的全局量；本 patch 不新增跨模块访问器、不按域归因、不写 0。
- **拒绝记账的异常面（本单明确的解释）**：只捕获 `IOException`——它是 `Table.putRecord`/`deleteRecord` 的声明拒绝通道
  （DA228 §二 的 schema 拒写即走此通道）；运行期异常照旧上抛且**不计入** `writeRefused`/`deleteRefused`，
  以免把程序缺陷伪装成"存储拒绝"。两类拒绝互不折抵。
- **回退语义**：开关关 → 走与改动前**逐语句相同**的原调用（`table.putRecord` / `table.deleteRecord` / `table.iterator`），
  不吞异常、不改变可见行为；开关开的写被拒 → 先记账再原样抛出，调用方看到的异常与开关无关。

## 6 文字冲突处理（以 DA230 §一.1 为准，已落字）

`docs/programdb/design/l2-slice-function-design.md` §3.5 追加一条订正注（+5 行，正文其余一字未动）：

> **订正（2026-12-22，`M2` 准入裁定）**：上一句的 `fallbackWarnings=0` **只对 native 腿成立**。按 `DA230` §一.1，
> java 腿没有 `NativeIndexFieldIterator`，其 `fallbackWarnings=0` 是结构性空真值，**不作证据、不算失败**；
> `M2` 报告按此口径复述，不把 java 腿的 0 当断言。正文其余不动；`maintenanceWrites`/`fallbackWarnings`
> 仍属 `db` 层全局量，**只读、不按域归因、不互相折抵**。

本报告在此复述同一口径：**java 腿 `fallbackWarnings=0` 是结构性空真值，不作证据、不算失败；`M2` 的
`fallbackWarnings=0` 断言只在 native 腿成立，且判据前置是 native 腿 `rowWrites>0`。**

## 7 六条裁定落实对照

| 裁定 | 状态 | 落点 |
|---|---|---|
| D1 只接两张 `symbolID` 主表 | **已落** | `FunctionAdapterV3` + `ThunkFunctionAdapterV0`；标签两适配器零改动 |
| D2 接线点与计数集 | **已落** | 见 §4；六项在 `FunctionNativeRowSwitch`，`FunctionNativeRowWiringTest` 覆盖 |
| D3 出口判据三条式 | **未随本 patch**（判据属证据轮） | 本 patch 提供 `nativeRowWiringCounts()` 与拒绝计数，使三条判据可被执行 |
| D4 写腿构造（`ls6-m2/` 脚本、不用 `saveAs`） | **未随本 patch**（工具层单元） | 约束已记录，见 §8 |
| D5 `writeRefused`/`deleteRefused` 并列不合并 | **已落** | 两个独立 `AtomicLong`，与 `fallbackWarnings` 无耦合；未照抄「本域无 delete 调用面」 |
| D6 `forSchema` 不随 `M2` | **已遵守** | 代码中无 `forSchema`；适配器直接 `isEnabled()` 门控；已在类注释登记「独立小单」 |
| 文字冲突 → DA230 为准 | **已落** | §6 |

## 8 未随本 patch（明确不做，避免夹带）

1. **`D3` 出口证据**：两语料两腿 digest、`#0` 行数相等、四次 `dbdump --verify`——属证据轮，需语料与 `dbdump`。
2. **`D4` 写腿脚本**：`docs/programdb/tools/ls6-m2/` 尚未创建。裁定已记录为约束：复用 `FunctionPayload.java` 形态、
   **不用** `DBHandle.saveAs`、每腿独立工程副本 + 可写趟末落盘（DA230 §六 偏差 1）、脚本不得混入 `ls6-m1/`。
   本单不写工具，理由：工具的价值取决于可跑，静态盲写会在 CI 首次运行才暴露结构错误；且 `M1-A` 先例本就产品/工具分单。
3. **DA 条目**：六条裁定尚未落 `decision-log`（本 patch 不含 docs 台账改动，除 §3.5 订正注）。
4. **标签两表接线**：按 D1 另开单。

## 9 静态校验结果

| 校验 | 方法 | 结果 |
|---|---|---|
| Java 括号/字符串平衡（5 个 Java 文件） | 自写状态机扫描（跳过 `//`、`/* */`、字符串、字符字面量），配对 `{}`/`()`/`[]` | **全部 OK**，无未闭合、无错配 |
| 写点是否全部过闸 | `grep table.putRecord\|table.deleteRecord` 两适配器 | 每文件仅 4 处，**全部**在 `putRecordCounted`/`removeRecord` 的门控分支内 |
| API 签名对照 | 逐条对照仓库源码：`Table.putRecord(DBRecord) throws IOException`（`Table.java:1521`）、`Table.deleteRecord(long) throws IOException` 返回 `boolean`（`:1786`）、`Table.iterator() throws IOException`（`:2721`）、`Table.indexIterator(int,Field,Field,boolean)`（`:2455`）、`NativeIndexFieldIterator.isEnabled()` 公开静态（`:78`）、`DBHandle.getNativeBufferMgrHandle()`（`:402`）、`ProgramDB(String,Language,CompilerSpec,Object) throws IOException`（`:250`）、`Program.getGlobalNamespace()`（`Program.java:563`）、`FunctionManager.createFunction/createThunkFunction`（`FunctionManager.java:100`/`:119`）、`FunctionDB.getID()` 公开（`:596`）、`FunctionManagerDB.getFunctionAdapter()` 包私有（`:129`）、`FunctionManagerDB.getThunkFunctionIds(long)`（`:1234`） | **全部一致**；`assertArrayEquals(long[],long[])` 在仓库他处已有用例（`NativeAddressMapTest.java:147`） |
| 补丁保真度 | 干净树 apply 后 `cmp` 六文件 | **SAME ×6** |
| `bash -n` | 本 patch 不含脚本 | 不适用 |
| 编译/测试/CI | 无 JDK/Gradle | **未跑**（按委托） |

## 10 环境披露（必须说明）

- 工作区仓库 HEAD 现为 `e9bf5456 feat: update workspace`，该提交由**环境自动提交**产生，内容仅为上一轮缺口报告
  `ls6-m2/REPORT.md` 与 `ls6-m2/SHA256SUMS.txt`（`git show --stat` 可核），**不是本单所为**；本单的代码改动仍在工作树未提交状态。
- 因此 `git apply --check` 特意在**精确 `738d37ff`** 的独立 worktree 上验证（§2），而非在已前进的 HEAD 上。
- 主仓分支仍为 `refs/heads/trae/agent-09f297d9344d99b8`，未切分支、未 commit、未 push；临时 worktree 已移除。
