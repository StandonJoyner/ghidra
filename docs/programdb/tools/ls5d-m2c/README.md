# LS-5d `M2c` 关账取证工具（构造负载 / digest 对 / 互读 / undo-redo）

本目录实现片设计 §4.2.2 `D1`–`D6` 的实测取证：在**新建**的四表 Settings 库上按
§4.3 ①–⑧ 写构造负载、落盘 `.gbf`、做两腿 digest 对、跨引擎互读、undo/redo 单点比较，
并重跑关态 `read-trace`/`write-trace` 基线（`D6`）。**不改写语义、不改 ABI / `.gbf` /
schema、不碰 `reloc/**`、不改判据脚本、不放宽判据、五开关默认仍 `false`。**

依据：`docs/programdb/design/l2-slice-datatype-settings-design.md` §4.2.2 / §4.3
（该节在 `docs/ls5d-m2-closure-criteria` 分支 commit `794a6ccc0d`，master 尚无）。

## 文件

| 文件 | 作用 |
|---|---|
| `SettingsM2cPayload.java` | 构造负载、落盘、Java digest/行转储、undo/redo、只读回读 |
| `run-ls5d-m2c.sh` | 四腿编排（2 语料 × `java`/`native`）+ 关态 trace 复跑 |
| `compare_ls5d_m2c.py` | 从已落盘文本读数计算 `D1`–`D6` 单元矩阵（不读 `.gbf`） |
| `README.md` | 本文件 |

## 用法

```bash
WORK=/home/trae/ls5d-m2c-evidence \
EVIDENCE=docs/programdb/evidence/ls5d-m0/20261224-m2c \
DB_NPP=/home/trae/ls5d-m0-evidence/20261224-npp/npp/store/db.1.gbf \
DB_NODE=/home/trae/ls5d-m0-evidence/20261224-node/node/store/db.1.gbf \
DBDUMP=/home/trae/ls5d-m2-build/rust-target/release/dbdump \
DLL=/home/trae/ls5d-m2-build/rust-target/release/libghidra_native.so \
./run-ls5d-m2c.sh
python3 compare_ls5d_m2c.py "$EVIDENCE"
```

- `WORK` 放 `.gbf`、原始 trace、编译产物；**不入库**。
- `EVIDENCE` 只收文本读数（digest、行转储、日志、manifest、sha256）。
- 退出码：`0` 产物已落；`2` ENV-GAP；`1` 探针/trace 失败。

## 三腿五开关（§4.2.2 写死）

| 腿 | `nativeBufferMgr` | `nativeManaged` | `nativeTable` | `nativeL2IndexRow` | `nativeSettingsRowCodec` |
|---|---|---|---|---|---|
| `switchoff` | false | false | false | false | false |
| `java` | true | true | true | true | **false** |
| `native` | true | true | true | true | **true** |

`switchoff` 用于 `D6` 与 `D4` 方向 A 的 Java 回读腿；`java`/`native` 是两条写腿。

## 构造负载（§4.3 ①–⑧）

固定 association（`0x4c5335444d320001`–`…06`，ASCII `LS5DM2`）与固定 name
（`LS5D-M2C-ALPHA/BETA/GAMMA/DELTA`），对 `Default Settings` 与 `Instance Settings`
各跑一遍：

1. `W1(A1,N1,"  padded value  ",0)`：新 name（index 1）、`Long Value=0`、前后空白；
2. `W1(A1,N2,null,-1)`：`String Value=null`、`Long Value=-1`、新 name（index 2）；
3. `W1(A2,N1,"",Long.MIN_VALUE)`：跨 association 同名（复用 index）、空串、`Long.MIN_VALUE`；
4. `W3(A1,N2,"  trimmed  ",7)`：壳侧 `trim`；
5. `W3c(A1,N3,"",-1)`：create-on-miss，空串规范化为 `null`，第三个 name；
6. 区间删：`W1(A3…)`/`W1(A4…)` 共三行后 `delete(A3,A4)`（⑦：名表行数不变）；
7. 批量清空：`W1(A6…)` 两行后 `removeAllSettingsRecords(A6)`（⑧：`bulkClears>=1`、该
   association 清零、名表行数不变）。

最终四表各 `4` 行。payload 库是**每腿独立构造**的新库（`constructed=true`）：
`D3` 要求首个 name index 为 `1`，只有空名表成立；语料自带的两个名表已占 index 1。

## digest 形状（与仓内 oracle 一致）

- 主表：`TableDigest.java` 口径——`keyfnv` 走 8 字节大端行键，`bodyfnv` 走逐列
  `(-1 | 长度+值)`；
- `#0`：`TableRawDigest.java` 口径——`keyfnv` 走 indexed value 字节 + 主键字节，
  `bodyfnv` 为 FNV 偏移基；
- `dbdump --digest` 用同一标签（`<主表>` / `<主表>#0`），`--verify` 用 Java in-JVM
  `DIGEST` 行做 oracle。

## 执行形态偏差（如实登记）

1. **无 headless 发行包**：本环境只有 Gradle 编译出的产品类目录，没有 `analyzeHeadless`。
   探针走 `db.DBHandle` + `ghidra.program.database.data.SettingsDBAdapterV1`（与 `M2b`
   同一形态），落盘用 `DBHandle.saveAs(file,false)`（`SignatureClusterProductWiringDiffTest`
   的仓内先例），**不是**设计 §4.3 的「headless 趟末落盘」。
2. **D5 的 undo 在落盘后不可用**：`DBHandle.save`/`saveAs(associate=true)` 会清空 DB undo
   栈（实测 `canUndo=false`、`undos=0`）。因此 `undoredo` 模式为
   `写负载 → saveAs(baseline,false) → undo（不读中间态）→ redo → saveAs(final,false)`；
   `saveAs(...,false)` 不切换源文件，undo/redo 才可用。这是对 §4.2.2 `Q8`「undo 单独
   状态 digest 放弃、只留 redo 后落盘单点」的落地形态。
3. **原始 trace / `.gbf` 不入库**：与 `M1`/`M2b`、`DA230` 同口径；仓库只存文本读数与
   sha256。
