# `LS-5d` `M2` 写/删入口 trace（node，开关关态）

- 日期：2026-12-24（UTC `2026-12-23T22:39:30Z`）
- 分支 / 提交：`feat/ls5d-m2-write-trace`，代码提交 `296c8b3c31e231b1226e424c04e3d6c7dca81f22`
  （分支起点 `32488bd85a07c60d5942537c95e55600bfc5a46f` = `master`）
- 语料 / 库：`/home/trae/ls5d-m0-evidence/20261224-node/node/store/db.1.gbf`
  （`687,702,016` B / sha256 `12f1b82ac61f9494ef7d96f7258131752afd618def27790e3dd4037e650599ce`）
- 腿：`switchoff`（五开关全 `false`，`M2` 基线腿）
- JDK：`openjdk 25.0.5.1 2026-11-17 LTS`（`/home/trae/toolchain/jdk-25.0.5.1+2`）
- 开关集（全部显式 `false`）：`ghidra.db.nativeBufferMgr.enabled` / `nativeManaged.enabled` /
  `nativeTable.enabled` / `nativeL2IndexRow.enabled` / `ghidra.db.nativeSettingsRowCodec.enabled`
- 工具：`docs/programdb/tools/ls5d-m2/SettingsWriteTrace.java`
  （sha256 `cf6a4565a22921e0ae46130bf8e5c6ac1e3849f9695b481866b34b9392438a6f`）+
  `run-ls5d-write-trace.sh`（sha256 `b56241a10625523ccdf4394915fba3890c01f1d6d7fcb9cc76c745567dce310f`）
- 运行命令：
  `DB_FILE=<db.1.gbf> OUT_DIR=<本目录> CODEC_SWITCH=false ./run-ls5d-write-trace.sh`
  （完整命令行与类路径见同源产物 `run.cmd.txt`）
- 产物：`write-trace.txt`（`59` 行 / `6,954` B /
  sha256 `7c0a10286efcf4972515fd36108434258287a478cf06b6803bbdd086eaad6638`）、
  `run.cmd.txt`、`runner.log`。原始 trace / 被改写副本落盘在
  `/home/trae/ls5d-m2-evidence/20261224-node/`，**不入仓**（照 `DA230` 残余口径）。

## 逐表逐入口行数

行数与 npp 腿**逐条相同**（固定负载与四表结构相同，只有语料行数不同）：

| `table` | `entry` | `caller` | 行数 |
|---|---|---|---:|
| `Default_Settings` | `W1` | `nonMigrated.createSettingsRecord` | 3 |
| `Default_Settings` | `W2` | `nonMigrated.updateSettingsRecord(DBRecord)` | 1 |
| `Default_Settings` | `W3` | `nonMigrated.updateSettingsRecord(4)` | 2 |
| `Default_Settings` | `W4` | `nonMigrated.removeSettingsRecord(1)` | 1 |
| `Default_Settings` | `W5` | `nonMigrated.removeSettingsRecord(2)` | 1 |
| `Default_Settings` | `W6` | `nonMigrated.removeAllSettingsRecords` | 1 |
| `Default_Settings` | `W7` | `nonMigrated.delete(range)` | 1 |
| `Default_Settings` | `WS` | `migrated`（主表末态） | 1 |
| `Default_Settings#0` | `WI` | `migrated`（索引兄弟，2 相位 × 4 关联） | 8 |
| `Default_Settings#0` | `WI-END` | `migrated` | 1 |
| `Default_Settings_Names` | `W8` | `nonMigrated.assignNameIndexValue`（intern） | 7 |
| `Default_Settings_Names` | `WN` | `migrated`（名表末态） | 1 |
| `Instance_Settings` | `W1` | `nonMigrated.createSettingsRecord` | 3 |
| `Instance_Settings` | `W2` | `nonMigrated.updateSettingsRecord(DBRecord)` | 1 |
| `Instance_Settings` | `W3` | `nonMigrated.updateSettingsRecord(4)` | 2 |
| `Instance_Settings` | `W4` | `nonMigrated.removeSettingsRecord(1)` | 1 |
| `Instance_Settings` | `W5` | `nonMigrated.removeSettingsRecord(2)` | 1 |
| `Instance_Settings` | `W6` | `nonMigrated.removeAllSettingsRecords` | 1 |
| `Instance_Settings` | `W7` | `nonMigrated.delete(range)` | 1 |
| `Instance_Settings` | `WS` | `migrated`（主表末态） | 1 |
| `Instance_Settings#0` | `WI` | `migrated`（索引兄弟，2 相位 × 4 关联） | 8 |
| `Instance_Settings#0` | `WI-END` | `migrated` | 1 |
| `Instance_Settings_Names` | `W8` | `nonMigrated.assignNameIndexValue`（intern） | 7 |
| `Instance_Settings_Names` | `WN` | `migrated`（名表末态） | 1 |

