# `LS-6` `M2`（产品接线）准入核查：**停车报缺口**，未写代码

- 基线：`master` `738d37ff043a90a8badd562ea9f9fb74b3e31dda`（`Merge pull request #67 … da231-ls7-m1-close`）
- 本单形态：**只读核查 + 缺口报告**。工作树无代码改动，无 patch，无 `git apply --check` 对象。
- 结论：委托单列出的四条停车条件中 **A / B / C 三条成立、D 部分成立** ⇒ 按指令**停手**，不进入实现。
  根因不是「设计写得糙」，而是**本片设计原文对 `M2` 只写到「要取证什么」，没写「接到哪里、怎么算过、两腿怎么跑、写被拒怎么记账」**。

---

## 1 四条停车条件逐条判定

| # | 条件 | 判定 | 依据（`design/l2-slice-function-design.md` 为基准，另有标注） |
|---:|---|---|---|
| A | `M2` 出口判据没写清 | **成立** | §4.1 `M2` 行（`:402`）只有「做什么 + 4 个交付物名 + 依赖 + 未开工」，**无判据枚举**；§4.2 标题原文是「验收判据（**`M3` 出口**，五条）」（`:427`），紧随其后的附加不变量原文自述「**非出口判据**，但 `M1`/`M2` 必查」（`:441`）⇒ `M2` 只有「必查项」，没有「关账判据」。交付物里的 `wiring-counts.txt` 只有文件名，**没有内容口径**（对照 `LS-8` §4.1 `M2` 行原文写明的 `rowWrites`/`maintenanceWrites`/`fallbackWarnings`，`design/l2-slice-relocation-design.md:254`）。 |
| B | 开关该接到哪个类/方法没定 | **成立** | §3.3 标题是「**读**路径接点」（`:325`）、§3.4 是「**写**路径接点」（`:337`）——两者都是**既有行为的调用点盘点**（供 `M1` trace 覆盖 / 写路径现状描述），**没有一句**说「开关/计数接到这些方法上」。§3.8 反而把 `M0` 形态钉成「**产品零调用点**」（`:390-391`）；并写「若 `M2` 需要 `forSchema`，**按 §5.2 停车条件另立单，不夹带**」（`:382-383`）——而 §5.2 九条停车条件里**没有** `forSchema` 这一条，**指针悬空**。对照 `LS-8`：其设计有专节「§3.3 Java 侧接线点（若 `M0` 选方案 A）」，原文点名「**写**：唯一接点是 `RelocationDBAdapterV6.add`」（`design/l2-slice-relocation-design.md:198-200`），并由 `DA228` §一 落字「计数放在 `RelocationNativeRowSwitch`……`rowWrites` / `reads` / `nativeDecodes` / `javaDecodes` 四项」。**本片无对应物**：全库检索 `decision-log*.md` 无任何 `LS-6` `M2` 范围裁定。 |
| C | 两腿该怎么构造没定 | **成立（就 `M2` 而言）** | §5.4 第 5 条原文：「构造负载形态（`Flags` 位组合分布、`Return Storage` null 比例、同址多函数、thunk 环）——**由 `M2` 定**」（`:503`）⇒ 设计自己承认未定。且设计写的落盘手段 `DBHandle.saveAs`（`:211`；契约 §10.7 证据口径 3）**已被 `DA230` §六 偏差 1 证伪**（「`-process` 级读腿打不开独立 `.gbf`」），`M1` 实际走「每腿独立工程副本 + 可写趟末落盘」——`M2` 的写腿比 `M1` 多一个「可写趟」，而 **`M1-A` 工具层是只读的**（§4.1 `M1-A` 行 `:400`「只做 `bash -n` / `py_compile` 级静态校验」「产品零接线」），**写腿工具无设计、无骨架**。 |
| D | 回退语义没定 | **部分成立** | 开关级回退已定：§5.3（`:489-493`）＋契约 §10.7 回退段（`:792-797`）＝关开关后测试树内对拍、字节不变。但委托单要求的「**明确拒绝并记账**」在本片**只覆盖两处**：索引维护写（§3.5 `:355-357`「任一侧失败只记计数并回退该条」）与读迭代器（`DA230` §一.2「`unsupportedIterators=1` 明确拒绝并记账」）。**`M2` 要做的四张主表行写/行删没有任何拒绝路径与计数的定义**：`LS-8` 的附加不变量有 `deleteRefused=0`（`design/l2-slice-relocation-design.md:318`），`LS-6` §4.2 附加不变量（`:441-442`）**没有对应项**，且本片**有** delete 调用面（`FunctionAdapterV3.removeFunctionRecord`）——不能照抄 `LS-8` 的「本域无 delete 调用面」。 |

