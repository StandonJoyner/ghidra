# LS-6 M3 `Composite Data Types#8` `lenDiff=2` 归因（只读，零改动）

- 基线：`b9b65c0ea186a5bba3318823c04e81a4904a1824`（master）
- 被归因 run：`51050294492`（LS-6 M3 出口取证，pair job `157620412741`）
- 对照 run：`50734276216`（LS-8 M3 出口取证，`MASKED-IDENTICAL`）
- 本报告不改任何代码 / 脚本 / 判据 / 掩码 / ABI，不建 PR；工作树仍在该 commit，`git status` 干净。

---

## 0. 一句话结论

1. **`lenDiff` 不是字节数，是行数。** `Composite Data Types#8` 是**零列**的索引表（`key=0x33`、`fields=` 空），两腿里**每一行的行体都是 0 字节**，所以「2 字节行体长度差」这个前提不成立——该表不存在行体长度差，也不存在任何逐字节行体差异。
2. **这 2 = 恰好一条索引键只在 java 腿、一条只在 native 腿**（同一行在两侧各占一个"单边键"）。`#8` 的键是 `IndexField(Long,Long)` 定长 16 B = 列 8「Source Data Type ID」+ 主键「Data Type ID」。
3. 该行就是负载新建的那张结构 `LS6M2-RET`：新建本地数据类型的 `Source Data Type ID` 由 `UniversalIdGenerator.nextID()` **每个 JVM 随机分配**，两腿各一个 JVM，故两腿键值必然不同。
4. 掩码窗口 `[n-32, n-8)` 正好盖住主表列 8/9/10，所以主表侧只报 `diffRows=1 maskedRows=1 unmaskedRows=0`；**索引键不在任何行体里，掩码够不着**，工具把它记进 `lenDiff` 且不给偏移。这是"掩码字段经由索引键泄漏"，既不是"未掩码的实测差异"，也不是"行体长度变了"。
5. LS-8 M3 `lenDiff=0` 是因为 LS-8 的负载**不建数据类型**：LS-8 的 `Composite Data Types` / `Label History` / `Memory Blocks` / `Sub Memory Blocks` 行数与 LS-6 的**负载前源库**逐项相等（见 §5 表）。
6. 与 `subs-key`（`alloc_put_key` + `updateMaxKeyFromNative`）无关：该修复落在内存块/子块表的键分配与 master 的 maxKey 水位，碰不到数据类型表；同 run 的 `Memory Blocks` / `Sub Memory Blocks` 掩码读数全绿（`diffRows=0 lenDiff=0`）。

---

## 1. 证据来源（可复核）

| 项 | 值 |
|---|---|
| run | `51050294492`，head `22062070669bbdd1b3cfdb7f751d432f32b2cc0c` |
| artifact | `ls6-m3-pair-evidence`，id `17544066940`，**185 896 B**，digest `sha256:52ecbd22a43deb86589c1fd0b3adcb0efcf35160df352462ba295e57f5020578` |
| 对照 artifact | `ls8-m3-pair`，id `17409513536`，**53 021 B**，digest `sha256:2096b5026cc09bb22f14b30251f933f0b74e2fd7c6726b8685f072f907b2c716` |
| 取法 | `gh run download <run> --repo StandonJoyner/ghidra -n <artifact> -D <dir>` |

