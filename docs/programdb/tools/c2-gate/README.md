# C2 薄壳门禁的两个分母：577（历史口径）与 928（现行分母）

本文件校准 C2 债务口径里长期混用的两个数字：**577** 与 **928**。二者都出自同一支脚本
`docs/programdb/tools/check-thin-shell.ps1` 的 `unexempted` 字段，但**扫描集合、豁免表状态、跑的提交都不同**，
既不能相减也不能相除。本单结论：**577 不再作为分母**，现行分母是 **928 / 36 文件**（Ratchet 基线条目 573，条目计数和 928）。

- 校准基线：`master f22b43db0a6ca400ed15db200e618c601d7ffece`（PR #27 `docs/da223` 合并提交）
- 性质：**docs-only**。未改门禁脚本、未改豁免表、未改 Ratchet 基线、未改任何开关默认、未 push。
- 决策条目：`DA224`（`docs/programdb/decision-log-da153-slices.md`）
- 标注约定：**【实测】** = 本单在本地实跑/实算；**【引用】** = 从既有文档/证据读取，本单未复算。

---

## 1. 结论

【实测】

| 口径 | 读数 | 跑的提交 | 扫描集合 | 性质 |
|---|---|---|---|---|
| **577** | `total=797 exempted=220 unexempted=577 files=5` | `c907167636`（C2h 落地提交） | 5 个 Java 文件（C2 薄壳壳侧） | **历史快照**；C2h（DA193）当时的未豁免命中数 |
| **928** | `total=929 exempted=1 unexempted=928 files=36` | `f22b43db`（本单基线） | 36 个 Java 文件（`mem/**/*.java` 32 + 3 个 DB 桥类 + `db.Table`） | **现行分母**；master 当前门禁读数 |
| 573 | `RATCHET … baseline=573` | `f22b43db` | 同上 | Ratchet **基线条目数**（`file`/`owner`/`rule` 键数），**不是命中数** |

三条硬结论：

1. **现行分母＝928**（`unexempted`，36 文件）。配套的 Ratchet 基线条目 573 只是键数，其 `entries[].count` 求和恰为 928。
2. **577 不再作为分母**：它只覆盖 5 个文件、且是 C2h 之后那一刻的快照；当前 master 上已不存在这 5 个文件的扫描集合。
3. **928 不是「577 长大了」**：两个数之间没有可解释的差量关系（范围 5→36、豁免表 220→1、同名 owner 被拆成 `*Base/*Wire/*Handle`）。

> **更新（DA225，2026-12-20）**：C2 内核批 B1–B4 落账后**现行读数是 857**（`unexempted=857`，36 文件不变；
> 928 → 892 → 873 → 859 → 857，四批 gate-delta 合计 −71）。本文件 §4 的 `928` 保留为**分母校准与逐批复现的基线**，
> 不是今天的债务读数；写现状一律用「C2 577（历史口径，见 DA224）/现行 928→857（DA225）」。

---

## 2. 两个分母各是什么

门禁输出的一行四元组（本字段定义以脚本 `:903-904` 为准）：

```text
SUMMARY total=<全部命中> exempted=<被豁免登记抵掉> unexempted=<未豁免命中> r8PublicOracle=<R8> unclassified=<未分类文件> files=<扫描文件数> registerEntries=<豁免表行数> staleEntries=<失效登记数>
```

- **`unexempted`（本文件两个分母的来源）**：`R1`–`R7` 规则命中里，**没有被豁免表某一行抵扣**的行数。一行命中可以同时落多条规则，因此它是「命中行×规则」计数，不是 Java 行数。
- **`total`**：抵扣前的全部命中；恒有 `total = exempted + unexempted`。`R8`（公开 oracle 钩子）与 `ROLE`（未分类文件）属硬失败、**从不参与豁免匹配**，因此必定落在 `unexempted` 里（当前 `r8PublicOracle=0`、`unclassified=0`）。
- **Ratchet 基线 `entryCount`**：`thin-shell-baseline.json` 里 `file`/`owner`/`rule` 三元键的**条数**；每个键带 `count`（该键的未豁免命中数）。**键数 ≠ 命中数**，两者只在「每个键恰好 1 条命中」时才相等。

