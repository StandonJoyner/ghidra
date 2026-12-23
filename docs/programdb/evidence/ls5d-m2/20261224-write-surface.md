# `LS-5d` `M2` 写面清单（固定于 `feat/ls5d-m2-write-trace`，2026-12-24）

本文件是 `M2` 第一项交付物：把生产代码里对四表
（`Default Settings` / `Default Settings Names` / `Instance Settings` / `Instance Settings Names`）
的**全部行级写/删调用点**逐条固定下来，标出路径类别与「是否 §4.1 `M2` 取证面」。
口径：只看**生产源码**（`src/main`），不含测试与工具；行号取本分支改动后的文件，
`SettingsDBAdapterV1.java` 内部的计数钩子行也一并列出。

## 0 一句话

写/删**只在 `SettingsDBAdapterV1` 一张类里落地**（9 个 `putRecord`/`deleteRecord` 落点 + 2 个
`createTable`）；其上所有 manager / 组件 / `Data` 调用点都只是编排，`V0` 适配器整类只读。
名表**没有任何删除路径**（K2：只增不删），所以「四表写面」里名表只有 `putRecord` 一条。

## 1 表级落点（真正触表的那一层）

`Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/data/`

| # | 文件:行 | 方法 → 触表调用 | 表 | 路径类别 | §4.1 `M2` 取证面 | 计数面 |
|---:|---|---|---|---|---|---|
| 1 | `SettingsDBAdapterV1.java:68` | 构造器 `create=true` → `handle.createTable(tableName, V1_SETTINGS_SCHEMA, [AssociationID])` | 主表 + `#0` | 新建（建表 + 索引兄弟） | 否（建表，不是行写） | 不计 |
| 2 | `SettingsDBAdapterV1.java:71` | 构造器 `create=true` → `handle.createTable(nameTableName, V1_NAME_TABLE_SCHEMA)` | 名表 | 新建（建表，无索引） | 否（建表） | 不计 |
| 3 | `SettingsDBAdapterV1.java:104` | `createSettingsRecord` → `settingsTable.putRecord(record)` | 主表 | 新建行 | **是**（`W1`） | `rowWrites` |
| 4 | `SettingsDBAdapterV1.java:257` | `assignNameIndexValue` → `settingsNameTable.putRecord(nameRec)` | 名表 | 新建行（intern 未命中） | **是**（`W8`，观测） | `nameWrites` |
| 5 | `SettingsDBAdapterV1.java:158` | `removeSettingsRecord(long)` → `settingsTable.deleteRecord(settingsID)` | 主表 | 删除单行（按行键） | **是**（`W4`） | `rowDeletes` |
| 6 | `SettingsDBAdapterV1.java:175` | `removeSettingsRecord(long,String)` → `settingsTable.deleteRecord(key)` | 主表 | 删除单行（按 association+name） | **是**（`W5`） | `rowDeletes` |
| 7 | `SettingsDBAdapterV1.java:145-154` | `removeAllSettingsRecords(long)` → 取键 + 逐条委托 #5 | 主表 | 批量清空（按 association） | **是**（`W6`） | `bulkClears`（每行另计 `rowDeletes`，走 #5） |
| 8 | `SettingsDBAdapterV1.java:346` | `updateSettingsRecord(DBRecord)` → `settingsTable.putRecord(record)` | 主表 | 更新行（整记录重写） | **是**（`W2`） | `rowWrites` |
| 9 | `SettingsDBAdapterV1.java:370` | `updateSettingsRecord(long,String,String,long)` → `settingsTable.putRecord(record)` | 主表 | 更新行（值变更） | **是**（`W3`） | `rowWrites` |
| 10 | `SettingsDBAdapterV1.java:361` | 同 #9 的 miss 分支 → `createSettingsRecord(...)`（即 #3） | 主表 | 新建行 | **是**（`W3`，落在 #3 计数） | `rowWrites`（在 #3） |
| 11 | `SettingsDBAdapterV1.java:434-447` | `delete(min,max,monitor)` → `indexKeyIterator` + 逐条 `deleteRecord` | 主表 + `#0` | 批量区间删除（索引序） | **是**（`W7`） | `rangeDeletes`（每行另计 `rowDeletes`） |
| 12 | `SettingsDBAdapter.java:129`、`:145` | `upgrade` → `createSettingsRecord`（tmp 句柄 + 目标句柄各一遍） | 主表 + 名表 | 重写（V0→V1 升级搬行） | **否**（§1.6 第 4 项出片） | 不计 |
| 13 | `SettingsDBAdapter.java:136`、`:138` | `upgrade` → `dbHandle.deleteTable(tableName)` + 重建 | 主表 + 名表 | 重写（先删表再建表） | **否**（同上） | 不计 |
| 14 | `SettingsDBAdapterV0.java:77/95/100/167/172` | `createSettingsRecord` / `removeSettingsRecord`×2 / `updateSettingsRecord`×2 | 主表 | 无（`throw new ReadOnlyException()`） | 否（只读适配器） | 不计 |

