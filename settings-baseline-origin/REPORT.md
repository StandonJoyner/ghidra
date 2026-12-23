# `LS-5d` 四表基线数字溯源（`2 / 1 / 4193 / 1` 与 `Data 45,905`）

- 基线：`master` `36cdb5b3a21739d6f80bc0b6dce0e1afc013f23e`（浅克隆，`git rev-parse --is-shallow-repository` = `true`，仓库内只有这一个提交，**无法用 `git log`/`git diff` 回溯更早的文档措辞**）。
- 性质：**纯只读**。本轮不改任何被跟踪文件、不建分支、不跑构建、不重跑 CI。
- 对照的新跑：run `51315358194` / artifact `ls5d-coverage-evidence` / npp pin 8,546,288 B / `c52c9ed2…b3cf` / `gradle_exit=0` / `PROVENANCE_OK`；实测 `Data 87,299`、`Default Settings 2`、`Default Settings#0 2`、`Default Settings Names 1`、`Instance Settings 22,254`、`Instance Settings#0 22,254`、`Instance Settings Names 1`。

---

## 0 一页结论

| # | 结论 | 证据 |
|---:|---|---|
| 1 | `2 / 1 / 4193 / 1` 只有一个源头：**2026-12-08 的一次「全分析」导入**（`-import`，无 `-noanalysis`），npp v8.9.8.1。 | `docs/programdb/evidence/l1-tables/20261208-0148-table-report-analysis/headless.log:278-279,290-291`；同目录 `command.txt:1`、`source-hashes.json:7` |
| 2 | `Data 45,905` 只有一个源头：**「`-noanalysis` 未分析基线」**导入，不是全分析。 | `docs/programdb/tools/run-l2-baseline-pair.ps1:153`；`evidence/l2-baseline/20261208-2110-npp/summary.txt:5`；`evidence/l2-mem/20261209-n8/npp-n9/tables.txt:10`；`evidence/l1-mem/20261207-m3-table-baseline/on.txt:139` |
| 3 | **同一份库里不存在「4193 + 45,905」这个组合**。4193 那一次的库，`Data` 是 **66,895**。 | 单个文件内同时出现两者：`evidence/l1-mem/20261208-symbol-row-enc/rust-list.txt:7`（`Data … rows=66895`）与 `:70`（`Instance Settings … rows=4193`）；另见 `evidence/l1-tables/20261208-0224-table-report-scale/dbdump-list.txt:7,70` |
| 4 | 仓库里**没有任何一份 `.md` 同时写下 4193 与 45905**（含 4193 的 4 份 md 都不含 45905）。这组「四表 + Data」的拼接发生在仓外（简报/artifact 报告），不在仓内文字里。 | 全仓 `*.md` 交叉检索，见 §7 |
| 5 | 语料**是同一份**：两次都是 npp **v8.9.8.1**，`notepad++.exe` 8,546,288 B / `c52c9ed2ec6d0b5b3f243b29f2124f98db56b6ba92bb42a9af2665709464b3cf`。不是 shell32，也不是别的 npp 版本。 | `0148/source-hashes.json:10-11`；`DA218`（`decision-log-da153-slices.md:1407`） |
| 6 | 判定：`2/1/4193/1` 是**一次单次全分析读数**，不是可复现基线；`45,905` 在它自己的 `-noanalysis` 口径里**是对的**。错的一步＝**跨口径拼接 + 把单次全分析读数写成定值**。新跑 `22,254 / 87,299` 与旧全分析读数差异的**具体成因：无法判定**（新 run 的参数/日志不在仓库，见 §9）。 | §6 |
| 7 | 影响面 **12 处 / 4 个文件**，**没有一处**把 4193 当判据分母；全部是「描述 / 证据引用 / 待办」。 | §7 |
| 8 | node 覆盖判据应从「等于 4193」改为「同 pin、同参数、同 build 下的**自洽**（两次导入四表 `count/keyfnv/bodyfnv` 逐字节相等）＋ `ABSENT` 记名不折 0」。 | §8 |

---

## 1 `2 / 1 / 4193 / 1` 的出处（逐项钉死）

