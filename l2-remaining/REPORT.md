# L2 剩余分片只读盘点（基线 `029fb9cf`）

- 盘点对象：`docs/programdb/STAGE-INDEX.md`（下称 SI）及其引用的片设计 / 决策日志 / 证据文件。
- 基线：`029fb9cf1e2c69f8ca702a0fa66e5f9b6db9eb5c`（= `master` tip = 工作树 HEAD，`git status --porcelain` 为空）。
- 性质：**纯只读**。未建分支、未写 patch、未改任何受跟踪文件、未起编辑器、未建 PR。
- 口径：所有结论给 `路径:行号`；仓库内查不到的直接写「查不到」并说明卡点，不用推断值冒充事实。

---

## 0 结论摘要

SI §4.1（`docs/programdb/STAGE-INDEX.md:201-213`）共登记 13 个 `LS` 编号。

**已关账（5 个）**：`LS-1`、`LS-2b`、`LS-6`、`LS-7`、`LS-8`。

**未关账（8 个）**：

| 编号 | 一句话状态 | 类型 |
|---|---|---|
| `LS-2` | 带条件收口，条件已满足但正式解除未落（DA206/DA220）；另有 17 条重归属/待接 + 10 条写侧影子停项 | 缺产品实现 + 缺一次收口落字 |
| `LS-3` | 片内已无工作（DA166 明写），但 SI 从未写「关账」二字 | 缺判据/落字（零代码） |
| `LS-4` | 读侧 `M1`–`M3` 已收；写侧 `A13` 已签「部分收口」，`W3b` 未启动、翻默认未取证 | 等外部签收（已完成部分）+ 缺取证 |
| `LS-5` | `a`/`b`/`c` 三个子片 `M3` 均已关账；整片余「翻默认」单（DA215 三项） | 缺取证 + 等外部批准 |
| `LS-5d` | `M0` 已完成，`M1` 未开工；四表两语料 `-noanalysis` 全 0 行 | 缺语料/证据 + 缺开关实现 |
| `LS-9` | 候选，未立项；只差索引 reader 复跑取证与旧 properties 升级路径 | 缺取证 + 缺设计 |
| `LS-10` | 候选，DA221 已批「并入 `LS-2` 后续扩展，不单独立项」 | 缺设计（DbCache 身份对象/区段表升级路径未盘） |
| `LS-11` | 候选，判据⑤硬阻断（两语料两表不存在） | 缺语料（DWARF/PDB） |

---

## 1 逐片原文与所属里程碑

### 1.0 里程碑定义（先钉口径）

`M1` = 只读路径 / `M2` = 写路径 / `M3` = 表所有权；「片不算完成直到 `M3` 落地」（`SI:57`、`SI:119-122`）。
`M0` 是各片设计文档自行定义的「准入补齐」阶段（例：`docs/programdb/design/l2-slice-datatype-settings-design.md:239`）。

### 1.1 未关账分片（SI §4.1 原文摘录）

> 引用约定：原文过长处用 `……` 截断，截断处不改变语义；完整句以行号为准。

**`LS-2`（`SI:202`）** —— 所属里程碑：`M1`/`M2`/`M3` 均已收口，无新的 M 阶段。
原文（状态列）：

> 「**M3 已收口（2026-12-11，合并入 master）**……**收口状态＝带条件（DA206，2026-12-18）**：存储层交付已合入且成立，但**范围内 1 条 code 表失败未解除（DA206）**……**追记（DA220，2026-12-20）：条件已满足**——该用例已随 DB 批次 1（PR #14）转绿……**DA206 的正式解除仍归 `LS-2` 收口单**……**追记（DA225，2026-12-20）：C2 内核 B4 停项中 12 条「地址空间 / overlay 模型」……重归属本片**……另 3 条 mapped 反查……**登记为本片待接**——产品侧从未调用 `gn_mem_mapped_register`」

