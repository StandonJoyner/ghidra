# LS-7 `M1` 工具层（产品零接线）

本目录是 `LS-7`（References 域，`program.database.references`）`M1` 的**只读取证工具**，
按 `LS-6` `M1`（`docs/programdb/tools/ls6-m1/`）已跑通的形态落。**不改产品代码、不改 ABI、
不改 `.gbf` 布局、不改任何开关默认**；本目录只出工具，不出证据、不关账。

依据：片设计 `docs/programdb/design/l2-slice-references-design.md` §3.1–§3.4、§4.1 `M1`、
§4.2 出口判据；契约 `docs/programdb/rust-core-boundary-contract.md` §10.8（2026-12-22 定稿）。

## 文件

| 文件 | 作用 |
|---|---|
| `ReferencesReadTrace.java` | Ghidra headless 只读探针：五个读入口的返回序列 |
| `ReferencesInvariantProbe.java` | 附加不变量：哨兵形态计数（判据 4）、K1/K2、`fallbackWarnings` |
| `run-ls7-references-pair.sh` | 两腿（Java / native）编排：trace → 形态计数 → 主表 digest → 索引 `#0` digest → `dbdump --verify` → 三路比对 |
| `README.md` | 本文件 |

## 用法

```bash
TAG=npp SOURCE_PROJECT=/path/to/proj PROGRAM=notepad++.exe EVIDENCE=/path/to/evidence \
HEADLESS=/path/to/ghidra/support/analyzeHeadless DBDUMP=/path/to/dbdump \
DLL=/path/to/libghidra_native_db.so SCRIPTS=$PWD \
./run-ls7-references-pair.sh
```

`SOURCE_PROJECT` 下需已有 `ls7-m1.rep`（`PROJECT_NAME` 可覆盖）与一次 `-noanalysis` 导入；
脚本以 `-process -readOnly` 复开同一库跑两腿，不重新导入、不改库。

退出码：`0`=PASS；`1`=FAIL（trace/形态计数/oracle 不等价、行数或计数漂移、`dbdump --verify` 非 0、
`dbdump --list` 登记的表 Java 侧打不开）；`3`=ENV-GAP（缺 JDK/Ghidra/`dbdump`/DLL/脚本，未跑）。

产物（`$EVIDENCE/$TAG/`，每腿一份）：

| 文件 | 内容 |
|---|---|
| `java/read-trace.txt`、`native/read-trace.txt` | 五入口返回序列（首行 `LEG`、末段 `TRACE-FNV`） |
| `java/rawkey-oracle.txt`、`native/rawkey-oracle.txt` | `<dynamic>#0` 的 `storedkeys` digest（`TableRawDigest`） |
| `java/main-oracle.txt`、`native/main-oracle.txt` | 主表 digest（`TableDigest`） |
| `java/verify.txt`、`native/verify.txt` | provenance 头 + `dbdump --verify` 全文与退出码 |
| `java/invariants.txt`、`native/invariants.txt` | 形态计数 / K1 / K2 / 计数采样 |
| `java/store-manifest.json`、`native/store-manifest.json` | 库指纹、DLL、开关集、`dbdump --list` 表清单 |
| `java/source-hashes.json`、`native/source-hashes.json` | 四件工具与 `headless`/`dbdump`/DLL/库的 sha256 |
| `java/headless-java.log.cmd`、`native/headless-native.log.cmd` | 实际执行的命令行（逐条） |
| `read-trace-diff.txt` / `invariants-diff.txt` / `oracle-diff.txt` / `trace-fnv.txt` / `report.md` | 比对结果与判定 |
| `table-list.txt` | `dbdump --list` 原文（动态表名的唯一来源） |

## 五个读入口（`M1` 交付物定义，2026-12-22 owner 裁定）