| 项 | 值 | 证据（路径:行号） |
|---|---|---|
| 文档 | `docs/programdb/design/l2-slice-datatype-settings-design.md` §1.1 表、§2.2 证据表；`docs/programdb/decision-log-da153-slices.md` §四.5；`docs/programdb/STAGE-INDEX.md` 更新块 | `l2-slice-datatype-settings-design.md:52,170`；`decision-log-da153-slices.md:2131`；`STAGE-INDEX.md:238` |
| run | 证据目录名 `20261208-0148-table-report-analysis`；`source-hashes.json` 记 `generatedAtUtc = 2026-12-07T16:48:18Z`（与目录名差 9 小时，记录机应为 UTC+9） | `evidence/l1-tables/20261208-0148-table-report-analysis/source-hashes.json:3` |
| artifact | 仓内证据目录（**已入库**，不是只在 artifact）：`headless.log`、`tables.json`、`tables.txt`、`command.txt`、`source-hashes.json`、`analysis.md` | 同目录 `ls` |
| 语料 | npp v8.9.8.1，`C:\Program Files\Notepad++\notepad++.exe`，8,546,288 B，sha256 `C52C9ED2EC6D0B5B3F243B29F2124F98DB56B6BA92BB42A9AF2665709464B3CF` | 同上 `source-hashes.json:10-11` |
| 导入参数 | `analyzeHeadless.bat <proj> l1tables -import "C:\Program Files\Notepad++\notepad++.exe" -scriptPath … -postScript TableReport.java -deleteProject` ——**没有** `-noanalysis`、**没有** `-analysisTimeoutPerFile`、**没有** `-recursive`、**没有** `-process`、**没有** `-processor`/analyzer 过滤 | `0148/command.txt:1`；生成该命令的脚本 `docs/programdb/tools/run-l1-table-report.ps1:124-129`（`:129` 仅在 `-NoAnalysis` 时才追加 `-noanalysis`） |
| 分析确实跑完 | 日志有 `ANALYZING all memory and code`，末尾 `Post-analysis succeeded` + `Save succeeded` + `Import succeeded`，`[TBLSUM] total=62 native=57 java=5` | `0148/headless.log:123,316,318,321,322` |
| 四表读数 | `Default Settings 2`、`Default Settings Names 1`、`Instance Settings 4193`、`Instance Settings Names 1`（全 `engine=native`） | `0148/headless.log:278,279,290,291`；`0148/tables.json:340`（4193） |
| 该次 `Data` | **66,895**（不是 45,905） | `0148/headless.log:275`；`0148/tables.txt:29`；`0148/tables.json:205`；`0148/analysis.md:32` |
| 独立复现 | 2026-12-08 02:24 另一次全分析导入（head `c79493e5`，`-KeepProject`）用 `dbdump --list` 重新读出同值：`Data 66895` / `Instance Settings 4193` | `evidence/l1-tables/20261208-0224-table-report-scale/dbdump-list.txt:7,70`；`0224/analysis.md:26` |

> 附带说明：`0148` 只有**一次**全分析导入；`0224` 是**另一次**全分析导入（保留工程），两者 `Data` 行数与摘要一致（`0224/analysis.md:26` 的 `85aa053fbd02f199 / 22a384dd03190cbc` 两腿同值）。

---

## 2 `Data 45,905` 的出处（逐项钉死）

| 项 | 值 | 证据 |
|---|---|---|
| 口径 | **`-noanalysis`**（未分析基线）。脚本头明写「只 import 不分析」 | `docs/programdb/tools/run-l2-baseline-pair.ps1:1,8,153`（`:153` = `@($project,'p','-import',$corpus,'-noanalysis')`） |
| 首次出现点 | `evidence/l1-mem/20261207-m3-table-baseline/`：`TableReport` 打在 `-noanalysis` 工程上，`Data rows=45905`，同处 `Instance Settings rows=0` | 该目录 `analysis.md:11`（参数 `-import … -noanalysis -deleteProject`）、`analysis.md:49`（完整命令）；`on.txt:139`（Data 45905）、`on.txt:154`（Instance Settings 0） |
| 复现点（两腿对拍） | `evidence/l2-baseline/20261208-2110-npp/`：`Instructions count=0`、`Data count=45905`、`Comments 4399`、`Symbols 11484`、`Function Data 8351`，java/native 两腿同 | `summary.txt:4,5,6,8,9`；`digest-java.txt:10,11` |
| 复现点（`dbdump --list`） | `evidence/l2-mem/20261209-n8/npp-n9/tables.txt:9-11,16,19`：`Instructions rows=0`、`Data 45905`、`Comments 4399`、`Function Data 8351`、`Symbols 11484` | 同文件 |
| 复现点（后续多轮） | `evidence/rust-core/{g1,g2,g3,g5}/logs/dbdump-list-java-gbf.txt:16`：`Data … rows=45905`（同一 `-noanalysis` 基线库，`dbdump --list` 新命名口径把索引兄弟打成 `#0`） | 上述四个文件 |
| 被文档引用 | `design/l2-slice-index-filebytes.md:307`（「2026-12-08 的基线覆盖的是更大的表：npp `Data` 45,905 行、`Comments` 4,399 行」）；`decision-log-da064-091-l2-definition.md:806`（「npp 同一脚本 PASS（`Data` 45,905 行两腿逐字节相同）」）；`evidence/rust-core/g2/CONTRACT.md:39` | 同左 |