本目录 `evidence/` 内的文件（字节数 / sha256 见 [SHA256SUMS](computer:///workspace/ghidra-t8t3bx6i/ls6-m3-lendiff/SHA256SUMS)）：

| 文件 | 来源 | 作用 |
|---|---|---|
| `ls6-51050294492-full-db-mask-npp.txt` (8 618 B) | run 51050294492 | npp 全库掩码逐表读数（正文） |
| `ls6-51050294492-full-db-mask-node.txt` (10 286 B) | run 51050294492 | node 全库掩码逐表读数（正文） |
| `ls6-51050294492-list-{source,legA,legB}-{npp,node}.txt` | run 51050294492 | `dbdump --list`，给出 `#8` 的 `key=0x33 / fields=` / `rows=` |
| `ls8-50734276216-full-db-mask-{npp,node}.txt` | run 50734276216 | LS-8 对照读数 |
| `quotes-*.txt` | 上述文件的抽取 | 报告里引用行的原件（便于逐字核对） |
| `provenance.txt` | — | run/artifact/命令/本沙箱缺口逐条记录 |

---

## 2. 问题 1：到底是哪一行？两腿行体各是什么？逐字节 diff 在哪？

### 2.1 该表的形状（两腿、两语料都同）

`dbdump --list` 原文（`list-legA-npp.txt`，`list-legB-npp.txt` 与之**逐字节相同**；node 同形）：

```
Composite Data Types	ver=6	root=556	key=0x03	fields=4,4,6,3,2,2,2,3,3,3,3,2,2	rows=27	reader=ok
Composite Data Types#3	ver=0	root=554	key=0x33	fields=	rows=27	reader=ok
Composite Data Types#8	ver=0	root=555	key=0x33	fields=	rows=27	reader=ok
```

`fields=` 为空 ⇒ **零列**。`key=0x33` ⇒ 键类型 `IndexField(LongField, LongField)`（`(3<<4)|3`）。

### 2.2 行体：两腿都是空，长度恒为 0

- 零列 ⇒ 索引行没有列值可编码。写路径两侧都显式写空体：
  - 内核侧 `NativeFieldKeyTable.put(byte[] keyBytes)` 的注释与实现就是 "Insert one index entry (**empty body**)"，`body == null → bodyLen = 0`（[NativeFieldKeyTable.java](file:///workspace/ghidra-t8t3bx6i/Ghidra/Framework/DB/src/main/java/db/NativeFieldKeyTable.java#L157-L190)）。
  - Java 侧 `FieldIndexTable.addEntry` 落 `indexTable.getSchema().createRecord(f)`，schema 的 `fields` 为 `{}`（[FieldIndexTable.java](file:///workspace/ghidra-t8t3bx6i/Ghidra/Framework/DB/src/main/java/db/FieldIndexTable.java#L84-L90)、[同文件 addEntry](file:///workspace/ghidra-t8t3bx6i/Ghidra/Framework/DB/src/main/java/db/FieldIndexTable.java#L272-L285)）。
- 交叉验证：同一 master 表在旧库里 `DIGEST Composite Data Types#8 count=50 keyfnv=feea6b62c4c649f7 **bodyfnv=cbf29ce484222325**`（`docs/programdb/evidence/rust-core/ls1/C5e/full-db-bytecompare-mapped/dbdump-true.txt`）。`cbf29ce484222325` 正是 FNV-1a 64 的 offset basis（[TableRawDigest.java](file:///workspace/ghidra-t8t3bx6i/Ghidra/Framework/DB/ghidra_scripts/TableRawDigest.java#L78)；kernel 同值 [native_reader.rs](file:///workspace/ghidra-t8t3bx6i/native/ghidra-native/src/db/native_reader.rs#L453-L483)），即"一行列值都没哈希"= 零列/空体。仓库里所有 `#N` 索引表（`Symbols#0/#1/#2/#5/#6/#9/#10/#14`、`Label History#0`、`Thunk Functions#0` …）全是这个值。
- 因此 `dbdump --raw "Composite Data Types#8"` 在两腿里都会是 27 行 `RAW … key=<32 位十六进制> body=`（body 为空串）。

**结论（问题 1 前两问）**：
- 两腿行体字节 = **空**，长度 = **0 B / 0 B**；
- **逐字节 diff 位置：不存在**（没有可比的 body 字节，`unmaskedByteOffsets=[-]` 因此是准确的）。

### 2.3 哪一行（键值）——能证到哪一步

**能证的（严格，不靠猜）**：

1. 两腿 `#8` 都是 27 行且 `ROWCOUNT-DIFF` 未出现（`presenceDiff=0 rowCountDiff=0`）。
   `lenDiff` 的两个分支（单边键 / 同行体长度不等）里，长度分支要求 body 长度 0≠0，不可能成立；故 2 **全部来自单边键**。
2. 行数相等 ⇒ `#java_only == #native_only`；`lenDiff = #java_only + #native_only = 2` ⇒ **恰好 1 条 java-only + 1 条 native-only**，即**恰好一行的索引键被替换**。
3. 同一行的另一张索引 `#3`（列 3 `Category ID` 的索引）`lenDiff=0` ⇒ 两腿 `#3` 键集合完全相同。`#3` 键 = `(CategoryID, 主键)` ⇒ 该行的**主键两腿相同、Category 也相同**，两侧都不缺行。
4. 主表 `Composite Data Types` `diffRows=1 / maskedRows=1 / unmaskedRows=0 / lenDiff=0` ⇒ 两腿主表键集合相同，且**唯一一行**的差异字节全部落在掩码窗口 `[n-32, n-8)`。
5. `#8` 键 = `(列8 Source Data Type ID, 主键)`。由 3 可知主键相同，由 2 可知键值变了 ⇒ **变的是列 8 的值**。而列 8 的字节偏移 `n-32..n-24` 正落在掩码窗口内 ⇒ 与 4 的"唯一一行、全在窗口内"是**同一个事件**（若列 8 变了而主表那行没进 `diffRows`，或反之，都会自相矛盾）。

⇒ **可以判定：差异行 = 两腿各自新建的那一行，差异字段 = 主表列 8（Source Data Type ID），差异性质 = 值不同（不是长度不同）。**

**结构上锁定是哪一行（强推断，非读数）**：负载里唯一的数据类型创建点是
`new StructureDataType("LS6M2-RET", 16)`（[FunctionWritePayload.java](file:///workspace/ghidra-t8t3bx6i/docs/programdb/tools/ls6-m2/FunctionWritePayload.java#L166-L173)），
且行数正好 **源库 +1**（§5 表）。新建本地类型的 `Source Data Type ID` 由
`UniversalIdGenerator.nextID()` 赋值（[DataTypeManagerDB.java](file:///workspace/ghidra-t8t3bx6i/Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/data/DataTypeManagerDB.java#L2902-L2938)：`sourceArchive == null` → `id = UniversalIdGenerator.nextID()` → `createStructure(..., id.getValue())`），
每腿一个 JVM ⇒ 两腿不同值。

**读不到的**：这 27 条键的十六进制、被替换的那对键的具体数值（两个随机 UnID）。原因见 §6，不猜。

---

## 3. 问题 2：`#8` 的列布局，2 落在哪一列、是否掩码覆盖

### 3.1 主表 13 列（`Composite Data Types`）

schema 见 [CompositeDBAdapterV5V6.java](file:///workspace/ghidra-t8t3bx6i/Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/data/CompositeDBAdapterV5V6.java#L58-L90)，
索引列声明为 `new int[] { CAT_COL(3), UNIVERSAL_DT_ID_COL(8) }` ⇒ `#3`=Category 索引，`#8`=**Source Data Type ID 索引**。
`dbdump --list` 的 `fields=4,4,6,3,2,2,2,3,3,3,3,2,2` 与 13 列一一对上：

| 列号 | 名称 | 类型 | 编码 | 变长 | 宽度 |
|---|---|---|---|---|---|
| 0 | Name | StringField | 4 | 是 | 变长 |
| 1 | Comment | StringField | 4 | 是 | 变长 |
| 2 | Is Union | BooleanField | 6 | 否 | 1 |
| 3 | Category ID | LongField | 3 | 否 | 8 |
| 4 | Length | IntField | 2 | 否 | 4 |
| 5 | Alignment | IntField | 2 | 否 | 4 |
| 6 | Number Of Components | IntField | 2 | 否 | 4 |
| 7 | Source Archive ID | LongField | 3 | 否 | 8 |
| 8 | **Source Data Type ID** | LongField | 3 | 否 | 8 |
| 9 | Source Sync Time | LongField | 3 | 否 | 8 |
| 10 | Last Change Time | LongField | 3 | 否 | 8 |
| 11 | Pack | IntField | 2 | 否 | 4 |
| 12 | MinAlign | IntField | 2 | 否 | 4 |

定长尾部合计 `1+8+4+4+4+8+8+8+8+4+4 = 61 B`，于是（`n` = 行体长度）：

| 尾部区间 | 列 |
|---|---|
| `n-40 .. n-32` | 7 Source Archive ID |
| **`n-32 .. n-24`** | **8 Source Data Type ID** ← 掩码窗口起点 |
| **`n-24 .. n-16`** | 9 Source Sync Time |
| **`n-16 .. n-8`** | 10 Last Change Time ← 掩码窗口终点（不含） |
| `n-8 .. n-4` | 11 Pack |
| `n-4 .. n` | 12 MinAlign |

掩码规则 `"Composite Data Types": lambda n: [(max(0, n-32), max(0, n-8))]`（[full_db_mask_compare.py](file:///workspace/ghidra-t8t3bx6i/docs/programdb/tools/ls8-m3/full_db_mask_compare.py#L24-L32)）
⇒ **窗口正好等于列 8 + 列 9 + 列 10** 这三支。这也解释了为什么主表侧只可能是 `maskedRows`。

### 3.2 `#8` 表自身：零列、键定长 16 B

- 零列（`fields=`），所以"2 落在哪一列"在 `#8` 上**无解——它不落在任何列**。
- 键 = `IndexField`，`length() = indexedField.length() + primaryKey.length()`，`isVariableLength() = indexedField.isVariableLength()`（[IndexField.java](file:///workspace/ghidra-t8t3bx6i/Ghidra/Framework/DB/src/main/java/db/IndexField.java#L106-L130)）。两段都是 `LongField`（8 B，定长）⇒ 键**恒 16 B**，无长度前缀、无变长、无"key 列表编码"。
- `#N` 这个后缀不是表名的一部分，而是 master 记录里的 `indexed_column`：`label() = name + "#" + indexed_column`（[native_reader.rs](file:///workspace/ghidra-t8t3bx6i/native/ghidra-native/src/db/native_reader.rs#L81-L90)）。

**结论（问题 2）**：这 2 **不是字节、也不落在 `#8` 的任何列**；它对应主表**列 8 `Source Data Type ID`** 的值在两腿不同，而列 8 **正是掩码覆盖的字段**（窗口 `[n-32,n-8)` 的第一支）。

---

## 4. 问题 3：是"工具无法定位"还是"真的未掩码差异"？

先看工具到底怎么数（[compare_rows](file:///workspace/ghidra-t8t3bx6i/docs/programdb/tools/ls8-m3/full_db_mask_compare.py#L90-L119)）：

```python
for key in sorted(set(java_rows) | set(native_rows)):
    if key not in java_rows or key not in native_rows:
        len_diff += 1          # ← 单边键：记一次 lenDiff，直接跳过，永不报偏移
        continue
    java_body = java_rows[key]; native_body = native_rows[key]
    if len(java_body) != len(native_body):
        len_diff += 1          # ← 同行体长度不等：也记一次 lenDiff，直接跳过
        continue
    ...
```

三条候选逐个检验：

| 候选 | 判定 | 证据 |
|---|---|---|
| (a) 行体长度变了，工具没法按偏移套掩码 | **假** | `#8` 零列、行体 0 B（§2.1/2.2），`0 != 0` 永不成立；仓库里 `#8` 的 `bodyfnv` 恒为 FNV offset basis |
| (b) 真的存在未掩码的实测差异 | **假** | `unmaskedRows=0` 是真实读数：主表唯一差异行**全部**落在 `[n-32,n-8)`；任何列 0/1/2/11/12 的差异都会被记成 `unmaskedRows=1` 并给出 `unmaskedByteOffsets`，实际是 `[-]` |
| (c) 工具"无法定位" | **真（但要说清是哪种定位不了）** | 单边键分支只做集合成员判定，不比较键字节、不给偏移；且 `MASK_RULES` 里根本没有 `Composite Data Types#8` 这一项，索引表既没有掩码规则、键也从不进入字节比对 |

**真正的判定（证据级，不是倾向）**：
差异是**真实存在的、确定性的、且被 DA186 掩码语义覆盖**——它落在"随机 UnID"这一类，但该字段同时是 `#8` 的索引键，键不在行体里，掩码够不着。所以：

- 对**行体**而言 `unmaskedRows=0` 正确，没有"漏检的未掩码字节"；
- 对**索引键**而言存在实测差异（键值不同），工具把它降级成一个不带归因的 `lenDiff` 计数。
- 因此 `lenDiff>0 && unmaskedRows==0` 在本表上**不代表**"有未掩码差异"，也**不代表**"引擎写出了不同的逻辑行"；它代表"被掩码的随机字段经由索引键泄漏，工具的粒度看不见"。

### 对 M3 关账的含义

- 设计 §4.2 的五条判据与 `#8` 无关：该表不在判据 1/3/4 的表集里，`#8` 只出现在**加项**（README 明写"不是设计 §4.2 条目，也不能替代判据 4 的四层 digest"，[README.md](file:///workspace/ghidra-t8t3bx6i/docs/programdb/tools/ls6-m3/README.md#L15)、[判据映射表](file:///workspace/ghidra-t8t3bx6i/docs/programdb/tools/ls6-m3/README.md#L50-L63)）。
- 但工具 README 第 59 行与脚本尾部把加项也做成 fatal（"非 `MASKED-IDENTICAL` 即 fatal"，[run-ls6-function-m3-pair.sh](file:///workspace/ghidra-t8t3bx6i/docs/programdb/tools/ls6-m3/run-ls6-function-m3-pair.sh#L654-L658)）。所以现状是"**判据不中**"，不是"**引擎行为不等**"。
- 该差异**每次都会发生**（随机 UnID + 新建类型是确定动作），不是间歇 flake；只要负载建数据类型，这个加项就不可能绿。

可选路径（仅列影响与风险，供 owner 裁，本报告不裁、不动手）：

| 选项 | 影响 | 风险 |
|---|---|---|
| A. 探针侧给 `LS6M2-RET` 固定 `setUniversalID(...)` | 加项转绿；两腿同 ID | 改取证探针（本片已冻结）；且不再代表"用户新建类型"的真实路径，等于给判据让路 |
| B. 比对工具把索引键纳入归因（按 indexed column 套同一 DA186 窗口，或单边键单列一栏） | 差异被正确归因为"掩码字段泄漏" | 改掩码/工具 = 改判据，需 owner 裁；有放宽门禁的风险 |
| C. 认定加项不属 §4.2，按"负载引入的随机 UnID、非引擎差异"记账关账 | 与 §4.2 五条全过的事实一致 | 需要显式裁定；否则脚本仍 fatal |
| D. 要求引擎两侧产出同一 UnID | — | 越界：UnID 本就是 per-DB 随机，产品侧改随机源等于改行为 |

---

## 5. 问题 4：为什么 LS-8 M3 是 `lenDiff=0`，LS-6 M3 多出这 2

### 5.1 行数对照：LS-8 ≡ LS-6 的**负载前源库**

| 读数 | LS-8 `50734276216`<br>npp / node | LS-6 源库（负载前）<br>npp / node | LS-6 两腿<br>npp / node |
|---|---|---|---|
| `Composite Data Types` rows | **26 / 28** | **26 / 28** | **27 / 29** |
| `Composite Data Types#8` lenDiff | **0 / 0** | — | **2 / 2** |
| `Label History` rows | **11 488 / 83 856** | **11 488 / 83 856** | **11 499 / 83 867** |
| `Memory Blocks` rows | **8 / 8** | **8 / 8** | **9 / 9** |
| `Sub Memory Blocks` rows | **15 / 13** | **15 / 13** | **16 / 14** |
| `Data Type Archive IDs` diffRows | **0 / 0** | — | **1 / 1** |

（LS-8 列见 `ls8-50734276216-full-db-mask-*.txt`；源库列见 `ls6-…-list-source-*.txt`；末列见 `ls6-…-full-db-mask-*.txt` 与 `list-legB-*.txt`。）

读法：LS-8 的每个计数与 LS-6 的**负载前源库完全相同**（26/28、11488/83856、8/8、15/13）。LS-8 的负载是 relocation 写负载（其 `payload.txt` 通篇 `PAYLOAD n addr=… type=… status=…`，无数据类型创建），**没有新增**复合类型行、标签历史行、块行。LS-6 的全部增量都来自本片负载：

- +1 `Memory Blocks`（`LS6M2-SCRATCH`）、+1 `Sub Memory Blocks`；
- +11 `Label History`（负载新建函数/标签带来的历史行），LS-6 掩码里正好 `Label History diffRows=11 maskedRows=11`；
- **+1 `Composite Data Types` = `LS6M2-RET`**，掩码里正好 `diffRows=1 maskedRows=1`；
- `Data Type Archive IDs` 从 0 变 1（创建数据类型会写本地 archive 记录的 sync time/dirty 尾部，掩码窗口恰是末 8 字节）。

### 5.2 是不是"函数负载引入了新的变长内容（比如 index row 的 key 列表编码）"？

**不是。** `#8` 的键是 `IndexField(Long,Long)`，**定长 16 B**（§3.2），没有长度前缀、没有列表、没有字符串；行体零列。变长串只在主表列 0/1（Name/Comment），而那两列若有差异会落在行体**前部**、不会被掩码，`unmaskedRows` 就会 ≥1——实际是 0。所以"新增变长内容"与读数不符。

### 5.3 是不是"这轮修复（maxKey 采纳 / alloc_put_key）改变了什么"？

**不是，三条独立证据**：

1. 作用域：`alloc_put_key` 只服务于 **mem_struct** 的块/子块表键分配（[mem_struct.rs](file:///workspace/ghidra-t8t3bx6i/native/ghidra-native/src/db/mem_struct.rs#L600-L655)，调用点 `alloc_put_key(blocks_table)` / `alloc_put_key(subs_table)` 见 `:2803` / `:2853`）；`updateMaxKeyFromNative` 只抬高 master 记录里的 maxKey 水位（[Table.java](file:///workspace/ghidra-t8t3bx6i/Ghidra/Framework/DB/src/main/java/db/Table.java#L355-L374)）。两者都不产生数据类型行、不改 UnID。
2. 数据：同 run 的 `Memory Blocks`（9/9）与 `Sub Memory Blocks`（16/14）掩码读数 `diffRows=0 maskedRows=0 unmaskedRows=0 lenDiff=0`——修复如果留下痕迹，最该出现在这两张表。
3. 语义：`#8` 的键字节由 Java 侧 `IndexField` 算出后**原样**交给内核（`writeKeyBytes(f)` → `writer.put(keyBytes)`，[FieldIndexTable.java](file:///workspace/ghidra-t8t3bx6i/Ghidra/Framework/DB/src/main/java/db/FieldIndexTable.java#L295-L320)）；键值相同则字节相同。所以键不同只能来自**值**不同（列 8 的值），与写入通道无关。

### 5.4 那"多出的 2"到底是什么

`lenDiff` 从 0 变 2，等价于"受影响行数从 0 变 1，两侧各计 1 次"。触发条件就一条：**负载新建了一个本地数据类型**（`LS6M2-RET`），其 `Source Data Type ID` 是 per-JVM 随机 → 主表该行在掩码窗口内变（`maskedRows=1`）、`#8` 该键两侧各失配一次（`lenDiff=2`）、`#3` 因 Category/主键相同仍全配（`lenDiff=0`）。LS-8 没有这个动作，所以恒 0。

---

## 6. 读不到的部分（明确写清，未猜）

| 想要 | 状态 | 卡在哪一步 |
|---|---|---|
| `#8` 27 条键的十六进制（含被替换的那对键） | **读不到** | artifact `ls6-m3-pair-evidence` 只有 `$EVIDENCE` 文本（185 896 B），不含 `.gbf`，也不含任何 `dbdump --raw` 输出；作业日志 `grep -c "RAW "` = **0**（2 285 139 B / 13 324 行全量日志） |
| 被替换键的具体两个 UnID 数值 | **读不到** | 同上；UnID 是 per-JVM 随机，事后也无从反推 |
| 主表差异行的逐字节偏移清单 | **读不到** | 工具只在 `unmaskedRows>0` 时打印 `unmaskedByteOffsets`；本行全部落在掩码内，按设计不打印 |
| 重建同两份库再读 | **不可行（已实测）** | 本沙箱无 JDK 25（`java` 不在 PATH）、无 `dependencies/`、无 Ghidra 发行树、全盘无 `dbdump` 二进制、全盘无语料（`notepad++.exe` / `node.exe`），两腿 `.gbf` 只存在过 CI 工作区且按 README:85 不入库 |

要真正读到键值，需要**改**取证产物或 CI（例如把 `build/ls6-m3/<tag>/` 的 `.gbf` 一并上传，或在 pair 脚本里加一行 `dbdump --raw "Composite Data Types#8"`）。那属于改脚本/改 CI，超出本次只读授权，故不做。

---

## 7. 复算用的只读命令

```bash
# 1) 拿两份 artifact（只读）
gh run download 51050294492 --repo StandonJoyner/ghidra -n ls6-m3-pair-evidence -D /tmp/ls6
gh run download 50734276216 --repo StandonJoyner/ghidra -n ls8-m3-pair        -D /tmp/ls8

# 2) #8 的读数与形状
grep 'Composite Data Types#8' /tmp/ls6/ls6-m3/evidence/20261222-m3/full-db-mask-*.txt
grep '^Composite Data Types' /tmp/ls6/ls6-m3/evidence/20261222-m3/list-*.txt

# 3) LS-8 对照
grep -E 'Composite Data Types|Label History|Memory Blocks' /tmp/ls8/evidence/full-db-mask-*.txt

# 4) 校验摘要（两腿 list 是否逐字节相同；相同则表形状/行数/根都一致）
sha256sum /tmp/ls6/ls6-m3/evidence/20261222-m3/list-leg{A,B}-npp.txt
```

可复算的关键等式：
- `lenDiff(#8) = #java_only + #native_only`，行数相等 ⇒ 两者相等 ⇒ `2 ⇒ 1+1`；
- `#3 lenDiff=0` ⇒ 同一 `(Category, 主键)` 两腿都在 ⇒ 主键相同；
- `#8` 键 = `(列8, 主键)` ⇒ 键差只能来自列 8；
- 列 8 的字节区间 `n-32..n-24` ⊂ 掩码窗口 `[n-32, n-8)` ⇒ 与主表 `maskedRows=1` 同一事件。

---

## 附录 A：原文证据摘录（逐字）

**A.1 npp（run 51050294492，`full-db-mask-npp.txt`）**

```
TABLE Composite Data Types rows=27 diffRows=1 maskedRows=1 unmaskedRows=0 lenDiff=0 unmaskedByteOffsets=[-]
TABLE Composite Data Types#3 rows=27 diffRows=0 maskedRows=0 unmaskedRows=0 lenDiff=0 unmaskedByteOffsets=[-]
TABLE Composite Data Types#8 rows=27 diffRows=0 maskedRows=0 unmaskedRows=0 lenDiff=2 unmaskedByteOffsets=[-]
TABLE Data Type Archive IDs rows=1 diffRows=1 maskedRows=1 unmaskedRows=0 lenDiff=0 unmaskedByteOffsets=[-]
TABLE Label History rows=11499 diffRows=11 maskedRows=11 unmaskedRows=0 lenDiff=0 unmaskedByteOffsets=[-]
```
```
RESULT: MASKED-DIFF tables=100 compared=74 unsupported=0 diffRows=13 maskedRows=13 unmaskedRows=0 lenDiff=2 presenceDiff=0 rowCountDiff=0
```

**A.2 node（同 run，`full-db-mask-node.txt`）**

```
TABLE Composite Data Types rows=29 diffRows=1 maskedRows=1 unmaskedRows=0 lenDiff=0 unmaskedByteOffsets=[-]
TABLE Composite Data Types#3 rows=29 diffRows=0 maskedRows=0 unmaskedRows=0 lenDiff=0 unmaskedByteOffsets=[-]
TABLE Composite Data Types#8 rows=29 diffRows=0 maskedRows=0 unmaskedRows=0 lenDiff=2 unmaskedByteOffsets=[-]
TABLE Data Type Archive IDs rows=1 diffRows=1 maskedRows=1 unmaskedRows=0 lenDiff=0 unmaskedByteOffsets=[-]
TABLE Label History rows=83867 diffRows=11 maskedRows=11 unmaskedRows=0 lenDiff=0 unmaskedByteOffsets=[-]
```
```
RESULT: MASKED-DIFF tables=114 compared=88 unsupported=0 diffRows=13 maskedRows=13 unmaskedRows=0 lenDiff=2 presenceDiff=0 rowCountDiff=0
```

**A.3 LS-8 对照（run 50734276216）**

```
TABLE Composite Data Types rows=26 diffRows=0 maskedRows=0 unmaskedRows=0 lenDiff=0 unmaskedByteOffsets=[-]
TABLE Composite Data Types#8 rows=26 diffRows=0 maskedRows=0 unmaskedRows=0 lenDiff=0 unmaskedByteOffsets=[-]
TABLE Data Type Archive IDs rows=1 diffRows=0 maskedRows=0 unmaskedRows=0 lenDiff=0 unmaskedByteOffsets=[-]
TABLE Label History rows=11488 diffRows=0 maskedRows=0 unmaskedRows=0 lenDiff=0 unmaskedByteOffsets=[-]
RESULT: MASKED-IDENTICAL tables=100 compared=71 unsupported=0 diffRows=0 maskedRows=0 unmaskedRows=0 lenDiff=0 presenceDiff=0 rowCountDiff=0
```
```
TABLE Composite Data Types rows=28 diffRows=0 maskedRows=0 unmaskedRows=0 lenDiff=0 unmaskedByteOffsets=[-]
TABLE Composite Data Types#8 rows=28 diffRows=0 maskedRows=0 unmaskedRows=0 lenDiff=0 unmaskedByteOffsets=[-]
TABLE Data Type Archive IDs rows=1 diffRows=0 maskedRows=0 unmaskedRows=0 lenDiff=0 unmaskedByteOffsets=[-]
TABLE Label History rows=83856 diffRows=0 maskedRows=0 unmaskedRows=0 lenDiff=0 unmaskedByteOffsets=[-]
RESULT: MASKED-IDENTICAL tables=114 compared=85 unsupported=0 diffRows=0 maskedRows=0 unmaskedRows=0 lenDiff=0 presenceDiff=0 rowCountDiff=0
```

**A.4 表形状（`dbdump --list`，npp；legA 与 legB 文件 sha256 相同）**

```
Composite Data Types	ver=6	root=556	key=0x03	fields=4,4,6,3,2,2,2,3,3,3,3,2,2	rows=27	reader=ok
Composite Data Types#3	ver=0	root=554	key=0x33	fields=	rows=27	reader=ok
Composite Data Types#8	ver=0	root=555	key=0x33	fields=	rows=27	reader=ok
```
源库同一行：`rows=26`（node：源库 28 → 两腿 29）。

**A.5 旧库的同表摘要（证明零列/空体，`docs/programdb/evidence/rust-core/ls1/C5e/full-db-bytecompare-mapped/dbdump-true.txt`）**

```
DIGEST Composite Data Types#8 count=50 keyfnv=feea6b62c4c649f7 bodyfnv=cbf29ce484222325
```

---

## 附录 B：代码定位（本 commit `b9b65c0e`）

| 事实 | 位置 |
|---|---|
| 表名 `Composite Data Types` | [CompositeDBAdapter.java](file:///workspace/ghidra-t8t3bx6i/Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/data/CompositeDBAdapter.java#L34) |
| 13 列 schema 与索引列 3/8 | [CompositeDBAdapterV5V6.java](file:///workspace/ghidra-t8t3bx6i/Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/data/CompositeDBAdapterV5V6.java#L41-L90) |
| 列 8 写入 `sourceDataTypeID` | 同文件 `createRecord`（`setLongValue(UNIVERSAL_DT_ID_COL, sourceDataTypeID)`） |
| 新建本地类型 → 随机 `UniversalIdGenerator.nextID()` | [DataTypeManagerDB.java](file:///workspace/ghidra-t8t3bx6i/Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/data/DataTypeManagerDB.java#L2902-L2938) |
| 负载新建结构 `LS6M2-RET` | [FunctionWritePayload.java](file:///workspace/ghidra-t8t3bx6i/docs/programdb/tools/ls6-m2/FunctionWritePayload.java#L166-L173) |
| 索引表零列 + 键 = IndexField | [FieldIndexTable.java](file:///workspace/ghidra-t8t3bx6i/Ghidra/Framework/DB/src/main/java/db/FieldIndexTable.java#L84-L90) |
| 索引行写空体（内核侧） | [NativeFieldKeyTable.java](file:///workspace/ghidra-t8t3bx6i/Ghidra/Framework/DB/src/main/java/db/NativeFieldKeyTable.java#L157-L190) |
| IndexField 定长/变长判定与编码 | [IndexField.java](file:///workspace/ghidra-t8t3bx6i/Ghidra/Framework/DB/src/main/java/db/IndexField.java#L106-L130) |
| `#N` 标签来自 master 的 indexed_column | [native_reader.rs](file:///workspace/ghidra-t8t3bx6i/native/ghidra-native/src/db/native_reader.rs#L81-L90) |
| 掩码规则与 lenDiff 语义 | [full_db_mask_compare.py](file:///workspace/ghidra-t8t3bx6i/docs/programdb/tools/ls8-m3/full_db_mask_compare.py#L24-L32)、[:90-L119](file:///workspace/ghidra-t8t3bx6i/docs/programdb/tools/ls8-m3/full_db_mask_compare.py#L90-L119) |
| DA186 Q4=a 掩码口径原文 | [decision-log-da153-slices.md](file:///workspace/ghidra-t8t3bx6i/docs/programdb/decision-log-da153-slices.md#L375) |
| 加项 fatal 的落点 | [README.md](file:///workspace/ghidra-t8t3bx6i/docs/programdb/tools/ls6-m3/README.md#L59)、[run-ls6-function-m3-pair.sh](file:///workspace/ghidra-t8t3bx6i/docs/programdb/tools/ls6-m3/run-ls6-function-m3-pair.sh#L654-L658) |
| subs-key 修复作用域 | [mem_struct.rs](file:///workspace/ghidra-t8t3bx6i/native/ghidra-native/src/db/mem_struct.rs#L600-L655)、[Table.java](file:///workspace/ghidra-t8t3bx6i/Ghidra/Framework/DB/src/main/java/db/Table.java#L355-L374) |
