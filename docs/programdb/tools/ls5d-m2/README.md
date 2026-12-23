# LS-5d `M2` 写入口 trace 工具（只加计数与取证）

本目录是 `LS-5d`（Settings 四表，`program.database.data`）`M2` **写/删路径**取证面的
基线 trace 工具，只产出开关关态的 `write-trace.txt`，并同时把计数器读数打到
`runner.log`（`COUNTERS ...` 行）。**不改任何写语义、不改 ABI / `.gbf` / schema、
不碰 `reloc/**`、不改判据脚本、不新增 downcall**。

依据：片设计 `docs/programdb/design/l2-slice-datatype-settings-design.md` §4.1 `M2` 行、
§4.2、§4.3；行语法沿用 `docs/programdb/tools/ls5d-m1/`（`LEG` / `RESULT` / `TRACE-FNV`、
`table` / `entry` / `caller` 三列、`DA230` §七、`DA231` §六）。

## 文件

| 文件 | 作用 |
|---|---|
| `SettingsWriteTrace.java` | 写/删探针：在语料库**副本**上按固定序列驱动写入口，写 `write-trace.txt` |
| `run-ls5d-write-trace.sh` | 单腿编排：编译探针 → 固定五个开关 → 逐表跑 trace → 落 `run.cmd.txt` / `runner.log` |
| `README.md` | 本文件 |

## 用法

```bash
DB_FILE=/home/trae/ls5d-m0-evidence/20261224-npp/npp/store/db.1.gbf \
OUT_DIR=/home/trae/ls5d-m2-evidence/20261224-npp/switchoff \
./run-ls5d-write-trace.sh
```

- `CODEC_SWITCH=true` 时同一探针以 `ghidra.db.nativeSettingsRowCodec.enabled=true` 再跑一腿，
  只用于读 `COUNTERS` 增量；`write-trace.txt` 的**数据行两者逐字节相同**（只有 `LEG` 行不同）。
- 产物（`$OUT_DIR/`）：`write-trace.txt`、`run.cmd.txt`（provenance 头：HEAD / JDK / 库
  `bytes`+`sha256` / 探针 `sha256` / 开关集 / 完整命令行）、`runner.log`（探针 stdout：
  `COUNTERS`、`SUMMARY`）、`work/db.1.gbf`（被改写的副本，可再生、不入库）。
- 退出码：`0`=trace 已落盘；`2`=ENV-GAP（缺 JDK / 缺库 / 缺产品类）；`1`=探针失败。

## 写入口编号（**本工具自定，不是 design 编号**）

片设计 §3.6 只给读入口 `R1`–`R4` 编号；`M2` 行与 §4.2 都未定义写入口的名字与编号。
本工具因此自定 `W1`–`W7`（对应 adapter 的七个写/删方法）+ `W8`（名表 intern 行），并在
证据报告里如实登记这条缺口；**不新增判据、不改 §4.2 六条**。

| 入口 | 语义 | 落点 | 计数面 |
|---|---|---|---|
| `W1` | `createSettingsRecord` | `SettingsDBAdapterV1.java` `createSettingsRecord` | `rowWrites` |
| `W2` | `updateSettingsRecord(DBRecord)`（整记录重写） | 同上 `updateSettingsRecord(DBRecord)` | `rowWrites` |
| `W3` | `updateSettingsRecord(long,String,String,long)`（值更新；miss 走新建） | 同上同名方法 | `rowWrites`（新建分支计在 `W1` 的同一处） |
| `W4` | `removeSettingsRecord(long)` | 同上 | `rowDeletes` |
| `W5` | `removeSettingsRecord(long,String)` | 同上 | `rowDeletes` |
| `W6` | `removeAllSettingsRecords(long)` | 同上 | `bulkClears`（每行另计 `rowDeletes`） |
| `W7` | `delete(long,long,TaskMonitor)`（区间删） | 同上，经 `#0` 的 `indexKeyIterator` | `rangeDeletes`（每行另计 `rowDeletes`） |
| `W8` | 名表 intern 行（`assignNameIndexValue` 内的 `putRecord`，**观测**不是调用） | 同上 `assignNameIndexValue` | `nameWrites` |

状态探针（不是入口，也不计数）：`WS`（主表末态）、`WN`（名表末态）、`WI` / `WI-END`
（`#0` 索引兄弟：逐 association 的 `findRecords` 命中数与全区间 `indexIterator` 计数）。

## 三列口径

