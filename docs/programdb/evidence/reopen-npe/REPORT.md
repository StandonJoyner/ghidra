# LS-6 M2：新建 memory block 后重开即 NPE（`MemoryBlockDBBase.refresh:236`）只读归因

- 基线：master `9cfe953540870f0003ec0cd16b2fe6990fa0ff4e`（本 worktree 分支 `trae/agent-88d9cea79f596a45`，非 detached）
- 方式：**只读**。本沙箱**无 JDK/java/Gradle/`.so`/`.gbf`**，因此：
  - Java 侧：只做静态核对（代码 + 既有文档/证据），未跑 headless、未跑 `:SoftwareModeling:test`；
  - 内核侧：`cargo`（rustc 可用、musl + `rust-lld`）**实跑**了两组 no-JVM 测试（第 3 节），日志见同目录 `reopen-probe.log` / `c11-suite.log`。
- 未改产品代码、未改判据、未动测试、未碰 `reloc/**`、未动 ABI、未改任何开关默认、未建分支/未提交、未 push。
- 结论逐条标注 **【实测】/【静态】/【推断】/【查不到】**。

---

## 0. 四问速览

| # | 问题 | 结论 |
|---|---|---|
| 1 | `refresh:236` 的 `list` 是哪一列的读回值 | **它不是任一列的读回值**，是 `subBlockMap.get(key)`（`MemoryMapDBAdapterV3Base.java:155/158`）的返回。决定它的**唯一输入**是 `Sub Memory Blocks` 表 **column 0 `Parent ID`**（`V3_SUB_PARENT_ID_COL=0`，`MemoryMapDBAdapterV3Base.java:60`；读法是 `SubMemoryBlock.java:52-54`）与块行**主键**的等值分组（`:698`）。`null` ⟺ 重开视图里**没有任何一条子块行的 Parent ID 等于该块键**。 |
| 2 | 是否与已关账两次同类缺陷同族 | **同一族的第三例（同崩溃点、同数据形状）**。C7 那次是触发条件（开关）不同、真因相同；#40 修的正是"C11/结构写丢新表根"。**#40 的修复面（内核回传 + 列写）在代码上覆盖了本路径，但没有任何闸门覆盖"M2 形状"**——先有健康库、后建块、再落盘、再重开。缺口不在"根回传"（我实测它是对的），而在**验证面**；剩余可疑段见 §2.4。 |
| 3 | 能否用最小只读手段钉死差异 | **能钉死内核那一半，且已实测**：内核 `out_root` 在**发生分裂**的这种形状下也是对的，且在"不采纳新根"的对照下能精确复现"块行可见、子行不可见"。Java 那一半在本沙箱不可跑（无 JDK）；但只要拿到坏的 `.gbf`，**一条 `dbdump --list`（无 JVM，本沙箱已构建成功）就能给出 `root=` 与 `rows=`**，一次性判掉"根滞后"与"父键错配"。 |
| 4 | 影响面 | 崩的条件是**结构性**的：任何"块行存在而其键在重开视图里没有子行"的库都会在打开期崩，与是不是本工具无关。所以它是**通用承载能力**问题；但对**上游真实语料**只在库损坏/半写盘时才可达（既有归因已确立）。已关账的 LS-6 M1 / LS-7 M1 / LS-8 结论**不受影响**（它们不建块；其 `.gbf` 由 import 产出且实测 `orphanBlocks=0`），但 **LS-6 M2 本身不能关账**。 |

---

## 1. Q1：`list` 的列来源与行号

### 1.1 崩溃栈逐跳落到本树

```
MemoryMapDBBase.reloadAll                     MemoryMapDBBase.java:637-645
  └─ adapter.refreshMemory()                  :640
       ├─ getSubBlockMap()                    MemoryMapDBAdapterV3Base.java:139 → :687-699
       └─ new MemoryBlockDB(this, record, subBlockMap.get(key))
                                              :158            ← 本栈这一跳
            └─ MemoryBlockDBBase.<init>       MemoryBlockDBBase.java:132-141
                 └─ refresh(record, list)     :140 → :219-240
                      └─ Collections.sort(list)  :236        ← NPE
```

栈里出现的是 `new MemoryBlockDB(...)`（`else` 分支，`:158`），说明这是**打开时的首轮装载**：`memoryBlocks` 为空，`blockMap` 必然 miss（`:141-143`）。所以触发条件只有一条：