> 关键：`45,905` 这个数**本身没有错**，它就是 `-noanalysis` 导入下 PE loader 落下的 `Data` 行数（`Instructions=0` 为证：反汇编一行都没跑）。它被误用的地方是**被当成了 4193 那一次的 Data 伴随值**。

---

## 3 决定性证据：4193 与 66895 在同一个库里

`docs/programdb/evidence/l1-mem/20261208-symbol-row-enc/` 是对 **0224 那个全分析工程**（`proj-6cf99d0a`）跑 `dbdump` 的产物：

- `README.md:7`：`全分析 notepad++.exe 工程 build\l1-table-report\proj-6cf99d0a（l1tables）`
- `rust-list.txt:7`：`Data ver=0 root=589 key=3 fields=3 rows=66895 reader=ok`
- `rust-list.txt:70`：`Instance Settings ver=1 root=2144 key=3 fields=3,1,3,4 rows=4193 reader=ok`

⇒ **同一个文件、同一个库**，`Instance Settings = 4193` 与 `Data = 66895` 并存。`4193` 与 `45,905` 从未在同一次导入里共存。

对比同工具在同语料 `-noanalysis` 库上的读数（`evidence/l2-mem/20261209-n8/npp-n9/tables.txt:10,73`）：`Data 45905` + `Instance Settings 0`。

两张表在两种口径下的完整对照（同一语料、同一 pin）：

| 表 | `-noanalysis`（npp-n9） | 全分析（0148 / 0224） | 新跑（run `51315358194`） |
|---|---:|---:|---:|
| `Instructions` | **0** | 363,996 | （未提供） |
| `Data` | **45,905** | **66,895** | **87,299** |
| `Comments` | 4,399 | 8,348 | （未提供） |
| `Symbols` | 11,484 | 27,044 | （未提供） |
| `Function Data` | 8,351 | 9,423 | （未提供） |
| `Default Settings` | **0** | **2** | **2** |
| `Default Settings Names` | **0** | **1** | **1** |
| `Instance Settings` | **0** | **4,193** | **22,254** |
| `Instance Settings Names` | **0** | **1** | **1** |

出处：`-noanalysis` 列 = `npp-n9/tables.txt:9,10,11,16,19,59,61,73,75`；全分析列 = `0148/headless.log:275,270,292,310,287,278,279,290,291`；新跑列 = 本轮简报实测。

---

## 4 语料是否同一份：是，字节级同 pin

| 项 | 0148（4193 那次） | `-noanalysis` 基线 | 新跑 | DA218/DA222 钉死值 |
|---|---|---|---|---|
| 文件名 | `notepad++.exe` | `notepad++.exe` | npp | `notepad++.exe` |
| 大小 | 8,546,288 B | 8,546,288 B | 8,546,288 B | 8,546,288 B |
| sha256 | `C52C9ED2…B3CF` | 同（`l2-baseline/summary.txt:1` 记 `bytes=8546288`） | `c52c9ed2…b3cf` | `c52c9ed2…b3cf` |