**577**（【实测】，见 §5）= C2h 提交 `c907167636` 上、**5 个文件**范围内的 `unexempted`。
**928**（【实测】，见 §4）= `f22b43db` 上、**36 个文件**范围内的 `unexempted`。

> 577 的五类拆分（不用做 299 / 可自动 21 / 需内核 232 / 需语料 0 / 需 owner 25）是**引用**自 C2 577 摸底报告，
> 属历史口径下的分桶，本单未重新分桶，也不随分母切换而自动适用；它只解释「577 内部长什么样」，不参与现行分母计算。

---

## 3. 为什么两个数不同

三条机制，按影响大小排列：

### 3.1 扫描集合从 5 个文件扩到 36 个文件（主因）

脚本把扫描集合写成**目录级**（`mem/**/*.java` 全量 + 3 个 DB 桥类 + `db.Table` 的 R8-only 扫描），
新增文件会自动进集合、且未分类文件直接 FAIL（脚本 `:79-91`、`:513-521`）。C2h 之后：

| 阶段 | 扫描集合 | `files` |
|---|---|---:|
| C2h（`c907167636`） | 5 个写死的源文件 | 5 |
| 现行（`f22b43db`） | `mem/**/*.java` 32 + `NativeMemoryView` + `NativeMemBindings` + `NativeEventDispatcher` + `db.Table` | 36 |

集合里今天包含**不属于 C2 原始 5 文件范围**的面：`MemoryMapDBAdapter` / `…V0` / `…V1` / `…V2`、`FileBytesAdapter*`、
`FileBytes`、`NativeEventDispatcher`、各 `*SubMemoryBlock` 等（LS-2/LS-4 邻近面）。

### 3.2 豁免表从「10 行抵 220 条」变成「4 行抵 1 条」

| 项 | C2h | 现行 |
|---|---:|---:|
| `registerEntries` | 10 | **4**（只剩 C2-06..C2-09） |
| `exempted` | 220 | **1**（C2-08 命中 1 条） |
| `staleEntries` | 0 | **3**（C2-06 / C2-07 / C2-09） |

- C2-01..C2-05 与 C2-10 六行已在 C7 收口时按登记删除（见 `thin-shell-exemptions.md` 表下注）。
- C2-06/07/09 失效的机制是**文件改名**：Mode B 把 `MemoryMapDB.java` / `MemoryBlockDB.java` 拆成
  `*Base.java` / `*Wire.java` / `*Handle.java`，而豁免行按 **basename** 精确匹配（脚本 `:759`），
  这些行仍指向旧 basename，于是全部 stale。
- 因此「577 → 现在的同名 owner 未豁免数变多」**主要不是债务增长，而是豁免抵扣消失**（§3.3 表）。

### 3.3 同一批 owner 的文件被拆分，单文件读数不可跨期比较

【实测】C2h 的 5 个文件与今天的对应关系（现行按 `BY_FILE`/JSON 命中清单聚合）：

| C2h 文件 | C2h `total` | C2h `unexempted` | 今天的对应文件（未豁免） | 今天 `total` | 今天 `unexempted` |
|---|---:|---:|---|---:|---:|
| `MemoryMapDB.java` | 311 | 185 | `MemoryMapDB.java` 2 + `MemoryMapDBBase.java` 253 + `MemoryMapDBWire.java` 1 | 257 | 256 |
| `MemoryBlockDB.java` | 193 | 132 | `MemoryBlockDB.java` 4 + `MemoryBlockDBBase.java` 155 | 159 | 159 |
| `MemoryMapDBAdapterV3.java` | 46 | 46 | `…AdapterV3.java` 2 + `…AdapterV3Base.java` 48 + `…AdapterV3Wire.java` 2 | 52 | 52 |
| `NativeMemoryView.java` | 214 | 214 | `NativeMemoryView.java` | 158 | 158 |
| `JavaMemBlockStructureOracle.java` | 33 | 0（33 条全被豁免） | 已移至测试树 `src/test/…`，不在扫描集合 | 0 | 0 |
| **合计** | **797** | **577** | | **626** | **625** |

