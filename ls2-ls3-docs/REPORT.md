# LS-2 解除单 + LS-3 关账落字（docs-only）

- **基线**：`029fb9cf1e2c69f8ca702a0fa66e5f9b6db9eb5c`（`master`，2026-12-23）
- **交付**：`ls2-ls3-docs.patch`（6 文件，+242/−7）、本报告、`SHA256SUMS.txt`
- **约束**：不改产品 Java/Rust；不动 ABI/`.gbf`/开关默认；不跑构建与 CI；不建 PR；不自造 DA 号（正文一律 `DA-待发号`，建议号段 `DA237`/`DA238`，发号权留台账单）。

---

## 一、第一件：LS-2 解除单（DA206 条件解除）

### 1.1 结论

**DA206 的解除条件全部有据 ⇒ 已写解除单，未停在缺口报告。** 新增条目：`decision-log-da153-slices.md` 的「`DA-待发号`（`LS-2` 收口单：`DA206` 条件解除）」。

### 1.2 条件逐条核对（原文 → 是否有实测证据）

`DA206` 条件原文在 `docs/programdb/decision-log-da153-slices.md:949-952`（§四），回填注在 `:954-955`。

| 条件 | 原文 | 核对结果 | 证据 |
|---|---|---|---|
| C1 | 「该用例**转绿**」 | **有据 ✅** | ① 逐例 JUnit XML：run `50551039309` artifact `17335865932`（`db46-batch6-native2-junit-xml`）→ `db/TEST-db.NativeCodeRowCodecTest.xml`：`tests=15 failures=0 errors=0 skipped=0`，`rollbackUndoRedoStayReadableThroughBothPaths` **PASS**（无 `failure`/`skipped` 节点）；② 同 artifact 内 53 个 `db/TEST-*.xml` 求和 DB `641/0/0/30`、SM `1196/0/0/3`，与 `DA220:1538` 一致；③ 当前基线 run `51204098689` artifact `17610977908` → `evidence/20261223-m3/nondegradation-observed.json`：DB `643/0/0/30`、`failureSet=[]`，`skippedSet` 30 条逐条列举且**不含**该用例；④ 用例本体 `Ghidra/Framework/DB/src/test/java/db/NativeCodeRowCodecTest.java:195-273`，前提修复在 `:81-97`；⑤ run `51204098689` 的 head `a8edd389` 与本基线该文件同 blob `1d354565e3dd86dca3cba46617a342c736879d10`（API + `git hash-object` 一致），读数可直接落到基线 |
| C2 | 「或明确**降级**并给出理由且**经用户确认**」 | **未采用**（C1 已成立，无需） | 查不到任何「降级该用例」的用户确认记录 |
| C3 | 「在上述任一条件达成前，该条目排入 `LS-2b` / 后续 lane」 | **前提已消失** | 查不到该用例被排入 `LS-2b` 的登记（`STAGE-INDEX.md:203`，`LS-2b` 已于 2026-12-12 M3 收口） |

### 1.3 解除范围与 LS-2 操作面变化（条目 §五）

- 只解除 `DA206` 的**那一条**条件；`LS-2` 收口状态改为「**条件已解除：存储层交付成立**」。
- **不宣称** `LS-2` 关片/全绿：`DA225` 重归属 17 条 + B3 `K04` 写侧影子 10 条仍在本片账上。
- 回归口径、ABI（`0x0001_0006`）、`.gbf`、开关默认**零变化**；本单无代码。

### 1.4 17 条 + 10 条的收口路径（本轮不执行）

按机理分四组、立 **4 张单**（不建议拆 27 张）：

| 单 | 覆盖 | 处理方式 | 必须另立 |
|---|---|---|---|
| ① `LS-2` 内存边界裁定单 | 12 条地址空间/overlay（B4 1401/1418/1442/1492/1522/1563/1650/2766/2792/2797/2805/2807；当前树前 7 条整体 +9 行） | 默认**永久留壳**（内核不建地址空间模型），逐条登记「不迁+理由+行锚点」；扩模型需新 ABI，不建议 | 是 |
| ② mapped 反查对拍单 | 3 条（`getMappedIntersection` 2842、`getMappedRange` 2874/2888 → 当前 2844/2870/2888） | 先用既有 `gn_mem_mapped_unmap` 对拍，再接线或留 Java | 是 |
| ③ `LS-2` code 域指令冲突判定单 | 2 条（`checkRangeForInstructions` 3121/3124 → 当前 3123-3131） | 默认**留 Java**（依赖 `InstructionDB`）；内核区间→指令索引不建议 | 是 |
| ④ `FileBytes` 影子写侧单 | 10 条（`fileBytesModified` 2 + `refreshFileBytesAfterNativeWrite` 8） | 默认**影子链留 Java、内核只写行**；前置 `DA207` W3a/W3b | 是 |