- 0148：`0148/source-hashes.json:10-11`。
- 钉死值来源：`DA218`，`docs/programdb/decision-log-da153-slices.md:1407`（npp **v8.9.8.1**，zip sha256 `beddf554…f414`）；复核 `DA222`，同文件 `:2139`。
- **不是 shell32**：shell32 是另一条语料线（`DA226` 已 STOP），它从未产出过 4193（shell32 `-noanalysis` 的四表也是 0 行：`evidence/l2-mem/20261209-n8/shell32-n1/tables.txt:60,62,74,76`），仓库里也没有 shell32 的全分析 `TableReport`。
- 顺带：`-noanalysis` 那批里的 npp 版本曾被 `DA153` §五.2 记为「未单独 pin」（`decision-log-da153-slices.md:2140`），但 `2110` 的 `summary.txt:1` 记了 `bytes=8546288`、`npp-n9/tables.txt:1` 记了同名 v8.9.8.1 语料，与 DA218 的 pin 一致（`npp-n9/tables.txt` 自身未写字节数，是唯一的缺口）。

⇒ **四表数字的差异不能归因于换了语料**。语料这一项已被排除。

---

## 5 分析深度对比

### 5.1 旧全分析（4193 那次）：参数可查，且分析真跑完

- `command.txt:1`：`-import … -postScript TableReport.java -deleteProject`，**无** `-noanalysis` / `-analysisTimeoutPerFile` / `-recursive` / `-process` / analyzer 过滤。
- `source-hashes.json:7`：`"analysis": true`。
- `headless.log:123`：`ANALYZING all memory and code`；`:322`：`Import succeeded`；`:316`：`[TBLSUM] total=62 native=57 java=5`。**没有** 任何 `Timed out` / `Analysis cancelled` 行（全文 327 行已逐行检索）。
- 唯一的额外环境项是三个存储开关（`nativeBufferMgr` / `nativeManaged` / `nativeTable` + `nativeMem.dll`），见 `run-l1-table-report.ps1:105-109` —— 它们只换**存储实现**，不改 analyzer 集；同语料两腿（java/native 存储）的行数与摘要逐字节相同，已在 `0224/analysis.md:25-34` 与 `evidence/l1-btree/g6/…/RESULT.md:46` 验证过。
- ➜ 结论：**旧数不是「分析没跑完」或「只跑部分 analyzer」的产物**，这一条排除。

### 5.2 为什么 `-noanalysis` 下 `Data` 仍有 45,905 行（不是笔误）

直觉「未分析 ⇒ 表应该接近 0」是错的。x64 PE 的 `.pdata`（exception directory）里**每个非叶函数一条 `RUNTIME_FUNCTION`**，PE loader 在 **import 期**（不是 analyzer 期）就逐条落：

- `Ghidra/Features/Base/src/main/java/ghidra/app/util/bin/format/pe/ImageRuntimeFunctionEntries_X86.java:110-118` —— 对每条 entry `PeUtils.createData(...)` 建一条 `Data`；
- 同文件 `:139-151` —— `AbstractProgramLoader.markAsFunction(...)` + 为每段 `UNWIND_INFO` 再 `createData`；
- `Ghidra/Features/Base/src/main/java/ghidra/app/util/opinion/AbstractProgramLoader.java:450-459` —— `markAsFunction` 直接 `functionMgr.createFunction(...)`，`SourceType.IMPORTED`。

⇒ `-noanalysis` 下 `Function Data = 8,351`（= npp 的 `.pdata` 条数量级）、`Data = 45,905`（`.pdata` 记录 + unwind 结构 + 导入表指针等）都是 **loader 的产物**，与 analyzer 无关。
➜ 因此**不能**用「45,905 比 66,895 小，所以是分析少了几步」来互相推算：两者是「loader 基线」与「loader + 分析」两个不同层级，且分析这一层不是常数。

### 5.3 新跑（run `51315358194`）：参数**查不到**

- 仓库里**没有**这个 run 的任何痕迹：`.github/workflows/` 只有 6 个文件（`base-tests.yml`、`build-ghidra*.yml`、`dependency-submission.yml`、`slow-subset.yml`、`thin-shell-gate.yml`），无一涉及 ls5d；`grep -rn "PROVENANCE_OK"`、`grep -rn "ls5d-coverage"`、`grep -rn "51315358194"` 在仓库内**零命中**；`docs/programdb/tools/` 下也**没有** `ls5d` 的运行脚本（对比 `ls6-npp/`、`ls8-m3/` 都有）。
- ➜ 新跑的 **analyzer 集、`-analysisTimeoutPerFile`、是否 `-recursive`、是否 `-process`、Ghidra build id** 只能从 artifact 的 `.log.cmd` / `source-hashes.json` / `build.properties` 读到，而这些**不在仓库**。
- 结论：**「两次导入的 analyzer 集是否相同」= 无法判定**（旧的一侧可查、已查；新的一侧无仓内证据）。

