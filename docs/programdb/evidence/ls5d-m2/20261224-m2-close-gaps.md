# `LS-5d` `M2` 关账（`M2c`）：判据不足，先停报缺口（未自造判据）

- 分支：`feat/ls5d-m2-close`（起点 `376731539b5df1eee0a018d9081c57906128617a` = `master`）
- 本文件性质：**阻断报告**。本单未执行三项取证、未改产品代码/判据/ABI/开关默认/`.gbf`/schema/`reloc/**`。
- 触发条件：派单口径「若设计对上述三项的定义不足以确定判据（阈值、容差、分母、腿的组合），先停下报缺口清单，不要自造判据」。
- 结论：**三项全部无法在现有设计下确定可执行判据**；其中第 3 项（`undo/redo strict`）在团队台账里仍是「待 owner 裁定」的开放项（`docs/programdb/decision-log-da153-slices.md:3641`），第 1 项的分母/腿名有定义但与 M3 归属重复，第 2 项只有契约层一句话、无分母。**不据此关 `M2`**。

## 0 设计要求复述（原文摘录，不改一字）

### 0.1 `§4.1` `M2` 行（`design/l2-slice-datatype-settings-design.md:286`）

> `M2` | 写路径取证（**行级**）：构造负载双腿（名索引 intern 1→2、同 association 多 name、跨 association 同 name、`null`/空串/`Long.MIN`/`-1`、区间删）+ 行写 + 索引维护写 + 跨引擎互读 + undo/redo strict；**只加计数与取证，不改任何写语义** | ① 四表写/删入口清单（枚举生产代码全部调用点）② 写/删计数（在 `M0` 类扩，仅开关开时累加、关态零影响）③ `write-trace` 基线（形态照 `M1` 的 `read-trace`）④ 关态等价证据；另 `store-manifest.json`、`source-hashes.json`、`wiring-counts.txt`、`report.md` | `M2a` 关账 + `M1` 关账 + 开关骨架 | **未开工**

### 0.2 `§4.1` `M3` 行（同文件 `:287`）

> `M3` | 出口取证：两语料 + 构造负载 digest 对、无 JVM 读回、非退化基线复跑 | `evidence/ls5d-m0/<YYYYMMDD>-m3/` 全量判据产物 | `M2` 关账 + 第二语料 `node.exe` 基线库（`A12`，DA226） | **未开工**

### 0.3 `§4.2` 的适用范围与相关判据原文（同文件 `:289`、`:317-327`）

- 标题原文：`### 4.2 M1 出口判据（2026-12-23 转正；原「草案，不作开工授权」字样作废）`（`:289`）。
  ⇒ `§4.2` 通篇是 **`M1` 出口判据**，不是 `M2` 出口判据。
- `C3` 原文（`:317-321`）：
  > **`C3` 构造负载行等价（硬门）**。落盘形态：**每腿独立工程副本 + 可写趟由 headless 趟末落盘**，
  > **不用 `DBHandle.saveAs`**（理由：`-process` 级读腿打不开独立 `.gbf`；脚本内 `save()` 与 headless
  > 事务锁冲突——`DA230` §六 偏差 1、§七 ③）。判定式：每腿在自己的工程副本上写负载后落盘，四表 `count>0`；
  > 两腿逐表 `count`/`keyfnv`/`bodyfnv` 逐字节相等；构造数据带 `LS5D-M1-CONSTRUCTED` 标记，不混入语料统计。
  > 分母＝4 表 × 2 腿 = **8 个单元/语料**（两语料各做一遍）；缺一腿记 `no_leg` ⇒ FAIL。负载形状见 §4.3。
- `C2` 原文要点（`:305-316`）：`(a) count(<主表>#0) == count(<主表>)`；`(b)` 多重集按 `AssociationID`
  64 位原值、无符号升序排序后逐元素相等；`(c)` 两腿 `count`/`keyfnv`/`bodyfnv` 逐字节同；
  分母＝2 张 `#0` × 2 语料 = **4 个单元**。