下一步：① 开 `LS-2` 收口单正式解除 DA206（`decision-log-da153-slices.md:1595`、`:1611` 明写「另单裁决」）；② 落 DA225 §四的 12 条 overlay/地址空间（逐条行号见 `decision-log-da153-slices.md:2020`）；③ 3 条 mapped 反查待接（`:2021`）；④ B3 的 K04 `FileBytes` 影子 10 条（`:2008-2012`，批准边界）；⑤ 2 条 `checkRangeForInstructions`（Code 域，`:2023`）；⑥ DA184 的 8 条后续依赖（`:265-269`）。

**`LS-3`（`SI:204`）** —— 所属里程碑：`M1`/`M2` 已完成，`M3` 按「债务记账」口径完成。
原文：

> 「**`M1`/`M2` 已完成（2026-12-08，DA82）**……`M3` 只剩债务记账（2026-12-11 记账完成，`DA111`）（原生索引、`C2-b`、`UC-C5` 登记为 `T2` 前置）」

与决策日志的口径对照：`decision-log-da120-152-slices.md:1477` 明写「**片内无未完成任务**：M1/M2 已完成（DA82）、M3 债务记账完成（DA111……）；……片内不再有工作」。
下一步：**只剩台账一句话**——把 `SI` 的 `LS-3` 行补成「片内关账（DA166）」。代码面残余 ① `releaseNativeHandles()` 零调用点已由 DA214 接进三条 reset 路径（`decision-log-da153-slices.md:1256-1257`、`:1272`）；② `prime()` 无调用点属独立小单（`:1479`）。

**`LS-4`（`SI:205`）** —— 所属里程碑：读侧 `M1`（含 `M1-Java`）/`M2`/`M3` 已收口；写侧 `A13`（记录号分配与删除不回收，`docs/programdb/design/t1-ls1-memory-spec.md:23`）的 LS-4 子任务 `W1`/`W2`/`W3a`/`W3b` 不在 `M1`–`M3` 序列里（`SI` 未把它列入片内阶段）。
原文：

> 「……当前里程碑 **`M1-Java`**……`M2` 有界区间与反向起点 2026-12-10 落地（DA104……）；写侧 2026-12-11 停车（DA109……）；`M3` 读侧 2026-12-11 收口（DA110……）；……**A13 仍属部分收口/阻塞，不宣称完成**（DA207）；**2026-12-20 签收（DA221）：部分收口（写侧带登记例外），默认不翻；W3b 删除不释放另立单登记**」

台账瑕疵（只登记，不改）：同一单元格先写「当前里程碑 `M1-Java`」，后写 `M2` 已落地、`M3` 已收口，三处互相矛盾。

下一步：`W3b` 另立单（时点未定，`decision-log-da153-slices.md:1763` 未决④）；翻默认需两语料写后读回/对拍证据 + 用户批准（`evidence/ls4-a13/20261218-closeout/report.md:65`、`decision-log-da153-slices.md:989`）。

**`LS-5`（`SI:206`）** —— 所属里程碑：`a`/`b`/`c` 三子片各自 `M3` 关账（`DA165`/`DA169`/`DA213`）；整片无新 M 阶段。
原文（节选）：

> 「**M3 出口判据五条全绿关账（DA165，2026-12-14……），仅 DT 开关翻默认另立单待裁决**……**M1/M2/M3 已关账（DA169，2026-12-14）**……**M1/M2/M3 已关账（DA213，2026-12-19）**……**R3 已解除（DA214……）**……**R4/R5 与各开关翻默认仍未做；用户已裁决本轮不翻默认（DA215）**」

下一步：翻默认单的三项解冻条件——`R4/R5` 边界实测、五维矩阵（全局三开关 × a/b/c）、on/off 交替演练（`decision-log-da153-slices.md:1294-1298`）；`LS-5c` 四项边界只登记不排期（`:1743-1745`）。