> 判定口径说明：`B` 不是「文档没提 `FunctionAdapterV3` 等方法」，而是「**没有把开关的归属写成裁定**」。§3.4 的表读作「写路径现在长这样」成立，读作「`M2` 就在这里接线」则是**推断**，不是原文。委托单明确要求「按本片设计原文」，故只能停。

---

## 2 缺口明细（可直接进 `M2` 准入单）

### G1 `M2` 出口判据缺失
- 现状：`M2` 的义务散落在四处——§4.1 行（`:402`，做啥）、§3.5（`:356-357`，索引行数 == 主表行数、`fallbackWarnings=0`）、§3.6（`:359-364`，事务形态 + undo/redo strict）、§4.2 附加不变量（`:441-442`，三项）。
- 缺：**过/不过的判定式**（几腿、几语料、每项阈值、失败如何记）、以及 `wiring-counts.txt` 的字段集与「0 是否算通过」的口径（见 G5）。
- 影响：若我按 `LS-8` 形态自拟，等于**自定出口判据**，违反「不擅自扩大范围」。

### G2 开关接线点缺失（含 `forSchema` 的悬空指针）
- 现状：`FunctionNativeRowSwitch` 只有 `ENABLED_PROP` + `isEnabled()`（`Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/function/FunctionNativeRowSwitch.java:35-45`），**类注释自述**「M0 ships the switch skeleton only: nothing in product code reads it」（`:21-23`）；单测 4 例。
- 缺：① 接哪个/哪几个 adapter 方法；② 计数集合与语义；③ 计数归属（`FunctionNativeRowSwitch` 静态量 vs `db` 层全局量）；④ `forSchema` 是否随 `M2` 落地（§3.8 `:382-383` 要求「另立单」，但 §5.2 无此条 ⇒ 需先补裁定）。
- 注：**开关本身不选择存储路径**（§3.2 `:314-321`、§3.8 `:377-379`：真走内核靠全局三开关），所以本片 `M2` 的「产品接线」在语义上**只能是归因/计数**——这一点与 `LS-8` 范围 A 同形，但**本片没有对应的范围裁定**。

### G3 写腿（两腿构造）缺失
- 现状：`M1` 工具在 `docs/programdb/tools/ls6-m1/`，三支脚本均**只读**；`M1` 的「两腿」差异面是 `-Dghidra.db.nativeL2IndexRow.enabled` + `-Dghidra.db.nativeFunctionRowCodec.enabled`（`run-ls6-function-pair.sh:71`）。
- 缺：`M2` 需要**先写后读**：写入趟用什么进程形态、副本怎么隔离、`saveAs` 替代方案是否沿用 `DA230` §六 偏差 1 的做法、写腿脚本是新写还是扩 `M1` 三支、构造数据如何与语料行隔离（`M1` 用 `LS6M1-CONSTRUCTED` 标记，`M2` 是否沿用同一标记/新标记）。
- 影响：这是**工具层**工作，量级不小于 `M1-A`；不先定会与「产品接线」混在一单里。

### G4 行写/行删的「明确拒绝并记账」未定
- 缺：`Function Data` / `Thunk Functions` / `Function Tags` / `Function Tag Map` 四表在 native 侧拒绝（schema 不匹配、键形状不符、索引维护失败）时的**计数名与落点**。`LS-8` 用的是 `deleteRefused`；本片尚未定义对应物，`M2` 若自行新增计数名，会与 `DA230`「`fallbackWarnings` 只作归因、不按域虚构数字」的口径打架。