> 此刻 `memBlockTable` 能枚举到某个块行，而 `subBlockTable` 里**没有一行的 Parent ID 等于该块键**。

### 1.2 那"一列"到底是哪一列

`subBlockMap` 只有一处构造（`MemoryMapDBAdapterV3Base.java:687-699`）：

```java
private Map<Long, List<SubMemoryBlock>> getSubBlockMap() throws IOException {
    ...
    RecordIterator it = subBlockTable.iterator();      // :690  遍历 "Sub Memory Blocks"
    while (it.hasNext()) { ... subBlocks.add(createSubBlock(record)); }
    return subBlocks.stream()
        .collect(Collectors.groupingBy(SubMemoryBlock::getParentBlockID));   // :698
}
```

- 分组键 = `SubMemoryBlock.getParentBlockID()` = `record.getLongValue(MemoryMapDBAdapter.SUB_PARENT_ID_COL)`（`SubMemoryBlock.java:52-54`）。
- 该列在 V3 schema 里是 **column 0，名 `Parent ID`**：`V3_SUB_PARENT_ID_COL = 0`（`MemoryMapDBAdapterV3Base.java:60`），字段类型 `LongField`（`:79-83`）。
- 与块行比较的对象是 **`Memory Blocks` 表的主键**（`refreshMemory` 的 `record.getKey()`，`:152-158`）。

**所以：`list == null` 不是"某列读出来是 null"，而是"这张表的第 0 列里没有任何行的值等于该块键"** —— 即"块行在、子块行不在（或看不见）"。`SubMemoryBlock.getParentBlockID()` 不会返回 null（`getLongValue` 是原始类型），`groupingBy` 也不会产生 null 的 value；`get(key)` 只可能在**整键缺席**时返回 null。不存在中间态（下标错位、装箱不等之类）。

### 1.3 为什么 Java 默认构造路径不会 null

因为两条路径的 `list` **来源不同**：

| 路径 | `subBlocks` 怎么来 | 会不会 null |
|---|---|---|
| 建块（`createInitializedBlock` / `createUninitializedBlock` / `createFileBytesBlockBody` / `createMappedBlock`） | 现场 `new ArrayList<>()`，边写行边 `subBlocks.add(...)`，然后 `new MemoryBlockDB(this, blockRecord, subBlocks)`（`MemoryMapDBAdapterV3Base.java:346-356, 395-405, 424-434, 491-501, 524-533`） | **不会**：列表是内存里现造的，从不回读表 |
| 结构写后刷新 / 重开装载 | **回读表**再分组（`:687-699`） | **会**：表里看不见就等于没有 |

即：**建块路径从不验证"写下去的子行还能被读回来"**。写趟内 `createBlockRowsThroughKernel` 只对内核报回的 sub key 做一次 `subBlockTable.getRecord(key)`（`:267-275`，取不到就抛 IOException），**它验证的是本次会话内的单键读取，不是落盘后按表根重开的可见性**。这是"写趟 PASS、重开崩"的结构性原因。

另：`Collections.sort(list)`（`MemoryBlockDBBase.java:236`）两侧都**没有 null 防御**，与上游 `MemoryBlockDB.refresh` 一字不差（既有归因已与 `NationalSecurityAgency/ghidra@master` 对拍过）。所以这里不是本树新引入的缺陷，本树只是**把"库里出现孤儿块行"从异常态变成了正常写路径的产物**（同族结论见 §2）。

---

## 2. Q2：与已关账两次同类缺陷的比对

### 2.1 三例对照

| # | 例 | 触发开关/动作 | 崩溃点 | 真因 | 状态 |
|---|---|---|---|---|---|
| 1 | LS-8 M1-B 五次实测（run 50678579120 等） | `nativeTable=false`（及之后关 `nativeL2IndexRow`/`nativeRelocationRowCodec`） | **同一个** `refresh:236` ← `refreshMemory:158` | 落盘"块表根新、子块表根旧" | 归因后由 #40 修根；重导入后三腿全过（`orphanBlocks=0`） |
| 2 | LS-8 M1b 结构写（`gn_mem_struct_commit`） | split/join 等结构写 | 同上（重开）/ 进程内 `refreshMemory:802` | 结构提交把 `gn_table_put` 的新根丢掉 | #40 加 `gn_mem_struct_commit_roots` + 壳侧采纳 |
| 3 | **本次 LS-6 M2** | **纯"新建 uninitialized 块"**（`FunctionWritePayload.java:120-126`），开关全关的 java 腿 | **同一个** `refresh:236` | 待钉层，见 §2.4 | 本报告 |