**`LS-5d`（`SI:207`）** —— 所属里程碑：`M0` 已完成（docs-only），`M1` 未开工。
原文：

> 「**登记、未立项（DA221，2026-12-20）；`M0` 已完成（2026-12-21，docs-only，`DA-待定-ls5d`，基线 `a5998154`）**……**①⑤ 未闭**（无 `LS-5d` 立目逐表 digest 差分对；两张 `#0` 只有 LS-4 `M1` 前 `reader=unsupported` 快照；**四表两语料 `-noanalysis` 全 0 行** ⇒ 行等价只能由构造负载背；shell32 语料版本/sha 未 pin）。**`M1` 未开工**；开关 `ghidra.db.nativeSettingsRowCodec.enabled`（默认 `false`）**只有建议与命名理由、未落代码**」

下一步：`M1`（判据草案见 `design/l2-slice-datatype-settings-design.md:244-259`），前置是「① 闭或 owner 预演许可 + npp pin + 开关骨架另单落地」（同文件 `:240`）。详见本报告 §3。

**`LS-9`（`SI:211`）** —— 所属里程碑：未立项，无 `M0`。
原文：「**候选（2026-12-12 登记，DA148）**：写流量≈0（DA109 同型），排 `LS-8` 之后（DA221）；待补索引 reader 复跑取证与旧 properties 升级路径单列」

**`LS-10`（`SI:212`）** —— 未立项，并入 `LS-2`。
原文：「……**DA221 已批：并入 `LS-2` 后续扩展，不单独立项**；待盘 DbCache 身份对象与区段表升级路径」

**`LS-11`（`SI:213`）** —— 未立项，判据⑤硬阻断。
原文：「……判据⑤硬阻断（两语料两表不存在）；`SourceFiles#0` 0x34 两侧同拒；须先补 DWARF/PDB 导入语料与 DA109 式写流量探针；**DA221 已批：登记「补 DWARF/PDB 语料后再定」**」

### 1.2 已关账分片（供对照，不展开）

| 编号 | SI 行 | 关账原文（节选） |
|---|---|---|
| `LS-1` | `SI:201` | 「**片收口（DA202），T1 内存语义未全到位**……按 DA221 双账本，内存域完成单列挂在 C2i–C2m 上，不随片收口记域完成」；`SI:216` 追认「`LS-1` 只记「片收口（DA202）」」 |
| `LS-2b` | `SI:203` | 「**M3 已收口（2026-12-12，DA143，非表所有权口径）**」 |
| `LS-6` | `SI:208` | 「**`M0`–`M3` 全关账**（`M3`：DA233，2026-12-22）」 |
| `LS-7` | `SI:209` | 「**`M0`–`M3` 全关账（`M1`：DA231；`M2`：DA235；`M3`：DA236，2026-12-23）**」 |
| `LS-8` | `SI:210` | 「**`LS-8` 全片 `M0`–`M3` 已全部关账**」 |

---

## 2 卡点分类

### 2.1 缺语料 / 缺证据

| 分片 | 缺什么 | 证据 |
|---|---|---|
| `LS-5d` | 四表 `-noanalysis` 全 0 行；无立目 digest 差分对；两张 `#0` 只有 LS-4 `M1` **之前**的 `unsupported` 快照；shell32 未 pin | `design/l2-slice-datatype-settings-design.md:152`、`:162-164`、`:324-328` |
| `LS-5`（翻默认） | `R4/R5` 边界实测未启动、五维矩阵未测、on/off 交替演练未做 | `decision-log-da153-slices.md:1294-1298` |
| `LS-4`（翻默认） | 无「两语料写后读回/对拍」证据（仓库内只有收口报告，无该轮读数） | `evidence/ls4-a13/20261218-closeout/report.md:65` |
| `LS-9` | 索引 reader 复跑取证未做 | `SI:137`「索引兄弟快照不可读须复跑」 |
| `LS-11` | 无 DWARF/PDB 语料（判据⑤硬阻断） | `SI:139`「两语料 `-noanalysis` 基线中两表不存在」 |