**查不到**：K04 的 10 条逐条行号——清单在 `c2-232/clusters/K04.tsv`，该文件未入库（仓库无 `docs/**/c2-232/clusters/`），`C2-B3/REPORT.md:5/14` 只给 `2+8` 计数；报告改为给组成 + 代码点（`FileBytesAdapter.java:156-158/172`、`FileBytesAdapterV0.java:155`、`MemoryBlockDBBase.java:1021`、`MemoryMapDBBase.java:289/309`）。

### 1.5 核对中纠正的 3 处既有表述（均在条目里留痕，不改历史 DA 正文）

1. **根因**：`DA206:937` 把失败面写成「code 表行路径 + 事务回滚」；实测是**测试前提**——投影开关 `CODE_SWITCH` 默认 false 使 `NativeCodeView.get()` 为 null，用例在 `:235-236` 即失败。修复只在测试 `@Before`（`:81-97`，PR #14 同批），不是存储层缺陷。
2. **provenance**：`DA220:1538` 记 run `50551039309` 的 head 为 `861bbfcc`；GitHub API 实查该 run `head_sha=40bbf219…`（23:00:19Z，run 创建 23:00:23Z），`861bbfcc` 提交于 23:33:41Z、晚于该 run，`d0665be6`（23:45:21Z）也在其后。**读数 `641/0/0/30` 仍成立**，仅 head/基线表述不准；建议台账单订正。
3. **mapped 前置**：`DA225:1993/2021` 与 `C2-B4/REPORT.md:166-168` 称「产品侧从未调用 `gn_mem_mapped_register`（内核只有 unmap）」。当前树：`ghidra_native_db.h:2739` 已导出 register、`mem_mapped.rs:544` 有实现、`NativeMemoryView.java:940` 有绑定（`setMappedSubs` 在 `:1368`，零调用点），且 C2h 起内核在镜像提交时**自派生 mapped 记录**（`ffi_mem.rs:955/1077/1239`；`MemoryBlockDB` 的 `pushNativeMappedSubs` 已删除，`STAGE-INDEX.md:346`）。故「未接 register ⇒ 不可接通」不能再作阻塞理由，收口路径改为「先对拍」。

---

## 二、第二件：LS-3 关账落字

### 2.1 结论

**「片内已无工作，只缺关账落字」属实 ⇒ 已补关账条目**（未停）。新增条目：`decision-log-da153-slices.md` 的「`DA-待发号`（`LS-3` 片级关账）」。

### 2.2 核对依据

| 事实 | 证据 |
|---|---|
| 立案 / 范围 | `decision-log-da064-091-l2-definition.md:491-535`（立案段 `:517-527`） |
| `M1`/`M2` 完成 | `design/l2-slice-symbol-design.md:61-89`；`DA82`（`decision-log-da064-091-l2-definition.md:539-568`） |
| `M3` 债务记账、结论「不再有片内工作」 | `DA111`（`decision-log-da092-119-code-merge.md:1125-1136`，结论 `:1133`） |
| `§8` 六项待勘定全答 | `design/l2-slice-symbol-design.md:132-141` |
| `T2` 三笔均已单独收口 | `DA129`（C2-b「视为满足」，`decision-log-da120-152-slices.md:374-378`）、`DA158`（翻默认，`:1246`）、`DA166`（「T2 后续已全部闭合」，`:1478`） |
| 片内无工作（再次确认） | `DA166`：`decision-log-da120-152-slices.md:1477` |

### 2.3 五条退出判据的证据（条目 §二）

| # | 证据 |
|---|---|
| 1 | `design/l2-slice-symbol-design.md:296-310`（§9.9）：`Symbols` 11,487 行两腿 `fnv=655ed9c8e4bb3fe9`；`Label History` 11,502 行 `361edc942f37ea37`；`evidence/l1-mem/20261208-symbol-trace/` |
| 2 | `TableKeyPolicyDifferentialTest.java:29-43`（D2 删除不复用键号 / D5 迭代器失效 / D6 回滚后可复用键号）、`:98-99`；`SymbolTransactionRollbackTest.java:28-45`（单事务回滚 / 嵌套延迟回滚）。**表级差分 + 符号回滚，不冒充符号域专用单** |
| 3 | `evidence/l1-mem/20261208-symbol-xread/analysis.md:24-38`（`Symbols` 五次观测同摘要） |
| 4 | 同文件 `:29`、`:36`（`dbdump` 与 Java 同摘要） |
| 5 | 2026-12-23 run `51204098689`：DB `643/0/0/30`、SM `1225/0/0/4`，`failureSet=[]`、`new=0 gone=0`（`evidence/20261223-m3/nondegradation-observed.json`） |

### 2.4 如实列出、但不计入关账的项（条目 §四）