- `C4` 原文（`:322-323`）：首个 name 索引 == **1**；删主行后名表 digest **不变**；两腿名表 digest 同；
  分母＝2 张名表 × 2 腿 × 2 语料 = **8 个单元**。
- `C5` 原文（`:324-327`）：每腿在同一落盘库上对 main / index 各跑一次 `dbdump --verify`，两次 `exit 0`；
  四层 digest（表数/行数/逐键/逐体）；分母＝2 次 verify × 2 腿 × 2 语料 = **8 次**。
- 跨进程口径（`:296-299`）：
  > **跨进程口径（2026-12-24，`DA-待发号`）**：两次独立导入**不保证逐字节相同**（`Instance Settings` 的
  > `AssociationID` 与行键 `SettingsID` 配对顺序随分析期创建顺序变化，取值集合不变）；`C1` 的结构字段比较、
  > `C2`/`C3` 的 digest 比较均为**同库两腿**，跨进程只按 `AssociationID` 排序后的**归一化元组**比较。

### 0.4 `§4.3` 负载形状与腿名（同文件 `:365-386`）

- 腿名原文（`:367`）：`<leg>`=`java|native|switchoff`；`switchoff` 为五开关全 `false` 的单腿基线
  （`M1` 用，`nativeL2IndexRow` 必须显式钉 `false`）。
- 构造负载形状（`:376-381`，原文声明为「本片硬门，`M1`/`M2` 共用」）：
  ① ≥2 个 setting name（名索引 1、2）；② 同一 association 下 ≥2 个 name；③ 两个 association 共用同一 name；
  ④ `Long Value` 覆盖 `0` / `-1` / `Long.MIN_VALUE`；⑤ `String Value` 覆盖 `null` / 空串 / 非空（含前后空白）；
  ⑥ 两张主表都非空（`Instance Settings` 的 association 用地址键）；⑦ 区间删一次后两腿名表行数不变。
- 落盘形态（`:385-386`）：每腿独立工程副本、可写趟由 headless 在趟末落盘；不用 `DBHandle.saveAs`、脚本内不 `save()`。

### 0.5 `§1.4` 的 `undo/redo` 原文（同文件 `:115`）

> `M2` 必须用 DA214 的 **strict 形态**（undo 与 redo 之间不读中间态）验证 `Table`/索引句柄跨 undo/redo **可用**。

### 0.6 契约 `§10.9` 证据口径第 4 条（`rust-core-boundary-contract.md:955`）

> 4. **跨引擎互读**：内核写 → 关全部 native 开关重开同一 `.gbf`，Java B+ 树读回逐字节同；Java 写 → `dbdump` 同值。

### 0.7 台账里 `undo/redo strict` 的现状（`decision-log-da153-slices.md:3641`）

> - **待 owner 裁定**：① `M2` 开工排期（`M2a` 已闭、骨架已落）；② `M3` 是否拆出 `getRecords()`/`getRecords(min,max)`
>   的非计数重载（影响纯读口径与 `C6` 分母）；③ `write-trace` 字段是否照 `read-trace` 三列，或需增 `op`/`semantics` 列；
>   **④ `undo/redo strict` 是否仍纳入 `M2` 范围。**

### 0.8 M2b 已交付与未交付（`20261224-gaps.md:31-43`）

- 已交：写面清单、写/删计数、`write-trace` 基线、关态等价（PR #97 / `37673153`）。
- 未交：① 构造负载形状只出单腿 trace、无两腿 digest 对；④ 跨引擎互读未做；⑤ undo/redo strict 未做。

## 1 三项 × 四维（阈值 / 容差 / 分母 / 腿的组合）对照