### 2.2 缺判据 / 缺设计落字

| 分片 | 缺什么 | 证据 |
|---|---|---|
| `LS-3` | SI 未写「关账」；片内实际无工作 | `SI:204` 对比 `decision-log-da120-152-slices.md:1477` |
| `LS-4` | `W3b` 的判据源 `ls4/a13-spec.md`（被引 `:116-127`、`:435-445`）**不在本库**，也不在 git 历史（`git log --all --diff-filter=A -- '*a13-spec.md'` 零命中）；现只能引 DA207 §四与收口报告 | `evidence/ls4-a13/20261218-closeout/w3b-decision.md:39`、`:167` |
| `LS-5d` | 契约 §10.9 仍是草案 | `design/l2-slice-datatype-settings-design.md:151` |
| `LS-10` | DbCache 身份对象、区段表升级路径未盘 | `SI:212`、`SI:138` |

### 2.3 缺产品实现

| 分片 | 缺什么 | 证据 |
|---|---|---|
| `LS-2` | 12 条 overlay/地址空间、2 条 Code 域、3 条 mapped 待接、10 条 `FileBytes` 影子 | `decision-log-da153-slices.md:2020-2023`、`:2008-2012` |
| `LS-5d` | 开关 `ghidra.db.nativeSettingsRowCodec.enabled` 未落代码（只有建议） | `SI:207`、`design/l2-slice-datatype-settings-design.md:342-364` |
| `LS-9` | 无片设计、无契约条款、无开关骨架 | `SI:137`、`:211` |

### 2.4 等外部签收

| 分片 | 缺什么 | 证据 |
|---|---|---|
| `LS-4`（A13） | 「部分收口」签收**已完成**（DA221）；仍缺的是 `W3b` 路线选择（用户签字）与翻默认批准 | `decision-log-da153-slices.md:1726-1727`、`:988-990` |
| `LS-5`（翻默认） | 用户已裁「本轮不翻」（DA215），翻默认需另立单 + 批准 | `decision-log-da153-slices.md:1277`、`:1298` |
| `LS-11` | 需外部提供 DWARF/PDB 语料 | `SI:213` |

---

## 3 `LS-5d` 专题：四表 `-noanalysis` 0 行到底卡在哪

### 3.1 事实（读数）

1. **表存在，不是缺表**：两语料四表均 `ver=1`、`root=-1`、`key=3`、`reader=ok`、`rows=0`。
   - npp：`evidence/l2-mem/20261209-n8/npp-n9/tables.txt:59`（`Default Settings`，`rows=0`）、`:61`（`Default Settings Names`，`rows=0`）、`:73`（`Instance Settings`，`rows=0`）、`:75`（`Instance Settings Names`，`rows=0`）。
   - shell32：`evidence/l2-mem/20261209-n8/shell32-n1/tables.txt:60`、`:62`、`:74`、`:76`，同为 `rows=0`。
   - 两张主表的索引兄弟 `#0`（`key=51`）在两语料都在（npp `:60`、`:74`；shell32 `:61`、`:75`），但 `reader=unsupported`、`rows=-`——该快照早于 LS-4 `M1`（设计文档自注见 `design/l2-slice-datatype-settings-design.md:215`、`:297`）。
