# LS-8 M1 `keyfnv` 差异只读诊断

- 基线：master `a58a482c0fb38c19123e14aba781775101a190e8`
- 分支：`ls8-keyfnv-diag`（本地，非 detached HEAD）；提交 `6931bcc9`、`39e8558e`
- 范围：**未改产品代码**，只新增 1 个 Java 测试探针、1 个 Rust 测试探针、1 个 scratch workflow
- 未 push、未合并、未改 master

## 0. 结论（先行）

**判定：键编码（key encoding），不是迭代顺序，也不是键比较规则。**

置信度：静态证据 **0.90**；最终以探针在 CI 同一 `.gbf` 上的输出为准（探针已按「可判定」设计，
不是再猜一次）。

具体机制：

- Java oracle `TableRawDigest.java` 用
  `rec.getFieldValue(col).getBinaryData() + rec.getKeyField().getBinaryData()` 组复合键
  （`TableRawDigest.java:72-79`）。
- 对 `StringField`，`getBinaryData()` 返回**不含 4 字节长度前缀的裸值**（`StringField.java:175-177`），
  而 `StringField.write` 写的是 `[i32 len][bytes]`（`StringField.java:108-114`）。
  此外 oracle 取的是主表记录里的**未截断**值，索引存储的值在编码长度 ≥64 时已被
  `IndexField` 截断到 60 个字符（`IndexField.java:30,42-56`；`StringField.java:197-202`）。
- 内核 `TableRawDigest` 的对照面 `gn_table_raw_iter_*` 返回节点里的**全存储编码**：
  `[i32 len][value][pk]`，且是截断后的值（`fieldnode.rs:164-185`；
  `native_reader.rs:470-476` 直接 hash 这些字节）。
- 因此每个 `0x34`（`IndexField(String,Long)`）键都差 4 字节前缀；长值还多一处截断差异。
  `count` 相等、`keyfnv` 不同，正好吻合。

**一个必须纠正的推断**：索引 backing table 有 0 列，`bodyfnv` 两侧恒为 FNV 初值
（`native_reader.rs:486-493` 对空列序列不改状态；`TableDigest.java:86-95` 同理）。
所以「`bodyfnv` 相等」**不能**说明两腿行序相同，也不能用来排除顺序假设。顺序必须靠探针逐键比较。

## 1. 静态核对（6 张表）

### 1.1 schema、索引列、键形状

`dbdump --list` 的 npp 语料证据（`docs/programdb/evidence/rust-core/g3/logs/dbdump-list-java-gbf.txt`，
行号为 UTF-16 转 UTF-8 后的行号）：

| 表 | 主表 ver / 字段 | 索引列 | 索引键型 | 出处 |
|---|---|---|---:|---|
| `Symbols#0` | 6 / `4,3,3,0,0,3,3,3,2,4,4,4,4,2,3` + sparse 扩展 | 0 `Name` = String | **`0x34`** | `SymbolDatabaseAdapterV6.java:40,69-80,90-93`；g3:27 |
| `Symbols#10` | 同上 | 10 `ExtProgAddr` = String（sparse 列） | **`0x34`** | `:53,77-80`；g3:32 |
| `Fragment Table0#0` | 0 / `4,4` | 0 `Name` = String | **`0x34`** | `FragmentDBAdapterV0.java:28-33,52-53`；g3:95 |
| `Module Table0#0` | 1 / `4,4,2` | 0 `Name` = String | **`0x34`** | `ModuleDBAdapterV1.java:28-35,54-55`；g3:93 |
| `Trees#0` | 0 / `4,3` | 0 `Name` = String | **`0x34`** | `ProgramTreeDBAdapterV0.java:28-33,49-50`；g3:86 |
| `Bookmarks0#1` | 3 / `3,4,4` | 1 `Category` = String | **`0x34`** | `BookmarkDBAdapterV3.java:31-40,60`；g3:102 |

**与任务提示的键形状不一致，必须点名**：这 6 张表全部是 `0x34`（`IndexField(String,Long)`），
**没有** `0x33` / `0x30` / `0x80`。同一库里的 `0x33` 对照表（`Relocations#0` g3:88、
`Comment History#0` g3:19）都在 26 张 PASS 里；npp 语料没有 `0x30`/`0x80` 表
（设计 §1.3 也记了「两语料无该键型表」）。