1. **契约 §10 无 `LS-3` 条款**（`STAGE-INDEX.md:63/286`）。按 §10 门槛（`contract:246-247`，只有「动内核侧」才须登记），`LS-3` 未新增内核义务，不构成义务缺口；是否补写由 DA64 评审裁定，本单不自造条款。
2. **`DA166` 两条登记残余**：核对后**一条已消解、一条仍在**——
   - `releaseNativeHandles()`：`DA166:1479` 记「零调用点」已不成立；`Table.java:220-228`（R3 修复）已调用 `indexTable.releaseNativeHandles()`（定义 `IndexTable.java:183`、`FieldIndexTable.java:392`）；
   - `prime()`：定义在 `NativeIndexFieldIterator.java:398`、`NativePrimaryKeyIterator.java:163`，全仓零调用，仍为残余。
3. **判据 1「116 行级别」表述与实测不符**（实测是全表摘要 11,487 / 11,502 行）；已在片设计 §5 加订正注，不改判据语义。
4. **判据 2 的证据挂接缺口**：表级差分与符号回滚测试未被片设计引用；本次只回填指针，不新造测试。
5. **文档状态陈旧**：`design/l2-slice-symbol-design.md:5`「提案 / M1 未开工」、`STAGE-INDEX.md:48`「提案」、`contract:181`「M3 只剩债务记账」——已随关账落字订正。

---

## 三、Patch 与验证

### 3.1 文件与行数（`git apply --numstat`）

```
4	4	docs/programdb/STAGE-INDEX.md
220	0	docs/programdb/decision-log-da153-slices.md
3	1	docs/programdb/decision-log.md
6	0	docs/programdb/design/l2-slice-code.md
8	1	docs/programdb/design/l2-slice-symbol-design.md
1	1	docs/programdb/rust-core-boundary-contract.md
6 files changed, 242 insertions(+), 7 deletions(-)
```

### 3.2 干净基线上的 `git apply --check` 原文

工作树先 `git checkout --` 复原到 `029fb9cf`（`git status` 仅剩本交付目录未跟踪），然后执行：

```
$ git apply --check -v ls2-ls3-docs/ls2-ls3-docs.patch
正在检查补丁 docs/programdb/STAGE-INDEX.md...
正在检查补丁 docs/programdb/decision-log-da153-slices.md...
正在检查补丁 docs/programdb/decision-log.md...
正在检查补丁 docs/programdb/design/l2-slice-code.md...
正在检查补丁 docs/programdb/design/l2-slice-symbol-design.md...
正在检查补丁 docs/programdb/rust-core-boundary-contract.md...
exit=0
```

`git diff --check`（生成补丁前）亦通过，无空白错误。

### 3.3 落点

| 文件 | 改动 |
|---|---|
| `docs/programdb/decision-log-da153-slices.md` | 新增两条 `DA-待发号` 条目（LS-2 解除 + LS-3 关账），共 +220 行 |
| `docs/programdb/decision-log.md` | 索引加两行；「未发号条目」7 条 → 9 条，列出两条建议号 |
| `docs/programdb/STAGE-INDEX.md` | §2 `LS-3` 行、§4.1 `LS-2`/`LS-3` 行状态；`:63` 更正 `LS-1` 已由 DA176 补齐 |
| `docs/programdb/design/l2-slice-code.md` | 新增 §8 收口状态 |
| `docs/programdb/design/l2-slice-symbol-design.md` | 文首状态、§4 关账指针、§5 证据挂接与「116 行」订正注 |
| `docs/programdb/rust-core-boundary-contract.md` | §5 `LS-3` 行状态追加关账；§10 不加条款 |

---

## 四、未发号与建议号段

- 当前最大正式号：`DA236`（2026-12-23 `LS-7` `M3` 关账）。
- 首个可用号：`DA237`（`decision-log.md:239`）。
- 本单两条正文均写 `DA-待发号`，**未占用号**。建议：LS-2 收口单 → `DA237`；LS-3 关账 → `DA238`。
- 发号权与「首个可用号」推进留给后续台账单。

## 五、查不到 / 卡点

1. `c2-232/clusters/K04.tsv` 未入库 ⇒ 10 条写侧影子的**逐条行号**查不到，只能给 `2+8` 组成与代码点。
2. `DA220` 记的 run `50551039309` head `861bbfcc` 与 API 实际 `head_sha=40bbf219` 不符（读数一致）；是否订正由台账单决定。
3. `DA206` 解除所依据的逐例 JUnit XML **未入库**（只在 GitHub artifact，id `17335865932`）；本报告已在 §1.2 给出 artifact 路径与读数，未把外部证据伪装成仓库文件。

## 六、硬约束遵守

- 只改 `docs/**` 六个文件；无产品 Java/Rust、无 ABI、无 `.gbf`、无开关默认变更。
- 未运行构建或 CI（`git apply --check` 与 `git diff --check` 属本地校验）。
- 未建 PR、未 push；工作树已复原为干净基线，仅保留本交付目录（未跟踪）。