2. **同一 notepad++ 语料，全分析口径非零**：`evidence/l1-tables/20261208-0148-table-report-analysis/headless.log:278`（`Default Settings` rows=2）、`:279`（`Default Settings Names` rows=1）、`:290`（`Instance Settings` rows=4193）、`:291`（`Instance Settings Names` rows=1）；同值见 `tables.txt:31/32/44/45`。该轮确为全分析：`headless.log:52`（`IMPORTING ... notepad++.exe`）、`:123`（`ANALYZING all memory and code`）。
3. **同一语料尺寸可对上**：`-noanalysis` 轮的 npp 为 8,546,288 B（`evidence/l2-mem/20261209-n8/SUMMARY.md:12`），与后续 pin 的 v8.9.8.1 同尺寸（`SI:208` DA222 段、`SI:210` DA227 段）。但 `0148` 轮**未记录 exe 大小/sha**（`headless.log:52` 只有路径），version 未证——此点设计文档 §5.5 第 1 项已自登记（`design/l2-slice-datatype-settings-design.md:324-326`）。
4. **不是「没有 Data」**：同一 `-noanalysis` npp 库里 `Data` 表已有 **45,905 行**（`npp-n9/tables.txt:10`）。
5. **写入面（代码事实）**：
   - `Instance Settings` 的唯一写入口是 `ProgramBasedDataTypeManagerDB.updateInstanceSettings`（`Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/data/ProgramBasedDataTypeManagerDB.java:316-345`；地址键换算 `:329`、写行 `:331`），由 `Data.setValue` 触发（`.../code/DataDB.java:421-424`）。
   - `Default Settings` 的写入口是 `DataTypeManagerDB.updateSettingsRecord`（`.../data/DataTypeManagerDB.java:619-622`）。
   两者都是「对某个 Data / DataType 做设置写入」这一动作的产物，不是建表产物。

### 3.2 判定

**属于「需要分析阶段才填」，不是「语料没有数据」，也不是「导入参数不生成表」。**

依据：
- 表在 `-import -noanalysis` 下已建（`ver=1`、`reader=ok`、`root=-1` 是空 BTree 形状，不是缺表）；
- 同一 npp 语料全分析后四表变成 `2 / 1 / 4193 / 1`，说明语料具备产生这些行的输入；
- 导入期 `Data` 已有 45,905 行，故「没有 Data 就没有设置」不成立；差的是**设置写入动作**（`DataDB.setValue` → `updateInstanceSettings`）只在分析期发生。

**未归因（查不到）**：具体是哪一趟 analyzer 写出这 4,193 行，仓库内没有归因报告；本报告只给到「写入口代码路径 + 两口径读数对比」，不冒充 pass 级归因。

### 3.3 「换个语料就有」是否成立

**不成立，且仓库内没有候选语料。**
- 两语料（npp / shell32）在 `-noanalysis` 下都是 0 行（§3.1 第 1 条），没有任何一处证据显示某语料的导入期会写 settings 行。
- 全分析读数（4193 行）**不可用作行等价判据**：设计文档明写「全分析不可判（DA27 §4、DA90）」（`design/l2-slice-datatype-settings-design.md:167-168`、`:292`）。
- 设计已给唯一兜底：**构造负载**（`design/l2-slice-datatype-settings-design.md:244-259` 判据 3、`:268-273` 负载形状 7 条）。这是本片「结构片 + 兜底片」的定位（同文件 `:20-23`）。

### 3.4 现有 `npp` / `node.exe` 是否覆盖

- **npp：覆盖，但只在全分析口径。** `-noanalysis` = 0 行（`npp-n9/tables.txt:59/61/73/75`）；全分析 = `2 / 1 / 4193 / 1`（`headless.log:278/279/290/291`）。前者可判（空形状），后者不可判。
- **node.exe：查不到。** 仓库内没有 node 的逐表 dump 或 `TableReport`；DA226 的「19 表全 MATCH」只在 CI artifact `a12-digest-pair`，且该轮的 19 表清单未入库（`decision-log-da153-slices.md:2181-2185`）。因此「node 是否含这四表、行数多少」在本库无法回答。可确认的只有：node.exe 语料自身已 pin（`exe 87,428,936 B / f691be79…ca825`，同文件 `:2174`）。

---

## 4 `LS-4` `A13` 专题：现在缺的是取证还是人工确认