三例的症状都是同一句话：**块行可见、其子块行在重开视图里不可见**。第 1、2 例已证明这条链会直接落到同一个 NPE，所以第 3 例**必然同族**（不是新的崩溃机理，而是同一不变量的第三次被破坏）。

### 2.2 `#40` 的修复面

`#40`（`d389de4f` → master `693e0171`，报告见 `docs/programdb/tools/ls8-m1b/PORT-NOTES.md:141-157`）做了三件事：

1. 内核 `gn_mem_add_block_res` 16→32 B，尾部追加 `out_root[2]`；`gn_mem_struct_add_block` 在**状态检查之前**发布两槽（`native/ghidra-native/src/db/mem_struct.rs:2866-2895, 2963-2970`）。
2. 新增 `gn_mem_struct_commit_roots`（`:2186-2216`）。
3. 壳侧新桥 `NativeMemoryView.adoptRootFromNative`（`Ghidra/Framework/DB/src/main/java/db/NativeMemoryView.java:3491-3496`）→ `Table.updateRootBufferIdFromNative`（`Table.java:348-353`）→ `TableRecord.setRootBufferId`（`TableRecord.java:226-230`，`BUFFER_ID_COLUMN=2`，`:48`）→ `DBRecord.setIntValue` 置 dirty（`DBRecord.java:333-335`）→ `MasterTable.flush()` 只写 dirty 记录（`MasterTable.java:214-222`）。

C11 建块路径上的接根调用是**在**的：`MemoryMapDBAdapterV3Base.java:256` `adoptRowRootsFromNative(added.blocksRoot(), added.subsRoot())`，落点 `:777-779` 分别对 `memBlockTable`/`subBlockTable` 采纳。

### 2.3 覆盖面的**真实边界**（这是本次最该落账的一条）

`#40` 的闸门形状是「**import（建块）→ 保存 → 重开 ×N**」：`docs/programdb/tools/ls1-reopen/run-ls1-reopen-roots.sh:53-55`、`run-ls8-reloc-pair.sh`。它证明的是"**建块发生在 import 事务里**"这一种时序。

本次 M2 的时序不同，而且**从未被测过**：

> 打开一个**已保存过的健康库** → 在一个**新事务**里建 1 个块 → 保存 → 重开。

两者的差别是真实的：M2 这一跳里，`Sub Memory Blocks` 的树在写之前**不是空树**，一次 `put` 就可能**分裂并改根**（我实测到 `subs_root` 从 3 走到 5，而块表根 2 不动，见 §3.2）；import 期两表都从空树开始，根的运动模式完全不同。

**因此"#40 已覆盖本路径"这句话只在代码层面成立，在验证层面不成立。**

### 2.4 若 #40 的代码在跑，缺的是哪一段

按"根回传 / 列写 / reopen 时列初始化"三段拆：

| 段 | 位置 | 本报告判定 |
|---|---|---|
| 根回传（内核 → 壳） | `mem_struct.rs:2799-2827`（每 put 更新槽）、`:2966-2970`（发布）、`NativeMemoryView.java:3853-3867`（解析） | **【实测】正确**，含分裂形状，见 §3.2 |
| 列写（壳 → master 记录） | `MemoryMapDBAdapterV3Base.java:256, 777-779` → `NativeMemoryView.java:3491-3496` → `Table.java:348-353` → `TableRecord.java:226-230` → `MasterTable.java:214-222` | **【静态】链路完整**，本树没有缺环（含 dirty → flush 的必要条件） |
| reopen 时的列初始化（读回） | `Table.java:130`（`rootBufferId = tableRecord.getRootBufferId()`）→ `NativeTableStorage.tryOpen` → `getSubBlockMap()` | **【静态】无缺陷**：它只是忠实使用落盘根 |

三段里我**能实测的那一段是对的**，另两段代码上也完整。**这就把问题从"哪段没写"改成了"这次运行里这三段是否真的串起来了"**，因此必须靠运行期取证钉死（§3.3 给出三条只读手段）。剩下能被静态指出的具体可疑点只有两个：