### G5 两处计数口径的文字冲突（需一句裁定）
- §3.5 原文：「`M2` 必须断言「索引行数 == 主表行数」且 **`fallbackWarnings=0`**，否则不能宣称写路径等价」（`:356-357`）。
- `DA230` §一.1 原文：「`fallbackWarnings` 按「native 腿归因、java 腿结构性 0」记……**`fallbackWarnings` 的那个 0 是空真值，既不作为证据、也不算失败**」。
- 两句在「java 腿的 `fallbackWarnings=0` 能否充当断言」上直接相反。`M2` 的 `wiring-counts.txt` 必然要引用其一，**必须先裁**（建议按 `DA230`，并把 §3.5 该句改为「native 腿 `fallbackWarnings=0`」；属 docs 订正，不由 `M2` 代码单夹带）。

---

## 3 已经定死的口径（裁定后可直接用，不必重开）

| 项 | 口径 | 出处 |
|---|---|---|
| 开关名/默认 | `ghidra.db.nativeFunctionRowCodec.enabled`，默认 `false`；trim 后解析，非布尔按 `false` | §3.8 `:376`；`FunctionNativeRowSwitch.java:35-45`；DA219 裁决 5（`decision-log-da153-slices.md:1467`） |
| 开关语义 | **域分类/取证门，不是第二存储路径选择器**；单独开零行为变化 | §3.8 `:377-379`；契约 §10.7 回退段 |
| ABI | 不新增导出、不改既有签名，`GN_ABI_VERSION` 保持 `0x0001_0006` | §3.7 `:366-372`；契约 §10.7 不变量 7 |
| `.gbf` | 不改布局 / schema 版本 / 列序 / 列型 | §5.2 第 1 条 `:478` |
| 事件 | 行写下沉、事件留壳，E1–E11 类型/顺序/参数不变 | §1.4 `:114-115`；契约 §10.7 不变量 4 |
| 删除 | 只做行级 `deleteRecord`，不迁级联编排 | §1.6 `:135-138`；§2.5 `:262` |
| 索引 | `M2` 必断言「索引行数 == 主表行数」 | §3.5 `:356-357` |
| undo/redo | DA214 strict 形态（undo 与 redo 之间不读） | §3.6 `:364` |
| 键 | 函数两表键 = `symbolID`（K1），内核不得分配/校验 | §1.2 `:68-74`；§5.2 第 4 条 |
| 计数归因 | native 腿归因；java 腿结构性 0 为空真值；`unsupportedIterators` 单列 | DA230 §一.1/§一.2（`decision-log-da153-slices.md:2529-2535`） |
| `forSchema` 匹配规则 | 四表各自的「键名 + 列型序列 + 列名序列」已写全 | §3.8 `:384-389` |

---

## 4 需要裁定的事项（建议选项，供 owner 一次拍定）

