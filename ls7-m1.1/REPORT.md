# LS-7 `M1.1` 补证：`ReferencesInvariantProbe` 负键守卫修复

> 基线 `master` `83b6eb0a250e3760afe7f3b5cb2f1ce3b7295dc9`（本单开工时工作树干净）。
> 本单只改 **工具**（`docs/programdb/tools/ls7-m1/`）与其 README：**产品 Java / Rust 零改动、无新依赖、
> 不建 PR、不跑 CI**。对应设计 `docs/programdb/design/l2-slice-references-design.md` **§4.4.8 负键守卫条款**
> （`:483-495`）与 §4.4.7 负值键形态（`:478-480`）、§4.2 判据 4（`:310-312`）、§4.1.1 第三处偏差（`:297`）。

## 0 结论

| 项 | 结果 |
|---|---|
| 缺陷 | `DYN` 段对动态表与主行的配对用了 `partnerKey >= 0`，并把 `-1` 当"无键"哨兵；负键表 `FromBigRefList_fffffffffffffffe`（伙伴键 `-2`）被当孤儿，误报 `orphan=1` |
| 修法 | 改「存在性 + 相等性」判据：后缀可解析、`Long.toHexString(key)` 与后缀逐字符相等、主表该键有行、该行 `Ref Data` 为 NULL；"无值"一律用 `null`（`partnerKey` / `first` / `last` / `previous`），不再用 `-1` |
| 目标读数 | 该表 `DYN` 行 `pairedNullRows=1 orphan=0`（修前 `0` / `1`）；`FORM` 计数不变（`paired=1 orphanNull=0`） |
| npp 影响 | **无**。npp 无 `FromBigRefList_*`、唯一动态表名键非负，走同一条判定路径且结果不变；桩上实跑 npp 场景输出**逐字节相同**（`cmp` 通过） |
| 编译状态 | Java：**桩编译通过**（javac 21，桩签名逐条抄自仓内源码）；**未对 Ghidra 本体全量编译**（工作区无 Ghidra jar / 无 `build/`）。Rust：`cargo check --offline --all-targets` **通过**（0 error / 144 warning）；`cargo test` 因环境无链接器 `cc` 未跑通（见 §7） |
| 真实语料 | **未复跑**（无 `.gbf`、无 Ghidra headless、无 native DLL）。本单给的是判据层面 + 桩上实跑证据；真实库上 `orphan=0` 的最终读数仍由 `M1.1` 复跑确认 |

## 1 缺陷定位（代码链，不靠推测）

1. `Address.EXT_FROM_ADDRESS`（`Address.java:38`）在地址图里是特殊键：
   `AddressMapDB.java:119` `EXT_FROM_ADDRESS_LONG = -2`；`:735-736` `getKey(...)` 对它就返回 `-2`；
   `:963-964` 反解回该地址。
2. 大列表主行键 = 该地址键（`BigRefListV0.java:95` `addrMap.getKey(address, true)`），
   动态表名 = 前缀 + `Long.toHexString(key)`（`BigRefListV0.java:122-124`），
   于是 from 侧表名是 `FromBigRefList_fffffffffffffffe`。行键另走 `maxKey+1`、负则 0（`:202-205`）。
3. 探针旧代码（**基线 `83b6eb0a` 行号**）：`:197-203` 用 `long partnerKey = -1` 初值、解析失败也回填 `-1`；
   `:224` 守卫 `partnerKey >= 0 && partner != null`；`:234` `orphan` 由 `pairedNullRows` 反推。
   `Long.parseUnsignedLong("fffffffffffffffe", 16)` 的返回是 `-2`（位模式正确、符号为负），
   守卫为假 → 直接跳过回查 → `pairedNullRows=0` → `orphan=1`。
4. 同一份数据的 `FORM` 侧（基线 `:125`，修后 `:132`）用
   `registered.containsKey(family + Long.toHexString(key))`，
   按位模式字符串比较，`-2` 能命中 → `paired=1 orphanNull=0`；两腿一致。
   ⇒ 数据没问题，缺陷在 `DYN` 侧守卫的**非负假设**，与 DA231 §五第三处偏差、§4.4.8「已登记缺陷」一致。

## 2 修法（逐条对 §4.4.8）