### 1.2 Byte 分量 / 负数 / 高位键 / padding

- 6 张表都**没有 Byte 分量**：索引值是 UTF-8 String，主键是 signed long。
- 负数键：两侧都是 8 字节大端二补码（`LongField.getBinaryData` / 节点原字节），编码无差异；
  探针 `DECODE` 行按有符号十进制打印值。
- 高位/非 ASCII：两侧都搬运原始 UTF-8 字节；无界扫描不做键比较，直接走叶链。
- padding：`IndexField.write` 是紧排（`[len][value][pk]`），无对齐填充；`0x33` 恰好 16 B。

### 1.3 两条腿的键基与既定格式变更

- Java 生产侧早已承认这个差异：`NativeIndexFieldIterator.boundBytes`
  （`NativeIndexFieldIterator.java:261-286`）明确为变长值补 4 字节前缀，注释写着
  “`getBinaryData()` omits [the prefix] for `StringField` (DA130): the kernel rows and
  bounds must share the length-prefixed encoding or seeks compare garbage”。
- `DA130`/`DA131`（`decision-log-da120-152-slices.md:421-428,460-464`）在 2026-12-11 把
  `FieldLeaf::key` / `FieldInterior::key` 从「剥前缀」改回「全存储编码」，
  并同步了 `NativeIndexFieldIterator.bounds` 与 Rust 单测期望。
- **Java oracle `TableRawDigest.java` 没有跟着改**：它仍按 `getBinaryData()` 的裸值组键。
  而 LS-4 M1 的 90,007 键 Java oracle PASS（`evidence/ls4-m1/20261210-rawkey-oracle-provenance/`）
  产生于 2026-12-09/10，**早于** DA130/131 —— 当时原生键是剥前缀的，所以能对上。
  这不是内核读坏了，是 oracle 口径落后于既定格式。

### 1.4 三种假设的排除

- **顺序**：两侧都走同一棵二级 B 树的叶链（Java `Table.indexIterator` →
  `IndexTable.keyIterator`；native `rows_raw` → `FieldIter` 叶链），无界扫描不经过比较器。
  若顺序不同，同一批原始键会以不同次序出现——探针的 `multiset_raw=true && seq0=false`
  会给出 `ORDER`。当前静态路径不支持这一假设。
- **比较规则**：`0x30`/`0x80` 的「native 无符号 byte vs Java 有符号 byte」债务
  （`table.rs:113-117,129-133` vs `ByteField.java:132-153`，DA213 §7.1.3）真实存在，
  但本 6 表不触发：npp 无该键型表，且无界扫描不做比较；比较规则只会影响有界 seek。
- **编码**：唯一同时解释「count 同 + keyfnv 异 + 6 表全为 `0x34`」的机制。

一个直观例子（`Name="main"`，pk=1）：

```
oracle key0 : 6d 61 69 6e 00 00 00 00 00 00 00 01
stored key1 : 00 00 00 04 6d 61 69 6e 00 00 00 00 00 00 00 01
              ^^^^^^^^^^^ 4 字节长度前缀
```

第一个分歧下标为 0，`java` 首字节是值首字节，`native` 首字节是 `00`（长度前缀的高位）。

## 2. 探针（test-only）

### 2.1 Java 腿

`Ghidra/Framework/DB/src/test/java/db/Ls8IndexKeyfnvProbeTest.java`

- 仅当环境变量 `LS8_KEYFNV_DB` 指向 `.gbf` 时运行，否则 JUnit `Assume` 跳过（不污染常规测试）。
- 用 `new DBHandle(File)` **只读**打开库（`DBHandle.java:153-169`；
  `LocalBufferFile(file, true)` 以 `"r"` 打开）。生产代码零改动。
- 对每个 `Table#column` 输出：
  - `JAVA` 行：`count`、`keytype`、`root`、索引 `fields`、主表 `primary_fields`、
    `primary_keytype`、`nulls`、`keyfnv0`、`keyfnv1`；
  - `JAVAKEY0` / `JAVAKEY1` 前 16 键 hex（比对用完整序列仍全部落盘）。
