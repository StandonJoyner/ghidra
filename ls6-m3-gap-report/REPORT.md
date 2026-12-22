# LS-6 `M3`（出口取证）工具落地 —— 缺口报告（BLOCKED，未产出工具）

- 日期：2026-12-22
- 基线：`master` `551070193a4b34810142d97a94ffb1713e4fe1a7`（干净，`git status --porcelain` 为空）
- 结论：**按「设计若有口径缺失或自相矛盾，停下来报缺口、不自行定义」的规则，本轮停在缺口报告，未写 `docs/programdb/tools/ls6-m3/` 任何文件、未产出 patch、未做静态校验、未做桩件冒烟。**
- 产品 Java/Rust 零改动；ABI `0x0001_0006` 未动；`.gbf` 格式与开关默认未动；未碰 `reloc/**`；未改 `ls6-m1/`、`ls6-m2/`、`ls8-m3/` 任何文件。

## 一、读了什么

| 类别 | 文件 / 位置 |
|---|---|
| 设计原文（判据） | [l2-slice-function-design.md](file:///workspace/ghidra-winh2568/docs/programdb/design/l2-slice-function-design.md) §4.1 `M3` 行 `:409`、§4.2 `:453-465`、§4.3 `:470-479`、§3.7 `:377`、§2.2 `G4` `:175`、§2.4 `:254`、§5.1-6 `:495`、§5.4 `:557`、§6.3 `:594` |
| 已关账事实 | DA226 §一.2 `:2182`；DA229 §二/§四 `:2406-2445`；DA230 §一/§六；DA232 §一/§十 `:2790,2855` |
| 结构先例 | [run-ls8-reloc-m3-pair.sh](file:///workspace/ghidra-winh2568/docs/programdb/tools/ls8-m3/run-ls8-reloc-m3-pair.sh)、[full_db_mask_compare.py](file:///workspace/ghidra-winh2568/docs/programdb/tools/ls8-m3/full_db_mask_compare.py) |
| LS-6 已关账工具 | [run-ls6-function-pair.sh](file:///workspace/ghidra-winh2568/docs/programdb/tools/ls6-m1/run-ls6-function-pair.sh)、[run-ls6-function-writepair.sh](file:///workspace/ghidra-winh2568/docs/programdb/tools/ls6-m2/run-ls6-function-writepair.sh)、[FunctionWritePayload.java](file:///workspace/ghidra-winh2568/docs/programdb/tools/ls6-m2/FunctionWritePayload.java) |
| 产品代码核对 | [MemoryMapDBBase.java](file:///workspace/ghidra-winh2568/Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/MemoryMapDBBase.java#L258-L276)、[FunctionNativeRowSwitch.java](file:///workspace/ghidra-winh2568/Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/function/FunctionNativeRowSwitch.java#L28-L44)、[FunctionTagManager.java](file:///workspace/ghidra-winh2568/Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/model/listing/FunctionTagManager.java#L27-L76)、[FunctionTagDB.java](file:///workspace/ghidra-winh2568/Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/function/FunctionTagDB.java#L134-L141)、[FunctionTagManagerDB.java](file:///workspace/ghidra-winh2568/Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/function/FunctionTagManagerDB.java#L272-L289)、[NativeTableStorage.java](file:///workspace/ghidra-winh2568/Ghidra/Framework/DB/src/main/java/db/NativeTableStorage.java#L96-L135)、[dbdump.rs](file:///workspace/ghidra-winh2568/native/ghidra-native/src/dbdump.rs#L150-L215)、[native_reader.rs](file:///workspace/ghidra-winh2568/native/ghidra-native/src/db/native_reader.rs#L809-L955) |

§4.2 原文（`l2-slice-function-design.md:453-465`，逐字）：

```
1. 行等价：Function Data 两语料主表 digest（count/keyfnv/bodyfnv）在 Java 腿与内核腿逐字节同；
   Thunk Functions shell32 169 行同判；构造负载腿同（含 Function Tags / Function Tag Map 的增删与映射）。
2. 零行/缺表兜底：npp Thunk Functions 0 行只验空表形状（ver/root=-1/rows=0）；
   两语料 Function Tags / Function Tag Map absent 只验「不存在」，不得声称行等价；
   行编解码由 §4.1 M2 的构造负载背。
3. 跨引擎互读：内核写 → 关全部 native 开关重开同一 .gbf，Java B+ 树读回逐字节同；Java 写 → dbdump --verify 同值。
4. 无 JVM 读：dbdump --verify 对同一落盘库出摘要并与 Java oracle 一致；判据是「表数 / 行数 / 逐键 keyfnv /
   逐体 bodyfnv」四层 digest，不用整文件 sha/固定 bytes 作门禁（DA218：.gbf 无字节级确定性）。
   主表用 TableDigest.java；索引兄弟用 TableRawDigest.java -StoredKeys。
5. 非退化：native 口径 :DB:test 638/6/0/30、:SoftwareModeling:test 1196/0/0/4（本次 d125fc99 实测；
   以 M1 动工前复跑为准），失败集 new=0 gone=0，新测试只增加 takes。
```

## 二、阻断缺口（4 项，需 owner 裁定后才能落断言）

### 缺口 A（阻断）：§4.2-1 的「`Thunk Functions` shell32 169 行」在本片没有对应语料

- 原文：`§4.2-1`（`:456`）「`Thunk Functions` shell32 169 行同判」。
- 与设计自身冲突：
  - `§2.2 G4`（`:175`）「**已由 `node.exe` 替代并 pin（DA226）**」；
  - `§5.1-6`（`:495`）「现由 `node.exe` 替代并 pin（DA226…）」；
  - `§1.1`（`:48`）的 `0 / 169` 是 npp/shell32 两列历史基线，不是本片两语料；
  - `§4.1.1`（`:417-425`）：两语料 `Thunk Functions` 负载前均 **0 行**，负载后 **1 行**。
- 与台账冲突：DA226 §一.1（`:2177`）「shell32 那条线按 **STOP** 处理（版本 pin 不住、无来源包）」；DA226 §二.1（`:2196`）「第二语料＝`node.exe`」。
- 影响：本片范围内**没有任何语料带非零 thunk 行**（npp/node 都是 0 行）。「169 行同判」要么需要 shell32 基线库（A12 线已 STOP、本片无此库），要么该句需按 LS-8 的写法退为历史。二者都是**判据/范围变更**，不是工具能自定。
- 可选处置（未选）：
  - (a) 照 LS-8 `§4.2-2` 的先例（`l2-slice-relocation-design.md` 内「**历史判据…随 shell32 线 STOP 一并退为历史，不再作现行判据**」）把该句退役，Thunk 正行等价只由构造负载的 1 行承担；
  - (b) 另立单恢复 shell32 基线库（与 DA226 冲突，需重开 A12）；
  - (c) 用 node.exe 的非零 thunk 子集替代 —— 实测 node 也是 0 行，无正行可替。

### 缺口 B（阻断）：§4.2-3「关全部 native 开关重开同一 `.gbf`」在本基线不可执行

- 原文：`§4.2-3`（`:460`）「内核写 → **关全部 native 开关**重开同一 `.gbf`，Java B+ 树读回逐字节同」。
- 代码事实：`ghidra.db.nativeMem.enabled=false` 在构造期直接抛 `T1: compatibility mode removed`（[MemoryMapDBBase.java:258-263](file:///workspace/ghidra-winh2568/Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/MemoryMapDBBase.java#L258-L263)）；缺 native buffer-manager 句柄同样构造期失败（`:273-276`）。C7（DA196）已删 switch-on Java 回退，**不存在「全关」的 Java 引擎腿**。
- 台账事实：DA226 §一.2（`:2182`）「C7 已删 Java 内存实现，`nativeMem=false` 直接抛 `T1: compatibility mode removed`，故本轮不存在「Java 腿导入」。此前口径中「Java 腿导入」的写法**作废**」。
- 本片已关账工具的口径正好相反：[run-ls6-function-pair.sh:23-25](file:///workspace/ghidra-winh2568/docs/programdb/tools/ls6-m1/run-ls6-function-pair.sh#L23-L25)「both keep the C7 global switches on (without them a program cannot be constructed)」；[ls6-m2/README.md:46-47](file:///workspace/ghidra-winh2568/docs/programdb/tools/ls6-m2/README.md#L46-L47)「全局 C7 三开关两腿都开（没有它们连程序都构造不出来）」；LS-8 的 M3 runner 注释同样写「A Java-row leg cannot be built after C7, so M3 does not claim one」。
- 连带：`§3.7`（`:377`）「关开关后产物必须能被纯 Java 引擎直接打开」同款失效（纯 Java 引擎已删），这一句是契约 §10 回退条款在设计里的复述。
- 影响：`M3` 若要字面执行此项，必须要么关掉全部开关（打不开）、要么按先例只关行级开关（不是字面判据）。工具的 fatal 断言写哪一套，取决于裁定。
- 可选处置（未选）：
  - (a) 把「全部」钉死为**本片行级两开关**（`nativeFunctionRowCodec` + `nativeL2IndexRow`），全局 C7 三开关两腿都开；同步订正 `§3.7` 的纯 Java 回退句；
  - (b) 要求真正的 Java 引擎回退腿 —— 属 C7 回退（产品/ABI 面），与本单「产品零改动」边界冲突，须另立单；
  - (c) 把该条改为双向口径：「内核写 → 无 JVM `dbdump` 读回（判据 4）+ 行开关全关的 Java 腿重开（全局必开）」。

### 缺口 C（阻断）：标签两表的行编解码「由 `M2` 构造负载背」不成立，`M3` 是否自建标签负载未定

- 原文：`§4.2-2`（`:459`）「行编解码由 §4.1 `M2` 的构造负载背」；同一判据的 `§4.2-1`（`:456`）又要求「构造负载腿同（**含 `Function Tags` / `Function Tag Map` 的增删与映射**）」。
- 与 `M2` 关账事实冲突：`§4.1.2`（`:435`）「只接 `Function Data`/`Thunk Functions` 两 symbolID 主表（**标签两表未接，D1 另单**）」；DA232 §一.2（`:2791`）同；DA232 §十（`:2855`）「标签两表接线**待另单**（D1）」；`M2` 写腿探针头注释（[FunctionWritePayload.java:19-23](file:///workspace/ghidra-winh2568/docs/programdb/tools/ls6-m2/FunctionWritePayload.java#L19-L23)）「The tag tables are deliberately not touched here」。`§5.1-3`（`:490-491`）原本还要求「`M2` 构造负载必须覆盖『表不存在 → 首次写入建表 → 索引项落盘』」，该要求随 D1 未执行。
- 另一层：即使 `M3` 自建标签负载，`Function Tags` / `Function Tag Map` 两个适配器在 `M2` 未接开关（[FunctionNativeRowSwitch.java:31-39](file:///workspace/ghidra-winh2568/Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/function/FunctionNativeRowSwitch.java#L31-L39)），两腿对标签行是**同一 Java 编码 + 内核存储**，能否表述为「内核腿行等价」需要口径（`M1` 先例是接受，DA230 §一）。
- 可行性与一处实现类直调：`FunctionTagManager` 接口只有 `createFunctionTag`/`getFunctionTag`/`getAllFunctionTags`/`isTagAssigned`/`getUseCount`，**无删除**（[FunctionTagManager.java:27-76](file:///workspace/ghidra-winh2568/Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/model/listing/FunctionTagManager.java#L27-L76)）；标签行的「删」只能经公开具体类 `FunctionTagDB.delete()`（[:134-141](file:///workspace/ghidra-winh2568/Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/function/FunctionTagDB.java#L134-L141)，其内部调包私有 `FunctionTagManagerDB.doDeleteTag`，`:278`）。`Function.removeTag` 只删映射行。**若要求覆盖「`Function Tags` 的删」，老工具（`ls6-m1` 只建不删）不够，需新写并登记这条实现类直调。**
- 影响：`M3` 的标签证据来源有两种读法（`M3` 自建 vs 认为 `M2` 已背），产出、断言、报告措辞都不同。
- 可选处置（未选）：
  - (a) 照 `§4.2-1` 在 `M3` 自建标签负载（建 2 条标签 + 映射增删 + 至少 1 条标签行删除），并把 `§4.2-2` 的「由 `M2` 背」订正为「由 `M3` 构造负载背」；
  - (b) 先另单补 `M2` 的标签接线（D1）再回来做 `M3`；
  - (c) 把标签两表从 `M3` 出口判据降为「absent 只验不存在」，行编解码留 `D1` 单。

### 缺口 D（阻断断言取值）：§4.2-5 的基线数字与设计自身 `§6.3` / DA220 / 台账冲突

- 原文：`§4.2-5`（`:464-465`）「`:DB:test` **638/6/0/30**、`:SoftwareModeling:test` **1196/0/0/4**（本次 `d125fc99` 实测；**以 `M1` 动工前复跑为准**），失败集 `new=0 gone=0`」。
- 同一文件内的冲突：`§6.3`（`:594`）「**以 `M1` 动工前复跑为准**；本次 `d0665be6` 实测 DB `641/0/0/30`、SM `1196/0/0/3`（DA220）。历史：`d125fc99` 时点 DB `638/6/0/30`、SM `1196/0/0/4`（DA219，**保留不覆盖**）。复跑数字若变化，**必须重钉**后再引用」；文首 `:6`、`§2.1` `:160`、`§5.4` `:557` 同款历史数字并列。
- 台账事实：STAGE-INDEX `:134`（LS-7 `M1` 行）「`M1` 动工前锚点 `84238e0d` 口径 DB **641/0/0/30**、SM **1196/0/0/3**；`M1` 实测 native 口径 DB **643/0/0/30**、SM **1205/0/0/4**，失败集 `new=0 gone=0`」；LS-8 片设计 `§4.2-5` 已用「takes **641** / failures **0** / errors **0** / skipped **30**」与「**1196 / 0 / 0 / 3**」。
- 逻辑冲突：`638/6/0/30` 是「6 个失败」的历史读数；DA220 已把 DB 残项归零。若拿 6 个失败作锚点再要求「失败集 `new=0 gone=0`」，归零后必然 `gone=6` → 按「失败即 fatal」会**误判失败**。
- 影响：非退化脚本的期望值与失败集比对方式不同；这是 `M3` 唯一需要跑 Gradle 的判据，取错基线会直接产出红结论。
- 可选处置（未选）：
  - (a) 采用 `§6.3` 已钉正口径 **641/0/0/30** 与 **1196/0/0/3**（失败集空集，`new=0 gone=0` 平凡成立）；
  - (b) 要求 `M3` 动工前再复跑一次并重新钉死（沿用 `§6.2` 步骤）；
  - (c) 采用 LS-7 `M1` / LS-8 `M3` 的现行读数（643/0/0/30、1205/0/0/4）作「不低于」下界而非等值。

## 三、非阻断观察（不改变上述结论，登记备查）

1. **「全库逐字节（掩码口径）」不在 §4.2 五条内**：`§4.2-4` 明确「**不用整文件 sha/固定 `bytes` 作门禁**」，你单里加的全库掩码行比对属 LS-8 先例（DA229 §二、`full_db_mask_compare.py`）。若保留，应登记为「用户单加项 + LS-8 先例」，掩码**逐字沿用** DA186 Q4=a 的 7 组（`full_db_mask_compare.py:24-32`：`Comment History` / `Label History` / `Data Type Archive IDs` / `Composite Data Types` / `Enumeration Data Types` / `Property Table` / `Metadata`），不新增、不放宽；且它不能替代 `§4.2-4` 的四层 digest（两者口径不同）。
2. **`§4.2-4` 的「表数」层在 `dbdump --verify` 里没有对应物**：oracle 只装 `DIGEST` 行，`parse_oracle_digest` 拒绝 `missing=1`（[native_reader.rs:840-844](file:///workspace/ghidra-winh2568/native/ghidra-native/src/db/native_reader.rs#L840-L844)），`compare_digest` 拒绝 `count=0`（`:932-939`）；「表数」只能用 `dbdump --list`（[dbdump.rs:157-190](file:///workspace/ghidra-winh2568/native/ghidra-native/src/dbdump.rs#L157-L190)）另做覆盖断言。这是工具实现细节，不是判据缺口。
3. **`§4.2-2` 的空表形状可落地**：`dbdump --list` 直接给 `ver= / root= / rows= / reader=`，`ver=0`、`root=-1`、`rows=0` 可逐字判，无需新探针。
4. **`§4.2-3` 后半句「Java 写 → `dbdump --verify` 同值」可执行**（`M1`/`M2` 已按此跑通，各腿 oracle 带 provenance 头）。

## 四、本轮的未做与声明

- **未创建** `docs/programdb/tools/ls6-m3/` 任何文件；**未产出 patch**（因此没有 `git apply --check` 输出、没有改动文件与行数可报）。
- **未做静态校验**（无 `bash -n`、无 `ast.parse`、无 Java 括号/API 对照结论）；**未做桩件冒烟**（无各分支退出码）；**未跑真库**，未声称任何 `M1`/`M2`/`M3` 数字。
- 仓库仍为干净基线 `55107019`，`git status --porcelain` 为空；未建 PR、未跑 CI。

## 五、复现命令（缺口取证）

```bash
cd /workspace/ghidra-winh2568
sed -n '453,466p' docs/programdb/design/l2-slice-function-design.md      # §4.2 五条原文
sed -n '490,500p' docs/programdb/design/l2-slice-function-design.md      # §5.1-3/-6
sed -n '550,595p' docs/programdb/design/l2-slice-function-design.md      # §5.4 / §6.3 锚点
sed -n '2170,2200p' docs/programdb/decision-log-da153-slices.md          # DA226 §一.2/§二
sed -n '2386,2470p' docs/programdb/decision-log-da153-slices.md          # DA229 §二/§四/§七
sed -n '2788,2860p' docs/programdb/decision-log-da153-slices.md          # DA232 D1/残余
sed -n '258,276p' Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/MemoryMapDBBase.java
sed -n '27,76p'  Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/model/listing/FunctionTagManager.java
sed -n '130,141p' Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/function/FunctionTagDB.java
```

## 六、等裁定后可落的形态（不含判据，仅结构预告）

裁定 A–D 后，`docs/programdb/tools/ls6-m3/` 按 LS-8 的两件形态落：一个 runner（两语料 × 两腿 `legA-<tag>` / `legB-<tag>`、digest 差分对、`dbdump --verify`、计数与 provenance 头、任一不中即 `exit 1`）+ 复用既有掩码比对（不复制掩码集合，直接指向 `ls8-m3/full_db_mask_compare.py` 并把其 sha256 记入 `source-hashes.json`）+ 独立非退化 job（Gradle 初始化脚本口径同 DA229 §四）。判据文本一律照裁定后的设计原文，工具不新增断言。