| 入口 | 本探针输出 |
|---|---|
| R2 `Table.getRecord(long)` | `R2 <表> i=.. k=.. b=.. c=.. rd=.. nr=..`／`a=..`（逐行一条） |
| R3 `AddressKeyIterator` | `R3 <表> mode=all\|range-min-max\|start-min-after\|start-max-before n=.. first=.. last=.. fnv=..` |
| R4 `Table.findRecords(Field,int)`（→ `NativeIndexFieldIterator` → `<dynamic>#0`） | `R4 <表> a=.. n=.. ids=..`（每个不同 `Address` 值一条）+ `R4-NEG` + `R4-END` |
| R5 `Table.iterator()` | `R5 <表> count=.. first=.. last=.. fnv=..`（顺序敏感，逐行参与 FNV） |
| R6 `DBHandle.getTable(name)` | `R6 <表> name=.. present=1 cols=.. colnames=.. rows=.. maxkey=..` |

- R1（`DbCache`，容量 100）是实现细节、R7（`dbdump`）是 oracle 工具，都**不算**读入口（owner 裁定）。
- 入口对某表族不可达时记 `ABSENT reason=...`：`BigRefList_*` 的行键是 `RefID`（`maxKey+1`），
  不是地址键，故 `R3` 对动态表记 `keys-not-address-encoded`，不用别的入口顶、不硬凑五项。

## trace 形态（沿用 `LS-6`/`LS-8`）

- 首行 `LEG requested ...` 是唯一允许两腿不同的数据行，**不参与** body FNV。
- `TRACE-FNV` 是派生自检行：比较时**排除**，由 `trace-fnv.txt` 的 Python 逐行重算覆盖
  （`no_derived` / `data_only` 两值，`data_only` 必须两腿相同）。
- 其余数据行逐字节比较（顺序敏感）。
- `null` 与空值三态分明：`Ref Data` 为 NULL 记 `rd=null`、零长 blob 记 `rd=0`、NULL 列在 `c=` 里记 `n`。
  **`rd=null` 是大列表哨兵，不是空列表**（片设计 §0 事实 2、§5.2 风险 1）。
- 表名派生：`dbdump --list` 的 `BigRefList_<hex>` / `FromBigRefList_<hex>` 实枚举（`LC_ALL=C sort`），
  不写死 npp 1 张、node 7 张、shell32 5 张；两前缀各写一张常量，不用 `contains("BigRefList")`。
- 缺表/空表：`dbdump --list` 未登记的表**不进** oracle（`dbdump --verify` 会拒），
  在 `verify.txt` 记 `ABSENT`/`EMPTY`，**不折算成 0 行**。

## 判据对应（片设计 §4.2）

| 判据 | 本工具的落点 |
|---|---|
| 1/2 主表与大列表行等价 | 每腿 `TableDigest.java` 出 `count`/`keyfnv`/`bodyfnv`，同一 `.gbf` 上 `dbdump --verify` 判定；两腿 oracle digest 逐字节比对 |
| 3 索引兄弟 | 每张 `BigRefList_*` 用 `TableRawDigest.java storedkeys` 出 `<表>#0` 键摘要；`dbdump --verify` 判定；脚本断言 `<表>#0` 行数 == `<表>` 行数；探针另出 `IDXSET`（索引键多重集 vs 主表 `Address` 列多重集） |
| 4 哨兵形态 | `ReferencesInvariantProbe`：`FORM ... null=.. zero=.. nonnull=.. paired=.. orphanNull=.. leaked=..`，两腿计数逐字节比对 |
| 5 无 JVM 读 | 每腿 2 份 oracle 各跑一次 `dbdump --verify`，退出码全 0；四层 digest 由 oracle 逐表承载，不用整文件 sha |
| 6 非退化基线 | **不在本脚本**：按片设计 §7.2 在 CI 跑 `:DB:test` / `:SoftwareModeling:test`，`report.md` 明确写 `not-run-by-this-script` |

## 负键守卫（片设计 §4.4.8；`M1.1` 修）

`DYN` / `K2` 段是工具里唯一回查主行的地方，键一律按**位模式**处理，不按有符号数处理：

