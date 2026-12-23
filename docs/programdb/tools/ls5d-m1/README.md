# LS-5d `M1` 读入口 trace 工具（产品零改动）

本目录是 `LS-5d`（Settings 四表，`program.database.data`）`M1` 只读取证面的**基线 trace 工具**，
只产出开关关态的 `read-trace.txt`。**不改产品代码、不改 M0 开关类、不改 ABI / `.gbf` / schema、
不碰 `reloc/**`**。

依据：片设计 `docs/programdb/design/l2-slice-datatype-settings-design.md` §3.6（四个读入口）、
§4.1 `M1` 行（交付物含 `read-trace.txt`）、§4.2 `C2(b)`；行语法沿用 `DA230` §七 / `DA231` §六
（`docs/programdb/tools/ls6-m1/`、`docs/programdb/tools/ls7-m1/`）。

## 文件

| 文件 | 作用 |
|---|---|
| `SettingsReadTrace.java` | 只读探针：四个入口（R1–R4）的返回序列，写 `read-trace.txt` |
| `run-ls5d-settings-trace.sh` | 单腿编排：编译探针 → 固定五个开关为 `false` → 跑 trace → 落 `run.cmd.txt` / `runner.log` |
| `README.md` | 本文件 |

## 用法

```bash
DB_FILE=/home/trae/ls5d-m0-evidence/20261224-npp/npp/store/db.1.gbf \
OUT_DIR=/home/trae/ls5d-m1-evidence/20261224-npp \
MODULE_CLASSES=/home/trae/ls5d-m1-evidence/classes-modules \
./run-ls5d-settings-trace.sh
```

产物（`$OUT_DIR/`）：`read-trace.txt`、`run.cmd.txt`（provenance 头：HEAD / JDK / 库
`bytes`+`sha256` / 脚本 `sha256` / 开关集 / 完整命令行）、`runner.log`（工具 stdout，含
`SUMMARY entry=.. lines=..`，只进日志不进 trace）。

退出码：`0`=trace 已落盘；`2`=ENV-GAP（缺 JDK / 缺库 / 缺源码）；`1`=探针失败。

## 四个入口（片设计 §3.6，语义入口固定；编号即 design 的 `R1`–`R4`）

| 入口 | 语义 | 本探针输出 | `table` 列取值 |
|---|---|---|---|
| `R1` | `Table.findRecords(Field,int)`，主表列 0（索引点查） | 每个不同 `AssociationID` 一条 `R1 <table> caller=.. a=<hex16> n=<命中数> ids=<fnv16>`，收尾 `R1-END` | `<主表>#0` |
| `R2` | `Table.getRecord(long)`（主键点读） | 每行一条 `R2 <table> caller=.. i=<序号> k=<hex16> b=<fnv16> c=<列长签名>`，收尾 `R2-END` | 表名 |
| `R3` | `Table.iterator()`（主键升序全表） | 每表一条 `R3 <table> caller=.. count=.. first=.. last=.. fnv=..`（顺序敏感） | 表名 |
| `R4` | `Table.indexIterator(int,Field,Field,boolean)`，列 0、`[Long.MIN,Long.MAX]`、`atStart=true` | 每表一条 `R4 <table> caller=.. count=.. first=.. last=.. fnv=..`（顺序敏感） | `<主表>#0` |

- `Table.indexKeyIterator` 只服务区间删（写删路径，`M2`），不是入口；`dbdump` 是 oracle 工具
  （片设计 §3.6「不计入口」）。
- 两张名表只有 1 列 `Settings Name` 且**无索引**，故 `R1`/`R4` 记
  `ABSENT reason=no-indexed-column`（不折 0）；`R2` 在名表**无生产调用点**
  （`initNameMaps` 用迭代建内存 map，之后全走内存），故记 `ABSENT reason=no-production-caller`。

## 三个新增列（2026-12-24 owner 裁定）

- `table`：四表名（`Default Settings` / `Default Settings Names` / `Instance Settings` /
  `Instance Settings Names`，行内空格换 `_`）或两张索引兄弟 `<主表>#0`。索引承载的 `R1`/`R4`
  记 `#0`；行读的 `R2`/`R3` 记表名。
- `entry`：`R1`–`R4`（design §3.6 编号，不是 LS-6/LS-7 的编号）。
- `caller`：`migrated`（`M2` 会改道的读路径）或 `nonMigrated.<名字>`（裁定里不进 `rowReads` 的面）。

`caller` 取值面（裁定 2 的落点，`M1` 不改 M0 类，只在此登记）：

| `caller` | 面 | trace 行为 |
|---|---|---|
| `migrated` | `getSettingsKeys`（读侧）、`getSettingsRecord(long)`、`getRecords()`、`getRecords(min,max)` | 逐表逐入口出数据行 |
| `nonMigrated.addAllValues` | 主表 `settingsTable.iterator()`（建议值收集，非索引路径） | 主表各一条 `R3` 行（与 `migrated` 同数据、不同面） |
| `nonMigrated.initNameMaps` | 名表 `settingsNameTable.iterator()`（首次建内存 map） | 名表各一条 `R3` 行 |
| `nonMigrated.removeAllSettingsRecords` / `nonMigrated.removeSettingsRecord` | 删路径复用同一 `findRecords` / `getRecord` 入口（同参数） | 序列与 `migrated` 逐字节相同，**不重复出数据行**，只在本表登记 |

## trace 形态（沿用 LS-6/LS-7）

- 首行 `LEG requested ...` 记录五个开关的**请求值**（本工具固定为 `false`：`nativeBufferMgr` /
  `nativeManaged` / `nativeTable` / `nativeL2IndexRow` / `nativeSettingsRowCodec`）。`nativeL2IndexRow`
  产品默认是 `true`，必须显式钉住，否则索引路径会走 native 失败回退。
- `TRACE-FNV` 是派生自检行，比较时排除，由脚本逐行重算（`no_derived` / `data_only`）。
- 其余数据行逐字节比较（顺序敏感）；`null` 与空值由 `c=` 的 `n` / `0` 区分，`b=` 是逐列
  二进制体的 FNV（与 `TableDigest.java` 同法）。
- 本工具**不含** digest/oracle、不做行等价断言、不采样 `NativeIndexFieldIterator` 计数
  （附加不变量归后续脚本；M0 开关类不动）。

## 执行形态的一处如实偏差

`M1` 在本环境没有可用 headless 发行包（仓库未构建），而四个入口都是 `db.Table` 级方法，
故探针**不走 GhidraScript**，改用 `db.DBHandle(File)` 只读直开已落盘的 `db.1.gbf`
（`LocalBufferFile(file, readOnly=true)`，库文件只读、不写）。读的是同一批 `db.Table` 入口方法，
机器码路径与产品 Java 腿一致；代价是 `db` 模块需先用 `javac` 编出（`Utility`+`Generic`+`DB`，
第三方 jar 取 Gradle 模块缓存），编译产物不进产品树、不进仓库。

## 可复现性

同一库两次独立运行 `read-trace.txt` 的 sha256 相同（npp `a160f07f…b844`、node `dc0028c3…6527`），
确定性来自：表序固定（design §1.1 顺序）、`R2` 按主键升序、`R1` 按 `AssociationID` 自然序、
`ids` 摘要前排序、无时间戳/无路径进 trace。