---

## 6 哪一套是准的，旧数错在哪一步

分三层回答，避免用一句「以新数为准」糊过去。

### 6.1 「四表基线 = `2 / 1 / 4193 / 1`」这个命题：**不成立**

它本身是一组真实读数（`0148/headless.log:278-279,290-291`），但被赋予了两件它不具备的性质：

1. **不是基线，是单次读数**。同一 build 下 npp 全分析已知顺序敏感：`design/l2-slice-code.md:141`（ON 8 轮里 2 轮偏离：+10,515 / −403 instructions）、`:186`（「全分析四指纹相等」被明确列为**不可写**的判据）、`:193-194`（全分析只能作失败形态清单）。四表的 `Instance Settings` 由「按需创建 + 记录键」的路径产出，正是 `:179-182`（DA88）说的那类顺序泄漏面。
2. **与 `Data 45,905` 不同源**（§3）。同一库的正确伴随值是 `Data 66,895`。

### 6.2 具体错在哪一步（机理，不是结论）

| 步骤 | 事实 | 证据 |
|---|---|---|
| ① 取「四表行数」时用了**全分析**库 | `2/1/4193/1` 出自 0148 全分析 | `0148/headless.log:278-291` |
| ② 取「`Data` 行数」时用了**`-noanalysis`** 库 | `45,905` 出自 `run-l2-baseline-pair.ps1:153` 的 `-noanalysis` 导入 | `l2-baseline/20261208-2110-npp/summary.txt:5`；`npp-n9/tables.txt:10` |
| ③ 两个数被写进同一组「基线」 | 仓内无任何一份文档同时出现两者（§7）；拼接发生在仓外 | §7 |
| ④ 单次全分析读数被当成定值 | 全分析顺序敏感已登记；且该次 `Instance Settings` 的 association 分布至今未统计 | `l2-slice-code.md:141,186`；`l2-slice-datatype-settings-design.md:401` |

⇒ **旧数不是「算错了」，而是「口径错配 + 单点当基线」**。`4193` 与 `45,905` 各自在各自口径下都是真的；把它们当作同一次导入的同一组基线才是错的。

### 6.3 那到底「哪个数是对的」

| 问题 | 答案 | 依据 |
|---|---|---|
| `Data` 在 `-noanalysis` 下是几行 | **45,905**（可复现：4 处独立证据同值） | `m3-table-baseline/on.txt:139`、`l2-baseline/…2110/summary.txt:5`、`npp-n9/tables.txt:10`、`rust-core/{g1,g2,g3,g5}/logs/dbdump-list-java-gbf.txt:16` |
| `Data` 在全分析下是几行 | **该 build 下稳定为 66,895**（2026-12-06…12-08 共 5 次独立全分析同值：0148、0224、g6 导出态 `definedData=66895`、l2-code closeout、symbol-row-enc），**但新跑给出 87,299** ⇒ 全分析读数**随 build/参数变化**，没有跨时间稳定的定值 | `0148/headless.log:275`；`0224/dbdump-list.txt:7`；`evidence/l1-btree/g6/…/RESULT.md:46`；`evidence/l2-code/20261207-m1-closeout/snapshots-notepad.txt:17`；`l2-slice-code.md:61`；`decision-log-da064-091-l2-definition.md:509` |
| 四表在全分析下是几行 | **没有可复现的定值**（`4193` / `22254` 都是单次读数） | §6.1 |
| 四表在 `-noanalysis` 下是几行 | **四表全 0**（`root=-1`）——这是唯一可复现的口径 | `npp-n9/tables.txt:59,61,73,75`；`shell32-n1/tables.txt:60,62,74,76` |

**新跑与旧全分析读数差异的成因：无法判定。** 需要的证据（都不在仓库）：该 run 的 `source-hashes.json`（Ghidra head + `build.properties`）、`.log.cmd`（真实命令行）、`headless.log`（`ANALYZING` 出现次数、analyzer 清单）。可一次判死的三个观测量：`Instructions` 行数（≈363,996 说明与旧同构；≈72.8 万说明跑了两次分析）、`[TBLSUM]`/表数（62 → 更多说明建了新表）、`Symbols` 行数。本轮**不猜**。

### 6.4 顺带发现的 provenance 瑕疵（都不改变上面的判定，但说明这份证据不严密）

