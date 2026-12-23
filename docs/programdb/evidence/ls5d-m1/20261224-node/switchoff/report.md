# `LS-5d` `M1` 基线读入口 trace（node，开关关态）

- 日期：2026-12-24（UTC `2026-12-23T19:24:52Z`）
- 仓库 HEAD：`0aa9fec0a102158518de90e15989f91054417e5d`（master，本单基线）
- 语料 / 库：`/home/trae/ls5d-m0-evidence/20261224-node/node/store/db.1.gbf`
  （`687,702,016` B / sha256 `12f1b82ac61f9494ef7d96f7258131752afd618def27790e3dd4037e650599ce`）
- 腿：单腿 `switchoff`（`M1` 只读取证；`java`/`native` 双肤口径不适用，见 §4.3 缺口第 2 条）
- JDK：`openjdk 25.0.5.1 2026-11-17 LTS`（`/home/trae/toolchain/jdk-25.0.5.1+2`）
- 开关集（全部显式 `false`）：`ghidra.db.nativeBufferMgr.enabled` / `nativeManaged.enabled` /
  `nativeTable.enabled` / `nativeL2IndexRow.enabled` / `ghidra.db.nativeSettingsRowCodec.enabled`
- 工具：`docs/programdb/tools/ls5d-m1/SettingsReadTrace.java`
  （sha256 `0853b48faf4c3de07d782ecc1cf8dda1d56c30651a3d634644f3e7137fe3de28`）+
  `run-ls5d-settings-trace.sh`（sha256 `f4cf66c904b17fe6c7f857e76b05419b19acd33b4fdd9ffd54fef0f1bd860bda`）
- 运行命令：
  `DB_FILE=<db.1.gbf> OUT_DIR=<本目录> MODULE_CLASSES=/home/trae/ls5d-m1-evidence/classes-modules ./run-ls5d-settings-trace.sh`
  （完整命令行与类路径见同源产物 `run.cmd.txt`）
- 产物：`read-trace.txt`（`245,277` 行 / `21,596,046` B /
  sha256 `dc0028c3f595c64796e29e963d93afbbeec9b4254c916523acd1a945cd8e6527`）、
  `run.cmd.txt`、`runner.log`。原始 trace 落盘在 `/home/trae/ls5d-m1-evidence/20261224-node/`，
  **不入仓**（照 `DA230` 残余口径）。

## 逐表逐入口行数

| `table` | `entry` | `caller` | 行数 |
|---|---|---|---:|
| `Default_Settings` | `R2` | `migrated` | 2 |
| `Default_Settings#0` | `R1` | `migrated` | 2 |
| `Default_Settings` | `R3` | `migrated` | 1 |
| `Default_Settings` | `R3` | `nonMigrated.addAllValues` | 1 |
| `Default_Settings#0` | `R4` | `migrated` | 1 |
| `Default_Settings_Names` | `R2` | `migrated`（`ABSENT reason=no-production-caller`） | 1 |
| `Default_Settings_Names` | `R3` | `nonMigrated.initNameMaps` | 1 |
| `Default_Settings_Names` | `R1` / `R4` | `migrated`（`ABSENT reason=no-indexed-column`） | 1 / 1 |
| `Instance_Settings` | `R2` | `migrated` | 122,626 |
| `Instance_Settings#0` | `R1` | `migrated` | 122,626 |
| `Instance_Settings` | `R3` | `migrated` | 1 |
| `Instance_Settings` | `R3` | `nonMigrated.addAllValues` | 1 |
| `Instance_Settings#0` | `R4` | `migrated` | 1 |
| `Instance_Settings_Names` | `R2` | `migrated`（`ABSENT`） | 1 |
| `Instance_Settings_Names` | `R3` | `nonMigrated.initNameMaps` | 1 |
| `Instance_Settings_Names` | `R1` / `R4` | `migrated`（`ABSENT`） | 1 / 1 |

按行首 token 合计：`LEG` 1、`R1` 122,630、`R1-END` 2、`R2` 122,630、`R2-END` 2、`R3` 6、`R4` 4、
`TRACE-FNV` 1、`RESULT` 1（总 245,277）。

## 聚合行原文

```
LEG requested nativeBufferMgr=false nativeManaged=false nativeTable=false nativeL2IndexRow=false nativeSettingsRowCodec=false
R2-END Default_Settings caller=migrated count=2 rows=2 delta=0 fnv=db139b5769fc62e1
R1-END Default_Settings#0 caller=migrated col=0 distinct=2 entries=2 errors=0 fnv=18a55b6478077db7
R3 Default_Settings caller=migrated count=2 first=0000000000000000 last=0000000000000001 fnv=4c9e07d2529fc534
R4 Default_Settings#0 caller=migrated count=2 first=0000000000000000 last=0000000000000001 fnv=4c9e07d2529fc534
R3 Default_Settings_Names caller=nonMigrated.initNameMaps count=1 first=0000000000000001 last=0000000000000001 fnv=d55baab8eda78cb4
R2-END Instance_Settings caller=migrated count=122626 rows=122626 delta=0 fnv=0f57aab0a43dac6d
R1-END Instance_Settings#0 caller=migrated col=0 distinct=122626 entries=122626 errors=0 fnv=a9ca5083f1ad0d32
R3 Instance_Settings caller=migrated count=122626 first=0000000000000000 last=000000000001df01 fnv=20561a1a387adb86
R4 Instance_Settings#0 caller=migrated count=122626 first=000000000001a14a last=000000000000064e fnv=fcabd9662bbdc2c6
R3 Instance_Settings_Names caller=nonMigrated.initNameMaps count=1 first=0000000000000001 last=0000000000000001 fnv=1b05aa5938555416
TRACE-FNV d1144cd9a7ec0204
RESULT: PASS tables=4 present=4 absent=0
```

- 两张 `Default` 表（`Default Settings` 2 行、`Default Settings Names` 1 行）与 npp 逐行同
  （`R2-END`/`R1-END`/`R3`/`R4` 的 `fnv` 与 npp 逐字节相同），符合 §4.2.1 的两语料同值预期。
- `Instance Settings` 行数为 `122,626`（与 §4.2.1 一致），`R2`/`R4` 计数相等、`delta=0`；
  `R1` 的 `distinct` 等于行数。
- `R3` 与 `R4` 的 `fnv` 不同属预期（主键序 vs 索引序），本 trace 不做两者相等断言。

## 偏差与残余

1. **无 headless**：同 npp 份，走 `db.DBHandle(File)` 只读直开。
2. **`R2`/`R3` 的键枚举用了一次 `table.iterator()`**（仅为枚举主键），该次枚举不出 trace 行。
3. **名表 `R2` 无生产调用点**：记 `ABSENT reason=no-production-caller`。
4. 本单**不含** digest / oracle / 行等价断言，也不采样 `NativeIndexFieldIterator` 计数。