1. **产物一致性【推断，高优先级】**：`#40` **没有 bump `GN_ABI_VERSION`**（仍 `0x00010006`）。若 M2 那次运行的 `ghidra_native.dll` 与 `SoftwareModeling.jar` 不是同一次构建（例如 DLL 新、jar 旧，或 jar 里没有 `:256` 这一行），运行期不会报 ABI 不匹配，症状正好是"内核回传了根、壳侧没采纳"。**这条必须用 dll-sha256 + jar 构建时间对账才能排除**，本沙箱无法做（无构建产物）。
2. **`adoptRootFromNative` 的 fail-open 边界【静态，次要但真实】**：它只挡 `root < 0`（`NativeMemoryView.java:3492-3494`），`0` 会被当成合法根采纳。若某次 `out_root` 未被内核写（老 DLL 只写 16 字节前缀，`result_size` 仍 ≥16 通过校验，见 `mem_struct.rs:2885-2895`），Java 侧 `arena.allocate` 的 0 值就会被当作根 0 写进 master 记录 —— 一个**静默的错根**，而不是显式的失败。

---

## 3. Q3：最小只读复现（做了什么、结果、以及还差什么）

### 3.1 手段与边界

- 沙箱无 JDK ⇒ "同一份库在**纯 Java 路径**下建块再重开"**不可构造**。这里必须纠正一个容易误判的前提：M2 的"java 腿"（`FunctionNativeRowSwitch=false`）**并没有**让建块走 Java 行写者。建块路由由三开关决定，与 `nativeL2IndexRow`/`nativeFunctionRowCodec` 无关：
  - `createBlockRowsThroughKernel` 的四个前置是 `manager`（`nativeBufferMgr`）、`blocksTable`/`subsTable`（`nativeTable`）、`addrMapTable`（`ADDRESS MAP` 表存在）（`MemoryMapDBAdapterV3Base.java:231-238`），任一为 0 才回退 Java；
  - 本次 java 腿三开关全 `true`（`docs/programdb/tools/ls6-m2/run-ls6-function-writepair.sh:98-99`），`ADDRESS MAP` 表名与 `AddressMapDBAdapter.TABLE_NAME` 一致（`"ADDRESS MAP"`，`AddressMapDBAdapter.java:33`）；
  - ⇒ **两腿的建块都走 C11 原生路由**；两腿差异面只有函数行。所以"java 腿崩了、native 腿没崩"不能用来做归因，反过来也一样。
- 能在本沙箱实跑的是**内核一半**：用生产 btree 引擎（`cargo test` 的集成测试不带 `test-table-engine`，走 `crate::db::btree::engine`）把 `MemoryMapDBAdapterV3Base` 的时序照抄一遍。

### 3.2 实测（Rust，无 JVM）

A. 现有闸门：`cargo test --test c11_add_block_no_jvm` → **18 passed / 0 failed**（`c11-suite.log`）。其中 `c11_add_block_reports_the_root_the_row_tables_are_on`（`tests/c11_add_block_no_jvm.rs:1370-1422`）与新开句柄逐行比对，`c11_add_block_moves_the_root_from_the_entry_root_to_the_written_one`（`:1429-1486`）验证根随时间点走。**但这两条都只在"空表 → 第一行"的形状上跑，没有覆盖"表非空、put 触发分裂"。**

B. 我补的最小复现（**在 `/tmp` 的仓库副本里**，不改本树；源码见同目录 `reopen_probe.rs.txt`）：

时序：播种 11 块 × 2 子行（22 子行）→ 关闭两张行表句柄 → 按 master 记录里的根**重开**（等价 `NativeTableStorage.tryOpen`）→ 调 `gn_mem_struct_add_block` 建 1 块 1 子行 → 取 `out_root` 两槽 → 再关闭、按**采纳后**的根重开 → 用**记录迭代器**（`getSubBlockMap` 用的正是它）与 `gn_table_get` 双向点数。

```
PROBE seed blocks_root=2 subs_root=3
PROBE add block_id=4097 sub_key=4097 entry=(2,3) written=(2,5)
PROBE subs_root_moved=true blocks_root_moved=false
PROBE adopted blocks_rows=12 subs_rows=23 new_block_visible=true new_sub_visible=true
PROBE adopted missing_seed_subs=[]
PROBE new_sub_parent adopted=4097 entry=None
PROBE control-get new_block_visible=true new_sub_visible=false
test probe_reopen_after_add_block_on_a_split_table ... ok
```