读法：

- **同 owner 家族、`total` 口径**：797 → 626（其中不含 oracle 的 4 文件为 764 → 626），是可比的「代码面变小」。
- **`unexempted` 口径**：577 → 625，差 +48，但同一家族 `total` 同时在降；差额来自 3.2 的豁免抵扣消失，不是新增回退。
- 其余 **303 条**分布在 C2 原始范围之外（`NativeEventDispatcher` 70、`MemoryMapDBAdapter` 31、`MemoryMapDBAdapterV0` 24、
  `FileBytesAdapterV0` 27、`FileBytesAdapter` 21、`MemoryMapDBAdapterV2` 17、子块类合计约 58 等），
  **不能整体算进 C2**；把它们与 577 相减会得出错误的「增长」。

### 3.4 一句话

> 577 是 **5 文件 × 220 条豁免抵扣** 下的快照；928 是 **36 文件 × 1 条豁免抵扣** 下的现状。
> 两者之间没有「同一把尺子」，所以 577 只能当历史口径，不能当分母。

---

## 4. 复现现行分母（928 / 36 文件）

### 4.1 环境

脚本是 PowerShell（`check-thin-shell.ps1`），仓库约定 Windows PowerShell 5.1+。
本次执行环境是 Linux 沙箱、**系统未装 `pwsh`**，按 PowerShell 官方 tar 包临时取 7.4.6 运行（不写入仓库）：

```bash
mkdir -p /tmp/pwsh && cd /tmp/pwsh
curl -sL -o ps.tar.gz https://github.com/PowerShell/PowerShell/releases/download/v7.4.6/powershell-7.4.6-linux-x64.tar.gz
tar zxf ps.tar.gz && chmod +x pwsh
./pwsh -NoProfile -Command '$PSVersionTable.PSVersion.ToString()'   # 7.4.6
```

- tar 包 sha256：`6f6015203c47806c5cc444c19d8ed019695e610fbd948154264bf9ca8e157561`（71,645,796 B）
- 平台：`Linux 6.18.5 x86_64`；脚本本身可离线运行（只读仓库源码，不联网、不编译）。

### 4.2 命令（在仓库根执行）

```bash
git rev-parse HEAD
# f22b43db0a6ca400ed15db200e618c601d7ffece
git status --porcelain | wc -l
# 0

# 正式门禁（Full 模式：命中即 FAIL）
pwsh -NoProfile -File docs/programdb/tools/check-thin-shell.ps1 \
  -Root /workspace/ghidra-mgtxldfs \
  -ReportPath /tmp/c2gate/run1-full.log
# exit 1

# 棘轮模式（对比已入库基线，输出基线条目数与 new/grown/stale）
pwsh -NoProfile -File docs/programdb/tools/check-thin-shell.ps1 \
  -Root /workspace/ghidra-mgtxldfs -Mode Ratchet \
  -ReportPath /tmp/c2gate/ratchet1.log
# exit 0

# 结构化命中清单（可选，用于逐文件聚合）
pwsh -NoProfile -File docs/programdb/tools/check-thin-shell.ps1 \
  -Root /workspace/ghidra-mgtxldfs -JsonOut /tmp/c2gate/hits.json \
  -ReportPath /tmp/c2gate/run4-full-json.log
# exit 1
```

### 4.3 实际输出

Full 模式【实测】：

```text
SUMMARY total=929 exempted=1 unexempted=928 r8PublicOracle=0 unclassified=0 files=36 registerEntries=4 staleEntries=3
BY_RULE R1=294 R2=93 R3=200 R4=97 R5=76 R7=169
RESULT FAIL: scopeA=0 unexempted=928 r8=0 unclassified=0; no silent exemption.
```