- **名表零删除**：`SettingsDBAdapterV1` 里没有任何 `settingsNameTable.deleteRecord`；
  删主行不删名行（§1.2 表行生命周期）。清单因此只有 #4 一条名表落点。
- **#12/#13 不计数的理由**：`upgrade` 在**临时 `DBHandle`** 上先建 V1、再 `deleteTable` 重建，
  不是 V1 正常写路径；`M2` 的计数面按 §4.1 只覆盖 V1 行级写/删。

## 2 编排层调用点（不是新写面，落到上面某一条）

| # | 文件:行 | 方法 → 调用 | 表 | 路径类别 | 落到 | 计数观察 |
|---:|---|---|---|---|---|---|
| 15 | `DataTypeManagerDB.java:562` | `clearSetting(long,String)` → `removeSettingsRecord(2)` | 主表 | 删除（类型/组件设置按名清） | #6 | `rowDeletes` |
| 16 | `DataTypeManagerDB.java:573-578` | `clearAllSettings(long)` → `getSettingsKeysForDeletion` + 逐条 `removeSettingsRecord(1)` | 主表 | 批量清空（实现为 N 次单行删，**不走** #7） | #5 | `rowDeletes`（N 行）；`bulkClears` **不动** |
| 17 | `DataTypeManagerDB.java:622` | `updateSettingsRecord(long,String,String,long)` → #9 | 主表 | 新建/更新（值） | #9/#10 | `rowWrites` |
| 18 | `DataTypeManagerDB.java:2635` | `deleteDataTypeRecord` → `removeAllSettingsRecords` | 主表 | 批量清空（数据类型删除级联） | #7 | `bulkClears` + `rowDeletes` |
| 19 | `ProgramBasedDataTypeManagerDB.java:183` | `clearSetting(Data,String)` → #6（地址键） | 主表（实例） | 删除（实例设置按名清） | #6 | `rowDeletes` |
| 20 | `ProgramBasedDataTypeManagerDB.java:213-216` | `clearAllSettings(Data)` → 取键 + 逐条 `removeSettingsRecord(1)` | 主表（实例） | 批量清空（实现为 N 次单行删） | #5 | `rowDeletes`；`bulkClears` 不动 |
| 21 | `ProgramBasedDataTypeManagerDB.java:247-252` | `moveAddressRange` → `getRecords(range)` + **`RecordIterator.delete()`** | 主表（实例） | 重写（搬移：先删原行） | **绕过 adapter** | **不计数**（见 §3 缺口 1） |
| 22 | `ProgramBasedDataTypeManagerDB.java:267` | `moveAddressRange` → `updateSettingsRecord(DBRecord)`（改 association 键后写回） | 主表（实例） | 重写（搬移：写回） | #8 | `rowWrites` |
| 23 | `ProgramBasedDataTypeManagerDB.java:332` | `updateInstanceSettings` → #9 | 主表（实例） | 新建/更新（实例值） | #9/#10 | `rowWrites` |
| 24 | `ProgramBasedDataTypeManagerDB.java:402` | `deleteAddressRange` → `instanceSettingsAdapter.delete(min,max,monitor)` | 主表（实例） | 批量区间删除（地址区间） | #11 | `rangeDeletes` + `rowDeletes` |
| 25 | `StructureDB.java:2337` | `setComponentDataType` → `removeAllSettingsRecords(comp.getKey())` | 主表 | 批量清空（组件设置级联） | #7 | `bulkClears` + `rowDeletes` |
| 26 | `UnionDB.java:709`、`:823` | 组件类型替换/删除 → `removeAllSettingsRecords(dtc.getKey())` | 主表 | 批量清空（union 组件级联） | #7 | 同上 |
| 27 | `CompositeDB.java:432` | `doDelete(DataTypeComponentDB)` → `removeAllSettingsRecords(dtcKey)` | 主表 | 批量清空（组件删除级联） | #7 | 同上 |
| 28 | `DataTypeSettingsDB.java:198`、`:206` | `Settings.setLong` / `setString` → `dataMgr.updateSettingsRecord(dataTypeID,…)` | 主表 | 新建/更新（数据类型设置） | #9/#10 | `rowWrites` |
| 29 | `DataTypeSettingsDB.java:226`、`:233` | `Settings.clearSetting` / `clearAllSettings` → 第 15/16 行 | 主表 | 删除 / 批量清空 | #6 / #5 | `rowDeletes` |
| 30 | `DataTypeComponentDB.java:547`、`:554` | `Settings.setLong` / `setString` → 第 17 行 | 主表 | 新建/更新（组件设置） | #9/#10 | `rowWrites` |
| 31 | `DataTypeComponentDB.java:574`、`:581` | `Settings.clearSetting` / `clearAllSettings` → 第 15/16 行 | 主表 | 删除 / 批量清空 | #6 / #5 | `rowDeletes` |
| 32 | `DataDB.java:369` | `Data.clearSetting` → `dataMgr.clearSetting(this,name)`（实例） | 主表（实例） | 删除（数据实例设置） | #19 | `rowDeletes` |
| 33 | `DataDB.java:716` | `Data.clearAllSettings` → `dataMgr.clearAllSettings(this)`（实例） | 主表（实例） | 批量清空（数据实例设置） | #20 | `rowDeletes` |

