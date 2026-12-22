# LS-6 M3 加项修复：负载确定化 + 非退化锚点 skip 名单

- 基线：`b9b65c0ea186a5bba3318823c04e81a4904a1824`（master，干净工作树）
- 范围：只改两处**取证工具**，产品代码 / ABI / `.gbf` 布局 / 开关默认**零改动**
- 停点：只交 patch，不建 PR、不跑 CI；真库与 JUnit 交 CI 执行
- 归因结论照 `ls6-m3-lendiff/REPORT.md`，本文不重新论证

---

## 0. 结论（对应归因报告）

`Composite Data Types#8` 是零列索引表（`fields=`、`rows=27`、`key=0x33 = IndexField(Long,Long)` 定长 16 B），
两腿行体都为空体；工具里的 `lenDiff` 计的是「单边键」而不是字节数，所以 `lenDiff=2` = **恰好一行的索引键被替换**。
`#3`（Category 索引）`lenDiff=0` ⇒ 主键和 Category 两腿相同，变的是列 8 `Source Data Type ID`；
列 8 在掩码窗口 `[n-32,n-8)` 内。变因是 M2 写腿负载新建 `LS6M2-RET` 时走
`UniversalIdGenerator.nextID()`（**每个 JVM 随机**）。这是「掩码字段经由索引键泄漏」，每次必现；
与 `maxKey` / `alloc_put_key` 无关（同 run 的 `Memory Blocks` / `Sub Memory Blocks` 掩码全绿）。

本次两处改动正是切断这条泄漏，并修掉非退化脚本在不传基线时的假红。

---

## 1. 改动一：`docs/programdb/tools/ls6-m2/FunctionWritePayload.java`

### 1.1 改了什么

- 删除 `new StructureDataType("LS6M2-RET", 16)`，**不再新建任何 datatype**。
- 16 字节返回值改为**程序里已经存在的既有类型**，由新增的
  `existingSixteenByteType(DataTypeManager)` 选出：
  - 候选 = `getAllDataTypes(list)` 中 `getLength() == 16` 且 `getUniversalID() != null` 的类型；
  - 排序确定：`Structure`(0) → `Union`(1) → 其他 `Composite`(2) → 其余(3)，再按 `getPathName()`，最后按 UnID；
  - 两腿都是同一份 import 的副本，候选集合与 UnID 相同，排序规则相同 ⇒ 选到同一个类型。
- 选不到时**报缺口**：写 `PAYLOAD returnType GAP reason=no-preexisting-16-byte-type`，
  manifest 写 `RESULT: FAIL`，再抛 `IllegalStateException`；**不退回新建**。

### 1.2 manifest 新增行（同为 `PAYLOAD` 行，进跨腿 `payload-only` 比对）

```
PAYLOAD returnType func=<hex> type=existing name=<类型名> length=16
PAYLOAD returnTypeUnid name=<类型名> unid=<16 位十六进制> path=<类型路径> origin=pre-existing
```

`returnTypeUnid` 同时给出**类型名与 UnID**。两腿 manifest 的该行逐字节相同，
即 `payload-diff-<tag>.txt` 为空 ⇒ 同一类型名同 UnID。该类型在负载前就已存在于源工程副本中，
其 UnID 是创建该类型时写入 `Composite Data Types` 行的持久值（不是负载时生成的），
因此两腿必然相同。实际类型名/UnID 以 CI 两腿 manifest 为准，本文不预填、不杜撰。

### 1.3 为什么不用 builtin

`BuiltIn.getUniversalID()` 固定返回 `null`（`Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/model/data/BuiltIn.java:104-106`），
builtin 无法承载「名称 + UnID」证据。因此候选限定为**有真实 UnID 的既有 DB 类型**；
这比「builtin 两腿相同」更强，也满足「选不到就报缺口」的约束。

### 1.4 npp 侧「确有 16 字节既有类型」的可复核读数