Ratchet 模式【实测】：

```text
SUMMARY total=929 exempted=1 unexempted=928 r8PublicOracle=0 unclassified=0 files=36 registerEntries=4 staleEntries=3
RATCHET new=0 grown=0 stale=0 unexempted=928 baseline=573
```

- Ratchet 模式 **exit 0**：当前树的未豁免命中与已入库基线**逐键一致**（无新增键、无增长键、无失效键）。
  这与 Full 模式的 exit 1 不矛盾——Full 模式沿用历史规则「只要还有未豁免命中就 FAIL」。
- 基线文件读数【实测】：`entryCount=573`，`entries` 实际 573 条，`sum(entries[].count)=928`，`generatedAt=2026-12-18`。

```bash
python3 -c "import json;d=json.load(open('docs/programdb/tools/thin-shell-baseline.json'));print(len(d['entries']),sum(e['count'] for e in d['entries']))"
# 573 928
```

### 4.4 稳定性

同一提交连跑 7 次（Full ×5，其中 1 次带 `-JsonOut`；Ratchet ×2），`SUMMARY` 与 `RATCHET` 行**逐字相同**，
`exit` 恒为 Full=1 / Ratchet=0。脚本只读源码、无时间戳/随机量进入计数，重复执行稳定。

---

## 5. 复现历史分母 577

### 5.1 为什么不能在 master 上直接复现

`577` 是 **5 个写死源文件**的扫描结果；master 已把这几个文件拆成 `*Base/*Wire/*Handle`，
且脚本的扫描集合已改为目录级（§3.1）。**当前仓库里不存在能复现 577 的输入组合**，
必须检出 C2h 提交后用该提交自带的脚本跑。

另：本工作区是**浅克隆**（`.git/shallow`，`git rev-list --count HEAD = 1`），历史提交不在本地，需另行克隆上游。

### 5.2 命令

```bash
git clone --filter=blob:none --no-checkout https://github.com/StandonJoyner/ghidra.git /tmp/ghidra-up
git -C /tmp/ghidra-up checkout --detach c907167636

# Linux 下必须的打补丁步骤，见 §5.3；Windows PowerShell 可直接跑原脚本
cp /tmp/ghidra-up/docs/programdb/tools/check-thin-shell.ps1 /tmp/c2gate/hist-check.shim.ps1

pwsh -NoProfile -File /tmp/c2gate/hist-check.shim.ps1 \
  -Root /tmp/ghidra-up -ReportPath /tmp/c2gate/hist-577-shim.log
# exit 1
```

### 5.3 Linux 上的 basename 差异（必须知道的坑）

C2h 版脚本用 `$rel` 直接取文件名，而 `$DefaultSources` 里的路径是**反斜杠**形式（Windows 风格）：
在 Linux 上 `[System.IO.Path]::GetFileName('Ghidra\Framework\...\MemoryMapDB.java')` **不切分反斜杠**，
得到整串路径，于是与按 basename 登记的豁免行匹配不上 ⇒ `exempted=0`、`unexempted=797`。
**这是脚本的跨平台差异，不是产品问题。**

不补这一行的原样输出【实测】：

```text
SUMMARY total=797 exempted=0 unexempted=797 files=5 registerEntries=10 staleEntries=10
BY_FILE Ghidra\Framework\DB\src\main\java\db\NativeMemoryView.java=214 …（路径全为反斜杠全路径）
```

补丁（只改临时副本，**不动仓库脚本**）：

```diff
-        $fileName = [System.IO.Path]::GetFileName($rel)
+        $fileName = [System.IO.Path]::GetFileName(($rel -replace '\\','/'))
```

另外把明细行截断 `Select-Object -First 250` 改成更大值（只影响明细条数，不影响 `SUMMARY`）。

### 5.4 实际输出（补丁后）

【实测】：