| 瑕疵 | 证据 |
|---|---|
| 0148 的 `analysis.md` 写 `master 4bd99a58df`，而同目录 `source-hashes.json:6` 写 `head 043cfa982cf86427023bf904f70fe1c00c35d75a` —— **两个 head 不一致** | `0148/analysis.md:4` vs `0148/source-hashes.json:6` |
| 片设计说「该轮语料版本未 pin」，但 0148 的 `source-hashes.json` 明确钉了 size + sha256，且与 DA218 的 v8.9.8.1 一致 —— **这条 caveat 与证据不符** | `l2-slice-datatype-settings-design.md:176` vs `0148/source-hashes.json:10-11` |
| 证据目录名 `-0148` 与 `generatedAtUtc 2026-12-07T16:48:18Z` 差 9 小时（记录机时区非 UTC+8，日期跨日），目录名不能直接反推 UTC 时间 | `0148/source-hashes.json:3` |
| 表数不能跨工具比：`TableReport` 报 62（只算主表）、`dbdump --list` 报 100/118（含每个版本与索引兄弟）、G6 报 `tables=100` | `0148/headless.log:316`；`0224/analysis.md:4`；`l2-mem/20261209-n8/SUMMARY.md:38` |

---

## 7 影响面：`4,193` 出现 12 次 / 4 个文件（**本轮不改**）

检索式：全仓 `*.md` 匹配 `4193`。合计 **12 行**，分布如下（**没有任何一处是判据分母**）：

| # | 位置 | 角色 | 是否需要回改 |
|---:|---|---|---|
| 1 | `docs/programdb/design/l2-slice-datatype-settings-design.md:26` | 开篇「本片性质」：**描述**（说明全分析下四表非空） | 建议加「单次读数」限定 |
| 2 | `…settings-design.md:52` | §1.1 表簇清单「行数 npp（全分析）」列：**清单值** | 建议加列注（非基线） |
| 3 | `…settings-design.md:160` | §2.1 判据⑤「现状」：**状态描述** | 措辞已写「不可判」，仅需补口径 |
| 4 | `…settings-design.md:170` | §2.2 既有证据表：**证据复核值** | 需补「与 `Data 66,895` 同库」 |
| 5 | `…settings-design.md:175` | §2.2 结论：**禁止用作判据** | 可保留；`未 pin` 的说法需更正（§6.4） |
| 6 | `…settings-design.md:357` | §5.3 停车条件 2：**风险引用** | 可保留 |
| 7 | `…settings-design.md:401` | §5.5 未统计项 6：**待办** | 建议升格为必做（association 分布） |
| 8 | `docs/programdb/STAGE-INDEX.md:238` | `LS-5d` 更新块：**台账状态描述**（`2/1/4193/1` 只作存在性参考） | 建议加「单次读数」 |
| 9 | `docs/programdb/decision-log-da153-slices.md:2111` | 六条判据现状表⑤：**状态** | 可保留 |
| 10 | `…decision-log-da153-slices.md:2131` | §四.5 域内结构性事实：**证据引用**（点名 0148 行号） | 引用正确，建议补 `Data 66,895` |
| 11 | `…decision-log-da153-slices.md:2145` | §五 未闭项 5：**待办**（4193 行的 association 分布未统计） | 可保留 |
| 12 | `docs/programdb/rust-core-boundary-contract.md:935` | 契约 §10.9 不变量 7：**禁止作判据** | 可保留 |

- 另外 3 处引用 `Data 45,905`（**都不是四表语境**，本轮无需改）：`design/l2-slice-index-filebytes.md:307`、`decision-log-da064-091-l2-definition.md:806`、`evidence/rust-core/g2/CONTRACT.md:39`。
- **结论：口径修正只需动 1–2 处（`settings-design.md:170`、`:176`）＋在 3 处加限定；`C1`–`C6` 的判定式与分母（`settings-design.md:289-319`）完全不含 4193，因此验收判据不需要重算。**

---

## 8 node 覆盖怎么继续（一句可执行判据）

在旧数不可信的前提下，「npp 对照」不能再写成「等于某个常数」。可执行判据：

> **同一 pin（大小+sha256）、同一参数、同一 build 下，两语料各自做两次独立导入；每次导入内四表 + `Data` 的 `count/keyfnv/bodyfnv` 在 java/native 两腿逐字节相等（自洽），且两次导入之间同值；四表 `ABSENT` 记名、不折 0、不算通过。**