`docs/programdb/evidence/ls5a-spine-digest/20261213-m3/legA-baseline/notepad++/raw-composite-java.txt`
的 26 行 `Composite Data Types` 行体可解出：`IMAGE_RESOURCE_DIRECTORY` = 16 B、
`IMAGE_RESOURCE_DATA_ENTRY` = 16 B。
按上述排序，npp 若类型集合与这份读数同形，首个是 `IMAGE_RESOURCE_DATA_ENTRY`。
这是**负载前源数据的证据**，不是本次 run 的读数；node 的实际选择只能由 CI manifest 给出。
若某语料确实没有 16 字节既有类型，脚本会以 GAP 明确失败——这是要求的「报缺口」，不是静默降级。

---

## 2. 改动二：`docs/programdb/tools/ls6-m3/run-ls6-m3-nondegradation.sh`

### 2.1 不传 `BASELINE_JSON`（锚点路径）

- 仍用固定锚点 `:DB:test 643/0/0/30`、`:SoftwareModeling:test 1205/0/0/3`；
- 同时使用**内置已知 skip 名单**：DB 30 条、SM 3 条（不含 `SignatureClusterProductWiringDiffTest#productWiringLegsAndNoJvmReadAgree`）。
  名单逐字取自 **run `51050294492` 记录的基线** artifact `17546610150` 的
  `nondegradation-baseline.json`（本沙箱复核：该文件 2 868 B，
  sha256 `5fde78d91b222d5aeb45c6582759a51ea98ad82db1cd582e139904f956724107`）；
  该基线里 SM 第 4 条 skip 正是 `ALLOWED_EXTRA_SKIP` 那一条，故不重复列入 3 条名单。
- 日志与报告都显式打印用的哪套名单：
  - 日志：`LS6-M3-NONDEG: skip 名单=锚点内置名单（DB 30 / SM 3；run 51050294492 记录的基线）`
  - 报告：`- skip 名单：锚点数字 + 内置已知 skip 名单（DB 30 / SM 3；run 51050294492 基线）`
- 一致性守卫：内置名单条数必须等于锚点 `skipped`，否则直接 `ERROR` 并建议改用 `BASELINE_JSON`
  （避免锚点被覆盖后静默按错名单判）。

### 2.2 传 `BASELINE_JSON`（基线路径）

- 行为不变：从基线读 `failureSet` / `skippedSet` / 计数，按基线判；
- 日志与报告打印 `skip 名单=基线文件 <path>`。

### 2.3 判据没有放宽

- `new/gone` 仍必须为 0（代码未改）；
- `failures == 0`、`errors == 0`、`tests >= anchor`、`skipped <= anchor + allowed_skips` 全部保留；
- 多出来的 skip 只有 `SignatureClusterProductWiringDiffTest#productWiringLegsAndNoJvmReadAgree` 允许
  （通过既有 `ALLOWED_EXTRA_SKIP` / `is_allowed()` 判定）；
- 锚点路径下「skip 总数相同但换了名字」仍会红（见 §5 冒烟 `count-same-other-name`），说明这不是按数字放行。

---

## 3. 改动文件与行数

| 文件 | 增/删（`git diff --numstat`） | 改后行数 |
|---|---|---|
| `docs/programdb/tools/ls6-m2/FunctionWritePayload.java` | +77 / -11 | 358 |
| `docs/programdb/tools/ls6-m3/run-ls6-m3-nondegradation.sh` | +69 / -1 | 296 |

合计：**2 files changed, 146 insertions(+), 12 deletions(-)**。

改后文件 sha256（与干净 b9b65c0e 应用 patch 后的副本逐字节相同）：

| 文件 | 字节 | sha256 |
|---|---|---|
| `docs/programdb/tools/ls6-m2/FunctionWritePayload.java` | 15 184 | `01af5de4dce3bde268ff9af625f12836ee3aaed37a59660a8f6450ee30a600bd` |
| `docs/programdb/tools/ls6-m3/run-ls6-m3-nondegradation.sh` | 13 890 | `66e6b2bed424bac943fa4030048e6d9a2cdc3ef4d68eab0600468b1997a08a8d` |