### 4.1 先把「已签收」钉住

`A13` **不是「等签收」状态**：`DA221` 已签「**部分收口（写侧带登记例外）**，默认不翻；`W3b` 删除不释放另立单登记」——`decision-log-da153-slices.md:1726-1727`，并已回写 `SI:205`。

`A13` 的语义是「记录号分配与删除不回收」（`design/t1-ls1-memory-spec.md:23`），其 T1 单元 `U0` 已随 `DA178` 落地（`SI:222`）。LS-4 这一侧是另一组以 `A13` 命名的子任务，证据目录即 `docs/programdb/evidence/ls4-a13/`：`W1`（`ADDRESS MAP` 行写）/`W2`（`File Bytes` 创建）/`W3a`（删除不释放判定）/`W3b`（删除下沉，未启动）。

### 4.2 现在到底缺什么（三条，性质不同）

| 缺口 | 性质 | 判据出处 |
|---|---|---|
| `W3b` 删除下沉未启动，且**未另立单**（DA221 只裁「另立单登记」，时点仍列未决④） | **人工决策**：走 B 路线须用户明确接受「删除不释放缓冲」并签字；否则先立项做 buffer 生命周期取证（C 路线） | `decision-log-da153-slices.md:988`、`:1763`；`w3b-decision.md:49-58`、`:141-156` |
| 开关 `ghidra.db.nativeA13Write.enabled` 默认 `false`，写侧下沉不是默认产品路径 | **要取证**：需「两语料写后读回/对拍证据齐」+ 用户批准，才谈灰度翻 `true` | `evidence/ls4-a13/20261218-closeout/report.md:65`；`decision-log-da153-slices.md:989` |
| 片级关闭未达 | **取证 + 人工**：`W3b` 决策 + 开关灰度结论 + CI 无新增失败 + 用户签收，四件齐才算 | `decision-log-da153-slices.md:990` |

### 4.3 判据文档在哪

- **在库可用的**：`DA207` §四「残余与解除条件」（`decision-log-da153-slices.md:986-991`）；`A13` 收口证据 §6「残余与解除条件」（`evidence/ls4-a13/20261218-closeout/report.md:59-67`）；`W3b` 三路线对比与推荐（`w3b-decision.md:49-58`、`:141-156`）。
- **查不到的**：`W3b` 的 W0 规格 `ls4/a13-spec.md`（被引 `:116-127`、`:435-445`）**不在本库 master，也不在 git 历史**（`git log --all --diff-filter=A -- '*a13-spec.md'` 零命中；`git ls-tree -r HEAD` 仅见 `NativeA13Write.java`、两个测试、`ls4_a13_addr.rs` 与两份证据）。因此 `W3b` 的原始入口/出口判据在本库无源，只能以 DA207 §四为准。

### 4.4 结论

- 若目标是「维持部分收口」：**已签收，无需再跑取证**。
- 若目标是「翻默认」或「片级关闭」：**必须补一次取证**（两语料写后读回/对拍），并叠加人工批准；判据就是上表三行，出处 `DA207` §四与收口报告 §6。

---

## 5 推荐下一片（按「不依赖外部输入」排序）

> 排序只看两件事：判据/设计是否已在库、是否要等新语料或新签字。收益数字一律不引用（SI §3 明令）。

### 第 1：`LS-2` 收口单 + 12 条 overlay
- 理由：唯一「片设计 + 契约 §10.2 + 判据 + 逐条行号」全齐、且条件已满足的片；DA206 的解除只差一单落字，12 条重归属已有行号清单（`decision-log-da153-slices.md:2020`），纯本仓实现，不需新语料。
- 第一里程碑：**`LS-2` 收口单**（正式解除 DA206，docs-only）；随后 12 条按本片既有 `M2` 写路径口径补证。