| §4.4.8 条款 | 落点（新文件行号） |
|---|---|
| 不得用 `key >= 0` 表示"有效" | `:226` 唯一分支改为 `partner != null && partnerKey != null`（存在性），`key >= 0` 已从文件里消失 |
| 不得用 `-1` 作"无效"哨兵 | `:205` `Long partnerKey`、`:207-210` `Long first/last/previous`，缺失即 `null`；`:278-285` `parseHexKey` 异常返回 `null` |
| 不得把 `Long.parseUnsignedLong` 返回值当非负数 | 只用其**位模式**；`parseHexKey` 的返回值不再参与任何符号判断 |
| 比较一律字符串精确、禁止按长度/前导零/正负推断（§4.4.7） | `:231` `Long.toHexString(key).equals(suffix)`——"名字 ↔ 键"相等性判据，负键自然成立 |
| 配对要"存在对应动态表"（§4.4.2/判据 4） | `:232` `partner.getRecord(key)`，`:235` `record != null && record.getKey() == key && refDataCol >= 0 && record.getBinaryData(refDataCol) == null`（有行、键相等、`Ref Data` 为 NULL，三者同时成立才算配对） |
| 键按位模式呈现 | `:304-306` `hex()` 恒为 `String.format("%016x", value)`；`-2` 打印 `fffffffffffffffe`，`-1`（`ffffffffffffffff`，合法键）不再被渲染成 `-`；`:310-312` `render(null)` 打印 `-`，真键永不与缺失混淆 |

保留项说明：`indexOf`（`:289-296`）仍返回 `-1`，那是**列序号**哨兵——列号不可能为负、与键域不相交，
不是 §4.4.8 针对的键判据；`:288` 注释与 README 已写明。K1 段（`:168-193`）未改：它是
`addrMap.getKey(address,false)` 的回程等值比较，没有 `>= 0`，本单不动它以免改变既有读数。

## 3 交付物

| 文件 | 字节 | sha256 |
|---|---:|---|
| `ls7-m1.1-probe-negkey-guard.patch` | **8,080** | `abdff16866b17fb4b28613dd843e4b243aef97bcbc3d375cec95d87bfb62d236` |
| `REPORT.md`（本文件） | 见 `SHA256SUMS.txt` | 见 `SHA256SUMS.txt` |

patch：165 行，含 2 个文件，`+81 / −26`。

| 文件 | 修前（`83b6eb0a`） | 修后 | 行数增删 |
|---|---|---|---|
| `docs/programdb/tools/ls7-m1/ReferencesInvariantProbe.java` | 9,625 B / 278 行 / sha256 `9d69748cf571836a94b6f8318f4c3ced78c7ea3e88bdea6d552cce5e6f4d41c9` | 11,486 B / 313 行 / sha256 `4aeb8e0592742d229d31c542f16d4728dd0cf3b900259665dce8ac45e6ad50d6` | `+61 / −26` |
| `docs/programdb/tools/ls7-m1/README.md` | 7,992 B / 111 行 / sha256 `0c223f258cbd9278a0a2dd640ce2e118da6a537c0bb7824b9d616dcb726e13bc` | 9,561 B / 131 行 / sha256 `cf7c9f7db216282da462f4ca52527595af3e9a1b2718308c6e5b870908f31657` | `+20 / −0` |

`git diff --numstat` 原文：

```
20	0	docs/programdb/tools/ls7-m1/README.md
61	26	docs/programdb/tools/ls7-m1/ReferencesInvariantProbe.java
```

### `git apply --check` 原文（干净 `83b6eb0a` 上）

做法：`git archive 83b6eb0a docs/programdb/tools/ls7-m1 | tar -x -C /tmp/verify-clean`（只取出基线原文），
在该目录（非 git 仓，`git apply` 按 `-p1` 落到文件）执行：

```
$ git apply --check -p1 /trae/shared/agv2_71d9804228987618ad97e6bef34805d1fdb15ef9/ls7-m1.1/ls7-m1.1-probe-negkey-guard.patch
$ echo $?
0
```

> 无任何输出（`git apply --check` 静默即通过），退出码 `0`。

```
$ git apply --check -v -p1 .../ls7-m1.1-probe-negkey-guard.patch
正在检查补丁 docs/programdb/tools/ls7-m1/README.md...
正在检查补丁 docs/programdb/tools/ls7-m1/ReferencesInvariantProbe.java...
rc=0
```