结论（**实测**）：

1. 这次 add **确实让子块表分裂改根**（`3 → 5`），而**块表根没动**（`2`）。这就是"块可见、子块不见"之所以偏偏发生在这两张表上的形状原因。
2. 采纳内核报回的根后重开：12 块 / 23 子行**一行不少**，新块行、新子行都在，且新子行的 **Parent ID = 4097 = 新块键**。⇒ **内核的 `out_root` 在分裂形状下是正确的**，`getSubBlockMap` 的迭代器也在正确根上点数完整。
3. 对照（不采纳、留在入口根）：`gn_table_get` 拿不到新子行（`new_sub_visible=false`），而新**块行仍然可见**（`true`）——**精确复现本次的"块在、子行不在"**，也就精确复现 `subBlockMap.get(key)==null`。

【不采信的一条】对照组里记录迭代器仍报 23 条（含新键），与 `get` 矛盾。原因是我的模拟在 split 之后按**同一 buffer 号**重开，语义上不等于 Java 按 master 记录重开（根号可能被回收复用）。这一条**不作结论**，只说明"模拟对照不可作为根滞后的量化证据"，量化必须回到真实 `.gbf`（§3.3）。

### 3.3 还差一步：把 Java 那一半钉死（三条只读手段，均未执行）

1. **`dbdump --list`（无 JVM，本沙箱已成功构建并跑出 usage）**。对**坏的那份 `.gbf`** 直接读 master 记录，逐表打印 `root=` 与 `rows=`（`native/ghidra-native/src/dbdump.rs:158-186`）：

   ```bash
   cargo build --offline --target x86_64-unknown-linux-musl --bin dbdump   # CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
   dbdump <bad>.gbf --list | grep -E "Memory Blocks|Sub Memory Blocks"
   dbdump <bad>.gbf --raw "Sub Memory Blocks" --limit 5     # 看 Parent ID 是否等于块键
   ```
   - `Sub Memory Blocks` 的 `rows` < `Memory Blocks` 的 `rows`，且它的 `root` 等于**建块前**的根 ⇒ 落盘根滞后（列写/采纳段）；
   - 两表行数对得上、但某块键没有对应 Parent ID ⇒ 父键错配（写行段）；
   - 两者都不成立 ⇒ 转查"读回段"（`Table.java:130` 之后）。
2. **写趟内加一次 `MemRowCounts.java`（只读探针，已存在）**：它在**同一进程、保存之前**打印 `blocks/subs/parentKeys/orphanBlocks/blocksRoot/subsRoot`（`Ghidra/Framework/DB/ghidra_scripts/MemRowCounts.java:75-84`，`orphanBlocks!=0` 直接抛）。与重开时的同名数值一比，立刻区分"写时就错"还是"落盘/重开才错"。**M2 的 runner 目前没有这一步**，这是本次"PASS 之后才崩"的直接原因（写趟只断言 manifest 与计数，没有断言结构不变量）。
3. **产物对账**：`dll-sha256` / `jar` 构建时间 / 是否含 `gn_mem_struct_commit_roots` 与 `adoptRowRootsFromNative`（ABI 版本号在 #40 未 bump，无法自动发现混搭）。

---

## 4. Q4：影响面

### 4.1 是不是"任何新建 memory block + 重开都会崩"

**不是"任何建块"，但条件是结构性的、与工具无关。** 精确表述：

- 崩的充要条件是 **重开视图里存在"块行有、子行无"的键**（§1.2）。一旦出现，任何 `-process`/打开动作都在 `reloadAll → refreshMemory` 崩，**不需要**任何特定脚本；`-readOnly` 也一样。
- 出现该条件的来源有三种：① 写侧丢了子块表根（本例族）；② 子行父键写错；③ 库被外部损坏/半写盘。
- 对**上游真实语料**：合法写者不会制造 ①（Java 先写子行后写块行；内核 `add_block` 先 `check_coverage` 再写并会回滚），所以上游只在 ③ 时崩（既有归因已确立）。**本树的风险是让 ① 变成了正常写路径的产物。**
- 因此"任何建块都会崩"这个说法**过强**（实测：内核回传正确时不会）。但"任何**写侧漏根**的建块都会在下次打开时崩，且崩在打开期、不可绕过"成立。

### 4.2 对已关账结论的影响