| # | 待裁 | 选项 | 影响 / 风险 |
|---:|---|---|---|
| D1 | `M2` 的**范围** | **A**：只做计数接线（四表四个 adapter 全接，`LS-8` 范围 A 同形）<br>**B**：只接 `Function Data` + `Thunk Functions`（`symbolID` 键两表，标签两表留 `M3`）<br>**C**：不接线，`M2` 只出写腿工具与证据，计数继续由 `db` 层全局量承担（同 `M1` 的 `DB-COUNTERS` 做法） | A 面最宽（4 adapter / 9 个写方法 / 2 个索引兄弟），单 PR 过大；B 与 K1 主线一致、可先收口；C 最小但 `wiring-counts.txt` 会退化成 `db` 层全局量，与 `LS-8` 形态不同源，需在报告里显式声明 |
| D2 | **接线点 + 计数集** | 若选 A/B：照 `LS-8` 四点（`rowWrites`/`reads`/`nativeDecodes`/`javaDecodes`）＋本片新增拒绝项（见 D5）；接线点 = §3.4 表所列 adapter 方法 | 若不点名方法与计数，`M2` 无法自证「接了哪几处」 |
| D3 | **`M2` 出口判据** | 建议显式三条：① 四表行写后逐表 digest 两腿同；② 索引行数 == 主表行数（有索引兄弟两表）；③ undo/redo strict 后可点查；并把 §3.5 的 `fallbackWarnings=0` 限定 native 腿 | 缺这条，`M2` 关账无锚点 |
| D4 | **写腿构造** | 沿用 `DA230` §六 偏差 1 的「独立工程副本 + 可写趟末落盘」，并明确写腿脚本归属（新建 `run-ls6-function-writepair.sh` vs 扩 `M1` 三支） | 涉及 `M1` 工具面改动，需说明「不改 `M1` 已关账证据」 |
| D5 | **拒绝记账** | 新增 `writeRefused` / `deleteRefused`（名称二选一）并入 `wiring-counts.txt`，与 `fallbackWarnings` **并列不合并** | 不新增则违反「明确拒绝并记账」；新增需确认不与 `DA230`「不按域虚构数字」冲突（这两项是**事件计数**而非**fallback 归因**，可分离） |
| D6 | **`forSchema` 归属** | 随 `M2` 落地（并补 §5.2 缺项）vs 另立 `M2` 前的独立小单 | 现文本「另立单」但 `§5.2` 无对应停车条件，属文档缺陷；不裁则 `M2` 无法写分类器 |

> D1–D6 里 **D1/D2/D3 是硬前置**（不定就无法写代码）；D4/D5 影响工具层与计数面；D6 是文字缺陷。

---

## 5 接线点候选清单（**设计未定**，仅供裁定后取用）

设计未指定接线点，以下是 §3.4（`:337-346`）与 §3.6（`:359-364`）盘点出的**全部**写/读接点，供 D2 选择时点名（行号为本单只读核对所得）：

| 表 | 组件 | 方法（行） | 归属开关/计数（未定） |
|---|---|---|---|
| `Function Data` | `FunctionAdapterV3` | `createFunctionRecord`(`:114`)、`updateFunctionRecord`(`:106`)、`removeFunctionRecord`(`:90`)、`iterateFunctionRecords`(`:129`)、`getRecordCount`(`:83`) | 待裁 |
| `Thunk Functions` | `ThunkFunctionAdapterV0` | `createThunkRecord`(`:91`)、`updateThunkRecord`(`:86`)、`removeThunkRecord`(`:81`)、`iterateThunkRecords()`(`:65`)、`iterateThunkRecords(long)`(`:70`，走 `indexIterator` → `Thunk Functions#0`) | 待裁 |
| `Function Tags` | `FunctionTagAdapterV0` | `createTagRecord`(`:84`)、`updateRecord`(`:132`)、`removeTagRecord`(`:101`)、惰性建表 `:136-141` | 待裁 |
| `Function Tag Map` | `FunctionTagMappingAdapterV0` | `createFunctionTagRecord`(`:96`)、`removeFunctionTagRecord(long,long)`(`:108`)、`removeFunctionTagRecord(long)`(`:119`)、索引兄弟 `:173` | 待裁 |

一处必须写进裁定的事实：**`Function Data` / `Function Tags` 没有索引兄弟**（`FunctionAdapterV3.java:53`、`FunctionTagAdapterV0.java:138` 均不带 `new int[]`），所以「索引行数 == 主表行数」只对 `Thunk Functions#0` / `Function Tag Map#0` 两处成立，不能对四表统一断言。

---

## 6 `M2` 出口判据：现有原文摘录（全量，含缺失说明）

1. **`M2` 里程碑行**（`design/l2-slice-function-design.md:402`）：
   > `` `M2` | 写路径取证（**行级**）：构造负载双腿（`Flags` 八位组合、`Return Storage` null/非 null、`Calling Convention ID` 0/2/255、thunk 正反向、标签+映射增删）、索引维护写、跨引擎互读、undo/redo strict | `store-manifest.json`、`source-hashes.json`、`wiring-counts.txt`、`report.md` | `M1` 关账 | **未开工** ``