再实际应用并比对哈希，证明"交付的 patch"就是"被核验的代码"：

```
$ git apply -p1 .../ls7-m1.1-probe-negkey-guard.patch && sha256sum docs/programdb/tools/ls7-m1/*
4aeb8e0592742d229d31c542f16d4728dd0cf3b900259665dce8ac45e6ad50d6  ReferencesInvariantProbe.java
cf7c9f7db216282da462f4ca52527595af3e9a1b2718308c6e5b870908f31657  README.md
```

与工作区修后两文件哈希一致（逐字节相同）。

### README 更新

`README.md:86-104` 新增「## 负键守卫（片设计 §4.4.8；`M1.1` 修）」一节：写明动态表名是主行键的位模式、
`EXT_FROM_ADDRESS` 键为 `-2`、配对判据是存在性 + 相等性、`-1` 不作哨兵（`indexOf` 的 `-1` 是列序号，
与键域无关）、`M1` 首轮 `orphan=1` 即本缺陷、修后读数与 npp 不变、以及"复跑读数落盘前仍记
`BLOCKED:probe-guard`"。原有「如实登记的三处口径」等章节未改。

## 4 静态核对

### 4.1 API 签名对照（探针调用的每个成员都在仓内找到定义）

| 调用 | 仓内签名 | 结论 |
|---|---|---|
| `Table.getSchema()` | `db/Table.java:990` | 一致 |
| `Table.getRecord(long)` | `db/Table.java:1256`（**未找到返回 `null`**，签名为 `DBRecord getRecord(long key) throws IOException`） | 一致；新代码按 `null` 判存在性 |
| `Table.iterator()` | `db/Table.java:2742` | 一致 |
| `RecordIterator.hasNext()/next()` | `db/RecordIterator.java:30/42`（`throws IOException`） | 一致 |
| `Schema.getFieldNames()` | `db/Schema.java:421` | 一致 |
| `DBRecord.getKey()` | `db/DBRecord.java:96` | 一致 |
| `DBRecord.getBinaryData(int)` | `db/DBRecord.java:414` | 一致；NULL 列返回 `null`，故 `Ref Data` 判空成立 |
| `DBHandle.getTable(String)` | `db/DBHandle.java:1177` | 一致 |
| `NativeIndexFieldIterator.*()` | `db/NativeIndexFieldIterator.java:121/132/145/153/157` | 一致 |
| `AddressMap.getKey(Address,boolean)` / `decodeAddress(long)` | `map/AddressMap.java:47/122` | 一致（K1 段未改） |
| `ProgramDB.getAddressMap()` | `ProgramDB.java:1021`（返回 `AddressMapDB implements AddressMap`，`AddressMapDB.java:52`） | 一致（赋给 `AddressMap` 合法） |
| `((ProgramDB) currentProgram).getDBHandle()` | `DomainObjectAdapterDB.java:189`；`ProgramDB extends DomainObjectAdapterDB`（`ProgramDB.java:72`） | 一致 |
| `GhidraScript.getScriptArgs()` / `println(String)` | `GhidraScript.java:742/1035` | 一致 |

### 4.2 结构与模式扫描（剥注释/字符串后）

脚本对 `code-only` 文本做括号配对并正则扫描：

```
未闭合: [] 多余: []
残留 key>=0 守卫: []
残留 first < 0 / previous >= 0: []
'= -1' 赋值次数: 0
```

即：`partnerKey >= 0`、`first < 0`、`previous >= 0` 三类非负假设已全部消失；文件里不再有任何
`= -1` 赋值。`-1` 只剩两处列号判断（`:130` `refDataCol < 0` 表示"该表没有 `Ref Data` 列"、
`:235` `refDataCol >= 0` 表示"列存在"），它们是**列序号**而非键。

### 4.3 javac 21 语法/解析

本环境原无 JDK；本单下载 Temurin **21.0.13.1**（`/tmp/jdk/jdk-21.0.13.1+2`）做工具侧核对。

- 先**汇编级核验**：`javac -d out`（无 classpath，Ghidra 未构建）→ `46 errors`，
  分类全部是解析类：`cannot find symbol` ×35、`package *. does not exist` ×10、
  `method does not override or implement a method from a supertype` ×1，
  **语法类错误 0**（无 `';' expected` / `illegal start` / `reached end of file`）。