- `table`：四表名（行内空格换 `_`）或 `<主表>#0`。`W1`–`W7` 记主表名，`W8`/`WN` 记名表名，
  `WI` 记 `<主表>#0`。
- `entry`：`W1`–`W8` 与状态探针 `WS`/`WN`/`WI`/`WI-END`（本工具编号，见上表）。
- `caller`：`migrated`＝`M2` 计数面（`rowWrites`/`rowDeletes`/`nameWrites`/`bulkClears`/
  `rangeDeletes` 覆盖的 adapter 写入口）；`nonMigrated.<名字>`＝不被计数的面
  （`V0` 升级重写、建表、`RecordIterator.delete()` 直删等，见证据报告的写面清单）。
  这条与 `M1` 的 `migrated`/`nonMigrated.*` 同形，含义按里程碑落位（`M1` 是读路径、
  `M2` 是写/删路径）。

## 固定负载（每张主表一遍，语料无关）

| 步 | 调用 | 覆盖点 |
|---|---|---|
| 1 | `W1(A1, ALPHA, "  padded value  ", 0)` | 新 name ⇒ 名索引 1；字符串含前后空白 |
| 2 | `W1(A1, BETA, null, -1)` | `String Value` 为 `null`；新 name ⇒ 名索引 2 |
| 3 | `W1(A2, ALPHA, "", Long.MIN_VALUE)` | 跨 association 同名 ⇒ 复用同一名索引；空串 vs `null`；`Long.MIN_VALUE` |
| 4 | `W2(记录)` 改 `Long Value` | 整记录重写 |
| 5 | `W3(A1, ALPHA, "  trimmed  ", 7)` | 壳侧 `trim` 生效（长度从 14 变 7） |
| 6 | `W3(A1, GAMMA, "", -1)` | 空串规范化为 `null` + 新建行；第三个 name ⇒ 名索引 3 |
| 7 | `W5(A2, ALPHA)` | 按 association+name 删 |
| 8 | `W4(第 2 步行键)` | 按行键删 |
| 9 | `W6(A1)` | 批量清空该 association |
| 10 | `W1(A3)`/`W1(A4)` 后 `W7(A3,A4)` | 区间删两行 |
| 11 | `WS`/`WN`/`WI` | 主表回到语料行数；名表只增不删（1+3 行）；`#0` 与主表行数一致 |

`A1`–`A4` 是固定常量 `0x4c5335444d320001`–`…04`（ASCII `LS5DM2` + 序号），
不会与 `datatype_id` 或两个语料的地址键相撞；name 为 `LS5D-M2-ALPHA/BETA/GAMMA`。

## trace 形态与边界

- 首行 `LEG requested ...` 记五个开关**请求值**（基线腿全 `false`；`nativeL2IndexRow`
  产品默认 `true`，必须显式钉 `false`）。
- `TRACE-FNV` 是派生自检行、`RESULT` 是末行，两者与 `LEG` 一起**排除**在 FNV 之外。
- **不含** digest/oracle、不做行等价断言、不落盘、不重开库：`LocalBufferFile` 是
  `BufferFile` 而非 `ManagedBufferFile`，`DBHandle.save` 会 `Save not allowed`
  （这也是片设计 §4.3「不用 `DBHandle.saveAs`、脚本内不 `save()`」的同一个原因）；
  落盘/重开/无 JVM 读回归 `C3`/`C5`，不在本 trace。
- 计数器读数只进 `runner.log`（`COUNTERS <op> ...`），**不进 trace**：同一探针源码要能在
  `M2` 前后的开关类上跑，且 trace 数据行必须与开关档位无关（只有 `LEG` 不同）。

## 执行形态的一处如实偏差

与 `M1` 相同：本环境没有仓库自建的 headless 发行包，而写入口都在 `db.Table` / adapter 层，
故探针**不走 GhidraScript**，而是 `LocalBufferFile(copy, readOnly=false)` + `DBHandle`
直接开语料库**副本**，再以同包（`ghidra.program.database.data`）身份驱动
`SettingsDBAdapterV1`。语料库本身由 `cp` 复制后才被打开，源库零写入；副本落
`$OUT_DIR/work/`，可再生、不入库。

## 可复现性

同一库、同一开关档位两次独立运行 `write-trace.txt` 的 sha256 相同；确定性来自：表序固定
（`Default Settings` → 名表 → `Instance Settings` → 名表）、固定 association 与 name、
主键由 `Table.getKey()`（K1）确定分配、无时间戳/无路径进 trace。