- `key0` = 现行 oracle 口径（`getBinaryData(value)+getKeyField()`）；
  `key1` = **直接调用生产编解码器** `IndexField.newIndexField(value, pk).write(...)`
  生成的存储口径，因此前缀与 64 字节截断都与内核写侧一致，不会手写漂移。
- 纯 Java 腿要求**不要**开 `ghidra.db.nativeBufferMgr.enabled` 等开关（默认即关）。

### 2.2 Rust 腿

`native/ghidra-native/tests/ls8_keyfnv_probe.rs`

- 环境变量：`LS8_KEYFNV_DB`、`LS8_KEYFNV_JAVA`（Java dump）、`LS8_KEYFNV_TABLES`、
  `LS8_KEYFNV_REQUIRE=1`（CI 中禁止静默跳过）。
- 用既有 `ghidra_native::db::native_reader::{Database, TableMeta}` 读同一 `.gbf`，
  `rows_raw` 取原始键；解析 Java dump 后逐表输出：
  - `PROBE`：两侧 count / keytype / root / fields / 主表字段 / native keyfnv；
  - `NATIVEKEY`、`JAVAKEY0`、`JAVAKEY1`：前 16 键 hex；
  - `CMP`：`seq0`（key0 逐字节顺序）、`seq1`（key1 逐字节顺序）、
    `seq_strip`（剥掉 native 前缀后与 key0 比）、`multiset_raw`、`sorted_raw`、
    三个 `first_div*`；
  - `DIV0` / `DIV1` / `DIV_STRIP`：第一个分歧下标与两侧键值；
  - `DECODE`：long 键/主键按有符号十进制解码（含负号），String 值按 UTF-8；
  - `VERDICT`：`MATCH` / `ENCODING` / `ORDER` / `KEY_BYTES_DIFFER`。
- 判定顺序：`MATCH` → `ENCODING` → `ORDER` → `KEY_BYTES_DIFFER`。
  `ENCODING` 意味着「顺序一致，且换成存储口径后逐字节一致」——正是本报告 §0 的结论。
- 默认表：6 张失败表 + `Symbols#9`（第七张 `0x34`，规则对照）+ `Relocations#0`、
  `Comment History#0`（`0x33` 对照）。

## 3. CI 跑法（scratch workflow，不改 master）

Workflow：`.github/workflows/ls8-keyfnv-probe-scratch.yml`（`workflow_dispatch`）。

1. **取同一份库**：`gh run download 50480001815`（或指定 artifact）下载 npp v8.9.9.1 的
   baseline，选最大的 `.gbf`，记录 `sha256`。**不重新导入**——重导会得到另一个文件
   （部分表的键含墙钟值），两腿必须读同一文件。
   若 artifact 不可得，按 `docs/programdb/tools/run-l2-baseline-pair.ps1:145-172`
   的 `analyzeHeadless <proj> p -import notepad++.exe -noanalysis` 重建，
   并把 `--identity`（bytes/fnv）与 sha256 一并落盘。
2. **Java 腿**（纯 Java，默认开关）：
   `LS8_KEYFNV_DB=<gbf> LS8_KEYFNV_JAVA_OUT=out/java-keys.txt \
    ./gradlew --no-daemon :DB:test --tests db.Ls8IndexKeyfnvProbeTest`
   （`--no-daemon` 保证环境变量到达测试 JVM；Gradle 不转发 `-D` 到测试进程。）
3. **内核腿**：
   `LS8_KEYFNV_DB=<gbf> LS8_KEYFNV_JAVA=out/java-keys.txt LS8_KEYFNV_REQUIRE=1 \
    cargo test --manifest-path native/ghidra-native/Cargo.toml --test ls8_keyfnv_probe -- --nocapture`
4. workflow 断言仅「没有 ERROR / NO_JAVA_DUMP / JAVA_KEYS_INCOMPLETE」，并打印
   `VERDICT` 与 `SUMMARY`；不按假设强行判绿。