配套三条口径（与现有 §4.2 `C1`/`C5` 同形，不新增概念）：

1. **不设行数期望值**。`rows` 只作「存在 / 空 / 缺」三态判据（`ABSENT` / `EMPTY` / 有行），任何 `== 4193`、`== 45905` 形式的对照一律作废。
2. **口径分层固定**：`-noanalysis` 用于「空形状 + 行编码往返」（四表恒 0 行，见 `npp-n9/tables.txt:59-75`）；**全分析只登记读数、不作判据**（`l2-slice-code.md:186,193-194`）；「四表非空」这件事只能由**构造负载**背（`settings-design.md:305-309`）。
3. **自洽性优先于跨语料相等**：npp 与 node 的四表行数**本来就不该相等**（`Instance Settings` 的 association 是地址键，随映像规模变），要求的是「各自两腿相等 + 与同 pin 同参数的重复导入相等」。node 的四表存在性**目前仍未实测**（`settings-design.md:204`、`STAGE-INDEX.md:207`），这正是 `M1` 首步。

一句话版：**「同 pin 同参数同 build，两次导入自洽 + 两腿逐字节同 + `ABSENT` 记名不折 0」**，而不是「等于 4193」。

---

## 9 查不到 / 卡在哪（如实登记）

| 想查的 | 状态 | 卡在哪 |
|---|---|---|
| 新跑 run `51315358194` 的真实命令行（analyzer 集、`-analysisTimeoutPerFile`、`-recursive`、`-process`） | **查不到** | 仓库内零痕迹：`.github/workflows/` 6 个文件无 ls5d；`PROVENANCE_OK` / `ls5d-coverage` / run id 全仓 grep 零命中；`docs/programdb/tools/` 无 ls5d 运行脚本。只能读 artifact（不在仓库） |
| 新跑所用 Ghidra head / `build.properties` / `native kernel sha` | **查不到**（简报给了 `a0e35f15…0ba8`，但无法与仓库内任何记录比对） | 同上 |
| 新跑是否 `ANALYZING` 两次（二次分析） | **无法判定** | 缺 `Instructions` / `Symbols` / `Function Data` 三项行数（有这三项可一次判死） |
| `4193` 与 `22254` 差异的**具体 analyzer**归因 | **无法判定** | 需要两侧 analyzer 清单 + 逐 analyzer 行增量；仓内没有新跑的逐 analyzer 记录 |
| 更早的文档措辞（谁先写下这组拼接） | **查不到** | 仓库是**浅克隆**（`.git/shallow` 只有 `36cdb5b3`），`git log` 只有 1 个提交，无法回溯 |
| `45,905` 中 loader 各路径的精确分解（`.pdata` / `UNWIND_INFO` / 导入表各占多少） | **未拆分** | 仓内没有逐路径计数；只能给出机制（§5.2 的代码证据），不能给出分解 |

---

## 10 只读声明与复现

- `git status --porcelain` 在本轮开始时为空；本轮**未修改任何被跟踪文件**、**未建分支**、**未跑构建/CI**。唯一的写盘动作是本报告的落地（`/trae/shared/...` 与工作区副本）。
- 关键复现命令（只读，均已在仓库内验证过等价用法）：

```bash
# 1) 4193 那一次的口径
sed -n '1p'  docs/programdb/evidence/l1-tables/20261208-0148-table-report-analysis/command.txt
grep -nE 'ANALYZING|\[TBL\] name="(Data|Instance Settings|Default Settings)' \
  docs/programdb/evidence/l1-tables/20261208-0148-table-report-analysis/headless.log

# 2) 45,905 那一次的口径
sed -n '153p' docs/programdb/tools/run-l2-baseline-pair.ps1
sed -n '4,6p' docs/programdb/evidence/l2-baseline/20261208-2110-npp/summary.txt

# 3) 4193 与 66895 同库（决定性）
grep -nE '^(Data|Instance Settings)\s' \
  docs/programdb/evidence/l1-mem/20261208-symbol-row-enc/rust-list.txt

# 4) 全仓确认「无任何 md 同时含 4193 与 45905」
for f in $(grep -rl 4193 docs --include=*.md); do grep -q '45905\|45,905' "$f" && echo "BOTH: $f"; done
```