- 再**桩编译**：用**逐条抄自仓内源码**的桩（签名见 §4.1）编译**修前**与**修后**两份探针，
  两者均 `rc=0`、零 error：

```
OLD_COMPILE_RC=0
NEW_COMPILE_RC=0
```

> 诚实边界：桩编译证明的是"探针的类型使用与仓内签名相容、且改动未破坏编译"，
> **不等于**"对 Ghidra 本体编译通过"——工作区没有 Ghidra 的 `build/` 与依赖 jar，
> 全量构建（JDK 25 + `fetchDependencies`）不在本单范围。

## 5 行为核验（桩上实跑，非真实语料）

同一套桩 + 同一个 `Harness`（内存表：`FROM REFS` / `TO REFS` / 动态表，行数**合成**、只验守卫逻辑）
分别驱动修前、修后探针，三个场景：

| 场景 | 构造 | 修前 vs 修后 |
|---|---|---|
| `npp` | `FROM` 2 行全非 NULL；`TO` 1 行 NULL + `BigRefList_20000000003fcfa0`（键 `20000000003fcfa0`，正） | **逐字节相同**（`cmp` 通过） |
| `node` | `FROM` 1 行键 `-2` 且 `Ref Data` NULL + `TO` 7 行 NULL/7 张动态表 + `FromBigRefList_fffffffffffffffe` | **仅 1 行变化** |
| `edge` | 0 行动态表 + 一张 `Ref Data` 非 NULL 的 `LEAK` 表 | 仅负键表那 1 行变化；空表渲染不变 |

`node` 场景 diff 原文（唯一变化）：

```
20c20
< DYN name=FromBigRefList_fffffffffffffffe rows=3 first=0000000000000000 last=0000000000000002 gaps=0 pairedNullRows=0 orphan=1
---
> DYN name=FromBigRefList_fffffffffffffffe rows=3 first=0000000000000000 last=0000000000000002 gaps=0 pairedNullRows=1 orphan=0
```

同场景的 `FORM` 两行（修前修后相同，未出现在 diff 里）：

```
FORM table=FROM_REFS present=1 rows=2 null=1 zero=0 nonnull=1 paired=1 orphanNull=0 leaked=0 family=FromBigRefList_
FORM table=TO_REFS present=1 rows=7 null=7 zero=0 nonnull=0 paired=7 orphanNull=0 leaked=0 family=BigRefList_
```

`edge` 场景里"0 行 + 无界"的渲染（修前 `hex(-1)`、修后 `render(null)`）**都是** `first=- last=-`：

```
DYN name=BigRefList_7000 rows=0 first=- last=- gaps=0 pairedNullRows=0 orphan=1
DYN name=FromBigRefList_fffffffffffffffe rows=0 first=- last=- gaps=0 pairedNullRows=1 orphan=0   （修后）
```

> 这组实跑证明"守卫语义翻转"与"既有形态/渲染不变"，**不证明**真实 `node.exe` 库上的最终读数。

## 6 自检：这次改动会不会影响 npp 的既有读数

结论：**不会**。按代码路径逐条说（不是空口保证）：

1. **改动只落在 `DYN`/`K2` 段的伙伴回查与两个打印串**。`FORM`（`registered.containsKey` 名字集合）、
   `K1`、`DYNFAMILY`、`RESULT` 四块一行未动，npp 的 `FORM`/`K1`/`DYNFAMILY`/`RESULT` 读数结构上不可能变。
2. **npp 没有 `FromBigRefList_*`**（DA231：npp `absent=1`，`DYNFAMILY prefix=FromBigRefList_ registered=0`），
   唯一动态表 `BigRefList_20000000003fcfa0` 的后缀是正键 `20000000003fcfa0`。负键分支在 npp 上**不执行**。
3. **正键路径新旧等价**：对 `k >= 0`，旧 `partnerKey >= 0` 恒真；新 `Long.toHexString(k).equals(suffix)`
   对 `BigRefListV0.getTableName()` 生成的名字恒真（名字本来就是这个表达式的结果）。
   两条路径都走到 `partner.getRecord(k)` 的**同一个键、同一行**。
4. **新增的 `record.getKey() == key`** 是同义校验：`Table.getRecord(k)` 按精确键取行，取到即 `getKey()==k`
   （`Table.java:1256` 走 B+ 树叶子按 key 命中），不会把原本配对的变成不配对。