| 结论 | 影响 | 理由 |
|---|---|---|
| LS-6 M1（函数行只读/只写） | **不受影响** | 不建块；其 `.gbf` 由 import 产出，重开探针实测 `orphanBlocks=0`（`MEMROW blocks=8 subs=13 parentKeys=8 orphanBlocks=0`） |
| LS-7 M1 | **不受影响** | 同上（只读/只写 relocation 行，不建块） |
| LS-8 M1 / M1-B（重定位读缝） | **不受影响，但要收紧措辞** | 其两腿打开的是 import 产出的库，从未在"已保存库上再建块"；`#40` 的重导入闸门已 `orphanBlocks=0` |
| LS-1 C11 "建块后可重开" | **覆盖面需重新登记** | 闸门只覆盖 import 期建块（空树→首行），**不覆盖**"非空树 + 分裂"的建块时序（§2.3、§3.2A） |
| **LS-6 M2 本身** | **不能关账** | java 腿在**只读趟**就打不开程序，D3 的三条判据一条都没产生（digest/oracle 全缺）；写趟的 `RESULT: PASS` 只证明"脚本自己没抛异常 + 计数符合预期"，**不证明结构不变量** |

---

## 5. 建议的最小修复面（只建议，不实现）

按"先钉层、后改码"排序：

1. **先补闸门，不改产品**（最高性价比）
   - 在 M2 runner 的**写趟结束后、保存前**插一次 `MemRowCounts.java`（已存在的只读探针），把 `blocks/subs/parentKeys/orphanBlocks/blocksRoot/subsRoot` 写进 manifest；
   - 在**只读趟之前**加一次 `dbdump --list` 的 `root=`/`rows=` 快照；两者与重开值三方比对。
   - 判据建议：`orphanBlocks==0` 且 `subs >= blocks` 且 `subsRoot` 与写趟末尾一致。这样下一次同类缺陷会在写趟就 FAIL，而不是在只读趟崩栈。
2. **若要动产品代码，只改一处**：把 `refreshMemory` 的 null 变成**带块键的显式失败**（`IOException("block <key> has no sub-block row")`），**不要**把 `Collections.sort` 改成 null 容忍。理由（既有归因已证）：null 容忍有两种改法，改法 A（跳过排序）在本配置下只是把崩溃推迟到 `initializeBlocks → pushNativeAddrIndex → isMapped()`；改法 B（换成空表）会让"零子块的块"被当成正常块发布进地址索引，把结构性丢失伪装成可打开的程序。
3. **补一条 fail-closed 边界**：`NativeMemoryView.adoptRootFromNative` 目前只挡 `root < 0`（`:3492`）。`0` 是"未写入/未上报"的合法占位（未初始化 arena 的 0 值、老 DLL 只写 16 B 前缀时的 0 值），建议一并拒绝，或在 `addBlockNative` 里对 `size < 32` 的返回直接判失败，而不是让 `out_root` 落在未初始化区。
4. **收窄 `#40` 的结论表述**：`#40` 修的是"回传 + 列写"，**不修"验证面"**。报告/decision-log 里"建块重开已闭环"应写成"**import 期建块**重开已闭环"，并显式登记"非空表上建块"是未覆盖时序（`docs/programdb/tools/ls8-m1b/PORT-NOTES.md:141-147`、`docs/programdb/design/l2-slice-relocation-design.md:271`）。

**明确不建议**：改 `Collections.sort`/`refresh` 去容忍 null；在写侧无条件"再写一次子行"；`reloc/**`；ABI 版本号（本次不需要，`out_root` 通道已在）。

---

## 6. 实测 / 静态 / 推断 / 查不到