---

## 4. Patch 与 `git apply --check`

Patch：`ls6-m3-fix.patch`（相对 `b9b65c0e`，由 `git diff --binary` 生成）。

在干净 worktree（`/tmp/ls6clean`，detached at `b9b65c0e`）上执行：

```
$ LC_ALL=C git apply --check ls6-m3-fix.patch
（无输出）
exit=0

$ LC_ALL=C git apply --check --verbose ls6-m3-fix.patch
Checking patch docs/programdb/tools/ls6-m2/FunctionWritePayload.java...
Checking patch docs/programdb/tools/ls6-m3/run-ls6-m3-nondegradation.sh...
exit=0
```

随后在同一干净副本 `git apply` 成功（`git status --short` 只显示这两个 `M` 文件），
其两个文件 sha256 与上表一致；`bash -n` 与内嵌 Python `ast.parse` 均通过（见 §5）。

---

## 5. 本沙箱验证（无 JDK / 无真库 / 无 JUnit）

### 5.1 `bash -n` 与内嵌 Python

```
$ bash -n docs/programdb/tools/ls6-m3/run-ls6-m3-nondegradation.sh
bash -n OK   (exit 0)

$ python3 - <<'PY'   # 抽出两个 <<'PY' heredoc 逐个 ast.parse
heredocs: 2
ast ok 0 48 lines
ast ok 1 139 lines
PY
```

### 5.2 Java 括号平衡

对 `FunctionWritePayload.java` 去掉注释与字符串/字符字面量后逐字符配平：

```
state=code unclosed=[] balanced=True
stray StructureDataType: False
```

### 5.3 Java API 对照（全部在仓库源码中找到签名）

| 用法 | 证据 |
|---|---|
| `DataTypeManager.getAllDataTypes(List<DataType>)` | `Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/model/data/DataTypeManager.java:161` |
| `DataType.getName()` / `getPathName()` / `getLength()` / `getUniversalID()` | 同目录 `DataType.java:191 / :200 / :253 / :614` |
| `UniversalID.getValue()` | `Ghidra/Framework/Generic/src/main/java/ghidra/util/UniversalID.java:25` |
| `Function.setReturnType(DataType, SourceType)` | `Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/model/listing/Function.java:188` |
| `Program.getDataTypeManager()`（返回 `ProgramBasedDataTypeManager extends DataTypeManager`） | `Program.java:128`、`ProgramBasedDataTypeManager.java:29` |
| `Structure extends Composite` / `Union extends Composite` | `Structure.java:31` / `Union.java:25` |
| `BuiltIn.getUniversalID()` 返回 `null` | `BuiltIn.java:104-106` |

### 5.4 桩件冒烟（只冒烟脚本分支，不碰真库）

桩件：假 `gradlew`（exit 0）、空 init gradle 文件、按真实基线生成的 JUnit XML（643/30、1210/4）。
每行是一次独立调用，退出码即脚本退出码：

| # | 场景 | 名单路径 | 期望 | 实测 |
|---|---|---|---|---|
| 1 | 不传基线；DB 30 条已知 skip，SM 3 条已知 + 允许的 signature | 锚点内置名单 | 0 | **0** |
| 2 | 不传基线；DB 多 1 条未知 skip（31） | 锚点内置名单 | 1 | **1** |
| 3 | 不传基线；DB skip 总数不变（30）但换掉 1 个名字 | 锚点内置名单 | 1 | **1** |
| 4 | 不传基线；DB 新增 1 个 failure | 锚点内置名单 | 1 | **1** |
| 5 | 不传基线；SM 多 1 条未知 skip（5） | 锚点内置名单 | 1 | **1** |
| 6 | 传基线；与基线完全一致 | 基线文件 | 0 | **0** |
| 7 | 传基线；基线的 failure 在实测中消失（`gone=1`） | 基线文件 | 1 | **1** |
| 8 | 传基线；SM 多 1 条基线外未知 skip | 基线文件 | 1 | **1** |
| 9 | `RECORD=1` | — | 0 | **0**（写入 baseline） |
| 10 | 传不存在的 `BASELINE_JSON` | 基线文件 | 3 | **3**（env-gap） |
| 11 | 缺 `INIT_TABLE` | — | 3 | **3**（env-gap） |
| 12 | 不传基线且 `DB_ANCHOR=643/0/0/29`（名单 30 ≠ 锚点 29） | 锚点内置名单 | 1 | **1**（显式 ERROR） |