| 项 | 判据出处 | 阈值 | 容差 | 分母 | 腿的组合 | 判定 |
|---|---|---|---|---|---|---|
| 1 构造负载双腿 digest 对 | `§4.2` `C3`（`:317-321`）+ `C2`（`:305-316`）+ `C4`（`:322-323`）+ `§4.3` ①–⑦ | 有（`count>0`；`count`/`keyfnv`/`bodyfnv` 逐字节同） | 有（逐字节，无容差） | 有（`C3` 8/语料、`C2` 4、`C4` 8） | **缺**（写腿/读腿的开关组合未定义，见 G-3） | **不可执行** |
| 2 跨引擎互读 | 契约 `§10.9` 证据口径 4（`:955`） | **部分**（「逐字节同」/「同值」，对象未定义，见 G-7） | 缺（未写是否允许无） | **缺**（无「分母＝…」） | **部分**（方向有；开关集合与 `#0` 是否入口径未定义，见 G-8） | **不可执行** |
| 3 undo/redo strict | `§1.4`（`:115`）；无 `§4.2` 条目 | **缺**（只写「句柄可用」，未写 digest 一致） | 缺 | 缺 | 缺 | **不可执行（且待 owner 裁定）** |

## 2 缺口清单（按阻断程度排序）

### A. 阻断项（必须先由 owner 裁定，才能确定判据）

1. **`G-1` `M2` 没有出口判据表。** `§4.2` 标题与正文通篇限定为 `M1` 出口判据（`:289`），
   `§4.1` `M2` 行只列「内容 + 交付物」，未给 `M2` 的判定式、独立布尔与分母。派单要求「`M2` 关账」，
   但设计里没有可供关账的判据集合。**不得把 `§4.2` 的 `M1` 判据直接改名为 `M2` 判据**（那是改判据文本）。
2. **`G-2` 第 1 项的交付归属在 `M2` 与 `M3` 重复。** `§4.1` `M2` 行（`:286`）把「构造负载双腿」列为 `M2` 内容，
   `M3` 行（`:287`）又把「构造负载 digest 对」列为 `M3` 交付物；两行之间没有写边界（`M2` 交什么、
   `M3` 复跑什么）。按 `M2` 行的交付物清单（①②③④ + `store-manifest.json` 等）也没有 digest 对产物。
3. **`G-3` 第 1 项「两腿」的开关组合未定义。** `§4.3`（`:367`）只定义目录名 `java|native|switchoff`，
   且只为 `switchoff` 写了钉法（五开关全 `false`、`nativeL2IndexRow` 显式 `false`）；`java`/`native`
   两腿各自的五个开关取值（`nativeBufferMgr`/`nativeManaged`/`nativeTable`/`nativeL2IndexRow`/
   `nativeSettingsRowCodec`）没有逐项写明。另有层次混用：`C3` 的「每腿在自己的工程副本上写负载」
   指**写腿**，派单口径「同库两腿（Java oracle vs `dbdump --digest`）」指**读腿**；
   设计未写两写腿 × 两读腿的绑定关系（哪一读腿读哪一写腿的库、是否交叉）。
4. **`G-4` `LS5D-M1-CONSTRUCTED` 标记没有承载方式。** 四表 schema 固定为
   `[Long, Short, Long, String]` / `[String]`（`§1.1`、`§1.5`），没有可写标记的列；改 schema 触发
   `§5.3` 停车条件 1。全仓检索该字符串只命中设计一处（`design/l2-slice-datatype-settings-design.md:320`），
   没有工具/报告落点约定。「不混入语料统计」因此无法执行。
5. **`G-5` 负载形状不含派单要求的「批量清空」。** `§4.3` ①–⑦ 只要求「区间删一次」（⑦），
   没有 `removeAllSettingsRecords`（`bulkClears`）项；而该形状被明文声明为「本片硬门」。
   派单要求覆盖「批量清空」属对硬门形状的扩项；扩项不是放宽，但需 owner 确认是否修订 `§4.3` 文本，
   否则证据无法与设计逐条对齐。
