# `LS-5d` `M1` 基线读入口 trace（npp，开关关态）

- 日期：2026-12-24（UTC `2026-12-23T19:24:43Z`）
- 仓库 HEAD：`0aa9fec0a102158518de90e15989f91054417e5d`（master，本单基线）
- 语料 / 库：`/home/trae/ls5d-m0-evidence/20261224-npp/npp/store/db.1.gbf`
  （`103,055,360` B / sha256 `6759356a000ca2ef71a3862ffeaae0e78487200691246ae7292c07a97f65ea2b`）
- 腿：单腿 `switchoff`（`M1` 只读取证；`java`/`native` 双肤口径不适用，见 §4.3 缺口第 2 条）
- JDK：`openjdk 25.0.5.1 2026-11-17 LTS`（`/home/trae/toolchain/jdk-25.0.5.1+2`）
- 开关集（全部显式 `false`）：`ghidra.db.nativeBufferMgr.enabled` / `nativeManaged.enabled` /
  `nativeTable.enabled` / `nativeL2IndexRow.enabled` / `nativeSettingsRowCodec.enabled`
- 工具：`docs/programdb/tools/ls5d-m1/SettingsReadTrace.java`
  （sha256 `0853b48faf4c3de07d782ecc1cf8dda1d56c30651a3d634644f3e7137fe3de28`）+
  `run-ls5d-settings-trace.sh`（sha256 `f4cf66c904b17fe6c7f857e76b05419b19acd33b4fdd9ffd54fef0f1bd860bda`）
- 运行命令：
  `DB_FILE=<db.1.gbf> OUT_DIR=<本目录> MODULE_CLASSES=/home/trae/ls5d-m1-evidence/classes-modules ./run-ls5d-settings-trace.sh`
  （完整命令行与类路径见同源产物 `run.cmd.txt`）
- 产物：`read-trace.txt`（`44,533` 行 / sha256 `a160f07fa1013d8c8e80254fdb1c2943eb7a3405c335696192f27d576bb2b844`）、
  `run.cmd.txt`、`runner.log`。原始 trace 落盘在 `/home/trae/ls5d-m1-evidence/20261224-npp/`，
  **不入仓**（照 `DA230` 残余口径：证据在 artifact / 共享盘，仓库只存报告）。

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
| `Instance_Settings` | `R2` | `migrated` | 22,254 |
| `Instance_Settings#0` | `R1` | `migrated` | 22,254 |
| `Instance_Settings` | `R3` | `migrated` | 1 |
| `Instance_Settings` | `R3` | `nonMigrated.addAllValues` | 1 |
| `Instance_Settings#0` | `R4` | `migrated` | 1 |
| `Instance_Settings_Names` | `R2` | `migrated`（`ABSENT`） | 1 |
| `Instance_Settings_Names` | `R3` | `nonMigrated.initNameMaps` | 1 |
| `Instance_Settings_Names` | `R1` / `R4` | `migrated`（`ABSENT`） | 1 / 1 |

按行首 token 合计：`LEG` 1、`R1` 22,258、`R1-END` 2、`R2` 22,258、`R2-END` 2、`R3` 6、`R4` 4、
`TRACE-FNV` 1、`RESULT` 1（总 44,533）。

## 聚合行原文

```
LEG requested nativeBufferMgr=false nativeManaged=false nativeTable=false nativeL2IndexRow=false nativeSettingsRowCodec=false
R2-END Default_Settings caller=migrated count=2 rows=2 delta=0 fnv=db139b5769fc62e1
R1-END Default_Settings#0 caller=migrated col=0 distinct=2 entries=2 errors=0 fnv=18a55b6478077db7
R3 Default_Settings caller=migrated count=2 first=0000000000000000 last=0000000000000001 fnv=4c9e07d2529fc534
R4 Default_Settings#0 caller=migrated count=2 first=0000000000000000 last=0000000000000001 fnv=4c9e07d2529fc534
R3 Default_Settings_Names caller=nonMigrated.initNameMaps count=1 first=0000000000000001 last=0000000000000001 fnv=d55baab8eda78cb4
R2-END Instance_Settings caller=migrated count=22254 rows=22254 delta=0 fnv=33688e81c38c9062
R1-END Instance_Settings#0 caller=migrated col=0 distinct=22254 entries=22254 errors=0 fnv=8088bb6a02626f46
R3 Instance_Settings caller=migrated count=22254 first=0000000000000000 last=00000000000056ed fnv=071c87a7656bbcdb
R4 Instance_Settings#0 caller=migrated count=22254 first=0000000000004f98 last=0000000000000000 fnv=95ec5a6fe47bb09f
R3 Instance_Settings_Names caller=nonMigrated.initNameMaps count=1 first=0000000000000001 last=0000000000000001 fnv=1b05aa5938555416
TRACE-FNV 028afaa82eae5563
RESULT: PASS tables=4 present=4 absent=0
```

- `R2`/`R4` 计数与主表 `rows` 相等（2 / 22,254，`delta=0`）；`R1` 的 `entries` 合计等于主表行数，
  `distinct` 等于行数（本语料 `AssociationID` 逐行不同）。
- `R3` 的 `migrated` 与 `nonMigrated.addAllValues` 两行 `fnv` 相同：同一迭代器、同一字节序列，
  差别只在 `caller` 面。
- `R3` 与 `R4` 的 `fnv` 不同属预期：主键序 vs 索引序（`AssociationID` 序），本 trace 不做两者相等断言
  （`C2(b)` 的多重集比较走 M0 ① 的脚本，不在本单）。

## 偏差与残余

1. **无 headless**：本环境无已构建发行包，探针走 `db.DBHandle(File)` 只读直开 `.gbf`
   （`LocalBufferFile(readOnly=true)`），读的是同一批 `db.Table` 入口方法；见工具 README
   「执行形态偏差」。
2. **`R2`/`R3` 的键枚举用了一次 `table.iterator()`**（仅为枚举主键），该次枚举不出 trace 行；
   `R3` 行本身是独立的一次 `iterator()` 调用。
3. **名表 `R2` 无生产调用点**：记 `ABSENT reason=no-production-caller`（不折 0、不当 0 行证据）。
4. 本单**不含** digest / oracle / 行等价断言，也不采样 `NativeIndexFieldIterator` 计数；
   `C2(c)`/`C5` 由 M0 ① 的物证与后续 `M2` 承担。