### 第 2：`LS-5d` `M1`
- 理由：`M0` 已把范围、六条判据、构造负载形状写死（`design/l2-slice-datatype-settings-design.md:239-273`）；唯一外部项是第二语料口径——可直接复用已 pin 的 `node.exe`（`decision-log-da153-slices.md:2174`）替代 STOP 的 shell32，只需 owner 一句裁定，不需新语料。
- 第一里程碑：**`M1`**（四表空形状等价 + 两张 `#0` 键摘要 + 构造负载读回 digest 对）。

### 第 3：`LS-9` `M0`
- 理由：候选片里体量最小（主表 8/10 行、事件 5 类，`SI:137`、`SI:211`），判据可整套照搬 LS-4 形态；前置只差索引 reader 复跑，不依赖新语料或外部签字。
- 第一里程碑：**`M0`**（片设计 + 契约条款 + 开关骨架，零产品调用点）。

### 零成本搭车（不算「一片」）
- `LS-3` 关账落字：`SI:204` 补一句「片内关账（DA166）」，与上述任一片同批提交即可，零代码。

### 明确不进前三
- `LS-5` 翻默认：价值最大，但被 `DA215` 的「本轮不翻」钉住，必须先拿用户批准 + 三项解冻，属外部输入（`decision-log-da153-slices.md:1277`、`:1294-1298`）。
- `LS-4` 翻默认：需先补两语料写后读回取证 + 用户批准（§4.2）。
- `LS-11`：缺 DWARF/PDB 语料，硬阻断（`SI:139`）。

---

## 6 查不到清单（不冒充事实）

1. `LS-4` `A13` 的 W0 规格 `ls4/a13-spec.md`：不在 master、不在 git 历史（命令见 §4.3）。
2. `LS-5d` 四表 4,193 行由哪趟 analyzer 写入：仓库内无归因报告。
3. `node.exe` 的逐表行数 / 是否含 Settings 四表：仓库内无 `dbdump --list` 或 `TableReport`；DA226 的 19 表清单只在 artifact。
4. `0148` 全分析轮所用 `notepad++.exe` 的版本与 sha256：日志只记路径（`headless.log:52`）。
5. `LS-2` DA206 的正式解除单：截至 `029fb9cf` 不存在（全库 grep「收口单」仅见指代，无条目）。
6. `LS-4` `W3b` 另立单：不存在，DA221 只登记「另立单登记」（`decision-log-da153-slices.md:1763`）。

## 7 台账不一致（只登记，不改）

1. `SI:205` `LS-4` 同一单元格：「当前里程碑 `M1-Java`」与同格后文「`M2` 已落地 / `M3` 已收口」矛盾。
2. `SI:204` `LS-3` 无「关账」字样，与 `decision-log-da120-152-slices.md:1477`「片内无未完成任务」不一致——差一句落字。
3. `design/l2-slice-datatype-settings-design.md:392` 仍写「当前最大正式号 `DA225`，首个空闲 `DA226`」；现行最大正式号已是 `DA236`、首个可用 `DA237`（`decision-log-da153-slices.md:3140`）。

## 8 只读复核命令

```bash
cd /workspace/ghidra-5oxbl79l
git rev-parse HEAD                      # 029fb9cf1e2c69f8ca702a0fa66e5f9b6db9eb5c
git status --porcelain                  # 空（盘点期间未改受跟踪文件）
grep -n "Default Settings\|Instance Settings" docs/programdb/evidence/l2-mem/20261209-n8/npp-n9/tables.txt
grep -n "Default Settings\|Instance Settings" docs/programdb/evidence/l1-tables/20261208-0148-table-report-analysis/headless.log
sed -n '201,213p' docs/programdb/STAGE-INDEX.md
```

---

**边界声明**：本报告只做台账与证据核对，不含任何代码改动、不建分支、不建 PR；`LS-5d` 的「分析期写入」判定基于「同语料两口径读数 + 写入口代码路径」，pass 级归因明确标为查不到。