6. **`G-6` 第 2 项没有分母。** 契约 `§10.9` 证据口径 4（`:955`）只写两方向做法与「逐字节同」，
   没有「分母＝…」。无法确定 PASS 的最小单元集：4 表还是含 2 张 `#0`（6 条）？每方向？每语料？
   对照 `C5` 明确给了「8 次」，互读没有对应口径。
7. **`G-7` 第 2 项「逐字节同」的比较对象未定义。** 是 Java 读回的行字节 vs 原生写入前的输入字节，
   还是 vs `dbdump` 的输出？是否含行键/记录长度/free space/chained 体？用 `dbdump --verify`
   还是 `--digest`？`C3` 用 `count`/`keyfnv`/`bodyfnv`，互读用「逐字节」，两者的换算关系未写。
8. **`G-8` 第 2 项「关全部 native 开关」的集合未写。** 当前共五个开关：三个全局
   （`nativeTable`/`nativeBufferMgr`/`nativeManaged`）+ `nativeL2IndexRow`（产品默认 `true`，DA158）
   + `nativeSettingsRowCodec`（默认 `false`）。`§4.3` 要求 `switchoff` 腿把 `nativeL2IndexRow`
   显式钉 `false`，但契约互读条只写「关全部」，是否含域开关 `nativeSettingsRowCodec`、
   关 `nativeL2IndexRow` 后索引读是否仍算同一「Java 腿」均未写明。
9. **`G-9` 第 3 项的判据目标与派单要求不同。** 设计只要求「`Table`/索引句柄跨 undo/redo **可用**」
   （`§1.4` `:115`），没有任何 digest 比较；派单要求「库内容与 digest 一致，不得放宽为『最终一致』」，
   这是**新增/收紧**判据，设计里没有对应判定式，不能由「可用」推出。
10. **`G-10` 第 3 项明写「待 owner 裁定」。** 最新台账 `:3641` 第 ④ 条仍是
    「`undo/redo strict` 是否仍纳入 `M2` 范围」；且同族两片已先例排除
    （`design/l2-slice-references-design.md:403-404`：「**`undo/redo strict` 未纳入本片 `M2` 出口判据**…
    不得据此判 `M2` PASS/FAIL」；`design/l2-slice-function-design.md:456`：「undo/redo strict 未纳入」）。
    本片无相反裁定。
11. **`G-11` 第 3 项基线/分母/腿未定义。** 未写 undo 后是否必须等于写前 digest、redo 后是否必须等于写后 digest；
    未写轮数、四表/`#0`/语料的分母、Java 会话内 oracle 与 native `dbdump` 的腿组合。
12. **`G-12` 第 3 项存在机制矛盾。** strict 要求「undo 与 redo 之间不读中间态」（DA214 §一），
    而「undo 后 digest 一致」必须读表；Java oracle `TableRawDigest` 走 `currentProgram.getDBHandle()`
    可读会话内库，但 native `dbdump` 只能读已落盘 `.gbf`，且 `ProgramDB` 的 undo 栈不落盘 ⇒
    「同库两腿」在 undo/redo 中途不可用。需要 owner 选定形态（例如只在 `redo` 后单点比较，
    或把 undo 阶段改成非 strict 的独立腿），二者都会改动判据/形态，不能由实施侧自选。
13. **`G-13` `M2` 的证据目录与腿名未定义。** `§4.3`（`:367`）的腿名面向 `M1`（`switchoff`）与
    `M3`（`legA-`/`legB-`）；`M2b` 已自定 `switchon`/`switchoff` 并登记为缺口
    （`20261224-gaps.md:21-23`，A4）。`M2c` 三件取证的目录/腿名/文件名没有设计依据，
    若再自定会形成第三套命名。

### B. 已定义、裁定后可执行的部分（本单未执行，避免与缺口混读）

- 第 1 项：`C3`/`C4`/`C2` 的判定式、分母、`AssociationID` 排序归一化、`§4.3` ①–⑦ 负载形状均已给定；
  只差 `G-2`/`G-3`/`G-4`/`G-5` 四项裁定。