场景 1 的报告片段（证明允许的 signature skip 被计入且只允许这一条）：

```
| :DB:test | 643 / 0 / 0 / 30 | 643/0/0/30 | 0 / 0 |
| :DB:test 判定 | PASS | | |
| :SoftwareModeling:test | 1210 / 0 / 0 / 4 | 1205/0/0/3 | 0 / 0 |
| :SoftwareModeling:test 判定 | PASS | | |
| :SoftwareModeling:test 额外 skip | ...SignatureClusterProductWiringDiffTest#productWiringLegsAndNoJvmReadAgree | | |
RESULT: PASS
```

场景 3 的判定（总数相同仍红）：

```
| :DB:test 判定 | FAIL: unexpected skips: db.NativeAddressMapTest#brandNewSkip | | |
```

### 5.5 没有跑、也不声称跑过的东西

- 没有 JDK 25 / Gradle / `analyzeHeadless` / `dbdump` / 两语料 `.gbf`，**未编译、未跑真库、未跑 JUnit**；
  Java 侧只做了括号配平与 API 源码对照，不声称 `javac` 通过。
- `FunctionWritePayload` 在真实语料上选中的类型名/UnID、以及 `full-db-mask-<tag>.txt` 是否转
  `MASKED-IDENTICAL`，以 CI 的 `pair` + `nondegradation` 两个 job 为准。

---

## 6. 残余与风险（如实登记）

1. **node 的 16 字节类型存在性**：npp 有负载前 raw 行证据；node 在本沙箱无法复核。
   若 node 源工程没有「16 字节且有 UnID」的既有类型，脚本按设计 GAP 失败（fatal），
   不会退回新建，也不会静默跳过该负载用例。
2. **选中的是真实结构而非合成空结构**：仍为 16 字节结构返回，`Return Storage` 仍由返回类型驱动；
   若最高优先级候选恰为 union/typedef（只会在没有 16 字节 structure 时发生），列语义不变，
   但「结构」字样需以 manifest 的 `type=existing name=...` 为准。
3. **非退化锚点名单绑定了 run `51050294492`**：测试名若上游改名，不传基线的路径会显式红；
   这是有意的「不放宽」，届时用 `RECORD=1` 重录基线或传 `BASELINE_JSON`。
4. **README 未改**：`ls6-m2/README.md` 仍写「返回值（void/struct）」「16 字节结构各一例」，
   与改后行为一致（规则优先选 Structure），故不夹带文档改动。

---

## 7. 交付物

| 路径 | 字节 | sha256 |
|---|---|---|
| `/trae/shared/agv2_71d9804228987618ad97e6bef34805d1fdb15ef9/ls6-m3-fix/ls6-m3-fix.patch` | 14 073 | `c28da6d8770d45ac445ad419d23983f3f08296261d3f98de2041e8b311f077f8` |
| `/trae/shared/agv2_71d9804228987618ad97e6bef34805d1fdb15ef9/ls6-m3-fix/REPORT.md` | 见 `SHA256SUMS.txt` | 见 `SHA256SUMS.txt` |
| `/trae/shared/agv2_71d9804228987618ad97e6bef34805d1fdb15ef9/ls6-m3-fix/SHA256SUMS.txt` | — | — |

工作区预览副本（与上表逐字节相同）：
`/workspace/ghidra-eohbk7pe/ls6-m3-fix/`。