5. **`first`/`last`/`previous` 的哨兵替换对非负键不可区分**：旧 `first < 0`（键恒 ≥0 ⇒ 等价于"未设"）
   ↔ 新 `first == null`；旧 `previous >= 0` ↔ 新 `previous != null`；旧 `hex(-1)` = `-`
   ↔ 新 `render(null)` = `-`。空表/非空表渲染字符串都逐字符相同。
6. **`hex()` 对非负键输出不变**：`String.format("%016x", k)` 与原实现同一分支、同一格式。
   只有**负键**才从 `-` 变成 16 位位模式——这正是本单要修的那类行。
7. 桩上 `npp` 场景实跑 = 佐证（§5 `cmp` 通过）；`edge` 场景也确认空表渲染不变。

唯一的边界（如实登记）：若某语料出现**非规范十六进制**的动态表名（大写、带前导零、
带 `+` 号——`Long.parseUnsignedLong` 能解析但 `Long.toHexString` 不复现），新代码会判 `orphan=1`
而旧代码可能判成配对。这类名字**不可能**由 `BigRefListV0.getTableName()` 产生（§4.4.7 要求字符串精确，
禁止按长度/前导零推断），npp 与 node 的枚举里也没有；若将来出现，工具会把它报成孤儿（可见、可查），
而不是静默配对。

## 7 未做 / 未证

1. **真实语料未复跑**：本沙箱无 `notepad++.exe` / `node.exe` 语料库、无 Ghidra 发行版 headless、
   无 `libghidra_native_db.so`。因此"`FromBigRefList_fffffffffffffffe` 的 `DYN` 行 `orphan` 变 0"
   在**真实 node 库**上的读数，本单只到"判据层面 + 桩上实跑"这一步，需 `M1.1` 复跑落盘（`invariants.txt`）。
2. **native 腿的负键点查未实测**：`DYN` 段对主行的回查走 `Table.getRecord(-2)`；若 native storage
   （`Table.java:1258-1261` → `storage.get(key)`）拒绝负键，该行仍会 `orphan=1`——那是内核侧问题、
   不是守卫问题，本单没有对此下结论。
3. **Ghidra 本体未全量编译**（无 JDK 25 构建产物 / 无依赖 jar）；见 §4.3 的诚实边界。
4. **Rust 侧**：`native/` 对本改动用到的符号零引用（`partnerKey` / `orphanNull` / `invariants.txt` 全无命中），
   本次是纯 Java 工具 + 文档改动。实跑证据：`cargo check --offline --all-targets` **通过**
   （`Finished dev profile ... in 9.83s`，0 error / 144 warning）；`cargo test --offline --lib`
   编到链接阶段失败——`error: linker 'cc' not found`（本环境无 gcc/clang），属环境缺口，与本改动无关。
5. 本单**不改**产品代码、不改 `.gbf`、不改 ABI、不改开关默认、不动 K1 段与 `M1` 已关账结论。

## 8 复现材料（非交付物）

桩 + `Harness` + 六个运行输出存于 `/home/trae/ls7-m1.1-probe-harness/`（`stub/`、`src/`、`old/`、`new/`、
`run-{old,new}-{npp,node,edge}.txt`）；编译运行命令：

```bash
J=/tmp/jdk/jdk-21.0.13.1+2/bin
cd /home/trae/ls7-m1.1-probe-harness
$J/javac -nowarn -d out-old $(find stub -name '*.java') src/Harness.java old/ReferencesInvariantProbe.java
$J/javac -nowarn -d out-new $(find stub -name '*.java') src/Harness.java new/ReferencesInvariantProbe.java
$J/java -cp out-old Harness node > run-old-node.txt
$J/java -cp out-new Harness node > run-new-node.txt
diff run-old-node.txt run-new-node.txt
```

工作区状态：`HEAD = 83b6eb0a`（分支 `trae/agent-5db4600770641b6e`），两文件已按 patch 改好但**未提交**；
`git apply --check` 是在 `git archive` 出的基线原文上做的，与本工作树是否已改无关。
另：为便于在预览区直接打开，同一份三件交付物在工作区 `ls7-m1.1/` 下有一份**镜像**（未跟踪目录，
不进 patch、不影响 `git apply --check`）。