| 条目 | 性质 |
|---|---|
| NPE 的 `list` = `subBlockMap.get(key)`，其唯一输入是 `Sub Memory Blocks` 列 0 `Parent ID` 与块主键的等值分组；行号见 §1.1/§1.2 | **【静态】**（代码逐行核对，不是实测运行） |
| `Collections.sort(null)` 无 null 防御、与上游一致 | **【静态】**（本报告复核；上游对拍见既有 ls8-m1b-npe 归因） |
| 建块路径内存里造列表、重开路径回读表 ⇒ 前者不可能 null | **【静态】** |
| M2 java 腿的建块同样走 C11 原生路由（三开关 + `ADDRESS MAP` 表名） | **【静态】** |
| 内核 `out_root` 在"非空表 + 分裂"形状下正确；采纳后重开 12 块/23 子行一行不少，新子行父键正确；不采纳则"块在、子行不在" | **【实测】**（`reopen-probe.log`，`tests/reopen_probe.rs.txt`） |
| 现有 C11 闸门 18 条全过，但只覆盖"空表→首行" | **【实测】**（`c11-suite.log`） |
| `#40` 的列写链路在本树完整（`:256` → `adoptRootFromNative` → `updateRootBufferIdFromNative` → `TableRecord.setRootBufferId` → dirty → `MasterTable.flush`） | **【静态】** |
| "坏根已落盘 ⇒ 改代码救不回旧文件，只能重建/迁移" | **【静态+既有证据】**（`PORT-NOTES.md:110`） |
| 本次运行里落盘根是否滞后 / 是否父键错配 | **【查不到】** 卡在：无 `.gbf`；无 JDK 不能跑 headless；`dbdump` 虽可构建但无输入文件。判据与命令已在 §3.3 给出，任何人拿到坏库一条命令即可定案 |
| 本次运行的 jar/DLL 是否为同一次含 `#40` 的构建 | **【查不到】** 卡在：沙箱无构建产物、无 CI artifact。这是当前**唯一未被排除的高概率解释**（ABI 版本未 bump，混搭静默） |
| 对照组"记录迭代器在旧根上仍报 23 条" | **【不采信】** 模拟语义缺陷（见 §3.2 末），不作结论 |

---

## 7. 复现命令与文件索引

```bash
# 内核一半（本沙箱已跑，musl + rust-lld，无 cc 也可）
cd native/ghidra-native
CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
  cargo test --offline --target x86_64-unknown-linux-musl --test c11_add_block_no_jvm      # 18 passed

# 我补的最小复现（仓库副本在 /tmp，未进本树）
cd /tmp/reopen-probe/ghidra-native
CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
  cargo test --offline --target x86_64-unknown-linux-musl --test reopen_probe probe_reopen -- --nocapture

# 坏库取证（把 <bad>.gbf 换成本次的库；无需 JVM）
dbdump <bad>.gbf --list | grep -E "Memory Blocks|Sub Memory Blocks"
dbdump <bad>.gbf --raw "Sub Memory Blocks" --limit 5
```

| 主题 | 位置 |
|---|---|
| NPE 现场 | `MemoryBlockDBBase.java:140`、`:219-240`（`:236`）；`MemoryMapDBAdapterV3Base.java:139,155,158`；`MemoryMapDBBase.java:637-645`（`:640`） |
| 子块映射来源（列 0） | `MemoryMapDBAdapterV3Base.java:60,79-83,687-699`（`:698`）；`SubMemoryBlock.java:52-54` |
| 建块路径（内存里造列表） | `MemoryMapDBAdapterV3Base.java:346-356,395-405,424-434,491-501,524-533` |
| C11 写行 + 接根 | `MemoryMapDBAdapterV3Base.java:225-280`（`:231-238,256,262-276`）、`:777-779` |
| 结构写接根 | `MemoryMapDBBase.java:792-800` |
| 根采纳链路 | `NativeMemoryView.java:3491-3496,3853-3867`；`Table.java:130,348-353,1670-1673`；`TableRecord.java:48,226-230`；`DBRecord.java:333-335`；`MasterTable.java:214-222` |
| 内核根回传 | `mem_struct.rs:577-614`（put/delete）、`:2587-2602`（回滚）、`:2666-2857`（add_block_impl）、`:2875-2987`（导出，`:2909-2915` 播种、`:2966-2970` 发布）、`:2186-2216`（commit_roots） |
| 闸门覆盖面 | `tools/ls1-reopen/run-ls1-reopen-roots.sh:53-55`；`tools/ls8-m1b/PORT-NOTES.md:141-157`；`design/l2-slice-relocation-design.md:271` |
| 只读探针 | `Ghidra/Framework/DB/ghidra_scripts/MemRowCounts.java:75-84`；`native/ghidra-native/src/dbdump.rs:158-186` |
| M2 负载与腿配置 | `tools/ls6-m2/FunctionWritePayload.java:120-126`；`tools/ls6-m2/run-ls6-function-writepair.sh:96-103,154-155,175-176` |

同目录证据：`reopen-probe.log`（实测输出）、`c11-suite.log`（现有闸门实测）、`reopen_probe.rs.txt`（最小复现源码）。