按行首 token 合计：`LEG` 1、`W1` 6、`W2` 2、`W3` 4、`W4` 2、`W5` 2、`W6` 2、`W7` 2、`W8` 14、
`WS` 2、`WN` 2、`WI` 16、`WI-END` 2、`TRACE-FNV` 1、`RESULT` 1（总 59；数据行 56）。

## 关键行原文

```
LEG requested nativeBufferMgr=false nativeManaged=false nativeTable=false nativeL2IndexRow=false nativeSettingsRowCodec=false
W6 Default_Settings caller=nonMigrated.removeAllSettingsRecords a=4c5335444d320001 keys=2 remaining=0
W7 Default_Settings caller=nonMigrated.delete(range) lo=4c5335444d320003 hi=4c5335444d320004 rows=4 remaining=2
WS Default_Settings caller=migrated count=2 first=0000000000000000 last=0000000000000001 fnv=4c9e07d2529fc534
WN Default_Settings_Names caller=migrated count=4 first=0000000000000001 last=0000000000000004 fnv=46596920a542859f
WI-END Default_Settings#0 caller=migrated rows=2 entries=2 delta=0 fnv=4c9e07d2529fc534
W6 Instance_Settings caller=nonMigrated.removeAllSettingsRecords a=4c5335444d320001 keys=2 remaining=0
W7 Instance_Settings caller=nonMigrated.delete(range) lo=4c5335444d320003 hi=4c5335444d320004 rows=122628 remaining=122626
WS Instance_Settings caller=migrated count=122626 first=0000000000000000 last=000000000001df01 fnv=20561a1a387adb86
WN Instance_Settings_Names caller=migrated count=4 first=0000000000000001 last=0000000000000004 fnv=dc5030cc0b39ec71
WI-END Instance_Settings#0 caller=migrated rows=122626 entries=122626 delta=0 fnv=fcabd9662bbdc2c6
TRACE-FNV 5b57335663ad693f
RESULT: PASS tables=4 present=4 absent=0 entries=56 errors=0
```

- 名索引：`Default Settings Names` 既有 `1`（`ptr_type`）、`Instance Settings Names` 既有 `1`
  （`mutability`）；负载新增 `LS5D-M2-ALPHA`/`BETA`/`GAMMA` 依次拿到 `2`/`3`/`4`，
  跨 association 复用同名不再新增。
- 主表末态与 `M1` 读 trace 对齐：`WS Instance_Settings` 的 `fnv=20561a1a387adb86`（122,626 行）
  等于 `20261224-node/switchoff/read-trace.txt` 的 `R3` 值；`WI-END` 的
  `fnv=fcabd9662bbdc2c6` 等于同文件的 `R4` 值 ⇒ 构造负载写完再删净后，四表回到语料原态。

## 确定性与关态等价

- 同一库同一档位独立重跑两次，`write-trace.txt` sha256 相同（`7c0a1028…6638`）。
- 本腿与本单改动**前**（`master` `32488bd8` 编译产物）的同参数 trace 逐字节相同
  （pre 腿 sha256 同为 `7c0a1028…6638`）⇒ 计数钩子在关态零影响。
- 与同库 `switchon` 腿相比：除首行 `LEG` 外**逐字节相同**
  （`switchon` sha256 `2e524c33733eecb27d783e1ca681c053ed9bb9b561d3b3486e81d33a65b99f8e`）。