2. **验收判据标题**（`:427`）：
   > `### 4.2 验收判据（M3 出口，五条）`
3. **附加不变量**（`:441-442`）：
   > 附加不变量（非出口判据，但 `M1`/`M2` 必查）：`fallbackWarnings=0`；`Thunk Functions#0` 与 `Function Tag Map#0` 的索引行数 == 主表行数；`Function Data` / `Thunk Functions` 的键**不出现**由内核新分配的记录号（K1，§1.2）。
4. **§3.5 写路径断言**（`:356-357`）：
   > `M2` 必须断言「索引行数 == 主表行数」且 `fallbackWarnings=0`，否则不能宣称写路径等价（同 `LS-8` §5.1 风险 4）。
5. **§3.6 事务与 undo**（`:362-364`）：
   > `M2` 的事务形态：所有写点在 `lock.write()` 内……`putRecord`/`deleteRecord` 与索引维护同属调用方事务。
   > undo/redo：`M2` 用 strict 形态（undo 与 redo 之间不读）验证行与索引句柄；DA214 的 `releaseNativeHandles` 是前置。
6. **准入表**（`:223`）：
   > `M2` 写路径（行级） | **不可以** | ① 闭 + `M1` 关账 | 写后读回必须在与判据同口径的语料上判；删除只做**行级**（§1.6）

**缺失（本单核心）**：以上五处没有一处给出「`M2` 关账 = 满足 X/Y/Z」的**判定式**；`wiring-counts.txt` 的**字段集**未定义；写被拒时的**记账项**未定义。⇒ 停车条件 A 成立。

---

## 7 本次实际动作与静态校验

- 代码改动：**0 文件**。未新增/修改任何 `.java`、`.sh`、`.gradle`、`docs/` 文件。
- patch：**不产出**（`git apply --check` 不适用，无 patch 可检）；`bash -n` 无对象（未新增脚本）。
- 只读核对清单（15 项）：片设计 §1–§6；契约 §10.7；`DA219`/`DA228`/`DA230` 条目；`STAGE-INDEX.md` `LS-6` 两行；`LS-6` `M0` 盘点；`LS-8` 片设计 §3.3/§4.1/§4.2.1；`FunctionNativeRowSwitch.java`；`RelocationNativeRowSwitch.java`；`RelocationDBAdapterV6.java`；`FunctionAdapterV3.java`；`ThunkFunctionAdapterV0.java`；`FunctionTagAdapterV0.java`；`FunctionTagMappingAdapterV0.java`；`docs/programdb/tools/ls6-m1/`（三支脚本 + 探针 + README 目录面）。
- 工作树状态：核查前后 `git status` 除本报告目录（`ls6-m2/`，未跟踪）外无变化；未切分支、未 commit、未 push。

## 8 裁定后的最短实现路径（供派单参考，不含时间估计）

1. 补 `D1–D3` 裁定 → 在片设计里补一节「§3.9 `M2` 接线点与计数（范围 X）」，把接线点、计数集、出口判定式写成正文。
2. 补 `D6` → 决定 `forSchema` 随 `M2` 落还是独立小单；同时把 §3.8 的悬空指针指向具体停车条件或新条目。
3. 补 `D5` → 定拒绝计数名，并在 §4.2 附加不变量加一行（避免 `LS-8` 的 `deleteRefused` 被误照抄成「本域无 delete」）。
4. 补 `D4` → 定写腿脚本归属；写腿工具可先于产品接线单独合入（与 `M1-A` 同形：产品零接线）。
5. 上述齐备后，产品接线本身是小改：`FunctionNativeRowSwitch` 加分类器 + 计数，四个 adapter 在 `putRecord`/`deleteRecord` 返回后计数（**放在 `putRecord` 之后**，与 `RelocationDBAdapterV6.add` 的 `recordRowWrite()` 同法，拒绝路径不计数而是抛/记拒绝项），配一个 wiring 测试断言「开关关 → 计数不动」。