- 动态表名 = `BigRefList_` / `FromBigRefList_` + `Long.toHexString(主行键)`
  （`BigRefListV0.java:122-124`）。`Address.EXT_FROM_ADDRESS` 的键是 `-2`
  （`AddressMapDB.java:119,735-736`），所以表名是 `FromBigRefList_fffffffffffffffe`，
  它不是"非法键"，只是负的地址键。
- 配对判据是**存在性 + 相等性**：后缀能解析成键、`Long.toHexString(key)` 与后缀逐字符相等、
  主表在该键上确有行、且该行 `Ref Data` 为 NULL。没有任何 `key >= 0` 分支（§4.4.8 禁止写法），
  也不把 `Long.parseUnsignedLong` 的返回值当非负数用。
- "无值"用 `null` 表达：`partnerKey` 与 `first`/`last`/`previous` 都是 `Long`，缺失即 `null`，
  不再由 `-1` 兼任。打印时缺失记 `-`，真键永远打印 16 位十六进制
  （`ffffffffffffffff` 是合法键，不会被渲染成 `-`）。`indexOf` 的 `-1` 是列序号哨兵，
  列号不可能为负，与键域无关。
- `M1` 首轮该表 `orphan=1` 就是本缺陷（DA231 §五第三处偏差）：旧守卫 `partnerKey >= 0`
  把 `-2` 当"无效"直接跳过。`M1.1` 修后该行 `pairedNullRows=1 orphan=0`，`FORM` 计数
  （`paired=1 orphanNull=0`）不变；npp（无负键表）输出逐字节不变。
- 在 `M1.1` 复跑读数落盘前，负键表形态计数仍按 §4.4.8 记 `BLOCKED:probe-guard`，不计入 `M2` 判据。

## 如实登记的三处口径

1. **行级 codec 开关尚未落地**。片设计 §6 的 `ghidra.db.nativeReferenceRowCodec.enabled` 目前
   只有建议、无产品代码，两腿都传该 `-D` 属性但**不起作用**（`LEG` 行记的是 `requested`）。
   因此两腿在「主表行读」上不是两套实现，行等价由 `TableDigest`（Java `Table` API）对
   `dbdump`（Rust 原生读）的 `--verify` 承担，两腿差异面是索引读路径与读入口序列。
   开关落地后改 `M2` 单另跑，不改本工具。
2. **`COUNTERS`/`RESULT` 不参与两腿比对**（DA230 裁定同口径）：`NativeIndexFieldIterator`
   只在 `nativeL2IndexRow` 打开时构造，Java 腿的 `servedRows`/`pointQueries` 结构性为 0，
   其 `fallbackWarnings=0` 是空真值、不作证据不算失败；判据由 native 腿承担，两值都逐腿记进
   `verify.txt`。
3. **`R2-END delta`**：`FROM REFS` 的 `Address.EXT_FROM_ADDRESS` 行不在任何内存块里，
   地址扫掠（`AddressKeyIterator`）够不到，故 `delta = rows - count` 可能为 1。该行由
   `R2-EXT` 单点覆盖，行体照常读、不做特殊处理（片设计 §4.2 附加不变量）。

## 工具契约坑（`LS-6` 期间撞过，本工具按此写）

1. headless 日志每行带 `INFO  <Script>.java> ` 前缀与尾部 ` (GhidraScript)`：任何 grep 都不锚行首，
   先剥前后缀（`script_lines()`）。
2. 契约允许返回 `null` 的接口显式接（本片 `DBHandle.getTable` 的 `null` 走 `present=0`，
   不并进 `count=0`；`getMaxKey` 等按返回值原样记，不猜）。
3. 脚本内不调 `save`：headless 在脚本期间持事务锁。
4. oracle 头字段不带空格：`# db basename=.. bytes=.. fnv=.. sha256=.. produced=.. by=.. tag=.. leg=..`，
   `parse_oracle_provenance` 按空白切分 `key=value`，出现无 `=` 的字段即报错。
5. 两腿比较排除 `LEG` 与派生 `TRACE-FNV`，FNV 另行逐行重算。
6. 缺失的表记 `ABSENT`，不折算成 0 行。