## 3 两条如实登记的缺口

1. **`moveAddressRange` 的删除不走 adapter**：`ProgramBasedDataTypeManagerDB.java:252`
   用 `RecordIterator.delete()` 直接把原行从 `Instance Settings` 删掉，绕过
   `removeSettingsRecord`，因此 `rowDeletes` **看不到这批删除**。
   本单只加计数、不改写逻辑，故**只在清单与报告里登记，不补钩子**（补钩子＝把计数塞进
   `RecordIterator` 或改 `moveAddressRange` 编排，两者都超出「只加计数」的范围）。
2. **「批量清空」有两种实现**：`removeAllSettingsRecords`（#7，`bulkClears` 记 1 次调用）
   与「取键 + 逐条单行删」（#16/#20/#29/#31/#33 的 `clearAllSettings`，只累 `rowDeletes`，
   `bulkClears` 不动）。计数口径按实现分，不按语义合并——报告里逐项给出实测差值。

## 4 计数面与 §4.1 `M2` 的对应

| `M2` 写面 | 入口 | 计数器 |
|---|---|---|
| 行写 | `createSettingsRecord` / `updateSettingsRecord(DBRecord)` / `updateSettingsRecord(4)` 更新分支 | `rowWrites` |
| 行删 | `removeSettingsRecord(long)` / `removeSettingsRecord(long,String)` / #7、#11 的逐行删除 | `rowDeletes` |
| 名表 intern 写 | `assignNameIndexValue` 的 `putRecord` | `nameWrites` |
| 批量清空 | `removeAllSettingsRecords`（有行时） | `bulkClears` |
| 区间删 | `delete(min,max,monitor)` | `rangeDeletes` |

不在计数面（清单逐条标「不计」）：建表（#1/#2）、V0→V1 重写（#12/#13）、
`RecordIterator.delete()` 直删（#21）、`V0` 只读适配器（#14）。