- 第 2 项：契约 `§10.9` 证据口径 4 已给两方向与「逐字节同」；只差 `G-6`/`G-7`/`G-8`。
- 第 3 项：`§1.4` 只给了「strict 形态 + 句柄可用」；`G-9`–`G-12` 全部待定。

## 3 需要 owner 裁定的最小问题集（建议逐条回答后另立执行单）

| # | 问题 | 对应缺口 |
|---:|---|---|
| Q1 | `M2` 是否有独立出口判据？可否直接复用 `C2`/`C3`/`C4`（并把 `C5` 的 verify 移到互读项）？ | `G-1` |
| Q2 | 构造负载 digest 对归 `M2` 还是 `M3`？若 `M2` 交，是否同步修订 `§4.1` `M3` 行？ | `G-2` |
| Q3 | 两写腿、两读腿各自的五个开关取值（逐项），以及绑定/交叉关系？ | `G-3` |
| Q4 | `LS5D-M1-CONSTRUCTED` 的承载方式（evidence 标签 / 文件名前缀 / 报告字段；行内不可用）？ | `G-4` |
| Q5 | 负载是否加入「批量清空」？若加，是修订 `§4.3` ①–⑦ 还是作为附加形状单列？ | `G-5` |
| Q6 | 互读的分母（4 表 / 6 条含 `#0` / 每方向 / 每语料）与判定工具（`--verify` / `--digest` / 行级导出）？ | `G-6`、`G-7` |
| Q7 | 「关全部 native 开关」是否含 `nativeL2IndexRow` 与 `nativeSettingsRowCodec`？ | `G-8` |
| Q8 | `undo/redo strict` 是否纳入 `M2`？若纳入：比较点（写后 vs undo 后 vs redo 后）、轮数、分母、腿；以及「strict 不读中间态」与「undo 后 digest」如何共存？ | `G-9`–`G-12` |
| Q9 | `M2` 证据目录与腿名（沿用 `switchon`/`switchoff`，还是新定义）？ | `G-13` |

## 4 本单自检（未做与未改）

- 未改产品代码；未改 `GN_ABI_VERSION`（仍 `0x0001_0006`）；未新增 downcall；未动 `.gbf` 布局/schema/列序/列类型；
  未碰 `reloc/**`；未改任何判据脚本（`check-thin-shell.ps1`、`thin-shell-baseline.json`、
  `thin-shell-exemptions.md` 及 `§4.2` 六条判据原文）；开关默认仍 `false`（`SettingsNativeRowSwitch.ENABLED_PROP`
  解析默认 `"false"`，`:127`）。
- 未生成 `.gbf`/`project/`/`corpus/` 等可再生大文件；仓库只增本报告。
- **未跑重门禁**：本单无代码改动，`cargo fmt`/`cargo test`/`check-header-exports.ps1`/`check-thin-shell.ps1`/
  `proxygen --check`/`mem-regression`/`:DB:test`/`:SoftwareModeling:test` 的读数不应因本单变化；
  `M2b` 的 `:DB:test` **645/0/0/30**、`:SoftwareModeling:test` **1248/0/0/4** 仍是当前基线（引用，不冒充本单实测）。
  这是「无代码可门禁」，不是 ENV-GAP（JDK 25 / pwsh / Rust 工具链在 `/home/trae/toolchain` 可用）。

## 5 一句话

`M2` 关账的三项里，第 1 项缺「写腿/读腿开关组合 + 标记承载 + 批量清空形状 + `M2`/`M3` 归属」，
第 2 项缺「分母 + 比较对象 + 开关集合」，第 3 项在设计与台账里仍是「句柄可用」且「待 owner 裁定」；
按派单口径停在缺口清单，不自造阈值、容差、分母或腿组合，也不据此宣布 `M2` 关账。