```text
SUMMARY total=797 exempted=220 unexempted=577 files=5 registerEntries=10 staleEntries=0
BY_RULE R1=286 R2=87 R3=104 R4=44 R5=48 R7=228
BY_FILE JavaMemBlockStructureOracle.java=33 MemoryBlockDB.java=193 MemoryMapDB.java=311 MemoryMapDBAdapterV3.java=46 NativeMemoryView.java=214
```

未豁免按文件【实测】（从明细行聚合）：`MemoryMapDB 185 / MemoryBlockDB 132 / …AdapterV3 46 / NativeMemoryView 214`，合计 577。
未豁免按规则【实测】：`R1=210 R2=73 R3=40 R4=44 R5=35 R7=175`，合计 577。
与 DA193 记录（`total=797 exempted=220 unexempted=577 files=5`）**逐字一致**。

---

## 6. 现行分母的使用规则

1. **写债务/进度一律用现行绝对数**，并写明「36 文件」：校准点是 928，**DA225 之后现行读数是 857**。写法：
   `C2 577（历史口径，见 DA224）/现行 928→857（DA225）`。
2. **禁止**：
   - 用 `928 - 577` 或 `928 / 577` 得出「增长/进度」；
   - 把 `573` 当命中数（它是键数；命中数求和仍是 928）；
   - 把 928 整体当 C2 债务（其中 303 条属 LS-2/LS-4 邻近面，见 §3.3）；
   - 用 `577` 派工（历史分桶不适用现行树，已拆名/已改行号）。
3. **降分母的唯一合法路径**：内核下沉或豁免登记（须 owner 签字、留落点/终态/解除条件），
   不是改扫描规则口径、也不是删豁免行。本单**不**做这两件事。

---

## 7. 不变项与已知未清

- **未改**：`check-thin-shell.ps1`、`thin-shell-exemptions.md`、`thin-shell-baseline.json`、任何开关默认、任何产品代码。
- **未清（本单不处理）**：
  1. `staleEntries=3`（C2-06/07/09 因 `*Base.java` 改名失效）——豁免表没跟上重构，属登记漂移，需 owner 决定重键或删行。
  2. `registerEntries=4` 只抵 1 条，豁免表对现行树的覆盖率极低；「零债务」声明在现有登记下不成立。
  3. Ratchet 基线与现行树一致（new=0/grown=0/stale=0），**本单未刷新基线**。
  4. **`test.slow` 盲区（DA225）**：`src/test.slow/java` 不参与四项 check 的编译/执行，`MemoryManagerTest` 等类在门禁里既不红也不绿。补法是按需 workflow `.github/workflows/slow-subset.yml`（只挂 `workflow_dispatch`，`xvfb-run -a` 跑 `:Base:integrationTest --tests 'ghidra.program.database.mem.MemoryManagerTest'`）——**按需运行，不阻断 PR**，不计入任何分母。

---

## 8. 复现记录（可核对）

| 项 | 值 |
|---|---|
| 基线提交 | `f22b43db0a6ca400ed15db200e618c601d7ffece`（工作树干净，`git status --porcelain` 为空） |
| 现行脚本 sha256 | `fe3ef66d9a28749f63f9cf23d9d8fc08ba829cd09e3ef82e40e6377db21f7621` |
| 豁免表 sha256 | `c011b2e28a15f45eb41f5a0e0df8ac967017125b092472baca984bde2831ab8e` |
| Ratchet 基线 sha256 | `18196337844190d50e43589d21fad068b2a24a61ee88a742f566c2364e3a71cd` |
| 历史提交 | `c907167636`（C2h 落地）；该提交脚本 sha256 `646de43397883b0159e83e47e11aeb96490f9307f7d70f8dfd51fb979a6e8e1b` |
| 执行时刻（UTC） | 2026-12-20T10:32Z–10:36Z |
| PowerShell | 7.4.6（Linux x64 tar 包临时安装） |

`577` 的逐条命中清单与 604→577 的 27 条差集见 C2 577 摸底证据目录（外部交付，不在本仓库）；
本文件只负责**分母定义、差异归因与复现命令**。