**证据卫生**：探针的内核腿是从当前源码编出的 Rust 测试，Java 腿是当前 `TableRawDigest`
口径。如果 M1 当时的内核腿用的是预编译 release `dbdump`（而不是同一 commit 的源码），
必须同时记录该二进制的 commit / sha256；否则复现的不是同一条腿，结论不可直接对比。

### 预期观测

- 6 张失败表：`VERDICT <table> ENCODING`，`first_div0=0`，
  `DIV0 java=<值首字节>... native=00 00 00 <len> ...`。
- `Symbols#9`：若规则与表无关，也应 `ENCODING`；若它在 M1 的 32 表集合里且已 PASS，
  探针会给出 `MATCH`（规则与表相关，回到 §1.3 重新核对）或 `EMPTY`（该表为空，
  空表不能证明任何事——探针按 `compare_digest` 同一规则把空表单列为 `EMPTY`，不计 MATCH）。
- `Relocations#0`、`Comment History#0`：`MATCH`（`0x33` 对照）。
- `SUMMARY` 预期（含 `Symbols#9`）：`encoding=7 match=2`；
  若 `Symbols#9` 为 MATCH 则 `encoding=6 match=3`，为 EMPTY 则 `encoding=6 match=2 empty=1`。
- 若出现 `ORDER` → 转向 `KeyOrder`/`compare_var_keys`；若 `KEY_BYTES_DIFFER` →
  查截断（≥60 字符值）、陈旧索引项或主表值已被改写。

## 4. 修复方案（只列选项，未动手）

| 选项 | 内容 | 代价 / 风险 |
|---|---|---|
| **A（推荐）** | 修 Java oracle：`TableRawDigest.indexKey` 改为存储编码（复用 `IndexField.write`，或像 `NativeIndexFieldIterator.boundBytes` 一样补前缀并处理截断） | 只改证据工具；与 DA130/131 的既定读格式一致。代价：LS-4 M1 的 90,007 键 PASS 需重生成并重新表述 |
| B | 改内核只读输出：`dbdump`/`native_reader` 的 raw 键剥前缀 | 与 DA130 界格式不一致；null 与空串剥离后不可分（DA130 已因此回退过一次） |
| C | 只改 native `digest` 的 hash 口径，`--raw` 保持存储编码 | digest 与 raw 两套口径，后续容易再踩；证据自相矛盾 |
| D | 两侧都改回裸值 | 等于回退 DA130 的读格式，会影响变长索引点查边界，不推荐 |

## 5. 未验证项（如实标注）

- 本沙箱**无 JDK/Gradle**：Java 探针未编译、未运行，红绿以 CI 为准。
- 本沙箱**无 `cc`/`ld`**：Rust 测试只能 `cargo check --test ls8_keyfnv_probe --offline`
  （已通过），无法链接执行。
- 本沙箱**无 `.gbf`、无 CI artifact**：未实测 6 张表的新旧哈希差；结论来自
  代码路径 + 既有 npp 证据 + DA130/131 记录。
- 未确认 M1 的 32 表清单与 CI oracle 是否就是仓库内 `TableRawDigest`；
  若 CI 用的是另一版 oracle，探针的 `keyfnv0`/`keyfnv1` 两列会直接暴露差异。
- 未确认 M1 内核腿的二进制来源（当前源码 / 预编译 release `dbdump`）；探针只能复现
  当前源码这条腿。若两者不同，需按 §3「证据卫生」记录二进制身份后再下结论。
- 未跑 shell32（无该语料/库），本报告只针对 npp。

## 6. 交付物

| 文件 | 说明 |
|---|---|
| `ls8-keyfnv-probe.patch` | diff-only，基于 `a58a482c`，已在干净导出树上 `git apply --check` 通过 |
| `REPORT.md` | 本文件 |

- patch sha256：`a8e85d67cdf3e97562f46d2110536bad7a7d7f0655bfeaa967db78688bb8db06`
- 报告 sha256：由交付回执给出（自引用会改变哈希）
- 分支 `ls8-keyfnv-diag`，提交 `6931bcc9`、`39e8558e`；未 push、未合并、未改 master。
